//! `split-loop-python`: the Python grammar's loop, assignment and branch shapes for the shared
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

const CHECK_NAME: &str = "split-loop-python";

/// Methods that grow a collection in place: the Python spelling of `x = append(x, ..)`.
const GROWING_METHODS: &[&str] = &[
    "append",
    "appendleft",
    "extend",
    "extendleft",
    "add",
    "update",
];

pub struct SplitLoopPythonChecker;

impl Checker for SplitLoopPythonChecker {
    fn name(&self) -> &str {
        CHECK_NAME
    }

    fn description(&self) -> &str {
        "flags a Python loop that advances independent accumulators in one body — Fowler's Split Loop"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Python)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.py"]
    }

    fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if is_generated(ctx.source) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("split-loop-python requires a parsed tree")?;
        if exceeds_depth(tree.root_node(), MAX_TREE_DEPTH) {
            return Ok(Vec::new());
        }
        let mut findings = Vec::new();
        core::visit(
            &PythonSplitLoop,
            tree.root_node(),
            ctx.source.as_bytes(),
            &mut findings,
        );
        Ok(findings)
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(SplitLoopPythonChecker)])
}

struct PythonSplitLoop;

impl SplitLoopSpec for PythonSplitLoop {
    fn name(&self) -> &'static str {
        CHECK_NAME
    }

    fn is_loop(&self, node: Node) -> bool {
        matches!(node.kind(), "for_statement" | "while_statement")
    }

    /// `obj.field` and `f(key=v)` names are not variables; counting them would link or
    /// suppress an accumulator that merely shares a spelling.
    fn is_identifier(&self, node: Node) -> bool {
        if node.kind() != "identifier" {
            return false;
        }
        let Some(parent) = node.parent() else {
            return true;
        };
        let is_name_of =
            |field| parent.child_by_field_name(field).map(|c| c.id()) == Some(node.id());
        !(parent.kind() == "attribute" && is_name_of("attribute")
            || parent.kind() == "keyword_argument" && is_name_of("name"))
    }

    /// As in Rust: `keys.append(k); values.append(v)` over `(k, v)` are projections of one item.
    fn links_all_item_fed(&self) -> bool {
        true
    }

    fn header_variables(&self, loop_node: Node, src: &[u8]) -> BTreeSet<String> {
        // `for` binds its target; `while cond` lets the condition steer the whole body.
        let field = if loop_node.kind() == "for_statement" {
            "left"
        } else {
            "condition"
        };
        loop_node
            .child_by_field_name(field)
            .map(|n| identifier_set(self, n, src))
            .unwrap_or_default()
    }

    fn scan_statements(
        &self,
        node: Node,
        src: &[u8],
        guards: &mut Vec<Guard>,
        scan: &mut BodyScan,
    ) {
        match node.kind() {
            "for_statement"
            | "while_statement"
            | "function_definition"
            | "class_definition"
            | "lambda"
            | "decorated_definition" => return,
            // A `try` makes the body's exception flow part of every accumulator's behaviour.
            "break_statement" | "continue_statement" | "return_statement" | "raise_statement"
            | "yield" | "try_statement" => {
                scan.has_early_exit = true;
                return;
            }
            "augmented_assignment" => {
                note_exits(node, scan);
                record_augmented(self, node, src, guards, scan);
                return;
            }
            "assignment" => {
                note_exits(node, scan);
                record_assignment(self, node, src, guards, scan);
                return;
            }
            "call" => {
                note_exits(node, scan);
                if record_growing_call(self, node, src, guards, scan) {
                    return;
                }
            }
            "if_statement" | "elif_clause" => {
                scan_guarded(self, node, &["condition"], src, guards, scan);
                return;
            }
            "match_statement" => {
                scan_match(self, node, src, guards, scan);
                return;
            }
            _ => {}
        }
        scan_children(self, node, src, guards, scan);
    }

    /// The consequence is arm 0; every `elif`/`else` clause is its own arm, so they stay
    /// exclusive with the consequence and with each other.
    fn arm_index(&self, parent: Node, child: Node, index: usize) -> Option<usize> {
        if !matches!(parent.kind(), "if_statement" | "elif_clause") {
            return None;
        }
        match child.kind() {
            "elif_clause" | "else_clause" => Some(index),
            _ if parent.child_by_field_name("consequence").map(|c| c.id()) == Some(child.id()) => {
                Some(0)
            }
            _ => None,
        }
    }
}

