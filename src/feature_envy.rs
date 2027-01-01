//! Fowler's **Feature Envy** → **Move Function** / **Move Field**: a method that reaches into
//! another type's data far more than its own (Tsantalis & Chatzigeorgiou, IEEE TSE 2009).
//! Foreign field accesses come from `god_class`'s ATFD walker, foreign calls from
//! `ArchModel::call_edges`, own accesses from `ArchModel::field_accesses`. Go, TypeScript,
//! JavaScript, Java and Kotlin (the `LocalTypes` adapters); Rust has `feature-envy-rust`.
//! Opt-in via `model_registry()`. Skips test files, delegation-named types, pure delegations,
//! tiny methods, orchestrator/config receivers (`ORCHESTRATOR_SUFFIXES`) and method-less record
//! targets.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::arch_model::{ArchModel, PackageNode, SymbolNode};
use crate::architecture_checks::{
    ArchFinding, ArchModelChecker, TypeDeclLines, method_symbols_by_type_where,
};
use crate::checker::Language;
use crate::checkers::is_test_file;
use crate::config::ArchitectureConfig;
use crate::edge_index::EdgeIndex;
use crate::god_class::{FileCache, collect_foreign_field_accesses, locate_method};
use crate::language_profile::LanguageProfile;
use crate::local_types::for_language;
use crate::middle_man::is_intentional_delegation_type;

/// Minimum foreign share of all of a method's counted accesses.
const FEATURE_ENVY_RATIO_THRESHOLD: f64 = 0.33;
/// Minimum foreign accesses before flagging; noise guard for tiny methods. Raised from 3
/// after the public-corpus backtest (see `project_plans/feature-envy-detection/decisions/validation.md`).
const FEATURE_ENVY_MIN_FOREIGN: usize = 5;
/// Minimum foreign + own accesses before a method is evaluated at all.
const FEATURE_ENVY_MIN_TOTAL: usize = 4;

/// Receiver roles that orchestrate collaborators by design: reaching into several foreign
/// types is their job, not envy. Suffixes were tuned on the corpus in
/// `project_plans/feature-envy-detection/decisions/validation.md`; the held-out sample there did not confirm them.
const ORCHESTRATOR_SUFFIXES: [&str; 23] = [
    "Repository",
    "Storage",
    "Store",
    "Handler",
    "Controller",
    "Manager",
    "Service",
    "Registry",
    "Listener",
    "Reconciler",
    "Runner",
    "Executor",
    "Generator",
    "Collector",
    "Builder",
    "Scanner",
    "Checker",
    "Linker",
    "Determiner",
    // Configuration structs: `ApplyTo`/`Complete` copy their fields into a runtime config.
    "Options",
    "Config",
    "Flags",
    "Settings",
];

/// Matches `OrderService`, `Store[K, V]` and a bare lowercase `reconciler`, but not `Restore`,
/// `Servicer` or `ServiceLocator`. Only CamelCase and bare names match: `userservice` does not.
pub(crate) fn is_orchestrator_receiver(type_name: &str) -> bool {
    let base = type_name.split('[').next().unwrap_or(type_name);
    ORCHESTRATOR_SUFFIXES
        .iter()
        .any(|suffix| base.ends_with(suffix) || base.eq_ignore_ascii_case(suffix))
}

/// True when `dominant` (`pkg::Type`) declares no methods anywhere in the model: a DTO / input
/// record / result or summary struct. Reading one (a mapper copying a parameter record, a
/// `GetStatistics` filling a result) is its purpose, and the type has no behavior to move
/// logic onto. Parameters are the common case, but locally built records fail the same way.
fn is_record_target(dominant: &str, index: &EdgeIndex) -> bool {
    let (pkg_path, type_name) = dominant.rsplit_once("::").unwrap_or(("", dominant));
    !index.type_has_methods(pkg_path, type_name)
}

/// Directory names that hold test scaffolding rather than product code. `is_test_file` only
/// knows `test|tests|testing|spec`, so `testutil/` helpers (kubernetes) and `testutils/testcat`
/// (cockroach) reached triage as false positives.
const TEST_SUPPORT_DIRS: [&str; 4] = ["testutil", "testutils", "testhelper", "testhelpers"];

fn is_test_support_path(path: &Path) -> bool {
    // `is_test_file` is the Go notion; the other languages use their own layout rules.
    let test_layout = match Language::for_path(path) {
        Some(lang) if lang != Language::Go => {
            LanguageProfile::for_language(lang).is_test_code_path(path)
        }
        _ => is_test_file(path),
    };
    test_layout
        || path.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(|name| TEST_SUPPORT_DIRS.contains(&name))
        })
}

/// A TypeScript/JavaScript `constructor` or a Java method named after its class: copying a
/// parameter's fields into the new object is its job, as for a builder. Go has no constructors,
/// so a Go method sharing its type's name is still judged; a Kotlin `fun Foo()` is a factory
/// (its constructors are nameless and never reach here).
fn is_constructor(sym: &SymbolNode, type_name: &str) -> bool {
    match Language::for_path(&sym.file) {
        Some(Language::TypeScript | Language::Tsx | Language::JavaScript) => {
            sym.name == "constructor"
        }
        Some(Language::Java) => sym.name == type_name,
        _ => false,
    }
}

