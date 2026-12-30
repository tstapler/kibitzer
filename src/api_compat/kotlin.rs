//! Kotlin public API: declarations with no visibility modifier or `public` (the default), at the
//! top level and inside public classes, objects and companions. `private`, `internal` and
//! `protected` are non-public, so narrowing a member to any of them reports as removed.
//! Parameter names are part of the contract (named arguments). Modifier-only changes such as
//! `open`, `abstract` or `suspend`, and property setter visibility, are not classified.

use tree_sitter::Node;

use super::{
    ChangeKind, Param, PublicSymbol, Scope, canonical_generics, clean, clean_between, line_of,
    modifiers_node, name_of, named_children, text,
};

const TYPE_NODES: [&str; 4] = [
    "user_type",
    "nullable_type",
    "function_type",
    "parenthesized_type",
];

pub(super) fn extract(root: Node, src: &str, scope: Scope) -> Vec<PublicSymbol> {
    let mut walk = Walk {
        src,
        scope,
        out: Vec::new(),
    };
    for node in named_children(root) {
        walk.declaration(node, None);
    }
    walk.out
}

/// The class-like declaration whose body is being read.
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

/// Keyword modifiers without annotations, which are not API shape, and without `public`,
/// which is the default: spelling it out is not a change.
fn keywords<'a>(node: Node, src: &'a str) -> Vec<&'a str> {
    modifiers_node(node)
        .map(|m| {
            named_children(m)
                .into_iter()
                .filter(|c| !c.kind().contains("annotation"))
                .map(|c| text(c, src))
                .filter(|k| *k != "public")
                .collect()
        })
        .unwrap_or_default()
}

fn has(node: Node, src: &str, keyword: &str) -> bool {
    keywords(node, src).contains(&keyword)
}

fn child_of_kind<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
    named_children(node).into_iter().find(|c| c.kind() == kind)
}

/// The source from the end of the modifiers up to `stop`.
fn declaration(node: Node, src: &str, stop: usize) -> String {
    let start = modifiers_node(node).map_or(node.start_byte(), |m| m.end_byte());
    clean_between(node, start, stop, src)
}

/// A symbol whose display signature keeps the keyword modifiers but whose comparison text does
/// not: `open`, `abstract` or `suspend` changes are not classified (see the module docs).
fn symbol(node: Node, src: &str, key: String, kind: &'static str, rest: &str) -> PublicSymbol {
    let rest = rest.trim_end_matches([';', '{', '=', ':', ' ']);
    let mut parts = keywords(node, src);
    parts.push(rest);
    parts.retain(|p| !p.is_empty());
    PublicSymbol::new(key, kind, parts.join(" "), line_of(node)).bare(rest.to_string())
}

fn body_of(node: Node) -> Option<Node> {
    named_children(node)
        .into_iter()
        .find(|c| matches!(c.kind(), "class_body" | "enum_class_body"))
}

/// Body members; the grammar wraps some well-formed one-line bodies (`{ fun f() {} }`) in an
/// ERROR node whose children are still the declarations.
fn members(body: Node) -> Vec<Node> {
    let mut out = Vec::new();
    for child in named_children(body) {
        if child.kind() == "ERROR" {
            out.extend(members(child));
        } else {
            out.push(child);
        }
    }
    out
}

fn qualified(owner: Option<Owner>, name: &str) -> String {
    owner.map_or_else(|| name.to_string(), |o| format!("{}.{name}", o.key))
}

/// A callable's parameters: names count (named arguments); defaults and `vararg` make one
/// optional. The flat grammar puts the modifiers before and `= default` after the parameter
/// node; annotations among the modifiers are not API shape.
fn parameters(list: Node, src: &str, generics: &[String]) -> Vec<Param> {
    let mut params: Vec<Param> = Vec::new();
    let mut prefix: Vec<&str> = Vec::new();
    let mut cursor = list.walk();
    for child in list.children(&mut cursor) {
        match child.kind() {
            "parameter_modifiers" => {
                prefix = named_children(child)
                    .into_iter()
                    .filter(|c| !c.kind().contains("annotation"))
                    .map(|c| text(c, src))
                    .collect();
            }
            "parameter" => {
                let vararg = prefix.contains(&"vararg");
                let body = canonical_generics(&clean(child, src), generics);
                let text = if prefix.is_empty() {
                    body
                } else {
                    format!("{} {body}", prefix.join(" "))
                };
                params.push(Param {
                    text,
                    optional: vararg,
                });
                prefix.clear();
            }
            "=" => mark_default(&mut params),
            _ => {}
        }
    }
    params
}

