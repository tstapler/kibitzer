use std::path::Path;

use anyhow::Result;
use tree_sitter::{Node, Tree};

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::error_idiom::{self, ErrorIdiom, Site};
use crate::node_kind::JavaKind;

/// Flags a Java `catch` block with no statements and no comment explaining why the
/// exception is being swallowed — the Java shape of the same "silently ignoring an
/// error signal" problem `go-ignored-error` targets for Go's `result, _ := f()`.
/// Deliberately narrow: only a truly empty catch body is flagged (matching this
/// codebase's other narrow-heuristic checkers, e.g. `go-error-context`'s doc comment
/// on avoiding false positives) — a catch block that logs, rethrows, or does anything
/// else is out of scope, even if that handling is itself questionable.
///
/// A catch parameter named (case-insensitively) `ignore`/`ignored`/`unused`/
/// `expected`/`suppressed` is treated as self-documenting, the same way Go's blank
/// `_` identifier signals "deliberately discarded" without needing a comment too —
/// this convention alone accounted for 44% of raw hits in a `docs/backtest-repos.md`
/// run against `apache/cassandra` (2026-09-11), so it's load-bearing for precision,
/// not a cosmetic nicety.
pub struct IgnoredErrorChecker;

const NAME: &str = "java-ignored-error";

const JUSTIFIED_NAMES: &[&str] = &["ignore", "ignored", "unused", "expected", "suppressed"];

impl Checker for IgnoredErrorChecker {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags empty Java catch blocks with no comment explaining why the exception is swallowed"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Java)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.java"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        error_idiom::scan(self, file, ctx)
    }
}

impl ErrorIdiom for IgnoredErrorChecker {
    fn name(&self) -> &'static str {
        NAME
    }

    fn recognize(&self, _file: &Path, tree: &Tree, source: &str) -> Vec<Site> {
        let mut sites = Vec::new();
        walk(tree.root_node(), source.as_bytes(), &mut sites);
        sites
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(IgnoredErrorChecker)])
}

fn is_comment(node: Node) -> bool {
    matches!(
        JavaKind::of(node),
        JavaKind::LineComment | JavaKind::BlockComment
    )
}

/// True if `catch_clause`'s bound exception variable is named (case-insensitively)
/// one of `JUSTIFIED_NAMES` — see this module's doc comment for why that counts as
/// justification on its own, without a comment.
fn has_justified_name(catch_clause: Node, src: &[u8]) -> bool {
    catch_clause
        .named_child(0)
        .filter(|n| JavaKind::of(*n) == JavaKind::CatchFormalParameter)
        .and_then(|param| param.child_by_field_name("name"))
        .and_then(|name| name.utf8_text(src).ok())
        .is_some_and(|name| {
            JUSTIFIED_NAMES
                .iter()
                .any(|justified| name.eq_ignore_ascii_case(justified))
        })
}

/// Leading verbs of cleanup/report calls. A name qualifies as a whole word list: the verb alone
/// (`close()`), or the verb followed only by words from `BEST_EFFORT_NOUNS`
/// (`closeQuietly`, `deleteTempFile`, `reportError`). `login`, `stopAndSave`,
/// `deleteAllUserData` and `cancelOrder` are not cleanup and do not qualify.
const BEST_EFFORT_VERBS: &[&str] = &[
    "close", "release", "cleanup", "abort", "rollback", "delete", "discard", "cancel", "shutdown",
    "stop", "unlock", "dispose", "destroy", "report", "log",
];

const BEST_EFFORT_NOUNS: &[&str] = &[
    "quietly",
    "silently",
    "quiet",
    "resource",
    "resources",
    "connection",
    "stream",
    "reader",
    "writer",
    "channel",
    "socket",
    "file",
    "temp",
    "tmp",
    "lock",
    "session",
    "transaction",
    "executor",
    "pool",
    "error",
    "exception",
    "throwable",
    "failure",
    "warning",
];

/// Whole-name cleanup/report calls that are not `verb + noun` shaped.
const BEST_EFFORT_NAMES: &[&str] = &[
    "addsuppressed",
    "onexception",
    "onerror",
    "inspectthrowable",
    "trace",
    "debug",
    "info",
    "warn",
    "warning",
    "error",
    "fatal",
    "severe",
];

