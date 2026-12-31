use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::Parameters;
use rmcp::model::{ServerCapabilities, ServerInfo};
use rmcp::{ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::arch_model::{
    ArchModel, CallEdge, EdgeSource, ModelCache, ModelLevel, SymbolKind, SymbolNode,
    TypeRelationEdge, load_cached_model,
};
use crate::arch_query::ArchQuery;
use crate::check::{CheckResult, run_architecture_check, run_check, walk_and_collect_files};
use crate::config::{
    Check, ConfigSource, DEFAULTS_NOTE, Severity, find_config, find_effective_config_with,
    find_repo_root,
};
use crate::glob::matches_scope;
use crate::inline_ignores::sanitize::display_path;

#[derive(Debug, Clone)]
pub struct KibitzerServer {
    tool_router: ToolRouter<Self>,
    /// Single-slot, in-process cache shared by `list_architecture_symbols` and
    /// `get_architecture_node` (ADR-002) — `Arc`-wrapped so cloning `KibitzerServer` (the
    /// MCP framework's handler-clone convention) shares one cache instance, not a fresh
    /// empty one per clone.
    model_cache: Arc<ModelCache>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct RunChecksRequest {
    /// Absolute path to the file to check.
    file_path: String,
    /// Trigger name (e.g. "PostToolUse" or "batch"); checks with no triggers always run.
    #[serde(default = "default_trigger")]
    trigger: String,
    /// Optional explicit config file to use instead of walking up for `.kibitzer/inspect.json`
    /// (lets a config live outside the repo being analyzed). Trusted like a repo-local config:
    /// its `command` checks run. Does not affect the write-tool gate.
    #[serde(default)]
    config: Option<String>,
    /// Rust coverage commentary: `off`, `summary` (default, one `note:` line when the file is
    /// Rust) or `full` (one line per check that is not Supported for Rust). Overrides the
    /// `notes` key of `.kibitzer/inspect.json`.
    #[serde(default)]
    notes: Option<crate::config::NotesMode>,
}

fn default_trigger() -> String {
    "batch".to_string()
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct ListChecksRequest {
    /// Any path inside the repo whose `.kibitzer/inspect.json` should be listed.
    path: String,
    /// Optional explicit config file to use instead of walking up for `.kibitzer/inspect.json`
    /// (lets a config live outside the repo being analyzed). Trusted like a repo-local config:
    /// its `command` checks run. Does not affect the write-tool gate.
    #[serde(default)]
    config: Option<String>,
    /// `rust` adds the per-check Rust coverage section even in a repo with no `.rs` file
    /// (it is added automatically when the repo has one).
    #[serde(default)]
    language: Option<String>,
    /// Only list Rust coverage lines with this status slug (`supported`, `opt-in-enabled`,
    /// `opt-in-off`, `opt-in`, `disabled`, `not-applicable`, `planned`, `planned-unapproved`,
    /// `unmapped`). Implies the coverage section.
    #[serde(default)]
    status: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct ArchitectureAssessmentRequest {
    /// Any path inside the repo to assess (the repo root or a subdirectory).
    path: String,
    /// Optional glob (relative to the repo root, `**` supported) restricting which files
    /// are in scope. Applies to both the import graph and the per-file complexity pass.
    /// Defaults to the whole repo.
    #[serde(default)]
    scope: Option<String>,
    /// Whether to append a Mermaid dependency-graph section (`graph TD`, import-cycle
    /// edges highlighted). Repos over 150 nodes fall back to a text note instead —
    /// pass a narrower `scope` to render a subgraph.
    #[serde(default = "default_true")]
    include_diagram: bool,
    /// Optional explicit config file to use instead of walking up for `.kibitzer/inspect.json`
    /// (lets a config live outside the repo being analyzed). Trusted like a repo-local config:
    /// its `command` checks run. Does not affect the write-tool gate.
    #[serde(default)]
    config: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone)]
pub(crate) struct ListArchitectureSymbolsRequest {
    /// Any path inside the repo to query (the repo root or a subdirectory).
    pub(crate) path: String,
    /// Optional glob (relative to the repo root, `**` supported) restricting which
    /// packages are in scope. Defaults to the whole repo (no scope filter).
    #[serde(default)]
    pub(crate) scope: Option<String>,
    /// Restrict results to symbols belonging to exactly this package path (an
    /// `ArchModel::package` key, e.g. a Go module-qualified import path or a JS/TS
    /// directory path). Defaults to no package filter (all packages considered).
    #[serde(default)]
    pub(crate) package: Option<String>,
    /// Restrict results to one symbol kind: "type", "interface", "function", or
    /// "method". Defaults to no kind filter (all kinds returned).
    #[serde(default)]
    pub(crate) kind: Option<String>,
    /// "component" or "code". Defaults to "code" (individual symbols returned);
    /// "component" returns packages with `symbols` cleared, so it always yields zero
    /// symbol matches — pass "code" (or omit `level`) to see symbols.
    #[serde(default = "default_level")]
    pub(crate) level: String,
    /// Whether to include unexported/private symbols. Defaults to false (exported-only,
    /// matching every other pruning default in this tool).
    #[serde(default)]
    pub(crate) include_private: bool,
    /// Maximum number of symbols to return in one page. Defaults to 200; values above
    /// 1000 are clamped down to 1000.
    #[serde(default = "default_limit")]
    pub(crate) limit: usize,
    /// Opaque pagination cursor from a previous response's `next_cursor`. Defaults to
    /// `None`, which starts from the first match.
    #[serde(default)]
    pub(crate) cursor: Option<String>,
}

fn default_level() -> String {
    "code".to_string()
}

fn default_limit() -> usize {
    200
}

#[derive(Serialize)]
struct SymbolListEntry {
    package: String,
    symbol: SymbolNode,
}

#[derive(Serialize)]
struct ListArchitectureSymbolsResponse {
    total_matched: usize,
    returned: usize,
    next_cursor: Option<String>,
    /// True when `total_matched == 0`, `include_private` was false, and the pruning
    /// summary shows symbols were excluded by that default (scoped to `package`'s
    /// prefix when set) — distinguishes "nothing here" from "hidden by the exported-only
    /// default." See Story 3.1.1's pre-mortem P2 #2 finding.
    possibly_pruned: bool,
    symbols: Vec<SymbolListEntry>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct ReportFalsePositiveRequest {
    /// The check name that fired, as shown in `list_checks`/`run_checks` output (e.g.
    /// "go-ignored-error", "markdown-link-integrity").
    check_name: String,
    /// Path to the file the check fired on.
    file: String,
    /// What the edit actually did.
    what_changed: String,
    /// Why the finding doesn't apply to this edit — not just disagreement with a
    /// genuine hit. See docs/reporting-false-positives.md for the distinction.
    why_false_positive: String,
    /// The specific source-level reason the check fired anyway, if traced (e.g.
    /// "src/hook.rs::compute_changed_lines"). Omit rather than guessing.
    #[serde(default)]
    mechanism: Option<String>,
    /// "<owner>/<repo>" this fired in, if known.
    #[serde(default)]
    repo: Option<String>,
    /// The current session name/id, if known.
    #[serde(default)]
    session: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone)]
pub(crate) struct GetArchitectureNodeRequest {
    /// Any path inside the repo to query (the repo root or a subdirectory).
    pub(crate) path: String,
    /// The node to resolve: tried first as an exact `ArchModel::package` path, then as a
    /// `SymbolNode::id` (`"<package>::<Name>"`, or `"<package>::<Type>.<Method>"` for an
    /// owner-qualified method).
    pub(crate) node: String,
}

/// Upper bound on `split_sim`'s `max_ref_sites`, so one call cannot request an unbounded response.
const MAX_REF_SITES_CAP: usize = 1000;

fn effective_max_ref_sites(requested: Option<usize>) -> usize {
    requested
        .unwrap_or(crate::split_sim::DEFAULT_MAX_REF_SITES)
        .min(MAX_REF_SITES_CAP)
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct SplitSimRequest {
    /// Directory to model (the Go module root); partition files are relative to it.
    path: String,
    /// Package key as it appears in the architecture model (the Go import path).
    package: String,
    /// The proposed parts: at least two `{name, files}` objects covering every file of the
    /// package exactly once. File names are relative to `path` or to the package directory.
    partitions: Vec<crate::split_sim::PartitionSpec>,
    /// Max symbols/sites listed per cycle edge or surface entry (default 20, capped at 1000).
    #[serde(default)]
    max_ref_sites: Option<usize>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct ListRefactorOperationsRequest {
    /// Any path inside the repo to query (the repo root or a subdirectory).
    path: String,
    /// Module-qualified Go package path to list operations for.
    package: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct RefactorOperationRequest {
    /// Any path inside the repo to query (the repo root or a subdirectory).
    path: String,
    /// The operation to simulate or plan.
    operation: crate::refactor::RefactorOperation,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct ApplyRefactorRequest {
    /// Any path inside the repo to apply to (the repo root or a subdirectory).
    path: String,
    /// A plan exactly as returned by `plan_refactor`.
    plan: crate::refactor::RefactorPlan,
    /// Optional explicit config file (as for `run_checks`). It can only turn the write tools
    /// off with `"allow_write_tools": false`; it never overrides a walk-found opt-out.
    #[serde(default)]
    config: Option<String>,
    /// Apply even when a file the plan touches has uncommitted changes in git. Defaults to
    /// false: the apply is refused so the refactor cannot mix with unreviewed edits.
    #[serde(default)]
    allow_dirty: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone)]
pub(crate) struct ImpactRequest {
    /// Any path inside the repo to query (the repo root or a subdirectory).
    pub(crate) path: String,
    /// A `SymbolNode::id` whose callers to measure. Exactly one of `node`/`file` is required.
    #[serde(default)]
    pub(crate) node: Option<String>,
    /// A repo-relative (or absolute) file path: the impact of changing any symbol in it.
    #[serde(default)]
    pub(crate) file: Option<String>,
    /// Caller hops to follow. Defaults to 3; clamped to [1, `MAX_CALL_DEPTH`].
    #[serde(default = "default_impact_depth")]
    pub(crate) depth: usize,
    /// Cap on each returned list (symbols, files, tests); the rest is a "+N more" tail.
    /// Defaults to 50; clamped to [1, 500].
    #[serde(default = "default_impact_limit")]
    pub(crate) limit: usize,
    /// Include unexported symbols. Defaults to true: a private function's callers are the
    /// usual impact question.
    #[serde(default = "default_true")]
    pub(crate) include_private: bool,
}

fn default_impact_depth() -> usize {
    3
}

fn default_impact_limit() -> usize {
    50
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone)]
pub(crate) struct CallTraversalRequest {
    /// Any path inside the repo to query (the repo root or a subdirectory).
    pub(crate) path: String,
    /// The `SymbolNode::id` to traverse from — as returned by `list_architecture_symbols`
    /// or `get_architecture_node`.
    pub(crate) node: String,
    /// How many hops to follow. Defaults to 1 (immediate callers/callees only); clamped
    /// to [1, `MAX_CALL_DEPTH`]. The walk keeps a visited-node set so a recursive or
    /// mutually-recursive call chain can't loop forever.
    #[serde(default = "default_depth")]
    pub(crate) depth: usize,
}

fn default_depth() -> usize {
    1
}

/// Upper bound `call_traversal` clamps `CallTraversalRequest::depth` to — a single named
/// constant so the clamp call site and this doc comment can't drift apart.
const MAX_CALL_DEPTH: usize = 10;

/// Upper bound `type_hierarchy` clamps `TypeHierarchyRequest::depth` to — mirrors
/// `MAX_CALL_DEPTH`'s reasoning for the type-hierarchy traversal.
const MAX_TYPE_HIERARCHY_DEPTH: usize = 10;

#[derive(Serialize, Deserialize, JsonSchema)]
struct ListRefactorCandidatesRequest {
    /// Any path inside the repo to query (the repo root or a subdirectory).
    path: String,
    /// Optional glob (relative to the repo root, `**` supported) restricting which
    /// packages are considered. Defaults to the whole repo.
    #[serde(default)]
    scope: Option<String>,
    /// Whether to include unexported/private Go types and methods when clustering.
    /// Defaults to false (exported-only), matching every other pruning default in this
    /// tool family — but unlike `list_architecture_symbols`, an unexported type is the
    /// *common* case for this tool (most God-Class candidates live in internal packages),
    /// so leaving this at its default can silently return zero candidates for a repo whose
    /// real candidates are all unexported; see `possibly_pruned`.
    #[serde(default)]
    include_private: bool,
}

#[derive(Serialize)]
struct RefactorCandidateEntry {
    package: String,
    type_name: String,
    /// Each inner list is one candidate group's method ids, at least 2 groups.
    groups: Vec<Vec<String>>,
    entity_placement_score: f64,
}

#[derive(Serialize)]
struct ListRefactorCandidatesResponse {
    /// True when `candidates` is empty, `include_private` was false, and the model's
    /// pruning summary shows private symbols were excluded — distinguishes "no cohesion
    /// problems here" from "hidden by the exported-only default," same purpose as
    /// `ListArchitectureSymbolsResponse::possibly_pruned`.
    possibly_pruned: bool,
    candidates: Vec<RefactorCandidateEntry>,
}

#[derive(Serialize)]
struct CallTraversalResponse {
    node: String,
    depth: usize,
    /// True when the walk still had unexpanded nodes left when `depth` ran out —
    /// increasing `depth` may surface more edges. `false` means every reachable edge
    /// within the graph was already collected.
    truncated: bool,
    /// Unresolved calls that limit this answer: for callees, unresolved edges listed in
    /// `edges`; for callers, unresolved call sites anywhere naming a queried or listed
    /// function, any of which may be a further caller (targets SCIP marks external excluded).
    unresolved_count: usize,
    edges: Vec<CallEdgeEntry>,
}

/// [`CallEdge`] as the call-graph tools return it: `source` is always present.
#[derive(Serialize)]
struct CallEdgeEntry {
    from: String,
    to: String,
    resolved: bool,
    file: PathBuf,
    line: usize,
    source: EdgeSource,
}

impl From<CallEdge> for CallEdgeEntry {
    fn from(e: CallEdge) -> Self {
        Self {
            from: e.from,
            to: e.to,
            resolved: e.resolved,
            file: e.file,
            line: e.line,
            source: e.source,
        }
    }
}

/// The trailing name in a `SymbolNode::id` or raw callee text (`pkg::T.Method` -> `Method`).
fn last_name(text: &str) -> &str {
    text.rsplit(['.', ':']).next().unwrap_or(text).trim()
}

fn count_unresolved(
    all: &[CallEdge],
    listed: &[CallEdge],
    node: &str,
    direction: CallDirection,
) -> usize {
    match direction {
        CallDirection::Callees => listed.iter().filter(|e| !e.resolved).count(),
        CallDirection::Callers => {
            let names: std::collections::HashSet<&str> = listed
                .iter()
                .map(|e| last_name(&e.from))
                .chain([last_name(node)])
                .collect();
            all.iter()
                .filter(|e| !e.resolved && !e.external && names.contains(last_name(&e.to)))
                .count()
        }
    }
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone)]
pub(crate) struct TypeHierarchyRequest {
    /// Any path inside the repo to query (the repo root or a subdirectory).
    pub(crate) path: String,
    /// The `SymbolNode::id` (a `Type` or `Interface`) to traverse from — as returned by
    /// `list_architecture_symbols` or `get_architecture_node`.
    pub(crate) node: String,
    /// How many hops to follow. Defaults to 1 (immediate super-/subtypes only); clamped
    /// to [1, `MAX_TYPE_HIERARCHY_DEPTH`]. The walk keeps a visited-node set so a cyclic
    /// hierarchy can't loop forever.
    #[serde(default = "default_depth")]
    pub(crate) depth: usize,
    /// Whether to include unexported/private symbols when loading the model. Defaults to
    /// false, matching every other pruning default in this tool family.
    #[serde(default)]
    pub(crate) include_private: bool,
    /// Maximum number of edges to return in one page. Defaults to 200; values above 1000
    /// are clamped down to 1000.
    #[serde(default = "default_limit")]
    pub(crate) limit: usize,
    /// Opaque pagination cursor from a previous response's `next_cursor`. Defaults to
    /// `None`, which starts from the first match.
    #[serde(default)]
    pub(crate) cursor: Option<String>,
}

#[derive(Serialize)]
struct TypeHierarchyResponse {
    node: String,
    depth: usize,
    /// True when the walk still had unexpanded nodes left when `depth` ran out —
    /// increasing `depth` may surface more edges.
    truncated: bool,
    total_matched: usize,
    returned: usize,
    next_cursor: Option<String>,
    /// True when `total_matched == 0`, `include_private` was false, and the model's
    /// pruning summary shows symbols were excluded by that default — same purpose as
    /// `ListArchitectureSymbolsResponse::possibly_pruned`.
    possibly_pruned: bool,
    /// Set only when `node` resolves to a non-`Type`/`Interface` `SymbolNode` — see
    /// `non_type_node_hint`.
    node_kind: Option<SymbolKind>,
    hint: Option<String>,
    edges: Vec<TypeRelationEdge>,
}

/// `run_checks` prose: one line per failure, then (only when something failed) the one-line
/// `kibitzer:ignore` syntax for `path`'s comment leader, so an agent needs no doc fetch.
fn render_run_checks_report(results: &[CheckResult], path: &Path) -> String {
    let failed: Vec<&CheckResult> = results.iter().filter(|r| !r.passed).collect();
    if failed.is_empty() {
        return "all checks passed".to_string();
    }
    let mut lines: Vec<String> = failed
        .iter()
        .map(|r| r.summary_line(crate::check_result::SummaryTag::Severity))
        .collect();
    // Only a native, anchored finding can be dismissed by a directive; omit the hint otherwise.
    if let Some(anchor) = failed.iter().find_map(|r| r.inline.first_anchor()) {
        lines.push(crate::inline_ignores::syntax_hint(
            path,
            Some(anchor),
            &crate::inline_ignores::InlineOutcome::union_rule_ids(failed.iter().map(|r| &r.inline)),
        ));
    }
    let canonical = path.canonicalize().ok();
    let echoed: Vec<&Path> = std::iter::once(path).chain(canonical.as_deref()).collect();
    crate::inline_ignores::sanitize::strip_unsafe_with_paths(&lines.join("\n"), &echoed)
}

/// Serializes an ad hoc `{"error": "..."}` JSON object — kept as JSON (not a plain
/// string) so a caller of these two JSON-returning tools never has to branch on response
/// shape between the success and failure path, per ADR-001.
fn json_error(message: String) -> String {
    serde_json::to_string(&serde_json::json!({ "error": message }))
        .unwrap_or_else(|_| "{\"error\":\"failed to serialize error\"}".to_string())
}

/// Which direction `traverse_call_edges` walks — an enum instead of a boolean flag so
/// call sites read as `CallDirection::Callees`/`Callers` rather than a bare `true`/`false`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) enum CallDirection {
    /// Follows `from -> to`: "what does this node call?"
    Callees,
    /// Follows `to -> from`: "what calls this node?"
    Callers,
}

impl CallDirection {
    /// `(near, far)`: `near` is the endpoint a frontier node is matched against, `far` is
    /// the endpoint that continues the walk.
    fn endpoints(self, edge: &CallEdge) -> (&str, &str) {
        match self {
            CallDirection::Callees => (&edge.from, &edge.to),
            CallDirection::Callers => (&edge.to, &edge.from),
        }
    }
}

/// `direction`-relevant near-endpoint -> edges index, built once per `traverse_call_edges`
/// call instead of rescanning `edges` linearly on every hop — a repo-scale call graph
/// walked at `depth: 10` would otherwise redo an O(edges) scan per frontier node per hop.
type CallAdjacency<'a> = std::collections::HashMap<&'a str, Vec<&'a CallEdge>>;

fn build_call_adjacency(edges: &[CallEdge], direction: CallDirection) -> CallAdjacency<'_> {
    let mut by_near: CallAdjacency = std::collections::HashMap::new();
    for edge in edges {
        by_near
            .entry(direction.endpoints(edge).0)
            .or_default()
            .push(edge);
    }
    by_near
}

/// One BFS layer: every edge in `by_near` keyed by a node in `frontier` is collected, and
/// its far endpoint queued for the next layer unless already `visited` — the guard that
/// stops a recursive/mutually-recursive call chain from looping forever.
fn expand_call_frontier(
    by_near: &CallAdjacency,
    direction: CallDirection,
    frontier: &[String],
    visited: &mut std::collections::HashSet<String>,
    collected: &mut Vec<CallEdge>,
) -> Vec<String> {
    let mut next = Vec::new();
    for node in frontier {
        let Some(edges) = by_near.get(node.as_str()) else {
            continue;
        };
        for edge in edges {
            collected.push((*edge).clone());
            let far = direction.endpoints(edge).1;
            if visited.insert(far.to_string()) {
                next.push(far.to_string());
            }
        }
    }
    next
}

/// Bounded BFS over `edges` from `start` (a `SymbolNode::id`), in `direction`. Returns
/// the collected edges and whether a further hop would actually surface more edges — a
/// node in the final frontier still being a `by_near` key means expanding once more would
/// find something, vs. `false` when `depth` happened to land exactly on a leaf (see
/// `CallTraversalResponse::truncated`).
fn traverse_call_edges(
    edges: &[CallEdge],
    start: &str,
    depth: usize,
    direction: CallDirection,
) -> (Vec<CallEdge>, bool) {
    let by_near = build_call_adjacency(edges, direction);
    let mut visited: std::collections::HashSet<String> = std::collections::HashSet::new();
    visited.insert(start.to_string());
    let mut frontier: Vec<String> = vec![start.to_string()];
    let mut collected: Vec<CallEdge> = Vec::new();

    for hop in 0..depth {
        let next_frontier =
            expand_call_frontier(&by_near, direction, &frontier, &mut visited, &mut collected);
        if next_frontier.is_empty() {
            return (collected, false);
        }
        if hop + 1 == depth {
            let truncated = next_frontier
                .iter()
                .any(|n| by_near.contains_key(n.as_str()));
            return (collected, truncated);
        }
        frontier = next_frontier;
    }
    (collected, false)
}

/// Which direction `traverse_type_edges` walks — mirrors `CallDirection`'s reasoning for
/// the type-hierarchy graph.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) enum TypeHierarchyDirection {
    /// Follows `from -> to`: "what does this type extend/implement?"
    Supertypes,
    /// Follows `to -> from`: "what extends/implements this type?"
    Subtypes,
}

impl TypeHierarchyDirection {
    /// `(near, far)`: `near` is the endpoint a frontier node is matched against, `far` is
    /// the endpoint that continues the walk.
    fn endpoints(self, edge: &TypeRelationEdge) -> (&str, &str) {
        match self {
            TypeHierarchyDirection::Supertypes => (&edge.from, &edge.to),
            TypeHierarchyDirection::Subtypes => (&edge.to, &edge.from),
        }
    }

    /// The registered MCP tool name for this direction — used to build a direction-correct
    /// `non_type_node_hint` message (a `list_subtypes` caller should be told to retry with
    /// `list_subtypes`, not a hardcoded `list_supertypes`).
    fn tool_name(self) -> &'static str {
        match self {
            TypeHierarchyDirection::Supertypes => "list_supertypes",
            TypeHierarchyDirection::Subtypes => "list_subtypes",
        }
    }
}

/// `direction`-relevant near-endpoint -> edges index, built once per `traverse_type_edges`
/// call instead of rescanning `edges` linearly on every hop — same reasoning as
/// `CallAdjacency`.
type TypeAdjacency<'a> = std::collections::HashMap<&'a str, Vec<&'a TypeRelationEdge>>;

fn build_type_adjacency(
    edges: &[TypeRelationEdge],
    direction: TypeHierarchyDirection,
) -> TypeAdjacency<'_> {
    let mut by_near: TypeAdjacency = std::collections::HashMap::new();
    for edge in edges {
        by_near
            .entry(direction.endpoints(edge).0)
            .or_default()
            .push(edge);
    }
    by_near
}

/// One BFS layer: every edge in `by_near` keyed by a node in `frontier` is collected, and
/// its far endpoint queued for the next layer unless already `visited` — the guard that
/// stops a cyclic type hierarchy from looping forever.
fn expand_type_frontier(
    by_near: &TypeAdjacency,
    direction: TypeHierarchyDirection,
    frontier: &[String],
    visited: &mut std::collections::HashSet<String>,
    collected: &mut Vec<TypeRelationEdge>,
) -> Vec<String> {
    let mut next = Vec::new();
    for node in frontier {
        let Some(edges) = by_near.get(node.as_str()) else {
            continue;
        };
        for edge in edges {
            collected.push((*edge).clone());
            let far = direction.endpoints(edge).1;
            if visited.insert(far.to_string()) {
                next.push(far.to_string());
            }
        }
    }
    next
}

