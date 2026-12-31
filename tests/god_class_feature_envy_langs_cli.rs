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
