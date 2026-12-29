//! `LANG_FIXTURES`: one positive fixture per `Supported` cell a project PR adds (`new_cell`),
//! so the guard proves the cell fires instead of trusting its classification. Day-one cells
//! are proven by the registry; the entries below show the harness on one cell per language.

use super::Column;
use crate::checker::Finding;
use crate::test_support::{
    check_go_source, check_java_source, check_javascript_source, check_kotlin_source,
    check_python_source, check_typescript_source,
};

pub(super) type Fixture = fn() -> usize;

/// `(family key, column, fixture)`; the fixture returns the finding count (0 fails the guard).
pub(super) static LANG_FIXTURES: &[(&str, Column, Fixture)] = &[
    ("ignored-error", Column::Go, go_ignored_error),
    (
        "ignored-error",
        Column::TypeScript,
        ignored_error_typescript,
    ),
    (
        "ignored-error",
        Column::JavaScript,
        ignored_error_javascript,
    ),
    ("ignored-error", Column::Python, ignored_error_python),
    ("ignored-error", Column::Kotlin, ignored_error_kotlin),
    ("sentinel-return", Column::TypeScript, sentinel_typescript),
    ("sentinel-return", Column::JavaScript, sentinel_javascript),
    ("sentinel-return", Column::Python, sentinel_python),
    ("sentinel-return", Column::Java, sentinel_java),
    ("sentinel-return", Column::Kotlin, sentinel_kotlin),
    (
        "test-no-assertion",
        Column::TypeScript,
        test_no_assertion_typescript,
    ),
    (
        "test-no-assertion",
        Column::JavaScript,
        test_no_assertion_javascript,
    ),
    ("test-no-assertion", Column::Java, test_no_assertion_java),
];

fn run(
    name: &str,
    check: fn(&dyn crate::checker::Checker, &str) -> anyhow::Result<Vec<Finding>>,
    src: &str,
) -> usize {
    let checker = crate::checker::lookup(name).expect("checker registered");
    check(checker.as_ref(), src).expect("checker runs").len()
}

fn go_ignored_error() -> usize {
    let src = "package main\nfunc f() (int, error) { return 0, nil }\nfunc g() {\n\tresult, _ := f()\n\t_ = result\n}\n";
    run("go-ignored-error", check_go_source, src)
}

const JS_EMPTY_CATCH: &str = "try { g(); } catch (e) {}";

fn ignored_error_typescript() -> usize {
    run(
        "typescript-ignored-error",
        check_typescript_source,
        JS_EMPTY_CATCH,
    )
}

fn ignored_error_javascript() -> usize {
    run(
        "javascript-ignored-error",
        check_javascript_source,
        JS_EMPTY_CATCH,
    )
}

fn ignored_error_python() -> usize {
    let src = "try:\n    g()\nexcept Exception:\n    pass\n";
    run("python-ignored-error", check_python_source, src)
}

fn ignored_error_kotlin() -> usize {
    let src = "fun f() { try { g() } catch (e: Exception) { } }";
    run("kotlin-ignored-error", check_kotlin_source, src)
}

const JS_SENTINEL: &str = "function f() { try { g(); } catch (e) { return -1; } return 0; }";

fn sentinel_typescript() -> usize {
    run(
        "sentinel-return-typescript",
        check_typescript_source,
        JS_SENTINEL,
    )
}

fn sentinel_javascript() -> usize {
    run(
        "sentinel-return-javascript",
        check_javascript_source,
        JS_SENTINEL,
    )
}

fn sentinel_python() -> usize {
    let src = "def f():\n    try:\n        g()\n    except ValueError:\n        return -1\n    return 0\n";
    run("sentinel-return-python", check_python_source, src)
}

fn sentinel_java() -> usize {
    let src = "class A { int f() { try { g(); } catch (Exception e) { return -1; } return 0; } }";
    run("sentinel-return-java", check_java_source, src)
}

/// The test checks skip a path that is not a test file, so these take a real test file name.
fn run_test_file(name: &str, file: &str, src: &str) -> usize {
    let checker = crate::checker::lookup(name).expect("checker registered");
    crate::checker::run_checker_with_cache(
        checker.as_ref(),
        std::path::Path::new(file),
        src,
        &crate::checker::GrammarCache::new(),
    )
    .expect("checker runs")
    .len()
}

const JS_EMPTY_TEST: &str = "it('adds', () => { add(1, 2); });";

fn test_no_assertion_typescript() -> usize {
    run_test_file("test-no-assertion-typescript", "a.test.ts", JS_EMPTY_TEST)
}

fn test_no_assertion_javascript() -> usize {
    run_test_file("test-no-assertion-javascript", "a.test.js", JS_EMPTY_TEST)
}

fn test_no_assertion_java() -> usize {
    run_test_file(
        "test-no-assertion-java",
        "ATest.java",
        "class ATest {\n  @Test\n  void adds() { add(1, 2); }\n}\n",
    )
}

fn sentinel_kotlin() -> usize {
    let src = "fun f(): Int { try { g() } catch (e: Exception) { return -1 }; return 0 }";
    run("sentinel-return-kotlin", check_kotlin_source, src)
}
