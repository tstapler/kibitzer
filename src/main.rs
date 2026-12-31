mod accepted_findings;
mod affected;
mod affected_lang;
mod affected_rust;
mod affected_rust_refs;
mod api_compat;
mod arch_assemble;
mod arch_diagram;
mod arch_export;
mod arch_fence;
mod arch_model;
#[cfg(test)]
mod arch_model_oracle;
mod arch_patch;
mod arch_query;
mod arch_resident;
#[cfg(test)]
mod arch_resident_oracle;
mod arch_state;
mod arch_telemetry;
mod architecture_checks;
mod backtest;
mod cache;
mod change_coupling;
mod check;
mod check_enable;
mod check_result;
mod checker;
mod checkers;
mod collapse_hierarchy;
mod config;
mod constant_return;
mod daemon;
mod daemon_lock;
mod declaration_checks;
mod declarations;
mod dedup;
mod delegation_langs;
mod delegation_shape;
mod edge_index;
mod encapsulate_variable;
mod encapsulate_variable_rust;
mod error_idiom;
mod explain;
mod extract_class;
mod extract_superclass;
mod false_positive;
mod feature_envy;
mod file_facts;
mod git_cmd;
mod glob;
mod go_build_cost;
mod go_call_resolution;
mod go_package_focus;
mod go_refactor;
mod go_syntax;
mod god_class;
mod hierarchy_checks;
mod history_index;
mod hook;
mod hook_footer;
mod hook_log;
mod hook_note;
mod hotspots;
mod impact;
mod import_graph;
mod inline_ignores;
mod inline_post_pass;
mod install;
mod isp_fat_interface;
mod isp_fat_interface_lang;
mod isp_fat_interface_rust;
mod jaccard;
mod java_fields;
mod js_fields;
#[cfg(test)]
mod js_fields_model_tests;
mod jvm_calls;
#[cfg(test)]
mod jvm_fields_model_tests;
mod kotlin_fields;
mod language_caps;
#[allow(dead_code)] // consumed at runtime from Story 0.3e
mod language_parity;
mod language_profile;
mod local_types;
mod lsp;
mod markdown_text;
mod mcp;
mod mcp_bridge;
mod mcp_socket;
mod mermaid;
mod middle_man;
mod model_arm;
mod node_kind;
mod opt_in;
mod parameter_object;
mod plugin;
mod pull_up_common;
mod pull_up_constructor_body;
mod pull_up_crate;
mod pull_up_field;
mod pull_up_method;
mod pull_up_python;
mod pull_up_rust;
mod push_down_field;
mod push_down_method;
mod python_calls;
mod refactor;
mod refactor_core;
mod refactor_split;
mod refactor_split_rust;
mod remove_setting_method;
mod remove_subclass;
mod root_cause_clusters;
mod run;
mod run_context;
mod rust_calls;
mod rust_cohesion;
mod rust_coverage;
mod rust_feature_envy;
mod rust_fields;
#[allow(dead_code)] // consumed at runtime from Story 1.8
mod rust_parity;
mod rust_syntax;
mod schema;
mod scip;
mod scip_overlay;
mod scope;
mod scratch;
mod single_call_site_delegation;
mod split_sim;
mod status;
mod std_traits;
mod steering;
mod symbol_extract;
mod task_stop;
mod test_code;
#[cfg(test)]
mod test_dir;
mod test_effectiveness;
#[cfg(test)]
mod test_support;
mod tree_walk;
mod union_find;
mod unreferenced_symbols;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::inline_ignores::sanitize::{display_path, strip_unsafe_with_paths};
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

/// Defaults shared by `hotspots` and `architecture hotspots`.
const HISTORY_LIMIT: usize = 1000;
const TOP_HOTSPOTS: usize = 20;

