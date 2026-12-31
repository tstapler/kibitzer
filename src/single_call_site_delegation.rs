//! Fowler's **Inline Function**: a function/method whose entire body is one delegating
//! statement (a bare call, or `return <call>`) and which has exactly one resolved call site
//! in the whole repo (issue #48). The AST-shape judgment (`is_pure_delegation`) happens
//! upstream in `symbol_extract.rs`, not here — `ArchModel` drops source/AST after the
//! initial scan, so a whole-repo checker can't re-derive it at check time.
//!
//! Scope mirrors `unreferenced_symbols`'s precedent for the same `call_edges`-derived
//! signal: exported symbols and zero-caller symbols (dead code, a different smell) are
//! never candidates, and only `symbol_extract::call_graph_supports` languages apply.
//! Interface-method carve-out: a method whose owning type has a resolved `Implements`
//! edge in `ArchModel.type_edges` is skipped when any interface it implements has
//! another implementer (a second caller may appear through that interface) — but still
//! flagged when the type is the sole implementer of every interface it declares.
//! Only explicit `implements` syntax is covered; Go structural interface satisfaction
//! (method-set matching) is not in `type_edges` v1 (`arch_model.rs:226-230`), so a Go
//! method that implicitly satisfies an interface can still be a false positive.

use std::collections::{HashMap, HashSet};

use crate::arch_model::{ArchModel, SymbolKind, SymbolNode, TypeRelationKind};
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checker::Language;
use crate::config::ArchitectureConfig;
use crate::model_arm::ModelArm;

pub struct SingleCallSiteDelegationChecker;

/// The Rust sibling: same rule, `.rs` symbols only. The Go/TS check skips `.rs` so a mixed repo
/// is not reported twice; Rust has its own name so it can be on by default while the others
/// stay opt-in.
pub struct SingleCallSiteDelegationRustChecker;

const RUST_NAME: &str = "single-call-site-delegation-rust";

impl ArchModelChecker for SingleCallSiteDelegationRustChecker {
    fn name(&self) -> &str {
        RUST_NAME
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        findings_in(model, Language::Rust)
    }
}

impl ArchModelChecker for SingleCallSiteDelegationChecker {
    fn name(&self) -> &str {
        "single-call-site-delegation"
    }

    /// Every candidate is unexported by definition (`is_candidate`) — without this,
    /// `build_arch_model_for_check` would prune them out of `model.packages` before
    /// `check` ever sees them, same requirement `UnreferencedPrivateSymbolChecker`
    /// documents for the identical reason.
    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        single_call_site_delegation_findings(model)
    }
}

/// Number of resolved invocation edges per callee; separate same-line calls remain separate.
pub(crate) fn call_site_counts(model: &ArchModel) -> HashMap<&str, usize> {
    let mut counts = HashMap::new();
    for edge in model
        .call_edges
        .iter()
        .filter(|edge| edge.resolved && edge.from != edge.to)
    {
        *counts.entry(edge.to.as_str()).or_default() += 1;
    }
    counts
}

/// Resolved `Implements` edges, deduplicated by (type, interface) pair.
struct ImplementsIndex<'a> {
    interfaces_of: HashMap<&'a str, Vec<&'a str>>,
    implementer_counts: HashMap<&'a str, usize>,
}

fn implements_index(model: &ArchModel) -> ImplementsIndex<'_> {
    let pairs: HashSet<(&str, &str)> = model
        .type_edges
        .iter()
        .filter(|e| e.resolved && e.kind == Some(TypeRelationKind::Implements))
        .map(|e| (e.from.as_str(), e.to.as_str()))
        .collect();
    let mut interfaces_of: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut implementer_counts: HashMap<&str, usize> = HashMap::new();
    for (from, to) in pairs {
        interfaces_of.entry(from).or_default().push(to);
        *implementer_counts.entry(to).or_default() += 1;
    }
    ImplementsIndex {
        interfaces_of,
        implementer_counts,
    }
}

