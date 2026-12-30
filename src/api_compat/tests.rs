use std::collections::HashSet;
use std::path::Path;

use super::*;
use crate::checker::{GrammarCache, Language};

fn changes(lang: Language, before: &str, after: &str) -> Vec<ApiChange> {
    let cache = |s: &str| GrammarCache::new().parse(lang, s).unwrap();
    let (bt, ht) = (cache(before), cache(after));
    let version = |root, source| Version { root, source };
    compare(
        lang,
        version(bt.root_node(), before),
        version(ht.root_node(), after),
        HashSet::new,
    )
}

fn fixture(lang: &str, case: &str, ext: &str) -> (String, String) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("testdata/api-compat")
        .join(lang)
        .join(case);
    let read = |n: &str| std::fs::read_to_string(dir.join(format!("{n}.{ext}"))).unwrap();
    (read("before"), read("after"))
}

fn run_fixture(lang: Language, dir: &str, case: &str, ext: &str) -> Vec<ApiChange> {
    let (b, a) = fixture(dir, case, ext);
    changes(lang, &b, &a)
}

/// (language, fixture dir, extension, optional-param case, removed case, renamed case).
const MATRIX: [(Language, &str, &str, &str, &str, &str); 7] = [
    (
        Language::Go,
        "go",
        "go",
        "add_optional_param",
        "removed",
        "renamed",
    ),
    (
        Language::Rust,
        "rust",
        "rs",
        "add_param",
        "removed",
        "renamed",
    ),
    (
        Language::Python,
        "python",
        "py",
        "add_default_param",
        "removed",
        "renamed",
    ),
    (
        Language::JavaScript,
        "javascript",
        "js",
        "add_optional_param",
        "removed",
        "renamed",
    ),
    (
        Language::TypeScript,
        "typescript",
        "ts",
        "add_optional_param",
        "removed",
        "removed",
    ),
    (
        Language::Java,
        "java",
        "java",
        "add_param",
        "removed",
        "renamed",
    ),
    (
        Language::Kotlin,
        "kotlin",
        "kt",
        "add_param",
        "removed",
        "renamed",
    ),
];

#[test]
fn every_language_decides_on_api_compat_coverage() {
    for lang in Language::ALL {
        let covered = supports(*lang).is_ok();
        let has_checker = crate::checker::registry()
            .iter()
            .any(|c| c.name().starts_with("api-compat-") && c.language() == Some(*lang));
        assert_eq!(
            covered, has_checker,
            "{lang:?}: supports() and the registry disagree"
        );
        if let Err(why) = supports(*lang) {
            assert!(!why.is_empty());
        }
    }
}

#[test]
fn opt_in_languages_are_supported_and_excluded_from_default_registration() {
    for lang in opt_in_languages() {
        assert!(supports(*lang).is_ok(), "{lang:?}: opt-in needs a checker");
        assert!(!default_registered(*lang), "{lang:?}");
    }
    for lang in Language::ALL {
        let opt_in = opt_in_languages().contains(lang);
        assert_eq!(
            default_registered(*lang),
            supports(*lang).is_ok() && !opt_in,
            "{lang:?}"
        );
        assert!(!default_registered_with(*lang, &[*lang]), "{lang:?}");
        assert_eq!(
            default_registered_with(*lang, &[]),
            supports(*lang).is_ok(),
            "{lang:?}"
        );
    }
}

#[test]
fn added_parameter_is_reported_with_before_and_after_in_every_language() {
    for (lang, dir, ext, case, _, _) in MATRIX {
        let found = run_fixture(lang, dir, case, ext);
        assert_eq!(found.len(), 1, "{lang:?}: {found:?}");
        let c = &found[0];
        assert!(c.before.is_some() && c.after.is_some(), "{lang:?}: {c:?}");
        assert_ne!(c.before, c.after, "{lang:?}");
        let msg = format_finding("api-compat-x", c);
        assert!(
            msg.contains("before:")
                && msg.contains("after:")
                && msg.contains("compatibility intent"),
            "{msg}"
        );
    }
}

