//! Impact view behind the `get_impact` MCP tool: "what does changing this symbol (or every
//! symbol in this file) break?" — a multi-source reverse walk of `ArchModel::call_edges`,
//! capped with a "+N more" tail and honest about what it could not resolve.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::arch_model::{ArchModel, EdgeSource, SymbolNode};

/// What the caller asked to measure the impact of.
pub enum ImpactTarget<'a> {
    Symbol(&'a str),
    File(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImpactStatus {
    Ok,
    /// The answer is a lower bound: unresolved calls, the depth cap, or parse failures.
    Partial,
    NotFound,
    /// The target's language has no call edges (Rust without a SCIP index, others).
    Unsupported,
}

#[derive(Serialize)]
pub struct AffectedSymbol {
    pub id: String,
    pub file: PathBuf,
    pub line: usize,
    pub hops: usize,
    pub is_test: bool,
}

#[derive(Serialize)]
pub struct AffectedFile {
    pub file: PathBuf,
    pub is_test: bool,
    pub symbols: usize,
}

/// How many entries each capped list dropped; all zero means nothing was cut.
#[derive(Serialize, Default)]
pub struct MoreCounts {
    pub symbols: usize,
    pub files: usize,
    pub tests: usize,
}

#[derive(Serialize, Default)]
pub struct EdgeSourceCounts {
    pub scip: usize,
    pub heuristic: usize,
}

#[derive(Serialize)]
pub struct ImpactReport {
    pub status: ImpactStatus,
    pub target: String,
    pub target_kind: &'static str,
    pub depth: usize,
    /// More callers exist beyond `depth`; raising `depth` may surface them.
    pub depth_truncated: bool,
    pub start_symbols: usize,
    pub affected_symbol_count: usize,
    pub affected_file_count: usize,
    pub affected_test_count: usize,
    /// Affected callers with no symbol node (a synthetic `<module-level callback @N>` id); they
    /// are listed in `symbols`/`files`/`tests` with the call site's file and line.
    pub module_level_callers: usize,
    /// Edges walked, by who resolved them.
    pub edge_sources: EdgeSourceCounts,
    /// Unresolved call sites that plausibly call a queried or affected function (a bare name
    /// the resolver found ambiguous, or `pkg.Name` where `pkg` matches the target's package);
    /// any may be a further caller, so a nonzero count makes the answer `partial`.
    pub unresolved_count: usize,
    /// Unresolved call sites sharing only the callee's last name (`x.Run()`); too common to
    /// trust, so informational only and never downgrades `status`.
    pub possible_unresolved_count: usize,
    pub symbols: Vec<AffectedSymbol>,
    pub files: Vec<AffectedFile>,
    /// Affected symbols that live in test files.
    pub tests: Vec<AffectedSymbol>,
    pub more: MoreCounts,
    /// Human-readable "+N more" tail, present only when something was cut.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tail: Option<String>,
    /// What this answer could not check; empty only for a complete answer.
    pub not_checked: Vec<String>,
    pub hint: Option<String>,
}

/// Whether `rel` (repo-relative) looks like a test file in a language the call graph covers.
pub fn is_test_path(rel: &Path) -> bool {
    let name = rel.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.ends_with("_test.go")
        || name == "tests.rs"
        || [".test.", ".spec."].iter().any(|m| name.contains(m))
        || rel.components().any(|c| {
            matches!(
                c.as_os_str().to_str(),
                Some("tests" | "test" | "__tests__" | "benches")
            )
        })
}

fn call_graph_language(file: &Path) -> bool {
    matches!(
        file.extension().and_then(|e| e.to_str()),
        Some("go" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs")
    )
}

fn is_rust(file: &Path) -> bool {
    file.extension().is_some_and(|e| e == "rs")
}

fn relative<'a>(model: &ArchModel, file: &'a Path) -> &'a Path {
    file.strip_prefix(&model.repo_root).unwrap_or(file)
}

/// Drops `.` components and folds `dir/..` pairs without touching the filesystem.
fn lexically_normalized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir
                if matches!(out.components().next_back(), Some(Component::Normal(_))) =>
            {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn all_symbols(model: &ArchModel) -> impl Iterator<Item = &SymbolNode> {
    model.packages.values().flat_map(|p| p.symbols.iter())
}

fn empty_report(
    status: ImpactStatus,
    target: &ImpactTarget,
    depth: usize,
    hint: String,
) -> ImpactReport {
    let (target_kind, name) = match target {
        ImpactTarget::Symbol(s) => ("symbol", *s),
        ImpactTarget::File(f) => ("file", *f),
    };
    ImpactReport {
        status,
        target: name.to_string(),
        target_kind,
        depth,
        depth_truncated: false,
        start_symbols: 0,
        affected_symbol_count: 0,
        affected_file_count: 0,
        affected_test_count: 0,
        module_level_callers: 0,
        edge_sources: EdgeSourceCounts::default(),
        unresolved_count: 0,
        possible_unresolved_count: 0,
        symbols: Vec::new(),
        files: Vec::new(),
        tests: Vec::new(),
        more: MoreCounts::default(),
        tail: None,
        not_checked: Vec::new(),
        hint: Some(hint),
    }
}

/// Resolves `target` to start symbols, or the terminal report explaining why it cannot.
fn resolve_starts<'m>(
    model: &'m ArchModel,
    target: &ImpactTarget,
    depth: usize,
) -> Result<Vec<&'m SymbolNode>, Box<ImpactReport>> {
    let fail = |status, hint: String| Err(Box::new(empty_report(status, target, depth, hint)));
    let starts: Vec<&SymbolNode> = match target {
        ImpactTarget::Symbol(id) => all_symbols(model).filter(|s| s.id == *id).collect(),
        ImpactTarget::File(f) => {
            let wanted = lexically_normalized(Path::new(f));
            all_symbols(model)
                .filter(|s| {
                    lexically_normalized(relative(model, &s.file)) == relative(model, &wanted)
                })
                .collect()
        }
    };
    if starts.is_empty() {
        let pruned = matches!(target, ImpactTarget::Symbol(id) if model.pruning.pruned_symbol_ids.iter().any(|p| p == id));
        let hint = if pruned {
            "symbol exists but was pruned as private; retry with include_private: true"
        } else {
            "no symbol matched: use an id from list_architecture_symbols, or a repo-relative file path"
        };
        return fail(ImpactStatus::NotFound, hint.to_string());
    }
    let rust_with_edges = model
        .call_edges
        .iter()
        .any(|e| e.source == EdgeSource::Scip);
    let supported =
        |s: &&SymbolNode| call_graph_language(&s.file) || (is_rust(&s.file) && rust_with_edges);
    if !starts.iter().any(supported) {
        let hint = if starts.iter().any(|s| is_rust(&s.file)) {
            "Rust has call edges only with a SCIP index (`rust-analyzer scip`, see docs/scip-overlay.md); none is configured"
        } else {
            "call edges exist for Go, TypeScript and JavaScript only"
        };
        return fail(ImpactStatus::Unsupported, hint.to_string());
    }
    Ok(starts)
}

