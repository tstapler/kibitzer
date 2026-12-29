//! `primitive-obsession-typescript`: two or more consecutive parameters of the same primitive
//! type (`string`, `number`, `boolean`, `bigint`), the TypeScript analogue of Go's parameter
//! pile. Untyped parameters, `any`/`unknown`, aliases and unions are not primitives here.
//! Signatures the author does not control are skipped: `override` methods, callbacks passed as
//! call arguments, overload signatures, and `.d.ts` files; `this` pseudo-parameters are ignored.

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
    fixed_signature,
};

fn param_type<'a>(param: Node<'a>, source: &'a str) -> Option<&'a str> {
    if param.child_by_field_name("pattern")?.kind() == "this" {
        return None;
    }
    let annotation = param.child_by_field_name("type")?;
    Some(
        source[annotation.byte_range()]
            .trim_start_matches(':')
            .trim(),
    )
}

fn fixed_signature(list: Node, _source: &str) -> bool {
    let Some(owner) = list.parent() else {
        return false;
    };
    let parent_is = |kind: &str| owner.parent().is_some_and(|p| p.kind() == kind);
    match owner.kind() {
        "function_signature" => true,
        "method_signature" => parent_is("class_body"),
        "method_definition" => {
            let mut cursor = owner.walk();
            owner
                .children(&mut cursor)
                .any(|c| c.kind() == "override_modifier")
        }
        "arrow_function" | "function_expression" => parent_is("arguments"),
        _ => false,
    }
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
    if file.to_string_lossy().ends_with(".d.ts") {
        return Ok(Vec::new());
    }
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
    fn finding_line_is_one_based() {
        assert_eq!(run("\n\nfunction f(a: string, b: string) {}")[0].line, 3);
    }

    #[test]
    fn callbacks_passed_as_arguments_are_skipped() {
        assert!(run("[3,1].sort((a: number, b: number) => a - b);").is_empty());
        assert!(run("xs.reduce((acc: number, x: number) => acc + x, 0);").is_empty());
        assert!(run("xs.map(function (a: string, b: string) {});").is_empty());
        assert_eq!(run("const f = (a: number, b: number) => a;").len(), 1);
    }

    #[test]
    fn override_methods_are_skipped_but_plain_methods_flag() {
        assert!(run("class C { override m(a: string, b: string) {} }").is_empty());
        assert_eq!(run("class C { m(a: string, b: string) {} }").len(), 1);
    }

    #[test]
    fn overload_signatures_flag_only_the_implementation() {
        let f = run("function g(a: string, b: string): void;\nfunction g(a: string, b: string) {}");
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].line, 2);
        assert!(run("declare function k(a: string, b: string): void;").is_empty());
        assert_eq!(
            run("class C { m(a: string, b: string): void;\n m(a: string, b: string) {} }").len(),
            1
        );
    }

    #[test]
    fn this_pseudo_parameter_is_ignored() {
        assert!(run("function h(this: string, a: string) {}").is_empty());
        assert_eq!(
            run("function h(this: Foo, a: string, b: string) {}").len(),
            1
        );
    }

    #[test]
    fn declaration_files_are_skipped() {
        let src = "declare function k(a: string, b: string): void; interface I { m(a: string, b: string): void }";
        let tree = crate::checker::GrammarCache::new()
            .parse(Language::TypeScript, src)
            .unwrap();
        let ctx = crate::checker::CheckContext {
            source: src,
            tree: Some(&tree),
        };
        let at = |p: &str| {
            PrimitiveObsessionTypescriptChecker
                .check(std::path::Path::new(p), &ctx)
                .unwrap()
                .len()
        };
        assert_eq!(at("src/a.d.ts"), 0);
        assert_eq!(at("src/a.ts"), 1);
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
