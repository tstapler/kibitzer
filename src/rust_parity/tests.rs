#![allow(non_snake_case)]

use std::collections::BTreeSet;

use regex::Regex;

use super::fixtures::{Fixture, RUST_FIXTURES};
use super::*;
use crate::config::Check;
use crate::glob::matches_scope;
use crate::test_support::TempRepo;

const DOC: &str = include_str!("../../docs/rust-parity.md");
const RUST_PROBE: &str = "src/lib.rs";

// ---- registry helpers ----------------------------------------------------------------

fn default_checks() -> Vec<Check> {
    crate::config::default_checks()
}

fn default_names() -> BTreeSet<String> {
    default_checks().into_iter().map(|c| c.name).collect()
}

/// Names a default check runs under: its own name plus the engine it dispatches to.
fn default_covered() -> BTreeSet<String> {
    default_checks()
        .into_iter()
        .flat_map(|c| [Some(c.name), c.checker, c.architecture_checker])
        .flatten()
        .collect()
}

/// Every name resolvable through the four registries.
fn registry_union() -> BTreeSet<String> {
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

fn non_default_registry() -> BTreeSet<String> {
    let covered = default_covered();
    registry_union()
        .into_iter()
        .filter(|n| !covered.contains(n))
        .collect()
}

// ---- validators (each returns the failure messages) ------------------------------------

fn validate_default_rows(rows: &[ParityRow], defaults: &BTreeSet<String>) -> Vec<String> {
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    for r in rows {
        if !seen.insert(r.name) {
            errors.push(format!("duplicate DEFAULT_PARITY row `{}`", r.name));
        }
        if !defaults.contains(r.name) {
            errors.push(format!(
                "stale DEFAULT_PARITY row `{}` is not in default_checks()",
                r.name
            ));
        }
    }
    for name in defaults {
        if !seen.contains(name.as_str()) && !crate::language_parity::exempts_rust_row(name) {
            errors.push(format!(
                "default check `{name}` has no DEFAULT_PARITY row: classify it as Supported/NotApplicable/Planned"
            ));
        }
    }
    errors
}

fn validate_non_default_rows(rows: &[ParityRow], registered: &BTreeSet<String>) -> Vec<String> {
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    for r in rows {
        if !seen.insert(r.name) {
            errors.push(format!("duplicate NON_DEFAULT_PARITY row `{}`", r.name));
        }
        if !registered.contains(r.name) {
            errors.push(format!(
                "stale NON_DEFAULT_PARITY row `{}` is not a registered non-default check",
                r.name
            ));
        }
    }
    for name in registered {
        if !seen.contains(name.as_str()) && !crate::language_parity::exempts_rust_row(name) {
            errors.push(format!(
                "registered check `{name}` has no NON_DEFAULT_PARITY row: classify it as Supported/NotApplicable/Planned"
            ));
        }
    }
    errors
}

fn is_issue_ref(s: &str) -> bool {
    Regex::new(r"^#\d+$").unwrap().is_match(s)
}

fn validate_reason_and_issue(r: &ParityRow) -> Vec<String> {
    match r.parity {
        RustParity::NotApplicable(reason) => reason_quality_errors(r.name, reason),
        RustParity::Planned { issue, .. } if !is_issue_ref(issue) => {
            vec![format!(
                "`{}`: Planned needs an issue ref like #123, got {issue:?}",
                r.name
            )]
        }
        _ => Vec::new(),
    }
}

fn scope_matches_rust(scope: &[String]) -> bool {
    matches_scope(RUST_PROBE, scope)
}

fn default_scope(name: &str) -> Option<Vec<String>> {
    default_checks()
        .into_iter()
        .find(|c| c.name == name)
        .map(|c| c.scope)
}

fn registered_globs(name: &str) -> Option<Vec<String>> {
    let checker = crate::checker::lookup(name)?;
    Some(checker.file_globs().iter().map(|g| g.to_string()).collect())
}

/// A small Rust repo every `ExtractorEmits` proof runs against.
fn extractor_repo() -> TempRepo {
    TempRepo::new(
        "rust-parity-extractors",
        &[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", "mod a;\nmod b;\n"),
            (
                "src/a.rs",
                "use crate::b;\n\npub trait T {}\n\npub struct A;\n\nimpl T for A {}\n\npub fn f(x: i32, y: String) { b::g(); }\n",
            ),
            ("src/b.rs", "pub fn g() {}\n"),
        ],
    )
}

/// Output size of the named extractor on `repo`, or an error for an unknown extractor.
fn extractor_output_len(extractor: &str, repo: &TempRepo) -> Result<usize, String> {
    let model = || {
        crate::arch_model::build_model_from_files(
            repo.root(),
            repo.files(),
            &crate::arch_model::PruneConfig::default(),
        )
        .map_err(|e| format!("model build failed: {e:#}"))
    };
    match extractor {
        "import_graph" => crate::import_graph::build(repo.root(), repo.files())
            .map(|g| g.edges.len())
            .map_err(|e| format!("{e:#}")),
        "complexity" => Ok(repo
            .files()
            .iter()
            .filter_map(|f| std::fs::read_to_string(f).ok())
            .filter_map(|source| {
                let tree = crate::checker::GrammarCache::new()
                    .parse(crate::checker::Language::Rust, &source)
                    .ok()?;
                Some(crate::checkers::complexity::total_rust_complexity(
                    tree.root_node(),
                    &source,
                    false,
                ))
            })
            .sum()),
        "params" => Ok(model()?
            .packages
            .values()
            .flat_map(|p| &p.symbols)
            .map(|s| s.params.len())
            .sum()),
        "declarations" => crate::declarations::build(repo.root(), repo.files(), &[])
            .map(|g| g.declarations.len())
            .map_err(|e| format!("{e:#}")),
        "type_edges" => Ok(model()?.type_edges.len()),
        "rust_split_plan" => split_plan_edits(repo),
        "field_accesses" => Ok(model()?.field_accesses.len()),
        "cargo_manifest" => std::fs::read_to_string(repo.root().join("Cargo.toml"))
            .map(|text| {
                crate::affected_rust::parse_manifest(&text)
                    .package
                    .map_or(0, |n| n.len())
            })
            .map_err(|e| format!("{e:#}")),
        "cross_module_writes" => {
            let repo = super::fixtures::encapsulate_variable_repo();
            let model = crate::arch_model::build_model_from_files(
                repo.root(),
                repo.files(),
                &crate::arch_model::PruneConfig::default(),
            )
            .map_err(|e| format!("model build failed: {e:#}"))?;
            Ok(crate::encapsulate_variable_rust::cross_module_writes(&model).len())
        }
        other => Err(format!("no extractor named `{other}` exists yet")),
    }
}

/// Edits the Rust `split_package` plan makes on the extractor repo (moves `A` out of `a.rs`).
fn split_plan_edits(repo: &TempRepo) -> Result<usize, String> {
    let model = crate::arch_model::build_model_from_files(
        repo.root(),
        repo.files(),
        &crate::arch_model::PruneConfig::default(),
    )
    .map_err(|e| format!("model build failed: {e:#}"))?;
    let package = model
        .packages
        .keys()
        .find(|k| k.ends_with("::a"))
        .ok_or("no module `a` in the Rust fixture model")?
        .clone();
    let file = crate::refactor_split_rust::module_file(&model, &package)
        .ok_or("module `a` is not a single Rust file")?;
    let partition = [crate::refactor_split::PartitionGroup {
        name: "moved".into(),
        symbols: vec!["A".into()],
    }];
    crate::refactor_split_rust::plan_edits(&model, repo.root(), &package, &file, &partition)
        .map(|r| r.edits.len())
        .map_err(|e| e.message)
}

fn check_reach(name: &str, table: Table, via: Reach, repo: &TempRepo) -> Result<(), String> {
    match via {
        Reach::ScopeGlob => {
            let globs = if table == Table::Default {
                default_scope(name)
            } else {
                registered_globs(name)
            };
            let globs = globs.ok_or_else(|| format!("`{name}` has no scope to match"))?;
            if scope_matches_rust(&globs) {
                Ok(())
            } else {
                Err(format!(
                    "`{name}` marked ScopeGlob but its scope {globs:?} does not match .rs files"
                ))
            }
        }
        Reach::Sibling(target) => {
            if !default_names().contains(target) {
                let hint = if registry_union().contains(target) {
                    "; it is registered but not default, so the row must be Supported{OptIn}"
                } else {
                    ""
                };
                return Err(format!(
                    "`{name}`: sibling `{target}` is not a default check{hint}"
                ));
            }
            match find_checker_row(target) {
                Some((_, r)) if matches!(r.parity, RustParity::Supported { .. }) => {}
                _ => {
                    return Err(format!(
                        "`{name}`: sibling `{target}` is not itself Supported"
                    ));
                }
            }
            let scope = default_scope(target).unwrap_or_default();
            if scope_matches_rust(&scope) {
                Ok(())
            } else {
                Err(format!(
                    "`{name}`: sibling `{target}` scope {scope:?} does not match .rs files"
                ))
            }
        }
        Reach::OptIn(target) => {
            if default_covered().contains(target) {
                return Err(format!(
                    "`{name}`: OptIn(`{target}`) is in default_checks()"
                ));
            }
            if !registry_union().contains(target) {
                return Err(format!("`{name}`: OptIn(`{target}`) is not registered"));
            }
            match find_checker_row(target) {
                Some((_, r)) if matches!(r.parity, RustParity::Supported { .. }) => Ok(()),
                _ => Err(format!(
                    "`{name}`: OptIn(`{target}`) is not itself Supported"
                )),
            }
        }
        Reach::ExtractorEmits(extractor) => match extractor_output_len(extractor, repo)? {
            0 => Err(format!(
                "`{name}`: extractor `{extractor}` is empty on the Rust fixture"
            )),
            _ => Ok(()),
        },
        // Proven by `scip_overlay::tests`; only a tool, never a checker, may claim it.
        Reach::ScipArtifact if table == Table::Feature => Ok(()),
        Reach::ScipArtifact => Err(format!("`{name}`: ScipArtifact is for features only")),
    }
}

/// The row whose fixture must fire for `r` to be claimed Supported.
fn fixture_target(r: &ParityRow) -> Option<&'static str> {
    match r.parity {
        RustParity::Supported {
            via: Reach::Sibling(t) | Reach::OptIn(t),
        } => Some(t),
        // Needs an artifact no single-file fixture has; see `scip_overlay::tests`.
        RustParity::Supported {
            via: Reach::ScipArtifact,
        } => None,
        RustParity::Supported { .. } => Some(r.name),
        _ => None,
    }
}

