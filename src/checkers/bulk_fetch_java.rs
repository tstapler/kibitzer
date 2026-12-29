//! `bulk-fetch-linear-scan-java`: a `list*`/`getAll*`/`findAll*` result searched for one
//! element that matches a method parameter, via an enhanced `for` or `.stream().filter(..)
//! .findFirst()`. Shares the name vocabulary with the Go and Rust checks through
//! `bulk_fetch_core`.

use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use super::bulk_fetch_core::{BulkFetchSpec, NameStyle};
use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::test_code::TestCodeProfile;
use crate::tree_walk::walk_preorder;

const NAME: &str = "bulk-fetch-linear-scan-java";

const SPEC: BulkFetchSpec = BulkFetchSpec {
    prefixes: &["list", "getAll", "findAll", "fetchAll", "loadAll"],
    name_style: NameStyle::CamelBoundary,
    loop_kinds: &["enhanced_for_statement"],
    exit_kinds: &["return_statement"],
    find_methods: &["findFirst", "findAny"],
    passthrough_methods: &["stream", "parallelStream"],
};

/// `list`-prefixed JDK names that enumerate files or build iterators rather than fetch rows.
const NOT_FETCH: &[&str] = &["listFiles", "listRoots", "listIterator"];

/// Receivers whose static `list(..)` is not a fetch.
const NOT_FETCH_RECEIVERS: &[&str] = &["Files", "Collections"];

pub struct BulkFetchLinearScanJavaChecker;

impl Checker for BulkFetchLinearScanJavaChecker {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags a bulk `list*`/`getAll*` fetch searched linearly for one parameter match"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Java)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.java"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if TestCodeProfile::for_path(file).is_some_and(|p| p.is_test_file(file)) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("bulk-fetch-linear-scan-java requires a parsed tree")?;
        let mut findings = Vec::new();
        walk_preorder(tree.root_node(), &mut |node| {
            if node.kind() == "method_declaration"
                && let Some((line, fetch)) = scan_method(node, ctx.source)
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
    crate::checker::CheckerFactory(|| vec![Box::new(BulkFetchLinearScanJavaChecker)])
}

fn text<'a>(node: Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// The bulk callee name behind `node`: a call, or a variable bound to one in `vars`, seen
/// through parentheses and `.stream()`.
fn bulk_source<'a>(
    mut node: Node,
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
            "method_invocation" => {
                let name = text(node.child_by_field_name("name")?, source);
                if SPEC.is_passthrough_method(name) {
                    node = node.child_by_field_name("object")?;
                    continue;
                }
                // `Files.list` enumerates a directory, `Collections.list` copies an Enumeration.
                let in_memory_list = name == "list"
                    && node.child_by_field_name("object").is_some_and(|o| {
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

/// Nodes whose `break` targets themselves, not the loop being scanned.
const INNER_BREAK_SCOPES: &[&str] = &[
    "enhanced_for_statement",
    "for_statement",
    "while_statement",
    "do_statement",
    "switch_expression",
];

/// Nodes whose `return`/`break` do not leave the enclosing method's loop.
const SKIPPED_SCOPES: &[&str] = &["lambda_expression", "class_body"];

/// The label of a `labeled_statement`.
fn label_of<'a>(node: Node, source: &'a str) -> Option<&'a str> {
    (node.kind() == "labeled_statement")
        .then(|| node.named_child(0).map(|l| text(l, source)))
        .flatten()
}

/// A `return`, or a `break` not captured by an inner loop/switch. A labelled `break` leaves
/// the scanned loop unless its label is declared inside it (`labels`).
fn leaves_loop<'a>(node: Node, in_inner: bool, labels: &mut Vec<&'a str>, source: &'a str) -> bool {
    match node.kind() {
        k if SKIPPED_SCOPES.contains(&k) => return false,
        "break_statement" => {
            return match node.named_child(0) {
                Some(l) => !labels.contains(&text(l, source)),
                None => !in_inner,
            };
        }
        k if SPEC.is_exit_kind(k) => return true,
        _ => {}
    }
    let in_inner = in_inner || INNER_BREAK_SCOPES.contains(&node.kind());
    let pushed = label_of(node, source).inspect(|l| labels.push(l)).is_some();
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|c| leaves_loop(c, in_inner, labels, source));
    if pushed {
        labels.pop();
    }
    found
}

struct Scan<'a> {
    source: &'a str,
    params: Vec<&'a str>,
    bulk_vars: Vec<(&'a str, &'a str)>,
}

impl<'a> Scan<'a> {
    fn of_item(s: &str, item: &str) -> bool {
        s.strip_prefix(item)
            .is_some_and(|rest| rest.starts_with('.'))
    }

    fn of_param(&self, s: &str) -> bool {
        self.params.contains(&s.split('.').next().unwrap_or(s))
    }

    fn is_key_pair(&self, a: Node, b: Node, item: &str) -> bool {
        let (a, b) = (text(a, self.source), text(b, self.source));
        (Self::of_item(a, item) && self.of_param(b)) || (Self::of_item(b, item) && self.of_param(a))
    }

