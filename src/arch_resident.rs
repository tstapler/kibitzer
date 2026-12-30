//! The daemon's resident architecture models (plan Epic 4): one slot per repo root, holding a
//! [`ModelState`] kept current by a full worktree stat sweep before every query.
//!
//! Every query stat-checks the whole tracked file set before answering. The walk that finds new
//! files is skipped, on repos where it is slow, while [`crate::arch_fence`] shows no change and
//! the last one is younger than `sweep_min_interval_ms`; an answer whose walk is older than
//! `staleness_bound_ms` is refused.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::arch_assemble::{path_ordered, read_files};
use crate::arch_fence::{DirStamps, FenceState, GitFence, Stamp, stamp_of};
use crate::arch_model::{ArchModel, PruneConfig};
use crate::arch_query::ArchQuery;
use crate::arch_state::{ApplyOutcome, FileChange, MANIFEST_NAMES, ModelState, RebuildReason};
use crate::arch_telemetry::{DisableCause, Markers};
use crate::config::ResidentConfig;

/// Why the resident model did not answer. The caller uses the batch path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub(crate) enum SkipReason {
    Disabled {
        cause: String,
    },
    WarmupBusy,
    TooLarge {
        files: usize,
        est_mb: usize,
    },
    OverBudget,
    DeadlineExceeded,
    BuildFailed {
        error: String,
    },
    /// The repo configures a SCIP overlay, which the resident path does not apply (plan Task
    /// 3.3.1d's sanctioned fallback).
    OverlayCovered,
    Untrusted {
        cause: String,
    },
    Panicked,
    /// The last full walk is older than `staleness_bound_ms`.
    StaleBeyondBound {
        age_ms: u64,
    },
    /// The repo holds no source the model reads.
    UnsupportedLanguage,
}

