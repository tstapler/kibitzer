use super::*;
use crate::test_support::check_kotlin_source;

fn lines(src: &str) -> Vec<usize> {
    check_kotlin_source(&KotlinLostExceptionCause, src)
        .unwrap()
        .iter()
        .map(|f| f.line)
        .collect()
}

fn handler(body: &str) -> String {
    format!("fun f() {{ try {{ g() }} catch (e: Exception) {{ {body} }} }}")
}

#[test]
fn flags_message_only_wrap_and_reports_the_throw_line() {
    let src = "fun f() {\n    try {\n        g()\n    } catch (e: IOException) {\n        throw IllegalStateException(\"wrap: ${e.message}\")\n    }\n}\n";
    assert_eq!(lines(src), vec![5]);
}

#[test]
fn flags_qualified_constructor_and_error_suffix() {
    assert_eq!(
        lines(&handler("throw errors.HttpException(\"x\")")).len(),
        1
    );
    assert_eq!(lines(&handler("throw AssertionError(\"x\")")).len(), 1);
}

#[test]
fn allows_caught_value_passed_positionally_or_by_name() {
    assert!(lines(&handler("throw WrapException(\"x\", e)")).is_empty());
    assert!(lines(&handler("throw WrapException(\"x\", cause = e)")).is_empty());
    assert!(lines(&handler("throw WrapException(\"x\", e as Throwable)")).is_empty());
    assert!(lines(&handler("throw WrapException(\"x\", e.cause)")).is_empty());
    assert!(lines(&handler("throw WrapException(\"x\", cause = e.cause)")).is_empty());
}

#[test]
fn allows_nested_wrapper_that_carries_the_cause() {
    assert!(lines(&handler("throw OuterException(InnerException(\"i\", e))")).is_empty());
    assert_eq!(
        lines(&handler("throw OuterException(InnerException(\"i\"))")).len(),
        1
    );
    assert_eq!(lines(&handler("throw OuterException(Holder(e))")).len(), 1);
}

#[test]
fn ignores_rethrow_zero_arg_and_non_exception_classes() {
    assert!(lines(&handler("throw e")).is_empty());
    assert!(lines(&handler("throw IllegalStateException()")).is_empty());
    assert!(lines(&handler("throw Response(\"x\")")).is_empty());
    assert!(lines("fun f() { throw IllegalStateException(\"x\") }").is_empty());
}

#[test]
fn follows_local_alias_of_the_caught_value() {
    assert!(lines(&handler("val c = e.cause\n throw WrapException(\"x\", c)")).is_empty());
    assert_eq!(
        lines(&handler("val c = 1\n throw WrapException(\"x\", c)")).len(),
        1
    );
}

#[test]
fn a_logging_call_before_the_throw_records_the_cause() {
    for record in [
        "log.error(\"x\", e)",
        "logger.error(e) { \"x\" }",
        "Log.e(TAG, \"x\", e)",
        "e.printStackTrace()",
    ] {
        let src = handler(&format!("{record}\n throw IllegalStateException(\"y\")"));
        assert!(lines(&src).is_empty(), "{record}");
    }
}

#[test]
fn a_call_that_does_not_take_the_caught_value_is_not_a_record() {
    for call in [
        "log.error(\"x\", e.message)",
        "log.error(\"x\")",
        "cleanup(e)",
        "other.printStackTrace()",
        "log.notify(e)",
    ] {
        let src = handler(&format!("{call}\n throw IllegalStateException(\"y\")"));
        assert_eq!(lines(&src).len(), 1, "{call}");
    }
}

#[test]
fn a_log_in_a_sibling_branch_is_not_a_record() {
    let src = handler("if (a) { log.error(\"x\", e) } else { throw IllegalStateException(\"y\") }");
    assert_eq!(lines(&src).len(), 1);
}

#[test]
fn a_dominating_log_outside_the_enclosing_branch_still_records() {
    let src = handler("log.error(\"x\", e)\n if (a) { throw IllegalStateException(\"y\") }");
    assert!(lines(&src).is_empty());
}

