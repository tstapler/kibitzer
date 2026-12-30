use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use crate::checker::{CheckContext, Checker, Finding, Language};

/// Flags `throw XException("...")` in a `catch (e: T)` that never passes `e` on (argument,
/// `cause = e`, or `e.cause`), dropping the original stack. Narrow like
/// `java-lost-exception-cause`; an earlier log call taking `e` counts as a record. A nested
/// function, lambda or class owns its throws, except the `INLINE_SCOPE_FUNCTIONS` lambdas.
pub struct KotlinLostExceptionCause;

const NAME: &str = "kotlin-lost-exception-cause";

const LOGGING_METHODS: &[&str] = &[
    "error", "warn", "warning", "info", "debug", "trace", "log", "severe", "fatal", "e", "w", "d",
    "i", "v", "wtf",
];

const INLINE_SCOPE_FUNCTIONS: &[&str] = &[
    "run",
    "let",
    "also",
    "apply",
    "with",
    "forEach",
    "forEachIndexed",
    "synchronized",
    "use",
    "repeat",
    "withLock",
];

impl Checker for KotlinLostExceptionCause {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags `throw XException(\"...\")` inside a catch block that never passes the caught exception as a cause"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Kotlin)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.kt", "**/*.kts"]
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
    crate::checker::CheckerFactory(|| vec![Box::new(KotlinLostExceptionCause)])
}

#[derive(Clone, Copy)]
struct Caught<'a> {
    name: &'a str,
    body: Node<'a>,
}

/// A catch scopes its own binding; a function, lambda or class body starts a scope with none.
fn walk<'a>(
    node: Node<'a>,
    src: &'a [u8],
    caught: Option<Caught<'a>>,
    findings: &mut Vec<Finding>,
) {
    crate::tree_walk::walk_preorder(node, &mut |n| match n.kind() {
        "catch_block" => {
            let mut cursor = n.walk();
            let body = n.named_children(&mut cursor).find(|c| c.kind() == "block");
            let name = n
                .named_children(&mut cursor)
                .find(|c| c.kind() == "identifier")
                .and_then(|c| c.utf8_text(src).ok())
                .filter(|name| *name != "_");
            if let Some(body) = body {
                let inner = name.map(|name| Caught { name, body });
                walk_children(body, src, inner, findings);
            }
            false
        }
        "function_declaration"
        | "anonymous_function"
        | "class_declaration"
        | "object_declaration"
        | "object_literal" => {
            walk_children(n, src, None, findings);
            false
        }
        "lambda_literal" => {
            let scope = if is_inline_scope_lambda(n, src) {
                caught
            } else {
                None
            };
            walk_children(n, src, scope, findings);
            false
        }
        "throw_expression" => {
            if let Some(caught) = caught {
                check_throw(n, src, caught, findings);
            }
            true
        }
        _ => true,
    });
}

/// `run { .. }` and friends are inlined, so a throw in them still leaves the enclosing catch.
fn is_inline_scope_lambda(lambda: Node, src: &[u8]) -> bool {
    let Some(call) = lambda
        .parent()
        .filter(|p| p.kind() == "annotated_lambda")
        .and_then(|p| p.parent())
        .filter(|p| p.kind() == "call_expression")
    else {
        return false;
    };
    // `with(x) { .. }` nests the named call under the trailing-lambda call.
    let mut callee = call.named_child(0);
    while let Some(inner) = callee.filter(|c| c.kind() == "call_expression") {
        callee = inner.named_child(0);
    }
    let method = match callee.map(|c| (c.kind(), c)) {
        Some(("identifier", c)) => Some(c),
        Some(("navigation_expression", c)) => c.named_child(1),
        _ => None,
    };
    method
        .and_then(|m| m.utf8_text(src).ok())
        .is_some_and(|m| INLINE_SCOPE_FUNCTIONS.contains(&m))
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

fn looks_like_throwable_name(name: &str) -> bool {
    let last = name.rsplit('.').next().unwrap_or(name);
    // `Throwable(e)` is a bare wrapper, still a construction that can chain the cause.
    last.ends_with("Exception") || last.ends_with("Error") || last == "Throwable"
}

/// The argument list of `X(..)` when `X` names an exception class.
fn exception_call_args<'a>(expr: Node<'a>, src: &[u8]) -> Option<Node<'a>> {
    if expr.kind() != "call_expression" {
        return None;
    }
    let callee = expr.named_child(0)?;
    if !matches!(callee.kind(), "identifier" | "navigation_expression") {
        return None;
    }
    if !looks_like_throwable_name(callee.utf8_text(src).ok()?) {
        return None;
    }
    let mut cursor = expr.walk();
    expr.named_children(&mut cursor)
        .find(|c| c.kind() == "value_arguments")
}

fn strip_wrappers(mut node: Node) -> Node {
    loop {
        let inner = match node.kind() {
            "parenthesized_expression" | "as_expression" => node.named_child(0),
            // `e.cause!!`; a plain `!x` negates and is not the value.
            "unary_expression"
                if node
                    .child_by_field_name("operator")
                    .is_some_and(|o| o.kind() == "!!") =>
            {
                node.child_by_field_name("argument")
            }
            _ => None,
        };
        match inner {
            Some(inner) => node = inner,
            None => return node,
        }
    }
}

fn is_name(node: Node, src: &[u8], names: &[&str]) -> bool {
    node.kind() == "identifier" && node.utf8_text(src).is_ok_and(|t| names.contains(&t))
}

