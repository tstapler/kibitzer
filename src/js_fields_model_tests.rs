//! TS/TSX/JS field data end to end (T3.2b): the model carries it, and the default field
//! consumers stay silent on those languages until a corpus task lifts their exclusion.
#![allow(non_snake_case)]

use crate::arch_model::{AccessKind, ArchModel, PruneConfig, build_model_from_files};
use crate::config::{ArchitectureConfig, Check, default_checks};
use crate::test_support::TempRepo;

const TS: &str = "export class Base {\n  protected id: number = 0;\n  secret: number = 1;\n}\nexport class A extends Base {\n  name: string = '';\n  show() { return this.name + this.secret; }\n}\nexport class B extends Base {\n  name: string = '';\n  other() { return this.id; }\n}\n";
const JS: &str = "export class Base {\n  id = 0;\n  secret = 1;\n}\nexport class A extends Base {\n  constructor() { super(); this.name = ''; }\n  show() { return this.name + this.secret; }\n}\nexport class B extends Base {\n  constructor() { super(); this.name = ''; }\n  other() { return this.id; }\n}\n";

fn model(file: &str, src: &str) -> (TempRepo, ArchModel) {
    let repo = TempRepo::new("js-field-model", &[(file, src)]);
    let m = build_model_from_files(
        repo.root(),
        repo.files(),
        &PruneConfig {
            include_private: true,
        },
    )
    .unwrap();
    (repo, m)
}

fn passed(check: &Check, repo: &TempRepo) -> bool {
    crate::check::run_architecture_check(
        check,
        repo.root(),
        repo.files(),
        &ArchitectureConfig::default(),
    )
    .unwrap()
    .passed
}

fn default_check(name: &str) -> Check {
    default_checks()
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("{name} missing from default_checks()"))
}

#[test]
fn model_should_CarryFieldsAndAccesses_When_ClassIsTypeScriptOrJavaScript() {
    for (file, src) in [("a.ts", TS), ("a.tsx", TS), ("a.js", JS)] {
        let (_repo, m) = model(file, src);
        let key = m
            .struct_field_names
            .keys()
            .find(|k| k.ends_with("::A"))
            .unwrap_or_else(|| panic!("{file}: {:?}", m.struct_field_names));
        assert!(m.struct_field_names[key].contains("name"), "{file}");
        let read = |from: &str, to: &str| {
            m.field_accesses.iter().any(|a| {
                a.from.ends_with(from) && a.to.ends_with(to) && a.access == AccessKind::Read
            })
        };
        assert!(read("A.show", "A.name"), "{file}: {:?}", m.field_accesses);
        // `secret` is declared on `Base`: the subclass read is promoted to its declarer.
        assert!(
            m.promoted_field_accesses
                .iter()
                .any(|a| a.from.ends_with("A.show") && a.to.ends_with("Base.secret")),
            "{file}: {:?}",
            m.promoted_field_accesses
        );
    }
}

#[test]
fn export_should_ListTypeScriptFieldAccesses_When_ModelIsSerialized() {
    let (_repo, m) = model("a.ts", TS);
    let json = serde_json::to_value(&m).unwrap();
    let edges = json["field_accesses"].as_array().unwrap();
    assert!(
        edges
            .iter()
            .any(|e| e["to"].as_str().is_some_and(|t| t.ends_with("A.name"))),
        "{edges:?}"
    );
    assert!(
        json.get("struct_field_names").is_none(),
        "derived map leaked"
    );
}

#[test]
fn field_consumers_should_ExcludeTypeScriptAndJavaScript_When_Registered() {
    for name in ["pull-up-field", "push-down-field"] {
        let scope = default_check(name).scope;
        for ext in ["ts", "tsx", "js", "jsx", "mjs", "cjs", "py"] {
            assert!(
                !crate::glob::matches_scope(&format!("src/a.{ext}"), &scope),
                "{name} must exclude .{ext}, scope: {scope:?}"
            );
        }
        for ext in ["go", "rs"] {
            assert!(
                crate::glob::matches_scope(&format!("src/a.{ext}"), &scope),
                "{name} must keep .{ext}"
            );
        }
    }
}

#[test]
fn other_hierarchy_checks_should_StayInScope_When_TypeScriptIsAdded() {
    for name in [
        "collapse-hierarchy",
        "extract-superclass",
        "remove-subclass",
    ] {
        let scope = default_check(name).scope;
        assert!(crate::glob::matches_scope("src/a.ts", &scope), "{name}");
    }
}

#[test]
fn field_consumers_should_ReportNothing_When_OnlyTypeScriptOrJavaScriptExists() {
    // JavaScript fields carry no type text, so `pull-up-field` has nothing to match there even
    // unscoped; only the TypeScript rows prove its exclusion bites.
    for (file, src, name) in [
        ("a.ts", TS, "pull-up-field"),
        ("a.tsx", TS, "pull-up-field"),
        ("a.ts", TS, "push-down-field"),
        ("a.tsx", TS, "push-down-field"),
        ("a.js", JS, "push-down-field"),
    ] {
        let repo = TempRepo::new("js-field-consumers", &[(file, src)]);
        let default = default_check(name);
        assert!(passed(&default, &repo), "{name} fired on {file} by default");
        let unscoped = Check {
            scope: vec![],
            ..default
        };
        assert!(
            !passed(&unscoped, &repo),
            "{name} must fire on {file} once the exclusion is lifted"
        );
    }
}

#[test]
fn remove_subclass_should_ReportTheSameFinding_When_FieldDataExists() {
    // A constant-return method reads no field, so field data cannot clear this finding.
    let src = "export class Base { kind(): string { return 'a'; } }\nexport class Leaf extends Base { kind(): string { return 'b'; } }\n";
    let repo = TempRepo::new("js-remove-subclass", &[("a.ts", src)]);
    assert!(!passed(&default_check("remove-subclass"), &repo));
}
