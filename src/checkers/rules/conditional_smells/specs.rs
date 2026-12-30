//! Per-language `ConditionalSmellsSpec`s for TypeScript, JavaScript, Python, Java and Kotlin.
//! Node kinds verified against each grammar's `to_sexp()` output.

use super::{
    ConditionalSmellsSpec, IfParts, Language, Node, field_if_parts, is_bool_literal,
    never_member_name,
};

/// The spec for a language whose conditional smells are available; Rust and Bash have none.
pub(in crate::checkers::rules) fn spec_for(
    lang: Language,
) -> Option<&'static ConditionalSmellsSpec> {
    match lang {
        Language::Go => Some(&super::GO_SPEC),
        Language::TypeScript | Language::Tsx | Language::JavaScript => Some(&JS_TS_SPEC),
        Language::Python => Some(&PYTHON_SPEC),
        Language::Java => Some(&JAVA_SPEC),
        Language::Kotlin => Some(&KOTLIN_SPEC),
        Language::Rust | Language::Bash => None,
    }
}

const JS_TS_SPEC: ConditionalSmellsSpec = ConditionalSmellsSpec {
    identifier_kind: "identifier",
    read_identifier_kinds: &[
        "shorthand_property_identifier",
        "shorthand_property_identifier_pattern",
    ],
    template_text_kind: None,
    bool_literal_kinds: &["true", "false"],
    bool_literal_texts: &[],
    closure_kinds: &[
        "arrow_function",
        "function_expression",
        "function_declaration",
        "generator_function",
        "generator_function_declaration",
        "method_definition",
    ],
    loop_kinds: &["while_statement", "for_statement"],
    assignment_kind: "assignment_expression",
    target_list_kind: None,
    expression_statement_kind: Some("expression_statement"),
    statement_list_kinds: &["statement_block"],
    iteration_exit_kinds: &["break_statement", "continue_statement"],
    iteration_exit_texts: &[],
    nested_breakable_kinds: &[
        "switch_statement",
        "while_statement",
        "for_statement",
        "for_in_statement",
        "do_statement",
    ],
    first_assignment_declares: false,
    bool_decl: declarator_bool_decl,
    loop_condition: field_loop_condition,
    is_member_name: never_member_name,
    if_parts: field_if_parts,
};

const PYTHON_SPEC: ConditionalSmellsSpec = ConditionalSmellsSpec {
    identifier_kind: "identifier",
    read_identifier_kinds: &[],
    template_text_kind: None,
    bool_literal_kinds: &["true", "false"],
    bool_literal_texts: &[],
    closure_kinds: &["function_definition", "lambda"],
    loop_kinds: &["while_statement"],
    assignment_kind: "assignment",
    target_list_kind: None,
    expression_statement_kind: Some("expression_statement"),
    statement_list_kinds: &["block"],
    iteration_exit_kinds: &["break_statement", "continue_statement"],
    iteration_exit_texts: &[],
    nested_breakable_kinds: &["while_statement", "for_statement"],
    first_assignment_declares: true,
    bool_decl: python_bool_decl,
    loop_condition: field_loop_condition,
    is_member_name: python_member_name,
    if_parts: field_if_parts,
};

const JAVA_SPEC: ConditionalSmellsSpec = ConditionalSmellsSpec {
    identifier_kind: "identifier",
    read_identifier_kinds: &[],
    template_text_kind: None,
    bool_literal_kinds: &["true", "false"],
    bool_literal_texts: &[],
    closure_kinds: &["lambda_expression", "class_body"],
    loop_kinds: &["while_statement", "for_statement"],
    assignment_kind: "assignment_expression",
    target_list_kind: None,
    expression_statement_kind: Some("expression_statement"),
    statement_list_kinds: &["block"],
    iteration_exit_kinds: &["break_statement", "continue_statement"],
    iteration_exit_texts: &[],
    nested_breakable_kinds: &[
        "switch_expression",
        "switch_statement",
        "while_statement",
        "for_statement",
        "enhanced_for_statement",
        "do_statement",
    ],
    first_assignment_declares: false,
    bool_decl: declarator_bool_decl,
    loop_condition: field_loop_condition,
    is_member_name: java_member_name,
    if_parts: field_if_parts,
};

