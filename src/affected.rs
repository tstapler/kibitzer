//! `kibitzer architecture affected` — diffs the working tree against a `--base` ref,
//! walks `ArchModel.import_edges` in reverse from the changed files' packages, and
//! returns either the affected package set or a conservative `__ALL__`-style bail-out
//! when the diff touches something with unbounded blast radius. See
//! `project_plans/affected-tests/implementation/plan.md` for the design.
//!
//! A command, not a per-file check, so it is available with no config and never wired into
//! `default_checks()`/hook mode. Go packages come from the import graph; Rust crates from the
//! Cargo manifest graph (`affected_rust.rs`).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::arch_model::{self, ArchModel, PruneConfig};
use crate::config::AffectedConfig;
use crate::import_graph::ImportEdge;

/// How one path changed between `base` and the working tree.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ChangeStatus {
    Added,
    Modified,
    Deleted,
    Renamed {
        old: PathBuf,
    },
    /// A git status letter this parser has no model for (`B`, `X`, ...): the path changed in
    /// some way we cannot classify, so `compute_affected_for` bails out instead of guessing.
    Unrecognized(String),
}

/// One changed path, repo-relative (as `git diff --name-status` reports it).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ChangedFile {
    pub path: PathBuf,
    pub status: ChangeStatus,
}

/// Why `compute_affected` bailed out to `AffectedResult::BailOut` instead of returning a
/// narrowed package list. Deliberately has no "unresolvable base ref" variant — that
/// case is a hard `Err` from [`resolve_base_sha`], since no diff was ever computed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BailOutReason {
    GlobMatched {
        glob: String,
        path: PathBuf,
    },
    PackageFullyRemoved {
        path: PathBuf,
    },
    PackageClauseChanged {
        path: PathBuf,
    },
    /// A Cargo manifest declaring `[workspace]` changed: members, shared dependency versions
    /// and lints can all move, so no crate subset is safe.
    WorkspaceManifestChanged {
        path: PathBuf,
    },
    /// A Cargo crate whose manifest has no parsable `[package] name` (and is not a pure
    /// `[workspace]` root) changed or depends on a changed crate: it cannot be named in the
    /// output, and dropping it would under-report.
    UnparsableManifest {
        path: PathBuf,
    },
    /// A submodule pointer moved (or its checkout is dirty, or `.gitmodules` changed): the
    /// submodule's own crates/packages are not part of this repo's graph, so anything may depend
    /// on them.
    SubmoduleChanged {
        path: PathBuf,
    },
    /// A changed `.go` file the model could not parse or attribute, with no sibling file and no
    /// `go.mod` to name its package by.
    UnmappableGoFile {
        path: PathBuf,
    },
    /// A changed Rust source or tool-config file that no crate owns (reached through
    /// `#[path]`/`[[bin]] path`, or a repo-wide `clippy.toml`): its dependents are unknowable.
    UnattributableRustPath {
        path: PathBuf,
    },
    /// A changed path that is not valid UTF-8; package names and globs are UTF-8 strings.
    NonUtf8Path {
        path: PathBuf,
    },
    /// `git diff --name-status` reported a status letter this tool does not model.
    UnrecognizedChange {
        path: PathBuf,
        status: String,
    },
    ShallowCloneOrNoCommonHistory,
    /// A `git` call needed after the base resolved failed (e.g. an over-long command line, a
    /// vanished object): the diff cannot be analyzed, and an empty answer would read as "nothing
    /// to test".
    GitFailed {
        detail: String,
    },
    /// A sparse checkout leaves a tracked Go/Rust file out of the working tree: its importers
    /// and dependents are invisible to the graph, so no subset is provably safe.
    SparseCheckout {
        path: PathBuf,
    },
    /// A Go file or module manifest under `testdata/` in a repo whose only Go is under `testdata/`
    /// (no real module, no Rust crate holding it): a standalone fixture module someone tests by hand.
    UnownedTestdata {
        path: PathBuf,
    },
    /// A vendored Go dependency (or `vendor/modules.txt`) changed: every package importing it is
    /// affected, and the model deliberately does not read `vendor/`.
    VendorChanged {
        path: PathBuf,
    },
}

impl std::fmt::Display for BailOutReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BailOutReason::GlobMatched { glob, path } => {
                write!(f, "{} matched bail-out glob '{glob}'", path.display())
            }
            BailOutReason::PackageFullyRemoved { path } => {
                write!(
                    f,
                    "{} was the last file in its package — package fully removed",
                    path.display()
                )
            }
            BailOutReason::PackageClauseChanged { path } => {
                write!(
                    f,
                    "{}'s `package` clause changed without a rename",
                    path.display()
                )
            }
            BailOutReason::WorkspaceManifestChanged { path } => {
                write!(
                    f,
                    "{} declares a Cargo [workspace] and changed",
                    path.display()
                )
            }
            BailOutReason::UnparsableManifest { path } => {
                write!(
                    f,
                    "{} has no parsable package name; its dependents cannot be listed",
                    path.display()
                )
            }
            BailOutReason::UnattributableRustPath { path } => {
                write!(
                    f,
                    "{} is a Rust source or lint/format config no single crate owns",
                    path.display()
                )
            }
            BailOutReason::SubmoduleChanged { path } => {
                write!(
                    f,
                    "{} is a submodule (or .gitmodules) that changed; its contents are not analyzed",
                    path.display()
                )
            }
            BailOutReason::UnmappableGoFile { path } => {
                write!(
                    f,
                    "{} could not be parsed and its Go package cannot be named",
                    path.display()
                )
            }
            BailOutReason::NonUtf8Path { path } => {
                write!(f, "{} is not valid UTF-8", path.display())
            }
            BailOutReason::UnrecognizedChange { path, status } => {
                write!(
                    f,
                    "{} changed with unrecognized git status '{status}'",
                    path.display()
                )
            }
            BailOutReason::VendorChanged { path } => {
                let kind = if path.extension().is_some_and(|e| e == "go") {
                    "vendored Go"
                } else {
                    "a vendored file under vendor/"
                };
                write!(
                    f,
                    "{} is {kind}; the packages importing it are not modelled",
                    path.display()
                )
            }
            BailOutReason::UnownedTestdata { path } => {
                write!(
                    f,
                    "{} is Go under testdata/ in a repo with no other Go, so what tests it is unknown",
                    path.display()
                )
            }
            BailOutReason::SparseCheckout { path } => {
                write!(
                    f,
                    "{} is tracked but absent from this sparse checkout, so its dependents are unknown",
                    path.display()
                )
            }
            BailOutReason::GitFailed { detail } => {
                write!(
                    f,
                    "a git call failed, so the diff cannot be analyzed: {detail}"
                )
            }
            BailOutReason::ShallowCloneOrNoCommonHistory => {
                write!(
                    f,
                    "base ref shares no common history with HEAD (shallow clone?)"
                )
            }
        }
    }
}

/// Either a narrowed, transitively-closed affected-package list, or a bail-out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AffectedResult {
    Packages(Vec<String>),
    BailOut(BailOutReason),
}

/// Runs `git <args>` with `cwd = repo_root`, returning the raw `Output` — callers decide
/// whether a non-zero exit is a hard error, an `Ok(None)`, or something else (this
/// module has all three shapes), so this stays a thin wrapper rather than baking in one
/// call site's error-handling policy.
fn run_git(repo_root: &Path, args: &[&str]) -> Result<std::process::Output> {
    let mut cmd = crate::git_cmd::git_command(repo_root);
    cmd.args(args);
    let timeout = git_timeout()?;
    crate::git_cmd::bounded_output(cmd, timeout).with_context(|| {
        format!(
            "git {} failed to start or ran longer than {}s",
            args.join(" "),
            timeout.as_secs()
        )
    })
}

/// Longest any one `git` call of `affected` may run: a hung git must not hang CI, and a mass
/// change (tens of thousands of files) still diffs well inside this.
const GIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

/// [`GIT_TIMEOUT`], or `KIBITZER_GIT_TIMEOUT_SECS` (whole seconds) when set. A value that is not a
/// number is an error, never a silent fallback.
fn git_timeout() -> Result<std::time::Duration> {
    match std::env::var("KIBITZER_GIT_TIMEOUT_SECS") {
        Err(_) => Ok(GIT_TIMEOUT),
        Ok(v) => v
            .trim()
            .parse()
            .map(std::time::Duration::from_secs)
            .with_context(|| {
                format!("KIBITZER_GIT_TIMEOUT_SECS={v:?} is not a whole number of seconds")
            }),
    }
}

/// Whether `path` has a `.go` extension — the Go-only v1 scope's single-path check, used
/// where a bulk file-list filter (`import_graph::files_for`) doesn't apply.
fn is_go_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some("go")
}

