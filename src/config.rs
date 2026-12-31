use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const CONFIG_FILENAME: &str = "inspect.json";
/// Current config directory. Renamed from `.claude` (see `LEGACY_CONFIG_DIR`) because
/// that path collided with Claude Code's own `.claude/` directory (skills, settings,
/// hooks) — a repo's kibitzer config and its Claude Code config lived in the same
/// directory with no relation to each other.
pub const CONFIG_DIR: &str = ".kibitzer";
/// Deprecated config directory, still read as a fallback (with a one-time warning) when
/// `CONFIG_DIR` has no config — see `find_config`.
pub const LEGACY_CONFIG_DIR: &str = ".claude";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Blocking,
    Advisory,
}

/// A structured output shape kibitzer knows how to parse from a `command` check's
/// stdout, instead of only reading the process exit code. See `docs/output-formats.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    /// SARIF 2.1.0 (`https://sarifweb.azurewebsites.net/`) — the format most linters
    /// with a `--format sarif`/`--output-format sarif` flag already emit.
    Sarif,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct Check {
    pub name: String,
    /// Shell command to run. `{file}` is substituted with the triggering file path.
    ///
    /// When kibitzer knows which lines an edit actually touched (the Claude Code hook,
    /// not batch mode), a check can opt into diff-aware scoping two ways:
    ///
    /// - `{changed_lines}`: substituted with a comma-separated list of 1-indexed,
    ///   inclusive `start-end` ranges (e.g. `12-15,40-40`), or empty if no ranges are
    ///   known — pass this to a linter/tool that supports scoping its own scan to a
    ///   line range.
    /// - Automatic output filtering: if a check's command emits output lines in the
    ///   `{file}:{line}: message` convention (most linters do), kibitzer filters those
    ///   lines down to ones inside the changed ranges and recomputes pass/fail from
    ///   what survives — no command changes needed. Output that doesn't follow this
    ///   convention is left untouched (conservatively kept, so unrecognized output
    ///   can't be silently swallowed).
    ///
    /// Mutually exclusive with `checker`/`architecture_checker` — exactly one of the
    /// three must be set.
    #[serde(default)]
    pub command: Option<String>,
    /// Name of a natively implemented checker (looked up in `checker::registry()`) to
    /// run in-process instead of shelling out via `command`. Mutually exclusive with
    /// `command`/`architecture_checker`.
    #[serde(default)]
    pub checker: Option<String>,
    /// Name of a natively implemented whole-repo architecture checker (looked up in
    /// `architecture_checks::registry()`) that runs once per batch against the whole
    /// repo's import graph, instead of once per triggering file. Mutually exclusive
    /// with `command`/`checker`. `triggers` must be empty or `["batch"]` — rebuilding
    /// the import graph on every `PostToolUse` edit is too expensive.
    #[serde(default)]
    pub architecture_checker: Option<String>,
    pub severity: Severity,
    /// Glob patterns (supporting `**`) a file path must match for this check to apply.
    #[serde(default)]
    pub scope: Vec<String>,
    /// Which hook events / run triggers this check fires on (e.g. "PostToolUse", "batch").
    #[serde(default)]
    pub triggers: Vec<String>,
    /// Message shown to the agent alongside command output when the check fails.
    #[serde(default)]
    pub message: Option<String>,
    /// A structured shape kibitzer should parse from `command`'s stdout instead of
    /// treating the check as pure exit-code pass/fail. Requires `command` — native
    /// checkers already report structured findings. See `docs/output-formats.md`.
    #[serde(default)]
    pub output_format: Option<OutputFormat>,
    /// Free-form per-checker configuration, passed to `checker`'s `Checker::configure`
    /// at dispatch time. Shape is checker-specific — see each checker's own doc comment
    /// (e.g. `ai-vocabulary-density`'s `words`/`threshold`). Only meaningful alongside
    /// `checker`; a `command`/`architecture_checker` check takes its own parameters
    /// inline instead (`command`'s `{file}` substitution, `ArchitectureConfig` for
    /// `architecture_checker`).
    #[serde(default)]
    pub options: Option<serde_json::Value>,
}

/// How a [`Check`] is dispatched: once per triggering file, or once per whole-repo
/// batch invocation; and via a shell `command` or an in-process native checker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckKind {
    PerFileCommand,
    WholeRepoCommand,
    PerFileNative,
    WholeRepoNative,
}

impl Check {
    /// Which of the four dispatch shapes this check is.
    pub fn kind(&self) -> CheckKind {
        if self.architecture_checker.is_some() {
            return CheckKind::WholeRepoNative;
        }
        match (&self.command, &self.checker) {
            (Some(command), _) => {
                if command.contains("{file}") {
                    CheckKind::PerFileCommand
                } else {
                    CheckKind::WholeRepoCommand
                }
            }
            (None, Some(_)) => CheckKind::PerFileNative,
            (None, None) => CheckKind::PerFileNative,
        }
    }

    /// Whether this check is scoped to a single triggering file, as opposed to
    /// whole-repo (no `{file}` placeholder in `command`, a whole-repo `command`, or a
    /// whole-repo `architecture_checker`).
    pub fn is_per_file(&self) -> bool {
        matches!(
            self.kind(),
            CheckKind::PerFileCommand | CheckKind::PerFileNative
        )
    }
}

/// A named, glob-mapped set of graph-node/file-path identifiers — the unit
/// `DependencyRule`/`ContentRule`/`NamingRule` reference.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct Component {
    pub name: String,
    // Read by `component_of`/`ComponentDependencyChecker` starting Phase 1 — not yet
    // consumed outside tests, hence `#[allow(dead_code)]`.
    #[allow(dead_code)]
    #[serde(default)]
    pub paths: Vec<String>,
}

/// Per-component allow-list (`may_depend_on`) and/or deny-list (`deny_depend_on`) of
/// other component names. Deny wins when both apply to the same target.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct DependencyRule {
    pub component: String,
    #[serde(default)]
    pub may_depend_on: Option<Vec<String>>,
    #[serde(default)]
    pub deny_depend_on: Vec<String>,
}

/// Per-component allowed-declaration-kind list, e.g. "domain may only contain struct".
// Consumed by `ContentChecker` starting Phase 2 — not yet read outside tests.
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ContentRule {
    pub component: String,
    pub allowed_kinds: Vec<String>,
}

/// Per-component, per-`DeclKind` regex pattern a declaration's name must match. Consumed
/// by `declaration_checks::NamingChecker` (Story 3.1.1); `pattern` is validated as a
/// compilable regex at config-load time by `validate_naming_rule_patterns` below.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct NamingRule {
    pub component: String,
    pub kind: String,
    pub pattern: String,
}

/// Project-wide settings consumed by `architecture_checker`s that need more than the
/// import graph itself — currently just the declared layer order for `layering`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct ArchitectureConfig {
    /// Declared layers, highest-level first (e.g. `["handlers", "domain", "infra"]`).
    /// A package/module belongs to the first layer whose name matches one of its path
    /// segments exactly; packages matching no layer are ignored by `layering`. An import
    /// edge from a package in an earlier layer to one in a later layer is expected
    /// (higher layers depend on lower ones); an edge running the other way — a later
    /// layer reaching back into an earlier one — is flagged.
    ///
    /// `layers` desugars into `components`/`dependency_rules` via
    /// [`ArchitectureConfig::effective_components`]/[`ArchitectureConfig::effective_dependency_rules`]
    /// — declaring a component with the same name as a layer is a config-load error.
    #[serde(default)]
    pub layers: Vec<String>,
    /// Named components that `dependency_rules`/`content_rules`/`naming_rules` reference
    /// by name. See [`ArchitectureConfig::effective_components`] for how these combine
    /// with `layers`-desugared components.
    #[serde(default)]
    pub components: Vec<Component>,
    /// Per-component dependency allow/deny rules. See
    /// [`ArchitectureConfig::effective_dependency_rules`] for how these combine with
    /// `layers`-desugared rules.
    #[serde(default)]
    pub dependency_rules: Vec<DependencyRule>,
    /// Per-component allowed-declaration-kind rules.
    #[serde(default)]
    pub content_rules: Vec<ContentRule>,
    /// Per-component, per-kind naming pattern rules.
    #[serde(default)]
    pub naming_rules: Vec<NamingRule>,
    /// `(name, type)` parameter pairs `parameter-object` ignores when clustering — idiomatic
    /// boilerplate that recurs everywhere without signalling a missing type. Unset means
    /// `parameter_object::DEFAULT_SUPPRESSED_PAIRS` (`ctx context.Context`, `t *testing.T`, `b *testing.B`); set it
    /// (even to `[]`) to replace that default outright.
    #[serde(default)]
    pub parameter_object_suppress: Option<Vec<(String, String)>>,
    /// Type-node count above which `go-package-focus` skips type clustering and emits the
    /// file-level fallback instead. Unset means `go_package_focus::DEFAULT_MAX_TYPE_NODES` (60).
    #[serde(default)]
    pub go_package_focus_max_type_nodes: Option<usize>,
    /// Precomputed SCIP indexes (e.g. from `rust-analyzer scip`) that resolve call edges in
    /// the files they cover; relative to the repo root. See `docs/scip-overlay.md`.
    #[serde(default)]
    pub scip: Vec<String>,
    /// The resident architecture model; see [`ResidentConfig`].
    #[serde(flatten)]
    pub resident: ResidentConfig,
}

/// `architecture.*` keys of the resident model that answers MCP architecture queries from the
/// daemon. Off by default (ADR-004, D-1(a)); see `docs/arch-model-incremental.md`.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ResidentConfig {
    pub incremental: bool,
    /// Total heap budget for resident models, in MiB.
    pub resident_budget_mb: usize,
    /// A slot unused this long is dropped.
    pub resident_idle_minutes: u64,
    /// How long a query waits for a busy slot before using the batch path.
    pub query_deadline_ms: u64,
    pub warmup_concurrency: usize,
    /// After the early window, compare one update in this many with a full build (0: never).
    pub oracle_sample_every: usize,
    /// Every one of a slot's first this-many updates is compared with a full build.
    pub oracle_shadow_updates: usize,
    /// A sweep finding more than this fraction of files changed rebuilds in the background.
    pub sweep_bulk_fraction: f64,
    /// A slow walk for new files is skipped for this long while nothing shows a change
    /// (0: walk on every query).
    pub sweep_min_interval_ms: u64,
    /// No answer is served from a walk older than this.
    pub staleness_bound_ms: u64,
}

impl Default for ResidentConfig {
    fn default() -> Self {
        Self {
            incremental: false,
            resident_budget_mb: 2048,
            resident_idle_minutes: 30,
            query_deadline_ms: 500,
            warmup_concurrency: 1,
            oracle_sample_every: 100,
            oracle_shadow_updates: 50,
            sweep_bulk_fraction: 0.2,
            sweep_min_interval_ms: 5000,
            staleness_bound_ms: 15000,
        }
    }
}

/// Bail-out globs that apply only when Go is in scope (`affected`'s `--lang`/detection).
pub const GO_BAIL_OUT_GLOBS: &[&str] = &[
    "**/go.mod",
    "**/go.sum",
    "**/go.work",
    "**/go.work.sum",
    "**/vendor.mod",
    "**/vendor.sum",
];

/// Bail-out globs that apply only when Rust is in scope.
pub const RUST_BAIL_OUT_GLOBS: &[&str] = &[
    "**/Cargo.lock",
    "**/rust-toolchain",
    "**/rust-toolchain.toml",
    "**/.cargo/config.toml",
    "**/.cargo/config",
];

/// Language-neutral bail-out globs (codegen inputs both ecosystems consume).
pub const COMMON_BAIL_OUT_GLOBS: &[&str] = &["**/*.proto"];

/// Every hardcoded bail-out glob `affected` can check, on top of
/// `AffectedConfig::extra_bail_out_globs`; [`AffectedConfig::bail_out_globs_for`] narrows them
/// to the languages in scope. Each uses a `**/` prefix rather than a bare filename:
/// `glob.rs`'s `glob_to_regex` anchors every pattern with `^...$` and has no implicit
/// path-prefix wildcarding, so `"go.mod"` alone would only match a root-level file — missing
/// e.g. `tools/scanner/go.mod` in a multi-module repo.
#[cfg(test)]
pub fn default_bail_out_globs() -> Vec<String> {
    GO_BAIL_OUT_GLOBS
        .iter()
        .chain(COMMON_BAIL_OUT_GLOBS)
        .chain(RUST_BAIL_OUT_GLOBS)
        .map(|g| g.to_string())
        .collect()
}

