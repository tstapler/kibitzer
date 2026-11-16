use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::json;

use crate::check_result::SummaryTag;
use crate::config::Severity;
use crate::daemon::run_checks_smart;
use crate::hook_footer::advisory_footer;
use crate::inline_ignores::InlineOutcome;
use crate::inline_ignores::sanitize::strip_unsafe_with_paths;

#[derive(Debug, Deserialize)]
struct HookInput {
    cwd: PathBuf,
    #[serde(default)]
    hook_event_name: String,
    #[serde(default)]
    tool_input: ToolInput,
    /// Uniquely identifies the underlying tool call. Claude Code invokes every
    /// matching hook registration independently (e.g. a global and a project-level
    /// `PostToolUse` entry both matching `Edit|Write`), each with the same
    /// `tool_use_id` — used to dedupe so checks don't run and report twice for one
    /// edit. Absent for callers that don't send it, in which case dedup is skipped.
    #[serde(default)]
    tool_use_id: Option<String>,
    /// Only present on a `Stop` event — the session transcript's path, consulted by
    /// `task_stop::run_stop_hook` instead of anything in `tool_input` (which a `Stop`
    /// payload doesn't carry at all).
    #[serde(default)]
    transcript_path: Option<PathBuf>,
    /// Identifies the Claude Code session; keys the once-per-session Rust coverage note.
    /// Accepted only if it matches `[A-Za-z0-9_-]{1,64}` (see `hook_note::valid_session_id`).
    #[serde(default)]
    session_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct ToolInput {
    file_path: Option<PathBuf>,
    /// Present for the Edit tool.
    new_string: Option<String>,
    /// Present for the Edit tool — the text being replaced.
    old_string: Option<String>,
    /// Present for the Write tool — a full-file rewrite, so it's treated as
    /// unscoped (`changed_lines = None`) rather than diffed against anything.
    content: Option<String>,
    /// Present for the MultiEdit tool.
    edits: Option<Vec<EditItem>>,
}

#[derive(Debug, Deserialize)]
struct EditItem {
    new_string: String,
    old_string: Option<String>,
}

/// Builds the "what was actually written" summary logged alongside each hook
/// firing, straight from the already-parsed tool input.
fn build_edit_summary(tool_input: &ToolInput) -> crate::hook_log::EditSummary {
    if let Some(content) = &tool_input.content {
        crate::hook_log::EditSummary::write(content)
    } else if let Some(edits) = &tool_input.edits {
        let pairs: Vec<(Option<&str>, &str)> = edits
            .iter()
            .map(|e| (e.old_string.as_deref(), e.new_string.as_str()))
            .collect();
        crate::hook_log::EditSummary::multi_edit(&pairs)
    } else if let Some(new_string) = &tool_input.new_string {
        crate::hook_log::EditSummary::edit(tool_input.old_string.as_deref(), new_string)
    } else {
        crate::hook_log::EditSummary::Unknown
    }
}

/// Derive 1-indexed, inclusive changed-line ranges in the *current* (post-edit)
/// on-disk content of `file_path`, from the Edit/MultiEdit tool input that produced
/// it. Returns `None` when there's nothing to scope to at all: a `Write` (whole-file
/// rewrite) or no edit info. When a `new_string` can't be located *uniquely* in the
/// current file content — e.g. it's boilerplate that already occurs elsewhere, such
/// as an identical setup block duplicated across several `t.Run` subtests — we can't
/// tell which occurrence is the actual edit, so we scope to the union of *all*
/// occurrences rather than falling back to an unscoped whole-file check: that keeps
/// unrelated, pre-existing findings elsewhere in the file suppressed, at the cost of
/// occasionally including a same-text occurrence that isn't the one that changed.
///
/// A pure deletion (every `new_string` in this call is empty — nothing was added,
/// only removed) is scoped to `Some(vec![])` rather than falling through to `None`:
/// the edit introduced no new content for a check to flag, so there's nothing to
/// search for in the post-edit file, but that's not the same as "unscoped" — an
/// unscoped whole-file rescan would still re-surface unrelated, pre-existing
/// findings elsewhere in the file (see docs/go-primitive-obsession-false-positives.md's
/// "deletion-only edit flagged" entry).
fn compute_changed_lines(
    tool_input: &ToolInput,
    file_path: &std::path::Path,
) -> Option<Vec<(usize, usize)>> {
    if tool_input.content.is_some() {
        return None;
    }

    let new_strings: Vec<&str> = if let Some(edits) = &tool_input.edits {
        edits.iter().map(|e| e.new_string.as_str()).collect()
    } else if let Some(new_string) = &tool_input.new_string {
        vec![new_string.as_str()]
    } else {
        return None;
    };

    let Ok(crate::checker::NativeSource::Text(file_content)) =
        crate::checker::read_native_source(file_path)
    else {
        return None;
    };
    let mut ranges = Vec::new();
    let mut saw_non_empty_needle = false;
    for needle in new_strings {
        if needle.is_empty() {
            continue;
        }
        saw_non_empty_needle = true;
        for (byte_offset, _) in file_content.match_indices(needle) {
            let start_line = file_content[..byte_offset].matches('\n').count() + 1;
            let end_line = start_line + needle.matches('\n').count();
            ranges.push((start_line, end_line));
        }
    }

    if !saw_non_empty_needle {
        // Every edit in this tool call was a pure deletion.
        Some(Vec::new())
    } else if ranges.is_empty() {
        None
    } else {
        Some(ranges)
    }
}

/// Whether any edit in this tool call removed lines (its `old_string` has more lines than its
/// `new_string`), so existing findings below the edit may have slid under a directive. A pure
/// deletion has no row in the post-edit file, and `compute_changed_lines` cannot place any
/// deletion, so this is reported separately from the changed ranges.
fn removes_lines(tool_input: &ToolInput) -> bool {
    let line_count = |text: &str| text.matches('\n').count();
    let removes =
        |old: Option<&str>, new: &str| old.is_some_and(|old| line_count(old) > line_count(new));
    if tool_input.content.is_some() {
        return false;
    }
    if let Some(edits) = &tool_input.edits {
        return edits
            .iter()
            .any(|e| removes(e.old_string.as_deref(), &e.new_string));
    }
    tool_input
        .new_string
        .as_deref()
        .is_some_and(|new| removes(tool_input.old_string.as_deref(), new))
}

/// Implements Claude Code's `PostToolUse` and `Stop` hook contracts, dispatching on
/// `hook_event_name` — both are wired to the same `kibitzer hook` command (see
/// `install.rs`), so this is the single entry point Claude Code actually invokes.
/// `PostToolUse`: run any in-scope checks for the edit and report back via stdout
/// (advisory) or exit 2 + stderr (blocking). `Stop`: see `task_stop::run_stop_hook`.
pub fn run_hook() -> Result<ExitCode> {
    let mut raw = String::new();
    std::io::stdin()
        .read_to_string(&mut raw)
        .context("reading hook input from stdin")?;
    let input: HookInput = serde_json::from_str(&raw).context("parsing hook input JSON")?;

    if input.hook_event_name == "Stop" {
        return crate::task_stop::run_stop_hook(&input.cwd, input.transcript_path.as_deref());
    }

    if let Some(tool_use_id) = &input.tool_use_id
        && !crate::dedup::claim(tool_use_id)
    {
        // Another hook registration (e.g. a global + project-level entry both
        // matching this tool) already claimed this exact tool call. Exit quietly
        // rather than running checks and reporting the same findings twice.
        return Ok(ExitCode::SUCCESS);
    }

    let Some(file_path) = input.tool_input.file_path.clone() else {
        return Ok(ExitCode::SUCCESS);
    };

    let changed_lines = compute_changed_lines(&input.tool_input, &file_path);
    let results = run_checks_smart(
        &input.cwd,
        &file_path,
        &input.hook_event_name,
        changed_lines.as_deref(),
        removes_lines(&input.tool_input),
    )?;

    let canonical_path = file_path.canonicalize().ok();
    let echoed_paths: Vec<&std::path::Path> = std::iter::once(file_path.as_path())
        .chain(canonical_path.as_deref())
        .collect();
    let failures: Vec<_> = results.iter().filter(|r| !r.passed).collect();
    let blocking: Vec<_> = failures
        .iter()
        .filter(|r| r.severity == Severity::Blocking)
        .collect();

    crate::hook_log::record(
        input.tool_use_id.as_deref(),
        &input.cwd,
        &input.hook_event_name,
        &file_path,
        changed_lines.as_deref(),
        &build_edit_summary(&input.tool_input),
        &results,
        !blocking.is_empty(),
    );

    // The note rides the same channel as the findings: stdout `additionalContext` when advisory
    // or clean, stderr before exit 2 when blocking.
    let note = crate::hook_note::hook_note(
        &crate::hook_note::HookEdit {
            cwd: &input.cwd,
            file_path: &file_path,
            session_id: input.session_id.as_deref(),
            results: &results,
        },
        &crate::hook_note::marker_dir(),
    )
    .map(|n| strip_unsafe_with_paths(&n, &echoed_paths));

    if failures.is_empty() {
        if let Some(note) = note {
            print_context(&note);
        }
        return Ok(ExitCode::SUCCESS);
    }

    if !blocking.is_empty() {
        for result in &blocking {
            eprintln!(
                "[kibitzer] {} (blocking): {}",
                result.check_name,
                strip_unsafe_with_paths(&result.describe(), &echoed_paths)
            );
        }
        // A malformed or misplaced ignore on the blocked file would otherwise stay invisible
        // exactly when the agent is stuck, so repair text goes out with the blocking lines.
        for result in failures.iter().filter(|r| {
            r.check_name == crate::checkers::inline_ignore::NAME && r.severity != Severity::Blocking
        }) {
            eprintln!(
                "[kibitzer] inline-ignore: {}",
                strip_unsafe_with_paths(&result.describe(), &echoed_paths)
            );
        }
        // Directives only suppress native per-file findings; a shell check or an
        // `[ignore-syntax]` repair has nothing a directive could dismiss.
        let dismiss = if failures.iter().any(|r| r.inline.first_anchor().is_some()) {
            "to dismiss a judged finding, add `kibitzer:ignore <rule> -- <why>`; "
        } else {
            ""
        };
        eprintln!(
            "[kibitzer] {dismiss}to disable a check or exclude a file, see \
             https://github.com/tstapler/kibitzer/blob/master/docs/suppressing-checks.md"
        );
        if let Some(note) = &note {
            eprintln!("{note}");
        }
        return Ok(ExitCode::from(2));
    }

    let mut context = failures
        .iter()
        .map(|r| r.summary_line(SummaryTag::Plain))
        .collect::<Vec<_>>()
        .join("\n");
    context.push_str("\n\n");
    let anchor = failures.iter().find_map(|r| r.inline.first_anchor());
    context.push_str(&advisory_footer(
        std::path::Path::new(&file_path),
        anchor,
        &InlineOutcome::union_rule_ids(failures.iter().map(|r| &r.inline)),
    ));

    let mut context = strip_unsafe_with_paths(&context, &echoed_paths);
    if let Some(note) = note {
        context.push('\n');
        context.push_str(&note);
    }
    print_context(&context);
    Ok(ExitCode::SUCCESS)
}

/// Emits `context` as the `additionalContext` of the `PostToolUse` payload on stdout.
fn print_context(context: &str) {
    let payload = json!({
        "hookSpecificOutput": {
            "hookEventName": "PostToolUse",
            "additionalContext": context,
        }
    });
    println!("{payload}");
}

#[cfg(test)]
mod compute_changed_lines_tests {
    use super::*;

