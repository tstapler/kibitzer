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
    /// A free function (called or passed as a value), macro, type or path that is not
    /// std/prelude.
    pub names_free_item: bool,
    /// Methods the body calls that are not on a std allowlist (`recv.name(..)`).
    pub called_methods: BTreeSet<String>,
    /// The body uses `write!`/`writeln!`, which needs `fmt::Write`/`io::Write` in scope.
    pub uses_write_macro: bool,
    /// Import paths of the impl's module (`use` items), for the trait-import comparison.
    pub module_imports: BTreeSet<String>,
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

/// `#[cfg(..)]` text of every out-of-line `mod x;` declared in a file, by module name.
pub(crate) type ModDecls = HashMap<String, String>;

#[derive(Debug, Default)]
pub(crate) struct FileFacts {
    /// Keyed by (method name, 1-based line of its `fn` item).
    pub methods: HashMap<(String, usize), MethodFacts>,
    pub traits: HashMap<String, TraitFacts>,
    /// `use` paths per inline-module path (`[]` is the file root).
    pub imports: HashMap<Vec<String>, BTreeSet<String>>,
    /// Names of every method declared in a `trait` body of the file.
    pub trait_methods: HashSet<String>,
    pub mod_decls: ModDecls,
    pub generated: bool,
}

pub(crate) fn analyse(source: &str) -> Option<FileFacts> {
    let tree = GrammarCache::new().parse(Language::Rust, source).ok()?;
    let mut facts = FileFacts {
        generated: crate::rust_syntax::is_generated_rust(source),
        ..FileFacts::default()
    };
    let mut path = Vec::new();
    walk_items(
        &tree,
        tree.root_node(),
        source,
        (&mut path, &[]),
        &mut facts,
    );
    let imports = std::mem::take(&mut facts.imports);
    for m in facts.methods.values_mut() {
        m.module_imports = imports.get(&m.module).cloned().unwrap_or_default();
    }
    facts.imports = imports;
    Some(facts)
}

fn text<'a>(n: Node, src: &'a str) -> &'a str {
    &src[n.start_byte()..n.end_byte()]
}

/// `scope` is the inline-module path and the `#[cfg(..)]` attributes of the enclosing modules.
fn walk_items(
    _tree: &Tree,
    node: Node,
    src: &str,
    scope: (&mut Vec<String>, &[String]),
    out: &mut FileFacts,
) {
    let (path, mod_cfgs) = scope;
    let mut cur = node.walk();
    for child in node.named_children(&mut cur) {
        match RustKind::of(child) {
            RustKind::ModItem => {
                let Some(name) = child.child_by_field_name("name") else {
                    continue;
                };
                let mut cfgs = mod_cfgs.to_vec();
                cfg_attrs_above(child, src, &mut cfgs);
                cfgs.retain(|c| !is_plain_feature_cfg(c));
                if let Some(body) = child.child_by_field_name("body") {
                    path.push(text(name, src).to_string());
                    walk_items(_tree, body, src, (&mut *path, &cfgs), out);
                    path.pop();
                } else {
                    cfgs.sort();
                    out.mod_decls
                        .insert(text(name, src).to_string(), cfgs.join(","));
                }
            }
            RustKind::UseDeclaration => {
                if let Some(arg) = child.child_by_field_name("argument") {
                    let mut paths = Vec::new();
                    use_paths(arg, src, "", &mut paths);
                    out.imports
                        .entry(path.clone())
                        .or_default()
                        .extend(paths.into_iter().filter(|p| looks_like_trait_import(p)));
                }
            }
            RustKind::TraitItem => {
                trait_method_names(child, src, &mut out.trait_methods);
                if let Some(name) = child.child_by_field_name("name") {
                    out.traits.insert(
                        text(name, src).to_string(),
                        trait_facts(child, src, path.clone()),
                    );
                }
            }
            RustKind::ImplItem => impl_facts(child, src, path, mod_cfgs, out),
            _ => {}
        }
    }
}

/// `#[cfg(feature = "x")]` alone. Cargo features are additive, so two modules gated on
/// different features can be built together; a module-level one does not make its impls
/// exclusive (wasmtime's `gc-null` and `gc-copying` heaps). `not(..)`, `any(..)`, `all(..)` and
/// `target_*` predicates stay exclusive.
pub(crate) fn is_plain_feature_cfg(cfg: &str) -> bool {
    cfg.strip_prefix("#[cfg(feature=\"")
        .and_then(|r| r.strip_suffix("\")]"))
        .is_some_and(|name| !name.contains('"'))
}

