//! Rust call sites, function-value uses and the pure-delegation shape that
//! `single-call-site-delegation-rust` needs (`docs/single-call-site-delegation-false-positives.md`).
//! Syntactic and conservative: a call the extractor cannot attribute (a `use .. as` alias is
//! treated as a value use) only ever hides a finding, never creates one.

use std::collections::HashSet;

use tree_sitter::Node;

use crate::node_kind::RustKind;

fn text<'a>(node: Node, source: &'a str) -> &'a str {
    &source[node.start_byte()..node.end_byte()]
}

fn starts_upper(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

/// The type segment of a call path's qualifier: `S` for `S`, `a::S`, `<S>` and `<S as Trait>`
/// (a `<..>` qualifier is not a plain path, so the `::` split alone would see `<S>`).
fn qualifier_type(path: &str) -> String {
    let inner = path
        .strip_prefix('<')
        .and_then(|p| p.strip_suffix('>'))
        .unwrap_or(path);
    let ty = inner.split(" as ").next().unwrap_or(inner);
    let ty = strip_generic_args(ty);
    ty.rsplit("::")
        .map(str::trim)
        .find(|seg| !seg.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// `path` with every balanced every balanced `<..>` group (`W::<u8>` -> `W::`, `a::S<T>::` -> `a::S::`).
fn strip_generic_args(path: &str) -> std::borrow::Cow<'_, str> {
    if !path.contains('<') {
        return path.into();
    }
    let mut depth = 0usize;
    path.chars()
        .filter(|c| match c {
            '<' => {
                depth += 1;
                false
            }
            '>' => {
                depth = depth.saturating_sub(1);
                false
            }
            _ => depth == 0,
        })
        .collect::<String>()
        .into()
}

const EXTERNAL_ROOTS: &[&str] = &[
    "std", "core", "alloc", "str", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32",
    "i64", "i128", "isize", "f32", "f64", "bool", "char",
];

/// `Type.method` for `Type::method`/`Self::method` and a bare `name` for `module::name`, so the
/// shared resolver (which splits on `.`) looks a type-qualified call up among methods first.
fn scoped_callee(path: Node, name: &str, source: &str) -> Option<String> {
    let path_text = text(path, source);
    let root = path_text.split("::").next().unwrap_or_default().trim();
    // `str::parse` / `std::mem::swap` name std items, never a same-named local free fn.
    if EXTERNAL_ROOTS.contains(&root) {
        return None;
    }
    let qualifier = qualifier_type(text(path, source));
    if starts_upper(&qualifier) {
        Some(format!("{qualifier}.{name}"))
    } else {
        Some(name.to_string())
    }
}

/// The called path or field expression, looking through a turbofish (`f::<T>(x)`).
fn callee_function(call: Node) -> Option<Node> {
    let function = call.child_by_field_name("function")?;
    if RustKind::of(function) == RustKind::GenericFunction {
        function.child_by_field_name("function")
    } else {
        Some(function)
    }
}

/// A call target's text in the resolver's `recv.name` / `name` shape. `None` for a tuple-struct or
/// enum-variant constructor (`Some(x)`, `Foo(x)`) and for a callee that is not a plain path.
pub(crate) fn callee_text(call: Node, source: &str) -> Option<String> {
    let function = callee_function(call)?;
    match RustKind::of(function) {
        RustKind::Identifier => {
            let name = text(function, source);
            (!starts_upper(name)).then(|| name.to_string())
        }
        RustKind::ScopedIdentifier => {
            let name = text(function.child_by_field_name("name")?, source);
            let path = function.child_by_field_name("path")?;
            if starts_upper(name) {
                return None;
            }
            scoped_callee(path, name, source)
        }
        RustKind::FieldExpression => {
            let name = text(function.child_by_field_name("field")?, source);
            let value = function.child_by_field_name("value")?;
            Some(format!("{}.{name}", receiver_text(value, source)))
        }
        _ => None,
    }
}

/// The receiver of a method call; anything that is not a plain `a.b.c` chain collapses to `_`
/// (the resolver only reads the last segment).
fn receiver_text(value: Node, source: &str) -> String {
    let plain = text(value, source)
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '.');
    if plain {
        text(value, source).to_string()
    } else {
        "_".to_string()
    }
}

/// `(callee text, line, byte column of the name)` for each `name(...)` or `.name(...)` found in
/// the token trees of the macro invocation or definition at `node`. A macro argument is not
/// parsed into expressions, so `println!("{}", thin(x))` has no `call_expression` for `thin`.
pub(crate) fn macro_call_sites(node: Node, source: &str) -> Vec<(String, usize, usize)> {
    let mut out = Vec::new();
    if matches!(
        RustKind::of(node),
        RustKind::MacroInvocation | RustKind::MacroDefinition
    ) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if RustKind::of(child) == RustKind::TokenTree {
                scan_tokens(child, source, &mut out);
            } else if let Some(body) = child.child_by_field_name("right") {
                // `macro_rules!` rules are `macro_rule` nodes whose expansion is the `right` tree.
                scan_tokens(body, source, &mut out);
            }
        }
    }
    out
}

