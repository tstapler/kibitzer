//! Per-language symbol extraction — turns an already-parsed tree-sitter `Tree` into
//! `SymbolNode`s (types, interfaces, functions, methods). Mirrors `rules.rs`'s
//! table-driven `LangRuleConfig`/`lang_config` shape: a per-`Language` table of node-kind
//! strings (`LangSymbolConfig`/`lang_symbol_config`) drives a single generic recursive
//! walker (`extract_symbols_for_file`) instead of hand-rolling per-language walk
//! functions.
//!
//! Node-kind names and field names below were verified against real `to_sexp()` output
//! (Task 1.2.1a), not guessed from grammar docs — see the Pattern Decisions/Pitfalls
//! research this plan cites. Notably:
//! - Go's `type_declaration` wraps one or more `type_spec` children (grouped
//!   `type (...)` blocks produce several); each `type_spec` carries `name` and `type`
//!   fields, and is classified `Interface` iff its `type` field is `interface_type`,
//!   else `Type`.
//! - Go's `function_declaration`/`method_declaration` name fields never include a
//!   trailing `[T any]` type-parameter list — that's a sibling `type_parameters` field,
//!   not part of `name`'s text — so generic-parameter stripping is defensive-only for Go,
//!   not load-bearing. Same for TS: `type_parameters` is a distinct field from `name` on
//!   `class_declaration`/`function_declaration`. `strip_generic_params` is still applied
//!   unconditionally per the Pattern Decisions table, in case a future language's grammar
//!   folds generics into the name text.
//! - TS/JS export detection: an exported declaration is always reached via
//!   `export_statement`'s `declaration` field in this grammar (verified for
//!   interface/class/type-alias/function) — there was no direct-child-without-a-field
//!   case in practice, so `is_exported` just checks the immediate parent's kind.
//!
//! This function takes no `GrammarCache` and does no file I/O — the caller (`arch_model.rs`'s
//! `build_model`, or `lsp.rs`'s `document_symbols_for_file`) parses the tree and owns the
//! file path; `SymbolNode::file` is left empty (`PathBuf::new()`) here for the caller to fill
//! in, since `extract_symbols_for_file`'s signature (Story 1.2.2) takes no file path.

use std::cell::Cell;
use std::path::PathBuf;

use tree_sitter::{Node, Tree};

use crate::arch_model::{AccessKind, SymbolKind, SymbolNode, TypeRelationKind};
use crate::checker::Language;
use crate::language_caps::LanguageCapabilities;
use crate::local_types::{GO, LocalTypes};
use crate::node_kind::{
    GoKind, JavaKind, JavaScriptKind, KotlinKind, PythonKind, RustKind, TsxKind, TypeScriptKind,
};
use crate::rust_syntax::RustProdContext;

/// Per-`Language` table of node-kind strings driving symbol extraction — the
/// type/interface sibling of `rules.rs`'s `LangRuleConfig`.
struct LangSymbolConfig {
    /// Node kinds that introduce a `Type` symbol on their own (not via `class_declaration`,
    /// which is checked unconditionally regardless of language — see `classify_node`).
    /// Go's `type_declaration` is handled specially (it can wrap multiple `type_spec`
    /// children, each independently classified `Type`/`Interface`), so this list exists
    /// mainly so `Story 1.2.1`'s AC (`type_kinds == &["type_declaration"]` for Go) has a
    /// place to live, and so TS's `type_alias_declaration` has one too.
    type_kinds: &'static [&'static str],
    /// Node kinds that always classify as `Interface` (TS's `interface_declaration`). Go
    /// has none here — Go interfaces are a `type_spec` variant, differentiated inline.
    interface_kinds: &'static [&'static str],
    /// Declaration-like node kinds checked for `Function`/`Method` classification.
    /// Reuses (duplicated, not shared) `rules.rs::lang_config`'s function-kind lists,
    /// since the two tables serve different rule sets and are expected to diverge later.
    /// A kind here without a resolvable `name` field (e.g. an anonymous `arrow_function`)
    /// simply produces no symbol — `classify_node` skips it rather than erroring.
    function_kinds: &'static [&'static str],
    /// Locates a declaration's name node. Field-based (`child_by_field_name("name")`)
    /// for every symbol-producing node kind in Go/TS/Tsx/JS (verified via `to_sexp()`).
    name_finder: fn(Node) -> Option<Node>,
    /// Whether a declaration is exported. Go: uppercase-first-letter of the name text
    /// (second arg is the source, needed to read that text). TS/JS: whether the
    /// immediate parent is an `export_statement`.
    is_exported: fn(Node, &str) -> bool,
}

fn field_name(node: Node) -> Option<Node> {
    node.child_by_field_name("name")
}

fn go_is_exported(node: Node, source: &str) -> bool {
    node.child_by_field_name("name")
        .map(|n| node_text(n, source))
        .and_then(|text| text.chars().next())
        .map(|c| c.is_uppercase())
        .unwrap_or(false)
}

// SEAM(typed-node-kind-migration): `export_statement` is shared TypeScript/Tsx/JavaScript
// vocabulary reached from one function body — see ADR-001.
fn js_ts_is_exported(node: Node, _source: &str) -> bool {
    node.parent()
        .map(|p| p.kind() == "export_statement")
        .unwrap_or(false)
}

/// Python: exported iff the name doesn't start with `_` (PEP 8 module-level convention).
fn python_is_exported(node: Node, source: &str) -> bool {
    node.child_by_field_name("name")
        .map(|n| node_text(n, source))
        .map(|text| !text.starts_with('_'))
        .unwrap_or(false)
}

/// Returns `node`'s first direct (positional, not field-based) child of the given kind —
/// the same "don't assume a field exists, look it up by kind" workaround `rules.rs`'s
/// `kotlin_body`/`kotlin_params` establish, applied here to Java/Kotlin's `modifiers`
/// node (verified via `to_sexp()`/`field_name_for_child`: `modifiers` is a positional
/// child of `class_declaration`/`interface_declaration`/`method_declaration`, not a
/// field — e.g. `(class_declaration (modifiers (public)) name: ... )`).
/// Non-goal (typed-node-kind-migration, Story 3.2.1 — see ADR-001): intentionally
/// generic over `kind: &str` rather than a `<Lang>Kind`, since it's shared by
/// `java_is_exported`/`kotlin_is_exported`/`kotlin_is_interface` below for both named
/// container nodes (`"modifiers"`/`"visibility_modifier"`, both `"named": true`) and the
/// anonymous keyword tokens they wrap (`"public"`/`"private"`/`"internal"`/`"interface"`,
/// all `"named": false` in `java.json`/`kotlin.json` — confirmed by inspecting both
/// files). Typing only the container-node calls would leave the actual decision-bearing
/// keyword check as a raw string anyway, so the whole helper stays generic.
fn find_child_by_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).find(|c| c.kind() == kind)
}

/// Java: exported iff a `public` modifier is present among `modifiers`'s children.
/// Package-private/no-modifier declarations are `exported: false`.
fn java_is_exported(node: Node, _source: &str) -> bool {
    find_child_by_kind(node, "modifiers")
        .map(|m| find_child_by_kind(m, "public").is_some())
        .unwrap_or(false)
}

/// Kotlin's default visibility is public (the inverse of Java's default) — exported iff
/// neither a `private` nor `internal` `visibility_modifier` is present. Verified via
/// `to_sexp()`: `modifiers` wraps a `visibility_modifier` node whose own child is the
/// literal keyword (`private`/`internal`/`public`); a declaration with no `modifiers`
/// child at all has no visibility keyword in source and is public by default.
fn kotlin_is_exported(node: Node, _source: &str) -> bool {
    let Some(modifiers) = find_child_by_kind(node, "modifiers") else {
        return true;
    };
    let mut cursor = modifiers.walk();
    !modifiers
        .children(&mut cursor)
        .filter(|c| c.kind() == "visibility_modifier")
        .any(|vis| {
            find_child_by_kind(vis, "private").is_some()
                || find_child_by_kind(vis, "internal").is_some()
        })
}

/// Kotlin has no distinct `interface_declaration` node kind — `interface` is a
/// positional keyword child of `class_declaration` (`kind() == "interface"`) rather than
/// a modifier or field, verified via `to_sexp()` (this was explicitly *not* assumed, per
/// the pitfalls research's warning that Kotlin already broke one assumption in
/// `rules.rs`). A plain class's first keyword child is `"class"` instead. Non-goal, same
/// as `java_is_exported`/`kotlin_is_exported` above: `"interface"` is `"named": false` in
/// `kotlin.json`, so there's no `KotlinKind` variant to convert this to.
fn kotlin_is_interface(node: Node) -> bool {
    find_child_by_kind(node, "interface").is_some()
}

/// Rust: exported iff a plain, unrestricted `pub` is present. `pub(crate)`/
/// `pub(super)`/`pub(in path)` wrap a further named child inside `visibility_modifier`
/// (verified via `to_sexp()`: `pub(crate) enum Color` produces `(visibility_modifier
/// (crate))`, `pub(super) fn f` produces `(visibility_modifier (super))`, plain `pub fn`
/// produces an empty `(visibility_modifier)`) — those restricted forms don't count as
/// truly exported, the same restricted-visibility exclusion Kotlin's `internal` gets. No
/// `visibility_modifier` child at all means private (Rust's default), same as Go's
/// lowercase-first-letter default.
fn rust_is_exported(node: Node, _source: &str) -> bool {
    let mut cursor = node.walk();
    match node
        .children(&mut cursor)
        .find(|c| RustKind::of(*c) == RustKind::VisibilityModifier)
    {
        Some(vis) => vis.named_child_count() == 0,
        None => false,
    }
}

/// Rust has no `interface`/`class` keyword marking a `trait_item` as special the way
/// Kotlin's `class_declaration` needs disambiguating — `trait_item` is already its own
/// distinct node kind (see `interface_kinds` below), so no analogous helper is needed.
///
/// Walks up to the enclosing `impl_item` (if any) and reads its `type` field — the Self
/// type an impl block implements methods for (e.g. `S` in both `impl S` and `impl Trait
/// for S`, verified via `to_sexp()`: both produce a `type` field, `impl_item` additionally
/// carries a `trait` field only for the latter). Unlike every other language's
/// method/parent lookup (which reads an ancestor's `name` field), this reads `type` —
/// `impl_item` has no name of its own. `strip_generic_params` handles a generic Self type
/// (`impl<T> Foo<T>` has `type: (generic_type type: (type_identifier) ...)`, whose full
/// text is `Foo<T>`) the same way it handles a generic function name elsewhere.
pub(crate) fn rust_impl_type_name(node: Node, source: &str) -> Option<String> {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if RustKind::of(n) == RustKind::ImplItem {
            return n
                .child_by_field_name("type")
                .map(|t| strip_generic_params(node_text(t, source)));
        }
        cur = n.parent();
    }
    None
}

/// The trait a body-carrying `function_item` is a default method of: its direct parent is the
/// `declaration_list` of a `trait_item` (a nested `fn` inside a default method is not one).
/// `function_signature_item` declarations never reach here, so they yield no symbol.
fn rust_trait_default_owner(node: Node, source: &str) -> Option<String> {
    let list = node.parent()?;
    let owner = list.parent()?;
    if RustKind::of(owner) != RustKind::TraitItem || RustKind::of(list) != RustKind::DeclarationList
    {
        return None;
    }
    owner
        .child_by_field_name("name")
        .map(|n| strip_generic_params(node_text(n, source)))
}

/// The implemented trait of the nearest enclosing `impl Trait for X` (`None` for inherent
/// impls). The module path is dropped and generic arguments kept, so `From<A>` and `From<B>`
/// stay distinct and `fmt::Display` equals `Display`.
fn rust_impl_trait_name(node: Node, source: &str) -> Option<String> {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if RustKind::of(n) == RustKind::ImplItem {
            let tr = n.child_by_field_name("trait")?;
            let (path, args) = if RustKind::of(tr) == RustKind::GenericType {
                let base = tr.child_by_field_name("type")?;
                let args = tr
                    .child_by_field_name("type_arguments")
                    .map_or("", |a| node_text(a, source));
                (node_text(base, source), args)
            } else {
                (node_text(tr, source), "")
            };
            let last = path.rsplit("::").next().unwrap_or(path).trim();
            let args: String = args.split_whitespace().collect::<Vec<_>>().join(" ");
            return Some(format!("{last}{args}"));
        }
        cur = n.parent();
    }
    None
}

/// Textual `self.`/`Self::` scan of a body. Linear in the body, and every body is already
/// inside the Rust size and depth caps (`GrammarCache::parse` refuses over-cap files).
fn rust_body_accesses_self(body: &str) -> bool {
    body.contains("self.") || body.contains("Self::")
}

fn lang_symbol_config(lang: Language) -> LangSymbolConfig {
    match lang {
        Language::Go => LangSymbolConfig {
            type_kinds: &["type_declaration"],
            interface_kinds: &[],
            function_kinds: &["function_declaration", "method_declaration"],
            name_finder: field_name,
            is_exported: go_is_exported,
        },
        Language::TypeScript => LangSymbolConfig {
            type_kinds: &["type_alias_declaration"],
            interface_kinds: &["interface_declaration"],
            function_kinds: &[
                "function_declaration",
                "function_expression",
                "generator_function_declaration",
                "method_definition",
                "arrow_function",
            ],
            name_finder: field_name,
            is_exported: js_ts_is_exported,
        },
        Language::Tsx => lang_symbol_config(Language::TypeScript),
        Language::JavaScript => LangSymbolConfig {
            type_kinds: &[],
            interface_kinds: &[],
            function_kinds: &[
                "function_declaration",
                "function_expression",
                "generator_function_declaration",
                "method_definition",
                "arrow_function",
            ],
            name_finder: field_name,
            is_exported: js_ts_is_exported,
        },
        Language::Python => LangSymbolConfig {
            // `class_definition` is checked here (not via the universal
            // `class_declaration` branch `classify_node` special-cases — Python's kind
            // literal is different) — matching JS's `interface_kinds`-empty precedent
            // since Python has no first-class interface node (`Protocol` is a library
            // convention, not grammar-level).
            type_kinds: &["class_definition"],
            interface_kinds: &[],
            function_kinds: &["function_definition"],
            name_finder: field_name,
            is_exported: python_is_exported,
        },
        Language::Java => LangSymbolConfig {
            // `class_declaration` is redundantly listed even though `classify_node`'s
            // universal branch already classifies it as `Type` — self-documents Story
            // 5.2.1's AC directly in the table.
            type_kinds: &[
                "class_declaration",
                "enum_declaration",
                "record_declaration",
            ],
            interface_kinds: &["interface_declaration"],
            // Java has no free functions — every `method_declaration` classifies as
            // `Method` in `classify_node`'s language-specific branch below, never
            // `Function`.
            function_kinds: &["method_declaration", "constructor_declaration"],
            name_finder: field_name,
            is_exported: java_is_exported,
        },
        Language::Kotlin => LangSymbolConfig {
            // Kotlin's `class_declaration` also covers interfaces (see
            // `kotlin_is_interface`) — `classify_node`'s universal
            // `kind == "class_declaration"` branch is guarded by a Kotlin-specific check
            // before defaulting to `Type`, so `type_kinds`/`interface_kinds` are both left
            // empty here; the real dispatch lives in `classify_node`.
            type_kinds: &[],
            interface_kinds: &[],
            function_kinds: &["function_declaration", "secondary_constructor"],
            name_finder: field_name,
            is_exported: kotlin_is_exported,
        },
        Language::Rust => LangSymbolConfig {
            type_kinds: &["struct_item", "enum_item", "union_item"],
            interface_kinds: &["trait_item"],
            // `function_item` covers free functions and impl/trait methods alike (one
            // node kind — verified via `to_sexp()`); `classify_node`'s Rust branch below
            // tells them apart by walking up for an enclosing `impl_item`, the same
            // enclosing-ancestor pattern Python/Kotlin use for `class_definition`/
            // `class_declaration`. A trait method *declaration* with no body
            // (`function_signature_item`) is a distinct kind, deliberately excluded —
            // it produces no symbol, matching Go interface methods never appearing here.
            function_kinds: &["function_item"],
            name_finder: field_name,
            is_exported: rust_is_exported,
        },
        // Architecture-model symbol extraction isn't implemented for shell scripts (they
        // have no types, and no parameter lists for call-graph analysis) — empty kinds
        // make a `.sh` file parse to zero symbols instead of being half-supported.
        Language::Bash => LangSymbolConfig {
            type_kinds: &[],
            interface_kinds: &[],
            function_kinds: &[],
            name_finder: field_name,
            is_exported: |_, _| false,
        },
    }
}

/// Node kinds that introduce a function or method symbol in `lang`.
pub(crate) fn function_kinds(lang: Language) -> &'static [&'static str] {
    lang_symbol_config(lang).function_kinds
}

fn node_text<'a>(node: Node, source: &'a str) -> &'a str {
    &source[node.byte_range()]
}

/// Strips a trailing `[...]`/`<...>` type-parameter list from a raw name, per the
/// Pattern Decisions table's generic-identity rule (`F[T any]` → `F`). Defensive: in
/// every grammar verified for this epic, the `name` field's text never actually includes
/// the type-parameter list (it's a sibling field), but this guards against a future
/// language folding them together.
pub(crate) fn strip_generic_params(name: &str) -> String {
    match name.find(['[', '<']) {
        Some(idx) => name[..idx].to_string(),
        None => name.to_string(),
    }
}

/// Accepted v1 limitation (Epic 5.2 goal, `plan.md`): this owner-qualified id scheme
/// resolves same-named methods on *different* types, but doesn't disambiguate Java
/// method **overloading** — two methods with the same name and parent but different
/// parameter lists (e.g. `save(String)`/`save(String, int)` on one class) collide on the
/// same id, since arity/parameter types aren't part of it. Whichever overload
/// `extract_symbols_for_file` visits last for a given `parent`/`name` pair is the one
/// that survives in `PackageNode::symbols` (last-extraction-wins) — an explicit v1
/// decision, not an undiscovered gap. Not fixed speculatively; revisit only if a real
/// ambiguous-lookup report comes in.
pub(crate) fn build_id(package_path: &str, parent: Option<&str>, name: &str) -> String {
    match parent {
        Some(p) => format!("{package_path}::{p}.{name}"),
        None => format!("{package_path}::{name}"),
    }
}

