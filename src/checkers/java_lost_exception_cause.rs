use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::node_kind::JavaKind;

/// Flags `throw new SomeException("message: " + e.getMessage())`-shaped constructions
/// inside a `catch` block: a *new* `...Exception`/`...Error` is thrown with at least one
/// argument, but the caught exception (`e`) is never passed as a direct constructor
/// argument — so its cause chain and original stack trace are silently dropped even
/// though the code clearly means to describe what went wrong. This is the mirror-image
/// bug from `java-error-context`'s bare-rethrow check (which flags *not adding* context)
/// — see SonarQube S1166 ("Exception handlers should preserve the original exceptions")
/// and PMD's `PreserveStackTrace`.
///
/// Deliberately narrow, matching this codebase's other exception-shaped checkers:
/// "preserved" means `e` (or `e.getCause()`, optionally cast — unwrapping one level,
/// e.g. rethrowing an `IOError`'s wrapped `IOException`, is also a legitimate chain) is
/// one of the new exception's own arguments (e.g. `new FooException("...", e)`) — not
/// merely referenced somewhere in the expression tree (`e.getMessage()`), since a
/// message-only reference is exactly the failure mode this checker targets. A
/// `docs/backtest-repos.md` run against `apache/cassandra` (2026-09-13) found the
/// `e.getCause()` shape accounted for 13 of 306 raw hits before this carve-out — a real,
/// if minority, false-positive source. Constructor-type matching is by simple name ending
/// in `Exception`/`Error` (no static type resolution), so a type aliased or imported under
/// an unrelated-looking name won't be caught — see this codebase's other native
/// checkers' doc comments for the same textual-heuristic tradeoff.
pub struct LostExceptionCauseChecker;

impl Checker for LostExceptionCauseChecker {
    fn name(&self) -> &str {
        "java-lost-exception-cause"
    }

    fn description(&self) -> &str {
        "flags `throw new XException(\"...\")` inside a catch block that never passes the caught exception as a cause"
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
            .context("java-lost-exception-cause checker requires a parsed tree")?;
        let src = ctx.source.as_bytes();
        let mut findings = Vec::new();
        walk(tree.root_node(), src, None, &mut findings);
        Ok(findings)
    }
}

fn catch_param_name<'a>(catch_clause: Node, src: &'a [u8]) -> Option<&'a str> {
    catch_clause
        .named_child(0)
        .filter(|n| JavaKind::of(*n) == JavaKind::CatchFormalParameter)
        .and_then(|param| param.child_by_field_name("name"))
        .and_then(|name| name.utf8_text(src).ok())
}

fn looks_like_throwable_type(type_node: Node, src: &[u8]) -> bool {
    type_node
        .utf8_text(src)
        .map(|t| t.ends_with("Exception") || t.ends_with("Error"))
        .unwrap_or(false)
}

/// A nested wrapper only carries the cause when it is itself a throwable: `new Foo(e)` for
/// an arbitrary `Foo` (a context holder, a DTO) does not chain anything.
fn looks_like_wrapper_type(type_node: Node, src: &[u8]) -> bool {
    looks_like_throwable_type(type_node, src)
        || type_node
            .utf8_text(src)
            .is_ok_and(|t| t.ends_with("Throwable"))
}

/// True if `node` is `<caught_name>.getCause()` — unwrapping one level to chain the
/// caught exception's own cause instead of the exception itself, e.g. rethrowing an
/// `IOError`'s wrapped `IOException`. Recognized as cause-preserving alongside a bare
/// `caught_name` reference (see `preserves_cause`).
fn is_get_cause_call(node: Node, src: &[u8], caught_names: &[&str]) -> bool {
    JavaKind::of(node) == JavaKind::MethodInvocation
        && node
            .child_by_field_name("object")
            .and_then(|o| o.utf8_text(src).ok())
            .is_some_and(|object| caught_names.contains(&object))
        && node
            .child_by_field_name("name")
            .and_then(|n| n.utf8_text(src).ok())
            .is_some_and(|name| CAUSE_ACCESSORS.contains(&name))
}

/// Accessors that return the exception a wrapper holds: `InvocationTargetException`'s target,
/// `PrivilegedActionException`'s and `ExceptionInInitializerError`'s wrapped exception.
const CAUSE_ACCESSORS: &[&str] = &["getCause", "getTargetException", "getException"];

