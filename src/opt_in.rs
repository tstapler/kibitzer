//! Registry-driven table of the opt-in checks `check enable|disable` can write an entry for.
//!
//! Nothing here is listed by hand: a name is an opt-in when it is registered, no default check
//! runs it, it is not a Rust check, and the Rust parity table does not serve it (a Rust sibling or
//! a Rust opt-in snippet). Its languages come from the `O` cells of `language_parity`, so a new
//! registered name is enableable the moment its family row says `O`.

use serde_json::{Value, json};

use crate::checker::Language;
use crate::config::{Check, NARROWED_DEFAULTS};
use crate::language_parity::{Column, FamilyRow, LANGUAGE_PARITY, LangParity, Reach, cell_code};
use crate::rust_parity::{Coverage, alias_of, coverage_for};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A per-file `Checker`; its entry names a `checker`.
    PerFile,
    /// A whole-repo check; its entry names an `architecture_checker` and runs on `batch`.
    Model,
}

#[derive(Debug, Clone)]
pub struct OptIn {
    pub name: String,
    pub kind: Kind,
    /// Columns whose family cell for this name is `O`.
    pub columns: Vec<Column>,
    own_globs: Vec<String>,
}

/// Scope narrower than the checker's own file globs (an independent labeler found test files
/// dominate its false positives, `docs/java-ignored-error-false-positives.md`).
const SCOPE_OVERRIDES: &[(&str, &[&str])] =
    &[("java-ignored-error", &["**/*.java", "!**/test/**"])];

pub fn column_globs(columns: &[Column]) -> Vec<String> {
    let mut globs: Vec<String> = Vec::new();
    for lang in columns.iter().flat_map(|c| c.languages()) {
        for ext in lang.extensions() {
            let glob = format!("**/*.{ext}");
            if !globs.contains(&glob) {
                globs.push(glob);
            }
        }
    }
    globs
}

pub fn column_for(lang: &str) -> Result<Column, String> {
    let language = Language::from_name(lang).ok_or_else(|| {
        format!("unknown language \"{lang}\"; valid: go, typescript, tsx, javascript, python, java, kotlin")
    })?;
    crate::language_parity::column_of(language).ok_or_else(|| {
        format!("{language:?} has no column in the language parity table (Rust has its own guard)")
    })
}

pub fn family(key: &str) -> Option<&'static FamilyRow> {
    LANGUAGE_PARITY.iter().find(|r| r.key == key)
}

/// The names a family's cell relies on, following a `SameAs` cell to the row it points at.
pub fn cell_names(row: &FamilyRow, column: Column) -> &'static [&'static str] {
    match row.cell(column) {
        LangParity::Supported {
            via: Reach::SameAs(key),
            ..
        } => family(key).map_or(&[], |t| cell_names(t, column)),
        LangParity::Supported { via, .. } => via.names(),
        _ => &[],
    }
}

/// Whether `name` appears in the parity table for `column` and no other column, so it can be
/// turned off per language even when its checker (`syntax-rules`) serves several.
pub fn listed_only_in(name: &str, column: Column) -> bool {
    let mut in_column = false;
    for row in LANGUAGE_PARITY {
        for c in Column::ALL {
            if cell_names(row, c).contains(&name) {
                if c != column {
                    return false;
                }
                in_column = true;
            }
        }
    }
    in_column
}

/// Columns where `name` is in a family cell that the registry says is opt-in (`O`).
pub fn opt_in_columns(name: &str, defaults: &[Check]) -> Vec<Column> {
    let mut columns = Vec::new();
    for row in LANGUAGE_PARITY {
        for column in Column::ALL {
            if cell_names(row, column).contains(&name)
                && cell_code(LANGUAGE_PARITY, row, column, defaults) == Ok('O')
                && !columns.contains(&column)
            {
                columns.push(column);
            }
        }
    }
    columns
}

fn runs_by_default(name: &str, defaults: &[Check]) -> bool {
    defaults.iter().any(|c| {
        c.name == name
            || c.checker.as_deref() == Some(name)
            || c.architecture_checker.as_deref() == Some(name)
    })
}

/// `Some` when `name` is a registered opt-in this table serves; everything else (defaults, Rust
/// names and aliases, names with a Rust opt-in snippet) keeps its existing path.
pub fn opt_in(name: &str) -> Option<OptIn> {
    let defaults = crate::config::default_checks();
    if runs_by_default(name, &defaults) && !NARROWED_DEFAULTS.contains(&name) {
        return None;
    }
    let (kind, language, own_globs) = if let Some(checker) = crate::checker::lookup(name) {
        let globs = checker.file_globs().iter().map(|g| g.to_string()).collect();
        (Kind::PerFile, checker.language(), globs)
    } else if crate::check::lookup_any_architecture_checker(name).is_some() {
        (Kind::Model, None, Vec::new())
    } else {
        return None;
    };
    if language == Some(Language::Rust) {
        return None;
    }
    // An alias row (a Java name served by a Rust sibling) still acts on itself when the
    // checker is bound to its own language; a language-agnostic alias (`remove-middle-man`)
    // and any name with a Rust row of its own keep the Rust path.
    let serves_itself = if alias_of(name).is_some() {
        language.is_some()
    } else {
        matches!(
            coverage_for(name),
            Coverage::NotApplicable(_) | Coverage::Unmapped
        )
    };
    if !serves_itself {
        return None;
    }
    Some(OptIn {
        name: name.to_string(),
        kind,
        columns: opt_in_columns(name, &defaults),
        own_globs,
    })
}

impl OptIn {
    /// The scope an entry for `columns` carries (all of this check's own when `None`).
    pub fn scope(&self, columns: Option<&[Column]>) -> Vec<String> {
        if let Some((_, scope)) = SCOPE_OVERRIDES.iter().find(|(n, _)| *n == self.name) {
            return scope.iter().map(|s| s.to_string()).collect();
        }
        match (self.kind, columns) {
            (Kind::PerFile, _) => self.own_globs.clone(),
            (Kind::Model, Some(columns)) => column_globs(columns),
            (Kind::Model, None) => column_globs(&self.columns),
        }
    }

    /// The `.kibitzer/inspect.json` `checks` entry that turns this check on.
    pub fn entry(&self, columns: Option<&[Column]>) -> Value {
        let scope = self.scope(columns);
        match self.kind {
            Kind::PerFile => json!({
                "name": self.name,
                "checker": self.name,
                "severity": "advisory",
                "scope": scope,
            }),
            Kind::Model if scope.is_empty() => json!({
                "name": self.name,
                "architecture_checker": self.name,
                "severity": "advisory",
                "triggers": ["batch"],
            }),
            Kind::Model => json!({
                "name": self.name,
                "architecture_checker": self.name,
                "severity": "advisory",
                "scope": scope,
                "triggers": ["batch"],
            }),
        }
    }
}

/// The entry for `name` when it is a registered opt-in (used by `explain`).
pub fn entry_for(name: &str) -> Option<Value> {
    opt_in(name).map(|o| o.entry(None))
}