/// `kibitzer architecture affected`'s repo-configurable blast-radius surface.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct AffectedConfig {
    /// Extra glob patterns (matched via `glob::matches_scope`, `**` supported) that
    /// trigger `affected`'s `__ALL__` bail-out sentinel, in addition to the hardcoded
    /// defaults (`**/*.proto`; `**/go.mod`/`**/go.sum`/`**/go.work`/`**/go.work.sum` and
    /// `**/vendor.mod`/`**/vendor.sum` when Go is in scope; the Rust
    /// `Cargo.lock`, toolchain and `.cargo/config*` files when Rust is) — never a
    /// replacement for them. Use this to protect repo-specific codegen inputs or build
    /// config `affected` can't otherwise know are unbounded-blast-radius (e.g.
    /// `"Makefile"`, `".golangci.yml"`). See [`AffectedConfig::bail_out_globs_for`].
    #[serde(default)]
    pub extra_bail_out_globs: Vec<String>,
}

impl AffectedConfig {
    /// The globs `affected` checks changed files against when Go and/or Rust is in scope:
    /// the language-neutral defaults, each in-scope language's manifest/lock/toolchain globs,
    /// and `extra_bail_out_globs` — additive, never replace-on-set, so a repo adding its own
    /// glob can never silently lose the protection it never re-typed. A Cargo.lock change in
    /// a Go-only repo (or go.sum in a Rust-only one) cannot affect what the tests cover.
    pub fn bail_out_globs_for(&self, go: bool, rust: bool) -> Vec<String> {
        let go_globs: &[&str] = if go { GO_BAIL_OUT_GLOBS } else { &[] };
        let rust_globs: &[&str] = if rust { RUST_BAIL_OUT_GLOBS } else { &[] };
        COMMON_BAIL_OUT_GLOBS
            .iter()
            .chain(go_globs)
            .chain(rust_globs)
            .map(|g| g.to_string())
            .chain(self.extra_bail_out_globs.iter().cloned())
            .collect()
    }
}

/// One `Component` per layer name, reproducing `layer_of()`'s "segment anywhere"
/// exact-match semantics as glob patterns: a bare segment match, a prefix match, a
/// suffix match, and an anywhere-nested match.
fn desugar_layers_to_components(layers: &[String]) -> Vec<Component> {
    layers
        .iter()
        .map(|layer| Component {
            name: layer.clone(),
            paths: vec![
                layer.clone(),
                format!("{layer}/**"),
                format!("**/{layer}"),
                format!("**/{layer}/**"),
            ],
        })
        .collect()
}

/// One `DependencyRule` per layer (not one per pair): a layer may depend on itself and
/// every layer declared after it, matching `layering`'s "higher layers depend on lower
/// ones" convention.
// Consumed by `effective_dependency_rules`, itself consumed by `ComponentDependencyChecker`
// starting Phase 1 — not yet called outside tests.
#[allow(dead_code)]
fn desugar_layers_to_rules(layers: &[String]) -> Vec<DependencyRule> {
    layers
        .iter()
        .enumerate()
        .map(|(i, layer)| DependencyRule {
            component: layer.clone(),
            may_depend_on: Some(layers[i..].to_vec()),
            deny_depend_on: vec![],
        })
        .collect()
}

impl ArchitectureConfig {
    /// Explicitly declared `components`, plus `layers` desugared into `Component`s —
    /// the backward-compat seam so every new checker gets `layers` support for free.
    pub fn effective_components(&self) -> Vec<Component> {
        self.components
            .iter()
            .cloned()
            .chain(desugar_layers_to_components(&self.layers))
            .collect()
    }

    /// Explicitly declared `dependency_rules`, plus `layers` desugared into
    /// `DependencyRule`s.
    // Consumed by `ComponentDependencyChecker` starting Phase 1 — not yet called
    // outside tests.
    #[allow(dead_code)]
    pub fn effective_dependency_rules(&self) -> Vec<DependencyRule> {
        self.dependency_rules
            .iter()
            .cloned()
            .chain(desugar_layers_to_rules(&self.layers))
            .collect()
    }
}

/// Resolves `node` to the name of the first component (in declaration order) whose
/// `paths` glob-matches it, mirroring `layer_of()`'s "first in declaration order"
/// resolution. Returns `None` if `node` matches no declared component — ignored,
/// matching `layer_of()`'s existing "no match = ignored" precedent.
// Consumed by `ComponentDependencyChecker`/`ContentChecker`/`NamingChecker` starting
// Phase 1 — not yet called outside tests.
#[allow(dead_code)]
pub fn component_of<'a>(node: &str, components: &'a [Component]) -> Option<&'a str> {
    components
        .iter()
        .find(|c| crate::glob::matches_scope(node, &c.paths))
        .map(|c| c.name.as_str())
}

/// Classic Levenshtein edit-distance DP, hand-rolled to avoid a new dependency for a
/// small, self-contained algorithm.
pub(crate) fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (a_len, b_len) = (a.len(), b.len());
    let mut dp = vec![vec![0usize; b_len + 1]; a_len + 1];
    for (i, row) in dp.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a_len {
        for j in 1..=b_len {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            dp[i][j] = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
        }
    }
    dp[a_len][b_len]
}

/// Every check name a config may legitimately mention: defaults, plugins, registered engines
/// and parity rows.
pub fn known_check_names() -> Vec<String> {
    let mut names: Vec<String> = default_checks().into_iter().map(|c| c.name).collect();
    names.extend(
        crate::plugin::registered_plugin_checks()
            .into_iter()
            .map(|c| c.name),
    );
    names.extend(crate::rust_parity::checker_rows().map(|(_, r)| r.name.to_string()));
    names.extend(
        crate::checker::registry()
            .iter()
            .map(|c| c.name().to_string()),
    );
    names.extend(
        crate::architecture_checks::registry()
            .iter()
            .map(|c| c.name().to_string()),
    );
    names.extend(
        crate::architecture_checks::model_registry()
            .iter()
            .map(|c| c.name().to_string()),
    );
    names.extend(
        crate::declaration_checks::registry()
            .iter()
            .map(|c| c.name().to_string()),
    );
    names.sort();
    names.dedup();
    names
}

/// The closest of `candidates` to `name` within edit distance 2.
pub(crate) fn nearest_name<'a>(name: &str, candidates: &'a [String]) -> Option<&'a str> {
    candidates
        .iter()
        .map(|k| (k.as_str(), levenshtein(name, k)))
        .filter(|(_, d)| *d <= 2)
        .min_by_key(|(_, d)| *d)
        .map(|(k, _)| k)
}

/// Warnings for top-level keys `Config` ignores. A misspelt opt-out such as `allow_write_tool`
/// would otherwise leave the feature it meant to disable on.
fn unknown_key_warnings(unknown: &[String], source: Option<&Path>) -> Vec<String> {
    let location = source.map_or_else(
        || ".kibitzer/inspect.json".to_string(),
        |p| p.display().to_string(),
    );
    let valid = valid_top_level_keys();
    unknown
        .iter()
        .map(|key| {
            let nearest = match key.strip_prefix("architecture.") {
                Some(nested) => nearest_name(nested, &valid_architecture_keys())
                    .map(|n| format!("architecture.{n}")),
                None => nearest_name(key, &valid).map(str::to_string),
            };
            let hint = nearest
                .map(|n| format!("; did you mean \"{n}\"?"))
                .unwrap_or_default();
            format!("warning: {location} has unknown key \"{key}\", which is ignored{hint}")
        })
        .collect()
}

/// Every top-level key `Config` accepts, taken from its schema so a new field can't be missed.
fn valid_top_level_keys() -> Vec<String> {
    let schema = serde_json::to_value(schemars::schema_for!(Config)).unwrap_or_default();
    schema["properties"]
        .as_object()
        .map(|p| p.keys().cloned().collect())
        .unwrap_or_default()
}

/// Every key of the `architecture` block, from the same schema (flattened fields included).
fn valid_architecture_keys() -> Vec<String> {
    let schema =
        serde_json::to_value(schemars::schema_for!(ArchitectureConfig)).unwrap_or_default();
    schema["properties"]
        .as_object()
        .map(|p| p.keys().cloned().collect())
        .unwrap_or_default()
}

