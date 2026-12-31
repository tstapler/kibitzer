//! `assemble`: turns the per-file [`FileFacts`] into an `ArchModel` (plan Story 2.2.2), and the
//! single-parse repo build that feeds it. The full build is `assemble(extract_all(files))`; the
//! incremental path (Epic 3) reuses the same global passes. Every order-dependent pass sees
//! files in `PathOrder` (ADR-002 decision 5).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::arch_model::{
    ArchBuildTimings, ArchModel, PackageNode, PruneConfig, PruningSummary, SymbolKind, SymbolNode,
    resolve_call_edges, resolve_field_access_edges, resolve_file_import_aliases,
    resolve_promoted_field_accesses, resolve_type_edges,
};
use crate::file_facts::{
    CalleeName, ExtractCtx, FileFacts, ModelFacts, ModelSkip, PackageSource, SymbolId,
    extract_file_facts,
};
use crate::import_graph::{
    GoImportSpec, ImportEdge, ImportGraph, ImportPart, ImportPartRef, graph_from_parts,
    has_import_graph,
};
use crate::scip_overlay::Overlay;
use crate::symbol_extract::{RawCallSite, RawFieldAccessSite, RawTypeRelationSite};

/// `PathOrder`: bytewise order of the repo-relative path string (`/` separators), the git index
/// order. Not `Path::cmp`, which is component-wise and puts `foo/x.go` before `foo.go`.
pub(crate) fn path_order_key(repo_root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(repo_root).unwrap_or(path);
    let text = rel.to_string_lossy();
    if std::path::MAIN_SEPARATOR == '/' {
        text.into_owned()
    } else {
        text.replace(std::path::MAIN_SEPARATOR, "/")
    }
}

/// Stable-sorts `items` by `PathOrder` of the path `path_of` yields.
pub(crate) fn sort_by_path_order<T>(
    repo_root: &Path,
    items: &mut [T],
    path_of: impl Fn(&T) -> &Path,
) {
    items.sort_by_cached_key(|item| path_order_key(repo_root, path_of(item)));
}

/// `paths` in `PathOrder`, the order every order-dependent pass and `import_graph::build` see.
pub(crate) fn path_ordered(repo_root: &Path, paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut sorted = paths.to_vec();
    sort_by_path_order(repo_root, &mut sorted, |p| p.as_path());
    sorted
}

/// Everything `assemble` needs besides the facts.
pub(crate) struct AssembleParams<'a> {
    pub repo_root: &'a Path,
    pub import_edges: Vec<ImportEdge>,
    pub overlay: Option<Overlay<'a>>,
    pub prune: PruneConfig,
    pub total_files_scanned: usize,
}

/// Running totals of the per-file pass (what the old build loop kept in locals).
#[derive(Default)]
struct Accum {
    packages: BTreeMap<String, PackageNode>,
    generated_files_skipped: usize,
    private_symbols_skipped: usize,
    pruned_symbol_ids: Vec<String>,
    files_with_parse_errors: Vec<PathBuf>,
    unsupported_language_files: usize,
    raw_call_sites: Vec<RawCallSite>,
    value_names: HashMap<String, HashSet<String>>,
    raw_field_access_sites: Vec<RawFieldAccessSite>,
    raw_type_relation_sites: Vec<RawTypeRelationSite>,
    struct_field_types: BTreeMap<String, BTreeMap<String, String>>,
    struct_fields: HashMap<(String, String), HashSet<String>>,
    package_short_names: HashMap<String, String>,
    raw_file_imports: Vec<(PathBuf, Vec<GoImportSpec>)>,
    jvm_files: BTreeMap<PathBuf, crate::jvm_calls::JvmFileFacts>,
    /// Every symbol, pruned ones included; kept only for the overlay.
    all_symbols: Vec<SymbolNode>,
}

impl Accum {
    fn add(&mut self, fact: FileFacts, prune: PruneConfig, keep_all_symbols: bool) {
        match fact.model {
            Ok(model) => self.add_model(&fact.path, model, prune, keep_all_symbols),
            Err(ModelSkip::Unsupported) => self.unsupported_language_files += 1,
            Err(ModelSkip::Generated) => self.generated_files_skipped += 1,
            Err(ModelSkip::RustCap(_)) => {}
            Err(ModelSkip::ParseError) => self.files_with_parse_errors.push(fact.path),
        }
    }

