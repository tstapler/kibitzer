//! Per-language adapter for the syntactic local-type walk that `god_class` (ATFD),
//! `feature_envy` and `isp_fat_interface` share: re-locating a symbol's declaration
//! node, collecting the locals whose type is readable without type inference, and
//! resolving a qualified type through the file's import aliases. `god_class` and
//! `feature_envy` reach every adapter through [`for_language`]; `isp_fat_interface` stays
//! bound to [`GO`] (`isp_fat_interface_lang` reaches the others). The ECMAScript, Java and Kotlin
//! adapters live in the submodules.
//!
//! Shared limits of the non-Go adapters, each a grammar gap rather than a guess:
//! - `val x = Foo()` (Kotlin) is indistinguishable from a function call without name
//!   resolution, so only annotated locals are recorded.
//! - Import aliases are Go-only (`ArchModel::file_import_aliases`), so a dotted type
//!   resolves to `None` for every other language until an alias model exists.
//! - Generic, union, array and function types resolve to `None`, as Go's do.

use std::collections::HashMap;

use tree_sitter::Node;

use crate::checker::Language;
use crate::god_class::node_text;
use crate::node_kind::GoKind;

mod ecma;
mod java;
mod kotlin;

pub(crate) trait LocalTypes {
    /// Finds the function or method declaration node whose declared name and 1-indexed
    /// start line match. `SymbolNode` records a declaration site, not a `Node` handle
    /// (it outlives the `Tree` it came from), so a fresh parse must be searched again.
    fn find_method_node<'a>(
        &self,
        node: Node<'a>,
        line: usize,
        name: &str,
        source: &str,
    ) -> Option<Node<'a>>;

    /// Records each local (parameter, typed declaration, or literal-initialised
    /// declaration) of `method` whose type is [`simple_type_name`](Self::simple_type_name)
    /// resolvable, as `name -> type text`.
    fn collect_typed_locals(&self, method: Node, source: &str, out: &mut HashMap<String, String>);

    /// The type name for a type expression, or `None` when its shape needs real type
    /// inference. A qualified name is returned verbatim (`pkg.Foo`).
    fn simple_type_name(&self, ty: Node, source: &str) -> Option<String>;

    /// Resolves a qualified [`simple_type_name`](Self::simple_type_name) result to
    /// `"{target_package}::{bare_name}"` through the file's import aliases; `None` for
    /// an unqualified name or an unresolved alias.
    fn resolve_qualified_type(
        &self,
        type_name: &str,
        file_aliases: Option<&HashMap<String, String>>,
    ) -> Option<String>;

    /// `(operand, field)` when `node` reads a field (not a method call) of a bare identifier,
    /// the one shape ATFD counts: `local.field`.
    fn data_member_access<'a>(&self, node: Node<'a>) -> Option<(Node<'a>, Node<'a>)>;

    /// Whether the unqualified `name` is a standard-library type, whose members are not a
    /// user type's data: reading `s.length` or `e.message` is not foreign-data access.
    /// Matched by name, so a user type that reuses one of these names is not counted either.
    fn is_library_type(&self, _name: &str) -> bool {
        false
    }
}

const ECMA_LIBRARY_TYPES: &[&str] = &[
    "Array",
    "BigInt",
    "Boolean",
    "Buffer",
    "Date",
    "Error",
    "EvalError",
    "Function",
    "Headers",
    "Map",
    "Number",
    "Object",
    "Promise",
    "RangeError",
    "ReferenceError",
    "RegExp",
    "Request",
    "Response",
    "Set",
    "String",
    "Symbol",
    "SyntaxError",
    "TypeError",
    "URIError",
    "URL",
    "URLSearchParams",
    "WeakMap",
    "WeakSet",
];

