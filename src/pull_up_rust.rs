//! AST facts for `pull-up-method-rust` (`docs/pull-up-method-false-positives.md`): what a
//! trait-impl method's signature and body *mean* once moved into a default method on the
//! trait, which line-and-text comparison cannot see. Pure per-file analysis; the grouping and
//! cross-impl decisions (module identity, cfg exclusivity) live in `pull_up_common`.

use std::collections::{BTreeSet, HashMap, HashSet};

use tree_sitter::{Node, Tree};

use crate::checker::{GrammarCache, Language};
use crate::node_kind::RustKind;

/// Facts about one method of an `impl Trait for X` block.
#[derive(Debug, Clone)]
pub(crate) struct MethodFacts {
    /// Leaf tokens of the signature (comments dropped), so layout never matters.
    pub signature: String,
    /// Leaf tokens of the body block's contents.
    pub body: String,
    /// Enough to be worth flagging: two statements or two lines.
    pub body_is_substantial: bool,
    /// The signature or body names `Self` (a default method's `Self` is not the concrete type).
    pub names_self: bool,
    /// The method names a generic or const-generic parameter of its `impl` block.
    pub uses_impl_generic: bool,
    /// An all-caps identifier: a constant that may resolve differently per module.
    pub names_constant: bool,
    /// A free function, macro, type or path that is not std/prelude.
    pub names_free_item: bool,
    /// Every identifier-like leaf, for matching against the trait's associated types.
    pub mentions: HashSet<String>,
    /// Sorted, whitespace-free `#[cfg(..)]` attributes on the method, its impl and its modules.
    pub cfgs: String,
    /// Inline `mod` nesting of the impl.
    pub module: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct TraitFacts {
    pub associated_types: BTreeSet<String>,
    pub module: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct FileFacts {
    /// Keyed by (method name, 1-based line of its `fn` item).
    pub methods: HashMap<(String, usize), MethodFacts>,
    pub traits: HashMap<String, TraitFacts>,
    pub generated: bool,
}

pub(crate) fn analyse(source: &str) -> Option<FileFacts> {
    let tree = GrammarCache::new().parse(Language::Rust, source).ok()?;
    let mut facts = FileFacts {
        generated: crate::rust_syntax::is_generated_rust(source),
        ..FileFacts::default()
    };
    let mut path = Vec::new();
    walk_items(&tree, tree.root_node(), source, &mut path, &mut facts);
    Some(facts)
}

fn text<'a>(n: Node, src: &'a str) -> &'a str {
    &src[n.start_byte()..n.end_byte()]
}

fn walk_items(_tree: &Tree, node: Node, src: &str, path: &mut Vec<String>, out: &mut FileFacts) {
    let mut cur = node.walk();
    for child in node.named_children(&mut cur) {
        match RustKind::of(child) {
            RustKind::ModItem => {
                if let (Some(name), Some(body)) = (
                    child.child_by_field_name("name"),
                    child.child_by_field_name("body"),
                ) {
                    path.push(text(name, src).to_string());
                    walk_items(_tree, body, src, path, out);
                    path.pop();
                }
            }
            RustKind::TraitItem => {
                if let Some(name) = child.child_by_field_name("name") {
                    out.traits.insert(
                        text(name, src).to_string(),
                        trait_facts(child, src, path.clone()),
                    );
                }
            }
            RustKind::ImplItem => impl_facts(child, src, path, out),
            _ => {}
        }
    }
}

fn trait_facts(item: Node, src: &str, module: Vec<String>) -> TraitFacts {
    let mut facts = TraitFacts {
        module,
        ..TraitFacts::default()
    };
    if let Some(body) = item.child_by_field_name("body") {
        let mut cur = body.walk();
        for m in body.named_children(&mut cur) {
            if RustKind::of(m) == RustKind::AssociatedType
                && let Some(n) = m.child_by_field_name("name")
            {
                facts.associated_types.insert(text(n, src).to_string());
            }
        }
    }
    facts
}

/// `#[cfg(..)]` attribute texts directly above `node`, whitespace-stripped.
fn cfg_attrs_above(node: Node, src: &str, into: &mut Vec<String>) {
    let mut prev = node.prev_named_sibling();
    while let Some(p) = prev {
        match RustKind::of(p) {
            RustKind::AttributeItem => {
                let t: String = text(p, src).split_whitespace().collect();
                if t.starts_with("#[cfg(") && t != "#[cfg(test)]" {
                    into.push(t);
                }
            }
            RustKind::LineComment | RustKind::BlockComment => {}
            _ => break,
        }
        prev = p.prev_named_sibling();
    }
}

