//! ISP fat-interface detection for TypeScript/TSX, Java and Kotlin: the Go detector's
//! algorithm with per-language method/call recognizers. Consumers resolve by bare type name
//! within their own package/directory (no import resolution), so an unrelated same-named
//! interface there can be misattributed; fields, arrows and generic/optional types are
//! invisible, which undercounts.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use tree_sitter::{Node, Tree};

use crate::arch_model::{ArchModel, SymbolKind, SymbolNode};
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checker::{GrammarCache, Language};
use crate::config::ArchitectureConfig;
use crate::god_class::node_text;
use crate::isp_fat_interface::{ISP_MIN_INTERFACE_METHODS, InterfaceCandidate, build_findings};
use crate::language_profile::LanguageProfile;
use crate::local_types;

pub struct IspFatInterfaceLangChecker {
    name: &'static str,
    languages: &'static [Language],
}

pub const ISP_LANG_CHECKERS: [IspFatInterfaceLangChecker; 3] = [
    IspFatInterfaceLangChecker {
        name: "isp-fat-interface-typescript",
        languages: &[Language::TypeScript, Language::Tsx],
    },
    IspFatInterfaceLangChecker {
        name: "isp-fat-interface-java",
        languages: &[Language::Java],
    },
    IspFatInterfaceLangChecker {
        name: "isp-fat-interface-kotlin",
        languages: &[Language::Kotlin],
    },
];

impl ArchModelChecker for IspFatInterfaceLangChecker {
    fn name(&self) -> &str {
        self.name
    }

    // TS class methods are never `exported`, so the default prune would hide most consumers.
    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let mut files = LangFileCache::default();
        let interfaces = self.collect_interfaces(model, &mut files);
        if interfaces.is_empty() {
            return Vec::new();
        }
        let usage = self.collect_usage(model, &mut files, &interfaces);
        build_findings(self.name, &interfaces, &usage)
    }
}

impl IspFatInterfaceLangChecker {
    fn covers(&self, file: &Path) -> Option<Language> {
        Language::for_path(file).filter(|l| self.languages.contains(l))
    }

    fn collect_interfaces(
        &self,
        model: &ArchModel,
        files: &mut LangFileCache,
    ) -> HashMap<String, InterfaceCandidate> {
        let mut interfaces = HashMap::new();
        // Consumers resolve by `package::name` only, so two same-named interfaces in one
        // package (TS: one per file) are indistinguishable: drop both rather than pool them.
        let mut declared_at: HashMap<String, (PathBuf, usize)> = HashMap::new();
        let mut ambiguous: HashSet<String> = HashSet::new();
        for pkg in model.packages.values() {
            for sym in pkg
                .symbols
                .iter()
                .filter(|s| s.kind == SymbolKind::Interface)
            {
                let Some(lang) = self.covers(&sym.file) else {
                    continue;
                };
                // Implementers of a visitor must cover every node kind, so partial use is by design.
                let rel = sym.file.strip_prefix(&model.repo_root).unwrap_or(&sym.file);
                if sym.name.ends_with("Visitor")
                    || LanguageProfile::for_language(lang).is_vendored_path(rel)
                {
                    continue;
                }
                let key = package_key(&pkg.path, &sym.name);
                let at = (sym.file.clone(), sym.line);
                if declared_at
                    .insert(key.clone(), at.clone())
                    .is_some_and(|prev| prev != at)
                {
                    ambiguous.insert(key.clone());
                }
                let Some(methods) = declared_methods(sym, lang, files) else {
                    continue;
                };
                if methods.len() < ISP_MIN_INTERFACE_METHODS {
                    continue;
                }
                interfaces.insert(
                    key,
                    InterfaceCandidate {
                        pkg_path: pkg.path.clone(),
                        name: sym.name.clone(),
                        methods,
                    },
                );
            }
        }
        interfaces.retain(|key, _| !ambiguous.contains(key));
        interfaces
    }