/// True if `caught_name` (or `caught_name.getCause()`, optionally cast) appears as one
/// of `object_creation_expression`'s own constructor arguments — shapes that actually
/// chain the original exception. A reference buried inside a larger expression
/// (`e.getMessage()`, `"x: " + e`) does not count; that's exactly the drop this checker
/// exists to catch.
fn preserves_cause(object_creation: Node, src: &[u8], caught_names: &[&str]) -> bool {
    let Some(args) = object_creation.child_by_field_name("arguments") else {
        return false;
    };
    let mut cursor = args.walk();
    args.named_children(&mut cursor).any(|arg| {
        let arg = strip_casts_and_parens(arg);
        if JavaKind::of(arg) == JavaKind::Identifier
            && arg
                .utf8_text(src)
                .is_ok_and(|name| caught_names.contains(&name))
        {
            return true;
        }
        if JavaKind::of(arg) == JavaKind::MethodInvocation
            && has_unwrap_style_name(arg, src)
            && takes_caught_as_argument(arg, src, caught_names)
        {
            return true;
        }
        if is_get_cause_call(arg, src, caught_names) {
            return true;
        }
        // `throw new FSReadError(new IOException("..", e), f)`: the cause rides in a nested wrapper.
        if JavaKind::of(arg) == JavaKind::ObjectCreationExpression
            && arg
                .child_by_field_name("type")
                .is_some_and(|t| looks_like_wrapper_type(t, src))
            && preserves_cause(arg, src, caught_names)
        {
            return true;
        }
        false
    })
}

/// Walks the tree tracking `enclosing_catch`: the nearest enclosing catch clause's
/// bound exception variable, shadowed on entering a nested `catch_clause`'s own body
/// (so a `throw new X(...)` is only checked against the catch it's actually lexically
/// inside). Delegates ordinary descent to [`crate::tree_walk::walk_preorder`], but a
/// `catch_clause` prunes the generic walk (`false`) and recurses into its own body
/// itself with the shadowed name — so the only Rust-stack recursion left is bounded by
/// *catch-nesting* depth (rarely more than a handful of levels in real code), not by
/// the full expression-tree depth `walk_preorder` already handles iteratively.
fn walk<'a>(
    node: Node<'a>,
    src: &'a [u8],
    enclosing_catch: Option<Caught<'a>>,
    findings: &mut Vec<Finding>,
) {
    crate::tree_walk::walk_preorder(node, &mut |n| {
        if JavaKind::of(n) == JavaKind::CatchClause {
            walk_catch_body(n, src, findings);
            return false;
        }

        check_throw_statement(n, src, enclosing_catch, findings);
        true
    });
}

fn walk_catch_body<'a>(catch_clause: Node<'a>, src: &'a [u8], findings: &mut Vec<Finding>) {
    let Some(body) = catch_clause.child_by_field_name("body") else {
        return;
    };
    let caught = catch_param_name(catch_clause, src).map(|name| Caught {
        name,
        body,
        self_describing: catches_only_self_describing(catch_clause, src),
    });
    let mut cursor = body.walk();
    for child in body.children(&mut cursor) {
        walk(child, src, caught, findings);
    }
}

/// The nearest enclosing catch: its bound variable and its body block.
#[derive(Clone, Copy)]
struct Caught<'a> {
    name: &'a str,
    body: Node<'a>,
    /// The catch only handles a value-conversion failure, whose cause adds nothing to the
    /// message of a rethrown validation error (see [`catches_only_self_describing`]).
    self_describing: bool,
}

/// JDK exceptions thrown when a value fails to convert or index: the message already quotes
/// the offending input and the stack points inside the JDK, so a rethrow that restates the
/// problem as a user-facing validation error loses nothing by dropping the cause.
const SELF_DESCRIBING_EXCEPTIONS: &[&str] = &[
    "NumberFormatException",
    "ClassCastException",
    "UnknownHostException",
    "BufferUnderflowException",
    "BufferOverflowException",
    "IndexOutOfBoundsException",
    "ArrayIndexOutOfBoundsException",
    "StringIndexOutOfBoundsException",
    "DateTimeParseException",
    "ParseException",
    "PatternSyntaxException",
    "URISyntaxException",
    "MalformedURLException",
    "CharacterCodingException",
    "MarshalException",
    "ClassNotFoundException",
];

