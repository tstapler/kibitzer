//! Rust arm of ISP fat-interface detection: `isp-fat-interface-rust`. A trait with many
//! required methods whose in-repo consumers each call only a small slice of them is the
//! Interface Segregation signal (`docs/isp-fat-interface-false-positives.md`).
//!
//! Syntactic, like the Go checker: a *consumer* is a function whose parameter is typed
//! `&dyn Trait`, `Box<dyn Trait>`, `impl Trait` or a generic `T: Trait` (inline or in a
//! `where` clause, on the function or its `impl`). Only required methods (no default body)
//! count: a provided method costs an implementor nothing. A consumer that calls a provided
//! method, calls a method the trait does not declare (`clone`, `as_ref`), or hands the parameter
//! to anything other than a method call, is counted as using the whole trait, because it may reach any method that way.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Tree};

use crate::arch_model::{ArchModel, SymbolKind, SymbolNode};
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checker::{GrammarCache, Language};
use crate::checkers::rust_errors::{FindingParts, MessageBuilder};
use crate::config::ArchitectureConfig;
use crate::isp_fat_interface::{
    ISP_MAX_USAGE_FRACTION, ISP_MIN_CONSUMERS, ISP_MIN_INTERFACE_METHODS,
};
use crate::node_kind::RustKind;

const CHECK: &str = "isp-fat-interface-rust";

/// Pointer and container wrappers (matched on the last path segment) a parameter can hide a
/// trait object behind; a consumer reaching it through one is a consumer all the same.
const POINTER_WRAPPERS: &[&str] = &["Box", "Arc", "Rc", "Option", "Vec", "Pin"];

pub struct IspFatInterfaceRustChecker;

impl ArchModelChecker for IspFatInterfaceRustChecker {
    fn name(&self) -> &str {
        CHECK
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let traits = collect_traits(model);
        if traits.is_empty() {
            return Vec::new();
        }
        let usage = collect_usage(model, &traits);
        render(&traits, &usage)
    }
}

/// Reads and parses one Rust file. Not cached: each pass handles a file and drops it, so
/// memory stays bounded by one tree rather than every file with a function symbol.
fn parse_file(model: &ArchModel, file: &Path) -> Option<(String, Tree)> {
    let source = std::fs::read_to_string(model.repo_root.join(file))
        .or_else(|_| std::fs::read_to_string(file))
        .ok()?;
    // GrammarCache keys on language alone, so it must be fresh per file.
    let tree = GrammarCache::new().parse(Language::Rust, &source).ok()?;
    Some((source, tree))
}

struct TraitCandidate {
    id: String,
    name: String,
    file: PathBuf,
    line: usize,
    required: HashSet<String>,
    provided: HashSet<String>,
}

fn text<'a>(node: Node, source: &'a str) -> &'a str {
    &source[node.start_byte()..node.end_byte()]
}

fn is_rust_file(file: &Path) -> bool {
    file.extension().is_some_and(|e| e == "rs")
}

/// Symbols that satisfy `wanted`, grouped by file so each file is parsed once.
fn group_by_file(
    model: &ArchModel,
    wanted: impl Fn(&SymbolNode) -> bool,
) -> BTreeMap<&Path, Vec<(&SymbolNode, String)>> {
    let mut out: BTreeMap<&Path, Vec<(&SymbolNode, String)>> = BTreeMap::new();
    for pkg in model.packages.values() {
        let pkg_prefix = format!("{}::", pkg.path);
        for sym in &pkg.symbols {
            if !sym.is_test_code && is_rust_file(&sym.file) && wanted(sym) {
                out.entry(sym.file.as_path())
                    .or_default()
                    .push((sym, pkg_prefix.clone()));
            }
        }
    }
    out
}

fn collect_traits(model: &ArchModel) -> Vec<TraitCandidate> {
    let mut out = Vec::new();
    for (file, syms) in group_by_file(model, |s| s.kind == SymbolKind::Interface) {
        let Some((source, tree)) = parse_file(model, file) else {
            continue;
        };
        let index = index_items(tree.root_node(), &source);
        for (sym, _) in syms {
            let Some(node) = index.get(&(true, sym.line, sym.name.as_str())) else {
                continue;
            };
            let (required, provided) = declared_methods(*node, &source);
            if required.len() >= ISP_MIN_INTERFACE_METHODS {
                out.push(TraitCandidate {
                    id: sym.id.clone(),
                    name: sym.name.clone(),
                    file: sym.file.clone(),
                    line: sym.line,
                    required,
                    provided,
                });
            }
        }
    }
    out
}