    fn write_temp(name: &str, content: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("kibitzer-hook-test-{}-{name}", std::process::id()));
        std::fs::write(&path, content).unwrap();
        path
    }

    #[test]
    fn locates_unique_new_string() {
        let path = write_temp("unique", "line1\nline2\ntarget line\nline4\n");
        let tool_input = ToolInput {
            file_path: None,
            old_string: None,
            new_string: Some("target line".to_string()),
            content: None,
            edits: None,
        };
        let ranges = compute_changed_lines(&tool_input, &path);
        std::fs::remove_file(&path).ok();
        assert_eq!(ranges, Some(vec![(3, 3)]));
    }

    #[test]
    fn unions_all_occurrences_when_new_string_is_ambiguous() {
        let path = write_temp("ambiguous", "dup line\nother\ndup line\n");
        let tool_input = ToolInput {
            file_path: None,
            old_string: None,
            new_string: Some("dup line".to_string()),
            content: None,
            edits: None,
        };
        let ranges = compute_changed_lines(&tool_input, &path);
        std::fs::remove_file(&path).ok();
        // Can't tell which occurrence is the real edit, so scope to both rather
        // than bailing to an unscoped whole-file check.
        assert_eq!(ranges, Some(vec![(1, 1), (3, 3)]));
    }

