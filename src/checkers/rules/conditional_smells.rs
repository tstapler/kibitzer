//! Go conditional-logic smells for `SyntaxRulesChecker`: `remove-control-flag` and
//! `consolidate-conditional` (`decompose-conditional` is cross-grammar and lives beside
//! `extract-variable` in `walk_dense_expressions`). See `docs/syntax-rules.md`.

use super::*;
use crate::tree_walk::{ancestor_where, any_descendant};

/// Fewest consecutive same-value `if`-returns that count as a consolidatable run.
const CONSOLIDATE_CONDITIONAL_MIN_RUN: usize = 2;

mod specs;
pub(super) use specs::spec_for;

/// The parts of an `if` the `consolidate-conditional` run detection reads: its condition and
/// then-branch, `None` when it has an `else` branch or an init statement.
pub(super) type IfParts<'t> = (Node<'t>, Node<'t>);

/// Per-language node kinds and shape adapters for the two conditional smells. Declaration
/// shapes, member-name positions and `if` layouts differ per grammar, so those are plain
/// functions (ADR-001 point 6); everything else is data.
pub(super) struct ConditionalSmellsSpec {
    pub identifier_kind: &'static str,
    /// Node kinds that read a local by name without being an `identifier` (JS `{ done }`).
    pub read_identifier_kinds: &'static [&'static str],
    /// Kotlin lexes `"$name"` as a `$` text node then a text node starting with the name.
    pub template_text_kind: Option<&'static str>,
    pub bool_literal_kinds: &'static [&'static str],
    /// Kotlin parses `true`/`false` and `break`/`continue` as plain identifiers; when non-empty
    /// a literal must also have one of these texts.
    pub bool_literal_texts: &'static [&'static str],
    pub closure_kinds: &'static [&'static str],
    pub loop_kinds: &'static [&'static str],
    pub assignment_kind: &'static str,
    /// Go wraps assignment targets in an `expression_list`; other grammars assign to the identifier.
    pub target_list_kind: Option<&'static str>,
    /// The statement node wrapping an assignment (`expression_statement`), if the grammar has one.
    pub expression_statement_kind: Option<&'static str>,
    pub statement_list_kinds: &'static [&'static str],
    pub iteration_exit_kinds: &'static [&'static str],
    pub iteration_exit_texts: &'static [&'static str],
    pub nested_breakable_kinds: &'static [&'static str],
    /// Python has no declaration syntax: the first bool assignment of a name declares it.
    pub first_assignment_declares: bool,
    pub bool_decl: for<'t> fn(Node<'t>, &ConditionalSmellsSpec, &[u8]) -> Option<Node<'t>>,
    pub loop_condition: fn(Node) -> Option<Node>,
    /// True for an identifier that names a member (`obj.done`), not the local of that name.
    pub is_member_name: fn(Node) -> bool,
    pub if_parts: fn(Node) -> Option<IfParts>,
}

pub(super) const GO_SPEC: ConditionalSmellsSpec = ConditionalSmellsSpec {
    identifier_kind: "identifier",
    read_identifier_kinds: &[],
    template_text_kind: None,
    bool_literal_kinds: &["true", "false"],
    bool_literal_texts: &[],
    closure_kinds: &["func_literal"],
    // Go has one loop node, so `loop_kinds` and the loop entry of `nested_breakable_kinds` agree.
    loop_kinds: &["for_statement"],
    assignment_kind: "assignment_statement",
    target_list_kind: Some("expression_list"),
    expression_statement_kind: None,
    statement_list_kinds: &["block", "statement_list"],
    iteration_exit_kinds: &["break_statement", "continue_statement"],
    iteration_exit_texts: &[],
    nested_breakable_kinds: &[
        "expression_switch_statement",
        "type_switch_statement",
        "select_statement",
        "for_statement",
    ],
    first_assignment_declares: false,
    bool_decl: go_bool_decl,
    loop_condition: go_loop_condition,
    is_member_name: never_member_name,
    if_parts: field_if_parts_with_init_check,
};

