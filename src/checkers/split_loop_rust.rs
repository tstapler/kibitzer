//! `split-loop-rust`: the Rust grammar's loop, assignment and branch shapes for the shared
//! split-loop engine (`split_loop_core`). Precision over recall: loops with early exits,
//! ambiguous accumulator uses or tally-only counters are skipped.
//! Rules and backtest: docs/split-loop-rust-false-positives.md.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use super::rust_common::{in_test_code, is_test_path, text};
use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::checkers::file_size::is_generated;
use crate::checkers::split_loop_core::{
    self as core, BodyScan, Guard, MAX_TREE_DEPTH, SplitLoopSpec, commit_update, exceeds_depth,
    identifier_set, scan_children, scan_guarded,
};
use crate::tree_walk::walk_preorder;

const CHECK_NAME: &str = "split-loop-rust";

pub struct SplitLoopRustChecker;

impl Checker for SplitLoopRustChecker {
    fn name(&self) -> &str {
        CHECK_NAME
    }

    fn description(&self) -> &str {
        "flags a Rust loop that advances independent accumulators in one body — Fowler's Split Loop"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Rust)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.rs"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if is_generated(ctx.source) || is_test_path(file) {
            return Ok(Vec::new());
        }
        let tree = ctx.tree.context("split-loop-rust requires a parsed tree")?;
        if exceeds_depth(tree.root_node(), MAX_TREE_DEPTH) {
            return Ok(Vec::new());
        }
        let mut findings = Vec::new();
        let spec = RustSplitLoop { source: ctx.source };
        core::visit(
            &spec,
            tree.root_node(),
            ctx.source.as_bytes(),
            &mut findings,
        );
        Ok(findings)
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(SplitLoopRustChecker)])
}

/// Holds the `&str` view of the source because `rust_common` helpers take `&str`, not bytes.
struct RustSplitLoop<'a> {
    source: &'a str,
}

impl SplitLoopSpec for RustSplitLoop<'_> {
    fn name(&self) -> &'static str {
        CHECK_NAME
    }

    fn is_loop(&self, node: Node) -> bool {
        matches!(
            node.kind(),
            "for_expression" | "while_expression" | "loop_expression"
        )
    }

    fn is_identifier(&self, node: Node) -> bool {
        matches!(node.kind(), "identifier" | "shorthand_field_identifier")
    }

    fn is_reportable(&self, loop_node: Node, _: &[u8]) -> bool {
        !in_test_code(loop_node, self.source)
    }

    /// `keys.push(k); values.push(v)` over `(k, v)` are projections of one item, so any two
    /// item-fed accumulators form one group (Go links only pairs that share an input).
    fn links_all_item_fed(&self) -> bool {
        true
    }

    fn header_variables(&self, loop_node: Node, _: &[u8]) -> BTreeSet<String> {
        let spec = self;
        let source = self.source.as_bytes();
        let mut vars = BTreeSet::new();
        match loop_node.kind() {
            "for_expression" => {
                if let Some(p) = loop_node.child_by_field_name("pattern") {
                    vars.extend(identifier_set(spec, p, source));
                }
            }
            // `while cond { .. }` / `while let`: the condition steers every statement in the body.
            "while_expression" => {
                if let Some(c) = loop_node.child_by_field_name("condition") {
                    vars.extend(identifier_set(spec, c, source));
                }
            }
            _ => {}
        }
        vars
    }

    fn scan_statements(&self, node: Node, _: &[u8], guards: &mut Vec<Guard>, scan: &mut BodyScan) {
        let source = self.source.as_bytes();
        match node.kind() {
            "for_expression" | "while_expression" | "loop_expression" | "closure_expression"
            | "function_item" | "async_block" => return,
            "break_expression" | "continue_expression" | "return_expression" | "try_expression" => {
                scan.has_early_exit = true;
                return;
            }
            "compound_assignment_expr" | "assignment_expression" => {
                note_exits(node, scan);
                record_assignment(self, node, guards, scan);
                return;
            }
            "call_expression" => {
                note_exits(node, scan);
            }
            "let_declaration" => {
                note_exits(node, scan);
                record_local(self, node, scan);
                return;
            }
            "if_expression" => {
                scan_guarded(self, node, &["condition"], source, guards, scan);
                return;
            }
            "match_expression" => {
                scan_match(self, node, guards, scan);
                return;
            }
            _ => {}
        }
        scan_children(self, node, source, guards, scan);
    }

    /// `if` consequence = 0, alternative = 1. `match` arms are handled by `scan_match`.
    fn arm_index(&self, parent: Node, child: Node, _: usize) -> Option<usize> {
        if parent.kind() != "if_expression" {
            return None;
        }
        let is_field =
            |field| parent.child_by_field_name(field).map(|c| c.id()) == Some(child.id());
        if is_field("consequence") {
            Some(0)
        } else if is_field("alternative") {
            Some(1)
        } else {
            None
        }
    }
}