    /// `item.f == param`, `item.getF().equals(param)`, `Objects.equals(item.getF(), param)`.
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
            "method_invocation" => {
                let name = cond
                    .child_by_field_name("name")
                    .map_or("", |n| text(n, self.source));
                let (Some(object), Some(args)) = (
                    cond.child_by_field_name("object"),
                    cond.child_by_field_name("arguments"),
                ) else {
                    return false;
                };
                let mut cursor = args.walk();
                let args: Vec<Node> = args.named_children(&mut cursor).collect();
                match (name, args.as_slice()) {
                    ("equals" | "equalsIgnoreCase", [arg]) => self.is_key_pair(object, *arg, item),
                    ("equals", [a, b]) if text(object, self.source) == "Objects" => {
                        self.is_key_pair(*a, *b, item)
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// `xs.stream().filter(u -> u.getId().equals(id)).findFirst()`.
    fn stream_find(&self, call: Node) -> Option<(usize, &'a str)> {
        let name = text(call.child_by_field_name("name")?, self.source);
        if !SPEC.is_find_method(name) {
            return None;
        }
        let filter = call.child_by_field_name("object")?;
        if filter.kind() != "method_invocation"
            || text(filter.child_by_field_name("name")?, self.source) != "filter"
        {
            return None;
        }
        let args = filter.child_by_field_name("arguments")?;
        let lambda = args
            .named_child(0)
            .filter(|l| l.kind() == "lambda_expression" && args.named_child_count() == 1)?;
        let params = lambda.child_by_field_name("parameters")?;
        let item = match params.kind() {
            "identifier" => params,
            "inferred_parameters" if params.named_child_count() == 1 => params.named_child(0)?,
            _ => return None,
        };
        let fetch = bulk_source(
            filter.child_by_field_name("object")?,
            self.source,
            &self.bulk_vars,
        )?;
        self.matches_key(lambda.child_by_field_name("body")?, text(item, self.source))
            .then(|| (call.start_position().row + 1, fetch))
    }

    /// `for (U u : xs) { if (u.getId().equals(id)) return u; }`.
    fn for_loop(&self, node: Node) -> Option<(usize, &'a str)> {
        let fetch = bulk_source(
            node.child_by_field_name("value")?,
            self.source,
            &self.bulk_vars,
        )?;
        let item = text(node.child_by_field_name("name")?, self.source);
        self.exits_on_match(
            node.child_by_field_name("body")?,
            item,
            false,
            &mut Vec::new(),
        )
        .then(|| (node.start_position().row + 1, fetch))
    }

    /// Whether an `if` keyed on `item` under `node` leaves the scanned loop. Lambdas and
    /// anonymous classes have their own control flow, so they are not entered.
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
        if node.kind() == "if_statement"
            && let (Some(cond), Some(body)) = (
                node.child_by_field_name("condition"),
                node.child_by_field_name("consequence"),
            )
            && self.matches_key(cond, item)
            && leaves_loop(body, in_inner, labels, self.source)
        {
            return true;
        }
        let in_inner = in_inner || INNER_BREAK_SCOPES.contains(&node.kind());
        let pushed = label_of(node, self.source)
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

    /// A rebind shadows the earlier fetch.
    fn rebind(&mut self, name: &'a str, value: Option<Node>) {
        let rebound = value.and_then(|v| bulk_source(v, self.source, &self.bulk_vars));
        self.bulk_vars.retain(|(v, _)| *v != name);
        if let Some(fetch) = rebound {
            self.bulk_vars.push((name, fetch));
        }
    }
}

fn param_names<'a>(method: Node, source: &'a str) -> Vec<&'a str> {
    let Some(params) = method.child_by_field_name("parameters") else {
        return Vec::new();
    };
    let mut cursor = params.walk();
    params
        .named_children(&mut cursor)
        .filter(|p| p.kind() == "formal_parameter")
        .filter_map(|p| p.child_by_field_name("name"))
        .map(|n| text(n, source))
        .collect()
}

fn scan_method<'a>(method: Node, source: &'a str) -> Option<(usize, &'a str)> {
    let params = param_names(method, source);
    if params.is_empty() {
        return None;
    }
    let mut scan = Scan {
        source,
        params,
        bulk_vars: Vec::new(),
    };
    let mut found = None;
    walk_preorder(method.child_by_field_name("body")?, &mut |n| {
        match n.kind() {
            "method_declaration" => return false,
            k if SKIPPED_SCOPES.contains(&k) => return false,
            "variable_declarator" => {
                if let Some(name) = n.child_by_field_name("name") {
                    scan.rebind(text(name, source), n.child_by_field_name("value"));
                }
            }
            "assignment_expression" => {
                if let Some(left) = n.child_by_field_name("left")
                    && left.kind() == "identifier"
                {
                    scan.rebind(text(left, source), n.child_by_field_name("right"));
                }
            }
            "method_invocation" => found = found.or_else(|| scan.stream_find(n)),
            k if SPEC.is_loop_kind(k) => found = found.or_else(|| scan.for_loop(n)),
            _ => {}
        }
        found.is_none()
    });
    found
}

#[cfg(test)]
#[path = "bulk_fetch_java_tests.rs"]
mod tests;
