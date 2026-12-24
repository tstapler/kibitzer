//! `feature-envy-rust`: an inherent method that reads another struct's fields through a typed
//! local far more than its own `self` fields (Fowler's Feature Envy, Move Function). Field
//! reads only: the Rust model has no call edges, so the Go check's call-based variant has no
//! Rust counterpart. Skips trait-impl methods (their shape is fixed by the trait),
//! orchestrator/config receivers, intentional-delegation types and method-less record targets.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::arch_model::{ArchModel, SymbolKind};
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checkers::rust_errors::{FindingParts, MessageBuilder};
use crate::config::ArchitectureConfig;
use crate::feature_envy::is_orchestrator_receiver;
use crate::middle_man::is_intentional_delegation_type;
use crate::rust_cohesion::{Files, foreign_field_pairs, function_at, takes_self};

/// Foreign share of a method's counted field accesses; same bar as the Go check.
const RATIO_THRESHOLD: f64 = 0.33;
const MIN_FOREIGN: usize = 5;
const MIN_TOTAL: usize = 4;

pub struct FeatureEnvyRustChecker;

impl ArchModelChecker for FeatureEnvyRustChecker {
    fn name(&self) -> &str {
        "feature-envy-rust"
    }

    /// The envious method is often private, which pruning would drop.
    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let fields_by_type = crate::rust_cohesion::fields_by_type(model);
        let mut own: HashMap<&str, HashSet<&str>> = HashMap::new();
        for a in &model.field_accesses {
            own.entry(a.from.as_str()).or_default().insert(&a.to);
        }
        let types_with_methods: HashSet<&str> = model
            .packages
            .values()
            .flat_map(|p| &p.symbols)
            .filter(|s| {
                s.kind == SymbolKind::Method && s.file.extension().is_some_and(|e| e == "rs")
            })
            .filter_map(|s| s.parent.as_deref())
            .collect();
        let mut files = Files::default();
        let mut messages = MessageBuilder::default();
        let mut findings = Vec::new();
        for pkg in model.packages.values() {
            for (type_name, methods) in crate::rust_cohesion::inherent_methods(model, pkg) {
                if is_intentional_delegation_type(type_name) || is_orchestrator_receiver(type_name)
                {
                    continue;
                }
                for m in methods {
                    let local = own.get(m.id.as_str()).map_or(0, HashSet::len);
                    if !takes_self(m, &mut files) {
                        continue;
                    }
                    let Some((source, tree)) = files.get(&m.file) else {
                        continue;
                    };
                    let Some(node) = function_at(tree.root_node(), m.line) else {
                        continue;
                    };
                    let pairs = foreign_field_pairs(node, source, type_name, &fields_by_type);
                    let mut per_type: BTreeMap<&str, usize> = BTreeMap::new();
                    for (ty, _) in &pairs {
                        *per_type.entry(ty).or_default() += 1;
                    }
                    // One envied type: reads spread over several have no clear Move target.
                    let Some((dominant, foreign)) = per_type
                        .iter()
                        .max_by_key(|(name, n)| (**n, std::cmp::Reverse(**name)))
                        .map(|(d, n)| (*d, *n))
                    else {
                        continue;
                    };
                    let total = foreign + local;
                    if local == 0
                        || total < MIN_TOTAL
                        || foreign < MIN_FOREIGN
                        || (foreign as f64 / total as f64) < RATIO_THRESHOLD
                        || !types_with_methods.contains(dominant)
                    {
                        continue;
                    }
                    findings.push(ArchFinding {
                        related_files: Vec::new(),
                        file: Some(m.file.clone()),
                        line: Some(m.line),
                        message: messages.build(&FindingParts {
                            check: "feature-envy-rust",
                            symbol: &format!("{type_name}::{}", m.name),
                            line: m.line,
                            problem: &format!(
                                "{foreign} field reads of {dominant} vs {local} own \
                                 (ratio {:.2}, threshold {RATIO_THRESHOLD})",
                                foreign as f64 / total as f64
                            ),
                            fix: &format!("consider moving it to `{dominant}`"),
                        }),
                        severity_override: None,
                        operation: None,
                    });
                }
            }
        }
        findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        findings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempRepo;

