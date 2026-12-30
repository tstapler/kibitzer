use std::path::Path;

use anyhow::Result;
use tree_sitter::{Node, Tree};

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::error_idiom::{self, ErrorIdiom, Site};

/// Flags a `raise X(..)` inside an `except` clause that has no `from` cause. Two shapes:
/// the raised exception's arguments use the caught name (`raise X(str(e))`, `raise X(f"{e}")`),
/// which drops the chain (or flattens it to text); and any other new exception, reported
/// only in files that already write `raise X(..) from e` (the same same-file signal
/// `java-error-context` requires, since implicit chaining makes the plain form acceptable).
///
/// A bare `raise`, `raise e`, and `raise X() from None` are never flagged. A raise inside a
/// function or class nested in the `except` body belongs to that scope and is not scanned.
pub struct PythonErrorContext;

const NAME: &str = "python-error-context";

const STRINGIFIED_MESSAGE: &str = "raises a new exception built from the caught one without `from` \u{2014} chain it with `raise X(..) from e` so the cause is kept";
const UNCHAINED_MESSAGE: &str = "raises a new exception without `from` despite this file's `raise X(..) from e` convention \u{2014} chain the caught exception here too";

impl Checker for PythonErrorContext {
    fn name(&self) -> &str {
        NAME
    }

    fn description(&self) -> &str {
        "flags `raise X(..)` inside `except` without `from`, including `raise X(str(e))`"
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

impl ErrorIdiom for PythonErrorContext {
    fn name(&self) -> &'static str {
        NAME
    }

    fn recognize(&self, _file: &Path, tree: &Tree, source: &str) -> Vec<Site> {
        let src = source.as_bytes();
        let mut chains = false;
        let mut unchained = Vec::new();
        let mut sites = Vec::new();
        crate::tree_walk::walk_preorder(tree.root_node(), &mut |n| {
            if n.kind() != "raise_statement" {
                return true;
            }
            let caught = enclosing_except(n).map(|e| alias(e, src));
            match n.child_by_field_name("cause") {
                // `raise X from e` (no call) is the convention too
                Some(cause) => {
                    chains = chains
                        || caught
                            .flatten()
                            .is_some_and(|a| cause.utf8_text(src) == Ok(a));
                }
                None if !raises_call(n) => {}
                None => match caught {
                    Some(Some(a)) if mentions_args(n, a, src) => {
                        sites.push((n.start_position().row, Site::at(n, STRINGIFIED_MESSAGE)));
                    }
                    Some(_) => unchained.push(n),
                    None => {}
                },
            }
            true
        });
        if chains {
            sites.extend(
                unchained
                    .into_iter()
                    .map(|n| (n.start_position().row, Site::at(n, UNCHAINED_MESSAGE))),
            );
        }
        sites.sort_by_key(|(row, _)| *row);
        sites.into_iter().map(|(_, s)| s).collect()
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(PythonErrorContext)])
}

/// A `raise <call>`: a new exception is built, as opposed to `raise`, `raise e`, `raise Cls`.
fn raises_call(raise: Node) -> bool {
    raise.named_child(0).is_some_and(|e| e.kind() == "call")
}

/// The nearest enclosing `except` clause, stopping at a function or class boundary.
fn enclosing_except(node: Node) -> Option<Node> {
    let mut current = node;
    while let Some(parent) = current.parent() {
        match parent.kind() {
            "except_clause" | "except_group_clause" => return Some(parent),
            "function_definition" | "class_definition" => return None,
            _ => {}
        }
        current = parent;
    }
    None
}

/// The `as <name>` of an except clause, if it binds one.
fn alias<'a>(except: Node, src: &'a [u8]) -> Option<&'a str> {
    let mut cursor = except.walk();
    let pattern = except
        .named_children(&mut cursor)
        .find(|c| c.kind() == "as_pattern")?;
    pattern.child_by_field_name("alias")?.utf8_text(src).ok()
}

