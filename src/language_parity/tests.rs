#![allow(non_snake_case)]

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;

use super::fixtures::{Fixture, LANG_FIXTURES};
use super::table::TSX_GAPS;
use super::*;
use crate::config::{Check, default_checks};

const DOC: &str = include_str!("../../docs/language-parity.md");

/// Cell counts of the plan's gap table (section 1.3) after the 2026-12-26 TS/JS fixture re-check: D, O, G, E, N.
const EXPECTED_TOTALS: [(char, usize); 5] = [('D', 75), ('O', 79), ('G', 63), ('E', 28), ('N', 19)];

fn exempt_names() -> BTreeSet<&'static str> {
    EXEMPT.iter().map(|e| e.name).collect()
}

fn assert_no_errors(errors: Vec<String>) {
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

// ---- both directions: registry <-> rows -------------------------------------------------

fn validate_coverage(
    rows: &[FamilyRow],
    exempt: &BTreeSet<&str>,
    universe: &BTreeSet<String>,
) -> Vec<String> {
    let mut errors = Vec::new();
    let mut owner: BTreeMap<&str, &str> = BTreeMap::new();
    for r in rows {
        for c in &r.cells {
            let LangParity::Supported { via, .. } = c else {
                continue;
            };
            for name in via.names() {
                if !universe.contains(*name) {
                    errors.push(format!(
                        "row `{}` cites `{name}`, which is not a registered or default check",
                        r.key
                    ));
                }
                if exempt.contains(name) {
                    errors.push(format!("`{name}` is both in row `{}` and exempt", r.key));
                }
                if let Some(prev) = owner.insert(name, r.key)
                    && prev != r.key
                {
                    errors.push(format!("`{name}` is in two rows: `{prev}` and `{}`", r.key));
                }
            }
        }
    }
    for name in universe {
        if !owner.contains_key(name.as_str()) && !exempt.contains(name.as_str()) {
            errors.push(format!(
                "registered check `{name}` has no LANGUAGE_PARITY row: add it to a family or to EXEMPT"
            ));
        }
    }
    for name in exempt {
        if !universe.contains(*name) {
            errors.push(format!(
                "stale exemption `{name}` is not a registered check"
            ));
        }
    }
    errors
}

#[test]
fn registered_names_should_AllBeCovered_When_RowsAndExemptionsChecked() {
    let defaults = default_checks();
    assert_no_errors(validate_coverage(
        LANGUAGE_PARITY,
        &exempt_names(),
        &universe(&defaults),
    ));
}

#[test]
fn coverage_should_Fail_When_RegisteredNameHasNoRow() {
    let defaults = default_checks();
    let mut universe = universe(&defaults);
    universe.insert("new-check-typescript".to_string());
    let errors = validate_coverage(LANGUAGE_PARITY, &exempt_names(), &universe);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].contains("new-check-typescript") && errors[0].contains("no LANGUAGE_PARITY row")
    );
}

#[test]
fn coverage_should_Fail_When_RowCitesUnregisteredName() {
    let defaults = default_checks();
    let mut universe = universe(&defaults);
    universe.remove("sentinel-return-python");
    let errors = validate_coverage(LANGUAGE_PARITY, &exempt_names(), &universe);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("sentinel-return-python") && e.contains("not a registered")),
        "{errors:?}"
    );
}

#[test]
fn coverage_should_Fail_When_ExemptionIsStaleOrAlsoInARow() {
    let defaults = default_checks();
    let universe = universe(&defaults);
    let mut exempt = exempt_names();
    exempt.insert("ghost-check");
    exempt.insert("sentinel-return-python");
    let errors = validate_coverage(LANGUAGE_PARITY, &exempt, &universe);
    assert!(
        errors
            .iter()
            .any(|e| e.contains("stale exemption `ghost-check`")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|e| e.contains("both in row")),
        "{errors:?}"
    );
}

#[test]
fn coverage_should_Fail_When_NameIsInTwoRows() {
    let rows = [LANGUAGE_PARITY, &[row_with("dup", "inline-ignore")]].concat();
    let defaults = default_checks();
    let errors = validate_coverage(&rows, &exempt_names(), &universe(&defaults));
    assert!(
        errors.iter().any(|e| e.contains("in two rows")),
        "{errors:?}"
    );
}

fn row_with(key: &'static str, name: &'static str) -> FamilyRow {
    let names: &'static [&'static str] = Box::leak(vec![name].into_boxed_slice());
    FamilyRow {
        key,
        cells: [LangParity::Supported {
            via: Reach::Registered(names),
            new_cell: false,
        }; 6],
    }
}