/// `(required, provided)` method names declared directly in a trait body.
fn declared_methods(trait_item: Node, source: &str) -> (HashSet<String>, HashSet<String>) {
    let (mut required, mut provided) = (HashSet::new(), HashSet::new());
    let Some(body) = trait_item.child_by_field_name("body") else {
        return (required, provided);
    };
    let mut cursor = body.walk();
    for item in body.named_children(&mut cursor) {
        let set = match RustKind::of(item) {
            RustKind::FunctionSignatureItem => &mut required,
            RustKind::FunctionItem => &mut provided,
            _ => continue,
        };
        if let Some(name) = item.child_by_field_name("name") {
            set.insert(text(name, source).to_string());
        }
    }
    (required, provided)
}

/// `(is_trait, line, name)` -> item node, for every `fn` and `trait` item, in one tree walk.
fn index_items<'a, 's>(
    root: Node<'a>,
    source: &'s str,
) -> HashMap<(bool, usize, &'s str), Node<'a>> {
    let mut index = HashMap::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        let kind = RustKind::of(node);
        if matches!(kind, RustKind::FunctionItem | RustKind::TraitItem)
            && let Some(name) = node.child_by_field_name("name")
        {
            index.insert(
                (
                    kind == RustKind::TraitItem,
                    node.start_position().row + 1,
                    text(name, source),
                ),
                node,
            );
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
    index
}

/// Trait id -> per-consumer count of distinct required methods called.
fn collect_usage<'t>(
    model: &ArchModel,
    traits: &'t [TraitCandidate],
) -> HashMap<&'t str, Vec<usize>> {
    let mut by_name: HashMap<&str, Vec<&TraitCandidate>> = HashMap::new();
    for t in traits {
        by_name.entry(t.name.as_str()).or_default().push(t);
    }
    let all_traits = all_trait_ids(model);
    let local_segments = local_path_segments(model);
    let mut usage: HashMap<&str, Vec<usize>> = HashMap::new();
    let fns = group_by_file(model, |s| {
        matches!(s.kind, SymbolKind::Function | SymbolKind::Method)
    });
    for (file, syms) in fns {
        let Some((source, tree)) = parse_file(model, file) else {
            continue;
        };
        let index = index_items(tree.root_node(), &source);
        let external = external_imports(tree.root_node(), &source, &local_segments);
        for (sym, pkg_prefix) in syms {
            let Some(func) = index.get(&(false, sym.line, sym.name.as_str())) else {
                continue;
            };
            let Some(body) = func.child_by_field_name("body") else {
                continue;
            };
            // One consumer per (function, trait): union the methods across its parameters.
            let mut per_fn: HashMap<&str, HashSet<String>> = HashMap::new();
            for TypedParam {
                name: param,
                traits: trait_names,
                generic_names,
            } in trait_typed_params(*func, &source)
            {
                let calls = calls_on_param(body, &source, &param, &generic_names);
                for tn in trait_names {
                    let Some(bare) = local_trait_name(&tn, &external, &local_segments) else {
                        continue;
                    };
                    if let Some(t) = resolve(&by_name, &all_traits, bare, &pkg_prefix)
                        && let Some(used) = methods_reached(&calls, t)
                    {
                        per_fn.entry(t.id.as_str()).or_default().extend(used);
                    }
                }
            }
            for (id, used) in per_fn {
                usage.entry(id).or_default().push(used.len());
            }
        }
    }
    usage
}

/// How many of `t`'s required methods a consumer is taken to need; `None` when it neither
/// calls a method nor forwards the parameter (an unused or merely stored handle says nothing).
fn methods_reached(calls: &ParamCalls, t: &TraitCandidate) -> Option<HashSet<String>> {
    // A call that is not a declared trait method (`clone`, `as_ref`, a supertrait method) may hand
    // the handle on, so it counts as whole-trait use like any other forwarding.
    let hands_on = calls
        .methods
        .iter()
        .any(|m| !t.required.contains(m) && !t.provided.contains(m));
    let path_calls: HashSet<&String> = calls
        .path_methods
        .iter()
        .filter(|m| t.required.contains(*m) || t.provided.contains(*m))
        .collect();
    let calls_provided = calls
        .methods
        .iter()
        .chain(path_calls.iter().copied())
        .any(|m| t.provided.contains(m));
    if calls.forwarded || hands_on || calls_provided {
        return Some(t.required.clone());
    }
    let used: HashSet<String> = calls
        .methods
        .iter()
        .chain(path_calls.iter().copied())
        .filter(|m| t.required.contains(*m))
        .cloned()
        .collect();
    (!used.is_empty()).then_some(used)
}

/// Ids of every Rust trait by name, candidates or not: a same-named small trait makes a
/// bare name ambiguous even though it is never reported.
fn all_trait_ids(model: &ArchModel) -> HashMap<&str, Vec<&str>> {
    let mut out: HashMap<&str, Vec<&str>> = HashMap::new();
    for pkg in model.packages.values() {
        for sym in &pkg.symbols {
            if sym.kind == SymbolKind::Interface && is_rust_file(&sym.file) {
                out.entry(sym.name.as_str())
                    .or_default()
                    .push(sym.id.as_str());
            }
        }
    }
    out
}

