//! Fowler's **Pull Up Method**: ≥2 direct sibling subtypes declare a same-named,
//! same-signature method with an identical (whitespace/comment/Go-receiver-normalised)
//! body, and the supertype doesn't declare it. Body text is sliced from source via
//! `SymbolNode::line..=end_line`; see `pull_up_common` for the shared engine and skips.
//!
//! Rust is the default-on `pull-up-method-rust`: siblings are the `impl Trait for X` blocks of one
//! trait, and the pull-up target is a default method on the trait.

use crate::arch_model::ArchModel;
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::config::ArchitectureConfig;
use crate::pull_up_common::{MemberKind, find_pull_up_candidates, find_rust_trait_candidates};

pub struct PullUpMethodChecker;

impl ArchModelChecker for PullUpMethodChecker {
    fn name(&self) -> &str {
        "pull-up-method"
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        find_pull_up_candidates(model, MemberKind::Method)
    }
}

pub struct PullUpMethodRustChecker;

impl ArchModelChecker for PullUpMethodRustChecker {
    fn name(&self) -> &str {
        "pull-up-method-rust"
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        find_rust_trait_candidates(model)
    }
}

#[cfg(test)]
mod rust_tests {
    use super::*;
    use crate::test_support::TempRepo;

    fn run(src: &str) -> Vec<ArchFinding> {
        let repo = TempRepo::new(
            "pull-up-method-rust",
            &[
                (
                    "Cargo.toml",
                    "[package]\nname = \"app\"\nedition = \"2021\"\n",
                ),
                ("src/lib.rs", src),
            ],
        );
        repo.run_registry_entry("pull-up-method-rust", &ArchitectureConfig::default())
            .expect("check runs")
    }

    fn imp(trait_name: &str, ty: &str, body: &str) -> String {
        format!(
            "pub struct {ty} {{ pub n: u32 }}\nimpl {trait_name} for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n"
        )
    }

    const BODY: &str = "        let base = \"x\";\n        format!(\"{}-shape\", base)\n";

    fn two_impls(decl: &str, body: &str) -> String {
        format!(
            "{decl}{}{}",
            imp("Shape", "A", body),
            imp("Shape", "B", body)
        )
    }

    const SHAPE: &str = "pub trait Shape { fn name(&self) -> String; }\n";

    #[test]
    fn pull_up_method_rust_fires_on_identical_non_self_bodies() {
        let found = run(&two_impls(SHAPE, BODY));
        assert_eq!(found.len(), 1, "{found:?}");
        let msg = &found[0].message;
        assert!(
            msg.starts_with("pull-up-method-rust: name (line 4)"),
            "{msg}"
        );
        assert!(msg.contains("default method on trait `Shape`"), "{msg}");
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_the_trait_has_a_default() {
        let decl = "pub trait Shape { fn name(&self) -> String { String::new() } }\n";
        assert!(run(&two_impls(decl, BODY)).is_empty());
    }

    #[test]
    fn pull_up_method_rust_groups_a_body_only_under_its_own_trait() {
        let both = |ty: &str| {
            format!(
                "{}impl Area for {ty} {{ fn area(&self) -> u32 {{ self.n }} }}\n",
                imp("Label", ty, BODY)
            )
        };
        let src = format!(
            "pub trait Area {{ fn area(&self) -> u32; }}\npub trait Label {{ fn name(&self) -> String; }}\n{}{}",
            both("A"),
            both("B")
        );
        let found = run(&src);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("trait `Label`"), "{found:?}");
    }

