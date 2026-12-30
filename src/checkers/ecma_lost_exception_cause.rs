use std::path::Path;

use anyhow::Result;
use tree_sitter::Node;

use crate::checker::{CheckContext, Checker, Finding, Language};

/// Flags `throw new XError("...")` inside a `catch (e)` block that never passes the caught
/// value on: not as a direct argument, not as a property of an options or details object
/// (`{ cause: e }`, `{ error: e }`), and not through `e.cause`. The original stack and cause
/// chain are dropped even though the code clearly means to describe the failure.
///
/// Narrow in the way `java-lost-exception-cause` is: the constructor is matched by simple name
/// ending in `Error`/`Exception`, a zero-argument construction is ignored, and a logging or
/// error-reporting call that takes the caught value before the throw counts as a record of it.
/// A throw inside a nested function belongs to that function, not to the catch around it. A
/// nested catch starts its own scope: it shadows the outer name, and a binding-less one has
/// nothing to pass, so its throws are not checked.
pub struct EcmaLostExceptionCause {
    name: &'static str,
    language: Language,
    globs: &'static [&'static str],
}

const LOGGING_METHODS: &[&str] = &[
    "error",
    "warn",
    "warning",
    "info",
    "log",
    "debug",
    "trace",
    "fatal",
    "exception",
    "captureException",
    "reportError",
];

impl Checker for EcmaLostExceptionCause {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        "flags `throw new XError(\"...\")` inside a catch block that never passes the caught value as a cause"
    }

    fn language(&self) -> Option<Language> {
        Some(self.language)
    }

    fn file_globs(&self) -> &[&str] {
        self.globs
    }

    fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        let tree = anyhow::Context::with_context(ctx.tree, || {
            format!("{} checker requires a parsed tree", self.name)
        })?;
        let mut findings = Vec::new();
        walk(tree.root_node(), ctx.source.as_bytes(), None, &mut findings);
        Ok(findings)
    }
}

const TYPESCRIPT: EcmaLostExceptionCause = EcmaLostExceptionCause {
    name: "typescript-lost-exception-cause",
    language: Language::TypeScript,
    globs: &["**/*.ts"],
};

const JAVASCRIPT: EcmaLostExceptionCause = EcmaLostExceptionCause {
    name: "javascript-lost-exception-cause",
    language: Language::JavaScript,
    globs: &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"],
};

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(TYPESCRIPT), Box::new(JAVASCRIPT)])
}

#[derive(Clone, Copy)]
struct Caught<'a> {
    name: &'a str,
    body: Node<'a>,
}