impl SkipReason {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Disabled { .. } => "disabled",
            Self::WarmupBusy => "warmup_busy",
            Self::TooLarge { .. } => "too_large",
            Self::OverBudget => "over_budget",
            Self::DeadlineExceeded => "deadline_exceeded",
            Self::BuildFailed { .. } => "build_failed",
            Self::OverlayCovered => "overlay_covered",
            Self::Untrusted { .. } => "untrusted",
            Self::Panicked => "panicked",
            Self::StaleBeyondBound { .. } => "stale_beyond_bound",
            Self::UnsupportedLanguage => "unsupported_language",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Lookup<T> {
    Answer(T),
    /// The slot is warming in the background.
    NoAnswerYet,
    Skipped(SkipReason),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Limits {
    pub budget_bytes: usize,
    pub idle: Duration,
    pub deadline: Duration,
    pub warmup_concurrency: usize,
    pub sample_every: usize,
    pub shadow_updates: usize,
    pub bulk_fraction: f64,
    pub cadence: Cadence,
    pub staleness_bound: Duration,
}

/// When a sweep may skip the full walk.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cadence {
    pub min_interval: Duration,
    /// A walk no slower than this runs on every query.
    pub cheap_walk: Duration,
}

/// ADR-003: sweep per query when it costs at most this much.
const CHEAP_WALK: Duration = Duration::from_millis(40);

impl Limits {
    pub(crate) fn from_config(config: &ResidentConfig) -> Self {
        Self {
            budget_bytes: config.resident_budget_mb.min(MAX_BUDGET_MB) << 20,
            idle: Duration::from_secs(config.resident_idle_minutes.clamp(1, 1440) * 60),
            deadline: Duration::from_millis(config.query_deadline_ms),
            warmup_concurrency: config.warmup_concurrency.min(4),
            sample_every: config.oracle_sample_every,
            shadow_updates: config.oracle_shadow_updates,
            bulk_fraction: config.sweep_bulk_fraction,
            cadence: Cadence {
                // Walking beats refusing an answer as stale; half the bound is left to answer in.
                min_interval: Duration::from_millis(
                    config
                        .sweep_min_interval_ms
                        .min(config.staleness_bound_ms / 2),
                ),
                cheap_walk: CHEAP_WALK,
            },
            staleness_bound: Duration::from_millis(config.staleness_bound_ms),
        }
    }
}

/// Peak heap a warm slot needs per byte of supported-language source. Calibrated in
/// `docs/arch-model-incremental.md` ("Resident memory"); used only to refuse a build early.
const EST_BYTES_PER_SOURCE_BYTE: usize = 40;
/// Below this many changed files a sweep always applies them one by one.
const BULK_MIN_FILES: usize = 50;
/// Above this many changed files, reassembling once is cheaper than patching one by one.
pub(crate) const PATCH_LIMIT: usize = 16;
const MAX_SLOTS: usize = 8;
/// A repo that got no slot is not walked again by a hook for this long.
const PREWARM_BACKOFF: Duration = Duration::from_secs(60);
/// The most a repo's own config can ask for.
const MAX_BUDGET_MB: usize = 8192;
const BREAKER_LIMIT: usize = 3;
const BREAKER_WINDOW: Duration = Duration::from_secs(600);
type ContentHash = [u8; 32];

fn content_hash(bytes: &[u8]) -> ContentHash {
    Sha256::digest(bytes).into()
}

#[derive(Debug, Clone, Copy)]
struct Tracked {
    stamp: Stamp,
    /// `None`: not readable as UTF-8, so it has no facts.
    hash: Option<ContentHash>,
    /// The stamp was captured too soon after the write to trust: re-hash next time.
    racy: bool,
}

/// `observed`: a time no later than when `stamp` was read.
fn tracked(stamp: Stamp, bytes: Option<&[u8]>, observed: SystemTime) -> Tracked {
    Tracked {
        stamp,
        hash: bytes.map(content_hash),
        racy: stamp.is_racy(observed),
    }
}

/// What a model was assembled from.
pub(crate) struct Snapshot {
    files: BTreeMap<PathBuf, Option<ContentHash>>,
    manifests: BTreeMap<PathBuf, Stamp>,
}

/// Whether the worktree still holds exactly `snapshot`.
fn worktree_matches(files: &[PathBuf], snapshot: &Snapshot) -> bool {
    files.len() == snapshot.files.len()
        && files.iter().all(|file| {
            let hash = std::fs::read(file)
                .ok()
                .filter(|bytes| std::str::from_utf8(bytes).is_ok())
                .map(|bytes| content_hash(&bytes));
            snapshot.files.get(file) == Some(&hash)
        })
}

/// Stamps of every manifest that could decide a walked file's package key, ignored ones too.
fn manifest_stamps(repo_root: &Path, files: &[PathBuf]) -> BTreeMap<PathBuf, Stamp> {
    let mut dirs: BTreeSet<&Path> = BTreeSet::from([repo_root]);
    for file in files {
        for dir in file.ancestors().skip(1) {
            if !dir.starts_with(repo_root) || !dirs.insert(dir) {
                break;
            }
        }
    }
    let mut out = BTreeMap::new();
    for dir in dirs {
        for name in MANIFEST_NAMES {
            let path = dir.join(name);
            if let Some(mut stamp) = stamp_of(&path) {
                // `__init__.py` content never changes package keys; only its presence does.
                if name == "__init__.py" {
                    stamp = Stamp {
                        modified: SystemTime::UNIX_EPOCH,
                        len: 0,
                        changed: (0, 0, 0),
                    };
                }
                out.insert(path, stamp);
            }
        }
    }
    out
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn walk(repo_root: &Path) -> Result<Vec<PathBuf>> {
    let files = crate::check::walk_and_collect_files(repo_root)
        .with_context(|| format!("walking {}", repo_root.display()))?;
    Ok(path_ordered(repo_root, &files))
}

/// Total size of the walked files the model parses.
fn source_bytes(files: &[PathBuf]) -> usize {
    files
        .iter()
        .filter(|f| crate::arch_model::language_for_path(f).is_some())
        .filter_map(|f| std::fs::metadata(f).ok())
        .map(|m| usize::try_from(m.len()).unwrap_or(usize::MAX))
        .sum()
}

fn total_bytes(files: &[PathBuf]) -> usize {
    files
        .iter()
        .filter_map(|f| std::fs::metadata(f).ok())
        .map(|m| usize::try_from(m.len()).unwrap_or(usize::MAX))
        .fold(0, usize::saturating_add)
}

/// One repo's state plus what the sweep compares the worktree against.
pub(crate) struct Worktree {
    repo_root: PathBuf,
    pub(crate) state: ModelState,
    stamps: HashMap<PathBuf, Tracked>,
    manifests: BTreeMap<PathBuf, Stamp>,
    fence: Option<GitFence>,
    walked: Walked,
}

/// What the last full walk saw.
struct Walked {
    at: Instant,
    took: Duration,
    dirs: DirStamps,
    fence: Option<FenceState>,
}

/// Walks the repo and records what would show that the file list has since moved.
fn take_walk(repo_root: &Path, fence: Option<&GitFence>) -> Result<(Vec<PathBuf>, Walked)> {
    let (at, began) = (Instant::now(), SystemTime::now());
    // Read before the walk, so a change during it is seen next time.
    let fence = fence.and_then(GitFence::state);
    let files = walk(repo_root)?;
    let dirs = DirStamps::take(repo_root, &files, began);
    let walked = Walked {
        at,
        took: at.elapsed(),
        dirs,
        fence,
    };
    Ok((files, walked))
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Swept {
    pub changed: usize,
    /// Whether the sweep walked the tree or only stat-checked the tracked files.
    pub walked: bool,
}

#[derive(Debug)]
pub(crate) enum SweepError {
    Rebuild(RebuildReason),
    Io(String),
}

impl Worktree {
    pub(crate) fn build(repo_root: &Path) -> Result<Self> {
        let fence = GitFence::resolve(repo_root);
        let (files, walked) = take_walk(repo_root, fence.as_ref())?;
        // Stamped before reading, so a write during the read is seen by the next sweep.
        let observed = SystemTime::now();
        let pre: HashMap<&PathBuf, Stamp> = files
            .iter()
            .filter_map(|f| Some((f, stamp_of(f)?)))
            .collect();
        let manifests = manifest_stamps(repo_root, &files);
        let read = read_files(&files)?;
        let contents: HashMap<&PathBuf, &[u8]> = read
            .readable
            .iter()
            .map(|(p, s)| (p, s.as_bytes()))
            .collect();
        // Every walked file is tracked, readable or not, so a sweep sees no false "new" file.
        let stamps = files
            .iter()
            .filter_map(|f| {
                let bytes = contents.get(f).copied();
                let entry = match pre.get(f) {
                    Some(stamp) => tracked(*stamp, bytes, observed),
                    // Read but never stamped (replaced mid-build): the next sweep checks it.
                    None => Tracked {
                        stamp: Stamp::NONE,
                        hash: Some(content_hash(bytes?)),
                        racy: true,
                    },
                };
                Some((f.clone(), entry))
            })
            .collect();
        let state = ModelState::load(repo_root, &read.readable, &read.unreadable_js)
            .map_err(|reason| anyhow::anyhow!("{reason:?}"))?;
        // Rust cap skips are thread-local notes for the batch CLI; drop them here.
        let _ = crate::rust_syntax::drain_skip_caps();
        Ok(Self {
            repo_root: repo_root.to_path_buf(),
            state,
            stamps,
            manifests,
            fence,
            walked,
        })
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        let files = self.stamps.iter();
        Snapshot {
            files: files.map(|(path, t)| (path.clone(), t.hash)).collect(),
            manifests: self.manifests.clone(),
        }
    }

    /// Whether the tracked file list can still be trusted without walking again.
    fn walk_not_needed(&self, cadence: Cadence) -> bool {
        let walked = &self.walked;
        walked.took > cadence.cheap_walk
            && walked.at.elapsed() < cadence.min_interval
            && walked.fence.is_some()
            && self.fence.as_ref().and_then(GitFence::state) == walked.fence
            && walked.dirs.unchanged()
    }

    /// [`Self::sweep`], skipping the walk when `cadence` allows it.
    pub(crate) fn revalidate(
        &mut self,
        bulk_fraction: f64,
        cadence: Cadence,
    ) -> Result<Swept, SweepError> {
        if !self.walk_not_needed(cadence) {
            return self.sweep(bulk_fraction);
        }
        let tracked: Vec<PathBuf> = self.stamps.keys().cloned().collect();
        self.bring_up_to_date(&tracked, bulk_fraction)
    }

    /// Age of the walk the current file list comes from.
    pub(crate) fn walk_age(&self) -> Duration {
        self.walked.at.elapsed()
    }

    /// Walks the tree and brings the state up to date with it.
    pub(crate) fn sweep(&mut self, bulk_fraction: f64) -> Result<Swept, SweepError> {
        let (files, walked) = take_walk(&self.repo_root, self.fence.as_ref())
            .map_err(|e| SweepError::Io(format!("{e:#}")))?;
        let mut swept = self.bring_up_to_date(&files, bulk_fraction)?;
        self.walked = walked;
        swept.walked = true;
        Ok(swept)
    }

    /// Stats every file in `files`, re-reads the ones that moved, drops the ones gone.
    fn bring_up_to_date(
        &mut self,
        files: &[PathBuf],
        bulk_fraction: f64,
    ) -> Result<Swept, SweepError> {
        if manifest_stamps(&self.repo_root, files) != self.manifests {
            return Err(SweepError::Rebuild(RebuildReason::ManifestChanged));
        }
        let observed = SystemTime::now();
        let mut present: HashSet<&PathBuf> = HashSet::with_capacity(files.len());
        let mut suspects = Vec::new();
        for file in files {
            let Some(stamp) = stamp_of(file) else {
                continue;
            };
            present.insert(file);
            match self.stamps.get(file) {
                Some(t) if t.stamp == stamp && !t.racy => {}
                _ => suspects.push((file.clone(), stamp)),
            }
        }
        let gone: Vec<PathBuf> = self
            .stamps
            .keys()
            .filter(|p| !present.contains(p))
            .cloned()
            .collect();
        let new_or_moved = suspects
            .iter()
            .filter(|(p, s)| self.stamps.get(p).is_none_or(|t| t.stamp != *s))
            .count();
        let limit = BULK_MIN_FILES.max((files.len() as f64 * bulk_fraction) as usize);
        if new_or_moved + gone.len() > limit {
            return Err(SweepError::Rebuild(RebuildReason::BulkChange));
        }

        if new_or_moved + gone.len() > PATCH_LIMIT {
            self.state.invalidate();
        }
        let mut swept = Swept::default();
        for path in gone {
            self.stamps.remove(&path);
            self.apply(&path, FileChange::Deleted)?;
            swept.changed += 1;
        }
        for (path, stamp) in suspects {
            swept.changed += usize::from(self.refresh(&path, stamp, observed)?);
        }
        Ok(swept)
    }

    /// Re-reads one suspect file; `true` when its content changed the state.
    fn refresh(
        &mut self,
        path: &Path,
        stamp: Stamp,
        observed: SystemTime,
    ) -> Result<bool, SweepError> {
        let read = read_files(std::slice::from_ref(&path.to_path_buf()))
            .map_err(|e| SweepError::Io(format!("{e:#}")))?;
        let (change, bytes) = match read.readable.into_iter().next() {
            Some((_, source)) => {
                let bytes = source.clone().into_bytes();
                (FileChange::Upserted(source), Some(bytes))
            }
            None => (FileChange::Unreadable, None),
        };
        let next = tracked(stamp, bytes.as_deref(), observed);
        let same = self.stamps.get(path).is_some_and(|t| t.hash == next.hash);
        self.stamps.insert(path.to_path_buf(), next);
        if same {
            return Ok(false);
        }
        self.apply(path, change)?;
        Ok(true)
    }

    fn apply(&mut self, path: &Path, change: FileChange) -> Result<(), SweepError> {
        match self.state.apply_file_change(path, change) {
            ApplyOutcome::Applied { .. } => Ok(()),
            ApplyOutcome::RebuildRequired(reason) => Err(SweepError::Rebuild(reason)),
        }
    }
}

struct Resident {
    tree: Worktree,
    /// Sweeps that changed something, since this slot was built.
    updates: usize,
}

enum Cell {
    Warming,
    Ready(Box<Resident>),
    Failed(String),
}

struct Slot {
    cell: Mutex<Cell>,
    bytes: AtomicUsize,
    last_used: Mutex<Instant>,
    budget: AtomicUsize,
    idle: Mutex<Duration>,
    /// The first hook or query that asked for this slot.
    requested: Instant,
    first_answer_ms: Mutex<Option<u64>>,
    last_sweep: Mutex<Option<(u64, bool)>>,
}

#[derive(Default)]
struct Inner {
    slots: HashMap<PathBuf, Arc<Slot>>,
    /// The budget each repo's model did not fit.
    over_budget: HashMap<PathBuf, usize>,
    strikes: HashMap<PathBuf, VecDeque<Instant>>,
    /// When each repo without a slot was last pre-warmed.
    prewarmed: HashMap<PathBuf, Instant>,
}

/// Counters the daemon reports to `kibitzer status`.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct ResidentReport {
    pub slots: Vec<SlotReport>,
    pub oracle_runs: usize,
    pub oracle_divergences: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SlotReport {
    pub repo: PathBuf,
    pub state: String,
    pub approx_mb: usize,
    #[serde(default)]
    pub first_answer_ms: Option<u64>,
    /// Duration of the last sweep and whether it walked the tree.
    #[serde(default)]
    pub last_sweep: Option<(u64, bool)>,
}

#[derive(Default)]
pub(crate) struct ArchRegistry {
    inner: Mutex<Inner>,
    markers: Markers,
    warming: AtomicUsize,
    oracle_busy: AtomicBool,
    oracle_runs: AtomicUsize,
    oracle_divergences: AtomicUsize,
    janitor: AtomicBool,
    #[cfg(test)]
    pub(crate) panic_next: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Polls `try_lock` until `deadline`; `None` when the slot stayed busy.
fn lock_by<T>(mutex: &Mutex<T>, deadline: Instant) -> Option<MutexGuard<'_, T>> {
    loop {
        match mutex.try_lock() {
            Ok(guard) => return Some(guard),
            Err(TryLockError::Poisoned(e)) => return Some(e.into_inner()),
            Err(TryLockError::WouldBlock) if Instant::now() >= deadline => return None,
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(1)),
        }
    }
}

/// The repo root must be an absolute git worktree root owned by this user.
fn trust_repo_root(repo_root: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    if !repo_root.is_absolute() {
        return Err("repo root is not absolute".to_string());
    }
    if !repo_root.join(".git").exists() {
        return Err("repo root is not a git worktree root".to_string());
    }
    let meta = std::fs::metadata(repo_root).map_err(|e| format!("repo root: {e}"))?;
    if meta.uid() != crate::daemon_lock::current_uid() {
        return Err("repo root is owned by another user".to_string());
    }
    Ok(())
}

impl ArchRegistry {
    pub(crate) fn new(markers: Markers) -> Self {
        Self {
            markers,
            ..Self::default()
        }
    }

    /// Runs `query` against the resident model of `repo_root`, after sweeping the worktree.
    /// A cold slot answers `NoAnswerYet` and builds in the background.
    pub(crate) fn lookup<T>(
        self: &Arc<Self>,
        repo_root: &Path,
        include_private: bool,
        config: &ResidentConfig,
        query: impl FnOnce(&ArchModel) -> T,
    ) -> Lookup<T> {
        if !config.incremental {
            lock(&self.inner).slots.remove(repo_root);
            return Lookup::Skipped(SkipReason::Disabled {
                cause: "architecture.incremental is false".to_string(),
            });
        }
        if let Err(cause) = trust_repo_root(repo_root) {
            return Lookup::Skipped(SkipReason::Untrusted { cause });
        }
        if let Some(marker) = self.markers.get(repo_root) {
            return Lookup::Skipped(SkipReason::Disabled {
                cause: marker.cause.describe().to_string(),
            });
        }
        if !crate::scip_overlay::configured_artifacts(repo_root).is_empty() {
            return Lookup::Skipped(SkipReason::OverlayCovered);
        }
        let limits = Limits::from_config(config);
        self.start_janitor();
        let slot = match self.slot_or_warm(repo_root, limits) {
            Ok(slot) => slot,
            Err(early) => return early,
        };
        let deadline = Instant::now() + limits.deadline;
        // Contention is not a fault: it never counts toward the circuit breaker.
        let Some(mut cell) = lock_by(&slot.cell, deadline) else {
            return Lookup::Skipped(SkipReason::DeadlineExceeded);
        };
        *lock(&slot.last_used) = Instant::now();
        *lock(&slot.idle) = limits.idle;
        slot.budget.store(limits.budget_bytes, Ordering::SeqCst);
        let resident = match &mut *cell {
            Cell::Warming => return Lookup::NoAnswerYet,
            Cell::Failed(error) => {
                let error = error.clone();
                drop(cell);
                self.remove_slot(repo_root, &slot);
                return Lookup::Skipped(SkipReason::BuildFailed { error });
            }
            Cell::Ready(resident) => resident,
        };
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            assert!(!self.panic_next.swap(false, Ordering::SeqCst), "injected");
            let began = Instant::now();
            let swept = resident
                .tree
                .revalidate(limits.bulk_fraction, limits.cadence)?;
            *lock(&slot.last_sweep) = Some((millis(began.elapsed()), swept.walked));
            let model = resident.tree.state.model(include_private);
            let answer = query(&model);
            Ok::<_, SweepError>((swept, model, answer))
        }));
        match outcome {
            Ok(Ok((swept, model, answer))) => {
                slot.bytes
                    .store(resident.tree.state.approx_bytes(), Ordering::SeqCst);
                if swept.changed > 0 {
                    resident.updates += 1;
                    let updates = resident.updates;
                    if sample_due(updates, limits) {
                        let served = (model, resident.tree.snapshot());
                        self.check_against_full_build(repo_root, include_private, served);
                    }
                }
                let age = resident.tree.walk_age();
                drop(cell);
                self.enforce_budget(repo_root);
                if age > limits.staleness_bound {
                    return Lookup::Skipped(SkipReason::StaleBeyondBound {
                        age_ms: millis(age),
                    });
                }
                lock(&slot.first_answer_ms).get_or_insert_with(|| millis(slot.requested.elapsed()));
                Lookup::Answer(answer)
            }
            Ok(Err(SweepError::Rebuild(reason))) => {
                eprintln!(
                    "[kibitzer] arch: rebuilding {}: {reason:?}",
                    repo_root.display()
                );
                // Before unlocking, so a queued query cannot read the half-updated state.
                *cell = Cell::Warming;
                drop(cell);
                self.remove_slot(repo_root, &slot);
                match self.slot_or_warm(repo_root, limits) {
                    Ok(_) => Lookup::NoAnswerYet,
                    Err(early) => early,
                }
            }
            Ok(Err(SweepError::Io(error))) => {
                *cell = Cell::Warming;
                drop(cell);
                self.remove_slot(repo_root, &slot);
                Lookup::Skipped(SkipReason::BuildFailed { error })
            }
            Err(_) => {
                *cell = Cell::Warming;
                drop(cell);
                self.remove_slot(repo_root, &slot);
                eprintln!(
                    "[kibitzer] arch: update panicked, dropped {}",
                    repo_root.display()
                );
                self.strike(repo_root);
                Lookup::Skipped(SkipReason::Panicked)
            }
        }
    }

    /// The repo's slot, or the early answer when there is none to use yet.
    fn slot_or_warm<T>(
        self: &Arc<Self>,
        repo_root: &Path,
        limits: Limits,
    ) -> Result<Arc<Slot>, Lookup<T>> {
        {
            let inner = lock(&self.inner);
            if let Some(slot) = inner.slots.get(repo_root) {
                *lock(&slot.last_used) = Instant::now();
                return Ok(Arc::clone(slot));
            }
            let rejected = inner.over_budget.get(repo_root);
            if rejected.is_some_and(|budget| limits.budget_bytes <= *budget) {
                return Err(Lookup::Skipped(SkipReason::OverBudget));
            }
        }
        let skip = |reason| Err(Lookup::Skipped(reason));
        let files = match walk(repo_root) {
            Ok(files) => files,
            Err(e) => {
                return skip(SkipReason::BuildFailed {
                    error: format!("{e:#}"),
                });
            }
        };
        if !files
            .iter()
            .any(|f| crate::arch_model::language_for_path(f).is_some())
        {
            return skip(SkipReason::UnsupportedLanguage);
        }
        // The build reads every walked file, so unparsed ones count too.
        let estimate = source_bytes(&files)
            .saturating_mul(EST_BYTES_PER_SOURCE_BYTE)
            .max(total_bytes(&files));
        if estimate > limits.budget_bytes {
            return skip(SkipReason::TooLarge {
                files: files.len(),
                est_mb: estimate >> 20,
            });
        }
        let slot = {
            let mut inner = lock(&self.inner);
            if let Some(slot) = inner.slots.get(repo_root) {
                return Ok(Arc::clone(slot));
            }
            if self.warming.load(Ordering::SeqCst) >= limits.warmup_concurrency {
                return skip(SkipReason::WarmupBusy);
            }
            if inner.slots.len() >= MAX_SLOTS {
                evict_oldest(&mut inner, repo_root, 0);
            }
            let slot = Arc::new(Slot {
                cell: Mutex::new(Cell::Warming),
                bytes: AtomicUsize::new(0),
                last_used: Mutex::new(Instant::now()),
                budget: AtomicUsize::new(limits.budget_bytes),
                idle: Mutex::new(limits.idle),
                requested: Instant::now(),
                first_answer_ms: Mutex::new(None),
                last_sweep: Mutex::new(None),
            });
            inner
                .slots
                .insert(repo_root.to_path_buf(), Arc::clone(&slot));
            // Counted under the lock, so two callers cannot both pass the cap.
            self.warming.fetch_add(1, Ordering::SeqCst);
            slot
        };
        self.start_warmup(repo_root, slot);
        Err(Lookup::NoAnswerYet)
    }

    /// Starts warming `repo_root`'s slot after an edit to `file`, so the first query finds it
    /// ready. Does nothing for a repo that has not opted in or a file the model does not read.
    pub(crate) fn prewarm(
        self: &Arc<Self>,
        repo_root: &Path,
        file: &Path,
        config: &ResidentConfig,
    ) {
        if !config.incremental
            || crate::arch_model::language_for_path(file).is_none()
            || trust_repo_root(repo_root).is_err()
            || self.markers.get(repo_root).is_some()
            || !crate::scip_overlay::configured_artifacts(repo_root).is_empty()
        {
            return;
        }
        {
            let mut inner = lock(&self.inner);
            if let Some(slot) = inner.slots.get(repo_root) {
                *lock(&slot.last_used) = Instant::now();
                return;
            }
            // Marked before the walk, so a burst of edits starts only one.
            let now = Instant::now();
            let recent = inner.prewarmed.get(repo_root);
            if recent.is_some_and(|at| now.duration_since(*at) < PREWARM_BACKOFF) {
                return;
            }
            inner.prewarmed.insert(repo_root.to_path_buf(), now);
        }
        self.start_janitor();
        let _ = self.slot_or_warm::<()>(repo_root, Limits::from_config(config));
    }

    fn start_warmup(self: &Arc<Self>, repo_root: &Path, slot: Arc<Slot>) {
        let registry = Arc::clone(self);
        let root = repo_root.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("arch-warmup".to_string())
            .stack_size(8 << 20)
            .spawn(move || {
                // Lower priority so a warm-up does not peg a laptop (Linux niceness is
                // per thread).
                // SAFETY: `nice` has no memory-safety preconditions.
                #[cfg(target_os = "linux")]
                unsafe {
                    libc::nice(10);
                }
                let built = std::panic::catch_unwind(|| Worktree::build(&root));
                let next = match built {
                    Ok(Ok(tree)) => {
                        slot.bytes
                            .store(tree.state.approx_bytes(), Ordering::SeqCst);
                        Cell::Ready(Box::new(Resident { tree, updates: 0 }))
                    }
                    Ok(Err(e)) => Cell::Failed(format!("{e:#}")),
                    Err(_) => {
                        registry.strike(&root);
                        Cell::Failed("warm-up panicked".to_string())
                    }
                };
                *lock(&slot.cell) = next;
                registry.warming.fetch_sub(1, Ordering::SeqCst);
                // Not only after an answer: a model nobody asks for again still counts.
                registry.enforce_budget(&root);
            });
        if spawned.is_err() {
            self.warming.fetch_sub(1, Ordering::SeqCst);
            lock(&self.inner).slots.remove(repo_root);
        }
    }

    /// Records a panic; three within ten minutes disable the repo.
    fn strike(&self, repo_root: &Path) {
        let open = {
            let mut inner = lock(&self.inner);
            let now = Instant::now();
            let strikes = inner.strikes.entry(repo_root.to_path_buf()).or_default();
            strikes.push_back(now);
            while strikes
                .front()
                .is_some_and(|t| now.duration_since(*t) > BREAKER_WINDOW)
            {
                strikes.pop_front();
            }
            let open = strikes.len() >= BREAKER_LIMIT;
            if open {
                inner.strikes.remove(repo_root);
                inner.slots.remove(repo_root);
            }
            open
        };
        if open {
            self.markers
                .set(repo_root, DisableCause::CircuitOpen, "repeated failures");
        }
    }

    fn remove_slot(&self, repo_root: &Path, slot: &Arc<Slot>) {
        let mut inner = lock(&self.inner);
        if inner
            .slots
            .get(repo_root)
            .is_some_and(|s| Arc::ptr_eq(s, slot))
        {
            inner.slots.remove(repo_root);
        }
    }

    /// Drops `current` if it exceeds its own budget, then the least recently used others while
    /// the total exceeds the largest budget any slot asked for.
    fn enforce_budget(&self, current: &Path) {
        let mut inner = lock(&self.inner);
        let size = |s: &Arc<Slot>| s.bytes.load(Ordering::SeqCst);
        let budget_of = |s: &Arc<Slot>| s.budget.load(Ordering::SeqCst);
        let Some(slot) = inner.slots.get(current) else {
            return;
        };
        let budget = budget_of(slot);
        if size(slot) > budget {
            inner.slots.remove(current);
            inner.over_budget.insert(current.to_path_buf(), budget);
            return;
        }
        let total = inner.slots.values().map(budget_of).max().unwrap_or(budget);
        while inner.slots.values().map(size).sum::<usize>() > total {
            if !evict_oldest(&mut inner, current, 1) {
                break;
            }
        }
    }

    /// Drops slots unused for their repo's idle time.
    pub(crate) fn evict_idle(&self, now: Instant) {
        lock(&self.inner).slots.retain(|_, slot| {
            now.saturating_duration_since(*lock(&slot.last_used)) < *lock(&slot.idle)
        });
    }

    fn start_janitor(self: &Arc<Self>) {
        if self.janitor.swap(true, Ordering::SeqCst) {
            return;
        }
        let registry = Arc::downgrade(self);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(60));
                let Some(registry) = registry.upgrade() else {
                    break;
                };
                registry.evict_idle(Instant::now());
            }
        });
    }

    /// Off-path oracle: a from-scratch build compared with the model just served. Discarded
    /// unless the worktree still holds what that model was assembled from.
    fn check_against_full_build(
        self: &Arc<Self>,
        repo_root: &Path,
        include_private: bool,
        served: (Arc<ArchModel>, Snapshot),
    ) {
        if self.oracle_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let registry = Arc::clone(self);
        let root = repo_root.to_path_buf();
        let spawned = std::thread::Builder::new()
            .name("arch-oracle".to_string())
            .stack_size(8 << 20)
            .spawn(move || {
                let (model, snapshot) = &served;
                let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    registry.compare_with_full_build(&root, include_private, model, snapshot);
                }));
                if ran.is_err() {
                    eprintln!("[kibitzer] arch: oracle panicked on {}", root.display());
                }
                registry.oracle_busy.store(false, Ordering::SeqCst);
            });
        if spawned.is_err() {
            self.oracle_busy.store(false, Ordering::SeqCst);
        }
    }

    pub(crate) fn compare_with_full_build(
        &self,
        repo_root: &Path,
        include_private: bool,
        served: &ArchModel,
        snapshot: &Snapshot,
    ) {
        let Ok(files) = walk(repo_root) else { return };
        let prune = PruneConfig { include_private };
        let Ok(full) = crate::arch_model::build_model_from_files(repo_root, &files, &prune) else {
            return;
        };
        // Checked after the build: a write at any time since the model was served shows here.
        if !walk(repo_root).is_ok_and(|after| {
            manifest_stamps(repo_root, &after) == snapshot.manifests
                && worktree_matches(&after, snapshot)
        }) {
            return;
        }
        self.oracle_runs.fetch_add(1, Ordering::SeqCst);
        if let Some(detail) = divergence(&full, served) {
            self.oracle_divergences.fetch_add(1, Ordering::SeqCst);
            eprintln!(
                "[kibitzer] arch: oracle divergence in {}: {detail}",
                repo_root.display()
            );
            lock(&self.inner).slots.remove(repo_root);
            self.markers
                .set(repo_root, DisableCause::Divergence, &detail);
        }
    }

    pub(crate) fn report(&self) -> ResidentReport {
        let inner = lock(&self.inner);
        let slots = inner
            .slots
            .iter()
            .map(|(repo, slot)| SlotReport {
                repo: repo.clone(),
                state: match slot.cell.try_lock().as_deref() {
                    Ok(Cell::Ready(_)) => "ready",
                    Ok(Cell::Warming) => "warming",
                    Ok(Cell::Failed(_)) => "failed",
                    Err(_) => "busy",
                }
                .to_string(),
                approx_mb: slot.bytes.load(Ordering::SeqCst) >> 20,
                first_answer_ms: *lock(&slot.first_answer_ms),
                last_sweep: *lock(&slot.last_sweep),
            })
            .collect();
        ResidentReport {
            slots,
            oracle_runs: self.oracle_runs.load(Ordering::SeqCst),
            oracle_divergences: self.oracle_divergences.load(Ordering::SeqCst),
        }
    }
}

