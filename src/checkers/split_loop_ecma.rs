//! `split-loop-typescript` / `split-loop-javascript`: the ECMAScript grammars' loop, assignment
//! and branch shapes for the shared split-loop engine (`split_loop_core`). The two grammars
//! share every node kind used here, so one spec serves both. Opt-in; precision over recall.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::checkers::file_size::is_generated;
use crate::checkers::split_loop_core::{
    self as core, BodyScan, Guard, MAX_TREE_DEPTH, SplitLoopSpec, collect_names, commit_update,
    exceeds_depth, identifier_set, scan_children, scan_guarded,
};

pub struct SplitLoopTypeScriptChecker;
pub struct SplitLoopJavaScriptChecker;

fn run(name: &'static str, ctx: &CheckContext) -> Result<Vec<Finding>> {
    if is_generated(ctx.source) {
        return Ok(Vec::new());
    }
    let tree = ctx
        .tree
        .with_context(|| format!("{name} requires a parsed tree"))?;
    if exceeds_depth(tree.root_node(), MAX_TREE_DEPTH) {
        return Ok(Vec::new());
    }
    let mut findings = Vec::new();
    core::visit(
        &EcmaSplitLoop { name },
        tree.root_node(),
        ctx.source.as_bytes(),
        &mut findings,
    );
    Ok(findings)
}

impl Checker for SplitLoopTypeScriptChecker {
    fn name(&self) -> &str {
        "split-loop-typescript"
    }

    fn description(&self) -> &str {
        "flags a TypeScript loop that advances independent accumulators in one body — Fowler's Split Loop"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::TypeScript)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.ts"]
    }

    fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        run("split-loop-typescript", ctx)
    }
}

impl Checker for SplitLoopJavaScriptChecker {
    fn name(&self) -> &str {
        "split-loop-javascript"
    }

    fn description(&self) -> &str {
        "flags a JavaScript loop that advances independent accumulators in one body — Fowler's Split Loop"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::JavaScript)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"]
    }

    fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        run("split-loop-javascript", ctx)
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![
        Box::new(SplitLoopTypeScriptChecker),
        Box::new(SplitLoopJavaScriptChecker),
    ])
}

struct EcmaSplitLoop {
    name: &'static str,
}

/// Function-like and class nodes own their accumulators; the walker does not enter them.
const SCOPE_KINDS: &[&str] = &[
    "function_expression",
    "function",
    "function_declaration",
    "generator_function",
    "generator_function_declaration",
    "arrow_function",
    "method_definition",
    "class_declaration",
    "class",
];

