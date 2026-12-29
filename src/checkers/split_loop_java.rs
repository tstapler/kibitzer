//! `split-loop-java`: the Java grammar's loop, assignment and branch shapes for the shared
//! split-loop engine (`split_loop_core`). Precision over recall, as in the Go and Rust specs:
//! loops with early exits, ambiguous accumulator uses or tally-only counters are skipped.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::checkers::file_size::is_generated;
use crate::checkers::split_loop_core::{
    self as core, BodyScan, Guard, MAX_TREE_DEPTH, SplitLoopSpec, commit_update, exceeds_depth,
    identifier_set, record_local_binding, scan_children, scan_guarded,
};
use crate::tree_walk::walk_preorder;

const CHECK_NAME: &str = "split-loop-java";

/// Methods that grow a collection or builder in place: the Java spelling of `x = append(x, ..)`.
pub(crate) const GROWING_METHODS: &[&str] = &[
    "add", "addAll", "addFirst", "addLast", "append", "offer", "push", "put", "putAll",
];

pub struct SplitLoopJavaChecker;

impl Checker for SplitLoopJavaChecker {
    fn name(&self) -> &str {
        CHECK_NAME
    }

    fn description(&self) -> &str {
        "flags a Java loop that advances independent accumulators in one body — Fowler's Split Loop"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Java)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.java"]
    }

    fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if is_generated(ctx.source) {
            return Ok(Vec::new());
        }
        let tree = ctx.tree.context("split-loop-java requires a parsed tree")?;
        if exceeds_depth(tree.root_node(), MAX_TREE_DEPTH) {
            return Ok(Vec::new());
        }
        let mut findings = Vec::new();
        core::visit(
            &JavaSplitLoop,
            tree.root_node(),
            ctx.source.as_bytes(),
            &mut findings,
        );
        Ok(findings)
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(SplitLoopJavaChecker)])
}

const LOOP_KINDS: &[&str] = &[
    "for_statement",
    "enhanced_for_statement",
    "while_statement",
    "do_statement",
];

struct JavaSplitLoop;

impl SplitLoopSpec for JavaSplitLoop {
    fn name(&self) -> &'static str {
        CHECK_NAME
    }

    fn is_loop(&self, node: Node) -> bool {
        LOOP_KINDS.contains(&node.kind())
    }

    /// Method, field and label names are not variables; counting them would link or suppress
    /// an accumulator that merely shares a spelling.
    fn is_identifier(&self, node: Node) -> bool {
        if node.kind() != "identifier" {
            return false;
        }
        let Some(parent) = node.parent() else {
            return true;
        };
        let is_field = |field| parent.child_by_field_name(field).map(|c| c.id()) == Some(node.id());
        !(parent.kind() == "method_invocation" && is_field("name")
            || parent.kind() == "field_access" && is_field("field")
            || parent.kind() == "labeled_statement")
    }

    /// As in Rust and Python: `ks.add(k); vs.add(v)` over one item are projections of it.
    fn links_all_item_fed(&self) -> bool {
        true
    }

    fn header_variables(&self, loop_node: Node, src: &[u8]) -> BTreeSet<String> {
        let mut parts = Vec::new();
        let mut cursor = loop_node.walk();
        match loop_node.kind() {
            "for_statement" => {
                for field in ["init", "condition", "update"] {
                    parts.extend(loop_node.children_by_field_name(field, &mut cursor));
                }
            }
            "enhanced_for_statement" => parts.extend(loop_node.child_by_field_name("name")),
            // `while (cond)` lets the condition steer every statement in the body.
            _ => parts.extend(loop_node.child_by_field_name("condition")),
        }
        parts
            .into_iter()
            .flat_map(|n| identifier_set(self, n, src))
            .collect()
    }

    fn scan_statements(
        &self,
        node: Node,
        src: &[u8],
        guards: &mut Vec<Guard>,
        scan: &mut BodyScan,
    ) {
        match node.kind() {
            kind if LOOP_KINDS.contains(&kind) => return,
            "lambda_expression" | "class_body" | "class_declaration" | "method_declaration" => {
                return;
            }
            "break_statement" if break_targets_switch(node) => return,
            // A `try` makes the body's exception flow part of every accumulator's behaviour.
            "yield_statement" if yield_targets_inner_switch(node) => return,
            "break_statement"
            | "continue_statement"
            | "return_statement"
            | "throw_statement"
            | "yield_statement"
            | "try_statement"
            | "try_with_resources_statement" => {
                scan.has_early_exit = true;
                return;
            }
            "expression_statement" => note_exits(node, scan),
            "local_variable_declaration" => {
                note_exits(node, scan);
                record_local(self, node, src, scan);
                return;
            }
            "assignment_expression" => {
                record_assignment(self, node, src, guards, scan);
                return;
            }
            "update_expression" => {
                record_update(self, node, src, guards, scan);
                return;
            }
            "method_invocation" if record_growing_call(self, node, src, guards, scan) => return,
            "if_statement" => {
                scan_guarded(self, node, &["condition"], src, guards, scan);
                return;
            }
            "switch_expression" => {
                scan_guarded(self, node, &["condition"], src, guards, scan);
                return;
            }
            "switch_block" => {
                scan_guarded(self, node, &[], src, guards, scan);
                return;
            }
            _ => {}
        }
        scan_children(self, node, src, guards, scan);
    }

    /// `if` consequence = 0, alternative = 1 (an `else if` is the alternative); each switch
    /// group or rule is its own arm.
    fn arm_index(&self, parent: Node, child: Node, index: usize) -> Option<usize> {
        match parent.kind() {
            "if_statement" => {
                let is =
                    |field| parent.child_by_field_name(field).map(|c| c.id()) == Some(child.id());
                if is("consequence") {
                    Some(0)
                } else {
                    is("alternative").then_some(1)
                }
            }
            "switch_block" => {
                matches!(child.kind(), "switch_block_statement_group" | "switch_rule")
                    .then_some(index)
            }
            _ => None,
        }
    }
}

