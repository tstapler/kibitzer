//! Fowler's Remove Setting Method (Go, TS/JS, Java, Kotlin): a `Set*`/`set*` method that writes one receiver
//! field, makes no calls, and is never called or only called from constructors. Callers match
//! by callee name alone (over-counts, so fewer findings). Skips exported setters outside
//! `internal/`, test files, and types with an `implements` edge. See docs/remove-setting-method.md.
//! Outside Go, call edges are partial (unresolved receivers produce none), so a finding also
//! needs every textual mention of the setter name to be accounted for by an edge or a
//! declaration; a TS/JS method is never `exported`, so its owning type's flag stands in.
//! Rust is the separate `remove-setting-method-rust` (`rust.rs`): Rust has no call edges.

mod rust;
pub use rust::RemoveSettingMethodRustChecker;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::arch_model::{AccessKind, ArchModel, SymbolKind, SymbolNode};
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checker::Language;
use crate::checkers::is_test_file;
use crate::config::ArchitectureConfig;
use crate::middle_man::{implementer_type_ids, implements_declared_interface};
use crate::model_arm::ModelArm;

const CONSTRUCTOR_PREFIXES: [&str; 2] = ["New", "new"];
const SETTER_PREFIXES: [&str; 2] = ["Set", "set"];

pub struct RemoveSettingMethodChecker;

impl ArchModelChecker for RemoveSettingMethodChecker {
    fn name(&self) -> &str {
        "remove-setting-method"
    }

    /// Unexported setters (`setFoo`) are the main subject; without this the model prunes them.
    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let symbols_by_id: HashMap<&str, &SymbolNode> = model
            .packages
            .values()
            .flat_map(|pkg| pkg.symbols.iter())
            .map(|s| (s.id.as_str(), s))
            .collect();
        let implementers = implementer_type_ids(model);
        let makes_calls: HashSet<&str> = model.call_edges.iter().map(|e| e.from.as_str()).collect();
        let writes = single_field_writers(model);
        let callers_by_name = callers_by_callee_name(model, &symbols_by_id);
        let exported_types: HashSet<&str> = symbols_by_id
            .values()
            .filter(|s| s.kind == SymbolKind::Type && s.exported)
            .map(|s| s.id.as_str())
            .collect();
        let mut mentions = Mentions::new(model);

        let mut findings: Vec<ArchFinding> = model
            .packages
            .values()
            .flat_map(|pkg| pkg.symbols.iter().map(move |s| (pkg.path.as_str(), s)))
            .filter(|(pkg_path, sym)| {
                is_candidate(pkg_path, sym, &model.repo_root, &implementers)
                    && !makes_calls.contains(sym.id.as_str())
                    && !exported_owner(sym, &exported_types)
            })
            .filter_map(|(pkg_path, sym)| {
                let field = writes.get(sym.id.as_str())?;
                let callers = callers_by_name.get(sym.name.as_str());
                let callers = callers.map_or(&[][..], Vec::as_slice);
                let unaccounted = !is_go(sym) && mentions.exceed(&sym.name, callers.len());
                if unaccounted {
                    return None;
                }
                finding_for(pkg_path, sym, field, callers)
            })
            .collect();
        findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        findings
    }
}

/// `method id -> field name` for every method whose only field accesses are writes to one field.
fn single_field_writers(model: &ArchModel) -> HashMap<&str, &str> {
    let mut accesses: HashMap<&str, Vec<(&str, AccessKind)>> = HashMap::new();
    for edge in &model.field_accesses {
        accesses
            .entry(edge.from.as_str())
            .or_default()
            .push((edge.to.as_str(), edge.access));
    }
    accesses
        .into_iter()
        .filter_map(|(method, edges)| {
            let (field, _) = edges.first()?;
            let only_writes_one_field = edges
                .iter()
                .all(|(f, kind)| f == field && *kind == AccessKind::Write);
            only_writes_one_field
                .then(|| (method, field.rsplit_once('.').map_or(*field, |(_, f)| f)))
        })
        .collect()
}

/// `callee name -> caller symbols`, keyed by the callee's last path segment. A caller with no
/// `SymbolNode` (e.g. a func literal) is kept as `None` so it still counts as a non-constructor.
fn callers_by_callee_name<'a>(
    model: &'a ArchModel,
    symbols_by_id: &HashMap<&'a str, &'a SymbolNode>,
) -> HashMap<&'a str, Vec<Option<&'a SymbolNode>>> {
    let mut map: HashMap<&str, Vec<Option<&SymbolNode>>> = HashMap::new();
    for edge in &model.call_edges {
        let callee = edge
            .to
            .rsplit_once(['.', ':'])
            .map_or(edge.to.as_str(), |(_, c)| c);
        map.entry(callee)
            .or_default()
            .push(symbols_by_id.get(edge.from.as_str()).copied());
    }
    map
}

fn is_candidate(
    pkg_path: &str,
    sym: &SymbolNode,
    repo_root: &Path,
    implementers: &HashSet<&str>,
) -> bool {
    sym.kind == SymbolKind::Method
        // Rust has no call edges to vet callers; `remove-setting-method-rust` covers it.
        && ModelArm::of_path(&sym.file) == ModelArm::NonRust
        // Python has no field data, so no setter of it ever has a recorded write.
        && records_field_accesses(&sym.file)
        && !is_protected(sym)
        && !is_annotated(sym)
        && is_setter_name(&sym.name)
        && (!sym.exported || is_internal_package(pkg_path))
        && !is_test_file(sym.file.strip_prefix(repo_root).unwrap_or(&sym.file))
        && !implements_declared_interface(sym, implementers)
}

