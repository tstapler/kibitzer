//! `LocalTypes` for TypeScript, TSX and JavaScript (one grammar family, shared kinds).
//! JavaScript has no annotations, so only `new X()` initialisers yield a type there.

use std::collections::HashMap;

use tree_sitter::Node;

use super::{LocalTypes, find_named_declaration, resolve_single_qualifier};
use crate::god_class::node_text;

pub(crate) struct EcmaLocalTypes;

pub(crate) static ECMA: EcmaLocalTypes = EcmaLocalTypes;

// An anonymous `arrow_function` has no `name` field, so it can never match.
const DECLARATION_KINDS: &[&str] = &[
    "function_declaration",
    "generator_function_declaration",
    "function_expression",
    "method_definition",
];

impl LocalTypes for EcmaLocalTypes {
    fn find_method_node<'a>(
        &self,
        node: Node<'a>,
        line: usize,
        name: &str,
        source: &str,
    ) -> Option<Node<'a>> {
        find_named_declaration(node, line, name, source, DECLARATION_KINDS)
    }

    fn collect_typed_locals(&self, method: Node, source: &str, out: &mut HashMap<String, String>) {
        if let Some(params) = method.child_by_field_name("parameters") {
            let mut cursor = params.walk();
            for param in params
                .children(&mut cursor)
                .filter(|c| matches!(c.kind(), "required_parameter" | "optional_parameter"))
            {
                if let Some(pattern) = param.child_by_field_name("pattern")
                    && pattern.kind() == "identifier"
                    && let Some(ty) = param
                        .child_by_field_name("type")
                        .and_then(|t| self.simple_type_name(t, source))
                {
                    out.insert(node_text(pattern, source).to_string(), ty);
                }
            }
        }
        self.walk_typed_locals(method, source, out);
    }

    // `Foo` and `ns.Foo` (`nested_type_identifier`) only. Unions, arrays, generics,
    // literals and `predefined_type` (`string`) need inference or are not a user type.
    fn simple_type_name(&self, ty: Node, source: &str) -> Option<String> {
        match ty.kind() {
            "type_annotation" => ty
                .named_child(0)
                .and_then(|inner| self.simple_type_name(inner, source)),
            "type_identifier" | "nested_type_identifier" => Some(node_text(ty, source).to_string()),
            _ => None,
        }
    }

    fn resolve_qualified_type(
        &self,
        type_name: &str,
        file_aliases: Option<&HashMap<String, String>>,
    ) -> Option<String> {
        resolve_single_qualifier(type_name, file_aliases)
    }

    fn is_library_type(&self, name: &str) -> bool {
        super::ECMA_LIBRARY_TYPES.contains(&name)
    }

    // `a.b` that is neither a callee (`a.b()`) nor a class reference (`new a.B()`).
    fn data_member_access<'a>(&self, node: Node<'a>) -> Option<(Node<'a>, Node<'a>)> {
        if node.kind() != "member_expression" {
            return None;
        }
        let object = node
            .child_by_field_name("object")
            .filter(|o| o.kind() == "identifier")?;
        let property = node.child_by_field_name("property")?;
        let is_callee_or_ctor = node.parent().is_some_and(|p| {
            let role = match p.kind() {
                "call_expression" => "function",
                "new_expression" => "constructor",
                _ => return false,
            };
            p.child_by_field_name(role) == Some(node)
        });
        (!is_callee_or_ctor).then_some((object, property))
    }
}

impl EcmaLocalTypes {
    fn walk_typed_locals(&self, node: Node, source: &str, out: &mut HashMap<String, String>) {
        if node.kind() == "variable_declarator"
            && let Some(name) = node.child_by_field_name("name")
            && name.kind() == "identifier"
        {
            let ty = match node.child_by_field_name("type") {
                Some(annotation) => self.simple_type_name(annotation, source),
                None => node
                    .child_by_field_name("value")
                    .and_then(|v| constructed_type(v, source)),
            };
            if let Some(ty) = ty {
                out.insert(node_text(name, source).to_string(), ty);
            }
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk_typed_locals(child, source, out);
        }
    }
}

