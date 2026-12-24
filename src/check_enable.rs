//! `kibitzer check enable|disable <name>` (Task 1.8e): edits `.kibitzer/inspect.json` so an
//! opt-in Rust check can be turned on (or a default off) without hand-writing JSON.
//!
//! Evaluation order, each step a test: alias resolution, unknown name (exit 1), Planned or
//! Not-applicable refusal (exit 2), no-op checks, then the write.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::config::{known_check_names, nearest_name};
#[cfg(test)]
use crate::rust_parity::Label;
use crate::rust_parity::{
    Coverage, alias_of, coverage_for, find_checker_row, label_for, optin_snippet,
};

pub const EXIT_OK: u8 = 0;
pub const EXIT_UNKNOWN: u8 = 1;
pub const EXIT_REFUSED: u8 = 2;
pub const EXIT_UNREADABLE: u8 = 3;
pub const EXIT_WRITE_FAILED: u8 = 4;

const ALL_LANGUAGES_NOTE: &str =
    "this check is not Rust-specific: it also applies to other languages in this repo";
const MODEL_DISABLE_ROUTE: &str = "one name serves every language, so `check disable --rust` cannot do it; to turn it off for Rust alone add a scope entry such as \"!**/*.rs\" to the check in .kibitzer/inspect.json (a kibitzer:ignore comment does not apply to whole-repo checks), or run `kibitzer check disable <name>` (without --rust) to turn it off for every language (see docs/suppressing-checks.md)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Enable,
    Disable,
}

/// What a command decided: the new file text (when it changes), the lines to print, the exit code.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub new_text: Option<String>,
    pub lines: Vec<String>,
    pub code: u8,
}

impl Outcome {
    fn done(lines: Vec<String>, new_text: Option<String>) -> Self {
        Outcome {
            new_text,
            lines,
            code: EXIT_OK,
        }
    }

    fn fail(code: u8, line: String) -> Self {
        Outcome {
            new_text: None,
            lines: vec![line],
            code,
        }
    }
}

/// The Rust sibling a Go/Java-named check resolves to when it is registered.
fn rust_sibling(name: &str) -> Option<&'static str> {
    if let Some(sibling) = alias_of(name) {
        return Some(sibling);
    }
    let (_, row) = find_checker_row(name)?;
    row.rust_name
        .filter(|rn| find_checker_row(rn).is_some() && *rn != name)
}

pub(crate) fn is_model_level(name: &str) -> bool {
    crate::config::default_checks()
        .iter()
        .find(|c| c.name == name)
        .is_some_and(|c| c.architecture_checker.is_some())
        || crate::checker::lookup(name).is_none() && find_checker_row(name).is_some()
}

/// A whole-repo check whose one name also covers other languages; a `-rust` name does not.
pub(crate) fn is_shared_model_check(name: &str) -> bool {
    is_model_level(name) && !name.ends_with("-rust")
}

fn parse(text: Option<&str>) -> Result<Map<String, Value>, String> {
    let Some(text) = text else {
        return Ok(Map::new());
    };
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(_) => Err("the top level is not a JSON object".to_string()),
        Err(e) => Err(format!(
            "not plain JSON (line {}, column {}); kibitzer will not rewrite it: {e}",
            e.line(),
            e.column()
        )),
    }
}

fn render(map: &Map<String, Value>) -> String {
    let mut text = serde_json::to_string_pretty(&Value::Object(map.clone())).unwrap_or_default();
    text.push('\n');
    text
}

fn names_in(map: &Map<String, Value>, key: &str) -> Vec<String> {
    map.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn has_check(map: &Map<String, Value>, name: &str) -> bool {
    map.get("checks")
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|c| c["name"] == name))
}

