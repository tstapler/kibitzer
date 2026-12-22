//! Git-churn × complexity hotspot analysis — the technique behind CodeScene (Adam
//! Tornhill's open-source approach, also documented in the `code-hotspot-analysis`
//! skill). A file that's complex but never touched is a museum piece; a file that's
//! simple but changes constantly is fine; a file that's both is where incidents
//! concentrate. Batch-only — never wired into `default_checks()`/hook mode, same
//! convention as `change_coupling.rs`/`root_cause_clusters.rs`: a "look here"
//! prioritization report, not a pass/fail check. Scores Go and Rust files (see #15, #184).

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::checker::{GrammarCache, Language};

/// Commits scanned beyond this are almost certainly diluting the churn signal with
/// stale history rather than adding real information — mirrors
/// `change_coupling.rs`'s own analogous cap and rationale.
const MAX_LIMIT: usize = 50_000;

/// One file's hotspot score: revisions × complexity.
#[derive(Debug, Clone, PartialEq)]
pub struct Hotspot {
    pub file: String,
    pub revisions: u32,
    pub complexity: usize,
    pub score: u64,
}

/// `git log --name-only`'s file paths are always relative to the repository's real
/// top-level directory, regardless of `git`'s working directory — unlike
/// `change_coupling.rs`'s callers, which only ever print those paths as strings,
/// `analyze` below needs to actually open each file, so it must resolve the true
/// top-level once and join against *that*, not against `path` itself. Without this, a
/// `--path` pointing at a subdirectory silently resolves every file to a nonexistent
/// location and the report comes back empty instead of scoped to that subdirectory.
fn git_toplevel(path: &Path) -> Result<PathBuf> {
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(path)
        .output()
        .context("failed to run git rev-parse --show-toplevel")?;
    if !output.status.success() {
        bail!(
            "git rev-parse --show-toplevel exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(PathBuf::from(
        String::from_utf8_lossy(&output.stdout).trim(),
    ))
}

/// Runs the hotspot report over `path`'s last `limit` non-merge commits (clamped to
/// [`MAX_LIMIT`]), scoring every currently-existing `.go` or `.rs` file touched in that window by
/// `revisions × complexity` and returning the top `top_n`, highest score first. `path`
/// may be the repo root or any subdirectory inside it — results are always scoped to
/// files under `path`, since the real repo top-level (see [`git_toplevel`]) is resolved
/// separately from the directory results are filtered to. A file's complexity is the sum
/// of cyclomatic complexity across its function/method declarations (see
/// `complexity::total_complexity`). Generated files (`file_size::is_generated`) and files
/// no longer present on disk (deleted or renamed since) are skipped — churn history for a
/// file that isn't there to fix isn't actionable.
pub fn analyze(
    path: &Path,
    limit: usize,
    top_n: usize,
    exclude_tests: bool,
    exclude_globs: &[String],
) -> Result<Vec<Hotspot>> {
    let toplevel = git_toplevel(path)?;
    let commits = crate::change_coupling::git_log_commits(path, limit.min(MAX_LIMIT))?;
    let revisions = crate::change_coupling::file_revisions(&commits);

    // Scope to files under `path`, resolved (not just joined) so a tracked symlink or a
    // `..`-containing tracked path can't escape it — see `score_file`'s doc comment.
    // Errors rather than silently returning an empty report on failure (unlike
    // `score_file`'s per-file skips): a `path` that itself fails to canonicalize means
    // every subsequent scope check would incorrectly reject everything.
    let scope = path
        .canonicalize()
        .with_context(|| format!("resolving {} to an absolute path", path.display()))?;

    let mut hotspots: Vec<Hotspot> = revisions
        .into_iter()
        .filter(|(file, _)| !is_excluded(file, exclude_tests, exclude_globs))
        .filter_map(|(file, revs)| score_file(&toplevel, &scope, file, revs, exclude_tests))
        .collect();

    hotspots.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.file.cmp(&b.file)));
    hotspots.truncate(top_n);
    Ok(hotspots)
}

/// Longer `--exclude-glob` patterns are ignored: `glob::glob_to_regex` panics once the compiled
/// regex passes the regex crate's size limit (reproduced at 30000 `?`).
const MAX_GLOB_LEN: usize = 512;

