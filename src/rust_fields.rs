//! Rust struct fields and `self.<field>` accesses for the model checks (`god-class`,
//! `extract-superclass-rust`). Syntactic: a `#[cfg(test)]`
//! method or a `macro_rules!` body is skipped, but macro *arguments* are scanned as tokens,
//! since `write!(f, "{}", self.x)` is how Rust code commonly reads a field.

use std::path::PathBuf;

use tree_sitter::Node;

use crate::arch_model::AccessKind;
use crate::node_kind::RustKind;
use crate::rust_syntax::RustProdContext;
use crate::symbol_extract::{RawFieldAccessSite, build_id, rust_impl_type_name};

fn text<'a>(node: Node, source: &'a str) -> &'a str {
    &source[node.start_byte()..node.end_byte()]
}

fn squash(type_text: &str) -> String {
    type_text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `(struct, field, type text)` for every struct with fields; a tuple struct's are `0`, `1`, ...
pub fn struct_fields(root: Node, source: &str, out: &mut Vec<(String, String, String)>) {
    if RustKind::of(root) == RustKind::StructItem
        && let Some(name) = root.child_by_field_name("name")
        && let Some(body) = root.child_by_field_name("body")
    {
        let mut cursor = body.walk();
        if RustKind::of(body) == RustKind::OrderedFieldDeclarationList {
            // A tuple struct's fields are named by position, as `self.0` reads them.
            for (i, ty) in body.children_by_field_name("type", &mut cursor).enumerate() {
                out.push((
                    text(name, source).into(),
                    i.to_string(),
                    squash(text(ty, source)),
                ));
            }
        }
        let mut cursor = body.walk();
        for field in body.named_children(&mut cursor) {
            if RustKind::of(field) != RustKind::FieldDeclaration {
                continue;
            }
            if let (Some(f), Some(ty)) = (
                field.child_by_field_name("name"),
                field.child_by_field_name("type"),
            ) {
                let ty = squash(text(ty, source));
                out.push((text(name, source).into(), text(f, source).into(), ty));
            }
        }
    }
    let mut cursor = root.walk();
    for child in root.children(&mut cursor) {
        struct_fields(child, source, out);
    }
}

/// Field accesses of every `self` method in an `impl` block.
pub fn self_accesses(root: Node, source: &str, package_path: &str) -> Vec<RawFieldAccessSite> {
    let mut out = Vec::new();
    let prod = RustProdContext::new(root, source.as_bytes());
    methods(root, source, package_path, &prod, &mut out);
    out
}

struct Method<'a> {
    id: String,
    type_name: String,
    package_path: &'a str,
}

fn methods(
    node: Node,
    source: &str,
    package_path: &str,
    prod: &RustProdContext,
    out: &mut Vec<RawFieldAccessSite>,
) {
    if RustKind::of(node) == RustKind::FunctionItem
        && has_self_parameter(node, source)
        && prod.is_production(node)
        && let Some(type_name) = rust_impl_type_name(node, source)
        && let Some(name) = node.child_by_field_name("name")
        && let Some(body) = node.child_by_field_name("body")
    {
        let method = Method {
            id: build_id(package_path, Some(&type_name), text(name, source)),
            type_name,
            package_path,
        };
        scan(body, source, &method, out);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        methods(child, source, package_path, prod, out);
    }
}

pub(crate) fn has_self_parameter(function: Node, source: &str) -> bool {
    let Some(params) = function.child_by_field_name("parameters") else {
        return false;
    };
    let mut cursor = params.walk();
    params.named_children(&mut cursor).any(|p| {
        RustKind::of(p) == RustKind::SelfParameter
            || p.child_by_field_name("pattern")
                .is_some_and(|n| text(n, source) == "self")
    })
}

fn push_access(
    node: Node,
    field: &str,
    access: AccessKind,
    m: &Method,
    out: &mut Vec<RawFieldAccessSite>,
) {
    out.push(RawFieldAccessSite {
        package_path: m.package_path.to_string(),
        caller_id: m.id.clone(),
        receiver_type: m.type_name.clone(),
        field_name: field.to_string(),
        access,
        file: PathBuf::new(),
        line: node.start_position().row + 1,
    });
}