/// True if every alternative of the catch is a [`SELF_DESCRIBING_EXCEPTIONS`] type, or the
/// catch is a lone `IllegalArgumentException` around a `valueOf`/`parse*` conversion (the
/// `Enum.valueOf` / `Double.parseDouble` failure). Caught types match by simple name, no
/// type resolution.
fn catches_only_self_describing(catch_clause: Node, src: &[u8]) -> bool {
    let Some(param) = catch_clause
        .named_child(0)
        .filter(|n| JavaKind::of(*n) == JavaKind::CatchFormalParameter)
    else {
        return false;
    };
    let Some(catch_type) = param
        .children(&mut param.walk())
        .find(|n| JavaKind::of(*n) == JavaKind::CatchType)
    else {
        return false;
    };
    let simple_names: Vec<&str> = catch_type
        .named_children(&mut catch_type.walk())
        .filter_map(|t| t.utf8_text(src).ok())
        .map(|t| t.rsplit('.').next().unwrap_or(t))
        .collect();
    if simple_names.is_empty() {
        return false;
    }
    if simple_names
        .iter()
        .all(|t| SELF_DESCRIBING_EXCEPTIONS.contains(t))
    {
        return true;
    }
    simple_names == ["IllegalArgumentException"]
        && catch_clause
            .parent()
            .and_then(|try_stmt| try_stmt.child_by_field_name("body"))
            .is_some_and(|try_body| contains_conversion_call(try_body, src))
}

fn contains_conversion_call(node: Node, src: &[u8]) -> bool {
    let mut found = false;
    crate::tree_walk::walk_preorder(node, &mut |n| {
        if JavaKind::of(n) == JavaKind::MethodInvocation
            && n.child_by_field_name("name")
                .and_then(|name| name.utf8_text(src).ok())
                .is_some_and(|name| name == "valueOf" || name.starts_with("parse"))
        {
            found = true;
        }
        !found
    });
    found
}