/// `e.cause`, and deeper links such as `e.cause?.cause`.
fn is_cause_access(node: Node, src: &[u8], names: &[&str]) -> bool {
    node.kind() == "navigation_expression"
        && node
            .named_child(0)
            .is_some_and(|o| is_name(o, src, names) || is_cause_access(o, src, names))
        && node
            .named_child(1)
            .and_then(|p| p.utf8_text(src).ok())
            .is_some_and(|p| p == "cause")
}

fn carries(value: Node, src: &[u8], names: &[&str]) -> bool {
    let value = strip_wrappers(value);
    if value.kind() == "if_expression" {
        // Either branch may hold the cause; the condition is only a test.
        let mut cursor = value.walk();
        return value
            .named_children(&mut cursor)
            .skip(1)
            .any(|branch| carries(branch, src, names));
    }
    // `e.cause ?: e` yields the caught value on at least one path.
    if value.kind() == "binary_expression"
        && value
            .child_by_field_name("operator")
            .is_some_and(|o| o.kind() == "?:")
    {
        return ["left", "right"].iter().any(|f| {
            value
                .child_by_field_name(f)
                .is_some_and(|v| carries(v, src, names))
        });
    }
    is_name(value, src, names) || is_cause_access(value, src, names)
}

/// A string template such as `"bad: ${e.message}"` puts the caught value in the log text.
fn interpolates(arg: Node, src: &[u8], names: &[&str]) -> bool {
    let mut cursor = arg.walk();
    arg.kind() == "string_literal"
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

/// A `value_argument`'s expression: the last child, after an optional `name =`.
fn argument_value(arg: Node) -> Option<Node> {
    let mut cursor = arg.walk();
    arg.named_children(&mut cursor).last()
}

fn preserves_cause(args: Node, src: &[u8], names: &[&str]) -> bool {
    let mut cursor = args.walk();
    args.named_children(&mut cursor)
        .filter_map(argument_value)
        .any(|arg| {
            let arg = strip_wrappers(arg);
            carries(arg, src, names)
                || exception_call_args(arg, src)
                    .is_some_and(|inner| preserves_cause(inner, src, names))
        })
}

/// The caught name plus locals declared in the catch body before `before` that hold it
/// (`val cause = e.cause`), so `throw X(cause)` still chains it.
fn caught_aliases<'a>(caught: Caught<'a>, before: usize, src: &'a [u8]) -> Vec<&'a str> {
    let mut names = vec![caught.name];
    crate::tree_walk::walk_preorder(caught.body, &mut |n| {
        if n.start_byte() < before
            && n.kind() == "property_declaration"
            && let Some(decl) = n
                .named_children(&mut n.walk())
                .find(|c| c.kind() == "variable_declaration")
            && let Some(name) = decl
                .named_child(0)
                .filter(|i| i.kind() == "identifier")
                .and_then(|i| i.utf8_text(src).ok())
            && let Some(value) = n.named_children(&mut n.walk()).last()
            && value.id() != decl.id()
            && carries(value, src, &names)
        {
            names.push(name);
        }
        true
    });
    names
}

fn is_record_call(mut call: Node, src: &[u8], names: &[&str]) -> bool {
    // `log.error(e) { "msg" }` nests the real call under the trailing-lambda call.
    while let Some(inner) = call
        .named_child(0)
        .filter(|c| c.kind() == "call_expression")
    {
        call = inner;
    }
    let Some(callee) = call
        .named_child(0)
        .filter(|c| c.kind() == "navigation_expression")
    else {
        return false;
    };
    let method = callee
        .named_child(1)
        .and_then(|m| m.utf8_text(src).ok())
        .unwrap_or("");
    if method == "printStackTrace" {
        return callee
            .named_child(0)
            .is_some_and(|o| is_name(o, src, names));
    }
    LOGGING_METHODS.contains(&method) && {
        let mut cursor = call.walk();
        call.named_children(&mut cursor)
            .find(|c| c.kind() == "value_arguments")
            .is_some_and(|args| {
                let mut cursor = args.walk();
                args.named_children(&mut cursor)
                    .filter_map(argument_value)
                    .any(|a| carries(a, src, names) || interpolates(a, src, names))
            })
    }
}

/// True if an earlier statement that dominates the throw (same block or an enclosing one inside
/// the catch body) logs the caught exception.
fn cause_recorded_before(caught: Caught, throw: Node, src: &[u8], names: &[&str]) -> bool {
    let mut current = throw;
    loop {
        // Sibling branches of an `if` are alternatives, not predecessors.
        let in_if = current
            .parent()
            .is_some_and(|p| p.kind() == "if_expression");
        let mut sibling = current.prev_named_sibling().filter(|_| !in_if);
        while let Some(s) = sibling {
            if s.kind() == "call_expression" && is_record_call(s, src, names) {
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

fn check_throw(throw: Node, src: &[u8], caught: Caught, findings: &mut Vec<Finding>) {
    let Some(args) = throw
        .named_child(0)
        .and_then(|expr| exception_call_args(expr, src))
    else {
        return;
    };
    if args.named_child_count() == 0 {
        return;
    }
    let names = caught_aliases(caught, throw.start_byte(), src);
    if preserves_cause(args, src, &names) || cause_recorded_before(caught, throw, src, &names) {
        return;
    }
    let name = caught.name;
    findings.push(crate::error_idiom::finding_at(
        throw,
        format!(
            "throws a new exception without passing `{name}` as its cause \u{2014} the original stack trace is lost"
        ),
    ));
}

#[cfg(test)]
#[path = "kotlin_lost_exception_cause_tests.rs"]
mod tests;