fn camel_words(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        current.push(c.to_ascii_lowercase());
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn is_best_effort_name(name: &str) -> bool {
    if BEST_EFFORT_NAMES.contains(&name.to_ascii_lowercase().as_str()) {
        return true;
    }
    let words = camel_words(name);
    words.split_first().is_some_and(|(verb, rest)| {
        BEST_EFFORT_VERBS.contains(&verb.as_str())
            && rest.iter().all(|w| BEST_EFFORT_NOUNS.contains(&w.as_str()))
    })
}

/// True if every statement of the try body is a call to a cleanup/report-like method
/// (`close()`, `release()`, `addSuppressed(..)`, `onException(..)`, `log*(..)`, `abort()`,
/// `delete*()`), or the try has resources and an empty body (an implicit `close()`).
fn is_best_effort_try(try_statement: Node, src: &[u8]) -> bool {
    let Some(body) = try_statement.child_by_field_name("body") else {
        return false;
    };
    let mut cursor = body.walk();
    let statements: Vec<Node> = body
        .named_children(&mut cursor)
        .filter(|n| !is_comment(*n))
        .collect();
    if statements.is_empty() {
        return try_statement.child_by_field_name("resources").is_some();
    }
    statements.iter().all(|statement| {
        JavaKind::of(*statement) == JavaKind::ExpressionStatement
            && statement
                .named_child(0)
                .filter(|call| JavaKind::of(*call) == JavaKind::MethodInvocation)
                .and_then(|call| call.child_by_field_name("name"))
                .and_then(|name| name.utf8_text(src).ok())
                .is_some_and(is_best_effort_name)
    })
}

/// True if the empty `catch` guards a best-effort cleanup/report call (see
/// `is_best_effort_try`) and sits inside another `catch` body or a `finally` block of the same
/// method: a last-resort call while an error is already being handled, where a second failure
/// has nowhere further to go. Any other call there (`writeData()`, `commit()`) is a real
/// failure that is lost, so it still fires.
fn is_nested_in_error_handling(node: Node, src: &[u8]) -> bool {
    let Some(try_statement) = node.parent() else {
        return false;
    };
    if !is_best_effort_try(try_statement, src) {
        return false;
    }
    let mut child = try_statement;
    while let Some(parent) = child.parent() {
        match JavaKind::of(parent) {
            JavaKind::MethodDeclaration
            | JavaKind::ConstructorDeclaration
            | JavaKind::LambdaExpression => return false,
            JavaKind::FinallyClause | JavaKind::CatchClause => return true,
            _ => {}
        }
        child = parent;
    }
    false
}

fn walk(node: Node, src: &[u8], sites: &mut Vec<Site>) {
    crate::tree_walk::walk_preorder(node, &mut |n| {
        check_catch_clause(n, src, sites);
        true
    });
}

fn check_catch_clause(node: Node, src: &[u8], sites: &mut Vec<Site>) {
    if JavaKind::of(node) != JavaKind::CatchClause {
        return;
    }
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    let mut cursor = body.walk();
    let mut statement_count = 0usize;
    let mut has_comment = false;
    for child in body.named_children(&mut cursor) {
        if is_comment(child) {
            has_comment = true;
        } else {
            statement_count += 1;
        }
    }
    if statement_count == 0
        && !has_comment
        && !has_justified_name(node, src)
        && !is_nested_in_error_handling(node, src)
    {
        sites.push(Site::at(
            node,
            "empty catch block silently swallows the exception — handle it, log \
             it, or add a comment explaining why it's safe to ignore",
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_source(src: &str) -> Result<Vec<Finding>> {
        crate::test_support::check_java_source(&IgnoredErrorChecker, src)
    }

    #[test]
    fn findings_have_exact_lines_messages_and_source_order() {
        let findings = check_source(
            "class Foo {\n  void bar() {\n    try { a(); }\n    catch (IOException e)\n    {\n    }\n    try { b(); } catch (RuntimeException e) { }\n  }\n}\n",
        )
        .unwrap();
        let msg = "empty catch block silently swallows the exception \u{2014} handle it, log it, or add a comment explaining why it's safe to ignore";
        assert_eq!(
            findings,
            vec![
                Finding {
                    line: 4,
                    message: msg.into()
                },
                Finding {
                    line: 7,
                    message: msg.into()
                },
            ]
        );
    }

    #[test]
    fn missing_tree_error_names_the_check() {
        let ctx = CheckContext {
            source: "",
            tree: None,
        };
        let err = IgnoredErrorChecker
            .check(Path::new("X.java"), &ctx)
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "java-ignored-error checker requires a parsed tree"
        );
    }

    #[test]
    fn allows_empty_catch_nested_in_a_catch_body() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (Throwable t) { try { report(t); } catch (Throwable t2) { } } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn allows_empty_catch_nested_in_a_finally_block() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } finally { try { close(); } catch (IOException e) { } } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn flags_empty_catch_around_a_real_call_nested_in_error_handling() {
        for src in [
            "class Foo { void bar() { try { a(); } finally { try { writeData(); } catch (IOException e) { } } } }",
            "class Foo { void bar() { try { a(); } catch (E e) { try { commit(); } catch (SQLException x) { } } } }",
            "class Foo { void bar() { try { a(); } finally { try { close(); writeData(); } catch (IOException e) { } } } }",
        ] {
            assert_eq!(check_source(src).unwrap().len(), 1, "{src}");
        }
    }

    #[test]
    fn allows_empty_catch_around_cleanup_calls_nested_in_error_handling() {
        for body in [
            "release();",
            "t.addSuppressed(x);",
            "listener.onException(t);",
            "log.warn(\"x\", t);",
            "abort();",
            "deleteTempFile();",
        ] {
            let src = format!(
                "class Foo {{ void bar() {{ try {{ a(); }} catch (Throwable t) {{ try {{ {body} }} catch (Throwable x) {{ }} }} }} }}"
            );
            assert!(check_source(&src).unwrap().is_empty(), "{body}");
        }
    }

    #[test]
    fn matches_whole_cleanup_verbs_not_prefixes() {
        for call in [
            "login(u)",
            "stopAndSave()",
            "deleteAllUserData()",
            "cancelOrder(o)",
            "closet()",
        ] {
            let src = format!(
                "class Foo {{ void bar() {{ try {{ a(); }} finally {{ try {{ {call}; }} catch (IOException e) {{ }} }} }} }}"
            );
            assert_eq!(check_source(&src).unwrap().len(), 1, "{call}");
        }
        for call in [
            "closeQuietly(s)",
            "deleteTempFile()",
            "reportError(t)",
            "close()",
            "logError(t)",
        ] {
            let src = format!(
                "class Foo {{ void bar() {{ try {{ a(); }} finally {{ try {{ {call}; }} catch (IOException e) {{ }} }} }} }}"
            );
            assert!(check_source(&src).unwrap().is_empty(), "{call}");
        }
    }

    #[test]
    fn allows_empty_catch_of_try_with_resources_in_a_finally() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } finally { try (Res r = open()) { } catch (IOException e) { } } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn flags_empty_catch_in_a_constructor_of_a_class_declared_in_a_finally() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } finally { class L { L() { try { close(); } catch (IOException e) { } } } } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn flags_empty_catch_in_the_try_body_of_an_outer_catch() {
        let findings = check_source(
            "class Foo { void bar() { try { try { a(); } catch (IOException e) { } } catch (Throwable t) { log(t); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn flags_empty_catch_in_a_lambda_declared_inside_a_catch() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (Throwable t) { run(() -> { try { b(); } catch (IOException e) { } }); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn flags_empty_catch_block() {
        let findings = check_source(
            "class Foo { void bar() { try { doThing(); } catch (IOException e) { } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn allows_empty_catch_block_with_ignore_named_parameter() {
        let findings = check_source(
            "class Foo { void bar() { try { doThing(); } catch (IOException ignore) { } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn allows_empty_catch_block_with_ignored_named_parameter_case_insensitively() {
        let findings = check_source(
            "class Foo { void bar() { try { doThing(); } catch (IOException Ignored) { } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn still_flags_empty_catch_block_with_unrelated_short_name() {
        // "ie" isn't in JUSTIFIED_NAMES — a short variable name alone isn't a
        // recognized justification convention, only the specific listed names are.
        let findings = check_source(
            "class Foo { void bar() { try { doThing(); } catch (IOException ie) { } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn allows_empty_catch_block_with_interior_comment() {
        let findings = check_source(
            "class Foo { void bar() { try { doThing(); } catch (IOException e) { \
             // intentionally ignored: best-effort cleanup\n } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn allows_empty_catch_block_with_trailing_comment() {
        let findings = check_source(
            "class Foo { void bar() { try { doThing(); } catch (IOException e) { // ignored\n } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn does_not_flag_catch_that_handles_the_exception() {
        let findings = check_source(
            "class Foo { void bar() { try { doThing(); } catch (IOException e) { log.warn(e); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn does_not_flag_catch_that_rethrows() {
        let findings = check_source(
            "class Foo { void bar() { try { doThing(); } catch (IOException e) { throw e; } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn flags_multiple_empty_catch_blocks() {
        let findings = check_source(
            "class Foo { void bar() { \
             try { a(); } catch (IOException e) { } \
             try { b(); } catch (SQLException e) { } \
             } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 2);
    }

    #[test]
    fn empty_file_produces_no_findings() {
        let findings = check_source("class Foo { }").unwrap();
        assert!(findings.is_empty());
    }
}
