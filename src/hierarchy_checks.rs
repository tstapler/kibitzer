//! Shared lookups for the hierarchy-cleanup checkers (`remove-subclass`,
//! `extract-superclass`, `collapse-hierarchy`). Only *resolved* `Extends` edges are
//! trusted: an unresolved target is often an external base, so it can't establish a leaf,
//! a parent's method set, or "unrelated."

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::arch_model::{ArchModel, PackageNode, SymbolKind, SymbolNode, TypeRelationKind};
use crate::checkers::is_test_file;

/// A `Type` symbol together with its package, keyed by `SymbolNode::id`.
pub(crate) fn type_index(model: &ArchModel) -> HashMap<&str, (&PackageNode, &SymbolNode)> {
    model
        .packages
        .values()
        .flat_map(|pkg| pkg.symbols.iter().map(move |s| (pkg, s)))
        .filter(|(_, s)| s.kind == SymbolKind::Type)
        .map(|(pkg, s)| (s.id.as_str(), (pkg, s)))
        .collect()
}

/// `(subtype id, supertype id)` for every resolved `Extends` edge whose endpoints are both
/// modeled types, sorted for deterministic output.
pub(crate) fn resolved_extends<'a>(
    model: &'a ArchModel,
    types: &HashMap<&str, (&PackageNode, &SymbolNode)>,
) -> Vec<(&'a str, &'a str)> {
    let mut pairs: Vec<_> = model
        .type_edges
        .iter()
        .filter(|e| e.resolved && e.kind == Some(TypeRelationKind::Extends))
        .filter(|e| types.contains_key(e.from.as_str()) && types.contains_key(e.to.as_str()))
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

/// Test and fixture files (`fixtures/`, `testdata/`, and codegen golden output under
/// `output_tests/`) hold deliberately odd shapes; the hierarchy checks skip them.
pub(crate) fn is_ignorable_file(model: &ArchModel, file: &std::path::Path) -> bool {
    let rel = file.strip_prefix(&model.repo_root).unwrap_or(file);
    is_test_file(rel)
        || rel.components().any(|c| {
            matches!(
                c.as_os_str().to_str(),
                Some("fixtures" | "testdata" | "output_tests")
            )
        })
}

/// A symbol in an ignorable file, or Rust test code (`cfg(test)`/`#[test]`), which no path
/// reveals.
pub(crate) fn is_ignorable_symbol(model: &ArchModel, s: &SymbolNode) -> bool {
    s.is_test_code || is_ignorable_file(model, &s.file)
}

/// Non-test methods declared directly on `type_name` in `pkg`. Inherent and trait-impl methods
/// of one type are both returned; callers that compare by name should also compare
/// `SymbolNode::via_trait` so Display `fmt` and Debug `fmt` are not merged.
pub(crate) fn methods_of<'a>(
    model: &ArchModel,
    pkg: &'a PackageNode,
    type_name: &str,
) -> Vec<&'a SymbolNode> {
    pkg.symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Method && s.parent.as_deref() == Some(type_name))
        .filter(|s| !is_ignorable_symbol(model, s))
        .collect()
}

/// Ids of types that some resolved `Extends` edge points at (i.e. have a subtype).
pub(crate) fn supertype_ids<'a>(pairs: &[(&'a str, &'a str)]) -> HashSet<&'a str> {
    pairs.iter().map(|&(_, parent)| parent).collect()
}

/// Go "inheritance" is struct embedding, and embedding a type from another package is
/// composition with a library mixin (`metav1.TypeMeta`, `rest.Strategy`), not a hierarchy
/// whose supertype the author can refactor. The pull-up checkers therefore only trust a Go
/// subtype that lives in the same package as its embedded supertype. Non-Go subtypes are
/// unaffected.
pub(crate) fn go_subtype_is_foreign(
    sub_pkg: &PackageNode,
    sub: &SymbolNode,
    sup_pkg: &PackageNode,
) -> bool {
    sub.file.extension().is_some_and(|e| e == "go") && sub_pkg.path != sup_pkg.path
}

/// TS/Kotlin: a method named `constructor`. Java: a method named after its owning type.
/// Python: `__init__`.
pub(crate) fn is_constructor(sym: &SymbolNode) -> bool {
    sym.name == "constructor"
        || (sym.file.extension().is_some_and(|e| e == "py") && sym.name == "__init__")
        || (sym.file.extension().is_some_and(|e| e == "java")
            && sym.parent.as_deref() == Some(sym.name.as_str()))
}