/// Names declared in a callable's own `<T, U>` list.
fn type_parameter_names(node: Node, src: &str) -> Vec<String> {
    child_of_kind(node, "type_parameters")
        .map(|list| {
            named_children(list)
                .into_iter()
                .filter_map(|p| child_of_kind(p, "identifier"))
                .map(|n| text(n, src).to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn mark_default(params: &mut [Param]) {
    if let Some(last) = params.last_mut() {
        last.optional = true;
    }
}

/// `name: Type` of a primary-constructor parameter, without `val`/`var` or the default value.
fn class_parameter(p: Node, src: &str) -> Option<Param> {
    let ident = child_of_kind(p, "identifier")?;
    let default = {
        let mut cursor = p.walk();
        p.children(&mut cursor).find(|c| c.kind() == "=")
    };
    let end = default.map_or(p.end_byte(), |d| d.start_byte());
    Some(Param {
        text: clean_between(p, ident.start_byte(), end, src),
        optional: default.is_some(),
    })
}

fn in_enum(node: Node, src: &str) -> bool {
    let mut up = node.parent();
    while let Some(n) = up {
        if n.kind() == "class_declaration" {
            return has(n, src, "enum");
        }
        up = n.parent();
    }
    false
}

fn has_secondary_constructor(class: Node) -> bool {
    body_of(class).is_some_and(|b| {
        members(b)
            .iter()
            .any(|m| m.kind() == "secondary_constructor")
    })
}

fn param_texts(params: &[Param]) -> String {
    // The default's value is dropped but its presence is kept: it makes the parameter optional.
    let texts: Vec<String> = params
        .iter()
        .map(|p| format!("{}{}", p.text, if p.optional { " =" } else { "" }))
        .collect();
    texts.join(", ")
}

/// The declaration text with default values dropped, for comparing overloads that share a key:
/// changing a default is not a signature change.
fn without_defaults(node: Node, list: Node, params: &[Param], stop: usize, src: &str) -> String {
    let start = modifiers_node(node).map_or(node.start_byte(), |m| m.end_byte());
    let head = clean_between(node, start, list.start_byte(), src);
    let tail = clean_between(node, list.end_byte(), stop, src);
    let text = format!("{head}({}) {tail}", param_texts(params));
    super::normalize(text.trim_end_matches([';', '{', '=', ':', ' ']))
}

impl Walk<'_> {
    fn visible(&self, node: Node) -> bool {
        if self.scope == Scope::All {
            return true;
        }
        let hidden = ["private", "internal", "protected"];
        !keywords(node, self.src).iter().any(|k| hidden.contains(k))
    }

    fn declaration(&mut self, node: Node, owner: Option<Owner>) {
        match node.kind() {
            "class_declaration" | "object_declaration" | "companion_object" => {
                self.class_like(node, owner)
            }
            // An override only repeats a member its supertype already provides.
            "function_declaration" | "property_declaration" if has(node, self.src, "override") => {}
            "function_declaration" if self.visible(node) => self.function(node, owner),
            "property_declaration" if self.visible(node) => self.property(node, owner),
            "type_alias" if self.visible(node) => self.type_alias(node, owner),
            "secondary_constructor" if self.visible(node) => self.secondary(node, owner),
            // A one-line `var x = 1; private set` is mis-parsed as an enum entry `set`.
            "enum_entry" if in_enum(node, self.src) => self.enum_entry(node, owner),
            _ => {}
        }
    }

    fn class_like(&mut self, node: Node, owner: Option<Owner>) {
        let src = self.src;
        if !self.visible(node) {
            return;
        }
        let companion = node.kind() == "companion_object";
        let name = match name_of(node, src) {
            Some(n) => n,
            None if companion => "Companion",
            None => return,
        };
        let key = qualified(owner, name);
        let interface = {
            let mut cursor = node.walk();
            node.children(&mut cursor).any(|c| c.kind() == "interface")
        };
        let label = match node.kind() {
            "object_declaration" => "object",
            "companion_object" => "companion object",
            _ if interface => "interface",
            _ if has(node, src, "enum") => "enum",
            _ => "class",
        };
        let header = self.class_header(node);
        let mut sym = symbol(node, src, key.clone(), label, &header);
        if let Some(o) = owner {
            sym = sym.member_of(o.key, None);
        }
        self.out.push(sym);
        let this = Owner {
            key: &key,
            interface,
        };
        if let Some(ctor) = child_of_kind(node, "primary_constructor") {
            self.primary_constructor(ctor, this);
        } else if label == "class" && !has_secondary_constructor(node) && !has(node, src, "sealed")
        {
            let key = format!("{}.<init>", this.key);
            let sym = PublicSymbol::new(key, "constructor", "()".into(), line_of(node));
            self.out.push(
                sym.bare("()".into())
                    .callable(Vec::new(), None)
                    .member_of(this.key, None),
            );
        }
        if let Some(body) = body_of(node) {
            for member in members(body) {
                self.declaration(member, Some(this));
            }
        }
    }

    /// Everything before the body except the primary constructor, which has its own symbol.
    fn class_header(&self, node: Node) -> String {
        let src = self.src;
        let start = modifiers_node(node).map_or(node.start_byte(), |m| m.end_byte());
        let stop = body_of(node).map_or(node.end_byte(), |b| b.start_byte());
        let text = match child_of_kind(node, "primary_constructor") {
            Some(c) => format!(
                "{} {}",
                clean_between(node, start, c.start_byte(), src),
                clean_between(node, c.end_byte(), stop, src)
            ),
            None => clean_between(node, start, stop, src),
        };
        super::normalize(&text)
    }

    fn primary_constructor(&mut self, ctor: Node, owner: Owner) {
        let src = self.src;
        let Some(list) = child_of_kind(ctor, "class_parameters") else {
            return;
        };
        let params: Vec<Node> = named_children(list)
            .into_iter()
            .filter(|p| p.kind() == "class_parameter")
            .collect();
        if self.visible(ctor) {
            let shape: Vec<Param> = params
                .iter()
                .filter_map(|p| class_parameter(*p, src))
                .collect();
            let rest = declaration(ctor, src, ctor.end_byte());
            let key = format!("{}.<init>", owner.key);
            let compared = format!("({})", param_texts(&shape));
            let mut sym = symbol(ctor, src, key, "constructor", &rest).callable(shape, None);
            sym.bare = Some(compared);
            self.out.push(sym.member_of(owner.key, None));
        }
        for p in params {
            self.constructor_property(p, owner);
        }
    }

    /// `val`/`var` constructor parameters are properties of the class.
    fn constructor_property(&mut self, p: Node, owner: Owner) {
        let src = self.src;
        let mut cursor = p.walk();
        let binding = p
            .children(&mut cursor)
            .find(|c| matches!(c.kind(), "val" | "var"));
        let (Some(binding), Some(ident)) = (binding, child_of_kind(p, "identifier")) else {
            return;
        };
        if !self.visible(p) {
            return;
        }
        let end = {
            let mut cursor = p.walk();
            let default = p.children(&mut cursor).find(|c| c.kind() == "=");
            default.map_or(p.end_byte(), |d| d.start_byte())
        };
        let shape = clean_between(p, ident.start_byte(), end, src);
        let key = format!("{}.{}", owner.key, text(ident, src));
        let rest = format!("{} {shape}", binding.kind());
        let sym = symbol(p, src, key, "property", &rest);
        self.out.push(sym.member_of(owner.key, None));
    }

    fn secondary(&mut self, node: Node, owner: Option<Owner>) {
        let (Some(owner), Some(list)) = (owner, child_of_kind(node, "function_value_parameters"))
        else {
            return;
        };
        let stop = child_of_kind(node, "function_body")
            .map(|b| b.start_byte())
            .or_else(|| child_of_kind(node, "constructor_delegation_call").map(|d| d.start_byte()))
            .unwrap_or(node.end_byte());
        let rest = declaration(node, self.src, stop);
        let key = format!("{}.<init>", owner.key);
        let params = parameters(list, self.src, &[]);
        let compared = without_defaults(node, list, &params, stop, self.src);
        let mut sym = symbol(node, self.src, key, "constructor", &rest).callable(params, None);
        sym.bare = Some(compared);
        self.out.push(sym.member_of(owner.key, None));
    }

    fn function(&mut self, node: Node, owner: Option<Owner>) {
        let src = self.src;
        let (Some(name), Some(list)) = (
            name_of(node, src),
            child_of_kind(node, "function_value_parameters"),
        ) else {
            return;
        };
        let body = child_of_kind(node, "function_body");
        let stop = body.map_or(node.end_byte(), |b| b.start_byte());
        let declared = named_children(node)
            .into_iter()
            .skip_while(|c| c.id() != list.id())
            .skip(1)
            .find(|c| !matches!(c.kind(), "function_body" | "type_constraints"));
        let generics = type_parameter_names(node, src);
        let canon = |t: String| canonical_generics(&t, &generics);
        let block = body.is_none_or(|b| child_of_kind(b, "block").is_some());
        let (ret, lenient) = match declared {
            Some(t) => (Some(canon(clean(t, src))), false),
            None if block => (Some("Unit".to_string()), false),
            None => (None, true),
        };
        let receiver = node
            .child_by_field_name("name")
            .and_then(|n| n.prev_named_sibling())
            .filter(|r| TYPE_NODES.contains(&r.kind()))
            .map(|r| canon(clean(r, src)));
        let base = match receiver {
            Some(r) => format!("{r}.{name}"),
            None => name.to_string(),
        };
        let key = qualified(owner, &base);
        let kind = if owner.is_some() {
            "method"
        } else {
            "function"
        };
        let rest = declaration(node, src, stop);
        let params = parameters(list, src, &generics);
        let compared = canon(without_defaults(node, list, &params, stop, src));
        let mut sym = symbol(node, src, key, kind, &rest).callable(params, ret);
        sym.bare = Some(compared);
        if lenient {
            sym = sym.infer_ret();
        }
        match owner {
            Some(o) => {
                let is_abstract = if o.interface {
                    body.is_none()
                } else {
                    has(node, src, "abstract")
                };
                // A new abstract member breaks every implementer; a concrete one breaks nobody.
                let on_add = is_abstract.then_some(ChangeKind::Breaking);
                self.out.push(sym.member_of(o.key, on_add));
            }
            None => self.out.push(sym),
        }
    }

    fn property(&mut self, node: Node, owner: Option<Owner>) {
        let src = self.src;
        let Some(variable) = child_of_kind(node, "variable_declaration") else {
            return;
        };
        let Some(ident) = child_of_kind(variable, "identifier") else {
            return;
        };
        let name = text(ident, src);
        let receiver = variable
            .prev_named_sibling()
            .filter(|r| TYPE_NODES.contains(&r.kind()))
            .map(|r| clean(r, src));
        let base = receiver.map_or_else(|| name.to_string(), |r| format!("{r}.{name}"));
        let stop = variable.end_byte();
        let kind = if has(node, src, "const") {
            "constant"
        } else {
            "property"
        };
        let rest = declaration(node, src, stop);
        let mut sym = symbol(node, src, qualified(owner, &base), kind, &rest);
        let start = modifiers_node(node).map_or(node.start_byte(), |m| m.end_byte());
        sym = sym.untyped(clean_between(node, start, ident.end_byte(), src));
        sym.ret = named_children(variable)
            .into_iter()
            .skip_while(|c| c.id() != ident.id())
            .skip(1)
            .find(|c| TYPE_NODES.contains(&c.kind()))
            .map(|t| clean(t, src));
        let abstract_member = has(node, src, "abstract")
            || owner.is_some_and(|o| o.interface && variable.next_named_sibling().is_none());
        match owner {
            Some(o) => self
                .out
                .push(sym.member_of(o.key, abstract_member.then_some(ChangeKind::Breaking))),
            None => self.out.push(sym),
        }
    }

    fn type_alias(&mut self, node: Node, owner: Option<Owner>) {
        let src = self.src;
        let Some(name) = node.child_by_field_name("type").map(|n| text(n, src)) else {
            return;
        };
        let rest = declaration(node, src, node.end_byte());
        let sym = symbol(node, src, qualified(owner, name), "type alias", &rest);
        self.out.push(sym);
    }

    fn enum_entry(&mut self, node: Node, owner: Option<Owner>) {
        let (Some(owner), Some(name)) = (owner, child_of_kind(node, "identifier")) else {
            return;
        };
        let name = text(name, self.src);
        let sym = PublicSymbol::new(
            format!("{}.{name}", owner.key),
            "constant",
            name.to_string(),
            line_of(node),
        );
        self.out
            .push(sym.member_of(owner.key, Some(ChangeKind::Additive)));
    }
}