/// Top-level and `architecture.*` keys of `raw` that `Config` doesn't define; `$schema` (editor
/// hint) is allowed.
fn find_unknown_keys(raw: &serde_json::Value) -> Vec<String> {
    let valid = valid_top_level_keys();
    let mut unknown: Vec<String> = raw
        .as_object()
        .map(|o| {
            o.keys()
                .filter(|k| *k != "$schema" && !valid.contains(k))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    if let Some(architecture) = raw.get("architecture").and_then(|a| a.as_object()) {
        let valid = valid_architecture_keys();
        unknown.extend(
            architecture
                .keys()
                .filter(|k| !valid.contains(k))
                .map(|k| format!("architecture.{k}")),
        );
    }
    unknown
}

/// `warning:` lines for check names in `config` that match nothing (policy item 8): a typo'd
/// `disabled` entry or `checker`/`architecture_checker` would otherwise be a silent no-op.
/// A `Planned` Rust sibling name is known-but-unbuilt and gets its own wording.
pub fn unknown_name_warnings(config: &Config) -> Vec<String> {
    name_warnings(config, &crate::rust_parity::planned_sibling_names())
}

fn name_warnings(config: &Config, planned: &[&str]) -> Vec<String> {
    let known = known_check_names();
    let mut named: Vec<&str> = config.disabled.iter().map(String::as_str).collect();
    for c in &config.checks {
        named.extend(c.checker.as_deref());
        named.extend(c.architecture_checker.as_deref());
    }
    let mut out: Vec<String> =
        unknown_key_warnings(&config.unknown_keys, config.source_path.as_deref());
    for name in named {
        let line = if known.iter().any(|k| k == name) {
            continue;
        } else if planned.contains(&name) {
            format!(
                "warning: .kibitzer/inspect.json names \"{name}\", which is planned for Rust (see {}) and not built yet; it has no effect",
                crate::rust_parity::planned_issue(name).unwrap_or("the Rust parity docs")
            )
        } else {
            let hint = nearest_name(name, &known)
                .map(|n| format!("; did you mean \"{n}\"?"))
                .unwrap_or_default();
            format!("warning: .kibitzer/inspect.json names unknown check \"{name}\"{hint}")
        };
        if !out.contains(&line) {
            out.push(line);
        }
    }
    out
}

/// Collects every component name referenced across `dependency_rules` (`component`,
/// `may_depend_on` entries, `deny_depend_on` entries), `content_rules`, and
/// `naming_rules`; bails on the first one not present in `effective_components()`,
/// with a Levenshtein-distance-≤2 suggestion when one exists.
fn validate_component_references(config: &Config, config_path: &Path) -> Result<()> {
    let components = config.architecture.effective_components();
    let known: Vec<&str> = components.iter().map(|c| c.name.as_str()).collect();

    let mut referenced: Vec<&str> = Vec::new();
    for rule in &config.architecture.dependency_rules {
        referenced.push(rule.component.as_str());
        if let Some(may) = &rule.may_depend_on {
            referenced.extend(may.iter().map(String::as_str));
        }
        referenced.extend(rule.deny_depend_on.iter().map(String::as_str));
    }
    for rule in &config.architecture.content_rules {
        referenced.push(rule.component.as_str());
    }
    for rule in &config.architecture.naming_rules {
        referenced.push(rule.component.as_str());
    }

    for name in referenced {
        if known.contains(&name) {
            continue;
        }
        let declared = known.join(", ");
        let suggestion = known
            .iter()
            .map(|k| (*k, levenshtein(name, k)))
            .filter(|(_, d)| *d <= 2)
            .min_by_key(|(_, d)| *d)
            .map(|(k, _)| k);
        match suggestion {
            Some(s) => anyhow::bail!(
                "{}: architecture rule references undefined component '{}' — declared \
                 components are: {} (did you mean '{}'?)",
                config_path.display(),
                name,
                declared,
                s
            ),
            None => anyhow::bail!(
                "{}: architecture rule references undefined component '{}' — declared \
                 components are: {}",
                config_path.display(),
                name,
                declared
            ),
        }
    }
    Ok(())
}

/// Task 3.1.1c: an invalid `NamingRule.pattern` regex is a config-load-time error, not a
/// runtime panic — matches `config.rs`'s existing fail-fast conventions (same as
/// `validate_component_references` above). `declaration_checks::NamingChecker` relies on
/// every pattern it sees at `check()` time already being compilable.
fn validate_naming_rule_patterns(config: &Config, config_path: &Path) -> Result<()> {
    for rule in &config.architecture.naming_rules {
        if let Err(err) = Regex::new(&rule.pattern) {
            anyhow::bail!(
                "{}: invalid naming rule pattern '{}' for component '{}' kind '{}': {}",
                config_path.display(),
                rule.pattern,
                rule.component,
                rule.kind,
                err
            );
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct Config {
    #[serde(default)]
    pub checks: Vec<Check>,
    #[serde(default)]
    pub architecture: ArchitectureConfig,
    /// `kibitzer architecture affected`'s repo-configurable bail-out surface. See
    /// [`AffectedConfig`].
    #[serde(default)]
    pub affected: AffectedConfig,
    /// Names of built-in default checks (`default_checks()`) to turn off for this repo.
    /// Has no effect on a check that isn't one of the defaults — just don't add it to
    /// `checks` in the first place. See docs/suppressing-checks.md.
    #[serde(default)]
    pub disabled: Vec<String>,
    /// Opt-out for the refactor write tools (`apply_refactor`, `apply_split_refactor`,
    /// `verify_refactor`, `revert_refactor`). On unless a found config sets this to `false`.
    #[serde(default)]
    pub allow_write_tools: Option<bool>,
    /// How much Rust coverage commentary a run prints: `off`, `summary` (default: one
    /// `note:` line) or `full` (one line per check that is not Supported for Rust). The
    /// `--notes` flag and the MCP `notes` parameter override it.
    #[serde(default)]
    pub notes: Option<NotesMode>,
    /// Top-level keys in the file that `Config` doesn't define (a typo like `allow_write_tool`),
    /// filled in by [`read_config`] and reported by [`unknown_name_warnings`].
    #[serde(skip)]
    #[schemars(skip)]
    pub unknown_keys: Vec<String>,
    /// The file [`read_config`] loaded, so warnings name the real path (legacy or `--config`).
    #[serde(skip)]
    #[schemars(skip)]
    pub source_path: Option<PathBuf>,
}

/// Verbosity of the Rust coverage notes (Story 1.8, policy item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum NotesMode {
    Off,
    #[default]
    Summary,
    Full,
}

impl std::str::FromStr for NotesMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "off" => Ok(NotesMode::Off),
            "summary" => Ok(NotesMode::Summary),
            "full" => Ok(NotesMode::Full),
            other => Err(format!(
                "unknown notes mode \"{other}\"; expected off, summary or full"
            )),
        }
    }
}

fn validate(config: &Config, config_path: &Path) -> Result<()> {
    for layer in &config.architecture.layers {
        if config
            .architecture
            .components
            .iter()
            .any(|c| &c.name == layer)
        {
            anyhow::bail!(
                "{}: component '{}' is declared both explicitly and via 'layers'",
                config_path.display(),
                layer
            );
        }
    }
    validate_component_references(config, config_path)?;
    validate_naming_rule_patterns(config, config_path)?;
    for check in &config.checks {
        let set_count = [
            check.command.is_some(),
            check.checker.is_some(),
            check.architecture_checker.is_some(),
        ]
        .into_iter()
        .filter(|set| *set)
        .count();
        if set_count > 1 {
            anyhow::bail!(
                "{}: check '{}' sets more than one of `command`/`checker`/`architecture_checker` \
                 — these are mutually exclusive",
                config_path.display(),
                check.name
            );
        }
        if set_count == 0 {
            anyhow::bail!(
                "{}: check '{}' sets none of `command`/`checker`/`architecture_checker` — \
                 exactly one is required",
                config_path.display(),
                check.name
            );
        }
        if let Some(checker_name) = &check.checker {
            match crate::checker::lookup(checker_name) {
                None => anyhow::bail!(
                    "{}: check '{}' references unknown checker '{}' — run `kibitzer check list` \
                     for available checkers",
                    config_path.display(),
                    check.name,
                    checker_name
                ),
                Some(checker) => {
                    if let Some(options) = &check.options {
                        checker.configure(options).with_context(|| {
                            format!(
                                "{}: check '{}' (checker '{}') has invalid `options`",
                                config_path.display(),
                                check.name,
                                checker_name
                            )
                        })?;
                    }
                }
            }
        } else if check.options.is_some() {
            anyhow::bail!(
                "{}: check '{}' sets `options` without `checker` — options only apply to \
                 native checkers",
                config_path.display(),
                check.name
            );
        }
        if let Some(arch_name) = &check.architecture_checker {
            if crate::check::lookup_any_architecture_checker(arch_name).is_none() {
                anyhow::bail!(
                    "{}: check '{}' references unknown architecture checker '{}'",
                    config_path.display(),
                    check.name,
                    arch_name
                );
            }
            if check.triggers.iter().any(|t| t != "batch") {
                anyhow::bail!(
                    "{}: check '{}' sets `architecture_checker` with a trigger other than \
                     `batch` — whole-repo architecture checks may only run in batch mode, \
                     never on a per-edit trigger like `PostToolUse`",
                    config_path.display(),
                    check.name
                );
            }
        }
        if check.output_format.is_some() && check.command.is_none() {
            anyhow::bail!(
                "{}: check '{}' sets `output_format` without `command` — structured output \
                 parsing only applies to shell-command checks",
                config_path.display(),
                check.name
            );
        }
    }
    Ok(())
}

pub(crate) fn start_dir(start: &Path) -> PathBuf {
    if start.is_dir() {
        start.to_path_buf()
    } else {
        start
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    }
}

/// Walk upward from `start` looking for a `.git` entry (a directory for a normal clone, a
/// file for a worktree), falling back to `start`'s own directory when neither is found
/// anywhere above it. Unlike `find_config`, this never fails to produce a root — architecture
/// queries (`list_architecture_symbols`, `get_architecture_node`, call-graph traversal) only
/// need *a* directory to walk for source files, not a real `.kibitzer/inspect.json`.
pub fn find_repo_root(start: &Path) -> PathBuf {
    let start = start_dir(start);
    let mut dir = start.clone();
    loop {
        if dir.join(".git").exists() {
            return dir;
        }
        match dir.parent() {
            Some(parent) => dir = parent.to_path_buf(),
            None => return start,
        }
    }
}

/// Resolve the config file kibitzer would read for a directory that stands in as a repo
/// root. Three cases:
///
/// - Both `CONFIG_DIR` and `LEGACY_CONFIG_DIR` have a config file: `CONFIG_DIR`'s is used
///   and `LEGACY_CONFIG_DIR`'s is ignored *entirely* — the two are never merged — with a
///   one-time warning per process, since a check that only exists in the shadowed legacy
///   file would otherwise silently stop firing.
/// - Only `LEGACY_CONFIG_DIR` has one: it's used, with a one-time deprecation warning.
/// - Neither exists: returns the `CONFIG_DIR` path anyway (even though nothing is there
///   yet), since that's where a new config belongs — never `LEGACY_CONFIG_DIR`.
///
/// Doesn't require either file to exist — callers that only need a cache/fingerprint path
/// (`daemon.rs`) can use the result unconditionally once `find_config`/`find_effective_config`
/// has already resolved `dir`.
pub fn resolve_config_path(dir: &Path) -> PathBuf {
    let current = dir.join(CONFIG_DIR).join(CONFIG_FILENAME);
    let legacy = dir.join(LEGACY_CONFIG_DIR).join(CONFIG_FILENAME);
    if current.is_file() {
        if legacy.is_file() {
            warn_legacy_shadowed_once(&legacy);
        }
        return current;
    }
    if legacy.is_file() {
        warn_deprecated_config_dir_once(&legacy);
        return legacy;
    }
    current
}

static WARNED_DEPRECATED_CONFIG_DIR: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static WARNED_LEGACY_SHADOWED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// True the first time this is called for a given `flag`, false every time after —
/// extracted from the two `warn_*_once` functions below so the "fires exactly once"
/// logic is testable with a local `AtomicBool` instead of the process-global statics
/// (which can only ever fire once across a whole `cargo test` binary).
fn should_warn_once(flag: &std::sync::atomic::AtomicBool) -> bool {
    !flag.swap(true, std::sync::atomic::Ordering::Relaxed)
}

/// Emits the "`.claude/inspect.json` is deprecated" notice at most once per process —
/// `resolve_config_path` is called on every check run in the daemon's lifetime, and this
/// keeps a long-running daemon from repeating the warning on every request.
fn warn_deprecated_config_dir_once(legacy_path: &Path) {
    if should_warn_once(&WARNED_DEPRECATED_CONFIG_DIR) {
        eprintln!(
            "[kibitzer] {} is deprecated; move it to {}/{} (see docs/getting-started.md)",
            legacy_path.display(),
            CONFIG_DIR,
            CONFIG_FILENAME
        );
    }
}

/// Warns that `legacy_path` is present but being fully ignored — `CONFIG_DIR` takes
/// priority wholesale, its content is never merged with the legacy file's (see
/// `resolve_config_path`'s doc comment).
fn warn_legacy_shadowed_once(legacy_path: &Path) {
    if should_warn_once(&WARNED_LEGACY_SHADOWED) {
        eprintln!(
            "[kibitzer] {} is ignored — {}/{} takes priority and its contents are not merged \
             with the legacy file (see docs/getting-started.md)",
            legacy_path.display(),
            CONFIG_DIR,
            CONFIG_FILENAME
        );
    }
}

/// Walk upward from `start` looking for `.kibitzer/inspect.json` (falling back to the
/// deprecated `.claude/inspect.json` at each directory level — see `LEGACY_CONFIG_DIR`),
/// returning the parsed config and the directory it was found in (the repo root, by
/// convention). Returns `None` when neither exists anywhere above `start` — this is the
/// raw lookup; most callers that actually run checks want `find_effective_config`
/// instead, which never returns "nothing to do" (see its doc comment for why).
pub fn find_config(start: &Path) -> Result<Option<(Config, PathBuf)>> {
    let mut dir = start_dir(start);

    loop {
        let candidate = resolve_config_path(&dir);
        if candidate.is_file() {
            return Ok(Some((read_config(&candidate)?, dir)));
        }
        match dir.parent() {
            Some(parent) => dir = parent.to_path_buf(),
            None => return Ok(None),
        }
    }
}

/// Reads, parses and validates exactly the config file at `path` — no walk, no fallback.
/// Shared by the upward walk and `--config` so both report the same diagnostics.
pub fn read_config(path: &Path) -> Result<Config> {
    let raw =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut config: Config = serde_json::from_str(&raw).with_context(|| {
        format!(
            "parsing {} (kibitzer {}, resolved from {})",
            path.display(),
            env!("CARGO_PKG_VERSION"),
            std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "<unknown>".to_string())
        )
    })?;
    config.unknown_keys = serde_json::from_str(&raw)
        .map(|v| find_unknown_keys(&v))
        .unwrap_or_default();
    config.source_path = Some(path.to_path_buf());
    validate(&config, path)?;
    Ok(config)
}

/// The config file path `find_config(start)` will read, or the `CONFIG_DIR` path under `start`
/// when none exists. Never reads the file, so a caller can fingerprint it before the first read.
pub fn locate_config_path(start: &Path) -> PathBuf {
    let first = start_dir(start);
    let mut dir = first.clone();
    loop {
        let candidate = resolve_config_path(&dir);
        if candidate.is_file() {
            return candidate;
        }
        match dir.parent() {
            Some(parent) => dir = parent.to_path_buf(),
            None => return resolve_config_path(&first),
        }
    }
}

/// One `checker`-based `Check` running on `PostToolUse`+`batch`+[`crate::task_stop::TRIGGER`],
/// the shape every per-file entry in `default_checks()` shares. The `Stop`-trigger opt-in
/// closes a gap `PostToolUse`'s diff-scoping leaves open: a per-edit check only sees the
/// lines one specific edit touched, so a finding whose location doesn't overlap that edit
/// (e.g. a file-size threshold crossed by an earlier edit in the same file/task) can be
/// silently dropped. Re-running unscoped once per task via `Stop` closes that gap.
fn native_check(name: &str, severity: Severity, scope: &[&str]) -> Check {
    Check {
        name: name.to_string(),
        command: None,
        checker: Some(name.to_string()),
        architecture_checker: None,
        severity,
        scope: scope.iter().map(|s| s.to_string()).collect(),
        triggers: vec![
            "PostToolUse".to_string(),
            "batch".to_string(),
            crate::task_stop::TRIGGER.to_string(),
        ],
        message: None,
        output_format: None,
        options: None,
    }
}

/// One `architecture_checker`-based `Check` running batch-only, for a whole-repo default
/// that needs no project-specific setup — `architecture_checker` checks can't run under
/// any other trigger (see `validate` below), so they're inherently cheap regardless of
/// edit frequency.
fn whole_repo_check(name: &str, architecture_checker: &str) -> Check {
    Check {
        name: name.to_string(),
        command: None,
        checker: None,
        architecture_checker: Some(architecture_checker.to_string()),
        severity: Severity::Advisory,
        scope: vec![],
        triggers: vec!["batch".to_string()],
        message: None,
        output_format: None,
        options: None,
    }
}

/// The built-in catalog that runs everywhere by default, pylint-style — no
/// `.kibitzer/inspect.json` required. Every native per-file checker that doesn't need
/// repo-specific setup (an architecture model, a `command` a project must supply): this
/// repo's own non-dogfood check list, plus the `comment-quality-<lang>` family
/// (`src/comment_quality.rs`) added once it landed. A local `.kibitzer/inspect.json`
/// overlays these via `merge_checks`: `disabled` turns a default off by name, and a
/// `checks` entry reusing a default's `name` replaces it outright. See
/// docs/suppressing-checks.md.
///
/// Split into one function per checker family (below) rather than a single flat
/// `vec![...]`: two unrelated checker-adding PRs each appending near the end of one
/// big literal is exactly what produced a real merge conflict here between the Java
/// exception-handling checkers and `099d9d7` ("Additional gaps from #38's original
/// proposal", #85, which added `go-type-switch-density`) landing concurrently
/// (2026-09-18) — see `checker::CheckerFactory`'s doc comment for the matching
/// `checker.rs`/`main.rs` half of that conflict. Grouping by family doesn't eliminate
/// conflicts between two PRs adding to the *same* family, but it does mean unrelated
/// families (a new Go checker vs. a new file-size language) no longer collide.
pub fn default_checks() -> Vec<Check> {
    assemble_default_checks(rust_checks())
}

