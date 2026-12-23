//! Rust arm of ISP fat-interface detection: `isp-fat-interface-rust`. A trait with many
//! required methods whose in-repo consumers each call only a small slice of them is the
//! Interface Segregation signal (`docs/isp-fat-interface-false-positives.md`).
//!
//! Syntactic, like the Go checker: a *consumer* is a function whose parameter is typed
//! `&dyn Trait`, `Box<dyn Trait>`, `impl Trait` or a generic `T: Trait` (inline or in a
//! `where` clause, on the function or its `impl`). Only required methods (no default body)
//! count: a provided method costs an implementor nothing. A consumer that calls a provided
//! method, or hands the parameter to anything other than a method call, is counted as using
//! the whole trait, because it may reach any method that way.

use std::collections::{HashMap, HashSet};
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

/// Smart-pointer wrappers a parameter can hide a trait object behind.
const POINTER_WRAPPERS: &[&str] = &["Box", "Arc", "Rc"];

pub struct IspFatInterfaceRustChecker;

impl ArchModelChecker for IspFatInterfaceRustChecker {
    fn name(&self) -> &str {
        CHECK
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let mut files = RustFiles::default();
        let traits = collect_traits(model, &mut files);
        if traits.is_empty() {
            return Vec::new();
        }
        let usage = collect_usage(model, &mut files, &traits);
        render(&traits, &usage)
    }
}

#[derive(Default)]
struct RustFiles {
    cache: HashMap<PathBuf, Option<(String, Tree)>>,
}

impl RustFiles {
    fn get(&mut self, model: &ArchModel, file: &Path) -> Option<&(String, Tree)> {
        self.cache
            .entry(file.to_path_buf())
            .or_insert_with(|| {
                let source = std::fs::read_to_string(model.repo_root.join(file))
                    .or_else(|_| std::fs::read_to_string(file))
                    .ok()?;
                let tree = GrammarCache::new().parse(Language::Rust, &source).ok()?;
                Some((source, tree))
            })
            .as_ref()
    }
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

fn collect_traits(model: &ArchModel, files: &mut RustFiles) -> Vec<TraitCandidate> {
    let mut out = Vec::new();
    for pkg in model.packages.values() {
        for sym in &pkg.symbols {
            if sym.kind != SymbolKind::Interface
                || sym.is_test_code
                || sym.file.extension().is_none_or(|e| e != "rs")
            {
                continue;
            }
            let Some((source, tree)) = files.get(model, &sym.file) else {
                continue;
            };
            let Some(node) = find_item(tree.root_node(), RustKind::TraitItem, sym, source) else {
                continue;
            };
            let (required, provided) = declared_methods(node, source);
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

fn find_item<'a>(
    node: Node<'a>,
    kind: RustKind,
    sym: &SymbolNode,
    source: &str,
) -> Option<Node<'a>> {
    if RustKind::of(node) == kind
        && node.start_position().row + 1 == sym.line
        && node
            .child_by_field_name("name")
            .is_some_and(|n| text(n, source) == sym.name)
    {
        return Some(node);
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find_map(|child| find_item(child, kind, sym, source))
}

/// Trait id -> per-consumer count of distinct required methods called.
fn collect_usage<'t>(
    model: &ArchModel,
    files: &mut RustFiles,
    traits: &'t [TraitCandidate],
) -> HashMap<&'t str, Vec<usize>> {
    let mut by_name: HashMap<&str, Vec<&TraitCandidate>> = HashMap::new();
    for t in traits {
        by_name.entry(t.name.as_str()).or_default().push(t);
    }
    let mut usage: HashMap<&str, Vec<usize>> = HashMap::new();
    for pkg in model.packages.values() {
        let pkg_prefix = format!("{}::", pkg.path);
        for sym in &pkg.symbols {
            let Some((source, tree)) = consumer_source(model, files, sym) else {
                continue;
            };
            let Some(func) = find_item(tree.root_node(), RustKind::FunctionItem, sym, source)
            else {
                continue;
            };
            let Some(body) = func.child_by_field_name("body") else {
                continue;
            };
            for (param, trait_names) in trait_typed_params(func, source) {
                let Some(calls) = calls_on_param(body, source, &param) else {
                    continue;
                };
                for tn in trait_names {
                    if let Some(t) = resolve(&by_name, &tn, &pkg_prefix)
                        && let Some(used) = methods_reached(&calls, t)
                    {
                        usage.entry(t.id.as_str()).or_default().push(used);
                    }
                }
            }
        }
    }
    usage
}

fn consumer_source<'f>(
    model: &ArchModel,
    files: &'f mut RustFiles,
    sym: &SymbolNode,
) -> Option<&'f (String, Tree)> {
    let is_fn = matches!(sym.kind, SymbolKind::Function | SymbolKind::Method);
    if !is_fn || sym.is_test_code || sym.file.extension().is_none_or(|e| e != "rs") {
        return None;
    }
    files.get(model, &sym.file)
}

