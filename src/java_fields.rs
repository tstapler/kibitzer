//! Java instance fields and field accesses (spike
//! `project_plans/non-rust-parity-extraction/implementation/spikes/field-data.md`). Java reads
//! its own fields by bare name, so an unqualified identifier counts only when the class declares
//! a field of that name in the same file and no parameter or local of the method uses it;
//! `this.<name>` counts whenever it is not a call's callee (a Java callee is never a `field_access`).
//!
//! Only members of named classes, enums and records are scanned, matching the `Type` symbols so
//! method ids line up with the model. Anonymous and local class bodies are not entered.

use std::collections::HashSet;
use std::path::PathBuf;

use tree_sitter::Node;

use crate::arch_model::AccessKind;
use crate::js_fields::{has_token, squash, text};
use crate::symbol_extract::{RawFieldAccessSite, build_id};

const NESTED_TYPES: &[&str] = &[
    "class_declaration",
    "interface_declaration",
    "enum_declaration",
    "record_declaration",
    "class_body",
];

/// The scanned method's identity plus the names that decide what an identifier means.
pub(crate) struct Ctx<'a> {
    pub source: &'a str,
    pub package_path: &'a str,
    pub class: &'a str,
    pub method_id: String,
    pub own: HashSet<String>,
    pub shadow: HashSet<String>,
}

pub(crate) fn push(
    node: Node,
    field: &str,
    access: AccessKind,
    ctx: &Ctx,
    out: &mut Vec<RawFieldAccessSite>,
) {
    out.push(RawFieldAccessSite {
        package_path: ctx.package_path.to_string(),
        caller_id: ctx.method_id.clone(),
        receiver_type: ctx.class.to_string(),
        field_name: field.to_string(),
        access,
        file: PathBuf::new(),
        line: node.start_position().row + 1,
    });
}

/// Keeps the first declaration of each field name added since `start`.
pub(crate) fn dedup_from(out: &mut Vec<(String, String, String)>, start: usize) {
    let mut seen = HashSet::new();
    let tail = out.split_off(start);
    out.extend(
        tail.into_iter()
            .filter(|(_, field, _)| seen.insert(field.clone())),
    );
}

pub(crate) fn class_parts(node: Node) -> Option<(Node, Node)> {
    if !matches!(
        node.kind(),
        "class_declaration" | "enum_declaration" | "record_declaration"
    ) {
        return None;
    }
    Some((
        node.child_by_field_name("name")?,
        node.child_by_field_name("body")?,
    ))
}

/// The members of a class body; an enum keeps them after its constants.
fn members(body: Node) -> Vec<Node> {
    let mut cursor = body.walk();
    let mut out = Vec::new();
    for child in body.named_children(&mut cursor) {
        if child.kind() == "enum_body_declarations" {
            let mut inner = child.walk();
            out.extend(child.named_children(&mut inner));
        } else {
            out.push(child);
        }
    }
    out
}

fn is_static(member: Node) -> bool {
    let mut cursor = member.walk();
    member
        .children(&mut cursor)
        .any(|c| c.kind() == "modifiers" && has_token(c, "static"))
}

/// `(field, type text)` of every instance field: non-static field declarations and record
/// components.
pub(crate) fn own_fields(class: Node, body: Node, source: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(params) = class.child_by_field_name("parameters") {
        let mut cursor = params.walk();
        for param in params.named_children(&mut cursor) {
            if let (Some(name), Some(ty)) = (
                param.child_by_field_name("name"),
                param.child_by_field_name("type"),
            ) {
                out.push((text(name, source).to_string(), squash(text(ty, source))));
            }
        }
    }
    for member in members(body) {
        if member.kind() != "field_declaration" || is_static(member) {
            continue;
        }
        let ty = member
            .child_by_field_name("type")
            .map(|t| squash(text(t, source)))
            .unwrap_or_default();
        let mut cursor = member.walk();
        for declarator in member.children_by_field_name("declarator", &mut cursor) {
            if let Some(name) = declarator.child_by_field_name("name") {
                out.push((text(name, source).to_string(), ty.clone()));
            }
        }
    }
    out
}

/// `(class, field, type text)` for every instance field of every named class.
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

