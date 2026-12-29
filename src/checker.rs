use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use tree_sitter::Tree;

/// Native per-file checks skip any file at or above this size rather than parsing it.
/// Now that [`crate::config::default_checks`] turns every native checker on for every
/// repo with no `.kibitzer/inspect.json` of its own, this is what keeps that on-by-default
/// behavior cheap: vendored bundles, generated code, and minified assets can be
/// megabytes, and every native checker pays a full read plus (for most of them) a
/// tree-sitter parse. `PostToolUse` runs this path on every single edit, so a file this
/// large — which a "long file"/"long function" checker has nothing useful to say about
/// anyway — is worth skipping outright rather than paying that cost every time.
pub const MAX_NATIVE_CHECK_BYTES: u64 = 2 * 1024 * 1024;

/// What `read_native_source` found at a path.
#[derive(Debug, PartialEq, Eq)]
pub enum NativeSource {
    Text(String),
    /// Over `MAX_NATIVE_CHECK_BYTES`: skipped, not an error.
    TooLarge,
}

/// Reads `path` for a native check. Only regular files are opened (opening a FIFO blocks
/// until a writer appears, hanging the hook), and the read is hard-capped at
/// `MAX_NATIVE_CHECK_BYTES` so a file that grows after the size check cannot exhaust memory.
pub fn read_native_source(path: &Path) -> std::io::Result<NativeSource> {
    use std::io::{Error, ErrorKind, Read};
    let metadata = std::fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(Error::new(ErrorKind::InvalidInput, "not a regular file"));
    }
    if metadata.len() > MAX_NATIVE_CHECK_BYTES {
        return Ok(NativeSource::TooLarge);
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_NATIVE_CHECK_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_NATIVE_CHECK_BYTES {
        return Ok(NativeSource::TooLarge);
    }
    String::from_utf8(bytes)
        .map(NativeSource::Text)
        .map_err(|e| Error::new(ErrorKind::InvalidData, e))
}

/// A finding a [`Checker`] reports against a specific line of a file. Formatted by
/// callers as `{file}:{line}: {message}` — the convention `check.rs`'s diff-scoping
/// parser depends on, so don't change this shape without updating that parser too.
#[derive(Debug, PartialEq, Eq)]
pub struct Finding {
    pub line: usize,
    pub message: String,
}

/// A tree-sitter grammar a [`Checker`] can request via [`Checker::language`]. Kept
/// deliberately open-ended (not just `Go`) so future checkers for other languages plug
/// into the same [`GrammarCache`] without a trait-signature change.
///
/// Adding a variant? `Language::extensions` below won't compile until you add its arm
/// (an exhaustive match on `Language`, enforced by the compiler) — but you also need to
/// add the variant to `Language::ALL`, which the compiler can't check for you (Rust has
/// no built-in enum reflection). Forgetting `ALL` silently drops the new language out of
/// `from_extension`/`for_path`, the same class of miss `checker::tests::
/// from_extension_recognizes_every_language_variant` exists to catch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Go,
    TypeScript,
    Tsx,
    JavaScript,
    Python,
    Java,
    Kotlin,
    Rust,
    Bash,
}

