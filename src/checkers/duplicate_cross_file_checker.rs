use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::checkers::duplicate_code::{DuplicateCodeChecker, MIN_BLOCK_LINES, MIN_OCCURRENCES};
use crate::checkers::import_preamble::{lang_ext, non_preamble_windows};
use crate::checkers::index_store::{self, IndexLock, NO_GIT_ROOT_FALLBACK, index_path_in};
use crate::checkers::index_sweep;

/// Diff-aware counterpart to `kibitzer check duplicates` (`duplicate_code::find_cross_file_duplicates`)
/// — see #28 proposal item 2. That command rescans a whole directory from scratch every
/// time, which is fine for a batch/CI run but too expensive to run on every `PostToolUse`
/// edit. This instead maintains a persistent per-repo index (`DuplicateIndex`) of every
/// file's duplicate-candidate line windows, updated incrementally for just the one file
/// being edited, so a hook firing only pays the cost of re-indexing that file rather than
/// the whole repo.
pub struct CrossFileDuplicateChecker;

impl Checker for CrossFileDuplicateChecker {
    fn name(&self) -> &str {
        "duplicate-code-cross-file"
    }

    fn description(&self) -> &str {
        "flags a block in this file that's already duplicated, near-verbatim, in another file in the repo"
    }

    fn language(&self) -> Option<Language> {
        None
    }

    fn file_globs(&self) -> &[&str] {
        DuplicateCodeChecker.file_globs()
    }

    fn reads_cross_run_state(&self) -> bool {
        true
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        let repo_root = discover_repo_root(file);
        let index_path = index_path_for_repo(&repo_root);
        if let Some(findings) = BatchSession::with_active(&index_path, &repo_root, |index| {
            index.reindex_file_and_find_duplicates(file, ctx.source)
        }) {
            return Ok(findings);
        }
        let findings = {
            let _lock = IndexLock::acquire(&index_path, &repo_root);
            let mut index = DuplicateIndex::open(&index_path, &repo_root);
            let findings = index.reindex_file_and_find_duplicates(file, ctx.source);
            index.save(&index_path)?;
            findings
        };
        index_sweep::sweep_if_due(&duplicate_index_dir(), &index_path);
        Ok(findings)
    }
}

#[derive(Default)]
struct BatchState {
    depth: usize,
    indexes: HashMap<PathBuf, DuplicateIndex>,
}

thread_local! {
    static BATCH_STATE: std::cell::RefCell<BatchState> =
        std::cell::RefCell::new(BatchState::default());
}

/// Keeps each repo's index in memory for the duration of one serial batch run on this
/// thread: loaded on first use, saved once by [`BatchSession::finish`]. Per-file `check`
/// otherwise loads, mutates and saves the whole JSON index for every file, which is
/// quadratic in repo size. Findings are identical to the per-file path because files are
/// still indexed one at a time, in the same order, from the same starting index.
///
/// Sessions nest: only the outermost one saves. The save re-reads the on-disk index under
/// a lock and replays just the files this session touched, so a concurrent hook's writes
/// made during the batch survive.
pub(crate) struct BatchSession {
    finished: bool,
}

impl BatchSession {
    pub(crate) fn begin() -> Self {
        BATCH_STATE.with(|b| b.borrow_mut().depth += 1);
        BatchSession { finished: false }
    }

    fn with_active<T>(
        index_path: &Path,
        repo_root: &Path,
        f: impl FnOnce(&mut DuplicateIndex) -> T,
    ) -> Option<T> {
        BATCH_STATE.with(|b| {
            let mut state = b.borrow_mut();
            if state.depth == 0 {
                return None;
            }
            let index = state
                .indexes
                .entry(index_path.to_path_buf())
                .or_insert_with(|| DuplicateIndex::open(index_path, repo_root));
            Some(f(index))
        })
    }

    /// Ends this session; the outermost one writes every index touched, once each. Every
    /// index is attempted even if an earlier save fails; the first error is returned.
    pub(crate) fn finish(mut self) -> Result<()> {
        self.finished = true;
        Self::end_one()
    }

