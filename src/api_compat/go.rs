//! Go public API: every exported (capitalized) function, method, type, const, var, struct field
//! and interface method. A method counts only when its receiver type is exported too.

use tree_sitter::Node;

use super::{
    ChangeKind, Param, PublicSymbol, Scope, clean, header, line_of, named_children, normalize, text,
};

fn exported(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

fn wanted(name: &str, scope: Scope) -> bool {
    exported(name) || (scope == Scope::All && name != "_")
}

pub(super) fn extract(root: Node, src: &str, scope: Scope) -> Vec<PublicSymbol> {
    let mut out = Vec::new();
    // A `main` package cannot be imported, so its exported names are not an API.
    if named_children(root).into_iter().any(|n| {
        n.kind() == "package_clause" && text(n, src).split_whitespace().nth(1) == Some("main")
    }) {
        return out;
    }
    for node in named_children(root) {
        match node.kind() {
            "function_declaration" => function(node, src, None, scope, &mut out),
            "method_declaration" => method(node, src, scope, &mut out),
            "type_declaration" => {
                for spec in named_children(node) {
                    type_spec(spec, src, scope, &mut out);
                }
            }
            "const_declaration" | "var_declaration" => value_specs(node, src, scope, &mut out),
            _ => {}
        }
    }
    out
}

fn params_of(node: Node, field: &str, src: &str) -> Vec<Param> {
    node.child_by_field_name(field)
        .map(|list| {
            let mut params = Vec::new();
            for p in named_children(list) {
                let variadic = p.kind() == "variadic_parameter_declaration";
                let ty = p
                    .child_by_field_name("type")
                    .map_or_else(|| clean(p, src), |t| clean(t, src));
                let mut cursor = p.walk();
                let names = p.children_by_field_name("name", &mut cursor).count().max(1);
                let text = if variadic { format!("...{ty}") } else { ty };
                // `a, b int` is two parameters of type int; names are not part of the contract.
                params.extend((0..names).map(|_| Param {
                    text: text.clone(),
                    optional: variadic,
                }));
            }
            params
        })
        .unwrap_or_default()
}

fn result_of(node: Node, src: &str) -> Option<String> {
    node.child_by_field_name("result").map(|r| {
        if r.kind() != "parameter_list" {
            return clean(r, src);
        }
        // Rebuilt from the entries so a trailing comma or line breaks don't read as a change.
        let items: Vec<String> = named_children(r)
            .into_iter()
            .map(|p| clean(p, src))
            .collect();
        format!("({})", items.join(", "))
    })
}

fn function(node: Node, src: &str, recv: Option<&str>, scope: Scope, out: &mut Vec<PublicSymbol>) {
    let Some(name) = node.child_by_field_name("name").map(|n| text(n, src)) else {
        return;
    };
    if !wanted(name, scope) {
        return;
    }
    let (key, kind) = match recv {
        Some(r) => (format!("{r}.{name}"), "method"),
        None => (name.to_string(), "function"),
    };
    let sym = PublicSymbol::new(key, kind, header(node, src, "body"), line_of(node))
        .callable(params_of(node, "parameters", src), result_of(node, src));
    out.push(match recv {
        Some(r) => sym.member_of(r, None),
        None => sym,
    });
}

fn receiver_type(node: Node, src: &str) -> Option<String> {
    let recv = node.child_by_field_name("receiver")?;
    let decl = named_children(recv).into_iter().next()?;
    let ty = text(decl.child_by_field_name("type")?, src);
    let base = ty.trim_start_matches('*');
    let base = base.split('[').next().unwrap_or(base);
    Some(base.to_string())
}

fn method(node: Node, src: &str, scope: Scope, out: &mut Vec<PublicSymbol>) {
    if let Some(recv) = receiver_type(node, src)
        && wanted(&recv, scope)
    {
        function(node, src, Some(&recv), scope, out);
    }
}

fn value_specs(decl: Node, src: &str, scope: Scope, out: &mut Vec<PublicSymbol>) {
    let keyword = if decl.kind() == "const_declaration" {
        "const"
    } else {
        "var"
    };
    let mut specs = Vec::new();
    for child in named_children(decl) {
        if child.kind().ends_with("_spec_list") {
            specs.extend(named_children(child));
        } else {
            specs.push(child);
        }
    }
    for spec in specs {
        let ty = spec
            .child_by_field_name("type")
            .map(|t| format!(" {}", normalize(text(t, src))))
            .unwrap_or_default();
        let mut cursor = spec.walk();
        for name in spec.children_by_field_name("name", &mut cursor) {
            let n = text(name, src);
            if wanted(n, scope) {
                let sig = format!("{keyword} {n}{ty}");
                out.push(PublicSymbol::new(
                    n.to_string(),
                    keyword,
                    sig,
                    line_of(name),
                ));
            }
        }
    }
}

fn type_spec(spec: Node, src: &str, scope: Scope, out: &mut Vec<PublicSymbol>) {
    let Some(name_node) = spec.child_by_field_name("name") else {
        return;
    };
    let name = text(name_node, src);
    if !wanted(name, scope) {
        return;
    }
    let ty = spec.child_by_field_name("type");
    let tparams = spec
        .child_by_field_name("type_parameters")
        .map(|t| text(t, src))
        .unwrap_or_default();
    let shape = match ty.map(|t| t.kind()) {
        Some("struct_type") => "struct".to_string(),
        Some("interface_type") => "interface".to_string(),
        _ => ty.map(|t| clean(t, src)).unwrap_or_default(),
    };
    let sig = format!("type {name}{tparams} {shape}");
    out.push(PublicSymbol::new(
        name.to_string(),
        "type",
        sig,
        line_of(spec),
    ));
    match ty {
        Some(t) if t.kind() == "struct_type" => struct_fields(name, t, src, scope, out),
        Some(t) if t.kind() == "interface_type" => interface_methods(name, t, src, scope, out),
        _ => {}
    }
}

fn struct_fields(
    owner: &str,
    struct_ty: Node,
    src: &str,
    scope: Scope,
    out: &mut Vec<PublicSymbol>,
) {
    let Some(list) = named_children(struct_ty).into_iter().next() else {
        return;
    };
    for field in named_children(list) {
        let ty = field
            .child_by_field_name("type")
            .map(|t| clean(t, src))
            .unwrap_or_default();
        let mut cursor = field.walk();
        for name in field.children_by_field_name("name", &mut cursor) {
            let n = text(name, src);
            if wanted(n, scope) {
                let sym = PublicSymbol::new(
                    format!("{owner}.{n}"),
                    "field",
                    format!("{owner}.{n} {ty}"),
                    line_of(name),
                );
                out.push(sym.member_of(owner, None));
            }
        }
    }
}

fn interface_methods(
    owner: &str,
    iface: Node,
    src: &str,
    scope: Scope,
    out: &mut Vec<PublicSymbol>,
) {
    for member in named_children(iface) {
        if !matches!(member.kind(), "method_elem" | "method_spec") {
            continue;
        }
        let Some(name) = member.child_by_field_name("name").map(|n| text(n, src)) else {
            continue;
        };
        if !wanted(name, scope) {
            continue;
        }
        let params = params_of(member, "parameters", src);
        let ret = result_of(member, src);
        let sig = format!("{owner}.{}", clean(member, src));
        let sym = PublicSymbol::new(
            format!("{owner}.{name}"),
            "interface method",
            sig,
            line_of(member),
        )
        .callable(params, ret)
        .member_of(owner, Some(ChangeKind::Breaking));
        out.push(sym);
    }
}
