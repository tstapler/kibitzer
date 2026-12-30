use std::path::Path;

use anyhow::Result;
use tree_sitter::{Node, Tree};

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::checkers::file_size::is_generated;
use crate::error_idiom::{self, ErrorIdiom, Site};
use crate::node_kind::GoKind;
use crate::tree_walk::ancestor_where;

/// Flags `if err != nil { return err }` — a bare passthrough that discards the call
/// site's context — but only in files that already demonstrate an `fmt.Errorf(...,
/// "%w", err)` wrapping convention elsewhere. Without that signal we can't tell
/// whether the project wraps errors at all, so staying silent avoids false positives
/// in codebases that intentionally propagate errors unwrapped.
///
/// Advisory by default (wire it up with `"severity": "advisory"` in `.kibitzer/inspect.json`):
/// this is a style nudge, not a correctness bug, and the heuristic is intentionally
/// narrow — see `docs/go-error-context-false-positives.md` for the documented scope
/// gaps (sentinel comparisons, errors.Is/As chains, defer-based handling, named
/// returns) that this checker deliberately does not flag.
pub struct ErrorContextChecker;

impl Checker for ErrorContextChecker {
    fn name(&self) -> &str {
        "go-error-context"
    }

    fn description(&self) -> &str {
        "flags bare `if err != nil { return err }` passthroughs in files that already use fmt.Errorf(\"%w\", ...) elsewhere"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Go)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.go"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        // Generated files always emit whatever wrapping shape their template
        // hard-codes — boilerplate, not a chosen convention — and nobody hand-edits
        // generated code to "fix" its wrapping style anyway.
        if is_generated(ctx.source) {
            return Ok(Vec::new());
        }
        error_idiom::scan(self, file, ctx)
    }
}

impl ErrorIdiom for ErrorContextChecker {
    fn name(&self) -> &'static str {
        "go-error-context"
    }

    fn recognize(&self, _file: &Path, tree: &Tree, source: &str) -> Vec<Site> {
        let src = source.as_bytes();
        let root = tree.root_node();

        let wrap_count = count_wrapping_occurrences(root, src);
        if wrap_count == 0 {
            return Vec::new();
        }

        let mut sites = Vec::new();
        collect_bare_passthroughs(root, src, &mut sites);
        if !wrapping_convention_established(wrap_count, sites.len()) {
            return Vec::new();
        }
        sites
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(ErrorContextChecker)])
}

/// Counts calls to `fmt.Errorf(...)` anywhere in the file that carry a `%w` verb in
/// their format string — each is independent signal that this codebase wraps errors
/// on purpose.
fn count_wrapping_occurrences(node: Node, src: &[u8]) -> usize {
    let mut count = if GoKind::of(node) == GoKind::CallExpression
        && let Some(function) = node.child_by_field_name("function")
        && GoKind::of(function) == GoKind::SelectorExpression
        && let Some(operand) = function.child_by_field_name("operand")
        && let Some(field) = function.child_by_field_name("field")
        && operand.utf8_text(src) == Ok("fmt")
        && field.utf8_text(src) == Ok("Errorf")
        && let Some(args) = node.child_by_field_name("arguments")
    {
        let mut cursor = args.walk();
        args.children(&mut cursor).any(|arg| {
            matches!(
                GoKind::of(arg),
                GoKind::InterpretedStringLiteral | GoKind::RawStringLiteral
            ) && arg
                .utf8_text(src)
                .map(|s| s.contains("%w"))
                .unwrap_or(false)
        }) as usize
    } else {
        0
    };
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        count += count_wrapping_occurrences(child, src);
    }
    count
}

/// One `%w` call is weak evidence next to many untouched bare passthroughs (a lone
/// wrapper in a 3000-line file full of `if err != nil { return err }`); two or more
/// independent sites are unlikely to be accidental regardless of file size.
fn wrapping_convention_established(wrap_count: usize, bare_count: usize) -> bool {
    wrap_count >= 2 || bare_count <= wrap_count
}

