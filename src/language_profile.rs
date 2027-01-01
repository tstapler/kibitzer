//! Per-language profile for new checker cores: test-path and generated-header predicates plus
//! the comment and function node kinds. Modelled on `TestCodeProfile::for_language`; the only
//! existing readers are the two Go `_test.go` detectors migrated in T0.2b (`docs/ast-helpers.md`).

// Consumed by new checker cores in later epics; reachable only from tests until then.
#![allow(dead_code)]

use std::path::Path;

use crate::checker::Language;
use crate::test_code::TestCodeProfile;

#[derive(Debug, Clone, Copy)]
pub(crate) struct LanguageProfile {
    pub language: Language,
    /// `None` where the language has no test-file notion (Rust: inline `#[cfg(test)]`).
    test_path: Option<fn(&Path) -> bool>,
    generated_header: fn(&str) -> bool,
    pub comment_kinds: &'static [&'static str],
    pub function_kinds: &'static [&'static str],
}

impl LanguageProfile {
    pub(crate) fn for_language(language: Language) -> Self {
        Self {
            language,
            test_path: TestCodeProfile::for_language(language).test_path_predicate(),
            generated_header: match language {
                Language::Rust => crate::rust_syntax::is_generated_rust,
                _ => crate::checkers::file_size::is_generated,
            },
            comment_kinds: crate::tree_walk::comment_kinds(language),
            function_kinds: crate::symbol_extract::function_kinds(language),
        }
    }

    pub(crate) fn is_test_path(&self, path: &Path) -> bool {
        self.test_path.is_some_and(|f| f(path))
    }

    /// [`is_test_path`](Self::is_test_path) plus the JVM source-set and ECMAScript layouts it
    /// misses (`commonTest`, `testFixtures`, `*Spec.kt`, `e2e/`, `*.stories.ts`). Unlike
    /// `checkers::is_test_file` it never reads a `spec` or `testing` directory as test code
    /// for Java/Kotlin, where those are ordinary package names.
    pub(crate) fn is_test_code_path(&self, path: &Path) -> bool {
        self.is_test_path(path)
            || match self.language {
                Language::Java | Language::Kotlin => jvm_test_layout(path, self.language),
                Language::TypeScript | Language::Tsx | Language::JavaScript => {
                    ecma_test_layout(path)
                }
                Language::Python => python_test_layout(path),
                _ => false,
            }
    }

    /// A JVM path under a bundled third-party bytecode library (Spring's repackaged ASM and
    /// cglib): its shape is the upstream's, not the project's, so design checks skip it.
    pub(crate) fn is_vendored_path(&self, path: &Path) -> bool {
        matches!(self.language, Language::Java | Language::Kotlin)
            && component_names(path)
                .iter()
                .any(|c| matches!(c.as_str(), "asm" | "cglib"))
    }

    /// Rust uses `is_generated_rust` (also `@generated`); the others `file_size::is_generated`.
    pub(crate) fn has_generated_header(&self, source: &str) -> bool {
        (self.generated_header)(source)
    }
}

fn component_names(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| c.as_os_str().to_str())
        .map(str::to_ascii_lowercase)
        .collect()
}

fn jvm_test_layout(path: &Path, language: Language) -> bool {
    let cased: Vec<&str> = path
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect();
    let cased = &cased[..cased.len().saturating_sub(1)];
    // A KMP/Gradle source set is the directory right under `src`: `commonTest`, `jvmTest`,
    // `androidTest`, `integrationTest`, `testFixtures`. Case-sensitive on the `Test` suffix so
    // production sets like `latest` and `contest` are not read as tests.
    let source_set_is_test = cased.windows(2).any(|w| {
        w[0].eq_ignore_ascii_case("src")
            && (w[1].ends_with("Test")
                || w[1].ends_with("Tests")
                || w[1].eq_ignore_ascii_case("testfixtures"))
    });
    let dirs = component_names(path);
    let dirs = &dirs[..dirs.len().saturating_sub(1)];
    let in_test_dir = dirs.iter().any(|d| d == "test" || d == "tests");
    let stem = path.file_stem().and_then(|n| n.to_str()).unwrap_or("");
    // `Spec` is a Kotest naming convention only; in Java `JobSpec` is an ordinary model class.
    let test_name =
        stem.ends_with("TestBase") || (language == Language::Kotlin && stem.ends_with("Spec"));
    source_set_is_test || in_test_dir || test_name
}

/// Django-style `tests/` packages and pytest's `tests.py` / `conftest.py`, which the
/// `test_*.py` / `*_test.py` filename rule misses.
fn python_test_layout(path: &Path) -> bool {
    let dirs = component_names(path);
    let in_test_dir = dirs[..dirs.len().saturating_sub(1)]
        .iter()
        .any(|d| d == "test" || d == "tests");
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    in_test_dir || name == "tests.py" || name == "conftest.py"
}

fn ecma_test_layout(path: &Path) -> bool {
    const DIRS: &[&str] = &[
        "test",
        "tests",
        "spec",
        "__tests__",
        "__mocks__",
        "__fixtures__",
        "fixtures",
        "e2e",
        "cypress",
        "test-utils",
        "testutils",
        "test-helpers",
        "testing",
    ];
    let dirs = component_names(path);
    let in_test_dir = dirs[..dirs.len().saturating_sub(1)]
        .iter()
        .any(|d| DIRS.contains(&d.as_str()));
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let segments: Vec<&str> = name.split('.').collect();
    let marked = segments
        .get(1..segments.len().saturating_sub(1))
        .is_some_and(|mid| {
            mid.iter()
                .any(|m| matches!(*m, "test" | "spec" | "e2e" | "e2e-spec" | "stories" | "cy"))
        });
    in_test_dir || marked
}