/// Reverse-walks call edges from the target's symbols, at most `depth` hops, and caps each
/// returned list at `limit` entries.
pub fn compute_impact(
    model: &ArchModel,
    target: ImpactTarget,
    depth: usize,
    limit: usize,
) -> ImpactReport {
    let starts = match resolve_starts(model, &target, depth) {
        Ok(s) => s,
        Err(report) => return *report,
    };
    let mut by_callee: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, e) in model.call_edges.iter().enumerate() {
        if e.resolved {
            by_callee.entry(e.to.as_str()).or_default().push(i);
        }
    }

    let mut hops: BTreeMap<String, usize> = BTreeMap::new();
    let mut call_sites: HashMap<&str, (&Path, usize)> = HashMap::new();
    // A file target reports its own symbols too when another symbol of the file calls
    // them (a signature change breaks same-file callers); a symbol target never reports itself.
    let mut frontier: Vec<&str> = starts.iter().map(|s| s.id.as_str()).collect();
    let mut seen: HashSet<&str> = match target {
        ImpactTarget::Symbol(_) => frontier.iter().copied().collect(),
        ImpactTarget::File(_) => HashSet::new(),
    };
    let mut sources = EdgeSourceCounts::default();
    let mut depth_truncated = false;
    for hop in 1..=depth {
        let mut next: Vec<&str> = Vec::new();
        for node in &frontier {
            for &i in by_callee.get(node).into_iter().flatten() {
                let e = &model.call_edges[i];
                match e.source {
                    EdgeSource::Scip => sources.scip += 1,
                    EdgeSource::Heuristic => sources.heuristic += 1,
                }
                if seen.insert(e.from.as_str()) {
                    hops.insert(e.from.clone(), hop);
                    call_sites.insert(e.from.as_str(), (e.file.as_path(), e.line));
                    next.push(e.from.as_str());
                }
            }
        }
        if next.is_empty() {
            break;
        }
        if hop == depth {
            depth_truncated = next.iter().any(|n| {
                by_callee.get(n).is_some_and(|edges| {
                    edges
                        .iter()
                        .any(|&i| !seen.contains(model.call_edges[i].from.as_str()))
                })
            });
        }
        frontier = next;
    }

    let index: HashMap<&str, &SymbolNode> =
        all_symbols(model).map(|s| (s.id.as_str(), s)).collect();
    let mut module_level_callers = 0;
    let mut affected: Vec<AffectedSymbol> = hops
        .iter()
        .filter_map(|(id, &h)| {
            // A caller with no symbol node (module-level callback) falls back to its call site.
            let (file, line) = match index.get(id.as_str()) {
                Some(sym) => (sym.file.as_path(), sym.line),
                None => {
                    module_level_callers += 1;
                    *call_sites.get(id.as_str())?
                }
            };
            let rel = relative(model, file).to_path_buf();
            Some(AffectedSymbol {
                id: id.clone(),
                is_test: is_test_path(&rel),
                file: rel,
                line,
                hops: h,
            })
        })
        .collect();
    affected.sort_by(|a, b| (a.hops, &a.id).cmp(&(b.hops, &b.id)));

    let mut per_file: BTreeMap<&Path, (bool, usize)> = BTreeMap::new();
    for s in &affected {
        per_file.entry(&s.file).or_insert((s.is_test, 0)).1 += 1;
    }
    let mut files: Vec<AffectedFile> = per_file
        .into_iter()
        .map(|(f, (is_test, symbols))| AffectedFile {
            file: f.to_path_buf(),
            is_test,
            symbols,
        })
        .collect();
    files.sort_by(|a, b| b.symbols.cmp(&a.symbols).then_with(|| a.file.cmp(&b.file)));

    let (unresolved_count, possible_unresolved_count) = count_unresolved(
        model,
        starts
            .iter()
            .map(|s| s.id.as_str())
            .chain(affected.iter().map(|a| a.id.as_str())),
    );

    let tests_all: Vec<&AffectedSymbol> = affected.iter().filter(|s| s.is_test).collect();
    let (symbol_total, file_total, test_total) = (affected.len(), files.len(), tests_all.len());
    let tests: Vec<AffectedSymbol> = tests_all
        .iter()
        .take(limit)
        .map(|s| clone_symbol(s))
        .collect();
    affected.truncate(limit);
    files.truncate(limit);
    let more = MoreCounts {
        symbols: symbol_total - affected.len(),
        files: file_total - files.len(),
        tests: test_total - tests.len(),
    };
    let tail = (more.symbols + more.files + more.tests > 0).then(|| {
        format!(
            "+{} more symbols, +{} more files, +{} more tests not shown (raise `limit`)",
            more.symbols, more.files, more.tests
        )
    });

    let mut not_checked = Vec::new();
    if unresolved_count > 0 {
        not_checked.push(format!("{unresolved_count} unresolved call site(s) plausibly call an affected function; they may be further callers"));
    }
    if depth_truncated {
        not_checked.push(format!("callers beyond {depth} hop(s); raise `depth`"));
    }
    let parse_errors = model.pruning.files_with_parse_errors.len();
    if parse_errors > 0 {
        not_checked.push(format!(
            "{parse_errors} file(s) failed to parse and contribute no edges"
        ));
    }
    let skipped = model.pruning.private_symbols_skipped;
    if !model.pruning.include_private && skipped > 0 {
        not_checked.push(format!(
            "{skipped} private symbols were skipped (include_private: false); callers among them are missing, so the answer is a lower bound; retry with include_private: true"
        ));
    }
    let status = if not_checked.is_empty() {
        ImpactStatus::Ok
    } else {
        ImpactStatus::Partial
    };
    let (target_kind, name) = match target {
        ImpactTarget::Symbol(s) => ("symbol", s),
        ImpactTarget::File(f) => ("file", f),
    };
    ImpactReport {
        status,
        target: name.to_string(),
        target_kind,
        depth,
        depth_truncated,
        start_symbols: starts.len(),
        affected_symbol_count: symbol_total,
        affected_file_count: file_total,
        affected_test_count: test_total,
        module_level_callers,
        edge_sources: sources,
        unresolved_count,
        possible_unresolved_count,
        symbols: affected,
        files,
        tests,
        more,
        tail,
        hint: (status == ImpactStatus::Partial)
            .then(|| "treat the lists as a lower bound; see not_checked".to_string()),
        not_checked,
    }
}