fn validate_fixtures(rows: &[(Table, &ParityRow)], fixtures: &[(&str, Fixture)]) -> Vec<String> {
    let mut errors = Vec::new();
    for (_, r) in rows {
        let Some(target) = fixture_target(r) else {
            continue;
        };
        match fixtures.iter().find(|(n, _)| *n == target) {
            None => errors.push(format!(
                "Supported row `{}` has no RUST_FIXTURES entry for `{target}`",
                r.name
            )),
            Some((_, f)) if f() == 0 => errors.push(format!(
                "Supported row `{}`: fixture for `{target}` produced 0 findings",
                r.name
            )),
            Some(_) => {}
        }
    }
    errors
}

fn assert_no_errors(errors: Vec<String>) {
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}

// ---- tables vs registries ----------------------------------------------------------------

#[test]
fn rust_parity_tests_should_BeRunnable_When_FilteredByModuleName() {
    assert!(module_path!().contains("rust_parity"));
}

#[test]
fn default_checks_should_AllHaveOneRow_When_DefaultParityChecked() {
    assert_no_errors(validate_default_rows(DEFAULT_PARITY, &default_names()));
}

#[test]
fn default_parity_should_Fail_When_NewDefaultCheckHasNoRow() {
    let mut defaults = default_names();
    defaults.insert("foo-check".to_string());
    let errors = validate_default_rows(DEFAULT_PARITY, &defaults);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("foo-check"));
    assert!(errors[0].contains("classify it as Supported/NotApplicable/Planned"));
}

#[test]
fn default_parity_should_Fail_When_RowNotInDefaultChecks() {
    let rows = [
        DEFAULT_PARITY,
        &[not_applicable("go-blank-imports-old", "Old.")],
    ]
    .concat();
    let errors = validate_default_rows(&rows, &default_names());
    assert!(
        errors.iter().any(|e| e.contains("go-blank-imports-old")),
        "{errors:?}"
    );
}

#[test]
fn parity_should_Fail_When_AliasRowForNonRustNameIsDeleted() {
    // A language-parity row must not excuse a missing Rust alias row (e.g. `go-error-context`).
    for name in ["go-error-context", "file-complexity", "primitive-obsession"] {
        let rows: Vec<ParityRow> = DEFAULT_PARITY
            .iter()
            .copied()
            .filter(|r| r.name != name)
            .collect();
        let errors = validate_default_rows(&rows, &default_names());
        assert!(
            errors.iter().any(|e| e.contains(name)),
            "{name}: {errors:?}"
        );
    }
    let rows: Vec<ParityRow> = NON_DEFAULT_PARITY
        .iter()
        .copied()
        .filter(|r| r.name != "java-ignored-error")
        .collect();
    let errors = validate_non_default_rows(&rows, &non_default_registry());
    assert!(
        errors.iter().any(|e| e.contains("java-ignored-error")),
        "{errors:?}"
    );
}

