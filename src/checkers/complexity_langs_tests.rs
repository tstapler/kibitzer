use super::*;
use crate::checker::{GrammarCache, lookup};
use crate::checkers::complexity_spec::{
    JAVA_SPEC, JAVASCRIPT_SPEC, KOTLIN_SPEC, PYTHON_SPEC, TYPESCRIPT_SPEC,
};

const CASES: [(&str, Language, &ComplexitySpec); 5] = [
    (
        "file-complexity-typescript",
        Language::TypeScript,
        &TYPESCRIPT_SPEC,
    ),
    (
        "file-complexity-javascript",
        Language::JavaScript,
        &JAVASCRIPT_SPEC,
    ),
    ("file-complexity-python", Language::Python, &PYTHON_SPEC),
    ("file-complexity-java", Language::Java, &JAVA_SPEC),
    ("file-complexity-kotlin", Language::Kotlin, &KOTLIN_SPEC),
];

fn spec_of(language: Language) -> &'static ComplexitySpec {
    CASES.iter().find(|c| c.1 == language).unwrap().2
}

/// Complexity of every function node in `src`, in source order.
fn complexities(language: Language, src: &str) -> Vec<usize> {
    let tree = GrammarCache::new().parse(language, src).unwrap();
    let spec = spec_of(language);
    let mut out = Vec::new();
    let mut stack = vec![tree.root_node()];
    while let Some(node) = stack.pop() {
        if spec.is_function(node) {
            out.push((
                node.start_byte(),
                1 + spec.decision_points(node, &|_| false),
            ));
        }
        let mut cursor = node.walk();
        let children: Vec<_> = node.children(&mut cursor).collect();
        stack.extend(children.into_iter().rev());
    }
    out.sort_unstable();
    out.into_iter().map(|(_, c)| c).collect()
}

fn run(name: &str, src: &str) -> usize {
    let checker = lookup(name).unwrap_or_else(|| panic!("{name} is not registered"));
    let language = checker.language().unwrap();
    let tree = GrammarCache::new().parse(language, src).unwrap();
    let ctx = CheckContext {
        source: src,
        tree: Some(&tree),
    };
    checker.check(Path::new("<source>"), &ctx).unwrap().len()
}

/// `branches` sequential `if`s in a function: complexity `branches + 1`.
fn function_with_ifs(language: Language, name: &str, branches: usize) -> String {
    match language {
        Language::TypeScript | Language::JavaScript => {
            format!(
                "function {name}(a) {{\n{}}}\n",
                "  if (a) { }\n".repeat(branches)
            )
        }
        Language::Python => format!(
            "def {name}(a):\n{}    return 0\n",
            "    if a: pass\n".repeat(branches)
        ),
        Language::Java => format!(
            "class C {{\n  void {name}(boolean a) {{\n{}  }}\n}}\n",
            "    if (a) { }\n".repeat(branches)
        ),
        Language::Kotlin => format!(
            "fun {name}(a: Boolean) {{\n{}}}\n",
            "  if (a) { }\n".repeat(branches)
        ),
        _ => unreachable!(),
    }
}

#[test]
fn every_spec_kind_is_a_real_named_node_of_its_grammar() {
    for (name, language, spec) in CASES {
        let grammar = language.ts_language();
        let mut kinds: Vec<&str> = spec
            .function_kinds
            .iter()
            .chain(spec.branch_kinds)
            .copied()
            .collect();
        kinds.push(spec.binary_kind);
        if let Some((container, arms)) = spec.arm_container {
            kinds.push(container);
            kinds.extend(arms);
        }
        for kind in kinds {
            assert_ne!(grammar.id_for_node_kind(kind, true), 0, "{name}: `{kind}`");
        }
    }
}

