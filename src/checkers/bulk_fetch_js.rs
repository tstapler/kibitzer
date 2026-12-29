//! `bulk-fetch-linear-scan-typescript` / `-javascript`: a `list*`/`getAll*`/`findAll*` result
//! searched for one element that matches a function parameter, via `for..of` or `.find`.
//! Shares the name vocabulary with the Go and Rust checks through `bulk_fetch_core`.

use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use super::bulk_fetch_core::{BulkFetchSpec, NameStyle};
use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::test_code::TestCodeProfile;
use crate::tree_walk::walk_preorder;

/// TypeScript and JavaScript share every node kind used here, so one spec serves both.
const SPEC: BulkFetchSpec = BulkFetchSpec {
    prefixes: &["list", "getAll", "findAll", "fetchAll", "loadAll"],
    name_style: NameStyle::CamelBoundary,
    loop_kinds: &["for_in_statement"],
    exit_kinds: &["return_statement", "break_statement"],
    find_methods: &["find", "findIndex"],
    passthrough_methods: &["filter"],
};

const FUNCTION_KINDS: &[&str] = &[
    "function_declaration",
    "function_expression",
    "arrow_function",
    "method_definition",
    "generator_function_declaration",
    "generator_function",
];

const BREAKABLE_KINDS: &[&str] = &[
    "for_statement",
    "for_in_statement",
    "while_statement",
    "do_statement",
    "switch_statement",
];

pub struct BulkFetchLinearScanTypeScriptChecker;
pub struct BulkFetchLinearScanJavaScriptChecker;

macro_rules! js_checker {
    ($ty:ident, $name:literal, $lang:expr, $globs:expr, $desc:literal) => {
        impl Checker for $ty {
            fn name(&self) -> &str {
                $name
            }
            fn description(&self) -> &str {
                $desc
            }
            fn language(&self) -> Option<Language> {
                Some($lang)
            }
            fn file_globs(&self) -> &[&str] {
                $globs
            }
            fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
                check($name, file, ctx)
            }
        }
    };
}

js_checker!(
    BulkFetchLinearScanTypeScriptChecker,
    "bulk-fetch-linear-scan-typescript",
    Language::TypeScript,
    &["**/*.ts"],
    "flags a bulk `list*`/`getAll*` fetch searched linearly for one parameter match"
);
js_checker!(
    BulkFetchLinearScanJavaScriptChecker,
    "bulk-fetch-linear-scan-javascript",
    Language::JavaScript,
    &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"],
    "flags a bulk `list*`/`getAll*` fetch searched linearly for one parameter match"
);

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![
        Box::new(BulkFetchLinearScanTypeScriptChecker),
        Box::new(BulkFetchLinearScanJavaScriptChecker),
    ])
}

fn check(name: &str, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
    if TestCodeProfile::for_path(file).is_some_and(|p| p.is_test_file(file)) {
        return Ok(Vec::new());
    }
    let tree = ctx
        .tree
        .with_context(|| format!("{name} requires a parsed tree"))?;
    let mut findings = Vec::new();
    walk_preorder(tree.root_node(), &mut |node| {
        if FUNCTION_KINDS.contains(&node.kind())
            && let Some((line, fetch)) = scan_function(node, ctx.source)
        {
            findings.push(Finding {
                line,
                message: format!(
                    "{name}: `{fetch}` is fetched in bulk and searched linearly for one \
                     parameter match; if a keyed lookup exists, query by that key, otherwise \
                     (data already in memory) ignore with `kibitzer:ignore {name}` \
                     (kibitzer explain {name})"
                ),
            });
        }
        true
    });
    Ok(findings)
}

fn text<'a>(node: Node, source: &'a str) -> &'a str {
    node.utf8_text(source.as_bytes()).unwrap_or("")
}