/// Bounded BFS over `edges` from `start` (a `SymbolNode::id`), in `direction`. Returns
/// the collected edges and whether a further hop would actually surface more edges — same
/// semantics as `traverse_call_edges`' `truncated` return value.
fn traverse_type_edges(
    edges: &[TypeRelationEdge],
    start: &str,
    depth: usize,
    direction: TypeHierarchyDirection,
) -> (Vec<TypeRelationEdge>, bool) {
    let by_near = build_type_adjacency(edges, direction);
    let mut visited: std::collections::HashSet<String> = std::collections::HashSet::new();
    visited.insert(start.to_string());
    let mut frontier: Vec<String> = vec![start.to_string()];
    let mut collected: Vec<TypeRelationEdge> = Vec::new();

    for hop in 0..depth {
        let next_frontier =
            expand_type_frontier(&by_near, direction, &frontier, &mut visited, &mut collected);
        if next_frontier.is_empty() {
            return (collected, false);
        }
        if hop + 1 == depth {
            let truncated = next_frontier
                .iter()
                .any(|n| by_near.contains_key(n.as_str()));
            return (collected, truncated);
        }
        frontier = next_frontier;
    }
    (collected, false)
}

/// Parses a pagination cursor into an offset. `None` legitimately means "start from page
/// 1"; a non-numeric cursor is corrupt input and must surface as an error (the returned
/// `Err` message) rather than silently reset to page 1 — shared by every tool that pairs
/// with `paginate`.
fn parse_cursor(cursor: Option<&str>) -> Result<usize, String> {
    match cursor {
        None => Ok(0),
        Some(c) => c
            .parse::<usize>()
            .map_err(|_| format!("invalid cursor: {c:?}")),
    }
}

/// Shared skip/take/next_cursor pagination — extracted out of
/// `list_architecture_symbols` (its original, sole caller) so `type_hierarchy` can reuse
/// the same page-and-cursor semantics rather than reimplementing them. Returns
/// `(page, total_matched, next_cursor)`; `next_cursor` is `Some(next_offset)` only when
/// more items remain past this page.
fn paginate<T>(items: Vec<T>, offset: usize, limit: usize) -> (Vec<T>, usize, Option<String>) {
    let total_matched = items.len();
    let page: Vec<T> = items.into_iter().skip(offset).take(limit).collect();
    let returned = page.len();
    let next_offset = offset + returned;
    let next_cursor = if next_offset < total_matched {
        Some(next_offset.to_string())
    } else {
        None
    };
    (page, total_matched, next_cursor)
}

/// Resolves `node` to a `SymbolNode` the same way `get_architecture_node` does (a linear
/// scan of `model.packages`), and — only when found AND its kind is neither `Type` nor
/// `Interface` — returns that kind plus a hint string steering the caller toward
/// `get_architecture_node`. Returns `None` when `node` doesn't resolve to any symbol at
/// all, or resolves to a `Type`/`Interface`; both cases fall through to normal
/// `type_hierarchy` handling (an unknown node yields empty edges, not this hint).
///
/// `direction` names the *actual* tool the caller invoked (`list_supertypes` or
/// `list_subtypes`) in the returned hint, rather than hardcoding one — both tools share
/// this helper via `type_hierarchy`.
/// Linear scan for a `SymbolNode` by id across every package — shared by
/// `get_architecture_node` and `non_type_node_hint` rather than each reimplementing it.
pub(crate) fn list_symbols_response(
    model: &ArchModel,
    req: &ListArchitectureSymbolsRequest,
) -> String {
    let level = if req.level.eq_ignore_ascii_case("component") {
        ModelLevel::Component
    } else {
        ModelLevel::Code
    };
    let limit = req.limit.clamp(1, 1000);
    let offset = match parse_cursor(req.cursor.as_deref()) {
        Ok(offset) => offset,
        Err(e) => return json_error(e),
    };

    let scope: Vec<String> = req.scope.iter().cloned().collect();
    let filtered = model.filtered(&scope, level);

    let mut matches: Vec<(String, SymbolNode)> = Vec::new();
    for (pkg_path, pkg) in &filtered.packages {
        if let Some(want_pkg) = &req.package
            && pkg_path != want_pkg
        {
            continue;
        }
        for sym in &pkg.symbols {
            if let Some(k) = &req.kind
                && !symbol_kind_matches(sym.kind, k)
            {
                continue;
            }
            matches.push((pkg_path.clone(), sym.clone()));
        }
    }

    let (page, total_matched, next_cursor) = paginate(matches, offset, limit);
    let returned = page.len();

    let possibly_pruned = total_matched == 0
        && !req.include_private
        && match &req.package {
            Some(pkg) => {
                let prefix = format!("{pkg}::");
                model
                    .pruning
                    .pruned_symbol_ids
                    .iter()
                    .any(|id| id.starts_with(&prefix))
            }
            None => !model.pruning.pruned_symbol_ids.is_empty(),
        };

    let symbols: Vec<SymbolListEntry> = page
        .into_iter()
        .map(|(package, symbol)| SymbolListEntry { package, symbol })
        .collect();

    let response = ListArchitectureSymbolsResponse {
        total_matched,
        returned,
        next_cursor,
        possibly_pruned,
        symbols,
    };
    serde_json::to_string(&response)
        .unwrap_or_else(|e| json_error(format!("error serializing response: {e}")))
}

/// Always resolved against the default (`include_private: false`) model: the "exists but
/// pruned" step (Story 3.1.2 AC3) depends on `pruning.pruned_symbol_ids`, which is only
/// populated on that model.
pub(crate) fn node_response(model: &ArchModel, req: &GetArchitectureNodeRequest) -> String {
    let value = if let Some(pkg) = model.package(&req.node) {
        serde_json::json!({ "kind": "package", "package": pkg })
    } else if let Some(sym) = find_symbol(model, &req.node) {
        serde_json::json!({ "kind": "symbol", "symbol": sym })
    } else if model.pruning.pruned_symbol_ids.contains(&req.node) {
        serde_json::json!({
            "kind": "not_found",
            "node": req.node,
            "exists_but_pruned": true,
            "hint": "retry with include_private: true",
        })
    } else {
        serde_json::json!({
            "kind": "not_found",
            "node": req.node,
            "exists_but_pruned": false,
        })
    };
    serde_json::to_string(&value)
        .unwrap_or_else(|e| json_error(format!("error serializing response: {e}")))
}

pub(crate) fn impact_response(model: &ArchModel, req: &ImpactRequest) -> String {
    let target = match (&req.node, &req.file) {
        (Some(n), None) => crate::impact::ImpactTarget::Symbol(n),
        (None, Some(f)) => crate::impact::ImpactTarget::File(f),
        _ => return json_error("provide exactly one of `node` or `file`".to_string()),
    };
    let report = crate::impact::compute_impact(
        model,
        target,
        req.depth.clamp(1, MAX_CALL_DEPTH),
        req.limit.clamp(1, 500),
    );
    serde_json::to_string(&report)
        .unwrap_or_else(|e| json_error(format!("error serializing response: {e}")))
}

pub(crate) fn call_traversal_response(
    model: &ArchModel,
    req: &CallTraversalRequest,
    direction: CallDirection,
) -> String {
    let depth = req.depth.clamp(1, MAX_CALL_DEPTH);
    let (edges, truncated) = traverse_call_edges(&model.call_edges, &req.node, depth, direction);

    let unresolved_count = count_unresolved(&model.call_edges, &edges, &req.node, direction);
    let response = CallTraversalResponse {
        node: req.node.clone(),
        depth,
        truncated,
        unresolved_count,
        edges: edges.into_iter().map(CallEdgeEntry::from).collect(),
    };
    serde_json::to_string(&response)
        .unwrap_or_else(|e| json_error(format!("error serializing response: {e}")))
}

pub(crate) fn type_hierarchy_response(
    model: &ArchModel,
    req: &TypeHierarchyRequest,
    direction: TypeHierarchyDirection,
) -> String {
    let depth = req.depth.clamp(1, MAX_TYPE_HIERARCHY_DEPTH);
    let limit = req.limit.clamp(1, 1000);
    let offset = match parse_cursor(req.cursor.as_deref()) {
        Ok(offset) => offset,
        Err(e) => return json_error(e),
    };

    let (all_edges, truncated) =
        traverse_type_edges(&model.type_edges, &req.node, depth, direction);
    let (edges, total_matched, next_cursor) = paginate(all_edges, offset, limit);
    let returned = edges.len();

    // `non_type_node_hint` is only ever informative on a zero-match result: a
    // Function/Method id can never match a TypeRelationEdge endpoint (every edge's
    // `from`/`to` is a Type/Interface id when resolved), so BFS already returns empty
    // for exactly the case this hint explains — checking it eagerly, before BFS, would
    // pay its own whole-model linear scan on every call for no benefit.
    let (node_kind, hint) = if total_matched == 0 {
        match non_type_node_hint(model, &req.node, direction) {
            Some((kind, hint)) => (Some(kind), Some(hint)),
            None => (None, None),
        }
    } else {
        (None, None)
    };

    // `node_kind.is_some()` means `node` definitively resolved to a real, non-pruned
    // symbol (just not a Type/Interface) — an unrelated symbol being pruned elsewhere
    // in the model doesn't make that ambiguous, so `possibly_pruned` only applies to
    // the "nothing matched at all" case.
    let possibly_pruned = node_kind.is_none()
        && total_matched == 0
        && !req.include_private
        && !model.pruning.pruned_symbol_ids.is_empty();

    let response = TypeHierarchyResponse {
        node: req.node.clone(),
        depth,
        truncated,
        total_matched,
        returned,
        next_cursor,
        possibly_pruned,
        node_kind,
        hint,
        edges,
    };
    serde_json::to_string(&response)
        .unwrap_or_else(|e| json_error(format!("error serializing response: {e}")))
}

fn find_symbol<'a>(model: &'a ArchModel, id: &str) -> Option<&'a SymbolNode> {
    model
        .packages
        .values()
        .find_map(|pkg| pkg.symbols.iter().find(|s| s.id == id))
}

fn non_type_node_hint(
    model: &ArchModel,
    node: &str,
    direction: TypeHierarchyDirection,
) -> Option<(SymbolKind, String)> {
    let sym = find_symbol(model, node)?;
    match sym.kind {
        SymbolKind::Type | SymbolKind::Interface => None,
        other => Some((
            other,
            format!(
                "node exists but is not a Type or Interface; call get_architecture_node \
                 to check node.kind before calling {}",
                direction.tool_name()
            ),
        )),
    }
}

fn symbol_kind_matches(kind: SymbolKind, want: &str) -> bool {
    match kind {
        SymbolKind::Type => want.eq_ignore_ascii_case("type"),
        SymbolKind::Interface => want.eq_ignore_ascii_case("interface"),
        SymbolKind::Function => want.eq_ignore_ascii_case("function"),
        SymbolKind::Method => want.eq_ignore_ascii_case("method"),
    }
}

/// Names of the natively registered per-file complexity checkers (one per language) that
/// an architecture assessment runs across every in-scope file, alongside whichever
/// `architecture_checker`s the repo's `.kibitzer/inspect.json` configures. Kept as a fixed
/// list rather than deriving from `checker::registry()` so a future non-complexity native
/// checker (e.g. `primitive-obsession`) isn't silently swept into "architecture."
const SYNTAX_RULES_CHECKERS: &[&str] = &[
    "syntax-rules",
    "syntax-rules-typescript",
    "syntax-rules-tsx",
    "syntax-rules-javascript",
    "syntax-rules-python",
    "syntax-rules-java",
    "syntax-rules-kotlin",
    "syntax-rules-rust",
];

/// The 7 finding categories every `ArchFinding` message now self-tags with a mandatory
/// `[category]` bracket prefix (Story 6.1.1) — in the declaration order the breakdown
/// line below renders them in. `component` is the checker-independent zero-match-
/// advisory tag `zero_match_advisory<T>` emits (Story 1.1.3), distinct from
/// `component-deps`: `ContentChecker`/`NamingChecker` emit it too, not just
/// `ComponentDependencyChecker`.
const FINDING_CATEGORIES: [&str; 7] = [
    "import-cycle",
    "layering",
    "coupling",
    "component-deps",
    "content",
    "naming",
    "component",
];

/// Parses each output line's mandatory `[category]` bracket prefix (Story 6.1.1) and
/// counts occurrences per category. A line with no recognized category tag — a per-file
/// complexity finding from `SYNTAX_RULES_CHECKERS`, or an `error running ...` line — is
/// not counted. A line is credited to at most one category (the first match in
/// `FINDING_CATEGORIES` order), since every finding carries exactly one category tag.
/// Findings shown per check in `architecture_assessment`; the rest collapse to a `+M more`
/// line. Same bound as `check_result::MAX_SUMMARY_LINES`, the existing per-check cap.
const MAX_FINDINGS_PER_CHECK: usize = 20;

/// Appends at most [`MAX_FINDINGS_PER_CHECK`] of `check_lines` to `lines` (plus a `+M more`
/// line for the remainder) and all of them to `all`.
fn push_capped(
    lines: &mut Vec<String>,
    all: &mut Vec<String>,
    check_lines: Vec<String>,
    check_name: &str,
) {
    let hidden = check_lines.len().saturating_sub(MAX_FINDINGS_PER_CHECK);
    lines.extend(check_lines.iter().take(MAX_FINDINGS_PER_CHECK).cloned());
    if hidden > 0 {
        lines.push(format!(
            "[advisory] {check_name}: +{hidden} more finding(s) not shown (top {MAX_FINDINGS_PER_CHECK} per check)"
        ));
    }
    all.extend(check_lines);
}

fn category_breakdown(lines: &[String]) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for line in lines {
        for category in FINDING_CATEGORIES {
            if line.contains(&format!("[{category}]")) {
                *counts.entry(category.to_string()).or_insert(0) += 1;
                break;
            }
        }
    }
    counts
}

/// Renders `category_breakdown`'s counts as the one-line summary shown immediately
/// under the aggregate count line (Story 6.1.2), in `FINDING_CATEGORIES`' declared
/// order, omitting categories with zero findings. `None` when nothing was categorized
/// (e.g. a clean repo with no findings at all).
fn format_category_breakdown(counts: &BTreeMap<String, usize>) -> Option<String> {
    let parts: Vec<String> = FINDING_CATEGORIES
        .iter()
        .filter_map(|cat| counts.get(*cat).map(|n| format!("{cat}: {n}")))
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(format!("  {}", parts.join(", ")))
    }
}

/// Canned per-rule-id recommendation text for findings whose message doesn't already
/// embed one (coupling/long-function/deep-nesting/long-parameter-list all do, inline).
fn recommendation_for(check_name: &str) -> Option<&'static str> {
    match check_name {
        "import-cycles" => Some(
            "import-cycles: break the cycle by extracting the shared pieces both packages \
             depend on into a third package, or inverting one side to depend on an \
             interface instead of the concrete package.",
        ),
        "layering" => Some(
            "layering: move the offending import behind an interface owned by the higher \
             layer, or relocate the responsibility that requires it into a layer that's \
             already allowed to depend downward.",
        ),
        "component-deps" => Some(
            "component-deps: either relocate the offending code into a component already \
             allowed to hold that dependency, or add it to the target component's \
             may_depend_on list if the dependency is actually intended.",
        ),
        "content-rules" => Some(
            "content-rules: move the offending declaration into a component whose \
             allowed_kinds already permits its kind, or add that kind to the target \
             component's allowed_kinds if it's actually intended to live there.",
        ),
        "naming-rules" => Some(
            "naming-rules: rename the offending declaration to match its component's \
             required pattern, or adjust the naming_rules pattern if the existing name is \
             actually intended.",
        ),
        _ => None,
    }
}

/// `DEFAULTS_NOTE` plus a newline when the run used built-in defaults, else empty.
fn defaults_note_prefix(source: &ConfigSource) -> String {
    match source {
        ConfigSource::Defaults => format!("{DEFAULTS_NOTE}\n"),
        ConfigSource::File(_) => String::new(),
    }
}