#[test]
fn optional_additions_are_additive_and_required_ones_breaking() {
    let add = |lang, dir, case, ext| run_fixture(lang, dir, case, ext)[0].kind;
    assert_eq!(
        add(Language::Go, "go", "add_optional_param", "go"),
        ChangeKind::Additive
    );
    assert_eq!(
        add(Language::Python, "python", "add_default_param", "py"),
        ChangeKind::Additive
    );
    assert_eq!(
        add(
            Language::JavaScript,
            "javascript",
            "add_optional_param",
            "js"
        ),
        ChangeKind::Additive
    );
    assert_eq!(
        add(
            Language::TypeScript,
            "typescript",
            "add_optional_param",
            "ts"
        ),
        ChangeKind::Additive
    );
    assert_eq!(
        add(Language::Rust, "rust", "add_param", "rs"),
        ChangeKind::Breaking
    );
    assert_eq!(
        add(
            Language::TypeScript,
            "typescript",
            "class_method_changed",
            "ts"
        ),
        ChangeKind::Breaking
    );
}

#[test]
fn removed_symbol_is_breaking_in_every_language() {
    for (lang, dir, ext, _, removed, _) in MATRIX {
        let found = run_fixture(lang, dir, removed, ext);
        assert_eq!(found.len(), 1, "{lang:?}: {found:?}");
        assert_eq!(found[0].kind, ChangeKind::Breaking, "{lang:?}");
        assert!(found[0].after.is_none());
    }
}

#[test]
fn renamed_symbol_is_breaking_and_names_the_new_symbol() {
    for (lang, dir, ext, _, _, renamed) in [
        MATRIX[0], MATRIX[1], MATRIX[2], MATRIX[3], MATRIX[5], MATRIX[6],
    ]
    .map(|(l, d, e, a, b, c)| (l, d, e, a, b, c))
    {
        let found = run_fixture(lang, dir, renamed, ext);
        assert_eq!(found.len(), 1, "{lang:?}: {found:?}");
        assert_eq!(found[0].kind, ChangeKind::Breaking);
    }
    let go = run_fixture(Language::Go, "go", "renamed", "go");
    assert!(
        go[0].summary.contains("renamed to `Get`"),
        "{}",
        go[0].summary
    );
}

#[test]
fn private_only_changes_produce_no_findings() {
    for (lang, dir, ext) in [
        (Language::Go, "go", "go"),
        (Language::Rust, "rust", "rs"),
        (Language::Python, "python", "py"),
        (Language::JavaScript, "javascript", "js"),
        (Language::TypeScript, "typescript", "ts"),
        (Language::Java, "java", "java"),
        (Language::Kotlin, "kotlin", "kt"),
    ] {
        assert!(
            run_fixture(lang, dir, "private_only", ext).is_empty(),
            "{lang:?}"
        );
    }
}

#[test]
fn typescript_narrowing_a_member_to_private_is_breaking() {
    let found = run_fixture(
        Language::TypeScript,
        "typescript",
        "narrowed_to_private",
        "ts",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, ChangeKind::Breaking);
    assert!(found[0].summary.contains("Svc.run"));
}

#[test]
fn new_public_symbols_are_not_reported() {
    assert!(changes(Language::Go, "package a\n", "package a\nfunc New() {}\n").is_empty());
}

#[test]
fn go_method_on_exported_type_and_struct_field_changes_are_tracked() {
    let before = "package a\ntype S struct { Name string }\nfunc (s *S) Run(x int) {}\n";
    let after =
        "package a\ntype S struct { Name int; Extra int }\nfunc (s *S) Run(x int, y int) {}\n";
    let found = changes(Language::Go, before, after);
    let summaries: Vec<_> = found.iter().map(|c| c.summary.as_str()).collect();
    assert!(
        summaries
            .iter()
            .any(|s| s.contains("`S.Run` gained a required parameter")),
        "{summaries:?}"
    );
    assert!(
        summaries.iter().any(|s| s.contains("`S.Name`")),
        "{summaries:?}"
    );
    assert!(
        !summaries.iter().any(|s| s.contains("Extra")),
        "added fields are not reported: {summaries:?}"
    );
}

