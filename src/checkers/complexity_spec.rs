//! Per-language vocabulary for the cyclomatic-complexity walk shared by `file-complexity`
//! (Go) and `file-complexity-rust`. The algorithm lives here once; a language supplies
//! only node-kind names. Kinds are strings (a `const`-friendly table) and a test pins
//! them to the typed `GoKind`/`RustKind` variants so a typo cannot silently never match.

use std::sync::OnceLock;

use tree_sitter::Node;

use crate::checker::Language;

pub(crate) struct ComplexitySpec {
    pub function_kinds: &'static [&'static str],
    /// Each node of one of these kinds adds one decision point.
    pub branch_kinds: &'static [&'static str],
    /// `(container, arm kinds)`: a container adds one per arm except the last (the catch-all).
    // Inert for Go (no arm container).
    pub arm_container: Option<(&'static str, &'static [&'static str])>,
    pub binary_kind: &'static str,
    // Inert for Go, whose `function_declaration` cannot nest.
    /// A nested function is its own complexity root and is not summed into its parent.
    pub nested_functions_are_roots: bool,
}

pub(crate) fn go_spec() -> &'static ComplexitySpec {
    static GO_SPEC: OnceLock<ComplexitySpec> = OnceLock::new();
    GO_SPEC.get_or_init(|| ComplexitySpec {
        // Reuses rules.rs's table so the two cannot drift apart.
        function_kinds: crate::checkers::rules::lang_config(Language::Go).function_kinds,
        branch_kinds: &[
            "if_statement",
            "for_statement",
            "expression_case",
            "type_case",
            "communication_case",
        ],
        arm_container: None,
        binary_kind: "binary_expression",
        // Go grammar has no nested `function_declaration`; closures are summed in.
        nested_functions_are_roots: false,
    })
}

pub(crate) const RUST_SPEC: ComplexitySpec = ComplexitySpec {
    function_kinds: &["function_item"],
    branch_kinds: &[
        "if_expression",
        "for_expression",
        "while_expression",
        "loop_expression",
    ],
    arm_container: Some(("match_block", &["match_arm"])),
    binary_kind: "binary_expression",
    nested_functions_are_roots: true,
};

// The five non-Rust specs below are modelled on ESLint's `complexity` rule: every function-like
// node, lambdas included, is its own root, and `catch`, the ternary and the null-coalescing
// operator count alongside `if`, loops, cases and `&&`/`||`. Deliberately not counted (ESLint or
// mccabe do): logical assignment (`||=`), default parameters, comprehension clauses, Java
// instance-initializer blocks. A `switch`/`match`/`when` adds one per arm but the last, so one
// with no catch-all undercounts by one (Rust and exhaustive `when` have none to find).

/// Shared by the TypeScript and JavaScript grammars, which name these kinds identically.
const ECMASCRIPT_SPEC: ComplexitySpec = ComplexitySpec {
    function_kinds: &[
        "function_declaration",
        "generator_function_declaration",
        "function_expression",
        "generator_function",
        "method_definition",
        "arrow_function",
    ],
    branch_kinds: &[
        "if_statement",
        "for_statement",
        "for_in_statement",
        "while_statement",
        "do_statement",
        "switch_case",
        "catch_clause",
        "ternary_expression",
    ],
    arm_container: None,
    binary_kind: "binary_expression",
    nested_functions_are_roots: true,
};

pub(crate) const TYPESCRIPT_SPEC: ComplexitySpec = ECMASCRIPT_SPEC;
pub(crate) const JAVASCRIPT_SPEC: ComplexitySpec = ECMASCRIPT_SPEC;

pub(crate) const PYTHON_SPEC: ComplexitySpec = ComplexitySpec {
    function_kinds: &["function_definition", "lambda"],
    branch_kinds: &[
        "if_statement",
        "elif_clause",
        "for_statement",
        "while_statement",
        "except_clause",
        "except_group_clause",
        "conditional_expression",
    ],
    // `match` cases sit in a plain `block`; every other block has no `case_clause` child, so
    // the saturating subtraction leaves it at zero.
    arm_container: Some(("block", &["case_clause"])),
    binary_kind: "boolean_operator",
    nested_functions_are_roots: true,
};

pub(crate) const JAVA_SPEC: ComplexitySpec = ComplexitySpec {
    function_kinds: &[
        "method_declaration",
        "constructor_declaration",
        "compact_constructor_declaration",
        "static_initializer",
        "lambda_expression",
    ],
    branch_kinds: &[
        "if_statement",
        "for_statement",
        "enhanced_for_statement",
        "while_statement",
        "do_statement",
        "catch_clause",
        "ternary_expression",
    ],
    // Old-style `case:` groups and arrow `case ->` rules never mix in one switch.
    arm_container: Some((
        "switch_block",
        &["switch_block_statement_group", "switch_rule"],
    )),
    binary_kind: "binary_expression",
    nested_functions_are_roots: true,
};

