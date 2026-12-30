//! `bulk-fetch-linear-scan-kotlin`: a `list*`/`getAll*`/`findAll*` result searched for one
//! element that matches a function parameter, via a `for` loop or `first`/`find`-style call
//! with a lambda. Shares the name vocabulary with the Go and Rust checks through
//! `bulk_fetch_core`.

use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use super::bulk_fetch_core::{BulkFetchSpec, NameStyle};
use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::test_code::TestCodeProfile;
use crate::tree_walk::walk_preorder;

const NAME: &str = "bulk-fetch-linear-scan-kotlin";

/// The Kotlin grammar parses `break` as a bare `identifier`, so it is matched by text.
const SPEC: BulkFetchSpec = BulkFetchSpec {
    prefixes: &["list", "getAll", "findAll", "fetchAll", "loadAll"],
    name_style: NameStyle::CamelBoundary,
    loop_kinds: &["for_statement"],
    exit_kinds: &["return_expression"],
    find_methods: &[
        "first",
        "firstOrNull",
        "find",
        "single",
        "singleOrNull",
        "last",
        "lastOrNull",
        "findLast",
        "indexOfFirst",
    ],
    passthrough_methods: &["asSequence", "asIterable"],
};

/// `listOf(..)`/`listOfNotNull(..)` build literal lists; the rest enumerate files or build
/// iterators instead of fetching rows.
const NOT_FETCH: &[&str] = &[
    "listOf",
    "listOfNotNull",
    "listFiles",
    "listRoots",
    "listIterator",
    "listDirectoryEntries",
];

/// Receivers whose static `list(..)` is not a fetch (`Files.list` enumerates a directory).
const NOT_FETCH_RECEIVERS: &[&str] = &["Files", "Collections"];

pub struct BulkFetchLinearScanKotlinChecker;

impl Checker for BulkFetchLinearScanKotlinChecker {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags a bulk `list*`/`getAll*` fetch searched linearly for one parameter match"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Kotlin)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.kt", "**/*.kts"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if TestCodeProfile::for_path(file).is_some_and(|p| p.is_test_file(file)) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("bulk-fetch-linear-scan-kotlin requires a parsed tree")?;
        let mut findings = Vec::new();
        walk_preorder(tree.root_node(), &mut |node| {
            if node.kind() == "function_declaration"
                && let Some((line, fetch)) = scan_function(node, ctx.source)
            {
                findings.push(Finding {
                    line,
                    message: format!(
                        "{NAME}: `{fetch}` is fetched in bulk and searched linearly for one \
                         parameter match; if a keyed lookup exists, query by that key, otherwise \
                         (data already in memory) ignore with `kibitzer:ignore {NAME}` \
                         (kibitzer explain {NAME})"
                    ),
                });
            }
            true
        });
        Ok(findings)
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(BulkFetchLinearScanKotlinChecker)])
}

fn text<'a>(node: Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

fn first_child_of_kind<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).find(|c| c.kind() == kind)
}

/// `recv.name(..)` split into its receiver and method name; a bare `name(..)` has no receiver.
fn call_parts<'t>(call: Node<'t>, source: &'t str) -> Option<(Option<Node<'t>>, &'t str)> {
    let callee = call.named_child(0)?;
    match callee.kind() {
        "identifier" => Some((None, text(callee, source))),
        "navigation_expression" => {
            let name = callee.named_child(1)?;
            (name.kind() == "identifier" && callee.named_child_count() == 2)
                .then(|| (callee.named_child(0), text(name, source)))
        }
        _ => None,
    }
}

/// The bulk callee name behind `node`: a call, or a variable bound to one in `vars`, seen
/// through parentheses and `.asSequence()`.
fn bulk_source<'a>(
    mut node: Node<'a>,
    source: &'a str,
    vars: &[(&'a str, &'a str)],
) -> Option<&'a str> {
    loop {
        match node.kind() {
            "parenthesized_expression" => node = node.named_child(0)?,
            "identifier" => {
                let var = text(node, source);
                return vars.iter().find(|(v, _)| *v == var).map(|(_, f)| *f);
            }
            "call_expression" => {
                let (receiver, name) = call_parts(node, source)?;
                if SPEC.is_passthrough_method(name) {
                    node = receiver?;
                    continue;
                }
                let in_memory_list = name == "list"
                    && receiver.is_some_and(|o| {
                        NOT_FETCH_RECEIVERS
                            .contains(&text(o, source).rsplit('.').next().unwrap_or(""))
                    });
                return (SPEC.is_bulk_name(name) && !NOT_FETCH.contains(&name) && !in_memory_list)
                    .then_some(name);
            }
            _ => return None,
        }
    }
}

