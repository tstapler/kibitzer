//! `kibitzer status`: summarizes the hook-firing log (`hook_log.rs`) so you can see
//! whether the PostToolUse hook is actually running and which checks are firing,
//! without hand-parsing the raw JSONL.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use serde::Deserialize;

use crate::check::CheckResult;
use crate::hook_log::log_path;
use crate::inline_ignores::sanitize::{display_path, escape_path};

#[derive(Deserialize)]
struct HookLogEntry {
    timestamp_unix: u64,
    cwd: PathBuf,
    #[serde(default)]
    results: Vec<CheckResult>,
    blocked: bool,
}

/// A daemon note line `hook_log::note` wrote; not a hook firing.
#[derive(Deserialize)]
struct DegradeNote {
    #[allow(dead_code)]
    event: String,
}

#[derive(Default)]
struct CheckStats {
    fired: u64,
    failed: u64,
    blocked: u64,
}

/// Daemon notes still in force: a degrade clears itself once a hook reaches a usable runtime
/// directory, so what prints here is current, with its age.
fn print_current_notes(now: u64) {
    for (ts, kind, text) in crate::hook_log::current_notes() {
        let label = match kind {
            crate::hook_log::NoteKind::Degraded => "Hooks ran without the daemon",
            crate::hook_log::NoteKind::Fallback => "Runtime directory fallback",
        };
        println!(
            "\n{label} ({}): {}",
            format_age(now.saturating_sub(ts)),
            escape_path(&text)
        );
    }
}

fn format_age(secs_ago: u64) -> String {
    if secs_ago < 60 {
        format!("{secs_ago}s ago")
    } else if secs_ago < 3600 {
        format!("{}m ago", secs_ago / 60)
    } else if secs_ago < 86400 {
        format!("{}h ago", secs_ago / 3600)
    } else {
        format!("{}d ago", secs_ago / 86400)
    }
}

/// The resident architecture model: MCP query counter, disabled repos and, when the daemon
/// runs, its slots.
fn print_arch_status(now: u64) {
    let records = crate::arch_telemetry::read_queries(&crate::arch_telemetry::query_log_path());
    println!("{}", crate::arch_telemetry::render_queries(&records));
    for (repo, marker) in crate::arch_telemetry::Markers::default().all() {
        println!(
            "  disabled: {}: {} ({}), {}; clears on a kibitzer upgrade or kibitzer status --reset",
            display_path(&repo),
            marker.cause.describe(),
            format_age(now.saturating_sub(marker.timestamp_unix)),
            escape_path(&marker.detail)
        );
    }
    if records.is_empty() {
        return;
    }
    let Some(report) = crate::daemon::resident_report() else {
        println!("  resident slots: daemon not running (starts on the next query)");
        return;
    };
    println!(
        "  oracle: {} comparisons, {} divergences (since the daemon started)",
        report.oracle_runs, report.oracle_divergences
    );
    for slot in report.slots {
        println!(
            "  {}: {}, about {} MB{}{}",
            display_path(&slot.repo),
            slot.state,
            slot.approx_mb,
            slot.first_answer_ms
                .map_or_else(String::new, |ms| format!(", time to first answer {ms} ms")),
            slot.last_sweep
                .map_or_else(String::new, |(ms, walked)| format!(
                    ", last sweep {ms} ms ({})",
                    if walked { "walk" } else { "stat only" }
                ))
        );
    }
}

/// `kibitzer status --reset`: re-arms repos the resident model disabled.
pub fn reset_resident_disables() -> Result<ExitCode> {
    crate::arch_telemetry::Markers::default().clear()?;
    println!("architecture model: disable markers cleared");
    Ok(ExitCode::SUCCESS)
}

/// Reads `hook-log.jsonl` and prints a summary: total firings, time range, blocked
/// count, per-check pass/fail/blocked counts, and per-repo firing counts. Malformed
/// lines (e.g. from an older log format) are counted and skipped rather than failing
/// the whole report, matching `hook_log::record`'s best-effort philosophy.
pub fn run_status() -> Result<ExitCode> {
    let code = print_hook_status()?;
    println!();
    print_arch_status(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    );
    Ok(code)
}

fn print_hook_status() -> Result<ExitCode> {
    let path = log_path();
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(_) => {
            println!(
                "No hook log found at {} — the PostToolUse hook hasn't fired yet.",
                display_path(&path)
            );
            return Ok(ExitCode::SUCCESS);
        }
    };

    let mut total = 0u64;
    let mut blocked_total = 0u64;
    let mut unparsed = 0u64;
    let mut first_ts = u64::MAX;
    let mut last_ts = 0u64;
    let mut by_check: HashMap<String, CheckStats> = HashMap::new();
    let mut by_repo: HashMap<String, u64> = HashMap::new();

    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        if serde_json::from_str::<DegradeNote>(line).is_ok() {
            continue;
        }
        let entry: HookLogEntry = match serde_json::from_str(line) {
            Ok(entry) => entry,
            Err(_) => {
                unparsed += 1;
                continue;
            }
        };

        total += 1;
        first_ts = first_ts.min(entry.timestamp_unix);
        last_ts = last_ts.max(entry.timestamp_unix);
        if entry.blocked {
            blocked_total += 1;
        }
        *by_repo.entry(display_path(&entry.cwd)).or_default() += 1;

        for result in &entry.results {
            let stats = by_check.entry(escape_path(&result.check_name)).or_default();
            stats.fired += 1;
            if !result.passed {
                stats.failed += 1;
                if result.severity == crate::config::Severity::Blocking {
                    stats.blocked += 1;
                }
            }
        }
    }

    if total == 0 {
        println!(
            "Hook log at {} exists but has no parseable entries yet.",
            display_path(&path)
        );
        return Ok(ExitCode::SUCCESS);
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(last_ts);

    println!("kibitzer hook log: {}", display_path(&path));
    println!("{total} firings ({blocked_total} blocked, {unparsed} unparsed lines skipped)");
    println!(
        "first: {}, last: {}",
        format_age(now.saturating_sub(first_ts)),
        format_age(now.saturating_sub(last_ts))
    );

    println!("\nBy check:");
    let mut checks: Vec<_> = by_check.into_iter().collect();
    checks.sort_by_key(|(_, stats)| std::cmp::Reverse(stats.fired));
    for (name, stats) in checks {
        println!(
            "  {:<40} fired {:>5}  failed {:>5}  blocked {:>5}",
            name, stats.fired, stats.failed, stats.blocked
        );
    }

    println!("\nBy repo:");
    let mut repos: Vec<_> = by_repo.into_iter().collect();
    repos.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    for (repo, count) in repos {
        println!("  {count:>5}  {repo}");
    }

    print_current_notes(now);

    Ok(ExitCode::SUCCESS)
}
