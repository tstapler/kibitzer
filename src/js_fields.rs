//! TypeScript, TSX and JavaScript class fields and `this.<field>` accesses (spike
//! `project_plans/non-rust-parity-extraction/implementation/spikes/field-data.md`). Syntactic:
//! a name is only kept later if it matches a declared field (`resolve_field_access_edges`), so
//! the walk records every `this.<name>` that is not a call's callee. Kind strings are shared by
//! the three grammars.
//!
//! Only `class_declaration` is handled, matching which classes `classify_node` turns into
//! `Type` symbols, so the method ids built here line up with the model's symbols.

use std::path::PathBuf;

use tree_sitter::Node;

use crate::arch_model::AccessKind;
use crate::checker::Language;
use crate::symbol_extract::{RawFieldAccessSite, build_id, strip_generic_params};

pub(crate) fn text<'a>(node: Node, source: &'a str) -> &'a str {
    &source[node.byte_range()]
}

pub(crate) fn squash(type_text: &str) -> String {
    type_text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn has_token(node: Node, token: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|c| c.kind() == token)
}

fn is_field_name(node: Node) -> bool {
    matches!(
        node.kind(),
        "property_identifier" | "private_property_identifier"
    )
}

/// The class name and body of a named `class_declaration`.
fn class_parts(node: Node) -> Option<(Node, Node)> {
    if node.kind() != "class_declaration" {
        return None;
    }
    Some((
        node.child_by_field_name("name")?,
        node.child_by_field_name("body")?,
    ))
}

fn is_constructor(member: Node, source: &str) -> bool {
    member.kind() == "method_definition"
        && !has_token(member, "static")
        && member
            .child_by_field_name("name")
            .is_some_and(|n| text(n, source) == "constructor")
}

/// `(class, field, type text)` for every instance field: class fields, TypeScript
/// constructor parameter properties, and (JavaScript only) `this.x = ...` in the constructor.
/// Static fields are not instance data and are skipped. The type text is empty without an
/// annotation.
pub fn struct_fields(
    root: Node,
    source: &str,
    language: Language,
    out: &mut Vec<(String, String, String)>,
) {
    if let Some((name, body)) = class_parts(root) {
        let class = text(name, source);
        let start = out.len();
        let mut cursor = body.walk();
        for member in body.named_children(&mut cursor) {
            match member.kind() {
                "public_field_definition" | "field_definition" => {
                    class_field(member, source, class, out)
                }
                _ if is_constructor(member, source) => {
                    constructor_fields(member, source, language, class, out)
                }
                _ => {}
            }
        }
        dedup_from(out, start);
    }
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        struct_fields(child, source, language, out);
    }
}

fn dedup_from(out: &mut Vec<(String, String, String)>, start: usize) {
    let mut seen = std::collections::HashSet::new();
    let tail = out.split_off(start);
    out.extend(
        tail.into_iter()
            .filter(|(_, field, _)| seen.insert(field.clone())),
    );
}

fn class_field(member: Node, source: &str, class: &str, out: &mut Vec<(String, String, String)>) {
    if has_token(member, "static") {
        return;
    }
    // `name` in the TypeScript grammar, `property` in the JavaScript one.
    let Some(name) = member
        .child_by_field_name("name")
        .or_else(|| member.child_by_field_name("property"))
        .filter(|n| is_field_name(*n))
    else {
        return;
    };
    let ty = member
        .child_by_field_name("type")
        .and_then(|annotation| annotation.named_child(0))
        .map(|ty| squash(text(ty, source)))
        .unwrap_or_default();
    out.push((class.into(), text(name, source).into(), ty));
}

