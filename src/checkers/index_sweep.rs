//! Removes what the persistent indexes no longer need: temp files of dead writers,
//! indexes of deleted repos, and the least recently used ones past the directory bounds.
//! Runs from a hook at most once an hour and within a time budget.

use std::collections::{HashMap, VecDeque};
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
    sweep_if_due_within(dir, current, SWEEP_BUDGET);
}

fn sweep_if_due_within(dir: &Path, current: &Path, budget: Duration) {
    if replaying() {
        return;
    }
    let now = SystemTime::now();
    // Claimed before sweeping so concurrent hooks don't all sweep.
    let Some(file) = claim_stamp(dir, now) else {
        return;
    };
    let stamped = if sweep(dir, current, now, budget) {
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

    /// `missing`, unless the index was used since: the repo came back in between. A time
    /// after `now` is no evidence of that, and would otherwise re-mark on every sweep.
    fn marked_since(&self, now: SystemTime) -> Option<SystemTime> {
        let mut used = [self.index.map(|(m, _)| m), self.lock]
            .into_iter()
            .flatten();
        self.missing
            .filter(|&since| !used.any(|used| used > since && used <= now))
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

/// Returns `false`, asking for a retry soon, if `budget` ran out with removals left, or
/// partway through root checks that were still marking or removing. The budget excludes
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
    // removed.
    check_roots(dir, check_root, now, |_| Instant::now() >= deadline)
}

/// Returns `false`, asking for a retry, only if stopped early by a pass that marked or
/// removed: a directory that is merely slow waits the hour.
fn check_roots(
    dir: &Path,
    entries: Vec<(String, Entry)>,
    now: SystemTime,
    out_of_time: impl Fn(usize) -> bool,
) -> bool {
    let mut worked = false;
    for (checked, (base, entry)) in take_turns(entries, now).into_iter().enumerate() {
        if checked > 0 && out_of_time(checked) {
            return !worked;
        }
        worked |= match check_missing_root(dir, &base, &entry, now) {
            RootCheck::Expired => remove_index(dir, &base, &entry),
            RootCheck::Marked => true,
            RootCheck::Nothing => false,
        };
    }
    true
}

/// Alternates expired, unmarked and marked entries, so a short pass starves none of them:
/// a marker must be rechecked to be cleared. Which class and entry go first varies by
/// sweep, so an entry that always fails or a one-check pass doesn't pin the order.
fn take_turns(entries: Vec<(String, Entry)>, now: SystemTime) -> Vec<(String, Entry)> {
    // Microseconds, the finest macOS reports: its nanoseconds are all multiples of 1000.
    let micros = now
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as usize);
    let mut classes: [VecDeque<(String, Entry)>; 3] = Default::default();
    for (base, entry) in entries {
        let class = match entry.marked_since(now) {
            Some(since) if is_past_grace(since, now) => 0,
            None => 1,
            Some(_) => 2,
        };
        classes[class].push_back((base, entry));
    }
    for class in classes.iter_mut().filter(|c| !c.is_empty()) {
        class.rotate_left(micros / 3 % class.len());
    }
    classes.rotate_left(micros % 3);
    let mut order = Vec::new();
    while classes.iter().any(|c| !c.is_empty()) {
        order.extend(classes.iter_mut().filter_map(VecDeque::pop_front));
    }
    order
}

fn is_past_grace(since: SystemTime, now: SystemTime) -> bool {
    now.duration_since(since)
        .is_ok_and(|age| age > DEAD_ROOT_GRACE)
}

fn root_is_gone(lock_path: &Path) -> bool {
    let Ok(root) = std::fs::read_to_string(lock_path) else {
        return false;
    };
    root != NO_GIT_ROOT_FALLBACK && is_missing(&root)
}

enum RootCheck {
    /// Missing for [`DEAD_ROOT_GRACE`].
    Expired,
    /// Newly seen to be missing.
    Marked,
    Nothing,
}

/// The grace counts from the first sweep that saw the repo missing, which leaves a marker
/// beside the index.
fn check_missing_root(dir: &Path, base: &str, entry: &Entry, now: SystemTime) -> RootCheck {
    let index_path = dir.join(format!("{base}.json"));
    let marker = index_path.with_extension("json.missing");
    if !root_is_gone(&index_path.with_extension("json.lock")) {
        if entry.missing.is_some() {
            let _ = std::fs::remove_file(marker);
        }
        return RootCheck::Nothing;
    }
    match entry.marked_since(now) {
        Some(since) if is_past_grace(since, now) => RootCheck::Expired,
        Some(_) => RootCheck::Nothing,
        None if mark_missing(&index_path, &marker, entry.missing.is_some(), now) => {
            RootCheck::Marked
        }
        None => RootCheck::Nothing,
    }
}

fn mark_missing(index_path: &Path, marker: &PathBuf, exists: bool, now: SystemTime) -> bool {
    if !is_ours(index_path, true) {
        return false;
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(!exists);
    options
        .open(marker)
        .is_ok_and(|file| file.set_modified(now).is_ok())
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
        let now = SystemTime::now();
        sweep_at(&dir, now);
        sweep_at(&dir, now + DAY + SOON);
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

    /// `count` indexes recording `root`, last used a day ago.
    fn indexes_of(dir: &Path, root: &Path, count: usize) {
        for i in 0..count {
            let index = plant(dir, &index_name(i), 2, DAY);
            let lock = index.with_extension("json.lock");
            std::fs::write(&lock, root.as_os_str().as_encoded_bytes()).unwrap();
            set_age(&lock, DAY);
        }
    }

    /// How long until the next sweep is due after one with no budget.
    fn next_sweep_after_truncated_one(dir: &Path) -> Duration {
        sweep_if_due_within(dir, Path::new("/none"), Duration::ZERO);
        let stamp = std::fs::metadata(dir.join(SWEEP_STAMP)).unwrap();
        (stamp.modified().unwrap() + SWEEP_INTERVAL)
            .duration_since(SystemTime::now())
            .unwrap()
    }

    #[test]
    fn sweep_if_due_should_RetrySoon_When_RootChecksStopWhileMarking() {
        let dir = TestDir::new("kibitzer-store-retrymark-");
        indexes_of(&dir, &dir.join("gone"), 3);
        assert!(next_sweep_after_truncated_one(&dir) <= SWEEP_RETRY);
    }

    #[test]
    fn sweep_if_due_should_RetrySoon_When_RootChecksStopWhileRemoving() {
        let dir = TestDir::new("kibitzer-store-retryremove-");
        indexes_of(&dir, &dir.join("gone"), 3);
        sweep_at(&dir, SystemTime::now() - 2 * DAY);
        // The marking sweep predates the locks' use, so backdate those too.
        for i in 0..3 {
            let index = dir.join(index_name(i));
            set_age(&index, 3 * DAY);
            set_age(&index.with_extension("json.lock"), 3 * DAY);
        }
        assert!(next_sweep_after_truncated_one(&dir) <= SWEEP_RETRY);
    }

    #[test]
    fn sweep_if_due_should_WaitTheInterval_When_ASlowPassFindsNoWork() {
        let dir = TestDir::new("kibitzer-store-noretry-");
        indexes_of(&dir, &dir, 3);
        assert!(next_sweep_after_truncated_one(&dir) > SWEEP_RETRY);
    }

    const HOUR: Duration = Duration::from_secs(3600);

    /// A time whose `take_turns` starts at class `turn % 3`, entry `turn / 3`.
    fn turn(turn: u64) -> SystemTime {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_micros() as u64;
        SystemTime::UNIX_EPOCH + Duration::from_micros(now - now % 30 + turn)
    }

    /// Index `i` recording `root`, last used `i + 1` days ago, marked `marked` ago.
    fn listed(dir: &Path, i: usize, root: &Path, marked: Option<Duration>) -> (String, Entry) {
        let used = DAY * (i as u32 + 3);
        let index = plant(dir, &index_name(i), 2, used);
        let lock = index.with_extension("json.lock");
        std::fs::write(&lock, root.as_os_str().as_encoded_bytes()).unwrap();
        set_age(&lock, used);
        let missing = marked.map(|age| {
            let marker = index.with_extension("json.missing");
            File::create(&marker).unwrap();
            set_age(&marker, age);
            std::fs::metadata(marker).unwrap().modified().unwrap()
        });
        let modified = std::fs::metadata(&index).unwrap().modified().unwrap();
        let entry = Entry {
            index: Some((modified, std::fs::metadata(&index).unwrap().len())),
            lock: Some(modified),
            missing,
        };
        (index_name(i).trim_end_matches(".json").to_string(), entry)
    }

    fn has_marker(dir: &Path, i: usize) -> bool {
        dir.join(index_name(i))
            .with_extension("json.missing")
            .exists()
    }

    /// Two entries of each class, in the order 0-1 expired, 2-3 unmarked, 4-5 marked with
    /// the root back.
    fn two_of_each(dir: &Path) -> Vec<(String, Entry)> {
        let gone = dir.join("gone");
        (0..6)
            .map(|i| match i / 2 {
                0 => listed(dir, i, &gone, Some(2 * DAY)),
                1 => listed(dir, i, &gone, None),
                _ => listed(dir, i, dir, Some(HOUR)),
            })
            .collect()
    }

    /// Whether an entry of each class of [`two_of_each`] was dealt with.
    fn dealt_with(dir: &Path) -> [bool; 3] {
        let gone = |i| !dir.join(index_name(i)).exists();
        [
            gone(0) || gone(1),
            has_marker(dir, 2) || has_marker(dir, 3),
            !has_marker(dir, 4) || !has_marker(dir, 5),
        ]
    }

    #[test]
    fn check_roots_should_ReachEveryClass_When_ThePassIsShort() {
        for first in 0..3 {
            let dir = TestDir::new("kibitzer-store-share-");
            let entries = two_of_each(&dir);
            check_roots(&dir, entries, turn(first), |n| n >= 3);
            assert_eq!(dealt_with(&dir), [true; 3], "turn {first}");
        }
    }

    #[test]
    fn check_roots_should_StartWithEachClass_When_OnlyOneCheckFits() {
        let mut reached = [false; 3];
        for first in 0..3 {
            let dir = TestDir::new("kibitzer-store-first-");
            let entries = two_of_each(&dir);
            check_roots(&dir, entries, turn(first), |_| true);
            let done = dealt_with(&dir);
            reached = std::array::from_fn(|i| reached[i] || done[i]);
        }
        assert_eq!(reached, [true; 3]);
    }

    #[test]
    fn check_roots_should_RotateWithinAClass_When_OnlyOneCheckFits() {
        let dir = TestDir::new("kibitzer-store-rotate-");
        let gone = dir.join("gone");
        let start = turn(0);
        let mut cleared = false;
        for first in 0..3 {
            let entries = vec![
                listed(&dir, 0, &gone, Some(HOUR)),
                listed(&dir, 1, &gone, Some(HOUR)),
                listed(&dir, 2, &dir, Some(HOUR)),
            ];
            let now = start + Duration::from_micros(3 * first);
            check_roots(&dir, entries, now, |_| true);
            cleared |= !has_marker(&dir, 2);
        }
        assert!(cleared);
    }

    #[test]
    fn check_roots_should_AskForRetry_When_AnyCheckDidWork() {
        let dir = TestDir::new("kibitzer-store-anywork-");
        // Alternation takes the unmarked entry and then the marked one, which does nothing.
        let entries = vec![
            listed(&dir, 0, &dir.join("gone"), None),
            listed(&dir, 1, &dir.join("gone"), Some(HOUR)),
            listed(&dir, 2, &dir.join("gone"), Some(HOUR)),
        ];
        assert!(!check_roots(&dir, entries, turn(1), |n| n >= 2));
        assert!(has_marker(&dir, 0));
    }

    #[test]
    fn sweep_if_due_should_WaitTheInterval_When_NothingCanBeMarked() {
        let dir = TestDir::new("kibitzer-store-unmarkable-");
        indexes_of(&dir, &dir.join("gone"), 3);
        for i in 0..3 {
            let index = dir.join(index_name(i));
            std::fs::write(&index, "{\"total\":1}").unwrap();
            set_age(&index, DAY);
        }
        assert!(next_sweep_after_truncated_one(&dir) > SWEEP_RETRY);
    }

    #[test]
    fn sweep_if_due_should_WaitTheInterval_When_TheMarkerNameIsTaken() {
        let dir = TestDir::new("kibitzer-store-taken-");
        indexes_of(&dir, &dir.join("gone"), 3);
        for i in 0..3 {
            let marker = dir.join(index_name(i)).with_extension("json.missing");
            std::fs::write(marker, "mine").unwrap();
        }
        assert!(next_sweep_after_truncated_one(&dir) > SWEEP_RETRY);
    }

    #[test]
    fn sweep_should_MarkOnce_When_TheIndexTimeIsInTheFuture() {
        let dir = TestDir::new("kibitzer-store-future-");
        indexes_of(&dir, &dir.join("gone"), 3);
        let future = SystemTime::now() + 10 * DAY;
        for i in 0..3 {
            let index = File::options()
                .write(true)
                .open(dir.join(index_name(i)))
                .unwrap();
            index.set_modified(future).unwrap();
        }
        let now = SystemTime::now();
        sweep_at(&dir, now);
        assert!(next_sweep_after_truncated_one(&dir) > SWEEP_RETRY);
        sweep_at(&dir, now + DAY + SOON);
        assert!((0..3).all(|i| !dir.join(index_name(i)).exists()));
    }
}
