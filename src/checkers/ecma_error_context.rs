use std::path::Path;

use anyhow::Result;
use tree_sitter::{Node, Tree};

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::error_idiom::{self, ErrorIdiom, Site};

/// Flags a bare rethrow of the caught error in TypeScript and JavaScript: a `catch (e)` whose
/// only statement is `throw e;` or `return Promise.reject(e);`, and a `.catch(e => ...)` handler
/// that does only that. Reported only in files that already wrap a caught error with a message
/// and the error as cause (`throw new X("...", { cause: e })`), the same same-file signal
/// `java-error-context` requires: without it a bare rethrow may be deliberate.
///
/// Deliberately narrow: a handler that logs first, rethrows a different value, or carries a
/// comment is out of scope. A throw inside a function nested in the handler does not count
/// toward the file's wrapping convention.
pub struct EcmaErrorContext {
    name: &'static str,
    language: Language,
    globs: &'static [&'static str],
}

const MESSAGE: &str = "rethrows the caught error unwrapped despite this file's `throw new X(\"...\", { cause: e })` convention \u{2014} consider wrapping with context here too";

impl Checker for EcmaErrorContext {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        "flags bare `throw e` / `Promise.reject(e)` rethrows in files that already wrap caught errors with a message and cause"
    }

    fn language(&self) -> Option<Language> {
        Some(self.language)
    }

    fn file_globs(&self) -> &[&str] {
        self.globs
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        error_idiom::scan(self, file, ctx)
    }
}

impl ErrorIdiom for EcmaErrorContext {
    fn name(&self) -> &'static str {
        self.name
    }

    fn recognize(&self, _file: &Path, tree: &Tree, source: &str) -> Vec<Site> {
        let src = source.as_bytes();
        let root = tree.root_node();
        let mut sites = Vec::new();
        let mut wraps = false;
        let mut bare = Vec::new();
        crate::tree_walk::walk_preorder(root, &mut |n| {
            match n.kind() {
                "throw_statement" => wraps = wraps || is_wrapping_throw(n, src),
                "call_expression" => {
                    wraps = wraps || is_wrapping_reject(n, src);
                    if let Some(site) = bare_promise_catch(n, src) {
                        bare.push(site);
                    }
                }
                "catch_clause" if is_bare_catch(n, src) => bare.push(n),
                _ => {}
            }
            true
        });
        if wraps {
            sites.extend(bare.into_iter().map(|n| Site::at(n, MESSAGE)));
        }
        sites
    }
}

const TYPESCRIPT: EcmaErrorContext = EcmaErrorContext {
    name: "typescript-error-context",
    language: Language::TypeScript,
    globs: &["**/*.ts"],
};

const JAVASCRIPT: EcmaErrorContext = EcmaErrorContext {
    name: "javascript-error-context",
    language: Language::JavaScript,
    globs: &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"],
};

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(TYPESCRIPT), Box::new(JAVASCRIPT)])
}

fn text<'a>(node: Node, src: &'a [u8]) -> Option<&'a str> {
    node.utf8_text(src).ok()
}

fn is_function(node: Node) -> bool {
    matches!(
        node.kind(),
        "function_declaration"
            | "function_expression"
            | "function"
            | "arrow_function"
            | "method_definition"
            | "generator_function"
            | "generator_function_declaration"
    )
}

/// The statements of a block; a comment counts as one, so a commented handler is never bare.
fn statements(block: Node) -> Vec<Node> {
    let mut cursor = block.walk();
    block.named_children(&mut cursor).collect()
}

/// The sole parameter's plain name of a `catch (e)` or handler function.
fn param_name<'a>(node: Node, src: &'a [u8]) -> Option<&'a str> {
    let param = node.child_by_field_name("parameter").or_else(|| {
        node.child_by_field_name("parameters")
            .filter(|p| p.named_child_count() == 1)
            .and_then(|p| p.named_child(0))
            .map(|p| p.child_by_field_name("pattern").unwrap_or(p))
    })?;
    (param.kind() == "identifier")
        .then(|| text(param, src))
        .flatten()
}