const JVM_LIBRARY_TYPES: &[&str] = &[
    "Any",
    "Boolean",
    "Byte",
    "CharSequence",
    "Char",
    "Character",
    "Class",
    "Collection",
    "Comparable",
    "Date",
    "Double",
    "Duration",
    "Error",
    "Exception",
    "File",
    "Float",
    "Instant",
    "Int",
    "Integer",
    "Iterable",
    "Iterator",
    "List",
    "LocalDate",
    "LocalDateTime",
    "Long",
    "Map",
    "Number",
    "Object",
    "Optional",
    "Pair",
    "Path",
    "Regex",
    "RuntimeException",
    "Sequence",
    "Set",
    "Short",
    "String",
    "StringBuilder",
    "Thread",
    "Throwable",
    "Triple",
    "URI",
    "URL",
    "UUID",
    "Uri",
];

/// The adapter for `language`, or `None` for one without a local-type walker (Rust, Python
/// and Bash).
pub(crate) fn for_language(language: Language) -> Option<&'static dyn LocalTypes> {
    match language {
        Language::Go => Some(&GO),
        Language::TypeScript | Language::Tsx | Language::JavaScript => Some(&ecma::ECMA),
        Language::Java => Some(&java::JAVA),
        Language::Kotlin => Some(&kotlin::KOTLIN),
        // No Python adapter: its field-data spike missed the recall bar (T3.2a), so T3.5c
        // does not run.
        Language::Python | Language::Rust | Language::Bash => None,
    }
}

/// Depth-first search for a node of one of `kinds` whose `name` field reads `name` and
/// whose start line is `line` (1-indexed). The name is compared raw, so a symbol whose
/// extracted name was rewritten (a TS computed method) is not found.
fn find_named_declaration<'a>(
    node: Node<'a>,
    line: usize,
    name: &str,
    source: &str,
    kinds: &[&str],
) -> Option<Node<'a>> {
    if kinds.contains(&node.kind())
        && node.start_position().row + 1 == line
        && node
            .child_by_field_name("name")
            .is_some_and(|n| node_text(n, source) == name)
    {
        return Some(node);
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find_map(|child| find_named_declaration(child, line, name, source, kinds))
}

/// `"{target}::{name}"` for `alias.Name` when `alias` is a known import alias. Exactly
/// one dot: `a.b.C` cannot be told apart from a nested type without a module graph.
fn resolve_single_qualifier(
    type_name: &str,
    file_aliases: Option<&HashMap<String, String>>,
) -> Option<String> {
    let (alias, name) = type_name.split_once('.')?;
    if name.contains('.') {
        return None;
    }
    let target = file_aliases?.get(alias)?;
    Some(format!("{target}::{name}"))
}

/// Test helper: `&[("a", "T")]` to the sorted pair list `collect_typed_locals` tests compare.
#[cfg(test)]
fn test_pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

pub(crate) struct GoLocalTypes;

/// The adapter every current caller uses; each caller is reached only for Go files
/// (nothing in the type system enforces that).
pub(crate) static GO: GoLocalTypes = GoLocalTypes;