/// Resolution shared by both actions: returns the name to act on or a terminal outcome.
fn resolve(
    name: &str,
    action: Action,
    rust: bool,
    lines: &mut Vec<String>,
) -> Result<String, Outcome> {
    let wants_sibling = action == Action::Enable || rust;
    let resolved = match rust_sibling(name) {
        Some(sibling) if wants_sibling => {
            lines.push(format!("interpreting as {sibling}"));
            sibling.to_string()
        }
        _ => name.to_string(),
    };
    let known = known_check_names();
    if !known.contains(&resolved) {
        let hint = nearest_name(&resolved, &known)
            .map(|n| format!("; did you mean \"{n}\"?"))
            .unwrap_or_default();
        return Err(Outcome::fail(
            EXIT_UNKNOWN,
            format!("unknown check \"{resolved}\"{hint}"),
        ));
    }
    Ok(resolved)
}

fn refusal(name: &str) -> Option<Outcome> {
    let label = label_for(name, &Default::default());
    let detail = match coverage_for(name) {
        Coverage::NotApplicable(reason) => format!(" (reason: {reason})"),
        Coverage::Planned { issue, .. } => format!(" (see {issue})"),
        _ => return None,
    };
    Some(Outcome::fail(
        EXIT_REFUSED,
        format!(
            "{name}: {}{detail}; there is nothing to enable or disable for Rust",
            label.as_str()
        ),
    ))
}

/// Pure core of `enable`/`disable`: `text` is the current file content (`None` when absent).
pub fn plan(action: Action, name: &str, rust: bool, text: Option<&str>) -> Outcome {
    let mut lines = Vec::new();
    let resolved = match resolve(name, action, rust, &mut lines) {
        Ok(r) => r,
        Err(out) => return out,
    };
    let mut map = match parse(text) {
        Ok(m) => m,
        Err(e) => {
            return Outcome::fail(
                EXIT_UNREADABLE,
                format!("cannot edit .kibitzer/inspect.json: {e}"),
            );
        }
    };
    if action == Action::Enable
        && let Some(out) = refusal(&resolved)
    {
        return out;
    }
    let outcome = match action {
        Action::Enable => enable(&resolved, &mut map, &mut lines),
        Action::Disable => disable(name, &resolved, rust, &mut map, &mut lines),
    };
    match outcome {
        Step::Refuse(out) => out,
        Step::NoOp => Outcome::done(lines, None),
        Step::Write => Outcome::done(lines, Some(render(&map))),
    }
}

enum Step {
    NoOp,
    Write,
    Refuse(Outcome),
}

fn enable(name: &str, map: &mut Map<String, Value>, lines: &mut Vec<String>) -> Step {
    let shared = is_shared_model_check(name);
    let disabled = names_in(map, "disabled");
    match coverage_for(name) {
        Coverage::OptIn if has_check(map, name) => {
            lines.push(format!("{name}: already enabled"));
            return Step::NoOp;
        }
        Coverage::OptIn => {
            let snippet = optin_snippet(name).and_then(|s| serde_json::from_str::<Value>(&s).ok());
            let entry = snippet
                .map(|s| s["checks"][0].clone())
                .unwrap_or(Value::Null);
            let checks = map.entry("checks").or_insert_with(|| json!([]));
            if let Some(arr) = checks.as_array_mut() {
                arr.push(entry);
            }
            lines.push(format!("{name}: enabled (added to \"checks\")"));
        }
        _ if disabled.iter().any(|d| d == name) => {
            if let Some(arr) = map.get_mut("disabled").and_then(Value::as_array_mut) {
                arr.retain(|d| d != name);
            }
            lines.push(format!("{name}: enabled (removed from \"disabled\")"));
        }
        _ => {
            lines.push(format!("{name}: already enabled by default"));
            if shared {
                lines.push(ALL_LANGUAGES_NOTE.to_string());
            }
            return Step::NoOp;
        }
    }
    if shared {
        lines.push(ALL_LANGUAGES_NOTE.to_string());
    }
    Step::Write
}

