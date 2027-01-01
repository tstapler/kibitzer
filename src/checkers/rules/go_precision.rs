//! Go-only precision exemptions for `SyntaxRulesChecker`, each backed by the independent-labeler
//! study in `docs/ppv-results.md` ("Go precision exemptions" in `docs/syntax-rules.md` lists the
//! evidence). Every helper is reached only when `LangRuleConfig::precision_exemptions` is set.

use super::*;
use crate::tree_walk::{ancestor_where, any_descendant, walk_preorder};

/// `_test.go` and test-directory files, plus Go's importable test-helper convention
/// (`testing.go`, `test_*.go`, `testing_*.go`, `*_testing.go`), which `is_test_file` cannot see.
pub(super) fn is_test_code(file: &Path, kind: FileKind) -> bool {
    kind.test || has_test_support_name(file)
}

fn has_test_support_name(file: &Path) -> bool {
    let Some(name) = file.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    let Some(stem) = lower.strip_suffix(".go") else {
        return false;
    };
    matches!(stem, "test" | "testing")
        || stem.starts_with("test_")
        || stem.starts_with("testing_")
        || stem.ends_with("_testing")
}

/// Blank `_` parameters: a placeholder that satisfies a signature, not an input to name.
pub(super) fn blank_param_count(params: Node, src: &[u8]) -> usize {
    let mut count = 0;
    let mut cursor = params.walk();
    for decl in params.children(&mut cursor) {
        if !matches!(
            GoKind::of(decl),
            GoKind::ParameterDeclaration | GoKind::VariadicParameterDeclaration
        ) {
            continue;
        }
        let mut name_cursor = decl.walk();
        count += decl
            .children_by_field_name("name", &mut name_cursor)
            .filter(|name| name.utf8_text(src) == Ok("_"))
            .count();
    }
    count
}

fn callee_identifier<'a>(call: Node, src: &'a [u8]) -> Option<&'a str> {
    let callee = call.child_by_field_name("function")?;
    (GoKind::of(callee) == GoKind::Identifier)
        .then(|| callee.utf8_text(src).ok())
        .flatten()
}

fn is_call(node: Node) -> bool {
    GoKind::of(node) == GoKind::CallExpression
}

const CONVERSION_TYPES: &[&str] = &[
    "int", "int8", "int16", "int32", "int64", "uint", "uint8", "uint16", "uint32", "uint64",
    "uintptr", "float32", "float64", "byte", "rune", "string",
];

/// `int(x)`, `float64(x)`: a conversion to a predeclared type is not a call that runs logic.
pub(super) fn is_builtin_conversion(call: Node, src: &[u8]) -> bool {
    callee_identifier(call, src).is_some_and(|name| CONVERSION_TYPES.contains(&name))
}

/// True when `node` sits in a function whose name says it compares values (`Equal`, `equalFoo`,
/// `configEntryEquivalent`): field-by-field comparison chains are that function's whole job.
pub(super) fn in_equality_function(node: Node, cfg: &LangRuleConfig, src: &[u8]) -> bool {
    ancestor_where(node, |n| cfg.function_kinds.contains(&n.kind()))
        .and_then(|f| f.child_by_field_name("name"))
        .and_then(|name| name.utf8_text(src).ok())
        .is_some_and(|name| {
            let lower = name.to_ascii_lowercase();
            lower.contains("equal") || lower.contains("equivalent")
        })
}

/// True when `stmt` is followed by anything beyond one closing `return`: a run of early-exit
/// guards ahead of real work is the guard-clause style `deep-nesting` itself recommends, and
/// folding it into one condition would only be sensible when the returns end the block.
pub(super) fn precedes_real_work(stmt: Node) -> bool {
    let mut following =
        std::iter::successors(stmt.next_named_sibling(), |n| n.next_named_sibling())
            .filter(|n| GoKind::of(*n) != GoKind::Comment);
    match (following.next(), following.next()) {
        (None, _) => false,
        (Some(only), None) => GoKind::of(only) != GoKind::ReturnStatement,
        (Some(_), Some(_)) => true,
    }
}