fn collect_bare_passthroughs(node: Node, src: &[u8], sites: &mut Vec<Site>) {
    if GoKind::of(node) == GoKind::IfStatement
        && let Some(err_name) = bare_err_passthrough_name(node, src)
        && !wrapped_earlier_in_enclosing_function(node, err_name, src)
    {
        sites.push(Site::at(
            node,
            "returns the error unwrapped despite this file's fmt.Errorf(\"%w\", ...) \
             convention — consider wrapping with context here too",
        ));
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_bare_passthroughs(child, src, sites);
    }
}

/// Matches exactly `if <id> != nil { return <id> }` — a condition comparing one
/// identifier against `nil` with `!=`, and a consequence block whose only statement
/// bounces that same identifier back unchanged. Anything else (sentinel comparisons,
/// `errors.Is`/`errors.As` calls, extra statements, bare `return` with no
/// expression) falls through untouched — see the module doc comment. Returns the
/// identifier's name (needed by `wrapped_earlier_in_enclosing_function`) rather than a
/// bare bool.
fn bare_err_passthrough_name<'a>(if_stmt: Node, src: &'a [u8]) -> Option<&'a str> {
    let mut condition = if_stmt.child_by_field_name("condition")?;
    while GoKind::of(condition) == GoKind::ParenthesizedExpression {
        let mut cursor = condition.walk();
        // "(" / ")" are anonymous tokens with no GoKind variant (go.json: named=false).
        condition = condition
            .children(&mut cursor)
            .find(|c| c.kind() != "(" && c.kind() != ")")?;
    }
    if GoKind::of(condition) != GoKind::BinaryExpression {
        return None;
    }
    let left = condition.child_by_field_name("left")?;
    let right = condition.child_by_field_name("right")?;
    if GoKind::of(left) != GoKind::Identifier || GoKind::of(right) != GoKind::Nil {
        return None;
    }
    let mut cursor = condition.walk();
    // "!=" is an anonymous token with no GoKind variant (go.json: named=false).
    if !condition.children(&mut cursor).any(|c| c.kind() == "!=") {
        return None;
    }
    let err_name = left.utf8_text(src).ok()?;
    let consequence = if_stmt.child_by_field_name("consequence")?;
    consequence_returns_only(consequence, src, err_name).then_some(err_name)
}

/// True when `consequence` is a `block` whose only statement is `return <name>`.
fn consequence_returns_only(consequence: Node, src: &[u8], name: &str) -> bool {
    if GoKind::of(consequence) != GoKind::Block {
        return false;
    }
    let mut cursor = consequence.walk();
    let statements: Vec<Node> = consequence
        .children(&mut cursor)
        .filter(|n| GoKind::of(*n) == GoKind::StatementList)
        .flat_map(|list| {
            let mut inner_cursor = list.walk();
            list.children(&mut inner_cursor)
                .collect::<Vec<_>>()
                .into_iter()
        })
        .collect();
    let [only] = statements.as_slice() else {
        return false;
    };
    if GoKind::of(*only) != GoKind::ReturnStatement {
        return false;
    }
    // return_statement's returned expressions aren't exposed as a named field in
    // this grammar, so scan direct children for the expression_list instead.
    let mut cursor = only.walk();
    let exprs: Vec<Node> = only
        .children(&mut cursor)
        .filter(|n| GoKind::of(*n) == GoKind::ExpressionList)
        .collect();
    exprs.len() == 1 && single_identifier_matches(exprs[0], src, name)
}

/// True when `err_name` was already reassigned, earlier in the *same* enclosing
/// function/method/closure body (anywhere textually before `if_stmt`, regardless of
/// intervening block nesting — not just the immediately preceding statement), via a
/// `fmt.Errorf(..., "%w", ...)` call that references `err_name` as one of its
/// arguments. Deliberately narrow and purely textual/positional — it cannot see a wrap
/// that happens behind a callee or a passed closure (a call like `err =
/// doThing(func() error { ... return fmt.Errorf(...) ... })` looks, from here, just
/// like `err = <call>`), which is why this does not resolve the two originally-logged
/// false positives (`pkg/kubelet/cm/dra/manager.go`, `session/workspace_peers.go`) —
/// both wrap inside a called closure/function, a case genuinely out of reach without
/// real interprocedural analysis. This only ever narrows (suppresses), never widens,
/// so it can't introduce a new false positive.
fn wrapped_earlier_in_enclosing_function(if_stmt: Node, err_name: &str, src: &[u8]) -> bool {
    let Some(body) = enclosing_function_body(if_stmt) else {
        return false;
    };
    let mut found = false;
    find_prior_wrap(body, err_name, src, if_stmt.start_byte(), &mut found);
    found
}

