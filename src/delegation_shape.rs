//! Pure-delegation shape for Python, Java and Kotlin methods: the `SymbolNode::is_pure_delegation`
//! and `delegation_field` inputs that Go, TS/JS and Rust get from `symbol_extract`. Reuses each
//! language's call-site callee text so the receiver reads the same way the call edges do.

use std::collections::HashSet;

use tree_sitter::Node;

use crate::checker::Language;
use crate::{java_fields, kotlin_fields};

/// A single-statement body that is one call. `field` is the own field it routes through
/// (`self.inner.f()` and `this.inner.f()` give `inner`); a deeper chain or other receiver gives `None`.
pub(crate) struct Delegation {
    pub field: Option<String>,
}

/// Node kinds that carry their own logic: a statement containing one is not a plain forward.
const OWN_LOGIC_KINDS: &[&str] = &[
    "lambda",
    "lambda_expression",
    "lambda_literal",
    "anonymous_function",
    "class_body",
    "object_literal",
];

pub(crate) fn delegation(language: Language, method: Node, source: &str) -> Option<Delegation> {
    let (call, field) = match language {
        Language::Python => {
            let call = python_call(method)?;
            (call, python_field(method, call, source))
        }
        Language::Java if method.kind() == "method_declaration" => {
            let call = java_call(method)?;
            (call, java_field(method, call, source))
        }
        Language::Kotlin if method.kind() == "function_declaration" => {
            let call = kotlin_call(method)?;
            (call, kotlin_field(method, call, source))
        }
        _ => return None,
    };
    (!contains_own_logic(call)).then_some(Delegation { field })
}

fn text<'s>(node: Node, source: &'s str) -> &'s str {
    &source[node.byte_range()]
}

/// `self.inner.f()` where `self` is the method's first parameter.
fn python_field(method: Node, call: Node, source: &str) -> Option<String> {
    let first = method.child_by_field_name("parameters")?.named_child(0)?;
    if first.kind() != "identifier" || text(first, source) != "self" {
        return None;
    }
    let callee: String = text(call.child_by_field_name("function")?, source)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    match callee.split('.').collect::<Vec<_>>()[..] {
        ["self", field, _] if is_identifier(field) => Some(field.to_string()),
        _ => None,
    }
}

fn is_identifier(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// `this.inner.f()`, or a bare `inner.f()` that names an instance field of the enclosing class.
fn java_field(method: Node, call: Node, source: &str) -> Option<String> {
    let object = call.child_by_field_name("object")?;
    if object.kind() == "identifier" {
        let name = text(object, source);
        let mut shadow = HashSet::new();
        if let Some(params) = method.child_by_field_name("parameters") {
            java_fields::collect_shadow(params, source, &mut shadow);
        }
        let class = method.parent()?.parent()?;
        let (_, body) = java_fields::class_parts(class)?;
        return (!shadow.contains(name)
            && java_fields::own_fields(class, body, source)
                .iter()
                .any(|(field, _)| field == name))
        .then(|| name.to_string());
    }
    let owner = object.child_by_field_name("object")?;
    if object.kind() != "field_access" || owner.kind() != "this" {
        return None;
    }
    Some(text(object.child_by_field_name("field")?, source).to_string())
}

/// `this.inner.f()` (an unlabelled `this`; `this@Outer` is another instance), or a bare
/// `inner.f()` that names a property of the enclosing class.
fn kotlin_field(method: Node, call: Node, source: &str) -> Option<String> {
    let callee = call.named_child(0)?;
    let [receiver, _name] = named(callee)[..] else {
        return None;
    };
    if callee.kind() != "navigation_expression" {
        return None;
    }
    if receiver.kind() == "identifier" {
        let name = text(receiver, source);
        let mut shadow = HashSet::new();
        kotlin_fields::collect_shadow(method, source, &mut shadow);
        let class = method.parent()?.parent()?;
        let (_, body) = kotlin_fields::class_parts(class)?;
        return (!shadow.contains(name)
            && kotlin_fields::own_fields(class, body, source)
                .iter()
                .any(|(field, _)| field == name))
        .then(|| name.to_string());
    }
    if receiver.kind() != "navigation_expression" {
        return None;
    }
    let [this, field] = named(receiver)[..] else {
        return None;
    };
    (this.kind() == "this_expression"
        && this.named_child_count() == 0
        && field.kind() == "identifier")
        .then(|| text(field, source).to_string())
}

fn contains_own_logic(node: Node) -> bool {
    if OWN_LOGIC_KINDS.contains(&node.kind()) {
        return true;
    }
    let mut cursor = node.walk();
    node.children(&mut cursor).any(contains_own_logic)
}

fn named(node: Node) -> Vec<Node> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter(|c| c.kind() != "comment")
        .collect()
}