    #[test]
    fn duplicated_subtest_boilerplate_scopes_to_all_copies_not_whole_file() {
        // Mirrors the primitive-obsession false positive: identical setup lines
        // duplicated into several t.Run subtests make new_string non-unique, but
        // scoping to just those occurrences (rather than the whole file) should
        // still exclude an unrelated, pre-existing flaggable signature elsewhere.
        let content = "package main\n\
func unrelated(a, b string) {}\n\
func TestX(t *testing.T) {\n\
\tt.Run(\"a\", func(t *testing.T) {\n\
\t\tsvc := New(x)\n\
\t})\n\
\tt.Run(\"b\", func(t *testing.T) {\n\
\t\tsvc := New(x)\n\
\t})\n\
}\n";
        let path = write_temp("dup-boilerplate", content);
        let tool_input = ToolInput {
            file_path: None,
            old_string: None,
            new_string: Some("\t\tsvc := New(x)".to_string()),
            content: None,
            edits: None,
        };
        let ranges = compute_changed_lines(&tool_input, &path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(ranges, vec![(5, 5), (8, 8)]);
        assert!(
            !ranges
                .iter()
                .any(|&(start, end)| (start..=end).contains(&2))
        );
    }

    #[test]
    fn deletion_only_edit_scopes_to_empty_ranges_instead_of_unscoped() {
        // Regression for docs/go-primitive-obsession-false-positives.md's
        // "deletion-only edit flagged" entry: an Edit whose `new_string` is empty
        // (pure deletion, nothing added) must not fall back to `None` (unscoped —
        // which re-triggers a whole-file rescan and re-surfaces unrelated,
        // pre-existing findings) — it should scope to zero ranges instead.
        let path = write_temp(
            "deletion-only",
            "package main\nfunc stillHere(a, b string) {}\n",
        );
        let tool_input = ToolInput {
            file_path: None,
            old_string: Some("func deadCode(a, b string) {}\n".to_string()),
            new_string: Some(String::new()),
            content: None,
            edits: None,
        };
        let ranges = compute_changed_lines(&tool_input, &path);
        std::fs::remove_file(&path).ok();
        assert_eq!(ranges, Some(Vec::new()));
    }

    #[test]
    fn multi_edit_of_only_deletions_scopes_to_empty_ranges() {
        let path = write_temp("multi-deletion-only", "package main\n");
        let tool_input = ToolInput {
            file_path: None,
            old_string: None,
            new_string: None,
            content: None,
            edits: Some(vec![
                EditItem {
                    new_string: String::new(),
                    old_string: Some("removed one\n".to_string()),
                },
                EditItem {
                    new_string: String::new(),
                    old_string: Some("removed two\n".to_string()),
                },
            ]),
        };
        let ranges = compute_changed_lines(&tool_input, &path);
        std::fs::remove_file(&path).ok();
        assert_eq!(ranges, Some(Vec::new()));
    }

    #[test]
    fn write_tool_is_always_unscoped() {
        let path = write_temp("write", "whatever\n");
        let tool_input = ToolInput {
            file_path: None,
            old_string: None,
            new_string: None,
            content: Some("whatever\n".to_string()),
            edits: None,
        };
        let ranges = compute_changed_lines(&tool_input, &path);
        std::fs::remove_file(&path).ok();
        assert_eq!(ranges, None);
    }

    #[test]
    #[allow(non_snake_case)]
    fn removes_lines_should_BeTrue_When_AnyEditLosesLines() {
        let edit = |old: &str, new: &str| EditItem {
            new_string: new.to_string(),
            old_string: Some(old.to_string()),
        };
        let multi = |edits| ToolInput {
            edits: Some(edits),
            ..ToolInput::default()
        };
        assert!(removes_lines(&multi(vec![
            edit("a\nb\n", ""),
            edit("x\n", "y\n")
        ])));
        assert!(!removes_lines(&multi(vec![edit("x\n", "y\n")])));
        assert!(!removes_lines(&multi(vec![edit("x\n", "y\nz\n")])));
        let single = ToolInput {
            old_string: Some("a\nb\nc\n".to_string()),
            new_string: Some("a\n".to_string()),
            ..ToolInput::default()
        };
        assert!(removes_lines(&single));
        let write = ToolInput {
            content: Some(String::new()),
            ..ToolInput::default()
        };
        assert!(!removes_lines(&write));
    }
}