#[test]
fn go_interface_method_addition_is_breaking() {
    let found = changes(
        Language::Go,
        "package a\ntype I interface { A() }\n",
        "package a\ntype I interface { A(); B() }\n",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, ChangeKind::Breaking);
}

#[test]
fn rust_visibility_reduction_and_inherent_methods() {
    let before = "pub struct S { pub a: u8 }\nimpl S { pub fn go(&self) {} }\npub fn f() {}\n";
    let after =
        "pub struct S { a: u8 }\nimpl S { pub(crate) fn go(&self) {} }\npub(crate) fn f() {}\n";
    let found = changes(Language::Rust, before, after);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(found.iter().all(|c| c.kind == ChangeKind::Breaking));
}

#[test]
fn rust_pub_mod_nesting_is_followed_but_private_mod_is_not() {
    let src = |extra: &str| {
        format!(
            "pub mod api {{ pub fn f({extra}) {{}} }}\nmod hidden {{ pub fn g({extra}) {{}} }}\n"
        )
    };
    let found = changes(Language::Rust, &src(""), &src("a: u8"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].summary.contains("api::f"));
}

#[test]
fn python_dunder_all_overrides_the_underscore_convention() {
    let before = "__all__ = ['_exposed']\ndef _exposed(a): pass\ndef visible(a): pass\n";
    let after = "__all__ = ['_exposed']\ndef _exposed(a, b): pass\ndef visible(a, b): pass\n";
    let found = changes(Language::Python, before, after);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].summary.contains("_exposed"));
}

#[test]
fn python_class_methods_and_init_are_tracked_but_private_ones_are_not() {
    let before = "class C:\n    def __init__(self, a): pass\n    def run(self): pass\n    def _p(self): pass\n";
    let after = "class C:\n    def __init__(self, a, b): pass\n    def run(self, x=1): pass\n    def _p(self, z): pass\n";
    let found = changes(Language::Python, before, after);
    assert_eq!(found.len(), 2, "{found:?}");
    let kinds: Vec<_> = found.iter().map(|c| (c.summary.clone(), c.kind)).collect();
    assert!(
        kinds
            .iter()
            .any(|(s, k)| s.contains("C.__init__") && *k == ChangeKind::Breaking)
    );
    assert!(
        kinds
            .iter()
            .any(|(s, k)| s.contains("C.run") && *k == ChangeKind::Additive)
    );
}

#[test]
fn javascript_default_export_and_export_lists() {
    let before = "function a(x) {}\nexport { a as renamed };\nexport default function (p) {}\n";
    let after =
        "function a(x, y) {}\nexport { a as renamed };\nexport default function (p, q) {}\n";
    let found = changes(Language::JavaScript, before, after);
    let names: Vec<_> = found.iter().map(|c| c.summary.clone()).collect();
    assert_eq!(found.len(), 2, "{names:?}");
    assert!(names.iter().any(|s| s.contains("`renamed`")));
    assert!(names.iter().any(|s| s.contains("`default`")));
}

#[test]
fn javascript_removing_the_default_export_is_breaking() {
    let found = changes(
        Language::JavaScript,
        "export default function f() {}\n",
        "function f() {}\n",
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, ChangeKind::Breaking);
}

#[test]
fn typescript_return_type_and_arrow_exports() {
    let before = "export const f = (a: string): number => 1;\n";
    let after = "export const f = (a: string): string => 'x';\n";
    let found = changes(Language::TypeScript, before, after);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].summary.contains("return type changed"),
        "{}",
        found[0].summary
    );
}

#[test]
fn typescript_ambient_declarations_are_ignored() {
    let before = "declare module 'x' { export function f(a: string): void; }\n";
    let after = "declare module 'x' { export function f(a: string, b: number): void; }\n";
    assert!(changes(Language::TypeScript, before, after).is_empty());
}

#[test]
fn findings_are_single_line_and_mention_remediation() {
    let found = changes(
        Language::Go,
        "package a\nfunc F() {}\n",
        "package a\nfunc F(a ...int) {}\n",
    );
    let msg = format_finding("api-compat-go", &found[0]);
    assert!(!msg.contains('\n'));
    assert!(msg.contains("additive (review needed)") && msg.contains("private helper"));
}

