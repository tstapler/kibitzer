//! AST facts for `pull-up-method-rust` (`docs/pull-up-method-false-positives.md`): what a
//! trait-impl method's signature and body *mean* once moved into a default method on the
//! trait, which line-and-text comparison cannot see. Pure per-file analysis; the grouping and
//! cross-impl decisions (module identity, cfg exclusivity) live in `pull_up_common`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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
    /// Every method the body calls (`recv.name(..)`), including inside macro arguments.
    pub called_methods: BTreeSet<String>,
    /// Every member name the body reads through a dot: calls and fields (`recv.name`).
    pub members_used: BTreeSet<String>,
    /// Macros the body invokes by bare name (`mine!(..)`), std ones excluded.
    pub invoked_macros: BTreeSet<String>,
    /// The body uses `write!`/`writeln!`, which needs `fmt::Write`/`io::Write` in scope.
    pub uses_write_macro: bool,
    /// Import paths of the impl's module (`use` items), for the trait-import comparison.
    pub module_imports: BTreeSet<String>,
    /// Names of the impl's module that shadow a prelude item (`use std::io::Result;`, a local
    /// `type Result`), mapped to the import path or `<item>`.
    pub prelude_bindings: BTreeMap<String, String>,
    /// Every identifier-like leaf, for matching against the trait's associated types.
    pub mentions: HashSet<String>,
    /// The identifier-like leaves of the body alone.
    pub body_mentions: HashSet<String>,
    /// Sorted, whitespace-free `#[cfg(..)]` attributes on the method, its impl and its modules.
    pub cfgs: String,
    /// Inline `mod` nesting of the impl.
    pub module: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct TraitFacts {
    pub associated_types: BTreeSet<String>,
    pub module: Vec<String>,
    /// Every method the trait declares.
    pub methods: BTreeSet<String>,
    /// Byte offset of the `trait` item, for textual-scope (`macro_rules!`) comparisons.
    pub offset: usize,
    /// Required methods taking `self` by value with nothing guaranteeing `Self: Sized`; a
    /// default body for one does not compile.
    pub by_value_self: BTreeSet<String>,
}

/// A `macro_rules!` definition: textual scope starts at `offset`.
#[derive(Debug, Clone)]
pub(crate) struct MacroDef {
    pub name: String,
    pub module: Vec<String>,
    pub offset: usize,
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
    /// Inline-module path in which each out-of-line `mod x;` is declared.
    pub mod_decl_homes: HashMap<String, Vec<String>>,
    pub macros: Vec<MacroDef>,
    /// Methods of inherent impls and fields of structs that are not `pub`/`pub(crate)`, with the
    /// inline module they were written in.
    pub restricted_members: Vec<(String, Vec<String>)>,
    /// The `pub use` subset of `imports`: what a `use that_module::*` re-exports.
    pub reexports: HashMap<Vec<String>, BTreeSet<String>>,
    /// Per module, names that shadow prelude items (see `MethodFacts::prelude_bindings`).
    pub bindings: HashMap<Vec<String>, BTreeMap<String, String>>,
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
        m.prelude_bindings = facts.bindings.get(&m.module).cloned().unwrap_or_default();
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
                    out.mod_decl_homes
                        .insert(text(name, src).to_string(), path.clone());
                }
            }
            RustKind::UseDeclaration => {
                if let Some(arg) = child.child_by_field_name("argument") {
                    let mut paths = Vec::new();
                    use_paths(arg, src, "", &mut paths);
                    for p in &paths {
                        let name = import_leaf(p);
                        if SHADOWABLE.contains(&name) {
                            out.bindings
                                .entry(path.clone())
                                .or_default()
                                .insert(name.to_string(), p.clone());
                        }
                    }
                    let is_pub = {
                        let mut cur = child.walk();
                        child
                            .children(&mut cur)
                            .any(|c| RustKind::of(c) == RustKind::VisibilityModifier)
                    };
                    let trait_like: Vec<String> = paths
                        .into_iter()
                        .filter(|p| looks_like_trait_import(p))
                        .collect();
                    if is_pub {
                        out.reexports
                            .entry(path.clone())
                            .or_default()
                            .extend(trait_like.iter().cloned());
                    }
                    out.imports
                        .entry(path.clone())
                        .or_default()
                        .extend(trait_like);
                }
            }
            RustKind::TraitItem => {
                trait_method_names(child, src, &mut out.trait_methods);
                if let Some(name) = child.child_by_field_name("name") {
                    let name = text(name, src).to_string();
                    let facts = trait_facts(child, src, path.clone());
                    bind_item(out, path, &name);
                    match out.traits.entry(name) {
                        std::collections::hash_map::Entry::Vacant(v) => {
                            v.insert(facts);
                        }
                        std::collections::hash_map::Entry::Occupied(mut o) => {
                            let t = o.get_mut();
                            t.methods.extend(facts.methods);
                            t.by_value_self.extend(facts.by_value_self);
                            t.associated_types.extend(facts.associated_types);
                        }
                    }
                }
            }
            RustKind::ImplItem => impl_facts(child, src, path, mod_cfgs, out),
            RustKind::StructItem => {
                struct_members(child, src, path, out);
                if let Some(name) = child.child_by_field_name("name") {
                    bind_item(out, path, text(name, src));
                }
            }
            RustKind::MacroDefinition => {
                if let Some(name) = child.child_by_field_name("name") {
                    out.macros.push(MacroDef {
                        name: text(name, src).to_string(),
                        module: path.clone(),
                        offset: child.start_byte(),
                    });
                }
            }
            RustKind::EnumItem
            | RustKind::TypeItem
            | RustKind::UnionItem
            | RustKind::ConstItem
            | RustKind::StaticItem
            | RustKind::FunctionItem => {
                if let Some(name) = child.child_by_field_name("name") {
                    bind_item(out, path, text(name, src));
                }
            }
            _ => {}
        }
    }
}

