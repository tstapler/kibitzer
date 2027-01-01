//! Backtests a native [`Checker`](crate::checker::Checker) against real historical
//! edits recorded in Claude Code session transcripts (`~/.claude/projects/*/*.jsonl`),
//! without needing the historical file content to still exist on disk.
//!
//! See `docs/backtesting.md` for the methodology, limitations, and the recommended
//! workflow for validating a new or changed checker before it ships.

use crate::scratch::ScratchDir;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::architecture_checks::ArchModelChecker;
use crate::checker::{Finding, GrammarCache};
use crate::glob::matches_scope;

/// What `kibitzer check backtest <name>` should run: the checkers to replay and, when
/// `name` was a `syntax-rules` rule id rather than a checker, the rule to filter to.
#[derive(Debug, PartialEq, Eq)]
pub struct BacktestTarget {
    /// Empty means every registered checker.
    pub checker_names: Vec<String>,
    pub rule_id: Option<String>,
}

/// Resolves a CLI backtest name: `all`, a registered checker, or a rule id from
/// `checkers::rules::CATALOG` (e.g. `replace-magic-literal`), which is not a checker of
/// its own and so is replayed through every `syntax-rules-<lang>` checker.
pub fn resolve_target(name: &str) -> Result<BacktestTarget> {
    if name == "all" {
        return Ok(BacktestTarget {
            checker_names: Vec::new(),
            rule_id: None,
        });
    }
    if crate::checker::lookup(name).is_some()
        || crate::architecture_checks::lookup_model(name).is_some()
        || crate::architecture_checks::lookup(name).is_some_and(|c| c.needs_model())
    {
        return Ok(BacktestTarget {
            checker_names: vec![name.to_string()],
            rule_id: None,
        });
    }
    if crate::checkers::rules::CATALOG.iter().any(|r| r.id == name) {
        let checker_names = crate::checker::registry()
            .iter()
            .map(|c| c.name())
            .filter(|n| n.starts_with("syntax-rules-"))
            .map(str::to_string)
            .collect();
        return Ok(BacktestTarget {
            checker_names,
            rule_id: Some(name.to_string()),
        });
    }
    Err(anyhow::anyhow!(
        "no checker or syntax rule named '{name}' — run `kibitzer check list` for native \
         checkers; model-based checkers (e.g. feature-envy) run via `kibitzer check architecture`"
    ))
}

/// Keeps only findings tagged `[rule_id]`, the prefix every `syntax-rules` finding carries.
pub fn retain_rule(findings: &mut Vec<BacktestFinding>, rule_id: &str) {
    let tag = format!("[{rule_id}]");
    findings.retain(|f| f.message.starts_with(&tag));
}

/// A file mutation reconstructed from a transcript's Edit/Write/MultiEdit tool_use
/// events — the content kibitzer's live hook would have seen right after that tool
/// ran, reconstructed without touching disk (the real historical content is long
/// gone by the time we backtest).
struct Snapshot {
    file_path: PathBuf,
    /// Content immediately before this mutation, when known. `None` for a `Write`
    /// (always treated as a full, unscoped rewrite, matching the live hook) and for
    /// an `Edit`/`MultiEdit` whose prior state couldn't be reconstructed.
    before: Option<String>,
    after: String,
    seq: usize,
}

/// One finding from replaying a checker against reconstructed history.
#[derive(Debug, Clone)]
pub struct BacktestFinding {
    pub transcript: PathBuf,
    pub file_path: PathBuf,
    pub seq: usize,
    pub checker: String,
    pub line: usize,
    pub message: String,
    /// `true` when the identical message also fired against `before` — i.e. this
    /// finding predates the edit under test, the same "was this already true"
    /// distinction `check.rs`'s git-HEAD baseline downgrade makes for live checks.
    /// `false` means the edit is what introduced it (or it's a `Write`, always
    /// treated as newly-introduced since there's no prior state to compare).
    pub pre_existing: bool,
}

#[derive(Debug, Default, Clone)]
pub struct BacktestStats {
    pub transcripts_scanned: usize,
    pub snapshots_checked: usize,
    pub edits_unreconstructable: usize,
}

pub struct BacktestReport {
    pub findings: Vec<BacktestFinding>,
    pub stats: BacktestStats,
}

/// Finds transcript `.jsonl` files under `dir`, accepting either shape a caller might
/// point this at: a projects root containing one subdirectory per project (each full
/// of `.jsonl` files, matching `~/.claude/projects`), or a single project directory
/// with `.jsonl` files directly inside it. Both are scanned in the same pass — a
/// `.jsonl` at the top level is collected directly, and any subdirectory is descended
/// into one level for its own `.jsonl` files. Returns an empty list (not an error) if
/// `dir` doesn't exist.
pub fn discover_transcripts(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(out);
    };
    for entry in entries {
        let path = entry?.path();
        if path.is_dir() {
            for entry in
                std::fs::read_dir(&path).with_context(|| format!("reading {}", path.display()))?
            {
                let inner = entry?.path();
                if inner.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                    out.push(inner);
                }
            }
        } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            out.push(path);
        }
    }
    Ok(out)
}

