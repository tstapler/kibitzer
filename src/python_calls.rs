//! Python call edges for the architecture model (T3.3c).
//!
//! The name-only resolver in `arch_model::resolve_call_edges` scored 80% on the spike sample
//! and resolved external names to unrelated repo symbols, so Python calls are resolved by the
//! type or module the call site names (resolver B,
//! `project_plans/non-rust-parity-extraction/implementation/spikes/call-edges.md`):
//! a bare `f()` (same-file function, or `from m import f`), `mod.f()` (imported repo module),
//! `self.m()`/`cls.m()` (enclosing class, then its bases) and `Type.m()` (class in this file or
//! the module it was imported from). Anything else, ambiguity included, stays unresolved.
//! `obj.m()` on a local variable needs type inference and is out of scope.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use tree_sitter::Node;

use crate::arch_model::{PackageNode, SymbolKind, SymbolNode, TypeRelationEdge};
use crate::symbol_extract::RawCallSite;

/// What a file's import statement bound a local name to. `name` is `Some` for
/// `from module import name`, `None` for `import module`.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportBinding {
    pub level: usize,
    pub module: String,
    pub name: Option<String>,
}

/// Python-only facts a call site carries into resolution.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PythonCallContext {
    /// Nearest lexically enclosing class, the target of `self.m()`.
    pub class: Option<String>,
    /// The import that bound the callee's first segment, for a one- or two-segment callee.
    pub binding: Option<ImportBinding>,
}

fn text<'s>(node: Node, source: &'s str) -> &'s str {
    node.utf8_text(source.as_bytes()).unwrap_or_default()
}

/// Every import in the file, at any depth (lazy imports inside functions count); a later
/// binding of the same name wins. Dotted `import a.b` binds only `a`, which the call forms
/// above never name as a module, so it is skipped.
pub(crate) fn import_bindings(root: Node, source: &str) -> HashMap<String, ImportBinding> {
    let mut out = HashMap::new();
    collect_imports(root, source, &mut out);
    out
}