pub(super) fn walk_conditional_smells(
    node: Node,
    cfg: &LangRuleConfig,
    spec: &ConditionalSmellsSpec,
    src: &[u8],
    in_test_code: bool,
    findings: &mut Vec<Finding>,
) {
    if cfg.function_kinds.contains(&node.kind()) {
        check_control_flags(node, cfg, spec, src, findings);
    }
    if node.kind() == cfg.block_kind && !(cfg.precision_exemptions && in_test_code) {
        check_block_for_duplicate_returns(node, cfg, spec, src, findings);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_conditional_smells(child, cfg, spec, src, in_test_code, findings);
    }
}

// ---------------------------------------------------------------- remove-control-flag

fn check_control_flags(
    decl: Node,
    cfg: &LangRuleConfig,
    spec: &ConditionalSmellsSpec,
    src: &[u8],
    findings: &mut Vec<Finding>,
) {
    let Some(body) = (cfg.body_finder)(decl) else {
        return;
    };
    let mut decls = Vec::new();
    collect_bool_decls(body, cfg, spec, src, decl, &mut decls);
    if spec.first_assignment_declares {
        keep_first_per_name(&mut decls);
    }
    if decls.is_empty() {
        return;
    }
    // One pass over the body: per-name declaration counts and identifier occurrences, so the
    // cost stays linear in the function size however many bool locals it declares.
    let mut decl_counts: HashMap<&str, usize> = HashMap::new();
    for (name, _) in &decls {
        *decl_counts.entry(name.as_str()).or_default() += 1;
    }
    let mut occurrences: HashMap<&str, Vec<Node>> = HashMap::new();
    collect_identifier_occurrences(body, spec, src, &decl_counts, &mut occurrences);
    for (name, ident) in &decls {
        let occ = occurrences
            .get(name.as_str())
            .map_or(&[][..], Vec::as_slice);
        if decl_counts[name.as_str()] == 1 && is_loop_exit_flag(occ, *ident, spec, src) {
            findings.push(Finding {
                line: ident.start_position().row + 1,
                message: format!(
                    "[remove-control-flag] boolean variable `{name}` is used only as a loop-exit flag — replace with a direct `break` or `return` (Fowler's Remove Control Flag: https://refactoring.com/catalog/removeControlFlag.html)"
                ),
            });
        }
    }
}

/// Every single-name bool local in `node`'s subtree, as the language's `bool_decl` shape
/// defines it. Yields the declared name's identifier node. A nested function's locals are
/// that function's own to report, so they are skipped here.
fn collect_bool_decls<'t>(
    node: Node<'t>,
    cfg: &LangRuleConfig,
    spec: &ConditionalSmellsSpec,
    src: &[u8],
    owner: Node<'t>,
    out: &mut Vec<(String, Node<'t>)>,
) {
    if let Some(ident) = (spec.bool_decl)(node, spec, src)
        && let Ok(name) = ident.utf8_text(src)
        && ancestor_where(ident, |n| cfg.function_kinds.contains(&n.kind()))
            .is_none_or(|f| f.id() == owner.id())
    {
        out.push((name.to_string(), ident));
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_bool_decls(child, cfg, spec, src, owner, out);
    }
}

fn keep_first_per_name(decls: &mut Vec<(String, Node)>) {
    let mut seen = std::collections::HashSet::new();
    decls.sort_by_key(|(_, n)| n.start_byte());
    decls.retain(|(name, _)| seen.insert(name.clone()));
}

fn go_bool_decl<'t>(node: Node<'t>, spec: &ConditionalSmellsSpec, src: &[u8]) -> Option<Node<'t>> {
    match node.kind() {
        "short_var_declaration" => {
            let ident = sole_named_child(node.child_by_field_name("left")?)?;
            let value = sole_named_child(node.child_by_field_name("right")?)?;
            (ident.kind() == spec.identifier_kind && is_bool_literal(value, spec, src))
                .then_some(ident)
        }
        "var_spec" => {
            if node
                .children_by_field_name("name", &mut node.walk())
                .count()
                != 1
            {
                return None;
            }
            let ident = node.child_by_field_name("name")?;
            let typed_bool = node
                .child_by_field_name("type")
                .is_some_and(|t| t.utf8_text(src) == Ok("bool"));
            let literal_init = node
                .child_by_field_name("value")
                .and_then(sole_named_child)
                .is_some_and(|v| is_bool_literal(v, spec, src));
            let untyped_or_bool = node.child_by_field_name("type").is_none() || typed_bool;
            (untyped_or_bool && (typed_bool || literal_init)).then_some(ident)
        }
        _ => None,
    }
}

