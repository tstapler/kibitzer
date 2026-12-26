//! JavaScript / TypeScript public API: ES-module `export` declarations, `export { a as b }`
//! lists, `export default`, and the public members of exported classes and interfaces.
//! CommonJS `module.exports` and dynamic exports are not analysed (docs/api-compat-check.md).

use std::collections::HashMap;

use tree_sitter::Node;

use super::{
    ChangeKind, Param, PublicSymbol, Scope, clean, header, line_of, named_children, normalize, text,
};

pub(super) fn extract(root: Node, src: &str, ts: bool, scope: Scope) -> Vec<PublicSymbol> {
    let mut out = Vec::new();
    let mut locals: HashMap<String, Node> = HashMap::new();
    for node in named_children(root) {
        if node.kind() != "export_statement" {
            collect_local(node, src, &mut locals);
        }
    }
    for node in named_children(root) {
        if node.kind() == "export_statement" {
            export_statement(node, src, ts, scope, &locals, &mut out);
        }
    }
    if scope == Scope::All {
        out.extend(unexported(root, src, ts));
    }
    out
}

/// Top-level declarations outside any `export`, as they read without the keyword.
fn unexported(root: Node, src: &str, ts: bool) -> Vec<PublicSymbol> {
    let mut out = Vec::new();
    for node in named_children(root) {
        if node.kind() != "export_statement" {
            declaration(node, src, ts, Scope::All, None, None, &mut out);
        }
    }
    for sym in &mut out {
        if sym.parent.is_none() {
            sym.signature = sym.signature.replace("export ", "");
        }
    }
    out
}

/// Whether the file exports through CommonJS or `export =`, which `extract` cannot read.
/// Comments, strings and a property named `exports` do not count.
pub(super) fn has_commonjs_exports(root: Node, src: &str) -> bool {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let found = match node.kind() {
            "identifier" => text(node, src) == "exports",
            "member_expression" => {
                let part = |f| node.child_by_field_name(f).map(|n| text(n, src));
                part("object") == Some("module") && part("property") == Some("exports")
            }
            "export_statement" => {
                let mut c = node.walk();
                node.children(&mut c).any(|k| k.kind() == "=")
            }
            _ => false,
        };
        if found {
            return true;
        }
        let mut c = node.walk();
        stack.extend(node.children(&mut c));
    }
    false
}

/// Public members of a declaration exported by `export default <name>`. `extract` emits only the
/// `default` binding for it, so promotion matching needs these to know they were already public.
pub(super) fn default_export_members(root: Node, src: &str, ts: bool) -> Vec<PublicSymbol> {
    let mut locals: HashMap<String, Node> = HashMap::new();
    for node in named_children(root) {
        collect_local(node, src, &mut locals);
    }
    let mut out = Vec::new();
    for node in named_children(root) {
        if node.kind() != "export_statement" {
            continue;
        }
        let Some(value) = node.child_by_field_name("value") else {
            continue;
        };
        if let Some(decl) = locals.get(text(value, src)) {
            let name = Some(text(value, src));
            declaration(
                *decl,
                src,
                ts,
                Scope::Public,
                name,
                Some("default"),
                &mut out,
            );
        }
    }
    out.retain(|s| s.parent.is_some());
    out
}

fn collect_local<'a>(node: Node<'a>, src: &str, locals: &mut HashMap<String, Node<'a>>) {
    if matches!(node.kind(), "lexical_declaration" | "variable_declaration") {
        for d in named_children(node) {
            if let Some(n) = d.child_by_field_name("name") {
                locals.insert(text(n, src).to_string(), node);
            }
        }
    } else if let Some(n) = node.child_by_field_name("name") {
        locals.insert(text(n, src).to_string(), node);
    }
}

