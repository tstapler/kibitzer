//! Rust parity guard (ADR-002): every registered check and non-checker feature is classified
//! as `Supported`, `NotApplicable` or `Planned` for Rust, and tests prove the claims
//! (reachability by `Reach`, a firing fixture, a registered name, a documented row).

/// Bumped on every change to the tables below; `docs/rust-parity.md` must carry the same date.
pub const TABLE_LAST_VERIFIED: &str = "2026-12-24";

/// The closed label set shared by the doc and (from Story 1.8) the tool output.
pub const STATUS_LABELS: [&str; 8] = [
    "Supported",
    "Supported (opt-in, enabled)",
    "Opt-in (off by default)",
    "Disabled (by config)",
    "Not applicable for Rust",
    "Planned",
    "Planned-unapproved",
    "Unmapped (no Rust parity record)",
];

mod coverage;
pub use coverage::*;

/// How a `Supported` row proves a Rust user is served.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The check's own scope/file globs match `.rs` files.
    ScopeGlob,
    /// A differently named default check serves Rust.
    Sibling(&'static str),
    /// A differently named (or own-name) check is registered but not in `default_checks()`.
    OptIn(&'static str),
    /// The named extractor produces non-empty data on a Rust fixture repo.
    ExtractorEmits(&'static str),
    /// Works on Rust only with an `architecture.scip` artifact (`docs/scip-overlay.md`).
    ScipArtifact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RustParity {
    Supported {
        via: Reach,
    },
    NotApplicable(&'static str),
    Planned {
        issue: &'static str,
        needs_approval: bool,
    },
}

/// Doc-only grouping: other-language siblings and non-code checks stay out of the mapping table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Checker,
    OtherLanguage,
    NonCode,
    Feature,
}

#[derive(Debug, Clone, Copy)]
pub struct ParityRow {
    pub name: &'static str,
    pub parity: RustParity,
    /// The Rust-specific name when it differs from `name` (existing or planned sibling).
    pub rust_name: Option<&'static str>,
    pub group: Group,
}

const fn row(name: &'static str, parity: RustParity) -> ParityRow {
    ParityRow {
        name,
        parity,
        rust_name: None,
        group: Group::Checker,
    }
}

const fn supported(name: &'static str, via: Reach) -> ParityRow {
    row(name, RustParity::Supported { via })
}

const fn not_applicable(name: &'static str, reason: &'static str) -> ParityRow {
    row(name, RustParity::NotApplicable(reason))
}

const fn planned(name: &'static str, issue: &'static str) -> ParityRow {
    row(
        name,
        RustParity::Planned {
            issue,
            needs_approval: false,
        },
    )
}

const fn unapproved(name: &'static str, issue: &'static str) -> ParityRow {
    row(
        name,
        RustParity::Planned {
            issue,
            needs_approval: true,
        },
    )
}

impl ParityRow {
    const fn rust(mut self, rust_name: &'static str) -> Self {
        self.rust_name = Some(rust_name);
        self
    }

    const fn group(mut self, group: Group) -> Self {
        self.group = group;
        self
    }
}

const fn other_language(name: &'static str, reason: &'static str) -> ParityRow {
    not_applicable(name, reason).group(Group::OtherLanguage)
}

const fn non_code(name: &'static str, reason: &'static str) -> ParityRow {
    not_applicable(name, reason).group(Group::NonCode)
}

const MARKDOWN_ONLY: &str =
    "Checks Markdown documentation rather than source code, so there is no Rust-specific version.";
const SKILL_FILES_ONLY: &str =
    "Checks Claude Code skill files rather than source code, so there is no Rust-specific version.";
const API_COMPAT_OTHER: &str =
    "Checks that language's public API; Rust is covered by `api-compat-rust`.";
const NO_INHERITANCE: &str = "Rust has no class inheritance; traits cannot carry fields or constructors, so there is no hierarchy to refactor.";

const LCOM_NOISE: &str = "Shared-field cohesion does not separate responsibilities in Rust data types, newtypes, handles and facade structs: 2 of 26 prototype findings on ripgrep, deno and servo were worth acting on.";

/// One row per `config::default_checks()` name.
pub static DEFAULT_PARITY: &[ParityRow] = &[
    supported("file-complexity-rust", Reach::ScopeGlob),
    supported("rust-ignored-error", Reach::ScopeGlob),
    supported("sentinel-return-rust", Reach::ScopeGlob),
    supported("isp-fat-interface-rust", Reach::ScopeGlob),
    supported("feature-envy-rust", Reach::ScopeGlob),
    supported("bulk-fetch-linear-scan-rust", Reach::ScopeGlob),
    supported("remove-middle-man-rust", Reach::ScopeGlob),
    supported("single-call-site-delegation-rust", Reach::ScopeGlob),
    supported("god-class", Reach::ScopeGlob),
    supported("api-compat-rust", Reach::ScopeGlob),
    other_language("api-compat-go", API_COMPAT_OTHER),
    other_language("api-compat-python", API_COMPAT_OTHER),
    other_language("api-compat-javascript", API_COMPAT_OTHER),
    other_language("api-compat-typescript", API_COMPAT_OTHER),
    other_language("api-compat-tsx", API_COMPAT_OTHER),
    other_language(
        "go-package-size-hook",
        "Applies to Go packages only; it has no Rust counterpart.",
    ),
    supported("inline-ignore", Reach::ScopeGlob),
    non_code("markdown-link-integrity", MARKDOWN_ONLY),
    supported(
        "primitive-obsession",
        Reach::OptIn("primitive-obsession-rust"),
    )
    .rust("primitive-obsession-rust"),
    supported("file-complexity", Reach::Sibling("file-complexity-rust"))
        .rust("file-complexity-rust"),
    supported("duplicate-code", Reach::ScopeGlob),
    supported("duplicate-code-cross-file", Reach::ScopeGlob),
    not_applicable("remove-subclass", NO_INHERITANCE),
    supported(
        "extract-superclass",
        Reach::OptIn("extract-superclass-rust"),
    )
    .rust("extract-superclass-rust"),
    not_applicable("collapse-hierarchy", NO_INHERITANCE),
    not_applicable(
        "push-down-method",
        "Trait methods cannot be pushed down into implementors the way class methods move to subclasses.",
    ),
    not_applicable("push-down-field", NO_INHERITANCE),
    supported("pull-up-method", Reach::OptIn("pull-up-method-rust")).rust("pull-up-method-rust"),
    not_applicable("pull-up-constructor-body", NO_INHERITANCE),
    not_applicable("pull-up-field", NO_INHERITANCE),
    not_applicable(
        "go-blank-imports",
        "Rust has no blank-import pitfall; `use x as _` is the required form for trait-only imports.",
    ),
    supported("go-ignored-error", Reach::Sibling("rust-ignored-error")).rust("rust-ignored-error"),
    supported("go-error-context", Reach::OptIn("rust-error-context")).rust("rust-error-context"),
    not_applicable(
        "go-type-switch-density",
        "Rust `match` is exhaustive, so the compiler already reports a missing variant instead of a density check.",
    ),
    not_applicable(
        "introduce-special-case",
        "Rust `Option` and `Result` combinators already are the special-case object this check suggests.",
    ),
    not_applicable(
        "go-encapsulate-collection",
        "The borrow checker already stops callers mutating a collection field they only hold by shared reference.",
    ),
    supported(
        "go-encapsulate-variable",
        Reach::ExtractorEmits("cross_module_writes"),
    ),
    not_applicable(
        "go-type-switch-clustering",
        "Rust `match` is exhaustive, so the compiler already reports a missing variant instead of a clustering check.",
    ),
    supported(
        "go-bulk-fetch-linear-scan",
        Reach::Sibling("bulk-fetch-linear-scan-rust"),
    )
    .rust("bulk-fetch-linear-scan-rust"),
    supported(
        "go-table-driven-test-candidate",
        Reach::OptIn("table-driven-test-candidate-rust"),
    )
    .rust("table-driven-test-candidate-rust"),
    supported("java-error-context", Reach::OptIn("rust-error-context")).rust("rust-error-context"),
    supported(
        "sentinel-return-java",
        Reach::Sibling("sentinel-return-rust"),
    )
    .rust("sentinel-return-rust"),
    supported(
        "sentinel-return-kotlin",
        Reach::Sibling("sentinel-return-rust"),
    )
    .rust("sentinel-return-rust"),
    supported(
        "sentinel-return-javascript",
        Reach::Sibling("sentinel-return-rust"),
    )
    .rust("sentinel-return-rust"),
    other_language(
        "go-file-size",
        "Applies to Go files only; Rust files use `rust-file-size`.",
    ),
    supported("go-package-size", Reach::OptIn("package-size-rust")).rust("package-size-rust"),
    supported("parameter-object", Reach::OptIn("parameter-object-rust"))
        .rust("parameter-object-rust"),
    other_language(
        "typescript-file-size",
        "Applies to TypeScript files only; Rust files use `rust-file-size`.",
    ),
    other_language(
        "tsx-file-size",
        "Applies to TSX files only; Rust files use `rust-file-size`.",
    ),
    other_language(
        "javascript-file-size",
        "Applies to JavaScript files only; Rust files use `rust-file-size`.",
    ),
    other_language(
        "python-file-size",
        "Applies to Python files only; Rust files use `rust-file-size`.",
    ),
    other_language(
        "java-file-size",
        "Applies to Java files only; Rust files use `rust-file-size`.",
    ),
    other_language(
        "kotlin-file-size",
        "Applies to Kotlin files only; Rust files use `rust-file-size`.",
    ),
    supported("rust-file-size", Reach::ScopeGlob),
    supported("remove-setting-method-rust", Reach::ScopeGlob),
    other_language(
        "bash-file-size",
        "Applies to shell scripts only; Rust files use `rust-file-size`.",
    ),
    other_language(
        "syntax-rules-go",
        "Applies to Go files only; Rust files use `syntax-rules-rust`.",
    ),
    other_language(
        "syntax-rules-typescript",
        "Applies to TypeScript files only; Rust files use `syntax-rules-rust`.",
    ),
    other_language(
        "syntax-rules-tsx",
        "Applies to TSX files only; Rust files use `syntax-rules-rust`.",
    ),
    other_language(
        "syntax-rules-javascript",
        "Applies to JavaScript files only; Rust files use `syntax-rules-rust`.",
    ),
    other_language(
        "syntax-rules-python",
        "Applies to Python files only; Rust files use `syntax-rules-rust`.",
    ),
    other_language(
        "syntax-rules-java",
        "Applies to Java files only; Rust files use `syntax-rules-rust`.",
    ),
    other_language(
        "syntax-rules-kotlin",
        "Applies to Kotlin files only; Rust files use `syntax-rules-rust`.",
    ),
    supported("syntax-rules-rust", Reach::ScopeGlob),
    other_language(
        "syntax-rules-bash",
        "Applies to shell scripts only; Rust files use `syntax-rules-rust`.",
    ),
    other_language(
        "comment-quality-go",
        "Applies to Go files only; Rust files use `comment-quality-rust`.",
    ),
    other_language(
        "comment-quality-typescript",
        "Applies to TypeScript files only; Rust files use `comment-quality-rust`.",
    ),
    other_language(
        "comment-quality-tsx",
        "Applies to TSX files only; Rust files use `comment-quality-rust`.",
    ),
    other_language(
        "comment-quality-javascript",
        "Applies to JavaScript files only; Rust files use `comment-quality-rust`.",
    ),
    other_language(
        "comment-quality-python",
        "Applies to Python files only; Rust files use `comment-quality-rust`.",
    ),
    other_language(
        "comment-quality-java",
        "Applies to Java files only; Rust files use `comment-quality-rust`.",
    ),
    other_language(
        "comment-quality-kotlin",
        "Applies to Kotlin files only; Rust files use `comment-quality-rust`.",
    ),
    supported("comment-quality-rust", Reach::ScopeGlob),
    other_language(
        "comment-quality-bash",
        "Applies to shell scripts only; Rust files use `comment-quality-rust`.",
    ),
    non_code("repetitive-sentence-structure", MARKDOWN_ONLY),
    non_code("missing-paragraph-break", MARKDOWN_ONLY),
    non_code("claude-skill-frontmatter", SKILL_FILES_ONLY),
    non_code("claude-skill-xref", SKILL_FILES_ONLY),
    non_code("claude-skill-dangling-symlink", SKILL_FILES_ONLY),
];

/// One row per registered checker name that no default check runs (and is not a default's engine).
pub static NON_DEFAULT_PARITY: &[ParityRow] = &[
    supported("java-ignored-error", Reach::Sibling("rust-ignored-error"))
        .rust("rust-ignored-error"),
    other_language(
        "typescript-ignored-error",
        "Applies to TypeScript files only; Rust files use `rust-ignored-error`.",
    ),
    other_language(
        "javascript-ignored-error",
        "Applies to JavaScript files only; Rust files use `rust-ignored-error`.",
    ),
    other_language(
        "python-ignored-error",
        "Applies to Python files only; Rust files use `rust-ignored-error`.",
    ),
    other_language(
        "kotlin-ignored-error",
        "Applies to Kotlin files only; Rust files use `rust-ignored-error`.",
    ),
    other_language(
        "typescript-lost-exception-cause",
        "Applies to TypeScript files only; Rust files use `lost-error-cause-rust`.",
    ),
    other_language(
        "javascript-lost-exception-cause",
        "Applies to JavaScript files only; Rust files use `lost-error-cause-rust`.",
    ),
    other_language(
        "python-lost-exception-cause",
        "Applies to Python files only; Rust files use `lost-error-cause-rust`.",
    ),
    other_language(
        "kotlin-lost-exception-cause",
        "Applies to Kotlin files only; Rust files use `lost-error-cause-rust`.",
    ),
    other_language(
        "typescript-error-context",
        "Applies to TypeScript files only; Rust files use `rust-error-context`.",
    ),
    other_language(
        "javascript-error-context",
        "Applies to JavaScript files only; Rust files use `rust-error-context`.",
    ),
    other_language(
        "python-error-context",
        "Applies to Python files only; Rust files use `rust-error-context`.",
    ),
    other_language(
        "kotlin-error-context",
        "Applies to Kotlin files only; Rust files use `rust-error-context`.",
    ),
    not_applicable(
        "java-swallowed-interrupt",
        "Rust has no checked thread interruption, so there is no swallowed interrupt to flag.",
    ),
    supported(
        "java-lost-exception-cause",
        Reach::OptIn("lost-error-cause-rust"),
    )
    .rust("lost-error-cause-rust"),
    supported("duplicate-code-fuzzy", Reach::ScopeGlob),
    supported("split-loop-rust", Reach::ScopeGlob),
    supported("primitive-obsession-rust", Reach::ScopeGlob),
    supported("rust-error-context", Reach::ScopeGlob),
    supported("test-no-assertion-rust", Reach::ScopeGlob),
    supported("lost-error-cause-rust", Reach::ScopeGlob),
    supported("table-driven-test-candidate-rust", Reach::ScopeGlob),
    supported("import-cycles", Reach::ExtractorEmits("import_graph")),
    supported("package-size-rust", Reach::ExtractorEmits("import_graph")),
    supported("instability", Reach::ExtractorEmits("import_graph")),
    supported("layering", Reach::ExtractorEmits("import_graph")),
    supported("coupling", Reach::ExtractorEmits("import_graph")),
    supported("component-deps", Reach::ExtractorEmits("import_graph")),
    supported(
        "dip-concrete-coupling",
        Reach::ExtractorEmits("import_graph"),
    ),
    supported("content-rules", Reach::ExtractorEmits("declarations")),
    supported("naming-rules", Reach::ExtractorEmits("declarations")),
    not_applicable("lcom", LCOM_NOISE),
    supported(
        "extract-superclass-rust",
        Reach::OptIn("extract-superclass-rust"),
    ),
    supported(
        "parameter-object-rust",
        Reach::OptIn("parameter-object-rust"),
    ),
    supported("pull-up-method-rust", Reach::OptIn("pull-up-method-rust")),
    supported(
        "isp-fat-interface",
        Reach::Sibling("isp-fat-interface-rust"),
    )
    .rust("isp-fat-interface-rust"),
    supported(
        "single-call-site-delegation",
        Reach::Sibling("single-call-site-delegation-rust"),
    )
    .rust("single-call-site-delegation-rust"),
    supported(
        "remove-middle-man",
        Reach::Sibling("remove-middle-man-rust"),
    )
    .rust("remove-middle-man-rust"),
    supported(
        "remove-setting-method",
        Reach::Sibling("remove-setting-method-rust"),
    )
    .rust("remove-setting-method-rust"),
    supported("feature-envy", Reach::Sibling("feature-envy-rust")).rust("feature-envy-rust"),
    not_applicable(
        "unreferenced-private-symbol",
        "The `dead_code` rustc lint already reports unused private items.",
    ),
    not_applicable(
        "go-package-focus",
        "Measures Go package build cost, which has no equivalent in Cargo crates and modules.",
    ),
    other_language("api-compat-java", API_COMPAT_OTHER),
    other_language("api-compat-kotlin", API_COMPAT_OTHER),
    other_language(
        "split-loop-go",
        "Applies to Go files only; Rust files use `split-loop-rust`.",
    ),
    other_language(
        "split-loop-java",
        "Applies to Java files only; Rust files use `split-loop-rust`.",
    ),
    other_language(
        "split-loop-kotlin",
        "Applies to Kotlin files only; Rust files use `split-loop-rust`.",
    ),
    other_language(
        "split-loop-python",
        "Applies to Python files only; Rust files use `split-loop-rust`.",
    ),
    other_language(
        "remove-middle-man-python",
        "Applies to Python files only; Rust files use `remove-middle-man-rust`.",
    ),
    other_language(
        "remove-middle-man-java",
        "Applies to Java files only; Rust files use `remove-middle-man-rust`.",
    ),
    other_language(
        "remove-middle-man-kotlin",
        "Applies to Kotlin files only; Rust files use `remove-middle-man-rust`.",
    ),
    other_language(
        "single-call-site-delegation-python",
        "Applies to Python files only; Rust files use `single-call-site-delegation-rust`.",
    ),
    other_language(
        "single-call-site-delegation-java",
        "Applies to Java files only; Rust files use `single-call-site-delegation-rust`.",
    ),
    other_language(
        "single-call-site-delegation-kotlin",
        "Applies to Kotlin files only; Rust files use `single-call-site-delegation-rust`.",
    ),
    other_language(
        "unreferenced-private-symbol-python",
        "Applies to Python files only; the `dead_code` rustc lint already reports unused private items in Rust.",
    ),
    other_language(
        "unreferenced-private-symbol-java",
        "Applies to Java files only; the `dead_code` rustc lint already reports unused private items in Rust.",
    ),
    other_language(
        "unreferenced-private-symbol-kotlin",
        "Applies to Kotlin files only; the `dead_code` rustc lint already reports unused private items in Rust.",
    ),
    other_language(
        "package-size-typescript",
        "Applies to TypeScript files only; Rust files use `package-size-rust`.",
    ),
    other_language(
        "package-size-javascript",
        "Applies to JavaScript files only; Rust files use `package-size-rust`.",
    ),
    other_language(
        "package-size-python",
        "Applies to Python files only; Rust files use `package-size-rust`.",
    ),
    other_language(
        "package-size-java",
        "Applies to Java files only; Rust files use `package-size-rust`.",
    ),
    other_language(
        "package-size-kotlin",
        "Applies to Kotlin files only; Rust files use `package-size-rust`.",
    ),
    other_language(
        "isp-fat-interface-typescript",
        "Applies to TypeScript files only; Rust files use `isp-fat-interface-rust`.",
    ),
    other_language(
        "isp-fat-interface-java",
        "Applies to Java files only; Rust files use `isp-fat-interface-rust`.",
    ),
    other_language(
        "isp-fat-interface-kotlin",
        "Applies to Kotlin files only; Rust files use `isp-fat-interface-rust`.",
    ),
    other_language(
        "test-no-assertion-go",
        "Applies to Go files only; Rust files use `test-no-assertion-rust`.",
    ),
    other_language(
        "test-no-assertion-typescript",
        "Applies to TypeScript files only; Rust files use `test-no-assertion-rust`.",
    ),
    other_language(
        "test-no-assertion-javascript",
        "Applies to JavaScript files only; Rust files use `test-no-assertion-rust`.",
    ),
    other_language(
        "test-no-assertion-java",
        "Applies to Java files only; Rust files use `test-no-assertion-rust`.",
    ),
    other_language(
        "test-no-assertion-python",
        "Applies to Python files only; Rust files use `test-no-assertion-rust`.",
    ),
    other_language(
        "test-no-assertion-kotlin",
        "Applies to Kotlin files only; Rust files use `test-no-assertion-rust`.",
    ),
    other_language(
        "file-complexity-typescript",
        "Applies to TypeScript files only; Rust files use `file-complexity-rust`.",
    ),
    other_language(
        "file-complexity-javascript",
        "Applies to JavaScript files only; Rust files use `file-complexity-rust`.",
    ),
    other_language(
        "file-complexity-python",
        "Applies to Python files only; Rust files use `file-complexity-rust`.",
    ),
    other_language(
        "file-complexity-java",
        "Applies to Java files only; Rust files use `file-complexity-rust`.",
    ),
    other_language(
        "file-complexity-kotlin",
        "Applies to Kotlin files only; Rust files use `file-complexity-rust`.",
    ),
    other_language(
        "bulk-fetch-linear-scan-typescript",
        "Applies to TypeScript files only; Rust files use `bulk-fetch-linear-scan-rust`.",
    ),
    other_language(
        "bulk-fetch-linear-scan-javascript",
        "Applies to JavaScript files only; Rust files use `bulk-fetch-linear-scan-rust`.",
    ),
    other_language(
        "bulk-fetch-linear-scan-python",
        "Applies to Python files only; Rust files use `bulk-fetch-linear-scan-rust`.",
    ),
    other_language(
        "sentinel-return-typescript",
        "Applies to TypeScript files only; Rust files use `sentinel-return-rust`.",
    ),
    other_language(
        "primitive-obsession-typescript",
        "Applies to TypeScript files only; Rust files use `primitive-obsession-rust`.",
    ),
    other_language(
        "primitive-obsession-java",
        "Applies to Java files only; Rust files use `primitive-obsession-rust`.",
    ),
    other_language(
        "primitive-obsession-kotlin",
        "Applies to Kotlin files only; Rust files use `primitive-obsession-rust`.",
    ),
    other_language(
        "sentinel-return-python",
        "Applies to Python files only; Rust files use `sentinel-return-rust`.",
    ),
    non_code("sentence-length-uniformity", MARKDOWN_ONLY),
    non_code("hollow-qualifier-phrasing", MARKDOWN_ONLY),
    non_code("filler-phrase-density", MARKDOWN_ONLY),
    non_code("formulaic-ai-openers", MARKDOWN_ONLY),
    non_code("em-dash-overuse", MARKDOWN_ONLY),
    non_code("ai-vocabulary-density", MARKDOWN_ONLY),
];

/// MCP tools and commands that are not checkers (exempt from the stale-row test).
pub static FEATURE_PARITY: &[ParityRow] = &[
    supported("list_supertypes", Reach::ExtractorEmits("type_edges")).group(Group::Feature),
    supported("list_subtypes", Reach::ExtractorEmits("type_edges")).group(Group::Feature),
    supported("hotspots", Reach::ExtractorEmits("complexity")).group(Group::Feature),
    supported("list_callers", Reach::ScipArtifact).group(Group::Feature),
    supported("list_callees", Reach::ScipArtifact).group(Group::Feature),
    supported("affected", Reach::ExtractorEmits("cargo_manifest")).group(Group::Feature),
    supported("split-refactor-ops", Reach::ExtractorEmits("rust_split_plan")).group(Group::Feature),
    not_applicable(
        "unwrap-expect-context",
        "Unwrap and expect misuse is already covered by the clippy `unwrap_used` and `expect_used` lints.",
    )
    .group(Group::Feature),
];

/// The open issue a `Planned` row (by check name or Rust sibling name) is tracked in.
pub fn planned_issue(name: &str) -> Option<&'static str> {
    all_rows().find_map(|(_, r)| match r.parity {
        RustParity::Planned { issue, .. } if r.name == name || r.rust_name == Some(name) => {
            Some(issue)
        }
        _ => None,
    })
}

/// `Planned` Rust sibling names are legal doc tokens before the sibling is registered.
pub fn planned_sibling_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = all_rows().filter_map(|(_, r)| r.rust_name).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// Which table a row lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Table {
    Default,
    NonDefault,
    Feature,
}

pub fn all_rows() -> impl Iterator<Item = (Table, &'static ParityRow)> {
    DEFAULT_PARITY
        .iter()
        .map(|r| (Table::Default, r))
        .chain(NON_DEFAULT_PARITY.iter().map(|r| (Table::NonDefault, r)))
        .chain(FEATURE_PARITY.iter().map(|r| (Table::Feature, r)))
}

/// Finds `name` in the default or non-default table (the `Sibling` lookup searches both).
pub fn find_checker_row(name: &str) -> Option<(Table, &'static ParityRow)> {
    all_rows().find(|(table, r)| *table != Table::Feature && r.name == name)
}

/// The label a row prints under in the doc matrix.
pub fn status_label(table: Table, parity: &RustParity) -> &'static str {
    match parity {
        // A non-default Go-named check whose Rust sibling is on by default is Supported for
        // Rust: the sibling, not the named check, is what a Rust user runs.
        RustParity::Supported {
            via: Reach::Sibling(target),
        } if table == Table::NonDefault => {
            find_checker_row(target).map_or(STATUS_LABELS[2], |(t, r)| status_label(t, &r.parity))
        }
        RustParity::Supported { .. } if table == Table::NonDefault => STATUS_LABELS[2],
        RustParity::Supported {
            via: Reach::OptIn(_) | Reach::ScipArtifact,
        } => STATUS_LABELS[2],
        RustParity::Supported { .. } => STATUS_LABELS[0],
        RustParity::NotApplicable(_) => STATUS_LABELS[4],
        RustParity::Planned {
            needs_approval: true,
            ..
        } => STATUS_LABELS[6],
        RustParity::Planned { .. } => STATUS_LABELS[5],
    }
}

