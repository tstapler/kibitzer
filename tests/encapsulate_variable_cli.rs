//! End-to-end: `kibitzer run` over a real two-package Go module reports the cross-package
//! field write, and a `kibitzer:ignore encapsulate-variable` directive at the write site
//! suppresses it.

use std::path::{Path, PathBuf};
use std::process::Command;

const FINDING: &str = "[encapsulate-variable]";

fn module(label: &str, b_body: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(label);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::fs::create_dir_all(dir.join("b")).unwrap();
    std::fs::write(dir.join("go.mod"), "module example.com/m\n\ngo 1.22\n").unwrap();
    std::fs::write(
        dir.join("a/a.go"),
        "package a\n\ntype T struct{ Field int }\n",
    )
    .unwrap();
    std::fs::write(dir.join("b/b.go"), b_body).unwrap();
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
fn reports_cross_package_write() {
    let dir = module(
        "ev-flagged",
        "package b\n\nimport \"example.com/m/a\"\n\nfunc F(x *a.T) {\n\tx.Field = 1\n}\n",
    );
    let output = run(&dir);
    assert!(output.contains(FINDING), "{output}");
    assert!(output.contains("b.go"), "{output}");
}

#[test]
fn ignore_directive_at_the_write_site_suppresses_the_finding() {
    let dir = module(
        "ev-ignored",
        "package b\n\nimport \"example.com/m/a\"\n\nfunc F(x *a.T) {\n\t// kibitzer:ignore encapsulate-variable -- setter would be churn\n\tx.Field = 1\n}\n",
    );
    let output = run(&dir);
    assert!(!output.contains(FINDING), "{output}");

    let undirected = module(
        "ev-not-ignored",
        "package b\n\nimport \"example.com/m/a\"\n\nfunc F(x *a.T) {\n\tx.Field = 1\n}\n",
    );
    assert!(
        run(&undirected).contains(FINDING),
        "same body without the directive must fire"
    );
}

#[test]
fn same_package_write_is_not_reported() {
    let dir = module("ev-same-pkg", "package b\n");
    std::fs::write(
        dir.join("a/use.go"),
        "package a\n\nfunc F(x *T) {\n\tx.Field = 1\n}\n\nfunc G() {\n\tt := &T{}\n\tt.Field = 2\n}\n",
    )
    .unwrap();
    // Positive control: the same run must still report a genuine cross-package write.
    std::fs::write(
        dir.join("b/b.go"),
        "package b\n\nimport \"example.com/m/a\"\n\nfunc F(x *a.T) {\n\tx.Field = 1\n}\n",
    )
    .unwrap();
    let output = run(&dir);
    assert_eq!(output.matches(FINDING).count(), 1, "{output}");
    assert!(!output.contains("use.go"), "{output}");
}

fn rust_crate(label: &str, other_body: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(label);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"app\"\n").unwrap();
    std::fs::write(dir.join("src/lib.rs"), "mod account;\nmod other;\n").unwrap();
    std::fs::write(
        dir.join("src/account.rs"),
        "pub struct Account {\n    pub balance: i64,\n}\n\nimpl Account {\n    pub fn deposit(&mut self, n: i64) {\n        self.balance += n;\n    }\n}\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/other.rs"), other_body).unwrap();
    dir
}

#[test]
fn rust_cross_module_write_is_reported_by_default_and_ignorable() {
    let write =
        "use crate::account::Account;\n\npub fn reset(a: &mut Account) {\n    a.balance = 0;\n}\n";
    let output = run(&rust_crate("ev-rust-flagged", write));
    assert!(output.contains(FINDING), "{output}");
    assert!(output.contains("other.rs"), "{output}");

    let ignored = "use crate::account::Account;\n\npub fn reset(a: &mut Account) {\n    // kibitzer:ignore encapsulate-variable -- reset is the owner's reset path\n    a.balance = 0;\n}\n";
    let output = run(&rust_crate("ev-rust-ignored", ignored));
    assert!(!output.contains(FINDING), "{output}");

    let idiomatic =
        "use crate::account::Account;\n\npub fn top_up(a: &mut Account) {\n    a.deposit(5);\n}\n";
    let output = run(&rust_crate("ev-rust-idiomatic", idiomatic));
    assert!(!output.contains(FINDING), "{output}");
}
