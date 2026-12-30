use std::path::Path;

use anyhow::Result;
use tree_sitter::{Node, Tree};

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::error_idiom::{self, ErrorIdiom, Site};

/// Flags `catch (e: X) { throw e }` in Kotlin: a bare rethrow that discards the catch site's
/// context. Reported only in files that already show a `throw Y("...", e)` wrapping convention
/// (a message and the caught exception as a later positional or `cause =` argument), the same
/// same-file signal `java-error-context` requires.
///
/// A catch followed by a later non-empty catch of the same `try` is skipped: that is the idiom
/// for keeping a narrow exception out of the catch-all below it. A throw inside a lambda or
/// function nested in the catch does not count toward the wrapping convention.
pub struct KotlinErrorContext;

const NAME: &str = "kotlin-error-context";

const MESSAGE: &str = "rethrows the caught exception unwrapped despite this file's `throw X(\"...\", e)` convention \u{2014} consider wrapping with context here too";

impl Checker for KotlinErrorContext {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags bare `catch (e) { throw e }` rethrows in files that already use `throw X(\"...\", e)` elsewhere"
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

impl ErrorIdiom for KotlinErrorContext {
    fn name(&self) -> &'static str {
        NAME
    }

    fn recognize(&self, _file: &Path, tree: &Tree, source: &str) -> Vec<Site> {
        let src = source.as_bytes();
        let mut wraps = false;
        let mut bare = Vec::new();
        crate::tree_walk::walk_preorder(tree.root_node(), &mut |n| {
            match n.kind() {
                "throw_expression" => wraps = wraps || is_wrapping_throw(n, src),
                "catch_block" if is_bare_rethrow(n, src) && !has_later_catch(n) => bare.push(n),
                _ => {}
            }
            true
        });
        if !wraps {
            return Vec::new();
        }
        bare.into_iter().map(|n| Site::at(n, MESSAGE)).collect()
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(KotlinErrorContext)])
}

/// The catch parameter's name.
fn caught_name<'a>(catch: Node, src: &'a [u8]) -> Option<&'a str> {
    let mut cursor = catch.walk();
    let name = catch
        .named_children(&mut cursor)
        .find(|c| c.kind() == "identifier")?;
    name.utf8_text(src).ok()
}

fn catch_block_body(catch: Node) -> Option<Node> {
    let mut cursor = catch.walk();
    catch
        .named_children(&mut cursor)
        .find(|c| c.kind() == "block")
}

/// Matches exactly `catch (e: X) { throw e }`; a comment in the body states intent and skips it.
fn is_bare_rethrow(catch: Node, src: &[u8]) -> bool {
    let (Some(name), Some(body)) = (caught_name(catch, src), catch_block_body(catch)) else {
        return false;
    };
    let mut cursor = body.walk();
    let stmts: Vec<Node> = body.named_children(&mut cursor).collect();
    stmts.len() == 1
        && stmts[0].kind() == "throw_expression"
        && stmts[0]
            .named_child(0)
            .is_some_and(|e| e.kind() == "identifier" && e.utf8_text(src) == Ok(name))
}

/// True if a later `catch` of the same `try` has a non-empty body: the rethrow then keeps its
/// exception out of that broader handler on purpose.
fn has_later_catch(catch: Node) -> bool {
    let mut sibling = catch.next_named_sibling();
    while let Some(next) = sibling {
        if next.kind() == "catch_block"
            && catch_block_body(next).is_some_and(|b| b.named_child_count() > 0)
        {
            return true;
        }
        sibling = next.next_named_sibling();
    }
    false
}

/// The nearest enclosing catch's name; a lambda or function in between is its own scope.
fn enclosing_caught<'a>(node: Node, src: &'a [u8]) -> Option<&'a str> {
    let mut current = node;
    while let Some(parent) = current.parent() {
        match parent.kind() {
            "catch_block" => return caught_name(parent, src),
            "function_declaration" | "anonymous_function" | "lambda_literal" => return None,
            _ => {}
        }
        current = parent;
    }
    None
}

fn is_wrapping_throw(throw: Node, src: &[u8]) -> bool {
    let Some(call) = throw
        .named_child(0)
        .filter(|c| c.kind() == "call_expression")
    else {
        return false;
    };
    let Some(caught) = enclosing_caught(throw, src) else {
        return false;
    };
    let Some(args) = call
        .named_children(&mut call.walk())
        .find(|c| c.kind() == "value_arguments")
    else {
        return false;
    };
    let mut cursor = args.walk();
    let args: Vec<Node> = args.named_children(&mut cursor).collect();
    args.first().is_some_and(|m| is_message(last_named(*m)))
        && args[1..].iter().any(|a| mentions(*a, caught, src))
}

/// The expression of a `value_argument`, past a `name =` label.
fn last_named(arg: Node) -> Node {
    let mut cursor = arg.walk();
    arg.named_children(&mut cursor).last().unwrap_or(arg)
}

fn is_message(arg: Node) -> bool {
    match arg.kind() {
        "string_literal" => true,
        "binary_expression" => {
            let mut cursor = arg.walk();
            arg.named_children(&mut cursor).any(is_message)
        }
        _ => false,
    }
}

