//! Literal-string pins of the Rust summary wording and the doc/constant legend check (Task 1.9f).
//! The wording is PROVISIONAL until the formal gate passes (owner read pending); these tests only
//! make a wording change edit the constant and its pin together.

#![allow(non_snake_case)]

use super::*;

const DOC: &str = include_str!("../../docs/rust-parity.md");

/// Cells in the first backticked span of each row of the "Status legend" section whose first
/// column is `first` (a label row starts with a backtick, a form row with its kind).
fn legend_cells(first: &str) -> Vec<String> {
    DOC.lines()
        .skip_while(|l| !l.starts_with("## Status legend"))
        .skip(1)
        .take_while(|l| !l.starts_with("## "))
        .filter(|l| l.starts_with(first))
        .filter_map(|l| {
            let cell = if first == "| `" {
                l.split('|').nth(1)?
            } else {
                l.split('|').nth(2)?
            };
            Some(cell.trim().trim_matches('`').to_string())
        })
        .collect()
}

#[test]
fn doc_legend_should_EqualLabelConstants_When_Rendered() {
    assert_eq!(legend_cells("| `"), STATUS_LABELS.to_vec());

    let details = legend_cells("| Detail |");
    let detail_openers = [
        DETAIL_REASON_OPEN,
        DETAIL_SEE_OPEN,
        DETAIL_ALIAS_OPEN,
        DETAIL_ALIAS_OPEN,
    ];
    assert_eq!(details.len(), detail_openers.len(), "{details:?}");
    for (form, opener) in details.iter().zip(detail_openers) {
        assert!(
            form.starts_with(opener),
            "{form} should start with {opener}"
        );
    }
    assert!(
        details[3].ends_with(DETAIL_ALIAS_UNAFFECTED_TAIL),
        "{details:?}"
    );

    let suffixes = legend_cells("| Suffix |");
    let suffix_openers = [
        SUFFIX_NEW_DEFAULT_OPEN,
        SUFFIX_NOT_RUN_OPEN,
        SUFFIX_ENABLE_OPEN,
    ];
    assert_eq!(suffixes.len(), suffix_openers.len(), "{suffixes:?}");
    for (form, opener) in suffixes.iter().zip(suffix_openers) {
        assert!(
            form.starts_with(opener),
            "{form} should start with {opener}"
        );
    }
}

#[test]
fn doc_legend_should_NotDriftFromRenderedForms_When_StatusRenders() {
    let state = |_: &str| CheckState {
        in_config: true,
        disabled: false,
        not_run: Some(NotRunReason::SingleFileMode),
        promoted_in: Some("v0.2.0"),
    };
    let rendered = status_for("rust-file-size", &state).render();
    assert!(
        rendered.contains(&format!("{SUFFIX_NEW_DEFAULT_OPEN}v0.2.0)")),
        "{rendered}"
    );
    assert!(
        rendered.contains(&format!("{SUFFIX_NOT_RUN_OPEN}single-file mode)")),
        "{rendered}"
    );
}

#[test]
fn summary_wording_should_MatchPinnedText_When_ConstantsRead() {
    let pins: [(&str, &str); 24] = [
        (NOTE_PREFIX, "note: Rust: "),
        (NOTE_GROUP_SEP, "; "),
        (NOTE_CHECKS_RAN, "checks ran on"),
        (NOTE_FILE, "file"),
        (NOTE_FILES, "files"),
        (NOTE_NAMES_MORE, "more"),
        (NOTE_MORE_WITH_FINDINGS, "with findings"),
        (NOTE_MORE_QUIET, "ran with no findings"),
        (NOTE_THIS_EDIT, "this edit"),
        (NOTE_FINDINGS, "findings"),
        (NOTE_ZERO_FINDINGS, "0 Rust findings"),
        (NOTE_NO_CHECKS_RAN, "no checks ran"),
        (
            NOTE_DETAILS,
            "all Rust checks: kibitzer check list --language rust",
        ),
        (NOTE_ENABLE_HINT, "(enable: kibitzer check enable <name>)"),
        (GROUP_PLANNED, "not built yet"),
        (GROUP_NOT_APPLICABLE, "not applicable"),
        (GROUP_OPT_IN_OFF_NOUN, "opt-in check"),
        (GROUP_OPT_IN_OFF_TAIL, "available but off"),
        (GROUP_ENABLED_OPT_IN, "enabled opt-in"),
        (GROUP_ENABLED_IDLE, "enabled but idle"),
        (GROUP_NOT_RUN, "not run here"),
        (GROUP_NEW_DEFAULT_OPEN, "new default in "),
        (OUTCOME_DID_NOT_RUN_OPEN, "did not run: "),
        (HINT_PREFIX, "hint: "),
    ];
    for (constant, literal) in pins {
        assert_eq!(constant, literal);
    }
    assert_eq!(NOTE_NAMES_CAP, 2);
    assert_eq!(MAX_NOTE_CHARS, 320);
    assert_eq!(
        HINT_FALSE_POSITIVE,
        "finding wrong? one-off or accepted: add kibitzer:ignore <rule> -- <why> above the line; a check that is wrong in general: report it ("
    );
    assert_eq!(
        NOTE_WRONG_FINDING_URL,
        "https://github.com/tstapler/kibitzer/blob/master/docs/reporting-false-positives.md"
    );
}
