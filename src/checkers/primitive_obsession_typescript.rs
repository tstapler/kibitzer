//! `primitive-obsession-typescript`: two or more consecutive parameters of the same primitive
//! type (`string`, `number`, `boolean`, `bigint`), the TypeScript analogue of Go's parameter
//! pile. Untyped parameters, `any`/`unknown`, aliases and unions are not primitives here.

use tree_sitter::Node;

use super::primitive_obsession_core::{ParamPileSpec, PrimitiveSpec, primitive_checker};
use crate::checker::Language;

const PILES: ParamPileSpec = ParamPileSpec {
    spec: PrimitiveSpec {
        primitive_types: &["string", "number", "boolean", "bigint"],
    },
    list_kinds: &["formal_parameters"],
    param_kinds: &["required_parameter", "optional_parameter"],
    param_type,
    fixed_signature: |_, _| false,
};

fn param_type<'a>(param: Node<'a>, source: &'a str) -> Option<&'a str> {
    let annotation = param.child_by_field_name("type")?;
    Some(
        source[annotation.byte_range()]
            .trim_start_matches(':')
            .trim(),
    )
}

primitive_checker!(
    PrimitiveObsessionTypescriptChecker,
    "primitive-obsession-typescript",
    Language::TypeScript,
    &["**/*.ts"],
    "flags TypeScript parameters that pile up the same primitive type",
    check_file
);

fn check_file(
    file: &std::path::Path,
    ctx: &crate::checker::CheckContext,
) -> anyhow::Result<Vec<crate::checker::Finding>> {
    PILES.check(file, ctx, "primitive-obsession-typescript")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checker::Checker;

    fn run(src: &str) -> Vec<crate::checker::Finding> {
        crate::test_support::check_typescript_source(&PrimitiveObsessionTypescriptChecker, src)
            .unwrap()
    }

    #[test]
    fn pins_primitives_name_and_globs() {
        assert_eq!(
            PILES.spec.primitive_types,
            &["string", "number", "boolean", "bigint"]
        );
        assert_eq!(
            PrimitiveObsessionTypescriptChecker.name(),
            "primitive-obsession-typescript"
        );
        assert_eq!(
            PrimitiveObsessionTypescriptChecker.file_globs(),
            &["**/*.ts"]
        );
    }

    #[test]
    fn flags_two_consecutive_strings() {
        let f = run("function f(name: string, email: string) {}");
        assert_eq!(f.len(), 1);
        assert!(f[0].message.contains("2 consecutive parameters"));
        assert!(f[0].message.contains("`string`"));
    }

    #[test]
    fn flags_run_of_three_with_optional_and_arrow_and_method() {
        assert!(
            run("const f = (a: number, b?: number, c: number) => 1;")[0]
                .message
                .contains("3 consecutive")
        );
        assert_eq!(run("class A { m(a: string, b: string) {} }").len(), 1);
        assert_eq!(
            run("interface I { m(a: boolean, b: boolean): void }").len(),
            1
        );
    }

    #[test]
    fn mixed_types_and_single_params_are_clean() {
        assert!(run("function f(a: string, b: number) {}").is_empty());
        assert!(run("function f(a: string) {}").is_empty());
    }

    #[test]
    fn named_types_untyped_and_unions_are_clean() {
        assert!(run("function f(a: UserId, b: UserId) {}").is_empty());
        assert!(run("function f(a, b) {}").is_empty());
        assert!(run("function f(a: string | null, b: string | null) {}").is_empty());
        assert!(run("function f(...a: string[]) {}").is_empty());
    }

    #[test]
    fn a_non_primitive_between_splits_the_run() {
        assert!(run("function f(a: string, b: Id, c: string) {}").is_empty());
    }

    #[test]
    fn two_separate_runs_are_two_findings() {
        assert_eq!(
            run("function f(a: string, b: string, c: Id, d: number, e: number) {}").len(),
            2
        );
    }

    #[test]
    fn test_files_are_skipped() {
        let tree = crate::checker::GrammarCache::new()
            .parse(Language::TypeScript, "function f(a: string, b: string) {}")
            .unwrap();
        let ctx = crate::checker::CheckContext {
            source: "function f(a: string, b: string) {}",
            tree: Some(&tree),
        };
        let at = |p: &str| {
            PrimitiveObsessionTypescriptChecker
                .check(std::path::Path::new(p), &ctx)
                .unwrap()
                .len()
        };
        assert_eq!(at("src/a.test.ts"), 0);
        assert_eq!(at("src/a.ts"), 1);
    }
}
