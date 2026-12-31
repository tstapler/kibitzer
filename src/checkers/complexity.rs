use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Node;

use crate::checker::{CheckContext, Checker, Finding, Language};
use crate::checkers::complexity_spec::{
    ComplexitySpec, JAVA_SPEC, JAVASCRIPT_SPEC, KOTLIN_SPEC, PYTHON_SPEC, RUST_SPEC,
    TYPESCRIPT_SPEC, go_spec,
};
use crate::language_profile::LanguageProfile;
use crate::node_kind::{GoKind, RustKind};

/// A function/method whose cyclomatic complexity exceeds this counts toward
/// `file-complexity`'s per-file aggregate. McCabe's original paper treats 10 as the
/// point past which a function becomes hard to test exhaustively; industry linters
/// (`gocyclo`, ESLint's `complexity` rule) commonly default in the 10-20 range — 10
/// matches the stricter end, consistent with this repo's other advisory thresholds
/// erring toward catching more real signal (see #32).
const CYCLOMATIC_COMPLEXITY_THRESHOLD: usize = 10;

/// `file-complexity` only fires once a file has at least this many over-threshold
/// functions — one complex function means that function has a problem (a narrower,
/// per-function check, not built here — see #32's "keeping both distinct" scope note),
/// not that the whole file's responsibilities need splitting. Mirrors
/// `duplicate-code`'s `MIN_OCCURRENCES` precedent: a single occurrence is ordinary,
/// several is the real signal.
const MIN_COMPLEX_FUNCTIONS: usize = 3;

/// Flags a Go file containing several functions whose McCabe cyclomatic complexity
/// crosses [`CYCLOMATIC_COMPLEXITY_THRESHOLD`] — a file-level "this file has taken on
/// too many complex responsibilities, consider splitting it" signal, distinct from (and
/// a level above) any single function being complex. v1 scope is Go-only, matching this
/// repo's established rollout precedent (`primitive_obsession.rs`, `duplicate_code.rs`
/// both started Go-first); see #32.
pub struct FileComplexityChecker;

impl Checker for FileComplexityChecker {
    fn name(&self) -> &str {
        "file-complexity"
    }

    fn description(&self) -> &str {
        "flags a file with several functions over a cyclomatic-complexity threshold, suggesting its responsibilities should be split across files"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Go)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.go"]
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if crate::checkers::file_size::is_generated(ctx.source) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("file-complexity checker requires a parsed tree")?;
        let is_test_file = file
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with("_test.go"));
        let complex = complex_functions(tree.root_node(), ctx.source.as_bytes(), is_test_file);
        if complex.len() < MIN_COMPLEX_FUNCTIONS {
            return Ok(Vec::new());
        }
        Ok(aggregate_findings(&complex))
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(FileComplexityChecker)])
}

/// Rust counterpart of [`FileComplexityChecker`]: same threshold and same
/// [`MIN_COMPLEX_FUNCTIONS`] aggregate, over `function_item`s outside test code.
pub struct FileComplexityRustChecker;

impl Checker for FileComplexityRustChecker {
    fn name(&self) -> &str {
        "file-complexity-rust"
    }

    fn description(&self) -> &str {
        "flags a Rust file with several functions over a cyclomatic-complexity threshold"
    }

    fn language(&self) -> Option<Language> {
        Some(Language::Rust)
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.rs"]
    }

    fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        if crate::checkers::file_size::is_generated(ctx.source) {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("file-complexity-rust requires a parsed tree")?;
        if crate::checkers::split_loop::exceeds_depth(
            tree.root_node(),
            crate::checkers::split_loop::MAX_TREE_DEPTH,
        ) {
            return Ok(Vec::new());
        }
        let mut complex = Vec::new();
        collect_rust_complex(tree.root_node(), ctx.source, &mut complex);
        if complex.len() < MIN_COMPLEX_FUNCTIONS {
            return Ok(Vec::new());
        }
        Ok(aggregate_findings(&complex))
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(FileComplexityRustChecker)])
}

/// One non-Rust, non-Go language's `file-complexity-<lang>`: the same aggregate as
/// [`FileComplexityChecker`] over the language's [`ComplexitySpec`]. Opt-in until its corpus run.
struct FileComplexityLangChecker {
    name: &'static str,
    description: &'static str,
    language: Language,
    globs: &'static [&'static str],
    spec: &'static ComplexitySpec,
}

impl Checker for FileComplexityLangChecker {
    fn name(&self) -> &str {
        self.name
    }

    fn description(&self) -> &str {
        self.description
    }

    fn language(&self) -> Option<Language> {
        Some(self.language)
    }

