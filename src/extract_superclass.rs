//! Fowler's **Extract Superclass**: two types in one package with no hierarchy edge between
//! them whose methods touch largely the same fields. Each type's field set is the union of
//! its methods' accessed field *names* (field ids embed the owning type, so ids from two
//! types never match), compared by Jaccard (`crate::jaccard`).
//!
//! Same-package only. Rust is the opt-in `extract-superclass-rust`: a trait cannot hold
//! fields, so the Rust advice is a shared struct. Noise guards beyond the
//! stated threshold: at least [`MIN_SHARED_FIELDS`] shared field names, test/fixture files
//! and same-named build-tag variants skipped, and at most [`MAX_FINDINGS_PER_PACKAGE`]
//! findings per package, highest similarity first.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::arch_model::{ArchModel, PackageNode, SymbolKind, SymbolNode};
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::checkers::rust_errors::{FindingParts, MessageBuilder};
use crate::config::ArchitectureConfig;
use crate::hierarchy_checks::{is_ignorable_symbol, methods_of};
use crate::jaccard::jaccard;

const EXTRACT_SUPERCLASS_THRESHOLD: f64 = 0.5;
const MIN_SHARED_FIELDS: usize = 2;
const MAX_FINDINGS_PER_PACKAGE: usize = 3;
/// Methods with field-access data a type needs before it is compared. Same value as
/// `extract_class`'s clustering minimum, kept separate so retuning one doesn't move the other.
const MIN_METHODS_WITH_FIELD_ACCESS: usize = 4;

pub struct ExtractSuperclassChecker;
pub struct ExtractSuperclassRustChecker;

const RUST_NAME: &str = "extract-superclass-rust";

struct TypeFields<'a> {
    name: &'a str,
    id: &'a str,
    file: &'a std::path::Path,
    line: usize,
    fields: HashSet<&'a str>,
}

/// Method id -> field ids it accesses, built once per model.
type AccessIndex<'a> = HashMap<&'a str, Vec<&'a str>>;

impl ArchModelChecker for ExtractSuperclassChecker {
    fn name(&self) -> &str {
        "extract-superclass"
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        // Either direction, resolved or not: any declared relationship rules a pair out.
        let related: HashSet<(&str, &str)> = model
            .type_edges
            .iter()
            .flat_map(|e| {
                [
                    (e.from.as_str(), e.to.as_str()),
                    (e.to.as_str(), e.from.as_str()),
                ]
            })
            .collect();
        let accesses = access_index(model);
        model
            .packages
            .values()
            .flat_map(|pkg| {
                let types = type_fields(model, pkg, &accesses);
                similar_types(&types, &related)
                    .iter()
                    .map(|hit| render_finding(&pkg.path, hit))
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}

impl ArchModelChecker for ExtractSuperclassRustChecker {
    fn name(&self) -> &str {
        RUST_NAME
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let accesses = access_index(model);
        let mut messages = MessageBuilder::default();
        let mut findings = Vec::new();
        for pkg in model.packages.values() {
            let types = rust_type_fields(model, pkg, &accesses);
            for hit in similar_types(&types, &HashSet::new()) {
                findings.push(render_rust_finding(&mut messages, &hit));
            }
        }
        findings
    }
}

fn access_index(model: &ArchModel) -> AccessIndex<'_> {
    let mut accesses = AccessIndex::new();
    for a in &model.field_accesses {
        accesses
            .entry(a.from.as_str())
            .or_default()
            .push(a.to.as_str());
    }
    accesses
}

fn type_fields<'a>(
    model: &'a ArchModel,
    pkg: &'a PackageNode,
    accesses: &AccessIndex<'a>,
) -> Vec<TypeFields<'a>> {
    let mut out: Vec<TypeFields> = pkg
        .symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Type && !is_ignorable_symbol(model, s))
        .filter_map(|ty| {
            let methods = methods_of(model, pkg, &ty.name)
                .into_iter()
                .filter(|m| has_field_data(&m.file));
            fields_of_type(ty, methods, accesses)
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(b.name));
    out
}

/// Languages whose field accesses are recorded and that are not Rust (its own arm): Go plus
/// TS/JS/Java/Kotlin. Python has no field data, so it never reaches the comparison.
fn has_field_data(file: &std::path::Path) -> bool {
    crate::language_caps::path_has_field_accesses(file)
        && crate::model_arm::ModelArm::of_path(file) == crate::model_arm::ModelArm::NonRust
}