pub fn default_projects_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".claude/projects"))
}

/// A cheap fingerprint of a file's on-disk state, used to invalidate [`BacktestCache`]
/// entries without re-reading and re-hashing a transcript's full content. Deliberately
/// separate from `cache.rs`'s identically-shaped `Stamp` — that one keys check results
/// by `(file, config, trigger)` for the live daemon; this one keys backtest findings by
/// `(transcript, checker selection)`, an unrelated cache with its own lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    mtime_secs: u64,
    mtime_nanos: u32,
    len: u64,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?;
    let dur = modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(Stamp {
        mtime_secs: dur.as_secs(),
        mtime_nanos: dur.subsec_nanos(),
        len: meta.len(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedFinding {
    file_path: PathBuf,
    seq: usize,
    checker: String,
    line: usize,
    message: String,
    pre_existing: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TranscriptCacheEntry {
    stamp: Stamp,
    /// Sorted, comma-joined checker names this entry was computed against — a
    /// different checker selection invalidates it even when the transcript itself
    /// is unchanged, since a cached run may simply never have looked at it with
    /// that checker.
    checkers_key: String,
    snapshots_checked: usize,
    edits_unreconstructable: usize,
    findings: Vec<CachedFinding>,
}

/// Persistent, transcript-fingerprint-keyed cache of backtest results. The corpus is
/// thousands of append-only, effectively-immutable `.jsonl` files, so a repeat
/// `check backtest` run only has to reconstruct and check whichever transcripts
/// changed (or haven't been run against this checker selection before) since the
/// cache was last saved — everything else is a lookup.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct BacktestCache {
    entries: HashMap<String, TranscriptCacheEntry>,
}

impl BacktestCache {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string(self)?)?;
        Ok(())
    }
}

pub fn default_cache_path() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_CACHE_HOME") {
        return PathBuf::from(dir)
            .join("kibitzer")
            .join("backtest-cache.json");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".cache")
        .join("kibitzer")
        .join("backtest-cache.json")
}

