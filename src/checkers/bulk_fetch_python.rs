//! `bulk-fetch-linear-scan-python`: a `list*`/`get_all*`/`find_all*` result searched for one
//! element that matches a function parameter, via a `for` loop or `next(<genexp>)`.
//! Shares the name vocabulary with the Go and Rust checks through `bulk_fetch_core`.

use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use super::bulk_fetch_core::{BulkFetchSpec, NameStyle};
use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::test_code::TestCodeProfile;
use crate::tree_walk::walk_preorder;

const NAME: &str = "bulk-fetch-linear-scan-python";

/// `non_fetch` segments mark a conversion or filesystem listing (`list_to_dict`, `list_dir`).
const SPEC: BulkFetchSpec = BulkFetchSpec {
    prefixes: &["list", "get_all", "find_all", "fetch_all", "load_all"],
    name_style: NameStyle::SnakeSegments {
        non_fetch: &["to", "into", "as", "from", "dir", "dirs"],
    },
    loop_kinds: &["for_statement"],
    exit_kinds: &["return_statement", "break_statement"],
    find_methods: &[],
    passthrough_methods: &[],
};

pub struct BulkFetchLinearScanPythonChecker;

impl Checker for BulkFetchLinearScanPythonChecker {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags a bulk `list*`/`get_all*` fetch searched linearly for one parameter match"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Python)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.py"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if TestCodeProfile::for_path(file).is_some_and(|p| p.is_test_file(file)) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("bulk-fetch-linear-scan-python requires a parsed tree")?;
        let mut findings = Vec::new();
        walk_preorder(tree.root_node(), &mut |node| {
            if node.kind() == "function_definition"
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
    crate::checker::CheckerFactory(|| vec![Box::new(BulkFetchLinearScanPythonChecker)])
}

fn text<'a>(node: Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// The bulk callee name behind `node`, a call or a variable bound to one in `vars`, seen
/// through `await` and parentheses.
fn bulk_source<'a>(
    mut node: Node,
    source: &'a str,
    vars: &[(&'a str, &'a str)],
) -> Option<&'a str> {
    loop {
        match node.kind() {
            "await" | "parenthesized_expression" => node = node.named_child(0)?,
            "identifier" => {
                let var = text(node, source);
                return vars.iter().find(|(v, _)| *v == var).map(|(_, f)| *f);
            }
            "call" => {
                let func = node.child_by_field_name("function")?;
                let name = match func.kind() {
                    "identifier" => text(func, source),
                    "attribute" => text(func.child_by_field_name("attribute")?, source),
                    _ => return None,
                };
                // The builtin `list(xs)` converts; it does not fetch.
                let builtin = func.kind() == "identifier" && name == "list";
                return (!builtin && SPEC.is_bulk_name(name)).then_some(name);
            }
            _ => return None,
        }
    }
}

struct Scan<'a> {
    source: &'a str,
    params: Vec<&'a str>,
    bulk_vars: Vec<(&'a str, &'a str)>,
}

impl<'a> Scan<'a> {
    /// `item.field == param` (or `item["field"]`) in either order.
    fn matches_key(&self, mut cond: Node, item: &str) -> bool {
        while cond.kind() == "parenthesized_expression" {
            let Some(inner) = cond.named_child(0) else {
                return false;
            };
            cond = inner;
        }
        let mut cursor = cond.walk();
        let is_eq = cond.kind() == "comparison_operator"
            && cond.named_child_count() == 2
            && cond.children(&mut cursor).any(|c| c.kind() == "==");
        if !is_eq {
            return false;
        }
        let (Some(left), Some(right)) = (cond.named_child(0), cond.named_child(1)) else {
            return false;
        };
        let (left, right) = (text(left, self.source), text(right, self.source));
        let of_item = |s: &str| {
            s.strip_prefix(item)
                .is_some_and(|rest| rest.starts_with(['.', '[']))
        };
        let of_param = |s: &str| {
            self.params
                .contains(&s.split(['.', '[']).next().unwrap_or(s))
        };
        (of_item(left) && of_param(right)) || (of_item(right) && of_param(left))
    }