fn scan_tokens(tree: Node, source: &str, out: &mut Vec<(String, usize, usize)>) {
    let kids: Vec<Node> = {
        let mut cursor = tree.walk();
        tree.children(&mut cursor).collect()
    };
    for (i, tok) in kids.iter().enumerate() {
        if RustKind::of(*tok) == RustKind::TokenTree {
            scan_tokens(*tok, source, out);
            continue;
        }
        let opens_call = kids.get(i + 1).is_some_and(|n| {
            RustKind::of(*n) == RustKind::TokenTree && text(*n, source).starts_with('(')
        });
        if RustKind::of(*tok) != RustKind::Identifier || !opens_call {
            continue;
        }
        let name = text(*tok, source);
        let prev = i.checked_sub(1).map(|p| text(kids[p], source));
        let callee = match prev {
            Some(".") => format!("_.{name}"),
            Some("::") => match macro_qualifier(&kids, i - 1, source) {
                Some(q) if starts_upper(q) => format!("{q}.{name}"),
                _ => name.to_string(),
            },
            _ => name.to_string(),
        };
        let pos = tok.start_position();
        out.push((callee, pos.row + 1, pos.column));
    }
}

/// The type token before the `::` at `kids[colons]`, looking through `<S>`, `<S as T>` and
/// `S::<T>` (a `>` there closes a generic group rather than naming the qualifier).
fn macro_qualifier<'a>(kids: &[Node], colons: usize, source: &'a str) -> Option<&'a str> {
    let tok = |i: usize| text(kids[i], source);
    let last = colons.checked_sub(1)?;
    if !tok(last).starts_with('>') {
        return Some(tok(last));
    }
    let mut depth = 0usize;
    for j in (0..=last).rev() {
        let t = tok(j);
        if t.chars().all(|c| c == '>') {
            depth += t.len();
        } else if t.chars().all(|c| c == '<') {
            depth = depth.saturating_sub(t.len());
            if depth == 0 {
                // `S::<T>::f` qualifies by what precedes `::<`; `<S>::f` by what follows `<`.
                return if j >= 2 && tok(j - 1) == "::" {
                    Some(tok(j - 2))
                } else {
                    kids.get(j + 1).map(|_| tok(j + 1))
                };
            }
        }
    }
    None
}

/// Attributes that leave a function an ordinary function; any other (`#[no_mangle]`, `#[test]`,
/// `#[tokio::main]`, `#[wasm_bindgen]`, `#[cfg(..)]` shims, ...) means something else calls it.
const BENIGN_ATTRIBUTES: &[&str] = &[
    "inline",
    "must_use",
    "allow",
    "expect",
    "doc",
    "deprecated",
    "cold",
    "track_caller",
];