/// Calls in `node` other than `len`/`cap`, with the first one found.
fn calls_beyond_len_cap<'a>(node: Node<'a>, src: &[u8]) -> (usize, Option<Node<'a>>) {
    let mut found = (0, None);
    walk_preorder(node, &mut |n| {
        if is_call(n) && !matches!(callee_identifier(n, src), Some("len" | "cap")) {
            found = (found.0 + 1, found.1.or(Some(n)));
        }
        true
    });
    found
}

/// A `&&`/`||` chain whose terms are each a comparison or one predicate call taking arguments
/// (`strings.Contains(s, "x")`, `reflect.DeepEqual(a, b)`): a comparison written as a call, so
/// the chain is a list of independent facts. A no-argument method call (`a.Ok()`) hides its
/// logic behind the receiver and keeps the chain countable.
pub(super) fn terms_are_simple_predicates(condition: Node, src: &[u8]) -> bool {
    match GoKind::of(condition) {
        GoKind::ParenthesizedExpression => condition
            .named_child(0)
            .is_some_and(|inner| terms_are_simple_predicates(inner, src)),
        GoKind::BinaryExpression if matches!(operator_kind(condition), Some("&&" | "||")) => {
            ["left", "right"].iter().all(|side| {
                condition
                    .child_by_field_name(side)
                    .is_some_and(|term| terms_are_simple_predicates(term, src))
            })
        }
        _ => match calls_beyond_len_cap(condition, src) {
            (0, _) => true,
            (1, Some(call)) => call
                .child_by_field_name("arguments")
                .is_some_and(|args| args.named_child_count() > 0),
            _ => false,
        },
    }
}

/// A flag read exactly once (the single branch) gates one block rather than selecting a mode.
pub(super) fn is_single_read(references: usize) -> bool {
    references == 1
}

/// A body at least three quarters of which is one switch/select with four or more cases: a
/// dispatch table (wire codec, option parser) where Extract Function only moves the cases.
pub(super) fn is_dispatch_body(body: Node, body_lines: usize) -> bool {
    let mut widest: Option<(usize, usize)> = None;
    walk_preorder(body, &mut |n| {
        if GoKind::of(n) == GoKind::FuncLiteral {
            return false;
        }
        if matches!(
            GoKind::of(n),
            GoKind::ExpressionSwitchStatement
                | GoKind::TypeSwitchStatement
                | GoKind::SelectStatement
        ) {
            let lines = n.end_position().row - n.start_position().row + 1;
            let mut cursor = n.walk();
            let cases = n
                .named_children(&mut cursor)
                .filter(|c| {
                    matches!(
                        GoKind::of(*c),
                        GoKind::ExpressionCase
                            | GoKind::TypeCase
                            | GoKind::CommunicationCase
                            | GoKind::DefaultCase
                    )
                })
                .count();
            if widest.is_none_or(|(w, _)| lines > w) {
                widest = Some((lines, cases));
            }
        }
        true
    });
    widest.is_some_and(|(lines, cases)| cases >= 4 && lines * 4 >= body_lines * 3)
}

/// An untyped argument bag (`any`, `interface{}`, `map[string]any`): not a collaborator.
fn is_untyped_bag(ty: Node, src: &[u8]) -> bool {
    let Ok(text) = ty.utf8_text(src) else {
        return false;
    };
    let text: String = text.split_whitespace().collect();
    let is_any = |t: &str| t == "any" || t == "interface{}";
    is_any(&text)
        || text
            .strip_prefix("map[")
            .is_some_and(|rest| rest.split_once(']').is_some_and(|(_, v)| is_any(v)))
}