pub(crate) const KOTLIN_SPEC: ComplexitySpec = ComplexitySpec {
    function_kinds: &[
        "function_declaration",
        "anonymous_function",
        "secondary_constructor",
        "anonymous_initializer",
        "getter",
        "setter",
        "lambda_literal",
    ],
    branch_kinds: &[
        "if_expression",
        "for_statement",
        "while_statement",
        "do_while_statement",
        "catch_block",
    ],
    arm_container: Some(("when_expression", &["when_entry"])),
    binary_kind: "binary_expression",
    nested_functions_are_roots: true,
};

impl ComplexitySpec {
    pub(crate) fn is_function(&self, node: Node) -> bool {
        // Named only: Python's `lambda` keyword token shares its kind with the `lambda` node.
        node.is_named() && self.function_kinds.contains(&node.kind())
    }

    /// Decision points under `node` (not counting the implicit +1 of the function itself).
    /// `skip` prunes a whole subtree to zero (Go's `t.Run` subtests).
    pub(crate) fn decision_points(&self, node: Node, skip: &dyn Fn(Node) -> bool) -> usize {
        if skip(node) {
            return 0;
        }
        let mut count = self.own_points(node);
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if self.nested_functions_are_roots && self.is_function(child) {
                continue;
            }
            count += self.decision_points(child, skip);
        }
        count
    }

    fn own_points(&self, node: Node) -> usize {
        let kind = node.kind();
        if self.branch_kinds.contains(&kind) {
            return 1;
        }
        if let Some((container, arms)) = self.arm_container
            && kind == container
        {
            return node
                .named_children(&mut node.walk())
                .filter(|c| arms.contains(&c.kind()))
                .count()
                .saturating_sub(1);
        }
        if kind == self.binary_kind {
            return usize::from(is_short_circuit(node));
        }
        0
    }
}

fn is_short_circuit(binary_expression: Node) -> bool {
    binary_expression
        .child_by_field_name("operator")
        // Anonymous tokens with no typed-kind variant: `??` is TypeScript/JavaScript, `?:`
        // Kotlin's elvis, `and`/`or` Python's. No Go or Rust binary operator spells any of them.
        .is_some_and(|op| matches!(op.kind(), "&&" | "||" | "??" | "?:" | "and" | "or"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node_kind::{GoKind, RustKind};

    #[test]
    fn go_kinds_match_typed_variants() {
        let spec = go_spec();
        let typed = [
            GoKind::IfStatement,
            GoKind::ForStatement,
            GoKind::ExpressionCase,
            GoKind::TypeCase,
            GoKind::CommunicationCase,
        ];
        let want: Vec<&str> = typed.iter().map(|k| k.as_str()).collect();
        assert_eq!(spec.branch_kinds, want.as_slice());
        assert_eq!(spec.binary_kind, GoKind::BinaryExpression.as_str());
    }

    fn parse_rust_binary(src: &str) -> bool {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_rust::LANGUAGE.into())
            .unwrap();
        let tree = parser.parse(src, None).unwrap();
        let mut stack = vec![tree.root_node()];
        while let Some(n) = stack.pop() {
            if n.kind() == "binary_expression" {
                return is_short_circuit(n);
            }
            let mut c = n.walk();
            stack.extend(n.children(&mut c));
        }
        panic!("no binary_expression in {src}");
    }

    #[test]
    fn short_circuit_covers_both_operators_and_not_others() {
        assert!(parse_rust_binary("fn f(a: bool, b: bool) { a && b; }"));
        assert!(parse_rust_binary("fn f(a: bool, b: bool) { a || b; }"));
        assert!(!parse_rust_binary("fn f(a: i32, b: i32) { a + b; }"));
    }

    #[test]
    fn rust_kinds_match_typed_variants() {
        let typed = [
            RustKind::IfExpression,
            RustKind::ForExpression,
            RustKind::WhileExpression,
            RustKind::LoopExpression,
        ];
        let want: Vec<&str> = typed.iter().map(|k| k.as_str()).collect();
        assert_eq!(RUST_SPEC.branch_kinds, want.as_slice());
        assert_eq!(RUST_SPEC.function_kinds, [RustKind::FunctionItem.as_str()]);
        assert_eq!(
            RUST_SPEC.arm_container,
            Some((
                RustKind::MatchBlock.as_str(),
                &[RustKind::MatchArm.as_str()][..]
            ))
        );
        assert_eq!(RUST_SPEC.binary_kind, RustKind::BinaryExpression.as_str());
    }
}