fn scan(node: Node, source: &str, m: &Method, out: &mut Vec<RawFieldAccessSite>) {
    match RustKind::of(node) {
        // A nested item has no access to the outer `self`.
        RustKind::FunctionItem | RustKind::ImplItem | RustKind::MacroDefinition => return,
        RustKind::TokenTree => scan_tokens(node, source, m, out),
        RustKind::FieldExpression => scan_field(node, source, m, out),
        RustKind::StructPattern => scan_destructure(node, source, m, out),
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        scan(child, source, m, out);
    }
}

fn scan_field(node: Node, source: &str, m: &Method, out: &mut Vec<RawFieldAccessSite>) {
    let (Some(value), Some(field)) = (
        node.child_by_field_name("value"),
        node.child_by_field_name("field"),
    ) else {
        return;
    };
    if text(value, source) != "self"
        || !matches!(
            RustKind::of(field),
            RustKind::FieldIdentifier | RustKind::IntegerLiteral
        )
    {
        return;
    }
    let name = text(field, source);
    if !is_callee(node) {
        push_access(node, name, access_kind(node), m, out);
    }
}

/// `let Self { a, b } = self;` reads the fields it binds.
fn scan_destructure(node: Node, source: &str, m: &Method, out: &mut Vec<RawFieldAccessSite>) {
    let Some(ty) = node.child_by_field_name("type") else {
        return;
    };
    if text(ty, source) != "Self" && text(ty, source) != m.type_name {
        return;
    }
    let mut cursor = node.walk();
    for p in node.named_children(&mut cursor) {
        if RustKind::of(p) == RustKind::FieldPattern
            && let Some(name) = p.child_by_field_name("name")
        {
            push_access(p, text(name, source), AccessKind::Read, m, out);
        }
    }
}

/// Macro arguments are unparsed tokens: look for the `self` `.` `name` sequence.
fn scan_tokens(tree: Node, source: &str, m: &Method, out: &mut Vec<RawFieldAccessSite>) {
    let mut cursor = tree.walk();
    let children: Vec<Node> = tree.children(&mut cursor).collect();
    for (i, w) in children.windows(3).enumerate() {
        if text(w[0], source) != "self" || text(w[1], source) != "." {
            continue;
        }
        if !matches!(
            RustKind::of(w[2]),
            RustKind::Identifier | RustKind::FieldIdentifier
        ) {
            continue;
        }
        let name = text(w[2], source);
        let is_call = children
            .get(i + 3)
            .is_some_and(|n| text(*n, source).starts_with('('));
        if !is_call {
            push_access(w[2], name, AccessKind::Read, m, out);
        }
    }
}

pub(crate) fn is_callee(field_expression: Node) -> bool {
    field_expression.parent().is_some_and(|p| {
        let call = if RustKind::of(p) == RustKind::GenericFunction {
            p.parent()
        } else {
            Some(p)
        };
        call.is_some_and(|c| {
            RustKind::of(c) == RustKind::CallExpression
                && c.child_by_field_name("function")
                    .is_some_and(|f| f.start_byte() == field_expression.start_byte())
        })
    })
}

