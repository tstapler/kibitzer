//! Java and Kotlin field data end to end (T3.2d): the model carries it, and the default field
//! consumers stay silent on those languages until a corpus task lifts their exclusion.
#![allow(non_snake_case)]

use crate::arch_model::{AccessKind, ArchModel, PruneConfig, build_model_from_files};
use crate::config::{ArchitectureConfig, Check, default_checks};
use crate::test_support::TempRepo;

const JAVA: &str = "class Base {\n    protected int id = 0;\n    int secret = 1;\n}\nclass A extends Base {\n    String name = \"\";\n    String show() { return name + this.secret; }\n}\nclass B extends Base {\n    String name = \"\";\n    int other() { return this.id; }\n}\n";
const KOTLIN: &str = "open class Base {\n    protected val id: Int = 0\n    val secret: Int = 1\n}\nclass A : Base() {\n    val name: String = \"\"\n    fun show(): String = name + this.secret\n}\nclass B : Base() {\n    val name: String = \"\"\n    fun other(): Int = this.id\n}\n";

fn model(file: &str, src: &str) -> (TempRepo, ArchModel) {
    let repo = TempRepo::new("jvm-field-model", &[(file, src)]);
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
fn model_should_CarryFieldsAndAccesses_When_ClassIsJavaOrKotlin() {
    for (file, src) in [("A.java", JAVA), ("a.kt", KOTLIN)] {
        let (_repo, m) = model(file, src);
        let key = m
            .struct_field_names
            .keys()
            .find(|k| k.ends_with("::A"))
            .unwrap_or_else(|| panic!("{file}: {:?}", m.struct_field_names));
        assert!(m.struct_field_names[key].contains("name"), "{file}");
        assert!(
            m.field_accesses.iter().any(|a| {
                a.from.ends_with("A.show")
                    && a.to.ends_with("A.name")
                    && a.access == AccessKind::Read
            }),
            "{file}: {:?}",
            m.field_accesses
        );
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
fn export_should_ListJavaFieldAccesses_When_ModelIsSerialized() {
    let (_repo, m) = model("A.java", JAVA);
    let json = serde_json::to_value(&m).unwrap();
    let edges = json["field_accesses"].as_array().unwrap();
    assert!(
        edges
            .iter()
            .any(|e| e["to"].as_str().is_some_and(|t| t.ends_with("A.name"))),
        "{edges:?}"
    );
}

#[test]
fn field_consumers_should_ExcludeJavaAndKotlin_When_Registered() {
    for name in ["pull-up-field", "push-down-field"] {
        let scope = default_check(name).scope;
        for ext in ["java", "kt", "kts", "ts", "py"] {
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
fn other_hierarchy_checks_should_StayInScope_When_JavaAndKotlinAreAdded() {
    for name in [
        "collapse-hierarchy",
        "extract-superclass",
        "remove-subclass",
    ] {
        let scope = default_check(name).scope;
        for path in ["src/A.java", "src/a.kt"] {
            assert!(crate::glob::matches_scope(path, &scope), "{name} {path}");
        }
    }
}

#[test]
fn field_consumers_should_ReportNothing_When_OnlyJavaOrKotlinExists() {
    for (file, src) in [("A.java", JAVA), ("a.kt", KOTLIN)] {
        for name in ["pull-up-field", "push-down-field"] {
            let repo = TempRepo::new("jvm-field-consumers", &[(file, src)]);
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
}

#[test]
fn remove_subclass_should_StaySilent_When_FieldDataExistsForJavaAndKotlin() {
    // `is_constant_return` is call-graph data, which Java and Kotlin lack, so field data must
    // not make this default check start firing on them.
    let java = "class Base { String kind() { return \"a\"; } }\nclass Leaf extends Base { String kind() { return \"b\"; } }\n";
    let kotlin = "open class Base {\n    fun kind(): String { return \"a\" }\n}\nclass Leaf : Base() {\n    fun kind(): String { return \"b\" }\n}\n";
    for (file, src) in [("A.java", java), ("a.kt", kotlin)] {
        let repo = TempRepo::new("jvm-remove-subclass", &[(file, src)]);
        assert!(passed(&default_check("remove-subclass"), &repo), "{file}");
    }
}