fn mentions(node: Node, name: &str, src: &[u8]) -> bool {
    let mut found = false;
    crate::tree_walk::walk_preorder(node, &mut |n| {
        found = found || (n.kind() == "identifier" && n.utf8_text(src) == Ok(name));
        !found
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_kotlin_source;

    const WRAPS: &str = "fun g() { try { a() } catch (e: Exception) { throw IllegalStateException(\"ctx\", e) } }\n";

    fn lines(src: &str) -> Vec<usize> {
        check_kotlin_source(&KotlinErrorContext, src)
            .unwrap()
            .iter()
            .map(|f| f.line)
            .collect()
    }

    fn with_convention(body: &str) -> String {
        format!("{WRAPS}{body}")
    }

    #[test]
    fn flags_bare_rethrow_with_exact_line_and_message() {
        let src = with_convention(
            "fun f() {\n  try {\n    a()\n  } catch (e: IOException) {\n    throw e\n  }\n}\n",
        );
        assert_eq!(
            check_kotlin_source(&KotlinErrorContext, &src).unwrap(),
            vec![Finding {
                line: 5,
                message: MESSAGE.into()
            }]
        );
    }

    #[test]
    fn silent_without_the_file_wrapping_convention() {
        assert!(lines("fun f() { try { a() } catch (e: Exception) { throw e } }").is_empty());
        // the exception only inside the message, or no message at all, is not wrapping
        for wrap in [
            "throw IllegalStateException(\"x $e\")",
            "throw IllegalStateException(e)",
            "throw IllegalStateException(\"m\" + e)",
            "throw IllegalStateException(\"x\", other)",
        ] {
            let src = format!(
                "fun g() {{ try {{ a() }} catch (e: Exception) {{ {wrap} }} }}\nfun f() {{ try {{ b() }} catch (e: Exception) {{ throw e }} }}\n"
            );
            assert!(lines(&src).is_empty(), "{wrap}");
        }
    }

    #[test]
    fn named_cause_and_concatenated_messages_count_as_wrapping() {
        for wrap in [
            "throw X(\"m\", cause = e)",
            "throw X(\"m\" + id, e)",
            "throw X(message = \"m\", cause = e)",
        ] {
            let src = format!(
                "fun g() {{ try {{ a() }} catch (e: Exception) {{ {wrap} }} }}\nfun f() {{ try {{ b() }} catch (e: Exception) {{ throw e }} }}\n"
            );
            assert_eq!(lines(&src), vec![2], "{wrap}");
        }
    }

    #[test]
    fn allows_other_catch_bodies() {
        for body in [
            "catch (e: Exception) { log(e); throw e }",
            "catch (e: Exception) { throw X(\"m\", e) }",
            "catch (e: Exception) { throw other }",
            "catch (e: Exception) { throw e; cleanup() }",
            "catch (e: Exception) { /* keep */ throw e }",
            "catch (e: Exception) { }",
            "catch (e: Exception) { throw e.cause!! }",
        ] {
            let src = with_convention(&format!("fun f() {{ try {{ a() }} {body} }}\n"));
            assert!(lines(&src).is_empty(), "{body}");
        }
    }

    #[test]
    fn narrow_rethrow_before_a_handling_catch_is_the_exclusion_idiom() {
        let narrow = "catch (e: IOException) { throw e }";
        let cases = [
            ("catch (e: Exception) { log(e) }", true),
            ("catch (e: Exception) { throw X(\"m\", e) }", true),
            ("catch (e: Exception) { }", false),
        ];
        for (later, skipped) in cases {
            let src = with_convention(&format!("fun f() {{ try {{ a() }} {narrow} {later} }}\n"));
            assert_eq!(lines(&src).is_empty(), skipped, "{later}");
        }
    }

    #[test]
    fn nested_lambda_throw_is_not_the_catchs_wrap() {
        let src = "fun g() { try { a() } catch (e: Exception) { run { throw X(\"m\", e) } } }\nfun h() { try { a() } catch (e: Exception) { val f = { throw X(\"m\", e) } } }\nfun f() { try { b() } catch (e: Exception) { throw e } }\n";
        assert!(lines(src).is_empty());
        let src = "fun g() { try { a() } catch (e: Exception) { fun inner() { throw X(\"m\", e) } } }\nfun f() { try { b() } catch (e: Exception) { throw e } }\n";
        assert!(lines(src).is_empty());
        let src = "fun g() { try { a() } catch (e: Exception) { val f = fun() { throw X(\"m\", e) } } }\nfun f() { try { b() } catch (e: Exception) { throw e } }\n";
        assert!(lines(src).is_empty());
    }

    #[test]
    fn a_throw_outside_a_catch_is_not_the_convention() {
        let src = "fun g(e: Exception) { throw X(\"m\", e) }\nfun f() { try { b() } catch (e: Exception) { throw e } }\n";
        assert!(lines(src).is_empty());
    }

    #[test]
    fn without_tree_names_the_check() {
        let ctx = CheckContext {
            source: "",
            tree: None,
        };
        let err = KotlinErrorContext
            .check(Path::new("x.kt"), &ctx)
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "kotlin-error-context checker requires a parsed tree"
        );
    }
}