    fn file_globs(&self) -> &[&str] {
        self.globs
    }

    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
        // Same exclusion as the Go and Rust checkers: test suites are long and branchy by design.
        if crate::checkers::file_size::is_generated(ctx.source)
            || LanguageProfile::for_language(self.language).is_test_path(file)
        {
            return Ok(Vec::new());
        }
        let tree = ctx
            .tree
            .context("file-complexity checkers require a parsed tree")?;
        if crate::checkers::split_loop::exceeds_depth(
            tree.root_node(),
            crate::checkers::split_loop::MAX_TREE_DEPTH,
        ) {
            return Ok(Vec::new());
        }
        let mut complex = Vec::new();
        collect_spec_complex(tree.root_node(), self.spec, &mut complex);
        if complex.len() < MIN_COMPLEX_FUNCTIONS {
            return Ok(Vec::new());
        }
        Ok(aggregate_findings(&complex))
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| {
        const JS_GLOBS: &[&str] = &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"];
        const KT_GLOBS: &[&str] = &["**/*.kt", "**/*.kts"];
        let make = |name, description, language, globs, spec| -> Box<dyn Checker> {
            Box::new(FileComplexityLangChecker { name, description, language, globs, spec })
        };
        vec![
            make(
                "file-complexity-typescript",
                "flags a TypeScript file with several functions over a cyclomatic-complexity threshold",
                Language::TypeScript,
                &["**/*.ts"],
                &TYPESCRIPT_SPEC,
            ),
            make(
                "file-complexity-javascript",
                "flags a JavaScript file with several functions over a cyclomatic-complexity threshold",
                Language::JavaScript,
                JS_GLOBS,
                &JAVASCRIPT_SPEC,
            ),
            make(
                "file-complexity-python",
                "flags a Python file with several functions over a cyclomatic-complexity threshold",
                Language::Python,
                &["**/*.py"],
                &PYTHON_SPEC,
            ),
            make(
                "file-complexity-java",
                "flags a Java file with several methods over a cyclomatic-complexity threshold",
                Language::Java,
                &["**/*.java"],
                &JAVA_SPEC,
            ),
            make(
                "file-complexity-kotlin",
                "flags a Kotlin file with several functions over a cyclomatic-complexity threshold",
                Language::Kotlin,
                KT_GLOBS,
                &KOTLIN_SPEC,
            ),
        ]
    })
}