/// Records an item declared in a module under a prelude name (`type Result<T> = ..`).
fn bind_item(out: &mut FileFacts, path: &[String], name: &str) {
    if SHADOWABLE.contains(&name) {
        out.bindings
            .entry(path.to_vec())
            .or_default()
            .insert(name.to_string(), "<item>".to_string());
    }
}

fn compact(s: &str) -> String {
    s.split_whitespace().collect()
}

/// `pub` or `pub(crate)`: reachable from any module of the crate. Anything else (private,
/// `pub(super)`, `pub(in ..)`) is tied to its module, and unknown counts as restricted.
fn is_crate_visible(item: Node, src: &str) -> bool {
    let mut cur = item.walk();
    let vis = item
        .children(&mut cur)
        .find(|c| RustKind::of(*c) == RustKind::VisibilityModifier);
    vis.is_some_and(|v| matches!(compact(text(v, src)).as_str(), "pub" | "pub(crate)"))
}

/// Records the restricted fields of a struct (named fields, and tuple fields by index).
fn struct_members(item: Node, src: &str, path: &[String], out: &mut FileFacts) {
    let Some(body) = item.child_by_field_name("body") else {
        return;
    };
    let mut cur = body.walk();
    let mut index = 0usize;
    let mut pending_visible = false;
    for c in body.named_children(&mut cur) {
        match RustKind::of(c) {
            RustKind::FieldDeclaration => {
                if let Some(n) = c.child_by_field_name("name")
                    && !is_crate_visible(c, src)
                {
                    out.restricted_members
                        .push((text(n, src).to_string(), path.to_vec()));
                }
            }
            RustKind::VisibilityModifier => {
                pending_visible = matches!(compact(text(c, src)).as_str(), "pub" | "pub(crate)");
            }
            RustKind::AttributeItem | RustKind::LineComment | RustKind::BlockComment => {}
            _ => {
                if !pending_visible {
                    out.restricted_members
                        .push((index.to_string(), path.to_vec()));
                }
                index += 1;
                pending_visible = false;
            }
        }
    }
}