/// A `protected` setter is API for subclasses the model may not contain. The declaration starts
/// at its first annotation, so modifiers can sit on any line down to the one naming the method.
fn is_protected(sym: &SymbolNode) -> bool {
    if is_go(sym) {
        return false;
    }
    let Ok(src) = std::fs::read_to_string(&sym.file) else {
        return false;
    };
    for line in src.lines().skip(sym.line.saturating_sub(1)) {
        if word_count(line, "protected") > 0 {
            return true;
        }
        if word_count(line, &sym.name) > 0 {
            return false;
        }
    }
    false
}

/// An annotated setter (`@Autowired`, `@Inject`, `@JsonSetter`) is called by a framework through
/// reflection, so no call edge or mention exists. Only text ahead of the name counts, so a
/// parameter annotation (`setX(@NonNull String v)`) does not.
fn is_annotated(sym: &SymbolNode) -> bool {
    if is_go(sym) {
        return false;
    }
    let Ok(src) = std::fs::read_to_string(&sym.file) else {
        return false;
    };
    for line in src.lines().skip(sym.line.saturating_sub(1)) {
        if let Some(at) = line.find(&sym.name) {
            return line[..at].contains('@');
        }
        if line.contains('@') {
            return true;
        }
    }
    false
}

fn is_go(sym: &SymbolNode) -> bool {
    sym.file.extension().is_some_and(|e| e == "go")
}

fn records_field_accesses(file: &Path) -> bool {
    crate::language_caps::path_has_field_accesses(file)
}

/// TS/JS only: `exported` is never set on a class method, so an exported owner means a public API.
/// The model sees only an inline `export`; `export { T }`, `export default T`, `module.exports = T`
/// and an exported factory (`export const make = () => new T()`) are found in the source text.
fn exported_owner(sym: &SymbolNode, exported_types: &HashSet<&str>) -> bool {
    let is_ts_js = sym
        .file
        .extension()
        .and_then(|e| e.to_str())
        .and_then(Language::from_extension)
        .is_some_and(|l| {
            matches!(
                l,
                Language::TypeScript | Language::Tsx | Language::JavaScript
            )
        });
    is_ts_js
        && (sym
            .id
            .rsplit_once('.')
            .is_some_and(|(owner, _)| exported_types.contains(owner))
            || sym.parent.as_deref().is_some_and(|owner| {
                std::fs::read_to_string(&sym.file)
                    .is_ok_and(|src| exports_by_statement(&src, owner))
            }))
}

/// True when a top-level statement that exposes the module's API names `owner`: an `export`
/// declaration of any kind (its whole body), an export list, `module.exports`, or a declaration
/// that an export list names (`function make() { new T() }` then `export { make }`).
fn exports_by_statement(source: &str, owner: &str) -> bool {
    let chunks = top_level_chunks(source);
    let is_list = |c: &str| {
        [
            "export {",
            "export default ",
            "export =",
            "module.exports",
            "exports.",
        ]
        .iter()
        .any(|p| c.starts_with(p))
    };
    let listed: HashSet<&str> = chunks
        .iter()
        .filter(|c| is_list(c))
        .flat_map(|c| c.split(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '$')))
        .filter(|w| !w.is_empty())
        .collect();
    chunks.iter().any(|c| {
        word_count(c, owner) > 0
            && (c.starts_with("export ")
                || is_list(c)
                || declared_name(c).is_some_and(|n| listed.contains(n)))
    })
}

/// Column-0 statements with their continuation lines; a leading `}` or `)` closes the previous one.
fn top_level_chunks(source: &str) -> Vec<&str> {
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut pos = 0;
    for line in source.split_inclusive('\n') {
        let continues = line.starts_with(|c: char| c.is_whitespace() || "})".contains(c));
        if !continues && pos > start {
            chunks.push(&source[start..pos]);
            start = pos;
        }
        pos += line.len();
    }
    chunks.push(&source[start..]);
    chunks
}

fn declared_name(chunk: &str) -> Option<&str> {
    const KEYWORDS: [&str; 11] = [
        "export",
        "default",
        "async",
        "declare",
        "abstract",
        "function",
        "const",
        "let",
        "var",
        "class",
        "interface",
    ];
    chunk
        .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$'))
        .find(|w| !w.is_empty() && !KEYWORDS.contains(w))
}

/// Word-boundary mentions of a name across the model's non-Go sources, counted once per name.
struct Mentions<'a> {
    model: &'a ArchModel,
    sources: Option<Vec<String>>,
    declarations: HashMap<&'a str, usize>,
}

impl<'a> Mentions<'a> {
    fn new(model: &'a ArchModel) -> Self {
        let mut declarations: HashMap<&str, usize> = HashMap::new();
        for s in model.packages.values().flat_map(|p| &p.symbols) {
            if !is_scanned(&s.file) {
                continue;
            }
            *declarations.entry(s.name.as_str()).or_default() += 1;
        }
        Self {
            model,
            sources: None,
            declarations,
        }
    }

    /// True when `name` appears more often than its declarations plus `edges` call edges.
    fn exceed(&mut self, name: &str, edges: usize) -> bool {
        let model = self.model;
        let sources = self.sources.get_or_insert_with(|| {
            model
                .packages
                .values()
                .flat_map(|p| &p.files)
                .chain(&model.pruning.files_with_parse_errors)
                .filter(|f| is_scanned(f))
                .filter_map(|f| std::fs::read_to_string(f).ok())
                .collect()
        });
        let found: usize = sources.iter().map(|s| word_count(s, name)).sum();
        found > self.declarations.get(name).copied().unwrap_or(0) + edges
    }
}

