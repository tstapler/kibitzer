//! End-to-end: `kibitzer run` over a Rust crate with no `.kibitzer/inspect.json` reports a
//! private forwarder with one call site (the check is on by default), a `kibitzer:ignore`
//! comment suppresses it, and `disabled` turns it off.

use std::path::{Path, PathBuf};
use std::process::Command;

const FINDING: &str = "[single-call-site-delegation-rust]";

const FLAGGED: &str = "fn parse(raw: &str) -> usize {\n    parse_impl(raw)\n}\n\nfn parse_impl(raw: &str) -> usize {\n    raw.len() * 2\n}\n\npub fn run(raw: &str) -> usize {\n    parse(raw)\n}\n";

fn crate_dir(label: &str, lib: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(label);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), lib).unwrap();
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

#[test]
fn reports_a_forwarder_with_no_config_file() {
    let output = run(&crate_dir("scsd-rust-flagged", FLAGGED));
    assert!(output.contains(FINDING), "{output}");
    assert!(output.contains("`parse`"), "{output}");
}

#[test]
fn ignore_directive_above_the_function_suppresses_the_finding() {
    let ignored = FLAGGED.replacen(
        "fn parse(",
        "// kibitzer:ignore single-call-site-delegation-rust -- kept as a seam\nfn parse(",
        1,
    );
    let output = run(&crate_dir("scsd-rust-ignored", &ignored));
    assert!(!output.contains(FINDING), "{output}");
}

#[test]
fn disabled_list_turns_the_check_off() {
    let dir = crate_dir("scsd-rust-disabled", FLAGGED);
    std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
    std::fs::write(
        dir.join(".kibitzer/inspect.json"),
        r#"{"disabled": ["single-call-site-delegation-rust"]}"#,
    )
    .unwrap();
    let output = run(&dir);
    assert!(!output.contains(FINDING), "{output}");
}

#[test]
fn nested_module_call_does_not_count_for_a_same_named_root_function() {
    // `sub::g` calls its own module's `helper`; the root `helper` has no real caller.
    let dir = crate_dir(
        "scsd-rust-nested-module",
        "mod sub;\nfn helper(x: u8) -> u8 {\n    inner(x)\n}\nfn inner(x: u8) -> u8 {\n    x + 1\n}\npub fn go(x: u8) -> u8 {\n    inner(x) + sub::g(x)\n}\n",
    );
    std::fs::create_dir_all(dir.join("src/sub")).unwrap();
    std::fs::write(
        dir.join("src/sub/mod.rs"),
        "fn helper(x: u8) -> u8 {\n    x * 2\n}\npub fn g(x: u8) -> u8 {\n    helper(x)\n}\n",
    )
    .unwrap();
    let output = run(&dir);
    assert!(
        !output.contains("src/lib.rs:2: [single-call-site"),
        "{output}"
    );
}