fn impl_generic_names(impl_item: Node, src: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    let Some(params) = impl_item.child_by_field_name("type_parameters") else {
        return names;
    };
    let mut cur = params.walk();
    for p in params.named_children(&mut cur) {
        match RustKind::of(p) {
            RustKind::TypeParameter | RustKind::ConstParameter => {
                if let Some(n) = p.child_by_field_name("name") {
                    names.insert(text(n, src).to_string());
                }
            }
            RustKind::LifetimeParameter => {
                if let Some(l) = p.child_by_field_name("name") {
                    names.insert(text(l, src).to_string());
                }
            }
            _ => {}
        }
    }
    names
}

fn impl_facts(impl_item: Node, src: &str, path: &[String], out: &mut FileFacts) {
    if impl_item.child_by_field_name("trait").is_none() {
        return;
    }
    let Some(body) = impl_item.child_by_field_name("body") else {
        return;
    };
    let generics = impl_generic_names(impl_item, src);
    let mut impl_cfgs = Vec::new();
    cfg_attrs_above(impl_item, src, &mut impl_cfgs);
    let mut cur = body.walk();
    for m in body.named_children(&mut cur) {
        if RustKind::of(m) != RustKind::FunctionItem {
            continue;
        }
        let (Some(name), Some(block)) =
            (m.child_by_field_name("name"), m.child_by_field_name("body"))
        else {
            continue;
        };
        let mut cfgs = impl_cfgs.clone();
        cfg_attrs_above(m, src, &mut cfgs);
        cfgs.sort();
        let facts = method_facts(m, block, src, &generics, cfgs.join(","), path.to_vec());
        out.methods.insert(
            (text(name, src).to_string(), m.start_position().row + 1),
            facts,
        );
    }
}

fn is_comment(n: Node) -> bool {
    matches!(
        RustKind::of(n),
        RustKind::LineComment | RustKind::BlockComment
    )
}

fn leaves<'t>(n: Node<'t>, out: &mut Vec<Node<'t>>) {
    if is_comment(n) {
        return;
    }
    if n.child_count() == 0 {
        out.push(n);
        return;
    }
    let mut cur = n.walk();
    for c in n.children(&mut cur) {
        leaves(c, out);
    }
}

const PRELUDE: &[&str] = &[
    "Vec",
    "String",
    "Option",
    "Result",
    "Box",
    "Some",
    "None",
    "Ok",
    "Err",
    "Default",
    "From",
    "Into",
    "Iterator",
    "IntoIterator",
    "ToString",
    "ToOwned",
    "Clone",
    "Copy",
    "Send",
    "Sync",
    "Sized",
    "Drop",
    "Fn",
    "FnMut",
    "FnOnce",
    "AsRef",
    "AsMut",
    "PartialEq",
    "Eq",
    "PartialOrd",
    "Ord",
    "TryFrom",
    "TryInto",
    "FromIterator",
    "Extend",
    "DoubleEndedIterator",
    "ExactSizeIterator",
];

const PRELUDE_FNS: &[&str] = &["drop", "size_of", "size_of_val", "align_of", "align_of_val"];

const STD_ROOTS: &[&str] = &["std", "core", "alloc", "crate"];

const STD_MACROS: &[&str] = &[
    "format",
    "vec",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "println",
    "print",
    "eprintln",
    "eprint",
    "write",
    "writeln",
    "panic",
    "unreachable",
    "unimplemented",
    "todo",
    "matches",
    "format_args",
    "concat",
    "stringify",
    "env",
    "option_env",
    "line",
    "file",
    "column",
    "cfg",
    "dbg",
];

const KEYWORDS: &[&str] = &[
    "if", "else", "match", "while", "for", "loop", "return", "in", "let", "move", "as", "mut",
    "ref", "unsafe", "async", "await", "break", "continue", "fn", "where", "dyn", "impl",
];

fn is_all_caps(t: &str) -> bool {
    t.chars().any(|c| c.is_ascii_uppercase())
        && t.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && !t.starts_with(|c: char| c.is_ascii_digit())
}

