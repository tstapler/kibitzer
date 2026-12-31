//! Java and Kotlin call edges (T3.3d, T3.3e), resolver B of the call-edges spike: a call
//! resolves only through a class or package it names or inherits from (`m()`, `this.m()`,
//! `Type.m()`, Kotlin top-level and extension calls), found via the file's package and imports.
//! Value receivers, rebound names, receiver lambdas, anonymous classes and ambiguity stay
//! unresolved. Ids are `<dir>::[Class.]name`, so same-named classes in one directory share one.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tree_sitter::Node;

use crate::arch_model::{PackageNode, SymbolKind};
use crate::symbol_extract::RawCallSite;

/// Inputs from the call site that the file's facts cannot answer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JvmCallContext {
    /// Innermost enclosing class, object or anonymous body (an index into the file's scopes).
    pub scope: Option<usize>,
    /// The callee's head name is rebound by a parameter, local, lambda parameter or field.
    pub shadowed: bool,
    /// Kotlin: inside a lambda that may have a receiver, so a bare name may be its member.
    pub opaque: bool,
    /// Kotlin: receiver type of the nearest enclosing extension function.
    pub ext_receiver: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Import {
    path: Vec<String>,
    alias: Option<String>,
    wildcard: bool,
    is_static: bool,
}

/// A class, interface, enum, record or object body; anonymous bodies have no name.
#[derive(Debug, Clone, Default, PartialEq)]
struct Scope {
    name: Option<String>,
    outer: Option<usize>,
    /// Raw supertype names as written, generics stripped.
    bases: Vec<String>,
    /// Java only: the `extends` class, the one a bare `super.m()` reaches.
    superclass: Option<String>,
    /// Declared function names, every visibility (a pruned private one must not fall through).
    members: HashSet<String>,
    /// Parameter count per declared function; `None` once overloads, defaults or varargs vary it.
    arity: HashMap<String, Option<usize>>,
    fields: HashSet<String>,
    /// The `SymbolNode::parent` its functions carry; Kotlin objects take the enclosing class's.
    symbol_parent: Option<String>,
}

impl Scope {
    fn declare(&mut self, name: String, arity: Option<usize>) {
        self.members.insert(name.clone());
        self.arity
            .entry(name)
            .and_modify(|known| {
                if *known != arity {
                    *known = None;
                }
            })
            .or_insert(arity);
    }
}

/// Parameter count of a Java method, `None` with a varargs parameter.
fn java_arity(method: Node) -> Option<usize> {
    let params = method.child_by_field_name("parameters")?;
    let mut cursor = params.walk();
    let kinds: Vec<&str> = params
        .named_children(&mut cursor)
        .map(|c| c.kind())
        .collect();
    (!kinds.contains(&"spread_parameter"))
        .then(|| kinds.iter().filter(|k| **k == "formal_parameter").count())
}

/// Parameter count of a Kotlin function, `None` with a default value or a vararg.
fn kotlin_arity(func: Node, source: &str) -> Option<usize> {
    let mut cursor = func.walk();
    let params = func
        .named_children(&mut cursor)
        .find(|c| c.kind() == "function_value_parameters")?;
    let raw = text(params, source);
    if raw.contains('=') || raw.contains("vararg") {
        return None;
    }
    let mut cursor = params.walk();
    let n = params
        .named_children(&mut cursor)
        .filter(|c| c.kind().ends_with("parameter"))
        .count();
    Some(n)
}

/// What the resolver needs from every Java or Kotlin file, calls or not.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct JvmFileFacts {
    kotlin: bool,
    package: String,
    imports: Vec<Import>,
    scopes: Vec<Scope>,
    top_funcs: HashSet<String>,
    /// Kotlin extension functions as (receiver type, name).
    ext_funcs: Vec<(String, String)>,
}

/// Extraction-time state: the facts plus node lookups that die with the parse tree.
pub(crate) struct JvmFileWalk {
    facts: JvmFileFacts,
    by_node: HashMap<usize, usize>,
    bound: RefCell<HashMap<usize, Rc<Bindings>>>,
}

/// Names a function binds, each with the byte offset from which it is in scope.
type Bindings = Vec<(String, usize)>;

const MAX_TYPE_DEPTH: usize = 8;
const OBJECT_METHODS: &[&str] = &[
    "toString",
    "equals",
    "hashCode",
    "getClass",
    "notify",
    "notifyAll",
    "wait",
    "clone",
    "finalize",
];
const ENUM_IMPLICIT: &[&str] = &["values", "valueOf", "ordinal", "name", "compareTo"];
/// Supertypes outside the repo that no repo call is expected to reach through.
const INERT_BASES: &[&str] = &[
    "Object",
    "Any",
    "Serializable",
    "Cloneable",
    "Comparable",
    "AutoCloseable",
    "Closeable",
    "Runnable",
];
/// Kotlin top-level functions a same-named member must not capture: arity is not checked.
const KOTLIN_STDLIB: &[&str] = &[
    "require",
    "check",
    "error",
    "assert",
    "TODO",
    "println",
    "print",
    "listOf",
    "mapOf",
    "setOf",
    "arrayOf",
    "emptyList",
    "mutableListOf",
    "lazy",
    "run",
    "with",
    "apply",
    "let",
    "also",
    "repeat",
    "synchronized",
    "maxOf",
    "minOf",
];
/// Kotlin higher-order functions whose lambda has no receiver.
const RECEIVERLESS: &[&str] = &[
    "let",
    "also",
    "map",
    "mapNotNull",
    "mapIndexed",
    "flatMap",
    "forEach",
    "forEachIndexed",
    "filter",
    "filterNot",
    "any",
    "all",
    "none",
    "first",
    "firstOrNull",
    "find",
    "count",
    "sumOf",
    "sortedBy",
    "groupBy",
    "associate",
    "associateBy",
    "fold",
    "reduce",
    "takeIf",
    "takeUnless",
    "use",
    "repeat",
    "lazy",
    "synchronized",
    "onEach",
    "getOrPut",
    "getOrElse",
    "require",
    "check",
    "assert",
];