    #[test]
    fn pull_up_method_rust_never_merges_different_trait_type_arguments() {
        let src = format!(
            "pub trait Shape<T> {{ fn name(&self) -> String; }}\n{}{}",
            imp("Shape<u8>", "A", BODY),
            imp("Shape<u16>", "B", BODY)
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn pull_up_method_rust_needs_more_than_half_of_the_implementors() {
        let other = |n: &str| format!("        let base = \"{n}\";\n        base.to_string()\n");
        let three = format!(
            "{}{}",
            two_impls(SHAPE, BODY),
            imp("Shape", "C", &other("c"))
        );
        assert_eq!(run(&three).len(), 1, "2 of 3 is a majority");
        let four = format!("{three}{}", imp("Shape", "D", &other("d")));
        assert!(run(&four).is_empty(), "2 of 4 is not");
    }

    #[test]
    fn pull_up_method_rust_treats_same_named_implementors_as_platform_copies() {
        let found = |second: &str| {
            let module = |ty: &str| format!("use crate::Shape;\n{}", imp("Shape", ty, BODY));
            let (x, y) = (module("A"), module(second));
            let lib = format!("mod x;\nmod y;\n{SHAPE}");
            let files = [
                (
                    "Cargo.toml",
                    "[package]\nname = \"app\"\nedition = \"2021\"\n",
                ),
                ("src/lib.rs", lib.as_str()),
                ("src/x/mod.rs", x.as_str()),
                ("src/y/mod.rs", y.as_str()),
            ];
            TempRepo::new("pull-up-method-rust", &files)
                .run_registry_entry("pull-up-method-rust", &ArchitectureConfig::default())
                .expect("check runs")
                .len()
        };
        assert_eq!(found("B"), 1, "control");
        assert_eq!(found("A"), 0);
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_self_accessing_bodies() {
        for body in [
            "        let n = self.n;\n        n.to_string()\n",
            "        let n = Self::ID;\n        n.to_string()\n",
            "        let n = describe(self);\n        n.to_string()\n",
        ] {
            assert!(run(&two_impls(SHAPE, body)).is_empty(), "{body}");
        }
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_bodies_naming_a_constant() {
        let body = "        let h = HEIGHT;\n        h.to_string()\n";
        assert!(run(&two_impls(SHAPE, body)).is_empty());
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_cfg_test_impls_and_differing_bodies() {
        let tests = format!(
            "{SHAPE}#[cfg(test)]\nmod t {{\n{}{}}}\n",
            imp("Shape", "A", BODY),
            imp("Shape", "B", BODY)
        );
        assert!(run(&tests).is_empty());
        let other = "        let base = \"y\";\n        format!(\"{}-shape\", base)\n";
        let src = format!(
            "{SHAPE}{}{}",
            imp("Shape", "A", BODY),
            imp("Shape", "B", other)
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_return_types_differ() {
        let ty = |ty: &str, ret: &str| {
            format!(
                "pub struct {ty};\nimpl Make for {ty} {{\n    fn make() -> {ret} {{\n        let v = 1;\n        v.into()\n    }}\n}}\n"
            )
        };
        let src = format!(
            "pub trait Make {{ type Out; fn make() -> Self::Out; }}\n{}{}",
            ty("A", "u32"),
            ty("B", "u64")
        );
        assert!(run(&src).is_empty());
    }

    fn run_files(files: &[(&str, &str)]) -> Vec<ArchFinding> {
        let mut all = vec![(
            "Cargo.toml",
            "[package]\nname = \"app\"\nedition = \"2021\"\n",
        )];
        all.extend_from_slice(files);
        TempRepo::new("pull-up-method-rust", &all)
            .run_registry_entry("pull-up-method-rust", &ArchitectureConfig::default())
            .expect("check runs")
    }

    /// Two impls of `trait_src`'s trait `T`, each with the same `fn_src` (written in full).
    fn impls_of(trait_src: &str, header_a: &str, header_b: &str, fn_src: &str) -> String {
        format!(
            "{trait_src}\npub struct A<X>(X);\npub struct B<X>(X);\n{header_a} {{\n{fn_src}\n}}\n{header_b} {{\n{fn_src}\n}}\n"
        )
    }

    const STATIC_FN: &str = "    fn name() -> String {\n        let base = T::describe();\n        base.to_string()\n    }";

    #[test]
    fn pull_up_method_rust_is_silent_when_the_body_names_an_impl_generic() {
        let tr =
            "pub trait Desc { fn describe() -> u8; }\npub trait Shape { fn name() -> String; }";
        let src = impls_of(
            tr,
            "impl<T: Desc> Shape for A<T>",
            "impl<T: Desc> Shape for B<T>",
            STATIC_FN,
        );
        assert!(run(&src).is_empty(), "type parameter");
        let konst =
            "    fn name() -> String {\n        let n = N * 2;\n        n.to_string()\n    }";
        let src = impls_of(
            "pub trait Shape { fn name() -> String; }",
            "impl<const N: usize> Shape for A<[u8; N]>",
            "impl<const N: usize> Shape for B<[u8; N]>",
            konst,
        );
        assert!(run(&src).is_empty(), "const generic");
        let sized = "    fn name() -> String {\n        let n = size_of::<T>();\n        n.to_string()\n    }";
        let src = impls_of(
            "pub trait Shape { fn name() -> String; }",
            "impl<T> Shape for A<T>",
            "impl<T> Shape for B<T>",
            sized,
        );
        assert!(run(&src).is_empty(), "size_of::<T>");
        let proj =
            "    fn name() -> String {\n        let v = <T>::p();\n        v.to_string()\n    }";
        let src = impls_of(
            "pub trait Shape { fn name() -> String; }",
            "impl<T: P> Shape for A<T>",
            "impl<T: Q> Shape for B<T>",
            proj,
        );
        assert!(run(&src).is_empty(), "different bounds, same spelling");
    }

    #[test]
    fn pull_up_method_rust_still_fires_when_the_impl_generic_is_unused_by_the_body() {
        let tr = "pub trait Shape { fn name() -> String; }";
        let body =
            "    fn name() -> String {\n        let base = \"x\";\n        base.to_string()\n    }";
        let src = impls_of(tr, "impl<T> Shape for A<T>", "impl<T> Shape for B<T>", body);
        assert_eq!(run(&src).len(), 1);
    }

    #[test]
    fn pull_up_method_rust_judges_free_generic_calls_by_module() {
        let tr = "pub trait Put { fn put(&self, n: u8) -> String; }";
        let body = "    fn put(&self, n: u8) -> String {\n        let s = size::<u8>();\n        n.to_string() + &s.to_string()\n    }";
        let helper = "fn size<T>() -> usize {\n    1\n}\n";
        let imp = |ty: &str| format!("pub struct {ty};\nimpl Put for {ty} {{\n{body}\n}}\n");
        let same = format!("{tr}\n{helper}{}{}", imp("A"), imp("B"));
        assert_eq!(run(&same).len(), 1, "same module as the trait");
        let moved = format!(
            "{tr}\nmod m {{\nuse super::*;\n{helper}{}{}}}\n",
            imp("A"),
            imp("B")
        );
        assert!(run(&moved).is_empty(), "impls in another module");
        let generic = "    fn put(&self, n: u8) -> String {\n        let s = n.to_string();\n        Some(n).map(|x: u8| x.to_string()).unwrap_or(s)\n    }";
        let gen_imp = |ty: &str| format!("pub struct {ty};\nimpl Put for {ty} {{\n{generic}\n}}\n");
        let src = format!("{tr}\n{}{}", gen_imp("A"), gen_imp("B"));
        assert_eq!(run(&src).len(), 1, "std-only body");
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_the_return_type_drives_inference() {
        let build = "    fn build(v: Vec<u8>) -> Self {\n        let w = v.clone();\n        w.into()\n    }";
        let src = format!(
            "pub trait Mk {{ fn build(v: Vec<u8>) -> Self; }}\npub struct A;\npub struct B;\nimpl Mk for A {{\n{build}\n}}\nimpl Mk for B {{\n{build}\n}}\n"
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_associated_type_dependent_signatures() {
        let tr = "pub trait Feat { type Context; fn jitter(c: &Self::Context) -> u32; }";
        let body = "    fn jitter(c: &Self::Context) -> u32 {\n        let n = c.len();\n        n as u32\n    }";
        let src = format!(
            "{tr}\npub struct A;\npub struct B;\nimpl Feat for A {{\n    type Context = Vec<u8>;\n{body}\n}}\nimpl Feat for B {{\n    type Context = String;\n{body}\n}}\n"
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_trait_type_arguments() {
        let tr = "pub trait Conv<T> { fn conv() -> u32; }";
        let body = "    fn conv() -> u32 {\n        let a = 1;\n        a + 2\n    }";
        let src = format!(
            "{tr}\npub struct A;\npub struct B;\nimpl Conv<u8> for A {{\n{body}\n}}\nimpl Conv<u8> for B {{\n{body}\n}}\n"
        );
        assert!(run(&src).is_empty());
    }

    const HELPER_BODY: &str =
        "    fn name(&self) -> String {\n        let v = helper();\n        v.to_string()\n    }";

    fn module_impls(imp_a: &str, imp_b: &str) -> String {
        format!("pub struct A;\npub struct B;\n{imp_a}\n{imp_b}\n")
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_a_private_helper_in_another_module() {
        let helper = "fn helper() -> u8 {\n    1\n}\n";
        let imp = |ty: &str| format!("impl Shape for {ty} {{\n{HELPER_BODY}\n}}\n");
        let inner = module_impls(&imp("A"), &imp("B"));
        let tr = "pub trait Shape { fn name(&self) -> String; }\n";
        let nested = format!("{tr}mod imp {{\nuse super::*;\n{helper}{inner}}}\n");
        assert!(run(&nested).is_empty(), "trait at root, impls in `mod imp`");
        let same = format!("{tr}{helper}{inner}");
        assert_eq!(run(&same).len(), 1, "same module resolves the same name");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_per_file_types_and_single_capital_constants() {
        let tr = "pub trait Shape { fn name(&self) -> String; }\n";
        let ext = "    fn name(&self) -> String {\n        let e = Inst::Extend { a: 1 };\n        e.to_string()\n    }";
        let konst =
            "    fn name(&self) -> String {\n        let e = K;\n        e.to_string()\n    }";
        for body in [ext, konst] {
            let file = |ty: &str| {
                format!("use crate::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n{body}\n}}\n")
            };
            let (x, y) = (file("A"), file("B"));
            let lib = format!("mod x;\nmod y;\n{tr}");
            let found = run_files(&[("src/lib.rs", &lib), ("src/x.rs", &x), ("src/y.rs", &y)]);
            assert!(found.is_empty(), "{body}: {found:?}");
        }
    }

    #[test]
    fn pull_up_method_rust_still_fires_across_files_for_std_only_bodies() {
        let tr = "pub trait Shape { fn name(&self) -> String; }\n";
        let body = "    fn name(&self) -> String {\n        let v = Vec::<u8>::new();\n        v.len().to_string()\n    }";
        let file = |ty: &str| {
            format!("use crate::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n{body}\n}}\n")
        };
        let (x, y) = (file("A"), file("B"));
        let lib = format!("mod x;\nmod y;\n{tr}");
        let found = run_files(&[("src/lib.rs", &lib), ("src/x.rs", &x), ("src/y.rs", &y)]);
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_cfg_exclusive_impls() {
        let tr = "pub trait Shape { fn name(&self) -> String; }\n";
        let body = "    fn name(&self) -> String {\n        let base = \"x\";\n        base.to_string()\n    }";
        let src = format!(
            "{tr}pub struct W;\npub struct U;\n#[cfg(windows)]\nimpl Shape for W {{\n{body}\n}}\n#[cfg(unix)]\nimpl Shape for U {{\n{body}\n}}\n"
        );
        assert!(run(&src).is_empty(), "impl-level cfg");
        let on_fn = format!(
            "{tr}pub struct W;\npub struct U;\nimpl Shape for W {{\n    #[cfg(windows)]\n{body}\n}}\nimpl Shape for U {{\n    #[cfg(unix)]\n{body}\n}}\n"
        );
        assert!(run(&on_fn).is_empty(), "method-level cfg");
        let plain = src
            .replace("#[cfg(windows)]\n", "")
            .replace("#[cfg(unix)]\n", "");
        assert_eq!(run(&plain).len(), 1, "control without cfg");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_platform_directories_and_generated_files() {
        let tr = "pub trait Shape { fn name(&self) -> String; }\n";
        let body = "    fn name(&self) -> String {\n        let base = \"x\";\n        base.to_string()\n    }";
        let file = |ty: &str, header: &str| {
            format!(
                "{header}use crate::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n{body}\n}}\n"
            )
        };
        let lib = format!("mod a;\nmod b;\n{tr}");
        let (a, b) = (file("A", ""), file("B", ""));
        let ok = run_files(&[("src/lib.rs", &lib), ("src/a.rs", &a), ("src/b.rs", &b)]);
        assert_eq!(ok.len(), 1, "control");
        let lib = format!("mod windows;\nmod unix;\n{tr}");
        let platform = run_files(&[
            ("src/lib.rs", &lib),
            ("src/windows.rs", &a),
            ("src/unix.rs", &b),
        ]);
        assert!(platform.is_empty(), "{platform:?}");
        let (ga, gb) = (file("A", "// @generated\n"), file("B", "// @generated\n"));
        let lib = format!("mod a;\nmod b;\n{tr}");
        let generated = run_files(&[("src/lib.rs", &lib), ("src/a.rs", &ga), ("src/b.rs", &gb)]);
        assert!(generated.is_empty(), "header: {generated:?}");
        let lib = format!("mod generated;\n{tr}");
        let gen_mod = "mod a;\nmod b;\n";
        let in_dir = run_files(&[
            ("src/lib.rs", &lib),
            ("src/generated/mod.rs", gen_mod),
            ("src/generated/a.rs", &a),
            ("src/generated/b.rs", &b),
        ]);
        assert!(in_dir.is_empty(), "directory: {in_dir:?}");
    }

    #[test]
    fn pull_up_method_rust_keeps_the_known_true_positive_shapes() {
        // wasmtime `GcHeap::write_gc_ref`: 2 of 3 implementors share a body.
        let tr = "pub struct R;\npub type Res = Result<(), u8>;\npub trait GcHeap {\n    fn write_gc_ref(&mut self, dst: &mut Option<R>, src: Option<&R>) -> Res;\n}\npub struct Copying;\npub struct Null;\npub struct Drc;\n";
        let same = "    fn write_gc_ref(&mut self, dst: &mut Option<R>, src: Option<&R>) -> Res {\n        *dst = src.map(|s| s.unchecked_copy());\n        Ok(())\n    }";
        let other = "    fn write_gc_ref(&mut self, dst: &mut Option<R>, src: Option<&R>) -> Res {\n        drop(src);\n        Ok(())\n    }";
        let src = format!(
            "{tr}impl GcHeap for Copying {{\n{same}\n}}\nimpl GcHeap for Null {{\n{same}\n}}\nimpl GcHeap for Drc {{\n{other}\n}}\n"
        );
        assert_eq!(run(&src).len(), 1, "write_gc_ref shape");
        // cranelift `TargetIsa::page_size_align_log2`: macro statement then a literal.
        let tr = "pub trait TargetIsa { fn page_size_align_log2() -> u8; }\npub struct X;\npub struct Y;\n";
        let body = "    fn page_size_align_log2() -> u8 {\n        debug_assert_eq!(1 << 12, 0x1000);\n        12\n    }";
        let src = format!(
            "{tr}impl TargetIsa for X {{\n{body}\n}}\nimpl TargetIsa for Y {{\n{body}\n}}\n"
        );
        assert_eq!(run(&src).len(), 1, "page_size_align_log2 shape");
    }

    #[test]
    fn pull_up_method_rust_reads_bodies_from_the_ast_not_the_layout() {
        let tr = "pub trait Shape { fn name(&self) -> String; }\npub struct A;\npub struct B;\n";
        let src = format!(
            "{tr}impl Shape for A {{ fn name(&self) -> String {{ let base = \"x\"; base.to_string() }} }}\nimpl Shape for B {{\n    fn name(&self) -> String {{\n        let base = \"x\";\n        base.to_string()\n    }}\n}}\n"
        );
        assert_eq!(run(&src).len(), 1);
    }

    #[test]
    fn pull_up_method_rust_does_not_confuse_a_trait_with_a_same_named_struct() {
        let tr = "pub mod x;\npub mod y;\npub trait TargetIsa {\n    fn align() -> u8;\n}\n";
        let body = "    fn align() -> u8 {\n        let a = 1;\n        a + 11\n    }";
        let imp = |ty: &str| {
            format!(
                "use super::TargetIsa;\npub struct {ty};\nimpl TargetIsa for {ty} {{\n{body}\n}}\n"
            )
        };
        let (x, y) = (imp("X"), imp("Y"));
        let meta = "pub struct TargetIsa {\n    pub n: u8,\n}\nimpl TargetIsa {\n    pub fn new() -> Self {\n        TargetIsa { n: 1 }\n    }\n}\n";
        let found = run_files(&[
            ("src/lib.rs", "mod isa;\nmod meta;\n"),
            ("src/isa/mod.rs", tr),
            ("src/isa/x/mod.rs", &x),
            ("src/isa/y/mod.rs", &y),
            ("src/meta/mod.rs", meta),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
    }

    /// `impl Shape for {ty}` with `body` as `fn name`, behind `header` (imports, attributes).
    fn shape_file(header: &str, ty: &str, body: &str) -> String {
        format!(
            "{header}use crate::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n"
        )
    }

    /// `src/lib.rs` plus `a.rs` and `b.rs` holding one impl each.
    fn two_files(lib: &str, header: &str, body: &str) -> Vec<ArchFinding> {
        let (a, b) = (shape_file(header, "A", body), shape_file(header, "B", body));
        run_files(&[("src/lib.rs", lib), ("src/a.rs", &a), ("src/b.rs", &b)])
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_a_method_needs_an_imported_extension_trait() {
        let ext = "pub mod ext {\n    pub trait Joiner { fn jn(&self) -> String; }\n    impl Joiner for Vec<String> { fn jn(&self) -> String { self.concat() } }\n}\n";
        let body =
            "        let mut w = Vec::new();\n        w.push(String::new());\n        w.jn()\n";
        let imp = "use crate::ext::Joiner;\n";
        let lib = format!("mod a;\nmod b;\n{SHAPE}{ext}");
        let found = two_files(&lib, imp, body);
        assert!(found.is_empty(), "{found:?}");
        let lib = format!("mod a;\nmod b;\n{imp}{SHAPE}{ext}");
        assert_eq!(two_files(&lib, imp, body).len(), 1, "trait file imports it");
        let inherent = "        let mut w = Vec::new();\n        w.push(String::new());\n        w.unchecked()\n";
        let cfg = "pub struct Cfg;\n";
        let lib = format!("mod a;\nmod b;\n{SHAPE}{ext}{cfg}");
        let found = two_files(&lib, "use crate::Cfg;\nuse crate::ext::Joiner;\n", inherent);
        assert_eq!(
            found.len(),
            1,
            "inherent method beside unrelated imports: {found:?}"
        );
        let std_only =
            "        let mut w = Vec::new();\n        w.push(String::new());\n        w.concat()\n";
        let lib = format!("mod a;\nmod b;\n{SHAPE}{ext}");
        assert_eq!(two_files(&lib, imp, std_only).len(), 1, "std method");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_write_macros_needing_an_imported_trait() {
        let body = "        let mut s = String::new();\n        write!(s, \"x{}\", 1).unwrap();\n        s\n";
        let imp = "use std::fmt::Write;\n";
        let lib = format!("mod a;\nmod b;\n{SHAPE}");
        let found = two_files(&lib, imp, body);
        assert!(found.is_empty(), "{found:?}");
        let lib = format!("mod a;\nmod b;\n{imp}{SHAPE}");
        assert_eq!(two_files(&lib, imp, body).len(), 1, "trait file imports it");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_a_per_module_function_passed_as_a_value() {
        let body = "        let v = [1, 2];\n        v.iter().map(helper).count().to_string()\n";
        let imp = |ty: &str| {
            format!("impl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n")
        };
        let helper = |n: u8| format!("fn helper(x: &i32) -> i32 {{ *x + {n} }}\n");
        let split = format!(
            "{SHAPE}pub struct A;\npub struct B;\nmod a {{\nuse super::*;\n{}{}}}\nmod b {{\nuse super::*;\n{}{}}}\n",
            helper(1),
            imp("A"),
            helper(2),
            imp("B")
        );
        assert!(run(&split).is_empty(), "per-module helper");
        let same = format!(
            "{SHAPE}pub struct A;\npub struct B;\n{}{}{}",
            helper(1),
            imp("A"),
            imp("B")
        );
        assert_eq!(run(&same).len(), 1, "same module resolves the same helper");
        let local = "        let v = [1, 2];\n        let f = |x: &i32| *x + 1;\n        v.iter().map(f).count().to_string()\n";
        assert_eq!(run(&two_impls(SHAPE, local)).len(), 1, "local closure");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_free_calls_and_values_inside_macro_arguments() {
        let call = "        let v = 1;\n        format!(\"{:?}\", vec![helper(), v])\n";
        let value = "        let v = 1;\n        format!(\"{:?}\", vec![helper, v].len())\n";
        for body in [call, value] {
            let imp = |ty: &str| {
                format!(
                    "impl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n"
                )
            };
            let split = format!(
                "{SHAPE}pub struct A;\npub struct B;\nmod a {{\nuse super::*;\nfn helper() -> u32 {{ 1 }}\n{}}}\nmod b {{\nuse super::*;\nfn helper() -> u32 {{ 2 }}\n{}}}\n",
                imp("A"),
                imp("B")
            );
            assert!(run(&split).is_empty(), "{body}");
        }
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_per_module_macros() {
        let body =
            "        let v = 1;\n        let s = mine!();\n        format!(\"{}{}\", s, v)\n";
        let imp = |ty: &str| {
            format!("impl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n")
        };
        let mac = |s: &str| format!("macro_rules! mine {{ () => {{ \"{s}\".to_string() }} }}\n");
        let split = format!(
            "{SHAPE}pub struct A;\npub struct B;\nmod a {{\nuse super::*;\n{}{}}}\nmod b {{\nuse super::*;\n{}{}}}\n",
            mac("a"),
            imp("A"),
            mac("b"),
            imp("B")
        );
        assert!(run(&split).is_empty());
        let same = format!(
            "{}{SHAPE}pub struct A;\npub struct B;\n{}{}",
            mac("a"),
            imp("A"),
            imp("B")
        );
        assert!(run(&same).is_empty(), "any non-std macro is coarse silence");
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_the_body_names_an_impl_lifetime() {
        let body =
            "        let s: &'a str = \"xy\";\n        let n = s.len();\n        n.to_string()\n";
        let imp = |ty: &str, lt: &str| {
            format!(
                "pub struct {ty}<'a>(&'a str);\nimpl{lt} Shape for {ty}{lt} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n"
            )
        };
        let src = format!("{SHAPE}{}{}", imp("A", "<'a>"), imp("B", "<'a>"));
        assert!(run(&src).is_empty(), "{src}");
    }

    #[test]
    fn pull_up_method_rust_groups_bodies_that_differ_only_in_comments() {
        let one_line = "        let base = \"x\"; /* c */ base.to_string()\n";
        let spread = "        // different comment\n        let base =\n            \"x\";\n        base.to_string()\n";
        let src = format!(
            "{SHAPE}{}{}",
            imp("Shape", "A", one_line),
            imp("Shape", "B", spread)
        );
        assert_eq!(run(&src).len(), 1, "{src}");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_impls_in_cfg_exclusive_modules() {
        let body = "        let base = \"x\";\n        base.to_string()\n";
        let imp = |ty: &str| {
            format!("impl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n")
        };
        let src = format!(
            "{SHAPE}pub struct A;\npub struct B;\n#[cfg(unix)]\nmod u {{\nuse super::*;\n{}}}\n#[cfg(windows)]\nmod w {{\nuse super::*;\n{}}}\n",
            imp("A"),
            imp("B")
        );
        assert!(run(&src).is_empty(), "inline modules");
        let plain = src
            .replace("#[cfg(unix)]\n", "")
            .replace("#[cfg(windows)]\n", "");
        assert_eq!(run(&plain).len(), 1, "control without cfg");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_impls_in_cfg_gated_module_files() {
        let body = "        let base = \"x\";\n        base.to_string()\n";
        let (a, b) = (shape_file("", "A", body), shape_file("", "B", body));
        let files = |lib: &str| {
            run_files(&[
                ("src/lib.rs", lib),
                ("src/imp_one.rs", &a),
                ("src/imp_two.rs", &b),
            ])
        };
        let gated = format!("{SHAPE}#[cfg(unix)]\nmod imp_one;\n#[cfg(windows)]\nmod imp_two;\n");
        assert!(files(&gated).is_empty(), "cfg on the `mod x;` declarations");
        let plain = format!("{SHAPE}mod imp_one;\nmod imp_two;\n");
        assert_eq!(files(&plain).len(), 1, "control without cfg");
        let feat = format!(
            "{SHAPE}#[cfg(feature = \"one\")]\nmod imp_one;\n#[cfg(feature = \"two\")]\nmod imp_two;\n"
        );
        assert_eq!(
            files(&feat).len(),
            1,
            "features are additive, not exclusive"
        );
        let nested = format!("{SHAPE}#[cfg(unix)]\nmod outer;\nmod imp_two;\n");
        let outer = "mod imp_one;\n";
        let (c, d) = (shape_file("", "A", body), shape_file("", "B", body));
        let found = run_files(&[
            ("src/lib.rs", &nested),
            ("src/outer/mod.rs", outer),
            ("src/outer/imp_one.rs", &c),
            ("src/imp_two.rs", &d),
        ]);
        assert!(found.is_empty(), "{found:?}");
    }
    /// Two `mod`s (`a`, `b`) behind `head`, each importing `uses` and implementing `Shape` for
    /// its own type with `body` as `fn name`.
    fn inline_pair(head: &str, uses: &str, body: &str) -> String {
        let imp = |ty: &str| {
            format!("impl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n")
        };
        format!(
            "{head}pub struct A;\npub struct B;\nmod a {{\nuse super::*;\n{uses}{}}}\nmod b {{\nuse super::*;\n{uses}{}}}\n",
            imp("A"),
            imp("B")
        )
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_any_std_trait_method_behind_an_extra_import() {
        let cases = [
            (
                "use std::io::BufRead;\n",
                "let c = std::io::Cursor::new(\"a\\nb\");\nc.lines().count().to_string()\n",
            ),
            (
                "use std::io::Read;\n",
                "let b = [1u8, 2];\nlet n = (&b[..]).bytes().count();\nn.to_string()\n",
            ),
            (
                "use std::io::Read;\n",
                "let b = [1u8, 2];\nlet n = (&b[..]).take(1).bytes().count();\nn.to_string()\n",
            ),
            (
                "use std::os::unix::ffi::OsStrExt;\n",
                "let o = std::ffi::OsStr::new(\"x\");\nlet n = o.as_bytes().len();\nn.to_string()\n",
            ),
            (
                "use std::str::FromStr;\n",
                "let n = i32::from_str(\"1\").unwrap_or(0);\nn.to_string()\n",
            ),
            (
                "use std::ops::Shl;\n",
                "let a = 1u32;\nlet n = a.shl(2);\nn.to_string()\n",
            ),
        ];
        for (uses, body) in cases {
            let body = format!("        {}", body.replace('\n', "\n        "));
            let split = inline_pair(SHAPE, uses, &body);
            assert!(run(&split).is_empty(), "{uses}{body}");
            let imported = format!("{uses}{split}");
            assert_eq!(run(&imported).len(), 1, "trait module imports it: {uses}");
        }
    }

    #[test]
    fn pull_up_method_rust_still_fires_when_an_extra_import_cannot_change_the_calls() {
        let uses = "use std::io::BufRead;\n";
        let body = "        let v = 1..3;\n        v.map(|x| x + 1).count().to_string()\n";
        assert_eq!(
            run(&inline_pair(SHAPE, uses, body)).len(),
            1,
            "prelude methods only"
        );
        let body = "        let v = 1..3;\n        v.count().to_string()\n";
        let typed = "use std::collections::HashMap;\n";
        let found = run(&inline_pair(SHAPE, typed, body));
        assert_eq!(found.len(), 1, "no non-prelude method call: {found:?}");
        let found = run(&inline_pair(
            SHAPE,
            "",
            "        let v = vec![1];\n        v.push_none().to_string()\n",
        ));
        assert_eq!(
            found.len(),
            1,
            "`use super::*` of the trait's own module: {found:?}"
        );
    }

    #[test]
    fn pull_up_method_rust_judges_a_repo_trait_import_by_the_methods_it_declares() {
        let lens = "pub trait Len { fn len(&self) -> usize; }\nimpl Len for u8 { fn len(&self) -> usize { 1 } }\n";
        let body = "        let x = 5u8;\n        let n = x.len();\n        n.to_string()\n";
        let split = inline_pair(&format!("{SHAPE}{lens}"), "use crate::Len;\n", body);
        assert!(
            run(&split).is_empty(),
            "`len` comes from the imported repo trait"
        );
        let other =
            "        let v = vec![1u8];\n        let n = v.is_empty();\n        n.to_string()\n";
        let split = inline_pair(&format!("{SHAPE}{lens}"), "use crate::Len;\n", other);
        assert_eq!(
            run(&split).len(),
            1,
            "inherent method, repo trait import is irrelevant"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_an_import_shadows_a_prelude_name_the_body_uses() {
        let body = "        let r: Result<u8> = Ok(1);\n        r.map(|x| x.to_string()).unwrap_or_default()\n";
        for uses in ["use std::io::Result;\n", "use std::fmt::Result;\n"] {
            let split = inline_pair(SHAPE, uses, body);
            assert!(run(&split).is_empty(), "{uses}");
            let same = format!("{uses}{split}");
            assert_eq!(
                run(&same).len(),
                1,
                "trait module has the same import: {uses}"
            );
        }
        let alias = inline_pair(SHAPE, "use std::io::Result as IoResult;\n", body);
        assert_eq!(run(&alias).len(), 1, "an alias shadows nothing");
        let glob = inline_pair(SHAPE, "use std::io::*;\n", body);
        assert!(run(&glob).is_empty(), "a glob can shadow `Result`");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_by_value_self_without_a_sized_guarantee() {
        let body = "        let v = 1;\n        v.to_string()\n";
        let decl = |sig: &str| format!("pub trait Shape {{ fn name({sig}) -> String; }}\n");
        let run_with = |d: &str| {
            let imp = |ty: &str| {
                format!(
                    "pub struct {ty};\nimpl Shape for {ty} {{\n    fn name(self) -> String {{\n{body}    }}\n}}\n"
                )
            };
            run(&format!("{d}{}{}", imp("A"), imp("B")))
        };
        assert!(run_with(&decl("self")).is_empty(), "by-value self");
        assert!(run_with(&decl("mut self")).is_empty(), "mut self");
        let guarded = "pub trait Shape { fn name(self) -> String where Self: Sized; }\n";
        assert_eq!(run_with(guarded).len(), 1, "`where Self: Sized`");
        let sized = "pub trait Shape: Sized { fn name(self) -> String; }\n";
        assert_eq!(run_with(sized).len(), 1, "`: Sized` supertrait");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_a_macro_defined_after_the_trait() {
        let body = "        let v = 1;\n        format!(\"{}\", twice!(v))\n";
        let mac = "macro_rules! twice { ($e:expr) => { $e * 2 }; }\n";
        let imp = |ty: &str| {
            format!(
                "pub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n"
            )
        };
        let after = format!("{SHAPE}{mac}{}{}", imp("A"), imp("B"));
        assert!(run(&after).is_empty(), "macro after the trait");
        let before = format!("{mac}{SHAPE}{}{}", imp("A"), imp("B"));
        assert!(
            run(&before).is_empty(),
            "any non-std macro is coarse silence"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_a_member_private_to_a_module_around_the_impls() {
        let imp = |ty: &str, call: &str| {
            format!(
                "use crate::Shape;\nuse super::Heap;\npub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self, h: &Heap) -> String {{\n        let n = {call};\n        n.to_string()\n    }}\n}}\n"
            )
        };
        let heap = |vis: &str| {
            format!(
                "pub struct Heap {{ {vis} size: usize }}\nimpl Heap {{ {vis} fn secret(&self) -> usize {{ 1 }} }}\nmod a;\nmod b;\n"
            )
        };
        let tr =
            "use crate::heap::Heap;\npub trait Shape { fn name(&self, h: &Heap) -> String; }\n";
        let run_heap = |vis: &str, call: &str| {
            run_files(&[
                (
                    "src/lib.rs",
                    "mod traits;\nmod heap;\npub use traits::Shape;\n",
                ),
                ("src/traits.rs", tr),
                ("src/heap/mod.rs", &heap(vis)),
                ("src/heap/a.rs", &imp("A", call)),
                ("src/heap/b.rs", &imp("B", call)),
            ])
        };
        assert!(run_heap("", "h.secret()").is_empty(), "private method");
        assert!(run_heap("", "h.size").is_empty(), "private field");
        assert_eq!(
            run_heap("pub(super)", "h.secret()").len(),
            1,
            "pub(super) from a module whose parent is the crate root is visible everywhere"
        );
        assert_eq!(
            run_heap("pub(crate)", "h.secret()").len(),
            1,
            "pub(crate) method"
        );
        assert_eq!(run_heap("pub", "h.size").len(), 1, "pub field");
    }
    /// `a` and `b` modules (each `use super::*;` plus `uses`) implementing a trait declared as
    /// `decl` with `sig` as the method signature; `attr_a`/`attr_b` precede the modules.
    fn sig_pair(head: &str, sig: &str, uses: &str, body: &str, attrs: (&str, &str)) -> String {
        let imp = |ty: &str| format!("impl Shape for {ty} {{\n    {sig} {{\n{body}    }}\n}}\n");
        format!(
            "{head}pub trait Shape {{ {sig}; }}\npub struct A;\npub struct B;\n{}mod a {{\nuse super::*;\n{uses}{}}}\n{}mod b {{\nuse super::*;\n{uses}{}}}\n",
            attrs.0,
            imp("A"),
            attrs.1,
            imp("B")
        )
    }

    const SIG: &str = "fn name(&self) -> String";

    #[test]
    fn pull_up_method_rust_fires_across_modules_for_primitive_paths_and_inferred_types() {
        let bodies = [
            "        let n = (1..3u8).collect::<Vec<_>>().len();\n        n.to_string()\n",
            "        let m = i64::from(u8::MAX);\n        let c = char::from_u32(65);\n        format!(\"{m}{c:?}\")\n",
            "        let ok = u8::try_from(300u32).is_ok();\n        let n = str::len(\"ab\");\n        format!(\"{ok}{n}\")\n",
        ];
        for body in bodies {
            let found = run(&sig_pair("", SIG, "", body, ("", "")));
            assert_eq!(found.len(), 1, "{body}: {found:?}");
        }
    }

    #[test]
    fn pull_up_method_rust_fires_across_modules_for_parameters_prelude_fns_and_fn_generics() {
        let param = "fn name(&self, apply: &dyn Fn(u8) -> u8) -> String";
        let body = "        let v = apply(1);\n        v.to_string()\n";
        let found = run(&sig_pair("", param, "", body, ("", "")));
        assert_eq!(
            found.len(),
            1,
            "parameter called like a function: {found:?}"
        );
        let body = "        let v = vec![1u8];\n        let n = size_of::<u8>();\n        drop(v);\n        n.to_string()\n";
        let found = run(&sig_pair("", SIG, "", body, ("", "")));
        assert_eq!(found.len(), 1, "prelude functions: {found:?}");
        let generic = "fn name<T: Default + ToString>(&self) -> String";
        let body = "        let v = T::default();\n        v.to_string()\n";
        let found = run(&sig_pair("", generic, "", body, ("", "")));
        assert_eq!(
            found.len(),
            1,
            "a path rooted at the method's own generic: {found:?}"
        );
    }

    #[test]
    fn pull_up_method_rust_treats_additive_feature_cfgs_on_inline_modules_as_non_exclusive() {
        let body = "        let v = 1;\n        v.to_string()\n";
        let feat = ("#[cfg(feature = \"one\")]\n", "#[cfg(feature = \"two\")]\n");
        assert_eq!(
            run(&sig_pair("", SIG, "", body, feat)).len(),
            1,
            "features add up"
        );
        let os = ("#[cfg(unix)]\n", "#[cfg(windows)]\n");
        assert!(
            run(&sig_pair("", SIG, "", body, os)).is_empty(),
            "target cfgs exclude"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_an_anonymous_or_external_trait_import() {
        let ext = "pub mod ext { pub trait Joiner { fn jn(&self) -> String; } impl Joiner for Vec<String> { fn jn(&self) -> String { self.concat() } } }\n";
        let body =
            "        let mut w = Vec::new();\n        w.push(String::new());\n        w.jn()\n";
        let head = ext;
        let anon = sig_pair(head, SIG, "use crate::ext::Joiner as _;\n", body, ("", ""));
        assert!(run(&anon).is_empty(), "`as _` import");
        let anon_ok = format!("use crate::ext::Joiner as _;\n{anon}");
        assert_eq!(run(&anon_ok).len(), 1, "trait module has it too");
        let external = sig_pair("", SIG, "use serde_ext::VecExt;\n", body, ("", ""));
        assert!(run(&external).is_empty(), "an external crate's trait");
        let write = "        let mut v: Vec<u8> = Vec::new();\n        v.write_all(b\"x\").unwrap();\n        v.len().to_string()\n";
        let std_write = sig_pair("", SIG, "use std::io::Write;\n", write, ("", ""));
        assert!(run(&std_write).is_empty(), "std trait method");
        let hash = "        let mut h = std::collections::hash_map::DefaultHasher::new();\n        1u8.hash(&mut h);\n        h.finish().to_string()\n";
        let std_hash = sig_pair("", SIG, "use std::hash::{Hash, Hasher};\n", hash, ("", ""));
        assert!(run(&std_hash).is_empty(), "Hash and Hasher");
    }
    /// `a` and `b` (each `use super::Shape;` plus `uses`) behind `top`, one impl in each; unlike
    /// `inline_pair` they do not glob the trait's scope.
    fn modules(top: &str, uses: &str, body: &str) -> String {
        let imp = |m: &str, ty: &str| {
            format!(
                "pub mod {m} {{\nuse super::Shape;\n{uses}pub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n}}\n"
            )
        };
        format!("{top}\n{}{}", imp("a", "A"), imp("b", "B"))
    }

    fn split_modules(top: &str, uses: &str, body: &str) -> String {
        format!("{}{SHAPE}", modules(top, uses, body))
    }

    const PLAIN: &str = "        let m = 1u32 + 1;\n        m.to_string()\n";

    #[test]
    fn pull_up_method_rust_is_silent_when_the_trait_module_binds_a_name_the_body_uses() {
        let result = "        let r: Result<u8, std::num::ParseIntError> = \"1\".parse::<u8>();\n        format!(\"{:?}\", r)\n";
        let borrow = "        let c = std::rc::Rc::new(std::cell::RefCell::new(1u8));\n        let v = *c.borrow();\n        v.to_string()\n";
        let swap = |root: &str| {
            format!(
                "        let mut x = 1;\n        let mut y = 2;\n        {root}::mem::swap(&mut x, &mut y);\n        format!(\"{{x}}{{y}}\")\n"
            )
        };
        let alias = "pub type Result<T> = std::result::Result<T, std::num::ParseIntError>;";
        let dbl = "pub trait Dbl { fn to_string(&self) -> String; }\nimpl Dbl for u32 { fn to_string(&self) -> String { String::new() } }";
        let cases = [
            ("type Result<T>", alias, result.to_string()),
            ("fmt::Result", "use std::fmt::Result;", result.to_string()),
            ("io glob", "use std::io::*;", result.to_string()),
            ("fmt glob", "use std::fmt::*;", result.to_string()),
            ("Borrow", "use std::borrow::Borrow;", borrow.to_string()),
            ("Borrow glob", "use std::borrow::*;", borrow.to_string()),
            (
                "variant glob",
                "pub enum Opt { None, Some(u8) }\nuse Opt::*;",
                "        let o: Option<u8> = Some(1);\n        format!(\"{:?}\", o.is_some())\n"
                    .to_string(),
            ),
            (
                "struct Vec",
                "pub struct Vec;",
                "        let v: Vec<u8> = Vec::new();\n        v.len().to_string()\n".to_string(),
            ),
            (
                "fn drop",
                "pub fn drop() {}",
                "        let s = String::new();\n        drop(s);\n        1.to_string()\n"
                    .to_string(),
            ),
            ("mod core", "pub mod core {}", swap("core")),
            ("mod std", "pub mod std {}", swap("std")),
            (
                "type u8",
                "pub type u8 = u16;",
                "        let x: u8 = 200;\n        x.wrapping_add(100).to_string()\n".to_string(),
            ),
            (
                "local trait method",
                dbl,
                "        let n = 1u32;\n        n.to_string()\n".to_string(),
            ),
        ];
        for (what, top, body) in cases {
            let found = run(&split_modules(top, "", &body));
            assert!(found.is_empty(), "{what}: {found:?}");
        }
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_both_modules_declare_their_own_item_of_one_name() {
        let body = "        let r: Result<u8> = Ok(1);\n        format!(\"{:?}\", r)\n";
        let alias = |e: &str| format!("pub type Result<T> = std::result::Result<T, {e}>;");
        let both = split_modules(&alias("u8"), &format!("{}\n", alias("u16")), body);
        let found = run(&both);
        assert!(
            found.is_empty(),
            "two different `Result` aliases: {found:?}"
        );
        let other = split_modules(&alias("u8"), "pub type Other = u8;\n", PLAIN);
        assert_eq!(
            run(&other).len(),
            1,
            "control: the body names neither alias"
        );
    }

    #[test]
    fn pull_up_method_rust_still_fires_when_the_trait_module_binds_names_the_body_does_not_use() {
        for top in [
            "use std::fmt::*;",
            "use std::borrow::Borrow;",
            "pub struct Vec;",
            "pub mod util {}",
            "use std::fmt::Result as FmtResult;",
            "pub type Wrapper = Vec<u8>;",
            "pub trait Dbl { fn dbl(&self) -> u32; }",
            "pub enum Kind { Left, Right }\nuse Kind::*;",
        ] {
            let found = run(&split_modules(top, "", PLAIN));
            assert_eq!(found.len(), 1, "{top}: {found:?}");
        }
        let alias = "pub type Result<T> = std::result::Result<T, ()>;\n";
        let body = "        let r: Result<u8> = Ok(1);\n        r.map(|x| x.to_string()).unwrap_or_default()\n";
        let globbing = inline_pair(&format!("{SHAPE}{alias}"), "", body);
        assert_eq!(
            run(&globbing).len(),
            1,
            "`use super::*` sees the trait module's own alias"
        );
        let plain = split_modules(alias, "", body);
        assert!(run(&plain).is_empty(), "control: without the glob");
    }

    #[test]
    fn pull_up_method_rust_reads_glob_variants_from_the_repo_enums() {
        let body = "        let o: Option<u8> = Some(1);\n        format!(\"{:?}\", o.is_some())\n";
        let some = "pub enum Kind { None, Some(u8) }\nuse Kind::*;";
        let other = "pub enum Kind { Left, Right }\nuse Kind::*;";
        assert!(
            run(&split_modules(some, "", body)).is_empty(),
            "variant `Some`"
        );
        assert_eq!(
            run(&split_modules(other, "", body)).len(),
            1,
            "unrelated variants"
        );
        let unknown = "use extern_enums::Kind::*;";
        assert!(
            run(&split_modules(unknown, "", body)).is_empty(),
            "an enum outside the repo could bring any prelude name"
        );
        let ordering = "use std::cmp::Ordering::*;";
        assert_eq!(
            run(&split_modules(ordering, "", body)).len(),
            1,
            "std Ordering"
        );
        let uses_less = "        let o = 1.cmp(&2) == Less;\n        o.to_string()\n";
        assert!(
            run(&split_modules(ordering, "", uses_less)).is_empty(),
            "variant `Less`"
        );
        // the same glob on the impl side
        let impl_side = split_modules(
            "pub enum Kind { None, Some(u8) }",
            "use crate::Kind::*;",
            body,
        );
        assert!(run(&impl_side).is_empty(), "impl module globs `Some`");
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_a_file_defines_a_macro_named_like_a_std_one() {
        let vec_body = "        let v = vec![1u32, 2];\n        v.len().to_string()\n";
        let vec_mac = "macro_rules! vec { ($($x:tt)*) => { Vec::<u32>::new() }; }\n";
        let imps = modules("", "", vec_body);
        let before = format!("{vec_mac}{imps}{SHAPE}");
        let between = format!("{imps}{vec_mac}{SHAPE}");
        let after = format!("{imps}{SHAPE}{vec_mac}");
        for (what, src) in [("before", before), ("between", between), ("after", after)] {
            assert!(run(&src).is_empty(), "{what}");
        }
        let fmt_mac = "macro_rules! format { ($($x:tt)*) => { String::from(\"s\") }; }\n";
        let fmt_body = "        let s = format!(\"{}\", 1u32 + 1);\n        s\n";
        let src = format!("{}{fmt_mac}{SHAPE}", modules("", "", fmt_body));
        assert!(run(&src).is_empty(), "format!");
        let other = format!("{imps}{SHAPE}macro_rules! other {{ () => {{ 1 }}; }}\n");
        assert_eq!(run(&other).len(), 1, "a macro of another name");
        let unused_vec = format!("{}{vec_mac}{SHAPE}", modules("", "", PLAIN));
        assert_eq!(run(&unused_vec).len(), 1, "the body never invokes `vec!`");
    }

    fn run_tree(files: &[(&str, &str)]) -> Vec<ArchFinding> {
        TempRepo::new("pull-up-method-rust", files)
            .run_registry_entry("pull-up-method-rust", &ArchitectureConfig::default())
            .expect("check runs")
    }

    #[test]
    fn pull_up_method_rust_needs_edition_2021_for_the_prelude_conversion_traits() {
        let cases = [
            (
                "convert::TryFrom",
                "        let v = u8::try_from(1u32);\n        format!(\"{}\", v.is_ok())\n",
            ),
            (
                "convert::TryInto",
                "        let r: Result<u8, _> = 1u32.try_into();\n        format!(\"{}\", r.is_ok())\n",
            ),
            (
                "iter::FromIterator",
                "        let s = String::from_iter(vec!['a', 'b']);\n        s.len().to_string()\n",
            ),
        ];
        let manifest = |ed: &str| format!("[package]\nname = \"app\"\n{ed}\n");
        for (path, body) in cases {
            let uses = format!("use std::{path};\n");
            let src = split_modules("", &uses, body);
            let found = |ed: &str, src: &str| {
                run_tree(&[("Cargo.toml", &manifest(ed)), ("src/lib.rs", src)]).len()
            };
            for ed in ["", "edition = \"2015\"", "edition = \"2018\""] {
                assert_eq!(found(ed, &src), 0, "{path} in `{ed}`");
            }
            for ed in ["edition = \"2021\"", "edition = \"2024\""] {
                assert_eq!(found(ed, &src), 1, "{path} in `{ed}`");
            }
            let imported = format!("{uses}{src}");
            assert_eq!(
                found("edition = \"2018\"", &imported),
                1,
                "{path}: the trait's module imports it too"
            );
            let no_manifest = run_tree(&[("src/lib.rs", &src)]);
            assert!(no_manifest.is_empty(), "{path}: unknown edition");
        }
    }

    #[test]
    fn pull_up_method_rust_follows_a_workspace_inherited_edition() {
        let body = "        let v = u8::try_from(1u32);\n        format!(\"{}\", v.is_ok())\n";
        let src = split_modules("", "use std::convert::TryFrom;\n", body);
        let ws = |ed: &str| {
            format!(
                "[workspace]\nmembers = [\".\"]\n[workspace.package]\nedition = \"{ed}\"\n[package]\nname = \"app\"\nedition.workspace = true\n"
            )
        };
        let found = |ed: &str| run_tree(&[("Cargo.toml", &ws(ed)), ("src/lib.rs", &src)]).len();
        assert_eq!(found("2018"), 0);
        assert_eq!(found("2021"), 1);
    }

    #[test]
    fn pull_up_method_rust_never_groups_impls_across_crate_targets() {
        let tr = "pub trait Shape { fn name(&self) -> String; }\n";
        let imp = |ty: &str| {
            format!(
                "use base::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n{PLAIN}    }}\n}}\n"
            )
        };
        let ws = "[workspace]\nmembers = [\"base\", \"app\"]\n";
        let pkg =
            |n: &str, deps: &str| format!("[package]\nname = \"{n}\"\nedition = \"2021\"\n{deps}");
        let (base, app) = (
            pkg("base", ""),
            pkg("app", "[dependencies]\nbase = { path = \"../base\" }\n"),
        );
        let a = format!(
            "pub mod a {{\n{}}}\npub mod b {{\n{}}}\n",
            imp("A"),
            imp("B")
        );
        let cross = run_tree(&[
            ("Cargo.toml", ws),
            ("base/Cargo.toml", &base),
            ("base/src/lib.rs", tr),
            ("app/Cargo.toml", &app),
            ("app/src/lib.rs", &a),
        ]);
        assert!(
            cross.is_empty(),
            "trait in `base`, impls in `app`: {cross:?}"
        );
        let same_a = format!(
            "{tr}{}",
            modules("", "", PLAIN).replace("use super::Shape;", "use crate::Shape;")
        );
        let same = run_tree(&[
            ("Cargo.toml", ws),
            ("base/Cargo.toml", &base),
            ("base/src/lib.rs", &same_a),
            ("app/Cargo.toml", &app),
            ("app/src/lib.rs", "pub fn f() {}\n"),
        ]);
        assert_eq!(same.len(), 1, "control: both in `base`: {same:?}");
        // binaries are crates of their own, whatever the trait's package is
        let bin = |ty: &str, n: u8| {
            format!(
                "use app::Shape;\nfn helper() -> u32 {{ {n} }}\npub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n        let m = helper();\n        m.to_string()\n    }}\n}}\nfn main() {{}}\n"
            )
        };
        let bins = run_tree(&[
            ("Cargo.toml", &pkg("app", "")),
            ("src/lib.rs", tr),
            ("src/bin/a.rs", &bin("A", 1)),
            ("src/bin/b.rs", &bin("B", 2)),
        ]);
        assert!(bins.is_empty(), "{bins:?}");
        let main = "mod a;\nmod b;\npub trait Shape { fn name(&self) -> String; }\nfn main() {}\n";
        let body = |ty: &str| {
            format!(
                "use crate::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n{PLAIN}    }}\n}}\n"
            )
        };
        let same_bin = run_tree(&[
            ("Cargo.toml", &pkg("app", "")),
            ("src/lib.rs", "pub fn x() {}\n"),
            ("src/main.rs", main),
            ("src/a.rs", &body("A")),
            ("src/b.rs", &body("B")),
        ]);
        assert_eq!(
            same_bin.len(),
            1,
            "control: modules of one binary: {same_bin:?}"
        );
        let tests = run_tree(&[
            ("Cargo.toml", &pkg("app", "")),
            ("src/lib.rs", tr),
            ("tests/t1.rs", &bin("A", 1).replace("fn main() {}", "")),
            ("tests/t2.rs", &bin("B", 2).replace("fn main() {}", "")),
        ]);
        assert!(
            tests.is_empty(),
            "integration tests are separate crates: {tests:?}"
        );
    }

    /// Both impls in `mod a`, the trait at the crate root, `extra` declared inside `a`.
    fn both_in_a(extra: &str, sig: &str, body: &str) -> String {
        format!(
            "pub mod a {{\n    use super::Shape;\n{extra}\n    pub struct A;\n    pub struct B;\n    impl Shape for A {{\n        {sig} {{\n{body}        }}\n    }}\n    impl Shape for B {{\n        {sig} {{\n{body}        }}\n    }}\n}}\npub trait Shape {{ {sig}; }}\n"
        )
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_items_only_a_module_around_the_impls_can_name() {
        let field_sig = "fn name(&self, p: &crate::a::inner::P) -> String";
        let field = |vis: &str| format!("    pub mod inner {{ pub struct P {{ {vis} x: u32 }} }}");
        let read_field = "            let v = p.x + 1;\n            v.to_string()\n";
        let path_body = "            let v = crate::a::helper();\n            v.to_string()\n";
        let nested = "            let v = crate::a::u::helper();\n            v.to_string()\n";
        let method_sig = "fn name(&self, p: &crate::a::P) -> String";
        let call = "            let v = p.secret() + 1;\n            v.to_string()\n";
        let cases: Vec<(&str, String, &str, &str)> = vec![
            ("pub(super) field", field("pub(super)"), field_sig, read_field),
            ("pub(in crate::a) field", field("pub(in crate::a)"), field_sig, read_field),
            ("private field", "    pub struct P { x: u32 }".into(), method_sig, read_field),
            ("private method", "    pub struct P;\n    impl P { fn secret(&self) -> u32 { 7 } }".into(), method_sig, call),
            ("pub(in) method", "    pub struct P;\n    impl P { pub(in crate::a) fn secret(&self) -> u32 { 7 } }".into(), method_sig, call),
            ("macro impl", "    pub struct P;\n    macro_rules! mk { () => { impl P { fn secret(&self) -> u32 { 7 } } }; }\n    mk!();".into(), method_sig, call),
            ("private fn path", "    fn helper() -> u32 { 1 }".into(), SIG_NONE, path_body),
            ("pub(in) fn path", "    pub(in crate::a) fn helper() -> u32 { 1 }".into(), SIG_NONE, path_body),
            ("pub(self) fn path", "    pub(self) fn helper() -> u32 { 1 }".into(), SIG_NONE, path_body),
            ("pub(super) fn path", "    pub mod u { pub(super) fn helper() -> u32 { 1 } }".into(), SIG_NONE, nested),
            ("private mod path", "    mod u { pub fn helper() -> u32 { 1 } }".into(), SIG_NONE, nested),
            ("private struct path", "    struct Priv;\n    impl Priv { pub fn new() -> u32 { 1 } }".into(), SIG_NONE, "            let v = crate::a::Priv::new();\n            v.to_string()\n"),
            ("private use path", "    mod u { pub fn helper() -> u32 { 1 } }\n    use u::helper;".into(), SIG_NONE, path_body),
        ];
        for (what, extra, sig, body) in cases {
            let found = run(&both_in_a(&extra, sig, body));
            assert!(found.is_empty(), "{what}: {found:?}");
        }
        let controls: Vec<(&str, String, &str, &str)> = vec![
            (
                "pub(crate) field",
                field("pub(crate)"),
                field_sig,
                read_field,
            ),
            ("pub field", field("pub"), field_sig, read_field),
            (
                "pub method",
                "    pub struct P;\n    impl P { pub fn secret(&self) -> u32 { 7 } }".into(),
                method_sig,
                call,
            ),
            (
                "pub fn path",
                "    pub fn helper() -> u32 { 1 }".into(),
                SIG_NONE,
                path_body,
            ),
            (
                "pub(crate) fn path",
                "    pub(crate) fn helper() -> u32 { 1 }".into(),
                SIG_NONE,
                path_body,
            ),
            (
                "pub mod path",
                "    pub mod u { pub fn helper() -> u32 { 1 } }".into(),
                SIG_NONE,
                nested,
            ),
        ];
        for (what, extra, sig, body) in controls {
            let found = run(&both_in_a(&extra, sig, body));
            assert_eq!(found.len(), 1, "{what}: {found:?}");
        }
    }

    const SIG_NONE: &str = "fn name(&self) -> String";

    #[test]
    fn pull_up_method_rust_reads_pub_super_against_the_trait_module() {
        let body = "            let v = p.x + 1;\n            v.to_string()\n";
        let sig = "fn name(&self, p: &inner::P) -> String";
        let src = format!(
            "pub mod m {{\n    pub mod inner {{ pub struct P {{ pub(super) x: u32 }} }}\n    use inner::P;\n    pub struct A;\n    pub struct B;\n    impl Shape for A {{\n        {sig} {{\n{body}        }}\n    }}\n    impl Shape for B {{\n        {sig} {{\n{body}        }}\n    }}\n    pub trait Shape {{ {sig}; }}\n}}\n"
        );
        assert_eq!(run(&src).len(), 1, "trait in the parent of `inner`: {src}");
    }

    #[test]
    fn pull_up_method_rust_compares_same_text_imports_by_what_they_name() {
        let body = "        let v: Vec<u16> = vec![1, 2];\n        v.tw().to_string()\n";
        let ext = |n: &str| {
            format!(
                "mod inner {{ pub trait Ext {{ fn tw(&self) -> usize; }} impl Ext for Vec<{n}> {{ fn tw(&self) -> usize {{ 16 }} }} }}\nuse inner::Ext;\n"
            )
        };
        let top = "pub mod inner { pub trait Ext { fn tw(&self) -> usize; } impl Ext for Vec<u8> { fn tw(&self) -> usize { 8 } } }\nuse inner::Ext;";
        let src = split_modules(top, &ext("u16"), body);
        let manifest = |ed: &str| format!("[package]\nname = \"app\"\nedition = \"{ed}\"\n");
        let found = |ed: &str, src: &str| {
            run_tree(&[("Cargo.toml", &manifest(ed)), ("src/lib.rs", src)]).len()
        };
        assert_eq!(found("2018", &src), 0, "each module has its own `inner`");
        assert_eq!(found("2021", &src), 0);
        // in edition 2015 a bare `use` path is relative to the crate root: one `inner`
        let root_only = split_modules(
            top,
            "use inner::Ext;\n",
            "        let v: Vec<u8> = vec![1, 2];\n        v.tw().to_string()\n",
        );
        assert_eq!(
            found("2015", &root_only),
            1,
            "2015: bare paths are crate-relative"
        );
        assert_eq!(
            found("2018", &root_only),
            0,
            "2018: `inner` is not a child of `a`"
        );
        let absolute = "pub mod ext { pub trait Ext { fn tw(&self) -> usize; } impl Ext for Vec<u8> { fn tw(&self) -> usize { 8 } } }\nuse crate::ext::Ext;";
        let abs_src = split_modules(
            absolute,
            "use crate::ext::Ext;\n",
            "        let v: Vec<u8> = vec![1, 2];\n        v.tw().to_string()\n",
        );
        assert_eq!(
            found("2018", &abs_src),
            1,
            "an absolute path names one item"
        );
        let ext_pub =
            "pub mod prelude { pub use std::io::Write; }\npub mod other { pub struct Write; }";
        let write = "        let mut v: Vec<u8> = Vec::new();\n        v.write_all(b\"x\").unwrap();\n        v.len().to_string()\n";
        let reexport = split_modules(ext_pub, "use crate::prelude::Write;\n", write);
        assert!(
            run(&reexport).is_empty(),
            "a repo type named `Write` hides an outside re-export"
        );
        let no_type = split_modules(
            "pub mod prelude { pub use std::io::Write; }",
            "use crate::prelude::Write;\n",
            write,
        );
        assert!(
            run(&no_type).is_empty(),
            "the re-export alone is unknown too"
        );
        let plain_type = split_modules(
            "pub mod shapes { pub struct Write; }\npub use shapes::Write;",
            "use crate::Write;\n",
            PLAIN,
        );
        assert_eq!(
            run(&plain_type).len(),
            1,
            "a re-exported repo type is still a type"
        );
    }

    #[test]
    fn pull_up_method_rust_does_not_equate_same_text_super_paths() {
        let imp = |ty: &str, m: &str| {
            format!(
                "    pub mod {m} {{\n        use super::Shape;\n        use super::inner::Ext;\n        pub struct {ty};\n        impl Shape for {ty} {{\n            fn name(&self) -> String {{\n                let v: Vec<u16> = vec![1];\n                v.tw().to_string()\n            }}\n        }}\n    }}\n"
            )
        };
        let ext = |n: &str| {
            format!(
                "pub mod inner {{ pub trait Ext {{ fn tw(&self) -> usize; }} impl Ext for Vec<{n}> {{ fn tw(&self) -> usize {{ 1 }} }} }}\n"
            )
        };
        let src = format!(
            "{}pub mod t {{\n    {}    use super::inner::Ext;\n    pub trait Shape {{ fn name(&self) -> String; }}\n{}{}}}\n",
            ext("u8"),
            ext("u16"),
            imp("A", "a"),
            imp("B", "b"),
        );
        let found = run(&src);
        assert!(
            found.is_empty(),
            "`super::inner` is two different modules: {found:?}"
        );
    }

    #[test]
    fn pull_up_method_rust_distrusts_a_module_with_macro_expanded_items() {
        let shadow =
            "macro_rules! shadow { () => { pub type Result<T> = std::result::Result<T, ()>; }; }\n";
        let in_impls = |body: &str| split_modules(shadow, "shadow!();\n", body);
        let result = "        let r: Result<u8> = Ok(1);\n        format!(\"{:?}\", r)\n";
        assert!(
            run(&in_impls(result)).is_empty(),
            "expands to `type Result`"
        );
        let write = "        let mut v: Vec<u8> = Vec::new();\n        v.write_all(b\"x\").unwrap();\n        v.len().to_string()\n";
        let imports = "macro_rules! imports { () => { use std::io::Write; }; }\n";
        let src = split_modules(imports, "imports!();\n", write);
        assert!(run(&src).is_empty(), "expands to a `use`");
        let in_trait_module = split_modules(
            &format!("{shadow}shadow!();"),
            "",
            "        let r: Result<u8, std::num::ParseIntError> = \"1\".parse::<u8>();\n        format!(\"{:?}\", r)\n",
        );
        assert!(
            run(&in_trait_module).is_empty(),
            "the trait's module expands it"
        );
        let harmless = |top: &str, uses: &str| split_modules(top, uses, PLAIN);
        assert_eq!(
            run(&harmless(shadow, "shadow!();\n")).len(),
            1,
            "body names nothing it could bind"
        );
        let tl = "thread_local! { static X: std::cell::Cell<u32> = std::cell::Cell::new(0); }\n";
        assert_eq!(
            run(&split_modules(
                "",
                tl,
                result.replace("Result<u8>", "Option<u8>").as_str()
            ))
            .len(),
            1,
            "thread_local! declares only statics"
        );
    }

    #[test]
    fn pull_up_method_rust_reads_names_captured_inside_format_strings() {
        let tail = "        m.to_string()\n";
        let with = |line: &str| format!("        let m = 1u32 + 1;\n{line}\n{tail}");
        let silent = [
            (
                "assert capture",
                with("        assert!(m <= 10, \"over {LIM}\");"),
            ),
            (
                "format capture",
                with("        let _s = format!(\"{LIM}{m}\");"),
            ),
            ("println capture", with("        println!(\"at {tag}\");")),
            (
                "write capture",
                with("        let _s = format!(\"{m:>W$}\");"),
            ),
            (
                "width capture",
                with("        let _s = format!(\"{m:>width$.prec$}\");"),
            ),
            (
                "self capture",
                with("        let _s = format!(\"{self:?}{m}\");"),
            ),
            (
                "nested capture",
                with("        let _v = vec![format!(\"{NAME}\")];"),
            ),
            (
                "panic capture",
                with("        if m > 9 { panic!(\"bad {tag}\"); }"),
            ),
        ];
        for (what, body) in &silent {
            let found = run(&split_modules("", "", body));
            assert!(found.is_empty(), "{what}: {found:?}");
        }
        let fires = [
            (
                "a local",
                with("        let tag = 1u32;\n        let _s = format!(\"{tag}\");"),
            ),
            (
                "positional",
                with("        let _s = format!(\"{0}{}{:?}\", m, m);"),
            ),
            (
                "escaped braces",
                with("        let _s = format!(\"{{LIM}} {{tag}} {m}\");"),
            ),
            (
                "named argument",
                with("        let _s = format!(\"{tag}\", tag = m);"),
            ),
            (
                "width argument",
                with("        let _s = format!(\"{m:>1$}\", 5);"),
            ),
            (
                "not a format macro",
                with("        let _s = vec![\"{LIM}\", \"{tag}\"];"),
            ),
            (
                "a parameter",
                "        let m = 1u32;\n        assert!(m > 0, \"{m}\");\n        m.to_string()\n"
                    .to_string(),
            ),
        ];
        for (what, body) in &fires {
            let found = run(&split_modules("", "", body));
            assert_eq!(found.len(), 1, "{what}: {found:?}");
        }
    }

    #[test]
    fn pull_up_method_rust_judges_every_identifier_in_macro_arguments() {
        let uses = "use crate::util::{is_valid, ok, h, max_v};\n";
        let with = |stmt: &str| {
            format!("        let m = 1u32 + 1;\n        {stmt}\n        m.to_string()\n")
        };
        let silent = [
            "assert!(!is_valid(m + 1000), \"too small: {m}\");",
            "debug_assert!(!ok(m));",
            "let _v = vec![!ok(m)];",
            "assert!(matches!(m, x if !ok(x)));",
            "assert_eq!(!ok(m), !ok(m));",
            "assert!(is_valid(m));",
            "let _v = vec![h as fn(u32) -> u32];",
            "let _v = vec![h; 2];",
            "let _v = vec![&h as &dyn Fn(u32) -> u32];",
            "assert!(h as usize != 0);",
            "assert!(matches!(h as usize, 0));",
            "assert_eq!(h as usize, h as usize);",
            "let _v = vec![m + max_v];",
            "let _v = vec![m as u64];",
            "assert!(m as usize != 0);",
            "let _v = vec![(1..3).map(|x| x + m).count()];",
            "let _v = vec![{ let t = m; t }];",
            "let _v = vec![std::cmp::max(m, 1)];",
        ];
        for stmt in silent {
            let found = run(&split_modules("", uses, &with(stmt)));
            assert!(found.is_empty(), "{stmt}: {found:?}");
        }
        let fires = [
            "assert!(!m.is_power_of_two());",
            "let _v = vec![m; 2];",
            "assert!(m > 0, \"x {m}\");",
        ];
        for stmt in fires {
            let found = run(&split_modules("", uses, &with(stmt)));
            assert_eq!(found.len(), 1, "{stmt}: {found:?}");
        }
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_a_local_shares_a_name_with_a_module_function() {
        let zed = "fn zed() -> u32 { 1 }\n";
        let bodies = [
            "        let zed = zed();\n        zed.to_string()\n",
            "        let r = (1..3u32).map(|zed| zed + 1).count();\n        r.to_string()\n",
            "        let mut t = 0u32;\n        for zed in 0..3u32 {\n            t += zed;\n        }\n        t.to_string()\n",
            "        let o = Some(1u32);\n        if let Some(zed) = o {\n            return zed.to_string();\n        }\n        String::new()\n",
            "        let n = 3u32;\n        match n {\n            zed => zed.to_string(),\n        }\n",
            "        let n = 3u32;\n        { let zed = n + 1; let _ = zed; }\n        zed().to_string()\n",
        ];
        for body in bodies {
            let found = run(&split_modules("", zed, body));
            assert!(found.is_empty(), "{body}: {found:?}");
        }
        let plain = "        let zed = 1u32;\n        zed.to_string()\n";
        assert_eq!(
            run(&split_modules("", "fn other() -> u32 { 1 }\n", plain)).len(),
            1,
            "a binding never used as a callee stays pullable"
        );
        let same_module = format!("{zed}{}", two_impls(SHAPE, bodies[0]));
        assert_eq!(
            run(&same_module).len(),
            1,
            "one module for the trait and the impls"
        );
    }

    #[test]
    fn pull_up_method_rust_reads_lint_levels_from_manifests_and_modules() {
        let body = "        let mut s = String::new();\n        write!(s, \"{}\", 1u32).unwrap();\n        s\n";
        let uses = "use std::fmt::Write;\n";
        let user = "pub fn r() -> String {\n    let mut s = String::new();\n    write!(s, \"x\").unwrap();\n    s\n}\n";
        let src = |head: &str| format!("{head}{uses}{user}{}", split_modules("", uses, body));
        let pkg = "[package]\nname = \"app\"\nedition = \"2021\"\n";
        let found = |manifest: &str, src: &str| {
            run_tree(&[("Cargo.toml", manifest), ("src/lib.rs", src)]).len()
        };
        let plain = src("");
        assert_eq!(found(pkg, &plain), 1, "control: no deny anywhere");
        for lints in [
            "[lints.rust]\nunused_imports = \"deny\"\n",
            "[lints.rust]\nunused = \"forbid\"\n",
            "[lints.rust]\nwarnings = { level = \"deny\", priority = -1 }\n",
            "[lints.rust.unused_imports]\nlevel = \"deny\"\n",
        ] {
            assert_eq!(found(&format!("{pkg}{lints}"), &plain), 0, "{lints}");
        }
        assert_eq!(
            found(
                &format!("{pkg}[lints.rust]\nunused_imports = \"warn\"\n"),
                &plain
            ),
            1,
            "a warn level"
        );
        let workspace = format!(
            "[workspace]\nmembers = [\".\"]\n[workspace.lints.rust]\nunused_imports = \"deny\"\n{pkg}[lints]\nworkspace = true\n"
        );
        assert_eq!(found(&workspace, &plain), 0, "workspace lints");
        assert_eq!(
            found(pkg, &src("#[deny(unused_imports)]\npub mod elsewhere {}\n")),
            0,
            "a deny attribute below the root"
        );
        let allowing = |head: &str| {
            let allow = "#[allow(unused_variables)]\n    ";
            let imp = |ty: &str| {
                format!(
                    "pub struct {ty};\nimpl Shape for {ty} {{\n    {allow}fn name(&self) -> String {{\n        let unused = 1u32;\n        let m = 2u32;\n        m.to_string()\n    }}\n}}\n"
                )
            };
            format!("{head}{SHAPE}{}{}", imp("A"), imp("B"))
        };
        let lost = format!("{pkg}[lints.rust]\nunused_variables = \"deny\"\n");
        assert_eq!(
            found(&lost, &allowing("")),
            0,
            "a lost allow under a manifest deny"
        );
        assert_eq!(found(pkg, &allowing("")), 1, "control: no deny");
    }

    #[test]
    fn pull_up_method_rust_counts_a_write_macro_nested_in_another_macro() {
        let body = "        let mut s = String::new();\n        let v = vec![write!(s, \"a\").is_ok()];\n        v.len().to_string()\n";
        let split = inline_pair(SHAPE, "use std::fmt::Write;\n", body);
        assert!(run(&split).is_empty(), "the impl modules import `Write`");
        let same = format!("use std::fmt::Write;\n{split}");
        assert!(
            run(&same).is_empty(),
            "a nested macro is free, so coarse silence"
        );
        let top =
            "        let mut s = String::new();\n        let _ = write!(s, \"a\");\n        s\n";
        let same = format!(
            "use std::fmt::Write;\n{}",
            inline_pair(SHAPE, "use std::fmt::Write;\n", top)
        );
        assert_eq!(
            run(&same).len(),
            1,
            "a top-level write! with the trait's module importing it"
        );
    }

    /// Impl modules `a` and `b` (each importing `Shape` from `tr`) beside a trait module `tr`.
    fn lint_crate(tr_head: &str, trait_attr: &str, body: &str) -> String {
        let imp = |m: &str, ty: &str| {
            format!(
                "pub mod {m} {{\nuse crate::tr::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n}}\n"
            )
        };
        format!(
            "pub mod tr {{\n{tr_head}{trait_attr}{SHAPE}}}\n{}{}",
            imp("a", "A"),
            imp("b", "B")
        )
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_the_trait_is_under_a_stricter_lint_level() {
        let unsafe_body =
            "        let m = 1u32 + 1;\n        let n = unsafe { m };\n        n.to_string()\n";
        for (head, attr) in [
            ("#![forbid(unsafe_code)]\n", ""),
            ("", "#[forbid(unsafe_code)]\n"),
            ("", "#[deny(warnings)]\n"),
            ("#![deny(unused_must_use)]\n", ""),
        ] {
            let found = run(&lint_crate(head, attr, unsafe_body));
            assert!(found.is_empty(), "{head}{attr}: {found:?}");
        }
        let found = run(&format!(
            "#![forbid(unsafe_code)]\n{}",
            lint_crate("", "", PLAIN)
        ));
        assert_eq!(found.len(), 1, "the same level at every copy");
        assert_eq!(
            run(&lint_crate("", "", unsafe_body)).len(),
            1,
            "no lint at all"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_under_a_denying_ancestor_mod_declaration() {
        let shape = "pub trait Shape { fn name(&self) -> String; }\n";
        let imp = |ty: &str| {
            format!(
                "use crate::tr::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n        let m = 1u32 + 1;\n        m.to_string()\n    }}\n}}\n"
            )
        };
        let (a, b) = (imp("A"), imp("B"));
        for decl in ["#[deny(warnings)]\npub mod tr;\n", "pub mod tr;\n"] {
            let lib = format!("{decl}pub mod a;\npub mod b;\n");
            let found = run_files(&[
                ("src/lib.rs", &lib),
                ("src/tr.rs", shape),
                ("src/a.rs", &a),
                ("src/b.rs", &b),
            ]);
            assert_eq!(
                found.len(),
                usize::from(!decl.contains("deny")),
                "{decl}: {found:?}"
            );
        }
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_methods_carrying_behavioral_attributes() {
        let attrs = [
            "#[track_caller]",
            "#[cfg_attr(all(), track_caller)]",
            "#[tracing::instrument(skip(self))]",
            "#[mycrate::hook]",
        ];
        for attr in attrs {
            let src = format!(
                "{SHAPE}pub struct A;\nimpl Shape for A {{\n    {attr}\n    fn name(&self) -> String {{\n        let m = 1u32 + 1;\n        m.to_string()\n    }}\n}}\npub struct B;\nimpl Shape for B {{\n    fn name(&self) -> String {{\n        let m = 1u32 + 1;\n        m.to_string()\n    }}\n}}\n"
            );
            assert!(run(&src).is_empty(), "{attr}");
        }
        let src = format!(
            "{SHAPE}pub struct A;\nimpl Shape for A {{\n    #[inline]\n    #[must_use]\n    fn name(&self) -> String {{\n        let m = 1u32 + 1;\n        m.to_string()\n    }}\n}}\npub struct B;\nimpl Shape for B {{\n    fn name(&self) -> String {{\n        let m = 1u32 + 1;\n        m.to_string()\n    }}\n}}\n"
        );
        let found = run(&src);
        assert_eq!(found.len(), 1, "inline and must_use carry over");
        assert!(
            found[0].message.contains("carry over"),
            "{}",
            found[0].message
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_under_no_implicit_prelude() {
        let found = run(&lint_crate("#![no_implicit_prelude]\n", "", PLAIN));
        assert!(found.is_empty(), "{found:?}");
        assert_eq!(run(&lint_crate("", "", PLAIN)).len(), 1);
    }

    #[test]
    fn pull_up_method_rust_never_skips_keyword_named_functions_in_macro_arguments() {
        for name in ["union", "default", "gen", "write", "print"] {
            let body = format!(
                "        let m = 1u32 + 1;\n        let _v = vec![{name}(m)];\n        m.to_string()\n"
            );
            let found = run(&split_modules(
                "",
                &format!("fn {name}(x: u32) -> u32 {{ x }}\n"),
                &body,
            ));
            assert!(found.is_empty(), "{name}: {found:?}");
        }
        let assign =
            "        let m = 1u32 + 1;\n        let _v = vec![cnt = m];\n        m.to_string()\n";
        let found = run(&split_modules("", "static mut cnt: u32 = 0;\n", assign));
        assert!(
            found.is_empty(),
            "a lowercase static assignment is a use: {found:?}"
        );
        let labelled =
            "        let m = 1u32 + 1;\n        let s = format!(\"{tag}\", tag = m);\n        s\n";
        assert_eq!(
            run(&split_modules("", "", labelled)).len(),
            1,
            "a format label"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_a_block_local_shadows_a_called_module_function() {
        let body = "        let m = 1u32 + 1;\n        { let zed = 1u32; let _ = zed; }\n        zed(m).to_string()\n";
        let found = run(&split_modules("", "use crate::ha::*;\n", body).replace(
            "pub mod a",
            "pub mod ha {\n    pub fn zed(x: u32) -> u32 { x }\n}\npub mod a",
        ));
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_calls_and_macros_under_no_std() {
        let call = "        let m = 1u32 + 1;\n        m.to_string()\n";
        let mac = "        let m = 1u32 + 1;\n        format!(\"{}\", m)\n";
        let uses = "use alloc::string::{String, ToString};\nuse alloc::format;\n";
        for head in [
            "#![no_std]\nextern crate alloc;\n",
            "#![cfg_attr(not(feature = \"std\"), no_std)]\nextern crate alloc;\n",
        ] {
            for body in [call, mac] {
                let found = run(&format!("{head}{}", split_modules("", uses, body)));
                assert!(found.is_empty(), "{head}{body}: {found:?}");
            }
        }
        let inner = format!(
            "{}{SHAPE}",
            modules("", uses, call).replace("pub mod b {", "pub mod b {\n#![no_std]")
        );
        assert!(run(&inner).is_empty(), "no_std on one impl module");
        let plain = "        let m = 1u32 + 1;\n        m + 1\n";
        let src = format!(
            "#![no_std]\n{}",
            split_modules("", "", plain).replace("String", "u32")
        );
        assert_eq!(
            run(&src).len(),
            1,
            "no_std with literals and operators only"
        );
        assert_eq!(
            run(&split_modules("", uses, call)).len(),
            1,
            "std crate: unchanged"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_location_probes_and_nested_fns() {
        let loc = "        let m = 1u32 + 1;\n        let l = std::panic::Location::caller().line();\n        format!(\"{m}{l}\")\n";
        let found = run(&split_modules("", "", loc));
        assert!(found.is_empty(), "{found:?}");
        let nested = "        fn loc() -> u32 { 1 }\n        let m = 1u32 + 1;\n        (loc as usize + m as usize).to_string()\n";
        assert!(run(&split_modules("", "", nested)).is_empty(), "nested fn");
        assert_eq!(run(&split_modules("", "", PLAIN)).len(), 1, "neighbour");
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_the_body_declares_any_item() {
        let items = [
            "use super::*;",
            "use std::fmt::Write;",
            "static c: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);",
            "static mut _c: u32 = 0;",
            "thread_local! { static c: std::cell::Cell<u32> = const { std::cell::Cell::new(0) }; }",
            "struct P;",
            "enum Cnt { X }",
            "union Ünit { a: u32 }",
            "type T = u32;",
            "trait Q {}",
            "mod inner { pub static c: u32 = 0; }",
            "const k: u32 = 1;",
            "fn loc() {}",
        ];
        for item in items {
            let body =
                format!("        {item}\n        let m = 1u32 + 1;\n        m.to_string()\n");
            let found = run(&split_modules("", "", &body));
            assert!(found.is_empty(), "{item}: {found:?}");
            let inner = format!(
                "        if true {{ {item} }}\n        let m = 1u32 + 1;\n        m.to_string()\n"
            );
            assert!(
                run(&split_modules("", "", &inner)).is_empty(),
                "block: {item}"
            );
        }
        assert_eq!(
            run(&split_modules("", "", PLAIN)).len(),
            1,
            "neighbour: no item"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_crate_local_macros_hiding_expansions() {
        let defs = [
            "macro_rules! cur { () => { Self::NAME } }\n",
            "macro_rules! cur { () => { std::mem::size_of::<Self>() } }\n",
            "macro_rules! cur { () => { line!() } }\n",
            "macro_rules! cur { () => { { static c: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0); c.fetch_add(1, std::sync::atomic::Ordering::SeqCst) } } }\n",
        ];
        let body = "        let s = cur!();\n        format!(\"{s}{}\", 1)\n";
        let imp = |ty: &str| {
            format!(
                "pub struct {ty};\nimpl {ty} {{ const NAME: u32 = 1; }}\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n"
            )
        };
        for def in defs {
            let src = format!("{def}{SHAPE}{}{}", imp("A"), imp("B"));
            assert!(run(&src).is_empty(), "{def}");
        }
        let unknown = format!("{SHAPE}{}{}", imp("A"), imp("B"));
        assert!(run(&unknown).is_empty(), "an unknown macro name");
        let std_only = "        let s = 1u32 + 1;\n        format!(\"{s}{}\", 1)\n";
        let imp = |ty: &str| {
            format!(
                "pub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n{std_only}    }}\n}}\n"
            )
        };
        assert_eq!(
            run(&format!("{SHAPE}{}{}", imp("A"), imp("B"))).len(),
            1,
            "std macros fire"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_private_tuple_fields_named_inside_macros() {
        // `W.0` is private to `m`; the impls sit below `m`, the trait at the root.
        let bodies = [
            "        format!(\"{}\", w.0)\n",
            "        let v = vec![w.0, 1];\n        format!(\"{:?}\", v)\n",
            "        let t = ((1u8, 2u8), 3u8);\n        format!(\"{}{}\", t.0.1, w.0)\n",
        ];
        let imp = |ty: &str, body: &str| {
            format!(
                "pub mod {} {{\nuse crate::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self, w: &crate::m::W) -> String {{\n{body}    }}\n}}\n}}\n",
                ty.to_lowercase()
            )
        };
        let build = |body: &str| {
            format!(
                "pub trait Shape {{ fn name(&self, w: &crate::m::W) -> String; }}\npub mod m {{\npub struct W(u8);\n{}{}}}\n",
                imp("A", body),
                imp("B", body)
            )
        };
        for body in bodies {
            let found = run(&build(body));
            assert!(found.is_empty(), "{body}: {found:?}");
        }
        let tuple = "        let t = 1u8 + 1;\n        format!(\"{}\", t)\n";
        assert_eq!(
            run(&build(tuple)).len(),
            1,
            "no private member named: still fires"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_path_qualified_position_macros() {
        let forms = ["", "std::", "core::", "alloc::", "::std::", "::core::"];
        for name in ["line", "column", "file", "module_path", "dbg"] {
            let args = if name == "dbg" { "m" } else { "" };
            for form in forms {
                let body = format!(
                    "        let m = 1u32 + 1;\n        let d = {form}{name}!({args});\n        format!(\"{{:?}}{{}}\", d, m)\n"
                );
                let found = run(&split_modules("", "", &body));
                assert!(found.is_empty(), "{form}{name}: {found:?}");
            }
        }
        let body = "        let m = 1u32 + 1;\n        let d = std::concat!(\"a\", \"b\");\n        format!(\"{}{}\", d, m)\n";
        assert_eq!(
            run(&split_modules("", "", body)).len(),
            1,
            "a qualified std macro with no position"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_a_where_clause_steers_inference() {
        let imp = |ty: &str, wh: &str, body: &str| {
            format!(
                "pub struct {ty}<T>(T);\nimpl<T> Tr for {ty}<T> {wh} {{\n    fn run(&self) -> String {{\n{body}    }}\n}}\n"
            )
        };
        let tr = |wh: &str| format!("pub trait Tr {wh} {{ fn run(&self) -> String; }}\n");
        let infer = "        let y = 5u8.into();\n        format!(\"{:?}\", y)\n";
        let plain = "        let y = 5u8 + 1;\n        format!(\"{:?}\", y)\n";
        let w = "where u8: Into<T>, T: std::fmt::Debug";
        let src = |t: &str, wh: &str, body: &str| {
            format!("{t}{}{}", imp("W", wh, body), imp("V", wh, body))
        };
        assert!(run(&src(&tr(""), w, infer)).is_empty(), "concrete subject");
        assert!(
            run(&src(&tr(""), w, plain)).is_empty(),
            "concrete subject, no inference call"
        );
        assert!(
            run(&src(&tr("where u8: Into<Self>"), "", plain)).is_empty(),
            "trait-level predicate"
        );
        assert!(
            run(&src(&tr(""), "where T: std::fmt::Debug", infer)).is_empty(),
            "a plain clause and an inference-driven call"
        );
        assert_eq!(
            run(&src(&tr(""), "where T: std::fmt::Debug", plain)).len(),
            1,
            "a plain clause, no inference call"
        );
        assert_eq!(run(&src(&tr(""), "", plain)).len(), 1, "no clause");
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_a_name_dependent_deny_meets_a_destination_import() {
        let body = "        let k = std::cmp::max(n, 3);\n        k.to_string()\n";
        let imp = |m: &str, ty: &str| {
            format!(
                "pub mod {m} {{\nuse crate::tr::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self, n: u32) -> String {{\n{body}    }}\n}}\n}}\n"
            )
        };
        let build = |attr: &str, trait_use: &str| {
            format!(
                "{attr}pub mod tr {{\n{trait_use}pub trait Shape {{ fn name(&self, n: u32) -> String; }}\n}}\n{}{}",
                imp("a", "A"),
                imp("b", "B")
            )
        };
        for lint in [
            "unused_qualifications",
            "unreachable_pub",
            "unused_results",
            "single_use_lifetimes",
            "elided_lifetimes_in_paths",
            "explicit_outlives_requirements",
        ] {
            let attr = format!("#![deny({lint})]\n");
            let found = run(&build(&attr, "use std::cmp::max;\n"));
            assert!(found.is_empty(), "{lint}: {found:?}");
            assert_eq!(
                run(&build(&attr, "")).len(),
                1,
                "{lint}: nothing imported there"
            );
        }
        assert_eq!(run(&build("", "use std::cmp::max;\n")).len(), 1, "no deny");
    }

    /// A local trait `tn` in `render`, implemented in modules `a` and `b` that each start with
    /// `uses` and name the trait as `impl_head`.
    fn same_named_trait_crate(tn: &str, uses: &str, impl_head: &str) -> String {
        let body = "        let s = format!(\"{}-{}\", 1, 2);\n        s\n";
        let imp = |m: &str, ty: &str| {
            format!(
                "pub mod {m} {{\n{uses}pub struct {ty};\nimpl {impl_head} for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n}}\n"
            )
        };
        format!(
            "pub mod render {{ pub trait {tn} {{ fn name(&self) -> String; }} }}\n{}{}",
            imp("a", "A"),
            imp("b", "B")
        )
    }

    #[test]
    fn pull_up_method_rust_never_groups_a_foreign_trait_with_a_same_named_local_one() {
        let foreign = [
            "use std::fmt::Display;\n",
            "use core::fmt::Display;\n",
            "use ::std::fmt::Display;\n",
            "use std::fmt::{self, Display};\n",
            "use std::fmt::*;\n",
            "use serde::de::*;\n",
            "use serde::de::Display;\n",
            "use std::fmt::Display as Display;\n",
        ];
        for uses in foreign {
            let found = run(&same_named_trait_crate("Display", uses, "Display"));
            assert!(found.is_empty(), "{uses}: {found:?}");
        }
        let no_local = same_named_trait_crate("Display", "use std::fmt::Display;\n", "Display")
            .replace(
                "pub mod render { pub trait Display { fn name(&self) -> String; } }\n",
                "",
            );
        assert!(
            run(&no_local).is_empty(),
            "a trait the repo does not define"
        );
        let renamed = same_named_trait_crate("Tr", "use std::fmt::Display as Tr;\n", "Tr");
        assert!(
            run(&renamed).is_empty(),
            "a rename to the local trait's name"
        );
        for head in ["std::fmt::Display", "::std::fmt::Display", "fmt::Display"] {
            let found = run(&same_named_trait_crate("Display", "use std::fmt;\n", head));
            assert!(found.is_empty(), "{head}: {found:?}");
        }
        for tn in ["Default", "Iterator", "Error", "From"] {
            let found = run(&same_named_trait_crate(tn, "", tn));
            assert!(
                found.is_empty(),
                "std name `{tn}` with no local import: {found:?}"
            );
        }
        let reexport = format!(
            "pub mod ext {{ pub use serde::Serialize; }}\n{}",
            same_named_trait_crate("Serialize", "use crate::ext::Serialize;\n", "Serialize")
        );
        assert!(
            run(&reexport).is_empty(),
            "a local pub use of an external trait"
        );
        for uses in [
            "use crate::render::Display;\n",
            "use super::render::Display;\n",
        ] {
            let found = run(&same_named_trait_crate("Display", uses, "Display"));
            assert_eq!(found.len(), 1, "{uses}: a local import still fires");
        }
        let local = same_named_trait_crate("Default", "use crate::render::Default;\n", "Default");
        assert_eq!(
            run(&local).len(),
            1,
            "a well-known name imported from the crate"
        );
        let unusual = same_named_trait_crate("Visitor", "", "Visitor");
        assert_eq!(run(&unusual).len(), 1, "an ordinary local trait name");
    }

    /// `lib` plus modules `a` and `b` (files) holding one impl each of trait `tn`, each file
    /// starting with `uses`.
    fn trait_resolution_files(lib: &str, tn: &str, uses: &str) -> Vec<ArchFinding> {
        let imp = |ty: &str| {
            format!(
                "{uses}pub struct {ty};\nimpl {tn} for {ty} {{\n    fn name(&self) -> String {{\n        let m = 1 + 2;\n        m.to_string()\n    }}\n}}\n"
            )
        };
        let (a, b) = (imp("A"), imp("B"));
        run_files(&[("src/lib.rs", lib), ("src/a.rs", &a), ("src/b.rs", &b)])
    }

    #[test]
    fn pull_up_method_rust_follows_import_chains_to_the_module_that_defines_the_trait() {
        let def = |tn: &str| format!("pub trait {tn} {{ fn name(&self) -> String; }}\n");
        let local = |tn: &str| format!("pub mod local {{ {} }}\n", def(tn));
        let tails = "pub mod a;\npub mod b;\n";
        // A foreign trait that reaches the impls through a local path.
        let silent = [
            (
                format!("use std::hash::Hasher;\n{}{tails}", local("Hasher")),
                "Hasher",
                "use super::Hasher;\n",
            ),
            (
                format!("pub use std::hash::Hasher;\n{}{tails}", local("Hasher")),
                "Hasher",
                "use crate::Hasher;\n",
            ),
            (
                format!("use std::hash::Hasher;\n{}{tails}", local("Hasher")),
                "Hasher",
                "use super::*;\n",
            ),
            (
                format!(
                    "pub mod prelude {{ pub use std::hash::Hasher; }}\n{}{tails}",
                    local("Hasher")
                ),
                "Hasher",
                "use crate::prelude::Hasher;\n",
            ),
            (
                format!("use std::io::Seek;\n{}{tails}", local("Seek")),
                "Seek",
                "use super::Seek;\n",
            ),
            (
                format!("pub use serde::Visitor;\n{}{tails}", local("Visitor")),
                "Visitor",
                "use crate::Visitor;\n",
            ),
            (
                format!(
                    "pub mod re {{ pub use super::local::Hasher; }}\n{}{tails}",
                    local("Hasher")
                ),
                "Hasher",
                "use crate::re::Hasher;\n",
            ),
            (
                format!(
                    "pub mod re {{ pub use super::local::Hasher; }}\n{}{tails}",
                    local("Hasher")
                ),
                "Hasher",
                "use crate::re::*;\n",
            ),
        ];
        for (lib, tn, uses) in silent {
            let found = trait_resolution_files(&lib, tn, uses);
            assert!(found.is_empty(), "{uses}: {found:?}");
        }
        // Prelude traits need no `use`, so a bare impl is the std one.
        for tn in [
            "ExactSizeIterator",
            "Extend",
            "ToOwned",
            "DoubleEndedIterator",
            "FromIterator",
            "Unpin",
        ] {
            let lib = format!("{}{tails}", local(tn));
            let found = trait_resolution_files(&lib, tn, "");
            assert!(found.is_empty(), "{tn}: {found:?}");
        }
        // The trait is the local one: a resolved import, or the same module.
        let fires = [
            (
                format!("{}{tails}", local("Hasher")),
                "Hasher",
                "use crate::local::Hasher;\n",
            ),
            (
                format!("{}{tails}", local("Hasher")),
                "Hasher",
                "use crate::local::*;\n",
            ),
            (
                format!("{}{tails}", local("Hasher")),
                "Hasher",
                "use super::local::Hasher;\n",
            ),
            (
                format!("{}{tails}", def("Hasher")),
                "Hasher",
                "use super::Hasher;\n",
            ),
            (
                format!("{}{tails}", def("Hasher")),
                "Hasher",
                "use super::*;\n",
            ),
            (format!("{}{tails}", local("Visitor")), "Visitor", ""),
        ];
        for (lib, tn, uses) in fires {
            let found = trait_resolution_files(&lib, tn, uses);
            assert_eq!(found.len(), 1, "{tn} {uses}: {found:?}");
        }
        let same = format!(
            "{}pub struct A;\npub struct B;\nimpl Hasher for A {{\n    fn name(&self) -> String {{\n        let m = 1 + 2;\n        m.to_string()\n    }}\n}}\nimpl Hasher for B {{\n    fn name(&self) -> String {{\n        let m = 1 + 2;\n        m.to_string()\n    }}\n}}\n",
            def("Hasher")
        );
        assert_eq!(
            run(&same).len(),
            1,
            "a well-known name defined in the impls' own module"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_the_trait_is_declared_in_generated_code() {
        let tr = "pub trait Tr { fn name(&self) -> String; }\n";
        let imp = |ty: &str| {
            format!(
                "use crate::Tr;\npub struct {ty};\nimpl Tr for {ty} {{\n    fn name(&self) -> String {{\n        let m = 1 + 2;\n        m.to_string()\n    }}\n}}\n"
            )
        };
        let (a, b) = (imp("A"), imp("B"));
        let cases: [(&str, String); 9] = [
            (
                "src/gen.rs",
                format!("// This file is @generated by prost-build.\n{tr}"),
            ),
            (
                "src/gen.rs",
                format!("/* automatically generated by rust-bindgen */\n{tr}"),
            ),
            (
                "src/gen.rs",
                format!("// Code generated by tonic-build. DO NOT EDIT.\n{tr}"),
            ),
            (
                "src/gen.rs",
                format!("// This file was generated by build.rs\n{tr}"),
            ),
            ("src/gen.rs", format!("//! This module is generated.\n{tr}")),
            (
                "src/gen.rs",
                format!("// Auto generated, do not edit.\n{tr}"),
            ),
            ("src/generated/mod.rs", tr.to_string()),
            ("src/out/gen.rs", tr.to_string()),
            ("third_party/dep/src/lib.rs", tr.to_string()),
        ];
        for (path, text) in cases {
            let lib = "pub mod gen;\npub use gen::Tr;\npub mod a;\npub mod b;\n";
            let lib = if path.contains("generated") {
                "pub mod generated;\npub use generated::Tr;\npub mod a;\npub mod b;\n"
            } else if path.contains("out") {
                "pub mod out;\npub use out::gen::Tr;\npub mod a;\npub mod b;\n"
            } else {
                lib
            };
            let mut files = vec![
                ("src/lib.rs", lib.to_string()),
                ("src/a.rs", a.clone()),
                ("src/b.rs", b.clone()),
            ];
            if path == "src/out/gen.rs" {
                files.push(("src/out/mod.rs", "pub mod gen;\n".to_string()));
            }
            if path == "third_party/dep/src/lib.rs" {
                files = vec![
                    (
                        "third_party/dep/src/lib.rs",
                        format!("{tr}pub mod a;\npub mod b;\n"),
                    ),
                    (
                        "third_party/dep/src/a.rs",
                        a.replace("crate::Tr", "super::Tr"),
                    ),
                    (
                        "third_party/dep/src/b.rs",
                        b.replace("crate::Tr", "super::Tr"),
                    ),
                ];
            } else {
                files.push((path, text));
            }
            let refs: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
            let found = run_files(&refs);
            assert!(found.is_empty(), "{path}: {found:?}");
        }
        let plain = run_files(&[
            (
                "src/lib.rs",
                "pub mod gen;\npub use gen::Tr;\npub mod a;\npub mod b;\n",
            ),
            ("src/gen.rs", &format!("// An ordinary header.\n{tr}")),
            ("src/a.rs", &a),
            ("src/b.rs", &b),
        ]);
        assert_eq!(
            plain.len(),
            1,
            "an ordinary trait file still fires: {plain:?}"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_dbg_and_function_pointer_casts() {
        let dbg = "        let m = 1u32 + 1;\n        dbg!(m);\n        m.to_string()\n";
        assert!(
            run(&split_modules("", "", dbg)).is_empty(),
            "dbg! prints its line"
        );
        let cast = "        fn f() -> u32 { 1 }\n        let p = f as fn() -> u32 as usize;\n        p.to_string()\n";
        assert!(
            run(&split_modules("", "", cast)).is_empty(),
            "a code address is per copy"
        );
        let plain =
            "        let m = 1u32 + 1;\n        let p = m as usize;\n        p.to_string()\n";
        assert_eq!(
            run(&split_modules("", "", plain)).len(),
            1,
            "an integer cast"
        );
    }

    #[test]
    fn pull_up_method_rust_treats_super_inside_macro_arguments_as_a_path() {
        let cases = [
            "        let v = vec![super::h(1u32)];\n        v.len().to_string()\n",
            "        let s = format!(\"{}\", super::probe());\n        s.len().to_string()\n",
            "        let m = 1u32 + 1;\n        assert_eq!(m, super::h(2));\n        m.to_string()\n",
            "        let m = 1u32 + 1;\n        assert!(matches!(m, super::K));\n        m.to_string()\n",
        ];
        for body in cases {
            let found = run(&split_modules("", "", body));
            assert!(found.is_empty(), "{body}: {found:?}");
        }
        let plain = "        let v = vec![1u32, 2u32];\n        v.len().to_string()\n";
        assert_eq!(run(&split_modules("", "", plain)).len(), 1);
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_impls_that_share_a_cfg_gate() {
        let imp = |ty: &str, gate: &str| {
            format!(
                "{gate}pub struct {ty};\n{gate}impl Shape for {ty} {{\n    fn name(&self) -> String {{\n{PLAIN}    }}\n}}\n"
            )
        };
        let gate = "#[cfg(feature = \"f\")]\n";
        let gated = format!("{SHAPE}{}{}", imp("A", gate), imp("B", gate));
        assert!(run(&gated).is_empty(), "every impl under one gate");
        let unix = "#[cfg(unix)]\n";
        let unix_src = format!("{SHAPE}{}{}", imp("A", unix), imp("B", unix));
        assert!(run(&unix_src).is_empty(), "a platform gate too");
        let free = format!("{SHAPE}{}{}", imp("A", ""), imp("B", ""));
        assert_eq!(run(&free).len(), 1, "control: no gate");
        let on_method = |ty: &str| {
            format!(
                "pub struct {ty};\nimpl Shape for {ty} {{\n    #[cfg(feature = \"f\")]\n    fn name(&self) -> String {{\n{PLAIN}    }}\n}}\n"
            )
        };
        let method_src = format!("{SHAPE}{}{}", on_method("A"), on_method("B"));
        assert!(run(&method_src).is_empty(), "a gate on the method");
        let in_mod = format!(
            "{SHAPE}#[cfg(feature = \"f\")]\npub mod g {{\n    use super::Shape;\n{}{}}}\n",
            imp("A", ""),
            imp("B", "")
        );
        assert_eq!(
            run(&in_mod).len(),
            1,
            "a feature-gated module of std-only impls still fires (wasmtime `write_gc_ref`)"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_the_body_names_a_cfg_gated_item() {
        let helper_body = "        let m = helper(1u32);\n        m.to_string()\n";
        let helper = |gate: &str| format!("{gate}fn helper(n: u32) -> u32 {{ n + 1 }}\n");
        let gate = "#[cfg(feature = \"f\")]\n";
        let gated = two_impls(&format!("{}{SHAPE}", helper(gate)), helper_body);
        assert!(run(&gated).is_empty(), "gated helper in the trait's file");
        let free = two_impls(&format!("{}{SHAPE}", helper("")), helper_body);
        assert_eq!(run(&free).len(), 1, "control: an ungated helper");
        let map_body = "        let mut m = BTreeMap::new();\n        m.insert(1u32, 2u32);\n        m.len().to_string()\n";
        let use_ = |gate: &str| format!("{gate}use std::collections::BTreeMap;\n");
        let gated_use = two_impls(&format!("{}{SHAPE}", use_(gate)), map_body);
        assert!(run(&gated_use).is_empty(), "gated import");
        let plain_use = two_impls(&format!("{}{SHAPE}", use_("")), map_body);
        assert_eq!(run(&plain_use).len(), 1, "control: an ungated import");
        let unrelated = two_impls(&format!("{}{SHAPE}", helper(gate)), PLAIN);
        assert_eq!(
            run(&unrelated).len(),
            1,
            "a gated item the body never names"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_the_impl_signature_differs_from_the_traits() {
        let case = |trait_sig: &str, impl_sig: &str, body: &str| {
            let imp = |ty: &str| {
                format!(
                    "pub struct {ty};\nimpl Shape for {ty} {{\n    {impl_sig} {{\n{body}    }}\n}}\n"
                )
            };
            format!(
                "pub trait Shape {{ {trait_sig}; }}\n{}{}",
                imp("A"),
                imp("B")
            )
        };
        let uses_n = "        let m = n + 1;\n        m.to_string()\n";
        let uses_u = "        let m = x.to_string();\n        m.to_string() + \"!\"\n";
        let same = "fn name(&self, n: u32) -> String";
        assert_eq!(
            run(&case(same, same, uses_n)).len(),
            1,
            "control: same names"
        );
        for (what, tsig, isig, body) in [
            (
                "renamed",
                "fn name(&self, count: u32) -> String",
                same,
                uses_n,
            ),
            (
                "underscore",
                "fn name(&self, _n: u32) -> String",
                same,
                uses_n,
            ),
            (
                "mut",
                "fn name(&self, n: u32) -> String",
                "fn name(&self, mut n: u32) -> String",
                uses_n,
            ),
            (
                "pattern",
                "fn name(&self, p: (u32, u32)) -> String",
                "fn name(&self, (n, _): (u32, u32)) -> String",
                uses_n,
            ),
            (
                "generic name",
                "fn name<T: ToString>(&self, x: T) -> String",
                "fn name<U: ToString>(&self, x: U) -> String",
                uses_u,
            ),
            (
                "where vs inline",
                "fn name<T>(&self, x: T) -> String where T: ToString",
                "fn name<T: ToString>(&self, x: T) -> String",
                uses_u,
            ),
            (
                "lifetime name",
                "fn name<'a>(&self, x: &'a str) -> String",
                "fn name<'b>(&self, x: &'b str) -> String",
                "        let m = x.len();\n        m.to_string()\n",
            ),
        ] {
            let found = run(&case(tsig, isig, body));
            assert!(found.is_empty(), "{what}: {found:?}");
        }
        let sized = "fn name(&self, n: u32) -> String where Self: Sized";
        assert_eq!(
            run(&case(sized, same, uses_n)).len(),
            1,
            "an extra `where` is harmless"
        );
    }

    #[test]
    fn pull_up_method_rust_keeps_lint_allows_that_a_deny_would_need() {
        let body = "        let unused = 1u32;\n        let m = 2u32;\n        m.to_string()\n";
        let imp = |ty: &str, allow: &str| {
            format!(
                "pub struct {ty};\nimpl Shape for {ty} {{\n    {allow}fn name(&self) -> String {{\n{body}    }}\n}}\n"
            )
        };
        let src = |head: &str, allow: &str| {
            format!("{head}{SHAPE}{}{}", imp("A", allow), imp("B", allow))
        };
        let allow = "#[allow(unused_variables)]\n    ";
        assert!(run(&src("#![deny(warnings)]\n", allow)).is_empty());
        assert!(run(&src("#![deny(unused_variables)]\n", allow)).is_empty());
        assert_eq!(run(&src("", allow)).len(), 1, "no deny anywhere");
        assert_eq!(
            run(&src("#![deny(warnings)]\n", "")).len(),
            1,
            "no allow to lose"
        );
        assert_eq!(
            run(&src("#![warn(warnings)]\n", allow)).len(),
            1,
            "only a warn"
        );
        let on_impl = |ty: &str| {
            format!(
                "pub struct {ty};\n#[allow(unused_variables)]\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n{body}    }}\n}}\n"
            )
        };
        let impl_src = format!(
            "#![deny(warnings)]\n{SHAPE}{}{}",
            on_impl("A"),
            on_impl("B")
        );
        assert!(run(&impl_src).is_empty(), "an allow on the impl");
        let in_mod = format!(
            "#![deny(warnings)]\n{SHAPE}#[allow(unused_variables)]\nmod m {{\n    use super::Shape;\n{}{}}}\n",
            imp("A", ""),
            imp("B", "")
        );
        assert!(run(&in_mod).is_empty(), "an allow on the module");
        let inner = format!(
            "#![deny(warnings)]\n{SHAPE}mod m {{\n    #![allow(unused_variables)]\n    use super::Shape;\n{}{}}}\n",
            imp("A", ""),
            imp("B", "")
        );
        assert!(run(&inner).is_empty(), "an inner allow in the module");
    }

    #[test]
    fn pull_up_method_rust_is_silent_for_bodies_that_read_their_own_location() {
        for call in [
            "line!()",
            "column!()",
            "file!()",
            "module_path!()",
            "std::any::type_name_of_val(&m)",
        ] {
            let body =
                format!("        let m = 1u32 + 1;\n        format!(\"{{}}{{}}\", m, {call})\n");
            let found = run(&split_modules("", "", &body));
            assert!(found.is_empty(), "{call}: {found:?}");
        }
        let body = "        let m = 1u32 + 1;\n        format!(\"{}{}\", m, m + 1)\n";
        assert_eq!(
            run(&split_modules("", "", body)).len(),
            1,
            "plain arguments"
        );
    }

    #[test]
    fn pull_up_method_rust_is_silent_when_the_move_leaves_a_denied_unused_import() {
        let body = "        let mut s = String::new();\n        write!(s, \"{}\", 1u32).unwrap();\n        s\n";
        let uses = "use std::fmt::Write;\n";
        let user = "pub fn r() -> String {\n    let mut s = String::new();\n    write!(s, \"x\").unwrap();\n    s\n}\n";
        let src = |head: &str| format!("{head}{uses}{user}{}", split_modules("", uses, body));
        assert!(run(&src("#![deny(unused_imports)]\n")).is_empty());
        assert!(run(&src("#![deny(warnings)]\n")).is_empty());
        assert!(run(&src("#![forbid(unused)]\n")).is_empty());
        assert_eq!(
            run(&src("#![warn(unused_imports)]\n")).len(),
            1,
            "a warning only"
        );
        assert_eq!(
            run(&src("#![deny(missing_docs)]\n")).len(),
            1,
            "other lints"
        );
        assert_eq!(run(&src("")).len(), 1);
        let plain = format!("#![deny(unused_imports)]\n{}", split_modules("", "", PLAIN));
        assert_eq!(run(&plain).len(), 1, "no import that only the body needed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::SymbolKind;
    use crate::hierarchy_checks::fixtures::{OnDisk, edge, model, scratch_dir, sym};

    const GO_A: &str = "package pkg\n\nfunc (a *A) Do() {\n\ta.n++\n\ta.log()\n}\n";
    const GO_B: &str = "package pkg\n\nfunc (b *B) Do() {\n\tb.n++\n\tb.log()\n}\n";

    fn build(src_a: &str, src_b: &str, with_end: bool, base_has_method: bool) -> OnDisk {
        let dir = scratch_dir();
        let (fa, fb) = (dir.join("a.go"), dir.join("b.go"));
        std::fs::write(&fa, src_a).unwrap();
        std::fs::write(&fb, src_b).unwrap();
        let mut syms = vec![
            sym("pkg", "Base", SymbolKind::Type, None),
            sym("pkg", "A", SymbolKind::Type, None),
            sym("pkg", "B", SymbolKind::Type, None),
            sym("pkg", "Do", SymbolKind::Method, Some("A")),
            sym("pkg", "Do", SymbolKind::Method, Some("B")),
        ];
        for (i, f) in [(3, &fa), (4, &fb)] {
            syms[i].file = f.clone();
            syms[i].line = 3;
            syms[i].end_line = with_end.then_some(6);
        }
        for s in syms.iter_mut().take(3) {
            s.file = dir.join("types.go");
        }
        let mut log = sym("pkg", "log", SymbolKind::Method, Some("Base"));
        log.file = dir.join("types.go");
        syms.push(log);
        if base_has_method {
            let mut b = sym("pkg", "Do", SymbolKind::Method, Some("Base"));
            b.file = dir.join("types.go");
            syms.push(b);
        }
        let mut m = model(
            syms,
            vec![
                edge("pkg::A", "pkg::Base", true),
                edge("pkg::B", "pkg::Base", true),
            ],
        );
        m.repo_root = dir.to_path_buf();
        m.struct_field_names
            .insert("pkg::Base".into(), ["n".to_string()].into());
        OnDisk {
            model: m,
            _dir: dir,
        }
    }

    fn run(m: &ArchModel) -> Vec<ArchFinding> {
        PullUpMethodChecker.check(m, &ArchitectureConfig::default())
    }

    #[test]
    fn fires_on_identical_sibling_bodies() {
        let f = run(&build(GO_A, GO_B, true, false));
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].message.contains("[pull-up-method]"));
    }

    #[test]
    fn go_body_using_an_outer_only_member_is_not_pullable() {
        let a = "package pkg\n\nfunc (a *A) Do() {\n\ta.Opts.mark()\n\ta.log()\n}\n";
        let b = "package pkg\n\nfunc (b *B) Do() {\n\tb.Opts.mark()\n\tb.log()\n}\n";
        assert!(run(&build(a, b, true, false)).is_empty());
    }

    #[test]
    fn silent_when_only_a_minority_of_subtypes_share_it() {
        let mut m = build(GO_A, GO_B, true, false);
        for n in ["C", "D"] {
            m.packages
                .get_mut("pkg")
                .unwrap()
                .symbols
                .push(sym("pkg", n, SymbolKind::Type, None));
            m.type_edges
                .push(edge(&format!("pkg::{n}"), "pkg::Base", true));
        }
        assert!(run(&m).is_empty(), "2 of 4 subtypes is not a majority");
    }

    #[test]
    fn silent_when_a_member_is_nested_in_another_function() {
        let mut m = build(GO_A, GO_B, true, false);
        let pkg = m.packages.get_mut("pkg").unwrap();
        let file = pkg
            .symbols
            .iter()
            .find(|s| s.id == "pkg::B.Do")
            .unwrap()
            .file
            .clone();
        let mut outer = sym("pkg", "Outer", SymbolKind::Method, Some("B"));
        outer.file = file;
        outer.line = 1;
        outer.end_line = Some(20);
        pkg.symbols.push(outer);
        assert!(
            run(&m).is_empty(),
            "B.Do looks like an anonymous-class member"
        );
    }

    #[test]
    fn skips_without_end_line() {
        assert!(run(&build(GO_A, GO_B, false, false)).is_empty());
    }

    #[test]
    fn silent_when_bodies_differ_or_supertype_declares_it() {
        let other = "package pkg\n\nfunc (b *B) Do() {\n\tb.n--\n\tb.log()\n}\n";
        assert!(run(&build(GO_A, other, true, false)).is_empty());
        assert!(run(&build(GO_A, GO_B, true, true)).is_empty());
    }

    #[test]
    fn silent_for_unresolved_edges_and_ignorable_files() {
        let mut m = build(GO_A, GO_B, true, false);
        for e in &mut m.type_edges {
            e.resolved = false;
        }
        assert!(run(&m).is_empty());

        let mut m = build(GO_A, GO_B, true, false);
        let root = m.repo_root.clone();
        // Move only the *types* under testdata/: the method files stay real and readable,
        // so the ignorable-file filter is the only thing that can explain the silence.
        for s in &mut m.packages.get_mut("pkg").unwrap().symbols {
            if s.kind == SymbolKind::Type {
                s.file = root.join("testdata").join("types.go");
            }
        }
        assert!(run(&m).is_empty());
        let mut control = build(GO_A, GO_B, true, false);
        assert_eq!(
            run(&control).len(),
            1,
            "same data fires without the testdata move"
        );
        control.type_edges.clear();
    }

    #[test]
    fn constructors_are_not_pull_up_method_candidates() {
        use crate::pull_up_common::{MemberKind, find_pull_up_candidates};
        let ts = "class A {\n  constructor() {\n    this.a = 1;\n    this.b = 2;\n  }\n}\n";
        let mut m = build(ts, ts, true, false);
        let dir = m.repo_root.clone();
        for s in &mut m.packages.get_mut("pkg").unwrap().symbols {
            if s.name == "Do" {
                s.name = "constructor".into();
                s.line = 2;
                s.end_line = Some(5);
                let f = dir.join(format!("{}.ts", s.parent.as_deref().unwrap()));
                std::fs::write(&f, ts).unwrap();
                s.file = f;
            }
            if s.kind == SymbolKind::Type {
                s.file = dir.join("types.ts");
            }
        }
        assert!(run(&m).is_empty());
        assert_eq!(
            find_pull_up_candidates(&m, MemberKind::Constructor).len(),
            1,
            "positive control: the same data is a constructor-body candidate"
        );
    }

    /// Two TypeScript siblings of `pkg::Base` (`pkg::A` and `<second_pkg>::<second>`) with a
    /// `Do` method whose body is `body_line` plus a fixed second line. Non-Go on purpose: the
    /// Go package guard must not be what explains a silent result.
    fn ts_siblings(second_pkg: &str, second: &str, body_line: &str) -> OnDisk {
        use crate::hierarchy_checks::fixtures::model_pkgs;
        let dir = scratch_dir();
        let src = format!("class X {{\n  Do() {{\n    {body_line}\n    this.log();\n  }}\n}}\n");
        let ty = |pkg: &str, name: &str| {
            let mut t = sym(pkg, name, SymbolKind::Type, None);
            t.file = dir.join("types.ts");
            t
        };
        let method = |pkg: &str, owner: &str, file: &str| {
            let mut m = sym(pkg, "Do", SymbolKind::Method, Some(owner));
            std::fs::write(dir.join(file), &src).unwrap();
            m.file = dir.join(file);
            m.line = 2;
            m.end_line = Some(5);
            m
        };
        let mut base_run = sym("pkg", "log", SymbolKind::Method, Some("Base"));
        base_run.file = dir.join("types.ts");
        let mut pkg_syms = vec![
            ty("pkg", "Base"),
            ty("pkg", "A"),
            method("pkg", "A", "a.ts"),
            base_run,
        ];
        let mut m = if second_pkg == "pkg" {
            pkg_syms.extend([ty("pkg", second), method("pkg", second, "b.ts")]);
            model_pkgs(vec![("pkg", pkg_syms)], vec![])
        } else {
            let other = vec![ty(second_pkg, second), method(second_pkg, second, "b.ts")];
            model_pkgs(vec![("pkg", pkg_syms), (second_pkg, other)], vec![])
        };
        m.type_edges = vec![
            edge("pkg::A", "pkg::Base", true),
            edge(&format!("{second_pkg}::{second}"), "pkg::Base", true),
        ];
        m.repo_root = dir.to_path_buf();
        OnDisk {
            model: m,
            _dir: dir,
        }
    }

    #[test]
    fn same_named_siblings_in_different_packages_are_copies_not_siblings() {
        let body = "this.n++;";
        assert_eq!(
            run(&ts_siblings("pkg2", "C", body)).len(),
            1,
            "positive control: differently named siblings fire"
        );
        assert!(run(&ts_siblings("pkg2", "A", body)).is_empty());
    }

    #[test]
    fn a_subtype_named_like_its_supertype_is_not_a_sibling() {
        let body = "this.n++;";
        assert_eq!(run(&ts_siblings("pkg2", "C", body)).len(), 1, "control");
        assert!(run(&ts_siblings("pkg2", "Base", body)).is_empty());
    }

    #[test]
    fn bodies_naming_an_upper_snake_constant_are_skipped() {
        assert_eq!(
            run(&ts_siblings("pkg", "B", "this.n++;")).len(),
            1,
            "control"
        );
        assert!(run(&ts_siblings("pkg", "B", "use(DEFAULT_URL);")).is_empty());
    }
}