fn pattern_locals(n: Node, src: &str, locals: &mut HashSet<String>) {
    let mut leaves_ = Vec::new();
    leaves(n, &mut leaves_);
    for l in leaves_ {
        if RustKind::of(l) == RustKind::Identifier {
            let t = text(l, src);
            if t.starts_with(|c: char| c.is_lowercase() || c == '_') {
                locals.insert(t.to_string());
            }
        }
    }
}

fn collect_locals(n: Node, src: &str, locals: &mut HashSet<String>) {
    match RustKind::of(n) {
        RustKind::LetDeclaration | RustKind::Parameter | RustKind::ForExpression => {
            if let Some(p) = n.child_by_field_name("pattern") {
                pattern_locals(p, src, locals);
            }
        }
        RustKind::LetCondition | RustKind::MatchArm => {
            if let Some(p) = n.child_by_field_name("pattern") {
                pattern_locals(p, src, locals);
            }
        }
        RustKind::ClosureParameters => pattern_locals(n, src, locals),
        _ => {}
    }
    let mut cur = n.walk();
    for c in n.children(&mut cur) {
        collect_locals(c, src, locals);
    }
}

fn fn_generic_names(m: Node, src: &str) -> HashSet<String> {
    let mut names = HashSet::new();
    if let Some(params) = m.child_by_field_name("type_parameters") {
        let mut cur = params.walk();
        for p in params.named_children(&mut cur) {
            if let Some(n) = p.child_by_field_name("name") {
                names.insert(text(n, src).to_string());
            }
        }
    }
    names
}

fn path_root_is_local_to_module(first: &str, fn_generics: &HashSet<String>) -> bool {
    !(STD_ROOTS.contains(&first) || PRELUDE.contains(&first) || fn_generics.contains(first))
}

fn method_facts(
    m: Node,
    block: Node,
    src: &str,
    impl_generics: &HashSet<String>,
    cfgs: String,
    module: Vec<String>,
) -> MethodFacts {
    let fn_generics = fn_generic_names(m, src);
    let mut locals = HashSet::new();
    collect_locals(m, src, &mut locals);

    let mut sig_leaves = Vec::new();
    {
        let mut cur = m.walk();
        for c in m.children(&mut cur) {
            if c.id() == block.id() {
                break;
            }
            leaves(c, &mut sig_leaves);
        }
    }
    let mut body_leaves = Vec::new();
    {
        let mut cur = block.walk();
        for c in block.children(&mut cur) {
            if !matches!(c.kind(), "{" | "}") {
                leaves(c, &mut body_leaves);
            }
        }
    }
    let join = |ls: &[Node]| {
        ls.iter()
            .map(|l| text(*l, src))
            .collect::<Vec<_>>()
            .join(" ")
    };

    let mut mentions = HashSet::new();
    let mut names_self = false;
    let mut uses_impl_generic = false;
    let mut names_constant = false;
    let mut names_free_item = false;
    for (i, l) in sig_leaves.iter().chain(body_leaves.iter()).enumerate() {
        let in_body = i >= sig_leaves.len();
        let t = text(*l, src);
        let kind = RustKind::of(*l);
        let parent = l.parent();
        let in_path = parent.is_some_and(|p| {
            matches!(
                RustKind::of(p),
                RustKind::ScopedIdentifier | RustKind::ScopedTypeIdentifier
            )
        });
        if matches!(
            kind,
            RustKind::Identifier | RustKind::TypeIdentifier | RustKind::FieldIdentifier
        ) {
            mentions.insert(t.to_string());
            if t == "Self" {
                names_self = true;
            }
            let as_lifetime = parent.is_some_and(|p| RustKind::of(p) == RustKind::Lifetime);
            let key = if as_lifetime {
                format!("'{t}")
            } else {
                t.to_string()
            };
            if impl_generics.contains(&key) {
                uses_impl_generic = true;
            }
        }
        if t == "self" && kind != RustKind::SelfParameter && in_body {
            names_self = true;
        }
        if !in_body {
            continue;
        }
        match kind {
            RustKind::Identifier if !in_path => {
                if is_all_caps(t) && !fn_generics.contains(t) {
                    names_constant = true;
                } else if (t.starts_with(|c: char| c.is_ascii_uppercase())
                    && path_root_is_local_to_module(t, &fn_generics))
                    || free_call(*l, t, &locals)
                {
                    names_free_item = true;
                }
            }
            RustKind::TypeIdentifier
                if !in_path && t != "Self" && path_root_is_local_to_module(t, &fn_generics) =>
            {
                names_free_item = true;
            }
            _ => {}
        }
    }
    // Paths and macros are judged by their leftmost segment.
    let mut stack = vec![block];
    while let Some(n) = stack.pop() {
        match RustKind::of(n) {
            RustKind::ScopedIdentifier | RustKind::ScopedTypeIdentifier => {
                let mut ls = Vec::new();
                leaves(n, &mut ls);
                if let Some(first) = ls.first().map(|f| text(*f, src))
                    && path_root_is_local_to_module(first, &fn_generics)
                {
                    names_free_item = true;
                }
            }
            RustKind::MacroInvocation => {
                if let Some(mac) = n.child_by_field_name("macro") {
                    let name = text(mac, src);
                    let last = name.rsplit("::").next().unwrap_or(name);
                    let root_ok = RustKind::of(mac) == RustKind::Identifier
                        || STD_ROOTS.contains(&name.split("::").next().unwrap_or(""));
                    if !(root_ok && STD_MACROS.contains(&last)) {
                        names_free_item = true;
                    }
                }
            }
            RustKind::TokenTree => {
                token_tree_names(n, src, &locals, &fn_generics, &mut names_free_item);
            }
            _ => {}
        }
        let mut cur = n.walk();
        for c in n.children(&mut cur) {
            stack.push(c);
        }
    }

    let rows: BTreeSet<usize> = body_leaves.iter().map(|l| l.start_position().row).collect();
    let statements = {
        let mut cur = block.walk();
        block
            .named_children(&mut cur)
            .filter(|c| !is_comment(*c))
            .count()
    };
    MethodFacts {
        signature: join(&sig_leaves),
        body: join(&body_leaves),
        body_is_substantial: rows.len() >= 2 || statements >= 2,
        names_self,
        uses_impl_generic,
        names_constant,
        names_free_item,
        mentions,
        cfgs,
        module,
    }
}

