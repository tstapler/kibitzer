//! Fowler's **Remove Middle Man**: a type whose methods almost all do nothing but forward
//! to one of its own fields adds indirection without behavior. The AST-shape judgment
//! (`SymbolNode::delegation_field`) happens upstream in `symbol_extract.rs`, since
//! `ArchModel` drops source/AST after the initial scan.
//!
//! `remove-middle-man` covers Go and TS/JS (`symbol_extract::call_graph_supports`); the
//! `-python`/`-java`/`-kotlin` siblings live in `delegation_langs`;
//! `remove-middle-man-rust` covers `.rs` files with the same thresholds and counts only inherent
//! `&self`/`self` methods (trait-impl methods are forced by the trait, associated fns have no
//! receiver to forward). Skipped on purpose, as likely
//! intentional delegation: types under `MIDDLE_MAN_MIN_METHODS` methods, `*Adapter`/`*Wrapper`/
//! `*Proxy`/`*Decorator` types, test files, and types with an `implements` edge (Go's
//! structural satisfaction is not tracked). Evidence: `project_plans/remove-middle-man/decisions/validation.md`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::arch_model::{ArchModel, PackageNode, SymbolKind, SymbolNode, TypeRelationKind};
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checkers::is_test_file;
use crate::config::ArchitectureConfig;
use crate::model_arm::ModelArm;

const MIDDLE_MAN_MIN_METHODS: usize = 3;
const MIDDLE_MAN_DELEGATION_RATIO: f64 = 0.8;
const INTENTIONAL_DELEGATION_SUFFIXES: [&str; 4] = ["Adapter", "Wrapper", "Proxy", "Decorator"];

/// Types named like adapters/proxies delegate by design, so delegation checks skip them.
pub(crate) fn is_intentional_delegation_type(name: &str) -> bool {
    INTENTIONAL_DELEGATION_SUFFIXES
        .iter()
        .any(|suffix| name.ends_with(suffix))
}

pub struct MiddleManChecker;
pub struct MiddleManRustChecker;

const RUST_NAME: &str = "remove-middle-man-rust";

impl ArchModelChecker for MiddleManChecker {
    fn name(&self) -> &str {
        "remove-middle-man"
    }

    /// Unexported methods count toward both sides of the ratio; without this
    /// `build_arch_model_for_check` prunes them before `check` runs.
    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        // Resolved or not: an `implements Foo` whose interface lives outside the repo is
        // still an explicit adapter declaration.
        let implementers = implementer_type_ids(model);
        let mut findings: Vec<ArchFinding> = model
            .packages
            .values()
            .flat_map(|pkg| {
                findings_for_package(pkg, &model.repo_root, "remove-middle-man", |sym| {
                    ModelArm::of_path(&sym.file) == ModelArm::NonRust
                        && crate::unreferenced_symbols::has_call_graph_coverage(&sym.file)
                        && !implements_declared_interface(sym, &implementers)
                })
            })
            .collect();
        findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        findings
    }
}

impl ArchModelChecker for MiddleManRustChecker {
    fn name(&self) -> &str {
        RUST_NAME
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let mut sources = SignatureSources::default();
        let mut findings: Vec<ArchFinding> = model
            .packages
            .values()
            .flat_map(|pkg| {
                findings_for_package(pkg, &model.repo_root, RUST_NAME, |sym| {
                    ModelArm::of_path(&sym.file) == ModelArm::Rust
                        && !sym.in_trait_impl
                        && !sym.is_test_code
                        && sources.takes_self(sym)
                })
            })
            .collect();
        findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        findings
    }
}

/// Whether a Rust method declares a `self` receiver. The model keeps no receiver flag, so the
/// declaration is read back from disk; an unreadable file counts as "has a receiver" so the
/// method stays in the ratio's denominator.
#[derive(Default)]
struct SignatureSources {
    files: HashMap<PathBuf, Option<String>>,
}

