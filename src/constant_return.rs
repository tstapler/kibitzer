//! `SymbolNode::is_constant_return` for Python, Java and Kotlin: the body is exactly
//! `return <one literal>` (Kotlin also accepts the expression body `= <literal>`). Go and
//! TS/JS keep their own check in `symbol_extract` because they share one tree shape.

use tree_sitter::Node;

use crate::checker::Language;
use crate::node_kind::{JavaKind, KotlinKind, PythonKind};

/// `function` is the method/function declaration node. Any other language is `false`.
pub(crate) fn is_constant_return(language: Language, function: Node, source: &str) -> bool {
    match language {
        Language::Java => function
            .child_by_field_name("body")
            .is_some_and(|b| java_body(b)),
        Language::Python => function
            .child_by_field_name("body")
            .is_some_and(|b| python_body(b)),
        Language::Kotlin => kotlin_body(function, source),
        _ => false,
    }
}

fn named_non_comment<'a>(parent: Node<'a>, is_comment: impl Fn(Node) -> bool) -> Vec<Node<'a>> {
    let mut cursor = parent.walk();
    parent
        .children(&mut cursor)
        .filter(|c| c.is_named() && !is_comment(*c))
        .collect()
}

fn java_body(body: Node) -> bool {
    let stmts = named_non_comment(body, |n| {
        matches!(
            JavaKind::of(n),
            JavaKind::LineComment | JavaKind::BlockComment
        )
    });
    let [stmt] = stmts.as_slice() else {
        return false;
    };
    if JavaKind::of(*stmt) != JavaKind::ReturnStatement {
        return false;
    }
    let values = named_non_comment(*stmt, |n| {
        matches!(
            JavaKind::of(n),
            JavaKind::LineComment | JavaKind::BlockComment
        )
    });
    matches!(values.as_slice(), [v] if matches!(
        JavaKind::of(*v),
        JavaKind::DecimalIntegerLiteral
            | JavaKind::HexIntegerLiteral
            | JavaKind::OctalIntegerLiteral
            | JavaKind::BinaryIntegerLiteral
            | JavaKind::DecimalFloatingPointLiteral
            | JavaKind::HexFloatingPointLiteral
            | JavaKind::CharacterLiteral
            | JavaKind::StringLiteral
            | JavaKind::True
            | JavaKind::False
            | JavaKind::NullLiteral
    ))
}

fn python_body(body: Node) -> bool {
    let mut stmts = named_non_comment(body, |n| PythonKind::of(n) == PythonKind::Comment);
    // A leading docstring does not change what the function returns.
    if stmts.first().is_some_and(|s| is_docstring(*s)) {
        stmts.remove(0);
    }
    let [stmt] = stmts.as_slice() else {
        return false;
    };
    if PythonKind::of(*stmt) != PythonKind::ReturnStatement {
        return false;
    }
    let values = named_non_comment(*stmt, |n| PythonKind::of(n) == PythonKind::Comment);
    let [value] = values.as_slice() else {
        return false;
    };
    match PythonKind::of(*value) {
        PythonKind::Integer
        | PythonKind::Float
        | PythonKind::True
        | PythonKind::False
        | PythonKind::None => true,
        // An f-string is computed, not constant.
        PythonKind::String => !has_interpolation(*value),
        _ => false,
    }
}

fn is_docstring(stmt: Node) -> bool {
    PythonKind::of(stmt) == PythonKind::ExpressionStatement
        && stmt
            .named_child(0)
            .is_some_and(|c| PythonKind::of(c) == PythonKind::String)
}

fn has_interpolation(string: Node) -> bool {
    let mut cursor = string.walk();
    string
        .children(&mut cursor)
        .any(|c| PythonKind::of(c) == PythonKind::Interpolation)
}

fn kotlin_body(function: Node, source: &str) -> bool {
    let mut cursor = function.walk();
    let Some(body) = function
        .children(&mut cursor)
        .find(|c| KotlinKind::of(*c) == KotlinKind::FunctionBody)
    else {
        return false;
    };
    let is_comment = |n: Node| {
        matches!(
            KotlinKind::of(n),
            KotlinKind::LineComment | KotlinKind::BlockComment
        )
    };
    let inner = named_non_comment(body, is_comment);
    let [only] = inner.as_slice() else {
        return false;
    };
    if KotlinKind::of(*only) == KotlinKind::Block {
        let stmts = named_non_comment(*only, is_comment);
        let [ret] = stmts.as_slice() else {
            return false;
        };
        if KotlinKind::of(*ret) != KotlinKind::ReturnExpression {
            return false;
        }
        let values = named_non_comment(*ret, is_comment);
        return matches!(values.as_slice(), [v] if kotlin_literal(*v, source));
    }
    kotlin_literal(*only, source)
}