fn has_only_benign_attributes(function: Node, source: &str) -> bool {
    let mut prev = function.prev_sibling();
    while let Some(node) = prev {
        match RustKind::of(node) {
            RustKind::AttributeItem => {
                let body = text(node, source)
                    .trim_start_matches("#[")
                    .trim_start_matches('!');
                let name: String = body
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == ':')
                    .collect();
                if !BENIGN_ATTRIBUTES.contains(&name.as_str()) {
                    return false;
                }
            }
            RustKind::LineComment | RustKind::BlockComment => {}
            _ => break,
        }
        prev = node.prev_sibling();
    }
    true
}

fn is_plain_private_fn(function: Node, source: &str) -> bool {
    let mut cursor = function.walk();
    let has_blocking_child = function.children(&mut cursor).any(|c| {
        matches!(
            RustKind::of(c),
            RustKind::VisibilityModifier | RustKind::TypeParameters
        ) || (RustKind::of(c) == RustKind::FunctionModifiers
            && ["unsafe", "extern", "async"]
                .iter()
                .any(|m| text(c, source).contains(m)))
    });
    // `impl Trait` params, and `#[smi]`-style parameter attributes that a macro reads.
    let macro_or_abstract_param = function
        .child_by_field_name("parameters")
        .is_some_and(|p| text(p, source).contains("impl ") || text(p, source).contains("#["));
    !has_blocking_child && !macro_or_abstract_param && !in_attributed_impl(function, source)
}

/// An attribute on the enclosing `impl` (`#[op2]`, `#[wasm_bindgen]`, `#[pymethods]`, ...) means
/// a macro registers its methods, so a lone in-repo caller says nothing about who else calls them.
fn in_attributed_impl(function: Node, source: &str) -> bool {
    let mut cur = function.parent();
    while let Some(node) = cur {
        if RustKind::of(node) == RustKind::ImplItem {
            return !has_only_benign_attributes(node, source);
        }
        cur = node.parent();
    }
    false
}

/// A method that forwards to a call on one of its own fields (`self.items.insert(k, v)`) is
/// encapsulation, the opposite concern of Inline Function (`remove-middle-man` territory).
fn forwards_to_own_field(function: Node, call: Node, source: &str) -> bool {
    let has_self = function
        .child_by_field_name("parameters")
        .is_some_and(|list| {
            let mut cursor = list.walk();
            list.named_children(&mut cursor)
                .any(|p| RustKind::of(p) == RustKind::SelfParameter)
        });
    has_self
        && callee_function(call)
            .filter(|f| RustKind::of(*f) == RustKind::FieldExpression)
            .and_then(|f| f.child_by_field_name("value"))
            .is_some_and(|v| text(v, source).starts_with("self."))
}

fn contains_closure(node: Node) -> bool {
    if RustKind::of(node) == RustKind::ClosureExpression {
        return true;
    }
    let mut cursor = node.walk();
    node.children(&mut cursor).any(contains_closure)
}

fn is_comment(node: Node) -> bool {
    matches!(
        RustKind::of(node),
        RustKind::LineComment | RustKind::BlockComment
    )
}

