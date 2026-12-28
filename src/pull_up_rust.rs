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
    /// Macros the body invokes by bare name (`mine!(..)`, `vec!(..)`), std-named ones included:
    /// a module can define its own `vec!`.
    pub invoked_macros: BTreeSet<String>,
    /// A macro that is not a std one is invoked (a `macro_rules!` of the crate, or any unknown\n    /// name): its expansion is never read.
    pub unknown_macro: bool,
    /// Names after `crate::` in the body's paths (`crate::a::helper` gives `a`, `helper`): they
    /// stay reachable from a default method only if every module on the way is visible there.
    pub crate_path_names: BTreeSet<String>,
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
    /// The body casts to a function pointer (`f as fn() as usize`): code addresses are per copy.
    pub casts_fn_pointer: bool,
    /// Identifiers of the body that are also method-local names (parameters, `let`s, patterns):
    /// if a module also has an item of that name, which of the two a use means depends on scope.
    pub local_name_uses: BTreeSet<String>,
    /// `deny`/`forbid` attributes (and `no_implicit_prelude`) on the impl and the method.
    pub lints: BTreeSet<String>,
    /// The impl or the method carries an attribute that changes behavior (`#[track_caller]`,
    /// `#[tracing::instrument]`, `#[async_trait]`, ...): anything but `inline`, `must_use`, `doc`,
    /// `allow`/`expect` and `cfg`.
    pub other_attrs: bool,
    /// The impl, its method, or an enclosing inline module carries `#[allow(..)]`/`#[expect(..)]`.
    pub allows_lints: bool,
    /// Sorted, whitespace-free `#[cfg(..)]` attributes on the method, its impl and its modules.
    pub cfgs: String,
    /// Inline `mod` nesting of the impl.
    pub module: Vec<String>,
}

/// Where a restricted item can be named, relative to the module it was written in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Visibility {
    /// The module itself and its descendants (private, `pub(self)`).
    Module(Vec<String>),
    /// The parent of the module and its descendants (`pub(super)`).
    Parent(Vec<String>),
    /// An absolute path below the crate root (`pub(in crate::a)`).
    Path(Vec<String>),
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
    /// Whitespace-free signature of each method, as the trait declares it.
    pub signatures: BTreeMap<String, String>,
    /// `deny`/`forbid` attributes (and `no_implicit_prelude`) on the trait item.
    pub lints: BTreeSet<String>,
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
    pub restricted_members: Vec<(String, Visibility)>,
    /// Module-level items (functions, types, modules, private `use`s) that are not
    /// `pub`/`pub(crate)`, with the scope that can name them: what a `crate::a::helper` path
    /// needs to reach.
    pub restricted_items: Vec<(String, Visibility)>,
    /// Inline-module paths holding an item-position macro invocation (`shadow!();`): it can
    /// expand to any item, so the module's bindings are not fully known.
    pub item_macro_modules: HashSet<Vec<String>>,
    /// Variants of every enum declared in the file, by enum name.
    pub enums: HashMap<String, BTreeSet<String>>,
    /// Modules declared (inline or out of line) directly in each inline-module path.
    pub child_mods: HashMap<Vec<String>, HashSet<String>>,
    /// Every `use` path of each module (globs as `a::*`, renames as `a::B as C`).
    pub use_paths: HashMap<Vec<String>, Vec<String>>,
    /// The `pub use` subset of `imports`: what a `use that_module::*` re-exports.
    pub reexports: HashMap<Vec<String>, BTreeSet<String>>,
    /// Per module, names that shadow prelude items (see `MethodFacts::prelude_bindings`).
    pub bindings: HashMap<Vec<String>, BTreeMap<String, String>>,
    pub generated: bool,
    /// Names of module-level items and imports written under a `#[cfg(..)]` attribute: a body that
    /// names one resolves only in builds where the gate holds.
    pub cfg_item_names: HashSet<String>,
    /// Every value name a module declares or imports directly (functions, constants, statics,
    /// non-glob `use` leaves), by inline-module path: what a local variable can shadow.
    pub module_items: HashMap<Vec<String>, HashSet<String>>,
    /// Lint-level attributes in the file's inner attributes (`#![forbid(..)]`).
    pub file_lints: BTreeSet<String>,
    /// Lint-level attributes of each inline module (outer and inner), by module path.
    pub module_lints: HashMap<Vec<String>, BTreeSet<String>>,
    /// Lint-level attributes on each `mod x;` declaration, by module name.
    pub mod_decl_lints: HashMap<String, BTreeSet<String>>,
}