/// A visitor's `visitX(node, ctx)` reads the context it is handed by design. Go keeps its
/// pre-port behaviour (a Go `Visitor` receiver is still judged).
fn is_non_go_visitor(sym: &SymbolNode, type_name: &str) -> bool {
    Language::for_path(&sym.file).is_some_and(|l| l != Language::Go)
        && type_name.ends_with("Visitor")
}

fn is_vendored(sym: &SymbolNode, repo_root: &Path) -> bool {
    let rel = sym.file.strip_prefix(repo_root).unwrap_or(&sym.file);
    Language::for_path(&sym.file)
        .is_some_and(|l| LanguageProfile::for_language(l).is_vendored_path(rel))
}

/// A `pkg::Type` dominant target whose package path is test scaffolding: a method that mostly
/// reads a test helper's type is test glue, not an envious member.
fn is_test_support_target(dominant: &str) -> bool {
    let pkg_path = dominant.rsplit_once("::").map_or("", |(pkg, _)| pkg);
    // Narrower than the source side: `spec` and `testing` name product packages too
    // (go-openapi/spec, client-go/testing), so only unambiguous test directories count here.
    Path::new(pkg_path).components().any(|c| {
        c.as_os_str()
            .to_str()
            .is_some_and(|n| TEST_SUPPORT_DIRS.contains(&n) || matches!(n, "test" | "tests"))
    })
}

pub struct FeatureEnvyChecker;

impl ArchModelChecker for FeatureEnvyChecker {
    fn name(&self) -> &str {
        "feature-envy"
    }

    /// The subject is usually an unexported helper method, which pruning would drop.
    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let index = EdgeIndex::new(model);
        let mut findings: Vec<ArchFinding> = model
            .packages
            .values()
            .flat_map(|pkg| feature_envy_findings_for_package(pkg, model, &index))
            .collect();
        findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        findings
    }
}

/// Foreign type -> count of distinct accessed fields, call targets excluded.
fn count_fields_per_type(pairs: HashSet<(String, String)>) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (ty, _field) in pairs {
        *counts.entry(ty).or_insert(0) += 1;
    }
    counts
}

/// Calls from `method_id` to methods of a different type, keyed `"{pkg}::{Type}"`, plus the
/// number of calls to its own type. Method ids are `{pkg}::{Type}.{name}`; free-function
/// targets have no type prefix and are not counted.
fn call_counts_by_type(method_id: &str, callees: &[String]) -> (HashMap<String, usize>, usize) {
    let own_prefix = method_id.rsplit_once('.').map(|(prefix, _)| prefix);
    let mut foreign: HashMap<String, usize> = HashMap::new();
    let mut own_calls = 0;
    for callee in callees {
        let Some((callee_type, _)) = callee.rsplit_once('.') else {
            continue;
        };
        // A package path can contain '.', so a free function `k8s.io/x::F` splits to `k8s`.
        if !callee_type.contains("::") {
            continue;
        }
        if Some(callee_type) == own_prefix {
            own_calls += 1;
        } else {
            *foreign.entry(callee_type.to_string()).or_insert(0) += 1;
        }
    }
    (foreign, own_calls)
}

/// Same-package foreign types come back from the ATFD walker as bare names, while call
/// edges are always `pkg::Type`; qualify so both sides merge under one key.
fn qualify_keys(counts: HashMap<String, usize>, pkg_path: &str) -> HashMap<String, usize> {
    let mut out: HashMap<String, usize> = HashMap::new();
    for (key, n) in counts {
        let key = if key.contains("::") {
            key
        } else {
            format!("{pkg_path}::{key}")
        };
        *out.entry(key).or_insert(0) += n;
    }
    out
}

fn merge_counts(a: &HashMap<String, usize>, b: &HashMap<String, usize>) -> HashMap<String, usize> {
    let mut out = a.clone();
    for (k, v) in b {
        *out.entry(k.clone()).or_insert(0) += v;
    }
    out
}

/// Highest count wins; ties break lexicographically so output is deterministic.
fn dominant_type(counts: &HashMap<String, usize>) -> Option<(&str, usize)> {
    counts
        .iter()
        .min_by_key(|(name, n)| (std::cmp::Reverse(**n), name.as_str()))
        .map(|(name, n)| (name.as_str(), *n))
}

/// Whether `foreign`/`local` cross every threshold.
fn is_envious(foreign: usize, local: usize) -> bool {
    let total = foreign + local;
    total >= FEATURE_ENVY_MIN_TOTAL
        && foreign >= FEATURE_ENVY_MIN_FOREIGN
        && foreign as f64 / total as f64 >= FEATURE_ENVY_RATIO_THRESHOLD
}

