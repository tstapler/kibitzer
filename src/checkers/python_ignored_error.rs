use std::path::Path;

use anyhow::Result;
use tree_sitter::{Node, Tree};

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::error_idiom::{self, ErrorIdiom, Site};

/// Flags a Python handler that catches everything and does nothing: a bare `except:` or an
/// `except Exception`/`BaseException` (alone or in a tuple) whose body is only `pass` or `...`,
/// and `with suppress(Exception)` / `with contextlib.suppress(BaseException)`.
///
/// `except KeyError: pass` and `suppress(KeyError)` are the allow-list: naming a specific
/// exception is the deliberate form of the idiom. A comment anywhere in the handler, or an
/// alias named `ignore`/`ignored`/`unused`/`expected`/`suppressed` or starting with `_`, also
/// counts as explaining the swallow (a comment cannot justify `suppress`, which has no body).
/// `suppress` is matched by its literal name, so an aliased import is not resolved.
pub struct PythonIgnoredError;

const NAME: &str = "python-ignored-error";

const BROAD_EXCEPTIONS: &[&str] = &["Exception", "BaseException"];
const JUSTIFIED_NAMES: &[&str] = &["ignore", "ignored", "unused", "expected", "suppressed"];

const EXCEPT_MESSAGE: &str = "broad `except` with an empty body silently swallows every error \u{2014} catch a specific exception, handle it, or add a comment explaining why it's safe to ignore";
const SUPPRESS_MESSAGE: &str = "`suppress` of a broad exception silently swallows every error \u{2014} name the specific exception being suppressed";

impl Checker for PythonIgnoredError {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags bare or broad `except` clauses with an empty body, and `suppress(Exception)`"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Python)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.py"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        error_idiom::scan(self, file, ctx)
    }
}

impl ErrorIdiom for PythonIgnoredError {
    fn name(&self) -> &'static str {
        NAME
    }

    fn recognize(&self, _file: &Path, tree: &Tree, source: &str) -> Vec<Site> {
        let src = source.as_bytes();
        let mut sites = Vec::new();
        crate::tree_walk::walk_preorder(tree.root_node(), &mut |n| {
            match n.kind() {
                "except_clause" | "except_group_clause" if is_empty_broad_except(n, src) => {
                    sites.push(Site::at(n, EXCEPT_MESSAGE));
                }
                "with_item" if suppresses_broad_exception(n, src) => {
                    sites.push(Site::at(n, SUPPRESS_MESSAGE));
                }
                _ => {}
            }
            true
        });
        sites
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(PythonIgnoredError)])
}

fn has_comment(node: Node) -> bool {
    let mut found = false;
    crate::tree_walk::walk_preorder(node, &mut |n| {
        found |= n.kind() == "comment";
        !found
    });
    found
}

fn is_justified_alias(alias: &str) -> bool {
    alias.starts_with('_')
        || JUSTIFIED_NAMES
            .iter()
            .any(|j| alias.eq_ignore_ascii_case(j))
}

/// The last dotted segment, so `builtins.Exception` and `Exception` both match.
fn names_broad_exception(expr: Node, src: &[u8]) -> bool {
    match expr.kind() {
        "identifier" | "attribute" => expr
            .utf8_text(src)
            .ok()
            .and_then(|t| t.rsplit('.').next())
            .is_some_and(|last| BROAD_EXCEPTIONS.contains(&last)),
        "parenthesized_expression" => expr
            .named_child(0)
            .is_some_and(|e| names_broad_exception(e, src)),
        "tuple" => {
            let mut cursor = expr.walk();
            expr.named_children(&mut cursor)
                .any(|e| names_broad_exception(e, src))
        }
        _ => false,
    }
}

fn is_empty_body(block: Node) -> bool {
    let mut cursor = block.walk();
    let mut statements = block.named_children(&mut cursor).peekable();
    statements.peek().is_some()
        && statements.all(|s| {
            s.kind() == "pass_statement"
                || (s.kind() == "expression_statement"
                    && s.named_child(0).is_some_and(|e| e.kind() == "ellipsis"))
        })
}

fn is_empty_broad_except(clause: Node, src: &[u8]) -> bool {
    let mut cursor = clause.walk();
    let block = clause
        .named_children(&mut cursor)
        .find(|c| c.kind() == "block");
    let Some(block) = block else {
        return false;
    };
    if !is_empty_body(block) || has_comment(clause) {
        return false;
    }
    let Some(value) = clause.child_by_field_name("value") else {
        return true;
    };
    let (exceptions, alias) = if value.kind() == "as_pattern" {
        (
            value.named_child(0),
            value
                .child_by_field_name("alias")
                .and_then(|a| a.utf8_text(src).ok()),
        )
    } else {
        (Some(value), None)
    };
    exceptions.is_some_and(|e| names_broad_exception(e, src))
        && !alias.is_some_and(is_justified_alias)
}