fn text<'s>(node: Node, source: &'s str) -> &'s str {
    node.utf8_text(source.as_bytes()).unwrap_or_default()
}

/// `Foo<T>?` -> `Foo`; whitespace dropped so `a . B` compares equal to `a.B`.
fn type_name(raw: &str) -> String {
    let head = raw.split('<').next().unwrap_or_default();
    head.chars()
        .filter(|c| !c.is_whitespace() && *c != '?')
        .collect()
}

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

fn first_identifier<'t>(node: Node<'t>) -> Option<Node<'t>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find(|c| c.kind() == "identifier")
}

fn parent_kind<'t>(node: Node<'t>) -> &'t str {
    node.parent().map_or("", |p| p.kind())
}

/// The dotted text of an identifier / field-access chain, `None` once it holds a call or `this`.
fn dotted(node: Node, source: &str) -> Option<String> {
    match node.kind() {
        "identifier" => Some(text(node, source).to_string()),
        "field_access" => Some(format!(
            "{}.{}",
            dotted(node.child_by_field_name("object")?, source)?,
            dotted(node.child_by_field_name("field")?, source)?
        )),
        "navigation_expression" => {
            let mut cursor = node.walk();
            let parts: Option<Vec<String>> = node
                .named_children(&mut cursor)
                .map(|c| dotted(c, source))
                .collect();
            parts.map(|p| p.join("."))
        }
        _ => None,
    }
}

/// Callee text of a Java `method_invocation` or Kotlin `call_expression`: `m`, `this.m`,
/// `super.m`, `this@L.m`, `super@B.m` or a dotted identifier chain before the name.
pub(crate) fn callee_text(kotlin: bool, call: Node, source: &str) -> Option<String> {
    let (name, receiver) = if kotlin {
        let callee = call.named_child(0)?;
        match callee.kind() {
            "identifier" => (text(callee, source).to_string(), None),
            "navigation_expression" => {
                let mut cursor = callee.walk();
                let parts: Vec<Node> = callee.named_children(&mut cursor).collect();
                let [receiver, name] = parts[..] else {
                    return None;
                };
                (
                    dotted(name, source)?,
                    Some(kotlin_receiver_text(receiver, source)?),
                )
            }
            _ => return None,
        }
    } else {
        let name = text(call.child_by_field_name("name")?, source).to_string();
        let receiver = match call.child_by_field_name("object") {
            None => None,
            Some(o) if o.kind() == "this" => Some("this".to_string()),
            Some(o) if o.kind() == "super" => Some("super".to_string()),
            Some(o) => Some(dotted(o, source)?),
        };
        (name, receiver)
    };
    let full = receiver.map_or(name.clone(), |r| format!("{r}.{name}"));
    (full.len() <= 200 && !full.contains(char::is_whitespace)).then_some(full)
}

fn kotlin_receiver_text(receiver: Node, source: &str) -> Option<String> {
    let labelled = |keyword: &str, node: Node| {
        let mut cursor = node.walk();
        let label = node.named_children(&mut cursor).next();
        label.map_or(keyword.to_string(), |l| {
            format!("{keyword}@{}", type_name(text(l, source)))
        })
    };
    match receiver.kind() {
        "this_expression" => Some(labelled("this", receiver)),
        "super_expression" => Some(labelled("super", receiver)),
        _ => dotted(receiver, source),
    }
}

impl JvmFileWalk {
    pub(crate) fn new(root: Node, source: &str, kotlin: bool) -> Self {
        let mut walk = Self {
            facts: JvmFileFacts {
                kotlin,
                ..JvmFileFacts::default()
            },
            by_node: HashMap::new(),
            bound: RefCell::default(),
        };
        walk.collect(root, source, None);
        walk
    }

    pub(crate) fn into_facts(self) -> JvmFileFacts {
        self.facts
    }

    fn collect(&mut self, node: Node, source: &str, cur: Option<usize>) {
        let mut next = cur;
        if let Some(scope) = self.scope_for(node, source, cur) {
            next = Some(self.facts.scopes.len());
            self.by_node.insert(node.id(), self.facts.scopes.len());
            self.facts.scopes.push(scope);
        } else {
            self.collect_declaration(node, source, cur);
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.collect(child, source, next);
        }
    }