#[test]
fn comment_only_edits_and_mut_bindings_are_not_changes() {
    let go_before = "package a\ntype C struct {\n  Core struct {\n    // old\n    A bool\n  }\n}\n";
    let go_after =
        "package a\ntype C struct {\n  Core struct {\n    // new wording\n    A bool\n  }\n}\n";
    assert!(changes(Language::Go, go_before, go_after).is_empty());
    let rs = |p: &str| format!("pub struct S;\nimpl S {{ pub fn f({p}) {{}} }}\n");
    assert!(changes(Language::Rust, &rs("mut self"), &rs("self")).is_empty());
}

#[test]
fn typescript_destructured_params_compare_by_type_and_const_reexports_are_stable() {
    let before = "export function f({ a }: Opts) {}\nexport const { x, y } = slice.actions;\nexport const k = 1;\n";
    let after = "export function f({ a, b }: Opts) {}\nexport const { x, y } = slice.actions;\nexport { k } from './k';\n";
    assert!(changes(Language::TypeScript, before, after).is_empty());
    let removed = changes(
        Language::TypeScript,
        before,
        "export function f({ a }: Opts) {}\nexport const { x } = slice.actions;\nexport const k = 1;\n",
    );
    assert_eq!(removed.len(), 1);
    assert!(removed[0].summary.contains("`y`"));
}

#[test]
fn typescript_optional_interface_members_are_not_reported_but_required_ones_are() {
    let before = "export interface O { a: string }\n";
    assert!(
        changes(
            Language::TypeScript,
            before,
            "export interface O { a: string; b?: number }\n"
        )
        .is_empty()
    );
    let found = changes(
        Language::TypeScript,
        before,
        "export interface O { a: string; b: number }\n",
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, ChangeKind::Additive);
}

#[test]
fn python_adding_annotations_is_not_a_change_but_adding_a_parameter_is() {
    let before = "def f(a, b=1, *args):\n    pass\n";
    assert!(
        changes(
            Language::Python,
            before,
            "def f(a: int, b: int = 2, *args: str) -> None:\n    pass\n"
        )
        .is_empty()
    );
    assert_eq!(
        changes(
            Language::Python,
            before,
            "def f(a, b=1, *args, c=0):\n    pass\n"
        )
        .len(),
        1
    );
}

#[test]
fn rename_hint_needs_a_nonempty_parameter_list() {
    let found = changes(
        Language::Python,
        "def a():\n    pass\n",
        "def b():\n    pass\n",
    );
    assert_eq!(found.len(), 1);
    assert!(
        found[0].summary.contains("removed or is no longer public"),
        "{}",
        found[0].summary
    );
}

#[test]
fn property_setters_do_not_change_the_getter_contract() {
    let before = "class C:\n    @property\n    def x(self): return 1\n";
    let after = "class C:\n    @property\n    def x(self): return 1\n    @x.setter\n    def x(self, v): pass\n";
    assert!(changes(Language::Python, before, after).is_empty());
    let ts_b = "export class C { get x(): number { return 1 } }\n";
    let ts_a = "export class C { get x(): number { return 1 } set x(v: number) {} }\n";
    assert!(changes(Language::TypeScript, ts_b, ts_a).is_empty());
}

#[test]
fn making_a_parameter_optional_is_additive_not_breaking() {
    let found = changes(
        Language::Python,
        "def g(a, b=1):\n    pass\n",
        "def g(a=1, b=1):\n    pass\n",
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, ChangeKind::Additive);
    let ts = changes(
        Language::TypeScript,
        "export function g(a: string) {}\n",
        "export function g(a?: string) {}\n",
    );
    assert_eq!(ts[0].kind, ChangeKind::Additive);
}