/// True when `file` (repo-root-relative) is a test file under `exclude_tests` (`_test.go`, or
/// Rust's `tests.rs` and `tests/`, `benches/`, `examples/` directories), or matches any of
/// `exclude_globs`. A glob only ever excludes: a leading `!` is dropped
/// rather than interpreted as a negation, and a pattern with no match excludes nothing. Globs
/// are anchored at the repo root (`glob.rs`: `*` stops at `/`), so use `**/` for any depth.
fn is_excluded(file: &str, exclude_tests: bool, exclude_globs: &[String]) -> bool {
    if exclude_tests
        && (file.ends_with("_test.go")
            || (file.ends_with(".rs")
                && crate::checkers::complexity::is_rust_test_path(Path::new(file))))
    {
        return true;
    }
    exclude_globs
        .iter()
        .filter(|g| !g.starts_with('!') && g.len() <= MAX_GLOB_LEN)
        .any(|g| crate::glob::matches_scope(file, std::slice::from_ref(g)))
}

/// Scores one churned `file` (repo-root-relative, as `git log` emits it), or `None` if
/// it's not a `.go` or `.rs` file, falls outside `scope`, no longer exists on disk, is generated,
/// or fails to parse — see [`analyze`]'s doc comment for why each of those is skipped
/// rather than erroring.
///
/// `full_path` is canonicalized (not just joined) before the `scope` check, and the
/// check runs against that canonicalized result rather than the raw join: `toplevel.join`
/// alone doesn't resolve `..` components or follow symlinks, so a plain
/// `starts_with(scope)` on the un-resolved path can't detect a tracked file that's
/// actually a symlink pointing outside the repo (or, in principle, a maliciously crafted
/// tree entry with `..` in its name) — `canonicalize` resolves both before the string
/// comparison ever runs, so `read_to_string` below can never reach outside `scope`.
fn score_file(
    toplevel: &Path,
    scope: &Path,
    file: String,
    revs: u32,
    exclude_tests: bool,
) -> Option<Hotspot> {
    let language = match Path::new(&file).extension()?.to_str()? {
        "go" => Language::Go,
        "rs" => Language::Rust,
        _ => return None,
    };
    let full_path = toplevel.join(&file).canonicalize().ok()?;
    if !full_path.starts_with(scope) {
        return None;
    }
    let source = std::fs::read_to_string(&full_path).ok()?;
    let complexity = file_complexity(language, &source, exclude_tests)?;
    if complexity == 0 {
        return None;
    }
    let score = u64::from(revs) * complexity as u64;
    Some(Hotspot {
        file,
        revisions: revs,
        complexity,
        score,
    })
}