fn sole_named_child(list: Node) -> Option<Node> {
    (list.named_child_count() == 1)
        .then(|| list.named_child(0))
        .flatten()
}

fn is_bool_literal(node: Node, spec: &ConditionalSmellsSpec, src: &[u8]) -> bool {
    spec.bool_literal_kinds.contains(&node.kind())
        && (spec.bool_literal_texts.is_empty()
            || node
                .utf8_text(src)
                .is_ok_and(|t| spec.bool_literal_texts.contains(&t)))
}

/// True when every write to `name` is a `= true|false` inside one loop and every read is
/// in that same loop's condition — so a direct `break`/`return` could replace the flag.
/// Occurrences inside a closure the declaration is not itself in disqualify the flag:
/// a captured flag (goroutine, deferred func) is not a plain loop exit.
fn is_loop_exit_flag(
    all_occurrences: &[Node],
    decl_ident: Node,
    spec: &ConditionalSmellsSpec,
    src: &[u8],
) -> bool {
    let occurrences: Vec<Node> = all_occurrences
        .iter()
        .copied()
        .filter(|o| o.id() != decl_ident.id())
        .collect();

    let home_closure = enclosing_closure(decl_ident, spec);
    if occurrences
        .iter()
        .any(|o| enclosing_closure(*o, spec) != home_closure)
    {
        return false;
    }

    let (writes, reads): (Vec<Node>, Vec<Node>) = occurrences
        .into_iter()
        .partition(|o| is_bool_literal_write(*o, spec, src));
    if writes.is_empty() || reads.is_empty() {
        return false;
    }

    let mut candidates = enclosing_loops_with_condition_containing(reads[0], spec);
    for read in &reads[1..] {
        let loops = enclosing_loops_with_condition_containing(*read, spec);
        candidates.retain(|c| loops.iter().any(|l| l.id() == c.id()));
    }
    // One written value only: a flag reset and re-set each iteration (`again = false` ...
    // `again = true`) is a repeat-until-stable idiom, not an early exit.
    let single_value = writes
        .iter()
        .filter_map(|w| literal_written(*w, spec, src))
        .collect::<std::collections::HashSet<_>>()
        .len()
        == 1;
    single_value
        && candidates.iter().any(|l| {
            decl_ident.end_byte() <= l.start_byte()
                && writes.iter().all(|w| {
                    contains(*l, *w)
                        && !inside_nested_breakable(*w, *l, spec)
                        && exits_iteration_after(*w, *l, spec, src)
                })
        })
}

/// The assignment node when `ident` is the sole target of one.
fn assignment_of<'t>(ident: Node<'t>, spec: &ConditionalSmellsSpec) -> Option<Node<'t>> {
    let mut target = ident.parent()?;
    if let Some(list_kind) = spec.target_list_kind {
        if target.kind() != list_kind || target.named_child_count() != 1 {
            return None;
        }
        target = target.parent()?;
        if target.child_by_field_name("left").map(|l| l.id()) != ident.parent().map(|p| p.id()) {
            return None;
        }
    } else if target.child_by_field_name("left").map(|l| l.id()) != Some(ident.id()) {
        return None;
    }
    (target.kind() == spec.assignment_kind).then_some(target)
}

fn literal_written<'a>(
    ident: Node,
    spec: &ConditionalSmellsSpec,
    src: &'a [u8],
) -> Option<&'a str> {
    assignment_of(ident, spec)?
        .child_by_field_name("right")
        .and_then(|r| match spec.target_list_kind {
            Some(_) => sole_named_child(r),
            None => Some(r),
        })?
        .utf8_text(src)
        .ok()
}