/// The single call a plain private fn forwards to (`f(x)`, `return f(x);` or `f(x);` as its only
/// statement) with nothing added: every argument and the method receiver must be a parameter,
/// `self` or a field of one (and at least one is passed when the fn has parameters), so a call that supplies a constant, builds a value or chains off
/// another call (`s.lines().next()`) is a transformation, not a forward. `None` for shapes this
/// check must not claim: generics, `impl Trait` parameters, `unsafe`/`extern`/`async` fns, any
/// visibility modifier, attributes that register the fn elsewhere, closures, `?`/`.await` tails
/// and constructors.
pub(crate) fn delegating_call<'t>(function: Node<'t>, source: &str) -> Option<Node<'t>> {
    if !is_plain_private_fn(function, source) || !has_only_benign_attributes(function, source) {
        return None;
    }
    if text(function.child_by_field_name("name")?, source) == "main" {
        return None;
    }
    let body = function.child_by_field_name("body")?;
    let mut cursor = body.walk();
    let stmts: Vec<Node> = body
        .named_children(&mut cursor)
        .filter(|n| !is_comment(*n))
        .collect();
    let [stmt] = stmts.as_slice() else {
        return None;
    };
    if contains_closure(*stmt) {
        return None;
    }
    let only_child = |n: Node<'t>| {
        let mut c = n.walk();
        let kids: Vec<Node<'t>> = n
            .named_children(&mut c)
            .filter(|k| !is_comment(*k))
            .collect();
        match kids.as_slice() {
            [one] => Some(*one),
            _ => None,
        }
    };
    let is_call = |n: &Node| RustKind::of(*n) == RustKind::CallExpression;
    let expr = match RustKind::of(*stmt) {
        RustKind::ExpressionStatement => only_child(*stmt)?,
        _ => *stmt,
    };
    let call = match RustKind::of(expr) {
        RustKind::ReturnExpression => only_child(expr)?,
        _ => expr,
    };
    let params = parameter_names(function, source);
    (is_call(&call)
        && callee_text(call, source).is_some()
        && forwards_only(call, &params, source)
        && (!has_parameters(function) || forwards_a_parameter(call, &params, source))
        && !forwards_to_own_field(function, call, source))
    .then_some(call)
}

fn has_parameters(function: Node) -> bool {
    function
        .child_by_field_name("parameters")
        .is_some_and(|list| list.named_child_count() > 0)
}

/// True when the call takes at least one argument or its receiver from the method's parameters.
/// A method that has parameters but passes none of them on (`fn h(&self) { T::ok() }`) builds a
/// value rather than forwarding, so inlining it would be wrong (dispatch handler stubs).
fn forwards_a_parameter(call: Node, params: &HashSet<String>, source: &str) -> bool {
    let receiver = callee_function(call)
        .filter(|f| RustKind::of(*f) == RustKind::FieldExpression)
        .and_then(|f| f.child_by_field_name("value"))
        .is_some_and(|v| is_param_path(v, params, source));
    receiver
        || call
            .child_by_field_name("arguments")
            .is_some_and(|args| args.named_child_count() > 0)
}

fn parameter_names(function: Node, source: &str) -> HashSet<String> {
    let mut names = HashSet::from(["self".to_string()]);
    if let Some(list) = function.child_by_field_name("parameters") {
        let mut cursor = list.walk();
        for param in list.named_children(&mut cursor) {
            if let Some(pattern) = param.child_by_field_name("pattern") {
                let mut c = pattern.walk();
                let ident = if RustKind::of(pattern) == RustKind::Identifier {
                    Some(pattern)
                } else {
                    pattern
                        .named_children(&mut c)
                        .find(|n| RustKind::of(*n) == RustKind::Identifier)
                };
                names.extend(ident.map(|n| text(n, source).to_string()));
            }
        }
    }
    names
}

/// True when a call's arguments and method receiver are all parameters, `self` or plain field
/// reads of them (optionally behind `&`, `&mut` or `*`).
fn forwards_only(call: Node, params: &HashSet<String>, source: &str) -> bool {
    // A turbofish picks a specialization (`f::<136>(..)`), so the wrapper adds information.
    let specialized = call
        .child_by_field_name("function")
        .is_some_and(|f| RustKind::of(f) == RustKind::GenericFunction);
    let receiver_ok = !specialized
        && callee_function(call)
            .filter(|f| RustKind::of(*f) == RustKind::FieldExpression)
            .and_then(|f| f.child_by_field_name("value"))
            .is_none_or(|v| is_param_path(v, params, source));
    let Some(args) = call.child_by_field_name("arguments") else {
        return false;
    };
    let mut cursor = args.walk();
    let args_ok = args
        .named_children(&mut cursor)
        .filter(|a| !is_comment(*a))
        .all(|a| is_param_path(a, params, source));
    receiver_ok && args_ok
}