fn rust_type_fields<'a>(
    model: &'a ArchModel,
    pkg: &'a PackageNode,
    accesses: &AccessIndex<'a>,
) -> Vec<TypeFields<'a>> {
    let methods = crate::rust_cohesion::inherent_methods(model, pkg);
    let mut out: Vec<TypeFields> = pkg
        .symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::Type && s.file.extension().is_some_and(|e| e == "rs"))
        .filter(|s| !is_ignorable_symbol(model, s))
        .filter_map(|ty| {
            let mine = methods.get(ty.name.as_str())?;
            fields_of_type(ty, mine.iter().copied(), accesses)
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(b.name));
    out
}

/// `None` unless enough of `methods` touch fields for the field set to mean something.
fn fields_of_type<'a>(
    ty: &'a SymbolNode,
    methods: impl Iterator<Item = &'a SymbolNode>,
    accesses: &AccessIndex<'a>,
) -> Option<TypeFields<'a>> {
    let per_method: Vec<&Vec<&str>> = methods
        .filter_map(|m| accesses.get(m.id.as_str()))
        .collect();
    if per_method.len() < MIN_METHODS_WITH_FIELD_ACCESS {
        return None;
    }
    let fields = per_method
        .into_iter()
        .flatten()
        .map(|id| id.rsplit_once('.').map_or(*id, |(_, name)| name))
        .collect();
    Some(TypeFields {
        name: &ty.name,
        id: &ty.id,
        file: &ty.file,
        line: ty.line,
        fields,
    })
}

struct Hit<'t, 'a> {
    similarity: f64,
    a: &'t TypeFields<'a>,
    b: &'t TypeFields<'a>,
    shared: BTreeSet<&'a str>,
}

/// The package's most similar unrelated type pairs, best first.
fn similar_types<'t, 'a>(
    types: &'t [TypeFields<'a>],
    related: &HashSet<(&str, &str)>,
) -> Vec<Hit<'t, 'a>> {
    let mut hits = Vec::new();
    for (i, a) in types.iter().enumerate() {
        for b in &types[i + 1..] {
            // Same name in one package = build-tag variants of one type, not two types.
            if a.name == b.name || related.contains(&(a.id, b.id)) {
                continue;
            }
            // Jaccard <= min/max sizes: skip the intersection when it can't reach the bar.
            let (lo, hi) = (
                a.fields.len().min(b.fields.len()),
                a.fields.len().max(b.fields.len()),
            );
            if (lo as f64) / (hi as f64) < EXTRACT_SUPERCLASS_THRESHOLD {
                continue;
            }
            let shared: BTreeSet<&str> = a.fields.intersection(&b.fields).copied().collect();
            if shared.len() < MIN_SHARED_FIELDS {
                continue;
            }
            let similarity = jaccard(&a.fields, &b.fields);
            if similarity >= EXTRACT_SUPERCLASS_THRESHOLD {
                hits.push(Hit {
                    similarity,
                    a,
                    b,
                    shared,
                });
            }
        }
    }
    hits.sort_by(|x, y| {
        y.similarity
            .total_cmp(&x.similarity)
            .then_with(|| (x.a.name, x.b.name).cmp(&(y.a.name, y.b.name)))
    });
    hits.truncate(MAX_FINDINGS_PER_PACKAGE);
    hits
}

fn render_rust_finding(messages: &mut MessageBuilder, hit: &Hit) -> ArchFinding {
    let Hit {
        similarity,
        a,
        b,
        shared,
    } = hit;
    ArchFinding {
        related_files: Vec::new(),
        file: Some(a.file.to_path_buf()),
        line: Some(a.line),
        message: messages.build(&FindingParts {
            check: RUST_NAME,
            symbol: a.name,
            line: a.line,
            problem: &format!(
                "shares {:.0}% of its accessed fields with `{}` ({})",
                similarity * 100.0,
                b.name,
                shared.iter().copied().collect::<Vec<_>>().join(", ")
            ),
            fix: "move the shared fields into a struct both types embed",
        }),
        severity_override: None,
        operation: None,
    }
}