/// Field accesses of every instance method and constructor of every named class.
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
        for member in members(body) {
            if matches!(
                member.kind(),
                "method_declaration" | "constructor_declaration"
            ) && !is_static(member)
            {
                let class = text(name, source);
                scan_method(member, class, &own, (source, package_path), out);
            }
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        methods(child, source, package_path, out);
    }
}

fn scan_method(
    member: Node,
    class: &str,
    own: &HashSet<String>,
    (source, package_path): (&str, &str),
    out: &mut Vec<RawFieldAccessSite>,
) {
    let (Some(method_name), Some(method_body)) = (
        member.child_by_field_name("name"),
        member.child_by_field_name("body"),
    ) else {
        return;
    };
    let mut shadow = HashSet::new();
    for scope in [member.child_by_field_name("parameters"), Some(method_body)]
        .into_iter()
        .flatten()
    {
        collect_shadow(scope, source, &mut shadow);
    }
    let ctx = Ctx {
        source,
        package_path,
        class,
        method_id: build_id(package_path, Some(class), text(method_name, source)),
        own: own.clone(),
        shadow,
    };
    scan(method_body, &ctx, out);
}

/// Every name a parameter or local of the method binds, anywhere in it: a late local hides the
/// field for the whole method, trading a little recall for no false field read.
pub(crate) fn collect_shadow(node: Node, source: &str, shadow: &mut HashSet<String>) {
    if NESTED_TYPES.contains(&node.kind()) {
        return;
    }
    let mut bind = |n: Option<Node>| {
        if let Some(n) = n.filter(|n| n.kind() == "identifier") {
            shadow.insert(text(n, source).to_string());
        }
    };
    match node.kind() {
        "formal_parameter"
        | "variable_declarator"
        | "catch_formal_parameter"
        | "resource"
        | "enhanced_for_statement"
        | "instanceof_expression" => bind(node.child_by_field_name("name")),
        "type_pattern" | "record_pattern_component" | "inferred_parameters" => {
            let mut cursor = node.walk();
            for child in node.named_children(&mut cursor) {
                bind(Some(child));
            }
        }
        "lambda_expression" => bind(node.child_by_field_name("parameters")),
        _ => {}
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
        "field_access" => explicit_this(node, ctx, out),
        "identifier" => unqualified(node, ctx, out),
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        scan(child, ctx, out);
    }
}

fn access_of(node: Node) -> AccessKind {
    let Some(parent) = node.parent() else {
        return AccessKind::Read;
    };
    let is_target = parent
        .child_by_field_name("left")
        .is_some_and(|n| n.id() == node.id());
    match parent.kind() {
        "assignment_expression" if is_target => AccessKind::Write,
        "update_expression" => AccessKind::Write,
        _ => AccessKind::Read,
    }
}

fn explicit_this(node: Node, ctx: &Ctx, out: &mut Vec<RawFieldAccessSite>) {
    let (Some(object), Some(field)) = (
        node.child_by_field_name("object"),
        node.child_by_field_name("field"),
    ) else {
        return;
    };
    if object.kind() == "this" {
        push(node, text(field, ctx.source), access_of(node), ctx, out);
    }
}

