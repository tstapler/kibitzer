//! Implements the Claude Code `Stop` hook: re-checks every file touched (via
//! Edit/Write/MultiEdit) since the last time this transcript was processed, unscoped
//! (whole-file, not diff-scoped) — closing the gap where `PostToolUse`'s diff-scoping
//! can drop a real finding whose location doesn't overlap the specific edit that
//! introduced it (e.g. a file-size/duplicate-code finding anchored away from the lines
//! that pushed it over).
//!
//! Deliberately advisory-only: `Stop` has no documented loop-prevention mechanism (no
//! `stop_hook_active`-style field — verified against <https://code.claude.com/docs/en/hooks>,
//! 2026-09), so a hook that could re-block forever if Claude's fix attempt doesn't touch
//! the same file again would have no safety net. This hook never exits 2; it only ever
//! reports via `additionalContext`.
//!
//! Parses the session transcript JSONL directly, which Claude Code's own docs describe
//! as an internal format that can change between releases — the same tradeoff
//! `backtest.rs` already accepts for the same reason (there's no documented alternative
//! that exposes "every file touched", only the single most recent one via
//! `last_tool_use`). Best-effort: a parse failure or format change degrades to "found
//! nothing new" rather than erroring the hook.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::inline_ignores::sanitize::{display_path, strip_unsafe_with_paths};

/// The trigger name `Stop`-hook checks run under — distinct from `"batch"` (manual/CI
/// whole-repo sweeps) and `"PostToolUse"` (per-edit, diff-scoped) even though, like
/// batch, it runs checks unscoped. Only per-file checks that opt in via
/// `Check.triggers` fire here; whole-repo `architecture_checker` checks stay
/// batch-only (unaffected — nothing here changes that constraint).
pub const TRIGGER: &str = "Stop";

/// Persistent record of how far into one session's transcript this hook has already
/// looked, so a later `Stop` firing only re-checks files touched *since* the last one
/// instead of the whole session every time. A byte offset, not a line count, so a
/// partially-written trailing line can be safely deferred to the next run (see
/// [`new_lines_since`]).
///
/// Stored one file per session (see [`session_offset_path`]) rather than in a shared
/// map: concurrent sessions each read-modify-wrote the same file and clobbered each
/// other's offsets, so a session re-processed content it had already seen.
#[derive(Debug, Default, Serialize, Deserialize)]
struct SessionOffset {
    offset: u64,
}

impl SessionOffset {
    fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, serde_json::to_string(self)?)?;
        Ok(())
    }
}

fn default_offsets_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_CACHE_HOME") {
        return PathBuf::from(dir).join("kibitzer").join("stop-offsets");
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join(".cache")
        .join("kibitzer")
        .join("stop-offsets")
}

/// `<offsets_dir>/<sanitized transcript basename>.json`. Claude Code names each
/// session's transcript with a unique session id, so the basename is a per-session key.
///
/// GC (not implemented): files accumulate, one per session ever seen. A lazy sweep —
/// after saving the current session's offset, delete every `*.json` here whose
/// transcript JSONL no longer exists under `~/.claude/projects` — would bound it.
fn session_offset_path(offsets_dir: &Path, transcript_path: &Path) -> PathBuf {
    let base = transcript_path
        .file_name()
        .unwrap_or(transcript_path.as_os_str())
        .to_string_lossy();
    // ASCII-only so the byte-length cap below can't split a character.
    let safe: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .take(200)
        .collect();
    offsets_dir.join(format!("{safe}.json"))
}

/// Returns every complete line appended to `path` after `from_offset`, plus the byte
/// offset that covers exactly those complete lines (i.e. the position right after the
/// last `\n` found) — a trailing line with no terminating newline yet (the transcript
/// writer mid-append when this hook happens to fire) is left unconsumed, so the next
/// call picks it up whole rather than a truncated half-line getting parsed as invalid
/// JSON and silently dropped forever.
fn new_lines_since(path: &Path, from_offset: u64) -> Option<(Vec<String>, u64)> {
    let raw = std::fs::read(path).ok()?;
    let from = (from_offset as usize).min(raw.len());
    let slice = &raw[from..];
    let Some(last_newline) = slice.iter().rposition(|&b| b == b'\n') else {
        return Some((Vec::new(), from_offset));
    };
    let complete = &slice[..=last_newline];
    let consumed = from as u64 + last_newline as u64 + 1;
    let text = String::from_utf8_lossy(complete);
    let lines = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect();
    Some((lines, consumed))
}

