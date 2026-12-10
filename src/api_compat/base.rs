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
/// How long a resolved `repo_root` is reused; the toplevel of a directory does not move.
const REPO_ROOT_TTL: Duration = Duration::from_secs(30);
/// How long the ref state is trusted before re-reading it. A batch resolves hundreds of files
/// inside this window; a hook or daemon request after an edit sees a commit or fetch at once.
const REF_STATE_TTL: Duration = Duration::from_secs(1);

fn git_stdout(root: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = git_command(root);
    cmd.args(args);
    let out = bounded_output(cmd, BASELINE_TIMEOUT).filter(|o| o.status.success())?;
    String::from_utf8(out.stdout).ok()
}

/// Commit ids of `HEAD` and every ref `base_ref` may merge-base against; changes when a commit,
/// checkout, fetch or rebase moves the comparison base.
fn ref_state(root: &Path) -> Option<String> {
    let head = git_stdout(root, &["rev-parse", "HEAD"])?;
    let mut args = vec!["for-each-ref", "--format=%(objectname) %(refname)"];
    args.extend([
        "refs/remotes/origin/HEAD",
        "refs/remotes/origin/master",
        "refs/remotes/origin/main",
        "refs/heads/master",
        "refs/heads/main",
    ]);
    let refs = git_stdout(root, &args)?;
    Some(format!("{}\n{refs}", head.trim()))
}

/// The ref a file is compared against: merge-base of `HEAD` with the first resolvable default
/// branch, else `HEAD` itself (uncommitted edits against the last commit). Reused only while
/// the ref state is unchanged, re-checked at most once per `REF_STATE_TTL`.
fn base_ref(root: &Path) -> String {
    if let Ok(pinned) = std::env::var(BASE_ENV)
        && !pinned.trim().is_empty()
        && !pinned.trim().starts_with('-')
    {
        return pinned.trim().to_string();
    }
    struct Resolved {
        checked: Instant,
        state: String,
        base: String,
    }
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Resolved>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let cached = cache.lock().ok().and_then(|m| {
        m.get(root)
            .map(|r| (r.checked, r.state.clone(), r.base.clone()))
    });
    if let Some((checked, _, base)) = &cached
        && checked.elapsed() < REF_STATE_TTL
    {
        return base.clone();
    }
    let state = ref_state(root);
    if let (Some((_, old, base)), Some(now)) = (&cached, &state)
        && old == now
    {
        if let Ok(mut map) = cache.lock()
            && let Some(r) = map.get_mut(root)
        {
            r.checked = Instant::now();
        }
        return base.clone();
    }
    let found = BASE_CANDIDATES
        .iter()
        .find_map(|cand| git_stdout(root, &["merge-base", "HEAD", cand]))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    // A failed lookup (timeout, no default branch) is not cached: the next file retries.
    let (Some(resolved), Some(state)) = (found, state) else {
        return "HEAD".to_string();
    };
    if let Ok(mut map) = cache.lock() {
        map.insert(
            root.to_path_buf(),
            Resolved {
                checked: Instant::now(),
                state,
                base: resolved.clone(),
            },
        );
    }
    resolved
}

/// Top-level directory of the repo containing `dir`, cached per directory for a batch run.
fn repo_root(dir: &Path) -> Option<PathBuf> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (Instant, PathBuf)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Ok(map) = cache.lock()
        && let Some((at, root)) = map.get(dir)
        && at.elapsed() < REPO_ROOT_TTL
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
    if file.extension().is_some_and(|e| e == "go") {
        go_siblings_stamp(file).hash(&mut h);
    }
    h.finish()
}

/// (name, length, mtime) of the same-directory `.go` files the Go checker reads to decide a
/// symbol moved rather than vanished, so adding, editing or deleting one invalidates a cache.
fn go_siblings_stamp(file: &Path) -> Vec<(String, u64, Option<std::time::SystemTime>)> {
    let Some(entries) = file.parent().and_then(|d| std::fs::read_dir(d).ok()) else {
        return Vec::new();
    };
    let mut stamps: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".go") || name.ends_with("_test.go") {
                return None;
            }
            let meta = e.metadata().ok()?;
            Some((name, meta.len(), meta.modified().ok()))
        })
        .collect();
    stamps.sort();
    stamps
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
