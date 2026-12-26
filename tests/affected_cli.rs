//! CLI-contract tests for `kibitzer architecture affected`, spawning the real built
//! binary against fixture git repos — matching `hook_contract.rs`/
//! `false_positives_cli.rs`'s convention of testing the actual stdin/stdout/exit-code
//! contract a caller (here, a CI wrapper) relies on, not just the underlying library
//! function.

#[path = "../src/test_dir.rs"]
mod test_dir;

use std::process::Command;
use test_dir::TestDir;

struct TempRepo {
    dir: TestDir,
}

impl TempRepo {
    fn new(name: &str) -> Self {
        let dir = TestDir::new(&format!("kibitzer-affected-cli-{name}-"));
        Self::run(&dir, &["init", "-q", "-b", "main"]);
        Self::run(&dir, &["config", "user.email", "test@example.com"]);
        Self::run(&dir, &["config", "user.name", "test"]);
        // A user-global ignore file must not hide fixture files.
        Self::run(&dir, &["config", "core.excludesFile", "/dev/null"]);
        Self { dir }
    }

    fn run(dir: &std::path::Path, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .current_dir(dir)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }

    fn write(&self, rel: &str, contents: &str) {
        let path = self.dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
    }

    fn commit_all(&self, msg: &str) {
        Self::run(&self.dir, &["add", "-A"]);
        Self::run(&self.dir, &["commit", "-q", "-m", msg]);
    }

    fn head_sha(&self) -> String {
        let output = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(&self.dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    }

    /// Runs `kibitzer architecture affected --path <self> --base <base>` as a real
    /// subprocess, returning (exit_code, stdout, stderr).
    fn run_affected(&self, base: &str) -> (i32, String, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
            .args([
                "architecture",
                "affected",
                "--path",
                self.dir.to_str().unwrap(),
                "--base",
                base,
            ])
            .output()
            .unwrap();
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).to_string(),
            String::from_utf8_lossy(&output.stderr).to_string(),
        )
    }
}

#[test]
fn affected_subcommand_help_lists_path_and_base_flags_and_the_ci_wrapper_guard() {
    let output = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args(["architecture", "affected", "--help"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success());
    assert!(stdout.contains("--base <BASE>"), "got: {stdout}");
    assert!(stdout.contains("--path <PATH>"), "got: {stdout}");
    assert!(stdout.contains("[ -z \"$PKGS\" ]"), "got: {stdout}");
    assert!(stdout.contains("--lang <LANG>"), "got: {stdout}");
    assert!(stdout.contains("ONE sorted list"), "got: {stdout}");
    assert!(stdout.contains("--lang go"), "got: {stdout}");
    assert!(
        stdout.contains("[possible values: auto, go, rust]"),
        "got: {stdout}"
    );
}

#[test]
fn affected_subcommand_without_required_base_flag_exits_nonzero_with_usage_error() {
    let output = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args(["architecture", "affected"])
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).is_empty());
}

#[test]
fn affected_cli_prints_newline_separated_package_list_and_exits_success() {
    let repo = TempRepo::new("list");
    repo.write("go.mod", "module example.com/app\n\ngo 1.21\n");
    repo.write("widget/widget.go", "package widget\n\nfunc W() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();

    repo.write(
        "widget/widget.go",
        "package widget\n\nfunc W() { println(1) }\n",
    );
    repo.commit_all("edit widget");

    let (code, stdout, _stderr) = repo.run_affected(&base);

    assert_eq!(code, 0);
    assert_eq!(stdout, "example.com/app/widget\n");
}

#[test]
fn affected_cli_prints_all_sentinel_to_stdout_and_reason_to_stderr_on_bail_out() {
    let repo = TempRepo::new("bailout");
    repo.write("go.mod", "module example.com/app\n\ngo 1.21\n");
    repo.write("a/a.go", "package a\n\nfunc A() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();

    repo.write("go.mod", "module example.com/app\n\ngo 1.22\n");
    repo.commit_all("bump go.mod");

    let (code, stdout, stderr) = repo.run_affected(&base);

    assert_eq!(code, 0);
    assert_eq!(stdout, "__ALL__\n");
    assert!(stderr.contains("go.mod"), "got: {stderr}");
}

/// Confirms `run_affected`'s `config::find_config` branch (main.rs's `Some((config,
/// root))` arm) actually takes effect end-to-end: `Makefile` isn't one of
/// `default_bail_out_globs`, so this bail-out can only fire if the repo's own
/// `.claude/inspect.json` `affected.extra_bail_out_globs` was loaded and consulted.
#[test]
fn affected_cli_bails_out_on_an_extra_glob_configured_in_claude_inspect_json() {
    let repo = TempRepo::new("extra-glob-config");
    repo.write("go.mod", "module example.com/app\n\ngo 1.21\n");
    repo.write("a/a.go", "package a\n\nfunc A() {}\n");
    repo.write(
        ".claude/inspect.json",
        r#"{"affected": {"extra_bail_out_globs": ["Makefile"]}}"#,
    );
    repo.commit_all("init");
    let base = repo.head_sha();

    repo.write("Makefile", "build:\n\techo hi\n");
    repo.write("a/a.go", "package a\n\nfunc A() { println(1) }\n");
    repo.commit_all("touch Makefile");

    let (code, stdout, stderr) = repo.run_affected(&base);

    assert_eq!(code, 0);
    assert_eq!(stdout, "__ALL__\n");
    assert!(
        stderr.contains("Makefile"),
        "expected the .claude/inspect.json extra_bail_out_globs entry to drive the \
         bail-out, got: {stderr}"
    );
}

#[test]
fn affected_cli_prints_empty_stdout_with_stderr_note_when_nothing_affected() {
    let repo = TempRepo::new("empty");
    repo.write("go.mod", "module example.com/app\n\ngo 1.21\n");
    repo.write("a/a.go", "package a\n\nfunc A() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();

    let (code, stdout, stderr) = repo.run_affected(&base);

    assert_eq!(code, 0);
    assert_eq!(stdout, "");
    assert!(stderr.contains("AFFECTED: 0 packages"), "got: {stderr}");
}

#[test]
fn affected_cli_exits_zero_for_bail_out_and_nonzero_for_an_unresolvable_base_ref() {
    let repo = TempRepo::new("contrast");
    repo.write("go.mod", "module example.com/app\n\ngo 1.21\n");
    repo.write("a/a.go", "package a\n\nfunc A() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("go.mod", "module example.com/app\n\ngo 1.22\n");
    repo.commit_all("bump go.mod");

    let (bail_out_code, bail_out_stdout, _) = repo.run_affected(&base);
    let (err_code, err_stdout, err_stderr) = repo.run_affected("does-not-exist-ref");

    assert_eq!(bail_out_code, 0);
    assert_eq!(bail_out_stdout, "__ALL__\n");
    assert_ne!(err_code, 0);
    assert_eq!(err_stdout, "");
    assert!(
        err_stderr.contains("does-not-exist-ref"),
        "got: {err_stderr}"
    );
}

#[test]
fn affected_cli_exits_nonzero_with_empty_stdout_when_path_is_not_a_git_repository() {
    let dir = TestDir::new("kibitzer-affected-cli-not-a-repo-");

    let output = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args([
            "architecture",
            "affected",
            "--path",
            dir.to_str().unwrap(),
            "--base",
            "main",
        ])
        .output()
        .unwrap();

    std::fs::remove_dir_all(&dir).ok();

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).is_empty());
}

/// The Risk Control section's Consumer Contract note, made concrete: the exact CI
/// shell shape (`PKGS="$(...)"; [ -z "$PKGS" ] && exit 0 || go test $PKGS`) reaches its
/// guard branch for a zero-affected-packages result, rather than silently degrading to
/// an unguarded `go test` with no package argument.
#[test]
fn empty_affected_output_reaches_the_ci_wrapper_guard_branch() {
    let repo = TempRepo::new("guard");
    repo.write("go.mod", "module example.com/app\n\ngo 1.21\n");
    repo.write("a/a.go", "package a\n\nfunc A() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();

    let (_, stdout, _) = repo.run_affected(&base);
    assert_eq!(stdout, "");

    let output = Command::new("sh")
        .args([
            "-c",
            r#"PKGS="$1"; [ -z "$PKGS" ] && echo SKIPPED || echo "go test $PKGS""#,
            "--",
            &stdout,
        ])
        .output()
        .unwrap();

    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "SKIPPED");
}

fn rust_workspace(repo: &TempRepo) {
    repo.write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/core\", \"crates/app\", \"crates/tool\"]\n",
    );
    repo.write(
        "crates/core/Cargo.toml",
        "[package]\nname = \"core-lib\"\nversion = \"0.1.0\"\n",
    );
    repo.write("crates/core/src/lib.rs", "pub fn c() {}\n");
    repo.write(
        "crates/app/Cargo.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ncore-lib = { path = \"../core\" }\n",
    );
    repo.write("crates/app/src/main.rs", "fn main() {}\n");
    repo.write(
        "crates/tool/Cargo.toml",
        "[package]\nname = \"tool\"\nversion = \"0.1.0\"\n",
    );
    repo.write("crates/tool/src/main.rs", "fn main() {}\n");
    repo.commit_all("init");
}

#[test]
fn affected_cli_rust_change_reaches_dependent_crates_but_not_unrelated_ones() {
    let repo = TempRepo::new("rust-closure");
    rust_workspace(&repo);
    let base = repo.head_sha();
    repo.write("crates/core/src/lib.rs", "pub fn c() { let _ = 1; }\n");
    repo.commit_all("edit core");

    let (code, stdout, _) = repo.run_affected(&base);

    assert_eq!(code, 0);
    assert_eq!(stdout, "app\ncore-lib\n");
}

#[test]
fn affected_cli_rust_leaf_change_is_only_that_crate() {
    let repo = TempRepo::new("rust-leaf");
    rust_workspace(&repo);
    let base = repo.head_sha();
    repo.write("crates/app/src/main.rs", "fn main() { let _ = 1; }\n");

    let (code, stdout, _) = repo.run_affected(&base);

    assert_eq!(code, 0);
    assert_eq!(stdout, "app\n");
}

#[test]
fn affected_cli_rust_lockfile_or_workspace_manifest_change_bails_out() {
    let repo = TempRepo::new("rust-bail");
    rust_workspace(&repo);
    let base = repo.head_sha();
    repo.write("Cargo.lock", "# lock\n");
    let (_, stdout, stderr) = repo.run_affected(&base);
    assert_eq!(stdout, "__ALL__\n");
    assert!(stderr.contains("Cargo.lock"), "got: {stderr}");

    let repo = TempRepo::new("rust-bail-ws");
    rust_workspace(&repo);
    let base = repo.head_sha();
    repo.write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/core\", \"crates/app\"]\n",
    );
    let (_, stdout, stderr) = repo.run_affected(&base);
    assert_eq!(stdout, "__ALL__\n");
    assert!(stderr.contains("[workspace]"), "got: {stderr}");
}