fn collect_imports(node: Node, source: &str, out: &mut HashMap<String, ImportBinding>) {
    match node.kind() {
        "import_statement" => {
            let mut cursor = node.walk();
            for child in node.children_by_field_name("name", &mut cursor) {
                let (name, alias) = split_alias(child, source);
                if let Some(local) = alias.or_else(|| (!name.contains('.')).then_some(name)) {
                    out.insert(
                        local.to_string(),
                        ImportBinding {
                            level: 0,
                            module: name.to_string(),
                            name: None,
                        },
                    );
                }
            }
        }
        "import_from_statement" => {
            let raw = node
                .child_by_field_name("module_name")
                .map_or("", |m| text(m, source));
            let module = raw.trim_start_matches('.');
            let level = raw.len() - module.len();
            let mut cursor = node.walk();
            for child in node.children_by_field_name("name", &mut cursor) {
                let (name, alias) = split_alias(child, source);
                if !name.contains('.') {
                    out.insert(
                        alias.unwrap_or(name).to_string(),
                        ImportBinding {
                            level,
                            module: module.to_string(),
                            name: Some(name.to_string()),
                        },
                    );
                }
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_imports(child, source, out);
    }
}

/// `(name, alias)` of a `dotted_name` or `aliased_import` import target.
fn split_alias<'s>(node: Node, source: &'s str) -> (&'s str, Option<&'s str>) {
    if node.kind() == "aliased_import" {
        let name = node
            .child_by_field_name("name")
            .map_or("", |n| text(n, source));
        let alias = node.child_by_field_name("alias").map(|a| text(a, source));
        (name, alias)
    } else {
        (text(node, source), None)
    }
}

/// Callee text of a `call` node: the whitespace-free text of an identifier or attribute
/// callee, `None` for anything else (`f()()`, `a[0]()`).
pub(crate) fn callee_text(call: Node, source: &str) -> Option<String> {
    let function = call.child_by_field_name("function")?;
    if !matches!(function.kind(), "identifier" | "attribute") {
        return None;
    }
    let compact: String = text(function, source)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    (compact.len() <= 200).then_some(compact)
}

pub(crate) fn call_context(
    call: Node,
    source: &str,
    callee: &str,
    imports: &HashMap<String, ImportBinding>,
) -> PythonCallContext {
    let mut class = None;
    let mut cur = call.parent();
    while let Some(n) = cur {
        if n.kind() == "class_definition" {
            class = n
                .child_by_field_name("name")
                .map(|name| text(name, source).to_string());
            break;
        }
        cur = n.parent();
    }
    let mut segments = callee.split('.');
    let head = segments.next().unwrap_or_default();
    let binding = (callee.split('.').count() <= 2)
        .then(|| imports.get(head).cloned())
        .flatten();
    PythonCallContext { class, binding }
}

/// `a/b.py` and `a/b/__init__.py` are both module `a/b`.
fn module_path(file: &Path) -> PathBuf {
    if file.file_name().is_some_and(|n| n == "__init__.py") {
        file.parent().map(Path::to_path_buf).unwrap_or_default()
    } else {
        file.with_extension("")
    }
}

fn is_identifier(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with(|c: char| c.is_ascii_digit())
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// `(level, module, importing file)` to the file it names, so each import is resolved once.
type ModuleCache<'a> = HashMap<(usize, String, PathBuf), Option<&'a Path>>;

/// Result of looking a method up a class's base chain.
enum Probe<'a> {
    Found(&'a str),
    Absent,
    /// An unresolved or ambiguous base precedes any hit and could define the name.
    Unknown,
}

pub(crate) struct PythonResolver<'a> {
    files: BTreeSet<&'a Path>,
    functions: HashMap<(&'a Path, &'a str), &'a str>,
    methods: HashMap<(&'a Path, &'a str, &'a str), &'a str>,
    classes: HashMap<(&'a Path, &'a str), Vec<&'a SymbolNode>>,
    class_by_id: HashMap<&'a str, &'a SymbolNode>,
    bases: HashMap<&'a str, Vec<Option<&'a str>>>,
    module_cache: RefCell<ModuleCache<'a>>,
}

impl<'a> PythonResolver<'a> {
    pub(crate) fn new(
        packages: &'a BTreeMap<String, PackageNode>,
        type_edges: &'a [TypeRelationEdge],
    ) -> Self {
        let is_py = |p: &Path| p.extension().is_some_and(|e| e == "py");
        let mut files = BTreeSet::new();
        let mut functions = HashMap::new();
        let mut methods = HashMap::new();
        let mut classes: HashMap<(&Path, &str), Vec<&SymbolNode>> = HashMap::new();
        let mut id_count: HashMap<&str, usize> = HashMap::new();
        for pkg in packages.values() {
            files.extend(pkg.files.iter().map(PathBuf::as_path).filter(|p| is_py(p)));
            for sym in pkg.symbols.iter().filter(|s| is_py(&s.file)) {
                let file = sym.file.as_path();
                match (sym.kind, sym.parent.as_deref()) {
                    (SymbolKind::Function, _) => {
                        functions
                            .entry((file, sym.name.as_str()))
                            .or_insert(sym.id.as_str());
                    }
                    (SymbolKind::Method, Some(class)) => {
                        methods
                            .entry((file, class, sym.name.as_str()))
                            .or_insert(sym.id.as_str());
                    }
                    (SymbolKind::Type, _) => {
                        classes
                            .entry((file, sym.name.as_str()))
                            .or_default()
                            .push(sym);
                        *id_count.entry(sym.id.as_str()).or_default() += 1;
                    }
                    _ => {}
                }
            }
        }
        let class_by_id: HashMap<&str, &SymbolNode> = classes
            .values()
            .flatten()
            .filter(|s| id_count.get(s.id.as_str()) == Some(&1))
            .map(|s| (s.id.as_str(), *s))
            .collect();
        let mut bases: HashMap<&str, Vec<Option<&str>>> = HashMap::new();
        for edge in type_edges.iter().filter(|e| is_py(&e.file)) {
            bases
                .entry(edge.from.as_str())
                .or_default()
                .push(edge.resolved.then_some(edge.to.as_str()));
        }
        Self {
            files,
            functions,
            methods,
            classes,
            class_by_id,
            bases,
            module_cache: RefCell::default(),
        }
    }

    /// The `SymbolNode::id` a Python call site targets, or `None` when it is unresolved.
    pub(crate) fn resolve(&self, site: &RawCallSite) -> Option<&'a str> {
        let ctx = site.python.as_ref()?;
        let segments: Vec<&str> = site.callee_text.split('.').collect();
        if !segments.iter().all(|s| is_identifier(s)) {
            return None;
        }
        let file = site.file.as_path();
        match segments[..] {
            [name] => self.free_call(file, ctx, name),
            [head, name] => self.qualified_call(file, ctx, head, name),
            _ => None,
        }
    }

    fn free_call(&self, file: &Path, ctx: &PythonCallContext, name: &str) -> Option<&'a str> {
        if let Some(id) = self.functions.get(&(file, name)) {
            return Some(id);
        }
        let binding = ctx.binding.as_ref()?;
        let target = binding.name.as_deref()?;
        let module = self.module_file(file, binding.level, &binding.module)?;
        self.functions.get(&(module, target)).copied()
    }

    fn qualified_call(
        &self,
        file: &Path,
        ctx: &PythonCallContext,
        head: &str,
        name: &str,
    ) -> Option<&'a str> {
        if matches!(head, "self" | "cls") {
            let class = self.unique_class(file, ctx.class.as_deref()?)?;
            return self.member(class, name);
        }
        let Some(binding) = &ctx.binding else {
            return self.member(self.unique_class(file, head)?, name);
        };
        let Some(imported) = binding.name.as_deref() else {
            let module = self.module_file(file, binding.level, &binding.module)?;
            return self.functions.get(&(module, name)).copied();
        };
        let dotted = if binding.module.is_empty() {
            imported.to_string()
        } else {
            format!("{}.{imported}", binding.module)
        };
        if let Some(module) = self.module_file(file, binding.level, &dotted) {
            return self.functions.get(&(module, name)).copied();
        }
        let module = self.module_file(file, binding.level, &binding.module)?;
        self.member(self.unique_class(module, imported)?, name)
    }

    fn unique_class(&self, file: &Path, name: &str) -> Option<&'a SymbolNode> {
        match self.classes.get(&(file, name))?.as_slice() {
            [only] => Some(only),
            _ => None,
        }
    }

    fn member(&self, class: &SymbolNode, name: &str) -> Option<&'a str> {
        match self.probe(class, name, &mut Vec::new()) {
            Probe::Found(id) => Some(id),
            Probe::Absent | Probe::Unknown => None,
        }
    }

    fn probe(&self, class: &SymbolNode, name: &str, seen: &mut Vec<String>) -> Probe<'a> {
        if let Some(id) = self
            .methods
            .get(&(class.file.as_path(), class.name.as_str(), name))
        {
            return Probe::Found(id);
        }
        if seen.contains(&class.id) {
            return Probe::Absent;
        }
        seen.push(class.id.clone());
        for base in self.bases.get(class.id.as_str()).into_iter().flatten() {
            let Some(base) = base.and_then(|id| self.class_by_id.get(id)) else {
                return Probe::Unknown;
            };
            match self.probe(base, name, seen) {
                Probe::Absent => {}
                found_or_unknown => return found_or_unknown,
            }
        }
        Probe::Absent
    }

    /// The repo file a `module` (relative to `from` when `level > 0`) names. An absolute
    /// module must match exactly one file, and the directory above its first segment must not
    /// be a package (repo root or a `src/` layout), so `import json` does not bind to a
    /// `json.py` buried inside a package.
    fn module_file(&self, from: &Path, level: usize, module: &str) -> Option<&'a Path> {
        let key = (level, module.to_string(), from.to_path_buf());
        if let Some(hit) = self.module_cache.borrow().get(&key) {
            return *hit;
        }
        let found = if level == 0 {
            self.absolute_module(module)
        } else {
            self.relative_module(from, level, module)
        };
        self.module_cache.borrow_mut().insert(key, found);
        found
    }

    fn absolute_module(&self, module: &str) -> Option<&'a Path> {
        let wanted = PathBuf::from(module.replace('.', "/"));
        let depth = wanted.components().count();
        let mut hits = self.files.iter().copied().filter(|file| {
            let path = module_path(file);
            path.ends_with(&wanted)
                && path
                    .ancestors()
                    .nth(depth)
                    .is_some_and(|root| !self.files.contains(root.join("__init__.py").as_path()))
        });
        let first = hits.next()?;
        hits.next().is_none().then_some(first)
    }

    fn relative_module(&self, from: &Path, level: usize, module: &str) -> Option<&'a Path> {
        let mut dir = from.parent()?;
        for _ in 1..level {
            dir = dir.parent()?;
        }
        let base = dir.join(module.replace('.', "/"));
        let candidates = if module.is_empty() {
            vec![base.join("__init__.py")]
        } else {
            vec![base.with_extension("py"), base.join("__init__.py")]
        };
        candidates
            .iter()
            .find_map(|c| self.files.get(c.as_path()).copied())
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::arch_model::{ArchModel, PruneConfig, build_model_from_files};
    use crate::test_support::TempRepo;

    const APP: &str = "\
import os
import json
import pkg.util as u
from pkg.util import helper
from pkg import util
from .base import Base, Unknown
from .base import Base as Renamed