fn unqualified(node: Node, ctx: &Ctx, out: &mut Vec<RawFieldAccessSite>) {
    let name = text(node, ctx.source);
    if !ctx.own.contains(name) || ctx.shadow.contains(name) {
        return;
    }
    if let Some(parent) = node.parent() {
        let is_member_name = |field: &str| {
            parent
                .child_by_field_name(field)
                .is_some_and(|n| n.id() == node.id())
        };
        let not_an_expression = match parent.kind() {
            "method_invocation" => is_member_name("name"),
            "field_access" => is_member_name("field"),
            // The receiver of `a::foo` is a read; only the member name after `::` is not.
            "method_reference" => node.prev_sibling().is_some(),
            "scoped_identifier" | "labeled_statement" | "break_statement"
            | "continue_statement" => true,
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
        crate::checker::GrammarCache::new()
            .parse(Language::Java, src)
            .expect("parses")
    }

    fn fields(src: &str) -> Vec<(String, String, String)> {
        extract_struct_field_types_for_file(Language::Java, src, &parse(src))
    }

    fn sites(src: &str) -> Vec<RawFieldAccessSite> {
        extract_field_access_sites_for_file(Language::Java, src, &parse(src), "pkg")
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

    #[test]
    fn declares_instance_fields_with_types_and_skips_static() {
        let src = "class A {\n  private int a, b = 1;\n  static int s;\n  final java.util.List<String>  l;\n  int[] arr;\n}\n";
        assert_eq!(names(src), ["a", "arr", "b", "l"]);
        let f = fields(src);
        let ty = |n: &str| f.iter().find(|f| f.1 == n).unwrap().2.clone();
        assert_eq!(ty("a"), "int");
        assert_eq!(ty("b"), "int");
        assert_eq!(ty("l"), "java.util.List<String>");
        assert_eq!(ty("arr"), "int[]");
        assert!(f.iter().all(|f| f.0 == "A"));
    }

    #[test]
    fn records_and_enums_declare_their_fields() {
        let src = "record R(int x, String y) { int extra; }\nenum E { A, B; int v; static int w; }\ninterface I { int K = 1; }\n";
        let f = fields(src);
        let by = |c: &str| {
            let mut v: Vec<&str> = f
                .iter()
                .filter(|f| f.0 == c)
                .map(|f| f.1.as_str())
                .collect();
            v.sort();
            v
        };
        assert_eq!(by("R"), ["extra", "x", "y"]);
        assert_eq!(by("E"), ["v"]);
        assert!(by("I").is_empty());
        assert_eq!(
            f.iter().find(|f| f.1 == "y").unwrap().2,
            "String",
            "record component type"
        );
    }

    #[test]
    fn nested_classes_declare_for_their_own_name() {
        let src = "class A { int a; class B { int b; } void m() { class L { int l; } } }\n";
        let f = fields(src);
        let pairs: Vec<(&str, &str)> = f.iter().map(|f| (f.0.as_str(), f.1.as_str())).collect();
        assert_eq!(pairs, [("A", "a"), ("B", "b"), ("L", "l")]);
    }

    #[test]
    fn bare_names_and_this_are_reads_and_writes_of_the_method() {
        use AccessKind::{Read, Write};
        let src = "class A {\n  int a; int b;\n  int r() { return a + this.b; }\n  void w() { a = 1; this.b += 2; a++; --b; }\n}\n";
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
    fn parameters_and_locals_shadow_the_field() {
        let src = "class A {\n  int a; int b; int c; int d; int e; int f; int g; int h;\n  void m(int a) {\n    int b = 1;\n    for (int c = 0; c < 1; c++) {}\n    for (String d : xs) {}\n    try { } catch (RuntimeException e) { }\n    Runnable r = () -> { int z = f; };\n    java.util.function.Function<Integer, Integer> fn = g -> g;\n    if (o instanceof Foo h) { }\n    use(a, b, c, d, e, g, h);\n  }\n}\n";
        assert_eq!(accessed(src), reads(&["f"]));
    }

    #[test]
    fn a_shadowed_name_is_still_read_through_this() {
        let src = "class A {\n  int a;\n  void set(int a) { this.a = a; }\n}\n";
        assert_eq!(accessed(src), vec![("a".to_string(), AccessKind::Write)]);
    }

    #[test]
    fn resource_pattern_and_lambda_bindings_shadow() {
        let src = "class A {\n  int r; int p; int q; int s;\n  void m() throws Exception {\n    try (X r = open()) { use(r); }\n    switch (o) { case Foo p -> use(p); default -> { } }\n    java.util.function.BiFunction<Integer, Integer, Integer> f = (q, w) -> q;\n    java.util.function.Function<Integer, Integer> g = (Integer s) -> s;\n  }\n}\n";
        assert!(accessed(src).is_empty(), "{:?}", accessed(src));
    }

    #[test]
    fn calls_foreign_receivers_types_and_static_members_are_not_field_reads() {
        let src = "class A {\n  int a; int b; static int s; int run;\n  void m(A other) {\n    run();\n    other.a = 1;\n    A.s = 2;\n    s = 3;\n    this.run();\n    x.b();\n    Runnable r = A::b;\n    int k = other.b;\n  }\n}\n";
        assert!(accessed(src).is_empty(), "{:?}", accessed(src));
    }

    #[test]
    fn arguments_and_receivers_of_calls_are_reads() {
        let src = "class A {\n  int a; List<String> l;\n  void m() { foo(a); l.add(\"x\"); this.l.clear(); }\n}\n";
        assert_eq!(accessed(src), reads(&["a", "l", "l"]));
    }

    #[test]
    fn names_the_class_does_not_declare_are_ignored_unless_through_this() {
        let src = "class A extends Base {\n  int a;\n  void m() { use(inherited); use(this.inherited); }\n}\n";
        assert_eq!(accessed(src), reads(&["inherited"]));
    }

    #[test]
    fn anonymous_and_local_classes_do_not_inherit_the_method_scope() {
        let src = "class A {\n  int a; int b;\n  void m() {\n    Object o = new Object() { int a; void z() { a = 1; use(b); } };\n    class L { void l() { use(a); } }\n    use(b);\n  }\n}\n";
        assert_eq!(accessed(src), reads(&["b"]));
    }

    #[test]
    fn assignment_right_hand_sides_are_reads_and_only_targets_are_writes() {
        use AccessKind::{Read, Write};
        let src = "class A {\n  int a; int b;\n  void m() { b = a; this.b = this.a; }\n}\n";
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
    fn local_interfaces_do_not_inherit_the_method_scope() {
        let src = "class A {\n  int a; int b;\n  void m() {\n    interface I { default void z() { use(a); } }\n    use(b);\n  }\n}\n";
        assert_eq!(accessed(src), reads(&["b"]));
    }

    #[test]
    fn static_methods_initializers_and_field_initializers_record_nothing() {
        let src = "class A {\n  int a;\n  int b = a;\n  { a = 1; }\n  static int s() { return a; }\n  static void t(A x) { use(x.a); }\n}\n";
        assert!(accessed(src).is_empty(), "{:?}", accessed(src));
    }

    #[test]
    fn constructors_use_the_class_as_their_id() {
        let src = "class A {\n  int a;\n  A(int x) { this.a = x; }\n}\n";
        let got = sites(src);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].caller_id, "pkg::A.A");
        assert_eq!(got[0].receiver_type, "A");
    }

    #[test]
    fn enum_methods_read_enum_fields() {
        let src = "enum E { X, Y; int v; int get() { return v; } }\n";
        assert_eq!(accessed(src), reads(&["v"]));
    }

    #[test]
    fn a_redeclared_field_is_listed_once() {
        let src = "class A { int a; String a; }\n";
        assert_eq!(fields(src), [("A".into(), "a".into(), "int".into())]);
    }

    #[test]
    fn each_access_records_its_one_based_line() {
        let src = "class A {\n  int a;\n  void m() {\n    a = 1;\n    use(this.a);\n  }\n}\n";
        let lines: Vec<usize> = sites(src).into_iter().map(|s| s.line).collect();
        assert_eq!(lines, [4, 5]);
    }

    #[test]
    fn interfaces_declare_and_scan_nothing() {
        let src = "interface I { int K = 1; default int m() { return K; } }\n";
        assert!(fields(src).is_empty());
        assert!(sites(src).is_empty());
    }

    #[test]
    fn record_deconstruction_components_shadow() {
        let src = "class A {\n  int a; int b; int c;\n  void m(Object o) {\n    if (o instanceof P(int a, var b)) { use(a, b); }\n    use(c);\n  }\n}\n";
        assert_eq!(accessed(src), reads(&["c"]));
    }

    #[test]
    fn labels_named_like_fields_are_not_reads() {
        let src = "class A {\n  int a; int b; int c;\n  void m() {\n    a: for (;;) { break a; }\n    b: while (true) { continue b; }\n    use(c);\n  }\n}\n";
        assert_eq!(accessed(src), reads(&["c"]));
    }

    #[test]
    fn nested_type_bindings_do_not_hide_the_outer_field() {
        let src = "class A {\n  int b; int c;\n  void m() {\n    Object o = new Object() { void z(int b) { } };\n    record R(int c) { }\n    use(b, c);\n  }\n}\n";
        assert_eq!(accessed(src), reads(&["b", "c"]));
    }

    #[test]
    fn method_reference_receivers_are_reads_and_member_names_are_not() {
        let src = "class A {\n  Object a; int b;\n  void m() {\n    use(a::foo);\n    use(this::b);\n    use(A::b);\n  }\n}\n";
        assert_eq!(accessed(src), reads(&["a"]));
    }
}
