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
        "syntax-rules-conditional",
        Column::TypeScript,
        conditional_typescript,
    ),
    (
        "syntax-rules-conditional",
        Column::JavaScript,
        conditional_javascript,
    ),
    (
        "syntax-rules-conditional",
        Column::Python,
        conditional_python,
    ),
    ("syntax-rules-conditional", Column::Java, conditional_java),
    (
        "syntax-rules-conditional",
        Column::Kotlin,
        conditional_kotlin,
    ),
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
    (
        "lost-exception-cause",
        Column::TypeScript,
        lost_cause_typescript,
    ),
    (
        "lost-exception-cause",
        Column::JavaScript,
        lost_cause_javascript,
    ),
    ("lost-exception-cause", Column::Python, lost_cause_python),
    ("lost-exception-cause", Column::Kotlin, lost_cause_kotlin),
    (
        "error-context",
        Column::TypeScript,
        error_context_typescript,
    ),
    (
        "error-context",
        Column::JavaScript,
        error_context_javascript,
    ),
    ("error-context", Column::Python, error_context_python),
    ("error-context", Column::Kotlin, error_context_kotlin),
    ("sentinel-return", Column::TypeScript, sentinel_typescript),
    ("sentinel-return", Column::JavaScript, sentinel_javascript),
    ("sentinel-return", Column::Python, sentinel_python),
    ("sentinel-return", Column::Java, sentinel_java),
    ("sentinel-return", Column::Kotlin, sentinel_kotlin),
    ("split-loop", Column::TypeScript, split_loop_typescript),
    ("split-loop", Column::JavaScript, split_loop_javascript),
    (
        "file-complexity",
        Column::TypeScript,
        file_complexity_typescript,
    ),
    (
        "file-complexity",
        Column::JavaScript,
        file_complexity_javascript,
    ),
    ("file-complexity", Column::Python, file_complexity_python),
    ("file-complexity", Column::Java, file_complexity_java),
    ("file-complexity", Column::Kotlin, file_complexity_kotlin),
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
    (
        "bulk-fetch-linear-scan",
        Column::TypeScript,
        bulk_fetch_typescript,
    ),
    (
        "bulk-fetch-linear-scan",
        Column::JavaScript,
        bulk_fetch_javascript,
    ),
    ("bulk-fetch-linear-scan", Column::Python, bulk_fetch_python),
    ("split-loop", Column::Python, split_loop_python),
    ("split-loop", Column::Java, split_loop_java),
    ("split-loop", Column::Kotlin, split_loop_kotlin),
    (
        "primitive-obsession",
        Column::TypeScript,
        primitive_obsession_typescript,
    ),
    (
        "primitive-obsession",
        Column::Java,
        primitive_obsession_java,
    ),
    (
        "primitive-obsession",
        Column::Kotlin,
        primitive_obsession_kotlin,
    ),
    ("bulk-fetch-linear-scan", Column::Java, bulk_fetch_java),
    ("bulk-fetch-linear-scan", Column::Kotlin, bulk_fetch_kotlin),
    ("api-compat", Column::Java, api_compat_java),
    ("api-compat", Column::Kotlin, api_compat_kotlin),
    ("feature-envy", Column::TypeScript, feature_envy_typescript),
    ("feature-envy", Column::JavaScript, feature_envy_javascript),
    ("feature-envy", Column::Java, feature_envy_java),
    ("feature-envy", Column::Kotlin, feature_envy_kotlin),
    ("god-class", Column::TypeScript, god_class_typescript),
    ("god-class", Column::JavaScript, god_class_javascript),
    ("god-class", Column::Java, god_class_java),
    ("god-class", Column::Kotlin, god_class_kotlin),
];

/// The committed `testdata/language-parity-model` fixture through the architecture dispatch.
fn model_fixture(engine: &str, column: Column) -> usize {
    let files = super::model_fixtures::fixture(engine, column).expect("fixture dir exists");
    super::model_fixtures::finding_count(engine, &files, &crate::config::default_checks())
}

fn feature_envy_typescript() -> usize {
    model_fixture("feature-envy", Column::TypeScript)
}

fn feature_envy_javascript() -> usize {
    model_fixture("feature-envy", Column::JavaScript)
}

fn feature_envy_java() -> usize {
    model_fixture("feature-envy", Column::Java)
}

fn feature_envy_kotlin() -> usize {
    model_fixture("feature-envy", Column::Kotlin)
}

fn god_class_typescript() -> usize {
    model_fixture("god-class", Column::TypeScript)
}

fn god_class_javascript() -> usize {
    model_fixture("god-class", Column::JavaScript)
}

fn god_class_java() -> usize {
    model_fixture("god-class", Column::Java)
}

fn god_class_kotlin() -> usize {
    model_fixture("god-class", Column::Kotlin)
}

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

const JS_LOST_CAUSE: &str = "try { g(); } catch (e) { throw new Error('wrap'); }";

fn lost_cause_typescript() -> usize {
    run(
        "typescript-lost-exception-cause",
        check_typescript_source,
        JS_LOST_CAUSE,
    )
}

