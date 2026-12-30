use super::*;
use crate::test_support::{check_javascript_source, check_typescript_source};

fn ts(src: &str) -> Vec<usize> {
    check_typescript_source(&TYPESCRIPT, src)
        .unwrap()
        .iter()
        .map(|f| f.line)
        .collect()
}

fn js(src: &str) -> Vec<usize> {
    check_javascript_source(&JAVASCRIPT, src)
        .unwrap()
        .iter()
        .map(|f| f.line)
        .collect()
}

#[test]
fn flags_message_only_wrap_and_reports_the_throw_line() {
    let src = "function f() {\n  try { g(); } catch (e) {\n    throw new Error(`wrap: ${e.message}`);\n  }\n}";
    assert_eq!(ts(src), vec![3]);
    assert_eq!(js(src), vec![3]);
}

#[test]
fn flags_call_style_construction_and_namespaced_constructors() {
    assert_eq!(
        ts("try { g(); } catch (e) { throw TypeError('x'); }").len(),
        1
    );
    assert_eq!(
        ts("try { g(); } catch (e) { throw new errors.HttpError('x'); }").len(),
        1
    );
}

#[test]
fn allows_cause_in_options_object() {
    assert!(ts("try { g(); } catch (e) { throw new Error('x', { cause: e }); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new Error('x', { cause }); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new Error('x', { cause: e.inner }); }").is_empty());
}

#[test]
fn allows_caught_value_passed_directly_or_in_a_details_object() {
    assert!(ts("try { g(); } catch (e) { throw new WrapError('x', e); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new WrapError('x', e as Error); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new WrapError('x', { original: e }); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new WrapError('x', { e }); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new AggregateError([e], 'x'); }").is_empty());
}

#[test]
fn allows_e_dot_cause_and_nested_wrapper() {
    assert!(ts("try { g(); } catch (e) { throw new Error('x', { cause: e.cause }); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new WrapError('x', e.cause); }").is_empty());
    assert!(
        ts("try { g(); } catch (e) { throw new OuterError(new InnerError('i', e)); }").is_empty()
    );
}

#[test]
fn flags_a_nested_wrapper_that_does_not_carry_the_cause() {
    assert_eq!(
        ts("try { g(); } catch (e) { throw new OuterError(new InnerError('i')); }").len(),
        1
    );
}

#[test]
fn a_non_throwable_nested_constructor_does_not_chain() {
    assert_eq!(
        ts("try { g(); } catch (e) { throw new OuterError(new Holder(e)); }").len(),
        1
    );
}

#[test]
fn ignores_rethrow_zero_arg_and_non_error_constructors() {
    assert!(ts("try { g(); } catch (e) { throw e; }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new Error(); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new Response('x'); }").is_empty());
    assert!(ts("function f() { throw new Error('x'); }").is_empty());
}

#[test]
fn ignores_optional_binding_and_destructured_param() {
    assert!(ts("try { g(); } catch { throw new Error('x'); }").is_empty());
    assert!(ts("try { g(); } catch ({ message }) { throw new Error(message); }").is_empty());
}

#[test]
fn follows_local_alias_of_the_caught_value() {
    assert!(
        ts("try { g(); } catch (e) { const c = e.cause; throw new WrapError('x', c); }").is_empty()
    );
    assert_eq!(
        ts("try { g(); } catch (e) { const c = 1; throw new Error('x', { cause: c }); }").len(),
        0,
        "an explicit `cause` key is accepted whatever its value"
    );
    assert_eq!(
        ts("try { g(); } catch (e) { const c = 1; throw new WrapError('x', c); }").len(),
        1
    );
}

#[test]
fn a_logging_call_before_the_throw_records_the_cause() {
    assert!(
        ts("try { g(); } catch (e) { console.error('x', e); throw new Error('y'); }").is_empty()
    );
    assert!(
        ts("try { g(); } catch (e) { logger.warn({ err: e }, 'x'); throw new Error('y'); }")
            .is_empty()
    );
    assert!(
        ts("async function f() { try { g(); } catch (e) { await report(e); Sentry.captureException(e); throw new Error('y'); } }")
            .is_empty()
    );
}

