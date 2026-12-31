//! Language parity guard (ADR-002 of `project_plans/non-rust-parity-extraction`): every check
//! family is classified per column language (Go, TypeScript with TSX, JavaScript, Python, Java,
//! Kotlin) as `Supported`, `NotApplicable`, `Planned` or `EvidenceGate`, and tests prove the
//! claims against the live registry and the `LanguageCapabilities` table. Rust keeps its own
//! by-name guard in `rust_parity.rs`; Bash is exempted by name (open question Q3).
//!
//! Rows are plain data (names, capability flags, reasons) so a later rule-language description
//! can serialise them. D/O (default or opt-in) is never stored: it is derived from
//! `config::default_checks()` so it cannot drift from the registry.

use std::collections::BTreeSet;

use crate::checker::Language;
use crate::config::Check;
use crate::glob::matches_scope;
use crate::language_caps::LanguageCapabilities;

mod exempt;
pub mod list;
mod table;
pub use exempt::{EXEMPT, RUST_ROWED};
pub use table::{GAP_NOTES, LANGUAGE_PARITY};

/// Bumped on every change to the table; `docs/language-parity.md` is generated from it.
pub const TABLE_LAST_VERIFIED: &str = "2026-12-27";

/// The umbrella issue every `Planned` cell cites until Task T5.4 splits them per epic.
pub const UMBRELLA_ISSUE: &str = "#298";

/// The six gap-table columns. TypeScript and TSX share one column (each registers its own names).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    Go,
    TypeScript,
    JavaScript,
    Python,
    Java,
    Kotlin,
}

impl Column {
    pub const ALL: [Column; 6] = [
        Column::Go,
        Column::TypeScript,
        Column::JavaScript,
        Column::Python,
        Column::Java,
        Column::Kotlin,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Column::Go => "Go",
            Column::TypeScript => "TypeScript",
            Column::JavaScript => "JavaScript",
            Column::Python => "Python",
            Column::Java => "Java",
            Column::Kotlin => "Kotlin",
        }
    }

    pub fn languages(self) -> &'static [Language] {
        match self {
            Column::Go => &[Language::Go],
            Column::TypeScript => &[Language::TypeScript, Language::Tsx],
            Column::JavaScript => &[Language::JavaScript],
            Column::Python => &[Language::Python],
            Column::Java => &[Language::Java],
            Column::Kotlin => &[Language::Kotlin],
        }
    }

    fn index(self) -> usize {
        Column::ALL.iter().position(|c| *c == self).unwrap_or(0)
    }
}

/// Exhaustive on `Language`: a new variant fails to compile until it has a column or is
/// explicitly outside the gap table (Rust has its own guard, Bash is exempted by name).
pub fn column_of(language: Language) -> Option<Column> {
    match language {
        Language::Go => Some(Column::Go),
        Language::TypeScript | Language::Tsx => Some(Column::TypeScript),
        Language::JavaScript => Some(Column::JavaScript),
        Language::Python => Some(Column::Python),
        Language::Java => Some(Column::Java),
        Language::Kotlin => Some(Column::Kotlin),
        Language::Rust | Language::Bash => None,
    }
}

/// An extractor datum a shared model check needs (a field of `LanguageCapabilities`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Symbols,
    Params,
    StructFieldTypes,
    FieldAccesses,
    CallGraph,
    /// Call edges kept in the model, with or without a default consumer.
    CallEdges,
    TypeRelations,
    ImportGraph,
    /// `is_constant_return` is computed, not hard-wired false.
    ConstantReturns,
    /// Methods survive the model's exported-only prune. Not an extractor flag: TS/JS class
    /// methods are never `exported` (`js_ts_is_exported` needs an `export_statement` parent), so
    /// `push-down-method` and `collapse-hierarchy` never see them (one-file fixtures, 2026-12-26).
    ExportedMethods,
}

impl Cap {
    pub fn holds(self, language: Language, caps: LanguageCapabilities) -> bool {
        match self {
            Cap::ExportedMethods => language == Language::Go,
            Cap::Symbols => caps.symbols,
            Cap::Params => caps.params,
            Cap::StructFieldTypes => caps.struct_field_types,
            Cap::FieldAccesses => caps.field_accesses,
            Cap::CallGraph => caps.call_graph,
            Cap::CallEdges => caps.call_edges,
            Cap::TypeRelations => caps.type_relations,
            Cap::ImportGraph => caps.import_graph,
            Cap::ConstantReturns => caps.constant_returns,
        }
    }
}