fn export_statement(
    node: Node,
    src: &str,
    ts: bool,
    scope: Scope,
    locals: &HashMap<String, Node>,
    out: &mut Vec<PublicSymbol>,
) {
    let is_default = {
        let mut c = node.walk();
        node.children(&mut c).any(|k| k.kind() == "default")
    };
    if let Some(decl) = node.child_by_field_name("declaration") {
        let rename = is_default.then_some("default");
        let from = out.len();
        declaration(decl, src, ts, scope, None, rename, out);
        if is_default {
            let own = decl.child_by_field_name("name").map(|n| text(n, src));
            set_local(&mut out[from..], own);
        }
        return;
    }
    if is_default && let Some(value) = node.child_by_field_name("value") {
        let mut sym = default_value(value, src, line_of(node));
        if value.kind() == "identifier" {
            sym.local = Some(text(value, src).to_string());
        }
        out.push(sym);
        return;
    }
    let source = node.child_by_field_name("source").map(|s| text(s, src));
    for child in named_children(node) {
        match child.kind() {
            "export_clause" => export_clause(child, src, ts, scope, source, locals, out),
            "namespace_export" | "*" => {
                let sig = clean(node, src);
                out.push(PublicSymbol::new(
                    format!("*:{}", source.unwrap_or("")),
                    "re-export",
                    sig,
                    line_of(node),
                ));
            }
            _ => {}
        }
    }
    if node.child(1).is_some_and(|c| c.kind() == "*") {
        let sig = clean(node, src);
        out.push(PublicSymbol::new(
            format!("*:{}", source.unwrap_or("")),
            "re-export",
            sig,
            line_of(node),
        ));
    }
}

fn default_value(value: Node, src: &str, line: usize) -> PublicSymbol {
    let sig = match value.kind() {
        "arrow_function" | "function_expression" | "function" | "class" => {
            format!("export default {}", header(value, src, "body"))
        }
        "identifier" => format!("export default {}", text(value, src)),
        other => format!("export default <{other}>"),
    };
    let mut sym = PublicSymbol::new("default".into(), "default export", sig, line);
    if matches!(
        value.kind(),
        "arrow_function" | "function_expression" | "function"
    ) {
        sym = sym
            .callable(params_of(value, src), return_type(value, src))
            .lenient_ret();
    }
    sym
}

fn export_clause(
    clause: Node,
    src: &str,
    ts: bool,
    scope: Scope,
    source: Option<&str>,
    locals: &HashMap<String, Node>,
    out: &mut Vec<PublicSymbol>,
) {
    for spec in named_children(clause) {
        let Some(name) = spec.child_by_field_name("name").map(|n| text(n, src)) else {
            continue;
        };
        let exported = spec
            .child_by_field_name("alias")
            .map_or(name, |a| text(a, src));
        let local = if source.is_none() {
            locals.get(name)
        } else {
            None
        };
        match local {
            Some(decl) => {
                let from = out.len();
                declaration(*decl, src, ts, scope, Some(name), Some(exported), out);
                if exported != name {
                    set_local(&mut out[from..], Some(name));
                }
            }
            None => {
                let from = source.map(|s| format!(" from {s}")).unwrap_or_default();
                let sig = format!("export {{ {} }}{from}", clean(spec, src));
                out.push(PublicSymbol::new(
                    exported.to_string(),
                    "re-export",
                    sig,
                    line_of(spec),
                ));
            }
        }
    }
}

fn params_of(node: Node, src: &str) -> Vec<Param> {
    if let Some(list) = node.child_by_field_name("parameters") {
        return named_children(list)
            .into_iter()
            .filter(|p| text(*p, src) != "this" && !text(*p, src).starts_with("this:"))
            .map(|p| {
                let t = param_text(p, src);
                let optional = matches!(
                    p.kind(),
                    "optional_parameter" | "assignment_pattern" | "rest_pattern"
                ) || p.child_by_field_name("value").is_some()
                    || t.starts_with("...");
                Param { text: t, optional }
            })
            .collect();
    }
    node.child_by_field_name("parameter")
        .map(|p| {
            vec![Param {
                text: normalize(text(p, src)),
                optional: false,
            }]
        })
        .unwrap_or_default()
}