/// Serializes every `run_backtest` call in this process against the others — needed
/// because `IndexIsolation` mutates a process-wide env var, and `cargo test`
/// runs many `#[test]`s (several of which call `run_backtest`, and — since it's
/// `pub(crate)` for exactly this reason — `duplicate_cross_file_checker`'s own direct
/// `Checker::check()` test) concurrently in one process. A real `kibitzer check
/// backtest` invocation is a one-shot CLI process with nothing else to serialize
/// against, so this only ever matters under test.
static INDEX_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// For the lifetime of one `run_backtest` call, redirects `duplicate-code-cross-file`'s
/// persistent per-repo index to a scratch directory instead of the real one at
/// `~/.cache/kibitzer/duplicate-index/`. That checker treats whatever `source` it's
/// given as a file's current truth and indexes it accordingly — fine for the live hook
/// (always the real on-disk content) and for `kibitzer check native` (reads the file
/// itself), but a backtest replays *reconstructed* historical snapshots that don't
/// necessarily match what's on disk now, so writing them into the real index would
/// corrupt what a later, real `PostToolUse` edit reads back. `pub(crate)` so any other
/// test in this crate that exercises `duplicate-code-cross-file` through its real
/// `Checker::check()` path (not just `DuplicateIndex`'s internal methods directly) can
/// reuse this same isolation instead of risking a write to the real cache dir.
pub(crate) struct IndexIsolation {
    _lock: std::sync::MutexGuard<'static, ()>,
    previous: Vec<(&'static str, Option<std::ffi::OsString>)>,
    dir: ScratchDir,
}

/// Every stateful checker's index-dir override with its own scratch subdirectory: both
/// checkers name their file `<repo>-<hash>.json` with different JSON shapes, so a shared
/// directory would have each one overwrite the other's index.
const INDEX_DIR_ENVS: [(&str, &str); 2] = [
    ("KIBITZER_DUPLICATE_INDEX_DIR", "duplicate"),
    ("KIBITZER_SPECIAL_CASE_INDEX_DIR", "special-case"),
];

impl IndexIsolation {
    pub(crate) fn new() -> std::io::Result<Self> {
        // A single test panicking while holding this lock must not poison it for
        // every other test that acquires it afterward — same reasoning as
        // `plugin::test_support::with_xdg_data_home`.
        let lock = INDEX_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let previous = INDEX_DIR_ENVS
            .iter()
            .map(|(env, _)| (*env, std::env::var_os(env)))
            .collect();
        let dir = ScratchDir::new("kibitzer-backtest-index-")?;
        // SAFETY: `lock` serializes every `run_backtest` call in this process that
        // touches this var.
        unsafe {
            for (env, subdir) in INDEX_DIR_ENVS {
                std::env::set_var(env, dir.path().join(subdir));
            }
        }
        Ok(Self {
            _lock: lock,
            previous,
            dir,
        })
    }
}

impl IndexIsolation {
    /// Idempotent; split from `Drop` so a test can assert the restored state while still
    /// holding the lock.
    fn restore(&mut self) {
        // SAFETY: see `IndexIsolation::new`.
        unsafe {
            for (env, previous) in &self.previous {
                match previous {
                    Some(value) => std::env::set_var(env, value),
                    None => std::env::remove_var(env),
                }
            }
        }
        let _ = std::fs::remove_dir_all(self.dir.path());
    }
}

impl Drop for IndexIsolation {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Runs `checker_names` (every registered checker if empty) against every file
/// mutation reconstructed from `transcripts`. `only_new` drops findings that also
/// fired against the pre-edit content — i.e. keeps only findings the edit itself
/// introduced. `cache` is consulted per transcript and updated with fresh results;
/// callers own persisting it (see `BacktestCache::save`).
pub fn run_backtest(
    transcripts: &[PathBuf],
    checker_names: &[String],
    only_new: bool,
    cache: &mut BacktestCache,
) -> Result<BacktestReport> {
    // Kept alive for the whole run: reconstructed snapshots aren't necessarily a
    // file's real current content, so replaying them through a stateful checker (e.g.
    // `duplicate-code-cross-file`) must never touch that checker's real persistent
    // index — see `IndexIsolation`'s doc comment.
    let _index_isolation = IndexIsolation::new()?;
    // Replayed files may be long deleted: they must stay in the index.
    let _replay = crate::checkers::index_store::ReplayGuard::new();

    let mut checkers: Vec<Box<dyn crate::checker::Checker>> = Vec::new();
    let mut model_checkers: Vec<Box<dyn ArchModelChecker>> = Vec::new();
    if checker_names.is_empty() {
        checkers = crate::checker::registry();
    } else {
        for name in checker_names {
            if let Some(checker) = crate::checker::lookup(name) {
                checkers.push(checker);
            } else if let Some(checker) = crate::architecture_checks::lookup_model(name) {
                model_checkers.push(checker);
            } else if let Some(checker) =
                crate::architecture_checks::lookup(name).filter(|c| c.needs_model())
            {
                model_checkers.push(Box::new(ModelBacked(checker)));
            } else {
                anyhow::bail!("no checker named '{name}' registered");
            }
        }
    }
    let mut sorted_names: Vec<&str> = checkers.iter().map(|c| c.name()).collect();
    sorted_names.extend(model_checkers.iter().map(|c| c.name()));
    sorted_names.sort_unstable();
    let checkers_key = sorted_names.join(",");

    let mut findings = Vec::new();
    let mut stats = BacktestStats::default();

    for transcript in transcripts {
        stats.transcripts_scanned += 1;
        let key = transcript.to_string_lossy().into_owned();
        let current_stamp = stamp(transcript);

        if let Some(current_stamp) = current_stamp
            && let Some(entry) = cache.entries.get(&key)
            && entry.stamp == current_stamp
            && entry.checkers_key == checkers_key
        {
            stats.snapshots_checked += entry.snapshots_checked;
            stats.edits_unreconstructable += entry.edits_unreconstructable;
            findings.extend(
                entry
                    .findings
                    .iter()
                    .filter(|f| !(only_new && f.pre_existing))
                    .map(|f| BacktestFinding {
                        transcript: transcript.clone(),
                        file_path: f.file_path.clone(),
                        seq: f.seq,
                        checker: f.checker.clone(),
                        line: f.line,
                        message: f.message.clone(),
                        pre_existing: f.pre_existing,
                    }),
            );
            continue;
        }

        let (snapshots, unreconstructable) = reconstruct_snapshots(transcript)
            .with_context(|| format!("reconstructing {}", transcript.display()))?;
        stats.edits_unreconstructable += unreconstructable;

        let mut transcript_snapshots_checked = 0usize;
        let mut transcript_findings: Vec<BacktestFinding> = Vec::new();

        for snapshot in &snapshots {
            let path_str = snapshot.file_path.to_string_lossy();
            let matching: Vec<&Box<dyn crate::checker::Checker>> = checkers
                .iter()
                .filter(|c| {
                    let globs: Vec<String> = c.file_globs().iter().map(|g| g.to_string()).collect();
                    matches_scope(&path_str, &globs)
                })
                .collect();
            if matching.is_empty() && model_checkers.is_empty() {
                continue;
            }

            // One cache per source string for this snapshot, shared across every
            // matching checker below — checkers sharing a language (e.g. all the
            // Go checkers) reuse the same parse instead of each re-parsing `after`
            // (and `before`, when present) from scratch.
            let after_cache = GrammarCache::new();
            let before_cache = GrammarCache::new();

            for checker in matching {
                transcript_snapshots_checked += 1;

                let after_findings = crate::checker::run_checker_with_cache(
                    checker.as_ref(),
                    &snapshot.file_path,
                    &snapshot.after,
                    &after_cache,
                )?;
                let before_findings = match &snapshot.before {
                    Some(before) => crate::checker::run_checker_with_cache(
                        checker.as_ref(),
                        &snapshot.file_path,
                        before,
                        &before_cache,
                    )?,
                    None => Vec::new(),
                };

                for finding in after_findings {
                    let pre_existing = before_findings
                        .iter()
                        .any(|f: &Finding| f.message == finding.message);
                    transcript_findings.push(BacktestFinding {
                        transcript: transcript.clone(),
                        file_path: snapshot.file_path.clone(),
                        seq: snapshot.seq,
                        checker: checker.name().to_string(),
                        line: finding.line,
                        message: finding.message,
                        pre_existing,
                    });
                }
            }
            for checker in &model_checkers {
                transcript_snapshots_checked += 1;

                let after_findings =
                    replay_model_checker(checker.as_ref(), &snapshot.file_path, &snapshot.after)?;
                let before_messages: Vec<String> = match &snapshot.before {
                    Some(before) => {
                        replay_model_checker(checker.as_ref(), &snapshot.file_path, before)?
                            .into_iter()
                            .map(|f| f.message)
                            .collect()
                    }
                    None => Vec::new(),
                };

                for finding in after_findings {
                    let pre_existing = before_messages.contains(&finding.message);
                    transcript_findings.push(BacktestFinding {
                        transcript: transcript.clone(),
                        file_path: snapshot.file_path.clone(),
                        seq: snapshot.seq,
                        checker: checker.name().to_string(),
                        line: finding.line.unwrap_or(0),
                        message: finding.message,
                        pre_existing,
                    });
                }
            }
        }

        stats.snapshots_checked += transcript_snapshots_checked;

        if let Some(current_stamp) = current_stamp {
            cache.entries.insert(
                key,
                TranscriptCacheEntry {
                    stamp: current_stamp,
                    checkers_key: checkers_key.clone(),
                    snapshots_checked: transcript_snapshots_checked,
                    edits_unreconstructable: unreconstructable,
                    findings: transcript_findings
                        .iter()
                        .map(|f| CachedFinding {
                            file_path: f.file_path.clone(),
                            seq: f.seq,
                            checker: f.checker.clone(),
                            line: f.line,
                            message: f.message.clone(),
                            pre_existing: f.pre_existing,
                        })
                        .collect(),
                },
            );
        }

        findings.extend(
            transcript_findings
                .into_iter()
                .filter(|f| !(only_new && f.pre_existing)),
        );
    }

    Ok(BacktestReport { findings, stats })
}

/// Lets an import-graph `ArchitectureChecker` that only needs the model (`needs_model`)
/// be replayed like an `ArchModelChecker`; it never reads the graph, so an empty one is
/// passed.
struct ModelBacked(Box<dyn crate::architecture_checks::ArchitectureChecker>);

impl ArchModelChecker for ModelBacked {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn check(
        &self,
        model: &crate::arch_model::ArchModel,
        config: &crate::config::ArchitectureConfig,
    ) -> Vec<crate::architecture_checks::ArchFinding> {
        self.0.check(
            &crate::import_graph::ImportGraph::default(),
            config,
            Some(model),
        )
    }