/// The type inside any pointers and parentheses: `T` for `*(T)`.
pub(crate) fn go_unwrap_type(mut ty: Node<'_>) -> Option<Node<'_>> {
    while matches!(
        GoKind::of(ty),
        GoKind::PointerType | GoKind::ParenthesizedType
    ) {
        let mut cursor = ty.walk();
        // A comment is a named child too: `* /* c */ T`.
        let inner = ty
            .named_children(&mut cursor)
            .find(|c| GoKind::of(*c) != GoKind::Comment);
        ty = inner?;
    }
    Some(ty)
}

/// Go method/parent detection: the `receiver` field is a `parameter_list` wrapping one
/// `parameter_declaration`, whose `type` field is either the receiver type's identifier
/// directly (value receiver) or a `pointer_type` wrapping it, either possibly parenthesized. Type
/// arguments are dropped (`*Stack[T]` -> `Stack`) so the name matches the type's declaration.
pub(crate) fn go_receiver_type_name(method: Node, source: &str) -> Option<String> {
    let receiver = method.child_by_field_name("receiver")?;
    let mut cursor = receiver.walk();
    let decl = receiver
        .children(&mut cursor)
        .find(|c| GoKind::of(*c) == GoKind::ParameterDeclaration)?;
    let ty = go_unwrap_type(decl.child_by_field_name("type")?)?;
    let ident = if GoKind::of(ty) == GoKind::GenericType {
        ty.child_by_field_name("type")?
    } else {
        ty
    };
    Some(node_text(ident, source).to_string())
}

/// Method/parent detection for TS/JS/Python/Java/Kotlin: walk up ancestors (skipping
/// transparently through wrapper nodes like Python's `decorated_definition`, since we
/// only test each ancestor's own `kind()`) until one matches `target_kinds`, then read
/// its `name` field. TS/JS pass `&["class_declaration"]`; Python passes
/// `&["class_definition"]`; Java passes every type-declaration kind a method can live in
/// (`class_declaration`/`interface_declaration`/`enum_declaration`/`record_declaration`);
/// Kotlin passes `&["class_declaration"]` (covers both class and interface, since Kotlin
/// has no distinct interface node kind — see `kotlin_is_interface`).
// SEAM(typed-node-kind-migration): `target_kinds` is a per-caller kind-name slice shared
// across TS/JS/Python/Java/Kotlin call sites, each spelling a different grammar's kind —
// see ADR-001.
fn enclosing_kind_name(node: Node, source: &str, target_kinds: &[&str]) -> Option<String> {
    let mut cur = node.parent();
    while let Some(n) = cur {
        if target_kinds.contains(&n.kind()) {
            return n
                .child_by_field_name("name")
                .map(|nm| node_text(nm, source).to_string());
        }
        cur = n.parent();
    }
    None
}

const JAVA_TYPE_KINDS: &[&str] = &[
    "class_declaration",
    "interface_declaration",
    "enum_declaration",
    "record_declaration",
];

/// Go's `type_declaration` can wrap multiple `type_spec` children (a grouped
/// `type (...)` block) — each is classified and emitted independently.
fn go_type_declaration_symbols(
    node: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<SymbolNode>,
) {
    let mut cursor = node.walk();
    for spec in node
        .children(&mut cursor)
        .filter(|c| GoKind::of(*c) == GoKind::TypeSpec)
    {
        let Some(name_node) = spec.child_by_field_name("name") else {
            continue;
        };
        let name = strip_generic_params(node_text(name_node, source));
        let kind = match spec.child_by_field_name("type") {
            Some(t) if GoKind::of(t) == GoKind::InterfaceType => SymbolKind::Interface,
            _ => SymbolKind::Type,
        };
        let exported = go_is_exported(spec, source);
        let line = spec.start_position().row + 1;
        let id = build_id(package_path, None, &name);
        out.push(SymbolNode {
            id,
            name,
            kind,
            file: PathBuf::new(),
            line,
            exported,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        });
    }
}

fn classify_node(
    node: Node,
    language: Language,
    cfg: &LangSymbolConfig,
    source: &str,
    package_path: &str,
) -> Option<SymbolNode> {
    let kind = node.kind();

    let symbol_kind = if kind == "class_declaration" {
        // Universal across TS/Tsx/JS/Java regardless of `type_kinds`/`interface_kinds`
        // membership — Story 1.2.1's AC groups class_declaration under Type for every
        // JS-family language, including JS itself (whose type_kinds/interface_kinds are
        // both empty). Kotlin is the one exception: it has no distinct
        // `interface_declaration` node kind, so a `class_declaration` whose first
        // positional child is the `interface` keyword must classify as `Interface`
        // instead (see `kotlin_is_interface`) — guarded here rather than folded into the
        // universal case, since every other language's `class_declaration` is never an
        // interface.
        if language == Language::Kotlin && kotlin_is_interface(node) {
            SymbolKind::Interface
        } else {
            SymbolKind::Type
        }
    } else if cfg.interface_kinds.contains(&kind) {
        SymbolKind::Interface
    } else if cfg.type_kinds.contains(&kind) {
        SymbolKind::Type
    } else if cfg.function_kinds.contains(&kind) {
        if language == Language::Go {
            // Branch guard already guarantees a Go node — `receiver` is a field lookup,
            // not a `.kind()` comparison, so there's nothing else here to type.
            if node.child_by_field_name("receiver").is_some() {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }
        } else if language == Language::Java {
            // Java has no free functions — `method_declaration` is always a Method,
            // never a Function; every one has a parent type (accepted v1 limitation:
            // overloaded methods on the same type collide on this owner-qualified id —
            // see the module-level note near `build_id`/Epic 5.2's goal in plan.md,
            // last-extraction-wins in `PackageNode::symbols`, not fixed for v1).
            SymbolKind::Method
        } else if language == Language::Kotlin {
            if enclosing_kind_name(node, source, &["class_declaration"]).is_some() {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }
        } else if language == Language::Python {
            if enclosing_kind_name(node, source, &["class_definition"]).is_some() {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }
        } else if language == Language::Rust {
            if rust_impl_type_name(node, source).is_some() {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }
        } else if language == Language::JavaScript {
            // Was a raw `kind == "method_definition"` fallback reached by process of
            // elimination (only TypeScript/Tsx/JavaScript remain once Go/Java/Kotlin/
            // Python/Rust are excluded above) — split into explicit per-language branches
            // here so each gets its own grammar's typed `Kind`, matching the branches
            // above rather than leaving one raw comparison behind.
            if JavaScriptKind::of(node) == JavaScriptKind::MethodDefinition {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }
        } else if language == Language::Tsx {
            if TsxKind::of(node) == TsxKind::MethodDefinition {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }
        } else {
            // Only Language::TypeScript remains here (Language is an 8-variant enum and
            // the other 7 are all excluded above).
            if TypeScriptKind::of(node) == TypeScriptKind::MethodDefinition {
                SymbolKind::Method
            } else {
                SymbolKind::Function
            }
        }
    } else {
        return None;
    };

    // Kotlin's `secondary_constructor` has no name child; surface it as `constructor` so
    // the pull-up-constructor-body checker can recognise it.
    let name = if language == Language::Kotlin && kind == "secondary_constructor" {
        "constructor".to_string()
    } else {
        let name_node = (cfg.name_finder)(node)?;
        strip_generic_params(node_text(name_node, source))
    };
    let exported = (cfg.is_exported)(node, source);
    let line = node.start_position().row + 1;

    let trait_default = (language == Language::Rust && symbol_kind == SymbolKind::Function)
        .then(|| rust_trait_default_owner(node, source))
        .flatten();
    let parent = if let Some(owner) = trait_default.clone() {
        Some(owner)
    } else if symbol_kind == SymbolKind::Method {
        match language {
            Language::Go => go_receiver_type_name(node, source),
            Language::Java => enclosing_kind_name(node, source, JAVA_TYPE_KINDS),
            Language::Kotlin => enclosing_kind_name(node, source, &["class_declaration"]),
            Language::Python => enclosing_kind_name(node, source, &["class_definition"]),
            Language::Rust => rust_impl_type_name(node, source),
            _ => enclosing_kind_name(node, source, &["class_declaration"]),
        }
    } else {
        None
    };

    let id = build_id(package_path, parent.as_deref(), &name);

    let is_fn = matches!(symbol_kind, SymbolKind::Function | SymbolKind::Method);
    let delegating = if is_fn && call_graph_supports(language) {
        node.child_by_field_name("body").and_then(delegating_call)
    } else if is_fn && language == Language::Rust {
        crate::rust_calls::delegating_call(node, source)
    } else {
        None
    };
    // Python, Java and Kotlin: `call_graph_supports` is false, so `delegating` is `None` there.
    let forward = is_fn
        .then(|| crate::delegation_shape::delegation(language, node, source))
        .flatten();
    let is_pure_delegation = delegating.is_some() || forward.is_some();
    let is_constant_return = matches!(symbol_kind, SymbolKind::Function | SymbolKind::Method)
        && if call_graph_supports(language) {
            node.child_by_field_name("body")
                .is_some_and(is_single_literal_return)
        } else {
            crate::constant_return::is_constant_return(language, node, source)
        };
    let delegation_field = if language == Language::Rust {
        (symbol_kind == SymbolKind::Method)
            .then(|| rust_delegation_field(node, source))
            .flatten()
    } else if let Some(forward) = forward {
        forward.field.filter(|_| symbol_kind == SymbolKind::Method)
    } else {
        delegating
            .filter(|_| symbol_kind == SymbolKind::Method)
            .and_then(|call| delegation_field_from_call(node, call, language, source))
    };

    let params = if matches!(symbol_kind, SymbolKind::Function | SymbolKind::Method) {
        extract_params(node, language, source)
    } else {
        Vec::new()
    };

    let rust_fn = language == Language::Rust
        && matches!(symbol_kind, SymbolKind::Function | SymbolKind::Method);
    let via_trait = rust_fn
        .then(|| rust_impl_trait_name(node, source))
        .flatten();
    let accesses_self = rust_fn
        && node
            .child_by_field_name("body")
            .is_some_and(|b| rust_body_accesses_self(node_text(b, source)));

    Some(SymbolNode {
        id,
        name,
        kind: symbol_kind,
        file: PathBuf::new(),
        line,
        exported,
        parent,
        is_pure_delegation,
        is_constant_return,
        delegation_field,
        params,
        used_as_value: false,
        in_trait_impl: via_trait.is_some(),
        is_test_code: false,
        via_trait,
        in_trait_default: trait_default.is_some(),
        accesses_self,
        end_line: matches!(symbol_kind, SymbolKind::Function | SymbolKind::Method)
            .then(|| node.end_position().row + 1),
    })
}

/// True if `node` is, or contains, an anonymous function (closure/arrow).
fn contains_anonymous_function(node: Node) -> bool {
    if ANONYMOUS_FUNCTION_KINDS.contains(&node.kind()) {
        return true;
    }
    let mut cursor = node.walk();
    node.children(&mut cursor).any(contains_anonymous_function)
}

/// `(name, type_text)` pairs for a function/method's parameters, receiver excluded. Go,
/// TypeScript/TSX and Rust; every other language returns empty. A Go `a, b int` group
/// yields one pair per name; an unnamed parameter yields `("", type)`. A Rust parameter
/// with a non-identifier pattern yields `("<pattern#N>", type)` (N = 0-based position
/// among non-`self` parameters) and the type has lifetimes erased.
// SEAM(typed-node-kind-migration): TS/TSX parameter kinds are matched by raw string
// since both grammars share the same spellings — see ADR-001.
fn extract_params(node: Node, language: Language, source: &str) -> Vec<(String, String)> {
    if !LanguageCapabilities::for_language(language).params {
        return Vec::new();
    }
    // The Kotlin grammar gives the parameter list no field name.
    let list = if language == Language::Kotlin {
        let mut c = node.walk();
        node.children(&mut c)
            .find(|n| n.kind() == "function_value_parameters")
    } else {
        node.child_by_field_name("parameters")
    };
    let Some(list) = list else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut cursor = list.walk();
    match language {
        Language::Go => {
            for decl in list.children(&mut cursor) {
                let Some(ty) = decl.child_by_field_name("type") else {
                    continue;
                };
                let mut ty_text = node_text(ty, source).to_string();
                match decl.kind() {
                    "parameter_declaration" => {}
                    "variadic_parameter_declaration" => ty_text.insert_str(0, "..."),
                    _ => continue,
                }
                let mut nc = decl.walk();
                let names: Vec<_> = decl.children_by_field_name("name", &mut nc).collect();
                if names.is_empty() {
                    out.push((String::new(), ty_text));
                } else {
                    out.extend(
                        names
                            .into_iter()
                            .map(|n| (node_text(n, source).to_string(), ty_text.clone())),
                    );
                }
            }
        }
        Language::TypeScript | Language::Tsx => {
            for param in list.children(&mut cursor) {
                if !matches!(param.kind(), "required_parameter" | "optional_parameter") {
                    continue;
                }
                let Some(pattern) = param.child_by_field_name("pattern") else {
                    continue;
                };
                // `this` is a type-only pseudo-parameter, not a real argument.
                if node_text(pattern, source) == "this" {
                    continue;
                }
                let ty = param
                    .child_by_field_name("type")
                    .map(|t| {
                        node_text(t, source)
                            .trim_start_matches(':')
                            .trim()
                            .to_string()
                    })
                    .unwrap_or_default();
                out.push((node_text(pattern, source).to_string(), ty));
            }
        }
        Language::Rust => {
            for param in list.named_children(&mut cursor) {
                if RustKind::of(param) != RustKind::Parameter {
                    continue;
                }
                let (Some(pattern), Some(ty)) = (
                    param.child_by_field_name("pattern"),
                    param.child_by_field_name("type"),
                ) else {
                    continue;
                };
                // `self: Box<Self>` parses as an ordinary parameter named `self`.
                if node_text(pattern, source) == "self" {
                    continue;
                }
                let name = rust_param_ident(pattern, source)
                    .unwrap_or_else(|| format!("{RUST_PATTERN_PREFIX}{}>", out.len()));
                out.push((name, NormalizedType::from_rust(node_text(ty, source)).0));
            }
        }
        // Non-goal (typed-node-kind-migration): per-language parameter kinds are raw strings, like TS above.
        Language::JavaScript => {
            for param in list.named_children(&mut cursor) {
                if param.kind() == "comment" {
                    continue;
                }
                let target = match param.kind() {
                    "assignment_pattern" => param.child_by_field_name("left"),
                    _ => Some(param),
                };
                let name = target
                    .filter(|t| {
                        t.kind() == "identifier"
                            || (t.kind() == "rest_pattern"
                                && t.named_child(0).is_some_and(|c| c.kind() == "identifier"))
                    })
                    .map_or_else(
                        || format!("{RUST_PATTERN_PREFIX}{}>", out.len()),
                        |t| node_text(t, source).to_string(),
                    );
                out.push((name, String::new()));
            }
        }
        // Non-goal (typed-node-kind-migration): per-language parameter kinds are raw strings, like TS above.
        Language::Python => {
            for param in list.named_children(&mut cursor) {
                let (name_node, ty) = match param.kind() {
                    "identifier" | "list_splat_pattern" | "dictionary_splat_pattern" => {
                        (Some(param), None)
                    }
                    "default_parameter" => (param.child_by_field_name("name"), None),
                    "typed_default_parameter" => (
                        param.child_by_field_name("name"),
                        param.child_by_field_name("type"),
                    ),
                    "typed_parameter" => (param.named_child(0), param.child_by_field_name("type")),
                    // py2 tuple parameter: a placeholder keeps later indices stable.
                    "tuple_pattern" => (Some(param), None),
                    // `*` / `/` separators and comments.
                    _ => continue,
                };
                let name = name_node
                    .filter(|n| {
                        matches!(
                            n.kind(),
                            "identifier" | "list_splat_pattern" | "dictionary_splat_pattern"
                        )
                    })
                    .map_or_else(
                        || format!("{RUST_PATTERN_PREFIX}{}>", out.len()),
                        |n| node_text(n, source).to_string(),
                    );
                // The receiver is not an argument; mirrors Go/Rust receiver exclusion.
                if out.is_empty() && matches!(name.as_str(), "self" | "cls") {
                    continue;
                }
                let ty = ty.map_or_else(String::new, |t| node_text(t, source).to_string());
                out.push((name, ty));
            }
        }
        // Non-goal (typed-node-kind-migration): per-language parameter kinds are raw strings, like TS above.
        Language::Java => {
            for param in list.named_children(&mut cursor) {
                match param.kind() {
                    "formal_parameter" => {
                        let (Some(name), Some(ty)) = (
                            param.child_by_field_name("name"),
                            param.child_by_field_name("type"),
                        ) else {
                            continue;
                        };
                        let dims = param
                            .child_by_field_name("dimensions")
                            .map_or("", |d| node_text(d, source));
                        out.push((
                            node_text(name, source).to_string(),
                            format!("{}{dims}", node_text(ty, source)),
                        ));
                    }
                    "spread_parameter" => {
                        let mut c = param.walk();
                        let name = param
                            .named_children(&mut c)
                            .find(|n| n.kind() == "variable_declarator")
                            .and_then(|d| d.child_by_field_name("name"));
                        let mut c = param.walk();
                        let ty = param.named_children(&mut c).find(|n| {
                            !matches!(
                                n.kind(),
                                "modifiers"
                                    | "annotation"
                                    | "marker_annotation"
                                    | "variable_declarator"
                            )
                        });
                        if let (Some(name), Some(ty)) = (name, ty) {
                            out.push((
                                node_text(name, source).to_string(),
                                format!("...{}", node_text(ty, source)),
                            ));
                        }
                    }
                    // `receiver_parameter` is a type-only pseudo-parameter.
                    _ => {}
                }
            }
        }
        // Non-goal (typed-node-kind-migration): per-language parameter kinds are raw strings, like TS above.
        Language::Kotlin => {
            let mut variadic = false;
            for child in list.named_children(&mut cursor) {
                match child.kind() {
                    "parameter_modifiers" => {
                        variadic = node_text(child, source).contains("vararg");
                    }
                    "parameter" => {
                        let mut c = child.walk();
                        let name = child
                            .named_children(&mut c)
                            .find(|n| n.kind() == "identifier");
                        let ty = child.named_child(1);
                        if let Some(name) = name {
                            let prefix = if variadic { "..." } else { "" };
                            let ty = ty.map_or("", |t| node_text(t, source));
                            out.push((
                                node_text(name, source).to_string(),
                                format!("{prefix}{ty}"),
                            ));
                        }
                        variadic = false;
                    }
                    _ => {}
                }
            }
        }
        Language::Bash => {
            debug_assert!(false, "params set for {language:?} without an arm")
        }
    }
    out
}

/// Prefix of the placeholder name for a Rust parameter bound by a destructuring pattern;
/// `parameter-object` never groups on it.
pub(crate) const RUST_PATTERN_PREFIX: &str = "<pattern#";

/// `x` for `x` and `mut x`; `None` for destructuring, `_` and other patterns.
fn rust_param_ident(pattern: Node, source: &str) -> Option<String> {
    match RustKind::of(pattern) {
        RustKind::Identifier => Some(node_text(pattern, source).to_string()),
        RustKind::MutPattern => {
            let mut cursor = pattern.walk();
            pattern
                .named_children(&mut cursor)
                .find(|c| RustKind::of(*c) == RustKind::Identifier)
                .map(|c| node_text(c, source).to_string())
        }
        _ => None,
    }
}

/// Type text with lifetimes erased, so `&'a Config` and `&'b Config` compare equal. A
/// newtype so raw and normalized text cannot be compared by accident.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct NormalizedType(pub(crate) String);

impl NormalizedType {
    /// Erases lifetime tokens (`'a`, `'_`, `'static`) and the punctuation they leave behind
    /// (`Foo<'a, T>` -> `Foo<T>`, `Foo<'_>` -> `Foo`, `dyn Tr + 'a` -> `dyn Tr`,
    /// `for<'a> Fn(&'a T)` -> `Fn(&T)`). Char literals (`'x'`) are kept.
    pub(crate) fn from_rust(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c == '\''
                && chars
                    .get(i + 1)
                    .is_some_and(|n| n.is_alphabetic() || *n == '_')
            {
                let mut j = i + 1;
                while chars
                    .get(j)
                    .is_some_and(|n| n.is_alphanumeric() || *n == '_')
                {
                    j += 1;
                }
                if chars.get(j) != Some(&'\'') {
                    while chars.get(j).is_some_and(|n| n.is_whitespace()) {
                        j += 1;
                    }
                    i = j;
                    continue;
                }
            }
            out.push(c);
            i += 1;
        }
        let mut s = out.split_whitespace().collect::<Vec<_>>().join(" ");
        loop {
            let before = s.len();
            for (from, to) in [
                ("<, ", "<"),
                ("<,", "<"),
                (", >", ">"),
                (",>", ">"),
                (", , ", ", "),
                (", ,", ","),
                (" + >", ">"),
                (" +>", ">"),
                (" + )", ")"),
                (" +)", ")"),
                ("dyn + ", "dyn "),
                ("impl + ", "impl "),
                ("for<> ", ""),
                ("for<>", ""),
                ("<>", ""),
            ] {
                s = s.replace(from, to);
            }
            if let Some(t) = s.strip_suffix(" +") {
                s = t.to_string();
            }
            if s.len() == before {
                break;
            }
        }
        NormalizedType(s)
    }
}

// SEAM(typed-node-kind-migration): raw `.kind()` comparisons against Go's
// `"block"`/`"statement_list"` and TS/JS's shared `"statement_block"`/`"comment"` —
// cross-grammar vocabulary, deliberately excluded per ADR-001's Option C.
///
/// A body's non-comment statements. Go wraps them in an inner `statement_list`
/// (absent for an empty `{}` body); TS/JS's `statement_block` holds them directly.
/// `"comment"` is filtered explicitly since it's a named node in both grammars, or a
/// one-statement function with a leading comment would miscount as two statements.
fn body_statements<'a>(body: Node<'a>) -> Vec<Node<'a>> {
    let list = match body.kind() {
        "block" => {
            let mut cursor = body.walk();
            match body
                .children(&mut cursor)
                .find(|c| c.kind() == "statement_list")
            {
                Some(list) => list,
                None => return Vec::new(),
            }
        }
        _ => body,
    };
    let mut cursor = list.walk();
    list.children(&mut cursor)
        .filter(|c| c.is_named() && c.kind() != "comment")
        .collect()
}

/// Shared node kind for a function/method call, across Go and TS/JS alike (verified via
/// `to_sexp()`) — named so the handful of comparisons below (and `walk_calls`') don't
/// repeat the raw string.
const CALL_EXPRESSION_KIND: &str = "call_expression";