#[test]
fn a_logging_call_that_does_not_take_the_caught_value_is_not_a_record() {
    assert_eq!(
        ts("try { g(); } catch (e) { console.error('x', e.message); throw new Error('y'); }").len(),
        1
    );
    assert_eq!(
        ts("try { g(); } catch (e) { cleanup(e); throw new Error('y'); }").len(),
        1
    );
    assert_eq!(
        ts("try { g(); } catch (e) { console.error('x'); throw new Error('y'); }").len(),
        1
    );
}

#[test]
fn a_log_after_the_throw_or_in_a_sibling_branch_is_not_a_record() {
    assert_eq!(
        ts(
            "try { g(); } catch (e) { if (a) { console.error(e); } else { throw new Error('y'); } }"
        )
        .len(),
        1
    );
}

#[test]
fn a_dominating_log_outside_the_enclosing_branch_still_records() {
    assert!(
        ts("try { g(); } catch (e) { console.error(e); if (a) { throw new Error('y'); } }")
            .is_empty()
    );
}

#[test]
fn a_throw_inside_a_nested_function_is_not_this_catchs_exit() {
    for body in [
        "const h = () => { throw new Error('x'); };",
        "const h = function () { throw new Error('x'); };",
        "function h() { throw new Error('x'); }",
        "const o = { m() { throw new Error('x'); } };",
        "class K { m() { throw new Error('x'); } }",
    ] {
        let src = format!("try {{ g(); }} catch (e) {{ {body} }}");
        assert!(ts(&src).is_empty(), "{body}");
    }
}

#[test]
fn a_nested_function_holding_its_own_catch_is_scanned_against_that_catch() {
    let src = "try { g(); } catch (e) { const h = () => { try { k(); } catch (inner) { throw new Error('x'); } }; }";
    assert_eq!(ts(src).len(), 1);
}

#[test]
fn nested_catch_shadows_the_outer_binding() {
    let src =
        "try { a(); } catch (e) { try { b(); } catch (f) { throw new Error('x', { cause: e }); } }";
    assert_eq!(ts(src).len(), 0, "an explicit cause key counts");
    let src = "try { a(); } catch (e) { try { b(); } catch (f) { throw new WrapError('x', e); } }";
    assert_eq!(ts(src).len(), 1, "e is not the inner catch's binding");
}

#[test]
fn throw_in_a_try_body_inside_the_catch_is_checked_against_the_catch() {
    let src = "try { a(); } catch (e) { try { b(); throw new Error('x'); } finally {} }";
    assert_eq!(ts(src).len(), 1);
}

#[test]
fn a_throw_in_the_try_body_is_not_in_any_catch() {
    assert!(ts("try { throw new Error('x'); } catch (e) { handle(e); }").is_empty());
}

#[test]
fn javascript_arm_uses_its_own_name_and_globs() {
    assert_eq!(JAVASCRIPT.name, "javascript-lost-exception-cause");
    assert!(JAVASCRIPT.globs.contains(&"**/*.mjs"));
    assert_eq!(TYPESCRIPT.globs, &["**/*.ts"]);
}

#[test]
fn registers_both_names_with_the_right_language() {
    let ts = crate::checker::lookup("typescript-lost-exception-cause").unwrap();
    assert_eq!(ts.language(), Some(Language::TypeScript));
    let js = crate::checker::lookup("javascript-lost-exception-cause").unwrap();
    assert_eq!(js.language(), Some(Language::JavaScript));
}

#[test]
fn allows_a_spread_of_the_caught_value_into_the_options() {
    assert!(ts("try { g(); } catch (e) { throw new WrapError('x', { ...e }); }").is_empty());
}

#[test]
fn a_shorthand_property_that_is_not_the_caught_value_does_not_chain() {
    assert_eq!(
        ts("try { g(); } catch (e) { const other = 1; throw new WrapError('x', { other }); }")
            .len(),
        1
    );
}

#[test]
fn flags_exception_suffixed_constructors_too() {
    assert_eq!(
        ts("try { g(); } catch (e) { throw new AppException('x'); }").len(),
        1
    );
}