    fn add_model(
        &mut self,
        path: &Path,
        model: ModelFacts,
        prune: PruneConfig,
        keep_all_symbols: bool,
    ) {
        let package_path = model.package.0;
        let package = self
            .packages
            .entry(package_path.clone())
            .or_insert_with(|| PackageNode {
                path: package_path.clone(),
                files: Vec::new(),
                symbols: Vec::new(),
            });
        package.files.push(path.to_path_buf());

        if let Some(name) = model.go_package_name {
            self.package_short_names
                .entry(package_path.clone())
                .or_insert(name);
        }
        if !model.go_imports.is_empty() {
            self.raw_file_imports
                .push((path.to_path_buf(), model.go_imports));
        }
        self.value_names
            .entry(package_path.clone())
            .or_default()
            .extend(model.value_names);
        for symbol in model.symbols {
            if keep_all_symbols {
                self.all_symbols.push(symbol.clone());
            }
            if !prune.include_private && !symbol.exported {
                self.private_symbols_skipped += 1;
                self.pruned_symbol_ids.push(symbol.id);
                continue;
            }
            package.symbols.push(symbol);
        }
        self.raw_call_sites.extend(model.call_sites);
        if let Some(jvm) = model.jvm {
            self.jvm_files.insert(path.to_path_buf(), jvm);
        }
        for (type_name, field_name, type_text) in model.struct_field_types {
            let key = format!("{package_path}::{type_name}");
            self.struct_field_types
                .entry(key)
                .or_default()
                .insert(field_name.clone(), type_text);
            self.struct_fields
                .entry((package_path.clone(), type_name))
                .or_default()
                .insert(field_name);
        }
        self.raw_field_access_sites.extend(model.field_sites);
        self.raw_type_relation_sites.extend(model.type_sites);
    }
}

/// The order-independent global passes over all facts (pruning included): the one place
/// the full build and the incremental path share resolution.
pub(crate) fn assemble(
    mut facts: Vec<FileFacts>,
    params: AssembleParams<'_>,
    timings: &mut ArchBuildTimings,
) -> ArchModel {
    let accumulate_start = Instant::now();
    sort_by_path_order(params.repo_root, &mut facts, |f| f.path.as_path());
    let keep_all_symbols = params.overlay.is_some();
    let mut acc = Accum::default();
    for fact in facts {
        acc.add(fact, params.prune, keep_all_symbols);
    }
    timings.extract += accumulate_start.elapsed();

    let resolve_start = Instant::now();
    let mut overlay_apply = Duration::ZERO;
    mark_used_as_value(&mut acc.packages, &acc.value_names);
    let raw_calls = if params.overlay.is_some() {
        acc.raw_call_sites.clone()
    } else {
        std::mem::take(&mut acc.raw_call_sites)
    };
    let file_import_aliases = resolve_file_import_aliases(
        &acc.packages,
        &acc.package_short_names,
        std::mem::take(&mut acc.raw_file_imports),
    );
    // Go qualified-embed resolution (`resolve_one_type_edge`) needs `file_import_aliases`;
    // Python call resolution walks the resolved base chains, so both precede the call edges.
    let type_edges = resolve_type_edges(
        &acc.packages,
        &file_import_aliases,
        std::mem::take(&mut acc.raw_type_relation_sites),
    );
    let mut call_edges = resolve_call_edges(&acc.packages, &type_edges, &acc.jvm_files, raw_calls);
    if let Some(overlay) = params.overlay {
        overlay_apply = apply_overlay(overlay, &acc, &mut call_edges);
    }
    let field_accesses =
        resolve_field_access_edges(&acc.struct_fields, &acc.raw_field_access_sites);
    let struct_field_names = struct_field_names(&acc.struct_fields);
    let promoted_field_accesses = resolve_promoted_field_accesses(
        &struct_field_names,
        &type_edges,
        &acc.raw_field_access_sites,
    );

    let model = ArchModel {
        repo_root: params.repo_root.to_path_buf(),
        packages: acc.packages,
        import_edges: params.import_edges,
        call_edges,
        field_accesses,
        type_edges,
        file_import_aliases,
        struct_field_names,
        struct_field_types: acc.struct_field_types,
        promoted_field_accesses,
        pruning: PruningSummary {
            include_private: params.prune.include_private,
            excluded_dirs: vec![],
            generated_files_skipped: acc.generated_files_skipped,
            private_symbols_skipped: acc.private_symbols_skipped,
            pruned_symbol_ids: acc.pruned_symbol_ids,
            files_with_parse_errors: acc.files_with_parse_errors,
            unsupported_language_files: acc.unsupported_language_files,
            total_files_scanned: params.total_files_scanned,
        },
    };
    timings.overlay += overlay_apply;
    timings.resolve += resolve_start.elapsed().saturating_sub(overlay_apply);
    model
}