/// `None` for generated or unparseable files, and for Rust files over the size or depth caps.
fn file_complexity(language: Language, source: &str, exclude_tests: bool) -> Option<usize> {
    let rust = language == Language::Rust;
    let skipped = if rust {
        crate::rust_syntax::is_generated_rust(source)
            || crate::rust_syntax::exceeds_size_cap(source)
    } else {
        crate::checkers::file_size::is_generated(source)
    };
    if skipped {
        return None;
    }
    // A fresh `GrammarCache` per file: its cache key is `Language` alone, so reusing one
    // instance across files of the same language would silently return the previous
    // file's parse tree (see `GrammarCache::parse`'s doc comment).
    let grammar = GrammarCache::new();
    let tree = grammar.parse(language, source).ok()?;
    let root = tree.root_node();
    if !rust {
        return Some(crate::checkers::complexity::total_complexity(
            root,
            source.as_bytes(),
        ));
    }
    if crate::rust_syntax::exceeds_depth(root, crate::rust_syntax::MAX_TREE_DEPTH) {
        return None;
    }
    Some(crate::checkers::complexity::total_rust_complexity(
        root,
        source,
        exclude_tests,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_excluded_handles_tests_globs_negation_and_oversized_patterns() {
        assert!(is_excluded("pkg/a_test.go", true, &[]));
        assert!(!is_excluded("pkg/a_test.go", false, &[]));
        assert!(is_excluded("gen/x.go", false, &["gen/**".to_string()]));
        assert!(!is_excluded(
            "pkg/a.go",
            false,
            &["gen/**".to_string(), "[".to_string()]
        ));
        assert!(!is_excluded("pkg/a.go", false, &["!pkg/a.go".to_string()]));
        // A leading `!` must be dropped, not read as "everything except this file".
        assert!(!is_excluded("pkg/b.go", false, &["!pkg/a.go".to_string()]));
        // An oversized pattern is ignored instead of panicking in glob_to_regex.
        assert!(!is_excluded("pkg/a.go", false, &["?".repeat(30_000)]));
    }

    #[test]
    fn glob_length_limit_is_inclusive() {
        let at_limit = "a".repeat(MAX_GLOB_LEN);
        let over_limit = "a".repeat(MAX_GLOB_LEN + 1);
        assert_eq!(MAX_GLOB_LEN, 512);
        assert!(is_excluded(
            &at_limit,
            false,
            std::slice::from_ref(&at_limit)
        ));
        assert!(!is_excluded(
            &over_limit,
            false,
            std::slice::from_ref(&over_limit)
        ));
    }

    struct TempGitRepo {
        dir: crate::test_dir::TestDir,
    }

    impl TempGitRepo {
        fn new(name: &str) -> Self {
            let dir = crate::test_support::unique_temp_dir(&format!("hotspots-test-{name}"));
            std::fs::create_dir_all(&dir).unwrap();
            Self::run(&dir, &["init", "-q"]);
            Self::run(&dir, &["config", "user.email", "test@example.com"]);
            Self::run(&dir, &["config", "user.name", "test"]);
            Self { dir }
        }

        fn run(dir: &Path, args: &[&str]) {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(dir)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        }

        fn write_and_commit(&self, rel_path: &str, content: &str, message: &str) {
            let path = self.dir.join(rel_path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&path, content).unwrap();
            Self::run(&self.dir, &["add", rel_path]);
            Self::run(&self.dir, &["commit", "-q", "-m", message]);
        }

        fn remove_and_commit(&self, rel_path: &str) {
            std::fs::remove_file(self.dir.join(rel_path)).unwrap();
            Self::run(&self.dir, &["rm", "-q", rel_path]);
            Self::run(&self.dir, &["commit", "-q", "-m", "remove"]);
        }
    }

    const COMPLEX_GO: &str = "package foo\n\nfunc Complex(n int) int {\n\
        if n > 0 {\n\
            for i := 0; i < n; i++ {\n\
                if i%2 == 0 {\n\
                    n += i\n\
                } else if i%3 == 0 {\n\
                    n -= i\n\
                }\n\
            }\n\
        }\n\
        return n\n\
    }\n";

    const SIMPLE_GO: &str = "package foo\n\nfunc Simple() int {\n\treturn 1\n}\n";

    #[test]
    fn ranks_a_frequently_changed_complex_file_above_a_rarely_changed_simple_one() {
        let repo = TempGitRepo::new("ranking");
        // `complex.go` churns 3x, `simple.go` only once. Each revision's content must
        // actually differ — `git commit` fails on a no-op commit.
        for i in 0..3 {
            let content = format!("{COMPLEX_GO}\n// revision {i}\n");
            repo.write_and_commit("complex.go", &content, &format!("edit {i}"));
        }
        repo.write_and_commit("simple.go", SIMPLE_GO, "add simple");

        let hotspots = analyze(&repo.dir, 1000, 20, false, &[]).unwrap();
        let files: Vec<&str> = hotspots.iter().map(|h| h.file.as_str()).collect();
        assert_eq!(files, vec!["complex.go", "simple.go"]);
        assert!(hotspots[0].score > hotspots[1].score);
        assert_eq!(hotspots[0].revisions, 3);
        assert_eq!(hotspots[1].revisions, 1);
    }

    #[test]
    fn skips_non_go_files() {
        let repo = TempGitRepo::new("skip-non-go");
        repo.write_and_commit("README.md", "# hi\n", "add readme");
        repo.write_and_commit("keep.go", SIMPLE_GO, "add keep");

        let hotspots = analyze(&repo.dir, 1000, 20, false, &[]).unwrap();
        let files: Vec<&str> = hotspots.iter().map(|h| h.file.as_str()).collect();
        assert_eq!(
            files,
            vec!["keep.go"],
            "README.md must not appear regardless of whether keep.go is also excluded"
        );
    }

    #[test]
    fn skips_files_deleted_since() {
        let repo = TempGitRepo::new("skip-deleted");
        repo.write_and_commit("gone.go", SIMPLE_GO, "add gone");
        repo.remove_and_commit("gone.go");

        let hotspots = analyze(&repo.dir, 1000, 20, false, &[]).unwrap();
        assert!(hotspots.is_empty());
    }

    #[test]
    fn exclude_tests_and_globs_drop_matching_files() {
        let repo = TempGitRepo::new("exclude");
        repo.write_and_commit("a.go", SIMPLE_GO, "add a");
        repo.write_and_commit("a_test.go", SIMPLE_GO, "add a_test");
        repo.write_and_commit("gen_x.go", SIMPLE_GO, "add gen_x");
        let names = |tests: bool, globs: &[String]| -> Vec<String> {
            let mut v: Vec<String> = analyze(&repo.dir, 1000, 20, tests, globs)
                .unwrap()
                .into_iter()
                .map(|h| h.file)
                .collect();
            v.sort();
            v
        };
        assert_eq!(names(false, &[]), ["a.go", "a_test.go", "gen_x.go"]);
        assert_eq!(names(true, &[]), ["a.go", "gen_x.go"]);
        assert_eq!(
            names(false, &["gen_*.go".to_string()]),
            ["a.go", "a_test.go"]
        );
    }

    fn rust_fn(name: &str, branches: usize) -> String {
        format!(
            "fn {name}(a: bool) {{\n{}}}\n",
            "    if a {}\n".repeat(branches)
        )
    }

    #[test]
    fn hotspots_rank_rust_files_by_churn_times_complexity() {
        let repo = TempGitRepo::new("rust-ranking");
        for i in 0..3 {
            let a = format!("{}// {i}\n", rust_fn("a", 29));
            let b = format!("{}// {i}\n", rust_fn("b", 2));
            repo.write_and_commit("src/a.rs", &a, "a");
            repo.write_and_commit("src/b.rs", &b, "b");
        }
        let found = analyze(&repo.dir, 1000, 20, false, &[]).unwrap();
        let got: Vec<(&str, usize)> = found
            .iter()
            .map(|h| (h.file.as_str(), h.complexity))
            .collect();
        assert_eq!(got, [("src/a.rs", 30), ("src/b.rs", 3)]);
    }

    #[test]
    fn hotspots_exclude_tests_drops_rust_test_code_and_generated_files() {
        let repo = TempGitRepo::new("rust-exclude");
        let inline = format!(
            "{}#[cfg(test)]\nmod tests {{\n{}}}\n",
            rust_fn("a", 1),
            rust_fn("t", 5)
        );
        repo.write_and_commit("src/a.rs", &inline, "a");
        repo.write_and_commit("tests/it.rs", &rust_fn("it", 1), "it");
        let generated = format!("// @generated\n{}", rust_fn("g", 1));
        repo.write_and_commit("src/gen.rs", &generated, "gen");
        let scores = |exclude: bool| -> Vec<(String, usize)> {
            let mut v: Vec<_> = analyze(&repo.dir, 1000, 20, exclude, &[])
                .unwrap()
                .into_iter()
                .map(|h| (h.file, h.complexity))
                .collect();
            v.sort();
            v
        };
        assert_eq!(
            scores(false),
            [("src/a.rs".to_string(), 8), ("tests/it.rs".to_string(), 2)]
        );
        assert_eq!(scores(true), [("src/a.rs".to_string(), 2)]);
    }

    /// `total_complexity` sums cyclomatic complexity across a file's functions — a file
    /// with no function/method declarations at all (a pure `types.go`/interface-only
    /// file, common in real Go code) sums to zero and is excluded rather than reported
    /// with a score of zero. Locks that in as an intentional decision (a zero score
    /// carries no "look here" signal for this report) rather than an untested side
    /// effect.
    #[test]
    fn excludes_a_go_file_with_no_function_declarations() {
        let repo = TempGitRepo::new("no-funcs");
        repo.write_and_commit(
            "types.go",
            "package foo\n\ntype Widget struct {\n\tName string\n}\n",
            "add types",
        );

        let hotspots = analyze(&repo.dir, 1000, 20, false, &[]).unwrap();
        assert!(hotspots.is_empty());
    }

    #[test]
    fn errors_on_a_path_outside_any_git_repo() {
        let dir = crate::test_support::unique_temp_dir("hotspots-not-a-repo");
        std::fs::create_dir_all(&dir).unwrap();

        let result = analyze(&dir, 1000, 20, false, &[]);

        let _ = std::fs::remove_dir_all(&dir);
        assert!(result.is_err());
    }

    #[test]
    fn skips_generated_files() {
        let repo = TempGitRepo::new("generated");
        let generated = format!("// Code generated by foo; DO NOT EDIT.\n{SIMPLE_GO}");
        repo.write_and_commit("generated.go", &generated, "add generated");

        let hotspots = analyze(&repo.dir, 1000, 20, false, &[]).unwrap();
        assert!(hotspots.is_empty());
    }

    #[test]
    fn respects_top_n() {
        let repo = TempGitRepo::new("top-n");
        repo.write_and_commit("a.go", COMPLEX_GO, "add a");
        repo.write_and_commit("b.go", COMPLEX_GO, "add b");

        let hotspots = analyze(&repo.dir, 1000, 1, false, &[]).unwrap();
        assert_eq!(hotspots.len(), 1);
    }

    /// Regression test: `git log --name-only`'s paths are always relative to the repo's
    /// real top-level, not to whatever directory `analyze` was pointed at. An earlier
    /// version joined those paths directly against the passed-in `path`, which silently
    /// resolved every file to a nonexistent location — and produced an empty report
    /// instead of an error or correct subdirectory scoping — whenever `path` was a
    /// subdirectory rather than the repo root.
    #[test]
    fn scopes_correctly_when_path_is_a_subdirectory() {
        let repo = TempGitRepo::new("subdir-scope");
        repo.write_and_commit("sub/a.go", COMPLEX_GO, "add sub/a.go");
        repo.write_and_commit("other/b.go", COMPLEX_GO, "add other/b.go");

        let scoped = analyze(&repo.dir.join("sub"), 1000, 20, false, &[]).unwrap();
        let files: Vec<&str> = scoped.iter().map(|h| h.file.as_str()).collect();
        assert_eq!(files, vec!["sub/a.go"]);

        let unscoped = analyze(&repo.dir, 1000, 20, false, &[]).unwrap();
        assert_eq!(unscoped.len(), 2);
    }

    /// Security regression test: a tracked symlink pointing outside the repo must not be
    /// followed to read content outside `scope`. Before `score_file` canonicalized
    /// `full_path`, `starts_with(scope)` passed for the symlink's own in-repo path even
    /// though `read_to_string` then followed it anywhere on disk. Unix-only:
    /// `std::os::unix::fs::symlink` has no Windows equivalent.
    #[cfg(unix)]
    #[test]
    fn does_not_follow_a_tracked_symlink_outside_the_repo() {
        let outside = crate::test_support::unique_temp_dir("hotspots-outside-secret");
        std::fs::create_dir_all(&outside).unwrap();
        let secret = outside.join("leaked.go");
        std::fs::write(&secret, COMPLEX_GO).unwrap();

        let repo = TempGitRepo::new("symlink-escape");
        std::os::unix::fs::symlink(&secret, repo.dir.join("evil.go")).unwrap();
        TempGitRepo::run(&repo.dir, &["add", "evil.go"]);
        TempGitRepo::run(&repo.dir, &["commit", "-q", "-m", "add symlink"]);

        let hotspots = analyze(&repo.dir, 1000, 20, false, &[]).unwrap();

        let _ = std::fs::remove_dir_all(&outside);
        assert!(
            hotspots.is_empty(),
            "a symlink pointing outside the repo must never be scored: {hotspots:?}"
        );
    }
}