#[test]
fn an_alias_declared_after_the_throw_does_not_count() {
    assert_eq!(
        ts("try { g(); } catch (e) { if (a) { throw new WrapError('x', c); } const c = e; }").len(),
        1
    );
}

#[test]
fn an_awaited_logging_call_records_the_cause() {
    assert!(
        ts("async function f() { try { g(); } catch (e) { await logger.error(e); throw new Error('y'); } }")
            .is_empty()
    );
}

#[test]
fn a_binding_less_inner_catch_has_nothing_to_pass_and_is_not_checked() {
    for catch in ["catch", "catch ({ message })"] {
        let src = format!(
            "try {{ a(); }} catch (e) {{ try {{ b(); }} {catch} {{ throw new Error('x'); }} }}"
        );
        assert!(ts(&src).is_empty(), "{catch}");
        assert!(js(&src).is_empty(), "{catch}");
    }
}

#[test]
fn a_cause_key_holding_undefined_or_null_does_not_chain() {
    for cause in ["undefined", "null"] {
        let src = format!(
            "try {{ g(); }} catch (e) {{ throw new Error('x', {{ ...opts, cause: {cause} }}); }}"
        );
        assert_eq!(ts(&src).len(), 1, "{cause}");
    }
}

#[test]
fn object_assign_is_looked_through() {
    let src = "try { g(); } catch (e) { throw new Error('x', Object.assign({}, { cause: e })); }";
    assert!(ts(src).is_empty());
    let src = "try { g(); } catch (e) { throw new Error('x', Object.assign({}, { other: 1 })); }";
    assert_eq!(ts(src).len(), 1);
    let src = "try { g(); } catch (e) { throw new Error('x', Object.freeze({ cause: e })); }";
    assert_eq!(ts(src).len(), 1, "only Object.assign is a merge");
}

#[test]
fn every_logging_name_records_the_cause() {
    for name in [
        "error",
        "warn",
        "warning",
        "info",
        "log",
        "debug",
        "trace",
        "fatal",
        "exception",
        "captureException",
        "reportError",
    ] {
        let src = format!("try {{ g(); }} catch (e) {{ logger.{name}(e); throw new Error('y'); }}");
        assert!(ts(&src).is_empty(), "{name}");
    }
}

#[test]
fn a_bare_function_call_records_the_cause() {
    for name in ["log", "captureException", "reportError"] {
        let src = format!("try {{ g(); }} catch (e) {{ {name}(e); throw new Error('y'); }}");
        assert!(ts(&src).is_empty(), "{name}");
    }
    assert_eq!(
        ts("try { g(); } catch (e) { cleanup(e); throw new Error('y'); }").len(),
        1
    );
}

#[test]
fn type_assertions_and_non_null_wrappers_are_looked_through() {
    assert!(ts("try { g(); } catch (e) { throw new WrapError('x', <Error>e); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new WrapError('x', e!); }").is_empty());
}

#[test]
fn generator_scopes_are_not_this_catchs_exit() {
    for body in [
        "function* h() { throw new Error('x'); }",
        "const h = function* () { throw new Error('x'); };",
    ] {
        let src = format!("try {{ g(); }} catch (e) {{ {body} }}");
        assert!(ts(&src).is_empty(), "{body}");
        assert!(js(&src).is_empty(), "{body}");
    }
}

#[test]
fn every_javascript_extension_is_globbed() {
    for ext in ["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"] {
        assert!(JAVASCRIPT.globs.contains(&ext), "{ext}");
    }
}

#[test]
fn a_class_static_block_is_not_this_catchs_exit() {
    let src =
        "function l() { try { g(); } catch (e) { class A { static { throw new Error('y'); } } } }";
    assert!(ts(src).is_empty());
    let src = "function l() { try { g(); } catch (e) { class A { static { try { h(); } catch (f) { throw new Error('y'); } } } } }";
    assert_eq!(
        ts(src).len(),
        1,
        "a catch inside the block is still scanned"
    );
}

