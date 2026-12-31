//! Kotlin properties and property accesses (spike
//! `project_plans/non-rust-parity-extraction/implementation/spikes/field-data.md`). Like Java, a
//! member function reads its own properties by bare name, so an identifier counts only when the
//! class declares a property of that name in the same file and no parameter or local of the
//! function uses it; `this.<name>` counts whenever it is not a call's callee.
//!
//! Only members of named non-interface classes are scanned, matching the symbols: functions in
//! `companion`/`object` bodies and anonymous objects are not entered. A `$name` string-template
//! shorthand lexes as plain text in this grammar, so only `${name}` is seen.

use std::collections::HashSet;

use tree_sitter::Node;

use crate::arch_model::AccessKind;
use crate::java_fields::{Ctx, dedup_from, push};
use crate::js_fields::{squash, text};
use crate::symbol_extract::{RawFieldAccessSite, build_id};

const NESTED_TYPES: &[&str] = &["class_declaration", "object_literal"];

fn is_interface(class: Node) -> bool {
    let mut cursor = class.walk();
    class.children(&mut cursor).any(|c| c.kind() == "interface")
}

pub(crate) fn class_parts(node: Node) -> Option<(Node, Node)> {
    if node.kind() != "class_declaration" || is_interface(node) {
        return None;
    }
    let name = node.child_by_field_name("name")?;
    let mut cursor = node.walk();
    let body = node
        .children(&mut cursor)
        .find(|c| matches!(c.kind(), "class_body" | "enum_class_body"));
    // A body-less class (`data class D(val x: Int)`) still owns its constructor properties.
    Some((name, body.unwrap_or(node)))
}

fn has_child(node: Node, kind: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| c.kind() == kind)
}

/// The text of the type written after the first `:` of `node`, empty without one.
fn annotated_type(node: Node, source: &str) -> String {
    let mut cursor = node.walk();
    let mut after_colon = false;
    for child in node.children(&mut cursor) {
        if child.kind() == ":" {
            after_colon = true;
        } else if after_colon && child.is_named() {
            return squash(text(child, source));
        }
    }
    String::new()
}

fn first_identifier<'a>(node: Node<'a>) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .find(|c| c.kind() == "identifier")
}

/// `(property, type text)` of every constructor `val`/`var` and body property. Properties with
/// an extension receiver are not data of the instance.
pub(crate) fn own_fields(class: Node, body: Node, source: &str) -> Vec<(String, String)> {
    let mut out = constructor_properties(class, source);
    out.extend(body_properties(body, source));
    out
}

fn constructor_properties(class: Node, source: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cursor = class.walk();
    let ctors = class
        .children(&mut cursor)
        .filter(|c| c.kind() == "primary_constructor");
    for ctor in ctors {
        let mut inner = ctor.walk();
        let params = ctor
            .named_children(&mut inner)
            .flat_map(|list| list.named_children(&mut list.walk()).collect::<Vec<_>>());
        for param in params {
            let is_property = param.kind() == "class_parameter"
                && (has_child(param, "val") || has_child(param, "var"));
            if let Some(name) = first_identifier(param).filter(|_| is_property) {
                out.push((
                    text(name, source).to_string(),
                    annotated_type(param, source),
                ));
            }
        }
    }
    out
}

fn body_properties(body: Node, source: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cursor = body.walk();
    for member in body
        .named_children(&mut cursor)
        .filter(|m| m.kind() == "property_declaration" && !has_child(*m, "."))
    {
        let mut inner = member.walk();
        let declaration = member
            .named_children(&mut inner)
            .find(|c| c.kind() == "variable_declaration");
        let Some(decl) = declaration else { continue };
        if let Some(name) = first_identifier(decl) {
            out.push((text(name, source).to_string(), annotated_type(decl, source)));
        }
    }
    out
}

