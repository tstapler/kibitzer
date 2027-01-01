//! Removes what the persistent indexes no longer need: temp files of dead writers,
//! indexes of deleted repos, and the least recently used ones past the directory bounds.
//! Runs from a hook at most once an hour and within a time budget.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::checkers::index_store::{IndexLock, NO_GIT_ROOT_FALLBACK, is_missing, replaying};

const DAY: Duration = Duration::from_secs(24 * 3600);
/// Directory bounds, applied least-recently-used first.
const MAX_INDEXES: usize = 2000;
const MAX_DIR_BYTES: u64 = 2 << 30;

const MAX_UNUSED_AGE: Duration = Duration::from_secs(30 * 24 * 3600);
/// A missing repo root may be an unmounted disk or a checkout being re-created.
const DEAD_ROOT_GRACE: Duration = DAY;
/// Indexes used this recently are never evicted for the count or size bound.
const EVICTION_GRACE: Duration = Duration::from_secs(3600);

const SWEEP_INTERVAL: Duration = Duration::from_secs(3600);
/// Retry delay while a backlog remains.
const SWEEP_RETRY: Duration = Duration::from_secs(60);
/// Time one sweep may spend removing files, so a hook never stalls on a backlog.
const SWEEP_BUDGET: Duration = Duration::from_millis(50);
const SWEEP_STAMP: &str = ".last-sweep";

/// Sweeps `dir` if it hasn't been swept recently. `current` is never removed. Call with no
/// index lock held.
pub(crate) fn sweep_if_due(dir: &Path, current: &Path) {
    if replaying() {
        return;
    }
    let now = SystemTime::now();
    // Claimed before sweeping so concurrent hooks don't all sweep.
    let Some(file) = claim_stamp(dir, now) else {
        return;
    };
    let stamped = if sweep(dir, current, now, SWEEP_BUDGET) {
        now
    } else {
        now - SWEEP_INTERVAL + SWEEP_RETRY
    };
    let _ = file.set_modified(stamped);
}

/// The stamp file, marked as swept `now`, if a sweep is due. Never truncates or follows a
/// link: the directory is user-overridable, so anything but our empty file is left alone,
/// and that directory is not swept.
fn claim_stamp(dir: &Path, now: SystemTime) -> Option<File> {
    let path = dir.join(SWEEP_STAMP);
    let mut options = OpenOptions::new();
    options.write(true);
    match std::fs::symlink_metadata(&path) {
        Ok(meta) => {
            let age = meta
                .modified()
                .ok()
                .and_then(|m| now.duration_since(m).ok());
            let recent = age.is_some_and(|age| age < SWEEP_INTERVAL);
            if !meta.is_file() || meta.len() != 0 || recent {
                return None;
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            options.create_new(true);
        }
        Err(_) => return None,
    }
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW);
    let file = options.open(path).ok()?;
    file.set_modified(now).ok()?;
    Some(file)
}

#[derive(Default)]
struct Entry {
    /// `(mtime, length)` of the index itself.
    index: Option<(SystemTime, u64)>,
    lock: Option<SystemTime>,
    /// When the repo root was first seen to be missing: the mtime of a marker file.
    missing: Option<SystemTime>,
}

impl Entry {
    fn last_used(&self) -> Option<SystemTime> {
        self.index.map(|(m, _)| m).max(self.lock)
    }
}