// `new Foo()` / `new ns.Foo()`: the one initialiser whose type is syntactically certain.
// `new Foo<T>()` is generic and resolves to `None`.
fn constructed_type(value: Node, source: &str) -> Option<String> {
    if value.kind() != "new_expression" || value.child_by_field_name("type_arguments").is_some() {
        return None;
    }
    let ctor = value.child_by_field_name("constructor")?;
    match ctor.kind() {
        "identifier" => Some(node_text(ctor, source).to_string()),
        "member_expression"
            if ctor
                .child_by_field_name("object")
                .is_some_and(|o| o.kind() == "identifier") =>
        {
            Some(node_text(ctor, source).to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_pairs as pairs;
    use super::*;
    use crate::checker::{GrammarCache, Language};

    const TS: &str = "class A {
  m(a: Foo, b?: ns.Bar, c: Foo[], d: string, e = 1, f: Foo | null, g: Map<string, Foo>, h: this) {
    const x: Foo = make();
    let y = new Pt();
    const z = new ns.Q();
    const w = new Gen<Foo>();
    const v = new (pick())();
    const t = new a.b.C();
    const u = make();
    var { p } = obj, k: K;
    const fn = (inner: Inner) => { var deep: Deep; };
  }
  static s(q: Q) {}
}
function free(h: Handler) {}
const arrow = (q: Q) => 1;
";

    fn locals(lang: Language, src: &str, line: usize, name: &str) -> Vec<(String, String)> {
        let tree = GrammarCache::new().parse(lang, src).unwrap();
        let node = ECMA
            .find_method_node(tree.root_node(), line, name, src)
            .unwrap_or_else(|| panic!("{name} not found"));
        let mut out = HashMap::new();
        ECMA.collect_typed_locals(node, src, &mut out);
        let mut pairs: Vec<_> = out.into_iter().collect();
        pairs.sort();
        pairs
    }

    #[test]
    fn collect_typed_locals_pins_the_recognized_typescript_shapes() {
        assert_eq!(
            locals(Language::TypeScript, TS, 2, "m"),
            pairs(&[
                ("a", "Foo"),
                ("b", "ns.Bar"),
                ("deep", "Deep"),
                ("k", "K"),
                ("x", "Foo"),
                ("y", "Pt"),
                ("z", "ns.Q"),
            ])
        );
    }

    #[test]
    fn collect_typed_locals_leaves_closure_parameters_out() {
        let got = locals(Language::TypeScript, TS, 2, "m");
        assert!(got.iter().all(|(n, _)| n != "inner"), "{got:?}");
    }

    #[test]
    fn find_method_node_finds_methods_and_functions_but_not_arrows() {
        let tree = GrammarCache::new().parse(Language::TypeScript, TS).unwrap();
        let root = tree.root_node();
        assert!(ECMA.find_method_node(root, 2, "m", TS).is_some());
        assert!(ECMA.find_method_node(root, 14, "s", TS).is_none());
        assert!(ECMA.find_method_node(root, 13, "s", TS).is_some());
        assert!(ECMA.find_method_node(root, 15, "free", TS).is_some());
        assert!(ECMA.find_method_node(root, 16, "arrow", TS).is_none());
        assert!(ECMA.find_method_node(root, 3, "m", TS).is_none());
    }

    #[test]
    fn collect_typed_locals_skips_destructured_names_and_unresolved_annotations() {
        let src = "function f({ a }: Bar, [b]: Baz) {\n  const { c }: Foo = x;\n  let u: Foo | null = new Foo();\n  const g = function h(q: Q) {};\n}\nfunction* gen(r: R) {}\n";
        assert_eq!(locals(Language::TypeScript, src, 1, "f"), pairs(&[]));
        assert_eq!(
            locals(Language::TypeScript, src, 6, "gen"),
            pairs(&[("r", "R")])
        );
    }

    #[test]
    fn find_method_node_finds_named_function_expressions() {
        let src = "const g = function h(a: Foo) {};\n";
        assert_eq!(
            locals(Language::TypeScript, src, 1, "h"),
            pairs(&[("a", "Foo")])
        );
    }

    #[test]
    fn javascript_yields_only_new_expression_types() {
        let src = "function f(a, b = 1) {\n  const x = new Foo();\n  let y = make();\n  const z = new ns.Q();\n}\n";
        assert_eq!(
            locals(Language::JavaScript, src, 1, "f"),
            pairs(&[("x", "Foo"), ("z", "ns.Q")])
        );
    }

    #[test]
    fn tsx_parses_with_the_same_adapter() {
        let src = "function C(p: Props) { const x: Foo = y; return <div/>; }\n";
        assert_eq!(
            locals(Language::Tsx, src, 1, "C"),
            pairs(&[("p", "Props"), ("x", "Foo")])
        );
    }

    #[test]
    fn resolve_qualified_type_needs_one_dot_and_a_known_alias() {
        let aliases: HashMap<String, String> = [("ns".to_string(), "pkg/ns".to_string())].into();
        let r = |t| ECMA.resolve_qualified_type(t, Some(&aliases));
        assert_eq!(r("ns.Bar").as_deref(), Some("pkg/ns::Bar"));
        assert_eq!(r("Bar"), None);
        assert_eq!(r("other.Bar"), None);
        assert_eq!(r("ns.Inner.Bar"), None);
        assert_eq!(ECMA.resolve_qualified_type("ns.Bar", None), None);
    }
}