#[test]
fn non_default_parity_should_PassOnHead_When_TablesMatchRegistries() {
    assert_no_errors(validate_non_default_rows(
        NON_DEFAULT_PARITY,
        &non_default_registry(),
    ));
}

#[test]
fn non_default_parity_should_Pass_When_RowIsModelCheckOnlyInLookupModel() {
    let registered = non_default_registry();
    for name in ["dip-concrete-coupling", "lcom", "content-rules"] {
        assert!(
            registered.contains(name),
            "{name} must resolve via the registry union"
        );
        assert!(NON_DEFAULT_PARITY.iter().any(|r| r.name == name));
    }
}

#[test]
fn non_default_parity_should_Fail_When_RowNotInRegistryUnion() {
    let rows = [NON_DEFAULT_PARITY, &[planned("ghost-check", "#1")]].concat();
    let errors = validate_non_default_rows(&rows, &non_default_registry());
    assert!(
        errors.iter().any(|e| e.contains("ghost-check")),
        "{errors:?}"
    );
}

#[test]
fn registry_union_should_CoverAllFourRegistries_When_RowsDerived() {
    let union = registry_union();
    // One name from each registry; the count is printed because the plan's "65" is a grep tally.
    for name in [
        "duplicate-code",
        "import-cycles",
        "instability",
        "content-rules",
    ] {
        assert!(union.contains(name), "{name} missing from the union");
    }
    eprintln!("registry union: {} names", union.len());
}

#[test]
fn registry_union_should_Fail_When_ModelCheckerMissingFromTables() {
    let mut registered = non_default_registry();
    registered.insert("new-model-check".to_string());
    let errors = validate_non_default_rows(NON_DEFAULT_PARITY, &registered);
    assert!(
        errors.iter().any(|e| e.contains("new-model-check")),
        "{errors:?}"
    );
}

#[test]
fn feature_parity_should_BeExemptFromStaleTest_When_RowIsNotAChecker() {
    let union = registry_union();
    for name in ["affected", "list_callers", "split-refactor-ops"] {
        assert!(FEATURE_PARITY.iter().any(|r| r.name == name), "{name}");
        assert!(!union.contains(name));
    }
    for r in FEATURE_PARITY {
        assert_no_errors(validate_reason_and_issue(r));
    }
    assert!(!validate_reason_and_issue(&not_applicable("affected", "")).is_empty());
}

#[test]
fn no_row_should_appear_in_two_tables_When_TablesAreDisjoint() {
    let mut seen = BTreeSet::new();
    for (_, r) in all_rows() {
        assert!(
            seen.insert(r.name),
            "`{}` appears in more than one table",
            r.name
        );
    }
}

// ---- reasons and issue refs ----------------------------------------------------------------

#[test]
fn not_applicable_should_Fail_When_ReasonEmpty() {
    assert!(!validate_reason_and_issue(&not_applicable("x", "")).is_empty());
    assert!(
        validate_reason_and_issue(&not_applicable("x", "Rust has no such construct.")).is_empty()
    );
}

#[test]
fn not_applicable_reasons_should_MeetQualityBar_When_TablesRendered() {
    for (_, r) in all_rows() {
        assert_no_errors(validate_reason_and_issue(r));
    }
    let too_long: &'static str = "X".repeat(201).leak();
    for bad in ["lowercase start.", "Contains TODO here.", too_long] {
        assert!(
            !validate_reason_and_issue(&not_applicable("x", bad)).is_empty(),
            "{bad:?}"
        );
    }
}

#[test]
fn planned_rows_should_HaveIssueRef_When_RowIsPlanned() {
    for (_, r) in all_rows() {
        if let RustParity::Planned { issue, .. } = r.parity {
            assert!(is_issue_ref(issue), "`{}` has {issue:?}", r.name);
        }
    }
}

#[test]
fn planned_row_should_Fail_When_ReasonLacksIssueNumber() {
    for bad in ["later", "#TBD", "", "#12 later"] {
        let row = row(
            "x",
            RustParity::Planned {
                issue: bad,
                needs_approval: false,
            },
        );
        assert!(!validate_reason_and_issue(&row).is_empty(), "{bad:?}");
    }
}

#[test]
fn planned_rows_should_CiteOwnIssue_When_NotTheClosedUmbrella() {
    let mut seen = BTreeSet::new();
    for (_, r) in all_rows() {
        if let RustParity::Planned { issue, .. } = r.parity {
            assert_ne!(issue, "#184", "`{}` cites the closed umbrella", r.name);
            assert!(seen.insert(issue), "`{}` shares issue {issue}", r.name);
        }
    }
}

#[test]
fn hierarchy_rows_should_HaveNotApplicableReason_When_NoRustAnalogue() {
    for name in [
        "remove-subclass",
        "collapse-hierarchy",
        "push-down-field",
        "pull-up-constructor-body",
        "pull-up-field",
        "push-down-method",
    ] {
        let (_, r) = find_checker_row(name).expect(name);
        assert!(
            matches!(r.parity, RustParity::NotApplicable(reason) if !reason.is_empty()),
            "{name}"
        );
    }
}

#[test]
fn split_refactor_ops_should_BeSupportedByDefault_When_RustPlansLand() {
    let r = FEATURE_PARITY
        .iter()
        .find(|r| r.name == "split-refactor-ops")
        .expect("row");
    assert!(
        matches!(
            r.parity,
            RustParity::Supported {
                via: Reach::ExtractorEmits("rust_split_plan")
            }
        ),
        "{:?}",
        r.parity
    );
    assert!(
        RUST_FIXTURES
            .iter()
            .any(|(n, _)| *n == "split-refactor-ops")
    );
}

#[test]
fn type_edge_feature_rows_should_BeSupported_When_TraitEdgesLand() {
    for name in ["list_supertypes", "list_subtypes"] {
        let r = FEATURE_PARITY.iter().find(|r| r.name == name).expect(name);
        assert!(
            matches!(
                r.parity,
                RustParity::Supported {
                    via: Reach::ExtractorEmits("type_edges")
                }
            ),
            "{name}"
        );
        assert!(DEFAULT_PARITY.iter().all(|d| d.name != name));
        assert!(RUST_FIXTURES.iter().any(|(n, _)| *n == name), "{name}");
    }
}