impl Language {
    /// Every variant — see this enum's own doc comment for why this list exists and
    /// what forgetting to update it costs.
    pub(crate) const ALL: &'static [Language] = &[
        Language::Go,
        Language::TypeScript,
        Language::Tsx,
        Language::JavaScript,
        Language::Python,
        Language::Java,
        Language::Kotlin,
        Language::Rust,
        Language::Bash,
    ];

    pub(crate) fn ts_language(self) -> tree_sitter::Language {
        match self {
            Language::Go => tree_sitter_go::LANGUAGE.into(),
            Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Language::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Language::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Language::Python => tree_sitter_python::LANGUAGE.into(),
            Language::Java => tree_sitter_java::LANGUAGE.into(),
            Language::Kotlin => tree_sitter_kotlin_ng::LANGUAGE.into(),
            Language::Rust => tree_sitter_rust::LANGUAGE.into(),
            Language::Bash => tree_sitter_bash::LANGUAGE.into(),
        }
    }

    /// The file extensions (no leading `.`) this language's checkers/parsers apply to
    /// — the single source of truth `from_extension` derives from, instead of every
    /// per-language file-extension dispatch in this codebase hand-rolling its own copy
    /// of this match. Exhaustively matched (no wildcard arm), so the compiler refuses
    /// to build once a new `Language` variant exists until this function says what
    /// extensions it covers.
    ///
    /// This function (and `from_extension`/`for_path` below) exist because five
    /// independent copies of this exact match had accumulated
    /// (`arch_model.rs::language_for_path`, `arch_export.rs::has_supported_extension`,
    /// and per-language file-filtering in `import_graph.rs::build`/
    /// `declarations.rs::build`) — a real backtest against Servo (2026-09-06) found
    /// that `arch_model.rs`'s copy had silently missed `Rust` when Rust support was
    /// added, so every `.rs` file was skipped for architecture-export/LSP-symbol
    /// purposes with no error, only an easy-to-miss stat. `arch_export.rs`'s copy had
    /// the identical gap, independently. Nothing forced any of them to stay in sync.
    pub(crate) fn extensions(self) -> &'static [&'static str] {
        match self {
            Language::Go => &["go"],
            Language::TypeScript => &["ts"],
            Language::Tsx => &["tsx"],
            Language::JavaScript => &["js", "jsx", "mjs", "cjs"],
            Language::Python => &["py"],
            Language::Java => &["java"],
            Language::Kotlin => &["kt", "kts"],
            Language::Rust => &["rs"],
            Language::Bash => &["sh", "bash"],
        }
    }

    /// A `**/*.<ext>` glob for every extension of every language, for checks that apply to
    /// all grammar-backed files.
    pub(crate) fn all_globs() -> Vec<String> {
        Self::ALL
            .iter()
            .flat_map(|lang| lang.extensions())
            .map(|ext| format!("**/*.{ext}"))
            .collect()
    }

    /// Maps a file extension (no leading `.`) to the `Language` that parses it.
    pub(crate) fn from_extension(ext: &str) -> Option<Language> {
        Self::ALL
            .iter()
            .copied()
            .find(|lang| lang.extensions().contains(&ext))
    }

    /// Parses a user-supplied language name: the variant name or a file extension
    /// (`ts`, `js`, `jsx`, `py`, `rs`, ...), case-insensitive, plus `golang`.
    pub(crate) fn from_name(name: &str) -> Option<Language> {
        let lower = name.to_ascii_lowercase();
        if lower == "golang" {
            return Some(Language::Go);
        }
        Self::ALL
            .iter()
            .copied()
            .find(|l| format!("{l:?}").eq_ignore_ascii_case(&lower))
            .or_else(|| Self::from_extension(&lower))
    }

    /// False for languages the architecture model cannot extract symbols from (shell scripts
    /// would otherwise appear as empty packages and parse-error noise).
    pub(crate) fn has_symbol_extraction(self) -> bool {
        self != Language::Bash
    }

    /// Convenience wrapper over [`Language::from_extension`] for a whole `Path`.
    pub(crate) fn for_path(path: &Path) -> Option<Language> {
        Self::from_extension(path.extension()?.to_str()?)
    }
}

/// Parsed input handed to a [`Checker`]: the raw source plus, when the checker declared
/// a [`Language`], the tree-sitter parse of it (shared across every checker that needs
/// the same grammar for the same file — see [`GrammarCache`]).
pub struct CheckContext<'a> {
    pub source: &'a str,
    pub tree: Option<&'a Tree>,
}

