//! `primitive-obsession-kotlin`: two or more consecutive parameters (function or primary
//! constructor) of the same primitive type. `override` functions are skipped; nullable types
//! (`String?`) are not primitives here.

use tree_sitter::Node;

use super::primitive_obsession_core::{ParamPileSpec, PrimitiveSpec, primitive_checker};
use crate::checker::Language;

const PILES: ParamPileSpec = ParamPileSpec {
    spec: PrimitiveSpec {
        primitive_types: &[
            "String", "Int", "Long", "Short", "Byte", "Char", "Float", "Double", "Boolean", "UInt",
            "ULong", "UShort", "UByte",
        ],
    },
    list_kinds: &["function_value_parameters", "class_parameters"],
    param_kinds: &["parameter", "class_parameter"],
    param_type,
    fixed_signature,
};

fn param_type<'a>(param: Node<'a>, source: &'a str) -> Option<&'a str> {
    let mut cursor = param.walk();
    let ty = param
        .children(&mut cursor)
        .find(|c| c.kind() == "user_type");
    Some(source[ty?.byte_range()].trim())
}

fn fixed_signature(list: Node, source: &str) -> bool {
    let Some(function) = list.parent() else {
        return false;
    };
    let mut cursor = function.walk();
    function
        .children(&mut cursor)
        .find(|c| c.kind() == "modifiers")
        .is_some_and(|m| source[m.byte_range()].contains("override"))
}

primitive_checker!(
    PrimitiveObsessionKotlinChecker,
    "primitive-obsession-kotlin",
    Language::Kotlin,
    &["**/*.kt"],
    "flags Kotlin parameters that pile up the same primitive type",
    check_file
);

fn check_file(
    file: &std::path::Path,
    ctx: &crate::checker::CheckContext,
) -> anyhow::Result<Vec<crate::checker::Finding>> {
    PILES.check(file, ctx, "primitive-obsession-kotlin")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::Checker;

    fn run(src: &str) -> Vec<crate::checker::Finding> {
        crate::test_support::check_kotlin_source(&PrimitiveObsessionKotlinChecker, src).unwrap()
    }

    #[test]
    fn pins_primitives_name_and_globs() {
        assert_eq!(
            PILES.spec.primitive_types,
            &[
                "String", "Int", "Long", "Short", "Byte", "Char", "Float", "Double", "Boolean",
                "UInt", "ULong", "UShort", "UByte",
            ]
        );
        assert_eq!(
            PrimitiveObsessionKotlinChecker.name(),
            "primitive-obsession-kotlin"
        );
        assert_eq!(PrimitiveObsessionKotlinChecker.file_globs(), &["**/*.kt"]);
    }

    #[test]
    fn flags_function_and_constructor_piles() {
        let f = run("fun f(name: String, email: String) {}");
        assert_eq!(f.len(), 1);
        assert!(f[0].message.contains("`String`"));
        assert_eq!(run("class U(val a: Int, val b: Int, val c: Int)").len(), 1);
    }

    #[test]
    fn default_values_do_not_hide_a_run() {
        assert_eq!(run("fun f(a: String = \"x\", b: String) {}").len(), 1);
    }

    #[test]
    fn mixed_nullable_named_and_single_are_clean() {
        assert!(run("fun f(a: String, b: Int) {}").is_empty());
        assert!(run("fun f(a: String) {}").is_empty());
        assert!(run("fun f(a: String?, b: String?) {}").is_empty());
        assert!(run("fun f(a: UserId, b: UserId) {}").is_empty());
        assert!(run("fun f(a: List<String>, b: List<String>) {}").is_empty());
    }

    #[test]
    fn override_functions_are_skipped() {
        assert!(run("class A { override fun m(a: String, b: String) {} }").is_empty());
        assert_eq!(
            run("class A { private fun m(a: String, b: String) {} }").len(),
            1
        );
    }

    #[test]
    fn test_files_are_skipped() {
        let src = "fun f(a: String, b: String) {}";
        let tree = crate::checker::GrammarCache::new()
            .parse(Language::Kotlin, src)
            .unwrap();
        let ctx = crate::checker::CheckContext {
            source: src,
            tree: Some(&tree),
        };
        let at = |p: &str| {
            PrimitiveObsessionKotlinChecker
                .check(std::path::Path::new(p), &ctx)
                .unwrap()
                .len()
        };
        assert_eq!(at("src/test/kotlin/ATest.kt"), 0);
        assert_eq!(at("src/main/kotlin/A.kt"), 1);
    }
}