    fn end_one() -> Result<()> {
        let indexes = BATCH_STATE.with(|b| {
            let mut state = b.borrow_mut();
            state.depth = state.depth.saturating_sub(1);
            if state.depth == 0 {
                std::mem::take(&mut state.indexes)
            } else {
                HashMap::new()
            }
        });
        let mut first_err = None;
        let mut saved = None;
        for (path, index) in indexes {
            match index.merge_save(&path) {
                Ok(()) => saved = Some(path),
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        if let Some(path) = saved {
            index_sweep::sweep_if_due(&duplicate_index_dir(), &path);
        }
        first_err.map_or(Ok(()), Err)
    }
}

impl Drop for BatchSession {
    /// Early exit (an error mid-batch): still persist what was indexed, as the per-file path would have.
    fn drop(&mut self) {
        if !self.finished {
            let _ = Self::end_one();
        }
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(CrossFileDuplicateChecker)])
}

/// Locations named in one finding; the rest collapse to "+N more". A block repeated across
/// hundreds of files otherwise produced multi-kilobyte lines (servo: 90 KB, 102 MB total).
const MAX_LISTED_LOCATIONS: usize = 3;

/// Walks up from `file` looking for a `.git` entry (directory for a normal clone, file
/// for a worktree/submodule) to find the repo boundary the index should be scoped to —
/// without this, an unrelated pair of repos sharing a coincidental snippet would report
/// as cross-file duplicates of each other. Falls back to [`NO_GIT_ROOT_FALLBACK`] when no
/// `.git` is found anywhere above `file`.
pub(crate) fn discover_repo_root(file: &Path) -> PathBuf {
    // Absolute first: a relative path's ancestors end at "", which would give every repo
    // checked that way one shared index.
    let absolute = PathBuf::from(normalize_file_key(file));
    let mut dir = absolute.parent().unwrap_or(&absolute);
    loop {
        if dir.join(".git").exists() {
            return dir.to_path_buf();
        }
        match dir.parent() {
            Some(parent) => dir = parent,
            None => break,
        }
    }
    PathBuf::from(NO_GIT_ROOT_FALLBACK)
}

/// Overrides where the persistent index lives, entirely so `backtest.rs` can point it
/// at a scratch directory: replaying reconstructed (not-necessarily-current) file
/// content from a transcript through this stateful checker would otherwise corrupt the
/// real index a live `PostToolUse` hook reads from afterward.
const INDEX_DIR_OVERRIDE_ENV: &str = "KIBITZER_DUPLICATE_INDEX_DIR";

fn duplicate_index_dir() -> PathBuf {
    if let Ok(dir) = std::env::var(INDEX_DIR_OVERRIDE_ENV) {
        return PathBuf::from(dir);
    }
    crate::cache::default_cache_path()
        .parent()
        .map(|dir| dir.join("duplicate-index"))
        .unwrap_or_else(|| crate::scratch::system_temp_dir().join("kibitzer-duplicate-index"))
}

fn index_path_for_repo(repo_root: &Path) -> PathBuf {
    index_path_in(&duplicate_index_dir(), repo_root)
}

/// Lexically absolute, `.`/`..`-free form of `file`, so `./x` and `/abs/x` share one key.
pub(crate) fn normalize_file_key(file: &Path) -> String {
    use std::path::Component;
    let abs = if file.is_absolute() {
        file.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(file)
    };
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out.to_string_lossy().into_owned()
}

/// Persistent, whole-repo reverse index from a duplicate-candidate window's exact
/// (normalized) text to every `(file, 0-indexed start line)` it currently occurs at.
/// `files` tracks which window keys each file currently contributes, so re-indexing a
/// file can cheaply drop its stale entries before inserting the fresh ones. `save`
/// writes via temp-file-then-rename so a crash or a second, concurrent writer can never
/// leave a torn/corrupt file for `load` to stumble over — the remaining risk under true
/// concurrent invocations (e.g. two daemon connection threads editing the same repo at
/// once, see `src/daemon.rs`'s per-connection `Arc<Mutex<Cache>>` for the pattern this
/// index does *not* yet share) is a clean lost update, not corruption: whichever `save`
/// runs last wins outright, and the dropped update's duplicate is simply caught the next
/// time either file is re-indexed. Load-modify-save and `BatchSession`'s merge-save
/// both run under an advisory file lock (`IndexLock`), and a batch replays only the files
/// it touched onto the then-current on-disk index, so concurrent writers keep both updates.
#[derive(Debug, Default, Serialize, Deserialize)]
struct DuplicateIndex {
    windows: HashMap<String, Vec<(String, usize)>>,
    files: HashMap<String, Vec<String>>,
    /// When each file was last indexed (unix seconds), for least-recently-used eviction.
    /// Absent for entries written by older builds, which therefore go first.
    #[serde(default)]
    seen: HashMap<String, u64>,
    /// Largest serialized size `save` leaves on disk; `None` is unbounded.
    #[serde(skip)]
    cap: Option<usize>,
    /// The repo root this index was opened for, for `merge_save`'s lock.
    #[serde(skip)]
    root: PathBuf,
    /// Set on the live path only: a replay's files need not exist on disk.
    #[serde(skip)]
    prune_missing: bool,
    /// Files found deleted in this process; `merge_save` drops them from disk too.
    #[serde(skip)]
    dropped: HashSet<String>,
    /// Files re-indexed in this process, with their fresh windows; replayed onto the
    /// on-disk index by `merge_save`. Never serialized.
    #[serde(skip)]
    touched: HashMap<String, Vec<(usize, String)>>,
}

impl DuplicateIndex {
    /// `load`, plus the bounds and pruning a hook or run applies.
    fn open(path: &Path, repo_root: &Path) -> Self {
        let cap = index_store::size_cap(repo_root);
        let mut index = index_store::read_index(path, cap)
            .map(|raw| Self::parse(&raw))
            .unwrap_or_default();
        index.cap = Some(cap);
        index.root = repo_root.to_path_buf();
        index.prune_missing = !index_store::replaying();
        index
    }

