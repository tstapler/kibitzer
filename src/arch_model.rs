//! Domain types for the shared, repo-scoped architecture model — `ArchModel` and its
//! constituent types — plus this crate's I/O-owning helper layer for building one:
//! `collect_repo_files` (walk + import graph + file reads) and `load_cached_model`
//! (cache lookup, falling back to `collect_repo_files` + `build_model`). Every consumer
//! (CLI `architecture export`/`diagram`, MCP query tools, LSP symbol mapper/index) shares
//! these instead of reimplementing walk-and-parse itself.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::arch_assemble::{AssembleParams, RepoBuild, assemble, build_repo_model};
use crate::checker::Language;
use crate::file_facts::{ExtractCtx, PackageSource, extract_file_facts};
use crate::import_graph::{ImportEdge, ImportGraph};
use crate::symbol_extract::{RawCallSite, RawFieldAccessSite, RawTypeRelationSite};

/// Wall time per phase of one architecture build. Always measured (an `Instant` pair per
/// phase, per-file ones included, is noise next to a tree-sitter parse); printed to stderr
/// only when `KIBITZER_ARCH_TIMING` is set, see `timing_enabled`. `walk`/`import_graph`/
/// `read` come from `collect_repo_files_timed`, `parse`..`overlay` from `build_model_timed`,
/// `serialize` from `arch_export::run_export`; a phase a caller did not run stays zero.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ArchBuildTimings {
    pub walk: Duration,
    pub import_graph: Duration,
    pub read: Duration,
    pub parse: Duration,
    pub extract: Duration,
    pub resolve: Duration,
    pub overlay: Duration,
    pub serialize: Duration,
    pub total: Duration,
}

impl ArchBuildTimings {
    pub fn phase_sum(&self) -> Duration {
        self.walk
            + self.import_graph
            + self.read
            + self.parse
            + self.extract
            + self.resolve
            + self.overlay
            + self.serialize
    }

    /// Copies the phases `other` measured (`other`'s zero phases leave `self` unchanged).
    pub fn merge(&mut self, other: &ArchBuildTimings) {
        self.walk += other.walk;
        self.import_graph += other.import_graph;
        self.read += other.read;
        self.parse += other.parse;
        self.extract += other.extract;
        self.resolve += other.resolve;
        self.overlay += other.overlay;
        self.serialize += other.serialize;
    }

    /// One `[kibitzer] timing <phase> <ms>` line per phase, then `other` (total minus the
    /// phases) and `total`.
    pub fn report(&self) -> String {
        let phases = [
            ("walk", self.walk),
            ("import_graph", self.import_graph),
            ("read", self.read),
            ("parse", self.parse),
            ("extract", self.extract),
            ("resolve", self.resolve),
            ("overlay", self.overlay),
            ("serialize", self.serialize),
            ("other", self.total.saturating_sub(self.phase_sum())),
            ("total", self.total),
        ];
        phases
            .iter()
            .map(|(name, d)| format!("[kibitzer] timing {name} {:.1} ms\n", d.as_secs_f64() * 1e3))
            .collect()
    }
}

/// True when `KIBITZER_ARCH_TIMING` is set to anything but empty or `0`.
pub fn timing_enabled() -> bool {
    std::env::var("KIBITZER_ARCH_TIMING").is_ok_and(|v| !v.is_empty() && v != "0")
}

/// The kind of a single extracted symbol. Exhaustively matched by every consumer (the
/// diagram renderer, the LSP `SymbolKind` mapper, the MCP `kind` filter) so a new kind
/// can't silently be missed by a stringly-typed comparison.
#[derive(Hash, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SymbolKind {
    Type,
    Interface,
    Function,
    Method,
}

impl SymbolKind {
    /// `"method"`/`"function"` for finding messages — shared by
    /// `unreferenced_symbols`/`single_call_site_delegation`, whose findings both read as
    /// "this {kind} ...". `Type`/`Interface` fall back to `"function"` since neither
    /// checker ever calls this for those kinds (both filter to `Function`/`Method`
    /// candidates only).
    pub fn function_or_method_word(self) -> &'static str {
        match self {
            SymbolKind::Method => "method",
            _ => "function",
        }
    }
}

/// How deep a consumer wants to look: package/component granularity, or down to
/// individual symbols. Threaded through every consumer's "how deep" parameter (CLI
/// `--level`, MCP `level` field, diagram renderer) instead of each interface inventing
/// its own depth flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModelLevel {
    Component,
    Code,
}

/// One extracted type/interface/function/method declaration.
///
/// `id` is deterministic and owner-qualified (`"{package_path}::{parent}.{name}"` for
/// methods, else `"{package_path}::{name}"`) so it's re-derivable across runs without a
/// lookup table, and so two same-named methods on different types in one package don't
/// collide.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymbolNode {
    pub id: String,
    pub name: String,
    pub kind: SymbolKind,
    pub file: PathBuf,
    pub line: usize,
    pub exported: bool,
    /// Set for methods: the name of the owning type. `None` for types, interfaces, and
    /// free functions.
    pub parent: Option<String>,
    /// True iff this `Function`/`Method`'s entire body is one statement that's a bare
    /// call or `return <call>` — Fowler's *Inline Function* shape (see
    /// `unreferenced_symbols::UnreferencedPrivateSymbolChecker`'s sibling checker,
    /// `single_call_site_delegation::SingleCallSiteDelegationChecker`, issue #48). Set for
    /// Go/TS/Tsx/JS (`symbol_extract::call_graph_supports`), Python/Java/Kotlin
    /// (`delegation_shape`) and Rust; `false` for every other language, same
    /// "no evidence, not zero usage" stance as `call_edges` itself. Always `false` for
    /// `Type`/`Interface` symbols. `#[serde(default)]` so a `SymbolNode` cached to
    /// `cache.json` before this field existed still deserializes (same additive-field
    /// precedent as `ArchFinding::severity_override`).
    #[serde(default)]
    pub is_pure_delegation: bool,
    /// True iff this `Method`/`Function`'s entire body is one `return <literal>` (number,
    /// string, bool, nil/null/undefined). Same language scope and cache-compat stance as
    /// `is_pure_delegation`; input to the `remove-subclass` checker.
    #[serde(default)]
    pub is_constant_return: bool,
    /// Receiver field a pure-delegation method routes through (`s.inner.Foo()` → `inner`).
    #[serde(default)]
    pub delegation_field: Option<String>,
    /// `(name, type_text)` per declared parameter, receiver excluded.
    #[serde(default)]
    pub params: Vec<(String, String)>,
    /// A same-package bare name occurs in a value position; lexical shadowing is not resolved.
    #[serde(default)]
    pub used_as_value: bool,
    /// 1-indexed inclusive last line of a `Method`/`Function` body, for slicing source text
    /// (pull-up checkers). `None` where not populated; `#[serde(default)]` for old caches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_line: Option<usize>,
    /// The five Rust provenance fields below are omitted from JSON when unset, so non-Rust
    /// `arch-export` output stays byte-identical.
    /// Rust: inside an `impl Trait for X` block, so the signature is fixed by the trait.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_trait_impl: bool,
    /// Rust: inside `#[cfg(test)]`/`#[test]` code (`RustProdContext`); path-based test-file
    /// detection cannot see inline test modules.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_test_code: bool,
    /// Rust: the implemented trait (`Display` for `impl fmt::Display for X`), generic args kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via_trait: Option<String>,
    /// Rust: a `Function` with a body declared inside a `trait`; `parent` is the trait.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_trait_default: bool,
    /// Rust: the body textually contains `self.` or `Self::` (accessor/field exclusion for
    /// `pull-up-method`; `field_access_supports` is Go-only).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accesses_self: bool,
}

/// One package/module-directory node in `ArchModel` — a path (matching `ImportGraph`'s
/// node key), the files under it, and its `SymbolNode`s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackageNode {
    pub path: String,
    pub files: Vec<PathBuf>,
    pub symbols: Vec<SymbolNode>,
}

impl PackageNode {
    /// Whether this package declares any `Type`/`Interface` symbol at all. A
    /// pure-function/utility package (all `Function`/`Method`, no types) has no type
    /// surface for [`abstractness`](Self::abstractness) to describe — a caller comparing
    /// packages by "concreteness" should skip a package this returns `false` for, rather
    /// than reading its `abstractness() == 0.0` default as "concrete."
    pub fn has_type_level_symbols(&self) -> bool {
        self.symbols
            .iter()
            .any(|s| matches!(s.kind, SymbolKind::Type | SymbolKind::Interface))
    }

    /// Robert Martin's Abstractness metric: the fraction of this package's
    /// type-level (`Type`/`Interface`) symbols that are `Interface`. `Function`/`Method`
    /// symbols aren't counted — abstractness is about the type surface, not free
    /// functions. A package with no `Type`/`Interface` symbols at all has no type surface
    /// to measure and returns `0.0` here as a harmless default for arithmetic — check
    /// [`has_type_level_symbols`](Self::has_type_level_symbols) first if that "no types at
    /// all" case needs to be told apart from "types exist, none are interfaces."
    pub fn abstractness(&self) -> f64 {
        let mut interfaces = 0usize;
        let mut total = 0usize;
        for symbol in &self.symbols {
            match symbol.kind {
                SymbolKind::Interface => {
                    interfaces += 1;
                    total += 1;
                }
                SymbolKind::Type => total += 1,
                SymbolKind::Function | SymbolKind::Method => {}
            }
        }
        if total == 0 {
            0.0
        } else {
            interfaces as f64 / total as f64
        }
    }
}

/// What a `build_model` run excluded and why, embedded in `ArchModel` so a consumer
/// never mistakes "pruned" for "doesn't exist," and never mistakes "no supported
/// language in this file" for "no code here."
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PruningSummary {
    pub include_private: bool,
    pub excluded_dirs: Vec<String>,
    pub generated_files_skipped: usize,
    pub private_symbols_skipped: usize,
    /// The `SymbolNode::id` of every symbol excluded specifically by
    /// `include_private: false` (the ids counted in `private_symbols_skipped`).
    pub pruned_symbol_ids: Vec<String>,
    /// Files that were attempted but didn't parse cleanly — a path list (not just a
    /// count) so a consumer can identify *which* files failed.
    pub files_with_parse_errors: Vec<PathBuf>,
    /// Files under scope with no recognized extension at all — distinct from a parse
    /// error, since the file was never even attempted.
    pub unsupported_language_files: usize,
    /// Denominator so a consumer can compute the unsupported fraction without a second
    /// pass over the repo.
    pub total_files_scanned: usize,
}

/// One call edge. `to` is a `SymbolNode::id` when `resolved`; otherwise it's the call
/// site's raw, unresolved callee text (e.g. `"pkg.Qux"`) — never silently dropped, so a
/// consumer can still see what the call site named (see `resolve_call_edges`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallEdge {
    pub from: String,
    pub to: String,
    pub resolved: bool,
    pub file: PathBuf,
    pub line: usize,
    /// Omitted from JSON when heuristic, so output without a SCIP artifact is unchanged.
    #[serde(default, skip_serializing_if = "EdgeSource::is_heuristic")]
    pub source: EdgeSource,
    /// The SCIP index says the target is outside the indexed code.
    #[serde(skip)]
    pub external: bool,
}

/// Which resolver decided a [`CallEdge`]'s target.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EdgeSource {
    #[default]
    Heuristic,
    Scip,
}

impl EdgeSource {
    pub fn is_heuristic(&self) -> bool {
        *self == Self::Heuristic
    }
}

/// Whether a [`FieldAccessEdge`] reads or writes the field. v1 write-detection is
/// syntactic only (see `FieldAccessEdge`'s doc comment) — a case this doesn't recognize as
/// a write (e.g. `&recv.Field` handed to something that mutates it indirectly) is counted
/// as `Read`. Known ceiling, not fixed for v1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccessKind {
    Read,
    Write,
}

/// One field access: a method reading or writing a struct field on its own receiver
/// (`recv.Field`), found by matching a `selector_expression`'s operand against the
/// enclosing method's receiver identifier. Go-only for v1 — the same "reuse existing
/// per-language coverage" scoping `RawCallSite`/`call_graph_supports` already applies to
/// the call graph.
///
/// `to` is a synthetic field id (`"{package}::{type}.{field}"`, matching `SymbolNode::id`'s
/// owner-qualified scheme) rather than a `SymbolNode::id` — fields aren't `SymbolNode`s
/// (`SymbolKind` has no `Field` variant). Unlike `CallEdge`, there is no "unresolved"
/// variant: a site whose accessed name doesn't match any field declared on the receiver's
/// type (e.g. a value passed to a call on that selector, or a typo the compiler would have
/// caught) is simply dropped during resolution rather than kept as a guess.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldAccessEdge {
    pub from: String,
    pub to: String,
    pub access: AccessKind,
    pub file: PathBuf,
    pub line: usize,
}

/// Whether a `TypeRelationEdge` is an inheritance ("is-a") or interface-satisfaction
/// relationship. `None` on the edge itself (not this enum) covers the rare case where
/// source syntax doesn't disambiguate and resolution couldn't either — see
/// `TypeRelationEdge`'s doc comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TypeRelationKind {
    Extends,
    Implements,
}

/// One type-hierarchy edge. `to` is a `SymbolNode::id` when `resolved`, else the raw
/// supertype/interface text — never dropped, matching `CallEdge`'s convention (an
/// unresolved target is often a legitimate external/vendored/stdlib base, not a typo).
/// `kind` is `None` only when neither source syntax nor resolution can disambiguate
/// `extends`/`implements` — never guess this away (e.g. no `kind.unwrap_or(Extends)`).
/// `None` is common (every unresolved Go embed, every ambiguous Kotlin bare-`type` entry),
/// not a rare corner case.
///
/// v1 scope note: Go interface satisfaction is only captured via explicit embedding
/// (struct-embeds-struct, interface-embeds-interface). Go's *structural* satisfaction (a
/// type implements an interface purely via a matching method set, no embedding keyword) is
/// out of scope and a fast-follow — see `list_supertypes`/`list_subtypes`'s tool
/// descriptions in `mcp.rs` for the consumer-facing version of this same caveat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypeRelationEdge {
    pub from: String,
    pub to: String,
    pub kind: Option<TypeRelationKind>,
    pub resolved: bool,
    pub file: PathBuf,
    pub line: usize,
}

/// Serializes the inner alias maps in key order: a `HashMap` iterates randomly, which made two
/// exports of the same tree differ in bytes (Story 2.2.3).
fn serialize_sorted_aliases<S: serde::Serializer>(
    aliases: &BTreeMap<PathBuf, HashMap<String, String>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let sorted: BTreeMap<&PathBuf, BTreeMap<&String, &String>> = aliases
        .iter()
        .map(|(file, map)| (file, map.iter().collect()))
        .collect();
    sorted.serialize(serializer)
}