#[test]
fn affected_cli_rust_deleted_crate_bails_out_and_doc_change_does_not() {
    let repo = TempRepo::new("rust-delete");
    rust_workspace(&repo);
    repo.write("docs/notes.md", "hi\n");
    repo.commit_all("docs");
    let base = repo.head_sha();
    std::fs::remove_dir_all(repo.dir.join("crates/tool")).unwrap();
    let (_, stdout, _) = repo.run_affected(&base);
    assert_eq!(stdout, "__ALL__\n");

    let repo = TempRepo::new("rust-doc");
    rust_workspace(&repo);
    let base = repo.head_sha();
    repo.write("docs/notes.md", "hi\n");
    let (code, stdout, stderr) = repo.run_affected(&base);
    assert_eq!(code, 0);
    assert_eq!(stdout, "");
    assert!(stderr.contains("AFFECTED: 0 packages"), "got: {stderr}");
}

#[test]
fn affected_cli_rust_deleting_stray_example_outside_any_crate_bails_instead_of_printing_empty() {
    let repo = TempRepo::new("rust-stray-example");
    rust_workspace(&repo);
    repo.write("docs/examples/x.rs", "fn main() {}\n");
    repo.commit_all("stray");
    let base = repo.head_sha();
    std::fs::remove_file(repo.dir.join("docs/examples/x.rs")).unwrap();
    // A `.rs` file no crate owns may be reached through `#[path]`/`[[bin]] path`: `__ALL__`,
    // never an empty set (which a `[ -z "$PKGS" ]` guard would read as "skip the tests").
    let (code, stdout, stderr) = repo.run_affected(&base);
    assert_eq!(code, 0);
    assert_eq!(stdout, "__ALL__\n");
    assert!(stderr.contains("docs/examples/x.rs"), "got: {stderr}");
}

#[test]
fn affected_cli_rust_nested_fixture_crate_seeds_the_enclosing_crate() {
    let repo = TempRepo::new("rust-fixture");
    rust_workspace(&repo);
    repo.write(
        "crates/core/tests/fx/Cargo.toml",
        "[package]\nname = \"fx\"\nversion = \"0.1.0\"\n",
    );
    repo.write("crates/core/tests/fx/src/lib.rs", "pub fn f() {}\n");
    repo.commit_all("fixture");
    let base = repo.head_sha();
    repo.write(
        "crates/core/tests/fx/src/lib.rs",
        "pub fn f() { let _ = 1; }\n",
    );
    let (code, stdout, _) = repo.run_affected(&base);
    assert_eq!(code, 0);
    assert_eq!(stdout, "app\ncore-lib\n");
}

#[test]
fn affected_cli_rust_legacy_cargo_config_bails_out() {
    let repo = TempRepo::new("rust-cargo-config");
    rust_workspace(&repo);
    let base = repo.head_sha();
    repo.write(
        ".cargo/config",
        "[build]\nrustflags = [\"-D\", \"warnings\"]\n",
    );
    let (_, stdout, _) = repo.run_affected(&base);
    assert_eq!(stdout, "__ALL__\n");
}

impl TempRepo {
    fn run_affected_lang(&self, base: &str, lang: &str) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
            .args([
                "architecture",
                "affected",
                "--path",
                self.dir.to_str().unwrap(),
                "--base",
                base,
                "--lang",
                lang,
            ])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout).to_string()
    }
}

