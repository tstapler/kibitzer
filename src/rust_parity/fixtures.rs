//! Day-one `RUST_FIXTURES` (ADR-002): one positive Rust fixture per `Supported` row, so the
//! guard proves each row fires rather than trusting its classification.
//!
//! Duplicate-code fixtures repeat real function bodies, never `use` blocks, so the guard does
//! not "prove" support through the import-block false positive tracked in issue #102.

use crate::architecture_checks::ArchFinding;
use crate::checker::Finding;
use crate::config::{ArchitectureConfig, Component};
use crate::test_support::{TempRepo, check_rust_source};

pub(super) type Fixture = fn() -> usize;

/// `(row name, fixture)`; the fixture returns the finding count (0 fails the guard).
pub(super) static RUST_FIXTURES: &[(&str, Fixture)] = &[
    ("duplicate-code", duplicate_code),
    ("duplicate-code-cross-file", duplicate_code_cross_file),
    ("duplicate-code-fuzzy", duplicate_code_fuzzy),
    ("rust-file-size", rust_file_size),
    ("syntax-rules-rust", syntax_rules_rust),
    ("comment-quality-rust", comment_quality_rust),
    ("inline-ignore", inline_ignore),
    ("import-cycles", import_cycles),
    ("instability", instability),
    ("layering", layering),
    ("coupling", coupling),
    ("component-deps", component_deps),
    ("dip-concrete-coupling", dip_concrete_coupling),
    ("content-rules", content_rules),
    ("naming-rules", naming_rules),
    ("list_supertypes", type_edges),
    ("list_subtypes", type_edges),
    ("hotspots", hotspots),
    ("affected", affected),
    ("split-refactor-ops", split_refactor_ops),
    ("primitive-obsession-rust", primitive_obsession_rust),
    ("file-complexity-rust", file_complexity_rust),
    ("sentinel-return-rust", sentinel_return_rust),
    ("rust-ignored-error", rust_ignored_error),
    ("rust-error-context", rust_error_context),
    ("split-loop-rust", split_loop_rust),
    ("test-no-assertion-rust", test_no_assertion_rust),
    ("api-compat-rust", api_compat_rust),
    ("lost-error-cause-rust", lost_error_cause_rust),
    ("package-size-rust", package_size_rust),
    ("bulk-fetch-linear-scan-rust", bulk_fetch_rust),
    ("table-driven-test-candidate-rust", table_driven_rust),
    ("parameter-object-rust", parameter_object_rust),
    ("pull-up-method-rust", pull_up_method_rust),
    ("extract-superclass-rust", extract_superclass_rust),
    ("god-class", god_class),
    ("isp-fat-interface-rust", isp_fat_interface_rust),
    ("feature-envy-rust", feature_envy_rust),
    ("remove-middle-man-rust", remove_middle_man_rust),
    ("remove-setting-method-rust", remove_setting_method_rust),
    ("go-encapsulate-variable", encapsulate_variable_rust),
    (
        "single-call-site-delegation-rust",
        single_call_site_delegation_rust,
    ),
];

const SUM_BODY: &str = "    let mut total = 0u64;\n    for item in items.iter() {\n        if item.enabled {\n            total += item.weight as u64;\n        }\n    }\n    total\n";

fn sum_fn(name: &str) -> String {
    format!("pub fn {name}(items: &[Item]) -> u64 {{\n{SUM_BODY}}}\n\n")
}

fn three_sums_one_file() -> String {
    format!(
        "pub struct Item {{ pub enabled: bool, pub weight: u32 }}\n\n{}{}{}",
        sum_fn("sum_a"),
        sum_fn("sum_b"),
        sum_fn("sum_c")
    )
}

fn per_file_findings(name: &str, src: &str) -> Vec<Finding> {
    let checker = crate::checker::lookup(name).expect("checker registered");
    check_rust_source(checker.as_ref(), src).expect("checker runs")
}

fn per_file(name: &str, src: &str) -> usize {
    per_file_findings(name, src).len()
}