// SEAM(typed-node-kind-migration): raw `.kind()` comparisons against Go/TS/JS's shared
// `"expression_statement"`/`"return_statement"`/`"expression_list"` vocabulary —
// cross-grammar, deliberately excluded per ADR-001's Option C.
///
/// True iff `body` is exactly one statement that's a bare call or `return <call>` —
/// Fowler's *Inline Function* shape. Go wraps a `return`'s value(s) in an
/// `expression_list` (so `return a(), b()` correctly doesn't match); TS/JS's
/// `return_statement` holds the call directly.
fn delegating_call(body: Node) -> Option<Node> {
    let stmts = body_statements(body);
    let [stmt] = stmts.as_slice() else {
        return None;
    };
    // A closure holds its own logic rather than merely forwarding.
    if contains_anonymous_function(*stmt) {
        return None;
    }
    let is_call = |n: &Node| n.kind() == CALL_EXPRESSION_KIND;
    match stmt.kind() {
        "expression_statement" => stmt.named_child(0).filter(is_call),
        "return_statement" => {
            let mut cursor = stmt.walk();
            let values: Vec<Node> = stmt
                .children(&mut cursor)
                .filter(|c| c.is_named())
                .collect();
            match values.as_slice() {
                [value] if is_call(value) => Some(*value),
                [value] if value.kind() == "expression_list" => {
                    let mut c2 = value.walk();
                    let exprs: Vec<Node> =
                        value.children(&mut c2).filter(|c| c.is_named()).collect();
                    match exprs.as_slice() {
                        [expr] if is_call(expr) => Some(*expr),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Literal leaf kinds across Go and TS/JS (verified via `to_sexp()`); `identifier` is
/// excluded so `return nil`'s Go node (`nil`) counts but `return x` does not. Go's
/// `true`/`false`/`nil` and TS's `true`/`false`/`null`/`undefined` are their own node kinds.
const LITERAL_KINDS: &[&str] = &[
    "int_literal",
    "float_literal",
    "interpreted_string_literal",
    "raw_string_literal",
    "rune_literal",
    "number",
    "string",
    "true",
    "false",
    "nil",
    "null",
    "undefined",
];

// SEAM(typed-node-kind-migration): `return_statement`/`expression_list`/`comment` are matched
// by raw string across the Go and TS/JS grammars at once, so no single `<Lang>Kind` enum
// covers them — see ADR-001.
/// Body is exactly `return <one literal>`; multi-value returns and expressions are not.
fn is_single_literal_return(body: Node) -> bool {
    let stmts = body_statements(body);
    let [stmt] = stmts.as_slice() else {
        return false;
    };
    if stmt.kind() != "return_statement" {
        return false;
    }
    let mut cursor = stmt.walk();
    let values: Vec<Node> = stmt
        .children(&mut cursor)
        .filter(|c| c.is_named() && c.kind() != "comment")
        .collect();
    let is_literal = |n: &Node| LITERAL_KINDS.contains(&n.kind());
    match values.as_slice() {
        [v] if v.kind() == "expression_list" => {
            let mut c2 = v.walk();
            let exprs: Vec<Node> = v.children(&mut c2).filter(|c| c.is_named()).collect();
            matches!(exprs.as_slice(), [e] if is_literal(e))
        }
        [v] => is_literal(v),
        _ => false,
    }
}

/// The receiver field a pure-delegation method routes through: `s.inner.Foo()` (Go, where
/// `s` is the method's receiver) or `this.inner.foo()` (TS/JS) gives `Some("inner")`.
/// `None` for a bare/free call, a call chained off another call (`s.Get().Foo()`), a
/// deeper chain (`s.a.b.Foo()`), or any language `call_graph_supports` excludes.
///
/// Non-goal (typed-node-kind-migration): the `.kind()` string comparisons below span the
/// Go and TS/JS grammars at once, so no single `<Lang>Kind` enum covers them (ADR-001).
fn delegation_field_from_call(
    method: Node,
    call: Node,
    language: Language,
    source: &str,
) -> Option<String> {
    let (access_kind, operand_field, member_field) = match language {
        Language::Go => ("selector_expression", "operand", "field"),
        Language::TypeScript | Language::Tsx | Language::JavaScript => {
            ("member_expression", "object", "property")
        }
        _ => return None,
    };
    let callee = call.child_by_field_name("function")?;
    if callee.kind() != access_kind {
        return None;
    }
    let field_access = callee.child_by_field_name(operand_field)?;
    if field_access.kind() != access_kind {
        return None;
    }
    let base = field_access.child_by_field_name(operand_field)?;
    let base_is_receiver = match language {
        Language::Go => {
            base.kind() == "identifier"
                && go_receiver_name(method, source) == Some(node_text(base, source))
        }
        _ => base.kind() == "this",
    };
    if !base_is_receiver {
        return None;
    }
    let field = field_access.child_by_field_name(member_field)?;
    Some(node_text(field, source).to_string())
}

/// The named `self` field a Rust method forwards its whole body to: `self.inner.foo(a, b)` in
/// `fn foo(&self, a, b)` gives `Some("inner")`, also through `return`, a trailing `?` and
/// `.await`. A pure forward only: the callee has the method's own name and receives exactly the
/// method's own parameters, in order (optionally as `&x`, `&mut x` or `*x`). `None` for a deeper
/// chain, a call chained off a call, a closure, extra or reordered arguments (`self.root.join("x")`,
/// `self.api.bind(self.id, name)`), several statements, or a tuple field: a tuple newtype is the
/// idiomatic way to hide or re-trait a type (Rust API guidelines C-NEWTYPE), not a middle man.
fn rust_delegation_field(method: Node, source: &str) -> Option<String> {
    let body = method.child_by_field_name("body")?;
    let mut cursor = body.walk();
    let mut stmts = body.named_children(&mut cursor).filter(|c| {
        !matches!(
            RustKind::of(*c),
            RustKind::LineComment | RustKind::BlockComment
        )
    });
    let mut expr = stmts.next()?;
    if stmts.next().is_some() || contains_anonymous_function(expr) {
        return None;
    }
    while matches!(
        expr.kind(),
        "expression_statement" | "return_expression" | "try_expression" | "await_expression"
    ) {
        expr = expr.named_child(0)?;
    }
    if RustKind::of(expr) != RustKind::CallExpression {
        return None;
    }
    let callee = expr.child_by_field_name("function")?;
    if RustKind::of(callee) != RustKind::FieldExpression {
        return None;
    }
    let method_name = node_text(method.child_by_field_name("name")?, source);
    if node_text(callee.child_by_field_name("field")?, source) != method_name {
        return None;
    }
    let owner = callee.child_by_field_name("value")?;
    if RustKind::of(owner) != RustKind::FieldExpression
        || RustKind::of(owner.child_by_field_name("value")?) != RustKind::SelfValue
    {
        return None;
    }
    let field = node_text(owner.child_by_field_name("field")?, source);
    if field.starts_with(|c: char| c.is_ascii_digit())
        || !rust_args_forward_params(method, expr, source)
        || rust_field_is_std_container(method, field, source)
    {
        return None;
    }
    Some(field.to_string())
}

/// Std containers a wrapper hides on purpose (`struct Stack { items: Vec<u8> }`): exposing the
/// field to callers would break encapsulation, so forwarding to one is not a middle man.
const STD_CONTAINER_TYPES: [&str; 10] = [
    "Vec",
    "VecDeque",
    "HashMap",
    "HashSet",
    "BTreeMap",
    "BTreeSet",
    "BinaryHeap",
    "String",
    "PathBuf",
    "OsString",
];

/// True when `field` of the struct that `method`'s impl block targets is declared (in the same
/// file) with a std container type. An undeclared or cross-file struct is not exempted.
fn rust_field_is_std_container(method: Node, field: &str, source: &str) -> bool {
    let mut impl_node = method.parent();
    while let Some(n) = impl_node {
        if RustKind::of(n) == RustKind::ImplItem {
            break;
        }
        impl_node = n.parent();
    }
    let Some(impl_node) = impl_node else {
        return false;
    };
    let Some(target) = impl_node.child_by_field_name("type") else {
        return false;
    };
    let target = rust_type_head(target, source);
    RUST_STRUCT_FIELD_CONTAINERS.with(|cache| {
        let mut cache = cache.borrow_mut();
        let map = cache.get_or_insert_with(|| {
            let mut root = impl_node;
            while let Some(p) = root.parent() {
                root = p;
            }
            rust_struct_field_containers(root, source)
        });
        map.get(&(target.to_string(), field.to_string()))
            .copied()
            .unwrap_or(false)
    })
}

thread_local! {
    /// Per-file `(struct, field) -> is std container` map, built once on first use so each
    /// forwarding method is an O(1) lookup instead of a whole-file AST walk. Reset by
    /// `extract_symbols_for_file` before every file.
    static RUST_STRUCT_FIELD_CONTAINERS: std::cell::RefCell<Option<std::collections::HashMap<(String, String), bool>>> =
        const { std::cell::RefCell::new(None) };
}

/// One DFS over the file recording every named struct field's container-ness. The first
/// declaration of a `(struct, field)` pair wins when a name repeats across modules.
fn rust_struct_field_containers(
    root: Node,
    source: &str,
) -> std::collections::HashMap<(String, String), bool> {
    let mut map = std::collections::HashMap::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if RustKind::of(n) == RustKind::StructItem
            && let Some(name) = n.child_by_field_name("name")
            && let Some(body) = n.child_by_field_name("body")
        {
            let name = node_text(name, source);
            let mut cursor = body.walk();
            for decl in body.named_children(&mut cursor) {
                if RustKind::of(decl) == RustKind::FieldDeclaration
                    && let Some(fname) = decl.child_by_field_name("name")
                    && let Some(ty) = decl.child_by_field_name("type")
                {
                    map.entry((name.to_string(), node_text(fname, source).to_string()))
                        .or_insert_with(|| {
                            STD_CONTAINER_TYPES.contains(&rust_type_head(ty, source))
                        });
                }
            }
        }
        let mut cursor = n.walk();
        stack.extend(n.named_children(&mut cursor));
    }
    map
}

/// Last path segment of a type, without generic arguments (`std::vec::Vec<u8>` gives `Vec`).
fn rust_type_head<'a>(ty: Node, source: &'a str) -> &'a str {
    match RustKind::of(ty) {
        RustKind::GenericType => ty
            .child_by_field_name("type")
            .map_or("", |t| rust_type_head(t, source)),
        RustKind::ScopedTypeIdentifier => ty
            .child_by_field_name("name")
            .map_or("", |t| node_text(t, source)),
        _ => node_text(ty, source),
    }
}

/// True when `call`'s arguments are exactly `method`'s non-`self` parameters, in order.
fn rust_args_forward_params(method: Node, call: Node, source: &str) -> bool {
    let mut params = Vec::new();
    if let Some(list) = method.child_by_field_name("parameters") {
        let mut cursor = list.walk();
        for param in list.named_children(&mut cursor) {
            if RustKind::of(param) != RustKind::Parameter {
                continue;
            }
            let Some(pattern) = param.child_by_field_name("pattern") else {
                return false;
            };
            params.push(node_text(pattern, source).trim_start_matches("mut ").trim());
        }
    }
    let Some(args) = call.child_by_field_name("arguments") else {
        return false;
    };
    let mut cursor = args.walk();
    let forwarded: Vec<&str> = args
        .named_children(&mut cursor)
        .filter(|a| {
            !matches!(
                RustKind::of(*a),
                RustKind::LineComment | RustKind::BlockComment
            )
        })
        .map(|a| {
            let text = node_text(a, source).trim();
            let text = text
                .strip_prefix("&mut ")
                .or(text.strip_prefix('&'))
                .unwrap_or(text);
            text.strip_prefix('*').unwrap_or(text).trim()
        })
        .collect();
    forwarded == params
}

/// Name of a Go method's receiver parameter (`s` in `func (s *S) Foo()`); `None` when the
/// receiver is unnamed or blank (`_`).
fn go_receiver_name<'s>(method: Node, source: &'s str) -> Option<&'s str> {
    let receiver = method.child_by_field_name("receiver")?;
    let mut cursor = receiver.walk();
    let param = receiver
        .children(&mut cursor)
        .find(|c| GoKind::of(*c) == GoKind::ParameterDeclaration)?;
    let name = node_text(param.child_by_field_name("name")?, source);
    (name != "_").then_some(name)
}

fn walk(
    node: Node,
    language: Language,
    cfg: &LangSymbolConfig,
    source: &str,
    package_path: &str,
    prod: Option<&RustProdContext>,
    out: &mut Vec<SymbolNode>,
) {
    if language == Language::Go && GoKind::of(node) == GoKind::TypeDeclaration {
        go_type_declaration_symbols(node, source, package_path, out);
    } else if let Some(mut symbol) = classify_node(node, language, cfg, source, package_path) {
        symbol.is_test_code = prod.is_some_and(|ctx| !ctx.is_production(node));
        out.push(symbol);
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk(child, language, cfg, source, package_path, prod, out);
    }
}

/// Walks `tree.root_node()` and returns every in-scope `SymbolNode` — types, interfaces,
/// exported/unexported functions, and methods. Pruning (private-symbol exclusion,
/// generated-file skipping) happens later in `build_model` (Epic 1.3), not here: both
/// exported and unexported symbols are always returned.
///
/// No file I/O, no `GrammarCache` — the caller parses `source` into `tree` and owns the
/// file path (`SymbolNode::file` is left as `PathBuf::new()` here).
pub fn extract_symbols_for_file(
    language: Language,
    source: &str,
    tree: &Tree,
    package_path: &str,
) -> Vec<SymbolNode> {
    if !LanguageCapabilities::for_language(language).symbols {
        return Vec::new();
    }
    let cfg = lang_symbol_config(language);
    let mut symbols = Vec::new();
    RUST_STRUCT_FIELD_CONTAINERS.with(|c| *c.borrow_mut() = None);
    let prod = (language == Language::Rust)
        .then(|| RustProdContext::new(tree.root_node(), source.as_bytes()));
    walk(
        tree.root_node(),
        language,
        &cfg,
        source,
        package_path,
        prod.as_ref(),
        &mut symbols,
    );
    symbols
}

/// Bare identifiers in value positions, kept separate from invocation edges.
pub(crate) fn function_value_names(
    language: Language,
    source: &str,
    tree: &Tree,
) -> std::collections::HashSet<String> {
    fn is_value(mut node: Node) -> bool {
        while let Some(parent) = node.parent() {
            let field_is_node = |field| parent.child_by_field_name(field) == Some(node);
            // Value-position shapes span Go and JS/TS (typed-node-kind-migration non-goal).
            match parent.kind() {
                "parenthesized_expression" | "literal_element" => node = parent,
                "as_expression" | "satisfies_expression" | "non_null_expression"
                    if parent.named_child(0) == Some(node) =>
                {
                    node = parent
                }
                "index_expression" if field_is_node("operand") => node = parent,
                "ternary_expression"
                    if field_is_node("consequence") || field_is_node("alternative") =>
                {
                    node = parent
                }
                "member_expression" | "selector_expression"
                    if field_is_node("property") || field_is_node("field") =>
                {
                    node = parent
                }
                "arguments" | "argument_list" | "return_statement" | "array" | "literal_value" => {
                    return true;
                }
                "keyed_element" | "pair" | "variable_declarator" | "var_spec" | "const_spec" => {
                    return field_is_node("value");
                }
                "assignment_expression" | "assignment_statement" | "short_var_declaration" => {
                    return field_is_node("right");
                }
                "expression_list" => node = parent,
                _ => return false,
            }
        }
        false
    }
    fn visit(node: Node, source: &str, names: &mut std::collections::HashSet<String>) {
        if (["identifier", "property_identifier", "field_identifier"].contains(&node.kind())
            && is_value(node))
            || node.kind() == "shorthand_property_identifier"
        {
            names.insert(node_text(node, source).to_string());
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            visit(child, source, names);
        }
    }
    let mut names = std::collections::HashSet::new();
    if language == Language::Rust {
        return crate::rust_calls::value_names(tree.root_node(), source);
    }
    if call_graph_supports(language) {
        visit(tree.root_node(), source, &mut names);
    }
    names
}

/// One call site found inside a function/method body: the id of the enclosing
/// declaration (`caller_id`, built the same way `classify_node` builds `SymbolNode::id`,
/// so it's directly comparable) and the raw, unresolved text of the call's target —
/// resolving that text to a callee `SymbolNode::id` is `arch_model::build_model`'s job
/// (it alone has the whole-repo symbol index needed to disambiguate a bare name).
///
/// `file` is left as `PathBuf::new()` here, same convention as `SymbolNode::file` —
/// the caller (`arch_model::build_model`) fills it in.
#[derive(Debug, Clone, PartialEq)]
pub struct RawCallSite {
    pub caller_id: String,
    pub callee_text: String,
    pub file: PathBuf,
    pub line: usize,
    /// (1-based line, byte column) of the callee's last name, where a SCIP index records it.
    pub name_at: (usize, usize),
    /// Python-only resolution inputs; `None` for every other language.
    pub python: Option<crate::python_calls::PythonCallContext>,
    /// Java and Kotlin resolution inputs; `None` for every other language.
    pub jvm: Option<crate::jvm_calls::JvmCallContext>,
}

/// Call-graph extraction is scoped to Go and TS/JS for v1 (see the issue's "reuse
/// existing per-language coverage" note) — every other `Language` variant returns no
/// call sites here even though `symbol_extract_for_file` already covers it.
pub(crate) fn call_graph_supports(language: Language) -> bool {
    LanguageCapabilities::for_language(language).call_graph
}

/// Languages whose call sites are extracted into `ArchModel::call_edges`: `call_graph_supports`
/// plus Rust, whose edges only `single-call-site-delegation-rust` reads. Rust stays out of
/// `call_graph_supports` so `unreferenced-private-symbol` and the `middle-man` family, which
/// gate on it, keep skipping Rust.
pub(crate) fn call_edges_supported(language: Language) -> bool {
    LanguageCapabilities::for_language(language).call_edges
}

/// Reads a `call_expression`'s target text: the bare identifier for `Foo()`, or the full
/// qualified text for `pkg.Foo()`/`recv.Method()` — kept qualified (not trimmed to the
/// last segment here) so `arch_model::resolve_call_edges` can itself tell a bare call
/// from a qualified one and pick which symbol index to search first.
// SEAM(typed-node-kind-migration): the single hardest snippet in the whole migration —
// this match arm unions Go's `selector_expression` and JS/TS's `member_expression`
// vocabularies in one arm, which no single `<Lang>Kind` enum can express without a shared
// trait; deliberately excluded per ADR-001's Option C — see ADR-001.
fn callee_text_for(language: Language, call: Node, source: &str) -> Option<String> {
    if language == Language::Rust {
        return crate::rust_calls::callee_text(call, source);
    }
    if language == Language::Python {
        return crate::python_calls::callee_text(call, source);
    }
    if matches!(language, Language::Java | Language::Kotlin) {
        return crate::jvm_calls::callee_text(language == Language::Kotlin, call, source);
    }
    let function = call.child_by_field_name("function")?;
    match function.kind() {
        "identifier" | "selector_expression" | "member_expression" => {
            Some(node_text(function, source).to_string())
        }
        _ => None,
    }
}

/// Position of the last name in a call's `function` child (`b` in `a.b()`).
fn callee_name_at(call: Node, source: &str) -> (usize, usize) {
    let Some(function) = call.child_by_field_name("function") else {
        return (0, 0);
    };
    let name = node_text(function, source)
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .trim_start();
    let end = function.end_position();
    (end.row + 1, end.column.saturating_sub(name.len()))
}

/// Bundles `walk_calls`' per-file constants (language/config/source/package) so the
/// recursive walk itself only threads the two things that actually change per call
/// (`node`, `caller`) plus the output sink.
struct CallWalkCtx<'a> {
    language: Language,
    cfg: &'a LangSymbolConfig,
    source: &'a str,
    package_path: &'a str,
    python_facts: Option<crate::python_calls::PythonFileFacts>,
    jvm_walk: Option<crate::jvm_calls::JvmFileWalk>,
}

/// Anonymous function node kinds (Go `func_literal`, JS/TS arrows and function expressions).
/// A call inside one of these with no named enclosing function — a test-framework
/// `describe(() => { helper(); })` or ginkgo `var _ = Describe(func() { helper() })` at
/// module level — is attributed to [`MODULE_LEVEL_CALLBACK`] instead of being dropped.
const ANONYMOUS_FUNCTION_KINDS: &[&str] = &[
    "func_literal",
    "arrow_function",
    "function_expression",
    "function",
    "generator_function",
    // Rust: a call in a `static`/`const` initializer or a module-level closure.
    "closure_expression",
    "const_item",
    "static_item",
];

/// Synthetic caller name prefix for a call in a module-level anonymous callback; the full id is
/// `{package}::<module-level callback @{start_byte}>`, one per outermost callback. Each callback
/// is a distinct caller (a helper used from five `it(...)` blocks has five callers), so it must
/// not collapse into a single shared id, which would make a helper called from many callbacks
/// look like it has exactly one caller.
const MODULE_LEVEL_CALLBACK: &str = "<module-level callback";