/// `func (r *T) M(` -> `r`.
pub(crate) fn go_receiver_ident_from_line(first_line: &str) -> Option<&str> {
    let rest = first_line.trim_start().strip_prefix("func")?.trim_start();
    let rest = rest.strip_prefix('(')?.trim_start();
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '_'))?;
    let name = &rest[..end];
    (!name.is_empty() && name != "_").then_some(name)
}

/// Supertype id -> its direct subtype ids (sorted), from [`resolved_extends`] pairs.
pub(crate) fn subtypes_by_super<'a>(
    pairs: &[(&'a str, &'a str)],
) -> BTreeMap<&'a str, Vec<&'a str>> {
    let mut map: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for &(sub, sup) in pairs {
        map.entry(sup).or_default().push(sub);
    }
    map
}

/// `root` plus every transitive subtype of it.
pub(crate) fn subtree<'a>(
    root: &'a str,
    children: &BTreeMap<&'a str, Vec<&'a str>>,
) -> HashSet<&'a str> {
    let mut seen = HashSet::from([root]);
    let mut stack = vec![root];
    while let Some(id) = stack.pop() {
        for &c in children.get(id).into_iter().flatten() {
            if seen.insert(c) {
                stack.push(c);
            }
        }
    }
    seen
}

/// Owning type id of a method/field-qualified symbol id (`"{pkg}::{Type}.{member}"` ->
/// `"{pkg}::{Type}"`); `None` for a free function or type id. Splits after the `::` so a
/// dotted package path (`github.com/x/y::T.m`) isn't cut in the wrong place.
pub(crate) fn owner_type_id(member_id: &str) -> Option<&str> {
    let after = member_id.find("::")? + 2;
    let dot = member_id[after..].rfind('.')?;
    Some(&member_id[..after + dot])
}

/// Per-run cache of source files so each is read once. Relative paths resolve against
/// `model.repo_root` first, then as given; an unreadable file is cached as `None`.
#[derive(Default)]
pub(crate) struct SourceCache {
    files: HashMap<PathBuf, Option<Vec<String>>>,
}

impl SourceCache {
    pub(crate) fn lines(&mut self, model: &ArchModel, file: &Path) -> Option<&[String]> {
        if !self.files.contains_key(file) {
            let text = std::fs::read_to_string(model.repo_root.join(file))
                .or_else(|_| std::fs::read_to_string(file))
                .ok();
            self.files.insert(
                file.to_path_buf(),
                text.map(|s| s.lines().map(str::to_string).collect()),
            );
        }
        self.files.get(file)?.as_deref()
    }

    /// 1-based `line` of `file`.
    pub(crate) fn line(&mut self, model: &ArchModel, file: &Path, line: usize) -> Option<&str> {
        self.lines(model, file)?
            .get(line.checked_sub(1)?)
            .map(String::as_str)
    }
}

#[cfg(test)]
pub(crate) mod fixtures {
    use super::*;
    use crate::arch_model::{PackageNode, TypeRelationEdge};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    /// A model plus the temp dir holding the sources it points at.
    pub struct OnDisk {
        pub model: ArchModel,
        pub _dir: crate::test_dir::TestDir,
    }

    impl std::ops::Deref for OnDisk {
        type Target = ArchModel;
        fn deref(&self) -> &ArchModel {
            &self.model
        }
    }

    impl std::ops::DerefMut for OnDisk {
        fn deref_mut(&mut self) -> &mut ArchModel {
            &mut self.model
        }
    }

    /// Fresh scratch dir (no "test" path component: `is_test_file` would skip it).
    pub fn scratch_dir() -> crate::test_dir::TestDir {
        crate::test_dir::TestDir::new("kib-hier-")
    }

    pub fn sym(pkg: &str, name: &str, kind: SymbolKind, parent: Option<&str>) -> SymbolNode {
        let id = match parent {
            Some(p) => format!("{pkg}::{p}.{name}"),
            None => format!("{pkg}::{name}"),
        };
        SymbolNode {
            id,
            name: name.to_string(),
            kind,
            file: PathBuf::from(format!("/repo/{pkg}/a.go")),
            line: 1,
            exported: true,
            parent: parent.map(str::to_string),
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        }
    }

