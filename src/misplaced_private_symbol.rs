//! Single-caller-file affinity: an unexported Go package-level function declared in file F
//! whose resolved, non-test callers all sit in exactly one other file G of the same package,
//! with no caller in F. Advisory placement hint ("move it next to its only caller").
//! Pre-registered protocol and results: `docs/misplaced-private-symbol-false-positives.md`.
//!
//! Scope (Go functions only; methods are out because the owning type's file wins and
//! method-set satisfaction is not in the model):
//! - Every suppression only removes findings. Callers the call graph cannot see are treated
//!   as disqualifying: value references (`used_as_value`), any unresolved call edge whose
//!   callee name matches, and a raw word scan of every `.go` file in the package directory
//!   (generated and test files included; `ArchModel` skips generated files, so a generated
//!   caller is invisible to `call_edges`).
//! - F is the stronger home when `f`'s signature mentions a type declared in F, or when F
//!   declares nothing else.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;

use crate::arch_model::{ArchModel, SymbolKind, SymbolNode};
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checkers::is_test_file;
use crate::config::ArchitectureConfig;

const NEVER_MOVED: &[&str] = &["main", "init"];
const EXCLUDED_DIRS: &[&str] = &["testdata", "vendor", "third_party"];
const MAX_SIGNATURE_LINES: usize = 12;
const MAX_NAMED_CALLERS: usize = 3;
const REGISTRY_FANOUT: usize = 4;

pub struct MisplacedPrivateSymbolChecker;

impl ArchModelChecker for MisplacedPrivateSymbolChecker {
    fn name(&self) -> &str {
        "misplaced-private-symbol"
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        misplaced_findings_for_model(model)
    }
}

fn word_regex() -> &'static Regex {
    static WORD_RE: OnceLock<Regex> = OnceLock::new();
    WORD_RE.get_or_init(|| Regex::new(r"[A-Za-z_][A-Za-z0-9_]*").unwrap())
}

fn is_go(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "go")
}

fn rel<'a>(model: &ArchModel, path: &'a Path) -> &'a Path {
    path.strip_prefix(&model.repo_root).unwrap_or(path)
}

fn in_excluded_dir(model: &ArchModel, path: &Path) -> bool {
    rel(model, path)
        .components()
        .any(|c| EXCLUDED_DIRS.iter().any(|d| c.as_os_str() == *d))
}

fn last_segment(text: &str) -> &str {
    text.rsplit_once('.').map_or(text, |(_, last)| last)
}

/// Function name of a caller symbol id (`pkg::name` or `pkg::Type.name`).
fn caller_display(id: &str) -> &str {
    id.rsplit_once("::").map_or(id, |(_, tail)| tail)
}

/// Words of every `.go` file in a directory, per file, loaded on demand.
#[derive(Default)]
struct DirWords {
    dirs: HashMap<PathBuf, Vec<(PathBuf, HashSet<String>)>>,
}

impl DirWords {
    fn files(&mut self, dir: &Path) -> &Vec<(PathBuf, HashSet<String>)> {
        self.dirs.entry(dir.to_path_buf()).or_insert_with(|| {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return Vec::new();
            };
            let mut out = Vec::new();
            for entry in entries.flatten() {
                let path = entry.path();
                if !is_go(&path) {
                    continue;
                }
                let Ok(content) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let words = word_regex()
                    .find_iter(&content)
                    .map(|m| m.as_str().to_string())
                    .collect();
                out.push((path, words));
            }
            out
        })
    }

    /// Another file of the directory (not `f`, not `g`) mentions `name`.
    fn mentioned_elsewhere(&mut self, dir: &Path, name: &str, f: &Path, g: &Path) -> bool {
        self.files(dir)
            .iter()
            .any(|(path, words)| path != f && path != g && words.contains(name))
    }
}

/// True when `f`'s signature or body mentions a type declared in the same file — that file
/// is the function's stronger home (constructors, helpers of a type).
fn mentions_local_type(symbol: &SymbolNode, local_types: &BTreeSet<&str>) -> bool {
    if local_types.is_empty() {
        return false;
    }
    let Ok(source) = std::fs::read_to_string(&symbol.file) else {
        return true;
    };
    let end = symbol.end_line.unwrap_or(symbol.line + MAX_SIGNATURE_LINES);
    let text: String = source
        .lines()
        .skip(symbol.line.saturating_sub(1))
        .take(end.saturating_sub(symbol.line) + 1)
        .collect::<Vec<_>>()
        .join("\n");
    // Drop the function's own name so a type named like it does not self-match.
    let text = text.replacen(symbol.name.as_str(), "", 1);
    word_regex()
        .find_iter(&text)
        .any(|w| local_types.contains(w.as_str()))
}