    fn scope_for(&self, node: Node, source: &str, cur: Option<usize>) -> Option<Scope> {
        let named = |name: String, bases: Vec<String>, symbol_parent: Option<String>| Scope {
            name: Some(name),
            outer: cur,
            bases,
            symbol_parent,
            ..Scope::default()
        };
        let anonymous = || Scope {
            outer: cur,
            ..Scope::default()
        };
        let name = || {
            node.child_by_field_name("name")
                .map(|n| text(n, source).to_string())
        };
        match (self.facts.kotlin, node.kind()) {
            (
                false,
                "class_declaration"
                | "interface_declaration"
                | "enum_declaration"
                | "record_declaration",
            ) => {
                let name = name()?;
                let mut scope = named(name.clone(), java_bases(node, source), Some(name));
                scope.superclass = node
                    .child_by_field_name("superclass")
                    .and_then(|c| c.named_child(0))
                    .map(|t| type_name(text(t, source)));
                if node.kind() == "enum_declaration" {
                    scope
                        .members
                        .extend(ENUM_IMPLICIT.iter().map(|s| (*s).to_string()));
                }
                let mut cursor = node.walk();
                let components = node
                    .child_by_field_name("parameters")
                    .filter(|_| node.kind() == "record_declaration");
                for param in components.iter().flat_map(|p| {
                    p.named_children(&mut cursor)
                        .filter_map(|c| c.child_by_field_name("name"))
                        .collect::<Vec<_>>()
                }) {
                    let component = text(param, source).to_string();
                    scope.fields.insert(component.clone());
                    scope.members.insert(component);
                }
                Some(scope)
            }
            (false, "class_body")
                if matches!(
                    parent_kind(node),
                    "object_creation_expression" | "enum_constant"
                ) =>
            {
                Some(anonymous())
            }
            (true, "class_declaration") => {
                let name = name()?;
                let mut scope = named(name.clone(), kotlin_bases(node, source), Some(name));
                let mut cursor = node.walk();
                let modifiers = node
                    .named_children(&mut cursor)
                    .find(|c| c.kind() == "modifiers")
                    .map_or("", |m| text(m, source));
                for word in modifiers.split_whitespace() {
                    match word {
                        "data" => {
                            scope.members.insert("copy".to_string());
                        }
                        "enum" => scope
                            .members
                            .extend(ENUM_IMPLICIT.iter().map(|s| (*s).to_string())),
                        _ => {}
                    }
                }
                Some(scope)
            }
            (true, "object_declaration") => {
                let parent = cur.and_then(|c| self.facts.scopes[c].symbol_parent.clone());
                Some(named(name()?, kotlin_bases(node, source), parent))
            }
            (true, "object_literal") => Some(anonymous()),
            _ => None,
        }
    }

    fn collect_declaration(&mut self, node: Node, source: &str, cur: Option<usize>) {
        let kotlin = self.facts.kotlin;
        let name_of = |n: Node| {
            n.child_by_field_name("name")
                .map(|x| text(x, source).to_string())
        };
        match (kotlin, node.kind()) {
            (false, "package_declaration") | (true, "package_header") => {
                self.facts.package = text(node, source)
                    .trim_start_matches("package")
                    .trim_end_matches(';')
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .collect();
            }
            (false, "import_declaration") | (true, "import") => {
                self.facts.imports.extend(parse_import(text(node, source)));
            }
            (false, "method_declaration") => {
                if let (Some(scope), Some(name)) = (cur, name_of(node)) {
                    let arity = java_arity(node);
                    self.facts.scopes[scope].declare(name, arity);
                }
            }
            (false, "field_declaration") => {
                let mut cursor = node.walk();
                for declarator in node.children_by_field_name("declarator", &mut cursor) {
                    if let (Some(scope), Some(name)) = (cur, name_of(declarator)) {
                        self.facts.scopes[scope].fields.insert(name);
                    }
                }
            }
            (false, "enum_constant") => {
                if let (Some(scope), Some(name)) = (cur, name_of(node)) {
                    self.facts.scopes[scope].fields.insert(name);
                }
            }
            (true, "function_declaration")
                if matches!(
                    parent_kind(node),
                    "class_body" | "enum_class_body" | "source_file"
                ) =>
            {
                let Some(name) = name_of(node) else { return };
                if let Some(receiver) = kotlin_receiver(node, source) {
                    self.facts.ext_funcs.push((receiver, name));
                } else if let Some(scope) = cur {
                    let arity = kotlin_arity(node, source);
                    self.facts.scopes[scope].declare(name, arity);
                } else {
                    self.facts.top_funcs.insert(name);
                }
            }
            (true, "property_declaration")
                if matches!(parent_kind(node), "class_body" | "enum_class_body") =>
            {
                self.add_properties(node, source, cur);
            }
            (true, "class_parameter") => {
                if let (Some(scope), Some(id)) = (cur, first_identifier(node)) {
                    self.facts.scopes[scope]
                        .fields
                        .insert(text(id, source).to_string());
                }
            }
            _ => {}
        }
    }

