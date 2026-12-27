//! The per-family coverage section `kibitzer check list --language <lang>` prints for the
//! non-Rust languages (Rust has its own, `rust_coverage`).

use super::{Column, FamilyRow, LANGUAGE_PARITY, LangParity, TABLE_LAST_VERIFIED, cell_code};
use super::{gap_note, names_text};
use crate::checker::Language;
use crate::config::Check;

pub const SECTION_HEADER: &str = "Language parity coverage";

fn family_line(rows: &[FamilyRow], row: &FamilyRow, column: Column, defaults: &[Check]) -> String {
    let code = cell_code(rows, row, column, defaults).unwrap_or('?');
    let detail = match row.cell(column) {
        LangParity::Supported { via, .. } => names_text(*via, rows, column),
        LangParity::NotApplicable(reason) => format!("not applicable: {reason}"),
        LangParity::Planned(issue) => match gap_note(row.key, column) {
            Some(note) => format!("planned: {issue} ({note})"),
            None => format!("planned: {issue}"),
        },
        LangParity::EvidenceGate { gate, .. } => format!("evidence gate: {gate}"),
    };
    format!("  {code} {}: {detail}", row.key)
}

/// `None` for Rust and Bash, which sit outside the gap table.
pub fn section(language: Language, defaults: &[Check]) -> Option<String> {
    let column = super::column_of(language)?;
    let mut out = format!(
        "{SECTION_HEADER}: {} (D default, O opt-in, G planned, E evidence gate, N not applicable; \
         table verified {TABLE_LAST_VERIFIED})\n",
        column.label()
    );
    for row in LANGUAGE_PARITY {
        out.push_str(&family_line(LANGUAGE_PARITY, row, column, defaults));
        out.push('\n');
    }
    Some(out)
}
