use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::Ordering;

use anyhow::Result;

use crate::check::{
    CheckResult, DispatchTarget, run_architecture_check_with, run_check,
    run_checks_for_trigger_recorded, walk_and_collect_files,
};
use crate::config::{Check, NotesMode, Severity, find_effective_config_with};
use crate::inline_ignores::sanitize::{display_path, strip_unsafe_with_paths};
use crate::inline_ignores::{InlineIgnoreMode, batch_syntax_hint};
use crate::rust_coverage::{DispatchRecord, Entry, note_lines, resolve_notes};

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Blocking => "BLOCKING",
        Severity::Advisory => "advisory",
    }
}

/// Whether `result.findings` (when non-empty) contains any finding whose EFFECTIVE
/// severity — `severity_override.unwrap_or(result.severity)` — is `Blocking`. Falls back
/// to `result.severity` alone when `findings` is empty (every `CheckResult` source other
/// than `run_architecture_check`'s native checkers, which don't populate `findings` at
/// all). Mirrors `mcp.rs::architecture_assessment`'s per-finding severity resolution
/// (fixed in f1a45a9) for the `kibitzer check run` / `run_batch` CI path: without this, a
/// `component-deps`/`content-rules`/`naming-rules` check configured `"severity":
/// "blocking"` would fail the whole batch (and print `[BLOCKING]`) on a harmless
/// zero-match-component advisory (`ArchFinding.severity_override: Some(Severity::Advisory)`,
/// set unconditionally by `zero_match_advisory`) just because the enclosing `Check`'s
/// configured severity was blocking — the same conflation the MCP tool path had.
fn has_blocking_finding(result: &CheckResult) -> bool {
    if result.findings.is_empty() {
        result.severity == Severity::Blocking
    } else {
        result
            .findings
            .iter()
            .any(|f| f.severity_override.unwrap_or(result.severity) == Severity::Blocking)
    }
}

/// Renders the report lines for `result` against `file_display`, without printing them —
/// factored out so tests can assert on exact rendered output (including which severity
/// label a given finding got) by calling `run_batch_collect` directly, instead of having
/// to capture the process's real stdout. `run_batch` prints these lines via `println!`.
///
/// One line per `CheckResult` when it has no structured `findings` (shell-out checks,
/// native syntax-rules checks — same rendering as before this fix). When `findings` is
/// non-empty (architecture/declaration checkers), one line PER FINDING using that
/// finding's own effective severity, instead of a single line stamped with
/// `result.severity` for the whole check — see `has_blocking_finding` above for why.
fn report_lines(file: &Path, result: &CheckResult) -> Vec<String> {
    if result.passed {
        return Vec::new();
    }
    let file_display = file.display();
    let mut lines = if result.findings.is_empty() {
        vec![format!(
            "[{}] {} — {}: {}",
            severity_label(result.severity),
            file_display,
            result.check_name,
            result.describe()
        )]
    } else {
        finding_lines(&file_display.to_string(), result)
    };
    // Findings are another checker's text and may echo a hostile file name or ref label.
    let mut paths: Vec<&Path> = vec![file];
    paths.extend(result.findings.iter().filter_map(|f| f.file.as_deref()));
    for line in &mut lines {
        *line = strip_unsafe_with_paths(line, &paths);
    }
    lines
}

fn finding_lines(file_display: &str, result: &CheckResult) -> Vec<String> {
    result
        .findings
        .iter()
        .map(|finding| {
            let level = finding.severity_override.unwrap_or(result.severity);
            let location = match (&finding.file, finding.line) {
                (Some(file), Some(line)) => format!("{}:{}: ", display_path(file), line),
                (Some(file), None) => format!("{}: ", display_path(file)),
                (None, _) => String::new(),
            };
            format!(
                "[{}] {} — {}: {}{}",
                severity_label(level),
                file_display,
                result.check_name,
                location,
                finding.message
            )
        })
        .collect()
}

fn display_rel(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .into_owned()
}

