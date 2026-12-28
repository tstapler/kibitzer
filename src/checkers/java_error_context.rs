use std::path::Path;

use anyhow::Result;
use tree_sitter::{Node, Tree};

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::error_idiom::{self, ErrorIdiom, Site};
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

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        error_idiom::scan(self, file, ctx)
    }
}

impl ErrorIdiom for ErrorContextChecker {
    fn name(&self) -> &'static str {
        "java-error-context"
    }

    fn recognize(&self, _file: &Path, tree: &Tree, source: &str) -> Vec<Site> {
        let src = source.as_bytes();
        let root = tree.root_node();

        if !has_wrapping_convention(root, src) {
            return Vec::new();
        }

        let mut sites = Vec::new();
        collect_bare_rethrows(root, src, &mut sites);
        sites
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(ErrorContextChecker)])
}

/// True if a `catch (.. e)` body anywhere in the file throws `new XException(<message>, .., e)`:
/// an exception type, a string message (literal, concatenation with a literal, or
/// `String.format(..)`), and the catch's own variable as the cause. That is the signal that
/// this codebase wraps a caught exception with a message on purpose. A throw outside a catch,
/// or one whose identifier argument is not the caught variable (`throw new X(key.name(), value)`,
/// `new ConfigException(name, value, "Duplicate alias")`), does not count.
fn has_wrapping_convention(node: Node, src: &[u8]) -> bool {
    let mut found = false;
    crate::tree_walk::walk_preorder(node, &mut |n| {
        found = found || is_wrapping_throw(n, src);
        !found
    });
    found
}

fn is_wrapping_throw(node: Node, src: &[u8]) -> bool {
    if JavaKind::of(node) != JavaKind::ThrowStatement {
        return false;
    }
    let Some(expr) = node.named_child(0) else {
        return false;
    };
    if JavaKind::of(expr) != JavaKind::ObjectCreationExpression
        || !expr
            .child_by_field_name("type")
            .and_then(|t| t.utf8_text(src).ok())
            .is_some_and(|t| t.ends_with("Exception") || t.ends_with("Error"))
    {
        return false;
    }
    let Some(args) = expr.child_by_field_name("arguments") else {
        return false;
    };
    let Some(caught) = enclosing_catch_name(node, src) else {
        return false;
    };
    let mut cursor = args.walk();
    let args: Vec<Node> = args.named_children(&mut cursor).collect();
    args.iter().any(|a| is_message(*a, src))
        && args
            .iter()
            .any(|a| JavaKind::of(*a) == JavaKind::Identifier && a.utf8_text(src) == Ok(caught))
}

fn enclosing_catch_name<'a>(node: Node, src: &'a [u8]) -> Option<&'a str> {
    let mut current = node;
    while let Some(parent) = current.parent() {
        if JavaKind::of(parent) == JavaKind::CatchClause {
            return parent
                .named_child(0)
                .and_then(|param| param.child_by_field_name("name"))
                .and_then(|name| name.utf8_text(src).ok());
        }
        current = parent;
    }
    None
}

/// A string literal, a concatenation containing one, or a `format`/`formatted` call.
fn is_message(arg: Node, src: &[u8]) -> bool {
    match JavaKind::of(arg) {
        JavaKind::StringLiteral => true,
        JavaKind::BinaryExpression => {
            let mut cursor = arg.walk();
            arg.named_children(&mut cursor).any(|c| is_message(c, src))
        }
        JavaKind::MethodInvocation => arg
            .child_by_field_name("name")
            .and_then(|n| n.utf8_text(src).ok())
            .is_some_and(|n| n == "format" || n == "formatted"),
        _ => false,
    }
}

fn collect_bare_rethrows(node: Node, src: &[u8], sites: &mut Vec<Site>) {
    crate::tree_walk::walk_preorder(node, &mut |n| {
        if JavaKind::of(n) == JavaKind::CatchClause
            && is_bare_rethrow(n, src)
            && !has_later_catch(n)
        {
            sites.push(Site::at(
                n,
                "rethrows the caught exception unwrapped despite this file's \
                 `throw new X(\"...\", e)` convention — consider wrapping with context here too",
            ));
        }
        true
    });
}