    pub fn model(symbols: Vec<SymbolNode>, type_edges: Vec<TypeRelationEdge>) -> ArchModel {
        model_pkgs(vec![("pkg", symbols)], type_edges)
    }

    pub fn model_pkgs(
        pkgs: Vec<(&str, Vec<SymbolNode>)>,
        type_edges: Vec<TypeRelationEdge>,
    ) -> ArchModel {
        let packages: BTreeMap<String, PackageNode> = pkgs
            .into_iter()
            .map(|(path, symbols)| {
                let node = PackageNode {
                    path: path.to_string(),
                    files: vec![],
                    symbols,
                };
                (path.to_string(), node)
            })
            .collect();
        ArchModel {
            repo_root: PathBuf::from("/repo"),
            packages,
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![],
            type_edges,
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: Default::default(),
        }
    }

    pub fn edge(from: &str, to: &str, resolved: bool) -> TypeRelationEdge {
        TypeRelationEdge {
            from: from.to_string(),
            to: to.to_string(),
            kind: Some(TypeRelationKind::Extends),
            resolved,
            file: PathBuf::from("/repo/pkg/a.go"),
            line: 3,
        }
    }
}

#[cfg(test)]
mod port_tests;

#[cfg(test)]
mod tests {
    use super::fixtures::{edge, model, sym};
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn owner_type_id_splits_after_the_package_separator() {
        assert_eq!(owner_type_id("a.b/c::T.m"), Some("a.b/c::T"));
        assert_eq!(owner_type_id("a.b/c::free"), None);
        assert_eq!(owner_type_id("pkg::T"), None);
    }

    #[test]
    fn subtree_includes_root_and_transitive_children_and_survives_cycles() {
        let pairs = [("b", "a"), ("c", "b"), ("a", "c")];
        let children = subtypes_by_super(&pairs);
        let t = subtree("a", &children);
        assert_eq!(t.len(), 3);
    }

    #[test]
    fn resolved_extends_dedupes_and_drops_non_extends_unresolved_and_unmodeled() {
        let syms = vec![
            sym("pkg", "A", SymbolKind::Type, None),
            sym("pkg", "B", SymbolKind::Type, None),
        ];
        let mut implements = edge("pkg::A", "pkg::B", true);
        implements.kind = Some(TypeRelationKind::Implements);
        let mut unknown_kind = edge("pkg::B", "pkg::A", true);
        unknown_kind.kind = None;
        let edges = vec![
            edge("pkg::A", "pkg::B", true),
            edge("pkg::A", "pkg::B", true),
            implements,
            unknown_kind,
            edge("pkg::A", "ext.Base", false),
            edge("pkg::A", "pkg::Ghost", true),
        ];
        let m = model(syms, edges);
        let types = type_index(&m);
        assert_eq!(resolved_extends(&m, &types), vec![("pkg::A", "pkg::B")]);
    }

    #[test]
    fn methods_of_omits_test_and_fixture_files() {
        let mut keep = sym("pkg", "Keep", SymbolKind::Method, Some("T"));
        keep.file = PathBuf::from("/repo/pkg/a.go");
        let mut test = sym("pkg", "T1", SymbolKind::Method, Some("T"));
        test.file = PathBuf::from("/repo/pkg/a_test.go");
        let mut fixture = sym("pkg", "F1", SymbolKind::Method, Some("T"));
        fixture.file = PathBuf::from("/repo/pkg/testdata/a.go");
        let m = model(vec![keep, test, fixture], vec![]);
        let names: Vec<_> = methods_of(&m, &m.packages["pkg"], "T")
            .iter()
            .map(|s| s.name.clone())
            .collect();
        assert_eq!(names, vec!["Keep"]);
    }

    #[test]
    #[allow(non_snake_case)]
    fn methods_of_should_OmitRustTestCode_When_InlineCfgTestModule() {
        let mut prod = sym("pkg", "Prod", SymbolKind::Method, Some("T"));
        prod.file = PathBuf::from("/repo/src/a.rs");
        let mut inline_test = sym("pkg", "InTest", SymbolKind::Method, Some("T"));
        inline_test.file = PathBuf::from("/repo/src/a.rs");
        inline_test.is_test_code = true;
        let m = model(vec![prod, inline_test], vec![]);
        let names: Vec<_> = methods_of(&m, &m.packages["pkg"], "T")
            .iter()
            .map(|s| s.name.clone())
            .collect();
        assert_eq!(names, vec!["Prod"]);
    }