/// Words of an identifier or file stem, lowercased and de-pluralised, minus generic words.
fn name_tokens(name: &str) -> BTreeSet<String> {
    const GENERIC: &[&str] = &[
        "new", "get", "set", "is", "has", "with", "to", "from", "make", "build", "the", "for",
        "of", "in", "and", "helper", "util", "common", "type", "misc", "impl", "internal", "ce",
        "oss", "ent", "unix", "linux", "windows", "darwin", "test",
    ];
    let mut tokens = BTreeSet::new();
    let mut word = String::new();
    let mut flush = |word: &mut String| {
        if word.is_empty() {
            return;
        }
        let mut w = std::mem::take(word).to_lowercase();
        if w.len() > 3 && w.ends_with('s') {
            w.pop();
        }
        if !GENERIC.contains(&w.as_str()) {
            tokens.insert(w);
        }
    };
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            flush(&mut word);
            continue;
        }
        let boundary = c.is_uppercase()
            && i > 0
            && (chars[i - 1].is_lowercase() || chars.get(i + 1).is_some_and(|n| n.is_lowercase()));
        if boundary {
            flush(&mut word);
        }
        word.push(c);
    }
    flush(&mut word);
    tokens
}

/// F is lexically tied to `f`: F's file stem shares a word with it, or another symbol in F
/// shares at least two words with it (`releaseTableReaderSpec` next to `NewTableReaderSpec`).
fn lexically_tied_to_file(symbol: &SymbolNode, siblings: &[(String, BTreeSet<String>)]) -> bool {
    let own = name_tokens(&symbol.name);
    if own.is_empty() {
        return false;
    }
    let stem = symbol
        .file
        .file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    if !own.is_disjoint(&name_tokens(&stem)) {
        return true;
    }
    siblings
        .iter()
        .any(|(name, tokens)| *name != symbol.name && own.intersection(tokens).count() >= 2)
}

/// `//go:build` or `// +build` in the header: a platform or edition variant, whose sibling
/// file defines the same names under another constraint.
fn has_build_constraint(path: &Path) -> bool {
    let Ok(source) = std::fs::read_to_string(path) else {
        return true;
    };
    source
        .lines()
        .take_while(|l| !l.starts_with("package "))
        .any(|l| l.starts_with("//go:build") || l.starts_with("// +build"))
}

/// The sole caller functions call at least `REGISTRY_FANOUT` private functions defined in
/// distinct files: a registration or dispatch list, where one file per unit is the layout.
fn is_registry_caller(
    callers: &[&str],
    symbols_by_id: &HashMap<&str, &SymbolNode>,
    edges_from: &HashMap<&str, Vec<&str>>,
) -> bool {
    callers.iter().any(|caller| {
        let files: BTreeSet<&Path> = edges_from
            .get(caller)
            .into_iter()
            .flatten()
            .filter_map(|id| symbols_by_id.get(id))
            .filter(|s| !s.exported && s.kind == SymbolKind::Function)
            .map(|s| s.file.as_path())
            .collect();
        files.len() >= REGISTRY_FANOUT
    })
}

fn is_candidate(model: &ArchModel, symbol: &SymbolNode) -> bool {
    !symbol.exported
        && symbol.kind == SymbolKind::Function
        && !symbol.used_as_value
        && is_go(&symbol.file)
        && !is_test_file(rel(model, &symbol.file))
        && !NEVER_MOVED.contains(&symbol.name.as_str())
        && !in_excluded_dir(model, &symbol.file)
}

/// A call to an unexported package-level function can only be a bare `name(...)` call;
/// the resolver also maps `recv.name()` onto a same-named function, so verify the text.
fn is_bare_call_at(lines: &mut LineCache, edge: &crate::arch_model::CallEdge, name: &str) -> bool {
    let Some(line) = lines.line(&edge.file, edge.line) else {
        return false;
    };
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    let mut bare = false;
    let mut from = 0;
    while let Some(pos) = line[from..].find(name) {
        let start = from + pos;
        let end = start + name.len();
        from = end;
        let before = line[..start].chars().next_back();
        let called = line[end..].starts_with('(');
        if !called || before.is_some_and(ident) {
            continue;
        }
        if before == Some('.') {
            return false;
        }
        bare = true;
    }
    bare
}