fn assemble_default_checks(rust: Vec<Check>) -> Vec<Check> {
    core_checks()
        .into_iter()
        .chain(hierarchy_checks())
        .chain(go_exception_checks())
        .chain(java_exception_checks())
        .chain(file_size_checks())
        .chain(syntax_rules_checks())
        .chain(comment_quality_checks())
        .chain(prose_checks())
        .chain(claude_kb_checks())
        .chain(rust)
        .chain(api_compat_checks())
        .chain(empty_stub_checks())
        .collect()
}

/// Defaults that run only part of a checker: the rest stays opt-in under the same name, so
/// `check enable` still writes a full entry that replaces this one.
pub(crate) const NARROWED_DEFAULTS: &[&str] = &["test-no-assertion-go"];

/// The one part of the test-quality checks that passed the promotion rule
/// (`docs/test-effectiveness.md`): Go tests with an empty or TODO-only body.
fn empty_stub_checks() -> Vec<Check> {
    let option = crate::checkers::test_no_assertion::OPT_EMPTY_STUB;
    vec![Check {
        options: Some(serde_json::json!({ option: true })),
        ..native_check(
            "test-no-assertion-go",
            Severity::Advisory,
            &["**/*_test.go"],
        )
    }]
}

/// Authoring checks for Claude Code's own `.claude/{skills,agents,commands}` trees
/// (docs/claude-skill-checks.md). All Advisory: a finding mixes lint-claude-kb's error and
/// warn tiers, and a `Check` carries one severity. The dangling-symlink check is
/// batch-only so its findings land on the symlink path, not on whichever `.md` was edited.
fn claude_kb_checks() -> Vec<Check> {
    let scope = &["**/.claude/**/*.md"];
    let link_scope = &[
        "**/.claude/skills/**",
        "**/.claude/agents/**",
        "**/.claude/commands/**",
    ];
    vec![
        native_check("claude-skill-frontmatter", Severity::Advisory, scope),
        native_check("claude-skill-xref", Severity::Advisory, scope),
        Check {
            triggers: vec!["batch".to_string()],
            ..native_check(
                "claude-skill-dangling-symlink",
                Severity::Advisory,
                link_scope,
            )
        },
    ]
}

/// Mechanical markdown-prose checks. `ai-vocabulary-density`, `filler-phrase-density`,
/// `formulaic-ai-openers`, `sentence-length-uniformity`, `em-dash-overuse`, and
/// `hollow-qualifier-phrasing` are registered (via `inventory::submit!` in their own
/// modules, so `kibitzer check native <name>`/an explicit `.kibitzer/inspect.json` entry can
/// still reach them) but deliberately NOT included here: each carries a real risk of
/// flagging legitimate domain/technical writing, so they're opt-in per repo rather than
/// on by default.
///
/// `sentence-length-uniformity` was originally wired in here as purely structural (word
/// counts only, no word lists) — backtesting against kubernetes/website found it flagging
/// a deliberately parallel enumeration ("Signers must not... Signers should... Signers
/// should...") with "vary sentence length," which would have actively broken the
/// intentional parallelism. Moved to opt-in alongside the others once that counter-example
/// showed the false-positive risk wasn't actually lower than the word-list-based checks.
fn prose_checks() -> Vec<Check> {
    vec![
        native_check(
            "repetitive-sentence-structure",
            Severity::Advisory,
            &["**/*.md"],
        ),
        native_check("missing-paragraph-break", Severity::Advisory, &["**/*.md"]),
    ]
}

/// Static test-quality checks, one `Check` per language instance. Registered (via
/// `inventory::submit!`) and reachable by name, but deliberately NOT chained into
/// [`default_checks`]: no language passed the owner's per-language promotion rule
/// (`docs/test-no-assertion-promotion.md`). The Go `empty-stub` subset is the exception, see
/// [`empty_stub_checks`]. `test-tautology-<lang>` and `test-mock-only-<lang>`
/// join here when those checkers land.
// Nothing chains this by design; tests and `kibitzer check enable` are its callers.
#[allow(dead_code)]
pub fn test_quality_checks() -> Vec<Check> {
    vec![
        native_check("test-no-assertion-go", Severity::Advisory, &["**/*.go"]),
        native_check(
            "test-no-assertion-typescript",
            Severity::Advisory,
            &["**/*.ts"],
        ),
        native_check(
            "test-no-assertion-javascript",
            Severity::Advisory,
            &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"],
        ),
        native_check("test-no-assertion-python", Severity::Advisory, &["**/*.py"]),
        native_check("test-no-assertion-java", Severity::Advisory, &["**/*.java"]),
        native_check("test-no-assertion-kotlin", Severity::Advisory, &["**/*.kt"]),
    ]
}

/// Cap on test-quality findings per file in hook mode. Unset (gate G1 was dropped, see
/// `docs/test-no-assertion-promotion.md`; UX-H9): no collapsing happens while this is `None`.
pub fn test_quality_hook_cap() -> Option<usize> {
    None
}

fn core_checks() -> Vec<Check> {
    let inline_ignore_scope = crate::checkers::inline_ignore::scope_globs();
    let inline_ignore_scope: Vec<&str> = inline_ignore_scope.iter().map(String::as_str).collect();
    vec![
        native_check(
            crate::checkers::inline_ignore::NAME,
            Severity::Advisory,
            &inline_ignore_scope,
        ),
        Check {
            message: Some("broken markdown link/anchor".to_string()),
            ..native_check("markdown-link-integrity", Severity::Blocking, &["**/*.md"])
        },
        native_check("primitive-obsession", Severity::Advisory, &["**/*.go"]),
        native_check("file-complexity", Severity::Advisory, &["**/*.go"]),
        native_check(
            "duplicate-code",
            Severity::Advisory,
            &[
                "**/*.go",
                "**/*.ts",
                "**/*.tsx",
                "**/*.js",
                "**/*.jsx",
                "**/*.py",
                "**/*.java",
                "**/*.kt",
                "**/*.rs",
                "**/*.sh",
                "**/*.bash",
            ],
        ),
        native_check(
            "duplicate-code-cross-file",
            Severity::Advisory,
            &[
                "**/*.go",
                "**/*.ts",
                "**/*.tsx",
                "**/*.js",
                "**/*.jsx",
                "**/*.py",
                "**/*.java",
                "**/*.kt",
                "**/*.rs",
                "**/*.sh",
                "**/*.bash",
                // Vendored web-platform-tests, by servo/deno layout (94% of servo's findings,
                // none actionable); a project's own `tests/wpt` stays in scope.
                "!**/tests/wpt/tests/**",
                "!**/tests/wpt/mozilla/tests/**",
                "!**/tests/wpt/webgl/**",
                "!**/tests/wpt/webgpu/**",
                "!**/tests/wpt/suite/**",
            ],
        ),
    ]
}

/// Language-agnostic type-hierarchy architecture checks (docs/hierarchy-cleanup-checks.md).
/// Python is excluded until its hierarchy checks have measured evidence (T3.6h): its class
/// edges feed the model, but no default finding may be anchored in a `.py` file. Java and
/// Kotlin are excluded per check in `hierarchy_scope` until T3.6g's evidence.
pub(crate) fn hierarchy_checks() -> Vec<Check> {
    [
        "remove-subclass",
        "extract-superclass",
        "collapse-hierarchy",
        "push-down-method",
        "push-down-field",
        "pull-up-method",
        "pull-up-constructor-body",
        "pull-up-field",
    ]
    .into_iter()
    .map(|name| Check {
        scope: hierarchy_scope(name),
        ..whole_repo_check(name, name)
    })
    .collect()
}

/// TS/JS and Java/Kotlin field data (T3.2b, T3.2d) makes the field consumers fire on a
/// language nobody has measured them on; a corpus task lifts this exclusion. `extract-superclass`
/// (T3.6c) reads the same data.
fn hierarchy_scope(name: &str) -> Vec<String> {
    let mut scope = vec!["!**/*.py".to_string()];
    use crate::checker::Language;
    let excluded: &[Language] = match name {
        "pull-up-field" | "push-down-field" | "extract-superclass" => &[
            Language::TypeScript,
            Language::Tsx,
            Language::JavaScript,
            Language::Java,
            Language::Kotlin,
        ],
        // Java and Kotlin call edges (T3.3d, T3.3e) make this fire on them unmeasured.
        "push-down-method" => &[Language::Java, Language::Kotlin],
        // The extractor now emits `is_constant_return` for Java and Kotlin (T3.6g), and the
        // check's old hard-coded JVM skip is this exclusion (85-100% FP on cassandra, with
        // no `abstract` bit in the model to tell template-method overrides apart).
        "remove-subclass" | "collapse-hierarchy" => &[Language::Java, Language::Kotlin],
        _ => &[],
    };
    for language in excluded {
        scope.extend(language.extensions().iter().map(|e| format!("!**/*.{e}")));
    }
    scope
}

/// Rust-specific and Rust-ported checks (docs/rust-parity.md).
fn rust_checks() -> Vec<Check> {
    vec![
        native_check("file-complexity-rust", Severity::Advisory, &["**/*.rs"]),
        native_check("rust-ignored-error", Severity::Advisory, &["**/*.rs"]),
        native_check("sentinel-return-rust", Severity::Advisory, &["**/*.rs"]),
        whole_repo_check("feature-envy-rust", "feature-envy-rust"),
        native_check(
            "bulk-fetch-linear-scan-rust",
            Severity::Advisory,
            &["**/*.rs"],
        ),
        whole_repo_check("remove-setting-method-rust", "remove-setting-method-rust"),
        whole_repo_check("remove-middle-man-rust", "remove-middle-man-rust"),
        whole_repo_check("isp-fat-interface-rust", "isp-fat-interface-rust"),
        // Rust only: the scope drops the Go arm of the shared `god-class` name (its findings are
        // anchored to `.go` files), which stays opt-in. Evidence:
        // docs/god-class-false-positives.md.
        Check {
            scope: vec!["**/*.rs".to_string()],
            ..whole_repo_check("god-class", "god-class")
        },
        // On by default after the hand-built evidence in
        // docs/single-call-site-delegation-false-positives.md.
        Check {
            scope: vec!["**/*.rs".to_string()],
            ..whole_repo_check(
                "single-call-site-delegation-rust",
                "single-call-site-delegation-rust",
            )
        },
    ]
}

/// Advisory public-API compatibility checks (docs/api-compat-check.md), one per language
/// that `api_compat::default_registered` admits (supported and not opt-in).
fn api_compat_checks() -> Vec<Check> {
    api_compat_checks_with(crate::api_compat::opt_in_languages())
}

fn api_compat_checks_with(opt_in: &[crate::checker::Language]) -> Vec<Check> {
    crate::api_compat::CHECK_SPEC
        .into_iter()
        .filter(|(_, lang, _)| crate::api_compat::default_registered_with(*lang, opt_in))
        .map(|(name, _, globs)| {
            let scope: Vec<&str> = globs
                .iter()
                .copied()
                .chain(["!**/vendor/**", "!**/node_modules/**"])
                .collect();
            native_check(name, Severity::Advisory, &scope)
        })
        .collect()
}

fn go_exception_checks() -> Vec<Check> {
    vec![
        native_check("go-blank-imports", Severity::Advisory, &["**/*.go"]),
        native_check("go-ignored-error", Severity::Advisory, &["**/*.go"]),
        native_check("go-error-context", Severity::Advisory, &["**/*.go"]),
        native_check("go-type-switch-density", Severity::Advisory, &["**/*.go"]),
        native_check(
            "introduce-special-case",
            Severity::Advisory,
            &["**/*.go", "!**/vendor/**"],
        ),
        native_check(
            "go-encapsulate-collection",
            Severity::Advisory,
            &["**/*.go"],
        ),
        whole_repo_check("go-encapsulate-variable", "encapsulate-variable"),
        whole_repo_check("go-type-switch-clustering", "go-type-switch-clustering"),
        native_check(
            "go-bulk-fetch-linear-scan",
            Severity::Advisory,
            &["**/*.go"],
        ),
        native_check(
            "go-table-driven-test-candidate",
            Severity::Advisory,
            &["**/*_test.go"],
        ),
    ]
}

