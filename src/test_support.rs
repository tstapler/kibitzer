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

/// Task 1.7b adversarial Rust fixtures (DoD-P 13): every Rust-capable checker's registration
/// test runs these through [`assert_robust_on_adversarial_rust`].
pub(crate) mod adversarial {
    /// Over the 2 MiB size cap (about 3 MiB of small functions).
    pub(crate) fn oversized_rust() -> String {
        let mut src = String::with_capacity(3 << 20);
        let mut i = 0;
        while src.len() < 3 << 20 {
            src.push_str(&format!("fn f{i}() {{ let x = {i}; }}\n"));
            i += 1;
        }
        src
    }

    /// A parenthesized expression `depth` levels deep; 10,000 is far past the depth cap.
    pub(crate) fn nested_rust(depth: usize) -> String {
        format!(
            "fn f() {{ let x = {}1{}; }}\n",
            "(".repeat(depth),
            ")".repeat(depth)
        )
    }

    /// One line of repeated `self.` tokens: a flat adversary for textual `self.` scans,
    /// inside the size cap and with no tree nesting (the tokens sit in a string and a comment).
    pub(crate) fn long_self_line() -> String {
        let run = "self.".repeat(100_000);
        format!(
            "struct S {{ a: u8 }}\nimpl S {{ fn f(&self) -> usize {{ let s = \"{run}\"; s.len() }} }} // {run}\n"
        )
    }

    /// `depth` nested `fn`s, each holding the next plus a `self.` token: every enclosing body
    /// is rescanned, the worst case for a per-function textual scan.
    pub(crate) fn nested_fns_with_self(depth: usize) -> String {
        let mut src = String::from("struct S;\nimpl S {\n");
        for i in 0..depth {
            src.push_str(&format!("fn f{i}(&self) {{ let _ = self.a; "));
        }
        src.push_str(&"}".repeat(depth));
        src.push_str("\n}\n");
        src
    }

    /// `self.a.a.a...` as real code: nests the tree, so it trips the depth cap instead.
    pub(crate) fn self_field_chain(len: usize) -> String {
        format!(
            "struct S {{ a: u8 }}\nimpl S {{ fn f(&self) {{ let _ = self{}; }} }}\n",
            ".a".repeat(len)
        )
    }
}

/// Registered checkers that can see a `.rs` file: the Rust grammar, or raw text with a glob
/// matching a Rust path.
pub(crate) fn rust_capable_checkers() -> Vec<Box<dyn Checker>> {
    crate::checker::registry()
        .into_iter()
        .filter(|c| match c.language() {
            Some(language) => language == crate::checker::Language::Rust,
            None => {
                let globs: Vec<String> = c.file_globs().iter().map(|g| g.to_string()).collect();
                crate::glob::matches_scope("src/fixture.rs", &globs)
            }
        })
        .collect()
}