/// `NewFoo(...)`/`newFoo(...)` taking at most two scalar parameters and no untyped bag: it wires
/// collaborators together, and the signature is the dependency list, not a bag of settings.
pub(super) fn is_dependency_constructor(decl: Node, params: Node, src: &[u8]) -> bool {
    if GoKind::of(decl) != GoKind::FunctionDeclaration {
        return false;
    }
    let named = decl
        .child_by_field_name("name")
        .and_then(|n| n.utf8_text(src).ok())
        .and_then(|n| n.strip_prefix("New").or_else(|| n.strip_prefix("new")));
    if !named.is_some_and(|rest| rest.chars().next().is_none_or(|c| c.is_uppercase())) {
        return false;
    }
    let mut scalars = 0;
    let mut cursor = params.walk();
    for decl in params.named_children(&mut cursor) {
        if decl
            .child_by_field_name("type")
            .is_some_and(|t| is_untyped_bag(t, src))
        {
            return false;
        }
        let is_scalar = decl.child_by_field_name("type").is_some_and(|t| {
            GoKind::of(t) == GoKind::TypeIdentifier
                && t.utf8_text(src)
                    .is_ok_and(|t| t == "bool" || CONVERSION_TYPES.contains(&t))
        });
        if is_scalar {
            let mut names = decl.walk();
            scalars += decl.children_by_field_name("name", &mut names).count();
        }
    }
    scalars <= 2
}

const COMPARISON_OPERATORS: &[&str] = &["==", "!=", "<", "<=", ">", ">="];

fn is_numeric_or_rune_literal(node: Node) -> bool {
    matches!(
        GoKind::of(node),
        GoKind::IntLiteral | GoKind::FloatLiteral | GoKind::RuneLiteral
    )
}

fn operator_kind<'a>(binary: Node<'a>) -> Option<&'a str> {
    binary.child_by_field_name("operator").map(|op| op.kind())
}

/// A condition built only from comparisons against a numeric or rune literal joined by `&&`/`||`/`!`
/// (`c >= '0' && c <= '9' || c == 'x'`): a character class or range table, not logic to name.
pub(super) fn is_literal_comparison_chain(condition: Node) -> bool {
    !any_descendant(condition, is_call) && only_literal_comparisons(condition)
}

fn only_literal_comparisons(node: Node) -> bool {
    match GoKind::of(node) {
        GoKind::ParenthesizedExpression => {
            node.named_child(0).is_some_and(only_literal_comparisons)
        }
        GoKind::UnaryExpression => {
            operator_kind(node) == Some("!")
                && node
                    .child_by_field_name("operand")
                    .is_some_and(only_literal_comparisons)
        }
        GoKind::BinaryExpression => match operator_kind(node) {
            Some("&&" | "||") => ["left", "right"].iter().all(|side| {
                node.child_by_field_name(side)
                    .is_some_and(only_literal_comparisons)
            }),
            Some(op) if COMPARISON_OPERATORS.contains(&op) => {
                ["left", "right"].iter().any(|side| {
                    node.child_by_field_name(side)
                        .is_some_and(is_numeric_or_rune_literal)
                })
            }
            _ => false,
        },
        _ => false,
    }
}

fn is_constant_operand(node: Node) -> bool {
    matches!(
        GoKind::of(node),
        GoKind::Nil
            | GoKind::True
            | GoKind::False
            | GoKind::IntLiteral
            | GoKind::FloatLiteral
            | GoKind::RuneLiteral
            | GoKind::InterpretedStringLiteral
            | GoKind::RawStringLiteral
    )
}

/// `if a.X != b.X { return false }`: one link of a field-by-field equality method. Only a `!=`
/// between two non-constant operands qualifies; `x != nil` or `x != ""` is a real guard.
pub(super) fn is_equality_guard(condition: Node, returned: &str) -> bool {
    returned == "false"
        && GoKind::of(condition) == GoKind::BinaryExpression
        && operator_kind(condition) == Some("!=")
        && ["left", "right"].iter().all(|side| {
            condition
                .child_by_field_name(side)
                .is_some_and(|operand| !is_constant_operand(operand))
        })
}

