//! End-to-end: `kibitzer run` with no `.kibitzer/inspect.json` reports a Rust god struct, never a
//! Go type of the same shape in a mixed repo (the default entry is Rust-only), an explicit
//! `god-class` entry still reaches Go, and a `kibitzer:ignore god-class` comment suppresses it.

use std::path::{Path, PathBuf};
use std::process::Command;

fn rust_god(own_struct: &str) -> String {
    let branches = "if o.a > 0 {} ".repeat(12);
    let methods: String = ["a", "b", "c", "d"]
        .iter()
        .map(|n| {
            format!("    pub fn m{n}(&self, o: &Other) -> u8 {{ {branches}self.{n} + o.a + o.b + o.c + o.d + o.e + o.f }}\n")
        })
        .collect();
    format!(
        "pub struct Other {{ pub a: u8, pub b: u8, pub c: u8, pub d: u8, pub e: u8, pub f: u8 }}\n{own_struct}impl G {{\n{methods}}}\n"
    )
}

const RUST_STRUCT: &str = "pub struct G { a: u8, b: u8, c: u8, d: u8 }\n";

fn go_god() -> String {
    let branches = "if o.A > 0 {\n}\n".repeat(12);
    let methods: String = ["a", "b", "c", "d"]
        .iter()
        .map(|n| {
            format!(
                "func (g *G) M{n}(o *Other) int {{\n{branches}return g.{n} + o.A + o.B + o.C + o.D + o.E + o.F\n}}\n\n"
            )
        })
        .collect();
    format!(
        "package p\n\ntype Other struct{{ A, B, C, D, E, F int }}\n\ntype G struct{{ a, b, c, d int }}\n\n{methods}"
    )
}

