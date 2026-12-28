//! `bulk-fetch-linear-scan-rust`: Rust sibling of `go-bulk-fetch-linear-scan`. A
//! `list*`/`get_all*`/`find_all*`/`fetch_all*`/`load_all*` result searched for one element that
//! matches a function parameter. Backtest: docs/bulk-fetch-linear-scan-rust-false-positives.md.

use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use super::bulk_fetch_core::{BulkFetchSpec, NameStyle};
use super::rust_common::{callee_last_segment, in_test_code, is_test_path, text};
use super::rust_errors::{FindingParts, MessageBuilder};
use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::rust_syntax::is_generated_rust;
use crate::tree_walk::walk_preorder;

const NAME: &str = "bulk-fetch-linear-scan-rust";

/// `non_fetch` segments mark a conversion or filesystem listing, not a fetch
/// (`list_to_vec`, `list_from_iter`, `list_dir`).
const SPEC: BulkFetchSpec = BulkFetchSpec {
    prefixes: &["list", "get_all", "find_all", "fetch_all", "load_all"],
    name_style: NameStyle::SnakeSegments {
        non_fetch: &["to", "into", "as", "from", "dir", "dirs"],
    },
    loop_kinds: &["for_expression"],
    exit_kinds: &["return_expression", "break_expression"],
    find_methods: &["find", "position"],
    passthrough_methods: &[
        "unwrap",
        "expect",
        "ok",
        "iter",
        "into_iter",
        "filter",
        "context",
    ],
};

pub struct BulkFetchLinearScanRustChecker;

impl Checker for BulkFetchLinearScanRustChecker {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags a bulk `list*`/`get_all*` fetch searched linearly for one parameter match"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Rust)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.rs"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if is_test_path(file) || is_generated_rust(ctx.source) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("bulk-fetch-linear-scan-rust requires a parsed tree")?;
        let mut messages = MessageBuilder::default();
        let mut findings = Vec::new();
        walk_preorder(tree.root_node(), &mut |node| {
            if node.kind() == "function_item"
                && !in_test_code(node, ctx.source)
                && let Some((line, fetch)) = scan_function(node, ctx.source)
            {
                findings.push(Finding {
                    line,
                    message: messages.build(&FindingParts {
                        check: NAME,
                        symbol: &format!("`{fetch}`"),
                        line,
                        problem: "a bulk result is searched linearly for one match",
                        fix: "if a keyed lookup exists, query by that key; otherwise (data already in memory) ignore with `kibitzer:ignore`",
                    }),
                });
            }
            true
        });
        Ok(findings)
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(BulkFetchLinearScanRustChecker)])
}