/// Each `case_clause` is its own branch guarded by its pattern.
fn scan_match(
    spec: &PythonSplitLoop,
    node: Node,
    src: &[u8],
    guards: &mut Vec<Guard>,
    scan: &mut BodyScan,
) {
    let mut guard = Guard::default();
    if let Some(s) = node.child_by_field_name("subject") {
        guard.idents.extend(identifier_set(spec, s, src));
        guard.spans.push((s.start_byte(), s.end_byte()));
    }
    guards.push(guard);
    let mut cursor = node.walk();
    let mut arm = 0usize;
    for child in node.children(&mut cursor) {
        if child.kind() == "block" {
            let mut inner = child.walk();
            for case in child
                .children(&mut inner)
                .filter(|c| c.kind() == "case_clause")
            {
                scan_case(spec, node, case, arm, src, guards, scan);
                arm += 1;
            }
        } else {
            guards.push(Guard::default());
            spec.scan_statements(child, src, guards, scan);
            guards.pop();
        }
    }
    guards.pop();
}

fn scan_case(
    spec: &PythonSplitLoop,
    match_node: Node,
    case: Node,
    arm: usize,
    src: &[u8],
    guards: &mut Vec<Guard>,
    scan: &mut BodyScan,
) {
    let mut g = Guard {
        branch: Some((match_node.id(), arm)),
        ..Guard::default()
    };
    let mut cursor = case.walk();
    for part in case.children(&mut cursor) {
        if part.is_named() && part.kind() != "block" {
            g.idents.extend(identifier_set(spec, part, src));
            g.spans.push((part.start_byte(), part.end_byte()));
        }
    }
    guards.push(g);
    if let Some(body) = case.child_by_field_name("consequence") {
        spec.scan_statements(body, src, guards, scan);
    }
    guards.pop();
}

/// A `raise`/`return`/`yield` buried inside a statement that is otherwise recorded whole.
fn note_exits(node: Node, scan: &mut BodyScan) {
    walk_preorder(node, &mut |n| {
        match n.kind() {
            "lambda" => return false,
            "raise_statement" | "return_statement" | "yield" => scan.has_early_exit = true,
            _ => {}
        }
        true
    });
}

/// `x` or `x[k]` (with `x` a plain identifier) → `(x, identifiers in the index key)`.
fn accumulator_target(
    spec: &PythonSplitLoop,
    target: Node,
    src: &[u8],
) -> Option<(String, BTreeSet<String>)> {
    let text = |n: Node| n.utf8_text(src).unwrap_or("").to_string();
    match target.kind() {
        "identifier" => Some((text(target), BTreeSet::new())),
        "subscript" => {
            let base = target.child_by_field_name("value")?;
            if base.kind() != "identifier" {
                return None;
            }
            let deps = target
                .child_by_field_name("subscript")
                .map(|k| identifier_set(spec, k, src))
                .unwrap_or_default();
            Some((text(base), deps))
        }
        _ => None,
    }
}

