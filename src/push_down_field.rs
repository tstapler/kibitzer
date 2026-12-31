//! Fowler's **Push Down Field**: a supertype field accessed only from methods of exactly
//! one direct subtype (or its descendants) belongs on that subtype. Needs
//! `ArchModel::struct_field_names` and `field_accesses`, both Go-only today, so other
//! languages never fire. Any access from the supertype's own methods or from outside the
//! hierarchy blocks the finding (moving the field down would break that code).
//! No access evidence at all is skipped. The supertype needs ≥2 direct subtypes.
//!
//! Accesses are only recorded through a method's own receiver. Any package can read an
//! exported field through a plain variable, so only unexported fields are considered; that
//! rule removes out-of-package exposure only. Every function in the same package can still
//! read `x.field` unseen, so in-package non-receiver reads remain a known false-positive
//! source (see `docs/push-down-field-false-positives.md`). A Go subtype in a different
//! package than the embedded supertype is ignored.

use std::collections::{BTreeSet, HashSet};

use crate::arch_model::ArchModel;
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::config::ArchitectureConfig;
use crate::hierarchy_checks::{
    go_subtype_is_foreign, is_ignorable_file, is_ignorable_symbol, owner_type_id, resolved_extends,
    subtree, subtypes_by_super, type_index,
};

pub struct PushDownFieldChecker;

impl ArchModelChecker for PushDownFieldChecker {
    fn name(&self) -> &str {
        "push-down-field"
    }

    /// Subtypes (and their accessor methods) are frequently unexported.
    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let types = type_index(model);
        let pairs = resolved_extends(model, &types);
        let children = subtypes_by_super(&pairs);

        let mut accesses_by_field: std::collections::HashMap<
            &str,
            Vec<&crate::arch_model::FieldAccessEdge>,
        > = std::collections::HashMap::new();
        for a in model
            .field_accesses
            .iter()
            .chain(&model.promoted_field_accesses)
            .filter(|a| !is_ignorable_file(model, &a.file))
        {
            accesses_by_field.entry(a.to.as_str()).or_default().push(a);
        }

        let mut findings = Vec::new();
        for (&sup_id, subs) in &children {
            let (sup_pkg, sup) = types[sup_id];
            let subs: Vec<&str> = subs
                .iter()
                .copied()
                .filter(|s| {
                    let (spkg, st) = types[s];
                    !go_subtype_is_foreign(spkg, st, sup_pkg)
                })
                .collect();
            let Some(fields) = model.struct_field_names.get(sup_id) else {
                continue;
            };
            if subs.len() < 2 || is_ignorable_symbol(model, sup) {
                continue;
            }
            let subtrees: Vec<HashSet<&str>> = subs.iter().map(|s| subtree(s, &children)).collect();

            for field in fields.iter().filter(|f| !is_exported_name(f)) {
                let to = format!("{sup_id}.{field}");
                let mut owning = BTreeSet::new();
                let mut evidence = false;
                let mut blocked = false;
                for a in accesses_by_field.get(to.as_str()).into_iter().flatten() {
                    let owner = owner_type_id(&a.from);
                    // The supertype's own methods use the field, so moving it down breaks them.
                    if owner == Some(sup_id) {
                        blocked = true;
                        break;
                    }
                    match owner.and_then(|o| subtrees.iter().position(|t| t.contains(o))) {
                        Some(i) => {
                            evidence = true;
                            owning.insert(i);
                        }
                        None => {
                            blocked = true;
                            break;
                        }
                    }
                }
                if blocked || !evidence || owning.len() != 1 {
                    continue;
                }
                let only = subs[*owning.iter().next().expect("len checked")];
                findings.push(ArchFinding {
                    related_files: Vec::new(),
                    file: Some(sup.file.clone()),
                    line: Some(sup.line),
                    message: format!(
                        "[push-down-field] field '{field}' of {sup_id} is only accessed from \
                         methods of {only} (no access from other subtypes or outside the \
                         hierarchy) — consider moving it down (Fowler, Push Down Field)"
                    ),
                    severity_override: None,
                    operation: None,
                });
            }
        }
        findings.sort_by(|a, b| (&a.file, a.line, &a.message).cmp(&(&b.file, b.line, &b.message)));
        findings
    }
}