#[test]
fn removing_a_type_reports_once_not_once_per_method() {
    let go = changes(
        Language::Go,
        "package a\ntype S struct{}\nfunc (s S) A() {}\nfunc (s S) B() {}\n",
        "package a\n",
    );
    assert_eq!(go.len(), 1, "{go:?}");
    let rs = changes(
        Language::Rust,
        "pub struct S;\nimpl S { pub fn a(&self) {} pub fn b(&self) {} }\n",
        "",
    );
    assert_eq!(rs.len(), 1, "{rs:?}");
}

#[test]
fn rust_methods_of_private_types_are_not_public_api() {
    let src = |p: &str| format!("struct Hidden;\nimpl Hidden {{ pub fn h({p}) {{}} }}\n");
    assert!(changes(Language::Rust, &src(""), &src("a: u8")).is_empty());
}

#[test]
fn go_and_rust_parameter_renames_are_not_changes() {
    assert!(
        changes(
            Language::Go,
            "package a\nfunc G(id string) {}\n",
            "package a\nfunc G(name string) {}\n"
        )
        .is_empty()
    );
    assert!(
        changes(
            Language::Go,
            "package a\nfunc G(a, b int) {}\n",
            "package a\nfunc G(a int, b int) {}\n"
        )
        .is_empty()
    );
    assert!(
        changes(
            Language::Rust,
            "pub fn g(a: u8) {}\n",
            "pub fn g(b: u8) {}\n"
        )
        .is_empty()
    );
    assert_eq!(
        changes(
            Language::Go,
            "package a\nfunc G(id string) {}\n",
            "package a\nfunc G(id int) {}\n"
        )
        .len(),
        1
    );
}

#[test]
fn shared_keys_do_not_pair_unrelated_declarations() {
    let rust =
        "#[cfg(unix)]\npub fn open(p: &str) {}\n#[cfg(windows)]\npub fn open(p: &OsStr) {}\n";
    assert!(changes(Language::Rust, rust, &format!("// c\n{rust}")).is_empty());
    let py = "from typing import overload\n@overload\ndef ov(x: int) -> int: ...\n@overload\ndef ov(x: str) -> str: ...\ndef ov(x): return x\n";
    assert!(changes(Language::Python, py, &format!("# c\n{py}")).is_empty());
    let dropped = changes(
        Language::Rust,
        rust,
        "#[cfg(unix)]\npub fn open(p: &str) {}\n",
    );
    assert_eq!(dropped.len(), 1, "{dropped:?}");
}

#[test]
fn breaking_and_additive_findings_carry_their_label_and_remediation() {
    let c = changes(
        Language::Go,
        "package a\nfunc F(a int) {}\n",
        "package a\nfunc F(a int, b int) {}\n",
    );
    let text = format_finding("api-compat-x", &c[0]);
    assert!(
        text.contains("breaking") && text.contains(REMEDIATION_BREAKING),
        "{text}"
    );
    assert!(!text.contains(REMEDIATION_ADDITIVE), "{text}");
    let c = changes(
        Language::Python,
        "def f(a): pass\n",
        "def f(a, b=1): pass\n",
    );
    let text = format_finding("api-compat-x", &c[0]);
    assert!(
        text.contains("additive") && text.contains(REMEDIATION_ADDITIVE),
        "{text}"
    );
}

#[test]
fn inserting_an_optional_parameter_before_an_existing_one_is_breaking() {
    let c = changes(
        Language::Python,
        "def f(a): pass\n",
        "def f(b=1, a): pass\n",
    );
    assert!(
        c.iter().all(|x| x.kind == ChangeKind::Breaking) && !c.is_empty(),
        "{c:?}"
    );
}

#[test]
fn go_main_package_is_not_an_api_and_multi_declarator_exports_stay_distinct() {
    assert!(
        changes(
            Language::Go,
            "package main\nfunc Helper(a int) {}\n",
            "package main\n"
        )
        .is_empty()
    );
    let src = "const loc1 = 1, loc2 = 2;\nexport { loc1, loc2 };\n";
    assert!(changes(Language::JavaScript, src, &format!("// c\n{src}")).is_empty());
}

fn git_in(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=master",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {:?}", out);
}