#[test]
fn flags_only_when_three_functions_exceed_the_threshold() {
    for (name, language, _) in CASES {
        let f = |n: &str, b| function_with_ifs(language, n, b);
        let three = format!("{}{}{}", f("a", 10), f("b", 10), f("c", 10));
        assert_eq!(run(name, &three), 3, "{name}");
        let two = format!("{}{}", f("a", 10), f("b", 10));
        assert_eq!(run(name, &two), 0, "{name}: two is below the aggregate");
        // Complexity exactly 10 is at, not over, the threshold.
        let at = format!("{}{}{}", f("a", 9), f("b", 9), f("c", 9));
        assert_eq!(run(name, &at), 0, "{name}: 9 ifs is complexity 10");
    }
}

#[test]
fn one_finding_per_complex_function_shares_one_message() {
    let src = format!(
        "{}{}{}",
        function_with_ifs(Language::Python, "a", 10),
        function_with_ifs(Language::Python, "b", 10),
        function_with_ifs(Language::Python, "c", 10)
    );
    let tree = GrammarCache::new().parse(Language::Python, &src).unwrap();
    let ctx = CheckContext {
        source: &src,
        tree: Some(&tree),
    };
    let findings = lookup("file-complexity-python")
        .unwrap()
        .check(Path::new("a.py"), &ctx)
        .unwrap();
    let lines: Vec<usize> = findings.iter().map(|f| f.line).collect();
    assert_eq!(lines, [1, 13, 25]);
    assert!(findings.iter().all(|f| f.message == findings[0].message));
    assert!(
        findings[0]
            .message
            .contains("3 functions exceed cyclomatic complexity 10")
    );
}

const ECMA_ALL: &str = "function f(a, b, x, o) {
  if (a) { }
  for (let i = 0; i < x; i++) { }
  for (const k in o) { }
  for (const v of o) { }
  while (a) { }
  do { } while (a);
  switch (x) { case 1: break; case 2: break; default: break; }
  try { } catch (e) { }
  const t = a ? b : x;
  a && b;
  a || b;
  a ?? b;
}
";

#[test]
fn typescript_and_javascript_count_every_decision_construct() {
    // 1 + if + for + for-in + for-of + while + do + 2 non-default cases + catch + ternary + 3 operators.
    assert_eq!(complexities(Language::TypeScript, ECMA_ALL), [14]);
    assert_eq!(complexities(Language::JavaScript, ECMA_ALL), [14]);
}

#[test]
fn ecmascript_callbacks_are_their_own_root_and_not_summed_into_the_caller() {
    let src = "function outer(a) {
  const g = () => { if (a) { } if (a) { } };
  const h = function () { return a ? 1 : 2; };
  if (a) { }
}
class K { m(a) { if (a) { } } n = (a) => a && a; }
";
    // outer 2, arrow 3, function expression 2, m 2, n 2.
    assert_eq!(complexities(Language::TypeScript, src), [2, 3, 2, 2, 2]);
    assert_eq!(complexities(Language::JavaScript, src), [2, 3, 2, 2, 2]);
}

#[test]
fn typescript_generator_and_default_switch_edge_cases() {
    let src =
        "function* g(x) { switch (x) { default: break; } const y = function* () { if (x) { } }; }";
    assert_eq!(complexities(Language::TypeScript, src), [1, 2]);
}

const PY_ALL: &str = "def f(a, b, x):
    if a: pass
    elif b: pass
    for i in x: pass
    while a: pass
    try: pass
    except E: pass
    y = 1 if a else 2
    a and b
    a or b
    match x:
        case 1: pass
        case 2: pass
        case _: pass
";

#[test]
fn python_counts_every_decision_construct() {
    // 1 + if + elif + for + while + except + conditional + and + or + 2 non-catch-all cases.
    assert_eq!(complexities(Language::Python, PY_ALL), [11]);
}

#[test]
fn python_lambda_and_nested_def_are_each_their_own_root() {
    let src = "def f(a):
    g = lambda: 1 if a else 2
    def inner(b):
        if b: pass
        if b: pass
    return g
";
    assert_eq!(complexities(Language::Python, src), [1, 2, 3]);
}

#[test]
fn python_plain_blocks_and_a_single_case_match_add_nothing() {
    let src = "def f(a):
    if a:
        pass
    match a:
        case _: pass
";
    assert_eq!(complexities(Language::Python, src), [2]);
}