    fn collect_usage<'a>(
        &self,
        model: &ArchModel,
        files: &mut LangFileCache,
        interfaces: &'a HashMap<String, InterfaceCandidate>,
    ) -> HashMap<&'a str, Vec<usize>> {
        let mut usage: HashMap<&str, Vec<usize>> = HashMap::new();
        for pkg in model.packages.values() {
            for sym in &pkg.symbols {
                if sym.kind != SymbolKind::Function && sym.kind != SymbolKind::Method {
                    continue;
                }
                let Some(lang) = self.covers(&sym.file) else {
                    continue;
                };
                let Some(adapter) = local_types::for_language(lang) else {
                    continue;
                };
                let Some((source, tree)) = files.get(&sym.file) else {
                    continue;
                };
                let Some(node) =
                    adapter.find_method_node(tree.root_node(), sym.line, &sym.name, source)
                else {
                    continue;
                };
                // The enclosing consumer's walk already folds nested functions in.
                if is_nested_in_function(node) {
                    continue;
                }
                let mut typed_locals = HashMap::new();
                adapter.collect_typed_locals(node, source, &mut typed_locals);
                if typed_locals.is_empty() {
                    continue;
                }
                let ctx = UsageCtx {
                    lang,
                    consumer_pkg: &pkg.path,
                    typed_locals: &typed_locals,
                    interfaces,
                };
                let mut used: HashMap<&str, HashSet<String>> = HashMap::new();
                walk_calls(node, source, &ctx, &mut used);
                for (interface_id, methods) in used {
                    usage.entry(interface_id).or_default().push(methods.len());
                }
            }
        }
        usage
    }
}

fn package_key(pkg_path: &str, name: &str) -> String {
    format!("{pkg_path}::{name}")
}

/// Source and tree per file, parsed with the file's own grammar (the Go checker's
/// `FileCache` always parses Go).
#[derive(Default)]
struct LangFileCache {
    cache: HashMap<PathBuf, Option<(String, Tree)>>,
}

impl LangFileCache {
    fn get(&mut self, file: &Path) -> Option<&(String, Tree)> {
        self.cache
            .entry(file.to_path_buf())
            .or_insert_with(|| {
                let lang = Language::for_path(file)?;
                let source = std::fs::read_to_string(file).ok()?;
                let tree = GrammarCache::new().parse(lang, &source).ok()?;
                Some((source, tree))
            })
            .as_ref()
    }
}

struct UsageCtx<'s, 'i> {
    lang: Language,
    consumer_pkg: &'s str,
    typed_locals: &'s HashMap<String, String>,
    interfaces: &'i HashMap<String, InterfaceCandidate>,
}

impl UsageCtx<'_, '_> {
    // Qualified types (`N.Big`) stay unresolved: import aliases exist only for Go.
    fn interface_key(&self, local_type: &str) -> String {
        package_key(self.consumer_pkg, local_type)
    }
}

fn walk_calls<'i>(
    node: Node,
    source: &str,
    ctx: &UsageCtx<'_, 'i>,
    out: &mut HashMap<&'i str, HashSet<String>>,
) {
    if let Some((receiver, method)) = call_receiver(node, ctx.lang, source)
        && let Some(local_type) = ctx.typed_locals.get(receiver)
        && let Some((interface_id, _)) =
            ctx.interfaces.get_key_value(&ctx.interface_key(local_type))
    {
        out.entry(interface_id.as_str())
            .or_default()
            .insert(method.to_string());
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_calls(child, source, ctx, out);
    }
}

/// `(local, method)` when `node` is a call written `local.method(...)` with a bare
/// identifier receiver; `this.x.m()`, chained calls and `x!!.m()` yield `None`.
fn call_receiver<'s>(node: Node, lang: Language, source: &'s str) -> Option<(&'s str, &'s str)> {
    let (object, name) = match lang {
        Language::Java if node.kind() == "method_invocation" => (
            node.child_by_field_name("object")?,
            node.child_by_field_name("name")?,
        ),
        Language::Kotlin if node.kind() == "call_expression" => {
            let nav = node
                .named_child(0)
                .filter(|n| n.kind() == "navigation_expression")?;
            (nav.named_child(0)?, nav.named_child(1)?)
        }
        Language::TypeScript | Language::Tsx if node.kind() == "call_expression" => {
            let callee = node
                .child_by_field_name("function")
                .filter(|f| f.kind() == "member_expression")?;
            (
                callee.child_by_field_name("object")?,
                callee.child_by_field_name("property")?,
            )
        }
        _ => return None,
    };
    (object.kind() == "identifier").then(|| (node_text(object, source), node_text(name, source)))
}