/// How many of `t`'s required methods a consumer is taken to need; `None` when it neither
/// calls a method nor forwards the parameter (an unused or merely stored handle says nothing).
fn methods_reached(calls: &ParamCalls, t: &TraitCandidate) -> Option<usize> {
    if calls.forwarded || calls.methods.iter().any(|m| t.provided.contains(m)) {
        return Some(t.required.len());
    }
    let used = calls
        .methods
        .iter()
        .filter(|m| t.required.contains(*m))
        .count();
    (used > 0).then_some(used)
}

/// Same module directory first, otherwise only an unambiguous crate-wide name.
fn resolve<'a>(
    by_name: &HashMap<&str, Vec<&'a TraitCandidate>>,
    name: &str,
    pkg_prefix: &str,
) -> Option<&'a TraitCandidate> {
    let candidates = by_name.get(name)?;
    if let Some(local) = candidates.iter().find(|t| t.id.starts_with(pkg_prefix)) {
        return Some(local);
    }
    (candidates.len() == 1).then(|| candidates[0])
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
        RustKind::ScopedTypeIdentifier => node
            .child_by_field_name("name")
            .map(|n| vec![text(n, source).to_string()])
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
        RustKind::DynamicType | RustKind::AbstractType => {
            if let Some(t) = node.child_by_field_name("trait") {
                out.extend(bound_names(t, source));
            }
        }
        RustKind::GenericType => {
            let wrapper = node
                .child_by_field_name("type")
                .map(|t| text(t, source))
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
        _ => {}
    }
}

/// `(parameter name, trait names)` for every parameter that resolves to at least one trait.
fn trait_typed_params(func: Node, source: &str) -> Vec<(String, Vec<String>)> {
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
            out.push((text(pat, source).to_string(), names));
        }
    }
    out
}

struct ParamCalls {
    methods: HashSet<String>,
    /// The parameter is used other than as a method-call receiver.
    forwarded: bool,
}

/// Method names called on `param` in `body`, or `None` if `param` is shadowed by a `let`.
fn calls_on_param(body: Node, source: &str, param: &str) -> Option<ParamCalls> {
    let mut calls = ParamCalls {
        methods: HashSet::new(),
        forwarded: false,
    };
    let mut shadowed = false;
    scan_param(body, source, param, &mut calls, &mut shadowed);
    (!shadowed).then_some(calls)
}

fn scan_param(node: Node, source: &str, param: &str, calls: &mut ParamCalls, shadowed: &mut bool) {
    match RustKind::of(node) {
        RustKind::LetDeclaration => {
            if let Some(p) = node.child_by_field_name("pattern")
                && text(p, source).contains(param)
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
    fn check_should_NotCountAConsumer_When_ItNeverTouchesTheParameter() {
        let src = format!(
            "{FAT}pub fn a(s: &dyn Store) {{ s.get(); }}\npub fn b(s: &dyn Store) {{ s.put(1); }}\npub fn c(_s: &dyn Store) {{}}\n"
        );
        assert!(run(&src).is_empty());
    }
}