/// True when nothing runs after the flag write in its iteration except a `break`/`continue`
/// — otherwise a direct `break` would skip code the flag version still executes.
fn exits_iteration_after(
    write_ident: Node,
    loop_node: Node,
    spec: &ConditionalSmellsSpec,
    src: &[u8],
) -> bool {
    let Some(assign) = assignment_of(write_ident, spec) else {
        return false;
    };
    let mut cur = assign;
    if let Some(stmt) = assign
        .parent()
        .filter(|p| Some(p.kind()) == spec.expression_statement_kind)
    {
        cur = stmt;
    }
    let mut first = true;
    while cur.id() != loop_node.id() {
        let Some(parent) = cur.parent() else {
            return false;
        };
        if spec.statement_list_kinds.contains(&parent.kind()) {
            let mut later = Vec::new();
            let mut sib = cur.next_named_sibling();
            while let Some(n) = sib {
                if !is_comment(n) {
                    later.push(n);
                }
                sib = n.next_named_sibling();
            }
            let only_exit = later.len() == 1
                && spec.iteration_exit_kinds.contains(&later[0].kind())
                && (spec.iteration_exit_texts.is_empty()
                    || later[0]
                        .utf8_text(src)
                        .is_ok_and(|t| spec.iteration_exit_texts.contains(&t)))
                && later[0].named_child_count() == 0; // a labeled break/continue targets another loop
            if !(later.is_empty() || (first && only_exit)) {
                return false;
            }
            if first && only_exit {
                return true;
            }
        }
        first = false;
        cur = parent;
    }
    true
}

/// A write inside a `switch`/`select`/inner `for` nested in the loop: a bare `break` there only
/// leaves that inner construct, so "replace the flag with `break`" would be wrong advice.
fn inside_nested_breakable(node: Node, loop_node: Node, spec: &ConditionalSmellsSpec) -> bool {
    // `loop_node` is itself a loop, so it must be tested first.
    ancestor_where(node, |n| {
        n.id() == loop_node.id() || spec.nested_breakable_kinds.contains(&n.kind())
    })
    .is_some_and(|n| n.id() != loop_node.id())
}

fn collect_identifier_occurrences<'t, 'n>(
    node: Node<'t>,
    spec: &ConditionalSmellsSpec,
    src: &'n [u8],
    wanted: &HashMap<&'n str, usize>,
    out: &mut HashMap<&'n str, Vec<Node<'t>>>,
) {
    if let Some(text) = occurrence_name(node, spec, src)
        && let Some((&name, _)) = wanted.get_key_value(text)
    {
        out.entry(name).or_default().push(node);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_identifier_occurrences(child, spec, src, wanted, out);
    }
}

/// The local's name when `node` mentions one: an identifier, a shorthand read, or a `$name`
/// template reference.
fn occurrence_name<'n>(node: Node, spec: &ConditionalSmellsSpec, src: &'n [u8]) -> Option<&'n str> {
    let text = node.utf8_text(src).ok()?;
    if node.kind() == spec.identifier_kind {
        return (!(spec.is_member_name)(node)).then_some(text);
    }
    if spec.read_identifier_kinds.contains(&node.kind()) {
        return Some(text);
    }
    if spec.template_text_kind != Some(node.kind()) {
        return None;
    }
    let after_dollar = node
        .prev_sibling()
        .is_some_and(|p| p.utf8_text(src) == Ok("$"));
    let end = text
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    (after_dollar && end > 0).then(|| &text[..end])
}

fn enclosing_closure(node: Node, spec: &ConditionalSmellsSpec) -> Option<usize> {
    ancestor_where(node, |n| spec.closure_kinds.contains(&n.kind())).map(|n| n.id())
}