fn is_param_path(node: Node, params: &HashSet<String>, source: &str) -> bool {
    match RustKind::of(node) {
        RustKind::Identifier | RustKind::SelfValue => params.contains(text(node, source)),
        // `self.field` as an argument binds the type's own state: an adapter, not a forward.
        RustKind::FieldExpression => {
            !text(node, source).starts_with("self.")
                && node
                    .child_by_field_name("value")
                    .is_some_and(|v| is_param_path(v, params, source))
        }
        RustKind::ReferenceExpression => node
            .child_by_field_name("value")
            .is_some_and(|v| is_param_path(v, params, source)),
        RustKind::UnaryExpression => {
            let mut c = node.walk();
            let operand = node.named_children(&mut c).next();
            text(node, source).starts_with('*')
                && operand.is_some_and(|v| is_param_path(v, params, source))
        }
        _ => false,
    }
}

/// Names a function is used by as a value (`.map(thin)`, `Self::thin` as an argument, a struct
/// field, a `let`, a string path in an attribute such as `#[serde(default = "thin")]`). Over-
/// inclusive on purpose: a name in this set is never recommended for inlining.
pub(crate) fn value_names(root: Node, source: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    collect_values(root, source, &mut names);
    names
}

fn collect_values(node: Node, source: &str, names: &mut HashSet<String>) {
    match RustKind::of(node) {
        RustKind::Identifier | RustKind::ScopedIdentifier if is_value_position(node) => {
            let name = node
                .child_by_field_name("name")
                .map_or_else(|| text(node, source), |n| text(n, source));
            names.insert(name.to_string());
        }
        RustKind::AttributeItem => {
            for word in text(node, source).split('"').skip(1).step_by(2) {
                if let Some(last) = word.rsplit("::").next() {
                    names.insert(last.to_string());
                }
            }
        }
        RustKind::TokenTree => collect_token_values(node, source, names),
        // `use path::thin as t` makes `t(..)` a caller the resolver cannot attribute to `thin`.
        RustKind::UseAsClause => {
            if let Some(path) = node.child_by_field_name("path") {
                let name = text(path, source).rsplit("::").next().unwrap_or_default();
                names.insert(name.to_string());
            }
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_values(child, source, names);
    }
}

/// In a macro argument an identifier not followed by `(` may be a function passed by name.
fn collect_token_values(tree: Node, source: &str, names: &mut HashSet<String>) {
    let mut cursor = tree.walk();
    let kids: Vec<Node> = tree.children(&mut cursor).collect();
    for (i, tok) in kids.iter().enumerate() {
        let called = kids.get(i + 1).is_some_and(|n| {
            RustKind::of(*n) == RustKind::TokenTree && text(*n, source).starts_with('(')
        });
        if RustKind::of(*tok) == RustKind::Identifier && !called {
            names.insert(text(*tok, source).to_string());
        }
    }
}

fn is_value_position(node: Node) -> bool {
    let mut node = node;
    // `Self::thin` / `module::thin`: the path's last segment is the value.
    while let Some(parent) = node.parent() {
        if RustKind::of(parent) == RustKind::ScopedIdentifier
            && parent.child_by_field_name("name") == Some(node)
        {
            node = parent;
        } else {
            break;
        }
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    let is_field = |field| parent.child_by_field_name(field) == Some(node);
    match RustKind::of(parent) {
        RustKind::Arguments
        | RustKind::ArrayExpression
        | RustKind::TupleExpression
        | RustKind::ReferenceExpression
        | RustKind::ReturnExpression
        | RustKind::ParenthesizedExpression
        | RustKind::TypeCastExpression => true,
        // A block's tail expression (`if c { thin } else { o }`) is an expression child of the block.
        RustKind::Block => true,
        RustKind::FieldInitializer
        | RustKind::LetDeclaration
        | RustKind::ConstItem
        | RustKind::StaticItem
        | RustKind::MatchArm => is_field("value"),
        RustKind::ClosureExpression => is_field("body"),
        RustKind::AssignmentExpression => is_field("right"),
        _ => false,
    }
}
