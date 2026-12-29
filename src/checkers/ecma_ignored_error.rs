use std::path::Path;

use anyhow::Result;
use tree_sitter::{Node, Tree};

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::error_idiom::{self, ErrorIdiom, Site};

/// Flags an empty `catch` block and a `.catch(() => {})` handler in TypeScript and JavaScript:
/// the error signal is received and dropped with no comment saying why. An unhandled floating
/// promise is a different problem (no handler at all) and is not reported here.
///
/// A catch or callback parameter named `ignore`/`ignored`/`unused`/`expected`/`suppressed`, or
/// starting with `_`, is treated as self-documenting, the way `java-ignored-error` treats the
/// same names. Deliberately narrow: a handler that does anything else is out of scope.
pub struct EcmaIgnoredError {
    name: &'static str,
    language: Language,
    globs: &'static [&'static str],
}

const JUSTIFIED_NAMES: &[&str] = &["ignore", "ignored", "unused", "expected", "suppressed"];

const EMPTY_CATCH_MESSAGE: &str = "empty catch block silently swallows the error \u{2014} handle it, log it, or add a comment explaining why it's safe to ignore";
const EMPTY_PROMISE_CATCH_MESSAGE: &str = "`.catch()` with an empty handler silently swallows the rejection \u{2014} handle it, log it, or add a comment explaining why it's safe to ignore";

impl Checker for EcmaIgnoredError {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        "flags empty catch blocks and empty `.catch()` handlers with no comment explaining why the error is swallowed"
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

impl ErrorIdiom for EcmaIgnoredError {
    fn name(&self) -> &'static str {
        self.name
    }

    fn recognize(&self, _file: &Path, tree: &Tree, source: &str) -> Vec<Site> {
        let src = source.as_bytes();
        let mut sites = Vec::new();
        crate::tree_walk::walk_preorder(tree.root_node(), &mut |n| {
            match n.kind() {
                "catch_clause" => {
                    if let Some(body) = n.child_by_field_name("body")
                        && is_bare_block(body)
                        && !is_justified_name(n.child_by_field_name("parameter"), src)
                    {
                        sites.push(Site::at(n, EMPTY_CATCH_MESSAGE));
                    }
                }
                "call_expression" => {
                    if let Some(catch) = empty_promise_catch(n, src) {
                        sites.push(Site::at(catch, EMPTY_PROMISE_CATCH_MESSAGE));
                    }
                }
                _ => {}
            }
            true
        });
        sites
    }
}

const TYPESCRIPT: EcmaIgnoredError = EcmaIgnoredError {
    name: "typescript-ignored-error",
    language: Language::TypeScript,
    globs: &["**/*.ts"],
};

const JAVASCRIPT: EcmaIgnoredError = EcmaIgnoredError {
    name: "javascript-ignored-error",
    language: Language::JavaScript,
    globs: &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"],
};

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(TYPESCRIPT), Box::new(JAVASCRIPT)])
}

/// A `{ }` with no statement and no comment; stray `;` and nested empty blocks do nothing.
fn is_bare_block(body: Node) -> bool {
    let mut cursor = body.walk();
    body.kind() == "statement_block"
        && body
            .named_children(&mut cursor)
            .all(|c| c.kind() == "empty_statement" || is_bare_block(c))
}

fn is_justified_name(param: Option<Node>, src: &[u8]) -> bool {
    param
        .and_then(|p| p.utf8_text(src).ok())
        .is_some_and(|name| {
            name.starts_with('_') || JUSTIFIED_NAMES.iter().any(|j| name.eq_ignore_ascii_case(j))
        })
}

