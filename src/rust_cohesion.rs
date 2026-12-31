//! Rust arm of `god-class`, over the `self.<field>` accesses of `rust_fields`. Only
//! inherent, production methods are judged: a trait impl's method set is fixed by the
//! trait, so splitting it is not the author's call. `lcom` has no Rust arm
//! (`docs/lcom-false-positives.md`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use tree_sitter::{Node, Tree};

use crate::arch_model::{ArchModel, PackageNode, SymbolKind, SymbolNode};
use crate::architecture_checks::ArchFinding;
use crate::checker::{GrammarCache, Language};
use crate::checkers::complexity::rust_cyclomatic_complexity;
use crate::checkers::rust_errors::{FindingParts, MessageBuilder, measured_vs_threshold};
use crate::hierarchy_checks::is_ignorable_symbol;
use crate::node_kind::RustKind;
use crate::rust_fields::{has_self_parameter, is_callee};

/// Inherent production methods of `pkg`, by owning type name.
pub(crate) fn inherent_methods<'a>(
    model: &ArchModel,
    pkg: &'a PackageNode,
) -> BTreeMap<&'a str, Vec<&'a SymbolNode>> {
    inherent_methods_where(model, pkg, |_| true)
}

/// [`inherent_methods`] over the exported symbols only, as the god-class check judged them when
/// its model was pruned to exported symbols.
fn exported_inherent_methods<'a>(
    model: &ArchModel,
    pkg: &'a PackageNode,
) -> BTreeMap<&'a str, Vec<&'a SymbolNode>> {
    inherent_methods_where(model, pkg, |s| s.exported)
}

fn inherent_methods_where<'a>(
    model: &ArchModel,
    pkg: &'a PackageNode,
    keep: impl Fn(&SymbolNode) -> bool,
) -> BTreeMap<&'a str, Vec<&'a SymbolNode>> {
    let mut map: BTreeMap<&str, Vec<&SymbolNode>> = BTreeMap::new();
    for s in pkg.symbols.iter().filter(|s| keep(s)) {
        let rel = s.file.strip_prefix(&model.repo_root).unwrap_or(&s.file);
        if s.kind == SymbolKind::Method
            && s.file.extension().is_some_and(|e| e == "rs")
            && !s.in_trait_impl
            && !is_ignorable_symbol(model, s)
            && crate::rust_syntax::is_production_path(rel)
            && let Some(parent) = &s.parent
        {
            map.entry(parent.as_str()).or_default().push(s);
        }
    }
    map
}

/// Where to anchor a type-level finding: the type's declaration when it shares the module of
/// its `impl`, else the first method.
fn anchor<'a>(pkg: &'a PackageNode, type_name: &str, methods: &[&'a SymbolNode]) -> &'a SymbolNode {
    pkg.symbols
        .iter()
        .filter(|s| s.exported)
        .find(|s| s.kind == SymbolKind::Type && s.name == type_name)
        .unwrap_or(methods[0])
}

/// Method id -> the field ids it accesses.
fn accesses_by_method(model: &ArchModel) -> HashMap<&str, HashSet<&str>> {
    let mut map: HashMap<&str, HashSet<&str>> = HashMap::new();
    for a in &model.field_accesses {
        map.entry(a.from.as_str()).or_default().insert(&a.to);
    }
    map
}

/// Parsed Rust files, one parse each.
#[derive(Default)]
pub(crate) struct Files(HashMap<std::path::PathBuf, Option<(String, Tree)>>);

impl Files {
    pub(crate) fn get(&mut self, file: &std::path::Path) -> Option<&(String, Tree)> {
        self.0
            .entry(file.to_path_buf())
            .or_insert_with(|| {
                let source = std::fs::read_to_string(file).ok()?;
                let tree = GrammarCache::new().parse(Language::Rust, &source).ok()?;
                Some((source, tree))
            })
            .as_ref()
    }
}

pub(crate) fn function_at(node: Node, line: usize) -> Option<Node> {
    if RustKind::of(node) == RustKind::FunctionItem && node.start_position().row + 1 == line {
        return Some(node);
    }
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter(|c| c.start_position().row < line && c.end_position().row + 1 >= line)
        .find_map(|c| function_at(c, line))
}

fn text<'a>(node: Node, source: &'a str) -> &'a str {
    &source[node.start_byte()..node.end_byte()]
}

