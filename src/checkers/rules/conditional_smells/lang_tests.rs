//! TypeScript, JavaScript, Python, Java and Kotlin arms of the conditional smells.

use super::*;
use crate::test_support::{
    check_java_source, check_javascript_source, check_kotlin_source, check_python_source,
    check_typescript_source,
};

fn grammar(lang: Language) -> tree_sitter::Language {
    match lang {
        Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        Language::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        Language::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
        Language::Python => tree_sitter_python::LANGUAGE.into(),
        Language::Java => tree_sitter_java::LANGUAGE.into(),
        Language::Kotlin => tree_sitter_kotlin_ng::LANGUAGE.into(),
        other => panic!("no grammar for {other:?}"),
    }
}

fn findings(lang: Language, src: &str, rule: &str) -> Vec<Finding> {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&grammar(lang)).expect("grammar");
    let tree = parser.parse(src, None).expect("parse");
    let cfg = lang_config(lang);
    let mut out = Vec::new();
    walk_conditional_smells(
        tree.root_node(),
        &cfg,
        spec_for(lang).expect("spec"),
        src.as_bytes(),
        false,
        &mut out,
    );
    out.retain(|f| f.message.contains(&format!("[{rule}]")));
    out
}

fn flag(lang: Language, src: &str) -> usize {
    findings(lang, src, "remove-control-flag").len()
}

fn consolidate(lang: Language, src: &str) -> usize {
    findings(lang, src, "consolidate-conditional").len()
}

use Language::{Java, JavaScript, Kotlin, Python, Tsx, TypeScript};

const JS_LANGS: [Language; 3] = [TypeScript, Tsx, JavaScript];

#[test]
fn consolidate_should_fire_when_two_guards_return_the_same_value() {
    let js = "function f(x) { if (x > 10) { return true; } if (x < -10) { return true; } return false; }";
    let braceless =
        "function f(x) { if (x > 10) return true; if (x < -10) return true; return false; }";
    for lang in JS_LANGS {
        assert_eq!(consolidate(lang, js), 1, "{lang:?}");
        assert_eq!(consolidate(lang, braceless), 1, "{lang:?} brace-less");
    }
    let py = "def f(x):\n    if x > 10:\n        return True\n    if x < -10:\n        return True\n    return False\n";
    assert_eq!(consolidate(Python, py), 1);
    let java = "class A { boolean f(int x) { if (x > 10) { return true; } if (x < -10) return true; return false; } }";
    assert_eq!(consolidate(Java, java), 1);
    let kt = "fun f(x: Int): Boolean {\n  if (x > 10) { return true }\n  if (x < -10) return true\n  return false\n}\n";
    assert_eq!(consolidate(Kotlin, kt), 1);
}

#[test]
fn consolidate_should_report_the_first_line_of_a_run_of_three_once() {
    let js = "function f(a, b, c) {\n  if (a) { return 0; }\n  if (b) { return 0; }\n  if (c) { return 0; }\n  return 1;\n}";
    let f = findings(TypeScript, js, "consolidate-conditional");
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].line, 2);
    assert!(f[0].message.contains("3 consecutive"));
}

#[test]
fn consolidate_should_not_fire_for_else_calls_commented_or_different_returns() {
    let cases: [(Language, &str); 5] = [
        (
            TypeScript,
            "function f(a, b) { if (a) { return 1; } else { g(); } if (b) { return 1; } }",
        ),
        (
            TypeScript,
            "function f(a, b) { if (ok(a)) { return 1; } if (ok(b)) { return 1; } }",
        ),
        (
            TypeScript,
            "function f(a, b) { if (a) { return 1; } if (b) { return 2; } }",
        ),
        (
            TypeScript,
            "function f(a, b) {\n if (a) { return 1; }\n // b is special\n if (b) { return 1; }\n}",
        ),
        (
            TypeScript,
            "function f(err) { if (err) { return err; } if (err) { return err; } }",
        ),
    ];
    for (lang, src) in cases {
        assert_eq!(consolidate(lang, src), 0, "{src}");
    }
    let py = "def f(a, b):\n    if a:\n        return 1\n    elif b:\n        return 1\n    if b:\n        return 1\n";
    assert_eq!(consolidate(Python, py), 0, "an elif chain is not a run");
    let java = "class A { int f(boolean a, boolean b) { if (a) { return 1; } else { g(); } if (b) { return 1; } return 0; } }";
    assert_eq!(consolidate(Java, java), 0);
    let java_call = "class A { int f(int a, int b) { if (ok(a)) { return 1; } if (ok(b)) { return 1; } return 0; } }";
    assert_eq!(consolidate(Java, java_call), 0);
    let kt = "fun f(a: Boolean, b: Boolean): Int {\n  if (a) { return 1 } else { g() }\n  if (b) { return 1 }\n  return 0\n}\n";
    assert_eq!(consolidate(Kotlin, kt), 0, "an else branch is not a guard");
    let kt_diff = "fun f(a: Boolean, b: Boolean): Int {\n  if (a) { return 1 }\n  if (b) { return 2 }\n  return 0\n}\n";
    assert_eq!(consolidate(Kotlin, kt_diff), 0);
}