/// True if a later `catch` of the same `try` has a body that is not completely empty. A thrown
/// exception is not caught by its sibling catches, so `catch (Narrow e) { throw e; }
/// catch (Exception e) { throw new W(.., e); }` (or `{ logger.error(..); }`, or `{ // ignore
/// it }`) is the idiom for keeping `Narrow` out of a catch-all below it, not a bare rethrow
/// that forgot to add context. A comment-only later catch states that it swallows on purpose,
/// so it counts. Only a bare `catch (Exception e) { }` leaves the rethrow unexplained.
/// Measured: `apache/cassandra` (`DatabaseDescriptor`, `AsyncProfilerService` twice) and
/// `apache/kafka` (`ConnectorConfig.java:657`) have this idiom with a log or comment.
fn has_later_catch(catch_clause: Node) -> bool {
    let mut sibling = catch_clause.next_named_sibling();
    while let Some(next) = sibling {
        if JavaKind::of(next) == JavaKind::CatchClause && has_content(next) {
            return true;
        }
        sibling = next.next_named_sibling();
    }
    false
}

fn has_content(catch_clause: Node) -> bool {
    catch_clause
        .child_by_field_name("body")
        .is_some_and(|body| body.named_child_count() > 0)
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
    fn reports_the_catch_clause_line() {
        let src = format!(
            "class Foo {{\n{WRAPPING_CONVENTION}\nvoid g() {{\n try {{ doThing(); }}\n catch (IOException e) {{ throw e; }}\n}}\n}}"
        );
        let findings = check_source(&src).unwrap();
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 5);
    }

    #[test]
    fn anchors_the_finding_on_the_catch_keyword_not_its_body() {
        let src = format!(
            "class Foo {{\n{WRAPPING_CONVENTION}\nvoid g() {{\n try {{ doThing(); }}\n catch (IOException e)\n {{ throw e; }}\n}}\n}}"
        );
        let findings = check_source(&src).unwrap();
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 5);
    }

    #[test]
    fn a_wrapping_throw_with_a_different_catch_variable_name_counts() {
        let src = "class Foo { void f() { try { a(); } catch (IOException cause) { throw new RuntimeException(\"read failed\", cause); } } void g() { try { a(); } catch (IOException e) { throw e; } } }";
        assert_eq!(check_source(src).unwrap().len(), 1);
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
    fn does_not_flag_rethrow_that_precedes_a_comment_only_catch_all() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ a(); }} catch (VersionedPluginLoadingException e) {{ throw e; }} catch (Exception e) {{ // ignore and use the default\n }} }} }}"
        );
        assert!(check_source(&src).unwrap().is_empty());
    }

    #[test]
    fn a_throw_that_only_looks_like_wrapping_is_not_a_convention() {
        for throw in [
            "throw new ConfigException(name, value, \"Duplicate alias provided.\");",
            "throw new RuntimeException(key.name(), value);",
            "throw new RuntimeException(\"failed\", other);",
            "throw new Widget(\"failed\", e);",
        ] {
            let src = format!(
                "class Foo {{ void f() {{ try {{ a(); }} catch (IOException e) {{ {throw} }} }} void h() {{ if (x) {{ {throw} }} }} void g() {{ try {{ a(); }} catch (IOException e) {{ throw e; }} }} }}"
            );
            assert!(check_source(&src).unwrap().is_empty(), "{throw}");
        }
    }

    #[test]
    fn a_throw_outside_a_catch_is_not_a_convention() {
        let src = "class Foo { void f(Exception e) { throw new RuntimeException(\"failed\", e); } void g() { try { a(); } catch (IOException e) { throw e; } } }";
        assert!(check_source(src).unwrap().is_empty());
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
    fn flags_bare_rethrow_when_the_later_catch_is_completely_empty() {
        let src = format!(
            "class Foo {{ {WRAPPING_CONVENTION} void g() {{ try {{ a(); }} catch (IOException e) {{ throw e; }} catch (Throwable t) {{ }} }} }}"
        );
        assert_eq!(check_source(&src).unwrap().len(), 1);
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