#[test]
fn a_throw_inside_a_nested_scope_is_not_this_catchs_exit() {
    for body in [
        "val h = { throw IllegalStateException(\"x\") }",
        "fun h() { throw IllegalStateException(\"x\") }",
        "val h = fun() { throw IllegalStateException(\"x\") }",
        "class K { fun m() { throw IllegalStateException(\"x\") } }",
        "val o = object : Runnable { override fun run() { throw IllegalStateException(\"x\") } }",
    ] {
        assert!(lines(&handler(body)).is_empty(), "{body}");
    }
}

#[test]
fn a_nested_function_holding_its_own_catch_is_scanned_against_that_catch() {
    let body =
        "val h = { try { k() } catch (inner: Exception) { throw IllegalStateException(\"x\") } }";
    assert_eq!(lines(&handler(body)).len(), 1);
}

#[test]
fn nested_catch_shadows_the_outer_name() {
    let body = "try { b() } catch (f: Exception) { throw WrapException(\"x\", e) }";
    assert_eq!(lines(&handler(body)).len(), 1);
    let body = "try { b() } catch (f: Exception) { throw WrapException(\"x\", f) }";
    assert!(lines(&handler(body)).is_empty());
}

#[test]
fn a_throw_in_the_try_body_is_not_in_any_catch() {
    assert!(lines("fun f() { try { throw IllegalStateException(\"x\") } catch (e: Exception) { handle(e) } }").is_empty());
}

#[test]
fn a_throw_in_a_try_body_inside_the_catch_is_checked_against_the_catch() {
    let body = "try { b(); throw IllegalStateException(\"x\") } finally { }";
    assert_eq!(lines(&handler(body)).len(), 1);
}

#[test]
fn registers_with_kotlin_language_and_globs() {
    let c = crate::checker::lookup("kotlin-lost-exception-cause").unwrap();
    assert_eq!(c.language(), Some(Language::Kotlin));
    assert_eq!(c.file_globs(), &["**/*.kt", "**/*.kts"]);
}

#[test]
fn short_android_log_levels_record_the_cause() {
    for level in ["Log.i", "Log.v", "Log.d", "Log.w", "Timber.wtf"] {
        let src = handler(&format!(
            "{level}(TAG, \"x\", e)\n throw IllegalStateException(\"y\")"
        ));
        assert!(lines(&src).is_empty(), "{level}");
    }
}

#[test]
fn an_initializer_block_in_a_nested_class_or_object_is_not_this_catchs_exit() {
    assert!(
        lines(&handler(
            "class K { init { throw IllegalStateException(\"x\") } }"
        ))
        .is_empty()
    );
    assert!(
        lines(&handler(
            "val o = object : Runnable { init { throw IllegalStateException(\"x\") } }"
        ))
        .is_empty()
    );
}

#[test]
fn deeper_cause_links_carry_the_caught_value() {
    for arg in ["e.cause?.cause", "e.cause.cause"] {
        let src = handler(&format!("throw WrapException(\"x\", {arg})"));
        assert!(lines(&src).is_empty(), "{arg}");
    }
    assert_eq!(
        lines(&handler("throw WrapException(\"x\", e.message?.cause)")).len(),
        1
    );
    assert_eq!(
        lines(&handler("throw WrapException(\"x\", f.cause.cause)")).len(),
        1
    );
}

#[test]
fn a_throw_in_an_inlined_scope_function_is_this_catchs_exit() {
    for scope in ["run", "x.let", "also", "apply", "with(x)"] {
        let src = handler(&format!("{scope} {{ throw IllegalStateException(\"x\") }}"));
        assert_eq!(lines(&src).len(), 1, "{scope}");
    }
    let src = handler("run { throw IllegalStateException(\"x\", e) }");
    assert!(lines(&src).is_empty());
    let src = handler("launch { throw IllegalStateException(\"x\") }");
    assert!(
        lines(&src).is_empty(),
        "a non-inline lambda is its own scope"
    );
}

#[test]
fn an_underscore_catch_binding_is_not_a_name_to_pass() {
    let src = "fun f() { try { g() } catch (_: Exception) { throw IllegalStateException(\"x\") } }";
    assert!(lines(src).is_empty());
}

#[test]
fn every_logging_name_records_the_cause() {
    for name in [
        "error", "warn", "warning", "info", "debug", "trace", "log", "severe", "fatal",
    ] {
        let src = handler(&format!(
            "log.{name}(\"x\", e)\n throw IllegalStateException(\"y\")"
        ));
        assert!(lines(&src).is_empty(), "{name}");
    }
}