fn render_finding(pkg_path: &str, hit: &Hit) -> ArchFinding {
    let Hit {
        similarity,
        a,
        b,
        shared,
    } = hit;
    ArchFinding {
        related_files: Vec::new(),
        file: Some(a.file.to_path_buf()),
        line: Some(a.line),
        message: format!(
            "[extract-superclass] {pkg_path}::{} and {pkg_path}::{} share {:.0}% of their \
             accessed fields ({}) with no hierarchy relationship — consider extracting a \
             common superclass (Fowler, Extract Superclass)",
            a.name,
            b.name,
            similarity * 100.0,
            shared.iter().copied().collect::<Vec<_>>().join(", ")
        ),
        severity_override: None,
        operation: None,
    }
}

#[cfg(test)]
mod rust_tests {
    use super::*;

    fn run_rust(src: &str) -> Vec<ArchFinding> {
        let files = [
            ("Cargo.toml", "[package]\nname = \"app\"\n"),
            ("src/lib.rs", src),
        ];
        let repo = crate::test_support::TempRepo::new("extract-superclass-rust", &files);
        repo.run_registry_entry(RUST_NAME, &ArchitectureConfig::default())
            .expect("runs")
    }

    /// `struct name` with one `head` method per entry of `uses`, reading that field.
    fn rust_type(name: &str, head: &str, uses: &[&str]) -> String {
        let methods: String = uses
            .iter()
            .enumerate()
            .map(|(i, f)| format!("    fn m{i}(&self) -> u8 {{ self.{f} }}\n"))
            .collect();
        format!("struct {name} {{ x: u8, y: u8, z: u8, w: u8 }}\n{head} {name} {{\n{methods}}}\n")
    }

    #[test]
    fn extract_superclass_rust_sees_private_types_and_stays_silent_on_near_misses() {
        let pair = |a: &[&str], b: &[&str]| {
            run_rust(&format!(
                "{}{}",
                rust_type("A", "impl", a),
                rust_type("B", "impl", b)
            ))
        };
        let xy = ["x", "y", "x", "y"];
        assert_eq!(pair(&xy, &xy).len(), 1, "control");
        assert!(
            pair(&xy, &["z", "w", "z", "w"]).is_empty(),
            "disjoint fields"
        );
        assert!(pair(&["x"; 4], &["x"; 4]).is_empty(), "one shared field");
        assert!(pair(&xy[..3], &xy[..3]).is_empty(), "three methods");
        let traits = |name: &str| {
            let decl: String = (0..4).map(|i| format!("fn m{i}(&self) -> u8; ")).collect();
            format!(
                "trait T{name} {{ {decl}}}\n{}",
                rust_type(name, &format!("impl T{name} for"), &xy)
            )
        };
        let in_traits = run_rust(&format!("{}{}", traits("A"), traits("B")));
        assert!(in_traits.is_empty(), "trait-impl methods: {in_traits:?}");
    }