/// Runs `checker` over the three Task 1.7b fixtures: no panic, bounded time, and the
/// oversized and over-deep files are skipped with their `note:` line.
pub(crate) fn assert_robust_on_adversarial_rust(checker: &dyn Checker) {
    use crate::rust_syntax::{RustCap, skip_note, take_skip_notes};
    let file = Path::new("src/fixture.rs");
    let cases = [
        (adversarial::oversized_rust(), Some(RustCap::Size)),
        (adversarial::nested_rust(10_000), Some(RustCap::Depth)),
        (adversarial::long_self_line(), None),
    ];
    for (src, expected) in cases {
        take_skip_notes();
        let start = std::time::Instant::now();
        let result = crate::checker::run_checker_with_cache(
            checker,
            file,
            &src,
            &crate::checker::GrammarCache::new(),
        );
        assert!(
            start.elapsed() < std::time::Duration::from_secs(60),
            "{} took {:?}",
            checker.name(),
            start.elapsed()
        );
        let notes = take_skip_notes();
        // Depth only guards tree walks: a raw-text checker never builds the tree.
        let applies = expected == Some(RustCap::Size) || checker.language().is_some();
        if let (Some(cap), true) = (expected, applies) {
            let findings = result.unwrap_or_else(|e| panic!("{}: {e}", checker.name()));
            assert!(
                findings.is_empty(),
                "{}: findings on a skipped file",
                checker.name()
            );
            assert!(
                notes.contains(&skip_note(file, cap)),
                "{}: missing {cap:?} note, got {notes:?}",
                checker.name()
            );
        }
    }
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

/// A fresh directory under the OS temp dir for a test that needs real filesystem fixtures
/// (a `go.mod`, a repo root, etc.), removed when the returned guard drops. `label` should
/// identify the calling test/module.
pub(crate) fn unique_temp_dir(label: &str) -> crate::test_dir::TestDir {
    crate::test_dir::TestDir::new(&format!("kibitzer-{label}-"))
}

/// Fails if `src` does not parse cleanly, so a negative (`is_empty()`) test cannot pass
/// vacuously on a fixture tree-sitter could not read.
pub(crate) fn check_rust_source(checker: &dyn Checker, src: &str) -> Result<Vec<Finding>> {
    let tree = crate::checker::GrammarCache::new().parse(crate::checker::Language::Rust, src)?;
    assert!(
        !tree.root_node().has_error(),
        "fixture is not valid Rust: {src}"
    );
    check_source_as(crate::checker::Language::Rust, checker, src)
}

/// A temp git-shaped repo built from `(relative path, contents)` pairs, for model and
/// whole-repo checks that need real files on disk (ADR-002's day-one fixtures). Removed on drop.
pub(crate) struct TempRepo {
    root: crate::test_dir::TestDir,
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

/// Go source whose `go-type-switch-clustering` finding is covered by a `kibitzer:ignore`
/// directive above the first switch (the anchor line).
pub(crate) const SUPPRESSED_TYPE_SWITCH_SRC: &str = "package main\n\ntype T struct{ k any }\n\n\
func (t T) A() {\n\t// kibitzer:ignore go-type-switch-clustering -- wire format pins the type code across handlers\n\tswitch t.k.(type) {\n\tcase int:\n\tcase string:\n\t}\n}\n\n\
func (t T) B() {\n\tswitch t.k.(type) {\n\tcase int:\n\tcase string:\n\t}\n}\n";

/// Same shape as [`SUPPRESSED_TYPE_SWITCH_SRC`] on type `U`, with no directive.
pub(crate) const UNSUPPRESSED_TYPE_SWITCH_SRC_U: &str = "package main\n\ntype U struct{ k any }\n\n\
func (t U) A() {\n\tswitch t.k.(type) {\n\tcase int:\n\tcase string:\n\t}\n}\n\n\
func (t U) B() {\n\tswitch t.k.(type) {\n\tcase int:\n\tcase string:\n\t}\n}\n";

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

    #[test]
    fn checkers_should_SkipWithNote_When_FileExceedsSizeOrDepthCap() {
        let checkers = rust_capable_checkers();
        assert!(!checkers.is_empty(), "no Rust-capable checker found");
        for checker in &checkers {
            assert_robust_on_adversarial_rust(checker.as_ref());
        }
    }

    #[test]
    fn model_build_should_SkipWithNote_When_RustFileExceedsCaps() {
        use crate::rust_syntax::{RustCap, skip_note, take_skip_notes};
        let big = adversarial::oversized_rust();
        let deep = adversarial::nested_rust(10_000);
        let repo = TempRepo::new(
            "rust-caps-model",
            &[
                ("big.rs", &big),
                ("deep.rs", &deep),
                ("ok.rs", "pub fn ok() {}\n"),
            ],
        );
        take_skip_notes();
        let model = crate::check::build_arch_model_for_check(repo.root(), repo.files(), true)
            .expect("model builds despite capped files");
        let notes = take_skip_notes();
        assert!(notes.contains(&skip_note(&repo.root().join("big.rs"), RustCap::Size)));
        assert!(notes.contains(&skip_note(&repo.root().join("deep.rs"), RustCap::Depth)));
        let symbols: Vec<_> = model.packages.values().flat_map(|p| &p.symbols).collect();
        assert!(
            symbols.iter().any(|s| s.name == "ok"),
            "ok.rs still modeled"
        );
        assert!(symbols.iter().all(|s| s.name != "f0"), "big.rs skipped");
    }

    #[test]
    fn checkers_should_SkipWithNote_When_FileExceedsTimeCap() {
        use crate::rust_syntax::{RustCap, set_time_cap_override, skip_note, take_skip_notes};
        let checker = crate::checker::lookup("rust-file-size").expect("registered");
        take_skip_notes();
        set_time_cap_override(Some(std::time::Duration::ZERO));
        let findings = crate::checker::run_checker_with_cache(
            checker.as_ref(),
            Path::new("src/slow.rs"),
            &"fn f() {}\n".repeat(600),
            &crate::checker::GrammarCache::new(),
        );
        set_time_cap_override(None);
        assert!(findings.unwrap().is_empty());
        assert!(take_skip_notes().contains(&skip_note(Path::new("src/slow.rs"), RustCap::Time)));
    }

    #[test]
    fn size_cap_should_MatchNativeReadCap_When_Compared() {
        assert_eq!(
            crate::rust_syntax::MAX_FILE_BYTES as u64,
            crate::checker::MAX_NATIVE_CHECK_BYTES
        );
    }

    /// Corpus calibration for the caps (docs/backtesting.md, "Untrusted-input caps"):
    /// `KIBITZER_CAP_SURVEY=<dir> cargo test --release rust_caps_survey -- --ignored --nocapture`.
    #[test]
    #[ignore = "calibration survey; needs KIBITZER_CAP_SURVEY=<corpus dir>"]
    fn rust_caps_survey() {
        let root = std::env::var("KIBITZER_CAP_SURVEY").expect("set KIBITZER_CAP_SURVEY");
        let (mut files, mut over_size, mut over_depth) = (0, 0, 0);
        let (mut max_depth, mut max_ms, mut max_bytes) = (0usize, 0u128, 0usize);
        let mut stack = vec![PathBuf::from(root)];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    if entry.file_name() != ".git" {
                        stack.push(path);
                    }
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let Ok(src) = std::fs::read_to_string(&path) else {
                        continue;
                    };
                    files += 1;
                    max_bytes = max_bytes.max(src.len());
                    if crate::rust_syntax::exceeds_size_cap(&src) {
                        over_size += 1;
                        println!("OVER SIZE {} ({} bytes)", path.display(), src.len());
                        continue;
                    }
                    let mut parser = tree_sitter::Parser::new();
                    parser
                        .set_language(&tree_sitter_rust::LANGUAGE.into())
                        .unwrap();
                    let t = std::time::Instant::now();
                    let tree = parser.parse(&src, None).unwrap();
                    max_ms = max_ms.max(t.elapsed().as_millis());
                    let depth = crate::rust_syntax::tree_depth(tree.root_node());
                    max_depth = max_depth.max(depth);
                    if depth > crate::rust_syntax::MAX_TREE_DEPTH {
                        over_depth += 1;
                        println!("OVER DEPTH {} ({depth})", path.display());
                    }
                }
            }
        }
        println!(
            "SURVEY files={files} over_size={over_size} over_depth={over_depth} \
             max_bytes={max_bytes} max_depth={max_depth} max_parse_ms={max_ms}"
        );
    }
}