fn clone_symbol(s: &AffectedSymbol) -> AffectedSymbol {
    AffectedSymbol {
        id: s.id.clone(),
        file: s.file.clone(),
        line: s.line,
        hops: s.hops,
        is_test: s.is_test,
    }
}

/// Splits unresolved, non-external call edges that name one of `ids` into
/// `(plausible, name_only)`. A bare call to a function is plausible (the resolver only leaves a
/// bare name unresolved when it is ambiguous); a `pkg.Name` call to a function is plausible when
/// `pkg` is the target package's last path segment; anything else matching by name alone
/// (method receivers, other qualifiers) is `name_only`.
fn count_unresolved<'a>(model: &ArchModel, ids: impl Iterator<Item = &'a str>) -> (usize, usize) {
    struct Target<'a> {
        package_leaf: &'a str,
        is_function: bool,
    }
    let mut by_name: HashMap<&str, Vec<Target>> = HashMap::new();
    for id in ids {
        let (pkg, local) = id.split_once("::").unwrap_or(("", id));
        by_name.entry(last_name(id)).or_default().push(Target {
            package_leaf: pkg.rsplit('/').next().unwrap_or(pkg),
            is_function: !local.contains('.'),
        });
    }
    let (mut plausible, mut name_only) = (0, 0);
    for e in model
        .call_edges
        .iter()
        .filter(|e| !e.resolved && !e.external)
    {
        let Some(targets) = by_name.get(last_name(&e.to)) else {
            continue;
        };
        let qualifier =
            e.to.rsplit_once('.')
                .map(|(q, _)| q.rsplit('.').next().unwrap_or(q));
        let is_plausible = targets
            .iter()
            .any(|t| t.is_function && qualifier.is_none_or(|q| q == t.package_leaf));
        if is_plausible {
            plausible += 1;
        } else {
            name_only += 1;
        }
    }
    (plausible, name_only)
}

fn last_name(text: &str) -> &str {
    text.rsplit(['.', ':']).next().unwrap_or(text).trim()
}