#[tool_router(router = tool_router)]
impl KibitzerServer {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
            model_cache: Arc::new(ModelCache::new()),
        }
    }

    #[tool(
        description = "List the checks that actually run above the given path: the built-in default \
                        catalog, overlaid with the nearest .kibitzer/inspect.json if one exists. \
                        In a repo with Rust files (or with language=rust or a status filter) it adds a \
                        per-check Rust coverage section, one `<name>: <label>` line per check. There is \
                        no enable action over MCP: for an opt-in check, run the printed \
                        `kibitzer check enable` command or edit .kibitzer/inspect.json yourself."
    )]
    async fn list_checks(&self, req: Parameters<ListChecksRequest>) -> String {
        let path = PathBuf::from(&req.0.path);
        let config_override = req.0.config.as_deref().map(Path::new);
        match find_effective_config_with(config_override, &path) {
            Ok((config, root, source)) => {
                // Loaded once for the whole listing rather than once per check.
                let registry =
                    crate::plugin::Registry::load(&crate::plugin::default_registry_path());
                let names: Vec<String> = config
                    .checks
                    .iter()
                    .map(|c| {
                        // Task 4.3.1d: flag a plugin-backed check whose binary is missing
                        // right in the listing, instead of only discovering it via a
                        // failed `run_checks` call.
                        let plugin_tag = if registry.missing_binary_for(&c.name).is_some() {
                            ", plugin=not-installed"
                        } else {
                            ""
                        };
                        format!(
                            "{} ({:?}, scope={:?}{plugin_tag})",
                            c.name, c.severity, c.scope
                        )
                    })
                    .collect();
                let rust_section = crate::rust_coverage::list_section(
                    &config,
                    &root,
                    req.0.language.as_deref(),
                    req.0.status.as_deref(),
                )
                .map(|s| format!("\n{s}"))
                .unwrap_or_default();
                let warnings: String = crate::config::unknown_name_warnings(&config)
                    .into_iter()
                    .map(|w| format!("{w}\n"))
                    .collect();
                format!(
                    "{}{warnings}config root: {}\nchecks:\n{}{rust_section}",
                    defaults_note_prefix(&source),
                    root.display(),
                    names.join("\n")
                )
            }
            Err(e) => format!("error reading config: {e}"),
        }
    }

    #[tool(
        description = "File a suspected false-positive report for a kibitzer check: a check that \
                        fired on an edit which, on inspection, didn't actually introduce (or \
                        doesn't actually contain) the problem the check claims. Do not use this \
                        for a check you simply disagree with on a genuine hit, and not for one \
                        site you decided is acceptable: use a `kibitzer:ignore <check> -- <why>` \
                        comment for that. Queues the report \
                        locally (~/.local/share/kibitzer/false-positive-reports.jsonl by default) \
                        for later triage into docs/<check_name>-false-positives.md — see \
                        docs/reporting-false-positives.md. Use `kibitzer check false-positives \
                        list` to review the queue."
    )]
    async fn report_false_positive(&self, req: Parameters<ReportFalsePositiveRequest>) -> String {
        let file = crate::false_positive::normalize_path(std::path::Path::new(&req.0.file))
            .to_string_lossy()
            .into_owned();
        let report = crate::false_positive::FalsePositiveReport {
            date: crate::false_positive::today_date_string(),
            check_name: req.0.check_name,
            file: file.clone(),
            what_changed: req.0.what_changed,
            why_false_positive: req.0.why_false_positive,
            mechanism: req.0.mechanism,
            repo: req.0.repo,
            session: req.0.session,
            file_hash: crate::false_positive::file_content_hash(std::path::Path::new(&file)),
            language: crate::false_positive::language_for_file(std::path::Path::new(&file)),
        };
        let path = crate::false_positive::default_queue_path();
        match crate::false_positive::append_report(&path, &report) {
            Ok(()) => crate::false_positive::confirmation(&report, &path),
            Err(e) => format!("error queuing false-positive report: {e}"),
        }
    }

    #[tool(
        description = "Run a whole-repo architecture assessment: configured architecture_checker \
                        checks (import cycles, layering, coupling) plus per-file complexity rules \
                        across every in-scope file, with canned recommendations for structural findings."
    )]
    async fn architecture_assessment(
        &self,
        req: Parameters<ArchitectureAssessmentRequest>,
    ) -> String {
        let path = PathBuf::from(&req.0.path);
        let config_override = req.0.config.as_deref().map(Path::new);
        let (config, repo_root, source) = match find_effective_config_with(config_override, &path) {
            Ok(c) => c,
            Err(e) => return format!("error reading config: {e}"),
        };
        // Loaded once for the whole assessment (every checker, every file below)
        // instead of once per (file, checker) pair — same rationale as `registry`.
        let run_ctx = match crate::run_context::RunContext::load(&repo_root) {
            Ok(a) => a,
            Err(e) => return format!("error reading accepted findings: {e}"),
        };

        let mut files = match walk_and_collect_files(&repo_root) {
            Ok(files) => files,
            Err(e) => return format!("error walking repo: {e}"),
        };
        if let Some(scope) = &req.0.scope {
            let scopes = [scope.clone()];
            files.retain(|f| {
                let rel = f
                    .strip_prefix(&repo_root)
                    .unwrap_or(f)
                    .to_string_lossy()
                    .to_string();
                matches_scope(&rel, &scopes)
            });
        }

        let mut lines: Vec<String> = Vec::new();
        // Uncapped copy of every finding line: the category breakdown counts what was found,
        // not just what is shown.
        let mut all_finding_lines: Vec<String> = Vec::new();
        let mut recommendations: Vec<&'static str> = Vec::new();
        let mut finding_count = 0usize;

        for check in &config.checks {
            if check.architecture_checker.is_none() {
                continue;
            }
            let result =
                match run_architecture_check(check, &repo_root, &files, &config.architecture) {
                    Ok(r) => r,
                    Err(e) => {
                        lines.push(format!("error running {}: {e}", check.name));
                        continue;
                    }
                };
            if result.passed {
                continue;
            }
            let mut check_lines: Vec<String> = Vec::new();
            // Render each finding's EFFECTIVE severity — `severity_override.unwrap_or(check.severity)`
            // — rather than `result.severity` once for the whole `Check`. Without this, a
            // zero-match-component advisory (`severity_override: Some(Advisory)`, set
            // unconditionally by `zero_match_advisory`/every checker) would inherit
            // whatever severity the user configured for the enclosing `Check` — so a
            // `component-deps` check set to `"severity": "blocking"` renders its own
            // harmless zero-match advisories as `[blocking]`, defeating the guarantee
            // `ArchFinding.severity_override` exists to provide. `result.findings` (populated
            // by `run_architecture_check`) carries the per-finding data; fall back to the
            // old flattened-`output` rendering only if `findings` is unexpectedly empty
            // (e.g. an old cached `CheckResult` predating this field, or a future
            // architecture-checker source that doesn't populate it).
            if result.findings.is_empty() {
                let level = match result.severity {
                    Severity::Blocking => "blocking",
                    Severity::Advisory => "advisory",
                };
                for finding_line in result.output.lines().filter(|l| !l.is_empty()) {
                    check_lines.push(format!("[{level}] {finding_line}"));
                }
            } else {
                for finding in &result.findings {
                    let level = match finding.severity_override.unwrap_or(result.severity) {
                        Severity::Blocking => "blocking",
                        Severity::Advisory => "advisory",
                    };
                    let location = match (&finding.file, finding.line) {
                        (Some(file), Some(line)) => {
                            format!("{}:{}: ", display_path(file), line)
                        }
                        (Some(file), None) => format!("{}: ", display_path(file)),
                        (None, _) => String::new(),
                    };
                    check_lines.push(format!("[{level}] {location}{}", finding.message));
                }
            }
            finding_count += check_lines.len();
            push_capped(&mut lines, &mut all_finding_lines, check_lines, &check.name);
            if let Some(rec) = recommendation_for(&check.name) {
                recommendations.push(rec);
            }
        }

        for checker_name in SYNTAX_RULES_CHECKERS {
            let matching_check = config
                .checks
                .iter()
                .find(|c| c.checker.as_deref() == Some(*checker_name));
            let severity = matching_check
                .map(|c| c.severity)
                .unwrap_or(Severity::Advisory);
            let options = matching_check.and_then(|c| c.options.clone());
            let synthetic = Check {
                name: (*checker_name).to_string(),
                command: None,
                checker: Some((*checker_name).to_string()),
                architecture_checker: None,
                severity,
                scope: vec![],
                triggers: vec![],
                message: None,
                output_format: None,
                options,
            };
            // `synthetic.checker` is always `Some` here, so `run_check` takes the native-
            // checker path and never consults the registry — an empty one avoids an
            // unused `registry.json` load on every (file, checker) pair in this loop.
            let no_plugins = crate::plugin::Registry::default();
            let mut check_lines: Vec<String> = Vec::new();
            for file in &files {
                let result =
                    match run_check(&synthetic, &repo_root, file, None, &no_plugins, &run_ctx) {
                        Ok(r) => r,
                        Err(e) => {
                            lines.push(format!(
                                "error running {checker_name} on {}: {e}",
                                file.display()
                            ));
                            continue;
                        }
                    };
                if result.passed || result.output.is_empty() {
                    continue;
                }
                let level = match result.severity {
                    Severity::Blocking => "blocking",
                    Severity::Advisory => "advisory",
                };
                for finding_line in result.output.lines().filter(|l| !l.is_empty()) {
                    check_lines.push(format!("[{level}] {finding_line}"));
                }
            }
            finding_count += check_lines.len();
            push_capped(
                &mut lines,
                &mut all_finding_lines,
                check_lines,
                checker_name,
            );
        }

        let mut output = format!(
            "{}architecture assessment: {} finding(s) across {} file(s)\n",
            defaults_note_prefix(&source),
            finding_count,
            files.len()
        );
        if let Some(breakdown) = format_category_breakdown(&category_breakdown(&all_finding_lines))
        {
            output.push_str(&breakdown);
            output.push('\n');
        }
        if lines.is_empty() {
            output.push_str("no findings\n");
        } else {
            output.push_str(&lines.join("\n"));
            output.push('\n');
        }
        if !recommendations.is_empty() {
            recommendations.sort_unstable();
            recommendations.dedup();
            output.push_str("\n## Recommendations\n");
            for rec in recommendations {
                output.push_str(&format!("- {rec}\n"));
            }
        }
        output.push_str("\n## Dependency graph\n");
        if req.0.include_diagram {
            match crate::import_graph::build(&repo_root, &files) {
                Ok(graph) => {
                    let components = config.architecture.effective_components();
                    let diagram = crate::mermaid::render_dependency_graph(&graph, &components);
                    if diagram.starts_with("graph TD") {
                        output.push_str("```mermaid\n");
                        output.push_str(&diagram);
                        output.push_str("\n```\n");
                    } else {
                        output.push_str(&diagram);
                        output.push('\n');
                    }
                }
                Err(e) => output.push_str(&format!("error building import graph: {e}\n")),
            }
        } else {
            output.push_str("(omitted: include_diagram was false)\n");
        }
        let echoed: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
        crate::inline_ignores::sanitize::strip_unsafe_with_paths(&output, &echoed)
    }

    #[tool(
        description = "Run all in-scope checks against a single file for the given trigger and report failures."
    )]
    async fn run_checks(&self, req: Parameters<RunChecksRequest>) -> String {
        let file_path = PathBuf::from(&req.0.file_path);
        let req_path = file_path.clone();
        let trigger = req.0.trigger;
        let config_override = req.0.config.map(PathBuf::from);
        // Command-based checks can each block for up to `COMMAND_TIMEOUT` — run the
        // whole synchronous dispatch on a blocking-pool thread (the same pattern
        // `load_model_off_stack` uses for the whole-repo model build below) instead of
        // inline on this `async fn`'s stack, where it would tie up a tokio worker thread
        // with no `.await` point for the entire duration.
        let notes_flag = req.0.notes;
        let outcome = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
            let (config, repo_root, source) =
                find_effective_config_with(config_override.as_deref(), &file_path)?;
            let registry = crate::plugin::Registry::load(&crate::plugin::default_registry_path());
            let run_ctx = crate::run_context::RunContext::load(&repo_root)?;
            let mut record =
                crate::rust_coverage::DispatchRecord::new(crate::rust_coverage::Entry::SingleFile);
            let results = crate::check::run_checks_for_trigger_recorded(
                &config.checks,
                &trigger,
                crate::check::DispatchTarget {
                    repo_root: &repo_root,
                    file_path: &file_path,
                    changed_lines: None,
                },
                &registry,
                &run_ctx,
                &mut record,
            )?;
            let notes = crate::rust_coverage::resolve_notes(notes_flag, &config);
            let note_lines = crate::rust_coverage::note_lines(&record, &config, notes);
            Ok((results, source, note_lines))
        })
        .await;

        match outcome {
            Ok(Ok((results, source, note_lines))) => {
                let mut report = render_run_checks_report(&results, &req_path);
                for line in note_lines {
                    report.push('\n');
                    report.push_str(&line);
                }
                format!("{}{report}", defaults_note_prefix(&source))
            }
            Ok(Err(e)) => format!("error running checks: {e}"),
            Err(e) => format!("run_checks task failed: {e}"),
        }
    }

    /// Resolves `path`'s nearest `.kibitzer/inspect.json` repo root if one exists, else falls
    /// back to the nearest `.git` root (or `path` itself) via `find_repo_root` — these
    /// architecture-query tools only need a directory to walk for source files, not a real
    /// config, so a missing `.kibitzer/inspect.json` is never fatal here. Still returns `Err`
    /// for a config file that exists but fails to parse. Shared by `list_architecture_symbols`/
    /// `get_architecture_node`/the call-graph traversal tools, which previously each inlined
    /// this same `find_config` dispatch.
    fn resolve_repo_root(path: &Path) -> Result<PathBuf, String> {
        match find_config(path) {
            Ok(Some((_, root))) => Ok(root),
            Ok(None) => Ok(find_repo_root(path)),
            Err(e) => Err(format!("error reading config: {e}")),
        }
    }

    /// Loads the cached `ArchModel` for `repo_root` via `spawn_blocking` (the build is
    /// synchronous/blocking — whole-repo walk, disk reads, tree-sitter parsing — so it must
    /// not run inline on the async call stack). Shared by `list_architecture_symbols`/
    /// `get_architecture_node`, which previously each inlined this same dispatch.
    async fn load_model_off_stack(
        &self,
        repo_root: PathBuf,
        include_private: bool,
    ) -> Result<Arc<ArchModel>, String> {
        let cache = Arc::clone(&self.model_cache);
        tokio::task::spawn_blocking(move || load_cached_model(&cache, &repo_root, include_private))
            .await
            .map_err(|e| format!("architecture model build task failed: {e}"))?
            .map_err(|e| format!("error building architecture model: {e}"))
    }

    #[tool(
        description = "Query the repo's architecture model for a paginated, filtered slice of \
                        symbols (by package/kind/name) — returns JSON \
                        ({total_matched, returned, next_cursor, possibly_pruned, symbols}), \
                        not prose. Use this for a scoped lookup ('what does package X export?') \
                        instead of the whole-repo architecture_assessment report."
    )]
    async fn list_architecture_symbols(
        &self,
        req: Parameters<ListArchitectureSymbolsRequest>,
    ) -> String {
        let req = req.0;
        let path = PathBuf::from(&req.path);
        let repo_root = match Self::resolve_repo_root(&path) {
            Ok(root) => root,
            Err(e) => return json_error(e),
        };

        if let Err(e) = parse_cursor(req.cursor.as_deref()) {
            return json_error(e);
        }
        self.arch_query(repo_root, ArchQuery::ListSymbols { req })
            .await
    }

    /// Shared prologue for the refactor tools: resolve the repo root and load the model.
    async fn refactor_model(&self, path: &str) -> Result<Arc<ArchModel>, String> {
        let repo_root = Self::resolve_repo_root(&PathBuf::from(path)).map_err(json_error)?;
        // Private symbols are needed: refactors move unexported code too.
        self.load_model_off_stack(repo_root, true)
            .await
            .map_err(json_error)
    }

    #[tool(
        description = "List mechanical refactoring operations (MoveFiles, ExtractPackage) \
                        available for a Go package — returns a JSON array, `[]` when none is \
                        supported. Read-only."
    )]
    async fn list_refactor_operations(
        &self,
        req: Parameters<ListRefactorOperationsRequest>,
    ) -> String {
        let req = req.0;
        let model = match self.refactor_model(&req.path).await {
            Ok(m) => m,
            Err(e) => return e,
        };
        let ops = crate::refactor::catalog::list_operations_for_package(&model, &req.package);
        serde_json::to_string(&ops)
            .unwrap_or_else(|e| json_error(format!("error serializing response: {e}")))
    }

    #[tool(
        description = "Simulate a refactoring operation and report feasibility as JSON \
                        ({feasible, blocking, warnings, touched_files, importers_affected}) — \
                        import cycles, internal/ violations and cgo block; build-tagged and \
                        generated files warn. Writes nothing."
    )]
    async fn simulate_refactor(&self, req: Parameters<RefactorOperationRequest>) -> String {
        let req = req.0;
        let model = match self.refactor_model(&req.path).await {
            Ok(m) => m,
            Err(e) => return e,
        };
        let report = crate::refactor::feasibility::check(&model, &req.operation);
        serde_json::to_string(&report)
            .unwrap_or_else(|e| json_error(format!("error serializing response: {e}")))
    }

    #[tool(
        description = "Plan a MoveFiles/ExtractPackage operation for Go: returns a JSON \
                        RefactorPlan (ordered edits, verification commands, content hashes of \
                        every touched file). Errors when the operation is infeasible. Writes \
                        nothing; pass the plan to apply_refactor to carry it out."
    )]
    async fn plan_refactor(&self, req: Parameters<RefactorOperationRequest>) -> String {
        let req = req.0;
        let model = match self.refactor_model(&req.path).await {
            Ok(m) => m,
            Err(e) => return e,
        };
        match crate::refactor::catalog::plan_move_files(&model, &req.operation) {
            Ok(plan) => serde_json::to_string(&plan)
                .unwrap_or_else(|e| json_error(format!("error serializing response: {e}"))),
            Err(e) => json_error(format!("{e:#}")),
        }
    }

    #[tool(
        description = "Apply a RefactorPlan from plan_refactor atomically: a stale plan (any \
                        touched file changed since planning) is rejected before any write; after \
                        the writes `go build ./...` and `go vet ./...` run and a failure rolls \
                        everything back, returning the command output as the error. Refuses when a touched \
                        file has uncommitted changes unless allow_dirty is true. Disabled only by \
                        \"allow_write_tools\": false in .kibitzer/inspect.json."
    )]
    async fn apply_refactor(&self, req: Parameters<ApplyRefactorRequest>) -> String {
        let req = req.0;
        let path = absolute_existing_prefix(Path::new(&req.path));
        let repo_root = find_repo_root(&path);
        if let Some(refusal) =
            Self::refuse_if_write_tools_disabled(&path, req.config.as_deref()).await
        {
            return refusal;
        }
        let applied = tokio::task::spawn_blocking(move || {
            crate::refactor::apply::apply_plan_with(
                &repo_root,
                &req.plan,
                &crate::refactor::apply::RealIo,
                req.allow_dirty,
            )
        })
        .await;
        match applied {
            Ok(Ok(result)) => serde_json::to_string(&result)
                .unwrap_or_else(|e| json_error(format!("error serializing response: {e}"))),
            Ok(Err(e)) => json_error(format!("{e:#}")),
            Err(e) => json_error(format!("apply task failed: {e}")),
        }
    }

    #[tool(
        description = "Resolve one architecture node by exact reference — a package path or a \
                        symbol id — and return it as JSON ({\"kind\": \"package\"|\"symbol\"|\"not_found\", ...}). \
                        Use this for a single follow-up lookup after list_architecture_symbols; \
                        for a whole-repo report use architecture_assessment instead."
    )]
    async fn get_architecture_node(&self, req: Parameters<GetArchitectureNodeRequest>) -> String {
        let req = req.0;
        let path = PathBuf::from(&req.path);
        let repo_root = match Self::resolve_repo_root(&path) {
            Ok(root) => root,
            Err(e) => return json_error(e),
        };

        self.arch_query(repo_root, ArchQuery::GetNode { req }).await
    }

    #[tool(
        description = "Backward call-graph traversal: who calls `node` (a SymbolNode id), up to \
                        `depth` hops — returns JSON ({node, depth, truncated, unresolved_count, edges}), not prose. \
                        An edge with resolved: false carries the call site's raw, unresolved \
                        callee text instead of a symbol id (best-effort static resolution — dynamic \
                        dispatch/DI/reflection can leave gaps). Each edge's `source` is `scip` (compiler-resolved, \
                        from a configured index) or `heuristic`; a nonzero unresolved_count means \
                        the answer may be incomplete. Use for impact analysis ('what \
                        breaks if I change this function') or dead-code checks (an exported symbol \
                        with zero callers)."
    )]
    async fn list_callers(&self, req: Parameters<CallTraversalRequest>) -> String {
        self.call_traversal(req.0, CallDirection::Callers).await
    }

    #[tool(
        description = "Forward call-graph traversal: what `node` (a SymbolNode id) calls, up to \
                        `depth` hops — returns JSON ({node, depth, truncated, unresolved_count, edges}), not prose. \
                        An edge with resolved: false carries the call site's raw, unresolved \
                        callee text instead of a symbol id (best-effort static resolution — dynamic \
                        dispatch/DI/reflection can leave gaps). Each edge's `source` is `scip` (compiler-resolved, \
                        from a configured index) or `heuristic`; a nonzero unresolved_count means \
                        the answer may be incomplete. Use for impact analysis ('what does \
                        this function actually reach') or security path verification."
    )]
    async fn list_callees(&self, req: Parameters<CallTraversalRequest>) -> String {
        self.call_traversal(req.0, CallDirection::Callees).await
    }

    #[tool(
        description = "Impact view: what does changing `node` (a SymbolNode id) or every symbol \
                        in `file` break? Reverse-walks call edges up to `depth` hops (default 3) \
                        and returns JSON ({status, depth_truncated, affected_symbol_count, \
                        affected_file_count, affected_test_count, edge_sources, unresolved_count, possible_unresolved_count, \
                        symbols, files, tests, more, tail, not_checked}). Each list is capped at \
                        `limit` (default 50) with a '+N more' `tail`. `status`: ok, partial \
                        (unresolved calls, the depth cap or parse failures — the lists are a \
                        lower bound, see not_checked), not_found, or unsupported (call edges \
                        cover Go/TS/JS; Rust only with an `architecture.scip` index). Works with \
                        no config file."
    )]
    async fn get_impact(&self, req: Parameters<ImpactRequest>) -> String {
        let req = req.0;
        if req.node.is_some() == req.file.is_some() {
            return json_error("provide exactly one of `node` or `file`".to_string());
        }
        let repo_root = match Self::resolve_repo_root(&PathBuf::from(&req.path)) {
            Ok(root) => root,
            Err(e) => return json_error(e),
        };
        self.arch_query(repo_root, ArchQuery::Impact { req }).await
    }

    #[tool(
        description = "Backward type-hierarchy traversal: what `node` (a Type/Interface \
                        SymbolNode id) extends or implements, up to `depth` hops (default 1, \
                        clamped to 10) — returns JSON \
                        ({node, depth, truncated, total_matched, returned, next_cursor, \
                        possibly_pruned, node_kind, hint, edges}), not prose. Each edge's `kind` \
                        is \"extends\"/\"implements\"/None when the source syntax and resolution \
                        both leave it ambiguous. `resolved: false` on an edge means its \
                        supertype/interface is external/vendored/stdlib and this model can't \
                        resolve it to a symbol id — not an error. Called on a node that exists but \
                        isn't a Type/Interface, this returns empty edges plus `node_kind`/`hint` \
                        instead of an error — call get_architecture_node first if unsure of a \
                        node's kind. Use for hierarchy-shaped refactoring checks: Extract \
                        Superclass, Collapse Hierarchy, Pull Up/Push Down Method/Field. Go \
                        caveat: only struct-embedding-expressed supertypes are detected — \
                        structural (method-set-only) interface satisfaction is NOT detected, so an \
                        empty result for a Go interface does not mean nothing implements it. \
                        Rust: `impl Trait for Type` and supertraits are detected; blanket impls \
                        and traits from other crates are not resolved."
    )]
    async fn list_supertypes(&self, req: Parameters<TypeHierarchyRequest>) -> String {
        self.type_hierarchy(req.0, TypeHierarchyDirection::Supertypes)
            .await
    }

    #[tool(
        description = "Forward type-hierarchy traversal: what extends or implements `node` (a \
                        Type/Interface SymbolNode id), up to `depth` hops (default 1, clamped to \
                        10) — returns JSON \
                        ({node, depth, truncated, total_matched, returned, next_cursor, \
                        possibly_pruned, node_kind, hint, edges}), not prose. Each edge's `kind` \
                        is \"extends\"/\"implements\"/None when the source syntax and resolution \
                        both leave it ambiguous. `resolved: false` on an edge means its \
                        subtype is external/vendored/stdlib and this model can't resolve it to a \
                        symbol id — not an error. Called on a node that exists but isn't a \
                        Type/Interface, this returns empty edges plus `node_kind`/`hint` instead \
                        of an error — call get_architecture_node first if unsure of a node's \
                        kind. Use for hierarchy-shaped refactoring checks: Extract Superclass, \
                        Collapse Hierarchy, Pull Up/Push Down Method/Field. Go caveat: only \
                        struct-embedding-expressed subtypes are detected — structural \
                        (method-set-only) interface satisfaction is NOT detected, so an empty \
                        result for a Go interface does not mean nothing implements it. Rust: \
                        `impl Trait for Type` and supertraits are detected; blanket impls and \
                        traits from other crates are not resolved."
    )]
    async fn list_subtypes(&self, req: Parameters<TypeHierarchyRequest>) -> String {
        self.type_hierarchy(req.0, TypeHierarchyDirection::Subtypes)
            .await
    }

    #[tool(
        description = "Extract Class refactoring candidates: for each type whose methods split \
                        into 2+ field-access-disjoint groups (a JDeodorant-style Jaccard/HAC \
                        clustering over ArchModel::field_accesses, ranked by an \
                        Entity-Placement-inspired score), returns the candidate method groups — \
                        JSON ({candidates: [{package, type_name, groups, \
                        entity_placement_score}]}), not prose. A closed set of graph-legal splits \
                        only — never invents a move the graph didn't already validate; naming the \
                        extracted class is left to the caller. Go-only (see \
                        ArchModel::field_accesses)."
    )]
    async fn list_refactor_candidates(
        &self,
        req: Parameters<ListRefactorCandidatesRequest>,
    ) -> String {
        let req = req.0;
        let path = PathBuf::from(&req.path);
        let repo_root = match Self::resolve_repo_root(&path) {
            Ok(root) => root,
            Err(e) => return json_error(e),
        };

        let model = match self
            .load_model_off_stack(repo_root, req.include_private)
            .await
        {
            Ok(m) => m,
            Err(e) => return json_error(e),
        };
        let scope: Vec<String> = req.scope.iter().cloned().collect();
        let filtered = model.filtered(&scope, ModelLevel::Code);

        // HAC clustering is CPU-bound (O(n^3) per type), so it must not run inline on the
        // async call stack — same reasoning as `load_model_off_stack`.
        let candidates: Vec<RefactorCandidateEntry> = match tokio::task::spawn_blocking(move || {
            crate::extract_class::extract_class_candidates(&filtered)
        })
        .await
        {
            Ok(candidates) => candidates
                .into_iter()
                .map(|c| RefactorCandidateEntry {
                    package: c.package,
                    type_name: c.type_name,
                    groups: c.groups,
                    entity_placement_score: c.entity_placement_score,
                })
                .collect(),
            Err(e) => return json_error(format!("extract class clustering task failed: {e}")),
        };
        let possibly_pruned = candidates.is_empty()
            && !req.include_private
            && !model.pruning.pruned_symbol_ids.is_empty();
        let response = ListRefactorCandidatesResponse {
            possibly_pruned,
            candidates,
        };
        serde_json::to_string(&response)
            .unwrap_or_else(|e| json_error(format!("error serializing response: {e}")))
    }

    #[tool(
        description = "Read-only what-if for splitting one Go package into several: given a \
                        partition of its files, returns JSON with import cycles the split would \
                        create (production vs test-only), identifiers that must be exported, \
                        callers to rewrite, hard blockers (init(), build tags, cgo, shared \
                        unexported state), before/after distinct-package reverse-dependency \
                        counts, and coverage diagnostics. Abstains with a reason instead of \
                        guessing. Advisory: shared-state detection is syntactic and may miss \
                        indirect sharing. Edits nothing."
    )]
    async fn split_sim(&self, req: Parameters<SplitSimRequest>) -> String {
        let req = req.0;
        // `path` is the Go module root itself (same contract as the CLI), deliberately not
        // walked up to the enclosing repo root like the other tools.
        let repo_root = PathBuf::from(&req.path);
        let model = match self.load_model_off_stack(repo_root, true).await {
            Ok(m) => m,
            Err(e) => return json_error(e),
        };
        let result = crate::split_sim::run(
            &model,
            &req.package,
            &req.partitions,
            &crate::split_sim::SplitSimOpts {
                max_ref_sites: effective_max_ref_sites(req.max_ref_sites),
            },
        );
        serde_json::to_string(&result)
            .unwrap_or_else(|e| json_error(format!("error serializing response: {e}")))
    }

    #[tool(
        description = "Rank mechanical refactors worth considering (currently split_package for \
                        packages in an import cycle) — read-only. JSON ({suggestions, abstained, \
                        truncated}); each suggestion carries evidence, feasibility from a \
                        what-if simulation, blockers, and the plan_split_refactor call. Abstains, with \
                        a reason, rather than recommending on thin evidence."
    )]
    async fn suggest_refactors(&self, req: Parameters<SuggestRefactorsRequest>) -> String {
        let req = req.0;
        let repo_root = match Self::resolve_repo_root(Path::new(&req.path)) {
            Ok(r) => r,
            Err(e) => return json_error(e),
        };
        let model = match self.load_model_off_stack(repo_root, true).await {
            Ok(m) => m,
            Err(e) => return json_error(e),
        };
        let (suggestions, abstained) = crate::refactor_split::suggest(&model, &req.scope);
        let (suggestions, t1) = crate::refactor_split::cap_list(suggestions);
        let (abstained, t2) = crate::refactor_split::cap_list(abstained);
        serde_json::json!({"suggestions": suggestions, "abstained": abstained, "truncated": t1 || t2})
            .to_string()
    }

    #[tool(
        description = "What-if for splitting a package into sub-packages — read-only, never \
                        writes. partition is [{name, symbols}]; unlisted symbols stay behind. \
                        JSON ({feasible, blocker, violations_resolved, violations_introduced, \
                        importers_affected, importer_list, importer_list_truncated})."
    )]
    async fn simulate_split(&self, req: Parameters<SimulateSplitRequest>) -> String {
        let req = req.0;
        let repo_root = match Self::resolve_repo_root(Path::new(&req.path)) {
            Ok(r) => r,
            Err(e) => return json_error(e),
        };
        let model = match self.load_model_off_stack(repo_root, true).await {
            Ok(m) => m,
            Err(e) => return json_error(e),
        };
        let result = crate::refactor_split::simulate_split(&model, &req.package, &req.partition);
        serde_json::to_string(&result).unwrap_or_else(|e| json_error(e.to_string()))
    }

    #[tool(
        description = "Plan a refactor without applying it. operation: \"split_package\" with \
                        args {package, partition:[{name, symbols}]} (Go: whole files move to sub-packages; Rust: top-level items move to child modules and are re-exported). \
                        Persists the plan under the worktree's git dir and returns plan_id, \
                        staleness_token (HEAD), edits (capped), importers_touched, \
                        exported_surface_changes, verification_steps and touched_paths."
    )]
    async fn plan_split_refactor(&self, req: Parameters<PlanRefactorRequest>) -> String {
        let req = req.0;
        if req.operation != "split_package" {
            return refactor_error_json(
                "unsupported",
                format!("unknown operation '{}'", req.operation),
            );
        }
        let args: SplitArgs = match serde_json::from_value(req.args) {
            Ok(a) => a,
            Err(e) => return refactor_error_json("bad_args", format!("invalid args: {e}")),
        };
        let repo_root = match Self::resolve_repo_root(Path::new(&req.path)) {
            Ok(r) => r,
            Err(e) => return json_error(e),
        };
        let model = match self.load_model_off_stack(repo_root.clone(), true).await {
            Ok(m) => m,
            Err(e) => return json_error(e),
        };
        let planned = tokio::task::spawn_blocking(move || {
            crate::refactor_split::plan_split(&model, &repo_root, &args.package, &args.partition)
        })
        .await;
        match planned {
            Ok(Ok(plan)) => crate::refactor_split::plan_response(&plan).to_string(),
            Ok(Err(e)) => refactor_error_json(e.code, e.message),
            Err(e) => json_error(format!("refactor task failed: {e}")),
        }
    }

    #[tool(
        description = "Apply a plan from plan_split_refactor atomically and run its verification \
                        (auto-rolls back if verification fails); changes are staged, not \
                        committed. Disabled only by \"allow_write_tools\": false in the \
                        repo's .kibitzer/inspect.json. Refuses unknown/stale plans, dirty trees and \
                        paths locked by another session's plan."
    )]
    async fn apply_split_refactor(&self, req: Parameters<PlanIdRequest>) -> String {
        self.write_tool(req.0, |repo, id| {
            crate::refactor_split::apply(repo, id)
                .map(|o| serde_json::to_value(o).unwrap_or_default())
        })
        .await
    }

    #[tool(
        description = "Re-run the verification steps of an applied plan without re-applying it. \
                        Disabled only by \"allow_write_tools\": false in .kibitzer/inspect.json."
    )]
    async fn verify_refactor(&self, req: Parameters<PlanIdRequest>) -> String {
        self.write_tool(req.0, |repo, id| {
            crate::refactor_split::verify(repo, id)
                .map(|v| serde_json::to_value(v).unwrap_or_default())
        })
        .await
    }

    #[tool(
        description = "Restore the pre-apply state of an applied plan's files while they are \
                        uncommitted and unmodified since apply. Disabled only by \
                        \"allow_write_tools\": false in .kibitzer/inspect.json."
    )]
    async fn revert_refactor(&self, req: Parameters<PlanIdRequest>) -> String {
        self.write_tool(req.0, |repo, id| {
            crate::refactor_split::revert(repo, id).map(|o| {
                serde_json::json!({
                    "reverted": true,
                    "files": o.files,
                    "cleanup_warning": o.cleanup_warning,
                })
            })
        })
        .await
    }
}