/// Declarations are counted only in files whose text is scanned, or a same-named method in an
/// unscanned (Go, Python) file would give slack that hides a real mention.
fn is_scanned(file: &Path) -> bool {
    records_field_accesses(file) && file.extension().is_some_and(|e| e != "go")
}

fn word_count(source: &str, word: &str) -> usize {
    let is_ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    source
        .match_indices(word)
        .filter(|(i, _)| {
            let before = source[..*i].chars().next_back();
            let after = source[i + word.len()..].chars().next();
            !before.is_some_and(is_ident) && !after.is_some_and(is_ident)
        })
        .count()
}

/// A closure or anonymous class made in a constructor can call the setter long after
/// construction, and the call edge is attributed to the constructor; only a body with no
/// brace beyond its own pair and no arrow is accepted (a method reference or `function` is caught
/// by the mention guard), and the setter must be called on `this`. Unreadable bodies are not.
fn has_flat_body(method: &SymbolNode, setter: &str) -> bool {
    let Some(end) = method.end_line else {
        return false;
    };
    let Ok(source) = std::fs::read_to_string(&method.file) else {
        return false;
    };
    let body: String = source
        .lines()
        .skip(method.line.saturating_sub(1))
        .take(end.saturating_sub(method.line) + 1)
        .collect::<Vec<_>>()
        .join("\n");
    let Some(open) = body.find('{') else {
        return false;
    };
    let inner = &body[open + 1..];
    let nested_fn = ["=>", "->"].iter().any(|m| inner.contains(m));
    !nested_fn && inner.matches('}').count() == 1 && only_own_receiver(inner, setter)
}

/// `o.setName(..)` in a copy constructor mutates an already-built `o`, so it is not construction.
fn only_own_receiver(body: &str, setter: &str) -> bool {
    body.match_indices(setter).all(|(i, _)| {
        let before = &body[..i];
        before
            .strip_suffix('.')
            .is_none_or(|recv| recv.ends_with("this") && !recv.ends_with(".this"))
    })
}

fn is_setter_name(name: &str) -> bool {
    SETTER_PREFIXES.iter().any(|prefix| {
        name.strip_prefix(prefix)
            .and_then(|rest| rest.chars().next())
            .is_some_and(char::is_uppercase)
    })
}

fn is_internal_package(pkg_path: &str) -> bool {
    pkg_path.split('/').any(|segment| segment == "internal")
}

fn is_constructor(caller: &SymbolNode, setter: &SymbolNode) -> bool {
    if !is_go(setter) {
        return caller.kind == SymbolKind::Method
            && caller.file == setter.file
            && caller.parent == setter.parent
            && crate::hierarchy_checks::is_constructor(caller)
            && has_flat_body(caller, &setter.name);
    }
    caller.kind == SymbolKind::Function
        && caller.file.parent() == setter.file.parent()
        && CONSTRUCTOR_PREFIXES.iter().any(|prefix| {
            caller.name.strip_prefix(prefix).is_some_and(|rest| {
                rest.is_empty()
                    || (rest.starts_with(char::is_uppercase)
                        && setter
                            .parent
                            .as_deref()
                            .is_some_and(|t| rest.to_lowercase().contains(&t.to_lowercase())))
            })
        })
}

fn finding_for(
    pkg_path: &str,
    setter: &SymbolNode,
    field: &str,
    callers: &[Option<&SymbolNode>],
) -> Option<ArchFinding> {
    let type_name = setter.parent.as_deref()?;
    let detail = if callers.is_empty() {
        format!("is never called, so '{field}' never changes after construction")
    } else if callers
        .iter()
        .all(|c| c.is_some_and(|caller| is_constructor(caller, setter)))
    {
        format!("is only called from constructors, so '{field}' is effectively set once")
    } else {
        return None;
    };
    Some(ArchFinding {
        related_files: Vec::new(),
        file: Some(setter.file.clone()),
        line: Some(setter.line),
        message: format!(
            "[remove-setting-method] {pkg_path}::{type_name}.{} {detail} — make '{field}' \
             a constructor argument and remove the setter (Fowler, Remove Setting Method)",
            setter.name
        ),
        severity_override: None,
        operation: None,
    })
}

#[cfg(test)]
#[allow(non_snake_case)]
mod field_language_tests {
    use super::*;
    use std::path::PathBuf;

    fn run(file: &str, src: &str) -> Vec<ArchFinding> {
        let repo = crate::test_support::TempRepo::new("remove-setting-lang", &[(file, src)]);
        repo.run_registry_entry("remove-setting-method", &ArchitectureConfig::default())
            .expect("runs")
    }

    const TS: &str =
        "class Box {\n  private name = '';\n  setName(v: string) { this.name = v; }\n}\n";
    const JAVA: &str = "package p;\nclass Box {\n  private String name;\n  private void setName(String v) { this.name = v; }\n";
    const KT: &str = "package p\nclass Box {\n  private var name = \"\"\n  private fun setName(v: String) { this.name = v }\n";

    fn with_tail(lang: &str, tail: &str) -> (String, String) {
        let (file, head) = match lang {
            "ts" => ("a.ts", TS.strip_suffix("}\n").expect("ends with brace")),
            "java" => ("a.java", JAVA),
            _ => ("a.kt", KT),
        };
        (file.to_string(), format!("{head}{tail}}}\n"))
    }