/// Recursive walk pairing each `call_expression` with its nearest *named* enclosing
/// function/method — an anonymous callback (e.g. a JS arrow function with no `name`
/// field) doesn't get its own caller context, so calls inside it attribute to whichever
/// named declaration encloses it instead, matching `classify_node`'s existing "no
/// resolvable name → no symbol" behavior for such nodes. With no named declaration
/// enclosing it either, a call inside an anonymous function takes the synthetic
/// [`MODULE_LEVEL_CALLBACK`] caller; a bare package-level initializer (`var x = Bar()`) is
/// still dropped, as it has no callback to attribute to. `callback` is the start byte of the
/// outermost enclosing anonymous function, if any.
fn walk_calls(
    node: Node,
    ctx: &CallWalkCtx,
    caller: Option<&str>,
    callback: Option<usize>,
    out: &mut Vec<RawCallSite>,
) {
    let callback = callback.or_else(|| {
        ANONYMOUS_FUNCTION_KINDS
            .contains(&node.kind())
            .then(|| node.start_byte())
    });
    let mut current_caller = caller.map(str::to_string);
    // SEAM(typed-node-kind-migration): `function_kinds` is `LangSymbolConfig`'s seamed
    // `&'static [&'static str]` field, shared across all languages by this one function
    // body — see ADR-001.
    if ctx.cfg.function_kinds.contains(&node.kind())
        && let Some(sym) = classify_node(node, ctx.language, ctx.cfg, ctx.source, ctx.package_path)
    {
        current_caller = Some(sym.id);
    }

    // SEAM(typed-node-kind-migration): `call_expression` is shared Go/TypeScript/Tsx/
    // JavaScript vocabulary reached from one function body (per `call_graph_supports`)
    // — see ADR-001. Surfaced during Story 4.1.1's completeness sweep, alongside the
    // already-seamed `function_kinds.contains` check just above.
    let module_level_caller =
        |start: usize| format!("{}::{MODULE_LEVEL_CALLBACK} @{start}>", ctx.package_path);
    let call_kind = match ctx.language {
        Language::Python => "call",
        Language::Java => "method_invocation",
        _ => "call_expression",
    };
    if node.kind() == call_kind
        && let Some(caller_id) = current_caller
            .clone()
            .or_else(|| callback.map(module_level_caller))
        && let Some(callee_text) = callee_text_for(ctx.language, node, ctx.source)
    {
        let python = ctx
            .python_facts
            .as_ref()
            .map(|facts| crate::python_calls::call_context(node, ctx.source, &callee_text, facts));
        let jvm = ctx
            .jvm_walk
            .as_ref()
            .map(|walk| crate::jvm_calls::call_context(node, ctx.source, &callee_text, walk));
        out.push(RawCallSite {
            caller_id,
            callee_text,
            file: PathBuf::new(),
            line: node.start_position().row + 1,
            name_at: callee_name_at(node, ctx.source),
            python,
            jvm,
        });
    }

    // A module-level item macro (`thread_local!`, `lazy_static!`) or `macro_rules!` body has no
    // enclosing function or closure, so it gets its own synthetic caller.
    if ctx.language == Language::Rust
        && let Some(caller_id) = current_caller
            .clone()
            .or_else(|| callback.map(module_level_caller))
            .or_else(|| {
                matches!(node.kind(), "macro_invocation" | "macro_definition")
                    .then(|| module_level_caller(node.start_byte()))
            })
    {
        for (callee_text, line, column) in crate::rust_calls::macro_call_sites(node, ctx.source) {
            out.push(RawCallSite {
                caller_id: caller_id.clone(),
                callee_text,
                file: PathBuf::new(),
                line,
                name_at: (line, column),
                python: None,
                jvm: None,
            });
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_calls(child, ctx, current_caller.as_deref(), callback, out);
    }
}

/// Walks `tree.root_node()` and returns every call site found inside a named
/// function/method body, paired with its enclosing declaration's `SymbolNode::id`. Empty
/// for a language `call_graph_supports` doesn't cover yet (see its doc comment). No file
/// I/O; `RawCallSite::file` is left empty for the caller to fill in, same convention as
/// `extract_symbols_for_file`.
#[cfg(test)]
pub fn extract_call_sites_for_file(
    language: Language,
    source: &str,
    tree: &Tree,
    package_path: &str,
) -> Vec<RawCallSite> {
    extract_call_sites_and_jvm_facts(language, source, tree, package_path).0
}

/// [`extract_call_sites_for_file`] plus, for Java and Kotlin, the per-file facts their call
/// resolution reads for every file (a file with no calls can still be a call target).
pub(crate) fn extract_call_sites_and_jvm_facts(
    language: Language,
    source: &str,
    tree: &Tree,
    package_path: &str,
) -> (Vec<RawCallSite>, Option<crate::jvm_calls::JvmFileFacts>) {
    if !call_edges_supported(language) {
        return (Vec::new(), None);
    }
    let cfg = lang_symbol_config(language);
    let ctx = CallWalkCtx {
        language,
        cfg: &cfg,
        source,
        package_path,
        python_facts: (language == Language::Python)
            .then(|| crate::python_calls::PythonFileFacts::new(tree.root_node(), source)),
        jvm_walk: matches!(language, Language::Java | Language::Kotlin).then(|| {
            crate::jvm_calls::JvmFileWalk::new(
                tree.root_node(),
                source,
                language == Language::Kotlin,
            )
        }),
    };
    let mut sites = Vec::new();
    walk_calls(tree.root_node(), &ctx, None, None, &mut sites);
    (
        sites,
        ctx.jvm_walk.map(crate::jvm_calls::JvmFileWalk::into_facts),
    )
}

// ---------------------------------------------------------------------------------
// Field access extraction (#39) — a method↔field usage graph, parallel to the
// method↔method call graph above. Go-only for v1 (see `field_access_supports`).
// ---------------------------------------------------------------------------------

/// Go receiver parameter's own bound identifier (`recv` in `func (recv *T) M()`), distinct
/// from `go_receiver_type_name`'s type text. `None` for an unnamed receiver
/// (`func (T) M()`) — such a method can't contain any `recv.Field` selector at all.
fn go_receiver_var_name(method: Node, source: &str) -> Option<String> {
    let receiver = method.child_by_field_name("receiver")?;
    let mut cursor = receiver.walk();
    let decl = receiver
        .children(&mut cursor)
        .find(|c| GoKind::of(*c) == GoKind::ParameterDeclaration)?;
    let name = decl.child_by_field_name("name")?;
    Some(node_text(name, source).to_string())
}

/// Appends every `(type_name, field_name)` pair declared directly on a Go struct type
/// under `type_decl` (a `type_declaration` node, possibly a grouped `type (...)` block —
/// each `type_spec` child is handled independently, matching
/// `go_type_declaration_symbols`'s precedent). The grammar's `commaSep1(field('name', ...))`
/// means one `field_declaration` can carry more than one `name` child for a shared-type
/// group (`X, Y int`), so every `name`-field child is collected, not just the first. An
/// embedded field (anonymous — no `name` field at all) is skipped: embedding introduces
/// promoted fields/methods this v1 extraction doesn't walk into.
fn go_struct_fields(type_decl: Node, source: &str, out: &mut Vec<(String, String, String)>) {
    let mut cursor = type_decl.walk();
    for spec in type_decl
        .children(&mut cursor)
        .filter(|c| GoKind::of(*c) == GoKind::TypeSpec)
    {
        let Some(name_node) = spec.child_by_field_name("name") else {
            continue;
        };
        let Some(struct_ty) = spec.child_by_field_name("type") else {
            continue;
        };
        if GoKind::of(struct_ty) != GoKind::StructType {
            continue;
        }
        let type_name = strip_generic_params(node_text(name_node, source));
        let mut sc = struct_ty.walk();
        let Some(field_list) = struct_ty
            .children(&mut sc)
            .find(|c| GoKind::of(*c) == GoKind::FieldDeclarationList)
        else {
            continue;
        };
        let mut fc = field_list.walk();
        for decl in field_list
            .children(&mut fc)
            .filter(|c| GoKind::of(*c) == GoKind::FieldDeclaration)
        {
            let type_text = decl
                .child_by_field_name("type")
                .map(|t| {
                    node_text(t, source)
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            let mut nc = decl.walk();
            for field_name_node in decl.children_by_field_name("name", &mut nc) {
                out.push((
                    type_name.clone(),
                    node_text(field_name_node, source).to_string(),
                    type_text.clone(),
                ));
            }
        }
    }
}

fn walk_struct_fields(
    node: Node,
    language: Language,
    source: &str,
    out: &mut Vec<(String, String, String)>,
) {
    if language == Language::Go && GoKind::of(node) == GoKind::TypeDeclaration {
        go_struct_fields(node, source, out);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_struct_fields(child, language, source, out);
    }
}

/// Extracts every `(type_name, field_name)` pair declared on a struct in `source` —
/// Go-only for v1 (see [`field_access_supports`]); other languages return an empty list.
/// Exists solely to give [`extract_field_access_sites_for_file`] a field-name set to match
/// a selector's accessed name against.
#[cfg(test)]
pub fn extract_struct_fields_for_file(
    language: Language,
    source: &str,
    tree: &Tree,
) -> Vec<(String, String)> {
    extract_struct_field_types_for_file(language, source, tree)
        .into_iter()
        .map(|(ty, field, _)| (ty, field))
        .collect()
}

/// Like [`extract_struct_fields_for_file`] but also yields each field's type text
/// (whitespace-normalised): `(type_name, field_name, type_text)`. Go and Rust.
pub fn extract_struct_field_types_for_file(
    language: Language,
    source: &str,
    tree: &Tree,
) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    if !LanguageCapabilities::for_language(language).struct_field_types {
        return out;
    }
    match language {
        Language::Rust => crate::rust_fields::struct_fields(tree.root_node(), source, &mut out),
        Language::Go => walk_struct_fields(tree.root_node(), language, source, &mut out),
        Language::TypeScript | Language::Tsx | Language::JavaScript => {
            crate::js_fields::struct_fields(tree.root_node(), source, language, &mut out)
        }
        Language::Java => crate::java_fields::struct_fields(tree.root_node(), source, &mut out),
        Language::Kotlin => crate::kotlin_fields::struct_fields(tree.root_node(), source, &mut out),
        Language::Python | Language::Bash => {
            debug_assert!(
                false,
                "struct_field_types set for {language:?} without an arm"
            )
        }
    }
    out
}

/// One field access site found inside a method body: the enclosing method's owner-
/// qualified id, the raw receiver-type/field-name text (resolved into a
/// `FieldAccessEdge`'s synthetic field id by `arch_model::build_model`, which alone has
/// the whole-package struct-field index needed to confirm `field_name` is really a
/// declared field, not e.g. a value read off some other selector), and the syntactic
/// access kind. `file` is left as `PathBuf::new()` here, same convention as
/// `RawCallSite::file` — the caller fills it in.
#[derive(Debug, Clone, PartialEq)]
pub struct RawFieldAccessSite {
    pub package_path: String,
    pub caller_id: String,
    pub receiver_type: String,
    pub field_name: String,
    pub access: AccessKind,
    pub file: PathBuf,
    pub line: usize,
}

/// Go fields are accessed through an explicit `recv.Field` selector, Rust ones through
/// `self.field` (`rust_fields`), TS/TSX/JS ones through `this.field` (`js_fields`) and Java and
/// Kotlin ones by bare name or `this.field` (`java_fields`, `kotlin_fields`); Python attribute
/// access would need its own handling, deferred rather than guessed at.
fn field_access_supports(language: Language) -> bool {
    LanguageCapabilities::for_language(language).field_accesses
}

/// The enclosing method context `walk_field_accesses` threads through the walk: `None`
/// outside any method body, or inside one whose receiver has no bound name/type to match
/// a selector's operand against (including a method whose own parameter list already
/// shadows the receiver name for the entire body — see `method_field_access_ctx`).
///
/// `shadowed` is interior-mutable rather than threaded as a fresh value per recursive
/// call: once a shadowing declaration is seen anywhere in the method body (see
/// `shadows_receiver`), every node visited afterward in the same pre-order walk — later
/// siblings included — shares this same `FieldAccessCtx` and must see the update. A `Cell`
/// gives that without restructuring the walk to thread `&mut` state through every
/// recursive call.
struct FieldAccessCtx {
    caller_id: String,
    receiver_var: String,
    receiver_type: String,
    shadowed: Cell<bool>,
}

/// True when `selector` is itself the `function` field of its parent `call_expression` —
/// i.e. `recv.Method()`, a method call already captured by `RawCallSite` extraction, never
/// also counted as a field access. Compared by byte range rather than `Node` identity
/// equality, which this tree-sitter version's `Node` doesn't implement.
fn selector_is_call_target(selector: Node) -> bool {
    selector.parent().is_some_and(|p| {
        GoKind::of(p) == GoKind::CallExpression
            && p.child_by_field_name("function").is_some_and(|f| {
                f.start_byte() == selector.start_byte() && f.end_byte() == selector.end_byte()
            })
    })
}

/// Syntactic write-detection for a selector already confirmed to be a field access: the
/// left side of an `=`/`:=`-style assignment, or the operand of a bare `++`/`--`. Anything
/// else — including `&recv.Field` handed to something that mutates it indirectly, or a
/// selector passed as a call argument — reads as `Read`. Documented v1 ceiling, see
/// `arch_model::AccessKind`'s doc comment.
fn selector_access_kind(selector: Node) -> AccessKind {
    let Some(list) = selector.parent() else {
        return AccessKind::Read;
    };
    match GoKind::of(list) {
        GoKind::IncStatement | GoKind::DecStatement => AccessKind::Write,
        GoKind::ExpressionList => {
            let Some(stmt) = list.parent() else {
                return AccessKind::Read;
            };
            let is_left = stmt.child_by_field_name("left").is_some_and(|left| {
                left.start_byte() == list.start_byte() && left.end_byte() == list.end_byte()
            });
            if matches!(
                GoKind::of(stmt),
                GoKind::AssignmentStatement | GoKind::ShortVarDeclaration
            ) && is_left
            {
                AccessKind::Write
            } else {
                AccessKind::Read
            }
        }
        _ => AccessKind::Read,
    }
}

/// Builds the receiver context for a `method_declaration` node — `None` for an unnamed or
/// untyped receiver (no bound identifier a selector's operand could match), or when the
/// method's own `parameters` list already declares a parameter with the same name as the
/// receiver (`func (t T) M(t int) { ... }`, from `walk_field_accesses`'s doc comment): the
/// receiver name is shadowed for the entire body in that case, so there is no method-wide
/// window where attributing `t.Field` to the receiver would ever be correct.
fn method_field_access_ctx(node: Node, source: &str, package_path: &str) -> Option<FieldAccessCtx> {
    let receiver_var = go_receiver_var_name(node, source)?;
    let receiver_type = go_receiver_type_name(node, source)?;
    if let Some(params) = node.child_by_field_name("parameters")
        && parameter_list_names(params, source).contains(&receiver_var)
    {
        return None;
    }
    let name = node
        .child_by_field_name("name")
        .map(|n| strip_generic_params(node_text(n, source)))
        .unwrap_or_default();
    Some(FieldAccessCtx {
        caller_id: build_id(package_path, Some(&receiver_type), &name),
        receiver_var,
        receiver_type,
        shadowed: Cell::new(false),
    })
}

/// Every parameter name declared directly on a `parameter_list` node (a Go
/// `parameter_declaration` may carry more than one `name` child for a shared-type group,
/// `func(a, b int)` — same `commaSep1(field('name', ...))` shape as `go_struct_fields`).
fn parameter_list_names(list: Node, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut cursor = list.walk();
    for decl in list
        .children(&mut cursor)
        .filter(|c| GoKind::of(*c) == GoKind::ParameterDeclaration)
    {
        let mut nc = decl.walk();
        for name_node in decl.children_by_field_name("name", &mut nc) {
            names.push(node_text(name_node, source).to_string());
        }
    }
    names
}

/// Every identifier name declared as a new binding by `node`, if `node` is one of the
/// Go binding-introducing statement shapes `walk_field_accesses` checks for shadowing:
/// `short_var_declaration` (`x := ...`) and `var_spec` (`var x ...`, inside a
/// `var_declaration`) both bind via an `expression_list`/multi-`name`-field shape;
/// `func_literal` binds its own parameters, checked via `parameter_list_names`. A plain
/// `range_clause` using `=` instead of `:=` (`for t = range xs`) reassigns an existing
/// binding rather than introducing one and is deliberately not treated as a new shadow
/// here — see this function's caller, `shadows_receiver`, for why `:=` ranges are still
/// covered. Reassignment of the receiver identifier itself via a plain `=` (not a `:=` or
/// `var`) is a further, smaller residual ceiling this still doesn't catch: rebinding `t`
/// to a different value of the same type without redeclaring it slips through, same
/// "unusual enough in idiomatic Go to leave undetected" tradeoff as the shadowing case
/// this function exists to catch.
fn shadow_candidate_names(node: Node, source: &str) -> Vec<String> {
    match GoKind::of(node) {
        GoKind::ShortVarDeclaration | GoKind::VarSpec => {
            // short_var_declaration: `left` is an expression_list of identifiers.
            let mut names = node
                .child_by_field_name("left")
                .map(|list| direct_identifier_names(list, source))
                .unwrap_or_default();
            // var_spec: one or more direct `name` fields, no wrapping expression_list.
            let mut nc = node.walk();
            for name_node in node.children_by_field_name("name", &mut nc) {
                names.push(node_text(name_node, source).to_string());
            }
            names
        }
        GoKind::FuncLiteral => node
            .child_by_field_name("parameters")
            .map(|p| parameter_list_names(p, source))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Every direct `identifier` child of `node` (e.g. an `expression_list`'s bare-name
/// elements) — shared by `shadow_candidate_names` and `shadows_receiver`'s `range_clause`
/// handling.
fn direct_identifier_names(node: Node, source: &str) -> Vec<String> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter(|c| GoKind::of(*c) == GoKind::Identifier)
        .map(|id| node_text(id, source).to_string())
        .collect()
}

/// Whether `node` introduces a new binding for `receiver_var`, shadowing it from this
/// point forward in the pre-order walk. `range_clause` is handled separately from
/// `shadow_candidate_names` (rather than folded into it) because distinguishing its `:=`
/// form (introduces new bindings, e.g. `for t, v := range xs`) from its `=` form
/// (reassigns existing ones, e.g. `for t = range xs`) needs a raw-text check for `:=`
/// between `left` and the `range` keyword — `to_sexp()` doesn't surface that anonymous
/// token as a distinct field the way it does for `short_var_declaration`.
fn shadows_receiver(node: Node, source: &str, receiver_var: &str) -> bool {
    if shadow_candidate_names(node, source)
        .iter()
        .any(|n| n == receiver_var)
    {
        return true;
    }
    range_clause_declared_names(node, source)
        .iter()
        .any(|n| n == receiver_var)
}

/// `range_clause`'s `left` identifiers, but only when it's the `:=` (declaring) form —
/// `for t = range xs` reassigns, `for t := range xs` declares. Empty for every other node
/// kind, and for a `=`-form range_clause.
fn range_clause_declared_names(node: Node, source: &str) -> Vec<String> {
    if GoKind::of(node) != GoKind::RangeClause {
        return Vec::new();
    }
    let Some(list) = node.child_by_field_name("left") else {
        return Vec::new();
    };
    let between = &source[list.end_byte()..node.end_byte()];
    if !between.trim_start().starts_with(":=") {
        return Vec::new();
    }
    direct_identifier_names(list, source)
}

/// Recursive walk pairing each on-receiver `selector_expression` with the nearest
/// enclosing `method_declaration`'s receiver context. Mirrors `walk_calls`'s
/// caller-context-threading shape, but Go-only (`method_declaration` is the only node kind
/// checked, rather than every `function_kinds` entry) since field access is Go-only (see
/// `field_access_supports`).
///
/// Guards against misattributing a shadowed receiver name to the receiver (see
/// `shadows_receiver`): a local variable, parameter, or closure parameter that rebinds
/// the receiver identifier inside the method body (`func (t T) M() { t := t.Clone();
/// t.OtherField() }`) makes every `receiver_var.Field` selector from that point on refer
/// to the shadow, not the receiver. `ctx.shadowed` is a coarse, method-wide "once
/// shadowed, always shadowed for the rest of this method" flag rather than exact
/// block-scope-exit tracking (a shadow in an `if` branch stays flagged after the branch
/// closes) — a deliberate simplification in the direction of fewer false positives
/// (missing a few legitimate post-shadow accesses) rather than more (misattributing a
/// shadow's accesses to the receiver), matching this repo's existing bias for LCOM/DIP's
/// documented ceilings. A method whose own receiver name is shadowed by its own parameter
/// list (`func (t T) M(t int)`) never gets a `ctx` at all — see `method_field_access_ctx`.
fn walk_field_accesses(
    node: Node,
    source: &str,
    package_path: &str,
    ctx: Option<&FieldAccessCtx>,
    out: &mut Vec<RawFieldAccessSite>,
) {
    let is_method = GoKind::of(node) == GoKind::MethodDeclaration;
    let owned_ctx = is_method
        .then(|| method_field_access_ctx(node, source, package_path))
        .flatten();
    let ctx = if is_method { owned_ctx.as_ref() } else { ctx };

    if let Some(c) = ctx
        && !c.shadowed.get()
        && shadows_receiver(node, source, &c.receiver_var)
    {
        c.shadowed.set(true);
    }

    if GoKind::of(node) == GoKind::SelectorExpression
        && let Some(c) = ctx
        && !c.shadowed.get()
        && !selector_is_call_target(node)
        && let Some(operand) = node.child_by_field_name("operand")
        && GoKind::of(operand) == GoKind::Identifier
        && node_text(operand, source) == c.receiver_var
        && let Some(field) = node.child_by_field_name("field")
    {
        out.push(RawFieldAccessSite {
            package_path: package_path.to_string(),
            caller_id: c.caller_id.clone(),
            receiver_type: c.receiver_type.clone(),
            field_name: node_text(field, source).to_string(),
            access: selector_access_kind(node),
            file: PathBuf::new(),
            line: node.start_position().row + 1,
        });
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_field_accesses(child, source, package_path, ctx, out);
    }
}

/// Walks `tree.root_node()` and returns every field access found inside a Go method body,
/// paired with the enclosing method's owner-qualified id. Empty for a language
/// [`field_access_supports`] doesn't cover. No file I/O — `RawFieldAccessSite::file` is
/// left empty for the caller to fill in, same convention as `extract_call_sites_for_file`.
pub fn extract_field_access_sites_for_file(
    language: Language,
    source: &str,
    tree: &Tree,
    package_path: &str,
) -> Vec<RawFieldAccessSite> {
    if !field_access_supports(language) {
        return Vec::new();
    }
    if language == Language::Rust {
        return crate::rust_fields::self_accesses(tree.root_node(), source, package_path);
    }
    if matches!(
        language,
        Language::TypeScript | Language::Tsx | Language::JavaScript
    ) {
        return crate::js_fields::this_accesses(tree.root_node(), source, package_path);
    }
    if language == Language::Java {
        return crate::java_fields::field_accesses(tree.root_node(), source, package_path);
    }
    if language == Language::Kotlin {
        return crate::kotlin_fields::field_accesses(tree.root_node(), source, package_path);
    }
    let mut sites = Vec::new();
    walk_field_accesses(tree.root_node(), source, package_path, None, &mut sites);
    sites
}

/// Cross-package field writes (`x.Field = v`, `x.Field++`) where `x` is a parameter, `var`,
/// or composite-literal local whose declared type is package-qualified (`*pkg.T`) and
/// `pkg` resolves through `file_aliases`. Covers bare functions as well as methods, unlike
/// `extract_field_access_sites_for_file` (own-receiver only, so it can never see a write
/// across packages). `file` is left empty for the caller, same convention.
///
/// Syntactic only: a local re-declared under a different type keeps the last binding
/// `collect_typed_locals` saw, and `pkg.Var.Field = v` (package-level var) is not resolved.
/// Output edges are `access == Write` only.
pub fn extract_cross_package_writes_for_file(
    source: &str,
    tree: &Tree,
    package_path: &str,
    file_aliases: Option<&std::collections::HashMap<String, String>>,
) -> Vec<crate::arch_model::FieldAccessEdge> {
    let mut out = Vec::new();
    walk_cross_package_writes(
        tree.root_node(),
        source,
        package_path,
        file_aliases,
        &mut out,
    );
    out
}

fn walk_cross_package_writes(
    node: Node,
    source: &str,
    package_path: &str,
    file_aliases: Option<&std::collections::HashMap<String, String>>,
    out: &mut Vec<crate::arch_model::FieldAccessEdge>,
) {
    let kind = GoKind::of(node);
    if matches!(
        kind,
        GoKind::FunctionDeclaration | GoKind::MethodDeclaration
    ) {
        let Some(name) = node
            .child_by_field_name("name")
            .map(|n| strip_generic_params(node_text(n, source)))
        else {
            return;
        };
        let parent = (kind == GoKind::MethodDeclaration)
            .then(|| go_receiver_type_name(node, source))
            .flatten();
        let caller_id = build_id(package_path, parent.as_deref(), &name);

        let mut locals = std::collections::HashMap::new();
        GO.collect_typed_locals(node, source, &mut locals);
        collect_address_of_literal_locals(node, source, &mut locals);
        let qualified: std::collections::HashMap<String, String> = locals
            .into_iter()
            .filter(|(_, ty)| ty.contains('.'))
            .filter_map(|(var, ty)| {
                GO.resolve_qualified_type(&ty, file_aliases)
                    .map(|t| (var, t))
            })
            .collect();
        if !qualified.is_empty() {
            collect_writes_on_locals(node, source, &caller_id, &qualified, out);
        }
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_cross_package_writes(child, source, package_path, file_aliases, out);
    }
}

/// `y := &pkg.T{...}` — the pointer-to-literal form `collect_typed_locals` (shared with
/// god-class ATFD) doesn't bind; kept local so that metric's numbers don't shift.
fn collect_address_of_literal_locals(
    node: Node,
    source: &str,
    out: &mut std::collections::HashMap<String, String>,
) {
    if GoKind::of(node) == GoKind::ShortVarDeclaration
        && let Some(left) = node.child_by_field_name("left")
        && let Some(right) = node.child_by_field_name("right")
        && left.named_child_count() == 1
        && right.named_child_count() == 1
        && let Some(name) = left.named_child(0)
        && let Some(unary) = right.named_child(0)
        && GoKind::of(unary) == GoKind::UnaryExpression
        && let Some(literal) = unary.child_by_field_name("operand")
        && GoKind::of(literal) == GoKind::CompositeLiteral
        && let Some(ty) = literal
            .child_by_field_name("type")
            .and_then(|t| GO.simple_type_name(t, source))
    {
        out.insert(node_text(name, source).to_string(), ty);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_address_of_literal_locals(child, source, out);
    }
}

fn collect_writes_on_locals(
    node: Node,
    source: &str,
    caller_id: &str,
    locals: &std::collections::HashMap<String, String>,
    out: &mut Vec<crate::arch_model::FieldAccessEdge>,
) {
    if GoKind::of(node) == GoKind::SelectorExpression
        && !crate::god_class::is_call_target(node)
        && let Some(operand) = node.child_by_field_name("operand")
        && GoKind::of(operand) == GoKind::Identifier
        && let Some(target) = locals.get(node_text(operand, source))
        && let Some(field) = node.child_by_field_name("field")
        && selector_access_kind(node) == AccessKind::Write
    {
        out.push(crate::arch_model::FieldAccessEdge {
            from: caller_id.to_string(),
            to: format!("{target}.{}", node_text(field, source)),
            access: AccessKind::Write,
            file: PathBuf::new(),
            line: node.start_position().row + 1,
        });
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_writes_on_locals(child, source, caller_id, locals, out);
    }
}

/// One raw `extends`/`implements` site found in source, before resolution against the
/// rest of the model (mirrors `RawCallSite`/`RawFieldAccessSite`'s "raw" naming — a later
/// pass turns these into `TypeRelationEdge`s). `kind_hint` is `None` only for source
/// syntax that can't disambiguate `Extends`/`Implements` on its own (e.g. Go embedded
/// fields, Kotlin bare-`type` supertype-list entries) — Java always supplies a hint since
/// its grammar distinguishes `extends`/`implements` syntactically.
#[derive(Debug, Clone, PartialEq)]
pub struct RawTypeRelationSite {
    pub type_id: String,
    pub package_path: String,
    pub target_text: String,
    pub kind_hint: Option<TypeRelationKind>,
    pub file: PathBuf,
    pub line: usize,
    /// `true` only for a Go embedded field whose `target_text` is package-qualified
    /// (`pkg.Type`) — the *only* shape where a `.` in `target_text` is a real
    /// package-qualifier meant to be routed through `file_import_aliases`. TS/JS's
    /// `React.Component`-style member-expression supertypes, Java's `pkg.Base`/
    /// `scoped_type_identifier` targets, and any other language's dotted text are real
    /// possibilities too, but resolving *those* by stripping the qualifier and doing a
    /// same-name lookup elsewhere in the model would be a guess, not a resolution — see
    /// `resolve_type_edge_target`'s doc comment in `arch_model.rs`. Defaults to `false`;
    /// only `go_embedded_type_relations`/`go_embedded_interface_relations` set it `true`.
    pub dotted_text_is_go_package_qualifier: bool,
    /// Python only: the module-level import that bound a bare base name, so resolution follows
    /// the import instead of matching the name against every repo class.
    pub python_import: Option<crate::python_calls::ImportBinding>,
}

/// Languages `extract_type_relation_sites_for_file` walks. Mirrors `call_graph_supports`/
/// `field_access_supports`'s per-feature capability-list convention.
pub fn type_relation_supports(language: Language) -> bool {
    LanguageCapabilities::for_language(language).type_relations
}

fn walk_type_relations(
    node: Node,
    language: Language,
    source: &str,
    package_path: &str,
    prod: Option<&RustProdContext>,
    out: &mut Vec<RawTypeRelationSite>,
) {
    match language {
        Language::Rust => match RustKind::of(node) {
            RustKind::ImplItem if prod.is_none_or(|p| p.is_production(node)) => {
                rust_impl_type_relation(node, source, package_path, out)
            }
            RustKind::TraitItem => rust_supertrait_relations(node, source, package_path, out),
            _ => {}
        },
        Language::Go => {
            if GoKind::of(node) == GoKind::TypeDeclaration {
                go_embedded_type_relations(node, source, package_path, out);
                go_embedded_interface_relations(node, source, package_path, out);
            }
        }
        Language::Java => match JavaKind::of(node) {
            JavaKind::ClassDeclaration => {
                java_class_type_relations(node, source, package_path, out)
            }
            JavaKind::InterfaceDeclaration => {
                java_interface_type_relations(node, source, package_path, out)
            }
            _ => {}
        },
        Language::TypeScript | Language::Tsx => {
            if TypeScriptKind::of(node) == TypeScriptKind::ClassDeclaration {
                ts_class_heritage_relations(node, source, package_path, out);
            }
        }
        Language::JavaScript => {
            if JavaScriptKind::of(node) == JavaScriptKind::ClassDeclaration {
                js_class_heritage_relation(node, source, package_path, out);
            }
        }
        Language::Kotlin if KotlinKind::of(node) == KotlinKind::ClassDeclaration => {
            kotlin_delegation_type_relations(node, source, package_path, out);
        }
        Language::Python if PythonKind::of(node) == PythonKind::ClassDefinition => {
            python_class_type_relations(node, source, package_path, out);
        }
        _ => {}
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_type_relations(child, language, source, package_path, prod, out);
    }
}

/// Walks `tree.root_node()` and returns every `extends`/`implements` site found, per
/// [`type_relation_supports`]. No file I/O — `RawTypeRelationSite::file` is left empty for
/// the caller to fill in, same convention as `extract_call_sites_for_file`.
pub fn extract_type_relation_sites_for_file(
    language: Language,
    source: &str,
    tree: &Tree,
    package_path: &str,
) -> Vec<RawTypeRelationSite> {
    let mut out = Vec::new();
    if !type_relation_supports(language) {
        return out;
    }
    let prod = (language == Language::Rust)
        .then(|| RustProdContext::new(tree.root_node(), source.as_bytes()));
    walk_type_relations(
        tree.root_node(),
        language,
        source,
        package_path,
        prod.as_ref(),
        &mut out,
    );
    out
}

/// A Rust type reference reduced to the name the model resolves: generics dropped; a
/// `a::B` path keeps its full text when it is a trait target (never matches a bare local
/// name, so it stays unresolved instead of guessing) and only its last segment when it is
/// the implementing type (`own_type`), since the impl may sit in another module.
fn rust_type_ref_name(node: Node, source: &str, own_type: bool) -> Option<String> {
    match RustKind::of(node) {
        RustKind::TypeIdentifier => Some(node_text(node, source).to_string()),
        RustKind::GenericType => {
            rust_type_ref_name(node.child_by_field_name("type")?, source, own_type)
        }
        RustKind::ScopedTypeIdentifier if own_type => node
            .child_by_field_name("name")
            .map(|n| node_text(n, source).to_string()),
        RustKind::ScopedTypeIdentifier => Some(node_text(node, source).to_string()),
        _ => None,
    }
}

/// `impl Trait for Type` -> `Type` Implements `Trait`. Inherent impls, non-path self types
/// (`&T`, `[T]`, tuples) and blanket impls over a bare type parameter are dropped.
fn rust_impl_type_relation(
    impl_item: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<RawTypeRelationSite>,
) {
    let (Some(trait_node), Some(type_node)) = (
        impl_item.child_by_field_name("trait"),
        impl_item.child_by_field_name("type"),
    ) else {
        return;
    };
    let (Some(target), Some(type_name)) = (
        rust_type_ref_name(trait_node, source, false),
        rust_type_ref_name(type_node, source, true),
    ) else {
        return;
    };
    if RustKind::of(type_node) == RustKind::TypeIdentifier
        && rust_declares_type_param(impl_item, &type_name, source)
    {
        return;
    }
    out.push(RawTypeRelationSite {
        type_id: build_id(package_path, None, &type_name),
        package_path: package_path.to_string(),
        target_text: target,
        kind_hint: Some(TypeRelationKind::Implements),
        file: PathBuf::new(),
        line: impl_item.start_position().row + 1,
        dotted_text_is_go_package_qualifier: false,
        python_import: None,
    });
}

fn rust_declares_type_param(impl_item: Node, name: &str, source: &str) -> bool {
    let Some(params) = impl_item.child_by_field_name("type_parameters") else {
        return false;
    };
    let mut cursor = params.walk();
    params.named_children(&mut cursor).any(|p| {
        RustKind::of(p) == RustKind::TypeParameter
            && p.child_by_field_name("name")
                .is_some_and(|n| node_text(n, source) == name)
    })
}

/// `trait C: A + B` -> `C` Extends `A` and `B`; lifetimes and `?Sized` bounds are skipped.
fn rust_supertrait_relations(
    trait_item: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<RawTypeRelationSite>,
) {
    let (Some(name_node), Some(bounds)) = (
        trait_item.child_by_field_name("name"),
        trait_item.child_by_field_name("bounds"),
    ) else {
        return;
    };
    let type_id = build_id(
        package_path,
        None,
        &strip_generic_params(node_text(name_node, source)),
    );
    let mut cursor = bounds.walk();
    for bound in bounds.named_children(&mut cursor) {
        let Some(target) = rust_type_ref_name(bound, source, false) else {
            continue;
        };
        out.push(RawTypeRelationSite {
            type_id: type_id.clone(),
            package_path: package_path.to_string(),
            target_text: target,
            kind_hint: Some(TypeRelationKind::Extends),
            file: PathBuf::new(),
            line: trait_item.start_position().row + 1,
            dotted_text_is_go_package_qualifier: false,
            python_import: None,
        });
    }
}

/// Java `class_declaration` → `extends`/`implements` sites. `superclass` is a NAMED field
/// (`class_declaration`'s `superclass` field wraps the single supertype reference
/// directly); `interfaces` is also a named field, but wraps a `super_interfaces` node whose
/// own single `type_list` child holds one entry per implemented interface — verified
/// against the grammar's field-based/positional split the epic's task description calls
/// out (contrast with `java_interface_type_relations`'s positional `extends_interfaces`).
fn java_class_type_relations(
    class_decl: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<RawTypeRelationSite>,
) {
    let Some(name_node) = class_decl.child_by_field_name("name") else {
        return;
    };
    let class_name = node_text(name_node, source);
    let type_id = build_id(package_path, None, &strip_generic_params(class_name));
    let line = class_decl.start_position().row + 1;

    if let Some(superclass) = class_decl.child_by_field_name("superclass")
        && let Some(target) = superclass.named_child(0)
    {
        out.push(RawTypeRelationSite {
            type_id: type_id.clone(),
            package_path: package_path.to_string(),
            target_text: strip_generic_params(node_text(target, source)),
            kind_hint: Some(TypeRelationKind::Extends),
            file: PathBuf::new(),
            line,
            dotted_text_is_go_package_qualifier: false,
            python_import: None,
        });
    }

    if let Some(interfaces) = class_decl.child_by_field_name("interfaces")
        && let Some(type_list) = find_child_by_kind(interfaces, "type_list")
    {
        let mut cursor = type_list.walk();
        for target in type_list.named_children(&mut cursor) {
            out.push(RawTypeRelationSite {
                type_id: type_id.clone(),
                package_path: package_path.to_string(),
                target_text: strip_generic_params(node_text(target, source)),
                kind_hint: Some(TypeRelationKind::Implements),
                file: PathBuf::new(),
                line,
                dotted_text_is_go_package_qualifier: false,
                python_import: None,
            });
        }
    }
}

/// Java `interface_declaration` → `extends` sites. `extends_interfaces` is a POSITIONAL
/// child here (no field name) — unlike `class_declaration`'s named `interfaces` field —
/// and interface-to-interface inheritance uses the `extends` keyword, so every site here
/// is tagged `Extends`, never `Implements`, even though (like `interfaces` above) it wraps
/// a `type_list` of possibly multiple targets.
fn java_interface_type_relations(
    interface_decl: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<RawTypeRelationSite>,
) {
    let Some(name_node) = interface_decl.child_by_field_name("name") else {
        return;
    };
    let interface_name = node_text(name_node, source);
    let type_id = build_id(package_path, None, &strip_generic_params(interface_name));
    let line = interface_decl.start_position().row + 1;

    let Some(extends_interfaces) = find_child_by_kind(interface_decl, "extends_interfaces") else {
        return;
    };
    let Some(type_list) = find_child_by_kind(extends_interfaces, "type_list") else {
        return;
    };
    let mut cursor = type_list.walk();
    for target in type_list.named_children(&mut cursor) {
        out.push(RawTypeRelationSite {
            type_id: type_id.clone(),
            package_path: package_path.to_string(),
            target_text: strip_generic_params(node_text(target, source)),
            kind_hint: Some(TypeRelationKind::Extends),
            file: PathBuf::new(),
            line,
            dotted_text_is_go_package_qualifier: false,
            python_import: None,
        });
    }
}

/// TS/Tsx `class_declaration` → `extends`/`implements` sites. Both clauses live inside a
/// `class_heritage` node that is itself a positional (not field-based) child of
/// `class_declaration` — verified via `to_sexp()`: `(class_declaration name: ... (class_heritage
/// (extends_clause value: ...) (implements_clause (type_identifier) ...)) body: ...)`.
/// `extends_clause`'s superclass is its `value` field; `implements_clause` has no
/// analogous field — each implemented type is a bare positional (named) child, since TS
/// allows more than one. A generic superclass's type arguments (`Base<T>`) surface as a
/// sibling `type_arguments` field on `extends_clause`, not inside `value`'s own text, so
/// `strip_generic_params` here is defensive rather than load-bearing (same caveat as
/// `strip_generic_params`'s own doc comment) — kept for parity with every other call site
/// per the Pattern Decisions table.
fn ts_class_heritage_relations(
    class_decl: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<RawTypeRelationSite>,
) {
    let Some(name_node) = class_decl.child_by_field_name("name") else {
        return;
    };
    let type_id = build_id(
        package_path,
        None,
        &strip_generic_params(node_text(name_node, source)),
    );
    let line = class_decl.start_position().row + 1;
    let push = |target: Node, kind, out: &mut Vec<RawTypeRelationSite>| {
        out.push(RawTypeRelationSite {
            type_id: type_id.clone(),
            package_path: package_path.to_string(),
            target_text: strip_generic_params(node_text(target, source)),
            kind_hint: Some(kind),
            file: PathBuf::new(),
            line,
            dotted_text_is_go_package_qualifier: false,
            python_import: None,
        });
    };

    let Some(heritage) = find_child_by_kind(class_decl, "class_heritage") else {
        return;
    };

    if let Some(extends) = find_child_by_kind(heritage, "extends_clause")
        && let Some(value) = extends.child_by_field_name("value")
    {
        push(value, TypeRelationKind::Extends, out);
    }

    if let Some(implements) = find_child_by_kind(heritage, "implements_clause") {
        let mut cursor = implements.walk();
        for ty in implements.named_children(&mut cursor) {
            push(ty, TypeRelationKind::Implements, out);
        }
    }
}

/// Plain JS `class_declaration` → its (at most one) `extends` site. Deliberately separate
/// from [`ts_class_heritage_relations`], not a shared helper: plain JS's `class_heritage`
/// has none of TS's `extends_clause`/`implements_clause` substructure — verified via
/// `to_sexp()`, `class Dog extends Animal {}` produces `(class_heritage (identifier))`, a
/// single bare positional child that *is* the superclass expression. A class with no
/// `class_heritage` child at all (`class Dog {}`) emits nothing. JS has no `implements`
/// keyword, so this never emits a `TypeRelationKind::Implements` site.
fn js_class_heritage_relation(
    class_decl: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<RawTypeRelationSite>,
) {
    let Some(name_node) = class_decl.child_by_field_name("name") else {
        return;
    };
    let Some(heritage) = find_child_by_kind(class_decl, "class_heritage") else {
        return;
    };
    let Some(superclass) = heritage.named_child(0) else {
        return;
    };
    out.push(RawTypeRelationSite {
        type_id: build_id(
            package_path,
            None,
            &strip_generic_params(node_text(name_node, source)),
        ),
        package_path: package_path.to_string(),
        target_text: strip_generic_params(node_text(superclass, source)),
        kind_hint: Some(TypeRelationKind::Extends),
        file: PathBuf::new(),
        line: class_decl.start_position().row + 1,
        dotted_text_is_go_package_qualifier: false,
        python_import: None,
    });
}

fn module_root(node: Node) -> Node {
    let mut cur = node;
    while let Some(parent) = cur.parent() {
        cur = parent;
    }
    cur
}

/// Python `class_definition` → one site per positional base in `class A(B, C)`. `Protocol`
/// and `ABC` (bare or module-qualified, with or without `[T]`) are the language's interface
/// markers, so they are `Implements`; every other base is `Extends`. Keyword arguments
/// (`metaclass=M`), `*bases` and call expressions are not class names and are skipped.
fn python_class_type_relations(
    class_def: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<RawTypeRelationSite>,
) {
    let (Some(name_node), Some(bases)) = (
        class_def.child_by_field_name("name"),
        class_def.child_by_field_name("superclasses"),
    ) else {
        return;
    };
    let type_id = build_id(package_path, None, node_text(name_node, source));
    let line = class_def.start_position().row + 1;
    let mut module_imports = None;
    let mut cursor = bases.walk();
    for base in bases.named_children(&mut cursor) {
        let target = match PythonKind::of(base) {
            PythonKind::Identifier | PythonKind::Attribute => base,
            PythonKind::Subscript => match base.child_by_field_name("value") {
                Some(v)
                    if matches!(
                        PythonKind::of(v),
                        PythonKind::Identifier | PythonKind::Attribute
                    ) =>
                {
                    v
                }
                _ => continue,
            },
            _ => continue,
        };
        let target_text = node_text(target, source).to_string();
        let last = target_text.rsplit('.').next().unwrap_or(&target_text);
        let kind = if matches!(last, "Protocol" | "ABC") {
            TypeRelationKind::Implements
        } else {
            TypeRelationKind::Extends
        };
        // A bare base bound by an import must resolve through it, not by name: the import may
        // name an external class that merely shares its name with a repo class.
        let python_import = (PythonKind::of(target) == PythonKind::Identifier)
            .then(|| {
                module_imports
                    .get_or_insert_with(|| {
                        crate::python_calls::import_bindings(module_root(class_def), source)
                    })
                    .get(&target_text)
                    .cloned()
            })
            .flatten();
        out.push(RawTypeRelationSite {
            type_id: type_id.clone(),
            package_path: package_path.to_string(),
            target_text,
            kind_hint: Some(kind),
            file: PathBuf::new(),
            line,
            dotted_text_is_go_package_qualifier: false,
            python_import,
        });
    }
}

/// Kotlin `class_declaration` (covers both plain classes and interfaces) →
/// `delegation_specifiers`, split three ways by shape (verified against
/// `tree-sitter-kotlin-ng`'s `grammar.js`; all children read positionally, no named
/// fields): `constructor_invocation` (`Base()`) → unambiguously a class → `Extends`;
/// `explicit_delegation` (`Iface by impl`) → unambiguously interface delegation →
/// `Implements`; a bare `type` (`user_type` etc.) → genuinely ambiguous → `kind_hint: None`
/// — NOT always an interface (Kotlin's "no primary constructor" idiom writes its
/// superclass bare too, see the `..._no_primary_constructor_superclass_...` test below),
/// so it's deliberately left unresolved rather than guessed.
fn kotlin_delegation_type_relations(
    class_decl: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<RawTypeRelationSite>,
) {
    let Some(name_node) = class_decl.child_by_field_name("name") else {
        return;
    };
    let type_id = build_id(
        package_path,
        None,
        &strip_generic_params(node_text(name_node, source)),
    );
    let line = class_decl.start_position().row + 1;

    let Some(specifiers) = find_child_by_kind(class_decl, "delegation_specifiers") else {
        return;
    };

    let mut cursor = specifiers.walk();
    for specifier in specifiers
        .children(&mut cursor)
        .filter(|c| KotlinKind::of(*c) == KotlinKind::DelegationSpecifier)
    {
        let Some((target, kind_hint)) = kotlin_delegation_specifier_target(specifier) else {
            continue;
        };
        out.push(RawTypeRelationSite {
            type_id: type_id.clone(),
            package_path: package_path.to_string(),
            target_text: strip_generic_params(node_text(target, source)),
            kind_hint,
            file: PathBuf::new(),
            line,
            dotted_text_is_go_package_qualifier: false,
            python_import: None,
        });
    }
}

/// Classifies one `delegation_specifier` child's shape and returns the type node to read the
/// target name from, paired with the `kind_hint` that shape implies. `None` only when the
/// specifier is malformed (an `annotation`-only child list, or a shape node missing its
/// expected first named child) — never used to mean "ambiguous", which is
/// `Some((_, None))`.
fn kotlin_delegation_specifier_target(specifier: Node) -> Option<(Node, Option<TypeRelationKind>)> {
    let mut cursor = specifier.walk();
    let shape = specifier
        .children(&mut cursor)
        .find(|c| KotlinKind::of(*c) != KotlinKind::Annotation)?;

    match KotlinKind::of(shape) {
        KotlinKind::ConstructorInvocation => {
            Some((shape.named_child(0)?, Some(TypeRelationKind::Extends)))
        }
        KotlinKind::ExplicitDelegation => {
            Some((shape.named_child(0)?, Some(TypeRelationKind::Implements)))
        }
        _ => Some((shape, None)),
    }
}

/// Resolves a Go embedded field's `type`-field node to its raw supertype name text,
/// unwrapping `pointer_type` (one level only, unlike `go_unwrap_type`) and
/// `generic_type` (drops the `type_arguments` child entirely, equivalent to
/// `strip_generic_params`) before matching the base shape: a bare `type_identifier`
/// name, or a `qualified_type`'s `package.Name` join. Any other shape (e.g. an
/// anonymous inline `struct_type`) has no name to report and yields `None`.
fn go_embedded_type_name(ty: Node, source: &str) -> Option<String> {
    match GoKind::of(ty) {
        GoKind::TypeIdentifier => Some(node_text(ty, source).to_string()),
        GoKind::QualifiedType => {
            let package = ty.child_by_field_name("package")?;
            let name = ty.child_by_field_name("name")?;
            Some(format!(
                "{}.{}",
                node_text(package, source),
                node_text(name, source)
            ))
        }
        GoKind::PointerType => go_embedded_type_name(ty.named_child(0)?, source),
        GoKind::GenericType => go_embedded_type_name(ty.child_by_field_name("type")?, source),
        _ => None,
    }
}

/// Appends one `RawTypeRelationSite` per embedded (anonymous) field declared directly on
/// a Go struct type under `type_decl` (a `type_declaration` node, possibly a grouped
/// `type (...)` block — each `type_spec` child is handled independently, matching
/// `go_struct_fields`'s precedent). Opposite branch from `go_struct_fields`: a
/// `field_declaration` with no `name` field-child is the embed this extracts (skipped
/// there); one with a `name` is an ordinary field and is skipped here. `kind_hint` is
/// always `None` — Go embeds are structurally ambiguous between `extends`/`implements`,
/// resolved later by symbol-kind lookup, not here.
fn go_embedded_type_relations(
    type_decl: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<RawTypeRelationSite>,
) {
    let mut cursor = type_decl.walk();
    for spec in type_decl
        .children(&mut cursor)
        .filter(|c| GoKind::of(*c) == GoKind::TypeSpec)
    {
        let Some(name_node) = spec.child_by_field_name("name") else {
            continue;
        };
        let Some(struct_ty) = spec.child_by_field_name("type") else {
            continue;
        };
        if GoKind::of(struct_ty) != GoKind::StructType {
            continue;
        }
        let type_name = strip_generic_params(node_text(name_node, source));
        let type_id = build_id(package_path, None, &type_name);
        let mut sc = struct_ty.walk();
        let Some(field_list) = struct_ty
            .children(&mut sc)
            .find(|c| GoKind::of(*c) == GoKind::FieldDeclarationList)
        else {
            continue;
        };
        let mut fc = field_list.walk();
        for decl in field_list
            .children(&mut fc)
            .filter(|c| GoKind::of(*c) == GoKind::FieldDeclaration)
        {
            if decl.child_by_field_name("name").is_some() {
                continue;
            }
            let Some(ty) = decl.child_by_field_name("type") else {
                continue;
            };
            let Some(target_text) = go_embedded_type_name(ty, source) else {
                continue;
            };
            out.push(RawTypeRelationSite {
                type_id: type_id.clone(),
                package_path: package_path.to_string(),
                target_text,
                kind_hint: None,
                file: PathBuf::new(),
                line: type_decl.start_position().row + 1,
                dotted_text_is_go_package_qualifier: true,
                python_import: None,
            });
        }
    }
}

/// Appends one `RawTypeRelationSite` per embedded interface declared directly on a Go
/// `interface_type` under `type_decl` (same grouped-`type (...)` handling as
/// `go_embedded_type_relations`). Opposite branch from `interface_declared_methods`
/// (`isp_fat_interface.rs`): a `type_elem` child is the embedded interface this extracts
/// (skipped there as "real cross-type/cross-package work, deferred"); a `method_elem`
/// child is an ordinary method signature and is skipped here. Unlike struct embedding
/// (ambiguous between `Extends`/`Implements`, resolved later by symbol-kind lookup), Go's
/// grammar only allows embedding an interface inside another interface — there's no
/// "embed a struct inside an interface" shape — so `kind_hint` is always
/// `Some(Implements)` here, no ambiguity to defer.
fn go_embedded_interface_relations(
    type_decl: Node,
    source: &str,
    package_path: &str,
    out: &mut Vec<RawTypeRelationSite>,
) {
    let mut cursor = type_decl.walk();
    for spec in type_decl
        .children(&mut cursor)
        .filter(|c| GoKind::of(*c) == GoKind::TypeSpec)
    {
        let Some(name_node) = spec.child_by_field_name("name") else {
            continue;
        };
        let Some(interface_ty) = spec.child_by_field_name("type") else {
            continue;
        };
        if GoKind::of(interface_ty) != GoKind::InterfaceType {
            continue;
        }
        let type_name = strip_generic_params(node_text(name_node, source));
        let type_id = build_id(package_path, None, &type_name);
        let mut ic = interface_ty.walk();
        for elem in interface_ty
            .children(&mut ic)
            .filter(|c| GoKind::of(*c) == GoKind::TypeElem)
        {
            let Some(ty) = elem.named_child(0) else {
                continue;
            };
            let Some(target_text) = go_embedded_type_name(ty, source) else {
                continue;
            };
            out.push(RawTypeRelationSite {
                type_id: type_id.clone(),
                package_path: package_path.to_string(),
                target_text,
                kind_hint: Some(TypeRelationKind::Implements),
                file: PathBuf::new(),
                line: type_decl.start_position().row + 1,
                dotted_text_is_go_package_qualifier: true,
                python_import: None,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::GrammarCache;

    fn extract(language: Language, source: &str, package_path: &str) -> Vec<SymbolNode> {
        let cache = GrammarCache::new();
        let tree = cache.parse(language, source).expect("parses");
        extract_symbols_for_file(language, source, &tree, package_path)
    }

    // Pins the three adapter calls in `walk_cross_package_writes`: typed locals
    // (param, `var`, literal, `&literal`) and alias resolution each gate the edge.
    #[test]
    fn cross_package_writes_resolve_param_var_literal_and_address_of_locals() {
        let src = "package p

import o \"mod/other\"

func F(a *o.A) {
\tvar b o.B
\tc := o.C{}
\td := &o.D{}
\tu := &Local{}
\ta.X = 1
\tb.X = 1
\tc.X = 1
\td.X = 1
\tu.X = 1
}
";
        let tree = GrammarCache::new().parse(Language::Go, src).unwrap();
        let aliases = std::collections::HashMap::from([("o".to_string(), "mod/other".to_string())]);
        let edges = extract_cross_package_writes_for_file(src, &tree, "p", Some(&aliases));
        let mut dbg: Vec<String> = edges.iter().map(|e| format!("{e:?}")).collect();
        dbg.sort();
        assert_eq!(dbg.len(), 4, "{dbg:#?}");
        for t in [
            "mod/other::A",
            "mod/other::B",
            "mod/other::C",
            "mod/other::D",
        ] {
            assert!(dbg.iter().any(|d| d.contains(t)), "{t} missing: {dbg:#?}");
        }
        assert!(extract_cross_package_writes_for_file(src, &tree, "p", None).is_empty());
    }

    fn find_by_name<'a>(symbols: &'a [SymbolNode], name: &str) -> &'a SymbolNode {
        symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no symbol named {name} in {symbols:?}"))
    }

    fn type_relation_sites(
        language: Language,
        source: &str,
        package_path: &str,
    ) -> Vec<RawTypeRelationSite> {
        let cache = GrammarCache::new();
        let tree = cache.parse(language, source).expect("parses");
        extract_type_relation_sites_for_file(language, source, &tree, package_path)
    }

    /// Runs every Rust extraction entry point over `src` and returns the symbol count.
    fn extract_all_rust(src: &str) -> usize {
        let tree = GrammarCache::new()
            .parse(Language::Rust, src)
            .expect("within caps");
        let symbols = extract_symbols_for_file(Language::Rust, src, &tree, "pkg");
        function_value_names(Language::Rust, src, &tree);
        extract_call_sites_for_file(Language::Rust, src, &tree, "pkg");
        extract_field_access_sites_for_file(Language::Rust, src, &tree, "pkg");
        extract_type_relation_sites_for_file(Language::Rust, src, &tree, "pkg");
        symbols.len()
    }

    #[test]
    #[allow(non_snake_case)]
    fn textual_self_scan_should_FinishWithinCap_When_LongLineOfRepeatedSelfTokens() {
        use crate::test_support::adversarial;
        let start = std::time::Instant::now();
        assert!(extract_all_rust(&adversarial::long_self_line()) > 0);
        assert!(start.elapsed() < std::time::Duration::from_secs(30));
        // The same tokens as code nest the tree, so the depth cap skips the file instead.
        let chain = adversarial::self_field_chain(10_000);
        let err = GrammarCache::new()
            .parse(Language::Rust, &chain)
            .expect_err("depth cap");
        assert_eq!(
            crate::checker::rust_cap_of(&err),
            Some(crate::rust_syntax::RustCap::Depth)
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn extraction_should_NotOverflowStack_When_NestingJustUnderDepthCap() {
        // Runs on a default 2 MiB test thread: the recursive walks must fit at the cap.
        let mut n = 480;
        while GrammarCache::new()
            .parse(
                Language::Rust,
                &crate::test_support::adversarial::nested_rust(n),
            )
            .is_err()
        {
            n -= 10;
        }
        assert!(n >= 400, "cap leaves headroom for real code, n={n}");
        let src = crate::test_support::adversarial::nested_rust(n);
        assert_eq!(extract_all_rust(&src), 1);
    }

    // --- Story 1.2.1: LangSymbolConfig table ---

    #[test]
    fn lang_symbol_config_go_type_kinds_and_export_detection() {
        let cfg = lang_symbol_config(Language::Go);
        assert_eq!(cfg.type_kinds, &["type_declaration"]);

        let symbols = extract(Language::Go, "package pkg\n\ntype Foo struct{}\n", "pkg");
        assert!(find_by_name(&symbols, "Foo").exported);

        let symbols = extract(Language::Go, "package pkg\n\ntype foo struct{}\n", "pkg");
        assert!(!find_by_name(&symbols, "foo").exported);
    }

    #[test]
    fn go_interface_declaration_extracts_as_interface_symbol() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype Reader interface {\n\tRead() error\n}\n",
            "pkg",
        );
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].kind, SymbolKind::Interface);
        assert_eq!(symbols[0].name, "Reader");
        assert!(symbols[0].exported);
    }

    #[test]
    fn go_grouped_type_declaration_emits_a_symbol_per_type_spec() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype (\n\tA struct{}\n\tB interface{ M() }\n)\n",
            "pkg",
        );
        assert_eq!(symbols.len(), 2, "got: {symbols:?}");
        assert_eq!(find_by_name(&symbols, "A").kind, SymbolKind::Type);
        assert_eq!(find_by_name(&symbols, "B").kind, SymbolKind::Interface);
    }

    #[test]
    fn ts_exported_interface_extracts_as_interface_symbol() {
        let symbols = extract(
            Language::TypeScript,
            "export interface Shape {\n  area(): number;\n}\n",
            "pkg",
        );
        let shape = find_by_name(&symbols, "Shape");
        assert_eq!(shape.kind, SymbolKind::Interface);
        assert!(shape.exported);
    }

    #[test]
    fn js_class_extracts_as_type_symbol_no_interface_or_type_alias_kinds() {
        let cfg = lang_symbol_config(Language::JavaScript);
        assert!(cfg.type_kinds.is_empty());
        assert!(cfg.interface_kinds.is_empty());

        let symbols = extract(Language::JavaScript, "class Foo {}\n", "pkg");
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].kind, SymbolKind::Type);
        assert_eq!(symbols[0].name, "Foo");
    }

    // --- Story 1.2.2: extract_symbols_for_file ---

    #[test]
    fn extract_symbols_for_file_returns_both_exported_and_unexported_go_functions() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\nfunc Do() {}\nfunc do() {}\n",
            "pkg",
        );
        assert_eq!(symbols.len(), 2);
        assert!(find_by_name(&symbols, "Do").exported);
        assert!(!find_by_name(&symbols, "do").exported);
    }

    #[test]
    fn extract_symbols_for_file_builds_owner_qualified_method_ids() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype T struct{}\n\nfunc (t T) M() {}\n",
            "pkg",
        );
        let m = find_by_name(&symbols, "M");
        assert_eq!(m.kind, SymbolKind::Method);
        assert_eq!(m.parent, Some("T".to_string()));
        assert_eq!(m.id, "pkg::T.M");
    }

    #[test]
    fn extract_symbols_for_file_disambiguates_same_named_methods_on_different_types() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype A struct{}\ntype B struct{}\n\nfunc (a A) Close() {}\nfunc (b B) Close() {}\n",
            "pkg",
        );
        let ids: Vec<&str> = symbols
            .iter()
            .filter(|s| s.name == "Close")
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&"pkg::A.Close"));
        assert!(ids.contains(&"pkg::B.Close"));
    }

    #[test]
    fn extract_symbols_for_file_strips_generic_type_parameters_from_name() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\nfunc F[T any](x T) T { return x }\n",
            "pkg",
        );
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].name, "F");
    }

    #[test]
    fn extract_symbols_for_file_builds_plain_id_for_free_function() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\nfunc Compute() {}\n",
            "app/domain",
        );
        let compute = find_by_name(&symbols, "Compute");
        assert_eq!(compute.parent, None);
        assert_eq!(compute.id, "app/domain::Compute");
    }

    #[test]
    fn extract_symbols_for_file_pointer_receiver_resolves_same_parent_as_value_receiver() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype T struct{}\n\nfunc (t *T) N() {}\n",
            "pkg",
        );
        let n = find_by_name(&symbols, "N");
        assert_eq!(n.parent, Some("T".to_string()));
        assert_eq!(n.id, "pkg::T.N");
    }

    // TS/JS parity pair (Task 1.2.2e)

    #[test]
    fn extract_symbols_for_file_ts_class_method_gets_owner_qualified_id() {
        let symbols = extract(
            Language::TypeScript,
            "export class Widget {\n  render(): void {}\n}\n",
            "pkg",
        );
        let widget = find_by_name(&symbols, "Widget");
        assert_eq!(widget.kind, SymbolKind::Type);
        assert!(widget.exported);

        let render = find_by_name(&symbols, "render");
        assert_eq!(render.kind, SymbolKind::Method);
        assert_eq!(render.parent, Some("Widget".to_string()));
        assert_eq!(render.id, "pkg::Widget.render");
    }

    #[test]
    fn extract_symbols_for_file_js_class_method_gets_owner_qualified_id() {
        let symbols = extract(Language::JavaScript, "class Foo {\n  bar() {}\n}\n", "pkg");

        let foo = find_by_name(&symbols, "Foo");
        assert_eq!(foo.kind, SymbolKind::Type);
        assert!(!foo.exported);

        let bar = find_by_name(&symbols, "bar");
        assert_eq!(bar.kind, SymbolKind::Method);
        assert_eq!(bar.parent, Some("Foo".to_string()));
        assert_eq!(bar.id, "pkg::Foo.bar");
    }

    #[test]
    fn extract_symbols_for_file_ts_type_alias_extracts_as_type() {
        let symbols = extract(
            Language::TypeScript,
            "export type Foo = { x: number };\n",
            "pkg",
        );
        let foo = find_by_name(&symbols, "Foo");
        assert_eq!(foo.kind, SymbolKind::Type);
        assert!(foo.exported);
    }

    #[test]
    fn extract_symbols_for_file_tsx_shares_typescript_config() {
        let symbols = extract(
            Language::Tsx,
            "export interface Shape {\n  area(): number;\n}\n",
            "pkg",
        );
        let shape = find_by_name(&symbols, "Shape");
        assert_eq!(shape.kind, SymbolKind::Interface);
        assert!(shape.exported);
    }

    // --- Epic 5.1: Python ---

    #[test]
    fn python_class_and_nested_method_extract_with_owner_qualified_parent() {
        let symbols = extract(
            Language::Python,
            "class Widget:\n    def render(self): pass\n",
            "pkg",
        );
        let widget = find_by_name(&symbols, "Widget");
        assert_eq!(widget.kind, SymbolKind::Type);

        let render = find_by_name(&symbols, "render");
        assert_eq!(render.kind, SymbolKind::Method);
        assert_eq!(render.parent, Some("Widget".to_string()));
    }

    #[test]
    fn python_underscore_prefixed_function_is_not_exported() {
        let symbols = extract(Language::Python, "def _helper(): pass\n", "pkg");
        assert!(!find_by_name(&symbols, "_helper").exported);
    }

    #[test]
    fn python_decorated_class_definition_is_still_extracted_as_type() {
        let symbols = extract(
            Language::Python,
            "@dataclass\nclass Point:\n    x: int\n",
            "pkg",
        );
        let point = find_by_name(&symbols, "Point");
        assert_eq!(point.kind, SymbolKind::Type);
    }

    #[test]
    fn python_has_no_interface_kind() {
        let cfg = lang_symbol_config(Language::Python);
        assert!(cfg.interface_kinds.is_empty());
    }

    // --- Epic 5.2: Java ---

    #[test]
    fn java_public_interface_and_its_abstract_method_extract_correctly() {
        let symbols = extract(
            Language::Java,
            "public interface Shape { double area(); }",
            "com.acme.app",
        );
        let shape = find_by_name(&symbols, "Shape");
        assert_eq!(shape.kind, SymbolKind::Interface);
        assert!(shape.exported);

        let area = find_by_name(&symbols, "area");
        assert_eq!(area.kind, SymbolKind::Method);
        assert_eq!(area.parent, Some("Shape".to_string()));
    }

    #[test]
    fn java_class_without_public_modifier_is_not_exported() {
        let symbols = extract(Language::Java, "class Helper { void run() {} }", "pkg");
        assert!(!find_by_name(&symbols, "Helper").exported);
    }

    #[test]
    fn java_record_extracts_as_type_symbol() {
        let symbols = extract(Language::Java, "record Point(int x, int y) {}", "pkg");
        let point = find_by_name(&symbols, "Point");
        assert_eq!(point.kind, SymbolKind::Type);
    }

    #[test]
    fn java_never_produces_a_function_kind() {
        let symbols = extract(Language::Java, "class Helper { void run() {} }", "pkg");
        assert!(symbols.iter().all(|s| s.kind != SymbolKind::Function));
    }

    // --- Epic 5.3: Kotlin ---

    #[test]
    fn kotlin_interface_extracts_as_interface_symbol_not_type() {
        let symbols = extract(
            Language::Kotlin,
            "interface Repository {\n    fun save()\n}\n",
            "pkg",
        );
        let repo = find_by_name(&symbols, "Repository");
        assert_eq!(repo.kind, SymbolKind::Interface);
    }

    #[test]
    fn kotlin_private_class_is_not_exported_but_default_visibility_is() {
        let symbols = extract(
            Language::Kotlin,
            "private class Internal\nclass Public\n",
            "pkg",
        );
        assert!(!find_by_name(&symbols, "Internal").exported);
        assert!(find_by_name(&symbols, "Public").exported);
    }

    #[test]
    fn kotlin_method_in_class_gets_owner_qualified_parent() {
        let symbols = extract(
            Language::Kotlin,
            "class Box {\n    fun open(): Unit {}\n}\n",
            "pkg",
        );
        let open = find_by_name(&symbols, "open");
        assert_eq!(open.kind, SymbolKind::Method);
        assert_eq!(open.parent, Some("Box".to_string()));
    }

    #[test]
    fn kotlin_top_level_function_classifies_as_function_not_method() {
        let symbols = extract(Language::Kotlin, "fun topLevel() {}\n", "pkg");
        let f = find_by_name(&symbols, "topLevel");
        assert_eq!(f.kind, SymbolKind::Function);
        assert_eq!(f.parent, None);
    }

    // --- extract_call_sites_for_file ---

    fn call_sites(language: Language, source: &str, package_path: &str) -> Vec<RawCallSite> {
        let cache = GrammarCache::new();
        let tree = cache.parse(language, source).expect("parses");
        extract_call_sites_for_file(language, source, &tree, package_path)
    }

    #[test]
    fn go_bare_call_resolves_caller_and_callee_text() {
        let sites = call_sites(
            Language::Go,
            "package pkg\n\nfunc Bar() {}\n\nfunc Foo() {\n\tBar()\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1);
        assert_eq!(sites[0].caller_id, "pkg::Foo");
        assert_eq!(sites[0].callee_text, "Bar");
    }

    #[test]
    fn go_selector_call_keeps_the_full_qualified_text() {
        let sites = call_sites(
            Language::Go,
            "package pkg\n\nfunc Foo() {\n\tpkg.Qux()\n\tt.Method()\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 2);
        assert!(sites.iter().all(|s| s.caller_id == "pkg::Foo"));
        assert_eq!(sites[0].callee_text, "pkg.Qux");
        assert_eq!(sites[1].callee_text, "t.Method");
    }

    #[test]
    fn go_method_call_attributes_to_the_owner_qualified_caller_id() {
        let sites = call_sites(
            Language::Go,
            "package pkg\n\ntype T struct{}\n\nfunc (t T) M() {\n\tBar()\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1);
        assert_eq!(sites[0].caller_id, "pkg::T.M");
    }

    #[test]
    fn go_call_with_no_enclosing_function_is_dropped() {
        // A call outside any function/method body has no caller context to attribute to
        // (e.g. a package-level var initializer) — this crate doesn't model that as a
        // call edge at all rather than inventing a synthetic caller id.
        let sites = call_sites(Language::Go, "package pkg\n\nvar x = Bar()\n", "pkg");
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    #[test]
    fn ts_call_in_a_module_level_callback_gets_the_synthetic_caller() {
        let sites = call_sites(
            Language::TypeScript,
            "describe('s', () => {\n  it('x', () => { helper(); });\n});\n",
            "pkg",
        );
        let helper: Vec<_> = sites.iter().filter(|s| s.callee_text == "helper").collect();
        assert_eq!(helper.len(), 1, "got: {sites:?}");
        assert!(
            helper[0]
                .caller_id
                .starts_with("pkg::<module-level callback @"),
            "got: {sites:?}"
        );
    }

    #[test]
    fn each_module_level_callback_is_a_distinct_caller() {
        let sites = call_sites(
            Language::TypeScript,
            "describe('a', () => { helper(); });\ndescribe('b', () => { helper(); });\n",
            "pkg",
        );
        let ids: std::collections::BTreeSet<_> = sites
            .iter()
            .filter(|s| s.callee_text == "helper")
            .map(|s| s.caller_id.as_str())
            .collect();
        assert_eq!(ids.len(), 2, "got: {sites:?}");
    }

    #[test]
    fn go_call_in_a_package_level_func_literal_gets_the_synthetic_caller() {
        let sites = call_sites(
            Language::Go,
            "package pkg\n\nvar _ = Describe(func() {\n\thelper()\n})\n",
            "pkg",
        );
        let helper: Vec<_> = sites.iter().filter(|s| s.callee_text == "helper").collect();
        assert_eq!(helper.len(), 1, "got: {sites:?}");
        assert!(
            helper[0]
                .caller_id
                .starts_with("pkg::<module-level callback @"),
            "got: {sites:?}"
        );
    }

    #[test]
    fn ts_bare_and_member_calls_both_attribute_to_enclosing_function() {
        let sites = call_sites(
            Language::TypeScript,
            "function bar() {}\n\nfunction foo() {\n  bar();\n  obj.method();\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 2);
        assert!(sites.iter().all(|s| s.caller_id == "pkg::foo"));
        assert_eq!(sites[0].callee_text, "bar");
        assert_eq!(sites[1].callee_text, "obj.method");
    }

    #[test]
    fn ts_call_inside_anonymous_arrow_attributes_to_the_named_enclosing_function() {
        let sites = call_sites(
            Language::TypeScript,
            "function foo() {\n  const cb = () => { bar(); };\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1);
        assert_eq!(sites[0].caller_id, "pkg::foo");
        assert_eq!(sites[0].callee_text, "bar");
    }

    #[test]
    fn ts_class_method_call_attributes_to_owner_qualified_caller_id() {
        let sites = call_sites(
            Language::TypeScript,
            "class T {\n  method() {\n    bar();\n  }\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1);
        assert_eq!(sites[0].caller_id, "pkg::T.method");
    }

    #[test]
    fn python_call_sites_carry_callee_text_and_lexical_class() {
        let sites = call_sites(
            Language::Python,
            "def bar():\n    pass\n\nclass K:\n    def m(self):\n        self.n()\n        a.b.c()\n\ndef foo():\n    bar()\n    f()()\n",
            "pkg",
        );
        let seen: Vec<_> = sites
            .iter()
            .map(|s| (s.caller_id.as_str(), s.callee_text.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                ("pkg::K.m", "self.n"),
                ("pkg::K.m", "a.b.c"),
                ("pkg::foo", "bar"),
                // `f()()`: only the inner call has an identifier callee.
                ("pkg::foo", "f"),
            ]
        );
        assert_eq!(
            sites[0].python.as_ref().unwrap().class.as_deref(),
            Some("K")
        );
        assert_eq!(sites[2].python.as_ref().unwrap().class, None);
    }

    // --- extract_struct_fields_for_file / extract_field_access_sites_for_file (#39) ---

    fn struct_fields(language: Language, source: &str) -> Vec<(String, String)> {
        let cache = GrammarCache::new();
        let tree = cache.parse(language, source).expect("parses");
        extract_struct_fields_for_file(language, source, &tree)
    }

    fn field_access_sites(
        language: Language,
        source: &str,
        package_path: &str,
    ) -> Vec<RawFieldAccessSite> {
        let cache = GrammarCache::new();
        let tree = cache.parse(language, source).expect("parses");
        extract_field_access_sites_for_file(language, source, &tree, package_path)
    }

    #[test]
    fn end_line_is_one_indexed_inclusive_for_methods_in_each_oop_language() {
        let go = extract(
            Language::Go,
            "package p\n\ntype T struct{}\n\nfunc (t T) M() {\n\t_ = 1\n}\n",
            "p",
        );
        let m = find_by_name(&go, "M");
        assert_eq!((m.line, m.end_line), (5, Some(7)));

        let ts = extract(
            Language::TypeScript,
            "class A {\n  m() {\n    return 1;\n  }\n}\n",
            "p",
        );
        let m = find_by_name(&ts, "m");
        assert_eq!((m.line, m.end_line), (2, Some(4)));

        let java = extract(
            Language::Java,
            "class A {\n  void m() {\n    int x = 1;\n  }\n}\n",
            "p",
        );
        let m = find_by_name(&java, "m");
        assert_eq!((m.line, m.end_line), (2, Some(4)));

        let kt = extract(
            Language::Kotlin,
            "class A {\n  fun m() {\n    val x = 1\n  }\n}\n",
            "p",
        );
        let m = find_by_name(&kt, "m");
        assert_eq!((m.line, m.end_line), (2, Some(4)));
    }

    #[test]
    fn types_have_no_end_line() {
        let java = extract(Language::Java, "class A {}\n", "p");
        assert_eq!(find_by_name(&java, "A").end_line, None);
    }

    #[test]
    fn java_and_kotlin_constructors_are_extracted_as_methods() {
        let java = extract(
            Language::Java,
            "class A {\n  A(int x) {\n    this.x = x;\n  }\n}\n",
            "p",
        );
        let ctor = java
            .iter()
            .find(|s| s.name == "A" && s.kind == SymbolKind::Method)
            .expect("Java constructor extracted as a Method");
        assert_eq!(ctor.kind, SymbolKind::Method);
        assert_eq!(ctor.parent.as_deref(), Some("A"));
        assert_eq!(ctor.end_line, Some(4));

        let kt = extract(
            Language::Kotlin,
            "class A {\n  constructor(x: Int) {\n    println(x)\n  }\n}\n",
            "p",
        );
        let ctor = find_by_name(&kt, "constructor");
        assert_eq!(ctor.kind, SymbolKind::Method);
        assert_eq!(ctor.parent.as_deref(), Some("A"));
        assert_eq!(ctor.end_line, Some(4));
    }

    #[test]
    fn go_struct_field_types_carry_normalised_type_text() {
        let cache = GrammarCache::new();
        let src = "package pkg\n\ntype T struct {\n\tX, Y int\n\tM map[string]  int\n}\n";
        let tree = cache.parse(Language::Go, src).expect("parses");
        let got = extract_struct_field_types_for_file(Language::Go, src, &tree);
        assert_eq!(
            got,
            vec![
                ("T".into(), "X".into(), "int".into()),
                ("T".into(), "Y".into(), "int".into()),
                ("T".into(), "M".into(), "map[string] int".into()),
            ]
        );
    }

    #[test]
    fn go_struct_fields_collects_every_declared_field() {
        let fields = struct_fields(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX, Y int\n\tName string\n}\n",
        );
        assert_eq!(
            fields,
            vec![
                ("T".to_string(), "X".to_string()),
                ("T".to_string(), "Y".to_string()),
                ("T".to_string(), "Name".to_string()),
            ]
        );
    }

    #[test]
    fn go_struct_fields_skips_embedded_anonymous_fields() {
        let fields = struct_fields(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tOther\n\tName string\n}\n",
        );
        assert_eq!(fields, vec![("T".to_string(), "Name".to_string())]);
    }

    #[test]
    fn go_field_read_in_method_body_resolves_to_owner_qualified_caller() {
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) Get() int {\n\treturn t.X\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1, "got: {sites:?}");
        assert_eq!(sites[0].caller_id, "pkg::T.Get");
        assert_eq!(sites[0].receiver_type, "T");
        assert_eq!(sites[0].field_name, "X");
        assert_eq!(sites[0].access, AccessKind::Read);
    }

    #[test]
    fn go_field_assignment_in_method_body_is_a_write() {
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t *T) Set(v int) {\n\tt.X = v\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1, "got: {sites:?}");
        assert_eq!(sites[0].access, AccessKind::Write);
    }

    #[test]
    fn go_field_inc_dec_is_a_write() {
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tN int\n}\n\nfunc (t *T) Bump() {\n\tt.N++\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1, "got: {sites:?}");
        assert_eq!(sites[0].access, AccessKind::Write);
    }

    #[test]
    fn go_method_call_on_receiver_is_not_also_counted_as_a_field_access() {
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) Helper() {}\n\nfunc (t T) Run() {\n\tt.Helper()\n}\n",
            "pkg",
        );
        assert!(
            sites.is_empty(),
            "a call through the receiver shouldn't also register as a field access: {sites:?}"
        );
    }

    #[test]
    fn go_field_access_on_a_different_local_variable_is_not_attributed_to_the_receiver() {
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) Run() {\n\tother := T{}\n\tother.X = 1\n}\n",
            "pkg",
        );
        assert!(
            sites.is_empty(),
            "access through a non-receiver variable must not count: {sites:?}"
        );
    }

    #[test]
    fn go_field_read_on_the_right_hand_side_of_short_var_declaration_is_not_a_write() {
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) Get() int {\n\tv := t.X\n\treturn v\n}\n",
            "pkg",
        );
        assert_eq!(sites[0].access, AccessKind::Read);
    }

    #[test]
    fn go_unnamed_receiver_yields_no_field_access_sites() {
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (T) Get() int {\n\treturn 0\n}\n",
            "pkg",
        );
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    // --- Receiver-name shadowing (deferred known ceiling from #38's PR #84) ---

    #[test]
    fn go_receiver_reused_by_short_var_declaration_shadows_for_rest_of_method() {
        // Before the fix: `t := t.Clone()` re-binds `t`, and the naive name-only match
        // attributed the following `t.Y = 1` to the *receiver*'s `Y` field — a false
        // field-access edge that could wrongly cluster this method with others touching
        // the receiver's real `Y` field (e.g. inflating LCOM4's cohesion signal).
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX, Y int\n}\n\nfunc (t T) Clone() T { return t }\n\nfunc (t T) Run() {\n\tt := t.Clone()\n\tt.Y = 1\n}\n",
            "pkg",
        );
        assert!(
            sites.is_empty(),
            "every access after the `t := t.Clone()` shadow must be excluded: {sites:?}"
        );
    }

    #[test]
    fn go_receiver_access_before_a_later_shadow_is_still_attributed() {
        // The shadow only takes effect from its declaration onward — an access earlier in
        // the same method, before `t` is re-bound, is still a genuine receiver access.
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) Clone() T { return t }\n\nfunc (t T) Run() {\n\t_ = t.X\n\tt := t.Clone()\n\t_ = t\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1, "got: {sites:?}");
    }

    #[test]
    fn go_receiver_shadowed_by_closure_parameter_is_excluded() {
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) Run() {\n\tf := func(t int) { _ = t }\n\tf(1)\n}\n",
            "pkg",
        );
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    #[test]
    fn go_receiver_shadowed_by_own_parameter_yields_no_field_access_sites() {
        // `func (t T) M(t int)`, the exact example from `walk_field_accesses`'s original
        // doc comment — the receiver name is unusable for the method's entire body.
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) M(t int) {\n\t_ = t\n}\n",
            "pkg",
        );
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    #[test]
    fn go_receiver_shadowed_by_var_declaration_is_excluded() {
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) Run() {\n\tvar t int\n\t_ = t\n}\n",
            "pkg",
        );
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    #[test]
    fn go_receiver_shadowed_by_declaring_range_variable_is_excluded() {
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) Run() {\n\tfor t, v := range []int{1} {\n\t\t_ = t\n\t\t_ = v\n\t}\n}\n",
            "pkg",
        );
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    #[test]
    fn go_range_clause_reassigning_receiver_with_plain_equals_is_not_treated_as_a_shadow() {
        // `=`, not `:=` — reassigns the existing `t`, doesn't declare a new one. This repo
        // deliberately leaves plain-`=` reassignment of the receiver itself undetected (see
        // `shadow_candidate_names`'s doc comment), so this documents the boundary rather
        // than asserting a specific (currently unenforced) outcome for it.
        let sites = field_access_sites(
            Language::Go,
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) Run() {\n\tvar t T\n\tfor t = range []T{} {\n\t\t_ = t.X\n\t}\n}\n",
            "pkg",
        );
        // `var t T` already shadows before the loop even starts, so this stays empty either
        // way — the point of this test is documentation, not a new assertion.
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    // --- Epic 1.4: Java extends/implements extraction ---

    #[test]
    fn java_class_type_relations_captures_superclass_and_multiple_interfaces() {
        let sites = type_relation_sites(
            Language::Java,
            "class Dog extends Animal implements Runnable, Named {}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 3, "got: {sites:?}");
        assert!(sites.iter().all(|s| s.type_id == "pkg::Dog"));

        let extends: Vec<_> = sites
            .iter()
            .filter(|s| s.kind_hint == Some(TypeRelationKind::Extends))
            .collect();
        assert_eq!(extends.len(), 1);
        assert_eq!(extends[0].target_text, "Animal");

        let implements: Vec<&str> = sites
            .iter()
            .filter(|s| s.kind_hint == Some(TypeRelationKind::Implements))
            .map(|s| s.target_text.as_str())
            .collect();
        assert_eq!(implements, vec!["Runnable", "Named"]);
    }

    #[test]
    fn java_class_type_relations_empty_for_plain_class() {
        let sites = type_relation_sites(Language::Java, "class Dog {}\n", "pkg");
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    #[test]
    fn java_interface_type_relations_captures_multiple_extends_targets_as_extends_kind() {
        let sites =
            type_relation_sites(Language::Java, "interface Foo extends Bar, Baz {}\n", "pkg");
        assert_eq!(sites.len(), 2, "got: {sites:?}");
        assert!(sites.iter().all(|s| s.type_id == "pkg::Foo"));
        assert!(
            sites
                .iter()
                .all(|s| s.kind_hint == Some(TypeRelationKind::Extends))
        );

        let targets: Vec<&str> = sites.iter().map(|s| s.target_text.as_str()).collect();
        assert_eq!(targets, vec!["Bar", "Baz"]);
    }

    // --- Epic 1.3: TS/Tsx/JS class_heritage extraction ---

    #[test]
    fn ts_class_heritage_relations_captures_extends_and_multiple_implements() {
        let sites = type_relation_sites(
            Language::TypeScript,
            "class Dog extends Animal implements Runnable, Named {}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 3, "got: {sites:?}");
        assert!(sites.iter().all(|s| s.type_id == "pkg::Dog"));

        let extends: Vec<_> = sites
            .iter()
            .filter(|s| s.kind_hint == Some(TypeRelationKind::Extends))
            .collect();
        assert_eq!(extends.len(), 1);
        assert_eq!(extends[0].target_text, "Animal");

        let implements: Vec<&str> = sites
            .iter()
            .filter(|s| s.kind_hint == Some(TypeRelationKind::Implements))
            .map(|s| s.target_text.as_str())
            .collect();
        assert_eq!(implements, vec!["Runnable", "Named"]);
    }

    #[test]
    fn ts_class_heritage_relations_strips_generic_args() {
        let sites = type_relation_sites(
            Language::TypeScript,
            "class Dog<T> extends Base<T> {}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1, "got: {sites:?}");
        assert_eq!(sites[0].target_text, "Base");
    }

    #[test]
    fn tsx_class_heritage_relations_matches_typescript() {
        let source = "class Dog extends Animal {}\n";
        let ts_sites = type_relation_sites(Language::TypeScript, source, "pkg");
        let tsx_sites = type_relation_sites(Language::Tsx, source, "pkg");

        assert_eq!(ts_sites.len(), 1);
        assert_eq!(tsx_sites.len(), 1);
        assert_eq!(tsx_sites[0].target_text, ts_sites[0].target_text);
        assert_eq!(tsx_sites[0].kind_hint, ts_sites[0].kind_hint);
        assert_eq!(tsx_sites[0].kind_hint, Some(TypeRelationKind::Extends));
    }

    #[test]
    fn js_class_heritage_relation_captures_extends() {
        let sites =
            type_relation_sites(Language::JavaScript, "class Dog extends Animal {}\n", "pkg");
        assert_eq!(sites.len(), 1, "got: {sites:?}");
        assert_eq!(sites[0].target_text, "Animal");
        assert_eq!(sites[0].kind_hint, Some(TypeRelationKind::Extends));
    }

    #[test]
    fn js_class_heritage_relation_empty_for_no_extends() {
        let sites = type_relation_sites(Language::JavaScript, "class Dog {}\n", "pkg");
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    // --- python_class_type_relations (T3.4a) ---

    fn py_sites(src: &str) -> Vec<(String, String, Option<TypeRelationKind>)> {
        type_relation_sites(Language::Python, src, "pkg")
            .into_iter()
            .map(|s| (s.type_id, s.target_text, s.kind_hint))
            .collect()
    }

    #[test]
    fn python_class_type_relations_emits_one_extends_site_per_base() {
        let got = py_sites("class A(B, C):\n    pass\n");
        let ext = Some(TypeRelationKind::Extends);
        assert_eq!(
            got,
            vec![
                ("pkg::A".into(), "B".into(), ext),
                ("pkg::A".into(), "C".into(), ext)
            ]
        );
    }

    #[test]
    fn python_class_type_relations_treats_protocol_and_abc_as_interfaces() {
        let imp = Some(TypeRelationKind::Implements);
        for (src, target) in [
            ("class A(Protocol): ...\n", "Protocol"),
            ("class A(ABC): ...\n", "ABC"),
            ("class A(abc.ABC): ...\n", "abc.ABC"),
            ("class A(typing.Protocol[T]): ...\n", "typing.Protocol"),
            ("class A(Protocol[T]): ...\n", "Protocol"),
        ] {
            assert_eq!(
                py_sites(src),
                vec![("pkg::A".into(), target.into(), imp)],
                "{src}"
            );
        }
        // A base that merely contains the marker's letters is an ordinary class.
        let got = py_sites("class A(MyABC, ProtocolBase): ...\n");
        assert!(
            got.iter().all(|s| s.2 == Some(TypeRelationKind::Extends)),
            "{got:?}"
        );
    }

    #[test]
    fn python_class_type_relations_strips_subscripts_and_skips_non_class_arguments() {
        let got = py_sites(
            "class A(Base[int], metaclass=Meta, *mixins, **kw):\n    pass\nclass B(make_base()):\n    pass\n",
        );
        assert_eq!(
            got,
            vec![(
                "pkg::A".into(),
                "Base".into(),
                Some(TypeRelationKind::Extends)
            )]
        );
    }

    #[test]
    fn python_class_type_relations_finds_decorated_and_nested_classes_and_skips_baseless() {
        let got = py_sites(
            "class Plain:\n    pass\n@dataclass\nclass D(Base):\n    class Inner(Other):\n        pass\n",
        );
        let targets: Vec<_> = got.iter().map(|s| (s.0.as_str(), s.1.as_str())).collect();
        assert_eq!(targets, vec![("pkg::D", "Base"), ("pkg::Inner", "Other")]);
    }

    #[test]
    fn python_class_type_relations_keeps_dotted_base_unqualified_for_resolution() {
        let sites = type_relation_sites(Language::Python, "class A(mod.Base): ...\n", "pkg");
        assert_eq!(sites[0].target_text, "mod.Base");
        assert!(!sites[0].dotted_text_is_go_package_qualifier);
    }

    // --- go_embedded_type_relations (Epic 1.2) ---

    #[test]
    fn go_embedded_type_relations_captures_same_package_embed() {
        let sites = type_relation_sites(
            Language::Go,
            "package pkg\n\ntype Animal struct{}\n\ntype Dog struct {\n\tAnimal\n\tName string\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1, "got: {sites:?}");
        assert_eq!(sites[0].type_id, "pkg::Dog");
        assert_eq!(sites[0].target_text, "Animal");
        assert_eq!(sites[0].kind_hint, None);
    }

    #[test]
    fn go_embedded_type_relations_unwraps_pointer_embed() {
        let sites = type_relation_sites(
            Language::Go,
            "package pkg\n\ntype Dog struct {\n\t*Animal\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1, "got: {sites:?}");
        assert_eq!(sites[0].target_text, "Animal");
    }

    #[test]
    fn go_embedded_type_relations_keeps_qualifier_on_cross_package_embed() {
        let sites = type_relation_sites(
            Language::Go,
            "package pkg\n\ntype Dog struct {\n\tother.Animal\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1, "got: {sites:?}");
        assert_eq!(sites[0].target_text, "other.Animal");
    }

    #[test]
    fn go_embedded_type_relations_strips_generic_args_on_generic_embed() {
        let sites = type_relation_sites(
            Language::Go,
            "package pkg\n\ntype Dog struct {\n\tBase[int]\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1, "got: {sites:?}");
        assert_eq!(sites[0].target_text, "Base");
    }

    #[test]
    fn go_embedded_type_relations_skips_anonymous_inline_struct_embed() {
        let sites = type_relation_sites(
            Language::Go,
            "package pkg\n\ntype Foo struct {\n\tstruct{ X int }\n}\n",
            "pkg",
        );
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    #[test]
    fn go_embedded_type_relations_skips_named_field_not_embedded() {
        let sites = type_relation_sites(
            Language::Go,
            "package pkg\n\ntype Dog struct {\n\tName string\n\tAge int\n}\n",
            "pkg",
        );
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    // --- go_embedded_interface_relations ---

    #[test]
    fn go_embedded_interface_relations_captures_embedded_interface_as_implements() {
        let sites = type_relation_sites(
            Language::Go,
            "package pkg\n\ntype Reader interface {\n\tRead(p []byte) (n int, err error)\n}\n\ntype Writer interface {\n\tWrite(p []byte) (n int, err error)\n}\n\ntype ReadWriter interface {\n\tReader\n\tWriter\n}\n",
            "pkg",
        );
        let mut targets: Vec<&str> = sites.iter().map(|s| s.target_text.as_str()).collect();
        targets.sort_unstable();
        assert_eq!(targets, vec!["Reader", "Writer"], "got: {sites:?}");
        assert!(
            sites
                .iter()
                .all(|s| s.kind_hint == Some(TypeRelationKind::Implements)),
            "got: {sites:?}"
        );
    }

    #[test]
    fn go_embedded_interface_relations_does_not_treat_a_method_signature_as_an_embed() {
        let sites = type_relation_sites(
            Language::Go,
            "package pkg\n\ntype Reader interface {\n\tRead(p []byte) (n int, err error)\n}\n",
            "pkg",
        );
        assert!(sites.is_empty(), "got: {sites:?}");
    }

    #[test]
    fn go_embedded_interface_relations_keeps_qualifier_on_cross_package_embedded_interface() {
        let sites = type_relation_sites(
            Language::Go,
            "package pkg\n\ntype Named interface {\n\tio.Reader\n\tName() string\n}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 1, "got: {sites:?}");
        assert_eq!(sites[0].target_text, "io.Reader");
        assert_eq!(sites[0].kind_hint, Some(TypeRelationKind::Implements));
        assert!(sites[0].dotted_text_is_go_package_qualifier);
    }

    #[test]
    fn every_params_and_struct_field_flag_has_a_dispatch_arm() {
        let params_arms = [
            Language::Go,
            Language::TypeScript,
            Language::Tsx,
            Language::JavaScript,
            Language::Python,
            Language::Java,
            Language::Kotlin,
            Language::Rust,
        ];
        let field_arms = [
            Language::Go,
            Language::Rust,
            Language::TypeScript,
            Language::Tsx,
            Language::JavaScript,
            Language::Java,
            Language::Kotlin,
        ];
        for &lang in Language::ALL {
            let caps = LanguageCapabilities::for_language(lang);
            assert_eq!(caps.params, params_arms.contains(&lang), "{lang:?} params");
            assert_eq!(
                caps.struct_field_types,
                field_arms.contains(&lang),
                "{lang:?} struct_field_types"
            );
        }
    }

    #[test]
    fn type_relation_supports_returns_true_for_every_listed_language() {
        for language in [
            Language::Go,
            Language::TypeScript,
            Language::Tsx,
            Language::JavaScript,
            Language::Python,
            Language::Java,
            Language::Kotlin,
            Language::Rust,
        ] {
            assert!(
                type_relation_supports(language),
                "expected {language:?} to be supported"
            );
        }
    }

    // --- Rust trait relations (Tasks 1.4a, 1.4b) ---

    fn rust_sites(src: &str) -> Vec<(String, String, Option<TypeRelationKind>)> {
        type_relation_sites(Language::Rust, src, "pkg")
            .into_iter()
            .map(|s| (s.type_id, s.target_text, s.kind_hint))
            .collect()
    }

    #[test]
    #[allow(non_snake_case)]
    fn rust_impl_sites_should_BeImplements_When_TraitImplParsed() {
        let sites = rust_sites(
            "trait Repo {}\nstruct Db;\nimpl Repo for Db {}\nimpl Db { fn f(&self) {} }\nimpl<T> Repo for Wrapper<T> {}\nimpl a::Repo for &Db {}\n",
        );
        let implements = Some(TypeRelationKind::Implements);
        assert_eq!(
            sites,
            [
                ("pkg::Db".to_string(), "Repo".to_string(), implements),
                ("pkg::Wrapper".to_string(), "Repo".to_string(), implements),
            ]
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn rust_impl_sites_should_BeDropped_When_BlanketOrTestOnly() {
        let sites = rust_sites(
            "impl<T: B> A for T {}\n#[cfg(test)]\nmod tests { struct S; impl A for S {} }\n",
        );
        assert!(sites.is_empty(), "{sites:?}");
    }

    #[test]
    #[allow(non_snake_case)]
    fn rust_supertrait_sites_should_BeExtends_When_BoundsDeclared() {
        let sites = rust_sites(
            "trait A {}\ntrait B<T> {}\ntrait C: A + B<u8> + 'static + ?Sized + std::fmt::Debug {}\n",
        );
        let extends = Some(TypeRelationKind::Extends);
        assert_eq!(
            sites,
            [
                ("pkg::C".to_string(), "A".to_string(), extends),
                ("pkg::C".to_string(), "B".to_string(), extends),
                ("pkg::C".to_string(), "std::fmt::Debug".to_string(), extends),
            ]
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn type_edges_should_ContainImplementsAndExtends_When_TraitsAndImplsParsed() {
        let repo = crate::test_support::TempRepo::new(
            "rust-type-edges",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                (
                    "src/lib.rs",
                    "pub trait Repo {}\npub struct Db;\nimpl Repo for Db {}\nimpl Repo for Vec<u8> {}\npub trait A {}\npub trait B {}\npub trait C: A + B {}\n",
                ),
            ],
        );
        let model = crate::arch_model::build_model_from_files(
            repo.root(),
            repo.files(),
            &crate::arch_model::PruneConfig::default(),
        )
        .unwrap();
        let mut edges: Vec<(String, String, Option<TypeRelationKind>, bool)> = model
            .type_edges
            .iter()
            .map(|e| {
                let short = |id: &str| id.rsplit("::").next().unwrap().to_string();
                (short(&e.from), short(&e.to), e.kind, e.resolved)
            })
            .collect();
        edges.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        let (imp, ext) = (
            Some(TypeRelationKind::Implements),
            Some(TypeRelationKind::Extends),
        );
        assert_eq!(
            edges,
            [
                ("C".to_string(), "A".to_string(), ext, true),
                ("C".to_string(), "B".to_string(), ext, true),
                ("Db".to_string(), "Repo".to_string(), imp, true),
            ]
        );
    }

    #[test]
    fn extract_type_relation_sites_for_file_returns_empty_for_unsupported_language() {
        // Same Go embedding source that `go_embedded_type_relations_captures_same_package_embed`
        // proves DOES produce a site when walked as Go — parsed here under a language
        // `type_relation_supports` excludes, to prove the early return in
        // `extract_type_relation_sites_for_file` short-circuits before any walk happens,
        // not merely that the walk itself happens to find nothing.
        let sites = type_relation_sites(
            Language::Bash,
            "package pkg\n\ntype Animal struct{}\n\ntype Dog struct {\n\tAnimal\n\tName string\n}\n",
            "pkg",
        );
        assert_eq!(sites, Vec::new());
    }

    // --- kotlin_delegation_type_relations (Epic 1.5) ---

    #[test]
    fn kotlin_delegation_type_relations_constructor_invocation_is_extends() {
        let sites = type_relation_sites(
            Language::Kotlin,
            "class Dog : Animal(), Runnable {}\n",
            "pkg",
        );
        let animal = sites
            .iter()
            .find(|s| s.target_text == "Animal")
            .unwrap_or_else(|| panic!("no Animal site in {sites:?}"));
        assert_eq!(animal.kind_hint, Some(TypeRelationKind::Extends));
        assert_eq!(animal.type_id, "pkg::Dog");
    }

    #[test]
    fn kotlin_delegation_type_relations_explicit_delegation_is_implements() {
        let sites = type_relation_sites(
            Language::Kotlin,
            "class Dog(impl: Runnable) : Runnable by impl {}\n",
            "pkg",
        );
        let runnable = sites
            .iter()
            .find(|s| s.target_text == "Runnable")
            .unwrap_or_else(|| panic!("no Runnable site in {sites:?}"));
        assert_eq!(runnable.kind_hint, Some(TypeRelationKind::Implements));
    }

    #[test]
    fn kotlin_delegation_type_relations_bare_type_is_ambiguous() {
        let sites = type_relation_sites(Language::Kotlin, "class Dog : Runnable {}\n", "pkg");
        let runnable = sites
            .iter()
            .find(|s| s.target_text == "Runnable")
            .unwrap_or_else(|| panic!("no Runnable site in {sites:?}"));
        assert_eq!(runnable.kind_hint, None);
    }

    #[test]
    fn kotlin_delegation_type_relations_no_primary_constructor_superclass_is_ambiguous_not_implements()
     {
        // Kotlin's "class with no primary constructor" idiom: each secondary constructor
        // delegates via `: super(...)`, and the superclass name is written bare after `:` —
        // exactly the same syntax a bare interface reference would use. `View` here is
        // actually a class (real Kotlin/Android code writes this for e.g. custom Views), so
        // classifying it `Implements` would be a real bug — this is the regression test for
        // that trap.
        let sites = type_relation_sites(
            Language::Kotlin,
            "class MyView : View {\n    constructor(ctx: Int) : super(ctx)\n}\n",
            "pkg",
        );
        let view = sites
            .iter()
            .find(|s| s.target_text == "View")
            .unwrap_or_else(|| panic!("no View site in {sites:?}"));
        assert_eq!(view.kind_hint, None);
    }

    #[test]
    fn kotlin_delegation_type_relations_splits_mixed_supertype_list() {
        let sites = type_relation_sites(
            Language::Kotlin,
            "class Dog : Animal(), Runnable, Named {}\n",
            "pkg",
        );
        assert_eq!(sites.len(), 3, "got: {sites:?}");
        assert!(sites.iter().all(|s| s.type_id == "pkg::Dog"));

        let find = |name: &str| {
            sites
                .iter()
                .find(|s| s.target_text == name)
                .unwrap_or_else(|| panic!("no {name} site in {sites:?}"))
        };
        assert_eq!(find("Animal").kind_hint, Some(TypeRelationKind::Extends));
        assert_eq!(find("Runnable").kind_hint, None);
        assert_eq!(find("Named").kind_hint, None);
    }

    // --- Issue #48: `is_pure_delegation` (single-call-site-delegation checker's shape
    // signal) — exercised directly here rather than only indirectly through the
    // checker's own tests, so an AST-shape regression can be localized without also
    // touching caller-counting/export-filtering.

    fn pairs(symbols: &[SymbolNode], name: &str) -> Vec<(String, String)> {
        find_by_name(symbols, name).params.clone()
    }

    fn pair(n: &str, t: &str) -> (String, String) {
        (n.to_string(), t.to_string())
    }

    #[test]
    fn params_go_expands_shared_type_groups_and_excludes_the_receiver() {
        let symbols = extract(
            Language::Go,
            "package pkg

type T struct{}

func (t *T) Do(a, b string, n int, rest ...int) {}
",
            "pkg",
        );
        assert_eq!(
            pairs(&symbols, "Do"),
            vec![
                pair("a", "string"),
                pair("b", "string"),
                pair("n", "int"),
                pair("rest", "...int")
            ]
        );
    }

    #[test]
    fn params_go_unnamed_parameter_has_an_empty_name() {
        let symbols = extract(
            Language::Go,
            "package pkg

func f(int, string) {}
",
            "pkg",
        );
        assert_eq!(
            pairs(&symbols, "f"),
            vec![pair("", "int"), pair("", "string")]
        );
    }

    #[test]
    fn params_typescript_strips_the_annotation_colon() {
        let symbols = extract(
            Language::TypeScript,
            "function f(a: string, b?: number, c) {}\n",
            "pkg",
        );
        assert_eq!(
            pairs(&symbols, "f"),
            vec![pair("a", "string"), pair("b", "number"), pair("c", "")]
        );
    }

    #[test]
    fn params_empty_for_unsupported_languages() {
        let symbols = extract(Language::Bash, "f() { echo hi; }\n", "pkg");
        assert!(symbols.iter().all(|s| s.params.is_empty()));
    }

    fn pairs_in(language: Language, src: &str, name: &str) -> Vec<(String, String)> {
        pairs(&extract(language, src, "pkg"), name)
    }

    #[test]
    #[allow(non_snake_case)]
    fn extract_params_should_KeepPositionalDefaultsAndRest_When_JavaScript() {
        let src = "function f(a, b = 1, ...rest) {}\n\
                   function g({x, y}, [p, q], z = 2) {}\n\
                   class C { m(a, b) {} }\n\
                   function none() {}\n";
        let js = |n| pairs_in(Language::JavaScript, src, n);
        let edge = "function h(a = {x:1}, ...[c, d]) {}\n\
                    function k(/*c*/ a, b /*d*/) {}\n";
        let jse = |n| pairs_in(Language::JavaScript, edge, n);
        assert_eq!(jse("h"), vec![pair("a", ""), pair("<pattern#1>", "")]);
        assert_eq!(jse("k"), vec![pair("a", ""), pair("b", "")]);
        assert_eq!(
            js("f"),
            vec![pair("a", ""), pair("b", ""), pair("...rest", "")]
        );
        assert_eq!(
            js("g"),
            vec![
                pair("<pattern#0>", ""),
                pair("<pattern#1>", ""),
                pair("z", "")
            ]
        );
        assert_eq!(js("m"), vec![pair("a", ""), pair("b", "")]);
        assert!(js("none").is_empty());
    }

    #[test]
    #[allow(non_snake_case)]
    fn extract_params_should_SkipReceiverAndKeepSplats_When_Python() {
        let src = "class C:\n\
                   \x20   def m(self, a, b: int = 2, *args, c: str, **kwargs):\n\
                   \x20       pass\n\
                   \x20   @classmethod\n\
                   \x20   def k(cls, x: int):\n\
                   \x20       pass\n\
                   def f(a, /, b, *, c=1):\n\
                   \x20   pass\n\
                   def self_not_first(a, self):\n\
                   \x20   pass\n";
        let py = |n| pairs_in(Language::Python, src, n);
        assert_eq!(
            py("m"),
            vec![
                pair("a", ""),
                pair("b", "int"),
                pair("*args", ""),
                pair("c", "str"),
                pair("**kwargs", "")
            ]
        );
        assert_eq!(py("k"), vec![pair("x", "int")]);
        assert_eq!(py("f"), vec![pair("a", ""), pair("b", ""), pair("c", "")]);
        assert_eq!(py("self_not_first"), vec![pair("a", ""), pair("self", "")]);
        let tup = pairs_in(Language::Python, "def t((a, b), c): pass\n", "t");
        assert_eq!(tup, vec![pair("<pattern#0>", ""), pair("c", "")]);
    }

    #[test]
    #[allow(non_snake_case)]
    fn extract_params_should_KeepTypesAndVarargs_When_Java() {
        let src = "class C {\n\
                   \x20 C(int n) {}\n\
                   \x20 void m(final String a, List<Map<String, Integer>> b, int c[], String... rest) {}\n\
                   \x20 void ann(@Nullable String... r) {}\n\
                   \x20 void fin(final String... r) {}\n\
                   \x20 void none() {}\n\
                   }\n";
        let java = |n| pairs_in(Language::Java, src, n);
        assert_eq!(
            java("m"),
            vec![
                pair("a", "String"),
                pair("b", "List<Map<String, Integer>>"),
                pair("c", "int[]"),
                pair("rest", "...String")
            ]
        );
        assert_eq!(java("ann"), vec![pair("r", "...String")]);
        assert_eq!(java("fin"), vec![pair("r", "...String")]);
        let ctor = extract(Language::Java, src, "pkg")
            .into_iter()
            .find(|s| s.kind == SymbolKind::Method && s.name == "C")
            .expect("constructor symbol");
        assert_eq!(ctor.params, vec![pair("n", "int")]);
        assert!(java("none").is_empty());
    }

    #[test]
    #[allow(non_snake_case)]
    fn extract_params_should_KeepTypesDefaultsAndVararg_When_Kotlin() {
        let src = "class C {\n\
                   \x20 fun m(a: String, b: Int = 2, vararg rest: Int, c: List<String>?) {}\n\
                   \x20 constructor(x: Int) : this()\n\
                   }\n\
                   fun String.ext(n: Int) {}\n\
                   fun none() {}\n";
        let kt = |n| pairs_in(Language::Kotlin, src, n);
        assert_eq!(
            kt("m"),
            vec![
                pair("a", "String"),
                pair("b", "Int"),
                pair("rest", "...Int"),
                pair("c", "List<String>?")
            ]
        );
        assert_eq!(kt("constructor"), vec![pair("x", "Int")]);
        assert_eq!(kt("ext"), vec![pair("n", "Int")]);
        assert!(kt("none").is_empty());
    }

    #[test]
    #[allow(non_snake_case)]
    fn extract_params_should_NotLeakNestedFunctionParams_When_OuterHasNone() {
        let js = "function outer() { function inner(a, b) {} }\n";
        assert!(pairs_in(Language::JavaScript, js, "outer").is_empty());
        assert_eq!(
            pairs_in(Language::JavaScript, js, "inner"),
            vec![pair("a", ""), pair("b", "")]
        );
        let kt = "fun outer() { fun inner(a: Int) {} }\n";
        assert!(pairs_in(Language::Kotlin, kt, "outer").is_empty());
    }

    fn rust_pairs(src: &str, name: &str) -> Vec<(String, String)> {
        find_by_name(&extract(Language::Rust, src, "pkg"), name)
            .params
            .clone()
    }

    #[test]
    #[allow(non_snake_case)]
    fn extract_params_should_SkipSelfAndNormalizeLifetimes_When_RustFnParsed() {
        let got = rust_pairs(
            "fn f(&self, cfg: &'a Config, (a, b): (i32, i32), mut n: u32) {}",
            "f",
        );
        assert_eq!(
            got,
            vec![
                pair("cfg", "&Config"),
                pair("<pattern#1>", "(i32, i32)"),
                pair("n", "u32")
            ]
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn extract_params_should_NotPanic_When_PatternOrClosureParams() {
        let src = "fn g(_: u8, &(a, b): &(u8, u8), S { x, .. }: S, self_: u8) {\n\
                   let c = |p: u8, (q, r): (u8, u8)| p; }\n\
                   impl X { fn h(self: Box<Self>, v: &'a mut Vec<u8>) {} fn k(mut self) {} }\n\
                   trait T { fn d(&mut self, z: u8) {} fn s(&self, w: u8); }";
        let g = rust_pairs(src, "g");
        assert_eq!(g[0].0, "<pattern#0>");
        assert_eq!(g[1].0, "<pattern#1>");
        assert_eq!(g[2].0, "<pattern#2>");
        assert_eq!(g[3], pair("self_", "u8"));
        assert_eq!(rust_pairs(src, "h"), vec![pair("v", "&mut Vec<u8>")]);
        assert!(rust_pairs(src, "k").is_empty());
        assert_eq!(rust_pairs(src, "d"), vec![pair("z", "u8")]);
        // A bodiless trait declaration yields no symbol at all.
        let symbols = extract(Language::Rust, src, "pkg");
        assert!(symbols.iter().all(|s| s.name != "s"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn normalized_type_should_EraseLifetimes_When_AnyTypeShape() {
        for (raw, want) in [
            ("&'a Config", "&Config"),
            ("&'a mut Config", "&mut Config"),
            ("&'static str", "&str"),
            ("&mut Formatter<'_>", "&mut Formatter"),
            ("&mut Formatter<'x>", "&mut Formatter"),
            ("Foo<'a, T>", "Foo<T>"),
            ("Foo<T, 'a>", "Foo<T>"),
            ("Foo<T, 'a, U>", "Foo<T, U>"),
            ("Foo<'a, 'b>", "Foo"),
            ("Box<dyn Trait + 'a>", "Box<dyn Trait>"),
            ("&'a (dyn Trait + 'a)", "&(dyn Trait)"),
            (
                "impl Iterator<Item = &'a u8> + 'a",
                "impl Iterator<Item = &u8>",
            ),
            (
                "Box<dyn for<'a> Fn(&'a T) -> &'a U>",
                "Box<dyn Fn(&T) -> &U>",
            ),
            ("Option<&'a [T]>", "Option<&[T]>"),
            ("u32", "u32"),
            ("Foo<'a'>", "Foo<'a'>"),
        ] {
            assert_eq!(NormalizedType::from_rust(raw).0, want, "{raw}");
        }
        assert_eq!(
            NormalizedType::from_rust("&mut Formatter<'_>"),
            NormalizedType::from_rust("&mut Formatter<'x>")
        );
    }

    const PROVENANCE_SRC: &str = "#[cfg(test)] mod t { fn helper(a: u8, b: u8) {} }\n\
        impl Display for X { fn fmt(&self, f: &mut Formatter) -> fmt::Result { Ok(()) } }\n\
        trait T { fn d(&self) { } fn decl(&self); }\n\
        impl X { fn id(&self) -> u32 { self.id } fn k() -> u8 { 1 } fn c() -> Self { Self::new() } }\n";

    #[test]
    #[allow(non_snake_case)]
    fn symbol_provenance_should_PopulateFlags_When_RustModelBuilt() {
        let symbols = extract(Language::Rust, PROVENANCE_SRC, "pkg");
        let helper = find_by_name(&symbols, "helper");
        assert!(helper.is_test_code && !helper.in_trait_impl);
        let fmt = find_by_name(&symbols, "fmt");
        assert!(fmt.in_trait_impl && !fmt.is_test_code && !fmt.accesses_self);
        assert_eq!(fmt.via_trait.as_deref(), Some("Display"));
        assert_eq!(
            (fmt.kind, fmt.parent.as_deref()),
            (SymbolKind::Method, Some("X"))
        );
        let d = find_by_name(&symbols, "d");
        assert!(d.in_trait_default && !d.in_trait_impl && d.via_trait.is_none());
        assert_eq!(
            (d.kind, d.parent.as_deref()),
            (SymbolKind::Function, Some("T"))
        );
        assert_eq!(d.id, "pkg::T.d");
        assert!(symbols.iter().all(|s| s.name != "decl"));
        assert!(find_by_name(&symbols, "id").accesses_self);
        assert!(!find_by_name(&symbols, "k").accesses_self);
        assert!(find_by_name(&symbols, "c").accesses_self);
        let id = find_by_name(&symbols, "id");
        assert!(!id.in_trait_impl && !id.in_trait_default && id.via_trait.is_none());
    }

    #[test]
    #[allow(non_snake_case)]
    fn symbol_provenance_should_KeepTraitsApart_When_SameFnNameAcrossImpls() {
        let src = "impl fmt::Display for A { fn fmt(&self, f: &mut F) -> R { x } }\n\
                   impl Debug for B { fn fmt(&self, f: &mut F) -> R { x } }\n\
                   impl From<u8> for A { fn from(v: u8) -> Self { A } }\n\
                   impl From<u16> for A { fn from(v: u16) -> Self { A } }\n\
                   impl A { fn one(&self) {} }\nimpl A { fn two(&self) {} }\n\
                   #[derive(Debug, Clone)] struct S;\n\
                   macro_rules! m { () => { impl Q for Z { fn gen(&self) {} } } }\n\
                   m!();\n";
        let symbols = extract(Language::Rust, src, "pkg");
        let via: Vec<_> = symbols
            .iter()
            .filter(|s| s.kind == SymbolKind::Method)
            .map(|s| (s.name.as_str(), s.parent.as_deref(), s.via_trait.as_deref()))
            .collect();
        assert_eq!(
            via,
            vec![
                ("fmt", Some("A"), Some("Display")),
                ("fmt", Some("B"), Some("Debug")),
                ("from", Some("A"), Some("From<u8>")),
                ("from", Some("A"), Some("From<u16>")),
                ("one", Some("A"), None),
                ("two", Some("A"), None),
            ]
        );
        // Derive attributes and macro-generated impls produce no symbol.
        assert!(symbols.iter().all(|s| s.name != "gen"));
        assert!(
            symbols
                .iter()
                .filter(|s| s.kind != SymbolKind::Method)
                .all(|s| s.via_trait.is_none() && !s.in_trait_impl)
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn symbol_provenance_should_FlagTestCode_When_TestFnOutsideCfgModule() {
        let src =
            "#[test] fn t() {}\nfn prod() {}\n#[cfg(all(test, unix))] mod m { fn inner() {} }\n";
        let symbols = extract(Language::Rust, src, "pkg");
        assert!(find_by_name(&symbols, "t").is_test_code);
        assert!(find_by_name(&symbols, "inner").is_test_code);
        assert!(!find_by_name(&symbols, "prod").is_test_code);
        let go = extract(Language::Go, "package p\nfunc F() {}\n", "pkg");
        assert!(!go[0].is_test_code && go[0].via_trait.is_none() && !go[0].accesses_self);
    }

    /// Task 1.2c benchmark: symbol extraction (provenance, `accesses_self`) on a servo-sized
    /// file (largest servo `.rs` is 294,558 bytes). Loose bound; the release time is recorded
    /// in docs/backtesting.md.
    #[test]
    #[allow(non_snake_case)]
    fn extract_symbols_should_Finish_When_ServoSizedRustFile() {
        let mut src = String::new();
        let mut i = 0;
        while src.len() < 300_000 {
            src.push_str(&format!(
                "impl Display for S{i} {{ fn fmt(&self, f: &mut F) -> R {{ self.a + {i} }} }}\n\
                 impl S{i} {{ fn g(&self, x: &'a u8) -> u8 {{ Self::h(x) }} }}\n\
                 #[cfg(test)]\nmod t{i} {{ #[test] fn t() {{ assert_eq!(1, 1); }} }}\n"
            ));
            i += 1;
        }
        let tree = GrammarCache::new()
            .parse(Language::Rust, &src)
            .expect("within caps");
        let start = std::time::Instant::now();
        let symbols = extract_symbols_for_file(Language::Rust, &src, &tree, "pkg");
        let elapsed = start.elapsed();
        eprintln!("extract_symbols: {} symbols in {elapsed:?}", symbols.len());
        assert!(symbols.iter().any(|s| s.accesses_self && s.in_trait_impl));
        assert!(symbols.iter().any(|s| s.is_test_code));
        assert!(elapsed < std::time::Duration::from_secs(30), "{elapsed:?}");
    }

    #[test]
    #[allow(non_snake_case)]
    fn textual_self_scan_should_FinishWithinCap_When_NestedFnsEachRescanBody() {
        let start = std::time::Instant::now();
        let src = crate::test_support::adversarial::nested_fns_with_self(120);
        assert!(extract_all_rust(&src) > 100);
        assert!(start.elapsed() < std::time::Duration::from_secs(30));
    }

    fn constant_return(language: Language, src: &str, name: &str) -> bool {
        find_by_name(&extract(language, src, "pkg"), name).is_constant_return
    }

    #[test]
    fn is_constant_return_true_for_go_literal_returns() {
        for (label, ret) in [
            ("int", "return 1"),
            ("string", "return \"x\""),
            ("bool", "return true"),
            ("nil", "return nil"),
            ("false", "return false"),
            ("float", "return 1.5"),
            ("rune", "return 'a'"),
            ("raw string", "return `raw`"),
            ("trailing comment", "return 1 // note"),
        ] {
            let src = format!("package pkg\n\nfunc (t *T) Kind() any {{\n\t{ret}\n}}\n");
            assert!(constant_return(Language::Go, &src, "Kind"), "{label}");
        }
    }

    #[test]
    fn is_constant_return_false_for_go_non_constant_bodies() {
        for (label, body) in [
            ("identifier", "return x"),
            ("call", "return f()"),
            ("multi-value", "return 1, nil"),
            ("expression", "return 1 + 2"),
            ("two statements", "log()\n\treturn 1"),
            ("empty", ""),
            ("bare return", "return"),
            ("negative literal", "return -1"),
        ] {
            let src = format!("package pkg\n\nfunc (t *T) Kind() any {{\n\t{body}\n}}\n");
            assert!(!constant_return(Language::Go, &src, "Kind"), "{label}");
        }
    }

    #[test]
    fn is_constant_return_true_for_typescript_literals_and_false_otherwise() {
        for ret in [
            "return 1;",
            "return 'a';",
            "return true;",
            "return null;",
            "return undefined;",
        ] {
            let src = format!("class C {{ kind() {{ {ret} }} }}\n");
            assert!(constant_return(Language::TypeScript, &src, "kind"), "{ret}");
        }
        for ret in [
            "return this.x;",
            "return f();",
            "return;",
            "return -1;",
            "return `t`;",
        ] {
            let src = format!("class C {{ kind() {{ {ret} }} }}\n");
            assert!(
                !constant_return(Language::TypeScript, &src, "kind"),
                "{ret}"
            );
        }
    }

    #[test]
    fn is_constant_return_false_for_rust_even_with_a_literal_body() {
        assert!(!constant_return(
            Language::Rust,
            "fn thin() -> i32 { return 1; }\n",
            "thin"
        ));
    }

    #[test]
    fn is_pure_delegation_true_for_a_go_bare_call_body() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\nfunc thin() {\n\thelper()\n}\n",
            "pkg",
        );
        assert!(find_by_name(&symbols, "thin").is_pure_delegation);
    }

    #[test]
    fn is_pure_delegation_false_when_the_call_wraps_a_closure() {
        let go = extract(
            Language::Go,
            "package pkg\n\nfunc reg() {\n\tonce.Do(func() {\n\t\tx()\n\t})\n}\n",
            "pkg",
        );
        assert!(!find_by_name(&go, "reg").is_pure_delegation);
        let ts = extract(
            Language::TypeScript,
            "function reg() {\n  return list.map((x) => x + 1);\n}\n",
            "pkg",
        );
        assert!(!find_by_name(&ts, "reg").is_pure_delegation);
    }

    #[test]
    fn is_pure_delegation_true_for_a_go_return_call_body() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\nfunc thin(x int) int {\n\treturn helper(x)\n}\n",
            "pkg",
        );
        assert!(find_by_name(&symbols, "thin").is_pure_delegation);
    }

    #[test]
    fn is_pure_delegation_true_for_a_go_method() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype T struct{}\n\nfunc (t T) thin() {\n\thelper()\n}\n",
            "pkg",
        );
        assert!(find_by_name(&symbols, "thin").is_pure_delegation);
    }

    #[test]
    fn is_pure_delegation_false_for_a_go_multi_value_return() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\nfunc thin() (int, int) {\n\treturn a(), b()\n}\n",
            "pkg",
        );
        assert!(
            !find_by_name(&symbols, "thin").is_pure_delegation,
            "a multi-value return isn't a single delegating call"
        );
    }

    #[test]
    fn is_pure_delegation_false_for_an_empty_body() {
        let symbols = extract(Language::Go, "package pkg\n\nfunc thin() {}\n", "pkg");
        assert!(!find_by_name(&symbols, "thin").is_pure_delegation);
    }

    #[test]
    fn is_pure_delegation_false_for_a_multi_statement_body() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\nfunc notThin() {\n\tlogSomething()\n\thelper()\n}\n",
            "pkg",
        );
        assert!(!find_by_name(&symbols, "notThin").is_pure_delegation);
    }

    #[test]
    fn is_pure_delegation_true_for_a_go_body_with_a_leading_comment() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\nfunc thin() {\n\t// comment\n\thelper()\n}\n",
            "pkg",
        );
        assert!(
            find_by_name(&symbols, "thin").is_pure_delegation,
            "a leading comment must not miscount as a second statement"
        );
    }

    #[test]
    fn is_pure_delegation_true_for_a_typescript_return_call_body() {
        let symbols = extract(
            Language::TypeScript,
            "function thin(x: number) { return helper(x); }\n",
            "pkg",
        );
        assert!(find_by_name(&symbols, "thin").is_pure_delegation);
    }

    #[test]
    fn is_pure_delegation_true_for_a_private_rust_fn_with_a_single_call_body() {
        let symbols = extract(Language::Rust, "fn thin() {\n    helper();\n}\n", "pkg");
        assert!(find_by_name(&symbols, "thin").is_pure_delegation);
    }

    #[test]
    fn is_pure_delegation_false_for_rust_shapes_that_are_not_a_plain_forward() {
        for src in [
            "pub fn thin() { helper(); }",
            "pub(crate) fn thin() { helper(); }",
            "fn thin<T: Copy>(x: T) { helper(x); }",
            "fn thin(x: impl Copy) { helper(x); }",
            "unsafe fn thin() { helper(); }",
            "fn thin() { helper(); other(); }",
            "fn thin() -> Option<u8> { Some(1) }",
            "fn thin() -> Result<u8, ()> { helper()?; Ok(1) }",
            "fn thin() { v.iter().for_each(|x| helper(x)); }",
            "#[no_mangle]\nfn thin() { helper(); }",
            "#[test]\nfn thin() { helper(); }",
            "fn main() { helper(); }",
            "fn thin(s: &str) -> Option<&str> { s.lines().next() }",
            "fn thin(x: u8) -> u8 { helper(x, 1) }",
            "fn thin(x: u8) -> u8 { helper(make(x)) }",
            "fn thin(x: u8) -> u8 { helper(LIMIT) }",
            "fn thin(x: u8) -> u8 { helper(y) }",
            "fn thin(&self) -> u8 { self.inner.helper() }",
            "fn thin(x: u8) -> u8 { helper::<4>(x, 1) }",
            "fn thin(&self) -> u8 { helper(&self.state) }",
            "fn thin(x: u8) -> u8 { helper::<4>(x) }",
            "fn thin(#[smi] x: u8) -> u8 { helper(x) }",
            "#[op2]\nimpl S { fn thin(&self) -> u8 { helper() } }",
        ] {
            let wrapped = if src.contains("self") && !src.contains("impl S") {
                format!("struct S;\nimpl S {{ {src} }}\n")
            } else {
                src.to_string()
            };
            let symbols = extract(Language::Rust, &wrapped, "pkg");
            let name = if src.contains("fn main") {
                "main"
            } else {
                "thin"
            };
            assert!(!find_by_name(&symbols, name).is_pure_delegation, "{src}");
        }
    }

    #[test]
    fn is_pure_delegation_true_for_rust_forms_a_reviewer_would_inline() {
        for src in [
            "fn thin() -> u8 { helper() }",
            "fn thin() -> u8 { return helper(); }",
            "fn thin(&self) -> u8 { self.other() }",
            "#[inline]\nfn thin() -> u8 { Self::helper() }",
            "fn thin() -> u8 { module::helper() }",
            "fn thin(x: &u8, y: &mut u8) -> u8 { helper(x, &mut *y, *x) }",
        ] {
            let src = format!("struct S;\nimpl S {{ {src} }}\n");
            let symbols = extract(Language::Rust, &src, "pkg");
            assert!(find_by_name(&symbols, "thin").is_pure_delegation, "{src}");
        }
    }

    // --- `delegation_field` (remove-middle-man checker's input) ---

    #[test]
    fn delegation_field_set_for_a_go_field_delegation() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype S struct{ inner T }\ntype T struct{}\n\nfunc (s *S) Foo() int {\n\treturn s.inner.Foo()\n}\n",
            "pkg",
        );
        assert_eq!(
            find_by_name(&symbols, "Foo").delegation_field.as_deref(),
            Some("inner")
        );
    }

    #[test]
    fn delegation_field_none_for_a_go_direct_method_call() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype S struct{}\n\nfunc (s *S) Foo() {\n\ts.bar()\n}\n",
            "pkg",
        );
        let foo = find_by_name(&symbols, "Foo");
        assert!(foo.is_pure_delegation);
        assert_eq!(foo.delegation_field, None);
    }

    #[test]
    fn delegation_field_none_for_a_go_call_chained_off_a_call() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype S struct{}\n\nfunc (s *S) Foo() {\n\ts.Get().Foo()\n}\n",
            "pkg",
        );
        assert_eq!(find_by_name(&symbols, "Foo").delegation_field, None);
    }

    #[test]
    fn delegation_field_none_for_a_go_package_level_selector() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype S struct{}\n\nfunc (s *S) Foo() {\n\tlog.Default.Println()\n}\n",
            "pkg",
        );
        assert_eq!(find_by_name(&symbols, "Foo").delegation_field, None);
    }

    #[test]
    fn delegation_field_set_for_a_typescript_field_delegation() {
        let symbols = extract(
            Language::TypeScript,
            "class S {\n  foo(x: number) { return this.inner.foo(x); }\n}\n",
            "pkg",
        );
        assert_eq!(
            find_by_name(&symbols, "foo").delegation_field.as_deref(),
            Some("inner")
        );
    }

    #[test]
    fn delegation_field_none_for_a_typescript_call_chained_off_a_call() {
        let symbols = extract(
            Language::TypeScript,
            "class S {\n  foo() { return this.get().foo(); }\n}\n",
            "pkg",
        );
        assert_eq!(find_by_name(&symbols, "foo").delegation_field, None);
    }

    #[test]
    fn delegation_field_set_for_a_javascript_field_delegation() {
        let symbols = extract(
            Language::JavaScript,
            "class S {\n  foo() { this.inner.foo(); }\n}\n",
            "pkg",
        );
        assert_eq!(
            find_by_name(&symbols, "foo").delegation_field.as_deref(),
            Some("inner")
        );
    }

    #[test]
    fn delegation_field_set_for_a_tsx_field_delegation() {
        let symbols = extract(
            Language::Tsx,
            "class S {\n  foo() { return this.inner.foo(); }\n}\n",
            "pkg",
        );
        assert_eq!(
            find_by_name(&symbols, "foo").delegation_field.as_deref(),
            Some("inner")
        );
    }

    #[test]
    fn delegation_field_none_for_a_typescript_non_this_receiver() {
        let symbols = extract(
            Language::TypeScript,
            "class S {\n  foo() { return other.inner.foo(); }\n}\n",
            "pkg",
        );
        let foo = find_by_name(&symbols, "foo");
        assert!(foo.is_pure_delegation, "precondition");
        assert_eq!(foo.delegation_field, None);
    }

    #[test]
    fn delegation_field_none_for_go_receivers_that_cannot_own_a_field() {
        let cases = [
            ("unnamed receiver", "func (S) Foo() { x.inner.Foo() }"),
            ("blank receiver", "func (_ S) Foo() { x.inner.Foo() }"),
            (
                "base is not the receiver",
                "func (s S) Foo() { other.inner.Foo() }",
            ),
            (
                "chain deeper than one field",
                "func (s S) Foo() { s.a.b.Foo() }",
            ),
        ];
        for (label, method) in cases {
            let src = format!("package pkg\n\ntype S struct{{}}\n\n{method}\n");
            let symbols = extract(Language::Go, &src, "pkg");
            let foo = find_by_name(&symbols, "Foo");
            assert!(foo.is_pure_delegation, "{label}: precondition");
            assert_eq!(foo.delegation_field, None, "{label}");
        }
    }

    #[test]
    fn delegation_field_set_for_a_go_value_receiver() {
        let symbols = extract(
            Language::Go,
            "package pkg\n\ntype S struct{ inner T }\ntype T struct{}\n\nfunc (s S) Foo() { s.inner.Foo() }\n",
            "pkg",
        );
        assert_eq!(
            find_by_name(&symbols, "Foo").delegation_field.as_deref(),
            Some("inner")
        );
    }

    #[test]
    fn delegation_field_set_for_a_rust_field_call_and_not_for_other_shapes() {
        let symbols = extract(
            Language::Rust,
            "struct S { inner: T }\nimpl S {\n    fn foo(&self) { self.inner.foo(); }\n    fn deep(&self) { self.inner.x.deep() }\n    fn two(&self) { self.inner.a(); self.inner.b() }\n    fn bare(&self) { helper() }\n    fn fwd(&self, a: u8, mut b: &str) -> u8 { self.inner.fwd(a, &b) }\n    fn renamed(&self) { self.inner.other() }\n    fn extra(&self, a: u8) { self.inner.extra(a, 1) }\n    fn swapped(&self, a: u8, b: u8) { self.inner.swapped(b, a) }\n}\nstruct N(T);\nimpl N {\n    fn foo(&self) { self.0.foo() }\n}\n",
            "pkg",
        );
        assert_eq!(
            find_by_name(&symbols, "fwd").delegation_field.as_deref(),
            Some("inner")
        );
        assert_eq!(
            find_by_name(&symbols, "foo").delegation_field.as_deref(),
            Some("inner")
        );
        for name in ["deep", "two", "bare", "renamed", "extra", "swapped"] {
            assert_eq!(
                find_by_name(&symbols, name).delegation_field,
                None,
                "{name}"
            );
        }
        assert!(!find_by_name(&symbols, "foo").is_pure_delegation);
    }
}