    fn add_properties(&mut self, node: Node, source: &str, cur: Option<usize>) {
        let Some(scope) = cur else { return };
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            let mut cursor = n.walk();
            for child in n.named_children(&mut cursor) {
                match child.kind() {
                    "variable_declaration" => {
                        if let Some(id) = first_identifier(child) {
                            self.facts.scopes[scope]
                                .fields
                                .insert(text(id, source).to_string());
                        }
                    }
                    "multi_variable_declaration" => stack.push(child),
                    _ => {}
                }
            }
        }
    }

    /// Every name a function-like node binds, with the byte offset from which it is in scope
    /// (a superset of the names visible at one call; the node's own name is left out so
    /// recursion is not "rebound").
    fn bound_names(&self, func: Node, source: &str) -> Rc<Bindings> {
        if let Some(hit) = self.bound.borrow().get(&func.id()) {
            return Rc::clone(hit);
        }
        let mut names: Vec<(String, usize)> = Vec::new();
        let mut stack: Vec<Node> = Vec::new();
        let mut cursor = func.walk();
        stack.extend(func.children(&mut cursor));
        while let Some(n) = stack.pop() {
            let named = |field: &str| n.child_by_field_name(field);
            let mut bind = |id: Node, from: usize| names.push((text(id, source).to_string(), from));
            match n.kind() {
                "variable_declarator" => named("name")
                    .into_iter()
                    .for_each(|i| bind(i, n.end_byte())),
                "formal_parameter"
                | "catch_formal_parameter"
                | "enhanced_for_statement"
                | "resource"
                | "instanceof_expression" => {
                    named("name")
                        .into_iter()
                        .for_each(|i| bind(i, i.end_byte()));
                }
                "function_declaration" => {
                    named("name")
                        .into_iter()
                        .for_each(|i| bind(i, n.start_byte()));
                }
                "lambda_expression" => {
                    let param = named("parameters").filter(|p| p.kind() == "identifier");
                    param.into_iter().for_each(|i| bind(i, i.end_byte()));
                }
                "inferred_parameters" => {
                    let mut c = n.walk();
                    for i in n.named_children(&mut c) {
                        bind(i, i.end_byte());
                    }
                }
                "variable_declaration" => {
                    first_identifier(n)
                        .into_iter()
                        .for_each(|i| bind(i, declaration_end(n)));
                }
                "parameter" | "class_parameter" => {
                    first_identifier(n)
                        .into_iter()
                        .for_each(|i| bind(i, n.end_byte()));
                }
                // Bound from the name, not the block's end: the block is where it is used.
                "catch_block" => {
                    first_identifier(n)
                        .into_iter()
                        .for_each(|i| bind(i, i.end_byte()));
                }
                _ => {}
            }
            let mut c = n.walk();
            stack.extend(n.children(&mut c));
        }
        let names = Rc::new(names);
        self.bound.borrow_mut().insert(func.id(), Rc::clone(&names));
        names
    }
}

/// A Kotlin local `val x = ...` binds `x` only after its initializer.
fn declaration_end(var: Node) -> usize {
    let mut parent = var.parent();
    while let Some(p) = parent {
        match p.kind() {
            "multi_variable_declaration" => parent = p.parent(),
            "property_declaration" => return p.end_byte(),
            _ => break,
        }
    }
    var.end_byte()
}

fn java_bases(class: Node, source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = class.walk();
    for child in class.named_children(&mut cursor) {
        match child.kind() {
            "superclass" => out.extend(child.named_child(0).map(|t| type_name(text(t, source)))),
            "super_interfaces" | "extends_interfaces" => {
                let mut c = child.walk();
                if let Some(list) = child
                    .named_children(&mut c)
                    .find(|l| l.kind() == "type_list")
                {
                    let mut lc = list.walk();
                    out.extend(
                        list.named_children(&mut lc)
                            .map(|t| type_name(text(t, source))),
                    );
                }
            }
            _ => {}
        }
    }
    out
}

fn kotlin_bases(class: Node, source: &str) -> Vec<String> {
    let mut cursor = class.walk();
    let Some(specs) = class
        .named_children(&mut cursor)
        .find(|c| c.kind() == "delegation_specifiers")
    else {
        return Vec::new();
    };
    let mut sc = specs.walk();
    specs
        .named_children(&mut sc)
        .filter_map(|spec| {
            let mut c = spec.walk();
            let first = spec.named_children(&mut c).next()?;
            let ty = if first.kind() == "constructor_invocation" {
                first.named_child(0)?
            } else {
                first
            };
            Some(type_name(text(ty, source)))
        })
        .collect()
}

/// The receiver type of an extension `function_declaration`: the type before its name.
fn kotlin_receiver(func: Node, source: &str) -> Option<String> {
    let name = func.child_by_field_name("name")?;
    let mut cursor = func.walk();
    for child in func.named_children(&mut cursor) {
        if child.id() == name.id() {
            return None;
        }
        if matches!(child.kind(), "user_type" | "nullable_type") {
            return Some(type_name(text(child, source)));
        }
    }
    None
}

fn parse_import(raw: &str) -> Option<Import> {
    let body = raw
        .trim()
        .strip_prefix("import")?
        .trim()
        .trim_end_matches(';')
        .trim();
    let (body, is_static) = body
        .strip_prefix("static ")
        .map_or((body, false), |b| (b.trim(), true));
    let (path_text, alias) = match body.split_once(" as ") {
        Some((p, a)) => (p, Some(a.trim().to_string())),
        None => (body, None),
    };
    let (path_text, wildcard) = path_text
        .trim()
        .strip_suffix(".*")
        .map_or((path_text.trim(), false), |p| (p, true));
    let path: Vec<String> = path_text.split('.').map(|s| s.trim().to_string()).collect();
    path.iter().all(|s| is_identifier(s)).then_some(Import {
        path,
        alias,
        wildcard,
        is_static,
    })
}

/// Names a lambda argument's call so the lambda's receiver can be told apart from none.
fn lambda_is_receiverless(lambda: Node, source: &str) -> bool {
    let call = match parent_kind(lambda) {
        "annotated_lambda" => lambda.parent().and_then(|p| p.parent()),
        "value_argument" => lambda
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent()),
        _ => return true,
    };
    let Some(call) = call.filter(|c| c.kind() == "call_expression") else {
        return false;
    };
    // `m.getOrPut(1) { .. }` nests the argument call around the callee.
    let mut head = call.named_child(0);
    while let Some(inner) = head.filter(|h| h.kind() == "call_expression") {
        head = inner.named_child(0);
    }
    let callee = head.map(|c| text(c, source)).unwrap_or("");
    let name = callee.rsplit(['.', '?']).next().unwrap_or("");
    RECEIVERLESS.contains(&name)
}