    fn found(lang: &str, tail: &str) -> Vec<ArchFinding> {
        let (file, src) = with_tail(lang, tail);
        run(&file, &src)
    }

    #[test]
    fn remove_setting_method_should_Fire_When_SetterIsNeverCalled() {
        for lang in ["ts", "java", "kt"] {
            let f = found(lang, "");
            assert_eq!(f.len(), 1, "{lang}: {f:?}");
            assert!(f[0].message.contains("is never called"), "{lang}: {f:?}");
            assert!(f[0].message.contains("'name'"), "{lang}: {f:?}");
        }
    }

    #[test]
    fn remove_setting_method_should_Fire_When_OnlyTheOwnConstructorCallsIt() {
        let ctor = [
            ("ts", "  constructor() { this.setName('a'); }\n"),
            ("java", "  Box() { setName(\"a\"); }\n"),
            ("kt", "  constructor() { setName(\"a\") }\n"),
        ];
        for (lang, tail) in ctor {
            let f = found(lang, tail);
            assert_eq!(f.len(), 1, "{lang}: {f:?}");
            assert!(
                f[0].message.contains("only called from constructors"),
                "{lang}: {f:?}"
            );
        }
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_AnotherMethodCallsIt() {
        let other = [
            ("ts", "  reset() { this.setName(''); }\n"),
            ("java", "  void reset() { setName(\"\"); }\n"),
            ("kt", "  fun reset() { setName(\"\") }\n"),
        ];
        for (lang, tail) in other {
            assert!(found(lang, tail).is_empty(), "{lang}");
        }
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_CallIsThroughAnUnresolvedReceiver() {
        let other = [
            ("ts", "  reset(h: any) { h.inner.setName(''); }\n"),
            (
                "java",
                "  void reset(Object h) { h.inner.setName(\"\"); }\n",
            ),
            ("kt", "  fun reset(h: Any) { h.inner.setName(\"\") }\n"),
        ];
        for (lang, tail) in other {
            assert!(found(lang, tail).is_empty(), "{lang}");
        }
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_SetterIsPublicApi() {
        let ts = "export class Box {\n  private name = '';\n  setName(v: string) { this.name = v; }\n}\n";
        assert!(run("a.ts", ts).is_empty(), "exported TS class");
        let java = JAVA.replace("private void", "public void");
        assert!(
            run("a.java", &format!("{java}}}\n")).is_empty(),
            "public Java setter"
        );
        for vis in ["", "public "] {
            let kt = KT.replace("private fun", &format!("{vis}fun"));
            assert!(
                run("a.kt", &format!("{kt}}}\n")).is_empty(),
                "Kotlin {vis:?} setter"
            );
        }
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_SetterDoesMoreThanWriteOneField() {
        let reads = "class Box {\n  private n = 0;\n  setN(v: number) { if (this.n !== v) { this.n = v; } }\n}\n";
        assert!(run("a.ts", reads).is_empty(), "read plus write");
        let two = "class Box {\n  private n = 0; private d = false;\n  setN(v: number) { this.n = v; this.d = true; }\n}\n";
        assert!(run("a.ts", two).is_empty(), "two fields");
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_NotSetterNamedOrPython() {
        let ts = TS.replace("setName", "setup");
        assert!(run("a.ts", &ts).is_empty(), "no uppercase after set");
        let py = "class Box:\n    def setName(self, v):\n        self.name = v\n";
        assert!(run("a.py", py).is_empty(), "python has no field data");
    }

    #[test]
    fn remove_setting_method_should_Fire_When_JavaScriptSetterIsNeverCalled() {
        let js = "class Box {\n  #name = '';\n  setName(v) { this.#name = v; }\n}\n";
        let f = run("a.js", js);
        assert_eq!(f.len(), 1, "{f:?}");
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_ConstructorOfAnotherTypeOrAClosureCalls() {
        let other = "class Other {\n  constructor(b: Box) { b.setName('a'); }\n}\n";
        let (file, src) = with_tail("ts", "");
        assert!(
            run(&file, &format!("{src}{other}")).is_empty(),
            "other type's constructor"
        );
        let closure = "  constructor() { setTimeout(() => this.setName('a'), 1); }\n";
        assert!(
            found("ts", closure).is_empty(),
            "closure inside the constructor"
        );
        let closure = "  Box() { Runnable r = () -> setName(\"a\"); }\n";
        assert!(
            found("java", closure).is_empty(),
            "lambda inside the constructor"
        );
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_NameIsMentionedWithoutACallEdge() {
        let value = [
            ("ts", "  reset() { const f = this.setName; }\n"),
            ("java", "  void reset() { Object f = this::setName; }\n"),
            ("kt", "  fun reset() { val f = this::setName }\n"),
        ];
        for (lang, tail) in value {
            assert!(
                found(lang, tail).is_empty(),
                "{lang}: method used as a value"
            );
        }
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_AConstructorOfASameNamedClassInAnotherFileCalls()
     {
        let (file, src) = with_tail("ts", "");
        let other = "class Box {\n  constructor(o: any) { o.setName('x'); }\n}\n";
        let repo = crate::test_support::TempRepo::new(
            "remove-setting-lang",
            &[(&file, &src), ("b.ts", other)],
        );
        let found = repo
            .run_registry_entry("remove-setting-method", &ArchitectureConfig::default())
            .expect("runs");
        assert!(found.is_empty(), "{found:?}");
    }

    /// A class body valid in the file's language (JS has no `private`).
    fn box_class(file: &str) -> &'static str {
        if file.ends_with(".js") {
            "class Box {\n  #name = '';\n  setName(v) { this.#name = v; }\n}\n"
        } else {
            "class Box {\n  private name = '';\n  setName(v: string) { this.name = v; }\n}\n"
        }
    }

    fn run_files(files: &[(&str, &str)]) -> Vec<ArchFinding> {
        let repo = crate::test_support::TempRepo::new("remove-setting-lang", files);
        repo.run_registry_entry("remove-setting-method", &ArchitectureConfig::default())
            .expect("runs")
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_AnotherTypeOrFileCallsOnThis() {
        let (file, src) = with_tail("ts", "");
        let other_type = "class Other {\n  constructor() { this.setName('x'); }\n}\n";
        let same_name = "class Box {\n  constructor() { this.setName('x'); }\n}\n";
        let f = run_files(&[(&file, &format!("{src}{other_type}"))]);
        assert!(f.is_empty(), "other type, same file: {f:?}");
        let f = run_files(&[(&file, &src), ("b.ts", same_name)]);
        assert!(f.is_empty(), "same-named type, other file: {f:?}");
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_AGoOrPythonDeclarationSharesTheName() {
        let (file, src) = with_tail("ts", "  reset() { const f = this.setName; }\n");
        let go = "package p\n\ntype B struct{ n, m int }\n\nfunc (b *B) setName(v int) { b.n = v; b.m = v }\n";
        let f = run_files(&[(&file, &src), ("g.go", go)]);
        assert!(f.is_empty(), "go declaration: {f:?}");
        let py = "class B:\n    def setName(self, v):\n        self.n = v\n";
        let f = run_files(&[(&file, &src), ("p.py", py)]);
        assert!(f.is_empty(), "python declaration: {f:?}");
    }

    #[test]
    fn remove_setting_method_should_Fire_When_APythonFileMentionsTheName() {
        let (file, src) = with_tail("ts", "");
        let f = run_files(&[(&file, &src), ("p.py", "# setName is unrelated\n")]);
        assert_eq!(f.len(), 1, "python mention: {f:?}");
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_ConstructorHasANestedBlock() {
        let nested = "  constructor(x: boolean) { if (x) { this.setName('a'); } }\n";
        assert!(found("ts", nested).is_empty());
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_OwnerIsExportedByAStatement() {
        let forms = [
            ("a.ts", "export { Box };\n"),
            ("a.ts", "export {\n  Other,\n  Box as B,\n};\n"),
            ("a.ts", "export default Box;\n"),
            ("a.ts", "export = Box;\n"),
            ("a.js", "export { Box };\n"),
            ("a.js", "module.exports = Box;\n"),
            ("a.js", "exports.Box = Box;\n"),
        ];
        for (file, tail) in forms {
            assert!(
                run(file, &format!("{}{tail}", box_class(file))).is_empty(),
                "{file}: {tail}"
            );
        }
        let body = box_class("a.ts");
        let unrelated = format!("{body}export {{ Other }};\nexport default Boxes;\n");
        assert_eq!(
            run("a.ts", &unrelated).len(),
            1,
            "other names do not export Box"
        );
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_TsxOwnerIsExported() {
        let tsx = "export class Box {\n  private name = '';\n  setName(v: string) { this.name = v; }\n}\n";
        assert!(run("a.tsx", tsx).is_empty());
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_ConstructorCallsSetterOnAnotherInstance() {
        let copy = [
            ("ts", "  constructor(o: Box) { o.setName('a'); }\n"),
            ("java", "  Box(Box o) { o.setName(\"a\"); }\n"),
            ("kt", "  constructor(o: Box) { o.setName(\"a\") }\n"),
            ("ts", "  constructor(o: any) { this.other.setName('a'); }\n"),
        ];
        for (lang, tail) in copy {
            assert!(found(lang, tail).is_empty(), "{lang}: {tail}");
        }
        let own = "  constructor(o: Box) { this.setName(o.name); }\n";
        assert_eq!(found("ts", own).len(), 1, "own receiver still counts");
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_ConstructorTakesAMethodReference() {
        let java = "  Box() { Runnable r = this::setName; }\n";
        assert!(found("java", java).is_empty());
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_SetterIsProtected() {
        let java = JAVA.replace("private void", "protected void");
        assert!(run("a.java", &format!("{java}}}\n")).is_empty(), "java");
        let kt = KT.replace("private fun", "protected fun");
        assert!(run("a.kt", &format!("{kt}}}\n")).is_empty(), "kotlin");
        let ts = TS.replace("  setName", "  protected setName");
        assert!(run("a.ts", &ts).is_empty(), "ts");
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_SetterIsAnnotated() {
        let same_line = "package p;\nclass Svc {\n  private Object ds;\n  @Autowired void setDs(Object d) { this.ds = d; }\n}\n";
        assert!(run("a.java", same_line).is_empty(), "java same line");
        let own_line = same_line.replace("@Autowired void", "@Autowired\n  void");
        assert!(run("a.java", &own_line).is_empty(), "java own line");
        let kt = "package p\nclass Svc {\n  private var ds = 0\n  @Inject\n  private fun setDs(d: Int) { this.ds = d }\n}\n";
        assert!(run("a.kt", kt).is_empty(), "kotlin");
        let ts = TS.replace("  setName", "  @Input() setName");
        assert!(run("a.ts", &ts).is_empty(), "ts decorator");
        let param = JAVA.replace("setName(String v)", "setName(@NonNull String v)");
        assert_eq!(
            run("a.java", &format!("{param}}}\n")).len(),
            1,
            "param annotation"
        );
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_OwnerIsExportedThroughAFactory() {
        let forms = [
            "export const make = () => new Box();\n",
            "export function make(): Box {\n  return new Box();\n}\n",
            "export async function make() {\n  return new Box();\n}\n",
        ];
        for tail in forms {
            let f = run("a.ts", &format!("{}{tail}", box_class("a.ts")));
            assert!(f.is_empty(), "{tail}: {f:?}");
        }
        let other = format!(
            "{}export const make = () => new Other();\n",
            box_class("a.ts")
        );
        assert_eq!(run("a.ts", &other).len(), 1, "factory of another type");
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_OwnerReachesTheApiThroughAnotherDeclaration() {
        let ts = [
            "export function make(\n  a: number,\n): Box {\n  return new Box();\n}\n",
            "export const make = () =>\n  new Box();\n",
            "export let b = new Box();\n",
            "export var b = new Box();\n",
            "function make() { return new Box(); }\nexport { make };\n",
            "function make() { return new Box(); }\nexport default make;\n",
            "function make() { return new Box(); }\nexport = make;\n",
            "export class Sub extends Box {}\n",
            "export class Holder {\n  box = new Box();\n}\n",
            "export interface Api {\n  get(): Box;\n}\n",
        ];
        for tail in ts {
            let f = run("a.ts", &format!("{}{tail}", box_class("a.ts")));
            assert!(f.is_empty(), "{tail}: {f:?}");
        }
        let js = "function make() { return new Box(); }\nmodule.exports = { make };\n";
        assert!(run("a.js", &format!("{}{js}", box_class("a.js"))).is_empty());
        for tail in [
            "function make() { return new Box(); }\nexport { other };\n",
            "function make() {\n  return new Box();\n}\n",
            "export function make(\n  a: number,\n): Other {\n  return new Other();\n}\n",
        ] {
            let f = run("a.ts", &format!("{}{tail}", box_class("a.ts")));
            assert_eq!(f.len(), 1, "{tail}: {f:?}");
        }
    }

    #[test]
    fn remove_setting_method_should_Fire_When_AGoFileMentionsTheName() {
        let (file, src) = with_tail("ts", "");
        let go = "package p\n\n// setName is unrelated here\nfunc f() {}\n";
        let repo = crate::test_support::TempRepo::new(
            "remove-setting-lang",
            &[(&file, &src), ("g.go", go)],
        );
        let found = repo
            .run_registry_entry("remove-setting-method", &ArchitectureConfig::default())
            .expect("runs");
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn remove_setting_method_should_StillFireOnGo_When_AnotherLanguageMentionsTheName() {
        let go = "package p\n\ntype B struct{ n int }\n\nfunc (b *B) setName(v int) { b.n = v }\n";
        let ts = "// setName is the frontend helper\n";
        let found = run_files(&[("b.go", go), ("c.ts", ts)]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0]
                .file
                .as_deref()
                .is_some_and(|f| f.ends_with("b.go")),
            "{found:?}"
        );
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_ProtectedSitsOnALineAboveTheName() {
        let java = "package p;\nclass Box {\n  private String name;\n  @Deprecated\n  protected\n  void setName(String v) { this.name = v; }\n}\n";
        assert!(run("A.java", java).is_empty());
        let after_stmt = "package p;\nclass Box {\n  private String name;\n  protected int other;\n  void setName(String v) { this.name = v; }\n}\n";
        assert_eq!(
            run("A.java", after_stmt).len(),
            1,
            "a prior statement is a boundary"
        );
    }

    #[test]
    fn remove_setting_method_should_Fire_When_GoLineSaysProtected() {
        let go = "package p\n\ntype B struct{ n int }\n\nfunc (b *B) setName(v int) { b.n = v } // protected\n";
        assert_eq!(run("b.go", go).len(), 1);
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_OwnerIsExportedByAMultiLineObject() {
        let forms = [
            ("a.js", "module.exports = {\n  Box,\n  other: 1,\n};\n"),
            ("a.ts", "export default {\n  Box\n};\n"),
            (
                "a.js",
                "module.exports = {\n  nested: { x: 1 },\n  Box,\n};\n",
            ),
        ];
        for (file, tail) in forms {
            assert!(
                run(file, &format!("{}{tail}", box_class(file))).is_empty(),
                "{file}: {tail}"
            );
        }
        let unrelated = format!(
            "{}module.exports = {{\n  Other,\n}};\nconst Box2 = 1;\n",
            box_class("a.js")
        );
        assert_eq!(run("a.js", &unrelated).len(), 1);
    }

    #[test]
    fn remove_setting_method_should_StaySilent_When_ACallerFileHasParseErrors() {
        let kt = "package p\nclass Box {\n  internal var name = \"\"\n  internal fun setName(v: String) { this.name = v }\n}\n";
        let caller = "package p\nclass U { fun go(b: Box) { b.setName(\"x\") } }\n";
        let clean = run_files(&[("Box.kt", kt)]);
        assert_eq!(clean.len(), 1, "{clean:?}");
        let broken = format!("{caller}class {{{{ (\n");
        let found = run_files(&[("Box.kt", kt), ("Use.kt", &broken)]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn is_candidate_should_RejectPythonSetters_When_NamedLikeSetters() {
        let mut s =
            crate::hierarchy_checks::fixtures::sym("p", "setName", SymbolKind::Method, Some("Box"));
        s.exported = false;
        s.file = PathBuf::from("/r/a.ts");
        assert!(is_candidate("p", &s, Path::new("/r"), &HashSet::new()));
        s.file = PathBuf::from("/r/a.py");
        assert!(!is_candidate("p", &s, Path::new("/r"), &HashSet::new()));
    }

    #[test]
    fn word_count_should_RespectIdentifierBoundaries_When_Counting() {
        assert_eq!(
            word_count("setName(1); xsetName(2); setNames(3); $setName", "setName"),
            1
        );
        assert_eq!(word_count("a.setName(1) setName", "setName"), 2);
        assert_eq!(
            word_count("_setName(1); setName_x(2); setName", "setName"),
            1
        );
    }

    #[test]
    fn exported_owner_should_OnlyApplyToTsJs_When_SymbolExported() {
        let owner: HashSet<&str> = ["p::Box"].into();
        let mut s =
            crate::hierarchy_checks::fixtures::sym("p", "setName", SymbolKind::Method, Some("Box"));
        s.file = PathBuf::from("/r/a.ts");
        assert!(exported_owner(&s, &owner));
        s.file = PathBuf::from("/r/A.java");
        assert!(!exported_owner(&s, &owner));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::PruneConfig;
    use std::path::PathBuf;

    fn model_from(files: Vec<(&str, &str)>) -> ArchModel {
        let files: Vec<(PathBuf, String)> = files
            .into_iter()
            .map(|(path, src)| (PathBuf::from(path), src.to_string()))
            .collect();
        crate::arch_model::build_model(
            &PathBuf::from("/repo"),
            &files,
            &crate::import_graph::ImportGraph::default(),
            &PruneConfig {
                include_private: true,
            },
        )
        .unwrap()
    }

    fn findings(files: Vec<(&str, &str)>) -> Vec<ArchFinding> {
        RemoveSettingMethodChecker.check(&model_from(files), &ArchitectureConfig::default())
    }

    const TYPE: &str = "package pkg\n\ntype t struct{ name string; n int }\n\n\
        func (x *t) setName(v string) { x.name = v }\n";

    #[test]
    fn flags_unused_setter() {
        let found = findings(vec![("/repo/pkg/a.go", TYPE)]);
        assert_eq!(found.len(), 1, "got: {found:?}");
        assert!(
            found[0].message.contains("is never called"),
            "{}",
            found[0].message
        );
        assert!(found[0].message.contains("(Fowler, Remove Setting Method)"));
    }

    #[test]
    fn flags_setter_only_called_from_constructor() {
        let src =
            format!("{TYPE}\nfunc newT(n string) *t {{ x := &t{{}}; x.setName(n); return x }}\n");
        let found = findings(vec![("/repo/pkg/a.go", &src)]);
        assert_eq!(found.len(), 1, "got: {found:?}");
        assert!(found[0].message.contains("only called from constructors"));
    }

    #[test]
    fn ignores_setter_called_outside_constructor() {
        let src = format!("{TYPE}\nfunc rename(x *t) {{ x.setName(\"y\") }}\n");
        assert!(findings(vec![("/repo/pkg/a.go", &src)]).is_empty());
    }

    #[test]
    fn ignores_setter_called_from_another_file_method() {
        let other = "package pkg\n\nfunc (x *t) reset() { x.setName(\"\") }\n";
        assert!(findings(vec![("/repo/pkg/a.go", TYPE), ("/repo/pkg/b.go", other)]).is_empty());
    }

    #[test]
    fn ignores_exported_setter_in_public_package() {
        let src = "package pkg\n\ntype T struct{ name string }\n\nfunc (x *T) SetName(v string) { x.name = v }\n";
        assert!(findings(vec![("/repo/pkg/a.go", src)]).is_empty());
    }

    #[test]
    fn flags_exported_setter_in_internal_package() {
        let src = "package pkg\n\ntype T struct{ name string }\n\nfunc (x *T) SetName(v string) { x.name = v }\n";
        assert_eq!(findings(vec![("/repo/internal/pkg/a.go", src)]).len(), 1);
    }

    #[test]
    fn ignores_method_that_reads_fields() {
        let src = "package pkg\n\ntype t struct{ n int; dirty bool }\n\n\
            func (x *t) setN(v int) { if x.n != v { x.n = v } }\n";
        assert!(findings(vec![("/repo/pkg/a.go", src)]).is_empty());
    }

    #[test]
    fn ignores_method_that_writes_two_fields() {
        let src = "package pkg\n\ntype t struct{ n int; dirty bool }\n\n\
            func (x *t) setN(v int) { x.n = v; x.dirty = true }\n";
        assert!(findings(vec![("/repo/pkg/a.go", src)]).is_empty());
    }

    #[test]
    fn ignores_non_setter_names() {
        let src = "package pkg\n\ntype t struct{ n int }\n\nfunc (x *t) reset(v int) { x.n = v }\n\
            func (x *t) settle(v int) { x.n = v }\n";
        assert!(findings(vec![("/repo/pkg/a.go", src)]).is_empty());
    }

    #[test]
    fn ignores_rust_setters() {
        let src = "struct T { name: String }\nimpl T {\n    fn setName(&mut self, v: String) { self.name = v; }\n}\n";
        let model = model_from(vec![("/repo/src/a.rs", src)]);
        assert_eq!(
            single_field_writers(&model).len(),
            1,
            "control: a candidate write"
        );
        assert!(findings(vec![("/repo/src/a.rs", src)]).is_empty());
    }

    #[test]
    fn ignores_test_files() {
        assert!(findings(vec![("/repo/pkg/a_test.go", TYPE)]).is_empty());
    }

    #[test]
    fn flags_positive_finding_with_location_type_and_field() {
        let found = findings(vec![("/repo/pkg/a.go", TYPE)]);
        assert_eq!(found[0].file, Some(PathBuf::from("/repo/pkg/a.go")));
        assert_eq!(found[0].line, Some(5));
        assert!(
            found[0].message.contains("pkg::t.setName"),
            "{}",
            found[0].message
        );
        assert!(found[0].message.contains("'name'"), "{}", found[0].message);
    }

    #[test]
    fn ignores_setter_called_from_constructor_and_elsewhere() {
        let src = format!(
            "{TYPE}\nfunc newT() *t {{ x := &t{{}}; x.setName(\"a\"); return x }}\n\
             func rename(x *t) {{ x.setName(\"b\") }}\n"
        );
        assert!(findings(vec![("/repo/pkg/a.go", &src)]).is_empty());
    }

    #[test]
    fn ignores_setter_called_from_func_literal_in_constructor() {
        let src = format!(
            "{TYPE}\nfunc newT() *t {{ x := &t{{}}; go func() {{ x.setName(\"a\") }}(); return x }}\n"
        );
        let found = findings(vec![("/repo/pkg/a.go", &src)]);
        assert!(
            found.iter().all(|f| !f.message.contains("never called")),
            "a call inside a closure must not read as 'never called': {found:?}"
        );
    }

    #[test]
    fn ignores_setter_called_via_unresolved_receiver() {
        let src = format!("{TYPE}\nfunc use(h holder) {{ h.inner.setName(\"a\") }}\n");
        assert!(findings(vec![("/repo/pkg/a.go", &src)]).is_empty());
    }

    #[test]
    fn ignores_setter_that_also_makes_calls() {
        let src = "package pkg\n\ntype t struct{ name string }\n\n\
            func (x *t) setName(v string) { x.name = v; x.notify() }\n\
            func (x *t) notify() {}\n";
        assert!(findings(vec![("/repo/pkg/a.go", src)]).is_empty());
    }

    #[test]
    fn ignores_setter_called_from_constructor_of_another_type() {
        let src = format!("{TYPE}\nfunc NewHandler(x *t) {{ x.setName(\"a\") }}\n");
        assert!(findings(vec![("/repo/pkg/a.go", &src)]).is_empty());
    }

    #[test]
    fn flags_exported_setter_in_package_ending_in_internal() {
        let src = "package pkg\n\ntype T struct{ name string }\n\nfunc (x *T) SetName(v string) { x.name = v }\n";
        assert_eq!(findings(vec![("/repo/a/internal/a.go", src)]).len(), 1);
    }

    #[test]
    fn ignores_setter_called_from_method_named_like_constructor() {
        let src = format!("{TYPE}\nfunc (x *t) NewThing() {{ x.setName(\"a\") }}\n");
        assert!(findings(vec![("/repo/pkg/a.go", &src)]).is_empty());
    }

    #[test]
    fn constructor_prefix_requires_word_boundary() {
        let src = format!("{TYPE}\nfunc newsletter(x *t) {{ x.setName(\"a\") }}\n");
        assert!(findings(vec![("/repo/pkg/a.go", &src)]).is_empty());
    }

    #[test]
    fn flags_each_unused_setter_in_line_order() {
        let src = "package pkg\n\ntype t struct{ a int; b int }\n\n\
            func (x *t) setA(v int) { x.a = v }\n\
            func (x *t) setB(v int) { x.b = v }\n";
        let found = findings(vec![("/repo/pkg/a.go", src)]);
        assert_eq!(found.len(), 2, "got: {found:?}");
        assert!(found[0].line < found[1].line);
    }

    #[test]
    fn same_named_setter_call_on_other_type_suppresses_by_name() {
        let src = "package pkg\n\ntype a struct{ n int }\ntype b struct{ n int }\n\n\
            func (x *a) setN(v int) { x.n = v }\n\
            func (x *b) setN(v int) { x.n = v }\n\
            func use(x *a) { x.setN(1) }\n";
        assert!(findings(vec![("/repo/pkg/a.go", src)]).is_empty());
    }

    #[test]
    fn setter_names_need_an_uppercase_after_the_prefix() {
        for name in ["reset", "settle", "set", "Set", "set_name", "setup"] {
            let src = format!(
                "package pkg\n\ntype t struct{{ n int }}\n\nfunc (x *t) {name}(v int) {{ x.n = v }}\n"
            );
            assert!(
                findings(vec![("/repo/pkg/a.go", &src)]).is_empty(),
                "{name}"
            );
        }
    }

    #[test]
    fn candidate_skips_setter_on_type_with_implements_edge() {
        let model = model_from(vec![("/repo/pkg/a.go", TYPE)]);
        let setter = model
            .packages
            .values()
            .flat_map(|p| &p.symbols)
            .find(|s| s.name == "setName")
            .unwrap();
        let root = &model.repo_root;
        assert!(is_candidate("pkg", setter, root, &HashSet::new()));
        let implementers: HashSet<&str> = [setter.id.strip_suffix(".setName").unwrap()].into();
        assert!(!is_candidate("pkg", setter, root, &implementers));
    }
}
