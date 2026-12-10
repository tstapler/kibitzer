//! Package files the model left out. Dropping one silently would let a split that separates
//! its methods from their type read as feasible.

use std::collections::BTreeSet;

use super::receivers::file_decls;
use super::refs::{is_test_file, norm};
use super::{Blocker, BlockerSeverity, read_regular_in_root};
use crate::arch_model::{ArchModel, PackageNode, looks_generated};
use crate::go_syntax::package_name;

/// Blockers and warnings for the files beside `package`'s that the model skipped. `Err` (a
/// reason to abstain) when one that failed to parse may hold methods or receiver types.
pub(super) fn inspect(model: &ArchModel, package: &str) -> Result<Vec<Blocker>, String> {
    let Some(pkg) = model.packages.get(package) else {
        return Ok(Vec::new());
    };
    let known: BTreeSet<String> = pkg
        .files
        .iter()
        .map(|f| norm(&model.repo_root, f))
        .collect();
    let parse_failed = parse_failures(model);
    let package_clause = clause_of(model, &known);
    let mut unparsed = Vec::new();
    let mut out = Vec::new();
    for file in sibling_go_files(model, &known) {
        let Some(src) = read_regular_in_root(&model.repo_root, &file) else {
            out.push(unreadable_warning(file));
            continue;
        };
        let clause = package_name(&src).map(|n| base_name(&n));
        if is_build_ignored(&src) || clause.is_some_and(|c| Some(c) != package_clause) {
            continue;
        }
        if parse_failed.contains(&file) {
            if may_hold_receivers(pkg, &src) {
                unparsed.push(file);
            } else {
                out.push(unparsed_warning(file));
            }
        } else if holds_receivers(pkg, &src) {
            out.push(finding(file, &src));
        }
    }
    if unparsed.is_empty() {
        Ok(out)
    } else {
        Err(format!(
            "files failed to parse, so the model is incomplete: {}",
            unparsed.join(", ")
        ))
    }
}

fn parse_failures(model: &ArchModel) -> BTreeSet<String> {
    model
        .pruning
        .files_with_parse_errors
        .iter()
        .map(|f| norm(&model.repo_root, f))
        .collect()
}

fn base_name(package: &str) -> String {
    package.strip_suffix("_test").unwrap_or(package).to_string()
}

/// The analysed files' package name, without any `_test` suffix.
fn clause_of(model: &ArchModel, known: &BTreeSet<String>) -> Option<String> {
    known
        .iter()
        .filter(|f| !is_test_file(f))
        .chain(known)
        .find_map(|f| read_regular_in_root(&model.repo_root, f).and_then(|s| package_name(&s)))
        .map(|n| base_name(&n))
}

/// `.go` files beside the package's files that the model doesn't list. Go itself ignores
/// names starting with `_` or `.`.
fn sibling_go_files(model: &ArchModel, known: &BTreeSet<String>) -> BTreeSet<String> {
    let Some(first) = known.first() else {
        return BTreeSet::new();
    };
    let dir = first.rsplit_once('/').map_or("", |(d, _)| d);
    let Ok(entries) = std::fs::read_dir(model.repo_root.join(dir)) else {
        return BTreeSet::new();
    };
    entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.ends_with(".go") && !n.starts_with(['_', '.']))
        .map(|n| {
            if dir.is_empty() {
                n
            } else {
                format!("{dir}/{n}")
            }
        })
        .filter(|f| !known.contains(f))
        .collect()
}

fn is_build_ignored(src: &str) -> bool {
    src.lines()
        .take_while(|l| !l.starts_with("package "))
        .any(|l| matches!(l.trim(), "//go:build ignore" | "// +build ignore"))
}

/// True when `src` ties itself to other files: a method on a type it doesn't declare, or a
/// type that analysed files have methods on. A self-contained type constrains no split.
fn holds_receivers(pkg: &PackageNode, src: &str) -> bool {
    let decls = file_decls(src);
    !decls.receivers.is_subset(&decls.types)
        || pkg
            .symbols
            .iter()
            .filter_map(|s| s.parent.as_ref())
            .any(|owner| decls.types.contains(owner))
}

/// `holds_receivers` for source whose syntax tree has errors, so also matched by line:
/// gofmt puts methods and types at the start of one. Errs towards true.
fn may_hold_receivers(pkg: &PackageNode, src: &str) -> bool {
    if !file_decls(src).receivers.is_empty() || holds_receivers(pkg, src) {
        return true;
    }
    let owners: BTreeSet<&str> = pkg
        .symbols
        .iter()
        .filter_map(|s| s.parent.as_deref())
        .collect();
    src.lines().any(|line| {
        line.starts_with("func (")
            || line.starts_with("func(")
            || line.starts_with("type (")
            || line.strip_prefix("type ").is_some_and(|rest| {
                rest.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .next()
                    .is_some_and(|name| owners.contains(name) && false)
            })
    })
}

/// Common with syntax newer than the grammar, such as Go 1.26's `new(value)`.
fn unparsed_warning(file: String) -> Blocker {
    Blocker {
        kind: "unparsed_file".into(),
        severity: BlockerSeverity::Warning,
        file: Some(file),
        line: None,
        part: None,
        detail: "failed to parse; no methods were found in it, but its references are not analysed and you must move it by hand".into(),
    }
}

/// Too large, or a link that leaves the repository.
fn unreadable_warning(file: String) -> Blocker {
    Blocker {
        kind: "unreadable_file".into(),
        severity: BlockerSeverity::Warning,
        file: Some(file),
        line: None,
        part: None,
        detail: "could not be read, so it is not analysed".into(),
    }
}

/// Go's convention for generated files: the header precedes the package clause.
fn has_generated_header(src: &str) -> bool {
    src.lines()
        .take_while(|l| !l.starts_with("package "))
        .any(|l| l.starts_with("// Code generated ") && l.ends_with(" DO NOT EDIT."))
}

fn finding(file: String, src: &str) -> Blocker {
    let (kind, severity, detail) = if has_generated_header(src) {
        (
            "generated_file_with_receivers",
            BlockerSeverity::Warning,
            "generated file declares methods or receiver types and is not analysed: regenerate it after splitting",
        )
    } else if !looks_generated(src) {
        (
            "unanalyzed_file",
            BlockerSeverity::Hard,
            "declares methods or receiver types but is not in the model (is it excluded by .gitignore?), so no part holds it",
        )
    } else {
        (
            "unanalyzed_file",
            BlockerSeverity::Hard,
            "declares methods or receiver types but was skipped because a line contains \"do not edit\" or \"code generated\" without Go's standard header; reword that line so the file is analysed, or add the `// Code generated ... DO NOT EDIT.` header if it really is generated",
        )
    };
    Blocker {
        kind: kind.into(),
        severity,
        file: Some(file),
        line: None,
        part: None,
        detail: detail.into(),
    }
}