/// `path` as a `/`-separated string, matching git's own path convention — needed
/// wherever a `PathBuf` is handed to `git diff -- <path>` or `glob::matches_scope`.
fn git_path_str(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Resolves `repo_root` to the actual git working-tree top-level — matches
/// `hotspots.rs::git_toplevel`'s convention, since every subsequent git call and every
/// path comparison against `ArchModel` needs the true top-level, not a subdirectory a
/// caller happened to pass. A non-zero exit here (not a git repo, `git` binary missing)
/// is a hard error, never a bail-out — there is nothing to compute at all.
fn repo_toplevel(repo_root: &Path) -> Result<PathBuf> {
    let output = run_git(repo_root, &["rev-parse", "--show-toplevel"])?;
    if !output.status.success() {
        bail!(
            "{} is not a git repository: git rev-parse --show-toplevel exited with {}: {}",
            repo_root.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(PathBuf::from(
        String::from_utf8_lossy(&output.stdout).trim(),
    ))
}

/// Resolves `base` to a concrete SHA before any other git call, so a moving branch name
/// (someone pushes to `main` mid-run) can't silently shrink or distort the diff. An
/// unresolvable `base` (typo, unfetched branch) is a **hard error**, not a bail-out —
/// see `plan.md` Story 1.1.1's reconciled exit contract.
pub fn resolve_base_sha(repo_root: &Path, base: &str) -> Result<String> {
    if base.trim().is_empty() {
        bail!("--base must name a ref, branch or commit, got an empty string");
    }
    // A leading `-` would be read as a git option (`--output=<path>` writes a file).
    if base.starts_with('-') {
        bail!("--base '{base}' starts with '-' and cannot be a ref");
    }
    // Resolve first (so `:/message` searches work), then peel the SHA to a commit.
    let resolved = run_git(
        repo_root,
        &["rev-parse", "--verify", "--end-of-options", base],
    )?;
    let sha = String::from_utf8_lossy(&resolved.stdout).trim().to_string();
    let peeled = if resolved.status.success() {
        run_git(
            repo_root,
            &["rev-parse", "--verify", &format!("{sha}^{{commit}}")],
        )?
    } else {
        resolved
    };
    if !peeled.status.success() {
        bail!(
            "base ref '{base}' did not resolve to a commit: {}",
            String::from_utf8_lossy(&peeled.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&peeled.stdout).trim().to_string())
}

/// A path from a `-z` token, byte-exact: no lossy conversion, so a non-UTF-8 name survives
/// intact (and is rejected explicitly by [`unanalyzable_change`], never silently mangled).
pub(crate) fn path_from_bytes(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    {
        PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
    }
}

/// Parses `git diff --name-status -z [-M]` output into `ChangedFile`s. `-z` makes every
/// status code and every path its own NUL-terminated token (`A\0path\0`,
/// `R<score>\0old\0new\0`) instead of git's default tab/newline-separated form — which
/// this parser must NOT be pointed at, since git's default `core.quotepath=true` C-quotes
/// non-ASCII/special-byte paths in that form and nothing here ever dequoted them, silently
/// dropping such a changed file from the diff. `-z` disables that quoting entirely, so
/// NUL-delimited splitting alone is sufficient. Typechanges (`T`, e.g. a file replaced by a
/// symlink) and unmerged paths (`U`) are `Modified`; a copy (`C`) adds its destination; any
/// other letter becomes `Unrecognized`, which makes `affected` bail out.
fn parse_name_status(output: &[u8]) -> Vec<ChangedFile> {
    let mut result = Vec::new();
    let mut tokens = output.split(|b| *b == 0).filter(|s| !s.is_empty());
    while let Some(code) = tokens.next() {
        let code_str = String::from_utf8_lossy(code).into_owned();
        match code[0] {
            b'A' | b'M' | b'D' | b'T' | b'U' => {
                let Some(path) = tokens.next() else { continue };
                let status = match code[0] {
                    b'A' => ChangeStatus::Added,
                    b'D' => ChangeStatus::Deleted,
                    _ => ChangeStatus::Modified,
                };
                result.push(ChangedFile {
                    path: path_from_bytes(path),
                    status,
                });
            }
            b'R' => {
                if let (Some(old), Some(new)) = (tokens.next(), tokens.next()) {
                    result.push(ChangedFile {
                        path: path_from_bytes(new),
                        status: ChangeStatus::Renamed {
                            old: path_from_bytes(old),
                        },
                    });
                }
            }
            b'C' => {
                if let (Some(_src), Some(dst)) = (tokens.next(), tokens.next()) {
                    result.push(ChangedFile {
                        path: path_from_bytes(dst),
                        status: ChangeStatus::Added,
                    });
                }
            }
            _ => {
                // Unknown arity: the next token is at best the path; bailing is what matters.
                let path = tokens.next().map(path_from_bytes).unwrap_or_default();
                result.push(ChangedFile {
                    path,
                    status: ChangeStatus::Unrecognized(code_str),
                });
            }
        }
    }
    result
}

/// `git diff --name-status -M <base_sha>...HEAD` — committed changes since the merge
/// base, with rename detection. `Ok(None)` (not `Err`) on a non-zero exit: this is the
/// ambiguous "no common history" case (e.g. a shallow clone), which `compute_affected`
/// maps to `BailOutReason::ShallowCloneOrNoCommonHistory` rather than a hard error —
/// `base_sha` itself already resolved fine. The discarded stderr is still surfaced (not
/// silently dropped) since a real git failure unrelated to shared history would
/// otherwise be misclassified as "shallow clone" with no diagnostic trail.
fn diff_base_head(repo_root: &Path, base_sha: &str) -> Result<Option<Vec<ChangedFile>>> {
    let output = run_git(
        repo_root,
        &[
            "diff",
            "--name-status",
            "-z",
            "-M",
            "--ignore-submodules=none",
            &format!("{base_sha}...HEAD"),
        ],
    )?;
    if !output.status.success() {
        eprintln!(
            "[kibitzer] git diff --name-status failed (treated as no common history): {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        return Ok(None);
    }
    Ok(Some(parse_name_status(&output.stdout)))
}

/// Uncommitted tracked edits (`git diff --name-status HEAD`) plus untracked new files
/// (`git ls-files --others --exclude-standard`, all `Added`) — matching
/// `test-affected.py`'s working-tree-inclusive scope.
fn diff_working_tree(repo_root: &Path) -> Result<Vec<ChangedFile>> {
    let tracked = run_git(
        repo_root,
        &[
            "diff",
            "--name-status",
            "-z",
            "--ignore-submodules=none",
            "HEAD",
        ],
    )?;
    if !tracked.status.success() {
        bail!(
            "git diff --name-status HEAD exited with {}: {}",
            tracked.status,
            String::from_utf8_lossy(&tracked.stderr).trim()
        );
    }
    let mut changed = parse_name_status(&tracked.stdout);

    let untracked = run_git(
        repo_root,
        &["ls-files", "-z", "--others", "--exclude-standard"],
    )?;
    if !untracked.status.success() {
        bail!(
            "git ls-files --others --exclude-standard exited with {}: {}",
            untracked.status,
            String::from_utf8_lossy(&untracked.stderr).trim()
        );
    }
    for path in untracked
        .stdout
        .split(|b| *b == 0)
        .filter(|s| !s.is_empty())
    {
        changed.push(ChangedFile {
            path: path_from_bytes(path),
            status: ChangeStatus::Added,
        });
    }
    Ok(changed)
}

/// Every changed path since `base_sha`, unioning committed, uncommitted, and untracked
/// changes. A path present in both diffs keeps BOTH entries (only exact duplicates collapse):
/// the later working-tree entry may be a delete or rename that must not be masked by an
/// earlier committed edit, and the committed entry may carry rename old/new paths the
/// working-tree one lacks. Consumers treat each entry independently, so keeping both is a
/// superset, never a loss. `Ok(None)` when `diff_base_head` can't establish common history.
pub fn diff_changed_files(repo_root: &Path, base_sha: &str) -> Result<Option<Vec<ChangedFile>>> {
    let Some(base_changes) = diff_base_head(repo_root, base_sha)? else {
        return Ok(None);
    };
    let working_tree = diff_working_tree(repo_root)?;

    let mut seen: std::collections::HashSet<ChangedFile> = std::collections::HashSet::new();
    let mut merged: Vec<ChangedFile> = Vec::new();
    for entry in base_changes.into_iter().chain(working_tree) {
        if seen.insert(entry.clone()) {
            merged.push(entry);
        }
    }
    merged.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Some(merged))
}

/// A tracked Go/Rust source or manifest that a sparse checkout (`skip-worktree`) leaves out of the
/// working tree. The model is built from the files on disk, so such a file's edges are missing.
fn sparse_excluded_source(repo_root: &Path) -> Option<PathBuf> {
    // Exit 1 with no output is git's "key not set"; any other failure leaves it unknown.
    let unknown = || Some(PathBuf::from("."));
    let Ok(configured) = run_git(repo_root, &["config", "--type=bool", "core.sparseCheckout"])
    else {
        return unknown();
    };
    match (configured.status.code(), configured.stdout.is_empty()) {
        (Some(1), true) => return None,
        (Some(0), _) => {}
        _ => return unknown(),
    }
    if String::from_utf8_lossy(&configured.stdout).trim() != "true" {
        return None;
    }
    let Ok(listing) = run_git(repo_root, &["ls-files", "-v", "-z"]) else {
        return unknown();
    };
    if !listing.status.success() {
        return unknown();
    }
    listing
        .stdout
        .split(|b| *b == 0)
        .filter_map(|entry| entry.strip_prefix(b"S "))
        .map(path_from_bytes)
        .find(|p| {
            matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("go" | "rs" | "toml" | "mod" | "work")
            )
        })
}

/// First changed path that is a submodule (gitlink, mode 160000 on either side), a nested
/// repository git reports as `dir/`, or `.gitmodules`. `git diff --name-status` does not show
/// modes, so `git diff --raw` supplies them.
fn changed_submodule(
    repo_root: &Path,
    base_sha: &str,
    changed: &[ChangedFile],
) -> Result<Option<PathBuf>> {
    if let Some(entry) = changed.iter().find(|e| {
        e.path.as_os_str().as_encoded_bytes().ends_with(b"/")
            || e.path.file_name().is_some_and(|n| n == ".gitmodules")
    }) {
        return Ok(Some(entry.path.clone()));
    }
    let range = format!("{base_sha}...HEAD");
    for rev in [range.as_str(), "HEAD"] {
        let output = run_git(
            repo_root,
            &[
                "diff",
                "--raw",
                "-z",
                "--no-renames",
                "--ignore-submodules=none",
                rev,
            ],
        )?;
        if !output.status.success() {
            bail!(
                "git diff --raw {rev} exited with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let mut tokens = output.stdout.split(|b| *b == 0);
        while let Some(meta) = tokens.next() {
            let Some(path) = tokens.next() else { break };
            let meta = String::from_utf8_lossy(meta);
            let mut modes = meta.trim_start_matches(':').split(' ');
            if modes.next() == Some("160000") || modes.next() == Some("160000") {
                return Ok(Some(path_from_bytes(path)));
            }
        }
    }
    Ok(None)
}

/// A bail-out for a diff entry the analysis cannot model: a status letter git reported that we
/// have no semantics for, or a path (either side of a rename) that is not valid UTF-8.
fn unanalyzable_change(changed: &[ChangedFile]) -> Option<BailOutReason> {
    for entry in changed {
        if let ChangeStatus::Unrecognized(status) = &entry.status {
            return Some(BailOutReason::UnrecognizedChange {
                path: entry.path.clone(),
                status: status.clone(),
            });
        }
        let old = match &entry.status {
            ChangeStatus::Renamed { old } => Some(old),
            _ => None,
        };
        if let Some(path) = std::iter::once(&entry.path)
            .chain(old)
            .find(|p| p.to_str().is_none())
        {
            return Some(BailOutReason::NonUtf8Path { path: path.clone() });
        }
    }
    None
}

/// Whether a single `-U0` diff hunk's text shows a `package` line changing to a
/// *different* identifier (not just re-touched) — the shared content check behind both
/// [`detect_package_clause_change`] (one file) and [`detect_package_clause_changes`]
/// (a whole batch).
fn package_clause_changed_in_diff_text(text: &str) -> bool {
    let mut removed_pkg: Option<&str> = None;
    let mut added_pkg: Option<&str> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("-package ") {
            removed_pkg = Some(rest.trim());
        } else if let Some(rest) = line.strip_prefix("+package ") {
            added_pkg = Some(rest.trim());
        }
    }
    matches!((removed_pkg, added_pkg), (Some(a), Some(b)) if a != b)
}

/// Runs `git diff -U0 <extra_args>`, bailing on a non-zero exit — the spawn-and-check
/// shared by [`detect_package_clause_change`] (one path) and
/// [`detect_package_clause_changes`] (a batch of paths), factored out so the two don't
/// duplicate the same error-handling block.
fn run_git_diff_u0(repo_root: &Path, extra_args: &[&str]) -> Result<String> {
    // Explicit prefixes/flags: user config (`diff.noprefix`, `diff.mnemonicPrefix`, an external
    // diff driver, colour) would otherwise change the header `split_diff_by_file` parses.
    let mut args: Vec<&str> = vec![
        "-c",
        "core.quotepath=false",
        "diff",
        "-U0",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--no-ext-diff",
        "--no-color",
        // `.gitattributes` `-diff`/`binary` would otherwise print "Binary files differ".
        "--text",
    ];
    args.extend_from_slice(extra_args);
    let output = run_git(repo_root, &args)?;
    if !output.status.success() {
        bail!(
            "git diff -U0 exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// A `Modified` `.go` file's diff hunk (base vs. working tree — covers both a committed
/// and an uncommitted edit) touched its own `package` line and the identifier actually
/// changed. A cheap content-level check on top of the same `git diff` machinery
/// `diff_changed_files` already establishes, not a full tree-sitter re-parse. Non-`.go`
/// files are never checked (Go-only v1 scope). Kept as a single-file entry point for
/// direct unit testing; `compute_affected`'s hot loop uses the batched
/// [`detect_package_clause_changes`] instead, to avoid one `git diff` spawn per file.
#[allow(dead_code)]
fn detect_package_clause_change(repo_root: &Path, base_sha: &str, path: &Path) -> Result<bool> {
    if !is_go_path(path) {
        return Ok(false);
    }
    let path_str = git_path_str(path);
    let text = run_git_diff_u0(repo_root, &[base_sha, "--", &path_str])?;
    Ok(package_clause_changed_in_diff_text(&text))
}

/// The path of a `diff --git a/<P> b/<P>` header for an in-place modification, where both sides
/// name the same `P`: found by length, so a path that itself contains ` b/` (`a b/z.go`) is read
/// whole. `None` for a git-quoted header (a path with a tab, quote or backslash) or any shape that
/// does not match, which the caller must treat as "unknown file", never as "no change".
fn header_path(header: &str) -> Option<String> {
    let rest = header.strip_prefix("diff --git ")?;
    let n = rest.len().checked_sub("a/ b/".len())? / 2;
    let path = rest.get(2..2 + n)?;
    (rest.len() == 2 * n + "a/ b/".len() && rest == format!("a/{path} b/{path}"))
        .then(|| path.to_string())
}

/// Splits a multi-file `git diff` payload into `(path, per_file_diff_text)` pairs, one per
/// `diff --git a/<path> b/<path>` header — recovers per-file hunks from the single batched
/// invocation [`detect_package_clause_changes`] makes instead of spawning `git diff` once
/// per file. `path` is read from the header's `b/`-side, present for every rename/modify
/// git emits here (this batch never sees a pure delete, since `compute_affected` only
/// passes `Modified` paths).
fn split_diff_by_file(diff: &str) -> Vec<(Option<String>, &str)> {
    const HEADER: &str = "diff --git ";
    let mut starts: Vec<usize> = Vec::new();
    if diff.starts_with(HEADER) {
        starts.push(0);
    }
    starts.extend(
        diff.match_indices(&format!("\n{HEADER}"))
            .map(|(i, _)| i + 1),
    );

    let mut result = Vec::new();
    for (idx, &start) in starts.iter().enumerate() {
        let end = starts.get(idx + 1).copied().unwrap_or(diff.len());
        let block = &diff[start..end];
        let header_end = block.find('\n').unwrap_or(block.len());
        let header = &block[..header_end];
        result.push((header_path(header), block));
    }
    result
}

/// Batched counterpart of [`detect_package_clause_change`]: one `git diff -U0 <base_sha>
/// -- path1 path2 ...` spawn covering every `.go` path in `paths` (non-`.go` entries are
/// filtered out, matching the single-file check's Go-only scope), instead of
/// `compute_affected`'s old N+1-subprocess loop. Returns the first path (in `paths`
/// order, not git's diff-output order) whose `package` clause changed, or `None`.
fn detect_package_clause_changes(
    repo_root: &Path,
    base_sha: &str,
    paths: &[PathBuf],
) -> Result<Option<PathBuf>> {
    let go_paths: Vec<&PathBuf> = paths.iter().filter(|p| is_go_path(p)).collect();
    if go_paths.is_empty() {
        return Ok(None);
    }

    let path_strs: Vec<String> = go_paths.iter().map(|p| git_path_str(p)).collect();
    let mut changed_paths: BTreeSet<String> = BTreeSet::new();
    let mut unattributed = false;
    for chunk in argv_chunks(&path_strs) {
        let mut extra_args: Vec<&str> = vec![base_sha, "--"];
        extra_args.extend(chunk.iter().map(String::as_str));
        let text = run_git_diff_u0(repo_root, &extra_args)?;
        for (path, block) in split_diff_by_file(&text) {
            if !package_clause_changed_in_diff_text(block) {
                continue;
            }
            match path {
                Some(path) => {
                    changed_paths.insert(path);
                }
                None => unattributed = true,
            }
        }
    }

    // A changed clause in a header we could not read still must not pass: name the first path.
    Ok(go_paths
        .into_iter()
        .find(|p| unattributed || changed_paths.contains(&git_path_str(p)))
        .cloned())
}

/// Splits `paths` into slices whose total length stays well under the OS argument limit
/// (`E2BIG` at ~2 MB on Linux, far less per argument), so a mass change never fails the spawn.
fn argv_chunks(paths: &[String]) -> impl Iterator<Item = &[String]> {
    const BUDGET: usize = 64 * 1024;
    let mut start = 0;
    std::iter::from_fn(move || {
        if start >= paths.len() {
            return None;
        }
        let mut end = start;
        let mut bytes = 0;
        while end < paths.len() && (end == start || bytes + paths[end].len() < BUDGET) {
            bytes += paths[end].len() + 1;
            end += 1;
        }
        let chunk = &paths[start..end];
        start = end;
        Some(chunk)
    })
}

/// Inverts `edges` (`from -> to`) into `to -> {from}` — the reverse adjacency
/// `reverse_bfs` walks. A `BTreeSet` value both dedupes multi-edge pairs (two import
/// statements between the same two packages) and gives deterministic iteration order.
pub(crate) fn build_reverse_adjacency(edges: &[ImportEdge]) -> BTreeMap<&str, BTreeSet<&str>> {
    let mut map: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for edge in edges {
        map.entry(edge.to.as_str())
            .or_default()
            .insert(edge.from.as_str());
    }
    map
}

/// Visited-set-guarded BFS from `seeds` over the reverse adjacency, returning the full
/// transitive closure of importers (not just direct ones). The seeds themselves are
/// always included in the result — a changed package is always "affected," even with no
/// importers at all. Terminates on a cyclic import graph (an explicit `visited` set is
/// carried from the first step, not bolted on after the fact).
pub(crate) fn reverse_bfs(
    adjacency: &BTreeMap<&str, BTreeSet<&str>>,
    seeds: &BTreeSet<String>,
) -> BTreeSet<String> {
    let mut visited: BTreeSet<String> = seeds.clone();
    let mut queue: VecDeque<String> = seeds.iter().cloned().collect();
    while let Some(node) = queue.pop_front() {
        if let Some(importers) = adjacency.get(node.as_str()) {
            for &importer in importers {
                if visited.insert(importer.to_string()) {
                    queue.push_back(importer.to_string());
                }
            }
        }
    }
    visited
}

/// One-time reverse index over `ArchModel.packages`, built once per `compute_affected`
/// call so `resolve_changed_packages`/`resolve_removed_path` do an O(1) map lookup per
/// changed file instead of each re-running `ArchModel::package_for_file`'s linear scan
/// over every package's file list — the difference between O(changed_files) and
/// O(changed_files * total_repo_files) once a repo has any real size to it.
struct PackageIndex<'a> {
    /// Exact file path -> owning package key, mirroring `package_for_file`. Used by
    /// [`resolve_changed_packages`] for `Added`/`Modified`/`Renamed` (new-side) paths,
    /// which still exist on disk.
    by_file: HashMap<&'a Path, &'a str>,
    /// A file's parent directory -> owning package key. Used by [`resolve_removed_path`]
    /// for a `Deleted`/`Renamed`-away path, which no longer exists on disk and so can't
    /// be looked up by exact file path — only by whether its old directory still holds
    /// any surviving file.
    by_dir: HashMap<&'a Path, &'a str>,
}

impl<'a> PackageIndex<'a> {
    fn build(model: &'a ArchModel) -> Self {
        let mut by_file = HashMap::new();
        let mut by_dir = HashMap::new();
        for pkg in model.packages.values() {
            for file in &pkg.files {
                by_file.insert(file.as_path(), pkg.path.as_str());
                if let Some(parent) = file.parent() {
                    by_dir.entry(parent).or_insert(pkg.path.as_str());
                }
            }
        }
        Self { by_file, by_dir }
    }
}

/// Maps every `Added`/`Modified`/`Renamed` (new-side path) entry to its package key via
/// `index`, silently skipping any entry with no matching entry (unsupported extension, or
/// excluded by `SKIP_DIRS` — e.g. `vendor/`). `Deleted` entries and a `Renamed` entry's
/// *old*-side path are handled separately by [`resolve_removed_path`], called directly
/// from `compute_affected`.
fn resolve_changed_packages(
    changed: &[ChangedFile],
    repo_root: &Path,
    index: &PackageIndex,
) -> BTreeSet<String> {
    changed
        .iter()
        .filter(|entry| !matches!(entry.status, ChangeStatus::Deleted))
        .filter_map(|entry| {
            index
                .by_file
                .get(repo_root.join(&entry.path).as_path())
                .map(|pkg| pkg.to_string())
        })
        .collect()
}

/// For a `Deleted` path or a `Renamed` entry's old-side path: does the package that used
/// to live at `old_path`'s directory still exist in the working-tree `ArchModel` (some
/// other file in that directory survives)? Returns `Some(key)` if so (added to the seed
/// set as a changed package — no bail-out, its continued existence is directly
/// observable); `None` if the directory has no surviving recognized-language files at
/// all (the package was fully removed — caller bails out per ADR-001).
fn resolve_removed_path(repo_root: &Path, old_path: &Path, index: &PackageIndex) -> Option<String> {
    let abs = repo_root.join(old_path);
    let parent = abs.parent()?;
    index.by_dir.get(parent).map(|pkg| pkg.to_string())
}

/// First bail-out glob (from `globs`, e.g. `AffectedConfig::bail_out_globs_for(..)`) matched
/// by any changed path, cheaply checked before any graph-walk work. First-match wins — the
/// specific matched glob is only for the debuggability message on stderr, not decision logic.
/// A path under an ignored/fixture directory (`testdata/`, `vendor/`, ...) never matches a glob
/// in `manifest_globs`: a fixture's `go.mod`/`Cargo.lock` is not the repo's own.
fn matches_any_bail_out_glob(
    changed: &[ChangedFile],
    globs: &[String],
    manifest_globs: &[&str],
) -> Option<(String, PathBuf)> {
    // Compiled once: a mass change tests every path against every glob.
    let compiled: Vec<_> = globs
        .iter()
        .map(|glob| {
            (
                glob,
                manifest_globs.contains(&glob.as_str()),
                crate::glob::compile_single(glob),
            )
        })
        .collect();
    for entry in changed {
        let path_str = git_path_str(&entry.path);
        let fixture = crate::affected_lang::is_fixture_path(&entry.path);
        for (glob, is_manifest_glob, matches) in &compiled {
            if fixture && *is_manifest_glob {
                continue;
            }
            if matches(&path_str) {
                return Some(((*glob).clone(), entry.path.clone()));
            }
        }
    }
    None
}

/// Orchestrates the whole `affected` computation: diff `base` against the working tree,
/// check for an unbounded-blast-radius bail-out, resolve the changed files to a seed
/// package set, and reverse-BFS the transitive closure of importers. See this module's
/// doc comment and `plan.md`'s Domain Glossary for the full contract; in short:
///
/// - An unresolvable `--base` (or `repo_root` not being a git repo at all) is a hard
///   `Err` — no diff was ever computed, so neither a package list nor `__ALL__` means
///   anything.
/// - A diff that *was* computed but can't safely be narrowed (an unbounded-blast-radius
///   glob match, a fully-removed package, a `package`-clause change without a rename, or
///   no common history with `base`) is `Ok(AffectedResult::BailOut(_))`.
/// - Otherwise, `Ok(AffectedResult::Packages(_))` — possibly empty, a valid, successful
///   answer distinct from a bail-out.
#[cfg(test)]
pub fn compute_affected(
    repo_root: &Path,
    base: &str,
    config: &AffectedConfig,
) -> Result<AffectedResult> {
    compute_affected_for(repo_root, base, config, AffectedLang::Auto)
}

/// Which languages `affected` analyzes. `Auto` (the default) runs every language detected from
/// its manifests (`affected_lang.rs`) and merges the results; `Go` / `Rust` force one language,
/// so a `go test $(...)` or `cargo test -p` pipeline never sees the other's names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum AffectedLang {
    #[default]
    Auto,
    Go,
    Rust,
}

/// `compute_affected` restricted to one language's package universe (see [`AffectedLang`]).
pub fn compute_affected_for(
    repo_root: &Path,
    base: &str,
    config: &AffectedConfig,
    lang: AffectedLang,
) -> Result<AffectedResult> {
    let repo_root = repo_toplevel(repo_root)?;
    let base_sha = resolve_base_sha(&repo_root, base)?;

    // Past this point a git failure is not "no answer" (the base resolved): print `__ALL__`.
    let git_failed = |err: anyhow::Error| {
        AffectedResult::BailOut(BailOutReason::GitFailed {
            detail: format!("{err:#}"),
        })
    };
    let changed = match diff_changed_files(&repo_root, &base_sha) {
        Ok(Some(changed)) => changed,
        Ok(None) => {
            return Ok(AffectedResult::BailOut(
                BailOutReason::ShallowCloneOrNoCommonHistory,
            ));
        }
        Err(err) => return Ok(git_failed(err)),
    };

    if changed.is_empty() {
        return Ok(AffectedResult::Packages(Vec::new()));
    }
    if let Some(reason) = unanalyzable_change(&changed) {
        return Ok(AffectedResult::BailOut(reason));
    }
    if let Some(path) = sparse_excluded_source(&repo_root) {
        return Ok(AffectedResult::BailOut(BailOutReason::SparseCheckout {
            path,
        }));
    }
    match changed_submodule(&repo_root, &base_sha, &changed) {
        Ok(Some(path)) => {
            return Ok(AffectedResult::BailOut(BailOutReason::SubmoduleChanged {
                path,
            }));
        }
        Ok(None) => {}
        Err(err) => return Ok(git_failed(err)),
    }

    let all_files = crate::check::walk_and_collect_files(&repo_root)
        .with_context(|| format!("walking {}", repo_root.display()))?;
    let crates = rust_scope(&repo_root, &changed, lang);
    let go = go_scope(&repo_root, &all_files, &changed, lang, crates.is_some());

    let globs = config.bail_out_globs_for(go.is_some(), crates.is_some());
    let manifest_globs: Vec<&str> = crate::config::GO_BAIL_OUT_GLOBS
        .iter()
        .chain(crate::config::RUST_BAIL_OUT_GLOBS)
        .copied()
        .collect();
    if let Some((glob, path)) = matches_any_bail_out_glob(&changed, &globs, &manifest_globs) {
        return Ok(AffectedResult::BailOut(BailOutReason::GlobMatched {
            glob,
            path,
        }));
    }

    if go.is_some()
        && let Some(path) = changed
            .iter()
            .flat_map(|e| {
                let old = match &e.status {
                    ChangeStatus::Renamed { old } => Some(old),
                    _ => None,
                };
                std::iter::once(&e.path).chain(old)
            })
            .find(|p| is_vendored_go(p))
    {
        return Ok(AffectedResult::BailOut(BailOutReason::VendorChanged {
            path: path.clone(),
        }));
    }

    let mut affected = BTreeSet::new();
    if let Some(scope) = &go {
        let modified_paths: Vec<PathBuf> = changed
            .iter()
            .filter(|entry| entry.status == ChangeStatus::Modified)
            .filter(|entry| scope.owns(&entry.path))
            .map(|entry| entry.path.clone())
            .collect();
        match detect_package_clause_changes(&repo_root, &base_sha, &modified_paths) {
            Ok(Some(path)) => {
                return Ok(AffectedResult::BailOut(
                    BailOutReason::PackageClauseChanged { path },
                ));
            }
            Ok(None) => {}
            Err(err) => return Ok(git_failed(err)),
        }
        let crate_dirs = crates
            .as_deref()
            .map(crate::affected_rust::crate_dirs)
            .unwrap_or_default();
        match go_affected(&repo_root, &changed, scope, &crate_dirs)? {
            AffectedResult::Packages(pkgs) => affected.extend(pkgs),
            bail @ AffectedResult::BailOut(_) => return Ok(bail),
        }
    }
    if let Some(crates) = &crates {
        let base_manifests = base_manifest_texts(&repo_root, &base_sha, &changed);
        match crate::affected_rust::affected_in(crates, &changed, &base_manifests) {
            Ok(names) => affected.extend(names),
            Err(reason) => return Ok(AffectedResult::BailOut(reason)),
        }
    }
    Ok(AffectedResult::Packages(affected.into_iter().collect()))
}

/// Base-ref text of every deleted `Cargo.toml` (falling back to `HEAD`), so a removed
/// standalone `[workspace]` crate can still be recognised as a package.
fn base_manifest_texts(
    repo_root: &Path,
    base_sha: &str,
    changed: &[ChangedFile],
) -> BTreeMap<PathBuf, String> {
    let mut out = BTreeMap::new();
    for path in crate::affected_rust::removed_manifests(changed) {
        for rev in [base_sha, "HEAD"] {
            let spec = format!("{rev}:{}", git_path_str(&path));
            if let Ok(o) = run_git(repo_root, &["show", &spec])
                && o.status.success()
            {
                out.insert(
                    path.clone(),
                    String::from_utf8_lossy(&o.stdout).into_owned(),
                );
                break;
            }
        }
    }
    out
}

/// The Go analyzer's input: the `.go` files it models.
struct GoScope {
    tree: crate::affected_lang::GoTree,
}

impl GoScope {
    /// Whether repo-relative `rel` is a `.go` file the analyzer owns (testdata/vendor never).
    fn owns(&self, rel: &Path) -> bool {
        self.tree.owns(rel)
    }
}

/// `Some` when the Go analyzer should run: forced; a `go.mod`/`go.work` exists outside ignored
/// dirs (or the diff deletes one); the diff touches a `.go` source file; or, with no Rust crate
/// either, `.go` files exist with no manifest at all (GOPATH-style). See [`crate::affected_lang`] for what counts as a manifest.
fn go_scope(
    repo_root: &Path,
    all_files: &[PathBuf],
    changed: &[ChangedFile],
    lang: AffectedLang,
    rust_present: bool,
) -> Option<GoScope> {
    if lang == AffectedLang::Rust {
        return None;
    }
    let tree = crate::affected_lang::GoTree::load(repo_root, all_files);
    let scope = GoScope { tree };
    if lang == AffectedLang::Go {
        return Some(scope);
    }
    let has_manifest = scope.tree.has_manifest() || removes_go_manifest(changed);
    // A `.go` file in the diff keeps the GOPATH-style Go model on even beside a crate:
    // dropping it would attribute a real Go change to the enclosing crate or to nothing.
    // Go fixtures under `testdata/` only matter on their own: beside a Rust crate they are that
    // crate's files.
    let go_in_diff = touches_go_source(changed, &scope)
        || (!rust_present && changed.iter().any(touches_testdata_go));
    (has_manifest || go_in_diff || (!rust_present && !scope.tree.sources.is_empty()))
        .then_some(scope)
}

/// Whether `entry` (either side of a rename) is a Go source or module file under `testdata/`.
fn touches_testdata_go(entry: &ChangedFile) -> bool {
    let old = match &entry.status {
        ChangeStatus::Renamed { old } => Some(old.as_path()),
        _ => None,
    };
    std::iter::once(entry.path.as_path())
        .chain(old)
        .any(|p| testdata_owner(p).is_some() && is_go_artifact(p))
}

/// Any file under a `vendor/` directory: assembly, headers, embedded data and licences belong to
/// no modelled package, yet change what the importers build.
fn is_vendored_go(path: &Path) -> bool {
    // `cargo vendor` output shares the directory name; it is not Go.
    let rust = path.extension().is_some_and(|e| e == "rs")
        || path
            .file_name()
            .is_some_and(|n| n == "Cargo.toml" || n == "Cargo.lock" || n == ".cargo-checksum.json");
    path.components().any(|c| c.as_os_str() == "vendor") && !rust
}

/// A `.go` file or a Go module/workspace manifest.
fn is_go_artifact(path: &Path) -> bool {
    is_go_path(path)
        || matches!(
            path.file_name().and_then(|n| n.to_str()),
            Some("go.mod" | "go.sum" | "go.work" | "go.work.sum")
        )
}

/// Whether the diff touches (either side of a rename) a `.go` file the Go analyzer owns.
fn touches_go_source(changed: &[ChangedFile], scope: &GoScope) -> bool {
    changed.iter().any(|entry| {
        scope.owns(&entry.path)
            || matches!(&entry.status, ChangeStatus::Renamed { old } if scope.owns(old))
    })
}

/// Whether the diff deletes (or renames away) a non-fixture `go.mod`/`go.work`: Go existed at
/// `base` even if no module survives, so its manifest globs must still fire.
fn removes_go_manifest(changed: &[ChangedFile]) -> bool {
    changed.iter().any(|entry| {
        let removed: Vec<&Path> = match &entry.status {
            ChangeStatus::Deleted => vec![&entry.path],
            ChangeStatus::Renamed { old } => vec![old],
            _ => vec![],
        };
        removed.iter().any(|p| {
            matches!(
                p.file_name().and_then(|n| n.to_str()),
                Some("go.mod" | "go.work")
            ) && !crate::affected_lang::is_fixture_path(p)
        })
    })
}

/// `Some(crates)` when the Cargo analyzer should run: forced, or the repo has a crate, or the
/// diff removes a manifest (the last crate was deleted, which must still bail out).
fn rust_scope(
    repo_root: &Path,
    changed: &[ChangedFile],
    lang: AffectedLang,
) -> Option<Vec<crate::affected_rust::CrateDir>> {
    if lang == AffectedLang::Go {
        return None;
    }
    let crates = crate::affected_rust::load_crates(repo_root);
    let present = !crates.is_empty() || crate::affected_rust::removes_manifest(changed);
    (lang == AffectedLang::Rust || present).then_some(crates)
}

/// A changed `.go` file the model dropped (parse error, merge-conflict markers, `Code generated`
/// header, `_test` package, ...) still belongs to its directory's package: seeds it from a
/// sibling file's package, else from the module-relative import path. Returns the first path
/// whose package cannot be derived (no sibling, no `go.mod`), for the caller to bail out on.
fn seed_unmodelled_go_files(
    repo_root: &Path,
    changed: &[ChangedFile],
    scope: &GoScope,
    index: &PackageIndex,
    seeds: &mut BTreeSet<String>,
) -> Option<PathBuf> {
    for entry in changed {
        let abs = repo_root.join(&entry.path);
        if matches!(entry.status, ChangeStatus::Deleted)
            || !scope.owns(&entry.path)
            || index.by_file.contains_key(abs.as_path())
        {
            continue;
        }
        let dir = abs.parent()?;
        let key = index
            .by_dir
            .get(dir)
            .map(|k| (*k).to_string())
            .or_else(|| crate::import_graph::go_import_path_for_dir(repo_root, dir));
        match key {
            Some(key) => {
                seeds.insert(key);
            }
            None => return Some(entry.path.clone()),
        }
    }
    None
}

/// Go packages affected by `changed` within `scope`: reverse import closure of the changed
/// packages, or a bail-out for a fully removed package.
fn go_affected(
    repo_root: &Path,
    changed: &[ChangedFile],
    scope: &GoScope,
    crate_dirs: &[PathBuf],
) -> Result<AffectedResult> {
    let model = arch_model::build_model_from_files(
        repo_root,
        &scope.tree.sources,
        &PruneConfig {
            include_private: true,
        },
    )?;

    let index = PackageIndex::build(&model);
    let mut seeds = resolve_changed_packages(changed, repo_root, &index);
    if let Some(path) = seed_unmodelled_go_files(repo_root, changed, scope, &index, &mut seeds) {
        return Ok(AffectedResult::BailOut(BailOutReason::UnmappableGoFile {
            path,
        }));
    }

    // `testdata/` is never a package, but its package's tests read it: re-test that package.
    for entry in changed {
        let old = match &entry.status {
            ChangeStatus::Renamed { old } => Some(old.as_path()),
            _ => None,
        };
        for path in std::iter::once(entry.path.as_path()).chain(old) {
            let Some(dir) = testdata_owner(path) else {
                continue;
            };
            if let Some(pkg) = index.by_dir.get(repo_root.join(&dir).as_path()) {
                seeds.insert(pkg.to_string());
            } else if is_go_artifact(path)
                && !crate_dirs.iter().any(|c| path.starts_with(c))
                && !scope.tree.has_manifest()
                && scope.tree.sources.is_empty()
            {
                return Ok(AffectedResult::BailOut(BailOutReason::UnownedTestdata {
                    path: path.to_path_buf(),
                }));
            }
        }
    }

    for entry in changed {
        let old_path = match &entry.status {
            ChangeStatus::Deleted => Some(entry.path.clone()),
            ChangeStatus::Renamed { old } => Some(old.clone()),
            ChangeStatus::Added | ChangeStatus::Modified | ChangeStatus::Unrecognized(_) => None,
        };
        // A deleted/renamed-away file that was never part of a Go package (a doc, a fixture, a
        // `.go` file in a `testdata/` module) must not read as a removed package: that would
        // turn an everyday edit into an unnecessary `__ALL__`.
        let old_path = old_path.filter(|p| scope.owns(p));
        if let Some(old_path) = old_path {
            match resolve_removed_path(repo_root, &old_path, &index) {
                Some(key) => {
                    seeds.insert(key);
                }
                None => {
                    return Ok(AffectedResult::BailOut(
                        BailOutReason::PackageFullyRemoved { path: old_path },
                    ));
                }
            }
        }
    }

    // `package X_test` files are not in the shared graph, but their imports are test dependencies
    // of the package in their directory: a change to what they import must re-test it.
    let mut edges = model.import_edges.clone();
    edges.extend(external_test_edges(repo_root, scope, &index));
    let adjacency = build_reverse_adjacency(&edges);
    Ok(AffectedResult::Packages(
        reverse_bfs(&adjacency, &seeds).into_iter().collect(),
    ))
}

/// Edges from a package to the in-repo packages its external-test (`package X_test`) files import.
fn external_test_edges(repo_root: &Path, scope: &GoScope, index: &PackageIndex) -> Vec<ImportEdge> {
    let known: BTreeSet<&str> = index.by_file.values().copied().collect();
    crate::import_graph::go_external_test_imports(repo_root, &scope.tree.sources)
        .into_iter()
        .filter(|(from, to, _, _)| from != to && known.contains(to.as_str()))
        .map(|(from, to, line, file)| ImportEdge {
            from,
            to,
            file,
            line,
        })
        .collect()
}

/// The directory holding the first `testdata` component of `path` (`p` for `p/testdata/x.go`).
fn testdata_owner(path: &Path) -> Option<PathBuf> {
    let mut owner = PathBuf::new();
    for component in path.components() {
        if component.as_os_str() == "testdata" {
            return Some(owner);
        }
        owner.push(component);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    struct TempGitRepo {
        dir: crate::test_dir::TestDir,
    }

    impl TempGitRepo {
        fn new(name: &str) -> Self {
            let dir = crate::test_dir::TestDir::new(&format!("kibitzer-affected-test-{name}-"));
            Self::run(&dir, &["init", "-q", "-b", "main"]);
            Self::run(&dir, &["config", "user.email", "test@example.com"]);
            Self::run(&dir, &["config", "user.name", "test"]);
            // A user-global ignore file (`target`, `venv`, ...) must not hide fixture files.
            Self::run(&dir, &["config", "core.excludesFile", "/dev/null"]);
            Self { dir }
        }

        fn run(dir: &Path, args: &[&str]) -> std::process::Output {
            let output = Command::new("git")
                .args(args)
                .env("GIT_AUTHOR_NAME", "test")
                .env("GIT_AUTHOR_EMAIL", "test@example.com")
                .env("GIT_COMMITTER_NAME", "test")
                .env("GIT_COMMITTER_EMAIL", "test@example.com")
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            output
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
            String::from_utf8_lossy(&Self::run(&self.dir, &["rev-parse", "HEAD"]).stdout)
                .trim()
                .to_string()
        }
    }

    fn go_mod_fixture(repo: &TempGitRepo) {
        repo.write("go.mod", "module example.com/app\n\ngo 1.21\n");
    }

    // --- resolve_base_sha -----------------------------------------------------------

    #[test]
    fn resolve_base_sha_returns_sha_matching_git_rev_parse_when_ref_resolves() {
        let repo = TempGitRepo::new("resolve-ok");
        go_mod_fixture(&repo);
        repo.commit_all("init");
        let expected = repo.head_sha();

        let sha = resolve_base_sha(&repo.dir, "main").unwrap();

        assert_eq!(sha, expected);
    }

    #[test]
    fn resolve_base_sha_accepts_a_commit_message_search_and_a_tag_and_rejects_a_blob() {
        let repo = TempGitRepo::new("resolve-search");
        go_mod_fixture(&repo);
        repo.commit_all("first marker-zeta");
        let first = repo.head_sha();
        repo.write("a/a.go", "package a\n");
        repo.commit_all("second");
        TempGitRepo::run(&repo.dir, &["tag", "-a", "-m", "t", "v1", &first]);
        assert_eq!(resolve_base_sha(&repo.dir, ":/marker-zeta").unwrap(), first);
        assert_eq!(resolve_base_sha(&repo.dir, "v1").unwrap(), first);
        assert!(resolve_base_sha(&repo.dir, "HEAD:go.mod").is_err());
    }

    #[test]
    fn resolve_base_sha_returns_err_naming_the_ref_when_ref_is_unresolvable() {
        let repo = TempGitRepo::new("resolve-err");
        go_mod_fixture(&repo);
        repo.commit_all("init");

        let err = resolve_base_sha(&repo.dir, "totally-not-a-ref").unwrap_err();

        assert!(err.to_string().contains("totally-not-a-ref"));
    }

    // --- diff_changed_files -----------------------------------------------------------

    #[test]
    fn diff_changed_files_detects_pure_rename_as_renamed_not_delete_add() {
        let repo = TempGitRepo::new("rename");
        go_mod_fixture(&repo);
        repo.write("a/foo.go", "package a\n\nfunc F() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        std::fs::create_dir_all(repo.dir.join("b")).unwrap();
        TempGitRepo::run(&repo.dir, &["mv", "a/foo.go", "b/foo.go"]);
        repo.commit_all("rename");

        let changed = diff_changed_files(&repo.dir, &base).unwrap().unwrap();

        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].path, PathBuf::from("b/foo.go"));
        assert_eq!(
            changed[0].status,
            ChangeStatus::Renamed {
                old: PathBuf::from("a/foo.go")
            }
        );
    }

    #[test]
    fn diff_changed_files_unions_committed_uncommitted_and_untracked_changes_without_duplicates() {
        let repo = TempGitRepo::new("union");
        go_mod_fixture(&repo);
        repo.write("x/x.go", "package x\n\nfunc X() {}\n");
        repo.write("y/y.go", "package y\n\nfunc Y() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        repo.write("x/x.go", "package x\n\nfunc X() { println(1) }\n");
        repo.commit_all("committed change");

        repo.write("y/y.go", "package y\n\nfunc Y() { println(1) }\n");
        repo.write("z/z.go", "package z\n\nfunc Z() {}\n");

        let changed = diff_changed_files(&repo.dir, &base).unwrap().unwrap();

        let paths: BTreeSet<PathBuf> = changed.iter().map(|c| c.path.clone()).collect();
        assert_eq!(
            paths,
            BTreeSet::from([
                PathBuf::from("x/x.go"),
                PathBuf::from("y/y.go"),
                PathBuf::from("z/z.go"),
            ])
        );
    }

    #[test]
    fn diff_changed_files_returns_none_when_base_shares_no_common_history() {
        let repo = TempGitRepo::new("shallow");
        go_mod_fixture(&repo);
        repo.commit_all("init");

        // An orphan branch shares no history with `main` — the same shape as a
        // shallow clone missing `base_sha`'s history.
        TempGitRepo::run(&repo.dir, &["checkout", "-q", "--orphan", "orphan"]);
        repo.write("orphan.go", "package orphan\n");
        repo.commit_all("orphan root");
        let orphan_sha = repo.head_sha();
        TempGitRepo::run(&repo.dir, &["checkout", "-q", "main"]);

        let result = diff_changed_files(&repo.dir, &orphan_sha).unwrap();

        assert!(result.is_none());
    }

    // --- build_reverse_adjacency / reverse_bfs ----------------------------------------

    fn edge(from: &str, to: &str) -> ImportEdge {
        ImportEdge {
            from: from.to_string(),
            to: to.to_string(),
            file: PathBuf::from("f.go"),
            line: 1,
        }
    }

    #[test]
    fn build_reverse_adjacency_groups_multiple_importers_under_one_key() {
        let edges = vec![edge("a", "b"), edge("c", "b")];
        let map = build_reverse_adjacency(&edges);
        assert_eq!(
            map.get("b").cloned().unwrap_or_default(),
            BTreeSet::from(["a", "c"])
        );
    }

    #[test]
    fn build_reverse_adjacency_omits_a_package_with_no_importers() {
        let edges = vec![edge("a", "b")];
        let map = build_reverse_adjacency(&edges);
        assert_eq!(map.get("a"), None);
    }

    #[test]
    fn reverse_bfs_terminates_on_a_two_package_import_cycle_and_visits_both_packages() {
        let edges = vec![edge("a", "b"), edge("b", "a")];
        let adjacency = build_reverse_adjacency(&edges);
        let result = reverse_bfs(&adjacency, &BTreeSet::from(["a".to_string()]));
        assert_eq!(result, BTreeSet::from(["a".to_string(), "b".to_string()]));
    }

    #[test]
    fn reverse_bfs_returns_full_transitive_closure_for_a_linear_import_chain() {
        // a -> b -> c -> d
        let edges = vec![edge("a", "b"), edge("b", "c"), edge("c", "d")];
        let adjacency = build_reverse_adjacency(&edges);
        let result = reverse_bfs(&adjacency, &BTreeSet::from(["d".to_string()]));
        assert_eq!(
            result,
            BTreeSet::from(["a", "b", "c", "d"].map(String::from))
        );
    }

    #[test]
    fn reverse_bfs_returns_only_the_seed_when_seed_package_has_no_importers() {
        let edges = vec![edge("a", "b")];
        let adjacency = build_reverse_adjacency(&edges);
        let result = reverse_bfs(&adjacency, &BTreeSet::from(["a".to_string()]));
        assert_eq!(result, BTreeSet::from(["a".to_string()]));
    }

    // --- detect_package_clause_change -------------------------------------------------

    #[test]
    fn detect_package_clause_change_true_when_package_line_changes_uncommitted() {
        let repo = TempGitRepo::new("pkg-change");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package foo\n\nfunc F() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        repo.write("a/a.go", "package bar\n\nfunc F() {}\n");

        let changed = detect_package_clause_change(&repo.dir, &base, Path::new("a/a.go")).unwrap();
        assert!(changed);
    }

    #[test]
    fn detect_package_clause_change_false_for_an_ordinary_body_edit() {
        let repo = TempGitRepo::new("pkg-no-change");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package foo\n\nfunc F() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        repo.write("a/a.go", "package foo\n\nfunc F() { println(1) }\n");

        let changed = detect_package_clause_change(&repo.dir, &base, Path::new("a/a.go")).unwrap();
        assert!(!changed);
    }

    #[test]
    fn detect_package_clause_change_skipped_for_a_non_go_file() {
        let repo = TempGitRepo::new("pkg-non-go");
        go_mod_fixture(&repo);
        repo.write("README.md", "package unrelated\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        repo.write("README.md", "package something-else\n");

        let changed =
            detect_package_clause_change(&repo.dir, &base, Path::new("README.md")).unwrap();
        assert!(!changed);
    }

    // --- compute_affected: end-to-end orchestration -----------------------------------

    #[test]
    fn compute_affected_returns_packages_including_transitive_importer_of_the_changed_file() {
        let repo = TempGitRepo::new("e2e-happy");
        go_mod_fixture(&repo);
        repo.write("widget/widget.go", "package widget\n\nfunc Widget() {}\n");
        repo.write(
            "consumer/consumer.go",
            "package consumer\n\nimport \"example.com/app/widget\"\n\nfunc C() { widget.Widget() }\n",
        );
        repo.commit_all("init");
        let base = repo.head_sha();

        repo.write(
            "widget/widget.go",
            "package widget\n\nfunc Widget() { println(1) }\n",
        );
        repo.commit_all("edit widget");

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();

        match result {
            AffectedResult::Packages(pkgs) => {
                assert!(pkgs.contains(&"example.com/app/widget".to_string()));
                assert!(pkgs.contains(&"example.com/app/consumer".to_string()));
            }
            other => panic!("expected Packages, got {other:?}"),
        }
    }

    #[test]
    fn compute_affected_returns_empty_packages_for_a_clean_diff() {
        let repo = TempGitRepo::new("e2e-empty");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n\nfunc A() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();

        assert_eq!(result, AffectedResult::Packages(Vec::new()));
    }

    #[test]
    fn compute_affected_returns_glob_matched_bail_out_when_go_mod_changes() {
        let repo = TempGitRepo::new("e2e-glob");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n\nfunc A() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        repo.write("go.mod", "module example.com/app\n\ngo 1.22\n");
        repo.write("a/a.go", "package a\n\nfunc A() { println(1) }\n");
        repo.commit_all("bump go.mod");

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();

        assert!(matches!(
            result,
            AffectedResult::BailOut(BailOutReason::GlobMatched { .. })
        ));
    }

    #[test]
    fn compute_affected_returns_glob_matched_bail_out_for_a_repo_configured_extra_glob() {
        let repo = TempGitRepo::new("e2e-extra-glob");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n\nfunc A() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        repo.write("Makefile", "build:\n\techo hi\n");
        repo.write("a/a.go", "package a\n\nfunc A() { println(1) }\n");
        repo.commit_all("touch Makefile");

        let config = AffectedConfig {
            extra_bail_out_globs: vec!["Makefile".to_string()],
        };
        let result = compute_affected(&repo.dir, &base, &config).unwrap();

        match result {
            AffectedResult::BailOut(BailOutReason::GlobMatched { glob, path }) => {
                assert_eq!(glob, "Makefile");
                assert_eq!(path, PathBuf::from("Makefile"));
            }
            other => panic!("expected GlobMatched bail-out for the extra glob, got {other:?}"),
        }
    }

    #[test]
    fn compute_affected_does_not_bail_out_when_a_rename_stays_within_the_same_package_directory() {
        let repo = TempGitRepo::new("e2e-rename-same-pkg");
        go_mod_fixture(&repo);
        repo.write("a/old_name.go", "package a\n\nfunc A() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        TempGitRepo::run(&repo.dir, &["mv", "a/old_name.go", "a/new_name.go"]);
        repo.commit_all("rename within package");

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();

        match result {
            AffectedResult::Packages(pkgs) => {
                assert!(pkgs.contains(&"example.com/app/a".to_string()));
            }
            other => panic!("expected Packages (no bail-out), got {other:?}"),
        }
    }

    #[test]
    fn compute_affected_returns_package_fully_removed_bail_out_when_a_rename_empties_the_old_package()
     {
        let repo = TempGitRepo::new("e2e-rename-empties-pkg");
        go_mod_fixture(&repo);
        repo.write("a/only.go", "package a\n\nfunc A() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        std::fs::create_dir_all(repo.dir.join("b")).unwrap();
        TempGitRepo::run(&repo.dir, &["mv", "a/only.go", "b/only.go"]);
        repo.commit_all("move to a different package, emptying the old one");

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();

        assert_eq!(
            result,
            AffectedResult::BailOut(BailOutReason::PackageFullyRemoved {
                path: PathBuf::from("a/only.go")
            })
        );
    }

    #[test]
    fn compute_affected_returns_package_fully_removed_bail_out_when_last_file_in_a_package_is_deleted()
     {
        let repo = TempGitRepo::new("e2e-removed");
        go_mod_fixture(&repo);
        repo.write("a/only.go", "package a\n\nfunc A() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        std::fs::remove_file(repo.dir.join("a/only.go")).unwrap();
        repo.commit_all("delete a");

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();

        assert_eq!(
            result,
            AffectedResult::BailOut(BailOutReason::PackageFullyRemoved {
                path: PathBuf::from("a/only.go")
            })
        );
    }

    #[test]
    fn compute_affected_does_not_bail_out_when_a_deleted_file_leaves_a_surviving_sibling_in_its_package()
     {
        let repo = TempGitRepo::new("e2e-sibling-survives");
        go_mod_fixture(&repo);
        repo.write("a/one_of_two.go", "package a\n\nfunc One() {}\n");
        repo.write("a/other.go", "package a\n\nfunc Other() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        std::fs::remove_file(repo.dir.join("a/one_of_two.go")).unwrap();
        repo.commit_all("delete one");

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();

        match result {
            AffectedResult::Packages(pkgs) => {
                assert!(pkgs.contains(&"example.com/app/a".to_string()));
            }
            other => panic!("expected Packages, got {other:?}"),
        }
    }

    /// Regression test for a real bug caught during Task 4.1.3's real-world validation
    /// against stapler-squad: deleting a Markdown file in a Go-free docs directory
    /// (`docs/bugs/open/BUG-086-....md`) was wrongly resolved as `PackageFullyRemoved`,
    /// because `resolve_removed_path` found no surviving `.go` file at that path — there
    /// never was one, since the deleted file itself was never Go source. Go-only v1
    /// scope means a non-`.go` delete/rename must never even reach the fully-removed
    /// check.
    #[test]
    fn compute_affected_does_not_bail_out_when_a_non_go_file_is_deleted_from_a_go_free_directory() {
        let repo = TempGitRepo::new("e2e-non-go-delete");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n\nfunc A() {}\n");
        repo.write("docs/bugs/open/BUG-086.md", "# a bug\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        std::fs::remove_file(repo.dir.join("docs/bugs/open/BUG-086.md")).unwrap();
        repo.commit_all("close bug");

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();

        assert_eq!(result, AffectedResult::Packages(Vec::new()));
    }

    #[test]
    fn compute_affected_returns_package_clause_changed_bail_out_for_a_modified_file_without_git_mv()
    {
        let repo = TempGitRepo::new("e2e-pkg-clause");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package foo\n\nfunc F() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        repo.write("a/a.go", "package bar\n\nfunc F() {}\n");
        repo.commit_all("silent package rename");

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();

        assert_eq!(
            result,
            AffectedResult::BailOut(BailOutReason::PackageClauseChanged {
                path: PathBuf::from("a/a.go")
            })
        );
    }

    #[test]
    fn compute_affected_returns_shallow_clone_bail_out_when_base_has_no_common_history() {
        let repo = TempGitRepo::new("e2e-shallow");
        go_mod_fixture(&repo);
        repo.commit_all("init");

        TempGitRepo::run(&repo.dir, &["checkout", "-q", "--orphan", "orphan"]);
        repo.write("orphan.go", "package orphan\n");
        repo.commit_all("orphan root");
        let orphan_sha = repo.head_sha();
        TempGitRepo::run(&repo.dir, &["checkout", "-q", "main"]);

        let result = compute_affected(&repo.dir, &orphan_sha, &AffectedConfig::default()).unwrap();

        assert_eq!(
            result,
            AffectedResult::BailOut(BailOutReason::ShallowCloneOrNoCommonHistory)
        );
    }

    #[test]
    fn compute_affected_returns_err_not_bail_out_for_an_unresolvable_base_ref() {
        let repo = TempGitRepo::new("e2e-bad-ref");
        go_mod_fixture(&repo);
        repo.commit_all("init");

        let result = compute_affected(&repo.dir, "does-not-exist-ref", &AffectedConfig::default());

        assert!(result.is_err());
    }

    #[test]
    fn compute_affected_returns_err_when_repo_root_is_not_a_git_repository() {
        let dir = crate::test_dir::TestDir::new("kibitzer-affected-not-a-repo-");

        let result = compute_affected(&dir, "main", &AffectedConfig::default());

        std::fs::remove_dir_all(&dir).ok();
        assert!(result.is_err());
    }

    /// Task 4.1.3a: a deliberately constructed multi-`go.mod` fixture mirroring
    /// stapler-squad's real layout (a root module plus `tuitest/`, `tools/scanner/`,
    /// `tools/lint/` nested modules), with the root module's `go.mod` `replace`-ing
    /// `tools/scanner` to a local path — the previously-untested gap the Tech Debt
    /// Disposition flagged (`import_graph.rs`'s `find_go_mod_upward` has no
    /// `replace`-directive parsing).
    ///
    /// Finding: `affected` resolves this correctly. `find_go_mod_upward` never reads
    /// `replace` directives at all — but it doesn't need to here, since kibitzer's
    /// import-edge resolution matches purely on the *literal import path string*
    /// against every package key discovered while walking the repo, independent of
    /// whether a `replace` directive produced that import path. As long as (as here,
    /// and as in stapler-squad's own real `tools/scanner`/`tools/lint` modules) the
    /// `replace`d module's own `go.mod` declares the same module path the importer
    /// writes in its `import` statement, the edge resolves and `reverse_bfs` finds the
    /// root module's dependent package. The gap would only bite for a `replace`
    /// pointing an import path at a module whose own declared `module` name *differs*
    /// from the import path written at the call site (an unusual, not-recommended Go
    /// module-graph shape) — not exercised here; recorded as still-accepted risk in
    /// `docs/affected-validation.md`.
    #[test]
    fn compute_affected_multi_module_fixture_with_replace_directive_finds_the_dependent_package() {
        let repo = TempGitRepo::new("multi-module");
        repo.write(
            "go.mod",
            "module example.com/app\n\ngo 1.21\n\nreplace example.com/app/tools/scanner => ./tools/scanner\n",
        );
        repo.write(
            "main.go",
            "package main\n\nimport \"example.com/app/tools/scanner\"\n\nfunc main() { scanner.Run() }\n",
        );
        repo.write(
            "tuitest/go.mod",
            "module example.com/app/tuitest\n\ngo 1.21\n",
        );
        repo.write("tuitest/tuitest.go", "package tuitest\n\nfunc Run() {}\n");
        repo.write(
            "tools/scanner/go.mod",
            "module example.com/app/tools/scanner\n\ngo 1.21\n",
        );
        repo.write(
            "tools/scanner/scanner.go",
            "package scanner\n\nfunc Run() {}\n",
        );
        repo.write(
            "tools/lint/go.mod",
            "module example.com/app/tools/lint\n\ngo 1.21\n",
        );
        repo.write("tools/lint/lint.go", "package lint\n\nfunc Run() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();

        repo.write(
            "tools/scanner/scanner.go",
            "package scanner\n\nfunc Run() { println(1) }\n",
        );
        repo.commit_all("edit scanner");

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();

        match result {
            AffectedResult::Packages(pkgs) => {
                assert!(pkgs.contains(&"example.com/app/tools/scanner".to_string()));
                assert!(
                    pkgs.contains(&"example.com/app".to_string()),
                    "expected the root module's dependent package to be found via the \
                     replace-directive import, got: {pkgs:?}"
                );
            }
            other => panic!("expected Packages, got {other:?}"),
        }
    }

    fn packages(result: AffectedResult) -> Vec<String> {
        match result {
            AffectedResult::Packages(p) => p,
            other => panic!("expected packages, got {other:?}"),
        }
    }

    fn crate_manifest(name: &str, deps: &str) -> String {
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n{deps}")
    }

    /// Commits `files`, then `edits`, and returns `(repo, base)` with `base` = the first commit.
    fn repo_with_edit(
        name: &str,
        files: &[(&str, &str)],
        edits: &[(&str, &str)],
    ) -> (TempGitRepo, String) {
        let repo = TempGitRepo::new(name);
        for (path, text) in files {
            repo.write(path, text);
        }
        repo.commit_all("init");
        let base = repo.head_sha();
        for (path, text) in edits {
            repo.write(path, text);
        }
        repo.commit_all("edit");
        (repo, base)
    }

    fn run(repo: &TempGitRepo, base: &str, lang: AffectedLang) -> AffectedResult {
        compute_affected_for(&repo.dir, base, &AffectedConfig::default(), lang).unwrap()
    }

    const GO_MOD: (&str, &str) = ("go.mod", "module example.com/app\n\ngo 1.21\n");
    const GO_EDIT: (&str, &str) = ("cmd/m.go", "package main\n\nfunc main() { println(1) }\n");
    const GO_SRC: (&str, &str) = ("cmd/m.go", "package main\n\nfunc main() {}\n");

    #[test]
    fn go_only_repo_reports_go_packages() {
        let (repo, base) = repo_with_edit("go-only", &[GO_MOD, GO_SRC], &[GO_EDIT]);
        let want = vec!["example.com/app/cmd".to_string()];
        assert_eq!(packages(run(&repo, &base, AffectedLang::Auto)), want);
    }

    #[test]
    fn rust_only_repo_reports_crates() {
        let manifest = crate_manifest("solo", "");
        let (repo, base) = repo_with_edit(
            "rust-only",
            &[("Cargo.toml", &manifest), ("src/lib.rs", "pub fn f() {}\n")],
            &[("src/lib.rs", "pub fn f() { let _ = 1; }\n")],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            vec!["solo".to_string()]
        );
    }

    #[test]
    fn root_go_module_with_nested_crate_unions_both_languages() {
        let manifest = crate_manifest("cli", "");
        let (repo, base) = repo_with_edit(
            "go-root-rust-nested",
            &[
                GO_MOD,
                GO_SRC,
                ("tools/cli/Cargo.toml", &manifest),
                ("tools/cli/src/lib.rs", "pub fn f() {}\n"),
            ],
            &[
                GO_EDIT,
                ("tools/cli/src/lib.rs", "pub fn f() { let _ = 1; }\n"),
            ],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            vec!["cli".to_string(), "example.com/app/cmd".to_string()]
        );
    }

    #[test]
    fn rust_only_diff_in_a_go_and_rust_repo_still_reports_the_crate() {
        let manifest = crate_manifest("cli", "");
        let (repo, base) = repo_with_edit(
            "rust-diff-in-mixed",
            &[
                GO_MOD,
                GO_SRC,
                ("cli/Cargo.toml", &manifest),
                ("cli/src/lib.rs", "pub fn f() {}\n"),
            ],
            &[("cli/src/lib.rs", "pub fn f() { let _ = 1; }\n")],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            vec!["cli".to_string()]
        );
    }

    #[test]
    fn root_cargo_workspace_with_nested_go_module_unions_both_languages() {
        let core = crate_manifest("core", "");
        let (repo, base) = repo_with_edit(
            "rust-root-go-nested",
            &[
                ("Cargo.toml", "[workspace]\nmembers = [\"core\"]\n"),
                ("core/Cargo.toml", &core),
                ("core/src/lib.rs", "pub fn f() {}\n"),
                ("server/go.mod", "module example.com/srv\n\ngo 1.21\n"),
                ("server/main.go", "package main\n"),
            ],
            &[
                ("core/src/lib.rs", "pub fn f() { let _ = 1; }\n"),
                ("server/main.go", "package main\n\nvar X = 1\n"),
            ],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            vec!["core".to_string(), "example.com/srv".to_string()]
        );
    }

    #[test]
    fn root_package_crate_with_nested_go_module_unions_both_languages() {
        // A non-Rust file under a crate dir seeds that crate (it may be an `include_str!` fixture),
        // so the root crate is reported alongside the Go package.
        let app = crate_manifest("app", "");
        let (repo, base) = repo_with_edit(
            "rust-pkg-go-nested",
            &[
                ("Cargo.toml", &app),
                ("src/lib.rs", "pub fn f() {}\n"),
                ("server/go.mod", "module example.com/srv\n\ngo 1.21\n"),
                ("server/main.go", "package main\n"),
            ],
            &[("server/main.go", "package main\n\nvar X = 1\n")],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            vec!["app".to_string(), "example.com/srv".to_string()]
        );
    }

    #[test]
    fn fixture_manifests_under_testdata_do_not_make_a_language_present() {
        let fx = crate_manifest("fx", "");
        let files = [
            ("testdata/fx/Cargo.toml", fx.as_str()),
            ("testdata/fx/src/lib.rs", "pub fn f() {}\n"),
            ("testdata/m/go.mod", "module example.com/m\n\ngo 1.21\n"),
            ("testdata/m/m.go", "package m\n"),
            ("README.md", "hi\n"),
        ];
        let (repo, base) = repo_with_edit(
            "testdata-rust-fixture",
            &files,
            &[("testdata/fx/src/lib.rs", "pub fn f() { let _ = 1; }\n")],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            Vec::<String>::new()
        );
        // A repo whose only Go is a fixture module cannot name what tests it: never empty.
        let (repo, base) = repo_with_edit(
            "testdata-go-fixture",
            &files,
            &[("testdata/m/m.go", "package m\n\nvar X = 1\n")],
        );
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(BailOutReason::UnownedTestdata { .. })
        ));
    }

    #[test]
    fn testdata_fixtures_inside_a_real_project_are_not_extra_roots() {
        let fx = crate_manifest("fx", "");
        let (repo, base) = repo_with_edit(
            "testdata-in-go",
            &[
                GO_MOD,
                GO_SRC,
                ("testdata/fx/Cargo.toml", &fx),
                ("testdata/fx/src/lib.rs", "pub fn f() {}\n"),
            ],
            &[
                GO_EDIT,
                ("testdata/fx/src/lib.rs", "pub fn f() { let _ = 1; }\n"),
            ],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            vec!["example.com/app/cmd".to_string()]
        );
        repo.write("x", "");
        std::fs::remove_file(repo.dir.join("testdata/fx/Cargo.toml")).unwrap();
        repo.commit_all("drop fixture manifest");
        assert!(
            matches!(
                run(&repo, &base, AffectedLang::Auto),
                AffectedResult::Packages(_)
            ),
            "deleting a fixture manifest must not read as a removed package"
        );
    }

    #[test]
    fn stray_go_file_without_a_module_is_modeled_only_when_the_diff_touches_it() {
        // The stray file's `package` clause changes: a `.go` file in the diff keeps the
        // GOPATH-style Go model on (a real Go change must not read as the enclosing crate), so
        // `auto` bails out; forced `rust` reports just the crate.
        let manifest = crate_manifest("solo", "");
        let (repo, base) = repo_with_edit(
            "stray-go",
            &[
                ("Cargo.toml", &manifest),
                ("src/lib.rs", "pub fn f() {}\n"),
                ("examples/a.go", "package a\n"),
            ],
            &[
                ("src/lib.rs", "pub fn f() { let _ = 1; }\n"),
                ("examples/a.go", "package b\n"),
            ],
        );
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(BailOutReason::PackageClauseChanged { .. })
        ));
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Rust)),
            vec!["solo".to_string()]
        );
        // A diff that never touches a `.go` file leaves the stray one out of the model.
        let (repo, base) = repo_with_edit(
            "stray-go-untouched",
            &[
                ("Cargo.toml", &manifest),
                ("src/lib.rs", "pub fn f() {}\n"),
                ("examples/a.go", "package a\n"),
            ],
            &[("src/lib.rs", "pub fn f() { let _ = 1; }\n")],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            vec!["solo".to_string()]
        );
    }

    #[test]
    fn deleting_a_go_file_outside_every_go_module_does_not_bail() {
        // Rust repo with a stray `.go` file, and a Go repo whose only other Go lives in a
        // `testdata/` fixture module: neither deletion is a removed Go package.
        let manifest = crate_manifest("solo", "");
        let rust_files = [
            ("Cargo.toml", manifest.as_str()),
            ("src/lib.rs", "pub fn f() {}\n"),
            ("examples/a.go", "package a\n"),
        ];
        let repo = TempGitRepo::new("del-stray-go");
        for (p, t) in rust_files {
            repo.write(p, t);
        }
        repo.commit_all("init");
        let base = repo.head_sha();
        std::fs::remove_file(repo.dir.join("examples/a.go")).unwrap();
        repo.commit_all("rm stray");
        // A deleted `.go` file keeps the GOPATH-style Go model on, and it was its package's
        // last file: bail out rather than read it as the enclosing crate's edit. Forced `rust`
        // never models Go, so it reports just the crate.
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(BailOutReason::PackageFullyRemoved { .. })
        ));
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Rust)),
            vec!["solo".to_string()]
        );

        let repo = TempGitRepo::new("del-fixture-go");
        for (p, t) in [
            GO_MOD,
            GO_SRC,
            ("testdata/m/go.mod", "module example.com/m\n\ngo 1.21\n"),
            ("testdata/m/m.go", "package m\n"),
        ] {
            repo.write(p, t);
        }
        repo.commit_all("init");
        let base = repo.head_sha();
        std::fs::remove_file(repo.dir.join("testdata/m/m.go")).unwrap();
        repo.commit_all("rm fixture file");
        for lang in [AffectedLang::Auto, AffectedLang::Go] {
            assert_eq!(
                packages(run(&repo, &base, lang)),
                Vec::<String>::new(),
                "{lang:?}"
            );
        }
    }

    #[test]
    fn vendored_manifests_are_invisible() {
        let (repo, base) = repo_with_edit(
            "vendored",
            &[
                GO_MOD,
                GO_SRC,
                ("vendor/x/Cargo.toml", &crate_manifest("vend", "")),
                ("vendor/x/src/lib.rs", "pub fn f() {}\n"),
            ],
            &[
                GO_EDIT,
                ("vendor/x/src/lib.rs", "pub fn f() { let _ = 1; }\n"),
            ],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            vec!["example.com/app/cmd".to_string()]
        );
    }

    #[test]
    fn repo_with_no_manifests_reports_nothing_and_does_not_bail() {
        let (repo, base) = repo_with_edit(
            "no-manifests",
            &[("README.md", "a\n"), ("scripts/x.py", "print(1)\n")],
            &[("README.md", "b\n"), ("scripts/x.py", "print(2)\n")],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            Vec::<String>::new()
        );
    }

    #[test]
    fn lang_override_forces_a_single_language() {
        let manifest = crate_manifest("cli", "");
        let (repo, base) = repo_with_edit(
            "lang-override",
            &[
                GO_MOD,
                GO_SRC,
                ("cli/Cargo.toml", &manifest),
                ("cli/src/lib.rs", "pub fn f() {}\n"),
            ],
            &[GO_EDIT, ("cli/src/lib.rs", "pub fn f() { let _ = 1; }\n")],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Go)),
            vec!["example.com/app/cmd".to_string()]
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Rust)),
            vec!["cli".to_string()]
        );
        assert_eq!(packages(run(&repo, &base, AffectedLang::Auto)).len(), 2);
    }

    #[test]
    fn a_moduleless_go_repo_is_modeled_under_auto_and_forced_go() {
        let (repo, base) = repo_with_edit(
            "gopath-style",
            &[("a/a.go", "package a\n")],
            &[("a/a.go", "package a\n\nvar X = 1\n")],
        );
        assert_eq!(packages(run(&repo, &base, AffectedLang::Auto)).len(), 1);
        assert_eq!(packages(run(&repo, &base, AffectedLang::Go)).len(), 1);
    }

    #[test]
    fn a_go_file_in_the_diff_next_to_a_rust_crate_is_modeled_and_unioned_under_auto() {
        let manifest = crate_manifest("solo", "");
        let (repo, base) = repo_with_edit(
            "forced-go-stray",
            &[
                ("Cargo.toml", &manifest),
                ("src/lib.rs", "pub fn f() {}\n"),
                ("examples/a.go", "package a\n"),
            ],
            &[("examples/a.go", "package a\n\nvar X = 1\n")],
        );
        assert_eq!(packages(run(&repo, &base, AffectedLang::Go)).len(), 1);
        // Auto: the diff touches a `.go` file, so the Go model is on beside the crate, and
        // the non-Rust edit under the crate dir still seeds the crate (over-approximation).
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            vec!["examples".to_string(), "solo".to_string()]
        );
    }

    #[test]
    fn go_files_outside_a_module_are_kept_when_a_module_exists_elsewhere() {
        let (repo, base) = repo_with_edit(
            "orphan-and-module",
            &[
                ("svc/go.mod", "module example.com/svc\n\ngo 1.21\n"),
                ("svc/s.go", "package svc\n"),
                ("loose/l.go", "package loose\n"),
            ],
            &[("loose/l.go", "package loose\n\nvar X = 1\n")],
        );
        assert_eq!(packages(run(&repo, &base, AffectedLang::Auto)).len(), 1);
    }

    #[test]
    fn a_bail_out_from_either_language_makes_the_merged_result_a_bail_out() {
        let manifest = crate_manifest("cli", "");
        let files = [
            GO_MOD,
            GO_SRC,
            ("cli/Cargo.toml", &manifest),
            ("cli/src/lib.rs", "pub fn f() {}\n"),
        ];
        let (repo, base) =
            repo_with_edit("bail-rust", &files, &[GO_EDIT, ("Cargo.lock", "# lock\n")]);
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(_)
        ));
        let (repo, base) = repo_with_edit(
            "bail-go",
            &files,
            &[
                ("cli/src/lib.rs", "pub fn f() { let _ = 1; }\n"),
                ("go.mod", "module example.com/app\n\ngo 1.22\n"),
            ],
        );
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(_)
        ));
    }

    #[test]
    fn deleting_the_last_crate_in_a_go_repo_bails_out() {
        let manifest = crate_manifest("cli", "");
        let repo = TempGitRepo::new("last-crate");
        for (p, t) in [
            GO_MOD,
            GO_SRC,
            ("cli/Cargo.toml", &manifest),
            ("cli/src/lib.rs", "pub fn f() {}\n"),
        ] {
            repo.write(p, t);
        }
        repo.commit_all("init");
        let base = repo.head_sha();
        std::fs::remove_dir_all(repo.dir.join("cli")).unwrap();
        repo.commit_all("rm crate");
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(_)
        ));
    }

    // --- review fixes: standalone crates, ignored-dir names, language-scoped bail-outs ---

    fn ws_root(members: &str, exclude: &str) -> String {
        format!("[workspace]\nmembers = [{members}]\nexclude = [{exclude}]\n")
    }

    fn standalone_files() -> Vec<(&'static str, String)> {
        vec![
            ("Cargo.toml", ws_root("\"crates/*\"", "\"tools/x\"")),
            ("crates/a/Cargo.toml", crate_manifest("a", "")),
            ("crates/a/src/lib.rs", "pub fn f() {}\n".to_string()),
            ("tools/x/Cargo.toml", crate_manifest("x", "")),
            ("tools/x/src/lib.rs", "pub fn f() {}\n".to_string()),
            (
                "tools/y/Cargo.toml",
                format!("{}\n[workspace]\n", crate_manifest("y", "")),
            ),
            ("tools/y/src/lib.rs", "pub fn f() {}\n".to_string()),
        ]
    }

    fn as_refs<'a>(v: &'a [(&'static str, String)]) -> Vec<(&'static str, &'a str)> {
        v.iter().map(|(p, t)| (*p, t.as_str())).collect()
    }

    #[test]
    fn editing_an_excluded_or_own_workspace_crate_names_that_crate() {
        let files = standalone_files();
        for (name, path) in [("x", "tools/x/src/lib.rs"), ("y", "tools/y/src/lib.rs")] {
            let (repo, base) = repo_with_edit(
                &format!("standalone-{name}"),
                &as_refs(&files),
                &[(path, "pub fn f() { let _ = 1; }\n")],
            );
            assert_eq!(
                packages(run(&repo, &base, AffectedLang::Auto)),
                vec![name.to_string()]
            );
        }
    }

    #[test]
    fn deleting_an_excluded_or_own_workspace_crate_bails_out() {
        let files = standalone_files();
        for dir in ["tools/x", "tools/y"] {
            let repo = TempGitRepo::new("standalone-del");
            for (p, t) in &files {
                repo.write(p, t);
            }
            repo.commit_all("init");
            let base = repo.head_sha();
            std::fs::remove_dir_all(repo.dir.join(dir)).unwrap();
            repo.commit_all("rm");
            assert!(
                matches!(
                    run(&repo, &base, AffectedLang::Auto),
                    AffectedResult::BailOut(_)
                ),
                "{dir}"
            );
        }
    }

    #[test]
    fn crates_under_skip_dir_names_are_found_when_a_workspace_or_path_dep_claims_them() {
        let app = crate_manifest(
            "app",
            "bld = { path = \"../build\" }\nfoo = { path = \"../../vendor/foo\" }\n",
        );
        let files = [
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"crates/*\", \"tests/testdata/x\"]\n",
            ),
            ("crates/app/Cargo.toml", app.as_str()),
            ("crates/app/src/lib.rs", "pub fn f() {}\n"),
            ("crates/build/Cargo.toml", &crate_manifest("bld", "")),
            ("crates/build/src/lib.rs", "pub fn f() {}\n"),
            ("vendor/foo/Cargo.toml", &crate_manifest("foo", "")),
            ("vendor/foo/src/lib.rs", "pub fn f() {}\n"),
            ("tests/testdata/x/Cargo.toml", &crate_manifest("tx", "")),
            ("tests/testdata/x/src/lib.rs", "pub fn f() {}\n"),
            ("vendor/other/Cargo.toml", &crate_manifest("other", "")),
            ("vendor/other/src/lib.rs", "pub fn f() {}\n"),
        ];
        let edit = "pub fn f() { let _ = 1; }\n";
        for (path, want) in [
            ("crates/build/src/lib.rs", vec!["app", "bld"]),
            ("vendor/foo/src/lib.rs", vec!["app", "foo"]),
            ("tests/testdata/x/src/lib.rs", vec!["tx"]),
            ("vendor/other/src/lib.rs", vec![]),
        ] {
            let (repo, base) = repo_with_edit("skip-dir-crates", &files, &[(path, edit)]);
            assert_eq!(
                packages(run(&repo, &base, AffectedLang::Auto)),
                want,
                "{path}"
            );
        }
    }

    #[test]
    fn a_go_repo_without_any_go_mod_is_still_reported() {
        let (repo, base) = repo_with_edit(
            "gopath",
            &[
                ("pkg/x/x.go", "package x\n"),
                ("cmd/m/m.go", "package main\n"),
            ],
            &[("pkg/x/x.go", "package x\n\nvar X = 1\n")],
        );
        assert_eq!(packages(run(&repo, &base, AffectedLang::Auto)).len(), 1);
    }

    #[test]
    fn go_package_clause_change_bails_unless_go_is_out_of_scope() {
        let manifest = crate_manifest("solo", "");
        let rust = [
            ("Cargo.toml", manifest.as_str()),
            ("src/lib.rs", "pub fn f() {}\n"),
            ("examples/a.go", "package a\n"),
        ];
        let (repo, base) = repo_with_edit("pc-rust", &rust, &[("examples/a.go", "package b\n")]);
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(BailOutReason::PackageClauseChanged { .. })
        ));
        assert!(matches!(
            run(&repo, &base, AffectedLang::Rust),
            AffectedResult::Packages(_)
        ));
        let (repo, base) = repo_with_edit(
            "pc-testdata",
            &[GO_MOD, GO_SRC, ("testdata/f/a.go", "package a\n")],
            &[("testdata/f/a.go", "package b\n")],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Auto)),
            Vec::<String>::new()
        );
        let (repo, base) = repo_with_edit(
            "pc-real",
            &[GO_MOD, GO_SRC],
            &[("cmd/m.go", "package other\n")],
        );
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(BailOutReason::PackageClauseChanged { .. })
        ));
    }

    #[test]
    fn manifest_bail_out_globs_apply_only_to_languages_in_scope() {
        let cargo = crate_manifest("solo", "");
        let go_repo = [GO_MOD, GO_SRC];
        let rust_repo = [
            ("Cargo.toml", cargo.as_str()),
            ("src/lib.rs", "pub fn f() {}\n"),
        ];
        let bails = |name: &str, files: &[(&str, &str)], edits: &[(&str, &str)], lang| {
            let (repo, base) = repo_with_edit(name, files, edits);
            matches!(run(&repo, &base, lang), AffectedResult::BailOut(_))
        };
        let lock = [
            ("Cargo.lock", "# l\n"),
            ("rust-toolchain.toml", "[toolchain]\n"),
            (".cargo/config.toml", "[a]\n"),
        ];
        for l in lock {
            for lang in [AffectedLang::Auto, AffectedLang::Go] {
                assert!(
                    !bails("go-cargo", &go_repo, &[l, GO_EDIT], lang),
                    "{l:?} {lang:?}"
                );
            }
            assert!(
                bails("rust-cargo", &rust_repo, &[l], AffectedLang::Auto),
                "{l:?}"
            );
        }
        let rust_edit = ("src/lib.rs", "pub fn f() { let _ = 1; }\n");
        let sum = ("go.sum", "x\n");
        let go_mod = ("go.mod", "module example.com/n\n\ngo 1.22\n");
        for lang in [AffectedLang::Auto, AffectedLang::Rust] {
            assert!(!bails("rust-gosum", &rust_repo, &[sum, rust_edit], lang));
        }
        assert!(!bails(
            "rust-gomod",
            &rust_repo,
            &[go_mod, rust_edit],
            AffectedLang::Rust
        ));
        assert!(bails(
            "go-gomod",
            &go_repo,
            &[go_mod, GO_EDIT],
            AffectedLang::Auto
        ));
        assert!(bails(
            "go-gosum",
            &go_repo,
            &[sum, GO_EDIT],
            AffectedLang::Go
        ));
        // Fixture manifests never bail, in either language.
        assert!(!bails(
            "fixture-manifests",
            &[
                GO_MOD,
                GO_SRC,
                ("testdata/m/go.mod", "module m\n"),
                ("testdata/c/Cargo.lock", "# a\n")
            ],
            &[
                ("testdata/m/go.mod", "module m2\n"),
                ("testdata/c/Cargo.lock", "# b\n"),
                GO_EDIT
            ],
            AffectedLang::Auto
        ));
    }

    #[test]
    fn deleting_the_last_go_mod_still_bails_out() {
        // A Rust crate is present, so the moduleless-Go fallback cannot rescue the bail-out:
        // only noticing the deleted go.mod keeps its glob active.
        let manifest = crate_manifest("cli", "");
        let repo = TempGitRepo::new("last-go-mod");
        for (p, t) in [
            GO_MOD,
            GO_SRC,
            ("cli/Cargo.toml", &manifest),
            ("cli/src/lib.rs", "pub fn f() {}\n"),
        ] {
            repo.write(p, t);
        }
        repo.commit_all("init");
        let base = repo.head_sha();
        std::fs::remove_file(repo.dir.join("go.mod")).unwrap();
        repo.commit_all("rm go.mod");
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(_)
        ));
    }

    #[test]
    fn forced_rust_never_runs_the_go_analyzer() {
        // A `package` change would bail out if Go ran; a Go-only edit would add a package.
        let manifest = crate_manifest("cli", "");
        let (repo, base) = repo_with_edit(
            "forced-rust",
            &[
                GO_MOD,
                GO_SRC,
                ("cli/Cargo.toml", &manifest),
                ("cli/src/lib.rs", "pub fn f() {}\n"),
            ],
            &[("cmd/m.go", "package other\n")],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Rust)),
            Vec::<String>::new()
        );
    }

    // --- round-2 review fixes -----------------------------------------------------------

    fn status_of(changed: &[ChangedFile], path: &str) -> Vec<ChangeStatus> {
        changed
            .iter()
            .filter(|c| c.path == Path::new(path))
            .map(|c| c.status.clone())
            .collect()
    }

    #[test]
    fn a_working_tree_delete_is_not_masked_by_an_earlier_committed_edit() {
        let repo = TempGitRepo::new("merge-delete");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write("a/a.go", "package a\n\nvar X = 1\n");
        repo.commit_all("edit");
        std::fs::remove_file(repo.dir.join("a/a.go")).unwrap();

        let changed = diff_changed_files(&repo.dir, &base).unwrap().unwrap();
        let statuses = status_of(&changed, "a/a.go");
        assert!(statuses.contains(&ChangeStatus::Deleted), "{statuses:?}");
        assert!(
            matches!(
                compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap(),
                AffectedResult::BailOut(BailOutReason::PackageFullyRemoved { .. })
            ),
            "the deleted last file of a package must bail out, not print an empty set"
        );
    }

    #[test]
    fn a_committed_rename_keeps_its_old_path_when_the_working_tree_edits_the_new_one() {
        let repo = TempGitRepo::new("merge-rename");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n\nfunc A() {}\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        std::fs::create_dir_all(repo.dir.join("b")).unwrap();
        TempGitRepo::run(&repo.dir, &["mv", "a/a.go", "b/a.go"]);
        repo.commit_all("rename");
        repo.write("b/a.go", "package a\n\nfunc A() { println(1) }\n");

        let changed = diff_changed_files(&repo.dir, &base).unwrap().unwrap();
        let statuses = status_of(&changed, "b/a.go");
        assert!(
            statuses.contains(&ChangeStatus::Renamed {
                old: PathBuf::from("a/a.go")
            }),
            "{statuses:?}"
        );
        assert!(statuses.contains(&ChangeStatus::Modified), "{statuses:?}");
    }

    #[test]
    fn a_committed_delete_followed_by_an_untracked_recreate_keeps_both_entries() {
        let repo = TempGitRepo::new("merge-recreate");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        std::fs::remove_file(repo.dir.join("a/a.go")).unwrap();
        repo.commit_all("rm");
        repo.write("a/a.go", "package a\n\nvar X = 1\n");

        let changed = diff_changed_files(&repo.dir, &base).unwrap().unwrap();
        let statuses = status_of(&changed, "a/a.go");
        assert!(statuses.contains(&ChangeStatus::Deleted), "{statuses:?}");
        assert!(statuses.contains(&ChangeStatus::Added), "{statuses:?}");
    }

    #[test]
    fn identical_entries_from_both_diffs_collapse() {
        let repo = TempGitRepo::new("merge-dup");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write("a/a.go", "package a\n\nvar X = 1\n");
        repo.commit_all("edit");
        repo.write("a/a.go", "package a\n\nvar X = 2\n");

        let changed = diff_changed_files(&repo.dir, &base).unwrap().unwrap();
        assert_eq!(status_of(&changed, "a/a.go"), vec![ChangeStatus::Modified]);
    }

    #[test]
    fn name_status_parser_models_typechange_unmerged_copy_and_unknown_letters() {
        let parsed = parse_name_status(b"T\0a.go\0U\0b.go\0C100\0src.go\0dst.go\0X\0c.go\0");
        let got: Vec<(String, ChangeStatus)> = parsed
            .into_iter()
            .map(|c| (c.path.to_string_lossy().into_owned(), c.status))
            .collect();
        assert_eq!(
            got,
            vec![
                ("a.go".to_string(), ChangeStatus::Modified),
                ("b.go".to_string(), ChangeStatus::Modified),
                ("dst.go".to_string(), ChangeStatus::Added),
                (
                    "c.go".to_string(),
                    ChangeStatus::Unrecognized("X".to_string())
                ),
            ]
        );
    }

    #[test]
    fn an_unrecognized_status_bails_out() {
        let reason = unanalyzable_change(&[ChangedFile {
            path: PathBuf::from("c.go"),
            status: ChangeStatus::Unrecognized("B".to_string()),
        }]);
        assert!(matches!(
            reason,
            Some(BailOutReason::UnrecognizedChange { .. })
        ));
        assert_eq!(
            unanalyzable_change(&[ChangedFile {
                path: PathBuf::from("c.go"),
                status: ChangeStatus::Modified,
            }]),
            None
        );
    }

    #[test]
    fn a_go_file_replaced_by_a_symlink_is_a_changed_package() {
        let repo = TempGitRepo::new("typechange");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n");
        repo.write("b/b.go", "package b\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        std::fs::remove_file(repo.dir.join("b/b.go")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("../a/a.go", repo.dir.join("b/b.go")).unwrap();

        let changed = diff_changed_files(&repo.dir, &base).unwrap().unwrap();
        assert_eq!(status_of(&changed, "b/b.go"), vec![ChangeStatus::Modified]);
        let pkgs =
            packages(compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap());
        assert!(pkgs.contains(&"example.com/app/b".to_string()), "{pkgs:?}");
    }

    // macOS APFS rejects non-UTF-8 file names, so the on-disk part only runs on Linux.
    #[cfg(target_os = "linux")]
    #[test]
    fn non_utf8_paths_are_kept_byte_exact_and_bail_out() {
        use std::os::unix::ffi::OsStrExt;
        let parsed = parse_name_status(b"A\0a/\xff.go\0");
        assert_eq!(parsed[0].path.as_os_str().as_bytes(), b"a/\xff.go");

        let repo = TempGitRepo::new("non-utf8");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        let weird = repo.dir.join(std::ffi::OsStr::from_bytes(b"a/\xff.go"));
        std::fs::write(weird, "package a\n").unwrap();

        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();
        assert!(
            matches!(
                result,
                AffectedResult::BailOut(BailOutReason::NonUtf8Path { .. })
            ),
            "{result:?}"
        );
    }

    #[test]
    fn crlf_or_trailing_space_retouch_of_a_package_line_is_not_a_clause_change() {
        assert!(!package_clause_changed_in_diff_text(
            "-package a\n+package a\r\n"
        ));
        assert!(!package_clause_changed_in_diff_text(
            "-package a \n+package a\n"
        ));
        assert!(package_clause_changed_in_diff_text(
            "-package a\n+package b\n"
        ));

        let repo = TempGitRepo::new("crlf");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n\nvar X = 1\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write("a/a.go", "package a\r\n\r\nvar X = 1\r\n");
        let result = compute_affected(&repo.dir, &base, &AffectedConfig::default()).unwrap();
        assert!(matches!(result, AffectedResult::Packages(_)), "{result:?}");
    }

    fn change(path: &str, status: ChangeStatus) -> ChangedFile {
        ChangedFile {
            path: PathBuf::from(path),
            status,
        }
    }

    fn files(rels: &[&str]) -> Vec<PathBuf> {
        rels.iter().map(|r| Path::new("/r").join(r)).collect()
    }

    #[test]
    fn go_scope_stays_on_when_go_mod_is_renamed_away_but_not_for_a_fixture_manifest() {
        let root = Path::new("/r");
        let renamed = [change(
            "go.mod.bak",
            ChangeStatus::Renamed {
                old: PathBuf::from("go.mod"),
            },
        )];
        assert!(removes_go_manifest(&renamed));
        assert!(go_scope(root, &[], &renamed, AffectedLang::Auto, true).is_some());

        let deleted = [change("go.work", ChangeStatus::Deleted)];
        assert!(removes_go_manifest(&deleted));
        assert!(go_scope(root, &[], &deleted, AffectedLang::Auto, true).is_some());

        let fixture = [change("testdata/x/go.mod", ChangeStatus::Deleted)];
        assert!(!removes_go_manifest(&fixture));
        assert!(go_scope(root, &[], &fixture, AffectedLang::Auto, true).is_none());
        let fixture_rename = [change(
            "testdata/x/go.mod.bak",
            ChangeStatus::Renamed {
                old: PathBuf::from("testdata/x/go.mod"),
            },
        )];
        assert!(go_scope(root, &[], &fixture_rename, AffectedLang::Auto, true).is_none());
    }

    #[test]
    fn go_scope_detects_a_go_work_only_repo_and_a_changed_go_file_beside_a_crate() {
        let root = Path::new("/r");
        let work_only = files(&["go.work", "svc/main.go"]);
        assert!(go_scope(root, &work_only, &[], AffectedLang::Auto, true).is_some());

        let stray = files(&["pkg/a/a.go", "Cargo.toml"]);
        assert!(go_scope(root, &stray, &[], AffectedLang::Auto, true).is_none());
        let touched = [change("pkg/a/a.go", ChangeStatus::Modified)];
        assert!(go_scope(root, &stray, &touched, AffectedLang::Auto, true).is_some());
        let renamed_from = [change(
            "pkg/b.txt",
            ChangeStatus::Renamed {
                old: PathBuf::from("pkg/b.go"),
            },
        )];
        assert!(go_scope(root, &stray, &renamed_from, AffectedLang::Auto, true).is_some());
        let fixture_go = [change("testdata/a.go", ChangeStatus::Modified)];
        assert!(go_scope(root, &stray, &fixture_go, AffectedLang::Auto, true).is_none());
    }

    #[test]
    fn a_gopath_go_change_is_reported_beside_a_root_or_nested_crate() {
        for (name, cargo) in [
            ("root", "Cargo.toml"),
            ("nested", "contrib/tool/Cargo.toml"),
        ] {
            let manifest = crate_manifest("rr", "");
            let (repo, base) = repo_with_edit(
                &format!("gopath-crate-{name}"),
                &[
                    (cargo, &manifest),
                    ("src/main.rs", "fn main() {}\n"),
                    ("contrib/tool/src/main.rs", "fn main() {}\n"),
                    ("pkg/a/a.go", "package a\n"),
                ],
                &[("pkg/a/a.go", "package a\n\nvar X = 1\n")],
            );
            let pkgs = packages(run(&repo, &base, AffectedLang::Auto));
            assert!(pkgs.contains(&"pkg/a".to_string()), "{name}: {pkgs:?}");
        }
    }

    #[test]
    fn base_manifest_text_falls_back_to_head_when_the_base_lacks_the_file() {
        let repo = TempGitRepo::new("base-text");
        repo.write("README.md", "x\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write("x/Cargo.toml", "[workspace]\n");
        repo.commit_all("add x");
        repo.write("y/Cargo.toml", "[package]\nname = \"y\"\n");
        repo.commit_all("add y");
        let head_only = [change("x/Cargo.toml", ChangeStatus::Deleted)];
        let texts = base_manifest_texts(&repo.dir, &base, &head_only);
        assert_eq!(
            texts.get(Path::new("x/Cargo.toml")).map(String::as_str),
            Some("[workspace]\n")
        );
        // When the base has the file, the base text wins over a later HEAD edit.
        let base2 = repo.head_sha();
        repo.write("y/Cargo.toml", "[package]\nname = \"y2\"\n");
        repo.commit_all("edit y");
        let both = [change("y/Cargo.toml", ChangeStatus::Deleted)];
        let texts = base_manifest_texts(&repo.dir, &base2, &both);
        assert_eq!(
            texts.get(Path::new("y/Cargo.toml")).map(String::as_str),
            Some("[package]\nname = \"y\"\n")
        );
    }

    const GO_MOD_X: (&str, &str) = ("go.mod", "module x\n\ngo 1.21\n");

    /// a <- b <- c import chain in module `x`, plus `a_src` as a/a.go.
    fn chain(a_src: &str) -> Vec<(&'static str, String)> {
        vec![
            ("go.mod", GO_MOD_X.1.to_string()),
            ("a/a.go", a_src.to_string()),
            ("b/b.go", "package b\n\nimport _ \"x/a\"\n".to_string()),
            ("c/c.go", "package c\n\nimport _ \"x/b\"\n".to_string()),
        ]
    }

    fn run_chain(name: &str, before: &str, after: &str) -> AffectedResult {
        let owned = chain(before);
        let files: Vec<(&str, &str)> = owned.iter().map(|(p, t)| (*p, t.as_str())).collect();
        let (repo, base) = repo_with_edit(name, &files, &[("a/a.go", after)]);
        run(&repo, &base, AffectedLang::Auto)
    }

    const XABC: [&str; 3] = ["x/a", "x/b", "x/c"];

    #[test]
    fn go_file_with_a_parse_error_still_affects_its_package_and_importers() {
        let good = "package a\n\nfunc F() {}\n";
        for (label, broken) in [
            ("syntax", "package a\n\nfunc F( {\n"),
            (
                "conflict",
                "package a\n\n<<<<<<< HEAD\nfunc F() {}\n=======\nfunc G() {}\n>>>>>>> x\n",
            ),
            ("nul", "package a\n\x00\x00\x00 junk\n"),
        ] {
            let got = packages(run_chain(&format!("go-broken-{label}"), good, broken));
            assert_eq!(got, XABC, "{label}");
        }
    }

    #[test]
    fn generated_go_file_affects_its_package_with_or_without_siblings() {
        let generated = "// Code generated by protoc. DO NOT EDIT.\n\npackage a\n\nfunc G() {}\n";
        let edited = format!("{generated}// 1\n");
        let got = packages(run_chain("go-gen-only", generated, &edited));
        assert_eq!(got, XABC);

        let owned = chain("package a\n\nfunc F() {}\n");
        let mut files: Vec<(&str, &str)> = owned.iter().map(|(p, t)| (*p, t.as_str())).collect();
        files.push(("a/gen.pb.go", generated));
        let (repo, base) = repo_with_edit("go-gen-sibling", &files, &[("a/gen.pb.go", &edited)]);
        assert_eq!(packages(run(&repo, &base, AffectedLang::Auto)), XABC);
    }

    #[test]
    fn unparsable_go_file_with_no_module_and_no_sibling_bails_out() {
        let (repo, base) = repo_with_edit(
            "go-broken-gopath",
            &[("a/a.go", "package a\n\nfunc F() {}\n")],
            &[("a/a.go", "package a\n\nfunc F( {\n")],
        );
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(BailOutReason::UnmappableGoFile { .. })
        ));
    }

    #[test]
    fn go_packages_under_build_like_directories_inside_a_module_are_analyzed() {
        for dir in [
            "build",
            "dist",
            "target",
            "venv",
            "internal/build",
            "cmd/dist",
        ] {
            let importer = format!("package b\n\nimport _ \"x/{dir}\"\n");
            let z = format!("{dir}/z.go");
            let files = [
                GO_MOD_X,
                ("a/a.go", "package a\n"),
                ("b/b.go", importer.as_str()),
                (z.as_str(), "package z\n"),
            ];
            let (repo, base) =
                repo_with_edit("go-skipdir", &files, &[(z.as_str(), "package z\n// 1\n")]);
            for lang in [AffectedLang::Auto, AffectedLang::Go] {
                let got = packages(run(&repo, &base, lang));
                let mut want = [format!("x/{dir}"), "x/b".to_string()];
                want.sort();
                assert_eq!(got, want, "{dir} {lang:?}");
            }
        }
    }

    #[test]
    fn vendored_go_edits_bail_out_and_testdata_edits_retest_their_owner() {
        let files = [
            GO_MOD_X,
            ("a/a.go", "package a\n"),
            ("vendor/v/v.go", "package v\n"),
            ("a/testdata/t/t.go", "package t\n"),
        ];
        let (repo, base) = repo_with_edit(
            "go-testdata",
            &files,
            &[("a/testdata/t/t.go", "package t\n// 1\n")],
        );
        // The `testdata/` edit names only the package above it.
        assert_eq!(packages(run(&repo, &base, AffectedLang::Auto)), ["x/a"]);
        // Vendored code is not modelled, so what imports it is unknowable.
        for (rel, text) in [
            ("vendor/v/v.go", "package v\n// 1\n"),
            ("vendor/modules.txt", "# v 1\n"),
        ] {
            let (repo, base) = repo_with_edit(
                "go-vendor",
                &[files.as_slice(), &[("vendor/modules.txt", "# v 0\n")]].concat(),
                &[(rel, text)],
            );
            assert!(
                matches!(
                    run(&repo, &base, AffectedLang::Auto),
                    AffectedResult::BailOut(BailOutReason::VendorChanged { .. })
                ),
                "{rel}"
            );
        }
    }

    #[test]
    fn any_vendored_file_edit_add_delete_or_rename_out_bails_out() {
        let base_files = [
            GO_MOD_X,
            ("a/a.go", "package a\n"),
            ("vendor/dep/asm_amd64.s", "TEXT ·f(SB),0,$0\n"),
            ("vendor/dep/LICENSE", "mit\n"),
        ];
        let bails = |name: &str, edit: &dyn Fn(&TempGitRepo)| {
            let repo = TempGitRepo::new(name);
            for (p, t) in base_files {
                repo.write(p, t);
            }
            repo.commit_all("init");
            let base = repo.head_sha();
            edit(&repo);
            repo.commit_all("edit");
            matches!(
                run(&repo, &base, AffectedLang::Go),
                AffectedResult::BailOut(BailOutReason::VendorChanged { .. })
            )
        };
        assert!(bails("vend-edit", &|r| r
            .write("vendor/dep/asm_amd64.s", "TEXT ·g(SB),0,$0\n")));
        assert!(bails("vend-add", &|r| r
            .write("vendor/dep/asm_arm64.s", "TEXT ·h(SB),0,$0\n")));
        assert!(bails("vend-del", &|r| {
            std::fs::remove_file(r.dir.join("vendor/dep/asm_amd64.s")).unwrap();
        }));
        assert!(bails("vend-license", &|r| r
            .write("vendor/dep/LICENSE", "apache\n")));
        // Moving a file out of `vendor/` leaves its old side behind: still a vendor change.
        assert!(bails("vend-rename-out", &|r| {
            std::fs::create_dir_all(r.dir.join("other")).unwrap();
            TempGitRepo::run(&r.dir, &["mv", "vendor/dep/LICENSE", "other/LICENSE"]);
        }));
    }

    fn submodule_repo(name: &str) -> (TempGitRepo, TempGitRepo, String) {
        let sub = TempGitRepo::new(&format!("{name}-sub"));
        sub.write("s.go", "package s\n");
        sub.commit_all("init");
        let repo = TempGitRepo::new(name);
        for (p, t) in [GO_MOD_X, ("a/a.go", "package a\n")] {
            repo.write(p, t);
        }
        repo.commit_all("init");
        let url = sub.dir.to_string_lossy().to_string();
        TempGitRepo::run(
            &repo.dir,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                &url,
                "deps/sub",
            ],
        );
        repo.commit_all("add submodule");
        let base = repo.head_sha();
        (repo, sub, base)
    }

    #[test]
    fn a_submodule_pointer_bump_or_dirty_checkout_bails_out() {
        let (repo, _sub, base) = submodule_repo("submodule");
        assert!(packages(run(&repo, &base, AffectedLang::Auto)).is_empty());
        // Dirty checkout.
        std::fs::write(repo.dir.join("deps/sub/s.go"), "package s\n// 1\n").unwrap();
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(BailOutReason::SubmoduleChanged { .. })
        ));
        // Committed pointer bump.
        TempGitRepo::run(&repo.dir.join("deps/sub"), &["commit", "-qam", "bump"]);
        repo.commit_all("bump pointer");
        assert!(matches!(
            run(&repo, &base, AffectedLang::Auto),
            AffectedResult::BailOut(BailOutReason::SubmoduleChanged { .. })
        ));
    }

    #[test]
    fn testdata_exempts_only_manifest_globs_not_user_globs_or_protos() {
        let manifest_globs = ["**/go.mod"];
        let globs = vec!["**/go.mod".to_string(), "**/*.proto".to_string()];
        let hit = |p: &str| {
            matches_any_bail_out_glob(
                &[change(p, ChangeStatus::Modified)],
                &globs,
                &manifest_globs,
            )
            .map(|(g, _)| g)
        };
        assert_eq!(hit("testdata/x.proto").as_deref(), Some("**/*.proto"));
        assert_eq!(hit("a/vendor/go.mod"), None);
        assert_eq!(hit("build/go.mod").as_deref(), Some("**/go.mod"));
        let user = vec!["testdata/gen/**".to_string()];
        assert!(
            matches_any_bail_out_glob(
                &[change("testdata/gen/x.txt", ChangeStatus::Added)],
                &user,
                &manifest_globs
            )
            .is_some()
        );
    }

    #[test]
    fn non_utf8_old_side_of_a_rename_bails_out() {
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let old = PathBuf::from(std::ffi::OsStr::from_bytes(b"a/\xff.go"));
            let entry = ChangedFile {
                path: PathBuf::from("a/b.go"),
                status: ChangeStatus::Renamed { old },
            };
            assert!(matches!(
                unanalyzable_change(&[entry]),
                Some(BailOutReason::NonUtf8Path { .. })
            ));
        }
    }

    #[test]
    fn stray_go_files_beside_crates_are_left_out_unless_touched() {
        let repo = TempGitRepo::new("stray-go");
        repo.write("Cargo.toml", "[package]\nname = \"solo\"\n");
        repo.write("src/lib.rs", "pub fn f() {}\n");
        repo.write("tools/gen.go", "package main\n");
        repo.commit_all("init");
        let all = crate::check::walk_and_collect_files(&repo.dir).unwrap();
        let none: [ChangedFile; 0] = [];
        let rust_edit = [change("src/lib.rs", ChangeStatus::Modified)];
        let go_edit = [change("tools/gen.go", ChangeStatus::Modified)];
        assert!(go_scope(&repo.dir, &all, &rust_edit, AffectedLang::Auto, true).is_none());
        assert!(go_scope(&repo.dir, &all, &none, AffectedLang::Auto, true).is_none());
        assert!(go_scope(&repo.dir, &all, &go_edit, AffectedLang::Auto, true).is_some());
        assert!(go_scope(&repo.dir, &all, &rust_edit, AffectedLang::Auto, false).is_some());
    }

    #[test]
    fn diff_prefix_config_does_not_hide_a_package_clause_change() {
        let repo = TempGitRepo::new("noprefix");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n\nvar X = 1\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        for cfg in [["diff.noprefix", "true"], ["diff.mnemonicPrefix", "true"]] {
            TempGitRepo::run(&repo.dir, &["config", cfg[0], cfg[1]]);
            repo.write("a/a.go", "package b\n\nvar X = 1\n");
            let found = detect_package_clause_changes(&repo.dir, &base, &[PathBuf::from("a/a.go")])
                .unwrap();
            assert_eq!(found, Some(PathBuf::from("a/a.go")), "{cfg:?}");
            TempGitRepo::run(&repo.dir, &["config", "--unset", cfg[0]]);
        }
    }

    #[test]
    fn header_path_reads_the_path_by_length_and_refuses_quoted_or_mismatched_headers() {
        assert_eq!(
            header_path("diff --git a/a b/z.go b/a b/z.go").as_deref(),
            Some("a b/z.go")
        );
        assert_eq!(
            header_path("diff --git a/p/x.go b/p/x.go").as_deref(),
            Some("p/x.go")
        );
        assert_eq!(
            header_path("diff --git \"a/t\\tx.go\" \"b/t\\tx.go\""),
            None
        );
        assert_eq!(header_path("diff --git a/x.go b/y.go"), None);
        assert_eq!(header_path("diff --git a/x.go"), None);
    }

    #[test]
    fn package_clause_change_is_found_in_paths_with_spaces_and_non_ascii_names() {
        let repo = TempGitRepo::new("clause-odd-paths");
        go_mod_fixture(&repo);
        let odd = ["a b/z.go", "\u{fc}n\u{ef}/u.go", "tab dir/q.go"];
        for rel in odd {
            repo.write(rel, "package z\n");
        }
        repo.commit_all("init");
        let base = repo.head_sha();
        for rel in odd {
            repo.write(rel, "package y\n");
            let found = detect_package_clause_changes(&repo.dir, &base, &[PathBuf::from(rel)]);
            assert_eq!(found.unwrap(), Some(PathBuf::from(rel)), "{rel}");
            repo.write(rel, "package z\n");
        }
    }

    #[test]
    fn a_git_quoted_header_with_a_changed_clause_still_names_a_path() {
        let repo = TempGitRepo::new("clause-quoted");
        go_mod_fixture(&repo);
        repo.write("d/t\tx.go", "package z\n");
        repo.write("d/other.go", "package z\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write("d/t\tx.go", "package y\n");
        let paths = [PathBuf::from("d/other.go"), PathBuf::from("d/t\tx.go")];
        assert_eq!(
            detect_package_clause_changes(&repo.dir, &base, &paths).unwrap(),
            Some(PathBuf::from("d/other.go")),
            "an unreadable header must over-approximate, not pass"
        );
    }

    #[test]
    fn argv_chunks_cover_every_path_in_order_within_the_byte_budget() {
        let paths: Vec<String> = (0..500).map(|i| format!("{i:0>400}")).collect();
        let chunks: Vec<&[String]> = argv_chunks(&paths).collect();
        assert!(chunks.len() > 1);
        assert_eq!(chunks.concat(), paths);
        for chunk in &chunks {
            let bytes: usize = chunk.iter().map(|p| p.len() + 1).sum();
            assert!(bytes <= 64 * 1024, "{bytes}");
        }
        let huge = vec!["x".repeat(100_000), "y".to_string()];
        assert_eq!(argv_chunks(&huge).count(), 2);
        assert_eq!(argv_chunks(&[]).count(), 0);
    }

    #[test]
    fn a_mass_change_beyond_the_argv_limit_still_finds_the_clause_change() {
        let repo = TempGitRepo::new("clause-argv");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write("a/a.go", "package b\n");
        let dir = "d".repeat(200);
        let mut paths: Vec<PathBuf> = (0..12_000)
            .map(|i| PathBuf::from(format!("{dir}/{i}.go")))
            .collect();
        paths.push(PathBuf::from("a/a.go"));
        let found = detect_package_clause_changes(&repo.dir, &base, &paths);
        assert_eq!(found.unwrap(), Some(PathBuf::from("a/a.go")));
    }

    #[test]
    fn imports_from_an_external_test_package_make_its_directory_depend_on_them() {
        let (repo, base) = repo_with_edit(
            "xtest-edge",
            &[
                ("go.mod", GO_MOD_X.1),
                ("a/a.go", "package a\n\nfunc A() {}\n"),
                ("b/b.go", "package b\n"),
                (
                    "b/b_test.go",
                    "package b_test\n\nimport \"x/a\"\n\nvar _ = a.A\n",
                ),
                ("c/c.go", "package c\n\nimport _ \"x/b\"\n"),
            ],
            &[("a/a.go", "package a\n\nfunc A() { _ = 1 }\n")],
        );
        let got = packages(run(&repo, &base, AffectedLang::Go));
        assert_eq!(got, ["x/a", "x/b", "x/c"]);
    }

    #[test]
    fn an_external_test_package_import_of_itself_or_a_stranger_adds_no_package() {
        let (repo, base) = repo_with_edit(
            "xtest-noise",
            &[
                ("go.mod", GO_MOD_X.1),
                ("a/a.go", "package a\n"),
                ("b/b.go", "package b\n"),
                (
                    "b/b_test.go",
                    "package b_test\n\nimport (\n\t\"fmt\"\n\t\"x/b\"\n)\n\nvar _ = fmt.Sprint\nvar _ = b.X\n",
                ),
            ],
            &[("a/a.go", "package a\n\nvar V = 1\n")],
        );
        assert_eq!(packages(run(&repo, &base, AffectedLang::Go)), ["x/a"]);
    }

    #[test]
    fn a_testdata_edit_retests_its_package_and_importers_but_not_a_stranger() {
        let (repo, base) = repo_with_edit(
            "testdata-owner",
            &[
                ("go.mod", GO_MOD_X.1),
                ("p/p.go", "package p\n"),
                ("p/testdata/golden.txt", "1\n"),
                ("q/q.go", "package q\n\nimport _ \"x/p\"\n"),
                ("r/r.go", "package r\n"),
                ("docs/testdata/f.txt", "1\n"),
            ],
            &[
                ("p/testdata/golden.txt", "2\n"),
                ("p/testdata/src/m/m.go", "package m\n"),
                ("docs/testdata/f.txt", "2\n"),
            ],
        );
        assert_eq!(
            packages(run(&repo, &base, AffectedLang::Go)),
            ["x/p", "x/q"]
        );
    }

    #[test]
    fn testdata_owner_is_the_directory_above_the_first_testdata_component() {
        assert_eq!(
            testdata_owner(Path::new("p/testdata/a/testdata/b")),
            Some(PathBuf::from("p"))
        );
        assert_eq!(
            testdata_owner(Path::new("testdata/x")),
            Some(PathBuf::new())
        );
        assert_eq!(testdata_owner(Path::new("p/x.go")), None);
        assert_eq!(testdata_owner(Path::new("p/mytestdata/x")), None);
    }

    #[test]
    fn a_sparse_checkout_that_drops_a_source_file_bails_out() {
        let repo = TempGitRepo::new("sparse");
        go_mod_fixture(&repo);
        repo.write("a/a.go", "package a\n");
        repo.write("b/b.go", "package b\n\nimport _ \"x/a\"\n");
        repo.commit_all("init");
        let base = repo.head_sha();
        repo.write("a/a.go", "package a\n\nvar V = 1\n");
        repo.commit_all("edit");
        assert!(sparse_excluded_source(&repo.dir).is_none());
        TempGitRepo::run(&repo.dir, &["sparse-checkout", "init", "--cone"]);
        TempGitRepo::run(&repo.dir, &["sparse-checkout", "set", "a"]);
        assert_eq!(
            sparse_excluded_source(&repo.dir),
            Some(PathBuf::from("b/b.go"))
        );
        let result = run(&repo, &base, AffectedLang::Go);
        assert!(matches!(
            result,
            AffectedResult::BailOut(BailOutReason::SparseCheckout { .. })
        ));
    }
}