/// `(class, property, type text)` for every property of every named non-interface class.
pub fn struct_fields(root: Node, source: &str, out: &mut Vec<(String, String, String)>) {
    if let Some((name, body)) = class_parts(root) {
        let start = out.len();
        for (field, ty) in own_fields(root, body, source) {
            out.push((text(name, source).to_string(), field, ty));
        }
        dedup_from(out, start);
    }
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        struct_fields(child, source, out);
    }
}

/// Property accesses of every member function and secondary constructor of every named class.
pub fn field_accesses(root: Node, source: &str, package_path: &str) -> Vec<RawFieldAccessSite> {
    let mut out = Vec::new();
    methods(root, source, package_path, &mut out);
    out
}

fn methods(node: Node, source: &str, package_path: &str, out: &mut Vec<RawFieldAccessSite>) {
    if let Some((name, body)) = class_parts(node) {
        let own: HashSet<String> = own_fields(node, body, source)
            .into_iter()
            .map(|(field, _)| field)
            .collect();
        let mut cursor = body.walk();
        for member in body.named_children(&mut cursor) {
            if matches!(
                member.kind(),
                "function_declaration" | "secondary_constructor"
            ) && !has_child(member, ".")
            {
                scan_member(
                    member,
                    text(name, source),
                    &own,
                    (source, package_path),
                    out,
                );
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        methods(child, source, package_path, out);
    }
}

fn scan_member(
    member: Node,
    class: &str,
    own: &HashSet<String>,
    (source, package_path): (&str, &str),
    out: &mut Vec<RawFieldAccessSite>,
) {
    let method_name = member
        .child_by_field_name("name")
        .map_or("constructor", |n| text(n, source));
    let mut shadow = HashSet::new();
    collect_shadow(member, source, &mut shadow);
    let ctx = Ctx {
        source,
        package_path,
        class,
        method_id: build_id(package_path, Some(class), method_name),
        own: own.clone(),
        shadow,
    };
    scan(member, &ctx, out);
}

/// Every name a parameter or local of the function binds, anywhere in it (see Java).
pub(crate) fn collect_shadow(node: Node, source: &str, shadow: &mut HashSet<String>) {
    if NESTED_TYPES.contains(&node.kind()) {
        return;
    }
    if matches!(
        node.kind(),
        "parameter" | "variable_declaration" | "catch_block"
    ) && let Some(name) = first_identifier(node)
    {
        shadow.insert(text(name, source).to_string());
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_shadow(child, source, shadow);
    }
}

fn scan(node: Node, ctx: &Ctx, out: &mut Vec<RawFieldAccessSite>) {
    if NESTED_TYPES.contains(&node.kind()) {
        return;
    }
    match node.kind() {
        "navigation_expression" => explicit_this(node, ctx, out),
        "identifier" => unqualified(node, ctx, out),
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        scan(child, ctx, out);
    }
}

fn is_first_named(parent: Node, node: Node) -> bool {
    parent.named_child(0).is_some_and(|n| n.id() == node.id())
}

fn access_of(node: Node) -> AccessKind {
    let Some(parent) = node.parent() else {
        return AccessKind::Read;
    };
    let is_target = parent
        .child_by_field_name("left")
        .is_some_and(|n| n.id() == node.id());
    let steps = has_child(parent, "++") || has_child(parent, "--");
    match parent.kind() {
        "assignment" if is_target => AccessKind::Write,
        "unary_expression" if steps => AccessKind::Write,
        _ => AccessKind::Read,
    }
}

/// `this.x` with a bare `this` (not `this@Outer`) that is not a call's callee.
fn explicit_this(node: Node, ctx: &Ctx, out: &mut Vec<RawFieldAccessSite>) {
    let (Some(receiver), Some(field)) = (node.named_child(0), node.named_child(1)) else {
        return;
    };
    let is_plain_this = receiver.kind() == "this_expression" && receiver.child_count() == 1;
    let is_callee = node
        .parent()
        .is_some_and(|p| p.kind() == "call_expression" && is_first_named(p, node));
    if is_plain_this && field.kind() == "identifier" && !is_callee {
        push(node, text(field, ctx.source), access_of(node), ctx, out);
    }
}

fn unqualified(node: Node, ctx: &Ctx, out: &mut Vec<RawFieldAccessSite>) {
    let name = text(node, ctx.source);
    if !ctx.own.contains(name) || ctx.shadow.contains(name) {
        return;
    }
    if let Some(parent) = node.parent() {
        let not_an_expression = match parent.kind() {
            // The receiver is a read; the selector after the dot is not.
            "navigation_expression" => !is_first_named(parent, node),
            "call_expression" => is_first_named(parent, node),
            "value_argument" => node.next_sibling().is_some_and(|s| s.kind() == "="),
            "user_type" | "function_declaration" => true,
            _ => false,
        };
        if not_an_expression {
            return;
        }
    }
    push(node, name, access_of(node), ctx, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::Language;
    use crate::symbol_extract::{
        extract_field_access_sites_for_file, extract_struct_field_types_for_file,
    };

    fn parse(src: &str) -> tree_sitter::Tree {
        let tree = crate::checker::GrammarCache::new()
            .parse(Language::Kotlin, src)
            .expect("parses");
        assert!(!tree.root_node().has_error(), "fixture must parse: {src}");
        tree
    }

    fn fields(src: &str) -> Vec<(String, String, String)> {
        extract_struct_field_types_for_file(Language::Kotlin, src, &parse(src))
    }

    fn sites(src: &str) -> Vec<RawFieldAccessSite> {
        extract_field_access_sites_for_file(Language::Kotlin, src, &parse(src), "pkg")
    }

    fn accessed(src: &str) -> Vec<(String, AccessKind)> {
        sites(src)
            .into_iter()
            .map(|s| (s.field_name, s.access))
            .collect()
    }

    fn names(src: &str) -> Vec<String> {
        let mut v: Vec<String> = fields(src).into_iter().map(|f| f.1).collect();
        v.sort();
        v
    }

    fn reads(names: &[&str]) -> Vec<(String, AccessKind)> {
        names
            .iter()
            .map(|n| (n.to_string(), AccessKind::Read))
            .collect()
    }

    const CLASS: &str = "class A(val p: Int, q: Int, var r: String = \"\") : B() {\n    val a = 1\n    var b: Map<String,  Int> = x\n    val c by lazy { 1 }\n    lateinit var d: String\n    val String.ext: Int get() = 1\n    companion object {\n        val k = 1\n    }\n}\n";

    #[test]
    fn declares_constructor_and_body_properties_with_types() {
        assert_eq!(names(CLASS), ["a", "b", "c", "d", "p", "r"]);
        let f = fields(CLASS);
        let ty = |n: &str| f.iter().find(|f| f.1 == n).unwrap().2.clone();
        assert_eq!(ty("p"), "Int");
        assert_eq!(ty("r"), "String");
        assert_eq!(ty("b"), "Map<String, Int>");
        assert_eq!(ty("a"), "");
        assert!(f.iter().all(|f| f.0 == "A"));
    }

    #[test]
    fn interfaces_declare_and_scan_nothing_and_bodyless_classes_declare_ctor_properties() {
        let src = "interface I {\n    val v: Int\n    fun f() {\n        v\n    }\n}\ndata class D(val dd: Int)\n";
        let f = fields(src);
        assert_eq!(
            f.iter()
                .map(|f| (f.0.as_str(), f.1.as_str()))
                .collect::<Vec<_>>(),
            [("D", "dd")]
        );
        assert!(sites(src).is_empty());
    }

    #[test]
    fn nested_classes_and_enums_declare_for_their_own_name() {
        let src = "class A {\n    val a = 1\n    class N {\n        val n = 1\n    }\n    object O {\n        val o = 1\n    }\n}\nenum class E(val code: Int) {\n    X(1);\n    val extra = 2\n}\n";
        let f = fields(src);
        let pairs: Vec<(&str, &str)> = f.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
        assert_eq!(
            pairs,
            [("A", "a"), ("N", "n"), ("E", "code"), ("E", "extra")]
        );
    }

    #[test]
    fn bare_names_and_this_are_reads_and_writes_of_the_function() {
        use AccessKind::{Read, Write};
        let src = "class A {\n    var a = 1\n    var b = 2\n    fun r(): Int {\n        return a + this.b\n    }\n    fun w() {\n        a = 1\n        this.b += 2\n        a++\n        --b\n    }\n}\n";
        let got: Vec<(String, String, AccessKind)> = sites(src)
            .into_iter()
            .map(|s| (s.caller_id, s.field_name, s.access))
            .collect();
        let m = |id: &str, f: &str, k| (id.to_string(), f.to_string(), k);
        assert_eq!(
            got,
            vec![
                m("pkg::A.r", "a", Read),
                m("pkg::A.r", "b", Read),
                m("pkg::A.w", "a", Write),
                m("pkg::A.w", "b", Write),
                m("pkg::A.w", "a", Write),
                m("pkg::A.w", "b", Write),
            ]
        );
    }

    #[test]
    fn expression_bodies_and_parameter_defaults_are_scanned() {
        let src = "class A {\n    val a = 1\n    val b = 2\n    fun f() = a\n    fun g(x: Int = b) {\n    }\n}\n";
        assert_eq!(accessed(src), reads(&["a", "b"]));
    }

    #[test]
    fn parameters_and_locals_shadow_the_property() {
        let src = "class A {\n    val a = 1\n    val b = 1\n    val c = 1\n    val d = 1\n    val e = 1\n    val f = 1\n    val g = 1\n    fun m(a: Int) {\n        val b = 2\n        for (c in xs) {\n            use(c)\n        }\n        val (d, z) = pair\n        val fn = { e: Int -> e }\n        try {\n            use(1)\n        } catch (g: Exception) {\n            use(g)\n        }\n        use(a, b, d)\n        use(f)\n    }\n}\n";
        assert_eq!(accessed(src), reads(&["f"]));
    }

    #[test]
    fn a_shadowed_name_is_still_read_through_this() {
        let src = "class A {\n    var a = 1\n    fun set(a: Int) {\n        this.a = a\n    }\n}\n";
        assert_eq!(accessed(src), vec![("a".to_string(), AccessKind::Write)]);
    }

    #[test]
    fn calls_selectors_types_and_foreign_receivers_are_not_property_reads() {
        let src = "class A {\n    val a = 1\n    val run = 1\n    fun m(o: A) {\n        run()\n        this.run()\n        o.a = 2\n        Foo.a\n        x.a\n        use(a = 3)\n        val t: a = null\n    }\n}\n";
        assert!(accessed(src).is_empty(), "{:?}", accessed(src));
    }

    #[test]
    fn arguments_receivers_and_template_expressions_are_reads() {
        let src = "class A {\n    val a = 1\n    val l = 1\n    fun m() {\n        foo(a)\n        l.add(1)\n        this.l.clear()\n        println(\"${a}\")\n        val f = { it: Int -> a }\n    }\n}\n";
        assert_eq!(accessed(src), reads(&["a", "l", "l", "a", "a"]));
    }

    #[test]
    fn this_with_a_label_or_super_is_not_the_class_receiver() {
        let src = "class A {\n    val a = 1\n    fun m() {\n        this@A.a\n        super.a\n    }\n}\n";
        assert!(accessed(src).is_empty(), "{:?}", accessed(src));
    }

    #[test]
    fn companion_object_and_anonymous_object_bodies_are_not_scanned() {
        let src = "class A {\n    val a = 1\n    val b = 1\n    companion object {\n        fun cm() {\n            use(a)\n        }\n    }\n    fun m() {\n        val o = object : Foo {\n            fun z() {\n                use(a)\n            }\n        }\n        use(b)\n    }\n}\n";
        assert_eq!(accessed(src), reads(&["b"]));
    }

    #[test]
    fn assignment_right_hand_sides_are_reads_and_only_targets_are_writes() {
        use AccessKind::{Read, Write};
        let src = "class A {\n    var a = 1\n    var b = 2\n    fun m() {\n        b = a\n        this.b = this.a\n    }\n}\n";
        let got: Vec<_> = sites(src)
            .into_iter()
            .map(|s| (s.field_name, s.access))
            .collect();
        let m = |f: &str, k| (f.to_string(), k);
        assert_eq!(
            got,
            vec![m("b", Write), m("a", Read), m("b", Write), m("a", Read)]
        );
    }

    #[test]
    fn negation_and_not_are_reads_but_prefix_steps_are_writes() {
        use AccessKind::{Read, Write};
        let src = "class A {\n    var a = 1\n    var n = true\n    var c = 1\n    fun m() {\n        use(-a)\n        use(!n)\n        ++c\n    }\n}\n";
        let got: Vec<_> = sites(src)
            .into_iter()
            .map(|s| (s.field_name, s.access))
            .collect();
        let m = |f: &str, k| (f.to_string(), k);
        assert_eq!(got, vec![m("a", Read), m("n", Read), m("c", Write)]);
    }

    #[test]
    fn local_classes_do_not_inherit_the_function_scope() {
        let src = "class A {\n    val a = 1\n    val b = 1\n    fun m() {\n        class L {\n            fun z() = a\n        }\n        use(b)\n    }\n}\n";
        assert_eq!(accessed(src), reads(&["b"]));
    }

    #[test]
    fn extension_functions_record_nothing() {
        let src = "class A {\n    val a = 1\n    fun String.f() {\n        use(a)\n    }\n}\n";
        assert!(sites(src).is_empty());
    }

    #[test]
    fn secondary_constructors_use_the_constructor_id() {
        let src = "class A {\n    var b = 1\n    constructor(x: Int) : this() {\n        b = x\n    }\n}\n";
        let got = sites(src);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].caller_id, "pkg::A.constructor");
        assert_eq!(got[0].access, AccessKind::Write);
    }

    #[test]
    fn local_functions_keep_the_class_receiver_and_their_own_parameters_shadow() {
        let src = "class A {\n    val a = 1\n    val b = 1\n    fun m() {\n        fun inner(b: Int) {\n            use(a, b)\n        }\n    }\n}\n";
        assert_eq!(accessed(src), reads(&["a"]));
    }

    #[test]
    fn a_function_named_like_a_property_is_not_a_read() {
        let src = "class A {\n    val a = 1\n    fun a() {\n    }\n}\n";
        assert!(sites(src).is_empty());
    }

    #[test]
    fn a_redeclared_property_is_listed_once() {
        let src = "class A {\n    val a: Int = 1\n    val a: String = \"\"\n}\n";
        assert_eq!(fields(src), [("A".into(), "a".into(), "Int".into())]);
    }

    #[test]
    fn each_access_records_its_one_based_line() {
        let src = "class A {\n    var a = 1\n    fun m() {\n        a = 2\n        use(this.a)\n    }\n}\n";
        let lines: Vec<usize> = sites(src).into_iter().map(|s| s.line).collect();
        assert_eq!(lines, [4, 5]);
    }

    #[test]
    fn annotation_names_are_not_reads() {
        let src = "class A {\n    val a = 1\n    fun m() {\n        @a val q = 1\n        use(q)\n    }\n}\n";
        assert!(accessed(src).is_empty(), "{:?}", accessed(src));
    }

    #[test]
    fn implicit_receiver_scopes_are_attributed_to_the_enclosing_class() {
        let src = "class A {\n    var a = 1\n    fun m() {\n        with(o) { a }\n        o.apply { a = 2 }\n    }\n}\n";
        assert_eq!(
            accessed(src),
            [
                ("a".to_string(), AccessKind::Read),
                ("a".to_string(), AccessKind::Write)
            ]
        );
    }
}