fn constructor_fields(
    ctor: Node,
    source: &str,
    language: Language,
    class: &str,
    out: &mut Vec<(String, String, String)>,
) {
    if let Some(params) = ctor.child_by_field_name("parameters") {
        let mut cursor = params.walk();
        for param in params.named_children(&mut cursor) {
            let is_property = matches!(param.kind(), "required_parameter" | "optional_parameter")
                && (has_token(param, "accessibility_modifier") || has_token(param, "readonly"));
            let Some(name) = param
                .child_by_field_name("pattern")
                .filter(|n| is_property && n.kind() == "identifier")
            else {
                continue;
            };
            let ty = param
                .child_by_field_name("type")
                .and_then(|annotation| annotation.named_child(0))
                .map(|ty| squash(text(ty, source)))
                .unwrap_or_default();
            out.push((class.into(), text(name, source).into(), ty));
        }
    }
    if language == Language::JavaScript
        && let Some(body) = ctor.child_by_field_name("body")
    {
        let mut sites = Vec::new();
        let this_class = Ctx {
            source,
            package_path: "",
            class,
            method_id: String::new(),
        };
        scan(body, &this_class, &mut sites);
        for site in sites.into_iter().filter(|s| s.access == AccessKind::Write) {
            out.push((class.into(), site.field_name, String::new()));
        }
    }
}

/// Field accesses of every instance method of every named class.
pub fn this_accesses(root: Node, source: &str, package_path: &str) -> Vec<RawFieldAccessSite> {
    let mut out = Vec::new();
    methods(root, source, package_path, &mut out);
    out
}

struct Ctx<'a> {
    source: &'a str,
    package_path: &'a str,
    class: &'a str,
    method_id: String,
}