pub(crate) fn call_context(
    call: Node,
    source: &str,
    callee: &str,
    walk: &JvmFileWalk,
) -> JvmCallContext {
    let kotlin = walk.facts.kotlin;
    let mut scope = None;
    let mut outermost_function = None;
    let mut opaque = false;
    let mut ext_receiver = None;
    let mut crossed_class = false;
    let mut cur = call.parent();
    while let Some(n) = cur {
        if scope.is_none() {
            scope = walk.by_node.get(&n.id()).copied();
        }
        match n.kind() {
            "method_declaration"
            | "constructor_declaration"
            | "lambda_expression"
            | "secondary_constructor"
            | "anonymous_function"
            | "getter"
            | "setter"
            | "anonymous_initializer" => outermost_function = Some(n),
            "function_declaration" => {
                outermost_function = Some(n);
                if kotlin && ext_receiver.is_none() {
                    ext_receiver = kotlin_receiver(n, source);
                    // A local class between the call and the extension keeps the receiver
                    // in scope behind its own members; not worth modelling.
                    opaque |= crossed_class && ext_receiver.is_some();
                }
            }
            "lambda_literal" => {
                outermost_function = Some(n);
                // Even behind a local class: names it lacks reach the receiver before the outer class.
                opaque |= !lambda_is_receiverless(n, source);
            }
            "class_declaration" | "object_declaration" | "object_literal" => crossed_class = true,
            _ => {}
        }
        cur = n.parent();
    }
    let head = callee.split('.').next().unwrap_or_default();
    let keyword = ["this", "super"].iter().any(|k| {
        head.strip_prefix(k)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('@'))
    });
    let qualified = callee.contains('.');
    let rebound = (kotlin || qualified) && !keyword && {
        let in_function = outermost_function.is_some_and(|f| {
            let at = call.start_byte();
            let bound = walk.bound_names(f, source);
            bound.iter().any(|(name, from)| name == head && *from <= at)
        });
        let mut in_field = false;
        let mut chain = scope;
        while let Some(i) = chain {
            in_field |= walk.facts.scopes[i].fields.contains(head);
            chain = walk.facts.scopes[i].outer;
        }
        in_function || in_field
    };
    JvmCallContext {
        scope,
        shadowed: rebound,
        opaque,
        ext_receiver,
    }
}

type ClassRef<'a> = (&'a Path, usize);

enum Probe<'a> {
    /// The id and its parameter count, `None` when it can vary.
    Found(&'a str, Option<usize>),
    /// Two bases define the name differently: no single target.
    Conflict,
    Absent,
    /// An unresolved base or a member with no symbol could hold the name.
    Unknown,
}

pub(crate) struct JvmResolver<'a> {
    /// Nesting of `shadowed_by_inherited_type`, cut off so cyclic supertypes cannot recurse.
    depth: Cell<usize>,
    files: &'a BTreeMap<PathBuf, JvmFileFacts>,
    symbols: HashMap<(&'a Path, Option<&'a str>, &'a str), &'a str>,
    /// Top-level named scopes by (declared package, name).
    tops: HashMap<(&'a str, &'a str), Vec<ClassRef<'a>>>,
    /// Kotlin top-level functions by (declared package, name).
    funcs: HashMap<(&'a str, &'a str), Vec<&'a Path>>,
    ext_names: HashSet<&'a str>,
    /// Extension functions by (declared package, name): their file and receiver type.
    exts: HashMap<(&'a str, &'a str), Vec<(&'a Path, &'a str)>>,
}

impl<'a> JvmResolver<'a> {
    pub(crate) fn new(
        packages: &'a BTreeMap<String, PackageNode>,
        files: &'a BTreeMap<PathBuf, JvmFileFacts>,
    ) -> Self {
        let mut symbols = HashMap::new();
        for sym in packages.values().flat_map(|p| &p.symbols) {
            if matches!(sym.kind, SymbolKind::Function | SymbolKind::Method)
                && files.contains_key(&sym.file)
            {
                symbols
                    .entry((sym.file.as_path(), sym.parent.as_deref(), sym.name.as_str()))
                    .or_insert(sym.id.as_str());
            }
        }
        let mut tops: HashMap<(&str, &str), Vec<ClassRef>> = HashMap::new();
        let mut funcs: HashMap<(&str, &str), Vec<&Path>> = HashMap::new();
        let mut ext_names = HashSet::new();
        let mut exts: HashMap<(&str, &str), Vec<(&Path, &str)>> = HashMap::new();
        for (file, facts) in files {
            for (i, scope) in facts.scopes.iter().enumerate() {
                if let (None, Some(name)) = (scope.outer, &scope.name) {
                    tops.entry((facts.package.as_str(), name.as_str()))
                        .or_default()
                        .push((file.as_path(), i));
                }
            }
            for name in &facts.top_funcs {
                funcs
                    .entry((facts.package.as_str(), name.as_str()))
                    .or_default()
                    .push(file.as_path());
            }
            for (receiver, name) in &facts.ext_funcs {
                ext_names.insert(name.as_str());
                exts.entry((facts.package.as_str(), name.as_str()))
                    .or_default()
                    .push((file.as_path(), receiver.as_str()));
            }
        }
        Self {
            depth: Cell::new(0),
            files,
            symbols,
            tops,
            funcs,
            ext_names,
            exts,
        }
    }