fn on_disk(name: &str, files: &[(&str, &str)], rel: &str) -> Vec<Finding> {
    TempRepo::new("rust-parity-file", files)
        .run_file_checker(name, rel)
        .expect("checker runs")
}

fn duplicate_code_findings() -> Vec<Finding> {
    let src = three_sums_one_file();
    on_disk("duplicate-code", &[("src/lib.rs", &src)], "src/lib.rs")
}

fn duplicate_code() -> usize {
    duplicate_code_findings().len()
}

fn duplicate_code_fuzzy_findings() -> Vec<Finding> {
    let a = |n: &str, lit: &str| {
        format!(
            "pub fn {n}(conn: &Conn) -> Vec<Row> {{\n    let mut rows = Vec::new();\n    for id in conn.ids(\"{lit}\") {{\n        let row = conn.fetch(id, \"{lit}\");\n        rows.push(row);\n    }}\n    rows\n}}\n\n"
        )
    };
    let src = format!(
        "{}{}{}",
        a("active", "active"),
        a("pending", "pending"),
        a("closed", "closed")
    );
    on_disk(
        "duplicate-code-fuzzy",
        &[("src/lib.rs", &src)],
        "src/lib.rs",
    )
}

fn duplicate_code_fuzzy() -> usize {
    duplicate_code_fuzzy_findings().len()
}

/// Cross-file needs the persistent index isolated from the user's real cache.
fn duplicate_code_cross_file() -> usize {
    let _isolation = crate::backtest::IndexIsolation::new().expect("index isolation");
    let src = format!(
        "{}{}",
        "pub struct Item { pub enabled: bool, pub weight: u32 }\n\n",
        sum_fn("sum_all")
    );
    let repo = TempRepo::new(
        "rust-parity-xfile",
        &[("src/a.rs", &src), ("src/b.rs", &src), ("src/c.rs", &src)],
    );
    for rel in ["src/a.rs", "src/b.rs"] {
        repo.run_file_checker("duplicate-code-cross-file", rel)
            .expect("checker runs");
    }
    repo.run_file_checker("duplicate-code-cross-file", "src/c.rs")
        .expect("checker runs")
        .len()
}

fn rust_file_size() -> usize {
    per_file("rust-file-size", &"fn f() {}\n".repeat(600))
}

pub(super) const MAGIC_LITERAL_SRC: &str =
    "fn f() {\n    g(86400);\n    g(86400);\n    g(86400);\n}\n";

fn syntax_rules_rust() -> usize {
    per_file("syntax-rules-rust", MAGIC_LITERAL_SRC)
}

const COMMENT_QUALITY_SRC: &str = "/// This seamlessly leverages a robust approach.\nfn f() {}\n";

fn comment_quality_rust() -> usize {
    per_file("comment-quality-rust", COMMENT_QUALITY_SRC)
}

fn inline_ignore_findings() -> Vec<Finding> {
    on_disk(
        "inline-ignore",
        &[("src/lib.rs", "// kibitzer:ignore\nfn f() {}\n")],
        "src/lib.rs",
    )
}

fn inline_ignore() -> usize {
    inline_ignore_findings().len()
}

/// Message text of the per-file day-one checks on their fixtures, one block per check. The
/// day-one checks are exempt from the Rust vocabulary contract (Story 1.9), so a test pins
/// this text byte for byte against `day_one_messages.golden`.
pub(super) fn day_one_messages() -> String {
    let blocks: [(&str, Vec<Finding>); 6] = [
        ("duplicate-code", duplicate_code_findings()),
        ("duplicate-code-fuzzy", duplicate_code_fuzzy_findings()),
        (
            "rust-file-size",
            per_file_findings("rust-file-size", &"fn f() {}\n".repeat(600)),
        ),
        (
            "syntax-rules-rust",
            per_file_findings("syntax-rules-rust", MAGIC_LITERAL_SRC),
        ),
        (
            "comment-quality-rust",
            per_file_findings("comment-quality-rust", COMMENT_QUALITY_SRC),
        ),
        ("inline-ignore", inline_ignore_findings()),
    ];
    let mut out = String::new();
    for (name, findings) in blocks {
        out.push_str(&format!("== {name}\n"));
        for f in findings {
            out.push_str(&format!("{}: {}\n", f.line, f.message));
        }
    }
    out
}

