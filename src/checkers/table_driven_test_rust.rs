//! `table-driven-test-candidate-rust` (opt-in): Rust sibling of `go-table-driven-test-candidate`.
//! 3+ `#[test]` functions of one module that differ only in literal values. Backtest:
//! docs/table-driven-test-candidate-rust-false-positives.md.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use super::rust_common::{leading_attrs, text};
use super::rust_errors::{FindingParts, MessageBuilder};
use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::checkers::duplicate_code::MIN_OCCURRENCES;
use crate::rust_syntax::is_generated_rust;
use crate::tree_walk::walk_preorder;

const NAME: &str = "table-driven-test-candidate-rust";

/// Below this many tokens a repeated body is boilerplate, as in the Go checker.
const MIN_NORMALIZED_TOKENS: usize = 8;
const NAMES_SHOWN: usize = 5;

const LITERAL_KINDS: &[&str] = &[
    "integer_literal",
    "float_literal",
    "string_literal",
    "raw_string_literal",
    "char_literal",
    "boolean_literal",
];

pub struct TableDrivenTestRustChecker;

impl Checker for TableDrivenTestRustChecker {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags 3+ `#[test]` functions that differ only in literal values — a table-driven test candidate"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Rust)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.rs"]
    }

    fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if is_generated_rust(ctx.source) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("table-driven-test-candidate-rust requires a parsed tree")?;
        // Keyed by enclosing item too: tests in different modules test different things.
        let mut groups: HashMap<(usize, String), Vec<(&str, usize)>> = HashMap::new();
        walk_preorder(tree.root_node(), &mut |node| {
            if let Some((name, signature)) = test_signature(node, ctx.source) {
                let module = node.parent().map_or(0, |p| p.id());
                groups
                    .entry((module, signature))
                    .or_default()
                    .push((name, node.start_position().row + 1));
            }
            true
        });
        let mut groups: Vec<Vec<(&str, usize)>> = groups
            .into_values()
            .filter(|g| g.len() >= MIN_OCCURRENCES)
            .collect();
        groups.sort_by_key(|g| g.iter().map(|(_, line)| *line).max());
        let mut messages = MessageBuilder::default();
        Ok(groups
            .into_iter()
            .map(|g| to_finding(g, &mut messages))
            .collect())
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(TableDrivenTestRustChecker)])
}

fn to_finding(mut group: Vec<(&str, usize)>, messages: &mut MessageBuilder) -> Finding {
    group.sort_by_key(|(_, line)| *line);
    let line = group.last().map_or(1, |(_, line)| *line);
    let mut names: Vec<&str> = group.iter().take(NAMES_SHOWN).map(|(n, _)| *n).collect();
    let more = format!("+{} more", group.len().saturating_sub(NAMES_SHOWN));
    if group.len() > NAMES_SHOWN {
        names.push(&more);
    }
    let problem = format!("{} tests differ only in literal values", group.len());
    let message = messages.build(&FindingParts {
        check: NAME,
        symbol: &format!("`{}`", names.join(", ")),
        line,
        problem: &problem,
        fix: "use one test over a table of cases (a loop, `rstest` `#[case]`, or a `macro_rules!`)",
    });
    Finding { line, message }
}

/// `(name, attributes + signature + body with literals erased)` for a `#[test]` function.
fn test_signature<'a>(node: Node, source: &'a str) -> Option<(&'a str, String)> {
    if node.kind() != "function_item" {
        return None;
    }
    let attrs = leading_attrs(node, source);
    let is_test = attrs.split("#[").skip(1).any(|a| {
        let path = a.split(['(', ']']).next().unwrap_or("").trim();
        path == "test" || path.ends_with("::test")
    });
    if !is_test {
        return None;
    }
    let name = text(node.child_by_field_name("name")?, source);
    let body = node.child_by_field_name("body")?;
    let mut tokens = normalized_tokens(body, source);
    if tokens.len() < MIN_NORMALIZED_TOKENS {
        return None;
    }
    for field in ["parameters", "return_type"] {
        if let Some(part) = node.child_by_field_name(field) {
            tokens.extend(normalized_tokens(part, source));
        }
    }
    Some((name, format!("{attrs} {}", tokens.join(" "))))
}

fn normalized_tokens<'a>(node: Node, source: &'a str) -> Vec<&'a str> {
    let mut tokens = Vec::new();
    walk_preorder(node, &mut |n| {
        if LITERAL_KINDS.contains(&n.kind()) {
            tokens.push("<lit>");
            return false;
        }
        if !matches!(n.kind(), "line_comment" | "block_comment") && n.child_count() == 0 {
            tokens.push(text(n, source));
        }
        !matches!(n.kind(), "line_comment" | "block_comment")
    });
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str) -> Vec<Finding> {
        crate::test_support::check_rust_source(&TableDrivenTestRustChecker, src).unwrap()
    }

    fn case(name: &str, input: &str, want: u32) -> String {
        format!(
            "#[test]\nfn {name}() {{\n    let got = parse(\"{input}\");\n    assert_eq!(got, {want});\n}}\n"
        )
    }

    fn three() -> String {
        [case("a", "1", 1), case("b", "2", 2), case("c", "3", 3)].concat()
    }

    #[test]
    fn table_driven_rust_flags_three_tests_differing_in_literals() {
        let found = run(&format!("#[cfg(test)]\nmod tests {{\n{}}}\n", three()));
        assert_eq!(found.len(), 1);
        assert!(found[0].message.contains("`a, b, c`"));
        assert!(found[0].message.contains("3 tests"));
    }

    #[test]
    fn table_driven_rust_is_silent_on_two_tests_or_different_bodies() {
        assert!(run(&[case("a", "1", 1), case("b", "2", 2)].concat()).is_empty());
        let other = "#[test]\nfn c() {\n    let got = render(\"3\");\n    assert_eq!(got, 3);\n}\n";
        assert!(
            run(&[case("a", "1", 1), case("b", "2", 2), other.to_string()].concat()).is_empty()
        );
    }

    #[test]
    fn table_driven_rust_does_not_group_across_modules_or_attributes() {
        let split = format!(
            "mod x {{\n{}{}}}\nmod y {{\n{}}}\n",
            case("a", "1", 1),
            case("b", "2", 2),
            case("c", "3", 3)
        );
        assert!(run(&split).is_empty());
        let panics = case("c", "3", 3).replace("#[test]", "#[test]\n#[should_panic]");
        assert!(run(&[case("a", "1", 1), case("b", "2", 2), panics].concat()).is_empty());
    }

    #[test]
    fn table_driven_rust_ignores_non_tests_and_generated_files() {
        assert!(run(&three().replace("#[test]\n", "")).is_empty());
        assert!(run(&format!("// @generated\n{}", three())).is_empty());
    }
}