/// Like `core::scan_guarded`, but each `match_arm` is its own branch guarded by its pattern.
fn scan_match(spec: &RustSplitLoop, node: Node, guards: &mut Vec<Guard>, scan: &mut BodyScan) {
    let source = spec.source.as_bytes();
    let mut guard = Guard::default();
    if let Some(g) = node.child_by_field_name("value") {
        guard.idents.extend(identifier_set(spec, g, source));
        guard.spans.push((g.start_byte(), g.end_byte()));
    }
    guards.push(guard);
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    let mut arm = 0usize;
    for child in children {
        if child.kind() == "match_block" {
            let mut c2 = child.walk();
            for arm_node in child.children(&mut c2).filter(|c| c.kind() == "match_arm") {
                let mut g = Guard {
                    branch: Some((node.id(), arm)),
                    ..Guard::default()
                };
                if let Some(p) = arm_node.child_by_field_name("pattern") {
                    g.idents.extend(identifier_set(spec, p, source));
                    g.spans.push((p.start_byte(), p.end_byte()));
                }
                arm += 1;
                guards.push(g);
                spec.scan_statements(arm_node, source, guards, scan);
                guards.pop();
            }
            continue;
        }
        guards.push(Guard::default());
        spec.scan_statements(child, source, guards, scan);
        guards.pop();
    }
    guards.pop();
}

/// A `?`/`return`/`break`/`continue` buried inside a statement that is otherwise recorded whole.
fn note_exits(node: Node, scan: &mut BodyScan) {
    walk_preorder(node, &mut |n| {
        match n.kind() {
            "closure_expression" | "async_block" => return false,
            "try_expression" | "return_expression" | "break_expression" | "continue_expression" => {
                scan.has_early_exit = true;
            }
            _ => {}
        }
        true
    });
}

fn record_local(spec: &RustSplitLoop, node: Node, scan: &mut BodyScan) {
    let bound = node
        .child_by_field_name("pattern")
        .map(|p| identifier_set(spec, p, spec.source.as_bytes()))
        .unwrap_or_default();
    let defs = node
        .child_by_field_name("value")
        .map(|v| identifier_set(spec, v, spec.source.as_bytes()))
        .unwrap_or_default();
    core::record_local_binding(scan, node, bound, defs);
}

/// `x` or `x[k]` (with `x` a plain identifier) → `(x, identifiers in the index key)`.
fn accumulator_target(
    spec: &RustSplitLoop,
    target: Node,
    source: &str,
) -> Option<(String, BTreeSet<String>)> {
    match target.kind() {
        "identifier" => Some((text(target, source).to_string(), BTreeSet::new())),
        "index_expression" => {
            let base = target.named_child(0)?;
            if base.kind() != "identifier" {
                return None;
            }
            let deps = target
                .named_child(1)
                .map(|i| identifier_set(spec, i, source.as_bytes()))
                .unwrap_or_default();
            Some((text(base, source).to_string(), deps))
        }
        _ => None,
    }
}

