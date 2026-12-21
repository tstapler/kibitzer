//! The Rust coverage note on the hook path (Task 1.8g): printed once per session on the first
//! `.rs` edit, using a marker in the per-user cache dir so concurrent hooks race safely.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::check_result::CheckResult;
use crate::config::NotesMode;
use crate::rust_coverage::{DispatchRecord, Entry, is_rust_file, note_lines, resolve_notes};

pub const MARKER_PREFIX: &str = "rust-coverage-note-";
pub const WARNING_MARKER_PREFIX: &str = "config-warning-";
const MARKER_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const MAX_SESSION_ID_LEN: usize = 64;

/// A `session_id` is used in a file name, so only `[A-Za-z0-9_-]{1,64}` is accepted.
pub fn valid_session_id(id: &str) -> bool {
    (1..=MAX_SESSION_ID_LEN).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The single per-user kibitzer cache dir (global, not per repository).
// The once-per-session marker must outlive this process, so a delete-on-drop `ScratchDir`
// would defeat it; the fallback only applies when no cache dir resolves.
#[allow(clippy::disallowed_methods)]
pub fn marker_dir() -> PathBuf {
    crate::cache::default_cache_path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::temp_dir().join("kibitzer"))
}

/// Exclusive create: true only for the one caller that creates `name`; any failure is quiet.
fn claim(dir: &Path, name: &str) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(name))
        .is_ok()
}

fn sweep_old_markers(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with(MARKER_PREFIX) || name.starts_with(WARNING_MARKER_PREFIX)) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age > MARKER_MAX_AGE);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn warning_marker(session: &str, warning: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    warning.hash(&mut h);
    format!("{WARNING_MARKER_PREFIX}{session}-{:016x}", h.finish())
}

/// What the hook knows about one edit.
pub struct HookEdit<'a> {
    pub cwd: &'a Path,
    pub file_path: &'a Path,
    pub session_id: Option<&'a str>,
    pub results: &'a [CheckResult],
}