/// `x += e`: a constant step (`x += 1`, `x += STEP`) is a tally that rides along with the
/// real job instead of being one.
fn record_augmented(
    spec: &PythonSplitLoop,
    node: Node,
    src: &[u8],
    guards: &[Guard],
    scan: &mut BodyScan,
) {
    let (Some(lhs), Some(rhs)) = (
        node.child_by_field_name("left"),
        node.child_by_field_name("right"),
    ) else {
        return;
    };
    let Some((name, mut deps)) = accumulator_target(spec, lhs, src) else {
        return;
    };
    let rhs_idents = identifier_set(spec, rhs, src);
    let counter = rhs_idents.iter().all(|i| is_constant_like(i));
    deps.extend(rhs_idents);
    commit_update(scan, guards, node, name, deps, counter);
}

fn record_assignment(
    spec: &PythonSplitLoop,
    node: Node,
    src: &[u8],
    guards: &[Guard],
    scan: &mut BodyScan,
) {
    let (Some(lhs), Some(rhs)) = (
        node.child_by_field_name("left"),
        node.child_by_field_name("right"),
    ) else {
        return;
    };
    if contains_lambda(rhs) {
        // A captured accumulator is read at an unknown time: leave it unaccounted.
        return;
    }
    let rhs_idents = identifier_set(spec, rhs, src);
    if lhs.kind() != "identifier" {
        // Destructuring (`a, b = b, a + b`) binds per-iteration values; subscript and
        // attribute stores build collections or objects, which backtests showed are not jobs.
        if matches!(
            lhs.kind(),
            "pattern_list" | "tuple_pattern" | "list_pattern"
        ) {
            record_local_binding(scan, node, identifier_set(spec, lhs, src), rhs_idents);
        }
        return;
    }
    let name = lhs.utf8_text(src).unwrap_or("").to_string();
    // Only `x = x <op> e` accumulates; other plain assignments derive or move state.
    if rhs.kind() == "binary_operator" && rhs_idents.contains(&name) {
        commit_update(scan, guards, node, name, rhs_idents, false);
    } else {
        // No declaration form in Python: a plain `r = f()` is the per-iteration local.
        record_local_binding(scan, node, BTreeSet::from([name]), rhs_idents);
    }
}

fn contains_lambda(node: Node) -> bool {
    let mut found = false;
    walk_preorder(node, &mut |n| {
        found |= n.kind() == "lambda";
        !found
    });
    found
}