#[test]
fn control_flag_should_fire_when_bool_only_exits_the_loop() {
    let js = "function f() { let done = false; while (!done) { if (x()) { done = true; } } }";
    let js_break =
        "function f() { let done = false; while (!done) { if (x()) { done = true; break; } } }";
    let js_for = "function f() { let done = false; for (let i = 0; !done; i++) { if (x(i)) { done = true; } } }";
    for lang in JS_LANGS {
        assert_eq!(flag(lang, js), 1, "{lang:?}");
        assert_eq!(flag(lang, js_break), 1, "{lang:?} break");
        assert_eq!(flag(lang, js_for), 1, "{lang:?} for");
    }
    let py = "def f():\n    done = False\n    while not done:\n        if x():\n            done = True\n";
    assert_eq!(flag(Python, py), 1);
    let py_annotated = "def f():\n    done: bool = False\n    while not done:\n        if x():\n            done = True\n            continue\n";
    assert_eq!(flag(Python, py_annotated), 1);
    let java = "class A { void f() { boolean done = false; while (!done) { if (x()) { done = true; } } } }";
    assert_eq!(flag(Java, java), 1);
    let kt = "fun f() {\n  var done = false\n  while (!done) {\n    if (x()) {\n      done = true\n    }\n  }\n}\n";
    assert_eq!(flag(Kotlin, kt), 1);
    let kt_break = "fun f() {\n  var done: Boolean = false\n  while (!done) {\n    if (x()) {\n      done = true\n      break\n    }\n  }\n}\n";
    assert_eq!(flag(Kotlin, kt_break), 1);
}

#[test]
fn control_flag_should_not_fire_when_the_flag_is_read_elsewhere_or_reset() {
    let read_after = "function f() { let done = false; while (!done) { if (x()) { done = true; } } return done; }";
    let read_inside =
        "function f() { let done = false; while (!done) { if (done) { g(); } done = true; } }";
    let reset = "function f() { let again = false; while (!again) { again = false; if (x()) { again = true; } } }";
    let code_after =
        "function f() { let done = false; while (!done) { if (x()) { done = true; } g(); } }";
    let in_switch =
        "function f() { let done = false; while (!done) { switch (y) { case 1: done = true; } } }";
    let captured =
        "function f() { let done = false; while (!done) { run(() => { done = true; }); } }";
    let labeled = "function f() { let done = false; outer: while (!done) { while (z) { done = true; break outer; } } }";
    for src in [
        read_after,
        read_inside,
        reset,
        code_after,
        in_switch,
        captured,
        labeled,
    ] {
        for lang in JS_LANGS {
            assert_eq!(flag(lang, src), 0, "{lang:?}: {src}");
        }
    }
}

#[test]
fn control_flag_should_not_fire_for_python_attributes_range_loops_or_post_loop_reads() {
    let attr = "def f(self):\n    done = False\n    while not self.done:\n        if x():\n            done = True\n";
    assert_eq!(flag(Python, attr), 0, "`self.done` is not the local");
    let for_loop = "def f(items):\n    done = False\n    for i in items:\n        if x(i):\n            done = True\n";
    assert_eq!(flag(Python, for_loop), 0);
    let after = "def f():\n    done = False\n    while not done:\n        if x():\n            done = True\n    return done\n";
    assert_eq!(flag(Python, after), 0);
    let reset = "def f():\n    done = False\n    while not done:\n        done = False\n        if x():\n            done = True\n";
    assert_eq!(flag(Python, reset), 0);
    let nested = "def f():\n    done = False\n    def g():\n        nonlocal done\n        done = True\n    while not done:\n        g()\n";
    assert_eq!(flag(Python, nested), 0, "written from a nested function");
}

