use super::*;
use crate::test_support::check_python_source;

fn lines(src: &str) -> Vec<usize> {
    check_python_source(&PythonLostExceptionCause, src)
        .unwrap()
        .iter()
        .map(|f| f.line)
        .collect()
}

fn handler(body: &str) -> String {
    format!("try:\n    g()\nexcept OSError as e:\n    {body}\n")
}

#[test]
fn flags_message_only_wrap_and_reports_the_raise_line() {
    let src = "def f():\n    try:\n        g()\n    except OSError as e:\n        raise ValueError(f\"wrap: {e}\")\n";
    assert_eq!(lines(src), vec![5]);
}

#[test]
fn flags_dotted_class_and_exception_suffix() {
    assert_eq!(lines(&handler("raise errors.HttpError('x')")).len(), 1);
    assert_eq!(lines(&handler("raise MyException('x')")).len(), 1);
}

#[test]
fn flags_in_an_except_group_handler() {
    let src = "try:\n    g()\nexcept* OSError as e:\n    raise ValueError('x')\n";
    assert_eq!(lines(src).len(), 1);
}

#[test]
fn from_clause_is_never_flagged_including_from_none() {
    assert!(lines(&handler("raise ValueError('x') from e")).is_empty());
    assert!(lines(&handler("raise ValueError('x') from None")).is_empty());
    assert!(lines(&handler("raise ValueError('x') from other")).is_empty());
}

#[test]
fn allows_caught_value_passed_as_argument_keyword_or_container() {
    assert!(lines(&handler("raise WrapError('x', e)")).is_empty());
    assert!(lines(&handler("raise WrapError('x', original=e)")).is_empty());
    assert!(lines(&handler("raise WrapError('x', [e])")).is_empty());
    assert!(lines(&handler("raise WrapError('x', {'err': e})")).is_empty());
    assert!(lines(&handler("raise WrapError('x', (e))")).is_empty());
    assert!(lines(&handler("raise WrapError('x', e.__cause__)")).is_empty());
}

#[test]
fn allows_nested_wrapper_that_carries_the_cause() {
    assert!(lines(&handler("raise OuterError(InnerError('i', e))")).is_empty());
    assert_eq!(
        lines(&handler("raise OuterError(InnerError('i'))")).len(),
        1
    );
    assert_eq!(lines(&handler("raise OuterError(Holder(e))")).len(), 1);
}

#[test]
fn ignores_rethrow_zero_arg_non_call_and_non_exception_classes() {
    assert!(lines(&handler("raise")).is_empty());
    assert!(lines(&handler("raise e")).is_empty());
    assert!(lines(&handler("raise ValueError")).is_empty());
    assert!(lines(&handler("raise ValueError()")).is_empty());
    assert!(lines(&handler("raise Response('x')")).is_empty());
    assert!(lines("def f():\n    raise ValueError('x')\n").is_empty());
}

#[test]
fn handler_without_as_has_nothing_to_pass() {
    assert!(lines("try:\n    g()\nexcept OSError:\n    raise ValueError('x')\n").is_empty());
}

#[test]
fn follows_local_alias_of_the_caught_value() {
    let src = handler("c = e.__cause__\n    raise WrapError('x', c)");
    assert!(lines(&src).is_empty());
    let src = handler("c = 1\n    raise WrapError('x', c)");
    assert_eq!(lines(&src).len(), 1);
}

#[test]
fn a_logging_call_before_the_raise_records_the_cause() {
    for record in [
        "log.error('x', e)",
        "logger.warning('x', exc_info=True)",
        "logging.exception('x')",
        "logger.exception('x')",
        "traceback.print_exc()",
        "traceback.print_exception(e)",
    ] {
        let src = handler(&format!("{record}\n    raise ValueError('y')"));
        assert!(lines(&src).is_empty(), "{record}");
    }
}

#[test]
fn a_call_that_does_not_take_the_caught_value_is_not_a_record() {
    for call in [
        "log.error('x', e.args)",
        "log.error('x')",
        "cleanup(e)",
        "log.exception_free('x')",
    ] {
        let src = handler(&format!("{call}\n    raise ValueError('y')"));
        assert_eq!(lines(&src).len(), 1, "{call}");
    }
}

#[test]
fn a_log_in_a_sibling_branch_is_not_a_record() {
    let src = handler("if a:\n        log.error('x', e)\n    else:\n        raise ValueError('y')");
    assert_eq!(lines(&src).len(), 1);
}

#[test]
fn a_dominating_log_outside_the_enclosing_branch_still_records() {
    let src = handler("log.error('x', e)\n    if a:\n        raise ValueError('y')");
    assert!(lines(&src).is_empty());
}

#[test]
fn a_raise_inside_a_nested_scope_is_not_this_handlers_exit() {
    for body in [
        "def h():\n        raise ValueError('x')",
        "class K:\n        def m(self):\n            raise ValueError('x')",
    ] {
        assert!(lines(&handler(body)).is_empty(), "{body}");
    }
}

#[test]
fn a_nested_function_holding_its_own_handler_is_scanned_against_that_handler() {
    let body = "def h():\n        try:\n            k()\n        except KeyError as inner:\n            raise ValueError('x')";
    assert_eq!(lines(&handler(body)).len(), 1);
}

#[test]
fn nested_handler_shadows_the_outer_name() {
    let body = "try:\n        b()\n    except KeyError as f:\n        raise WrapError('x', e)";
    assert_eq!(lines(&handler(body)).len(), 1);
    let body = "try:\n        b()\n    except KeyError as f:\n        raise WrapError('x', f)";
    assert!(lines(&handler(body)).is_empty());
}