fn record_assignment(spec: &RustSplitLoop, node: Node, guards: &[Guard], scan: &mut BodyScan) {
    let source = spec.source;
    let (Some(lhs), Some(rhs)) = (
        node.child_by_field_name("left"),
        node.child_by_field_name("right"),
    ) else {
        return;
    };
    let is_plain = node.kind() == "assignment_expression";
    let Some((name, mut deps)) = accumulator_target(spec, lhs, source) else {
        return;
    };
    let rhs_idents = value_identifiers(rhs, source);
    if is_plain {
        // Only `x = x <op> e` accumulates; indexed stores (`x[k] = e`) and other plain
        // assignments build collections or move state, which backtests showed are not jobs.
        if lhs.kind() == "identifier"
            && rhs_idents.contains(&name)
            && rhs.kind() == "binary_expression"
        {
            deps.extend(rhs_idents);
            commit_update(scan, guards, node, name, deps, false);
        } else if lhs.kind() == "identifier" {
            scan.plain_assigns
                .entry(name)
                .or_default()
                .extend(rhs_idents);
            scan.accounted.push((node.start_byte(), node.end_byte()));
        }
        return;
    }
    // `ok &= cond` / `any |= cond` fold a predicate: a flag, not an aggregate job.
    if is_flag_fold(node, rhs, source) {
        scan.accounted.push((node.start_byte(), node.end_byte()));
        return;
    }
    // `x += 1` and `x += CONST_STEP` advance a position or tally; they ride along with the
    // real job instead of being one.
    let counter = rhs.kind() == "integer_literal" || rhs_idents.iter().all(|i| is_constant_like(i));
    deps.extend(rhs_idents);
    commit_update(scan, guards, node, name, deps, counter);
}

/// Identifiers read by `node`, without module paths (`libc::CPU_MAX` is a constant, not input).
fn value_identifiers(node: Node, source: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    walk_preorder(node, &mut |n| {
        if n.kind() == "scoped_identifier" {
            return false;
        }
        if matches!(n.kind(), "identifier" | "shorthand_field_identifier") {
            out.insert(text(n, source).to_string());
        }
        true
    });
    out
}

fn is_flag_fold(assign: Node, rhs: Node, source: &str) -> bool {
    let op = assign
        .child_by_field_name("operator")
        .map_or("", |o| text(o, source));
    matches!(op, "&=" | "|=")
        && rhs.kind() == "binary_expression"
        && rhs.child_by_field_name("operator").is_some_and(|o| {
            matches!(
                o.kind(),
                "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||"
            )
        })
}

