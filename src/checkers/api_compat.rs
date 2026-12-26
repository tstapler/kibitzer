//! `api-compat-<lang>`: advisory report of public-API changes against the merge base, so a
//! reviewer sees "this exported signature changed" before relying on manual API review.
//! Scope, limits and backtest: docs/api-compat-check.md.

use std::path::Path;

use anyhow::{Context, Result};

use crate::api_compat::{
    Scope, Version, base_source, compare, extract_symbols, format_finding, supports,
};
use crate::checker::{CheckContext, Checker, Finding, GrammarCache, Language};
use crate::checker::{NativeSource, read_native_source};
use crate::checkers::file_size::is_generated;
use crate::checkers::is_test_file;

pub struct ApiCompatChecker {
    name: &'static str,
    language: Language,
    globs: &'static [&'static str],
}

/// Path fragments of machine-generated sources (API follows a schema, not an author) and of
/// vanilla-extract `.css.ts` style modules, whose exports are consumed only by their component.
const GENERATED_MARKERS: [&str; 9] = [
    ".css.ts",
    "_pb.ts",
    "_pb.js",
    "_connect.ts",
    ".pb.go",
    "_generated.go",
    "zz_generated",
    ".gen.ts",
    ".d.ts",
];

/// `@generated` / `DO NOT EDIT` banners in the first lines (protoc-gen-es, openapi, ...).
fn has_generated_banner(source: &str) -> bool {
    source.lines().take(10).any(|l| {
        l.contains("@generated") || l.contains("DO NOT EDIT") || l.contains("Code generated")
    })
}

impl Checker for ApiCompatChecker {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        "flags public API changes (signature, removal, rename, visibility) against the merge base"
    }

    fn language(&self) -> Option<Language> {
        Some(self.language)
    }

    fn file_globs(&self) -> &[&str] {
        self.globs
    }

    fn depends_on_git_state(&self) -> bool {
        true
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        let path = file.to_string_lossy();
        if GENERATED_MARKERS.iter().any(|m| path.contains(m))
            || file
                .components()
                .any(|c| matches!(c.as_os_str().to_str(), Some("gen" | "generated")))
            || is_generated(ctx.source)
            || has_generated_banner(ctx.source)
            || is_test_file(file)
        {
            return Ok(Vec::new());
        }
        let tree = ctx.tree.context("api-compat requires a parsed tree")?;
        let Some(base_src) = base_source(file) else {
            return Ok(Vec::new());
        };
        if base_src == ctx.source {
            return Ok(Vec::new());
        }
        let base_tree = GrammarCache::new().parse(self.language, &base_src)?;
        let changes = compare(
            self.language,
            Version {
                root: base_tree.root_node(),
                source: &base_src,
            },
            Version {
                root: tree.root_node(),
                source: ctx.source,
            },
            || go_sibling_symbols(file, ctx.source),
        );
        Ok(changes
            .iter()
            .map(|c| Finding {
                line: c.line,
                message: format_finding(self.name, c),
            })
            .collect())
    }
}

/// The `package x` name of a Go source, for matching sibling files of one package.
fn package_clause(source: &str) -> Option<&str> {
    source
        .lines()
        .find_map(|l| l.trim().strip_prefix("package "))
        .map(str::trim)
}

/// Keys of the symbols (private ones included) declared in the other `.go` files of `file`'s directory: Go's unit
/// of API is the package, so a symbol that moved to a sibling file was not removed, and a
/// private name that lives there was not renamed to a public one here.
fn go_sibling_symbols(file: &Path, own_source: &str) -> std::collections::HashSet<String> {
    let mut keys = std::collections::HashSet::new();
    let Some(dir) = file.parent() else {
        return keys;
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return keys;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_go = path.extension().is_some_and(|e| e == "go");
        let is_test = path.to_string_lossy().ends_with("_test.go");
        if !is_go || is_test || path.file_name() == file.file_name() {
            continue;
        }
        // Regular files under the size cap only: a sibling may be a FIFO or a /dev link.
        let Ok(NativeSource::Text(src)) = read_native_source(&path) else {
            continue;
        };
        if package_clause(&src) != package_clause(own_source) {
            continue;
        }
        let Ok(tree) = GrammarCache::new().parse(Language::Go, &src) else {
            continue;
        };
        keys.extend(
            extract_symbols(Language::Go, tree.root_node(), &src, Scope::All)
                .into_iter()
                .map(|s| s.key),
        );
    }
    keys
}