pub(crate) fn analyse(source: &str) -> Option<FileFacts> {
    let tree = GrammarCache::new().parse(Language::Rust, source).ok()?;
    let mut facts = FileFacts {
        generated: crate::rust_syntax::is_generated_rust(source) || looks_generated(source),
        ..FileFacts::default()
    };
    let mut path = Vec::new();
    let root = tree.root_node();
    let root_marks: Vec<String> = if has_inner_allow(root, source) {
        vec![ALLOW_MARK.to_string()]
    } else {
        Vec::new()
    };
    facts.file_lints = lint_inner(root, source);
    walk_items(&tree, root, source, (&mut path, &root_marks), &mut facts);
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

/// Marker carried in the inherited `cfgs` list when an enclosing module allows lints.
const ALLOW_MARK: &str = "#allow";

fn is_allow_attr(t: &str) -> bool {
    let t: String = t.split_whitespace().collect();
    t.starts_with("#[allow(")
        || t.starts_with("#![allow(")
        || t.starts_with("#[expect(")
        || t.starts_with("#![expect(")
        || t.contains("allow(") && t.starts_with("#[cfg_attr(")
}

/// An `#[allow(..)]`/`#[expect(..)]` directly above `node`.
fn allow_attr_above(node: Node, src: &str) -> bool {
    let mut prev = node.prev_named_sibling();
    while let Some(p) = prev {
        match RustKind::of(p) {
            RustKind::AttributeItem if is_allow_attr(text(p, src)) => return true,
            RustKind::AttributeItem | RustKind::LineComment | RustKind::BlockComment => {}
            _ => return false,
        }
        prev = p.prev_named_sibling();
    }
    false
}

/// A `#![allow(..)]` among the inner attributes of a module body or file.
fn has_inner_allow(body: Node, src: &str) -> bool {
    let mut cur = body.walk();
    body.named_children(&mut cur)
        .any(|c| RustKind::of(c) == RustKind::InnerAttributeItem && is_allow_attr(text(c, src)))
}

/// Marker in a trait's `lints` set: the trait has a where clause (a predicate such as
/// `u8: Into<Self>` can steer inference of the default body).
pub(crate) const WHERE_TRAIT: &str = "#where-trait";
/// Markers in an impl method's `lints` set: the impl has a where clause / one whose subject is
/// not a bare type parameter.
pub(crate) const WHERE_IMPL: &str = "#where-impl";
pub(crate) const WHERE_COMPLEX: &str = "#where-complex";

fn has_where_clause(item: Node) -> bool {
    let mut cur = item.walk();
    item.children(&mut cur)
        .any(|c| RustKind::of(c) == RustKind::WhereClause)
}

fn impl_where_markers(impl_item: Node, src: &str, generics: &HashSet<String>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut cur = impl_item.walk();
    let Some(clause) = impl_item
        .children(&mut cur)
        .find(|c| RustKind::of(*c) == RustKind::WhereClause)
    else {
        return out;
    };
    out.insert(WHERE_IMPL.to_string());
    let mut c2 = clause.walk();
    for pred in clause.named_children(&mut c2) {
        let bare = pred.child_by_field_name("left").is_some_and(|l| {
            RustKind::of(l) == RustKind::TypeIdentifier && generics.contains(text(l, src))
        });
        if !bare {
            out.insert(WHERE_COMPLEX.to_string());
        }
    }
    out
}

/// Lint-level attributes among `attrs` (`deny`, `forbid`, also inside `cfg_attr`) and
/// `no_implicit_prelude`, normalized to `#[..]`.
fn lint_attr_text(t: &str) -> Option<String> {
    let c: String = t.split_whitespace().collect();
    (c.contains("deny(")
        || c.contains("forbid(")
        || c.contains("no_implicit_prelude")
        || c.contains("no_std"))
    .then(|| c.replacen("#!", "#", 1))
}

fn lint_attrs_above(node: Node, src: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut prev = node.prev_named_sibling();
    while let Some(p) = prev {
        match RustKind::of(p) {
            RustKind::AttributeItem => out.extend(lint_attr_text(text(p, src))),
            RustKind::LineComment | RustKind::BlockComment => {}
            _ => break,
        }
        prev = p.prev_named_sibling();
    }
    out
}

fn lint_inner(body: Node, src: &str) -> BTreeSet<String> {
    let mut cur = body.walk();
    body.named_children(&mut cur)
        .filter(|c| RustKind::of(*c) == RustKind::InnerAttributeItem)
        .filter_map(|c| lint_attr_text(text(c, src)))
        .collect()
}

/// Attributes above `node` that are not `inline`, `must_use`, `doc`, `allow`/`expect` or `cfg`.
fn has_behavioral_attr(node: Node, src: &str) -> bool {
    let mut prev = node.prev_named_sibling();
    while let Some(p) = prev {
        match RustKind::of(p) {
            RustKind::AttributeItem => {
                let c: String = text(p, src).split_whitespace().collect();
                let benign = [
                    "#[inline",
                    "#[must_use",
                    "#[doc",
                    "#[allow(",
                    "#[expect(",
                    "#[cfg(",
                ];
                if !benign.iter().any(|b| c.starts_with(b)) {
                    return true;
                }
            }
            RustKind::LineComment | RustKind::BlockComment => {}
            _ => break,
        }
        prev = p.prev_named_sibling();
    }
    false
}

/// Remember `name` as written under a `#[cfg(..)]`.
fn note_cfg_item(node: Node, src: &str, name: &str, out: &mut FileFacts) {
    let mut cfgs = Vec::new();
    cfg_attrs_above(node, src, &mut cfgs);
    if !cfgs.is_empty() {
        out.cfg_item_names.insert(name.to_string());
    }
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
        if matches!(
            RustKind::of(child),
            RustKind::FunctionItem | RustKind::ConstItem | RustKind::StaticItem
        ) && let Some(n) = child.child_by_field_name("name")
        {
            out.module_items
                .entry(path.clone())
                .or_default()
                .insert(text(n, src).to_string());
        }
        match RustKind::of(child) {
            RustKind::ModItem => {
                let Some(name) = child.child_by_field_name("name") else {
                    continue;
                };
                let mut cfgs = mod_cfgs.to_vec();
                cfg_attrs_above(child, src, &mut cfgs);
                cfgs.retain(|c| !is_plain_feature_cfg(c));
                note_cfg_item(child, src, text(name, src), out);
                let allows = allow_attr_above(child, src)
                    || child
                        .child_by_field_name("body")
                        .is_some_and(|b| has_inner_allow(b, src));
                if allows && !cfgs.iter().any(|c| c == ALLOW_MARK) {
                    cfgs.push(ALLOW_MARK.to_string());
                }
                bind_item(out, path, text(name, src));
                let mut mod_lints = lint_attrs_above(child, src);
                if let Some(b) = child.child_by_field_name("body") {
                    mod_lints.extend(lint_inner(b, src));
                    let mut at = path.clone();
                    at.push(text(name, src).to_string());
                    out.module_lints.insert(at, mod_lints);
                } else {
                    out.mod_decl_lints
                        .insert(text(name, src).to_string(), mod_lints);
                }
                out.child_mods
                    .entry(path.clone())
                    .or_default()
                    .insert(text(name, src).to_string());
                note_restricted_item(child, src, path, text(name, src), out);
                if let Some(body) = child.child_by_field_name("body") {
                    path.push(text(name, src).to_string());
                    walk_items(_tree, body, src, (&mut *path, &cfgs), out);
                    path.pop();
                } else {
                    cfgs.retain(|c| c != ALLOW_MARK);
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
                        if is_tracked_name(name) {
                            out.bindings
                                .entry(path.clone())
                                .or_default()
                                .insert(name.to_string(), p.clone());
                        }
                        if name != "*" && name != "_" {
                            out.module_items
                                .entry(path.clone())
                                .or_default()
                                .insert(name.to_string());
                            note_restricted_item(child, src, path, name, out);
                            note_cfg_item(child, src, name, out);
                        }
                    }
                    let is_pub = {
                        let mut cur = child.walk();
                        child
                            .children(&mut cur)
                            .any(|c| RustKind::of(c) == RustKind::VisibilityModifier)
                    };
                    out.use_paths
                        .entry(path.clone())
                        .or_default()
                        .extend(paths.iter().cloned());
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
                    note_restricted_item(child, src, path, &name, out);
                    note_cfg_item(child, src, &name, out);
                    match out.traits.entry(name) {
                        std::collections::hash_map::Entry::Vacant(v) => {
                            v.insert(facts);
                        }
                        std::collections::hash_map::Entry::Occupied(mut o) => {
                            let t = o.get_mut();
                            t.methods.extend(facts.methods);
                            t.by_value_self.extend(facts.by_value_self);
                            t.signatures.extend(facts.signatures);
                            t.lints.extend(facts.lints);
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
                    note_restricted_item(child, src, path, text(name, src), out);
                    note_cfg_item(child, src, text(name, src), out);
                }
            }
            RustKind::MacroDefinition => {
                if let Some(name) = child.child_by_field_name("name") {
                    note_cfg_item(child, src, text(name, src), out);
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
                    note_restricted_item(child, src, path, text(name, src), out);
                    note_cfg_item(child, src, text(name, src), out);
                    if RustKind::of(child) == RustKind::EnumItem {
                        out.enums
                            .entry(text(name, src).to_string())
                            .or_default()
                            .extend(enum_variants(child, src));
                    }
                }
            }
            RustKind::ExternCrateDeclaration => {
                let bound = child
                    .child_by_field_name("alias")
                    .or_else(|| child.child_by_field_name("name"));
                if let Some(b) = bound
                    && is_tracked_name(text(b, src))
                {
                    out.bindings
                        .entry(path.clone())
                        .or_default()
                        .insert(text(b, src).to_string(), compact(text(child, src)));
                }
            }
            RustKind::MacroInvocation | RustKind::ExpressionStatement => {
                let mac = if RustKind::of(child) == RustKind::MacroInvocation {
                    Some(child)
                } else {
                    child
                        .named_child(0)
                        .filter(|c| RustKind::of(*c) == RustKind::MacroInvocation)
                };
                let name = mac
                    .and_then(|m| m.child_by_field_name("macro"))
                    .map(|m| text(m, src));
                if let Some(name) = name
                    && !ITEM_MACROS_KNOWN_BENIGN.contains(&name)
                {
                    out.item_macro_modules.insert(path.clone());
                }
            }
            _ => {}
        }
    }
}

/// Item-position macros that never declare names the body could see.
const ITEM_MACROS_KNOWN_BENIGN: &[&str] = &["thread_local", "compile_error"];

/// Names whose resolution a module can change under a body: the std prelude, the crates `std`,
/// `core` and `alloc`, and the primitive types.
pub(crate) fn is_tracked_name(name: &str) -> bool {
    SHADOWABLE.contains(&name)
        || matches!(name, "std" | "core" | "alloc")
        || PRIMITIVES.contains(&name)
}

fn enum_variants(item: Node, src: &str) -> Vec<String> {
    let Some(body) = item.child_by_field_name("body") else {
        return Vec::new();
    };
    let mut cur = body.walk();
    body.named_children(&mut cur)
        .filter(|v| RustKind::of(*v) == RustKind::EnumVariant)
        .filter_map(|v| v.child_by_field_name("name"))
        .map(|n| text(n, src).to_string())
        .collect()
}

/// Records an item declared in a module under a tracked name (`type Result<T> = ..`).
fn bind_item(out: &mut FileFacts, path: &[String], name: &str) {
    if is_tracked_name(name) {
        out.bindings
            .entry(path.to_vec())
            .or_default()
            .insert(name.to_string(), "<item>".to_string());
    }
}

fn compact(s: &str) -> String {
    s.split_whitespace().collect()
}

/// The scope that can name an item written in module `path`; `None` for `pub`/`pub(crate)`,
/// reachable from any module of the crate.
fn visibility_from_text(vis: Option<&str>, path: &[String]) -> Option<Visibility> {
    let Some(vis) = vis else {
        return Some(Visibility::Module(path.to_vec()));
    };
    match vis {
        "pub" | "pub(crate)" => None,
        "pub(super)" => Some(Visibility::Parent(path.to_vec())),
        v => match v.strip_prefix("pub(in").and_then(|r| r.strip_suffix(')')) {
            Some(p) => {
                let segs: Vec<String> = p.split("::").map(str::to_string).collect();
                match segs.first().map(String::as_str) {
                    Some("crate") => Some(Visibility::Path(segs[1..].to_vec())),
                    Some("super") => Some(Visibility::Parent(path.to_vec())),
                    Some("self") => Some(Visibility::Module(path.to_vec())),
                    _ => Some(Visibility::Path(segs)),
                }
            }
            None => Some(Visibility::Module(path.to_vec())),
        },
    }
}

fn visibility_of(item: Node, src: &str, path: &[String]) -> Option<Visibility> {
    let mut cur = item.walk();
    let vis = item
        .children(&mut cur)
        .find(|c| RustKind::of(*c) == RustKind::VisibilityModifier)
        .map(|v| compact(text(v, src)));
    visibility_from_text(vis.as_deref(), path)
}

/// Records a module-level item that only part of the crate can name.
fn note_restricted_item(item: Node, src: &str, path: &[String], name: &str, out: &mut FileFacts) {
    if let Some(v) = visibility_of(item, src, path) {
        out.restricted_items.push((name.to_string(), v));
    }
}

/// Records the restricted fields of a struct (named fields, and tuple fields by index).
fn struct_members(item: Node, src: &str, path: &[String], out: &mut FileFacts) {
    let Some(body) = item.child_by_field_name("body") else {
        return;
    };
    let mut cur = body.walk();
    let mut index = 0usize;
    let mut pending: Option<String> = None;
    for c in body.named_children(&mut cur) {
        match RustKind::of(c) {
            RustKind::FieldDeclaration => {
                if let Some(n) = c.child_by_field_name("name")
                    && let Some(v) = visibility_of(c, src, path)
                {
                    out.restricted_members.push((text(n, src).to_string(), v));
                }
            }
            RustKind::VisibilityModifier => pending = Some(compact(text(c, src))),
            RustKind::AttributeItem | RustKind::LineComment | RustKind::BlockComment => {}
            _ => {
                if let Some(v) = visibility_from_text(pending.take().as_deref(), path) {
                    out.restricted_members.push((index.to_string(), v));
                }
                index += 1;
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
            && let Some(v) = visibility_of(m, src, path)
        {
            out.restricted_members.push((text(n, src).to_string(), v));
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

/// A generator marker in the first lines of a `//`, `/* */`, `*` or `#` comment: `@generated`,
/// `automatically generated`, `auto-generated`, `DO NOT EDIT`, `Code generated`, or a generator's
/// name (prost, bindgen, tonic, protobuf). Wider than `is_generated_rust`, which other checks share.
pub(crate) fn looks_generated(source: &str) -> bool {
    const MARKERS: &[&str] = &[
        "@generated",
        "automatically generated",
        "auto-generated",
        "autogenerated",
        "auto generated",
        "generated by",
        "is generated",
        "was generated",
        "do not edit",
        "code generated",
        "prost",
        "bindgen",
        "tonic",
        "protobuf",
    ];
    source.lines().take(10).any(|line| {
        let t = line.trim_start();
        ["//", "/*", "*", "#"].iter().any(|c| t.starts_with(c)) && {
            let lower = t.to_ascii_lowercase();
            MARKERS.iter().any(|m| lower.contains(m))
        }
    })
}

/// Whether a `use` path starts outside the crate: anything but `crate::`, `self::` and `super::`
/// (std, core, alloc, an external crate, or a 2018 relative path, which is not told apart).
pub(crate) fn path_is_foreign(path: &str) -> bool {
    let bare = path.split(" as ").next().unwrap_or(path);
    !matches!(bare.split("::").next(), Some("crate" | "self" | "super"))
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
        lints: lint_attrs_above(item, src),
        ..TraitFacts::default()
    };
    if has_where_clause(item) {
        facts.lints.insert(WHERE_TRAIT.to_string());
    }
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
                let sig_end = m
                    .child_by_field_name("body")
                    .map_or(m.end_byte(), |b| b.start_byte());
                facts.signatures.insert(
                    name.clone(),
                    compact(
                        src[m.start_byte()..sig_end]
                            .trim_end()
                            .trim_end_matches(';'),
                    ),
                );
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
    let mut impl_cfgs: Vec<String> = mod_cfgs
        .iter()
        .filter(|c| *c != ALLOW_MARK)
        .cloned()
        .collect();
    let impl_allows = mod_cfgs.iter().any(|c| c == ALLOW_MARK) || allow_attr_above(impl_item, src);
    let mut impl_lints = lint_attrs_above(impl_item, src);
    impl_lints.extend(impl_where_markers(impl_item, src, &generics));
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
        let mut facts = method_facts(m, block, src, &generics, cfgs.join(","), path.to_vec());
        facts.allows_lints = impl_allows || allow_attr_above(m, src);
        facts.lints = impl_lints.clone();
        facts.lints.extend(lint_attrs_above(m, src));
        facts.other_attrs = has_behavioral_attr(impl_item, src) || has_behavioral_attr(m, src);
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

pub(crate) const STD_MACROS: &[&str] = &[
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

/// How often each lowercase name is bound in `n` (parameters, `let`, patterns, closure
/// parameters, nested functions): a name bound once is unambiguous.
fn count_bindings(n: Node, src: &str, counts: &mut HashMap<String, usize>) {
    let mut bump = |p: Node| {
        let mut ls = Vec::new();
        leaves(p, &mut ls);
        for l in ls {
            if matches!(
                RustKind::of(l),
                RustKind::Identifier | RustKind::ShorthandFieldIdentifier
            ) && text(l, src).starts_with(|c: char| c.is_lowercase() || c == '_')
            {
                *counts.entry(text(l, src).to_string()).or_default() += 1;
            }
        }
    };
    match RustKind::of(n) {
        RustKind::LetDeclaration
        | RustKind::Parameter
        | RustKind::ForExpression
        | RustKind::LetCondition
        | RustKind::MatchArm => {
            if let Some(p) = n.child_by_field_name("pattern") {
                bump(p);
            }
        }
        RustKind::ClosureParameters => bump(n),
        RustKind::FunctionItem if n.parent().is_some_and(|p| !is_impl_body(p)) => {
            if let Some(name) = n.child_by_field_name("name") {
                *counts.entry(text(name, src).to_string()).or_default() += 1;
            }
        }
        _ => {}
    }
    let mut cur = n.walk();
    for c in n.children(&mut cur) {
        count_bindings(c, src, counts);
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
    let mut body_bound = HashSet::new();
    collect_locals(block, src, &mut body_bound);
    let mut counts = HashMap::new();
    count_bindings(m, src, &mut counts);
    let mut params = HashSet::new();
    if let Some(ps) = m.child_by_field_name("parameters") {
        pattern_locals(ps, src, &mut params);
    }
    let top_lets: Vec<(String, usize)> = {
        let mut cur = block.walk();
        block
            .named_children(&mut cur)
            .filter(|c| RustKind::of(*c) == RustKind::LetDeclaration)
            .filter_map(|c| {
                let p = c.child_by_field_name("pattern")?;
                let mut ls = Vec::new();
                leaves(p, &mut ls);
                let names: Vec<&str> = ls
                    .iter()
                    .filter(|l| RustKind::of(**l) == RustKind::Identifier)
                    .map(|l| text(*l, src))
                    .collect();
                (names.len() == 1).then(|| (names[0].to_string(), c.end_byte()))
            })
            .collect()
    };
    // A name a macro may mention: a parameter, or a top-level `let` before the use, bound only once
    // in the whole method.
    let allowed = |name: &str, pos: usize| {
        counts.get(name) == Some(&1)
            && (params.contains(name) || top_lets.iter().any(|(n, end)| n == name && *end <= pos))
    };
    let mut callees: HashSet<String> = HashSet::new();
    let mut declares_item = false;
    let mut unknown_macro = false;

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
    let mut crate_path_names = BTreeSet::new();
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
            RustKind::Identifier
                | RustKind::TypeIdentifier
                | RustKind::FieldIdentifier
                | RustKind::PrimitiveType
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
                if let Some(first) = ls.first() {
                    callees.insert(text(*first, src).to_string());
                }
                if ls.first().is_some_and(|f| text(*f, src) == "crate") {
                    crate_path_names.extend(
                        ls[1..]
                            .iter()
                            .filter(|l| {
                                matches!(
                                    RustKind::of(**l),
                                    RustKind::Identifier | RustKind::TypeIdentifier
                                )
                            })
                            .map(|l| text(*l, src).to_string()),
                    );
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
                        unknown_macro = true;
                    }
                    invoked_macros.insert(last.to_string());
                    uses_write_macro |= matches!(last, "write" | "writeln");
                }
            }
            RustKind::CallExpression => {
                if let Some(f) = n.child_by_field_name("function")
                    && RustKind::of(f) == RustKind::Identifier
                {
                    callees.insert(text(f, src).to_string());
                }
                if let Some(m) = called_method(n, src).or_else(|| primitive_path_call(n, src)) {
                    called_methods.insert(m.to_string());
                }
            }
            RustKind::FieldExpression => {
                if let Some(f) = n.child_by_field_name("field") {
                    members_used.insert(text(f, src).to_string());
                }
            }
            RustKind::FunctionItem
            | RustKind::StaticItem
            | RustKind::ConstItem
            | RustKind::StructItem
            | RustKind::EnumItem
            | RustKind::UnionItem
            | RustKind::TypeItem
            | RustKind::TraitItem
            | RustKind::ImplItem
            | RustKind::ModItem
            | RustKind::UseDeclaration => declares_item = true,
            RustKind::TokenTree => {
                for name in format_captures(n, src) {
                    mentions.insert(name.clone());
                    body_mentions.insert(name.clone());
                    if name == "self" {
                        names_self = true;
                    } else if is_all_caps(&name) && !fn_generics.contains(&name) {
                        names_constant = true;
                        uses_impl_generic |= impl_generics.contains(&name);
                    } else if !allowed(&name, n.start_byte()) {
                        names_free_item = true;
                    }
                }
                if !in_attribute(n) && macro_tokens_hazard(n, src, &allowed) {
                    names_free_item = true;
                }
                token_tree_members(n, src, &mut called_methods, &mut members_used);
                token_tree_macros(n, src, &mut invoked_macros);
                uses_write_macro |=
                    invoked_macros.contains("write") || invoked_macros.contains("writeln");
                token_tree_crate_paths(n, src, &mut crate_path_names);
            }
            _ => {}
        }
        let mut cur = n.walk();
        for c in n.children(&mut cur) {
            stack.push(c);
        }
    }

    // A name bound in the body and also called or used as a path head: which of the binding and a
    // module's function the call means depends on scope and glob imports.
    if body_bound.iter().any(|n| callees.contains(n)) {
        names_free_item = true;
    }
    let casts_fn_pointer = body_leaves
        .windows(2)
        .any(|w| text(w[0], src) == "as" && text(w[1], src) == "fn")
        || declares_item
        || invoked_macros.contains("thread_local");
    let local_name_uses: BTreeSet<String> = body_leaves
        .iter()
        .filter(|l| RustKind::of(**l) == RustKind::Identifier && locals.contains(text(**l, src)))
        .map(|l| text(*l, src).to_string())
        .collect();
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
        unknown_macro,
        crate_path_names,
        uses_write_macro,
        module_imports: BTreeSet::new(),
        prelude_bindings: BTreeMap::new(),
        mentions,
        body_mentions,
        local_name_uses,
        casts_fn_pointer,
        lints: BTreeSet::new(),
        other_attrs: false,
        allows_lints: false,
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
        if i == 0 || text(kids[i - 1], src) != "." {
            continue;
        }
        // `w.0` and, lexed as one float, `w.0.1`: tuple-field indices.
        if matches!(
            RustKind::of(*k),
            RustKind::IntegerLiteral | RustKind::FloatLiteral
        ) {
            let t = text(*k, src);
            let digits = t
                .split('.')
                .map(|d| d.trim_end_matches(|c: char| c.is_alphabetic() || c == '_'));
            used.extend(
                digits
                    .filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
                    .map(str::to_string),
            );
            continue;
        }
        if RustKind::of(*k) != RustKind::Identifier {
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
        if RustKind::of(w[0]) == RustKind::Identifier && text(w[1], src) == "!" {
            into.insert(name.to_string());
        }
    }
}

/// `crate :: a :: b` in a macro's bare tokens.
fn token_tree_crate_paths(tt: Node, src: &str, into: &mut BTreeSet<String>) {
    let mut cur = tt.walk();
    let kids: Vec<Node> = tt.children(&mut cur).collect();
    for (i, k) in kids.iter().enumerate() {
        if text(*k, src) != "crate" || kids.get(i + 1).map(|n| text(*n, src)) != Some("::") {
            continue;
        }
        let mut j = i + 2;
        while let Some(n) = kids.get(j) {
            if RustKind::of(*n) != RustKind::Identifier {
                break;
            }
            into.insert(text(*n, src).to_string());
            if kids.get(j + 1).map(|n| text(*n, src)) != Some("::") {
                break;
            }
            j += 2;
        }
    }
}

/// Macros whose first string literal is a format string that can capture names inline.
const FORMAT_MACROS: &[&str] = &[
    "format",
    "print",
    "println",
    "eprint",
    "eprintln",
    "write",
    "writeln",
    "panic",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "unreachable",
    "todo",
    "unimplemented",
    "format_args",
    "log",
    "trace",
    "debug",
    "info",
    "warn",
    "error",
    "event",
    "span",
    "trace_span",
    "debug_span",
    "info_span",
    "warn_span",
    "error_span",
    "bail",
    "anyhow",
    "ensure",
];

/// The name of the macro whose argument tokens `tt` are (`println` for `println!(..)`, also when
/// nested in another macro's tokens).
fn macro_name_of(tt: Node, src: &str) -> Option<String> {
    let parent = tt.parent()?;
    let mac = if RustKind::of(parent) == RustKind::MacroInvocation {
        parent.child_by_field_name("macro")?
    } else {
        let bang = tt.prev_sibling().filter(|b| text(*b, src) == "!")?;
        bang.prev_sibling()?
    };
    let t = text(mac, src);
    Some(t.rsplit("::").next().unwrap_or(t).to_string())
}

/// Names a format macro's string literals capture inline (`"{LIM}"`, `"{m:>W$}"`, `"{self:?}"`).
/// Positional `{0}`/`{}` and `name = value` arguments capture nothing.
fn format_captures(tt: Node, src: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    if !macro_name_of(tt, src).is_some_and(|m| FORMAT_MACROS.contains(&m.as_str())) {
        return names;
    }
    let mut cur = tt.walk();
    let kids: Vec<Node> = tt.children(&mut cur).collect();
    for k in &kids {
        if matches!(
            RustKind::of(*k),
            RustKind::StringLiteral | RustKind::RawStringLiteral
        ) {
            format_string_captures(text(*k, src), &mut names);
        }
    }
    for (i, k) in kids.iter().enumerate() {
        if kids.get(i + 1).map(|n| text(*n, src)) == Some("=") {
            names.remove(text(*k, src));
        }
    }
    names
}

fn is_plain_ident(s: &str) -> bool {
    s.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// The identifiers a format string's `{..}` placeholders capture: the argument before `:`, and any
/// `name$` width or precision in the spec; `{{` and `}}` are escapes.
fn format_string_captures(lit: &str, into: &mut BTreeSet<String>) {
    let chars: Vec<char> = lit.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' if chars.get(i + 1) == Some(&'{') => i += 2,
            '}' if chars.get(i + 1) == Some(&'}') => i += 2,
            '{' => {
                let Some(len) = chars[i + 1..].iter().position(|c| *c == '}') else {
                    break;
                };
                let inner: String = chars[i + 1..i + 1 + len].iter().collect();
                let (arg, spec) = inner.split_once(':').unwrap_or((inner.as_str(), ""));
                if is_plain_ident(arg.trim()) {
                    into.insert(arg.trim().to_string());
                }
                let spec_chars: Vec<char> = spec.chars().collect();
                for (j, c) in spec_chars.iter().enumerate() {
                    if *c != '$' {
                        continue;
                    }
                    let start = spec_chars[..j]
                        .iter()
                        .rposition(|c| !(c.is_alphanumeric() || *c == '_'))
                        .map_or(0, |p| p + 1);
                    let name: String = spec_chars[start..j].iter().collect();
                    if is_plain_ident(&name) {
                        into.insert(name);
                    }
                }
                i += len + 2;
            }
            _ => i += 1,
        }
    }
}

fn in_attribute(n: Node) -> bool {
    let mut cur = n.parent();
    while let Some(p) = cur {
        if matches!(
            RustKind::of(p),
            RustKind::AttributeItem | RustKind::InnerAttributeItem | RustKind::Attribute
        ) {
            return true;
        }
        cur = p.parent();
    }
    false
}

/// Keywords that cannot name an item in any edition: the only words a macro's arguments may
/// contain besides the method's own parameters and bindings.
const HARD_KEYWORDS: &[&str] = &[
    "as", "if", "else", "match", "while", "loop", "in", "return", "break", "continue", "true",
    "false",
];

/// Whether a macro's arguments may name anything but literals, operators, keywords and the
/// method's own parameters and earlier top-level bindings. They are bare tokens that this does
/// not parse, so any other word (a call, a constant, `Some`, a std path, a nested macro, a name
/// the macro's own `let`/closure binds, `default`/`union`/`gen` and the edition-dependent
/// keywords, which are real function names in older editions) may resolve per module.
fn macro_tokens_hazard(tt: Node, src: &str, allowed: &dyn Fn(&str, usize) -> bool) -> bool {
    let format_family = macro_name_of(tt, src).is_some_and(|m| FORMAT_MACROS.contains(&m.as_str()));
    let mut cur = tt.walk();
    let kids: Vec<Node> = tt.children(&mut cur).collect();
    for (i, k) in kids.iter().enumerate() {
        let t = text(*k, src);
        if matches!(
            RustKind::of(*k),
            RustKind::StringLiteral
                | RustKind::RawStringLiteral
                | RustKind::CharLiteral
                | RustKind::IntegerLiteral
                | RustKind::FloatLiteral
                | RustKind::BooleanLiteral
                | RustKind::TokenTree
                | RustKind::Lifetime
        ) || !t.starts_with(|c: char| c.is_alphabetic() || c == '_')
        {
            continue;
        }
        let prev = i.checked_sub(1).map(|j| text(kids[j], src));
        let next = kids.get(i + 1).map(|n| text(*n, src));
        if matches!(prev, Some("." | "::")) {
            continue;
        }
        if t == "super" && next == Some("::") {
            return true;
        }
        if HARD_KEYWORDS.contains(&t) || allowed(t, k.start_byte()) {
            continue;
        }
        // `name = value` in a format macro's arguments.
        if format_family && prev == Some(",") && next == Some("=") {
            continue;
        }
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(src: &str) -> FileFacts {
        analyse(src).expect("parses")
    }

    fn only_method(f: &FileFacts) -> &MethodFacts {
        assert_eq!(f.methods.len(), 1);
        f.methods.values().next().unwrap()
    }

    #[test]
    fn visibility_covers_every_restricted_form() {
        let m = vec!["a".to_string(), "b".to_string()];
        let v = |t: Option<&str>| visibility_from_text(t, &m);
        assert_eq!(v(Some("pub")), None);
        assert_eq!(v(Some("pub(crate)")), None);
        assert_eq!(v(None), Some(Visibility::Module(m.clone())));
        assert_eq!(v(Some("pub(self)")), Some(Visibility::Module(m.clone())));
        assert_eq!(v(Some("pub(super)")), Some(Visibility::Parent(m.clone())));
    }

    #[test]
    fn visibility_reads_whitespace_stripped_in_paths() {
        let m = vec!["a".to_string()];
        let v = |t: &str| visibility_from_text(Some(t), &m);
        assert_eq!(
            v("pub(incrate::x::y)"),
            Some(Visibility::Path(vec!["x".into(), "y".into()]))
        );
        assert_eq!(v("pub(insuper)"), Some(Visibility::Parent(m.clone())));
        assert_eq!(v("pub(inself)"), Some(Visibility::Module(m.clone())));
        assert_eq!(
            v("pub(inx::y)"),
            Some(Visibility::Path(vec!["x".into(), "y".into()]))
        );
    }

    #[test]
    fn tracked_names_are_the_prelude_the_std_crates_and_primitives() {
        for n in ["Vec", "drop", "std", "core", "alloc", "u8", "str", "f64"] {
            assert!(is_tracked_name(n), "{n}");
        }
        for n in ["util", "Foo", "crate", "fmt"] {
            assert!(!is_tracked_name(n), "{n}");
        }
    }

    #[test]
    fn records_bindings_for_items_mods_imports_and_extern_crates() {
        let f = facts(
            "pub struct Vec;\npub mod core {}\nuse std::fmt::Result;\nextern crate alloc;\nuse x::y as std;\nmod util;\n",
        );
        let b = &f.bindings[&Vec::<String>::new()];
        assert_eq!(b["Vec"], "<item>");
        assert_eq!(b["core"], "<item>");
        assert_eq!(b["Result"], "std::fmt::Result");
        assert_eq!(b["alloc"], "externcratealloc;");
        assert_eq!(b["std"], "x::y as std");
        assert!(!b.contains_key("util"));
    }

    #[test]
    fn records_restricted_items_with_their_scope() {
        let f = facts(
            "fn a() {}\npub fn b() {}\npub(crate) fn c() {}\npub(super) struct D;\nmod inner {\n    pub(in crate::x) fn e() {}\n    use std::fmt::Write;\n    pub use std::io::Read;\n}\n",
        );
        let names: Vec<(&str, &Visibility)> = f
            .restricted_items
            .iter()
            .map(|(n, v)| (n.as_str(), v))
            .collect();
        let root = Visibility::Module(vec![]);
        assert!(names.contains(&("a", &root)));
        assert!(names.contains(&("D", &Visibility::Parent(vec![]))));
        assert!(names.contains(&("inner", &root)), "a private module");
        assert!(names.contains(&("e", &Visibility::Path(vec!["x".into()]))));
        assert!(
            names.contains(&("Write", &Visibility::Module(vec!["inner".into()]))),
            "private use"
        );
        for public in ["b", "c", "Read"] {
            assert!(!names.iter().any(|(n, _)| *n == public), "{public}");
        }
    }

    #[test]
    fn records_restricted_fields_and_inherent_methods_with_their_scope() {
        let f = facts(
            "mod m {\n    pub struct P { x: u32, pub(super) y: u32, pub z: u32, pub(crate) w: u32 }\n    pub struct T(u8, pub u8, pub(super) u8);\n    impl P { fn a(&self) {} pub fn b(&self) {} pub(in crate::m) fn c(&self) {} }\n}\n",
        );
        let m = vec!["m".to_string()];
        let has = |n: &str, v: Visibility| f.restricted_members.contains(&(n.to_string(), v));
        assert!(has("x", Visibility::Module(m.clone())));
        assert!(has("y", Visibility::Parent(m.clone())));
        assert!(
            has("0", Visibility::Module(m.clone())),
            "private tuple field 0"
        );
        assert!(has("2", Visibility::Parent(m.clone())));
        assert!(has("a", Visibility::Module(m.clone())));
        assert!(has("c", Visibility::Path(m.clone())));
        for public in ["z", "w", "1", "b"] {
            assert!(
                !f.restricted_members.iter().any(|(n, _)| n == public),
                "{public}"
            );
        }
    }

    #[test]
    fn records_item_position_macros_except_known_benign_ones() {
        let f = facts(
            "mod a { shadow!(); }\nmod b { thread_local! { static X: u8 = 1; } }\nmod c { compile_error!(\"x\"); }\nfn g() { local!(); }\nimpl_all!(u8);\n",
        );
        assert!(f.item_macro_modules.contains(&vec!["a".to_string()]));
        assert!(
            f.item_macro_modules.contains(&Vec::<String>::new()),
            "root `impl_all!`"
        );
        assert!(!f.item_macro_modules.contains(&vec!["b".to_string()]));
        assert!(!f.item_macro_modules.contains(&vec!["c".to_string()]));
        assert_eq!(
            f.item_macro_modules.len(),
            2,
            "a macro inside a function is not an item"
        );
    }

    #[test]
    fn records_enum_variants_and_child_modules() {
        let f =
            facts("pub enum Opt { None, Some(u8), Two { a: u8 } }\nmod x;\nmod y { mod z {} }\n");
        assert_eq!(
            f.enums["Opt"].iter().cloned().collect::<Vec<_>>(),
            ["None", "Some", "Two"]
        );
        let root: HashSet<String> = ["x", "y"].into_iter().map(String::from).collect();
        assert_eq!(f.child_mods[&Vec::<String>::new()], root);
        assert!(f.child_mods[&vec!["y".to_string()]].contains("z"));
    }

    #[test]
    fn collects_crate_path_names_and_macros_from_bodies() {
        let f = facts(
            "impl T for A {\n    fn m(&self) -> u32 {\n        let a = crate::x::y::helper(1);\n        let b: crate::x::Ty = Default::default();\n        let c = vec![crate::z::w(2)];\n        let d = other!(3);\n        a + c.len() as u32\n    }\n}\n",
        );
        let m = only_method(&f);
        for n in ["x", "y", "helper", "Ty", "z", "w"] {
            assert!(
                m.crate_path_names.contains(n),
                "{n}: {:?}",
                m.crate_path_names
            );
        }
        assert!(!m.crate_path_names.contains("crate"));
        assert!(!m.crate_path_names.contains("other"));
        assert!(
            m.invoked_macros.contains("vec"),
            "std macros are recorded too"
        );
        assert!(m.invoked_macros.contains("other"));
    }

    #[test]
    fn primitive_types_are_mentions() {
        let f = facts(
            "impl T for A {\n    fn m(&self) -> u32 {\n        let x: u8 = 1;\n        x.into()\n    }\n}\n",
        );
        let m = only_method(&f);
        assert!(m.body_mentions.contains("u8"));
        assert!(m.mentions.contains("u32"), "signature primitives too");
    }

    fn captured(lit: &str) -> Vec<String> {
        let mut out = BTreeSet::new();
        format_string_captures(lit, &mut out);
        out.into_iter().collect()
    }

    #[test]
    fn format_strings_capture_arguments_and_width_names_only() {
        assert_eq!(captured(r#""over {LIM}""#), ["LIM"]);
        assert_eq!(captured(r#""{a} {b:?} {c:#x}""#), ["a", "b", "c"]);
        assert_eq!(captured(r#""{m:>W$}""#), ["W", "m"]);
        assert_eq!(captured(r#""{m:>width$.prec$}""#), ["m", "prec", "width"]);
        assert_eq!(captured(r#""{self:?}""#), ["self"]);
        assert_eq!(captured(r#""{x:>1$}""#), ["x"]);
        assert_eq!(
            captured(r#""{0} {} {:?} {:5} {:>1$}""#),
            Vec::<String>::new()
        );
        assert_eq!(captured(r#""{{LIM}} {{{tag}}}""#), ["tag"]);
        assert_eq!(captured(r#""{ a }""#), ["a"]);
        assert_eq!(captured(r#""unclosed {tag""#), Vec::<String>::new());
    }

    #[test]
    fn captures_flow_into_the_guards_per_macro() {
        let body = |stmt: &str| {
            format!(
                "impl T for A {{\n    fn m(&self, p: u32) -> String {{\n        let m = 1u32;\n        {stmt}\n        m.to_string()\n    }}\n}}\n"
            )
        };
        let f = |stmt: &str| {
            let f = facts(&body(stmt));
            let m = only_method(&f);
            (m.names_constant, m.names_free_item, m.names_self)
        };
        assert_eq!(f("assert!(m > 0, \"{LIM}\");"), (true, false, false));
        assert_eq!(f("let _s = format!(\"{tag}\");"), (false, true, false));
        assert_eq!(f("let _s = format!(\"{self:?}\");"), (false, false, true));
        assert_eq!(f("let _s = format!(\"{m}{p}\");"), (false, false, false));
        assert_eq!(
            f("let _s = format!(\"{tag}\", tag = m);"),
            (false, false, false)
        );
        assert_eq!(f("let _s = std::format!(\"{tag}\");"), (false, true, false));
        assert_eq!(f("let _s = vec![\"{LIM}\"];"), (false, false, false));
        assert_eq!(
            f("let _s = vec![format!(\"{tag}\")];"),
            (false, true, false)
        );
        let generic = facts(
            "impl<const N: usize> T for A {\n    fn m(&self) -> String {\n        let m = 1u32;\n        let _s = format!(\"{N}\");\n        m.to_string()\n    }\n}\n",
        );
        assert!(only_method(&generic).uses_impl_generic);
    }

    #[test]
    fn super_in_a_macro_argument_is_a_free_path() {
        let f = |arg: &str| {
            let f = facts(&format!(
                "impl T for A {{\n    fn m(&self) -> String {{\n        let v = vec![{arg}];\n        v.len().to_string()\n    }}\n}}\n"
            ));
            only_method(&f).names_free_item
        };
        assert!(f("super::h(1)"));
        assert!(f("1, super::K"));
        assert!(!f("1u32"));
        assert!(f("std::cmp::max(1, 2)"), "a std path is judged free");
    }

    #[test]
    fn records_cfg_gated_names_allows_and_trait_signatures() {
        let f = facts(
            "#[cfg(feature = \"f\")]\nfn helper() {}\n#[cfg(unix)]\nuse std::os::unix::Foo;\nfn plain() {}\n#[cfg(test)]\nfn t() {}\npub trait Tr {\n    fn go(&self, count: u32) -> String where Self: Sized;\n}\n#[allow(dead_code)]\nimpl Tr for A {\n    fn go(&self, n: u32) -> String { String::new() }\n}\nimpl Tr for B {\n    #[expect(unused)]\n    fn go(&self, n: u32) -> String { String::new() }\n}\nimpl Tr for C {\n    fn go(&self, n: u32) -> String { String::new() }\n}\n",
        );
        assert!(f.cfg_item_names.contains("helper"));
        assert!(f.cfg_item_names.contains("Foo"));
        assert!(!f.cfg_item_names.contains("plain"));
        assert!(!f.cfg_item_names.contains("t"), "cfg(test) is not a gate");
        assert_eq!(
            f.traits["Tr"].signatures["go"],
            "fngo(&self,count:u32)->Stringwhere".to_string() + "Self:Sized"
        );
        let mut allows: Vec<bool> = f.methods.values().map(|m| m.allows_lints).collect();
        allows.sort();
        assert_eq!(allows, [false, true, true]);
    }

    #[test]
    fn module_level_allows_reach_the_methods_below() {
        let f = facts(
            "#[allow(unused)]\nmod a {\n    impl T for A {\n        fn m(&self) -> u8 { 1 }\n    }\n}\nmod b {\n    #![allow(dead_code)]\n    impl T for B {\n        fn m(&self) -> u8 { 1 }\n    }\n}\nmod c {\n    impl T for C {\n        fn m(&self) -> u8 { 1 }\n    }\n}\n",
        );
        let mut by_mod: Vec<(String, bool)> = f
            .methods
            .values()
            .map(|m| (m.module.join("::"), m.allows_lints))
            .collect();
        by_mod.sort();
        assert_eq!(
            by_mod,
            [("a".into(), true), ("b".into(), true), ("c".into(), false)]
        );
        let root = facts("#![allow(unused)]\nimpl T for A {\n    fn m(&self) -> u8 { 1 }\n}\n");
        assert!(only_method(&root).allows_lints);
    }

    fn macro_arg_is_free(arg: &str) -> bool {
        let f = facts(&format!(
            "impl T for A {{\n    fn m(&self, m: u32) -> String {{\n        let _v = vec![{arg}];\n        m.to_string()\n    }}\n}}\n"
        ));
        only_method(&f).names_free_item
    }

    #[test]
    fn every_unbound_identifier_in_macro_tokens_may_be_a_free_item() {
        for arg in [
            "!ok(m)",
            "h as usize",
            "h; 2",
            "&h as &dyn Fn(u32) -> u32",
            "m + max_v",
            "ok(m) && m > 1",
            "|x| x + zed",
            "mine!(m)",
            "vec![mine!(m)]",
            "m as u64",
            "(1..3).map(|x| x + m).count()",
            "{ let t = m; t }",
            "std::cmp::max(m, 1)",
            "format!(\"{m}\")",
            "Some(m)",
            "{ for i in 0..m { let _ = i; } 1 }",
            "S { a: 1 }.a",
            "String::new()",
            "vec![m]",
            "matches!(m, 1)",
        ] {
            assert!(macro_arg_is_free(arg), "{arg}");
        }
        for arg in ["m", "m; 2", "!m.is_power_of_two()", "m == m"] {
            assert!(!macro_arg_is_free(arg), "{arg}");
        }
    }

    #[test]
    fn locals_that_name_body_identifiers_are_recorded_for_the_module_item_check() {
        let f = facts(
            "fn zed() {}\nconst c: u32 = 1;\nstruct s;\nuse x::y::imported;\nmod inner { fn deep() {} }\nimpl T for A {\n    fn m(&self, p: u32) -> u32 {\n        let zed = zed();\n        let other = p;\n        zed + other\n    }\n}\n",
        );
        let m = only_method(&f);
        let uses: Vec<&str> = m.local_name_uses.iter().map(String::as_str).collect();
        assert_eq!(uses, ["other", "p", "zed"]);
        let root = &f.module_items[&Vec::<String>::new()];
        assert!(root.contains("zed") && root.contains("c") && root.contains("imported"));
        assert!(!root.contains("s"), "a struct is in the type namespace");
        assert!(!root.contains("inner"), "a module is in the type namespace");
        assert!(f.module_items[&vec!["inner".to_string()]].contains("deep"));
    }

    #[test]
    fn function_pointer_casts_are_recorded() {
        let f = |body: &str| {
            let f = facts(&format!(
                "impl T for A {{\n    fn m(&self) -> usize {{\n        {body}\n    }}\n}}\n"
            ));
            only_method(&f).casts_fn_pointer
        };
        assert!(f("let g = || 1; g as fn() -> i32 as usize"));
        assert!(!f("let n = 1u32; n as usize"));
    }
}
