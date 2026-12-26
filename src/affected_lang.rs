//! Language detection for `kibitzer architecture affected`: which languages a repo has, from
//! their manifests (`go.mod`/`go.work`, `Cargo.toml`) at any depth. `.gitignore`d paths are
//! invisible, and `testdata/`/`vendor/` (which the Go toolchain also ignores) hold fixtures, not
//! projects; Go packages under `build/`, `dist/`, ... are real (see [`GoTree`]).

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

/// Directory names under which no Go package is ever the repo's own (the Go toolchain skips
/// `testdata`/`vendor`; the others are VCS or dependency trees).
const GO_HARD_IGNORED: &[&str] = &[".git", "node_modules", "vendor", "testdata"];

fn has_component(rel: &Path, names: &[&str]) -> bool {
    rel.components()
        .any(|c| c.as_os_str().to_str().is_some_and(|n| names.contains(&n)))
}

/// Whether `rel` is under a directory whose manifests/globs are fixtures: Go's hard-ignored
/// dirs plus `target`. Narrower than [`in_ignored_dir`]: `build/`, `dist/`, `venv/` hold real Go
/// modules and packages, so a `go.mod` edit there must still hit the manifest bail-out globs.
pub(crate) fn is_fixture_path(rel: &Path) -> bool {
    rel.parent()
        .is_some_and(|p| has_component(p, GO_HARD_IGNORED) || has_component(p, &["target"]))
}

/// Every `.go` file and Go manifest git knows (tracked or untracked, not ignored), including
/// under `build/`, `dist/`, `target/`-style names the shared walk skips: Go packages live there
/// too. A directory is ignored only when it is `testdata`/`vendor`/VCS/dependency storage, or
/// is a `SKIP_DIRS` name no `go.mod` tree claims.
pub(crate) struct GoTree {
    /// Absolute paths of the `.go` files the analyzer models.
    pub sources: Vec<PathBuf>,
    manifest_dirs: Vec<PathBuf>,
}

impl GoTree {
    /// `walked` is the shared walk's listing, the fallback when git cannot list files.
    pub fn load(repo_root: &Path, walked: &[PathBuf]) -> Self {
        let mut cmd = crate::git_cmd::git_command(repo_root);
        cmd.args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--",
            "*.go",
            "go.mod",
            "go.work",
            ":(glob)**/go.mod",
            ":(glob)**/go.work",
        ]);
        let listed = crate::git_cmd::bounded_output(cmd, crate::git_cmd::ARCHIVE_TIMEOUT)
            .filter(|o| o.status.success());
        let from_git = listed.is_some();
        let mut rels: Vec<PathBuf> = match listed {
            Some(o) => o
                .stdout
                .split(|b| *b == 0)
                .filter(|s| !s.is_empty())
                .map(crate::affected::path_from_bytes)
                .collect(),
            None => walked
                .iter()
                .filter_map(|f| f.strip_prefix(repo_root).ok())
                .filter(|r| {
                    r.extension().is_some_and(|e| e == "go")
                        || matches!(
                            r.file_name().and_then(|n| n.to_str()),
                            Some("go.mod" | "go.work")
                        )
                })
                .map(Path::to_path_buf)
                .collect(),
        };
        rels.sort();
        rels.dedup();
        // `--cached` still lists files deleted in the working tree.
        rels.retain(|r| {
            !has_component(r, GO_HARD_IGNORED) && (!from_git || repo_root.join(r).is_file())
        });
        let is_manifest = |r: &PathBuf| {
            matches!(
                r.file_name().and_then(|n| n.to_str()),
                Some("go.mod" | "go.work")
            )
        };
        let manifest_dirs: Vec<PathBuf> = rels
            .iter()
            .filter(|r| is_manifest(r))
            .map(|r| r.parent().unwrap_or(Path::new("")).to_path_buf())
            .collect();
        let tree = Self {
            sources: Vec::new(),
            manifest_dirs,
        };
        let sources = rels
            .iter()
            .filter(|r| !is_manifest(r) && tree.owns(r))
            .map(|r| repo_root.join(r))
            .collect();
        Self { sources, ..tree }
    }

    /// Whether repo-relative `rel` is a `.go` file the Go analyzer owns. A file with no module at
    /// all (GOPATH-style) is still a Go package.
    pub fn owns(&self, rel: &Path) -> bool {
        if rel.extension().and_then(|e| e.to_str()) != Some("go") {
            return false;
        }
        let dir = rel.parent().unwrap_or(Path::new(""));
        if has_component(dir, GO_HARD_IGNORED) {
            return false;
        }
        !has_component(dir, crate::check::SKIP_DIRS)
            || self.manifest_dirs.iter().any(|m| dir.starts_with(m))
    }

    /// Whether any `go.mod`/`go.work` exists outside hard-ignored dirs.
    pub fn has_manifest(&self) -> bool {
        !self.manifest_dirs.is_empty()
    }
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

    fn tree(manifests: &[&str]) -> GoTree {
        GoTree {
            sources: Vec::new(),
            manifest_dirs: manifests.iter().map(PathBuf::from).collect(),
        }
    }

    #[test]
    fn go_source_ignores_fixture_dirs_but_not_build_like_dirs_inside_a_module() {
        let t = tree(&[""]);
        assert!(t.owns(Path::new("svc/a.go")));
        assert!(t.owns(Path::new("build/z.go")));
        assert!(t.owns(Path::new("cmd/dist/z.go")));
        assert!(t.owns(Path::new("internal/build/z.go")));
        assert!(!t.owns(Path::new("svc/testdata/m/b.go")));
        assert!(!t.owns(Path::new("vendor/x/b.go")));
        assert!(!t.owns(Path::new("svc/a.rs")));
    }

    #[test]
    fn go_source_in_a_skip_dir_needs_a_claiming_module() {
        assert!(!tree(&[]).owns(Path::new("venv/lib/z.go")));
        assert!(tree(&[]).owns(Path::new("stray/c.go")));
        assert!(tree(&["svc"]).owns(Path::new("svc/build/z.go")));
        assert!(!tree(&["svc"]).owns(Path::new("other/build/z.go")));
    }

    #[test]
    fn fixture_paths_are_narrower_than_ignored_dirs() {
        assert!(is_fixture_path(Path::new("testdata/go.mod")));
        assert!(is_fixture_path(Path::new("a/vendor/go.mod")));
        assert!(!is_fixture_path(Path::new("build/go.mod")));
        assert!(!is_fixture_path(Path::new("go.mod")));
    }
}