/// `x.append(e)` and friends on a plain identifier. Returns whether the call was recorded.
fn record_growing_call(
    spec: &PythonSplitLoop,
    node: Node,
    src: &[u8],
    guards: &[Guard],
    scan: &mut BodyScan,
) -> bool {
    let Some(func) = node.child_by_field_name("function") else {
        return false;
    };
    let (Some(object), Some(method)) = (
        func.child_by_field_name("object"),
        func.child_by_field_name("attribute"),
    ) else {
        return false;
    };
    let method = method.utf8_text(src).unwrap_or("");
    if func.kind() != "attribute"
        || object.kind() != "identifier"
        || !GROWING_METHODS.contains(&method)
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

/// `UPPER_CASE` names are module constants, not per-iteration input.
fn is_constant_like(ident: &str) -> bool {
    ident.chars().any(|c| c.is_ascii_uppercase())
        && ident
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_python_source;

    fn run(src: &str) -> Vec<Finding> {
        check_python_source(&SplitLoopPythonChecker, src).unwrap()
    }

    fn flagged(src: &str) -> bool {
        !run(src).is_empty()
    }

    #[test]
    fn flags_independent_augmented_and_append_in_for() {
        let out = run(
            "def f(items):\n    total = 0\n    names = []\n    for it in items:\n        total += cost()\n        names.append(label())\n    return total, names\n",
        );
        assert_eq!(out.len(), 1, "{out:?}");
        assert_eq!(out[0].line, 4);
        assert!(out[0].message.contains("(names, total)"), "{:?}", out[0]);
    }

    #[test]
    fn flags_two_independent_accumulators_in_while() {
        assert!(flagged(
            "def f():\n    a = 0\n    b = []\n    while pending():\n        a += step()\n        b.append(read())\n    return a, b\n"
        ));
    }

    #[test]
    fn flags_self_referential_plain_assignment_as_accumulator() {
        assert!(flagged(
            "def f(xs):\n    s = 0\n    t = []\n    for x in xs:\n        s = s + g()\n        t.append(h())\n    return s, t\n"
        ));
    }

    #[test]
    fn ignores_accumulators_fed_by_the_same_item() {
        assert!(!flagged(
            "def f(xs):\n    s = 0\n    t = []\n    for x in xs:\n        s += x.price\n        t.append(x.name)\n    return s, t\n"
        ));
    }

    #[test]
    fn links_item_fed_accumulators_over_tuple_targets() {
        assert!(!flagged(
            "def f(d):\n    ks = []\n    vs = []\n    for k, v in d.items():\n        ks.append(k)\n        vs.append(v)\n    return ks, vs\n"
        ));
    }

    #[test]
    fn ignores_a_single_accumulator() {
        assert!(!flagged(
            "def f(xs):\n    t = []\n    for x in xs:\n        t.append(g())\n    return t\n"
        ));
    }

    #[test]
    fn ignores_accumulators_that_feed_each_other() {
        assert!(!flagged(
            "def f():\n    a = 0\n    b = 0\n    for _ in range(3):\n        a += g()\n        b += a\n    return a, b\n"
        ));
    }

    #[test]
    fn ignores_loops_with_early_exits() {
        for exit in ["break", "continue", "raise ValueError()", "return 1"] {
            let src = format!(
                "def f():\n    a = 0\n    b = []\n    for _ in range(3):\n        a += g()\n        b.append(h())\n        if done():\n            {exit}\n"
            );
            assert!(!flagged(&src), "{exit}");
        }
    }

    #[test]
    fn ignores_a_yield_in_the_body() {
        assert!(!flagged(
            "def f():\n    a = 0\n    b = []\n    for _ in range(3):\n        a += g()\n        b.append(h())\n        yield 1\n"
        ));
    }

    #[test]
    fn ignores_a_yield_buried_in_an_assignment() {
        assert!(!flagged(
            "def f():\n    a = 0\n    b = []\n    for _ in range(3):\n        a += g()\n        b.append(h())\n        got = yield 1\n"
        ));
    }

    #[test]
    fn ignores_an_accumulator_read_outside_its_update() {
        assert!(!flagged(
            "def f():\n    a = 0\n    b = []\n    for _ in range(3):\n        a += g()\n        b.append(h())\n        log(a)\n"
        ));
    }

    #[test]
    fn ignores_tally_only_counters() {
        assert!(!flagged(
            "def f():\n    n = 0\n    t = []\n    for _ in range(3):\n        n += 1\n        t.append(g())\n    return n, t\n"
        ));
        assert!(!flagged(
            "STEP = 2\ndef f():\n    n = 0\n    t = []\n    for _ in range(3):\n        n += STEP\n        t.append(g())\n    return n, t\n"
        ));
    }

    #[test]
    fn ignores_exclusive_branches_of_one_conditional() {
        assert!(!flagged(
            "def f(xs):\n    good = []\n    bad = []\n    for x in xs:\n        if ok(x):\n            good.append(g())\n        else:\n            bad.append(h())\n"
        ));
        assert!(!flagged(
            "def f(xs):\n    a = []\n    b = []\n    c = []\n    for x in xs:\n        if p(x):\n            a.append(g())\n        elif q(x):\n            b.append(g())\n        else:\n            c.append(g())\n"
        ));
    }

    #[test]
    fn keeps_elif_and_else_arms_exclusive_when_the_first_arm_updates_nothing() {
        assert!(!flagged(
            "def f(xs):\n    a = []\n    b = []\n    for x in xs:\n        if p():\n            log()\n        elif q():\n            a.append(g())\n        else:\n            b.append(h())\n"
        ));
    }

    #[test]
    fn links_accumulators_updated_under_the_same_guard() {
        assert!(!flagged(
            "def f(xs):\n    a = []\n    b = []\n    for x in xs:\n        if ready():\n            a.append(g())\n            b.append(h())\n"
        ));
    }

    #[test]
    fn flags_accumulators_under_different_unrelated_guards() {
        assert!(flagged(
            "def f(xs):\n    a = []\n    b = []\n    for x in xs:\n        if p():\n            a.append(g())\n        if q():\n            b.append(h())\n"
        ));
    }

    #[test]
    fn treats_match_arms_as_exclusive() {
        assert!(!flagged(
            "def f(xs, mode):\n    a = []\n    b = []\n    for _ in xs:\n        match mode:\n            case 1:\n                a.append(g())\n            case 2:\n                b.append(h())\n"
        ));
    }

    #[test]
    fn attribute_names_do_not_count_as_variables() {
        // `obj.total` must not make `total` look read inside the loop.
        assert!(flagged(
            "def f(objs):\n    total = 0\n    names = []\n    for o in objs:\n        total += cost()\n        names.append(o.total)\n"
        ));
    }

    #[test]
    fn keyword_argument_names_do_not_count_as_variables() {
        assert!(flagged(
            "def f():\n    total = 0\n    names = []\n    for _ in range(3):\n        total += cost()\n        names.append(make(total=1))\n"
        ));
    }

    #[test]
    fn ignores_nested_loops_but_still_checks_them_on_their_own() {
        let src = "def f(xs):\n    a = 0\n    for x in xs:\n        a += 1\n        for y in x:\n            a += y\n";
        assert!(!flagged(src));
        let inner = run(
            "def f(xs):\n    for x in xs:\n        a = 0\n        b = []\n        for y in x:\n            a += g()\n            b.append(h())\n",
        );
        assert_eq!(inner.len(), 1);
        assert_eq!(inner[0].line, 5);
    }

    #[test]
    fn ignores_accumulators_inside_closures() {
        assert!(!flagged(
            "def f(xs):\n    a = []\n    b = []\n    for x in xs:\n        h = lambda: a.append(1)\n        a.append(g())\n        b.append(1)\n"
        ));
    }

    #[test]
    fn ignores_collection_stores_that_build_dicts() {
        assert!(!flagged(
            "def f(xs):\n    m = {}\n    n = {}\n    for x in xs:\n        m[g()] = 1\n        n[h()] = 2\n"
        ));
    }

    fn two_jobs(body: &str) -> String {
        format!("def f(xs):\n    a = 0\n    b = []\n    for x in xs:\n{body}")
    }

    #[test]
    fn links_accumulators_fed_by_the_same_plain_local() {
        assert!(!flagged(
            "def f():\n    total = 0\n    names = []\n    while pending():\n        r = fetch()\n        total += r.size\n        names.append(r.name)\n"
        ));
        assert!(!flagged(
            "def f():\n    total = 0\n    names = []\n    for _ in range(3):\n        r = fetch()\n        total += r\n        names.append(r)\n"
        ));
    }

    #[test]
    fn plain_local_does_not_link_accumulators_fed_by_other_values() {
        assert!(flagged(
            "def f():\n    total = 0\n    names = []\n    for _ in range(3):\n        r = fetch()\n        total += cost()\n        names.append(label())\n"
        ));
    }

    #[test]
    fn ignores_try_except_in_the_body() {
        assert!(!flagged(
            "def f(xs):\n    a = 0\n    b = []\n    for x in xs:\n        try:\n            a += g()\n        except E:\n            b.append(h())\n"
        ));
        assert!(!flagged(
            "def f(xs):\n    a = 0\n    b = []\n    for x in xs:\n        a += g()\n        try:\n            b.append(h())\n        finally:\n            done()\n"
        ));
    }

    #[test]
    fn flags_every_growing_method() {
        for m in [
            "append",
            "appendleft",
            "extend",
            "extendleft",
            "add",
            "update",
        ] {
            assert!(
                flagged(&two_jobs(&format!(
                    "        a += g()\n        b.{m}(h())\n"
                ))),
                "{m}"
            );
        }
    }

    #[test]
    fn ignores_methods_that_do_not_grow_a_collection() {
        assert!(!flagged(&two_jobs(
            "        out.write(g())\n        log.write(h())\n"
        )));
    }

    #[test]
    fn ignores_growing_calls_on_non_identifier_receivers() {
        assert!(!flagged(&two_jobs(
            "        self.a.append(g())\n        self.b.append(h())\n"
        )));
        assert!(!flagged(&two_jobs(
            "        m[0].append(g())\n        m[1].append(h())\n"
        )));
    }

    #[test]
    fn flags_augmented_subscript_accumulators() {
        assert!(flagged(&two_jobs(
            "        a += g()\n        m[k] += h()\n"
        )));
    }

    #[test]
    fn ignores_a_function_call_reassignment_that_is_not_an_accumulation() {
        assert!(!flagged(&two_jobs(
            "        a = step(a)\n        b.append(h())\n"
        )));
    }

    #[test]
    fn constant_steps_are_tallies_only_for_all_caps_names() {
        for step in ["STEP2", "MAX_STEP", "_STEP"] {
            let src = format!(
                "{step} = 2\n{}",
                two_jobs(&format!("        a += {step}\n        b.append(h())\n"))
            );
            assert!(!flagged(&src), "{step}");
        }
        for step in ["__", "_x", "Step"] {
            let src = format!(
                "{step} = 2\n{}",
                two_jobs(&format!("        a += {step}\n        b.append(h())\n"))
            );
            assert!(flagged(&src), "{step}");
        }
    }

    #[test]
    fn links_accumulators_over_destructured_locals() {
        for lhs in ["r, q", "(r, q)", "[r, q]"] {
            let src = format!(
                "def f():\n    a = 0\n    b = []\n    for _ in range(3):\n        {lhs} = fetch()\n        a += r\n        b.append(q)\n"
            );
            assert!(!flagged(&src), "{lhs}");
        }
    }

    #[test]
    fn while_condition_variables_link_accumulators() {
        assert!(!flagged(
            "def f(n):\n    a = 0\n    b = []\n    i = 0\n    while i < n:\n        a += i\n        b.append(i)\n"
        ));
    }

    #[test]
    fn ignores_updates_inside_decorators_and_class_bodies() {
        assert!(!flagged(&two_jobs(
            "        a += g()\n        @b.append(1)\n        def h():\n            pass\n"
        )));
        assert!(!flagged(&two_jobs(
            "        a += g()\n        class K:\n            b.append(1)\n"
        )));
    }

    #[test]
    fn a_yield_inside_a_lambda_is_not_a_body_exit() {
        assert!(flagged(&two_jobs(
            "        a += g()\n        b.append(h())\n        cb = lambda: (yield 1)\n"
        )));
    }

    #[test]
    fn match_subject_and_case_guard_variables_link_accumulators() {
        assert!(!flagged(
            "def f(xs, m1, m2):\n    a = []\n    b = []\n    for k in xs:\n        match k:\n            case _:\n                a.append(g())\n        match k:\n            case _:\n                b.append(h())\n"
        ));
        assert!(!flagged(
            "def f(xs, m1, m2):\n    a = []\n    b = []\n    for k in xs:\n        match m1:\n            case _ if k:\n                a.append(g())\n        match m2:\n            case _ if k:\n                b.append(h())\n"
        ));
    }

    #[test]
    fn skips_generated_files() {
        assert!(!flagged(
            "# Code generated by tool. DO NOT EDIT.\ndef f():\n    a = 0\n    b = []\n    for _ in range(3):\n        a += g()\n        b.append(h())\n"
        ));
    }
}
