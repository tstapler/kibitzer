#![allow(non_snake_case)]

//! Task T0.3g: every model-check cell of the gap table (rows 24 to 44) is run through the same
//! dispatch as `kibitzer check architecture <name> <dir>` on a small per-language fixture from
//! `testdata/language-parity-model/<engine name>/<lang>/`. A `Supported` cell must produce a
//! finding for every name it lists; any other cell that has a fixture must stay silent, so a
//! table that drifts from the extractors fails here in either direction.

use std::collections::BTreeSet;
use std::path::Path;

use super::*;
use crate::config::{Check, default_checks};
use crate::test_support::TempRepo;

type Files = Vec<(String, String)>;

// Re-checking a fixture by hand through the CLI: copy it out of testdata/ first, because
// parameter-object is falsely silent in-repo.
const FIXTURE_ROOT: &str = "testdata/language-parity-model";
/// Comment lines of a 2100-line file: past `MAX_PACKAGE_LINES` (2000).
const OVERSIZED_LINES: usize = 2100;
/// One more importer than `MAX_FAN_IN` (10).
const IMPORTERS: usize = 12;

fn lang_dir(column: Column) -> &'static str {
    match column {
        Column::Go => "go",
        Column::TypeScript => "ts",
        Column::JavaScript => "js",
        Column::Python => "py",
        Column::Java => "java",
        Column::Kotlin => "kt",
    }
}

fn read_tree(dir: &Path, base: &Path, out: &mut Files) {
    for entry in std::fs::read_dir(dir).expect("fixture dir readable") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            read_tree(&path, base, out);
        } else {
            let rel = path.strip_prefix(base).expect("under base");
            let text = std::fs::read_to_string(&path).expect("fixture is utf-8");
            out.push((rel.to_string_lossy().into_owned(), text));
        }
    }
}

/// `package-size` and `coupling` need volume (thousands of lines, a dozen importers), so those
/// two are generated; every other fixture is a committed directory.
pub(super) fn fixture(engine: &str, column: Column) -> Option<Files> {
    let lang = lang_dir(column);
    match engine {
        "package-size"
        | "package-size-typescript"
        | "package-size-javascript"
        | "package-size-python"
        | "package-size-java"
        | "package-size-kotlin" => Some(oversized_package(lang)),
        "coupling" => Some(coupling_files(lang)),
        _ => {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(FIXTURE_ROOT)
                .join(engine)
                .join(lang);
            dir.is_dir().then(|| {
                let mut files = Vec::new();
                read_tree(&dir, &dir, &mut files);
                files
            })
        }
    }
}

fn oversized_package(lang: &str) -> Files {
    let comment = if lang == "py" { "#\n" } else { "//\n" };
    let mut files = vec![(
        format!("a.{lang}"),
        format!(
            "{}{}",
            match lang {
                "go" => "package main\n",
                "java" => "package big;\n",
                "kt" => "package big\n",
                _ => "",
            },
            comment.repeat(OVERSIZED_LINES)
        ),
    )];
    if lang == "go" {
        files.push(("go.mod".into(), "module example.com/x\n\ngo 1.21\n".into()));
    }
    // Python's package key exists only for a directory holding `__init__.py`.
    if lang == "py" {
        files[0].0 = "big/a.py".into();
        files.push(("big/__init__.py".into(), String::new()));
    }
    files
}

/// `hub` imported by `IMPORTERS` sibling packages, each in its own directory.
fn coupling_files(lang: &str) -> Files {
    let mut files = hub_files(lang);
    for i in 0..IMPORTERS {
        if lang == "py" {
            files.push((format!("u{i}/__init__.py"), String::new()));
        }
        files.push(importer_file(lang, i));
    }
    files
}

fn hub_files(lang: &str) -> Files {
    let file = |path: &str, text: &str| (path.to_string(), text.to_string());
    match lang {
        "go" => vec![
            file("go.mod", "module example.com/x\n\ngo 1.21\n"),
            file("hub/hub.go", "package hub\n\nfunc H() {}\n"),
        ],
        "ts" | "js" => vec![(format!("hub/hub.{lang}"), "export function h() {}\n".into())],
        "py" => vec![
            file("hub/__init__.py", ""),
            file("hub/m.py", "def h():\n    pass\n"),
        ],
        "java" => vec![file(
            "hub/Hub.java",
            "package hub;\n\npublic class Hub {}\n",
        )],
        _ => vec![file("hub/Hub.kt", "package hub\n\nclass Hub\n")],
    }
}

fn importer_file(lang: &str, i: usize) -> (String, String) {
    match lang {
        "go" => (
            format!("u{i}/u.go"),
            format!("package u{i}\n\nimport \"example.com/x/hub\"\n\nfunc U() {{ hub.H() }}\n"),
        ),
        "ts" | "js" => (
            format!("u{i}/u.{lang}"),
            format!("import {{ h }} from '../hub/hub';\n\nexport function u{i}() {{ h(); }}\n"),
        ),
        "py" => (
            format!("u{i}/m.py"),
            format!("from hub import m\n\ndef u{i}():\n    m.h()\n"),
        ),
        "java" => (
            format!("u{i}/U.java"),
            format!("package u{i};\n\nimport hub.Hub;\n\npublic class U {{ Hub h; }}\n"),
        ),
        _ => (
            format!("u{i}/U.kt"),
            format!("package u{i}\n\nimport hub.Hub\n\nclass U {{\n    var h: Hub? = null\n}}\n"),
        ),
    }
}

