//! `split-loop-kotlin`: the Kotlin grammar's loop, assignment and branch shapes for the shared
//! split-loop engine (`split_loop_core`). Precision over recall, as in the Go and Rust specs:
//! loops with early exits, ambiguous accumulator uses or tally-only counters are skipped.
//! tree-sitter-kotlin-ng gives most nodes no field names, so shapes are read positionally.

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
use crate::checkers::split_loop_java::{GROWING_METHODS, is_constant_like};
use crate::tree_walk::walk_preorder;

const CHECK_NAME: &str = "split-loop-kotlin";

pub struct SplitLoopKotlinChecker;

impl Checker for SplitLoopKotlinChecker {
    fn name(&self) -> &str {
        CHECK_NAME
    }

    fn description(&self) -> &str {
        "flags a Kotlin loop that advances independent accumulators in one body — Fowler's Split Loop"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Kotlin)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.kt", "**/*.kts"]
    }

    fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if is_generated(ctx.source) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("split-loop-kotlin requires a parsed tree")?;
        if exceeds_depth(tree.root_node(), MAX_TREE_DEPTH) {
            return Ok(Vec::new());
        }
        let mut findings = Vec::new();
        core::visit(
            &KotlinSplitLoop,
            tree.root_node(),
            ctx.source.as_bytes(),
            &mut findings,
        );
        Ok(findings)
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(SplitLoopKotlinChecker)])
}

const LOOP_KINDS: &[&str] = &["for_statement", "while_statement", "do_while_statement"];
const DECLARATION_KINDS: &[&str] = &["variable_declaration", "multi_variable_declaration"];

struct KotlinSplitLoop;

impl SplitLoopSpec for KotlinSplitLoop {
    fn name(&self) -> &'static str {
        CHECK_NAME
    }

    fn is_loop(&self, node: Node) -> bool {
        LOOP_KINDS.contains(&node.kind())
    }

    /// The grammar has no `body` field: it is the last child of `for`/`while` and the first
    /// non-label child of `do .. while`.
    fn loop_body<'a>(&self, loop_node: Node<'a>) -> Option<Node<'a>> {
        let condition = loop_node.child_by_field_name("condition").map(|c| c.id());
        let mut cursor = loop_node.walk();
        let mut named = loop_node
            .named_children(&mut cursor)
            .filter(|c| c.kind() != "label" && Some(c.id()) != condition);
        if loop_node.kind() == "do_while_statement" {
            named.next()
        } else {
            named.last()
        }
    }

    /// Callee, member, type and parameter-name identifiers are not variables; counting them
    /// would link or suppress an accumulator that merely shares a spelling.
    fn is_identifier(&self, node: Node) -> bool {
        if node.kind() != "identifier" {
            return false;
        }
        let Some(parent) = node.parent() else {
            return true;
        };
        let is_first = parent.child(0).map(|c| c.id()) == Some(node.id());
        let prev = node.prev_sibling().map(|s| s.kind());
        let next = node.next_sibling().map(|s| s.kind());
        !(parent.kind() == "user_type"
            || parent.kind() == "navigation_expression" && matches!(prev, Some("." | "?."))
            || parent.kind() == "call_expression" && is_first
            || parent.kind() == "infix_expression"
                && parent.child(1).map(|c| c.id()) == Some(node.id())
            || parent.kind() == "value_argument" && next == Some("=")
            || parent.kind() == "return_expression"
                && parent.child_by_field_name("label").map(|c| c.id()) == Some(node.id()))
    }

    /// The grammar splits a bare `$name` template into a `$` leaf and a following text leaf
    /// that starts with the name, so no identifier node is produced.
    fn hidden_identifiers(&self, node: Node, src: &[u8], out: &mut Vec<(String, usize)>) {
        if node.kind() != "string_content" || node.utf8_text(src) != Ok("$") {
            return;
        }
        let Some(text) = node.next_sibling().filter(|n| n.kind() == "string_content") else {
            return;
        };
        let name: String = text
            .utf8_text(src)
            .unwrap_or("")
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if name.chars().next().is_some_and(|c| !c.is_ascii_digit()) {
            out.push((name, text.start_byte()));
        }
    }

    /// As in Rust and Python: `ks.add(k); vs.add(v)` over one item are projections of it.
    fn links_all_item_fed(&self) -> bool {
        true
    }

    fn header_variables(&self, loop_node: Node, src: &[u8]) -> BTreeSet<String> {
        let mut vars = BTreeSet::new();
        if loop_node.kind() == "for_statement" {
            let mut cursor = loop_node.walk();
            for decl in loop_node
                .named_children(&mut cursor)
                .filter(|c| DECLARATION_KINDS.contains(&c.kind()))
            {
                vars.extend(identifier_set(self, decl, src));
            }
        } else if let Some(cond) = loop_node.child_by_field_name("condition") {
            // `while (cond)` lets the condition steer every statement in the body.
            vars.extend(identifier_set(self, cond, src));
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
        match node.kind() {
            kind if LOOP_KINDS.contains(&kind) => return,
            "lambda_literal"
            | "anonymous_function"
            | "object_literal"
            | "class_declaration"
            | "function_declaration" => return,
            // A `try` makes the body's exception flow part of every accumulator's behaviour.
            "return_expression" | "throw_expression" | "try_expression" => {
                scan.has_early_exit = true;
                return;
            }
            "identifier" | "labeled_expression" if is_loop_jump(node, src) => {
                scan.has_early_exit = true;
                return;
            }
            "assignment" => {
                note_exits(node, src, scan);
                record_assignment(self, node, src, guards, scan);
                return;
            }
            "unary_expression" if is_update(node, src) => {
                record_update(self, node, src, guards, scan);
                return;
            }
            "property_declaration" => {
                note_exits(node, src, scan);
                record_local(self, node, src, scan);
                return;
            }
            "call_expression" if record_growing_call(self, node, src, guards, scan) => {
                note_exits(node, src, scan);
                return;
            }
            "if_expression" => {
                scan_guarded(self, node, &["condition"], src, guards, scan);
                return;
            }
            "when_expression" => {
                scan_when(self, node, src, guards, scan);
                return;
            }
            _ => {}
        }
        scan_children(self, node, src, guards, scan);
    }

    /// The consequence is arm 0 and whatever follows `else` is arm 1, so an `else if` stays
    /// exclusive with the branch it extends.
    fn arm_index(&self, parent: Node, child: Node, _index: usize) -> Option<usize> {
        if parent.kind() != "if_expression" || !child.is_named() {
            return None;
        }
        if parent.child_by_field_name("condition").map(|c| c.id()) == Some(child.id()) {
            return None;
        }
        Some(usize::from(
            child.prev_sibling().map(|s| s.kind()) == Some("else"),
        ))
    }
}

/// `break`/`continue` parse as bare identifiers; labeled ones as `labeled_expression`.
fn is_loop_jump(node: Node, src: &[u8]) -> bool {
    match node.kind() {
        "identifier" => matches!(node.utf8_text(src).unwrap_or(""), "break" | "continue"),
        _ => node.child(0).is_some_and(|l| {
            l.kind() == "label" && {
                let t = l.utf8_text(src).unwrap_or("");
                t.starts_with("break@") || t.starts_with("continue@")
            }
        }),
    }
}

/// Each `when` entry is its own branch guarded by its conditions.
fn scan_when(
    spec: &KotlinSplitLoop,
    node: Node,
    src: &[u8],
    guards: &mut Vec<Guard>,
    scan: &mut BodyScan,
) {
    let mut cursor = node.walk();
    let mut subject = Guard::default();
    for s in node
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "when_subject")
    {
        subject.idents.extend(identifier_set(spec, s, src));
        subject.spans.push((s.start_byte(), s.end_byte()));
    }
    guards.push(subject);
    let entries = node
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "when_entry");
    for (arm, entry) in entries.enumerate() {
        let mut inner = entry.walk();
        let conditions: Vec<Node> = entry
            .children_by_field_name("condition", &mut inner)
            .collect();
        let mut g = Guard {
            branch: Some((node.id(), arm)),
            ..Guard::default()
        };
        for c in &conditions {
            g.idents.extend(identifier_set(spec, *c, src));
            g.spans.push((c.start_byte(), c.end_byte()));
        }
        guards.push(g);
        for child in entry
            .named_children(&mut inner)
            .filter(|c| !conditions.iter().any(|k| k.id() == c.id()))
        {
            spec.scan_statements(child, src, guards, scan);
        }
        guards.pop();
    }
    guards.pop();
}

/// A jump buried inside a statement that is otherwise recorded whole (`val v = y ?: continue`).
fn note_exits(node: Node, src: &[u8], scan: &mut BodyScan) {
    walk_preorder(node, &mut |n| {
        match n.kind() {
            "lambda_literal" | "anonymous_function" | "object_literal" => {
                return false;
            }
            "return_expression" | "throw_expression" => scan.has_early_exit = true,
            "identifier" | "labeled_expression" if is_loop_jump(n, src) => {
                scan.has_early_exit = true;
            }
            _ => {}
        }
        true
    });
}

/// `x++`, `--x` (but not unary minus or `!x`).
fn is_update(node: Node, src: &[u8]) -> bool {
    let text = node.utf8_text(src).unwrap_or("").trim();
    text.starts_with("++") || text.starts_with("--") || text.ends_with("++") || text.ends_with("--")
}

/// `x` or `x[k]` (with `x` a plain identifier) → `(x, identifiers in the index key)`.
fn accumulator_target(
    spec: &KotlinSplitLoop,
    target: Node,
    src: &[u8],
) -> Option<(String, BTreeSet<String>)> {
    let text = |n: Node| n.utf8_text(src).unwrap_or("").to_string();
    match target.kind() {
        "identifier" => Some((text(target), BTreeSet::new())),
        "index_expression" => {
            let base = target.named_child(0)?;
            if base.kind() != "identifier" {
                return None;
            }
            let mut cursor = target.walk();
            let deps = target
                .named_children(&mut cursor)
                .skip(1)
                .flat_map(|k| identifier_set(spec, k, src))
                .collect();
            Some((text(base), deps))
        }
        _ => None,
    }
}

fn record_local(spec: &KotlinSplitLoop, node: Node, src: &[u8], scan: &mut BodyScan) {
    let mut cursor = node.walk();
    let (mut bound, mut defs) = (BTreeSet::new(), BTreeSet::new());
    for child in node.named_children(&mut cursor) {
        match child.kind() {
            "variable_declaration" => bound.extend(declared_name(child, src)),
            "multi_variable_declaration" => {
                let mut inner = child.walk();
                for decl in child.named_children(&mut inner) {
                    bound.extend(declared_name(decl, src));
                }
            }
            "modifiers" => {}
            _ => defs.extend(identifier_set(spec, child, src)),
        }
    }
    record_local_binding(scan, node, bound, defs);
}

fn declared_name(decl: Node, src: &[u8]) -> Option<String> {
    let name = decl.named_child(0).filter(|n| n.kind() == "identifier")?;
    Some(name.utf8_text(src).unwrap_or("").to_string())
}

fn record_assignment(
    spec: &KotlinSplitLoop,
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
        if matches!(right.kind(), "binary_expression" | "call_expression")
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
    spec: &KotlinSplitLoop,
    node: Node,
    src: &[u8],
    guards: &[Guard],
    scan: &mut BodyScan,
) {
    if let Some((name, deps)) = node
        .child_by_field_name("argument")
        .and_then(|target| accumulator_target(spec, target, src))
    {
        commit_update(scan, guards, node, name, deps, true);
    }
}

/// `x.add(e)` and friends on a plain identifier. Returns whether the call was recorded.
fn record_growing_call(
    spec: &KotlinSplitLoop,
    node: Node,
    src: &[u8],
    guards: &[Guard],
    scan: &mut BodyScan,
) -> bool {
    let mut cursor = node.walk();
    let mut kids = node.named_children(&mut cursor);
    let Some(callee) = kids.next().filter(|c| c.kind() == "navigation_expression") else {
        return false;
    };
    let (Some(object), Some(method), None) = (
        callee.named_child(0),
        callee.named_child(1),
        callee.named_child(2),
    ) else {
        return false;
    };
    if object.kind() != "identifier"
        || !GROWING_METHODS.contains(&method.utf8_text(src).unwrap_or(""))
    {
        return false;
    }
    let deps = kids
        .filter(|k| k.kind() == "value_arguments")
        .flat_map(|a| identifier_set(spec, a, src))
        .collect();
    let name = object.utf8_text(src).unwrap_or("").to_string();
    commit_update(scan, guards, node, name, deps, false);
    true
}

/// A literal or `UPPER_CASE` constant step (`x += 1`, `x += STEP`) is a tally that rides
/// along with the real job instead of being one.
fn is_constant_step(rhs: Node, src: &[u8]) -> bool {
    rhs.kind().ends_with("_literal")
        || rhs.kind() == "identifier" && is_constant_like(rhs.utf8_text(src).unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_kotlin_source;

    fn run(body: &str) -> Vec<Finding> {
        let src = format!("fun f(xs: List<Item>) {{\n{body}\n}}\n");
        check_kotlin_source(&SplitLoopKotlinChecker, &src).unwrap()
    }

    fn flagged(body: &str) -> bool {
        !run(body).is_empty()
    }

    #[test]
    fn flags_independent_compound_assign_and_add_in_for() {
        let out = run(
            "var total = 0\nval names = mutableListOf<String>()\nfor (it in xs) {\n  total += cost()\n  names.add(label())\n}",
        );
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(out[0].line, 4);
        assert!(
            out[0].message.starts_with("[split-loop-kotlin] "),
            "{:?}",
            out[0]
        );
        assert!(out[0].message.contains("(names, total)"), "{:?}", out[0]);
    }

    #[test]
    fn flags_in_while_do_while_and_single_statement_bodies() {
        assert!(flagged(
            "var a = 0\nval b = StringBuilder()\nwhile (pending()) {\n  a += g()\n  b.append(h())\n}"
        ));
        assert!(flagged(
            "var a = 0\nvar b = 0L\ndo {\n  a += g()\n  b += h()\n} while (pending())"
        ));
        assert!(flagged(
            "var a = 0\nvar b = 0L\nfor (x in xs) { a += g(); b += h() }"
        ));
    }

    #[test]
    fn flags_self_referential_plain_assignment_and_indexed_updates() {
        assert!(flagged(
            "var s = 0\nvar t = listOf<Int>()\nfor (x in xs) {\n  s = s + g()\n  t = t + h()\n}"
        ));
        assert!(flagged(
            "val a = IntArray(3)\nvar s = 0\nfor (x in xs) {\n  a[k()] += 1\n  s += g()\n}"
        ));
    }

    #[test]
    fn ignores_accumulators_fed_by_the_same_item() {
        assert!(!flagged(
            "var s = 0\nval t = mutableListOf<String>()\nfor (x in xs) {\n  s += x.price\n  t.add(x.name)\n}"
        ));
    }

    #[test]
    fn links_accumulators_over_destructured_loop_variables() {
        assert!(!flagged(
            "val ks = mutableListOf<String>()\nval vs = mutableListOf<Int>()\nfor ((k, v) in m) {\n  ks.add(k)\n  vs.add(v)\n}"
        ));
    }

    #[test]
    fn ignores_a_single_accumulator() {
        assert!(!flagged(
            "val t = mutableListOf<String>()\nfor (x in xs) {\n  t.add(g())\n}"
        ));
    }

    #[test]
    fn ignores_accumulators_that_feed_each_other() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += a\n}"
        ));
    }

    #[test]
    fn tally_counters_do_not_count() {
        assert!(!flagged(
            "var a = 0\nvar n = 0\nfor (x in xs) {\n  a += g()\n  n++\n}"
        ));
        assert!(!flagged(
            "var a = 0\nvar n = 0\nfor (x in xs) {\n  a += g()\n  n += 1\n}"
        ));
    }

    #[test]
    fn unary_minus_is_not_an_update() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += -h()\n}"
        ));
    }

    #[test]
    fn ignores_loops_with_early_exits() {
        for exit in [
            "break",
            "continue",
            "return",
            "throw E()",
            "return@f",
            "break@outer",
        ] {
            let body = format!(
                "var a = 0\nvar b = 0L\nouter@ for (x in xs) {{\n  a += g()\n  b += h()\n  if (done()) {exit}\n}}"
            );
            assert!(!flagged(&body), "{exit}");
        }
    }

    #[test]
    fn an_elvis_jump_inside_a_declaration_is_an_exit() {
        assert!(!flagged(
            "var a = 0\nvar b = 0L\nfor (x in xs) {\n  val q = x.y ?: continue\n  a += g(q)\n  b += h()\n}"
        ));
    }

    #[test]
    fn a_try_in_the_body_suppresses_the_finding() {
        assert!(!flagged(
            "var a = 0\nvar b = 0L\nfor (x in xs) {\n  try { a += g() } catch (e: Exception) { }\n  b += h()\n}"
        ));
    }

    #[test]
    fn partitions_by_if_else_and_when_are_one_group() {
        assert!(!flagged(
            "var ok = 0\nvar bad = 0\nfor (x in xs) {\n  if (check(x)) { ok += g() } else { bad += h() }\n}"
        ));
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  when (k()) { 1 -> a += g()\n else -> b += h() }\n}"
        ));
    }

    #[test]
    fn else_if_chain_arms_stay_exclusive() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  if (p(x)) { a += g() } else if (q(x)) { b += h() }\n}"
        ));
    }

    #[test]
    fn exclusive_arms_of_one_branch_are_one_group_even_without_shared_inputs() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nvar c = 0\nfor (x in xs) {\n  if (flag()) { a += g() } else if (other()) { b += h() } else { c += k() }\n}"
        ));
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  when (k()) { 1 -> a += g()\n else -> b += h() }\n}"
        ));
    }

    #[test]
    fn accumulators_fed_by_different_item_parts_are_one_group() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  val t = h()\n  a += x.p\n  b += t\n}"
        ));
    }

    #[test]
    fn follows_a_local_to_its_source() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  val t = a * 2\n  b += t\n}"
        ));
    }

    #[test]
    fn excludes_nested_loop_and_lambda_accumulators_from_the_outer_loop() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  for (y in xs) { b += h() }\n}"
        ));
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  xs.forEach { b += h() }\n}"
        ));
    }

    #[test]
    fn an_accumulator_read_elsewhere_in_the_body_is_ambiguous() {
        assert!(!flagged(
            "var a = 0\nvar b = 0L\nfor (x in xs) {\n  a += g()\n  b += h()\n  log(a)\n}"
        ));
    }

    #[test]
    fn callee_and_member_names_do_not_count_as_variables() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g().b\n  b += h().a\n}"
        ));
    }

    #[test]
    fn skips_generated_files() {
        let src = "// Code generated by tool. DO NOT EDIT.\nfun f() { var a = 0; var b = 0; while (true) { a += g(); b += h() } }\n";
        assert!(
            check_kotlin_source(&SplitLoopKotlinChecker, src)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn deeply_nested_input_is_skipped_without_overflowing_the_stack() {
        let deep = format!("{}1{}", "(".repeat(2000), ")".repeat(2000));
        let src = format!(
            "fun f() {{ var a = 0; var b = 0; while (true) {{ a += g(); b += h() }}; val z = {deep} }}\n"
        );
        assert!(
            check_kotlin_source(&SplitLoopKotlinChecker, &src)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_bare_template_read_of_an_accumulator_is_ambiguous() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += h()\n  println(\"v $a\")\n}"
        ));
    }

    #[test]
    fn a_braced_template_read_of_an_accumulator_is_ambiguous() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += h()\n  println(\"v ${a}\")\n}"
        ));
    }

    #[test]
    fn an_escaped_or_unrelated_template_dollar_is_not_a_read() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += h()\n  println(\"cost \\$a $1 $ ${x}\")\n}"
        ));
    }

    #[test]
    fn anonymous_objects_are_not_scanned() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  register(object : Runnable { override fun run() { b += h() } })\n}"
        ));
    }

    #[test]
    fn local_classes_are_not_scanned() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  class L { fun m() { b += h() } }\n}"
        ));
    }

    #[test]
    fn anonymous_object_initializers_are_not_scanned() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  register(object : Runnable { init { b += h() } })\n}"
        ));
    }

    #[test]
    fn a_return_label_spelled_like_an_accumulator_is_not_a_read() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += xs.map { return@a h() }\n}"
        ));
    }

    #[test]
    fn a_value_returned_from_a_lambda_is_a_read() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += xs.map { return@map a }\n}"
        ));
    }

    #[test]
    fn local_functions_are_not_scanned() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  fun m() { b += h() }\n}"
        ));
    }

    #[test]
    fn safe_call_member_names_do_not_count() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()?.b\n  b += h()?.a\n}"
        ));
    }

    #[test]
    fn infix_function_names_do_not_count() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += h() a k()\n}"
        ));
    }

    #[test]
    fn named_arguments_do_not_count() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += h(a = 1)\n}"
        ));
    }

    #[test]
    fn an_accumulators_own_prefix_increment_is_a_recorded_tally() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += h()\n  ++a\n}"
        ));
    }

    #[test]
    fn an_accumulators_own_prefix_decrement_is_a_recorded_tally() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += h()\n  --a\n}"
        ));
    }

    #[test]
    fn an_accumulators_own_postfix_increment_is_a_recorded_tally() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += h()\n  a++\n}"
        ));
    }

    #[test]
    fn an_accumulators_own_postfix_decrement_is_a_recorded_tally() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  b += h()\n  a--\n}"
        ));
    }

    #[test]
    fn a_when_subject_steers_the_accumulators_it_guards() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  when (x.kind) { 1 -> a += g() else -> log() }\n  b += x.size\n}"
        ));
    }

    #[test]
    fn labeled_continue_and_break_are_exits() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nouter@ for (x in xs) {\n  a += g()\n  b += h()\n  if (c()) continue@outer\n}"
        ));
    }

    #[test]
    fn labeled_break_is_an_exit() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nouter@ for (x in xs) {\n  a += g()\n  b += h()\n  if (c()) break@outer\n}"
        ));
    }

    #[test]
    fn flags_labeled_loops() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nouter@ for (x in xs) {\n  a += g()\n  b += h()\n}"
        ));
    }

    #[test]
    fn flags_labeled_do_while_loops() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nlbl@ do {\n  a += g()\n  b += h()\n} while (c())"
        ));
    }

    #[test]
    fn annotations_on_a_local_are_not_its_source() {
        assert!(flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  @Ann(a) val t = h()\n  b += t\n}"
        ));
    }

    #[test]
    fn a_self_referential_call_assignment_is_an_update() {
        assert!(flagged(
            "var s = 0\nval t = mutableListOf<Int>()\nfor (x in xs) {\n  s = maxOf(s, g())\n  t.add(h())\n}"
        ));
    }

    #[test]
    fn a_jump_in_a_plain_assignment_is_an_exit() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nvar v = 0\nfor (x in xs) {\n  a += g()\n  b += h()\n  v = y() ?: continue\n}"
        ));
    }

    #[test]
    fn a_jump_in_a_growing_call_is_an_exit() {
        assert!(!flagged(
            "var a = 0\nval b = mutableListOf<Int>()\nfor (x in xs) {\n  a += g()\n  b.add(h() ?: continue)\n}"
        ));
    }

    #[test]
    fn map_put_is_a_growing_call() {
        assert!(flagged(
            "var a = 0\nval m = mutableMapOf<String, Int>()\nfor (x in xs) {\n  a += g()\n  m.put(k(), h())\n}"
        ));
    }

    #[test]
    fn an_upper_case_constant_step_is_a_tally() {
        assert!(!flagged(
            "var a = 0\nvar n = 0\nfor (x in xs) {\n  a += g()\n  n += STEP\n}"
        ));
    }

    #[test]
    fn destructured_locals_follow_their_source() {
        assert!(!flagged(
            "var a = 0\nvar b = 0\nfor (x in xs) {\n  a += g()\n  val (u, w) = Pair(a, 1)\n  b += u\n}"
        ));
    }
}
