//! What lets a query skip the full worktree walk (plan Story 4.3.1): a `GitFence` for git
//! operations and directory stamps for files created, renamed or removed. Every tracked file is
//! still stat-checked on every query, so only a file created in a directory that held no walked
//! file can wait for the next walk.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::git_cmd::{bounded_output, git_command};

/// A file modified this recently may change again within the same timestamp tick.
pub(crate) const RACY_WINDOW: Duration = Duration::from_secs(2);
const GIT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub modified: SystemTime,
    pub len: u64,
    /// Unix change time and inode: catch a rewrite that restores the mtime.
    pub changed: (i64, i64, u64),
}

impl Stamp {
    pub(crate) fn is_racy(&self) -> bool {
        SystemTime::now()
            .duration_since(self.modified)
            .map_or(true, |age| age < RACY_WINDOW)
    }
}

pub(crate) fn stamp_of(path: &Path) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    Some(Stamp {
        modified: meta.modified().ok()?,
        len: meta.len(),
        changed: (meta.ctime(), meta.ctime_nsec(), meta.ino()),
    })
}

/// The worktree's git dirs, resolved once per slot so no query runs `git`.
#[derive(Debug, Clone)]
pub(crate) struct GitFence {
    git_dir: PathBuf,
    common_dir: PathBuf,
}

/// `HEAD`'s text plus the stamps of the index, the ref `HEAD` names and `packed-refs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FenceState {
    head: String,
    index: Option<Stamp>,
    reference: Option<Stamp>,
    packed: Option<Stamp>,
}

impl GitFence {
    pub(crate) fn resolve(repo_root: &Path) -> Option<Self> {
        let mut cmd = git_command(repo_root);
        cmd.args(["rev-parse", "--git-dir", "--git-common-dir"]);
        let out = bounded_output(cmd, GIT_TIMEOUT).filter(|o| o.status.success())?;
        let text = String::from_utf8(out.stdout).ok()?;
        let mut lines = text.lines().map(|l| repo_root.join(l));
        Some(Self {
            git_dir: lines.next()?,
            common_dir: lines.next()?,
        })
    }

    /// `None` when `HEAD` cannot be read, which a caller treats as changed.
    pub(crate) fn state(&self) -> Option<FenceState> {
        let head = std::fs::read_to_string(self.git_dir.join("HEAD")).ok()?;
        let reference = head
            .trim()
            .strip_prefix("ref: ")
            .and_then(|name| stamp_of(&self.common_dir.join(name)));
        Some(FenceState {
            index: stamp_of(&self.git_dir.join("index")),
            reference,
            packed: stamp_of(&self.common_dir.join("packed-refs")),
            head,
        })
    }
}

/// Stamps of every directory holding a walked file, and their ancestors up to the root.
#[derive(Debug, Default)]
pub(crate) struct DirStamps(BTreeMap<PathBuf, Option<Stamp>>);

impl DirStamps {
    pub(crate) fn take(repo_root: &Path, files: &[PathBuf]) -> Self {
        let mut dirs: BTreeSet<&Path> = BTreeSet::from([repo_root]);
        for file in files {
            for dir in file.ancestors().skip(1) {
                if !dir.starts_with(repo_root) || !dirs.insert(dir) {
                    break;
                }
            }
        }
        let stamp = |d: &Path| stamp_of(d).filter(|s| !s.is_racy());
        Self(
            dirs.into_iter()
                .map(|d| (d.to_path_buf(), stamp(d)))
                .collect(),
        )
    }

    /// A directory stamped too soon after a write to trust counts as changed.
    pub(crate) fn unchanged(&self) -> bool {
        self.0
            .iter()
            .all(|(dir, stamp)| stamp.is_some() && stamp_of(dir) == *stamp)
    }
}
