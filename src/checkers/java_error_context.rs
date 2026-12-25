use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::node_kind::JavaKind;

/// Flags `catch (X e) { throw e; }` — a bare rethrow that discards the catch site's
/// context — but only in files that already demonstrate a `throw new
/// SomeException("...", e)` wrapping convention elsewhere. The Java shape of
/// `go-error-context`'s `if err != nil { return err }` heuristic: without a
/// same-file signal that the project wraps causes with a message, we can't tell
/// whether bare rethrows are intentional, so staying silent avoids false positives
/// in codebases that propagate exceptions unwrapped on purpose.
///
/// Advisory by default (wire it up with `"severity": "advisory"` in
/// `.kibitzer/inspect.json`): a style nudge, not a correctness bug, with the same
/// deliberately narrow scope as `go-error-context` — see that checker's module doc
/// for the class of gaps (multi-statement catch blocks, exception chaining via
/// `initCause`, logging-then-rethrow) this one does not attempt to cover either.
pub struct ErrorContextChecker;

impl Checker for ErrorContextChecker {
    fn name(&self) -> &str {
        "java-error-context"
    }

    fn description(&self) -> &str {
        "flags bare `catch (X e) { throw e; }` rethrows in files that already use `throw new X(\"...\", e)` elsewhere"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Java)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.java"]
    }

    fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        let tree = ctx
            .tree
            .context("java-error-context checker requires a parsed tree")?;
        let src = ctx.source.as_bytes();
        let root = tree.root_node();

        if !has_wrapping_convention(root) {
            return Ok(Vec::new());
        }

        let mut findings = Vec::new();
        collect_bare_rethrows(root, src, &mut findings);
        Ok(findings)
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(ErrorContextChecker)])
}

/// True if `throw new X(...)` is called anywhere in the file with both a string
/// literal and an identifier among its constructor arguments — the signal that this
/// codebase wraps a caught exception with a message on purpose.
fn has_wrapping_convention(node: Node) -> bool {
    if JavaKind::of(node) == JavaKind::ThrowStatement
        && let Some(expr) = node.named_child(0)
        && JavaKind::of(expr) == JavaKind::ObjectCreationExpression
        && let Some(args) = expr.child_by_field_name("arguments")
    {
        let mut cursor = args.walk();
        let mut has_message = false;
        let mut has_cause = false;
        for arg in args.named_children(&mut cursor) {
            match JavaKind::of(arg) {
                // A concatenation or `String.format(..)` is as much a message as a literal.
                JavaKind::StringLiteral
                | JavaKind::BinaryExpression
                | JavaKind::MethodInvocation => {
                    has_message = true;
                }
                JavaKind::Identifier => has_cause = true,
                _ => {}
            }
        }
        if has_message && has_cause {
            return true;
        }
    }
    let mut cursor = node.walk();
    node.children(&mut cursor).any(has_wrapping_convention)
}

fn collect_bare_rethrows(node: Node, src: &[u8], findings: &mut Vec<Finding>) {
    crate::tree_walk::walk_preorder(node, &mut |n| {
        if JavaKind::of(n) == JavaKind::CatchClause
            && is_bare_rethrow(n, src)
            && !has_later_catch(n)
        {
            findings.push(Finding {
                line: n.start_position().row + 1,
                message: "rethrows the caught exception unwrapped despite this file's \
                          `throw new X(\"...\", e)` convention — consider wrapping with context here too"
                    .to_string(),
            });
        }
        true
    });
}

/// True if a later `catch` of the same `try` does something with what it catches. A thrown
/// exception is not caught by its sibling catches, so `catch (Narrow e) { throw e; }
/// catch (Exception e) { throw new W(.., e); }` (or `{ logger.error(..); }`) is the idiom for
/// keeping `Narrow` out of a catch-all below it, not a bare rethrow that forgot to add
/// context. A later catch with an empty body just swallows, so the rethrow is not explained
/// by it. Measured on `apache/cassandra`: three such narrow-then-log sites are the idiom
/// (`DatabaseDescriptor`, `AsyncProfilerService` twice), so only an empty later catch is held
/// against the rethrow.
fn has_later_catch(catch_clause: Node) -> bool {
    let mut sibling = catch_clause.next_named_sibling();
    while let Some(next) = sibling {
        if JavaKind::of(next) == JavaKind::CatchClause && has_statements(next) {
            return true;
        }
        sibling = next.next_named_sibling();
    }
    false
}

fn has_statements(catch_clause: Node) -> bool {
    catch_clause
        .child_by_field_name("body")
        .is_some_and(|body| {
            let mut cursor = body.walk();
            body.named_children(&mut cursor).any(|n| {
                !matches!(
                    JavaKind::of(n),
                    JavaKind::LineComment | JavaKind::BlockComment
                )
            })
        })
}