/// Paths that separate near-identical test-file rules; shared by the migration oracle tests.
#[cfg(test)]
pub(crate) fn edge_case_paths() -> &'static [&'static str] {
    &[
        "",
        "/",
        "_test.go",
        "x_test.go/",
        "x_test.go/.",
        "a/../x_test.go",
        "X_TEST.GO",
        "a_test.go.bak",
        "pkg/a_test.go",
        "pkg/a.go",
        "a_test.go/b.go",
        "x_test.go/b_test.go",
        "a\\b_test.go",
        "\u{e9}_test.go",
        "src/test/Foo.go",
        "a_test.py",
        "a.test.ts",
        "src/a_test.rs",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_exists_for_every_language_and_agrees_with_sources() {
        for &lang in Language::ALL {
            let p = LanguageProfile::for_language(lang);
            assert_eq!(p.comment_kinds, crate::tree_walk::comment_kinds(lang));
            assert_eq!(
                p.function_kinds.is_empty(),
                !crate::language_caps::LanguageCapabilities::for_language(lang).symbols,
                "{lang:?}: only a language without symbols has no function kinds"
            );
        }
    }

    #[test]
    fn test_path_follows_the_test_code_profile() {
        let go = LanguageProfile::for_language(Language::Go);
        assert!(go.is_test_path(Path::new("pkg/a_test.go")));
        assert!(!go.is_test_path(Path::new("pkg/a.go")));
        let rust = LanguageProfile::for_language(Language::Rust);
        assert!(!rust.is_test_path(Path::new("src/a_test.rs")));
        let ts = LanguageProfile::for_language(Language::TypeScript);
        assert!(ts.is_test_path(Path::new("src/a.spec.ts")));
    }

    #[test]
    fn test_code_path_covers_jvm_source_sets_and_ecma_layouts_but_not_spec_packages() {
        let is =
            |lang, p: &str| LanguageProfile::for_language(lang).is_test_code_path(Path::new(p));
        for p in [
            "src/commonTest/kotlin/K.kt",
            "src/jvmTest/kotlin/K.kt",
            "src/androidTest/kotlin/K.kt",
            "src/testFixtures/kotlin/K.kt",
            "src/main/kotlin/KSpec.kt",
            "src/test/kotlin/K.kt",
            "tests/K.kt",
            "src/main/kotlin/FooTestBase.kt",
        ] {
            assert!(is(Language::Kotlin, p), "{p}");
        }
        for p in [
            "src/androidTest/java/p/E.java",
            "src/integrationTest/java/p/F.java",
            "src/testFixtures/java/p/I.java",
            "src/test/java/p/A.java",
            "src/main/java/p/ATest.java",
            "src/main/java/p/AIT.java",
            "src/componentTests/java/p/G.java",
        ] {
            assert!(is(Language::Java, p), "{p}");
        }
        for p in [
            "src/main/kotlin/com/acme/spec/A.kt",
            "src/main/kotlin/com/acme/testing/A.kt",
            "src/main/kotlin/p/Latest.kt",
            "src/main/kotlin/p/Contest.kt",
            "src/latest/kotlin/p/A.kt",
            "src/contest/kotlin/p/A.kt",
        ] {
            assert!(!is(Language::Kotlin, p), "{p}");
        }
        for p in [
            "src/main/java/com/acme/spec/A.java",
            "src/main/java/com/acme/testing/C.java",
            "src/main/java/com/acme/billing/B.java",
            "src/main/java/com/acme/JobSpec.java",
            "src/main/java/com/acme/src/Latest.java",
            "src/latest/java/p/A.java",
            "src/contest/java/p/A.java",
        ] {
            assert!(!is(Language::Java, p), "{p}");
        }
        for p in [
            "e2e/e.ts",
            "cypress/i.ts",
            "src/__mocks__/f.ts",
            "src/fixtures/l.ts",
            "src/testing/t.ts",
            "src/stories/m.stories.ts",
            "src/test-utils/k.ts",
            "src/__fixtures__/a.ts",
            "src/testutils/a.ts",
            "src/test-helpers/a.ts",
            "src/login.cy.ts",
            "src/n.e2e-spec.ts",
            "src/a.spec.ts",
            "spec/a.js",
        ] {
            let lang = Language::for_path(Path::new(p)).unwrap();
            assert!(is(lang, p), "{p}");
        }
        for p in [
            "tests/models.py",
            "pkg/tests/m.py",
            "pkg/test/m.py",
            "pkg/tests.py",
            "pkg/conftest.py",
            "pkg/test_m.py",
        ] {
            assert!(is(Language::Python, p), "{p}");
        }
        for p in [
            "pkg/m.py",
            "pkg/contest/m.py",
            "pkg/latest.py",
            "pkg/tests_util.py",
            "tests.py/m.py",
        ] {
            assert!(!is(Language::Python, p), "{p}");
        }
        for p in [
            "src/app/service.ts",
            "src/testing-library.ts",
            "src/contest/a.ts",
            "src/e2e.ts",
        ] {
            assert!(!is(Language::TypeScript, p), "{p}");
        }
    }

    #[test]
    fn rust_generated_header_accepts_at_generated_marker() {
        let src = "// @generated by prost\npub struct A;\n";
        assert!(LanguageProfile::for_language(Language::Rust).has_generated_header(src));
        assert!(!LanguageProfile::for_language(Language::Go).has_generated_header(src));
    }

    #[test]
    fn generated_header_uses_the_canonical_rule() {
        let p = LanguageProfile::for_language(Language::Go);
        assert!(p.has_generated_header("// Code generated by x. DO NOT EDIT.\npackage a\n"));
        assert!(!p.has_generated_header("package a\n"));
    }
}