const JAVA_ALL: &str = "class A {
  int f(boolean a, int x, java.util.List<Integer> l) {
    if (a) { }
    for (int i = 0; i < x; i++) { }
    for (int v : l) { }
    while (a) { }
    do { } while (a);
    switch (x) { case 1: break; case 2: break; default: break; }
    try { } catch (Exception e) { }
    int y = a ? 1 : 2;
    boolean z = a && a || a;
    return 0;
  }
}
";

#[test]
fn java_counts_every_decision_construct() {
    // 1 + if + for + enhanced for + while + do + 2 switch groups + catch + ternary + && + ||.
    assert_eq!(complexities(Language::Java, JAVA_ALL), [12]);
}

#[test]
fn java_arrow_switch_lambda_constructor_and_anonymous_class() {
    let src = "class A {
  A(boolean a) { if (a) { } }
  int f(int x, boolean a) {
    Runnable r = () -> { if (a) { } };
    Object o = new Object() { void m() { if (a) { } if (a) { } } };
    return switch (x) { case 1 -> 1; case 2 -> 2; default -> 3; };
  }
}
";
    // constructor 2; f 1 + 2 arrow rules = 3; the lambda 2 and the anonymous method m 3 are roots.
    assert_eq!(complexities(Language::Java, src), [2, 3, 2, 3]);
}

const KT_ALL: &str = "fun f(a: Boolean, x: Int, l: List<Int>): Int {
  if (a) { }
  for (v in l) { }
  while (a) { }
  do { } while (a)
  when (x) { 1 -> { } 2 -> { } else -> { } }
  try { } catch (e: Exception) { }
  val y = a && a || a
  val z = x ?: 0
  return 0
}
";

#[test]
fn kotlin_counts_every_decision_construct() {
    // 1 + if + for + while + do-while + 2 non-else entries + catch + && + || + elvis.
    assert_eq!(complexities(Language::Kotlin, KT_ALL), [11]);
}

#[test]
fn kotlin_if_expression_lambda_and_nested_fun() {
    let src = "fun f(a: Boolean, l: List<Int>) {
  val y = if (a) 1 else 2
  l.forEach { if (it > 0) { } }
  fun inner() {
    if (a) { }
    if (a) { }
  }
}
";
    // f 2 (its `if` expression); the lambda 2 and `inner` 3 are their own roots.
    assert_eq!(complexities(Language::Kotlin, src), [2, 2, 3]);
}

#[test]
fn a_generated_file_is_skipped() {
    let body = function_with_ifs(Language::TypeScript, "a", 10).repeat(3);
    let src = format!("// Code generated by tool. DO NOT EDIT.\n{body}");
    assert_eq!(run("file-complexity-typescript", &src), 0);
}

#[test]
fn registry_carries_each_name_with_its_language_and_globs() {
    for (name, language, _) in CASES {
        let checker = lookup(name).unwrap();
        assert_eq!(checker.language(), Some(language), "{name}");
        assert!(!checker.file_globs().is_empty(), "{name}");
    }
    let globs = |n: &str| -> Vec<String> {
        let checker = lookup(n).unwrap();
        checker.file_globs().iter().map(|g| g.to_string()).collect()
    };
    assert_eq!(
        globs("file-complexity-javascript"),
        ["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"]
    );
    assert_eq!(globs("file-complexity-typescript"), ["**/*.ts"]);
    assert_eq!(globs("file-complexity-python"), ["**/*.py"]);
    assert_eq!(globs("file-complexity-java"), ["**/*.java"]);
    assert_eq!(globs("file-complexity-kotlin"), ["**/*.kt", "**/*.kts"]);
}

/// A body whose function scores exactly 1 + `branches`, wrapped per construct.
fn ifs(branches: usize) -> String {
    "if (a) { }\n".repeat(branches)
}

