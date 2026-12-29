use std::path::Path;

use anyhow::Result;
use tree_sitter::{Node, Tree};

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::error_idiom::{self, ErrorIdiom, Site};

/// Flags a Kotlin `catch` block with no statement and no comment, and a `runCatching { }` call
/// whose `Result` is dropped (used as a statement, so a failure is captured and never read).
///
/// A catch parameter named `ignore`/`ignored`/`unused`/`expected`/`suppressed` or starting with
/// `_` counts as self-documenting. `runCatching` whose value is chained, assigned, passed or
/// returned (including as a lambda's last expression) is out of scope.
pub struct KotlinIgnoredError;

const NAME: &str = "kotlin-ignored-error";

const JUSTIFIED_NAMES: &[&str] = &["ignore", "ignored", "unused", "expected", "suppressed"];

const EMPTY_CATCH_MESSAGE: &str = "empty catch block silently swallows the exception \u{2014} handle it, log it, or add a comment explaining why it's safe to ignore";
const DROPPED_RESULT_MESSAGE: &str = "`runCatching` result is dropped, so a failure is captured and never read \u{2014} use `onFailure`, `getOrThrow`, or a plain try/catch";

impl Checker for KotlinIgnoredError {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags empty Kotlin catch blocks and `runCatching` results that are dropped"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Kotlin)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.kt", "**/*.kts"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        error_idiom::scan(self, file, ctx)
    }
}

impl ErrorIdiom for KotlinIgnoredError {
    fn name(&self) -> &'static str {
        NAME
    }

    fn recognize(&self, _file: &Path, tree: &Tree, source: &str) -> Vec<Site> {
        let src = source.as_bytes();
        let mut sites = Vec::new();
        crate::tree_walk::walk_preorder(tree.root_node(), &mut |n| {
            match n.kind() {
                "catch_block" if is_empty_unjustified_catch(n, src) => {
                    sites.push(Site::at(n, EMPTY_CATCH_MESSAGE));
                }
                "call_expression" if is_dropped_run_catching(n, src) => {
                    sites.push(Site::at(n, DROPPED_RESULT_MESSAGE));
                }
                _ => {}
            }
            true
        });
        sites
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(KotlinIgnoredError)])
}

fn is_empty_unjustified_catch(catch: Node, src: &[u8]) -> bool {
    let mut cursor = catch.walk();
    let block = catch
        .named_children(&mut cursor)
        .find(|c| c.kind() == "block");
    let Some(block) = block else {
        return false;
    };
    if block.named_child_count() != 0 {
        return false;
    }
    let mut cursor = catch.walk();
    let justified = catch
        .named_children(&mut cursor)
        .find(|p| p.kind() == "identifier")
        .and_then(|p| p.utf8_text(src).ok())
        .is_some_and(|name| {
            name.starts_with('_') || JUSTIFIED_NAMES.iter().any(|j| name.eq_ignore_ascii_case(j))
        });
    !justified
}

/// A bare `runCatching { .. }` call whose value is unused: a statement before the end of a
/// block or lambda, or the last one of a block whose own `if`/`when`/`try` is such a statement.
fn is_dropped_run_catching(call: Node, src: &[u8]) -> bool {
    let is_run_catching = call
        .named_child(0)
        .is_some_and(|f| f.kind() == "identifier" && f.utf8_text(src) == Ok("runCatching"));
    is_run_catching && value_unused(call)
}

fn has_later_statement(node: Node) -> bool {
    let mut next = node.next_named_sibling();
    while next.is_some_and(|n| n.kind().ends_with("comment")) {
        next = next.and_then(|n| n.next_named_sibling());
    }
    next.is_some()
}