fn scratch(name: &str) -> crate::test_dir::TestDir {
    crate::test_dir::TestDir::new(&format!("kibitzer-apicompat-{name}-"))
}

#[test]
fn base_follows_a_new_commit_within_a_second_not_thirty() {
    let dir = scratch("base-moves");
    git_in(&dir, &["init", "-q"]);
    let file = dir.join("a.py");
    std::fs::write(&file, "def f(): pass\n").unwrap();
    git_in(&dir, &["add", "a.py"]);
    git_in(&dir, &["commit", "-qm", "v1"]);
    assert_eq!(base_source(&file).as_deref(), Some("def f(): pass\n"));

    std::fs::write(&file, "def f(a): pass\n").unwrap();
    git_in(&dir, &["commit", "-qam", "v2"]);
    // Past the 1 s ref-state window, the next lookup must see the new HEAD as the base.
    std::thread::sleep(std::time::Duration::from_millis(1200));
    let seen = base_source(&file);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(seen.as_deref(), Some("def f(a): pass\n"));
}

#[test]
fn a_new_go_sibling_file_changes_the_baseline_fingerprint() {
    let dir = scratch("go-sibling-fp");
    let a = dir.join("a.go");
    std::fs::write(&a, "package a\nfunc Moved() {}\n").unwrap();
    let before = baseline_fingerprint(&a);
    std::fs::write(dir.join("b.go"), "package a\nfunc Moved() {}\n").unwrap();
    let after = baseline_fingerprint(&a);
    let _ = std::fs::remove_dir_all(&dir);
    assert_ne!(before, after);
}

#[test]
fn go_trailing_comma_in_multi_value_return_is_not_a_change() {
    let before = "package p\nfunc F(h int) ( size int64, err error)\n";
    let after = "package p\nfunc F(h int) (\n\tsize int64,\n\terr error,\n)\n";
    assert!(changes(Language::Go, before, after).is_empty());
}

/// Exactly one additive finding, returned for text assertions.
fn promoted(lang: Language, before: &str, after: &str) -> ApiChange {
    let found = changes(lang, before, after);
    assert_eq!(
        found.len(),
        1,
        "{lang:?} {before:?} -> {after:?}: {found:?}"
    );
    assert_eq!(found[0].kind, ChangeKind::Additive, "{found:?}");
    found.into_iter().next().unwrap()
}

#[test]
fn promotion_reports_before_and_after_in_every_language() {
    let ts = (
        "export class A { private execute() {} }\n",
        "export class A { execute() {} }\n",
        "private execute()",
        "execute()",
    );
    for (lang, before, after, old, new) in [
        (
            Language::Go,
            "package a\nfunc doWork() {}\n",
            "package a\nfunc DoWork() {}\n",
            "func doWork()",
            "func DoWork()",
        ),
        (
            Language::Rust,
            "fn process() {}\n",
            "pub fn process() {}\n",
            "fn process()",
            "pub fn process()",
        ),
        (
            Language::Python,
            "def _helper(x): pass\n",
            "def helper(x): pass\n",
            "def _helper(x)",
            "def helper(x)",
        ),
        (
            Language::JavaScript,
            "function fetch(url) {}\n",
            "export function fetch(url) {}\n",
            "function fetch(url)",
            "export function fetch(url)",
        ),
        (Language::TypeScript, ts.0, ts.1, ts.2, ts.3),
        (Language::Tsx, ts.0, ts.1, ts.2, ts.3),
    ] {
        let c = promoted(lang, before, after);
        assert_eq!(c.before.as_deref(), Some(old), "{lang:?}");
        assert_eq!(c.after.as_deref(), Some(new), "{lang:?}");
    }
}

#[test]
fn promotion_fixtures_yield_one_additive_finding() {
    for (lang, dir, ext, ..) in MATRIX {
        let found = run_fixture(lang, dir, "promoted", ext);
        assert_eq!(found.len(), 1, "{lang:?}: {found:?}");
        assert_eq!(found[0].kind, ChangeKind::Additive, "{lang:?}");
    }
}