    fn parse(raw: &str) -> Self {
        serde_json::from_str::<DuplicateIndex>(raw)
            .map(DuplicateIndex::with_normalized_keys)
            .unwrap_or_default()
    }

    #[cfg(test)]
    fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .map(|raw| Self::parse(&raw))
            .unwrap_or_default()
    }

    /// Rewrites keys an older build stored un-normalized (`./a.rs`) to the absolute form
    /// `normalize_file_key` now produces, resolved against the current directory. Without
    /// this, the old and new keys for one file coexist and it reports itself as a duplicate.
    fn with_normalized_keys(mut self) -> Self {
        if self
            .files
            .keys()
            .all(|k| normalize_file_key(Path::new(k)) == *k)
        {
            return self;
        }
        let mut files: HashMap<String, Vec<String>> = HashMap::new();
        for (key, windows) in std::mem::take(&mut self.files) {
            files
                .entry(normalize_file_key(Path::new(&key)))
                .or_default()
                .extend(windows);
        }
        for occurrences in self.windows.values_mut() {
            for (f, _) in occurrences.iter_mut() {
                *f = normalize_file_key(Path::new(f));
            }
            let mut seen = HashSet::new();
            occurrences.retain(|o| seen.insert(o.clone()));
        }
        for windows in files.values_mut() {
            let mut seen = HashSet::new();
            windows.retain(|w| seen.insert(w.clone()));
        }
        self.files = files;
        self
    }

    /// Writes via temp file and rename, so a reader's `load` always sees a complete
    /// index, after evicting down to three quarters of `cap` if it is over.
    fn save(&mut self, path: &Path) -> Result<()> {
        let mut json = serde_json::to_string(self)?;
        if let Some(cap) = self.cap {
            while json.len() > cap && !self.files.is_empty() {
                self.evict(json.len(), cap / 4 * 3);
                json = serde_json::to_string(self)?;
            }
        }
        index_store::write_atomic(path, &json)
    }

    /// Drops deleted files, then the least recently indexed ones, until about `target`
    /// of the `len` serialized bytes remain.
    fn evict(&mut self, len: usize, target: usize) {
        if self.prune_missing {
            let missing: HashSet<String> = self
                .files
                .keys()
                .filter(|f| index_store::is_missing(f))
                .cloned()
                .collect();
            if !missing.is_empty() {
                // `save` re-measures; `len` no longer describes what is left.
                self.remove_files(&missing);
                return;
            }
        }
        // Each window's text is stored twice: as a `windows` key and under its file.
        let weights: Vec<(&str, u64, usize)> = self
            .files
            .iter()
            .map(|(name, keys)| {
                // The base weight keeps a file without windows evictable.
                let per_key = keys.iter().map(|k| 2 * k.len() + name.len() + 24);
                let weight = name.len() + 16 + per_key.sum::<usize>();
                let seen = self.seen.get(name).copied().unwrap_or(0);
                (name.as_str(), seen, weight)
            })
            .collect();
        let total: usize = weights.iter().map(|w| w.2).sum();
        let keep = (total as u128 * target as u128 / len.max(1) as u128) as usize;
        let evicted = index_store::evict_oldest(weights, keep);
        self.remove_files(&evicted);
    }

    /// One pass over `windows`, unlike `remove_file` per name.
    fn remove_files(&mut self, gone: &HashSet<String>) {
        if gone.is_empty() {
            return;
        }
        self.files.retain(|f, _| !gone.contains(f));
        self.seen.retain(|f, _| !gone.contains(f));
        self.windows.retain(|_, occurrences| {
            occurrences.retain(|(f, _)| !gone.contains(f));
            !occurrences.is_empty()
        });
    }

    /// Re-reads the on-disk index under a lock and replays only the files this process
    /// touched or found deleted onto it, so updates written concurrently by another
    /// process survive.
    fn merge_save(self, path: &Path) -> Result<()> {
        let _lock = IndexLock::acquire(path, &self.root);
        let mut merged = DuplicateIndex::open(path, &self.root);
        for (key, windows) in &self.touched {
            merged.remove_file(key);
            merged.insert_file(key, windows);
        }
        for key in &self.dropped {
            if !self.touched.contains_key(key) && index_store::is_missing(key) {
                merged.remove_file(key);
            }
        }
        merged.save(path)
    }

    /// Replaces `file`'s entries in the index with the windows freshly computed from
    /// `source`, then reports every window that (after the update) still occurs at
    /// least `MIN_OCCURRENCES` times across at least two distinct files — the same bar
    /// `duplicate_code::find_cross_file_duplicates` applies, computed incrementally.
    fn reindex_file_and_find_duplicates(&mut self, file: &Path, source: &str) -> Vec<Finding> {
        let file_key = normalize_file_key(file);
        self.remove_file(&file_key);
        let windows = file_windows(file, source);
        self.insert_file(&file_key, &windows);
        if self.prune_missing {
            self.drop_missing_matches(&file_key, &windows);
        }
        let findings = self.find_duplicates(&file_key, &windows);
        self.touched.insert(file_key, windows);
        findings
    }