fn methods(node: Node, source: &str, package_path: &str, out: &mut Vec<RawFieldAccessSite>) {
    if let Some((name, body)) = class_parts(node) {
        let class = text(name, source);
        let mut cursor = body.walk();
        for member in body.named_children(&mut cursor) {
            if member.kind() != "method_definition" || has_token(member, "static") {
                continue;
            }
            let (Some(method_name), Some(method_body)) = (
                member.child_by_field_name("name"),
                member.child_by_field_name("body"),
            ) else {
                continue;
            };
            let ctx = Ctx {
                source,
                package_path,
                class,
                method_id: build_id(
                    package_path,
                    Some(class),
                    &strip_generic_params(text(method_name, source)),
                ),
            };
            // A default value (`node = this.current`) reads the instance too.
            if let Some(params) = member.child_by_field_name("parameters") {
                scan(params, &ctx, out);
            }
            scan(method_body, &ctx, out);
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        methods(child, source, package_path, out);
    }
}

fn push(node: Node, field: &str, access: AccessKind, ctx: &Ctx, out: &mut Vec<RawFieldAccessSite>) {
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

fn scan(node: Node, ctx: &Ctx, out: &mut Vec<RawFieldAccessSite>) {
    match node.kind() {
        // A nested non-arrow function, method or class rebinds `this`; arrow functions keep it.
        "function_expression"
        | "function_declaration"
        | "generator_function"
        | "generator_function_declaration"
        | "method_definition"
        | "class_declaration"
        | "class"
        | "abstract_class_declaration" => return,
        "member_expression" => scan_member(node, ctx, out),
        "variable_declarator" => scan_destructure(node, ctx, out),
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        scan(child, ctx, out);
    }
}

fn scan_member(node: Node, ctx: &Ctx, out: &mut Vec<RawFieldAccessSite>) {
    let (Some(object), Some(property)) = (
        node.child_by_field_name("object"),
        node.child_by_field_name("property"),
    ) else {
        return;
    };
    if object.kind() != "this" || !is_field_name(property) {
        return;
    }
    // `this.x!` is the same access as `this.x`.
    let mut outer = node;
    while let Some(parent) = outer.parent().filter(|p| p.kind() == "non_null_expression") {
        outer = parent;
    }
    let Some(parent) = outer.parent() else {
        push(node, text(property, ctx.source), AccessKind::Read, ctx, out);
        return;
    };
    let is_field_of = |name: &str| {
        parent
            .child_by_field_name(name)
            .is_some_and(|n| n.id() == outer.id())
    };
    if parent.kind() == "call_expression" && is_field_of("function") {
        return;
    }
    let access = match parent.kind() {
        "assignment_expression" | "augmented_assignment_expression" if is_field_of("left") => {
            AccessKind::Write
        }
        "update_expression" => AccessKind::Write,
        _ => AccessKind::Read,
    };
    push(node, text(property, ctx.source), access, ctx, out);
}

/// `const { a, b: c } = this;` reads `a` and `b`.
fn scan_destructure(node: Node, ctx: &Ctx, out: &mut Vec<RawFieldAccessSite>) {
    let (Some(pattern), Some(value)) = (
        node.child_by_field_name("name"),
        node.child_by_field_name("value"),
    ) else {
        return;
    };
    if pattern.kind() != "object_pattern" || value.kind() != "this" {
        return;
    }
    let mut cursor = pattern.walk();
    for entry in pattern.named_children(&mut cursor) {
        let key = match entry.kind() {
            "shorthand_property_identifier_pattern" => Some(entry),
            "object_assignment_pattern" => entry
                .child_by_field_name("left")
                .filter(|l| l.kind() == "shorthand_property_identifier_pattern"),
            "pair_pattern" => entry.child_by_field_name("key"),
            _ => None,
        };
        if let Some(key) = key.filter(|k| {
            matches!(
                k.kind(),
                "shorthand_property_identifier_pattern" | "property_identifier"
            )
        }) {
            push(key, text(key, ctx.source), AccessKind::Read, ctx, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbol_extract::{
        extract_field_access_sites_for_file, extract_struct_field_types_for_file,
    };

    fn parse(language: Language, src: &str) -> tree_sitter::Tree {
        crate::checker::GrammarCache::new()
            .parse(language, src)
            .expect("parses")
    }

    fn fields(language: Language, src: &str) -> Vec<(String, String, String)> {
        extract_struct_field_types_for_file(language, src, &parse(language, src))
    }

    fn accesses(language: Language, src: &str) -> Vec<(String, String, AccessKind)> {
        extract_field_access_sites_for_file(language, src, &parse(language, src), "pkg")
            .into_iter()
            .map(|s| (s.caller_id, s.field_name, s.access))
            .collect()
    }

    fn names(language: Language, src: &str) -> Vec<String> {
        let mut v: Vec<String> = fields(language, src).into_iter().map(|f| f.1).collect();
        v.sort();
        v
    }

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    const TS_CLASS: &str = "class Box<T> extends Base {\n  public a: number = 1;\n  private readonly b: Map<string,  T>;\n  c?: string;\n  #d = 0;\n  static s = 1;\n  handler = () => 1;\n  constructor(private x: number, readonly y: string, z: number) { super(); }\n  get g(): number { return 1; }\n  m(): void {}\n}\n";

    #[test]
    fn ts_declares_instance_fields_and_parameter_properties() {
        assert_eq!(
            names(Language::TypeScript, TS_CLASS),
            s(&["#d", "a", "b", "c", "handler", "x", "y"])
        );
        let f = fields(Language::TypeScript, TS_CLASS);
        let ty = |n: &str| f.iter().find(|f| f.1 == n).unwrap().2.clone();
        assert_eq!(ty("a"), "number");
        assert_eq!(ty("b"), "Map<string, T>");
        assert_eq!(ty("x"), "number");
        assert_eq!(ty("#d"), "");
        assert!(f.iter().all(|f| f.0 == "Box"));
    }

    #[test]
    fn tsx_shares_the_typescript_rules() {
        assert_eq!(
            names(Language::Tsx, TS_CLASS),
            names(Language::TypeScript, TS_CLASS)
        );
    }

    #[test]
    fn ts_does_not_declare_fields_from_constructor_assignments() {
        let src = "class A { constructor() { this.n = 1; } }\n";
        assert!(fields(Language::TypeScript, src).is_empty());
    }

    #[test]
    fn js_declares_class_fields_and_constructor_assignments() {
        let src = "class A {\n  f = 1;\n  static s = 2;\n  constructor() { this.a = 1; this.b = this.a; this.f = 3; if (x) { this.c = 2; } }\n  m() { this.late = 1; }\n}\n";
        assert_eq!(names(Language::JavaScript, src), s(&["a", "b", "c", "f"]));
    }

    #[test]
    fn js_constructor_closure_assignments_are_not_fields() {
        let src = "class A { constructor() { function inner() { this.n = 1; } } }\n";
        assert!(fields(Language::JavaScript, src).is_empty());
    }

    #[test]
    fn nested_and_anonymous_classes_declare_for_their_own_name() {
        let src = "class A { a = 1; m() { class B { b = 2; } } }\nconst C = class { c = 3; };\n";
        let f = fields(Language::TypeScript, src);
        assert_eq!(
            f.iter()
                .map(|f| (f.0.as_str(), f.1.as_str()))
                .collect::<Vec<_>>(),
            vec![("A", "a"), ("B", "b")]
        );
    }

    #[test]
    fn abstract_classes_are_skipped_like_the_symbol_table() {
        let src = "abstract class A { a = 1; m() { return this.a; } }\n";
        assert!(fields(Language::TypeScript, src).is_empty());
        assert!(accesses(Language::TypeScript, src).is_empty());
    }

    const METHODS: &str = "class A {\n  a = 1; b = 2;\n  r() { return this.a + this.b; }\n  w() { this.a = 1; this.b += 2; this.a++; }\n}\n";

    #[test]
    fn this_reads_and_writes_are_attributed_to_the_method() {
        use AccessKind::{Read, Write};
        let got = accesses(Language::TypeScript, METHODS);
        let m = |id: &str, f: &str, k| (id.to_string(), f.to_string(), k);
        assert_eq!(
            got,
            vec![
                m("pkg::A.r", "a", Read),
                m("pkg::A.r", "b", Read),
                m("pkg::A.w", "a", Write),
                m("pkg::A.w", "b", Write),
                m("pkg::A.w", "a", Write),
            ]
        );
    }

    #[test]
    fn javascript_uses_the_same_rules() {
        let src = "class A {\n  r() { return this.a; }\n  w() { this.a = 1; }\n}\n";
        let got = accesses(Language::JavaScript, src);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].2, AccessKind::Read);
        assert_eq!(got[1].2, AccessKind::Write);
    }

    #[test]
    fn a_callee_is_not_a_field_access_but_its_arguments_are() {
        let src = "class A { m() { this.f(this.x); this.g!(); this.h?.(); const k = this.cb; } }\n";
        let got: Vec<String> = accesses(Language::TypeScript, src)
            .into_iter()
            .map(|a| a.1)
            .collect();
        assert_eq!(got, s(&["x", "cb"]));
    }

    #[test]
    fn non_null_assertions_keep_the_access_kind() {
        let src = "class A { m() { this.a! = 1; const v = this.b!; } }\n";
        let got = accesses(Language::TypeScript, src);
        assert_eq!(got[0].2, AccessKind::Write);
        assert_eq!(got[1].2, AccessKind::Read);
    }

    #[test]
    fn nested_functions_and_classes_do_not_inherit_this() {
        let src = "class A {\n  m() {\n    function f() { return this.nf; }\n    const g = function () { return this.ge; };\n    const o = { k() { return this.ok; } };\n    class B { n() { return this.bn; } }\n    const K = class { f = this.ce; };\n    const arrow = () => this.kept;\n    return this.own;\n  }\n}\n";
        let got: Vec<String> = accesses(Language::TypeScript, src)
            .into_iter()
            .map(|a| a.1)
            .collect();
        assert_eq!(got, s(&["kept", "own", "bn"]));
    }

    #[test]
    fn static_methods_and_foreign_receivers_are_ignored() {
        let src = "class A {\n  static s() { return this.a; }\n  m(other: A) { return other.a + self.a + this.b.c; }\n}\n";
        let got: Vec<String> = accesses(Language::TypeScript, src)
            .into_iter()
            .map(|a| a.1)
            .collect();
        assert_eq!(got, s(&["b"]));
    }

    #[test]
    fn destructuring_this_reads_the_named_fields() {
        let src =
            "class A { m() { const { a, b: c, d = 1, ...rest } = this; const { e } = other; } }\n";
        let got: Vec<String> = accesses(Language::TypeScript, src)
            .into_iter()
            .map(|a| a.1)
            .collect();
        assert_eq!(got, s(&["a", "b", "d"]));
    }

    #[test]
    fn parameter_defaults_read_the_instance() {
        let src = "class A { m(node = this.cur, f = () => this.arrow, g = function () { return this.no; }) {} }\n";
        let got: Vec<String> = accesses(Language::JavaScript, src)
            .into_iter()
            .map(|a| a.1)
            .collect();
        assert_eq!(got, s(&["cur", "arrow"]));
    }

    #[test]
    fn computed_and_dynamic_member_names_are_not_recorded() {
        let src = "class A { m() { return this[key] + this['lit']; } }\n";
        assert!(accesses(Language::TypeScript, src).is_empty());
    }

    #[test]
    fn constructor_accesses_use_the_constructor_id() {
        let src = "class A { a = 1; constructor() { this.a = 2; } }\n";
        let got = accesses(Language::TypeScript, src);
        assert_eq!(got[0].0, "pkg::A.constructor");
    }

    #[test]
    fn nested_generators_and_abstract_classes_do_not_inherit_this() {
        for inner in [
            "function* g() { return this.x; }",
            "const g = function* () { return this.x; };",
            "abstract class B { f = this.x; }",
        ] {
            let src = format!("class A {{ m() {{ {inner} return this.own; }} }}\n");
            let got: Vec<String> = accesses(Language::TypeScript, &src)
                .into_iter()
                .map(|a| a.1)
                .collect();
            assert_eq!(got, s(&["own"]), "{inner}");
        }
    }

    #[test]
    fn optional_parameter_properties_are_declared() {
        let src = "class A { constructor(private x?: number, y?: number) {} }\n";
        assert_eq!(names(Language::TypeScript, src), s(&["x"]));
    }

    #[test]
    fn stacked_non_null_assertions_keep_the_access_kind() {
        let got = accesses(Language::TypeScript, "class A { m() { this.a!! = 1; } }\n");
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].2, AccessKind::Write);
    }

    #[test]
    fn computed_destructuring_keys_are_not_recorded() {
        let src = "class A { m() { const { [k]: v, a } = this; } }\n";
        let got: Vec<String> = accesses(Language::TypeScript, src)
            .into_iter()
            .map(|a| a.1)
            .collect();
        assert_eq!(got, s(&["a"]));
    }

    #[test]
    fn each_access_records_its_one_based_line() {
        let src = "class A {\n  m() {\n    this.a = 1;\n    const { b } = this;\n    return this.c;\n  }\n}\n";
        let lines: Vec<(String, usize)> = extract_field_access_sites_for_file(
            Language::TypeScript,
            src,
            &parse(Language::TypeScript, src),
            "pkg",
        )
        .into_iter()
        .map(|s| (s.field_name, s.line))
        .collect();
        assert_eq!(
            lines,
            vec![("a".into(), 3), ("b".into(), 4), ("c".into(), 5)]
        );
    }

    #[test]
    fn extraction_stays_empty_for_unsupported_languages() {
        let src = "class A:\n    def m(self):\n        return self.a\n";
        assert!(fields(Language::Python, src).is_empty());
        assert!(accesses(Language::Python, src).is_empty());
    }
}