#[derive(Parser)]
#[command(
    name = "kibitzer",
    about = "Cross-language code/doc inspection",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Batch mode: run checks for `trigger` against every file under `dir`.
    Run {
        #[arg(default_value = ".")]
        dir: PathBuf,
        #[arg(long, default_value = "batch")]
        trigger: String,
        /// Report findings that `kibitzer:ignore` comments would otherwise hide.
        #[arg(long)]
        no_inline_ignores: bool,
        /// Exit nonzero when any finding of a blocking check was suppressed inline.
        #[arg(long)]
        deny_blocking_suppression: bool,
        /// Load config from this file instead of walking upward for `.kibitzer/inspect.json`.
        #[arg(long, value_name = "PATH")]
        config: Option<PathBuf>,
        /// Rust coverage commentary: off, summary (default) or full. Overrides the `notes`
        /// key of `.kibitzer/inspect.json`.
        #[arg(long, value_name = "off|summary|full")]
        notes: Option<config::NotesMode>,
        /// Print one JSON object `{"blocking": bool, "warnings": [..], "lines": [..]}` instead of
        /// text output; config warnings go in `warnings`, not `lines`.
        #[arg(long)]
        json: bool,
    },
    /// Print the version (same as `--version`) and exit.
    Version,
    /// Claude Code PostToolUse hook mode: read the event off stdin.
    Hook,
    /// Run kibitzer as an MCP server over stdio; or as one shared server on a Unix socket
    /// (`--socket`) that stdio clients reach through `--connect`.
    Mcp {
        #[command(subcommand)]
        action: Option<McpAction>,
        /// Serve MCP (streamable HTTP at /mcp) on this Unix socket, owner-only, instead of
        /// stdio. Defaults to $XDG_RUNTIME_DIR/kibitzer/mcp.sock.
        #[arg(long, value_name = "PATH", num_args = 0..=1, conflicts_with = "connect")]
        socket: Option<Option<PathBuf>>,
        /// Serve MCP over stdio by forwarding to a `--socket` server at this path (same
        /// default), without loading any checks in this process.
        #[arg(long, value_name = "PATH", num_args = 0..=1)]
        connect: Option<Option<PathBuf>>,
    },
    /// Run kibitzer as an LSP server over stdio, publishing check results as diagnostics.
    Lsp,
    /// Manage the background daemon that caches check results across invocations.
    Daemon {
        #[command(subcommand)]
        action: DaemonAction,
    },
    /// Run a specific built-in analysis directly against a file (for wiring into
    /// .kibitzer/inspect.json's shell-command checks).
    Check {
        #[command(subcommand)]
        check: CheckCommand,
    },
    /// Explain one check (its Rust status, how to enable, suppress or report it), or `rust`
    /// for the overview the Rust summary note points at. Works offline.
    Explain {
        /// A check name, or `rust`.
        topic: String,
    },
    /// Summarize the PostToolUse hook log: firing counts, per-check pass/fail/blocked
    /// stats, and per-repo activity.
    Status {
        /// Re-enable repos whose resident architecture model was disabled.
        #[arg(long)]
        reset: bool,
    },
    /// Install kibitzer's PostToolUse hook into a Claude Code settings.json, merging
    /// with whatever hooks are already configured there, and add a short steering block
    /// to the agent instruction file (CLAUDE.md / AGENTS.md / GEMINI.md).
    Install {
        /// Install into ~/.claude/settings.json (all projects) instead of
        /// <cwd>/.claude/settings.json (this project only).
        #[arg(long)]
        global: bool,
        /// Print what would be written instead of writing it.
        #[arg(long)]
        dry_run: bool,
        /// Skip writing the steering block into CLAUDE.md / AGENTS.md / GEMINI.md.
        #[arg(long)]
        no_steering: bool,
    },
    /// Undo `install`: remove kibitzer's hooks from settings.json and its steering block
    /// from the instruction file(s), leaving everything else untouched.
    Uninstall {
        /// Uninstall from ~/.claude instead of the current project.
        #[arg(long)]
        global: bool,
        /// Print what would change instead of changing it.
        #[arg(long)]
        dry_run: bool,
    },
    /// Experimental test-effectiveness analysis; hidden until the G2 decision (Story 4.2.1c).
    #[command(hide = true)]
    Tests {
        #[command(subcommand)]
        action: test_effectiveness::cli::TestsCommand,
    },
    /// Shorthand for `architecture hotspots <PATH>`.
    Hotspots {
        /// Any path inside the repo to analyze.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
    /// Query the shared architecture model (packages, symbols, import edges) — export it
    /// as JSON, or render it as a diagram.
    Architecture {
        /// Load config from this file instead of walking upward for `.kibitzer/inspect.json`.
        /// Only `affected` reads config content; the other subcommands reject this flag.
        #[arg(long, value_name = "PATH", global = true)]
        config: Option<PathBuf>,
        #[command(subcommand)]
        action: ArchitectureAction,
    },
    /// Go-specific tooling: build-cost telemetry and package-focus JSON reports.
    Go {
        #[command(subcommand)]
        action: GoAction,
    },
    /// Atomic, verified, behavior-preserving code moves (Go): move files, rename a package,
    /// extract declarations, split a package, sync repo policy. See docs/go-pkg-move-ops.md.
    Refactor {
        #[command(subcommand)]
        action: go_refactor::RefactorAction,
    },
    /// Install, list, remove, or check the status of optional external checker plugins
    /// (see `src/plugin.rs`).
    Plugin {
        #[command(subcommand)]
        action: PluginAction,
    },
    /// Emit the JSON Schema for `.kibitzer/inspect.json` (derived from `config::Config`),
    /// for a `"$schema"` reference / editor autocomplete. See `schema/README.md`.
    Schema {
        /// File to write the schema to. Defaults to stdout.
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum PluginAction {
    /// Fetch, verify, and register a plugin from an HTTPS source or a local manifest path.
    Install {
        #[arg(value_parser = plugin::PluginName::parse)]
        name: plugin::PluginName,
        #[arg(long)]
        source: String,
        /// Re-run the fetch/verify/place/register pipeline even if this exact version is
        /// already installed.
        #[arg(long)]
        force: bool,
    },
    /// List every installed plugin.
    List,
    /// Delete a plugin's binary and registry entry.
    Remove {
        #[arg(value_parser = plugin::PluginName::parse)]
        name: plugin::PluginName,
        /// Proceed even if a local `.kibitzer/inspect.json` check still references this
        /// plugin by name.
        #[arg(long)]
        force: bool,
    },
    /// Report whether an installed plugin's binary is present and its checksum/version
    /// are still valid. With no `<name>`, reports on every installed plugin.
    Status {
        #[arg(value_parser = plugin::PluginName::parse)]
        name: Option<plugin::PluginName>,
    },
}

#[derive(Subcommand)]
enum GoAction {
    /// Cold and warm `go build -debug-actiongraph` summary for the module at `dir`, using a
    /// private GOCACHE. Prints a diagnostic and exits 0 on an unsupported Go version.
    BuildCost { dir: PathBuf },
    /// Print `go-package-focus` reports as JSON (see docs/go-package-focus.md).
    PackageFocus {
        dir: PathBuf,
        /// Evidence mode.
        #[arg(long, value_enum, default_value = "combined")]
        mode: go_package_focus::EvidenceMode,
    },
}

#[derive(Subcommand)]
enum ArchitectureAction {
    /// Build the repo's architecture model (packages, symbols, import edges) and write it
    /// as pretty-printed JSON.
    Export {
        /// Any path inside the repo to export (the repo root or a subdirectory).
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// Glob (relative to the repo root, `**` supported) restricting which packages are
        /// exported. Defaults to the whole repo.
        #[arg(long)]
        scope: Option<String>,
        /// File to write the ArchModel JSON to.
        #[arg(long)]
        out: PathBuf,
        /// Print the JSON that would be written instead of writing it.
        #[arg(long)]
        dry_run: bool,
        /// Include unexported (private) symbols. Default: excluded.
        #[arg(long)]
        include_private: bool,
    },
    /// Render a Component/Code-level diagram in Mermaid notation *inspired by* C4 — not a
    /// standards-conformant C4 Context/Container diagram.
    Diagram {
        /// Any path inside the repo to diagram (the repo root or a subdirectory).
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// Glob (relative to the repo root, `**` supported) restricting which packages are
        /// diagrammed. Defaults to the whole repo.
        #[arg(long)]
        scope: Option<String>,
        /// Diagram granularity: package-to-package boxes, or symbols nested inside their
        /// package's box.
        #[arg(long, value_enum, default_value_t = arch_diagram::DiagramLevel::Component)]
        level: arch_diagram::DiagramLevel,
        /// File to write the combined text-tree + Mermaid output to. Defaults to stdout.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Batch-only temporal-coupling report: file pairs that change together across git
    /// history, independent of any import/call relationship (see `change_coupling.rs`).
    /// Never wired into `default_checks()`/hook mode — this is a "look here"
    /// prioritization report, not a per-edit pass/fail check.
    ChangeCoupling {
        /// Any path inside the repo to analyze (the repo root or a subdirectory).
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// How many of the most recent non-merge commits to scan.
        #[arg(long, default_value_t = 1000)]
        limit: usize,
        /// How many top-coupled pairs to report.
        #[arg(long, default_value_t = 20)]
        top: usize,
    },
    /// Batch-only multi-bug root-cause clustering (see `root_cause_clusters.rs`): groups
    /// bug-fix commits (conventional-commit `fix:` prefix, or a `fix(es|ed)? #123` issue
    /// reference) that touch overlapping files, and cross-references each cluster against
    /// kibitzer's own current static findings for corroboration. A "look here" evidence
    /// report for a human or an LLM (e.g. the `reflect-and-fix` skill) to name the shared
    /// root cause — never asserted as fact here. Never wired into `default_checks()`/hook
    /// mode, same convention as `change-coupling`.
    RootCauseClusters {
        /// Any path inside the repo to analyze (the repo root or a subdirectory).
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// How many of the most recent non-merge commits to scan for bug fixes.
        #[arg(long, default_value_t = 1000)]
        limit: usize,
        /// How many top clusters to report, same convention as `change-coupling --top`.
        #[arg(long, default_value_t = 20)]
        top: usize,
    },
    /// Batch-only git-churn × complexity hotspot report (see `hotspots.rs`): scores every
    /// Go and Rust file touched in the scanned window by revisions × complexity, the technique
    /// behind CodeScene. A "look here" prioritization report — which files are both
    /// complex and frequently changed, i.e. where incidents concentrate — never a
    /// pass/fail check. Never wired into `default_checks()`/hook mode, same convention as
    /// `change-coupling`/`root-cause-clusters`.
    Hotspots {
        /// Any path inside the repo to analyze (the repo root or a subdirectory).
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// How many of the most recent non-merge commits to scan.
        #[arg(long, default_value_t = HISTORY_LIMIT)]
        limit: usize,
        /// How many top-scoring files to report, same convention as `change-coupling --top`.
        #[arg(long, default_value_t = TOP_HOTSPOTS)]
        top: usize,
        /// Exclude test code from the report: `_test.go` files, and Rust test items and test directories.
        #[arg(long)]
        exclude_tests: bool,
        /// Exclude files whose repo-root-relative path matches this glob (repeatable). Anchored at
        /// the repo root, so use `**/*_gen.go` rather than `*_gen.go`; unusable patterns match nothing.
        #[arg(long = "exclude-glob", value_name = "GLOB")]
        exclude_globs: Vec<String>,
    },
    /// Prints the packages (Go) and crates (Rust) affected by the working-tree diff against
    /// `--base`: those holding a changed file plus everything that depends on them (Go import
    /// graph, Cargo manifest graph), or the `__ALL__` bail-out sentinel when the diff cannot be
    /// safely narrowed — see `affected.rs`. Unlike every other `ArchitectureAction` variant,
    /// this subcommand's stdout is load-bearing for a CI consumer
    /// (`go test $(kibitzer architecture affected --base ... --lang go)`), not a "report,
    /// don't gate" prioritization list.
    ///
    /// Prints one package or crate per line, or the literal `__ALL__` if the diff can't be
    /// safely narrowed. IMPORTANT: guard callers with `[ -z "$PKGS" ] && exit 0`
    /// before passing output to `go test $PKGS` — an unguarded empty result silently
    /// becomes `go test` with no args, which runs whatever package `cwd` resolves to
    /// instead of skipping. The default (`--lang auto`) analyzes every language the repo has
    /// (Go from `go.mod`/`go.work`, Rust from `Cargo.toml`, at any depth) and prints Go import
    /// paths and crate names in ONE sorted list: in a repo with both, an unguarded
    /// `go test $(...)` also receives crate names, so pass `--lang go` or `--lang rust` to feed
    /// a single toolchain.
    Affected {
        /// Any path inside the repo to analyze (the repo root or a subdirectory).
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// The base ref (branch, tag, or SHA) to diff the working tree against.
        #[arg(long)]
        base: String,
        /// Which languages to analyze: `auto` (default; every language with a manifest in the
        /// repo, results merged), `go`, or `rust` (crate names for `cargo test -p`).
        #[arg(long, value_enum, default_value_t = affected::AffectedLang::Auto)]
        lang: affected::AffectedLang,
    },
    /// Read-only what-if for splitting one Go package into several: reports import cycles
    /// the split would create, identifiers that would need exporting, callers to rewrite,
    /// hard blockers (init(), build tags, cgo, shared unexported state), and before/after
    /// distinct-package reverse-dependency counts. Abstains (with a reason) rather than
    /// guessing when the model can't support an answer. Advisory, not a gate: exits 0 even
    /// for an infeasible split. See also `kibitzer check go-package-focus`.
    ///
    /// `--partition NAME=file1.go,file2.go` (repeat per part; file names must not contain
    /// `,` or `=`). Files are repo-root-relative or relative to the package directory.
    SplitSim {
        /// Package key as it appears in the model (the Go import path).
        package: String,
        /// One part: `NAME=file1.go,file2.go`. Repeat for each part (at least two).
        #[arg(
            long = "partition",
            required_unless_present = "suggest",
            conflicts_with = "suggest"
        )]
        partitions: Vec<String>,
        /// Propose candidate partitions (receiver types kept with their methods) and report
        /// each one's feasibility, instead of simulating a partition you supply.
        #[arg(long)]
        suggest: bool,
        /// Directory to model (the Go module root); partition files are relative to it.
        #[arg(long, default_value = ".")]
        path: PathBuf,
        /// `json` (machine-readable) or `text`.
        #[arg(long, default_value = "json")]
        format: String,
        /// Max symbols/sites listed per cycle edge or surface entry; the rest are
        /// summarized as `(+N more)`.
        #[arg(long, default_value_t = split_sim::DEFAULT_MAX_REF_SITES)]
        max_ref_sites: usize,
    },
}

#[derive(Subcommand)]
enum CheckCommand {
    /// Turn an opt-in check on in `.kibitzer/inspect.json` (or re-enable a default you
    /// disabled); `<family> --lang <language>` acts on that language's checks of a family.
    /// Exit codes: 0 done or no-op, 1 unknown name, 2 refused, 3 config not plain JSON,
    /// 4 write failed.
    Enable {
        /// A check name, or a check family (e.g. `sentinel-return`) together with `--lang`.
        name: String,
        /// Act on this language's checks of a family (go, typescript, tsx, javascript, python,
        /// java, kotlin), or narrow a whole-repo opt-in check to it.
        #[arg(long)]
        lang: Option<String>,
        /// Print the change and write nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Turn a check off in `.kibitzer/inspect.json`. A Go/Java name disables only that entry;
    /// pass `--rust` to disable its Rust sibling instead.
    Disable {
        /// A check name, or a check family (e.g. `sentinel-return`) together with `--lang`.
        name: String,
        /// Resolve a Go/Java name to its Rust sibling first.
        #[arg(long)]
        rust: bool,
        /// Act on this language's checks of a family, or narrow a whole-repo opt-in check to it.
        #[arg(long)]
        lang: Option<String>,
        /// Print the change and write nothing.
        #[arg(long)]
        dry_run: bool,
    },
    /// Run a natively implemented checker (see `checker::registry()`) against a file.
    Native { name: String, file: PathBuf },
    /// Run a whole-repo architecture/declaration checker (see
    /// `architecture_checks::registry()`/`declaration_checks::registry()`, resolved via
    /// `check::lookup_any_architecture_checker`) directly against a directory, without
    /// needing a `.kibitzer/inspect.json` check entry for it.
    Architecture { name: String, dir: PathBuf },
    /// List natively implemented checkers available to reference from
    /// `.kibitzer/inspect.json`'s `checker` field. In a Rust repo (or with `--language rust`
    /// or `--status`) a per-check Rust coverage section follows.
    List {
        /// Only list this language's checks plus language-agnostic ones; `rust` also adds the
        /// Rust coverage section even when the repo has no `.rs` file, and the other table
        /// languages (go, typescript, javascript, python, java, kotlin) add a per-family
        /// parity section.
        #[arg(long)]
        language: Option<String>,
        /// Only list coverage lines with this status slug (for example `opt-in-off`); ignored by the
        /// non-Rust parity section.
        #[arg(long)]
        status: Option<String>,
        /// Print the Rust coverage as one JSON array (needs `--language rust`) instead of text.
        #[arg(long)]
        json: bool,
    },
    /// Print `<field>\t<name>` for every checker in all four registries, where `<field>` is
    /// the `.kibitzer/inspect.json` key that resolves it, plus `default\t<name>` for each
    /// `default_checks()` entry. Internal: feeds `scripts/registry-diff-gate.sh` and
    /// `scripts/rust-backtest.sh`.
    #[command(hide = true)]
    Names,
    /// Cross-file (repo-wide) duplicate-code detection — see #28. `duplicate-code`
    /// (the `Checker` registered under that name) only compares a file against
    /// itself; this pools the same line-window hashing across every file under `dir`
    /// matching `DuplicateCodeChecker::file_globs()` instead, catching the same logic
    /// copy-pasted across call sites in any of those languages.
    Duplicates { dir: PathBuf },
    /// Backtests a checker (or "all") against file edits reconstructed from Claude
    /// Code session transcripts, to validate it against real historical edits before
    /// shipping it. See docs/backtesting.md.
    Backtest {
        /// Checker name from `checker::registry()`, a `syntax-rules` rule id (e.g.
        /// `replace-magic-literal`), or "all" to run every checker.
        name: String,
        /// Directory of `<session>/*.jsonl` transcripts (default: `~/.claude/projects`).
        #[arg(long)]
        transcripts_dir: Option<PathBuf>,
        /// Only report findings introduced by the edit itself, dropping ones that
        /// also fired against the pre-edit content.
        #[arg(long)]
        only_new: bool,
    },
    /// Review or drain the local queue of suspected-false-positive reports filed via the
    /// `report_false_positive` MCP tool (see `docs/reporting-false-positives.md`).
    FalsePositives {
        #[command(subcommand)]
        action: FalsePositivesAction,
    },
}

#[derive(Subcommand)]
enum FalsePositivesAction {
    /// Print every queued report, formatted ready to paste under a
    /// `docs/<check>-false-positives.md`'s `## Log` heading, grouped by check name.
    List {
        /// Only list reports for this check name.
        #[arg(long)]
        check: Option<String>,
    },
    /// Delete the queue file — do this only after its entries have been triaged into the
    /// right `docs/<check>-false-positives.md` file(s).
    Clear,
}

#[derive(Subcommand)]
enum McpAction {
    /// Print the name of every tool the MCP server exposes, one per line.
    List,
}

#[derive(Subcommand)]
enum DaemonAction {
    /// Run the daemon in the foreground (background it yourself: `&`, systemd, launchd).
    Start,
    /// Ask a running daemon to shut down.
    Stop,
    /// Report whether a daemon is currently reachable.
    Status,
}

/// Native checker names an effective config (defaults overlaid by the repo's inspect.json)
/// runs; a config that fails to load falls back to the built-in defaults so `check list` still works.
fn enabled_checker_names() -> Vec<String> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let checks = config::find_effective_config(&cwd)
        .map(|(c, _)| c.checks)
        .unwrap_or_else(|_| config::default_checks());
    checks.into_iter().filter_map(|c| c.checker).collect()
}

/// True when `checker` applies to `wanted` or to no particular language.
/// A checker's parse `language()` is `None` for text-only checks like `go-file-size`, so its
/// target language is also read from the file extensions its globs name.
fn checker_targets_language(checker: &dyn checker::Checker, wanted: checker::Language) -> bool {
    let mut targeted = checker.language().into_iter().collect::<Vec<_>>();
    targeted.extend(
        checker
            .file_globs()
            .iter()
            .filter(|g| !g.starts_with('!'))
            .filter_map(|g| g.rsplit_once("*.").map(|(_, ext)| ext))
            .filter_map(checker::Language::from_extension),
    );
    targeted.is_empty() || targeted.contains(&wanted)
}

/// The Rust coverage section for `check list` over the effective config of the working
/// directory (built-in defaults when the config fails to load, as `enabled_checker_names`).
fn rust_coverage_section(language: Option<&str>, status: Option<&str>) -> Option<String> {
    rust_coverage_section_in(&rust_coverage::cwd_root(), language, status)
}

fn rust_coverage_section_in(
    cwd: &Path,
    language: Option<&str>,
    status: Option<&str>,
) -> Option<String> {
    let (config, root) = config::find_effective_config(cwd).unwrap_or_else(|_| {
        let config = config::Config {
            checks: config::default_checks(),
            ..Default::default()
        };
        (config, cwd.to_path_buf())
    });
    rust_coverage::list_section(&config, &root, language, status)
}

/// One summary line per test-quality rule: the languages its instances support and whether any is on.
fn print_test_quality_rule_summary(enabled: &[String]) {
    const RULES: &[&str] = &["test-no-assertion", "test-tautology", "test-mock-only"];
    let registry = checker::registry();
    for rule in RULES {
        let instances: Vec<_> = registry
            .iter()
            .filter(|c| c.name().starts_with(rule))
            .collect();
        if instances.is_empty() {
            continue;
        }
        let languages: Vec<String> = instances
            .iter()
            .filter_map(|c| c.language())
            .map(|l| format!("{l:?}"))
            .collect();
        let on = instances
            .iter()
            .any(|c| enabled.iter().any(|n| n == c.name()));
        println!(
            "{rule} (rule): languages: {} (state: {})",
            languages.join(", "),
            if on { "on" } else { "off" }
        );
    }
}

fn main() -> Result<ExitCode> {
    let cli = Cli::parse();
    match cli.command {
        Command::Run {
            dir,
            trigger,
            no_inline_ignores,
            deny_blocking_suppression,
            config,
            notes,
            json,
        } => run::run_batch(
            dir,
            &trigger,
            if no_inline_ignores {
                inline_ignores::InlineIgnoreMode::Disabled
            } else {
                inline_ignores::InlineIgnoreMode::Apply
            },
            deny_blocking_suppression,
            config.as_deref(),
            notes,
            json,
        ),
        Command::Version => {
            println!("kibitzer {}", env!("CARGO_PKG_VERSION"));
            Ok(ExitCode::SUCCESS)
        }
        Command::Hook => hook::run_hook(),
        Command::Mcp {
            action: Some(McpAction::List),
            ..
        } => {
            for name in mcp::tool_names() {
                println!("{name}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Mcp {
            socket, connect, ..
        } => {
            let rt = tokio::runtime::Runtime::new()?;
            let path_or_default = mcp_socket::socket_path_or_default;
            match (socket, connect) {
                (Some(path), _) => {
                    rt.block_on(mcp_socket::run_mcp_socket_server(path_or_default(path)?))?
                }
                (None, Some(path)) => {
                    rt.block_on(mcp_bridge::run_mcp_bridge(path_or_default(path)?))?
                }
                (None, None) => rt.block_on(mcp::run_mcp_server())?,
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Lsp => {
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(lsp::run_lsp_server())?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Daemon { action } => match action {
            DaemonAction::Start => match daemon::socket_path() {
                Ok(socket) => {
                    daemon::run_daemon(&socket)?;
                    Ok(ExitCode::SUCCESS)
                }
                Err(rejected) => {
                    eprintln!("[kibitzer] refusing to start a daemon: {rejected}");
                    Ok(ExitCode::from(1))
                }
            },
            DaemonAction::Stop => {
                match daemon::shutdown() {
                    daemon::ShutdownOutcome::Stopped => println!("[kibitzer] daemon stopped"),
                    daemon::ShutdownOutcome::Killed => {
                        println!("[kibitzer] daemon was not responding; terminated it");
                    }
                    daemon::ShutdownOutcome::Unresponsive { pid } => {
                        println!(
                            "[kibitzer] daemon{} is not responding and could not be verified as a kibitzer daemon; stop it by hand",
                            pid.map(|p| format!(" (pid {p})")).unwrap_or_default()
                        );
                        return Ok(ExitCode::from(1));
                    }
                    daemon::ShutdownOutcome::NotRunning => {
                        println!("[kibitzer] no daemon was running");
                    }
                    daemon::ShutdownOutcome::UntrustedDir(rejected) => {
                        println!("[kibitzer] {}", daemon::untrusted_message(&rejected));
                        return Ok(ExitCode::from(1));
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            DaemonAction::Status => {
                match daemon::state() {
                    Ok(daemon::DaemonState::Running) => println!("[kibitzer] daemon is running"),
                    Ok(daemon::DaemonState::NotRunning) => println!("[kibitzer] no daemon running"),
                    Ok(daemon::DaemonState::NotResponding { pid }) => {
                        println!(
                            "[kibitzer] daemon not responding{}",
                            pid.map(|p| format!(" (pid {p})")).unwrap_or_default()
                        );
                        return Ok(ExitCode::from(1));
                    }
                    Err(rejected) => {
                        println!("[kibitzer] {}", daemon::untrusted_message(&rejected));
                        return Ok(ExitCode::from(1));
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
        },
        Command::Check { check } => match check {
            CheckCommand::List {
                language,
                status,
                json: true,
            } => {
                let cwd = rust_coverage::cwd_root();
                let (config, _) = config::find_effective_config(&cwd).unwrap_or_else(|_| {
                    let c = config::Config {
                        checks: config::default_checks(),
                        ..Default::default()
                    };
                    (c, cwd.clone())
                });
                if language.as_deref().and_then(checker::Language::from_name)
                    != Some(checker::Language::Rust)
                {
                    eprintln!("kibitzer: --json needs --language rust");
                    return Ok(ExitCode::from(2));
                }
                match rust_coverage::coverage_json(&config, status.as_deref()) {
                    Ok(v) => {
                        println!("{}", serde_json::to_string_pretty(&v)?);
                        Ok(ExitCode::SUCCESS)
                    }
                    Err(e) => {
                        eprintln!("kibitzer: {e}");
                        Ok(ExitCode::from(2))
                    }
                }
            }
            CheckCommand::List {
                language, status, ..
            } => {
                let wanted = match language
                    .as_deref()
                    .map(|l| (l, checker::Language::from_name(l)))
                {
                    Some((raw, None)) => {
                        let valid: Vec<String> = checker::Language::ALL
                            .iter()
                            .map(|l| format!("{l:?}"))
                            .collect();
                        eprintln!(
                            "kibitzer: unknown language \"{raw}\"; valid: {}",
                            valid.join(", ")
                        );
                        return Ok(ExitCode::from(2));
                    }
                    other => other.and_then(|(_, l)| l),
                };
                // Canonical name so aliases like `rs` reach the Rust coverage section.
                let language = wanted.map(|l| format!("{l:?}"));
                let enabled = enabled_checker_names();
                // `inventory` iterates in link order, which differs between builds.
                let mut checkers = checker::registry();
                checkers.sort_by(|a, b| a.name().cmp(b.name()));
                for checker in checkers {
                    let language_name = checker
                        .language()
                        .map(|l| format!("{l:?}"))
                        .unwrap_or_else(|| "any".to_string());
                    // `--language` narrows to that language plus language-agnostic checks.
                    if let Some(wanted) = wanted
                        && !checker_targets_language(checker.as_ref(), wanted)
                    {
                        continue;
                    }
                    let language = language_name;
                    let state = if enabled.iter().any(|n| n == checker.name()) {
                        "on"
                    } else {
                        "off"
                    };
                    println!(
                        "{}: {} (language: {language}, globs: {}, state: {state})",
                        checker.name(),
                        checker.description(),
                        checker.file_globs().join(", ")
                    );
                }
                print_test_quality_rule_summary(&enabled);
                if let Some(section) = rust_coverage_section(language.as_deref(), status.as_deref())
                {
                    println!("{section}");
                }
                if let Some(section) = wanted
                    .and_then(|l| language_parity::list::section(l, &config::default_checks()))
                {
                    print!("{section}");
                }
                Ok(ExitCode::SUCCESS)
            }
            CheckCommand::Enable {
                name,
                lang,
                dry_run,
            } => {
                let cwd = std::env::current_dir().unwrap_or_default();
                let code = check_enable::run(
                    check_enable::Action::Enable,
                    &name,
                    false,
                    lang.as_deref(),
                    dry_run,
                    &cwd,
                );
                Ok(ExitCode::from(code))
            }
            CheckCommand::Disable {
                name,
                rust,
                lang,
                dry_run,
            } => {
                let cwd = std::env::current_dir().unwrap_or_default();
                let code = check_enable::run(
                    check_enable::Action::Disable,
                    &name,
                    rust,
                    lang.as_deref(),
                    dry_run,
                    &cwd,
                );
                Ok(ExitCode::from(code))
            }
            CheckCommand::Names => {
                for name in registry_names() {
                    println!("{}\t{}", name.0, name.1);
                }
                Ok(ExitCode::SUCCESS)
            }
            CheckCommand::Native { name, file } => {
                let checker = checker::lookup(&name)
                    .with_context(|| format!("no checker named '{name}' registered"))?;
                let source = match std::fs::read_to_string(&file) {
                    Ok(source) => source,
                    Err(_) if file.is_symlink() && checker.inspects_unreadable_paths() => {
                        String::new()
                    }
                    Err(err) => {
                        return Err(err).with_context(|| format!("reading {}", file.display()));
                    }
                };
                let cache = checker::GrammarCache::new();
                let tree = match checker.language() {
                    Some(language) => match cache.parse(language, &source) {
                        Ok(tree) => Some(tree),
                        Err(err) => match checker::rust_cap_of(&err) {
                            Some(cap) => {
                                rust_syntax::record_skip(&file, cap);
                                return Ok(ExitCode::SUCCESS);
                            }
                            None => return Err(err),
                        },
                    },
                    None => None,
                };
                let ctx = checker::CheckContext {
                    source: &source,
                    tree: tree.as_ref(),
                };
                let findings = checker.check(&file, &ctx)?;
                if findings.is_empty() {
                    Ok(ExitCode::SUCCESS)
                } else {
                    for finding in &findings {
                        println!(
                            "{}:{}: {}",
                            display_path(&file),
                            finding.line,
                            strip_unsafe_with_paths(&finding.message, &[&file])
                        );
                    }
                    Ok(ExitCode::from(1))
                }
            }
            CheckCommand::Architecture { name, dir } => run_architecture_cli(&name, &dir),
            CheckCommand::Duplicates { dir } => run_duplicates_cli(&dir),
            CheckCommand::Backtest {
                name,
                transcripts_dir,
                only_new,
            } => {
                let dir = transcripts_dir
                    .or_else(backtest::default_projects_dir)
                    .context("no transcripts directory given and $HOME is unset")?;
                let transcripts = backtest::discover_transcripts(&dir)
                    .with_context(|| format!("discovering transcripts under {}", dir.display()))?;
                let target = backtest::resolve_target(&name)?;
                let cache_path = backtest::default_cache_path();
                let mut cache = backtest::BacktestCache::load(&cache_path);
                let mut report = backtest::run_backtest(
                    &transcripts,
                    &target.checker_names,
                    only_new,
                    &mut cache,
                )?;
                cache.save(&cache_path)?;
                if let Some(rule_id) = &target.rule_id {
                    backtest::retain_rule(&mut report.findings, rule_id);
                }
                println!(
                    "[kibitzer] scanned {} transcript(s), checked {} snapshot(s), {} edit(s) unreconstructable",
                    report.stats.transcripts_scanned,
                    report.stats.snapshots_checked,
                    report.stats.edits_unreconstructable
                );
                for finding in &report.findings {
                    println!(
                        "{}#{} {}:{}: [{}]{} {}",
                        finding.transcript.display(),
                        finding.seq,
                        finding.file_path.display(),
                        finding.line,
                        finding.checker,
                        if finding.pre_existing {
                            " (pre-existing)"
                        } else {
                            ""
                        },
                        finding.message
                    );
                }
                if report.findings.iter().any(|f| !f.pre_existing) {
                    Ok(ExitCode::from(1))
                } else {
                    Ok(ExitCode::SUCCESS)
                }
            }
            CheckCommand::FalsePositives { action } => match action {
                FalsePositivesAction::List { check } => {
                    let path = false_positive::default_queue_path();
                    let mut reports = false_positive::read_reports(&path)
                        .with_context(|| format!("reading {}", path.display()))?;
                    if let Some(check) = &check {
                        reports.retain(|r| &r.check_name == check);
                    }
                    if reports.is_empty() {
                        println!(
                            "[kibitzer] no queued false-positive reports at {}",
                            path.display()
                        );
                        return Ok(ExitCode::SUCCESS);
                    }
                    reports
                        .sort_by(|a, b| a.check_name.cmp(&b.check_name).then(a.date.cmp(&b.date)));
                    let mut current_check: Option<&str> = None;
                    for report in &reports {
                        if current_check != Some(report.check_name.as_str()) {
                            println!("## docs/{}-false-positives.md\n", report.check_name);
                            current_check = Some(report.check_name.as_str());
                        }
                        println!("{}", false_positive::format_markdown_entry(report));
                    }
                    Ok(ExitCode::SUCCESS)
                }
                FalsePositivesAction::Clear => {
                    let path = false_positive::default_queue_path();
                    if path.exists() {
                        std::fs::remove_file(&path)
                            .with_context(|| format!("removing {}", path.display()))?;
                        println!("[kibitzer] cleared {}", path.display());
                    } else {
                        println!("[kibitzer] no queue file at {}", path.display());
                    }
                    Ok(ExitCode::SUCCESS)
                }
            },
        },
        Command::Explain { topic } => {
            let cwd = rust_coverage::cwd_root();
            let config = config::find_effective_config(&cwd)
                .map(|(c, _)| c)
                .unwrap_or_else(|_| config::Config {
                    checks: config::default_checks(),
                    ..Default::default()
                });
            let (code, lines) = explain::explain(&topic, &config);
            for line in &lines {
                if code == explain::EXIT_OK {
                    println!("{line}");
                } else {
                    eprintln!("kibitzer: {line}");
                }
            }
            Ok(ExitCode::from(code))
        }
        Command::Status { reset: false } => status::run_status(),
        Command::Status { reset: true } => status::reset_resident_disables(),
        Command::Install {
            global,
            dry_run,
            no_steering,
        } => install::run_install(global, dry_run, no_steering),
        Command::Uninstall { global, dry_run } => install::run_uninstall(global, dry_run),
        Command::Hotspots { path } => run_hotspots(&path, HISTORY_LIMIT, TOP_HOTSPOTS, false, &[]),
        Command::Architecture { config, action } => {
            if config.is_some() && !matches!(action, ArchitectureAction::Affected { .. }) {
                anyhow::bail!(
                    "--config is only used by `kibitzer architecture affected`; \
                     the other architecture subcommands work without a config"
                );
            }
            match action {
                ArchitectureAction::Export {
                    path,
                    scope,
                    out,
                    dry_run,
                    include_private,
                } => arch_export::run_export(path, scope, out, dry_run, include_private),
                ArchitectureAction::Diagram {
                    path,
                    scope,
                    level,
                    out,
                } => arch_diagram::run_diagram(path, scope, level, out),
                ArchitectureAction::ChangeCoupling { path, limit, top } => {
                    run_change_coupling(&path, limit, top)
                }
                ArchitectureAction::RootCauseClusters { path, limit, top } => {
                    run_root_cause_clusters(&path, limit, top)
                }
                ArchitectureAction::Hotspots {
                    path,
                    limit,
                    top,
                    exclude_tests,
                    exclude_globs,
                } => run_hotspots(&path, limit, top, exclude_tests, &exclude_globs),
                ArchitectureAction::Affected { path, base, lang } => {
                    run_affected(&path, &base, config.as_deref(), lang)
                }
                ArchitectureAction::SplitSim {
                    package,
                    partitions,
                    suggest,
                    path,
                    format,
                    max_ref_sites,
                } => run_split_sim(
                    &path,
                    &package,
                    &partitions,
                    suggest,
                    &format,
                    max_ref_sites,
                ),
            }
        }
        Command::Go { action } => match action {
            GoAction::BuildCost { dir } => run_go_build_cost(&dir),
            GoAction::PackageFocus { dir, mode } => run_go_package_focus(&dir, mode),
        },
        Command::Refactor { action } => go_refactor::run_refactor(action),
        Command::Plugin { action } => match action {
            PluginAction::Install {
                name,
                source,
                force,
            } => plugin::install_plugin(&name, &source, force),
            PluginAction::List => {
                let plugins = plugin::list_plugins()?;
                print_plugin_list(&plugins);
                Ok(ExitCode::SUCCESS)
            }
            PluginAction::Remove { name, force } => plugin::remove_plugin(&name, force),
            PluginAction::Status { name } => match name {
                Some(name) => {
                    let report = plugin::plugin_status(&name)?;
                    println!("{}", format_plugin_status_line(&report));
                    Ok(ExitCode::SUCCESS)
                }
                None => {
                    let plugins = plugin::list_plugins()?;
                    if plugins.is_empty() {
                        println!("[kibitzer] no plugins installed");
                    } else {
                        for installed in &plugins {
                            let report = plugin::plugin_status(&installed.name)?;
                            println!("{}", format_plugin_status_line(&report));
                        }
                    }
                    Ok(ExitCode::SUCCESS)
                }
            },
        },
        Command::Schema { out } => schema::run_schema(out),
        Command::Tests { action } => test_effectiveness::cli::run(action),
    }
}

/// `kibitzer plugin list`'s rendering (Task 3.3.1a): one line per plugin, or the exact
/// literal `[kibitzer] no plugins installed` when the registry is empty (Story 3.1.1's AC).
fn print_plugin_list(plugins: &[plugin::InstalledPlugin]) {
    if plugins.is_empty() {
        println!("[kibitzer] no plugins installed");
        return;
    }
    for installed in plugins {
        println!(
            "{} v{} — {}",
            installed.name,
            installed.version,
            installed.binary_path.display()
        );
    }
}

/// `kibitzer plugin status`'s per-plugin rendering (Task 3.3.1b): `ok` when the binary is
/// present, its hash matches, and it's version-compatible; otherwise the specific failing
/// dimension(s), always containing the literal substring `binary missing` when the file is
/// gone.
fn format_plugin_status_line(report: &plugin::PluginStatusReport) -> String {
    let name = &report.installed.name;
    let version = &report.installed.version;
    if !report.binary_present {
        return format!(
            "{name} v{version}: binary missing (expected at {})",
            report.installed.binary_path.display()
        );
    }
    if report.hash_matches && report.version_compatible {
        return format!("{name} v{version}: ok");
    }
    let mut issues = Vec::new();
    if !report.hash_matches {
        issues.push("hash mismatch");
    }
    if !report.version_compatible {
        issues.push("incompatible with the currently running kibitzer version");
    }
    format!("{name} v{version}: {}", issues.join(", "))
}

fn run_go_build_cost(dir: &Path) -> Result<ExitCode> {
    match go_build_cost::run_build_cost(dir)? {
        go_build_cost::BuildCostOutcome::Report(report) => print!("{report}"),
        go_build_cost::BuildCostOutcome::Skipped(diagnostic) => println!("{diagnostic}"),
    }
    Ok(ExitCode::SUCCESS)
}

fn resolve_max_type_nodes(dir: &Path) -> Result<usize> {
    Ok(config::find_config(dir)?
        .and_then(|(cfg, _)| cfg.architecture.go_package_focus_max_type_nodes)
        .unwrap_or(go_package_focus::DEFAULT_MAX_TYPE_NODES))
}

fn run_go_package_focus(dir: &Path, mode: go_package_focus::EvidenceMode) -> Result<ExitCode> {
    let files =
        check::walk_and_collect_files(dir).with_context(|| format!("walking {}", dir.display()))?;
    let model = check::build_arch_model_for_check(dir, &files, true)
        .with_context(|| format!("building architecture model for {}", dir.display()))?;
    let max_type_nodes = resolve_max_type_nodes(dir)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&go_package_focus::analyze_with_cap(
            &model,
            mode,
            max_type_nodes
        ))?
    );
    Ok(ExitCode::SUCCESS)
}

/// `(config field, name)` for every checker in the four registries, sorted and deduplicated.
fn registry_names() -> std::collections::BTreeSet<(&'static str, String)> {
    let mut names = std::collections::BTreeSet::new();
    let mut add = |field: &'static str, name: &str| {
        names.insert((field, name.to_string()));
    };
    checker::registry()
        .iter()
        .for_each(|c| add("checker", c.name()));
    let arch = "architecture_checker";
    architecture_checks::registry()
        .iter()
        .for_each(|c| add(arch, c.name()));
    architecture_checks::model_registry()
        .iter()
        .for_each(|c| add(arch, c.name()));
    declaration_checks::registry()
        .iter()
        .for_each(|c| add(arch, c.name()));
    config::default_checks()
        .iter()
        .for_each(|c| add("default", &c.name));
    names
}

/// `kibitzer check architecture <name> <dir>` (Story 1.2.2): runs one whole-repo
/// architecture/declaration checker directly against `dir`, bypassing `.kibitzer/inspect.json`'s
/// `checks` list entirely — `name` only needs to be registered in
/// `architecture_checks::registry()`/`declaration_checks::registry()`, not referenced by
/// any configured check. `dir`'s own `.kibitzer/inspect.json` (if any) still supplies the
/// `ArchitectureConfig` (`components`/`dependency_rules`/etc.) the checker runs against,
/// same as batch mode; an absent config just means an empty one (most checkers report no
/// findings against zero declared components/rules).
///
/// Extracted as a plain function (rather than inlined in the `match` arm) so it's directly
/// callable from `#[cfg(test)]` — `main.rs` has no subprocess-test precedent to match
/// (Task 1.2.2c).
fn run_architecture_cli(name: &str, dir: &Path) -> Result<ExitCode> {
    let Some(any_checker) = check::lookup_any_architecture_checker(name) else {
        eprintln!("no architecture checker named '{name}' registered");
        return Ok(ExitCode::from(1));
    };

    let files =
        check::walk_and_collect_files(dir).with_context(|| format!("walking {}", dir.display()))?;
    let arch_config = config::find_config(dir)?
        .map(|(config, _)| config.architecture)
        .unwrap_or_default();

    let findings = match any_checker {
        check::AnyArchitectureChecker::Import(checker) => {
            let graph = import_graph::build(dir, &files)
                .with_context(|| format!("building import graph for {}", dir.display()))?;
            let model = check::model_for_import_checker(checker.as_ref(), dir, &files)
                .with_context(|| format!("building architecture model for {}", dir.display()))?;
            checker.check(&graph, &arch_config, model.as_ref())
        }
        check::AnyArchitectureChecker::Model(checker) => {
            let model =
                check::build_arch_model_for_check(dir, &files, checker.needs_private_symbols())
                    .with_context(|| {
                        format!("building architecture model for {}", dir.display())
                    })?;
            checker.check(&model, &arch_config)
        }
        check::AnyArchitectureChecker::Declaration(checker) => {
            let components = arch_config.effective_components();
            let graph = declarations::build(dir, &files, &components)
                .with_context(|| format!("building declaration graph for {}", dir.display()))?;
            checker.check(&graph, &arch_config)
        }
    };
    let findings = encapsulate_variable::drop_inline_ignored(findings, name);

    if findings.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }

    let dir_marker = dir.join("_");
    for finding in &findings {
        let location = match (&finding.file, finding.line) {
            (Some(file), Some(line)) => format!("{}:{}: ", display_path(file), line),
            (Some(file), None) => format!("{}: ", display_path(file)),
            (None, _) => String::new(),
        };
        // The message can name package directories under `dir`, so escape those siblings too.
        let mut paths: Vec<&Path> = vec![dir_marker.as_path()];
        paths.extend(finding.file.as_deref());
        println!(
            "{location}{}",
            strip_unsafe_with_paths(&finding.message, &paths)
        );
    }
    Ok(ExitCode::from(1))
}

/// `kibitzer architecture change-coupling`: reports temporal coupling (see
/// `change_coupling.rs`) over `path`'s git history. Always exits `ExitCode::SUCCESS` when
/// the analysis itself succeeds, regardless of what it finds — same "report, don't
/// gate" convention as `run_export` (no pass/fail concept for a prioritization report).
fn run_change_coupling(path: &Path, limit: usize, top: usize) -> Result<ExitCode> {
    let pairs = change_coupling::analyze(path, limit, top)
        .with_context(|| format!("analyzing change coupling for {}", path.display()))?;

    if pairs.is_empty() {
        println!("[kibitzer] no coupled file pairs found above threshold");
        return Ok(ExitCode::SUCCESS);
    }

    for pair in &pairs {
        println!(
            "{:.0}% coupled ({}/{} shared revisions): {} <-> {}",
            pair.coupling * 100.0,
            pair.shared_commits,
            pair.revisions_a + pair.revisions_b - pair.shared_commits,
            pair.file_a,
            pair.file_b
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// `kibitzer architecture root-cause-clusters`: prints each cluster's evidence packet (see
/// `root_cause_clusters.rs`). Same "report, don't gate" convention as `run_change_coupling`
/// — always `ExitCode::SUCCESS` when the analysis itself succeeds.
fn run_root_cause_clusters(path: &Path, limit: usize, top: usize) -> Result<ExitCode> {
    let clusters = root_cause_clusters::analyze(path, limit, top)
        .with_context(|| format!("analyzing root-cause clusters for {}", path.display()))?;

    if clusters.is_empty() {
        println!("[kibitzer] no multi-commit bug-fix clusters found");
        return Ok(ExitCode::SUCCESS);
    }

    for (i, cluster) in clusters.iter().enumerate() {
        println!(
            "cluster {}: {} bug-fix commits, {} shared file(s)",
            i + 1,
            cluster.commit_shas.len(),
            cluster.shared_files.len()
        );
        for (sha, subject) in cluster.commit_shas.iter().zip(&cluster.commit_subjects) {
            println!("  {} {subject}", &sha[..sha.len().min(12)]);
        }
        for file in &cluster.shared_files {
            println!("  shared: {file}");
        }
        for pair in &cluster.coupled_pairs {
            println!(
                "  {:.0}% coupled: {} <-> {}",
                pair.coupling * 100.0,
                pair.file_a,
                pair.file_b
            );
        }
        match &cluster.corroborating_finding {
            Some(finding) => println!("  corroborated by: {finding}"),
            None => println!("  corroboration: none (co-change only)"),
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `kibitzer architecture hotspots`: reports the git-churn × complexity hotspot score
/// (see `hotspots.rs`) over `path`'s git history. Same "report, don't gate" convention
/// as `run_change_coupling`/`run_root_cause_clusters` — always `ExitCode::SUCCESS` when
/// the analysis itself succeeds.
fn run_hotspots(
    path: &Path,
    limit: usize,
    top: usize,
    exclude_tests: bool,
    exclude_globs: &[String],
) -> Result<ExitCode> {
    let hotspots = hotspots::analyze(path, limit, top, exclude_tests, exclude_globs)
        .with_context(|| format!("analyzing hotspots for {}", path.display()))?;

    if hotspots.is_empty() {
        println!("[kibitzer] no Go or Rust files with git history found in the scanned window");
        return Ok(ExitCode::SUCCESS);
    }

    for hotspot in &hotspots {
        println!(
            "score {}: {} ({} revisions x complexity {})",
            hotspot.score, hotspot.file, hotspot.revisions, hotspot.complexity
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// `kibitzer architecture affected`: diffs `path`'s repo against `base` and prints the
/// affected package set. Unlike `run_change_coupling`/`run_hotspots`/
/// `run_root_cause_clusters`, this subcommand's stdout is a load-bearing CI contract
/// (see `affected.rs`'s module doc comment) — `ExitCode::SUCCESS` still covers every
/// *successful computation* (a narrowed list, an empty list, or the `__ALL__` bail-out
/// are all valid answers); only a genuine failure to compute an answer at all (bad
/// repo, git spawn failure, unresolvable `--base`) is non-zero.
fn run_affected(
    path: &Path,
    base: &str,
    config_override: Option<&Path>,
    lang: affected::AffectedLang,
) -> Result<ExitCode> {
    let (config, repo_root) = if let Some(file) = config_override {
        (config::read_config(file)?.affected, path.to_path_buf())
    } else {
        match config::find_config(path)? {
            Some((config, root)) => (config.affected, root),
            None => (config::AffectedConfig::default(), path.to_path_buf()),
        }
    };
    match affected::compute_affected_for(&repo_root, base, &config, lang)? {
        affected::AffectedResult::Packages(packages) if packages.is_empty() => {
            // Distinct `AFFECTED:` prefix (not the usual `[kibitzer] ...` shape) so
            // this line is easy to `grep` for in CI logs — the empty-set case is the
            // one state where a silent-skip-as-pass consumer bug is both possible and
            // invisible on an otherwise-green run.
            eprintln!(
                "AFFECTED: 0 packages — verify your CI wrapper guards against empty output \
                 (see --help)"
            );
            Ok(ExitCode::SUCCESS)
        }
        affected::AffectedResult::Packages(packages) => {
            for pkg in packages {
                println!("{pkg}");
            }
            Ok(ExitCode::SUCCESS)
        }
        affected::AffectedResult::BailOut(reason) => {
            println!("__ALL__");
            eprintln!("[kibitzer] bail-out: {reason}");
            Ok(ExitCode::SUCCESS)
        }
    }
}

/// `kibitzer architecture split-sim`: see `split_sim`. Builds the model with private symbols
/// included — the exported-surface delta and shared-state detection need them.
fn run_split_sim(
    path: &Path,
    package: &str,
    partitions: &[String],
    suggest: bool,
    format: &str,
    max_ref_sites: usize,
) -> Result<ExitCode> {
    let specs = split_sim::parse_partition_flags(partitions)?;
    let repo_root = path.to_path_buf();
    let files = check::walk_and_collect_files(&repo_root)
        .with_context(|| format!("walking {}", repo_root.display()))?;
    let model = check::build_arch_model_for_check(&repo_root, &files, true)
        .with_context(|| format!("building architecture model for {}", repo_root.display()))?;
    let opts = split_sim::SplitSimOpts { max_ref_sites };
    if suggest {
        let suggestions = split_sim::suggest::suggest(&model, package, &opts);
        match format {
            "json" => println!("{}", serde_json::to_string_pretty(&suggestions)?),
            "text" => print!("{}", split_sim::suggest::render_text(&suggestions)),
            other => anyhow::bail!("unknown --format '{other}' (expected json or text)"),
        }
        return Ok(ExitCode::SUCCESS);
    }
    let result = split_sim::run(&model, package, &specs, &opts);
    match format {
        "json" => println!("{}", serde_json::to_string_pretty(&result)?),
        "text" => print!("{}", split_sim::render_text(&result)),
        other => anyhow::bail!("unknown --format '{other}' (expected json or text)"),
    }
    Ok(ExitCode::SUCCESS)
}

/// Covers every language `duplicate-code` (single-file) covers — see
/// `checkers::duplicate_code::DuplicateCodeChecker::file_globs()` — so a block copy-pasted
/// across files is caught regardless of language.
fn run_duplicates_cli(dir: &Path) -> Result<ExitCode> {
    let files = collect_files_for_duplicate_scan(dir)?;
    let duplicates = checkers::duplicate_code::find_cross_file_duplicates(&files);
    if duplicates.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }
    print_cross_file_duplicates(&duplicates);
    Ok(ExitCode::from(1))
}

/// Walks `dir` and reads every file whose extension matches
/// `DuplicateCodeChecker::file_globs()`, skipping anything else (build output,
/// non-source config, etc).
fn collect_files_for_duplicate_scan(dir: &Path) -> Result<Vec<(PathBuf, String)>> {
    use checker::Checker as _;

    let extensions: std::collections::HashSet<&str> =
        checkers::duplicate_code::DuplicateCodeChecker
            .file_globs()
            .iter()
            .filter_map(|glob| glob.rsplit('.').next())
            .collect();

    let all_files =
        check::walk_and_collect_files(dir).with_context(|| format!("walking {}", dir.display()))?;
    let mut files = Vec::new();
    for path in all_files {
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !extensions.contains(ext) {
            continue;
        }
        let source = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        files.push((path, source));
    }
    Ok(files)
}

fn print_cross_file_duplicates(duplicates: &[checkers::duplicate_code::CrossFileDuplicate]) {
    for dup in duplicates {
        let locations: Vec<String> = dup
            .occurrences
            .iter()
            .map(|o| format!("{}:{}", display_path(&o.file), o.line))
            .collect();
        let file_count = dup
            .occurrences
            .iter()
            .map(|o| &o.file)
            .collect::<std::collections::HashSet<_>>()
            .len();
        let first = &dup.occurrences[0];
        println!(
            "{}:{}: block repeated {} times across {file_count} files (locations: {}) — consider extracting a shared function",
            display_path(&first.file),
            first.line,
            dup.occurrences.len(),
            locations.join(", ")
        );
    }
}

#[cfg(test)]
mod rust_coverage_cli_tests {
    #![allow(non_snake_case)]

    use super::*;
    use crate::test_support::TempRepo;

    #[test]
    fn check_list_cli_should_ShowRustCoverage_When_Run() {
        let repo = TempRepo::new("cli-list", &[("src/lib.rs", "pub fn f() {}\n")]);
        let cli = rust_coverage_section_in(repo.root(), None, None).expect("rust repo");
        let (config, root) = config::find_effective_config(repo.root()).unwrap();
        let mcp = rust_coverage::list_section(&config, &root, None, None).unwrap();
        assert_eq!(cli, mcp, "CLI and MCP share one formatter");
        assert!(cli.starts_with(rust_parity::SECTION_HEADER));
        let go_only = TempRepo::new("cli-list-go", &[("main.go", "package main\n")]);
        assert_eq!(rust_coverage_section_in(go_only.root(), None, None), None);
        assert!(rust_coverage_section_in(go_only.root(), Some("rust"), None).is_some());
    }
}

#[cfg(test)]
mod version_flag_tests {
    use super::*;

    #[test]
    fn version_flag_reports_the_crate_version() {
        let err = Cli::try_parse_from(["kibitzer", "--version"])
            .err()
            .expect("--version short-circuits parsing");
        assert_eq!(err.kind(), clap::error::ErrorKind::DisplayVersion);
        assert!(err.to_string().contains(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn version_subcommand_parses() {
        let cli = Cli::try_parse_from(["kibitzer", "version"]).unwrap();
        assert!(matches!(cli.command, Command::Version));
    }

    fn split_sim_args(extra: &[&str]) -> Result<Cli, clap::Error> {
        let mut args = vec!["kibitzer", "architecture", "split-sim", "ex.com/p"];
        args.extend_from_slice(extra);
        Cli::try_parse_from(args)
    }

    #[test]
    fn split_sim_requires_exactly_one_of_partition_or_suggest() {
        assert!(split_sim_args(&[]).is_err());
        assert!(split_sim_args(&["--suggest"]).is_ok());
        assert!(split_sim_args(&["--partition", "a=a.go", "--partition", "b=b.go"]).is_ok());
        let both = split_sim_args(&["--suggest", "--partition", "a=a.go"])
            .err()
            .expect("--suggest conflicts with --partition");
        assert_eq!(both.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn hotspots_exclude_glob_is_repeatable() {
        let cli = Cli::try_parse_from([
            "kibitzer",
            "architecture",
            "hotspots",
            "--exclude-glob",
            "**/*_gen.go",
            "--exclude-glob",
            "vendor/**",
        ])
        .unwrap();
        let Command::Architecture {
            action: ArchitectureAction::Hotspots { exclude_globs, .. },
            ..
        } = cli.command
        else {
            panic!("expected hotspots");
        };
        assert_eq!(exclude_globs, ["**/*_gen.go", "vendor/**"]);
    }
}

#[cfg(test)]
mod architecture_cli_tests {
    use super::*;

    #[test]
    fn registry_names_should_cover_all_four_registries_when_listed() {
        let names = registry_names();
        let has =
            |field: &str, name: &str| names.contains(&(field_static(field), name.to_string()));
        assert!(has("checker", "syntax-rules-rust"));
        assert!(has("architecture_checker", "component-deps"));
        assert!(names.contains(&("default", "syntax-rules-rust".to_string())));
        for name in architecture_checks::model_registry()
            .iter()
            .map(|c| c.name().to_string())
        {
            assert!(names.contains(&("architecture_checker", name)));
        }
    }

    fn field_static(field: &str) -> &'static str {
        if field == "checker" {
            "checker"
        } else {
            "architecture_checker"
        }
    }

    struct TempRepo {
        dir: crate::test_dir::TestDir,
    }

    impl TempRepo {
        fn new(name: &str) -> Self {
            let dir = crate::test_support::unique_temp_dir(&format!("main-cli-test-{name}"));
            Self { dir }
        }

        fn write(&self, rel_path: &str, content: &str) {
            let path = self.dir.join(rel_path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, content).unwrap();
        }
    }

    // Proves criterion 8 / Task 1.2.2c generically against a checker guaranteed to be
    // registered regardless of Epic 1.1's concurrent landing status: a Go import cycle
    // between two packages, checked via the already-registered `import-cycles`
    // architecture checker rather than the not-yet-necessarily-landed `component-deps`.
    // The `testdata/dogfood-architecture` fixture named in validation.md's own acceptance
    // criterion is Phase 7 scope and doesn't exist yet.
    #[test]
    fn cli_architecture_check_flags_violation_and_exits_nonzero() {
        let repo = TempRepo::new("import-cycle");
        repo.write("go.mod", "module kibitzer.example/cycletest\n\ngo 1.21\n");
        repo.write(
            "a/a.go",
            "package a\n\nimport _ \"kibitzer.example/cycletest/b\"\n",
        );
        repo.write(
            "b/b.go",
            "package b\n\nimport _ \"kibitzer.example/cycletest/a\"\n",
        );

        let exit = run_architecture_cli("import-cycles", &repo.dir).unwrap();
        assert_eq!(exit, ExitCode::from(1));
    }

    #[test]
    fn cli_architecture_check_unknown_checker_exits_nonzero_with_message() {
        let repo = TempRepo::new("unknown-checker");
        let exit = run_architecture_cli("does-not-exist", &repo.dir).unwrap();
        assert_eq!(exit, ExitCode::from(1));
    }

    #[test]
    fn cli_architecture_check_passes_on_clean_directory() {
        let repo = TempRepo::new("clean");
        repo.write("go.mod", "module kibitzer.example/cleantest\n\ngo 1.21\n");
        repo.write("a/a.go", "package a\n");

        let exit = run_architecture_cli("import-cycles", &repo.dir).unwrap();
        assert_eq!(exit, ExitCode::SUCCESS);
    }

    #[test]
    fn cli_architecture_check_honors_inline_ignore_directive() {
        let repo = TempRepo::new("inline-ignore");
        repo.write("t.go", crate::test_support::SUPPRESSED_TYPE_SWITCH_SRC);

        let exit = run_architecture_cli("go-type-switch-clustering", &repo.dir).unwrap();
        assert_eq!(exit, ExitCode::SUCCESS);
    }

    // Regression test for the Declaration arm of `run_architecture_cli`, which used to
    // print a Phase-2-era stub message ("not yet implemented (Phase 2)") for every
    // Declaration-kind checker instead of building a DeclarationGraph and dispatching,
    // even after ContentChecker/NamingChecker landed. `check.rs::run_architecture_check`
    // (the batch/MCP dispatch path) already did this correctly; this proves the CLI verb
    // now matches it for `naming-rules`.
    #[test]
    fn cli_architecture_check_dispatches_naming_rules_declaration_checker() {
        let repo = TempRepo::new("naming-rules");
        repo.write("go.mod", "module kibitzer.example/namingtest\n\ngo 1.21\n");
        repo.write(
            ".kibitzer/inspect.json",
            r#"{"architecture": {"components": [{"name": "infra", "paths": ["**/infra", "**/infra/**"]}], "naming_rules": [{"component": "infra", "kind": "struct", "pattern": "^.*(Repository|Client)$"}]}}"#,
        );
        repo.write(
            "infra/infra.go",
            "package infra\n\ntype OrderStore struct{}\n",
        );

        let exit = run_architecture_cli("naming-rules", &repo.dir).unwrap();
        assert_eq!(exit, ExitCode::from(1));
    }

    /// Same regression concern as the naming-rules test above, for the newer `Model` arm
    /// (`AnyArchitectureChecker::Model`) added alongside `InstabilityChecker` —
    /// `check.rs::run_architecture_check` has its own dispatch test; this proves the CLI
    /// verb (`run_architecture_cli`'s separate match arm) reaches the checker too.
    #[test]
    fn cli_architecture_check_dispatches_instability_model_checker() {
        let repo = TempRepo::new("instability");
        repo.write(
            "go.mod",
            "module kibitzer.example/instabilitytest\n\ngo 1.21\n",
        );
        repo.write(
            "stable/stable.go",
            "package stable\n\ntype Widget struct{}\n",
        );
        repo.write(
            "consumer/consumer.go",
            "package consumer\n\nimport \"kibitzer.example/instabilitytest/stable\"\n\n\
             var _ = stable.Widget{}\n",
        );

        let exit = run_architecture_cli("instability", &repo.dir).unwrap();
        assert_eq!(exit, ExitCode::from(1));
    }

    /// `change_coupling.rs`'s own tests cover the coupling math and the real-`git log`
    /// parsing path end-to-end; this proves `run_change_coupling` (the CLI-verb wrapper —
    /// argument plumbing and output formatting) actually reaches it without erroring,
    /// which none of those lower-level tests exercise.
    #[test]
    fn run_change_coupling_cli_verb_succeeds_against_a_real_git_repo() {
        let repo = TempRepo::new("change-coupling");
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo.dir)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        git(&["init", "-q"]);
        git(&["config", "user.email", "test@example.com"]);
        git(&["config", "user.name", "test"]);
        for i in 0..10 {
            repo.write("a.txt", &format!("{i}"));
            repo.write("b.txt", &format!("{i}"));
            git(&["add", "a.txt", "b.txt"]);
            git(&["commit", "-q", "-m", &format!("commit {i}")]);
        }

        let exit = run_change_coupling(&repo.dir, 1000, 20).unwrap();
        assert_eq!(exit, ExitCode::SUCCESS);
    }

    /// `root_cause_clusters.rs`'s own tests cover the clustering/corroboration logic; this
    /// proves `run_root_cause_clusters` reaches it end-to-end (real git log, real
    /// `is_bug_fix_commit` classification) without erroring.
    #[test]
    fn run_root_cause_clusters_cli_verb_succeeds_against_a_real_git_repo() {
        let repo = TempRepo::new("root-cause-clusters");
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo.dir)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        git(&["init", "-q"]);
        git(&["config", "user.email", "test@example.com"]);
        git(&["config", "user.name", "test"]);
        for i in 0..3 {
            repo.write("a.txt", &format!("{i}"));
            repo.write("b.txt", &format!("{i}"));
            git(&["add", "a.txt", "b.txt"]);
            git(&["commit", "-q", "-m", &format!("fix: bug number {i}")]);
        }

        let exit = run_root_cause_clusters(&repo.dir, 1000, 20).unwrap();
        assert_eq!(exit, ExitCode::SUCCESS);
    }

    /// `hotspots.rs`'s own tests cover the scoring/ranking logic; this proves
    /// `run_hotspots` (the CLI-verb wrapper) reaches it end-to-end without erroring.
    #[test]
    fn run_hotspots_cli_verb_succeeds_against_a_real_git_repo() {
        let repo = TempRepo::new("hotspots");
        let git = |args: &[&str]| {
            let status = std::process::Command::new("git")
                .args(args)
                .current_dir(&repo.dir)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        git(&["init", "-q"]);
        git(&["config", "user.email", "test@example.com"]);
        git(&["config", "user.name", "test"]);
        repo.write("a.go", "package main\n\nfunc a() {\n\tprintln(\"hi\")\n}\n");
        git(&["add", "a.go"]);
        git(&["commit", "-q", "-m", "add a.go"]);

        let exit = run_hotspots(&repo.dir, 1000, 20, false, &[]).unwrap();
        assert_eq!(exit, ExitCode::SUCCESS);
    }

    #[test]
    fn cli_duplicates_flags_block_repeated_across_go_files() {
        let repo = TempRepo::new("cross-file-dup");
        let block = "func doWork(id string) error {\n\
                      \tconn := openConnection(id)\n\
                      \tdefer conn.Close()\n\
                      \tresult := conn.Fetch(id)\n\
                      \tlog.Printf(\"fetched %v\", result)\n\
                      \treturn conn.Validate(result)\n";
        repo.write("pkg1/a.go", &format!("package pkg1\n\n{block}"));
        repo.write("pkg2/b.go", &format!("package pkg2\n\n{block}"));
        repo.write("pkg3/c.go", &format!("package pkg3\n\n{block}"));

        let exit = run_duplicates_cli(&repo.dir).unwrap();
        assert_eq!(exit, ExitCode::from(1));
    }

    #[test]
    fn cli_duplicates_flags_block_repeated_across_ts_files() {
        let repo = TempRepo::new("cross-file-dup-ts");
        let block = "function doWork(id) {\n  const conn = openConnection(id);\n  const result = conn.fetch(id);\n  console.log(result);\n  conn.close();\n  return conn.validate(result);\n}\n";
        repo.write("a.ts", block);
        repo.write("b.ts", block);
        repo.write("c.ts", block);

        let exit = run_duplicates_cli(&repo.dir).unwrap();
        assert_eq!(exit, ExitCode::from(1));
    }

    #[test]
    fn cli_duplicates_ignores_files_outside_duplicate_code_globs() {
        let repo = TempRepo::new("cross-file-dup-unsupported-ext");
        let block = "some duplicated prose line one\nsome duplicated prose line two\nsome duplicated prose line three\nsome duplicated prose line four\nsome duplicated prose line five\nsome duplicated prose line six\n";
        repo.write("a.md", block);
        repo.write("b.md", block);
        repo.write("c.md", block);

        let exit = run_duplicates_cli(&repo.dir).unwrap();
        assert_eq!(exit, ExitCode::SUCCESS);
    }

    #[test]
    fn cli_duplicates_passes_on_clean_directory() {
        let repo = TempRepo::new("cross-file-dup-clean");
        repo.write(
            "a.go",
            "package main\n\nfunc a() {\n\tfmt.Println(\"a\")\n}\n",
        );
        repo.write(
            "b.go",
            "package main\n\nfunc b() {\n\tfmt.Println(\"b\")\n}\n",
        );

        let exit = run_duplicates_cli(&repo.dir).unwrap();
        assert_eq!(exit, ExitCode::SUCCESS);
    }
}

#[cfg(test)]
mod go_package_focus_cap_tests {
    use super::*;

    #[test]
    fn resolve_max_type_nodes_reads_config_or_defaults() {
        let dir = crate::test_support::unique_temp_dir("main-gpf-cap-cfg");
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(
            dir.join(".kibitzer/inspect.json"),
            r#"{"architecture":{"go_package_focus_max_type_nodes":5}}"#,
        )
        .unwrap();
        assert_eq!(resolve_max_type_nodes(&dir).unwrap(), 5);

        let bare = crate::test_support::unique_temp_dir("main-gpf-cap-none");
        assert_eq!(
            resolve_max_type_nodes(&bare).unwrap(),
            go_package_focus::DEFAULT_MAX_TYPE_NODES
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&bare);
    }
}
