//! `kibitzer check enable|disable <name>` (Task 1.8e): edits `.kibitzer/inspect.json` so an
//! opt-in Rust check can be turned on (or a default off) without hand-writing JSON.
//!
//! Evaluation order, each step a test: alias resolution, unknown name (exit 1), Planned or
//! Not-applicable refusal (exit 2), no-op checks, then the write.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::config::{known_check_names, nearest_name};
use crate::language_parity::{Column, LangParity, cell_code};
use crate::opt_in::{self, Kind, OptIn};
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
const GOD_CLASS_UNSCOPED_ENTRY: &str = r#"{"name":"god-class","architecture_checker":"god-class","severity":"advisory","triggers":["batch"]}"#;
const RUST_GLOB: &str = "**/*.rs";
/// The arms a bare `check enable god-class` opts in: the Go arm predates the language table, so
/// its entry stays unscoped. A language ported later needs `--lang`, never a bare enable.
const BARE_ARMS: &[Column] = &[Column::Go];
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

/// What `god-class` enable/disable needs to know: whether the repo has Rust files and which
/// opt-in arms (columns whose `god-class` cell is `O`) it has files for. Only `god-class`
/// (default entry scoped to `**/*.rs`, other arms opt-in) needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoLangs {
    pub arms: Vec<Column>,
    pub rust: bool,
    /// The arms came from `--lang`, not from scanning the repo for files.
    pub named: bool,
}

impl Default for RepoLangs {
    /// Unknown repo: behave as the Rust-default case (no arm files known).
    fn default() -> Self {
        RepoLangs {
            arms: Vec::new(),
            rust: true,
            named: false,
        }
    }
}

/// The opt-in arms of `god-class` from the language table.
fn god_class_arms() -> Vec<Column> {
    opt_in::opt_in_columns(GOD_CLASS, &crate::config::default_checks())
}

fn bare_arms() -> Vec<Column> {
    god_class_arms()
        .into_iter()
        .filter(|a| BARE_ARMS.contains(a))
        .collect()
}

fn arm_names(arms: &[Column]) -> String {
    arms.iter().map(|a| a.label()).collect::<Vec<_>>().join("/")
}

fn arm_exts(arms: &[Column]) -> String {
    arms.iter()
        .flat_map(|a| a.languages())
        .flat_map(|l| l.extensions())
        .map(|e| format!(".{e}"))
        .collect::<Vec<_>>()
        .join("/")
}

impl RepoLangs {
    fn detect(root: &Path) -> Self {
        let files = crate::check::walk_and_collect_files(root).unwrap_or_default();
        let has_any = |exts: &[&str]| {
            files
                .iter()
                .any(|f| f.extension().is_some_and(|e| exts.iter().any(|x| e == *x)))
        };
        RepoLangs {
            arms: bare_arms()
                .into_iter()
                .filter(|a| {
                    let exts: Vec<&str> = a
                        .languages()
                        .iter()
                        .flat_map(|l| l.extensions())
                        .copied()
                        .collect();
                    has_any(&exts)
                })
                .collect(),
            rust: has_any(&["rs"]),
            named: false,
        }
    }