#[test]
fn control_flag_should_not_fire_for_java_lambda_capture_or_inner_loop_write() {
    let lambda = "class A { void f() { boolean done = false; while (!done) { run(() -> { done = true; }); } } }";
    assert_eq!(flag(Java, lambda), 0);
    let switch = "class A { void f(int y) { boolean done = false; while (!done) { switch (y) { case 1: done = true; } } } }";
    assert_eq!(flag(Java, switch), 0);
    let method_named_done = "class A { void f() { boolean done = false; while (!obj.done()) { if (x()) { done = true; } } } }";
    assert_eq!(
        flag(Java, method_named_done),
        0,
        "`obj.done()` is a method, not the local"
    );
}

#[test]
fn control_flag_should_not_fire_for_kotlin_non_literal_writes_and_post_loop_reads() {
    let value = "fun f() {\n  var done = false\n  while (!done) {\n    if (x()) {\n      done = y()\n    }\n  }\n}\n";
    assert_eq!(flag(Kotlin, value), 0);
    let after = "fun f(): Boolean {\n  var done = false\n  while (!done) {\n    if (x()) {\n      done = true\n    }\n  }\n  return done\n}\n";
    assert_eq!(flag(Kotlin, after), 0);
    let code_after = "fun f() {\n  var done = false\n  while (!done) {\n    if (x()) {\n      done = true\n    }\n    g()\n  }\n}\n";
    assert_eq!(flag(Kotlin, code_after), 0);
    let lambda =
        "fun f() {\n  var done = false\n  while (!done) {\n    run { done = true }\n  }\n}\n";
    assert_eq!(flag(Kotlin, lambda), 0);
}

#[test]
fn nested_function_flags_should_be_reported_once() {
    let js = "function f() { const g = () => { let done = false; while (!done) { if (x()) { done = true; } } }; }";
    assert_eq!(flag(TypeScript, js), 1);
}

#[test]
fn control_flag_should_not_fire_when_the_flag_is_read_by_shorthand_or_template() {
    let shorthand =
        "function a() { let done = false; while (!done) { done = true; } return { done }; }";
    let literal = "function a() { let done = false; while (!done) { done = true; } const o = { done }; return o; }";
    for lang in JS_LANGS {
        assert_eq!(flag(lang, shorthand), 0, "{lang:?} shorthand read");
        assert_eq!(flag(lang, literal), 0, "{lang:?} object literal");
    }
    let destructured = "function a() { let done = false; while (!done) { if (g()) { done = true; } } ({ done } = next()); }";
    for lang in JS_LANGS {
        assert_eq!(flag(lang, destructured), 0, "{lang:?} destructuring write");
    }
    let braced = "fun f() {\n  var done = false\n  while (!done) { done = true }\n  println(\"${done}\")\n}\n";
    let bare = "fun f() {\n  var done = false\n  while (!done) { done = true }\n  println(\"x $done y\")\n}\n";
    let unrelated = "fun f() {\n  var done = false\n  while (!done) { done = true }\n  println(\"$donegood \\$done\")\n}\n";
    let plain_text =
        "fun f() {\n  var done = false\n  while (!done) { done = true }\n  println(\"done\")\n}\n";
    assert_eq!(
        flag(Kotlin, plain_text),
        1,
        "the word in a string is not a read"
    );
    assert_eq!(flag(Kotlin, braced), 0);
    assert_eq!(flag(Kotlin, bare), 0, "`$done` is a read");
    assert_eq!(
        flag(Kotlin, unrelated),
        1,
        "`$donegood` names another variable"
    );
}

#[test]
fn control_flag_should_treat_a_comment_before_the_value_as_a_write() {
    for lang in JS_LANGS {
        let src = "function f() { let done = false; while (!done) { if (x()) { done = /* why */ true; } } }";
        assert_eq!(flag(lang, src), 1, "{lang:?}");
    }
    let java = "class A { void f() { boolean done = false; while (!done) { if (x()) { done = /* why */ true; } } } }";
    assert_eq!(flag(Java, java), 1);
    let kt = "fun f() {\n  var done = false\n  while (!done) {\n    if (x()) { done = /* why */ true }\n  }\n}\n";
    assert_eq!(flag(Kotlin, kt), 1);
}