/// The shared, repo-scoped architecture model: packages (keyed by path), the import
/// edges between them, the function/method call edges within them, and the method↔field
/// access edges within a type. The one model all consumer interfaces (CLI export, MCP
/// query, LSP symbols, diagram) read from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArchModel {
    pub repo_root: PathBuf,
    pub packages: BTreeMap<String, PackageNode>,
    pub import_edges: Vec<ImportEdge>,
    pub call_edges: Vec<CallEdge>,
    pub field_accesses: Vec<FieldAccessEdge>,
    /// Type-hierarchy (`extends`/`implements`) edges, populated by `resolve_type_edges`.
    /// `#[serde(default)]` so an `arch.json`/cached `ArchModel` written before this field
    /// existed still deserializes instead of failing outright — same reasoning as
    /// `cache.rs`'s `registry_stamp` field.
    #[serde(default)]
    pub type_edges: Vec<TypeRelationEdge>,
    /// Per-file `alias -> target package path` map, Go-only, for resolving a
    /// `pkg.Type`-qualified local's package back to a real `packages` key —
    /// `god_class`'s ATFD and `isp_fat_interface`'s consumer detection both need this to
    /// see past a syntactically-typed local whose type is written out with a package
    /// qualifier, rather than treating every qualified type as unresolvable (their
    /// previous, same-package-only ceiling). Only ever contains aliases that resolved to
    /// a package this scan actually modeled — same "graph membership guard" convention
    /// `import_graph::build_qualified_name_language` already uses for `ImportEdge`s, so
    /// an external/stdlib import never appears here as a resolvable target.
    #[serde(serialize_with = "serialize_sorted_aliases")]
    pub file_import_aliases: BTreeMap<PathBuf, HashMap<String, String>>,
    /// `"{package_path}::{type_name}"` -> declared field names (Go structs only today).
    /// Derived: rebuilt by `build_model`, so not serialized into `architecture export`.
    #[serde(default, skip_serializing)]
    pub struct_field_names: BTreeMap<String, BTreeSet<String>>,
    /// `"{package_path}::{type_name}"` -> field name -> type text; companion to
    /// `struct_field_names` for the pull-up-field type-text match. Derived; not serialized.
    #[serde(default, skip_serializing)]
    pub struct_field_types: BTreeMap<String, BTreeMap<String, String>>,
    /// Accesses to a field the receiver type doesn't declare but inherits through resolved
    /// `Extends` (Go embedding: `a.N` where `A` embeds `Base`), attributed to the declaring
    /// ancestor (`to` = `"{pkg}::Base.N"`). Kept apart from `field_accesses` so the
    /// existing consumers of that list are unaffected; read by `push-down-field`. Derived;
    /// not serialized.
    #[serde(default, skip_serializing)]
    pub promoted_field_accesses: Vec<FieldAccessEdge>,
    pub pruning: PruningSummary,
}

// ---------------------------------------------------------------------------------
// Epic 1.3: build_model orchestration, pruning, and the query API
// ---------------------------------------------------------------------------------

/// Input to `build_model`: pruning knobs only. Distinct from `PruningSummary`, which is
/// the *output* record of what was excluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PruneConfig {
    pub include_private: bool,
}

/// A file whose contents (case-insensitive) mention "do not edit" or "code generated" is
/// treated as machine-generated and skipped entirely by `build_model` — matching common
/// generator banners (e.g. `// Code generated by protoc-gen-go. DO NOT EDIT.`).
///
/// Scans the whole file, not a fixed line window: a real-world generated file's banner
/// position varies with its license-header length, which this codebase can't predict, so
/// any fixed window risks silently missing a file in some other codebase's convention. The
/// scan is cheap relative to what it avoids — `build_model` already holds the whole file in
/// memory, and skipping tree-sitter parsing on a match more than pays for the linear pass.
pub fn looks_generated(source: &str) -> bool {
    source.lines().any(|line| {
        let lower = line.to_lowercase();
        lower.contains("do not edit") || lower.contains("code generated")
    })
}

/// Maps a file extension to the `Language` `build_model` should parse it with —
/// `Language::for_path` is the single source of truth (see its doc comment for why: a
/// hand-rolled copy of this exact match here once silently missed `Rust`). Files with
/// no recognized extension return `None` and are counted as `unsupported_language_files`,
/// not silently dropped.
pub(crate) fn language_for_path(path: &Path) -> Option<Language> {
    Language::for_path(path).filter(|l| l.has_symbol_extraction())
}

/// The package/directory key a file groups under. `ImportGraph` is the single source of
/// truth for this mapping (`import_graph.file_packages`), since it already computes the
/// per-language key — Go's module-qualified import path (from `go.mod`), JS/TS's
/// repo-relative directory — while walking each file for import extraction. Consulting it
/// here (rather than re-deriving the key from the path alone) is what keeps
/// `PackageNode::path` equal to `ImportEdge::from`/`to` for a package that has edges.
///
/// Falls back to a plain repo-root-relative directory path only for files `import_graph`
/// didn't map — i.e. languages `import_graph.rs` doesn't extract imports for yet. Today
/// every such file is already uncounted-for-symbols too (`symbol_extract.rs` doesn't cover
/// them either), so this fallback is unreachable in practice, but it's kept so a file isn't
/// silently dropped from grouping if `import_graph.rs` support lags future
/// `language_for_path` additions.
pub(crate) fn package_key_for_file(
    repo_root: &Path,
    file: &Path,
    import_graph: &ImportGraph,
) -> String {
    if let Some(key) = import_graph
        .file_packages
        .get(file)
        .or_else(|| import_graph.excluded_files.get(file))
    {
        return key.clone();
    }
    fallback_package_key(repo_root, file)
}

/// The directory key a file groups under when the import graph does not map it.
pub(crate) fn fallback_package_key(repo_root: &Path, file: &Path) -> String {
    let dir = file.parent().unwrap_or(Path::new("."));
    let rel = dir.strip_prefix(repo_root).unwrap_or(dir);
    let s = rel.to_string_lossy().replace('\\', "/");
    if s.is_empty() { ".".to_string() } else { s }
}

/// Assembles a pruned `ArchModel` from already-read `(path, source)` pairs and an
/// already-built `ImportGraph`. No file walking, no disk reads, no config-file reading —
/// the caller (CLI `arch_export.rs`, or a `ModelCache` build closure in `mcp.rs`/`lsp.rs`)
/// collects files and reads their source before calling this.
///
/// Groups `files` by `package_key_for_file`, skipping files with no recognized `Language`
/// (counted in `PruningSummary.unsupported_language_files` rather than silently dropped).
/// For each recognized file: generated files are skipped whole (`generated_files_skipped`
/// increments, no entry in that package's `files`); otherwise the file is parsed with a
/// fresh `GrammarCache` (one per file, matching `GrammarCache`'s one-cache-per-file
/// contract) and, if the parse tree has any error node, the whole file is skipped for
/// extraction (`files_with_parse_errors` records its path) rather than partially
/// extracted. Clean files are extracted via `extract_symbols_for_file`, then pruned by
/// `PruneConfig.include_private`. Call sites (`collect_call_sites`) are gathered from
/// every parsed file regardless of pruning; `resolve_call_edges` resolves them afterward
/// against the already-pruned `packages` map.
pub fn build_model(
    repo_root: &Path,
    files: &[(PathBuf, String)],
    import_graph: &ImportGraph,
    prune: &PruneConfig,
) -> Result<ArchModel> {
    build_model_timed(repo_root, files, import_graph, prune).map(|(model, _)| model)
}

/// `build_model` plus its per-phase wall times (`parse`, `extract`, `resolve`, `overlay`
/// and `total`; the I/O phases belong to the caller). `extract` is the per-file loop minus
/// `parse`, so it includes package keying and the generated-file check.
pub fn build_model_timed(
    repo_root: &Path,
    files: &[(PathBuf, String)],
    import_graph: &ImportGraph,
    prune: &PruneConfig,
) -> Result<(ArchModel, ArchBuildTimings)> {
    let build_start = Instant::now();
    let mut timings = ArchBuildTimings::default();
    let overlay_start = Instant::now();
    let overlay = crate::arch_assemble::load_overlay(repo_root, files);
    timings.overlay = overlay_start.elapsed();

    let mut ctx = ExtractCtx::new(repo_root, PackageSource::Graph(import_graph));
    let facts = files
        .iter()
        .map(|(path, source)| extract_file_facts(&mut ctx, path, source))
        .collect::<Result<Vec<_>>>()?;
    ctx.add_to(&mut timings);

    let model = assemble(
        facts,
        AssembleParams {
            repo_root,
            import_edges: import_graph.edges.clone(),
            overlay,
            prune: *prune,
            total_files_scanned: files.len(),
        },
        &mut timings,
    );
    timings.total = build_start.elapsed();
    Ok((model, timings))
}

/// The package half of `caller_id`'s `"{package_path}::{name}"` / `"{package_path}::
/// {parent}.{name}"` shape (`symbol_extract::build_id`'s own format) — used to prefer a
/// same-package resolution match over a global one. Splits at the LAST `::` because a Rust
/// package path is itself `::`-separated (`app::sub`); a type parent never contains `::`.
fn caller_package(caller_id: &str) -> &str {
    caller_id.rsplit_once("::").map_or("", |(pkg, _)| pkg)
}

/// Looks up `name` in a `SymbolNode.name -> [(package, id)]` index, preferring an
/// unambiguous same-package match (a call almost always targets a sibling in its own
/// package) and falling back to a globally unique match. `None` when `name` isn't in the
/// index at all, or when it's ambiguous at both tiers — resolution intentionally never
/// guesses among multiple candidates.
pub(crate) fn resolve_in<'a>(
    index: &HashMap<&str, Vec<(&'a str, &'a str)>>,
    caller_pkg: &str,
    name: &str,
) -> Option<&'a str> {
    let candidates = index.get(name)?;
    let same_package: Vec<&(&str, &str)> = candidates
        .iter()
        .filter(|(pkg, _)| *pkg == caller_pkg)
        .collect();
    if same_package.len() == 1 {
        return Some(same_package[0].1);
    }
    if candidates.len() == 1 {
        return Some(candidates[0].1);
    }
    None
}

fn is_rust_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "rs")
}

type SymbolIndex<'a> = HashMap<&'a str, Vec<(&'a str, &'a str)>>;

/// Builds the `SymbolNode.name -> [(package, id)]` indexes `resolve_one_call_edge` looks
/// callee names up in, split by kind since a bare call resolves against `Function`s and a
/// qualified one against `Method`s first (see `resolve_one_call_edge`).
fn build_call_target_indexes(
    packages: &BTreeMap<String, PackageNode>,
    rust: bool,
) -> (SymbolIndex<'_>, SymbolIndex<'_>) {
    let mut functions_by_name: SymbolIndex = HashMap::new();
    let mut methods_by_name: SymbolIndex = HashMap::new();

    for (pkg_path, pkg) in packages {
        for sym in pkg.symbols.iter().filter(|s| is_rust_file(&s.file) == rust) {
            let bucket = match sym.kind {
                SymbolKind::Function => &mut functions_by_name,
                SymbolKind::Method => &mut methods_by_name,
                SymbolKind::Type | SymbolKind::Interface => continue,
            };
            bucket
                .entry(sym.name.as_str())
                .or_default()
                .push((pkg_path.as_str(), sym.id.as_str()));
        }
    }

    (functions_by_name, methods_by_name)
}

/// Resolves one `RawCallSite`. A bare identifier is looked up among `Function` symbols; a
/// qualified call (`pkg.Foo()`/`recv.Method()`) is looked up among `Method` symbols by its
/// last segment first, falling back to `Function` symbols (a qualified free-function
/// call) when no method matches.
fn resolve_one_call_edge(
    functions_by_name: &SymbolIndex,
    methods_by_name: &SymbolIndex,
    rust: bool,
    site: RawCallSite,
) -> CallEdge {
    let caller_pkg = caller_package(&site.caller_id);
    let (target_name, qualified) = match site.callee_text.rsplit_once('.') {
        Some((_, last)) => (last, true),
        None => (site.callee_text.as_str(), false),
    };

    let primary = if qualified {
        methods_by_name
    } else {
        functions_by_name
    };
    let resolved = resolve_in(primary, caller_pkg, target_name).or_else(|| {
        // A Rust `recv.name()` is a method call; a same-named free fn is never its target
        // (`s.parse()` is `str::parse`). Rust free-fn paths arrive bare, not qualified.
        (qualified && !rust)
            .then(|| resolve_in(functions_by_name, caller_pkg, target_name))
            .flatten()
    });

    match resolved {
        Some(id) => CallEdge {
            from: site.caller_id,
            to: id.to_string(),
            resolved: true,
            file: site.file,
            line: site.line,
            source: EdgeSource::Heuristic,
            external: false,
        },
        None => CallEdge {
            from: site.caller_id,
            to: site.callee_text,
            resolved: false,
            file: site.file,
            line: site.line,
            source: EdgeSource::Heuristic,
            external: false,
        },
    }
}

/// [`resolve_call_edges`] for one site, given only the `(package, id)` candidates that share
/// its callee name and language; the incremental patch keeps those indexed.
pub(crate) fn resolve_call_site(
    python: Option<&crate::python_calls::PythonResolver>,
    jvm: Option<&crate::jvm_calls::JvmResolver>,
    functions: &[(String, String)],
    methods: &[(String, String)],
    site: RawCallSite,
) -> CallEdge {
    if let Some(resolver) = python.filter(|_| site.python.is_some()) {
        return heuristic_call_edge(resolver.resolve(&site), site);
    }
    if let Some(resolver) = jvm.filter(|_| site.jvm.is_some()) {
        return heuristic_call_edge(resolver.resolve(&site), site);
    }
    let name = site
        .callee_text
        .rsplit_once('.')
        .map_or(site.callee_text.as_str(), |(_, last)| last)
        .to_string();
    fn borrow<'a>(name: &'a str, list: &'a [(String, String)]) -> SymbolIndex<'a> {
        let mut by_name: SymbolIndex = HashMap::new();
        if !list.is_empty() {
            let candidates = list.iter().map(|(p, i)| (p.as_str(), i.as_str()));
            by_name.insert(name, candidates.collect());
        }
        by_name
    }
    let rust = is_rust_file(&site.file);
    let (functions, methods) = (borrow(&name, functions), borrow(&name, methods));
    resolve_one_call_edge(&functions, &methods, rust, site)
}

/// Resolves every `RawCallSite`'s `callee_text` against a whole-repo index of `Function`
/// and `Method` symbols built fresh from `packages` — the call graph's only source of
/// resolution truth.
///
/// Python sites go to `PythonResolver` and Java/Kotlin sites to `JvmResolver` (type- and
/// module-aware, never a name guess); `type_edges` supplies Python's class base chains and
/// `jvm_files` the Java/Kotlin per-file facts.
pub(crate) fn resolve_call_edges(
    packages: &BTreeMap<String, PackageNode>,
    type_edges: &[TypeRelationEdge],
    jvm_files: &BTreeMap<PathBuf, crate::jvm_calls::JvmFileFacts>,
    raw_sites: Vec<RawCallSite>,
) -> Vec<CallEdge> {
    // A call never resolves across the Rust/non-Rust boundary: a Rust `self.0(x)` must not
    // become a caller of a JS method named `0`, nor a JS call a caller of a Rust fn.
    let other = build_call_target_indexes(packages, false);
    let rust = build_call_target_indexes(packages, true);
    let python = raw_sites
        .iter()
        .any(|s| s.python.is_some())
        .then(|| crate::python_calls::PythonResolver::new(packages, type_edges));
    let jvm = raw_sites
        .iter()
        .any(|s| s.jvm.is_some())
        .then(|| crate::jvm_calls::JvmResolver::new(packages, jvm_files));
    raw_sites
        .into_iter()
        .map(|site| {
            if let Some(resolver) = python.as_ref().filter(|_| site.python.is_some()) {
                return heuristic_call_edge(resolver.resolve(&site), site);
            }
            if let Some(resolver) = jvm.as_ref().filter(|_| site.jvm.is_some()) {
                return heuristic_call_edge(resolver.resolve(&site), site);
            }
            let (functions, methods) = if is_rust_file(&site.file) {
                &rust
            } else {
                &other
            };
            resolve_one_call_edge(functions, methods, is_rust_file(&site.file), site)
        })
        .collect()
}

fn heuristic_call_edge(target: Option<&str>, site: RawCallSite) -> CallEdge {
    CallEdge {
        from: site.caller_id,
        resolved: target.is_some(),
        to: target.map_or(site.callee_text, str::to_string),
        file: site.file,
        line: site.line,
        source: EdgeSource::Heuristic,
        external: false,
    }
}

/// `SymbolNode.name -> [(package, id, kind)]`, the type-relation sibling of `SymbolIndex`.
/// Carries `kind` (unlike `SymbolIndex`) because a resolved target's `SymbolKind` is what
/// `resolve_one_type_edge` infers `Extends`/`Implements` from when `kind_hint` is absent.
pub(crate) type TypeRelationIndex<'a> = HashMap<&'a str, Vec<(&'a str, &'a str, SymbolKind)>>;

/// `(package, name) -> (id, kind)`, used for a Go qualified embed (`other.Animal`) once its
/// qualifier has already been resolved to a target package path via `file_import_aliases` —
/// an exact-package lookup rather than the name-only, ambiguity-tolerant `TypeRelationIndex`.
pub(crate) type TypeRelationPackageIndex<'a> = HashMap<(&'a str, &'a str), (&'a str, SymbolKind)>;