#[test]
fn a_raise_in_the_try_body_is_not_in_any_handler() {
    let src = "try:\n    raise ValueError('x')\nexcept OSError as e:\n    handle(e)\n";
    assert!(lines(src).is_empty());
}

#[test]
fn a_raise_in_a_try_body_inside_the_handler_is_checked_against_the_handler() {
    let body = "try:\n        b()\n        raise ValueError('x')\n    finally:\n        pass";
    assert_eq!(lines(&handler(body)).len(), 1);
}

#[test]
fn registers_with_python_language_and_glob() {
    let c = crate::checker::lookup("python-lost-exception-cause").unwrap();
    assert_eq!(c.language(), Some(Language::Python));
    assert_eq!(c.file_globs(), &["**/*.py"]);
}

#[test]
fn allows_e_dunder_context() {
    assert!(lines(&handler("raise WrapError('x', e.__context__)")).is_empty());
    assert_eq!(
        lines(&handler("raise WrapError('x', e.__traceback__)")).len(),
        1
    );
}

#[test]
fn a_raise_in_a_class_body_is_not_this_handlers_exit() {
    assert!(lines(&handler("class K:\n        raise ValueError('x')")).is_empty());
}

#[test]
fn a_nested_handler_without_as_has_nothing_to_pass_and_is_not_checked() {
    let body = "try:\n        b()\n    except KeyError:\n        raise ValueError('x')";
    assert!(lines(&handler(body)).is_empty());
}

#[test]
fn every_logging_name_records_the_cause() {
    for name in [
        "error", "warning", "warn", "info", "debug", "critical", "fatal", "log",
    ] {
        let src = handler(&format!("log.{name}('x', e)\n    raise ValueError('y')"));
        assert!(lines(&src).is_empty(), "{name}");
    }
}

#[test]
fn format_exception_records_only_when_it_takes_the_caught_value() {
    let src = handler("traceback.format_exception(e)\n    raise ValueError('y')");
    assert!(lines(&src).is_empty());
    let src = handler("traceback.format_exception(other)\n    raise ValueError('y')");
    assert_eq!(lines(&src).len(), 1);
}

#[test]
fn exc_info_keyword_records_for_every_logging_name() {
    let src = handler("log.debug('x', exc_info=True)\n    raise ValueError('y')");
    assert!(lines(&src).is_empty());
    let src = handler("log.debug('x', stack_info=True)\n    raise ValueError('y')");
    assert_eq!(lines(&src).len(), 1);
}

#[test]
fn set_tuple_and_splat_containers_carry_the_caught_value() {
    for arg in ["{e}", "(e,)", "*[e]", "*e", "**e", "**{'k': e}"] {
        let src = handler(&format!("raise WrapError('x', {arg})"));
        assert!(lines(&src).is_empty(), "{arg}");
    }
    assert_eq!(lines(&handler("raise WrapError('x', {1})")).len(), 1);
}

#[test]
fn a_log_in_the_if_branch_does_not_cover_a_raise_in_the_else_branch() {
    let src = "try:\n    g()\nexcept OSError as e:\n    if c:\n        log.error(e)\n    else:\n        raise AppError(\"bad\")\n";
    assert_eq!(lines(src), vec![7]);
}

#[test]
fn a_conditional_argument_that_carries_the_cause_chains() {
    let r = |arg: &str| handler(&format!("raise ConfigError('x', cause={arg})"));
    assert!(lines(&r("e if e.errno else None")).is_empty());
    assert!(lines(&r("None if ok else e")).is_empty());
    assert_eq!(lines(&r("None if e else None")).len(), 1);
}

#[test]
fn a_log_that_interpolates_the_caught_value_records_it() {
    let t = |log: &str| handler(&format!("{log}\n    raise ConfigError('x')"));
    assert!(lines(&t("logger.error(f'bad {e}')")).is_empty());
    assert_eq!(lines(&t("logger.error(f'bad {other}')")).len(), 1);
    assert_eq!(lines(&t("logger.error('bad e')")).len(), 1);
    assert_eq!(lines(&t("notify(f'bad {e}')")).len(), 1);
}

#[test]
fn a_container_alias_of_the_caught_value_carries_the_cause() {
    let src = handler("errors = [e]\n    raise ConfigError('x', errors)");
    assert!(lines(&src).is_empty());
    let src = handler("errors = [other]\n    raise ConfigError('x', errors)");
    assert_eq!(lines(&src).len(), 1);
}

#[test]
fn a_fallback_expression_that_can_yield_the_caught_value_chains_it() {
    assert!(lines(&handler("raise ConfigError('m', e.__cause__ or e)")).is_empty());
    assert!(lines(&handler("raise ConfigError('m', other or e)")).is_empty());
    assert!(lines(&handler("raise ConfigError('m', e or other)")).is_empty());
    assert!(lines(&handler("raise ConfigError('m', ok and e)")).is_empty());
    assert_eq!(
        lines(&handler("raise ConfigError('m', e and other)")).len(),
        1,
        "`e and other` yields `other` once `e` is truthy"
    );
    assert_eq!(lines(&handler("raise ConfigError('m', a or b)")).len(), 1);
}

#[test]
fn an_alias_assigned_after_the_raise_does_not_chain() {
    let src = "try:\n    g()\nexcept OSError as e:\n    if a:\n        raise WrapError('x', c)\n    c = e\n";
    assert_eq!(lines(src).len(), 1);
}