fn disable(
    typed: &str,
    name: &str,
    rust: bool,
    map: &mut Map<String, Value>,
    lines: &mut Vec<String>,
) -> Step {
    if rust && is_shared_model_check(name) {
        return Step::Refuse(Outcome::fail(
            EXIT_REFUSED,
            format!("{name}: {MODEL_DISABLE_ROUTE}"),
        ));
    }
    if coverage_for(name) == Coverage::OptIn
        && !crate::config::default_checks()
            .iter()
            .any(|c| c.name == name)
    {
        let Some(arr) = map.get_mut("checks").and_then(Value::as_array_mut) else {
            lines.push(format!("{name}: already off"));
            return Step::NoOp;
        };
        let before = arr.len();
        arr.retain(|c| c["name"] != name);
        if arr.len() == before {
            lines.push(format!("{name}: already off"));
            return Step::NoOp;
        }
        lines.push(format!("{name}: disabled (removed from \"checks\")"));
        return Step::Write;
    }
    let disabled = map.entry("disabled").or_insert_with(|| json!([]));
    let Some(arr) = disabled.as_array_mut() else {
        return Step::Refuse(Outcome::fail(
            EXIT_UNREADABLE,
            "\"disabled\" is not an array".to_string(),
        ));
    };
    if arr.iter().any(|d| d == name) {
        lines.push(format!("{name}: already disabled"));
        return Step::NoOp;
    }
    arr.push(Value::String(name.to_string()));
    lines.push(format!("{name}: disabled (added to \"disabled\")"));
    if !rust && let Some(sibling) = rust_sibling(typed) {
        lines.push(format!(
            "{sibling} is unaffected; pass --rust to disable it too"
        ));
    }
    Step::Write
}

/// The config file `enable`/`disable` edits under `cwd`: the nearest existing one, else a new
/// one beside `cwd`.
pub fn target_path(cwd: &Path) -> PathBuf {
    crate::config::locate_config_path(cwd)
}

/// Writes `text` over `path` via a same-directory temp file and `rename`, keeping the mode.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".inspect.json.tmp-{}", std::process::id()));
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.flush()?;
        f.sync_all()?;
        if let Ok(meta) = std::fs::metadata(path) {
            std::fs::set_permissions(&tmp, meta.permissions())?;
        }
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Runs the command against the file system; returns the exit code after printing.
pub fn run(action: Action, name: &str, rust: bool, dry_run: bool, cwd: &Path) -> u8 {
    let path = target_path(cwd);
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            println!("cannot read {}: {e}", path.display());
            return EXIT_UNREADABLE;
        }
    };
    let outcome = plan(action, name, rust, text.as_deref());
    for line in &outcome.lines {
        println!("{line}");
    }
    let Some(new_text) = outcome.new_text else {
        return outcome.code;
    };
    if dry_run {
        println!("dry run: would write {}:\n{new_text}", path.display());
        return EXIT_OK;
    }
    match write_atomic(&path, &new_text) {
        Ok(()) => {
            println!("wrote {}", path.display());
            EXIT_OK
        }
        Err(e) => {
            println!(
                "could not write {}: {e}; the original file is unchanged",
                path.display()
            );
            EXIT_WRITE_FAILED
        }
    }
}

/// The effective-config label for `name` after an edit, used by tests.
#[cfg(test)]
fn label_after(text: &str, name: &str) -> Label {
    let local: crate::config::Config = serde_json::from_str(text).unwrap();
    let state = crate::rust_parity::CheckState {
        in_config: local.checks.iter().any(|c| c.name == name),
        disabled: local.disabled.iter().any(|d| d == name),
        ..Default::default()
    };
    label_for(name, &state)
}

#[cfg(test)]
mod tests {
    #![allow(non_snake_case)]
    use super::*;

    fn text_of(o: &Outcome) -> &str {
        o.new_text.as_deref().expect("a write")
    }