#[test]
fn an_underscore_catch_inside_a_named_catch_is_not_checked_against_the_outer_name() {
    let body = "try { b() } catch (_: Exception) { throw IllegalStateException(\"x\") }";
    assert!(lines(&handler(body)).is_empty());
}

#[test]
fn inline_stdlib_lambdas_that_leave_the_catch_are_its_exit() {
    for scope in ["synchronized(lock)", "x.forEach", "x.use", "repeat(2)"] {
        let src = handler(&format!("{scope} {{ throw IllegalStateException(\"x\") }}"));
        assert_eq!(lines(&src).len(), 1, "{scope}");
    }
}

#[test]
fn a_log_in_the_then_branch_does_not_cover_a_throw_in_the_else_branch() {
    for body in [
        "if (c) log.error(e) else throw IllegalStateException(\"bad\")",
        "if (c) { log.error(e) } else { throw IllegalStateException(\"bad\") }",
    ] {
        assert_eq!(lines(&handler(body)).len(), 1, "{body}");
    }
}

#[test]
fn a_log_before_the_if_still_covers_a_throw_inside_it() {
    let src = handler("log.error(e)\n if (c) { throw IllegalStateException(\"bad\") }");
    assert!(lines(&src).is_empty());
}

#[test]
fn for_each_indexed_and_with_lock_are_inlined_scopes() {
    for scope in ["x.forEachIndexed", "lock.withLock"] {
        let src = handler(&format!("{scope} {{ throw IllegalStateException(\"x\") }}"));
        assert_eq!(lines(&src).len(), 1, "{scope}");
    }
}

#[test]
fn a_conditional_argument_that_carries_the_cause_chains() {
    let t = |arg: &str| handler(&format!("throw AppException(\"x\", {arg})"));
    assert!(lines(&t("if (e is IOException) e else null")).is_empty());
    assert!(lines(&t("if (ok) null else e.cause")).is_empty());
    assert_eq!(lines(&t("if (e is IOException) null else null")).len(), 1);
}

#[test]
fn a_log_that_interpolates_the_caught_value_records_it() {
    let t = |log: &str| handler(&format!("{log}\n throw ServiceException(\"wrap\")"));
    assert!(lines(&t("log.error(\"bad: ${e.message}\")")).is_empty());
    assert_eq!(lines(&t("log.error(\"bad: ${other}\")")).len(), 1);
    assert_eq!(lines(&t("log.error(\"bad: e\")")).len(), 1);
    assert_eq!(lines(&t("notify(\"bad: ${e}\")")).len(), 1);
}

#[test]
fn an_elvis_or_asserted_cause_that_can_yield_the_caught_value_chains_it() {
    assert!(lines(&handler("throw ServiceException(\"x\", e.cause ?: e)")).is_empty());
    assert!(lines(&handler("throw ServiceException(\"x\", other ?: e)")).is_empty());
    assert!(lines(&handler("throw ServiceException(\"x\", e ?: other)")).is_empty());
    assert!(lines(&handler("throw ServiceException(\"x\", e.cause!!)")).is_empty());
    assert_eq!(
        lines(&handler("throw ServiceException(\"x\", a ?: b)")).len(),
        1
    );
}

#[test]
fn a_bare_throwable_wrapper_carries_the_cause() {
    assert!(lines(&handler("throw ServiceException(\"x\", Throwable(e))")).is_empty());
    assert_eq!(
        lines(&handler("throw ServiceException(\"x\", Throwable(\"y\"))")).len(),
        1
    );
}

#[test]
fn a_parenthesised_caught_value_chains_it() {
    assert!(lines(&handler("throw ServiceException(\"x\", ((e)))")).is_empty());
}

#[test]
fn an_alias_declared_after_the_throw_does_not_chain() {
    assert_eq!(
        lines(&handler(
            "if (a) { throw WrapException(\"x\", c) }\n val c = e.cause"
        ))
        .len(),
        1
    );
}

#[test]
fn a_negated_caught_value_is_not_the_value() {
    assert_eq!(
        lines(&handler("throw ServiceException(\"x\", !e)")).len(),
        1
    );
}
