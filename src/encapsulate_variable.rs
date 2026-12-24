//! Fowler's **Encapsulate Variable**: an exported struct field written directly from a
//! package other than the one declaring it bypasses any invariant that package might later
//! want to enforce. Go, plus a Rust arm (`encapsulate_variable_rust.rs`) for `pub` fields.
//!
//! `ArchModel::field_accesses` only records a method's accesses on its *own* receiver, so
//! it can never hold a cross-package write; the checker derives those edges itself from
//! each package's files (`extract_cross_package_writes_for_file`). Skipped on purpose:
//! lowercase fields, same-package writes, reads, types whose name ends in a `DTO_SUFFIXES`
//! entry (conventionally public-and-mutable), types declared in an `api`/`apis` package
//! path segment (API objects filled by conversion/defaulting code), and test files.
//! Known ceilings: `pkg.Var.Field = v` and writes through values not syntactically typed
//! (call results, interface values) are not seen. See
//! `docs/go-encapsulate-variable-false-positives.md`.

use crate::arch_model::{AccessKind, ArchModel, FieldAccessEdge};
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checker::{GrammarCache, Language};
use crate::checkers::is_test_file;
use crate::config::ArchitectureConfig;

/// First nine are the required default allowlist; the rest were added after the Kubernetes
/// backtest showed API/data-shaped types dominating the findings
/// (`docs/go-encapsulate-variable-false-positives.md`).
const DTO_SUFFIXES: [&str; 18] = [
    "Config",
    "Options",
    "Opts",
    "Params",
    "Args",
    "Request",
    "Response",
    "Settings",
    "Result",
    "Configuration",
    "Status",
    "Spec",
    "Stats",
    "Condition",
    "Info",
    "Record",
    "Row",
    "Entry",
];

pub struct EncapsulateVariableChecker;

impl ArchModelChecker for EncapsulateVariableChecker {
    fn name(&self) -> &str {
        "encapsulate-variable"
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let edges = cross_package_write_edges(model);
        let mut findings = findings_for_edges(&edges, &model.repo_root);
        findings.extend(rust_findings(model));
        findings
    }
}

/// Rust arm: cross-module writes to plain-`pub` fields (`src/encapsulate_variable_rust.rs`),
/// one finding per (file, function, type) at its first write, naming every field written.
fn rust_findings(model: &ArchModel) -> Vec<ArchFinding> {
    use crate::encapsulate_variable_rust::{CrossModuleWrite, cross_module_writes, display};
    use std::collections::BTreeMap;
    let mut groups: BTreeMap<(std::path::PathBuf, String, String), Vec<CrossModuleWrite>> =
        BTreeMap::new();
    for w in cross_module_writes(model)
        .into_iter()
        .filter(|w| !DTO_SUFFIXES.iter().any(|s| w.type_name.ends_with(s)))
    {
        groups
            .entry((w.file.clone(), w.caller.clone(), w.type_name.clone()))
            .or_default()
            .push(w);
    }
    let mut findings: Vec<ArchFinding> = groups
        .into_values()
        .map(|mut writes| {
            writes.sort_by_key(|w| w.line);
            let mut fields: Vec<&str> = writes.iter().map(|w| w.field.as_str()).collect();
            fields.dedup();
            let w = &writes[0];
            ArchFinding {
                related_files: Vec::new(),
                message: format!(
                    "[encapsulate-variable] {}::{} writes {}.{} (declared in {}) from outside its \
                     module — consider adding a setter.",
                    display(&w.file, &model.repo_root),
                    w.caller,
                    w.type_name,
                    fields.join("/"),
                    display(&w.declared_in, &model.repo_root),
                ),
                file: Some(w.file.clone()),
                line: Some(w.line),
                severity_override: None,
                operation: None,
            }
        })
        .collect();
    findings.sort_by(|a, b| (&a.file, a.line, &a.message).cmp(&(&b.file, b.line, &b.message)));
    findings
}