/// A single native, in-process check. Implementors declare what language (if any) they
/// need parsed and which files they apply to; the registry and dispatcher take care of
/// parsing (once, via [`GrammarCache`]) and glob matching.
pub trait Checker {
    /// Stable identifier looked up in `config::Check::checker` and the CLI.
    fn name(&self) -> &str;
    /// Human-readable description (for `--help`-style listings).
    fn description(&self) -> &str;
    /// The tree-sitter grammar this checker needs parsed, or `None` for checkers that
    /// only need raw source text.
    fn language(&self) -> Option<Language>;
    /// Glob patterns (matched against a path relative to the repo root, `**` supported)
    /// a file must satisfy for this checker to apply.
    fn file_globs(&self) -> &[&str];
    /// Run the check against `file`'s already-loaded `ctx`.
    fn check(&self, file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>>;

    /// [`check`](Checker::check) given the run's directive-scan memo, so a checker that reads
    /// inline directives shares the scan the ignore pass does. Defaults to `check`.
    fn check_with_scans(
        &self,
        file: &Path,
        ctx: &CheckContext,
        _scans: &crate::inline_ignores::ScanMemo,
    ) -> Result<Vec<Finding>> {
        self.check(file, ctx)
    }

    /// Reconfigures this checker using a project's per-check `options` object
    /// (`config::Check::options`, from `.kibitzer/inspect.json`). The default,
    /// inherited by every checker that doesn't override it, ignores `options` and
    /// returns `Ok(None)` — callers keep running the checker as looked up. A checker
    /// that supports customization overrides this to parse `options` and return
    /// `Ok(Some(...))` wrapping a freshly built instance with the overridden fields (an
    /// absent field in `options` keeps that field's own default). Returns `Err` on a
    /// malformed `options` shape — `config::validate` calls this at config-load time
    /// specifically so a typo fails loudly there instead of silently at check time.
    fn configure(&self, _options: &serde_json::Value) -> Result<Option<Box<dyn Checker>>> {
        Ok(None)
    }

    /// Whether the findings for one file depend on state other runs left behind (a persistent
    /// index filled as files are visited), so a result is order-dependent within a batch.
    fn reads_cross_run_state(&self) -> bool {
        false
    }

    /// Whether the findings depend on git state (merge base, refs) rather than only the file
    /// and edit: such findings are not confined to an edit's changed lines (a removal has no
    /// line in the edited file) and a cached result goes stale when HEAD or the base moves.
    fn depends_on_git_state(&self) -> bool {
        false
    }

    /// Whether the runner should call [`check`](Checker::check) with an empty source for a
    /// path it cannot read (a dangling symlink, say), instead of treating the read error
    /// as a pass or a failure. True only for a checker whose subject is the path itself.
    fn inspects_unreadable_paths(&self) -> bool {
        false
    }

    /// Whether findings describe the whole file or package rather than particular lines, so
    /// hook-mode diff scoping must not drop them for sitting outside the edited range. Also
    /// disables the git-HEAD baseline, so a finding is never downgraded as pre-existing.
    fn reports_whole_file_findings(&self) -> bool {
        false
    }

    /// Whether a file that cannot be read as UTF-8 text is a pass rather than a failure.
    /// True only for a checker that runs on every walked file, binary ones included.
    fn tolerates_unreadable_files(&self) -> bool {
        false
    }
}

/// One native checker's self-registration into [`registry`]. A checker's own module
/// submits one of these (`inventory::submit! { crate::checker::CheckerFactory(|| ...) }`,
/// placed next to its `impl Checker` block) instead of this file importing the checker
/// type and listing it in a central `vec![...]`.
///
/// This replaced a hand-maintained `Vec` literal here that required every new native
/// checker's PR to edit this file (an import plus a `Box::new(...)` line) in addition to
/// declaring its module in `main.rs` and, for default-on checkers, adding an entry to
/// `config::default_checks()`. Two unrelated checker-adding branches landing around the
/// same time reliably produce merge conflicts on this file's import list and `vec![...]`
/// — see `git log --oneline -- src/checker.rs` for a prior instance
/// (`0374e2c`, "Fix unresolved merge conflict markers left in main.rs by 6182a4e") and
/// this session's own 3-file conflict (this file, `main.rs`, `config.rs`) rebasing the
/// Java exception-handling checkers onto `099d9d7` ("Additional gaps from #38's original
/// proposal", #85), which added `go-type-switch-density` via the exact same 3-file
/// pattern concurrently (2026-09-18). Distributed registration via `inventory` (see
/// https://docs.rs/inventory) means adding a checker never touches this file again —
/// each checker's own file is the only place its registration lives. `main.rs`'s `mod`
/// declaration is still required (Rust has no auto-discovery of source files) and was
/// left as-is. `config::default_checks()` still needs its own entry for a checker to
/// run by default — that's an explicit, curated severity/scope decision per checker,
/// not mechanical registration, so it stays hand-maintained, but it's now split into
/// one function per checker family (see that function's doc comment) so unrelated
/// families no longer collide the way this session's conflict did.
pub struct CheckerFactory(pub fn() -> Vec<Box<dyn Checker>>);
inventory::collect!(CheckerFactory);

/// All natively implemented checkers, keyed by [`Checker::name`]. Collected from every
/// `inventory::submit! { CheckerFactory(...) }` block across the crate — see
/// [`CheckerFactory`] for why registration works this way.
pub fn registry() -> Vec<Box<dyn Checker>> {
    inventory::iter::<CheckerFactory>()
        .flat_map(|factory| (factory.0)())
        .collect()
}

/// Whether `name` is a registered checker whose findings are exempt from diff scoping (built once).
pub fn reports_whole_file_findings(name: &str) -> bool {
    static EXEMPT: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    EXEMPT
        .get_or_init(|| {
            registry()
                .iter()
                .filter(|c| c.reports_whole_file_findings())
                .map(|c| c.name().to_string())
                .collect()
        })
        .iter()
        .any(|n| n == name)
}

pub fn lookup(name: &str) -> Option<Box<dyn Checker>> {
    registry().into_iter().find(|c| c.name() == name)
}

/// Whether `name` is a registered checker whose results depend on cross-run state; the
/// registry is built once rather than per call.
pub fn reads_cross_run_state(name: &str) -> bool {
    static STATEFUL: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    STATEFUL
        .get_or_init(|| {
            registry()
                .iter()
                .filter(|c| c.reads_cross_run_state())
                .map(|c| c.name().to_string())
                .collect()
        })
        .iter()
        .any(|n| n == name)
}

/// Whether `name` is a registered checker whose findings depend on git state; see
/// [`Checker::depends_on_git_state`].
pub fn depends_on_git_state(name: &str) -> bool {
    static GIT_DEPENDENT: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    GIT_DEPENDENT
        .get_or_init(|| {
            registry()
                .iter()
                .filter(|c| c.depends_on_git_state())
                .map(|c| c.name().to_string())
                .collect()
        })
        .iter()
        .any(|n| n == name)
}

/// Parses `source` with `checker_name`'s declared grammar (if any), reconfigures the
/// checker via [`Checker::configure`] when `options` is set, and runs it — returning raw
/// [`Finding`]s. The shared entry point for anything that needs a checker's structured
/// findings against arbitrary text — `check.rs`'s live per-file dispatch, which has the
/// triggering `Check`'s `options` in scope, calls this instead of duplicating the
/// lookup-then-configure-then-parse-then-check sequence. Other callers with no
/// per-project `Check` in scope (`backtest.rs`'s reconstructed-history runs, most tests)
/// use [`run_checker_with_cache`] directly instead, passing `None`-equivalent behavior by
/// simply not calling `configure` at all.
#[cfg(test)]
pub fn run_checker_configured(
    checker_name: &str,
    file: &Path,
    source: &str,
    options: Option<&serde_json::Value>,
) -> Result<Vec<Finding>> {
    run_checker_configured_with_scans(
        checker_name,
        file,
        source,
        options,
        &crate::inline_ignores::ScanMemo::default(),
    )
}

/// [`run_checker_configured`] sharing `scans` with the caller's inline-ignore pass.
pub fn run_checker_configured_with_scans(
    checker_name: &str,
    file: &Path,
    source: &str,
    options: Option<&serde_json::Value>,
    scans: &crate::inline_ignores::ScanMemo,
) -> Result<Vec<Finding>> {
    let checker = lookup(checker_name)
        .ok_or_else(|| anyhow::anyhow!("no checker named '{checker_name}' registered"))?;
    let checker: Box<dyn Checker> = match options {
        Some(opts) => checker.configure(opts)?.unwrap_or(checker),
        None => checker,
    };
    let cache = GrammarCache::new();
    run_checker_on_tree(checker.as_ref(), file, source, &cache, scans)
}

/// The parse-then-check step [`run_checker_configured`] delegates to once it has a
/// concrete `&dyn Checker` in hand — this fn skips the name lookup and `configure` step
/// entirely, taking the checker directly. Also parses through a [`GrammarCache`] the
/// caller already owns instead of a fresh one-shot cache, so a caller running several
/// checkers against the *same* `(file, source)` pair — as `backtest.rs` does, once per
/// reconstructed snapshot — can share one parse per language across all of them instead
/// of each checker re-parsing it from scratch.
pub fn run_checker_with_cache(
    checker: &dyn Checker,
    file: &Path,
    source: &str,
    cache: &GrammarCache,
) -> Result<Vec<Finding>> {
    run_checker_on_tree(
        checker,
        file,
        source,
        cache,
        &crate::inline_ignores::ScanMemo::default(),
    )
}

fn run_checker_on_tree(
    checker: &dyn Checker,
    file: &Path,
    source: &str,
    cache: &GrammarCache,
    scans: &crate::inline_ignores::ScanMemo,
) -> Result<Vec<Finding>> {
    use crate::rust_syntax::{self as rs, RustCap};
    let is_rust_file = Language::for_path(file) == Some(Language::Rust);
    if is_rust_file && rs::exceeds_size_cap(source) {
        rs::record_skip(file, RustCap::Size);
        return Ok(Vec::new());
    }
    let tree = match checker.language() {
        Some(language) => match cache.parse(language, source) {
            Ok(tree) => Some(tree),
            Err(err) => match rust_cap_of(&err) {
                Some(cap) => {
                    rs::record_skip(file, cap);
                    return Ok(Vec::new());
                }
                None => return Err(err),
            },
        },
        None => None,
    };
    let ctx = CheckContext {
        source,
        tree: tree.as_ref(),
    };
    let start = std::time::Instant::now();
    let cap = rs::file_time_cap();
    let findings = checker.check_with_scans(file, &ctx, scans)?;
    if is_rust_file && start.elapsed() > cap {
        rs::record_skip(file, RustCap::Time);
        return Ok(Vec::new());
    }
    Ok(findings)
}

/// Parses at most once per [`Language`] over this cache instance's lifetime, regardless
/// of how many checkers declare that language — checkers sharing a grammar share the
/// parsed [`Tree`] instead of each re-parsing the same source. Callers must construct a
/// fresh `GrammarCache` per file (as `run_checker_against_source` does): the cache key is
/// `Language` alone, not `(Language, source)`, so reusing one instance across different
/// files of the same language would return the wrong file's tree on a cache hit.
#[derive(Default)]
pub struct GrammarCache {
    trees: RefCell<HashMap<Language, Tree>>,
}

/// Depth cap for non-Rust trees. Higher than the Rust cap (512) because a left-associative
/// `a + b + c` or an `else if` chain nests one level per term, so ordinary 250-branch files
/// are deeper than 512; a v0.1.35 release build overflowed between 5,000 and 10,000 levels on
/// long `&&` chains (see docs/backtesting.md, "Untrusted-input caps"), so this keeps a 2x margin.
pub const MAX_TREE_DEPTH_NON_RUST: usize = 2_500;

impl GrammarCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parse `source` with `language`'s grammar, reusing a prior parse of the same
    /// language for this cache instance if one already happened.
    pub fn parse(&self, language: Language, source: &str) -> Result<Tree> {
        if let Some(tree) = self.trees.borrow().get(&language) {
            return Ok(tree.clone());
        }
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&language.ts_language())
            .with_context(|| format!("loading tree-sitter grammar for {language:?}"))?;
        let tree = if language == Language::Rust {
            parse_rust_capped(&mut parser, source)?
        } else {
            let tree = parser
                .parse(source, None)
                .with_context(|| format!("parsing source with {language:?} grammar"))?;
            // Every tree walker recurses per level; a pathologically deep tree (a generated
            // 20,000-term `&&` chain) would overflow the stack and abort the process.
            if crate::rust_syntax::exceeds_depth(tree.root_node(), MAX_TREE_DEPTH_NON_RUST) {
                return Err(crate::rust_syntax::RustCapExceeded(
                    crate::rust_syntax::RustCap::Depth,
                )
                .into());
            }
            tree
        };
        self.trees.borrow_mut().insert(language, tree.clone());
        Ok(tree)
    }
}