#[test]
fn affected_cli_auto_prints_the_union_of_every_detected_language_and_lang_forces_one() {
    let repo = TempRepo::new("union");
    repo.write("go.mod", "module example.com/app\n\ngo 1.21\n");
    repo.write("cmd/m.go", "package main\n\nfunc main() {}\n");
    repo.write(
        "tools/cli/Cargo.toml",
        "[package]\nname = \"cli\"\nversion = \"0.1.0\"\n",
    );
    repo.write("tools/cli/src/lib.rs", "pub fn f() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("cmd/m.go", "package main\n\nfunc main() { println(1) }\n");
    repo.write("tools/cli/src/lib.rs", "pub fn f() { let _ = 1; }\n");
    repo.commit_all("edit both");

    let (code, stdout, _) = repo.run_affected(&base);
    assert_eq!(code, 0);
    assert_eq!(stdout, "cli\nexample.com/app/cmd\n");
    assert_eq!(repo.run_affected_lang(&base, "go"), "example.com/app/cmd\n");
    assert_eq!(repo.run_affected_lang(&base, "rust"), "cli\n");
    assert_eq!(repo.run_affected_lang(&base, "auto"), stdout);
}

#[test]
fn affected_cli_ignores_manifests_under_testdata() {
    let repo = TempRepo::new("testdata");
    repo.write("go.mod", "module example.com/app\n\ngo 1.21\n");
    repo.write("a/a.go", "package a\n");
    repo.write(
        "testdata/fx/Cargo.toml",
        "[package]\nname = \"fx\"\nversion = \"0.1.0\"\n",
    );
    repo.write("testdata/fx/src/lib.rs", "pub fn f() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("testdata/fx/src/lib.rs", "pub fn f() { let _ = 1; }\n");

    let (code, stdout, stderr) = repo.run_affected(&base);
    assert_eq!(code, 0);
    assert_eq!(stdout, "");
    assert!(stderr.contains("AFFECTED: 0 packages"), "got: {stderr}");
}

fn init_go(repo: &TempRepo) {
    repo.write("go.mod", "module example.com/app\n\ngo 1.21\n");
    repo.write("a/a.go", "package a\n\nfunc A() {}\n");
    repo.write("b/b.go", "package b\n\nfunc B() {}\n");
}

fn two_crates(repo: &TempRepo) {
    repo.write("Cargo.toml", "[workspace]\nmembers = [\"a\", \"b\"]\n");
    repo.write(
        "a/Cargo.toml",
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
    );
    repo.write("a/src/lib.rs", "pub fn f() {}\n");
    repo.write(
        "b/Cargo.toml",
        "[package]\nname = \"b\"\nversion = \"0.1.0\"\n",
    );
    repo.write("b/src/lib.rs", "pub fn g() {}\n");
}

#[test]
fn affected_cli_committed_edit_then_working_tree_delete_is_not_empty() {
    let repo = TempRepo::new("edit-then-rm-go");
    init_go(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/a.go", "package a\n\nfunc A() { println(1) }\n");
    repo.commit_all("edit");
    std::fs::remove_file(repo.dir.join("a/a.go")).unwrap();
    let (_, stdout, _) = repo.run_affected(&base);
    assert_eq!(stdout, "__ALL__\n");

    let repo = TempRepo::new("edit-then-rm-rust");
    two_crates(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write(
        "b/Cargo.toml",
        "[package]\nname = \"b\"\nversion = \"0.1.1\"\n",
    );
    repo.commit_all("edit");
    std::fs::remove_dir_all(repo.dir.join("b")).unwrap();
    let (_, stdout, _) = repo.run_affected(&base);
    assert_eq!(stdout, "__ALL__\n");
}

#[cfg(unix)]
#[test]
fn affected_cli_file_replaced_by_a_symlink_is_a_change() {
    let repo = TempRepo::new("symlink-go");
    init_go(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    std::fs::remove_file(repo.dir.join("b/b.go")).unwrap();
    std::os::unix::fs::symlink("../a/a.go", repo.dir.join("b/b.go")).unwrap();
    let (_, stdout, _) = repo.run_affected(&base);
    assert_eq!(stdout, "example.com/app/b\n");

    let repo = TempRepo::new("symlink-rust");
    two_crates(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    std::fs::remove_file(repo.dir.join("a/src/lib.rs")).unwrap();
    std::os::unix::fs::symlink("../../b/src/lib.rs", repo.dir.join("a/src/lib.rs")).unwrap();
    let (_, stdout, _) = repo.run_affected(&base);
    assert_eq!(stdout, "a\n");
}

#[cfg(unix)]
#[test]
fn affected_cli_non_utf8_paths_bail_out() {
    use std::os::unix::ffi::OsStrExt;
    let repo = TempRepo::new("non-utf8-untracked");
    init_go(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    let weird = repo.dir.join(std::ffi::OsStr::from_bytes(b"a/\xff.go"));
    std::fs::write(&weird, "package a\n").unwrap();
    let (_, stdout, stderr) = repo.run_affected(&base);
    assert_eq!(stdout, "__ALL__\n");
    assert!(stderr.contains("not valid UTF-8"), "got: {stderr}");

    let repo = TempRepo::new("non-utf8-modified");
    init_go(&repo);
    let weird = repo.dir.join(std::ffi::OsStr::from_bytes(b"a/\xfe.go"));
    std::fs::write(&weird, "package a\n").unwrap();
    repo.commit_all("init");
    let base = repo.head_sha();
    std::fs::write(&weird, "package a\n\nvar X = 1\n").unwrap();
    let (_, stdout, _) = repo.run_affected(&base);
    assert_eq!(stdout, "__ALL__\n");
}

#[test]
fn affected_cli_rust_patch_target_is_a_crate_and_reaches_its_dependents() {
    for (name, root, b_extra) in [
        (
            "root-patch",
            "[workspace]\nmembers = [\"b\"]\n[patch.crates-io]\na = { path = \"a\" }\n",
            "",
        ),
        (
            "own-patch",
            "[package]\nname = \"b\"\nversion = \"0.1.0\"\n[dependencies]\na = \"0.1\"\n[patch.crates-io]\na = { path = \"a\" }\n",
            "",
        ),
    ] {
        let repo = TempRepo::new(name);
        repo.write("Cargo.toml", root);
        repo.write(
            "a/Cargo.toml",
            "[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
        );
        repo.write("a/src/lib.rs", "pub fn f() {}\n");
        if name == "root-patch" {
            repo.write(
                "b/Cargo.toml",
                &format!("[package]\nname = \"b\"\nversion = \"0.1.0\"\n[dependencies]\na = \"0.1\"\n{b_extra}"),
            );
            repo.write("b/src/lib.rs", "pub fn g() {}\n");
        } else {
            repo.write("src/lib.rs", "pub fn g() {}\n");
        }
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write("a/src/lib.rs", "pub fn f() { let _ = 1; }\n");
        let (_, stdout, _) = repo.run_affected(&base);
        assert_eq!(stdout, "a\nb\n", "{name}");
    }
}

#[test]
fn affected_cli_rust_unparsable_name_clippy_config_and_unowned_source_never_print_empty() {
    let repo = TempRepo::new("unnamed-crate");
    repo.write("Cargo.toml", "[workspace]\nmembers = [\"a\", \"b\"]\n");
    repo.write("a/Cargo.toml", "[package]\nname.workspace = true\n");
    repo.write("a/src/lib.rs", "pub fn f() {}\n");
    repo.write(
        "b/Cargo.toml",
        "[package]\nname = \"b\"\nversion = \"0.1.0\"\n[dependencies]\na = { path = \"../a\" }\n",
    );
    repo.write("b/src/lib.rs", "pub fn g() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/src/lib.rs", "pub fn f() { let _ = 1; }\n");
    let (_, stdout, stderr) = repo.run_affected(&base);
    assert_eq!(stdout, "__ALL__\n");
    assert!(stderr.contains("a/Cargo.toml"), "got: {stderr}");

    let repo = TempRepo::new("dotted-name");
    repo.write("Cargo.toml", "[workspace]\nmembers = [\"a\", \"b\"]\n");
    repo.write(
        "a/Cargo.toml",
        "package.name = \"a\"\npackage.version = \"0.1.0\"\n",
    );
    repo.write("a/src/lib.rs", "pub fn f() {}\n");
    repo.write(
        "b/Cargo.toml",
        "[package]\nname = \"b\"\nversion = \"0.1.0\"\n[dependencies]\na = { path = \"../a\" }\n",
    );
    repo.write("b/src/lib.rs", "pub fn g() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/src/lib.rs", "pub fn f() { let _ = 1; }\n");
    let (_, stdout, _) = repo.run_affected(&base);
    assert_eq!(stdout, "a\nb\n");

    for (path, text) in [
        ("clippy.toml", "msrv = \"1.70\"\n"),
        ("rustfmt.toml", "edition = \"2021\"\n"),
        ("shared/common.rs", "pub fn c() {}\n"),
    ] {
        let repo = TempRepo::new("tool-config");
        two_crates(&repo);
        repo.write(path, "old\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write(path, text);
        let (_, stdout, _) = repo.run_affected(&base);
        assert_eq!(stdout, "__ALL__\n", "{path}");
    }
}

#[test]
fn affected_cli_gopath_go_change_beside_a_cargo_manifest_is_not_empty_or_a_crate() {
    for (name, cargo) in [
        ("root", "Cargo.toml"),
        ("nested", "contrib/tool/Cargo.toml"),
    ] {
        let repo = TempRepo::new(&format!("gopath-{name}"));
        repo.write(cargo, "[package]\nname = \"rr\"\nversion = \"0.1.0\"\n");
        let src = std::path::Path::new(cargo)
            .parent()
            .unwrap()
            .join("src/main.rs");
        repo.write(src.to_str().unwrap(), "fn main() {}\n");
        repo.write("pkg/a/a.go", "package a\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write("pkg/a/a.go", "package a\n\nvar X = 1\n");
        let (_, stdout, _) = repo.run_affected(&base);
        assert!(stdout.lines().any(|l| l == "pkg/a"), "{name}: {stdout}");
    }
}

#[test]
fn affected_cli_forced_rust_without_a_crate_still_applies_the_rust_globs() {
    let repo = TempRepo::new("rust-forced-no-crate");
    init_go(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("Cargo.lock", "# lock\n");
    assert_eq!(repo.run_affected_lang(&base, "rust"), "__ALL__\n");
    // Without `--lang rust` a Cargo.lock in a Go-only repo is irrelevant.
    assert_eq!(repo.run_affected_lang(&base, "go"), "");
}

#[test]
fn affected_cli_whitespace_only_retouch_of_a_go_package_line_does_not_bail() {
    let repo = TempRepo::new("crlf-package");
    init_go(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/a.go", "package a \r\n\r\nfunc A() {}\r\n");
    let (_, stdout, _) = repo.run_affected(&base);
    assert_eq!(stdout, "example.com/app/a\n");
}

impl TempRepo {
    /// Like [`TempRepo::run_affected`] with extra environment variables set on the process.
    fn run_affected_env(&self, base: &str, lang: &str, env: &[(&str, &str)]) -> (i32, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
            .args([
                "architecture",
                "affected",
                "--path",
                self.dir.to_str().unwrap(),
                "--base",
                base,
                "--lang",
                lang,
            ])
            .envs(env.iter().copied())
            .output()
            .unwrap();
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).to_string(),
        )
    }
}

fn go_chain(repo: &TempRepo) {
    repo.write("go.mod", "module ex.com/m\n\ngo 1.20\n");
    repo.write("a/a.go", "package a\n\nfunc A() {}\n");
    repo.write(
        "b/b.go",
        "package b\n\nimport \"ex.com/m/a\"\n\nfunc B() { a.A() }\n",
    );
    repo.write(
        "c/c.go",
        "package c\n\nimport \"ex.com/m/b\"\n\nfunc C() { b.B() }\n",
    );
    repo.write(
        "cmd/x/x.go",
        "package main\n\nimport \"ex.com/m/c\"\n\nfunc main() { c.C() }\n",
    );
}

#[test]
fn affected_cli_pathspec_mode_env_vars_do_not_narrow_the_go_listing() {
    let repo = TempRepo::new("pathspec-env");
    go_chain(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/a.go", "package a\n\nfunc A() { _ = 1 }\n");
    let want = "ex.com/m/a\nex.com/m/b\nex.com/m/c\nex.com/m/cmd/x\n";
    for var in [
        "GIT_LITERAL_PATHSPECS",
        "GIT_GLOB_PATHSPECS",
        "GIT_NOGLOB_PATHSPECS",
        "GIT_ICASE_PATHSPECS",
    ] {
        let (code, stdout) = repo.run_affected_env(&base, "go", &[(var, "1")]);
        assert_eq!((code, stdout.as_str()), (0, want), "{var}");
    }
}

#[test]
fn affected_cli_repo_redirecting_env_vars_do_not_point_it_at_another_repo() {
    let repo = TempRepo::new("redirect-env");
    go_chain(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/a.go", "package a\n\nfunc A() { _ = 1 }\n");
    let decoy = TestDir::new("kibitzer-affected-cli-decoy-");
    TempRepo::run(&decoy, &["init", "-q", "-b", "main"]);
    let decoy_git = decoy.join(".git");
    let (code, stdout) = repo.run_affected_env(
        &base,
        "go",
        &[
            ("GIT_DIR", decoy_git.to_str().unwrap()),
            ("GIT_WORK_TREE", decoy.to_str().unwrap()),
        ],
    );
    assert_eq!(code, 0);
    assert_eq!(
        stdout,
        "ex.com/m/a\nex.com/m/b\nex.com/m/c\nex.com/m/cmd/x\n"
    );
}

#[test]
fn affected_cli_a_diff_attribute_on_rust_sources_does_not_hide_an_include_str_reference() {
    let repo = TempRepo::new("gitattributes-rs");
    repo.write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"a\", \"b\", \"c\"]\n",
    );
    repo.write(
        "a/Cargo.toml",
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
    );
    repo.write(
        "b/Cargo.toml",
        "[package]\nname = \"b\"\nversion = \"0.1.0\"\n\n[dependencies]\na = { path = \"../a\" }\n",
    );
    repo.write(
        "c/Cargo.toml",
        "[package]\nname = \"c\"\nversion = \"0.1.0\"\n\n[dependencies]\nb = { path = \"../b\" }\n",
    );
    repo.write("a/src/lib.rs", "pub fn f() {}\n");
    repo.write("b/src/lib.rs", "pub fn g() {}\n");
    repo.write("c/src/lib.rs", "pub fn h() {}\n");
    repo.write(
        "a/src/deep/inner.rs",
        "pub const X: &str = include_str!(\"../../../shared/x.txt\");\n",
    );
    repo.write("shared/x.txt", "x\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("shared/x.txt", "y\n");
    for attrs in ["*.rs -diff\n", "*.rs binary\n", "*.rs -text -diff\n"] {
        repo.write(".gitattributes", attrs);
        let (code, stdout) = repo.run_affected_env(&base, "rust", &[]);
        assert_eq!((code, stdout.as_str()), (0, "a\nb\nc\n"), "{attrs:?}");
    }
}

#[test]
fn affected_cli_external_test_package_imports_reach_the_directory_it_tests() {
    let repo = TempRepo::new("xtest");
    repo.write("go.mod", "module ex.com/r\n\ngo 1.20\n");
    repo.write("a/a.go", "package a\n\nfunc A() {}\n");
    repo.write("b/b.go", "package b\n");
    repo.write(
        "b/b_test.go",
        "package b_test\n\nimport \"ex.com/r/a\"\n\nfunc T() { a.A() }\n",
    );
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/a.go", "package a\n\nfunc A() { _ = 1 }\n");
    let (code, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!((code, stdout.as_str()), (0, "ex.com/r/a\nex.com/r/b\n"));
}

#[test]
fn affected_cli_package_clause_change_in_a_path_with_a_space_or_non_ascii_name_bails_out() {
    for rel in ["a b/z.go", "\u{fc}n\u{ef}/u.go"] {
        let repo = TempRepo::new("clause-odd");
        repo.write("go.mod", "module ex.com/q\n\ngo 1.20\n");
        repo.write(rel, "package z\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write(rel, "package y\n");
        let (code, stdout) = repo.run_affected_env(&base, "go", &[]);
        assert_eq!((code, stdout.as_str()), (0, "__ALL__\n"), "{rel}");
    }
}

#[test]
fn affected_cli_sparse_checkout_that_drops_importers_bails_out() {
    let repo = TempRepo::new("sparse");
    go_chain(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/a.go", "package a\n\nfunc A() { _ = 1 }\n");
    repo.commit_all("edit");
    TempRepo::run(&repo.dir, &["sparse-checkout", "init", "--cone"]);
    TempRepo::run(&repo.dir, &["sparse-checkout", "set", "a"]);
    let (code, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!((code, stdout.as_str()), (0, "__ALL__\n"));
}

#[test]
fn affected_cli_testdata_edit_is_never_empty_when_a_package_owns_it() {
    let repo = TempRepo::new("testdata");
    go_chain(&repo);
    repo.write("a/testdata/golden.txt", "1\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/testdata/golden.txt", "2\n");
    let (code, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!(code, 0);
    assert_eq!(
        stdout,
        "ex.com/m/a\nex.com/m/b\nex.com/m/c\nex.com/m/cmd/x\n"
    );
}

fn abc_workspace(repo: &TempRepo) {
    repo.write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"a\", \"b\", \"c\"]\n",
    );
    repo.write(
        "a/Cargo.toml",
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
    );
    repo.write(
        "b/Cargo.toml",
        "[package]\nname = \"b\"\nversion = \"0.1.0\"\n\n[dependencies]\na = { path = \"../a\" }\n",
    );
    repo.write(
        "c/Cargo.toml",
        "[package]\nname = \"c\"\nversion = \"0.1.0\"\n\n[dependencies]\nb = { path = \"../b\" }\n",
    );
    for krate in ["a", "b", "c"] {
        repo.write(&format!("{krate}/src/lib.rs"), "pub fn f() {}\n");
    }
    repo.write("shared/d.txt", "1\n");
}

/// Runs `abc_workspace` with `src` at `a/<rel>`, edits `shared/d.txt` and returns the output.
fn abc_with_reference(name: &str, rel: &str, src: &str, tracked: bool) -> String {
    let repo = TempRepo::new(name);
    abc_workspace(&repo);
    if tracked {
        repo.write(rel, src);
    }
    repo.commit_all("init");
    let base = repo.head_sha();
    if !tracked {
        repo.write(rel, src);
    }
    repo.write("shared/d.txt", "2\n");
    repo.run_affected_env(&base, "rust", &[]).1
}

#[test]
fn affected_cli_include_and_path_spellings_all_reach_the_referencing_crate() {
    let cases = [
        (
            "ws-bang",
            "a/src/deep/inner.rs",
            "const D: &str = include_str ! (\"../../../shared/d.txt\");\n",
        ),
        (
            "split-lines",
            "a/src/deep/inner.rs",
            "const D: &str = include_str\n    !\n    (\"../../../shared/d.txt\");\n",
        ),
        (
            "comment",
            "a/src/deep/inner.rs",
            "const D: &str = include_str /* c */ !(\"../../../shared/d.txt\");\n",
        ),
        (
            "raw",
            "a/src/deep/inner.rs",
            "const D: &str = include_str!(r#\"../../../shared/d.txt\"#);\n",
        ),
        (
            "cargo-dir-double-dotdot",
            "a/src/deep/inner.rs",
            "const D: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/..\", \"/../shared/d.txt\"));\n",
        ),
        (
            "cargo-dir-from-crate-root",
            "a/src/deep/inner.rs",
            "const D: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../shared/d.txt\"));\n",
        ),
        (
            "include-bytes",
            "a/src/deep/inner.rs",
            "const D: &[u8] = include_bytes!(\"../../../shared/d.txt\");\n",
        ),
        (
            "raw-ident-path",
            "a/src/m.rs",
            "#[r#path = \"../../shared/d.txt\"]\nmod m;\n",
        ),
        (
            "cfg-attr-opaque",
            "a/src/m.rs",
            "macro_rules! m { ($p:literal) => { #[cfg_attr(unix, path = $p)] mod x; } }\n",
        ),
        (
            "inline-mod-path",
            "a/src/m.rs",
            "mod x {\n    #[path = \"../../../shared/d.txt\"]\n    mod m;\n}\n",
        ),
        (
            "char-literal-escapes",
            "a/src/deep/inner.rs",
            "fn q(c: char) -> bool { matches!(c, '\\''|'\"') }\nconst L: [char; 2] = ['\\'', '\"'];\npub const D:&str=include_str!(\"../../../shared/d.txt\");\n",
        ),
        (
            "macro-param",
            "a/src/m.rs",
            "macro_rules! inc { ($p:literal) => { include_str!($p) } }\nconst D: &str = inc!(\"../../shared/d.txt\");\n",
        ),
        (
            "escape-continuation",
            "a/src/deep/inner.rs",
            "const D: &str = include_str!(\"../../../shared\\\n    /d.txt\");\n",
        ),
        (
            "unicode-escape",
            "a/src/deep/inner.rs",
            "const D: &str = include_str!(\"../../../shared/\\u{64}.txt\");\n",
        ),
    ];
    for (name, rel, src) in cases {
        let got = abc_with_reference(&format!("inc-{name}"), rel, src, true);
        assert_eq!(got, "a\nb\nc\n", "{name}");
    }
}

#[test]
fn affected_cli_an_untracked_source_still_counts_as_a_reference() {
    let got = abc_with_reference(
        "inc-untracked",
        "a/src/deep/inner.rs",
        "const D: &str = include_str!(\"../../../shared/d.txt\");\n",
        false,
    );
    assert_eq!(got, "a\nb\nc\n");
}

#[test]
fn affected_cli_a_path_attribute_to_another_directory_reaches_the_owning_crate() {
    for (name, attr) in [
        ("plain", "#[path = \"../../shared/d.txt\"]\nmod m;\n"),
        ("raw", "#[path = r\"../../shared/d.txt\"]\nmod m;\n"),
        ("newline", "#[path =\n \"../../shared/d.txt\"]\nmod m;\n"),
        (
            "comment",
            "#[path /* c */ = \"../../shared/d.txt\"]\nmod m;\n",
        ),
    ] {
        let got = abc_with_reference(&format!("path-{name}"), "a/src/m.rs", attr, true);
        assert_eq!(got, "a\nb\nc\n", "{name}");
    }
}

#[test]
fn affected_cli_color_always_git_config_does_not_hide_a_reference() {
    let repo = TempRepo::new("color-always");
    abc_workspace(&repo);
    repo.write(
        "a/src/deep/inner.rs",
        "const D: &str = include_str!(\"../../../shared/d.txt\");\n",
    );
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("shared/d.txt", "2\n");
    let envs = [
        ("GIT_CONFIG_COUNT", "2"),
        ("GIT_CONFIG_KEY_0", "color.ui"),
        ("GIT_CONFIG_VALUE_0", "always"),
        ("GIT_CONFIG_KEY_1", "color.grep"),
        ("GIT_CONFIG_VALUE_1", "always"),
        ("GIT_PAGER_IN_USE", "1"),
    ];
    let (code, stdout) = repo.run_affected_env(&base, "rust", &envs);
    assert_eq!((code, stdout.as_str()), (0, "a\nb\nc\n"));
}

#[test]
fn affected_cli_sparse_checkout_without_a_manifest_in_the_tree_bails_out() {
    let repo = TempRepo::new("sparse-notoml");
    abc_workspace(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/src/lib.rs", "pub fn f() { let _ = 1; }\n");
    repo.commit_all("edit");
    TempRepo::run(&repo.dir, &["sparse-checkout", "init", "--cone"]);
    TempRepo::run(&repo.dir, &["sparse-checkout", "set", "a"]);
    let (code, stdout) = repo.run_affected_env(&base, "rust", &[]);
    assert_eq!((code, stdout.as_str()), (0, "__ALL__\n"));
}

#[test]
fn affected_cli_root_testdata_edit_names_the_root_package() {
    let repo = TempRepo::new("testdata-root");
    repo.write("go.mod", "module ex.com/m\n\ngo 1.20\n");
    repo.write("m.go", "package m\n");
    repo.write("testdata/g.txt", "1\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("testdata/g.txt", "2\n");
    let (code, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!((code, stdout.as_str()), (0, "ex.com/m\n"));
}

#[test]
fn affected_cli_a_go_module_only_under_testdata_is_not_an_empty_set() {
    let repo = TempRepo::new("testdata-only-module");
    repo.write("testdata/m/go.mod", "module fx\n\ngo 1.20\n");
    repo.write("testdata/m/m.go", "package m\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("testdata/m/m.go", "package m\n\nvar V = 1\n");
    for lang in ["auto", "go"] {
        let (code, stdout) = repo.run_affected_env(&base, lang, &[]);
        assert_eq!((code, stdout.as_str()), (0, "__ALL__\n"), "{lang}");
    }
}

#[test]
fn affected_cli_gitmodules_only_edit_and_untracked_nested_repo_bail_out() {
    let repo = TempRepo::new("submodule-shapes");
    go_chain(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write(".gitmodules", "# nothing\n");
    let (_, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!(stdout, "__ALL__\n", ".gitmodules");

    let repo = TempRepo::new("nested-repo");
    go_chain(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    let nested = repo.dir.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    TempRepo::run(&nested, &["init", "-q", "-b", "main"]);
    repo.write("nested/x.txt", "x\n");
    let (_, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!(stdout, "__ALL__\n", "nested repository");
}

#[test]
fn affected_cli_a_corrupt_index_prints_all_not_nothing() {
    let repo = TempRepo::new("corrupt-index");
    go_chain(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/a.go", "package a\n\nfunc A() { _ = 1 }\n");
    std::fs::write(repo.dir.join(".git/index"), b"not an index").unwrap();
    let (code, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!((code, stdout.as_str()), (0, "__ALL__\n"));
}

/// A `git` first on `PATH` that exits 3 when any argument equals `fail_on`, else runs the real one.
fn git_shim(fail_on: &str) -> (TestDir, String) {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = TestDir::new("kibitzer-affected-cli-shim-");
    let path = dir.join("git");
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\nfor a in \"$@\"; do [ \"$a\" = \"{fail_on}\" ] && exit 3; done\nPATH=\"$KIB_REAL_PATH\" exec git \"$@\"\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let real = std::env::var("PATH").unwrap();
    let shimmed = format!("{}:{real}", dir.display());
    (dir, shimmed)
}

#[test]
fn affected_cli_a_failing_git_call_after_the_base_resolves_prints_all() {
    for fail_on in ["-U0", "--raw"] {
        let repo = TempRepo::new("git-fails");
        go_chain(&repo);
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write("a/a.go", "package a\n\nfunc A() { _ = 1 }\n");
        let (_shim, path) = git_shim(fail_on);
        let real = std::env::var("PATH").unwrap();
        let (code, stdout) = repo.run_affected_env(
            &base,
            "go",
            &[("PATH", path.as_str()), ("KIB_REAL_PATH", real.as_str())],
        );
        assert_eq!((code, stdout.as_str()), (0, "__ALL__\n"), "{fail_on}");
    }
}

#[test]
fn affected_cli_a_hung_git_is_cut_off_instead_of_hanging() {
    let repo = TempRepo::new("git-hangs");
    go_chain(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    let dir = TestDir::new("kibitzer-affected-cli-hang-");
    let shim = dir.join("git");
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::write(&shim, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    let started = std::time::Instant::now();
    let (code, stdout) = repo.run_affected_env(
        &base,
        "go",
        &[("PATH", path.as_str()), ("KIBITZER_GIT_TIMEOUT_SECS", "1")],
    );
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
    assert_ne!(code, 0);
    assert_eq!(stdout, "");
}

#[test]
fn affected_cli_a_diff_external_driver_does_not_change_the_answer() {
    use std::os::unix::fs::PermissionsExt as _;
    let driver_dir = TestDir::new("kibitzer-affected-cli-extdiff-");
    let driver = driver_dir.join("drv");
    std::fs::write(&driver, "#!/bin/sh\necho garbage\n").unwrap();
    std::fs::set_permissions(&driver, std::fs::Permissions::from_mode(0o755)).unwrap();
    let repo = TempRepo::new("extdiff");
    go_chain(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    TempRepo::run(
        &repo.dir,
        &["config", "diff.external", driver.to_str().unwrap()],
    );
    repo.write("a/a.go", "package b\n\nfunc A() {}\n");
    let (_, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!(stdout, "__ALL__\n");
}

#[test]
fn affected_cli_a_binary_attribute_on_go_files_does_not_hide_a_clause_change() {
    let repo = TempRepo::new("go-binary-attr");
    go_chain(&repo);
    repo.write(".gitattributes", "*.go -diff\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("a/a.go", "package z\n\nfunc A() {}\n");
    let (_, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!(stdout, "__ALL__\n");
}

#[test]
fn affected_cli_an_empty_base_is_a_clear_error() {
    let repo = TempRepo::new("empty-base");
    go_chain(&repo);
    repo.commit_all("init");
    let (code, stdout) = repo.run_affected_env("", "go", &[]);
    assert_ne!(code, 0);
    assert_eq!(stdout, "");
}

#[test]
fn affected_cli_a_changed_go_work_comment_bails_out() {
    let repo = TempRepo::new("go-work");
    go_chain(&repo);
    repo.write("go.work", "go 1.20\n\nuse .\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("go.work", "go 1.20\n\nuse .\n// c\n");
    let (_, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!(stdout, "__ALL__\n");
}

fn nested_crate_workspace(repo: &TempRepo) {
    repo.write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"a\", \"a/inner\"]\n",
    );
    repo.write(
        "a/Cargo.toml",
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
    );
    repo.write(
        "a/inner/Cargo.toml",
        "[package]\nname = \"inner\"\nversion = \"0.1.0\"\n",
    );
    repo.write("a/src/lib.rs", "pub fn f() {}\n");
    repo.write("a/inner/src/lib.rs", "pub fn g() {}\n");
    repo.write("a/inner/src/x.rs", "pub fn x() {}\n");
    repo.write("a/inner/d.txt", "1\n");
}

#[test]
fn affected_cli_a_crate_reading_a_file_of_its_nested_crate_is_affected() {
    for (name, file, src, edit) in [
        (
            "no-dotdot",
            "a/m.rs",
            "const D: &str = include_str!(\"inner/d.txt\");\n",
            "a/inner/d.txt",
        ),
        (
            "path",
            "a/src/m.rs",
            "#[path = \"../inner/src/x.rs\"]\nmod x;\n",
            "a/inner/src/x.rs",
        ),
        (
            "include",
            "a/src/m.rs",
            "const D: &str = include_str!(\"../inner/d.txt\");\n",
            "a/inner/d.txt",
        ),
    ] {
        let repo = TempRepo::new(&format!("nested-{name}"));
        nested_crate_workspace(&repo);
        repo.write(file, src);
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write(edit, "changed\n");
        let (code, stdout) = repo.run_affected_env(&base, "rust", &[]);
        assert_eq!((code, stdout.as_str()), (0, "a\ninner\n"), "{name}");
    }
}

/// Switches `repo` to a non-cone sparse checkout that leaves out exactly `excluded`.
fn sparse_excluding(repo: &TempRepo, excluded: &str) {
    TempRepo::run(&repo.dir, &["sparse-checkout", "init", "--no-cone"]);
    TempRepo::run(
        &repo.dir,
        &[
            "sparse-checkout",
            "set",
            "--no-cone",
            "/*",
            &format!("!/{excluded}"),
        ],
    );
    assert!(
        !repo.dir.join(excluded).exists(),
        "{excluded} still on disk"
    );
}

#[test]
fn affected_cli_a_sparse_checkout_missing_only_one_manifest_or_source_bails_out() {
    for (name, excluded, lang) in [
        ("toml", "Cargo.toml", "rust"),
        ("rs", "b/src/lib.rs", "rust"),
        ("mod", "go.mod", "go"),
        ("work", "go.work", "go"),
        ("go", "cmd/x/x.go", "go"),
    ] {
        let repo = TempRepo::new(&format!("sparse-one-{name}"));
        if lang == "rust" {
            abc_workspace(&repo);
        } else {
            go_chain(&repo);
            repo.write("go.work", "go 1.20\n\nuse .\n");
        }
        repo.commit_all("init");
        let base = repo.head_sha();
        let edited = if lang == "rust" {
            "a/src/lib.rs"
        } else {
            "a/a.go"
        };
        repo.write(edited, "// changed\n");
        repo.commit_all("edit");
        sparse_excluding(&repo, excluded);
        let (code, stdout) = repo.run_affected_env(&base, lang, &[]);
        assert_eq!((code, stdout.as_str()), (0, "__ALL__\n"), "{name}");
    }
}

#[test]
fn affected_cli_a_gitlink_added_or_removed_without_gitmodules_bails_out() {
    let repo = TempRepo::new("gitlink");
    go_chain(&repo);
    repo.commit_all("init");
    let before = repo.head_sha();
    TempRepo::run(
        &repo.dir,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            "160000,1111111111111111111111111111111111111111,vendored-sub",
        ],
    );
    TempRepo::run(&repo.dir, &["commit", "-q", "-m", "add gitlink"]);
    let (_, stdout) = repo.run_affected_env(&before, "go", &[]);
    assert_eq!(stdout, "__ALL__\n", "new gitlink");
    let with_link = repo.head_sha();
    TempRepo::run(&repo.dir, &["rm", "-q", "--cached", "vendored-sub"]);
    TempRepo::run(&repo.dir, &["commit", "-q", "-m", "drop gitlink"]);
    let (_, stdout) = repo.run_affected_env(&with_link, "go", &[]);
    assert_eq!(stdout, "__ALL__\n", "removed gitlink");
}

#[test]
fn affected_cli_go_work_only_repo_and_fixture_dirs() {
    // Go detected from a `go.work` alone.
    let repo = TempRepo::new("gowork-only");
    repo.write("go.work", "go 1.20\n\nuse ./m\n");
    repo.write("m/go.mod", "module ex.com/w\n\ngo 1.20\n");
    repo.write("m/m.go", "package m\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("m/m.go", "package m\n\nvar V = 1\n");
    let (code, stdout) = repo.run_affected_env(&base, "auto", &[]);
    assert_eq!((code, stdout.as_str()), (0, "ex.com/w\n"));

    // A `go.mod` under `target/` and Go under `node_modules/` are never the repo's own.
    let repo = TempRepo::new("go-skip-dirs");
    go_chain(&repo);
    repo.write("target/x/go.mod", "module ex.com/ghost\n\ngo 1.20\n");
    repo.write("node_modules/p/p.go", "package p\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("target/x/go.mod", "module ex.com/ghost2\n\ngo 1.20\n");
    let (code, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!((code, stdout.as_str()), (0, ""), "target/x/go.mod");
    repo.commit_all("edit");
    let base = repo.head_sha();
    repo.write("node_modules/p/p.go", "package p\n\nvar V = 1\n");
    let (code, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!((code, stdout.as_str()), (0, ""), "node_modules/p/p.go");
}

#[test]
fn affected_cli_vendored_go_edit_bails_out() {
    let repo = TempRepo::new("vendor-edit");
    go_chain(&repo);
    repo.write("vendor/dep/dep.go", "package dep\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("vendor/dep/dep.go", "package dep\n\nvar V = 1\n");
    let (code, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_eq!((code, stdout.as_str()), (0, "__ALL__\n"));
}

#[test]
fn affected_cli_a_base_that_looks_like_a_git_option_is_rejected_without_side_effects() {
    let repo = TempRepo::new("option-base");
    go_chain(&repo);
    repo.commit_all("init");
    let out = TestDir::new("kibitzer-affected-cli-optbase-");
    let target = out.join("created");
    let base = format!("--output={}", target.display());
    let (code, stdout) = repo.run_affected_env(&base, "go", &[]);
    assert_ne!(code, 0);
    assert_eq!(stdout, "");
    assert!(!target.exists());
    assert!(
        !std::fs::read_dir(&out).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("HEAD")),
        "a stray `...HEAD` file was created"
    );
}

#[test]
fn affected_cli_a_non_numeric_git_timeout_is_an_error_not_a_default() {
    let repo = TempRepo::new("bad-timeout");
    go_chain(&repo);
    repo.commit_all("init");
    let base = repo.head_sha();
    let (code, stdout) =
        repo.run_affected_env(&base, "go", &[("KIBITZER_GIT_TIMEOUT_SECS", "soon")]);
    assert_ne!(code, 0);
    assert_eq!(stdout, "");
}

#[test]
fn affected_cli_children_of_a_path_loaded_file_belong_to_the_loading_crate() {
    let repo = TempRepo::new("path-loaded-children");
    repo.write("Cargo.toml", "[workspace]\nmembers = [\"a\", \"b\"]\n");
    repo.write(
        "a/Cargo.toml",
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\n",
    );
    repo.write(
        "b/Cargo.toml",
        "[package]\nname = \"b\"\nversion = \"0.1.0\"\n",
    );
    repo.write(
        "a/src/lib.rs",
        "#[path = \"../../b/src/foo.rs\"]\nmod foo;\n",
    );
    repo.write("b/src/lib.rs", "pub fn f() {}\n");
    repo.write("b/src/foo.rs", "mod bar;\n");
    repo.write("b/src/bar.rs", "pub fn g() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("b/src/bar.rs", "pub fn g() { let _ = 1; }\n");
    let (code, stdout) = repo.run_affected_env(&base, "rust", &[]);
    assert_eq!((code, stdout.as_str()), (0, "a\nb\n"));
}

#[test]
fn affected_cli_a_commit_message_search_base_resolves() {
    let repo = TempRepo::new("base-search");
    go_chain(&repo);
    repo.commit_all("anchor-commit-xyzzy");
    repo.write("a/a.go", "package a\n\nfunc A() { _ = 1 }\n");
    let (code, stdout) = repo.run_affected_env(":/anchor-commit-xyzzy", "go", &[]);
    assert_eq!(
        (code, stdout.as_str()),
        (0, "ex.com/m/a\nex.com/m/b\nex.com/m/c\nex.com/m/cmd/x\n")
    );
}

fn independent_members(repo: &TempRepo, members: &[&str]) {
    let list = members
        .iter()
        .map(|m| format!("\"{m}\""))
        .collect::<Vec<_>>()
        .join(", ");
    repo.write("Cargo.toml", &format!("[workspace]\nmembers = [{list}]\n"));
    for m in members {
        repo.write(
            &format!("{m}/Cargo.toml"),
            &format!("[package]\nname = \"{m}\"\nversion = \"0.1.0\"\n"),
        );
        repo.write(&format!("{m}/src/lib.rs"), "pub fn f() {}\n");
    }
}

#[test]
fn affected_cli_a_path_loaded_file_does_not_own_its_directory_siblings() {
    let repo = TempRepo::new("path-loaded-siblings");
    independent_members(&repo, &["a", "b", "c"]);
    repo.write(
        "a/src/lib.rs",
        "#[path = \"../../common.rs\"]\nmod common;\n",
    );
    repo.write("common.rs", "pub fn c() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    repo.write("c/src/lib.rs", "pub fn f() { let _ = 1; }\n");
    let (code, stdout) = repo.run_affected_env(&base, "rust", &[]);
    assert_eq!((code, stdout.as_str()), (0, "c\n"));
}

#[test]
fn affected_cli_a_path_loaded_file_owns_only_its_declared_children() {
    let repo = TempRepo::new("path-loaded-children-only");
    independent_members(&repo, &["a", "b"]);
    repo.write("a/src/lib.rs", "#[path = \"../../b/foo.rs\"]\nmod foo;\n");
    repo.write("b/foo.rs", "mod bar;\n");
    repo.write("b/bar.rs", "pub fn g() {}\n");
    repo.write("b/src/other.rs", "pub fn o() {}\n");
    repo.write(
        "b/inner/Cargo.toml",
        "[package]\nname = \"inner\"\nversion = \"0.1.0\"\n",
    );
    repo.write("b/inner/src/lib.rs", "pub fn i() {}\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    for rel in ["b/src/lib.rs", "b/src/other.rs"] {
        repo.write(rel, "pub fn f() { let _ = 1; }\n");
        let (code, stdout) = repo.run_affected_env(&base, "rust", &[]);
        assert_eq!((code, stdout.as_str()), (0, "b\n"), "{rel}");
        repo.write(
            rel,
            if rel.ends_with("lib.rs") {
                "pub fn f() {}\n"
            } else {
                "pub fn o() {}\n"
            },
        );
    }
    repo.write("b/inner/src/lib.rs", "pub fn i() { let _ = 1; }\n");
    let (code, stdout) = repo.run_affected_env(&base, "rust", &[]);
    assert_eq!((code, stdout.as_str()), (0, "b\n"), "nested crate");
}

fn edit_prints(repo: &TempRepo, base: &str, rel: &str, expect: &str) {
    let original = std::fs::read_to_string(repo.dir.join(rel)).unwrap();
    repo.write(rel, &format!("{original}// edit\n"));
    let (code, stdout) = repo.run_affected_env(base, "rust", &[]);
    assert_eq!((code, stdout.as_str()), (0, expect), "{rel}");
    repo.write(rel, &original);
}

#[test]
fn affected_cli_a_path_loaded_files_own_refs_belong_to_the_loading_crate() {
    let repo = TempRepo::new("loaded-file-refs");
    independent_members(&repo, &["a", "b"]);
    repo.write("a/src/lib.rs", "#[path = \"../../b/foo.rs\"]\nmod foo;\n");
    repo.write(
        "b/foo.rs",
        "#[path = \"sub/z.rs\"]\nmod z;\n#[cfg_attr(all(), path = \"alt/w.rs\")]\nmod w;\nmod inl {\n    #[path = \"../up.rs\"]\n    mod up;\n}\nconst D: &str = include_str!(\"data.txt\");\ninclude!(\"part.rs\");\n",
    );
    for f in [
        "b/sub/z.rs",
        "b/alt/w.rs",
        "b/up.rs",
        "b/part.rs",
        "b/data.txt",
    ] {
        repo.write(f, "\n");
    }
    repo.commit_all("init");
    let base = repo.head_sha();
    for f in [
        "b/sub/z.rs",
        "b/alt/w.rs",
        "b/up.rs",
        "b/part.rs",
        "b/data.txt",
    ] {
        edit_prints(&repo, &base, f, "a\nb\n");
    }
}

#[test]
fn affected_cli_a_loaded_file_outside_any_crate_still_attributes_its_includes() {
    let repo = TempRepo::new("loaded-file-shared-include");
    independent_members(&repo, &["a", "b"]);
    repo.write("a/src/lib.rs", "#[path = \"../../shared/s.rs\"]\nmod s;\n");
    repo.write(
        "shared/s.rs",
        "const D: &str = include_str!(\"data.txt\");\n",
    );
    repo.write("shared/data.txt", "1\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    edit_prints(&repo, &base, "shared/data.txt", "a\n");
}

#[test]
fn affected_cli_an_in_crate_path_attribute_does_not_claim_the_repo() {
    let repo = TempRepo::new("in-crate-path");
    independent_members(&repo, &["a", "b"]);
    repo.write("a/src/lib.rs", "#[path = \"../x.rs\"]\nmod x;\n");
    repo.write("a/x.rs", "pub fn x() {}\n");
    repo.write("vendor/m.txt", "1\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    edit_prints(&repo, &base, "b/src/lib.rs", "b\n");
    edit_prints(&repo, &base, "vendor/m.txt", "");
}

#[test]
fn affected_cli_a_path_loaded_file_loading_another_crates_file_is_transitive() {
    let repo = TempRepo::new("loaded-transitive");
    independent_members(&repo, &["a", "b", "c"]);
    repo.write("a/src/lib.rs", "#[path = \"../../b/foo.rs\"]\nmod foo;\n");
    repo.write("b/foo.rs", "#[path = \"../c/g.rs\"]\nmod g;\nmod bar;\n");
    repo.write("b/bar.rs", "\n");
    repo.write("c/g.rs", "mod h;\n");
    repo.write("c/h.rs", "\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    edit_prints(&repo, &base, "c/g.rs", "a\nb\nc\n");
    edit_prints(&repo, &base, "c/h.rs", "a\nb\nc\n");
    edit_prints(&repo, &base, "b/bar.rs", "a\nb\n");
}

#[test]
fn affected_cli_children_and_refs_of_an_included_file_belong_to_the_including_crate() {
    let repo = TempRepo::new("included-children");
    independent_members(&repo, &["a", "b", "c"]);
    repo.write("a/src/lib.rs", "include!(\"../../c/src/inc.rs\");\n");
    repo.write("c/src/inc.rs", "mod q;\nmod i { mod q2; }\n");
    repo.write("c/src/q.rs", "\n");
    repo.write("c/src/i/q2.rs", "\n");
    repo.write("a/src/other.rs", "\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    edit_prints(&repo, &base, "c/src/q.rs", "a\nc\n");
    edit_prints(&repo, &base, "c/src/i/q2.rs", "a\nc\n");
    // A neighbour the included file does not declare stays with its own crate.
    repo.write("c/src/unrelated.rs", "\n");
    repo.commit_all("more");
    let base = repo.head_sha();
    edit_prints(&repo, &base, "c/src/unrelated.rs", "c\n");
}

#[test]
fn affected_cli_an_included_file_outside_any_crate_keeps_its_own_refs() {
    let repo = TempRepo::new("included-shared");
    independent_members(&repo, &["a", "b"]);
    repo.write("a/src/lib.rs", "include!(\"../../shared/q.rs\");\n");
    repo.write("shared/q.rs", "#[path = \"../b/t.rs\"]\nmod t;\n");
    repo.write("b/t.rs", "\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    edit_prints(&repo, &base, "b/t.rs", "a\nb\n");
}

#[test]
fn affected_cli_a_build_script_outside_the_crate_dir_has_its_refs_followed() {
    let repo = TempRepo::new("outside-build-script");
    independent_members(&repo, &["a", "b"]);
    repo.write(
        "a/Cargo.toml",
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\nbuild = \"../shared/build_a.rs\"\n",
    );
    repo.write(
        "shared/build_a.rs",
        "fn main() { let _ = include_str!(\"d.txt\"); }\n",
    );
    repo.write("shared/d.txt", "1\n");
    repo.write("shared/other.txt", "1\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    edit_prints(&repo, &base, "shared/d.txt", "a\n");
    edit_prints(&repo, &base, "shared/build_a.rs", "a\n");
}

#[test]
fn affected_cli_an_inline_mod_path_in_a_non_mod_rs_file_resolves_below_its_stem() {
    let repo = TempRepo::new("inline-path-stem");
    independent_members(&repo, &["a", "b"]);
    repo.write(
        "a/src/lib.rs",
        "#[path = \"../../shared/f9.rs\"]\nmod f9;\n",
    );
    repo.write("shared/f9.rs", "mod i8 { mod m; }\n");
    repo.write(
        "shared/i8/m.rs",
        "mod i2 {\n    #[path = \"s/f.rs\"]\n    mod t;\n}\n",
    );
    repo.write(
        "shared/i8/m/i2/s/f.rs",
        "#[path = \"../../../../../b/t.rs\"]\nmod u;\n",
    );
    repo.write("b/t.rs", "\n");
    repo.write("b/narrow.rs", "\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    edit_prints(&repo, &base, "b/t.rs", "a\nb\n");
    edit_prints(&repo, &base, "b/narrow.rs", "b\n");
}

#[test]
fn affected_cli_an_inline_mod_path_over_reports_the_sibling_crate_through_the_shared_parent() {
    // Known over-report (docs/affected-validation.md): an absent loaded path keeps its directory.
    let repo = TempRepo::new("inline-path-sibling");
    for m in ["a", "b"] {
        repo.write(
            &format!("crates/{m}/Cargo.toml"),
            &format!("[package]\nname = \"{m}\"\nversion = \"0.1.0\"\n"),
        );
    }
    repo.write("crates/a/src/lib.rs", "pub fn f() {}\n");
    repo.write(
        "crates/b/src/lib.rs",
        "mod i {\n    #[path = \"../f.rs\"]\n    mod m;\n}\n",
    );
    repo.write("crates/b/src/f.rs", "\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    edit_prints(&repo, &base, "crates/a/src/lib.rs", "a\nb\n");
}

#[test]
fn affected_cli_a_generated_gitignored_path_target_still_owns_its_directory() {
    let repo = TempRepo::new("generated-path-target");
    repo.write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/a\", \"crates/b\"]\n",
    );
    for m in ["a", "b"] {
        repo.write(
            &format!("crates/{m}/Cargo.toml"),
            &format!("[package]\nname = \"{m}\"\nversion = \"0.1.0\"\n"),
        );
        repo.write(&format!("crates/{m}/src/lib.rs"), "pub fn f() {}\n");
    }
    repo.write(
        "crates/a/src/lib.rs",
        "#[path = \"../../b/gen/mod.rs\"]\nmod g;\n",
    );
    repo.write(".gitignore", "crates/b/gen/mod.rs\n");
    repo.write("crates/b/gen/helper.rs", "\n");
    repo.commit_all("init");
    let base = repo.head_sha();
    // `gen/mod.rs` is generated by a build step and absent at scan time.
    edit_prints(&repo, &base, "crates/b/gen/helper.rs", "a\nb\n");
}