/// The `catch` property of `x.catch(<function> with an empty body)` where the callback's
/// parameter is not named as deliberately unused.
fn empty_promise_catch<'a>(call: Node<'a>, src: &[u8]) -> Option<Node<'a>> {
    let callee = call.child_by_field_name("function")?;
    let property = callee.child_by_field_name("property")?;
    if callee.kind() != "member_expression" || property.utf8_text(src) != Ok("catch") {
        return None;
    }
    let args = call.child_by_field_name("arguments")?;
    if args.named_child_count() != 1 {
        return None;
    }
    let handler = args.named_child(0)?;
    if !matches!(
        handler.kind(),
        "arrow_function" | "function_expression" | "function"
    ) {
        return None;
    }
    if !is_bare_block(handler.child_by_field_name("body")?) {
        return None;
    }
    let first_param = handler
        .child_by_field_name("parameter")
        .or_else(|| {
            handler
                .child_by_field_name("parameters")
                .and_then(|p| p.named_child(0))
        })
        .map(|p| p.child_by_field_name("pattern").unwrap_or(p));
    (!is_justified_name(first_param, src)).then_some(property)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{check_javascript_source, check_typescript_source};

    fn ts() -> EcmaIgnoredError {
        TYPESCRIPT
    }

    fn js() -> EcmaIgnoredError {
        JAVASCRIPT
    }

    fn lines(src: &str) -> Vec<usize> {
        check_typescript_source(&ts(), src)
            .unwrap()
            .iter()
            .map(|f| f.line)
            .collect()
    }

    #[test]
    fn flags_empty_catch_with_exact_line_and_message() {
        let findings = check_typescript_source(
            &ts(),
            "function f() {\n  try {\n    a();\n  } catch (e) {\n  }\n}\n",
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
    fn flags_optional_catch_binding_and_promise_catch() {
        assert_eq!(lines("try { a(); } catch {}\n"), vec![1]);
        assert_eq!(lines("p.then(f)\n  .catch(() => {});\n"), vec![2]);
        assert_eq!(lines("p.catch(function (e) {});\n"), vec![1]);
        assert_eq!(lines("p.catch((e) => {});\n"), vec![1]);
    }

    #[test]
    fn allows_commented_logging_and_justified_handlers() {
        for src in [
            "try { a(); } catch (e) { /* best effort */ }",
            "try { a(); } catch (e) { // fine\n}",
            "try { a(); } catch (e) { log(e); }",
            "try { a(); } catch (e) { throw e; }",
            "try { a(); } catch (_e) {}",
            "try { a(); } catch (ignored) {}",
            "p.catch(() => { /* shutdown race */ });",
            "p.catch((_) => {});",
            "p.catch(_ => {});",
            "p.catch((e) => { log(e); });",
            "p.catch(() => undefined);",
            "p.catch(noop);",
            "p.then(() => {});",
            "p.then(() => {}, handle);",
            "fetchData();",
        ] {
            assert!(lines(src).is_empty(), "{src}");
        }
    }

    #[test]
    fn treats_stray_semicolons_and_nested_empty_blocks_as_empty() {
        for src in [
            "try { a(); } catch (e) { ; }",
            "try { a(); } catch (e) { {} }",
            "try { a(); } catch (e) { { ; } }",
            "p.catch(() => { ; });",
        ] {
            assert_eq!(lines(src), vec![1], "{src}");
        }
        for src in [
            "try { a(); } catch (e) { { /* why */ } }",
            "try { a(); } catch (e) { {} log(e); }",
        ] {
            assert!(lines(src).is_empty(), "{src}");
        }
    }

    #[test]
    fn only_a_sole_function_argument_is_a_swallowing_handler() {
        for src in [
            "p.catch(() => {}, extra);",
            "p.catch();",
            "p.catch((ignored: Error) => {});",
            "p.catch((_m: Error) => {});",
        ] {
            assert!(lines(src).is_empty(), "{src}");
        }
        assert_eq!(lines("p.catch((err: Error) => {});"), vec![1]);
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
        let findings = check_javascript_source(&js(), "try { a(); } catch (e) {}\n").unwrap();
        assert_eq!(findings.len(), 1);
        let ctx = CheckContext {
            source: "",
            tree: None,
        };
        let err = js().check(Path::new("x.js"), &ctx).unwrap_err();
        assert_eq!(
            err.to_string(),
            "javascript-ignored-error checker requires a parsed tree"
        );
    }
}