impl SignatureSources {
    fn takes_self(&mut self, sym: &SymbolNode) -> bool {
        let text = self
            .files
            .entry(sym.file.clone())
            .or_insert_with(|| std::fs::read_to_string(&sym.file).ok());
        match text {
            Some(text) => declares_self_receiver(text, sym.line, &sym.name),
            None => true,
        }
    }
}

/// True when the `fn <name>(` that starts at 1-based `line` (or within the next few lines, for
/// attributes and multi-line headers) opens its parameter list with `self`, `&self`,
/// `&mut self`, `&'a self` or `mut self`.
fn declares_self_receiver(source: &str, line: usize, name: &str) -> bool {
    let window: String = source
        .lines()
        .skip(line.saturating_sub(1))
        .take(8)
        .collect::<Vec<_>>()
        .join("\n");
    let needle = format!("fn {name}");
    let Some(at) = window.find(&needle) else {
        return true;
    };
    let rest = &window[at + needle.len()..];
    let Some(open) = param_list_start(rest) else {
        return true;
    };
    let mut params = rest[open..].trim_start();
    params = params.strip_prefix('&').unwrap_or(params).trim_start();
    if params.starts_with('\'') {
        params = params
            .trim_start_matches('\'')
            .trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')
            .trim_start();
    }
    params = params.strip_prefix("mut ").unwrap_or(params).trim_start();
    params
        .strip_prefix("self")
        .is_some_and(|after| !after.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// Byte offset just past the `(` that opens the parameter list, skipping a `<...>` generics list.
fn param_list_start(rest: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut prev = ' ';
    for (i, c) in rest.char_indices() {
        match c {
            '<' => depth += 1,
            '>' if prev != '-' => depth = depth.saturating_sub(1),
            '(' if depth == 0 => return Some(i + 1),
            _ => {}
        }
        prev = c;
    }
    None
}

/// Ids of types with an `implements` edge (resolved or not).
pub(crate) fn implementer_type_ids(model: &ArchModel) -> HashSet<&str> {
    model
        .type_edges
        .iter()
        .filter(|e| e.kind == Some(TypeRelationKind::Implements))
        .map(|e| e.from.as_str())
        .collect()
}

pub(crate) fn findings_for_package(
    pkg: &PackageNode,
    repo_root: &Path,
    check: &str,
    mut counts: impl FnMut(&SymbolNode) -> bool,
) -> Vec<ArchFinding> {
    let mut methods_by_parent: BTreeMap<&str, Vec<&SymbolNode>> = BTreeMap::new();
    for sym in &pkg.symbols {
        if sym.kind == SymbolKind::Method
            && sym.name != "constructor"
            && !is_test_file(sym.file.strip_prefix(repo_root).unwrap_or(&sym.file))
            && let Some(parent) = &sym.parent
            && counts(sym)
        {
            methods_by_parent.entry(parent).or_default().push(sym);
        }
    }

    // A package can hold several same-named types (Rust modules share one package), and
    // `parent` is the bare name, so their methods cannot be told apart; skip rather than merge.
    let mut type_decls: HashMap<&str, usize> = HashMap::new();
    for sym in &pkg.symbols {
        if matches!(sym.kind, SymbolKind::Type | SymbolKind::Interface) {
            *type_decls.entry(sym.name.as_str()).or_default() += 1;
        }
    }

    methods_by_parent
        .into_iter()
        .filter(|(type_name, _)| type_decls.get(type_name).is_none_or(|n| *n <= 1))
        .filter_map(|(type_name, methods)| finding_for_type(check, &pkg.path, type_name, &methods))
        .collect()
}

/// Method ids are `{pkg}::{type}.{name}`, the same shape `type_edges.from` uses for the type.
pub(crate) fn implements_declared_interface(
    method: &SymbolNode,
    implementers: &HashSet<&str>,
) -> bool {
    method
        .id
        .strip_suffix(method.name.as_str())
        .and_then(|rest| rest.strip_suffix('.'))
        .is_some_and(|type_id| implementers.contains(type_id))
}

fn finding_for_type(
    check: &str,
    pkg_path: &str,
    type_name: &str,
    methods: &[&SymbolNode],
) -> Option<ArchFinding> {
    if is_intentional_delegation_type(type_name) {
        return None;
    }
    let total = methods.len();
    if total < MIDDLE_MAN_MIN_METHODS {
        return None;
    }

    let mut by_field: BTreeMap<&str, Vec<&SymbolNode>> = BTreeMap::new();
    for method in methods {
        if let Some(field) = method.delegation_field.as_deref() {
            by_field.entry(field).or_default().push(method);
        }
    }
    let (field, delegating) = by_field
        .into_iter()
        .min_by_key(|(field, delegating)| (std::cmp::Reverse(delegating.len()), *field))?;

    if (delegating.len() as f64) / (total as f64) < MIDDLE_MAN_DELEGATION_RATIO {
        return None;
    }

    let first = delegating
        .iter()
        .min_by_key(|m| (&m.file, m.line))
        .expect("delegating is non-empty");
    Some(ArchFinding {
        related_files: Vec::new(),
        file: Some(first.file.clone()),
        line: Some(first.line),
        message: format!(
            "[{check}] {pkg_path}::{type_name} delegates {}/{total} methods \
             through field '{field}' — consider removing this middle man and letting \
             callers talk to '{field}' directly (Fowler, Remove Middle Man)",
            delegating.len()
        ),
        severity_override: None,
        operation: None,
    })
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

    fn findings(model: &ArchModel) -> Vec<ArchFinding> {
        MiddleManChecker.check(model, &ArchitectureConfig::default())
    }

    fn go_type(methods: &[&str]) -> String {
        format!(
            "package pkg\n\ntype S struct {{ inner T; other T }}\n\ntype T struct{{}}\n\n{}",
            methods.join("\n")
        )
    }

    #[test]
    fn flags_go_type_with_majority_same_field_delegation() {
        let src = go_type(&[
            "func (s *S) A() { s.inner.A() }",
            "func (s *S) B() int { return s.inner.B() }",
            "func (s *S) C() { s.inner.C() }",
            "func (s *S) D() { s.inner.D() }",
            "func (s *S) E() { s.work(); s.work() }",
        ]);
        let model = model_from(vec![("/repo/pkg/a.go", &src)]);
        let found = findings(&model);
        assert_eq!(found.len(), 1, "got: {found:?}");
        assert!(
            found[0]
                .message
                .contains("delegates 4/5 methods through field 'inner'"),
            "{}",
            found[0].message
        );
        assert!(found[0].message.contains("(Fowler, Remove Middle Man)"));
        assert_eq!(found[0].file, Some(PathBuf::from("/repo/pkg/a.go")));
        assert_eq!(found[0].line, Some(7), "first delegating method is A");
    }

    #[test]
    fn flags_typescript_type_with_majority_same_field_delegation() {
        let model = model_from(vec![(
            "/repo/src/a.ts",
            "class S {\n  private inner: any;\n  a() { return this.inner.a(); }\n  b() { this.inner.b(); }\n  c(x: number) { return this.inner.c(x); }\n}\n",
        )]);
        let found = findings(&model);
        assert_eq!(found.len(), 1, "got: {found:?}");
        assert!(
            found[0]
                .message
                .contains("delegates 3/3 methods through field 'inner'")
        );
    }

    #[test]
    fn does_not_flag_mixed_field_delegation() {
        let src = go_type(&[
            "func (s *S) A() { s.inner.A() }",
            "func (s *S) B() { s.inner.B() }",
            "func (s *S) C() { s.other.C() }",
            "func (s *S) D() { s.other.D() }",
        ]);
        let model = model_from(vec![("/repo/pkg/a.go", &src)]);
        assert!(findings(&model).is_empty());
    }

    #[test]
    fn does_not_flag_type_below_min_method_count() {
        let src = go_type(&[
            "func (s *S) A() { s.inner.A() }",
            "func (s *S) B() { s.inner.B() }",
        ]);
        let model = model_from(vec![("/repo/pkg/a.go", &src)]);
        assert!(findings(&model).is_empty());
    }

    #[test]
    fn does_not_flag_type_below_ratio_threshold() {
        let src = go_type(&[
            "func (s *S) A() { s.inner.A() }",
            "func (s *S) B() { s.inner.B() }",
            "func (s *S) C() { s.inner.C() }",
            "func (s *S) D() { s.work(); s.work() }",
            "func (s *S) E() { s.work(); s.work() }",
        ]);
        let model = model_from(vec![("/repo/pkg/a.go", &src)]);
        assert!(findings(&model).is_empty(), "3/5 = 0.6 is under 0.8");
    }

    #[test]
    fn methods_without_a_delegation_field_do_not_count_as_delegating() {
        // Two of four delegate through `inner`; the other two are pure delegations that
        // route through a call chain (`delegation_field = None`), not a field.
        let src = go_type(&[
            "func (s *S) A() { s.inner.A() }",
            "func (s *S) B() { s.inner.B() }",
            "func (s *S) C() { s.Get().C() }",
            "func (s *S) D() { helper() }",
            "func helper() {}",
        ]);
        let model = model_from(vec![("/repo/pkg/a.go", &src)]);
        assert!(findings(&model).is_empty(), "2/4 = 0.5 is under 0.8");
    }

    #[test]
    fn does_not_flag_types_named_as_an_intentional_delegation_pattern() {
        let src = "package pkg\n\ntype T struct{}\ntype streamAdapter struct{ delegate T }\n\n\
                   func (s *streamAdapter) A() { s.delegate.A() }\n\
                   func (s *streamAdapter) B() { s.delegate.B() }\n\
                   func (s *streamAdapter) C() { s.delegate.C() }\n";
        let model = model_from(vec![("/repo/pkg/a.go", src)]);
        assert!(findings(&model).is_empty());
    }

    #[test]
    fn does_not_flag_types_in_test_files() {
        let src = go_type(&[
            "func (s *S) A() { s.inner.A() }",
            "func (s *S) B() { s.inner.B() }",
            "func (s *S) C() { s.inner.C() }",
        ]);
        let model = model_from(vec![("/repo/pkg/a_test.go", &src)]);
        assert!(findings(&model).is_empty());
    }

    #[test]
    fn a_checkout_under_a_tests_directory_is_still_checked() {
        let src = go_type(&[
            "func (s *S) A() { s.inner.A() }",
            "func (s *S) B() { s.inner.B() }",
            "func (s *S) C() { s.inner.C() }",
        ]);
        let files = vec![(PathBuf::from("/work/tests/repo/pkg/a.go"), src)];
        let model = crate::arch_model::build_model(
            &PathBuf::from("/work/tests/repo"),
            &files,
            &crate::import_graph::ImportGraph::default(),
            &PruneConfig {
                include_private: true,
            },
        )
        .unwrap();
        assert_eq!(findings(&model).len(), 1);
    }

    #[test]
    fn does_not_flag_a_typescript_type_that_declares_implements() {
        let model = model_from(vec![(
            "/repo/src/a.ts",
            "interface IFoo { a(): void; b(): void; c(): void; }\nclass S implements IFoo {\n  private inner: any;\n  a() { this.inner.a(); }\n  b() { this.inner.b(); }\n  c() { this.inner.c(); }\n}\n",
        )]);
        assert!(findings(&model).is_empty());
    }

    const TS_BODY: &str = "  private inner: any;\n  a() { this.inner.a(); }\n  b() { this.inner.b(); }\n  c() { this.inner.c(); }\n}\n";

    fn ts_class(header: &str) -> ArchModel {
        model_from(vec![("/repo/src/a.ts", &format!("{header} {{\n{TS_BODY}"))])
    }

    #[test]
    fn flags_a_typescript_class_without_implements() {
        assert_eq!(findings(&ts_class("class S")).len(), 1);
    }

    #[test]
    fn skips_a_typescript_class_implementing_an_external_interface() {
        let model = ts_class("class S implements Unknown");
        assert!(
            model
                .type_edges
                .iter()
                .any(|e| e.kind == Some(TypeRelationKind::Implements)),
            "precondition: an Implements edge exists even though the interface is unresolved"
        );
        assert!(findings(&model).is_empty());
    }

    #[test]
    fn skips_every_intentional_delegation_suffix_but_not_look_alikes() {
        for suffix in INTENTIONAL_DELEGATION_SUFFIXES {
            let model = ts_class(&format!("class Stream{suffix}"));
            assert!(findings(&model).is_empty(), "{suffix} should be skipped");
        }
        assert_eq!(
            findings(&ts_class("class AdapterFactory")).len(),
            1,
            "only a suffix match is an intentional-delegation name"
        );
    }

    #[test]
    fn a_typescript_constructor_does_not_count_against_the_ratio() {
        let src = "class S {\n  private inner: any;\n  constructor(i: any) { this.inner = i; }\n  a() { this.inner.a(); }\n  b() { this.inner.b(); }\n  c() { this.inner.c(); }\n}\n";
        let model = model_from(vec![("/repo/src/a.ts", src)]);
        assert_eq!(findings(&model).len(), 1, "3 of 3 non-constructor methods");
    }

    #[test]
    fn does_not_flag_java_even_when_every_method_forwards() {
        let src = "class S {\n  private T inner;\n  void a() { inner.a(); }\n  void b() { inner.b(); }\n  void c() { inner.c(); }\n}\n";
        let model = model_from(vec![("/repo/src/S.java", src)]);
        assert!(findings(&model).is_empty());
    }
}

#[cfg(test)]
mod rust_tests {
    use super::*;
    use crate::test_support::TempRepo;

    fn run(src: &str) -> Vec<ArchFinding> {
        let repo = TempRepo::new(
            "remove-middle-man-rust",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("src/lib.rs", src),
            ],
        );
        repo.run_registry_entry(RUST_NAME, &ArchitectureConfig::default())
            .expect("check runs")
    }

    fn facade(ty: &str, methods: &str) -> String {
        format!(
            "pub struct Inner;\npub struct {ty} {{ inner: Inner, other: Inner }}\nimpl {ty} {{\n{methods}}}\n"
        )
    }

    const THREE: &str = "    pub fn a(&self) -> u8 { self.inner.a() }\n    pub fn b(&mut self) -> u8 { self.inner.b() }\n    pub fn c(&self) -> u8 { self.inner.c() }\n";

    #[test]
    fn silent_for_a_non_rust_file_with_the_same_delegation_shape() {
        let go = "package pkg\n\ntype T struct{}\n\ntype S struct { inner T; other T }\n\nfunc (s *S) A() { s.inner.A() }\nfunc (s *S) B() { s.inner.B() }\nfunc (s *S) C() { s.inner.C() }\n";
        let repo = TempRepo::new("remove-middle-man-rust-go", &[("pkg/a.go", go)]);
        let found = repo
            .run_registry_entry(RUST_NAME, &ArchitectureConfig::default())
            .expect("check runs");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn fires_on_a_facade_whose_methods_all_forward_to_one_field() {
        let found = run(&facade("Facade", THREE));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].message.contains("[remove-middle-man-rust] ")
                && found[0]
                    .message
                    .contains("delegates 3/3 methods through field 'inner'"),
            "{}",
            found[0].message
        );
    }

    #[test]
    fn silent_for_a_wrapper_over_a_private_std_container() {
        let vec = "pub struct Stack { items: Vec<u8> }\nimpl Stack {\n    pub fn len(&self) -> usize { self.items.len() }\n    pub fn is_empty(&self) -> bool { self.items.is_empty() }\n    pub fn clear(&mut self) { self.items.clear() }\n}\n";
        assert!(run(vec).is_empty());
        let map = "pub struct Reg { m: std::collections::HashMap<String, u8> }\nimpl Reg {\n    pub fn len(&self) -> usize { self.m.len() }\n    pub fn is_empty(&self) -> bool { self.m.is_empty() }\n    pub fn clear(&mut self) { self.m.clear() }\n}\n";
        assert!(run(map).is_empty());
    }

    #[test]
    fn many_forwarding_structs_in_one_file_cost_no_more_than_non_forwarding_ones() {
        let file = |tail: &str| {
            let mut src = String::from("pub struct Inner;\n");
            for i in 0..600 {
                src.push_str(&format!(
                    "pub struct S{i} {{ inner: Inner }}\nimpl S{i} {{\n    pub fn a(&self) -> u8 {{ self.inner.a(){tail} }}\n    pub fn b(&self) -> u8 {{ self.inner.b(){tail} }}\n    pub fn c(&self) -> u8 {{ self.inner.c(){tail} }}\n}}\n"
                ));
            }
            src
        };
        let timed = |src: &str| {
            let start = std::time::Instant::now();
            let found = run(src);
            (found.len(), start.elapsed())
        };
        let (_, baseline) = timed(&file(" + 1"));
        let (flagged, forwarding) = timed(&file(""));
        assert_eq!(flagged, 600);
        // A per-method whole-file AST walk made this 10x+ slower than the baseline.
        assert!(
            forwarding < baseline * 3 + std::time::Duration::from_millis(500),
            "forwarding {forwarding:?} vs baseline {baseline:?}"
        );
    }

    #[test]
    fn fires_through_return_try_and_await_forms() {
        let methods = "    pub fn a(&self) -> u8 { return self.inner.a(); }\n    pub fn b(&self) -> Result<u8, E> { self.inner.b()? }\n    pub async fn c(&self) -> u8 { self.inner.c().await }\n    pub fn d(&self, x: u8, y: u8) -> u8 { self.inner.d(x, y) }\n";
        assert_eq!(run(&facade("Facade", methods)).len(), 1);
    }

    #[test]
    fn silent_for_a_tuple_newtype_and_for_non_pure_forwards() {
        let src = "pub struct Inner;\npub struct Meters(Inner);\nimpl Meters {\n    pub fn a(&self) -> u8 { self.0.a() }\n    pub fn b(&self) -> u8 { self.0.b() }\n    pub fn c(&self) -> u8 { self.0.c() }\n}\n";
        assert!(run(src).is_empty());
        let impure = "    pub fn a(&self) -> u8 { self.inner.a(1) }\n    pub fn b(&self) -> u8 { self.inner.join(\"b\") }\n    pub fn c(&self, k: u8) -> u8 { self.inner.c(k, self.id) }\n";
        assert!(run(&facade("Facade", impure)).is_empty());
    }

    #[test]
    fn silent_when_methods_do_real_work_beyond_forwarding() {
        let methods = "    pub fn a(&self) -> u8 { self.inner.a() }\n    pub fn b(&self) -> u8 { self.inner.b() + 1 }\n    pub fn c(&self) -> u8 { let x = self.inner.c(); x * 2 }\n    pub fn d(&self) -> u8 { self.other.d() }\n";
        assert!(run(&facade("Facade", methods)).is_empty());
    }

    #[test]
    fn silent_for_deep_chains_call_chains_and_closures() {
        let methods = "    pub fn a(&self) -> u8 { self.inner.x.a() }\n    pub fn b(&self) -> u8 { self.inner.get().b() }\n    pub fn c(&self) -> u8 { self.inner.c(|v| v + 1) }\n    pub fn d(&self) -> u8 { helper(self.inner.d()) }\n";
        assert!(run(&facade("Facade", methods)).is_empty());
    }

    #[test]
    fn trait_impl_methods_are_forced_and_do_not_count() {
        let src = "pub struct Inner;\npub struct W { inner: Inner }\nimpl Iterator for W {\n    type Item = u8;\n    fn next(&mut self) -> Option<u8> { self.inner.next() }\n}\nimpl Read for W {\n    fn read(&mut self) -> u8 { self.inner.read() }\n    fn peek(&mut self) -> u8 { self.inner.peek() }\n}\nimpl W { pub fn a(&self) -> u8 { self.inner.a() } }\n";
        assert!(run(src).is_empty());
    }

    #[test]
    fn associated_fns_without_a_receiver_do_not_dilute_the_ratio() {
        let methods = format!(
            "    pub fn new(inner: Inner) -> Self {{ Self {{ inner, other: Inner }} }}\n    pub fn open() -> Self {{ Self::new(Inner) }}\n{THREE}"
        );
        assert_eq!(run(&facade("Facade", &methods)).len(), 1);
    }

    #[test]
    fn fewer_than_three_methods_or_adapter_names_are_skipped() {
        let two = "    pub fn a(&self) -> u8 { self.inner.a() }\n    pub fn b(&self) -> u8 { self.inner.b() }\n";
        assert!(run(&facade("Facade", two)).is_empty());
        assert!(run(&facade("InnerAdapter", THREE)).is_empty());
    }

    #[test]
    fn test_modules_are_not_counted() {
        let src = "pub struct Inner;\npub struct T { inner: Inner }\n#[cfg(test)]\nmod tests {\n    use super::*;\n    impl T {\n        fn a(&self) -> u8 { self.inner.a() }\n        fn b(&self) -> u8 { self.inner.b() }\n        fn c(&self) -> u8 { self.inner.c() }\n    }\n}\n";
        assert!(run(src).is_empty());
    }

    #[test]
    fn same_named_types_in_different_modules_are_not_merged() {
        let m = |n: usize| {
            let body: String = ["a", "b", "c"][..n]
                .iter()
                .map(|f| format!("    pub fn {f}(&self) -> u8 {{ self.inner.{f}() }}\n"))
                .collect();
            format!("impl Facade {{\n{body}}}\n")
        };
        let src = format!(
            "pub struct Inner;\npub mod a {{\n    use super::Inner;\n    pub struct Facade {{ inner: Inner }}\n    {}}}\npub mod b {{\n    use super::Inner;\n    pub struct Facade {{ inner: Inner }}\n    {}}}\n",
            m(2),
            m(1)
        );
        let found = run(&src);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn go_named_check_leaves_rust_files_to_the_rust_check() {
        let repo = TempRepo::new(
            "remove-middle-man-split",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("src/lib.rs", &facade("Facade", THREE)),
            ],
        );
        let go_named = repo
            .run_registry_entry("remove-middle-man", &ArchitectureConfig::default())
            .expect("check runs");
        assert!(go_named.is_empty(), "{go_named:?}");
    }

    #[test]
    fn receiver_detection_covers_every_self_form_and_rejects_params_named_like_self() {
        for decl in [
            "fn f(&self)",
            "fn f(&mut self)",
            "fn f(self)",
            "fn f(mut self)",
            "fn f(&'a self)",
            "fn f<T: Fn(u8) -> u8>(&self, t: T)",
            "fn f(self: Box<Self>)",
        ] {
            assert!(declares_self_receiver(decl, 1, "f"), "{decl}");
        }
        for decl in ["fn f()", "fn f(selfish: u8)", "fn f(x: &Self)"] {
            assert!(!declares_self_receiver(decl, 1, "f"), "{decl}");
        }
    }
}