/// Records the restricted methods of an inherent `impl` block.
fn inherent_members(impl_item: Node, src: &str, path: &[String], out: &mut FileFacts) {
    let Some(body) = impl_item.child_by_field_name("body") else {
        return;
    };
    let mut cur = body.walk();
    for m in body.named_children(&mut cur) {
        if RustKind::of(m) == RustKind::FunctionItem
            && let Some(n) = m.child_by_field_name("name")
            && !is_crate_visible(m, src)
        {
            out.restricted_members
                .push((text(n, src).to_string(), path.to_vec()));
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
    leaf.starts_with(|c: char| c.is_ascii_uppercase())
        && !PRELUDE.contains(&leaf)
        && !is_all_caps(leaf)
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
        offset: item.start_byte(),
        ..TraitFacts::default()
    };
    let Some(body) = item.child_by_field_name("body") else {
        return facts;
    };
    let head = compact(&src[item.start_byte()..body.start_byte()]);
    let sized_trait = head.contains("Sized");
    let mut cur = body.walk();
    for m in body.named_children(&mut cur) {
        match RustKind::of(m) {
            RustKind::AssociatedType => {
                if let Some(n) = m.child_by_field_name("name") {
                    facts.associated_types.insert(text(n, src).to_string());
                }
            }
            RustKind::FunctionItem | RustKind::FunctionSignatureItem => {
                let Some(n) = m.child_by_field_name("name") else {
                    continue;
                };
                let name = text(n, src).to_string();
                if takes_self_by_value(m, src)
                    && !sized_trait
                    && !compact(text(m, src)).contains("Self:Sized")
                {
                    facts.by_value_self.insert(name.clone());
                }
                facts.methods.insert(name);
            }
            _ => {}
        }
    }
    facts
}

/// `self` / `mut self` / `self: Self`; a reference, `Box<Self>` and other receivers are sized.
fn takes_self_by_value(method: Node, src: &str) -> bool {
    let Some(params) = method.child_by_field_name("parameters") else {
        return false;
    };
    let mut cur = params.walk();
    params
        .named_children(&mut cur)
        .find(|p| RustKind::of(*p) == RustKind::SelfParameter)
        .is_some_and(|p| {
            matches!(
                compact(text(p, src)).as_str(),
                "self" | "mutself" | "self:Self" | "mutself:Self"
            )
        })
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
        inherent_members(impl_item, src, path, out);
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

/// Every name the std prelude provides: an import or item of the same name shadows it.
pub(crate) const SHADOWABLE: &[&str] = &[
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
    "drop",
    "size_of",
    "size_of_val",
    "align_of",
    "align_of_val",
];

/// Methods of the std prelude traits, which resolve without any `use`, minus the names a
/// non-prelude std trait also declares (`Read::take`/`chain`/`by_ref`, `RangeBounds::is_empty`:
/// checked against the std sources). Any other method may come from a trait the module imports,
/// so a body calling one is judged by the imports (an extension trait outside std that reuses
/// one of these names is the known gap).
pub(crate) fn is_prelude_only_method(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "all",
        "any",
        "as_mut",
        "as_ref",
        "clamp",
        "clone",
        "clone_from",
        "clone_into",
        "cloned",
        "cmp",
        "collect",
        "copied",
        "count",
        "cycle",
        "enumerate",
        "eq",
        "extend",
        "filter",
        "filter_map",
        "find",
        "find_map",
        "flat_map",
        "flatten",
        "fold",
        "for_each",
        "fuse",
        "ge",
        "gt",
        "inspect",
        "into",
        "into_iter",
        "from",
        "try_from",
        "last",
        "le",
        "len",
        "lt",
        "map",
        "map_while",
        "max",
        "max_by",
        "max_by_key",
        "min",
        "min_by",
        "min_by_key",
        "ne",
        "next",
        "next_back",
        "nth",
        "nth_back",
        "partial_cmp",
        "partition",
        "peekable",
        "position",
        "product",
        "reduce",
        "rev",
        "rfind",
        "rfold",
        "rposition",
        "scan",
        "size_hint",
        "skip",
        "skip_while",
        "step_by",
        "sum",
        "take_while",
        "to_owned",
        "to_string",
        "try_fold",
        "try_for_each",
        "try_into",
        "unzip",
        "zip",
    ];
    NAMES.contains(&name)
}

const STD_ROOTS: &[&str] = &["std", "core", "alloc", "crate"];

/// Built-in types: a path rooted at one (`u8::MAX`, `char::from_u32`) names no item of the module.
const PRIMITIVES: &[&str] = &[
    "bool", "char", "str", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64",
    "i128", "isize", "f32", "f64",
];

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

pub(crate) fn is_all_caps(t: &str) -> bool {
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
    !(STD_ROOTS.contains(&first)
        || PRIMITIVES.contains(&first)
        || PRELUDE.contains(&first)
        || first == "_"
        || fn_generics.contains(first))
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
    let mut body_mentions = HashSet::new();
    let mut names_self = false;
    let mut uses_impl_generic = false;
    let mut names_constant = false;
    let mut names_free_item = false;
    let mut called_methods = BTreeSet::new();
    let mut members_used = BTreeSet::new();
    let mut invoked_macros = BTreeSet::new();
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
            if in_body {
                body_mentions.insert(t.to_string());
            }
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
                    if RustKind::of(mac) == RustKind::Identifier && !STD_MACROS.contains(&name) {
                        invoked_macros.insert(name.to_string());
                    }
                    uses_write_macro |= matches!(last, "write" | "writeln");
                }
            }
            RustKind::CallExpression => {
                if let Some(m) = called_method(n, src).or_else(|| primitive_path_call(n, src)) {
                    called_methods.insert(m.to_string());
                }
            }
            RustKind::FieldExpression => {
                if let Some(f) = n.child_by_field_name("field") {
                    members_used.insert(text(f, src).to_string());
                }
            }
            RustKind::TokenTree => {
                token_tree_names(n, src, &locals, &fn_generics, &mut names_free_item);
                token_tree_members(n, src, &mut called_methods, &mut members_used);
                token_tree_macros(n, src, &mut invoked_macros);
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
        members_used,
        invoked_macros,
        uses_write_macro,
        module_imports: BTreeSet::new(),
        prelude_bindings: BTreeMap::new(),
        mentions,
        body_mentions,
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

/// `i32::from_str(..)` / `u32::sum(..)`: an associated function of a built-in type, which an
/// imported trait can supply just like a method.
fn primitive_path_call<'a>(call: Node, src: &'a str) -> Option<&'a str> {
    let f = call.child_by_field_name("function")?;
    if RustKind::of(f) != RustKind::ScopedIdentifier {
        return None;
    }
    let path = f.child_by_field_name("path")?;
    let name = f.child_by_field_name("name")?;
    PRIMITIVES
        .contains(&text(path, src))
        .then(|| text(name, src))
}