fn lost_cause_javascript() -> usize {
    run(
        "javascript-lost-exception-cause",
        check_javascript_source,
        JS_LOST_CAUSE,
    )
}

fn lost_cause_python() -> usize {
    let src = "try:\n    g()\nexcept OSError as e:\n    raise ValueError('wrap')\n";
    run("python-lost-exception-cause", check_python_source, src)
}

fn lost_cause_kotlin() -> usize {
    let src =
        "fun f() { try { g() } catch (e: Exception) { throw IllegalStateException(\"wrap\") } }";
    run("kotlin-lost-exception-cause", check_kotlin_source, src)
}

fn ignored_error_kotlin() -> usize {
    let src = "fun f() { try { g() } catch (e: Exception) { } }";
    run("kotlin-ignored-error", check_kotlin_source, src)
}

const JS_BARE_RETHROW: &str = "function g() { try { a(); } catch (e) { throw new Error('ctx', { cause: e }); } }\ntry { b(); } catch (e) { throw e; }";

fn error_context_typescript() -> usize {
    run(
        "typescript-error-context",
        check_typescript_source,
        JS_BARE_RETHROW,
    )
}

fn error_context_javascript() -> usize {
    run(
        "javascript-error-context",
        check_javascript_source,
        JS_BARE_RETHROW,
    )
}

fn error_context_python() -> usize {
    let src = "try:\n    g()\nexcept ValueError as e:\n    raise X(str(e))\n";
    run("python-error-context", check_python_source, src)
}