#[test]
fn control_flag_should_not_count_compound_assignment_as_a_write() {
    let js = "function f() { let done = false; while (!done) { if (x()) { done |= true; } } }";
    for lang in JS_LANGS {
        assert_eq!(flag(lang, js), 0, "{lang:?}");
    }
    let java = "class A { void f() { boolean done = false; while (!done) { if (x()) { done |= true; } } } }";
    assert_eq!(flag(Java, java), 0);
}

#[test]
fn control_flag_should_only_declare_from_a_local_bool_literal() {
    let js = "function f() { let done = other; while (!done) { if (x()) { done = true; } } }";
    let java = "class A { void f() { boolean done = other; while (!done) { if (x()) { done = true; } } } }";
    for lang in JS_LANGS {
        assert_eq!(flag(lang, js), 0, "{lang:?}");
    }
    assert_eq!(flag(Java, java), 0);
    let kt =
        "fun f() {\n  var done = ready\n  while (!done) {\n    if (x()) { done = true }\n  }\n}\n";
    assert_eq!(
        flag(Kotlin, kt),
        0,
        "`ready` is an identifier, not a literal"
    );
    let kt_write =
        "fun f() {\n  var done = false\n  while (!done) {\n    if (x()) { done = other }\n  }\n}\n";
    assert_eq!(flag(Kotlin, kt_write), 0);
    let kt_uninit =
        "fun f() {\n  var done: Boolean\n  while (!done) {\n    if (x()) { done = true }\n  }\n}\n";
    assert_eq!(flag(Kotlin, kt_uninit), 0);
    // An anonymous class's field is not a local of the enclosing method.
    let field = "class A { void f() { new Object() { boolean done = false; void g() { while (!done) { if (x()) { done = true; } } } }; } }";
    assert_eq!(flag(Java, field), 0);
    let chained = "def f():\n    a = done = False\n    while not done:\n        if x():\n            done = True\n";
    assert_eq!(
        flag(Python, chained),
        0,
        "a chained assignment is not a declaration statement"
    );
}

#[test]
fn control_flag_should_ignore_member_names_in_the_condition() {
    let java = "class A { void f() { boolean done = false; while (!this.done) { if (x()) { done = true; } } } }";
    assert_eq!(flag(Java, java), 0, "`this.done` is a field access");
    let kt = "fun f() {\n  var done = false\n  while (!obj.done) {\n    if (x()) { done = true }\n  }\n}\n";
    assert_eq!(flag(Kotlin, kt), 0, "`!obj.done` is a navigation");
    let receiver = "fun f() {\n  var done = false\n  while (done.not()) {\n    if (x()) { done = true }\n  }\n}\n";
    assert_eq!(flag(Kotlin, receiver), 1, "`done.not()` reads the local");
    let plain = "fun f() {\n  var done = false\n  while (obj.done) {\n    if (x()) { done = true }\n  }\n}\n";
    assert_eq!(flag(Kotlin, plain), 0, "`obj.done` is a navigation");
}

#[test]
fn control_flag_should_see_exits_through_comments_and_not_labeled_ones() {
    let java = "class A { void f() { boolean done = false; while (!done) { if (x()) { done = true; /* leave */ break; } } } }";
    assert_eq!(flag(Java, java), 1);
    let kt = "fun f() {\n  var done = false\n  while (!done) {\n    if (x()) {\n      done = true // leave\n      break\n    }\n  }\n}\n";
    assert_eq!(flag(Kotlin, kt), 1);
    // `break outer` leaves two loops, so a plain `break` is not a replacement.
    let js = "function f() { outer: while (c) { let done = false; while (!done) { if (x()) { done = true; break outer; } } } }";
    let jv = "class A { void f() { outer: while (c) { boolean done = false; while (!done) { if (x()) { done = true; break outer; } } } } }";
    for lang in JS_LANGS {
        assert_eq!(flag(lang, js), 0, "{lang:?}");
    }
    assert_eq!(flag(Java, jv), 0);
    // Kotlin treats a bare identifier statement as code, not as `break`.
    let kt_ident = "fun f() {\n  var done = false\n  while (!done) {\n    if (x()) {\n      done = true\n      cleanup\n    }\n  }\n}\n";
    assert_eq!(flag(Kotlin, kt_ident), 0);
}

