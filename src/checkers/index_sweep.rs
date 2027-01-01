//! Removes what the persistent indexes no longer need: temp files of dead writers,
//! indexes of deleted repos, and the least recently used ones past the directory bounds.
//! Runs from a hook at most once an hour and within a time budget.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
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
    let stamp = dir.join(SWEEP_STAMP);
    let now = SystemTime::now();
    let age = std::fs::metadata(&stamp)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|m| now.duration_since(m).ok());
    if age.is_some_and(|age| age < SWEEP_INTERVAL) {
        return;
    }
    // Stamped first so concurrent hooks don't all sweep.
    let Ok(file) = File::create(&stamp) else {
        return;
    };
    let stamped = if sweep(dir, current, now, SWEEP_BUDGET) {
        now
    } else {
        now - SWEEP_INTERVAL + SWEEP_RETRY
    };
    // Set explicitly: truncating an already-empty file need not bump its mtime.
    let _ = file.set_modified(stamped);
}

#[derive(Default)]
struct Entry {
    /// `(mtime, length)` of the index itself.
    index: Option<(SystemTime, u64)>,
    lock: Option<SystemTime>,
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

/// Returns `false` if `budget` ran out with work left. The budget covers removals, not
/// the listing: a large backlog must not spend it all before removing anything.
fn sweep(dir: &Path, current: &Path, now: SystemTime, budget: Duration) -> bool {
    let Ok(listing) = std::fs::read_dir(dir) else {
        return true;
    };
    let age_of = |time: SystemTime| now.duration_since(time).unwrap_or_default();
    let mut entries: HashMap<String, Entry> = HashMap::new();
    let mut temps = Vec::new();
    for item in listing.flatten() {
        let file_name = item.file_name();
        let Some(kind) = file_name.to_str().and_then(classify) else {
            continue;
        };
        let Ok((modified, len)) = item.metadata().and_then(|m| Ok((m.modified()?, m.len()))) else {
            continue;
        };
        match kind {
            Name::Index(base) => {
                entries.entry(base.to_string()).or_default().index = Some((modified, len));
            }
            Name::Lock(base) => {
                entries.entry(base.to_string()).or_default().lock = Some(modified);
            }
            Name::Temp(pid) => {
                let age = age_of(modified);
                if age > crate::cache::STALE_TEMP_AGE && writer_is_gone(pid, age) {
                    temps.push(item.path());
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
        } else if age > DEAD_ROOT_GRACE && entry.lock.is_some() {
            check_root.push((base, entry));
        }
    }

    let deadline = Instant::now() + budget;
    let mut removed = 0usize;
    // At least one removal, so even a zero budget makes progress.
    let out_of_time = |removed: usize| removed > 0 && Instant::now() >= deadline;
    for temp in temps {
        if out_of_time(removed) {
            return false;
        }
        removed += usize::from(std::fs::remove_file(temp).is_ok());
    }
    for (base, entry) in victims {
        if out_of_time(removed) {
            return false;
        }
        removed += usize::from(remove_index(dir, &base, &entry));
    }
    for (base, entry) in check_root {
        if out_of_time(removed) {
            return false;
        }
        if root_is_gone(&dir.join(format!("{base}.json.lock"))) {
            removed += usize::from(remove_index(dir, &base, &entry));
        }
    }
    !out_of_time(removed)
}

fn root_is_gone(lock_path: &Path) -> bool {
    let Ok(root) = std::fs::read_to_string(lock_path) else {
        return false;
    };
    root != NO_GIT_ROOT_FALLBACK && is_missing(&root)
}

/// The name alone could match a user's content-hashed file in an overridden directory, so
/// look inside: an index starts with its first field, a lock is empty or holds a root path.
fn is_ours(index_path: &Path, has_index: bool) -> bool {
    let (path, starts): (_, &[&[u8]]) = if has_index {
        (
            index_path.to_path_buf(),
            &[b"{\"windows\":{", b"{\"version\":1,\"occurrences\":"],
        )
    } else {
        (index_path.with_extension("json.lock"), &[b"/"])
    };
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut head = Vec::new();
    if file.take(32).read_to_end(&mut head).is_err() {
        return false;
    }
    (!has_index && head.is_empty()) || starts.iter().any(|s| head.starts_with(s))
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
}