#[test]
fn e1a_rows_should_FlipToSupported_When_BehaviorLands() {
    for name in ["content-rules", "naming-rules"] {
        let r = NON_DEFAULT_PARITY
            .iter()
            .find(|r| r.name == name)
            .expect(name);
        assert!(
            matches!(
                r.parity,
                RustParity::Supported {
                    via: Reach::ExtractorEmits("declarations")
                }
            ),
            "{name}"
        );
        let (_, count) = RUST_FIXTURES
            .iter()
            .map(|(n, f)| (*n, f()))
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("no fixture for {name}"));
        assert!(count > 0, "{name} fixture did not fire");
    }
}

// ---- Reach proofs ----------------------------------------------------------------------

#[test]
fn every_supported_row_should_ProveItsReach_When_GuardRuns() {
    let repo = extractor_repo();
    let errors: Vec<String> = all_rows()
        .filter_map(|(table, r)| match r.parity {
            RustParity::Supported { via } => check_reach(r.name, table, via, &repo).err(),
            _ => None,
        })
        .collect();
    assert_no_errors(errors);
}

#[test]
fn scope_glob_reach_should_Fail_When_CheckScopeIsGoOnly() {
    let repo = extractor_repo();
    let err = check_reach(
        "primitive-obsession",
        Table::Default,
        Reach::ScopeGlob,
        &repo,
    )
    .unwrap_err();
    assert!(err.contains("scope"), "{err}");
    assert!(check_reach("rust-file-size", Table::Default, Reach::ScopeGlob, &repo).is_ok());
}