    #[test]
    #[allow(non_snake_case)]
    fn type_to_type_hierarchy_checks_should_ReportNothing_When_RustTraitEdgesPresent() {
        use crate::architecture_checks::ArchModelChecker;
        let repo = crate::test_support::TempRepo::new(
            "rust-hierarchy-inert",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                (
                    "src/lib.rs",
                    "pub trait Repo {}\npub trait A {}\npub trait B {}\npub trait C: A + B {}\npub struct Db { pub n: u32 }\nimpl Repo for Db {}\nimpl Db { pub fn f(&self) -> u32 { self.n } }\n",
                ),
            ],
        );
        let model = crate::arch_model::build_model_from_files(
            repo.root(),
            repo.files(),
            &crate::arch_model::PruneConfig {
                include_private: true,
            },
        )
        .unwrap();
        assert!(
            model.type_edges.iter().any(|e| e.resolved),
            "precondition: Rust trait edges exist"
        );
        let cfg = crate::config::ArchitectureConfig::default();
        let checks: Vec<Box<dyn ArchModelChecker>> = vec![
            Box::new(crate::remove_subclass::RemoveSubclassChecker),
            Box::new(crate::collapse_hierarchy::CollapseHierarchyChecker),
            Box::new(crate::push_down_field::PushDownFieldChecker),
            Box::new(crate::pull_up_field::PullUpFieldChecker),
            Box::new(crate::pull_up_constructor_body::PullUpConstructorBodyChecker),
        ];
        for c in checks {
            assert!(
                c.check(&model, &cfg).is_empty(),
                "{} fired on Rust",
                c.name()
            );
        }
    }

    const PY_PARENT: &str = "class Parent:\n    def a(self):\n        return 1\n\n    def b(self):\n        return 2\n\n    def c(self):\n        return 3\n";
    const PY_CHILD: &str = "from parent import Parent\n\n\nclass Child(Parent):\n    def a(self):\n        return 4\n\n    def b(self):\n        return 5\n\n    def c(self):\n        return 6\n\n\nclass Sibling(Parent):\n    def shared(self, n):\n        total = n + 1\n        return total * 2\n\n\nclass Twin(Parent):\n    def shared(self, n):\n        total = n + 1\n        return total * 2\n\n\nclass Lone:\n    def go(self):\n        return 1\n\n\nclass Leaf(Lone):\n    pass\n";
    const PY_PROTO: &str = "from typing import Protocol\n\n\nclass Repo(Protocol):\n    def get(self): ...\n\n\nclass Db(Repo):\n    def get(self):\n        return 1\n";

    fn python_model(files: &[(&str, &str)]) -> crate::arch_model::ArchModel {
        let repo = crate::test_support::TempRepo::new("py-type-edges", files);
        crate::arch_model::build_model_from_files(
            repo.root(),
            repo.files(),
            &crate::arch_model::PruneConfig {
                include_private: true,
            },
        )
        .unwrap()
    }

    #[test]
    #[allow(non_snake_case)]
    fn python_class_bases_should_BecomeResolvedEdges_When_BaseIsInTheRepo() {
        let m = python_model(&[
            ("parent.py", PY_PARENT),
            ("child.py", PY_CHILD),
            ("proto.py", PY_PROTO),
        ]);
        let find = |from: &str| {
            m.type_edges
                .iter()
                .find(|e| e.from.ends_with(from))
                .unwrap_or_else(|| panic!("{from}: {:?}", m.type_edges))
        };
        let child = find("::Child");
        assert!(
            child.resolved && child.to.ends_with("::Parent"),
            "{child:?}"
        );
        assert_eq!(child.kind, Some(TypeRelationKind::Extends));
        let db = find("::Db");
        assert!(db.resolved && db.to.ends_with("::Repo"), "{db:?}");
        let proto = find("::Repo");
        assert_eq!(proto.kind, Some(TypeRelationKind::Implements));
        assert!(!proto.resolved, "{proto:?}");
    }

    #[test]
    #[allow(non_snake_case)]
    fn python_base_should_StayUnresolved_When_OnlyAnotherLanguageDeclaresTheName() {
        let m = python_model(&[
            ("lib/base.ts", "export class Base {}\n"),
            ("app/child.py", "class Child(Base):\n    pass\n"),
        ]);
        let e = m
            .type_edges
            .iter()
            .find(|e| e.from.ends_with("::Child"))
            .expect("edge");
        assert!(!e.resolved, "{e:?}");
        assert_eq!(e.to, "Base");
    }

    /// Findings of every registered model checker, as `(name, file, message)`, with or
    /// without the model's edges; `scoped` applies the default catalog's scope for the check.
    fn audited_findings(
        model: &crate::arch_model::ArchModel,
        scoped: bool,
    ) -> Vec<(String, Vec<String>)> {
        let cfg = crate::config::ArchitectureConfig::default();
        let defaults = crate::config::default_checks();
        crate::architecture_checks::model_registry()
            .into_iter()
            .map(|c| {
                let scope: Vec<String> = defaults
                    .iter()
                    .find(|d| d.architecture_checker.as_deref() == Some(c.name()))
                    .map(|d| d.scope.clone())
                    .unwrap_or_default();
                let found = c
                    .check(model, &cfg)
                    .into_iter()
                    .filter(|f| {
                        !scoped
                            || f.file.as_ref().is_none_or(|p| {
                                let rel = p.strip_prefix(&model.repo_root).unwrap_or(p);
                                crate::glob::matches_scope(&rel.to_string_lossy(), &scope)
                            })
                    })
                    .map(|f| format!("{:?}: {}", f.file, f.message))
                    .collect();
                (c.name().to_string(), found)
            })
            .collect()
    }

    #[test]
    #[allow(non_snake_case)]
    fn type_edge_consumers_should_BeUnchanged_When_PythonEdgesPresentAndDefaultsScoped() {
        let with = python_model(&[
            ("parent.py", PY_PARENT),
            ("child.py", PY_CHILD),
            ("proto.py", PY_PROTO),
        ]);
        let mut without = with.clone();
        // Every file in this model is Python, so dropping all edges drops all Python edges.
        without.type_edges.clear();
        assert!(with.type_edges.iter().any(|e| e.resolved), "precondition");
        assert!(!with.type_edges.is_empty(), "precondition");

        let diff = |scoped: bool| -> Vec<String> {
            audited_findings(&with, scoped)
                .into_iter()
                .zip(audited_findings(&without, scoped))
                .filter(|(a, b)| a != b)
                .map(|(a, _)| a.0)
                .collect()
        };
        // Without the default scope the fixture does change hierarchy findings, so the
        // scoped comparison below is not vacuous.
        assert!(
            !diff(false).is_empty(),
            "fixture must exercise a hierarchy check"
        );
        assert_eq!(
            diff(true),
            Vec::<String>::new(),
            "a consumer reports on Python by default"
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn default_hierarchy_checks_should_ExcludePython_When_EachCheckIsRegistered() {
        let hierarchy = crate::config::hierarchy_checks();
        assert_eq!(
            hierarchy.len(),
            8,
            "update this count with a new hierarchy check"
        );
        let defaults = crate::config::default_checks();
        for check in &hierarchy {
            let registered = defaults
                .iter()
                .find(|c| c.name == check.name)
                .unwrap_or_else(|| panic!("{} missing from default_checks()", check.name));
            assert!(
                registered.scope.iter().any(|s| s == "!**/*.py"),
                "{} must exclude Python by default, scope: {:?}",
                check.name,
                registered.scope
            );
        }
    }

    #[test]
    #[allow(non_snake_case)]
    fn default_hierarchy_checks_should_ReportNothing_When_OnlyPythonHierarchyExists() {
        let repo = crate::test_support::TempRepo::new(
            "py-hierarchy-default",
            &[("parent.py", PY_PARENT), ("child.py", PY_CHILD)],
        );
        let cfg = crate::config::ArchitectureConfig::default();
        let run = |check: &crate::config::Check| {
            crate::check::run_architecture_check(check, repo.root(), repo.files(), &cfg)
                .unwrap()
                .passed
        };
        let default = crate::config::default_checks()
            .into_iter()
            .find(|c| c.name == "collapse-hierarchy")
            .expect("default check");
        assert!(run(&default), "default catalog must stay silent on Python");
        let unscoped = crate::config::Check {
            scope: vec![],
            ..default
        };
        assert!(
            !run(&unscoped),
            "fixture must fire once the exclusion is lifted"
        );
    }
}