/// A destructured parameter's public shape is its type annotation; the bound names are local.
fn param_text(p: Node, src: &str) -> String {
    let pattern = p.child_by_field_name("pattern").unwrap_or(p);
    let destructured = matches!(pattern.kind(), "object_pattern" | "array_pattern");
    if !destructured {
        return clean(p, src);
    }
    let ty = p.child_by_field_name("type").map(|t| clean(t, src));
    format!("{{…}}{}", ty.unwrap_or_default())
}

fn return_type(node: Node, src: &str) -> Option<String> {
    node.child_by_field_name("return_type")
        .map(|r| clean(r, src))
}

/// Records the local binding on the top-level symbols of a renaming export.
fn set_local(symbols: &mut [PublicSymbol], local: Option<&str>) {
    for sym in symbols.iter_mut().filter(|s| s.parent.is_none()) {
        sym.local = local.map(str::to_string);
    }
}

/// Builds the symbols of one declaration node. `pick` selects one declarator of a `const`/`let`
/// by local name; `export_as` overrides the exported name.
fn declaration(
    decl: Node,
    src: &str,
    ts: bool,
    scope: Scope,
    pick: Option<&str>,
    export_as: Option<&str>,
    out: &mut Vec<PublicSymbol>,
) {
    let own_name = decl.child_by_field_name("name").map(|n| text(n, src));
    let key = export_as.or(own_name).unwrap_or("default").to_string();
    match decl.kind() {
        "function_declaration" | "generator_function_declaration" | "function_signature" => {
            let params = params_of(decl, src);
            let ret = return_type(decl, src);
            let sig = format!("export {}", header(decl, src, "body"));
            if let Some(existing) = out
                .iter_mut()
                .find(|s| s.key == key && s.kind == "function")
            {
                existing.signature = format!("{} | {sig}", existing.signature);
                existing.params = None;
                return;
            }
            out.push(
                PublicSymbol::new(key, "function", sig, line_of(decl))
                    .callable(params, ret)
                    .lenient_ret(),
            );
        }
        "class_declaration" | "abstract_class_declaration" | "class" => {
            let sig = format!("export {}", header(decl, src, "body"));
            out.push(PublicSymbol::new(key.clone(), "class", sig, line_of(decl)));
            if let Some(body) = decl.child_by_field_name("body") {
                class_members(body, src, ts, scope, &key, out);
            }
        }
        "lexical_declaration" | "variable_declaration" => {
            for d in named_children(decl) {
                if d.kind() == "variable_declarator"
                    && pick.is_none_or(|want| {
                        d.child_by_field_name("name")
                            .is_some_and(|n| text(n, src) == want)
                    })
                {
                    variable(d, src, export_as, out);
                }
            }
        }
        "interface_declaration" if ts => {
            let sig = format!("export {}", header(decl, src, "body"));
            out.push(PublicSymbol::new(
                key.clone(),
                "interface",
                sig,
                line_of(decl),
            ));
            if let Some(body) = decl.child_by_field_name("body") {
                interface_members(body, src, &key, out);
            }
        }
        "type_alias_declaration" if ts => {
            let sig = format!("export {}", clean(decl, src));
            out.push(PublicSymbol::new(
                key,
                "type alias",
                sig.trim_end_matches(';').to_string(),
                line_of(decl),
            ));
        }
        "enum_declaration" if ts => {
            let sig = format!("export {}", header(decl, src, "body"));
            out.push(PublicSymbol::new(key.clone(), "enum", sig, line_of(decl)));
            if let Some(body) = decl.child_by_field_name("body") {
                for m in named_children(body) {
                    let mname = m.child_by_field_name("name").unwrap_or(m);
                    let msig = clean(m, src);
                    let sym = PublicSymbol::new(
                        format!("{key}.{}", text(mname, src)),
                        "enum member",
                        msig,
                        line_of(m),
                    );
                    out.push(sym.member_of(&key, None));
                }
            }
        }
        _ => {}
    }
}