/// `T` for `T`, `&T`, `&'a mut T`, `a::T<U>`; `None` for tuples, slices, trait objects etc.
fn named_type<'a>(ty: Node, source: &'a str) -> Option<&'a str> {
    match RustKind::of(ty) {
        RustKind::TypeIdentifier => Some(text(ty, source)),
        RustKind::ReferenceType | RustKind::GenericType => {
            named_type(ty.child_by_field_name("type")?, source)
        }
        RustKind::ScopedTypeIdentifier => ty.child_by_field_name("name").map(|n| text(n, source)),
        _ => None,
    }
}

/// Locals whose type is written out: typed parameters and `let`s, and `let x = T { .. }`.
fn typed_locals<'a>(
    node: Node,
    source: &'a str,
    own_unit_only: bool,
    out: &mut HashMap<&'a str, &'a str>,
) {
    let binds = match RustKind::of(node) {
        RustKind::Parameter => true,
        // `own_unit_only` is feature-envy: a value the method built itself is not foreign data.
        RustKind::LetDeclaration => !own_unit_only,
        _ => false,
    };
    if binds
        && let Some(pattern) = node.child_by_field_name("pattern")
        && RustKind::of(pattern) == RustKind::Identifier
    {
        let ty = node
            .child_by_field_name("type")
            .and_then(|t| named_type(t, source))
            .or_else(|| {
                let value = node.child_by_field_name("value")?;
                (RustKind::of(value) == RustKind::StructExpression)
                    .then(|| named_type(value.child_by_field_name("name")?, source))?
            });
        if let Some(ty) = ty {
            out.insert(text(pattern, source), ty);
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if own_unit_only && RustKind::of(child) == RustKind::FunctionItem {
            continue;
        }
        typed_locals(child, source, own_unit_only, out);
    }
}

/// `(type, field)` pairs read through typed locals of structs other than `own`.
struct ForeignScan<'a, 'm> {
    source: &'a str,
    locals: HashMap<&'a str, &'a str>,
    fields_by_type: &'m HashMap<&'m str, &'m BTreeSet<String>>,
    own: &'m str,
    skip_nested_fns: bool,
    found: BTreeSet<(&'a str, &'a str)>,
}

impl ForeignScan<'_, '_> {
    fn visit(&mut self, node: Node) {
        if RustKind::of(node) == RustKind::FieldExpression
            && let Some(value) = node.child_by_field_name("value")
            && let Some(field) = node.child_by_field_name("field")
            && let Some(&ty) = self.locals.get(text(value, self.source))
            && ty != self.own
            && !is_callee(node)
            && self
                .fields_by_type
                .get(ty)
                .is_some_and(|f| f.contains(text(field, self.source)))
        {
            self.found.insert((ty, text(field, self.source)));
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if self.skip_nested_fns && RustKind::of(child) == RustKind::FunctionItem {
                continue;
            }
            self.visit(child);
        }
    }
}

/// Distinct `(type, field)` pairs `method` reads through typed locals of structs other than
/// `own`; calls and ambiguous struct names are not counted. Only parameters count as typed
/// locals, and nested `fn` items are their own units and are skipped.
pub(crate) fn foreign_field_pairs(
    method: Node,
    source: &str,
    own: &str,
    fields_by_type: &HashMap<&str, &BTreeSet<String>>,
) -> BTreeSet<(String, String)> {
    let mut scan = ForeignScan {
        source,
        locals: HashMap::new(),
        fields_by_type,
        own,
        skip_nested_fns: true,
        found: BTreeSet::new(),
    };
    typed_locals(method, source, true, &mut scan.locals);
    scan.visit(method);
    scan.found
        .into_iter()
        .map(|(t, f)| (t.into(), f.into()))
        .collect()
}

fn tight_class_cohesion(methods: &[&SymbolNode], accesses: &HashMap<&str, HashSet<&str>>) -> f64 {
    let sets: Vec<Option<&HashSet<&str>>> = methods
        .iter()
        .map(|m| accesses.get(m.id.as_str()))
        .collect();
    let n = sets.len();
    if n < 2 {
        return 1.0;
    }
    let mut connected = 0;
    for (i, a) in sets.iter().enumerate() {
        for b in &sets[i + 1..] {
            if let (Some(a), Some(b)) = (a, b)
                && !a.is_disjoint(b)
            {
                connected += 1;
            }
        }
    }
    connected as f64 / (n * (n - 1) / 2) as f64
}

/// The `god-class` thresholds, passed in so both arms share one definition.
pub(crate) struct GodClassLimits {
    pub wmc: usize,
    pub atfd: usize,
    pub tcc: f64,
    pub min_methods: usize,
}

/// Struct name to its fields, for names declared once among the repo's Rust structs: an
/// ambiguous name is never counted as foreign data. Go structs are not Rust types.
pub(crate) fn fields_by_type(model: &ArchModel) -> HashMap<&str, &BTreeSet<String>> {
    let mut named: HashMap<&str, Option<&BTreeSet<String>>> = HashMap::new();
    // A tuple struct is no foreign data (reads are by field name) and, as in bevy's benches'
    // `Transform(Mat4)`, must not make a same-named struct ambiguous.
    for (id, fields) in rust_structs(model).filter(|(_, f)| !is_positional(f)) {
        let name = id.rsplit_once("::").map_or(id, |(_, n)| n);
        named
            .entry(name)
            .and_modify(|v| *v = None)
            .or_insert(Some(fields));
    }
    named
        .into_iter()
        .filter_map(|(k, v)| Some((k, v?)))
        .collect()
}

fn is_positional(fields: &BTreeSet<String>) -> bool {
    fields.iter().all(|f| f.bytes().all(|b| b.is_ascii_digit()))
}

/// `"{package}::{Type}"` ids with their fields, for the structs declared in Rust packages.
fn rust_structs(model: &ArchModel) -> impl Iterator<Item = (&str, &BTreeSet<String>)> {
    model.struct_field_names.iter().filter_map(|(id, fields)| {
        let (package, _) = id.rsplit_once("::")?;
        let pkg = model.packages.get(package)?;
        pkg.files
            .iter()
            .any(|f| f.extension().is_some_and(|e| e == "rs"))
            .then_some((id.as_str(), fields))
    })
}

/// An associated function (no `self`) is not a method. A file that cannot be re-read keeps it.
pub(crate) fn takes_self(m: &SymbolNode, files: &mut Files) -> bool {
    files.get(&m.file).is_none_or(|(source, tree)| {
        function_at(tree.root_node(), m.line).is_none_or(|f| has_self_parameter(f, source))
    })
}

/// `(WMC, ATFD)` of one type's methods; a file that cannot be re-read contributes nothing.
fn wmc_and_atfd(
    methods: &[&SymbolNode],
    own: &str,
    fields_by_type: &HashMap<&str, &BTreeSet<String>>,
    files: &mut Files,
) -> (usize, usize) {
    let mut wmc = 0;
    let mut foreign: BTreeSet<(String, String)> = BTreeSet::new();
    for m in methods {
        let Some((source, tree)) = files.get(&m.file) else {
            continue;
        };
        let Some(node) = function_at(tree.root_node(), m.line) else {
            continue;
        };
        wmc += rust_cyclomatic_complexity(node);
        let mut scan = ForeignScan {
            source,
            locals: HashMap::new(),
            fields_by_type,
            own,
            skip_nested_fns: false,
            found: BTreeSet::new(),
        };
        typed_locals(node, source, false, &mut scan.locals);
        scan.visit(node);
        foreign.extend(scan.found.into_iter().map(|(t, f)| (t.into(), f.into())));
    }
    (wmc, foreign.len())
}

/// The id of the struct that `type_name`'s inherent impl in `pkg` is for, when it has state.
/// An enum or unit struct has no state for TCC to measure (0.00 by construction), so it must
/// not reach the cohesion gate. The id is package-qualified: a stateful `G` elsewhere does
/// not make this `G` stateful. An `impl` in another module than its struct resolves to the
/// only Rust struct of that name, unless this module declares a type of that name itself.
fn stateful_type_id<'a>(
    pkg: &PackageNode,
    type_name: &str,
    structs: &[(&'a str, &'a BTreeSet<String>)],
) -> Option<&'a str> {
    let own = format!("{}::{type_name}", pkg.path);
    let found = structs.iter().find(|(id, _)| *id == own);
    let found = match found {
        Some(found) => Some(found),
        None if declares_type(pkg, type_name) => None,
        None => {
            let mut same_name = structs
                .iter()
                .filter(|(id, _)| id.rsplit_once("::").is_some_and(|(_, n)| n == type_name));
            same_name.next().filter(|_| same_name.next().is_none())
        }
    };
    found
        .filter(|(_, fields)| !fields.is_empty())
        .map(|(id, _)| *id)
}