/// Bare names are package-scoped evidence, not resolved invocation edges. A Rust private fn is
/// visible to descendant modules (`foo::bar` sees `foo`), so their value uses count too.
fn mark_used_as_value(
    packages: &mut BTreeMap<String, PackageNode>,
    value_names: &HashMap<String, HashSet<String>>,
) {
    let mut with_descendants: HashMap<&str, HashSet<&str>> = HashMap::new();
    for (path, names) in value_names {
        let ancestors = path.match_indices("::").map(|(at, _)| &path[..at]);
        for key in ancestors.chain(std::iter::once(path.as_str())) {
            with_descendants
                .entry(key)
                .or_default()
                .extend(names.iter().map(String::as_str));
        }
    }
    for (path, package) in packages {
        let is_rust = |s: &SymbolNode| s.file.extension().is_some_and(|e| e == "rs");
        for symbol in &mut package.symbols {
            let names = if is_rust(symbol) {
                with_descendants.get(path.as_str())
            } else {
                None
            };
            let own = value_names.get(path);
            symbol.used_as_value = matches!(symbol.kind, SymbolKind::Function | SymbolKind::Method)
                && (own.is_some_and(|n| n.contains(&symbol.name))
                    || names.is_some_and(|n| n.contains(symbol.name.as_str())));
        }
    }
}

fn apply_overlay(
    overlay: Overlay<'_>,
    acc: &Accum,
    call_edges: &mut Vec<crate::arch_model::CallEdge>,
) -> Duration {
    let pruned = acc.pruned_symbol_ids.iter().cloned().collect();
    let apply_start = Instant::now();
    let summary = overlay.apply(&acc.all_symbols, &pruned, &acc.raw_call_sites, call_edges);
    let elapsed = apply_start.elapsed();
    eprintln!(
        "[kibitzer] scip: {} file(s) covered, {} call edge(s) added, {} corrected, {} confirmed, {} unresolved",
        summary.files, summary.added, summary.corrected, summary.confirmed, summary.unresolved
    );
    elapsed
}

fn struct_field_names(
    struct_fields: &HashMap<(String, String), HashSet<String>>,
) -> BTreeMap<String, BTreeSet<String>> {
    struct_fields
        .iter()
        .map(|((pkg, ty), names)| (format!("{pkg}::{ty}"), names.iter().cloned().collect()))
        .collect()
}

// ------------------------------------------------------------------ NameSidecar

/// Index `CalleeName -> raw call sites` plus `SymbolId -> defining files` (reference
/// counted), so incoming-edge re-resolution after a file change is exact and cheap.
#[derive(Debug, Default)]
#[cfg_attr(not(test), allow(dead_code))] // unused: `ModelState` reassembles instead of patching edges
pub(crate) struct NameSidecar {
    sites_by_callee: HashMap<CalleeName, Vec<RawCallSite>>,
    defining: HashMap<SymbolId, HashMap<PathBuf, usize>>,
}

#[cfg_attr(not(test), allow(dead_code))]
impl NameSidecar {
    /// Indexes the model part of every fact; pruned symbols are not indexed (they are not in
    /// the resolution set when `include_private` is false). Callers pass `facts` in PathOrder:
    /// per-callee site order follows input order.
    pub(crate) fn build(facts: &[FileFacts], prune: PruneConfig) -> Self {
        let mut sidecar = Self::default();
        for model in facts.iter().filter_map(|f| f.model.as_ref().ok()) {
            for site in &model.call_sites {
                sidecar
                    .sites_by_callee
                    .entry(CalleeName::of_callee_text(&site.callee_text))
                    .or_default()
                    .push(site.clone());
            }
            for symbol in &model.symbols {
                if prune.include_private || symbol.exported {
                    sidecar.define(SymbolId(symbol.id.clone()), &symbol.file);
                }
            }
        }
        sidecar
    }

    pub(crate) fn define(&mut self, id: SymbolId, file: &Path) {
        *self
            .defining
            .entry(id)
            .or_default()
            .entry(file.to_path_buf())
            .or_insert(0) += 1;
    }