fn feature_envy_findings_for_package(
    pkg: &PackageNode,
    model: &ArchModel,
    index: &EdgeIndex,
) -> Vec<ArchFinding> {
    let mut files = FileCache::by_extension();
    let by_id: HashMap<&str, &SymbolNode> =
        pkg.symbols.iter().map(|s| (s.id.as_str(), s)).collect();
    let decl_lines = TypeDeclLines::new(pkg);
    let mut findings = Vec::new();

    for (type_name, syms) in method_symbols_by_type_where(pkg, |sym| {
        Language::for_path(&sym.file).is_some_and(|lang| for_language(lang).is_some())
    }) {
        if is_intentional_delegation_type(type_name) || is_orchestrator_receiver(type_name) {
            continue;
        }
        // Overloads share an id and so their edges; judge them as one method, anchored at the
        // first. Same-named nested classes share it too, hence the file and owner line in the key.
        // Go keeps its pre-port semantics (symbol resolved by id, last wins) to stay byte-identical.
        let mut units: Vec<Vec<&SymbolNode>> = Vec::new();
        let mut keys: Vec<(&str, &Path, usize)> = Vec::new();
        for sym in &syms {
            if Language::for_path(&sym.file) == Some(Language::Go) {
                units.push(vec![by_id.get(sym.id.as_str()).copied().unwrap_or(sym)]);
                continue;
            }
            let key = (
                sym.id.as_str(),
                sym.file.as_path(),
                decl_lines.owner_line(sym),
            );
            if !keys.contains(&key) {
                keys.push(key);
                units.push(
                    syms.iter()
                        .copied()
                        .filter(|s| {
                            s.id == key.0 && s.file == key.1 && decl_lines.owner_line(s) == key.2
                        })
                        .collect(),
                );
            }
        }
        for unit in units {
            let mut anchor: Option<&SymbolNode> = None;
            let mut pairs: HashSet<(String, String)> = HashSet::new();
            for sym in unit {
                if sym.is_pure_delegation
                    || is_constructor(sym, type_name)
                    || is_non_go_visitor(sym, type_name)
                    || is_vendored(sym, &model.repo_root)
                    || is_test_support_path(
                        sym.file.strip_prefix(&model.repo_root).unwrap_or(&sym.file),
                    )
                {
                    continue;
                }
                let Some(loc) = locate_method(&mut files, sym) else {
                    continue;
                };
                let file_aliases = model.file_import_aliases.get(&sym.file);
                collect_foreign_field_accesses(
                    loc.lt,
                    loc.node,
                    loc.source,
                    type_name,
                    file_aliases,
                    &mut pairs,
                );
                if anchor.is_none_or(|a| (&sym.file, sym.line) < (&a.file, a.line)) {
                    anchor = Some(sym);
                }
            }
            let Some(sym) = anchor else {
                continue;
            };
            let id = sym.id.as_str();
            let field_counts = qualify_keys(count_fields_per_type(pairs), &pkg.path);
            // Call edges resolve by bare method name (`arch_model::resolve_one_call_edge`), so
            // `mu.Lock()` binds to an unrelated `noCopy.Lock`; trust a call target only when the
            // type-aware field walker also saw that type accessed in this method.
            let (mut call_counts, own_calls) = call_counts_by_type(id, index.callees(id));
            call_counts.retain(|ty, _| field_counts.contains_key(ty));
            let local = index.local_field_access_count(id);
            // A method that neither touches its own receiver's fields nor calls its own type's
            // methods is a free-standing helper, not an envious member.
            if local == 0 && own_calls == 0 {
                continue;
            }

            let counts = MethodCounts {
                field_counts,
                call_counts,
                local,
            };
            if let Some(finding) = evaluate_method(sym, &pkg.path, type_name, &counts, model, index)
            {
                findings.push(finding);
            }
        }
    }
    findings
}

/// One method's access tallies; `local` is own-receiver field accesses.
struct MethodCounts {
    field_counts: HashMap<String, usize>,
    call_counts: HashMap<String, usize>,
    local: usize,
}

/// Which variant fired, with the counts it was judged on.
struct Variant {
    label: &'static str,
    suggestion: &'static str,
    noun: &'static str,
    foreign: usize,
    counts: HashMap<String, usize>,
}

/// The narrower field-only variant wins when it holds on its own; otherwise the
/// field-plus-call (Move Function) variant is tried.
fn pick_variant(c: &MethodCounts) -> Option<Variant> {
    let merged = merge_counts(&c.field_counts, &c.call_counts);
    let foreign_fn: usize = merged.values().sum();
    let foreign_fld: usize = c.field_counts.values().sum();

    if is_envious(foreign_fld, c.local) {
        Some(Variant {
            label: "move-field",
            suggestion: "Move Field",
            noun: "foreign field accesses",
            foreign: foreign_fld,
            counts: c.field_counts.clone(),
        })
    } else if is_envious(foreign_fn, c.local) {
        Some(Variant {
            label: "move-function",
            suggestion: "Move Function",
            noun: "foreign accesses",
            foreign: foreign_fn,
            counts: merged,
        })
    } else {
        None
    }
}