/// `suppress(...)` / `contextlib.suppress(...)` where some argument names a broad exception.
fn suppresses_broad_exception(item: Node, src: &[u8]) -> bool {
    let Some(value) = item.child_by_field_name("value") else {
        return false;
    };
    let call = if value.kind() == "as_pattern" {
        value.named_child(0)
    } else {
        Some(value)
    };
    let Some(call) = call.filter(|c| c.kind() == "call") else {
        return false;
    };
    let is_suppress = call
        .child_by_field_name("function")
        .and_then(|f| f.utf8_text(src).ok())
        .is_some_and(|t| t == "suppress" || t == "contextlib.suppress");
    let Some(args) = call.child_by_field_name("arguments") else {
        return false;
    };
    let mut cursor = args.walk();
    is_suppress
        && args
            .named_children(&mut cursor)
            .any(|a| names_broad_exception(a, src))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_python_source;

    fn lines(src: &str) -> Vec<usize> {
        check_python_source(&PythonIgnoredError, src)
            .unwrap()
            .iter()
            .map(|f| f.line)
            .collect()
    }

    #[test]
    fn flags_bare_except_pass_with_exact_line_and_message() {
        let findings =
            check_python_source(&PythonIgnoredError, "try:\n    a()\nexcept:\n    pass\n").unwrap();
        assert_eq!(
            findings,
            vec![Finding {
                line: 3,
                message: EXCEPT_MESSAGE.into()
            }]
        );
    }

    #[test]
    fn flags_broad_except_forms() {
        assert_eq!(
            lines("try:\n    a()\nexcept Exception:\n    pass\n"),
            vec![3]
        );
        assert_eq!(
            lines("try:\n    a()\nexcept BaseException as e:\n    ...\n"),
            vec![3]
        );
        assert_eq!(
            lines("try:\n    a()\nexcept (OSError, Exception):\n    pass\n"),
            vec![3]
        );
        assert_eq!(
            lines("try:\n    a()\nexcept builtins.Exception:\n    pass\n    pass\n"),
            vec![3]
        );
    }

    #[test]
    fn flags_suppress_of_broad_exception() {
        assert_eq!(
            lines("with contextlib.suppress(Exception):\n    x()\n"),
            vec![1]
        );
        assert_eq!(
            lines("with open(f) as g, suppress(KeyError, BaseException):\n    x()\n"),
            vec![1]
        );
        assert_eq!(lines("with suppress(Exception) as s:\n    x()\n"), vec![1]);
    }

    #[test]
    fn flags_parenthesised_and_group_handlers() {
        assert_eq!(
            lines("try:\n    a()\nexcept (Exception):\n    pass\n"),
            vec![3]
        );
        assert_eq!(
            lines("try:\n    a()\nexcept* Exception:\n    pass\n"),
            vec![3]
        );
    }

    #[test]
    fn only_suppress_is_a_suppressor() {
        assert!(lines("with foo(Exception):\n    x()\n").is_empty());
    }

    #[test]
    fn globs_cover_python_files() {
        assert_eq!(PythonIgnoredError.file_globs(), ["**/*.py"]);
    }

    #[test]
    fn allows_the_allow_list_and_explained_handlers() {
        for src in [
            "try:\n    a()\nexcept KeyError:\n    pass\n",
            "try:\n    a()\nexcept (KeyError, OSError):\n    pass\n",
            "try:\n    a()\nexcept Exception:\n    # best effort\n    pass\n",
            "try:\n    a()\nexcept Exception:\n    pass  # shutdown race\n",
            "try:\n    a()\nexcept Exception as _:\n    pass\n",
            "try:\n    a()\nexcept Exception as ignored:\n    pass\n",
            "try:\n    a()\nexcept Exception:\n    log()\n",
            "try:\n    a()\nexcept Exception:\n    raise\n",
            "try:\n    a()\nexcept:\n    cleanup()\n    pass\n",
            "with contextlib.suppress(FileNotFoundError):\n    x()\n",
            "with suppress(KeyError):\n    x()\n",
            "with open(f) as g:\n    x()\n",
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
        let err = PythonIgnoredError
            .check(Path::new("x.py"), &ctx)
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "python-ignored-error checker requires a parsed tree"
        );
    }
}
