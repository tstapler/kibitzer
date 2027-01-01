//! On-disk storage shared by the checkers that keep a persistent per-repo index
//! (`duplicate-code-cross-file`, `introduce-special-case`): file naming, locking, atomic
//! writes, size bounds, and the sweep that removes what is no longer needed. Every file
//! here is a cache, so deleting one only costs re-discovery as files are edited again.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::Result;

/// Shared scope for any file with no discoverable `.git` ancestor — grouping these
/// together (rather than, say, each file's own directory) matters because the whole
/// point of these checkers is catching duplication *across* directories/packages; scoping
/// a git-less file to just its own directory would silently make that impossible for
/// any multi-directory project that isn't a git repo.
pub(crate) const NO_GIT_ROOT_FALLBACK: &str = "/kibitzer-no-git-root-fallback";

/// A hook parses its whole index on every edit: about 7 ms and 2.5 MB of RSS per MB (#368).
/// The fallback scope mixes unrelated files, so it gets far less room than a real repo,
/// whose cap sits above the largest working repo seen (245 MB).
const FALLBACK_INDEX_CAP: usize = 32 << 20;
const REPO_INDEX_CAP: usize = 256 << 20;

pub(crate) fn size_cap(repo_root: &Path) -> usize {
    if repo_root == Path::new(NO_GIT_ROOT_FALLBACK) {
        FALLBACK_INDEX_CAP
    } else {
        REPO_INDEX_CAP
    }
}

/// An index this far past its cap was written by an older build; parsing it just to trim
/// it would cost seconds and gigabytes, so it is rebuilt from empty instead.
pub(crate) fn read_index(path: &Path, cap: usize) -> Option<String> {
    let len = std::fs::metadata(path).ok()?.len();
    if len > 2 * cap as u64 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

/// One index file per repo. Named from a hash of the *canonicalized* repo root, not the
/// raw path text: a naive `/`-to-`_` substitution collides ordinary, non-adversarial
/// paths onto the same filename (e.g. `/home/t/my_project` and `/home/t/my/project`
/// both sanitize to `_home_t_my_project`), which would silently mix two unrelated
/// repos' indexes. Canonicalizing first also means a symlinked path and its resolved
/// target share one index instead of silently fragmenting into two. The hash need not
/// be cryptographic — inputs are this machine's own repo paths, not adversarial — so
/// `DefaultHasher` (deterministic across runs, unlike `HashMap`'s randomized default)
/// is enough. A truncated, sanitized basename is kept as a prefix purely so the
/// directory listing stays human-inspectable; only the hash suffix is load-bearing.
pub(crate) fn index_path_in(dir: &Path, repo_root: &Path) -> PathBuf {
    let canonical = repo_root
        .canonicalize()
        .unwrap_or_else(|_| repo_root.to_path_buf());

    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    canonical.hash(&mut hasher);
    let hash = hasher.finish();

    let readable: String = canonical
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();

    let name = if readable.is_empty() {
        format!("{hash:016x}.json")
    } else {
        format!("{readable}-{hash:016x}.json")
    };
    dir.join(name)
}

/// Temp-file-then-rename write. A writer killed in between leaves its temp file behind;
/// `index_sweep` removes it.
pub(crate) fn write_atomic(path: &Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("json.tmp.{}.{n}", std::process::id()));
    std::fs::write(&tmp, contents)
        .and_then(|()| std::fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
    Ok(())
}

/// Exclusive advisory lock on `<index>.lock`, held for a load-modify-save (or a
/// merge-save) so concurrent writers serialize instead of losing updates. Best effort:
/// on a filesystem that cannot lock, the caller proceeds unlocked. The lock file holds
/// the repo root (so the sweep can tell when the repo is gone), and its mtime records
/// the index's last use.
pub(crate) struct IndexLock(Option<File>);

impl IndexLock {
    pub(crate) fn acquire(index_path: &Path, repo_root: &Path) -> Self {
        if let Some(parent) = index_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let lock_path = index_path.with_extension("json.lock");
        // The sweep may unlink the lock file while we wait for it; a lock on an unlinked
        // file excludes nobody, so retry until the path still names what we locked.
        for _ in 0..16 {
            let Some(mut file) = open_lock(&lock_path) else {
                break;
            };
            if file.lock().is_err() {
                break;
            }
            if still_at(&file, &lock_path) {
                record_use(&mut file, repo_root);
                return IndexLock(Some(file));
            }
        }
        IndexLock(None)
    }

    /// Non-blocking; `None` while a writer holds it.
    pub(crate) fn try_acquire(index_path: &Path) -> Option<Self> {
        let lock_path = index_path.with_extension("json.lock");
        let file = open_lock(&lock_path)?;
        file.try_lock().ok()?;
        still_at(&file, &lock_path).then(|| IndexLock(Some(file)))
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        if let Some(f) = &self.0 {
            let _ = f.unlock();
        }
    }
}

fn open_lock(lock_path: &Path) -> Option<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path)
        .ok()
}