impl LocalTypes for GoLocalTypes {
    // Matches both kinds: ATFD only looks up `Method` symbols, but ISP consumers are
    // just as often free functions (`func UseThing(t Thing)`).
    fn find_method_node<'a>(
        &self,
        node: Node<'a>,
        line: usize,
        name: &str,
        source: &str,
    ) -> Option<Node<'a>> {
        if matches!(
            GoKind::of(node),
            GoKind::MethodDeclaration | GoKind::FunctionDeclaration
        ) && node.start_position().row + 1 == line
            && node
                .child_by_field_name("name")
                .is_some_and(|n| node_text(n, source) == name)
        {
            return Some(node);
        }
        let mut cursor = node.walk();
        node.children(&mut cursor)
            .find_map(|child| self.find_method_node(child, line, name, source))
    }

    fn collect_typed_locals(&self, method: Node, source: &str, out: &mut HashMap<String, String>) {
        // The method's own (non-receiver) parameters.
        if let Some(params) = method.child_by_field_name("parameters") {
            let mut cursor = params.walk();
            for decl in params
                .children(&mut cursor)
                .filter(|c| GoKind::of(*c) == GoKind::ParameterDeclaration)
            {
                let Some(ty) = decl
                    .child_by_field_name("type")
                    .and_then(|t| self.simple_type_name(t, source))
                else {
                    continue;
                };
                let mut nc = decl.walk();
                for name_node in decl.children_by_field_name("name", &mut nc) {
                    out.insert(node_text(name_node, source).to_string(), ty.clone());
                }
            }
        }
        self.walk_typed_locals(method, source, out);
    }

    // `type_identifier` (`Foo`) and `pointer_type` around one (`*Foo`) give a bare,
    // local-package name; `qualified_type` (`pkg.Foo`) gives the raw text, which
    // `resolve_qualified_type` splits on the first `.` (a Go identifier has none).
    // Ceiling: function return values, interface dynamic types and generic
    // instantiations need real inference and resolve to `None`.
    fn simple_type_name(&self, ty: Node, source: &str) -> Option<String> {
        match GoKind::of(ty) {
            GoKind::TypeIdentifier => Some(node_text(ty, source).to_string()),
            GoKind::PointerType => ty
                .named_child(0)
                .and_then(|c| self.simple_type_name(c, source)),
            GoKind::QualifiedType => Some(node_text(ty, source).to_string()),
            _ => None,
        }
    }

    // Split from `simple_type_name` because only some callers (ATFD, ISP consumer
    // detection) need the target package.
    fn resolve_qualified_type(
        &self,
        type_name: &str,
        file_aliases: Option<&HashMap<String, String>>,
    ) -> Option<String> {
        let (alias, name) = type_name.split_once('.')?;
        let target_package = file_aliases?.get(alias)?;
        Some(format!("{target_package}::{name}"))
    }

    fn data_member_access<'a>(&self, node: Node<'a>) -> Option<(Node<'a>, Node<'a>)> {
        if GoKind::of(node) != GoKind::SelectorExpression || crate::god_class::is_call_target(node)
        {
            return None;
        }
        let operand = node
            .child_by_field_name("operand")
            .filter(|o| GoKind::of(*o) == GoKind::Identifier)?;
        Some((operand, node.child_by_field_name("field")?))
    }
}

