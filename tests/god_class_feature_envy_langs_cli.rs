//! End-to-end: `god-class` and `feature-envy` on TypeScript, JavaScript, Java and Kotlin. Both
//! stay silent with no config (the `god-class` default entry is scoped to Rust files and
//! `feature-envy` is opt-in), fire once an entry reaches the language, respect the entry's
//! scope, and skip test files. Python is a documented gap (no field data), so it never fires.

#[path = "../src/test_dir.rs"]
mod test_dir;

use std::path::Path;
use std::process::Command;
use test_dir::TestDir;

/// `(label, god-class source, feature-envy source, relative path)` from the parity fixtures.
const LANGS: [(&str, &str, &str, &str); 4] = [
    (
        "ts",
        include_str!("../testdata/language-parity-model/god-class/ts/a.ts"),
        include_str!("../testdata/language-parity-model/feature-envy/ts/a.ts"),
        "src/a.ts",
    ),
    (
        "js",
        include_str!("../testdata/language-parity-model/god-class/js/a.js"),
        include_str!("../testdata/language-parity-model/feature-envy/js/a.js"),
        "src/a.js",
    ),
    (
        "java",
        include_str!("../testdata/language-parity-model/god-class/java/a.java"),
        include_str!("../testdata/language-parity-model/feature-envy/java/a.java"),
        "src/a.java",
    ),
    (
        "kt",
        include_str!("../testdata/language-parity-model/god-class/kt/a.kt"),
        include_str!("../testdata/language-parity-model/feature-envy/kt/a.kt"),
        "src/a.kt",
    ),
];

const GOD_ENTRY: &str = r#"{"name":"god-class","architecture_checker":"god-class","severity":"advisory","triggers":["batch"]}"#;
const ENVY_ENTRY: &str = r#"{"name":"feature-envy","architecture_checker":"feature-envy","severity":"advisory","triggers":["batch"]}"#;