/// The parenthesised detail field of a matrix line.
pub fn status_detail(table: Table, parity: &RustParity) -> String {
    match parity {
        RustParity::NotApplicable(reason) => format!("(reason: {reason})"),
        RustParity::Planned { issue, .. } => format!("(see {issue})"),
        RustParity::Supported { .. } if status_label(table, parity) == STATUS_LABELS[2] => {
            "(enable: see [opt-in](#opt-in))".to_string()
        }
        RustParity::Supported { .. } => String::new(),
    }
}

/// One line of a doc matrix table; the doc must contain it verbatim.
pub fn matrix_line(table: Table, r: &ParityRow) -> String {
    let approval = match r.parity {
        RustParity::Planned {
            needs_approval: true,
            ..
        } => "no",
        RustParity::Planned { .. } => "n/a",
        _ => "n/a",
    };
    format!(
        "| `{}` | {} | {} | {} |",
        r.name,
        status_label(table, &r.parity),
        status_detail(table, &r.parity),
        approval
    )
}

/// One line of the mapping table ("the check you know" to its Rust name).
pub fn mapping_line(table: Table, r: &ParityRow) -> String {
    let rust = match (&r.parity, r.rust_name) {
        (RustParity::NotApplicable(_), _) => "(no Rust equivalent)".to_string(),
        (_, Some(n)) => format!("`{n}`"),
        (_, None) => "same name".to_string(),
    };
    let on = match status_label(table, &r.parity) {
        l if l == STATUS_LABELS[0] => "default",
        l if l == STATUS_LABELS[2] => "opt-in",
        _ => "not yet available",
    };
    format!("| `{}` | {} | {} |", r.name, rust, on)
}

/// The shared N/A-reason quality bar (non-empty, at most 200 chars, no placeholder, capitalised);
/// the language parity guard reuses it.
#[cfg(test)]
pub(crate) fn reason_quality_errors(subject: &str, reason: &str) -> Vec<String> {
    if reason.trim().is_empty() {
        return vec![format!("`{subject}`: NotApplicable reason is empty")];
    }
    let quality =
        |ok: bool, what: &str| (!ok).then(|| format!("`{subject}`: N/A reason {what}: {reason:?}"));
    let mut errors = Vec::new();
    errors.extend(quality(reason.len() <= 200, "exceeds 200 characters"));
    errors.extend(quality(
        !reason.contains("TODO") && !reason.contains("#TBD"),
        "contains a placeholder",
    ));
    errors.extend(quality(
        reason.chars().next().is_some_and(char::is_uppercase),
        "does not start with a capital letter",
    ));
    errors
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod wording_pins;

/// The day-one checks' fixture messages, for the exemption test in `checkers::rust_errors`.
#[cfg(test)]
pub(crate) fn day_one_messages() -> String {
    fixtures::day_one_messages()
}