// ---- cell proofs ---------------------------------------------------------------------------

fn probe_matches(globs: &[&str], probe: &str) -> bool {
    let globs: Vec<String> = globs.iter().map(|g| g.to_string()).collect();
    matches_scope(probe, &globs)
}

fn validate_cells(rows: &[FamilyRow], defaults: &[Check]) -> Vec<String> {
    let mut errors = Vec::new();
    for r in rows {
        for column in Column::ALL {
            let at = format!("`{}` / {}", r.key, column.label());
            match r.cell(column) {
                LangParity::Supported {
                    via: Reach::Registered(names),
                    ..
                } => {
                    errors.extend(prove_registered(&at, column, names, defaults));
                }
                LangParity::Supported {
                    via: Reach::Model { names, needs },
                    ..
                } => {
                    errors.extend(prove_model(&at, column, names, needs));
                }
                LangParity::Supported {
                    via: Reach::SameAs(_),
                    ..
                } => {}
                _ => continue,
            }
            if let Err(e) = cell_code(rows, r, column, defaults) {
                errors.push(format!("{at}: {e}"));
            }
        }
    }
    errors
}

fn prove_registered(at: &str, column: Column, names: &[&str], defaults: &[Check]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut checkers = Vec::new();
    for name in names {
        match crate::checker::lookup(engine(name, defaults)) {
            None => errors.push(format!("{at}: `{name}` is not a registered per-file check")),
            Some(c) => {
                if let Some(l) = c.language()
                    && !column.languages().contains(&l)
                {
                    errors.push(format!(
                        "{at}: `{name}` is a {l:?} check, not {}",
                        column.label()
                    ));
                }
                checkers.push(c);
            }
        }
    }
    for language in uncovered_languages(column, &checkers) {
        if language == Language::Tsx && tsx_gap_key(at) {
            continue;
        }
        errors.push(format!(
            "{at}: no listed name serves {language:?} files (src/x.{})",
            language.extensions()[0]
        ));
    }
    errors
}

/// The column languages none of `checkers` serves (by `language()` or, for agnostic names, globs).
fn uncovered_languages(
    column: Column,
    checkers: &[Box<dyn crate::checker::Checker>],
) -> Vec<Language> {
    column
        .languages()
        .iter()
        .copied()
        .filter(|language| {
            let probe = format!("src/x.{}", language.extensions()[0]);
            !checkers.iter().any(|c| match c.language() {
                Some(l) => l == *language,
                None => probe_matches(c.file_globs(), &probe),
            })
        })
        .collect()
}

/// `at` is "`<key>` / <column>": a TypeScript cell whose key is a known TSX gap.
fn tsx_gap_key(at: &str) -> bool {
    TSX_GAPS
        .iter()
        .any(|k| at.starts_with(&format!("`{k}` / TypeScript")))
}

#[test]
fn tsx_gaps_should_BeExactlyTheTypeScriptCellsWithoutATsxName() {
    let defaults = default_checks();
    let mut actual = Vec::new();
    for r in LANGUAGE_PARITY {
        if let LangParity::Supported {
            via: Reach::Registered(names),
            ..
        } = r.cell(Column::TypeScript)
        {
            let checkers: Vec<_> = names
                .iter()
                .filter_map(|n| crate::checker::lookup(engine(n, &defaults)))
                .collect();
            if uncovered_languages(Column::TypeScript, &checkers).contains(&Language::Tsx) {
                actual.push(r.key);
            }
        }
    }
    assert_eq!(
        actual, TSX_GAPS,
        "TSX_GAPS must list exactly the cells with no TSX name"
    );
}

fn prove_model(at: &str, column: Column, names: &[&str], needs: &[Cap]) -> Vec<String> {
    let mut errors = Vec::new();
    if names.is_empty() {
        errors.push(format!("{at}: model cell lists no names"));
    }
    for language in column.languages() {
        let caps = LanguageCapabilities::for_language(*language);
        for need in needs {
            if !need.holds(*language, caps) {
                errors.push(format!("{at}: {need:?} is not emitted for {language:?}"));
            }
        }
    }
    errors
}

#[test]
fn supported_cells_should_ProveReach_When_GuardRuns() {
    assert_no_errors(validate_cells(LANGUAGE_PARITY, &default_checks()));
}

#[test]
fn registered_cell_should_Fail_When_NameBelongsToAnotherLanguage() {
    let defaults = default_checks();
    let errors = prove_registered("x", Column::Python, &["sentinel-return-java"], &defaults);
    assert!(
        errors.iter().any(|e| e.contains("not Python")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|e| e.contains("no listed name serves")),
        "{errors:?}"
    );
}