/// Matches exactly `catch (X <name>) { throw <name>; }` — a catch body whose only
/// statement is a `throw` of the same identifier the catch parameter bound. Anything
/// else (extra statements, logging, wrapping, a different identifier) falls through
/// untouched — see the module doc comment.
fn is_bare_rethrow(catch_clause: Node, src: &[u8]) -> bool {
    let Some(param) = catch_clause
        .named_child(0)
        .filter(|n| JavaKind::of(*n) == JavaKind::CatchFormalParameter)
    else {
        return false;
    };
    let Some(name_node) = param.child_by_field_name("name") else {
        return false;
    };
    let Ok(param_name) = name_node.utf8_text(src) else {
        return false;
    };

    let Some(body) = catch_clause.child_by_field_name("body") else {
        return false;
    };
    let mut cursor = body.walk();
    let statements: Vec<Node> = body
        .named_children(&mut cursor)
        .filter(|n| {
            !matches!(
                JavaKind::of(*n),
                JavaKind::LineComment | JavaKind::BlockComment
            )
        })
        .collect();
    if statements.len() != 1 || JavaKind::of(statements[0]) != JavaKind::ThrowStatement {
        return false;
    }
    let Some(thrown) = statements[0].named_child(0) else {
        return false;
    };
    JavaKind::of(thrown) == JavaKind::Identifier && thrown.utf8_text(src) == Ok(param_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_source(src: &str) -> Result<Vec<Finding>> {
        crate::test_support::check_java_source(&ErrorContextChecker, src)
    }

    const WRAPPING_CONVENTION: &str = "void wrap() { try { doThing(); } catch (IOException e) { throw new RuntimeException(\"wrap failed\", e); } }";

    #[test]
    fn flags_bare_rethrow_when_wrapping_convention_exists() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ doThing(); }} catch (IOException e) {{ throw e; }} }} }}"
        );
        let findings = check_source(&src).unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn concatenated_or_formatted_message_counts_as_a_wrapping_convention() {
        for wrap in [
            "throw new RuntimeException(\"read \" + path, e);",
            "throw new RuntimeException(String.format(\"read %s\", path), e);",
        ] {
            let src = format!(
                "class Foo {{ void f() {{ try {{ a(); }} catch (IOException e) {{ {wrap} }} }} void g() {{ try {{ a(); }} catch (IOException e) {{ throw e; }} }} }}"
            );
            assert_eq!(check_source(&src).unwrap().len(), 1, "{wrap}");
        }
    }

    #[test]
    fn does_not_flag_when_no_wrapping_convention_in_file() {
        let src =
            "class Foo { void g() { try { doThing(); } catch (IOException e) { throw e; } } }";
        let findings = check_source(src).unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn does_not_flag_catch_that_wraps() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ doThing(); }} catch (IOException e) {{ throw new RuntimeException(\"g failed\", e); }} }} }}"
        );
        let findings = check_source(&src).unwrap();
        // Neither catch here bare-rethrows (both wrap) — WRAPPING_CONVENTION's own
        // catch must not self-trigger either.
        assert!(findings.is_empty());
    }

    #[test]
    fn does_not_flag_catch_with_extra_statements() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ doThing(); }} catch (IOException e) {{ log.warn(\"oops\"); throw e; }} }} }}"
        );
        let findings = check_source(&src).unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn does_not_flag_rethrow_of_a_different_identifier() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ doThing(); }} catch (IOException e) {{ throw other; }} }} }}"
        );
        let findings = check_source(&src).unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn does_not_flag_empty_catch() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ doThing(); }} catch (IOException e) {{ }} }} }}"
        );
        let findings = check_source(&src).unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn does_not_flag_rethrow_that_precedes_a_wrapping_catch() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ a(); }} catch (IOException e) {{ throw e; }} catch (Exception e) {{ throw new RuntimeException(\"g failed\", e); }} }} }}"
        );
        assert!(check_source(&src).unwrap().is_empty());
    }

    #[test]
    fn does_not_flag_rethrow_that_precedes_a_logging_catch_all() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ a(); }} catch (IOException e) {{ throw e; }} catch (Throwable t) {{ logger.error(\"failed\", t); }} }} }}"
        );
        assert!(check_source(&src).unwrap().is_empty());
    }

    #[test]
    fn does_not_flag_multi_catch_rethrow_that_precedes_another_catch() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ a(); }} catch (IOException | SQLException e) {{ throw e; }} catch (Throwable t) {{ throw new RuntimeException(\"g failed\", t); }} }} }}"
        );
        assert!(check_source(&src).unwrap().is_empty());
    }

    #[test]
    fn flags_bare_rethrow_when_the_later_catch_is_empty() {
        for later in ["", "// nothing to do"] {
            let src = format!(
                "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ a(); }} catch (IOException e) {{ throw e; }} catch (Throwable t) {{ {later} }} }} }}"
            );
            assert_eq!(check_source(&src).unwrap().len(), 1, "{later}");
        }
    }

    #[test]
    fn flags_bare_rethrow_in_the_last_catch_even_after_another_catch() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ a(); }} catch (IOException e) {{ log(e); }} catch (SQLException e) {{ throw e; }} }} }}"
        );
        assert_eq!(check_source(&src).unwrap().len(), 1);
    }

    #[test]
    fn empty_file_produces_no_findings() {
        let findings = check_source("class Foo { }").unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn flags_multiple_bare_rethrows() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} \
             void g() {{ try {{ a(); }} catch (IOException e) {{ throw e; }} }} \
             void h() {{ try {{ b(); }} catch (SQLException e) {{ throw e; }} }} \
             }}"
        );
        let findings = check_source(&src).unwrap();
        assert_eq!(findings.len(), 2);
    }
}