/// True when `symbol`'s owning type implements an interface that has another
/// implementer. A type that is the sole implementer of everything it implements is not
/// suppressed — the interface is effectively private to it.
fn implements_shared_interface(symbol: &SymbolNode, index: &ImplementsIndex<'_>) -> bool {
    // Method ids are `{pkg}::{type}.{name}`, the same shape `type_edges.from` uses for the type.
    let Some(type_id) = symbol
        .id
        .strip_suffix(symbol.name.as_str())
        .and_then(|rest| rest.strip_suffix('.'))
    else {
        return false;
    };
    index.interfaces_of.get(type_id).is_some_and(|interfaces| {
        interfaces
            .iter()
            .any(|iface| index.implementer_counts.get(iface).is_some_and(|&n| n > 1))
    })
}

fn is_candidate(symbol: &SymbolNode) -> bool {
    !symbol.exported
        && !symbol.used_as_value
        && matches!(symbol.kind, SymbolKind::Function | SymbolKind::Method)
        && symbol.is_pure_delegation
        // Rust-only flags (false elsewhere): a trait impl or default method is dictated by the
        // trait, and test code is not production structure.
        && !symbol.in_trait_impl
        && !symbol.in_trait_default
        && !symbol.is_test_code
}

pub(crate) fn finding_for(symbol: &SymbolNode, check: &str) -> ArchFinding {
    let kind = symbol.kind.function_or_method_word();
    ArchFinding {
        related_files: Vec::new(),
        file: Some(symbol.file.clone()),
        line: Some(symbol.line),
        message: format!(
            "[{check}] {kind} `{}` does nothing but delegate to \
             another call and has exactly one call site in the repo — consider inlining it \
             at that call site (Fowler, Inline Function)",
            symbol.name
        ),
        severity_override: None,
        operation: None,
    }
}

fn single_call_site_delegation_findings(model: &ArchModel) -> Vec<ArchFinding> {
    findings_in(model, Language::Go)
}

