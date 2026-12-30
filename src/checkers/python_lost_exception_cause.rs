use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use crate::checker::{CheckContext, Checker, Finding, Language};

/// Flags `raise XError("...")` in an `except ... as e` with no `from` clause that never passes `e`
/// on (argument, keyword, or `e.__cause__`), dropping the explicit cause. Narrow like
/// `java-lost-exception-cause`; `raise ... from None` and an earlier log call taking `e` (or
/// `.exception(..)`) are not flagged. A nested function or class owns its raises.
pub struct PythonLostExceptionCause;

const NAME: &str = "python-lost-exception-cause";

const LOGGING_METHODS: &[&str] = &[
    "error", "warning", "warn", "info", "debug", "critical", "fatal", "log",
];

impl Checker for PythonLostExceptionCause {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags `raise XError(\"...\")` inside an `except ... as e` handler with no `from` clause that never passes the caught exception as a cause"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Python)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.py"]
    }

    fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        let tree = ctx
            .tree
            .with_context(|| format!("{NAME} checker requires a parsed tree"))?;
        let mut findings = Vec::new();
        walk(tree.root_node(), ctx.source.as_bytes(), None, &mut findings);
        Ok(findings)
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(PythonLostExceptionCause)])
}

#[derive(Clone, Copy)]
struct Caught<'a> {
    name: &'a str,
    body: Node<'a>,
}

/// A handler scopes its own `as` name; a function or class body starts a scope with none.
fn walk<'a>(
    node: Node<'a>,
    src: &'a [u8],
    caught: Option<Caught<'a>>,
    findings: &mut Vec<Finding>,
) {
    crate::tree_walk::walk_preorder(node, &mut |n| match n.kind() {
        "except_clause" | "except_group_clause" => {
            let mut cursor = n.walk();
            if let Some(body) = n.named_children(&mut cursor).find(|c| c.kind() == "block") {
                let inner = alias_name(n, src).map(|name| Caught { name, body });
                walk_children(body, src, inner, findings);
            }
            false
        }
        "function_definition" | "class_definition" => {
            walk_children(n, src, None, findings);
            false
        }
        "raise_statement" => {
            if let Some(caught) = caught {
                check_raise(n, src, caught, findings);
            }
            true
        }
        _ => true,
    });
}

fn walk_children<'a>(
    node: Node<'a>,
    src: &'a [u8],
    caught: Option<Caught<'a>>,
    findings: &mut Vec<Finding>,
) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk(child, src, caught, findings);
    }
}

fn alias_name<'a>(clause: Node, src: &'a [u8]) -> Option<&'a str> {
    let mut cursor = clause.walk();
    let pattern = clause
        .named_children(&mut cursor)
        .find(|c| c.kind() == "as_pattern")?;
    pattern
        .child_by_field_name("alias")?
        .named_child(0)
        .filter(|n| n.kind() == "identifier")?
        .utf8_text(src)
        .ok()
}

fn looks_like_throwable_name(name: &str) -> bool {
    let last = name.rsplit('.').next().unwrap_or(name);
    last.ends_with("Error") || last.ends_with("Exception")
}

/// The argument list of `X(..)` when `X` names an exception class.
fn exception_call_args<'a>(expr: Node<'a>, src: &[u8]) -> Option<Node<'a>> {
    if expr.kind() != "call" {
        return None;
    }
    let callee = expr.child_by_field_name("function")?;
    if !matches!(callee.kind(), "identifier" | "attribute") {
        return None;
    }
    looks_like_throwable_name(callee.utf8_text(src).ok()?)
        .then(|| expr.child_by_field_name("arguments"))?
}

fn is_name(node: Node, src: &[u8], names: &[&str]) -> bool {
    node.kind() == "identifier" && node.utf8_text(src).is_ok_and(|t| names.contains(&t))
}

fn is_cause_access(node: Node, src: &[u8], names: &[&str]) -> bool {
    node.kind() == "attribute"
        && node
            .child_by_field_name("object")
            .is_some_and(|o| is_name(o, src, names))
        && node
            .child_by_field_name("attribute")
            .and_then(|a| a.utf8_text(src).ok())
            .is_some_and(|a| a == "__cause__" || a == "__context__")
}

/// The caught value, its `__cause__`, or a container or keyword argument that holds either.
fn carries(value: Node, src: &[u8], names: &[&str]) -> bool {
    if is_name(value, src, names) || is_cause_access(value, src, names) {
        return true;
    }
    let mut cursor = value.walk();
    match value.kind() {
        "keyword_argument" => value
            .child_by_field_name("value")
            .is_some_and(|v| carries(v, src, names)),
        "pair" => value
            .child_by_field_name("value")
            .is_some_and(|v| carries(v, src, names)),
        // Children are `value if condition else orelse`; the condition is only a test.
        "conditional_expression" => [0, 2]
            .iter()
            .any(|&i| value.named_child(i).is_some_and(|v| carries(v, src, names))),
        // `a or e` yields the caught value on at least one path; `a and e` only on the right.
        "boolean_operator" => {
            let sides: &[&str] = match value
                .child_by_field_name("operator")
                .and_then(|o| o.utf8_text(src).ok())
            {
                Some("or") => &["left", "right"],
                Some("and") => &["right"],
                _ => &[],
            };
            sides.iter().any(|f| {
                value
                    .child_by_field_name(f)
                    .is_some_and(|v| carries(v, src, names))
            })
        }
        "parenthesized_expression"
        | "list"
        | "tuple"
        | "set"
        | "dictionary"
        | "list_splat"
        | "dictionary_splat" => value
            .named_children(&mut cursor)
            .any(|v| carries(v, src, names)),
        _ => false,
    }
}