    /// The `SymbolNode::id` a Java or Kotlin call site targets, or `None` when unresolved.
    pub(crate) fn resolve(&self, site: &RawCallSite) -> Option<&'a str> {
        let ctx = site.jvm.as_ref().filter(|c| !c.shadowed)?;
        let (file, facts) = self.files.get_key_value(site.file.as_path())?;
        let segments: Vec<&str> = site.callee_text.split('.').collect();
        let (name, path) = segments.split_last()?;
        let valid = |s: &str| is_identifier(s.split('@').next().unwrap_or_default());
        if !valid(name) || !path.iter().all(|s| valid(s)) {
            return None;
        }
        let cx = Cx {
            file: file.as_path(),
            facts,
            ctx,
        };
        match path {
            [] => self.bare(&cx, name),
            [head] if head.split('@').next() == Some("this") => {
                self.this_call(&cx, head.split_once('@').map(|(_, l)| l), name)
            }
            [head] if head.split('@').next() == Some("super") => {
                self.super_call(&cx, head.split_once('@').map(|(_, l)| l), name)
            }
            _ => {
                let class = self.class_named(cx.file, facts, ctx.scope, &path.join("."))?;
                self.member(class, name)
            }
        }
    }

    fn member(&self, class: ClassRef<'a>, name: &str) -> Option<&'a str> {
        match self.probe(class, name, &mut Vec::new()) {
            Probe::Found(id, _) => Some(id),
            Probe::Absent | Probe::Unknown | Probe::Conflict => None,
        }
    }

    fn bare(&self, cx: &Cx<'a, '_>, name: &str) -> Option<&'a str> {
        let kotlin = cx.facts.kotlin;
        if kotlin && (cx.ctx.opaque || KOTLIN_STDLIB.contains(&name)) {
            return None;
        }
        if let Some(receiver) = &cx.ctx.ext_receiver {
            let class = self.class_named(cx.file, cx.facts, cx.ctx.scope, receiver)?;
            match self.probe(class, name, &mut Vec::new()) {
                Probe::Found(id, _) => return Some(id),
                Probe::Unknown | Probe::Conflict => return None,
                Probe::Absent => match self.extension_on(cx, receiver, name) {
                    Some(id) => return Some(id),
                    None if self.ext_names.contains(name) => return None,
                    None => {}
                },
            }
        }
        let mut cur = cx.ctx.scope;
        while let Some(i) = cur {
            match self.probe((cx.file, i), name, &mut Vec::new()) {
                Probe::Found(id, _) => return Some(id),
                Probe::Unknown | Probe::Conflict => return None,
                Probe::Absent if OBJECT_METHODS.contains(&name) => return None,
                Probe::Absent => {}
            }
            cur = cx.facts.scopes[i].outer;
        }
        if kotlin {
            self.top_level(cx, name)
        } else {
            self.static_import(cx, name)
        }
    }

    /// A same-package extension function `name` declared on exactly this receiver type.
    fn extension_on(&self, cx: &Cx<'a, '_>, receiver: &str, name: &str) -> Option<&'a str> {
        let found = self.exts.get(&(cx.facts.package.as_str(), name))?;
        let files = found
            .iter()
            .filter(|(_, r)| *r == receiver)
            .map(|(f, _)| *f);
        let file = nearest(cx.file, files.map(|f| (f, 0)))?.0;
        self.symbols.get(&(file, None, name)).copied()
    }

    fn this_call(&self, cx: &Cx<'a, '_>, label: Option<&str>, name: &str) -> Option<&'a str> {
        if cx.ctx.opaque {
            return None;
        }
        let class = match label {
            Some(label) => {
                let mut cur = cx.ctx.scope;
                loop {
                    let i = cur?;
                    if cx.facts.scopes[i].name.as_deref() == Some(label) {
                        break (cx.file, i);
                    }
                    cur = cx.facts.scopes[i].outer;
                }
            }
            None => match &cx.ctx.ext_receiver {
                Some(receiver) => self.class_named(cx.file, cx.facts, cx.ctx.scope, receiver)?,
                None => (cx.file, cx.ctx.scope?),
            },
        };
        self.member(class, name)
    }

    /// Resolves through every base (or the labelled one); an unresolved base or two different
    /// definitions end in `None`.
    fn super_call(&self, cx: &Cx<'a, '_>, label: Option<&str>, name: &str) -> Option<&'a str> {
        let scope = &cx.facts.scopes[cx.ctx.scope?];
        scope.name.as_ref()?;
        let mut found = None;
        let java_super: Vec<&String> = scope.superclass.iter().collect();
        let candidates = if cx.facts.kotlin {
            scope.bases.iter().collect()
        } else {
            java_super
        };
        for base in candidates
            .into_iter()
            .filter(|b| label.is_none_or(|l| b.rsplit('.').next() == Some(l)))
        {
            let class = self.class_named(cx.file, cx.facts, scope.outer, base)?;
            match self.probe(class, name, &mut Vec::new()) {
                Probe::Found(id, _) if found.is_none_or(|f| f == id) => found = Some(id),
                Probe::Absent => {}
                Probe::Found(..) | Probe::Unknown | Probe::Conflict => return None,
            }
        }
        found
    }

    fn probe(&self, class: ClassRef<'a>, name: &str, seen: &mut Vec<ClassRef<'a>>) -> Probe<'a> {
        let (file, i) = class;
        let facts = &self.files[file];
        let scope = &facts.scopes[i];
        if scope.name.is_none() {
            return Probe::Unknown;
        }
        if seen.contains(&class) {
            return Probe::Absent;
        }
        seen.push(class);
        if scope.members.contains(name) {
            let key = (file, scope.symbol_parent.as_deref(), name);
            let Some(&id) = self.symbols.get(&key) else {
                return Probe::Unknown;
            };
            let own = scope.arity.get(name).copied().flatten();
            // An inherited definition of another arity may be the one the call means.
            return match self.inherited(class, name, seen) {
                Probe::Absent | Probe::Unknown => Probe::Found(id, own),
                Probe::Found(_, base) if own.is_some() && own == base => Probe::Found(id, own),
                Probe::Found(..) | Probe::Conflict => Probe::Conflict,
            };
        }
        if facts.kotlin && scope.fields.contains(name) {
            return Probe::Unknown;
        }
        self.inherited(class, name, seen)
    }

    fn inherited(
        &self,
        class: ClassRef<'a>,
        name: &str,
        seen: &mut Vec<ClassRef<'a>>,
    ) -> Probe<'a> {
        let (file, i) = class;
        let facts = &self.files[file];
        let scope = &facts.scopes[i];
        let mut found: Option<(&str, Option<usize>)> = None;
        for base in &scope.bases {
            let Some(base_class) = self.class_named(file, facts, scope.outer, base) else {
                if INERT_BASES.contains(&base.as_str()) {
                    continue;
                }
                return Probe::Unknown;
            };
            match self.probe(base_class, name, seen) {
                Probe::Absent => {}
                Probe::Unknown => return Probe::Unknown,
                Probe::Conflict => return Probe::Conflict,
                Probe::Found(id, ar) if found.is_none_or(|(f, _)| f == id) => {
                    found = Some((id, ar))
                }
                Probe::Found(..) => return Probe::Conflict,
            }
        }
        found.map_or(Probe::Absent, |(id, ar)| Probe::Found(id, ar))
    }

    fn static_import(&self, cx: &Cx<'a, '_>, name: &str) -> Option<&'a str> {
        let mut wildcard: Vec<&'a str> = Vec::new();
        for import in cx.facts.imports.iter().filter(|i| i.is_static) {
            let class_path = if import.wildcard {
                &import.path[..]
            } else if import.path.last().is_some_and(|m| m == name) {
                &import.path[..import.path.len() - 1]
            } else {
                continue;
            };
            let segments: Vec<&str> = class_path.iter().map(String::as_str).collect();
            let Some(class) = self.find_fqn(cx.file, &segments) else {
                if import.wildcard {
                    continue;
                }
                return None;
            };
            match self.probe(class, name, &mut Vec::new()) {
                Probe::Found(id, _) if !import.wildcard => return Some(id),
                Probe::Found(id, _) => wildcard.push(id),
                Probe::Unknown | Probe::Conflict if !import.wildcard => return None,
                Probe::Absent | Probe::Unknown | Probe::Conflict => {}
            }
        }
        wildcard.dedup();
        match wildcard[..] {
            [only] => Some(only),
            _ => None,
        }
    }

    /// Kotlin top-level function: explicit import, then the file's package, then star imports.
    fn top_level(&self, cx: &Cx<'a, '_>, name: &str) -> Option<&'a str> {
        let facts = cx.facts;
        // `Name()` with a class of that name in view may be its constructor.
        if self
            .class_named(cx.file, facts, cx.ctx.scope, name)
            .is_some()
        {
            return None;
        }
        let explicit = facts
            .imports
            .iter()
            .filter(|i| !i.wildcard && !i.is_static)
            .find(|i| i.alias.as_deref().or(i.path.last().map(String::as_str)) == Some(name));
        if let Some(import) = explicit {
            let (original, pkg) = import.path.split_last()?;
            return self.function_in(cx.file, &pkg.join("."), original);
        }
        if let Some(id) = self.function_in(cx.file, &facts.package, name) {
            return Some(id);
        }
        let mut hits: Vec<&str> = facts
            .imports
            .iter()
            .filter(|i| i.wildcard && !i.is_static)
            .filter_map(|i| self.function_in(cx.file, &i.path.join("."), name))
            .collect();
        hits.dedup();
        match hits[..] {
            [only] => Some(only),
            _ => None,
        }
    }

    fn function_in(&self, from: &Path, package: &str, name: &str) -> Option<&'a str> {
        let files = self.funcs.get(&(package, name))?;
        let file = nearest(from, files.iter().map(|f| (*f, 0)))?.0;
        self.symbols.get(&(file, None, name)).copied()
    }

    /// The repo class a (possibly dotted) type name written in `file` refers to.
    fn class_named(
        &self,
        file: &'a Path,
        facts: &'a JvmFileFacts,
        context: Option<usize>,
        written: &str,
    ) -> Option<ClassRef<'a>> {
        let segments: Vec<&str> = written.split('.').collect();
        if let Some(head) = self.simple_class(file, facts, context, segments[0]) {
            return self.descend(head, &segments[1..]);
        }
        (segments.len() > 1).then(|| self.find_fqn(file, &segments))?
    }

    fn simple_class(
        &self,
        file: &'a Path,
        facts: &'a JvmFileFacts,
        context: Option<usize>,
        name: &str,
    ) -> Option<ClassRef<'a>> {
        if self.shadowed_by_inherited_type(file, facts, context, name) {
            return None;
        }
        let mut visible = vec![None];
        let mut chain = context;
        while let Some(i) = chain {
            visible.push(Some(i));
            chain = facts.scopes[i].outer;
        }
        let local: Vec<ClassRef> = facts
            .scopes
            .iter()
            .enumerate()
            .filter(|(_, s)| s.name.as_deref() == Some(name) && visible.contains(&s.outer))
            .map(|(i, _)| (file, i))
            .collect();
        match local[..] {
            [only] => return Some(only),
            [] => {}
            _ => return None,
        }
        let explicit = facts
            .imports
            .iter()
            .filter(|i| !i.wildcard && !i.is_static)
            .find(|i| i.alias.as_deref().or(i.path.last().map(String::as_str)) == Some(name));
        if let Some(import) = explicit {
            let segments: Vec<&str> = import.path.iter().map(String::as_str).collect();
            return self.find_fqn(file, &segments);
        }
        if let Some(found) = self.tops.get(&(facts.package.as_str(), name)) {
            return nearest(file, found.iter().copied());
        }
        let mut hits: Vec<ClassRef> = Vec::new();
        for import in facts.imports.iter().filter(|i| i.wildcard && !i.is_static) {
            let package = import.path.join(".");
            if let Some(found) = self.tops.get(&(package.as_str(), name)) {
                hits.extend(nearest(file, found.iter().copied()));
            }
        }
        match hits[..] {
            [only] => Some(only),
            _ => None,
        }
    }

    /// A member type `name` inherited by an enclosing class (or possibly so, through an
    /// unresolved base) wins over the package and imports, and over outer classes' own.
    fn shadowed_by_inherited_type(
        &self,
        file: &'a Path,
        facts: &'a JvmFileFacts,
        context: Option<usize>,
        name: &str,
    ) -> bool {
        let depth = self.depth.get();
        if depth > MAX_TYPE_DEPTH {
            return true;
        }
        self.depth.set(depth + 1);
        let mut chain = context;
        let mut shadowed = false;
        while let Some(i) = chain {
            if declares_nested(facts, i, name) {
                break;
            }
            if self.may_inherit_type((file, i), name, &mut Vec::new()) {
                shadowed = true;
                break;
            }
            chain = facts.scopes[i].outer;
        }
        self.depth.set(depth);
        shadowed
    }

    fn may_inherit_type(
        &self,
        class: ClassRef<'a>,
        name: &str,
        seen: &mut Vec<ClassRef<'a>>,
    ) -> bool {
        let (file, i) = class;
        let facts = &self.files[file];
        let scope = &facts.scopes[i];
        if scope.name.is_none() {
            return true;
        }
        for base in &scope.bases {
            let Some(found) = self.class_named(file, facts, scope.outer, base) else {
                if INERT_BASES.contains(&base.as_str()) {
                    continue;
                }
                return true;
            };
            if declares_nested(&self.files[found.0], found.1, name) {
                return true;
            }
            if !seen.contains(&found) {
                seen.push(found);
                if self.may_inherit_type(found, name, seen) {
                    return true;
                }
            }
        }
        false
    }

    /// `a.b.C` or `a.b.C.Inner`: the longest declared package prefix that holds the class.
    fn find_fqn(&self, from: &Path, segments: &[&str]) -> Option<ClassRef<'a>> {
        for split in (0..segments.len()).rev() {
            let package = segments[..split].join(".");
            if let Some(found) = self.tops.get(&(package.as_str(), segments[split])) {
                let top = nearest(from, found.iter().copied())?;
                return self.descend(top, &segments[split + 1..]);
            }
        }
        None
    }

    fn descend(&self, mut class: ClassRef<'a>, nested: &[&str]) -> Option<ClassRef<'a>> {
        for name in nested {
            let scopes = &self.files[class.0].scopes;
            let mut hits = scopes
                .iter()
                .enumerate()
                .filter(|(_, s)| s.outer == Some(class.1) && s.name.as_deref() == Some(*name));
            let (i, _) = hits.next()?;
            if hits.next().is_some() {
                return None;
            }
            class = (class.0, i);
        }
        Some(class)
    }
}

fn declares_nested(facts: &JvmFileFacts, class: usize, name: &str) -> bool {
    facts
        .scopes
        .iter()
        .any(|s| s.outer == Some(class) && s.name.as_deref() == Some(name))
}

struct Cx<'a, 'c> {
    file: &'a Path,
    facts: &'a JvmFileFacts,
    ctx: &'c JvmCallContext,
}

/// The candidate sharing the most leading path components with `from`; a tie is `None`, so
/// `expect`/`actual` halves resolve to the nearest source set and nothing else guesses.
fn nearest<'a>(
    from: &Path,
    candidates: impl Iterator<Item = ClassRef<'a>>,
) -> Option<ClassRef<'a>> {
    let scored: Vec<(usize, ClassRef)> = candidates
        .map(|c| {
            let shared = from
                .components()
                .zip(c.0.components())
                .take_while(|(a, b)| a == b)
                .count();
            (shared, c)
        })
        .collect();
    let best = scored.iter().map(|(n, _)| *n).max()?;
    let mut top = scored.iter().filter(|(n, _)| *n == best);
    let (_, only) = top.next()?;
    top.next().is_none().then_some(*only)
}

#[cfg(test)]
mod tests;