/// `language` is `Rust` for the Rust sibling; anything else means the non-Rust files.
fn findings_in(model: &ArchModel, language: Language) -> Vec<ArchFinding> {
    let arm = ModelArm::for_language(language);
    let rust = arm == ModelArm::Rust;
    let check = if rust {
        RUST_NAME
    } else {
        "single-call-site-delegation"
    };
    let counts = call_site_counts(model);
    let implements = implements_index(model);
    let mut findings: Vec<ArchFinding> = model
        .packages
        .values()
        .flat_map(|pkg| pkg.symbols.iter())
        .filter(|symbol| is_candidate(symbol))
        .filter(|symbol| ModelArm::of_path(&symbol.file) == arm)
        .filter(|symbol| rust || crate::unreferenced_symbols::has_call_graph_coverage(&symbol.file))
        // Rust trait-impl methods are excluded by `is_candidate`; an inherent method does not
        // satisfy a trait just because its type implements one.
        .filter(|symbol| rust || !implements_shared_interface(symbol, &implements))
        .filter(|symbol| counts.get(symbol.id.as_str()).copied().unwrap_or(0) == 1)
        .map(|symbol| finding_for(symbol, check))
        .collect();
    findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    findings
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

    #[test]
    fn kubernetes_checkpod_registration_is_not_an_inline_candidate() {
        // Reduced from policy/check_sysctls.go:63-88,122-124 in the frozen corpus.
        let model = model_from(vec![
            (
                "/repo/policy/check_sysctls.go",
                r#"package policy
func CheckSysctls() Check {
    return Check{Versions: []VersionedCheck{{CheckPod: sysctlsV1Dot27}}}
}
func sysctlsV1Dot27(podMetadata *ObjectMeta, podSpec *PodSpec) CheckResult {
    return sysctls(podMetadata, podSpec, sysctlsAllowedV1Dot27)
}
"#,
            ),
            (
                "/repo/policy/check_sysctls_test.go",
                "package policy\nfunc TestSysctls() { sysctlsV1Dot27(nil, nil) }\n",
            ),
        ]);
        let symbols = model.find_symbol("sysctlsV1Dot27");
        let symbol = symbols[0].1;
        assert!(symbol.used_as_value);
        assert_eq!(
            model
                .call_edges
                .iter()
                .filter(|e| e.resolved && e.to == symbol.id)
                .count(),
            1
        );
        assert!(single_call_site_delegation_findings(&model).is_empty());
    }

    #[test]
    fn bare_function_value_contexts_are_not_inline_candidates() {
        for (file, source) in [
            (
                "/repo/p/a.go",
                "package p\nfunc thin() { helper() }\nfunc test() { thin() }\nvar callback = thin\n",
            ),
            (
                "/repo/p/a.go",
                "package p\nfunc thin() { helper() }\nfunc test() { thin(); register(thin) }\n",
            ),
            (
                "/repo/p/a.go",
                "package p\nfunc thin() { helper() }\nfunc test() { thin(); callback := thin; _ = callback }\n",
            ),
            (
                "/repo/p/a.go",
                "package p\nfunc thin() { helper() }\nfunc test() { thin() }\nfunc value() func() { return thin }\n",
            ),
            (
                "/repo/p/a.ts",
                "function thin() { helper(); } function test() { thin(); register(thin); }",
            ),
            (
                "/repo/p/a.ts",
                "function thin() { helper(); } function test() { thin(); } const callbacks = { check: thin };",
            ),
            (
                "/repo/p/a.js",
                "function thin() { helper(); } function test() { thin(); } const callbacks = [thin];",
            ),
            (
                "/repo/p/a.tsx",
                "function thin() { helper(); } function test() { thin(); } const callback = (thin);",
            ),
        ] {
            let model = model_from(vec![(file, source)]);
            assert!(model.pruning.files_with_parse_errors.is_empty(), "{source}");
            assert!(
                single_call_site_delegation_findings(&model).is_empty(),
                "{source}"
            );
        }
    }

    #[test]
    fn matching_property_keys_and_other_packages_do_not_hide_real_delegation() {
        let model = model_from(vec![
            (
                "/repo/p/a.ts",
                "function thin() { helper(); } function test() { thin(); } const callbacks = { thin: unrelated };",
            ),
            ("/repo/q/a.ts", "register(thin);"),
        ]);
        let findings = single_call_site_delegation_findings(&model);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].message.contains("`thin`"));
    }

    #[test]
    fn matching_go_struct_keys_do_not_hide_real_delegation() {
        let model = model_from(vec![(
            "/repo/p/a.go",
            "package p\nfunc thin() { helper() }\nfunc test() { thin() }\nvar callback = Check{thin: unrelated}\n",
        )]);
        let findings = single_call_site_delegation_findings(&model);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].message.contains("`thin`"));
    }

    #[test]
    fn vscode_json_parse_wrapper_remains_an_inline_candidate() {
        let model = model_from(vec![(
            "/repo/p/strings.ts",
            "function getGraphemeBreakRawData(): number[] { return JSON.parse('[0,0,0]'); } function load() { getGraphemeBreakRawData(); }",
        )]);
        let findings = single_call_site_delegation_findings(&model);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].message.contains("`getGraphemeBreakRawData`"));
    }

    #[test]
    fn flags_a_bare_call_delegating_function_with_one_caller() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\nfunc thin() {\n\thelper()\n}\n\nfunc helper() {}\n\nfunc Live() {\n\tthin()\n}\n",
        )]);
        let findings = single_call_site_delegation_findings(&model);
        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(findings[0].message.contains("`thin`"));
    }

    #[test]
    fn flags_a_return_call_delegating_function_with_one_caller() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\nfunc thin(x int) int {\n\treturn helper(x)\n}\n\n\
             func helper(x int) int { return x }\n\nfunc Live() {\n\tthin(1)\n}\n",
        )]);
        let findings = single_call_site_delegation_findings(&model);
        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(findings[0].message.contains("`thin`"));
    }

    #[test]
    fn does_not_flag_a_delegating_function_with_two_callers() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\nfunc thin() {\n\thelper()\n}\n\nfunc helper() {}\n\n\
             func Live() {\n\tthin()\n}\n\nfunc Live2() {\n\tthin()\n}\n",
        )]);
        assert!(
            single_call_site_delegation_findings(&model).is_empty(),
            "thin() has two callers and must not be flagged"
        );
    }

    #[test]
    fn does_not_flag_a_delegating_function_with_zero_callers() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\nfunc thin() {\n\thelper()\n}\n\nfunc helper() {}\n",
        )]);
        assert!(
            single_call_site_delegation_findings(&model).is_empty(),
            "thin() has no callers at all — that's dead code, not a delegation smell"
        );
    }

    #[test]
    fn does_not_flag_an_exported_delegating_function() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\nfunc Thin() {\n\thelper()\n}\n\nfunc helper() {}\n\n\
             func Live() {\n\tThin()\n}\n",
        )]);
        assert!(
            single_call_site_delegation_findings(&model).is_empty(),
            "exported symbols may have callers outside this repo"
        );
    }

    #[test]
    fn does_not_flag_a_function_with_a_multi_statement_body() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\nfunc notThin() {\n\tlogSomething()\n\thelper()\n}\n\n\
             func logSomething() {}\nfunc helper() {}\n\nfunc Live() {\n\tnotThin()\n}\n",
        )]);
        assert!(
            single_call_site_delegation_findings(&model).is_empty(),
            "a two-statement body isn't pure delegation"
        );
    }

    #[test]
    fn flags_a_typescript_function_delegating_to_a_call_with_one_caller() {
        let model = model_from(vec![(
            "/repo/src/a.ts",
            "function helper(x: number) { return x; }\n\n\
             function thin(x: number) { return helper(x); }\n\n\
             function live() { thin(1); }\n",
        )]);
        let findings = single_call_site_delegation_findings(&model);
        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(findings[0].message.contains("`thin`"));
    }

    #[test]
    fn flags_a_go_method_delegating_to_a_call_with_one_caller() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\ntype T struct{}\n\nfunc (t T) thin() {\n\thelper()\n}\n\n\
             func helper() {}\n\nfunc Live() {\n\tvar t T\n\tt.thin()\n}\n",
        )]);
        let findings = single_call_site_delegation_findings(&model);
        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(findings[0].message.contains("method `thin`"));
    }

    #[test]
    fn does_not_flag_a_function_with_an_empty_body() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\nfunc thin() {}\n\nfunc Live() {\n\tthin()\n}\n",
        )]);
        assert!(
            single_call_site_delegation_findings(&model).is_empty(),
            "an empty body has no delegating statement to flag"
        );
    }

    #[test]
    fn the_go_check_skips_rust_files_so_a_mixed_repo_is_not_reported_twice() {
        let model = model_from(vec![(
            "/repo/src/a.rs",
            "fn helper(x: i32) -> i32 { x }\n\nfn thin(x: i32) -> i32 { helper(x) }\n\n\
             fn live() { thin(1); }\n",
        )]);
        assert!(single_call_site_delegation_findings(&model).is_empty());
        assert_eq!(findings_in(&model, Language::Rust).len(), 1);
    }

    fn rust_names(src: &str) -> Vec<String> {
        let model = model_from(vec![("/repo/src/lib.rs", src)]);
        findings_in(&model, Language::Rust)
            .iter()
            .map(|f| f.message.split('`').nth(1).unwrap_or_default().to_string())
            .collect()
    }

    // Positives: defect shapes a reviewer would inline.

    #[test]
    fn rust_flags_a_private_forwarder_with_one_call_site() {
        let src = "fn parse(raw: &str) -> usize { parse_impl(raw) }\n\
                   fn parse_impl(raw: &str) -> usize { raw.len() * 2 }\n\
                   pub fn run(raw: &str) -> usize { parse(raw) }\n";
        assert_eq!(rust_names(src), vec!["parse"]);
    }

    #[test]
    fn rust_flags_explicit_return_and_bare_statement_forwarders() {
        let src = "fn a() -> u8 { return base(); }\nfn b() { sink(); }\n\
                   fn base() -> u8 { 1 + 1 }\nfn sink() { loop {} }\n\
                   pub fn run() -> u8 { b(); a() }\n";
        assert_eq!(rust_names(src), vec!["a", "b"]);
    }

    #[test]
    fn rust_flags_a_method_that_forwards_to_a_sibling_method() {
        let src = "pub struct S;\nimpl S {\n    fn load(&self, n: u8) -> u8 { self.load_impl(n) }\n\
                   fn load_impl(&self, n: u8) -> u8 { n + 1 }\n\
                   pub fn run(&self) -> u8 { self.load(1) }\n}\n";
        assert_eq!(rust_names(src), vec!["load"]);
    }

    #[test]
    fn rust_ignores_encapsulating_field_forwarders_and_macro_registered_methods() {
        let src = "struct Inner;\nimpl Inner { fn load_all(&self) -> u32 { 2 + 2 } }\n\
                   pub struct S { inner: Inner, items: Vec<u8> }\n\
                   impl S {\n    fn load(&self) -> u32 { self.inner.load_all() }\n\
                   fn clear(&mut self) { self.items.clear() }\n\
                   pub fn run(&mut self) -> u32 { self.clear(); self.load() }\n}\n\
                   #[op2]\nimpl Api {\n    fn get(&self, id: u32) -> u32 { backend(id) }\n}\n\
                   fn backend(id: u32) -> u32 { id + 1 }\npub fn use_it(a: &Api) -> u32 { a.get(1) }\n";
        assert!(rust_names(src).is_empty(), "{:?}", rust_names(src));
    }

    #[test]
    fn rust_flags_a_type_qualified_forwarder() {
        let src = "struct S;\nimpl S {\n    fn make() -> u8 { Self::build() }\n    fn build() -> u8 { 1 + 1 }\n\
                   pub fn run() -> u8 { Self::make() }\n}\n";
        assert_eq!(rust_names(src), vec!["make"]);
    }

    // Negatives: idiomatic shapes that must stay silent.

    #[test]
    fn rust_ignores_a_zero_arg_call_that_takes_nothing_from_the_method() {
        // Dispatch handler stubs (teleport rdpdr/scard.rs): the call forwards no parameter.
        let src = "pub struct S;\nimpl S {\n\
                   fn handle_begin(&self) -> Resp { Resp::success() }\n\
                   fn handle_end(&self, _id: u32) -> Resp { make_ok() }\n\
                   pub fn dispatch(&self, c: u8) -> Resp {\n\
                   match c { 0 => self.handle_begin(), _ => self.handle_end(1) }\n}\n}\n\
                   fn make_ok() -> Resp { Resp }\n";
        assert!(rust_names(src).is_empty(), "{:?}", rust_names(src));
    }

    #[test]
    fn rust_std_method_or_path_call_is_not_a_site_of_a_same_named_free_fn() {
        let head = "fn helper(x: u8) -> u8 { x }\nfn parse(x: u8) -> u8 { helper(x) }\n";
        for call in [
            "pub fn go(s: &str) -> u32 { s.parse::<u32>().unwrap() }\n",
            "pub fn go(s: &str) -> u32 { str::parse::<u32>(s).unwrap() }\n",
            "pub fn go(s: &str) -> u32 { std::str::FromStr::from_str(s).unwrap() }\n",
        ] {
            let src = format!("{head}{call}");
            assert!(rust_names(&src).is_empty(), "{src}");
        }
    }

    #[test]
    fn rust_ignores_a_forwarder_with_two_call_sites() {
        let src = "fn t() -> u8 { base() }\nfn base() -> u8 { 1 + 1 }\n\
                   pub fn a() -> u8 { t() }\npub fn b() -> u8 { t() }\n";
        assert!(rust_names(src).is_empty());
    }

    #[test]
    fn rust_counts_a_call_inside_a_macro_argument_as_a_second_site() {
        let src = "fn t() -> u8 { base() }\nfn base() -> u8 { 1 + 1 }\n\
                   pub fn a() -> u8 { println!(\"{}\", t()); t() }\n";
        assert!(rust_names(src).is_empty());
    }

    #[test]
    fn rust_counts_turbofish_qualified_calls_as_sites() {
        let head = "struct W<T>(T);\nimpl<T> W<T> {\n    fn fwd(x: i32) -> i32 { Self::g(x) }\n    fn g(x: i32) -> i32 { x + 1 }\n}\n";
        for calls in [
            "fn real() -> i32 { W::<u8>::fwd(1) }\nfn real2() -> i32 { W::fwd(1) }\n",
            "fn a() -> i32 { W::<u8>::fwd(1) }\nfn b() -> i32 { W::<u16>::fwd(1) }\nfn c() -> i32 { <W<u8>>::fwd(1) }\n",
        ] {
            let src = format!("{head}{calls}");
            assert!(rust_names(&src).is_empty(), "{src}");
        }
    }

    #[test]
    fn rust_counts_calls_in_module_level_item_macros_and_macro_rules() {
        let base = "fn t(x: i32) -> i32 { base(x) }\nfn base(x: i32) -> i32 { x + 1 }\n\
                    pub fn real() -> i32 { t(1) }\n";
        for extra in [
            "thread_local! { static FOO: i32 = t(2); }\n",
            "macro_rules! mk { () => { t(5) } }\n",
        ] {
            let src = format!("{base}{extra}");
            assert!(rust_names(&src).is_empty(), "{src}");
        }
    }

    #[test]
    fn rust_counts_a_call_in_a_static_initializer_as_a_second_site() {
        let src = "fn t() -> u8 { base() }\nfn base() -> u8 { 1 + 1 }\n\
                   static X: std::sync::LazyLock<u8> = std::sync::LazyLock::new(|| t());\n\
                   pub fn a() -> u8 { t() }\n";
        assert!(rust_names(src).is_empty());
    }

    #[test]
    fn rust_ignores_a_function_used_as_a_value_or_named_in_an_attribute() {
        let by_value = "fn t(x: u8) -> u8 { base(x) }\nfn base(x: u8) -> u8 { x + 1 }\n\
                        pub fn a() -> Vec<u8> { vec![1].into_iter().map(t).collect() }\n";
        let by_path = "struct S;\nimpl S {\n    fn t(x: u8) -> u8 { base(x) }\n    fn base(x: u8) -> u8 { x + 1 }\n\
                       pub fn a() -> Vec<u8> { vec![1].into_iter().map(Self::t).collect() }\n}\n";
        let by_attr = "#[serde(default = \"t\")]\nstruct C;\nfn t() -> u8 { base() }\nfn base() -> u8 { 1 + 1 }\n\
                       pub fn a() -> u8 { t() }\n";
        for src in [by_value, by_path, by_attr] {
            assert!(rust_names(src).is_empty(), "{src}");
        }
    }

    #[test]
    fn rust_ignores_a_function_used_as_a_value_in_const_match_block_or_closure() {
        let base = "fn base(x: u8) -> u8 { x + 1 }\nfn t(x: u8) -> u8 { base(x) }\n\
                    pub fn run() -> u8 { t(1) }\n";
        let uses = [
            "const F: fn(u8) -> u8 = t;\n",
            "static G: fn(u8) -> u8 = t;\n",
            "pub fn m(k: u8, o: fn(u8) -> u8) -> fn(u8) -> u8 { match k { 1 => t, _ => o } }\n",
            "pub fn i(k: bool, o: fn(u8) -> u8) -> fn(u8) -> u8 { if k { t } else { o } }\n",
            "pub fn c() -> impl Fn() -> fn(u8) -> u8 { || t }\n",
            "pub fn p() -> fn(u8) -> u8 { (t) }\n",
        ];
        for extra in uses {
            let src = format!("{base}{extra}");
            assert!(
                rust_names(&src).is_empty(),
                "{extra}: {:?}",
                rust_names(&src)
            );
        }
    }

    #[test]
    fn rust_counts_aliased_and_qualified_type_calls_as_callers() {
        let aliased = "fn base(x: u8) -> u8 { x + 1 }\nfn thin(x: u8) -> u8 { base(x) }\n\
                       mod m { use super::thin as t; pub fn a() -> u8 { t(1) } }\n\
                       pub fn run() -> u8 { thin(1) }\n";
        let qualified = "pub struct S;\nimpl S {\n    fn base(&self) -> u8 { 1 + 1 }\n\
                         fn thin(s: &S) -> u8 { s.base() }\n\
                         pub fn a(s: &S) -> u8 { <S>::thin(s) }\n\
                         pub fn b(s: &S) -> u8 { S::thin(s) }\n}\n";
        for src in [aliased, qualified] {
            assert!(rust_names(src).is_empty(), "{src}: {:?}", rust_names(src));
        }
    }

    #[test]
    fn rust_ignores_trait_impl_and_trait_default_methods() {
        let src = "pub trait Shape {\n    fn area(&self) -> u8;\n    fn twice(&self) -> u8 { self.area() }\n}\n\
                   pub struct Sq(u8);\nimpl Sq { fn side(&self) -> u8 { self.0 + 1 } }\n\
                   impl Shape for Sq { fn area(&self) -> u8 { self.side() } }\n\
                   pub fn run(s: &Sq) -> u8 { s.area() + s.twice() }\n";
        assert!(rust_names(src).is_empty(), "{:?}", rust_names(src));
    }

    #[test]
    fn rust_ignores_public_generic_constructor_and_try_shapes() {
        let src = "pub fn p() -> u8 { base() }\npub(crate) fn pc() -> u8 { base() }\n\
                   fn g<T: AsRef<str>>(t: T) -> usize { inner(t.as_ref()) }\n\
                   fn inner(t: &str) -> usize { t.len() + 1 }\nfn base() -> u8 { 1 + 1 }\n\
                   fn wrap(x: u8) -> Option<u8> { Some(x) }\n\
                   fn tried() -> Result<u8, ()> { fallible()?; Ok(1) }\nfn fallible() -> Result<u8, ()> { Ok(1) }\n\
                   pub fn run() -> usize { p() as usize + pc() as usize + g(\"x\") + wrap(1).unwrap() as usize + tried().unwrap() as usize }\n";
        assert!(rust_names(src).is_empty(), "{:?}", rust_names(src));
    }

    #[test]
    fn rust_ignores_test_code_and_attribute_registered_functions() {
        let src = "fn base() -> u8 { 1 + 1 }\n#[no_mangle]\nfn exported() -> u8 { base() }\n\
                   #[cfg(test)]\nmod tests {\n    use super::*;\n    fn helper() -> u8 { base() }\n    #[test]\n    fn t() { assert_eq!(helper(), 2); }\n}\n";
        assert!(rust_names(src).is_empty(), "{:?}", rust_names(src));
    }

    #[test]
    fn rust_ignores_a_name_shared_by_two_functions() {
        let src = "mod a { pub fn go() -> u8 { 1 } }\nmod b { pub fn go() -> u8 { 2 } }\n\
                   fn t() -> u8 { go() }\npub fn run() -> u8 { t() }\n";
        // `go` is ambiguous, so the resolver makes no edge; `t` still has one call site.
        assert_eq!(rust_names(src), vec!["t"]);
    }

    #[test]
    fn a_call_in_another_language_is_not_a_second_rust_caller() {
        let model = model_from(vec![
            (
                "/repo/src/lib.rs",
                "fn t() -> u8 { base() }\nfn base() -> u8 { 1 + 1 }\npub fn run() -> u8 { t() }\n",
            ),
            ("/repo/web/a.js", "function live() { t(); }\n"),
        ]);
        assert_eq!(findings_in(&model, Language::Rust).len(), 1);
    }

    #[test]
    fn does_not_count_a_self_edge_as_the_sole_caller() {
        // `Stat` forwards to a same-named method on another receiver; the receiver-blind
        // resolver maps that call back to `Stat` itself, which is not a caller.
        let model = model_from(vec![(
            "/repo/pkg/a.ts",
            "class P {\n  stat(r: string) { return this.inner.stat(r); }\n}\n",
        )]);
        assert!(
            single_call_site_delegation_findings(&model).is_empty(),
            "a self-edge must not make `stat` its own one caller"
        );
    }

    #[test]
    fn does_not_flag_ts_method_on_type_sharing_an_interface_with_another_implementer() {
        let model = model_from(vec![(
            "/repo/src/a.ts",
            "interface Shape { area(): number; }\n\
             class Sq implements Shape {\n  private thin() { return this.compute(); }\n  compute() { return 1; }\n  area() { return this.thin(); }\n}\n\
             class Circ implements Shape {\n  area() { return 2; }\n}\n",
        )]);
        let findings = single_call_site_delegation_findings(&model);
        assert!(
            !findings.iter().any(|f| f.message.contains("`thin`")),
            "Sq implements Shape alongside Circ: {findings:?}"
        );
    }

    #[test]
    fn a_module_level_callback_counts_as_a_second_caller() {
        let model = model_from(vec![(
            "/repo/pkg/a.ts",
            "function helper(x: number) { return x; }\n\n\
             function thin(x: number) { return helper(x); }\n\n\
             function named() { thin(1); }\n\n\
             describe('suite', () => { it('works', () => { thin(2); }); });\n",
        )]);
        assert!(
            single_call_site_delegation_findings(&model).is_empty(),
            "`thin` is called from `named` and from a describe() callback"
        );
    }

    #[test]
    fn flags_ts_method_on_sole_implementer_of_its_interface() {
        let model = model_from(vec![(
            "/repo/src/a.ts",
            "interface Shape { area(): number; }\n\
             class Sq implements Shape {\n  private thin() { return this.compute(); }\n  compute() { return 1; }\n  area() { return this.thin(); }\n}\n",
        )]);
        let findings = single_call_site_delegation_findings(&model);
        assert!(
            findings.iter().any(|f| f.message.contains("`thin`")),
            "sole implementer is not exempted from the finding: {findings:?}"
        );
    }

    #[test]
    fn does_not_flag_a_wrapper_around_a_closure() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\nimport \"net/http\"\n\n\
             func auth() http.Handler {\n\treturn http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {\n\t\tw.WriteHeader(401)\n\t})\n}\n\n\
             func Live() {\n\tauth()\n}\n",
        )]);
        assert!(
            single_call_site_delegation_findings(&model).is_empty(),
            "a body whose one call wraps a closure registers logic, it doesn't forward"
        );
    }

    #[test]
    fn does_not_flag_a_wrapper_called_only_from_several_module_level_callbacks() {
        let model = model_from(vec![(
            "/repo/pkg/a.ts",
            "function helper(x: number) { return x; }\n\n\
             function thin(x: number) { return helper(x); }\n\n\
             describe('a', () => { thin(1); });\n\
             describe('b', () => { thin(2); });\n",
        )]);
        assert!(
            single_call_site_delegation_findings(&model).is_empty(),
            "`thin` is called from two separate callbacks"
        );
    }

    #[test]
    fn does_not_flag_a_wrapper_called_twice_from_the_same_function() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\nfunc thin() {\n\thelper()\n}\n\nfunc helper() {}\n\n\
             func Live() {\n\tthin()\n\tthin()\n}\n",
        )]);
        assert!(
            single_call_site_delegation_findings(&model).is_empty(),
            "two call sites in one caller are still two call sites"
        );
    }

    #[test]
    fn shorthand_and_asserted_callbacks_are_not_inline_candidates() {
        for registration in [
            "const callbacks = { thin };",
            "const callback = thin as () => void;",
            "const callback = thin satisfies (() => void);",
            "const callback = enabled ? thin : other;",
        ] {
            let source = format!(
                "function helper() {{}}\nfunction thin() {{ helper(); }}\nfunction test() {{ thin(); }}\n{registration}\n"
            );
            let model = model_from(vec![("/repo/pkg/a.ts", &source)]);
            assert!(
                single_call_site_delegation_findings(&model).is_empty(),
                "{registration}"
            );
        }
    }

    #[test]
    fn registered_method_value_is_not_an_inline_candidate() {
        let model = model_from(vec![(
            "/repo/pkg/a.ts",
            "class C { inner: C; thin() { this.inner.helper(); } named() { this.thin(); } register() { register(this.thin); } }",
        )]);
        assert!(single_call_site_delegation_findings(&model).is_empty());
    }

    #[test]
    fn two_same_line_calls_are_two_sites() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\nfunc thin() { helper() }\nfunc helper() {}\nfunc Live() { thin(); thin() }\n",
        )]);
        assert!(single_call_site_delegation_findings(&model).is_empty());
    }

    #[test]
    fn go_method_without_implements_edges_is_still_flagged() {
        let model = model_from(vec![(
            "/repo/pkg/a.go",
            "package pkg\n\ntype I interface{ thin() }\n\ntype T struct{}\n\n\
             func (t T) thin() {\n\thelper()\n}\n\nfunc helper() {}\n\n\
             func Live() {\n\tvar t T\n\tt.thin()\n}\n",
        )]);
        assert!(
            !model
                .type_edges
                .iter()
                .any(|e| e.kind == Some(TypeRelationKind::Implements)),
            "Go structural satisfaction produces no Implements edge"
        );
        let findings = single_call_site_delegation_findings(&model);
        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(findings[0].message.contains("method `thin`"));
    }
}
