//! Rust public API: bare-`pub` items reachable through `pub mod` nesting, inherent `pub fn`
//! methods, `pub` struct fields, enum variants and trait members. `pub(crate)`/`pub(super)`
//! are internal, matching `cargo semver-checks`; trait-impl methods are not separately checked.

use tree_sitter::Node;

use super::{
    ChangeKind, Param, PublicSymbol, Scope, clean, header, line_of, named_children, normalize, text,
};

/// `mut x: T` and `mut self` bind mutably inside the body; callers cannot see it.
fn strip_mut(param: &str) -> String {
    param.strip_prefix("mut ").unwrap_or(param).to_string()
}

fn is_pub(node: Node, src: &str) -> bool {
    named_children(node)
        .into_iter()
        .any(|c| c.kind() == "visibility_modifier" && text(c, src) == "pub")
}

fn visible(node: Node, src: &str, scope: Scope) -> bool {
    scope == Scope::All || is_pub(node, src)
}

pub(super) fn extract(root: Node, src: &str, scope: Scope) -> Vec<PublicSymbol> {
    let mut out = Vec::new();
    items(root, src, "", scope, &mut out);
    out
}

fn qualify(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}::{name}")
    }
}

fn name_of<'a>(node: Node, src: &'a str) -> Option<&'a str> {
    node.child_by_field_name("name").map(|n| text(n, src))
}

fn items(parent: Node, src: &str, prefix: &str, scope: Scope, out: &mut Vec<PublicSymbol>) {
    let siblings = named_children(parent);
    let pub_types: Vec<&str> = siblings
        .iter()
        .filter(|n| {
            matches!(n.kind(), "struct_item" | "enum_item" | "union_item")
                && visible(**n, src, scope)
        })
        .filter_map(|n| name_of(*n, src))
        .collect();
    for node in siblings {
        match node.kind() {
            "impl_item" => impl_block(node, src, prefix, &pub_types, scope, out),
            "function_item" | "struct_item" | "enum_item" | "trait_item" | "type_item"
            | "const_item" | "static_item" | "mod_item" | "union_item"
                if visible(node, src, scope) =>
            {
                public_item(node, src, prefix, scope, out);
            }
            _ => {}
        }
    }
}

fn public_item(node: Node, src: &str, prefix: &str, scope: Scope, out: &mut Vec<PublicSymbol>) {
    let Some(name) = name_of(node, src) else {
        return;
    };
    let key = qualify(prefix, name);
    match node.kind() {
        "function_item" => out.push(function(node, src, key, "function")),
        "struct_item" => {
            out.push(PublicSymbol::new(
                key.clone(),
                "struct",
                header(node, src, "body"),
                line_of(node),
            ));
            struct_fields(node, src, &key, scope, out);
        }
        "enum_item" => {
            out.push(PublicSymbol::new(
                key.clone(),
                "enum",
                header(node, src, "body"),
                line_of(node),
            ));
            variants(node, src, &key, out);
        }
        "trait_item" => {
            out.push(PublicSymbol::new(
                key.clone(),
                "trait",
                header(node, src, "body"),
                line_of(node),
            ));
            trait_members(node, src, &key, out);
        }
        "mod_item" => {
            out.push(PublicSymbol::new(
                key.clone(),
                "module",
                header(node, src, "body"),
                line_of(node),
            ));
            if let Some(body) = node.child_by_field_name("body") {
                items(body, src, &key, scope, out);
            }
        }
        kind => {
            let label = kind.trim_end_matches("_item");
            out.push(PublicSymbol::new(
                key,
                label_static(label),
                header(node, src, "value"),
                line_of(node),
            ));
        }
    }
}

fn label_static(label: &str) -> &'static str {
    match label {
        "type" => "type alias",
        "const" => "constant",
        "static" => "static",
        _ => "item",
    }
}

fn function(node: Node, src: &str, key: String, kind: &'static str) -> PublicSymbol {
    let params = node
        .child_by_field_name("parameters")
        .map(|list| {
            named_children(list)
                .into_iter()
                .filter(|p| !matches!(p.kind(), "attribute_item"))
                .map(|p| Param {
                    text: p
                        .child_by_field_name("type")
                        .map_or_else(|| strip_mut(&clean(p, src)), |t| clean(t, src)),
                    optional: false,
                })
                .collect()
        })
        .unwrap_or_default();
    let ret = node
        .child_by_field_name("return_type")
        .map(|r| clean(r, src));
    PublicSymbol::new(key, kind, header(node, src, "body"), line_of(node)).callable(params, ret)
}

fn impl_block(
    node: Node,
    src: &str,
    prefix: &str,
    pub_types: &[&str],
    scope: Scope,
    out: &mut Vec<PublicSymbol>,
) {
    if node.child_by_field_name("trait").is_some() {
        return;
    }
    let Some(ty) = node.child_by_field_name("type") else {
        return;
    };
    let ty_name = normalize(text(ty, src));
    let bare = ty_name.split('<').next().unwrap_or(&ty_name);
    if !pub_types.contains(&bare) {
        return; // a private type's methods are not reachable API
    }
    let owner = qualify(prefix, bare);
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    for member in named_children(body) {
        if member.kind() == "function_item"
            && visible(member, src, scope)
            && let Some(name) = name_of(member, src)
        {
            out.push(
                function(member, src, format!("{owner}::{name}"), "method").member_of(&owner, None),
            );
        }
    }
}

fn struct_fields(node: Node, src: &str, owner: &str, scope: Scope, out: &mut Vec<PublicSymbol>) {
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    for field in named_children(body) {
        if field.kind() == "field_declaration"
            && visible(field, src, scope)
            && let Some(name) = name_of(field, src)
        {
            let sym = PublicSymbol::new(
                format!("{owner}::{name}"),
                "field",
                clean(field, src),
                line_of(field),
            );
            out.push(sym.member_of(owner, None));
        }
    }
}

fn variants(node: Node, src: &str, owner: &str, out: &mut Vec<PublicSymbol>) {
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    for variant in named_children(body) {
        if variant.kind() == "enum_variant"
            && let Some(name) = name_of(variant, src)
        {
            let sym = PublicSymbol::new(
                format!("{owner}::{name}"),
                "variant",
                clean(variant, src),
                line_of(variant),
            );
            out.push(sym.member_of(owner, Some(ChangeKind::Additive)));
        }
    }
}

fn trait_members(node: Node, src: &str, owner: &str, out: &mut Vec<PublicSymbol>) {
    let Some(body) = node.child_by_field_name("body") else {
        return;
    };
    for member in named_children(body) {
        let required = member.kind() == "function_signature_item";
        if !required && member.kind() != "function_item" {
            continue;
        }
        let Some(name) = name_of(member, src) else {
            continue;
        };
        let on_add = required.then_some(ChangeKind::Breaking);
        out.push(
            function(member, src, format!("{owner}::{name}"), "trait method")
                .member_of(owner, on_add),
        );
    }
}
