//! `primitive-obsession-java`: two or more consecutive parameters of the same primitive or
//! `String`/boxed type. `@Override` methods are skipped (the signature is fixed by the
//! supertype) and varargs break a run.

use tree_sitter::Node;

use super::primitive_obsession_core::{ParamPileSpec, PrimitiveSpec, primitive_checker};
use crate::checker::Language;

const PILES: ParamPileSpec = ParamPileSpec {
    spec: PrimitiveSpec {
        primitive_types: &[
            "String",
            "int",
            "long",
            "short",
            "byte",
            "char",
            "float",
            "double",
            "boolean",
            "Integer",
            "Long",
            "Short",
            "Byte",
            "Character",
            "Float",
            "Double",
            "Boolean",
        ],
    },
    list_kinds: &["formal_parameters"],
    param_kinds: &["formal_parameter"],
    param_type,
    fixed_signature,
};

fn param_type<'a>(param: Node<'a>, source: &'a str) -> Option<&'a str> {
    Some(source[param.child_by_field_name("type")?.byte_range()].trim())
}

fn fixed_signature(list: Node, source: &str) -> bool {
    let Some(method) = list.parent() else {
        return false;
    };
    let mut cursor = method.walk();
    method
        .children(&mut cursor)
        .find(|c| c.kind() == "modifiers")
        .is_some_and(|m| source[m.byte_range()].contains("@Override"))
}

primitive_checker!(
    PrimitiveObsessionJavaChecker,
    "primitive-obsession-java",
    Language::Java,
    &["**/*.java"],
    "flags Java parameters that pile up the same primitive type",
    check_file
);

fn check_file(
    file: &std::path::Path,
    ctx: &crate::checker::CheckContext,
) -> anyhow::Result<Vec<crate::checker::Finding>> {
    PILES.check(file, ctx, "primitive-obsession-java")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::Checker;

    fn run(src: &str) -> Vec<crate::checker::Finding> {
        crate::test_support::check_java_source(&PrimitiveObsessionJavaChecker, src).unwrap()
    }

    #[test]
    fn pins_primitives_name_and_globs() {
        assert_eq!(
            PILES.spec.primitive_types,
            &[
                "String",
                "int",
                "long",
                "short",
                "byte",
                "char",
                "float",
                "double",
                "boolean",
                "Integer",
                "Long",
                "Short",
                "Byte",
                "Character",
                "Float",
                "Double",
                "Boolean",
            ]
        );
        assert_eq!(
            PrimitiveObsessionJavaChecker.name(),
            "primitive-obsession-java"
        );
        assert_eq!(PrimitiveObsessionJavaChecker.file_globs(), &["**/*.java"]);
    }

    #[test]
    fn flags_two_strings_in_a_method_and_a_constructor() {
        let f = run("class A { void m(String name, String email) {} }");
        assert_eq!(f.len(), 1);
        assert!(f[0].message.contains("`String`"));
        assert_eq!(run("class A { A(int a, int b, int c) {} }").len(), 1);
    }

    #[test]
    fn final_modifier_does_not_hide_a_run() {
        assert_eq!(
            run("class A { void m(final String a, final String b) {} }").len(),
            1
        );
    }

    #[test]
    fn mixed_named_generic_and_single_are_clean() {
        assert!(run("class A { void m(String a, int b) {} }").is_empty());
        assert!(run("class A { void m(String a) {} }").is_empty());
        assert!(run("class A { void m(UserId a, UserId b) {} }").is_empty());
        assert!(run("class A { void m(List<String> a, List<String> b) {} }").is_empty());
        assert!(run("class A { void m(String a, int... b) {} }").is_empty());
    }

    #[test]
    fn override_methods_are_skipped() {
        assert!(run("class A { @Override public void m(String a, String b) {} }").is_empty());
        assert_eq!(
            run("class A { @Deprecated public void m(String a, String b) {} }").len(),
            1
        );
    }

    #[test]
    fn test_files_are_skipped() {
        let src = "class ATest { void m(String a, String b) {} }";
        let tree = crate::checker::GrammarCache::new()
            .parse(Language::Java, src)
            .unwrap();
        let ctx = crate::checker::CheckContext {
            source: src,
            tree: Some(&tree),
        };
        let at = |p: &str| {
            PrimitiveObsessionJavaChecker
                .check(std::path::Path::new(p), &ctx)
                .unwrap()
                .len()
        };
        assert_eq!(at("src/test/java/ATest.java"), 0);
        assert_eq!(at("src/main/java/A.java"), 1);
    }
}