/// Every path a `use` tree imports, as `a::b::C`, `a::b::*` or `a::b::C as D`.
fn use_paths(n: Node, src: &str, prefix: &str, out: &mut Vec<String>) {
    let join = |tail: &str| {
        let tail: String = tail.split_whitespace().collect();
        if prefix.is_empty() {
            tail
        } else {
            format!("{prefix}::{tail}")
        }
    };
    match RustKind::of(n) {
        RustKind::UseList => {
            let mut cur = n.walk();
            for c in n.named_children(&mut cur) {
                use_paths(c, src, prefix, out);
            }
        }
        RustKind::ScopedUseList => {
            let head = n
                .child_by_field_name("path")
                .map(|p| join(text(p, src)))
                .unwrap_or_else(|| prefix.to_string());
            if let Some(list) = n.child_by_field_name("list") {
                use_paths(list, src, &head, out);
            }
        }
        RustKind::UseAsClause => {
            if let (Some(p), Some(a)) = (
                n.child_by_field_name("path"),
                n.child_by_field_name("alias"),
            ) {
                out.push(format!("{} as {}", join(text(p, src)), text(a, src)));
            }
        }
        RustKind::UseWildcard => {
            let t: String = text(n, src).split_whitespace().collect();
            out.push(match t.strip_suffix("::*") {
                Some(head) => join(&format!("{head}::*")),
                None => join("*"),
            });
        }
        _ => out.push(join(text(n, src))),
    }
}

/// A glob, an `as _`/`as Name` rename, or a path ending in a capitalised non-prelude name: the
/// shapes through which a trait's methods enter scope. Lowercase paths are modules or
/// functions, which the free-item rules already judge.
fn looks_like_trait_import(path: &str) -> bool {
    if path.ends_with('*') || path.ends_with(" as _") {
        return true;
    }
    let bare = path.split(" as ").next().unwrap_or(path);
    let leaf = bare.rsplit("::").next().unwrap_or(bare);
    leaf.starts_with(|c: char| c.is_ascii_uppercase()) && !PRELUDE.contains(&leaf)
}

/// Methods of std traits that are not in the prelude: calling one needs the trait imported.
pub(crate) fn std_trait_method(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "write_all",
        "write_str",
        "write_fmt",
        "write_char",
        "flush",
        "read",
        "read_exact",
        "read_to_string",
        "read_to_end",
        "read_line",
        "seek",
        "hash",
        "finish",
        "fmt",
        "from_str",
        "borrow",
        "borrow_mut",
        "deref",
        "deref_mut",
        "add",
        "sub",
        "mul",
        "div",
        "rem",
        "neg",
        "not",
        "index",
        "index_mut",
        "source",
        "type_id",
        "poll",
        "write_u8",
        "write_u16",
        "write_u32",
        "write_u64",
        "write_usize",
        "write_i32",
        "write_i64",
    ];
    NAMES.contains(&name)
}

/// Names of std traits (outside the prelude) whose import brings their methods into scope.
const STD_TRAIT_NAMES: &[&str] = &[
    "Write",
    "Read",
    "BufRead",
    "Seek",
    "Hash",
    "Hasher",
    "FromStr",
    "Borrow",
    "BorrowMut",
    "Deref",
    "DerefMut",
    "Add",
    "Sub",
    "Mul",
    "Div",
    "Rem",
    "Neg",
    "Not",
    "Index",
    "IndexMut",
    "Error",
    "Any",
    "Future",
    "Display",
    "Debug",
];

/// Extension-trait imports that cannot be told from a type by name alone: `as _` renames, names
/// ending `Ext`/`Extension`, and a few popular external crates' traits. Other external-crate
/// traits are a blind spot (documented).
pub(crate) fn is_opaque_trait_import(path: &str) -> bool {
    let leaf = import_leaf(path);
    path.ends_with(" as _")
        || leaf.ends_with("Ext")
        || leaf.ends_with("Extension")
        || matches!(
            leaf,
            "Itertools" | "Context" | "Rng" | "RngCore" | "SliceRandom" | "Pod" | "Zeroable"
        )
}