enum Name<'a> {
    Index(&'a str),
    Lock(&'a str),
    Temp(u32),
    Missing(&'a str),
}

/// `None` for anything this module didn't write: the directory is user-overridable.
fn classify(name: &str) -> Option<Name<'_>> {
    let (base, rest) = name.split_once(".json")?;
    let hash = base.rsplit('-').next()?;
    if hash.len() != 16 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match rest {
        "" => Some(Name::Index(base)),
        ".lock" => Some(Name::Lock(base)),
        ".missing" => Some(Name::Missing(base)),
        _ => {
            let (pid, n) = rest.strip_prefix(".tmp.")?.split_once('.')?;
            n.parse::<u64>().ok()?;
            pid.parse().ok().map(Name::Temp)
        }
    }
}

#[cfg(unix)]
fn writer_is_gone(pid: u32, _age: Duration) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signal 0 sends nothing; it only reports whether the process exists.
    pid > 0
        && unsafe { libc::kill(pid, 0) } == -1
        && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

#[cfg(not(unix))]
fn writer_is_gone(_pid: u32, age: Duration) -> bool {
    age > DAY
}

/// Returns `false` if `budget` ran out with removals left. The budget excludes
/// the listing: a large backlog must not spend it all before removing anything.
pub(crate) fn sweep(dir: &Path, current: &Path, now: SystemTime, budget: Duration) -> bool {
    let Ok(listing) = std::fs::read_dir(dir) else {
        return true;
    };
    let age_of = |time: SystemTime| now.duration_since(time).unwrap_or_default();
    let mut entries: HashMap<String, Entry> = HashMap::new();
    let mut leftovers = Vec::new();
    for item in listing.flatten() {
        let file_name = item.file_name();
        let Some(kind) = file_name.to_str().and_then(classify) else {
            continue;
        };
        // `DirEntry::metadata` does not follow links; we never write one, so skip them.
        let Ok(meta) = item.metadata() else {
            continue;
        };
        let (true, Ok(modified), len) = (meta.is_file(), meta.modified(), meta.len()) else {
            continue;
        };
        match kind {
            Name::Index(base) => {
                entries.entry(base.to_string()).or_default().index = Some((modified, len));
            }
            Name::Lock(base) => {
                entries.entry(base.to_string()).or_default().lock = Some(modified);
            }
            Name::Missing(base) => {
                // A marker is empty; anything else is not ours.
                if len == 0 {
                    entries.entry(base.to_string()).or_default().missing = Some(modified);
                }
            }
            Name::Temp(pid) => {
                let age = age_of(modified);
                if age > crate::cache::STALE_TEMP_AGE
                    && writer_is_gone(pid, age)
                    && is_partial_index(&item.path())
                {
                    leftovers.push(item.path());
                }
            }
        }
    }

    let mut live: Vec<(String, Entry)> = entries.into_iter().collect();
    live.retain(|(base, _)| current.file_stem().is_none_or(|stem| stem != base.as_str()));
    // Most recently used first, so the count and size bounds keep those.
    live.sort_by_key(|(_, e)| std::cmp::Reverse(e.last_used()));

    let (mut count, mut bytes) = (0usize, 0u64);
    let mut victims = Vec::new();
    let mut check_root = Vec::new();
    for (base, entry) in live {
        let Some(used) = entry.last_used() else {
            // A marker whose index something else removed.
            if entry.missing.is_some_and(|since| age_of(since) > DAY) {
                leftovers.push(dir.join(format!("{base}.json.missing")));
            }
            continue;
        };
        let age = age_of(used);
        let Some((_, len)) = entry.index else {
            // A lock with no index: its writer died before the first save.
            if age > DAY {
                victims.push((base, entry));
            }
            continue;
        };
        count += 1;
        bytes += len;
        let over = count > MAX_INDEXES || bytes > MAX_DIR_BYTES;
        if age > MAX_UNUSED_AGE || (over && age > EVICTION_GRACE) {
            victims.push((base, entry));
            count -= 1;
            bytes -= len;
        } else if entry.lock.is_some() {
            check_root.push((base, entry));
        }
    }

    let deadline = Instant::now() + budget;
    let mut removed = 0usize;
    // At least one removal, so even a zero budget makes progress.
    let out_of_time = |removed: usize| removed > 0 && Instant::now() >= deadline;
    for leftover in leftovers {
        if out_of_time(removed) {
            return false;
        }
        removed += usize::from(std::fs::remove_file(leftover).is_ok());
    }
    for (base, entry) in victims {
        if out_of_time(removed) {
            return false;
        }
        removed += usize::from(remove_index(dir, &base, &entry));
    }
    // These read every lock and stat every root, so the budget applies even with nothing
    // removed. A varying start keeps a slow disk from always skipping the same indexes;
    // what is left waits for the next hourly sweep.
    if !check_root.is_empty() {
        // Microseconds, the finest macOS reports: its nanoseconds are all multiples of 1000.
        let micros = now
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |d| d.as_micros() as usize);
        let start = micros % check_root.len();
        check_root.rotate_left(start);
    }
    for (checked, (base, entry)) in check_root.into_iter().enumerate() {
        if checked > 0 && Instant::now() >= deadline {
            break;
        }
        if root_grace_expired(dir, &base, &entry, now) {
            remove_index(dir, &base, &entry);
        }
    }
    true
}