const CARGO: (&str, &str) = ("Cargo.toml", "[package]\nname = \"app\"\n");

fn run(repo: &TempRepo, name: &str, config: &ArchitectureConfig) -> Vec<ArchFinding> {
    repo.run_registry_entry(name, config).expect("check runs")
}

fn import_cycles() -> usize {
    let repo = TempRepo::new(
        "rust-parity-cycle",
        &[
            CARGO,
            ("src/lib.rs", "mod a;\nmod b;\n"),
            ("src/a.rs", "use crate::b;\n\npub fn f() { b::g(); }\n"),
            ("src/b.rs", "use crate::a;\n\npub fn g() { a::f(); }\n"),
        ],
    );
    run(&repo, "import-cycles", &ArchitectureConfig::default()).len()
}

fn coupling() -> usize {
    let hub: String = (1..=11)
        .map(|i| format!("use crate::m{i};\n"))
        .collect::<String>()
        + "\npub fn run() {}\n";
    let leaves: Vec<(String, &str)> = (1..=11)
        .map(|i| (format!("src/m{i}.rs"), "pub fn f() {}\n"))
        .collect();
    let mut files: Vec<(&str, &str)> = vec![CARGO, ("src/hub.rs", &hub), ("src/lib.rs", "")];
    files.extend(leaves.iter().map(|(p, c)| (p.as_str(), *c)));
    let repo = TempRepo::new("rust-parity-coupling", &files);
    run(&repo, "coupling", &ArchitectureConfig::default()).len()
}

/// `ui` and `db` modules where the lower layer reaches back into the higher one.
fn two_module_repo() -> TempRepo {
    TempRepo::new(
        "rust-parity-layers",
        &[
            CARGO,
            ("src/lib.rs", "mod ui;\nmod db;\n"),
            (
                "src/ui.rs",
                "use crate::db;\n\npub fn render() { db::load(); }\n",
            ),
            (
                "src/db.rs",
                "use crate::ui;\n\npub fn load() { ui::render(); }\n",
            ),
        ],
    )
}

fn layering() -> usize {
    let config = ArchitectureConfig {
        layers: vec!["ui".to_string(), "db".to_string()],
        ..Default::default()
    };
    run(&two_module_repo(), "layering", &config).len()
}

fn component_deps() -> usize {
    let config = ArchitectureConfig {
        components: vec![
            Component {
                name: "ui".to_string(),
                paths: vec!["app::ui".to_string()],
            },
            Component {
                name: "db".to_string(),
                paths: vec!["app::db".to_string()],
            },
        ],
        dependency_rules: vec![crate::config::DependencyRule {
            component: "db".to_string(),
            may_depend_on: None,
            deny_depend_on: vec!["ui".to_string()],
        }],
        ..Default::default()
    };
    run(&two_module_repo(), "component-deps", &config)
        .iter()
        .filter(|f| f.file.is_some())
        .count()
}

/// A concrete (struct-only) module that several others import: the "zone of pain".
fn zone_of_pain_repo() -> TempRepo {
    let users: Vec<(String, String)> = (1..=4)
        .map(|i| {
            (
                format!("src/user{i}.rs"),
                "use crate::core;\n\npub fn go() { let _ = core::Core; }\n".to_string(),
            )
        })
        .collect();
    let mut files: Vec<(&str, &str)> = vec![
        CARGO,
        ("src/lib.rs", ""),
        ("src/core.rs", "pub struct Core;\npub struct Other;\n"),
    ];
    files.extend(users.iter().map(|(p, c)| (p.as_str(), c.as_str())));
    TempRepo::new("rust-parity-pain", &files)
}