impl SplitLoopSpec for EcmaSplitLoop {
    fn name(&self) -> &'static str {
        self.name
    }

    fn is_loop(&self, node: Node) -> bool {
        matches!(
            node.kind(),
            "for_statement" | "for_in_statement" | "while_statement"
        )
    }

    /// Shorthand kinds are included so `const { a, b } = item` binds and `{ sum }` reads.
    /// Property names are `property_identifier` and so never collide with an accumulator.
    fn is_identifier(&self, node: Node) -> bool {
        matches!(
            node.kind(),
            "identifier"
                | "shorthand_property_identifier"
                | "shorthand_property_identifier_pattern"
        )
    }

    /// Destructured parallel arrays (`keys.push(k); vals.push(v)` over `[k, v]`) are
    /// projections of one item, so any two item-fed accumulators form one group.
    fn links_all_item_fed(&self) -> bool {
        true
    }

    fn header_variables(&self, loop_node: Node, src: &[u8]) -> BTreeSet<String> {
        let mut vars = BTreeSet::new();
        let fields: &[&str] = match loop_node.kind() {
            "for_statement" => &["initializer", "condition", "increment"],
            "for_in_statement" => &["left"],
            // `while (cond)` steers every statement in the body.
            _ => &["condition"],
        };
        for field in fields {
            if let Some(part) = loop_node.child_by_field_name(field) {
                collect_names(self, part, src, &mut vars);
            }
        }
        vars
    }

    fn scan_statements(
        &self,
        node: Node,
        src: &[u8],
        guards: &mut Vec<Guard>,
        scan: &mut BodyScan,
    ) {
        let kind = node.kind();
        if self.is_loop(node) || kind == "do_statement" || SCOPE_KINDS.contains(&kind) {
            return;
        }
        match kind {
            "break_statement" => {
                // A bare `break` closing a switch case is not an early exit of the loop.
                let closes_case = node.named_child_count() == 0
                    && node
                        .parent()
                        .is_some_and(|p| matches!(p.kind(), "switch_case" | "switch_default"));
                if !closes_case {
                    scan.has_early_exit = true;
                }
                return;
            }
            "continue_statement" | "return_statement" | "throw_statement" => {
                scan.has_early_exit = true;
                return;
            }
            "augmented_assignment_expression" => {
                self.record_augmented(node, src, guards, scan);
                return;
            }
            "assignment_expression" => {
                self.record_plain(node, src, guards, scan);
                return;
            }
            "update_expression" => {
                if let Some((name, deps)) = node
                    .child_by_field_name("argument")
                    .and_then(|t| self.accumulator_target(t, src))
                {
                    commit_update(scan, guards, node, name, deps, true);
                }
                return;
            }
            "call_expression" => {
                if let Some((name, deps)) = self.push_target(node, src) {
                    commit_update(scan, guards, node, name, deps, false);
                    return;
                }
            }
            "variable_declarator" => {
                self.record_local(node, src, scan);
                return;
            }
            "if_statement" => {
                scan_guarded(self, node, &["condition"], src, guards, scan);
                return;
            }
            "switch_statement" | "switch_case" => {
                scan_guarded(self, node, &["value"], src, guards, scan);
                return;
            }
            "switch_body" => {
                scan_guarded(self, node, &[], src, guards, scan);
                return;
            }
            _ => {}
        }
        scan_children(self, node, src, guards, scan);
    }

    /// `if` consequence = 0, alternative = 1; each `case`/`default` of a switch is its own arm.
    fn arm_index(&self, parent: Node, child: Node, index: usize) -> Option<usize> {
        match parent.kind() {
            "if_statement" => {
                let is_field =
                    |f| parent.child_by_field_name(f).map(|c| c.id()) == Some(child.id());
                if is_field("consequence") {
                    Some(0)
                } else if is_field("alternative") {
                    Some(1)
                } else {
                    None
                }
            }
            "switch_body" => {
                matches!(child.kind(), "switch_case" | "switch_default").then_some(index)
            }
            _ => None,
        }
    }
}

impl EcmaSplitLoop {
    /// `x` or `x[k]` (with `x` a plain identifier) → `(x, identifiers in the index key)`.
    fn accumulator_target(&self, target: Node, src: &[u8]) -> Option<(String, BTreeSet<String>)> {
        match target.kind() {
            "identifier" => Some((
                target.utf8_text(src).unwrap_or("").to_string(),
                BTreeSet::new(),
            )),
            "subscript_expression" => {
                let object = target.child_by_field_name("object")?;
                if object.kind() != "identifier" {
                    return None;
                }
                let deps = target
                    .child_by_field_name("index")
                    .map(|i| identifier_set(self, i, src))
                    .unwrap_or_default();
                Some((object.utf8_text(src).unwrap_or("").to_string(), deps))
            }
            _ => None,
        }
    }

    /// `xs.push(a, b)` on a plain identifier → `(xs, identifiers in the arguments)`.
    fn push_target(&self, call: Node, src: &[u8]) -> Option<(String, BTreeSet<String>)> {
        let callee = call.child_by_field_name("function")?;
        if callee.kind() != "member_expression" {
            return None;
        }
        let object = callee.child_by_field_name("object")?;
        let property = callee.child_by_field_name("property")?;
        if object.kind() != "identifier" || property.utf8_text(src).ok()? != "push" {
            return None;
        }
        let deps = call
            .child_by_field_name("arguments")
            .map(|a| identifier_set(self, a, src))
            .unwrap_or_default();
        Some((object.utf8_text(src).unwrap_or("").to_string(), deps))
    }

