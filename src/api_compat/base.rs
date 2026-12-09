//! Merge-base version of a file via `git show`, bounded by the shared git budget.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::git_cmd::{BASELINE_TIMEOUT, bounded_output, git_command};

/// Branches a PR is conventionally diffed against, most authoritative first.
const BASE_CANDIDATES: [&str; 5] = [
    "origin/HEAD",
    "origin/master",
    "origin/main",
    "master",
    "main",
];
/// Pins the comparison ref (any `git show`-able rev), e.g. `HEAD~1` for historical backtests.
pub(crate) const BASE_ENV: &str = "KIBITZER_API_COMPAT_BASE";
const MERGE_BASE_TTL: Duration = Duration::from_secs(30);

fn git_stdout(root: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = git_command(root);
    cmd.args(args);
    let out = bounded_output(cmd, BASELINE_TIMEOUT).filter(|o| o.status.success())?;
    String::from_utf8(out.stdout).ok()
}

/// The ref a file is compared against: merge-base of `HEAD` with the first resolvable default
/// branch, else `HEAD` itself (uncommitted edits against the last commit). Cached briefly so a
/// batch run does not re-resolve it per file.
fn base_ref(root: &Path) -> String {
    if let Ok(pinned) = std::env::var(BASE_ENV)
        && !pinned.trim().is_empty()
        && !pinned.trim().starts_with('-')
    {
        return pinned.trim().to_string();
    }
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (Instant, String)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Ok(map) = cache.lock()
        && let Some((at, sha)) = map.get(root)
        && at.elapsed() < MERGE_BASE_TTL
    {
        return sha.clone();
    }
    let found = BASE_CANDIDATES
        .iter()
        .find_map(|cand| git_stdout(root, &["merge-base", "HEAD", cand]))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    // A failed lookup (timeout, no default branch) is not cached: the next file retries.
    let Some(resolved) = found else {
        return "HEAD".to_string();
    };
    if let Ok(mut map) = cache.lock() {
        map.insert(root.to_path_buf(), (Instant::now(), resolved.clone()));
    }
    resolved
}

/// Top-level directory of the repo containing `dir`, cached per directory for a batch run.
fn repo_root(dir: &Path) -> Option<PathBuf> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (Instant, PathBuf)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Ok(map) = cache.lock()
        && let Some((at, root)) = map.get(dir)
        && at.elapsed() < MERGE_BASE_TTL
    {
        return Some(root.clone());
    }
    let root = PathBuf::from(git_stdout(dir, &["rev-parse", "--show-toplevel"])?.trim())
        .canonicalize()
        .ok()?;
    if let Ok(mut map) = cache.lock() {
        map.insert(dir.to_path_buf(), (Instant::now(), root.clone()));
    }
    Some(root)
}

/// Hash of the baseline a file is compared against, so a result cache can tell that a commit,
/// rebase or fetch moved the base even though the file itself did not change.
pub(crate) fn baseline_fingerprint(file: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    base_source(file).hash(&mut h);
    h.finish()
}

/// Contents of `file` at the merge base, or `None` when it is new, outside a repo, or git is
/// unavailable or out of budget (no baseline means nothing to compare, not a finding).
pub(crate) fn base_source(file: &Path) -> Option<String> {
    let abs = file.canonicalize().ok()?;
    let root = repo_root(abs.parent()?)?;
    let rel = abs
        .strip_prefix(&root)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");
    let base = base_ref(&root);
    git_stdout(&root, &["show", &format!("{base}:{rel}")])
}