fn cross_package_write_edges(model: &ArchModel) -> Vec<FieldAccessEdge> {
    model
        .packages
        .values()
        .flat_map(|pkg| pkg.files.iter().map(move |file| (pkg, file)))
        .filter(|(_, file)| file.extension().is_some_and(|e| e == "go"))
        .filter(|(_, file)| !is_test_file(file.strip_prefix(&model.repo_root).unwrap_or(file)))
        .flat_map(|(pkg, file)| cross_package_write_edges_in_file(model, &pkg.path, file))
        .collect()
}

fn cross_package_write_edges_in_file(
    model: &ArchModel,
    package_path: &str,
    file: &std::path::Path,
) -> Vec<FieldAccessEdge> {
    let Ok(source) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let Ok(tree) = GrammarCache::new().parse(Language::Go, &source) else {
        return Vec::new();
    };
    let aliases = model.file_import_aliases.get(file);
    crate::symbol_extract::extract_cross_package_writes_for_file(
        &source,
        &tree,
        package_path,
        aliases,
    )
    .into_iter()
    .map(|e| FieldAccessEdge {
        file: file.to_path_buf(),
        ..e
    })
    .collect()
}

/// `"{pkg}::{rest}"` → `(pkg, rest)`.
fn split_id(id: &str) -> Option<(&str, &str)> {
    id.split_once("::")
}

fn findings_for_edges(edges: &[FieldAccessEdge], repo_root: &std::path::Path) -> Vec<ArchFinding> {
    let mut findings: Vec<ArchFinding> = edges
        .iter()
        .filter(|e| e.access == AccessKind::Write)
        .filter(|e| !is_test_file(e.file.strip_prefix(repo_root).unwrap_or(&e.file)))
        .filter_map(finding_for_edge)
        .collect();
    findings.sort_by(|a, b| (&a.file, a.line, &a.message).cmp(&(&b.file, b.line, &b.message)));
    findings.dedup_by(|a, b| a.file == b.file && a.line == b.line && a.message == b.message);
    findings
}

/// Drops whole-repo findings covered by a `kibitzer:ignore <rule> -- <why>` directive at the
/// finding's anchor `file:line` only, matching any of `names` (a check's configured name and
/// its registered `architecture_checker` name); a multi-file finding (`related_files`) answers to the
/// directive in its anchor file. Findings with no file or line are kept.
pub(crate) fn apply_arch_inline_ignores(
    findings: Vec<ArchFinding>,
    names: &[&str],
    severity: crate::config::Severity,
    ctx: &crate::inline_ignores::InlineIgnoreContext,
) -> Vec<ArchFinding> {
    let mut names = names.to_vec();
    names.dedup();
    names.into_iter().fold(findings, |kept, name| {
        apply_named_arch_inline_ignores(kept, name, severity, ctx)
    })
}

/// [`apply_arch_inline_ignores`] for callers that run a checker directly (no `Check` config):
/// the default context, so directives always apply and nothing is counted.
pub(crate) fn drop_inline_ignored(
    findings: Vec<ArchFinding>,
    checker_name: &str,
) -> Vec<ArchFinding> {
    apply_arch_inline_ignores(
        findings,
        &[checker_name],
        crate::config::Severity::Advisory,
        &crate::inline_ignores::InlineIgnoreContext::default(),
    )
}

fn apply_named_arch_inline_ignores(
    findings: Vec<ArchFinding>,
    checker_name: &str,
    severity: crate::config::Severity,
    ctx: &crate::inline_ignores::InlineIgnoreContext,
) -> Vec<ArchFinding> {
    use crate::inline_ignores::{IgnoreTarget, apply_inline_ignores};
    use std::collections::{BTreeMap, HashSet};

    let mut by_file: BTreeMap<&std::path::Path, Vec<&ArchFinding>> = BTreeMap::new();
    for f in &findings {
        if let (Some(file), Some(_)) = (&f.file, f.line) {
            by_file.entry(file.as_path()).or_default().push(f);
        }
    }
    let mut dropped: HashSet<(std::path::PathBuf, usize, String)> = HashSet::new();
    for (file, group) in by_file {
        let Ok(source) = std::fs::read_to_string(file) else {
            continue;
        };
        let raw: Vec<crate::checker::Finding> = group
            .iter()
            .map(|f| crate::checker::Finding {
                line: f.line.unwrap_or_default(),
                message: f.message.clone(),
            })
            .collect();
        let applied = apply_inline_ignores(
            raw,
            IgnoreTarget {
                file,
                source: &source,
                checker_name,
                severity,
            },
            ctx,
        );
        for f in group {
            let line = f.line.unwrap_or_default();
            if !applied
                .kept
                .iter()
                .any(|k| k.line == line && k.message == f.message)
            {
                dropped.insert((file.to_path_buf(), line, f.message.clone()));
            }
        }
    }
    if dropped.is_empty() {
        return findings;
    }
    findings
        .into_iter()
        .filter(|f| match (&f.file, f.line) {
            (Some(file), Some(line)) => !dropped.contains(&(file.clone(), line, f.message.clone())),
            _ => true,
        })
        .collect()
}