#[test]
fn promotion_is_reported_once_for_each_way_of_becoming_public() {
    use Language::{Go, JavaScript as Js, Python as Py, Rust as Rs, TypeScript as Ts};
    let cases: &[(Language, &str, &str)] = &[
        (
            Go,
            "package a\nfunc server() {}\n",
            "package a\nfunc Server() {}\n",
        ),
        (Go, "package a\nvar url = 1\n", "package a\nvar URL = 1\n"),
        (
            Go,
            "package a\ntype I interface{ close() }\n",
            "package a\ntype I interface{ Close() }\n",
        ),
        (
            Go,
            "package a\ntype server struct{}\nfunc (s *server) Run() {}\n",
            "package a\ntype Server struct{}\nfunc (s *Server) Run() {}\n",
        ),
        (Rs, "pub(crate) fn f() {}\n", "pub fn f() {}\n"),
        (
            Rs,
            "struct S;\nimpl S { fn m(&self) {} }\n",
            "pub struct S;\nimpl S { pub fn m(&self) {} }\n",
        ),
        (
            Rs,
            "mod m { pub fn f() {} }\n",
            "pub mod m { pub fn f() {} }\n",
        ),
        (Py, "def _load(): pass\n", "def load(): pass\n"),
        (
            Py,
            "__all__ = []\ndef load(): pass\n",
            "__all__ = ['load']\ndef load(): pass\n",
        ),
        (
            Js,
            "function parse(){}\n",
            "function parse(){}\nexport default parse;\n",
        ),
        (
            Js,
            "export class A { #x() {} }\n",
            "export class A { x() {} }\n",
        ),
        (
            Js,
            "export class A { _x() {} }\n",
            "export class A { x() {} }\n",
        ),
        (Js, "const x = 1;\n", "const x = 1;\nexport { x as z };\n"),
        (
            Ts,
            "export class A { private x: number; }\n",
            "export class A { x: number; }\n",
        ),
        (
            Ts,
            "export default class Foo { private x() {} }\n",
            "export default class Foo { x() {} }\n",
        ),
        (
            Ts,
            "class A { private x() {} }\nexport { A as B };\n",
            "class A { x() {} }\nexport { A as B };\n",
        ),
        (
            Ts,
            "interface I { a: string }\n",
            "export interface I { a: string }\n",
        ),
    ];
    for (lang, before, after) in cases {
        promoted(*lang, before, after);
    }
}

#[test]
fn new_or_already_public_symbols_are_not_promotions() {
    use Language::{Go, JavaScript as Js, Python as Py, Rust as Rs};
    let cases: &[(Language, &str, &str)] = &[
        (Go, "package a\n", "package a\nfunc New() {}\n"),
        (
            Go,
            "package a\nfunc foo() {}\n",
            "package a\nfunc foo() {}\nfunc Foo() { foo() }\n",
        ),
        (Rs, "pub(super) fn f() {}\n", "pub(crate) fn f() {}\n"),
        (
            Rs,
            "pub struct S { name: u8 }\nimpl S {}\n",
            "pub struct S { name: u8 }\nimpl S { pub fn name(&self) {} }\n",
        ),
        (Py, "def __getattr__(n): pass\n", "def getattr__(n): pass\n"),
        (
            Py,
            "__all__ = []\n__all__ += other.__all__\ndef f(): pass\n",
            "def f(): pass\n",
        ),
        (
            Js,
            "function f() {}\nmodule.exports = f;\n",
            "export function f() {}\n",
        ),
        (
            Js,
            "function parse(){}\nexport default parse;\n",
            "export function parse(){}\nexport default parse;\n",
        ),
        (
            Js,
            "export function parse(){}\n",
            "export function parse(){}\nexport default parse;\n",
        ),
        (
            Js,
            "export const x = 1;\n",
            "export const x = 1;\nexport { x as z };\n",
        ),
    ];
    for (lang, before, after) in cases {
        let found = changes(*lang, before, after);
        assert!(found.is_empty(), "{before:?} -> {after:?}: {found:?}");
    }
}