inventory::submit! {
    crate::checker::CheckerFactory(|| {
        let spec: [(&'static str, Language, &'static [&'static str]); 6] = [
            ("api-compat-go", Language::Go, &["**/*.go"]),
            ("api-compat-rust", Language::Rust, &["**/*.rs"]),
            ("api-compat-python", Language::Python, &["**/*.py"]),
            ("api-compat-javascript", Language::JavaScript, &["**/*.js", "**/*.mjs", "**/*.cjs", "**/*.jsx"]),
            ("api-compat-typescript", Language::TypeScript, &["**/*.ts"]),
            ("api-compat-tsx", Language::Tsx, &["**/*.tsx"]),
        ];
        spec.into_iter()
            .filter(|(_, language, _)| supports(*language).is_ok())
            .map(|(name, language, globs)| {
                Box::new(ApiCompatChecker { name, language, globs }) as Box<dyn Checker>
            })
            .collect()
    })
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use std::path::{Path, PathBuf};

    use crate::checker::run_checker_configured;
    use crate::git_cmd::git_command;

    fn git(dir: &Path, args: &[&str]) {
        let status = git_command(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// Commits `before` as `file`, then overwrites it with `after`; returns the file path.
    fn repo_with(file: &str, before: &str, after: &str) -> (crate::test_dir::TestDir, PathBuf) {
        let dir = crate::test_dir::TestDir::new("kibitzer-apicompat-");
        git(&dir, &["init", "-q"]);
        let path = dir.join(file);
        std::fs::write(&path, before).unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "base"]);
        std::fs::write(&path, after).unwrap();
        (dir, path)
    }

    fn run(name: &str, file: &str, before: &str, after: &str) -> Vec<String> {
        let (dir, path) = repo_with(file, before, after);
        let found = run_checker_configured(name, &path, after, None).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        found.into_iter().map(|f| f.message).collect()
    }

    #[test]
    fn check_should_ReportBeforeAndAfter_When_GoFileGainsVariadicParam() {
        let found = run(
            "api-compat-go",
            "svc.go",
            "package svc\nfunc Fetch(id string) error { return nil }\n",
            "package svc\nfunc Fetch(id string, o ...Opt) error { return nil }\n",
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("`Fetch`") && found[0].contains("func Fetch(id string)"));
        assert!(found[0].contains("o ...Opt"));
    }

    #[test]
    fn check_should_Report_When_EachLanguageChangesAPublicCallable() {
        for (name, file, before, after) in [
            (
                "api-compat-rust",
                "a.rs",
                "pub fn f() {}\n",
                "pub fn f(a: u8) {}\n",
            ),
            (
                "api-compat-python",
                "a.py",
                "def f(): pass\n",
                "def f(a=1): pass\n",
            ),
            (
                "api-compat-javascript",
                "a.js",
                "export function f() {}\n",
                "export function f(a = 1) {}\n",
            ),
            (
                "api-compat-typescript",
                "a.ts",
                "export function f() {}\n",
                "export function f(a?: number) {}\n",
            ),
            (
                "api-compat-tsx",
                "a.tsx",
                "export function f() {}\n",
                "export function f(a?: number) {}\n",
            ),
        ] {
            assert_eq!(run(name, file, before, after).len(), 1, "{name}");
        }
    }

    #[test]
    fn check_should_StaySilent_When_FileIsNewOrOnlyPrivateCodeChanged() {
        assert!(
            run(
                "api-compat-go",
                "a.go",
                "package a\nfunc h(){}\n",
                "package a\nfunc h(x int){}\n"
            )
            .is_empty()
        );
        let dir = crate::test_dir::TestDir::new("kibitzer-apicompat-new-");
        git(&dir, &["init", "-q"]);
        let path = dir.join("new.go");
        std::fs::write(&path, "package a\nfunc F(){}\n").unwrap();
        assert!(
            run_checker_configured("api-compat-go", &path, "package a\nfunc F(){}\n", None)
                .unwrap()
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn check_should_ReportAdditiveWithRemediation_When_PrivateGoFuncIsExported() {
        let found = run(
            "api-compat-go",
            "svc.go",
            "package svc\nfunc doWork() {}\n",
            "package svc\nfunc DoWork() {}\n",
        );
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains("additive (review needed)"), "{found:?}");
        assert!(found[0].contains("after: `func DoWork()`"), "{found:?}");
        assert!(found[0].contains(crate::api_compat::REMEDIATION_ADDITIVE));
    }

    #[test]
    fn check_should_StaySilent_When_APrivateSiblingOfTheSameNameStays() {
        let (dir, path) = repo_with("a.go", "package a\nfunc foo() {}\n", "");
        // `foo` moved to the sibling and stayed private, so `Foo` is new, not a promotion.
        let after = "package a\nfunc Foo() {}\n";
        std::fs::write(&path, after).unwrap();
        std::fs::write(dir.join("b.go"), "package a\nfunc foo() {}\n").unwrap();
        let found = run_checker_configured("api-compat-go", &path, after, None).unwrap();
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn check_should_SkipGeneratedFiles() {
        let found = run(
            "api-compat-go",
            "x.pb.go",
            "package a\nfunc F() {}\n",
            "package a\nfunc F(a int) {}\n",
        );
        assert!(found.is_empty());
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod sibling_tests {
    #[test]
    fn check_should_NotReportRemoval_When_GoSymbolMovedToSiblingFile() {
        let dir = crate::test_dir::TestDir::new("kibitzer-apicompat-move-");
        let git = |args: &[&str]| {
            assert!(
                crate::git_cmd::git_command(&dir)
                    .args([
                        "-c",
                        "user.name=t",
                        "-c",
                        "user.email=t@t",
                        "-c",
                        "commit.gpgsign=false"
                    ])
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        };
        git(&["init", "-q"]);
        std::fs::write(
            dir.join("a.go"),
            "package a\nfunc Moved() {}\nfunc Gone() {}\n",
        )
        .unwrap();
        git(&["add", "."]);
        git(&["commit", "-q", "-m", "base"]);
        std::fs::write(dir.join("a.go"), "package a\n").unwrap();
        std::fs::write(dir.join("b.go"), "package a\nfunc Moved() {}\n").unwrap();
        let found = crate::checker::run_checker_configured(
            "api-compat-go",
            &dir.join("a.go"),
            "package a\n",
            None,
        )
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].message.contains("`Gone`"));
    }
}