/// Extracts every distinct file path targeted by an Edit/Write/MultiEdit `tool_use`
/// block across `lines` (each expected to be one JSONL transcript line). Mirrors
/// `backtest.rs::reconstruct_snapshots`'s field access for the same tool_use shape,
/// but only needs presence of `file_path` — not before/after content reconstruction,
/// since this hook re-checks the file's current on-disk state rather than replaying
/// history. Unparseable lines are skipped rather than treated as an error, matching
/// `backtest.rs`'s tolerance for the same not-a-stable-contract transcript format.
fn touched_files(lines: &[String]) -> BTreeSet<PathBuf> {
    let mut files = BTreeSet::new();
    for line in lines {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let Some(content) = value.pointer("/message/content").and_then(Value::as_array) else {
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
            if !matches!(name, "Edit" | "Write" | "MultiEdit") {
                continue;
            }
            if let Some(file_path) = block
                .pointer("/input/file_path")
                .and_then(Value::as_str)
                .map(PathBuf::from)
            {
                files.insert(file_path);
            }
        }
    }
    files
}

/// Runs the `Stop` hook: finds every file touched since this transcript was last
/// processed, re-checks each one (unscoped) against whatever checks opt into
/// [`TRIGGER`], and reports failures via `additionalContext`. Never blocks (see the
/// module doc for why) — always exits success.
pub fn run_stop_hook(cwd: &Path, transcript_path: Option<&Path>) -> Result<ExitCode> {
    run_stop_hook_with_offsets_dir(cwd, transcript_path, &default_offsets_dir())
}

/// Same as [`run_stop_hook`], but with the offsets directory injected — lets tests
/// exercise this against a scratch directory instead of the real
/// `~/.cache/kibitzer/stop-offsets/`, which would otherwise both pollute real
/// state and make repeat test runs see stale offsets from a prior run.
fn run_stop_hook_with_offsets_dir(
    cwd: &Path,
    transcript_path: Option<&Path>,
    offsets_dir: &Path,
) -> Result<ExitCode> {
    if let Some(context) = stop_hook_context(cwd, transcript_path, offsets_dir)? {
        let payload = serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "Stop",
                "additionalContext": context,
            }
        });
        println!("{payload}");
    }
    Ok(ExitCode::SUCCESS)
}

/// The `additionalContext` text for this session's `Stop` firing, or `None` when there
/// is nothing to report. Split out so tests can assert on the report itself.
fn stop_hook_context(
    cwd: &Path,
    transcript_path: Option<&Path>,
    offsets_dir: &Path,
) -> Result<Option<String>> {
    let Some(transcript_path) = transcript_path else {
        return Ok(None);
    };
    let Ok(metadata) = std::fs::metadata(transcript_path) else {
        return Ok(None);
    };

    let offsets_path = session_offset_path(offsets_dir, transcript_path);
    let from_offset = SessionOffset::load(&offsets_path)
        .offset
        .min(metadata.len());

    let Some((lines, new_offset)) = new_lines_since(transcript_path, from_offset) else {
        return Ok(None);
    };

    // Advance and persist the offset *before* running any checks, regardless of what
    // they find — this is the actual loop-safety mechanism (see module doc): the same
    // transcript content is never re-evaluated on a later `Stop`, so a forced
    // continuation that doesn't touch the file again can never re-trigger on it.
    let _ = SessionOffset { offset: new_offset }.save(&offsets_path);

    let files = touched_files(&lines);
    if files.is_empty() {
        return Ok(None);
    }

    let reports = crate::false_positive::read_reports(&crate::false_positive::default_queue_path())
        .unwrap_or_else(|e| {
            eprintln!("kibitzer: false-positive queue unreadable: {e:#}");
            Vec::new()
        });
    let lines_out = stop_hook_findings_for_files(cwd, &files, &reports)?;
    if lines_out.is_empty() {
        return Ok(None);
    }

    Ok(Some(format_report(&files, &lines_out)))
}