#[derive(Default)]
struct LineCache {
    files: HashMap<PathBuf, Vec<String>>,
}

impl LineCache {
    fn line(&mut self, path: &Path, line: usize) -> Option<&str> {
        let lines = self.files.entry(path.to_path_buf()).or_insert_with(|| {
            std::fs::read_to_string(path)
                .map(|s| s.lines().map(str::to_string).collect())
                .unwrap_or_default()
        });
        lines.get(line.checked_sub(1)?).map(String::as_str)
    }
}

struct Callers {
    file: PathBuf,
    names: BTreeSet<String>,
    ids: BTreeSet<String>,
}

/// Non-test resolved callers grouped by file; `None` unless exactly one file other than
/// `symbol_file` holds all of them (and at least one exists).
fn single_caller_file(
    model: &ArchModel,
    symbol: &SymbolNode,
    edges: &[&crate::arch_model::CallEdge],
    lines: &mut LineCache,
) -> Option<Callers> {
    let mut file: Option<&Path> = None;
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    for edge in edges {
        if edge.from == symbol.id || is_test_file(rel(model, &edge.file)) {
            continue;
        }
        if !is_bare_call_at(lines, edge, &symbol.name) {
            return None;
        }
        if edge.file == symbol.file {
            return None;
        }
        match file {
            None => file = Some(&edge.file),
            Some(existing) if existing == edge.file => {}
            Some(_) => return None,
        }
        names.insert(caller_display(&edge.from).to_string());
        ids.insert(edge.from.clone());
    }
    file.map(|file| Callers {
        file: file.to_path_buf(),
        names,
        ids,
    })
}

fn finding_for(model: &ArchModel, symbol: &SymbolNode, callers: &Callers) -> ArchFinding {
    let g = rel(model, &callers.file).display().to_string();
    let f = symbol
        .file
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let shown: Vec<String> = callers
        .names
        .iter()
        .take(MAX_NAMED_CALLERS)
        .map(|n| format!("`{n}`"))
        .collect();
    let more = callers.names.len().saturating_sub(MAX_NAMED_CALLERS);
    let mut who = shown.join(", ");
    if more > 0 {
        who.push_str(&format!(" and {more} more"));
    }
    ArchFinding {
        related_files: vec![callers.file.clone()],
        file: Some(symbol.file.clone()),
        line: Some(symbol.line),
        message: format!(
            "[misplaced-private-symbol] private function `{}` in {f} is called only from \
             {g} (by {who}) and nowhere in its own file — consider moving it next to its \
             only caller (advisory)",
            symbol.name
        ),
        severity_override: None,
        operation: None,
    }
}

