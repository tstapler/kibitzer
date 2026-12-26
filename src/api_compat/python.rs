//! Python public API: module-level functions and classes whose names do not start with `_`,
//! plus public methods and `__init__` of those classes. A top-level `__all__` list, when
//! present, replaces the underscore convention as the definition of "public".

use std::collections::HashSet;

use tree_sitter::Node;

use super::{Param, PublicSymbol, Scope, clean, header, line_of, named_children, text};

pub(super) fn extract(root: Node, src: &str, scope: Scope) -> Vec<PublicSymbol> {
    let declared = dunder_all(root, src);
    let mut out = Vec::new();
    for node in named_children(root) {
        let def = unwrap_decorated(node);
        let Some(name) = def.child_by_field_name("name").map(|n| text(n, src)) else {
            continue;
        };
        let public = match &declared {
            _ if scope == Scope::All => true,
            Some(all) => all.contains(name),
            None => !name.starts_with('_'),
        };
        if !public {
            continue;
        }
        match def.kind() {
            "function_definition" => out.push(function(def, src, name.to_string(), "function")),
            "class_definition" => {
                out.push(PublicSymbol::new(
                    name.to_string(),
                    "class",
                    header(def, src, "body"),
                    line_of(def),
                ));
                methods(def, src, name, scope, &mut out);
            }
            _ => {}
        }
    }
    out
}

fn unwrap_decorated(node: Node) -> Node {
    if node.kind() == "decorated_definition" {
        node.child_by_field_name("definition").unwrap_or(node)
    } else {
        node
    }
}

fn function(node: Node, src: &str, key: String, kind: &'static str) -> PublicSymbol {
    let params = node
        .child_by_field_name("parameters")
        .map(|list| {
            named_children(list)
                .into_iter()
                .map(|p| {
                    let text = param_shape(p, src);
                    Param {
                        optional: text.starts_with('*') || text.ends_with("=…"),
                        text,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let ret = node
        .child_by_field_name("return_type")
        .map(|r| clean(r, src));
    PublicSymbol::new(key, kind, header(node, src, "body"), line_of(node))
        .callable(params, ret)
        .lenient_ret()
}

/// A parameter's identity for compatibility: name, splat markers and whether it has a default.
/// Annotations and default values are left out, so typing an untyped signature is not a change.
fn param_shape(p: Node, src: &str) -> String {
    let name_node = p
        .child_by_field_name("name")
        .or_else(|| named_children(p).into_iter().next());
    let name = name_node.map_or_else(|| clean(p, src), |n| clean(n, src));
    let prefix = match p.kind() {
        "list_splat_pattern" => "*",
        "dictionary_splat_pattern" => "**",
        _ => "",
    };
    let default = if p.kind().contains("default_parameter") {
        "=…"
    } else {
        ""
    };
    format!(
        "{}{name}{default}",
        if name.starts_with('*') { "" } else { prefix }
    )
}

fn methods(class: Node, src: &str, owner: &str, scope: Scope, out: &mut Vec<PublicSymbol>) {
    let Some(body) = class.child_by_field_name("body") else {
        return;
    };
    for member in named_children(body) {
        let def = unwrap_decorated(member);
        if def.kind() != "function_definition" {
            continue;
        }
        let Some(name) = def.child_by_field_name("name").map(|n| text(n, src)) else {
            continue;
        };
        if scope == Scope::Public && name.starts_with('_') && name != "__init__" {
            continue;
        }
        let decorators = text(member, src);
        if decorators.contains(&format!("@{name}.setter"))
            || decorators.contains(&format!("@{name}.deleter"))
        {
            continue; // shares its key with the getter; only the getter defines the contract
        }
        out.push(function(def, src, format!("{owner}.{name}"), "method").member_of(owner, None));
    }
}

/// Whether `__all__` is (partly) built at runtime, so the listed names are not the whole API.
pub(super) fn dunder_all_is_partial(root: Node, src: &str) -> bool {
    named_children(root).into_iter().any(|stmt| {
        let line = text(stmt, src);
        if stmt.kind() != "expression_statement" || !line.starts_with("__all__") {
            return false;
        }
        let Some(expr) = named_children(stmt).into_iter().next() else {
            return false;
        };
        let literal = expr
            .child_by_field_name("right")
            .is_some_and(|r| matches!(r.kind(), "list" | "tuple"));
        !literal
    })
}

/// Names listed in a top-level `__all__ = [...]` (or `+=`), if the module declares one.
fn dunder_all(root: Node, src: &str) -> Option<HashSet<String>> {
    let mut names: Option<HashSet<String>> = None;
    for stmt in named_children(root) {
        let Some(assign) = named_children(stmt).into_iter().next() else {
            continue;
        };
        if stmt.kind() != "expression_statement"
            || !matches!(assign.kind(), "assignment" | "augmented_assignment")
        {
            continue;
        }
        let (Some(left), Some(right)) = (
            assign.child_by_field_name("left"),
            assign.child_by_field_name("right"),
        ) else {
            continue;
        };
        if text(left, src) != "__all__" || !matches!(right.kind(), "list" | "tuple") {
            continue;
        }
        let set = names.get_or_insert_with(HashSet::new);
        for item in named_children(right) {
            if item.kind() == "string" {
                set.insert(text(item, src).trim_matches(['"', '\'']).to_string());
            }
        }
    }
    names
}