/// The `name` of a declaration `name@ stmt` (a `label` child of a loop, or a labelled expression).
fn declared_label<'a>(node: Node, source: &'a str) -> Option<&'a str> {
    let head = match first_child_of_kind(node, "label") {
        Some(label) => text(label, source).strip_suffix('@')?,
        None if node.kind() == "labeled_expression" => text(node, source).split_once('@')?.0,
        None => return None,
    };
    (!matches!(head, "break" | "continue" | "return" | "this" | "super")).then_some(head)
}

/// Nodes whose `break` targets themselves, not the loop being scanned.
const INNER_BREAK_SCOPES: &[&str] = &["for_statement", "while_statement", "do_while_statement"];

/// Nodes whose `return`/`break` do not leave the enclosing function's loop.
const SKIPPED_SCOPES: &[&str] = &[
    "lambda_literal",
    "anonymous_function",
    "function_declaration",
    "class_body",
];

struct Scan<'a> {
    source: &'a str,
    params: Vec<&'a str>,
    bulk_vars: Vec<(&'a str, &'a str)>,
}

impl<'a> Scan<'a> {
    fn of_item(s: &str, item: &str) -> bool {
        s.strip_prefix(item)
            .is_some_and(|rest| rest.starts_with(['.', '?']))
    }

    fn of_param(&self, s: &str) -> bool {
        self.params
            .contains(&s.split(['.', '(', '?']).next().unwrap_or(s))
    }

    fn is_key_pair(&self, a: Node, b: Node, item: &str) -> bool {
        let (a, b) = (text(a, self.source), text(b, self.source));
        (Self::of_item(a, item) && self.of_param(b)) || (Self::of_item(b, item) && self.of_param(a))
    }

    /// `item.f == param` or `item.f.equals(param)`, in either order.
    fn matches_key(&self, mut cond: Node, item: &str) -> bool {
        while cond.kind() == "parenthesized_expression" {
            let Some(inner) = cond.named_child(0) else {
                return false;
            };
            cond = inner;
        }
        match cond.kind() {
            "binary_expression" => {
                let mut cursor = cond.walk();
                let is_eq = cond.children(&mut cursor).any(|c| c.kind() == "==");
                match (
                    cond.child_by_field_name("left"),
                    cond.child_by_field_name("right"),
                ) {
                    (Some(l), Some(r)) if is_eq => self.is_key_pair(l, r, item),
                    _ => false,
                }
            }
            "call_expression" => {
                let Some((Some(receiver), "equals")) = call_parts(cond, self.source) else {
                    return false;
                };
                let Some(args) = first_child_of_kind(cond, "value_arguments") else {
                    return false;
                };
                args.named_child_count() == 1
                    && args
                        .named_child(0)
                        .and_then(|a| a.named_child(0))
                        .is_some_and(|arg| self.is_key_pair(receiver, arg, item))
            }
            _ => false,
        }
    }

    /// `xs.first { it.id == id }` / `xs.find { u -> u.id == id }`.
    fn find_call(&self, call: Node<'a>) -> Option<(usize, &'a str)> {
        let (receiver, name) = call_parts(call, self.source)?;
        if !SPEC.is_find_method(name) {
            return None;
        }
        let lambda = first_child_of_kind(call, "annotated_lambda")?
            .named_child(0)
            .filter(|l| l.kind() == "lambda_literal")?;
        let mut cursor = lambda.walk();
        let mut body: Vec<Node> = lambda.named_children(&mut cursor).collect();
        let item = match body.first().filter(|f| f.kind() == "lambda_parameters") {
            Some(params) if params.named_child_count() == 1 => {
                text(params.named_child(0)?.named_child(0)?, self.source)
            }
            Some(_) => return None,
            None => "it",
        };
        body.retain(|n| n.kind() != "lambda_parameters");
        let [cond] = body.as_slice() else {
            return None;
        };
        let fetch = bulk_source(receiver?, self.source, &self.bulk_vars)?;
        self.matches_key(*cond, item)
            .then(|| (call.start_position().row + 1, fetch))
    }

    /// `for (u in xs) { if (u.id == id) return u }`.
    fn for_loop(&self, node: Node<'a>) -> Option<(usize, &'a str)> {
        let mut cursor = node.walk();
        let parts: Vec<Node> = node
            .named_children(&mut cursor)
            .filter(|n| n.kind() != "label")
            .collect();
        let [var, iterable, body] = parts.as_slice() else {
            return None;
        };
        if var.kind() != "variable_declaration" {
            return None;
        }
        let item = text(var.named_child(0)?, self.source);
        let fetch = bulk_source(*iterable, self.source, &self.bulk_vars)?;
        self.exits_on_match(*body, item, false, &mut Vec::new())
            .then(|| (node.start_position().row + 1, fetch))
    }