/// An unlabeled `break` whose nearest breakable ancestor is a `switch` leaves the switch, not
/// the loop, so it is no early exit.
fn break_targets_switch(node: Node) -> bool {
    if node.named_child_count() > 0 {
        return false;
    }
    let mut cur = node.parent();
    while let Some(n) = cur {
        if n.kind() == "switch_block" {
            return true;
        }
        if LOOP_KINDS.contains(&n.kind()) {
            return false;
        }
        cur = n.parent();
    }
    false
}

/// A `yield` whose nearest enclosing switch expression sits inside the loop only leaves that
/// switch, so it is no loop exit.
fn yield_targets_inner_switch(node: Node) -> bool {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if n.kind() == "switch_expression" {
            return true;
        }
        if LOOP_KINDS.contains(&n.kind()) {
            return false;
        }
        cur = n.parent();
    }
    false
}

/// A `return`/`throw`/`yield` buried inside a statement that is otherwise recorded whole,
/// such as `int v = switch (k) { default -> throw ..; }`.
fn note_exits(node: Node, scan: &mut BodyScan) {
    walk_preorder(node, &mut |n| {
        match n.kind() {
            "lambda_expression" | "class_body" => return false,
            "yield_statement" if yield_targets_inner_switch(n) => {}
            "return_statement" | "throw_statement" | "yield_statement" => {
                scan.has_early_exit = true;
            }
            _ => {}
        }
        true
    });
}

/// `x` or `x[k]` (with `x` a plain identifier) → `(x, identifiers in the index key)`.
fn accumulator_target(
    spec: &JavaSplitLoop,
    target: Node,
    src: &[u8],
) -> Option<(String, BTreeSet<String>)> {
    let text = |n: Node| n.utf8_text(src).unwrap_or("").to_string();
    match target.kind() {
        "identifier" => Some((text(target), BTreeSet::new())),
        "array_access" => {
            let base = target.child_by_field_name("array")?;
            if base.kind() != "identifier" {
                return None;
            }
            let deps = target
                .child_by_field_name("index")
                .map(|k| identifier_set(spec, k, src))
                .unwrap_or_default();
            Some((text(base), deps))
        }
        _ => None,
    }
}

