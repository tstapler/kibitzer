//! `LocalTypes` for Python. Only annotations are read: `x = Foo()` is a call, not a
//! constructor, until names resolve, so it records nothing.

#![cfg_attr(
    not(test),
    expect(dead_code, reason = "wired by the T3.6 model-check ports")
)]

use std::collections::HashMap;

use tree_sitter::Node;

use super::{LocalTypes, find_named_declaration, resolve_single_qualifier};
use crate::god_class::node_text;

pub(crate) struct PythonLocalTypes;

pub(crate) static PYTHON: PythonLocalTypes = PythonLocalTypes;

impl LocalTypes for PythonLocalTypes {
    // A decorated function starts at its `def` here, matching the symbol extractor,
    // which visits `function_definition` and not the `decorated_definition` wrapper.
    fn find_method_node<'a>(
        &self,
        node: Node<'a>,
        line: usize,
        name: &str,
        source: &str,
    ) -> Option<Node<'a>> {
        find_named_declaration(node, line, name, source, &["function_definition"])
    }

    fn collect_typed_locals(&self, method: Node, source: &str, out: &mut HashMap<String, String>) {
        if let Some(params) = method.child_by_field_name("parameters") {
            let mut cursor = params.walk();
            for param in params.named_children(&mut cursor) {
                let name = match param.kind() {
                    "typed_parameter" => param.named_child(0),
                    "typed_default_parameter" => param.child_by_field_name("name"),
                    _ => None,
                };
                // `*args: Foo` is a tuple of `Foo`: its first child is a splat pattern.
                if let Some(name) = name.filter(|n| n.kind() == "identifier")
                    && let Some(ty) = param
                        .child_by_field_name("type")
                        .and_then(|t| self.simple_type_name(t, source))
                {
                    out.insert(node_text(name, source).to_string(), ty);
                }
            }
        }
        self.walk_typed_locals(method, source, out);
    }

    // `Foo` and `mod.Foo` only. `Optional[Foo]`, `Foo | None` and `"Foo"` need inference.
    fn simple_type_name(&self, ty: Node, source: &str) -> Option<String> {
        match ty.kind() {
            "type" => ty
                .named_child(0)
                .and_then(|inner| self.simple_type_name(inner, source)),
            // `None` parses as its own `none` node, so no filter is needed.
            "identifier" => Some(node_text(ty, source).to_string()),
            "attribute"
                if ty
                    .child_by_field_name("object")
                    .is_some_and(|o| o.kind() == "identifier") =>
            {
                Some(node_text(ty, source).to_string())
            }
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
}

impl PythonLocalTypes {
    fn walk_typed_locals(&self, node: Node, source: &str, out: &mut HashMap<String, String>) {
        if node.kind() == "assignment"
            && let Some(left) = node.child_by_field_name("left")
            && left.kind() == "identifier"
            && let Some(ty) = node
                .child_by_field_name("type")
                .and_then(|t| self.simple_type_name(t, source))
        {
            out.insert(node_text(left, source).to_string(), ty);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk_typed_locals(child, source, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::{GrammarCache, Language};

    const SRC: &str = "class A:
    def m(self, a: Foo, b: mod.Bar = None, *args: Foo, c=1, d: Optional[Foo] = None, e: int | None = 1):
        x: Foo = 1
        y = Pt()
        z: Optional[Foo] = None
        w: a.b.C = None
        n: None = None
        self.f: Foo = x
        def inner(q: Q):
            deep: Deep = 1

@dec
def free(h: H): pass
";

    fn locals(line: usize, name: &str) -> Vec<(String, String)> {
        let tree = GrammarCache::new().parse(Language::Python, SRC).unwrap();
        let node = PYTHON
            .find_method_node(tree.root_node(), line, name, SRC)
            .unwrap_or_else(|| panic!("{name} not found"));
        let mut out = HashMap::new();
        PYTHON.collect_typed_locals(node, SRC, &mut out);
        let mut pairs: Vec<_> = out.into_iter().collect();
        pairs.sort();
        pairs
    }

    #[test]
    fn collect_typed_locals_pins_the_recognized_shapes() {
        // Dropped: `*args`, `c=1`, `Optional[..]`, `int | None`, `a.b.C`, `None`, `y = Pt()`,
        // `self.f` and `inner`'s own parameter; `deep` inside the closure is kept.
        let want: Vec<_> = [
            ("a", "Foo"),
            ("b", "mod.Bar"),
            ("deep", "Deep"),
            ("x", "Foo"),
        ]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        assert_eq!(locals(2, "m"), want);
    }

    #[test]
    fn find_method_node_matches_the_def_line_of_a_decorated_function() {
        let tree = GrammarCache::new().parse(Language::Python, SRC).unwrap();
        let root = tree.root_node();
        assert!(PYTHON.find_method_node(root, 13, "free", SRC).is_some());
        assert!(PYTHON.find_method_node(root, 12, "free", SRC).is_none());
        assert!(PYTHON.find_method_node(root, 2, "free", SRC).is_none());
        assert_eq!(locals(13, "free"), vec![("h".to_string(), "H".to_string())]);
    }

    #[test]
    fn resolve_qualified_type_needs_one_dot_and_a_known_alias() {
        let aliases: HashMap<String, String> = [("mod".to_string(), "pkg.mod".to_string())].into();
        let r = |t| PYTHON.resolve_qualified_type(t, Some(&aliases));
        assert_eq!(r("mod.Bar").as_deref(), Some("pkg.mod::Bar"));
        assert_eq!(r("Bar"), None);
        assert_eq!(r("a.b.C"), None);
    }
}