/// The bulk callee name behind `node`, a call or a variable bound to one in `vars`, seen
/// through `?`, `.await`, `&`, `*`, `.unwrap()`, `.expect()` and iterator adapters.
fn bulk_source<'a>(
    mut node: Node,
    source: &'a str,
    vars: &[(&'a str, &'a str)],
) -> Option<&'a str> {
    loop {
        match node.kind() {
            "try_expression" | "await_expression" | "reference_expression" | "unary_expression" => {
                node = node.named_child(node.named_child_count().checked_sub(1)? as u32)?;
            }
            "identifier" => {
                let var = text(node, source);
                return vars.iter().find(|(v, _)| *v == var).map(|(_, f)| *f);
            }
            "call_expression" => {
                let func = node.child_by_field_name("function")?;
                let name = callee_last_segment(text(func, source));
                if SPEC.is_bulk_name(name) {
                    return Some(name);
                }
                if !SPEC.is_passthrough_method(name) || func.kind() != "field_expression" {
                    return None;
                }
                node = func.child_by_field_name("value")?;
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
    /// `item.field == param` in either order, `item` being the element binding.
    fn matches_key(&self, cond: Node, item: &str) -> bool {
        if cond.kind() != "binary_expression"
            || cond
                .child_by_field_name("operator")
                .is_none_or(|o| text(o, self.source) != "==")
        {
            return false;
        }
        let side = |field| {
            cond.child_by_field_name(field)
                .map(|n| text(n, self.source).trim_start_matches(['&', '*']))
        };
        let (Some(left), Some(right)) = (side("left"), side("right")) else {
            return false;
        };
        let of_item = |s: &str| {
            s.strip_prefix(item)
                .is_some_and(|rest| rest.starts_with('.'))
        };
        let of_param = |s: &str| self.params.contains(&s.split('.').next().unwrap_or(s));
        (of_item(left) && of_param(right)) || (of_item(right) && of_param(left))
    }

    /// `xs.iter().find(|x| x.id == id)` (also `position`, `any` is left alone).
    fn find_call(&self, call: Node) -> Option<(usize, &'a str)> {
        let func = call.child_by_field_name("function")?;
        if func.kind() != "field_expression" {
            return None;
        }
        let field = func.child_by_field_name("field")?;
        if !SPEC.is_find_method(text(field, self.source)) {
            return None;
        }
        let value = func.child_by_field_name("value")?;
        let fetch = bulk_source(value, self.source, &self.bulk_vars)?;
        let closure = call.child_by_field_name("arguments")?.named_child(0)?;
        if closure.kind() != "closure_expression" {
            return None;
        }
        let params = text(closure.child_by_field_name("parameters")?, self.source);
        let item = params.trim_matches('|').split(':').next()?;
        let item = item.trim().trim_start_matches(['&', ' ']);
        self.matches_key(closure.child_by_field_name("body")?, item)
            .then(|| (field.start_position().row + 1, fetch))
    }

    /// `for x in xs { if x.id == id { return .. } }`.
    fn for_loop(&self, node: Node) -> Option<(usize, &'a str)> {
        let value = node.child_by_field_name("value")?;
        let fetch = bulk_source(value, self.source, &self.bulk_vars)?;
        let item = text(node.child_by_field_name("pattern")?, self.source);
        let mut hit = false;
        walk_preorder(node.child_by_field_name("body")?, &mut |n| {
            if n.kind() == "if_expression"
                && let (Some(cond), Some(body)) = (
                    n.child_by_field_name("condition"),
                    n.child_by_field_name("consequence"),
                )
                && self.matches_key(cond, item)
            {
                walk_preorder(body, &mut |inner| {
                    hit |= SPEC.is_exit_kind(inner.kind());
                    !hit
                });
            }
            !hit
        });
        hit.then(|| (node.start_position().row + 1, fetch))
    }
}

/// Parameter names of `func`, `self` excluded.
fn param_names<'a>(func: Node, source: &'a str) -> Vec<&'a str> {
    let Some(params) = func.child_by_field_name("parameters") else {
        return Vec::new();
    };
    let mut cursor = params.walk();
    params
        .named_children(&mut cursor)
        .filter_map(|p| p.child_by_field_name("pattern"))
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
        match n.kind() {
            "function_item" => return false,
            "let_declaration" => {
                // A rebind shadows the earlier fetch unless it is a pure adapter of it.
                let rebound = n
                    .child_by_field_name("value")
                    .and_then(|v| bulk_source(v, source, &scan.bulk_vars));
                if let Some(pattern) = n.child_by_field_name("pattern") {
                    walk_preorder(pattern, &mut |p| {
                        if p.kind() == "identifier" {
                            let name = text(p, source);
                            scan.bulk_vars.retain(|(v, _)| *v != name);
                        }
                        true
                    });
                    if pattern.kind() == "identifier"
                        && let Some(fetch) = rebound
                    {
                        scan.bulk_vars.push((text(pattern, source), fetch));
                    }
                }
            }
            "call_expression" => found = found.or_else(|| scan.find_call(n)),
            kind if SPEC.is_loop_kind(kind) => found = found.or_else(|| scan.for_loop(n)),
            _ => {}
        }
        found.is_none()
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str) -> Vec<Finding> {
        crate::test_support::check_rust_source(&BulkFetchLinearScanRustChecker, src).unwrap()
    }

    #[test]
    fn bulk_fetch_rust_sees_through_expect_and_context() {
        for chain in [
            "repo.list_users().expect(\"x\")",
            "repo.list_users().context(\"x\")",
        ] {
            let found = run(&format!(
                "fn f(repo: &R, id: u64) -> Option<U> {{\n    let xs = {chain};\n    xs.iter().find(|u| u.id == id)\n}}"
            ));
            assert_eq!(found.len(), 1, "{chain}");
        }
    }

    #[test]
    fn bulk_fetch_rust_break_ends_the_scan_like_return() {
        let found = run(
            "fn f(repo: &R, id: u64) {\n    let xs = repo.list_users();\n    for u in xs {\n        if u.id == id {\n            break;\n        }\n    }\n}",
        );
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn bulk_fetch_rust_load_all_is_a_fetch_prefix_but_dirs_is_not() {
        let body = "{\n    let xs = NAME();\n    xs.iter().find(|u| u.id == id)\n}";
        let run_name = |name: &str| {
            run(&format!(
                "fn f(id: u64) -> Option<U> {}",
                body.replace("NAME", name)
            ))
        };
        assert_eq!(run_name("load_all_users").len(), 1);
        assert_eq!(run_name("list_dirs").len(), 0);
    }

    #[test]
    fn bulk_fetch_rust_flags_find_on_a_bound_fetch() {
        let found = run(
            "fn f(repo: &R, id: u64) -> Option<U> {\n    let xs = repo.list_users()?;\n    xs.into_iter().find(|u| u.id == id)\n}",
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line, 3);
        assert!(found[0].message.contains("`list_users`"));
    }

    #[test]
    fn bulk_fetch_rust_respects_shadowing() {
        for src in [
            "fn f(id: u64) { let x = list_users(); let x = other(); x.iter().find(|u| u.id == id); }",
            "fn f(id: u64) { let x = list_users(); let x = x.len_things(); x.iter().find(|u| u.id == id); }",
            "fn f(id: u64) { let x = list_users(); let (x, y) = pair(); x.iter().find(|u| u.id == id); }",
        ] {
            assert!(run(src).is_empty(), "{src}");
        }
        for src in [
            "fn f(id: u64) { let x = list_users(); let x = x.unwrap(); x.iter().find(|u| u.id == id); }",
            "fn f(id: u64) { let x = list_users(); let x = x.into_iter(); x.find(|u| u.id == id); }",
            "fn f(id: u64) { let (a, b) = pair(); let x = list_users(); x.iter().find(|u| u.id == id); }",
        ] {
            assert_eq!(run(src).len(), 1, "{src}");
        }
    }

    #[test]
    fn bulk_fetch_rust_flags_a_chained_fetch_and_a_for_loop() {
        for src in [
            "async fn f(id: u64) { get_all_users().await.iter().find(|u| id == u.id); }",
            "fn f(r: &R, name: &str) -> Option<U> {\n    let all = r.find_all().unwrap();\n    for u in &all {\n        if u.name == name { return Some(u.clone()); }\n    }\n    None\n}",
        ] {
            assert_eq!(run(src).len(), 1, "{src}");
        }
    }

    #[test]
    fn bulk_fetch_rust_is_silent_on_keyed_lookups_and_other_scans() {
        for src in [
            "fn f(m: &M, id: u64) { let xs = m.load_map(); xs.get(&id); }",
            "fn f(id: u64) { let xs = listen(); xs.iter().find(|u| u.id == id); }",
            "fn f(id: u64) { let xs = list_users(); xs.iter().find(|u| u.active); }",
            "fn f(id: u64) { let xs = list_users(); xs.iter().filter(|u| u.id == id).count(); }",
            "fn f() { let xs = list_users(); xs.iter().find(|u| u.id == 1); }",
        ] {
            assert!(run(src).is_empty(), "{src}");
        }
    }

    #[test]
    fn bulk_fetch_rust_follows_a_bound_fetch_through_chains_and_typed_closures() {
        for src in [
            "fn f(r: &R, id: u64) { let xs = r.list_users(); xs\n.iter()\n.find(|u| u.id == id); }",
            "fn f(r: &R, id: u64) { let xs = r.list_users(); xs.iter().filter(|u| u.ok).find(|u| u.id == id); }",
            "fn f(r: &R, id: u64) { r.list_users().iter().find(|u: &&U| u.id == id); }",
        ] {
            assert_eq!(run(src).len(), 1, "{src}");
        }
    }

    #[test]
    fn bulk_fetch_rust_needs_the_compared_value_to_be_a_parameter() {
        for src in [
            "fn f(r: &R, id: u64) { let want = pick(); let xs = r.list_users(); xs.iter().find(|u| u.id == want); }",
            "fn f(r: &R, id: u64) { let xs = r.list_users(); for u in &xs { if u.id == u.parent_id { return; } } }",
        ] {
            assert!(run(src).is_empty(), "{src}");
        }
    }

    #[test]
    fn bulk_fetch_rust_is_silent_on_conversion_and_directory_listing_names() {
        for name in [
            "list_to_vec",
            "list_into_map",
            "list_as_slice",
            "list_from_iter",
            "list_dir",
        ] {
            let src =
                format!("fn f(id: u64) {{ let x = {name}(); x.iter().find(|u| u.id == id); }}");
            assert!(run(&src).is_empty(), "{src}");
        }
        assert_eq!(
            run("fn f(id: u64) { let x = list_users_by_org(); x.iter().find(|u| u.id == id); }")
                .len(),
            1
        );
    }

    #[test]
    fn bulk_fetch_rust_sees_through_ok() {
        let src = "async fn f(id: u64) -> Option<U> {\n    let xs = fetch_all_items().await.ok()?;\n    xs.iter().position(|i| i.id == id)\n}";
        assert_eq!(run(src).len(), 1);
    }

    #[test]
    fn bulk_fetch_rust_message_hedges_the_fix() {
        let m = &run("fn f(id: u64) { list_u().iter().find(|u| u.id == id); }")[0].message;
        assert!(m.contains("if a keyed lookup exists"), "{m}");
        assert!(!m.contains("everything is fetched"), "{m}");
    }

    #[test]
    fn bulk_fetch_rust_ignores_a_for_loop_that_visits_every_match() {
        let src = "fn f(r: &R, id: u64) { let xs = r.list_users(); for u in &xs { if u.id == id { log(u); } } }";
        assert!(run(src).is_empty());
    }

    #[test]
    fn bulk_fetch_rust_skips_test_paths() {
        let src = "fn f(id: u64) { list_u().iter().find(|u| u.id == id); }";
        let at = |path| crate::checker::run_checker_configured(NAME, Path::new(path), src, None);
        assert_eq!(at("src/a.rs").unwrap().len(), 1);
        assert!(at("tests/a.rs").unwrap().is_empty());
    }

    #[test]
    fn bulk_fetch_rust_skips_test_code() {
        assert!(
            run("#[cfg(test)]\nmod t { fn f(id: u64) { list_u().iter().find(|u| u.id == id); } }")
                .is_empty()
        );
    }
}