/// The bulk callee name behind `node`, a call or a variable bound to one in `vars`, seen
/// through `await`, `!`, `as`, parentheses and `.filter(..)`.
fn bulk_source<'a>(
    mut node: Node,
    source: &'a str,
    vars: &[(&'a str, &'a str)],
) -> Option<&'a str> {
    loop {
        match node.kind() {
            "await_expression"
            | "non_null_expression"
            | "parenthesized_expression"
            | "as_expression"
            | "satisfies_expression" => node = node.named_child(0)?,
            "identifier" => {
                let var = text(node, source);
                return vars.iter().find(|(v, _)| *v == var).map(|(_, f)| *f);
            }
            "call_expression" => {
                let func = node.child_by_field_name("function")?;
                let (name, receiver) = match func.kind() {
                    "identifier" => (text(func, source), None),
                    "member_expression" => (
                        text(func.child_by_field_name("property")?, source),
                        func.child_by_field_name("object"),
                    ),
                    _ => return None,
                };
                if SPEC.is_bulk_name(name) {
                    return Some(name);
                }
                if !SPEC.is_passthrough_method(name) {
                    return None;
                }
                node = receiver?;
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
    /// `item.field === param` (or `item['field']`) in either order, `item` being the element binding.
    fn matches_key(&self, mut cond: Node, item: &str) -> bool {
        while cond.kind() == "parenthesized_expression" {
            let Some(inner) = cond.named_child(0) else {
                return false;
            };
            cond = inner;
        }
        if cond.kind() != "binary_expression"
            || cond
                .child_by_field_name("operator")
                .is_none_or(|o| !matches!(text(o, self.source), "===" | "=="))
        {
            return false;
        }
        let side = |field| {
            cond.child_by_field_name(field)
                .map(|n| text(n, self.source))
        };
        let (Some(left), Some(right)) = (side("left"), side("right")) else {
            return false;
        };
        let of_item = |s: &str| {
            s.strip_prefix(item)
                .is_some_and(|rest| rest.starts_with(['.', '?', '[']))
        };
        let of_param = |s: &str| {
            self.params
                .contains(&s.split(['.', '?', '[']).next().unwrap_or(s))
        };
        (of_item(left) && of_param(right)) || (of_item(right) && of_param(left))
    }

    /// `xs.find(u => u.id === id)` (also `findIndex`).
    fn find_call(&self, call: Node) -> Option<(usize, &'a str)> {
        let func = call.child_by_field_name("function")?;
        if func.kind() != "member_expression" {
            return None;
        }
        let property = func.child_by_field_name("property")?;
        if !SPEC.is_find_method(text(property, self.source)) {
            return None;
        }
        let fetch = bulk_source(
            func.child_by_field_name("object")?,
            self.source,
            &self.bulk_vars,
        )?;
        let callback = call.child_by_field_name("arguments")?.named_child(0)?;
        if !matches!(callback.kind(), "arrow_function" | "function_expression") {
            return None;
        }
        let item = callback_item(callback, self.source)?;
        let mut body = callback.child_by_field_name("body")?;
        if body.kind() == "statement_block" {
            let ret = body
                .named_child(0)
                .filter(|s| s.kind() == "return_statement")?;
            body = ret.named_child(0)?;
        }
        self.matches_key(body, item)
            .then(|| (property.start_position().row + 1, fetch))
    }

    /// `for (const u of xs) { if (u.id === id) return u; }`.
    fn for_of(&self, node: Node) -> Option<(usize, &'a str)> {
        if text(node.child_by_field_name("operator")?, self.source) != "of" {
            return None;
        }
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
            if FUNCTION_KINDS.contains(&n.kind()) {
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

    /// A rebind shadows the earlier fetch unless it is a pure pass-through of it.
    fn rebind(&mut self, target: Node, value: Option<Node>) {
        let rebound = value.and_then(|v| bulk_source(v, self.source, &self.bulk_vars));
        let source = self.source;
        walk_preorder(target, &mut |p| {
            if matches!(
                p.kind(),
                "identifier" | "shorthand_property_identifier_pattern"
            ) {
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

/// Whether `node` holds a `return`, or a `break` that is not captured by a nested loop or
/// `switch`; a nested function's `return` leaves that function, not the scan.
fn exits_scan(node: Node, nested_breakable: bool) -> bool {
    let kind = node.kind();
    if FUNCTION_KINDS.contains(&kind) {
        return false;
    }
    if SPEC.is_exit_kind(kind) && (kind != "break_statement" || !nested_breakable) {
        return true;
    }
    let nested = nested_breakable || BREAKABLE_KINDS.contains(&kind);
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| exits_scan(c, nested))
}

/// The element parameter of a single-argument callback.
fn callback_item<'a>(callback: Node, source: &'a str) -> Option<&'a str> {
    let first = match callback.child_by_field_name("parameter") {
        Some(p) => p,
        None => callback.child_by_field_name("parameters")?.named_child(0)?,
    };
    let ident = match first.kind() {
        "identifier" => first,
        "required_parameter" => first.child_by_field_name("pattern")?,
        _ => return None,
    };
    (ident.kind() == "identifier").then(|| text(ident, source))
}

/// Parameter names of `func`.
fn param_names<'a>(func: Node, source: &'a str) -> Vec<&'a str> {
    if let Some(p) = func.child_by_field_name("parameter") {
        return vec![text(p, source)];
    }
    let Some(params) = func.child_by_field_name("parameters") else {
        return Vec::new();
    };
    let mut cursor = params.walk();
    params
        .named_children(&mut cursor)
        .filter_map(|p| match p.kind() {
            "identifier" => Some(p),
            "required_parameter" | "optional_parameter" => p.child_by_field_name("pattern"),
            "assignment_pattern" => p.child_by_field_name("left"),
            _ => None,
        })
        .filter(|p| p.kind() == "identifier")
        .map(|p| text(p, source))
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
        if FUNCTION_KINDS.contains(&kind) {
            return false;
        }
        match kind {
            "variable_declarator" => {
                if let Some(name) = n.child_by_field_name("name") {
                    scan.rebind(name, n.child_by_field_name("value"));
                }
            }
            "assignment_expression" => {
                if let Some(left) = n.child_by_field_name("left") {
                    scan.rebind(left, n.child_by_field_name("right"));
                }
            }
            "call_expression" => found = found.or_else(|| scan.find_call(n)),
            k if SPEC.is_loop_kind(k) => found = found.or_else(|| scan.for_of(n)),
            _ => {}
        }
        found.is_none()
    });
    found
}

#[cfg(test)]
#[path = "bulk_fetch_js_tests.rs"]
mod tests;
