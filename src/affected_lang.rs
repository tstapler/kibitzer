//! Language detection for `kibitzer architecture affected`: which languages a repo has, from
//! their manifests (`go.mod`/`go.work`, `Cargo.toml`) at any depth, never from stray source
//! files. The same file walk as every other batch scan supplies the manifests, so
//! `.gitignore`d paths and `SKIP_DIRS` (`vendor/`, `node_modules/`, `target/`, ...) are
//! invisible, and `testdata/` (which the Go toolchain also ignores) holds fixtures, not projects.

use std::path::{Path, PathBuf};

/// Directory names, besides `check::SKIP_DIRS`, whose manifests are test fixtures.
const FIXTURE_DIRS: &[&str] = &["testdata"];

/// Whether `rel` (repo-relative) sits under a directory that never holds a real project.
pub(crate) fn in_ignored_dir(rel: &Path) -> bool {
    rel.parent().is_some_and(|parent| {
        parent.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(|n| crate::check::SKIP_DIRS.contains(&n) || FIXTURE_DIRS.contains(&n))
        })
    })
}

/// Repo-relative directories holding a file named one of `names`, in walk order, skipping
/// ignored directories. `files` is the absolute-path listing from `walk_and_collect_files`.
pub(crate) fn manifest_dirs(repo_root: &Path, files: &[PathBuf], names: &[&str]) -> Vec<PathBuf> {
    files
        .iter()
        .filter(|f| {
            f.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| names.contains(&n))
        })
        .filter_map(|f| f.strip_prefix(repo_root).ok())
        .filter(|rel| !in_ignored_dir(rel))
        .map(|rel| rel.parent().unwrap_or(Path::new("")).to_path_buf())
        .collect()
}

/// Go module/workspace roots (repo-relative dirs), empty when the repo has no Go project.
pub(crate) fn go_roots(repo_root: &Path, files: &[PathBuf]) -> Vec<PathBuf> {
    manifest_dirs(repo_root, files, &["go.mod", "go.work"])
}

/// The `.go` files owned by a detected Go root: the nearest enclosing `go.mod`/`go.work`
/// must itself be a root, so files in a `testdata/` module or with no module are dropped.
pub(crate) fn go_files_in_roots(
    repo_root: &Path,
    go_files: &[PathBuf],
    all_files: &[PathBuf],
    roots: &[PathBuf],
) -> Vec<PathBuf> {
    let owners: std::collections::BTreeSet<PathBuf> = all_files
        .iter()
        .filter(|f| {
            f.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == "go.mod" || n == "go.work")
        })
        .filter_map(|f| f.strip_prefix(repo_root).ok())
        .map(|rel| rel.parent().unwrap_or(Path::new("")).to_path_buf())
        .collect();
    go_files
        .iter()
        .filter(|f| {
            f.strip_prefix(repo_root).ok().is_some_and(|rel| {
                !in_ignored_dir(rel)
                    && rel
                        .ancestors()
                        .skip(1)
                        .find(|a| owners.contains(*a))
                        .is_some_and(|owner| roots.iter().any(|r| r == owner))
            })
        })
        .cloned()
        .collect()
}

/// Whether `rel` is a Go source file the Go analyzer owns: under a root, outside ignored dirs.
pub(crate) fn go_path_in_roots(rel: &Path, roots: Option<&[PathBuf]>) -> bool {
    rel.extension().and_then(|e| e.to_str()) == Some("go")
        && !in_ignored_dir(rel)
        && roots.is_none_or(|r| r.iter().any(|d| rel.starts_with(d)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignored_dirs_cover_skip_dirs_and_testdata_but_not_the_file_name() {
        assert!(in_ignored_dir(Path::new("testdata/x/go.mod")));
        assert!(in_ignored_dir(Path::new("a/vendor/b/Cargo.toml")));
        assert!(in_ignored_dir(Path::new("a/target/debug/Cargo.toml")));
        assert!(!in_ignored_dir(Path::new("a/b/go.mod")));
        assert!(!in_ignored_dir(Path::new("build")));
    }

    #[test]
    fn manifest_dirs_skips_ignored_and_returns_repo_relative_dirs() {
        let root = Path::new("/r");
        let files: Vec<PathBuf> = ["go.mod", "svc/go.mod", "testdata/f/go.mod", "svc/main.go"]
            .iter()
            .map(|p| root.join(p))
            .collect();
        assert_eq!(
            manifest_dirs(root, &files, &["go.mod"]),
            vec![PathBuf::from(""), PathBuf::from("svc")]
        );
    }

    #[test]
    fn go_files_with_no_root_module_or_a_fixture_module_are_dropped() {
        let root = Path::new("/r");
        let abs = |p: &str| root.join(p);
        let all: Vec<PathBuf> = [
            "svc/go.mod",
            "svc/a.go",
            "svc/testdata/m/go.mod",
            "svc/testdata/m/b.go",
            "stray/c.go",
        ]
        .iter()
        .map(|p| abs(p))
        .collect();
        let go: Vec<PathBuf> = all
            .iter()
            .filter(|f| f.extension().is_some_and(|e| e == "go"))
            .cloned()
            .collect();
        let roots = go_roots(root, &all);
        assert_eq!(roots, vec![PathBuf::from("svc")]);
        assert_eq!(
            go_files_in_roots(root, &go, &all, &roots),
            vec![abs("svc/a.go")]
        );
    }
}