def local():
    return 1

class Child(Base):
    def run(self):
        self.step()
        self.shared()
        self.missing()
        helper(1)
        local()
        util.other()
        u.helper(2)
        Child.step(self)
        Renamed.shared(self)
        os.getcwd()
        json.dumps({})
        self.client.send()
        obj.method()
        print(1)

    def step(self):
        def inner():
            self.step()
        inner()

class Weird(Unknown, Base):
    def go(self):
        self.shared()

class Fine(Base, Unknown):
    def go(self):
        self.shared()

class Dup:
    def a(self): return 1
class Dup:
    def b(self): return 2

def uses_dup():
    Dup.a()
";

    fn repo() -> TempRepo {
        TempRepo::new(
            "python-calls",
            &[
                ("pkg/__init__.py", ""),
                (
                    "pkg/util.py",
                    "def helper(x):\n    return x\n\ndef other():\n    return 1\n",
                ),
                ("pkg/json.py", "def dumps(x):\n    return x\n"),
                (
                    "pkg/base.py",
                    "class Base:\n    def shared(self):\n        return 1\n\nclass Unknown(External):\n    pass\n",
                ),
                ("pkg/app.py", APP),
            ],
        )
    }

    fn model_of(repo: &TempRepo) -> ArchModel {
        build_model_from_files(
            repo.root(),
            repo.files(),
            &PruneConfig {
                include_private: true,
            },
        )
        .expect("model builds")
    }

    /// `(caller, callee text or resolved id)` pairs of the edges whose caller matches.
    fn edges_from(model: &ArchModel, caller: &str) -> Vec<(String, bool, String)> {
        model
            .call_edges
            .iter()
            .filter(|e| e.from.ends_with(caller))
            .map(|e| (e.to.clone(), e.resolved, e.line.to_string()))
            .collect()
    }

    fn target(model: &ArchModel, caller: &str, line: usize) -> (String, bool) {
        let edge = model
            .call_edges
            .iter()
            .find(|e| e.from.ends_with(caller) && e.line == line)
            .unwrap_or_else(|| panic!("no edge from {caller} at line {line}"));
        (edge.to.clone(), edge.resolved)
    }

    /// Id of the symbol in the file ending `file` whose id ends `suffix`.
    fn ids(model: &ArchModel, file: &str, suffix: &str) -> String {
        model
            .packages
            .values()
            .flat_map(|p| &p.symbols)
            .find(|s| s.file.ends_with(file) && s.id.ends_with(suffix))
            .map(|s| s.id.clone())
            .unwrap_or_else(|| panic!("no symbol {suffix} in {file}"))
    }

    #[test]
    fn call_edges_should_ResolveByType_When_CallNamesSelfModuleOrClass() {
        let repo = repo();
        let m = model_of(&repo);
        let run = "Child.run";
        let (step, shared) = (
            ids(&m, "app.py", "Child.step"),
            ids(&m, "base.py", "Base.shared"),
        );
        assert_eq!(target(&m, run, 14), (step.clone(), true), "self.step()");
        assert_eq!(
            target(&m, run, 15),
            (shared.clone(), true),
            "inherited self.shared()"
        );
        assert_eq!(
            target(&m, run, 17),
            (ids(&m, "util.py", "::helper"), true),
            "from-imported function"
        );
        assert_eq!(
            target(&m, run, 18),
            (ids(&m, "app.py", "::local"), true),
            "same-file function"
        );
        assert_eq!(
            target(&m, run, 19),
            (ids(&m, "util.py", "::other"), true),
            "from pkg import module"
        );
        assert_eq!(
            target(&m, run, 20),
            (ids(&m, "util.py", "::helper"), true),
            "import as alias"
        );
        assert_eq!(target(&m, run, 21), (step, true), "Type.m() in file");
        assert_eq!(
            target(&m, run, 22),
            (shared, true),
            "imported class under an alias"
        );
    }

    #[test]
    fn call_edges_should_StayUnresolved_When_TargetIsExternalOrNeedsInference() {
        let repo = repo();
        let m = model_of(&repo);
        let run = "Child.run";
        for (line, text) in [
            (16, "self.missing"),
            (23, "os.getcwd"),
            (24, "json.dumps"),
            (25, "self.client.send"),
            (26, "obj.method"),
            (27, "print"),
        ] {
            assert_eq!(
                target(&m, run, line),
                (text.to_string(), false),
                "line {line}"
            );
        }
    }

    #[test]
    fn call_edges_should_NotGuess_When_BaseOrClassIsAmbiguous() {
        let repo = repo();
        let m = model_of(&repo);
        assert_eq!(
            target(&m, "Weird.go", 36),
            ("self.shared".to_string(), false),
            "unresolved base first"
        );
        assert_eq!(
            target(&m, "Fine.go", 40),
            (ids(&m, "base.py", "Base.shared"), true),
            "unresolved base last"
        );
        assert_eq!(
            target(&m, "uses_dup", 48),
            ("Dup.a".to_string(), false),
            "two classes named Dup"
        );
    }

    #[test]
    fn call_edges_should_UseLexicalClass_When_SelfCallIsInANestedFunction() {
        let repo = repo();
        let m = model_of(&repo);
        let from_inner = edges_from(&m, "Child.inner");
        assert_eq!(from_inner.len(), 1, "{from_inner:?}");
        assert_eq!(from_inner[0].0, ids(&m, "app.py", "Child.step"));
    }

    #[test]
    fn call_edges_should_StayInTheirLanguage_When_NameMatchesAGoSymbol() {
        let repo = TempRepo::new(
            "python-calls-xlang",
            &[
                ("a.py", "def f():\n    helper()\n"),
                ("b.go", "package b\n\nfunc helper() {}\n"),
            ],
        );
        let m = model_of(&repo);
        assert_eq!(target(&m, "::f", 2), ("helper".to_string(), false));
    }

    #[test]
    fn module_file_should_RejectPackagedShadow_When_StdlibNameMatchesARepoFile() {
        let repo = repo();
        let m = model_of(&repo);
        let resolver = PythonResolver::new(&m.packages, &m.type_edges);
        assert!(resolver.absolute_module("json").is_none());
        assert!(resolver.absolute_module("pkg.util").is_some());
    }

    /// Go-shaped positives for every call-graph consumer, in Python. The model must hold
    /// resolved Python edges (so the silence is not an empty-input artifact) and none of the
    /// consumers may report anything for a `.py` file until T3.6 lifts the exclusion.
    #[test]
    fn call_graph_consumers_should_StaySilent_When_RepoIsPython() {
        let repo = TempRepo::new(
            "python-calls-silent",
            &[
                ("__init__.py", ""),
                (
                    "inner.py",
                    "class Inner:\n    def a(self): return 1\n    def b(self): return 2\n    def c(self): return 3\n",
                ),
                (
                    "outer.py",
                    "from inner import Inner\n\nclass Outer:\n    def __init__(self):\n        self.inner = Inner()\n    def a(self):\n        return self.inner.a()\n    def b(self):\n        return self.inner.b()\n    def c(self):\n        return self.inner.c()\n\ndef _unused():\n    return 1\n\ndef _once():\n    return 2\n\ndef caller():\n    return _once()\n\nclass Base:\n    def k(self):\n        return 1\n\nclass Sub(Base):\n    def k(self):\n        return 2\n",
                ),
            ],
        );
        let model = model_of(&repo);
        assert!(
            model
                .call_edges
                .iter()
                .any(|e| e.resolved && e.to.ends_with("::_once")),
            "{:?}",
            model.call_edges
        );
        let defaults = crate::config::default_checks();
        for name in [
            "remove-middle-man",
            "single-call-site-delegation",
            "unreferenced-private-symbol",
            "push-down-method",
            "remove-subclass",
        ] {
            let excluded: Vec<String> = defaults
                .iter()
                .find(|c| c.architecture_checker.as_deref() == Some(name))
                .map_or(&[][..], |c| &c.scope[..])
                .iter()
                .filter(|g| g.starts_with('!'))
                .cloned()
                .collect();
            let findings = repo
                .run_registry_entry(name, &crate::config::ArchitectureConfig::default())
                .expect("checker runs");
            let kept: Vec<_> = findings
                .iter()
                .filter(|f| {
                    f.file.as_ref().is_none_or(|p| {
                        let rel = p.strip_prefix(repo.root()).unwrap_or(p);
                        crate::glob::matches_scope(&rel.to_string_lossy(), &excluded)
                    })
                })
                .collect();
            assert!(kept.is_empty(), "{name} fired on Python: {kept:?}");
        }
    }
}