fn record_local(spec: &JavaSplitLoop, node: Node, src: &[u8], scan: &mut BodyScan) {
    let mut cursor = node.walk();
    let (mut bound, mut defs) = (BTreeSet::new(), BTreeSet::new());
    for decl in node.children_by_field_name("declarator", &mut cursor) {
        if let Some(name) = decl.child_by_field_name("name") {
            bound.insert(name.utf8_text(src).unwrap_or("").to_string());
        }
        if let Some(value) = decl.child_by_field_name("value") {
            defs.extend(identifier_set(spec, value, src));
        }
    }
    record_local_binding(scan, node, bound, defs);
}

fn record_assignment(
    spec: &JavaSplitLoop,
    node: Node,
    src: &[u8],
    guards: &[Guard],
    scan: &mut BodyScan,
) {
    let (Some(left), Some(right)) = (
        node.child_by_field_name("left"),
        node.child_by_field_name("right"),
    ) else {
        return;
    };
    let plain = node
        .child_by_field_name("operator")
        .is_some_and(|o| o.kind() == "=");
    let Some((name, mut deps)) = accumulator_target(spec, left, src) else {
        return;
    };
    let rhs_idents = identifier_set(spec, right, src);
    if plain && left.kind() == "identifier" {
        if matches!(right.kind(), "binary_expression" | "method_invocation")
            && rhs_idents.contains(&name)
        {
            deps.extend(rhs_idents);
            commit_update(scan, guards, node, name, deps, false);
        } else {
            // `t = sum * 2`: a derived value, tracked so a later `count += t` still links
            // to `sum`.
            scan.plain_assigns
                .entry(name)
                .or_default()
                .extend(rhs_idents);
            scan.accounted.push((node.start_byte(), node.end_byte()));
        }
        return;
    }
    let counter = !plain && left.kind() == "identifier" && is_constant_step(right, src);
    deps.extend(rhs_idents);
    commit_update(scan, guards, node, name, deps, counter);
}

/// `x++` / `--x`: always a tally.
fn record_update(
    spec: &JavaSplitLoop,
    node: Node,
    src: &[u8],
    guards: &[Guard],
    scan: &mut BodyScan,
) {
    if let Some((name, deps)) = node
        .named_child(0)
        .and_then(|target| accumulator_target(spec, target, src))
    {
        commit_update(scan, guards, node, name, deps, true);
    }
}

/// `x.add(e)` and friends on a plain identifier. Returns whether the call was recorded.
fn record_growing_call(
    spec: &JavaSplitLoop,
    node: Node,
    src: &[u8],
    guards: &[Guard],
    scan: &mut BodyScan,
) -> bool {
    let (Some(object), Some(method)) = (
        node.child_by_field_name("object"),
        node.child_by_field_name("name"),
    ) else {
        return false;
    };
    if object.kind() != "identifier"
        || !GROWING_METHODS.contains(&method.utf8_text(src).unwrap_or(""))
    {
        return false;
    }
    let name = object.utf8_text(src).unwrap_or("").to_string();
    let deps = node
        .child_by_field_name("arguments")
        .map(|a| identifier_set(spec, a, src))
        .unwrap_or_default();
    commit_update(scan, guards, node, name, deps, false);
    true
}

/// A literal or `UPPER_CASE` constant step (`x += 1`, `x += STEP`) is a tally that rides
/// along with the real job instead of being one.
fn is_constant_step(rhs: Node, src: &[u8]) -> bool {
    rhs.kind().ends_with("_literal")
        || rhs.kind() == "identifier" && is_constant_like(rhs.utf8_text(src).unwrap_or(""))
}