/// `CONST_NAME`, a primitive type from an `as` cast, or `_`: not a per-iteration input.
fn is_constant_like(ident: &str) -> bool {
    const PRIMITIVES: &[&str] = &[
        "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
        "f32", "f64", "bool", "char",
    ];
    ident == "_"
        || PRIMITIVES.contains(&ident)
        || ident
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn findings(body: &str) -> Vec<Finding> {
        let src = format!("fn f(items: &[i32]) {{\n{body}\n}}\n");
        crate::test_support::check_rust_source(&SplitLoopRustChecker, &src).unwrap()
    }

    fn flagged(body: &str) -> bool {
        !findings(body).is_empty()
    }

    #[test]
    fn flags_two_independent_plus_equals_accumulators() {
        let f = findings(
            "let mut a = 0; let mut b = 0;\nfor v in items { a += v; b += items.len() as i32; }",
        );
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].message.contains("(a, b)"));
    }

    #[test]
    fn collection_builders_are_not_accumulators() {
        assert!(!flagged(
            "let mut xs = vec![]; let mut ys = vec![];\nfor v in items { xs.push(*v); ys.push(items.len()); }"
        ));
        assert!(!flagged(
            "let mut xs = [0; 4]; let mut ys = [0; 4];\nfor v in items { xs[0] = *v; ys[1] = items.len(); }"
        ));
    }

    #[test]
    fn constant_step_updates_are_not_accumulators() {
        assert!(!flagged(
            "let mut a = 0; let mut off = 0;\nfor v in items { a += v; off += STEP as i32; }"
        ));
    }

    #[test]
    fn loop_form_and_nested_loops() {
        assert!(!flagged(
            "let (mut a, mut b) = (0, 0);\nloop { a += g(); b += h(); if i() { return; } }"
        ));
        assert!(flagged(
            "let (mut a, mut b) = (0, 0); let mut n = 0;\nwhile n < 3 { a += g(); b += h(); n += 1; }"
        ));
        assert!(!flagged(
            "let (mut a, mut b) = (0, 0);\nfor v in items { a += v; for w in items { b += h(*w); } }"
        ));
    }

    #[test]
    fn predicate_flag_folds_are_not_accumulators() {
        assert!(!flagged(
            "let (mut a, mut b) = (true, true);\nfor _ in 0..n { a &= f() == 0; b &= g() == 0; }"
        ));
    }

    #[test]
    fn independent_numeric_products_are_flagged() {
        assert!(flagged(
            "let (mut a, mut b) = (1.0, 1.0);\nfor _ in 0..n { a *= f(); b *= g(); }"
        ));
    }

    #[test]
    fn flags_while_and_loop_forms_too() {
        assert!(flagged(
            "let mut a = 0; let mut b = 0; let mut i = 0;\nwhile i < 3 { a += g(); b += h(); i += 1; }"
        ));
    }

    #[test]
    fn single_accumulator_is_not_flagged() {
        assert!(!flagged("let mut a = 0;\nfor v in items { a += v; }"));
    }

    #[test]
    fn cross_referencing_accumulators_are_not_flagged() {
        assert!(!flagged(
            "let mut a = 0; let mut b = 0;\nfor v in items { a += v; b += a; }"
        ));
        assert!(!flagged(
            "let mut a = 0; let mut b = 0;\nfor v in items { a += v; let t = a * 2; b += t; }"
        ));
    }

    #[test]
    fn same_per_iteration_input_is_one_group() {
        assert!(!flagged(
            "let mut a = 0; let mut b = 0;\nfor v in items { a += v; b += v * 2; }"
        ));
    }

    #[test]
    fn parallel_projections_of_one_item_are_one_group() {
        assert!(!flagged(
            "let mut ks = vec![]; let mut vs = vec![];\nfor (k, v) in items { ks.push(k); vs.push(v); }"
        ));
    }

    #[test]
    fn initialisation_state_evolution_are_not_accumulation() {
        assert!(!flagged(
            "let mut xs = vec![]; let mut ys = vec![];\nfor _ in items { xs.push(Vec::new()); ys.push(0); }"
        ));
        assert!(!flagged(
            "let (mut w, mut h) = (1, 1);\nfor _ in items { w = std::cmp::max(w / 2, 1); h = std::cmp::max(h / 2, 1); }"
        ));
    }

    #[test]
    fn if_else_partition_is_one_group() {
        assert!(!flagged(
            "let (mut a, mut b) = (0, 0);\nfor v in items { if c() { a += g(); } else { b += h(); } }"
        ));
    }

    #[test]
    fn guard_reading_the_other_accumulator_links_them() {
        assert!(!flagged(
            "let mut a = 0; let mut b = 0;\nfor _ in items { a += g(); if a > 10 { b += h(); } }"
        ));
        assert!(flagged(
            "let mut a = 0; let mut b = 0;\nfor _ in items { a += g(); if c() { b += h(); } }"
        ));
    }

    #[test]
    fn early_exits_and_question_marks_are_not_flagged() {
        assert!(!flagged(
            "let mut a = 0; let mut b = 0;\nfor _ in items { a += g(); b += h(); if x() { break; } }"
        ));
        assert!(!flagged(
            "let mut a = 0; let mut b = 0;\nfor _ in items { a += g()?; b += h(); }"
        ));
    }

    #[test]
    fn use_of_an_accumulator_elsewhere_is_ambiguous() {
        assert!(!flagged(
            "let mut a = 0; let mut b = 0;\nfor _ in items { a += g(); b += h(); println!(\"{}\", a); }"
        ));
    }

    #[test]
    fn tally_counters_do_not_count() {
        assert!(!flagged(
            "let mut a = 0; let mut n = 0;\nfor _ in items { a += g(); n += 1; }"
        ));
    }

    #[test]
    fn nested_loops_and_closures_are_their_own_scope() {
        assert!(!flagged(
            "let mut a = 0; let mut b = 0;\nfor v in items { a += v; let c = || { b += g(); }; }"
        ));
    }

    #[test]
    fn accumulators_fed_by_different_item_parts_are_one_group() {
        assert!(!flagged(
            "let mut a = 0; let mut b = 0;\nfor (k, v) in items { a += k; b += v; }"
        ));
    }

    #[test]
    fn match_arms_partition_and_loops_in_test_code_are_skipped() {
        assert!(!flagged(
            "let (mut a, mut b) = (0, 0);\nfor _ in items { match k() { 1 => a += g(), _ => b += h() } }"
        ));
        assert!(flagged(
            "let (mut a, mut b) = (0, 0);\nfor _ in items { a += g(); match k() { 1 => b += h(), _ => {} } }"
        ));
        let src = "#[cfg(test)]\nmod t {\n    #[test]\n    fn f() {\n        let (mut a, mut b) = (0, 0);\n        for _ in 0..3 { a += g(); b += h(); }\n    }\n}\n";
        let f = crate::test_support::check_rust_source(&SplitLoopRustChecker, src).unwrap();
        assert!(f.is_empty(), "{f:?}");
    }

    const AB: &str = "let mut a = 0; let mut b = 0;\n";

    #[test]
    fn three_item_fed_accumulators_chain_into_one_group() {
        assert!(!flagged(
            "let (mut a, mut b, mut c) = (0, 0, 0);\nfor (x, y, z) in items { a += x; b += y; c += z; }"
        ));
    }

    #[test]
    fn while_condition_variables_steer_the_body() {
        assert!(!flagged(&format!(
            "{AB}let mut cur = 0; let lim = 9;\nwhile cur < lim {{ a += g(); cur += step(); }}"
        )));
    }

    #[test]
    fn closures_and_async_blocks_are_their_own_scope() {
        assert!(!flagged(&format!(
            "{AB}for v in items {{ a += v; run(|| {{ b += g(); }}); }}"
        )));
        assert!(!flagged(&format!(
            "{AB}for v in items {{ a += v; async {{ b += g(); }}; }}"
        )));
    }

    #[test]
    fn question_marks_in_statements_are_early_exits() {
        assert!(!flagged(&format!(
            "{AB}for _ in items {{ a += g(); b += h(); k()?; }}"
        )));
        assert!(!flagged(&format!(
            "{AB}for _ in items {{ a += g(); b += h(); let t = k()?; }}"
        )));
        assert!(!flagged(&format!(
            "{AB}for _ in items {{ a += g(); b += h(); match k()? {{ _ => {{}} }} }}"
        )));
        assert!(flagged(&format!(
            "{AB}for _ in items {{ a += g(); b += h(); let t = || {{ k()?; }}; }}"
        )));
    }

    #[test]
    fn shared_if_and_match_conditions_link_their_branches() {
        assert!(!flagged(&format!(
            "{AB}for m in items {{ if m > 0 {{ a += g(); }} if m < 0 {{ b += h(); }} }}"
        )));
        assert!(!flagged(&format!(
            "{AB}for m in items {{ match m {{ 1 => a += g(), _ => {{}} }} match m {{ 2 => b += h(), _ => {{}} }} }}"
        )));
    }

    #[test]
    fn a_loop_nested_in_a_loop_is_reported_on_its_own() {
        let f = findings(&format!(
            "{AB}for v in items {{ for w in items {{ a += g(); b += h(); }} }}"
        ));
        assert_eq!(f.len(), 1, "{f:?}");
    }
}