/// Go export rule: an upper-case first letter.
fn is_exported_name(name: &str) -> bool {
    name.chars().next().is_some_and(char::is_uppercase)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::{AccessKind, FieldAccessEdge, SymbolKind};
    use crate::hierarchy_checks::fixtures::{edge, model, sym};
    use std::path::PathBuf;

    fn access(from: &str, field: &str) -> FieldAccessEdge {
        FieldAccessEdge {
            from: from.into(),
            to: format!("pkg::Base.{field}"),
            access: AccessKind::Read,
            file: PathBuf::from("/repo/pkg/a.go"),
            line: 5,
        }
    }

    fn hierarchy() -> ArchModel {
        let mut m = model(
            vec![
                sym("pkg", "Base", SymbolKind::Type, None),
                sym("pkg", "A", SymbolKind::Type, None),
                sym("pkg", "B", SymbolKind::Type, None),
            ],
            vec![
                edge("pkg::A", "pkg::Base", true),
                edge("pkg::B", "pkg::Base", true),
            ],
        );
        m.struct_field_names
            .insert("pkg::Base".into(), BTreeSet::from(["n".to_string()]));
        m
    }

    fn run(m: &ArchModel) -> Vec<ArchFinding> {
        PushDownFieldChecker.check(m, &ArchitectureConfig::default())
    }

    #[test]
    fn fires_when_only_one_subtype_accesses_it() {
        let mut m = hierarchy();
        m.field_accesses = vec![access("pkg::A.Run", "n")];
        let f = run(&m);
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].message.contains("'n'") && f[0].message.contains("pkg::A"));
    }

    #[test]
    fn silent_when_the_supertypes_own_methods_use_it() {
        let mut m = hierarchy();
        m.field_accesses = vec![access("pkg::A.Run", "n"), access("pkg::Base.Init", "n")];
        assert!(run(&m).is_empty());
    }

    #[test]
    fn promoted_accesses_count_as_evidence() {
        let mut m = hierarchy();
        m.promoted_field_accesses = vec![access("pkg::A.Run", "n")];
        assert_eq!(run(&m).len(), 1);
    }

    #[test]
    fn silent_without_access_evidence() {
        let mut m = hierarchy();
        assert!(run(&m).is_empty());
        m.field_accesses = vec![access("pkg::Base.Init", "n")];
        assert!(run(&m).is_empty());
    }

    #[test]
    fn silent_when_two_subtypes_or_outsiders_access_it() {
        let mut m = hierarchy();
        m.field_accesses = vec![access("pkg::A.Run", "n"), access("pkg::B.Run", "n")];
        assert!(run(&m).is_empty());
        m.field_accesses = vec![access("pkg::A.Run", "n"), access("pkg::Other.Run", "n")];
        assert!(run(&m).is_empty());
        m.field_accesses = vec![access("pkg::A.Run", "n"), access("pkg::free", "n")];
        assert!(run(&m).is_empty());
    }

    #[test]
    fn silent_for_unresolved_edges_and_ignorable_files() {
        let mut m = hierarchy();
        m.field_accesses = vec![access("pkg::A.Run", "n")];
        for e in &mut m.type_edges {
            e.resolved = false;
        }
        assert!(run(&m).is_empty());

        let mut m = hierarchy();
        m.field_accesses = vec![access("pkg::A.Run", "n")];
        m.packages.get_mut("pkg").unwrap().symbols[0].file =
            PathBuf::from("/repo/pkg/fixtures/a.go");
        assert!(run(&m).is_empty());
    }

    #[test]
    fn accesses_from_ignorable_files_are_not_evidence() {
        for file in ["/repo/pkg/testdata/a.go", "/repo/pkg/foo_test.go"] {
            let in_file = |from: &str| FieldAccessEdge {
                file: PathBuf::from(file),
                ..access(from, "n")
            };
            let mut m = hierarchy();
            m.field_accesses = vec![in_file("pkg::A.Run")];
            assert!(run(&m).is_empty(), "sole access in {file} is no evidence");

            // B's access lives in an ignorable file, so only A's normal access counts.
            m.field_accesses = vec![access("pkg::A.Run", "n"), in_file("pkg::B.Run")];
            assert_eq!(run(&m).len(), 1, "control: ignorable {file} access dropped");
        }
    }
}

#[cfg(test)]
mod guard_tests {
    use super::*;
    use crate::arch_model::{AccessKind, FieldAccessEdge, SymbolKind};
    use crate::hierarchy_checks::fixtures::{edge, model_pkgs, sym};
    use std::path::PathBuf;

