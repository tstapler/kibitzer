//! `ModelState`: the pure, per-repo state of the resident architecture model (plan Epic 3).
//! No clock, no threads, no file walking; the caller reads sources and announces changes.
//!
//! An update re-parses only the changed file and patches the assembled models in place
//! ([`crate::arch_patch`]); the oracle holds the result to a full build.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::arch_assemble::{AssembleParams, assemble, graph_from_facts, path_order_key};
use crate::arch_model::{ArchBuildTimings, ArchModel, PruneConfig};
use crate::arch_patch::{FactsByKey, PatchIndex, PatchStats};
use crate::file_facts::{ExtractCtx, FileFacts, ModelSkip, PackageSource, extract_file_facts};
use crate::import_graph::ImportGraph;
use crate::import_graph::ImportPart;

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

#[derive(Debug, Clone)]
enum Entry {
    Facts(Box<FileFacts>),
    UnreadableJs(PathBuf),
}

#[derive(Debug)]
struct Assembled {
    model: Arc<ArchModel>,
    index: PatchIndex,
}

impl FactsByKey for BTreeMap<String, Entry> {
    fn facts(&self, key: &str) -> Option<&FileFacts> {
        match self.get(key)? {
            Entry::Facts(f) => Some(f),
            Entry::UnreadableJs(_) => None,
        }
    }

    fn all(&self) -> Box<dyn Iterator<Item = (&String, &FileFacts)> + '_> {
        Box::new(self.iter().filter_map(|(k, e)| match e {
            Entry::Facts(f) => Some((k, f.as_ref())),
            Entry::UnreadableJs(_) => None,
        }))
    }
}

#[derive(Debug)]
pub(crate) struct ModelState {
    repo_root: PathBuf,
    /// Keyed by `PathOrder` key.
    files: BTreeMap<String, Entry>,
    /// Assembled models, `[include_private = false, include_private = true]`, each with the
    /// indexes that patch it.
    models: [Option<Assembled>; 2],
    /// What the last change re-resolved, per prune.
    pub(crate) last_patch: PatchStats,
}

/// File names whose content (or presence) decides other files' package keys.
pub(crate) const MANIFEST_NAMES: [&str; 3] = ["go.mod", "Cargo.toml", "__init__.py"];

impl ModelState {
    pub(crate) fn new(repo_root: &Path) -> Self {
        Self {
            repo_root: repo_root.to_path_buf(),
            files: BTreeMap::new(),
            models: [None, None],
            last_patch: PatchStats::default(),
        }
    }

    pub(crate) fn contains(&self, path: &Path) -> bool {
        self.files
            .contains_key(&path_order_key(&self.repo_root, path))
    }

    /// How many directories, from `path`'s upward, hold an `__init__.py` this state tracks.
    /// Matches `python_package_of`: the repo root counts only for a file directly in it.
    fn tracked_package_depth(&self, path: &Path) -> usize {
        path.ancestors()
            .skip(1)
            .enumerate()
            .take_while(|(level, dir)| {
                (*level == 0 || *dir != self.repo_root)
                    && dir.starts_with(&self.repo_root)
                    && self.contains(&dir.join("__init__.py"))
            })
            .count()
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
        // `__init__.py` was off disk while the package was derived; its return rebuilds
        // nothing, so the short key would stick.
        if let Some(ImportPart::Python { pkg, .. }) = &facts.import {
            let depth = pkg.as_ref().map_or(0, |p| p.split('/').count());
            if depth < self.tracked_package_depth(path) {
                return ApplyOutcome::RebuildRequired(RebuildReason::ManifestChanged);
            }
        }
        let broken = matches!(facts.model, Err(ModelSkip::ParseError));
        self.replace(path, Some(Entry::Facts(Box::new(facts))));
        ApplyOutcome::Applied { broken }
    }

    /// Swaps one file's entry and patches every assembled model to match.
    fn replace(&mut self, path: &Path, entry: Option<Entry>) {
        let key = path_order_key(&self.repo_root, path);
        let old = match entry {
            Some(entry) => self.files.insert(key.clone(), entry),
            None => self.files.remove(&key),
        };
        if self.models.iter().all(Option::is_none) {
            return;
        }
        let new = self.files.get(&key);
        // The import graph is global; recompute it only when this file's part moved.
        let part = |e: Option<&Entry>| match e {
            Some(Entry::Facts(f)) => (f.import.clone(), f.language, false),
            Some(Entry::UnreadableJs(_)) => (None, None, true),
            None => (None, None, false),
        };
        let graph_moved = old.is_some() != new.is_some() || part(old.as_ref()) != part(new);
        let edges = graph_moved.then(|| self.import_graph().edges);
        fn facts_of(e: Option<&Entry>) -> Option<&FileFacts> {
            match e {
                Some(Entry::Facts(f)) => Some(f.as_ref()),
                _ => None,
            }
        }
        let total = self.files.all().count();
        let (old, new) = (facts_of(old.as_ref()), facts_of(self.files.get(&key)));
        for assembled in self.models.iter_mut().flatten() {
            // Copies only if a reader (the oracle) still holds the last answer's model.
            let model = Arc::make_mut(&mut assembled.model);
            self.last_patch = assembled.index.patch(model, &self.files, &key, old, new);
            model.pruning.total_files_scanned = total;
            if let Some(edges) = &edges {
                model.import_edges = edges.clone();
            }
        }
    }

    /// Drops the assembled models; the next query assembles from the facts. Cheaper than
    /// patching file by file when many changed at once.
    pub(crate) fn invalidate(&mut self) {
        self.models = [None, None];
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
                let js = crate::import_graph::is_js_like(crate::checker::Language::for_path(path));
                let entry = js.then(|| Entry::UnreadableJs(path.to_path_buf()));
                if entry.is_some() || self.contains(path) {
                    self.replace(path, entry);
                }
                ApplyOutcome::Applied { broken: false }
            }
            FileChange::Deleted => {
                if self.contains(path) {
                    self.replace(path, None);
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
        if let Some(assembled) = &self.models[slot] {
            return Arc::clone(&assembled.model);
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
        let index = PatchIndex::build(&self.repo_root, &model, &self.files);
        self.models[slot] = Some(Assembled {
            model: Arc::clone(&model),
            index,
        });
        model
    }

    /// Rough resident size: counted items, scaled to the daemon RSS measured in
    /// `docs/arch-model-incremental.md` ("Resident memory").
    pub(crate) fn approx_bytes(&self) -> usize {
        use std::mem::size_of;
        const STRINGS_PER_ITEM: usize = 96;
        const RSS_PER_COUNTED_BYTE: usize = 4;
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
        for model in self.models.iter().flatten().map(|a| &a.model) {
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
        total * RSS_PER_COUNTED_BYTE
    }
}