/// The daemon's answer to one `ArchQuery` or `ArchStatus` request.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub(crate) enum ArchReply {
    Answer { body: String },
    NoAnswerYet,
    Skipped { skip: SkipReason },
    Status { report: ResidentReport },
}

/// Pre-warms after a hook's edit of `file`, off the request thread.
pub(crate) fn prewarm_after_edit(registry: &Arc<ArchRegistry>, file: &Path) {
    let registry = Arc::clone(registry);
    let file = file.to_path_buf();
    // A failed spawn only loses the pre-warm; the first query still warms.
    let _ = std::thread::Builder::new().spawn(move || {
        // Opting in takes a config file; its root is the one the MCP queries resolve.
        let Some(dir) = file.parent() else { return };
        let Ok(Some((config, repo_root))) = crate::config::find_config(dir) else {
            return;
        };
        registry.prewarm(&repo_root, &file, &config.architecture.resident);
    });
}

/// Reads the repo's config and answers `query` from its slot.
pub(crate) fn serve(
    registry: &Arc<ArchRegistry>,
    repo_root: &Path,
    query: &ArchQuery,
) -> ArchReply {
    let config = match crate::config::find_config(repo_root) {
        Ok(Some((config, _))) => config.architecture.resident,
        Ok(None) => ResidentConfig::default(),
        Err(e) => {
            return ArchReply::Skipped {
                skip: SkipReason::Disabled {
                    cause: format!("config: {e:#}"),
                },
            };
        }
    };
    match registry.lookup(repo_root, query.include_private(), &config, |m| {
        query.answer(m)
    }) {
        Lookup::Answer(body) => ArchReply::Answer { body },
        Lookup::NoAnswerYet => ArchReply::NoAnswerYet,
        Lookup::Skipped(skip) => ArchReply::Skipped { skip },
    }
}

