//! `kibitzer run` on a clean Rust-only directory: text mode prints the coverage note, `--json`
//! prints a parseable object without it.

#[path = "../src/test_dir.rs"]
mod test_dir;

use std::process::Command;
use test_dir::TestDir;

fn clean_rust_dir() -> TestDir {
    let dir = TestDir::new("kibitzer-run-note-");
    std::fs::write(dir.join("lib.rs"), "pub fn one() -> i32 {\n    1\n}\n").unwrap();
    dir
}

fn run(dir: &std::path::Path, extra: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .arg("run")
        .arg(dir)
        .args(extra)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn text_mode_notes_rust_coverage_and_json_mode_does_not() {
    let dir = clean_rust_dir();
    let text = run(&dir, &[]);
    let json = run(&dir, &["--json"]);
    std::fs::remove_dir_all(&dir).ok();

    assert!(text.contains("note: Rust: "), "{text}");
    let parsed: serde_json::Value = serde_json::from_str(json.trim()).expect("--json is JSON");
    assert_eq!(parsed["blocking"], false);
    assert!(!json.contains("note: Rust: "), "{json}");
}

/// Issue #208: config warnings are a separate `warnings` field under `--json`, not report `lines`.
#[test]
fn json_mode_puts_config_warnings_in_warnings_field_not_lines() {
    let dir = clean_rust_dir();
    std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
    std::fs::write(
        dir.join(".kibitzer/inspect.json"),
        r#"{"allow_write_tool": false, "disabled": ["import-cycels"]}"#,
    )
    .unwrap();
    let text = run(&dir, &[]);
    let json = run(&dir, &["--json"]);
    std::fs::remove_dir_all(&dir).ok();

    assert!(text.contains("unknown key \"allow_write_tool\""), "{text}");
    let parsed: serde_json::Value = serde_json::from_str(json.trim()).expect("--json is JSON");
    let warnings = parsed["warnings"].as_array().expect("warnings array");
    assert!(
        warnings.iter().any(|w| w
            .as_str()
            .unwrap()
            .contains("did you mean \"allow_write_tools\"")),
        "{json}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap().contains("import-cycels")),
        "{json}"
    );
    let lines = parsed["lines"].as_array().unwrap();
    assert!(
        lines
            .iter()
            .all(|l| !l.as_str().unwrap().starts_with("warning:")),
        "{json}"
    );
}

#[test]
fn help_documents_the_json_warnings_field() {
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args(["run", "--help"])
        .output()
        .unwrap();
    let help = String::from_utf8(out.stdout).unwrap();
    assert!(help.contains("\"warnings\""), "{help}");
}