/// Module, file-stem and crate names the repo defines, so `use store::Store` or
/// `use core_lib::Store` is not mistaken for an external crate.
fn local_path_segments(model: &ArchModel) -> HashSet<String> {
    let mut out: HashSet<String> = ["crate", "self", "super"].map(String::from).into();
    let mut seen_dirs: HashSet<PathBuf> = HashSet::new();
    for pkg in model.packages.values() {
        out.extend(
            pkg.path
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .filter(|s| !s.is_empty())
                .map(String::from),
        );
        // Cargo turns `-` into `_` in a crate's import name.
        out.extend(
            pkg.path
                .split(['/', '\\'])
                .filter(|s| s.contains('-'))
                .map(|s| s.replace('-', "_")),
        );
        let mut dir = PathBuf::from(&pkg.path);
        loop {
            if seen_dirs.insert(dir.clone()) {
                out.extend(cargo_crate_names(&model.repo_root.join(&dir)));
            }
            if !dir.pop() {
                break;
            }
        }
        for sym in &pkg.symbols {
            if let Some(stem) = sym.file.file_stem().and_then(|s| s.to_str()) {
                out.insert(stem.to_string());
            }
        }
    }
    out
}

/// Import names declared by `name = "..."` lines of `dir/Cargo.toml` (package and `[lib]`),
/// with `-` mapped to `_`; a crate's name can differ from its directory.
fn cargo_crate_names(dir: &Path) -> Vec<String> {
    let Ok(manifest) = std::fs::read_to_string(dir.join("Cargo.toml")) else {
        return Vec::new();
    };
    manifest
        .lines()
        .filter_map(|l| {
            let (key, value) = l.split_once('=')?;
            (key.trim() == "name").then(|| value.trim().trim_matches('"').replace('-', "_"))
        })
        .collect()
}

/// Names `use` declarations bind from a path whose first segment is not local to the repo.
fn external_imports(root: Node, source: &str, local: &HashSet<String>) -> HashSet<String> {
    let mut out = HashSet::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if RustKind::of(node) == RustKind::UseDeclaration {
            if let Some(arg) = node.child_by_field_name("argument") {
                use_bindings(arg, source, None, local, &mut out);
            }
        } else {
            let mut cursor = node.walk();
            stack.extend(node.children(&mut cursor));
        }
    }
    out
}

fn first_segment(path: &str) -> &str {
    path.split("::").next().unwrap_or(path).trim()
}

fn use_bindings(
    node: Node,
    source: &str,
    first: Option<&str>,
    local: &HashSet<String>,
    out: &mut HashSet<String>,
) {
    let mut bind = |first: &str, name: &str| {
        if !local.contains(first) {
            out.insert(name.to_string());
        }
    };
    match node.kind() {
        "scoped_identifier" => {
            let full = text(node, source);
            if let Some(name) = node.child_by_field_name("name") {
                bind(
                    first.unwrap_or_else(|| first_segment(full)),
                    text(name, source),
                );
            }
        }
        "identifier" | "type_identifier" => {
            let name = text(node, source);
            bind(first.unwrap_or(name), name);
        }
        "use_as_clause" => {
            let (path, alias) = (
                node.child_by_field_name("path"),
                node.child_by_field_name("alias"),
            );
            if let (Some(path), Some(alias)) = (path, alias) {
                let full = text(path, source);
                bind(
                    first.unwrap_or_else(|| first_segment(full)),
                    text(alias, source),
                );
            }
        }
        "scoped_use_list" => {
            if let (Some(path), Some(list)) = (
                node.child_by_field_name("path"),
                node.child_by_field_name("list"),
            ) {
                let seg = first.unwrap_or_else(|| first_segment(text(path, source)));
                use_bindings(list, source, Some(seg), local, out);
            }
        }
        "use_list" => {
            let mut cursor = node.walk();
            for c in node.named_children(&mut cursor) {
                use_bindings(c, source, first, local, out);
            }
        }
        _ => {}
    }
}

/// The bare trait name when `written` can refer to a trait of this repo, `None` for a path
/// rooted outside it (`tower::Handler`) or a name a `use` imports from outside it.
fn local_trait_name<'n>(
    written: &'n str,
    external: &HashSet<String>,
    local: &HashSet<String>,
) -> Option<&'n str> {
    match written.rsplit_once("::") {
        Some((path, name)) => local.contains(first_segment(path)).then_some(name),
        None => (!external.contains(written)).then_some(written),
    }
}