/// A lowercase identifier called as `f(..)` that is not a local binding or a method/path tail.
fn free_call(l: Node, t: &str, locals: &HashSet<String>) -> bool {
    if locals.contains(t)
        || KEYWORDS.contains(&t)
        || PRELUDE.contains(&t)
        || PRELUDE_FNS.contains(&t)
    {
        return false;
    }
    let Some(mut parent) = l.parent() else {
        return false;
    };
    let mut callee = l;
    // `f::<T>(..)` wraps the name in a `generic_function`.
    if RustKind::of(parent) == RustKind::GenericFunction
        && parent
            .child_by_field_name("function")
            .is_some_and(|f| f.id() == l.id())
    {
        callee = parent;
        let Some(grand) = parent.parent() else {
            return false;
        };
        parent = grand;
    }
    RustKind::of(parent) == RustKind::CallExpression
        && parent
            .child_by_field_name("function")
            .is_some_and(|f| f.id() == callee.id())
}

/// Macro arguments are bare tokens: `name (..)` is a call, `a :: b` a path.
fn token_tree_names(
    tt: Node,
    src: &str,
    locals: &HashSet<String>,
    fn_generics: &HashSet<String>,
    free: &mut bool,
) {
    let mut cur = tt.walk();
    let kids: Vec<Node> = tt.children(&mut cur).collect();
    for (i, k) in kids.iter().enumerate() {
        if RustKind::of(*k) != RustKind::Identifier {
            continue;
        }
        let t = text(*k, src);
        let prev = i.checked_sub(1).map(|j| text(kids[j], src));
        let next = kids.get(i + 1).map(|n| text(*n, src));
        if matches!(prev, Some("::")) {
            continue;
        }
        if matches!(next, Some("::")) {
            if path_root_is_local_to_module(t, fn_generics) {
                *free = true;
            }
            continue;
        }
        let free_type = t.starts_with(|c: char| c.is_ascii_uppercase())
            && !is_all_caps(t)
            && path_root_is_local_to_module(t, fn_generics);
        let called = kids.get(i + 1).is_some_and(|n| {
            RustKind::of(*n) == RustKind::TokenTree && text(*n, src).starts_with('(')
        }) && !matches!(prev, Some("." | "!"))
            && !locals.contains(t)
            && !KEYWORDS.contains(&t)
            && !STD_MACROS.contains(&t)
            && !PRELUDE.contains(&t)
            && !PRELUDE_FNS.contains(&t);
        if free_type || called {
            *free = true;
        }
    }
}