fn error_context_kotlin() -> usize {
    let src = "fun g() { try { a() } catch (e: Exception) { throw X(\"ctx\", e) } }\nfun f() { try { b() } catch (e: Exception) { throw e } }";
    run("kotlin-error-context", check_kotlin_source, src)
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

const JS_SPLIT_LOOP: &str =
    "function f(xs) { let a = 0, b = 0; for (const v of xs) { a += v; b += g(); } }";

fn split_loop_typescript() -> usize {
    run(
        "split-loop-typescript",
        check_typescript_source,
        JS_SPLIT_LOOP,
    )
}

fn split_loop_javascript() -> usize {
    run(
        "split-loop-javascript",
        check_javascript_source,
        JS_SPLIT_LOOP,
    )
}

const JS_BULK_SCAN: &str = "function f(id) { return listUsers().find(u => u.id === id); }";

fn bulk_fetch_typescript() -> usize {
    run(
        "bulk-fetch-linear-scan-typescript",
        check_typescript_source,
        JS_BULK_SCAN,
    )
}

fn bulk_fetch_javascript() -> usize {
    run(
        "bulk-fetch-linear-scan-javascript",
        check_javascript_source,
        JS_BULK_SCAN,
    )
}

fn bulk_fetch_python() -> usize {
    let src = "def f(id):\n    return next((u for u in list_users() if u.id == id), None)\n";
    run("bulk-fetch-linear-scan-python", check_python_source, src)
}

fn split_loop_python() -> usize {
    let src = "def f():\n    a = 0\n    b = []\n    for _ in range(3):\n        a += g()\n        b.append(h())\n";
    run("split-loop-python", check_python_source, src)
}

fn split_loop_java() -> usize {
    let src = "class A { void f() {\n  int a = 0;\n  long b = 0;\n  for (int i = 0; i < 3; i++) {\n    a += g();\n    b += h();\n  }\n} }\n";
    run("split-loop-java", check_java_source, src)
}

fn split_loop_kotlin() -> usize {
    let src = "fun f() {\n  var a = 0\n  var b = 0L\n  while (more()) {\n    a += g()\n    b += h()\n  }\n}\n";
    run("split-loop-kotlin", check_kotlin_source, src)
}

fn bulk_fetch_java() -> usize {
    let src = "class A { User f(String id) { return repo.listUsers().stream().filter(u -> u.id == id).findFirst().get(); } }";
    run("bulk-fetch-linear-scan-java", check_java_source, src)
}

fn bulk_fetch_kotlin() -> usize {
    let src = "fun f(id: String) = repo.listUsers().first { it.id == id }";
    run("bulk-fetch-linear-scan-kotlin", check_kotlin_source, src)
}

fn sentinel_kotlin() -> usize {
    let src = "fun f(): Int { try { g() } catch (e: Exception) { return -1 }; return 0 }";
    run("sentinel-return-kotlin", check_kotlin_source, src)
}

/// The conditional smells are off by default for these languages, so the fixture opts in. A cell
/// passes only when both rules fire, so neither can regress unseen.
fn run_conditional(
    name: &str,
    check: fn(&dyn crate::checker::Checker, &str) -> anyhow::Result<Vec<Finding>>,
    src: &str,
) -> usize {
    let base = crate::checker::lookup(name).expect("checker registered");
    let options =
        serde_json::json!({"enable_rules": ["consolidate-conditional", "remove-control-flag"]});
    let checker = base
        .configure(&options)
        .expect("options")
        .expect("configured");
    let findings = check(checker.as_ref(), src).expect("checker runs");
    let fired = |rule: &str| {
        findings
            .iter()
            .filter(|f| f.message.starts_with(&format!("[{rule}]")))
            .count()
    };
    fired("consolidate-conditional").min(fired("remove-control-flag"))
}

const JS_CONDITIONAL: &str = "function f(a, b) { if (a) { return 1; } if (b) { return 1; } let d = false; while (!d) { if (g()) { d = true; } } return 0; }";

fn conditional_typescript() -> usize {
    run_conditional(
        "syntax-rules-typescript",
        check_typescript_source,
        JS_CONDITIONAL,
    )
}

fn conditional_javascript() -> usize {
    run_conditional(
        "syntax-rules-javascript",
        check_javascript_source,
        JS_CONDITIONAL,
    )
}

fn conditional_python() -> usize {
    let src = "def f(a, b):\n    if a:\n        return 1\n    if b:\n        return 1\n    d = False\n    while not d:\n        if g():\n            d = True\n    return 0\n";
    run_conditional("syntax-rules-python", check_python_source, src)
}

fn conditional_java() -> usize {
    let src = "class A { int f(boolean a, boolean b) { if (a) { return 1; } if (b) { return 1; } boolean d = false; while (!d) { if (g()) { d = true; } } return 0; } }";
    run_conditional("syntax-rules-java", check_java_source, src)
}

fn conditional_kotlin() -> usize {
    let src = "fun f(a: Boolean, b: Boolean): Int {\n  if (a) { return 1 }\n  if (b) { return 1 }\n  var d = false\n  while (!d) {\n    if (g()) { d = true }\n  }\n  return 0\n}\n";
    run_conditional("syntax-rules-kotlin", check_kotlin_source, src)
}

/// Three functions of complexity 11 (ten `if`s each), the aggregate's minimum.
fn three_complex(branch: &str, wrap: fn(&str, &str) -> String) -> String {
    ["a", "b", "c"]
        .iter()
        .map(|name| wrap(name, &branch.repeat(10)))
        .collect()
}

fn file_complexity_typescript() -> usize {
    let src = three_complex("if (a) { }\n", |n, b| {
        format!("function {n}(a) {{\n{b}}}\n")
    });
    run("file-complexity-typescript", check_typescript_source, &src)
}

fn file_complexity_javascript() -> usize {
    let src = three_complex("if (a) { }\n", |n, b| {
        format!("function {n}(a) {{\n{b}}}\n")
    });
    run("file-complexity-javascript", check_javascript_source, &src)
}

fn file_complexity_python() -> usize {
    let src = three_complex("    if a: pass\n", |n, b| {
        format!("def {n}(a):\n{b}    return 0\n")
    });
    run("file-complexity-python", check_python_source, &src)
}

fn file_complexity_java() -> usize {
    let src = three_complex("if (a) { }\n", |n, b| {
        format!("class {n} {{ void m(boolean a) {{\n{b}}} }}\n")
    });
    run("file-complexity-java", check_java_source, &src)
}

fn file_complexity_kotlin() -> usize {
    let src = three_complex("if (a) { }\n", |n, b| {
        format!("fun {n}(a: Boolean) {{\n{b}}}\n")
    });
    run("file-complexity-kotlin", check_kotlin_source, &src)
}

fn primitive_obsession_typescript() -> usize {
    run(
        "primitive-obsession-typescript",
        check_typescript_source,
        "function f(name: string, email: string) {}",
    )
}

fn primitive_obsession_java() -> usize {
    run(
        "primitive-obsession-java",
        check_java_source,
        "class A { void m(String name, String email) {} }",
    )
}

fn primitive_obsession_kotlin() -> usize {
    run(
        "primitive-obsession-kotlin",
        check_kotlin_source,
        "fun f(name: String, email: String) {}",
    )
}

/// api-compat diffs against the git baseline, so the fixture commits `before` and runs on `after`.
fn api_compat_change(name: &str, file: &str, before: &str, after: &str) -> usize {
    let dir = crate::test_dir::TestDir::new("kibitzer-parity-apicompat-");
    let git = |args: &[&str]| {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@t"];
        let mut cmd = crate::git_cmd::git_command(&dir);
        cmd.args(identity)
            .args(["-c", "commit.gpgsign=false"])
            .args(args);
        let out = crate::git_cmd::bounded_output(cmd, crate::git_cmd::BASELINE_TIMEOUT);
        assert!(out.is_some_and(|o| o.status.success()), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.join(file), before).expect("write base");
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "base"]);
    std::fs::write(dir.join(file), after).expect("write head");
    crate::checker::run_checker_configured(name, &dir.join(file), after, None)
        .expect("checker runs")
        .len()
}

fn api_compat_java() -> usize {
    api_compat_change(
        "api-compat-java",
        "Svc.java",
        "public class Svc { public int f(int a) { return a; } }\n",
        "public class Svc { public int f(int a, int b) { return a; } }\n",
    )
}

fn api_compat_kotlin() -> usize {
    api_compat_change(
        "api-compat-kotlin",
        "Svc.kt",
        "class Svc { fun f(a: Int): Int = a }\n",
        "class Svc { fun f(a: Int, b: Int): Int = a }\n",
    )
}