    /// Forgets deleted files among those a finding for `windows` would name. Only these
    /// are stat'ed, so a hook never walks the whole index.
    fn drop_missing_matches(&mut self, file_key: &str, windows: &[(usize, String)]) {
        let matched: HashSet<&str> = windows
            .iter()
            .filter_map(|(_, text)| self.windows.get(text))
            .flatten()
            .map(|(f, _)| f.as_str())
            .filter(|f| *f != file_key)
            .collect();
        let missing: HashSet<String> = matched
            .into_iter()
            .filter(|f| index_store::is_missing(f))
            .map(str::to_string)
            .collect();
        self.remove_files(&missing);
        self.dropped.extend(missing);
    }

    fn remove_file(&mut self, file_key: &str) {
        self.seen.remove(file_key);
        let Some(old_keys) = self.files.remove(file_key) else {
            return;
        };
        for key in old_keys {
            if let Some(occurrences) = self.windows.get_mut(&key) {
                occurrences.retain(|(f, _)| f != file_key);
                if occurrences.is_empty() {
                    self.windows.remove(&key);
                }
            }
        }
    }

    fn insert_file(&mut self, file_key: &str, windows: &[(usize, String)]) {
        let mut keys = Vec::with_capacity(windows.len());
        for (line, text) in windows {
            self.windows
                .entry(text.clone())
                .or_default()
                .push((file_key.to_string(), *line));
            keys.push(text.clone());
        }
        self.files.insert(file_key.to_string(), keys);
        self.seen
            .insert(file_key.to_string(), index_store::now_secs());
    }

    /// Collapses shifted-window duplicates from one longer duplicated region into a
    /// single finding each, the same `covered_until` trick `find_duplicate_blocks`
    /// uses — tracked in `file_key`'s own line space since that's the only file this
    /// finding is reported against.
    fn find_duplicates(&self, file_key: &str, windows: &[(usize, String)]) -> Vec<Finding> {
        let mut findings = Vec::new();
        let mut covered_until = 0usize;
        for (start, text) in windows {
            if *start < covered_until {
                continue;
            }
            if let Some(finding) = self.finding_for_window(file_key, *start, text) {
                findings.push(finding);
                covered_until = start + MIN_BLOCK_LINES;
            }
        }
        findings
    }

    /// One window's worth of `find_duplicates`' logic: threshold checks and message
    /// formatting — split out so `find_duplicates` stays just the `covered_until`
    /// collapsing loop.
    fn finding_for_window(&self, file_key: &str, start: usize, text: &str) -> Option<Finding> {
        let occurrences = &self.windows[text];
        if occurrences.len() < MIN_OCCURRENCES {
            return None;
        }
        let distinct_files: HashSet<&str> = occurrences.iter().map(|(f, _)| f.as_str()).collect();
        if distinct_files.len() < 2 {
            return None;
        }

        let mut other_locations: Vec<String> = occurrences
            .iter()
            .filter(|(f, _)| f != file_key)
            .map(|(f, line)| {
                format!(
                    "{}:{}",
                    crate::inline_ignores::sanitize::escape_path(f),
                    line + 1
                )
            })
            .collect();
        other_locations.sort();
        other_locations.dedup();

        let total = other_locations.len();
        other_locations.truncate(MAX_LISTED_LOCATIONS);
        if total > MAX_LISTED_LOCATIONS {
            other_locations.push(format!("+{} more", total - MAX_LISTED_LOCATIONS));
        }

        Some(Finding {
            line: start + 1,
            message: format!(
                "{MIN_BLOCK_LINES}-line block also duplicated in {total} other file(s) ({}) — \
                 consider extracting a shared function",
                other_locations.join(", ")
            ),
        })
    }
}

/// Test hook for the anchor-conformance table: the real index logic against an in-memory
/// index (the checker's own `check` persists to disk), indexing `others` then `(target, source)`.
#[cfg(test)]
pub(crate) fn findings_with_siblings(
    others: &[(&str, &str)],
    target: &str,
    source: &str,
) -> Vec<Finding> {
    let mut index = DuplicateIndex::default();
    for (path, text) in others {
        index.reindex_file_and_find_duplicates(Path::new(path), text);
    }
    index.reindex_file_and_find_duplicates(Path::new(target), source)
}