/// Evicts the least recently used slot of at least `min_bytes`, other than `keep`.
fn evict_oldest(inner: &mut Inner, keep: &Path, min_bytes: usize) -> bool {
    let oldest = inner
        .slots
        .iter()
        .filter(|(repo, slot)| {
            repo.as_path() != keep && slot.bytes.load(Ordering::SeqCst) >= min_bytes
        })
        .min_by_key(|(_, slot)| *lock(&slot.last_used))
        .map(|(repo, _)| repo.clone());
    oldest.is_some_and(|repo| inner.slots.remove(&repo).is_some())
}

/// Every update in the early window, then one in `sample_every` (0: never after the window).
fn sample_due(updates: usize, limits: Limits) -> bool {
    updates <= limits.shadow_updates
        || (limits.sample_every > 0 && updates.is_multiple_of(limits.sample_every))
}

/// The first field where the resident model differs from the full build.
fn divergence(full: &ArchModel, served: &ArchModel) -> Option<String> {
    if full == served {
        return None;
    }
    let field = if full.packages != served.packages {
        "packages"
    } else if full.call_edges != served.call_edges {
        "call_edges"
    } else if full.import_edges != served.import_edges {
        "import_edges"
    } else if full.type_edges != served.type_edges {
        "type_edges"
    } else {
        "other fields"
    };
    Some(format!("{field} differ from a full build"))
}

#[cfg(test)]
#[path = "arch_resident_tests.rs"]
mod tests;