fn declares_type(pkg: &PackageNode, type_name: &str) -> bool {
    pkg.symbols
        .iter()
        .filter(|s| s.exported)
        .any(|s| s.kind == SymbolKind::Type && s.name == type_name)
}

pub(crate) fn god_class(model: &ArchModel, limits: &GodClassLimits) -> Vec<ArchFinding> {
    let fields_by_type = fields_by_type(model);
    let accesses = accesses_by_method(model);
    let structs: Vec<_> = rust_structs(model).collect();
    let mut files = Files::default();
    let mut messages = MessageBuilder::default();
    let mut findings = Vec::new();
    for pkg in model.packages.values() {
        for (type_name, mut methods) in exported_inherent_methods(model, pkg) {
            if stateful_type_id(pkg, type_name, &structs).is_none() {
                continue;
            }
            methods.sort_by_key(|m| (&m.file, m.line));
            methods.dedup_by(|a, b| a.id == b.id);
            if methods.len() < limits.min_methods {
                continue;
            }
            methods.retain(|m| takes_self(m, &mut files));
            let tcc = tight_class_cohesion(&methods, &accesses);
            if methods.len() < limits.min_methods || tcc >= limits.tcc {
                continue;
            }
            let (wmc, atfd) = wmc_and_atfd(&methods, type_name, &fields_by_type, &mut files);
            if wmc <= limits.wmc || atfd <= limits.atfd {
                continue;
            }
            let at = anchor(pkg, type_name, &methods);
            findings.push(ArchFinding {
                related_files: Vec::new(),
                file: Some(at.file.clone()),
                line: Some(at.line),
                message: messages.build(&FindingParts {
                    check: "god-class",
                    symbol: type_name,
                    line: at.line,
                    problem: &format!(
                        "WMC {}, ATFD {}, TCC {tcc:.2} < {} across {} inherent methods",
                        measured_vs_threshold(wmc, limits.wmc),
                        measured_vs_threshold(atfd, limits.atfd),
                        limits.tcc,
                        methods.len()
                    ),
                    fix: "extract a type that owns part of this state and behaviour",
                }),
                severity_override: None,
                operation: None,
            });
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ArchitectureConfig;
    use crate::test_support::TempRepo;

    fn run(check: &str, src: &str) -> Vec<ArchFinding> {
        TempRepo::new(
            "rust-cohesion",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("src/lib.rs", src),
            ],
        )
        .run_registry_entry(check, &ArchitectureConfig::default())
        .expect("check runs")
    }

    fn pkg_of(symbols: Vec<SymbolNode>) -> PackageNode {
        PackageNode {
            path: "pkg".to_string(),
            files: vec![],
            symbols,
        }
    }

    #[test]
    fn anchor_and_declares_type_ignore_a_private_type_of_the_same_name() {
        use crate::hierarchy_checks::fixtures::sym;
        let mut private = sym("pkg", "G", SymbolKind::Type, None);
        private.exported = false;
        private.line = 1;
        let mut public = sym("pkg", "G", SymbolKind::Type, None);
        public.line = 9;
        let method = sym("pkg", "m", SymbolKind::Method, Some("G"));
        let both = pkg_of(vec![private.clone(), public, method.clone()]);
        assert_eq!(anchor(&both, "G", &[&method]).line, 9);
        let only_private = pkg_of(vec![private, method.clone()]);
        assert!(!declares_type(&only_private, "G"));
        assert_eq!(
            anchor(&only_private, "G", &[&method]).kind,
            SymbolKind::Method
        );
    }

    fn god_source() -> String {
        let other = "pub struct Other { pub a: u8, pub b: u8, pub c: u8, pub d: u8, pub e: u8, pub f: u8 }\n";
        let branches = "if o.a > 0 {} ".repeat(12);
        let methods: String = ["a", "b", "c", "d"]
            .iter()
            .map(|n| {
                format!("    pub fn m{n}(&self, o: &Other) -> u8 {{ {branches}self.{n} + o.a + o.b + o.c + o.d + o.e + o.f }}\n")
            })
            .collect();
        format!("{other}pub struct G {{ a: u8, b: u8, c: u8, d: u8 }}\nimpl G {{\n{methods}}}\n")
    }

    /// `G` with four heavy methods over `fields`, each reading a different one of `own`.
    fn god_impl(decl: &str, generics: &str, own: [&str; 4]) -> String {
        let other = "pub struct Other { pub a: u8, pub b: u8, pub c: u8, pub d: u8, pub e: u8, pub f: u8 }\n";
        let branches = "if o.a > 0 {} ".repeat(12);
        let methods: String = own
            .iter()
            .enumerate()
            .map(|(i, f)| {
                format!("    pub fn m{i}(&self, o: &Other) -> u8 {{ {branches}self.{f} + o.a + o.b + o.c + o.d + o.e + o.f }}\n")
            })
            .collect();
        format!("{other}{decl}\nimpl{generics} G{generics} {{\n{methods}}}\n")
    }

    fn run_files(files: &[(&str, &str)]) -> Vec<ArchFinding> {
        TempRepo::new("rust-cohesion-files", files)
            .run_registry_entry("god-class", &ArchitectureConfig::default())
            .expect("check runs")
    }

    #[test]
    fn god_class_rust_fires_for_a_tuple_struct() {
        let src = god_impl("pub struct G(u8, u8, u8, u8);", "", ["0", "1", "2", "3"]);
        let found = run("god-class", &src);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].message.contains("TCC 0.00"),
            "{}",
            found[0].message
        );
    }

    #[test]
    fn god_class_rust_fires_for_a_generic_tuple_struct_with_visibility_and_attrs() {
        let src = god_impl(
            "pub struct G<T>(T, pub u8, #[allow(dead_code)] u8, pub(crate) u8);",
            "<T>",
            ["0", "1", "2", "3"],
        );
        assert_eq!(run("god-class", &src).len(), 1);
    }

    #[test]
    fn god_class_rust_uses_tuple_field_reads_for_cohesion() {
        let src = god_impl("pub struct G(u8, u8, u8, u8);", "", ["0", "0", "0", "0"]);
        assert!(
            run("god-class", &src).is_empty(),
            "every method shares self.0"
        );
    }

    #[test]
    fn god_class_rust_is_silent_for_a_unit_struct() {
        let src = god_impl("pub struct G;", "", ["0", "0", "0", "0"]).replace("self.0 +", "0 +");
        assert!(run("god-class", &src).is_empty());
    }

    fn same_name_stateful_elsewhere(layout: [(&str, &str); 2]) -> Vec<ArchFinding> {
        let unit = god_impl("pub struct G;", "", ["0", "0", "0", "0"]).replace("self.0 +", "0 +");
        let state = "pub struct G { pub x: u8, pub y: u8 }\n";
        run_files(&[
            ("Cargo.toml", "[workspace]\nmembers = [\"a\", \"b\"]\n"),
            ("a/Cargo.toml", "[package]\nname = \"a\"\n"),
            ("b/Cargo.toml", "[package]\nname = \"b\"\n"),
            (layout[0].0, &unit),
            (layout[1].0, state),
        ])
    }

    #[test]
    fn god_class_rust_does_not_borrow_state_from_a_same_named_type_in_another_crate() {
        let found = same_name_stateful_elsewhere([("a/src/lib.rs", ""), ("b/src/lib.rs", "")]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn god_class_rust_does_not_borrow_state_from_a_same_named_type_in_another_module() {
        let unit = god_impl("pub struct G;", "", ["0", "0", "0", "0"]).replace("self.0 +", "0 +");
        let found = run_files(&[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", "pub mod a;\npub mod b;\n"),
            ("src/a/mod.rs", &unit),
            ("src/b/mod.rs", "pub struct G { pub x: u8 }\n"),
        ]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn god_class_rust_still_fires_for_the_stateful_one_of_two_same_named_types() {
        let heavy = god_impl(
            "pub struct G { a: u8, b: u8, c: u8, d: u8 }",
            "",
            ["a", "b", "c", "d"],
        );
        let found = run_files(&[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", "pub mod a;\npub mod b;\n"),
            ("src/a/mod.rs", &heavy),
            ("src/b/mod.rs", "pub enum G { A }\n"),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn god_class_rust_foreign_struct_stays_unambiguous_next_to_a_same_named_tuple_struct() {
        let found = run_files(&[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", &format!("pub mod bench;\n{}", god_source())),
            ("src/bench.rs", "pub struct Other(pub u8);\n"),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn god_class_rust_finding_survives_a_same_named_go_struct() {
        let go = "package p\n\ntype Other struct{ X int }\n";
        let found = run_files(&[
            ("go.mod", "module example.com/m\n\ngo 1.22\n"),
            ("p/p.go", go),
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", &god_source()),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn god_class_go_arm_findings_are_anchored_to_a_go_file() {
        let found = run_files(&[
            ("go.mod", "module example.com/m\n\ngo 1.22\n"),
            ("p/p.go", &go_god_source()),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
        let file = found[0].file.as_ref().expect("anchored");
        assert!(file.extension().is_some_and(|e| e == "go"), "{file:?}");
    }

    #[test]
    fn god_class_go_arm_anchors_to_the_first_method_line() {
        let src = go_god_source();
        let expected = src
            .lines()
            .position(|l| l.starts_with("func (g *G) Ma("))
            .expect("Ma declared")
            + 1;
        let found = run_files(&[
            ("go.mod", "module example.com/m\n\ngo 1.22\n"),
            ("p/p.go", &src),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].line, Some(expected), "{found:?}");
    }

    #[test]
    fn god_class_go_arm_anchors_to_the_first_file_then_line_when_methods_span_files() {
        let method = |n: &str| {
            let branches = "if o.A > 0 {\n}\n".repeat(12);
            format!(
                "func (g *G) M{n}(o *Other) int {{\n{branches}return g.{n} + o.A + o.B + o.C + o.D + o.E + o.F\n}}\n\n"
            )
        };
        let early_in_z = format!("package p\n\n{}{}", method("a"), method("b"));
        let late_in_a = format!(
            "package p\n\ntype Other struct{{ A, B, C, D, E, F int }}\n\ntype G struct{{ a, b, c, d int }}\n{}{}{}",
            "\n".repeat(40),
            method("c"),
            method("d")
        );
        let late_line = late_in_a
            .lines()
            .position(|l| l.starts_with("func (g *G) Mc("))
            .unwrap()
            + 1;
        let found = run_files(&[
            ("go.mod", "module example.com/m\n\ngo 1.22\n"),
            ("p/z.go", &early_in_z),
            ("p/a.go", &late_in_a),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
        let file = found[0].file.as_ref().unwrap();
        assert!(file.ends_with("p/a.go"), "{file:?}");
        assert_eq!(found[0].line, Some(late_line), "{found:?}");
    }

    const G_FIELDS: &str = "pub struct G { a: u8, b: u8, c: u8, d: u8 }\n";

    #[test]
    fn god_class_rust_fires_for_an_impl_in_a_different_module_than_its_only_struct() {
        let imp = god_impl("", "", ["a", "b", "c", "d"]);
        let found = run_files(&[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", "pub mod a;\npub mod b;\n"),
            ("src/a/mod.rs", G_FIELDS),
            ("src/b/mod.rs", &imp),
        ]);
        assert_eq!(found.len(), 1, "{found:?}");
    }

    #[test]
    fn god_class_rust_stays_silent_when_two_structs_share_a_name_and_the_impl_is_in_a_third_module()
    {
        // Documented limitation: the impl cannot be attributed to either struct, so it is skipped.
        let imp = god_impl("", "", ["a", "b", "c", "d"]);
        let found = run_files(&[
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", "pub mod a;\npub mod b;\npub mod c;\n"),
            ("src/a/mod.rs", G_FIELDS),
            ("src/b/mod.rs", G_FIELDS),
            ("src/c/mod.rs", &imp),
        ]);
        assert!(found.is_empty(), "{found:?}");
    }

    pub(crate) fn go_god_source() -> String {
        let branches = "if o.A > 0 {\n}\n".repeat(12);
        let methods: String = ["a", "b", "c", "d"]
            .iter()
            .map(|n| {
                format!(
                    "func (g *G) M{n}(o *Other) int {{\n{branches}return g.{n} + o.A + o.B + o.C + o.D + o.E + o.F\n}}\n\n"
                )
            })
            .collect();
        format!(
            "package p\n\ntype Other struct{{ A, B, C, D, E, F int }}\n\ntype G struct{{ a, b, c, d int }}\n\n{methods}"
        )
    }

    #[test]
    fn god_class_rust_fires_when_all_three_metrics_cross() {
        let found = run("god-class", &god_source());
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].message.starts_with("god-class: G ("),
            "{}",
            found[0].message
        );
        assert!(found[0].message.contains("ATFD 6 > 5"));
    }

    #[test]
    fn god_class_rust_is_silent_for_an_enum_with_the_same_methods() {
        // TCC is 0 by construction for a type with no fields (deno's `TsServer` facade).
        let as_enum = god_source().replace(
            "pub struct G { a: u8, b: u8, c: u8, d: u8 }",
            "pub enum G { A }",
        );
        assert!(as_enum.contains("pub enum G"));
        assert!(
            run(
                "god-class",
                &as_enum
                    .replace("self.a +", "0 +")
                    .replace("self.b +", "0 +")
                    .replace("self.c +", "0 +")
                    .replace("self.d +", "0 +")
            )
            .is_empty()
        );
    }

    #[test]
    fn god_class_rust_is_silent_without_foreign_data() {
        // Only ATFD drops: the methods stay disjoint in `self` fields and keep their branches.
        let local = god_source().replace(" + o.a + o.b + o.c + o.d + o.e + o.f", "");
        assert!(run("god-class", &local).is_empty());
    }

    #[test]
    fn god_class_rust_is_silent_when_one_other_metric_is_below_its_bar() {
        let low_wmc = god_source().replace(&"if o.a > 0 {} ".repeat(12), "");
        let cohesive = god_source()
            .replace("self.b +", "self.a +")
            .replace("self.c +", "self.a +")
            .replace("self.d +", "self.a +");
        let few = god_source()
            .lines()
            .filter(|l| !l.contains("fn mc(") && !l.contains("fn md("))
            .collect::<Vec<_>>()
            .join("\n")
            .replace(&"if o.a > 0 {} ".repeat(12), &"if o.a > 0 {} ".repeat(30));
        for (metric, src) in [("WMC", low_wmc), ("TCC", cohesive), ("min_methods", few)] {
            assert!(run("god-class", &src).is_empty(), "{metric}");
        }
    }

    #[test]
    fn god_class_rust_ignores_associated_fns_and_trait_impl_methods() {
        let cohesive = god_source()
            .replace("self.b +", "self.a +")
            .replace("self.c +", "self.a +")
            .replace("self.d +", "self.a +");
        let extra: String = (0..8)
            .map(|i| format!("    pub fn x{i}(o: &Other) -> u8 {{ o.a }}\n"))
            .collect();
        let assoc = format!("{cohesive}impl G {{\n{extra}}}\n");
        assert!(run("god-class", &assoc).is_empty(), "associated fns");
        let traits: String = (0..8)
            .map(|i| format!("pub trait T{i} {{ fn t{i}(&self); }}\nimpl T{i} for G {{ fn t{i}(&self) {{}} }}\n"))
            .collect();
        let in_traits = format!("{cohesive}{traits}");
        assert!(run("god-class", &in_traits).is_empty(), "trait impls");
    }

    #[test]
    fn god_class_rust_does_not_count_accessor_calls_as_foreign_fields() {
        let calls = god_source().replace(
            " + o.a + o.b + o.c + o.d + o.e + o.f",
            " + o.a() + o.b() + o.c() + o.d() + o.e() + o.f()",
        );
        assert!(run("god-class", &calls).is_empty());
    }
}