/// Kotlin's grammar has no `true`/`false` or `break`/`continue` nodes (they parse as plain
/// identifiers) and no field names on `if_expression` beyond `condition`.
const KOTLIN_SPEC: ConditionalSmellsSpec = ConditionalSmellsSpec {
    identifier_kind: "identifier",
    read_identifier_kinds: &[],
    template_text_kind: Some("string_content"),
    bool_literal_kinds: &["identifier"],
    bool_literal_texts: &["true", "false"],
    closure_kinds: &[
        "lambda_literal",
        "anonymous_function",
        "function_declaration",
    ],
    loop_kinds: &["while_statement"],
    assignment_kind: "assignment",
    target_list_kind: None,
    expression_statement_kind: None,
    statement_list_kinds: &["block"],
    iteration_exit_kinds: &["identifier"],
    iteration_exit_texts: &["break", "continue"],
    nested_breakable_kinds: &["while_statement", "for_statement", "do_while_statement"],
    first_assignment_declares: false,
    bool_decl: kotlin_bool_decl,
    loop_condition: field_loop_condition,
    is_member_name: kotlin_member_name,
    if_parts: kotlin_if_parts,
};

fn field_loop_condition(loop_node: Node) -> Option<Node> {
    loop_node.child_by_field_name("condition")
}

/// `let|var|boolean x = true|false` (one `variable_declarator`; class fields are not locals).
fn declarator_bool_decl<'t>(
    node: Node<'t>,
    spec: &ConditionalSmellsSpec,
    src: &[u8],
) -> Option<Node<'t>> {
    if node.kind() != "variable_declarator"
        || node
            .parent()
            .is_some_and(|p| p.kind() == "field_declaration")
    {
        return None;
    }
    let name = node.child_by_field_name("name")?;
    let value = node.child_by_field_name("value")?;
    (name.kind() == spec.identifier_kind && is_bool_literal(value, spec, src)).then_some(name)
}

/// `x = True` or `x: bool = True` as a statement; the first one per name declares it.
fn python_bool_decl<'t>(
    node: Node<'t>,
    spec: &ConditionalSmellsSpec,
    src: &[u8],
) -> Option<Node<'t>> {
    if node.kind() != "assignment" || node.parent()?.kind() != "expression_statement" {
        return None;
    }
    let left = node.child_by_field_name("left")?;
    let right = node.child_by_field_name("right")?;
    (left.kind() == spec.identifier_kind && is_bool_literal(right, spec, src)).then_some(left)
}

/// `var x = true` / `var x: Boolean = false`: `property_declaration` has no fields.
fn kotlin_bool_decl<'t>(
    node: Node<'t>,
    spec: &ConditionalSmellsSpec,
    src: &[u8],
) -> Option<Node<'t>> {
    if node.kind() != "property_declaration" {
        return None;
    }
    let variable = node
        .named_child(0)
        .filter(|v| v.kind() == "variable_declaration")?;
    let name = variable
        .named_child(0)
        .filter(|n| n.kind() == spec.identifier_kind)?;
    let value = node.named_child(node.named_child_count() as u32 - 1)?;
    is_bool_literal(value, spec, src).then_some(name)
}

fn python_member_name(node: Node) -> bool {
    node.parent().is_some_and(|p| {
        p.kind() == "attribute" && p.child_by_field_name("attribute") == Some(node)
    })
}

fn java_member_name(node: Node) -> bool {
    node.parent().is_some_and(|p| match p.kind() {
        "field_access" => p.child_by_field_name("field") == Some(node),
        "method_invocation" => p.child_by_field_name("name") == Some(node),
        _ => false,
    })
}

/// kotlin-ng has no suffix node: `obj.done` is a `navigation_expression` whose second child
/// is the bare member identifier.
fn kotlin_member_name(node: Node) -> bool {
    node.parent()
        .is_some_and(|p| p.kind() == "navigation_expression" && p.named_child(0) != Some(node))
}

fn kotlin_if_parts(stmt: Node) -> Option<IfParts> {
    let mut cursor = stmt.walk();
    if stmt.children(&mut cursor).any(|c| c.kind() == "else") {
        return None;
    }
    let condition = stmt.child_by_field_name("condition")?;
    // A comment here is the then-branch; `has_comment` then drops the guard, as intended.
    Some((condition, condition.next_named_sibling()?))
}