fn enclosing_function_body(node: Node) -> Option<Node> {
    ancestor_where(node, |n| {
        matches!(
            GoKind::of(n),
            GoKind::FunctionDeclaration | GoKind::MethodDeclaration | GoKind::FuncLiteral
        )
    })
    .and_then(|f| f.child_by_field_name("body"))
}

fn find_prior_wrap(node: Node, err_name: &str, src: &[u8], before: usize, found: &mut bool) {
    if *found || node.start_byte() >= before {
        return;
    }
    if is_wrap_reassignment(node, err_name, src) {
        *found = true;
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        find_prior_wrap(child, err_name, src, before, found);
        if *found {
            return;
        }
    }
}

/// True when `node` is `<err_name> = fmt.Errorf(..., "%w", ..., <err_name>, ...)` or
/// `<err_name> := fmt.Errorf(...)` (an `assignment_statement` or
/// `short_var_declaration` whose LHS is exactly `err_name` and whose RHS is a
/// `%w`-wrapping `fmt.Errorf` call referencing `err_name` among its arguments).
fn is_wrap_reassignment(node: Node, err_name: &str, src: &[u8]) -> bool {
    let (left, right) = match GoKind::of(node) {
        GoKind::AssignmentStatement => (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ),
        GoKind::ShortVarDeclaration => (
            node.child_by_field_name("left"),
            node.child_by_field_name("right"),
        ),
        _ => return false,
    };
    let (Some(left), Some(right)) = (left, right) else {
        return false;
    };
    if !single_identifier_matches(left, src, err_name) {
        return false;
    }
    let mut cursor = right.walk();
    right
        .named_children(&mut cursor)
        .any(|expr| is_wrapf_call_referencing(expr, err_name, src))
}

fn is_wrapf_call_referencing(node: Node, err_name: &str, src: &[u8]) -> bool {
    GoKind::of(node) == GoKind::CallExpression
        && is_fmt_errorf_callee(node, src)
        && node
            .child_by_field_name("arguments")
            .is_some_and(|args| errorf_args_wrap_and_reference(args, err_name, src))
}

fn is_fmt_errorf_callee(call: Node, src: &[u8]) -> bool {
    call.child_by_field_name("function")
        .is_some_and(|function| {
            GoKind::of(function) == GoKind::SelectorExpression
                && function
                    .child_by_field_name("operand")
                    .is_some_and(|o| o.utf8_text(src) == Ok("fmt"))
                && function
                    .child_by_field_name("field")
                    .is_some_and(|f| f.utf8_text(src) == Ok("Errorf"))
        })
}

fn errorf_args_wrap_and_reference(args: Node, err_name: &str, src: &[u8]) -> bool {
    let mut cursor = args.walk();
    let mut has_wrap_verb = false;
    let mut has_name = false;
    for arg in args.children(&mut cursor) {
        if matches!(
            GoKind::of(arg),
            GoKind::InterpretedStringLiteral | GoKind::RawStringLiteral
        ) && arg
            .utf8_text(src)
            .map(|s| s.contains("%w"))
            .unwrap_or(false)
        {
            has_wrap_verb = true;
        }
        if GoKind::of(arg) == GoKind::Identifier && arg.utf8_text(src) == Ok(err_name) {
            has_name = true;
        }
    }
    has_wrap_verb && has_name
}

fn single_identifier_matches(expr_list: Node, src: &[u8], name: &str) -> bool {
    let mut cursor = expr_list.walk();
    let idents: Vec<Node> = expr_list
        .children(&mut cursor)
        .filter(|n| GoKind::of(*n) == GoKind::Identifier)
        .collect();
    idents.len() == 1 && idents[0].utf8_text(src) == Ok(name)
}

#[cfg(test)]
#[path = "go_error_context_tests.rs"]
mod tests;