fn instability() -> usize {
    run(
        &zone_of_pain_repo(),
        "instability",
        &ArchitectureConfig::default(),
    )
    .len()
}

fn dip_concrete_coupling() -> usize {
    let repo = TempRepo::new(
        "rust-parity-dip",
        &[
            CARGO,
            ("src/lib.rs", ""),
            ("src/concrete.rs", "pub struct Concrete;\n"),
            (
                "src/stable_user1.rs",
                "use crate::stable;\n\npub fn f() { let _ = stable::Stable; }\n",
            ),
            (
                "src/stable_user2.rs",
                "use crate::stable;\n\npub fn f() { let _ = stable::Stable; }\n",
            ),
            (
                "src/stable_user3.rs",
                "use crate::stable;\n\npub fn f() { let _ = stable::Stable; }\n",
            ),
            (
                "src/stable.rs",
                "use crate::concrete;\n\npub struct Stable;\n\npub fn g() { let _ = concrete::Concrete; }\n",
            ),
        ],
    );
    run(
        &repo,
        "dip-concrete-coupling",
        &ArchitectureConfig::default(),
    )
    .len()
}

fn declaration_config() -> ArchitectureConfig {
    ArchitectureConfig {
        components: vec![Component {
            name: "core".to_string(),
            paths: vec!["src/**".to_string()],
        }],
        content_rules: vec![crate::config::ContentRule {
            component: "core".to_string(),
            allowed_kinds: vec!["interface".to_string()],
        }],
        naming_rules: vec![crate::config::NamingRule {
            component: "core".to_string(),
            kind: "struct".to_string(),
            pattern: ".*(Repository|Client)$".to_string(),
        }],
        ..Default::default()
    }
}

fn declaration_rule(name: &str) -> usize {
    let repo = TempRepo::new(
        "rust-parity-decl",
        &[CARGO, ("src/lib.rs", "pub struct CacheManager;\n")],
    );
    run(&repo, name, &declaration_config())
        .iter()
        .filter(|f| f.file.is_some())
        .count()
}

fn content_rules() -> usize {
    declaration_rule("content-rules")
}

fn naming_rules() -> usize {
    declaration_rule("naming-rules")
}

fn type_edges() -> usize {
    let repo = TempRepo::new(
        "rust-parity-type-edges",
        &[
            CARGO,
            (
                "src/lib.rs",
                "pub trait Repo {}\npub struct Db;\nimpl Repo for Db {}\npub trait A {}\npub trait C: A {}\n",
            ),
        ],
    );
    crate::arch_model::build_model_from_files(
        repo.root(),
        repo.files(),
        &crate::arch_model::PruneConfig::default(),
    )
    .map(|m| m.type_edges.iter().filter(|e| e.resolved).count())
    .unwrap_or(0)
}

fn primitive_obsession_rust() -> usize {
    per_file(
        "primitive-obsession-rust",
        "struct User { name: String, email: String, age: u32 }",
    )
}

fn file_complexity_rust() -> usize {
    let complex_fn =
        |name: &str| format!("fn {name}(a: bool) {{\n{}}}\n", "    if a { }\n".repeat(11));
    let src = format!("{}{}{}", complex_fn("a"), complex_fn("b"), complex_fn("c"));
    per_file("file-complexity-rust", &src)
}

fn sentinel_return_rust() -> usize {
    per_file(
        "sentinel-return-rust",
        "fn f(x: &str) -> Result<i32, E> {\n    let a = g(x)?;\n    let b = match h(a) {\n        Ok(b) => b,\n        Err(e) => return Err(E::from(e)),\n    };\n    Ok(b)\n}\n",
    )
}

fn rust_ignored_error() -> usize {
    per_file(
        "rust-ignored-error",
        "fn f() { let _ = std::fs::remove_file(\"x\"); }\n",
    )
}