fn only<'a>(nodes: Vec<Node<'a>>) -> Option<Node<'a>> {
    match nodes[..] {
        [one] => Some(one),
        _ => None,
    }
}

/// The call under a bare call statement or `return <call>`.
fn call_in_statement<'a>(stmt: Node<'a>, call_kind: &str, wrappers: &[&str]) -> Option<Node<'a>> {
    let inner = if wrappers.contains(&stmt.kind()) {
        only(named(stmt))?
    } else {
        stmt
    };
    (inner.kind() == call_kind).then_some(inner)
}

fn python_call(method: Node) -> Option<Node> {
    let mut stmts = named(method.child_by_field_name("body")?);
    // A leading docstring does not make the body more than a forward.
    let is_docstring = |n: &Node| {
        n.kind() == "expression_statement" && n.named_child(0).is_some_and(|c| c.kind() == "string")
    };
    if stmts.len() > 1 && is_docstring(&stmts[0]) {
        stmts.remove(0);
    }
    call_in_statement(
        only(stmts)?,
        "call",
        &["expression_statement", "return_statement"],
    )
}

fn java_call(method: Node) -> Option<Node> {
    let stmt = only(named(method.child_by_field_name("body")?))?;
    call_in_statement(
        stmt,
        "method_invocation",
        &["expression_statement", "return_statement"],
    )
}