    #[test]
    fn extract_superclass_rust_fires_only_under_its_own_name() {
        let ty = |name: &str| {
            format!(
                "pub struct {name} {{ x: u8, y: u8 }}\nimpl {name} {{\n    pub fn a(&self) -> u8 {{ self.x }}\n    pub fn b(&self) -> u8 {{ self.y }}\n    pub fn c(&self) -> u8 {{ self.x }}\n    pub fn d(&self) -> u8 {{ self.y }}\n}}\n"
            )
        };
        let src = format!("{}{}", ty("A"), ty("B"));
        let repo = crate::test_support::TempRepo::new(
            "extract-superclass-rust",
            &[
                ("Cargo.toml", "[package]\nname = \"app\"\n"),
                ("src/lib.rs", &src),
            ],
        );
        let config = ArchitectureConfig::default();
        let found = repo.run_registry_entry(RUST_NAME, &config).expect("runs");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0]
                .message
                .starts_with("extract-superclass-rust: A (line 1)")
        );
        let default = repo
            .run_registry_entry("extract-superclass", &config)
            .expect("runs");
        assert!(default.is_empty(), "{default:?}");
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod field_language_tests {
    use super::*;

    fn run(files: &[(&str, &str)]) -> Vec<ArchFinding> {
        let repo = crate::test_support::TempRepo::new("extract-superclass-lang", files);
        repo.run_registry_entry("extract-superclass", &ArchitectureConfig::default())
            .expect("runs")
    }

    /// Source of class `name` in `lang` with `n` methods that each read the fields in `uses[i]`.
    fn class(lang: &str, name: &str, uses: &[&[&str]]) -> String {
        let methods: String = uses
            .iter()
            .enumerate()
            .map(|(i, fs)| {
                let sum = |f: &str| match lang {
                    "ts" | "js" => format!("this.{f}"),
                    _ => f.to_string(),
                };
                let expr = fs.iter().map(|f| sum(f)).collect::<Vec<_>>().join(" + ");
                match lang {
                    "ts" => format!("  m{i}(): number {{ return {expr}; }}\n"),
                    "js" => format!("  m{i}() {{ return {expr}; }}\n"),
                    "java" => format!("  public int m{i}() {{ return {expr}; }}\n"),
                    _ => format!("  fun m{i}(): Int {{ return {expr} }}\n"),
                }
            })
            .collect();
        match lang {
            "ts" => format!("class {name} {{\n  x = 0; y = 0; z = 0;\n{methods}}}\n"),
            "js" => format!("class {name} {{\n  x = 0; y = 0; z = 0;\n{methods}}}\n"),
            "java" => format!("public class {name} {{\n  int x; int y; int z;\n{methods}}}\n"),
            _ => format!("class {name} {{\n  var x = 0\n  var y = 0\n  var z = 0\n{methods}}}\n"),
        }
    }

    const XY: [&[&str]; 4] = [&["x", "y"], &["x"], &["y"], &["x", "y"]];

    fn pair(lang: &str, a: &[&[&str]], b: &[&[&str]]) -> Vec<ArchFinding> {
        let src = format!("{}{}", class(lang, "A", a), class(lang, "B", b));
        let pkg = match lang {
            "java" => format!("package p;\n{src}"),
            "kt" => format!("package p\n{src}"),
            _ => src,
        };
        run(&[(&format!("a.{lang}"), &pkg)])
    }

    #[test]
    fn extract_superclass_should_Fire_When_SameFilePeersShareFieldsInEachFieldLanguage() {
        for lang in ["java", "kt"] {
            let found = pair(lang, &XY, &XY);
            assert_eq!(found.len(), 1, "{lang}: {found:?}");
            assert!(
                found[0].message.contains("share 100%") && found[0].message.contains("x, y"),
                "{lang}: {found:?}"
            );
        }
    }

    #[test]
    fn extract_superclass_should_StaySilent_When_TsJsPeersShareEveryField() {
        // The model prunes TS/JS class methods, so even a full overlap cannot reach the engine.
        for lang in ["ts", "js"] {
            let found = pair(lang, &XY, &XY);
            assert!(found.is_empty(), "{lang}: {found:?}");
        }
    }

    #[test]
    fn extract_superclass_should_StaySilent_When_FieldsDisjointOrTooFewMethods() {
        for lang in ["ts", "js", "java", "kt"] {
            let zw: [&[&str]; 4] = [&["z"]; 4];
            assert!(pair(lang, &XY, &zw).is_empty(), "{lang}: disjoint");
            assert!(
                pair(lang, &XY[..3], &XY[..3]).is_empty(),
                "{lang}: 3 methods"
            );
        }
    }

    #[test]
    fn extract_superclass_should_StaySilentByDefault_When_OnlyAFieldLanguageExists() {
        use crate::config::{Check, default_checks};
        let default = default_checks()
            .into_iter()
            .find(|c| c.name == "extract-superclass")
            .expect("default entry");
        let passed = |check: &Check, file: &str, src: &str| {
            let repo =
                crate::test_support::TempRepo::new("extract-superclass-scope", &[(file, src)]);
            crate::check::run_architecture_check(
                check,
                repo.root(),
                repo.files(),
                &ArchitectureConfig::default(),
            )
            .unwrap()
            .passed
        };
        for lang in ["java", "kt"] {
            let src = format!(
                "package p\n{}{}",
                class(lang, "A", &XY),
                class(lang, "B", &XY)
            );
            let src = if lang == "java" {
                src.replacen("package p", "package p;", 1)
            } else {
                src
            };
            let file = format!("a.{lang}");
            assert!(passed(&default, &file, &src), "{lang} fired by default");
            let unscoped = Check {
                scope: vec![],
                ..default.clone()
            };
            assert!(
                !passed(&unscoped, &file, &src),
                "{lang} must fire once unscoped"
            );
        }
    }

    #[test]
    fn extract_superclass_should_StaySilent_When_PeersAlreadyRelated() {
        let src = format!(
            "{}{}",
            class("ts", "A", &XY),
            class("ts", "B", &XY).replace("class B", "class B extends A")
        );
        assert!(run(&[("a.ts", &src)]).is_empty());
    }

    #[test]
    fn has_field_data_should_ExcludePythonAndRust_When_PathTested() {
        for (p, want) in [
            ("a.go", true),
            ("a.ts", true),
            ("a.tsx", true),
            ("a.js", true),
            ("a.java", true),
            ("a.kt", true),
            ("a.py", false),
            ("a.rs", false),
            ("a.sh", false),
            ("Makefile", false),
        ] {
            assert_eq!(has_field_data(std::path::Path::new(p)), want, "{p}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::{AccessKind, FieldAccessEdge, SymbolNode};
    use crate::hierarchy_checks::fixtures::{edge, model, model_pkgs, sym};
    use std::path::PathBuf;

    fn run(m: &ArchModel) -> Vec<ArchFinding> {
        ExtractSuperclassChecker.check(m, &ArchitectureConfig::default())
    }

    /// Type `name` in `pkg` with one method per entry of `per_method`, touching those fields.
    fn add_type(
        syms: &mut Vec<SymbolNode>,
        acc: &mut Vec<FieldAccessEdge>,
        pkg: &str,
        name: &str,
        per_method: &[&[&str]],
    ) {
        syms.push(sym(pkg, name, SymbolKind::Type, None));
        for (i, fields) in per_method.iter().enumerate() {
            let m = sym(pkg, &format!("M{i}"), SymbolKind::Method, Some(name));
            for f in *fields {
                acc.push(FieldAccessEdge {
                    from: m.id.clone(),
                    to: format!("{pkg}::{name}.{f}"),
                    access: AccessKind::Read,
                    file: PathBuf::from("/repo/pkg/a.go"),
                    line: 1,
                });
            }
            syms.push(m);
        }
    }

    fn uniform(fields: &[&'static str], methods: usize) -> Vec<&'static [&'static str]> {
        let leaked: &'static [&'static str] = Box::leak(fields.to_vec().into_boxed_slice());
        vec![leaked; methods]
    }

    fn two_types(
        a_fields: &[&'static str],
        b_fields: &[&'static str],
        methods: usize,
    ) -> ArchModel {
        let (mut syms, mut acc) = (vec![], vec![]);
        add_type(&mut syms, &mut acc, "pkg", "A", &uniform(a_fields, methods));
        add_type(&mut syms, &mut acc, "pkg", "B", &uniform(b_fields, methods));
        let mut m = model(syms, vec![]);
        m.field_accesses = acc;
        m
    }

    #[test]
    fn empty_model_yields_nothing() {
        assert!(run(&model(vec![], vec![])).is_empty());
    }

    #[test]
    fn flags_unrelated_types_with_identical_field_use() {
        let found = run(&two_types(&["id", "name"], &["id", "name"], 4));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0]
                .message
                .contains("pkg::A and pkg::B share 100% of their accessed fields (id, name)"),
            "{}",
            found[0].message
        );
        assert!(found[0].message.contains("(Fowler, Extract Superclass)"));
        assert_eq!(found[0].line, Some(1));
    }

    #[test]
    fn ignores_types_with_disjoint_fields() {
        assert!(run(&two_types(&["a", "b"], &["c", "d"], 4)).is_empty());
    }

    #[test]
    fn boundary_jaccard_exactly_half_fires_below_does_not() {
        assert_eq!(
            run(&two_types(&["id", "name"], &["id", "name", "x", "y"], 4)).len(),
            1
        );
        assert!(
            run(&two_types(
                &["id", "name"],
                &["id", "name", "x", "y", "z"],
                4
            ))
            .is_empty()
        );
    }

    #[test]
    fn boundary_method_count_below_minimum_is_skipped() {
        let below = MIN_METHODS_WITH_FIELD_ACCESS - 1;
        assert!(run(&two_types(&["id", "name"], &["id", "name"], below)).is_empty());
    }

    #[test]
    fn single_shared_field_is_not_enough() {
        assert!(run(&two_types(&["id"], &["id"], 4)).is_empty());
    }

    #[test]
    fn field_set_is_the_union_across_a_types_methods() {
        let (mut syms, mut acc) = (vec![], vec![]);
        let split: &[&[&str]] = &[&["id"], &["name"], &["id"], &["name"]];
        add_type(&mut syms, &mut acc, "pkg", "A", split);
        add_type(
            &mut syms,
            &mut acc,
            "pkg",
            "B",
            &uniform(&["id", "name"], 4),
        );
        let mut m = model(syms, vec![]);
        m.field_accesses = acc;
        assert_eq!(run(&m).len(), 1);
    }

    #[test]
    fn ignores_pairs_with_an_existing_edge_in_either_direction_resolved_or_not() {
        for (from, to, resolved) in [
            ("pkg::A", "pkg::B", true),
            ("pkg::B", "pkg::A", true),
            ("pkg::A", "pkg::B", false),
            ("pkg::B", "pkg::A", false),
        ] {
            let mut m = two_types(&["id", "name"], &["id", "name"], 4);
            m.type_edges = vec![edge(from, to, resolved)];
            assert!(run(&m).is_empty(), "{from}->{to} resolved={resolved}");
        }
    }

    #[test]
    fn unrelated_unresolved_edges_do_not_suppress() {
        let mut m = two_types(&["id", "name"], &["id", "name"], 4);
        m.type_edges = vec![edge("pkg::A", "external.Base", false)];
        assert_eq!(run(&m).len(), 1);
    }

    #[test]
    fn ignores_same_named_types_from_build_tag_variants() {
        let (mut syms, mut acc) = (vec![], vec![]);
        add_type(
            &mut syms,
            &mut acc,
            "pkg",
            "A",
            &uniform(&["id", "name"], 4),
        );
        let twin: Vec<SymbolNode> = syms.clone();
        syms.extend(twin);
        let mut m = model(syms, vec![]);
        m.field_accesses = acc;
        assert!(run(&m).is_empty());
    }

    #[test]
    fn ignores_types_declared_in_test_files_and_test_only_methods() {
        let mut m = two_types(&["id", "name"], &["id", "name"], 4);
        for s in &mut m.packages.get_mut("pkg").unwrap().symbols {
            s.file = PathBuf::from("/repo/pkg/a_test.go");
        }
        assert!(run(&m).is_empty());
        // Methods living in a test file contribute nothing, so A falls below the minimum.
        let mut m = two_types(&["id", "name"], &["id", "name"], 4);
        for s in &mut m.packages.get_mut("pkg").unwrap().symbols {
            if s.parent.as_deref() == Some("A") {
                s.file = PathBuf::from("/repo/pkg/a_test.go");
            }
        }
        assert!(run(&m).is_empty());
    }

    #[test]
    fn cap_keeps_the_highest_similarity_pairs_in_order_per_package() {
        let build = |pkg: &str, syms: &mut Vec<SymbolNode>, acc: &mut Vec<FieldAccessEdge>| {
            add_type(syms, acc, pkg, "A", &uniform(&["id", "name"], 4));
            add_type(syms, acc, pkg, "B", &uniform(&["id", "name"], 4));
            add_type(syms, acc, pkg, "C", &uniform(&["id", "name", "x"], 4));
            add_type(syms, acc, pkg, "D", &uniform(&["id", "name", "x", "y"], 4));
        };
        let (mut p1, mut p2, mut acc) = (vec![], vec![], vec![]);
        build("p1", &mut p1, &mut acc);
        build("p2", &mut p2, &mut acc);
        let mut m = model_pkgs(vec![("p1", p1), ("p2", p2)], vec![]);
        m.field_accesses = acc;
        let found = run(&m);
        assert_eq!(found.len(), 2 * MAX_FINDINGS_PER_PACKAGE);
        let first_pkg: Vec<&str> = found[..3].iter().map(|f| f.message.as_str()).collect();
        assert!(
            first_pkg[0].contains("p1::A and p1::B share 100%"),
            "{}",
            first_pkg[0]
        );
        assert!(
            first_pkg[1].contains("p1::C and p1::D share 75%"),
            "{}",
            first_pkg[1]
        );
        assert!(
            first_pkg[2].contains("p1::A and p1::C share 67%"),
            "{}",
            first_pkg[2]
        );
        assert!(found[3].message.contains("p2::A and p2::B share 100%"));
    }
}