/// Batch mode: run every check whose `triggers` includes `trigger` (or has no
/// triggers at all) against every file under `dir`, reporting all failures.
///
/// Checks are split by whether `command` references `{file}`: a check without it is
/// whole-repo-scoped (e.g. `lychee --config lychee.toml .`, `python3 scripts/doc_report.py`)
/// and must run exactly once per batch invocation, not once per matched file — otherwise an
/// N-file repo re-runs an already-whole-repo command N times (confirmed: ~22x, >90s, against
/// design-docs' ~22 markdown files).
///
/// `deny_blocking_suppression` also fails the run (exit 1) when any finding of a blocking
/// check was suppressed inline, so CI can refuse a `kibitzer:ignore` on a blocking check.
///
/// With `json`, prints one JSON object (`{"blocking": bool, "warnings": [..], "lines": [..]}`,
/// config warnings in `warnings` rather than `lines`) instead of text and leaves out the Rust
/// coverage note, which is prose for a terminal reader.
pub fn run_batch(
    dir: PathBuf,
    trigger: &str,
    mode: InlineIgnoreMode,
    deny_blocking_suppression: bool,
    config_override: Option<&Path>,
    notes: Option<NotesMode>,
    json: bool,
) -> Result<ExitCode> {
    let (any_blocking_failure, warnings, lines) = run_batch_core(
        &dir,
        trigger,
        mode,
        deny_blocking_suppression,
        config_override,
        notes,
        !json,
    )?;
    if json {
        let out = serde_json::json!({
            "blocking": any_blocking_failure,
            "warnings": warnings,
            "lines": lines,
        });
        println!("{out}");
    } else {
        for line in &warnings {
            println!("{line}");
        }
        for line in &lines {
            println!("{line}");
        }
    }
    if any_blocking_failure {
        Ok(ExitCode::from(1))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}

/// The actual batch/run logic behind `run_batch`, with printing deferred to the caller so
/// it can be exercised end to end in tests without capturing the process's real stdout:
/// returns whether any check hit a genuine blocking failure, plus every rendered report
/// line in print order (see `report_lines`).
#[cfg(test)]
pub(crate) fn run_batch_collect(
    dir: &Path,
    trigger: &str,
    mode: InlineIgnoreMode,
    deny_blocking_suppression: bool,
    config_override: Option<&Path>,
) -> Result<(bool, Vec<String>)> {
    run_batch_collect_noted(
        dir,
        trigger,
        mode,
        deny_blocking_suppression,
        config_override,
        None,
        true,
    )
}

/// [`run_batch_collect`] plus the Rust coverage notes (`notes` is the `--notes` flag; they are
/// left out when `include_coverage_note` is false, as for `--json`).
#[cfg(test)]
fn run_batch_collect_noted(
    dir: &Path,
    trigger: &str,
    mode: InlineIgnoreMode,
    deny_blocking_suppression: bool,
    config_override: Option<&Path>,
    notes_flag: Option<NotesMode>,
    include_coverage_note: bool,
) -> Result<(bool, Vec<String>)> {
    let (blocking, mut warnings, lines) = run_batch_core(
        dir,
        trigger,
        mode,
        deny_blocking_suppression,
        config_override,
        notes_flag,
        include_coverage_note,
    )?;
    warnings.extend(lines);
    Ok((blocking, warnings))
}

/// The batch run with config warnings kept apart from the report lines, so `--json` can emit
/// them in their own field.
fn run_batch_core(
    dir: &Path,
    trigger: &str,
    mode: InlineIgnoreMode,
    deny_blocking_suppression: bool,
    config_override: Option<&Path>,
    notes_flag: Option<NotesMode>,
    include_coverage_note: bool,
) -> Result<(bool, Vec<String>, Vec<String>)> {
    let (config, repo_root, _source) = find_effective_config_with(config_override, dir)?;
    let notes = resolve_notes(notes_flag, &config);
    let notes_config = config.clone();

    let arch_config = config.architecture.clone();
    let (file_checks, repo_checks): (Vec<Check>, Vec<Check>) =
        config.checks.into_iter().partition(Check::is_per_file);

    let mut any_blocking_failure = false;
    let warnings = crate::config::unknown_name_warnings(&notes_config);
    let mut lines: Vec<String> = Vec::new();
    // Only a native, anchored finding can be dismissed by a directive (as in the hook and MCP).
    let mut any_dismissible = false;

    let files = walk_and_collect_files(dir)?;
    let dup_index_session = crate::checkers::duplicate_cross_file_checker::BatchSession::begin();
    let mut record = DispatchRecord::new(Entry::Batch);
    for file in &files {
        record.add_rust_file(&display_rel(&repo_root, file));
    }
    // Loaded once for the whole batch (every repo-level check below, every file-level
    // check for every file) instead of once per (file, check) pair — `run_check`
    // otherwise reloads and reparses `registry.json` from disk on every single
    // dispatch, even for a repo with zero plugins installed.
    let registry = crate::plugin::Registry::load(&crate::plugin::default_registry_path());
    // Same rationale, and additionally: a malformed entry under
    // `accepted_findings::ACCEPTED_FINDINGS_DIR` must surface as one clean error here,
    // before any file's checks run, rather than failing nondeterministically mid-batch
    // depending on file-walk order.
    let run_ctx = crate::run_context::RunContext::for_batch(&repo_root, mode)?;

    for check in &repo_checks {
        if !check.triggers.is_empty() && !check.triggers.iter().any(|t| t == trigger) {
            continue;
        }
        let result = if check.architecture_checker.is_some() {
            run_architecture_check_with(check, &repo_root, &files, &arch_config, &run_ctx.inline)?
        } else {
            run_check(check, &repo_root, &repo_root, None, &registry, &run_ctx)?
        };
        record.dispatched_whole_repo(check, &result);
        if !result.passed && has_blocking_finding(&result) {
            any_blocking_failure = true;
        }
        any_dismissible |= !result.passed && result.inline.first_anchor().is_some();
        lines.extend(report_lines(&repo_root, &result));
    }

    // Dangling symlinks never reach `files`; hand them only to checks whose checker opts in.
    let inspecting: Vec<Check> = file_checks
        .iter()
        .filter(|c| {
            c.checker
                .as_deref()
                .is_some_and(crate::check::inspects_unreadable_paths)
        })
        .cloned()
        .collect();
    let dangling = if inspecting.is_empty() {
        Vec::new()
    } else {
        crate::check::dangling_claude_symlinks(dir)
    };
    let targets = files
        .iter()
        .map(|f| (f, &file_checks[..]))
        .chain(dangling.iter().map(|f| (f, &inspecting[..])));

    for (file, checks_for_file) in targets {
        let results = run_checks_for_trigger_recorded(
            checks_for_file,
            trigger,
            DispatchTarget {
                repo_root: &repo_root,
                file_path: file,
                changed_lines: None,
            },
            &registry,
            &run_ctx,
            &mut record,
        )?;
        // With ignores disabled nothing is ever dropped, so every rule would look unknown.
        let audit = if mode == InlineIgnoreMode::Disabled {
            Vec::new()
        } else {
            crate::inline_post_pass::run_audit(
                checks_for_file,
                file,
                &results,
                &run_ctx,
                &crate::check::raw_findings_for_check,
            )
        };
        for result in results.iter().chain(&audit) {
            if !result.passed && has_blocking_finding(result) {
                any_blocking_failure = true;
            }
            any_dismissible |= !result.passed && result.inline.first_anchor().is_some();
            lines.extend(report_lines(file, result));
        }
    }

    dup_index_session.finish()?;
    let notes_at_end = if include_coverage_note {
        note_lines(&record, &notes_config, notes)
    } else {
        Vec::new()
    };
    if any_dismissible {
        // Teaches the syntax where developers see findings; otherwise it is only in the docs.
        lines.push(batch_syntax_hint());
    }
    let counts = run_ctx.inline.counter.as_ref();
    lines.extend(counts.and_then(|counts| counts.footer()));
    let blocking_suppressed = counts.map_or(0, |c| c.blocking.load(Ordering::Relaxed));
    if deny_blocking_suppression && blocking_suppressed > 0 {
        any_blocking_failure = true;
        lines.push(format!(
            "[kibitzer] failing: {blocking_suppressed} blocking finding(s) suppressed inline and --deny-blocking-suppression is set"
        ));
    }
    lines.extend(notes_at_end);
    Ok((any_blocking_failure, warnings, lines))
}

#[cfg(test)]
mod tests {

    use crate::config::{Check, Severity};

    use super::run_batch_collect as run_batch_collect_unlocked;
    use super::run_batch_collect_noted;
    use crate::inline_ignores::InlineIgnoreMode;

    /// Plugin checks come from the `XDG_DATA_HOME` registry; hold the shared lock so a
    /// plugin test that repoints it cannot inject a stub-plugin finding into any run here.
    fn run_batch_collect(
        dir: &std::path::Path,
        trigger: &str,
        mode: InlineIgnoreMode,
        deny_blocking_suppression: bool,
        config_override: Option<&std::path::Path>,
    ) -> anyhow::Result<(bool, Vec<String>)> {
        let _guard = crate::plugin::XDG_DATA_HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        run_batch_collect_unlocked(
            dir,
            trigger,
            mode,
            deny_blocking_suppression,
            config_override,
        )
    }

    fn tmp_dir(name: &str) -> crate::test_dir::TestDir {
        crate::test_dir::TestDir::new(&format!("kibitzer-run-test-{name}-"))
    }

    /// Same fixture as `mcp.rs`'s `write_zero_match_only_component_deps_fixture` (the
    /// test that proved the `f1a45a9` fix for the MCP tool path): a `component-deps`
    /// check configured `"severity": "blocking"` whose only real output is a zero-match
    /// advisory for component "ghost" (its glob matches no import-graph node — there are
    /// no imports at all in this fixture). Deliberately not a git repo, for the same
    /// reason as the MCP fixture: `check_native_against_git_head_repo`'s "predates your
    /// edits" baseline downgrade only fires for a `Blocking` check with non-empty
    /// findings, and this fixture would otherwise satisfy that trigger for an unrelated
    /// reason, masking whether `severity_override` wiring (not the baseline downgrade) is
    /// what keeps this advisory.
    fn write_zero_match_only_component_deps_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join("pkg")).unwrap();
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();
        std::fs::write(dir.join("pkg/pkg.go"), "package pkg\n\nfunc F() {}\n").unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{
  "architecture": {
    "components": [{"name": "ghost", "paths": ["**/ghost", "**/ghost/**"]}]
  },
  "checks": [
    { "name": "component-deps", "architecture_checker": "component-deps", "severity": "blocking" }
  ]
}"#,
        )
        .unwrap();
    }

    /// Companion fixture with a GENUINE `component-deps` violation under the same
    /// `"severity": "blocking"` config, so the test using it proves the fix didn't
    /// accidentally make every architecture finding advisory.
    fn write_real_component_deps_violation_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join("svcs")).unwrap();
        std::fs::create_dir_all(dir.join("ext")).unwrap();
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();
        std::fs::write(
            dir.join("svcs/svcs.go"),
            "package svcs\n\nimport \"fixture/ext\"\n\nfunc Use() { ext.Do() }\n",
        )
        .unwrap();
        std::fs::write(dir.join("ext/ext.go"), "package ext\n\nfunc Do() {}\n").unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{
  "architecture": {
    "components": [
      {"name": "svcs", "paths": ["**/svcs", "**/svcs/**"]},
      {"name": "ext", "paths": ["**/ext", "**/ext/**"]}
    ],
    "dependency_rules": [{"component": "svcs", "may_depend_on": []}]
  },
  "checks": [
    { "name": "component-deps", "architecture_checker": "component-deps", "severity": "blocking" }
  ]
}"#,
        )
        .unwrap();
    }

    #[test]
    fn run_batch_config_override_applies_a_config_kept_outside_the_repo() {
        let dir = tmp_dir("config-override-repo");
        write_zero_match_only_component_deps_fixture(&dir);
        let external = tmp_dir("config-override-external").child("inspect.json");
        std::fs::rename(dir.join(".kibitzer/inspect.json"), &external).unwrap();

        let (_, without) =
            run_batch_collect(&dir, "manual", InlineIgnoreMode::Apply, false, None).unwrap();
        let (_, with) = run_batch_collect(
            &dir,
            "manual",
            InlineIgnoreMode::Apply,
            false,
            Some(&external),
        )
        .unwrap();

        std::fs::remove_dir_all(&dir).ok();
        std::fs::remove_dir_all(external.parent().unwrap()).ok();

        assert!(
            !without.iter().any(|l| l.contains("[component]")),
            "{without:#?}"
        );
        assert!(with.iter().any(|l| l.contains("[component]")), "{with:#?}");
    }

    /// The end-to-end regression test for the batch/CI path's counterpart to the
    /// `f1a45a9` MCP-tool fix: before this fix, `run_batch`/`run_batch_collect` derived
    /// `any_blocking_failure` and the `[BLOCKING]`/`[advisory]` print prefix from
    /// `result.severity` alone — the whole `Check`'s configured severity — so a
    /// `component-deps` check configured `"severity": "blocking"` whose only finding was
    /// a harmless zero-match-component advisory still failed the batch run and printed
    /// `[BLOCKING]`.
    #[test]
    fn run_batch_does_not_block_on_zero_match_advisory_under_blocking_severity_config() {
        let dir = tmp_dir("zero-match-under-blocking");
        write_zero_match_only_component_deps_fixture(&dir);

        let (any_blocking_failure, lines) =
            run_batch_collect(&dir, "manual", InlineIgnoreMode::Apply, false, None).unwrap();

        std::fs::remove_dir_all(&dir).ok();

        assert!(
            !any_blocking_failure,
            "zero-match advisory must not trip any_blocking_failure, lines:\n{lines:#?}"
        );
        let finding_line = lines
            .iter()
            .find(|l| l.contains("[component]"))
            .unwrap_or_else(|| {
                panic!("expected a [component] zero-match finding, got:\n{lines:#?}")
            });
        assert!(
            finding_line.starts_with("[advisory]"),
            "zero-match advisory rendered with the wrong prefix, expected `[advisory] ...`, got: {finding_line}"
        );
        assert!(
            !lines.iter().any(|l| l.starts_with("[BLOCKING]")),
            "expected no [BLOCKING] line anywhere in batch output, got:\n{lines:#?}"
        );
    }

    /// Regression guard alongside the test above: a check configured `"severity":
    /// "blocking"` against a fixture with a REAL violation (not a zero-match advisory)
    /// must still trip `any_blocking_failure` (batch exit 1) and print `[BLOCKING]` —
    /// `severity_override` only ever narrows a finding toward `Advisory`, it never
    /// suppresses a genuine violation's severity.
    #[test]
    fn run_batch_still_blocks_on_a_real_violation_under_the_same_config() {
        let dir = tmp_dir("real-violation-stays-blocking");
        write_real_component_deps_violation_fixture(&dir);

        let (any_blocking_failure, lines) =
            run_batch_collect(&dir, "manual", InlineIgnoreMode::Apply, false, None).unwrap();

        std::fs::remove_dir_all(&dir).ok();

        assert!(
            any_blocking_failure,
            "real component-deps violation must trip any_blocking_failure, lines:\n{lines:#?}"
        );
        let finding_line = lines
            .iter()
            .find(|l| l.contains("component-deps"))
            .unwrap_or_else(|| {
                panic!("expected a component-deps violation finding, got:\n{lines:#?}")
            });
        assert!(
            finding_line.starts_with("[BLOCKING]"),
            "real violation must still render [BLOCKING], got: {finding_line}"
        );
    }

    fn checker_check() -> Check {
        Check {
            name: "native".to_string(),
            command: None,
            checker: Some("primitive-obsession".to_string()),
            architecture_checker: None,
            severity: Severity::Advisory,
            scope: vec![],
            triggers: vec![],
            message: None,
            output_format: None,
            options: None,
        }
    }

    #[test]
    fn native_checker_check_is_per_file() {
        assert!(checker_check().is_per_file());
    }

    #[test]
    fn native_checker_check_partitions_into_file_checks() {
        let checks = vec![checker_check()];
        let (file_checks, repo_checks): (Vec<Check>, Vec<Check>) =
            checks.into_iter().partition(Check::is_per_file);
        assert_eq!(file_checks.len(), 1);
        assert!(repo_checks.is_empty());
    }

    #[test]
    #[allow(non_snake_case)]
    fn run_batch_should_AppendOneRustNote_When_RepoHasRsFileAndNotesNotOff() {
        let dir = tmp_dir("rust-note");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "pub fn ok() {}\n").unwrap();
        let run = |notes| {
            run_batch_collect_noted(
                &dir,
                "batch",
                InlineIgnoreMode::Apply,
                false,
                None,
                notes,
                true,
            )
            .unwrap()
            .1
        };
        let lines = run(None);
        let notes: Vec<_> = lines
            .iter()
            .filter(|l| l.starts_with("note: Rust: "))
            .collect();
        assert_eq!(notes.len(), 1, "{lines:?}");
        assert_eq!(lines.last(), notes.first().copied());
        assert!(run(Some(crate::config::NotesMode::Off)).is_empty());
        std::fs::remove_file(dir.join("src/lib.rs")).unwrap();
        std::fs::write(dir.join("main.go"), "package main\n").unwrap();
        assert!(run(None).iter().all(|l| !l.starts_with("note: Rust:")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    #[allow(non_snake_case)]
    fn check_enable_should_WriteConfigAndFire_When_OptInCheckEnabled() {
        let dir = tmp_dir("enable-fires");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let body = |n: &str, lit: &str| {
            format!(
                "pub fn {n}(conn: &Conn) -> Vec<Row> {{\n    let mut rows = Vec::new();\n    for id in conn.ids(\"{lit}\") {{\n        let row = conn.fetch(id, \"{lit}\");\n        rows.push(row);\n    }}\n    rows\n}}\n\n"
            )
        };
        let src = format!(
            "{}{}{}",
            body("a", "active"),
            body("b", "pending"),
            body("c", "closed")
        );
        std::fs::write(dir.join("src/lib.rs"), src).unwrap();
        let fires = |lines: &[String]| lines.iter().any(|l| l.contains("duplicate-code-fuzzy"));
        let before = run_batch_collect(&dir, "batch", InlineIgnoreMode::Apply, false, None)
            .unwrap()
            .1;
        assert!(!fires(&before), "{before:?}");
        let code = crate::check_enable::run(
            crate::check_enable::Action::Enable,
            "duplicate-code-fuzzy",
            false,
            None,
            false,
            &dir,
        );
        assert_eq!(code, 0);
        let after = run_batch_collect(&dir, "batch", InlineIgnoreMode::Apply, false, None)
            .unwrap()
            .1;
        assert!(fires(&after), "{after:?}");
        let note = after
            .iter()
            .find(|l| l.starts_with("note: Rust: "))
            .unwrap();
        assert!(
            note.contains(crate::rust_parity::GROUP_ENABLED_OPT_IN),
            "{note}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    #[allow(non_snake_case)]
    fn run_batch_should_WarnOnFindingsStream_When_ConfigNamesTypoedCheck() {
        let dir = tmp_dir("typo-warn");
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{"disabled": ["import-cycels"]}"#,
        )
        .unwrap();
        let lines = run_batch_collect(&dir, "batch", InlineIgnoreMode::Apply, false, None)
            .unwrap()
            .1;
        assert_eq!(
            lines.iter().filter(|l| l.starts_with("warning: ")).count(),
            1,
            "{lines:?}"
        );
        assert!(lines[0].contains("did you mean \"import-cycles\"?"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    #[allow(non_snake_case)]
    fn run_batch_should_OmitRustNote_When_CoverageNoteExcludedForJson() {
        let dir = tmp_dir("rust-note-json");
        std::fs::write(dir.join("lib.rs"), "pub fn one() -> i32 {\n    1\n}\n").unwrap();
        let run = |include| {
            run_batch_collect_noted(
                &dir,
                "batch",
                InlineIgnoreMode::Apply,
                false,
                None,
                None,
                include,
            )
            .unwrap()
            .1
        };
        assert!(run(true).iter().any(|l| l.starts_with("note: Rust: ")));
        assert!(run(false).iter().all(|l| !l.starts_with("note: Rust: ")));
        std::fs::remove_dir_all(&dir).ok();
    }
}