    fn needs_private_symbols(&self) -> bool {
        self.0.needs_private_symbols()
    }
}

/// Runs a whole-repo `ArchModelChecker` against a single reconstructed file: the model
/// is built from that one snapshot alone, so a cross-file signal (callers or
/// implementers in other files) is invisible here — only what is derivable within the
/// edited file is replayed. Shares `check architecture`'s default `ArchitectureConfig`.
fn replay_model_checker(
    checker: &dyn ArchModelChecker,
    file_path: &Path,
    source: &str,
) -> Result<Vec<crate::architecture_checks::ArchFinding>> {
    let root = file_path.parent().unwrap_or(Path::new("/"));
    let files = vec![(file_path.to_path_buf(), source.to_string())];
    let model = crate::arch_model::build_model(
        root,
        &files,
        &crate::import_graph::ImportGraph::default(),
        &crate::arch_model::PruneConfig {
            include_private: checker.needs_private_symbols(),
        },
    )
    .with_context(|| format!("building architecture model for {}", file_path.display()))?;
    Ok(crate::encapsulate_variable::drop_inline_ignored(
        checker.check(&model, &crate::config::ArchitectureConfig::default()),
        checker.name(),
    ))
}

/// Replays a single transcript's Read/Write/Edit/MultiEdit tool_use events in order,
/// maintaining a per-file "known content" map, and emits one [`Snapshot`] per
/// mutation (Write/Edit/MultiEdit). Read results seed `known content` for later
/// Edits but never produce a snapshot themselves — the live hook never fires on a
/// Read, so backtesting one would test a mutation that never happened.
///
/// This is necessarily best-effort: a partial `Read` (an `offset`/`limit` window)
/// can't seed a reliable full-file baseline and is skipped; an `Edit` whose
/// `old_string` isn't found in the last-known content (no prior `Read`/`Write` seed,
/// or an intervening tool this reconstruction doesn't model) is counted as
/// unreconstructable and skipped rather than guessed at.
fn reconstruct_snapshots(transcript: &Path) -> Result<(Vec<Snapshot>, usize)> {
    let raw = std::fs::read_to_string(transcript)
        .with_context(|| format!("reading {}", transcript.display()))?;
    let lines: Vec<Value> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();

    let tool_results = index_tool_results(&lines);

    let mut known: HashMap<PathBuf, String> = HashMap::new();
    let mut snapshots = Vec::new();
    let mut unreconstructable = 0usize;
    let mut seq = 0usize;

    for line in &lines {
        if line.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let Some(content) = line.pointer("/message/content").and_then(Value::as_array) else {
            continue;
        };
        for block in content {
            if block.get("type").and_then(Value::as_str) != Some("tool_use") {
                continue;
            }
            let name = block
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let input = block.get("input").cloned().unwrap_or(Value::Null);
            let Some(file_path) = input
                .get("file_path")
                .and_then(Value::as_str)
                .map(PathBuf::from)
            else {
                continue;
            };

            match name {
                "Read" => {
                    // Only a whole-file read is a trustworthy seed; a windowed read
                    // (offset/limit) would silently truncate the reconstructed file.
                    if input.get("offset").is_some() || input.get("limit").is_some() {
                        continue;
                    }
                    let Some(id) = block.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    if let Some(text) = tool_results.get(id).and_then(|r| parse_cat_n(r)) {
                        known.insert(file_path, text);
                    }
                }
                "Write" => {
                    let Some(new_content) = input.get("content").and_then(Value::as_str) else {
                        continue;
                    };
                    seq += 1;
                    known.insert(file_path.clone(), new_content.to_string());
                    snapshots.push(Snapshot {
                        file_path,
                        before: None,
                        after: new_content.to_string(),
                        seq,
                    });
                }
                "Edit" => {
                    let Some(old_string) = input.get("old_string").and_then(Value::as_str) else {
                        continue;
                    };
                    let Some(new_string) = input.get("new_string").and_then(Value::as_str) else {
                        continue;
                    };
                    match apply_edit(known.get(&file_path), old_string, new_string) {
                        Some((before, after)) => {
                            seq += 1;
                            known.insert(file_path.clone(), after.clone());
                            snapshots.push(Snapshot {
                                file_path,
                                before: Some(before),
                                after,
                                seq,
                            });
                        }
                        None => unreconstructable += 1,
                    }
                }
                "MultiEdit" => {
                    let Some(edits) = input.get("edits").and_then(Value::as_array) else {
                        continue;
                    };
                    let Some(mut current) = known.get(&file_path).cloned() else {
                        unreconstructable += edits.len().max(1);
                        continue;
                    };
                    let before = current.clone();
                    let mut ok = true;
                    for edit in edits {
                        let (Some(old_string), Some(new_string)) = (
                            edit.get("old_string").and_then(Value::as_str),
                            edit.get("new_string").and_then(Value::as_str),
                        ) else {
                            ok = false;
                            break;
                        };
                        match apply_edit(Some(&current), old_string, new_string) {
                            Some((_, after)) => current = after,
                            None => {
                                ok = false;
                                break;
                            }
                        }
                    }
                    if ok {
                        seq += 1;
                        known.insert(file_path.clone(), current.clone());
                        snapshots.push(Snapshot {
                            file_path,
                            before: Some(before),
                            after: current,
                            seq,
                        });
                    } else {
                        unreconstructable += 1;
                    }
                }
                _ => {}
            }
        }
    }

    Ok((snapshots, unreconstructable))
}

/// Maps `tool_use_id` -> raw `tool_result` content (only the shapes we can turn
/// into text: a plain string, or an array with a `type: "text"` block — an image
/// result has neither and is left unindexed).
fn index_tool_results(lines: &[Value]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in lines {
        if line.get("type").and_then(Value::as_str) != Some("user") {
            continue;
        }
        let Some(content) = line.pointer("/message/content").and_then(Value::as_array) else {
            continue;
        };
        for block in content {
            if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                continue;
            }
            let Some(id) = block.get("tool_use_id").and_then(Value::as_str) else {
                continue;
            };
            let text = match block.get("content") {
                Some(Value::String(s)) => Some(s.clone()),
                Some(Value::Array(items)) => items.iter().find_map(|item| {
                    if item.get("type").and_then(Value::as_str) == Some("text") {
                        item.get("text").and_then(Value::as_str).map(str::to_string)
                    } else {
                        None
                    }
                }),
                _ => None,
            };
            if let Some(text) = text {
                out.insert(id.to_string(), text);
            }
        }
    }
    out
}

/// Strips the Read tool's `cat -n`-style `{n}\t{content}` prefix off each line,
/// reconstructing the raw file content. Bails (returns `None`) the first line that
/// doesn't match — trailing non-numbered content (an appended system note) means
/// the rest of the block isn't file content, and a leading mismatch means this
/// wasn't a whole-file text listing (e.g. an error message) at all.
fn parse_cat_n(raw: &str) -> Option<String> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let (_num, rest) = line.split_once('\t')?;
        out.push(rest);
    }
    Some(out.join("\n"))
}

