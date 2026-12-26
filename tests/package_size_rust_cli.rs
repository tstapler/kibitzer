//! End-to-end: `package-size-rust` is opt-in, anchors its finding to a file, so a `scope` glob
//! and a `kibitzer:ignore` in the file head both silence it.
#![allow(non_snake_case)]

#[path = "../src/test_dir.rs"]
mod test_dir;

use std::path::Path;
use std::process::Command;
use test_dir::TestDir;

const FINDING: &str = "[package-size-rust]";
const ENABLE: &str = r#"{"checks": [{"name": "package-size-rust", "architecture_checker": "package-size-rust", "severity": "advisory"}]}"#;

fn sprawling_crate(label: &str, config: Option<&str>, lib_prefix: &str) -> TestDir {
    let dir = TestDir::new(&format!("kibitzer-cli-psr-{label}-"));
    // Distinct lines per file: identical ones make `duplicate-code-cross-file` quadratic and
    // push `sanitize::in_ranges` past u32::MAX counts, which `covgate` rejects.
    let body = |file: &str| -> String {
        (0..1600)
            .map(|i| format!("pub struct {file}{i};\n"))
            .collect()
    };
    std::fs::create_dir_all(dir.join("src/big")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"app\"\n").unwrap();
    std::fs::write(dir.join("src/lib.rs"), "mod big;\n").unwrap();
    std::fs::write(
        dir.join("src/big/mod.rs"),
        format!("{lib_prefix}{}", body("M")),
    )
    .unwrap();
    for name in ["a", "b", "c"] {
        std::fs::write(dir.join(format!("src/big/{name}.rs")), body(name)).unwrap();
    }
    if let Some(config) = config {
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join(".kibitzer/inspect.json"), config).unwrap();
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

#[test]
fn run_should_ReportTheModule_When_TheCheckIsEnabled() {
    let dir = sprawling_crate("on", Some(ENABLE), "");
    let output = run(&dir);
    assert!(output.contains(FINDING), "{output}");
    assert!(output.contains("module `app::big`"), "{output}");
    assert!(output.contains("src/big/mod.rs"), "{output}");
}

#[test]
fn run_should_StaySilent_When_TheCheckIsNotEnabled() {
    let dir = sprawling_crate("off", None, "");
    let output = run(&dir);
    assert!(!output.contains(FINDING), "{output}");
}

#[test]
fn run_should_DropTheFinding_When_ScopeExcludesTheAnchorFile() {
    let config = r#"{"checks": [{"name": "package-size-rust", "architecture_checker": "package-size-rust", "severity": "advisory", "scope": ["**/*.rs", "!**/big/**"]}]}"#;
    let dir = sprawling_crate("scope", Some(config), "");
    let output = run(&dir);
    assert!(!output.contains(FINDING), "{output}");
}

#[test]
fn run_should_DropTheFinding_When_AnIgnoreSitsInTheFirstLinesOfTheAnchorFile() {
    // Line 4, not line 1: only the file-head rule lets it cover the finding at line 1.
    let ignore = "//! Module docs.\n//!\n//! More docs.\n// kibitzer:ignore package-size-rust -- one concern, split not worth it\n";
    let dir = sprawling_crate("ignore", Some(ENABLE), ignore);
    let output = run(&dir);
    assert!(!output.contains(FINDING), "{output}");
    assert!(!output.contains("[unused-ignore]"), "{output}");
}