/// `x = true` / `x = false` as a whole assignment (single target, single value, plain `=`).
fn is_bool_literal_write(ident: Node, spec: &ConditionalSmellsSpec, src: &[u8]) -> bool {
    let Some(assign) = assignment_of(ident, spec) else {
        return false;
    };
    let Some(right) = assign.child_by_field_name("right") else {
        return false;
    };
    let value = if spec.target_list_kind.is_some() {
        sole_named_child(right)
    } else {
        Some(right)
    };
    // The operator token is the first non-comment child after the target, so `x = /* why */ true`
    // still counts and `x |= true` does not.
    let left_end = assign
        .child_by_field_name("left")
        .map_or(0, |l| l.end_byte());
    let mut cursor = assign.walk();
    let plain_equals = assign
        .children(&mut cursor)
        .find(|c| c.start_byte() >= left_end && !is_comment(*c))
        .is_some_and(|op| op.kind() == "=");
    plain_equals && value.is_some_and(|v| is_bool_literal(v, spec, src))
}

fn enclosing_loops_with_condition_containing<'t>(
    node: Node<'t>,
    spec: &ConditionalSmellsSpec,
) -> Vec<Node<'t>> {
    let mut loops = Vec::new();
    let mut cur = node.parent();
    while let Some(n) = cur {
        // Python `while`/`else`: a `break` skips the `else` the flag version still runs.
        if spec.loop_kinds.contains(&n.kind())
            && n.child_by_field_name("alternative").is_none()
            && (spec.loop_condition)(n).is_some_and(|cond| contains(cond, node))
        {
            loops.push(n);
        }
        cur = n.parent();
    }
    loops
}

/// A `for` loop's condition: `for cond {` carries it as a bare child, `for i; cond; post {`
/// under `for_clause`'s `condition` field. Range loops have none.
fn go_loop_condition(for_stmt: Node) -> Option<Node> {
    let body_id = for_stmt.child_by_field_name("body").map(|b| b.id());
    let mut cursor = for_stmt.walk();
    for child in for_stmt.named_children(&mut cursor) {
        match child.kind() {
            "for_clause" => return child.child_by_field_name("condition"),
            "range_clause" => return None,
            "comment" => {}
            _ if Some(child.id()) != body_id => return Some(child),
            _ => {}
        }
    }
    None
}

fn never_member_name(_: Node) -> bool {
    false
}

fn is_comment(node: Node) -> bool {
    node.kind().contains("comment")
}

fn contains(outer: Node, inner: Node) -> bool {
    outer.start_byte() <= inner.start_byte() && inner.end_byte() <= outer.end_byte()
}

// ------------------------------------------------------------ consolidate-conditional

fn check_block_for_duplicate_returns(
    block: Node,
    cfg: &LangRuleConfig,
    spec: &ConditionalSmellsSpec,
    src: &[u8],
    findings: &mut Vec<Finding>,
) {
    let container = (cfg.statement_container)(block);
    let go_exempt = cfg.precision_exemptions;
    let in_equality = go_exempt && go_precision::in_equality_function(block, cfg, src);
    let mut run: Vec<RunEntry> = Vec::new();
    let mut cursor = container.walk();
    let mut after_comment = false;
    for stmt in container.named_children(&mut cursor) {
        if is_comment(stmt) {
            after_comment = true;
            continue;
        }
        let candidate = single_return_if(stmt, cfg, spec, src).filter(|_| !after_comment);
        after_comment = false;
        match candidate {
            Some((value, guard)) if run.last().is_some_and(|e| e.value == value) => {
                run.push(RunEntry { stmt, value, guard });
            }
            Some((value, guard)) => {
                flush_run(&mut run, findings, go_exempt, in_equality);
                run.push(RunEntry { stmt, value, guard });
            }
            None => flush_run(&mut run, findings, go_exempt, in_equality),
        }
    }
    flush_run(&mut run, findings, go_exempt, in_equality);
}

/// One `if cond { return V }` in a run; `guard` marks a Go field-by-field equality guard.
struct RunEntry<'t> {
    stmt: Node<'t>,
    value: String,
    guard: bool,
}