/// A std trait import or an opaque one; local traits are matched by name by the caller.
pub(crate) fn is_known_trait_import(path: &str) -> bool {
    path.ends_with('*')
        || is_opaque_trait_import(path)
        || STD_TRAIT_NAMES.contains(&import_leaf(path))
}

/// The imported name of a `use` path (`a::B as C` -> `C`; a glob -> `*`).
pub(crate) fn import_leaf(path: &str) -> &str {
    let name = path.rsplit(" as ").next().unwrap_or(path);
    name.rsplit("::").next().unwrap_or(name)
}

fn trait_method_names(item: Node, src: &str, into: &mut HashSet<String>) {
    let Some(body) = item.child_by_field_name("body") else {
        return;
    };
    let mut cur = body.walk();
    for m in body.named_children(&mut cur) {
        if matches!(
            RustKind::of(m),
            RustKind::FunctionItem | RustKind::FunctionSignatureItem
        ) && let Some(n) = m.child_by_field_name("name")
        {
            into.insert(text(n, src).to_string());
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

fn impl_facts(
    impl_item: Node,
    src: &str,
    path: &[String],
    mod_cfgs: &[String],
    out: &mut FileFacts,
) {
    if impl_item.child_by_field_name("trait").is_none() {
        return;
    }
    let Some(body) = impl_item.child_by_field_name("body") else {
        return;
    };
    let generics = impl_generic_names(impl_item, src);
    let mut impl_cfgs = mod_cfgs.to_vec();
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
        if matches!(
            RustKind::of(l),
            RustKind::Identifier | RustKind::ShorthandFieldIdentifier
        ) {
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
        // An item declared inside the body moves with it.
        RustKind::FunctionItem if n.parent().is_some_and(|p| !is_impl_body(p)) => {
            if let Some(name) = n.child_by_field_name("name") {
                locals.insert(text(name, src).to_string());
            }
        }
        _ => {}
    }
    let mut cur = n.walk();
    for c in n.children(&mut cur) {
        collect_locals(c, src, locals);
    }
}

fn is_impl_body(n: Node) -> bool {
    RustKind::of(n) == RustKind::DeclarationList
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
    let mut called_methods = BTreeSet::new();
    let mut uses_write_macro = false;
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
                    || free_value(*l, t, &locals)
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
                    uses_write_macro |= matches!(last, "write" | "writeln");
                }
            }
            RustKind::CallExpression => {
                if let Some(m) = called_method(n, src).filter(|m| !std_method(m)) {
                    called_methods.insert(m.to_string());
                }
            }
            RustKind::TokenTree => {
                token_tree_names(n, src, &locals, &fn_generics, &mut names_free_item);
                token_tree_unknown_methods(n, src, &mut called_methods);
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
        called_methods,
        uses_write_macro,
        module_imports: BTreeSet::new(),
        mentions,
        cfgs,
        module,
    }
}

/// A lowercase identifier in value position (called, or passed as `.map(helper)`) that is not a
/// local binding, parameter, nested item or std prelude item. Macro arguments are judged by
/// `token_tree_names`.
fn free_value(l: Node, t: &str, locals: &HashSet<String>) -> bool {
    if locals.contains(t)
        || KEYWORDS.contains(&t)
        || PRELUDE.contains(&t)
        || PRELUDE_FNS.contains(&t)
        || !t.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
    {
        return false;
    }
    let mut anc = l.parent();
    while let Some(a) = anc {
        if matches!(
            RustKind::of(a),
            RustKind::TokenTree
                | RustKind::MacroInvocation
                | RustKind::Lifetime
                | RustKind::Label
                | RustKind::AttributeItem
                | RustKind::UseDeclaration
        ) {
            return false;
        }
        anc = a.parent();
    }
    true
}

/// The method name of `recv.name(..)` / `recv.name::<T>(..)`.
fn called_method<'a>(call: Node, src: &'a str) -> Option<&'a str> {
    let mut f = call.child_by_field_name("function")?;
    if RustKind::of(f) == RustKind::GenericFunction {
        f = f.child_by_field_name("function")?;
    }
    (RustKind::of(f) == RustKind::FieldExpression)
        .then(|| f.child_by_field_name("field"))
        .flatten()
        .map(|n| text(n, src))
}

