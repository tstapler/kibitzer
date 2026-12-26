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
const GOD_CLASS: &str = "god-class";
const GOD_CLASS_GO_ENTRY: &str = r#"{"name":"god-class","architecture_checker":"god-class","severity":"advisory","triggers":["batch"]}"#;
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

/// Which languages a repo has source files for; only `god-class` (default entry scoped to
/// `**/*.rs`, Go arm opt-in) needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepoLangs {
    pub go: bool,
    pub rust: bool,
}

impl Default for RepoLangs {
    /// Unknown repo: behave as the Rust-default case (no Go files known).
    fn default() -> Self {
        RepoLangs {
            go: false,
            rust: true,
        }
    }
}

impl RepoLangs {
    fn detect(root: &Path) -> Self {
        let files = crate::check::walk_and_collect_files(root).unwrap_or_default();
        let has = |ext: &str| {
            files
                .iter()
                .any(|f| f.extension().is_some_and(|e| e == ext))
        };
        RepoLangs {
            go: has("go"),
            rust: has("rs"),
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

fn is_default_check(name: &str) -> bool {
    crate::config::default_checks()
        .iter()
        .any(|c| c.name == name)
}

fn refusal(name: &str) -> Option<Outcome> {
    let label = label_for(name, &Default::default());
    let detail = match coverage_for(name) {
        // An opt-in check for another language (`test-no-assertion-python`): `enable` only writes
        // Rust snippets, so point at the config entry instead of claiming there is nothing to do.
        Coverage::NotApplicable(_) if !is_default_check(name) => {
            return Some(Outcome::fail(
                EXIT_REFUSED,
                format!(
                    "{name}: opt-in check for another language, which `check enable` cannot write; add \
                     {{\"name\":\"{name}\",\"checker\":\"{name}\",\"severity\":\"advisory\"}} to \"checks\" in .kibitzer/inspect.json"
                ),
            ));
        }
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
#[cfg(test)]
pub fn plan(action: Action, name: &str, rust: bool, text: Option<&str>) -> Outcome {
    plan_in(action, name, rust, text, RepoLangs::default())
}

/// [`plan`] with the repo's languages, which decide what `god-class` enable/disable writes.
pub fn plan_in(
    action: Action,
    name: &str,
    rust: bool,
    text: Option<&str>,
    langs: RepoLangs,
) -> Outcome {
    if let Some(entry) = crate::config::java_opt_in_entry(name)
        && !(action == Action::Disable && rust)
    {
        return plan_java_opt_in(action, name, entry, text);
    }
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
        Action::Enable => enable(&resolved, &mut map, &mut lines, langs),
        Action::Disable => disable(name, &resolved, rust, &mut map, &mut lines, langs),
    };
    match outcome {
        Step::Refuse(out) => out,
        Step::NoOp => Outcome::done(lines, None),
        Step::Write => Outcome::done(lines, Some(render(&map))),
    }
}

/// `enable|disable` for an opt-in Java check: it acts on the Java check itself (never a Rust
/// sibling) by adding or removing its scoped `checks` entry.
fn plan_java_opt_in(action: Action, name: &str, entry: Value, text: Option<&str>) -> Outcome {
    let mut map = match parse(text) {
        Ok(m) => m,
        Err(e) => {
            return Outcome::fail(
                EXIT_UNREADABLE,
                format!("cannot edit .kibitzer/inspect.json: {e}"),
            );
        }
    };
    let mut lines = Vec::new();
    let changed = match action {
        Action::Enable if has_check(&map, name) => {
            lines.push(format!("{name}: already enabled"));
            false
        }
        Action::Enable => {
            remove_name(&mut map, "disabled", name);
            let Some(arr) = map
                .entry("checks")
                .or_insert_with(|| json!([]))
                .as_array_mut()
            else {
                return Outcome::fail(EXIT_UNREADABLE, "\"checks\" is not an array".to_string());
            };
            arr.push(entry);
            lines.push(format!("{name}: enabled (added to \"checks\")"));
            true
        }
        Action::Disable => {
            let removed = map
                .get_mut("checks")
                .and_then(Value::as_array_mut)
                .is_some_and(|arr| {
                    let before = arr.len();
                    arr.retain(|c| c["name"] != name);
                    arr.len() != before
                });
            lines.push(if removed {
                format!("{name}: disabled (removed from \"checks\")")
            } else {
                format!("{name}: already off")
            });
            removed
        }
    };
    Outcome::done(lines, changed.then(|| render(&map)))
}

enum Step {
    NoOp,
    Write,
    Refuse(Outcome),
}

fn enable(
    name: &str,
    map: &mut Map<String, Value>,
    lines: &mut Vec<String>,
    langs: RepoLangs,
) -> Step {
    if name == GOD_CLASS {
        return enable_god_class(map, lines, langs);
    }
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

/// `god-class` is on by default for Rust only; the Go arm is opt-in via an unscoped entry (an
/// entry replaces the scoped default by name, so it keeps Rust on too).
fn enable_god_class(
    map: &mut Map<String, Value>,
    lines: &mut Vec<String>,
    langs: RepoLangs,
) -> Step {
    let was_disabled = remove_name(map, "disabled", GOD_CLASS);
    let prefix = if was_disabled {
        "god-class: enabled (removed from \"disabled\")"
    } else {
        "god-class"
    };
    if has_check(map, GOD_CLASS) {
        if god_class_entry_is_inert(map) {
            lines.push(format!(
                "{prefix}: the explicit \"god-class\" entry has no \"architecture_checker\" (or \"command\"), so it is inert and reports nothing; add \"architecture_checker\": \"god-class\" to it"
            ));
        } else {
            lines.push(format!(
                "{prefix}: an explicit \"checks\" entry decides which languages report (Rust and Go when it has no scope)"
            ));
        }
        return if was_disabled {
            Step::Write
        } else {
            Step::NoOp
        };
    }
    if langs.go {
        let entry = serde_json::from_str(GOD_CLASS_GO_ENTRY).unwrap_or(Value::Null);
        let Some(arr) = map
            .entry("checks")
            .or_insert_with(|| json!([]))
            .as_array_mut()
        else {
            return Step::Refuse(Outcome::fail(
                EXIT_UNREADABLE,
                "\"checks\" is not an array".to_string(),
            ));
        };
        arr.push(entry);
        lines.push(format!(
            "{prefix}: the Rust arm is on by default; this repo has .go files, so added an unscoped \"checks\" entry to opt the Go arm in too"
        ));
        return Step::Write;
    }
    lines.push(format!(
        "{prefix}: the Rust arm is on by default; the Go arm is opt-in and this repo has no .go files, so nothing to add (to opt in anyway, add to \"checks\": {GOD_CLASS_GO_ENTRY})"
    ));
    if was_disabled {
        Step::Write
    } else {
        Step::NoOp
    }
}

/// True when every `god-class` entry has neither `architecture_checker` nor `command`, so the
/// entry replaces the default by name yet runs nothing.
fn god_class_entry_is_inert(map: &Map<String, Value>) -> bool {
    map.get("checks")
        .and_then(Value::as_array)
        .is_some_and(|a| {
            a.iter()
                .filter(|c| c["name"] == GOD_CLASS)
                .all(|c| c.get("architecture_checker").is_none() && c.get("command").is_none())
        })
}

/// Removes every `name` from the string array `key`; true when something was removed.
fn remove_name(map: &mut Map<String, Value>, key: &str, name: &str) -> bool {
    let Some(arr) = map.get_mut(key).and_then(Value::as_array_mut) else {
        return false;
    };
    let before = arr.len();
    arr.retain(|d| d != name);
    arr.len() != before
}

/// A local `god-class` entry survives `disabled` (entries overlay after defaults are dropped),
/// so disabling must remove it too; on a Go-only repo the Rust default has no files, so writing
/// `disabled` would be a silent no-op.
fn disable_god_class(
    map: &mut Map<String, Value>,
    lines: &mut Vec<String>,
    langs: RepoLangs,
) -> Step {
    let removed_entry = map
        .get_mut("checks")
        .and_then(Value::as_array_mut)
        .is_some_and(|arr| {
            let before = arr.len();
            arr.retain(|c| c["name"] != GOD_CLASS);
            arr.len() != before
        });
    if langs.go && !langs.rust {
        if removed_entry {
            lines.push("god-class: disabled (removed the explicit \"checks\" entry; the default entry is Rust-only and this repo has no .rs files)".to_string());
            return Step::Write;
        }
        lines.push("god-class: already off here: the default entry is Rust-only, this repo has no .rs files, and the Go arm is opt-in with no entry".to_string());
        return Step::NoOp;
    }
    let Some(disabled) = map
        .entry("disabled")
        .or_insert_with(|| json!([]))
        .as_array_mut()
    else {
        return Step::Refuse(Outcome::fail(
            EXIT_UNREADABLE,
            "\"disabled\" is not an array".to_string(),
        ));
    };
    let newly = !disabled.iter().any(|d| d == GOD_CLASS);
    if newly {
        disabled.push(Value::String(GOD_CLASS.to_string()));
    }
    match (newly, removed_entry) {
        (false, false) => {
            lines.push("god-class: already disabled".to_string());
            Step::NoOp
        }
        (true, false) => {
            lines.push("god-class: disabled (added to \"disabled\")".to_string());
            Step::Write
        }
        (_, true) => {
            lines.push("god-class: disabled (added to \"disabled\" and removed the explicit \"checks\" entry, which would otherwise keep it on)".to_string());
            Step::Write
        }
    }
}

fn disable(
    typed: &str,
    name: &str,
    rust: bool,
    map: &mut Map<String, Value>,
    lines: &mut Vec<String>,
    langs: RepoLangs,
) -> Step {
    if rust && is_shared_model_check(name) {
        return Step::Refuse(Outcome::fail(
            EXIT_REFUSED,
            format!("{name}: {MODEL_DISABLE_ROUTE}"),
        ));
    }
    if name == GOD_CLASS {
        return disable_god_class(map, lines, langs);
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

/// The repo directory a config file at `path` governs: the parent of its `.kibitzer`/`.claude`
/// directory, or `cwd` when the path has no such parent.
fn repo_root_of(path: &Path, cwd: &Path) -> PathBuf {
    path.parent()
        .filter(|d| {
            d.file_name()
                .is_some_and(|n| n == ".kibitzer" || n == ".claude")
        })
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| cwd.to_path_buf())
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
    let langs = if name == GOD_CLASS || rust_sibling(name) == Some(GOD_CLASS) {
        RepoLangs::detect(&repo_root_of(&path, cwd))
    } else {
        RepoLangs::default()
    };
    let outcome = plan_in(action, name, rust, text.as_deref(), langs);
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
    fn enable_should_AddScopedJavaEntry_When_CheckIsAnOptInJavaCheck() {
        for (name, scope) in crate::config::JAVA_OPT_IN {
            let o = plan(Action::Enable, name, false, None);
            assert_eq!(o.code, EXIT_OK, "{name}");
            assert!(
                o.lines.iter().all(|l| !l.contains("interpreting as")),
                "{name}"
            );
            let v: Value = serde_json::from_str(text_of(&o)).unwrap();
            assert_eq!(v["checks"][0]["name"], *name);
            assert_eq!(v["checks"][0]["checker"], *name);
            assert_eq!(v["checks"][0]["scope"], json!(scope));
            let again = plan(Action::Enable, name, false, Some(text_of(&o)));
            assert_eq!(again.new_text, None);
            assert!(again.lines[0].contains("already enabled"), "{name}");
            let off = plan(Action::Disable, name, false, Some(text_of(&o)));
            let v: Value = serde_json::from_str(text_of(&off)).unwrap();
            assert_eq!(v["checks"], json!([]), "{name}");
        }
    }

    #[test]
    fn enable_should_ExcludeTests_When_EnablingJavaIgnoredError() {
        let o = plan(Action::Enable, "java-ignored-error", false, None);
        let v: Value = serde_json::from_str(text_of(&o)).unwrap();
        assert_eq!(v["checks"][0]["scope"], json!(["**/*.java", "!**/test/**"]));
    }

    #[test]
    fn enable_should_RemoveFromDisabled_When_JavaCheckWasDisabled() {
        let o = plan(
            Action::Enable,
            "java-lost-exception-cause",
            false,
            Some(r#"{"disabled":["java-lost-exception-cause"]}"#),
        );
        let v: Value = serde_json::from_str(text_of(&o)).unwrap();
        assert_eq!(v["disabled"], json!([]));
        assert_eq!(v["checks"][0]["name"], "java-lost-exception-cause");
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
        let (name, label) = ("go-blank-imports", Label::NotApplicable);
        let o = plan(Action::Enable, name, false, None);
        assert_eq!(o.code, EXIT_REFUSED, "{name}");
        assert!(
            o.lines[0].contains(label.as_str()) && !o.lines[0].contains("unknown"),
            "{:?}",
            o.lines
        );
    }

    #[test]
    fn enable_should_PointAtConfigEntry_When_OptInCheckIsForAnotherLanguage() {
        let o = plan(Action::Enable, "test-no-assertion-python", false, None);
        assert_eq!(o.code, EXIT_REFUSED);
        assert!(
            o.lines[0].contains("\"checker\":\"test-no-assertion-python\"")
                && !o.lines[0].contains("Not applicable for Rust"),
            "{:?}",
            o.lines
        );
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
        // `go-blank-imports` is Not-applicable with no Rust sibling (no Planned check row
        // remains): the resolver returns the name unchanged and the refusal applies, never
        // "unknown" or "already enabled".
        let o = plan(Action::Enable, "go-blank-imports", false, None);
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

    const GO: RepoLangs = RepoLangs {
        go: true,
        rust: false,
    };
    const RUST: RepoLangs = RepoLangs {
        go: false,
        rust: true,
    };
    const MIXED: RepoLangs = RepoLangs {
        go: true,
        rust: true,
    };

    fn effective(text: Option<&str>) -> crate::config::Config {
        let local: crate::config::Config = text
            .map(|t| serde_json::from_str(t).unwrap())
            .unwrap_or_default();
        crate::config::overlay_defaults_for_test(local)
    }

    fn god_scope(cfg: &crate::config::Config) -> Option<Vec<String>> {
        cfg.checks
            .iter()
            .find(|c| c.name == "god-class")
            .map(|c| c.scope.clone())
    }

    #[test]
    fn enable_god_class_should_TellTheTruthAndWriteNothing_When_RepoIsRustOnly() {
        let o = plan_in(Action::Enable, "god-class", false, None, RUST);
        assert_eq!((o.code, o.new_text.is_none()), (EXIT_OK, true));
        let said = o.lines.join("\n");
        assert!(
            said.contains("Rust arm is on by default") && said.contains("Go arm is opt-in"),
            "{said}"
        );
        assert!(!said.contains("applies to other languages"), "{said}");
    }

    #[test]
    fn enable_god_class_should_WriteGoOptIn_When_RepoIsGoOnly() {
        let o = plan_in(Action::Enable, "god-class", false, None, GO);
        let text = text_of(&o);
        assert_eq!(god_scope(&effective(Some(text))), Some(vec![]));
        let v: Value = serde_json::from_str(text).unwrap();
        assert_eq!(v["checks"][0]["architecture_checker"], "god-class");
        assert_eq!(v["checks"][0]["triggers"], json!(["batch"]));
    }

    #[test]
    fn enable_god_class_should_KeepRustOn_When_RepoIsMixed() {
        let o = plan_in(Action::Enable, "god-class", false, None, MIXED);
        let cfg = effective(Some(text_of(&o)));
        let scope = god_scope(&cfg).expect("entry");
        assert!(
            scope.is_empty(),
            "an unscoped entry reaches .rs and .go: {scope:?}"
        );
    }

    #[test]
    fn enable_god_class_should_BeIdempotentAndKeepOtherEntries_When_RunTwice() {
        let src = "{\"checks\": [{\"name\": \"mine\", \"command\": \"true\"}]}";
        let first = plan_in(Action::Enable, "god-class", false, Some(src), GO);
        let again = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(text_of(&first)),
            GO,
        );
        assert_eq!((again.code, again.new_text.is_none()), (EXIT_OK, true));
        let v: Value = serde_json::from_str(text_of(&first)).unwrap();
        let names: Vec<&str> = v["checks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["mine", "god-class"]);
    }

    #[test]
    fn enable_god_class_should_ReenableAndOptInGo_When_RunAfterDisable() {
        let off = plan_in(Action::Disable, "god-class", false, None, MIXED);
        assert!(text_of(&off).contains("\"disabled\""));
        let on = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(text_of(&off)),
            MIXED,
        );
        let cfg = effective(Some(text_of(&on)));
        assert!(cfg.disabled.is_empty(), "{:?}", cfg.disabled);
        assert_eq!(god_scope(&cfg), Some(vec![]));
        let rust_back = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(text_of(&off)),
            RUST,
        );
        let cfg = effective(Some(text_of(&rust_back)));
        assert!(cfg.disabled.is_empty());
        assert_eq!(god_scope(&cfg), Some(vec!["**/*.rs".to_string()]));
    }

    #[test]
    fn disable_god_class_should_NotWriteANoOpDisabled_When_RepoIsGoOnly() {
        let o = plan_in(Action::Disable, "god-class", false, None, GO);
        assert_eq!((o.code, o.new_text.is_none()), (EXIT_OK, true));
        assert!(o.lines.join("\n").contains("already off"), "{:?}", o.lines);
    }

    #[test]
    fn disable_god_class_should_RemoveTheGoOptInEntry_When_RepoIsGoOnly() {
        let on = plan_in(Action::Enable, "god-class", false, None, GO);
        let off = plan_in(Action::Disable, "god-class", false, Some(text_of(&on)), GO);
        let cfg = effective(Some(text_of(&off)));
        assert_eq!(god_scope(&cfg), Some(vec!["**/*.rs".to_string()]));
        assert!(!text_of(&off).contains("\"disabled\""), "{}", text_of(&off));
    }

    #[test]
    fn disable_god_class_should_TurnItOffEverywhere_When_MixedRepoHasGoOptIn() {
        let on = plan_in(Action::Enable, "god-class", false, None, MIXED);
        let off = plan_in(
            Action::Disable,
            "god-class",
            false,
            Some(text_of(&on)),
            MIXED,
        );
        assert_eq!(god_scope(&effective(Some(text_of(&off)))), None);
    }

    #[test]
    fn disable_god_class_should_Disable_When_RepoIsRustOnly() {
        let o = plan_in(Action::Disable, "god-class", false, None, RUST);
        assert_eq!(god_scope(&effective(Some(text_of(&o)))), None);
        let again = plan_in(Action::Disable, "god-class", false, Some(text_of(&o)), RUST);
        assert_eq!(again.new_text, None);
    }

    #[test]
    fn enable_god_class_should_RefuseAndWriteNothing_When_ChecksIsNotAnArray() {
        let src = "{\"checks\":{\"a\":1}}";
        let o = plan_in(Action::Enable, "god-class", false, Some(src), GO);
        assert_eq!((o.code, o.new_text.is_none()), (EXIT_UNREADABLE, true));
        assert!(o.lines.join("\n").contains("\"checks\" is not an array"));
    }

    #[test]
    fn enable_god_class_should_SayInert_When_EntryLacksArchitectureChecker() {
        let src = "{\"checks\":[{\"name\":\"god-class\",\"severity\":\"advisory\"}]}";
        let o = plan_in(Action::Enable, "god-class", false, Some(src), RUST);
        assert_eq!((o.code, o.new_text.is_none()), (EXIT_OK, true));
        let said = o.lines.join("\n");
        assert!(
            said.contains("inert") && said.contains("\"architecture_checker\": \"god-class\""),
            "{said}"
        );
        let ok = "{\"checks\":[{\"name\":\"god-class\",\"architecture_checker\":\"god-class\"}]}";
        let o = plan_in(Action::Enable, "god-class", false, Some(ok), RUST);
        assert!(!o.lines.join("\n").contains("inert"));
    }

    #[test]
    fn enable_god_class_should_KeepEntryAndDropDisabled_When_BothPresent() {
        let src = "{\"disabled\":[\"god-class\"],\"checks\":[{\"name\":\"god-class\",\"architecture_checker\":\"god-class\"}]}";
        let o = plan_in(Action::Enable, "god-class", false, Some(src), GO);
        let said = o.lines.join("\n");
        assert!(
            said.contains("removed from \"disabled\"")
                && said.contains("explicit \"checks\" entry decides"),
            "{said}"
        );
        let v: Value = serde_json::from_str(text_of(&o)).unwrap();
        assert_eq!(v["disabled"], json!([]));
        assert_eq!(v["checks"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn repo_root_of_should_UnderstandBothConfigDirs_When_PathHasOne() {
        let cwd = Path::new("/cwd");
        for dir in [".kibitzer", ".claude"] {
            let p = PathBuf::from(format!("/r/{dir}/inspect.json"));
            assert_eq!(repo_root_of(&p, cwd), PathBuf::from("/r"), "{dir}");
        }
        assert_eq!(repo_root_of(Path::new("/r/other/inspect.json"), cwd), cwd);
    }
}