    /// Drops one definition of `id` in `file`; the id stays while another definition remains.
    pub(crate) fn undefine(&mut self, id: &SymbolId, file: &Path) {
        let Some(files) = self.defining.get_mut(id) else {
            return;
        };
        if let Some(n) = files.get_mut(file) {
            *n -= 1;
            if *n == 0 {
                files.remove(file);
            }
        }
        if files.is_empty() {
            self.defining.remove(id);
        }
    }

    pub(crate) fn defining_files(&self, id: &str) -> Vec<&Path> {
        let mut files: Vec<&Path> = self
            .defining
            .get(&SymbolId(id.to_string()))
            .map(|m| m.keys().map(PathBuf::as_path).collect())
            .unwrap_or_default();
        files.sort();
        files
    }

    pub(crate) fn sites_for(&self, name: &CalleeName) -> &[RawCallSite] {
        self.sites_by_callee.get(name).map_or(&[], Vec::as_slice)
    }
}

// ------------------------------------------------------------------ single-parse repo build

/// A repo build's result plus what `run_export` needs to report.
pub(crate) struct RepoBuild {
    pub model: ArchModel,
    pub timings: ArchBuildTimings,
    /// Some readable file has a supported extension (`run_export`'s "nothing to export" guard).
    pub any_supported_file: bool,
}

pub(crate) struct ReadFiles {
    pub readable: Vec<(PathBuf, String)>,
    /// Graph-language files that are not valid UTF-8: no model, but a JS one still registers a node.
    pub unreadable_js: Vec<PathBuf>,
}

/// Reads `paths`, matching the old two-reader behaviour: a graph-language file with a non-UTF-8
/// body is skipped (`InvalidData`), any other I/O error on one aborts, other files are dropped silently.
pub(crate) fn read_files(paths: &[PathBuf]) -> Result<ReadFiles> {
    let mut readable = Vec::with_capacity(paths.len());
    let mut unreadable_js = Vec::new();
    for path in paths {
        match std::fs::read_to_string(path) {
            Ok(source) => readable.push((path.clone(), source)),
            Err(err) => {
                let graph_language =
                    crate::checker::Language::for_path(path).filter(|l| has_import_graph(*l));
                let Some(language) = graph_language else {
                    continue;
                };
                if err.kind() != std::io::ErrorKind::InvalidData {
                    return Err(err).with_context(|| format!("reading {}", path.display()));
                }
                if crate::import_graph::is_js_like(Some(language)) {
                    unreadable_js.push(path.clone());
                }
            }
        }
    }
    Ok(ReadFiles {
        readable,
        unreadable_js,
    })
}

/// Full build over `paths` with ONE parse per file: facts (model part and raw imports) come
/// from the same tree, the import graph is resolved from them, then `assemble` runs.
pub(crate) fn build_repo_model(
    repo_root: &Path,
    paths: &[PathBuf],
    prune: &PruneConfig,
) -> Result<RepoBuild> {
    let build_start = Instant::now();
    let mut timings = ArchBuildTimings::default();

    let read_start = Instant::now();
    let paths = path_ordered(repo_root, paths);
    let ReadFiles {
        readable,
        unreadable_js,
    } = read_files(&paths)?;
    timings.read = read_start.elapsed();

    let overlay_start = Instant::now();
    let overlay = load_overlay(repo_root, &readable);
    timings.overlay = overlay_start.elapsed();

    let mut ctx = ExtractCtx::new(repo_root, PackageSource::FromImports);
    let facts = readable
        .iter()
        .map(|(path, source)| extract_file_facts(&mut ctx, path, source))
        .collect::<Result<Vec<_>>>()?;
    ctx.add_to(&mut timings);

    let graph_start = Instant::now();
    let fact_refs: Vec<&FileFacts> = facts.iter().collect();
    let mut graph = graph_from_facts(repo_root, &fact_refs, &unreadable_js);
    graph.files = paths.clone();
    timings.import_graph = graph_start.elapsed();

    let any_supported_file = readable
        .iter()
        .any(|(path, _)| crate::arch_export::has_supported_extension(path));
    let model = assemble(
        facts,
        AssembleParams {
            repo_root,
            import_edges: graph.edges,
            overlay,
            prune: *prune,
            total_files_scanned: readable.len(),
        },
        &mut timings,
    );
    timings.total = build_start.elapsed();
    Ok(RepoBuild {
        model,
        timings,
        any_supported_file,
    })
}

