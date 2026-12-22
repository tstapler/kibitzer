//! `kibitzer check list --language <lang>` lists only that language's checkers plus
//! language-agnostic ones (issue #211).

#[path = "../src/test_dir.rs"]
mod test_dir;

use std::process::Command;
use test_dir::TestDir;

fn list(dir: &std::path::Path, extra: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .current_dir(dir)
        .args(["check", "list"])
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

fn names(stdout: &str) -> Vec<&str> {
    stdout
        .lines()
        .filter(|l| l.contains("(language: "))
        .filter_map(|l| l.split(':').next())
        .collect()
}

#[test]
fn language_rust_hides_other_language_checks_and_keeps_agnostic() {
    let dir = TestDir::new("kibitzer-list-lang-");
    let all = list(&dir, &[]);
    let rust = list(&dir, &["--language", "Rust"]);
    let all_names = names(&all);
    let rust_names = names(&rust);

    assert!(all_names.contains(&"go-file-size"), "{all}");
    assert!(!rust_names.contains(&"go-file-size"), "{rust}");
    assert!(rust_names.contains(&"rust-file-size"), "{rust}");
    assert!(
        rust.lines().any(|l| l.contains("(language: any,")),
        "language-agnostic checks must stay: {rust}"
    );
    assert!(
        rust_names.iter().all(|n| all_names.contains(n)),
        "filter must only remove lines"
    );
    assert!(rust_names.len() < all_names.len());
}
