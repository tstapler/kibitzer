//! `ModelState`: the pure, per-repo state of the resident architecture model (plan Epic 3).
//! No clock, no threads, no file walking; the caller reads sources and announces changes.
//!
//! An update re-parses only the changed file and drops the assembled models. The next
//! [`ModelState::model`] call re-runs `assemble` over every file's facts, so the result equals
//! a full build by construction. That is O(model) with no parsing, not the O(file) edge
//! patching the plan described (deviation: `docs/arch-model-incremental.md`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::arch_assemble::{AssembleParams, assemble, graph_from_facts, path_order_key};
use crate::arch_model::{ArchBuildTimings, ArchModel, PruneConfig};
use crate::file_facts::{ExtractCtx, FileFacts, ModelSkip, PackageSource, extract_file_facts};
use crate::import_graph::ImportGraph;

/// One change to one file of the worktree.
#[derive(Debug, Clone)]
pub(crate) enum FileChange {
    Upserted(String),
    /// Present but not valid UTF-8 (the full build drops it, except that a JS file still
    /// registers its directory in the import graph).
    Unreadable,
    Deleted,
}

/// Why a change cannot be applied to one file's facts alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RebuildReason {
    /// `go.mod`, `Cargo.toml` or the set of `__init__.py` files changed: other files' package
    /// keys depend on them.
    ManifestChanged,
    BulkChange,
    /// A non-cap parse error, which aborts a full build too.
    BuildError(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ApplyOutcome {
    /// `broken`: the new content does not parse, so the file has no symbols in the model.
    Applied {
        broken: bool,
    },
    RebuildRequired(RebuildReason),
}

#[derive(Debug)]
enum Entry {
    Facts(Box<FileFacts>),
    UnreadableJs(PathBuf),
}

#[derive(Debug)]
pub(crate) struct ModelState {
    repo_root: PathBuf,
    /// Keyed by `PathOrder` key.
    files: BTreeMap<String, Entry>,
    /// Assembled models, `[include_private = false, include_private = true]`.
    models: [Option<Arc<ArchModel>>; 2],
}

/// File names whose content (or presence) decides other files' package keys.
pub(crate) const MANIFEST_NAMES: [&str; 3] = ["go.mod", "Cargo.toml", "__init__.py"];

impl ModelState {
    pub(crate) fn new(repo_root: &Path) -> Self {
        Self {
            repo_root: repo_root.to_path_buf(),
            files: BTreeMap::new(),
            models: [None, None],
        }
    }

    pub(crate) fn contains(&self, path: &Path) -> bool {
        self.files
            .contains_key(&path_order_key(&self.repo_root, path))
    }

    fn insert(&mut self, ctx: &mut ExtractCtx<'_>, path: &Path, source: &str) -> ApplyOutcome {
        let facts = match extract_file_facts(ctx, path, source) {
            Ok(facts) => facts,
            Err(err) => {
                return ApplyOutcome::RebuildRequired(RebuildReason::BuildError(format!(
                    "{err:#}"
                )));
            }
        };
        let broken = matches!(facts.model, Err(ModelSkip::ParseError));
        self.files.insert(
            path_order_key(&self.repo_root, path),
            Entry::Facts(Box::new(facts)),
        );
        self.models = [None, None];
        ApplyOutcome::Applied { broken }
    }

    /// Initial load: every file the walk returned, already read.
    pub(crate) fn load(
        repo_root: &Path,
        readable: &[(PathBuf, String)],
        unreadable_js: &[PathBuf],
    ) -> Result<Self, RebuildReason> {
        let mut state = Self::new(repo_root);
        let mut ctx = ExtractCtx::new(repo_root, PackageSource::FromImports);
        for (path, source) in readable {
            if let ApplyOutcome::RebuildRequired(reason) = state.insert(&mut ctx, path, source) {
                return Err(reason);
            }
        }
        for path in unreadable_js {
            state.files.insert(
                path_order_key(repo_root, path),
                Entry::UnreadableJs(path.clone()),
            );
        }
        Ok(state)
    }

    /// Applies one file's change. On `RebuildRequired` the state is left untouched.
    pub(crate) fn apply_file_change(&mut self, path: &Path, change: FileChange) -> ApplyOutcome {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let presence_changed = self.contains(path) == matches!(change, FileChange::Deleted);
        if name == "go.mod" || name == "Cargo.toml" || (name == "__init__.py" && presence_changed) {
            return ApplyOutcome::RebuildRequired(RebuildReason::ManifestChanged);
        }
        match change {
            FileChange::Upserted(source) => {
                let root = self.repo_root.clone();
                let mut ctx = ExtractCtx::new(&root, PackageSource::FromImports);
                self.insert(&mut ctx, path, &source)
            }
            FileChange::Unreadable => {
                let key = path_order_key(&self.repo_root, path);
                let js = crate::import_graph::is_js_like(crate::checker::Language::for_path(path));
                if js {
                    self.files
                        .insert(key, Entry::UnreadableJs(path.to_path_buf()));
                } else {
                    self.files.remove(&key);
                }
                self.models = [None, None];
                ApplyOutcome::Applied { broken: false }
            }
            FileChange::Deleted => {
                if self
                    .files
                    .remove(&path_order_key(&self.repo_root, path))
                    .is_some()
                {
                    self.models = [None, None];
                }
                ApplyOutcome::Applied { broken: false }
            }
        }
    }

    fn facts(&self) -> (Vec<&FileFacts>, Vec<PathBuf>) {
        let mut facts = Vec::with_capacity(self.files.len());
        let mut unreadable = Vec::new();
        for entry in self.files.values() {
            match entry {
                Entry::Facts(f) => facts.push(f.as_ref()),
                Entry::UnreadableJs(p) => unreadable.push(p.clone()),
            }
        }
        (facts, unreadable)
    }

    pub(crate) fn import_graph(&self) -> ImportGraph {
        let (facts, unreadable) = self.facts();
        graph_from_facts(&self.repo_root, &facts, &unreadable)
    }

    /// The assembled model, built on first use after a change.
    pub(crate) fn model(&mut self, include_private: bool) -> Arc<ArchModel> {
        let slot = usize::from(include_private);
        if let Some(model) = &self.models[slot] {
            return Arc::clone(model);
        }
        let graph = self.import_graph();
        let (facts, _) = self.facts();
        let total_files_scanned = facts.len();
        let owned: Vec<FileFacts> = facts.into_iter().cloned().collect();
        let model = Arc::new(assemble(
            owned,
            AssembleParams {
                repo_root: &self.repo_root,
                import_edges: graph.edges,
                overlay: None,
                prune: PruneConfig { include_private },
                total_files_scanned,
            },
            &mut ArchBuildTimings::default(),
        ));
        self.models[slot] = Some(Arc::clone(&model));
        model
    }

    /// Replaces a cached model, so a test can inject a divergence.
    #[cfg(test)]
    pub(crate) fn poison_model(&mut self, include_private: bool, model: ArchModel) {
        self.models[usize::from(include_private)] = Some(Arc::new(model));
    }

    /// Rough heap estimate of the facts and the cached models, for the byte budget. Counts
    /// elements times struct size plus path and name lengths; not an allocator measurement.
    pub(crate) fn approx_bytes(&self) -> usize {
        use std::mem::size_of;
        const STRINGS_PER_ITEM: usize = 96;
        let item = |n: usize, size: usize| n * (size + STRINGS_PER_ITEM);
        let mut total = 0;
        for (key, entry) in &self.files {
            total += key.len() * 2 + size_of::<FileFacts>();
            if let Entry::Facts(f) = entry
                && let Ok(m) = &f.model
            {
                total += item(m.symbols.len(), size_of::<crate::arch_model::SymbolNode>())
                    + item(
                        m.call_sites.len(),
                        size_of::<crate::symbol_extract::RawCallSite>(),
                    )
                    + item(
                        m.field_sites.len(),
                        size_of::<crate::symbol_extract::RawFieldAccessSite>(),
                    )
                    + item(
                        m.type_sites.len(),
                        size_of::<crate::symbol_extract::RawTypeRelationSite>(),
                    )
                    + item(m.value_names.len(), size_of::<String>());
            }
        }
        for model in self.models.iter().flatten() {
            total += item(
                model.call_edges.len(),
                size_of::<crate::arch_model::CallEdge>(),
            ) + item(
                model.field_accesses.len() + model.promoted_field_accesses.len(),
                size_of::<crate::arch_model::FieldAccessEdge>(),
            ) + item(
                model.type_edges.len(),
                size_of::<crate::arch_model::TypeRelationEdge>(),
            ) + item(
                model.packages.values().map(|p| p.symbols.len()).sum(),
                size_of::<crate::arch_model::SymbolNode>(),
            );
        }
        total
    }
}