    /// Whether an `if` keyed on `item` under `node` leaves the scanned loop. Lambdas and
    /// nested functions have their own control flow, so they are not entered.
    fn exits_on_match(
        &self,
        node: Node,
        item: &str,
        in_inner: bool,
        labels: &mut Vec<&'a str>,
    ) -> bool {
        if SKIPPED_SCOPES.contains(&node.kind()) {
            return false;
        }
        if node.kind() == "if_expression"
            && let Some((cond, branch)) = self.then_branch(node)
            && self.matches_key(cond, item)
            && self.leaves_loop(branch, in_inner, labels)
        {
            return true;
        }
        let in_inner = in_inner || INNER_BREAK_SCOPES.contains(&node.kind());
        let pushed = declared_label(node, self.source)
            .inspect(|l| labels.push(l))
            .is_some();
        let mut cursor = node.walk();
        let found = node
            .children(&mut cursor)
            .any(|c| self.exits_on_match(c, item, in_inner, labels));
        if pushed {
            labels.pop();
        }
        found
    }

    /// A `return`, or a `break` not captured by an inner loop (`when` does not capture one).
    /// A labelled `break` leaves the scanned loop unless its label is declared inside it.
    fn leaves_loop(&self, node: Node, in_inner: bool, labels: &mut Vec<&'a str>) -> bool {
        let kind = node.kind();
        if SKIPPED_SCOPES.contains(&kind) {
            return false;
        }
        if SPEC.is_exit_kind(kind) {
            return true;
        }
        let declared = declared_label(node, self.source);
        if kind == "labeled_expression"
            && declared.is_none()
            && let Some(label) = text(node, self.source).strip_prefix("break@")
        {
            return !labels.contains(&label);
        }
        if kind == "identifier" && text(node, self.source) == "break" {
            return !in_inner;
        }
        let in_inner = in_inner || INNER_BREAK_SCOPES.contains(&kind);
        let pushed = declared.inspect(|l| labels.push(l)).is_some();
        let mut cursor = node.walk();
        let found = node
            .children(&mut cursor)
            .any(|c| self.leaves_loop(c, in_inner, labels));
        if pushed {
            labels.pop();
        }
        found
    }

    /// The condition and the `then` branch of an `if`; the grammar has no field for the branch.
    fn then_branch<'t>(&self, node: Node<'t>) -> Option<(Node<'t>, Node<'t>)> {
        let cond = node.child_by_field_name("condition")?;
        let mut cursor = node.walk();
        let then = node
            .named_children(&mut cursor)
            .find(|c| c.id() != cond.id())?;
        Some((cond, then))
    }

    /// A rebind shadows the earlier fetch.
    fn rebind(&mut self, name: &'a str, value: Option<Node<'a>>) {
        let rebound = value.and_then(|v| bulk_source(v, self.source, &self.bulk_vars));
        self.bulk_vars.retain(|(v, _)| *v != name);
        if let Some(fetch) = rebound {
            self.bulk_vars.push((name, fetch));
        }
    }
}

fn param_names<'a>(func: Node, source: &'a str) -> Vec<&'a str> {
    let Some(params) = first_child_of_kind(func, "function_value_parameters") else {
        return Vec::new();
    };
    let mut cursor = params.walk();
    params
        .named_children(&mut cursor)
        .filter(|p| p.kind() == "parameter")
        .filter_map(|p| p.named_child(0))
        .filter(|n| n.kind() == "identifier")
        .map(|n| text(n, source))
        .collect()
}

fn scan_function<'a>(func: Node<'a>, source: &'a str) -> Option<(usize, &'a str)> {
    let params = param_names(func, source);
    if params.is_empty() {
        return None;
    }
    let mut scan = Scan {
        source,
        params,
        bulk_vars: Vec::new(),
    };
    let mut found = None;
    walk_preorder(first_child_of_kind(func, "function_body")?, &mut |n| {
        match n.kind() {
            k if SKIPPED_SCOPES.contains(&k) => return false,
            "property_declaration" => {
                if let Some(var) = first_child_of_kind(n, "variable_declaration")
                    && let Some(name) = var.named_child(0)
                    && n.named_child_count() >= 2
                {
                    let mut cursor = n.walk();
                    let value = n.named_children(&mut cursor).last();
                    scan.rebind(text(name, source), value);
                }
            }
            "assignment" => {
                if let Some(left) = n.child_by_field_name("left")
                    && left.kind() == "identifier"
                {
                    scan.rebind(text(left, source), n.child_by_field_name("right"));
                }
            }
            "call_expression" => found = found.or_else(|| scan.find_call(n)),
            k if SPEC.is_loop_kind(k) => found = found.or_else(|| scan.for_loop(n)),
            _ => {}
        }
        found.is_none()
    });
    found
}

#[cfg(test)]
#[path = "bulk_fetch_kotlin_tests.rs"]
mod tests;
