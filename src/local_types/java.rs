//! `LocalTypes` for Java. `var x = new Foo()` takes `Foo`; `var x = make()` records
//! nothing. Not recorded (grammar gaps): `try (Foo f = ...)` resources, `instanceof Bar b`
//! patterns, and record compact constructors (no `compact_constructor_declaration` lookup).

use std::collections::HashMap;

use tree_sitter::Node;

use super::{LocalTypes, find_named_declaration, resolve_single_qualifier};
use crate::god_class::node_text;

pub(crate) struct JavaLocalTypes;

pub(crate) static JAVA: JavaLocalTypes = JavaLocalTypes;

impl LocalTypes for JavaLocalTypes {
    fn find_method_node<'a>(
        &self,
        node: Node<'a>,
        line: usize,
        name: &str,
        source: &str,
    ) -> Option<Node<'a>> {
        find_named_declaration(
            node,
            line,
            name,
            source,
            &["method_declaration", "constructor_declaration"],
        )
    }

    fn collect_typed_locals(&self, method: Node, source: &str, out: &mut HashMap<String, String>) {
        if let Some(params) = method.child_by_field_name("parameters") {
            let mut cursor = params.walk();
            for param in params
                .named_children(&mut cursor)
                .filter(|c| c.kind() == "formal_parameter")
            {
                // `Foo a[]` keeps `Foo` as the element type; the variable is an array.
                if param.child_by_field_name("dimensions").is_none()
                    && let (Some(name), Some(ty)) = (
                        param.child_by_field_name("name"),
                        param
                            .child_by_field_name("type")
                            .and_then(|t| self.simple_type_name(t, source)),
                    )
                {
                    out.insert(node_text(name, source).to_string(), ty);
                }
            }
        }
        self.walk_typed_locals(method, source, out);
    }

    // `Foo` and `pkg.Foo` only. Generics (including the diamond), arrays and primitives
    // resolve to `None`; `var` is the inferred-type keyword, not a type.
    fn simple_type_name(&self, ty: Node, source: &str) -> Option<String> {
        match ty.kind() {
            "type_identifier" => Some(node_text(ty, source).to_string()).filter(|t| t != "var"),
            "scoped_type_identifier" => Some(node_text(ty, source).to_string()),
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

    // `field_access` is never a method call; `a.b.m()` reads field `b` of `a`.
    fn is_library_type(&self, name: &str) -> bool {
        super::JVM_LIBRARY_TYPES.contains(&name)
    }

    fn data_member_access<'a>(&self, node: Node<'a>) -> Option<(Node<'a>, Node<'a>)> {
        if node.kind() != "field_access" {
            return None;
        }
        let object = node
            .child_by_field_name("object")
            .filter(|o| o.kind() == "identifier")?;
        Some((object, node.child_by_field_name("field")?))
    }
}

impl JavaLocalTypes {
    fn collect_declaration(&self, node: Node, source: &str, out: &mut HashMap<String, String>) {
        let declared = node
            .child_by_field_name("type")
            .and_then(|t| self.simple_type_name(t, source));
        let is_var = node
            .child_by_field_name("type")
            .is_some_and(|t| node_text(t, source) == "var");
        let mut cursor = node.walk();
        for decl in node.children_by_field_name("declarator", &mut cursor) {
            let Some(name) = decl.child_by_field_name("name") else {
                continue;
            };
            if decl.child_by_field_name("dimensions").is_some() {
                continue;
            }
            let ty = if is_var {
                decl.child_by_field_name("value")
                    .filter(|v| v.kind() == "object_creation_expression")
                    .and_then(|v| v.child_by_field_name("type"))
                    .and_then(|t| self.simple_type_name(t, source))
            } else {
                declared.clone()
            };
            if let Some(ty) = ty {
                out.insert(node_text(name, source).to_string(), ty);
            }
        }
    }

    fn walk_typed_locals(&self, node: Node, source: &str, out: &mut HashMap<String, String>) {
        match node.kind() {
            "local_variable_declaration" => self.collect_declaration(node, source, out),
            "enhanced_for_statement" => {
                if let (Some(name), Some(ty)) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("type")
                        .and_then(|t| self.simple_type_name(t, source)),
                ) && node.child_by_field_name("dimensions").is_none()
                {
                    out.insert(node_text(name, source).to_string(), ty);
                }
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk_typed_locals(child, source, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_pairs as pairs;
    use super::*;
    use crate::checker::{GrammarCache, Language};

    const SRC: &str = "class A {
  void m(Foo a, ns.Bar b, List<Foo> c, int d, Foo e[], Foo... f) {
    Foo x = new Foo();
    var y = new Pt();
    var g = make();
    var h = new Gen<>();
    ns.Q z = null, w, arr[];
    for (Foo i : list) {}
    for (var j : list) {}
    try {} catch (Ex ex) {}
    Runnable r = () -> { Deep deep = null; };
    Foo[] fa = null;
    var arr2 = new Foo[3];
    for (Foo q[] : grid) {}
  }
  A(Foo c) { Foo k = c; }
}
";

    fn locals(line: usize, name: &str) -> Vec<(String, String)> {
        let tree = GrammarCache::new().parse(Language::Java, SRC).unwrap();
        let node = JAVA
            .find_method_node(tree.root_node(), line, name, SRC)
            .unwrap_or_else(|| panic!("{name} not found"));
        let mut out = HashMap::new();
        JAVA.collect_typed_locals(node, SRC, &mut out);
        let mut pairs: Vec<_> = out.into_iter().collect();
        pairs.sort();
        pairs
    }

    #[test]
    fn collect_typed_locals_pins_the_recognized_shapes() {
        assert_eq!(
            locals(2, "m"),
            pairs(&[
                ("a", "Foo"),
                ("b", "ns.Bar"),
                ("deep", "Deep"),
                ("i", "Foo"),
                ("r", "Runnable"),
                ("w", "ns.Q"),
                ("x", "Foo"),
                ("y", "Pt"),
                ("z", "ns.Q"),
            ])
        );
    }

    #[test]
    fn constructors_are_methods_too() {
        assert_eq!(locals(16, "A"), pairs(&[("c", "Foo"), ("k", "Foo")]));
    }

    #[test]
    fn find_method_node_requires_both_line_and_name() {
        let tree = GrammarCache::new().parse(Language::Java, SRC).unwrap();
        let root = tree.root_node();
        assert!(JAVA.find_method_node(root, 2, "m", SRC).is_some());
        assert!(JAVA.find_method_node(root, 3, "m", SRC).is_none());
        assert!(JAVA.find_method_node(root, 2, "A", SRC).is_none());
    }

    #[test]
    fn resolve_qualified_type_needs_one_dot_and_a_known_alias() {
        let aliases: HashMap<String, String> = [("ns".to_string(), "pkg.ns".to_string())].into();
        let r = |t| JAVA.resolve_qualified_type(t, Some(&aliases));
        assert_eq!(r("ns.Bar").as_deref(), Some("pkg.ns::Bar"));
        assert_eq!(r("Bar"), None);
        assert_eq!(r("ns.Outer.Inner"), None);
    }
}