/// Builds the whole-repo `Type`/`Interface` indexes `resolve_one_type_edge` looks
/// supertype/interface names up in — mirrors `build_call_target_indexes`'s traversal, but
/// filters to `SymbolKind::Type | SymbolKind::Interface` (a type-hierarchy edge never
/// targets a `Function`/`Method`) and additionally builds the per-package exact index a
/// qualified Go embed needs.
fn build_type_relation_indexes(
    packages: &BTreeMap<String, PackageNode>,
) -> (TypeRelationIndex<'_>, TypeRelationPackageIndex<'_>) {
    let mut by_name: TypeRelationIndex = HashMap::new();
    let mut by_package: TypeRelationPackageIndex = HashMap::new();

    for (pkg_path, pkg) in packages {
        for sym in &pkg.symbols {
            if !matches!(sym.kind, SymbolKind::Type | SymbolKind::Interface) {
                continue;
            }
            by_name.entry(sym.name.as_str()).or_default().push((
                pkg_path.as_str(),
                sym.id.as_str(),
                sym.kind,
            ));
            by_package.insert(
                (pkg_path.as_str(), sym.name.as_str()),
                (sym.id.as_str(), sym.kind),
            );
        }
    }

    (by_name, by_package)
}

/// Same same-package-preferred / then-globally-unique / else-`None`-on-ambiguity algorithm
/// as `resolve_in`, adapted to a `TypeRelationIndex` and returning the resolved symbol's
/// `SymbolKind` alongside its id (the caller needs it to infer `Extends`/`Implements`).
fn resolve_in_typed<'a>(
    index: &TypeRelationIndex<'a>,
    caller_pkg: &str,
    name: &str,
) -> Option<(&'a str, SymbolKind)> {
    resolve_in_typed_of(index, caller_pkg, name, None)
}

/// [`resolve_in_typed`] over only the candidates of `only` (when given): a Rust `impl Trait
/// for X` names a trait, so a same-named struct elsewhere is not an ambiguity.
fn resolve_in_typed_of<'a>(
    index: &TypeRelationIndex<'a>,
    caller_pkg: &str,
    name: &str,
    only: Option<SymbolKind>,
) -> Option<(&'a str, SymbolKind)> {
    let all = index.get(name)?;
    let filtered: Vec<(&str, &str, SymbolKind)> = all
        .iter()
        .copied()
        .filter(|(_, _, k)| only.is_none_or(|o| o == *k))
        .collect();
    let candidates = &filtered;
    let same_package: Vec<&(&str, &str, SymbolKind)> = candidates
        .iter()
        .filter(|(pkg, _, _)| *pkg == caller_pkg)
        .collect();
    if same_package.len() == 1 {
        return Some((same_package[0].1, same_package[0].2));
    }
    if candidates.len() == 1 {
        return Some((candidates[0].1, candidates[0].2));
    }
    None
}

/// The qualified/unqualified target-lookup half of `resolve_one_type_edge`. Only a Go
/// embed (`site.dotted_text_is_go_package_qualifier`) ever has its `target_text` split on
/// `.`; any other language's dotted target (TS `React.Component`, Java `pkg.Base`, ...) is
/// looked up as one atomic, never-matching name instead — splitting it and matching by
/// last segment would be a *guess* that an unrelated same-named symbol is the target, not
/// a resolution (see `TypeRelationEdge`'s "never guess" contract). For a Go-qualified
/// target whose alias resolves to a known package, a package-index miss there is a real
/// "unresolved," not a cue to fall through to a name-only lookup elsewhere.
fn resolve_type_edge_target<'a>(
    type_index: &TypeRelationIndex<'a>,
    package_index: &TypeRelationPackageIndex<'a>,
    file_import_aliases: &BTreeMap<PathBuf, HashMap<String, String>>,
    site: &RawTypeRelationSite,
    caller_pkg: &str,
) -> Option<(&'a str, SymbolKind)> {
    if !site.dotted_text_is_go_package_qualifier {
        let only = (site.kind_hint == Some(TypeRelationKind::Implements)
            && site.file.extension().is_some_and(|e| e == "rs"))
        .then_some(SymbolKind::Interface);
        return resolve_in_typed_of(type_index, caller_pkg, site.target_text.as_str(), only);
    }
    match site.target_text.split_once('.') {
        Some((qualifier, name)) => match file_import_aliases
            .get(&site.file)
            .and_then(|aliases| aliases.get(qualifier))
        {
            Some(target_pkg) => package_index
                .get(&(target_pkg.as_str(), name))
                .map(|(id, kind)| (*id, *kind)),
            None => resolve_in_typed(type_index, caller_pkg, name),
        },
        None => resolve_in_typed(type_index, caller_pkg, site.target_text.as_str()),
    }
}

/// Maps a resolved target's `SymbolKind` to the `TypeRelationKind` it implies — the
/// "resolution succeeded but `kind_hint` didn't say" case in `TypeRelationEdge`'s doc
/// comment. Never called with `Function`/`Method`: both index types this resolves against
/// (`TypeRelationIndex`/`TypeRelationPackageIndex`) only ever hold `Type`/`Interface`
/// symbols (see `build_type_relation_indexes`).
fn type_relation_kind_of(kind: SymbolKind) -> TypeRelationKind {
    match kind {
        SymbolKind::Type => TypeRelationKind::Extends,
        SymbolKind::Interface => TypeRelationKind::Implements,
        SymbolKind::Function | SymbolKind::Method => {
            unreachable!(
                "TypeRelationIndex/TypeRelationPackageIndex only ever hold Type/Interface symbols"
            )
        }
    }
}

/// Resolves one `RawTypeRelationSite` against the whole-repo `Type`/`Interface` indexes —
/// target lookup via `resolve_type_edge_target` (see its doc comment for the qualifier
/// rules), then `kind` prefers `site.kind_hint` (source syntax) over the resolved target's
/// own `SymbolKind` (never the reverse — see `TypeRelationEdge`'s doc comment).
fn resolve_one_type_edge(
    type_index: &TypeRelationIndex,
    package_index: &TypeRelationPackageIndex,
    file_import_aliases: &BTreeMap<PathBuf, HashMap<String, String>>,
    site: RawTypeRelationSite,
) -> TypeRelationEdge {
    let caller_pkg = caller_package(&site.type_id);
    let resolved = resolve_type_edge_target(
        type_index,
        package_index,
        file_import_aliases,
        &site,
        caller_pkg,
    );
    let kind = site
        .kind_hint
        .or_else(|| resolved.map(|(_, kind)| type_relation_kind_of(kind)));

    match resolved {
        Some((id, _)) => TypeRelationEdge {
            from: site.type_id,
            to: id.to_string(),
            kind,
            resolved: true,
            file: site.file,
            line: site.line,
        },
        None => TypeRelationEdge {
            from: site.type_id,
            to: site.target_text,
            kind,
            resolved: false,
            file: site.file,
            line: site.line,
        },
    }
}

/// Resolves every `RawTypeRelationSite` against a whole-repo index of `Type`/`Interface`
/// symbols built fresh from `packages` — the type-hierarchy graph's only source of
/// resolution truth, mirroring `resolve_call_edges`.
pub(crate) fn resolve_type_edges(
    packages: &BTreeMap<String, PackageNode>,
    file_import_aliases: &BTreeMap<PathBuf, HashMap<String, String>>,
    raw_sites: Vec<RawTypeRelationSite>,
) -> Vec<TypeRelationEdge> {
    let (type_index, package_index) = build_type_relation_indexes(packages);
    let is_py = |p: &Path| p.extension().is_some_and(|e| e == "py");
    let py_symbol_ids: BTreeSet<&str> = packages
        .values()
        .flat_map(|p| p.symbols.iter())
        .filter(|s| is_py(&s.file))
        .map(|s| s.id.as_str())
        .collect();
    let py_resolver = raw_sites
        .iter()
        .any(|s| s.python_import.is_some())
        .then(|| crate::python_calls::PythonResolver::new(packages, &[]));
    resolve_type_sites(
        &type_index,
        &package_index,
        file_import_aliases,
        py_resolver.as_ref(),
        &|id| py_symbol_ids.contains(id),
        raw_sites,
    )
}

/// [`resolve_type_edges`] against prebuilt indexes; `is_py_symbol` says whether an id is a
/// Python symbol's.
pub(crate) fn resolve_type_sites(
    type_index: &TypeRelationIndex,
    package_index: &TypeRelationPackageIndex,
    file_import_aliases: &BTreeMap<PathBuf, HashMap<String, String>>,
    py_resolver: Option<&crate::python_calls::PythonResolver>,
    is_py_symbol: &dyn Fn(&str) -> bool,
    raw_sites: Vec<RawTypeRelationSite>,
) -> Vec<TypeRelationEdge> {
    let is_py = |p: &Path| p.extension().is_some_and(|e| e == "py");
    raw_sites
        .into_iter()
        .filter_map(|site| anchor_rust_type_site(type_index, site))
        .map(|site| {
            if let (Some(resolver), Some(binding)) = (py_resolver, &site.python_import)
                && !resolver.defines_class(&site.file, &site.target_text)
            {
                let target = resolver.imported_class(&site.file, binding);
                return TypeRelationEdge {
                    resolved: target.is_some(),
                    to: target.map_or(site.target_text, str::to_string),
                    from: site.type_id,
                    kind: site.kind_hint,
                    file: site.file,
                    line: site.line,
                };
            }
            let from_py = is_py(&site.file);
            let edge = resolve_one_type_edge(type_index, package_index, file_import_aliases, site);
            // A bare name that is unique repo-wide may belong to another language's type.
            if from_py && edge.resolved && !is_py_symbol(&edge.to) {
                return TypeRelationEdge {
                    to: edge.to.rsplit("::").next().unwrap_or(&edge.to).to_string(),
                    resolved: false,
                    ..edge
                };
            }
            edge
        })
        .collect()
}

/// Rust `impl`s may sit in a different module than their type and may implement an external
/// type (`impl Repo for Vec<u8>`), so a `.rs` site's `from` is re-anchored by name (same
/// package, else globally unique) and the site is dropped when no local type matches.
fn anchor_rust_type_site(
    type_index: &TypeRelationIndex,
    mut site: RawTypeRelationSite,
) -> Option<RawTypeRelationSite> {
    if site.file.extension().is_none_or(|e| e != "rs") {
        return Some(site);
    }
    let name = site
        .type_id
        .rsplit_once("::")
        .map_or(site.type_id.as_str(), |(_, n)| n);
    let (id, _) = resolve_in_typed(type_index, caller_package(&site.type_id), name)?;
    site.type_id = id.to_string();
    Some(site)
}

/// Resolves every `RawFieldAccessSite` against `struct_fields` (the whole-repo
/// `(package_path, type_name) -> field names` index gathered while walking every file in
/// `build_model`'s loop) — a site whose `field_name` isn't a declared field of its
/// `(package_path, receiver_type)` is dropped rather than kept as an unresolved edge (see
/// `FieldAccessEdge`'s doc comment for why that differs from `CallEdge`'s convention).
pub(crate) fn resolve_field_access_edges(
    struct_fields: &HashMap<(String, String), std::collections::HashSet<String>>,
    raw_sites: &[RawFieldAccessSite],
) -> Vec<FieldAccessEdge> {
    let mut packages_by_type: HashMap<&str, Vec<&str>> = HashMap::new();
    for (package, ty) in struct_fields.keys() {
        packages_by_type.entry(ty).or_default().push(package);
    }
    raw_sites
        .iter()
        // A Rust `impl` may sit in another module than its struct: fall back to the only
        // struct of that name.
        .map(|site| {
            let mut site = site.clone();
            let own = (site.package_path.clone(), site.receiver_type.clone());
            if site.file.extension().is_some_and(|e| e == "rs")
                && !struct_fields.contains_key(&own)
                && let Some([only]) = packages_by_type
                    .get(site.receiver_type.as_str())
                    .map(Vec::as_slice)
            {
                site.package_path = only.to_string();
            }
            site
        })
        .filter(|site| {
            struct_fields
                .get(&(site.package_path.clone(), site.receiver_type.clone()))
                .is_some_and(|fields| fields.contains(&site.field_name))
        })
        .map(|site| FieldAccessEdge {
            from: site.caller_id.clone(),
            to: format!(
                "{}::{}.{}",
                site.package_path, site.receiver_type, site.field_name
            ),
            access: site.access,
            file: site.file.clone(),
            line: site.line,
        })
        .collect()
}

/// Attributes `recv.field` sites whose receiver type does not declare `field` to the
/// nearest resolved-`Extends` ancestor that does (breadth-first, cycle-safe).
pub(crate) fn resolve_promoted_field_accesses(
    struct_field_names: &BTreeMap<String, BTreeSet<String>>,
    type_edges: &[TypeRelationEdge],
    raw_sites: &[RawFieldAccessSite],
) -> Vec<FieldAccessEdge> {
    let mut parents: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in type_edges
        .iter()
        .filter(|e| e.resolved && e.kind == Some(TypeRelationKind::Extends))
    {
        parents
            .entry(e.from.as_str())
            .or_default()
            .push(e.to.as_str());
    }
    let mut out = Vec::new();
    for site in raw_sites {
        let recv = format!("{}::{}", site.package_path, site.receiver_type);
        if struct_field_names
            .get(&recv)
            .is_some_and(|f| f.contains(&site.field_name))
        {
            continue;
        }
        let mut seen = std::collections::HashSet::from([recv.as_str()]);
        let mut queue = std::collections::VecDeque::from([recv.as_str()]);
        while let Some(id) = queue.pop_front() {
            let mut found = None;
            for &p in parents.get(id).into_iter().flatten() {
                if struct_field_names
                    .get(p)
                    .is_some_and(|f| f.contains(&site.field_name))
                {
                    found = Some(p);
                    break;
                }
                if seen.insert(p) {
                    queue.push_back(p);
                }
            }
            if let Some(owner) = found {
                out.push(FieldAccessEdge {
                    from: site.caller_id.clone(),
                    to: format!("{owner}.{}", site.field_name),
                    access: site.access,
                    file: site.file.clone(),
                    line: site.line,
                });
                break;
            }
        }
    }
    out
}

/// Resolves each file's raw Go import list into `alias -> target package path`, per
/// `ArchModel::file_import_aliases`'s doc comment. An import with an explicit alias
/// (`import metav1 "..."`) uses it directly; otherwise the alias is the target
/// package's own declared name (`package_short_names`, gathered from that package's
/// `package_clause` during the same walk) — falling back to the import path's last
/// segment only when no file for that package was in this scan (can't happen for a
/// package this same repo scan modeled, but a defensive fallback rather than a panic).
/// An import that doesn't resolve to a `packages` key at all (stdlib, an external
/// module) is dropped — same graph-membership guard `import_graph` already applies to
/// `ImportEdge`s.
pub(crate) fn resolve_file_import_aliases(
    packages: &BTreeMap<String, PackageNode>,
    package_short_names: &HashMap<String, String>,
    raw_file_imports: Vec<(PathBuf, Vec<crate::import_graph::GoImportSpec>)>,
) -> BTreeMap<PathBuf, HashMap<String, String>> {
    let mut result = BTreeMap::new();
    for (file, imports) in raw_file_imports {
        let mut aliases: HashMap<String, String> = HashMap::new();
        for import in imports {
            if !packages.contains_key(&import.path) {
                continue;
            }
            let alias = import
                .alias
                .or_else(|| package_short_names.get(&import.path).cloned())
                .unwrap_or_else(|| last_path_segment(&import.path));
            aliases.insert(alias, import.path);
        }
        if !aliases.is_empty() {
            result.insert(file, aliases);
        }
    }
    result
}