/// Write when the field (or a projection of it) is assigned to or mutably borrowed.
fn access_kind(node: Node) -> AccessKind {
    let mut cur = node;
    while let Some(parent) = cur.parent() {
        match RustKind::of(parent) {
            RustKind::FieldExpression => cur = parent,
            // Only the indexed base is projected; the index itself is read.
            RustKind::IndexExpression
                if parent
                    .named_child(0)
                    .is_some_and(|b| b.start_byte() == cur.start_byte()) =>
            {
                cur = parent
            }
            RustKind::AssignmentExpression | RustKind::CompoundAssignmentExpr => {
                let is_left = parent
                    .child_by_field_name("left")
                    .is_some_and(|l| l.start_byte() == cur.start_byte());
                return if is_left {
                    AccessKind::Write
                } else {
                    AccessKind::Read
                };
            }
            RustKind::ReferenceExpression => {
                let mut cursor = parent.walk();
                let mutable = parent
                    .children(&mut cursor)
                    .any(|c| RustKind::of(c) == RustKind::MutableSpecifier);
                return if mutable {
                    AccessKind::Write
                } else {
                    AccessKind::Read
                };
            }
            _ => break,
        }
    }
    AccessKind::Read
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::{GrammarCache, Language};

    fn uses(src: &str) -> Vec<RawFieldAccessSite> {
        let tree = GrammarCache::new().parse(Language::Rust, src).unwrap();
        self_accesses(tree.root_node(), src, "p")
    }

    fn fields_of(u: &[RawFieldAccessSite], method: &str) -> Vec<String> {
        let mut out: Vec<String> = u
            .iter()
            .filter(|a| a.caller_id == format!("p::A.{method}"))
            .map(|a| a.field_name.clone())
            .collect();
        out.sort();
        out.dedup();
        out
    }

    #[test]
    fn rust_field_access_records_reads_writes_and_skips_calls() {
        let u = uses(
            "impl A { fn f(&self) -> u8 { self.x + self.y } fn g(&mut self) { self.x = 1; self.h(); Self::k(); } }",
        );
        assert_eq!(fields_of(&u, "f"), ["x", "y"]);
        assert_eq!(fields_of(&u, "g"), ["x"]);
        assert!(
            u.iter()
                .any(|a| a.caller_id == "p::A.g" && a.access == AccessKind::Write)
        );
    }

    #[test]
    fn rust_field_access_kind_is_write_only_for_assignment_targets_and_mutable_borrows() {
        use AccessKind::{Read, Write};
        for (body, want) in [
            ("self.x = 1", Write),
            ("self.x += 1", Write),
            ("self.x[0] = 1", Write),
            ("self.x.y = 1", Write),
            ("g(&mut self.x)", Write),
            ("g(&self.x)", Read),
            ("let a = self.x", Read),
            ("a = self.x", Read),
            ("a[self.x] += 1", Read),
        ] {
            let u = uses(&format!("impl A {{ fn f(&mut self) {{ {body}; }} }}"));
            let kinds: Vec<AccessKind> = u.iter().map(|a| a.access).collect();
            assert_eq!(kinds, [want], "{body}");
        }
    }

    #[test]
    fn rust_field_access_reads_macro_arguments_and_destructuring() {
        let u = uses(
            "impl A { fn f(&self) { println!(\"{}{}\", self.x, self.len()); } fn g(self) { let Self { y, z: _ } = self; } }",
        );
        assert_eq!(fields_of(&u, "f"), ["x"]);
        assert_eq!(fields_of(&u, "g"), ["y", "z"]);
    }

    #[test]
    fn rust_field_access_skips_test_code_associated_fns_and_macro_definitions() {
        let u = uses(
            "#[cfg(test)]\nimpl A { fn t(&self) { self.x; } }\nimpl A { fn assoc(a: &A) { a.x; } fn m(&self) { macro_rules! q { () => { self.x } } } }",
        );
        assert!(u.is_empty(), "{u:?}");
    }

    #[test]
    fn rust_struct_fields_are_extracted_with_type_text() {
        let src = "struct A<T> { x: u8, pub y: Vec<T> } struct B(u8); struct C<T>(pub T, u8);";
        let tree = GrammarCache::new().parse(Language::Rust, src).unwrap();
        let mut out = Vec::new();
        struct_fields(tree.root_node(), src, &mut out);
        assert_eq!(
            out,
            [
                ("A".into(), "x".into(), "u8".into()),
                ("A".into(), "y".into(), "Vec<T>".into()),
                ("B".into(), "0".into(), "u8".into()),
                ("C".into(), "0".into(), "T".into()),
                ("C".into(), "1".into(), "u8".into())
            ]
        );
    }
}