#[test]
fn control_flag_should_not_fire_for_a_write_inside_an_inner_for() {
    let js = "function f() { let done = false; while (!done) { for (let i = 0; i < n; i++) { if (x(i)) { done = true; } } } }";
    let js_in = "function f() { let done = false; while (!done) { for (const k in o) { if (x(k)) { done = true; } } } }";
    for lang in JS_LANGS {
        assert_eq!(flag(lang, js), 0, "{lang:?} for");
        assert_eq!(flag(lang, js_in), 0, "{lang:?} for-in");
    }
    let each = "class A { void f() { boolean done = false; while (!done) { for (Object o : items) { if (x(o)) { done = true; } } } } }";
    let classic = "class A { void f() { boolean done = false; while (!done) { for (int i = 0; i < n; i++) { if (x(i)) { done = true; } } } } }";
    assert_eq!(flag(Java, each), 0, "enhanced for");
    assert_eq!(flag(Java, classic), 0, "classic for");
    let kt = "fun f() {\n  var done = false\n  while (!done) {\n    for (o in items) {\n      if (x(o)) { done = true }\n    }\n  }\n}\n";
    assert_eq!(flag(Kotlin, kt), 0);
    let py = "def f():\n    done = False\n    while not done:\n        for o in items:\n            if x(o):\n                done = True\n";
    assert_eq!(flag(Python, py), 0);
}

#[test]
fn control_flag_should_fire_for_a_java_for_loop_condition() {
    let java = "class A { void f() { boolean done = false; for (int i = 0; !done; i++) { if (x(i)) { done = true; } } } }";
    assert_eq!(flag(Java, java), 1);
}

#[test]
fn control_flag_should_not_fire_when_written_in_a_nested_function_or_class() {
    let method =
        "function f() { let done = false; while (!done) { const o = { m() { done = true; } }; } }";
    for lang in JS_LANGS {
        assert_eq!(flag(lang, method), 0, "{lang:?}");
    }
    let anon = "class A { void f() { boolean done = false; while (!done) { new Runnable() { public void run() { done = true; } }.run(); } } }";
    assert_eq!(flag(Java, anon), 0);
    let lambda = "def f():\n    done = False\n    while not (lambda: done)():\n        if x():\n            done = True\n";
    assert_eq!(flag(Python, lambda), 0);
    let local_fun = "fun f() {\n  var done = false\n  while (!done) {\n    run0()\n    fun g() { done = true }\n  }\n}\n";
    assert_eq!(flag(Kotlin, local_fun), 0);
}

#[test]
fn consolidate_should_not_fire_when_a_comment_documents_a_guard() {
    let between = "class A { int f(boolean a, boolean b) {\n if (a) { return 1; }\n // b is special\n if (b) { return 1; }\n return 0; } }";
    let inside = "class A { int f(boolean a, boolean b) {\n if (a) { return 1; }\n if (b) { // why\n return 1; }\n return 0; } }";
    assert_eq!(consolidate(Java, between), 0);
    assert_eq!(consolidate(Java, inside), 0);
    let kt_between = "fun f(a: Boolean, b: Boolean): Int {\n  if (a) { return 1 }\n  // b is special\n  if (b) { return 1 }\n  return 0\n}\n";
    let kt_inside = "fun f(a: Boolean, b: Boolean): Int {\n  if (a) { return 1 }\n  if (b) { /* why */ return 1 }\n  return 0\n}\n";
    let kt_cond = "fun f(a: Boolean, b: Boolean): Int {\n  if (a) { return 1 }\n  if (b) /* why */ { return 1 }\n  return 0\n}\n";
    assert_eq!(consolidate(Kotlin, kt_between), 0);
    assert_eq!(consolidate(Kotlin, kt_inside), 0);
    assert_eq!(consolidate(Kotlin, kt_cond), 0);
}

mod gating {
    use super::*;
    use crate::checker::Checker;

    fn run(
        lang: Language,
        check: fn(&dyn Checker, &str) -> anyhow::Result<Vec<Finding>>,
        options: Option<serde_json::Value>,
        src: &str,
    ) -> anyhow::Result<usize> {
        let base: Box<dyn Checker> = Box::new(SyntaxRulesChecker::new(lang));
        let configured = match options {
            Some(o) => base.configure(&o)?.expect("configured"),
            None => base,
        };
        Ok(check(configured.as_ref(), src)?
            .into_iter()
            .filter(|f| {
                f.message.starts_with("[consolidate-conditional]")
                    || f.message.starts_with("[remove-control-flag]")
            })
            .count())
    }

