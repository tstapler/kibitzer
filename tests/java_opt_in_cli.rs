//! End-to-end: the opt-in Java exception checks are off until `kibitzer check enable <name>`
//! writes their scoped entry into `.kibitzer/inspect.json`, and `explain` says so.

#[path = "../src/test_dir.rs"]
mod test_dir;

use std::path::Path;
use std::process::Command;
use test_dir::TestDir;

fn kibitzer(dir: &Path, args: &[&str]) -> (String, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn kibitzer");
    (
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
        out.status.code().unwrap_or(-1),
    )
}

fn repo() -> TestDir {
    let dir = TestDir::new("kibitzer-java-opt-in-");
    std::fs::create_dir_all(dir.join("src/main")).unwrap();
    std::fs::create_dir_all(dir.join("src/test")).unwrap();
    let body =
        "class Foo { void bar() { try { doThing(); } catch (java.io.IOException e) { } } }\n";
    std::fs::write(dir.join("src/main/Foo.java"), body).unwrap();
    std::fs::write(dir.join("src/test/FooTest.java"), body).unwrap();
    dir
}

#[test]
fn enable_turns_on_java_ignored_error_for_main_sources_only() {
    let dir = repo();
    let (before, _) = kibitzer(&dir, &["run", "."]);
    assert!(!before.contains("empty catch block"), "{before}");

    let (out, code) = kibitzer(&dir, &["check", "enable", "java-ignored-error"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("java-ignored-error: enabled"), "{out}");
    assert!(!out.contains("rust-ignored-error"), "{out}");

    let config: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join(".kibitzer/inspect.json")).unwrap())
            .unwrap();
    assert_eq!(config["checks"][0]["name"], "java-ignored-error");
    assert_eq!(
        config["checks"][0]["scope"],
        serde_json::json!(["**/*.java", "!**/test/**"])
    );

    let (after, _) = kibitzer(&dir, &["run", "."]);
    assert!(after.contains("Foo.java"), "{after}");
    assert!(!after.contains("FooTest.java"), "{after}");

    let (off, code) = kibitzer(&dir, &["check", "disable", "java-ignored-error"]);
    assert_eq!(code, 0, "{off}");
    let (gone, _) = kibitzer(&dir, &["run", "."]);
    assert!(!gone.contains("Foo.java"), "{gone}");
}

#[test]
fn enable_writes_the_java_entry_for_the_other_opt_in_checks() {
    for name in ["java-lost-exception-cause", "java-swallowed-interrupt"] {
        let dir = repo();
        let (out, code) = kibitzer(&dir, &["check", "enable", name]);
        assert_eq!(code, 0, "{out}");
        assert!(
            !out.contains("Not applicable") && !out.contains("lost-error-cause-rust"),
            "{out}"
        );
        let text = std::fs::read_to_string(dir.join(".kibitzer/inspect.json")).unwrap();
        let config: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(config["checks"][0]["name"], name);
        assert_eq!(
            config["checks"][0]["scope"],
            serde_json::json!(["**/*.java"])
        );
    }
}

#[test]
fn explain_reports_the_java_checks_as_off_by_default() {
    let dir = repo();
    for name in [
        "java-ignored-error",
        "java-lost-exception-cause",
        "java-swallowed-interrupt",
    ] {
        let (out, code) = kibitzer(&dir, &["explain", name]);
        assert_eq!(code, 0, "{out}");
        assert!(out.contains("Default: off (opt-in)"), "{name}: {out}");
        assert!(
            out.contains(&format!("kibitzer check enable {name}")),
            "{name}: {out}"
        );
        assert!(!out.contains("Default: on"), "{name}: {out}");
    }
}
