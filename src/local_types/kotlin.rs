//! `LocalTypes` for Kotlin. Only explicit annotations are read: `val x = Foo()` is a
//! call until names resolve, so it records nothing.

use std::collections::HashMap;

use tree_sitter::Node;

use super::{LocalTypes, find_named_declaration, resolve_single_qualifier};
use crate::god_class::node_text;

pub(crate) struct KotlinLocalTypes;

pub(crate) static KOTLIN: KotlinLocalTypes = KotlinLocalTypes;

impl LocalTypes for KotlinLocalTypes {
    // A secondary constructor has no `name` field, so it can never match.
    fn find_method_node<'a>(
        &self,
        node: Node<'a>,
        line: usize,
        name: &str,
        source: &str,
    ) -> Option<Node<'a>> {
        find_named_declaration(node, line, name, source, &["function_declaration"])
    }

    fn collect_typed_locals(&self, method: Node, source: &str, out: &mut HashMap<String, String>) {
        // The grammar gives the parameter list no field name.
        let mut cursor = method.walk();
        if let Some(params) = method
            .children(&mut cursor)
            .find(|c| c.kind() == "function_value_parameters")
        {
            self.collect_parameters(params, source, out);
        }
        self.walk_typed_locals(method, source, out);
    }

    // `Foo`, `Foo?` and `pkg.Foo` only; generic arguments and function types need inference.
    fn simple_type_name(&self, ty: Node, source: &str) -> Option<String> {
        match ty.kind() {
            "nullable_type" => ty
                .named_child(0)
                .and_then(|inner| self.simple_type_name(inner, source)),
            "user_type" => {
                let mut cursor = ty.walk();
                let plain = ty
                    .named_children(&mut cursor)
                    .all(|c| c.kind() == "identifier");
                plain.then(|| node_text(ty, source).to_string())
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

    // `a.b` as a receiver or value; `a.b(...)` (the callee of a `call_expression`) is a call.
    fn is_library_type(&self, name: &str) -> bool {
        super::JVM_LIBRARY_TYPES.contains(&name)
    }

    fn data_member_access<'a>(&self, node: Node<'a>) -> Option<(Node<'a>, Node<'a>)> {
        if node.kind() != "navigation_expression" {
            return None;
        }
        let object = node.named_child(0).filter(|o| o.kind() == "identifier")?;
        let field = node.named_child(1).filter(|f| f.kind() == "identifier")?;
        let is_callee = node
            .parent()
            .is_some_and(|p| p.kind() == "call_expression" && p.named_child(0) == Some(node));
        (!is_callee).then_some((object, field))
    }
}

// Matches the `vararg` modifier node itself: annotation text such as `@Suppress("vararg")`
// must not count.
fn has_vararg_modifier(modifiers: Node, source: &str) -> bool {
    let mut cursor = modifiers.walk();
    modifiers
        .named_children(&mut cursor)
        .any(|m| m.kind() == "parameter_modifier" && node_text(m, source) == "vararg")
}

impl KotlinLocalTypes {
    fn collect_parameters(&self, params: Node, source: &str, out: &mut HashMap<String, String>) {
        let mut variadic = false;
        let mut cursor = params.walk();
        for child in params.named_children(&mut cursor) {
            match child.kind() {
                "parameter_modifiers" => variadic = has_vararg_modifier(child, source),
                "parameter" => {
                    // A `vararg` parameter is an array of its declared type.
                    if !variadic && let Some((name, ty)) = self.declared(child, source) {
                        out.insert(name, ty);
                    }
                    variadic = false;
                }
                _ => {}
            }
        }
    }

    /// `(name, type)` of a `parameter` or `variable_declaration`: an identifier followed by
    /// a type, in that order (the grammar has no field names here).
    fn declared(&self, node: Node, source: &str) -> Option<(String, String)> {
        let name = node.named_child(0).filter(|n| n.kind() == "identifier")?;
        let ty = self.simple_type_name(node.named_child(1)?, source)?;
        Some((node_text(name, source).to_string(), ty))
    }

    fn walk_typed_locals(&self, node: Node, source: &str, out: &mut HashMap<String, String>) {
        // Lambda parameters are skipped, as Go's walker skips closure parameters.
        if node.kind() == "variable_declaration"
            && node
                .parent()
                .is_none_or(|p| p.kind() != "lambda_parameters")
            && let Some((name, ty)) = self.declared(node, source)
        {
            out.insert(name, ty);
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

    const SRC: &str = "class A(val f: Foo) {
    fun m(a: Foo, b: ns.Bar, c: Foo?, d: List<Foo>, vararg e: Foo, g: Foo, noinline n: Foo, @Suppress(\"vararg\") s: Foo) {
        val x: Foo = Foo()
        var y = Pt()
        val (p: P, q) = pair
        val z: ns.Q? = null
        val fn = { i: In -> val deep: Deep = i }
        val cb: (Foo) -> Unit = {}
    }
    constructor(c: Foo): this(c) { val k: K = c }
}
fun free(h: H) {}
fun String.ext(h: H) {}
";

    fn locals(line: usize, name: &str) -> Vec<(String, String)> {
        let tree = GrammarCache::new().parse(Language::Kotlin, SRC).unwrap();
        let node = KOTLIN
            .find_method_node(tree.root_node(), line, name, SRC)
            .unwrap_or_else(|| panic!("{name} not found"));
        let mut out = HashMap::new();
        KOTLIN.collect_typed_locals(node, SRC, &mut out);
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
                ("c", "Foo"),
                ("deep", "Deep"),
                ("g", "Foo"),
                ("n", "Foo"),
                ("p", "P"),
                ("s", "Foo"),
                ("x", "Foo"),
                ("z", "ns.Q"),
            ])
        );
    }

    #[test]
    fn find_method_node_covers_free_and_extension_functions_not_constructors() {
        let tree = GrammarCache::new().parse(Language::Kotlin, SRC).unwrap();
        let root = tree.root_node();
        assert!(KOTLIN.find_method_node(root, 2, "m", SRC).is_some());
        assert!(KOTLIN.find_method_node(root, 3, "m", SRC).is_none());
        assert_eq!(locals(12, "free"), pairs(&[("h", "H")]));
        assert_eq!(locals(13, "ext"), pairs(&[("h", "H")]));
        assert!(
            KOTLIN
                .find_method_node(root, 10, "constructor", SRC)
                .is_none()
        );
    }

    #[test]
    fn resolve_qualified_type_needs_one_dot_and_a_known_alias() {
        let aliases: HashMap<String, String> = [("ns".to_string(), "pkg.ns".to_string())].into();
        let r = |t| KOTLIN.resolve_qualified_type(t, Some(&aliases));
        assert_eq!(r("ns.Bar").as_deref(), Some("pkg.ns::Bar"));
        assert_eq!(r("Bar"), None);
        assert_eq!(r("a.b.C"), None);
    }
}