#[test]
fn registered_cell_should_Fail_When_AgnosticNameGlobsMissTheColumn() {
    let defaults = default_checks();
    let errors = prove_registered("x", Column::Python, &["go-file-size"], &defaults);
    assert!(
        errors.iter().any(|e| e.contains("no listed name serves")),
        "{errors:?}"
    );
}

#[test]
fn model_cell_should_Fail_When_ExtractorLacksCapability() {
    let errors = prove_model(
        "x",
        Column::Python,
        &["parameter-object"],
        &[Cap::StructFieldTypes],
    );
    assert!(
        errors
            .iter()
            .any(|e| e.contains("StructFieldTypes is not emitted for Python")),
        "{errors:?}"
    );
    assert!(
        prove_model(
            "x",
            Column::TypeScript,
            &["parameter-object"],
            &[Cap::Params]
        )
        .is_empty()
    );
}

#[test]
fn cell_state_should_Fail_When_NamesMixDefaultAndOptIn() {
    let defaults = default_checks();
    let names: &'static [&'static str] = &["sentinel-return-java", "java-ignored-error"];
    let err = registry_state(Reach::Registered(names), Column::Java, &defaults).unwrap_err();
    assert!(err.contains("split the row"), "{err}");
}

// ---- cell states and totals ---------------------------------------------------------------

#[test]
fn totals_should_MatchGapTable_When_CellsRederivedFromRegistry() {
    let defaults = default_checks();
    let counts = totals(LANGUAGE_PARITY, &defaults);
    assert_eq!(counts, EXPECTED_TOTALS, "D/O/G/E/N recount");
    assert_eq!(LANGUAGE_PARITY.len(), 44);
}

#[test]
fn every_language_should_HaveAColumn_When_NotRustOrBash() {
    for &language in Language::ALL {
        match column_of(language) {
            Some(column) => assert!(column.languages().contains(&language), "{language:?}"),
            None => assert!(
                matches!(language, Language::Rust | Language::Bash),
                "{language:?}"
            ),
        }
    }
    for column in Column::ALL {
        for language in column.languages() {
            assert_eq!(column_of(*language), Some(column));
        }
    }
}

// ---- reasons, issue refs, gates ------------------------------------------------------------

fn is_issue_ref(s: &str) -> bool {
    Regex::new(r"^#\d+$").unwrap().is_match(s)
}