fn evaluate_method(
    sym: &SymbolNode,
    pkg_path: &str,
    type_name: &str,
    c: &MethodCounts,
    model: &ArchModel,
    index: &EdgeIndex,
) -> Option<ArchFinding> {
    let Variant {
        label,
        suggestion,
        noun,
        foreign,
        counts,
    } = pick_variant(c)?;
    let local = c.local;
    let (dominant, dominant_n) = dominant_type(&counts)?;
    if is_record_target(dominant, index) || is_test_support_target(dominant) {
        return None;
    }
    let ratio = foreign as f64 / (foreign + local) as f64;
    let rel = sym.file.strip_prefix(&model.repo_root).unwrap_or(&sym.file);
    Some(ArchFinding {
        related_files: Vec::new(),
        file: Some(sym.file.clone()),
        line: Some(sym.line),
        message: format!(
            "[feature-envy:{label}] {pkg_path}::{type_name}.{} ({}:{}): {foreign} {noun} \
             ({dominant_n} to {dominant}) vs {local} own (ratio {ratio:.2}, threshold \
             {FEATURE_ENVY_RATIO_THRESHOLD}); dominant target: {dominant} — consider {suggestion}",
            sym.name,
            rel.display(),
            sym.line,
        ),
        severity_override: None,
        operation: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::{
        AccessKind, CallEdge, FieldAccessEdge, PackageNode, PruningSummary, SymbolKind,
    };
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    fn symbol(type_name: &str, name: &str, file: &Path, line: usize) -> SymbolNode {
        SymbolNode {
            id: format!("pkg::{type_name}.{name}"),
            name: name.to_string(),
            kind: SymbolKind::Method,
            file: file.to_path_buf(),
            line,
            exported: true,
            parent: Some(type_name.to_string()),
            is_pure_delegation: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
            is_constant_return: false,
        }
    }

    fn model_of(symbols: Vec<SymbolNode>) -> ArchModel {
        let pkg = PackageNode {
            path: "pkg".to_string(),
            files: vec![],
            symbols,
        };
        ArchModel {
            repo_root: PathBuf::new(),
            packages: BTreeMap::from([("pkg".to_string(), pkg)]),
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            pruning: PruningSummary::default(),
            struct_field_names: BTreeMap::new(),
            struct_field_types: BTreeMap::new(),
            promoted_field_accesses: vec![],
        }
    }

    fn own_access(model: &mut ArchModel, from: &str, n: usize) {
        for i in 0..n {
            model.field_accesses.push(FieldAccessEdge {
                from: from.to_string(),
                to: format!("pkg::Order.f{i}"),
                access: AccessKind::Read,
                file: PathBuf::new(),
                line: 0,
            });
        }
    }

    fn call(model: &mut ArchModel, from: &str, to: &str) {
        call_edge(model, from, to, true);
    }

    fn call_edge(model: &mut ArchModel, from: &str, to: &str, resolved: bool) {
        model.call_edges.push(CallEdge {
            from: from.to_string(),
            to: to.to_string(),
            resolved,
            file: PathBuf::new(),
            line: 0,
            source: Default::default(),
            external: false,
        });
    }

    /// Go source with `Order.Calc(c Customer)` reading the first `n` Customer fields.
    fn go_source(n: usize) -> String {
        let fields = ["Tier", "Balance", "Name", "Age", "City"];
        let reads: String = fields[..n]
            .iter()
            .map(|f| format!("\t_ = c.{f}\n"))
            .collect();
        format!(
            "package pkg\n\ntype Customer struct{{ Tier, Balance, Name, Age, City int }}\n\
             type Order struct{{ n int }}\n\nfunc (o Order) Calc(c Customer) int {{\n{reads}\treturn o.n\n}}\n"
        )
    }

    /// 1-based line of the `Calc` func declaration in `source`.
    fn calc_line(source: &str) -> usize {
        source
            .lines()
            .position(|l| l.starts_with("func (o Order) Calc"))
            .expect("source declares Calc")
            + 1
    }

    fn run(
        dir_tag: &str,
        file_name: &str,
        source: &str,
        setup: impl FnOnce(&mut ArchModel),
    ) -> Vec<ArchFinding> {
        let dir = crate::test_support::unique_temp_dir(dir_tag);
        let file = dir.join(file_name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, source).unwrap();
        // `Customer` gets a method so it counts as a behavior-bearing type, not a record.
        let mut model = model_of(vec![
            symbol("Order", "Calc", &file, calc_line(source)),
            symbol("Customer", "Rate", &file, 1),
        ]);
        setup(&mut model);
        FeatureEnvyChecker.check(&model, &ArchitectureConfig::default())
    }

    fn envious_setup(m: &mut ArchModel) {
        own_access(m, "pkg::Order.Calc", 1);
        call(m, "pkg::Order.Calc", "pkg::Customer.Rate");
        call(m, "pkg::Order.Calc", "pkg::Customer.Base");
    }

    #[test]
    fn skips_methods_in_test_support_directories() {
        for dir in ["testutil", "testutils/testcat", "internal/testhelpers"] {
            let findings = run(
                &format!("fe-tsup-{}", dir.replace('/', "-")),
                &format!("{dir}/order.go"),
                &go_source(3),
                envious_setup,
            );
            assert!(findings.is_empty(), "{dir} must be treated as test support");
        }
    }

    #[test]
    fn skips_a_method_whose_dominant_target_lives_in_a_test_support_package() {
        let findings = run("fe-tgt", "order.go", &go_source(3), |m| {
            envious_setup(m);
            // Same relationships, but the whole package now lives at `x/testutil`.
            let mut pkg = m.packages.remove("pkg").unwrap();
            pkg.path = "x/testutil".to_string();
            for sym in &mut pkg.symbols {
                sym.id = sym.id.replace("pkg::", "x/testutil::");
            }
            m.packages.insert("x/testutil".to_string(), pkg);
            for e in &mut m.call_edges {
                e.from = e.from.replace("pkg::", "x/testutil::");
                e.to = e.to.replace("pkg::", "x/testutil::");
            }
            for e in &mut m.field_accesses {
                e.from = e.from.replace("pkg::", "x/testutil::");
                e.to = e.to.replace("pkg::", "x/testutil::");
            }
        });
        assert!(findings.is_empty(), "got: {findings:?}");
    }

    #[test]
    fn still_flags_lookalike_directory_names() {
        for dir in ["testutility", "contestutil", "latest"] {
            let findings = run(
                &format!("fe-look-{dir}"),
                &format!("{dir}/order.go"),
                &go_source(3),
                envious_setup,
            );
            assert_eq!(
                findings.len(),
                1,
                "{dir} is product code and must be flagged"
            );
        }
    }

    #[test]
    fn test_support_target_is_judged_on_the_dominant_types_package_path() {
        for pkg in [
            "k8s.io/kubernetes/test/e2e",
            "x/testutil",
            "db/testutils/testcat",
        ] {
            assert!(is_test_support_target(&format!("{pkg}::Cluster")), "{pkg}");
        }
        for pkg in [
            "pkg",
            "k8s.io/api/core",
            "x/testutility",
            "github.com/go-openapi/spec",
            "k8s.io/client-go/testing",
        ] {
            assert!(!is_test_support_target(&format!("{pkg}::Cluster")), "{pkg}");
        }
        assert!(!is_test_support_target("Cluster"));
    }

    #[test]
    fn registered_in_model_registry_only_once() {
        let n = crate::architecture_checks::model_registry()
            .iter()
            .filter(|c| c.name() == "feature-envy")
            .count();
        assert_eq!(n, 1);
        assert!(FeatureEnvyChecker.needs_private_symbols());
    }

    #[test]
    fn flags_move_function_candidate_with_canonical_message() {
        let source = go_source(3);
        let line = calc_line(&source);
        let findings = run("fe-fn", "order.go", &source, |m| {
            own_access(m, "pkg::Order.Calc", 1);
            call(m, "pkg::Order.Calc", "pkg::Customer.Rate");
            call(m, "pkg::Order.Calc", "pkg::Customer.Base");
        });
        assert_eq!(findings.len(), 1);
        let msg = &findings[0].message;
        assert!(
            msg.starts_with("[feature-envy:move-function] pkg::Order.Calc"),
            "{msg}"
        );
        // repo_root is empty in this model, so the location is the absolute temp path.
        assert!(msg.contains(&format!("/order.go:{line}):")), "{msg}");
        assert!(
            msg.contains(
                "5 foreign accesses (5 to pkg::Customer) vs 1 own (ratio 0.83, threshold 0.33); \
             dominant target: pkg::Customer — consider Move Function"
            ),
            "{msg}"
        );
        assert_eq!(findings[0].line, Some(line));
    }

    #[test]
    fn extra_call_edges_do_not_demote_a_move_field_candidate() {
        let findings = run("fe-fld-calls", "order.go", &go_source(5), |m| {
            own_access(m, "pkg::Order.Calc", 1);
            call(m, "pkg::Order.Calc", "pkg::Customer.Rate");
            call(m, "pkg::Order.Calc", "pkg::Customer.Base");
        });
        assert_eq!(findings.len(), 1);
        let msg = &findings[0].message;
        assert!(msg.starts_with("[feature-envy:move-field]"), "{msg}");
        assert!(msg.contains("5 foreign field accesses"), "{msg}");
    }

    #[test]
    fn unresolved_call_edges_are_not_counted() {
        let findings = run("fe-unres", "order.go", &go_source(3), |m| {
            own_access(m, "pkg::Order.Calc", 1);
            call_edge(m, "pkg::Order.Calc", "pkg::Customer.Rate", false);
            call_edge(m, "pkg::Order.Calc", "pkg::Customer.Base", false);
        });
        assert!(findings.is_empty());
    }

    #[test]
    fn batch_feature_envy_findings_should_be_identical_when_edge_index_is_the_owned_shared_type() {
        let source = go_source(3);
        let findings = run("fe-owned-index", "order.go", &source, |m| {
            own_access(m, "pkg::Order.Calc", 1);
            call(m, "pkg::Order.Calc", "pkg::Customer.Rate");
            call(m, "pkg::Order.Calc", "pkg::Customer.Base");
        });
        let messages: Vec<String> = findings
            .iter()
            .map(|f| {
                let msg = f.message.as_str();
                // Drop the temp-dir prefix of the location; everything else is compared whole.
                let (head, rest) = msg.split_once(" (").unwrap();
                let (_, tail) = rest.split_once("):").unwrap();
                format!("{head} (LOC):{tail}")
            })
            .collect();
        assert_eq!(
            messages,
            vec![
                "[feature-envy:move-function] pkg::Order.Calc (LOC): 5 foreign accesses (5 to \
                 pkg::Customer) vs 1 own (ratio 0.83, threshold 0.33); dominant target: \
                 pkg::Customer — consider Move Function"
            ]
        );
    }

    #[test]
    fn is_envious_thresholds() {
        for (foreign, local, expected) in
            [(5, 10, true), (5, 11, false), (4, 0, false), (5, 0, true)]
        {
            assert_eq!(is_envious(foreign, local), expected, "({foreign}, {local})");
        }
    }

    #[test]
    fn flags_move_field_candidate() {
        let findings = run("fe-fld", "order.go", &go_source(5), |m| {
            own_access(m, "pkg::Order.Calc", 1);
        });
        assert_eq!(findings.len(), 1);
        let msg = &findings[0].message;
        assert!(
            msg.starts_with("[feature-envy:move-field] pkg::Order.Calc"),
            "{msg}"
        );
        assert!(
            msg.contains("5 foreign field accesses (5 to pkg::Customer) vs 1 own (ratio 0.83"),
            "{msg}"
        );
        assert!(msg.ends_with("consider Move Field"), "{msg}");
    }

    #[test]
    fn suppresses_test_file_method() {
        let findings = run("fe-test", "order_test.go", &go_source(5), |m| {
            own_access(m, "pkg::Order.Calc", 1);
        });
        assert!(findings.is_empty());
    }

    #[test]
    fn suppresses_pure_delegation() {
        let delegating = run("fe-deleg", "order.go", &go_source(5), |m| {
            own_access(m, "pkg::Order.Calc", 1);
            m.packages.get_mut("pkg").unwrap().symbols[0].is_pure_delegation = true;
        });
        assert!(delegating.is_empty());
    }

    /// Re-homes the `Calc` symbol under `type_name` with one own access.
    fn run_as_type(tag: &str, type_name: &str) -> Vec<ArchFinding> {
        run(tag, "order.go", &go_source(5), |m| {
            let id = format!("pkg::{type_name}.Calc");
            own_access(m, &id, 1);
            let sym = &mut m.packages.get_mut("pkg").unwrap().symbols[0];
            sym.parent = Some(type_name.to_string());
            sym.id = id;
        })
    }

    #[test]
    fn suppresses_every_intentional_delegation_suffix() {
        for suffix in ["Adapter", "Wrapper", "Proxy", "Decorator"] {
            let findings = run_as_type(&format!("fe-sfx-{suffix}"), &format!("Order{suffix}"));
            assert!(findings.is_empty(), "Order{suffix} should be skipped");
        }
    }

    #[test]
    fn does_not_suppress_types_that_merely_resemble_a_delegation_suffix() {
        for type_name in ["Wrapped", "Adaptive"] {
            let findings = run_as_type(&format!("fe-near-{type_name}"), type_name);
            assert_eq!(findings.len(), 1, "{type_name} must still be flagged");
        }
    }

    #[test]
    fn below_min_foreign_with_own_signal_is_suppressed() {
        // 3 foreign + 1 own: total 4 passes MIN_TOTAL, so MIN_FOREIGN=5 is what suppresses it.
        let tiny = run("fe-tiny", "order.go", &go_source(3), |m| {
            own_access(m, "pkg::Order.Calc", 1);
        });
        assert!(tiny.is_empty());
    }

    #[test]
    fn below_threshold_is_a_true_negative() {
        // 4 foreign < MIN_FOREIGN=5 despite a high ratio.
        let few = run("fe-few", "order.go", &go_source(4), |m| {
            own_access(m, "pkg::Order.Calc", 1);
        });
        assert!(few.is_empty());
        // 5 foreign vs 11 own = ratio 0.31 < 0.33.
        let low_ratio = run("fe-ratio", "order.go", &go_source(5), |m| {
            own_access(m, "pkg::Order.Calc", 11);
        });
        assert!(low_ratio.is_empty());
    }

    #[test]
    fn bare_and_qualified_same_package_keys_merge() {
        // 3 field accesses (bare `Customer`) + 2 calls (`pkg::Customer`): neither alone
        // reaches MIN_FOREIGN=5 as a split; merged under one key it is 5.
        let findings = run("fe-norm", "order.go", &go_source(3), |m| {
            own_access(m, "pkg::Order.Calc", 1);
            call(m, "pkg::Order.Calc", "pkg::Customer.Rate");
            call(m, "pkg::Order.Calc", "pkg::Customer.Base");
        });
        assert_eq!(findings.len(), 1);
        assert!(
            findings[0]
                .message
                .contains("5 foreign accesses (5 to pkg::Customer)")
        );

        let merged = merge_counts(
            &qualify_keys(HashMap::from([("Customer".to_string(), 3)]), "pkg"),
            &HashMap::from([("pkg::Customer".to_string(), 2)]),
        );
        assert_eq!(merged, HashMap::from([("pkg::Customer".to_string(), 5)]));
    }

    #[test]
    fn zero_own_signal_helper_is_suppressed_but_an_own_type_call_counts_as_signal() {
        let helper = run("fe-helper", "order.go", &go_source(5), |_| {});
        assert!(helper.is_empty());
        let member = run("fe-member", "order.go", &go_source(5), |m| {
            call(m, "pkg::Order.Calc", "pkg::Order.Helper");
        });
        assert_eq!(member.len(), 1);
    }

    #[test]
    fn name_collision_call_edges_without_field_evidence_are_ignored() {
        // `mu.Lock()`-style edges bound to an unrelated type must not tip a method over.
        let findings = run("fe-collide", "order.go", &go_source(3), |m| {
            own_access(m, "pkg::Order.Calc", 1);
            for name in ["A", "B", "C"] {
                call(m, "pkg::Order.Calc", &format!("pkg::noCopy.{name}"));
            }
        });
        assert!(findings.is_empty());
    }

    #[test]
    fn dominant_type_is_highest_count_with_deterministic_ties() {
        let counts = HashMap::from([("pkg::A".to_string(), 3), ("pkg::B".to_string(), 5)]);
        assert_eq!(dominant_type(&counts), Some(("pkg::B", 5)));
        let tie = HashMap::from([("pkg::B".to_string(), 3), ("pkg::A".to_string(), 3)]);
        assert_eq!(dominant_type(&tie), Some(("pkg::A", 3)));
    }

    #[test]
    fn suppresses_orchestrator_receivers_but_not_lookalikes() {
        for suffix in ORCHESTRATOR_SUFFIXES {
            let findings = run_as_type(&format!("fe-orch-{suffix}"), &format!("Order{suffix}"));
            assert!(findings.is_empty(), "Order{suffix} should be skipped");
        }
        let bare = run_as_type("fe-orch-bare", "reconciler");
        assert!(
            bare.is_empty(),
            "bare lowercase role name should be skipped"
        );
        for type_name in ["Restore", "Servicer", "ServiceLocator", "StoreFront"] {
            let findings = run_as_type(&format!("fe-orch-near-{type_name}"), type_name);
            assert_eq!(findings.len(), 1, "{type_name} must still be flagged");
        }
    }

    #[test]
    fn generic_receiver_type_arguments_do_not_hide_the_role_suffix() {
        assert!(is_orchestrator_receiver("Store[K, V]"));
        assert!(is_orchestrator_receiver("OrderService[T]"));
        assert!(!is_orchestrator_receiver("Servicer[T]"));
        let findings = run_as_type("fe-orch-generic", "OrderService[T]");
        assert!(
            findings.is_empty(),
            "generic OrderService[T] should be skipped"
        );
    }

    #[test]
    fn service_receiver_reading_a_param_heavily_is_a_known_accepted_loss() {
        // Mirrors stapler-squad `BacklogService.transitionWithGuard` (copies 5 fields of its
        // `item` param into a guard input): a true positive lost by design, because the same
        // shape is the dominant false positive for service/handler receivers.
        let lost = run_as_type("fe-service-loss", "BacklogService");
        assert!(lost.is_empty());
        let kept = run_as_type("fe-plain-type", "Backlog");
        assert_eq!(kept.len(), 1);
    }

    fn drop_customer_methods(m: &mut ArchModel) {
        m.packages
            .get_mut("pkg")
            .unwrap()
            .symbols
            .retain(|s| s.parent.as_deref() != Some("Customer"));
    }

    #[test]
    fn suppresses_parameter_record_without_methods() {
        let findings = run("fe-dto", "order.go", &go_source(5), |m| {
            own_access(m, "pkg::Order.Calc", 1);
            m.packages.get_mut("pkg").unwrap().symbols[0].params =
                vec![("c".to_string(), "*Customer".to_string())];
            drop_customer_methods(m);
        });
        assert!(findings.is_empty());
    }

    #[test]
    fn suppresses_locally_built_record_without_methods() {
        let findings = run("fe-record", "order.go", &go_source(5), |m| {
            own_access(m, "pkg::Order.Calc", 1);
            drop_customer_methods(m);
        });
        assert!(findings.is_empty());
    }

    #[test]
    fn still_flags_parameter_type_that_has_methods() {
        let findings = run("fe-param-behavior", "order.go", &go_source(5), |m| {
            own_access(m, "pkg::Order.Calc", 1);
            m.packages.get_mut("pkg").unwrap().symbols[0].params =
                vec![("c".to_string(), "*Customer".to_string())];
        });
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn second_shorter_file_in_package_does_not_panic() {
        let dir = crate::test_support::unique_temp_dir("fe-stale");
        let long = dir.join("a_long.go");
        let mut long_src = go_source(5);
        long_src.push_str(&"// padding line\n".repeat(200));
        std::fs::write(&long, &long_src).unwrap();
        let short = dir.join("b_short.go");
        std::fs::write(
            &short,
            "package pkg\n\ntype Other struct{}\n\nfunc (o Other) Tiny() {}\n",
        )
        .unwrap();
        let mut model = model_of(vec![
            symbol("Order", "Calc", &long, calc_line(&long_src)),
            symbol("Other", "Tiny", &short, 5),
            symbol("Customer", "Rate", &long, 1),
        ]);
        own_access(&mut model, "pkg::Order.Calc", 1);
        let findings = FeatureEnvyChecker.check(&model, &ArchitectureConfig::default());
        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("pkg::Order.Calc"));
    }

    #[test]
    fn is_constructor_matches_ts_and_java_constructors_but_never_a_go_method() {
        let sym = |file: &str, name: &str| symbol("U", name, Path::new(file), 1);
        assert!(is_constructor(&sym("a.ts", "constructor"), "U"));
        assert!(is_constructor(&sym("a.js", "constructor"), "U"));
        assert!(is_constructor(&sym("U.java", "U"), "U"));
        assert!(!is_constructor(&sym("U.java", "calc"), "U"));
        assert!(!is_constructor(&sym("U.java", "V"), "U"));
        assert!(
            !is_constructor(&sym("a.go", "U"), "U"),
            "Go has no constructors"
        );
        assert!(!is_constructor(&sym("a.go", "constructor"), "U"));
        assert!(!is_constructor(&sym("U.kt", "U"), "U"), "a Kotlin factory");
        assert!(is_constructor(&sym("a.tsx", "constructor"), "U"));
    }

    #[test]
    fn owner_line_picks_the_declaration_on_the_methods_own_line_when_class_is_one_line() {
        let file = Path::new("a.ts");
        let mut decl = symbol("", "Row", file, 5);
        decl.id = "pkg::Row".to_string();
        decl.kind = SymbolKind::Type;
        decl.parent = None;
        let mut outer = decl.clone();
        outer.line = 1;
        let method = symbol("Row", "calc", file, 5);
        let pkg = PackageNode {
            path: "pkg".to_string(),
            files: vec![],
            symbols: vec![outer, decl, method.clone()],
        };
        assert_eq!(TypeDeclLines::new(&pkg).owner_line(&method), 5);
    }

    const ENVY_JAVA: &str = "class Data { int a, b, c, d, e, f; int sum() { return a; } }\nclass NAME {\n  int n;\n  int calc(Data d) { return d.a + d.b + d.c + d.d + d.e + d.f + n; }\n}\n";
    const ENVY_TS: &str = "export class Data { a = 1; b = 2; c = 3; d = 4; e = 5; f = 6; sum() { return this.a; } }\nexport class NAME {\n  n = 0;\n  calc(d: Data): number { return d.a + d.b + d.c + d.d + d.e + d.f + this.n; }\n}\n";
    const ENVY_GO: &str = "package main\ntype Data struct{ a, b, c, d, e, f int }\nfunc (d *Data) Sum() int { return d.a }\ntype NAME struct{ n int }\nfunc (u *NAME) Calc(d *Data) int { return d.a + d.b + d.c + d.d + d.e + d.f + u.n }\n";

    fn envy_count(file: &str, template: &str, type_name: &str) -> usize {
        let src = template.replace("NAME", type_name);
        let repo = crate::test_support::TempRepo::new(
            "fe-visitor",
            &[(file, &src), ("go.mod", "module m\n\ngo 1.21\n")],
        );
        repo.run_registry_entry("feature-envy", &ArchitectureConfig::default())
            .expect("checker runs")
            .len()
    }

    #[test]
    fn non_go_visitor_receivers_are_skipped_but_go_and_plain_types_are_not() {
        for (file, template) in [("a.java", ENVY_JAVA), ("a.ts", ENVY_TS)] {
            assert_eq!(envy_count(file, template, "U"), 1, "{file} control");
            assert_eq!(envy_count(file, template, "UVisitor"), 0, "{file} visitor");
            assert_eq!(
                envy_count(file, template, "UVisitorish"),
                1,
                "{file} lookalike"
            );
        }
        assert_eq!(
            envy_count("a.go", ENVY_GO, "UVisitor"),
            1,
            "Go stays judged"
        );
    }

    #[test]
    fn jvm_asm_and_cglib_paths_are_skipped_but_other_directories_are_not() {
        for dir in [
            "spring-core/src/main/java/org/springframework/asm",
            "x/cglib/core",
        ] {
            assert_eq!(
                envy_count(&format!("{dir}/a.java"), ENVY_JAVA, "U"),
                0,
                "{dir}"
            );
        }
        assert_eq!(envy_count("src/main/java/asmx/a.java", ENVY_JAVA, "U"), 1);
        assert_eq!(envy_count("asm/a.ts", ENVY_TS, "U"), 1, "only JVM sources");
    }

    #[test]
    fn a_checkout_under_an_asm_directory_keeps_its_java_findings() {
        let outer = crate::test_support::TempRepo::new(
            "fe-asm-root",
            &[("asm/repo/a.java", &ENVY_JAVA.replace("NAME", "U"))],
        );
        let root = outer.root().join("asm/repo");
        let model = crate::check::build_arch_model_for_check(&root, outer.files(), true).unwrap();
        let got = FeatureEnvyChecker.check(&model, &ArchitectureConfig::default());
        assert_eq!(got.len(), 1, "{got:?}");
    }
}