/// `Promise.reject(<arg>)` and its argument.
fn promise_reject_arg<'a>(call: Node<'a>, src: &[u8]) -> Option<Node<'a>> {
    let callee = call.child_by_field_name("function")?;
    let is_reject = callee.kind() == "member_expression"
        && callee
            .child_by_field_name("object")
            .and_then(|o| text(o, src))
            == Some("Promise")
        && callee
            .child_by_field_name("property")
            .and_then(|p| text(p, src))
            == Some("reject");
    let args = call.child_by_field_name("arguments")?;
    (is_reject && args.named_child_count() == 1).then(|| args.named_child(0))?
}

fn is_identifier(node: Node, name: &str, src: &[u8]) -> bool {
    node.kind() == "identifier" && text(node, src) == Some(name)
}

/// True if `stmt` is `throw <name>;` or `return Promise.reject(<name>);`.
fn is_rethrow_statement(stmt: Node, name: &str, src: &[u8]) -> bool {
    match stmt.kind() {
        "throw_statement" => stmt
            .named_child(0)
            .is_some_and(|e| is_identifier(e, name, src)),
        "return_statement" => stmt
            .named_child(0)
            .and_then(|call| promise_reject_arg(call, src))
            .is_some_and(|a| is_identifier(a, name, src)),
        _ => false,
    }
}

fn is_sole_rethrow(stmts: &[Node], name: &str, src: &[u8]) -> bool {
    stmts.len() == 1 && is_rethrow_statement(stmts[0], name, src)
}

fn is_bare_catch(catch: Node, src: &[u8]) -> bool {
    let (Some(name), Some(body)) = (param_name(catch, src), catch.child_by_field_name("body"))
    else {
        return false;
    };
    is_sole_rethrow(&statements(body), name, src)
}

/// The `catch` property of `x.catch(e => ...)` when the handler only rethrows `e`.
fn bare_promise_catch<'a>(call: Node<'a>, src: &[u8]) -> Option<Node<'a>> {
    let handler = catch_handler(call, src)?;
    let name = param_name(handler, src)?;
    let body = handler.child_by_field_name("body")?;
    let rethrows = if body.kind() == "statement_block" {
        is_sole_rethrow(&statements(body), name, src)
    } else {
        promise_reject_arg(body, src).is_some_and(|a| is_identifier(a, name, src))
    };
    rethrows
        .then(|| {
            call.child_by_field_name("function")?
                .child_by_field_name("property")
        })
        .flatten()
}

/// The function passed as the only argument of `x.catch(..)`.
fn catch_handler<'a>(call: Node<'a>, src: &[u8]) -> Option<Node<'a>> {
    let callee = call.child_by_field_name("function")?;
    if callee.kind() != "member_expression"
        || callee
            .child_by_field_name("property")
            .and_then(|p| text(p, src))
            != Some("catch")
    {
        return None;
    }
    let args = call.child_by_field_name("arguments")?;
    let handler = args.named_child(0).filter(|h| is_function(*h))?;
    (args.named_child_count() == 1).then_some(handler)
}

/// The caught name of the nearest enclosing `catch` clause or `.catch` handler. A nested
/// function is its own scope, so the search stops there.
fn enclosing_caught<'a>(node: Node, src: &'a [u8]) -> Option<&'a str> {
    let mut current = node;
    while let Some(parent) = current.parent() {
        if parent.kind() == "catch_clause" {
            return param_name(parent, src);
        }
        if is_function(parent) {
            let call = parent.parent().and_then(|a| a.parent())?;
            return (call.kind() == "call_expression" && catch_handler(call, src) == Some(parent))
                .then(|| param_name(parent, src))
                .flatten();
        }
        current = parent;
    }
    None
}