/// Applies a single Edit's `old_string` -> `new_string` replacement onto the last
/// known content for a file. Returns `None` when there's no known prior content to
/// apply onto, or when `old_string` doesn't appear in it (an intervening mutation
/// this reconstruction doesn't model, or a `replace_all` edit — applied here as a
/// single first-occurrence replacement, since most edits aren't `replace_all` and
/// treating one as unreconstructable would undercount far more often than treating
/// a non-`replace_all` edit as one would overcount).
fn apply_edit(
    known: Option<&String>,
    old_string: &str,
    new_string: &str,
) -> Option<(String, String)> {
    let before = known?.clone();
    if !before.contains(old_string) {
        return None;
    }
    let after = before.replacen(old_string, new_string, 1);
    Some((before, after))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A transcript file in its own temp dir.
    struct TempTranscript(crate::test_dir::TestDir);

    impl TempTranscript {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    fn write_transcript(lines: &[Value]) -> TempTranscript {
        let path =
            crate::test_dir::TestDir::new("kibitzer-backtest-test-").child("transcript.jsonl");
        let body = lines
            .iter()
            .map(|l| serde_json::to_string(l).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&path, body).unwrap();
        TempTranscript(path)
    }

    fn tool_use(id: &str, name: &str, input: Value) -> Value {
        serde_json::json!({
            "type": "assistant",
            "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}
        })
    }

    fn tool_result_text(id: &str, text: &str) -> Value {
        serde_json::json!({
            "type": "user",
            "message": {"content": [{"type": "tool_result", "tool_use_id": id, "content": text}]}
        })
    }

    #[test]
    #[allow(non_snake_case)]
    fn replay_model_checker_should_HonorInlineIgnore_When_DirectiveCoversAnchor() {
        let dir = crate::test_dir::TestDir::new("kibitzer-backtest-inline-");
        let file = dir.join("t.go");
        let src = crate::test_support::SUPPRESSED_TYPE_SWITCH_SRC;
        std::fs::write(&file, src).unwrap();
        let checker = crate::architecture_checks::model_registry()
            .into_iter()
            .find(|c| c.name() == "go-type-switch-clustering")
            .unwrap();
        let findings = replay_model_checker(checker.as_ref(), &file, src).unwrap();
        assert!(findings.is_empty(), "{findings:?}");
    }

    #[test]
    fn write_produces_one_unscoped_snapshot() {
        let lines = vec![tool_use(
            "t1",
            "Write",
            serde_json::json!({"file_path": "/repo/foo.go", "content": "package main\n"}),
        )];
        let file = write_transcript(&lines);
        let (snapshots, unreconstructable) = reconstruct_snapshots(file.path()).unwrap();
        assert_eq!(unreconstructable, 0);
        assert_eq!(snapshots.len(), 1);
        assert!(snapshots[0].before.is_none());
        assert_eq!(snapshots[0].after, "package main\n");
    }

    #[test]
    fn edit_without_a_seed_is_unreconstructable() {
        let lines = vec![tool_use(
            "t1",
            "Edit",
            serde_json::json!({"file_path": "/repo/foo.go", "old_string": "a", "new_string": "b"}),
        )];
        let file = write_transcript(&lines);
        let (snapshots, unreconstructable) = reconstruct_snapshots(file.path()).unwrap();
        assert_eq!(snapshots.len(), 0);
        assert_eq!(unreconstructable, 1);
    }

    #[test]
    fn read_seeds_content_for_a_later_edit() {
        let lines = vec![
            tool_use(
                "r1",
                "Read",
                serde_json::json!({"file_path": "/repo/foo.go"}),
            ),
            tool_result_text("r1", "1\tpackage main\n2\t\n3\tfunc old() {}\n"),
            tool_use(
                "e1",
                "Edit",
                serde_json::json!({
                    "file_path": "/repo/foo.go",
                    "old_string": "func old() {}",
                    "new_string": "func new() {}"
                }),
            ),
        ];
        let file = write_transcript(&lines);
        let (snapshots, unreconstructable) = reconstruct_snapshots(file.path()).unwrap();
        assert_eq!(unreconstructable, 0);
        assert_eq!(snapshots.len(), 1);
        assert_eq!(
            snapshots[0].before.as_deref(),
            Some("package main\n\nfunc old() {}")
        );
        assert_eq!(snapshots[0].after, "package main\n\nfunc new() {}");
    }

    #[test]
    fn windowed_read_is_not_used_as_a_seed() {
        let lines = vec![
            tool_use(
                "r1",
                "Read",
                serde_json::json!({"file_path": "/repo/foo.go", "offset": 10}),
            ),
            tool_result_text("r1", "10\tsome line\n"),
            tool_use(
                "e1",
                "Edit",
                serde_json::json!({"file_path": "/repo/foo.go", "old_string": "some line", "new_string": "x"}),
            ),
        ];
        let file = write_transcript(&lines);
        let (snapshots, unreconstructable) = reconstruct_snapshots(file.path()).unwrap();
        assert_eq!(snapshots.len(), 0);
        assert_eq!(unreconstructable, 1);
    }

    #[test]
    fn multi_edit_applies_all_edits_in_sequence() {
        let lines = vec![
            tool_use(
                "w1",
                "Write",
                serde_json::json!({"file_path": "/repo/foo.go", "content": "a\nb\nc\n"}),
            ),
            tool_use(
                "m1",
                "MultiEdit",
                serde_json::json!({
                    "file_path": "/repo/foo.go",
                    "edits": [
                        {"old_string": "a", "new_string": "x"},
                        {"old_string": "c", "new_string": "z"}
                    ]
                }),
            ),
        ];
        let file = write_transcript(&lines);
        let (snapshots, unreconstructable) = reconstruct_snapshots(file.path()).unwrap();
        assert_eq!(unreconstructable, 0);
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots[1].after, "x\nb\nz\n");
    }

    #[test]
    fn run_backtest_flags_reconstructed_duplication_and_marks_it_new() {
        let block = "func doWork(id string) error {\n\
                      \tconn := openConnection(id)\n\
                      \tdefer conn.Close()\n\
                      \tresult := conn.Fetch(id)\n\
                      \tlog.Printf(\"fetched %v\", result)\n\
                      \treturn conn.Validate(result)\n";
        let content = format!("package main\n\n{block}\n{block}\n{block}");
        let lines = vec![tool_use(
            "w1",
            "Write",
            serde_json::json!({"file_path": "/repo/foo.go", "content": content}),
        )];
        let file = write_transcript(&lines);
        let path = file.path().to_path_buf();
        let report = run_backtest(
            &[path],
            &["duplicate-code".to_string()],
            false,
            &mut BacktestCache::default(),
        )
        .unwrap();
        assert_eq!(report.findings.len(), 1);
        assert!(!report.findings[0].pre_existing);
        assert_eq!(report.stats.transcripts_scanned, 1);
    }

    #[test]
    fn run_backtest_only_new_drops_pre_existing_findings() {
        // Three identical duplicate-triggering blocks, seeded then re-edited elsewhere
        // in the file: the duplication already existed before this edit, so
        // --only-new should drop it.
        let block = "func doWork(id string) error {\n\
                      \tconn := openConnection(id)\n\
                      \tdefer conn.Close()\n\
                      \tresult := conn.Fetch(id)\n\
                      \tlog.Printf(\"fetched %v\", result)\n\
                      \treturn conn.Validate(result)\n";
        let before = format!("package main\n\n{block}\n{block}\n{block}");
        let after = format!("{before}\n// trailing comment\n");
        let lines = vec![
            tool_use(
                "w1",
                "Write",
                serde_json::json!({"file_path": "/repo/foo.go", "content": before}),
            ),
            tool_use(
                "e1",
                "Edit",
                serde_json::json!({
                    "file_path": "/repo/foo.go",
                    "old_string": "package main",
                    "new_string": "package main // edited"
                }),
            ),
        ];
        let file = write_transcript(&lines);
        let path = file.path().to_path_buf();
        let report = run_backtest(
            &[path],
            &["duplicate-code".to_string()],
            true,
            &mut BacktestCache::default(),
        )
        .unwrap();
        // Only the Write's snapshot has no `before` to compare against, so it's the
        // only one counted as new; the Edit's identical duplication already existed.
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].seq, 1);
        let _ = after; // constructed above only to document what the Edit produces
    }

    #[test]
    #[allow(non_snake_case)]
    fn backtest_should_ReturnRawFindings_When_FixtureHasCoveringIgnore() {
        let content = "package main\n\nfunc f() int {\n\treturn 1\n\t// kibitzer:ignore unreachable-code -- kept for the migration\n\tg()\n}\n";
        let lines = vec![tool_use(
            "w1",
            "Write",
            serde_json::json!({"file_path": "/repo/foo.go", "content": content}),
        )];
        let file = write_transcript(&lines);
        let report = run_backtest(
            &[file.path().to_path_buf()],
            &["syntax-rules".to_string()],
            false,
            &mut BacktestCache::default(),
        )
        .unwrap();
        assert!(
            report
                .findings
                .iter()
                .any(|f| f.message.contains("[unreachable-code]")),
            "backtest must measure raw checker output, ignores included: {:?}",
            report
                .findings
                .iter()
                .map(|f| &f.message)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn unrelated_checker_globs_skip_the_file() {
        let lines = vec![tool_use(
            "w1",
            "Write",
            serde_json::json!({"file_path": "/repo/foo.go", "content": "package main\n"}),
        )];
        let file = write_transcript(&lines);
        let path = file.path().to_path_buf();
        let report = run_backtest(
            &[path],
            &["markdown-link-integrity".to_string()],
            false,
            &mut BacktestCache::default(),
        )
        .unwrap();
        assert_eq!(report.findings.len(), 0);
        assert_eq!(report.stats.snapshots_checked, 0);
    }

    fn write_transcript_of_three_files_sharing_a_block() -> TempTranscript {
        let block = "func doWork(id string) error {\n\
                      \tconn := openConnection(id)\n\
                      \tdefer conn.Close()\n\
                      \tresult := conn.Fetch(id)\n\
                      \tlog.Printf(\"fetched %v\", result)\n\
                      \treturn conn.Validate(result)\n\
                      }\n";
        let lines: Vec<Value> = ["pkg1/a.go", "pkg2/b.go", "pkg3/c.go"]
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let pkg = path.split('/').next().unwrap();
                tool_use(
                    &format!("t{i}"),
                    "Write",
                    serde_json::json!({"file_path": format!("/repo/{path}"), "content": format!("package {pkg}\n\n{block}")}),
                )
            })
            .collect();
        write_transcript(&lines)
    }

    #[test]
    #[allow(non_snake_case)]
    fn index_isolation_should_GiveEachCheckerItsOwnDir_And_RestoreEnvAndCleanUp_When_Restored() {
        let mut isolation = IndexIsolation::new().unwrap();
        let dirs: Vec<_> = INDEX_DIR_ENVS
            .iter()
            .map(|(env, _)| PathBuf::from(std::env::var_os(env).expect("set under isolation")))
            .collect();
        assert_ne!(
            dirs[0], dirs[1],
            "checkers must not share an index directory"
        );
        std::fs::create_dir_all(&dirs[0]).unwrap();

        // The lock is still held here, so no other test can touch these vars meanwhile.
        isolation.restore();
        for (env, previous) in &isolation.previous {
            assert_eq!(std::env::var_os(env).as_ref(), previous.as_ref(), "{env}");
        }
        assert!(!isolation.dir.path().exists());
    }

    #[test]
    fn backtest_isolates_the_duplicate_cross_file_index_and_still_finds_duplicates() {
        let file = write_transcript_of_three_files_sharing_a_block();
        let report = run_backtest(
            &[file.path().to_path_buf()],
            &["duplicate-code-cross-file".to_string()],
            false,
            &mut BacktestCache::default(),
        )
        .unwrap();

        assert!(
            report
                .findings
                .iter()
                .any(|f| f.checker == "duplicate-code-cross-file"),
            "expected a cross-file duplicate finding, got: {:#?}",
            report.findings
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn backtest_should_ReplayArchModelChecker_When_NamedExplicitly() {
        let content = "function helper(x: number) { return x; }\n\n\
                       function thin(x: number) { return helper(x); }\n\n\
                       function live() { thin(1); }\n";
        let lines = vec![tool_use(
            "w1",
            "Write",
            serde_json::json!({"file_path": "/repo/src/a.ts", "content": content}),
        )];
        let file = write_transcript(&lines);
        let report = run_backtest(
            &[file.path().to_path_buf()],
            &["single-call-site-delegation".to_string()],
            false,
            &mut BacktestCache::default(),
        )
        .unwrap();
        assert_eq!(report.stats.snapshots_checked, 1);
        assert_eq!(report.findings.len(), 1, "got: {:#?}", report.findings);
        assert_eq!(report.findings[0].checker, "single-call-site-delegation");
        assert!(report.findings[0].message.contains("`thin`"));
        assert!(!report.findings[0].pre_existing);
    }

    #[test]
    #[allow(non_snake_case)]
    fn backtest_should_Reject_When_NameIsNeitherFileNorModelChecker() {
        let err = run_backtest(
            &[],
            &["no-such-checker".to_string()],
            false,
            &mut BacktestCache::default(),
        )
        .err()
        .expect("unknown checker must error");
        assert!(err.to_string().contains("no checker named"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn resolve_target_should_FanOutToSyntaxRulesCheckers_When_NameIsARuleId() {
        let target = resolve_target("replace-magic-literal").unwrap();
        assert_eq!(target.rule_id.as_deref(), Some("replace-magic-literal"));
        assert!(!target.checker_names.is_empty());
        assert!(
            target
                .checker_names
                .iter()
                .all(|n| n.starts_with("syntax-rules-"))
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn resolve_target_should_PassThroughRegisteredCheckerAndAll() {
        let checker = resolve_target("duplicate-code").unwrap();
        assert_eq!(checker.checker_names, vec!["duplicate-code".to_string()]);
        assert_eq!(checker.rule_id, None);
        let all = resolve_target("all").unwrap();
        assert!(all.checker_names.is_empty());
        assert_eq!(all.rule_id, None);
    }

    #[test]
    #[allow(non_snake_case)]
    fn resolve_target_should_Accept_When_NameIsAModelChecker() {
        let target = resolve_target("feature-envy").unwrap();
        assert_eq!(target.checker_names, vec!["feature-envy".to_string()]);
        assert_eq!(target.rule_id, None);
    }

    #[test]
    #[allow(non_snake_case)]
    fn resolve_target_should_Accept_When_NameIsAnImportGraphCheckerNeedingTheModel() {
        let target = resolve_target("parameter-object").unwrap();
        assert_eq!(target.checker_names, vec!["parameter-object".to_string()]);
        assert_eq!(target.rule_id, None);
    }

    #[test]
    #[allow(non_snake_case)]
    fn resolve_target_should_Error_When_NameIsNeitherCheckerNorRule() {
        let err = resolve_target("does-not-exist").unwrap_err();
        assert!(err.to_string().contains("no checker or syntax rule named"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn retain_rule_should_KeepOnlyFindingsTaggedWithTheRule() {
        let finding = |message: &str| BacktestFinding {
            transcript: PathBuf::from("t.jsonl"),
            file_path: PathBuf::from("a.go"),
            seq: 0,
            checker: "syntax-rules-go".to_string(),
            line: 1,
            message: message.to_string(),
            pre_existing: false,
        };
        let mut findings = vec![
            finding("[replace-magic-literal] numeric literal 7 appears 3 times"),
            finding("[flag-argument] parameter `b` is branched on"),
        ];
        retain_rule(&mut findings, "replace-magic-literal");
        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.starts_with("[replace-magic-literal]"));
    }
}