/// API-object packages (`k8s.io/api/...`, `pkg/apis/...`) are filled by design.
fn is_api_package(pkg_path: &str) -> bool {
    pkg_path.split('/').any(|seg| seg == "api" || seg == "apis")
}

fn finding_for_edge(edge: &FieldAccessEdge) -> Option<ArchFinding> {
    let (caller_pkg, caller_symbol) = split_id(&edge.from)?;
    let (field_pkg, owner_field) = split_id(&edge.to)?;
    if caller_pkg == field_pkg {
        return None;
    }
    let (type_name, field_name) = owner_field.rsplit_once('.')?;
    if !field_name.chars().next().is_some_and(char::is_uppercase) {
        return None;
    }
    if DTO_SUFFIXES.iter().any(|s| type_name.ends_with(s)) || is_api_package(field_pkg) {
        return None;
    }
    Some(ArchFinding {
        related_files: Vec::new(),
        file: Some(edge.file.clone()),
        line: Some(edge.line),
        message: format!(
            "[encapsulate-variable] {caller_pkg}/{caller_symbol} writes \
             {field_pkg}.{type_name}.{field_name} from outside its package — consider adding a setter."
        ),
        severity_override: None,
        operation: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::PruneConfig;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    fn edge(from: &str, to: &str, access: AccessKind) -> FieldAccessEdge {
        FieldAccessEdge {
            from: from.to_string(),
            to: to.to_string(),
            access,
            file: PathBuf::from("/repo/b/b.go"),
            line: 7,
        }
    }

    fn run(edges: &[FieldAccessEdge]) -> Vec<ArchFinding> {
        findings_for_edges(edges, Path::new("/repo"))
    }

    #[test]
    fn cross_package_write_to_exported_field_is_flagged_at_the_write_site() {
        let f = run(&[edge("b::U.M", "a::T.Field", AccessKind::Write)]);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].file, Some(PathBuf::from("/repo/b/b.go")));
        assert_eq!(f[0].line, Some(7));
    }

    #[test]
    fn same_package_write_is_not_flagged() {
        assert!(run(&[edge("a::T.M", "a::T.Field", AccessKind::Write)]).is_empty());
    }

    #[test]
    fn unexported_field_write_is_not_flagged() {
        assert!(run(&[edge("b::U.M", "a::T.field", AccessKind::Write)]).is_empty());
    }

    #[test]
    fn dto_suffixed_types_are_not_flagged() {
        for ty in DTO_SUFFIXES {
            let to = format!("a::Server{ty}.Field");
            assert!(
                run(&[edge("b::U.M", &to, AccessKind::Write)]).is_empty(),
                "{ty}"
            );
        }
    }

    #[test]
    fn types_declared_in_api_packages_are_not_flagged() {
        for pkg in ["k8s.io/api/core/v1", "pkg/apis/apps", "api"] {
            let to = format!("{pkg}::Pod.Name");
            assert!(
                run(&[edge("b::U.M", &to, AccessKind::Write)]).is_empty(),
                "{pkg}"
            );
        }
        assert_eq!(
            run(&[edge("b::U.M", "pkg/rapid::Pod.Name", AccessKind::Write)]).len(),
            1
        );
    }

    #[test]
    fn cross_package_read_is_not_flagged() {
        assert!(run(&[edge("b::U.M", "a::T.Field", AccessKind::Read)]).is_empty());
    }

    #[test]
    fn default_allowlist_keeps_the_nine_required_suffixes() {
        for s in [
            "Config", "Options", "Opts", "Params", "Args", "Request", "Response", "Settings",
            "Result",
        ] {
            assert!(DTO_SUFFIXES.contains(&s), "{s} dropped from DTO_SUFFIXES");
        }
    }

    #[test]
    fn finding_message_has_the_documented_format() {
        let f = run(&[edge("b::U.M", "a::T.Field", AccessKind::Write)]);
        assert_eq!(
            f[0].message,
            "[encapsulate-variable] b/U.M writes a.T.Field from outside its package — consider adding a setter."
        );
    }

    #[test]
    fn test_file_write_sites_are_skipped() {
        let mut e = edge("b::U.M", "a::T.Field", AccessKind::Write);
        e.file = PathBuf::from("/repo/b/b_test.go");
        assert!(run(&[e]).is_empty());
    }

    #[test]
    fn registered_in_the_model_registry() {
        assert!(crate::architecture_checks::lookup_model("encapsulate-variable").is_some());
    }

    fn extract(src: &str) -> Vec<FieldAccessEdge> {
        let tree = GrammarCache::new().parse(Language::Go, src).unwrap();
        let aliases: HashMap<String, String> = HashMap::from([("a".to_string(), "a".to_string())]);
        crate::symbol_extract::extract_cross_package_writes_for_file(
            src,
            &tree,
            "b",
            Some(&aliases),
        )
    }

    #[test]
    fn extraction_finds_method_and_bare_function_writes_through_qualified_locals() {
        let edges = extract(
            "package b\n\nimport \"example.com/m/a\"\n\ntype U struct{}\n\n\
             func (u *U) M(x *a.T) {\n\tx.Field = 2\n}\n\n\
             func F(x *a.T) {\n\tx.Field++\n\t_ = x.Other\n}\n\n\
             func G() {\n\ty := &a.T{}\n\ty.Field = 1\n}\n",
        );
        let got: Vec<(&str, &str, usize)> = edges
            .iter()
            .map(|e| (e.from.as_str(), e.to.as_str(), e.line))
            .collect();
        assert_eq!(
            got,
            vec![
                ("b::U.M", "a::T.Field", 8),
                ("b::F", "a::T.Field", 12),
                ("b::G", "a::T.Field", 18),
            ]
        );
    }

    #[test]
    fn extraction_ignores_unresolved_aliases_and_same_package_types() {
        let edges = extract(
            "package b\n\ntype L struct{ Field int }\n\n\
             func F(x *L, y *ext.T) {\n\tx.Field = 1\n\ty.Field = 2\n}\n",
        );
        assert!(edges.is_empty(), "{edges:?}");
    }

    #[test]
    fn end_to_end_check_over_real_files_flags_the_write_and_honors_the_ignore_pass_input() {
        let dir = crate::test_support::unique_temp_dir("encapsulate-variable-e2e");
        let file = dir.join("b.go");
        std::fs::write(
            &file,
            "package b\n\nimport \"example.com/m/a\"\n\nfunc F(x *a.T) {\n\tx.Field = 1\n}\n",
        )
        .unwrap();
        let mut model = crate::arch_model::build_model(
            &dir,
            &[(file.clone(), std::fs::read_to_string(&file).unwrap())],
            &crate::import_graph::ImportGraph::default(),
            &PruneConfig {
                include_private: true,
            },
        )
        .unwrap();
        let pkg_key = model.packages.keys().next().unwrap().clone();
        model.file_import_aliases.insert(
            file.clone(),
            HashMap::from([("a".to_string(), "a".to_string())]),
        );
        let f = EncapsulateVariableChecker.check(&model, &ArchitectureConfig::default());
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].line, Some(6));
        assert!(
            f[0].message
                .contains(&format!("{pkg_key}/F writes a.T.Field"))
        );
    }
}