fn flush_run(
    run: &mut Vec<RunEntry>,
    findings: &mut Vec<Finding>,
    go_exempt: bool,
    in_equality: bool,
) {
    // A run made only of equality guards is an `Equal` method's body: idiomatic, so not reported.
    // Nor is any run inside an equality function, or a guard ladder that precedes real work.
    let all_guards = run.iter().all(|e| e.guard);
    let exempt = all_guards
        || (go_exempt
            && (in_equality
                || run
                    .last()
                    .is_some_and(|e| go_precision::precedes_real_work(e.stmt))));
    if run.len() >= CONSOLIDATE_CONDITIONAL_MIN_RUN && !exempt {
        let first = &run[0];
        let shown = if first.value.is_empty() {
            "(no value)"
        } else {
            &first.value
        };
        findings.push(Finding {
            line: first.stmt.start_position().row + 1,
            message: format!(
                "[consolidate-conditional] {} consecutive if statements each return `{shown}` — combine into a single condition (Fowler's Consolidate Conditional Expression: https://refactoring.com/catalog/consolidateConditionalExpression.html)",
                run.len()
            ),
        });
    }
    run.clear();
}

/// The normalized return-value text when `stmt` is `if cond { return V }` with no `else`
/// and no init statement, else `None`. Also `None` (breaking any run) when the condition
/// is commented (see `has_comment`), calls a function (merging reorders side effects) or shares an identifier with the
/// returned value (the `if err != nil { return err }` guard-clause idiom).
fn single_return_if(
    stmt: Node,
    cfg: &LangRuleConfig,
    spec: &ConditionalSmellsSpec,
    src: &[u8],
) -> Option<(String, bool)> {
    if stmt.kind() != cfg.if_kind {
        return None;
    }
    let (condition, consequence) = (spec.if_parts)(stmt)?;
    let ret = if consequence.kind() == cfg.return_kind {
        // A brace-less `if (c) return v;`.
        consequence
    } else {
        let container = (cfg.statement_container)(consequence);
        let mut cursor = container.walk();
        let mut stmts = container
            .named_children(&mut cursor)
            .filter(|c| !is_comment(*c));
        let ret = stmts.next().filter(|s| s.kind() == cfg.return_kind)?;
        if stmts.next().is_some() {
            return None;
        }
        ret
    };
    if contains_call(condition, cfg) || has_comment(stmt) {
        return None;
    }
    let value = ret.named_child(0);
    let mut cond_ids = HashMap::new();
    collect_identifiers(condition, src, &mut cond_ids);
    let mut ret_ids = HashMap::new();
    if let Some(v) = value {
        collect_identifiers(v, src, &mut ret_ids);
    }
    if ret_ids.keys().any(|k| cond_ids.contains_key(k)) {
        return None;
    }
    let text = value.and_then(|v| v.utf8_text(src).ok()).unwrap_or("");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let guard = cfg.precision_exemptions && go_precision::is_equality_guard(condition, &text);
    Some((text, guard))
}

/// `condition`/`consequence` fields, no `alternative`, no `initializer`: Go's `if`.
fn field_if_parts_with_init_check(stmt: Node) -> Option<IfParts> {
    if stmt.child_by_field_name("initializer").is_some() {
        return None;
    }
    field_if_parts(stmt)
}

/// `condition`/`consequence`/`alternative` fields: TypeScript, JavaScript, Python and Java.
fn field_if_parts(stmt: Node) -> Option<IfParts> {
    if stmt.child_by_field_name("alternative").is_some() {
        return None;
    }
    Some((
        stmt.child_by_field_name("condition")?,
        stmt.child_by_field_name("consequence")?,
    ))
}

/// A commented guard documents its own reason, so merging it would lose that explanation.
fn has_comment(node: Node) -> bool {
    any_descendant(node, is_comment)
}

fn contains_call(node: Node, cfg: &LangRuleConfig) -> bool {
    any_descendant(node, |n| cfg.call_kinds.contains(&n.kind()))
}