/// Findings of `engine` over `files`, through the dispatch `kibitzer check architecture` uses
/// (per-file `go-type-switch-density` has no architecture entry point, so it runs as a hook would).
/// Findings left after the default catalog's exclusions (`!glob`) for `engine`, so a deliberately
/// excluded language (Python for the hierarchy checks, T3.4a) counts as silent. Positive globs
/// are ignored: `god-class`'s `**/*.rs` would otherwise silence its Go cell.
pub(super) fn finding_count(engine: &str, files: &Files, defaults: &[Check]) -> usize {
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let repo = TempRepo::new("language-parity-model", &refs);
    if engine == "go-type-switch-density" {
        return repo.run_file_checker(engine, "a.go").expect("runs").len();
    }
    let config = crate::config::find_config(repo.root())
        .expect("config parses")
        .map(|(c, _)| c.architecture)
        .unwrap_or_default();
    let scope: Vec<String> = defaults
        .iter()
        .find(|c| c.architecture_checker.as_deref() == Some(engine))
        .map_or(&[][..], |c| &c.scope[..])
        .iter()
        .filter(|g| g.starts_with('!'))
        .cloned()
        .collect();
    repo.run_registry_entry(engine, &config)
        .expect("checker runs")
        .iter()
        .filter(|f| {
            f.file.as_ref().is_none_or(|p| {
                let rel = p.strip_prefix(repo.root()).unwrap_or(p);
                crate::glob::matches_scope(&rel.to_string_lossy(), &scope)
            })
        })
        .count()
}

fn model_names(row: &FamilyRow) -> BTreeSet<&'static str> {
    row.cells
        .iter()
        .filter_map(|c| match c {
            LangParity::Supported {
                via: Reach::Model { names, .. },
                ..
            } => Some(names.iter().copied()),
            _ => None,
        })
        .flatten()
        .collect()
}

fn supported_model_names(cell: &LangParity) -> Option<&'static [&'static str]> {
    match cell {
        LangParity::Supported {
            via: Reach::Model { names, .. },
            ..
        } => Some(names),
        _ => None,
    }
}

/// Errors for one `Supported` model cell: every listed name needs a fixture that fires.
fn check_supported(key: &str, column: Column, names: &[&str], defaults: &[Check]) -> Vec<String> {
    let mut errors = Vec::new();
    for name in names {
        let at = format!("`{key}` / {} / `{name}`", column.label());
        match fixture(engine(name, defaults), column) {
            None => errors.push(format!("{at}: Supported cell has no fixture")),
            Some(files) if finding_count(engine(name, defaults), &files, defaults) == 0 => {
                errors.push(format!("{at}: Supported cell, fixture is silent"));
            }
            Some(_) => {}
        }
    }
    errors
}

/// Errors for a model-row cell that is not `Supported`: a fixture, where one exists, must be silent.
fn check_gap(row: &FamilyRow, column: Column, defaults: &[Check]) -> Vec<String> {
    let mut errors = Vec::new();
    for name in model_names(row) {
        let Some(files) = fixture(engine(name, defaults), column) else {
            continue;
        };
        if finding_count(engine(name, defaults), &files, defaults) > 0 {
            errors.push(format!(
                "`{}` / {} / `{name}`: fixture fires but the cell is not Supported",
                row.key,
                column.label()
            ));
        }
    }
    errors
}

/// Returns the error list and how many `Supported` cells were proven to fire.
fn validate_model_cells(rows: &[FamilyRow], defaults: &[Check]) -> (Vec<String>, usize) {
    let (mut errors, mut proven) = (Vec::new(), 0);
    for row in rows {
        for column in Column::ALL {
            let cell_errors = match supported_model_names(row.cell(column)) {
                Some(names) => {
                    let found = check_supported(row.key, column, names, defaults);
                    proven += usize::from(found.is_empty());
                    found
                }
                None => check_gap(row, column, defaults),
            };
            errors.extend(cell_errors);
        }
    }
    (errors, proven)
}

#[test]
fn model_cells_should_FireExactlyWhereSupported_When_FixturesRunThroughArchitectureCheckers() {
    let (errors, proven) = validate_model_cells(LANGUAGE_PARITY, &default_checks());
    assert!(errors.is_empty(), "{}", errors.join("\n"));
    assert_eq!(
        proven, MODEL_CELLS,
        "Supported model cells proven by a fixture"
    );
}

/// `Supported` cells of the model-check rows (24 to 43), the structural row (44) and the row-20
/// Go type-switch cell.
const MODEL_CELLS: usize = 56;

#[test]
fn model_cells_should_Fail_When_TableClaimsACellThatNeverFires() {
    let wrong = FamilyRow {
        key: "push-down-method",
        cells: [LangParity::Supported {
            via: Reach::Model {
                names: &["push-down-method"],
                needs: &[],
            },
            new_cell: false,
        }; 6],
    };
    let (errors, _) = validate_model_cells(&[wrong], &default_checks());
    assert!(
        errors
            .iter()
            .any(|e| e.contains("TypeScript") && e.contains("silent")),
        "{errors:?}"
    );
}

#[test]
fn model_cells_should_Fail_When_FixtureFiresInACellTheTableMarksAsAGap() {
    let go_only = FamilyRow {
        key: "push-down-method",
        cells: [
            LangParity::Planned(UMBRELLA_ISSUE),
            LangParity::Planned(UMBRELLA_ISSUE),
            LangParity::Planned(UMBRELLA_ISSUE),
            LangParity::Planned(UMBRELLA_ISSUE),
            LangParity::Planned(UMBRELLA_ISSUE),
            LangParity::Supported {
                via: Reach::Model {
                    names: &["push-down-method"],
                    needs: &[],
                },
                new_cell: false,
            },
        ],
    };
    let (errors, _) = validate_model_cells(&[go_only], &default_checks());
    assert!(
        errors
            .iter()
            .any(|e| e.contains("Go") && e.contains("not Supported")),
        "{errors:?}"
    );
}