fn kotlin_call(method: Node) -> Option<Node> {
    let mut cursor = method.walk();
    let body = method
        .children(&mut cursor)
        .find(|c| c.kind() == "function_body")?;
    // `{ ... }` holds statements in a `block`; `= expr` holds the expression directly.
    let stmt = match only(named(body))? {
        block if block.kind() == "block" => only(named(block))?,
        expr => expr,
    };
    call_in_statement(stmt, "call_expression", &["return_expression"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::GrammarCache;

    fn find<'a>(node: Node<'a>, kinds: &[&str]) -> Option<Node<'a>> {
        if kinds.contains(&node.kind()) {
            return Some(node);
        }
        let mut cursor = node.walk();
        node.children(&mut cursor).find_map(|c| find(c, kinds))
    }

    /// `Some(field)` when the first method in `src` is a pure delegation.
    fn shape_of(language: Language, src: &str, kinds: &[&str]) -> Option<Option<String>> {
        let cache = GrammarCache::new();
        let tree = cache.parse(language, src).expect("parses");
        let method = find(tree.root_node(), kinds).expect("a method");
        delegation(language, method, src).map(|d| d.field)
    }

    fn shape(language: Language, src: &str) -> Option<Option<String>> {
        let kinds = [
            "function_definition",
            "method_declaration",
            "function_declaration",
        ];
        shape_of(language, src, &kinds)
    }

    fn some(field: &str) -> Option<Option<String>> {
        Some(Some(field.to_string()))
    }

    #[test]
    fn python_routes_through_self_field_and_skips_a_docstring() {
        let py = |body: &str| format!("class A:\n    def f(self, x):\n{body}");
        assert_eq!(
            shape(Language::Python, &py("        return self.inner.f(x)\n")),
            some("inner")
        );
        assert_eq!(
            shape(Language::Python, &py("        self.inner.f(x)\n")),
            some("inner")
        );
        assert_eq!(
            shape(
                Language::Python,
                &py("        \"\"\"d\"\"\"\n        return self.inner.f(x)\n")
            ),
            some("inner")
        );
        // A bare call still delegates, but not through an own field.
        assert_eq!(
            shape(Language::Python, &py("        return helper(x)\n")),
            Some(None)
        );
        assert_eq!(
            shape(Language::Python, &py("        return self.a.b.f(x)\n")),
            Some(None)
        );
        assert_eq!(
            shape(Language::Python, &py("        return other.inner.f(x)\n")),
            Some(None)
        );
    }

    #[test]
    fn python_rejects_what_is_not_a_single_plain_call() {
        let py = |body: &str| format!("class A:\n    def f(self, x):\n{body}");
        for body in [
            "        y = self.inner.f(x)\n        return y\n",
            "        return self.inner.f(x) + 1\n",
            "        return self.inner.f(lambda: 1)\n",
            "        return [self.inner.f(x)]\n",
            "        pass\n",
        ] {
            assert!(shape(Language::Python, &py(body)).is_none(), "{body}");
        }
        // Only a method whose first parameter is `self` has an own field.
        let outer_self = "class A:\n    def f(x):\n        return self.inner.f()\n";
        assert_eq!(shape(Language::Python, outer_self), Some(None));
        let nested = "class A:\n    def f(self):\n        def g():\n            return 1\n        return self.inner.f()\n";
        assert_eq!(shape(Language::Python, nested), None);
        let static_like = "class A:\n    def f(x):\n        return x.inner.f()\n";
        assert_eq!(shape(Language::Python, static_like), Some(None));
    }

    #[test]
    fn java_routes_through_this_field_only() {
        let j = |body: &str| format!("class A {{ int f(int x) {{ {body} }} }}");
        assert_eq!(
            shape(Language::Java, &j("return this.inner.f(x);")),
            some("inner")
        );
        assert_eq!(shape(Language::Java, &j("this.inner.f(x);")), some("inner"));
        assert_eq!(shape(Language::Java, &j("return inner.f(x);")), Some(None));
        assert_eq!(
            shape(Language::Java, &j("return this.a.b.f(x);")),
            Some(None)
        );
        for body in [
            "int y = this.inner.f(x); return y;",
            "return this.inner.f(x) + 1;",
            "return this.inner.f(() -> 1);",
            "return new A() { }.f(x);",
            "return new B(x);",
            "",
        ] {
            assert!(shape(Language::Java, &j(body)).is_none(), "{body}");
        }
    }

    #[test]
    fn java_bare_receiver_counts_only_as_a_declared_instance_field() {
        let j = |members: &str, params: &str| {
            format!("class A {{ {members} int f({params}) {{ return inner.f(); }} }}")
        };
        assert_eq!(
            shape(Language::Java, &j("private Inner inner;", "")),
            some("inner")
        );
        for (why, src) in [
            ("undeclared (a class name or inherited)", j("", "")),
            ("static field", j("static Inner inner;", "")),
            ("shadowed by a parameter", j("Inner inner;", "Inner inner")),
            ("another field", j("Inner other;", "")),
        ] {
            assert_eq!(shape(Language::Java, &src), Some(None), "{why}");
        }
        let record = "record R(Inner inner) { int f() { return inner.f(); } }";
        assert_eq!(shape(Language::Java, record), some("inner"));
        let anon =
            "class A { Inner inner; Object o = new Object() { int f() { return inner.f(); } }; }";
        assert_eq!(shape(Language::Java, anon), Some(None));
    }

    #[test]
    fn kotlin_bare_receiver_counts_only_as_a_declared_property() {
        let k = |header: &str, members: &str, params: &str| {
            format!("class A{header} {{ {members}\n fun f({params}): Int = inner.f() }}")
        };
        assert_eq!(
            shape(Language::Kotlin, &k("(val inner: Inner)", "", "")),
            some("inner")
        );
        assert_eq!(
            shape(Language::Kotlin, &k("", "private val inner = Inner()", "")),
            some("inner")
        );
        for (why, src) in [
            ("undeclared", k("", "", "")),
            ("plain constructor parameter", k("(inner: Inner)", "", "")),
            ("shadowed", k("(val inner: Inner)", "", "inner: Inner")),
        ] {
            assert_eq!(shape(Language::Kotlin, &src), Some(None), "{why}");
        }
        let object = "object O { val inner = Inner()\n fun f(): Int = inner.f() }";
        assert_eq!(shape(Language::Kotlin, object), Some(None));
    }

    #[test]
    fn kotlin_anonymous_function_and_object_are_own_logic() {
        let k = |arg: &str| format!("class A {{ fun f(): Int = this.inner.f({arg}) }}");
        for arg in [
            "fun(y: Int): Int { return y }",
            "object : Runnable { override fun run() {} }",
        ] {
            assert!(shape(Language::Kotlin, &k(arg)).is_none(), "{arg}");
        }
    }

    #[test]
    fn java_constructors_and_abstract_methods_are_not_delegations() {
        let ctor = "class A { A() { this.inner.init(); } }";
        assert!(shape_of(Language::Java, ctor, &["constructor_declaration"]).is_none());
        assert!(shape(Language::Java, "abstract class A { abstract int f(); }").is_none());
    }

    #[test]
    fn kotlin_handles_block_and_expression_bodies() {
        let k = |body: &str| format!("class A {{ fun f(x: Int): Int {body} }}");
        assert_eq!(
            shape(Language::Kotlin, &k("{ return this.inner.f(x) }")),
            some("inner")
        );
        assert_eq!(
            shape(Language::Kotlin, &k("{ this.inner.f(x) }")),
            some("inner")
        );
        assert_eq!(
            shape(Language::Kotlin, &k("= this.inner.f(x)")),
            some("inner")
        );
        assert_eq!(shape(Language::Kotlin, &k("= inner.f(x)")), Some(None));
        assert_eq!(shape(Language::Kotlin, &k("= helper(x)")), Some(None));
        for body in [
            "{ val y = this.inner.f(x); return y }",
            "= this.inner.f(x) + 1",
            "= this.inner.f { it }",
            "= 3",
            "{ }",
        ] {
            assert!(shape(Language::Kotlin, &k(body)).is_none(), "{body}");
        }
    }

    #[test]
    fn extracted_symbols_carry_the_flag_and_only_methods_carry_a_field() {
        let cache = GrammarCache::new();
        let extract = |language, src: &str| {
            let tree = cache.parse(language, src).unwrap();
            crate::symbol_extract::extract_symbols_for_file(language, src, &tree, "p")
        };
        let py = extract(
            Language::Python,
            "def free(self):\n    return self.inner.f()\n\nclass A:\n    def m(self):\n        return self.inner.f()\n",
        );
        let by = |name: &str| py.iter().find(|s| s.name == name).unwrap();
        assert!(by("free").is_pure_delegation && by("free").delegation_field.is_none());
        assert_eq!(by("m").delegation_field.as_deref(), Some("inner"));
        let java = extract(
            Language::Java,
            "class A { int m() { return this.i.f(); } int n() { return 1; } }",
        );
        assert!(
            java[1].is_pure_delegation && !java[2].is_pure_delegation,
            "{java:?}"
        );
        let kt = extract(
            Language::Kotlin,
            "class A { fun m() = this.i.f()\n fun n() = 1 }",
        );
        assert!(
            kt[1].is_pure_delegation && !kt[2].is_pure_delegation,
            "{kt:?}"
        );
    }
}
