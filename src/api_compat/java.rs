//! Java public API: `public` types (top level and nested) and their `public` methods,
//! constructors, fields, enum constants and record components; interface members are public
//! unless `private`. `protected` and package-private declarations are non-public, so
//! narrowing a member to either reports as removed. Modifier-only changes such as adding
//! `final` or `abstract`, and `throws` clauses, are not classified.

use tree_sitter::Node;

use super::{
    ChangeKind, Param, PublicSymbol, Scope, clean, clean_between, line_of, named_children, text,
};

const TYPE_KINDS: [&str; 5] = [
    "class_declaration",
    "interface_declaration",
    "enum_declaration",
    "record_declaration",
    "annotation_type_declaration",
];

pub(super) fn extract(root: Node, src: &str, scope: Scope) -> Vec<PublicSymbol> {
    let mut walk = Walk {
        src,
        scope,
        out: Vec::new(),
    };
    for node in named_children(root) {
        if TYPE_KINDS.contains(&node.kind()) {
            walk.type_declaration(node, None);
        }
    }
    walk.out
}

/// The type whose body is being read; `interface` makes its members public by default.
#[derive(Clone, Copy)]
struct Owner<'a> {
    key: &'a str,
    interface: bool,
}

struct Walk<'s> {
    src: &'s str,
    scope: Scope,
    out: Vec<PublicSymbol>,
}

fn name_of<'a>(node: Node, src: &'a str) -> Option<&'a str> {
    node.child_by_field_name("name").map(|n| text(n, src))
}

fn modifiers_node(node: Node) -> Option<Node> {
    named_children(node)
        .into_iter()
        .find(|c| c.kind() == "modifiers")
}

/// Keyword modifiers (`public`, `static`, ...) without annotations, which are not API shape.
fn keywords<'a>(node: Node, src: &'a str) -> Vec<&'a str> {
    let Some(mods) = modifiers_node(node) else {
        return Vec::new();
    };
    let mut cursor = mods.walk();
    mods.children(&mut cursor)
        .filter(|c| !c.kind().contains("annotation"))
        .map(|c| text(c, src))
        .collect()
}

fn has(node: Node, src: &str, keyword: &str) -> bool {
    keywords(node, src).contains(&keyword)
}

/// Whether `node` is public API; members of an interface are public unless `private`.
fn visible(node: Node, src: &str, in_interface: bool, scope: Scope) -> bool {
    scope == Scope::All || has(node, src, "public") || (in_interface && !has(node, src, "private"))
}

/// Keyword modifiers followed by the declaration text up to `stop` (the node end when absent),
/// annotations and comments dropped, so adding `@Deprecated` is not a signature change.
fn signature(node: Node, src: &str, stop: &str) -> String {
    let start = modifiers_node(node).map_or(node.start_byte(), |m| m.end_byte());
    let end = node
        .child_by_field_name(stop)
        .map_or(node.end_byte(), |n| n.start_byte());
    let rest = clean_between(node, start, end, src);
    let rest = rest.trim_end_matches([';', '{', '=', ' ']);
    let mut parts = keywords(node, src);
    parts.push(rest);
    parts.retain(|p| !p.is_empty());
    parts.join(" ")
}

fn kind_label(node: Node) -> &'static str {
    match node.kind() {
        "interface_declaration" => "interface",
        "enum_declaration" => "enum",
        "record_declaration" => "record",
        "annotation_type_declaration" => "annotation",
        _ => "class",
    }
}

fn member_key(owner: Owner, name: &str) -> String {
    format!("{}.{name}", owner.key)
}