    /// `--lang <arm>`: the user named the arm, so it counts as present.
    fn for_arm(column: Column) -> Self {
        RepoLangs {
            arms: vec![column],
            rust: true,
            named: true,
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
    if let Some(opt) = opt_in::opt_in(name)
        && !(action == Action::Disable && rust)
    {
        return plan_opt_in(action, &opt, None, text);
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

/// `enable|disable <family> --lang <language>`: acts on the names the family's cell for that
/// language relies on, and refuses a cell that is not built or not applicable.
pub fn plan_family(action: Action, key: &str, column: Column, text: Option<&str>) -> Outcome {
    let Some(row) = opt_in::family(key) else {
        return Outcome::fail(EXIT_UNKNOWN, format!("unknown check family \"{key}\""));
    };
    let label = column.label();
    let refuse = |why: String| Outcome::fail(EXIT_REFUSED, format!("{key} ({label}): {why}"));
    match row.cell(column) {
        LangParity::NotApplicable(reason) => {
            return refuse(format!(
                "not applicable ({reason}); there is nothing to enable or disable"
            ));
        }
        LangParity::Planned(issue) => {
            return refuse(format!("not built yet (see {issue})"));
        }
        LangParity::EvidenceGate { gate, .. } => {
            return refuse(format!(
                "not built yet; it needs evidence first (task {gate})"
            ));
        }
        LangParity::Supported { .. } => {}
    }
    let defaults = crate::config::default_checks();
    let code = match cell_code(
        crate::language_parity::LANGUAGE_PARITY,
        row,
        column,
        &defaults,
    ) {
        Ok(c) => c,
        Err(e) => return refuse(e),
    };
    let mut lines = Vec::new();
    let mut current = text.map(String::from);
    let mut exit = EXIT_OK;
    let (mut applied, mut blocked) = (Vec::new(), Vec::new());
    for name in opt_in::cell_names(row, column) {
        let out = family_step(action, name, column, code, current.as_deref());
        lines.extend(out.lines);
        exit = exit.max(out.code);
        if out.code != EXIT_OK {
            blocked.push(*name);
        } else if out.new_text.is_some() {
            applied.push(*name);
        }
        if let Some(t) = out.new_text {
            current = Some(t);
        }
        if out.code == EXIT_UNREADABLE {
            break;
        }
    }
    let changed = current.as_deref() != text;
    if changed && exit != EXIT_OK {
        lines.push(partial_refusal_line(&blocked, &applied));
    }
    Outcome {
        new_text: current.filter(|_| changed && exit == EXIT_OK),
        lines,
        code: exit,
    }
}

/// Family changes are atomic, so say which name blocked and which change was dropped.
fn partial_refusal_line(blocked: &[&str], applied: &[&str]) -> String {
    format!(
        "nothing written: {} could not be applied, so the change to {} was not written either",
        blocked.join(", "),
        applied.join(", ")
    )
}

fn family_step(
    action: Action,
    name: &str,
    column: Column,
    code: char,
    text: Option<&str>,
) -> Outcome {
    if let Some(opt) = opt_in::opt_in(name) {
        return plan_opt_in(action, &opt, Some(column), text);
    }
    if name == GOD_CLASS {
        return match action {
            Action::Enable => plan_in(action, name, false, text, RepoLangs::for_arm(column)),
            Action::Disable => disable_god_class_arm(column, text),
        };
    }
    if code == 'D' {
        return default_step(action, name, column, text);
    }
    if name == "feature-envy" && action == Action::Enable {
        // The bare name resolves to the Rust arm, so the only opt-in is an explicit entry.
        return Outcome::fail(
            EXIT_REFUSED,
            format!(
                "{name}: no `check enable` path for the {} arm (the bare name resolves to feature-envy-rust); add to \"checks\": {{\"name\":\"feature-envy\",\"architecture_checker\":\"feature-envy\",\"severity\":\"advisory\",\"scope\":{},\"triggers\":[\"batch\"]}}",
                column.label(),
                serde_json::to_string(&opt_in::column_globs(&[column])).unwrap_or_default()
            ),
        );
    }
    Outcome::fail(
        EXIT_REFUSED,
        format!(
            "{name}: one name serves several languages, so `--lang {}` cannot narrow it; use `kibitzer check {} {name}` without --lang",
            column.label().to_lowercase(),
            if action == Action::Enable {
                "enable"
            } else {
                "disable"
            },
        ),
    )
}

/// A default-on name reached through a family cell: it only goes in or out of `disabled`.
fn default_step(action: Action, name: &str, column: Column, text: Option<&str>) -> Outcome {
    let mut map = match parse(text) {
        Ok(m) => m,
        Err(e) => {
            return Outcome::fail(
                EXIT_UNREADABLE,
                format!("cannot edit .kibitzer/inspect.json: {e}"),
            );
        }
    };
    let serves_only_column = opt_in::listed_only_in(name, column)
        || crate::checker::lookup(name).is_some_and(|c| {
            let own = opt_in::column_globs(&[column]);
            c.language()
                .is_some_and(|l| column.languages().contains(&l))
                || (!c.file_globs().is_empty()
                    && c.file_globs().iter().all(|g| own.iter().any(|o| o == g)))
        });
    if action == Action::Enable {
        let was_disabled = remove_name(&mut map, "disabled", name);
        let line = if was_disabled {
            format!("{name}: enabled (removed from \"disabled\")")
        } else {
            format!("{name}: already enabled by default")
        };
        return Outcome::done(vec![line], was_disabled.then(|| render(&map)));
    }
    if !serves_only_column {
        let ext = column
            .languages()
            .first()
            .and_then(|l| l.extensions().first())
            .copied()
            .unwrap_or("*");
        return Outcome::fail(
            EXIT_REFUSED,
            format!(
                "{name}: one name serves every language, so it cannot be turned off for {} alone; add a scope entry such as \"!**/*.{ext}\" to the check in .kibitzer/inspect.json, or run `kibitzer check disable {name}` to turn it off for every language",
                column.label()
            ),
        );
    }
    let Some(arr) = map
        .entry("disabled")
        .or_insert_with(|| json!([]))
        .as_array_mut()
    else {
        return Outcome::fail(EXIT_UNREADABLE, "\"disabled\" is not an array".to_string());
    };
    if arr.iter().any(|d| d == name) {
        return Outcome::done(vec![format!("{name}: already disabled")], None);
    }
    arr.push(Value::String(name.to_string()));
    Outcome::done(
        vec![format!("{name}: disabled (added to \"disabled\")")],
        Some(render(&map)),
    )
}

/// `disable god-class --lang <arm>`: drops one arm and keeps Rust (and any other arm) on.
fn disable_god_class_arm(column: Column, text: Option<&str>) -> Outcome {
    let mut map = match parse(text) {
        Ok(m) => m,
        Err(e) => {
            return Outcome::fail(
                EXIT_UNREADABLE,
                format!("cannot edit .kibitzer/inspect.json: {e}"),
            );
        }
    };
    let label = column.label();
    let globs = opt_in::column_globs(&[column]);
    let others: Vec<Column> = god_class_arms()
        .into_iter()
        .filter(|a| *a != column)
        .collect();
    let wanted: Vec<String> = std::iter::once(RUST_GLOB.to_string())
        .chain(opt_in::column_globs(&others))
        .collect();
    let edited = match edit_scope(&mut map, GOD_CLASS, &globs, false) {
        ScopeEdit::Missing => {
            return Outcome::done(
                vec![format!(
                    "god-class: the {label} arm is already off (no explicit entry)"
                )],
                None,
            );
        }
        ScopeEdit::Unscoped => {
            if let Some(entry) = map
                .get_mut("checks")
                .and_then(Value::as_array_mut)
                .and_then(|a| a.iter_mut().find(|c| c["name"] == GOD_CLASS))
            {
                entry["scope"] = json!(wanted);
            }
            ScopeEdit::Changed
        }
        other => other,
    };
    let only_rust = map
        .get("checks")
        .and_then(Value::as_array)
        .and_then(|a| a.iter().find(|c| c["name"] == GOD_CLASS))
        .is_some_and(|c| names_in_value(&c["scope"]) == [RUST_GLOB]);
    if only_rust || edited == ScopeEdit::Emptied {
        remove_check(&mut map, GOD_CLASS);
    }
    let changed = edited != ScopeEdit::Unchanged;
    let line = if changed {
        format!("god-class: the {label} arm is off (Rust stays on by default)")
    } else {
        format!("god-class: the {label} arm is already off")
    };
    Outcome::done(vec![line], changed.then(|| render(&map)))
}

/// `enable|disable` for a registered opt-in check: it acts on the check itself (never a Rust
/// sibling) by adding or removing its scoped `checks` entry. `column` narrows a whole-repo
/// check to one language by editing the entry's scope.
fn plan_opt_in(action: Action, opt: &OptIn, column: Option<Column>, text: Option<&str>) -> Outcome {
    let name = opt.name.as_str();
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
    let narrow = column.filter(|_| opt.kind == Kind::Model);
    let changed = match (action, narrow) {
        (Action::Enable, Some(c)) if has_check(&map, name) => {
            let globs = opt_in::column_globs(&[c]);
            match edit_scope(&mut map, name, &globs, true) {
                ScopeEdit::Changed => {
                    lines.push(format!(
                        "{name}: enabled for {} (added to the entry's scope)",
                        c.label()
                    ));
                    true
                }
                ScopeEdit::Unscoped => {
                    lines.push(format!(
                        "{name}: already enabled (the entry has no scope, so it covers {})",
                        c.label()
                    ));
                    false
                }
                _ => {
                    lines.push(format!("{name}: already enabled for {}", c.label()));
                    false
                }
            }
        }
        (Action::Enable, _) if has_check(&map, name) => {
            lines.push(format!("{name}: already enabled"));
            false
        }
        (Action::Enable, _) => {
            let was_disabled = remove_name(&mut map, "disabled", name);
            let Some(arr) = map
                .entry("checks")
                .or_insert_with(|| json!([]))
                .as_array_mut()
            else {
                return Outcome::fail(EXIT_UNREADABLE, "\"checks\" is not an array".to_string());
            };
            let columns = narrow.map(|c| [c]);
            arr.push(opt.entry(columns.as_ref().map(|c| c.as_slice())));
            lines.push(format!("{name}: enabled (added to \"checks\")"));
            if was_disabled && crate::config::NARROWED_DEFAULTS.contains(&name) {
                lines.push(format!(
                    "{name}: this adds the full check; to get back only the default, delete the \"checks\" entry and leave the name out of \"disabled\""
                ));
            }
            true
        }
        (Action::Disable, Some(c)) if has_check(&map, name) => {
            let globs = opt_in::column_globs(&[c]);
            match edit_scope(&mut map, name, &globs, false) {
                ScopeEdit::Unscoped => {
                    return Outcome::fail(
                        EXIT_REFUSED,
                        format!(
                            "{name}: the \"checks\" entry has no scope, so it cannot be narrowed to drop {}; edit its scope or run `kibitzer check disable {name}`",
                            c.label()
                        ),
                    );
                }
                ScopeEdit::Emptied => {
                    remove_check(&mut map, name);
                    lines.push(format!("{name}: disabled (removed from \"checks\")"));
                    true
                }
                ScopeEdit::Changed => {
                    lines.push(format!(
                        "{name}: disabled for {} (removed from the entry's scope)",
                        c.label()
                    ));
                    true
                }
                _ => {
                    lines.push(format!("{name}: already off for {}", c.label()));
                    false
                }
            }
        }
        (Action::Disable, _) if crate::config::NARROWED_DEFAULTS.contains(&name) => {
            // A default still runs under this name, so removing the entry is not enough.
            let removed = remove_check(&mut map, name);
            let Some(arr) = map
                .entry("disabled")
                .or_insert_with(|| json!([]))
                .as_array_mut()
            else {
                return Outcome::fail(EXIT_UNREADABLE, "\"disabled\" is not an array".to_string());
            };
            let listed = arr.iter().any(|d| d == name);
            if !listed {
                arr.push(Value::String(name.to_string()));
            }
            let changed = removed || !listed;
            lines.push(if changed {
                format!("{name}: disabled (added to \"disabled\")")
            } else {
                format!("{name}: already disabled")
            });
            changed
        }
        (Action::Disable, _) => {
            let removed = remove_check(&mut map, name);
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

#[derive(Debug, PartialEq, Eq)]
enum ScopeEdit {
    Missing,
    /// The entry has no scope: it covers every language and cannot be narrowed.
    Unscoped,
    Unchanged,
    Changed,
    Emptied,
}

/// Adds or removes `globs` in the scope of the `name` entry.
fn edit_scope(map: &mut Map<String, Value>, name: &str, globs: &[String], add: bool) -> ScopeEdit {
    let Some(entry) = map
        .get_mut("checks")
        .and_then(Value::as_array_mut)
        .and_then(|a| a.iter_mut().find(|c| c["name"] == name))
    else {
        return ScopeEdit::Missing;
    };
    let mut scope = names_in_value(&entry["scope"]);
    if scope.is_empty() {
        return ScopeEdit::Unscoped;
    }
    let before = scope.clone();
    if add {
        for g in globs {
            if !scope.contains(g) {
                scope.push(g.clone());
            }
        }
    } else {
        scope.retain(|s| !globs.contains(s));
    }
    if scope == before {
        return ScopeEdit::Unchanged;
    }
    if scope.iter().all(|s| s.starts_with('!')) {
        return ScopeEdit::Emptied;
    }
    entry["scope"] = json!(scope);
    ScopeEdit::Changed
}

fn names_in_value(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// Removes every `checks` entry named `name`; true when something was removed.
fn remove_check(map: &mut Map<String, Value>, name: &str) -> bool {
    map.get_mut("checks")
        .and_then(Value::as_array_mut)
        .is_some_and(|arr| {
            let before = arr.len();
            arr.retain(|c| c["name"] != name);
            arr.len() != before
        })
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

/// `god-class` is on by default for Rust only; other arms are opt-in via an entry that replaces
/// the scoped default by name. With every arm selected the entry is unscoped (it reaches the
/// whole engine); otherwise it lists Rust plus the selected arms so a later port is not enabled.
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
    let all_arms = god_class_arms();
    let rust_and_arms = format!("Rust and {}", arm_names(&all_arms));
    if has_check(map, GOD_CLASS) {
        if langs.named
            && let Some(added) = widen_god_class_scope(map, &all_arms, &langs.arms)
        {
            lines.push(format!(
                "{prefix}: added {} to the explicit \"god-class\" entry's scope",
                added.join(", ")
            ));
            return Step::Write;
        }
        if god_class_entry_is_inert(map) {
            lines.push(format!(
                "{prefix}: the explicit \"god-class\" entry has no \"architecture_checker\" (or \"command\"), so it is inert and reports nothing; add \"architecture_checker\": \"god-class\" to it"
            ));
        } else if let Some(scope) = god_class_entry_scope(map) {
            lines.push(format!(
                "{prefix}: the explicit \"god-class\" entry's scope decides which languages report: {scope}"
            ));
        } else {
            lines.push(format!(
                "{prefix}: an explicit \"checks\" entry decides which languages report ({rust_and_arms} when it has no scope)"
            ));
        }
        return if was_disabled {
            Step::Write
        } else {
            Step::NoOp
        };
    }
    let arm = arm_names(&bare_arms());
    if !langs.arms.is_empty() {
        let scope = god_class_scope(&all_arms, &langs.arms);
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
        arr.push(serde_json::from_str(&god_class_entry(&scope)).unwrap_or(Value::Null));
        let selected = arm_names(&langs.arms);
        lines.push(if scope.is_empty() && langs.named {
            format!(
                "{prefix}: the Rust arm is on by default; --lang names the {selected} arm, so added an unscoped \"checks\" entry to opt it in whether or not the repo has {} files",
                arm_exts(&langs.arms)
            )
        } else if scope.is_empty() {
            format!(
                "{prefix}: the Rust arm is on by default; this repo has {} files, so added an unscoped \"checks\" entry to opt the {selected} arm in too",
                arm_exts(&langs.arms)
            )
        } else {
            format!(
                "{prefix}: the Rust arm is on by default; added a \"checks\" entry scoped to Rust and {selected} to opt the {selected} arm in too"
            )
        });
        return Step::Write;
    }
    lines.push(format!(
        "{prefix}: the Rust arm is on by default; the {arm} arm is opt-in and this repo has no {} files, so nothing to add (to opt in anyway, run `kibitzer check enable god-class --lang <lang>`, or add to \"checks\" an entry that reaches every ported arm: {GOD_CLASS_UNSCOPED_ENTRY})",
        arm_exts(&bare_arms())
    ));
    if was_disabled {
        Step::Write
    } else {
        Step::NoOp
    }
}

/// The first scoped `god-class` entry's globs, comma-joined.
fn god_class_entry_scope(map: &Map<String, Value>) -> Option<String> {
    let entry = map
        .get("checks")?
        .as_array()?
        .iter()
        .find(|c| c["name"] == GOD_CLASS && c["scope"].is_array())?;
    let globs: Vec<&str> = entry["scope"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    Some(globs.join(", "))
}

/// `--lang` after an earlier scoped `enable`: appends the selected arms' globs to the entry's
/// scope (dropping it once every arm is covered). `None` when no scoped entry lacks one.
fn widen_god_class_scope(
    map: &mut Map<String, Value>,
    all_arms: &[Column],
    selected: &[Column],
) -> Option<Vec<String>> {
    let wanted = opt_in::column_globs(selected);
    let every = opt_in::column_globs(all_arms);
    let entry = map
        .get_mut("checks")?
        .as_array_mut()?
        .iter_mut()
        .find(|c| c["name"] == GOD_CLASS && c["scope"].is_array())?;
    let scope = entry["scope"].as_array_mut()?;
    let missing: Vec<String> = wanted
        .into_iter()
        .filter(|g| !scope.iter().any(|v| v == g))
        .collect();
    if missing.is_empty() {
        return None;
    }
    scope.extend(missing.iter().map(|g| Value::String(g.clone())));
    if every.iter().all(|g| scope.iter().any(|v| v == g)) {
        entry.as_object_mut()?.remove("scope");
    }
    Some(missing)
}

/// Empty (unscoped) when `selected` covers every opt-in arm, else Rust plus the selected arms.
fn god_class_scope(all_arms: &[Column], selected: &[Column]) -> Vec<String> {
    if all_arms.iter().all(|a| selected.contains(a)) {
        return Vec::new();
    }
    let mut scope = vec![RUST_GLOB.to_string()];
    scope.extend(opt_in::column_globs(selected));
    scope
}

fn god_class_entry(scope: &[String]) -> String {
    if scope.is_empty() {
        return GOD_CLASS_UNSCOPED_ENTRY.to_string();
    }
    let scope = serde_json::to_string(scope).unwrap_or_default();
    format!(
        r#"{{"name":"god-class","architecture_checker":"god-class","severity":"advisory","scope":{scope},"triggers":["batch"]}}"#
    )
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
    if !langs.arms.is_empty() && !langs.rust {
        if removed_entry {
            lines.push("god-class: disabled (removed the explicit \"checks\" entry; the default entry is Rust-only and this repo has no .rs files)".to_string());
            return Step::Write;
        }
        lines.push(format!("god-class: already off here: the default entry is Rust-only, this repo has no .rs files, and the {} arm is opt-in with no entry", arm_names(&bare_arms())));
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

/// Picks the family, narrowed opt-in or by-name path; `Err` is a terminal refusal.
fn route(
    action: Action,
    name: &str,
    rust: bool,
    column: Option<Column>,
    text: Option<&str>,
    langs: RepoLangs,
) -> Result<Outcome, Outcome> {
    let Some(column) = column else {
        if opt_in::family(name).is_some() && !known_check_names().iter().any(|n| n == name) {
            return Err(Outcome::fail(
                EXIT_UNKNOWN,
                format!(
                    "\"{name}\" is a check family, not a check; pass --lang <language> to act on its checks"
                ),
            ));
        }
        return Ok(plan_in(action, name, rust, text, langs));
    };
    if opt_in::family(name).is_some() {
        return Ok(plan_family(action, name, column, text));
    }
    match opt_in::opt_in(name) {
        Some(opt) if opt.columns.contains(&column) => {
            Ok(plan_opt_in(action, &opt, Some(column), text))
        }
        Some(opt) => Err(Outcome::fail(
            EXIT_REFUSED,
            format!("{}: not an opt-in check for {}", opt.name, column.label()),
        )),
        None => Err(Outcome::fail(
            EXIT_UNKNOWN,
            format!(
                "--lang selects a language within a check family or an opt-in check; \"{name}\" is neither"
            ),
        )),
    }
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
pub fn run(
    action: Action,
    name: &str,
    rust: bool,
    lang: Option<&str>,
    dry_run: bool,
    cwd: &Path,
) -> u8 {
    let column = match lang.map(opt_in::column_for).transpose() {
        Ok(c) => c,
        Err(e) => {
            println!("{e}");
            return EXIT_UNKNOWN;
        }
    };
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
    let outcome =
        route(action, name, rust, column, text.as_deref(), langs).unwrap_or_else(|refusal| refusal);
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

    const JAVA_OPT_IN: &[(&str, &[&str])] = &[
        ("java-ignored-error", &["**/*.java", "!**/test/**"]),
        ("java-swallowed-interrupt", &["**/*.java"]),
        ("java-lost-exception-cause", &["**/*.java"]),
    ];

    fn text_of(o: &Outcome) -> &str {
        o.new_text.as_deref().expect("a write")
    }

    #[test]
    fn enable_should_AddScopedJavaEntry_When_CheckIsAnOptInJavaCheck() {
        for (name, scope) in JAVA_OPT_IN {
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
    fn enable_should_WriteScopedEntry_When_OptInCheckIsForAnotherLanguage() {
        let o = plan(Action::Enable, "test-no-assertion-python", false, None);
        assert_eq!(o.code, EXIT_OK, "{:?}", o.lines);
        let v: Value = serde_json::from_str(text_of(&o)).unwrap();
        assert_eq!(v["checks"][0]["checker"], "test-no-assertion-python");
        assert_eq!(v["checks"][0]["scope"], json!(["**/*.py"]));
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
            run(Action::Enable, "import-cycles", false, None, true, &dir),
            EXIT_OK
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n");
        assert_eq!(
            run(Action::Enable, "import-cycles", false, None, false, &dir),
            EXIT_OK
        );
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.contains("import-cycles"));
        assert_eq!(
            run(Action::Enable, "import-cycles", false, None, false, &dir),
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

    fn repo_langs(go: bool, rust: bool) -> RepoLangs {
        RepoLangs {
            arms: if go { vec![Column::Go] } else { vec![] },
            rust,
            named: false,
        }
    }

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
        let o = plan_in(
            Action::Enable,
            "god-class",
            false,
            None,
            repo_langs(false, true),
        );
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
        let o = plan_in(
            Action::Enable,
            "god-class",
            false,
            None,
            repo_langs(true, false),
        );
        let text = text_of(&o);
        assert_eq!(
            god_scope(&effective(Some(text))),
            Some(vec!["**/*.rs".to_string(), "**/*.go".to_string()]),
            "ported arms stay off: the entry names Rust and Go, not every language"
        );
        let v: Value = serde_json::from_str(text).unwrap();
        assert_eq!(v["checks"][0]["architecture_checker"], "god-class");
        assert_eq!(v["checks"][0]["triggers"], json!(["batch"]));
    }

    #[test]
    fn enable_god_class_should_KeepRustOn_When_RepoIsMixed() {
        let o = plan_in(
            Action::Enable,
            "god-class",
            false,
            None,
            repo_langs(true, true),
        );
        let cfg = effective(Some(text_of(&o)));
        let scope = god_scope(&cfg).expect("entry");
        assert_eq!(
            scope,
            ["**/*.rs", "**/*.go"],
            "reaches .rs and .go but not a ported arm"
        );
    }

    #[test]
    fn enable_god_class_should_BeIdempotentAndKeepOtherEntries_When_RunTwice() {
        let src = "{\"checks\": [{\"name\": \"mine\", \"command\": \"true\"}]}";
        let first = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(src),
            repo_langs(true, false),
        );
        let again = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(text_of(&first)),
            repo_langs(true, false),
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
        let off = plan_in(
            Action::Disable,
            "god-class",
            false,
            None,
            repo_langs(true, true),
        );
        assert!(text_of(&off).contains("\"disabled\""));
        let on = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(text_of(&off)),
            repo_langs(true, true),
        );
        let cfg = effective(Some(text_of(&on)));
        assert!(cfg.disabled.is_empty(), "{:?}", cfg.disabled);
        assert_eq!(
            god_scope(&cfg),
            Some(vec!["**/*.rs".to_string(), "**/*.go".to_string()])
        );
        let rust_back = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(text_of(&off)),
            repo_langs(false, true),
        );
        let cfg = effective(Some(text_of(&rust_back)));
        assert!(cfg.disabled.is_empty());
        assert_eq!(god_scope(&cfg), Some(vec!["**/*.rs".to_string()]));
    }

    #[test]
    fn disable_god_class_should_NotWriteANoOpDisabled_When_RepoIsGoOnly() {
        let o = plan_in(
            Action::Disable,
            "god-class",
            false,
            None,
            repo_langs(true, false),
        );
        assert_eq!((o.code, o.new_text.is_none()), (EXIT_OK, true));
        assert!(o.lines.join("\n").contains("already off"), "{:?}", o.lines);
    }

    #[test]
    fn disable_god_class_should_RemoveTheGoOptInEntry_When_RepoIsGoOnly() {
        let on = plan_in(
            Action::Enable,
            "god-class",
            false,
            None,
            repo_langs(true, false),
        );
        let off = plan_in(
            Action::Disable,
            "god-class",
            false,
            Some(text_of(&on)),
            repo_langs(true, false),
        );
        let cfg = effective(Some(text_of(&off)));
        assert_eq!(god_scope(&cfg), Some(vec!["**/*.rs".to_string()]));
        assert!(!text_of(&off).contains("\"disabled\""), "{}", text_of(&off));
    }

    #[test]
    fn disable_god_class_should_TurnItOffEverywhere_When_MixedRepoHasGoOptIn() {
        let on = plan_in(
            Action::Enable,
            "god-class",
            false,
            None,
            repo_langs(true, true),
        );
        let off = plan_in(
            Action::Disable,
            "god-class",
            false,
            Some(text_of(&on)),
            repo_langs(true, true),
        );
        assert_eq!(god_scope(&effective(Some(text_of(&off)))), None);
    }

    #[test]
    fn disable_god_class_should_Disable_When_RepoIsRustOnly() {
        let o = plan_in(
            Action::Disable,
            "god-class",
            false,
            None,
            repo_langs(false, true),
        );
        assert_eq!(god_scope(&effective(Some(text_of(&o)))), None);
        let again = plan_in(
            Action::Disable,
            "god-class",
            false,
            Some(text_of(&o)),
            repo_langs(false, true),
        );
        assert_eq!(again.new_text, None);
    }

    #[test]
    fn enable_god_class_should_RefuseAndWriteNothing_When_ChecksIsNotAnArray() {
        let src = "{\"checks\":{\"a\":1}}";
        let o = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(src),
            repo_langs(true, false),
        );
        assert_eq!((o.code, o.new_text.is_none()), (EXIT_UNREADABLE, true));
        assert!(o.lines.join("\n").contains("\"checks\" is not an array"));
    }

    #[test]
    fn enable_god_class_should_SayInert_When_EntryLacksArchitectureChecker() {
        let src = "{\"checks\":[{\"name\":\"god-class\",\"severity\":\"advisory\"}]}";
        let o = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(src),
            repo_langs(false, true),
        );
        assert_eq!((o.code, o.new_text.is_none()), (EXIT_OK, true));
        let said = o.lines.join("\n");
        assert!(
            said.contains("inert") && said.contains("\"architecture_checker\": \"god-class\""),
            "{said}"
        );
        let ok = "{\"checks\":[{\"name\":\"god-class\",\"architecture_checker\":\"god-class\"}]}";
        let o = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(ok),
            repo_langs(false, true),
        );
        assert!(!o.lines.join("\n").contains("inert"));
    }

    #[test]
    fn enable_god_class_should_WidenScopedEntry_When_SecondLangNamed() {
        let src = r#"{"checks":[{"name":"god-class","architecture_checker":"god-class","scope":["**/*.rs","**/*.java"]}]}"#;
        let kotlin = RepoLangs {
            arms: vec![Column::Kotlin],
            rust: true,
            named: true,
        };
        let o = plan_in(Action::Enable, "god-class", false, Some(src), kotlin);
        let v: Value = serde_json::from_str(text_of(&o)).unwrap();
        let scope: Vec<&str> = v["checks"][0]["scope"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(
            scope.contains(&"**/*.java") && scope.contains(&"**/*.kt"),
            "{scope:?}"
        );
        assert!(o.lines.join("\n").contains("**/*.kt"), "{:?}", o.lines);
    }

    #[test]
    fn enable_god_class_should_DropScope_When_WideningCoversEveryArm() {
        let all = god_class_arms();
        let (last, rest) = all.split_last().unwrap();
        let mut globs = vec![RUST_GLOB.to_string()];
        globs.extend(opt_in::column_globs(rest));
        let src = json!({"checks":[{"name":"god-class","architecture_checker":"god-class","scope":globs}]}).to_string();
        let langs = |arm: Column| RepoLangs {
            arms: vec![arm],
            rust: true,
            named: true,
        };
        let o = plan_in(Action::Enable, "god-class", false, Some(&src), langs(*last));
        let v: Value = serde_json::from_str(text_of(&o)).unwrap();
        assert!(v["checks"][0].get("scope").is_none(), "{v}");
        // Idempotent re-run on a still-scoped entry names the scope in force.
        let narrow = r#"{"checks":[{"name":"god-class","architecture_checker":"god-class","scope":["**/*.rs","**/*.java"]}]}"#;
        let again = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(narrow),
            langs(Column::Java),
        );
        let said = again.lines.join("\n");
        assert!(
            said.contains("**/*.rs, **/*.java") && !said.contains("when it has no scope"),
            "{said}"
        );
    }

    #[test]
    fn enable_feature_envy_should_NameTheExplicitEntry_When_LangHasNoEnablePath() {
        let out = plan_family(Action::Enable, "feature-envy", Column::Java, None);
        let msg = out.lines.join("\n");
        assert_eq!(out.code, EXIT_REFUSED, "{msg}");
        assert!(
            msg.contains(r#""architecture_checker":"feature-envy","severity":"advisory","scope":["**/*.java"],"triggers":["batch"]"#)
                && !msg.contains("without --lang"),
            "{msg}"
        );
        let start = msg
            .find("{\"name\":\"feature-envy\"")
            .expect("entry in hint");
        let entry = &msg[start..];
        let cfg = format!("{{\"checks\":[{entry}]}}");
        let parsed: crate::config::Config = serde_json::from_str(&cfg)
            .unwrap_or_else(|e| panic!("hint is not a valid entry: {e}: {cfg}"));
        assert_eq!(parsed.checks.len(), 1);
    }

    #[test]
    fn enable_god_class_should_KeepEntryAndDropDisabled_When_BothPresent() {
        let src = "{\"disabled\":[\"god-class\"],\"checks\":[{\"name\":\"god-class\",\"architecture_checker\":\"god-class\"}]}";
        let o = plan_in(
            Action::Enable,
            "god-class",
            false,
            Some(src),
            repo_langs(true, false),
        );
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

    #[test]
    fn opt_in_should_ServeOnlyOwnOptIns_When_NameIsDefaultOrRustOwned() {
        for name in [
            "syntax-rules-go",
            "go-ignored-error",
            "god-class",
            "import-cycles",
            "duplicate-code-fuzzy",
            "remove-middle-man",
            "rust-file-size",
            "sentinel-return-rust",
        ] {
            assert!(opt_in::opt_in(name).is_none(), "{name}");
        }
        for name in [
            "split-loop-go",
            "sentinel-return-python",
            "java-lost-exception-cause",
            "unreferenced-private-symbol",
            "ai-vocabulary-density",
        ] {
            assert!(opt_in::opt_in(name).is_some(), "{name}");
        }
    }

    #[test]
    fn enable_should_WriteLoadableEntryAndRoundTrip_When_AnyRegisteredOptInIsEnabled() {
        let mut served = 0;
        for name in crate::language_parity::registry_union() {
            let Some(opt) = opt_in::opt_in(&name) else {
                continue;
            };
            served += 1;
            let on = plan(Action::Enable, &name, false, None);
            assert_eq!(on.code, EXIT_OK, "{name}: {:?}", on.lines);
            let cfg: crate::config::Config = serde_json::from_str(text_of(&on)).unwrap();
            let entry = &cfg.checks[0];
            let engine = entry
                .checker
                .as_deref()
                .or(entry.architecture_checker.as_deref());
            assert_eq!(
                (entry.name.as_str(), engine),
                (name.as_str(), Some(name.as_str()))
            );
            assert_eq!(entry.scope.is_empty(), opt.scope(None).is_empty(), "{name}");
            let off = plan(Action::Disable, &name, false, Some(text_of(&on)));
            assert_eq!(
                serde_json::from_str::<Value>(text_of(&off)).unwrap()["checks"],
                json!([])
            );
        }
        assert!(served >= 15, "only {served} opt-ins served");
    }

    #[test]
    fn plan_family_should_RefuseWithCellStatus_When_CellIsNotBuilt() {
        let na = plan_family(Action::Enable, "sentinel-return", Column::Go, None);
        assert!(
            na.code == EXIT_REFUSED && na.lines[0].contains("not applicable"),
            "{:?}",
            na.lines
        );
        let planned = plan_family(Action::Enable, "pull-up-field", Column::TypeScript, None);
        assert!(
            planned.lines[0].contains("not built yet (see #298)"),
            "{:?}",
            planned.lines
        );
        let gate = plan_family(Action::Enable, "lcom", Column::Java, None);
        assert!(gate.lines[0].contains("evidence"), "{:?}", gate.lines);
        let unknown = plan_family(Action::Enable, "no-such-family", Column::Go, None);
        assert_eq!(unknown.code, EXIT_UNKNOWN);
    }

    #[test]
    fn plan_family_should_NarrowWholeRepoCheckPerLanguage_When_LangGiven() {
        let ts = plan_family(
            Action::Enable,
            "unreferenced-private-symbol",
            Column::TypeScript,
            None,
        );
        let go = plan_family(
            Action::Enable,
            "unreferenced-private-symbol",
            Column::Go,
            Some(text_of(&ts)),
        );
        let v: Value = serde_json::from_str(text_of(&go)).unwrap();
        let scope = v["checks"][0]["scope"].as_array().unwrap();
        assert!(
            scope.contains(&json!("**/*.ts")) && scope.contains(&json!("**/*.go")),
            "{scope:?}"
        );
        let off = plan_family(
            Action::Disable,
            "unreferenced-private-symbol",
            Column::TypeScript,
            Some(text_of(&go)),
        );
        let v: Value = serde_json::from_str(text_of(&off)).unwrap();
        assert_eq!(v["checks"][0]["scope"], json!(["**/*.go"]));
        let gone = plan_family(
            Action::Disable,
            "unreferenced-private-symbol",
            Column::Go,
            Some(text_of(&off)),
        );
        let v: Value = serde_json::from_str(text_of(&gone)).unwrap();
        assert_eq!(v["checks"], json!([]));
    }

    #[test]
    fn god_class_scope_should_ListRustAndSelectedArms_When_AnArmIsNotSelected() {
        assert!(god_class_scope(&[Column::Go], &[Column::Go]).is_empty());
        assert_eq!(
            god_class_scope(&[Column::Go, Column::Python], &[Column::Go]),
            vec!["**/*.rs".to_string(), "**/*.go".to_string()]
        );
        let entry = god_class_entry(&["**/*.rs".to_string(), "**/*.go".to_string()]);
        let v: Value = serde_json::from_str(&entry).unwrap();
        assert_eq!(v["scope"], json!(["**/*.rs", "**/*.go"]));
    }

    #[test]
    fn plan_family_should_NotClaimGoFiles_When_GodClassArmIsNamedByLang() {
        let out = plan_family(Action::Enable, "god-class", Column::Go, None);
        let msg = out.lines.join("\n");
        assert!(
            msg.contains("scoped to Rust and Go") && !msg.contains("this repo has"),
            "{msg}"
        );
        assert!(out.new_text.is_some());
    }

    #[test]
    fn plan_family_should_DisableLanguageSpecificName_When_LangMatchesItsSibling() {
        for (key, name) in [
            ("syntax-rules", "syntax-rules-go"),
            ("type-switch", "go-type-switch-clustering"),
        ] {
            let out = plan_family(Action::Disable, key, Column::Go, None);
            assert_eq!(out.code, EXIT_OK, "{key}: {:?}", out.lines);
            let v: Value = serde_json::from_str(text_of(&out)).unwrap();
            assert!(v["disabled"].as_array().unwrap().contains(&json!(name)));
        }
    }

    #[test]
    fn plan_family_should_RefuseDuplicateCode_When_NoLanguageSpecificSiblingExists() {
        let out = plan_family(Action::Disable, "duplicate-code", Column::Go, None);
        assert_eq!(out.code, EXIT_REFUSED);
        assert!(out.new_text.is_none());
        assert!(out.lines[0].contains("one name serves every language"));
    }

    #[test]
    fn listed_only_in_should_BeFalse_When_NameIsInSeveralColumns() {
        assert!(opt_in::listed_only_in("syntax-rules-go", Column::Go));
        assert!(!opt_in::listed_only_in("syntax-rules-go", Column::Python));
        assert!(!opt_in::listed_only_in("duplicate-code", Column::Go));
    }

    #[test]
    fn partial_refusal_line_should_NameBothHalves_When_OneNameIsRefused() {
        assert_eq!(
            partial_refusal_line(&["b"], &["a"]),
            "nothing written: b could not be applied, so the change to a was not written either"
        );
    }
}