/// `path` made absolute with symlinks resolved, so the opt-out walk and the `.git` root search
/// start from the same real location: the longest existing prefix is canonicalized and any
/// not-yet-existing tail is re-appended. Falls back to the input if nothing resolves.
fn absolute_existing_prefix(path: &Path) -> PathBuf {
    let mut tail = Vec::new();
    let mut head = if path.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        path.to_path_buf()
    };
    loop {
        if let Ok(real) = std::fs::canonicalize(&head) {
            return tail.iter().rev().fold(real, |acc, c| acc.join(c));
        }
        match (head.file_name().map(|n| n.to_owned()), head.parent()) {
            (Some(name), Some(parent)) => {
                tail.push(name);
                head = if parent.as_os_str().is_empty() {
                    PathBuf::from(".")
                } else {
                    parent.to_path_buf()
                };
            }
            _ => return path.to_path_buf(),
        }
    }
}

fn refactor_error_json(code: &str, message: String) -> String {
    serde_json::json!({"error": message, "code": code}).to_string()
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct SuggestRefactorsRequest {
    /// Any path inside the repo.
    path: String,
    /// Package-path prefixes to restrict suggestions to; empty means the whole repo.
    #[serde(default)]
    scope: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct SimulateSplitRequest {
    /// Any path inside the repo.
    path: String,
    /// Package key as shown by list_architecture_symbols (e.g. a Go import path).
    package: String,
    partition: Vec<crate::refactor_split::PartitionGroup>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct PlanRefactorRequest {
    /// Any path inside the repo.
    path: String,
    /// Currently only "split_package".
    operation: String,
    /// Operation arguments; for split_package: {package, partition}.
    args: serde_json::Value,
}

#[derive(Deserialize)]
struct SplitArgs {
    package: String,
    partition: Vec<crate::refactor_split::PartitionGroup>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct PlanIdRequest {
    /// Any path inside the repo the plan was made for.
    path: String,
    plan_id: String,
    /// Optional explicit config file (as for `run_checks`). It can only turn the write tools
    /// off with `"allow_write_tools": false`; it never overrides a walk-found opt-out.
    #[serde(default)]
    config: Option<String>,
}

impl KibitzerServer {
    /// `Some(error json)` only when the nearest `.kibitzer/inspect.json` found walking up from
    /// the requested path (a sub-directory's, the repo's or an ancestor's) sets `allow_write_tools: false`, or the config can't be parsed. No config
    /// at all means writes are allowed.
    async fn refuse_if_write_tools_disabled(
        requested_path: &Path,
        explicit_config: Option<&str>,
    ) -> Option<String> {
        let start = requested_path.to_path_buf();
        let explicit = explicit_config.map(PathBuf::from);
        let enabled = tokio::task::spawn_blocking(move || {
            // An explicit config can only opt out; an unreadable one fails closed like the walk.
            let explicit_ok = explicit.as_deref().is_none_or(|p| {
                crate::config::read_config(p).is_ok_and(|c| c.allow_write_tools != Some(false))
            });
            explicit_ok
                && match find_config(&start) {
                    Ok(Some((c, _))) => c.allow_write_tools != Some(false),
                    Ok(None) => true,
                    Err(_) => false,
                }
        })
        .await
        .unwrap_or(false);
        (!enabled).then(|| {
            refactor_error_json(
                "write_tools_disabled",
                "write tools are disabled by \"allow_write_tools\": false in .kibitzer/inspect.json or the explicit config (or a config file failed to parse)".into(),
            )
        })
    }

    /// Shared gate for the write tools. The write root is the `.git` root of the requested
    /// path, never the directory a config was found in, so an ancestor's config cannot widen it.
    async fn write_tool<F>(&self, req: PlanIdRequest, f: F) -> String
    where
        F: FnOnce(&Path, &str) -> Result<serde_json::Value, crate::refactor_split::RefactorError>
            + Send
            + 'static,
    {
        let path = absolute_existing_prefix(Path::new(&req.path));
        let repo_root = find_repo_root(&path);
        if let Some(refusal) =
            Self::refuse_if_write_tools_disabled(&path, req.config.as_deref()).await
        {
            return refusal;
        }
        let id = req.plan_id;
        match tokio::task::spawn_blocking(move || f(&repo_root, &id)).await {
            Ok(Ok(v)) => v.to_string(),
            Ok(Err(e)) => refactor_error_json(e.code, e.message),
            Err(e) => json_error(format!("refactor task failed: {e}")),
        }
    }
}

impl KibitzerServer {
    /// Runs `query` on the daemon's resident model or the batch path, off the async stack.
    async fn arch_query(&self, repo_root: PathBuf, query: ArchQuery) -> String {
        let cache = Arc::clone(&self.model_cache);
        tokio::task::spawn_blocking(move || crate::arch_query::run(&cache, &repo_root, &query))
            .await
            .map_err(|e| format!("architecture model build task failed: {e}"))
            .and_then(|answer| answer)
            .unwrap_or_else(json_error)
    }

    /// Shared body for `list_callers`/`list_callees` — the two tools differ only in
    /// which direction they walk `ArchModel::call_edges`.
    async fn call_traversal(&self, req: CallTraversalRequest, direction: CallDirection) -> String {
        let repo_root = match Self::resolve_repo_root(&PathBuf::from(&req.path)) {
            Ok(root) => root,
            Err(e) => return json_error(e),
        };
        self.arch_query(repo_root, ArchQuery::Calls { req, direction })
            .await
    }

    /// Shared body for `list_supertypes`/`list_subtypes` — the two tools differ only in
    /// which direction they walk `ArchModel::type_edges`.
    async fn type_hierarchy(
        &self,
        req: TypeHierarchyRequest,
        direction: TypeHierarchyDirection,
    ) -> String {
        let repo_root = match Self::resolve_repo_root(&PathBuf::from(&req.path)) {
            Ok(root) => root,
            Err(e) => return json_error(e),
        };
        if let Err(e) = parse_cursor(req.cursor.as_deref()) {
            return json_error(e);
        }
        self.arch_query(repo_root, ArchQuery::Types { req, direction })
            .await
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for KibitzerServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            instructions: Some(
                "kibitzer: cross-language code/doc inspection. Use list_checks to discover \
                 configured checks, run_checks to inspect a single file, and \
                 architecture_assessment for a whole-repo structural + complexity review \
                 (all three return prose). For a scoped query into the repo's architecture \
                 model instead of a whole-repo report, use list_architecture_symbols (a \
                 paginated, filtered symbol slice), get_architecture_node (one package or \
                 symbol by exact reference), or list_callers/list_callees (function-level \
                 call-graph traversal, Go/TS/JS; Rust only with an `architecture.scip` index) — all four return JSON, not prose. Before changing a signature, call get_impact (by `node` or `file`) for the affected symbols, files and tests; it caps each list with a '+N more' tail and `status: partial` plus `not_checked` mean the answer is a lower bound. To check \
                 whether a proposed Go package split is feasible before editing anything, call \
                 split_sim. If a \
                 check fires on an edit that didn't actually introduce the problem it claims, \
                 call report_false_positive instead of just noting it in the transcript. To \
                 dismiss a finding you judged acceptable, add a `kibitzer:ignore <rule> -- \
                 <why>` comment above the flagged line."
                    .to_string(),
            ),
            ..Default::default()
        }
    }
}

/// Names of every tool the server exposes, for `kibitzer mcp list`.
pub fn tool_names() -> Vec<String> {
    let mut names: Vec<String> = KibitzerServer::tool_router()
        .list_all()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    names.sort();
    names
}

/// Rolls back an apply a previous process died in the middle of, for the repo at the working
/// directory. Best-effort: a server must still start when this fails, so errors are logged.
pub fn recover_orphaned_refactors() {
    let Ok(cwd) = std::env::current_dir() else {
        return;
    };
    let Ok(root) = KibitzerServer::resolve_repo_root(&cwd) else {
        return;
    };
    match crate::refactor::apply::recover(&root) {
        Ok(Some(id)) => eprintln!("kibitzer: rolled back interrupted refactor {id}"),
        Ok(None) => {}
        Err(e) => eprintln!("kibitzer: could not recover interrupted refactor: {e:#}"),
    }
}

pub async fn run_mcp_server() -> Result<()> {
    recover_orphaned_refactors();
    let server = KibitzerServer::new()
        .serve(rmcp::transport::stdio())
        .await?;
    server.waiting().await?;
    Ok(())
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::arch_model::TypeRelationKind;

    #[test]
    fn effective_max_ref_sites_defaults_and_caps() {
        assert_eq!(
            effective_max_ref_sites(None),
            crate::split_sim::DEFAULT_MAX_REF_SITES
        );
        assert_eq!(effective_max_ref_sites(Some(10)), 10);
        assert_eq!(effective_max_ref_sites(Some(1000)), 1000);
        assert_eq!(effective_max_ref_sites(Some(1001)), 1000);
        assert_eq!(effective_max_ref_sites(Some(usize::MAX)), 1000);
    }

    #[test]
    fn recommendation_for_covers_all_five_native_architecture_checkers() {
        assert!(recommendation_for("import-cycles").is_some());
        assert!(recommendation_for("layering").is_some());
        assert!(recommendation_for("component-deps").is_some());
        assert!(recommendation_for("content-rules").is_some());
        assert!(recommendation_for("naming-rules").is_some());
        // `coupling` deliberately has no canned recommendation — see this file's own
        // comment at `recommendation_for`'s definition and plan.md Story 6.2.1.
        assert!(recommendation_for("coupling").is_none());
    }

    // --- traverse_call_edges: direct BFS unit tests against hand-built CallEdge literals,
    // decoupled from file I/O/parsing/resolution so a BFS bug fails independently of a
    // resolution bug (the fixture-based list_callers/list_callees tests below still cover
    // the full extraction-through-traversal path end to end).

    fn edge(from: &str, to: &str, resolved: bool) -> CallEdge {
        CallEdge {
            from: from.to_string(),
            to: to.to_string(),
            resolved,
            file: PathBuf::new(),
            line: 1,
            source: EdgeSource::Heuristic,
            external: false,
        }
    }

    #[test]
    fn traverse_call_edges_callees_stops_at_depth_and_reports_truncated() {
        let edges = vec![edge("a", "b", true), edge("b", "c", true)];
        let (collected, truncated) = traverse_call_edges(&edges, "a", 1, CallDirection::Callees);
        assert_eq!(collected, vec![edge("a", "b", true)]);
        assert!(truncated, "b still calls c beyond depth 1");
    }

    #[test]
    fn traverse_call_edges_callees_at_exact_leaf_depth_reports_not_truncated() {
        let edges = vec![edge("a", "b", true), edge("b", "c", true)];
        let (collected, truncated) = traverse_call_edges(&edges, "a", 2, CallDirection::Callees);
        assert_eq!(collected, vec![edge("a", "b", true), edge("b", "c", true)]);
        assert!(!truncated, "c has no further callees");
    }

    #[test]
    fn traverse_call_edges_callers_walks_the_reverse_direction() {
        let edges = vec![edge("a", "b", true), edge("b", "c", true)];
        let (collected, _) = traverse_call_edges(&edges, "c", 2, CallDirection::Callers);
        assert_eq!(collected, vec![edge("b", "c", true), edge("a", "b", true)]);
    }

    #[test]
    fn traverse_call_edges_self_loop_terminates_via_visited_set_not_depth() {
        let edges = vec![edge("a", "a", true)];
        let (collected, _) = traverse_call_edges(&edges, "a", 5, CallDirection::Callees);
        assert_eq!(
            collected,
            vec![edge("a", "a", true)],
            "the self-edge is collected once, not once per remaining hop"
        );
    }

    // --- traverse_type_edges: direct BFS unit tests against hand-built TypeRelationEdge
    // literals, mirroring the traverse_call_edges tests above (same proven algorithm,
    // retyped).

    fn type_edge(from: &str, to: &str, kind: TypeRelationKind) -> TypeRelationEdge {
        TypeRelationEdge {
            from: from.to_string(),
            to: to.to_string(),
            kind: Some(kind),
            resolved: true,
            file: PathBuf::new(),
            line: 1,
        }
    }

    #[test]
    fn traverse_type_edges_direct_only_at_depth_one_reports_truncated() {
        let edges = vec![
            type_edge("pkg::Dog", "pkg::Animal", TypeRelationKind::Extends),
            type_edge("pkg::Animal", "pkg::LivingThing", TypeRelationKind::Extends),
        ];
        let (collected, truncated) =
            traverse_type_edges(&edges, "pkg::Dog", 1, TypeHierarchyDirection::Supertypes);
        assert_eq!(collected, vec![edges[0].clone()]);
        assert!(truncated, "Animal still extends LivingThing beyond depth 1");
    }

    #[test]
    fn traverse_type_edges_full_chain_at_depth_two_not_truncated() {
        let edges = vec![
            type_edge("pkg::Dog", "pkg::Animal", TypeRelationKind::Extends),
            type_edge("pkg::Animal", "pkg::LivingThing", TypeRelationKind::Extends),
        ];
        let (collected, truncated) =
            traverse_type_edges(&edges, "pkg::Dog", 2, TypeHierarchyDirection::Supertypes);
        assert_eq!(collected, edges);
        assert!(!truncated, "LivingThing has no further supertypes");
    }

    #[test]
    fn traverse_type_edges_diamond_terminates_via_visited_set() {
        // D extends both B and C, which both extend A — a diamond. If the BFS didn't
        // dedupe the frontier via the visited set, expanding A's (nonexistent) further
        // supertypes from two separate paths could loop; asserting this returns at all,
        // with exactly the 4 declared edges, is the "doesn't hang" proof.
        let edges = vec![
            type_edge("B", "A", TypeRelationKind::Extends),
            type_edge("C", "A", TypeRelationKind::Extends),
            type_edge("D", "B", TypeRelationKind::Extends),
            type_edge("D", "C", TypeRelationKind::Extends),
        ];
        let (collected, _truncated) =
            traverse_type_edges(&edges, "D", 5, TypeHierarchyDirection::Supertypes);
        assert_eq!(collected.len(), 4, "got: {collected:?}");
        let targets: Vec<&str> = collected.iter().map(|e| e.to.as_str()).collect();
        assert!(
            targets.iter().filter(|t| **t == "A").count() == 2,
            "A reached once via B and once via C, not deduplicated away: {targets:?}"
        );
    }

    fn tmp_dir(name: &str) -> crate::test_dir::TestDir {
        crate::test_dir::TestDir::new(&format!("kibitzer-mcp-test-{name}-"))
    }

    /// Builds a two-package Go fixture with a real import cycle and a declared-layers
    /// violation (`domain` importing back into `handlers`), git-initialized so the
    /// pre-existing-violation baseline machinery in `run_architecture_check` has a HEAD
    /// to diff against.
    fn write_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join("handlers")).unwrap();
        std::fs::create_dir_all(dir.join("domain")).unwrap();
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();
        std::fs::write(
            dir.join("handlers/handlers.go"),
            "package handlers\n\nimport \"fixture/domain\"\n\nfunc Do() { domain.Do() }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("domain/domain.go"),
            "package domain\n\nimport \"fixture/handlers\"\n\nfunc Do() { handlers.Do() }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{
  "architecture": { "layers": ["handlers", "domain"] },
  "checks": [
    { "name": "import-cycles", "architecture_checker": "import-cycles", "severity": "advisory" },
    { "name": "layering", "architecture_checker": "layering", "severity": "advisory" },
    { "name": "component-deps", "architecture_checker": "component-deps", "severity": "advisory" }
  ]
}"#,
        )
        .unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["add", "-A"],
            vec![
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-q",
                "-m",
                "init",
            ],
        ] {
            let status = Command::new("git")
                .args(&args)
                .current_dir(dir)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        }
    }

    #[tokio::test]
    async fn architecture_assessment_reports_cycle_and_layering_findings() {
        let dir = tmp_dir("cycle-and-layering");
        write_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .architecture_assessment(Parameters(ArchitectureAssessmentRequest {
                config: None,
                path: dir.display().to_string(),
                scope: None,
                include_diagram: true,
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        assert!(
            output.contains("import cycle"),
            "expected an import-cycle finding, got:\n{output}"
        );
        assert!(
            output.contains("layering violation"),
            "expected a layering finding, got:\n{output}"
        );
        assert!(output.contains("## Recommendations"));
        assert!(output.contains("## Dependency graph"));
        // Story 6.1.2: per-category count breakdown line, immediately under the
        // aggregate count line. `component-deps` is included in this fixture
        // deliberately — design/ux.md flagged plan.md's own illustrative breakdown
        // example as omitting it; `write_fixture`'s `layers` config desugars into an
        // equivalent `component-deps` violation on the same `domain` -> `handlers`
        // edge `layering` also flags (documented overlap, plan.md Pattern Decisions
        // "Post-merge overlap between layering and component-deps").
        assert!(
            output.contains(
                "architecture assessment: 3 finding(s) across 4 file(s)\n  import-cycle: 1, layering: 1, component-deps: 1\n"
            ),
            "expected count line immediately followed by the category breakdown, got:\n{output}"
        );
    }

    /// Story 6.1.1/6.1.2 (UX Criterion 3, `validation.md`): a fixture producing at
    /// least one finding in every one of the 7 categories — `import-cycle`, `layering`,
    /// `coupling`, `component-deps`, `content`, `naming`, and the checker-independent
    /// `component` zero-match-advisory tag — so the breakdown line and the
    /// mandatory-bracket-prefix guarantee are proven across the full category set, not
    /// just the two or three any single earlier fixture happened to exercise.
    fn write_every_category_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join("cyclea")).unwrap();
        std::fs::create_dir_all(dir.join("cycleb")).unwrap();
        std::fs::create_dir_all(dir.join("l1")).unwrap();
        std::fs::create_dir_all(dir.join("l2")).unwrap();
        std::fs::create_dir_all(dir.join("hub")).unwrap();
        std::fs::create_dir_all(dir.join("svcs")).unwrap();
        std::fs::create_dir_all(dir.join("ext")).unwrap();
        std::fs::create_dir_all(dir.join("contentcomp")).unwrap();
        std::fs::create_dir_all(dir.join("namingcomp")).unwrap();
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();

        // `import-cycle`: cyclea <-> cycleb.
        std::fs::write(
            dir.join("cyclea/cyclea.go"),
            "package cyclea\n\nimport \"fixture/cycleb\"\n\nfunc A() { cycleb.B() }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("cycleb/cycleb.go"),
            "package cycleb\n\nimport \"fixture/cyclea\"\n\nfunc B() { cyclea.A() }\n",
        )
        .unwrap();

        // `layering`: layers = ["l1", "l2"], l2 (lower) importing l1 (higher) reverses
        // the declared order. Also produces a duplicate `component-deps` finding via
        // `layers`' desugar into `effective_dependency_rules()` (documented overlap,
        // same as `write_fixture` above) — harmless here since this test only asserts
        // per-category presence, not exact counts.
        std::fs::write(dir.join("l1/l1.go"), "package l1\n\nfunc F() {}\n").unwrap();
        std::fs::write(
            dir.join("l2/l2.go"),
            "package l2\n\nimport \"fixture/l1\"\n\nfunc G() { l1.F() }\n",
        )
        .unwrap();

        // `coupling`: hub fans out to 11 distinct packages, over
        // `architecture_checks::MAX_FAN_OUT` (10, private to that module).
        const FAN_OUT: usize = 11;
        let mut hub_imports = String::new();
        let mut hub_calls = String::new();
        for n in 0..FAN_OUT {
            let dep_dir = dir.join(format!("dep{n}"));
            std::fs::create_dir_all(&dep_dir).unwrap();
            std::fs::write(
                dep_dir.join(format!("dep{n}.go")),
                format!("package dep{n}\n\nfunc F() {{}}\n"),
            )
            .unwrap();
            hub_imports.push_str(&format!("\t\"fixture/dep{n}\"\n"));
            hub_calls.push_str(&format!("\tdep{n}.F()\n"));
        }
        std::fs::write(
            dir.join("hub/hub.go"),
            format!("package hub\n\nimport (\n{hub_imports})\n\nfunc Use() {{\n{hub_calls}}}\n"),
        )
        .unwrap();

        // `component-deps`: svcs -> ext, only "svcs" is on svcs's allow-list.
        std::fs::write(
            dir.join("svcs/svcs.go"),
            "package svcs\n\nimport \"fixture/ext\"\n\nfunc Use() { ext.Do() }\n",
        )
        .unwrap();
        std::fs::write(dir.join("ext/ext.go"), "package ext\n\nfunc Do() {}\n").unwrap();

        // `content`: contentcomp only allows "struct", but declares a function.
        std::fs::write(
            dir.join("contentcomp/contentcomp.go"),
            "package contentcomp\n\nfunc NotAllowed() {}\n",
        )
        .unwrap();

        // `naming`: namingcomp requires struct names matching "^Good.*$", declares "Bad".
        std::fs::write(
            dir.join("namingcomp/namingcomp.go"),
            "package namingcomp\n\ntype Bad struct{}\n",
        )
        .unwrap();

        // `component`: "ghost" is declared but its glob matches no import-graph node and
        // no declaration, so `component-deps`/`content-rules`/`naming-rules` each emit
        // the shared zero-match-component advisory (Story 1.1.3) for it independently.
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{
  "architecture": {
    "layers": ["l1", "l2"],
    "components": [
      {"name": "svcs", "paths": ["**/svcs", "**/svcs/**"]},
      {"name": "ext", "paths": ["**/ext", "**/ext/**"]},
      {"name": "contentcomp", "paths": ["**/contentcomp", "**/contentcomp/**"]},
      {"name": "namingcomp", "paths": ["**/namingcomp", "**/namingcomp/**"]},
      {"name": "ghost", "paths": ["**/ghost", "**/ghost/**"]}
    ],
    "dependency_rules": [
      {"component": "svcs", "may_depend_on": ["svcs"]}
    ],
    "content_rules": [
      {"component": "contentcomp", "allowed_kinds": ["struct"]}
    ],
    "naming_rules": [
      {"component": "namingcomp", "kind": "struct", "pattern": "^Good.*$"}
    ]
  },
  "checks": [
    { "name": "import-cycles", "architecture_checker": "import-cycles", "severity": "advisory" },
    { "name": "layering", "architecture_checker": "layering", "severity": "advisory" },
    { "name": "coupling", "architecture_checker": "coupling", "severity": "advisory" },
    { "name": "component-deps", "architecture_checker": "component-deps", "severity": "advisory" },
    { "name": "content-rules", "architecture_checker": "content-rules", "severity": "advisory" },
    { "name": "naming-rules", "architecture_checker": "naming-rules", "severity": "advisory" }
  ]
}"#,
        )
        .unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["add", "-A"],
            vec![
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=test",
                "commit",
                "-q",
                "-m",
                "init",
            ],
        ] {
            let status = Command::new("git")
                .args(&args)
                .current_dir(dir)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        }
    }

    #[tokio::test]
    async fn architecture_assessment_every_category_finding_has_bracket_prefix() {
        let dir = tmp_dir("every-category");
        write_every_category_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .architecture_assessment(Parameters(ArchitectureAssessmentRequest {
                config: None,
                path: dir.display().to_string(),
                scope: None,
                include_diagram: false,
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        // Every one of the 7 categories fired at least once...
        for category in FINDING_CATEGORIES {
            assert!(
                output.contains(&format!("[{category}]")),
                "expected a [{category}] finding, got:\n{output}"
            );
        }
        // ...and the breakdown line lists all 7 in declaration order, immediately under
        // the aggregate count line.
        let breakdown_line = output
            .lines()
            .nth(1)
            .expect("output has a second line (the breakdown)");
        let expected_order: Vec<&str> = FINDING_CATEGORIES
            .iter()
            .filter(|cat| breakdown_line.contains(&format!("{cat}: ")))
            .copied()
            .collect();
        assert_eq!(
            expected_order,
            FINDING_CATEGORIES.to_vec(),
            "expected every category present in declaration order, got:\n{breakdown_line}"
        );

        // Every finding line (starts with `[blocking]`/`[advisory]`) carries a second,
        // category bracket somewhere in the line — the mandatory prefix Story 6.1.1
        // guarantees uniformly across all 7 categories.
        let finding_lines: Vec<&str> = output
            .lines()
            .skip(2) // count line + breakdown line
            .take_while(|l| l.starts_with('['))
            .collect();
        assert!(
            !finding_lines.is_empty(),
            "expected finding lines, got:\n{output}"
        );
        for line in finding_lines {
            assert!(
                FINDING_CATEGORIES
                    .iter()
                    .any(|cat| line.contains(&format!("[{cat}]"))),
                "finding line missing a recognized [category] tag: {line}"
            );
        }
    }

    /// Task 2.2.2b: `content-rules`-configured fixture — a `domain` component whose
    /// `ContentRule` only allows `struct`, and a `Validate` function declared inside it,
    /// so `architecture_assessment` surfaces a real `[content]` finding end to end
    /// (config parse -> `run_architecture_check`'s Declaration dispatch ->
    /// `ContentChecker` -> MCP tool output).
    fn write_content_rules_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join("domain")).unwrap();
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();
        std::fs::write(
            dir.join("domain/domain.go"),
            "package domain\n\ntype Order struct {\n\tID string\n}\n\n\
             func Validate(o Order) error { return nil }\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{
  "architecture": {
    "components": [{"name": "domain", "paths": ["**/domain", "**/domain/**"]}],
    "content_rules": [{"component": "domain", "allowed_kinds": ["struct"]}]
  },
  "checks": [
    { "name": "content-rules", "architecture_checker": "content-rules", "severity": "advisory" }
  ]
}"#,
        )
        .unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["add", "-A"],
            vec![
                "-c",
                "user.email=test@example.com",
                "-c",
                "user.name=test",
                "commit",
                "-q",
                "-m",
                "init",
            ],
        ] {
            let status = Command::new("git")
                .args(&args)
                .current_dir(dir)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        }
    }

    #[tokio::test]
    async fn architecture_assessment_reports_content_rules_findings() {
        let dir = tmp_dir("content-rules");
        write_content_rules_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .architecture_assessment(Parameters(ArchitectureAssessmentRequest {
                config: None,
                path: dir.display().to_string(),
                scope: None,
                include_diagram: false,
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        assert!(
            output.contains("[content]"),
            "expected a content-rules finding, got:\n{output}"
        );
    }

    #[tokio::test]
    async fn architecture_assessment_should_IncludeSyntaxRulesRust_When_RepoHasRustFile() {
        let dir = tmp_dir("syntax-rules-rust");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/lib.rs"),
            "fn f() {\n    g(86400);\n    g(86400);\n    g(86400);\n}\n",
        )
        .unwrap();

        let server = KibitzerServer::new();
        let output = server
            .architecture_assessment(Parameters(ArchitectureAssessmentRequest {
                config: None,
                path: dir.display().to_string(),
                scope: None,
                include_diagram: false,
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        assert!(
            output.contains("replace-magic-literal"),
            "expected a syntax-rules-rust finding, got:\n{output}"
        );
    }

    #[tokio::test]
    async fn architecture_assessment_should_CapFindingsPerCheck_When_CheckExceedsLimit() {
        let dir = tmp_dir("cap-per-check");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let distinct = MAX_FINDINGS_PER_CHECK + 7;
        let mut src = String::from("fn f() {\n");
        for i in 0..distinct {
            for _ in 0..3 {
                src.push_str(&format!("    g({});\n", 7000 + i));
            }
        }
        src.push_str("}\n");
        std::fs::write(dir.join("src/lib.rs"), src).unwrap();

        let server = KibitzerServer::new();
        let output = server
            .architecture_assessment(Parameters(ArchitectureAssessmentRequest {
                config: None,
                path: dir.display().to_string(),
                scope: None,
                include_diagram: false,
            }))
            .await;
        std::fs::remove_dir_all(&dir).ok();

        let shown = output.lines().filter(|l| l.contains("lib.rs:")).count();
        assert_eq!(shown, MAX_FINDINGS_PER_CHECK, "{output}");
        let more_line = output
            .lines()
            .find(|l| l.contains("more finding(s) not shown"))
            .unwrap_or_else(|| panic!("no '+M more' line:\n{output}"));
        let hidden: usize = more_line
            .split('+')
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .and_then(|n| n.parse().ok())
            .expect("hidden count");
        assert!(hidden >= distinct - MAX_FINDINGS_PER_CHECK, "{more_line}");
        assert!(
            output.contains(&format!("{} finding(s)", shown + hidden)),
            "header must keep the full count:\n{output}"
        );
    }

    #[tokio::test]
    async fn architecture_assessment_reports_no_findings_for_clean_repo() {
        let dir = tmp_dir("clean-repo");
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{"checks": [{"name": "import-cycles", "architecture_checker": "import-cycles", "severity": "advisory"}]}"#,
        )
        .unwrap();

        let server = KibitzerServer::new();
        let output = server
            .architecture_assessment(Parameters(ArchitectureAssessmentRequest {
                config: None,
                path: dir.display().to_string(),
                scope: None,
                include_diagram: true,
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        assert!(output.contains("no findings"), "got:\n{output}");
    }

    fn write_zero_match_only_component_deps_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join("pkg")).unwrap();
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();
        // No imports at all: `ComponentDependencyChecker` has no edges to flag as a real
        // violation. The only finding is the zero-match advisory for "ghost", whose glob
        // matches no import-graph node.
        std::fs::write(dir.join("pkg/pkg.go"), "package pkg\n\nfunc F() {}\n").unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{
  "architecture": {
    "components": [{"name": "ghost", "paths": ["**/ghost", "**/ghost/**"]}]
  },
  "checks": [
    { "name": "component-deps", "architecture_checker": "component-deps", "severity": "blocking" }
  ]
}"#,
        )
        .unwrap();
    }

    #[tokio::test]
    async fn architecture_assessment_renders_zero_match_advisory_as_advisory_under_a_blocking_check()
     {
        let dir = tmp_dir("zero-match-under-blocking");
        write_zero_match_only_component_deps_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .architecture_assessment(Parameters(ArchitectureAssessmentRequest {
                config: None,
                path: dir.display().to_string(),
                scope: None,
                include_diagram: false,
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        // The real rendered output line: `[advisory]`, never `[blocking]`, despite the
        // enclosing `component-deps` check being configured `"severity": "blocking"`.
        let finding_line = output
            .lines()
            .find(|l| l.contains("[component]"))
            .unwrap_or_else(|| panic!("expected a [component] zero-match finding, got:\n{output}"));
        assert!(
            finding_line.starts_with("[advisory]"),
            "zero-match advisory rendered with the wrong level, expected `[advisory] ...`, got: {finding_line}"
        );
        assert!(
            !finding_line.contains("[blocking]"),
            "zero-match advisory must never render [blocking]: {finding_line}"
        );
        // No hard failure anywhere in the assessment output: with only a zero-match
        // advisory and no real component-deps violation, nothing in the rendered output
        // is tagged [blocking] at all.
        assert!(
            !output.contains("[blocking]"),
            "expected no [blocking] finding anywhere in output, got:\n{output}"
        );
        assert!(
            output.contains("architecture assessment: 1 finding(s)"),
            "got:\n{output}"
        );
    }

    /// Regression guard alongside the test above: a check configured `"severity":
    /// "blocking"` against a fixture with a REAL violation (not a zero-match advisory)
    /// must still render `[blocking]` — `severity_override` only ever narrows a finding
    /// toward `Advisory`, it never suppresses a genuine violation's severity.
    #[tokio::test]
    async fn architecture_assessment_still_renders_a_real_blocking_violation_as_blocking() {
        let dir = tmp_dir("real-violation-stays-blocking");
        std::fs::create_dir_all(dir.join("svcs")).unwrap();
        std::fs::create_dir_all(dir.join("ext")).unwrap();
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();
        std::fs::write(
            dir.join("svcs/svcs.go"),
            "package svcs\n\nimport \"fixture/ext\"\n\nfunc Use() { ext.Do() }\n",
        )
        .unwrap();
        std::fs::write(dir.join("ext/ext.go"), "package ext\n\nfunc Do() {}\n").unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{
  "architecture": {
    "components": [
      {"name": "svcs", "paths": ["**/svcs", "**/svcs/**"]},
      {"name": "ext", "paths": ["**/ext", "**/ext/**"]}
    ],
    "dependency_rules": [{"component": "svcs", "may_depend_on": []}]
  },
  "checks": [
    { "name": "component-deps", "architecture_checker": "component-deps", "severity": "blocking" }
  ]
}"#,
        )
        .unwrap();
        // Deliberately NOT a git repo, same reasoning as the fixture above — keeps
        // `check_native_against_git_head_repo` a clean `None` so `result.severity` isn't
        // touched by the unrelated "predates your edits" baseline logic, isolating what
        // this test actually asserts.

        let server = KibitzerServer::new();
        let output = server
            .architecture_assessment(Parameters(ArchitectureAssessmentRequest {
                config: None,
                path: dir.display().to_string(),
                scope: None,
                include_diagram: false,
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let finding_line = output
            .lines()
            .find(|l| l.contains("[component-deps]"))
            .unwrap_or_else(|| {
                panic!("expected a [component-deps] violation finding, got:\n{output}")
            });
        assert!(
            finding_line.starts_with("[blocking]"),
            "real violation must still render [blocking], got: {finding_line}"
        );
    }

    // --- Epic 3.1: list_architecture_symbols / get_architecture_node ---

    /// Builds a Go repo (module "fixture") with four packages exercising the ACs below:
    /// `widgets` (3 exported funcs), `many` (5 exported funcs, for pagination),
    /// `hidden` (2 unexported-only funcs, for the `possibly_pruned` case), and `shapes`
    /// (two types `A`/`B` each with a same-named `Close` method, for the
    /// owner-qualified-id collision case).
    fn write_arch_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join(".kibitzer/inspect.json"), "{}").unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();

        std::fs::create_dir_all(dir.join("widgets")).unwrap();
        std::fs::write(
            dir.join("widgets/w.go"),
            "package widgets\n\nfunc A() {}\nfunc B() {}\nfunc C() {}\n",
        )
        .unwrap();

        std::fs::create_dir_all(dir.join("many")).unwrap();
        std::fs::write(
            dir.join("many/m.go"),
            "package many\n\nfunc F1() {}\nfunc F2() {}\nfunc F3() {}\nfunc F4() {}\nfunc F5() {}\n",
        )
        .unwrap();

        std::fs::create_dir_all(dir.join("hidden")).unwrap();
        std::fs::write(
            dir.join("hidden/h.go"),
            "package hidden\n\nfunc a() {}\nfunc b() {}\n",
        )
        .unwrap();

        std::fs::create_dir_all(dir.join("shapes")).unwrap();
        std::fs::write(
            dir.join("shapes/s.go"),
            "package shapes\n\ntype A struct{}\n\nfunc (a A) Close() {}\n\ntype B struct{}\n\nfunc (b B) Close() {}\n",
        )
        .unwrap();
    }

    /// `Entry` calls `Middle`, which calls `Leaf` — a 2-hop chain for depth-clamping
    /// tests — plus `Recursive` calling itself (to exercise the visited-set) and an
    /// `Unresolvable` call to an ambiguous same-named function in two other packages.
    fn write_call_graph_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join(".kibitzer/inspect.json"), "{}").unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();

        std::fs::create_dir_all(dir.join("chain")).unwrap();
        std::fs::write(
            dir.join("chain/c.go"),
            "package chain\n\nfunc Leaf() {}\n\nfunc Middle() {\n\tLeaf()\n}\n\nfunc Entry() {\n\tMiddle()\n}\n\nfunc Recursive() {\n\tRecursive()\n}\n\nfunc Unresolvable() {\n\tAmbiguous()\n}\n",
        )
        .unwrap();

        std::fs::create_dir_all(dir.join("one")).unwrap();
        std::fs::write(dir.join("one/o.go"), "package one\n\nfunc Ambiguous() {}\n").unwrap();

        std::fs::create_dir_all(dir.join("two")).unwrap();
        std::fs::write(dir.join("two/t.go"), "package two\n\nfunc Ambiguous() {}\n").unwrap();
    }

    fn call_req(dir: &std::path::Path, node: &str, depth: usize) -> CallTraversalRequest {
        CallTraversalRequest {
            path: dir.display().to_string(),
            node: node.to_string(),
            depth,
        }
    }

    #[tokio::test]
    async fn list_callees_follows_one_hop_by_default() {
        let dir = tmp_dir("callees-one-hop");
        write_call_graph_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_callees(Parameters(call_req(&dir, "fixture/chain::Entry", 1)))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        let edges = json["edges"].as_array().expect("edges array");
        assert_eq!(edges.len(), 1, "got: {json}");
        assert_eq!(edges[0]["from"], "fixture/chain::Entry", "got: {json}");
        assert_eq!(edges[0]["to"], "fixture/chain::Middle", "got: {json}");
        assert_eq!(edges[0]["resolved"], true, "got: {json}");
        assert_eq!(edges[0]["source"], "heuristic", "got: {json}");
        assert_eq!(json["unresolved_count"], 0, "got: {json}");
        assert_eq!(
            json["truncated"], true,
            "Middle still calls Leaf beyond depth 1: {json}"
        );
    }

    #[tokio::test]
    async fn list_callees_depth_two_reaches_the_leaf_and_reports_not_truncated() {
        let dir = tmp_dir("callees-two-hops");
        write_call_graph_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_callees(Parameters(call_req(&dir, "fixture/chain::Entry", 2)))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        let targets: Vec<&str> = json["edges"]
            .as_array()
            .expect("edges array")
            .iter()
            .map(|e| e["to"].as_str().unwrap())
            .collect();
        assert_eq!(
            targets,
            vec!["fixture/chain::Middle", "fixture/chain::Leaf"],
            "got: {json}"
        );
        assert_eq!(
            json["truncated"], false,
            "Leaf has no further callees: {json}"
        );
    }

    #[tokio::test]
    async fn list_callers_walks_backward_from_the_leaf() {
        let dir = tmp_dir("callers-backward");
        write_call_graph_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_callers(Parameters(call_req(&dir, "fixture/chain::Leaf", 2)))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        let callers: Vec<&str> = json["edges"]
            .as_array()
            .expect("edges array")
            .iter()
            .map(|e| e["from"].as_str().unwrap())
            .collect();
        assert_eq!(
            callers,
            vec!["fixture/chain::Middle", "fixture/chain::Entry"],
            "got: {json}"
        );
    }

    #[tokio::test]
    async fn list_callees_on_a_recursive_function_terminates_via_the_visited_set() {
        let dir = tmp_dir("callees-recursive");
        write_call_graph_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_callees(Parameters(call_req(&dir, "fixture/chain::Recursive", 5)))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        // The self-edge is collected exactly once, not once per would-be hop — proves the
        // visited set stopped the walk instead of looping until `depth` ran out.
        let edges = json["edges"].as_array().expect("edges array");
        assert_eq!(edges.len(), 1, "got: {json}");
        assert_eq!(edges[0]["from"], "fixture/chain::Recursive", "got: {json}");
        assert_eq!(edges[0]["to"], "fixture/chain::Recursive", "got: {json}");
    }

    #[tokio::test]
    async fn list_callers_on_a_recursive_function_terminates_via_the_visited_set() {
        // Mirrors the callees case above for the Callers direction specifically — a
        // near/far mixup in `CallDirection::endpoints` for `Callers` wouldn't be caught by
        // a Callees-only test.
        let dir = tmp_dir("callers-recursive");
        write_call_graph_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_callers(Parameters(call_req(&dir, "fixture/chain::Recursive", 5)))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        let edges = json["edges"].as_array().expect("edges array");
        assert_eq!(edges.len(), 1, "got: {json}");
        assert_eq!(edges[0]["from"], "fixture/chain::Recursive", "got: {json}");
        assert_eq!(edges[0]["to"], "fixture/chain::Recursive", "got: {json}");
    }

    #[tokio::test]
    async fn list_callees_reports_an_ambiguous_target_as_unresolved_with_raw_text() {
        let dir = tmp_dir("callees-unresolved");
        write_call_graph_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_callees(Parameters(call_req(&dir, "fixture/chain::Unresolvable", 1)))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        let edges = json["edges"].as_array().expect("edges array");
        assert_eq!(edges.len(), 1, "got: {json}");
        assert_eq!(edges[0]["resolved"], false, "got: {json}");
        assert_eq!(edges[0]["to"], "Ambiguous", "got: {json}");
    }

    #[test]
    fn count_unresolved_counts_listed_callees_and_possible_hidden_callers() {
        let edge = |from: &str, to: &str, resolved, source| CallEdge {
            from: from.into(),
            to: to.into(),
            resolved,
            file: PathBuf::from("a.go"),
            line: 1,
            source,
            external: false,
        };
        let all = vec![
            edge("p::A", "p::Leaf", true, EdgeSource::Scip),
            edge("p::B", "x.Leaf", false, EdgeSource::Heuristic),
            edge("p::C", "x.Other", false, EdgeSource::Heuristic),
        ];
        let callers = count_unresolved(&all, &all[..1], "p::Leaf", CallDirection::Callers);
        assert_eq!(callers, 1);
        let callees = count_unresolved(&all, &all[1..], "p::B", CallDirection::Callees);
        assert_eq!(callees, 2);
        let entry = serde_json::to_value(CallEdgeEntry::from(all[0].clone())).unwrap();
        assert_eq!(entry["source"], "scip");
    }

    // --- get_impact ---

    fn impact_req(dir: &std::path::Path, node: Option<&str>, file: Option<&str>) -> ImpactRequest {
        ImpactRequest {
            path: dir.display().to_string(),
            node: node.map(String::from),
            file: file.map(String::from),
            depth: 3,
            limit: 50,
            include_private: true,
        }
    }

    async fn impact_json(server: &KibitzerServer, req: ImpactRequest) -> serde_json::Value {
        let output = server.get_impact(Parameters(req)).await;
        serde_json::from_str(&output).unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"))
    }

    fn write_impact_fixture(dir: &std::path::Path) {
        write_call_graph_fixture(dir);
        std::fs::write(
            dir.join("chain/c_test.go"),
            "package chain\n\nimport \"testing\"\n\nfunc TestLeaf(t *testing.T) {\n\tLeaf()\n}\n",
        )
        .unwrap();
        let mut many = String::from("package many\n\nfunc Target() {}\n");
        for i in 0..7 {
            many.push_str(&format!("\nfunc Caller{i}() {{\n\tTarget()\n}}\n"));
        }
        std::fs::create_dir_all(dir.join("many")).unwrap();
        std::fs::write(dir.join("many/m.go"), many).unwrap();
    }

    #[tokio::test]
    async fn get_impact_lists_transitive_callers_and_tests_for_a_symbol() {
        let dir = tmp_dir("impact-symbol");
        write_impact_fixture(&dir);
        let json = impact_json(
            &KibitzerServer::new(),
            impact_req(&dir, Some("fixture/chain::Leaf"), None),
        )
        .await;
        let ids: Vec<&str> = json["symbols"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap())
            .collect();
        assert!(ids.contains(&"fixture/chain::Middle"), "got: {json}");
        assert!(ids.contains(&"fixture/chain::Entry"), "got: {json}");
        assert_eq!(json["affected_test_count"], 1, "got: {json}");
        assert_eq!(json["tests"][0]["file"], "chain/c_test.go", "got: {json}");
        assert!(
            json["edge_sources"]["heuristic"].as_u64().unwrap() >= 3,
            "got: {json}"
        );
    }

    #[tokio::test]
    async fn get_impact_surfaces_module_level_callback_callers() {
        let dir = tmp_dir("impact-module-callback");
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::write(dir.join("ui/core.ts"), "export function core() {}\n").unwrap();
        std::fs::write(
            dir.join("ui/core.test.ts"),
            "import { core } from './core';\ndescribe('x', () => {\n  it('works', () => {\n    core();\n  });\n});\n",
        )
        .unwrap();
        let json = impact_json(
            &KibitzerServer::new(),
            impact_req(&dir, None, Some("ui/core.ts")),
        )
        .await;
        assert_eq!(json["module_level_callers"], 1, "got: {json}");
        assert_eq!(json["affected_test_count"], 1, "got: {json}");
        assert_eq!(json["tests"][0]["file"], "ui/core.test.ts", "got: {json}");
        assert!(
            json["tests"][0]["line"].as_u64().unwrap() > 0,
            "got: {json}"
        );
        assert_eq!(json["files"][0]["file"], "ui/core.test.ts", "got: {json}");
    }

    #[tokio::test]
    async fn get_impact_caps_each_list_and_reports_the_more_tail() {
        let dir = tmp_dir("impact-cap");
        write_impact_fixture(&dir);
        let mut req = impact_req(&dir, Some("fixture/many::Target"), None);
        req.limit = 3;
        let json = impact_json(&KibitzerServer::new(), req).await;
        assert_eq!(json["affected_symbol_count"], 7, "got: {json}");
        assert_eq!(json["symbols"].as_array().unwrap().len(), 3, "got: {json}");
        assert_eq!(json["more"]["symbols"], 4, "got: {json}");
        assert!(
            json["tail"].as_str().unwrap().contains("+4 more symbols"),
            "got: {json}"
        );
    }

    #[tokio::test]
    async fn get_impact_by_file_unions_the_file_symbols() {
        let dir = tmp_dir("impact-file");
        write_impact_fixture(&dir);
        let json = impact_json(
            &KibitzerServer::new(),
            impact_req(&dir, None, Some("chain/c.go")),
        )
        .await;
        assert_eq!(json["target_kind"], "file", "got: {json}");
        assert!(json["start_symbols"].as_u64().unwrap() >= 4, "got: {json}");
        assert!(
            json["affected_symbol_count"].as_u64().unwrap() >= 3,
            "got: {json}"
        );
    }

    fn write_private_caller_fixture(dir: &std::path::Path) {
        write_impact_fixture(dir);
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        std::fs::write(
            dir.join("a/a.go"),
            "package a\n\nfunc Leaf() {}\n\nfunc Pub() {\n\thelper()\n}\n\nfunc helper() {\n\tLeaf()\n}\n\nfunc Rec() {\n\tRec()\n\tLeaf()\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("b/b.go"),
            "package b\n\nimport \"fixture/a\"\n\nfunc Use() {\n\ta.Leaf()\n}\n",
        )
        .unwrap();
    }

    #[tokio::test]
    async fn get_impact_without_private_symbols_is_partial_for_node_and_file_targets() {
        let dir = tmp_dir("impact-private");
        write_private_caller_fixture(&dir);
        for (node, file) in [(Some("fixture/a::Leaf"), None), (None, Some("a/a.go"))] {
            let full = impact_json(&KibitzerServer::new(), impact_req(&dir, node, file)).await;
            let mut req = impact_req(&dir, node, file);
            req.include_private = false;
            let pruned = impact_json(&KibitzerServer::new(), req).await;
            assert!(
                pruned["affected_symbol_count"].as_u64().unwrap()
                    < full["affected_symbol_count"].as_u64().unwrap(),
                "pruned run should miss private callers: {pruned} vs {full}"
            );
            assert_eq!(pruned["status"], "partial", "got: {pruned}");
            let nc = pruned["not_checked"].as_array().unwrap();
            assert!(
                nc.iter()
                    .any(|n| n.as_str().unwrap().contains("private symbols were skipped")),
                "got: {pruned}"
            );
            assert!(
                !full["not_checked"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|n| n.as_str().unwrap().contains("private symbols")),
                "got: {full}"
            );
        }
    }

    #[tokio::test]
    async fn get_impact_reports_unresolved_callers_as_partial() {
        let dir = tmp_dir("impact-partial");
        write_impact_fixture(&dir);
        let json = impact_json(
            &KibitzerServer::new(),
            impact_req(&dir, Some("fixture/one::Ambiguous"), None),
        )
        .await;
        assert_eq!(json["status"], "partial", "got: {json}");
        assert!(
            json["unresolved_count"].as_u64().unwrap() >= 1,
            "got: {json}"
        );
        assert!(
            !json["not_checked"].as_array().unwrap().is_empty(),
            "got: {json}"
        );
    }

    #[tokio::test]
    async fn get_impact_depth_cap_sets_truncated_and_partial() {
        let dir = tmp_dir("impact-depth");
        write_impact_fixture(&dir);
        let mut req = impact_req(&dir, Some("fixture/chain::Leaf"), None);
        req.depth = 1;
        let json = impact_json(&KibitzerServer::new(), req).await;
        assert_eq!(json["depth_truncated"], true, "got: {json}");
        assert_eq!(json["status"], "partial", "got: {json}");
    }

    #[tokio::test]
    async fn get_impact_recursive_callers_at_the_depth_boundary_are_not_truncation() {
        let dir = tmp_dir("impact-recursive");
        write_impact_fixture(&dir);
        std::fs::create_dir_all(dir.join("rec")).unwrap();
        std::fs::write(
            dir.join("rec/r.go"),
            "package rec\n\nfunc Leaf() {}\n\nfunc B() {\n\tLeaf()\n}\n\nfunc C() {\n\tB()\n}\n\nfunc D() {\n\tC()\n\tD()\n}\n",
        )
        .unwrap();
        let json = impact_json(
            &KibitzerServer::new(),
            impact_req(&dir, Some("fixture/rec::Leaf"), None),
        )
        .await;
        assert_eq!(json["affected_symbol_count"], 3, "got: {json}");
        assert_eq!(json["depth_truncated"], false, "got: {json}");
        assert_eq!(json["status"], "ok", "got: {json}");
    }

    #[tokio::test]
    async fn get_impact_file_argument_accepts_dot_slash_prefix() {
        let dir = tmp_dir("impact-dotslash");
        write_impact_fixture(&dir);
        let server = KibitzerServer::new();
        let plain = impact_json(&server, impact_req(&dir, None, Some("chain/c.go"))).await;
        for form in ["./chain/c.go", "chain/./c.go", "chain/../chain/c.go"] {
            let json = impact_json(&server, impact_req(&dir, None, Some(form))).await;
            assert_ne!(json["status"], "not_found", "{form}: {json}");
            assert_eq!(json["start_symbols"], plain["start_symbols"], "{form}");
        }
    }

    #[tokio::test]
    async fn get_impact_unknown_node_is_not_found_and_bad_args_error() {
        let dir = tmp_dir("impact-notfound");
        write_impact_fixture(&dir);
        let server = KibitzerServer::new();
        let json = impact_json(&server, impact_req(&dir, Some("fixture/chain::Nope"), None)).await;
        assert_eq!(json["status"], "not_found", "got: {json}");
        let json = impact_json(&server, impact_req(&dir, None, None)).await;
        assert!(json["error"].is_string(), "got: {json}");
    }

    #[tokio::test]
    async fn get_impact_on_rust_without_scip_is_unsupported() {
        let dir = tmp_dir("impact-rust");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"fx\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/lib.rs"),
            "pub fn read() {}\npub fn go() { read() }\n",
        )
        .unwrap();
        let json = impact_json(
            &KibitzerServer::new(),
            impact_req(&dir, None, Some("src/lib.rs")),
        )
        .await;
        assert_eq!(json["status"], "unsupported", "got: {json}");
    }

    #[tokio::test]
    async fn get_impact_rust_with_a_scip_edge_elsewhere_is_not_unsupported() {
        let dir = tmp_dir("impact-rust-scip");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"fx\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("src/lib.rs"),
            "pub fn read() {}\npub fn go() { read() }\n",
        )
        .unwrap();
        let repo_root = KibitzerServer::resolve_repo_root(&dir).unwrap();
        let model = KibitzerServer::new()
            .load_model_off_stack(repo_root, true)
            .await
            .unwrap();
        let mut model = (*model).clone();
        model.call_edges.push(CallEdge {
            from: "a".into(),
            to: "b".into(),
            resolved: true,
            file: PathBuf::from("src/lib.rs"),
            line: 1,
            source: EdgeSource::Scip,
            external: false,
        });
        let report = crate::impact::compute_impact(
            &model,
            crate::impact::ImpactTarget::File("src/lib.rs"),
            3,
            50,
        );
        assert_ne!(report.status, crate::impact::ImpactStatus::Unsupported);
        assert_ne!(report.status, crate::impact::ImpactStatus::NotFound);
    }

    #[tokio::test]
    async fn get_impact_rejects_node_and_file_together() {
        let dir = tmp_dir("impact-both");
        write_impact_fixture(&dir);
        let json = impact_json(
            &KibitzerServer::new(),
            impact_req(&dir, Some("fixture/chain::Leaf"), Some("chain/c.go")),
        )
        .await;
        assert!(json["error"].is_string(), "got: {json}");
    }

    #[tokio::test]
    async fn get_impact_caps_files_and_tests_lists() {
        let dir = tmp_dir("impact-cap-files");
        write_impact_fixture(&dir);
        std::fs::create_dir_all(dir.join("fan")).unwrap();
        std::fs::write(dir.join("fan/t.go"), "package fan\n\nfunc Target() {}\n").unwrap();
        for i in 0..4 {
            std::fs::write(
                dir.join(format!("fan/c{i}.go")),
                format!("package fan\n\nfunc Caller{i}() {{\n\tTarget()\n}}\n"),
            )
            .unwrap();
            std::fs::write(
                dir.join(format!("fan/c{i}_test.go")),
                format!("package fan\n\nfunc TestCaller{i}() {{\n\tTarget()\n}}\n"),
            )
            .unwrap();
        }
        let mut req = impact_req(&dir, Some("fixture/fan::Target"), None);
        req.limit = 2;
        let json = impact_json(&KibitzerServer::new(), req).await;
        assert_eq!(json["affected_file_count"], 8, "got: {json}");
        assert_eq!(json["files"].as_array().unwrap().len(), 2, "got: {json}");
        assert_eq!(json["more"]["files"], 6, "got: {json}");
        assert_eq!(json["affected_test_count"], 4, "got: {json}");
        assert_eq!(json["tests"].as_array().unwrap().len(), 2, "got: {json}");
        assert_eq!(json["more"]["tests"], 2, "got: {json}");
    }

    #[tokio::test]
    async fn get_impact_clamps_depth_and_limit_to_at_least_one() {
        let dir = tmp_dir("impact-clamp");
        write_impact_fixture(&dir);
        let mut req = impact_req(&dir, Some("fixture/many::Target"), None);
        req.depth = 0;
        req.limit = 0;
        let json = impact_json(&KibitzerServer::new(), req).await;
        assert_eq!(json["depth"], 1, "got: {json}");
        assert_eq!(json["symbols"].as_array().unwrap().len(), 1, "got: {json}");

        let mut req = impact_req(&dir, Some("fixture/many::Target"), None);
        req.depth = 9999;
        req.limit = 9999;
        let json = impact_json(&KibitzerServer::new(), req).await;
        assert_eq!(json["depth"], MAX_CALL_DEPTH, "got: {json}");
    }

    #[tokio::test]
    async fn get_impact_clamps_limit_to_500_upper_bound() {
        let dir = tmp_dir("impact-limit-max");
        let mut many = String::from("package big\n\nfunc Target() {}\n");
        for i in 0..502 {
            many.push_str(&format!("\nfunc Caller{i}() {{\n\tTarget()\n}}\n"));
        }
        std::fs::create_dir_all(dir.join("big")).unwrap();
        write_call_graph_fixture(&dir);
        std::fs::write(dir.join("big/b.go"), many).unwrap();
        let mut req = impact_req(&dir, Some("fixture/big::Target"), None);
        req.limit = 9999;
        let json = impact_json(&KibitzerServer::new(), req).await;
        assert_eq!(
            json["affected_symbol_count"], 502,
            "got: {}",
            json["status"]
        );
        assert_eq!(json["symbols"].as_array().unwrap().len(), 500);
        assert_eq!(json["files"].as_array().unwrap().len(), 1);
        assert_eq!(json["more"]["symbols"], 2);
    }

    #[tokio::test]
    async fn get_impact_reports_parse_failures_as_not_checked() {
        let dir = tmp_dir("impact-parse");
        write_impact_fixture(&dir);
        std::fs::write(dir.join("many/bad.go"), "package many\n\nfunc ((( {\n").unwrap();
        let json = impact_json(
            &KibitzerServer::new(),
            impact_req(&dir, Some("fixture/many::Target"), None),
        )
        .await;
        assert_eq!(json["status"], "partial", "got: {json}");
        assert!(
            json["not_checked"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n.as_str().unwrap().contains("failed to parse")),
            "got: {json}"
        );
    }

    #[tokio::test]
    async fn get_impact_common_method_names_do_not_force_partial() {
        let dir = tmp_dir("impact-noise");
        write_impact_fixture(&dir);
        std::fs::create_dir_all(dir.join("noise")).unwrap();
        std::fs::create_dir_all(dir.join("other")).unwrap();
        std::fs::write(
            dir.join("other/o.go"),
            "package other\n\nfunc Target() {}\n",
        )
        .unwrap();
        let mut src = String::from("package noise\n\nfunc Use(x X) {\n");
        for _ in 0..5 {
            src.push_str("\tx.Target()\n");
        }
        src.push_str(
            "}\n\ntype X struct{}\ntype Y struct{}\n\nfunc (X) Target() {}\nfunc (Y) Target() {}\n",
        );
        std::fs::write(dir.join("noise/n.go"), src).unwrap();
        let json = impact_json(
            &KibitzerServer::new(),
            impact_req(&dir, Some("fixture/many::Target"), None),
        )
        .await;
        assert_eq!(json["status"], "ok", "got: {json}");
        assert_eq!(json["unresolved_count"], 0, "got: {json}");
    }

    #[test]
    fn get_impact_is_registered_and_named_in_instructions() {
        let tools = KibitzerServer::tool_router().list_all();
        assert!(tools.iter().any(|t| t.name == "get_impact"));
        let instructions = KibitzerServer::new().get_info().instructions.unwrap();
        assert!(instructions.contains("get_impact"), "got: {instructions}");
    }

    #[tokio::test]
    async fn list_callees_returns_empty_array_not_an_error_for_an_unknown_node() {
        let dir = tmp_dir("callees-unknown-node");
        write_call_graph_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_callees(Parameters(call_req(&dir, "fixture/chain::DoesNotExist", 1)))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        assert_eq!(json["edges"].as_array().unwrap().len(), 0, "got: {json}");
        assert_eq!(json["truncated"], false, "got: {json}");
    }

    // --- Epic 2.1: list_supertypes / list_subtypes ---

    /// Builds a Go repo (module "fixture") with a `hier` package (`Dog` embeds `Animal` —
    /// one type edge — plus a free function `DoStuff` for the non-Type/Interface `hint`
    /// case) and a `poly` package (`Multi` embeds 5 separate types, for pagination).
    fn write_type_hierarchy_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(dir.join(".claude/inspect.json"), "{}").unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();

        std::fs::create_dir_all(dir.join("hier")).unwrap();
        std::fs::write(
            dir.join("hier/h.go"),
            "package hier\n\ntype Animal struct{}\n\ntype Dog struct {\n\tAnimal\n}\n\nfunc DoStuff() {}\n",
        )
        .unwrap();

        std::fs::create_dir_all(dir.join("poly")).unwrap();
        std::fs::write(
            dir.join("poly/p.go"),
            "package poly\n\ntype A1 struct{}\ntype A2 struct{}\ntype A3 struct{}\ntype A4 struct{}\ntype A5 struct{}\n\ntype Multi struct {\n\tA1\n\tA2\n\tA3\n\tA4\n\tA5\n}\n",
        )
        .unwrap();
    }

    fn type_req(
        dir: &std::path::Path,
        node: &str,
        depth: usize,
        limit: usize,
        cursor: Option<String>,
    ) -> TypeHierarchyRequest {
        TypeHierarchyRequest {
            path: dir.display().to_string(),
            node: node.to_string(),
            depth,
            include_private: false,
            limit,
            cursor,
        }
    }

    #[tokio::test]
    async fn list_supertypes_returns_direct_edge_by_default() {
        let dir = tmp_dir("supertypes-direct-edge");
        write_type_hierarchy_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_supertypes(Parameters(type_req(
                &dir,
                "fixture/hier::Dog",
                default_depth(),
                default_limit(),
                None,
            )))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        let edges = json["edges"].as_array().expect("edges array");
        assert!(
            edges
                .iter()
                .any(|e| e["from"] == "fixture/hier::Dog" && e["to"] == "fixture/hier::Animal"),
            "got: {json}"
        );
    }

    fn write_rust_type_hierarchy_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(dir.join(".claude/inspect.json"), "{}").unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"app\"\n").unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(
            dir.join("src/lib.rs"),
            "pub trait Repo {}\npub struct Db;\nimpl Repo for Db {}\npub trait A {}\npub trait B {}\npub trait C: A + B {}\n",
        )
        .unwrap();
    }

    #[tokio::test]
    async fn list_supertypes_and_subtypes_should_ReturnRustTraitEdges_When_ImplsAndSupertraitsExist()
     {
        let dir = tmp_dir("rust-type-hierarchy");
        write_rust_type_hierarchy_fixture(&dir);
        let server = KibitzerServer::new();
        let supers = server
            .list_supertypes(Parameters(type_req(
                &dir,
                "app::C",
                default_depth(),
                default_limit(),
                None,
            )))
            .await;
        let subs = server
            .list_subtypes(Parameters(type_req(
                &dir,
                "app::Repo",
                default_depth(),
                default_limit(),
                None,
            )))
            .await;
        std::fs::remove_dir_all(&dir).ok();

        let pairs = |out: &str| -> Vec<(String, String, String)> {
            let json: serde_json::Value =
                serde_json::from_str(out).unwrap_or_else(|e| panic!("expected JSON: {e}\n{out}"));
            let mut v: Vec<_> = json["edges"]
                .as_array()
                .expect("edges array")
                .iter()
                .map(|e| {
                    let f = |k: &str| e[k].as_str().unwrap_or_default().to_string();
                    (f("from"), f("to"), f("kind"))
                })
                .collect();
            v.sort();
            v
        };
        let t = |a: &str, b: &str, k: &str| (a.to_string(), b.to_string(), k.to_string());
        assert_eq!(
            pairs(&supers),
            [
                t("app::C", "app::A", "extends"),
                t("app::C", "app::B", "extends")
            ]
        );
        assert_eq!(pairs(&subs), [t("app::Db", "app::Repo", "implements")]);
    }

    #[tokio::test]
    async fn list_subtypes_returns_reverse_direction_of_same_edge() {
        let dir = tmp_dir("subtypes-reverse-direction");
        write_type_hierarchy_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_subtypes(Parameters(type_req(
                &dir,
                "fixture/hier::Animal",
                default_depth(),
                default_limit(),
                None,
            )))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        let edges = json["edges"].as_array().expect("edges array");
        assert!(
            edges
                .iter()
                .any(|e| e["from"] == "fixture/hier::Dog" && e["to"] == "fixture/hier::Animal"),
            "got: {json}"
        );
    }

    #[test]
    fn list_supertypes_tool_description_mentions_depth_and_resolved_semantics() {
        let router = KibitzerServer::tool_router();
        let tools = router.list_all();
        let tool = tools
            .iter()
            .find(|t| t.name == "list_supertypes")
            .expect("list_supertypes is registered");
        let desc = tool.description.as_ref().expect("has a description");
        assert!(desc.contains("depth"), "got: {desc}");
        assert!(desc.contains('1'), "got: {desc}");
        assert!(desc.contains("10"), "got: {desc}");
        assert!(
            desc.contains("external") && desc.contains("vendored") && desc.contains("stdlib"),
            "got: {desc}"
        );
    }

    #[tokio::test]
    async fn list_supertypes_returns_empty_array_not_an_error_for_an_unknown_node() {
        let dir = tmp_dir("supertypes-unknown-node");
        write_type_hierarchy_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_supertypes(Parameters(type_req(
                &dir,
                "fixture/hier::DoesNotExist",
                default_depth(),
                default_limit(),
                None,
            )))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        assert!(json.get("error").is_none(), "unexpected error: {json}");
        assert_eq!(json["edges"].as_array().unwrap().len(), 0, "got: {json}");
        assert_eq!(json["truncated"], false, "got: {json}");
    }

    #[tokio::test]
    async fn list_supertypes_reports_node_kind_and_hint_for_a_function_id() {
        let dir = tmp_dir("supertypes-function-node");
        write_type_hierarchy_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_supertypes(Parameters(type_req(
                &dir,
                "fixture/hier::DoStuff",
                default_depth(),
                default_limit(),
                None,
            )))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        assert_eq!(json["edges"].as_array().unwrap().len(), 0, "got: {json}");
        assert_eq!(json["node_kind"], "function", "got: {json}");
        assert!(json["hint"].is_string(), "got: {json}");
    }

    #[tokio::test]
    async fn list_supertypes_paginates_via_next_cursor() {
        let dir = tmp_dir("supertypes-pagination");
        write_type_hierarchy_fixture(&dir);
        let server = KibitzerServer::new();

        let page1 = server
            .list_supertypes(Parameters(type_req(
                &dir,
                "fixture/poly::Multi",
                default_depth(),
                2,
                None,
            )))
            .await;
        let json1: serde_json::Value = serde_json::from_str(&page1).expect("valid JSON");
        assert_eq!(json1["total_matched"], 5, "got: {json1}");
        assert_eq!(json1["returned"], 2, "got: {json1}");
        assert_eq!(json1["next_cursor"], "2", "got: {json1}");

        let page2 = server
            .list_supertypes(Parameters(type_req(
                &dir,
                "fixture/poly::Multi",
                default_depth(),
                2,
                Some("2".to_string()),
            )))
            .await;
        let json2: serde_json::Value = serde_json::from_str(&page2).expect("valid JSON");
        assert_eq!(json2["returned"], 2, "got: {json2}");
        assert_eq!(json2["next_cursor"], "4", "got: {json2}");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn list_supertypes_rejects_malformed_cursor() {
        let dir = tmp_dir("supertypes-bad-cursor");
        write_type_hierarchy_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_supertypes(Parameters(type_req(
                &dir,
                "fixture/hier::Dog",
                default_depth(),
                default_limit(),
                Some("not-a-number".to_string()),
            )))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert!(
            json["error"]
                .as_str()
                .expect("error is a string")
                .contains("invalid cursor"),
            "got: {json}"
        );
    }

    #[test]
    fn paginate_splits_items_by_offset_and_limit_and_reports_next_cursor() {
        let (page, total_matched, next_cursor) = paginate(vec![1, 2, 3, 4, 5], 0, 2);
        assert_eq!(page, vec![1, 2]);
        assert_eq!(total_matched, 5);
        assert_eq!(next_cursor, Some("2".to_string()));

        let (page, total_matched, next_cursor) = paginate(vec![1, 2, 3, 4, 5], 2, 2);
        assert_eq!(page, vec![3, 4]);
        assert_eq!(total_matched, 5);
        assert_eq!(next_cursor, Some("4".to_string()));

        let (page, total_matched, next_cursor) = paginate(vec![1, 2, 3, 4, 5], 4, 2);
        assert_eq!(page, vec![5]);
        assert_eq!(total_matched, 5);
        assert_eq!(next_cursor, None);
    }

    #[test]
    fn parse_cursor_defaults_to_zero_and_rejects_non_numeric_input() {
        assert_eq!(parse_cursor(None), Ok(0));
        assert_eq!(parse_cursor(Some("5")), Ok(5));
        assert!(parse_cursor(Some("not-a-number")).is_err());
    }

    #[test]
    fn non_type_node_hint_returns_kind_and_hint_for_a_function_id_and_none_for_a_type_id() {
        let symbols = vec![
            SymbolNode {
                id: "pkg::DoStuff".to_string(),
                name: "DoStuff".to_string(),
                kind: SymbolKind::Function,
                file: PathBuf::new(),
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
            },
            SymbolNode {
                id: "pkg::Dog".to_string(),
                name: "Dog".to_string(),
                kind: SymbolKind::Type,
                file: PathBuf::new(),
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
            },
        ];
        let mut packages = BTreeMap::new();
        packages.insert(
            "pkg".to_string(),
            crate::arch_model::PackageNode {
                path: "pkg".to_string(),
                files: Vec::new(),
                symbols,
            },
        );
        let model = ArchModel {
            repo_root: PathBuf::new(),
            packages,
            import_edges: Vec::new(),
            call_edges: Vec::new(),
            field_accesses: Vec::new(),
            type_edges: Vec::new(),
            file_import_aliases: BTreeMap::new(),
            struct_field_names: Default::default(),
            struct_field_types: Default::default(),
            promoted_field_accesses: Default::default(),
            pruning: crate::arch_model::PruningSummary::default(),
        };

        let function_hint =
            non_type_node_hint(&model, "pkg::DoStuff", TypeHierarchyDirection::Supertypes);
        assert_eq!(
            function_hint,
            Some((
                SymbolKind::Function,
                "node exists but is not a Type or Interface; call get_architecture_node \
                 to check node.kind before calling list_supertypes"
                    .to_string(),
            ))
        );

        // The hint must name whichever tool the caller actually invoked, not a hardcoded
        // one — a list_subtypes caller should be told to retry with list_subtypes.
        let subtypes_hint =
            non_type_node_hint(&model, "pkg::DoStuff", TypeHierarchyDirection::Subtypes);
        assert_eq!(
            subtypes_hint,
            Some((
                SymbolKind::Function,
                "node exists but is not a Type or Interface; call get_architecture_node \
                 to check node.kind before calling list_subtypes"
                    .to_string(),
            ))
        );

        assert!(
            non_type_node_hint(&model, "pkg::Dog", TypeHierarchyDirection::Supertypes).is_none(),
            "a Type id must not get the non-Type/Interface hint"
        );
    }

    fn list_req(
        dir: &std::path::Path,
        package: Option<&str>,
        limit: usize,
    ) -> ListArchitectureSymbolsRequest {
        list_req_with_cursor(dir, package, limit, None)
    }

    fn list_req_with_cursor(
        dir: &std::path::Path,
        package: Option<&str>,
        limit: usize,
        cursor: Option<String>,
    ) -> ListArchitectureSymbolsRequest {
        ListArchitectureSymbolsRequest {
            path: dir.display().to_string(),
            scope: None,
            package: package.map(|p| p.to_string()),
            kind: None,
            level: default_level(),
            include_private: false,
            limit,
            cursor,
        }
    }

    #[tokio::test]
    async fn list_architecture_symbols_returns_total_matched_and_json_symbols() {
        let dir = tmp_dir("list-total-matched");
        write_arch_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_architecture_symbols(Parameters(list_req(
                &dir,
                Some("fixture/widgets"),
                default_limit(),
            )))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        assert_eq!(json["total_matched"], 3, "got: {json}");
        assert_eq!(json["returned"], 3, "got: {json}");
        assert!(json["next_cursor"].is_null(), "got: {json}");
        assert_eq!(json["symbols"].as_array().unwrap().len(), 3, "got: {json}");
    }

    #[tokio::test]
    async fn list_architecture_symbols_works_without_inspect_json_via_git_root() {
        let dir = tmp_dir("list-no-config-git-root");
        write_arch_fixture(&dir);
        std::fs::remove_file(dir.join(".kibitzer/inspect.json")).unwrap();
        std::fs::remove_dir(dir.join(".kibitzer")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();

        let server = KibitzerServer::new();
        let output = server
            .list_architecture_symbols(Parameters(list_req(
                &dir,
                Some("fixture/widgets"),
                default_limit(),
            )))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output).unwrap_or_else(|e| {
            panic!("expected JSON, not the old config-required error: {e}\n{output}")
        });
        assert_eq!(json["total_matched"], 3, "got: {json}");
    }

    #[tokio::test]
    async fn list_architecture_symbols_returns_empty_array_for_zero_matches_not_error() {
        let dir = tmp_dir("list-zero-matches");
        write_arch_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_architecture_symbols(Parameters(list_req(
                &dir,
                Some("does/not/exist"),
                default_limit(),
            )))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert!(json.get("error").is_none(), "unexpected error: {json}");
        assert_eq!(json["total_matched"], 0, "got: {json}");
        assert_eq!(json["symbols"].as_array().unwrap().len(), 0, "got: {json}");
    }

    #[tokio::test]
    async fn list_architecture_symbols_paginates_full_set_via_next_cursor() {
        let dir = tmp_dir("list-pagination");
        write_arch_fixture(&dir);
        let server = KibitzerServer::new();

        let page1 = server
            .list_architecture_symbols(Parameters(list_req(&dir, Some("fixture/many"), 2)))
            .await;
        let json1: serde_json::Value = serde_json::from_str(&page1).expect("valid JSON");
        assert_eq!(json1["total_matched"], 5, "got: {json1}");
        assert_eq!(json1["returned"], 2, "got: {json1}");
        let cursor1 = json1["next_cursor"]
            .as_str()
            .expect("page 1 has next_cursor")
            .to_string();

        let page2 = server
            .list_architecture_symbols(Parameters(list_req_with_cursor(
                &dir,
                Some("fixture/many"),
                2,
                Some(cursor1),
            )))
            .await;
        let json2: serde_json::Value = serde_json::from_str(&page2).expect("valid JSON");
        assert_eq!(json2["returned"], 2, "got: {json2}");
        let cursor2 = json2["next_cursor"]
            .as_str()
            .expect("page 2 has next_cursor")
            .to_string();

        let page3 = server
            .list_architecture_symbols(Parameters(list_req_with_cursor(
                &dir,
                Some("fixture/many"),
                2,
                Some(cursor2),
            )))
            .await;
        let json3: serde_json::Value = serde_json::from_str(&page3).expect("valid JSON");
        assert_eq!(json3["returned"], 1, "got: {json3}");
        assert!(json3["next_cursor"].is_null(), "got: {json3}");

        std::fs::remove_dir_all(&dir).ok();

        let mut names: Vec<String> = Vec::new();
        for page in [&json1, &json2, &json3] {
            for entry in page["symbols"].as_array().unwrap() {
                names.push(entry["symbol"]["name"].as_str().unwrap().to_string());
            }
        }
        let mut sorted_names = names.clone();
        sorted_names.sort();
        assert_eq!(
            sorted_names,
            vec!["F1", "F2", "F3", "F4", "F5"],
            "union of all pages should equal the full 5-symbol set exactly once"
        );
        assert_eq!(names.len(), 5);
    }

    #[tokio::test]
    async fn list_architecture_symbols_possibly_pruned_true_for_all_private_package() {
        let dir = tmp_dir("list-possibly-pruned");
        write_arch_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_architecture_symbols(Parameters(list_req(
                &dir,
                Some("fixture/hidden"),
                default_limit(),
            )))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(json["total_matched"], 0, "got: {json}");
        assert_eq!(json["possibly_pruned"], true, "got: {json}");
    }

    #[tokio::test]
    async fn list_architecture_symbols_kind_filter_returns_only_matching_kind() {
        let dir = tmp_dir("list-kind-filter");
        write_arch_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_architecture_symbols(Parameters(ListArchitectureSymbolsRequest {
                path: dir.display().to_string(),
                scope: None,
                package: Some("fixture/shapes".to_string()),
                kind: Some("method".to_string()),
                level: default_level(),
                include_private: false,
                limit: default_limit(),
                cursor: None,
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        let symbols = json["symbols"].as_array().unwrap();
        assert!(!symbols.is_empty(), "got: {json}");
        for entry in symbols {
            assert_eq!(entry["symbol"]["kind"], "method", "got: {json}");
        }
        // `shapes` has two `Close` methods and no other symbol kinds, so filtering to
        // "method" must match exactly those two, not the types they're attached to.
        assert_eq!(json["total_matched"], 2, "got: {json}");
    }

    #[tokio::test]
    async fn list_architecture_symbols_level_component_returns_no_symbols() {
        let dir = tmp_dir("list-level-component");
        write_arch_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_architecture_symbols(Parameters(ListArchitectureSymbolsRequest {
                path: dir.display().to_string(),
                scope: None,
                package: Some("fixture/widgets".to_string()),
                kind: None,
                level: "component".to_string(),
                include_private: false,
                limit: default_limit(),
                cursor: None,
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(json["total_matched"], 0, "got: {json}");
        assert_eq!(json["symbols"].as_array().unwrap().len(), 0, "got: {json}");
    }

    #[test]
    fn list_architecture_symbols_request_field_is_named_path() {
        let symbols_req = ListArchitectureSymbolsRequest {
            path: "some/path".to_string(),
            scope: None,
            package: None,
            kind: None,
            level: default_level(),
            include_private: false,
            limit: default_limit(),
            cursor: None,
        };
        assert_eq!(symbols_req.path, "some/path");

        let node_req = GetArchitectureNodeRequest {
            path: "some/path".to_string(),
            node: "pkg::Sym".to_string(),
        };
        assert_eq!(node_req.path, "some/path");
    }

    #[test]
    fn split_sim_tool_is_registered_in_the_router() {
        let tools = KibitzerServer::tool_router().list_all();
        assert!(tools.iter().any(|t| t.name == "split_sim"));
    }

    #[test]
    fn list_architecture_symbols_tool_description_mentions_json_and_contrasts_assessment() {
        let router = KibitzerServer::tool_router();
        let tools = router.list_all();
        let tool = tools
            .iter()
            .find(|t| t.name == "list_architecture_symbols")
            .expect("list_architecture_symbols is registered");
        let desc = tool.description.as_ref().expect("has a description");
        assert!(desc.contains("JSON"), "got: {desc}");
        assert!(desc.contains("architecture_assessment"), "got: {desc}");
    }

    #[tokio::test]
    async fn split_sim_tool_returns_json_for_a_fixture_split() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/testdata/split-sim/cycle-creating"
        );
        let server = KibitzerServer::new();
        let output = server
            .split_sim(Parameters(SplitSimRequest {
                path: path.to_string(),
                package: "ex.com/ss/lib".to_string(),
                partitions: serde_json::from_str(
                    r#"[{"name":"P1","files":["a.go"]},{"name":"P2","files":["b.go"]}]"#,
                )
                .unwrap(),
                max_ref_sites: None,
            }))
            .await;
        let json: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(json["feasible"], false, "got: {json}");
        assert_eq!(json["cycles"][0]["severity"], "production", "got: {json}");
    }

    #[tokio::test]
    async fn get_architecture_node_resolves_package_before_symbol_id() {
        let dir = tmp_dir("node-resolves-package");
        write_arch_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .get_architecture_node(Parameters(GetArchitectureNodeRequest {
                path: dir.display().to_string(),
                node: "fixture/widgets".to_string(),
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(json["kind"], "package", "got: {json}");
        assert_eq!(json["package"]["path"], "fixture/widgets", "got: {json}");
    }

    #[tokio::test]
    async fn get_architecture_node_returns_not_found_echoing_queried_node() {
        let dir = tmp_dir("node-not-found");
        write_arch_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .get_architecture_node(Parameters(GetArchitectureNodeRequest {
                path: dir.display().to_string(),
                node: "does/not/exist".to_string(),
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(json["kind"], "not_found", "got: {json}");
        assert_eq!(json["node"], "does/not/exist", "got: {json}");
        assert_eq!(json["exists_but_pruned"], false, "got: {json}");
        assert!(json.get("hint").is_none(), "got: {json}");
    }

    #[tokio::test]
    async fn get_architecture_node_reports_exists_but_pruned_for_a_pruned_private_symbol() {
        let dir = tmp_dir("node-exists-but-pruned");
        write_arch_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .get_architecture_node(Parameters(GetArchitectureNodeRequest {
                path: dir.display().to_string(),
                node: "fixture/hidden::a".to_string(),
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(json["kind"], "not_found", "got: {json}");
        assert_eq!(json["exists_but_pruned"], true, "got: {json}");
        assert_eq!(
            json["hint"], "retry with include_private: true",
            "got: {json}"
        );
    }

    #[tokio::test]
    async fn get_architecture_node_resolves_owner_qualified_method_not_colliding_sibling_type() {
        let dir = tmp_dir("node-owner-qualified");
        write_arch_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .get_architecture_node(Parameters(GetArchitectureNodeRequest {
                path: dir.display().to_string(),
                node: "fixture/shapes::A.Close".to_string(),
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(json["kind"], "symbol", "got: {json}");
        assert_eq!(json["symbol"]["name"], "Close", "got: {json}");
        assert_eq!(json["symbol"]["parent"], "A", "got: {json}");
    }

    #[test]
    fn get_info_instructions_name_both_new_tools_and_json() {
        let server = KibitzerServer::new();
        let info = server.get_info();
        let instructions = info.instructions.expect("has instructions");
        assert!(
            instructions.contains("list_architecture_symbols"),
            "got: {instructions}"
        );
        assert!(
            instructions.contains("get_architecture_node"),
            "got: {instructions}"
        );
        assert!(instructions.contains("list_callers"), "got: {instructions}");
        assert!(instructions.contains("list_callees"), "got: {instructions}");
        assert!(instructions.contains("JSON"), "got: {instructions}");
    }

    #[test]
    fn get_info_instructions_should_MentionInlineIgnore_When_Read() {
        let instructions = KibitzerServer::new()
            .get_info()
            .instructions
            .expect("has instructions");
        assert!(
            instructions.contains("kibitzer:ignore"),
            "got: {instructions}"
        );
        assert!(
            !instructions.contains("kibitzer:false-positive"),
            "got: {instructions}"
        );
    }

    fn failing(name: &str, rule: Option<(&str, usize)>) -> CheckResult {
        let mut inline = crate::inline_ignores::InlineOutcome::default();
        if let Some((rule, line)) = rule {
            inline.shown.push(crate::inline_ignores::Anchor {
                rule: crate::inline_ignores::RuleId::new(rule).unwrap(),
                line: crate::inline_ignores::Line::new(line),
            });
        }
        CheckResult::new(
            name.to_string(),
            Severity::Advisory,
            false,
            "x.go:4: [flag-argument] boolean parameter".to_string(),
        )
        .with_inline(inline)
    }

    #[test]
    fn run_checks_report_should_EndWithSyntaxHint_When_FindingsPresent() {
        let report = render_run_checks_report(
            &[failing("go-flag-argument", Some(("flag-argument", 4)))],
            Path::new("x.go"),
        );
        let last = report.lines().last().unwrap();
        assert!(
            last.contains("// kibitzer:ignore flag-argument -- <why>")
                && last.contains("above line 4"),
            "got: {report}"
        );
    }

    #[test]
    fn run_checks_report_should_OmitHint_When_NoNativeAnchoredFinding() {
        let report = render_run_checks_report(&[failing("shell", None)], Path::new("notes.md"));
        assert!(!report.contains("kibitzer:ignore"), "got: {report}");
    }

    #[test]
    fn run_checks_report_should_OmitHint_When_OnlyMetaRuleAnchor() {
        let report = render_run_checks_report(
            &[failing("inline-ignore", Some(("ignore-syntax", 4)))],
            Path::new("x.go"),
        );
        assert!(!report.contains("kibitzer:ignore"), "got: {report}");
    }

    #[test]
    fn run_checks_report_should_SuggestNonMetaRule_When_MetaAnchorComesFirst() {
        let report = render_run_checks_report(
            &[
                failing("inline-ignore", Some(("ignore-syntax", 2))),
                failing("go-flag-argument", Some(("flag-argument", 4))),
            ],
            Path::new("x.go"),
        );
        let last = report.lines().last().unwrap();
        assert!(
            last.contains("kibitzer:ignore flag-argument -- <why>")
                && !last.contains("ignore-syntax"),
            "got: {report}"
        );
    }

    #[test]
    fn run_checks_report_should_OmitHint_When_AllPass() {
        let mut ok = failing("go-flag-argument", None);
        ok.passed = true;
        assert_eq!(
            render_run_checks_report(&[ok], Path::new("x.go")),
            "all checks passed"
        );
    }

    #[test]
    fn refactor_tools_are_registered() {
        let router = KibitzerServer::tool_router();
        let tools = router.list_all();
        for name in [
            "list_refactor_operations",
            "simulate_refactor",
            "plan_refactor",
            "apply_refactor",
        ] {
            assert!(tools.iter().any(|t| t.name == name), "{name} is registered");
        }
    }

    #[test]
    fn call_traversal_tools_are_registered_with_json_descriptions() {
        let router = KibitzerServer::tool_router();
        let tools = router.list_all();
        for name in ["list_callers", "list_callees"] {
            let tool = tools
                .iter()
                .find(|t| t.name == name)
                .unwrap_or_else(|| panic!("{name} is registered"));
            let desc = tool.description.as_ref().expect("has a description");
            assert!(desc.contains("JSON"), "{name} got: {desc}");
        }
    }

    /// A type whose 4 methods split cleanly into two field-disjoint groups (A/B on `X`,
    /// C/D on `Y`) — the minimal fixture `extract_class::extract_class_candidates` needs
    /// to propose a 2-group split.
    fn write_extract_class_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join(".kibitzer/inspect.json"), "{}").unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();

        std::fs::create_dir_all(dir.join("blob")).unwrap();
        std::fs::write(
            dir.join("blob/blob.go"),
            "package blob\n\n\
             type T struct {\n\tX int\n\tY int\n}\n\n\
             func (t *T) SetX(v int) { t.X = v }\n\
             func (t T) GetX() int { return t.X }\n\
             func (t *T) SetY(v int) { t.Y = v }\n\
             func (t T) GetY() int { return t.Y }\n",
        )
        .unwrap();
    }

    fn refactor_req(dir: &std::path::Path) -> ListRefactorCandidatesRequest {
        ListRefactorCandidatesRequest {
            path: dir.display().to_string(),
            scope: None,
            include_private: false,
        }
    }

    #[tokio::test]
    async fn list_refactor_candidates_proposes_a_two_group_split() {
        let dir = tmp_dir("refactor-candidates-split");
        write_extract_class_fixture(&dir);

        let server = KibitzerServer::new();
        let output = server
            .list_refactor_candidates(Parameters(refactor_req(&dir)))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        let candidates = json["candidates"].as_array().unwrap();
        assert_eq!(candidates.len(), 1, "got: {json}");
        assert_eq!(candidates[0]["type_name"], "T", "got: {json}");
        let groups = candidates[0]["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 2, "got: {json}");
        assert!(
            candidates[0]["entity_placement_score"].as_f64().unwrap() >= 0.75,
            "got: {json}"
        );
    }

    /// Same shape as `write_extract_class_fixture`, but the type and its methods are all
    /// unexported (lowercase) — clustering candidates that exist only in `internal`-style,
    /// unexported code, the common real-world case this test guards.
    fn write_unexported_extract_class_fixture(dir: &std::path::Path) {
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join(".kibitzer/inspect.json"), "{}").unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();

        std::fs::create_dir_all(dir.join("blob")).unwrap();
        std::fs::write(
            dir.join("blob/blob.go"),
            "package blob\n\n\
             type t struct {\n\tx int\n\ty int\n}\n\n\
             func (r *t) setX(v int) { r.x = v }\n\
             func (r t) getX() int { return r.x }\n\
             func (r *t) setY(v int) { r.y = v }\n\
             func (r t) getY() int { return r.y }\n",
        )
        .unwrap();
    }

    #[tokio::test]
    async fn list_refactor_candidates_flags_possibly_pruned_for_unexported_only_candidates() {
        let dir = tmp_dir("refactor-candidates-pruned");
        write_unexported_extract_class_fixture(&dir);

        let server = KibitzerServer::new();
        let default_output = server
            .list_refactor_candidates(Parameters(refactor_req(&dir)))
            .await;
        let private_output = server
            .list_refactor_candidates(Parameters(ListRefactorCandidatesRequest {
                path: dir.display().to_string(),
                scope: None,
                include_private: true,
            }))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let default_json: serde_json::Value = serde_json::from_str(&default_output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{default_output}"));
        assert_eq!(
            default_json["candidates"].as_array().unwrap().len(),
            0,
            "got: {default_json}"
        );
        assert_eq!(default_json["possibly_pruned"], true, "got: {default_json}");

        let private_json: serde_json::Value = serde_json::from_str(&private_output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{private_output}"));
        assert_eq!(
            private_json["candidates"].as_array().unwrap().len(),
            1,
            "got: {private_json}"
        );
        assert_eq!(
            private_json["possibly_pruned"], false,
            "got: {private_json}"
        );
    }

    #[tokio::test]
    async fn list_refactor_candidates_returns_empty_array_for_zero_matches_not_error() {
        let dir = tmp_dir("refactor-candidates-empty");
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join(".kibitzer/inspect.json"), "{}").unwrap();
        std::fs::write(dir.join("go.mod"), "module fixture\ngo 1.21\n").unwrap();
        std::fs::write(dir.join("f.go"), "package fixture\n\nfunc A() {}\n").unwrap();

        let server = KibitzerServer::new();
        let output = server
            .list_refactor_candidates(Parameters(refactor_req(&dir)))
            .await;

        std::fs::remove_dir_all(&dir).ok();

        let json: serde_json::Value = serde_json::from_str(&output)
            .unwrap_or_else(|e| panic!("expected JSON: {e}\n{output}"));
        assert_eq!(
            json["candidates"].as_array().unwrap().len(),
            0,
            "got: {json}"
        );
    }

    /// Task 4.3.1c/d: `list_checks`/`run_checks` render a distinct, actionable signal for a
    /// plugin-backed check whose binary is missing, instead of raw shell noise a real
    /// command failure would look like.
    #[tokio::test]
    async fn run_checks_should_OmitCoveredFinding_When_InlineIgnoreAboveIt() {
        const FUNC: &str = "func f(b bool) {\n\tif b {\n\t\tprintln(\"x\", b)\n\t}\n}\n";
        let dir = tmp_dir("run-checks-inline");
        // `flag-argument` is opt-in for Go.
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{"checks": [{"name": "syntax-rules-go", "checker": "syntax-rules", "severity": "advisory", "scope": ["**/*.go"], "triggers": ["batch"], "options": {"enable_rules": ["flag-argument"]}}]}"#,
        )
        .unwrap();
        let report = |file: &str, source: String| {
            let path = dir.join(file);
            std::fs::write(&path, source).unwrap();
            let server = KibitzerServer::new();
            let req = RunChecksRequest {
                notes: None,
                config: None,
                file_path: path.display().to_string(),
                trigger: "batch".to_string(),
            };
            async move { server.run_checks(Parameters(req)).await }
        };
        let control = report("control.go", format!("package main\n\n{FUNC}")).await;
        let covered = report(
            "covered.go",
            format!(
                "package main\n\n// kibitzer:ignore flag-argument -- legacy api pinned\n{FUNC}"
            ),
        )
        .await;
        std::fs::remove_dir_all(&dir).ok();
        assert!(control.contains("[flag-argument]"), "got: {control}");
        assert!(!covered.contains("[flag-argument]"), "got: {covered}");
    }

    mod rust_coverage_list_tests {
        #![allow(non_snake_case)]

        use super::*;
        use crate::rust_parity::{Label, SECTION_HEADER};
        use crate::test_support::TempRepo;

        async fn list(repo: &TempRepo, language: Option<&str>, status: Option<&str>) -> String {
            KibitzerServer::new()
                .list_checks(Parameters(ListChecksRequest {
                    path: repo.root().display().to_string(),
                    config: None,
                    language: language.map(String::from),
                    status: status.map(String::from),
                }))
                .await
        }

        fn section_lines(out: &str) -> Vec<&str> {
            out.lines()
                .skip_while(|l| *l != SECTION_HEADER)
                .skip(1)
                .collect()
        }

        fn line_for<'a>(lines: &[&'a str], name: &str) -> &'a str {
            lines
                .iter()
                .copied()
                .find(|l| l.starts_with(&format!("{name}: ")))
                .unwrap_or_else(|| panic!("no line for {name}"))
        }

        #[tokio::test]
        async fn list_checks_should_ShowRustCoverage_When_RepoHasRsFile() {
            let repo = TempRepo::new("list-rs", &[("src/lib.rs", "pub fn f() {}\n")]);
            let out = list(&repo, None, None).await;
            let lines = section_lines(&out);
            assert!(line_for(&lines, "rust-file-size").starts_with("rust-file-size: Supported"));
            assert!(
                line_for(&lines, "go-blank-imports")
                    .starts_with("go-blank-imports: Not applicable for Rust (reason: ")
            );
            // No Planned check row remains (`affected` is a feature row, not a listed check).
            assert!(lines.iter().all(|l| !l.contains("Planned")), "{lines:?}");
            assert!(
                lines
                    .iter()
                    .all(|l| l.chars().count() <= 160 && l.is_ascii())
            );
        }

        #[tokio::test]
        async fn list_checks_should_MarkOptInOffByDefault_When_RustSiblingNotInDefaults() {
            // `ignored-error-rust` is not registered until Epic 4; `import-cycles` is the
            // registered opt-in row today.
            let repo = TempRepo::new("list-optin", &[("src/lib.rs", "pub fn f() {}\n")]);
            let out = list(&repo, None, None).await;
            let lines = section_lines(&out);
            let line = line_for(&lines, "import-cycles");
            assert!(
                line.starts_with("import-cycles: Opt-in (off by default)"),
                "{line}"
            );
            assert!(
                lines
                    .iter()
                    .any(|l| l.contains("docs/rust-parity.md#opt-in")),
                "{lines:?}"
            );
        }

        #[tokio::test]
        async fn list_checks_should_PrintEnableSnippetInline_When_CheckIsOffByDefault() {
            let repo = TempRepo::new("list-enable", &[("src/lib.rs", "pub fn f() {}\n")]);
            let out = list(&repo, None, None).await;
            let lines = section_lines(&out);
            assert!(
                line_for(&lines, "import-cycles")
                    .ends_with("(enable: kibitzer check enable import-cycles)")
            );
        }

        #[tokio::test]
        async fn list_checks_should_BeByteIdentical_When_NoRustOrOnlyVendoredRs() {
            let go = TempRepo::new("list-go", &[("main.go", "package main\n")]);
            let vendored = TempRepo::new(
                "list-vendored",
                &[
                    ("main.go", "package main\n"),
                    ("vendor/x/y.rs", "fn f() {}\n"),
                ],
            );
            for repo in [&go, &vendored] {
                let out = list(repo, None, None).await;
                assert!(!out.contains(SECTION_HEADER), "{out}");
                assert!(!out.contains("Not applicable for Rust"));
            }
            let forced = list(&go, Some("rust"), None).await;
            assert!(forced.contains(SECTION_HEADER));
        }

        #[tokio::test]
        async fn list_checks_should_FilterByStatus_When_StatusSlugGiven() {
            let repo = TempRepo::new("list-status", &[("src/lib.rs", "pub fn f() {}\n")]);
            for label in Label::ALL {
                let out = list(&repo, None, Some(label.slug())).await;
                for line in section_lines(&out) {
                    if line.starts_with("see ") || line == crate::rust_parity::PLANNED_LEGEND {
                        continue;
                    }
                    assert!(line.contains(&format!(": {}", label.as_str())), "{line}");
                }
            }
            let group = list(&repo, None, Some("opt-in")).await;
            assert!(group.contains("import-cycles: Opt-in (off by default)"));
            let bad = list(&repo, None, Some("nope")).await;
            assert!(bad.contains("error: unknown status \"nope\""), "{bad}");
        }
    }

    mod rust_run_note_tests {
        #![allow(non_snake_case)]
        use super::*;
        use crate::config::NotesMode;
        use crate::rust_parity::{NOTE_PREFIX, NOTE_ZERO_FINDINGS};
        use crate::test_support::TempRepo;

        const MAGIC: &str = "fn f() {\n    g(86400);\n    g(86400);\n    g(86400);\n}\n";

        /// `run_checks` loads the plugin registry from `$XDG_DATA_HOME`; pin it to an empty
        /// directory under the shared lock so a concurrent plugin test's registry (or the
        /// developer's real one) cannot add a `[skipped]` plugin line.
        #[allow(clippy::await_holding_lock)] // single-threaded test runtime; lock spans the run
        async fn run(repo: &TempRepo, rel: &str, notes: Option<NotesMode>) -> String {
            let _lock = crate::plugin::XDG_DATA_HOME_LOCK
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let xdg = tmp_dir("run-note-xdg");
            struct Restore(Option<String>);
            impl Drop for Restore {
                fn drop(&mut self) {
                    // SAFETY: runs while `_lock` (declared first, dropped last) is still held.
                    unsafe {
                        match &self.0 {
                            Some(v) => std::env::set_var("XDG_DATA_HOME", v),
                            None => std::env::remove_var("XDG_DATA_HOME"),
                        }
                    }
                }
            }
            let _restore = Restore(std::env::var("XDG_DATA_HOME").ok());
            // SAFETY: `_lock` serializes every test that touches this env var.
            unsafe { std::env::set_var("XDG_DATA_HOME", &xdg) };
            KibitzerServer::new()
                .run_checks(Parameters(RunChecksRequest {
                    file_path: repo.root().join(rel).display().to_string(),
                    trigger: "batch".into(),
                    config: None,
                    notes,
                }))
                .await
        }

        fn repo(rel: &str, src: &str) -> TempRepo {
            TempRepo::new("run-note", &[(rel, src), (".kibitzer/inspect.json", "{}")])
        }

        fn rust_notes(out: &str) -> Vec<&str> {
            out.lines().filter(|l| l.starts_with("note: ")).collect()
        }

        #[tokio::test]
        async fn run_checks_should_EmitOneSummaryLine_When_DefaultConfigHasPlannedAndNaChecks() {
            let r = repo("src/lib.rs", MAGIC);
            let out = run(&r, "src/lib.rs", None).await;
            let notes = rust_notes(&out);
            assert_eq!(notes.len(), 1, "{out}");
            assert!(notes[0].starts_with(NOTE_PREFIX) && notes[0].is_ascii());
            assert!(notes[0].contains("kibitzer check list --language rust"));
            assert!(out.contains("replace-magic-literal"), "{out}");
        }

        #[tokio::test]
        async fn run_checks_should_ListEveryNonSupportedCheck_When_NotesFull() {
            let r = repo("src/lib.rs", MAGIC);
            let out = run(&r, "src/lib.rs", Some(NotesMode::Full)).await;
            let notes = rust_notes(&out);
            assert!(notes.len() > 10, "{out}");
            assert_eq!(
                notes.iter().filter(|l| l.starts_with(NOTE_PREFIX)).count(),
                1
            );
            for name in ["go-blank-imports", "lcom", "import-cycles"] {
                assert!(
                    notes
                        .iter()
                        .any(|l| l.starts_with(&format!("note: {name}: "))),
                    "{name}"
                );
            }
        }

        #[tokio::test]
        async fn run_checks_should_EmitAffirmativeLine_When_ExplicitRunIsCleanOnRsFile() {
            let r = repo("src/lib.rs", "pub fn ok() {}\n");
            let out = run(&r, "src/lib.rs", None).await;
            assert!(out.starts_with("all checks passed"), "{out}");
            let notes = rust_notes(&out);
            assert_eq!(notes.len(), 1, "{out}");
            assert!(notes[0].contains(NOTE_ZERO_FINDINGS), "{out}");
        }

        #[tokio::test]
        async fn run_checks_should_StayByteIdentical_When_FileIsNotRustOrNotesOff() {
            let go = repo("main.go", "package main\n");
            assert_eq!(run(&go, "main.go", None).await, "all checks passed");
            let r = repo("src/lib.rs", MAGIC);
            let out = run(&r, "src/lib.rs", Some(NotesMode::Off)).await;
            assert!(rust_notes(&out).is_empty(), "{out}");
        }
    }

    mod defaults_note_tests {
        use super::*;

        const NOTE: &str = "note: no .kibitzer/inspect.json found; using built-in defaults";

        #[tokio::test]
        async fn list_checks_and_assessment_and_run_checks_note_defaults_when_no_config() {
            let dir = tmp_dir("defaults-note");
            let file = dir.join("a.md");
            std::fs::write(&file, "# t\n").unwrap();
            let server = KibitzerServer::new();

            let listed = server
                .list_checks(Parameters(ListChecksRequest {
                    language: None,
                    status: None,
                    config: None,
                    path: dir.display().to_string(),
                }))
                .await;
            let assessed = server
                .architecture_assessment(Parameters(ArchitectureAssessmentRequest {
                    config: None,
                    path: dir.display().to_string(),
                    scope: None,
                    include_diagram: false,
                }))
                .await;
            let ran = server
                .run_checks(Parameters(RunChecksRequest {
                    notes: None,
                    config: None,
                    file_path: file.display().to_string(),
                    trigger: "batch".into(),
                }))
                .await;
            std::fs::remove_dir_all(&dir).ok();

            for (tool, out) in [
                ("list_checks", listed),
                ("architecture_assessment", assessed),
                ("run_checks", ran),
            ] {
                assert!(
                    out.starts_with(NOTE),
                    "{tool} output should start with the note, got:\n{out}"
                );
            }
        }

        #[tokio::test]
        async fn explicit_config_param_suppresses_note_and_is_used() {
            let dir = tmp_dir("config-param-repo");
            let cfg_dir = tmp_dir("config-param-cfg");
            let cfg = cfg_dir.join("c.json");
            std::fs::write(
                &cfg,
                r#"{"checks": [{"name": "from-explicit-config", "checker": "primitive-obsession", "severity": "advisory"}]}"#,
            )
            .unwrap();

            let listed = KibitzerServer::new()
                .list_checks(Parameters(ListChecksRequest {
                    language: None,
                    status: None,
                    config: Some(cfg.display().to_string()),
                    path: dir.display().to_string(),
                }))
                .await;
            std::fs::remove_dir_all(&dir).ok();
            std::fs::remove_dir_all(&cfg_dir).ok();

            assert!(!listed.contains(NOTE), "got:\n{listed}");
            assert!(listed.contains("from-explicit-config"), "got:\n{listed}");
        }

        #[tokio::test]
        async fn bad_config_param_errors_instead_of_falling_back_to_defaults() {
            let dir = tmp_dir("bad-config-param");
            let file = dir.join("a.md");
            std::fs::write(&file, "# t\n").unwrap();
            let bad = dir.join("missing.json").display().to_string();
            let server = KibitzerServer::new();

            let listed = server
                .list_checks(Parameters(ListChecksRequest {
                    language: None,
                    status: None,
                    config: Some(bad.clone()),
                    path: dir.display().to_string(),
                }))
                .await;
            let assessed = server
                .architecture_assessment(Parameters(ArchitectureAssessmentRequest {
                    config: Some(bad.clone()),
                    path: dir.display().to_string(),
                    scope: None,
                    include_diagram: false,
                }))
                .await;
            let ran = server
                .run_checks(Parameters(RunChecksRequest {
                    notes: None,
                    config: Some(bad.clone()),
                    file_path: file.display().to_string(),
                    trigger: "batch".into(),
                }))
                .await;
            std::fs::remove_dir_all(&dir).ok();

            for (tool, out) in [
                ("list_checks", listed),
                ("architecture_assessment", assessed),
                ("run_checks", ran),
            ] {
                assert!(out.contains("error") && out.contains(&bad), "{tool}: {out}");
                assert!(
                    !out.contains(NOTE),
                    "{tool} must not fall back to defaults: {out}"
                );
            }
        }

        #[tokio::test]
        async fn no_note_when_a_local_config_exists() {
            let dir = tmp_dir("defaults-note-absent");
            std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
            std::fs::write(dir.join(".kibitzer/inspect.json"), "{}").unwrap();

            let listed = KibitzerServer::new()
                .list_checks(Parameters(ListChecksRequest {
                    language: None,
                    status: None,
                    config: None,
                    path: dir.display().to_string(),
                }))
                .await;
            std::fs::remove_dir_all(&dir).ok();

            assert!(!listed.contains(NOTE), "got:\n{listed}");
        }
    }

    mod plugin_missing_rendering_tests {
        use super::*;
        use crate::config::OutputFormat;
        use crate::plugin::{InstalledPlugin, PluginName, Registry};

        const PLUGIN_NAME: &str = "kibitzer-stub-plugin";

        /// Points `default_registry_path()` at a private temp dir, with `PLUGIN_NAME`
        /// registered but its binary absent, for as long as this guard is alive —
        /// serialized (via the held lock) against every other module
        /// (`plugin.rs`/`config.rs`/`check.rs`) that mutates `XDG_DATA_HOME`, and restored
        /// on drop even if the test panics.
        struct RegisteredMissingPlugin {
            _lock: std::sync::MutexGuard<'static, ()>,
            _xdg_dir: crate::test_dir::TestDir,
            previous_xdg_data_home: Option<String>,
        }

        impl RegisteredMissingPlugin {
            fn new() -> Self {
                // `.unwrap_or_else(|e| e.into_inner())`, not `.unwrap()`: an unrelated
                // test panicking while holding this lock (in this module or another)
                // must not poison it for every other test in the process.
                let lock = crate::plugin::XDG_DATA_HOME_LOCK
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let xdg_dir = tmp_dir("plugin-missing-xdg");
                let previous_xdg_data_home = std::env::var("XDG_DATA_HOME").ok();
                // SAFETY: the held `lock` serializes every test across modules that
                // touches this env var.
                unsafe {
                    std::env::set_var("XDG_DATA_HOME", &xdg_dir);
                }

                let plugin = InstalledPlugin {
                    name: PluginName::parse(PLUGIN_NAME).unwrap(),
                    version: "0.1.0".to_string(),
                    min_kibitzer_version: "0.1.0".to_string(),
                    sha256: "deadbeef".to_string(),
                    binary_path: xdg_dir.join("this-binary-does-not-exist"),
                    severity: Severity::Blocking,
                    scope: vec!["**/*".to_string()],
                    triggers: vec!["batch".to_string()],
                    output_format: OutputFormat::Sarif,
                };
                Registry::save(
                    &crate::plugin::default_registry_path(),
                    &Registry {
                        plugins: vec![plugin],
                    },
                )
                .unwrap();

                Self {
                    _lock: lock,
                    _xdg_dir: xdg_dir,
                    previous_xdg_data_home,
                }
            }
        }

        impl Drop for RegisteredMissingPlugin {
            fn drop(&mut self) {
                // SAFETY: still holding `_lock`.
                unsafe {
                    match &self.previous_xdg_data_home {
                        Some(value) => std::env::set_var("XDG_DATA_HOME", value),
                        None => std::env::remove_var("XDG_DATA_HOME"),
                    }
                }
            }
        }

        #[tokio::test]
        async fn list_checks_appends_plugin_not_installed_tag_when_binary_missing() {
            let _plugin = RegisteredMissingPlugin::new();
            let dir = tmp_dir("list-checks-plugin-missing");

            let output = KibitzerServer::new()
                .list_checks(Parameters(ListChecksRequest {
                    language: None,
                    status: None,
                    config: None,
                    path: dir.display().to_string(),
                }))
                .await;

            std::fs::remove_dir_all(&dir).ok();

            let plugin_line = output
                .lines()
                .find(|line| line.contains(PLUGIN_NAME))
                .unwrap_or_else(|| panic!("no line for {PLUGIN_NAME} in output:\n{output}"));
            assert!(
                plugin_line.contains("plugin=not-installed"),
                "got: {plugin_line}"
            );
        }

        #[tokio::test]
        async fn run_checks_renders_skipped_prefix_for_plugin_missing_result() {
            let _plugin = RegisteredMissingPlugin::new();
            let dir = tmp_dir("run-checks-plugin-missing");
            let file_path = dir.join("some-file.stub-only-extension");
            std::fs::write(&file_path, "irrelevant content").unwrap();

            let output = KibitzerServer::new()
                .run_checks(Parameters(RunChecksRequest {
                    notes: None,
                    config: None,
                    file_path: file_path.display().to_string(),
                    trigger: "batch".to_string(),
                }))
                .await;

            std::fs::remove_dir_all(&dir).ok();

            assert!(
                output.contains(&format!("[skipped] {PLUGIN_NAME}")),
                "got: {output}"
            );
            assert!(!output.contains("[Blocking]"), "got: {output}");
            assert!(!output.contains("[Advisory]"), "got: {output}");
        }
    }

    #[tokio::test]
    async fn parent_directory_opt_out_disables_write_tools() {
        let parent = tmp_dir("refactor-optout-parent");
        std::fs::create_dir_all(parent.join(".kibitzer")).unwrap();
        std::fs::write(
            parent.join(".kibitzer/inspect.json"),
            r#"{"allow_write_tools": false}"#,
        )
        .unwrap();
        let repo = parent.join("child");
        std::fs::create_dir_all(&repo).unwrap();
        let out = KibitzerServer::new()
            .apply_split_refactor(Parameters(PlanIdRequest {
                config: None,
                path: repo.display().to_string(),
                plan_id: "abc123".into(),
            }))
            .await;
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["code"], "write_tools_disabled", "{out}");
    }

    #[tokio::test]
    async fn refactor_tools_end_to_end_over_the_server() {
        use std::process::Command;
        let dir = tmp_dir("refactor-e2e");
        let w = |p: &str, c: &str| {
            let f = dir.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, c).unwrap();
        };
        w("go.mod", "module fixture\n\ngo 1.21\n");
        w(
            "a/x.go",
            "package a\n\nimport \"fixture/b\"\n\nfunc X() int { return b.B() }\n",
        );
        w("a/y.go", "package a\n\nfunc Y() int { return 1 }\n");
        w(
            "b/b.go",
            "package b\n\nimport \"fixture/a\"\n\nfunc B() int { return a.Y() }\n",
        );
        w(".kibitzer/inspect.json", r#"{"allow_write_tools": true}"#);
        for args in [
            vec!["init", "-q"],
            vec!["add", "-A"],
            vec!["commit", "-q", "-m", "init"],
        ] {
            let st = Command::new("git")
                .args([
                    "-c",
                    "user.name=t",
                    "-c",
                    "user.email=t@t",
                    "-c",
                    "commit.gpgsign=false",
                ])
                .args(&args)
                .current_dir(&dir)
                .status()
                .unwrap();
            assert!(st.success());
        }
        let path = dir.display().to_string();
        let server = KibitzerServer::new();
        let json = |out: String| -> serde_json::Value { serde_json::from_str(&out).unwrap() };

        let sug = json(
            server
                .suggest_refactors(Parameters(SuggestRefactorsRequest {
                    path: path.clone(),
                    scope: vec![],
                }))
                .await,
        );
        assert_eq!(sug["suggestions"][0]["package"], "fixture/a", "{sug}");

        let partition = vec![crate::refactor_split::PartitionGroup {
            name: "ypart".into(),
            symbols: vec!["Y".into()],
        }];
        let sim = json(
            server
                .simulate_split(Parameters(SimulateSplitRequest {
                    path: path.clone(),
                    package: "fixture/a".into(),
                    partition: partition.clone(),
                }))
                .await,
        );
        assert_eq!(sim["feasible"], true, "{sim}");

        let unsupported = json(
            server
                .plan_split_refactor(Parameters(PlanRefactorRequest {
                    path: path.clone(),
                    operation: "nope".into(),
                    args: serde_json::json!({}),
                }))
                .await,
        );
        assert_eq!(unsupported["code"], "unsupported");
        let bad_args = json(
            server
                .plan_split_refactor(Parameters(PlanRefactorRequest {
                    path: path.clone(),
                    operation: "split_package".into(),
                    args: serde_json::json!({"package": 1}),
                }))
                .await,
        );
        assert_eq!(bad_args["code"], "bad_args");

        let plan = json(
            server
                .plan_split_refactor(Parameters(PlanRefactorRequest {
                    path: path.clone(),
                    operation: "split_package".into(),
                    args: serde_json::json!({"package": "fixture/a", "partition": partition}),
                }))
                .await,
        );
        let id = plan["plan_id"].as_str().unwrap().to_string();
        assert!(!dir.join("a/ypart").exists(), "plan must not write");

        let req = || PlanIdRequest {
            config: None,
            path: path.clone(),
            plan_id: id.clone(),
        };
        let applied = json(server.apply_split_refactor(Parameters(req())).await);
        assert_eq!(applied["applied"], true, "{applied}");
        assert!(dir.join("a/ypart").exists());
        let verified = json(server.verify_refactor(Parameters(req())).await);
        assert!(verified.get("passed").is_some(), "{verified}");
        let reverted = json(server.revert_refactor(Parameters(req())).await);
        assert_eq!(reverted["reverted"], true, "{reverted}");
        assert!(!dir.join("a/ypart").exists(), "revert restores the tree");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn write_tools_are_inert_when_opted_out() {
        let dir = tmp_dir("refactor-optout");
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{"allow_write_tools": false}"#,
        )
        .unwrap();
        std::fs::write(dir.join("keep.txt"), "x").unwrap();
        let server = KibitzerServer::new();
        let out = server
            .apply_split_refactor(Parameters(PlanIdRequest {
                config: None,
                path: dir.display().to_string(),
                plan_id: "abc123".into(),
            }))
            .await;
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["code"], "write_tools_disabled", "{out}");
        assert!(v["error"].as_str().unwrap().contains("allow_write_tools"));
        assert_eq!(std::fs::read_to_string(dir.join("keep.txt")).unwrap(), "x");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            2,
            "no files created"
        );
    }

    fn empty_plan() -> crate::refactor::RefactorPlan {
        crate::refactor::RefactorPlan {
            id: "empty".into(),
            operation: crate::refactor::RefactorOperation {
                kind: crate::refactor::OperationKind::MoveFiles,
                source_package: "example.com/a".into(),
                target_package: "example.com/b".into(),
                files: vec![],
            },
            edits: vec![],
            verification_cmds: vec![],
            touched: vec![],
            warnings: vec![],
        }
    }

    async fn apply_refactor_code(config: Option<&str>) -> Option<String> {
        let dir = tmp_dir("apply-refactor-gate");
        if let Some(c) = config {
            std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
            std::fs::write(dir.join(".kibitzer/inspect.json"), c).unwrap();
        }
        let out = KibitzerServer::new()
            .apply_refactor(Parameters(ApplyRefactorRequest {
                config: None,
                path: dir.display().to_string(),
                plan: empty_plan(),
                allow_dirty: false,
            }))
            .await;
        std::fs::remove_dir_all(&dir).ok();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        v["code"].as_str().map(String::from)
    }

    #[tokio::test]
    #[allow(non_snake_case)]
    async fn apply_refactor_should_Refuse_When_ConfigSetsAllowWriteToolsFalse() {
        let code = apply_refactor_code(Some(r#"{"allow_write_tools": false}"#)).await;
        assert_eq!(code.as_deref(), Some("write_tools_disabled"));
    }

    async fn apply_refactor_with_explicit(explicit: &str, repo_config: Option<&str>) -> String {
        let dir = tmp_dir("apply-refactor-explicit");
        let cfg = dir.join("outside.json");
        std::fs::write(&cfg, explicit).unwrap();
        let repo = dir.join("repo");
        std::fs::create_dir_all(repo.join(".kibitzer")).unwrap();
        if let Some(c) = repo_config {
            std::fs::write(repo.join(".kibitzer/inspect.json"), c).unwrap();
        }
        let out = KibitzerServer::new()
            .apply_refactor(Parameters(ApplyRefactorRequest {
                path: repo.display().to_string(),
                plan: empty_plan(),
                config: Some(cfg.display().to_string()),
                allow_dirty: false,
            }))
            .await;
        std::fs::remove_dir_all(&dir).ok();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        v["code"].as_str().unwrap_or_default().to_string()
    }

    #[tokio::test]
    #[allow(non_snake_case)]
    async fn apply_refactor_should_Refuse_When_ExplicitConfigOptsOut() {
        let code = apply_refactor_with_explicit(r#"{"allow_write_tools": false}"#, None).await;
        assert_eq!(code, "write_tools_disabled");
    }

    #[tokio::test]
    #[allow(non_snake_case)]
    async fn apply_refactor_should_Refuse_When_ExplicitConfigIsUnreadable() {
        assert_eq!(
            apply_refactor_with_explicit("not json", None).await,
            "write_tools_disabled"
        );
    }

    #[tokio::test]
    #[allow(non_snake_case)]
    async fn apply_refactor_should_KeepWalkOptOut_When_ExplicitConfigEnablesWrites() {
        let code = apply_refactor_with_explicit(
            r#"{"allow_write_tools": true}"#,
            Some(r#"{"allow_write_tools": false}"#),
        )
        .await;
        assert_eq!(code, "write_tools_disabled");
    }

    #[tokio::test]
    #[allow(non_snake_case)]
    async fn apply_refactor_should_NotRefuse_When_ExplicitConfigDoesNotOptOut() {
        let code = apply_refactor_with_explicit("{}", None).await;
        assert_ne!(code, "write_tools_disabled");
    }

    /// Issue #208: the nearest config wins wholesale, so a nearer `.kibitzer` file without the
    /// key re-enables writes even when a legacy `.claude` file in the same dir opts out.
    #[tokio::test]
    #[allow(non_snake_case)]
    async fn apply_refactor_should_UseNewDirConfigOnly_When_LegacyConfigAlsoOptsOut() {
        let dir = tmp_dir("apply-refactor-shadow");
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(dir.join(".kibitzer/inspect.json"), "{}").unwrap();
        std::fs::write(
            dir.join(".claude/inspect.json"),
            r#"{"allow_write_tools": false}"#,
        )
        .unwrap();
        let out = KibitzerServer::new()
            .apply_refactor(Parameters(ApplyRefactorRequest {
                path: dir.display().to_string(),
                plan: empty_plan(),
                config: None,
                allow_dirty: false,
            }))
            .await;
        std::fs::remove_dir_all(&dir).ok();
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_ne!(v["code"], "write_tools_disabled", "{out}");
    }

    #[tokio::test]
    #[allow(non_snake_case)]
    async fn apply_refactor_should_NotRefuse_When_NoConfigOrKeyUnset() {
        for config in [None, Some("{}"), Some(r#"{"allow_write_tools": true}"#)] {
            let code = apply_refactor_code(config).await;
            assert_ne!(code.as_deref(), Some("write_tools_disabled"), "{config:?}");
        }
    }

    fn signed(mut plan: crate::refactor::RefactorPlan) -> crate::refactor::RefactorPlan {
        plan.id = String::new();
        plan.id =
            crate::refactor_core::sha256_hex(serde_json::to_string(&plan).unwrap().as_bytes());
        plan
    }

    #[tokio::test]
    #[allow(non_snake_case)]
    async fn write_root_should_StayAtGitRoot_When_AncestorHoldsTheConfig() {
        let parent = tmp_dir("write-root-ancestor");
        std::fs::create_dir_all(parent.join(".kibitzer")).unwrap();
        std::fs::write(parent.join(".kibitzer/inspect.json"), "{}").unwrap();
        let repo = parent.join("child");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        let mut plan = empty_plan();
        plan.touched = vec![crate::refactor::TouchedFile {
            path: parent.join("other/x.go"),
            sha256: "0".into(),
        }];
        let out = KibitzerServer::new()
            .apply_refactor(Parameters(ApplyRefactorRequest {
                config: None,
                path: repo.display().to_string(),
                plan: signed(plan),
                allow_dirty: false,
            }))
            .await;
        // Passed the integrity check and the opt-out gate; refused only because the root is
        // the child repo, not the ancestor that holds the config.
        assert!(out.contains("is outside the repository"), "{out}");
    }

    #[tokio::test]
    #[allow(non_snake_case)]
    async fn write_tools_should_Refuse_When_SubdirectoryConfigOptsOut() {
        let repo = tmp_dir("optout-subdir");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("sub/.kibitzer")).unwrap();
        std::fs::write(
            repo.join("sub/.kibitzer/inspect.json"),
            r#"{"allow_write_tools": false}"#,
        )
        .unwrap();
        let sub = repo.join("sub").display().to_string();
        let server = KibitzerServer::new();
        let applied = server
            .apply_refactor(Parameters(ApplyRefactorRequest {
                config: None,
                path: sub.clone(),
                plan: signed(empty_plan()),
                allow_dirty: false,
            }))
            .await;
        let reverted = server
            .revert_refactor(Parameters(PlanIdRequest {
                config: None,
                path: sub,
                plan_id: "abc123".into(),
            }))
            .await;
        for out in [applied, reverted] {
            assert!(out.contains("write_tools_disabled"), "{out}");
        }
    }

    #[tokio::test]
    #[allow(non_snake_case)]
    async fn write_tools_should_Refuse_When_PathIsSymlinkIntoOptedOutRepo() {
        let base = tmp_dir("optout-symlink");
        let repo = base.join("repoA");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        std::fs::create_dir_all(repo.join(".kibitzer")).unwrap();
        std::fs::write(
            repo.join(".kibitzer/inspect.json"),
            r#"{"allow_write_tools": false}"#,
        )
        .unwrap();
        let link = base.join("linkA");
        std::os::unix::fs::symlink(repo.join("sub"), &link).unwrap();
        let out = KibitzerServer::new()
            .revert_refactor(Parameters(PlanIdRequest {
                config: None,
                path: link.display().to_string(),
                plan_id: "abc123".into(),
            }))
            .await;
        assert!(out.contains("write_tools_disabled"), "{out}");
    }

    #[test]
    #[allow(non_snake_case)]
    fn absolute_existing_prefix_should_ResolveRelativeAndMissingTail() {
        let cwd = std::env::current_dir().unwrap().canonicalize().unwrap();
        assert_eq!(absolute_existing_prefix(Path::new(".")), cwd);
        assert_eq!(absolute_existing_prefix(Path::new("")), cwd);
        assert_eq!(
            absolute_existing_prefix(Path::new("no/such/x.go")),
            cwd.join("no/such/x.go")
        );
    }
}