    const TS_SRC: &str = "function f(a, b) { if (a) { return 1; } if (b) { return 1; } let d = false; while (!d) { if (x()) { d = true; } } }";

    #[test]
    fn conditional_smells_should_be_off_by_default_and_on_with_enable_rules() {
        assert_eq!(
            run(TypeScript, check_typescript_source, None, TS_SRC).unwrap(),
            0
        );
        let both =
            serde_json::json!({"enable_rules": ["consolidate-conditional", "remove-control-flag"]});
        assert_eq!(
            run(TypeScript, check_typescript_source, Some(both), TS_SRC).unwrap(),
            2
        );
        let one = serde_json::json!({"enable_rules": ["remove-control-flag"]});
        assert_eq!(
            run(TypeScript, check_typescript_source, Some(one), TS_SRC).unwrap(),
            1
        );
        // The other rule stays dropped: naming one opt-in must not leak its sibling.
        let consolidate = serde_json::json!({"enable_rules": ["consolidate-conditional"]});
        assert_eq!(
            run(
                TypeScript,
                check_typescript_source,
                Some(consolidate),
                TS_SRC
            )
            .unwrap(),
            1
        );
    }

    #[test]
    fn enable_rules_should_reach_every_new_language() {
        let both = || serde_json::json!({"enable_rules": ["consolidate-conditional", "remove-control-flag"]});
        let py = "def f(a, b):\n    if a:\n        return 1\n    if b:\n        return 1\n";
        assert_eq!(run(Python, check_python_source, None, py).unwrap(), 0);
        assert_eq!(
            run(Python, check_python_source, Some(both()), py).unwrap(),
            1
        );
        let java = "class A { int f(boolean a, boolean b) { if (a) { return 1; } if (b) { return 1; } return 0; } }";
        assert_eq!(run(Java, check_java_source, None, java).unwrap(), 0);
        assert_eq!(run(Java, check_java_source, Some(both()), java).unwrap(), 1);
        let kt = "fun f(a: Boolean, b: Boolean): Int {\n  if (a) { return 1 }\n  if (b) { return 1 }\n  return 0\n}\n";
        assert_eq!(run(Kotlin, check_kotlin_source, None, kt).unwrap(), 0);
        assert_eq!(
            run(Kotlin, check_kotlin_source, Some(both()), kt).unwrap(),
            1
        );
        let js = "function f(a, b) { if (a) { return 1; } if (b) { return 1; } }";
        assert_eq!(
            run(JavaScript, check_javascript_source, None, js).unwrap(),
            0
        );
        assert_eq!(
            run(JavaScript, check_javascript_source, Some(both()), js).unwrap(),
            1
        );
    }

    #[test]
    fn enable_rules_should_reject_a_rule_that_is_not_opt_in_for_the_language() {
        let bad = serde_json::json!({"enable_rules": ["flag-argument"]});
        for lang in [TypeScript, Python, Java, Kotlin, JavaScript] {
            assert!(
                SyntaxRulesChecker::new(lang).configure(&bad).is_err(),
                "{lang:?}"
            );
        }
        let rust = serde_json::json!({"enable_rules": ["consolidate-conditional"]});
        assert!(
            SyntaxRulesChecker::new(Language::Rust)
                .configure(&rust)
                .is_err()
        );
    }

    #[test]
    fn description_should_name_opt_ins_only_for_languages_that_have_them() {
        let desc = |lang| SyntaxRulesChecker::new(lang).description().to_string();
        assert!(!desc(Language::Rust).contains("enable_rules"));
        assert!(!desc(Language::Bash).contains("enable_rules"));
        let py = desc(Python);
        assert!(py.contains("consolidate-conditional and remove-control-flag are opt-in"));
        assert!(!py.contains("for Go"));
    }

    #[test]
    fn enable_rules_should_be_accepted_for_tsx() {
        let both = serde_json::json!({"enable_rules": ["consolidate-conditional"]});
        assert!(SyntaxRulesChecker::new(Tsx).configure(&both).is_ok());
    }
}