fn config(entries: &[&str]) -> String {
    format!(r#"{{"checks":[{}]}}"#, entries.join(","))
}

fn repo(label: &str, files: &[(&str, &str)]) -> TestDir {
    // Outside the checkout: config discovery walks up, and the checkout's own
    // `.kibitzer/inspect.json` has an explicit unscoped `god-class` entry.
    let dir = TestDir::new(&format!("kibitzer-langs-{label}-"));
    for (rel, body) in files {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    dir
}

fn run(dir: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .arg("run")
        .arg(dir)
        .output()
        .expect("spawn kibitzer");
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn lines<'a>(output: &'a str, tag: &str) -> Vec<&'a str> {
    output
        .lines()
        .filter(|l| l.contains(&format!("[{tag}")))
        .collect()
}

/// The god-class fixture with every cohesive-breaking field read pointed at `p`, so all four
/// methods share one field and TCC is 1.
fn cohesive(src: &str) -> String {
    ["q", "r", "s"].iter().fold(src.to_string(), |acc, f| {
        acc.replace(&format!("return this.{f};"), "return this.p;")
            .replace(&format!("return {f};"), "return p;")
            .replace(&format!("return {f} }}"), "return p }")
    })
}

#[test]
fn god_class_is_silent_by_default_in_every_ported_language() {
    for (label, god, _, path) in LANGS {
        let dir = repo(&format!("gc-default-{label}"), &[(path, god)]);
        let output = run(&dir);
        assert!(lines(&output, "god-class").is_empty(), "{label}: {output}");
    }
}

#[test]
fn feature_envy_is_silent_by_default_in_every_ported_language() {
    for (label, _, envy, path) in LANGS {
        let dir = repo(&format!("fe-default-{label}"), &[(path, envy)]);
        let output = run(&dir);
        assert!(
            lines(&output, "feature-envy").is_empty(),
            "{label}: {output}"
        );
    }
}

#[test]
fn god_class_fires_once_an_entry_reaches_the_language() {
    for (label, god, _, path) in LANGS {
        let dir = repo(
            &format!("gc-on-{label}"),
            &[
                (path, god),
                (".kibitzer/inspect.json", &config(&[GOD_ENTRY])),
            ],
        );
        let output = run(&dir);
        let found = lines(&output, "god-class");
        assert_eq!(found.len(), 1, "{label}: {output}");
        assert!(found[0].contains(path), "{label}: {output}");
    }
}

#[test]
fn god_class_is_silent_for_a_cohesive_class_in_every_ported_language() {
    for (label, god, _, path) in LANGS {
        let src = cohesive(god);
        assert_ne!(src, god, "{label}: the rewrite must change the fixture");
        let dir = repo(
            &format!("gc-cohesive-{label}"),
            &[
                (path, &src),
                (".kibitzer/inspect.json", &config(&[GOD_ENTRY])),
            ],
        );
        let output = run(&dir);
        assert!(lines(&output, "god-class").is_empty(), "{label}: {output}");
    }
}

#[test]
fn feature_envy_fires_with_an_entry_and_not_without_foreign_data() {
    for (label, _, envy, path) in LANGS {
        let on = repo(
            &format!("fe-on-{label}"),
            &[
                (path, envy),
                (".kibitzer/inspect.json", &config(&[ENVY_ENTRY])),
            ],
        );
        let output = run(&on);
        let found = lines(&output, "feature-envy");
        assert_eq!(found.len(), 1, "{label}: {output}");
        assert!(found[0].contains("calc"), "{label}: {output}");

        // `d.a + .. + d.f` shrinks to one foreign read: under the five-access floor.
        let quiet = envy
            .replace("d.b + d.c + d.d + d.e + d.f + ", "")
            .replace("d.a + d.b + d.c + d.d + d.e + d.f", "d.a");
        assert_ne!(quiet, envy, "{label}: the rewrite must change the fixture");
        let off = repo(
            &format!("fe-quiet-{label}"),
            &[
                (path, &quiet),
                (".kibitzer/inspect.json", &config(&[ENVY_ENTRY])),
            ],
        );
        let output = run(&off);
        assert!(
            lines(&output, "feature-envy").is_empty(),
            "{label}: {output}"
        );
    }
}

#[test]
fn feature_envy_ignores_getter_style_access_in_java() {
    // Documented ceiling: only field reads are foreign data, and call edges count only for a
    // type whose fields the walker also saw read in the same method.
    let (_, _, envy, path) = LANGS.iter().find(|l| l.0 == "java").expect("java row");
    let mut getters = envy.to_string();
    for f in ["a", "b", "c", "d", "e", "f"] {
        getters = getters.replace(&format!("d.{f} "), &format!("d.get{}() ", f.to_uppercase()));
        getters = getters.replace(&format!("d.{f};"), &format!("d.get{}();", f.to_uppercase()));
    }
    assert_ne!(&getters, envy, "the rewrite must change the fixture");
    let dir = repo(
        "fe-getters-java",
        &[
            (path, &getters),
            (".kibitzer/inspect.json", &config(&[ENVY_ENTRY])),
        ],
    );
    let output = run(&dir);
    assert!(lines(&output, "feature-envy").is_empty(), "{output}");
}

#[test]
fn an_entry_scoped_to_another_language_keeps_the_rest_silent() {
    let scoped = |glob: &str| {
        format!(
            r#"{{"checks":[{{"name":"god-class","architecture_checker":"god-class","severity":"advisory","scope":["{glob}"],"triggers":["batch"]}},{{"name":"feature-envy","architecture_checker":"feature-envy","severity":"advisory","scope":["{glob}"],"triggers":["batch"]}}]}}"#
        )
    };
    for (label, god, envy, path) in LANGS {
        let dir = repo(
            &format!("scope-{label}"),
            &[
                (path, god),
                (
                    &format!("src/envy.{}", path.rsplit('.').next().unwrap()),
                    envy,
                ),
                (".kibitzer/inspect.json", &scoped("**/*.go")),
            ],
        );
        let output = run(&dir);
        assert!(lines(&output, "god-class").is_empty(), "{label}: {output}");
        assert!(
            lines(&output, "feature-envy").is_empty(),
            "{label}: {output}"
        );
    }
}

#[test]
fn test_files_are_not_judged() {
    let both = config(&[GOD_ENTRY, ENVY_ENTRY]);
    for (label, god, envy, path) in LANGS {
        let ext = path.rsplit('.').next().unwrap();
        // Java and Kotlin are also test files by class-name prefix, which only the language profile knows.
        let (g, e) = if ext == "java" || ext == "kt" {
            (format!("src/TestG.{ext}"), format!("src/TestE.{ext}"))
        } else {
            (format!("src/G.test.{ext}"), format!("src/E.test.{ext}"))
        };
        let dir = repo(
            &format!("test-{label}"),
            &[(&g, god), (&e, envy), (".kibitzer/inspect.json", &both)],
        );
        let output = run(&dir);
        assert!(lines(&output, "god-class").is_empty(), "{label}: {output}");
        assert!(
            lines(&output, "feature-envy").is_empty(),
            "{label}: {output}"
        );
    }
}

/// `(language index in LANGS, skipped test layouts, judged production layouts)`: the layouts a
/// `is_test_file` that only knows the Go notion got wrong in both directions.
const LAYOUTS: [(usize, &[&str], &[&str]); 4] = [
    (
        0,
        &[
            "e2e/e.ts",
            "cypress/i.ts",
            "src/__mocks__/f.ts",
            "src/testing/svc.ts",
            "src/fixtures/l.ts",
        ],
        &["src/app/svc.ts"],
    ),
    (
        1,
        &[
            "src/stories/m.stories.js",
            "src/test-utils/k.js",
            "src/n.e2e-spec.js",
        ],
        &["src/lib/svc.js"],
    ),
    (
        2,
        &[
            "src/androidTest/java/p/E.java",
            "src/integrationTest/java/p/F.java",
            "src/testFixtures/java/p/I.java",
        ],
        &[
            "src/main/java/com/acme/spec/A.java",
            "src/main/java/com/acme/testing/C.java",
        ],
    ),
    (
        3,
        &[
            "src/commonTest/kotlin/K2.kt",
            "src/jvmTest/kotlin/K3.kt",
            "src/iosTest/kotlin/K10.kt",
            "src/testFixtures/kotlin/K8.kt",
            "src/main/kotlin/K5Spec.kt",
        ],
        &[
            "src/main/kotlin/com/acme/spec/A.kt",
            "src/main/kotlin/com/acme/billing/B.kt",
        ],
    ),
];

#[test]
fn test_layouts_beyond_the_go_notion_are_skipped_and_spec_or_testing_packages_are_judged() {
    let both = config(&[GOD_ENTRY, ENVY_ENTRY]);
    for (idx, skipped, judged) in LAYOUTS {
        let (label, god, envy, _) = LANGS[idx];
        let mut files: Vec<(&str, &str)> = vec![(".kibitzer/inspect.json", &both)];
        files.extend(skipped.iter().chain(judged).map(|p| (*p, god)));
        let output = run(&repo(&format!("layouts-{label}"), &files));
        let gods = lines(&output, "god-class");
        for p in skipped {
            assert!(
                !gods.iter().any(|l| l.contains(p)),
                "{p} is test code: {output}"
            );
        }
        for p in judged {
            assert!(
                gods.iter().any(|l| l.contains(p)),
                "{p} is production code: {output}"
            );
        }
        let mut files: Vec<(&str, &str)> = vec![(".kibitzer/inspect.json", &both)];
        files.extend(skipped.iter().chain(judged).map(|p| (*p, envy)));
        let output = run(&repo(&format!("layouts-fe-{label}"), &files));
        let envies = lines(&output, "feature-envy");
        for p in skipped {
            assert!(
                !envies.iter().any(|l| l.contains(p)),
                "{p} is test code: {output}"
            );
        }
        for p in judged {
            assert!(
                envies.iter().any(|l| l.contains(p)),
                "{p} is production code: {output}"
            );
        }
    }
}

#[test]
fn python_stays_silent_because_it_has_no_field_data() {
    let god = include_str!("../testdata/language-parity-model/god-class/py/a.py");
    let envy = include_str!("../testdata/language-parity-model/feature-envy/py/a.py");
    let dir = repo(
        "py",
        &[
            ("a.py", god),
            ("b.py", envy),
            (".kibitzer/inspect.json", &config(&[GOD_ENTRY, ENVY_ENTRY])),
        ],
    );
    let output = run(&dir);
    assert!(lines(&output, "god-class").is_empty(), "{output}");
    assert!(lines(&output, "feature-envy").is_empty(), "{output}");
}

#[test]
fn check_enable_opts_a_typescript_repo_in_by_lang_and_leaves_java_off() {
    let (_, god, _, _) = LANGS[0];
    let (_, java_god, _, _) = LANGS[2];
    let dir = repo("enable-ts", &[("src/a.ts", god), ("src/G.java", java_god)]);
    let out = Command::new(env!("CARGO_BIN_EXE_kibitzer"))
        .args(["check", "enable", "god-class", "--lang", "typescript"])
        .current_dir(&dir)
        .output()
        .expect("spawn kibitzer");
    assert!(out.status.success(), "{out:?}");
    let output = run(&dir);
    let found = lines(&output, "god-class");
    assert_eq!(found.len(), 1, "{output}");
    assert!(found[0].contains("a.ts"), "{output}");
}

#[test]
fn a_constructor_copying_from_a_parameter_is_not_feature_envy() {
    let cases = [
        (
            "src/a.ts",
            "export class Data { a = 1; b = 2; c = 3; d = 4; e = 5; f = 6; sum() { return this.a; } }\nexport class U {\n  n = 0;\n  constructor(d: Data) { this.n = d.a + d.b + d.c + d.d + d.e + d.f; }\n}\n",
        ),
        (
            "src/a.java",
            "class Data { int a, b, c, d, e, f; int sum() { return a; } }\nclass U {\n  int n;\n  U(Data d) { n = d.a + d.b + d.c + d.d + d.e + d.f; }\n}\n",
        ),
    ];
    for (path, src) in cases {
        let dir = repo(
            &format!("ctor-{}", path.rsplit('.').next().unwrap()),
            &[
                (path, src),
                (".kibitzer/inspect.json", &config(&[ENVY_ENTRY])),
            ],
        );
        let output = run(&dir);
        assert!(
            lines(&output, "feature-envy").is_empty(),
            "{path}: {output}"
        );
        // The same body as a plain method is the control: it must fire.
        let method = src
            .replace("constructor(d: Data)", "calc(d: Data)")
            .replace("U(Data d)", "int calc(Data d)");
        assert_ne!(method, src);
        let control = repo(
            &format!("ctor-control-{}", path.rsplit('.').next().unwrap()),
            &[
                (path, &method),
                (".kibitzer/inspect.json", &config(&[ENVY_ENTRY])),
            ],
        );
        let output = run(&control);
        assert_eq!(lines(&output, "feature-envy").len(), 1, "{path}: {output}");
    }
}

/// A Java `G` whose four `m` overloads (one id) carry `ifs` branches in the overload at
/// `heavy` (0-based) and read six `Data` fields there; `n1`..`n3` keep TCC at 0 and the id count at four.
fn overloaded_god_class(heavy: usize, ifs: usize) -> String {
    let params = [
        "Data d",
        "Data d, int k",
        "Data d, int k, int j",
        "Data d, int k, int j, int i",
    ];
    let mut src = String::from("class Data { int a, b, c, d, e, f; }\nclass G {\n  int q, r, t;\n");
    for (i, p) in params.iter().enumerate() {
        if i == heavy {
            src.push_str(&format!(
                "  int m({p}) {{ int x = d.a + d.b + d.c + d.d + d.e + d.f;\n"
            ));
            for n in 0..ifs {
                src.push_str(&format!("    if (x > {n}) {{ x++; }}\n"));
            }
            src.push_str("    return x; }\n");
        } else {
            src.push_str(&format!("  int m({p}) {{ return 0; }}\n"));
        }
    }
    src.push_str(
        "  int n1() { return q; }\n  int n2() { return r; }\n  int n3() { return t; }\n}\n",
    );
    src
}

fn god_class_lines_for(label: &str, src: &str) -> Vec<String> {
    let dir = repo(
        label,
        &[
            ("src/G.java", src),
            (".kibitzer/inspect.json", &config(&[GOD_ENTRY])),
        ],
    );
    let output = run(&dir);
    lines(&output, "god-class")
        .into_iter()
        .map(String::from)
        .collect()
}

#[test]
fn god_class_judges_each_overload_by_its_own_body() {
    // True WMC is 1 + 1 + 1 + 16 + 1 + 1 + 1 = 22 (under 47); one id's last overload read for
    // all four overloads made it 66.
    let light = god_class_lines_for("ovl-light", &overloaded_god_class(3, 15));
    assert!(light.is_empty(), "{light:?}");
    // True WMC is 51 + 1 + 1 + 1 + 1 + 1 + 1 = 57; reading only the trivial last overload hid it.
    let heavy = god_class_lines_for("ovl-heavy", &overloaded_god_class(0, 50));
    assert_eq!(heavy.len(), 1, "{heavy:?}");
    assert!(heavy[0].contains("WMC=57"), "{heavy:?}");
}

#[test]
fn feature_envy_reports_overloads_as_one_method() {
    let src = "class Data { int a, b, c, d, e, f; int sum() { return a; } }\nclass U {\n  int n;\n  int calc(Data d) { return d.a + d.b + d.c + d.d + d.e + d.f + n; }\n  int calc(Data d, int k) { return d.a + d.b + d.c + d.d + d.e + d.f + n + k; }\n}\n";
    let dir = repo(
        "fe-overloads",
        &[
            ("src/U.java", src),
            (".kibitzer/inspect.json", &config(&[ENVY_ENTRY])),
        ],
    );
    let output = run(&dir);
    let found = lines(&output, "feature-envy");
    assert_eq!(found.len(), 1, "{output}");
    assert!(
        found[0].contains("U.java:4"),
        "anchored at the first overload: {output}"
    );
}

#[test]
fn reads_on_standard_library_types_are_not_foreign_data() {
    for (label, god, _, path) in LANGS {
        let src = god.replace("Data", "Date");
        let dir = repo(
            &format!("gc-lib-{label}"),
            &[
                (path, &src),
                (".kibitzer/inspect.json", &config(&[GOD_ENTRY])),
            ],
        );
        let output = run(&dir);
        assert!(lines(&output, "god-class").is_empty(), "{label}: {output}");
    }
}

#[test]
fn a_kotlin_function_named_like_its_class_is_judged_not_skipped_as_a_constructor() {
    let src = "class Data {\n    var a = 1\n    var b = 2\n    var c = 3\n    var d = 4\n    var e = 5\n    var f = 6\n    fun sum(): Int { return a }\n}\n\nclass U {\n    var n = 0\n    fun U(d: Data): Int { return d.a + d.b + d.c + d.d + d.e + d.f + n }\n}\n";
    let dir = repo(
        "fe-kt-factory",
        &[
            ("src/a.kt", src),
            (".kibitzer/inspect.json", &config(&[ENVY_ENTRY])),
        ],
    );
    let output = run(&dir);
    assert_eq!(lines(&output, "feature-envy").len(), 1, "{output}");
}

#[test]
fn a_class_of_one_overloaded_method_is_not_a_god_class() {
    let src = "class Data { int a, b, c, d, e, f; }\nclass G {\n  int m(Data d) { return 0; }\n  int m(Data d, int k) { return 0; }\n  int m(Data d, int k, int j) { return 0; }\n  int m(Data d, int k, int j, int i) { int x = d.a + d.b + d.c + d.d + d.e + d.f;\n IFS return x; }\n}\n";
    let ifs: String = (0..50)
        .map(|n| format!("if (x > {n}) {{ x++; }}\n"))
        .collect();
    let lines = god_class_lines_for("ovl-single", &src.replace("IFS", &ifs));
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn feature_envy_judges_same_named_nested_classes_in_different_files_separately() {
    let body = "  static class S {\n    int n;\n    int calc(Data d) { return d.a + d.b + d.c + d.d + d.e + d.f + n; }\n  }\n";
    let data = "class Data { int a, b, c, d, e, f; int sum() { return a; } }\n";
    let a = format!("{data}class A {{\n{body}}}\n");
    let b = format!("class B {{\n{body}}}\n");
    let dir = repo(
        "fe-nested",
        &[
            ("src/A.java", &a),
            ("src/B.java", &b),
            (".kibitzer/inspect.json", &config(&[ENVY_ENTRY])),
        ],
    );
    let output = run(&dir);
    let found = lines(&output, "feature-envy");
    assert_eq!(found.len(), 2, "{output}");
}

#[test]
fn feature_envy_does_not_merge_same_named_nested_classes_in_one_file() {
    let src = "package p;\nclass Data { public int a, b, c, d, e, f; int sum() { return a; } }\nclass A { static class Row { int n; int m(Data x) { return x.a + x.b + x.c + n; } } }\nclass B { static class Row { int n; int m(Data x) { return x.d + x.e + x.f + n; } } }\n";
    let dir = repo(
        "fe-nested-one-file",
        &[
            ("src/Two.java", src),
            (".kibitzer/inspect.json", &config(&[ENVY_ENTRY])),
        ],
    );
    let output = run(&dir);
    assert!(lines(&output, "feature-envy").is_empty(), "{output}");
}

/// Four methods (`foo` and `bar` each overloaded twice); every overload of `foo` reads `p`
/// and of `bar` reads `q`, `n1` and `n2` read nothing shared. True TCC is 0/6.
fn overloaded_cohesion_class(ifs: usize) -> String {
    let body = |field: &str, params: &str| {
        let branches: String = (0..ifs)
            .map(|n| format!("if (x > {n}) {{ x++; }}\n"))
            .collect();
        format!(
            "  int {field}({params}) {{ int x = d.a + d.b + d.c + d.d + d.e + d.f + {field}F;\n{branches}return x; }}\n"
        )
    };
    let mut src =
        String::from("class Data { int a, b, c, d, e, f; }\nclass G {\n  int fooF, barF, r, s;\n");
    for (name, params) in [
        ("foo", "Data d"),
        ("foo", "Data d, int k"),
        ("bar", "Data d"),
        ("bar", "Data d, int k"),
    ] {
        src.push_str(&body(name, params));
    }
    src.push_str("  int n1() { return r; }\n  int n2() { return s; }\n}\n");
    src
}

#[test]
fn overloads_sharing_a_field_do_not_make_a_method_cohesive_with_itself() {
    let lines = god_class_lines_for("ovl-tcc", &overloaded_cohesion_class(12));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("TCC=0.00"), "{lines:?}");
    assert!(lines[0].contains("across 4 methods"), "{lines:?}");
}

#[test]
fn overloads_of_few_distinct_methods_do_not_reach_the_method_minimum() {
    // Three overloads of `foo` plus `bar`: four symbols but two methods.
    let src = "class Data { int a, b, c, d, e, f; }\nclass G {\n  int p, q;\n  int foo(Data d) { IFS return p + d.a + d.b + d.c + d.d + d.e + d.f; }\n  int foo(Data d, int k) { IFS return p + d.a + d.b + d.c + d.d + d.e + d.f; }\n  int foo(Data d, long k) { IFS return p + d.a + d.b + d.c + d.d + d.e + d.f; }\n  int bar(Data d) { return q + d.a; }\n}\n";
    let ifs: String = (0..16)
        .map(|n| format!("if (d.a > {n}) {{ p++; }} "))
        .collect();
    let lines = god_class_lines_for("ovl-min", &src.replace("IFS", &ifs));
    assert!(lines.is_empty(), "{lines:?}");
}

#[test]
fn feature_envy_overload_filter_does_not_merge_same_named_classes_across_files() {
    let data = "class Data { int a, b, c, d, e, f; int sum() { return a; } }\n";
    let a = format!(
        "{data}class A {{\n  static class S {{\n    int n;\n    int calc(Data d) {{ return d.a + d.b + d.c + d.d + d.e + d.f + n; }}\n  }}\n}}\n"
    );
    let b = "class B {\n  static class S {\n    int n;\n    int calc(Data d) { return d.a + n + n + n + n + n; }\n  }\n}\n".to_string();
    let dir = repo(
        "fe-nested-merge",
        &[
            ("src/A.java", &a),
            ("src/B.java", &b),
            (".kibitzer/inspect.json", &config(&[ENVY_ENTRY])),
        ],
    );
    let output = run(&dir);
    let found = lines(&output, "feature-envy");
    assert_eq!(found.len(), 1, "{output}");
    assert!(found[0].contains("A.java"), "{output}");
}

/// A nested `Builder` with one method reading six `Data` fields, 13 branches: heavy alone, but
/// each file's `Builder` is a separate one-method class.
fn nested_builder_file(class: &str, method: &str) -> String {
    let branches: String = (0..12)
        .map(|n| format!("if (d.a > {n}) {{ x++; }} "))
        .collect();
    format!(
        "package p;\npublic class {class} {{\n  public static class Builder {{\n    int {method}(Data d) {{ int x = 0; {branches}return x + d.a + d.b + d.c + d.d + d.e + d.f; }}\n  }}\n}}\n"
    )
}

#[test]
fn god_class_does_not_merge_same_named_nested_classes_in_different_files() {
    let data = "package p;\nclass Data { int a, b, c, d, e, f; }\n";
    let files = [("A", "m1"), ("B", "m2"), ("C", "m3"), ("D", "m4")];
    let bodies: Vec<(String, String)> = files
        .iter()
        .map(|(c, m)| (format!("src/p/{c}.java"), nested_builder_file(c, m)))
        .collect();
    let mut all: Vec<(&str, &str)> = bodies
        .iter()
        .map(|(p, b)| (p.as_str(), b.as_str()))
        .collect();
    all.push(("src/p/Data.java", data));
    let cfg = config(&[GOD_ENTRY]);
    all.push((".kibitzer/inspect.json", &cfg));
    let output = run(&repo("gc-nested-merge", &all));
    assert!(lines(&output, "god-class").is_empty(), "{output}");
}

#[test]
fn god_class_does_not_merge_same_named_nested_classes_in_one_file() {
    let data = "package p;\nclass Data { int a, b, c, d, e, f; }\n";
    let branches: String = (0..12)
        .map(|n| format!("if (d.a > {n}) {{ x++; }} "))
        .collect();
    let nested = |outer: &str, ms: [&str; 2]| {
        let methods: String = ms
            .iter()
            .map(|m| format!("    int {m}(Data d) {{ int x = 0; {branches}return x + d.a + d.b + d.c + d.d + d.e + d.f; }}\n"))
            .collect();
        format!("class {outer} {{\n  static class Builder {{\n{methods}  }}\n}}\n")
    };
    let two = format!(
        "package p;\n{}{}",
        nested("A", ["m1", "m2"]),
        nested("B", ["m3", "m4"])
    );
    let cfg = config(&[GOD_ENTRY]);
    let output = run(&repo(
        "gc-nested-two-in-file",
        &[
            ("src/p/Two.java", &two),
            ("src/p/Data.java", data),
            (".kibitzer/inspect.json", &cfg),
        ],
    ));
    assert!(lines(&output, "god-class").is_empty(), "{output}");
}

#[test]
fn god_class_still_fires_on_a_nested_class_with_four_methods_in_one_file() {
    let data = "package p;\nclass Data { int a, b, c, d, e, f; }\n";
    let branches: String = (0..12)
        .map(|n| format!("if (d.a > {n}) {{ x++; }} "))
        .collect();
    let methods: String = ["m1", "m2", "m3", "m4"]
        .iter()
        .map(|m| format!("    int {m}(Data d) {{ int x = 0; {branches}return x + d.a + d.b + d.c + d.d + d.e + d.f; }}\n"))
        .collect();
    let host = format!(
        "package p;\npublic class Host {{\n  public static class Builder {{\n{methods}  }}\n}}\n"
    );
    let cfg = config(&[GOD_ENTRY]);
    let output = run(&repo(
        "gc-nested-one-file",
        &[
            ("src/p/Host.java", &host),
            ("src/p/Data.java", data),
            (".kibitzer/inspect.json", &cfg),
        ],
    ));
    assert_eq!(lines(&output, "god-class").len(), 1, "{output}");
}

#[test]
fn go_feature_envy_keeps_reporting_a_method_defined_in_two_files_once_per_definition() {
    let data = "package p\n\ntype Data struct{ A, B, C, D, E, F int }\n\ntype U struct{ n int }\n\nfunc (d *Data) Sum() int { return d.A }\n";
    let calc = "package p\n\nfunc (u *U) Calc(d *Data) int {\n\treturn d.A + d.B + d.C + d.D + d.E + d.F + u.n\n}\n";
    let cfg = config(&[ENVY_ENTRY]);
    let output = run(&repo(
        "fe-go-dup-id",
        &[
            ("go.mod", "module example.com/m\n\ngo 1.22\n"),
            ("p/data.go", data),
            ("p/u_linux.go", calc),
            ("p/u_windows.go", calc),
            (".kibitzer/inspect.json", &cfg),
        ],
    ));
    let found = lines(&output, "feature-envy");
    assert_eq!(found.len(), 2, "{output}");
    assert!(found.iter().all(|l| l.contains("u_windows.go")), "{output}");
}