fn collect_spec_complex(node: Node, spec: &ComplexitySpec, out: &mut Vec<(usize, usize)>) {
    if spec.is_function(node) {
        let complexity = 1 + spec.decision_points(node, &|_| false);
        if complexity > CYCLOMATIC_COMPLEXITY_THRESHOLD {
            out.push((node.start_position().row + 1, complexity));
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_spec_complex(child, spec, out);
    }
}

fn collect_rust_complex(node: Node, source: &str, out: &mut Vec<(usize, usize)>) {
    if matches!(
        RustKind::of(node),
        RustKind::ModItem | RustKind::FunctionItem
    ) && crate::checkers::rust_common::in_test_code(node, source)
    {
        return;
    }
    if RustKind::of(node) == RustKind::FunctionItem {
        let complexity = 1 + rust_decision_points(node);
        if complexity > CYCLOMATIC_COMPLEXITY_THRESHOLD {
            out.push((node.start_position().row + 1, complexity));
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_rust_complex(child, source, out);
    }
}

/// `if`/`if let`, `for`, `while`, `loop`, each `match` arm but the last (the catch-all), and each
/// `&&`/`||`. Closures are summed into the enclosing function, as with Go's func literals.
/// A nested `fn` is its own complexity root (`collect_rust_complex` reports it).
fn rust_decision_points(node: Node) -> usize {
    RUST_SPEC.decision_points(node, &|_| false)
}

/// One finding per complex function, all sharing the same aggregate message — not a
/// single finding anchored at just one of them. `PostToolUse`'s diff-scoping filters
/// findings to whichever lines an edit actually touched, so anchoring at only e.g. the
/// last complex function in source order would silently swallow this finding whenever
/// the edit that crossed `MIN_COMPLEX_FUNCTIONS` touched a different one.
fn aggregate_findings(complex: &[(usize, usize)]) -> Vec<Finding> {
    let locations: Vec<String> = complex
        .iter()
        .map(|(line, complexity)| format!("{line} (complexity {complexity})"))
        .collect();
    let message = format!(
        "{} functions exceed cyclomatic complexity {CYCLOMATIC_COMPLEXITY_THRESHOLD} \
         (lines {}) — consider splitting responsibilities into separate files",
        complex.len(),
        locations.join(", "),
    );
    complex
        .iter()
        .map(|(line, _)| Finding {
            line: *line,
            message: message.clone(),
        })
        .collect()
}

/// `rust_common::is_test_path` for callers outside `checkers`.
pub(crate) fn is_rust_test_path(file: &std::path::Path) -> bool {
    crate::checkers::rust_common::is_test_path(file)
}

/// Rust counterpart of [`total_complexity`] for `hotspots.rs`: every `fn` with a body, with
/// `#[cfg(test)]`/`#[test]` items left out when `exclude_tests`.
pub(crate) fn total_rust_complexity(node: Node, source: &str, exclude_tests: bool) -> usize {
    let kind = RustKind::of(node);
    if exclude_tests
        && matches!(
            kind,
            RustKind::ModItem | RustKind::FunctionItem | RustKind::ImplItem
        )
        && crate::checkers::rust_common::in_test_code(node, source)
    {
        return 0;
    }
    let own = if kind == RustKind::FunctionItem {
        1 + rust_decision_points(node)
    } else {
        0
    };
    let mut cursor = node.walk();
    own + node
        .children(&mut cursor)
        .map(|c| total_rust_complexity(c, source, exclude_tests))
        .sum::<usize>()
}

/// Sum of cyclomatic complexity across every Go function/method declaration in `root` —
/// `hotspots.rs`'s complexity proxy for its churn × complexity hotspot score (see #15).
/// Distinct from [`complex_functions`]: no [`CYCLOMATIC_COMPLEXITY_THRESHOLD`] filter (a
/// hotspot score wants the file's total branching, not just its over-threshold
/// functions), and always [`SubtestHandling::IncludeAll`] — hotspot ranking doesn't need
/// `_test.go`'s subtest carve-out's extra precision.
pub(crate) fn total_complexity(root: Node, source: &[u8]) -> usize {
    let spec = go_spec();
    let mut total = 0;
    collect_total_complexity(root, spec, source, &mut total);
    total
}

fn collect_total_complexity(node: Node, spec: &ComplexitySpec, source: &[u8], total: &mut usize) {
    if spec.is_function(node) {
        *total += cyclomatic_complexity(node, source, SubtestHandling::IncludeAll);
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_total_complexity(child, spec, source, total);
    }
}

/// `(declaration line, complexity)` for every Go function/method in `root` whose
/// cyclomatic complexity exceeds [`CYCLOMATIC_COMPLEXITY_THRESHOLD`], in source order.
/// `is_test_file` gates the `t.Run`/`b.Run`/`m.Run` subtest exclusion (see
/// [`is_run_subtest_closure`]) to `_test.go` files only.
fn complex_functions(root: Node, source: &[u8], is_test_file: bool) -> Vec<(usize, usize)> {
    let spec = go_spec();
    let mut out = Vec::new();
    collect_complex_functions(root, spec, source, is_test_file, &mut out);
    out
}

fn collect_complex_functions(
    node: Node,
    spec: &ComplexitySpec,
    source: &[u8],
    is_test_file: bool,
    out: &mut Vec<(usize, usize)>,
) {
    if spec.is_function(node) {
        let subtests = subtest_handling_for(is_test_file, node, source);
        let complexity = cyclomatic_complexity(node, source, subtests);
        if complexity > CYCLOMATIC_COMPLEXITY_THRESHOLD {
            out.push((node.start_position().row + 1, complexity));
        }
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_complex_functions(child, spec, source, is_test_file, out);
    }
}

/// Only a `Test`/`Benchmark`/`Fuzz`-named function in a `_test.go` file can plausibly
/// be Go's idiomatic table-test/subtest pattern — narrower than just "any
/// `.Run(closure)` call" so a same-named `.Run` method on a production type (e.g. a
/// retry runner) never has its closure's branching dropped.
fn subtest_handling_for(is_test_file: bool, decl: Node, source: &[u8]) -> SubtestHandling {
    if is_test_file && is_test_like_name(decl, source) {
        SubtestHandling::ExcludeRunSubtests
    } else {
        SubtestHandling::IncludeAll
    }
}

/// True if `decl` (a `function_declaration` or `method_declaration`) has a name
/// starting with `Test`, `Benchmark`, or `Fuzz` — Go's convention for functions the
/// `go test` tool invokes directly (<https://pkg.go.dev/testing>), the only place
/// `t.Run`/`b.Run`/`m.Run`-style subtests appear.
fn is_test_like_name(decl: Node, source: &[u8]) -> bool {
    decl.child_by_field_name("name")
        .and_then(|n| n.utf8_text(source).ok())
        .is_some_and(|name| {
            name.starts_with("Test") || name.starts_with("Benchmark") || name.starts_with("Fuzz")
        })
}

/// Whether `count_decision_points` should treat a `.Run(closure)` subtest's branching
/// as its own independent test case (excluded from the enclosing function's sum) or
/// fold it in as ordinary nested control flow. An enum rather than a bare `bool`
/// parameter: `IncludeAll` and `ExcludeRunSubtests` name the two behaviors at every
/// call site instead of leaving a reader to infer what `true`/`false` mean.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SubtestHandling {
    IncludeAll,
    ExcludeRunSubtests,
}

/// McCabe cyclomatic complexity: 1 plus one per decision point — `if`, `for`, each
/// non-default `case`/`type case`/`communication case`, and each short-circuiting
/// `&&`/`||`. Closures (`func_literal`) are walked into and summed into the enclosing
/// function, matching `rules.rs`'s `max_nesting_depth` precedent for this grammar —
/// except a closure passed directly to a `.Run(...)` call inside a `Test`/`Benchmark`/
/// `Fuzz` function (`SubtestHandling::ExcludeRunSubtests`), which is Go's idiomatic
/// subtest pattern: each closure is its own independent test case, not control flow
/// entangled with its siblings, so summing them overstates the function's real
/// branching. Go-specific today (node kinds are hardcoded, not threaded through a
/// `LangRuleConfig`-style table) — #49/#55 should design their own multi-language
/// shape rather than inherit this one.
pub(crate) fn cyclomatic_complexity(decl: Node, source: &[u8], subtests: SubtestHandling) -> usize {
    1 + count_decision_points(decl, source, subtests)
}

fn count_decision_points(node: Node, source: &[u8], subtests: SubtestHandling) -> usize {
    go_spec().decision_points(node, &|n| {
        subtests == SubtestHandling::ExcludeRunSubtests
            && GoKind::of(n) == GoKind::FuncLiteral
            && is_run_subtest_closure(n, source)
    })
}

/// Cyclomatic complexity of one method declaration in a language with a `LocalTypes` adapter (Go,
/// ECMAScript, Java, Kotlin); `None` otherwise. Go counts closures into the method, as
/// [`cyclomatic_complexity`] does; the others treat a nested lambda as its own root, so branches
/// inside one are not added to the enclosing method.
pub(crate) fn cyclomatic_complexity_in(
    language: Language,
    decl: Node,
    source: &[u8],
) -> Option<usize> {
    let spec = match language {
        Language::Go => {
            return Some(cyclomatic_complexity(
                decl,
                source,
                SubtestHandling::IncludeAll,
            ));
        }
        Language::TypeScript | Language::Tsx => &TYPESCRIPT_SPEC,
        Language::JavaScript => &JAVASCRIPT_SPEC,
        Language::Java => &JAVA_SPEC,
        Language::Kotlin => &KOTLIN_SPEC,
        Language::Python | Language::Rust | Language::Bash => return None,
    };
    Some(1 + spec.decision_points(decl, &|_| false))
}

/// Rust counterpart of [`cyclomatic_complexity`]: 1 plus [`rust_decision_points`]. The `?`
/// operator (`try_expression`) is deliberately NOT a decision point: it is the idiomatic
/// error-propagation shorthand, and counting it would make every error-handling function look
/// branchy. Owner decision D4; see `docs/rust-parity.md`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn rust_cyclomatic_complexity(decl: Node) -> usize {
    1 + rust_decision_points(decl)
}

/// True if `func_literal` is passed as an argument to a call whose callee is a
/// selector ending in `.Run` — the shape of `t.Run(name, func(t *testing.T) {...})`,
/// `b.Run(...)`, and `m.Run(...)`. Scoped to exactly this call shape (not "any closure
/// in a test file") so a closure doing real work unrelated to subtests — e.g. one built
/// inline and invoked immediately, or passed to a helper that isn't named `Run` — is
/// unaffected.
fn is_run_subtest_closure(func_literal: Node, source: &[u8]) -> bool {
    let Some(args) = func_literal.parent() else {
        return false;
    };
    if GoKind::of(args) != GoKind::ArgumentList {
        return false;
    }
    let Some(call) = args.parent() else {
        return false;
    };
    if GoKind::of(call) != GoKind::CallExpression {
        return false;
    }
    call.child_by_field_name("function")
        .filter(|f| GoKind::of(*f) == GoKind::SelectorExpression)
        .and_then(|f| f.child_by_field_name("field"))
        .and_then(|f| f.utf8_text(source).ok())
        == Some("Run")
}

#[cfg(test)]
#[path = "complexity_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "complexity_langs_tests.rs"]
mod lang_tests;