/// Whether the raised call's arguments use `name` anywhere (`str(e)`, `f"{e}"`, `"x" + e.args`).
fn mentions_args(raise: Node, name: &str, src: &[u8]) -> bool {
    let Some(args) = raise
        .named_child(0)
        .and_then(|c| c.child_by_field_name("arguments"))
    else {
        return false;
    };
    let mut found = false;
    crate::tree_walk::walk_preorder(args, &mut |n| {
        found = found || (n.kind() == "identifier" && n.utf8_text(src) == Ok(name));
        !found
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_python_source;

    const CHAINS: &str = "try:\n    a()\nexcept ValueError as e:\n    raise X('ctx') from e\n";

    fn lines(src: &str) -> Vec<usize> {
        check_python_source(&PythonErrorContext, src)
            .unwrap()
            .iter()
            .map(|f| f.line)
            .collect()
    }

    #[test]
    fn flags_stringified_exception_with_exact_line_and_message() {
        let src = "def f():\n    try:\n        a()\n    except ValueError as e:\n        raise X(str(e))\n";
        assert_eq!(
            check_python_source(&PythonErrorContext, src).unwrap(),
            vec![Finding {
                line: 5,
                message: STRINGIFIED_MESSAGE.into()
            }]
        );
    }

    #[test]
    fn flags_every_argument_shape_that_uses_the_caught_name() {
        for call in [
            "X(str(e))",
            "X(f\"bad: {e}\")",
            "X('bad: ' + repr(e))",
            "X(e)",
            "X(msg=e.args[0])",
        ] {
            let src = format!("try:\n    a()\nexcept ValueError as e:\n    raise {call}\n");
            assert_eq!(lines(&src), vec![4], "{call}");
        }
        let src = "try:\n    a()\nexcept* ValueError as e:\n    raise X(str(e))\n";
        assert_eq!(lines(src), vec![4]);
    }

    #[test]
    fn plain_new_exception_needs_the_file_convention() {
        let plain = "try:\n    a()\nexcept ValueError:\n    raise X('bad input')\n";
        assert!(lines(plain).is_empty());
        let src = format!("{CHAINS}{plain}");
        assert_eq!(lines(&src), vec![8]);
        for src in [
            "try:\n    a()\nexcept ValueError as e:\n    raise X('bad input')\n",
            "try:\n    a()\nexcept ValueError as e:\n    log(e)\n    raise X('bad input')\n",
        ] {
            assert!(lines(src).is_empty(), "{src}");
        }
        let aliased = "try:\n    a()\nexcept ValueError as e:\n    raise X('bad input')\n";
        assert_eq!(lines(&format!("{CHAINS}{aliased}")), vec![8]);
    }

    #[test]
    fn reports_in_source_order() {
        let src = format!(
            "{CHAINS}try:\n    a()\nexcept A:\n    raise X('p')\nexcept B as e:\n    raise X(str(e))\n"
        );
        assert_eq!(lines(&src), vec![8, 10]);
    }

    #[test]
    fn allows_chained_bare_and_non_call_raises() {
        for body in [
            "raise",
            "raise e",
            "raise X",
            "raise X(str(e)) from e",
            "raise X(str(e)) from None",
            "raise X('m') from e",
            "raise X from e",
            "log(e)",
        ] {
            let src = format!("{CHAINS}try:\n    a()\nexcept ValueError as e:\n    {body}\n");
            assert!(lines(&src).is_empty(), "{body}");
        }
    }

    #[test]
    fn raise_outside_except_is_not_scanned() {
        let src = format!("{CHAINS}def f(e):\n    raise X(str(e))\n");
        assert!(lines(&src).is_empty());
    }

    #[test]
    fn nested_scopes_are_not_the_except_clauses_exit() {
        for inner in [
            "def g():\n        raise X(str(e))\n",
            "class K:\n        def m(self):\n            raise X(str(e))\n",
        ] {
            let src = format!("try:\n    a()\nexcept ValueError as e:\n    {inner}");
            assert!(lines(&src).is_empty(), "{inner}");
        }
        // a bare class-body raise is the class's, not the except clause's
        let src = "try:\n    a()\nexcept ValueError as e:\n    class K:\n        raise X(str(e))\n";
        assert!(lines(src).is_empty());
        // a nested function's `from e` is not the file's convention either
        let src = "try:\n    a()\nexcept A as e:\n    def g():\n        raise X('m') from e\ntry:\n    a()\nexcept B:\n    raise X('p')\n";
        assert!(lines(src).is_empty());
    }

    #[test]
    fn non_call_chained_raise_is_the_convention() {
        let src = "try:\n    a()\nexcept A as e:\n    raise X from e\ntry:\n    a()\nexcept B:\n    raise X('p')\n";
        assert_eq!(lines(src), vec![8]);
    }

    #[test]
    fn caught_name_inside_a_string_literal_is_not_a_use() {
        let src = "try:\n    a()\nexcept ValueError as e:\n    raise X('e')\n";
        assert!(lines(src).is_empty());
    }

    #[test]
    fn convention_requires_the_caught_name_as_cause() {
        let src = "try:\n    a()\nexcept A as e:\n    raise X('m') from other\ntry:\n    a()\nexcept B:\n    raise X('p')\n";
        assert!(lines(src).is_empty());
    }

    #[test]
    fn without_tree_names_the_check() {
        let ctx = CheckContext {
            source: "",
            tree: None,
        };
        let err = PythonErrorContext
            .check(Path::new("x.py"), &ctx)
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "python-error-context checker requires a parsed tree"
        );
    }
}
