//! Registry-only exposure of the test-quality checkers (Story 1.1.5): reachable by name,
//! off by default, opt-in through `.kibitzer/inspect.json`, typos fail at config load.
#![allow(non_snake_case)]

#[path = "../src/test_dir.rs"]
mod test_dir;

use std::path::Path;
use std::process::{Command, Output};
use test_dir::TestDir;

const VACUOUS_GO: &str =
    "package p\n\nimport \"testing\"\n\nfunc TestA(t *testing.T) {\n\tParse(\"\")\n}\n";
const CLEAN_GO: &str = "package p\n\nimport \"testing\"\n\nfunc TestA(t *testing.T) {\n\tif Parse(\"\") == nil {\n\t\tt.Fatal(\"nil\")\n\t}\n}\n";

fn temp_dir(name: &str) -> TestDir {
    let dir = TestDir::new(&format!("kibitzer-tqreg-{name}-"));
    let status = Command::new("git")
        .args(["init", "-q"])
        .current_dir(&dir)
        .status()
        .unwrap();
    assert!(status.success());
    dir
}

fn kibitzer(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap()
}

fn run(dir: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .arg("run")
        .arg(dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn write_config(dir: &Path, json: &str) {
    std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
    std::fs::write(dir.join(".kibitzer/inspect.json"), json).unwrap();
}

#[test]
fn default_checks_should_NotContainTestQualityEntries_When_UntilPromoted() {
    let dir = temp_dir("nodefault");
    std::fs::write(dir.join("a_test.go"), VACUOUS_GO).unwrap();
    let stdout = run(&dir);
    assert!(!stdout.contains("[test-no-assertion]"), "{stdout}");
}

#[test]
fn kibitzer_run_should_ReportFinding_When_InspectJsonEnablesTestNoAssertion() {
    let dir = temp_dir("optin");
    std::fs::write(dir.join("a_test.go"), VACUOUS_GO).unwrap();
    write_config(
        &dir,
        r#"{"checks":[{"name":"test-no-assertion-go","checker":"test-no-assertion-go","severity":"advisory","scope":["**/*.go"]}]}"#,
    );
    let stdout = run(&dir);
    assert!(stdout.contains("[test-no-assertion] TestA"), "{stdout}");
    assert!(
        stdout.contains("kibitzer:ignore test-no-assertion -- <why>"),
        "{stdout}"
    );
}

#[test]
fn s6_check_list_should_ShowDefaultOff_When_UntilPromoted() {
    let dir = temp_dir("list-off");
    let out = kibitzer(&dir, &["check", "list"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let go = stdout
        .lines()
        .find(|l| l.starts_with("test-no-assertion-go:"))
        .unwrap_or_else(|| panic!("{stdout}"));
    assert!(go.contains("language: Go"), "{go}");
    // Go is on by default for empty or TODO-only tests only.
    assert!(go.ends_with("state: on)"), "{go}");
    let py = stdout
        .lines()
        .find(|l| l.starts_with("test-no-assertion-python:"))
        .unwrap();
    assert!(
        py.contains("language: Python") && py.ends_with("state: off)"),
        "{py}"
    );
    // Rust is off too: 77.5% false positives on the corpus (docs/test-no-assertion-promotion.md).
    let rust = stdout
        .lines()
        .find(|l| l.starts_with("test-no-assertion-rust:"))
        .unwrap_or_else(|| panic!("{stdout}"));
    assert!(
        rust.contains("language: Rust") && rust.ends_with("state: off)"),
        "{rust}"
    );
    let summary = stdout
        .lines()
        .find(|l| l.starts_with("test-no-assertion (rule):"))
        .unwrap_or_else(|| panic!("{stdout}"));
    assert_eq!(
        summary,
        "test-no-assertion (rule): languages: Go, TypeScript, JavaScript, Python, Java, Kotlin, Rust (state: on)"
    );
}

#[test]
fn s6_check_list_should_ShowOn_When_ConfigEnablesInstance() {
    let dir = temp_dir("list-on");
    write_config(
        &dir,
        r#"{"checks":[{"name":"test-no-assertion-go","checker":"test-no-assertion-go","severity":"advisory"}]}"#,
    );
    let stdout = String::from_utf8_lossy(&kibitzer(&dir, &["check", "list"]).stdout).into_owned();
    let go = stdout
        .lines()
        .find(|l| l.starts_with("test-no-assertion-go:"))
        .unwrap();
    assert!(go.ends_with("state: on)"), "{go}");
    let py = stdout
        .lines()
        .find(|l| l.starts_with("test-no-assertion-python:"))
        .unwrap();
    assert!(py.ends_with("state: off)"), "{py}");
}

#[test]
fn s6_check_list_should_OnlyAppendState_When_ExistingChecker() {
    let dir = temp_dir("list-compat");
    let stdout = String::from_utf8_lossy(&kibitzer(&dir, &["check", "list"]).stdout).into_owned();
    let line = stdout
        .lines()
        .find(|l| l.starts_with("comment-quality-go:"))
        .unwrap();
    assert!(
        line.contains("(language: Go, globs: **/*.go, state: on)"),
        "{line}"
    );
}

#[test]
fn s6_config_should_FailNamingKey_When_TypoInAssertionHelpers() {
    let dir = temp_dir("typo");
    std::fs::write(dir.join("a_test.go"), CLEAN_GO).unwrap();
    write_config(
        &dir,
        r#"{"checks":[{"name":"test-no-assertion-go","checker":"test-no-assertion-go","severity":"advisory","options":{"assertion_helper":["x"]}}]}"#,
    );
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .arg("run")
        .arg(&dir)
        .output()
        .unwrap();
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!out.status.success(), "{all}");
    assert!(all.contains("assertion_helper"), "{all}");
    assert!(all.contains("assertion_helpers"), "{all}");
    assert!(!all.contains("[test-no-assertion]"), "{all}");
}

#[test]
fn ux_h4_hook_should_PrintNothing_When_NoIssues() {
    let dir = temp_dir("h4");
    std::fs::write(dir.join("a_test.go"), CLEAN_GO).unwrap();
    write_config(
        &dir,
        r#"{"checks":[{"name":"test-no-assertion-go","checker":"test-no-assertion-go","severity":"advisory"}]}"#,
    );
    let stdout = run(&dir);
    assert!(!stdout.contains("test-no-assertion"), "{stdout}");
    assert!(!stdout.contains("0 findings"), "{stdout}");
}

#[test]
fn ux_h5_hook_should_PrintNothingAndExitUnchanged_When_CsFile() {
    let dir = temp_dir("h5");
    std::fs::write(
        dir.join("FooTests.cs"),
        "class FooTests { void T() { Parse(\"\"); } }\n",
    )
    .unwrap();
    write_config(
        &dir,
        r#"{"checks":[{"name":"test-no-assertion-go","checker":"test-no-assertion-go","severity":"advisory"}]}"#,
    );
    let baseline = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .arg("run")
        .arg(&dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&baseline.stdout);
    assert!(!stdout.contains("test-no-assertion"), "{stdout}");
    assert!(baseline.status.success());
}

#[test]
fn ux_h6_copied_ignore_line_should_Suppress_When_WhyReplaced() {
    let dir = temp_dir("h6");
    write_config(
        &dir,
        r#"{"checks":[{"name":"test-no-assertion-go","checker":"test-no-assertion-go","severity":"advisory"}]}"#,
    );
    let source = VACUOUS_GO.replace(
        "func TestA",
        "// kibitzer:ignore test-no-assertion -- smoke test, covered elsewhere\nfunc TestA",
    );
    std::fs::write(dir.join("a_test.go"), source).unwrap();
    let stdout = run(&dir);
    assert!(!stdout.contains("[test-no-assertion]"), "{stdout}");
}

#[test]
fn kibitzer_run_should_ReportOnlyLikelyDefects_When_StrictOnlyIsSet() {
    let source = "package p\n\nimport \"testing\"\n\nfunc TestEmpty(t *testing.T) {}\n\n\
        func TestSmoke(t *testing.T) {\n\tRun()\n}\n\n\
        func TestParse_ReturnsDefault(t *testing.T) {\n\t_ = Parse(\"x\")\n}\n";
    let dir = temp_dir("strict");
    std::fs::write(dir.join("a_test.go"), source).unwrap();
    write_config(
        &dir,
        r#"{"checks":[{"name":"test-no-assertion-go","checker":"test-no-assertion-go","severity":"advisory","options":{"strict_only":true}}]}"#,
    );
    let stdout = run(&dir);
    assert!(stdout.contains("TestEmpty:"), "{stdout}");
    assert!(stdout.contains("[tag=empty-stub]"), "{stdout}");
    assert!(stdout.contains("[tag=discarded-result]"), "{stdout}");
    assert!(!stdout.contains("TestSmoke"), "{stdout}");
}

#[test]
fn check_config_should_RejectStrictOnly_When_NotGoOrNotBoolean() {
    for (checker, value) in [
        ("test-no-assertion-python", "true"),
        ("test-no-assertion-go", "\"yes\""),
    ] {
        let dir = temp_dir("strictbad");
        std::fs::write(dir.join("a_test.go"), VACUOUS_GO).unwrap();
        write_config(
            &dir,
            &format!(
                r#"{{"checks":[{{"name":"{checker}","checker":"{checker}","severity":"advisory","options":{{"strict_only":{value}}}}}]}}"#
            ),
        );
        let out = kibitzer(&dir, &["run", "."]);
        let all = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(all.contains("strict_only"), "{all}");
    }
}

/// An empty test, a discarded result and a smoke call: only the first is an `empty-stub`.
const MIXED_GO: &str = "package p\n\nimport \"testing\"\n\nfunc TestEmpty(t *testing.T) {}\n\nfunc TestReturnsError(t *testing.T) {\n\t_ = Parse(\"\")\n}\n\nfunc TestSmoke(t *testing.T) {\n\tParse(\"\")\n}\n";

fn findings(out: &str, test: &str) -> usize {
    out.matches(&format!("[test-no-assertion] {test}:")).count()
}

#[test]
fn default_run_should_ReportOnlyEmptyStubs_When_NoConfig() {
    let dir = temp_dir("stub-default");
    std::fs::write(dir.join("a_test.go"), MIXED_GO).unwrap();
    let stdout = run(&dir);
    assert_eq!(findings(&stdout, "TestEmpty"), 1, "{stdout}");
    assert_eq!(findings(&stdout, "TestReturnsError"), 0, "{stdout}");
    assert_eq!(findings(&stdout, "TestSmoke"), 0, "{stdout}");
}

#[test]
fn default_should_BeOff_When_Disabled() {
    let dir = temp_dir("stub-off");
    std::fs::write(dir.join("a_test.go"), MIXED_GO).unwrap();
    let out = kibitzer(&dir, &["check", "disable", "test-no-assertion-go"]);
    assert!(out.status.success());
    let stdout = run(&dir);
    assert!(!stdout.contains("[test-no-assertion]"), "{stdout}");
}

#[test]
fn entry_under_another_name_should_ReplaceTheDefault_When_SameChecker() {
    let dir = temp_dir("stub-renamed");
    std::fs::write(dir.join("a_test.go"), MIXED_GO).unwrap();
    write_config(
        &dir,
        r#"{"checks":[{"name":"strict-tests","checker":"test-no-assertion-go","severity":"advisory","options":{"strict_only":true}}]}"#,
    );
    let stdout = run(&dir);
    assert_eq!(findings(&stdout, "TestEmpty"), 1, "{stdout}");
    assert_eq!(findings(&stdout, "TestReturnsError"), 1, "{stdout}");
    assert_eq!(findings(&stdout, "TestSmoke"), 0, "{stdout}");
}

#[test]
fn check_enable_should_WriteTheFullCheck_When_DefaultIsNarrowed() {
    let dir = temp_dir("stub-enable");
    std::fs::write(dir.join("a_test.go"), MIXED_GO).unwrap();
    let out = kibitzer(&dir, &["check", "enable", "test-no-assertion-go"]);
    assert!(out.status.success());
    let stdout = run(&dir);
    assert_eq!(findings(&stdout, "TestEmpty"), 1, "{stdout}");
    assert_eq!(findings(&stdout, "TestSmoke"), 1, "{stdout}");
}

#[test]
fn config_should_Fail_When_EmptyStubOnlyIsNotABoolOrNotGo() {
    for (checker, value) in [
        ("test-no-assertion-go", r#""yes""#),
        ("test-no-assertion-python", "true"),
    ] {
        let dir = temp_dir("stub-bad-option");
        write_config(
            &dir,
            &format!(
                r#"{{"checks":[{{"name":"x","checker":"{checker}","severity":"advisory","options":{{"empty_stub_only":{value}}}}}]}}"#
            ),
        );
        let out = kibitzer(&dir, &["run", "."]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{checker}: {stderr}");
        assert!(stderr.contains("empty_stub_only"), "{checker}: {stderr}");
    }
}