    fn run(src: &str) -> Vec<ArchFinding> {
        TempRepo::new(
            "feature-envy-rust",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("src/lib.rs", src),
            ],
        )
        .run_registry_entry("feature-envy-rust", &ArchitectureConfig::default())
        .expect("check runs")
    }

    const ORDER: &str = "pub struct Order { pub qty: u32, pub unit: u32, pub tax: u32, pub fee: u32, pub disc: u32 }\nimpl Order { pub fn total(&self) -> u32 { self.qty * self.unit } }\n";

    fn envious(receiver: &str, body: &str) -> String {
        format!(
            "{ORDER}pub struct {receiver} {{ pub label: u32 }}\nimpl {receiver} {{\n    pub fn price(&self, o: &Order) -> u32 {{ {body} }}\n}}\n"
        )
    }

    const ENVY_BODY: &str = "self.label + o.qty + o.unit + o.tax + o.fee + o.disc";

    #[test]
    fn fires_when_method_reads_mostly_a_foreign_struct() {
        let found = run(&envious("Invoice", ENVY_BODY));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0]
                .message
                .starts_with("feature-envy-rust: Invoice::price")
        );
        assert!(found[0].message.contains("5 field reads of Order"));
    }

    #[test]
    fn silent_when_own_state_dominates() {
        let names: Vec<String> = (0..12).map(|i| format!("f{i}")).collect();
        let decl = names
            .iter()
            .map(|n| format!("{n}: u32"))
            .collect::<Vec<_>>();
        let reads = names
            .iter()
            .map(|n| format!("self.{n}"))
            .collect::<Vec<_>>();
        let src = format!(
            "{ORDER}pub struct Invoice {{ {} }}\nimpl Invoice {{\n    pub fn price(&self, o: &Order) -> u32 {{ {} + o.qty + o.unit + o.tax + o.fee + o.disc }}\n}}\n",
            decl.join(", "),
            reads.join(" + ")
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn silent_when_foreign_reads_are_few() {
        assert!(run(&envious("Invoice", "self.label + o.qty + o.unit")).is_empty());
    }

    #[test]
    fn silent_for_associated_fns_trait_impls_and_orchestrators() {
        let assoc = ENVY_BODY.replace("self.label", "0");
        let src = format!(
            "{ORDER}pub struct Invoice {{ pub label: u32 }}\nimpl Invoice {{ pub fn price(o: &Order) -> u32 {{ {assoc} }} }}\n"
        );
        assert!(run(&src).is_empty(), "associated fn");
        let tr = format!(
            "{ORDER}pub trait P {{ fn price(&self, o: &Order) -> u32; }}\npub struct Invoice {{ pub label: u32 }}\nimpl P for Invoice {{ fn price(&self, o: &Order) -> u32 {{ {ENVY_BODY} }} }}\n"
        );
        assert!(run(&tr).is_empty(), "trait impl");
        assert!(
            run(&envious("InvoiceBuilder", ENVY_BODY)).is_empty(),
            "orchestrator suffix"
        );
    }

    #[test]
    fn silent_when_target_is_a_method_less_record() {
        let src = envious("Invoice", ENVY_BODY).replace(
            "impl Order { pub fn total(&self) -> u32 { self.qty * self.unit } }\n",
            "",
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn does_not_count_accessor_calls() {
        let calls = ENVY_BODY
            .replace("o.qty", "o.qty()")
            .replace("o.unit", "o.unit()");
        assert!(run(&envious("Invoice", &calls)).is_empty());
    }

    #[test]
    fn skips_reads_inside_nested_fns() {
        let body =
            "fn h(o: &Order) -> u32 { o.qty + o.unit + o.tax + o.fee + o.disc } self.label + h(o)";
        assert!(run(&envious("Invoice", body)).is_empty());
    }

    #[test]
    fn counts_typed_parameters_not_let_bound_values() {
        let body = "let b: Order = make(); self.label + b.qty + b.unit + b.tax + b.fee + b.disc";
        let src = envious("Invoice", body).replace("o: &Order", "k: u32");
        assert!(run(&src).is_empty(), "typed let");
        let built = "let b = Order { qty: 1, unit: 1, tax: 1, fee: 1, disc: 1 }; self.label + b.qty + b.unit + b.tax + b.fee + b.disc";
        let src = envious("Invoice", built).replace("o: &Order", "k: u32");
        assert!(run(&src).is_empty(), "struct-literal let");
    }

    #[test]
    fn silent_when_reads_spread_over_several_types() {
        let other = "pub struct Item { pub a: u32, pub b: u32, pub c: u32 }\nimpl Item { pub fn m(&self) -> u32 { self.a } }\n";
        let src = format!(
            "{other}{}",
            envious(
                "Invoice",
                "self.label + o.qty + o.unit + o.tax + i.a + i.b + i.c"
            )
        )
        .replace("o: &Order", "o: &Order, i: &Item");
        assert!(run(&src).is_empty());
    }
}