    /// `x += e`, `x[k] -= e`. Boolean folds (`&&=`, `||=`, `??=`) are flags, not aggregates.
    fn record_augmented(&self, node: Node, src: &[u8], guards: &[Guard], scan: &mut BodyScan) {
        let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return;
        };
        let op = node
            .child_by_field_name("operator")
            .and_then(|o| o.utf8_text(src).ok())
            .unwrap_or("");
        let Some((name, mut deps)) = self.accumulator_target(left, src) else {
            return;
        };
        if matches!(op, "&&=" | "||=" | "??=") {
            scan.accounted.push((node.start_byte(), node.end_byte()));
            return;
        }
        deps.extend(identifier_set(self, right, src));
        let counter = left.kind() == "identifier" && right.kind() == "number";
        commit_update(scan, guards, node, name, deps, counter);
    }

    /// Only `x = x <op> e` accumulates; other plain assignments are derived values, tracked so
    /// a later `count += t` still links to the names `t` was computed from. Indexed stores
    /// build collections and are not jobs (the Rust backtest found them noisy).
    fn record_plain(&self, node: Node, src: &[u8], guards: &[Guard], scan: &mut BodyScan) {
        let (Some(left), Some(right)) = (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ) else {
            return;
        };
        if left.kind() != "identifier" {
            return;
        }
        let name = left.utf8_text(src).unwrap_or("").to_string();
        let rhs = identifier_set(self, right, src);
        if right.kind() == "binary_expression" && rhs.contains(&name) {
            commit_update(scan, guards, node, name, rhs, false);
        } else {
            scan.plain_assigns.entry(name).or_default().extend(rhs);
            scan.accounted.push((node.start_byte(), node.end_byte()));
        }
    }

    fn record_local(&self, node: Node, src: &[u8], scan: &mut BodyScan) {
        let bound = node
            .child_by_field_name("name")
            .map(|n| identifier_set(self, n, src))
            .unwrap_or_default();
        let defs = node
            .child_by_field_name("value")
            .map(|v| identifier_set(self, v, src))
            .unwrap_or_default();
        core::record_local_binding(scan, node, bound, defs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{check_javascript_source, check_typescript_source};

    fn ts(body: &str) -> Vec<Finding> {
        let src = format!("function f(items: number[]): void {{\n{body}\n}}\n");
        check_typescript_source(&SplitLoopTypeScriptChecker, &src).unwrap()
    }

    fn js(body: &str) -> Vec<Finding> {
        let src = format!("function f(items) {{\n{body}\n}}\n");
        check_javascript_source(&SplitLoopJavaScriptChecker, &src).unwrap()
    }

    fn both(body: &str) -> bool {
        let (t, j) = (!ts(body).is_empty(), !js(body).is_empty());
        assert_eq!(t, j, "TS and JS disagree on: {body}");
        t
    }

    #[test]
    fn flags_two_independent_accumulators_in_for_of() {
        let f =
            ts("let a = 0, b = 0;\nfor (const v of items) {\n  a += v;\n  b += items.length;\n}");
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].line, 3);
        assert!(
            f[0].message.starts_with("[split-loop-typescript] "),
            "{f:?}"
        );
        assert!(f[0].message.contains("(a, b)"), "{f:?}");
        let f =
            js("let a = 0, b = 0;\nfor (const v of items) {\n  a += v;\n  b += items.length;\n}");
        assert!(
            f[0].message.starts_with("[split-loop-javascript] "),
            "{f:?}"
        );
    }

    #[test]
    fn flags_classic_for_and_while() {
        assert!(both(
            "let a = 0; let b = 0;\nfor (let i = 0; i < 3; i++) { a += g(); b += h(); }"
        ));
        assert!(both(
            "let a = 0; let b = 0; let n = 0;\nwhile (n < 3) { a += g(); b += h(); n++; }"
        ));
    }

    #[test]
    fn flags_sum_and_push_jobs() {
        assert!(both(
            "let total = 0; const out = [];\nfor (const v of items) { total += v; out.push(h()); }"
        ));
    }

    #[test]
    fn single_accumulator_and_shared_input_are_not_flagged() {
        assert!(!both("let a = 0;\nfor (const v of items) { a += v; }"));
        assert!(!both(
            "let a = 0; const xs = [];\nfor (const v of items) { a += v; xs.push(v); }"
        ));
    }

    #[test]
    fn dependent_accumulators_are_one_group() {
        assert!(!both(
            "let a = 0; let b = 0;\nfor (const v of items) { a += v; b += a; }"
        ));
    }

    #[test]
    fn counters_ride_along() {
        assert!(!both(
            "let a = 0; let n = 0;\nfor (const v of items) { a += g(); n++; }"
        ));
        assert!(!both(
            "let a = 0; let n = 0;\nfor (const v of items) { a += g(); n += 1; }"
        ));
    }

    #[test]
    fn early_exit_and_use_outside_update_suppress() {
        assert!(!both(
            "let a = 0; let b = 0;\nfor (const v of items) { a += g(); b += h(); if (a > 9) break; }"
        ));
        assert!(!both(
            "let a = 0; let b = 0;\nfor (const v of items) { a += g(); b += h(); log(a); }"
        ));
        assert!(!both(
            "let a = 0; let b = 0;\nfor (const v of items) { a += g(); b += h(); throw new Error(); }"
        ));
    }

    #[test]
    fn nested_loops_and_closures_are_their_own_scope() {
        assert!(!both(
            "let a = 0; let b = 0;\nfor (const v of items) { a += v; for (const w of items) { b += h(w); } }"
        ));
        assert!(!both(
            "let a = 0; let b = 0;\nfor (const v of items) { a += v; items.forEach(w => { b += h(w); }); }"
        ));
    }

    #[test]
    fn exclusive_branches_are_one_group() {
        assert!(!both(
            "let ok = 0; let bad = 0;\nfor (const v of items) { if (g(v)) { ok += 1; } else { bad += 1; } }"
        ));
        assert!(!both(
            "let x = 0; let y = 0;\nfor (const v of items) { switch (v) { case 1: x += 1; break; default: y += 1; } }"
        ));
    }

    #[test]
    fn switch_case_break_is_not_an_early_exit() {
        assert!(both(
            "let x = 0; let y = 0;\nfor (const v of items) { switch (g()) { case 1: x += v; break; } y += h(); }"
        ));
    }

    #[test]
    fn destructured_parallel_arrays_are_one_group() {
        assert!(!both(
            "const ks = []; const vs = [];\nfor (const [k, v] of Object.entries(o)) { ks.push(k); vs.push(v); }"
        ));
    }

    #[test]
    fn boolean_folds_and_property_targets_are_not_accumulators() {
        assert!(!both(
            "let a = true; let b = true;\nfor (const v of items) { a &&= f(v); b ||= g(v); }"
        ));
        assert!(!both(
            "for (const v of items) { this.a += f(); this.b += g(); }"
        ));
    }

    #[test]
    fn indexed_stores_are_not_accumulators() {
        assert!(!both(
            "const m = {}; const n = {};\nfor (const v of items) { m[v] = f(); n[v] = g(); }"
        ));
    }

    #[test]
    fn local_derived_values_link_accumulators() {
        assert!(!both(
            "let s = 0; let c = 0;\nfor (const v of items) { const t = s * 2; c += t; s += v; }"
        ));
    }

    #[test]
    fn return_and_continue_are_early_exits() {
        assert!(!both(
            "let a = 0; let b = 0;\nfor (const v of items) { a += g(); b += h(); if (k()) return; }"
        ));
        assert!(!both(
            "let a = 0; let b = 0;\nfor (const v of items) { if (k()) continue; a += g(); b += h(); }"
        ));
    }

    #[test]
    fn boolean_folds_with_calls_are_not_accumulators() {
        assert!(!both(
            "let a = true; let b = true;\nfor (let i = 0; i < 3; i++) { a &&= f(); b ||= g(); }"
        ));
    }

    #[test]
    fn if_arms_are_exclusive() {
        assert!(!both(
            "let a = 0; let b = 0;\nfor (let i = 0; i < 3; i++) { if (c()) { a += f(); } else { b += h(); } }"
        ));
    }

    #[test]
    fn switch_cases_are_exclusive() {
        assert!(!both(
            "let x = 0; let y = 0;\nfor (let i = 0; i < 3; i++) { switch (c()) { case 1: x += f(); break; case 2: y += h(); break; } }"
        ));
    }

    #[test]
    fn self_referencing_plain_assignment_accumulates() {
        assert!(both(
            "let a = 0; let b = 0;\nfor (let i = 0; i < 3; i++) { a = a + f(); b = b + h(); }"
        ));
        assert!(!both(
            "let a = 0; let b = 0;\nfor (let i = 0; i < 3; i++) { a = f(); b = h(); }"
        ));
    }

    #[test]
    fn while_condition_steers_every_statement() {
        assert!(!both(
            "let a = 0; let b = 0; let i = 0;\nwhile (i < n) { a += xs[i]; b += ys[i]; i++; }"
        ));
    }

    #[test]
    fn subscript_targets_accumulate() {
        assert!(both(
            "const m = {}; const n = {};\nfor (let i = 0; i < 3; i++) { m[f()] += 1; n[h()] += 1; }"
        ));
    }

    #[test]
    fn generated_files_are_skipped() {
        let src = "// Code generated by x. DO NOT EDIT.\nlet a=0,b=0;\nfor (const v of xs) { a += f(); b += g(); }\n";
        assert!(
            check_javascript_source(&SplitLoopJavaScriptChecker, src)
                .unwrap()
                .is_empty()
        );
    }
}
