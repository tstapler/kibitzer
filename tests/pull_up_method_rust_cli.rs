//! End-to-end: `kibitzer run` over a Rust crate with no `.kibitzer/inspect.json` is silent (the
//! check is opt-in, `docs/pull-up-method-false-positives.md`); once enabled (`kibitzer check
//! enable pull-up-method-rust` or an `inspect.json` entry) it reports a duplicated trait-impl
//! body, a `kibitzer:ignore` comment above the flagged method suppresses it, and `disabled`
//! turns it off again.

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "../src/test_dir.rs"]
mod test_dir;
use test_dir::TestDir;

const FINDING: &str = "pull-up-method-rust:";

const BODY: &str =
    "    fn name(&self) -> String {\n        let base = \"x\";\n        base.to_string()\n    }\n";

fn lib(first_fn_prefix: &str) -> String {
    format!(
        "pub trait Shape {{\n    fn name(&self) -> String;\n}}\npub struct A;\npub struct B;\nimpl Shape for A {{\n{first_fn_prefix}{BODY}}}\nimpl Shape for B {{\n{BODY}}}\n"
    )
}

/// A crate under a self-deleting temp dir outside any checkout, so the scanned root is the crate
/// itself (a fixture under the repo's `target/` would be scanned relative to the repo).
fn crate_dir(label: &str, lib: &str) -> (TestDir, PathBuf) {
    let guard = TestDir::new("pumr-");
    let dir = guard.join(label);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/lib.rs"), lib).unwrap();
    (guard, dir)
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

/// `kibitzer check enable pull-up-method-rust` run from the crate directory.
fn enable(dir: &Path) {
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args(["check", "enable", "pull-up-method-rust"])
        .current_dir(dir)
        .output()
        .expect("spawn kibitzer");
    assert!(out.status.success(), "{out:?}");
}

#[test]
fn is_silent_with_no_config_file_and_fires_once_enabled() {
    let (_guard, dir) = crate_dir("pumr-optin", &lib(""));
    let default = run(&dir);
    assert!(!default.contains(FINDING), "{default}");
    enable(&dir);
    let enabled = run(&dir);
    assert_eq!(
        enabled.matches("make it a default method").count(),
        1,
        "{enabled}"
    );
}

#[test]
fn an_inspect_json_entry_enables_it() {
    let (_guard, dir) = crate_dir("pumr-json", &lib(""));
    std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
    std::fs::write(
        dir.join(".kibitzer/inspect.json"),
        r#"{"checks": [{"name": "pull-up-method-rust", "architecture_checker": "pull-up-method-rust", "severity": "advisory"}]}"#,
    )
    .unwrap();
    let output = run(&dir);
    assert_eq!(
        output.matches("make it a default method").count(),
        1,
        "{output}"
    );
}

#[test]
fn ignore_directive_above_the_flagged_method_suppresses_the_finding() {
    let ignore = "    // kibitzer:ignore pull-up-method-rust -- kept per implementor\n";
    let output = {
        let (_guard, dir) = crate_dir("pumr-ignored", &lib(ignore));
        enable(&dir);
        run(&dir)
    };
    assert!(!output.contains(FINDING), "{output}");
    assert!(!output.contains("unknown rule"), "{output}");
}

#[test]
fn disabled_list_turns_the_check_off() {
    let (_guard, dir) = crate_dir("pumr-disabled", &lib(""));
    enable(&dir);
    std::fs::write(
        dir.join(".kibitzer/inspect.json"),
        r#"{"disabled": ["pull-up-method-rust"]}"#,
    )
    .unwrap();
    let output = run(&dir);
    assert!(!output.contains(FINDING), "{output}");
}

/// Only components below the scanned root count: a checkout under `generated/` or `linux/` is
/// still ordinary code.
#[test]
fn directory_names_above_the_scanned_root_do_not_mark_files_generated_or_platform_specific() {
    let (_g1, gen_dir) = crate_dir("generated/pumr-root", &lib(""));
    enable(&gen_dir);
    let generated = run(&gen_dir);
    assert!(generated.contains(FINDING), "{generated}");

    let shape = "pub trait Shape {\n    fn name(&self) -> String;\n}\n";
    let imp = |ty: &str| {
        format!("use crate::Shape;\npub struct {ty};\nimpl Shape for {ty} {{\n{BODY}}}\n")
    };
    let (_g2, dir) = crate_dir(
        "linux/pumr-root",
        &format!("{shape}mod unix;\nmod windows;\n"),
    );
    std::fs::write(dir.join("src/unix.rs"), imp("A")).unwrap();
    std::fs::write(dir.join("src/windows.rs"), imp("B")).unwrap();
    enable(&dir);
    let platform = run(&dir);
    assert!(!platform.contains(FINDING), "{platform}");
}