fn validate_cell_text(rows: &[FamilyRow]) -> Vec<String> {
    let gate = Regex::new(r"^T4\.1[a-h]$").unwrap();
    let mut errors = Vec::new();
    let mut keys = BTreeSet::new();
    for r in rows {
        if !keys.insert(r.key) {
            errors.push(format!("duplicate row key `{}`", r.key));
        }
        for column in Column::ALL {
            let at = format!("{} / {}", r.key, column.label());
            match r.cell(column) {
                LangParity::NotApplicable(reason) => {
                    errors.extend(crate::rust_parity::reason_quality_errors(&at, reason));
                }
                LangParity::Planned(issue) if !is_issue_ref(issue) => {
                    errors.push(format!(
                        "`{at}`: Planned needs an issue ref like #123, got {issue:?}"
                    ));
                }
                LangParity::EvidenceGate { gate: g, gate_done } => {
                    if !gate.is_match(g) {
                        errors.push(format!("`{at}`: gate {g:?} is not a T4.1a-h task id"));
                    }
                    if *gate_done {
                        errors.push(format!(
                            "`{at}`: gate {g} is done; flip the cell to Supported or NotApplicable"
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    errors
}

#[test]
fn cell_text_should_MeetQualityBar_When_TableRendered() {
    assert_no_errors(validate_cell_text(LANGUAGE_PARITY));
}

#[test]
fn cell_text_should_Fail_When_ReasonIssueOrGateIsBad() {
    const BAD: &[LangParity] = &[
        LangParity::NotApplicable(""),
        LangParity::NotApplicable("lowercase start."),
        LangParity::Planned("later"),
        LangParity::Planned("#12 later"),
        LangParity::EvidenceGate {
            gate: "soon",
            gate_done: false,
        },
        LangParity::EvidenceGate {
            gate: "T4.1a",
            gate_done: true,
        },
    ];
    for bad in BAD {
        let rows = [FamilyRow {
            key: "x",
            cells: [*bad; 6],
        }];
        assert!(!validate_cell_text(&rows).is_empty(), "{bad:?}");
    }
    let dup = [
        row_with("same", "inline-ignore"),
        row_with("same", "inline-ignore"),
    ];
    assert!(
        validate_cell_text(&dup)
            .iter()
            .any(|e| e.contains("duplicate row key"))
    );
}

#[test]
fn planned_cells_should_CiteTheUmbrella_When_NoPerEpicIssueExists() {
    let planned: Vec<_> = LANGUAGE_PARITY
        .iter()
        .flat_map(|r| r.cells.iter())
        .filter_map(|c| match c {
            LangParity::Planned(issue) => Some(*issue),
            _ => None,
        })
        .collect();
    assert_eq!(planned.len(), EXPECTED_TOTALS[2].1);
    assert!(planned.iter().all(|i| *i == UMBRELLA_ISSUE));
}

// ---- LANG_FIXTURES -------------------------------------------------------------------------

fn validate_fixtures(rows: &[FamilyRow], fixtures: &[(&str, Column, Fixture)]) -> Vec<String> {
    let mut errors = Vec::new();
    for (key, column, fixture) in fixtures {
        match rows.iter().find(|r| r.key == *key).map(|r| r.cell(*column)) {
            Some(LangParity::Supported { .. }) => {}
            _ => errors.push(format!(
                "fixture for `{key}` / {} has no Supported cell",
                column.label()
            )),
        }
        if fixture() == 0 {
            errors.push(format!(
                "fixture for `{key}` / {} produced 0 findings",
                column.label()
            ));
        }
    }
    for r in rows {
        for column in Column::ALL {
            if matches!(r.cell(column), LangParity::Supported { new_cell: true, .. })
                && !fixtures.iter().any(|(k, c, _)| *k == r.key && *c == column)
            {
                errors.push(format!(
                    "new cell `{}` / {} has no LANG_FIXTURES entry",
                    r.key,
                    column.label()
                ));
            }
        }
    }
    errors
}

#[test]
fn lang_fixtures_should_Fire_When_CellIsSupported() {
    assert_no_errors(validate_fixtures(LANGUAGE_PARITY, LANG_FIXTURES));
}

#[test]
fn lang_fixtures_should_Fail_When_NewCellHasNoFixtureOrFixtureIsSilent() {
    let new_cell = FamilyRow {
        key: "fresh",
        cells: [LangParity::Supported {
            via: Reach::Registered(&["inline-ignore"]),
            new_cell: true,
        }; 6],
    };
    let errors = validate_fixtures(&[new_cell], &[]);
    assert_eq!(errors.len(), 6, "{errors:?}");
    let errors = validate_fixtures(&[new_cell], &[("fresh", Column::Go, || 0)]);
    assert!(
        errors.iter().any(|e| e.contains("0 findings")),
        "{errors:?}"
    );
    let errors = validate_fixtures(LANGUAGE_PARITY, &[("sentinel-return", Column::Go, || 1)]);
    assert!(
        errors.iter().any(|e| e.contains("no Supported cell")),
        "{errors:?}"
    );
}

// ---- Rust guard exemption (T0.3h) ----------------------------------------------------------

#[test]
fn rust_guard_should_NotExempt_When_NameIsRowedRustOrAgnostic() {
    // Every non-Rust name registered today already has a Rust row, so none is exempt yet.
    assert!(!exempts_rust_row("sentinel-return-typescript"));
    assert!(!exempts_rust_row("go-ignored-error"));
    // Rust names, language-agnostic names and model checks keep their Rust rows.
    for name in [
        "sentinel-return-rust",
        "go-file-size",
        "duplicate-code",
        "parameter-object",
        "no-such-check",
    ] {
        assert!(!exempts_rust_row(name), "{name}");
    }
}

#[test]
fn rust_guard_should_NotExempt_When_NoRowCoversTheNameOrRustRowExists() {
    let rows = [row_with("r", "inline-ignore")];
    assert!(!rust_row_exempt(
        "new-check-python",
        Some(Language::Python),
        LANGUAGE_PARITY,
        &[]
    ));
    assert!(rust_row_exempt(
        "inline-ignore",
        Some(Language::Go),
        &rows,
        &[]
    ));
    assert!(!rust_row_exempt(
        "inline-ignore",
        Some(Language::Rust),
        &rows,
        &[]
    ));
    assert!(!rust_row_exempt(
        "inline-ignore",
        Some(Language::Go),
        &rows,
        &["inline-ignore"]
    ));
}

#[test]
fn rust_rowed_should_EqualNonRustNamesWithARustRow_When_TablesCompared() {
    let actual: BTreeSet<&str> = crate::rust_parity::all_rows()
        .map(|(_, r)| r.name)
        .filter(|n| {
            matches!(
                crate::checker::lookup(n).and_then(|c| c.language()),
                Some(l) if l != Language::Rust
            )
        })
        .collect();
    let frozen: BTreeSet<&str> = RUST_ROWED.iter().copied().collect();
    assert_eq!(
        frozen, actual,
        "RUST_ROWED must list exactly the non-Rust names with a Rust row"
    );
}

// ---- capability lists for the shared hierarchy checks (fixture-verified 2026-12-26) ---------

fn cell_needs(key: &str) -> &'static [Cap] {
    let row = LANGUAGE_PARITY.iter().find(|r| r.key == key).expect(key);
    match row.cell(Column::Go) {
        LangParity::Supported {
            via: Reach::Model { needs, .. },
            ..
        } => needs,
        other => panic!("{key}: {other:?}"),
    }
}

#[test]
fn hierarchy_caps_should_RefuseCellsTheCheckCannotServe_When_LanguageFlipped() {
    // remove-subclass reads `is_constant_return`, which needs the call graph (Java, Kotlin: never).
    for column in [Column::Java, Column::Kotlin] {
        assert!(
            !prove_model(
                "x",
                column,
                &["remove-subclass"],
                cell_needs("remove-subclass")
            )
            .is_empty()
        );
    }
    // push-down-method and collapse-hierarchy never fire on TS/JS (class methods are unexported);
    // collapse-hierarchy also skips Java and Kotlin outright.
    for key in ["push-down-method", "collapse-hierarchy"] {
        for column in [
            Column::TypeScript,
            Column::JavaScript,
            Column::Java,
            Column::Kotlin,
        ] {
            assert!(
                !prove_model("x", column, &[key], cell_needs(key)).is_empty(),
                "{key} {column:?}"
            );
        }
        assert!(
            prove_model("x", Column::Go, &[key], cell_needs(key)).is_empty(),
            "{key}"
        );
    }
    assert!(
        prove_model(
            "x",
            Column::TypeScript,
            &["remove-subclass"],
            cell_needs("remove-subclass")
        )
        .is_empty()
    );
}

#[test]
fn gap_notes_should_AnnotateOnlyPlannedCells_When_TableRendered() {
    for (key, column, note) in GAP_NOTES {
        let row = LANGUAGE_PARITY.iter().find(|r| r.key == *key).expect(key);
        assert!(
            matches!(row.cell(*column), LangParity::Planned(_)),
            "{key} {column:?}"
        );
        assert!(DOC.contains(note), "{note}");
    }
}

// ---- generated doc ---------------------------------------------------------------------------

fn doc_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/language-parity.md")
}

#[test]
fn doc_matrix_should_ContainEveryRow_When_LanguageParityTablesRendered() {
    let defaults = default_checks();
    let mut missing = Vec::new();
    for i in 0..LANGUAGE_PARITY.len() {
        for line in [
            matrix_line(LANGUAGE_PARITY, i, &defaults),
            names_line(LANGUAGE_PARITY, i),
        ] {
            if !DOC.contains(&line) && !line.ends_with("|  |") && !names_line_is_empty(i) {
                missing.push(line);
            }
        }
    }
    assert_no_errors(
        missing
            .into_iter()
            .map(|l| format!("missing: {l}"))
            .collect(),
    );
}

fn names_line_is_empty(index: usize) -> bool {
    !LANGUAGE_PARITY[index]
        .cells
        .iter()
        .any(|c| matches!(c, LangParity::Supported { .. }))
}

#[test]
fn doc_should_MatchRenderedTable_When_TableChanges() {
    let rendered = render_doc(LANGUAGE_PARITY, &default_checks());
    assert!(
        DOC == rendered,
        "docs/language-parity.md drifted from the table; run `cargo test language_parity::tests::bless_doc -- --ignored`"
    );
}

#[test]
fn doc_should_Fail_When_RowRemoved() {
    let defaults = default_checks();
    let line = matrix_line(LANGUAGE_PARITY, 8, &defaults);
    assert!(DOC.contains(&line));
    assert!(!DOC.replace(&line, "").contains(&line));
}

/// Rewrites the generated doc: `cargo test language_parity::tests::bless_doc -- --ignored`.
#[test]
#[ignore]
fn bless_doc() {
    std::fs::write(doc_path(), render_doc(LANGUAGE_PARITY, &default_checks())).unwrap();
}