fn misplaced_findings_for_model(model: &ArchModel) -> Vec<ArchFinding> {
    let mut edges_to: HashMap<&str, Vec<&crate::arch_model::CallEdge>> = HashMap::new();
    let mut unresolved_names: HashSet<&str> = HashSet::new();
    for edge in &model.call_edges {
        if edge.resolved {
            edges_to.entry(edge.to.as_str()).or_default().push(edge);
        } else {
            unresolved_names.insert(last_segment(&edge.to));
        }
    }
    let mut symbols_per_file: HashMap<&Path, usize> = HashMap::new();
    let mut types_per_file: HashMap<&Path, BTreeSet<&str>> = HashMap::new();
    for symbol in model.packages.values().flat_map(|p| p.symbols.iter()) {
        *symbols_per_file.entry(symbol.file.as_path()).or_default() += 1;
        if matches!(symbol.kind, SymbolKind::Type | SymbolKind::Interface) {
            types_per_file
                .entry(symbol.file.as_path())
                .or_default()
                .insert(symbol.name.as_str());
        }
    }

    let symbols_by_id: HashMap<&str, &SymbolNode> = model
        .packages
        .values()
        .flat_map(|p| p.symbols.iter())
        .map(|s| (s.id.as_str(), s))
        .collect();
    let mut edges_from: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in model.call_edges.iter().filter(|e| e.resolved) {
        edges_from
            .entry(edge.from.as_str())
            .or_default()
            .push(edge.to.as_str());
    }
    let mut names_per_file: HashMap<&Path, Vec<(String, BTreeSet<String>)>> = HashMap::new();
    for symbol in symbols_by_id.values() {
        names_per_file
            .entry(symbol.file.as_path())
            .or_default()
            .push((symbol.name.clone(), name_tokens(&symbol.name)));
    }
    let mut build_tags: HashMap<PathBuf, bool> = HashMap::new();
    let empty_types = BTreeSet::new();
    let mut dir_words = DirWords::default();
    let mut lines = LineCache::default();
    let mut findings = Vec::new();
    for symbol in model
        .packages
        .values()
        .flat_map(|p| p.symbols.iter())
        .filter(|s| is_candidate(model, s))
    {
        let Some(edges) = edges_to.get(symbol.id.as_str()) else {
            continue;
        };
        if unresolved_names.contains(symbol.name.as_str())
            || symbols_per_file
                .get(symbol.file.as_path())
                .copied()
                .unwrap_or(0)
                <= 1
        {
            continue;
        }
        let Some(callers) = single_caller_file(model, symbol, edges, &mut lines) else {
            continue;
        };
        if in_excluded_dir(model, &callers.file) {
            continue;
        }
        let local_types = types_per_file
            .get(symbol.file.as_path())
            .unwrap_or(&empty_types);
        if mentions_local_type(symbol, local_types)
            || lexically_tied_to_file(symbol, &names_per_file[symbol.file.as_path()])
        {
            continue;
        }
        let caller_ids: Vec<&str> = callers.ids.iter().map(String::as_str).collect();
        if is_registry_caller(&caller_ids, &symbols_by_id, &edges_from) {
            continue;
        }
        if [&symbol.file, &callers.file].into_iter().any(|p| {
            *build_tags
                .entry(p.clone())
                .or_insert_with(|| has_build_constraint(p))
        }) {
            continue;
        }
        let Some(dir) = symbol.file.parent() else {
            continue;
        };
        if dir_words.mentioned_elsewhere(dir, &symbol.name, &symbol.file, &callers.file) {
            continue;
        }
        findings.push(finding_for(model, symbol, &callers));
    }
    findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::PruneConfig;
    use crate::hierarchy_checks::fixtures::OnDisk;

    fn model_on_disk(label: &str, files: Vec<(&str, &str)>) -> OnDisk {
        let dir = crate::test_support::unique_temp_dir(label);
        let paths: Vec<PathBuf> = files
            .into_iter()
            .map(|(name, src)| {
                let path = dir.join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, src).unwrap();
                path
            })
            .collect();
        let model = crate::arch_model::build_model_from_files(
            &dir,
            &paths,
            &PruneConfig {
                include_private: true,
            },
        )
        .unwrap();
        OnDisk { model, _dir: dir }
    }

    const F_FILE: &str =
        "package p\n\nfunc keep() int { return 1 }\n\nfunc helper() int { return 2 }\n";

    fn findings(label: &str, files: Vec<(&str, &str)>) -> Vec<ArchFinding> {
        let on_disk = model_on_disk(label, files);
        misplaced_findings_for_model(&on_disk.model)
    }

    #[test]
    fn flags_private_function_called_only_from_one_other_file() {
        let found = findings(
            "misplaced-flags",
            vec![
                ("f.go", F_FILE),
                ("g.go", "package p\n\nfunc user() int { return helper() }\n"),
            ],
        );
        assert_eq!(found.len(), 1, "got: {found:?}");
        assert!(found[0].message.contains("`helper`"), "{found:?}");
        assert!(found[0].message.contains("g.go"), "{found:?}");
        assert!(found[0].message.contains("`user`"), "{found:?}");
    }

    #[test]
    fn does_not_flag_when_callers_span_two_other_files() {
        let found = findings(
            "misplaced-two-files",
            vec![
                ("f.go", F_FILE),
                ("g.go", "package p\n\nfunc a() int { return helper() }\n"),
                ("h.go", "package p\n\nfunc b() int { return helper() }\n"),
            ],
        );
        assert!(found.is_empty(), "got: {found:?}");
    }

    #[test]
    fn does_not_flag_when_the_defining_file_also_calls_it() {
        let found = findings(
            "misplaced-own-caller",
            vec![
                (
                    "f.go",
                    "package p\n\nfunc keep() int { return helper() }\n\nfunc helper() int { return 2 }\n",
                ),
                ("g.go", "package p\n\nfunc user() int { return helper() }\n"),
            ],
        );
        assert!(found.is_empty(), "got: {found:?}");
    }

    #[test]
    fn does_not_flag_an_exported_function() {
        let found = findings(
            "misplaced-exported",
            vec![
                (
                    "f.go",
                    "package p\n\nfunc keep() int { return 1 }\n\nfunc Helper() int { return 2 }\n",
                ),
                ("g.go", "package p\n\nfunc user() int { return Helper() }\n"),
            ],
        );
        assert!(found.is_empty(), "got: {found:?}");
    }

    #[test]
    fn does_not_flag_a_function_referenced_as_a_value() {
        let found = findings(
            "misplaced-value-ref",
            vec![
                ("f.go", F_FILE),
                (
                    "g.go",
                    "package p\n\nvar table = map[string]func() int{\"a\": helper}\n\nfunc user() int { return helper() }\n",
                ),
            ],
        );
        assert!(found.is_empty(), "got: {found:?}");
    }

    #[test]
    fn does_not_flag_when_the_only_other_file_is_a_test() {
        let found = findings(
            "misplaced-test-caller",
            vec![
                ("f.go", F_FILE),
                ("f_test.go", "package p\n\nfunc TestHelper() { helper() }\n"),
            ],
        );
        assert!(found.is_empty(), "got: {found:?}");
    }

    #[test]
    fn does_not_flag_when_a_generated_file_in_the_package_mentions_the_name() {
        let found = findings(
            "misplaced-generated-caller",
            vec![
                ("f.go", F_FILE),
                ("g.go", "package p\n\nfunc user() int { return helper() }\n"),
                (
                    "zz_generated.go",
                    "// Code generated by gen. DO NOT EDIT.\npackage p\n\nfunc gen() int { return helper() }\n",
                ),
            ],
        );
        assert!(found.is_empty(), "got: {found:?}");
    }

    #[test]
    fn does_not_flag_when_the_defining_file_holds_only_that_function() {
        let found = findings(
            "misplaced-single-symbol",
            vec![
                ("f.go", "package p\n\nfunc helper() int { return 2 }\n"),
                ("g.go", "package p\n\nfunc user() int { return helper() }\n"),
            ],
        );
        assert!(found.is_empty(), "got: {found:?}");
    }

    #[test]
    fn does_not_flag_a_function_whose_signature_uses_a_type_declared_in_its_file() {
        let found = findings(
            "misplaced-local-type",
            vec![
                (
                    "f.go",
                    "package p\n\ntype widget struct{ n int }\n\nfunc newWidget(n int) *widget { return &widget{n} }\n",
                ),
                (
                    "g.go",
                    "package p\n\nfunc user() *widget { return newWidget(1) }\n",
                ),
            ],
        );
        assert!(found.is_empty(), "got: {found:?}");
    }

    #[test]
    fn does_not_flag_when_a_qualified_call_with_the_same_name_resolved_to_it() {
        let found = findings(
            "misplaced-unresolved",
            vec![
                ("f.go", F_FILE),
                (
                    "g.go",
                    "package p\n\nfunc user(x iface) int { x.helper(); return helper() }\n",
                ),
            ],
        );
        assert!(found.is_empty(), "got: {found:?}");
    }

    #[test]
    fn does_not_flag_a_private_method() {
        let found = findings(
            "misplaced-method",
            vec![
                (
                    "f.go",
                    "package p\n\ntype T struct{}\n\nfunc (t T) helper() int { return 2 }\n\nfunc keep() int { return 1 }\n",
                ),
                (
                    "g.go",
                    "package p\n\nfunc user(t T) int { return t.helper() }\n",
                ),
            ],
        );
        assert!(found.is_empty(), "got: {found:?}");
    }

    #[test]
    fn names_at_most_three_callers_and_counts_the_rest() {
        let found = findings(
            "misplaced-many-callers",
            vec![
                ("f.go", F_FILE),
                (
                    "g.go",
                    "package p\n\nfunc a() int { return helper() }\nfunc b() int { return helper() }\nfunc c() int { return helper() }\nfunc d() int { return helper() }\n",
                ),
            ],
        );
        assert_eq!(found.len(), 1, "got: {found:?}");
        assert!(found[0].message.contains("and 1 more"), "{found:?}");
    }
}