/// Same module directory first, otherwise only a crate-wide name no other trait shares.
/// Same-named non-candidate traits count toward ambiguity: without type resolution the
/// consumer may mean either one.
fn resolve<'a>(
    by_name: &HashMap<&str, Vec<&'a TraitCandidate>>,
    all_traits: &HashMap<&str, Vec<&str>>,
    name: &str,
    pkg_prefix: &str,
) -> Option<&'a TraitCandidate> {
    let candidates = by_name.get(name)?;
    let same_named = all_traits.get(name).map_or(0, Vec::len);
    let in_pkg = all_traits.get(name).map_or(0, |ids| {
        ids.iter().filter(|id| id.starts_with(pkg_prefix)).count()
    });
    match in_pkg {
        0 => (same_named == 1 && candidates.len() == 1).then(|| candidates[0]),
        1 => candidates
            .iter()
            .find(|t| t.id.starts_with(pkg_prefix))
            .copied(),
        _ => None,
    }
}

/// Generic parameter name -> trait names bounding it, from the function and its `impl`.
fn generic_bounds(func: Node, source: &str) -> HashMap<String, Vec<String>> {
    let mut bounds: HashMap<String, Vec<String>> = HashMap::new();
    let mut scope = Some(func);
    while let Some(n) = scope {
        if matches!(RustKind::of(n), RustKind::FunctionItem | RustKind::ImplItem) {
            add_declared_bounds(n, source, &mut bounds);
        }
        scope = n.parent();
    }
    bounds
}

fn add_declared_bounds(owner: Node, source: &str, bounds: &mut HashMap<String, Vec<String>>) {
    if let Some(params) = owner.child_by_field_name("type_parameters") {
        let mut cursor = params.walk();
        for p in params.named_children(&mut cursor) {
            let name = p
                .child_by_field_name("name")
                .or_else(|| p.child_by_field_name("left"));
            if let (Some(name), Some(b)) = (name, p.child_by_field_name("bounds")) {
                bounds
                    .entry(text(name, source).to_string())
                    .or_default()
                    .extend(bound_names(b, source));
            }
        }
    }
    let mut cursor = owner.walk();
    for child in owner.named_children(&mut cursor) {
        if RustKind::of(child) != RustKind::WhereClause {
            continue;
        }
        let mut inner = child.walk();
        for pred in child.named_children(&mut inner) {
            if let (Some(left), Some(b)) = (
                pred.child_by_field_name("left"),
                pred.child_by_field_name("bounds"),
            ) {
                bounds
                    .entry(text(left, source).to_string())
                    .or_default()
                    .extend(bound_names(b, source));
            }
        }
    }
}