/// `. name` in a macro's bare tokens: a field, or a method when `(..)` or `::<` follows.
fn token_tree_members(
    tt: Node,
    src: &str,
    called: &mut BTreeSet<String>,
    used: &mut BTreeSet<String>,
) {
    let mut cur = tt.walk();
    let kids: Vec<Node> = tt.children(&mut cur).collect();
    for (i, k) in kids.iter().enumerate() {
        if RustKind::of(*k) != RustKind::Identifier || i == 0 || text(kids[i - 1], src) != "." {
            continue;
        }
        let name = text(*k, src).to_string();
        let is_call = kids.get(i + 1).is_some_and(|n| {
            text(*n, src) == "::"
                || (RustKind::of(*n) == RustKind::TokenTree && text(*n, src).starts_with('('))
        });
        if is_call {
            called.insert(name.clone());
        }
        used.insert(name);
    }
}

/// `name !` in a macro's bare tokens: a nested macro invocation.
fn token_tree_macros(tt: Node, src: &str, into: &mut BTreeSet<String>) {
    let mut cur = tt.walk();
    let kids: Vec<Node> = tt.children(&mut cur).collect();
    for w in kids.windows(2) {
        let name = text(w[0], src);
        if RustKind::of(w[0]) == RustKind::Identifier
            && text(w[1], src) == "!"
            && !STD_MACROS.contains(&name)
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