impl GoLocalTypes {
    fn walk_typed_locals(&self, node: Node, source: &str, out: &mut HashMap<String, String>) {
        match GoKind::of(node) {
            GoKind::VarSpec => {
                if let Some(ty) = node
                    .child_by_field_name("type")
                    .and_then(|t| self.simple_type_name(t, source))
                {
                    let mut nc = node.walk();
                    for name_node in node.children_by_field_name("name", &mut nc) {
                        out.insert(node_text(name_node, source).to_string(), ty.clone());
                    }
                }
            }
            GoKind::ShortVarDeclaration => {
                if let (Some(left), Some(right)) = (
                    node.child_by_field_name("left"),
                    node.child_by_field_name("right"),
                ) && GoKind::of(left) == GoKind::ExpressionList
                    && GoKind::of(right) == GoKind::ExpressionList
                    && left.named_child_count() == 1
                    && right.named_child_count() == 1
                    && let Some(name_node) = left.named_child(0)
                    && GoKind::of(name_node) == GoKind::Identifier
                    && let Some(value) = right.named_child(0)
                    && GoKind::of(value) == GoKind::CompositeLiteral
                    && let Some(ty) = value
                        .child_by_field_name("type")
                        .and_then(|t| self.simple_type_name(t, source))
                {
                    out.insert(node_text(name_node, source).to_string(), ty);
                }
            }
            _ => {}
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.walk_typed_locals(child, source, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::{GrammarCache, Language};

    // Frozen copy of the pre-extraction `god_class` walker (including its
    // `expression_list` kind checks): the adapter must keep matching it on every shape below.
    mod frozen {
        use super::*;

        pub fn simple_type_name(ty: Node, source: &str) -> Option<String> {
            match GoKind::of(ty) {
                GoKind::TypeIdentifier | GoKind::QualifiedType => {
                    Some(node_text(ty, source).to_string())
                }
                GoKind::PointerType => ty.named_child(0).and_then(|c| simple_type_name(c, source)),
                _ => None,
            }
        }

        pub fn collect(method: Node, source: &str, out: &mut HashMap<String, String>) {
            if let Some(params) = method.child_by_field_name("parameters") {
                let mut cursor = params.walk();
                for decl in params
                    .children(&mut cursor)
                    .filter(|c| GoKind::of(*c) == GoKind::ParameterDeclaration)
                {
                    let Some(ty) = decl
                        .child_by_field_name("type")
                        .and_then(|t| simple_type_name(t, source))
                    else {
                        continue;
                    };
                    let mut nc = decl.walk();
                    for n in decl.children_by_field_name("name", &mut nc) {
                        out.insert(node_text(n, source).to_string(), ty.clone());
                    }
                }
            }
            walk(method, source, out);
        }

        fn walk(node: Node, source: &str, out: &mut HashMap<String, String>) {
            match GoKind::of(node) {
                GoKind::VarSpec => {
                    if let Some(ty) = node
                        .child_by_field_name("type")
                        .and_then(|t| simple_type_name(t, source))
                    {
                        let mut nc = node.walk();
                        for n in node.children_by_field_name("name", &mut nc) {
                            out.insert(node_text(n, source).to_string(), ty.clone());
                        }
                    }
                }
                GoKind::ShortVarDeclaration => {
                    if let (Some(l), Some(r)) = (
                        node.child_by_field_name("left"),
                        node.child_by_field_name("right"),
                    ) && GoKind::of(l) == GoKind::ExpressionList
                        && GoKind::of(r) == GoKind::ExpressionList
                        && l.named_child_count() == 1
                        && r.named_child_count() == 1
                        && let Some(n) = l.named_child(0)
                        && GoKind::of(n) == GoKind::Identifier
                        && let Some(v) = r.named_child(0)
                        && GoKind::of(v) == GoKind::CompositeLiteral
                        && let Some(ty) = v
                            .child_by_field_name("type")
                            .and_then(|t| simple_type_name(t, source))
                    {
                        out.insert(node_text(n, source).to_string(), ty);
                    }
                }
                _ => {}
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                walk(child, source, out);
            }
        }
    }

    const SRC: &str = "package p

import \"other\"

func (r *R) Method(a Foo, b *Bar, c, d other.Baz, e []Foo, f map[string]Foo, g func() Foo) {
\tvar x Foo
\tvar y, z *other.Qux
\tvar w []Foo
\tp := Pt{}
\tq := &Pt{}
\tr2 := other.T{}
\ts := mk()
\ta2, b2 := Foo{}, Bar{}
\tfn := func(inner Inner) {
\t\tvar deep Deep
\t\t_ = deep
\t}
\t_ = fn
}

func Free(h Handler) {}
";

    fn go_tree() -> tree_sitter::Tree {
        GrammarCache::new().parse(Language::Go, SRC).unwrap()
    }

    #[test]
    fn collect_typed_locals_matches_frozen_walker_on_every_shape() {
        let tree = go_tree();
        for (line, name) in [(5, "Method"), (21, "Free")] {
            let node = GO
                .find_method_node(tree.root_node(), line, name, SRC)
                .unwrap_or_else(|| panic!("{name} not found"));
            let (mut got, mut want) = (HashMap::new(), HashMap::new());
            GO.collect_typed_locals(node, SRC, &mut got);
            frozen::collect(node, SRC, &mut want);
            assert_eq!(got, want, "{name}");
        }
    }

    #[test]
    fn collect_typed_locals_pins_the_recognized_shapes() {
        let tree = go_tree();
        let node = GO
            .find_method_node(tree.root_node(), 5, "Method", SRC)
            .unwrap();
        let mut got = HashMap::new();
        GO.collect_typed_locals(node, SRC, &mut got);
        let mut pairs: Vec<_> = got.into_iter().collect();
        pairs.sort();
        let expect = [
            ("a", "Foo"),
            ("b", "Bar"),
            ("c", "other.Baz"),
            ("d", "other.Baz"),
            ("deep", "Deep"),
            ("p", "Pt"),
            ("r2", "other.T"),
            ("x", "Foo"),
            ("y", "other.Qux"),
            ("z", "other.Qux"),
        ];
        let expect: Vec<_> = expect
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(pairs, expect);
    }

    // Shapes the `:=` arm must reject. Mismatched counts are not valid Go but do parse,
    // and each count check is otherwise masked by the other on balanced inputs.
    #[test]
    fn short_var_declaration_rejects_unbalanced_non_identifier_and_non_literal_shapes() {
        let src = "package p

func M(i interface{}, s []S) {
\ta3, b3 := Foo{}
\ta4 := Foo{}, Bar{}
\ts.f := Foo{}
\tv := i.(Foo)
\tok := Foo{}
}
";
        let tree = GrammarCache::new().parse(Language::Go, src).unwrap();
        let node = GO.find_method_node(tree.root_node(), 3, "M", src).unwrap();
        let (mut got, mut want) = (HashMap::new(), HashMap::new());
        GO.collect_typed_locals(node, src, &mut got);
        frozen::collect(node, src, &mut want);
        assert_eq!(got, want);
        let mut keys: Vec<_> = got.keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["ok"], "parameters of non-simple type add nothing");
    }

    #[test]
    fn find_method_node_requires_both_line_and_name() {
        let tree = go_tree();
        let root = tree.root_node();
        assert!(GO.find_method_node(root, 5, "Method", SRC).is_some());
        assert!(GO.find_method_node(root, 21, "Free", SRC).is_some());
        assert!(GO.find_method_node(root, 6, "Method", SRC).is_none());
        assert!(GO.find_method_node(root, 5, "Free", SRC).is_none());
    }

    #[test]
    fn resolve_qualified_type_needs_a_known_alias() {
        let aliases: HashMap<String, String> =
            [("other".to_string(), "mod/other".to_string())].into();
        assert_eq!(
            GO.resolve_qualified_type("other.Baz", Some(&aliases))
                .as_deref(),
            Some("mod/other::Baz")
        );
        assert_eq!(GO.resolve_qualified_type("Foo", Some(&aliases)), None);
        assert_eq!(GO.resolve_qualified_type("nope.Baz", Some(&aliases)), None);
        assert_eq!(GO.resolve_qualified_type("other.Baz", None), None);
    }

    #[test]
    fn for_language_covers_every_language_with_a_walker() {
        for lang in Language::ALL {
            let expected = !matches!(lang, Language::Rust | Language::Python | Language::Bash);
            assert_eq!(for_language(*lang).is_some(), expected, "{lang:?}");
        }
    }

    #[test]
    fn each_adapter_finds_its_own_languages_declaration() {
        // Go's `method_declaration` is the one kind no ECMAScript declaration shares, so a
        // Go source fails to find its method under any other adapter.
        let cases = [
            (Language::Go, "package p; func (r R) M(a Foo) {}\n", "M"),
            (Language::TypeScript, "class A { m(a: Foo) {} }\n", "m"),
            (Language::JavaScript, "function f(a) {}\n", "f"),
            (
                Language::Tsx,
                "function f(a: Foo) { return <div/>; }\n",
                "f",
            ),
            (Language::Java, "class A { void m(Foo a) {} }\n", "m"),
            (Language::Kotlin, "fun f(a: Foo) {}\n", "f"),
        ];
        for (lang, src, name) in cases {
            let tree = GrammarCache::new().parse(lang, src).unwrap();
            let own = for_language(lang).unwrap();
            assert!(
                own.find_method_node(tree.root_node(), 1, name, src)
                    .is_some(),
                "{lang:?} adapter"
            );
        }
    }

    fn accesses(lang: Language, src: &str) -> Vec<(String, String)> {
        fn walk(lt: &dyn LocalTypes, node: Node, src: &str, out: &mut Vec<(String, String)>) {
            if let Some((operand, field)) = lt.data_member_access(node) {
                out.push((
                    node_text(operand, src).to_string(),
                    node_text(field, src).to_string(),
                ));
            }
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                walk(lt, child, src, out);
            }
        }
        let tree = GrammarCache::new().parse(lang, src).unwrap();
        let mut out = Vec::new();
        walk(for_language(lang).unwrap(), tree.root_node(), src, &mut out);
        out
    }

    #[test]
    fn data_member_access_counts_a_field_read_and_not_a_call_in_every_language() {
        let cases = [
            (
                Language::Go,
                "package p\nfunc f(a A) { _ = a.b; a.M(); a.c.M(); _ = (*a).d; _ = f().e }\n",
                vec![("a", "b"), ("a", "c")],
            ),
            (
                Language::TypeScript,
                "function f(a: A) { a.b; a.m(); a.c.m(); new a.K(); this.x; a?.d; a[0]; g().e; }",
                vec![("a", "b"), ("a", "c"), ("a", "d")],
            ),
            (
                Language::Tsx,
                "function f(a: A) { a.b; a.m(); return <div/>; }",
                vec![("a", "b")],
            ),
            (
                Language::JavaScript,
                "function f(a) { a.b; a.m(); a.c.m(); new a.K(); this.x; }",
                vec![("a", "b"), ("a", "c")],
            ),
            (
                Language::Java,
                "class A { void f(B a) { int x = a.b; a.m(); a.c.m(); int y = this.x; } }",
                vec![("a", "b"), ("a", "c")],
            ),
            (
                Language::Kotlin,
                "class A { fun f(a: B) { val x = a.b; a.m(); a.c.m(); val y = this.x; a?.d } }",
                vec![("a", "b"), ("a", "c"), ("a", "d")],
            ),
        ];
        for (lang, src, want) in cases {
            let want: Vec<(String, String)> = want
                .into_iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect();
            assert_eq!(accesses(lang, src), want, "{lang:?}");
        }
    }

    /// Spelled out (not read from the consts) so deleting one name from a list fails.
    #[test]
    fn every_listed_library_type_is_recognised_and_a_user_type_is_not() {
        let ecma = [
            "Array",
            "BigInt",
            "Boolean",
            "Buffer",
            "Date",
            "Error",
            "EvalError",
            "Function",
            "Headers",
            "Map",
            "Number",
            "Object",
            "Promise",
            "RangeError",
            "ReferenceError",
            "RegExp",
            "Request",
            "Response",
            "Set",
            "String",
            "Symbol",
            "SyntaxError",
            "TypeError",
            "URIError",
            "URL",
            "URLSearchParams",
            "WeakMap",
            "WeakSet",
        ];
        let jvm = [
            "Any",
            "Boolean",
            "Byte",
            "CharSequence",
            "Char",
            "Character",
            "Class",
            "Collection",
            "Comparable",
            "Date",
            "Double",
            "Duration",
            "Error",
            "Exception",
            "File",
            "Float",
            "Instant",
            "Int",
            "Integer",
            "Iterable",
            "Iterator",
            "List",
            "LocalDate",
            "LocalDateTime",
            "Long",
            "Map",
            "Number",
            "Object",
            "Optional",
            "Pair",
            "Path",
            "Regex",
            "RuntimeException",
            "Sequence",
            "Set",
            "Short",
            "String",
            "StringBuilder",
            "Thread",
            "Throwable",
            "Triple",
            "URI",
            "URL",
            "UUID",
            "Uri",
        ];
        for (lang, names) in [
            (Language::TypeScript, &ecma[..]),
            (Language::JavaScript, &ecma[..]),
            (Language::Java, &jvm[..]),
            (Language::Kotlin, &jvm[..]),
        ] {
            let lt = for_language(lang).unwrap();
            for name in names {
                assert!(lt.is_library_type(name), "{lang:?}: {name}");
            }
            assert!(!lt.is_library_type("Invoice"), "{lang:?}");
        }
        assert_eq!(ECMA_LIBRARY_TYPES.len(), ecma.len());
        assert_eq!(JVM_LIBRARY_TYPES.len(), jvm.len());
        assert!(
            !for_language(Language::Go)
                .unwrap()
                .is_library_type("String")
        );
    }
}