#[test]
fn an_options_object_alias_carries_the_cause() {
    let src = "try { g(); } catch (e) { const o = { cause: e }; throw new Error('x', o); }";
    assert!(ts(src).is_empty());
    let src = "try { g(); } catch (e) { const o = { other: 1 }; throw new Error('x', o); }";
    assert_eq!(ts(src).len(), 1);
}

#[test]
fn a_lowercase_factory_call_is_not_a_constructor() {
    assert!(ts("try { g(); } catch (e) { throw createError('x'); }").is_empty());
    assert_eq!(
        ts("try { g(); } catch (e) { throw TypeError('x'); }").len(),
        1
    );
}

#[test]
fn a_log_in_the_then_branch_does_not_cover_a_throw_in_the_else_branch() {
    for body in [
        "if (x) console.error(e); else throw new AppError(\"bad\");",
        "if (x) { console.error(e); } else { throw new AppError(\"bad\"); }",
    ] {
        let src = format!("try {{ g(); }} catch (e) {{ {body} }}");
        assert_eq!(ts(&src).len(), 1, "{body}");
    }
}

#[test]
fn a_log_before_the_if_still_covers_a_throw_inside_it() {
    let src =
        "try { g(); } catch (e) { console.error(e); if (x) { throw new AppError(\"bad\"); } }";
    assert!(ts(src).is_empty());
}

#[test]
fn a_conditional_options_argument_that_carries_the_cause_chains() {
    let t = |arg: &str| format!("try {{ g() }} catch (e) {{ throw new Error('x', {arg}) }}");
    assert!(ts(&t("e instanceof Error ? { cause: e } : undefined")).is_empty());
    assert!(ts(&t("ok ? undefined : { cause: e }")).is_empty());
    assert_eq!(ts(&t("e ? { code: 1 } : undefined")).len(), 1);
    assert_eq!(ts(&t("ok ? undefined : null")).len(), 1);
}

#[test]
fn a_log_that_interpolates_the_caught_value_records_it() {
    let t = |log: &str| format!("try {{ g() }} catch (e) {{ {log}; throw new Error('x') }}");
    assert!(ts(&t("console.error(`failed ${e}`)")).is_empty());
    assert!(ts(&t("console.error(`failed ${e.message}`)")).is_empty());
    assert_eq!(ts(&t("console.error(`failed ${other}`)")).len(), 1);
    assert_eq!(ts(&t("console.error(`failed`)")).len(), 1);
    assert_eq!(ts(&t("notify(`failed ${e}`)")).len(), 1);
}

#[test]
fn a_fallback_expression_that_can_yield_the_caught_value_chains_it() {
    assert!(ts("try { g(); } catch (e) { throw new AppError('x', e ?? other); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new AppError('x', other || e); }").is_empty());
    assert!(
        ts("try { g(); } catch (e) { throw new AppError('x', (e as any).inner || e); }").is_empty()
    );
    assert!(ts("try { g(); } catch (e) { throw new AppError('x', ok && e); }").is_empty());
    assert_eq!(
        ts("try { g(); } catch (e) { throw new AppError('x', e && other); }").len(),
        1,
        "`e && other` yields `other` once `e` is truthy"
    );
    assert_eq!(
        ts("try { g(); } catch (e) { throw new AppError('x', a ?? b); }").len(),
        1
    );
}

#[test]
fn a_parenthesised_or_asserted_caught_value_chains_it() {
    assert!(ts("try { g(); } catch (e) { throw new AppError('x', ((e))); }").is_empty());
    assert!(ts("try { g(); } catch (e) { throw new AppError('x', (e)!); }").is_empty());
}

#[test]
fn an_alias_declared_after_the_throw_does_not_chain() {
    assert_eq!(
        ts("try { g(); } catch (e) { if (a) { throw new WrapError('x', c); } const c = e.cause; }")
            .len(),
        1
    );
}

#[test]
fn record_exception_on_a_span_records_the_cause() {
    assert!(
        ts("try { g(); } catch (e) { span.recordException(e); throw new HttpError('x'); }")
            .is_empty()
    );
}
