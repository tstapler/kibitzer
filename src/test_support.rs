//! Test-only helpers shared across `#[cfg(test)]` modules that shell out to the compiled
//! `kibitzer` binary (e.g. `arch_export.rs`, `arch_diagram.rs`). Kept as its own module
//! (rather than duplicated per file) since these two functions were previously
//! byte-for-byte identical in both call sites.

#![cfg(test)]

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use tree_sitter::Tree;

use crate::checker::{CheckContext, Checker, Finding};

/// Parses `src` as Go with tree-sitter — half of the setup every Go native checker's own
/// tests repeat before building a `CheckContext` and calling `checker.check(...)` (see
/// [`check_go_source`] for the fully-collapsed form; this half stays separate for the one
/// caller — `rules.rs`'s `check_source` — whose tail diverges into `walk_declarations`
/// instead of a `Checker::check` call).
pub(crate) fn parse_go(src: &str) -> Result<Tree> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_go::LANGUAGE.into())
        .context("loading tree-sitter-go grammar")?;
    parser
        .parse(src, None)
        .context("parsing Go source with tree-sitter")
}

/// Parses `src` as Go and runs `checker` against it — the full boilerplate every Go
/// native checker's own tests repeat (parse, build a `CheckContext`, call
/// `checker.check(...)`) collapsed into one call, since the `Tree`'s lifetime only
/// needs to outlive the `CheckContext` borrowing it, both of which stay inside this
/// function. Extracted once a corpus backtest sweep flagged the un-collapsed version as
/// a genuine repeated block across `go_blank_imports.rs`, `primitive_obsession.rs`,
/// `go_ignored_error.rs`, and `go_error_context_tests.rs`.
pub(crate) fn check_go_source(checker: &dyn Checker, src: &str) -> Result<Vec<Finding>> {
    let tree = parse_go(src)?;
    let ctx = CheckContext {
        source: src,
        tree: Some(&tree),
    };
    checker.check(Path::new("<source>"), &ctx)
}

/// Parses `src` as Java with tree-sitter — the `parse_go`/`rules.rs::check_source` half
/// of this pair, for `rules.rs`'s own Java test helper whose tail diverges into
/// `walk_declarations` instead of a `Checker::check` call.
pub(crate) fn parse_java(src: &str) -> Result<Tree> {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(&tree_sitter_java::LANGUAGE.into())
        .context("loading tree-sitter-java grammar")?;
    parser
        .parse(src, None)
        .context("parsing Java source with tree-sitter")
}

/// Parses `src` as Java and runs `checker` against it — the Java counterpart of
/// [`check_go_source`], extracted for the same reason: a corpus backtest sweep flagged
/// the un-collapsed version as a byte-identical repeated block across
/// `java_error_context.rs`, `java_ignored_error.rs`, `java_lost_exception_cause.rs`, and
/// `java_swallowed_interrupt.rs`.
pub(crate) fn check_java_source(checker: &dyn Checker, src: &str) -> Result<Vec<Finding>> {
    let tree = parse_java(src)?;
    let ctx = CheckContext {
        source: src,
        tree: Some(&tree),
    };
    checker.check(Path::new("<source>"), &ctx)
}

/// Parses `src` with `language`'s grammar and runs `checker` against it.
fn check_source_as(
    language: crate::checker::Language,
    checker: &dyn Checker,
    src: &str,
) -> Result<Vec<Finding>> {
    let tree = crate::checker::GrammarCache::new().parse(language, src)?;
    let ctx = CheckContext {
        source: src,
        tree: Some(&tree),
    };
    checker.check(Path::new("<source>"), &ctx)
}

pub(crate) fn check_python_source(checker: &dyn Checker, src: &str) -> Result<Vec<Finding>> {
    check_source_as(crate::checker::Language::Python, checker, src)
}

pub(crate) fn check_kotlin_source(checker: &dyn Checker, src: &str) -> Result<Vec<Finding>> {
    check_source_as(crate::checker::Language::Kotlin, checker, src)
}

pub(crate) fn check_typescript_source(checker: &dyn Checker, src: &str) -> Result<Vec<Finding>> {
    check_source_as(crate::checker::Language::TypeScript, checker, src)
}

pub(crate) fn check_javascript_source(checker: &dyn Checker, src: &str) -> Result<Vec<Finding>> {
    check_source_as(crate::checker::Language::JavaScript, checker, src)
}

pub(crate) fn check_rust_source(checker: &dyn Checker, src: &str) -> Result<Vec<Finding>> {
    check_source_as(crate::checker::Language::Rust, checker, src)
}

/// Fails listing the node kinds in `kinds` that `src` (parsed as Rust) does not contain.
/// Only for kinds `RustKind` lacks; a `RustKind` variant already proves the kind exists.
pub(crate) fn assert_kinds_present(src: &str, kinds: &[&str]) {
    let tree = crate::checker::GrammarCache::new()
        .parse(crate::checker::Language::Rust, src)
        .expect("Rust source parses");
    let sexp = tree.root_node().to_sexp();
    let missing: Vec<&str> = kinds
        .iter()
        .copied()
        .filter(|k| !sexp.contains(&format!("({k}")))
        .collect();
    assert!(
        missing.is_empty(),
        "node kinds missing from parse of {src:?}: {missing:?}\nsexp: {sexp}"
    );
}