fn java_exception_checks() -> Vec<Check> {
    vec![
        // java-ignored-error is opt-in too (docs/java-ignored-error-false-positives.md).
        native_check("java-error-context", Severity::Advisory, &["**/*.java"]),
        // java-swallowed-interrupt and java-lost-exception-cause are opt-in: an independent
        // labeler's sample exceeded the 40% false-positive bar (docs/java-*-false-positives.md).
        native_check(
            "sentinel-return-java",
            Severity::Advisory,
            &["**/*.java", "!**/test/**"],
        ),
        native_check(
            "sentinel-return-kotlin",
            Severity::Advisory,
            &["**/*.kt", "**/*.kts", "!**/test/**"],
        ),
        native_check(
            "sentinel-return-javascript",
            Severity::Advisory,
            &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"],
        ),
        // sentinel-return-typescript / -python are opt-in: their backtests
        // exceeded the 40% false-positive bar (docs/sentinel-return-false-positives.md).
    ]
}

fn file_size_checks() -> Vec<Check> {
    vec![
        native_check("go-file-size", Severity::Advisory, &["**/*.go"]),
        whole_repo_check("go-package-size", "package-size"),
        // Hook-only twin of the batch `go-package-size`: an architecture checker cannot run
        // on PostToolUse, and under its own name the two would collide in `default_checks()`.
        Check {
            triggers: vec!["PostToolUse".to_string()],
            ..native_check("go-package-size-hook", Severity::Advisory, &["**/*.go"])
        },
        whole_repo_check("parameter-object", "parameter-object"),
        native_check("typescript-file-size", Severity::Advisory, &["**/*.ts"]),
        native_check("tsx-file-size", Severity::Advisory, &["**/*.tsx"]),
        native_check(
            "javascript-file-size",
            Severity::Advisory,
            &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"],
        ),
        native_check("python-file-size", Severity::Advisory, &["**/*.py"]),
        native_check("java-file-size", Severity::Advisory, &["**/*.java"]),
        native_check(
            "kotlin-file-size",
            Severity::Advisory,
            &["**/*.kt", "**/*.kts"],
        ),
        native_check("rust-file-size", Severity::Advisory, &["**/*.rs"]),
        native_check(
            "bash-file-size",
            Severity::Advisory,
            &["**/*.sh", "**/*.bash"],
        ),
    ]
}

fn syntax_rules_checks() -> Vec<Check> {
    vec![
        Check {
            checker: Some("syntax-rules".to_string()),
            ..native_check("syntax-rules-go", Severity::Advisory, &["**/*.go"])
        },
        native_check("syntax-rules-typescript", Severity::Advisory, &["**/*.ts"]),
        native_check("syntax-rules-tsx", Severity::Advisory, &["**/*.tsx"]),
        native_check(
            "syntax-rules-javascript",
            Severity::Advisory,
            &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"],
        ),
        native_check("syntax-rules-python", Severity::Advisory, &["**/*.py"]),
        native_check("syntax-rules-java", Severity::Advisory, &["**/*.java"]),
        native_check(
            "syntax-rules-kotlin",
            Severity::Advisory,
            &["**/*.kt", "**/*.kts"],
        ),
        native_check("syntax-rules-rust", Severity::Advisory, &["**/*.rs"]),
        native_check(
            "syntax-rules-bash",
            Severity::Advisory,
            &["**/*.sh", "**/*.bash"],
        ),
    ]
}

fn comment_quality_checks() -> Vec<Check> {
    vec![
        native_check("comment-quality-go", Severity::Advisory, &["**/*.go"]),
        native_check(
            "comment-quality-typescript",
            Severity::Advisory,
            &["**/*.ts"],
        ),
        native_check("comment-quality-tsx", Severity::Advisory, &["**/*.tsx"]),
        native_check(
            "comment-quality-javascript",
            Severity::Advisory,
            &["**/*.js", "**/*.jsx", "**/*.mjs", "**/*.cjs"],
        ),
        native_check("comment-quality-python", Severity::Advisory, &["**/*.py"]),
        native_check("comment-quality-java", Severity::Advisory, &["**/*.java"]),
        native_check(
            "comment-quality-kotlin",
            Severity::Advisory,
            &["**/*.kt", "**/*.kts"],
        ),
        native_check("comment-quality-rust", Severity::Advisory, &["**/*.rs"]),
        native_check(
            "comment-quality-bash",
            Severity::Advisory,
            &["**/*.sh", "**/*.bash"],
        ),
    ]
}

/// Overlays `local`'s `checks`/`disabled` onto `defaults`: a default named in
/// `local.disabled` is dropped; a `local.checks` entry whose `name` matches a surviving
/// default replaces it in place, and any other `local.checks` entry is appended. A narrowed
/// default also gives way to any local entry running its checker, whatever that entry's name.
fn merge_checks(defaults: Vec<Check>, local: &Config) -> Vec<Check> {
    let mut merged: Vec<Check> = defaults
        .into_iter()
        .filter(|c| !local.disabled.contains(&c.name))
        .filter(|c| {
            !NARROWED_DEFAULTS.contains(&c.name.as_str())
                || !local
                    .checks
                    .iter()
                    .any(|l| l.name != c.name && l.checker == c.checker)
        })
        .collect();
    for check in &local.checks {
        match merged.iter_mut().find(|c| c.name == check.name) {
            Some(slot) => *slot = check.clone(),
            None => merged.push(check.clone()),
        }
    }
    merged
}

/// Where a [`find_effective_config_with`] result's local config came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigSource {
    /// A config file was read (found by the upward walk, or given explicitly).
    File(PathBuf),
    /// No config file anywhere above `start`: built-in defaults only.
    Defaults,
}

/// One-line notice prepended to MCP output when [`ConfigSource::Defaults`] was used, so a
/// default-only report isn't mistaken for a repo-tuned one.
pub const DEFAULTS_NOTE: &str = "note: no .kibitzer/inspect.json found; using built-in defaults";

/// Overlays a local config's `checks`/`disabled` on the built-in `defaults`; its
/// `architecture` section passes through unchanged.
fn overlay_local(defaults: Vec<Check>, local: Config) -> Config {
    Config {
        checks: merge_checks(defaults, &local),
        architecture: local.architecture,
        affected: local.affected,
        disabled: local.disabled,
        allow_write_tools: local.allow_write_tools,
        notes: local.notes,
        unknown_keys: local.unknown_keys,
        source_path: local.source_path,
    }
}

/// The built-in defaults overlaid with `local`, as tests of config-editing commands need it.
#[cfg(test)]
pub(crate) fn overlay_defaults_for_test(local: Config) -> Config {
    overlay_local(default_checks(), local)
}

/// Like `find_config`, but never returns "nothing to do": when no `.kibitzer/inspect.json`
/// (or deprecated `.claude/inspect.json`) exists above `start`, this returns the built-in
/// `default_checks()` catalog (pylint-style — checks run out of the box) rather than an
/// empty check list, with `start`'s own directory standing in for the repo root. When a
/// local config *does* exist, its `checks`/`disabled` overlay the defaults (see
/// `merge_checks`) and its `architecture` section passes through unchanged — architecture
/// components/dependency rules are inherently repo-specific and have no sensible default.
///
/// Callers that specifically need to know whether a real config file exists (e.g. to
/// report "no architecture model configured") should use
/// `find_config` directly instead; callers that need the source use
/// [`find_effective_config_with`].
pub fn find_effective_config(start: &Path) -> Result<(Config, PathBuf)> {
    find_effective_config_with(None, start).map(|(config, root, _)| (config, root))
}