#[cfg(test)]
mod lang_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn findings(body: &str, rule: &str) -> Vec<Finding> {
        let src = format!("package m\nfunc f() {{\n{body}\n}}\n");
        let tree = crate::test_support::parse_go(&src).expect("parse");
        let cfg = lang_config(Language::Go);
        let mut out = Vec::new();
        walk_conditional_smells(
            tree.root_node(),
            &cfg,
            &GO_SPEC,
            src.as_bytes(),
            false,
            &mut out,
        );
        out.retain(|f| f.message.contains(&format!("[{rule}]")));
        out
    }

    fn flag(body: &str) -> Vec<Finding> {
        findings(body, "remove-control-flag")
    }

    fn consolidate(body: &str) -> Vec<Finding> {
        findings(body, "consolidate-conditional")
    }

    #[test]
    fn remove_control_flag_should_fire_when_bool_used_only_as_loop_exit_flag() {
        let f = flag("done := false\nfor !done {\n\tif x() {\n\t\tdone = true\n\t}\n}");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].line, 3);
        assert!(f[0].message.contains("`done`"));
    }

    #[test]
    fn remove_control_flag_should_fire_when_a_comment_sits_before_the_value() {
        let f = flag("done := false\nfor !done {\n\tdone = /* why */ true\n}");
        assert_eq!(f.len(), 1);
    }

    #[test]
    fn remove_control_flag_should_not_treat_a_compound_assignment_as_a_write() {
        assert!(flag("done := false\nfor !done {\n\tdone |= true\n}").is_empty());
    }

    #[test]
    fn remove_control_flag_should_fire_for_var_declared_flag_and_for_clause_condition() {
        let f = flag("var found bool\nfor i := 0; i < n && !found; i++ {\n\tfound = true\n}");
        assert_eq!(f.len(), 1);
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_inner_loop_sets_flag_read_by_outer_condition() {
        let f = flag(
            "found := false\nfor !found {\n\tfor j := 0; j < 3; j++ {\n\t\tfound = true\n\t}\n}",
        );
        assert!(f.is_empty(), "{f:?}");
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_flag_read_after_loop() {
        let f = flag("done := false\nfor !done {\n\tdone = true\n}\nif done {\n\tg()\n}");
        assert!(f.is_empty());
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_flag_read_inside_loop_body() {
        let f = flag("done := false\nfor !done {\n\tif done {\n\t\tbreak\n\t}\n\tdone = true\n}");
        assert!(f.is_empty());
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_flag_is_reset_and_set_each_iteration() {
        let f = flag(
            "again := true\nfor again {\n\tagain = false\n\tif x() {\n\t\tagain = true\n\t}\n}",
        );
        assert!(f.is_empty());
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_code_runs_after_the_write() {
        let f = flag("done := false\nfor !done {\n\tif x() {\n\t\tdone = true\n\t}\n\tg()\n}");
        assert!(f.is_empty());
    }

    #[test]
    fn remove_control_flag_should_fire_when_write_is_followed_only_by_continue() {
        let f = flag(
            "done := false\nfor !done {\n\tif x() {\n\t\tdone = true\n\t\tcontinue\n\t}\n\tg()\n}",
        );
        assert_eq!(f.len(), 1);
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_inner_loop_continue_follows_write() {
        let f = flag(
            "done := false\nfor !done {\n\tfor _, x := range xs {\n\t\tif x > 1 {\n\t\t\tdone = true\n\t\t\tcontinue\n\t\t}\n\t\tg(x)\n\t}\n}",
        );
        assert!(f.is_empty(), "{f:?}");
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_write_is_followed_by_labeled_break() {
        let f = flag(
            "done := false\nouter:\nfor !done {\n\tfor {\n\t\tdone = true\n\t\tbreak outer\n\t}\n}",
        );
        assert!(f.is_empty(), "{f:?}");
    }

    #[test]
    fn remove_control_flag_should_not_fire_for_range_loop() {
        let f = flag("done := false\nfor range xs {\n\tdone = true\n}\nuse(done)");
        assert!(f.is_empty(), "{f:?}");
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_non_bool_assigned() {
        let f = flag("count := 0\nfor count < 3 {\n\tcount = 1\n}");
        assert!(f.is_empty());
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_written_from_expression() {
        let f = flag("ok := false\nfor !ok {\n\tok = check()\n}");
        assert!(f.is_empty());
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_flag_set_inside_select_or_switch() {
        let f = flag(
            "done := false\nfor !done {\n\tselect {\n\tcase <-c:\n\t\tg()\n\tdefault:\n\t\tdone = true\n\t}\n}",
        );
        assert!(f.is_empty());
        let f =
            flag("done := false\nfor !done {\n\tswitch x {\n\tcase 1:\n\t\tdone = true\n\t}\n}");
        assert!(f.is_empty());
    }

    #[test]
    fn remove_control_flag_should_fire_when_write_is_followed_only_by_break() {
        let f = flag(
            "done := false\nfor !done {\n\tif x() {\n\t\tdone = true\n\t\tbreak\n\t}\n\tg()\n}",
        );
        assert_eq!(f.len(), 1);
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_flag_set_inside_type_switch() {
        let f = flag(
            "done := false\nfor !done {\n\tswitch v := y.(type) {\n\tcase int:\n\t\t_ = v\n\t\tdone = true\n\t}\n}",
        );
        assert!(f.is_empty(), "{f:?}");
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_flag_set_in_closure_inside_loop() {
        let f = flag("done := false\nfor !done {\n\tgo func() {\n\t\tdone = true\n\t}()\n}");
        assert!(f.is_empty(), "{f:?}");
    }

    #[test]
    fn remove_control_flag_should_not_fire_when_captured_by_closure() {
        let f = flag("done := false\ngo func() {\n\tdone = true\n}()\nfor !done {\n\tg()\n}");
        assert!(f.is_empty());
    }

    #[test]
    fn consolidate_conditional_should_fire_when_two_consecutive_if_return_same_value() {
        let f = consolidate(
            "if x > 10 {\n\treturn true\n}\nif x < -10 {\n\treturn true\n}\nreturn false",
        );
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].line, 3);
        assert!(f[0].message.contains("2 consecutive"));
    }

    #[test]
    fn consolidate_conditional_should_report_whole_run_of_three_once() {
        let f = consolidate(
            "if a {\n\treturn nil\n}\nif b {\n\treturn nil\n}\nif c {\n\treturn nil\n}\nreturn x",
        );
        assert_eq!(f.len(), 1);
        assert!(f[0].message.contains("3 consecutive"));
    }

    #[test]
    fn consolidate_conditional_should_not_fire_when_condition_contains_call_expression() {
        let f = consolidate("if ok(x) {\n\treturn true\n}\nif ok(y) {\n\treturn true\n}");
        assert!(f.is_empty());
    }

    #[test]
    fn consolidate_conditional_should_not_fire_when_condition_references_return_variable() {
        let f = consolidate(
            "if err != nil {\n\treturn nil, err\n}\nif err != nil {\n\treturn nil, err\n}",
        );
        assert!(f.is_empty());
    }

    #[test]
    fn consolidate_conditional_should_not_fire_when_return_values_differ() {
        let f = consolidate("if a {\n\treturn 1\n}\nif b {\n\treturn 2\n}");
        assert!(f.is_empty());
    }

    #[test]
    fn consolidate_conditional_should_not_fire_when_intervening_statement_breaks_run() {
        let f = consolidate("if a {\n\treturn true\n}\nx := 1\nif b {\n\treturn true\n}");
        assert!(f.is_empty());
    }

    #[test]
    fn consolidate_conditional_should_not_fire_when_guards_are_commented() {
        let inside =
            consolidate("if a {\n\t// a is special\n\treturn true\n}\nif b {\n\treturn true\n}");
        let before =
            consolidate("if a {\n\treturn true\n}\n// b is special\nif b {\n\treturn true\n}");
        assert!(inside.is_empty() && before.is_empty());
    }

    #[test]
    fn consolidate_conditional_should_not_fire_with_else_or_init_statement() {
        let f = consolidate(
            "if a {\n\treturn true\n} else {\n\tg()\n}\nif b {\n\treturn true\n}\nif v := h(); v > 1 {\n\treturn true\n}",
        );
        assert!(f.is_empty());
    }
}