/// The compiled `kibitzer` binary's path. Cargo only sets `CARGO_BIN_EXE_<name>` for
/// integration tests/benches (this crate has no `tests/` directory — everything is inline
/// `#[cfg(test)]`, per `validation.md`'s Test Stack section), so it's not available here.
/// `cargo test` alone does NOT build this plain binary target (confirmed empirically — it
/// only builds a separate test-harness binary under `target/debug/deps/`), so CI runs an
/// explicit `cargo build` before `cargo test` (see `.github/workflows/ci.yml`). A local
/// `cargo test` run needs the same: run `cargo build` first if these tests fail to find
/// the binary.
pub(crate) fn kibitzer_bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join(if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        })
        .join("kibitzer")
}

pub(crate) fn run_kibitzer(args: &[&str]) -> std::process::Output {
    std::process::Command::new(kibitzer_bin_path())
        .args(args)
        .output()
        .expect("kibitzer binary runs (run `cargo build` first if this fails)")
}

/// A fresh, uniquely-named directory under the OS temp dir for a test that needs real
/// filesystem fixtures (a `go.mod`, a repo root, etc.) — `label` should identify the
/// calling test/module so a failed run's leftovers are easy to trace. Not
/// auto-cleaned-up (callers `std::fs::remove_dir_all` when done, ignoring the result,
/// matching every existing caller of this pattern) since a test that panics before
/// cleanup should leave evidence behind rather than hide it.
pub(crate) fn unique_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "kibitzer-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A temp git-shaped repo built from `(relative path, contents)` pairs, for model and
/// whole-repo checks that need real files on disk (ADR-002's day-one fixtures). Removed on drop.
pub(crate) struct TempRepo {
    root: PathBuf,
    files: Vec<PathBuf>,
}

impl TempRepo {
    pub(crate) fn new(label: &str, files: &[(&str, &str)]) -> Self {
        let root = unique_temp_dir(label);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let mut written = Vec::new();
        for (rel, contents) in files {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, contents).unwrap();
            written.push(path);
        }
        Self {
            root,
            files: written,
        }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Runs the whole-repo checker registered as `name` (any of the four registries) over
    /// this repo, the same dispatch `check::run_architecture_check` uses.
    pub(crate) fn run_registry_entry(
        &self,
        name: &str,
        config: &crate::config::ArchitectureConfig,
    ) -> Result<Vec<crate::architecture_checks::ArchFinding>> {
        use crate::check::{AnyArchitectureChecker, build_arch_model_for_check};
        let checker = crate::check::lookup_any_architecture_checker(name)
            .with_context(|| format!("no whole-repo checker named {name}"))?;
        Ok(match checker {
            AnyArchitectureChecker::Import(c) => {
                let graph = crate::import_graph::build(&self.root, &self.files)?;
                let model =
                    crate::check::model_for_import_checker(c.as_ref(), &self.root, &self.files)?;
                c.check(&graph, config, model.as_ref())
            }
            AnyArchitectureChecker::Model(c) => {
                let model =
                    build_arch_model_for_check(&self.root, &self.files, c.needs_private_symbols())?;
                c.check(&model, config)
            }
            AnyArchitectureChecker::Declaration(c) => {
                let components = config.effective_components();
                let graph = crate::declarations::build(&self.root, &self.files, &components)?;
                c.check(&graph, config)
            }
        })
    }

    /// Runs the per-file checker `name` on `rel` as the live hook would (real path, so
    /// repo-root discovery works).
    pub(crate) fn run_file_checker(&self, name: &str, rel: &str) -> Result<Vec<Finding>> {
        let checker = crate::checker::lookup(name).with_context(|| format!("no checker {name}"))?;
        let path = self.root.join(rel);
        let src = std::fs::read_to_string(&path)?;
        let tree = match checker.language() {
            Some(language) => Some(crate::checker::GrammarCache::new().parse(language, &src)?),
            None => None,
        };
        let ctx = CheckContext {
            source: &src,
            tree: tree.as_ref(),
        };
        checker.check(&path, &ctx)
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;
    use crate::checker::Language;
    use crate::checkers::file_size::FileSizeChecker;

    #[test]
    fn check_rust_source_should_MatchCheckSourceAs_When_RustFileSizeOver500Lines() {
        let src = "fn f() {}\n".repeat(600);
        let checker = FileSizeChecker::new(Language::Rust);
        let via_helper = check_rust_source(&checker, &src).unwrap();
        let via_as = check_source_as(Language::Rust, &checker, &src).unwrap();
        assert_eq!(via_helper.len(), 1);
        assert_eq!(via_helper[0].message, via_as[0].message);
        assert_eq!(via_helper[0].line, via_as[0].line);
    }

    #[test]
    fn assert_kinds_present_should_Pass_When_AllKindsParsed() {
        assert_kinds_present("fn f() { loop {} }", &["function_item", "loop_expression"]);
    }

    #[test]
    #[should_panic(expected = "missing from parse")]
    fn assert_kinds_present_should_ListMissing_When_KindAbsent() {
        assert_kinds_present("fn f() {}", &["function_item", "match_expression"]);
    }
}