impl Walk<'_> {
    fn visible(&self, node: Node, owner: Option<Owner>) -> bool {
        let interface = owner.is_some_and(|o| o.interface);
        visible(node, self.src, interface, self.scope)
    }

    fn type_declaration(&mut self, node: Node, owner: Option<Owner>) {
        let src = self.src;
        let Some(name) = name_of(node, src) else {
            return;
        };
        if !self.visible(node, owner) {
            return;
        }
        let key = owner.map_or_else(|| name.to_string(), |o| member_key(o, name));
        let stop = if node.kind() == "record_declaration" {
            "parameters"
        } else {
            "body"
        };
        let mut symbol = PublicSymbol::new(
            key.clone(),
            kind_label(node),
            signature(node, src, stop),
            line_of(node),
        );
        if let Some(o) = owner {
            symbol = symbol.member_of(o.key, None);
        }
        self.out.push(symbol);
        let this = Owner {
            key: &key,
            interface: matches!(
                node.kind(),
                "interface_declaration" | "annotation_type_declaration"
            ),
        };
        if node.kind() == "record_declaration" {
            self.components(node, this);
        }
        let Some(body) = node.child_by_field_name("body") else {
            return;
        };
        for member in named_children(body) {
            if member.kind() == "enum_body_declarations" {
                for inner in named_children(member) {
                    self.member(inner, this);
                }
            } else {
                self.member(member, this);
            }
        }
    }

    fn member(&mut self, node: Node, owner: Owner) {
        let src = self.src;
        let kind = node.kind();
        if TYPE_KINDS.contains(&kind) {
            return self.type_declaration(node, Some(owner));
        }
        if kind == "enum_constant" {
            if let Some(name) = name_of(node, src) {
                let sym = PublicSymbol::new(
                    member_key(owner, name),
                    "constant",
                    name.to_string(),
                    line_of(node),
                );
                self.out
                    .push(sym.member_of(owner.key, Some(ChangeKind::Additive)));
            }
            return;
        }
        let known = matches!(
            kind,
            "method_declaration"
                | "constructor_declaration"
                | "field_declaration"
                | "constant_declaration"
                | "annotation_type_element_declaration"
        );
        if !known || !self.visible(node, Some(owner)) {
            return;
        }
        match kind {
            "method_declaration" => self.method(node, owner),
            "constructor_declaration" => {
                let key = member_key(owner, "<init>");
                let sym = callable(node, src, key, "constructor");
                self.out.push(sym.member_of(owner.key, None));
            }
            "annotation_type_element_declaration" => self.annotation_element(node, owner),
            _ => self.fields(node, owner),
        }
    }

    fn method(&mut self, node: Node, owner: Owner) {
        let src = self.src;
        let Some(name) = name_of(node, src) else {
            return;
        };
        let is_abstract = if owner.interface {
            node.child_by_field_name("body").is_none() && !has(node, src, "static")
        } else {
            has(node, src, "abstract")
        };
        // A new abstract method breaks every implementer; a new concrete one breaks nobody.
        let on_add = is_abstract.then_some(ChangeKind::Breaking);
        let sym = callable(node, src, member_key(owner, name), "method");
        self.out.push(sym.member_of(owner.key, on_add));
    }

    fn components(&mut self, node: Node, owner: Owner) {
        let src = self.src;
        let Some(list) = node.child_by_field_name("parameters") else {
            return;
        };
        for p in named_children(list) {
            let (Some(name), Some(ty)) = (name_of(p, src), p.child_by_field_name("type")) else {
                continue;
            };
            let sym = PublicSymbol::new(
                member_key(owner, name),
                "component",
                format!("{} {name}", clean(ty, src)),
                line_of(p),
            );
            // A new component changes the canonical constructor.
            self.out
                .push(sym.member_of(owner.key, Some(ChangeKind::Breaking)));
        }
    }

    fn annotation_element(&mut self, node: Node, owner: Owner) {
        let src = self.src;
        let (Some(name), Some(ty)) = (name_of(node, src), node.child_by_field_name("type")) else {
            return;
        };
        let required = node.child_by_field_name("value").is_none();
        let sym = PublicSymbol::new(
            member_key(owner, name),
            "element",
            format!("{} {name}()", clean(ty, src)),
            line_of(node),
        );
        self.out
            .push(sym.member_of(owner.key, required.then_some(ChangeKind::Breaking)));
    }

    /// One symbol per declarator; the initializer is not part of the contract.
    fn fields(&mut self, node: Node, owner: Owner) {
        let src = self.src;
        let Some(ty) = node.child_by_field_name("type") else {
            return;
        };
        let mods = keywords(node, src).join(" ");
        let mut cursor = node.walk();
        for decl in node.children_by_field_name("declarator", &mut cursor) {
            let Some(name) = name_of(decl, src) else {
                continue;
            };
            let dims = decl
                .child_by_field_name("dimensions")
                .map_or_else(String::new, |d| clean(d, src));
            let name_dims = format!("{name}{dims}");
            let signature = [mods.as_str(), &clean(ty, src), &name_dims]
                .into_iter()
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let sym = PublicSymbol::new(member_key(owner, name), "field", signature, line_of(decl));
            self.out.push(sym.member_of(owner.key, None));
        }
    }
}

fn callable(node: Node, src: &str, key: String, kind: &'static str) -> PublicSymbol {
    let params = node
        .child_by_field_name("parameters")
        .map(|list| parameters(list, src))
        .unwrap_or_default();
    let ret = node.child_by_field_name("type").map(|t| clean(t, src));
    PublicSymbol::new(key, kind, signature(node, src, "body"), line_of(node)).callable(params, ret)
}

/// Parameter types only: renaming a parameter does not break a Java caller. Varargs count as
/// optional because a call can omit them.
fn parameters(list: Node, src: &str) -> Vec<Param> {
    named_children(list)
        .into_iter()
        .filter_map(|p| match p.kind() {
            "formal_parameter" => {
                let dims = p
                    .child_by_field_name("dimensions")
                    .map_or_else(String::new, |d| clean(d, src));
                let ty = p
                    .child_by_field_name("type")
                    .map_or_else(|| clean(p, src), |t| clean(t, src));
                Some(Param {
                    text: format!("{ty}{dims}"),
                    optional: false,
                })
            }
            "spread_parameter" => {
                let ty = named_children(p)
                    .into_iter()
                    .find(|c| c.kind() != "modifiers");
                Some(Param {
                    text: format!("{}...", ty.map_or_else(String::new, |t| clean(t, src))),
                    optional: true,
                })
            }
            _ => None,
        })
        .collect()
}