/// Parses Rust under the untrusted-input caps (size before, wall time during, depth after),
/// failing with a downcastable [`crate::rust_syntax::RustCapExceeded`].
fn parse_rust_capped(parser: &mut tree_sitter::Parser, source: &str) -> Result<Tree> {
    use crate::rust_syntax::{self as rs, RustCap, RustCapExceeded};
    if rs::exceeds_size_cap(source) {
        return Err(RustCapExceeded(RustCap::Size).into());
    }
    let start = std::time::Instant::now();
    let cap = rs::file_time_cap();
    let bytes = source.as_bytes();
    let mut expired = |_: &tree_sitter::ParseState| {
        if start.elapsed() > cap {
            std::ops::ControlFlow::Break(())
        } else {
            std::ops::ControlFlow::Continue(())
        }
    };
    let options = tree_sitter::ParseOptions::new().progress_callback(&mut expired);
    let tree = parser
        .parse_with_options(
            &mut |i, _| &bytes[i.min(bytes.len())..],
            None,
            Some(options),
        )
        .ok_or(RustCapExceeded(RustCap::Time))?;
    if rs::exceeds_depth(tree.root_node(), rs::MAX_TREE_DEPTH) {
        return Err(RustCapExceeded(RustCap::Depth).into());
    }
    Ok(tree)
}