    /// `next((u for u in xs if u.id == id), None)`.
    fn next_call(&self, call: Node) -> Option<(usize, &'a str)> {
        let func = call.child_by_field_name("function")?;
        if func.kind() != "identifier" || text(func, self.source) != "next" {
            return None;
        }
        // A lone unparenthesised generator is the `arguments` node itself.
        let args = call.child_by_field_name("arguments")?;
        let gen_expr = match args.kind() {
            "generator_expression" => args,
            _ => args
                .named_child(0)
                .filter(|g| g.kind() == "generator_expression")?,
        };
        let mut cursor = gen_expr.walk();
        let clauses: Vec<Node> = gen_expr.named_children(&mut cursor).collect();
        let for_in = clauses.iter().find(|c| c.kind() == "for_in_clause")?;
        let cond = clauses
            .iter()
            .find(|c| c.kind() == "if_clause")?
            .named_child(0)?;
        let fetch = bulk_source(
            for_in.child_by_field_name("right")?,
            self.source,
            &self.bulk_vars,
        )?;
        let item = text(for_in.child_by_field_name("left")?, self.source);
        self.matches_key(cond, item)
            .then(|| (call.start_position().row + 1, fetch))
    }

    /// `for u in xs: if u.id == id: return u`.
    fn for_loop(&self, node: Node) -> Option<(usize, &'a str)> {
        let fetch = bulk_source(
            node.child_by_field_name("right")?,
            self.source,
            &self.bulk_vars,
        )?;
        let left = node.child_by_field_name("left")?;
        if left.kind() != "identifier" {
            return None;
        }
        let item = text(left, self.source);
        let mut hit = false;
        walk_preorder(node.child_by_field_name("body")?, &mut |n| {
            if SCOPE_KINDS.contains(&n.kind()) {
                return false;
            }
            if n.kind() == "if_statement"
                && let (Some(cond), Some(body)) = (
                    n.child_by_field_name("condition"),
                    n.child_by_field_name("consequence"),
                )
                && self.matches_key(cond, item)
            {
                hit |= exits_scan(body, false);
            }
            !hit
        });
        hit.then(|| (node.start_position().row + 1, fetch))
    }

    /// A rebind shadows the earlier fetch.
    fn rebind(&mut self, target: Node, value: Option<Node>) {
        let rebound = value.and_then(|v| bulk_source(v, self.source, &self.bulk_vars));
        let source = self.source;
        walk_preorder(target, &mut |p| {
            if p.kind() == "identifier" {
                let name = text(p, source);
                self.bulk_vars.retain(|(v, _)| *v != name);
            }
            true
        });
        if target.kind() == "identifier"
            && let Some(fetch) = rebound
        {
            self.bulk_vars.push((text(target, self.source), fetch));
        }
    }
}

const SCOPE_KINDS: &[&str] = &["function_definition", "lambda", "class_definition"];

/// Whether `node` holds a `return`, or a `break` that is not captured by a nested loop; a
/// nested function's `return` leaves that function, not the scan.
fn exits_scan(node: Node, nested_loop: bool) -> bool {
    let kind = node.kind();
    if SCOPE_KINDS.contains(&kind) {
        return false;
    }
    if SPEC.is_exit_kind(kind) && (kind != "break_statement" || !nested_loop) {
        return true;
    }
    let nested = nested_loop || matches!(kind, "for_statement" | "while_statement");
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| exits_scan(c, nested))
}

/// Parameter names of `func`, `self`/`cls` excluded.
fn param_names<'a>(func: Node, source: &'a str) -> Vec<&'a str> {
    let Some(params) = func.child_by_field_name("parameters") else {
        return Vec::new();
    };
    let mut cursor = params.walk();
    params
        .named_children(&mut cursor)
        .filter_map(|p| match p.kind() {
            "identifier" => Some(p),
            "typed_parameter" => p.named_child(0),
            "default_parameter" | "typed_default_parameter" => p.child_by_field_name("name"),
            _ => None,
        })
        .filter(|p| p.kind() == "identifier")
        .map(|p| text(p, source))
        .filter(|name| !matches!(*name, "self" | "cls"))
        .collect()
}

fn scan_function<'a>(func: Node, source: &'a str) -> Option<(usize, &'a str)> {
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
    walk_preorder(func.child_by_field_name("body")?, &mut |n| {
        let kind = n.kind();
        match kind {
            k if SCOPE_KINDS.contains(&k) => return false,
            "assignment" => {
                if let Some(left) = n.child_by_field_name("left") {
                    scan.rebind(left, n.child_by_field_name("right"));
                }
            }
            "call" => found = found.or_else(|| scan.next_call(n)),
            k if SPEC.is_loop_kind(k) => found = found.or_else(|| scan.for_loop(n)),
            _ => {}
        }
        found.is_none()
    });
    found
}

#[cfg(test)]
#[path = "bulk_fetch_python_tests.rs"]
mod tests;