/// The text to add to the hook's output for this edit (config warnings and, on the first
/// `.rs` edit of the session, the coverage note), or `None` when there is nothing to say.
/// A payload without a valid `session_id` is quiet.
pub fn hook_note(edit: &HookEdit<'_>, dir: &Path) -> Option<String> {
    let session = edit.session_id.filter(|s| valid_session_id(s))?;
    let (config, repo_root, _) = crate::config::find_effective_config_with(None, edit.cwd).ok()?;
    sweep_old_markers(dir);

    let mut lines: Vec<String> = crate::config::unknown_name_warnings(&config)
        .into_iter()
        .filter(|w| claim(dir, &warning_marker(session, w)))
        .collect();

    let notes = resolve_notes(None, &config);
    if is_rust_file(edit.file_path)
        && notes != NotesMode::Off
        && claim(dir, &format!("{MARKER_PREFIX}{session}"))
    {
        let rel = edit
            .file_path
            .strip_prefix(&repo_root)
            .unwrap_or(edit.file_path)
            .to_string_lossy()
            .into_owned();
        let mut record = DispatchRecord::new(Entry::Hook);
        record.add_rust_file(&rel);
        for result in edit.results {
            if let Some(check) = config.checks.iter().find(|c| c.name == result.check_name) {
                record.dispatched(check, &rel, result);
            }
        }
        record.absorb_skip_caps(&rel);
        lines.extend(note_lines(&record, &config, notes));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

#[cfg(test)]
mod tests {
    #![allow(non_snake_case)]
    use super::*;
    use crate::config::Severity;
    use crate::test_support::TempRepo;

    fn marker_tmp(label: &str) -> crate::test_dir::TestDir {
        crate::test_support::unique_temp_dir(&format!("hook-note-{label}"))
    }

    fn passing(name: &str) -> CheckResult {
        CheckResult::passing(name, Severity::Advisory)
    }

    fn edit<'a>(
        repo: &'a TempRepo,
        rel: &str,
        session: Option<&'a str>,
        results: &'a [CheckResult],
    ) -> HookEdit<'a> {
        HookEdit {
            cwd: repo.root(),
            file_path: Box::leak(repo.root().join(rel).into_boxed_path()),
            session_id: session,
            results,
        }
    }

    fn rs_repo(label: &str) -> TempRepo {
        TempRepo::new(
            label,
            &[
                ("src/lib.rs", "pub fn f() {}\n"),
                ("main.go", "package main\n"),
                (".kibitzer/inspect.json", "{}"),
            ],
        )
    }

    #[test]
    fn hook_should_PrintSummaryOncePerSession_When_FirstRsEditAndSessionIdPresent() {
        let (repo, dir) = (rs_repo("once"), marker_tmp("once"));
        let results = [passing("rust-file-size")];
        let first = hook_note(&edit(&repo, "src/lib.rs", Some("sess-1"), &results), &dir).unwrap();
        assert!(first.starts_with(crate::rust_parity::NOTE_PREFIX) && !first.contains('\n'));
        assert!(
            !first.contains(crate::rust_parity::NOTE_ZERO_FINDINGS),
            "{first}"
        );
        assert!(first.contains(crate::rust_parity::NOTE_THIS_EDIT));
        assert_eq!(
            hook_note(&edit(&repo, "src/lib.rs", Some("sess-1"), &results), &dir),
            None
        );
        assert!(hook_note(&edit(&repo, "src/lib.rs", Some("sess-2"), &results), &dir).is_some());
    }

    #[test]
    fn hook_should_BeQuiet_When_SessionIdMissingInvalidOrMarkerUnwritable() {
        let (repo, dir) = (rs_repo("quiet"), marker_tmp("quiet"));
        let results = [passing("rust-file-size")];
        for bad in [
            None,
            Some(""),
            Some("../x"),
            Some("a b"),
            Some(&"x".repeat(65)[..]),
        ] {
            assert_eq!(
                hook_note(&edit(&repo, "src/lib.rs", bad, &results), &dir),
                None,
                "{bad:?}"
            );
        }
        std::fs::create_dir_all(&dir).unwrap();
        let blocker = dir.join("is-a-file");
        std::fs::write(&blocker, "x").unwrap();
        assert_eq!(
            hook_note(
                &edit(&repo, "src/lib.rs", Some("s"), &results),
                &blocker.join("nested")
            ),
            None
        );
    }

    #[test]
    fn hook_should_StayByteIdentical_When_EditIsNotRust() {
        let (repo, dir) = (rs_repo("go"), marker_tmp("go"));
        let results = [passing("duplicate-code")];
        assert_eq!(
            hook_note(&edit(&repo, "main.go", Some("s"), &results), &dir),
            None
        );
        assert!(!dir.join(format!("{MARKER_PREFIX}s")).exists());
    }

    #[test]
    fn hook_should_NotCreateMarker_When_NotesOff() {
        let dir = marker_tmp("off");
        let repo = TempRepo::new(
            "hook-off",
            &[
                ("src/lib.rs", "pub fn f() {}\n"),
                (".kibitzer/inspect.json", "{\"notes\": \"off\"}"),
            ],
        );
        let results = [passing("rust-file-size")];
        assert_eq!(
            hook_note(&edit(&repo, "src/lib.rs", Some("s"), &results), &dir),
            None
        );
        assert!(!dir.join(format!("{MARKER_PREFIX}s")).exists());
    }

    #[test]
    fn hook_should_PrintNoChecksRanOnceAndConsumeMarker_When_FirstRsEditSkipped() {
        let (repo, dir) = (rs_repo("n0"), marker_tmp("n0"));
        let first = hook_note(&edit(&repo, "src/lib.rs", Some("s"), &[]), &dir).unwrap();
        assert!(
            first.contains(crate::rust_parity::NOTE_NO_CHECKS_RAN),
            "{first}"
        );
        assert!(first.contains(crate::rust_parity::NOTE_THIS_EDIT));
        assert_eq!(
            hook_note(&edit(&repo, "src/lib.rs", Some("s"), &[]), &dir),
            None
        );
    }

    #[test]
    fn hook_should_LeaveExactlyOnePrinter_When_ConcurrentHooksRaceTheMarker() {
        let dir = marker_tmp("race");
        let wins: usize = std::thread::scope(|s| {
            (0..8)
                .map(|_| s.spawn(|| claim(&dir, &format!("{MARKER_PREFIX}race"))))
                .collect::<Vec<_>>()
                .into_iter()
                .map(|h| usize::from(h.join().unwrap()))
                .sum()
        });
        assert_eq!(wins, 1);
    }

    #[test]
    fn hook_should_DeleteOldMarkers_When_RunAfterSevenDays() {
        let (repo, dir) = (rs_repo("sweep"), marker_tmp("sweep"));
        std::fs::create_dir_all(&dir).unwrap();
        let old = dir.join(format!("{MARKER_PREFIX}old"));
        let other = dir.join("unrelated.json");
        for p in [&old, &other] {
            std::fs::write(p, "x").unwrap();
            let f = std::fs::File::options().write(true).open(p).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(8 * 24 * 3600))
                .unwrap();
        }
        let _ = hook_note(&edit(&repo, "src/lib.rs", Some("new"), &[]), &dir);
        assert!(!old.exists() && other.exists());
    }

    #[test]
    fn hook_should_WarnOncePerSessionPerName_When_ConfigNamesTypoedCheck() {
        let dir = marker_tmp("warn");
        let repo = TempRepo::new(
            "hook-warn",
            &[
                ("main.go", "package main\n"),
                (
                    ".kibitzer/inspect.json",
                    "{\"disabled\": [\"import-cycels\"]}",
                ),
            ],
        );
        let first = hook_note(&edit(&repo, "main.go", Some("w"), &[]), &dir).unwrap();
        assert!(first.starts_with("warning: ") && first.contains("did you mean \"import-cycles\""));
        assert_eq!(
            hook_note(&edit(&repo, "main.go", Some("w"), &[]), &dir),
            None
        );
        assert!(hook_note(&edit(&repo, "main.go", Some("w2"), &[]), &dir).is_some());
    }

    #[test]
    fn session_id_should_AcceptOnlySafeNames_When_Validated() {
        for ok in ["a", "A-b_9", &"x".repeat(64)] {
            assert!(valid_session_id(ok), "{ok}");
        }
        for bad in ["", "a/b", "a.b", "é", &"x".repeat(65)] {
            assert!(!valid_session_id(bad), "{bad}");
        }
    }
}