/// [`find_effective_config`] plus an optional explicit `config_override` file, and the
/// [`ConfigSource`] actually used. With an override, the file is loaded directly (the walk
/// is skipped, a missing/invalid file is an error, not a silent fallback) and overlaid on
/// the defaults; the repo root is then `start`'s nearest `.git` root, so a config kept
/// outside the analyzed repo still analyzes that repo.
pub fn find_effective_config_with(
    config_override: Option<&Path>,
    start: &Path,
) -> Result<(Config, PathBuf, ConfigSource)> {
    let defaults: Vec<Check> = default_checks()
        .into_iter()
        .chain(crate::plugin::registered_plugin_checks())
        .collect();
    if let Some(path) = config_override {
        let local = read_config(path)?;
        return Ok((
            overlay_local(defaults, local),
            find_repo_root(start),
            ConfigSource::File(path.to_path_buf()),
        ));
    }
    match find_config(start)? {
        Some((local, root)) => {
            let file = resolve_config_path(&root);
            Ok((
                overlay_local(defaults, local),
                root,
                ConfigSource::File(file),
            ))
        }
        None => Ok((
            Config {
                checks: defaults,
                architecture: ArchitectureConfig::default(),
                affected: AffectedConfig::default(),
                disabled: Vec::new(),
                allow_write_tools: None,
                notes: None,
                unknown_keys: Vec::new(),
                source_path: None,
            },
            start_dir(start),
            ConfigSource::Defaults,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(non_snake_case)]
    fn config_should_WarnWithSuggestion_When_InspectJsonNamesUnknownCheck() {
        let cfg = |json: &str| -> Config { serde_json::from_str(json).unwrap() };
        let typo = unknown_name_warnings(&cfg(r#"{"disabled": ["import-cycels"]}"#));
        assert_eq!(typo.len(), 1);
        assert!(typo[0].starts_with("warning: ") && typo[0].is_ascii());
        assert!(
            typo[0].contains("unknown check \"import-cycels\"")
                && typo[0].contains("did you mean \"import-cycles\"?")
        );
        let far = unknown_name_warnings(&cfg(r#"{"disabled": ["zzzzzzzz"]}"#));
        assert!(!far[0].contains("did you mean"));
        let planned = name_warnings(
            &cfg(r#"{"disabled": ["not-yet-built-rust"]}"#),
            &["not-yet-built-rust"],
        );
        assert!(planned[0].contains("planned for Rust") && !planned[0].contains("unknown"));
        assert!(planned[0].contains("(see the Rust parity docs)") && !planned[0].contains("#184"));
        assert!(
            unknown_name_warnings(&cfg(r#"{"disabled": ["rust-file-size", "lcom"]}"#)).is_empty()
        );
        assert_eq!(
            unknown_name_warnings(&cfg(r#"{"disabled": ["x1x1x1","x1x1x1"]}"#)).len(),
            1
        );
    }

    fn parse(json: &str) -> Result<Config> {
        let config: Config = serde_json::from_str(json)?;
        validate(&config, Path::new(".kibitzer/inspect.json"))?;
        Ok(config)
    }

    #[test]
    fn accepts_checker_without_command() {
        let config = parse(
            r#"{"checks": [{"name": "n", "checker": "primitive-obsession", "severity": "advisory"}]}"#,
        )
        .unwrap();
        assert_eq!(
            config.checks[0].checker.as_deref(),
            Some("primitive-obsession")
        );
        assert!(config.checks[0].command.is_none());
    }

    #[test]
    fn accepts_command_without_checker() {
        let config = parse(
            r#"{"checks": [{"name": "n", "command": "true {file}", "severity": "advisory"}]}"#,
        )
        .unwrap();
        assert_eq!(config.checks[0].command.as_deref(), Some("true {file}"));
        assert!(config.checks[0].checker.is_none());
    }

    #[test]
    fn rejects_both_command_and_checker() {
        let err = parse(
            r#"{"checks": [{"name": "n", "command": "true", "checker": "x", "severity": "advisory"}]}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("mutually exclusive"));
    }

    #[test]
    fn rejects_neither_command_nor_checker() {
        let err = parse(r#"{"checks": [{"name": "n", "severity": "advisory"}]}"#).unwrap_err();
        assert!(err.to_string().contains("exactly one is required"));
    }

    #[test]
    fn rejects_unknown_checker_name() {
        let err = parse(
            r#"{"checks": [{"name": "n", "checker": "does-not-exist", "severity": "advisory"}]}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("unknown checker"));
    }

    #[test]
    fn accepts_output_format_with_command() {
        let config = parse(
            r#"{"checks": [{"name": "n", "command": "lint --sarif {file}", "severity": "advisory", "output_format": "sarif"}]}"#,
        )
        .unwrap();
        assert_eq!(config.checks[0].output_format, Some(OutputFormat::Sarif));
    }

    #[test]
    fn rejects_output_format_without_command() {
        let err = parse(
            r#"{"checks": [{"name": "n", "checker": "primitive-obsession", "severity": "advisory", "output_format": "sarif"}]}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("output_format"));
    }

    #[test]
    fn accepts_valid_options_for_a_configurable_checker() {
        let config = parse(
            r#"{"checks": [{"name": "n", "checker": "ai-vocabulary-density", "severity": "advisory", "options": {"threshold": 1}}]}"#,
        )
        .unwrap();
        assert_eq!(
            config.checks[0].options,
            Some(serde_json::json!({"threshold": 1}))
        );
    }

    #[test]
    fn rejects_malformed_options_for_a_configurable_checker() {
        let err = parse(
            r#"{"checks": [{"name": "n", "checker": "ai-vocabulary-density", "severity": "advisory", "options": {"threshold": "not-a-number"}}]}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("invalid `options`"));
    }

    #[test]
    fn rejects_options_without_checker() {
        let err = parse(
            r#"{"checks": [{"name": "n", "command": "true {file}", "severity": "advisory", "options": {"threshold": 1}}]}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("`options` without `checker`"));
    }

    #[test]
    fn accepts_options_for_a_checker_that_ignores_them() {
        // `primitive-obsession` doesn't override `Checker::configure` — the default
        // no-op accepts any `options` value rather than erroring, since a checker with
        // no configurable surface has nothing to validate against.
        let config = parse(
            r#"{"checks": [{"name": "n", "checker": "primitive-obsession", "severity": "advisory", "options": {"anything": true}}]}"#,
        )
        .unwrap();
        assert!(config.checks[0].options.is_some());
    }

    #[test]
    fn accepts_architecture_checker_with_batch_trigger() {
        let config = parse(
            r#"{"checks": [{"name": "n", "architecture_checker": "import-cycles", "severity": "advisory", "triggers": ["batch"]}]}"#,
        )
        .unwrap();
        assert_eq!(
            config.checks[0].architecture_checker.as_deref(),
            Some("import-cycles")
        );
        assert_eq!(config.checks[0].kind(), CheckKind::WholeRepoNative);
        assert!(!config.checks[0].is_per_file());
    }

    #[test]
    fn accepts_architecture_checker_with_no_triggers() {
        parse(
            r#"{"checks": [{"name": "n", "architecture_checker": "import-cycles", "severity": "advisory"}]}"#,
        )
        .unwrap();
    }

    #[test]
    fn rejects_architecture_checker_alongside_checker() {
        let err = parse(
            r#"{"checks": [{"name": "n", "checker": "primitive-obsession", "architecture_checker": "import-cycles", "severity": "advisory"}]}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("mutually exclusive"));
    }

    #[test]
    fn rejects_unknown_architecture_checker_name() {
        let err = parse(
            r#"{"checks": [{"name": "n", "architecture_checker": "does-not-exist", "severity": "advisory"}]}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("unknown architecture checker"));
    }

    #[test]
    fn rejects_architecture_checker_on_non_batch_trigger() {
        let err = parse(
            r#"{"checks": [{"name": "n", "architecture_checker": "import-cycles", "severity": "advisory", "triggers": ["PostToolUse"]}]}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("batch"));
    }

    #[test]
    fn whole_repo_command_check_is_not_per_file() {
        let config =
            parse(r#"{"checks": [{"name": "n", "command": "true", "severity": "advisory"}]}"#)
                .unwrap();
        assert_eq!(config.checks[0].kind(), CheckKind::WholeRepoCommand);
        assert!(!config.checks[0].is_per_file());
    }

    // --- Story 0.1.1: Component/DependencyRule/ContentRule/NamingRule schema ---

    #[test]
    fn component_parses_name_and_paths() {
        let config = parse(
            r#"{"architecture": {"components": [{"name": "domain", "paths": ["**/domain", "**/domain/**"]}]}}"#,
        )
        .unwrap();
        assert_eq!(config.architecture.components[0].name, "domain");
        assert_eq!(
            config.architecture.components[0].paths,
            vec!["**/domain".to_string(), "**/domain/**".to_string()]
        );
    }

    #[test]
    fn existing_layers_only_config_still_parses_with_empty_new_fields() {
        let config = parse(r#"{"architecture": {"layers": ["domain", "infra"]}}"#).unwrap();
        assert!(config.architecture.components.is_empty());
        assert!(config.architecture.dependency_rules.is_empty());
        assert!(config.architecture.content_rules.is_empty());
        assert!(config.architecture.naming_rules.is_empty());
        assert_eq!(
            config.architecture.layers,
            vec!["domain".to_string(), "infra".to_string()]
        );
    }

    // --- Story 0.1.2: layers desugar accessors + component_of resolver ---

    fn three_layer_config() -> ArchitectureConfig {
        ArchitectureConfig {
            layers: vec!["handlers".into(), "domain".into(), "infra".into()],
            ..Default::default()
        }
    }

    #[test]
    fn layers_desugar_to_four_glob_patterns_per_layer() {
        let config = three_layer_config();
        let components = config.effective_components();
        let domain = components
            .iter()
            .find(|c| c.name == "domain")
            .expect("domain component present");
        assert_eq!(
            domain.paths,
            vec![
                "domain".to_string(),
                "domain/**".to_string(),
                "**/domain".to_string(),
                "**/domain/**".to_string(),
            ]
        );
    }

    #[test]
    fn layers_desugar_to_suffix_allow_lists_not_pairwise() {
        let config = three_layer_config();
        let rules = config.effective_dependency_rules();
        let domain_rule = rules
            .iter()
            .find(|r| r.component == "domain")
            .expect("domain rule present");
        assert_eq!(
            domain_rule.may_depend_on,
            Some(vec!["domain".to_string(), "infra".to_string()])
        );
    }

    #[test]
    fn component_of_returns_first_declaration_order_match() {
        let components = vec![
            Component {
                name: "handlers".into(),
                paths: vec!["**/handlers".into()],
            },
            Component {
                name: "domain".into(),
                paths: vec!["**/domain".into()],
            },
        ];
        assert_eq!(
            component_of("dogfood.example/app/domain", &components),
            Some("domain")
        );
    }

    #[test]
    fn component_of_returns_none_for_unmatched_node() {
        let components = vec![
            Component {
                name: "handlers".into(),
                paths: vec!["**/handlers".into()],
            },
            Component {
                name: "domain".into(),
                paths: vec!["**/domain".into()],
            },
        ];
        assert_eq!(
            component_of("dogfood.example/app/vendor", &components),
            None
        );
    }

    #[test]
    fn rejects_layer_and_component_name_collision() {
        let err = parse(
            r#"{"architecture": {"layers": ["domain"], "components": [{"name": "domain", "paths": ["x/**"]}]}}"#,
        )
        .unwrap_err();
        assert!(
            err.to_string()
                .contains("component 'domain' is declared both explicitly and via 'layers'")
        );
    }

    // --- Story 0.1.3: validate rule references ---

    #[test]
    fn rejects_unknown_component_in_dependency_rule() {
        let err = parse(
            r#"{"architecture": {"components": [{"name":"handlers","paths":["**/handlers"]}], "dependency_rules": [{"component": "hanlders", "may_depend_on": []}]}}"#,
        )
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            ".kibitzer/inspect.json: architecture rule references undefined component 'hanlders' \
             — declared components are: handlers (did you mean 'handlers'?)"
        );
    }

    #[test]
    fn rejects_unknown_component_in_content_rule() {
        let err = parse(
            r#"{"architecture": {"components": [{"name":"domain","paths":["**/domain"]}], "content_rules": [{"component": "doamin", "allowed_kinds": ["struct"]}]}}"#,
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("undefined component 'doamin'"));
        assert!(msg.contains("(did you mean 'domain'?)"));
    }

    #[test]
    fn rejects_unknown_component_in_naming_rule() {
        let err = parse(
            r#"{"architecture": {"components": [{"name":"domain","paths":["**/domain"]}], "naming_rules": [{"component": "doamin", "kind": "struct", "pattern": "^[A-Z]"}]}}"#,
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("undefined component 'doamin'"));
        assert!(msg.contains("(did you mean 'domain'?)"));
    }

    // --- Story 3.1.1: naming rule regex validity ---

    #[test]
    fn rejects_invalid_naming_rule_regex() {
        let err = parse(
            r#"{"architecture": {"components": [{"name":"infra","paths":["**/infra"]}], "naming_rules": [{"component": "infra", "kind": "struct", "pattern": "(unclosed"}]}}"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("invalid naming rule pattern"));
    }

    // --- Epic 1.2: dual-registry dispatch (`AnyArchitectureChecker`) ---

    // Story 1.2.1's original acceptance criterion expected this to fail (`content-rules`
    // wasn't in either registry yet — Phase 2 scope). Story 2.2.1 registers it in
    // `declaration_checks::registry()`, so `validate()` — going through
    // `lookup_any_architecture_checker` — now finds it and this input parses
    // successfully (Task 2.2.2a).
    #[test]
    fn accepts_content_rules_architecture_checker() {
        let config = parse(
            r#"{"checks": [{"name": "n", "architecture_checker": "content-rules", "severity": "advisory", "triggers": ["batch"]}]}"#,
        )
        .unwrap();
        assert_eq!(
            config.checks[0].architecture_checker.as_deref(),
            Some("content-rules")
        );
    }

    #[test]
    fn unknown_component_error_omits_suggestion_when_no_close_match() {
        let err = parse(
            r#"{"architecture": {"components": [{"name":"domain","paths":["**/domain"]}], "dependency_rules": [{"component": "zzzzzzzzzz", "may_depend_on": []}]}}"#,
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("undefined component 'zzzzzzzzzz'"));
        assert!(!msg.contains("did you mean"));
    }

    fn tmp_dir(name: &str) -> crate::test_dir::TestDir {
        crate::test_dir::TestDir::new(&format!("kibitzer-config-test-{name}-"))
    }

    #[test]
    #[allow(non_snake_case)]
    fn rust_checks_should_BeChainedIntoDefaultChecks_When_SeamAdded() {
        let sibling = native_check("dummy-rust", Severity::Advisory, &["**/*.rs"]);
        let defaults = assemble_default_checks(vec![sibling]);
        assert_eq!(
            defaults.iter().filter(|c| c.name == "dummy-rust").count(),
            1
        );
        assert!(defaults.iter().any(|c| c.name == "rust-file-size"));
        assert!(
            default_checks()
                .iter()
                .any(|c| c.name == "rust-ignored-error")
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn rust_sibling_should_SurviveDisabling_When_GoEntryIsDisabled() {
        let defaults = assemble_default_checks(vec![native_check(
            "file-complexity-rust",
            Severity::Advisory,
            &["**/*.rs"],
        )]);
        let local: Config = serde_json::from_str(r#"{"disabled": ["file-complexity"]}"#).unwrap();
        let merged = merge_checks(defaults, &local);
        assert!(!merged.iter().any(|c| c.name == "file-complexity"));
        assert!(merged.iter().any(|c| c.name == "file-complexity-rust"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn default_checks_should_ExcludeVendoredWpt_When_CrossFileDuplicateScoped() {
        let check = default_checks()
            .into_iter()
            .find(|c| c.name == "duplicate-code-cross-file")
            .unwrap();
        assert!(crate::glob::matches_scope(
            "components/script/dom/a.rs",
            &check.scope
        ));
        assert!(!crate::glob::matches_scope(
            "tests/wpt/tests/FileAPI/a.js",
            &check.scope
        ));
    }

    #[test]
    #[allow(non_snake_case)]
    fn default_checks_should_KeepUserOwnWpt_When_CrossFileDuplicateScoped() {
        let check = default_checks()
            .into_iter()
            .find(|c| c.name == "duplicate-code-cross-file")
            .unwrap();
        for own in [
            "tests/wpt/runner/a.rs",
            "tests/wpt/helpers.js",
            "wpt/tests/a.js",
        ] {
            assert!(crate::glob::matches_scope(own, &check.scope), "{own}");
        }
        for vendored in [
            "tests/wpt/mozilla/tests/a.js",
            "tests/wpt/webgl/tests/a.js",
            "tests/wpt/webgpu/tests/a.ts",
            "tests/wpt/suite/dom/a.js",
            "ext/tests/wpt/suite/a.js",
        ] {
            assert!(
                !crate::glob::matches_scope(vendored, &check.scope),
                "{vendored}"
            );
        }
    }

    #[test]
    fn default_checks_ids_are_unique() {
        let defaults = default_checks();
        let names: Vec<&str> = defaults.iter().map(|c| c.name.as_str()).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(names.len(), sorted.len());
    }

    #[test]
    fn default_checks_still_registers_all_nine_syntax_rules_checkers() {
        // Regression guard for `replace-magic-literal` (validation.md): this rule needed
        // zero edits to `syntax_rules_checks()` since it rides along inside the existing
        // per-language `SyntaxRulesChecker` — this locks in that all 9
        // `syntax-rules-*` checker names are still exactly what's registered, catching an
        // accidental checker-registration change future work might introduce.
        let defaults = default_checks();
        let names: std::collections::HashSet<&str> =
            defaults.iter().map(|c| c.name.as_str()).collect();
        for expected in [
            "syntax-rules-go",
            "syntax-rules-typescript",
            "syntax-rules-tsx",
            "syntax-rules-javascript",
            "syntax-rules-python",
            "syntax-rules-java",
            "syntax-rules-kotlin",
            "syntax-rules-rust",
            "syntax-rules-bash",
        ] {
            assert!(
                names.contains(expected),
                "missing default check: {expected}"
            );
        }
    }

    #[test]
    fn default_checks_register_api_compat_for_every_default_registered_language_as_advisory() {
        let defaults = default_checks();
        for lang in crate::checker::Language::ALL {
            let name = format!("api-compat-{}", format!("{lang:?}").to_lowercase());
            let found = defaults.iter().find(|c| c.name == name);
            assert_eq!(
                found.is_some(),
                crate::api_compat::default_registered(*lang),
                "{name}"
            );
            if let Some(check) = found {
                assert_eq!(check.severity, Severity::Advisory, "{name}");
            }
        }
    }

    #[test]
    fn api_compat_opt_in_language_is_dropped_from_defaults_and_only_it() {
        use crate::api_compat::CHECK_SPEC;
        for (dropped_name, dropped, _) in CHECK_SPEC {
            let names: Vec<String> = api_compat_checks_with(&[dropped])
                .into_iter()
                .map(|c| c.name)
                .collect();
            assert!(!names.contains(&dropped_name.to_string()), "{dropped_name}");
            let expected: Vec<&str> = CHECK_SPEC
                .iter()
                .filter(|(_, l, _)| *l != dropped && crate::api_compat::supports(*l).is_ok())
                .map(|(n, _, _)| *n)
                .collect();
            assert_eq!(names, expected, "dropping {dropped:?}");
        }
    }

    #[test]
    fn api_compat_default_check_language_matches_its_registered_checker() {
        for (name, lang, globs) in crate::api_compat::CHECK_SPEC {
            let check = api_compat_checks_with(&[])
                .into_iter()
                .find(|c| c.name == name);
            assert_eq!(
                check.is_some(),
                crate::api_compat::supports(lang).is_ok(),
                "{name}"
            );
            if let Some(check) = check {
                assert!(globs.iter().all(|g| check.scope.iter().any(|s| s == g)));
                assert_eq!(check.checker.as_deref(), Some(name));
            }
        }
    }

    #[test]
    fn default_checks_register_bash_comment_quality_and_file_size() {
        let defaults = default_checks();
        for name in ["comment-quality-bash", "bash-file-size"] {
            let check = defaults
                .iter()
                .find(|c| c.name == name)
                .unwrap_or_else(|| panic!("missing default check: {name}"));
            assert!(check.scope.iter().any(|g| g == "**/*.sh"), "{name}");
            assert!(check.scope.iter().any(|g| g == "**/*.bash"), "{name}");
        }
    }

    #[test]
    fn default_config_flags_repeated_literal_with_no_inspect_json() {
        // `default_checks()` is what a repo with no `.kibitzer/inspect.json` gets — this
        // exercises `replace-magic-literal` through the actual config-layer dispatch
        // (`Check::checker` -> `checker::run_checker_configured`) rather than calling
        // `SyntaxRulesChecker::check()` directly the way `rules.rs`'s own module tests do.
        let defaults = default_checks();
        let check = defaults
            .iter()
            .find(|c| c.name == "syntax-rules-go")
            .expect("syntax-rules-go must be a default check");
        let checker_name = check
            .checker
            .as_deref()
            .expect("syntax-rules-go must dispatch via a native checker");
        let findings = crate::checker::run_checker_configured(
            checker_name,
            Path::new("fixture.go"),
            "package main\nfunc f() {\n\ta := 42\n\tb := 42\n\tc := 42\n}\n",
            Some(&serde_json::json!({"enable_rules": ["replace-magic-literal"]})),
        )
        .unwrap();
        // replace-magic-literal is opt-in for Go, so the dispatch needs `enable_rules`.
        assert!(
            findings
                .iter()
                .any(|f| f.message.contains("[replace-magic-literal]")),
            "expected a replace-magic-literal finding, got: {findings:?}"
        );
    }

    #[test]
    fn hollow_qualifier_phrasing_is_opt_in_but_reachable_by_name() {
        assert!(
            !default_checks()
                .iter()
                .any(|c| c.name == "hollow-qualifier-phrasing"
                    || c.checker.as_deref() == Some("hollow-qualifier-phrasing")),
            "hollow-qualifier-phrasing must stay opt-in"
        );
        let findings = crate::checker::run_checker_configured(
            "hollow-qualifier-phrasing",
            Path::new("doc.md"),
            "# The primitive, generically\n",
            None,
        )
        .unwrap();
        assert_eq!(findings.len(), 1);
    }

    #[test]
    fn find_effective_config_falls_back_to_defaults_with_no_inspect_json() {
        // Asserts an exact count against `default_checks()` — serialized against every
        // `XDG_DATA_HOME`-mutating test (this module and `plugin.rs`) via the shared
        // `plugin::XDG_DATA_HOME_LOCK` so a concurrently-running plugin-registration test
        // can never sneak an extra synthesized check into this count.
        // `.unwrap_or_else(|e| e.into_inner())`, not `.unwrap()`: an unrelated test
        // panicking while holding this lock must not poison it for every other test.
        let _guard = crate::plugin::XDG_DATA_HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = tmp_dir("no-config");
        let (config, root) = find_effective_config(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(root, *dir);
        assert_eq!(config.checks.len(), default_checks().len());
        assert!(
            config
                .checks
                .iter()
                .any(|c| c.name == "markdown-link-integrity")
        );
    }

    #[test]
    fn find_effective_config_with_reports_defaults_source_when_no_config() {
        let _guard = crate::plugin::XDG_DATA_HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = tmp_dir("source-defaults");
        let (_, _, source) = find_effective_config_with(None, &dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(source, ConfigSource::Defaults);
    }

    #[test]
    fn find_effective_config_with_reports_file_source_when_config_found() {
        let _guard = crate::plugin::XDG_DATA_HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = tmp_dir("source-file");
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join(".kibitzer/inspect.json"), "{}").unwrap();
        let (_, root, source) = find_effective_config_with(None, &dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(root, *dir);
        assert_eq!(
            source,
            ConfigSource::File(dir.join(".kibitzer/inspect.json"))
        );
    }

    #[test]
    fn find_effective_config_with_override_uses_that_file_not_the_walk() {
        let _guard = crate::plugin::XDG_DATA_HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let repo = tmp_dir("override-repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        let cfg_dir = tmp_dir("override-cfg");
        let cfg = cfg_dir.join("elsewhere.json");
        std::fs::write(
            &cfg,
            r#"{"checks": [{"name": "only-mine", "checker": "primitive-obsession", "severity": "advisory"}]}"#,
        )
        .unwrap();

        let (config, root, source) = find_effective_config_with(Some(&cfg), &repo).unwrap();
        let missing = find_effective_config_with(Some(&cfg_dir.join("nope.json")), &repo);
        std::fs::remove_dir_all(&repo).ok();
        std::fs::remove_dir_all(&cfg_dir).ok();

        assert_eq!(root, *repo);
        assert_eq!(source, ConfigSource::File(cfg));
        assert!(config.checks.iter().any(|c| c.name == "only-mine"));
        assert!(
            missing.is_err(),
            "an explicit missing config must error, not fall back"
        );
    }

    #[test]
    fn find_effective_config_with_reports_legacy_file_as_source() {
        let _guard = crate::plugin::XDG_DATA_HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = tmp_dir("source-legacy");
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(dir.join(".claude/inspect.json"), "{}").unwrap();
        let (_, root, source) = find_effective_config_with(None, &dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(root, *dir);
        assert_eq!(source, ConfigSource::File(dir.join(".claude/inspect.json")));
    }

    #[test]
    fn find_effective_config_with_override_beats_an_in_repo_config() {
        let _guard = crate::plugin::XDG_DATA_HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let repo = tmp_dir("override-precedence-repo");
        std::fs::create_dir_all(repo.join(".kibitzer")).unwrap();
        std::fs::write(
            repo.join(".kibitzer/inspect.json"),
            r#"{"checks": [{"name": "in-repo", "checker": "primitive-obsession", "severity": "advisory"}]}"#,
        )
        .unwrap();
        let cfg = tmp_dir("override-precedence-cfg").child("c.json");
        std::fs::write(
            &cfg,
            r#"{"checks": [{"name": "override-only", "checker": "primitive-obsession", "severity": "advisory"}]}"#,
        )
        .unwrap();

        let (config, _, _) = find_effective_config_with(Some(&cfg), &repo).unwrap();
        std::fs::remove_dir_all(&repo).ok();
        std::fs::remove_dir_all(cfg.parent().unwrap()).ok();

        assert!(config.checks.iter().any(|c| c.name == "override-only"));
        assert!(!config.checks.iter().any(|c| c.name == "in-repo"));
    }

    #[test]
    fn find_effective_config_with_override_errors_name_the_path() {
        let dir = tmp_dir("override-errors");
        let missing = dir.join("missing.json");
        let malformed = dir.join("bad.json");
        std::fs::write(&malformed, "{not json").unwrap();
        let invalid = dir.join("unknown-component.json");
        std::fs::write(
            &invalid,
            r#"{"architecture": {"dependency_rules": [{"component": "ghost"}]}}"#,
        )
        .unwrap();

        for path in [&missing, &malformed, &invalid] {
            let err = format!(
                "{:#}",
                find_effective_config_with(Some(path), &dir).unwrap_err()
            );
            assert!(err.contains(&path.display().to_string()), "{err}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn find_repo_root_walks_up_to_nearest_dot_git() {
        let dir = tmp_dir("repo-root-git");
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let nested = dir.join("a/b/c");
        std::fs::create_dir_all(&nested).unwrap();

        let root = find_repo_root(&nested);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(root, *dir);
    }

    #[test]
    fn find_repo_root_treats_a_dot_git_file_as_a_repo_root_too() {
        let dir = tmp_dir("repo-root-git-worktree");
        // A worktree's `.git` is a file (pointing at the parent .git/worktrees/<name>
        // dir), not a directory — `find_repo_root` must accept either.
        std::fs::write(dir.join(".git"), "gitdir: /elsewhere/.git/worktrees/foo\n").unwrap();
        let nested = dir.join("a/b");
        std::fs::create_dir_all(&nested).unwrap();

        let root = find_repo_root(&nested);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(root, *dir);
    }

    #[test]
    fn find_repo_root_falls_back_to_start_dir_when_no_dot_git_found() {
        let dir = tmp_dir("repo-root-no-git");
        // No `.git` anywhere above `dir` in a system temp dir, so the walk exhausts
        // every parent and falls back to `dir` itself rather than erroring.
        let root = find_repo_root(&dir);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(root, *dir);
    }

    #[test]
    fn find_effective_config_disable_removes_a_default_by_name() {
        // See the lock comment on `find_effective_config_falls_back_to_defaults_with_no_inspect_json`.
        let _guard = crate::plugin::XDG_DATA_HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = tmp_dir("disable");
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(
            dir.join(".claude/inspect.json"),
            r#"{"disabled": ["primitive-obsession"]}"#,
        )
        .unwrap();

        let (config, _) = find_effective_config(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert!(
            !config
                .checks
                .iter()
                .any(|c| c.name == "primitive-obsession")
        );
        assert_eq!(config.checks.len(), default_checks().len() - 1);
    }

    #[test]
    fn find_effective_config_overrides_a_default_by_reusing_its_name() {
        // See the lock comment on `find_effective_config_falls_back_to_defaults_with_no_inspect_json`.
        let _guard = crate::plugin::XDG_DATA_HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = tmp_dir("override");
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(
            dir.join(".claude/inspect.json"),
            r#"{"checks": [{"name": "markdown-link-integrity", "checker": "markdown-link-integrity", "severity": "advisory"}]}"#,
        )
        .unwrap();

        let (config, _) = find_effective_config(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        let overridden = config
            .checks
            .iter()
            .find(|c| c.name == "markdown-link-integrity")
            .expect("default still present");
        assert_eq!(overridden.severity, Severity::Advisory);
        // Overriding by name replaces the entry in place rather than duplicating it.
        assert_eq!(config.checks.len(), default_checks().len());
    }

    use crate::plugin::test_support::with_xdg_data_home;

    fn sample_installed_plugin_for_effective_config_test() -> crate::plugin::InstalledPlugin {
        crate::plugin::InstalledPlugin {
            name: crate::plugin::PluginName::parse("kibitzer-stub-plugin").unwrap(),
            version: "0.1.0".to_string(),
            min_kibitzer_version: "0.1.0".to_string(),
            sha256: "deadbeef".to_string(),
            binary_path: PathBuf::from("/tmp/fixtures/kibitzer-stub-plugin"),
            severity: Severity::Advisory,
            scope: vec!["**/*".to_string()],
            triggers: vec!["batch".to_string()],
            output_format: OutputFormat::Sarif,
        }
    }

    #[test]
    fn find_effective_config_includes_registered_plugin_check_alongside_defaults() {
        with_xdg_data_home("config-effective-with-plugin", |_xdg_dir| {
            crate::plugin::Registry::save(
                &crate::plugin::default_registry_path(),
                &crate::plugin::Registry {
                    plugins: vec![sample_installed_plugin_for_effective_config_test()],
                },
            )
            .unwrap();

            let dir = tmp_dir("plugin-effective-config-with-plugin");
            let (config, _root) = find_effective_config(&dir).unwrap();
            std::fs::remove_dir_all(&dir).ok();

            assert!(
                config
                    .checks
                    .iter()
                    .any(|c| c.name == "kibitzer-stub-plugin")
            );
            for default in default_checks() {
                assert!(
                    config.checks.iter().any(|c| c.name == default.name),
                    "missing default check {}",
                    default.name
                );
            }
            assert_eq!(config.checks.len(), default_checks().len() + 1);
        });
    }

    #[test]
    fn find_effective_config_matches_default_checks_exactly_when_no_plugins_registered() {
        with_xdg_data_home("config-effective-no-plugins", |_xdg_dir| {
            // No registry.json written — `default_registry_path()` points at an empty
            // temp directory, so `Registry::load` returns its `Default` (no plugins).
            let dir = tmp_dir("plugin-effective-config-no-plugins");
            let (config, _root) = find_effective_config(&dir).unwrap();
            std::fs::remove_dir_all(&dir).ok();

            let names: Vec<&str> = config.checks.iter().map(|c| c.name.as_str()).collect();
            let defaults = default_checks();
            let default_names: Vec<&str> = defaults.iter().map(|c| c.name.as_str()).collect();
            assert_eq!(names, default_names);
        });
    }

    #[test]
    fn find_config_prefers_new_dir_over_legacy_when_both_exist() {
        let dir = tmp_dir("prefer-new");
        std::fs::create_dir_all(dir.join(CONFIG_DIR)).unwrap();
        std::fs::write(
            dir.join(CONFIG_DIR).join(CONFIG_FILENAME),
            r#"{"disabled": ["primitive-obsession"]}"#,
        )
        .unwrap();
        std::fs::create_dir_all(dir.join(LEGACY_CONFIG_DIR)).unwrap();
        std::fs::write(
            dir.join(LEGACY_CONFIG_DIR).join(CONFIG_FILENAME),
            r#"{"disabled": ["comment-quality-go"]}"#,
        )
        .unwrap();

        let (config, root) = find_config(&dir).unwrap().expect("config found");
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(root, *dir);
        assert_eq!(config.disabled, vec!["primitive-obsession".to_string()]);
    }

    #[test]
    fn find_config_falls_back_to_legacy_dir_when_new_dir_absent() {
        let dir = tmp_dir("legacy-fallback");
        std::fs::create_dir_all(dir.join(LEGACY_CONFIG_DIR)).unwrap();
        std::fs::write(
            dir.join(LEGACY_CONFIG_DIR).join(CONFIG_FILENAME),
            r#"{"disabled": ["primitive-obsession"]}"#,
        )
        .unwrap();

        let (config, root) = find_config(&dir).unwrap().expect("config found");
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(root, *dir);
        assert_eq!(config.disabled, vec!["primitive-obsession".to_string()]);
    }

    #[test]
    fn resolve_config_path_prefers_new_dir() {
        let dir = tmp_dir("resolve-prefers-new");
        std::fs::create_dir_all(dir.join(CONFIG_DIR)).unwrap();
        std::fs::write(dir.join(CONFIG_DIR).join(CONFIG_FILENAME), "{}").unwrap();
        std::fs::create_dir_all(dir.join(LEGACY_CONFIG_DIR)).unwrap();
        std::fs::write(dir.join(LEGACY_CONFIG_DIR).join(CONFIG_FILENAME), "{}").unwrap();

        let resolved = resolve_config_path(&dir);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(resolved, dir.join(CONFIG_DIR).join(CONFIG_FILENAME));
    }

    #[test]
    fn resolve_config_path_falls_back_to_legacy_dir() {
        let dir = tmp_dir("resolve-falls-back");
        std::fs::create_dir_all(dir.join(LEGACY_CONFIG_DIR)).unwrap();
        std::fs::write(dir.join(LEGACY_CONFIG_DIR).join(CONFIG_FILENAME), "{}").unwrap();

        let resolved = resolve_config_path(&dir);
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(resolved, dir.join(LEGACY_CONFIG_DIR).join(CONFIG_FILENAME));
    }

    #[test]
    fn resolve_config_path_points_at_current_dir_when_neither_exists() {
        let dir = tmp_dir("resolve-neither-exists");
        let resolved = resolve_config_path(&dir);
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(resolved, dir.join(CONFIG_DIR).join(CONFIG_FILENAME));
    }

    #[test]
    fn should_warn_once_fires_only_the_first_time() {
        let flag = std::sync::atomic::AtomicBool::new(false);
        assert!(should_warn_once(&flag));
        assert!(!should_warn_once(&flag));
    }

    #[test]
    fn find_effective_config_adds_a_check_not_in_the_defaults() {
        // See the lock comment on `find_effective_config_falls_back_to_defaults_with_no_inspect_json`.
        let _guard = crate::plugin::XDG_DATA_HOME_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = tmp_dir("add");
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(
            dir.join(".claude/inspect.json"),
            r#"{"checks": [{"name": "custom", "command": "true {file}", "severity": "advisory"}]}"#,
        )
        .unwrap();

        let (config, _) = find_effective_config(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert!(config.checks.iter().any(|c| c.name == "custom"));
        assert_eq!(config.checks.len(), default_checks().len() + 1);
    }

    #[test]
    fn default_bail_out_globs_matches_go_mod_go_sum_and_proto_files_at_any_directory_depth() {
        let globs = default_bail_out_globs();
        assert!(crate::glob::matches_scope("go.sum", &globs));
        assert!(crate::glob::matches_scope("tools/scanner/go.mod", &globs));
        assert!(crate::glob::matches_scope("api/v1/service.proto", &globs));
    }

    #[test]
    fn default_bail_out_globs_matches_legacy_extensionless_cargo_config() {
        let globs = default_bail_out_globs();
        assert!(crate::glob::matches_scope(".cargo/config", &globs));
        assert!(crate::glob::matches_scope("app/.cargo/config.toml", &globs));
    }

    #[test]
    fn default_bail_out_globs_does_not_match_an_unrelated_go_source_file() {
        let globs = default_bail_out_globs();
        assert!(!crate::glob::matches_scope(
            "internal/widget/widget.go",
            &globs
        ));
    }

    #[test]
    fn default_bail_out_globs_contains_no_kibitzer_specific_source_path() {
        let globs = default_bail_out_globs();
        assert!(!globs.iter().any(|g| g.contains("affected.rs")));
        assert!(!globs.iter().any(|g| g.contains("import_graph.rs")));
        assert!(!globs.iter().any(|g| g.contains("arch_model.rs")));
    }

    #[test]
    fn bail_out_globs_follow_the_languages_in_scope() {
        let affected = parse("{}").unwrap().affected;
        let has = |globs: &[String], g: &str| globs.iter().any(|x| x == g);
        let go = affected.bail_out_globs_for(true, false);
        assert!(has(&go, "**/go.mod") && has(&go, "**/*.proto") && !has(&go, "**/Cargo.lock"));
        // GOPATH-style repos (docker/cli) pin dependencies in vendor.mod/vendor.sum, not go.mod.
        assert!(has(&go, "**/vendor.mod") && has(&go, "**/vendor.sum"));
        let rust = affected.bail_out_globs_for(false, true);
        assert!(has(&rust, "**/Cargo.lock") && !has(&rust, "**/go.sum"));
        let mut both = affected.bail_out_globs_for(true, true);
        let mut all = default_bail_out_globs();
        both.sort();
        all.sort();
        assert_eq!(both, all);
    }

    #[test]
    fn extra_bail_out_globs_are_added_to_the_defaults_for_every_language_mix() {
        let config = parse(r#"{"affected": {"extra_bail_out_globs": ["proto/**"]}}"#).unwrap();
        let none = config.affected.bail_out_globs_for(false, false);
        assert_eq!(none, vec!["**/*.proto".to_string(), "proto/**".to_string()]);
        let go = config.affected.bail_out_globs_for(true, false);
        assert!(go.contains(&"**/go.mod".to_string()) && go.contains(&"proto/**".to_string()));
    }

    #[test]
    fn config_deserializes_affected_block_reachable_via_find_config() {
        let dir = tmp_dir("affected-config");
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        std::fs::write(
            dir.join(".claude/inspect.json"),
            r#"{"affected": {"extra_bail_out_globs": ["proto/**"]}}"#,
        )
        .unwrap();

        let (config, _) = find_config(&dir).unwrap().unwrap();
        std::fs::remove_dir_all(&dir).ok();

        assert_eq!(
            config.affected.extra_bail_out_globs,
            vec!["proto/**".to_string()]
        );
    }

    #[test]
    fn read_config_warns_on_unknown_top_level_key_with_suggestion() {
        let dir = tmp_dir("unknown-key");
        let path = dir.join("inspect.json");
        std::fs::write(
            &path,
            r#"{"$schema": "x", "allow_write_tool": false, "zzzzzzzz": 1, "notes": "off"}"#,
        )
        .unwrap();
        let config = read_config(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let warnings = unknown_name_warnings(&config);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(
            warnings[0].contains("\"allow_write_tool\"")
                && warnings[0].contains("did you mean \"allow_write_tools\"?"),
            "{warnings:?}"
        );
        assert!(
            warnings[1].contains("\"zzzzzzzz\"") && !warnings[1].contains("did you mean"),
            "{warnings:?}"
        );
    }

    #[test]
    fn unknown_key_warning_names_the_legacy_config_path() {
        let dir = tmp_dir("unknown-key-legacy");
        std::fs::create_dir_all(dir.join(".claude")).unwrap();
        let path = dir.join(".claude/inspect.json");
        std::fs::write(&path, r#"{"allow_write_tool": false}"#).unwrap();
        let (config, _) = find_config(&dir).unwrap().unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let warnings = unknown_name_warnings(&config);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].contains(".claude/inspect.json") && !warnings[0].contains(".kibitzer/"),
            "{warnings:?}"
        );
    }

    #[test]
    fn unknown_key_warning_names_the_explicit_config_path() {
        let dir = tmp_dir("unknown-key-explicit");
        let path = dir.join("custom-config.json");
        std::fs::write(&path, r#"{"zzzzzzzz": 1}"#).unwrap();
        let config = read_config(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let warnings = unknown_name_warnings(&config);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(
            warnings[0].contains("custom-config.json") && !warnings[0].contains(".kibitzer/"),
            "{warnings:?}"
        );
    }

    #[test]
    fn read_config_is_quiet_when_every_key_is_known() {
        let dir = tmp_dir("known-keys");
        let path = dir.join("inspect.json");
        std::fs::write(
            &path,
            r#"{"checks": [], "architecture": {}, "affected": {}, "disabled": [], "allow_write_tools": true, "notes": "off"}"#,
        )
        .unwrap();
        let config = read_config(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert!(unknown_name_warnings(&config).is_empty());
    }

    #[test]
    fn schema_command_includes_affected_config_shape_without_a_hand_written_schema_path() {
        let schema = serde_json::to_value(schemars::schema_for!(Config)).unwrap();
        let properties = &schema["properties"];
        assert!(
            properties.get("affected").is_some(),
            "expected Config's schema to contain an 'affected' property, got: {schema}"
        );
    }

    #[test]
    #[allow(non_snake_case)]
    fn default_checks_should_ScopeInlineIgnoreToGrammarExtensionsAndMd_When_Read() {
        let defaults = default_checks();
        let check = defaults
            .iter()
            .find(|c| c.name == "inline-ignore")
            .expect("inline-ignore must be a default check");
        assert_eq!(check.severity, Severity::Advisory);
        let mut expected: Vec<String> = crate::checker::Language::ALL
            .iter()
            .flat_map(|lang| lang.extensions())
            .map(|ext| format!("**/*.{ext}"))
            .collect();
        expected.push("**/*.md".to_string());
        assert_eq!(check.scope, expected);
        assert!(!check.scope.iter().any(|g| g == "**/*"));
    }

    #[test]
    #[allow(non_snake_case)]
    fn inline_ignore_findings_should_BeAdvisory_When_FileHasBlockingChecks() {
        let severity_of = |name: &str| {
            default_checks()
                .into_iter()
                .find(|c| c.name == name)
                .unwrap()
                .severity
        };
        assert_eq!(severity_of("markdown-link-integrity"), Severity::Blocking);
        assert_eq!(severity_of("inline-ignore"), Severity::Advisory);
    }
}

#[cfg(test)]
mod resident_config_tests {
    use super::*;

    #[test]
    fn typoed_architecture_key_should_warn_with_the_nearest_name() {
        let raw = serde_json::json!({"architecture": {"incrementl": false, "layers": []}});
        let unknown = find_unknown_keys(&raw);
        assert_eq!(unknown, ["architecture.incrementl"]);
        let warnings = unknown_key_warnings(&unknown, None);
        assert!(
            warnings[0].contains("did you mean \"architecture.incremental\"?"),
            "{warnings:?}"
        );
    }

    #[test]
    fn resident_model_should_be_off_by_default_and_keys_should_parse_flat() {
        let off: Config = serde_json::from_str("{}").unwrap();
        assert!(!off.architecture.resident.incremental);
        let on: Config =
            serde_json::from_str(r#"{"architecture": {"incremental": true}}"#).unwrap();
        assert!(on.architecture.resident.incremental);
        assert_eq!(on.architecture.resident.query_deadline_ms, 500);
    }
}