fn root_is_gone(lock_path: &Path) -> bool {
    let Ok(root) = std::fs::read_to_string(lock_path) else {
        return false;
    };
    root != NO_GIT_ROOT_FALLBACK && is_missing(&root)
}

/// Whether the repo has been missing for [`DEAD_ROOT_GRACE`], counted from the first sweep
/// that saw it missing, which leaves a marker beside the index.
fn root_grace_expired(dir: &Path, base: &str, entry: &Entry, now: SystemTime) -> bool {
    let index_path = dir.join(format!("{base}.json"));
    let marker = index_path.with_extension("json.missing");
    if !root_is_gone(&index_path.with_extension("json.lock")) {
        if entry.missing.is_some() {
            let _ = std::fs::remove_file(marker);
        }
        return false;
    }
    match entry.missing {
        // Used since it was marked, so the repo came back in between.
        Some(since) if entry.last_used().is_none_or(|used| used <= since) => now
            .duration_since(since)
            .is_ok_and(|age| age > DEAD_ROOT_GRACE),
        _ => {
            mark_missing(&index_path, &marker, entry.missing.is_some(), now);
            false
        }
    }
}

fn mark_missing(index_path: &Path, marker: &PathBuf, exists: bool, now: SystemTime) {
    if !is_ours(index_path, true) {
        return;
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(!exists);
    if let Ok(file) = options.open(marker) {
        let _ = file.set_modified(now);
    }
}

const INDEX_SIGNATURES: [&[u8]; 2] = [b"{\"windows\":{", b"{\"version\":1,\"occurrences\":"];

fn head_of(path: &Path, len: u64) -> Option<Vec<u8>> {
    let mut head = Vec::new();
    File::open(path)
        .ok()?
        .take(len)
        .read_to_end(&mut head)
        .ok()?;
    Some(head)
}

/// A temp file holds an index, possibly cut off anywhere, including before the first byte.
fn is_partial_index(path: &Path) -> bool {
    head_of(path, 32).is_some_and(|head| {
        INDEX_SIGNATURES
            .iter()
            .any(|s| head.starts_with(s) || s.starts_with(&head))
    })
}

/// A lock holds nothing (older builds) or one absolute path.
fn is_lock_content(content: &[u8]) -> bool {
    content.is_empty()
        || (content.len() < 4096
            && !content.contains(&b'\n')
            && !content.contains(&0)
            && Path::new(&*String::from_utf8_lossy(content)).is_absolute())
}

/// The name alone could match a user's content-hashed file in an overridden directory, so
/// look inside: an index starts with its first field.
fn is_ours(index_path: &Path, has_index: bool) -> bool {
    if has_index {
        head_of(index_path, 32)
            .is_some_and(|head| INDEX_SIGNATURES.iter().any(|s| head.starts_with(s)))
    } else {
        head_of(&index_path.with_extension("json.lock"), 4096).is_some_and(|c| is_lock_content(&c))
    }
}

/// Removes an index and its lock file, unless a writer holds the lock or has written
/// since the directory was listed.
fn remove_index(dir: &Path, base: &str, listed: &Entry) -> bool {
    let index_path = dir.join(format!("{base}.json"));
    // Before locking, which would leave a lock file beside a foreign file.
    if !is_ours(&index_path, listed.index.is_some()) {
        return false;
    }
    let Some(_lock) = IndexLock::try_acquire(&index_path) else {
        return false;
    };
    let written = std::fs::metadata(&index_path)
        .and_then(|m| m.modified())
        .ok();
    if written != listed.index.map(|(m, _)| m) {
        return false;
    }
    if written.is_some() && std::fs::remove_file(&index_path).is_err() {
        return false;
    }
    if listed.missing.is_some() {
        let _ = std::fs::remove_file(index_path.with_extension("json.missing"));
    }
    std::fs::remove_file(index_path.with_extension("json.lock")).is_ok()
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;
    use std::path::PathBuf;

    fn plant(dir: &Path, name: &str, len: usize, age: Duration) -> PathBuf {
        let path = dir.join(name);
        let mut content = b"{\"windows\":{".to_vec();
        content.resize(content.len() + len, b'x');
        std::fs::write(&path, content).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() - age)
            .unwrap();
        path
    }

    fn index_name(i: usize) -> String {
        format!("r-{i:016x}.json")
    }

    fn run_sweep(dir: &Path, budget: Duration) -> bool {
        sweep(dir, Path::new("/none"), SystemTime::now(), budget)
    }

    #[test]
    fn sweep_should_EvictLeastRecentlyUsed_When_OverTheCountBound() {
        let dir = TestDir::new("kibitzer-store-count-");
        let paths: Vec<_> = (0..MAX_INDEXES + 3)
            .map(|i| {
                let age = 2 * EVICTION_GRACE + Duration::from_secs(i as u64);
                plant(&dir, &index_name(i), 2, age)
            })
            .collect();
        assert!(run_sweep(&dir, Duration::from_secs(60)));
        let kept = paths.iter().filter(|p| p.exists()).count();
        assert_eq!(kept, MAX_INDEXES);
        assert!(paths[0].exists() && !paths[MAX_INDEXES + 2].exists());
    }

    #[test]
    fn sweep_should_StopAndReportBacklog_When_BudgetIsSpent() {
        let dir = TestDir::new("kibitzer-store-budget-");
        for i in 0..5 {
            plant(&dir, &index_name(i), 2, 2 * MAX_UNUSED_AGE);
        }
        assert!(!run_sweep(&dir, Duration::ZERO));
        assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 4);
    }

    #[test]
    fn sweep_should_KeepFallbackIndex_When_ItsRootNeverExisted() {
        let dir = TestDir::new("kibitzer-store-fallback-");
        let index = plant(&dir, &index_name(1), 2, 2 * DAY);
        let lock = index.with_extension("json.lock");
        std::fs::write(&lock, NO_GIT_ROOT_FALLBACK).unwrap();
        assert!(run_sweep(&dir, Duration::from_secs(60)));
        assert!(index.exists());
    }

    #[test]
    fn classify_should_IgnoreFiles_When_NotWrittenByAnIndex() {
        for name in [
            "package.json",
            "a.json.lock",
            "r-0123.json.tmp.1.0",
            SWEEP_STAMP,
        ] {
            assert!(classify(name).is_none(), "{name}");
        }
        assert!(classify("0123456789abcdef.json").is_some());
    }

    const SOON: Duration = Duration::from_secs(60);

    fn sweep_at(dir: &Path, now: SystemTime) {
        assert!(sweep(dir, Path::new("/none"), now, Duration::from_secs(60)));
    }

    /// An index and its lock, last used `age` ago, recording `root`.
    fn used_index(dir: &Path, root: &Path, age: Duration) -> PathBuf {
        let index = plant(dir, &index_name(7), 2, age);
        let lock = index.with_extension("json.lock");
        std::fs::write(&lock, root.as_os_str().as_encoded_bytes()).unwrap();
        set_age(&lock, age);
        index
    }

    fn set_age(path: &Path, age: Duration) {
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - age)
            .unwrap();
    }

    #[test]
    fn sweep_should_CountGraceFromFirstSeenMissing_When_IndexWasIdle() {
        let dir = TestDir::new("kibitzer-store-grace-");
        let index = used_index(&dir, &dir.join("gone"), 10 * DAY);
        let now = SystemTime::now();
        sweep_at(&dir, now);
        assert!(index.exists(), "only just seen to be missing");
        sweep_at(&dir, now + DAY - SOON);
        assert!(index.exists(), "inside the grace");
        sweep_at(&dir, now + DAY + SOON);
        assert_eq!(std::fs::read_dir(&*dir).unwrap().count(), 0);
    }

    #[test]
    fn sweep_should_RestartGrace_When_RootReappears() {
        let dir = TestDir::new("kibitzer-store-back-");
        let root = dir.join("repo");
        let index = used_index(&dir, &root, 10 * DAY);
        let now = SystemTime::now();
        sweep_at(&dir, now);
        std::fs::create_dir(&root).unwrap();
        sweep_at(&dir, now + SOON);
        std::fs::remove_dir(&root).unwrap();
        sweep_at(&dir, now + 2 * DAY);
        assert!(index.exists());
    }

    #[test]
    fn sweep_should_RestartGrace_When_IndexWasUsedAfterTheRootWentMissing() {
        let dir = TestDir::new("kibitzer-store-reused-");
        let index = used_index(&dir, &dir.join("gone"), 10 * DAY);
        let now = SystemTime::now();
        sweep_at(&dir, now - 3 * DAY);
        set_age(&index, 2 * DAY);
        sweep_at(&dir, now);
        assert!(index.exists());
    }

    #[test]
    fn sweep_should_RemoveLoneMarker_When_ItsIndexIsGone() {
        let dir = TestDir::new("kibitzer-store-marker-");
        let marker = dir.join("r-0000000000000007.json.missing");
        File::create(&marker).unwrap();
        set_age(&marker, 2 * DAY);
        sweep_at(&dir, SystemTime::now());
        assert!(!marker.exists());
    }

    #[test]
    fn sweep_should_KeepForeignTempAndLockFiles_When_ContentIsNotAnIndex() {
        let dir = TestDir::new("kibitzer-store-foreign-");
        let temp = dir.join("r-0000000000000001.json.tmp.999999999.0");
        let lock = dir.join("r-0000000000000002.json.lock");
        std::fs::write(&temp, "my notes").unwrap();
        std::fs::write(&lock, "/usr/lib\nand more").unwrap();
        set_age(&temp, 2 * DAY);
        set_age(&lock, 2 * DAY);
        sweep_at(&dir, SystemTime::now());
        assert!(temp.exists() && lock.exists());
    }

    #[test]
    fn sweep_should_RemoveTempFile_When_WriteStoppedPartway() {
        let dir = TestDir::new("kibitzer-store-partial-");
        let temps = ["", "{\"win", "{\"windows\":{\"x", "{\"version\":1,\"occ"]
            .iter()
            .enumerate()
            .map(|(i, content)| {
                let temp = dir.join(format!("r-{i:016x}.json.tmp.999999999.0"));
                std::fs::write(&temp, content).unwrap();
                set_age(&temp, DAY);
                temp
            })
            .collect::<Vec<_>>();
        sweep_at(&dir, SystemTime::now());
        assert!(temps.iter().all(|t| !t.exists()));
    }

    #[test]
    fn sweep_if_due_should_LeaveForeignStampAlone() {
        let dir = TestDir::new("kibitzer-store-stamp-");
        let stamp = dir.join(SWEEP_STAMP);
        std::fs::write(&stamp, "mine").unwrap();
        set_age(&stamp, 2 * DAY);
        sweep_if_due(&dir, Path::new("/none"));
        assert_eq!(std::fs::read_to_string(&stamp).unwrap(), "mine");
    }

    #[cfg(unix)]
    #[test]
    fn sweep_if_due_should_NotFollowSymlinkedStamp() {
        let dir = TestDir::new("kibitzer-store-link-");
        let target = dir.join("target");
        File::create(&target).unwrap();
        set_age(&target, 2 * DAY);
        let before = std::fs::metadata(&target).unwrap().modified().unwrap();
        std::os::unix::fs::symlink(&target, dir.join(SWEEP_STAMP)).unwrap();
        sweep_if_due(&dir, Path::new("/none"));
        assert_eq!(
            std::fs::metadata(&target).unwrap().modified().unwrap(),
            before
        );
    }

    /// A sparse index of `len` bytes.
    fn plant_sized(dir: &Path, i: usize, len: u64, age: Duration) -> PathBuf {
        let path = plant(dir, &index_name(i), 0, age);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(len)
            .unwrap();
        set_age(&path, age);
        path
    }

    #[test]
    fn sweep_should_EvictLeastRecentlyUsed_When_OverTheByteBound() {
        let dir = TestDir::new("kibitzer-store-bytes-");
        let paths: Vec<_> = (0..3)
            .map(|i| plant_sized(&dir, i, 900 << 20, EVICTION_GRACE * (i as u32 + 2)))
            .collect();
        sweep_at(&dir, SystemTime::now());
        let kept: Vec<_> = paths.iter().map(|p| p.exists()).collect();
        assert_eq!(kept, [true, true, false]);
    }

    #[test]
    fn sweep_should_KeepRecentIndexes_When_OverTheByteBound() {
        let dir = TestDir::new("kibitzer-store-recent-");
        let paths: Vec<_> = (0..3)
            .map(|i| plant_sized(&dir, i, 900 << 20, EVICTION_GRACE / 2))
            .collect();
        sweep_at(&dir, SystemTime::now());
        assert!(paths.iter().all(|p| p.exists()));
    }

    #[test]
    fn remove_index_should_KeepIndex_When_RewrittenSinceListing() {
        let dir = TestDir::new("kibitzer-store-rewritten-");
        let index = used_index(&dir, &dir.join("gone"), DAY);
        let base = index.file_stem().unwrap().to_str().unwrap();
        let listed = Entry {
            index: Some((SystemTime::now() - 40 * DAY, 2)),
            ..Entry::default()
        };
        assert!(!remove_index(&dir, base, &listed));
        assert!(index.exists() && index.with_extension("json.lock").exists());
    }

    #[test]
    fn sweep_should_KeepTheCurrentIndex_When_ItIsLongUnused() {
        let dir = TestDir::new("kibitzer-store-current-");
        let current = plant(&dir, &index_name(1), 2, 2 * MAX_UNUSED_AGE);
        assert!(sweep(
            &dir,
            &current,
            SystemTime::now(),
            Duration::from_secs(60)
        ));
        assert!(current.exists());
    }

    #[test]
    fn sweep_if_due_should_SweepAtMostHourly() {
        let dir = TestDir::new("kibitzer-store-hourly-");
        sweep_if_due(&dir, Path::new("/none"));
        let index = plant(&dir, &index_name(1), 2, 2 * MAX_UNUSED_AGE);
        sweep_if_due(&dir, Path::new("/none"));
        assert!(index.exists(), "throttled");
        set_age(&dir.join(SWEEP_STAMP), SWEEP_INTERVAL + SOON);
        sweep_if_due(&dir, Path::new("/none"));
        assert!(!index.exists());
    }

    #[test]
    fn sweep_should_BoundRootChecks_When_BudgetIsSpent() {
        let dir = TestDir::new("kibitzer-store-rootbudget-");
        for i in 0..5 {
            let index = plant(&dir, &index_name(i), 2, DAY);
            let gone = dir.join("gone");
            std::fs::write(
                index.with_extension("json.lock"),
                gone.as_os_str().as_encoded_bytes(),
            )
            .unwrap();
        }
        sweep(&dir, Path::new("/none"), SystemTime::now(), Duration::ZERO);
        let markers = std::fs::read_dir(&*dir)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().path().extension() == Some("missing".as_ref()))
            .count();
        assert_eq!(markers, 1);
    }

    #[test]
    fn sweep_should_NotMarkOrTouchForeignFiles_When_RootIsGone() {
        let dir = TestDir::new("kibitzer-store-foreign-mark-");
        let gone = dir.join("gone");
        let foreign = dir.join(index_name(1));
        std::fs::write(&foreign, "{\"total\":1}").unwrap();
        let ours = plant(&dir, &index_name(2), 2, DAY);
        for index in [&foreign, &ours] {
            let lock = index.with_extension("json.lock");
            std::fs::write(&lock, gone.as_os_str().as_encoded_bytes()).unwrap();
            set_age(&lock, DAY);
        }
        let note = ours.with_extension("json.missing");
        std::fs::write(&note, "mine").unwrap();
        // Newer than the last use, so read as a marker it would be past the grace.
        set_age(&note, DAY / 2);
        sweep_at(&dir, SystemTime::now() + 2 * DAY);
        assert!(!foreign.with_extension("json.missing").exists());
        assert_eq!(std::fs::read_to_string(&note).unwrap(), "mine");
        assert!(ours.exists() && foreign.exists());
    }
}