#[test]
fn promotion_summary_and_line_name_the_old_and_new_declaration() {
    let c = promoted(
        Language::Go,
        "package a\nfunc doWork() {}\n",
        "package a\n\nfunc DoWork() {}\n",
    );
    assert_eq!(
        c.summary,
        "function `doWork` was private and is now public as `DoWork`"
    );
    assert_eq!(c.line, 3);
}

#[test]
fn the_source_that_differs_only_in_the_first_letter_wins() {
    let c = promoted(
        Language::Go,
        "package a\nfunc parseUrl() {}\nfunc parseURL() {}\n",
        "package a\nfunc ParseURL() {}\n",
    );
    assert_eq!(c.before.as_deref(), Some("func parseURL()"));
}

#[test]
fn members_of_a_default_exported_local_were_already_public() {
    let before = "class Foo { static make() {} x = 1; }\nexport default Foo;\n";
    let after = "export default class Foo { static make() {} x = 1; }\n";
    let found = changes(Language::TypeScript, before, after);
    assert!(
        found.iter().all(|c| c.kind == ChangeKind::Breaking),
        "{found:?}"
    );
}

#[test]
fn only_real_commonjs_exports_disable_promotion() {
    let after = "export function g() {}\n";
    for text in [
        "// see the exports.\n",
        "const m = inst.exports.mem;\n",
        "const s = 'module.exports';\n",
    ] {
        promoted(
            Language::JavaScript,
            &format!("{text}function g() {{}}\n"),
            &format!("{text}{after}"),
        );
    }
    for (lang, marker) in [
        (Language::JavaScript, "exports.f = 1;\n"),
        (Language::JavaScript, "module.exports = {};\n"),
        (Language::TypeScript, "export = x;\n"),
    ] {
        let found = changes(lang, &format!("function g() {{}}\n{marker}"), after);
        assert!(
            found.iter().all(|c| c.kind == ChangeKind::Breaking),
            "{found:?}"
        );
    }
}

#[test]
fn an_extended_all_list_and_a_static_underscore_method() {
    let partial = "__all__ = []\n__all__.extend(x)\ndef f(): pass\n";
    assert!(changes(Language::Python, partial, "def f(): pass\n").is_empty());
    promoted(
        Language::JavaScript,
        "export class A { static _make() {} }\n",
        "export class A { static make() {} }\n",
    );
}

#[test]
fn moving_between_export_forms_never_reports_a_promotion() {
    let default = "function parse(){}\nexport default parse;\n";
    let named = "export function parse(){}\n";
    for (before, after) in [(default, named), (named, default)] {
        let found = changes(Language::JavaScript, before, after);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, ChangeKind::Breaking);
    }
}

#[test]
fn a_changed_default_export_reports_only_the_breaking_change() {
    let found = changes(
        Language::JavaScript,
        "function other(){}\nfunction parse(){}\nexport default other;\n",
        "function other(){}\nfunction parse(){}\nexport default parse;\n",
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, ChangeKind::Breaking);
}

#[test]
fn removal_and_promotion_in_one_file_are_independent() {
    let found = changes(
        Language::Go,
        "package a\nfunc Old() {}\nfunc doWork(x int) {}\n",
        "package a\nfunc DoWork(x int) {}\n",
    );
    let mut kinds: Vec<_> = found.iter().map(|c| (c.removed, c.kind)).collect();
    kinds.sort_by_key(|k| k.0);
    assert_eq!(
        kinds,
        [(false, ChangeKind::Additive), (true, ChangeKind::Breaking)],
        "{found:?}"
    );
}

#[test]
fn a_private_go_name_in_a_sibling_file_is_not_renamed_here() {
    let parse = |s: &str| GrammarCache::new().parse(Language::Go, s).unwrap();
    let (before, after) = ("package a\nfunc foo() {}\n", "package a\nfunc Foo() {}\n");
    let (bt, ht) = (parse(before), parse(after));
    let found = compare(
        Language::Go,
        Version {
            root: bt.root_node(),
            source: before,
        },
        Version {
            root: ht.root_node(),
            source: after,
        },
        || HashSet::from(["foo".to_string()]),
    );
    assert!(found.is_empty(), "{found:?}");
}