/// Resolves the import parts of `facts` (plus unreadable JS files, which still register a node)
/// in `PathOrder`.
pub(crate) fn graph_from_facts(
    repo_root: &Path,
    facts: &[&FileFacts],
    unreadable_js: &[PathBuf],
) -> ImportGraph {
    let empty_js = ImportPart::Js {
        imports: Vec::new(),
    };
    let mut parts: Vec<ImportPartRef<'_>> = facts
        .iter()
        .filter_map(|f| {
            Some(ImportPartRef {
                file: &f.path,
                language: f.language?,
                part: f.import.as_ref()?,
            })
        })
        .collect();
    for path in unreadable_js {
        if let Some(language) = crate::checker::Language::for_path(path) {
            parts.push(ImportPartRef {
                file: path,
                language,
                part: &empty_js,
            });
        }
    }
    sort_by_path_order(repo_root, &mut parts, |p| p.file.as_path());
    let mut graph = graph_from_parts(&parts);
    graph.root = repo_root.to_path_buf();
    graph
}

/// Loads the configured SCIP overlay, printing its warnings (`None` when none is configured).
pub(crate) fn load_overlay<'a>(
    repo_root: &Path,
    files: &'a [(PathBuf, String)],
) -> Option<Overlay<'a>> {
    let artifacts = crate::scip_overlay::configured_artifacts(repo_root);
    if artifacts.is_empty() {
        return None;
    }
    let (overlay, warnings) = Overlay::load(repo_root, &artifacts, files);
    for warning in warnings {
        eprintln!("[kibitzer] {warning}");
    }
    overlay
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::{build_model, build_model_from_files_mode};
    use crate::arch_model_oracle::{CanonicalModel, Dialect, MutationOp, OpKind, Workspace};
    use crate::file_facts::parse_count_take;

    fn both_prunes() -> [PruneConfig; 2] {
        [true, false].map(|include_private| PruneConfig { include_private })
    }

    #[test]
    fn build_model_should_equal_assemble_of_extract_all_when_run_on_fixtures_for_both_include_private()
     {
        for dialect in [Dialect::Go, Dialect::Ts, Dialect::Rust] {
            let ws = Workspace::from_fixture(dialect);
            for prune in both_prunes() {
                let legacy =
                    build_model_from_files_mode(ws.root(), &ws.paths(), &prune, true).unwrap();
                let single =
                    build_model_from_files_mode(ws.root(), &ws.paths(), &prune, false).unwrap();
                let graph = crate::import_graph::build(ws.root(), &ws.paths()).unwrap();
                assert_eq!(
                    CanonicalModel::new(&legacy, Some(&graph))
                        .diff(&CanonicalModel::new(&single, Some(&graph))),
                    Vec::<String>::new(),
                    "{dialect:?} {prune:?}"
                );
                if dialect != Dialect::Go {
                    assert_eq!(
                        serde_json::to_string(&legacy).unwrap(),
                        serde_json::to_string(&single).unwrap(),
                        "{dialect:?} {prune:?}: bytes differ"
                    );
                }
            }
        }
    }

    #[test]
    fn single_pass_graph_should_equal_import_graph_build_when_run_on_fixtures() {
        for dialect in [Dialect::Go, Dialect::Ts, Dialect::Rust] {
            let ws = Workspace::from_fixture(dialect);
            let old = crate::import_graph::build(ws.root(), &ws.paths()).unwrap();
            let built = build_repo_model(ws.root(), &ws.paths(), &PruneConfig::default()).unwrap();
            assert_eq!(old.edges, built.model.import_edges, "{dialect:?}");
        }
    }

    #[test]
    fn build_model_should_parse_each_file_exactly_once_when_two_file_rust_fixture_built() {
        let dir = crate::test_dir::TestDir::new("kibitzer-parse-count-");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        let files = [
            ("src/lib.rs", "mod a;\npub fn run() { a::go(); }\n"),
            ("src/a.rs", "pub fn go() {}\n"),
        ];
        let paths: Vec<PathBuf> = files
            .iter()
            .map(|(rel, src)| {
                std::fs::write(dir.join(rel), src).unwrap();
                dir.join(rel)
            })
            .collect();
        let _ = parse_count_take();
        build_repo_model(&dir, &paths, &PruneConfig::default()).unwrap();
        assert_eq!(parse_count_take(), 2);
    }

    #[test]
    fn build_model_should_parse_broken_and_generated_files_once_and_keep_their_imports() {
        let ws = Workspace::from_fixture(Dialect::Go);
        let broken = ws.root().join("d/broken.go");
        std::fs::write(
            &broken,
            "package d\n\nimport \"example.com/oracle/b\"\n\nfunc (\n",
        )
        .unwrap();
        let mut paths = ws.paths();
        paths.push(broken.clone());
        let _ = parse_count_take();
        let built = build_repo_model(ws.root(), &paths, &PruneConfig::default()).unwrap();
        assert_eq!(parse_count_take(), paths.len() - 1, "go.mod is not parsed");
        assert!(
            built
                .model
                .pruning
                .files_with_parse_errors
                .contains(&broken)
        );
        assert!(built.model.import_edges.iter().any(|e| e.file == broken));
    }

    #[test]
    fn name_sidecar_should_keep_a_shared_id_until_every_defining_file_is_removed() {
        let dir = crate::test_dir::TestDir::new("kibitzer-sidecar-");
        std::fs::write(dir.join("go.mod"), "module example.com/m\n").unwrap();
        let mut files = Vec::new();
        for name in ["foo_linux.go", "foo_windows.go"] {
            let path = dir.join(name);
            let src = "package pkg\n\nfunc Open() {}\n\nfunc Run() { Open() }\n".to_string();
            std::fs::write(&path, &src).unwrap();
            files.push((path, src));
        }
        let paths: Vec<PathBuf> = files.iter().map(|(p, _)| p.clone()).collect();
        let graph = crate::import_graph::build(&dir, &paths).unwrap();
        let mut ctx = ExtractCtx::new(&dir, PackageSource::Graph(&graph));
        let facts: Vec<FileFacts> = files
            .iter()
            .map(|(p, s)| extract_file_facts(&mut ctx, p, s).unwrap())
            .collect();
        let mut sidecar = NameSidecar::build(
            &facts,
            PruneConfig {
                include_private: true,
            },
        );
        let id = SymbolId("example.com/m::Open".to_string());
        assert_eq!(sidecar.defining_files(&id.0).len(), 2);
        assert_eq!(sidecar.sites_for(&CalleeName("Open".into())).len(), 2);
        sidecar.undefine(&id, &files[0].0);
        assert_eq!(sidecar.defining_files(&id.0).len(), 1);
        sidecar.undefine(&id, &files[1].0);
        assert!(sidecar.defining_files(&id.0).is_empty());
    }

    #[test]
    fn assemble_should_equal_sorted_input_result_when_facts_arrive_reversed() {
        let mut ws = Workspace::from_fixture(Dialect::Go);
        ws.apply(MutationOp {
            kind: OpKind::CfgTwinDifferentFieldTypes,
            pick: 0,
        });
        let paths = ws.paths();
        let graph = crate::import_graph::build(ws.root(), &paths).unwrap();
        let assembled = |reverse: bool| {
            let mut ctx = ExtractCtx::new(ws.root(), PackageSource::Graph(&graph));
            let mut facts: Vec<FileFacts> = paths
                .iter()
                .map(|p| {
                    let src = std::fs::read_to_string(p).unwrap();
                    extract_file_facts(&mut ctx, p, &src).unwrap()
                })
                .collect();
            if reverse {
                facts.reverse();
            }
            let params = AssembleParams {
                repo_root: ws.root(),
                import_edges: graph.edges.clone(),
                overlay: None,
                prune: PruneConfig {
                    include_private: true,
                },
                total_files_scanned: paths.len(),
            };
            serde_json::to_string(&assemble(facts, params, &mut ArchBuildTimings::default()))
                .unwrap()
        };
        assert_eq!(assembled(false), assembled(true));
    }

    #[test]
    fn assemble_should_leave_a_private_only_callee_unresolved_when_include_private_is_false() {
        let src = "package pkg\n\nfunc Run() { helper() }\n\nfunc helper() {}\n";
        let files = vec![(PathBuf::from("/repo/pkg/a.go"), src.to_string())];
        let graph = crate::import_graph::ImportGraph::default();
        let model =
            build_model(Path::new("/repo"), &files, &graph, &PruneConfig::default()).unwrap();
        assert!(model.call_edges.iter().all(|e| !e.resolved));
        assert!(
            model
                .pruning
                .pruned_symbol_ids
                .iter()
                .any(|id| id.ends_with("::helper"))
        );
    }
}