fn repo(label: &str, files: &[(&str, String)]) -> PathBuf {
    // Outside the checkout: config discovery walks up, and the checkout's own
    // `.kibitzer/inspect.json` has an explicit unscoped `god-class` entry that reaches Go.
    let dir =
        std::env::temp_dir().join(format!("kibitzer-god-class-{}-{label}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, body) in files {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    dir
}

fn run(dir: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .arg("run")
        .arg(dir)
        .output()
        .expect("spawn kibitzer");
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn god_class_lines(output: &str) -> Vec<&str> {
    output
        .lines()
        .filter(|l| l.contains("[god-class]") || l.contains("god-class:"))
        .collect()
}

fn cargo_toml() -> String {
    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n".into()
}

fn go_mod() -> String {
    "module example.com/m\n\ngo 1.22\n".into()
}

#[test]
fn rust_god_struct_is_reported_with_no_config_file() {
    let dir = repo(
        "gc-rust",
        &[
            ("Cargo.toml", cargo_toml()),
            ("src/lib.rs", rust_god(RUST_STRUCT)),
        ],
    );
    let output = run(&dir);
    assert_eq!(god_class_lines(&output).len(), 1, "{output}");
}

#[test]
fn go_type_is_not_reported_by_default_in_a_mixed_repo() {
    let dir = repo(
        "gc-mixed",
        &[
            ("go.mod", go_mod()),
            ("p/p.go", go_god()),
            ("Cargo.toml", cargo_toml()),
            ("src/lib.rs", rust_god(RUST_STRUCT)),
        ],
    );
    let output = run(&dir);
    let lines = god_class_lines(&output);
    assert_eq!(lines.len(), 1, "only the Rust type: {output}");
    assert!(!lines[0].contains("p.go"), "{output}");
}

#[test]
fn go_only_repo_reports_nothing_by_default() {
    let dir = repo(
        "gc-go-default",
        &[("go.mod", go_mod()), ("p/p.go", go_god())],
    );
    let output = run(&dir);
    assert!(god_class_lines(&output).is_empty(), "{output}");
}

#[test]
fn explicit_god_class_entry_still_reaches_go() {
    let dir = repo(
        "gc-go-optin",
        &[
            ("go.mod", go_mod()),
            ("p/p.go", go_god()),
            (
                ".kibitzer/inspect.json",
                r#"{"checks":[{"name":"god-class","architecture_checker":"god-class","severity":"advisory","triggers":["batch"]}]}"#
                    .into(),
            ),
        ],
    );
    let output = run(&dir);
    assert_eq!(god_class_lines(&output).len(), 1, "{output}");
    assert!(god_class_lines(&output)[0].contains("p.go"), "{output}");
}

#[test]
fn ignore_directive_above_the_type_suppresses_the_finding() {
    let ignored = format!("// kibitzer:ignore god-class -- state object by design\n{RUST_STRUCT}");
    let dir = repo(
        "gc-rust-ignored",
        &[
            ("Cargo.toml", cargo_toml()),
            ("src/lib.rs", rust_god(&ignored)),
        ],
    );
    let output = run(&dir);
    assert!(god_class_lines(&output).is_empty(), "{output}");

    let undirected = repo(
        "gc-rust-not-ignored",
        &[
            ("Cargo.toml", cargo_toml()),
            ("src/lib.rs", rust_god(RUST_STRUCT)),
        ],
    );
    assert_eq!(
        god_class_lines(&run(&undirected)).len(),
        1,
        "control must fire"
    );
}

#[test]
fn tuple_struct_god_class_is_reported() {
    let src = rust_god("pub struct G(u8, u8, u8, u8);\n")
        .replace("self.a", "self.0")
        .replace("self.b", "self.1")
        .replace("self.c", "self.2")
        .replace("self.d", "self.3");
    let dir = repo(
        "gc-tuple",
        &[("Cargo.toml", cargo_toml()), ("src/lib.rs", src)],
    );
    assert_eq!(god_class_lines(&run(&dir)).len(), 1);
}

fn kibitzer_in(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn kibitzer");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn check_enable_opts_a_go_only_repo_in_and_disable_turns_it_back_off() {
    let dir = repo(
        "gc-enable-go",
        &[("go.mod", go_mod()), ("p/p.go", go_god())],
    );
    assert!(god_class_lines(&run(&dir)).is_empty(), "off by default");
    let said = kibitzer_in(&dir, &["check", "enable", "god-class"]);
    assert!(said.contains("wrote"), "{said}");
    assert_eq!(god_class_lines(&run(&dir)).len(), 1, "opted in");
    let again = kibitzer_in(&dir, &["check", "enable", "god-class"]);
    assert!(!again.contains("wrote"), "idempotent: {again}");
    let off = kibitzer_in(&dir, &["check", "disable", "god-class"]);
    assert!(off.contains("wrote"), "{off}");
    assert!(god_class_lines(&run(&dir)).is_empty(), "off again");
    let json = std::fs::read_to_string(dir.join(".kibitzer/inspect.json")).unwrap();
    assert!(
        !json.contains("\"disabled\": [\n    \"god-class\""),
        "{json}"
    );
}

#[test]
fn check_enable_in_a_rust_only_repo_says_so_and_writes_nothing() {
    let dir = repo(
        "gc-enable-rust",
        &[
            ("Cargo.toml", cargo_toml()),
            ("src/lib.rs", rust_god(RUST_STRUCT)),
        ],
    );
    let said = kibitzer_in(&dir, &["check", "enable", "god-class"]);
    assert!(
        said.contains("no .go files") && !said.contains("wrote"),
        "{said}"
    );
    assert!(!dir.join(".kibitzer/inspect.json").exists());
}

#[test]
fn check_enable_flags_an_inert_god_class_entry_and_the_fix_makes_run_report() {
    let inert = r#"{"checks":[{"name":"god-class","severity":"advisory"}]}"#;
    let dir = repo(
        "gc-enable-inert",
        &[
            ("Cargo.toml", cargo_toml()),
            ("src/lib.rs", rust_god(RUST_STRUCT)),
            (".kibitzer/inspect.json", inert.into()),
        ],
    );
    assert!(
        god_class_lines(&run(&dir)).is_empty(),
        "inert entry reports nothing"
    );
    let said = kibitzer_in(&dir, &["check", "enable", "god-class"]);
    assert!(said.contains("inert") && !said.contains("wrote"), "{said}");
    let fixed = r#"{"checks":[{"name":"god-class","architecture_checker":"god-class","severity":"advisory","triggers":["batch"]}]}"#;
    std::fs::write(dir.join(".kibitzer/inspect.json"), fixed).unwrap();
    assert_eq!(god_class_lines(&run(&dir)).len(), 1, "{}", run(&dir));
}