fn rust_error_context() -> usize {
    per_file(
        "rust-error-context",
        "fn f() -> anyhow::Result<()> { std::fs::read(\"x\")?; Ok(()) }\n",
    )
}

fn split_loop_rust() -> usize {
    per_file(
        "split-loop-rust",
        "fn f(items: &[i32]) {\n    let mut a = 0; let mut b = 0;\n    for v in items { a += v; b += items.len() as i32; }\n}\n",
    )
}

fn test_no_assertion_rust() -> usize {
    per_file(
        "test-no-assertion-rust",
        "#[test]\nfn parses() {\n    let _x = parse(\"1\");\n}\n",
    )
}

fn api_compat_rust() -> usize {
    use crate::api_compat::{Scope, diff_symbols, extract_symbols};
    use crate::checker::{GrammarCache, Language};
    let symbols = |src: &str| {
        let tree = GrammarCache::new().parse(Language::Rust, src).unwrap();
        extract_symbols(Language::Rust, tree.root_node(), src, Scope::Public)
    };
    diff_symbols(
        &symbols("pub fn f() {}\n"),
        &symbols("pub(crate) fn f() {}\n"),
    )
    .len()
}

fn lost_error_cause_rust() -> usize {
    per_file(
        "lost-error-cause-rust",
        "fn f() -> Result<(), E> { g().map_err(|_| E::Bad) }\n",
    )
}

fn package_size_rust() -> usize {
    let part = "pub struct S;\n".repeat(1600);
    let repo = TempRepo::new(
        "rust-parity-module-size",
        &[
            CARGO,
            ("src/big/a.rs", &part),
            ("src/big/b.rs", &part),
            ("src/big/c.rs", &part),
            ("src/big/d.rs", &part),
        ],
    );
    run(&repo, "package-size-rust", &ArchitectureConfig::default()).len()
}

fn bulk_fetch_rust() -> usize {
    per_file(
        "bulk-fetch-linear-scan-rust",
        "fn f(id: u64) { let xs = list_users(); xs.iter().find(|u| u.id == id); }\n",
    )
}

fn table_driven_rust() -> usize {
    let case = |n: &str| format!("#[test]\nfn {n}() {{\n    assert_eq!(parse(\"{n}\"), 1);\n}}\n");
    per_file(
        "table-driven-test-candidate-rust",
        &[case("a"), case("b"), case("c")].concat(),
    )
}

/// Ranked files when `a.rs` (complex) outranks `b.rs` on equal churn, else 0.
fn hotspots() -> usize {
    let complex = format!("fn a(x: bool) {{\n{}}}\n", "    if x {}\n".repeat(5));
    let repo = TempRepo::new(
        "rust-parity-hotspots",
        &[("src/a.rs", &complex), ("src/b.rs", "fn b() {}\n")],
    );
    let git = |args: &[&str]| {
        let mut command = crate::git_cmd::git_command(repo.root());
        command
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args);
        let output = crate::git_cmd::bounded_output(command, std::time::Duration::from_secs(30))
            .expect("git runs");
        assert!(output.status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "src"]);
    git(&["commit", "-q", "-m", "init"]);
    let ranked = crate::hotspots::analyze(repo.root(), 100, 10, false, &[]).expect("analyzes");
    match ranked.first() {
        Some(top) if top.file == "src/a.rs" => ranked.len(),
        _ => 0,
    }
}