    fn build(field: &str, sub_pkg: &str) -> ArchModel {
        let base = sym("pkg", "Base", SymbolKind::Type, None);
        let subs = vec![
            sym(sub_pkg, "A", SymbolKind::Type, None),
            sym(sub_pkg, "B", SymbolKind::Type, None),
        ];
        let pkgs = if sub_pkg == "pkg" {
            vec![("pkg", [vec![base], subs].concat())]
        } else {
            vec![("pkg", vec![base]), (sub_pkg, subs)]
        };
        let mut m = model_pkgs(
            pkgs,
            vec![
                edge(&format!("{sub_pkg}::A"), "pkg::Base", true),
                edge(&format!("{sub_pkg}::B"), "pkg::Base", true),
            ],
        );
        m.struct_field_names
            .insert("pkg::Base".into(), BTreeSet::from([field.to_string()]));
        m.field_accesses = vec![FieldAccessEdge {
            from: format!("{sub_pkg}::A.Run"),
            to: format!("pkg::Base.{field}"),
            access: AccessKind::Read,
            file: PathBuf::from("/repo/pkg/a.go"),
            line: 1,
        }];
        m
    }

    fn run(m: &ArchModel) -> usize {
        PushDownFieldChecker
            .check(m, &ArchitectureConfig::default())
            .len()
    }

    #[test]
    fn unexported_same_package_fires_but_exported_or_foreign_package_does_not() {
        assert_eq!(run(&build("n", "pkg")), 1);
        assert_eq!(
            run(&build("N", "pkg")),
            0,
            "exported: other accessors are unobservable"
        );
        assert_eq!(
            run(&build("n", "other")),
            0,
            "subtype in a different Go package"
        );
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod field_language_tests {
    use super::*;

    fn run(file: &str, src: &str) -> Vec<ArchFinding> {
        let repo = crate::test_support::TempRepo::new("push-down-field-lang", &[(file, src)]);
        repo.run_registry_entry("push-down-field", &ArchitectureConfig::default())
            .expect("runs")
    }

    /// Hierarchy `Base` -> `A`, `B` where the bodies are the types' member sources.
    fn sample(lang: &str, a_body: &str, b_body: &str, base_body: &str) -> (String, String) {
        let (file, text) = match lang {
            "ts" => (
                "a.ts",
                format!(
                    "class Base {{ protected secret = 1;{base_body} }}\nclass A extends Base {{ {a_body} }}\nclass B extends Base {{ {b_body} }}\n"
                ),
            ),
            "js" => (
                "a.js",
                format!(
                    "class Base {{ secret = 1;{base_body} }}\nclass A extends Base {{ {a_body} }}\nclass B extends Base {{ {b_body} }}\n"
                ),
            ),
            "java" => (
                "a.java",
                format!(
                    "package p;\nclass Base {{ protected int secret = 1;{base_body} }}\nclass A extends Base {{ {a_body} }}\nclass B extends Base {{ {b_body} }}\n"
                ),
            ),
            _ => (
                "a.kt",
                format!(
                    "package p\nopen class Base {{\n    protected var secret = 1\n    {base_body}\n}}\nclass A : Base() {{\n    {a_body}\n}}\nclass B : Base() {{\n    {b_body}\n}}\n"
                ),
            ),
        };
        (file.to_string(), text)
    }

    fn read(lang: &str, field: &str) -> String {
        match lang {
            "ts" | "js" => format!("get() {{ return this.{field}; }}"),
            "java" => format!("int get() {{ return this.{field}; }}"),
            _ => format!("fun get(): Int {{ return this.{field} }}"),
        }
    }

    fn other(lang: &str) -> String {
        match lang {
            "ts" | "js" => "other() { return 2; }".to_string(),
            "java" => "int other() { return 2; }".to_string(),
            _ => "fun other(): Int { return 2 }".to_string(),
        }
    }

    const LANGS: [&str; 4] = ["ts", "js", "java", "kt"];

    #[test]
    fn push_down_field_should_Fire_When_OnlyOneSubtypeReadsTheField() {
        for lang in LANGS {
            let (file, src) = sample(lang, &read(lang, "secret"), &other(lang), "");
            let f = run(&file, &src);
            assert_eq!(f.len(), 1, "{lang}: {f:?}");
            assert!(f[0].message.contains("field 'secret'"), "{lang}: {f:?}");
        }
    }

    #[test]
    fn push_down_field_should_StaySilent_When_BothSubtypesOrTheSupertypeUseTheField() {
        for lang in LANGS {
            let r = read(lang, "secret");
            let (file, src) = sample(lang, &r, &r.replace("get", "get2"), "");
            assert!(run(&file, &src).is_empty(), "{lang}: both subtypes");
            let (file, src) = sample(lang, &r, &other(lang), &r.replace("get", "base"));
            assert!(run(&file, &src).is_empty(), "{lang}: supertype method");
            let (file, src) = sample(lang, &other(lang), &other(lang), "");
            assert!(run(&file, &src).is_empty(), "{lang}: no access evidence");
        }
    }
}