fn format_report(files: &BTreeSet<PathBuf>, lines_out: &[String]) -> String {
    let mut context = format!(
        "kibitzer re-checked {} file(s) touched this task (unscoped — this can surface \
         findings a per-edit check missed if they didn't overlap the specific lines that \
         edit changed):\n",
        files.len()
    );
    context.push_str(&lines_out.join("\n"));
    let echoed: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    strip_unsafe_with_paths(&context, &echoed)
}

/// Re-checks every file in `files` (unscoped) and formats each surviving finding as
/// `{file}: {check_name}: {description}` — split out from [`run_stop_hook_with_offsets_dir`]
/// so a test can exercise the recheck-and-filter behavior directly against a real repo
/// fixture without going through the transcript/offset-tracking machinery.
///
/// A finding whose `(check, file, file content)` matches a queued `report_false_positive`
/// is skipped, so reporting a false positive silences it until the file changes.
fn stop_hook_findings_for_files(
    cwd: &Path,
    files: &BTreeSet<PathBuf>,
    reports: &[crate::false_positive::FalsePositiveReport],
) -> Result<Vec<String>> {
    // Loaded once so `predates_git_head` can look up each failing result's own `Check`
    // (native/command, scope, etc.) by name — `run_checks_smart` only hands back the
    // resulting `CheckResult`s, not the config that produced them.
    let (config, repo_root) = crate::config::find_effective_config(cwd)?;

    let mut lines_out: Vec<String> = Vec::new();
    for file in files {
        if !file.is_file() {
            // Deleted (or never existed — a path from a failed tool call) later in the
            // same task; nothing on disk to check, and checking it would just report a
            // spurious "couldn't read file" finding.
            continue;
        }
        let results = crate::daemon::run_checks_smart(cwd, file, TRIGGER, None, false)?;
        let hash = crate::false_positive::file_content_hash(file);
        for result in results.iter().filter(|r| !r.passed) {
            if predates_git_head(&config, &repo_root, file, result)
                || crate::false_positive::is_reported(
                    reports,
                    &result.check_name,
                    file,
                    hash.as_deref(),
                )
            {
                continue;
            }
            lines_out.push(format!(
                "{}: {}: {}",
                display_path(file),
                result.check_name,
                result.describe()
            ));
        }
    }
    Ok(lines_out)
}