    #[test]
    fn enable_should_CreateConfigWithSnippet_When_FileAbsent() {
        let o = plan(Action::Enable, "import-cycles", false, None);
        assert_eq!(o.code, EXIT_OK);
        assert_eq!(
            label_after(text_of(&o), "import-cycles"),
            Label::SupportedOptInEnabled
        );
    }

    #[test]
    fn enable_should_PreserveOtherKeysAndOrder_When_FileExists() {
        let src = "{\n  \"zeta\": 1,\n  \"checks\": [],\n  \"alpha\": {\"b\": 2}\n}\n";
        let o = plan(Action::Enable, "duplicate-code-fuzzy", false, Some(src));
        let out = text_of(&o);
        let (z, c, a) = (out.find("zeta"), out.find("checks"), out.find("alpha"));
        assert!(z < c && c < a, "{out}");
        assert!(out.contains("duplicate-code-fuzzy"));
    }

    #[test]
    fn enable_should_BeIdempotent_When_RunTwice() {
        let first = plan(Action::Enable, "import-cycles", false, None);
        let again = plan(
            Action::Enable,
            "import-cycles",
            false,
            Some(text_of(&first)),
        );
        assert_eq!(again.new_text, None);
        assert!(again.lines[0].contains("already enabled"));
        assert_eq!(again.code, EXIT_OK);
    }

    #[test]
    fn enable_should_SuggestNearest_When_NameIsUnknown() {
        let o = plan(Action::Enable, "import-cycels", false, None);
        assert_eq!(o.code, EXIT_UNKNOWN);
        assert!(
            o.lines[0].contains("did you mean \"import-cycles\""),
            "{:?}",
            o.lines
        );
        let far = plan(Action::Enable, "zzzzzzzz", false, None);
        assert!(far.code == EXIT_UNKNOWN && !far.lines[0].contains("did you mean"));
    }

    #[test]
    fn enable_should_RefuseWithLabel_When_CheckIsPlannedOrNotApplicable() {
        for (name, label) in [
            ("go-encapsulate-variable", Label::PlannedUnapproved),
            ("isp-fat-interface", Label::PlannedUnapproved),
            ("go-blank-imports", Label::NotApplicable),
        ] {
            let o = plan(Action::Enable, name, false, None);
            assert_eq!(o.code, EXIT_REFUSED, "{name}");
            assert!(
                o.lines[0].contains(label.as_str()) && !o.lines[0].contains("unknown"),
                "{:?}",
                o.lines
            );
        }
    }

    #[test]
    fn enable_should_NoOp_When_CheckIsDefaultOn() {
        let o = plan(Action::Enable, "rust-file-size", false, None);
        assert_eq!((o.code, o.new_text.is_none()), (EXIT_OK, true));
        assert!(o.lines[0].contains("already enabled by default"));
    }

    #[test]
    fn enable_should_NoteAllLanguages_When_CheckIsModelLevel() {
        let o = plan(Action::Enable, "import-cycles", false, None);
        assert!(
            o.lines.iter().any(|l| l == ALL_LANGUAGES_NOTE),
            "{:?}",
            o.lines
        );
        assert!(
            ALL_LANGUAGES_NOTE.contains("not Rust-specific")
                && !ALL_LANGUAGES_NOTE.contains("every language"),
            "{ALL_LANGUAGES_NOTE}"
        );
    }

    #[test]
    fn enable_should_RemoveFromDisabled_When_DefaultWasDisabled() {
        let o = plan(
            Action::Enable,
            "rust-file-size",
            false,
            Some("{\"disabled\": [\"rust-file-size\", \"other\"]}"),
        );
        let out = text_of(&o);
        assert!(
            !out.contains("rust-file-size") && out.contains("other"),
            "{out}"
        );
    }

