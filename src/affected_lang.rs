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

/// Whether `rel` is a `.go` file the Go analyzer owns: outside ignored dirs. A file in a
/// `testdata/`/`vendor/` module is always under such a dir, and a file with no module at all
/// (GOPATH-style) is still a Go package, so no module lookup is needed.
pub(crate) fn is_go_source(rel: &Path) -> bool {
    rel.extension().and_then(|e| e.to_str()) == Some("go") && !in_ignored_dir(rel)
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
    fn go_roots_find_go_work_and_go_mod_but_not_other_manifests() {
        let root = Path::new("/r");
        let files: Vec<PathBuf> = ["go.work", "svc/go.mod", "Cargo.toml", "x/vendor.mod"]
            .iter()
            .map(|p| root.join(p))
            .collect();
        assert_eq!(
            go_roots(root, &files),
            vec![PathBuf::from(""), PathBuf::from("svc")]
        );
        let only_work = vec![root.join("go.work")];
        assert!(!go_roots(root, &only_work).is_empty());
    }

    #[test]
    fn go_source_excludes_ignored_dirs_but_not_moduleless_files() {
        assert!(is_go_source(Path::new("svc/a.go")));
        assert!(is_go_source(Path::new("stray/c.go")));
        assert!(!is_go_source(Path::new("svc/testdata/m/b.go")));
        assert!(!is_go_source(Path::new("vendor/x/b.go")));
        assert!(!is_go_source(Path::new("svc/a.rs")));
    }
}