fn preserves_cause(args: Node, src: &[u8], names: &[&str]) -> bool {
    let mut cursor = args.walk();
    args.named_children(&mut cursor).any(|arg| {
        carries(arg, src, names)
            || exception_call_args(arg, src).is_some_and(|inner| preserves_cause(inner, src, names))
    })
}

/// The caught name plus locals assigned in the handler before `before` that hold it
/// (`cause = e.__cause__`), so `raise X(cause)` still chains it.
fn caught_aliases<'a>(caught: Caught<'a>, before: usize, src: &'a [u8]) -> Vec<&'a str> {
    let mut names = vec![caught.name];
    crate::tree_walk::walk_preorder(caught.body, &mut |n| {
        if n.start_byte() < before
            && n.kind() == "assignment"
            && let Some(left) = n
                .child_by_field_name("left")
                .filter(|l| l.kind() == "identifier")
            && let Some(name) = left.utf8_text(src).ok()
            && let Some(right) = n.child_by_field_name("right")
            && carries(right, src, &names)
        {
            names.push(name);
        }
        true
    });
    names
}

fn is_record_call(call: Node, src: &[u8], names: &[&str]) -> bool {
    let Some(callee) = call.child_by_field_name("function") else {
        return false;
    };
    let Some(method) = (callee.kind() == "attribute")
        .then(|| callee.child_by_field_name("attribute"))
        .flatten()
        .and_then(|a| a.utf8_text(src).ok())
    else {
        return false;
    };
    let args = call.child_by_field_name("arguments");
    let any_arg = |f: &dyn Fn(Node) -> bool| {
        args.is_some_and(|a| {
            let mut cursor = a.walk();
            a.named_children(&mut cursor).any(f)
        })
    };
    match method {
        "exception" | "print_exc" => true,
        "print_exception" | "format_exception" => any_arg(&|a| carries(a, src, names)),
        m if LOGGING_METHODS.contains(&m) => any_arg(&|a| {
            carries(a, src, names)
                || interpolates(a, src, names)
                || (a.kind() == "keyword_argument"
                    && a.child_by_field_name("name")
                        .and_then(|n| n.utf8_text(src).ok())
                        == Some("exc_info"))
        }),
        _ => false,
    }
}

/// An f-string such as `f"bad {e}"` puts the caught value in the log text.
fn interpolates(arg: Node, src: &[u8], names: &[&str]) -> bool {
    let mut cursor = arg.walk();
    arg.kind() == "string"
        && arg
            .named_children(&mut cursor)
            .filter(|c| c.kind() == "interpolation")
            .any(|sub| mentions(sub, src, names))
}

fn mentions(node: Node, src: &[u8], names: &[&str]) -> bool {
    let mut found = false;
    crate::tree_walk::walk_preorder(node, &mut |n| {
        found |= is_name(n, src, names);
        !found
    });
    found
}

fn statement_records(statement: Node, src: &[u8], names: &[&str]) -> bool {
    statement.kind() == "expression_statement"
        && statement
            .named_child(0)
            .is_some_and(|e| e.kind() == "call" && is_record_call(e, src, names))
}

/// True if an earlier statement that dominates the raise (same block or an enclosing one inside
/// the handler) logs the caught exception.
fn cause_recorded_before(caught: Caught, raise: Node, src: &[u8], names: &[&str]) -> bool {
    let mut current = raise;
    loop {
        let mut sibling = current.prev_named_sibling();
        while let Some(s) = sibling {
            if statement_records(s, src, names) {
                return true;
            }
            sibling = s.prev_named_sibling();
        }
        match current.parent() {
            Some(parent) if parent.id() != caught.body.id() => current = parent,
            _ => return false,
        }
    }
}

fn check_raise(raise: Node, src: &[u8], caught: Caught, findings: &mut Vec<Finding>) {
    if raise.child_by_field_name("cause").is_some() {
        return;
    }
    let Some(args) = raise
        .named_child(0)
        .and_then(|expr| exception_call_args(expr, src))
    else {
        return;
    };
    if args.named_child_count() == 0 {
        return;
    }
    let names = caught_aliases(caught, raise.start_byte(), src);
    if preserves_cause(args, src, &names) || cause_recorded_before(caught, raise, src, &names) {
        return;
    }
    let name = caught.name;
    findings.push(crate::error_idiom::finding_at(
        raise,
        format!(
            "raises a new exception without `from {name}` or passing `{name}` as its cause \u{2014} the explicit cause link is lost"
        ),
    ));
}

#[cfg(test)]
#[path = "python_lost_exception_cause_tests.rs"]
mod tests;