/// Crates affected by editing `core-lib` when `app` depends on it and `tool` does not, else 0.
fn affected() -> usize {
    let manifest =
        |name: &str, deps: &str| format!("[package]\nname = \"{name}\"\n\n[dependencies]\n{deps}");
    let repo = TempRepo::new(
        "rust-parity-affected",
        &[
            ("core/Cargo.toml", &manifest("core-lib", "")),
            ("core/src/lib.rs", "pub fn c() {}\n"),
            (
                "app/Cargo.toml",
                &manifest("app", "core-lib = { path = \"../core\" }\n"),
            ),
            ("app/src/main.rs", "fn main() {}\n"),
            ("tool/Cargo.toml", &manifest("tool", "")),
            ("tool/src/main.rs", "fn main() {}\n"),
        ],
    );
    let git = |args: &[&str]| {
        let mut command = crate::git_cmd::git_command(repo.root());
        command
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args);
        let output = crate::git_cmd::bounded_output(command, std::time::Duration::from_secs(30))
            .expect("git runs");
        assert!(output.status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "init"]);
    std::fs::write(
        repo.root().join("core/src/lib.rs"),
        "pub fn c() { let _ = 1; }\n",
    )
    .expect("edits");
    let changed = [crate::affected::ChangedFile {
        path: "core/src/lib.rs".into(),
        status: crate::affected::ChangeStatus::Modified,
    }];
    match crate::affected_rust::affected_crates(repo.root(), &changed) {
        Ok(Ok(crates)) if crates.iter().map(String::as_str).eq(["app", "core-lib"]) => crates.len(),
        _ => 0,
    }
}

/// Edits in a real Rust split plan: the child module file plus the rewritten original.
fn split_refactor_ops() -> usize {
    let repo = TempRepo::new(
        "rust-parity-split-ops",
        &[
            CARGO,
            ("src/lib.rs", "pub mod shapes;\n"),
            (
                "src/shapes.rs",
                "pub struct Circle {\n    pub r: f64,\n}\n\nimpl Circle {\n    pub fn area(&self) -> f64 {\n        3.14 * self.r * self.r\n    }\n}\n\npub fn unit() -> f64 {\n    1.0\n}\n",
            ),
        ],
    );
    let model = crate::arch_model::build_model_from_files(
        repo.root(),
        repo.files(),
        &crate::arch_model::PruneConfig::default(),
    )
    .expect("model builds");
    let package = model
        .packages
        .keys()
        .find(|k| k.ends_with("::shapes"))
        .expect("shapes module")
        .clone();
    let partition = [crate::refactor_split::PartitionGroup {
        name: "circle".into(),
        symbols: vec!["Circle".into()],
    }];
    let sim = crate::refactor_split::simulate_split(&model, &package, &partition);
    if !sim.feasible {
        return 0;
    }
    let file = crate::refactor_split_rust::module_file(&model, &package).expect("one file");
    crate::refactor_split_rust::plan_edits(&model, repo.root(), &package, &file, &partition)
        .map_or(0, |r| r.edits.len())
}

fn model_check(name: &str, src: &str) -> usize {
    let repo = TempRepo::new("rust-parity-model", &[CARGO, ("src/lib.rs", src)]);
    run(&repo, name, &ArchitectureConfig::default()).len()
}

fn parameter_object_rust() -> usize {
    model_check(
        "parameter-object-rust",
        "fn a(x: u32, y: u32) {}\nfn b(x: u32, y: u32) {}\nfn c(x: u32, y: u32) {}\n",
    )
}

fn pull_up_method_rust() -> usize {
    let imp = |ty: &str| {
        format!(
            "pub struct {ty};\nimpl Shape for {ty} {{\n    fn name(&self) -> String {{\n        let base = \"x\";\n        base.to_string()\n    }}\n}}\n"
        )
    };
    let src = format!(
        "pub trait Shape {{ fn name(&self) -> String; }}\n{}{}",
        imp("A"),
        imp("B")
    );
    model_check("pull-up-method-rust", &src)
}

fn extract_superclass_rust() -> usize {
    let ty = |ty: &str| {
        let methods: String = [("a", "x"), ("b", "y"), ("c", "x"), ("d", "y")]
            .iter()
            .map(|(m, f)| format!("    pub fn {m}(&self) -> u8 {{ self.{f} }}\n"))
            .collect();
        format!("pub struct {ty} {{ x: u8, y: u8 }}\nimpl {ty} {{\n{methods}}}\n")
    };
    model_check(
        "extract-superclass-rust",
        &format!("{}{}", ty("A"), ty("B")),
    )
}