#[test]
fn sibling_reach_should_Pass_When_SiblingRegisteredSupportedAndRustScoped() {
    let repo = extractor_repo();
    // `rust-file-size` stands in for a landed sibling until the real ones exist.
    assert!(
        check_reach(
            "go-file-size",
            Table::Default,
            Reach::Sibling("rust-file-size"),
            &repo
        )
        .is_ok()
    );
    for bad in ["no-such-rust-check", "go-file-size", "duplicate-code-fuzzy"] {
        assert!(
            check_reach("x", Table::Default, Reach::Sibling(bad), &repo).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn extractor_emits_reach_should_Fail_When_ParamsEmptyOnRustFixture() {
    let empty = TempRepo::new(
        "rust-parity-empty",
        &[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", ""),
        ],
    );
    let err = check_reach(
        "parameter-object",
        Table::Default,
        Reach::ExtractorEmits("params"),
        &empty,
    )
    .unwrap_err();
    assert!(err.contains("params"), "{err}");
    let err = check_reach(
        "x",
        Table::Default,
        Reach::ExtractorEmits("no_such"),
        &empty,
    )
    .unwrap_err();
    assert!(err.contains("no extractor"), "{err}");
}

#[test]
fn extractor_emits_reach_should_Pass_When_ImportGraphHasEdges() {
    let repo = extractor_repo();
    assert!(
        check_reach(
            "import-cycles",
            Table::NonDefault,
            Reach::ExtractorEmits("import_graph"),
            &repo
        )
        .is_ok()
    );
}

#[test]
fn opt_in_reach_should_Fail_When_TargetIsInDefaultChecks() {
    let repo = extractor_repo();
    let err = check_reach("x", Table::Default, Reach::OptIn("rust-file-size"), &repo).unwrap_err();
    assert!(err.contains("default_checks"), "{err}");
    assert!(
        check_reach(
            "x",
            Table::Default,
            Reach::OptIn("duplicate-code-fuzzy"),
            &repo
        )
        .is_ok()
    );
    assert!(check_reach("x", Table::Default, Reach::OptIn("not-registered"), &repo).is_err());
}

#[test]
fn sibling_row_should_UseOptIn_When_SiblingRegisteredNonDefault() {
    let repo = extractor_repo();
    let err = check_reach(
        "go-ignored-error",
        Table::Default,
        Reach::Sibling("duplicate-code-fuzzy"),
        &repo,
    )
    .unwrap_err();
    assert!(err.contains("Supported{OptIn}"), "{err}");
}

// ---- fixtures ----------------------------------------------------------------------------

fn zero_fixture() -> usize {
    0
}

fn one_fixture() -> usize {
    1
}

#[test]
fn supported_row_should_FireOnRustFixture_When_InRustFixtures() {
    let rows: Vec<_> = all_rows().collect();
    assert_no_errors(validate_fixtures(&rows, RUST_FIXTURES));
}

#[test]
fn supported_row_should_Fail_When_FixtureMissingOrZeroFindings() {
    let supported = supported("x", Reach::ScopeGlob);
    let rows = [(Table::Default, &supported)];
    let missing = validate_fixtures(&rows, &[]);
    assert!(missing[0].contains("no RUST_FIXTURES entry") && missing[0].contains("`x`"));
    let zero = validate_fixtures(&rows, &[("x", zero_fixture as Fixture)]);
    assert!(zero[0].contains("0 findings"));
    assert!(validate_fixtures(&rows, &[("x", one_fixture as Fixture)]).is_empty());
}

#[test]
fn day_one_rows_should_Fire_When_RustFixturesRun() {
    let day_one = [
        "duplicate-code",
        "duplicate-code-cross-file",
        "duplicate-code-fuzzy",
        "rust-file-size",
        "syntax-rules-rust",
        "comment-quality-rust",
        "inline-ignore",
        "import-cycles",
        "instability",
        "layering",
        "coupling",
        "component-deps",
        "dip-concrete-coupling",
    ];
    for name in day_one {
        let (_, count) = RUST_FIXTURES
            .iter()
            .map(|(n, f)| (*n, f()))
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("no fixture for {name}"));
        assert!(count > 0, "{name} fixture did not fire");
        let (_, r) = find_checker_row(name).unwrap();
        assert!(matches!(r.parity, RustParity::Supported { .. }), "{name}");
    }
}

#[test]
fn syntax_rules_rust_should_FireReplaceMagicLiteral_When_NumberRepeated() {
    let checker = crate::checker::lookup("syntax-rules-rust").unwrap();
    let findings = crate::test_support::check_rust_source(
        checker.as_ref(),
        super::fixtures::MAGIC_LITERAL_SRC,
    )
    .unwrap();
    assert!(
        findings
            .iter()
            .any(|f| f.message.contains("[replace-magic-literal]")),
        "{findings:?}"
    );
}

#[test]
fn duplicate_code_fixtures_should_NotRelyOnUseBlocks_When_RustFixturesAuthored() {
    // Issue #102: a variant whose only duplication is `use` lines must not fire.
    let uses = "use std::collections::HashMap;\nuse std::collections::HashSet;\nuse std::fmt::Display;\nuse std::io::Read;\nuse std::path::Path;\nuse std::sync::Arc;\n";
    let src = format!("{uses}\nfn a() {{}}\n");
    let repo = TempRepo::new("rust-parity-use", &[("src/lib.rs", &src)]);
    let findings = repo
        .run_file_checker("duplicate-code", "src/lib.rs")
        .unwrap();
    assert!(findings.is_empty(), "{findings:?}");
    let (_, fixture) = RUST_FIXTURES
        .iter()
        .find(|(n, _)| *n == "duplicate-code")
        .unwrap();
    assert!(fixture() > 0);
}

// ---- documentation -------------------------------------------------------------------------

fn missing_from_doc(doc: &str) -> Vec<String> {
    all_rows()
        .map(|(t, r)| matrix_line(t, r))
        .filter(|line| !doc.contains(line.as_str()))
        .collect()
}

#[test]
fn doc_matrix_should_ContainEveryRow_When_ParityTablesRendered() {
    assert_no_errors(
        missing_from_doc(DOC)
            .into_iter()
            .map(|l| format!("missing: {l}"))
            .collect(),
    );
}

#[test]
fn doc_matrix_should_Fail_When_RowMissingFromDoc() {
    let (t, r) = find_checker_row("rust-file-size").unwrap();
    let doc = DOC.replace(&matrix_line(t, r), "");
    let missing = missing_from_doc(&doc);
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(missing[0].contains("rust-file-size"));
}

#[test]
fn doc_matrix_should_ListOptInNote_When_RowIsSupportedOptIn() {
    let opt_in: Vec<_> = all_rows()
        .filter(|(t, r)| status_label(*t, &r.parity) == STATUS_LABELS[2])
        .collect();
    assert!(!opt_in.is_empty());
    for (t, r) in opt_in {
        let line = matrix_line(t, r);
        assert!(line.contains("(enable: see [opt-in](#opt-in))"), "{line}");
        assert!(DOC.contains(&line), "{line}");
    }
}

#[test]
fn doc_mapping_should_ContainEveryCheckerRow_When_MappingTableRendered() {
    let errors: Vec<String> = all_rows()
        .filter(|(_, r)| r.group == Group::Checker)
        .map(|(t, r)| mapping_line(t, r))
        .filter(|l| !DOC.contains(l.as_str()))
        .map(|l| format!("missing mapping line: {l}"))
        .collect();
    assert_no_errors(errors);
}

#[test]
fn doc_should_PinAnchors_When_ToolOutputLinksToThem() {
    for anchor in ["opt-in", "suppress", "what-changed"] {
        assert!(
            DOC.contains(&format!("<a id=\"{anchor}\"></a>")),
            "{anchor}"
        );
    }
}

#[test]
fn doc_legend_should_ListEveryStatusLabel_When_LegendRendered() {
    for label in STATUS_LABELS {
        assert!(
            DOC.contains(&format!("| `{label}` |")),
            "legend lacks {label}"
        );
    }
}

#[test]
fn doc_should_CarryLastVerifiedDate_When_TablesChange() {
    assert!(
        DOC.contains(&format!("Last verified: {TABLE_LAST_VERIFIED}")),
        "bump the doc date together with TABLE_LAST_VERIFIED"
    );
}

#[test]
fn doc_check_names_should_BeRegistered_When_BacktickedInDoc() {
    let mut known: BTreeSet<String> = registry_union();
    known.extend(default_names());
    known.extend(all_rows().map(|(_, r)| r.name.to_string()));
    known.extend(planned_sibling_names().into_iter().map(String::from));
    // Sub-rules inside `syntax-rules-rust`, not checks.
    known.insert("replace-magic-literal".to_string());
    let token = Regex::new(r"`([a-z][a-z0-9]*(?:-[a-z0-9]+)+)`").unwrap();
    let unknown: BTreeSet<&str> = token
        .captures_iter(DOC)
        .map(|c| c.get(1).unwrap().as_str())
        .filter(|t| !known.contains(*t))
        .collect();
    assert!(
        unknown.is_empty(),
        "unregistered check names in docs/rust-parity.md: {unknown:?}"
    );
}

#[test]
fn new_checker_registration_should_RunRobustnessFixtures_When_RustSiblingAdded() {
    let mut ran = 0;
    for checker in crate::test_support::rust_capable_checkers() {
        crate::test_support::assert_robust_on_adversarial_rust(checker.as_ref());
        ran += 1;
    }
    assert!(ran > 0);
}

const TYPE_EDGE_FIXTURE: &str = "pub trait Repo { fn get(&self) -> u32; }\npub trait A {}\npub trait B {}\npub trait C: A + B {}\n\
pub struct Db { inner: Inner }\npub struct Inner;\n\
impl Inner { pub fn get(&self) -> u32 { 1 } }\n\
impl Repo for Db { fn get(&self) -> u32 { self.inner.get() } }\n\
pub struct Cache { inner: Inner }\n\
impl Repo for Cache { fn get(&self) -> u32 { self.inner.get() } }\n\
impl Db { fn helper(&self) -> u32 { self.inner.get() } pub fn run(&self) -> u32 { self.helper() } }\n";

fn type_edge_audit_model(with_edges: bool) -> crate::arch_model::ArchModel {
    let repo = TempRepo::new(
        "rust-type-edge-audit",
        &[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", TYPE_EDGE_FIXTURE),
        ],
    );
    let mut model = crate::arch_model::build_model_from_files(
        repo.root(),
        repo.files(),
        &crate::arch_model::PruneConfig {
            include_private: true,
        },
    )
    .unwrap();
    if !with_edges {
        model.type_edges.clear();
    }
    model
}

#[test]
fn type_edge_consumers_should_BeUnchanged_When_RustEdgesPresent() {
    let with = type_edge_audit_model(true);
    let without = type_edge_audit_model(false);
    assert!(
        with.type_edges.iter().any(|e| e.resolved),
        "fixture must produce resolved Rust type edges"
    );
    let cfg = crate::config::ArchitectureConfig::default();
    let messages = |c: &dyn crate::architecture_checks::ArchModelChecker, m| -> Vec<String> {
        c.check(m, &cfg).into_iter().map(|f| f.message).collect()
    };
    let mut changed = Vec::new();
    for c in crate::architecture_checks::model_registry() {
        if messages(c.as_ref(), &with) != messages(c.as_ref(), &without) {
            changed.push(c.name().to_string());
        }
    }
    assert!(
        changed.is_empty(),
        "checks whose Rust output depends on type_edges need an audit row and allow-list: {changed:?}"
    );
}

const AUDITED_CONSUMERS: &[&str] = &[
    "middle_man.rs",
    "isp_fat_interface.rs",
    "feature_envy.rs",
    "god_class.rs",
    "extract_class.rs",
    "extract_superclass.rs",
    "lsp.rs",
    "arch_export.rs",
    "arch_diagram.rs",
    "mcp.rs",
    "go_package_focus.rs",
    "split_sim/refs.rs",
    "single_call_site_delegation.rs",
];

#[test]
fn type_edge_audit_table_should_ClassifyEveryConsumer_When_DocRendered() {
    let section = DOC
        .split("## type_edges consumer audit")
        .nth(1)
        .and_then(|s| s.split("\n## ").next())
        .expect("audit section present");
    let rows: Vec<Vec<&str>> = section
        .lines()
        .filter(|l| l.starts_with("| `"))
        .map(|l| l.split('|').map(str::trim).collect())
        .collect();
    for consumer in AUDITED_CONSUMERS {
        let row = rows
            .iter()
            .find(|r| r[1] == format!("`{consumer}`"))
            .unwrap_or_else(|| panic!("no audit row for {consumer}"));
        assert!(
            ["fires", "inert", "needs allow-list"].contains(&row[2]),
            "{consumer}: status `{}` is outside the closed set",
            row[2]
        );
        assert!(!row[3].is_empty(), "{consumer}: empty note");
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join(consumer);
        assert!(src.exists(), "{consumer} does not exist");
    }
    assert_eq!(rows.len(), AUDITED_CONSUMERS.len(), "unlisted audit rows");
    assert!(
        !section.contains("needs allow-list |"),
        "a flagged consumer needs an allow-list entry and a test (Task 1.4e)"
    );
}

// ---- coverage API (Task 1.8a) ---------------------------------------------------------

fn state_of_none(_: &str) -> CheckState {
    CheckState::default()
}

#[test]
fn coverage_for_should_MapEveryRow_When_TablesIterated() {
    let mut seen = 0;
    for (_, r) in checker_rows() {
        seen += 1;
        let label = status_for(r.name, &|_| CheckState {
            in_config: true,
            ..CheckState::default()
        })
        .label;
        assert_eq!(
            Label::ALL.iter().filter(|l| **l == label).count(),
            1,
            "`{}`",
            r.name
        );
        match (coverage_for(r.name), &r.parity) {
            (Coverage::NotApplicable(a), RustParity::NotApplicable(b)) => assert_eq!(a, *b),
            (
                Coverage::Planned { issue, approved },
                RustParity::Planned {
                    issue: i,
                    needs_approval,
                },
            ) => {
                assert_eq!((issue, approved), (*i, !*needs_approval));
            }
            (Coverage::Supported | Coverage::OptIn, RustParity::Supported { .. }) => {}
            (c, p) => panic!("`{}`: {c:?} does not match {p:?}", r.name),
        }
    }
    assert_eq!(seen, DEFAULT_PARITY.len() + NON_DEFAULT_PARITY.len());
}

#[test]
fn coverage_for_should_BeUnmapped_When_NameHasNoRow() {
    for name in [
        "my-plugin-check",
        "user-command-check",
        "list_supertypes",
        "",
    ] {
        assert_eq!(coverage_for(name), Coverage::Unmapped, "{name:?}");
        assert_eq!(label_for(name, &CheckState::default()), Label::Unmapped);
    }
}

#[test]
fn label_constants_should_MatchStatusLabels_When_EnumRendered() {
    for (i, l) in Label::ALL.iter().enumerate() {
        assert_eq!(l.as_str(), STATUS_LABELS[i]);
    }
    let slugs: BTreeSet<_> = Label::ALL.iter().map(|l| l.slug()).collect();
    assert_eq!(slugs.len(), 8);
    assert!(Label::ALL.iter().all(|l| l.slug() != l.as_str()));
}

#[test]
fn label_for_should_FollowPrecedence_When_StatesCombine() {
    let off = CheckState::default();
    let disabled = CheckState {
        disabled: true,
        ..off
    };
    let enabled = CheckState {
        in_config: true,
        ..off
    };
    // N/A and Planned keep their label even when the user also disabled them.
    assert_eq!(
        label_for("go-blank-imports", &disabled),
        Label::NotApplicable
    );
    // A Supported check disabled by config is Disabled; opt-in too.
    assert_eq!(label_for("rust-file-size", &disabled), Label::Disabled);
    assert_eq!(label_for("import-cycles", &disabled), Label::Disabled);
    // Opt-in: off unless in config.
    assert_eq!(label_for("import-cycles", &off), Label::OptInOff);
    assert_eq!(
        label_for("import-cycles", &enabled),
        Label::SupportedOptInEnabled
    );
    assert_eq!(label_for("rust-file-size", &off), Label::Supported);
}

#[test]
fn status_for_should_AddSuffixesInFixedOrder_When_AllApply() {
    let state = |_: &str| CheckState {
        in_config: true,
        disabled: false,
        not_run: Some(NotRunReason::SingleFileMode),
        promoted_in: Some("v0.2.0"),
    };
    let s = status_for("rust-file-size", &state);
    assert_eq!(
        s.render(),
        "Supported (new default in v0.2.0) (not run: single-file mode)"
    );
    let off = status_for("import-cycles", &state_of_none);
    assert_eq!(
        off.render(),
        "Opt-in (off by default) (enable: kibitzer check enable import-cycles)"
    );
    // not-run applies only to a Supported label.
    let na = status_for("go-blank-imports", &state);
    assert!(!na.render().contains("not run"));
}

#[test]
fn status_for_should_RenderDetailForms_When_RowIsNaOrPlanned() {
    let na = status_for("go-blank-imports", &state_of_none).render();
    assert!(na.starts_with("Not applicable for Rust (reason: "), "{na}");
    // No Planned check row remains, so the Planned detail form is checked on a literal row.
    let planned = RustParity::Planned {
        issue: "#232",
        needs_approval: true,
    };
    assert_eq!(status_detail(Table::NonDefault, &planned), "(see #232)");
}

#[test]
fn line_should_CutToLimit_When_ReasonIsLong() {
    let long = CheckStatus {
        label: Label::NotApplicable,
        detail: Detail::Reason("x".repeat(400).leak()),
        suffixes: Vec::new(),
        alias_of: None,
    };
    let line = long.line("some-check");
    assert_eq!(line.chars().count(), MAX_LINE_CHARS);
    assert!(line.ends_with(LINE_TRUNCATION_MARK));
    for (_, r) in checker_rows() {
        let l = status_for(r.name, &state_of_none).line(r.name);
        assert!(l.chars().count() <= MAX_LINE_CHARS && l.is_ascii(), "{l}");
    }
}

#[test]
fn alias_rows_should_ShowSiblingLabel_When_SiblingServesGoNamedCheck() {
    // No row is an alias until a Sibling/OptIn row for a Go-named check lands, so the
    // alias path is exercised through the pure helpers on a synthetic sibling state.
    let sibling_off = CheckState::default();
    let st = coverage::alias_status("import-cycles", &sibling_off, &|_| sibling_off);
    assert_eq!(st.label, Label::OptInOff);
    assert_eq!(
        st.render(),
        "Opt-in (off by default) (alias of import-cycles)"
    );
    let disabled = CheckState {
        disabled: true,
        ..sibling_off
    };
    let st = coverage::alias_status("import-cycles", &disabled, &|_| sibling_off);
    assert_eq!(
        st.render(),
        "Disabled (by config) (alias of import-cycles, sibling unaffected)"
    );
}

#[test]
fn status_filter_should_MapSlugsToLabels_When_Parsed() {
    assert_eq!(labels_for_status("opt-in-off"), Some(vec![Label::OptInOff]));
    assert_eq!(
        labels_for_status("opt-in"),
        Some(vec![Label::SupportedOptInEnabled, Label::OptInOff])
    );
    assert_eq!(labels_for_status("nope"), None);
    assert_eq!(status_slugs().len(), 9);
}

#[test]
fn optin_snippet_should_EnableCheck_When_AppliedToTempRepo() {
    let rows = optin_rows();
    let expected: Vec<&str> = all_rows()
        .filter(|(t, r)| {
            *t == Table::NonDefault
                && matches!(r.parity, RustParity::Supported { .. })
                && status_label(*t, &r.parity) == STATUS_LABELS[2]
                && alias_of(r.name).is_none()
        })
        .map(|(_, r)| r.name)
        .collect();
    assert_eq!(rows, expected, "every own-name opt-in row has a snippet");
    for name in rows {
        let snippet = optin_snippet(name).unwrap();
        assert!(DOC.contains(&snippet), "doc lacks the snippet for `{name}`");
        let config: crate::config::Config = serde_json::from_str(&snippet).expect(name);
        assert_eq!(config.checks.len(), 1, "{name}");
        let check = &config.checks[0];
        assert_eq!(check.name, name);
        assert!(
            check.is_per_file() == check.checker.is_some(),
            "{name}: kind matches field"
        );
        let resolves = match (&check.checker, &check.architecture_checker) {
            (Some(c), None) => crate::checker::lookup(c).is_some(),
            (None, Some(a)) => crate::check::lookup_any_architecture_checker(a).is_some(),
            _ => false,
        };
        assert!(resolves, "{name}: snippet names a registered engine");
        let (_, fixture) = RUST_FIXTURES
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("`{name}` has no RUST_FIXTURES entry"));
        assert!(fixture() > 0, "`{name}` does not fire on its fixture");
    }
}

#[test]
fn optin_snippet_should_BeAbsent_When_CheckIsNotOptIn() {
    assert_eq!(optin_snippet("rust-file-size"), None);
    assert_eq!(optin_snippet("lcom"), None);
    assert_eq!(optin_snippet("nope"), None);
}

// ---- Task 1.9g: Rust-scoped escape for whole-repo model checks ------------------------

const PARAMETER_OBJECT_GO: &str = "package po\n\nfunc A(host string, port int, tls bool) {}\nfunc B(host string, port int, tls bool) {}\nfunc C(host string, port int, tls bool) {}\n";
const PARAMETER_OBJECT_RUST: &str = "pub fn a(host: String, port: u16, tls: bool) {}\npub fn b(host: String, port: u16, tls: bool) {}\npub fn c(host: String, port: u16, tls: bool) {}\n";

/// `[parameter-object]` lines a batch run prints for a repo with a Go and a Rust cluster and
/// `scope` as the check's scope override.
fn parameter_object_lines(scope: &str) -> Vec<String> {
    let config = format!(
        r#"{{"checks":[{{"name":"parameter-object","architecture_checker":"parameter-object","severity":"advisory","scope":[{scope}],"triggers":["batch"]}}]}}"#
    );
    let repo = TempRepo::new(
        "rust-parity-scope-recipe",
        &[
            ("po.go", PARAMETER_OBJECT_GO),
            ("src/lib.rs", PARAMETER_OBJECT_RUST),
            (".kibitzer/inspect.json", &config),
        ],
    );
    let (_, lines) = crate::run::run_batch_collect(
        repo.root(),
        "batch",
        crate::inline_ignores::InlineIgnoreMode::Apply,
        false,
        None,
    )
    .unwrap();
    lines
        .into_iter()
        .filter(|l| l.contains("[parameter-object]"))
        .collect()
}

#[test]
fn model_check_rust_scope_recipe_should_LeaveGoActive_When_RsExcluded() {
    let lines = parameter_object_lines(r#""!**/*.rs""#);
    assert!(lines.iter().any(|l| l.contains("po.go")), "{lines:?}");
    assert!(lines.iter().all(|l| !l.contains(".rs")), "{lines:?}");
}

/// A whole-repo model check honors `scope`: excluding Go drops the Go finding and keeps Rust.
#[test]
fn model_check_scope_exclusion_should_FilterFindings_When_ScopeExcludesTheFile() {
    let lines = parameter_object_lines(r#""!**/*.go""#);
    assert!(lines.iter().all(|l| !l.contains("po.go")), "{lines:?}");
    let unscoped = parameter_object_lines(r#""**/*""#);
    assert!(unscoped.iter().any(|l| l.contains("po.go")), "{unscoped:?}");
}

/// `[parameter-object]` lines for a batch run over one Go file with the default scope.
fn parameter_object_lines_for_go(
    go: &str,
    mode: crate::inline_ignores::InlineIgnoreMode,
) -> Vec<String> {
    let config = r#"{"checks":[{"name":"parameter-object","architecture_checker":"parameter-object","severity":"advisory","triggers":["batch"]}]}"#;
    let repo = TempRepo::new(
        "model-check-inline-ignore",
        &[("po.go", go), (".kibitzer/inspect.json", config)],
    );
    let (_, lines) =
        crate::run::run_batch_collect(repo.root(), "batch", mode, false, None).unwrap();
    lines
        .into_iter()
        .filter(|l| l.contains("[parameter-object]") || l.contains("inline-ignore"))
        .collect()
}

fn po_go_with_first_line(directive: &str) -> String {
    format!(
        "package po\n\n{directive}\nfunc A(host string, port int, tls bool) {{}}\nfunc B(host string, port int, tls bool) {{}}\nfunc C(host string, port int, tls bool) {{}}\n"
    )
}

#[test]
fn model_check_inline_ignore_should_DropFinding_When_DirectiveSitsAboveAnchor() {
    use crate::inline_ignores::InlineIgnoreMode::Apply;
    let baseline = parameter_object_lines_for_go(&po_go_with_first_line("// plain"), Apply);
    assert!(baseline.iter().any(|l| l.contains("po.go")), "{baseline:?}");
    let anchor = baseline
        .iter()
        .find(|l| l.contains("po.go"))
        .unwrap()
        .clone();
    let line_no: usize = anchor
        .split("po.go:")
        .nth(1)
        .unwrap()
        .split(':')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let lines: Vec<String> = (1..=6).map(|_| String::new()).collect();
    let _ = lines;
    // Insert the directive directly above the anchor row.
    let mut src: Vec<String> = po_go_with_first_line("// plain")
        .lines()
        .map(String::from)
        .collect();
    src.insert(
        line_no - 1,
        "// kibitzer:ignore parameter-object -- accepted cluster, tracked elsewhere".into(),
    );
    let ignored = parameter_object_lines_for_go(&(src.join("\n") + "\n"), Apply);
    assert!(
        ignored.iter().all(|l| !l.contains("[parameter-object]")),
        "{ignored:?}"
    );
    assert!(
        ignored.iter().all(|l| !l.contains("unused-ignore")),
        "{ignored:?}"
    );
}

#[test]
fn model_check_inline_ignore_should_KeepFinding_When_RuleIsWrong() {
    use crate::inline_ignores::InlineIgnoreMode::Apply;
    let baseline = parameter_object_lines_for_go(&po_go_with_first_line("// plain"), Apply);
    let anchor = baseline
        .iter()
        .find(|l| l.contains("po.go"))
        .unwrap()
        .clone();
    let line_no: usize = anchor
        .split("po.go:")
        .nth(1)
        .unwrap()
        .split(':')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut src: Vec<String> = po_go_with_first_line("// plain")
        .lines()
        .map(String::from)
        .collect();
    src.insert(
        line_no - 1,
        "// kibitzer:ignore god-class -- wrong rule for this finding".into(),
    );
    let lines = parameter_object_lines_for_go(&(src.join("\n") + "\n"), Apply);
    assert!(
        lines.iter().any(|l| l.contains("[parameter-object]")),
        "{lines:?}"
    );
}

#[test]
fn model_check_inline_ignore_should_KeepFinding_When_ReasonMissing() {
    use crate::inline_ignores::InlineIgnoreMode::Apply;
    let baseline = parameter_object_lines_for_go(&po_go_with_first_line("// plain"), Apply);
    let anchor = baseline
        .iter()
        .find(|l| l.contains("po.go"))
        .unwrap()
        .clone();
    let line_no: usize = anchor
        .split("po.go:")
        .nth(1)
        .unwrap()
        .split(':')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut src: Vec<String> = po_go_with_first_line("// plain")
        .lines()
        .map(String::from)
        .collect();
    src.insert(line_no - 1, "// kibitzer:ignore parameter-object".into());
    let lines = parameter_object_lines_for_go(&(src.join("\n") + "\n"), Apply);
    assert!(
        lines.iter().any(|l| l.contains("[parameter-object]")),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.contains("[ignore-syntax]")),
        "{lines:?}"
    );
}

#[test]
fn model_check_inline_ignore_should_ShowFinding_When_InlineIgnoresDisabled() {
    use crate::inline_ignores::InlineIgnoreMode::Disabled;
    let baseline = parameter_object_lines_for_go(&po_go_with_first_line("// plain"), Disabled);
    let anchor = baseline
        .iter()
        .find(|l| l.contains("po.go"))
        .unwrap()
        .clone();
    let line_no: usize = anchor
        .split("po.go:")
        .nth(1)
        .unwrap()
        .split(':')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let mut src: Vec<String> = po_go_with_first_line("// plain")
        .lines()
        .map(String::from)
        .collect();
    src.insert(
        line_no - 1,
        "// kibitzer:ignore parameter-object -- accepted cluster, tracked elsewhere".into(),
    );
    let lines = parameter_object_lines_for_go(&(src.join("\n") + "\n"), Disabled);
    assert!(
        lines.iter().any(|l| l.contains("[parameter-object]")),
        "{lines:?}"
    );
}

#[test]
fn promoted_tag_should_ShowMarker_When_RunningCrateIsOnPromotionMinorLine() {
    use super::coverage::promoted_tag;
    let table = [("import-cycles", "v0.2.0")];
    assert_eq!(
        promoted_tag(&table, "0.2.0", "import-cycles"),
        Some("v0.2.0")
    );
    assert_eq!(
        promoted_tag(&table, "0.2.7", "import-cycles"),
        Some("v0.2.0")
    );
}

#[test]
fn promoted_tag_should_HideMarker_When_RunningCrateIsOnAnotherMinorOrMajorLine() {
    use super::coverage::promoted_tag;
    let table = [("import-cycles", "v0.2.0")];
    assert_eq!(promoted_tag(&table, "0.1.30", "import-cycles"), None);
    assert_eq!(promoted_tag(&table, "0.3.0", "import-cycles"), None);
    assert_eq!(promoted_tag(&table, "1.2.0", "import-cycles"), None);
}

#[test]
fn promoted_tag_should_ReturnNone_When_CheckNotPromotedOrVersionMalformed() {
    use super::coverage::promoted_tag;
    let table = [("import-cycles", "v0.2.0")];
    assert_eq!(promoted_tag(&table, "0.2.0", "layering"), None);
    assert_eq!(promoted_tag(&table, "garbage", "import-cycles"), None);
}

#[test]
fn promoted_in_should_MatchADocEntry_When_CheckHasBeenPromoted() {
    for (name, tag) in PROMOTED_IN {
        assert!(
            DOC.contains(&format!("`{name}` is now on by default for Rust ({tag})")),
            "{name} has no What-changed entry for {tag}"
        );
    }
}

#[test]
fn promoted_in_should_BeNone_When_CheckWasNeverPromoted() {
    assert_eq!(promoted_in("rust-file-size"), None);
}

#[test]
fn promoted_in_should_ListOnlyKnownChecks_When_TableHasEntries() {
    for (name, tag) in PROMOTED_IN {
        assert!(
            find_checker_row(name).is_some(),
            "{name} is not a known check"
        );
        assert!(tag.starts_with('v'), "{tag}");
    }
}

#[test]
fn coverage_for_should_BeNotApplicable_When_NameIsT03hExemptAndUnrowed() {
    assert!(matches!(
        coverage_for("split-loop-typescript"),
        Coverage::NotApplicable(_)
    ));
    assert!(matches!(coverage_for("my-lint"), Coverage::Unmapped));
}