/// Peels parentheses and casts off an expression.
fn strip_casts_and_parens(mut node: Node) -> Node {
    while matches!(
        JavaKind::of(node),
        JavaKind::CastExpression | JavaKind::ParenthesizedExpression
    ) {
        let inner = node
            .child_by_field_name("value")
            .or_else(|| node.named_child(0));
        match inner {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

fn is_identifier_named(node: Node, src: &[u8], names: &[&str]) -> bool {
    JavaKind::of(node) == JavaKind::Identifier
        && node.utf8_text(src).is_ok_and(|name| names.contains(&name))
}

/// Method-name fragments of helpers that return the exception (or an inner one) rather than
/// a classification of it: `unwrap(e)`, `Throwables.getRootCause(e)`, `writer.abort(t)`.
const UNWRAP_STYLE_NAMES: &[&str] = &["unwrap", "root", "cause", "abort", "wrap"];

/// True if `value` can plausibly be the caught exception itself: the exception, its
/// `getCause()`, `getSuppressed()[i]`, or a call taking the exception as an argument that is
/// either unwrap-style named or assigned to a throwable-typed local (`throwable_typed`).
/// `int code = classify(e)` and `boolean r = isRetryable(e)` are classifications, not causes.
fn carries_caught_exception(
    value: Node,
    src: &[u8],
    names: &[&str],
    throwable_typed: bool,
) -> bool {
    let value = strip_casts_and_parens(value);
    if JavaKind::of(value) == JavaKind::TernaryExpression {
        return ["consequence", "alternative"].iter().any(|field| {
            value
                .child_by_field_name(field)
                .is_some_and(|branch| carries_caught_exception(branch, src, names, throwable_typed))
        });
    }
    if is_identifier_named(value, src, names) || is_get_cause_call(value, src, names) {
        return true;
    }
    if JavaKind::of(value) == JavaKind::ArrayAccess
        && let Some(array) = value.child_by_field_name("array")
    {
        return is_get_suppressed_call(array, src, names);
    }
    JavaKind::of(value) == JavaKind::MethodInvocation
        && (throwable_typed || has_unwrap_style_name(value, src))
        && value
            .child_by_field_name("object")
            .and_then(|object| object.utf8_text(src).ok())
            .is_none_or(|object| !names.contains(&object))
        && value.child_by_field_name("arguments").is_some_and(|args| {
            let mut cursor = args.walk();
            args.named_children(&mut cursor)
                .any(|arg| is_identifier_named(strip_casts_and_parens(arg), src, names))
        })
}

fn takes_caught_as_argument(call: Node, src: &[u8], names: &[&str]) -> bool {
    call.child_by_field_name("arguments").is_some_and(|args| {
        let mut cursor = args.walk();
        args.named_children(&mut cursor)
            .any(|arg| is_identifier_named(strip_casts_and_parens(arg), src, names))
    })
}

fn is_get_suppressed_call(node: Node, src: &[u8], caught_names: &[&str]) -> bool {
    JavaKind::of(node) == JavaKind::MethodInvocation
        && node
            .child_by_field_name("object")
            .and_then(|o| o.utf8_text(src).ok())
            .is_some_and(|object| caught_names.contains(&object))
        && node
            .child_by_field_name("name")
            .and_then(|n| n.utf8_text(src).ok())
            == Some("getSuppressed")
}

fn has_unwrap_style_name(call: Node, src: &[u8]) -> bool {
    call.child_by_field_name("name")
        .and_then(|n| n.utf8_text(src).ok())
        .map(str::to_ascii_lowercase)
        .is_some_and(|name| UNWRAP_STYLE_NAMES.iter().any(|part| name.contains(part)))
}

/// The caught name plus locals declared in the catch body before `before` that carry the
/// exception (`Throwable c = e.getCause();`), so `throw new X(c)` still chains it.
fn caught_aliases<'a>(caught: Caught<'a>, before: usize, src: &'a [u8]) -> Vec<&'a str> {
    let mut names = vec![caught.name];
    crate::tree_walk::walk_preorder(caught.body, &mut |n| {
        if n.start_byte() < before
            && JavaKind::of(n) == JavaKind::VariableDeclarator
            && let Some(name) = n
                .child_by_field_name("name")
                .and_then(|nm| nm.utf8_text(src).ok())
            && let Some(value) = n.child_by_field_name("value")
            && carries_caught_exception(value, src, &names, has_throwable_declared_type(n, src))
        {
            names.push(name);
        }
        true
    });
    names
}

fn has_throwable_declared_type(declarator: Node, src: &[u8]) -> bool {
    declarator
        .parent()
        .and_then(|declaration| declaration.child_by_field_name("type"))
        .and_then(|t| t.utf8_text(src).ok())
        .is_some_and(|t| {
            t.ends_with("Exception") || t.ends_with("Error") || t.ends_with("Throwable")
        })
}

/// Words that make a comment a statement of intent about the exception being rewrapped.
const INTENT_WORDS: &[&str] = &[
    "intentional",
    "intentionally",
    "deliberate",
    "deliberately",
    "purpose",
    "design",
    "wrap",
    "wrapped",
    "wrapping",
    "rewrap",
    "cause",
    "causes",
    "rethrow",
    "rethrown",
    "trace",
    "caught",
    "exception",
    "original",
];

/// True if the comment text explains the rewrite. A bare `// TODO`, `// cleanup` or `/* */`
/// says nothing about the dropped cause and does not exempt the throw.
fn comment_states_intent(comment: Node, src: &[u8]) -> bool {
    comment.utf8_text(src).is_ok_and(|text| {
        text.to_ascii_lowercase()
            .split(|c: char| !c.is_ascii_alphabetic())
            .any(|word| INTENT_WORDS.contains(&word))
    })
}

/// True if the throw is explained or backed by a record of the exception: a comment directly
/// above the throw that states intent (see `comment_states_intent`) or an earlier logging
/// statement that dominates the throw (same block or an enclosing one, so not under an `if`,
/// in a nested try, or in a lambda) and takes the exception as an argument
/// (`log.error("...", e)`), or `e.printStackTrace()`. Either keeps the stack trace even though
/// the new exception drops it. Arbitrary calls (`cleanup(e)`, `list.add(e)`) are not records.
fn cause_recorded_before(caught: Caught, throw: Node, src: &[u8]) -> bool {
    let mut above = throw.prev_named_sibling();
    while let Some(comment) = above
        && matches!(
            JavaKind::of(comment),
            JavaKind::LineComment | JavaKind::BlockComment
        )
    {
        if comment_states_intent(comment, src) {
            return true;
        }
        above = comment.prev_named_sibling();
    }
    let mut recorded = false;
    crate::tree_walk::walk_preorder(caught.body, &mut |n| {
        if n.end_byte() > throw.start_byte() {
            return n.start_byte() < throw.start_byte();
        }
        if JavaKind::of(n) == JavaKind::ExpressionStatement
            && n.parent().is_some_and(|block| {
                matches!(
                    JavaKind::of(block),
                    JavaKind::Block | JavaKind::SwitchBlockStatementGroup
                ) && block.start_byte() <= throw.start_byte()
                    && throw.end_byte() <= block.end_byte()
            })
            && let Some(call) = n.named_child(0)
            && JavaKind::of(call) == JavaKind::MethodInvocation
        {
            recorded |= is_logging_record(call, src, caught.name);
        }
        !recorded
    });
    recorded
}

fn is_logging_record(call: Node, src: &[u8], caught_name: &str) -> bool {
    let method = call
        .child_by_field_name("name")
        .and_then(|name| name.utf8_text(src).ok());
    let on_caught = call
        .child_by_field_name("object")
        .and_then(|object| object.utf8_text(src).ok())
        == Some(caught_name);
    if on_caught {
        return method == Some("printStackTrace");
    }
    let names = [caught_name];
    method.is_some_and(|m| crate::checkers::java_swallowed_interrupt::LOGGING_METHODS.contains(&m))
        && call.child_by_field_name("arguments").is_some_and(|args| {
            let mut cursor = args.walk();
            args.named_children(&mut cursor).any(|arg| {
                let arg = strip_casts_and_parens(arg);
                is_identifier_named(arg, src, &names) || is_get_cause_call(arg, src, &names)
            })
        })
        || chains_throwable_fluently(call, src, &names)
}

/// Log4j2's fluent API records the exception through the receiver chain:
/// `log.atError().withThrowable(e).log("msg")`.
fn chains_throwable_fluently(call: Node, src: &[u8], names: &[&str]) -> bool {
    let mut current = call.child_by_field_name("object");
    while let Some(node) = current
        && JavaKind::of(node) == JavaKind::MethodInvocation
    {
        if node
            .child_by_field_name("name")
            .and_then(|n| n.utf8_text(src).ok())
            .is_some_and(|n| n == "withThrowable" || n == "setCause")
            && takes_caught_as_argument(node, src, names)
        {
            return true;
        }
        current = node.child_by_field_name("object");
    }
    false
}

fn check_throw_statement(
    node: Node,
    src: &[u8],
    enclosing_catch: Option<Caught>,
    findings: &mut Vec<Finding>,
) {
    if JavaKind::of(node) == JavaKind::ThrowStatement
        && let Some(caught) = enclosing_catch
        && let Some(expr) = node.named_child(0)
        && JavaKind::of(expr) == JavaKind::ObjectCreationExpression
        && let Some(type_node) = expr.child_by_field_name("type")
        && looks_like_throwable_type(type_node, src)
        && let Some(args) = expr.child_by_field_name("arguments")
        && args.named_child_count() > 0
        && !caught.self_describing
        && !preserves_cause(expr, src, &caught_aliases(caught, node.start_byte(), src))
        && !cause_recorded_before(caught, node, src)
    {
        let caught_name = caught.name;
        findings.push(crate::error_idiom::finding_at(
            node,
            format!(
                "throws a new exception without passing `{caught_name}` as its cause — the \
                 original stack trace is lost (SonarQube S1166)"
            ),
        ));
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(LostExceptionCauseChecker)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_source(src: &str) -> Result<Vec<Finding>> {
        crate::test_support::check_java_source(&LostExceptionCauseChecker, src)
    }

    #[test]
    fn flags_message_only_wrap_via_get_message() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { throw new RuntimeException(\"wrap: \" + e.getMessage()); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn reports_the_throw_statement_line() {
        let findings = check_source(
            "class Foo {\n void bar() {\n  try { a(); } catch (IOException e) {\n   throw new RuntimeException(\"boom\");\n  }\n }\n}",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].line, 4);
    }

    #[test]
    fn flags_message_only_wrap_with_no_reference_to_caught_exception() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { throw new RuntimeException(\"boom\"); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn allows_wrap_that_passes_caught_exception_as_cause() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { throw new RuntimeException(\"wrap\", e); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn allows_cause_only_constructor() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { throw new RuntimeException(e); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn allows_wrap_that_passes_caught_exceptions_get_cause() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOError e) { throw new RuntimeException(\"wrap\", e.getCause()); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn allows_wrap_that_passes_a_cast_get_cause() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOError e) { throw new CorruptSSTableException((Exception) e.getCause(), filename); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn still_flags_get_cause_get_message_double_drop() {
        // e.getCause().getMessage() stringifies the underlying cause too — worse than
        // the single-level e.getMessage() case, not a preserved chain.
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOError e) { throw new RuntimeException(\"wrap: \" + e.getCause().getMessage()); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn allows_bare_rethrow() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { throw e; } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn does_not_flag_new_exception_outside_a_catch_block() {
        let findings = check_source(
            "class Foo { void bar() { if (bad) { throw new RuntimeException(\"boom\"); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn does_not_flag_zero_arg_constructor() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { throw new RuntimeException(); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn does_not_flag_non_exception_named_type() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { throw new Widget(\"boom\"); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn uses_the_correct_shadowed_catch_variable_in_nested_try() {
        let findings = check_source(
            "class Foo { void bar() { \
             try { a(); } catch (IOException e) { \
                 try { b(); } catch (SQLException inner) { throw new RuntimeException(\"wrap\", inner); } \
                 throw new RuntimeException(\"outer wrap\", e); \
             } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn flags_when_nested_catch_uses_outer_catch_variable_instead_of_its_own() {
        let findings = check_source(
            "class Foo { void bar() { \
             try { a(); } catch (IOException e) { \
                 try { b(); } catch (SQLException inner) { throw new RuntimeException(\"wrap\", e); } \
             } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn allows_cause_chained_through_a_local_alias() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (ExecutionException e) { Throwable c = e.getCause(); throw new RuntimeException(c); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn allows_cause_chained_through_a_derived_local() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (Throwable t) { Throwable e = writer.abort(t); throw new RuntimeException(e); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn still_flags_local_that_only_holds_the_message() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { String msg = e.getMessage(); throw new RuntimeException(msg); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn allows_throw_after_logging_the_caught_exception() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (Throwable e) { logger.error(\"compile failed\", e); throw new InvalidRequestException(\"bad function\"); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn allows_throw_after_print_stack_trace() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { e.printStackTrace(); throw new RuntimeException(\"boom\"); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn still_flags_when_only_the_message_is_logged() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { logger.error(e.getMessage()); throw new RuntimeException(\"boom\"); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn still_flags_when_the_log_call_follows_the_throw_site_in_another_branch() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { if (x) { throw new RuntimeException(\"boom\"); } logger.error(\"late\", e); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn still_flags_when_the_caught_exception_is_only_formatted_into_a_local() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { String s = String.format(\"%s\", e); throw new RuntimeException(s); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn allows_throw_with_an_explanatory_comment_in_the_catch() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (UnauthorizedException e) { // rethrow with a friendlier message\n throw new UnauthorizedException(\"no access\"); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn allows_cause_carried_by_a_nested_wrapper() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { throw new FSReadError(new IOException(\"read failed\", e), name); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn still_flags_a_nested_wrapper_that_drops_the_cause() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { throw new FSReadError(new IOException(\"read failed\"), name); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn allows_throw_after_logging_the_get_cause() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (ExecutionException e) { logger.error(\"rebuild failed\", e.getCause()); throw new RuntimeException(\"rebuild failed\"); } } }",
        )
        .unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn still_flags_when_the_comment_is_not_next_to_the_throw() {
        let findings = check_source(
            "class Foo { void bar() { try { a(); } catch (IOException e) { // clean up\n cleanup(); throw new RuntimeException(e.getMessage()); } } }",
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    fn flagged(catch_body: &str) -> usize {
        let src = format!(
            "class Foo {{ void bar() {{ try {{ a(); }} catch (IOException e) {{ {catch_body} }} }} }}"
        );
        check_source(&src).unwrap().len()
    }

    #[test]
    fn still_flags_when_an_arbitrary_call_merely_takes_the_exception() {
        for body in [
            "cleanup(e); throw new RuntimeException(\"failed\");",
            "list.add(e); throw new RuntimeException(\"failed\");",
            "JVMStabilityInspector.inspectThrowable(e); throw new RuntimeException(\"failed\");",
        ] {
            assert_eq!(flagged(body), 1, "{body}");
        }
    }

    #[test]
    fn still_flags_when_the_logging_does_not_dominate_the_throw() {
        for body in [
            "if (x) { log.error(\"a\", e); } throw new RuntimeException(\"failed\");",
            "if (x) log.error(\"a\", e); throw new RuntimeException(\"failed\");",
            "try { b(); } catch (Exception x) { log.error(\"a\", e); } throw new RuntimeException(\"failed\");",
            "Runnable r = () -> { log.error(\"a\", e); }; throw new RuntimeException(\"failed\");",
        ] {
            assert_eq!(flagged(body), 1, "{body}");
        }
    }

    #[test]
    fn allows_logging_in_an_enclosing_block_of_the_throw() {
        for body in [
            "log.error(\"a\", e); if (x) { throw new RuntimeException(\"failed\"); }",
            "System.err.format(\"%s\", e); throw new RuntimeException(\"failed\");",
        ] {
            assert_eq!(flagged(body), 0, "{body}");
        }
    }

    #[test]
    fn still_flags_a_local_that_only_classifies_the_exception() {
        for body in [
            "int code = classify(e); throw new RuntimeException(code);",
            "boolean r = isRetryable(e); throw new RuntimeException(\"failed\", r);",
            "String m = describe(e); throw new RuntimeException(m);",
            "String s = e.toString(); throw new RuntimeException(s);",
        ] {
            assert_eq!(flagged(body), 1, "{body}");
        }
    }

    #[test]
    fn allows_aliases_that_can_be_the_exception() {
        for body in [
            "Throwable c = unwrap(e); throw new RuntimeException(c);",
            "var c = Throwables.getRootCause(e); throw new RuntimeException(c);",
            "Throwable c = e.getSuppressed()[0]; throw new RuntimeException(c);",
            "Throwable c = (e.getCause()); throw new RuntimeException(c);",
            "Exception c = (Exception) e; throw new RuntimeException(c);",
        ] {
            assert_eq!(flagged(body), 0, "{body}");
        }
    }

    #[test]
    fn allows_logging_through_casts_fluent_calls_and_switch_groups() {
        for body in [
            "log.error(\"m\", (Throwable) e); throw new RuntimeException(\"failed\");",
            "log.atError().withThrowable(e).log(\"m\"); throw new RuntimeException(\"failed\");",
            "log.atError().setCause(e).log(\"m\"); throw new RuntimeException(\"failed\");",
            "switch (k) { case 1: log.error(\"m\", e); throw new RuntimeException(\"failed\"); default: break; }",
        ] {
            assert_eq!(flagged(body), 0, "{body}");
        }
    }

    #[test]
    fn still_flags_a_fluent_log_that_does_not_carry_the_exception() {
        assert_eq!(
            flagged(
                "log.atError().withThrowable(other).log(\"m\"); throw new RuntimeException(\"failed\");"
            ),
            1
        );
        assert_eq!(
            flagged(
                "switch (k) { case 1: log.error(\"m\", e); break; case 2: throw new RuntimeException(\"failed\"); }"
            ),
            1
        );
    }

    #[test]
    fn allows_cast_and_unwrap_style_direct_cause_arguments() {
        for body in [
            "throw new RuntimeException(\"x\", (Throwable) e);",
            "throw new RuntimeException(\"x\", unwrap(e));",
            "throw new RuntimeException(\"x\", Throwables.getRootCause(e));",
        ] {
            assert_eq!(flagged(body), 0, "{body}");
        }
        assert_eq!(
            flagged("throw new RuntimeException(\"x\", describe(e));"),
            1
        );
    }

    #[test]
    fn a_call_made_on_the_exception_is_a_read_not_an_alias() {
        assert_eq!(
            flagged("Throwable c = e.describeWith(e); throw new RuntimeException(c);"),
            1
        );
    }

    #[test]
    fn still_flags_a_nested_non_throwable_wrapper() {
        assert_eq!(
            flagged("throw new RuntimeException(\"failed\", new Foo(e));"),
            1
        );
        assert_eq!(
            flagged("throw new RuntimeException(new Context(e.getMessage()));"),
            1
        );
    }

    #[test]
    fn nested_wrapper_must_be_named_like_a_throwable() {
        assert_eq!(
            flagged("throw new RuntimeException(\"failed\", new Wrapper(e));"),
            1
        );
        assert_eq!(
            flagged("throw new RuntimeException(\"failed\", new ExecutionError(e));"),
            0
        );
    }

    #[test]
    fn only_a_comment_stating_intent_exempts_the_throw() {
        for body in [
            "// TODO\n throw new RuntimeException(\"failed\");",
            "/* */ throw new RuntimeException(\"failed\");",
            "/* cleanup */ throw new RuntimeException(\"failed\");",
            "// because the disk is full\n throw new RuntimeException(\"failed\");",
        ] {
            assert_eq!(flagged(body), 1, "{body}");
        }
        for body in [
            "// intentional: do not leak internals\n throw new RuntimeException(\"failed\");",
            "/* deliberately not wrapped */ throw new RuntimeException(\"failed\");",
            "// the caught exception has the wrong CL\n // (CASSANDRA-7947)\n throw new RuntimeException(\"failed\");",
        ] {
            assert_eq!(flagged(body), 0, "{body}");
        }
    }

    fn flagged_in_try(try_body: &str, catch_type: &str, throw: &str) -> usize {
        check_source(&format!(
            "class Foo {{ void bar() {{ try {{ {try_body} }} catch ({catch_type} e) {{ {throw} }} }} }}"
        ))
        .unwrap()
        .len()
    }

    #[test]
    fn self_describing_conversion_failures_are_not_flagged() {
        let throw = "throw new ConfigurationException(\"bad value \" + v);";
        for catch_type in [
            "NumberFormatException",
            "java.lang.NumberFormatException",
            "final ClassCastException",
            "UnknownHostException",
            "ClassNotFoundException",
            "BufferUnderflowException | IndexOutOfBoundsException",
            "ClassCastException | MarshalException",
        ] {
            assert_eq!(flagged_in_try("a();", catch_type, throw), 0, "{catch_type}");
        }
    }

    #[test]
    fn broad_or_mixed_catch_types_are_still_flagged() {
        let throw = "throw new ConfigurationException(\"bad value \" + v);";
        for catch_type in [
            "Exception",
            "IOException",
            "NumberFormatException | IOException",
            "IllegalArgumentException",
        ] {
            assert_eq!(flagged_in_try("a();", catch_type, throw), 1, "{catch_type}");
        }
    }

    #[test]
    fn illegal_argument_around_a_conversion_is_not_flagged() {
        let throw = "throw new ConfigurationException(\"bad value \" + v);";
        for try_body in [
            "x = Enum.valueOf(T.class, v);",
            "d = Double.parseDouble(v);",
        ] {
            assert_eq!(
                flagged_in_try(try_body, "IllegalArgumentException", throw),
                0,
                "{try_body}"
            );
        }
        assert_eq!(
            flagged_in_try("x = build(v);", "IllegalArgumentException", throw),
            1
        );
    }

    #[test]
    fn conditional_alias_and_target_exception_carry_the_cause() {
        assert_eq!(
            flagged("Throwable c = w == null ? e : w.abort(e); throw new RuntimeException(c);"),
            0
        );
        assert_eq!(
            flagged(
                "Throwable c = e.getTargetException(); throw new ConfigurationException(c.getMessage(), c);"
            ),
            0
        );
        assert_eq!(
            flagged(
                "Throwable c = w == null ? e : w.label(); throw new RuntimeException(\"x\" + c);"
            ),
            1
        );
    }

    #[test]
    fn empty_file_produces_no_findings() {
        let findings = check_source("class Foo { }").unwrap();
        assert!(findings.is_empty());
    }
}