/// This grammar parses `true`, `false` and `null` as plain identifiers.
fn kotlin_literal(node: Node, source: &str) -> bool {
    let text = &source[node.byte_range()];
    match KotlinKind::of(node) {
        KotlinKind::NumberLiteral | KotlinKind::FloatLiteral | KotlinKind::CharacterLiteral => true,
        KotlinKind::StringLiteral | KotlinKind::MultilineStringLiteral => !text.contains('$'),
        KotlinKind::Identifier => matches!(text, "true" | "false" | "null"),
        _ => false,
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::checker::GrammarCache;

    /// `is_constant_return` of the first function-like node whose name is `name`.
    fn constant(language: Language, source: &str, name: &str) -> bool {
        let tree = GrammarCache::new().parse(language, source).expect("parses");
        let symbols = crate::symbol_extract::extract_symbols_for_file(language, source, &tree, "p");
        symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no symbol {name}"))
            .is_constant_return
    }

    fn java(body: &str) -> bool {
        constant(
            Language::Java,
            &format!("class A {{ Object f() {{ {body} }} }}"),
            "f",
        )
    }

    fn kotlin(decl: &str) -> bool {
        constant(Language::Kotlin, &format!("class A {{ {decl} }}"), "f")
    }

    fn python(body: &str) -> bool {
        let indented: String = body.lines().map(|l| format!("        {l}\n")).collect();
        constant(
            Language::Python,
            &format!("class A:\n    def f(self):\n{indented}"),
            "f",
        )
    }

    #[test]
    fn java_should_BeConstant_When_BodyIsOneLiteralReturn() {
        for lit in [
            "\"x\"", "1", "0x1F", "1.5", "'c'", "true", "false", "null", "0b1", "017", "0x1p3",
        ] {
            assert!(java(&format!("return {lit};")), "{lit}");
        }
        assert!(
            java("// why\nreturn 1; /* c */"),
            "comments are not statements"
        );
    }

    #[test]
    fn java_should_NotBeConstant_When_BodyComputesOrHasMoreStatements() {
        assert!(!java("return x;"));
        assert!(!java("return 1 + 2;"));
        assert!(!java("return foo();"));
        assert!(!java("int a = 1; return 1;"));
        assert!(!java("return;"));
        assert!(!java("log(); return 1;"));
        assert!(!java("if (a) { return 1; }"));
        let abstract_method = "abstract class A { abstract int f(); }";
        assert!(!constant(Language::Java, abstract_method, "f"));
    }

    #[test]
    fn kotlin_should_BeConstant_When_BlockOrExpressionBodyIsOneLiteral() {
        for lit in [
            "\"x\"",
            "1",
            "1.5",
            "'c'",
            "true",
            "false",
            "null",
            "\"\"\"raw\"\"\"",
        ] {
            assert!(kotlin(&format!("fun f() = {lit}")), "expr {lit}");
            assert!(
                kotlin(&format!("fun f(): Any? {{ return {lit} }}")),
                "block {lit}"
            );
        }
        assert!(kotlin("fun f(): Int {\n // why\n return 1 }"));
    }

    #[test]
    fn kotlin_should_NotBeConstant_When_TemplateOrComputed() {
        assert!(!kotlin("fun f() = \"a$b\""));
        assert!(!kotlin("fun f() = \"a${b}\""));
        assert!(
            !kotlin("fun f() = \"\"\"a$b\"\"\""),
            "template in a raw string"
        );
        assert!(!kotlin("fun f() = \"\"\"a${b}\"\"\""));
        assert!(!kotlin("fun f() = x"));
        assert!(!kotlin("fun f() = 1 + 2"));
        assert!(!kotlin("fun f() = g()"));
        assert!(!kotlin("fun f(): Int { val a = 1; return 1 }"));
        assert!(!kotlin("fun f(): Int { return a }"));
        assert!(!kotlin("fun f(): Int { log(); return 1 }"));
        assert!(!kotlin("fun f()"));
    }

    #[test]
    fn python_should_BeConstant_When_BodyIsOneLiteralReturn() {
        for lit in ["\"x\"", "1", "1.5", "True", "False", "None", "'''raw'''"] {
            assert!(python(&format!("return {lit}")), "{lit}");
        }
        assert!(python("# why\nreturn 1"));
        assert!(python("\"\"\"doc\"\"\"\nreturn 1"), "leading docstring");
    }

    #[test]
    fn python_should_NotBeConstant_When_ComputedOrMoreThanOneStatement() {
        assert!(!python("return f\"a{b}\""));
        assert!(!python("return x"));
        assert!(!python("return 1 + 2"));
        assert!(!python("return -1"));
        assert!(!python("return g()"));
        assert!(!python("a = 1\nreturn 1"));
        assert!(!python("\"\"\"doc\"\"\"\n\"\"\"again\"\"\"\nreturn 1"));
        assert!(!python("\"\"\"doc\"\"\""));
        assert!(!python("return"));
        assert!(!python("pass"));
        assert!(!python("return 1, 2"));
    }

    #[test]
    fn other_languages_should_NotBeConstant_When_ThisModuleIsAsked() {
        let tree = GrammarCache::new()
            .parse(Language::Rust, "fn f() -> i32 { 1 }")
            .expect("parses");
        assert!(!is_constant_return(Language::Rust, tree.root_node(), ""));
    }
}