fn isp_fat_interface_rust() -> usize {
    let methods: String = ["a", "b", "c", "d", "e", "f"]
        .iter()
        .map(|m| format!("    fn {m}(&self);\n"))
        .collect();
    let consumers: String = [("one", "a"), ("two", "b"), ("three", "c")]
        .iter()
        .map(|(f, m)| format!("pub fn {f}(s: &dyn Wide) {{ s.{m}(); }}\n"))
        .collect();
    model_check(
        "isp-fat-interface-rust",
        &format!("pub trait Wide {{\n{methods}}}\n{consumers}"),
    )
}

fn feature_envy_rust() -> usize {
    let src = "pub struct Order { pub qty: u32, pub unit: u32, pub tax: u32, pub fee: u32, pub disc: u32 }\nimpl Order { pub fn total(&self) -> u32 { self.qty } }\npub struct Invoice { pub label: u32 }\nimpl Invoice {\n    pub fn price(&self, o: &Order) -> u32 { self.label + o.qty + o.unit + o.tax + o.fee + o.disc }\n}\n";
    model_check("feature-envy-rust", src)
}

fn god_class() -> usize {
    let branches = "if o.a > 0 {} ".repeat(12);
    let methods: String = ["a", "b", "c", "d"]
        .iter()
        .map(|n| {
            format!("    pub fn m{n}(&self, o: &Other) -> u8 {{ {branches}self.{n} + o.a + o.b + o.c + o.d + o.e + o.f }}\n")
        })
        .collect();
    let src = format!(
        "pub struct Other {{ pub a: u8, pub b: u8, pub c: u8, pub d: u8, pub e: u8, pub f: u8 }}\npub struct G {{ a: u8, b: u8, c: u8, d: u8 }}\nimpl G {{\n{methods}}}\n"
    );
    model_check("god-class", &src)
}

fn remove_setting_method_rust() -> usize {
    model_check(
        "remove-setting-method-rust",
        "pub struct C { n: String }\nimpl C {\n    fn set_n(&mut self, v: String) { self.n = v; }\n    pub fn new(n: String) -> Self {\n        let mut c = C { n: String::new() };\n        c.set_n(n);\n        c\n    }\n}\n",
    )
}

fn remove_middle_man_rust() -> usize {
    let src = "pub struct Inner;\npub struct Facade { inner: Inner }\nimpl Facade {\n    pub fn a(&self) -> u8 { self.inner.a() }\n    pub fn b(&self) -> u8 { self.inner.b() }\n    pub fn c(&self) -> u8 { self.inner.c() }\n}\n";
    model_check("remove-middle-man-rust", src)
}

/// The two-file repo `Reach::ExtractorEmits("cross_module_writes")` and the fixture share.
pub(super) fn encapsulate_variable_repo() -> TempRepo {
    TempRepo::new(
        "rust-parity-encapsulate-variable",
        &[
            CARGO,
            ("src/lib.rs", "mod a;\nmod b;\n"),
            (
                "src/a.rs",
                "pub struct Account { pub balance: i64 }\nimpl Account {\n    pub fn deposit(&mut self, n: i64) { self.balance += n; }\n}\n",
            ),
            (
                "src/b.rs",
                "use crate::a::Account;\n\npub fn reset(acct: &mut Account) { acct.balance = 0; }\n",
            ),
        ],
    )
}

fn encapsulate_variable_rust() -> usize {
    run(
        &encapsulate_variable_repo(),
        "encapsulate-variable",
        &ArchitectureConfig::default(),
    )
    .len()
}
fn single_call_site_delegation_rust() -> usize {
    model_check(
        "single-call-site-delegation-rust",
        "fn parse_header(raw: &str) -> usize { parse_impl(raw) }\nfn parse_impl(raw: &str) -> usize { raw.len() * 2 }\npub fn run(raw: &str) -> usize { parse_header(raw) }\n",
    )
}
