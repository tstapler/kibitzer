//! Pins the exact output (stdout, exit code, resulting config file) of `kibitzer check
//! enable|disable` and `explain` for the Java, Go, Rust and god-class paths, so the registry-driven
//! opt-in table can replace the per-language hard-coding without changing them. Regenerate
//! with `BLESS=1 cargo test --test check_enable_golden` and review the diff.

#![allow(non_snake_case)]

#[path = "../src/test_dir.rs"]
mod test_dir;

use std::process::Command;
use test_dir::TestDir;

const GOLDEN: &str = "tests/golden/check_enable.txt";

fn kibitzer(dir: &TestDir, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn kibitzer");
    let text = format!(
        "{}{}exit={}\n",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
        out.status.code().unwrap_or(-1)
    );
    text.replace(&dir.display().to_string(), "<dir>")
}

fn config(dir: &TestDir) -> String {
    std::fs::read_to_string(dir.join(".kibitzer/inspect.json"))
        .map(|t| format!("--- config\n{t}"))
        .unwrap_or_else(|_| "--- no config\n".to_string())
}

fn repo(files: &[(&str, &str)]) -> TestDir {
    let dir = TestDir::new("kibitzer-enable-golden-");
    for (rel, body) in files {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    dir
}

fn step(out: &mut String, dir: &TestDir, args: &[&str]) {
    out.push_str(&format!("$ kibitzer {}\n", args.join(" ")));
    out.push_str(&kibitzer(dir, args));
    out.push_str(&config(dir));
}

fn sequence(out: &mut String, label: &str, files: &[(&str, &str)], steps: &[&[&str]]) {
    out.push_str(&format!("##### {label}\n"));
    let dir = repo(files);
    for args in steps {
        step(out, &dir, args);
    }
}

const NO_FILES: &[(&str, &str)] = &[];

fn render() -> String {
    let mut out = String::new();
    for name in [
        "java-ignored-error",
        "java-swallowed-interrupt",
        "java-lost-exception-cause",
    ] {
        sequence(
            &mut out,
            name,
            NO_FILES,
            &[
                &["check", "enable", "--dry-run", name],
                &["check", "enable", name],
                &["check", "enable", name],
                &["check", "disable", name],
                &["check", "disable", name],
                &["check", "disable", "--rust", name],
                &["explain", name],
            ],
        );
    }
    sequence(
        &mut out,
        "java predisabled",
        &[(
            ".kibitzer/inspect.json",
            r#"{"zeta":1,"disabled":["java-lost-exception-cause","other"]}"#,
        )],
        &[&["check", "enable", "java-lost-exception-cause"]],
    );
    for name in [
        "import-cycles",
        "duplicate-code-fuzzy",
        "parameter-object",
        "package-size-rust",
        "remove-middle-man",
        "rust-file-size",
        "syntax-rules-go",
    ] {
        sequence(
            &mut out,
            name,
            NO_FILES,
            &[
                &["check", "enable", name],
                &["check", "enable", name],
                &["check", "disable", name],
                &["check", "disable", name],
                &["check", "disable", "--rust", name],
                &["check", "enable", name],
                &["explain", name],
            ],
        );
    }
    for name in ["go-blank-imports", "import-cycels", "zzzzzzzz", "bogus"] {
        sequence(
            &mut out,
            name,
            NO_FILES,
            &[
                &["check", "enable", name],
                &["check", "disable", name],
                &["check", "disable", "--rust", name],
            ],
        );
    }
    for bad in ["// c\n", "[]", "{\"checks\":5}"] {
        let files = [(".kibitzer/inspect.json", bad)];
        for name in ["import-cycles", "java-ignored-error", "god-class"] {
            sequence(
                &mut out,
                &format!("bad config {bad:?} {name}"),
                &files,
                &[&["check", "enable", name], &["check", "disable", name]],
            );
        }
    }
    let repos: [(&str, &[(&str, &str)]); 4] = [
        ("none", NO_FILES),
        ("go", &[("a.go", "package a\n")]),
        ("rust", &[("a.rs", "fn a() {}\n")]),
        (
            "go+rust",
            &[("a.go", "package a\n"), ("a.rs", "fn a() {}\n")],
        ),
    ];
    for (label, files) in repos {
        for name in ["god-class", "god-class-go"] {
            sequence(
                &mut out,
                &format!("{name} {label}"),
                files,
                &[
                    &["check", "enable", name],
                    &["check", "enable", name],
                    &["check", "disable", name],
                    &["check", "disable", name],
                    &["check", "enable", name],
                    &["check", "disable", "--rust", name],
                ],
            );
        }
    }
    let inert = r#"{"checks":[{"name":"god-class"}]}"#;
    let explicit = r#"{"checks":[{"name":"god-class","architecture_checker":"god-class"}]}"#;
    for (label, body) in [("inert", inert), ("explicit", explicit)] {
        sequence(
            &mut out,
            &format!("god-class {label}"),
            &[("a.go", "package a\n"), (".kibitzer/inspect.json", body)],
            &[
                &["check", "enable", "god-class"],
                &["check", "disable", "god-class"],
            ],
        );
    }
    sequence(
        &mut out,
        "god-class after disable",
        &[("a.go", "package a\n")],
        &[
            &["check", "disable", "god-class"],
            &["check", "enable", "god-class"],
            &["check", "disable", "god-class"],
        ],
    );
    sequence(
        &mut out,
        "explain god-class",
        NO_FILES,
        &[
            &["explain", "god-class"],
            &["explain", "java-error-context"],
        ],
    );
    // Non-Rust opt-ins that the registry-driven table newly serves: pinned so the change is visible.
    for name in [
        "split-loop-go",
        "sentinel-return-typescript",
        "sentinel-return-python",
        "test-no-assertion-python",
        "test-no-assertion-kotlin",
        "test-no-assertion-go",
        "go-package-focus",
        "lcom",
        "unreferenced-private-symbol",
        "ai-vocabulary-density",
    ] {
        sequence(
            &mut out,
            &format!("non-rust opt-in {name}"),
            NO_FILES,
            &[
                &["check", "enable", name],
                &["check", "enable", name],
                &["check", "disable", name],
                &["check", "disable", "--rust", name],
                &["explain", name],
            ],
        );
    }
    // The new capability: families and narrowing by `--lang`.
    let go_repo: &[(&str, &str)] = &[("a.go", "package a\n")];
    let lang_cases: &[&[&[&str]]] = &[
        &[
            &["check", "enable", "sentinel-return", "--lang", "python"],
            &["check", "enable", "sentinel-return", "--lang", "typescript"],
            &["check", "enable", "sentinel-return", "--lang", "java"],
            &["check", "enable", "sentinel-return", "--lang", "go"],
            &["check", "disable", "sentinel-return", "--lang", "python"],
            &["check", "disable", "sentinel-return", "--lang", "java"],
            &[
                "check",
                "disable",
                "sentinel-return",
                "--lang",
                "typescript",
            ],
        ],
        &[
            &["check", "enable", "test-no-assertion", "--lang", "kotlin"],
            &["check", "enable", "test-no-assertion", "--lang", "java"],
            &["check", "enable", "ignored-error", "--lang", "java"],
            &["check", "enable", "ignored-error", "--lang", "kotlin"],
            &["check", "enable", "swallowed-interrupt", "--lang", "go"],
            &["check", "enable", "lcom", "--lang", "typescript"],
            &["check", "enable", "sentinel-return"],
        ],
        &[
            &[
                "check",
                "enable",
                "unreferenced-private-symbol",
                "--lang",
                "typescript",
            ],
            &[
                "check",
                "enable",
                "unreferenced-private-symbol",
                "--lang",
                "go",
            ],
            &[
                "check",
                "enable",
                "unreferenced-private-symbol",
                "--lang",
                "go",
            ],
            &[
                "check",
                "disable",
                "unreferenced-private-symbol",
                "--lang",
                "typescript",
            ],
            &[
                "check",
                "disable",
                "unreferenced-private-symbol",
                "--lang",
                "go",
            ],
            &[
                "check",
                "enable",
                "unreferenced-private-symbol",
                "--lang",
                "python",
            ],
        ],
        &[
            &["check", "enable", "god-class", "--lang", "go"],
            &["check", "enable", "god-class", "--lang", "typescript"],
            &["check", "disable", "god-class", "--lang", "go"],
            &["check", "disable", "god-class", "--lang", "go"],
            &["check", "enable", "go-package-focus", "--lang", "go"],
            &["check", "enable", "split-loop-go", "--lang", "go"],
            &["check", "enable", "split-loop-go", "--lang", "java"],
            &["check", "enable", "import-cycles", "--lang", "go"],
            &["check", "enable", "nonsense", "--lang", "go"],
            &[
                "check",
                "enable",
                "duplicate-code-fuzzy",
                "--lang",
                "python",
            ],
            &["check", "disable", "structural", "--lang", "java"],
            &["check", "enable", "syntax-rules", "--lang", "kotlin"],
            &["check", "disable", "syntax-rules", "--lang", "kotlin"],
            &["check", "disable", "file-size", "--lang", "kotlin"],
            &["check", "enable", "split-loop", "--lang", "cobol"],
            &["check", "enable", "split-loop", "--lang", "rust"],
        ],
    ];
    for (i, steps) in lang_cases.iter().enumerate() {
        sequence(&mut out, &format!("lang case {i}"), go_repo, steps);
    }
    sequence(
        &mut out,
        "lang god-class without go files",
        &[("a.rs", "fn main() {}\n")],
        &[&["check", "enable", "god-class", "--lang", "go"]],
    );
    sequence(
        &mut out,
        "lang disable with language-specific siblings",
        NO_FILES,
        &[
            &["check", "disable", "duplicate-code", "--lang", "go"],
            &["check", "disable", "syntax-rules", "--lang", "go"],
            &["check", "disable", "type-switch", "--lang", "go"],
            &["check", "disable", "syntax-rules-go"],
        ],
    );
    out
}

#[test]
fn check_enable_output_should_MatchGolden_When_PathsAreUnchanged() {
    let actual = render();
    if std::env::var_os("BLESS").is_some() {
        std::fs::write(GOLDEN, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(GOLDEN).expect("golden file; run with BLESS=1");
    assert_eq!(actual, expected, "run with BLESS=1 and review the diff");
}