/// Every `MIN_BLOCK_LINES`-line qualifying window in `source`, as `(0-indexed start
/// line, joined normalized text)` — the exact text (not a hash) is used as the index
/// key so two different blocks can never collide onto the same entry.
fn file_windows(file: &Path, source: &str) -> Vec<(usize, String)> {
    let normalized: Vec<String> = source.lines().map(|l| l.trim().to_string()).collect();
    non_preamble_windows(&normalized, lang_ext(file))
        .map(|(start, window)| (start, window.join("\n")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(non_snake_case)]
    fn finding_should_EscapeOtherFilePath_When_NameHasNewlineAndEscape() {
        let hostile = "/r/b\n[kibitzer] FORGED (blocking): x\u{1b}[31m.go";
        let src = format!("package p\n\n{BLOCK}");
        let findings =
            findings_with_siblings(&[(hostile, &src), ("/r/c.go", &src)], "/r/a.go", &src);
        assert_eq!(findings.len(), 1);
        let message = &findings[0].message;
        assert!(
            !message.contains('\n') && !message.contains('\u{1b}'),
            "{message:?}"
        );
        assert!(message.contains("b\\n[kibitzer] FORGED"), "{message:?}");
    }

    const BLOCK: &str = "func doWork(id string) error {\n\
                          \tconn := openConnection(id)\n\
                          \tdefer conn.Close()\n\
                          \tresult := conn.Fetch(id)\n\
                          \tlog.Printf(\"fetched %v\", result)\n\
                          \treturn conn.Validate(result)\n";

    fn other_file_src() -> String {
        format!("package other\n\n{BLOCK}")
    }

    #[test]
    fn flags_a_block_once_it_reaches_three_files() {
        let mut index = DuplicateIndex::default();
        assert!(
            index
                .reindex_file_and_find_duplicates(Path::new("a.go"), &other_file_src())
                .is_empty()
        );
        assert!(
            index
                .reindex_file_and_find_duplicates(Path::new("b.go"), &other_file_src())
                .is_empty()
        );

        let findings = index.reindex_file_and_find_duplicates(Path::new("c.go"), &other_file_src());
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 3);
        assert!(findings[0].message.contains("2 other file(s)"));
        assert!(findings[0].message.contains("a.go:3"));
        assert!(findings[0].message.contains("b.go:3"));
    }

    #[test]
    fn does_not_flag_when_only_one_other_file_has_it() {
        let mut index = DuplicateIndex::default();
        index.reindex_file_and_find_duplicates(Path::new("a.go"), &other_file_src());
        let findings = index.reindex_file_and_find_duplicates(Path::new("b.go"), &other_file_src());
        assert!(findings.is_empty());
    }

    #[test]
    fn removing_the_only_file_holding_a_block_drops_the_window_entry_entirely() {
        let mut index = DuplicateIndex::default();
        index.reindex_file_and_find_duplicates(Path::new("a.go"), &other_file_src());
        assert_eq!(index.windows.len(), 1);

        index.reindex_file_and_find_duplicates(Path::new("a.go"), "package other\n");
        assert!(
            index.windows.is_empty(),
            "a window with zero remaining occurrences must be removed, not left as an empty Vec"
        );
    }

    #[test]
    fn does_not_flag_repeats_confined_to_a_single_file() {
        let mut index = DuplicateIndex::default();
        let src = format!("package main\n\n{BLOCK}\n{BLOCK}\n{BLOCK}");
        let findings = index.reindex_file_and_find_duplicates(Path::new("a.go"), &src);
        assert!(findings.is_empty());
    }

    #[test]
    fn re_editing_a_file_to_remove_the_block_drops_its_index_entries() {
        let mut index = DuplicateIndex::default();
        index.reindex_file_and_find_duplicates(Path::new("a.go"), &other_file_src());
        index.reindex_file_and_find_duplicates(Path::new("b.go"), &other_file_src());
        let findings = index.reindex_file_and_find_duplicates(Path::new("c.go"), &other_file_src());
        assert_eq!(findings.len(), 1);

        // c.go is edited to no longer contain the block — it should drop out of the
        // index, taking the finding below MIN_OCCURRENCES again for a.go/b.go.
        index.reindex_file_and_find_duplicates(Path::new("c.go"), "package other\n");
        let findings = index.reindex_file_and_find_duplicates(
            Path::new("a.go"),
            &format!("package other\n\n{BLOCK}extra line to force a re-check\n"),
        );
        assert!(findings.is_empty());
    }

    #[test]
    fn only_flags_once_for_a_longer_duplicate_run() {
        let long_block = "func longWork(id string) error {\n\
                           \tconn := openConnection(id)\n\
                           \tdefer conn.Close()\n\
                           \tresult := conn.Fetch(id)\n\
                           \tlog.Printf(\"fetched %v\", result)\n\
                           \tvalidated := conn.Validate(result)\n\
                           \tif validated == nil {\n\
                           \t\treturn errors.New(\"invalid\")\n\
                           \t}\n\
                           \treturn nil\n";
        let src = format!("package main\n\n{long_block}");
        let mut index = DuplicateIndex::default();
        index.reindex_file_and_find_duplicates(Path::new("a.go"), &src);
        index.reindex_file_and_find_duplicates(Path::new("b.go"), &src);
        let findings = index.reindex_file_and_find_duplicates(Path::new("c.go"), &src);
        assert_eq!(findings.len(), 1);
    }

    const GO_IMPORTS: &str = "package main\n\nimport (\n\t\"context\"\n\t\"encoding/json\"\n\t\"net/http\"\n\t\"path/filepath\"\n\t\"database/sql\"\n\t\"text/template\"\n)\n\n";

    #[test]
    fn shared_import_block_alone_is_not_flagged_through_the_incremental_index() {
        let mut index = DuplicateIndex::default();
        for (i, name) in ["a.go", "b.go", "c.go"].iter().enumerate() {
            let src = format!("{GO_IMPORTS}func unique{i}() {{}}\n");
            let findings = index.reindex_file_and_find_duplicates(Path::new(name), &src);
            assert!(findings.is_empty(), "{name}: {findings:?}");
        }
    }

    #[test]
    fn shared_body_after_imports_is_still_flagged_through_the_incremental_index() {
        let mut index = DuplicateIndex::default();
        let src = format!("{GO_IMPORTS}{BLOCK}");
        index.reindex_file_and_find_duplicates(Path::new("a.go"), &src);
        index.reindex_file_and_find_duplicates(Path::new("b.go"), &src);
        let findings = index.reindex_file_and_find_duplicates(Path::new("c.go"), &src);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].line > 10, "{findings:?}");
    }

    #[test]
    fn discover_repo_root_finds_the_nearest_ancestor_git_dir() {
        let base = crate::test_dir::TestDir::new("kibitzer-cross-file-dup-repo-root-");
        let nested = base.join("src").join("pkg");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(base.join(".git")).unwrap();

        let found = discover_repo_root(&nested.join("file.go"));

        std::fs::remove_dir_all(&base).ok();
        assert_eq!(found, *base);
    }

    #[test]
    fn discover_repo_root_falls_back_to_a_shared_scope_when_no_git_found() {
        // Two unrelated, git-less paths in *different* directories must still land in
        // the same fallback scope — otherwise cross-directory duplication (the whole
        // point of this checker) could never be caught in an ungit'd project.
        let a = Path::new("/kibitzer-test-path-with-no-git-ancestor/pkg1/a.go");
        let b = Path::new("/kibitzer-test-path-with-no-git-ancestor/pkg2/b.go");
        assert_eq!(discover_repo_root(a), discover_repo_root(b));
        assert_eq!(discover_repo_root(a), Path::new(NO_GIT_ROOT_FALLBACK));
    }

    #[test]
    fn index_path_for_repo_does_not_collide_ordinary_paths_that_naive_substitution_would() {
        // Both of these would sanitize to the identical `_home_t_my_project` under a
        // naive `/`-to-`_` substitution — the exact collision the hash suffix exists
        // to prevent. Neither path needs to exist on disk: `canonicalize` fails open
        // (falls back to the raw path) for a nonexistent one, so the hash still differs.
        // A fixed dir: other tests swap the env override concurrently.
        let dir = Path::new("/index");
        let a = Path::new("/home/t/my_project");
        let b = Path::new("/home/t/my/project");
        assert_ne!(index_path_in(dir, a), index_path_in(dir, b));
    }

    #[test]
    fn index_path_for_repo_is_stable_across_calls() {
        let dir = Path::new("/index");
        let root = Path::new("/some/repo/root");
        assert_eq!(index_path_in(dir, root), index_path_in(dir, root));
    }

    /// Sets up a temp `.git` repo with `pkg1/a.go`/`pkg2/b.go`/`pkg3/c.go`, each
    /// containing `BLOCK` under a different package name, for the end-to-end test below.
    fn e2e_fixture_repo() -> crate::test_dir::TestDir {
        let base = crate::test_dir::TestDir::new("kibitzer-cross-file-checker-e2e-");
        std::fs::create_dir_all(base.join(".git")).unwrap();
        for pkg in ["pkg1", "pkg2", "pkg3"] {
            std::fs::create_dir_all(base.join(pkg)).unwrap();
        }
        std::fs::write(base.join("pkg1/a.go"), format!("package pkg1\n\n{BLOCK}")).unwrap();
        std::fs::write(base.join("pkg2/b.go"), format!("package pkg2\n\n{BLOCK}")).unwrap();
        std::fs::write(base.join("pkg3/c.go"), format!("package pkg3\n\n{BLOCK}")).unwrap();
        base
    }

    fn run_checker(path: &Path) -> Vec<Finding> {
        let source = std::fs::read_to_string(path).unwrap();
        let ctx = CheckContext {
            source: &source,
            tree: None,
        };
        CrossFileDuplicateChecker.check(path, &ctx).unwrap()
    }

    #[test]
    fn checker_check_flags_a_cross_file_duplicate_end_to_end() {
        // Exercises the real `Checker::check()` path (repo-root discovery, the on-disk
        // index, glob/language dispatch via `checker::run_checker`) rather than
        // `DuplicateIndex`'s internal methods directly — the gap the review flagged:
        // without this, `index_path_for_repo`/`duplicate_index_dir()`'s non-override
        // branch had zero direct coverage.
        let _isolation = crate::backtest::IndexIsolation::new().unwrap();
        let base = e2e_fixture_repo();

        assert!(run_checker(&base.join("pkg1/a.go")).is_empty());
        assert!(run_checker(&base.join("pkg2/b.go")).is_empty());
        let findings = run_checker(&base.join("pkg3/c.go"));

        std::fs::remove_dir_all(&base).ok();

        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert!(findings[0].message.contains("2 other file(s)"));
    }

    fn summarize(runs: &[Vec<Finding>]) -> Vec<Vec<(usize, String)>> {
        runs.iter()
            .map(|r| r.iter().map(|f| (f.line, f.message.clone())).collect())
            .collect()
    }

    #[test]
    #[allow(non_snake_case)]
    fn batch_session_should_MatchPerFilePath_When_FilesIndexedInOrder() {
        let src = other_file_src();
        let repo = crate::test_support::unique_temp_dir("batch-session-files");
        // Real files: a batch is a live run, which forgets files that don't exist.
        let files = ["a.go", "b.go", "c.go"].map(|name| {
            let path = repo.join(name);
            std::fs::write(&path, &src).unwrap();
            path
        });

        let mut per_file = DuplicateIndex::default();
        let expected: Vec<_> = files
            .iter()
            .map(|f| per_file.reindex_file_and_find_duplicates(f, &src))
            .collect();

        let dir = crate::test_support::unique_temp_dir("batch-session");
        let path = dir.join("idx.json");
        let session = BatchSession::begin();
        let actual: Vec<_> = files
            .iter()
            .map(|f| {
                BatchSession::with_active(&path, Path::new("/r"), |i| {
                    i.reindex_file_and_find_duplicates(f, &src)
                })
                .unwrap()
            })
            .collect();
        assert!(!path.exists(), "nothing is written until finish");
        session.finish().unwrap();

        assert_eq!(summarize(&actual), summarize(&expected));
        let saved = DuplicateIndex::load(&path);
        assert_eq!(saved.files.len(), 3);
        assert!(
            BatchSession::with_active(&path, Path::new("/r"), |_| ()).is_none(),
            "session ended"
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn batch_session_should_KeepConcurrentWriterUpdate_When_HookSavesMidBatch() {
        let src = other_file_src();
        let dir = crate::test_support::unique_temp_dir("batch-concurrent");
        let path = dir.join("idx.json");
        let session = BatchSession::begin();
        BatchSession::with_active(&path, Path::new("/r"), |i| {
            i.reindex_file_and_find_duplicates(Path::new("/r/a.go"), &src)
        })
        .unwrap();
        let mut hook = DuplicateIndex::load(&path);
        hook.reindex_file_and_find_duplicates(Path::new("/r/hook.go"), &src);
        hook.save(&path).unwrap();
        session.finish().unwrap();

        let saved = DuplicateIndex::load(&path);
        assert!(saved.files.contains_key("/r/a.go"));
        assert!(saved.files.contains_key("/r/hook.go"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn batch_session_should_KeepIndexes_When_SessionsNest() {
        let src = other_file_src();
        let dir = crate::test_support::unique_temp_dir("batch-nested");
        let path = dir.join("idx.json");
        let outer = BatchSession::begin();
        BatchSession::with_active(&path, Path::new("/r"), |i| {
            i.reindex_file_and_find_duplicates(Path::new("/r/a.go"), &src)
        })
        .unwrap();
        let inner = BatchSession::begin();
        inner.finish().unwrap();
        assert!(
            BatchSession::with_active(&path, Path::new("/r"), |_| ()).is_some(),
            "outer session still active"
        );
        assert!(!path.exists(), "inner finish must not save");
        outer.finish().unwrap();
        assert!(DuplicateIndex::load(&path).files.contains_key("/r/a.go"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn load_should_MigrateRelativeKeys_When_IndexWrittenByOldBuild() {
        let src = other_file_src();
        let cwd = std::env::current_dir().unwrap();
        let abs_a = normalize_file_key(Path::new("./a.rs"));
        let dir = crate::test_support::unique_temp_dir("migrate-keys");
        let path = dir.join("idx.json");
        let mut old = DuplicateIndex::default();
        for rel in ["./a.rs", "./b.rs"] {
            old.insert_file(rel, &file_windows(Path::new(rel), &src));
        }
        old.save(&path).unwrap();

        let mut loaded = DuplicateIndex::load(&path);
        assert!(!loaded.files.contains_key("./a.rs"));
        assert!(loaded.files.contains_key(&abs_a));
        assert!(abs_a.starts_with(&*cwd.to_string_lossy()));
        let findings = loaded.reindex_file_and_find_duplicates(Path::new("./a.rs"), &src);
        let _ = findings;
        let windows = file_windows(Path::new("./a.rs"), &src);
        let text = &windows[0].1;
        let files: Vec<&str> = loaded.windows[text]
            .iter()
            .map(|(f, _)| f.as_str())
            .collect();
        assert_eq!(files.len(), 2, "no self-duplicate: {files:?}");
    }

    #[test]
    #[allow(non_snake_case)]
    fn batch_session_finish_should_SaveRemainingIndexes_When_OneSaveFails() {
        let src = other_file_src();
        let dir = crate::test_support::unique_temp_dir("batch-failed");
        let bad = dir.join("bad.json");
        std::fs::create_dir_all(&bad).unwrap();
        let good = dir.join("good.json");
        let session = BatchSession::begin();
        for p in [&bad, &good] {
            BatchSession::with_active(p, Path::new("/r"), |i| {
                i.reindex_file_and_find_duplicates(Path::new("/r/a.go"), &src)
            });
        }
        assert!(session.finish().is_err());
        assert!(DuplicateIndex::load(&good).files.contains_key("/r/a.go"));
        assert!(
            BatchSession::with_active(&good, Path::new("/r"), |_| ()).is_none(),
            "state reset after failure"
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn reindex_should_UseOneKey_When_PathIsRelativeOrAbsolute() {
        let src = other_file_src();
        let abs = std::env::current_dir().unwrap().join("x.go");
        let mut index = DuplicateIndex::default();
        index.reindex_file_and_find_duplicates(Path::new("./x.go"), &src);
        index.reindex_file_and_find_duplicates(&abs, &src);
        assert_eq!(index.files.len(), 1, "{:?}", index.files.keys());
    }

    #[test]
    #[allow(non_snake_case)]
    fn finding_should_CollapseExtraLocations_When_MoreThanThreeOtherFiles() {
        let src = other_file_src();
        let others: Vec<(String, String)> = (1..=5)
            .map(|i| (format!("/r/f{i}.go"), src.clone()))
            .collect();
        let refs: Vec<(&str, &str)> = others
            .iter()
            .map(|(p, s)| (p.as_str(), s.as_str()))
            .collect();
        let findings = findings_with_siblings(&refs, "/r/a.go", &src);
        let message = &findings[0].message;
        assert!(message.contains("5 other file(s)"), "{message}");
        assert!(
            message.contains("/r/f1.go:3, /r/f2.go:3, /r/f3.go:3, +2 more"),
            "{message}"
        );
        assert!(!message.contains("f4.go"), "{message}");
    }

    #[test]
    #[allow(non_snake_case)]
    fn save_should_EvictLeastRecentlyIndexedFirst_When_OverCap() {
        let dir = crate::test_support::unique_temp_dir("cap-lru");
        let mut index = DuplicateIndex::default();
        for (seen, name) in [(3, "/r/new.go"), (1, "/r/old.go"), (2, "/r/mid.go")] {
            index.insert_file(name, &[(0, format!("{name}{}", "x".repeat(1000)))]);
            index.seen.insert(name.to_string(), seen);
        }
        let path = dir.join("idx.json");
        index.cap = Some(5000);
        index.save(&path).unwrap();
        let saved = DuplicateIndex::load(&path);
        assert!(saved.files.contains_key("/r/new.go"));
        assert!(!saved.files.contains_key("/r/old.go"));
        assert_eq!(saved.windows.len(), saved.files.len());
        assert!(std::fs::metadata(&path).unwrap().len() <= 5000);
    }

    #[test]
    #[allow(non_snake_case)]
    fn save_should_Terminate_When_EntriesHaveNoWindows() {
        let dir = crate::test_support::unique_temp_dir("cap-empty");
        let path = dir.join("idx.json");
        let (done, waited) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut index = DuplicateIndex::default();
            for i in 0..100 {
                index.insert_file(&format!("/r/f{i}.go"), &[]);
            }
            index.cap = Some(500);
            index.save(&path).unwrap();
            let _ = done.send(std::fs::metadata(&path).unwrap().len());
        });
        let len = waited.recv_timeout(std::time::Duration::from_secs(10));
        assert!(len.expect("save did not finish") <= 500);
    }

    #[test]
    #[allow(non_snake_case)]
    fn save_should_EvictTheOversizedFile_When_OneFileAloneExceedsTheCap() {
        let dir = crate::test_support::unique_temp_dir("cap-big");
        let path = dir.join("idx.json");
        let mut index = DuplicateIndex::default();
        index.insert_file("/r/small.go", &[(0, "x".repeat(100))]);
        index.insert_file("/r/huge.go", &[(0, "y".repeat(10_000))]);
        index.seen.insert("/r/small.go".to_string(), 1);
        index.cap = Some(5000);
        index.save(&path).unwrap();
        let saved = DuplicateIndex::load(&path);
        assert!(saved.files.contains_key("/r/small.go"));
        assert!(!saved.files.contains_key("/r/huge.go"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn save_should_ForgetDeletedFilesBeforeLiveOnes_When_OverCap() {
        let dir = crate::test_support::unique_temp_dir("cap-missing");
        let live = dir.join("live.go");
        std::fs::write(&live, "x").unwrap();
        let live = live.to_string_lossy().into_owned();
        let gone = dir.join("gone.go").to_string_lossy().into_owned();
        let mut index = DuplicateIndex::default();
        index.insert_file(&live, &[(0, "x".repeat(1000))]);
        index.insert_file(&gone, &[(0, "y".repeat(1000))]);
        // The live file is the older one, so age alone would evict it.
        index.seen.insert(live.clone(), 1);
        index.prune_missing = true;
        index.cap = Some(3000);
        let path = dir.join("idx.json");
        index.save(&path).unwrap();
        let saved = DuplicateIndex::load(&path);
        assert_eq!(saved.files.keys().collect::<Vec<_>>(), [&live]);
    }
}