/// How a `Supported` cell proves a user of that language is served.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Per-file names registered for the column's language(s), or language-agnostic names whose
    /// file globs match each of the column's files.
    Registered(&'static [&'static str]),
    /// Shared whole-repo model checks; every capability must hold for each column language.
    Model {
        names: &'static [&'static str],
        needs: &'static [Cap],
    },
    /// The names of another row's cell in the same column (one name serving two families).
    SameAs(&'static str),
}

impl Reach {
    pub fn names(self) -> &'static [&'static str] {
        match self {
            Reach::Registered(names) | Reach::Model { names, .. } => names,
            Reach::SameAs(_) => &[],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangParity {
    /// `new_cell` marks a cell added by a project PR: it needs a `LANG_FIXTURES` positive fixture.
    Supported {
        via: Reach,
        new_cell: bool,
    },
    NotApplicable(&'static str),
    /// Must be an issue ref (`#<number>`).
    Planned(&'static str),
    /// An `E` cell: names its gate task (`T4.1a`..`T4.1h`). `gate_done` is flipped by the gate's
    /// own PR together with the cell, so a stale gate fails the guard.
    EvidenceGate {
        gate: &'static str,
        gate_done: bool,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct FamilyRow {
    /// Stable id, also the doc anchor.
    pub key: &'static str,
    /// Cells in `Column::ALL` order.
    pub cells: [LangParity; 6],
}

impl FamilyRow {
    pub fn cell(&self, column: Column) -> &LangParity {
        &self.cells[column.index()]
    }
}

/// A registered name that is deliberately outside the gap table.
#[derive(Debug, Clone, Copy)]
pub struct Exemption {
    pub name: &'static str,
    pub reason: &'static str,
}

pub fn column_probes(column: Column) -> Vec<String> {
    column
        .languages()
        .iter()
        .map(|l| format!("src/x.{}", l.extensions()[0]))
        .collect()
}

/// Every name resolvable through the four registries.
pub fn registry_union() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    names.extend(
        crate::checker::registry()
            .iter()
            .map(|c| c.name().to_string()),
    );
    names.extend(
        crate::architecture_checks::registry()
            .iter()
            .map(|c| c.name().to_string()),
    );
    names.extend(
        crate::architecture_checks::model_registry()
            .iter()
            .map(|c| c.name().to_string()),
    );
    names.extend(
        crate::declaration_checks::registry()
            .iter()
            .map(|c| c.name().to_string()),
    );
    names
}

/// The names a row or exemption must account for: default check names plus registered names
/// no default check runs (the same set the Rust guard classifies).
pub fn universe(defaults: &[Check]) -> BTreeSet<String> {
    let covered: BTreeSet<&str> = defaults
        .iter()
        .flat_map(|c| {
            [
                Some(c.name.as_str()),
                c.checker.as_deref(),
                c.architecture_checker.as_deref(),
            ]
        })
        .flatten()
        .collect();
    let mut names: BTreeSet<String> = defaults.iter().map(|c| c.name.clone()).collect();
    names.extend(
        registry_union()
            .into_iter()
            .filter(|n| !covered.contains(n.as_str())),
    );
    names
}

/// The registered engine a (possibly aliased) default check name runs, e.g. `syntax-rules-go`
/// runs `syntax-rules`.
pub(crate) fn engine<'a>(name: &'a str, defaults: &'a [Check]) -> &'a str {
    defaults
        .iter()
        .find(|c| c.name == name)
        .and_then(|c| c.checker.as_deref().or(c.architecture_checker.as_deref()))
        .unwrap_or(name)
}

/// A default entry covers a name for a language when its scope matches a source file or, for
/// test-only checks such as `go-table-driven-test-candidate` (`**/*_test.go`), a test file.
fn default_covers(name: &str, probe: &str, defaults: &[Check]) -> bool {
    let test_probe = probe.replacen(".", "_test.", 1);
    defaults.iter().any(|c| {
        (c.name == name
            || c.checker.as_deref() == Some(name)
            || c.architecture_checker.as_deref() == Some(name))
            && (matches_scope(probe, &c.scope) || matches_scope(&test_probe, &c.scope))
    })
}

/// `D` or `O`, from the registry: every (name, file) pair the cell relies on must agree.
fn registry_state(via: Reach, column: Column, defaults: &[Check]) -> Result<char, String> {
    let mut flags = Vec::new();
    for name in via.names() {
        let checker = crate::checker::lookup(engine(name, defaults));
        let probes: Vec<String> = match checker.as_ref().and_then(|c| c.language()) {
            Some(l) => vec![format!("src/x.{}", l.extensions()[0])],
            // A language-agnostic name only counts for the files its own globs reach.
            None => column_probes(column)
                .into_iter()
                .filter(|p| {
                    checker.as_ref().is_none_or(|c| {
                        let globs: Vec<String> =
                            c.file_globs().iter().map(|g| g.to_string()).collect();
                        matches_scope(p, &globs)
                    })
                })
                .collect(),
        };
        for probe in probes {
            flags.push(default_covers(name, &probe, defaults));
        }
    }
    match (flags.iter().all(|f| *f), flags.iter().any(|f| *f)) {
        (true, _) => Ok('D'),
        (false, false) => Ok('O'),
        _ => Err(format!(
            "names {:?} are default for some files and opt-in for others: split the row",
            via.names()
        )),
    }
}

/// The gap-table code of one cell: `D`, `O`, `G`, `E` or `N`.
pub fn cell_code(
    rows: &[FamilyRow],
    row: &FamilyRow,
    column: Column,
    defaults: &[Check],
) -> Result<char, String> {
    match *row.cell(column) {
        LangParity::Supported {
            via: Reach::SameAs(key),
            ..
        } => {
            let target = rows
                .iter()
                .find(|r| r.key == key)
                .ok_or_else(|| format!("`{}`: SameAs row `{key}` does not exist", row.key))?;
            match target.cell(column) {
                LangParity::Supported { via, .. } if !matches!(via, Reach::SameAs(_)) => {
                    registry_state(*via, column, defaults)
                }
                _ => Err(format!(
                    "`{}`: SameAs row `{key}` has no registered names in {}",
                    row.key,
                    column.label()
                )),
            }
        }
        LangParity::Supported { via, .. } => registry_state(via, column, defaults),
        LangParity::NotApplicable(_) => Ok('N'),
        LangParity::Planned(_) => Ok('G'),
        LangParity::EvidenceGate { .. } => Ok('E'),
    }
}

/// True when `name` is a per-file check for a non-Rust language that some row covers, so the
/// Rust guard need not carry a `Not applicable for Rust` row for it (Task T0.3h).
pub fn exempts_rust_row(name: &str) -> bool {
    let language = crate::checker::lookup(name).and_then(|c| c.language());
    rust_row_exempt(name, language, LANGUAGE_PARITY, RUST_ROWED)
}

/// `rowed` names keep their Rust row: an alias row such as `go-error-context` is what tells a
/// Rust user which check serves them, so deleting it must still fail the Rust guard.
pub(crate) fn rust_row_exempt(
    name: &str,
    language: Option<Language>,
    rows: &[FamilyRow],
    rowed: &[&str],
) -> bool {
    !rowed.contains(&name)
        && matches!(language, Some(l) if l != Language::Rust)
        && rows.iter().any(|r| {
            r.cells.iter().any(|c| match c {
                LangParity::Supported { via, .. } => via.names().contains(&name),
                _ => false,
            })
        })
}

// ---- doc rendering (docs/language-parity.md is generated from the table) -------------------

/// Count of each cell code over the whole table.
pub fn totals(rows: &[FamilyRow], defaults: &[Check]) -> [(char, usize); 5] {
    let mut counts = [('D', 0), ('O', 0), ('G', 0), ('E', 0), ('N', 0)];
    for row in rows {
        for column in Column::ALL {
            if let Ok(code) = cell_code(rows, row, column, defaults)
                && let Some(slot) = counts.iter_mut().find(|(c, _)| *c == code)
            {
                slot.1 += 1;
            }
        }
    }
    counts
}

fn names_text(via: Reach, rows: &[FamilyRow], column: Column) -> String {
    match via {
        Reach::SameAs(key) => rows
            .iter()
            .find(|r| r.key == key)
            .map(|r| match r.cell(column) {
                LangParity::Supported { via, .. } => names_text(*via, rows, column),
                _ => String::new(),
            })
            .unwrap_or_default(),
        _ => via
            .names()
            .iter()
            .map(|n| format!("`{n}`"))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

pub fn matrix_line(rows: &[FamilyRow], index: usize, defaults: &[Check]) -> String {
    let row = &rows[index];
    let cells: Vec<String> = Column::ALL
        .iter()
        .map(|c| {
            cell_code(rows, row, *c, defaults).map_or_else(|e| format!("?({e})"), |c| c.to_string())
        })
        .collect();
    format!("| {} | `{}` | {} |", index + 1, row.key, cells.join(" | "))
}

pub fn names_line(rows: &[FamilyRow], index: usize) -> String {
    let row = &rows[index];
    let per_column: Vec<String> = Column::ALL
        .iter()
        .filter_map(|c| match row.cell(*c) {
            LangParity::Supported { via, .. } => {
                Some(format!("{}: {}", c.label(), names_text(*via, rows, *c)))
            }
            _ => None,
        })
        .collect();
    format!("| `{}` | {} |", row.key, per_column.join("; "))
}

pub fn gap_note(key: &str, column: Column) -> Option<&'static str> {
    GAP_NOTES
        .iter()
        .find(|(k, c, _)| *k == key && *c == column)
        .map(|(_, _, note)| *note)
}

pub fn gap_line(row: &FamilyRow, column: Column) -> Option<String> {
    let detail = match row.cell(column) {
        LangParity::NotApplicable(reason) => format!("Not applicable: {reason}"),
        LangParity::Planned(issue) => match gap_note(row.key, column) {
            Some(note) => format!("Planned: {issue} ({note})"),
            None => format!("Planned: {issue}"),
        },
        LangParity::EvidenceGate { gate, .. } => format!("Evidence gate: {gate}"),
        LangParity::Supported { .. } => return None,
    };
    Some(format!(
        "| `{}` | {} | {} |",
        row.key,
        column.label(),
        detail
    ))
}

pub fn render_doc(rows: &[FamilyRow], defaults: &[Check]) -> String {
    let mut out = String::new();
    out.push_str("# Language parity\n\n");
    out.push_str(&format!("Last verified: {TABLE_LAST_VERIFIED}\n\n"));
    out.push_str(
        "Which check families serve each language besides Rust. This page is generated from \
         `src/language_parity.rs` (run `cargo test language_parity::tests::bless_doc -- --ignored` \
         to rewrite it); `cargo test language_parity` fails if it drifts from the table or if a \
         registered check has no row. Rust has its own page, [rust-parity.md](rust-parity.md).\n\n",
    );
    out.push_str(
        "Codes: `D` default on, `O` registered but off by default, `G` a port that is not built \
         yet (tracked by the umbrella issue until Task T5.4), `E` an analogue that needs evidence \
         before anyone builds it, `N` not applicable (reason below). `D` and `O` are derived from \
         the check registry, not stored. Cells for the shared whole-repo checks (rows 24 to 43) \
         and the Go type-switch cell (row 20) come from the extractor capability table and are \
         confirmed by per-language fixtures (`testdata/language-parity-model/`, Task T0.3g). \
         `syntax-rules-go` is `D` at name level only: 8 of its 10 Go rules are opt-in through \
         `enable_rules` (#299, #300, #309). Row 2 (`syntax-rules-conditional`) is `D` for the same \
         reason: `consolidate-conditional` and `remove-control-flag` fire in TypeScript, JavaScript, \
         Python, Java and Kotlin only with `enable_rules`. \
         `test-no-assertion` is `D` for Go in the same partial sense: only empty or TODO-only test \
         bodies are reported by default.\n\n",
    );
    out.push_str("## Matrix\n\n");
    out.push_str("| # | Family | Go | TypeScript | JavaScript | Python | Java | Kotlin |\n");
    out.push_str("|---|---|---|---|---|---|---|---|\n");
    for i in 0..rows.len() {
        out.push_str(&matrix_line(rows, i, defaults));
        out.push('\n');
    }
    let counts = totals(rows, defaults);
    let total: usize = counts.iter().map(|(_, n)| n).sum();
    let parts: Vec<String> = counts.iter().map(|(c, n)| format!("{c} {n}")).collect();
    out.push_str(&format!(
        "\nTotals over {} families and {} cells: {}.\n\n",
        rows.len(),
        total,
        parts.join(", ")
    ));
    out.push_str("## Registered names\n\n| Family | Names by language |\n|---|---|\n");
    for (i, row) in rows.iter().enumerate() {
        if row
            .cells
            .iter()
            .any(|c| matches!(c, LangParity::Supported { .. }))
        {
            out.push_str(&names_line(rows, i));
            out.push('\n');
        }
    }
    out.push_str("\n## Gaps and exclusions\n\n| Family | Language | Status |\n|---|---|---|\n");
    for row in rows {
        for column in Column::ALL {
            if let Some(line) = gap_line(row, column) {
                out.push_str(&line);
                out.push('\n');
            }
        }
    }
    out.push_str("\n## Names outside the table\n\n| Name | Reason |\n|---|---|\n");
    for e in EXEMPT {
        out.push_str(&format!("| `{}` | {} |\n", e.name, e.reason));
    }
    out
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod model_fixtures;
#[cfg(test)]
mod tests;