/// Trait names in a `A + B<X>` bound list.
fn bound_names(node: Node, source: &str) -> Vec<String> {
    match RustKind::of(node) {
        RustKind::TypeIdentifier => vec![text(node, source).to_string()],
        // Keep the path (`tower::Handler`) so `resolve` can tell an external trait apart.
        RustKind::ScopedTypeIdentifier => node
            .child_by_field_name("name")
            .map(|n| {
                let path = node
                    .child_by_field_name("path")
                    .map(|p| format!("{}::", text(p, source)))
                    .unwrap_or_default();
                vec![format!("{path}{}", text(n, source))]
            })
            .unwrap_or_default(),
        RustKind::GenericType => node
            .child_by_field_name("type")
            .map(|t| bound_names(t, source))
            .unwrap_or_default(),
        RustKind::TraitBounds | RustKind::BoundedType => {
            let mut cursor = node.walk();
            node.named_children(&mut cursor)
                .flat_map(|c| bound_names(c, source))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// Trait names a parameter type reaches: `&dyn T`, `Box<dyn T>`, `impl T`, or a bounded generic.
fn type_traits(
    node: Node,
    source: &str,
    generics: &HashMap<String, Vec<String>>,
    out: &mut Vec<String>,
) {
    match RustKind::of(node) {
        RustKind::TypeIdentifier => {
            if let Some(b) = generics.get(text(node, source)) {
                out.extend(b.iter().cloned());
            }
        }
        RustKind::ReferenceType => {
            if let Some(t) = node.child_by_field_name("type") {
                type_traits(t, source, generics, out);
            }
        }
        // `dyn T + Send + 'a` is a bounded_type whose first operand is the dyn type; the
        // trailing auto-trait/lifetime operands carry no trait of interest.
        RustKind::BoundedType => {
            let mut cursor = node.walk();
            for c in node.named_children(&mut cursor) {
                if matches!(
                    RustKind::of(c),
                    RustKind::DynamicType | RustKind::AbstractType | RustKind::BoundedType
                ) {
                    type_traits(c, source, generics, out);
                }
            }
        }
        // `&(dyn T + Send)`: a parenthesized type parses as a one-element tuple.
        RustKind::TupleType if node.named_child_count() == 1 => {
            if let Some(t) = node.named_child(0) {
                type_traits(t, source, generics, out);
            }
        }
        RustKind::DynamicType | RustKind::AbstractType => {
            if let Some(t) = node.child_by_field_name("trait") {
                out.extend(bound_names(t, source));
            }
        }
        RustKind::GenericType => {
            let wrapper = node
                .child_by_field_name("type")
                .map(|t| last_segment(text(t, source)))
                .unwrap_or_default();
            if POINTER_WRAPPERS.contains(&wrapper)
                && let Some(args) = node.child_by_field_name("type_arguments")
            {
                let mut cursor = args.walk();
                for a in args.named_children(&mut cursor) {
                    type_traits(a, source, generics, out);
                }
            }
        }
        _ if node.kind() == "array_type" => {
            if let Some(t) = node.child_by_field_name("element") {
                type_traits(t, source, generics, out);
            }
        }
        _ => {}
    }
}

fn last_segment(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path).trim()
}

struct TypedParam {
    name: String,
    traits: Vec<String>,
    /// Generic parameters named in the type; `T::f()` on one reaches the bounding trait.
    generic_names: Vec<String>,
}

fn mentions_word(haystack: &str, word: &str) -> bool {
    haystack
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|w| w == word)
}

/// Every parameter that resolves to at least one trait.
fn trait_typed_params(func: Node, source: &str) -> Vec<TypedParam> {
    let Some(params) = func.child_by_field_name("parameters") else {
        return Vec::new();
    };
    let generics = generic_bounds(func, source);
    let mut out = Vec::new();
    let mut cursor = params.walk();
    for p in params.named_children(&mut cursor) {
        if RustKind::of(p) != RustKind::Parameter {
            continue;
        }
        let (Some(pat), Some(ty)) = (
            p.child_by_field_name("pattern"),
            p.child_by_field_name("type"),
        ) else {
            continue;
        };
        if RustKind::of(pat) != RustKind::Identifier {
            continue;
        }
        let mut names = Vec::new();
        type_traits(ty, source, &generics, &mut names);
        names.sort_unstable();
        names.dedup();
        if !names.is_empty() {
            let generic_names = generics
                .keys()
                .filter(|g| mentions_word(text(ty, source), g))
                .cloned()
                .collect();
            out.push(TypedParam {
                name: text(pat, source).to_string(),
                traits: names,
                generic_names,
            });
        }
    }
    out
}

struct ParamCalls {
    methods: HashSet<String>,
    /// Associated functions called through a generic name (`T::name()`, `<T as Tr>::f()`).
    path_methods: HashSet<String>,
    /// The parameter is used other than as a method-call receiver.
    forwarded: bool,
}

/// Method names called on `param` in `body`. A `let` that rebinds `param` counts as forwarding it:
/// the rebound name may carry any of the trait's methods, so the consumer is kept, not dropped.
fn calls_on_param(body: Node, source: &str, param: &str, generics: &[String]) -> ParamCalls {
    let mut calls = ParamCalls {
        methods: HashSet::new(),
        path_methods: HashSet::new(),
        forwarded: false,
    };
    let mut shadowed = false;
    scan_param(body, source, param, &mut calls, &mut shadowed);
    scan_generic_path_calls(body, source, generics, &mut calls);
    calls.forwarded |= shadowed;
    calls
}

/// Whether a `let` pattern binds exactly `name` (not a longer identifier containing it).
fn binds_name(pattern: Node, source: &str, name: &str) -> bool {
    if RustKind::of(pattern) == RustKind::Identifier && text(pattern, source) == name {
        return true;
    }
    let mut cursor = pattern.walk();
    pattern
        .children(&mut cursor)
        .any(|c| binds_name(c, source, name))
}

/// Records `T::f(..)` and `<T as Tr>::f(..)` calls for each generic `T` the parameter is typed by.
fn scan_generic_path_calls(root: Node, source: &str, generics: &[String], calls: &mut ParamCalls) {
    if generics.is_empty() {
        return;
    }
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        if RustKind::of(node) == RustKind::CallExpression
            && let Some(f) = node.child_by_field_name("function")
            && f.kind() == "scoped_identifier"
            && let (Some(path), Some(name)) =
                (f.child_by_field_name("path"), f.child_by_field_name("name"))
        {
            let written = text(path, source);
            let head = written
                .trim_start_matches('<')
                .split(" as ")
                .next()
                .unwrap_or(written)
                .trim_end_matches('>')
                .trim();
            if generics.iter().any(|g| g == head) {
                calls.path_methods.insert(text(name, source).to_string());
            }
        }
        let mut cursor = node.walk();
        stack.extend(node.children(&mut cursor));
    }
}