/// Whether `result` (a failing check against `file`) already failed the same way at git
/// HEAD — i.e. it predates this task's edits rather than being introduced by them. Unlike
/// [`crate::check::run_check`]'s own baseline downgrade (which only applies to
/// `Severity::Blocking`, since an Advisory finding never blocks anyway), this Stop-hook
/// summary is meant to report only what changed *this task*: an Advisory finding this
/// checker already had for the whole rest of the file before we touched it is exactly the
/// noise a whole-file, unscoped recheck would otherwise resurface. `None` (can't tell —
/// untracked file, no HEAD, check config not found) is treated as "don't suppress."
fn predates_git_head(
    config: &crate::config::Config,
    repo_root: &Path,
    file: &Path,
    result: &crate::check::CheckResult,
) -> bool {
    let Some(check) = config.checks.iter().find(|c| c.name == result.check_name) else {
        return false;
    };
    matches!(
        crate::check::check_predates_git_head(check, repo_root, file, None),
        Some(false)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn tool_use_line(name: &str, file_path: &str) -> String {
        serde_json::json!({
            "type": "assistant",
            "message": {"content": [{"type": "tool_use", "name": name, "input": {"file_path": file_path}}]}
        })
        .to_string()
    }

    fn tmp_path(name: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "kibitzer-task-stop-test-{}-{name}-{n}",
            std::process::id()
        ))
    }

    #[test]
    fn new_lines_since_returns_only_complete_lines_and_defers_a_partial_trailing_one() {
        let path = tmp_path("partial-line");
        std::fs::write(&path, "line one\nline two\npartial third line").unwrap();

        let (lines, offset) = new_lines_since(&path, 0).unwrap();
        assert_eq!(lines, vec!["line one".to_string(), "line two".to_string()]);
        assert_eq!(offset, "line one\nline two\n".len() as u64);

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn new_lines_since_picks_up_a_completed_line_on_the_next_call() {
        let path = tmp_path("completed-later");
        std::fs::write(&path, "line one\npartial").unwrap();
        let (first_lines, offset) = new_lines_since(&path, 0).unwrap();
        assert_eq!(first_lines, vec!["line one".to_string()]);

        std::fs::write(&path, "line one\npartial line now done\n").unwrap();
        let (second_lines, _) = new_lines_since(&path, offset).unwrap();
        assert_eq!(second_lines, vec!["partial line now done".to_string()]);

        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn new_lines_since_from_current_end_finds_nothing() {
        let path = tmp_path("no-new-content");
        std::fs::write(&path, "line one\n").unwrap();
        let len = std::fs::metadata(&path).unwrap().len();
        let (lines, offset) = new_lines_since(&path, len).unwrap();
        assert!(lines.is_empty());
        assert_eq!(offset, len);
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn touched_files_extracts_edit_write_and_multi_edit_but_not_read() {
        let lines = vec![
            tool_use_line("Edit", "/repo/a.go"),
            tool_use_line("Write", "/repo/b.go"),
            tool_use_line("MultiEdit", "/repo/c.go"),
            tool_use_line("Read", "/repo/d.go"),
        ];
        let files = touched_files(&lines);
        assert_eq!(
            files,
            BTreeSet::from([
                PathBuf::from("/repo/a.go"),
                PathBuf::from("/repo/b.go"),
                PathBuf::from("/repo/c.go"),
            ])
        );
    }

    #[test]
    fn touched_files_dedupes_the_same_file_edited_twice() {
        let lines = vec![
            tool_use_line("Edit", "/repo/a.go"),
            tool_use_line("Edit", "/repo/a.go"),
        ];
        assert_eq!(touched_files(&lines).len(), 1);
    }

    #[test]
    fn touched_files_ignores_unparseable_lines() {
        let lines = vec![
            "not json at all".to_string(),
            tool_use_line("Edit", "/repo/a.go"),
        ];
        assert_eq!(touched_files(&lines).len(), 1);
    }

    #[test]
    fn run_stop_hook_with_no_transcript_path_is_a_quiet_noop() {
        let dir = tmp_path("no-transcript-cwd");
        std::fs::create_dir_all(&dir).unwrap();
        let offsets = tmp_path("no-transcript-offsets");

        let result = run_stop_hook_with_offsets_dir(&dir, None, &offsets).unwrap();

        assert_eq!(result, ExitCode::SUCCESS);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn run_stop_hook_skips_a_touched_file_that_no_longer_exists() {
        let dir = tmp_path("deleted-file-cwd");
        std::fs::create_dir_all(&dir).unwrap();
        let transcript = tmp_path("deleted-file-transcript.jsonl");
        std::fs::write(
            &transcript,
            tool_use_line("Edit", &dir.join("gone.go").to_string_lossy()) + "\n",
        )
        .unwrap();
        let offsets = tmp_path("deleted-file-offsets");

        let result = run_stop_hook_with_offsets_dir(&dir, Some(&transcript), &offsets).unwrap();

        assert_eq!(result, ExitCode::SUCCESS);

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_file(&transcript).ok();
        std::fs::remove_dir_all(&offsets).ok();
    }

    #[test]
    fn run_stop_hook_advances_the_offset_so_a_second_call_finds_nothing_new() {
        let dir = tmp_path("advances-cwd");
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("a.go");
        std::fs::write(&target, "package main\n").unwrap();
        let transcript = tmp_path("advances-transcript.jsonl");
        std::fs::write(
            &transcript,
            tool_use_line("Edit", &target.to_string_lossy()) + "\n",
        )
        .unwrap();
        let offsets = tmp_path("advances-offsets");

        run_stop_hook_with_offsets_dir(&dir, Some(&transcript), &offsets).unwrap();
        let offset_file = session_offset_path(&offsets, &transcript);
        let after_first = SessionOffset::load(&offset_file).offset;
        assert_eq!(after_first, std::fs::metadata(&transcript).unwrap().len());

        // Nothing new appended — a second call must not re-derive the same touched
        // files (which would defeat the whole point of tracking an offset).
        run_stop_hook_with_offsets_dir(&dir, Some(&transcript), &offsets).unwrap();
        assert_eq!(SessionOffset::load(&offset_file).offset, after_first);

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_file(&transcript).ok();
        std::fs::remove_dir_all(&offsets).ok();
    }

    #[test]
    fn concurrent_sessions_each_persist_their_own_offset() {
        let dir = tmp_path("concurrent-cwd");
        std::fs::create_dir_all(&dir).unwrap();
        let offsets = tmp_path("concurrent-offsets");
        let mut transcripts = Vec::new();
        for name in ["session-a.jsonl", "session-b.jsonl"] {
            let target = dir.join(format!("{name}.go"));
            std::fs::write(&target, "package main\n").unwrap();
            let transcript = tmp_path(name);
            std::fs::write(
                &transcript,
                tool_use_line("Edit", &target.to_string_lossy()) + "\n",
            )
            .unwrap();
            transcripts.push(transcript);
        }

        let handles: Vec<_> = transcripts
            .iter()
            .map(|transcript| {
                let (dir, offsets, transcript) = (dir.clone(), offsets.clone(), transcript.clone());
                std::thread::spawn(move || {
                    run_stop_hook_with_offsets_dir(&dir, Some(&transcript), &offsets).unwrap()
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }

        for transcript in &transcripts {
            let stored = SessionOffset::load(&session_offset_path(&offsets, transcript));
            assert_eq!(stored.offset, std::fs::metadata(transcript).unwrap().len());
        }

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&offsets).ok();
        for transcript in &transcripts {
            std::fs::remove_file(transcript).ok();
        }
    }

    #[test]
    fn stop_hook_report_names_only_files_from_the_invoking_sessions_transcript() {
        let dir = tmp_path("scoped-report-repo");
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        git(&dir, &["config", "user.email", "test@example.com"]);
        git(&dir, &["config", "user.name", "test"]);
        let (mine, theirs) = (dir.join("mine.md"), dir.join("theirs.md"));
        for f in [&mine, &theirs] {
            std::fs::write(f, "Clean prose with varied openers.\n").unwrap();
        }
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "initial"]);
        // Both sessions leave an uncommitted violation behind.
        for f in [&mine, &theirs] {
            std::fs::write(f, "This is bad. This is worse. This is worst.\n").unwrap();
        }
        let transcript_a = tmp_path("scoped-report-a.jsonl");
        let transcript_b = tmp_path("scoped-report-b.jsonl");
        std::fs::write(
            &transcript_a,
            tool_use_line("Edit", &mine.to_string_lossy()) + "\n",
        )
        .unwrap();
        std::fs::write(
            &transcript_b,
            tool_use_line("Edit", &theirs.to_string_lossy()) + "\n",
        )
        .unwrap();
        let offsets = tmp_path("scoped-report-offsets");

        // B fires first, so a shared cursor would have drained its edits before A runs.
        let report_b = stop_hook_context(&dir, Some(&transcript_b), &offsets)
            .unwrap()
            .unwrap();
        let report_a = stop_hook_context(&dir, Some(&transcript_a), &offsets)
            .unwrap()
            .unwrap();

        assert!(
            report_a.contains("mine.md") && !report_a.contains("theirs.md"),
            "{report_a}"
        );
        assert!(
            report_b.contains("theirs.md") && !report_b.contains("mine.md"),
            "{report_b}"
        );

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(&offsets).ok();
        std::fs::remove_file(&transcript_a).ok();
        std::fs::remove_file(&transcript_b).ok();
    }

    #[test]
    fn session_offset_path_is_per_transcript_and_filesystem_safe() {
        let dir = Path::new("/offsets");
        let a = session_offset_path(dir, Path::new("/p/one/abc.jsonl"));
        let b = session_offset_path(dir, Path::new("/p/two/def.jsonl"));
        assert_ne!(a, b);
        assert_eq!(a.parent(), Some(dir));
        let weird = session_offset_path(dir, Path::new(&format!("/p/{}é .jsonl", "x".repeat(300))));
        assert!(weird.file_name().unwrap().len() <= 255);
    }

    fn git(dir: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }

    #[test]
    fn stop_hook_suppresses_an_advisory_finding_that_predates_this_task() {
        let dir = tmp_path("baseline-repo");
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        git(&dir, &["config", "user.email", "test@example.com"]);
        git(&dir, &["config", "user.name", "test"]);

        let target = dir.join("doc.md");
        // Already-repetitive on the very first commit — this predates any edit this
        // "task" makes, so the Stop hook should never surface it.
        std::fs::write(&target, "This is bad. This is worse. This is worst.\n").unwrap();
        git(&dir, &["add", "doc.md"]);
        git(&dir, &["commit", "-q", "-m", "initial"]);

        let files = BTreeSet::from([target.clone()]);
        let lines = stop_hook_findings_for_files(&dir, &files, &[]).unwrap();
        assert!(
            lines
                .iter()
                .all(|l| !l.contains("repetitive-sentence-structure")),
            "pre-existing finding should be suppressed, got: {lines:?}"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn stop_hook_reports_an_advisory_finding_newly_introduced_this_task() {
        let dir = tmp_path("newfinding-repo");
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        git(&dir, &["config", "user.email", "test@example.com"]);
        git(&dir, &["config", "user.name", "test"]);

        let target = dir.join("doc.md");
        std::fs::write(&target, "Clean prose with varied openers.\n").unwrap();
        git(&dir, &["add", "doc.md"]);
        git(&dir, &["commit", "-q", "-m", "initial"]);

        // Not committed — simulates this task's own edit introducing the violation.
        std::fs::write(&target, "This is bad. This is worse. This is worst.\n").unwrap();

        let files = BTreeSet::from([target.clone()]);
        let lines = stop_hook_findings_for_files(&dir, &files, &[]).unwrap();
        assert!(
            lines
                .iter()
                .any(|l| l.contains("repetitive-sentence-structure")),
            "newly introduced finding should still be reported, got: {lines:?}"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn stop_hook_skips_a_finding_already_reported_false_positive_until_file_changes() {
        let dir = tmp_path("reported-fp-repo");
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        git(&dir, &["config", "user.email", "test@example.com"]);
        git(&dir, &["config", "user.name", "test"]);
        let target = dir.join("doc.md");
        std::fs::write(&target, "Clean prose.\n").unwrap();
        git(&dir, &["add", "doc.md"]);
        git(&dir, &["commit", "-q", "-m", "initial"]);
        std::fs::write(&target, "This is bad. This is worse. This is worst.\n").unwrap();
        let files = BTreeSet::from([target.clone()]);

        let before = stop_hook_findings_for_files(&dir, &files, &[]).unwrap();
        assert!(
            before
                .iter()
                .any(|l| l.contains("repetitive-sentence-structure")),
            "precondition: finding fires: {before:?}"
        );

        let report = crate::false_positive::FalsePositiveReport {
            date: "2026-11-10".into(),
            check_name: "repetitive-sentence-structure".into(),
            file: target.to_string_lossy().into_owned(),
            what_changed: String::new(),
            why_false_positive: String::new(),
            mechanism: None,
            repo: None,
            session: None,
            file_hash: crate::false_positive::file_content_hash(&target),
            language: None,
        };
        let reports = [report];
        let suppressed = stop_hook_findings_for_files(&dir, &files, &reports).unwrap();
        assert!(
            suppressed
                .iter()
                .all(|l| !l.contains("repetitive-sentence-structure")),
            "{suppressed:?}"
        );

        std::fs::write(
            &target,
            "This is bad. This is worse. This is worst. Again.\n",
        )
        .unwrap();
        let after_edit = stop_hook_findings_for_files(&dir, &files, &reports).unwrap();
        let other_check = [crate::false_positive::FalsePositiveReport {
            check_name: "some-other-check".into(),
            ..reports[0].clone()
        }];
        let still_fires = stop_hook_findings_for_files(&dir, &files, &other_check).unwrap();
        assert!(
            still_fires
                .iter()
                .any(|l| l.contains("repetitive-sentence-structure"))
        );
        assert!(
            after_edit
                .iter()
                .any(|l| l.contains("repetitive-sentence-structure"))
        );

        std::fs::remove_dir_all(&dir).ok();
    }
}