#[test]
fn function_like_nodes_that_are_not_plain_declarations_are_scored() {
    let b = ifs(2);
    let java = format!(
        "class A {{
  record R(int x) {{ R {{ {b} }} }}
  static {{ {b} }}
  Runnable r = () -> {{ {b} }};
}}
"
    );
    // compact constructor, static initializer, field lambda: each 1 + 2.
    assert_eq!(complexities(Language::Java, &java), [3, 3, 3]);
    let kotlin = format!(
        "val top = {{ a: Boolean -> {b} }}
val g = fun(a: Boolean) {{ {b} }}
class K(val a: Boolean) {{
  constructor(x: Int) : this(true) {{ {b} }}
  init {{ {b} }}
  val p: Int
    get() {{ {b} return 1 }}
    set(v) {{ {b} }}
}}
"
    );
    // top-level lambda, anonymous function, secondary constructor, init, getter, setter.
    assert_eq!(complexities(Language::Kotlin, &kotlin), [3; 6]);
    let py = "def f(a):\n    return lambda: (1 if a else 2) if a else 3\n";
    assert_eq!(complexities(Language::Python, py), [1, 3]);
}

#[test]
fn python_except_star_counts_like_except() {
    let src = "def f():\n    try: pass\n    except* E: pass\n    except* F: pass\n";
    assert_eq!(complexities(Language::Python, src), [3]);
}

#[test]
fn a_switch_without_a_catch_all_undercounts_by_one() {
    // Documented limit: the last arm is assumed to be the catch-all.
    let py = "def f(x):\n    match x:\n        case 1: pass\n        case 2: pass\n";
    assert_eq!(complexities(Language::Python, py), [2]);
    let java = "class A { void f(int x) { switch (x) { case 1: break; case 2: break; } } }";
    assert_eq!(complexities(Language::Java, java), [2]);
    let kt = "fun f(x: Int) { when (x) { 1 -> { } 2 -> { } } }";
    assert_eq!(complexities(Language::Kotlin, kt), [2]);
}

#[test]
fn test_files_are_skipped_but_the_same_code_elsewhere_is_flagged() {
    let paths = [
        ("file-complexity-typescript", "a.test.ts", "a.ts"),
        ("file-complexity-javascript", "a.spec.js", "a.js"),
        ("file-complexity-python", "test_a.py", "a.py"),
        ("file-complexity-java", "ATest.java", "A.java"),
        ("file-complexity-kotlin", "ATest.kt", "A.kt"),
    ];
    for (name, test_path, prod_path) in paths {
        let checker = lookup(name).unwrap();
        let language = checker.language().unwrap();
        let f = |n: &str| function_with_ifs(language, n, 10);
        let src = if language == Language::Java {
            // One class per file keeps the three methods in one valid compilation unit.
            let m = |n: &str| format!("void {n}(boolean a) {{ {} }}", "if (a) { } ".repeat(10));
            format!("class C {{ {} {} {} }}", m("a"), m("b"), m("c"))
        } else {
            format!("{}{}{}", f("a"), f("b"), f("c"))
        };
        let tree = GrammarCache::new().parse(language, &src).unwrap();
        let ctx = CheckContext {
            source: &src,
            tree: Some(&tree),
        };
        let at = |p: &str| checker.check(Path::new(p), &ctx).unwrap().len();
        assert_eq!(at(test_path), 0, "{name}: {test_path}");
        assert_eq!(at(prod_path), 3, "{name}: {prod_path}");
    }
}

#[test]
fn a_tree_deeper_than_the_walk_limit_is_skipped() {
    let depth = crate::checkers::split_loop::MAX_TREE_DEPTH + 10;
    let nest = format!("{}1{}", "[".repeat(depth), "]".repeat(depth));
    let src = format!(
        "{}{}{}const deep = {nest};\n",
        function_with_ifs(Language::JavaScript, "a", 10),
        function_with_ifs(Language::JavaScript, "b", 10),
        function_with_ifs(Language::JavaScript, "c", 10)
    );
    assert_eq!(run("file-complexity-javascript", &src), 0);
}

#[test]
fn every_rules_function_kind_is_also_a_spec_function_kind() {
    for (name, language, spec) in CASES {
        for kind in crate::checkers::rules::lang_config(language).function_kinds {
            assert!(spec.function_kinds.contains(kind), "{name}: `{kind}`");
        }
    }
}