/// `new X(<message>, ..)` where a later argument uses the caught name (`e`, `{ cause: e }`).
fn is_wrapping_new(expr: Node, caught: &str, src: &[u8]) -> bool {
    if expr.kind() != "new_expression" {
        return false;
    }
    let Some(args) = expr.child_by_field_name("arguments") else {
        return false;
    };
    let mut cursor = args.walk();
    let args: Vec<Node> = args.named_children(&mut cursor).collect();
    args.first().is_some_and(|m| is_message(*m))
        && args[1..].iter().any(|a| mentions(*a, caught, src))
}

fn is_message(arg: Node) -> bool {
    match arg.kind() {
        "string" | "template_string" => true,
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
        found = found || is_identifier(n, name, src);
        !found
    });
    found
}

fn is_wrapping_throw(throw: Node, src: &[u8]) -> bool {
    let (Some(expr), Some(caught)) = (throw.named_child(0), enclosing_caught(throw, src)) else {
        return false;
    };
    is_wrapping_new(expr, caught, src)
}

fn is_wrapping_reject(call: Node, src: &[u8]) -> bool {
    let (Some(arg), Some(caught)) = (promise_reject_arg(call, src), enclosing_caught(call, src))
    else {
        return false;
    };
    is_wrapping_new(arg, caught, src)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{check_javascript_source, check_typescript_source};

    const WRAPS: &str =
        "function g() { try { a(); } catch (e) { throw new Error('ctx', { cause: e }); } }\n";

    fn ts() -> EcmaErrorContext {
        TYPESCRIPT
    }

    fn js() -> EcmaErrorContext {
        JAVASCRIPT
    }

    fn lines(src: &str) -> Vec<usize> {
        check_typescript_source(&ts(), src)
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
            "function f() {\n  try {\n    a();\n  } catch (e) {\n    throw e;\n  }\n}\n",
        );
        assert_eq!(
            check_typescript_source(&ts(), &src).unwrap(),
            vec![Finding {
                line: 5,
                message: MESSAGE.into()
            }]
        );
    }

    #[test]
    fn flags_promise_reject_and_catch_handlers() {
        for body in [
            "try { a(); } catch (e) { return Promise.reject(e); }",
            "p.then(f)\n  .catch((e) => Promise.reject(e));",
            "p.catch(e => { throw e; });",
            "p.catch(function (e) { return Promise.reject(e); });",
        ] {
            let n = lines(&with_convention(body)).len();
            assert_eq!(n, 1, "{body}");
        }
        // anchored on the `.catch` line of a chain
        assert_eq!(
            lines(&with_convention(
                "p.then(f)\n  .catch((e) => Promise.reject(e));"
            )),
            vec![3]
        );
    }

    #[test]
    fn silent_without_the_file_wrapping_convention() {
        assert!(lines("try { a(); } catch (e) { throw e; }").is_empty());
        // mentioning e only inside the message is stringification, not wrapping
        let src = "try { a(); } catch (e) { throw new Error(`x ${e}`); }\ntry { b(); } catch (e) { throw e; }";
        assert!(lines(src).is_empty());
        // no message argument, or a non-message first argument
        for wrap in ["new Error(e)", "new Error(other, e)", "new Error(e, e)"] {
            let src = format!(
                "try {{ a(); }} catch (e) {{ throw {wrap}; }}\ntry {{ b(); }} catch (e) {{ throw e; }}"
            );
            assert!(lines(&src).is_empty(), "{wrap}");
        }
    }

    #[test]
    fn counts_promise_reject_wrapping_toward_the_convention() {
        let src = "p.catch((e) => Promise.reject(new Error('ctx', { cause: e })));\ntry { b(); } catch (e) { throw e; }";
        assert_eq!(lines(src), vec![2]);
    }

    #[test]
    fn concatenated_and_template_messages_count_as_wrapping() {
        for wrap in [
            "new Error('m' + id, { cause: e })",
            "new Error(`m ${id}`, { cause: e })",
            "new Error('m', e)",
        ] {
            let src = format!(
                "try {{ a(); }} catch (e) {{ throw {wrap}; }}\ntry {{ b(); }} catch (e) {{ throw e; }}"
            );
            assert_eq!(lines(&src), vec![2], "{wrap}");
        }
    }

    #[test]
    fn allows_other_handlers() {
        for body in [
            "try { a(); } catch (e) { log(e); throw e; }",
            "try { a(); } catch (e) { throw new Error('m', { cause: e }); }",
            "try { a(); } catch (e) { throw other; }",
            "try { a(); } catch (e) { throw e; cleanup(); }",
            "p.catch(e => { throw e; cleanup(); });",
            "try { a(); } catch (e) { /* keep */ throw e; }",
            "try { a(); } catch (e) { throw e; /* keep */ }",
            "p.catch(e => { /* keep */ throw e; });",
            "try { a(); } catch (e) { return Promise.reject(other); }",
            "try { a(); } catch { throw e; }",
            "try { a(); } catch ({ message }) { throw message; }",
            "p.catch((e, extra) => Promise.reject(e));",
            "p.catch(() => Promise.reject(e));",
            "p.then((e) => Promise.reject(e));",
            "p.catch(handle);",
            "p.catch(e => { log(e); throw e; });",
        ] {
            assert!(lines(&with_convention(body)).is_empty(), "{body}");
        }
    }

    #[test]
    fn nested_function_throw_is_not_the_handlers_wrap() {
        let src = "try { a(); } catch (e) { const f = () => { throw new Error('m', { cause: e }); }; }\ntry { b(); } catch (e) { throw e; }";
        assert!(lines(src).is_empty());
    }

    #[test]
    fn every_function_form_is_its_own_scope() {
        for inner in [
            "function inner() { throw new Error('m', { cause: e }); }",
            "const f = function () { throw new Error('m', { cause: e }); };",
            "const f = function* () { throw new Error('m', { cause: e }); };",
            "function* inner() { throw new Error('m', { cause: e }); }",
            "class K { m() { throw new Error('m', { cause: e }); } }",
        ] {
            let src = format!(
                "try {{ a(); }} catch (e) {{ {inner} }}\ntry {{ b(); }} catch (e) {{ throw e; }}"
            );
            assert!(lines(&src).is_empty(), "{inner}");
        }
    }

    #[test]
    fn only_promise_reject_with_one_argument_is_a_rethrow_or_wrap() {
        for body in [
            "try { a(); } catch (e) { return Promise.resolve(e); }",
            "try { a(); } catch (e) { return Foo.reject(e); }",
            "try { a(); } catch (e) { return Promise.reject(e, x); }",
            "p.catch(e => { throw e; }, extra);",
        ] {
            assert!(lines(&with_convention(body)).is_empty(), "{body}");
        }
        for wrap in [
            "Promise.resolve(new Error('m', { cause: e }))",
            "Foo.reject(new Error('m', { cause: e }))",
            "Promise.reject(new Error('m', { cause: e }), x)",
        ] {
            let src = format!(
                "try {{ a(); }} catch (e) {{ return {wrap}; }}\ntry {{ b(); }} catch (e) {{ throw e; }}"
            );
            assert!(lines(&src).is_empty(), "{wrap}");
        }
    }

    #[test]
    fn a_throw_outside_a_handler_is_not_the_convention() {
        let src = "function f(e) { throw new Error('m', { cause: e }); }\ntry { b(); } catch (e) { throw e; }";
        assert!(lines(src).is_empty());
    }

    #[test]
    fn registered_globs_cover_every_extension() {
        assert_eq!(ts().file_globs(), ["**/*.ts"]);
        assert_eq!(
            js().file_globs(),
            ["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"]
        );
    }

    #[test]
    fn javascript_arm_matches_and_reports_its_own_name() {
        let src = format!("{WRAPS}try {{ b(); }} catch (e) {{ throw e; }}\n");
        assert_eq!(check_javascript_source(&js(), &src).unwrap().len(), 1);
        let ctx = CheckContext {
            source: "",
            tree: None,
        };
        let err = js().check(Path::new("x.js"), &ctx).unwrap_err();
        assert_eq!(
            err.to_string(),
            "javascript-error-context checker requires a parsed tree"
        );
    }
}