fn variable(d: Node, src: &str, export_as: Option<&str>, out: &mut Vec<PublicSymbol>) {
    let Some(name_node) = d.child_by_field_name("name") else {
        return;
    };
    if name_node.kind() == "object_pattern" {
        for prop in named_children(name_node) {
            let bound = prop.child_by_field_name("value").unwrap_or(prop);
            let n = text(bound, src);
            if bound.kind().contains("identifier") {
                out.push(PublicSymbol::new(
                    n.to_string(),
                    "constant",
                    format!("export const {n}"),
                    line_of(prop),
                ));
            }
        }
        return;
    }
    let name = text(name_node, src);
    let key = export_as.unwrap_or(name).to_string();
    let ty = d
        .child_by_field_name("type")
        .map(|t| clean(t, src))
        .unwrap_or_default();
    let value = d.child_by_field_name("value");
    let callable = value.filter(|v| {
        matches!(
            v.kind(),
            "arrow_function" | "function_expression" | "function"
        )
    });
    match callable {
        Some(f) => {
            let params_txt = f
                .child_by_field_name("parameters")
                .or_else(|| f.child_by_field_name("parameter"))
                .map(|p| clean(p, src))
                .unwrap_or_default();
            let ret = return_type(f, src);
            let ret_txt = ret.clone().unwrap_or_default();
            let sig = format!("export const {name}{ty} = {params_txt}{ret_txt}");
            out.push(
                PublicSymbol::new(key, "function", sig, line_of(d))
                    .callable(params_of(f, src), ret)
                    .lenient_ret(),
            );
        }
        None => {
            let sig = format!("export const {name}{ty}");
            out.push(PublicSymbol::new(key, "constant", sig, line_of(d)));
        }
    }
}

fn is_private_member(member: Node, src: &str, ts: bool, name: &str) -> bool {
    if name.starts_with('#') || (!ts && name.starts_with('_')) {
        return true;
    }
    named_children(member).iter().any(|c| {
        c.kind() == "accessibility_modifier" && matches!(text(*c, src), "private" | "protected")
    })
}

fn class_members(
    body: Node,
    src: &str,
    ts: bool,
    scope: Scope,
    owner: &str,
    out: &mut Vec<PublicSymbol>,
) {
    for member in named_children(body) {
        let Some(name) = member
            .child_by_field_name("name")
            .or_else(|| member.child_by_field_name("property"))
        else {
            continue;
        };
        let name = text(name, src);
        if scope == Scope::Public && is_private_member(member, src, ts, name) {
            continue;
        }
        let mut cursor = member.walk();
        if member.children(&mut cursor).any(|c| c.kind() == "set") {
            continue; // setter shares the getter's key
        }
        let mut cursor = member.walk();
        let is_static = member.children(&mut cursor).any(|c| c.kind() == "static");
        let key = format!("{owner}.{}{name}", if is_static { "static " } else { "" });
        match member.kind() {
            "method_definition" | "method_signature" | "abstract_method_signature" => {
                let sig = header(member, src, "body");
                let sym = PublicSymbol::new(key, "method", sig, line_of(member))
                    .callable(params_of(member, src), return_type(member, src))
                    .lenient_ret()
                    .member_of(owner, None);
                out.push(sym);
            }
            "public_field_definition" | "field_definition" => {
                let sig = header(member, src, "value");
                out.push(
                    PublicSymbol::new(key, "property", sig, line_of(member)).member_of(owner, None),
                );
            }
            _ => {}
        }
    }
}

fn interface_members(body: Node, src: &str, owner: &str, out: &mut Vec<PublicSymbol>) {
    for member in named_children(body) {
        let Some(name) = member.child_by_field_name("name") else {
            continue;
        };
        let sig = clean(member, src).trim_end_matches([';', ',']).to_string();
        let optional = sig.contains("?:") || sig.contains("?(");
        let on_add = (!optional).then_some(ChangeKind::Additive);
        let key = format!("{owner}.{}", text(name, src));
        let mut sym = PublicSymbol::new(key, "interface member", sig, line_of(member));
        if member.kind() == "method_signature" {
            sym = sym
                .callable(params_of(member, src), return_type(member, src))
                .lenient_ret();
        }
        out.push(sym.member_of(owner, on_add));
    }
}