fn scan_param(node: Node, source: &str, param: &str, calls: &mut ParamCalls, shadowed: &mut bool) {
    match RustKind::of(node) {
        RustKind::LetDeclaration => {
            if let Some(p) = node.child_by_field_name("pattern")
                && binds_name(p, source, param)
            {
                *shadowed = true;
            }
        }
        RustKind::CallExpression => {
            if let Some(f) = node.child_by_field_name("function")
                && RustKind::of(f) == RustKind::FieldExpression
                && let Some(v) = f.child_by_field_name("value")
                && RustKind::of(v) == RustKind::Identifier
                && text(v, source) == param
                && let Some(m) = f.child_by_field_name("field")
            {
                calls.methods.insert(text(m, source).to_string());
                if let Some(args) = node.child_by_field_name("arguments") {
                    scan_param(args, source, param, calls, shadowed);
                }
                return;
            }
        }
        RustKind::Identifier if text(node, source) == param => calls.forwarded = true,
        // `write!(f, "{}", x)` and friends: identifiers inside a macro are bare tokens.
        RustKind::TokenTree => {
            if text(node, source)
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|w| w == param)
            {
                calls.forwarded = true;
            }
            return;
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        scan_param(child, source, param, calls, shadowed);
    }
}

fn render(traits: &[TraitCandidate], usage: &HashMap<&str, Vec<usize>>) -> Vec<ArchFinding> {
    let mut messages = MessageBuilder::default();
    let mut findings: Vec<ArchFinding> = traits
        .iter()
        .filter_map(|t| {
            let usages = usage.get(t.id.as_str())?;
            if usages.len() < ISP_MIN_CONSUMERS {
                return None;
            }
            let max_used = *usages.iter().max()?;
            if max_used as f64 / t.required.len() as f64 > ISP_MAX_USAGE_FRACTION {
                return None;
            }
            Some((t, usages.len(), max_used))
        })
        .map(|(t, consumers, max_used)| ArchFinding {
            related_files: Vec::new(),
            file: Some(t.file.clone()),
            line: Some(t.line),
            message: messages.build(&FindingParts {
                check: CHECK,
                symbol: &t.name,
                line: t.line,
                problem: &format!(
                    "{} required methods, but across {consumers} functions taking it the most one calls is {max_used}",
                    t.required.len()
                ),
                fix: "split it into smaller traits along the groups consumers actually call",
            }),
            severity_override: None,
            operation: None,
        })
        .collect();
    findings.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
    findings
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::test_support::TempRepo;

    fn run(src: &str) -> Vec<ArchFinding> {
        let repo = TempRepo::new(
            "isp-fat-interface-rust",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("src/lib.rs", src),
            ],
        );
        repo.run_registry_entry(CHECK, &ArchitectureConfig::default())
            .expect("check runs")
    }

    const FAT: &str = "pub trait Store {\n    fn get(&self) -> u8;\n    fn put(&self, v: u8);\n    fn delete(&self);\n    fn list(&self) -> Vec<u8>;\n    fn flush(&self);\n    fn close(&self);\n}\n";

    #[test]
    fn check_should_StaySilent_When_ConsumersTakeASameNamedSmallLocalTrait() {
        let repo = TempRepo::new(
            "isp-fat-interface-rust",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("src/lib.rs", FAT),
                (
                    "src/other.rs",
                    "pub trait Store { fn get(&self); }\npub fn x(s: &dyn Store) { s.get(); }\npub fn y(s: &dyn Store) { s.get(); }\npub fn z(s: &dyn Store) { s.get(); }\n",
                ),
            ],
        );
        let found = repo
            .run_registry_entry(CHECK, &ArchitectureConfig::default())
            .expect("check runs");
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn check_should_StaySilent_When_ConsumersTakeAnExternalSameNamedTrait() {
        let fns = "pub fn a(s: &dyn tower::Store) { s.get(); }\npub fn b(s: &dyn tower::Store) { s.put(1); }\npub fn c<T: tower::Store>(s: &T) { s.flush(); }\n";
        assert!(run(&format!("{FAT}{fns}")).is_empty());
        let imported = "use tower::Store;\npub fn a(s: &dyn Store) { s.get(); }\npub fn b(s: &dyn Store) { s.put(1); }\npub fn c(s: &dyn Store) { s.flush(); }\n";
        assert!(run(&format!("{FAT}{imported}")).is_empty());
        let grouped = "use tower::{Service, Store as S2};\nuse other::{Store};\npub fn a(s: &dyn Store) { s.get(); }\npub fn b(s: &dyn Store) { s.put(1); }\npub fn c(s: &dyn Store) { s.flush(); }\n";
        assert!(run(&format!("{FAT}{grouped}")).is_empty());
    }

    #[test]
    fn check_should_Fire_When_ConsumersNameTheLocalTraitByCratePath() {
        let fns = "pub fn a(s: &dyn crate::Store) { s.get(); }\npub fn b(s: &dyn crate::Store) { s.put(1); }\npub fn c(s: &dyn self::Store) { s.flush(); }\n";
        assert_eq!(run(&format!("{FAT}{fns}")).len(), 1);
    }

    #[test]
    fn check_should_StaySilent_When_OneFunctionTakesTheTraitInSeveralParameters() {
        let src = format!(
            "{FAT}pub fn one(x: &dyn Store, y: &dyn Store, z: &dyn Store) {{ x.get(); y.put(1); z.flush(); }}\n"
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn check_should_StaySilent_When_UnionAcrossParametersExceedsHalf() {
        let f = |n: &str| {
            format!(
                "pub fn {n}(x: &dyn Store, y: &dyn Store) {{ x.get(); x.put(1); y.delete(); y.list(); }}\n"
            )
        };
        let src = format!("{FAT}{}{}{}", f("a"), f("b"), f("c"));
        assert!(run(&src).is_empty());
    }

    #[test]
    fn check_should_Fire_When_ThreeConsumersEachUseOneOfSixMethods() {
        let src = format!(
            "{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: Box<dyn Store>) {{ s.put(1); }}\npub fn c<T: Store>(s: &T) {{ s.flush(); }}\n"
        );
        let found = run(&src);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0]
                .message
                .starts_with("isp-fat-interface-rust: Store")
        );
    }

    #[test]
    fn check_should_Fire_When_BoundIsInWhereClauseOrImplTrait() {
        let src = format!(
            "{FAT}pub fn a<T>(s: &T) where T: Store {{ s.get(); }}\npub fn b(s: impl Store) {{ s.put(1); }}\npub struct W<T>(T);\nimpl<T: Store> W<T> {{ pub fn c(&self, s: &T) {{ s.flush(); }} }}\n"
        );
        assert_eq!(run(&src).len(), 1);
    }

    #[test]
    fn check_should_StaySilent_When_AConsumerUsesMostOfTheTrait() {
        let src = format!(
            "{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\npub fn all(s: &dyn Store) {{ s.get(); s.put(1); s.delete(); s.list(); }}\n"
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn check_should_StaySilent_When_ConsumerForwardsTheParameter() {
        let src = format!(
            "{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\npub fn c(s: &dyn Store) {{ other(s); }}\nfn other(_s: &dyn Store) {{}}\n"
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn check_should_StaySilent_When_ConsumerHandsOnTheParameterViaAMethodCall() {
        let src = format!(
            "{FAT}pub fn a(s: Arc<dyn Store>) {{ s.get(); ext::sink(s.clone()); }}\npub fn b(s: Box<dyn Store>) {{ s.put(1); ext::sink(s.as_ref()); }}\npub fn c(s: &dyn Store) {{ s.flush(); }}\n"
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn check_should_StaySilent_When_ConsumerCallsAProvidedMethod() {
        let src = "pub trait Store {\n    fn a(&self);\n    fn b(&self);\n    fn c(&self);\n    fn d(&self);\n    fn e(&self);\n    fn all(&self) { self.a(); }\n}\npub fn x(s: &dyn Store) { s.a(); }\npub fn y(s: &dyn Store) { s.b(); }\npub fn z(s: &dyn Store) { s.all(); }\n";
        assert!(run(src).is_empty());
    }

    #[test]
    fn check_should_StaySilent_When_TraitIsSmallOrHasTooFewConsumers() {
        let small = "pub trait S { fn a(&self); fn b(&self); fn c(&self); fn d(&self); }\npub fn x(s: &dyn S) { s.a(); }\npub fn y(s: &dyn S) { s.b(); }\npub fn z(s: &dyn S) { s.c(); }\n";
        assert!(run(small).is_empty());
        let few = format!(
            "{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\n"
        );
        assert!(run(&few).is_empty());
    }

    #[test]
    fn check_should_StaySilent_When_ParameterIsShadowedOrTraitIsTestOnly() {
        let shadow = format!(
            "{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\npub fn c(s: &dyn Store) {{ let s = 1; let _ = s; }}\n"
        );
        assert!(run(&shadow).is_empty());
        let test_only = format!(
            "#[cfg(test)]\nmod t {{\n{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\npub fn c(s: &dyn Store) {{ s.flush(); }}\n}}\n"
        );
        assert!(run(&test_only).is_empty());
    }

    #[test]
    fn check_should_StaySilent_When_HeaviestConsumerRebindsItsParameter() {
        let src = format!(
            "{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\npub fn c(s: &dyn Store) {{ s.flush(); }}\npub fn heavy(s: Arc<dyn Store>) {{ let s = s.clone(); s.get(); s.put(1); s.delete(); s.list(); s.flush(); s.close(); }}\n"
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn check_should_NotCountAConsumer_When_ItNeverTouchesTheParameter() {
        let src = format!(
            "{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\npub fn c(_s: &dyn Store) {{}}\n"
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn check_should_Fire_When_TraitObjectCarriesAutoTraitOrLifetimeBounds() {
        for ty in [
            "&dyn Store",
            "Box<dyn Store + Send>",
            "&(dyn Store + Send)",
            "&'a (dyn Store + 'a)",
            "Arc<dyn Store + Send + Sync>",
        ] {
            let src = format!(
                "{FAT}pub fn a<'a>(s: {ty}) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\npub fn c(s: &dyn Store) {{ s.flush(); }}\n"
            );
            assert_eq!(run(&src).len(), 1, "{ty}");
        }
    }

    #[test]
    fn check_should_NotTreatAnUnrelatedLocalAsShadowing_When_ItsNameContainsTheParameter() {
        let src = format!(
            "{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\npub fn c(s: &dyn Store) {{ s.flush(); }}\npub fn d(s: &dyn Store) {{ let status = 1; let _ = status; s.get(); s.put(1); s.delete(); s.list(); s.flush(); }}\n"
        );
        assert!(run(&src).is_empty());
    }

    #[test]
    fn check_should_StaySilent_When_ConsumerCallsAssociatedFnsThroughTheGenericName() {
        let src = "pub trait Codec {\n    fn new() -> Self where Self: Sized;\n    fn name() -> &'static str where Self: Sized;\n    fn id() -> u32 where Self: Sized;\n    fn enc(&self);\n    fn dec(&self);\n    fn len(&self);\n}\npub fn one<T: Codec>(x: &T) { x.enc(); x.dec(); x.len(); let _ = (T::name(), T::id()); }\npub fn two<T: Codec>(x: &T) { x.enc(); }\npub fn three<T: Codec>(x: &T) { x.dec(); }\n";
        assert!(run(src).is_empty(), "{:?}", run(src));
        let qualified = src.replace(
            "T::name(), T::id()",
            "<T as Codec>::name(), <T as Codec>::id()",
        );
        assert!(run(&qualified).is_empty(), "{:?}", run(&qualified));
    }

    #[test]
    fn check_should_CountConsumer_When_TraitObjectIsWrappedInOptionVecSliceOrQualifiedPath() {
        let narrow = "pub fn a(s: &dyn Store) { s.get(); }\npub fn b(s: &dyn Store) { s.put(1); }\npub fn c(s: &dyn Store) { s.flush(); }\n";
        for ty in [
            "Option<&dyn Store>",
            "&[Box<dyn Store>]",
            "Vec<Box<dyn Store>>",
            "std::sync::Arc<dyn Store>",
            "Pin<Box<dyn Store>>",
        ] {
            let heavy = format!("pub fn heavy(s: {ty}) {{ for y in s {{ y.get(); }} }}\n");
            let src = format!("{FAT}{narrow}{heavy}");
            assert!(run(&src).is_empty(), "{ty}: {:?}", run(&src));
        }
        let src = format!(
            "{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\npub fn c(s: std::sync::Arc<dyn Store>) {{ s.flush(); }}\n"
        );
        assert_eq!(run(&src).len(), 1, "qualified Arc is a consumer");
    }

    #[test]
    fn check_should_ScaleLinearly_When_ManyFunctionsShareOneFile() {
        let mut src = FAT.to_string();
        for k in 0..3000 {
            src.push_str(&format!("pub fn f{k}(s: &dyn Store) {{ s.get(); }}\n"));
        }
        let start = std::time::Instant::now();
        assert_eq!(run(&src).len(), 1);
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }

    #[test]
    fn check_should_Fire_When_ConsumersLiveInSeparateFiles() {
        let repo = TempRepo::new(
            "isp-fat-interface-rust-multi",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("src/lib.rs", &format!("{FAT}pub mod x;\npub mod y;\n")),
                (
                    "src/x.rs",
                    "use super::Store;\npub fn a(s: &dyn Store) { s.get(); }\npub fn b(s: &dyn Store) { s.put(1); }\n",
                ),
                (
                    "src/y.rs",
                    "use super::Store;\npub fn c(s: &dyn Store) { s.flush(); }\n",
                ),
            ],
        );
        let found = repo
            .run_registry_entry(CHECK, &ArchitectureConfig::default())
            .expect("check runs");
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn check_should_Fire_When_ConsumerImportsAHyphenatedOrRenamedWorkspaceCrate() {
        let consumers = "use core_lib::Store;\npub fn a(s: &dyn Store) { s.get(); }\npub fn b(s: &dyn Store) { s.put(1); }\npub fn c(s: &dyn Store) { s.flush(); }\n";
        for (dir, name) in [("core-lib", "core-lib"), ("shared", "core-lib")] {
            let lib = format!("crates/{dir}/src/lib.rs");
            let toml = format!("crates/{dir}/Cargo.toml");
            let manifest = format!("[package]\nname = \"{name}\"\n");
            let repo = TempRepo::new(
                "isp-fat-interface-rust-hyphen",
                &[
                    ("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n"),
                    (&toml, &manifest),
                    (&lib, FAT),
                    ("crates/app/Cargo.toml", "[package]\nname = \"app\"\n"),
                    ("crates/app/src/lib.rs", consumers),
                ],
            );
            let found = repo
                .run_registry_entry(CHECK, &ArchitectureConfig::default())
                .expect("check runs");
            assert_eq!(found.len(), 1, "{dir}: {found:?}");
        }
    }
}