/// A catch scopes its own binding; a function body starts a new scope with no binding at all.
fn walk<'a>(
    node: Node<'a>,
    src: &'a [u8],
    caught: Option<Caught<'a>>,
    findings: &mut Vec<Finding>,
) {
    crate::tree_walk::walk_preorder(node, &mut |n| match n.kind() {
        "catch_clause" => {
            if let Some(body) = n.child_by_field_name("body") {
                let name = n
                    .child_by_field_name("parameter")
                    .filter(|p| p.kind() == "identifier")
                    .and_then(|p| p.utf8_text(src).ok());
                let inner = name.map(|name| Caught { name, body });
                walk_children(body, src, inner, findings);
            }
            false
        }
        "function_declaration"
        | "function_expression"
        | "function"
        | "generator_function"
        | "generator_function_declaration"
        | "arrow_function"
        | "method_definition"
        | "class_static_block" => {
            walk_children(n, src, None, findings);
            false
        }
        "throw_statement" => {
            if let Some(caught) = caught {
                check_throw(n, src, caught, findings);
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

fn looks_like_throwable_name(name: &str) -> bool {
    let last = name.rsplit('.').next().unwrap_or(name);
    // A lowercase head is a factory (`createError`), not a constructor.
    last.starts_with(|c: char| c.is_ascii_uppercase())
        && (last.ends_with("Error") || last.ends_with("Exception"))
}

/// The constructor and argument list of `new X(..)` or a plain `X(..)` call.
fn construction<'a>(expr: Node<'a>, src: &[u8]) -> Option<(Node<'a>, Node<'a>)> {
    let (callee, args) = match expr.kind() {
        "new_expression" => (
            expr.child_by_field_name("constructor")?,
            expr.child_by_field_name("arguments")?,
        ),
        "call_expression" => (
            expr.child_by_field_name("function")?,
            expr.child_by_field_name("arguments")?,
        ),
        _ => return None,
    };
    let name = callee.utf8_text(src).ok()?;
    looks_like_throwable_name(name).then_some((callee, args))
}

fn strip_wrappers(mut node: Node) -> Node {
    while matches!(
        node.kind(),
        "parenthesized_expression" | "as_expression" | "non_null_expression" | "type_assertion"
    ) {
        // `<T>expr` carries its type arguments first; the operand is the last child.
        let operand = match node.kind() {
            "type_assertion" => node.named_children(&mut node.walk()).last(),
            _ => node.named_child(0),
        };
        match operand {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

fn is_name(node: Node, src: &[u8], names: &[&str]) -> bool {
    node.kind() == "identifier" && node.utf8_text(src).is_ok_and(|t| names.contains(&t))
}

fn is_cause_access(node: Node, src: &[u8], names: &[&str]) -> bool {
    node.kind() == "member_expression"
        && node
            .child_by_field_name("object")
            .is_some_and(|o| is_name(o, src, names))
        && node
            .child_by_field_name("property")
            .and_then(|p| p.utf8_text(src).ok())
            == Some("cause")
}

/// The caught value itself, `e.cause`, or an options/details object, array or `Object.assign`
/// merge that holds either.
fn carries(value: Node, src: &[u8], names: &[&str]) -> bool {
    let value = strip_wrappers(value);
    if is_name(value, src, names) || is_cause_access(value, src, names) {
        return true;
    }
    let mut cursor = value.walk();
    match value.kind() {
        "object" => value.named_children(&mut cursor).any(|member| {
            let key_is_cause = member
                .child_by_field_name("key")
                .and_then(|k| k.utf8_text(src).ok())
                == Some("cause")
                && !member
                    .child_by_field_name("value")
                    .is_some_and(|v| matches!(v.kind(), "undefined" | "null"));
            match member.kind() {
                "pair" => {
                    key_is_cause
                        || member
                            .child_by_field_name("value")
                            .is_some_and(|v| carries(v, src, names))
                }
                "shorthand_property_identifier" => member
                    .utf8_text(src)
                    .is_ok_and(|t| t == "cause" || names.contains(&t)),
                "spread_element" => member
                    .named_child(0)
                    .is_some_and(|v| carries(v, src, names)),
                _ => false,
            }
        }),
        "array" => value
            .named_children(&mut cursor)
            .any(|v| carries(v, src, names)),
        "call_expression"
            if value
                .child_by_field_name("function")
                .and_then(|f| f.utf8_text(src).ok())
                == Some("Object.assign") =>
        {
            value.child_by_field_name("arguments").is_some_and(|args| {
                let mut cursor = args.walk();
                args.named_children(&mut cursor)
                    .any(|v| carries(v, src, names))
            })
        }
        _ => false,
    }
}

fn preserves_cause(construction_args: Node, src: &[u8], names: &[&str]) -> bool {
    let mut cursor = construction_args.walk();
    construction_args.named_children(&mut cursor).any(|arg| {
        let arg = strip_wrappers(arg);
        carries(arg, src, names)
            || construction(arg, src).is_some_and(|(_, inner)| preserves_cause(inner, src, names))
    })
}

/// The caught name plus locals declared in the catch body before `before` that hold it
/// (`const cause = e.cause;`), so `throw new X(cause)` still chains it.
fn caught_aliases<'a>(caught: Caught<'a>, before: usize, src: &'a [u8]) -> Vec<&'a str> {
    let mut names = vec![caught.name];
    crate::tree_walk::walk_preorder(caught.body, &mut |n| {
        if n.start_byte() < before
            && n.kind() == "variable_declarator"
            && let Some(name) = n
                .child_by_field_name("name")
                .filter(|nm| nm.kind() == "identifier")
                .and_then(|nm| nm.utf8_text(src).ok())
            && let Some(value) = n.child_by_field_name("value")
            && {
                let value = strip_wrappers(value);
                carries(value, src, &names)
            }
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
    let method = match callee.kind() {
        "member_expression" => callee
            .child_by_field_name("property")
            .and_then(|p| p.utf8_text(src).ok()),
        "identifier" => callee.utf8_text(src).ok(),
        _ => None,
    };
    method.is_some_and(|m| LOGGING_METHODS.contains(&m))
        && call.child_by_field_name("arguments").is_some_and(|args| {
            let mut cursor = args.walk();
            args.named_children(&mut cursor)
                .any(|a| carries(a, src, names))
        })
}

fn statement_records(statement: Node, src: &[u8], names: &[&str]) -> bool {
    if statement.kind() != "expression_statement" {
        return false;
    }
    let Some(mut expr) = statement.named_child(0) else {
        return false;
    };
    if expr.kind() == "await_expression" {
        let Some(inner) = expr.named_child(0) else {
            return false;
        };
        expr = inner;
    }
    expr.kind() == "call_expression" && is_record_call(expr, src, names)
}

/// True if an earlier statement that dominates the throw (same block or an enclosing one inside
/// the catch body) logs or reports the caught value.
fn cause_recorded_before(caught: Caught, throw: Node, src: &[u8], names: &[&str]) -> bool {
    let mut current = throw;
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

fn check_throw(throw: Node, src: &[u8], caught: Caught, findings: &mut Vec<Finding>) {
    let Some(expr) = throw.named_child(0) else {
        return;
    };
    let Some((_, args)) = construction(expr, src) else {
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
            "throws a new error without passing `{name}` as its cause (`{{ cause: {name} }}`) \u{2014} the original stack trace is lost"
        ),
    ));
}

#[cfg(test)]
#[path = "ecma_lost_exception_cause_tests.rs"]
mod tests;