/// Inherent and std-prelude-trait methods, which resolve without a `use`. A method outside
/// this list may come from a trait the impl's module imports (a name shared with an imported
/// extension trait is a known blind spot).
fn std_method(name: &str) -> bool {
    const NUMERIC_PREFIXES: &[&str] = &["checked_", "wrapping_", "saturating_", "overflowing_"];
    const STD: &[&str] = &[
        "abs",
        "abs_diff",
        "all",
        "and_then",
        "any",
        "append",
        "as_bytes",
        "as_deref",
        "as_mut",
        "as_ref",
        "as_slice",
        "as_str",
        "bytes",
        "ceil",
        "chain",
        "chars",
        "chunks",
        "clamp",
        "clear",
        "clone",
        "cloned",
        "cmp",
        "collect",
        "concat",
        "contains",
        "contains_key",
        "copied",
        "count",
        "cycle",
        "dedup",
        "display",
        "drain",
        "ends_with",
        "entry",
        "enumerate",
        "eq",
        "err",
        "exists",
        "expect",
        "expect_err",
        "extend",
        "file_name",
        "filter",
        "filter_map",
        "find",
        "first",
        "flat_map",
        "flatten",
        "floor",
        "fold",
        "get",
        "get_mut",
        "get_or_insert_with",
        "insert",
        "into",
        "into_iter",
        "is_empty",
        "is_err",
        "is_none",
        "is_ok",
        "is_some",
        "iter",
        "iter_mut",
        "join",
        "keys",
        "last",
        "len",
        "lines",
        "lock",
        "map",
        "map_err",
        "map_or",
        "map_or_else",
        "max",
        "max_by",
        "max_by_key",
        "min",
        "min_by",
        "min_by_key",
        "ne",
        "next",
        "nth",
        "ok",
        "ok_or",
        "ok_or_else",
        "or",
        "or_else",
        "or_insert",
        "or_insert_with",
        "parse",
        "partial_cmp",
        "peekable",
        "pop",
        "position",
        "pow",
        "powf",
        "powi",
        "product",
        "push",
        "push_str",
        "recv",
        "rem_euclid",
        "remove",
        "repeat",
        "replace",
        "retain",
        "rev",
        "round",
        "send",
        "signum",
        "skip",
        "skip_while",
        "sort",
        "sort_by",
        "sort_by_key",
        "sort_unstable",
        "split",
        "splitn",
        "sqrt",
        "starts_with",
        "step_by",
        "sum",
        "take",
        "take_while",
        "then",
        "then_some",
        "to_lowercase",
        "to_owned",
        "to_path_buf",
        "to_string",
        "to_uppercase",
        "to_vec",
        "trailing_zeros",
        "leading_zeros",
        "count_ones",
        "trim",
        "trim_end",
        "trim_start",
        "truncate",
        "try_into",
        "unwrap",
        "unwrap_err",
        "unwrap_or",
        "unwrap_or_default",
        "unwrap_or_else",
        "values",
        "values_mut",
        "windows",
        "zip",
    ];
    STD.contains(&name) || NUMERIC_PREFIXES.iter().any(|p| name.starts_with(p))
}

/// `. name (..)` / `. name :: <..>` in a macro's bare tokens.
fn token_tree_unknown_methods<'a>(tt: Node, src: &'a str, into: &mut BTreeSet<String>) {
    let mut cur = tt.walk();
    let kids: Vec<Node> = tt.children(&mut cur).collect();
    for w in kids.windows(3) {
        let name: &'a str = text(w[1], src);
        if text(w[0], src) == "."
            && RustKind::of(w[1]) == RustKind::Identifier
            && (text(w[2], src) == "::"
                || (RustKind::of(w[2]) == RustKind::TokenTree && text(w[2], src).starts_with('(')))
            && !std_method(name)
        {
            into.insert(name.to_string());
        }
    }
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
        let opens = matches!(prev, Some("(" | "[" | ","));
        let closes = matches!(next, Some(")" | "]" | ",") | None);
        let bare_value = opens
            && closes
            && t.starts_with(|c: char| c.is_ascii_lowercase())
            && !locals.contains(t)
            && !KEYWORDS.contains(&t)
            && !STD_MACROS.contains(&t)
            && !PRELUDE_FNS.contains(&t);
        if free_type || called || bare_value {
            *free = true;
        }
    }
}