/// Method names the interface declares directly; inherited ones are not followed (the Go
/// checker's ceiling too).
fn declared_methods(
    sym: &SymbolNode,
    lang: Language,
    files: &mut LangFileCache,
) -> Option<HashSet<String>> {
    let (source, tree) = files.get(&sym.file)?;
    let decl = find_interface(tree.root_node(), lang, sym.line, &sym.name, source)?;
    let body = if lang == Language::Kotlin {
        let mut cursor = decl.walk();
        decl.children(&mut cursor)
            .find(|c| c.kind() == "class_body")
    } else {
        decl.child_by_field_name("body")
    }?;
    let mut methods = HashSet::new();
    let mut cursor = body.walk();
    for member in body.named_children(&mut cursor) {
        if let Some(name) = member_method_name(member, lang, source) {
            methods.insert(name.to_string());
        }
    }
    Some(methods)
}

fn member_method_name<'s>(member: Node, lang: Language, source: &'s str) -> Option<&'s str> {
    let name = member.child_by_field_name("name")?;
    let is_method = match (lang, member.kind()) {
        (Language::Java, "method_declaration") => {
            !has_modifier(member, source, &["static", "private"])
        }
        (Language::Kotlin, "function_declaration") => !has_modifier(member, source, &["private"]),
        // `get a()` / `set a(v)` are properties, not methods a consumer calls.
        (_, "method_signature") => !is_accessor(member),
        // `c: () => void` is a method in all but syntax.
        (_, "property_signature") => member
            .child_by_field_name("type")
            .and_then(|t| t.named_child(0))
            .is_some_and(|t| t.kind() == "function_type"),
        _ => false,
    };
    is_method.then(|| node_text(name, source))
}

fn is_accessor(signature: Node) -> bool {
    let mut cursor = signature.walk();
    signature
        .children(&mut cursor)
        .any(|c| matches!(c.kind(), "get" | "set"))
}

/// Static and private interface methods are not part of what an instance consumer can call.
/// Annotations are skipped: their argument text can contain a modifier word.
fn has_modifier(method: Node, source: &str, wanted: &[&str]) -> bool {
    let mut cursor = method.walk();
    let Some(modifiers) = method
        .children(&mut cursor)
        .find(|c| c.kind() == "modifiers")
    else {
        return false;
    };
    let mut inner = modifiers.walk();
    modifiers
        .children(&mut inner)
        .filter(|c| !c.kind().ends_with("annotation"))
        .any(|c| {
            node_text(c, source)
                .split_whitespace()
                .any(|w| wanted.contains(&w))
        })
}

/// True for a named function or local class member declared inside another function body.
fn is_nested_in_function(node: Node) -> bool {
    const FUNCTION_KINDS: &[&str] = &[
        "function_declaration",
        "generator_function_declaration",
        "function_expression",
        "generator_function",
        "arrow_function",
        "method_definition",
        "method_declaration",
        "constructor_declaration",
        "lambda_expression",
        "lambda_literal",
        "anonymous_function",
    ];
    std::iter::successors(node.parent(), |n| n.parent()).any(|n| FUNCTION_KINDS.contains(&n.kind()))
}

fn find_interface<'a>(
    node: Node<'a>,
    lang: Language,
    line: usize,
    name: &str,
    source: &str,
) -> Option<Node<'a>> {
    if is_interface_declaration(node, lang)
        && node.start_position().row + 1 == line
        && node
            .child_by_field_name("name")
            .is_some_and(|n| node_text(n, source) == name)
    {
        return Some(node);
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find_map(|child| find_interface(child, lang, line, name, source))
}

fn is_interface_declaration(node: Node, lang: Language) -> bool {
    if lang == Language::Kotlin {
        let mut cursor = node.walk();
        return node.kind() == "class_declaration"
            && node.children(&mut cursor).any(|c| c.kind() == "interface");
    }
    node.kind() == "interface_declaration"
}

#[cfg(test)]
mod tests;