/// `UPPER_CASE` names are constants, not per-iteration input.
pub(crate) fn is_constant_like(ident: &str) -> bool {
    ident.chars().any(|c| c.is_ascii_uppercase())
        && ident
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_java_source;

    fn run(body: &str) -> Vec<Finding> {
        let src = format!("class A {{ void f(java.util.List<Item> xs) {{\n{body}\n}} }}\n");
        check_java_source(&SplitLoopJavaChecker, &src).unwrap()
    }

    fn flagged(body: &str) -> bool {
        !run(body).is_empty()
    }

    #[test]
    fn flags_independent_compound_assign_and_add_in_enhanced_for() {
        let out = run(
            "int total = 0;\njava.util.List<String> names = new java.util.ArrayList<>();\nfor (Item it : xs) {\n  total += cost();\n  names.add(label());\n}",
        );
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(out[0].line, 4);
        assert!(
            out[0].message.starts_with("[split-loop-java] "),
            "{:?}",
            out[0]
        );
        assert!(out[0].message.contains("(names, total)"), "{:?}", out[0]);
    }

    #[test]
    fn flags_independent_accumulators_in_classic_for_and_while() {
        assert!(flagged(
            "int a = 0; long b = 0;\nfor (int i = 0; i < 3; i++) {\n  a += g();\n  b += h();\n}"
        ));
        assert!(flagged(
            "int a = 0; StringBuilder b = new StringBuilder();\nwhile (pending()) {\n  a += g();\n  b.append(h());\n}"
        ));
    }

    #[test]
    fn flags_self_referential_plain_assignment_and_array_updates() {
        assert!(flagged(
            "int s = 0; java.util.List<Integer> t = null;\nfor (Item x : xs) {\n  s = s + g();\n  t.add(h());\n}"
        ));
        assert!(flagged(
            "int[] a = new int[3]; int s = 0;\nfor (Item x : xs) {\n  a[k()] += 1;\n  s += g();\n}"
        ));
    }

    #[test]
    fn ignores_accumulators_fed_by_the_same_item() {
        assert!(!flagged(
            "int s = 0; java.util.List<String> t = null;\nfor (Item x : xs) {\n  s += x.price;\n  t.add(x.name);\n}"
        ));
    }

    #[test]
    fn ignores_a_single_accumulator() {
        assert!(!flagged(
            "java.util.List<String> t = null;\nfor (Item x : xs) {\n  t.add(g());\n}"
        ));
    }

    #[test]
    fn ignores_accumulators_that_feed_each_other() {
        assert!(!flagged(
            "int a = 0, b = 0;\nfor (Item x : xs) {\n  a += g();\n  b += a;\n}"
        ));
    }

    #[test]
    fn tally_counters_do_not_count() {
        assert!(!flagged(
            "int a = 0, n = 0;\nfor (Item x : xs) {\n  a += g();\n  n++;\n}"
        ));
        assert!(!flagged(
            "int a = 0, n = 0;\nfor (Item x : xs) {\n  a += g();\n  n += 1;\n}"
        ));
    }

    #[test]
    fn ignores_loops_with_early_exits() {
        for exit in [
            "break;",
            "continue;",
            "return;",
            "throw new RuntimeException();",
        ] {
            let body = format!(
                "int a = 0; long b = 0;\nfor (Item x : xs) {{\n  a += g();\n  b += h();\n  if (done()) {{ {exit} }}\n}}"
            );
            assert!(!flagged(&body), "{exit}");
        }
    }

    #[test]
    fn a_switch_break_is_not_a_loop_exit() {
        assert!(flagged(
            "int a = 0; long b = 0;\nfor (Item x : xs) {\n  a += g();\n  b += h();\n  switch (x.kind) { case 1: log(); break; default: log(); }\n}"
        ));
        // A loop-level `break` after the switch still skips the loop.
        assert!(!flagged(
            "int a = 0, b = 0;\nfor (Item x : xs) {\n  a += g();\n  b += h();\n  switch (x.kind) { case 1: break; }\n  if (a > 3) break;\n}"
        ));
    }

    #[test]
    fn a_labeled_break_inside_a_switch_is_an_exit() {
        assert!(!flagged(
            "int a = 0, b = 0;\nouter: for (Item x : xs) {\n  a += g();\n  b += h();\n  switch (x.kind) { case 1: break outer; }\n}"
        ));
    }

    #[test]
    fn a_try_in_the_body_suppresses_the_finding() {
        assert!(!flagged(
            "int a = 0; long b = 0;\nfor (Item x : xs) {\n  try { a += g(); } catch (Exception e) { }\n  b += h();\n}"
        ));
    }

    #[test]
    fn partitions_by_if_else_and_switch_are_one_group() {
        assert!(!flagged(
            "int ok = 0, bad = 0;\nfor (Item x : xs) {\n  if (check(x)) { ok += g(); } else { bad += h(); }\n}"
        ));
        assert!(!flagged(
            "int a = 0, b = 0;\nfor (Item x : xs) {\n  switch (k()) { case 1 -> a += g(); default -> b += h(); }\n}"
        ));
    }

    #[test]
    fn exclusive_arms_of_one_branch_are_one_group_even_without_shared_inputs() {
        assert!(!flagged(
            "int a = 0, b = 0, c = 0;\nfor (Item x : xs) {\n  if (flag()) { a += g(); } else if (other()) { b += h(); } else { c += k(); }\n}"
        ));
        assert!(!flagged(
            "int a = 0, b = 0;\nfor (Item x : xs) {\n  switch (k()) { case 1: a += g(); break; default: b += h(); }\n}"
        ));
    }

    #[test]
    fn accumulators_fed_by_different_item_parts_are_one_group() {
        assert!(!flagged(
            "int a = 0, b = 0;\nfor (Item x : xs) {\n  int t = h();\n  a += x.p;\n  b += t;\n}"
        ));
    }

    #[test]
    fn follows_a_local_to_its_source() {
        assert!(!flagged(
            "int a = 0, b = 0;\nfor (Item x : xs) {\n  a += g();\n  int t = a * 2;\n  b += t;\n}"
        ));
    }

    #[test]
    fn ignores_the_classic_for_counter() {
        assert!(!flagged(
            "int a = 0;\nfor (int i = 0; i < 3; i++) {\n  a += g();\n}"
        ));
    }

    #[test]
    fn excludes_nested_loop_and_lambda_accumulators_from_the_outer_loop() {
        assert!(!flagged(
            "int a = 0, b = 0;\nfor (Item x : xs) {\n  a += g();\n  for (Item y : xs) { b += h(); }\n}"
        ));
        assert!(!flagged(
            "int a = 0;\nfor (Item x : xs) {\n  a += g();\n  xs.forEach(q -> { b += h(); });\n}"
        ));
    }

    #[test]
    fn an_accumulator_read_elsewhere_in_the_body_is_ambiguous() {
        assert!(!flagged(
            "int a = 0; long b = 0;\nfor (Item x : xs) {\n  a += g();\n  b += h();\n  log(a);\n}"
        ));
    }

    #[test]
    fn field_names_do_not_count_as_variables() {
        assert!(flagged(
            "int a = 0; int b = 0;\nfor (Item x : xs) {\n  a += g().b;\n  b += h().a;\n}"
        ));
    }

    #[test]
    fn skips_generated_files() {
        let src = "// Code generated by tool. DO NOT EDIT.\nclass A { void f() { int a = 0, b = 0; for (;;) { a += g(); b += h(); } } }\n";
        assert!(
            check_java_source(&SplitLoopJavaChecker, src)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn deeply_nested_input_is_skipped_without_overflowing_the_stack() {
        let deep = format!("{}1{}", "(".repeat(2000), ")".repeat(2000));
        let src = format!(
            "class A {{ void f() {{ int a = 0, b = 0; for (;;) {{ a += g(); b += h(); }} int z = {deep}; }} }}\n"
        );
        assert!(
            check_java_source(&SplitLoopJavaChecker, &src)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn flags_do_while_loops() {
        assert!(flagged(
            "int a = 0; long b = 0;\ndo {\n  a += g();\n  b += h();\n} while (pending());"
        ));
    }

    #[test]
    fn a_yield_leaving_an_inner_switch_is_not_a_loop_exit() {
        assert!(flagged(
            "int a = 0; long b = 0;\nfor (Item x : xs) {\n  a += g();\n  b += h();\n  int v = switch (k()) { case 1 -> { yield 2; } default -> 3; };\n}"
        ));
    }

    #[test]
    fn a_yield_leaving_a_switch_around_the_loop_is_an_exit() {
        assert!(!flagged(
            "int r = switch (k()) { default -> {\n  int a = 0; long b = 0;\n  for (Item x : xs) {\n    a += g();\n    b += h();\n    if (c()) yield 1;\n  }\n  yield 2;\n} };"
        ));
    }

    #[test]
    fn a_try_with_resources_in_the_body_suppresses_the_finding() {
        assert!(!flagged(
            "int a = 0; long b = 0;\nfor (Item x : xs) {\n  try (var r = open()) { a += g(); }\n  b += h();\n}"
        ));
    }

    #[test]
    fn anonymous_class_bodies_are_not_scanned() {
        assert!(!flagged(
            "int a = 0; long b = 0;\nfor (Item x : xs) {\n  a += g();\n  register(new Runnable() { public void run() { b += h(); } });\n}"
        ));
    }

    #[test]
    fn local_class_declarations_are_not_scanned() {
        assert!(!flagged(
            "int a = 0; long b = 0;\nfor (Item x : xs) {\n  a += g();\n  class L { void m() { b += h(); } }\n}"
        ));
    }

    #[test]
    fn a_label_spelled_like_an_accumulator_is_not_a_read() {
        assert!(flagged(
            "int a = 0; long b = 0;\nfor (Item x : xs) {\n  a += g();\n  b += h();\n  a: { log(); }\n}"
        ));
    }

    #[test]
    fn classic_for_update_clause_variables_are_item_fed() {
        assert!(!flagged(
            "int a = 0; long b = 0;\nfor (int i = 0; i < 3; i = adv(w)) {\n  a += i;\n  b += w;\n}"
        ));
    }

    #[test]
    fn classic_for_init_clause_variables_are_item_fed() {
        assert!(!flagged(
            "int a = 0; long b = 0;\nfor (int i = 0, j = seed(); i < 3; i++) {\n  a += i;\n  b += j;\n}"
        ));
    }

    #[test]
    fn a_break_in_a_loop_inside_a_switch_case_is_still_a_loop_exit() {
        assert!(!flagged(
            "int a = 0; long b = 0;\nswitch (k()) { case 1:\n  for (Item x : xs) {\n    a += g();\n    b += h();\n    if (c()) break;\n  }\n}"
        ));
    }

    #[test]
    fn a_throw_in_a_switch_expression_assignment_is_an_exit() {
        assert!(!flagged(
            "int a = 0; long b = 0;\nint v = 0;\nfor (Item x : xs) {\n  a += g();\n  b += h();\n  v = switch (k()) { case 1 -> 2; default -> throw new IllegalStateException(); };\n}"
        ));
    }

    #[test]
    fn a_throw_in_a_switch_expression_declaration_is_an_exit() {
        assert!(!flagged(
            "int a = 0; long b = 0;\nfor (Item x : xs) {\n  a += g();\n  b += h();\n  int v = switch (k()) { case 1 -> 2; default -> throw new IllegalStateException(); };\n}"
        ));
    }

    #[test]
    fn map_put_is_a_growing_call() {
        assert!(flagged(
            "int a = 0; java.util.Map<String, Integer> m = null;\nfor (Item x : xs) {\n  a += g();\n  m.put(k(), h());\n}"
        ));
    }

    #[test]
    fn map_put_all_is_a_growing_call() {
        assert!(flagged(
            "int a = 0; java.util.Map<String, Integer> m = null;\nfor (Item x : xs) {\n  a += g();\n  m.putAll(h());\n}"
        ));
    }

    #[test]
    fn an_upper_case_constant_step_is_a_tally() {
        assert!(!flagged(
            "int a = 0, n = 0;\nfor (Item x : xs) {\n  a += g();\n  n += STEP;\n}"
        ));
    }

    #[test]
    fn a_self_referential_call_assignment_is_an_update() {
        assert!(flagged(
            "int s = 0; java.util.List<Integer> t = null;\nfor (Item x : xs) {\n  s = Math.max(s, g());\n  t.add(h());\n}"
        ));
    }

    #[test]
    fn a_switch_condition_steers_the_accumulators_it_guards() {
        assert!(!flagged(
            "int a = 0, b = 0;\nfor (Item x : xs) {\n  switch (x.kind) { case 1 -> a += g(); default -> log(); }\n  b += x.size;\n}"
        ));
    }

    #[test]
    fn nested_array_access_is_not_an_accumulator() {
        assert!(!flagged(
            "int a = 0; int[][] g2 = 0;\nfor (Item x : xs) {\n  g2[i()][j()] += h();\n  a += g();\n}"
        ));
    }

    #[test]
    fn a_yield_in_a_switch_expression_argument_is_not_a_loop_exit() {
        assert!(flagged(
            "int a = 0; long b = 0;\nfor (Item x : xs) {\n  a += g();\n  b += h();\n  use(switch (k()) { case 1 -> { yield 2; } default -> 3; });\n}"
        ));
    }
}