#[cfg(unix)]
fn still_at(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (file.metadata(), std::fs::metadata(path)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

#[cfg(not(unix))]
fn still_at(_file: &File, _path: &Path) -> bool {
    true
}

fn record_use(file: &mut File, repo_root: &Path) {
    // Canonical, so removing a symlink alias does not look like removing the repo.
    let canonical = repo_root.canonicalize();
    let root = canonical.as_deref().unwrap_or(repo_root);
    let root = root.as_os_str().as_encoded_bytes();
    let mut held = Vec::new();
    if file.read_to_end(&mut held).is_ok() && held != root {
        let _ = file
            .set_len(0)
            .and_then(|()| file.rewind())
            .and_then(|()| file.write_all(root));
    }
    let _ = file.set_modified(SystemTime::now());
}

thread_local! {
    static REPLAYING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Marks this thread as replaying historical content (`check backtest`), whose files need
/// not exist on disk: nothing may be pruned for being absent, and nothing is swept.
pub(crate) struct ReplayGuard(bool);

impl ReplayGuard {
    pub(crate) fn new() -> Self {
        ReplayGuard(REPLAYING.replace(true))
    }
}

impl Drop for ReplayGuard {
    fn drop(&mut self) {
        REPLAYING.set(self.0);
    }
}

pub(crate) fn replaying() -> bool {
    REPLAYING.get()
}

/// Whether an indexed file is known to be gone. Relative keys (written by old builds) and
/// unreadable paths are not proof of anything.
pub(crate) fn is_missing(file_key: &str) -> bool {
    let path = Path::new(file_key);
    // A replacement character means the key is a lossy copy of a non-UTF-8 name.
    path.is_absolute() && !file_key.contains('\u{FFFD}') && matches!(path.try_exists(), Ok(false))
}

/// The files to drop so the remaining weight is at most `keep`: any that could never fit,
/// then the least recently indexed. `files` is `(name, last indexed, weight)`.
pub(crate) fn evict_oldest(mut files: Vec<(&str, u64, usize)>, keep: usize) -> HashSet<String> {
    // One oversized file must not push every other file out ahead of itself.
    files.sort_unstable_by_key(|&(name, seen, weight)| (weight <= keep, seen, name));
    let mut total: usize = files.iter().map(|f| f.2).sum();
    let mut out = HashSet::new();
    for (name, _, weight) in files {
        if total <= keep {
            break;
        }
        total -= weight;
        out.insert(name.to_string());
    }
    out
}

pub(crate) fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;
    use std::time::Duration;

    fn index_name(i: usize) -> String {
        format!("r-{i:016x}.json")
    }

    #[test]
    fn acquire_should_LockTheNewFile_When_LockWasUnlinkedWhileWaiting() {
        let dir = TestDir::new("kibitzer-store-lock-");
        let index = dir.join(index_name(1));
        let holder = IndexLock::acquire(&index, Path::new("/r"));
        let waiter = std::thread::spawn({
            let index = index.clone();
            move || {
                let _lock = IndexLock::acquire(&index, Path::new("/r"));
                IndexLock::try_acquire(&index).is_none()
            }
        });
        std::thread::sleep(Duration::from_millis(100));
        std::fs::remove_file(index.with_extension("json.lock")).unwrap();
        drop(holder);
        assert!(
            waiter.join().unwrap(),
            "waiter must hold the visible lock file"
        );
    }

    #[test]
    fn evict_oldest_should_DropByAgeUntilWithinWeight() {
        let files = vec![("new", 3, 10), ("old", 1, 10), ("mid", 2, 10)];
        assert_eq!(
            evict_oldest(files, 15),
            HashSet::from(["old".to_string(), "mid".to_string()])
        );
    }

    #[test]
    fn read_index_should_Discard_When_OverTwiceTheCap() {
        let dir = TestDir::new("kibitzer-store-discard-");
        let path = dir.join(index_name(1));
        std::fs::write(&path, "x".repeat(20)).unwrap();
        assert!(read_index(&path, 10).is_some());
        std::fs::write(&path, "x".repeat(21)).unwrap();
        assert!(read_index(&path, 10).is_none());
    }

    #[test]
    fn write_atomic_should_RemoveTempFile_When_TheRenameFails() {
        let dir = TestDir::new("kibitzer-store-failed-write-");
        let path = dir.join(index_name(1));
        std::fs::create_dir(&path).unwrap();
        assert!(write_atomic(&path, "{}").is_err());
        assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 1);
    }
}
