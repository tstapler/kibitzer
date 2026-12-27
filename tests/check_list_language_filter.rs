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

#[test]
fn language_aliases_match_canonical_names() {
    let dir = TestDir::new("kibitzer-list-lang-alias-");
    for (alias, canonical) in [
        ("ts", "TypeScript"),
        ("js", "JavaScript"),
        ("jsx", "JavaScript"),
        ("py", "Python"),
        ("golang", "Go"),
        ("rs", "Rust"),
    ] {
        assert_eq!(
            list(&dir, &["--language", alias]),
            list(&dir, &["--language", canonical]),
            "alias {alias:?} should behave like {canonical:?}"
        );
    }
}

#[test]
fn unknown_language_is_an_error_listing_valid_names() {
    let dir = TestDir::new("kibitzer-list-lang-unknown-");
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .current_dir(&dir)
        .args(["check", "list", "--language", "foo"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("unknown language \"foo\""), "{stderr}");
    for name in ["Go", "TypeScript", "Python", "Rust"] {
        assert!(stderr.contains(name), "{stderr}");
    }
}

const SECTION: &str = "Language parity coverage";

#[test]
fn parity_section_is_absent_for_no_flag_and_rust() {
    let dir = TestDir::new("kibitzer-list-parity-none-");
    assert!(!list(&dir, &[]).contains(SECTION));
    assert!(!list(&dir, &["--language", "rust"]).contains(SECTION));
}

#[test]
fn parity_section_lists_families_for_each_non_rust_language() {
    let dir = TestDir::new("kibitzer-list-parity-");
    for (arg, label) in [
        ("go", "Go"),
        ("typescript", "TypeScript"),
        ("javascript", "JavaScript"),
        ("python", "Python"),
        ("java", "Java"),
        ("kotlin", "Kotlin"),
    ] {
        let out = list(&dir, &["--language", arg]);
        let header = format!("{SECTION}: {label} ");
        let section: Vec<&str> = out
            .lines()
            .skip_while(|l| !l.starts_with(&header))
            .collect();
        assert!(section.len() > 10, "{arg}: {out}");
        assert!(
            section[1..].iter().all(|l| l.starts_with("  D ")
                || l.starts_with("  O ")
                || l.starts_with("  G ")
                || l.starts_with("  E ")
                || l.starts_with("  N ")),
            "{arg}: {out}"
        );
        assert!(!out.contains("Rust coverage"), "{arg}: {out}");
    }
    assert_eq!(
        list(&dir, &["--language", "ts"]),
        list(&dir, &["--language", "typescript"])
    );
}
