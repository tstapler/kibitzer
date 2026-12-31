//! Fowler's **Pull Up Field**: ≥2 direct sibling subtypes declare a field with the same
//! name AND the same type text, and the supertype doesn't already declare that field.
//! Reads `ArchModel::struct_field_types` (Go structs only today, so other languages never
//! fire). Name-only matches never fire, and more than half of the supertype's direct
//! subtypes must declare the field (a minority means a shared mixin, not a missing field).

use std::collections::BTreeMap;

use crate::arch_model::ArchModel;
use crate::architecture_checks::{ArchFinding, ArchModelChecker};
use crate::config::ArchitectureConfig;
use crate::hierarchy_checks::{
    go_subtype_is_foreign, is_ignorable_symbol, methods_of, resolved_extends, subtypes_by_super,
    type_index,
};

pub struct PullUpFieldChecker;

impl ArchModelChecker for PullUpFieldChecker {
    fn name(&self) -> &str {
        "pull-up-field"
    }

    fn needs_private_symbols(&self) -> bool {
        true
    }

    fn check(&self, model: &ArchModel, _config: &ArchitectureConfig) -> Vec<ArchFinding> {
        let types = type_index(model);
        let pairs = resolved_extends(model, &types);
        let children = subtypes_by_super(&pairs);
        let mut findings = Vec::new();

        for (&sup_id, subs) in &children {
            let (sup_pkg, sup) = types[sup_id];
            let sup_fields = model.struct_field_names.get(sup_id);
            // An empty marker type (`type ExtraConfig struct{}`) is an extension hook, not a
            // supertype with a role to pull state into.
            if sup_fields.is_none_or(|f| f.is_empty())
                && methods_of(model, sup_pkg, &sup.name).is_empty()
            {
                continue;
            }
            let mut groups: BTreeMap<(&str, &str), Vec<&str>> = BTreeMap::new();
            for &sub_id in subs {
                let (spkg, st) = types[sub_id];
                if st.name == sup.name
                    || is_ignorable_symbol(model, st)
                    || go_subtype_is_foreign(spkg, st, sup_pkg)
                {
                    continue;
                }
                for (field, ty) in model.struct_field_types.get(sub_id).into_iter().flatten() {
                    if !ty.is_empty() {
                        groups.entry((field, ty)).or_default().push(sub_id);
                    }
                }
            }
            // One finding per sibling set: two mirror types sharing 40 fields is one design
            // question, not 40.
            let mut by_owners: BTreeMap<Vec<&str>, Vec<(&str, &str)>> = BTreeMap::new();
            for ((field, ty), owners) in groups {
                // A field only a minority of subtypes declare points at a mixin supertype
                // (`TypeMeta`, a metrics base) rather than a missing common field.
                if owners.len() < 2
                    || owners.len() * 2 <= subs.len()
                    || sup_fields.is_some_and(|f| f.contains(field))
                {
                    continue;
                }
                let mut names: Vec<&str> =
                    owners.iter().map(|o| types[o].1.name.as_str()).collect();
                names.sort_unstable();
                names.dedup();
                if names.len() != owners.len() {
                    continue; // same-named copies of one type, not siblings
                }
                by_owners.entry(owners).or_default().push((field, ty));
            }
            for (owners, fields) in by_owners {
                let (_, first) = types[owners[0]];
                const SHOWN: usize = 5;
                let listed: Vec<String> = fields
                    .iter()
                    .take(SHOWN)
                    .map(|(f, t)| format!("'{f}' ({t})"))
                    .collect();
                let more = fields.len().saturating_sub(SHOWN);
                findings.push(ArchFinding {
                    related_files: Vec::new(),
                    file: Some(first.file.clone()),
                    line: Some(first.line),
                    message: format!(
                        "[pull-up-field] {} field(s) declared in each of the sibling subtypes {} \
                         of {sup_id}: {}{} — consider pulling them up (Fowler, Pull Up Field)",
                        fields.len(),
                        owners.join(", "),
                        listed.join(", "),
                        if more > 0 {
                            format!(", and {more} more")
                        } else {
                            String::new()
                        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arch_model::SymbolKind;
    use crate::hierarchy_checks::fixtures::{edge, model, sym};
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    fn build(a: &[(&str, &str)], b: &[(&str, &str)], base: &[&str]) -> ArchModel {
        let mut m = model(
            vec![
                sym("pkg", "Base", SymbolKind::Type, None),
                sym("pkg", "A", SymbolKind::Type, None),
                sym("pkg", "B", SymbolKind::Type, None),
                // A supertype needs a role (a method) to not be an empty marker type.
                sym("pkg", "Run", SymbolKind::Method, Some("Base")),
            ],
            vec![
                edge("pkg::A", "pkg::Base", true),
                edge("pkg::B", "pkg::Base", true),
            ],
        );
        for (id, fields) in [("pkg::A", a), ("pkg::B", b)] {
            m.struct_field_types.insert(
                id.into(),
                fields
                    .iter()
                    .map(|(n, t)| (n.to_string(), t.to_string()))
                    .collect(),
            );
        }
        m.struct_field_names.insert(
            "pkg::Base".into(),
            base.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>(),
        );
        m
    }

    fn run(m: &ArchModel) -> Vec<ArchFinding> {
        PullUpFieldChecker.check(m, &ArchitectureConfig::default())
    }

    #[test]
    fn fires_on_same_name_and_type() {
        let f = run(&build(&[("count", "int")], &[("count", "int")], &[]));
        assert_eq!(f.len(), 1, "{f:?}");
        assert!(f[0].message.contains("'count' (int)"));
    }

    #[test]
    fn silent_on_same_name_different_type() {
        assert!(run(&build(&[("count", "int")], &[("count", "string")], &[])).is_empty());
    }

    #[test]
    fn silent_when_supertype_declares_it_or_only_one_sibling_has_it() {
        assert!(run(&build(&[("count", "int")], &[("count", "int")], &["count"])).is_empty());
        assert!(run(&build(&[("count", "int")], &[("other", "int")], &[])).is_empty());
    }

    /// Go `Base` (with a method, so it is not an empty marker) in package `base`; siblings
    /// `A`/`B` in `sub_pkg`.
    fn go_siblings(sub_pkg: &str) -> ArchModel {
        use crate::hierarchy_checks::fixtures::model_pkgs;
        let mut base_syms = vec![
            sym("base", "Base", SymbolKind::Type, None),
            sym("base", "Run", SymbolKind::Method, Some("Base")),
        ];
        let sub_syms = vec![
            sym(sub_pkg, "A", SymbolKind::Type, None),
            sym(sub_pkg, "B", SymbolKind::Type, None),
        ];
        let pkgs = if sub_pkg == "base" {
            base_syms.extend(sub_syms);
            vec![("base", base_syms)]
        } else {
            vec![("base", base_syms), (sub_pkg, sub_syms)]
        };
        let mut m = model_pkgs(
            pkgs,
            vec![
                edge(&format!("{sub_pkg}::A"), "base::Base", true),
                edge(&format!("{sub_pkg}::B"), "base::Base", true),
            ],
        );
        for id in [format!("{sub_pkg}::A"), format!("{sub_pkg}::B")] {
            m.struct_field_types
                .insert(id, [("c".to_string(), "int".to_string())].into());
        }
        m
    }

    #[test]
    fn go_siblings_embedding_a_foreign_package_supertype_are_skipped() {
        assert_eq!(
            run(&go_siblings("base")).len(),
            1,
            "positive control: same Go package fires"
        );
        assert!(
            run(&go_siblings("pkg")).is_empty(),
            "Go siblings in a different package than Base"
        );
    }

    #[test]
    fn silent_when_only_a_minority_of_subtypes_declare_it() {
        let mut m = build(&[("c", "int")], &[("c", "int")], &[]);
        m.packages
            .get_mut("pkg")
            .unwrap()
            .symbols
            .push(sym("pkg", "C", SymbolKind::Type, None));
        m.type_edges.push(edge("pkg::C", "pkg::Base", true));
        m.type_edges.push(edge("pkg::D", "pkg::Base", true));
        m.packages
            .get_mut("pkg")
            .unwrap()
            .symbols
            .push(sym("pkg", "D", SymbolKind::Type, None));
        // 2 of 4 subtypes (A, B) declare it: not a majority.
        assert!(run(&m).is_empty());
    }

    #[test]
    fn silent_when_the_supertype_is_an_empty_marker_type() {
        let mut m = build(&[("c", "int")], &[("c", "int")], &[]);
        assert_eq!(run(&m).len(), 1, "positive control: Base has a method");
        m.packages
            .get_mut("pkg")
            .unwrap()
            .symbols
            .retain(|s| s.kind != SymbolKind::Method);
        m.struct_field_names.clear();
        assert!(run(&m).is_empty(), "no fields and no methods: empty marker");
    }

    #[test]
    fn silent_when_the_siblings_are_same_named_copies() {
        use crate::hierarchy_checks::fixtures::model_pkgs;
        // Non-Go files, so the Go package guard cannot be what skips them. Base has a method
        // so the empty-marker guard is not either.
        let build_copies = |second: &str| {
            let mut m = model_pkgs(
                vec![
                    (
                        "pkg",
                        vec![
                            sym("pkg", "Base", SymbolKind::Type, None),
                            sym("pkg", "Run", SymbolKind::Method, Some("Base")),
                            sym("pkg", "A", SymbolKind::Type, None),
                        ],
                    ),
                    ("pkg2", vec![sym("pkg2", second, SymbolKind::Type, None)]),
                ],
                vec![
                    edge("pkg::A", "pkg::Base", true),
                    edge(&format!("pkg2::{second}"), "pkg::Base", true),
                ],
            );
            for pkg in m.packages.values_mut() {
                for sym in &mut pkg.symbols {
                    sym.file = PathBuf::from("/repo/x/a.ts");
                }
            }
            for id in ["pkg::A".to_string(), format!("pkg2::{second}")] {
                m.struct_field_types
                    .insert(id, [("c".to_string(), "int".to_string())].into());
            }
            m
        };
        assert_eq!(
            run(&build_copies("C")).len(),
            1,
            "positive control: differently named siblings fire"
        );
        assert!(run(&build_copies("A")).is_empty());
    }

    #[test]
    fn silent_for_unresolved_edges_and_ignorable_files() {
        let mut m = build(&[("c", "int")], &[("c", "int")], &[]);
        for e in &mut m.type_edges {
            e.resolved = false;
        }
        assert!(run(&m).is_empty());

        let mut m = build(&[("c", "int")], &[("c", "int")], &[]);
        for s in &mut m.packages.get_mut("pkg").unwrap().symbols {
            s.file = PathBuf::from("/repo/pkg/testdata/a.go");
        }
        assert!(run(&m).is_empty());
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod field_language_tests {
    use super::*;

    fn run(file: &str, src: &str) -> Vec<ArchFinding> {
        let repo = crate::test_support::TempRepo::new("pull-up-field-lang", &[(file, src)]);
        repo.run_registry_entry("pull-up-field", &ArchitectureConfig::default())
            .expect("runs")
    }

    /// `Base` (with a method, so it is not an empty marker) and subtypes `A`, `B`, `C`; each
    /// subtype body is given. `ty` is the declared field type per language.
    fn sample(lang: &str, base: &str, bodies: [&str; 3]) -> (String, String) {
        let [a, b, c] = bodies;
        let (file, text) = match lang {
            "ts" => (
                "a.ts",
                format!(
                    "class Base {{ run() {{}} {base} }}\nclass A extends Base {{ {a} }}\nclass B extends Base {{ {b} }}\nclass C extends Base {{ {c} }}\n"
                ),
            ),
            "js" => (
                "a.js",
                format!(
                    "class Base {{ run() {{}} {base} }}\nclass A extends Base {{ {a} }}\nclass B extends Base {{ {b} }}\nclass C extends Base {{ {c} }}\n"
                ),
            ),
            "java" => (
                "a.java",
                format!(
                    "package p;\nclass Base {{ void run() {{}} {base} }}\nclass A extends Base {{ {a} }}\nclass B extends Base {{ {b} }}\nclass C extends Base {{ {c} }}\n"
                ),
            ),
            _ => (
                "a.kt",
                format!(
                    "package p\nopen class Base {{\n    open fun run() {{}}\n    {base}\n}}\nclass A : Base() {{\n    {a}\n}}\nclass B : Base() {{\n    {b}\n}}\nclass C : Base() {{\n    {c}\n}}\n"
                ),
            ),
        };
        (file.to_string(), text)
    }

    fn field(lang: &str, name: &str, ty: &str) -> String {
        match (lang, ty) {
            ("ts", _) => format!("{name}: {ty} = 0;"),
            ("js", _) => format!("{name} = 0;"),
            ("java", _) => format!("{ty} {name};"),
            _ => format!("var {name}: {ty} = 0"),
        }
    }

    const TYPED: [(&str, &str); 3] = [("ts", "number"), ("java", "int"), ("kt", "Int")];

    #[test]
    fn pull_up_field_should_Fire_When_MostSiblingsDeclareTheSameNameAndType() {
        for (lang, ty) in TYPED {
            let f = field(lang, "id", ty);
            let (file, src) = sample(lang, "", [&f, &f, ""]);
            let found = run(&file, &src);
            assert_eq!(found.len(), 1, "{lang}: {found:?}");
            assert!(found[0].message.contains("'id'"), "{lang}: {found:?}");
        }
    }

    #[test]
    fn pull_up_field_should_StaySilent_When_TypeDiffersMinorityOrSuperHasIt() {
        for (lang, ty) in TYPED {
            let f = field(lang, "id", ty);
            let other_ty = if ty == "Int" {
                "Long"
            } else if ty == "int" {
                "long"
            } else {
                "string"
            };
            let g = field(lang, "id", other_ty);
            let (file, src) = sample(lang, "", [&f, &g, ""]);
            assert!(
                run(&file, &src).is_empty(),
                "{lang}: same name, different type"
            );
            let (file, src) = sample(lang, "", [&f, "", ""]);
            assert!(run(&file, &src).is_empty(), "{lang}: single subtype");
            let (file, src) = sample(lang, "", [&f, &f, &field(lang, "other", ty)]);
            assert_eq!(run(&file, &src).len(), 1, "{lang}: 2 of 3 is a majority");
            let (file, src) = sample(lang, &f, [&f, &f, ""]);
            assert!(run(&file, &src).is_empty(), "{lang}: supertype declares it");
        }
    }

    #[test]
    fn pull_up_field_should_StaySilent_When_JavaScriptHasNoFieldTypes() {
        let (file, src) = sample(
            "js",
            "",
            [&field("js", "id", ""), &field("js", "id", ""), ""],
        );
        assert!(run(&file, &src).is_empty());
    }
}