/// Whether the value of expression `node` is discarded. Unknown contexts count as used, so the
/// check stays quiet where a consumed `if`/`when`/`try` result could be reached.
fn value_unused(node: Node) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        "lambda_literal" => has_later_statement(node),
        "if_expression" if node.kind() == "if_expression" => value_unused(parent),
        "block" => {
            has_later_statement(node)
                || parent.parent().is_some_and(|owner| match owner.kind() {
                    "function_body" | "finally_block" => true,
                    "if_expression" | "try_expression" => value_unused(owner),
                    "catch_block" | "when_entry" => owner.parent().is_some_and(value_unused),
                    _ => false,
                })
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_kotlin_source;

    fn lines(src: &str) -> Vec<usize> {
        check_kotlin_source(&KotlinIgnoredError, src)
            .unwrap()
            .iter()
            .map(|f| f.line)
            .collect()
    }

    #[test]
    fn flags_empty_catch_with_exact_line_and_message() {
        let findings = check_kotlin_source(
            &KotlinIgnoredError,
            "fun f() {\n  try {\n    a()\n  } catch (e: Exception) {\n  }\n}\n",
        )
        .unwrap();
        assert_eq!(
            findings,
            vec![Finding {
                line: 4,
                message: EMPTY_CATCH_MESSAGE.into()
            }]
        );
    }

    #[test]
    fn flags_dropped_run_catching() {
        assert_eq!(
            lines("fun f() {\n  a()\n  runCatching { b() }\n}\n"),
            vec![3]
        );
        assert_eq!(
            lines("fun f() {\n  xs.forEach {\n    runCatching { b() }\n    c()\n  }\n}\n"),
            vec![3]
        );
    }

    #[test]
    fn flags_dropped_run_catching_in_statement_position_branches() {
        for src in [
            "fun f(x: Boolean) { if (x) { runCatching { a() } } else { b() } }",
            "fun f(x: Boolean) { if (x) { b() } else if (y) { runCatching { a() } } }",
            "fun f() { try { runCatching { a() } } catch (e: Exception) { log(e) } }",
            "fun f() { try { a() } catch (e: Exception) { runCatching { b() } } }",
            "fun f() { try { a() } finally { runCatching { c() } } }",
            "fun f(x: Int) { when (x) { 1 -> { runCatching { a() } } else -> { b() } } }",
        ] {
            assert_eq!(lines(src).len(), 1, "{src}");
        }
    }

    #[test]
    fn annotated_catch_parameter_keeps_its_justified_name() {
        assert!(lines("fun f() { try { a() } catch (@Foo _e: Exception) { } }").is_empty());
        assert_eq!(
            lines("fun f() { try { a() } catch (@Foo e: Exception) { } }").len(),
            1
        );
    }

    #[test]
    fn trailing_comment_after_run_catching_lambda_value_is_not_a_statement() {
        assert!(lines("fun f() { xs.forEach { runCatching { a() } // done\n } }").is_empty());
        assert!(lines("fun f() { xs.forEach { runCatching { a() } /* done */ } }").is_empty());
    }

    #[test]
    fn globs_cover_scripts() {
        assert_eq!(KotlinIgnoredError.file_globs(), ["**/*.kt", "**/*.kts"]);
    }

    #[test]
    fn allows_run_catching_whose_branch_value_is_used() {
        for src in [
            "fun f(x: Boolean) = if (x) { runCatching { a() } } else { runCatching { b() } }",
            "fun f(x: Int) = when (x) { 1 -> { runCatching { a() } } else -> { runCatching { b() } } }",
            "fun f(): Result<Int> { return try { runCatching { a() } } finally { c() } }",
            "fun f(x: Boolean) { val r = if (x) { runCatching { a() } } else { runCatching { b() } } }",
            "fun f(x: Boolean) { val r = if (x) { b() } else if (y) { runCatching { a() } } else { c() } }",
            "fun f() = try { a() } catch (e: Exception) { runCatching { b() } }",
        ] {
            assert!(lines(src).is_empty(), "{src}");
        }
    }

    #[test]
    fn allows_explained_handled_and_used_results() {
        for src in [
            "fun f() { try { a() } catch (e: Exception) { /* best effort */ } }",
            "fun f() { try { a() } catch (e: Exception) { // fine\n } }",
            "fun f() { try { a() } catch (e: Exception) { log(e) } }",
            "fun f() { try { a() } catch (ignored: Exception) { } }",
            "fun f() { try { a() } catch (_e: Exception) { } }",
            "fun f() { val r = runCatching { a() } }",
            "fun f() { runCatching { a() }.onFailure { log(it) } }",
            "fun f() { runCatching { a() }.getOrNull() }",
            "fun f() { xs.forEach { runCatching { a() } } }",
            "fun f() = runCatching { a() }",
            "fun f(): Result<Int> { return runCatching { a() } }",
            "fun f() { g(runCatching { a() }) }",
            "fun f() { other { a() } }",
        ] {
            assert!(lines(src).is_empty(), "{src}");
        }
    }

    #[test]
    fn missing_tree_error_names_the_check() {
        let ctx = CheckContext {
            source: "",
            tree: None,
        };
        let err = KotlinIgnoredError
            .check(Path::new("X.kt"), &ctx)
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "kotlin-ignored-error checker requires a parsed tree"
        );
    }
}