/// Literals that name no value: an import path, a printf-style format string, or the message
/// argument of an error/log call. Also keeps the existing `slog` key-position exemption.
pub(super) fn is_non_value_literal(node: Node, src: &[u8]) -> bool {
    go_is_slog_key_literal(node, src)
        || is_import_path(node)
        || is_format_string(node, src)
        || is_message_argument(node, src)
}

fn is_import_path(node: Node) -> bool {
    node.parent()
        .is_some_and(|p| GoKind::of(p) == GoKind::ImportSpec)
}

fn is_string_literal(node: Node) -> bool {
    matches!(
        GoKind::of(node),
        GoKind::InterpretedStringLiteral | GoKind::RawStringLiteral
    )
}

/// True when the string holds a printf verb (`%s`, `%w`, `%-10.3f`); `%%` alone is not one.
fn is_format_string(node: Node, src: &[u8]) -> bool {
    if !is_string_literal(node) {
        return false;
    }
    let Ok(text) = node.utf8_text(src) else {
        return false;
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            continue;
        }
        while chars.next_if(|c| "+-# 0123456789.*".contains(*c)).is_some() {}
        match chars.next() {
            Some('%') | None => {}
            Some(verb) if verb.is_ascii_alphabetic() => return true,
            Some(_) => {}
        }
    }
    false
}

const MESSAGE_CALLEES: &[&str] = &[
    "Errorf", "Fatalf", "Fatal", "Panicf", "Sprintf", "Printf", "Println", "Logf", "Skipf",
    "Debug", "Info", "Warn", "Error",
];

/// The message of `fmt.Errorf`, `errors.New`, `log.Fatal`, `logger.Debug` and similar: first argument
/// (second for `Fprintf`).
fn is_message_argument(node: Node, src: &[u8]) -> bool {
    if !is_string_literal(node) {
        return false;
    }
    let Some(args) = node
        .parent()
        .filter(|p| GoKind::of(*p) == GoKind::ArgumentList)
    else {
        return false;
    };
    let Some(callee) = args
        .parent()
        .filter(|c| is_call(*c))
        .and_then(|c| c.child_by_field_name("function"))
        .filter(|f| GoKind::of(*f) == GoKind::SelectorExpression)
    else {
        return false;
    };
    let name = callee
        .child_by_field_name("field")
        .and_then(|f| f.utf8_text(src).ok())
        .unwrap_or("");
    let operand = callee
        .child_by_field_name("operand")
        .and_then(|o| o.utf8_text(src).ok())
        .unwrap_or("");
    let mut cursor = args.walk();
    let position = args.named_children(&mut cursor).position(|a| a == node);
    match name {
        "New" => operand == "errors" && position == Some(0),
        "Fprintf" | "Fprintln" => position == Some(1),
        _ => MESSAGE_CALLEES.contains(&name) && position == Some(0),
    }
}

/// `0o755`, `0644`: a Go file-permission literal (three octal digits behind a `0`/`0o` prefix).
pub(super) fn is_file_mode_literal(value: &str) -> bool {
    let digits = value
        .strip_prefix("0o")
        .or_else(|| value.strip_prefix("0O"))
        .or_else(|| value.strip_prefix('0'));
    digits.is_some_and(|d| d.len() == 3 && d.bytes().all(|b| (b'0'..=b'7').contains(&b)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_support_names_match_go_helper_conventions() {
        for name in [
            "testing.go",
            "test.go",
            "test_helpers.go",
            "testing_tproxy.go",
            "allocator_testing.go",
        ] {
            assert!(has_test_support_name(Path::new(name)), "{name}");
        }
        for name in [
            "contest.go",
            "latest.go",
            "attesting.go",
            "tester.go",
            "main.go",
        ] {
            assert!(!has_test_support_name(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn file_mode_literal_needs_three_octal_digits() {
        for v in ["0o755", "0644", "0o600", "0O777"] {
            assert!(is_file_mode_literal(v), "{v}");
        }
        for v in ["0", "0o8", "755", "0x755", "0o75", "01234"] {
            assert!(!is_file_mode_literal(v), "{v}");
        }
    }
}