fn last_path_segment(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

impl ArchModel {
    /// Exact-key lookup — a package's path, unlike a glob scope, is matched verbatim.
    pub fn package(&self, path: &str) -> Option<&PackageNode> {
        self.packages.get(path)
    }

    /// The package key `file` was grouped under, or `None` if `file` doesn't appear in
    /// any `PackageNode.files` (an unsupported-language file, a generated file skipped
    /// during `build_model`, or a path outside this model entirely). `file` must match
    /// exactly as stored in `packages` (the same path shape `collect_repo_files`/
    /// `build_model_from_files` produced it with — typically absolute, joined against
    /// `repo_root`).
    ///
    /// A small, additive query on the existing shared model (linear scan — cheap for a
    /// single lookup, but see `affected.rs::PackageIndex` for a caller that needs this
    /// once per changed file and builds its own reverse index instead). Kept as public
    /// API and exercised directly by this module's own tests even though `affected.rs`
    /// no longer calls it in its hot loop.
    #[allow(dead_code)]
    pub fn package_for_file(&self, file: &Path) -> Option<&str> {
        self.packages
            .values()
            .find(|pkg| pkg.files.iter().any(|f| f == file))
            .map(|pkg| pkg.path.as_str())
    }

    /// Every `(package_path, &SymbolNode)` pair across all packages whose `SymbolNode.name`
    /// exactly equals `name` — a repo can have same-named symbols in different packages
    /// (that's exactly what the owner-qualified `id` scheme exists to disambiguate), so
    /// this returns all matches rather than the first.
    ///
    /// Planned API surface for an MCP/LSP "find symbol by name" lookup that hasn't been
    /// wired up to a caller yet.
    #[allow(dead_code)]
    pub fn find_symbol(&self, name: &str) -> Vec<(&str, &SymbolNode)> {
        self.packages
            .iter()
            .flat_map(|(pkg_path, pkg)| {
                pkg.symbols
                    .iter()
                    .filter(move |s| s.name == name)
                    .map(move |s| (pkg_path.as_str(), s))
            })
            .collect()
    }

    /// Returns a filtered copy: only packages whose path matches `scope` (via
    /// `crate::glob::matches_scope` — empty `scope` keeps everything, matching that
    /// function's existing empty-means-all semantics), and with every package's `symbols`
    /// cleared when `level == ModelLevel::Component` (component view has no code-level
    /// detail; `packages`/`import_edges`/`call_edges`/`field_accesses`/`type_edges` are all
    /// unaffected by `level` or `scope`, matching `import_edges`'s existing precedent — a
    /// consumer that wants edges scoped to a package subset filters them itself by
    /// `from`'s `"{package}::"` prefix).
    pub fn filtered(&self, scope: &[String], level: ModelLevel) -> ArchModel {
        let mut packages: BTreeMap<String, PackageNode> = self
            .packages
            .iter()
            .filter(|(path, _)| crate::glob::matches_scope(path, scope))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        if level == ModelLevel::Component {
            for pkg in packages.values_mut() {
                pkg.symbols.clear();
            }
        }

        ArchModel {
            repo_root: self.repo_root.clone(),
            packages,
            import_edges: self.import_edges.clone(),
            call_edges: self.call_edges.clone(),
            field_accesses: self.field_accesses.clone(),
            type_edges: self.type_edges.clone(),
            file_import_aliases: self.file_import_aliases.clone(),
            struct_field_names: self.struct_field_names.clone(),
            struct_field_types: self.struct_field_types.clone(),
            promoted_field_accesses: self.promoted_field_accesses.clone(),
            pruning: self.pruning.clone(),
        }
    }
}

// ---------------------------------------------------------------------------------
// Epic 1.4: in-process ModelCache
// ---------------------------------------------------------------------------------

/// Identifies a cached `ArchModel`. Deliberately excludes `scope`: `build_model` itself
/// is unscoped, and `scope`/`level` are applied per-call via `ArchModel::filtered` against
/// the cached, unscoped model — keying the cache on `scope` would fragment one repo's
/// cache into a separate rebuild per distinct `scope` a caller passes in a session. See
/// ADR-002 and the plan's Pattern Decisions table ("Model caching" row).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModelCacheKey {
    pub repo_root: PathBuf,
    pub include_private: bool,
}

/// The in-process cache entry: an `ArchModel` plus the file-stamp set it was built from,
/// used to decide whether a cache hit is still valid.
#[derive(Debug, Clone)]
struct CachedModel {
    model: Arc<ArchModel>,
    /// One `Stamp` per input file, in the same order as the `files` slice passed to
    /// `get_or_build` — `None` for a path that no longer stats (e.g. deleted since the
    /// cached build). Compared for exact equality (including length) against a fresh
    /// stamp set on every call, so an added/removed file or a changed mtime/len both
    /// count as stale.
    stamps: Vec<(PathBuf, Option<crate::cache::Stamp>)>,
}

/// A single-slot, in-process, in-memory-only cache of one `ArchModel` per ADR-002 — not a
/// `HashMap`, so there's no eviction/size-bound policy to design: a `ModelCacheKey`
/// mismatch (different `repo_root`, or `include_private` flipped) just replaces the one
/// slot outright, dropping the old `ArchModel`. No persistence, no daemon RPC.
#[derive(Debug, Default)]
pub struct ModelCache {
    slot: Mutex<Option<(ModelCacheKey, CachedModel)>>,
}

impl ModelCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the cached `ArchModel` for `key` if it's still fresh (same `key`, and every
    /// path in `files` stamps identically to what's cached); otherwise invokes `build`
    /// exactly once, caches the result under `key`/`files`' current stamps (replacing
    /// whatever was cached before, if anything), and returns it.
    pub fn get_or_build(
        &self,
        key: ModelCacheKey,
        files: &[PathBuf],
        build: impl FnOnce() -> Result<ArchModel>,
    ) -> Result<Arc<ArchModel>> {
        let current_stamps: Vec<(PathBuf, Option<crate::cache::Stamp>)> = files
            .iter()
            .map(|p| (p.clone(), crate::cache::stamp(p)))
            .collect();

        {
            let slot = self.slot.lock().expect("ModelCache mutex poisoned");
            if let Some((cached_key, cached)) = slot.as_ref()
                && *cached_key == key
                && cached.stamps == current_stamps
            {
                return Ok(Arc::clone(&cached.model));
            }
        }

        // `build` (a whole-repo walk + tree-sitter parse) runs unlocked so it never
        // serializes concurrent callers behind it, and — since this is called from
        // `async fn`s in mcp.rs — never blocks the async runtime while holding the lock.
        // A second concurrent caller that also decided to rebuild here just does
        // redundant work; the last writer to reacquire the lock below wins, matching
        // this cache's existing single-slot, no-generation-counter semantics.
        let model = Arc::new(build()?);

        let mut slot = self.slot.lock().expect("ModelCache mutex poisoned");
        *slot = Some((
            key,
            CachedModel {
                model: Arc::clone(&model),
                stamps: current_stamps,
            },
        ));
        Ok(model)
    }
}

// ---------------------------------------------------------------------------------
// Wave 2 prep: shared file-collection + cached-model-loading helpers
// ---------------------------------------------------------------------------------

/// Walks `repo_root`, builds its `ImportGraph`, and reads every walked file's contents that
/// `read_to_string` succeeds on (binary/non-UTF8 files are silently skipped, not fatal — a
/// repo with an image or other binary asset shouldn't crash a whole-repo build). Called from
/// `arch_export.rs::run_export` and `arch_diagram.rs::run_diagram`; `load_cached_model` below
/// inlines the same walk+graph+read sequence itself rather than calling this, to reuse the
/// file list it already collected for the cache staleness check.
pub(crate) fn collect_repo_files(
    repo_root: &Path,
) -> Result<(ImportGraph, Vec<(PathBuf, String)>)> {
    collect_repo_files_timed(repo_root).map(|(graph, files, _)| (graph, files))
}

/// Every readable repo file with its contents.
pub(crate) type RepoFiles = Vec<(PathBuf, String)>;

/// `collect_repo_files` plus the `walk`, `import_graph` and `read` phase times.
pub(crate) fn collect_repo_files_timed(
    repo_root: &Path,
) -> Result<(ImportGraph, RepoFiles, ArchBuildTimings)> {
    let mut timings = ArchBuildTimings::default();
    let start = Instant::now();
    let all_files = crate::check::walk_and_collect_files(repo_root)
        .with_context(|| format!("walking {}", repo_root.display()))?;
    let all_files = crate::arch_assemble::path_ordered(repo_root, &all_files);
    timings.walk = start.elapsed();

    let start = Instant::now();
    let graph = crate::import_graph::build(repo_root, &all_files)
        .with_context(|| format!("building import graph for {}", repo_root.display()))?;
    timings.import_graph = start.elapsed();

    let start = Instant::now();
    let files: Vec<(PathBuf, String)> = all_files
        .into_iter()
        .filter_map(|f| std::fs::read_to_string(&f).ok().map(|s| (f, s)))
        .collect();
    timings.read = start.elapsed();

    Ok((graph, files, timings))
}

/// `KIBITZER_ARCH_LEGACY_BUILD=1` keeps the legacy two-parse full build reachable for one
/// release (plan Task 2.2.2e); removed one release after the default flip. It is still
/// PathOrder-sorted and alias-sorted, so it is not byte-equal to pre-branch master.
pub(crate) fn legacy_build_enabled() -> bool {
    std::env::var("KIBITZER_ARCH_LEGACY_BUILD").is_ok_and(|v| v == "1")
}

/// Walks `repo_root` and builds its model: one parse per file, or the legacy two-parse
/// path under `KIBITZER_ARCH_LEGACY_BUILD=1`.
pub(crate) fn build_walked_repo_model(repo_root: &Path, prune: &PruneConfig) -> Result<RepoBuild> {
    if !legacy_build_enabled() {
        let walk_start = Instant::now();
        let paths = crate::check::walk_and_collect_files(repo_root)
            .with_context(|| format!("walking {}", repo_root.display()))?;
        let walk = walk_start.elapsed();
        let mut built = build_repo_model(repo_root, &paths, prune)?;
        built.timings.walk = walk;
        built.timings.total += walk;
        return Ok(built);
    }
    let (graph, files, mut timings) = collect_repo_files_timed(repo_root)?;
    let any_supported_file = files
        .iter()
        .any(|(path, _)| crate::arch_export::has_supported_extension(path));
    let (model, build_timings) = build_model_timed(repo_root, &files, &graph, prune)?;
    timings.merge(&build_timings);
    Ok(RepoBuild {
        model,
        timings,
        any_supported_file,
    })
}

/// Builds an `ArchModel` from an already-walked file list: import graph + file contents +
/// `build_model`, in one call. The one place this exact "graph, then read every file"
/// sequence lives — `collect_repo_files` (whole-repo, walks its own file list) and
/// `load_cached_model` (cache-miss path, reuses a file list it already walked for the
/// staleness check) both used to repeat it inline; a third repeat almost landed in
/// `check.rs::build_arch_model_for_check` before being folded into this instead.
pub(crate) fn build_model_from_files(
    repo_root: &Path,
    files: &[PathBuf],
    prune: &PruneConfig,
) -> Result<ArchModel> {
    build_model_from_files_mode(repo_root, files, prune, legacy_build_enabled())
}

/// `build_model_from_files` with the build path chosen by the caller (`legacy`: two parses).
pub(crate) fn build_model_from_files_mode(
    repo_root: &Path,
    files: &[PathBuf],
    prune: &PruneConfig,
    legacy: bool,
) -> Result<ArchModel> {
    if !legacy {
        return build_repo_model(repo_root, files, prune)
            .map(|built| built.model)
            .with_context(|| format!("building architecture model for {}", repo_root.display()));
    }
    let files = &crate::arch_assemble::path_ordered(repo_root, files);
    let graph = crate::import_graph::build(repo_root, files)
        .with_context(|| format!("building import graph for {}", repo_root.display()))?;
    let files_with_content: Vec<(PathBuf, String)> = files
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok().map(|s| (f.clone(), s)))
        .collect();
    build_model(repo_root, &files_with_content, &graph, prune)
        .with_context(|| format!("building architecture model for {}", repo_root.display()))
}