/// The Rust cap a failed parse tripped, if that is why it failed.
pub fn rust_cap_of(err: &anyhow::Error) -> Option<crate::rust_syntax::RustCap> {
    err.downcast_ref::<crate::rust_syntax::RustCapExceeded>()
        .map(|e| e.0)
}

impl std::fmt::Debug for GrammarCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GrammarCache")
            .field("languages_cached", &self.trees.borrow().len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::PathBuf;

    #[test]
    fn reports_whole_file_findings_is_true_only_for_opted_in_checkers() {
        assert!(reports_whole_file_findings("go-package-size-hook"));
        assert!(!reports_whole_file_findings("primitive-obsession"));
        assert!(!reports_whole_file_findings("no-such"));
    }

    /// Regression guard for the class of bug this file's `Language::ALL`/`extensions`/
    /// `from_extension` consolidation was written to close: a real backtest found
    /// `arch_model.rs::language_for_path` (and, independently,
    /// `arch_export.rs::has_supported_extension`) had silently missed `Rust` when it
    /// was added as a `Language` variant. This test would have caught that miss
    /// directly, and catches the same class for any future variant.
    ///
    /// The non-empty check on its own line, not folded into the loop below, is
    /// load-bearing: an *empty* `extensions()` slice (exactly what the original bug
    /// looked like once fixed the wrong way — clearing the list instead of restoring
    /// it) makes the round-trip loop iterate zero times and report nothing wrong.
    /// Confirmed by deliberately reintroducing that exact regression and re-running
    /// this test — the round-trip loop alone passed silently; this line is what
    /// caught it.
    #[test]
    fn from_extension_recognizes_every_language_variant() {
        for lang in Language::ALL {
            assert!(
                !lang.extensions().is_empty(),
                "{lang:?} claims no extensions at all"
            );
            for ext in lang.extensions() {
                assert_eq!(
                    Language::from_extension(ext),
                    Some(*lang),
                    "extension {ext:?} (declared by {lang:?}::extensions) did not round-trip \
                     back through from_extension"
                );
            }
        }
    }

    /// No two languages should claim the same extension — if they did, whichever
    /// appears first in `Language::ALL` would silently shadow the other in
    /// `from_extension`.
    #[test]
    fn no_two_languages_claim_the_same_extension() {
        let mut seen = std::collections::HashMap::new();
        for lang in Language::ALL {
            for ext in lang.extensions() {
                if let Some(prev) = seen.insert(*ext, *lang) {
                    panic!("extension {ext:?} claimed by both {prev:?} and {lang:?}");
                }
            }
        }
    }

    struct StubChecker {
        name: String,
        language: Option<Language>,
        globs: Vec<&'static str>,
        parses_seen: std::rc::Rc<Cell<usize>>,
    }

    impl Checker for StubChecker {
        fn name(&self) -> &str {
            &self.name
        }
        fn description(&self) -> &str {
            "stub checker for tests"
        }
        fn language(&self) -> Option<Language> {
            self.language
        }
        fn file_globs(&self) -> &[&str] {
            &self.globs
        }
        fn check(&self, _file: &Path, ctx: &CheckContext) -> Result<Vec<Finding>> {
            if ctx.tree.is_some() {
                self.parses_seen.set(self.parses_seen.get() + 1);
            }
            Ok(vec![])
        }
    }

    #[test]
    fn trait_is_object_safe_and_usable_in_a_vec() {
        let checkers: Vec<Box<dyn Checker>> = vec![Box::new(StubChecker {
            name: "stub".to_string(),
            language: None,
            globs: vec!["**/*.go"],
            parses_seen: std::rc::Rc::new(Cell::new(0)),
        })];
        let ctx = CheckContext {
            source: "",
            tree: None,
        };
        let findings = checkers[0].check(&PathBuf::from("f.go"), &ctx).unwrap();
        assert!(findings.is_empty());
    }

    #[test]
    fn registry_contains_primitive_obsession_by_name() {
        let checker = lookup("primitive-obsession").expect("registered");
        assert_eq!(checker.name(), "primitive-obsession");
    }

    #[test]
    fn lookup_returns_none_for_unknown_name() {
        assert!(lookup("does-not-exist").is_none());
    }

    #[test]
    fn grammar_cache_parses_each_language_at_most_once() {
        let cache = GrammarCache::new();
        let src = "package main\nfunc f(a, b string) {}\n";
        let tree1 = cache.parse(Language::Go, src).unwrap();
        let tree2 = cache.parse(Language::Go, src).unwrap();
        // Same cached tree handed back both times — root node byte range matches, and
        // no second parse occurred (a second real parse of different source would
        // produce a tree whose root range reflects that source instead).
        assert_eq!(
            tree1.root_node().byte_range(),
            tree2.root_node().byte_range()
        );
    }

    #[test]
    fn two_checkers_same_language_share_one_parse_and_get_independent_findings() {
        let cache = GrammarCache::new();
        let src = "package main\nfunc f(a, b string) {}\n";
        let tree = cache.parse(Language::Go, src).unwrap();
        let ctx = CheckContext {
            source: src,
            tree: Some(&tree),
        };

        let seen_a = std::rc::Rc::new(Cell::new(0));
        let seen_b = std::rc::Rc::new(Cell::new(0));
        let checker_a = StubChecker {
            name: "a".to_string(),
            language: Some(Language::Go),
            globs: vec!["**/*.go"],
            parses_seen: seen_a.clone(),
        };
        let checker_b = StubChecker {
            name: "b".to_string(),
            language: Some(Language::Go),
            globs: vec!["**/*.go"],
            parses_seen: seen_b.clone(),
        };

        checker_a.check(&PathBuf::from("f.go"), &ctx).unwrap();
        checker_b.check(&PathBuf::from("f.go"), &ctx).unwrap();

        assert_eq!(seen_a.get(), 1);
        assert_eq!(seen_b.get(), 1);
    }

    #[test]
    fn registry_contains_markdown_link_integrity_by_name() {
        let checker = lookup("markdown-link-integrity").expect("registered");
        assert_eq!(checker.name(), "markdown-link-integrity");
    }

    #[test]
    fn registry_contains_duplicate_code_by_name() {
        let checker = lookup("duplicate-code").expect("registered");
        assert_eq!(checker.name(), "duplicate-code");
    }

    #[test]
    fn registry_contains_go_file_size_by_name() {
        let checker = lookup("go-file-size").expect("registered");
        assert_eq!(checker.name(), "go-file-size");
    }

    #[test]
    fn registry_contains_a_file_size_checker_per_language() {
        for name in [
            "go-file-size",
            "typescript-file-size",
            "tsx-file-size",
            "javascript-file-size",
            "python-file-size",
            "java-file-size",
            "kotlin-file-size",
            "rust-file-size",
        ] {
            assert!(lookup(name).is_some(), "{name} should be registered");
        }
    }

    #[test]
    fn grammar_cache_refuses_a_pathologically_deep_non_rust_tree() {
        let chain = vec!["p(x)"; 20_000].join(" && ");
        let src = format!("package m\nfunc f(x int) {{\n\tif {chain} {{\n\t}}\n}}\n");
        let err = GrammarCache::new().parse(Language::Go, &src).unwrap_err();
        assert!(matches!(
            rust_cap_of(&err),
            Some(crate::rust_syntax::RustCap::Depth)
        ));
    }

    #[test]
    fn grammar_cache_accepts_a_300_branch_else_if_chain_in_typescript() {
        let branches: String = (0..300)
            .map(|i| format!(" if (x === {i}) {{ y(); }} else"))
            .collect();
        let src = format!("function f(x: number) {{{branches} {{ z(); }} }}\n");
        GrammarCache::new()
            .parse(Language::TypeScript, &src)
            .unwrap();
    }

    #[test]
    fn grammar_cache_refuses_deep_chains_in_every_supported_non_rust_language() {
        let plus = vec!["1"; 20_000].join(" + ");
        let and = vec!["x"; 20_000].join(" and ");
        let cases = [
            (Language::TypeScript, format!("const y = {plus};\n")),
            (Language::Python, format!("y = {and}\n")),
            (Language::Java, format!("class A {{ int y = {plus}; }}\n")),
        ];
        for (language, src) in cases {
            let err = GrammarCache::new().parse(language, &src).unwrap_err();
            assert!(rust_cap_of(&err).is_some(), "{language:?}");
        }
    }
}