    #[test]
    fn enable_should_Refuse_When_ConfigIsNotPlainJson() {
        for bad in ["\u{feff}{}", "{ // c\n}", "[]"] {
            let o = plan(Action::Enable, "import-cycles", false, Some(bad));
            assert_eq!(o.code, EXIT_UNREADABLE, "{bad:?}");
            assert_eq!(o.new_text, None);
        }
    }

    #[test]
    fn disable_should_AddToDisabledAndLeaveSibling_When_PlainName() {
        let o = plan(Action::Disable, "rust-file-size", false, None);
        assert!(text_of(&o).contains("\"disabled\""));
        let again = plan(Action::Disable, "rust-file-size", false, Some(text_of(&o)));
        assert_eq!(again.new_text, None);
        assert!(again.lines[0].contains("already disabled"));
    }

    #[test]
    fn disable_should_RemoveEntry_When_OptInCheckIsEnabled() {
        let on = plan(Action::Enable, "duplicate-code-fuzzy", false, None);
        let off = plan(
            Action::Disable,
            "duplicate-code-fuzzy",
            false,
            Some(text_of(&on)),
        );
        assert_eq!(
            label_after(text_of(&off), "duplicate-code-fuzzy"),
            Label::OptInOff
        );
        let none = plan(
            Action::Disable,
            "duplicate-code-fuzzy",
            false,
            Some(text_of(&off)),
        );
        assert_eq!(none.new_text, None);
    }

    #[test]
    fn disable_rust_should_Refuse_When_CheckIsModelLevel() {
        let o = plan(Action::Disable, "import-cycles", true, None);
        assert_eq!(o.code, EXIT_REFUSED);
        assert!(o.lines[0].contains("scope entry") && o.lines[0].contains("check disable"));
    }

    #[test]
    fn disable_rust_should_Work_When_ModelCheckIsRustOnly() {
        for name in [
            "parameter-object",
            "package-size-rust",
            "extract-superclass-rust",
        ] {
            let on = plan(Action::Enable, name, false, None);
            assert!(!on.lines.iter().any(|l| l == ALL_LANGUAGES_NOTE), "{name}");
            let off = plan(Action::Disable, name, true, Some(text_of(&on)));
            assert_eq!(off.code, EXIT_OK, "{name}: {:?}", off.lines);
            assert!(!text_of(&off).contains("-rust"), "{name}");
        }
    }

    #[test]
    fn enable_should_ResolveAliasBeforeUnknownAndNoOp_When_GoNameGiven() {
        // `go-encapsulate-variable` is Planned with no Rust sibling: the resolver returns the
        // name unchanged and the Planned refusal applies, never "unknown" or "already enabled".
        let o = plan(Action::Enable, "go-encapsulate-variable", false, None);
        assert_eq!(o.code, EXIT_REFUSED);
        assert!(!o.lines[0].contains("already enabled"), "{:?}", o.lines);
    }

    #[test]
    fn dry_run_and_write_should_LeaveOriginal_When_AtomicWriteFails() {
        let dir = crate::test_support::unique_temp_dir("kibitzer-enable");
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        let path = dir.join(".kibitzer/inspect.json");
        std::fs::write(&path, "{}\n").unwrap();
        assert_eq!(
            run(Action::Enable, "import-cycles", false, true, &dir),
            EXIT_OK
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n");
        assert_eq!(
            run(Action::Enable, "import-cycles", false, false, &dir),
            EXIT_OK
        );
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.contains("import-cycles"));
        assert_eq!(
            run(Action::Enable, "import-cycles", false, false, &dir),
            EXIT_OK
        );
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            after,
            "second run is byte-identical"
        );
        // A directory where the file should be makes the rename fail; the original stays.
        let blocked = dir.join("blocked");
        std::fs::create_dir_all(blocked.join("sub")).unwrap();
        assert!(write_atomic(&blocked, "x").is_err());
        assert!(blocked.join("sub").is_dir());
        std::fs::remove_dir_all(&dir).ok();
    }
}