/// Returns the cached `ArchModel` for `(repo_root, include_private)`, rebuilding it on a
/// cache miss/staleness. Synchronous and blocking (file walk, disk reads, and tree-sitter
/// parsing all happen here on a miss) — a caller on the async runtime (`mcp.rs`, `lsp.rs`)
/// must wrap this in `tokio::task::spawn_blocking` itself; this function does not spawn
/// anything on its own. Called from `mcp.rs`'s `list_architecture_symbols`/
/// `get_architecture_node` and `lsp.rs::build_index`.
///
/// The file walk below feeds both `ModelCache::get_or_build`'s staleness check and (on a
/// miss) the build closure's file list — walking once and reusing `file_paths` for both,
/// rather than calling `collect_repo_files` again inside the closure, which would walk the
/// repo twice on every cache miss.
pub(crate) fn load_cached_model(
    cache: &ModelCache,
    repo_root: &Path,
    include_private: bool,
) -> Result<Arc<ArchModel>> {
    let file_paths = crate::check::walk_and_collect_files(repo_root)
        .with_context(|| format!("walking {}", repo_root.display()))?;

    let key = ModelCacheKey {
        repo_root: repo_root.to_path_buf(),
        include_private,
    };

    // The config and SCIP artifacts change call edges, so they invalidate the cache too.
    let mut stamped = file_paths.clone();
    stamped.push(crate::config::locate_config_path(repo_root));
    stamped.extend(crate::scip_overlay::configured_artifacts(repo_root));

    cache.get_or_build(key, &stamped, || {
        build_model_from_files(repo_root, &file_paths, &PruneConfig { include_private })
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn arch_build_timings_should_sum_to_at_least_half_of_total_when_timing_enabled_on_3_file_go_fixture()
     {
        let files: Vec<(PathBuf, String)> = [
            ("a.go", "package pkg\n\nfunc A() { B() }\n"),
            ("b.go", "package pkg\n\nfunc B() { C() }\n"),
            ("c.go", "package pkg\n\nfunc C() {}\n"),
        ]
        .iter()
        .map(|(n, src)| (PathBuf::from(format!("/repo/pkg/{n}")), (*src).to_string()))
        .collect();
        let (_, timings) = build_model_timed(
            Path::new("/repo"),
            &files,
            &crate::import_graph::ImportGraph::default(),
            &PruneConfig {
                include_private: true,
            },
        )
        .unwrap();
        let sum = timings.phase_sum().as_secs_f64();
        let total = timings.total.as_secs_f64();
        assert!(total > 0.0, "{timings:?}");
        assert!(
            sum >= 0.5 * total,
            "sum {sum} < 50% of total (loose: microsecond fixture, CI jitter) {total}: {timings:?}"
        );
        assert!(sum <= total, "phases overlap: {timings:?}");
        assert!(timings.parse > Duration::ZERO, "{timings:?}");
    }

    #[test]
    fn build_model_attributes_promoted_go_field_access_to_the_embedded_declarer() {
        let src = "package pkg\n\ntype Base struct{ N int }\n\ntype A struct{ Base }\n\nfunc (a *A) Bump() {\n\ta.N++\n}\n";
        let files = vec![(PathBuf::from("/repo/pkg/a.go"), src.to_string())];
        let model = build_model(
            Path::new("/repo"),
            &files,
            &crate::import_graph::ImportGraph::default(),
            &PruneConfig {
                include_private: true,
            },
        )
        .unwrap();
        assert!(
            model.field_accesses.is_empty(),
            "existing list is unchanged"
        );
        let p = &model.promoted_field_accesses;
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(
            p[0].to.ends_with("::Base.N") && p[0].from.ends_with("::A.Bump"),
            "{p:?}"
        );
    }

    fn go_model(src: &str) -> ArchModel {
        let files = vec![(PathBuf::from("/repo/pkg/a.go"), src.to_string())];
        build_model(
            Path::new("/repo"),
            &files,
            &crate::import_graph::ImportGraph::default(),
            &PruneConfig {
                include_private: true,
            },
        )
        .unwrap()
    }

    #[test]
    fn a_receiver_that_declares_the_field_itself_gets_no_promoted_edge() {
        let model = go_model(
            "package pkg\n\ntype Base struct{ N int }\n\ntype A struct {\n\tBase\n\tN int\n}\n\nfunc (a *A) Bump() {\n\ta.N++\n}\n",
        );
        assert!(model.promoted_field_accesses.is_empty());
        assert!(
            model.field_accesses.iter().any(|a| a.to.ends_with("::A.N")),
            "control: the access exists and is attributed to A itself: {:?}",
            model.field_accesses
        );
    }

    #[test]
    fn a_field_two_embeddings_up_is_attributed_to_its_declarer() {
        let model = go_model(
            "package pkg\n\ntype Base struct{ N int }\n\ntype B struct{ Base }\n\ntype C struct{ B }\n\nfunc (c *C) Bump() {\n\tc.N++\n}\n",
        );
        let p = &model.promoted_field_accesses;
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(
            p[0].to.ends_with("::Base.N") && p[0].from.ends_with("::C.Bump"),
            "{p:?}"
        );
    }

    #[test]
    fn promoted_field_resolution_terminates_on_an_extends_cycle() {
        let edge = |from: &str, to: &str| TypeRelationEdge {
            from: from.into(),
            to: to.into(),
            kind: Some(TypeRelationKind::Extends),
            resolved: true,
            file: PathBuf::from("/repo/pkg/a.go"),
            line: 1,
        };
        let site = RawFieldAccessSite {
            package_path: "pkg".into(),
            caller_id: "pkg::A.Bump".into(),
            receiver_type: "A".into(),
            field_name: "N".into(),
            access: AccessKind::Read,
            file: PathBuf::from("/repo/pkg/a.go"),
            line: 3,
        };
        let edges = [edge("pkg::A", "pkg::B"), edge("pkg::B", "pkg::A")];
        let mut names: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        names.insert("pkg::A".into(), BTreeSet::new());
        names.insert("pkg::B".into(), BTreeSet::new());
        assert!(
            resolve_promoted_field_accesses(&names, &edges, std::slice::from_ref(&site)).is_empty()
        );
        // Control: the same cycle, but one member declares the field.
        names.insert("pkg::B".into(), BTreeSet::from(["N".to_string()]));
        let got = resolve_promoted_field_accesses(&names, &edges, &[site]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].to, "pkg::B.N");
    }

    fn rust_field_access_targets(structs: &[&str]) -> Vec<String> {
        let op = "impl S { fn f(&self) -> u8 { self.n } }\n";
        let mut files = vec![(PathBuf::from("/repo/src/ops/a.rs"), op.to_string())];
        for dir in structs {
            let path = PathBuf::from(format!("/repo/src/{dir}/t.rs"));
            files.push((path, "pub struct S { n: u8 }\n".to_string()));
        }
        let graph = crate::import_graph::ImportGraph::default();
        let prune = PruneConfig {
            include_private: true,
        };
        let model = build_model(Path::new("/repo"), &files, &graph, &prune).unwrap();
        model.field_accesses.iter().map(|a| a.to.clone()).collect()
    }

    #[test]
    fn rust_impl_in_another_module_reaches_the_only_struct_of_that_name() {
        let found = rust_field_access_targets(&["types"]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].contains("types") && found[0].ends_with("::S.n"),
            "{found:?}"
        );
    }

    #[test]
    fn rust_impl_in_another_module_is_dropped_when_the_struct_name_is_ambiguous() {
        let found = rust_field_access_targets(&["types", "other"]);
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn build_model_persists_struct_field_names_and_types() {
        let files = vec![(
            PathBuf::from("/repo/pkg/a.go"),
            "package pkg\n\ntype T struct {\n\tX, Y int\n\tName string\n}\n".to_string(),
        )];
        let model = build_model(
            Path::new("/repo"),
            &files,
            &crate::import_graph::ImportGraph::default(),
            &PruneConfig {
                include_private: true,
            },
        )
        .unwrap();
        let (key, names) = model.struct_field_names.iter().next().expect("one struct");
        assert!(key.ends_with("::T"), "{key}");
        assert_eq!(
            names.iter().map(String::as_str).collect::<Vec<_>>(),
            ["Name", "X", "Y"]
        );
        assert_eq!(model.struct_field_types[key]["Name"], "string");
    }

    #[test]
    fn model_without_struct_field_maps_still_deserializes() {
        let mut v = serde_json::to_value(empty_model(Path::new("/repo"))).unwrap();
        let obj = v.as_object_mut().unwrap();
        obj.remove("struct_field_names");
        obj.remove("struct_field_types");
        let back: ArchModel = serde_json::from_value(v).unwrap();
        assert!(back.struct_field_names.is_empty() && back.struct_field_types.is_empty());
    }

    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    /// Regression guard: `language_for_path` is a separate extension->Language table
    /// from `checker.rs`'s registry, verified independently by a real-world backtest
    /// against Servo — a `.rs` file silently fell through to `None` (counted as
    /// "unsupported," never reaching `symbol_extract.rs`'s Rust support) until this
    /// arm was added.
    #[test]
    fn language_for_path_skips_bash_which_has_no_symbol_extraction() {
        assert_eq!(language_for_path(Path::new("run.sh")), None);
    }

    #[test]
    fn language_for_path_recognizes_rust() {
        assert_eq!(language_for_path(Path::new("foo.rs")), Some(Language::Rust));
    }

    #[test]
    fn package_key_for_file_uses_excluded_files_for_external_test_package() {
        let mut g = ImportGraph::default();
        g.excluded_files
            .insert(PathBuf::from("/r/p/x_test.go"), "p".to_string());
        assert_eq!(
            package_key_for_file(Path::new("/r"), Path::new("/r/p/x_test.go"), &g),
            "p"
        );
    }

    fn tmp_dir(name: &str) -> crate::test_dir::TestDir {
        crate::test_dir::TestDir::new(&format!("kibitzer-arch-model-test-{name}-"))
    }

    fn write_fixture(dir: &Path, rel: &str, contents: &str) -> PathBuf {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        path
    }

    fn empty_pruning() -> PruningSummary {
        PruningSummary {
            include_private: false,
            excluded_dirs: vec![],
            generated_files_skipped: 0,
            private_symbols_skipped: 0,
            pruned_symbol_ids: vec![],
            files_with_parse_errors: vec![],
            unsupported_language_files: 0,
            total_files_scanned: 0,
        }
    }

    fn empty_package(path: &str) -> PackageNode {
        PackageNode {
            path: path.to_string(),
            files: vec![],
            symbols: vec![],
        }
    }

    fn symbol_of_kind(name: &str, kind: SymbolKind) -> SymbolNode {
        SymbolNode {
            id: format!("pkg::{name}"),
            name: name.to_string(),
            kind,
            file: PathBuf::from("pkg/file.go"),
            line: 1,
            exported: true,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        }
    }

    #[test]
    fn abstractness_is_zero_with_no_type_level_symbols() {
        let mut pkg = empty_package("a");
        pkg.symbols
            .push(symbol_of_kind("Init", SymbolKind::Function));
        assert_eq!(pkg.abstractness(), 0.0);
    }

    #[test]
    fn has_type_level_symbols_is_false_for_pure_function_package() {
        let mut pkg = empty_package("a");
        pkg.symbols
            .push(symbol_of_kind("Init", SymbolKind::Function));
        assert!(!pkg.has_type_level_symbols());
    }

    #[test]
    fn has_type_level_symbols_is_true_with_any_type_or_interface() {
        let mut pkg = empty_package("a");
        pkg.symbols.push(symbol_of_kind("Widget", SymbolKind::Type));
        assert!(pkg.has_type_level_symbols());
    }

    #[test]
    fn abstractness_ignores_functions_and_methods() {
        let mut pkg = empty_package("a");
        pkg.symbols.push(symbol_of_kind("Widget", SymbolKind::Type));
        pkg.symbols
            .push(symbol_of_kind("Reader", SymbolKind::Interface));
        pkg.symbols
            .push(symbol_of_kind("New", SymbolKind::Function));
        pkg.symbols.push(symbol_of_kind("Read", SymbolKind::Method));
        assert_eq!(pkg.abstractness(), 0.5);
    }

    #[test]
    fn abstractness_is_one_when_all_types_are_interfaces() {
        let mut pkg = empty_package("a");
        pkg.symbols
            .push(symbol_of_kind("Reader", SymbolKind::Interface));
        pkg.symbols
            .push(symbol_of_kind("Writer", SymbolKind::Interface));
        assert_eq!(pkg.abstractness(), 1.0);
    }

    fn empty_model(repo_root: &Path) -> ArchModel {
        ArchModel {
            repo_root: repo_root.to_path_buf(),
            packages: BTreeMap::new(),
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: empty_pruning(),
        }
    }

    #[test]
    fn export_should_serialize_file_import_aliases_in_key_order_when_a_file_has_many_aliases() {
        let export = || {
            let mut model = empty_model(Path::new("/repo"));
            let aliases: HashMap<String, String> = (0..40)
                .map(|i| (format!("alias{i:02}"), format!("example.com/p{i:02}")))
                .collect();
            model
                .file_import_aliases
                .insert(PathBuf::from("/repo/a.go"), aliases);
            serde_json::to_string(&model).unwrap()
        };
        let first = export();
        for _ in 0..5 {
            assert_eq!(first, export());
        }
    }

    #[test]
    fn type_edges_field_is_additive_and_empty_by_default() {
        let model = empty_model(&PathBuf::from("/repo"));
        assert!(model.type_edges.is_empty());

        let edge = TypeRelationEdge {
            from: "pkg::Dog".to_string(),
            to: "pkg::Animal".to_string(),
            kind: Some(TypeRelationKind::Extends),
            resolved: true,
            file: PathBuf::from("pkg/dog.go"),
            line: 5,
        };
        let json = serde_json::to_string(&edge).expect("serializes");
        assert!(json.contains(r#""kind":"extends""#), "got {json}");
        let round_tripped: TypeRelationEdge = serde_json::from_str(&json).expect("deserializes");
        assert_eq!(round_tripped, edge);
    }

    #[test]
    fn type_edges_defaults_to_empty_when_deserializing_pre_feature_arch_model_json() {
        // Simulates a real `arch.json`/cached `ArchModel` written before `type_edges`
        // existed: no `type_edges` key at all, not an empty array. Without
        // `#[serde(default)]` on the field, this must fail deserialization outright
        // (serde's default behavior for a missing non-Option field) — exactly the
        // regression `cache.rs`'s `registry_stamp` precedent already guards against.
        let mut value = serde_json::to_value(empty_model(&PathBuf::from("/repo")))
            .expect("ArchModel serializes to a JSON value");
        let removed = value
            .as_object_mut()
            .expect("ArchModel serializes to a JSON object")
            .remove("type_edges");
        assert!(
            removed.is_some(),
            "type_edges must be a real key in the serialized shape for this test to be \
             meaningful"
        );

        let model: ArchModel = serde_json::from_value(value)
            .expect("pre-type_edges ArchModel JSON (no type_edges key) must still deserialize");
        assert!(model.type_edges.is_empty());
    }

    #[test]
    fn arch_model_serializes_packages_in_btreemap_order_not_insertion_order() {
        let mut packages = BTreeMap::new();
        packages.insert("b".to_string(), empty_package("b"));
        packages.insert("a".to_string(), empty_package("a"));

        let model = ArchModel {
            repo_root: PathBuf::from("/repo"),
            packages,
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: empty_pruning(),
        };

        let json = serde_json::to_string(&model).expect("serializes");
        let a_pos = json.find("\"a\"").expect("contains \"a\" key");
        let b_pos = json.find("\"b\"").expect("contains \"b\" key");
        assert!(
            a_pos < b_pos,
            "expected \"a\" before \"b\" in {json}, got a_pos={a_pos} b_pos={b_pos}"
        );
    }

    #[test]
    fn symbol_node_round_trips_through_serde_without_field_loss() {
        let original = SymbolNode {
            id: "pkg/foo::Bar".to_string(),
            name: "Bar".to_string(),
            kind: SymbolKind::Type,
            file: PathBuf::from("pkg/foo/bar.go"),
            line: 12,
            exported: true,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        };

        let json = serde_json::to_string(&original).expect("serializes");
        let round_tripped: SymbolNode = serde_json::from_str(&json).expect("deserializes");

        assert_eq!(original, round_tripped);
        let mut legacy = serde_json::to_value(&original).unwrap();
        legacy.as_object_mut().unwrap().remove("used_as_value");
        let legacy: SymbolNode = serde_json::from_value(legacy).unwrap();
        assert!(!legacy.used_as_value);
    }

    #[test]
    fn symbol_kind_serializes_as_lowercase_string() {
        let json = serde_json::to_string(&SymbolKind::Function).expect("serializes");
        assert_eq!(json, "\"function\"");
    }

    #[test]
    fn model_level_serializes_as_lowercase_string() {
        let json = serde_json::to_string(&ModelLevel::Component).expect("serializes");
        assert_eq!(json, "\"component\"");

        let json = serde_json::to_string(&ModelLevel::Code).expect("serializes");
        assert_eq!(json, "\"code\"");
    }

    #[test]
    fn import_edge_serializes_with_no_new_fields() {
        let edge = ImportEdge {
            from: "a".to_string(),
            to: "b".to_string(),
            file: PathBuf::from("a.go"),
            line: 3,
        };

        let json = serde_json::to_string(&edge).expect("serializes");
        assert_eq!(json, r#"{"from":"a","to":"b","file":"a.go","line":3}"#);
    }

    // --- Story 1.3.1: build_model ---

    #[test]
    fn build_model_groups_files_into_packages_and_attaches_import_edges() {
        let repo_root = PathBuf::from("/repo");
        let files = vec![
            (
                PathBuf::from("/repo/app/domain/a.go"),
                "package domain\n\nfunc A() {}\n".to_string(),
            ),
            (
                PathBuf::from("/repo/app/domain/b.go"),
                "package domain\n\nfunc B() {}\n".to_string(),
            ),
            (
                PathBuf::from("/repo/app/handlers/h.go"),
                "package handlers\n\nfunc H() {}\n".to_string(),
            ),
        ];
        let mut import_graph = ImportGraph::default();
        import_graph.nodes.insert("app/domain".to_string());
        import_graph.nodes.insert("app/handlers".to_string());
        import_graph.edges.push(ImportEdge {
            from: "app/domain".to_string(),
            to: "app/handlers".to_string(),
            file: PathBuf::from("/repo/app/domain/a.go"),
            line: 3,
        });

        let model =
            build_model(&repo_root, &files, &import_graph, &PruneConfig::default()).unwrap();

        assert_eq!(model.packages.len(), 2);
        assert!(model.packages.contains_key("app/domain"));
        assert!(model.packages.contains_key("app/handlers"));
        assert_eq!(model.import_edges.len(), 1);
        assert_eq!(model.import_edges[0].from, "app/domain");
        assert_eq!(model.import_edges[0].to, "app/handlers");
    }

    #[test]
    fn caller_package_keeps_nested_module_path() {
        assert_eq!(caller_package("app::sub::g"), "app::sub");
        assert_eq!(caller_package("app::sub::Ty.method"), "app::sub");
        assert_eq!(caller_package("pkg::Foo"), "pkg");
    }

    #[test]
    fn build_model_resolves_a_same_package_call_to_the_callee_symbol_id() {
        let repo_root = PathBuf::from("/repo");
        let files = vec![(
            PathBuf::from("/repo/pkg/a.go"),
            "package pkg\n\nfunc Bar() {}\n\nfunc Foo() {\n\tBar()\n}\n".to_string(),
        )];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        assert_eq!(model.call_edges.len(), 1, "got: {:?}", model.call_edges);
        let edge = &model.call_edges[0];
        assert_eq!(edge.from, "pkg::Foo");
        assert_eq!(edge.to, "pkg::Bar");
        assert!(edge.resolved);
        assert_eq!(edge.line, 6);
    }

    #[test]
    fn build_model_resolves_field_access_when_struct_and_method_are_in_different_files() {
        // The struct declaration and the method reading its field live in separate files
        // of the same package — resolution must work off the whole-package field index
        // built while walking every file, not just the file the method itself is in.
        let repo_root = PathBuf::from("/repo");
        let files = vec![
            (
                PathBuf::from("/repo/pkg/types.go"),
                "package pkg\n\ntype T struct {\n\tX int\n}\n".to_string(),
            ),
            (
                PathBuf::from("/repo/pkg/methods.go"),
                "package pkg\n\nfunc (t T) Get() int {\n\treturn t.X\n}\n".to_string(),
            ),
        ];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        assert_eq!(
            model.field_accesses.len(),
            1,
            "got: {:?}",
            model.field_accesses
        );
        let edge = &model.field_accesses[0];
        assert_eq!(edge.from, "pkg::T.Get");
        assert_eq!(edge.to, "pkg::T.X");
        assert_eq!(edge.access, AccessKind::Read);
    }

    #[test]
    fn build_model_drops_a_field_access_site_whose_name_matches_no_declared_field() {
        // `t.NotAField` can't correspond to a real access site in valid Go (the compiler
        // would reject it), but this proves resolution doesn't invent an edge for a
        // selector name it can't confirm against the struct's own field list — see
        // `FieldAccessEdge`'s doc comment on why an unmatched site is dropped, not kept as
        // an "unresolved" edge the way `CallEdge` would.
        let repo_root = PathBuf::from("/repo");
        let files = vec![(
            PathBuf::from("/repo/pkg/a.go"),
            "package pkg\n\ntype T struct {\n\tX int\n}\n\nfunc (t T) Get() int {\n\treturn t.NotAField\n}\n"
                .to_string(),
        )];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        assert!(
            model.field_accesses.is_empty(),
            "got: {:?}",
            model.field_accesses
        );
    }

    #[test]
    fn build_model_prefers_a_same_package_match_over_an_ambiguous_cross_package_one() {
        let repo_root = PathBuf::from("/repo");
        let files = vec![
            (
                PathBuf::from("/repo/pkg/a.go"),
                "package pkg\n\nfunc Bar() {}\n\nfunc Foo() {\n\tBar()\n}\n".to_string(),
            ),
            (
                PathBuf::from("/repo/other/b.go"),
                "package other\n\nfunc Bar() {}\n".to_string(),
            ),
        ];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        let edge = model
            .call_edges
            .iter()
            .find(|e| e.from == "pkg::Foo")
            .expect("call edge from pkg::Foo");
        assert!(edge.resolved);
        assert_eq!(edge.to, "pkg::Bar");
    }

    #[test]
    fn build_model_leaves_an_ambiguous_cross_package_call_unresolved_with_raw_text() {
        let repo_root = PathBuf::from("/repo");
        let files = vec![
            (
                PathBuf::from("/repo/pkg/a.go"),
                "package pkg\n\nfunc Foo() {\n\tBar()\n}\n".to_string(),
            ),
            (
                PathBuf::from("/repo/one/b.go"),
                "package one\n\nfunc Bar() {}\n".to_string(),
            ),
            (
                PathBuf::from("/repo/two/c.go"),
                "package two\n\nfunc Bar() {}\n".to_string(),
            ),
        ];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        let edge = model
            .call_edges
            .iter()
            .find(|e| e.from == "pkg::Foo")
            .expect("call edge from pkg::Foo");
        assert!(!edge.resolved);
        assert_eq!(edge.to, "Bar");
    }

    #[test]
    fn build_model_resolves_a_selector_call_to_the_receiver_method_by_last_segment() {
        let repo_root = PathBuf::from("/repo");
        let files = vec![(
            PathBuf::from("/repo/pkg/a.go"),
            "package pkg\n\ntype T struct{}\n\nfunc (t T) M() {}\n\nfunc Foo(t T) {\n\tt.M()\n}\n"
                .to_string(),
        )];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        let edge = model
            .call_edges
            .iter()
            .find(|e| e.from == "pkg::Foo")
            .expect("call edge from pkg::Foo");
        assert!(edge.resolved);
        assert_eq!(edge.to, "pkg::T.M");
    }

    #[test]
    fn build_model_resolves_via_global_unique_fallback_when_no_same_package_candidate() {
        // No `Bar` in `pkg` itself — `resolve_in`'s same-package tier has zero candidates,
        // so this exercises its second tier: exactly one candidate anywhere in the repo.
        let repo_root = PathBuf::from("/repo");
        let files = vec![
            (
                PathBuf::from("/repo/pkg/a.go"),
                "package pkg\n\nfunc Foo() {\n\tBar()\n}\n".to_string(),
            ),
            (
                PathBuf::from("/repo/other/b.go"),
                "package other\n\nfunc Bar() {}\n".to_string(),
            ),
        ];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        let edge = model
            .call_edges
            .iter()
            .find(|e| e.from == "pkg::Foo")
            .expect("call edge from pkg::Foo");
        assert!(edge.resolved);
        assert_eq!(edge.to, "other::Bar");
    }

    #[test]
    fn build_model_resolves_a_qualified_call_to_a_free_function_via_index_fallback() {
        // `other.Compute()` looks like a receiver method call syntactically, but
        // `Compute` is a free `Function`, not a `Method` — exercises
        // `resolve_one_call_edge`'s fallback from the Method index to the Function index.
        let repo_root = PathBuf::from("/repo");
        let files = vec![
            (
                PathBuf::from("/repo/pkg/a.go"),
                "package pkg\n\nfunc Foo() {\n\tother.Compute()\n}\n".to_string(),
            ),
            (
                PathBuf::from("/repo/other/b.go"),
                "package other\n\nfunc Compute() {}\n".to_string(),
            ),
        ];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        let edge = model
            .call_edges
            .iter()
            .find(|e| e.from == "pkg::Foo")
            .expect("call edge from pkg::Foo");
        assert!(edge.resolved);
        assert_eq!(edge.to, "other::Compute");
    }

    #[test]
    fn build_model_resolves_a_qualified_local_s_package_via_implicit_alias() {
        // No explicit `import x "other"` rename — the alias must fall back to `other`'s
        // own declared package name, which this test deliberately gives a directory
        // matching its package name so `ImportGraph::default()`'s directory-based
        // fallback key ("other") lines up with the import literal ("other") too.
        let repo_root = PathBuf::from("/repo");
        let files = vec![
            (
                PathBuf::from("/repo/other/types.go"),
                "package other\n\ntype Object interface {\n\tFoo()\n}\n".to_string(),
            ),
            (
                PathBuf::from("/repo/pkg/consumer.go"),
                "package pkg\n\nimport \"other\"\n\nfunc F(o other.Object) {\n\to.Foo()\n}\n"
                    .to_string(),
            ),
        ];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        let aliases = model
            .file_import_aliases
            .get(Path::new("/repo/pkg/consumer.go"))
            .expect("consumer.go has a resolved import alias");
        assert_eq!(aliases.get("other").map(String::as_str), Some("other"));
    }

    #[test]
    fn build_model_resolves_a_qualified_local_s_package_via_explicit_alias() {
        let repo_root = PathBuf::from("/repo");
        let files = vec![
            (
                PathBuf::from("/repo/other/types.go"),
                "package v1\n\ntype Object interface {\n\tFoo()\n}\n".to_string(),
            ),
            (
                PathBuf::from("/repo/pkg/consumer.go"),
                "package pkg\n\nimport metav1 \"other\"\n\nfunc F(o metav1.Object) {\n\to.Foo()\n}\n"
                    .to_string(),
            ),
        ];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        let aliases = model
            .file_import_aliases
            .get(Path::new("/repo/pkg/consumer.go"))
            .expect("consumer.go has a resolved import alias");
        assert_eq!(
            aliases.get("metav1").map(String::as_str),
            Some("other"),
            "explicit alias wins over other's own declared package name (v1)"
        );
    }

    #[test]
    fn build_model_does_not_resolve_an_import_outside_this_scan() {
        // `fmt` isn't a package this scan modeled (no file declares it) — the
        // graph-membership guard must drop it rather than inventing a resolvable target.
        let repo_root = PathBuf::from("/repo");
        let files = vec![(
            PathBuf::from("/repo/pkg/a.go"),
            "package pkg\n\nimport \"fmt\"\n\nfunc F() {\n\tfmt.Println(\"hi\")\n}\n".to_string(),
        )];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        assert!(
            model.file_import_aliases.is_empty(),
            "got: {:?}",
            model.file_import_aliases
        );
    }

    #[test]
    fn build_model_skips_files_with_no_language_mapping() {
        let repo_root = PathBuf::from("/repo");
        let files = vec![
            (
                PathBuf::from("/repo/pkg/a.go"),
                "package pkg\n\nfunc A() {}\n".to_string(),
            ),
            (PathBuf::from("/repo/pkg/README.md"), "# hi\n".to_string()),
        ];
        let import_graph = ImportGraph::default();

        let model =
            build_model(&repo_root, &files, &import_graph, &PruneConfig::default()).unwrap();

        let pkg = model.package("pkg").expect("pkg exists");
        assert_eq!(pkg.files, vec![PathBuf::from("/repo/pkg/a.go")]);
        assert_eq!(model.pruning.unsupported_language_files, 1);
        assert_eq!(model.pruning.total_files_scanned, 2);
    }

    #[test]
    fn package_for_file_returns_the_owning_package_key() {
        let repo_root = PathBuf::from("/repo");
        let files = vec![(
            PathBuf::from("/repo/pkg/a.go"),
            "package pkg\n\nfunc A() {}\n".to_string(),
        )];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        assert_eq!(
            model.package_for_file(Path::new("/repo/pkg/a.go")),
            Some("pkg")
        );
    }

    #[test]
    fn package_for_file_returns_none_for_an_unmodeled_path() {
        let repo_root = PathBuf::from("/repo");
        let files = vec![(
            PathBuf::from("/repo/pkg/a.go"),
            "package pkg\n\nfunc A() {}\n".to_string(),
        )];
        let model = build_model(
            &repo_root,
            &files,
            &ImportGraph::default(),
            &PruneConfig::default(),
        )
        .unwrap();

        assert_eq!(model.package_for_file(Path::new("/repo/other/b.go")), None);
    }

    #[test]
    fn build_model_excludes_private_symbols_by_default_and_counts_them() {
        let repo_root = PathBuf::from("/repo");
        let source =
            "package pkg\n\nfunc A() {}\nfunc B() {}\nfunc C() {}\nfunc a() {}\nfunc b() {}\n";
        let files = vec![(PathBuf::from("/repo/pkg/f.go"), source.to_string())];
        let import_graph = ImportGraph::default();

        let model = build_model(
            &repo_root,
            &files,
            &import_graph,
            &PruneConfig {
                include_private: false,
            },
        )
        .unwrap();

        let pkg = model.package("pkg").unwrap();
        assert_eq!(pkg.symbols.len(), 3);
        assert_eq!(model.pruning.private_symbols_skipped, 2);
        assert_eq!(model.pruning.pruned_symbol_ids.len(), 2);
        assert!(
            model
                .pruning
                .pruned_symbol_ids
                .iter()
                .all(|id| id.ends_with("::a") || id.ends_with("::b"))
        );
    }

    #[test]
    fn build_model_includes_private_symbols_when_configured() {
        let repo_root = PathBuf::from("/repo");
        let source = "package pkg\n\nfunc A() {}\nfunc a() {}\n";
        let files = vec![(PathBuf::from("/repo/pkg/f.go"), source.to_string())];
        let import_graph = ImportGraph::default();

        let model = build_model(
            &repo_root,
            &files,
            &import_graph,
            &PruneConfig {
                include_private: true,
            },
        )
        .unwrap();

        let pkg = model.package("pkg").unwrap();
        assert_eq!(pkg.symbols.len(), 2);
        assert_eq!(model.pruning.private_symbols_skipped, 0);
    }

    #[test]
    fn build_model_skips_generated_files_and_counts_them() {
        let repo_root = PathBuf::from("/repo");
        let source =
            "// Code generated by protoc-gen-go. DO NOT EDIT.\npackage pkg\n\nfunc A() {}\n";
        let files = vec![(PathBuf::from("/repo/pkg/f.go"), source.to_string())];
        let import_graph = ImportGraph::default();

        let model =
            build_model(&repo_root, &files, &import_graph, &PruneConfig::default()).unwrap();

        assert_eq!(model.pruning.generated_files_skipped, 1);
        assert!(model.package("pkg").is_none());
    }

    #[test]
    fn looks_generated_finds_the_banner_behind_a_license_header() {
        // Regression for a real false positive found backtesting the LCOM checker against
        // k8s.io/apimachinery: `zz_generated.deepcopy.go`'s "Code generated" banner sits at
        // line 20, behind an Apache license block and `//go:build` tags — the old 2-line
        // scan window missed it entirely.
        let source = "//go:build !ignore_autogenerated\n\
             /*\n\
             Copyright The Kubernetes Authors.\n\
             \n\
             Licensed under the Apache License, Version 2.0.\n\
             */\n\
             \n\
             // Code generated by deepcopy-gen. DO NOT EDIT.\n\
             \n\
             package v1\n";
        assert!(looks_generated(source));
    }

    /// Regression for a second real defect: an earlier fix widened the scan to a fixed
    /// 20-line window, but real generator headers in the very same repo ranged from line
    /// 17 to line 29 depending on header shape — a fixed window is always one header line
    /// away from missing some other file. This test's banner sits at line 59, well past
    /// any fixed window this function has ever used, to actually prove there's no
    /// remaining line limit rather than coincidentally fitting inside the last one chosen.
    #[test]
    fn looks_generated_finds_a_banner_far_past_any_previous_fixed_window() {
        let filler = "// filler comment line\n".repeat(58);
        let source =
            format!("{filler}// Code generated by some-generator. DO NOT EDIT.\n\npackage v1\n");
        assert_eq!(
            source.lines().count() - 2,
            59,
            "sanity: banner is on line 59"
        );
        assert!(looks_generated(&source));
    }

    #[test]
    fn looks_generated_is_false_for_a_normal_file_mentioning_neither_phrase() {
        assert!(!looks_generated("package pkg\n\nfunc A() {}\n"));
    }

    #[test]
    fn build_model_skips_files_with_parse_errors_without_failing() {
        let repo_root = PathBuf::from("/repo");
        let good = "package pkg\n\nfunc Good() {}\n".to_string();
        let broken = "package pkg\n\nfunc Broken() {\n\tif true {\n".to_string();
        let files = vec![
            (PathBuf::from("/repo/pkg/good.go"), good),
            (PathBuf::from("/repo/pkg/broken.go"), broken),
        ];
        let import_graph = ImportGraph::default();

        let result = build_model(&repo_root, &files, &import_graph, &PruneConfig::default());
        let model = result.expect("build_model returns Ok even with a parse error");

        let pkg = model.package("pkg").unwrap();
        assert_eq!(pkg.symbols.len(), 1);
        assert_eq!(pkg.symbols[0].name, "Good");
        assert_eq!(
            model.pruning.files_with_parse_errors,
            vec![PathBuf::from("/repo/pkg/broken.go")]
        );
        assert_eq!(
            pkg.files,
            vec![PathBuf::from("/repo/pkg/good.go")],
            "a parse-error file gets the same treatment as a generated file — excluded from \
             PackageNode.files, not just from symbols"
        );
    }

    #[test]
    fn build_model_end_to_end_on_mixed_go_ts_fixture_produces_expected_shape() {
        let dir = tmp_dir("e2e-mixed");
        write_fixture(&dir, "go.mod", "module example.com/app\n\ngo 1.21\n");
        let go_a = write_fixture(
            &dir,
            "domain/a.go",
            "package domain\n\nfunc A() {}\nfunc b() {}\n",
        );
        let go_b = write_fixture(
            &dir,
            "handlers/h.go",
            "package handlers\n\nimport \"example.com/app/domain\"\n\nfunc H() { domain.A() }\n",
        );
        let ts_a = write_fixture(&dir, "web/index.ts", "export function Widget() {}\n");

        let file_paths = vec![go_a.clone(), go_b.clone(), ts_a.clone()];
        let import_graph = crate::import_graph::build(&dir, &file_paths).unwrap();

        let files: Vec<(PathBuf, String)> = file_paths
            .iter()
            .map(|p| (p.clone(), std::fs::read_to_string(p).unwrap()))
            .collect();

        let model = build_model(&dir, &files, &import_graph, &PruneConfig::default()).unwrap();

        assert_eq!(model.packages.len(), 3);
        // Go package keys are module-qualified import paths (matching `ImportGraph`'s
        // node keys), not plain repo-relative directories.
        let domain = model
            .package("example.com/app/domain")
            .expect("domain package exists under its module-qualified key");
        assert_eq!(domain.symbols.len(), 1);
        assert_eq!(domain.symbols[0].name, "A");

        let handlers = model
            .package("example.com/app/handlers")
            .expect("handlers package exists under its module-qualified key");
        assert_eq!(handlers.symbols.len(), 1);
        assert_eq!(handlers.symbols[0].name, "H");

        // JS/TS package keys come from `ImportGraph::file_packages` too — its `dir_key`
        // convention uses the file's actual parent directory path, not one relative to
        // `repo_root`, so look up the expected key via the same map rather than
        // hardcoding it here.
        let web_key = import_graph
            .file_packages
            .get(&ts_a)
            .expect("ts_a mapped in file_packages")
            .clone();
        let web = model
            .package(&web_key)
            .expect("web package exists under its file_packages key");
        assert_eq!(web.symbols.len(), 1);
        assert_eq!(web.symbols[0].name, "Widget");

        assert_eq!(model.import_edges.len(), import_graph.edges.len());
        assert_eq!(model.pruning.total_files_scanned, 3);
        assert_eq!(model.pruning.unsupported_language_files, 0);

        // `ArchModel::package()` resolves an `ImportEdge` endpoint directly — the
        // contract this fix restores: `PackageNode` keys must match `ImportGraph` node
        // keys so a consumer can look up an edge's `from`/`to` and get the real package.
        assert_eq!(import_graph.edges.len(), 1);
        let edge = &import_graph.edges[0];
        assert_eq!(edge.from, "example.com/app/handlers");
        assert_eq!(edge.to, "example.com/app/domain");
        assert!(
            model.package(&edge.from).is_some(),
            "package() should resolve edge.from"
        );
        assert!(
            model.package(&edge.to).is_some(),
            "package() should resolve edge.to"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_model_completes_under_5s_on_synthetic_fixture() {
        let repo_root = PathBuf::from("/repo");
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        for i in 0..40 {
            let go_src = format!(
                "package pkg{i}\n\ntype Widget{i} struct{{}}\n\nfunc (w Widget{i}) Do() {{}}\n\nfunc Handle{i}() {{}}\n\nfunc helper{i}() {{}}\n"
            );
            files.push((PathBuf::from(format!("/repo/svc{i}/widget.go")), go_src));
            let ts_src = format!(
                "export interface Shape{i} {{ area(): number; }}\n\nexport function make{i}(): Shape{i} {{ return null as unknown as Shape{i}; }}\n"
            );
            files.push((PathBuf::from(format!("/repo/web/mod{i}/shape.ts")), ts_src));
        }
        // 40 Go + 40 TS = 80 files, within the plan's 50-100-file target range.

        let import_graph = ImportGraph::default();
        let start = std::time::Instant::now();
        let model =
            build_model(&repo_root, &files, &import_graph, &PruneConfig::default()).unwrap();
        let elapsed = start.elapsed();

        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "build_model took {elapsed:?} on an 80-file synthetic fixture, expected well under 5s"
        );
        assert_eq!(model.pruning.total_files_scanned, 80);
    }

    #[test]
    fn build_model_handles_large_synthetic_fixture_without_panicking() {
        let repo_root = PathBuf::from("/repo");
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        for i in 0..2000 {
            let go_src = format!("package pkg{i}\n\nfunc Handle{i}() {{}}\n");
            files.push((PathBuf::from(format!("/repo/svc{i}/h.go")), go_src));
        }

        let import_graph = ImportGraph::default();
        let model = build_model(&repo_root, &files, &import_graph, &PruneConfig::default())
            .expect("build_model completes without error on a 2000-file synthetic fixture");

        assert_eq!(model.pruning.total_files_scanned, 2000);
    }

    // --- Story 1.3.2: query API ---

    #[test]
    fn arch_model_package_returns_exact_match_and_none_otherwise() {
        let mut packages = BTreeMap::new();
        packages.insert("app/domain".to_string(), empty_package("app/domain"));
        let model = ArchModel {
            repo_root: PathBuf::from("/repo"),
            packages,
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: empty_pruning(),
        };

        assert!(model.package("app/domain").is_some());
        assert!(model.package("app/other").is_none());
    }

    #[test]
    fn arch_model_find_symbol_returns_a_match_per_package() {
        let mut pkg_a = empty_package("a");
        pkg_a.symbols.push(SymbolNode {
            id: "a::Init".to_string(),
            name: "Init".to_string(),
            kind: SymbolKind::Function,
            file: PathBuf::from("a/init.go"),
            line: 1,
            exported: true,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        });
        let mut pkg_b = empty_package("b");
        pkg_b.symbols.push(SymbolNode {
            id: "b::Init".to_string(),
            name: "Init".to_string(),
            kind: SymbolKind::Function,
            file: PathBuf::from("b/init.go"),
            line: 1,
            exported: true,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        });

        let mut packages = BTreeMap::new();
        packages.insert("a".to_string(), pkg_a);
        packages.insert("b".to_string(), pkg_b);

        let model = ArchModel {
            repo_root: PathBuf::from("/repo"),
            packages,
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: empty_pruning(),
        };

        let results = model.find_symbol("Init");
        assert_eq!(results.len(), 2);
        assert!(results.iter().any(|(pkg, _)| *pkg == "a"));
        assert!(results.iter().any(|(pkg, _)| *pkg == "b"));
    }

    #[test]
    fn arch_model_filtered_scope_keeps_only_matching_packages_with_symbols_intact() {
        let mut ui_pkg = empty_package("web/ui");
        ui_pkg.symbols.push(SymbolNode {
            id: "web/ui::Widget".to_string(),
            name: "Widget".to_string(),
            kind: SymbolKind::Type,
            file: PathBuf::from("web/ui/widget.ts"),
            line: 1,
            exported: true,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        });
        let api_pkg = empty_package("server/api");

        let mut packages = BTreeMap::new();
        packages.insert("web/ui".to_string(), ui_pkg);
        packages.insert("server/api".to_string(), api_pkg);

        let model = ArchModel {
            repo_root: PathBuf::from("/repo"),
            packages,
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: empty_pruning(),
        };

        let filtered = model.filtered(&["web/**".to_string()], ModelLevel::Code);
        assert_eq!(filtered.packages.len(), 1);
        let ui = filtered.package("web/ui").expect("web/ui kept");
        assert_eq!(ui.symbols.len(), 1);
    }

    #[test]
    fn arch_model_filtered_component_level_clears_symbols_but_keeps_packages() {
        let mut ui_pkg = empty_package("web/ui");
        ui_pkg.symbols.push(SymbolNode {
            id: "web/ui::Widget".to_string(),
            name: "Widget".to_string(),
            kind: SymbolKind::Type,
            file: PathBuf::from("web/ui/widget.ts"),
            line: 1,
            exported: true,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        });
        let api_pkg = empty_package("server/api");

        let mut packages = BTreeMap::new();
        packages.insert("web/ui".to_string(), ui_pkg);
        packages.insert("server/api".to_string(), api_pkg);

        let model = ArchModel {
            repo_root: PathBuf::from("/repo"),
            packages,
            import_edges: vec![],
            call_edges: vec![],
            field_accesses: vec![],
            type_edges: vec![],
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: empty_pruning(),
        };

        let filtered = model.filtered(&[], ModelLevel::Component);
        assert_eq!(filtered.packages.len(), 2);
        assert!(filtered.package("web/ui").unwrap().symbols.is_empty());
        assert!(filtered.package("server/api").unwrap().symbols.is_empty());
    }

    // --- Story 1.4.1: ModelCache ---

    #[test]
    fn model_cache_get_or_build_invokes_build_closure_once_for_repeat_call() {
        let dir = tmp_dir("cache-repeat");
        let file = write_fixture(&dir, "a.go", "package pkg\n\nfunc A() {}\n");
        let files = vec![file];

        let cache = ModelCache::new();
        let key = ModelCacheKey {
            repo_root: dir.to_path_buf(),
            include_private: false,
        };
        let calls = Rc::new(Cell::new(0));

        let calls1 = calls.clone();
        let dir1 = dir.to_path_buf();
        let first = cache
            .get_or_build(key.clone(), &files, move || {
                calls1.set(calls1.get() + 1);
                Ok(empty_model(&dir1))
            })
            .unwrap();

        let calls2 = calls.clone();
        let dir2 = dir.to_path_buf();
        let second = cache
            .get_or_build(key, &files, move || {
                calls2.set(calls2.get() + 1);
                Ok(empty_model(&dir2))
            })
            .unwrap();

        assert_eq!(calls.get(), 1);
        assert!(Arc::ptr_eq(&first, &second));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_cache_rebuilds_when_key_include_private_flips() {
        let dir = tmp_dir("cache-key-flip");
        let file = write_fixture(&dir, "a.go", "package pkg\n\nfunc A() {}\n");
        let files = vec![file];

        let cache = ModelCache::new();
        let key_a = ModelCacheKey {
            repo_root: dir.to_path_buf(),
            include_private: false,
        };
        let key_b = ModelCacheKey {
            repo_root: dir.to_path_buf(),
            include_private: true,
        };

        let dir1 = dir.to_path_buf();
        let first = cache
            .get_or_build(key_a, &files, move || Ok(empty_model(&dir1)))
            .unwrap();

        let dir2 = dir.to_path_buf();
        let second = cache
            .get_or_build(key_b, &files, move || {
                let mut m = empty_model(&dir2);
                m.pruning.include_private = true;
                Ok(m)
            })
            .unwrap();

        assert!(!Arc::ptr_eq(&first, &second));
        assert!(second.pruning.include_private);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_cache_rebuilds_when_a_file_stamp_changes() {
        let dir = tmp_dir("cache-stamp-change");
        let file = write_fixture(&dir, "a.go", "package pkg\n\nfunc A() {}\n");
        let files = vec![file.clone()];

        let cache = ModelCache::new();
        let key = ModelCacheKey {
            repo_root: dir.to_path_buf(),
            include_private: false,
        };

        let dir1 = dir.to_path_buf();
        let first = cache
            .get_or_build(key.clone(), &files, move || Ok(empty_model(&dir1)))
            .unwrap();

        // Changing the file's length changes its Stamp regardless of mtime resolution.
        std::fs::write(&file, "package pkg\n\nfunc A() {}\n// touched\n").unwrap();

        let dir2 = dir.to_path_buf();
        let second = cache
            .get_or_build(key, &files, move || Ok(empty_model(&dir2)))
            .unwrap();

        assert!(!Arc::ptr_eq(&first, &second));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_cache_rebuilds_when_a_file_is_added_or_removed() {
        let dir = tmp_dir("cache-file-list-change");
        let file_a = write_fixture(&dir, "a.go", "package pkg\n\nfunc A() {}\n");
        let file_b = write_fixture(&dir, "b.go", "package pkg\n\nfunc B() {}\n");

        let cache = ModelCache::new();
        let key = ModelCacheKey {
            repo_root: dir.to_path_buf(),
            include_private: false,
        };

        let dir1 = dir.to_path_buf();
        let first = cache
            .get_or_build(key.clone(), std::slice::from_ref(&file_a), move || {
                Ok(empty_model(&dir1))
            })
            .unwrap();

        let dir2 = dir.to_path_buf();
        let second = cache
            .get_or_build(key, &[file_a, file_b], move || Ok(empty_model(&dir2)))
            .unwrap();

        assert!(!Arc::ptr_eq(&first, &second));

        let _ = std::fs::remove_dir_all(&dir);
    }

    // --- Epic 1.6: resolve_type_edges ---

    #[test]
    fn resolve_type_edges_infers_extends_kind_from_resolved_type_target() {
        let mut packages: BTreeMap<String, PackageNode> = BTreeMap::new();
        let mut pkg = empty_package("pkg");
        pkg.symbols.push(symbol_of_kind("Animal", SymbolKind::Type));
        pkg.symbols.push(symbol_of_kind("Dog", SymbolKind::Type));
        packages.insert("pkg".to_string(), pkg);

        let site = RawTypeRelationSite {
            type_id: "pkg::Dog".to_string(),
            package_path: "pkg".to_string(),
            target_text: "Animal".to_string(),
            kind_hint: None,
            file: PathBuf::from("pkg/dog.go"),
            line: 3,
            dotted_text_is_go_package_qualifier: true,
            python_import: None,
        };

        let edges = resolve_type_edges(&packages, &BTreeMap::new(), vec![site]);

        assert_eq!(
            edges,
            vec![TypeRelationEdge {
                from: "pkg::Dog".to_string(),
                to: "pkg::Animal".to_string(),
                kind: Some(TypeRelationKind::Extends),
                resolved: true,
                file: PathBuf::from("pkg/dog.go"),
                line: 3,
            }]
        );
    }

    #[test]
    fn resolve_type_edges_infers_implements_kind_from_resolved_interface_target() {
        let mut packages: BTreeMap<String, PackageNode> = BTreeMap::new();
        let mut pkg = empty_package("pkg");
        pkg.symbols
            .push(symbol_of_kind("Reader", SymbolKind::Interface));
        pkg.symbols.push(symbol_of_kind("File", SymbolKind::Type));
        packages.insert("pkg".to_string(), pkg);

        let site = RawTypeRelationSite {
            type_id: "pkg::File".to_string(),
            package_path: "pkg".to_string(),
            target_text: "Reader".to_string(),
            kind_hint: None,
            file: PathBuf::from("pkg/file.go"),
            line: 4,
            dotted_text_is_go_package_qualifier: true,
            python_import: None,
        };

        let edges = resolve_type_edges(&packages, &BTreeMap::new(), vec![site]);

        assert_eq!(
            edges,
            vec![TypeRelationEdge {
                from: "pkg::File".to_string(),
                to: "pkg::Reader".to_string(),
                kind: Some(TypeRelationKind::Implements),
                resolved: true,
                file: PathBuf::from("pkg/file.go"),
                line: 4,
            }]
        );
    }

    #[test]
    fn resolve_type_edges_keeps_unresolved_edge_with_raw_text_and_none_kind() {
        let mut packages: BTreeMap<String, PackageNode> = BTreeMap::new();
        packages.insert("pkg".to_string(), empty_package("pkg"));

        let site = RawTypeRelationSite {
            type_id: "pkg::Locker".to_string(),
            package_path: "pkg".to_string(),
            target_text: "sync.Mutex".to_string(),
            kind_hint: None,
            file: PathBuf::from("pkg/locker.go"),
            line: 2,
            dotted_text_is_go_package_qualifier: true,
            python_import: None,
        };

        let edges = resolve_type_edges(&packages, &BTreeMap::new(), vec![site]);

        assert_eq!(
            edges,
            vec![TypeRelationEdge {
                from: "pkg::Locker".to_string(),
                to: "sync.Mutex".to_string(),
                kind: None,
                resolved: false,
                file: PathBuf::from("pkg/locker.go"),
                line: 2,
            }]
        );
    }

    #[test]
    fn resolve_type_edges_routes_qualified_go_embed_through_file_import_aliases() {
        let mut packages: BTreeMap<String, PackageNode> = BTreeMap::new();

        let mut other_pkg = empty_package("example.com/app/other");
        other_pkg.symbols.push(SymbolNode {
            id: "example.com/app/other::Animal".to_string(),
            name: "Animal".to_string(),
            kind: SymbolKind::Type,
            file: PathBuf::from("other/animal.go"),
            line: 1,
            exported: true,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        });
        packages.insert("example.com/app/other".to_string(), other_pkg);

        // A same-named `Animal` in a wholly unrelated package: if the alias route weren't
        // actually used, name-only fallback would find two candidates and refuse to guess
        // (ambiguous), never accidentally landing on the right one.
        let mut decoy_pkg = empty_package("somepkg");
        decoy_pkg.symbols.push(SymbolNode {
            id: "somepkg::Animal".to_string(),
            name: "Animal".to_string(),
            kind: SymbolKind::Type,
            file: PathBuf::from("somepkg/animal.go"),
            line: 1,
            exported: true,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        });
        packages.insert("somepkg".to_string(), decoy_pkg);

        packages.insert("pkg".to_string(), empty_package("pkg"));

        let file = PathBuf::from("pkg/dog.go");
        let mut file_aliases = HashMap::new();
        file_aliases.insert("other".to_string(), "example.com/app/other".to_string());
        let mut aliases = BTreeMap::new();
        aliases.insert(file.clone(), file_aliases);

        let site = RawTypeRelationSite {
            type_id: "pkg::Dog".to_string(),
            package_path: "pkg".to_string(),
            target_text: "other.Animal".to_string(),
            kind_hint: None,
            file: file.clone(),
            line: 5,
            dotted_text_is_go_package_qualifier: true,
            python_import: None,
        };

        let edges = resolve_type_edges(&packages, &aliases, vec![site]);

        assert_eq!(edges.len(), 1, "got: {edges:?}");
        let edge = &edges[0];
        assert!(edge.resolved, "got: {edge:?}");
        assert_eq!(edge.to, "example.com/app/other::Animal");
        assert_eq!(edge.kind, Some(TypeRelationKind::Extends));
    }

    #[test]
    fn resolve_type_edges_qualified_embed_falls_back_to_bare_name_when_qualifier_unknown() {
        // `other.Animal` where `other` has NO `file_import_aliases` entry at all for this
        // file (not just "resolves to a package with no matching type" — the qualifier
        // itself is unrecognized). This is the accepted ceiling `resolve_type_edge_target`'s
        // doc comment names (matching `resolve_one_call_edge`'s existing qualified-name
        // ceiling): fall back to a bare-name lookup of the text after the dot. Here that
        // lookup succeeds (globally unique), exercising the success path this ceiling was
        // only ever tested on its failure path (`sync.Mutex`, above) for.
        let mut packages: BTreeMap<String, PackageNode> = BTreeMap::new();
        let mut elsewhere = empty_package("elsewhere");
        elsewhere.symbols.push(SymbolNode {
            id: "elsewhere::Animal".to_string(),
            name: "Animal".to_string(),
            kind: SymbolKind::Type,
            file: PathBuf::from("elsewhere/animal.go"),
            line: 1,
            exported: true,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        });
        packages.insert("elsewhere".to_string(), elsewhere);
        packages.insert("pkg".to_string(), empty_package("pkg"));

        let site = RawTypeRelationSite {
            type_id: "pkg::Dog".to_string(),
            package_path: "pkg".to_string(),
            target_text: "other.Animal".to_string(),
            kind_hint: None,
            file: PathBuf::from("pkg/dog.go"),
            line: 1,
            dotted_text_is_go_package_qualifier: true,
            python_import: None,
        };

        // No file_import_aliases entry for "other" at all — the fallback path this test
        // targets.
        let edges = resolve_type_edges(&packages, &BTreeMap::new(), vec![site]);

        assert_eq!(edges.len(), 1, "got: {edges:?}");
        let edge = &edges[0];
        assert!(
            edge.resolved,
            "bare-name fallback should land on elsewhere::Animal — got {edge:?}"
        );
        assert_eq!(edge.to, "elsewhere::Animal");
        assert_eq!(edge.kind, Some(TypeRelationKind::Extends));
    }

    #[test]
    fn resolve_type_edges_prefers_kind_hint_over_inferred_kind_when_both_available() {
        let mut packages: BTreeMap<String, PackageNode> = BTreeMap::new();
        let mut pkg = empty_package("app");
        pkg.symbols.push(SymbolNode {
            id: "app::Foo".to_string(),
            name: "Foo".to_string(),
            kind: SymbolKind::Interface,
            file: PathBuf::from("app/foo.ts"),
            line: 1,
            exported: true,
            parent: None,
            is_pure_delegation: false,
            is_constant_return: false,
            delegation_field: None,
            params: vec![],
            used_as_value: false,
            in_trait_impl: false,
            is_test_code: false,
            via_trait: None,
            in_trait_default: false,
            accesses_self: false,
            end_line: None,
        });
        packages.insert("app".to_string(), pkg);

        let site = RawTypeRelationSite {
            type_id: "app::Bar".to_string(),
            package_path: "app".to_string(),
            target_text: "Foo".to_string(),
            kind_hint: Some(TypeRelationKind::Implements),
            file: PathBuf::from("app/bar.ts"),
            line: 2,
            dotted_text_is_go_package_qualifier: false,
            python_import: None,
        };

        let edges = resolve_type_edges(&packages, &BTreeMap::new(), vec![site]);

        assert_eq!(edges.len(), 1, "got: {edges:?}");
        let edge = &edges[0];
        assert!(edge.resolved);
        assert_eq!(edge.to, "app::Foo");
        assert_eq!(edge.kind, Some(TypeRelationKind::Implements));
    }

    #[test]
    fn resolve_type_edges_keeps_kind_hint_when_target_is_unresolved() {
        let packages: BTreeMap<String, PackageNode> = BTreeMap::new();

        let site = RawTypeRelationSite {
            type_id: "app::Bar".to_string(),
            package_path: "app".to_string(),
            target_text: "Foo".to_string(),
            kind_hint: Some(TypeRelationKind::Implements),
            file: PathBuf::from("app/bar.ts"),
            line: 2,
            dotted_text_is_go_package_qualifier: false,
            python_import: None,
        };

        let edges = resolve_type_edges(&packages, &BTreeMap::new(), vec![site]);

        assert_eq!(
            edges,
            vec![TypeRelationEdge {
                from: "app::Bar".to_string(),
                to: "Foo".to_string(),
                kind: Some(TypeRelationKind::Implements),
                resolved: false,
                file: PathBuf::from("app/bar.ts"),
                line: 2,
            }]
        );
    }

    #[test]
    fn resolve_type_edges_never_resolves_a_non_go_dotted_target_by_stripping_its_qualifier() {
        // A TS `class Foo extends React.Component {}`-style site: `target_text` is
        // `"React.Component"`, dotted, but NOT a Go package-qualified embed
        // (`dotted_text_is_go_package_qualifier: false`). A model that happens to contain
        // an unrelated local `Component` type/interface must NOT have this edge silently
        // resolve to it — that would be exactly the "guess" `TypeRelationEdge`'s doc
        // comment forbids. The dotted text is looked up atomically instead, which never
        // matches any real symbol name, so the edge stays unresolved with the raw text.
        let mut packages: BTreeMap<String, PackageNode> = BTreeMap::new();
        let mut pkg = empty_package("app");
        pkg.symbols
            .push(symbol_of_kind("Component", SymbolKind::Interface));
        packages.insert("app".to_string(), pkg);

        let site = RawTypeRelationSite {
            type_id: "app::Foo".to_string(),
            package_path: "app".to_string(),
            target_text: "React.Component".to_string(),
            kind_hint: Some(TypeRelationKind::Extends),
            file: PathBuf::from("app/foo.tsx"),
            line: 1,
            dotted_text_is_go_package_qualifier: false,
            python_import: None,
        };

        let edges = resolve_type_edges(&packages, &BTreeMap::new(), vec![site]);

        assert_eq!(
            edges,
            vec![TypeRelationEdge {
                from: "app::Foo".to_string(),
                to: "React.Component".to_string(),
                kind: Some(TypeRelationKind::Extends),
                resolved: false,
                file: PathBuf::from("app/foo.tsx"),
                line: 1,
            }],
            "must not silently resolve to the unrelated local `Component` interface"
        );
    }

    #[test]
    fn build_model_populates_type_edges_for_go_embedding() {
        let dir = tmp_dir("type-edges-go-embed");
        write_fixture(&dir, "go.mod", "module example.com/app\n\ngo 1.21\n");
        let animal = write_fixture(
            &dir,
            "types/animal.go",
            "package types\n\ntype Animal struct{}\n",
        );
        let dog = write_fixture(
            &dir,
            "types/dog.go",
            "package types\n\ntype Dog struct {\n\tAnimal\n}\n",
        );

        let file_paths = vec![animal.clone(), dog.clone()];
        let import_graph = crate::import_graph::build(&dir, &file_paths).unwrap();
        let files: Vec<(PathBuf, String)> = file_paths
            .iter()
            .map(|p| (p.clone(), std::fs::read_to_string(p).unwrap()))
            .collect();

        let model = build_model(&dir, &files, &import_graph, &PruneConfig::default()).unwrap();

        let edge = model
            .type_edges
            .iter()
            .find(|e| e.from.ends_with("::Dog"))
            .expect("type edge from Dog");
        assert!(edge.resolved, "got: {edge:?}");
        assert!(edge.to.ends_with("::Animal"), "got: {edge:?}");
        assert_eq!(edge.kind, Some(TypeRelationKind::Extends));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_model_populates_type_edges_for_go_interface_embedding() {
        let dir = tmp_dir("type-edges-go-interface-embed");
        write_fixture(&dir, "go.mod", "module example.com/app\n\ngo 1.21\n");
        let reader = write_fixture(
            &dir,
            "types/reader.go",
            "package types\n\ntype Reader interface {\n\tRead(p []byte) (n int, err error)\n}\n",
        );
        let read_writer = write_fixture(
            &dir,
            "types/readwriter.go",
            "package types\n\ntype ReadWriter interface {\n\tReader\n}\n",
        );

        let file_paths = vec![reader.clone(), read_writer.clone()];
        let import_graph = crate::import_graph::build(&dir, &file_paths).unwrap();
        let files: Vec<(PathBuf, String)> = file_paths
            .iter()
            .map(|p| (p.clone(), std::fs::read_to_string(p).unwrap()))
            .collect();

        let model = build_model(&dir, &files, &import_graph, &PruneConfig::default()).unwrap();

        let edge = model
            .type_edges
            .iter()
            .find(|e| e.from.ends_with("::ReadWriter"))
            .expect("type edge from ReadWriter");
        assert!(edge.resolved, "got: {edge:?}");
        assert!(edge.to.ends_with("::Reader"), "got: {edge:?}");
        assert_eq!(edge.kind, Some(TypeRelationKind::Implements));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_model_populates_type_edges_across_go_and_typescript_in_one_call() {
        let dir = tmp_dir("type-edges-mixed-langs");
        write_fixture(&dir, "go.mod", "module example.com/app\n\ngo 1.21\n");
        let go_animal = write_fixture(
            &dir,
            "animals/animal.go",
            "package animals\n\ntype Animal struct{}\n",
        );
        let go_dog = write_fixture(
            &dir,
            "animals/dog.go",
            "package animals\n\ntype Dog struct {\n\tAnimal\n}\n",
        );
        let ts_feline = write_fixture(&dir, "web/feline.ts", "export class Feline {}\n");
        let ts_cat = write_fixture(&dir, "web/cat.ts", "export class Cat extends Feline {}\n");

        let file_paths = vec![
            go_animal.clone(),
            go_dog.clone(),
            ts_feline.clone(),
            ts_cat.clone(),
        ];
        let import_graph = crate::import_graph::build(&dir, &file_paths).unwrap();
        let files: Vec<(PathBuf, String)> = file_paths
            .iter()
            .map(|p| (p.clone(), std::fs::read_to_string(p).unwrap()))
            .collect();

        let model = build_model(&dir, &files, &import_graph, &PruneConfig::default()).unwrap();

        assert_eq!(model.type_edges.len(), 2, "got: {:?}", model.type_edges);

        let go_edge = model
            .type_edges
            .iter()
            .find(|e| e.from.ends_with("::Dog"))
            .expect("go type edge from Dog");
        assert!(go_edge.resolved, "got: {go_edge:?}");
        assert!(go_edge.to.ends_with("::Animal"), "got: {go_edge:?}");

        let ts_edge = model
            .type_edges
            .iter()
            .find(|e| e.from.ends_with("::Cat"))
            .expect("ts type edge from Cat");
        assert!(ts_edge.resolved, "got: {ts_edge:?}");
        assert!(ts_edge.to.ends_with("::Feline"), "got: {ts_edge:?}");
        assert_eq!(ts_edge.kind, Some(TypeRelationKind::Extends));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_model_resolves_qualified_go_embed_across_two_packages_through_the_real_pipeline() {
        let dir = tmp_dir("type-edges-qualified-embed");
        write_fixture(&dir, "go.mod", "module example.com/app\n\ngo 1.21\n");
        let other_animal = write_fixture(
            &dir,
            "other/animal.go",
            "package other\n\ntype Animal struct{}\n",
        );
        let dog = write_fixture(
            &dir,
            "pkg/dog.go",
            "package pkg\n\nimport \"example.com/app/other\"\n\ntype Dog struct {\n\tother.Animal\n}\n",
        );

        let file_paths = vec![other_animal.clone(), dog.clone()];
        let import_graph = crate::import_graph::build(&dir, &file_paths).unwrap();
        let files: Vec<(PathBuf, String)> = file_paths
            .iter()
            .map(|p| (p.clone(), std::fs::read_to_string(p).unwrap()))
            .collect();

        let model = build_model(&dir, &files, &import_graph, &PruneConfig::default()).unwrap();

        let animal_id = model
            .package("example.com/app/other")
            .expect("other package exists under its module-qualified key")
            .symbols
            .iter()
            .find(|s| s.name == "Animal")
            .expect("Animal symbol exists")
            .id
            .clone();

        let edge = model
            .type_edges
            .iter()
            .find(|e| e.from.ends_with("::Dog"))
            .expect("type edge from Dog");
        assert!(edge.resolved, "got: {edge:?}");
        assert_eq!(
            edge.to, animal_id,
            "resolved via file_import_aliases, not name-only luck"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_model_type_edges_invariant_every_resolved_edge_targets_a_real_type_or_interface_node()
    {
        let dir = tmp_dir("type-edges-invariant");
        write_fixture(&dir, "go.mod", "module example.com/app\n\ngo 1.21\n");
        let go_file = write_fixture(
            &dir,
            "goworld/types.go",
            "package goworld\n\nimport \"sync\"\n\ntype Animal struct{}\n\ntype Dog struct {\n\tAnimal\n}\n\ntype Locker struct {\n\tsync.Mutex\n}\n",
        );
        let ts_file = write_fixture(
            &dir,
            "tsworld/hierarchy.ts",
            "export interface Doer {\n  do(): void;\n}\n\nexport class Feline {}\n\nexport class Cat extends Feline {}\n\nexport class Worker implements Doer {}\n",
        );
        let kt_file = write_fixture(
            &dir,
            "ktworld/Animals.kt",
            "open class Animal\n\nclass Dog : Animal()\n",
        );

        let file_paths = vec![go_file.clone(), ts_file.clone(), kt_file.clone()];
        let import_graph = crate::import_graph::build(&dir, &file_paths).unwrap();
        let files: Vec<(PathBuf, String)> = file_paths
            .iter()
            .map(|p| (p.clone(), std::fs::read_to_string(p).unwrap()))
            .collect();

        let model = build_model(&dir, &files, &import_graph, &PruneConfig::default()).unwrap();

        // Sanity: this fixture actually exercises all three `kind` outcomes, so the
        // invariant checked below isn't vacuously true over an empty/uniform edge set.
        assert!(
            model
                .type_edges
                .iter()
                .any(|e| e.resolved && e.kind == Some(TypeRelationKind::Extends)),
            "got: {:?}",
            model.type_edges
        );
        assert!(
            model
                .type_edges
                .iter()
                .any(|e| e.resolved && e.kind == Some(TypeRelationKind::Implements)),
            "got: {:?}",
            model.type_edges
        );
        assert!(
            model
                .type_edges
                .iter()
                .any(|e| !e.resolved && e.kind.is_none()),
            "got: {:?}",
            model.type_edges
        );

        let all_symbols: Vec<&SymbolNode> =
            model.packages.values().flat_map(|p| &p.symbols).collect();

        for edge in model.type_edges.iter().filter(|e| e.resolved) {
            let target = all_symbols
                .iter()
                .find(|s| s.id == edge.to)
                .unwrap_or_else(|| {
                    panic!("resolved edge {edge:?} has no matching SymbolNode for `to`")
                });
            assert!(
                matches!(target.kind, SymbolKind::Type | SymbolKind::Interface),
                "resolved edge {edge:?} targets non-type symbol {target:?}"
            );
            if let Some(kind) = edge.kind {
                let expected = match target.kind {
                    SymbolKind::Type => TypeRelationKind::Extends,
                    SymbolKind::Interface => TypeRelationKind::Implements,
                    SymbolKind::Function | SymbolKind::Method => {
                        unreachable!("asserted above every resolved edge targets Type/Interface")
                    }
                };
                assert_eq!(
                    kind, expected,
                    "edge {edge:?} kind disagrees with target's actual SymbolKind {:?}",
                    target.kind
                );
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
