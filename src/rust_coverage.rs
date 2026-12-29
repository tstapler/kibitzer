//! Rust coverage signal at run time (Story 1.8): the per-check listing shared by MCP
//! `list_checks` and `kibitzer check list`, and (Task 1.8c) the aggregated run summary.
//! Every count and label derives from `rust_parity`, never from empty results.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::check_result::CheckResult;
use crate::config::{Check, Config, NotesMode};
use crate::rust_parity::*;

/// The language value that turns the coverage section on without a `.rs` file.
pub const LANGUAGE_RUST: &str = "rust";

/// Path components that mark a `.rs` file as not part of the project (policy: `.rs present`).
const NON_PROJECT_DIRS: [&str; 3] = ["vendor", "testdata", "target"];

pub fn is_rust_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "rs")
}

/// A project `.rs` file: not under `vendor/`, `testdata/` or `target/`.
pub fn is_project_rust_file(rel: &Path) -> bool {
    is_rust_file(rel)
        && !rel
            .components()
            .any(|c| NON_PROJECT_DIRS.iter().any(|d| c.as_os_str() == *d))
}

/// `.rs present` (plan Story 1.8 counting definitions): a tracked project `.rs` file.
pub fn rust_present(root: &Path) -> bool {
    crate::check::walk_and_collect_files(root)
        .map(|files| {
            files
                .iter()
                .any(|f| is_project_rust_file(f.strip_prefix(root).unwrap_or(f)))
        })
        .unwrap_or(false)
}

/// Whether the coverage section applies: an explicit Rust language, or a Rust repo.
pub fn coverage_active(language: Option<&str>, root: &Path) -> bool {
    language.is_some_and(|l| l.eq_ignore_ascii_case(LANGUAGE_RUST)) || rust_present(root)
}

/// One checked name and its status, in listing order.
pub struct CoverageEntry {
    pub name: String,
    pub status: CheckStatus,
}

/// Config and `disabled` state of `name`, the input of every label.
pub fn state_in(config: &Config, name: &str) -> CheckState {
    CheckState {
        in_config: config.checks.iter().any(|c| c.name == name),
        disabled: config.disabled.iter().any(|d| d == name),
        promoted_in: promoted_in(name),
        ..CheckState::default()
    }
}

/// Every checker the signal covers: the effective config in order, then table rows the
/// config does not hold (opt-in checks that are off, and defaults the user disabled).
pub fn universe(config: &Config) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let rows = checker_rows().map(|(_, r)| r.name.to_string());
    for name in config.checks.iter().map(|c| c.name.clone()).chain(rows) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

pub fn coverage_entries(config: &Config) -> Vec<CoverageEntry> {
    let state_of = |n: &str| state_in(config, n);
    universe(config)
        .into_iter()
        .map(|name| {
            let status = status_for(&name, &state_of);
            CoverageEntry { name, status }
        })
        .collect()
}

/// The section appended to `list_checks`/`check list` lines; `status` is one of
/// [`status_slugs`]. An unknown slug yields a one-line error instead of a listing.
pub fn coverage_section(config: &Config, status: Option<&str>) -> String {
    let wanted: Option<Vec<Label>> = match status {
        None => None,
        Some(s) => match labels_for_status(s) {
            Some(labels) => Some(labels),
            None => {
                return format!(
                    "error: unknown status \"{s}\"; expected one of: {}",
                    status_slugs().join(", ")
                );
            }
        },
    };
    let entries: Vec<CoverageEntry> = coverage_entries(config)
        .into_iter()
        .filter(|e| wanted.as_ref().is_none_or(|w| w.contains(&e.status.label)))
        .collect();
    let mut lines = vec![SECTION_HEADER.to_string()];
    lines.extend(entries.iter().map(|e| e.status.line(&e.name)));
    if entries.iter().any(|e| e.status.label == Label::OptInOff) {
        lines.push(OPT_IN_POINTER.to_string());
    }
    if entries
        .iter()
        .any(|e| matches!(e.status.label, Label::Planned | Label::PlannedUnapproved))
    {
        lines.push(PLANNED_LEGEND.to_string());
    }
    lines.join("\n")
}

/// One JSON object per check for `check list --json` (policy item 10): `status` is a keyword
/// slug, never the label string; `reason`, `issue` and `alias_of` appear only when they apply.
pub fn coverage_json(config: &Config, status: Option<&str>) -> Result<serde_json::Value, String> {
    let wanted = match status {
        None => None,
        Some(s) => Some(labels_for_status(s).ok_or_else(|| {
            format!(
                "unknown status \"{s}\"; expected one of: {}",
                status_slugs().join(", ")
            )
        })?),
    };
    let items: Vec<serde_json::Value> = coverage_entries(config)
        .into_iter()
        .filter(|e| wanted.as_ref().is_none_or(|w| w.contains(&e.status.label)))
        .map(|e| entry_json(&e))
        .collect();
    Ok(serde_json::Value::Array(items))
}

fn entry_json(e: &CoverageEntry) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    obj.insert("check".into(), e.name.clone().into());
    obj.insert("status".into(), e.status.label.slug().into());
    match &e.status.detail {
        Detail::Reason(r) => {
            obj.insert("reason".into(), (*r).into());
        }
        Detail::Issue(i) => {
            if let Ok(n) = i.trim_start_matches('#').parse::<u64>() {
                obj.insert("issue".into(), n.into());
            }
        }
        Detail::Alias(_) | Detail::AliasSiblingUnaffected(_) | Detail::None => {}
    }
    if let Some(sibling) = e.status.alias_of {
        obj.insert("alias_of".into(), sibling.into());
    }
    let suffixes: Vec<serde_json::Value> = e
        .status
        .suffixes
        .iter()
        .map(|s| match s {
            Suffix::NewDefault(v) => serde_json::json!({"kind": "new_default", "value": v}),
            Suffix::NotRun(r) => serde_json::json!({"kind": "not_run", "value": r.as_str()}),
            Suffix::Enable(c) => serde_json::json!({"kind": "enable", "value": c}),
        })
        .collect();
    obj.insert("suffixes".into(), suffixes.into());
    obj.insert(
        "opt_in".into(),
        (coverage_for(&e.name) == Coverage::OptIn).into(),
    );
    let rust_name = find_checker_row(&e.name).and_then(|(_, r)| r.rust_name);
    obj.insert(
        "rust_name".into(),
        rust_name.map_or(serde_json::Value::Null, |n| n.into()),
    );
    serde_json::Value::Object(obj)
}

/// The section for `list_checks`/`check list`, or `None` when the repo is not a Rust repo
/// and neither `language=rust` nor a `status` filter was given (output stays byte-identical).
pub fn list_section(
    config: &Config,
    root: &Path,
    language: Option<&str>,
    status: Option<&str>,
) -> Option<String> {
    (status.is_some() || coverage_active(language, root)).then(|| coverage_section(config, status))
}

/// The nearest root `check list` should inspect: the working directory.
pub fn cwd_root() -> PathBuf {
    std::env::current_dir().unwrap_or_default()
}

// ---- run summary (Task 1.8c) ----------------------------------------------------------

/// Which entry point produced a run; it decides the truth-table row and which checks can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// MCP `run_checks`: one file, no repo index.
    SingleFile,
    /// `kibitzer run`: every file under a directory, whole-repo checks included.
    Batch,
    /// The PostToolUse hook: one edited file (printing rules live in Task 1.8g).
    Hook,
}

impl Entry {
    fn is_single_file(self) -> bool {
        self != Entry::Batch
    }
}

/// What the executor actually did in one invocation. Every count in the summary derives from
/// this record joined with `coverage_for`, never from empty results or the tables alone.
#[derive(Debug, Clone)]
pub struct DispatchRecord {
    entry: Entry,
    rust_files: BTreeSet<String>,
    skipped: BTreeMap<String, SkipReason>,
    ran: BTreeMap<String, BTreeSet<String>>,
    findings: BTreeMap<String, usize>,
    not_run: BTreeMap<String, NotRunReason>,
    model_build_failed: Option<String>,
}

/// Findings of a per-file result: the structured count, else the rendered lines (min 1).
fn finding_count(result: &CheckResult) -> usize {
    if result.passed {
        0
    } else if !result.findings.is_empty() {
        result.findings.len()
    } else {
        result
            .output
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count()
            .max(1)
    }
}

/// Findings of a whole-repo result that sit in `.rs` files.
fn rust_finding_count(result: &CheckResult) -> usize {
    if result.passed {
        0
    } else if !result.findings.is_empty() {
        result
            .findings
            .iter()
            .filter(|f| f.file.as_deref().is_some_and(is_rust_file))
            .count()
    } else {
        result.output.lines().filter(|l| l.contains(".rs")).count()
    }
}

fn unsupported_single_file(check: &Check) -> bool {
    !check.is_per_file() || SINGLE_FILE_UNSUPPORTED.contains(&check.name.as_str())
}

impl DispatchRecord {
    pub fn new(entry: Entry) -> Self {
        DispatchRecord {
            entry,
            rust_files: BTreeSet::new(),
            skipped: BTreeMap::new(),
            ran: BTreeMap::new(),
            findings: BTreeMap::new(),
            not_run: BTreeMap::new(),
            model_build_failed: None,
        }
    }

    fn counts_file(&self, rel: &str) -> bool {
        let rel = Path::new(rel);
        match self.entry {
            Entry::Batch => is_project_rust_file(rel),
            _ => is_rust_file(rel),
        }
    }

    /// Registers a `.rs` file as part of the run (a non-`.rs` file is ignored).
    pub fn add_rust_file(&mut self, rel: &str) {
        if self.counts_file(rel) {
            self.rust_files.insert(rel.to_string());
        }
    }

    pub fn has_rust_files(&self) -> bool {
        !self.rust_files.is_empty()
    }

    /// Marks `rel` as skipped (cap, parse error, macro-only); F excludes it.
    pub fn skip_file(&mut self, rel: &str, reason: SkipReason) {
        if self.counts_file(rel) {
            self.rust_files.insert(rel.to_string());
            self.skipped.entry(rel.to_string()).or_insert(reason);
        }
    }

    /// Notes that `check` was dispatched against the per-file target `rel` and produced `result`.
    pub fn dispatched(&mut self, check: &Check, rel: &str, result: &CheckResult) {
        if !self.counts_file(rel) || (self.entry.is_single_file() && unsupported_single_file(check))
        {
            return;
        }
        self.rust_files.insert(rel.to_string());
        self.ran
            .entry(check.name.clone())
            .or_default()
            .insert(rel.to_string());
        *self.findings.entry(check.name.clone()).or_default() += finding_count(result);
    }

    /// Notes a whole-repo check that ran once over every `.rs` file of a batch run; a scope
    /// that matches none of them leaves the check undispatched (counted in X).
    pub fn dispatched_whole_repo(&mut self, check: &Check, result: &CheckResult) {
        let matched: Vec<String> = self
            .rust_files
            .iter()
            .filter(|f| check.scope.is_empty() || crate::glob::matches_scope(f, &check.scope))
            .cloned()
            .collect();
        if matched.is_empty() {
            return;
        }
        self.ran
            .entry(check.name.clone())
            .or_default()
            .extend(matched);
        *self.findings.entry(check.name.clone()).or_default() += rust_finding_count(result);
    }

    /// Checks dispatched against at least one `.rs` file so far, in name order.
    #[cfg(test)]
    pub fn dispatched_checks(&self) -> Vec<&str> {
        self.ran.keys().map(String::as_str).collect()
    }

    /// Overrides the default X reason for a Supported check that did not run.
    #[allow(dead_code)] // wired by the model-build and time-cap paths (Tasks 1.8f, 1.8g)
    pub fn not_run(&mut self, check: &str, reason: NotRunReason) {
        self.not_run.insert(check.to_string(), reason);
    }

    /// The model build failed: model-level checks did not run.
    #[allow(dead_code)] // wired by the model-build and time-cap paths (Tasks 1.8f, 1.8g)
    pub fn set_model_build_failed(&mut self, reason: &str) {
        self.model_build_failed = Some(reason.to_string());
    }

    /// Absorbs the caps `rust_syntax` recorded on this thread for `rel`.
    pub fn absorb_skip_caps(&mut self, rel: &str) {
        use crate::rust_syntax::RustCap;
        for cap in crate::rust_syntax::drain_skip_caps() {
            let reason = match cap {
                RustCap::Size => SkipReason::SizeCap,
                RustCap::Depth => SkipReason::DepthCap,
                RustCap::Time => SkipReason::TimeCap,
            };
            self.skip_file(rel, reason);
        }
    }
}

/// What an enabled opt-in check did in this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnabledOutcome {
    /// Ran and reported this many Rust findings.
    Ran(usize),
    /// Dispatched but inert: the repo config it reads is empty, so it checked nothing.
    /// Holds the reason and the `architecture` config key that fixes it.
    NothingToCheck(&'static str, &'static str),
    /// Not dispatched in this invocation.
    NotRun(NotRunReason),
}

impl EnabledOutcome {
    fn render(self) -> String {
        match self {
            EnabledOutcome::Ran(1) => format!("{OUTCOME_RAN}, 1 finding"),
            EnabledOutcome::Ran(n) => format!("{OUTCOME_RAN}, {n} findings"),
            EnabledOutcome::NothingToCheck(why, _) => why.to_string(),
            EnabledOutcome::NotRun(r) => format!("{OUTCOME_DID_NOT_RUN_OPEN}{}", r.as_str()),
        }
    }
}

/// Why an enabled opt-in model check has nothing to analyze with this config, if so. It is
/// dispatched either way (`check()` returns early), so this is the only place that says so.
/// Returns `(reason, config key under "architecture" that fixes it)`.
fn idle_reason(name: &str, config: &Config) -> Option<(&'static str, &'static str)> {
    let a = &config.architecture;
    match name {
        "layering" if a.layers.is_empty() => Some(("no layers declared", "architecture.layers")),
        "component-deps" if a.components.is_empty() && a.layers.is_empty() => {
            Some(("no components declared", "architecture.components"))
        }
        "content-rules" if a.content_rules.is_empty() => {
            Some(("no content_rules declared", "architecture.content_rules"))
        }
        "naming-rules" if a.naming_rules.is_empty() => {
            Some(("no naming_rules declared", "architecture.naming_rules"))
        }
        _ => None,
    }
}

/// The counts of one run (glossary: `summary note`).
#[derive(Debug, Clone, Default)]
pub struct RustSummary {
    pub entry: Option<Entry>,
    pub n: usize,
    pub f: usize,
    pub r: usize,
    pub p: usize,
    pub a: usize,
    pub k: usize,
    pub d: usize,
    pub x: usize,
    pub u: usize,
    pub skipped: BTreeMap<SkipReason, usize>,
    pub not_run: BTreeMap<NotRunReason, usize>,
    pub enabled_opt_in: Vec<String>,
    /// What each enabled opt-in check did; a name missing here is shown as plain `(ran)`.
    pub enabled_outcome: BTreeMap<String, EnabledOutcome>,
    /// Checks counted in N, in config order.
    pub ran_names: Vec<String>,
    /// Rust findings per name in `ran_names`; a name missing here counts as no findings.
    pub ran_findings: BTreeMap<String, usize>,
    pub promoted: BTreeMap<String, Vec<String>>,
    pub unmapped_findings: usize,
    pub model_build_failed: Option<String>,
}

impl RustSummary {
    fn skipped_total(&self) -> usize {
        self.skipped.values().sum()
    }

    /// `G`: any gap group, promotion tag or model-build failure is present.
    pub fn has_gaps(&self) -> bool {
        [self.p, self.a, self.k, self.d, self.x, self.u]
            .iter()
            .any(|c| *c > 0)
            || self.skipped_total() > 0
            || !self.promoted.is_empty()
            || self.model_build_failed.is_some()
    }
}

fn default_not_run_reason(rec: &DispatchRecord, check: Option<&Check>, name: &str) -> NotRunReason {
    if let Some(reason) = rec.not_run.get(name) {
        return *reason;
    }
    match check {
        Some(c) if rec.model_build_failed.is_some() && c.architecture_checker.is_some() => {
            NotRunReason::ModelBuildFailed
        }
        Some(c) if rec.entry.is_single_file() && unsupported_single_file(c) => {
            NotRunReason::SingleFileMode
        }
        _ => NotRunReason::ScopeExcluded,
    }
}

/// The parity-row name a configured check is classified under. A check named after its
/// registry checker (`encapsulate-variable`) rather than its default entry's name
/// (`go-encapsulate-variable`) has no row of its own; the parity guard already treats it as
/// covered by that default entry, so classify it the same way instead of as unclassified.
fn parity_name(config: &Config, defaults: &[Check], name: &str) -> String {
    if !matches!(coverage_for(name), Coverage::Unmapped) {
        return name.to_string();
    }
    let Some(configured) = config.checks.iter().find(|c| c.name == name) else {
        return name.to_string();
    };
    let served = |c: &Check| {
        let same = |a: &Option<String>, b: &Option<String>| a.is_some() && a == b;
        same(&c.checker, &configured.checker)
            || same(&c.architecture_checker, &configured.architecture_checker)
    };
    defaults
        .iter()
        .find(|d| {
            d.name != name && served(d) && !matches!(coverage_for(&d.name), Coverage::Unmapped)
        })
        .map_or_else(|| name.to_string(), |d| d.name.clone())
}

/// Joins the dispatch record with the parity tables and config into the run's counts.
pub fn summarize(rec: &DispatchRecord, config: &Config) -> RustSummary {
    let live = |files: &BTreeSet<String>| files.iter().any(|f| !rec.skipped.contains_key(f));
    let mut s = RustSummary {
        entry: Some(rec.entry),
        model_build_failed: rec.model_build_failed.clone(),
        ..RustSummary::default()
    };
    for reason in rec.skipped.values() {
        *s.skipped.entry(*reason).or_default() += 1;
    }
    let defaults = crate::config::default_checks();
    let mut classified: BTreeSet<String> = BTreeSet::new();
    for name in universe(config) {
        if alias_of(&name).is_some() {
            continue;
        }
        let row = parity_name(config, &defaults, &name);
        // Counted once under the row's name even when the config lists both spellings.
        if !classified.insert(row.clone()) {
            continue;
        }
        // Post-freeze non-Rust names have no Rust row (T0.3h): not applicable, not unclassified.
        if crate::language_parity::exempts_rust_row(&row) {
            s.a += 1;
            continue;
        }
        let state = state_in(config, &row);
        let label = label_for(&row, &state);
        let ran = rec.ran.get(&name).is_some_and(live);
        let found = rec.findings.get(&name).copied().unwrap_or(0);
        match label {
            Label::SupportedOptInEnabled if ran && idle_reason(&row, config).is_some() => {
                let (why, key) = idle_reason(&row, config).unwrap_or_default();
                s.enabled_opt_in.push(name.clone());
                s.enabled_outcome
                    .insert(name, EnabledOutcome::NothingToCheck(why, key));
            }
            Label::Supported | Label::SupportedOptInEnabled if ran => {
                s.n += 1;
                s.r += found;
                s.ran_names.push(name.clone());
                s.ran_findings.insert(name.clone(), found);
                if label == Label::SupportedOptInEnabled {
                    s.enabled_opt_in.push(name.clone());
                    s.enabled_outcome
                        .insert(name.clone(), EnabledOutcome::Ran(found));
                }
                if let Some(tag) = state.promoted_in {
                    s.promoted.entry(tag.to_string()).or_default().push(name);
                }
            }
            Label::Supported | Label::SupportedOptInEnabled => {
                // A check that only saw skipped files is explained by S, not X.
                if !rec.ran.contains_key(&name) {
                    let check = config.checks.iter().find(|c| c.name == name);
                    let reason = default_not_run_reason(rec, check, &name);
                    s.x += 1;
                    *s.not_run.entry(reason).or_default() += 1;
                    if label == Label::SupportedOptInEnabled {
                        s.enabled_opt_in.push(name.clone());
                        s.enabled_outcome
                            .insert(name.clone(), EnabledOutcome::NotRun(reason));
                    }
                }
            }
            Label::OptInOff => s.k += 1,
            Label::Disabled => s.d += 1,
            Label::NotApplicable => s.a += 1,
            Label::Planned | Label::PlannedUnapproved => s.p += 1,
            Label::Unmapped if ran => {
                s.u += 1;
                s.unmapped_findings += found;
            }
            Label::Unmapped => {}
        }
    }
    let files: BTreeSet<&String> = rec
        .ran
        .values()
        .flatten()
        .filter(|f| !rec.skipped.contains_key(*f))
        .collect();
    s.f = files.len();
    s
}

fn count_parts<K: Copy>(map: &BTreeMap<K, usize>, name: impl Fn(K) -> &'static str) -> String {
    map.iter()
        .map(|(k, n)| format!("{} {n}", name(*k)))
        .collect::<Vec<_>>()
        .join(", ")
}

/// How much of the optional detail the line limit still allows (policy item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Keep {
    names: bool,
    promoted_names: bool,
    skip_reasons: bool,
    ran_names: bool,
}

/// Drop order when the line is too long: enabled names, promoted names, skip reasons, then
/// the ran-check names (counts only).
const DETAIL_LEVELS: [Keep; 5] = [
    Keep {
        names: true,
        promoted_names: true,
        skip_reasons: true,
        ran_names: true,
    },
    Keep {
        names: false,
        promoted_names: true,
        skip_reasons: true,
        ran_names: true,
    },
    Keep {
        names: false,
        promoted_names: false,
        skip_reasons: true,
        ran_names: true,
    },
    Keep {
        names: false,
        promoted_names: false,
        skip_reasons: false,
        ran_names: true,
    },
    Keep {
        names: false,
        promoted_names: false,
        skip_reasons: false,
        ran_names: false,
    },
];

/// A second-line pointer printed only when it applies (never part of the `note:` line).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hint {
    /// Enabled opt-in checks that ran with nothing to check: `(check, config key)` each.
    OptInConfig(Vec<(String, &'static str)>),
    /// The run produced Rust findings: how to report a general false positive.
    FalsePositive,
}

impl Hint {
    fn render(&self) -> String {
        let body = match self {
            Hint::OptInConfig(idle) => {
                let clauses: Vec<String> = idle
                    .iter()
                    .map(|(n, key)| format!("{n}{HINT_NEEDS}{key}{HINT_IN}{OPT_IN_CONFIG_FILE}"))
                    .collect();
                format!("{} ({OPT_IN_DOC_URL})", clauses.join("; "))
            }
            Hint::FalsePositive => {
                format!("{HINT_FALSE_POSITIVE}{NOTE_WRONG_FINDING_URL}{HINT_FALSE_POSITIVE_CLOSE}")
            }
        };
        format!("{HINT_PREFIX}{body}")
    }

    fn to_json(&self) -> serde_json::Value {
        match self {
            Hint::OptInConfig(idle) => serde_json::json!({
                "kind": "opt-in-config",
                "checks": idle
                    .iter()
                    .map(|(n, key)| serde_json::json!({ "check": n, "config_key": key }))
                    .collect::<Vec<_>>(),
                "config_file": OPT_IN_CONFIG_FILE,
                "doc": OPT_IN_DOC_URL,
            }),
            Hint::FalsePositive => {
                serde_json::json!({ "kind": "false-positive", "report": NOTE_WRONG_FINDING_URL })
            }
        }
    }
}

impl RustSummary {
    /// ` (a, b, +N more ran with no findings)`: the checks counted in N, producers of findings
    /// first, so silence is not read as clean and the names point at where the findings are.
    fn ran_names_suffix(&self) -> String {
        if self.ran_names.is_empty() {
            return String::new();
        }
        let found = |n: &&String| self.ran_findings.get(*n).copied().unwrap_or(0) > 0;
        let (producers, quiet): (Vec<&String>, Vec<&String>) =
            self.ran_names.iter().partition(found);
        // Without producers the quiet checks are the ones named, as before.
        let (named, rest_with, rest_quiet) = if producers.is_empty() {
            let named: Vec<&String> = quiet.iter().take(NOTE_NAMES_CAP).copied().collect();
            let more = quiet.len() - named.len();
            (named, 0, more)
        } else {
            let named: Vec<&String> = producers.iter().take(NOTE_NAMES_CAP).copied().collect();
            (
                named,
                producers.len() - NOTE_NAMES_CAP.min(producers.len()),
                quiet.len(),
            )
        };
        let mut parts: Vec<String> = named.iter().map(|n| n.to_string()).collect();
        if rest_with > 0 {
            parts.push(format!(
                "+{rest_with} {NOTE_NAMES_MORE} {NOTE_MORE_WITH_FINDINGS}"
            ));
        }
        if rest_quiet > 0 {
            let tail = if producers.is_empty() {
                NOTE_NAMES_MORE.to_string()
            } else {
                format!("{NOTE_NAMES_MORE} {NOTE_MORE_QUIET}")
            };
            parts.push(format!("+{rest_quiet} {tail}"));
        }
        format!(" ({})", parts.join(", "))
    }

    fn head(&self, ran_names: bool) -> String {
        let hook = self.entry == Some(Entry::Hook);
        let place = if hook {
            NOTE_THIS_EDIT.to_string()
        } else {
            let noun = if self.f == 1 { NOTE_FILE } else { NOTE_FILES };
            format!("{} {noun}", self.f)
        };
        if self.n > 0 {
            let names = if ran_names {
                self.ran_names_suffix()
            } else {
                String::new()
            };
            let place = format!("{place}{names}");
            let findings = match (self.r, hook) {
                (0, true) => String::new(),
                (0, false) => format!(", {NOTE_ZERO_FINDINGS}"),
                (r, _) => format!(", {r} {NOTE_FINDINGS}"),
            };
            return format!("{} {NOTE_CHECKS_RAN} {place}{findings}", self.n);
        }
        if self.unmapped_findings > 0 {
            return format!(
                "{NOTE_NO_PARITY_RECORD}{NOTE_GROUP_SEP}{} {GROUP_UNMAPPED}",
                self.u
            );
        }
        let on = if hook {
            format!(" on {NOTE_THIS_EDIT}")
        } else {
            String::new()
        };
        let mut reasons: Vec<String> = Vec::new();
        for part in [
            count_parts(&self.skipped, SkipReason::as_str),
            count_parts(&self.not_run, NotRunReason::as_str),
        ] {
            if !part.is_empty() {
                reasons.push(part);
            }
        }
        let why = if reasons.is_empty() {
            NOTE_NO_REASON.to_string()
        } else {
            reasons.join(", ")
        };
        format!("{NOTE_NO_CHECKS_RAN}{on} ({why})")
    }

    fn outcome_text(&self, name: &str) -> String {
        self.enabled_outcome
            .get(name)
            .map_or_else(|| OUTCOME_RAN.to_string(), |o| o.render())
    }

    fn groups(&self, detail: Keep) -> Vec<String> {
        let mut out = Vec::new();
        // Planned (P) and not-applicable (A) are not actionable for a Rust author, so they stay
        // out of the one-line note; `kibitzer check list --language rust` still shows them.
        if self.k > 0 {
            let noun = if self.k == 1 {
                GROUP_OPT_IN_OFF_NOUN.to_string()
            } else {
                format!("{GROUP_OPT_IN_OFF_NOUN}s")
            };
            out.push(format!(
                "{} {noun} {GROUP_OPT_IN_OFF_TAIL} {NOTE_ENABLE_HINT}",
                self.k
            ));
        }
        let counts = [(GROUP_DISABLED, self.d), (GROUP_NOT_RUN, self.x)];
        out.extend(
            counts
                .iter()
                .filter(|(_, c)| *c > 0)
                .map(|(g, c)| format!("{g}: {c}")),
        );
        let u_in_head = self.n == 0 && self.unmapped_findings > 0;
        if self.u > 0 && !u_in_head {
            out.push(format!("{GROUP_UNMAPPED}: {}", self.u));
        }
        let total = self.skipped_total();
        if total > 0 {
            let why = count_parts(&self.skipped, SkipReason::as_str);
            out.push(if detail.skip_reasons {
                format!("{GROUP_SKIPPED}: {total} ({why})")
            } else {
                format!("{GROUP_SKIPPED}: {total}")
            });
        }
        let is_idle = |n: &&String| {
            matches!(
                self.enabled_outcome.get(*n),
                Some(EnabledOutcome::NothingToCheck(..))
            )
        };
        let (idle, active): (Vec<&String>, Vec<&String>) =
            self.enabled_opt_in.iter().partition(is_idle);
        if !active.is_empty() {
            let v = if detail.names {
                active
                    .iter()
                    .map(|n| format!("{n} ({})", self.outcome_text(n)))
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                active.len().to_string()
            };
            out.push(format!("{GROUP_ENABLED_OPT_IN}: {v}"));
        }
        if !idle.is_empty() {
            let v = if detail.names {
                idle.iter()
                    .map(|n| format!("{n} ({})", self.outcome_text(n)))
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                idle.len().to_string()
            };
            out.push(format!("{GROUP_ENABLED_IDLE}: {v}"));
        }
        for (tag, names) in &self.promoted {
            let v = if detail.promoted_names {
                names.join(", ")
            } else {
                names.len().to_string()
            };
            out.push(format!("{GROUP_NEW_DEFAULT_OPEN}{tag}: {v}"));
        }
        let details = self.has_gaps() || self.n == 0;
        if details {
            out.push(NOTE_DETAILS.to_string());
        }
        out
    }

    /// The second-line hints, each present only when it applies.
    pub fn hints(&self) -> Vec<Hint> {
        let idle: Vec<(String, &'static str)> = self
            .enabled_opt_in
            .iter()
            .filter_map(|n| match self.enabled_outcome.get(n) {
                Some(EnabledOutcome::NothingToCheck(_, key)) => Some((n.clone(), *key)),
                _ => None,
            })
            .collect();
        let mut out = Vec::new();
        if !idle.is_empty() {
            out.push(Hint::OptInConfig(idle));
        }
        if self.r > 0 {
            out.push(Hint::FalsePositive);
        }
        out
    }

    /// The ONE aggregated `note:` line, shortened by the policy-item-1 drop order to fit.
    pub fn line(&self) -> String {
        let build = |detail: Keep| {
            let mut parts = vec![self.head(detail.ran_names)];
            parts.extend(self.groups(detail));
            format!("{NOTE_PREFIX}{}", parts.join(NOTE_GROUP_SEP))
        };
        DETAIL_LEVELS
            .iter()
            .map(|d| build(*d))
            .find(|l| l.chars().count() <= MAX_NOTE_CHARS)
            .unwrap_or_else(|| build(DETAIL_LEVELS[DETAIL_LEVELS.len() - 1]))
    }

    /// The machine-readable `rust_coverage` field (policy item 5).
    #[allow(dead_code)] // emitted into JSON/SARIF/structured output by Task 1.8f
    pub fn to_json(&self) -> serde_json::Value {
        let skipped: serde_json::Map<String, serde_json::Value> = self
            .skipped
            .iter()
            .map(|(k, n)| (k.slug().to_string(), (*n).into()))
            .collect();
        let enabled_outcomes: Vec<serde_json::Value> = self
            .enabled_opt_in
            .iter()
            .map(|n| {
                let (status, detail) = match self.enabled_outcome.get(n) {
                    Some(EnabledOutcome::Ran(f)) => ("ran", serde_json::json!(f)),
                    Some(EnabledOutcome::NothingToCheck(why, _)) => {
                        ("nothing-to-check", serde_json::json!(why))
                    }
                    Some(EnabledOutcome::NotRun(r)) => ("not-run", serde_json::json!(r.as_str())),
                    None => ("ran", serde_json::Value::Null),
                };
                serde_json::json!({ "check": n, "status": status, "detail": detail })
            })
            .collect();
        let promoted: Vec<serde_json::Value> = self
            .promoted
            .iter()
            .map(|(tag, names)| serde_json::json!({ "tag": tag, "checks": names }))
            .collect();
        serde_json::json!({
            "n": self.n, "f": self.f, "r": self.r, "p": self.p, "a": self.a,
            "k": self.k, "d": self.d, "x": self.x, "u": self.u,
            "skipped": skipped,
            "enabled_opt_in": self.enabled_opt_in,
            "enabled_opt_in_outcomes": enabled_outcomes,
            "ran_checks": self.ran_names,
            "promoted": promoted,
            "hints": self.hints().iter().map(Hint::to_json).collect::<Vec<_>>(),
        })
    }
}

/// `notes=full` lines: one per check that is not Supported for Rust, in the line grammar.
pub fn full_note_lines(config: &Config) -> Vec<String> {
    coverage_entries(config)
        .into_iter()
        .filter(|e| !e.status.label.is_supported())
        .map(|e| format!("{NOTE_LINE_PREFIX}{}", e.status.line(&e.name)))
        .collect()
}

/// Every note line a run prints (text output only), or none when notes are off or the run
/// touched no `.rs` file; a Go-only run stays byte-identical.
pub fn note_lines(rec: &DispatchRecord, config: &Config, notes: NotesMode) -> Vec<String> {
    if notes == NotesMode::Off || !rec.has_rust_files() {
        return Vec::new();
    }
    let summary = summarize(rec, config);
    let mut lines = Vec::new();
    if let Some(reason) = &summary.model_build_failed {
        lines.push(format!(
            "{NOTE_MODEL_BUILD_FAILED_OPEN}{reason}{NOTE_MODEL_BUILD_FAILED_TAIL}"
        ));
    }
    lines.push(summary.line());
    lines.extend(summary.hints().iter().map(Hint::render));
    if notes == NotesMode::Full {
        lines.extend(full_note_lines(config));
    }
    // Check names come from repo config, so they get the same control-character strip as findings.
    lines
        .iter()
        .map(|l| crate::inline_ignores::sanitize::strip_unsafe_with_paths(l, &[]))
        .collect()
}

/// `--notes` flag over the config key over the default.
pub fn resolve_notes(flag: Option<NotesMode>, config: &Config) -> NotesMode {
    flag.or(config.notes).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #![allow(non_snake_case)]

    use super::*;
    use crate::config::{Check, Severity, default_checks};
    use clap::CommandFactory;

    /// Fails when a `kibitzer ...` invocation in user-facing text names a subcommand or long
    /// flag the clap command tree does not define (e.g. a pointer to a command still pending).
    fn assert_invocation_exists(text: &str) {
        let start = text
            .find("kibitzer ")
            .expect("text names the kibitzer binary");
        let mut cmd = crate::Cli::command();
        for tok in text[start..].split_whitespace().skip(1) {
            let tok = tok.trim_end_matches([',', '.', ';', ')']);
            if let Some(long) = tok.strip_prefix("--") {
                assert!(
                    cmd.get_arguments().any(|a| a.get_long() == Some(long)),
                    "`{text}`: `{cmd}` has no flag --{long}",
                    cmd = cmd.get_name()
                );
            } else {
                match cmd.find_subcommand(tok) {
                    Some(sub) => cmd = sub.clone(),
                    None => {
                        assert!(
                            cmd.get_subcommands().next().is_none(),
                            "`{text}`: `{}` has no subcommand `{tok}`",
                            cmd.get_name()
                        );
                        break;
                    }
                }
            }
        }
    }

    #[test]
    fn note_details_should_ReferenceOnlyRegisteredCommands_When_PointingAtDetails() {
        assert_invocation_exists(NOTE_DETAILS);
        assert_invocation_exists(NOTE_ENABLE_HINT);
        assert_invocation_exists(&format!("{ENABLE_COMMAND_PREFIX}x"));
        assert!(
            std::panic::catch_unwind(|| assert_invocation_exists("kibitzer frobnicate rust"))
                .is_err(),
            "the guard must reject an unregistered subcommand"
        );
    }

    fn config_with(extra: Vec<Check>, disabled: &[&str]) -> Config {
        let mut checks = default_checks();
        checks.extend(extra);
        Config {
            checks,
            disabled: disabled.iter().map(|s| s.to_string()).collect(),
            ..Config::default()
        }
    }

    fn command_check(name: &str) -> Check {
        Check {
            name: name.to_string(),
            command: Some("true {file}".to_string()),
            ..check_template()
        }
    }

    fn check_template() -> Check {
        serde_json::from_value(serde_json::json!({
            "name": "t", "command": "true", "severity": "advisory"
        }))
        .unwrap()
    }

    fn line(config: &Config, name: &str) -> String {
        let e = coverage_entries(config)
            .into_iter()
            .find(|e| e.name == name)
            .unwrap_or_else(|| panic!("no entry {name}"));
        e.status.line(&e.name)
    }

    #[test]
    fn coverage_lines_should_ApplyPrecedence_When_StatesCombine() {
        let mut enabled = check_template();
        enabled.name = "import-cycles".into();
        enabled.severity = Severity::Advisory;
        let config = config_with(
            vec![enabled, command_check("my-lint")],
            &["go-blank-imports", "rust-file-size"],
        );
        assert!(line(&config, "go-blank-imports").contains("Not applicable for Rust"));
        assert_eq!(
            line(&config, "rust-file-size"),
            "rust-file-size: Disabled (by config)"
        );
        assert_eq!(
            line(&config, "import-cycles"),
            "import-cycles: Supported (opt-in, enabled)"
        );
        assert_eq!(
            line(&config, "my-lint"),
            "my-lint: Unmapped (no Rust parity record)"
        );
    }

    #[test]
    fn universe_should_ListDisabledAndOptInRows_When_NotInConfig() {
        let config = config_with(Vec::new(), &["rust-file-size"]);
        let names = universe(&config);
        assert!(names.contains(&"rust-file-size".to_string()));
        assert!(names.contains(&"import-cycles".to_string()));
        let unique: std::collections::BTreeSet<_> = names.iter().collect();
        assert_eq!(unique.len(), names.len());
    }

    // ---- run summary (Task 1.8c): structure against the constants, never literal text ----

    use crate::check_result::CheckResult;

    fn default_config() -> Config {
        Config {
            checks: default_checks(),
            ..Config::default()
        }
    }

    fn check(config: &Config, name: &str) -> Check {
        config
            .checks
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("no check {name}"))
            .clone()
    }

    fn result(name: &str, findings: usize) -> CheckResult {
        let out = (0..findings)
            .map(|i| format!("src/a.rs:{i}: finding"))
            .collect::<Vec<_>>()
            .join("\n");
        CheckResult::new(name, Severity::Advisory, findings == 0, out)
    }

    /// A record of an explicit batch run where `ran` checks hit each file.
    fn record(entry: Entry, files: &[&str], ran: &[(&str, usize)]) -> (DispatchRecord, Config) {
        let config = default_config();
        let mut rec = DispatchRecord::new(entry);
        for f in files {
            rec.add_rust_file(f);
            for (name, findings) in ran {
                rec.dispatched(&check(&config, name), f, &result(name, *findings));
            }
        }
        (rec, config)
    }

    fn assert_structure(line: &str) {
        assert!(line.starts_with(NOTE_PREFIX), "{line}");
        assert!(!line.contains('\n') && line.is_ascii(), "{line}");
        assert!(line.chars().count() <= MAX_NOTE_CHARS, "{line}");
        assert!(!line.contains('\u{1b}'), "{line}");
    }

    fn summary_line(entry: Entry, files: &[&str], ran: &[(&str, usize)]) -> String {
        let (rec, config) = record(entry, files, ran);
        let lines = note_lines(&rec, &config, NotesMode::Summary);
        assert!(lines.len() <= 2, "{lines:?}");
        assert_structure(&lines[0]);
        lines[0].clone()
    }

    #[test]
    fn hints_should_PrintOnlyWhenRelevant_When_RunHasNoFindingsOrIdleOptIn() {
        let (rec, config) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 0)]);
        let lines = note_lines(&rec, &config, NotesMode::Summary);
        assert_eq!(lines.len(), 1, "no findings, no idle opt-in: {lines:?}");
        let (rec, config) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 2)]);
        let lines = note_lines(&rec, &config, NotesMode::Summary);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(
            lines[1],
            format!(
                "{HINT_PREFIX}{HINT_FALSE_POSITIVE}{NOTE_WRONG_FINDING_URL}{HINT_FALSE_POSITIVE_CLOSE}"
            )
        );
        assert!(lines[1].contains("kibitzer:ignore"), "{}", lines[1]);
        assert!(!lines[0].contains(NOTE_WRONG_FINDING_URL), "{}", lines[0]);
    }

    #[test]
    fn hint_should_NameConfigKeyPerIdleCheck_When_OptInRanWithNothingToCheck() {
        let mut s = RustSummary {
            entry: Some(Entry::Batch),
            n: 1,
            f: 1,
            ..RustSummary::default()
        };
        s.enabled_opt_in = vec!["layering".into(), "naming-rules".into(), "x".into()];
        s.enabled_outcome.insert(
            "layering".into(),
            EnabledOutcome::NothingToCheck("no layers declared", "architecture.layers"),
        );
        s.enabled_outcome.insert(
            "naming-rules".into(),
            EnabledOutcome::NothingToCheck("no naming_rules declared", "architecture.naming_rules"),
        );
        s.enabled_outcome.insert(
            "x".into(),
            EnabledOutcome::NotRun(NotRunReason::SingleFileMode),
        );
        let hints = s.hints();
        assert_eq!(hints.len(), 1, "{hints:?}");
        assert_eq!(
            hints[0].render(),
            format!(
                "{HINT_PREFIX}layering{HINT_NEEDS}architecture.layers{HINT_IN}{OPT_IN_CONFIG_FILE}; naming-rules{HINT_NEEDS}architecture.naming_rules{HINT_IN}{OPT_IN_CONFIG_FILE} ({OPT_IN_DOC_URL})"
            )
        );
        let json = s.to_json();
        assert_eq!(json["hints"][0]["kind"], "opt-in-config");
        assert_eq!(json["hints"][0]["checks"][1]["check"], "naming-rules");
        s.r = 1;
        assert_eq!(s.to_json()["hints"][1]["kind"], "false-positive");
    }

    #[test]
    fn hint_lines_should_ReferenceOnlyRealCommandsAndDocs_When_Rendered() {
        let hints = [
            Hint::OptInConfig(vec![("layering".into(), "architecture.layers")]),
            Hint::FalsePositive,
        ];
        for hint in hints {
            let line = hint.render();
            assert!(line.starts_with(HINT_PREFIX) && line.is_ascii(), "{line}");
            assert!(!line.contains('\n') && !line.contains('\u{1b}'), "{line}");
            if line.contains("kibitzer ") {
                assert_invocation_exists(&line);
            }
            for url in line
                .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
                .filter(|t| t.starts_with("https://"))
            {
                let rel = url
                    .strip_prefix(DOCS_URL_BASE)
                    .unwrap_or_else(|| panic!("{url} must start with {DOCS_URL_BASE}"));
                let path = rel.split('#').next().unwrap_or(rel);
                assert!(
                    Path::new(env!("CARGO_MANIFEST_DIR")).join(path).is_file(),
                    "{path} must exist"
                );
            }
        }
    }

    #[test]
    fn note_lines_should_BeEmpty_When_RunHasNoRsFile() {
        let (rec, config) = record(Entry::Batch, &[], &[]);
        assert!(note_lines(&rec, &config, NotesMode::Full).is_empty());
        let mut go = DispatchRecord::new(Entry::Batch);
        go.add_rust_file("main.go");
        go.add_rust_file("vendor/x/y.rs");
        assert!(!go.has_rust_files());
        assert!(note_lines(&go, &config, NotesMode::Summary).is_empty());
    }

    #[test]
    fn summary_should_FollowFieldOrder_When_AllGroupsPresent() {
        let (rec, config) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 2)]);
        let s = summarize(&rec, &config);
        assert_eq!((s.n, s.f, s.r), (1, 1, 2));
        assert!(s.k > 0 && s.x > 0);
        let line = s.line();
        assert_structure(&line);
        let order = [
            format!("{NOTE_PREFIX}1 {NOTE_CHECKS_RAN} 1 {NOTE_FILE} ("),
            format!("), 2 {NOTE_FINDINGS}"),
            format!("{GROUP_OPT_IN_OFF_NOUN}s {GROUP_OPT_IN_OFF_TAIL}"),
            NOTE_ENABLE_HINT.to_string(),
            format!("{GROUP_NOT_RUN}: "),
            NOTE_DETAILS.to_string(),
        ];
        let mut at = 0;
        for part in &order {
            let found = line[at..].find(part.as_str());
            assert!(found.is_some(), "`{part}` after {at} in {line}");
            at += found.unwrap();
        }
        assert!(
            !line.contains(&format!("{NOTE_FILE}s")),
            "singular for one file: {line}"
        );
        assert!(
            !line.contains("opt-in off"),
            "the old count label read as a finding count: {line}"
        );
    }

    #[test]
    fn note_should_NameRanChecksWithCap_When_MoreThanCapRan() {
        let mut s = RustSummary {
            entry: Some(Entry::Batch),
            n: 8,
            f: 2,
            ..RustSummary::default()
        };
        s.ran_names = (0..8).map(|i| format!("c{i}")).collect();
        let line = s.line();
        assert_structure(&line);
        assert!(
            line.contains(&format!("2 {NOTE_FILES} (c0, c1, +6 {NOTE_NAMES_MORE})")),
            "{line}"
        );
    }

    #[test]
    fn note_should_NameFindingProducersFirst_When_SomeRanChecksFoundNothing() {
        let mut s = RustSummary {
            entry: Some(Entry::Batch),
            n: 6,
            f: 2,
            r: 3,
            ..RustSummary::default()
        };
        s.ran_names = (0..6).map(|i| format!("c{i}")).collect();
        s.ran_findings.insert("c4".into(), 2);
        s.ran_findings.insert("c5".into(), 1);
        let line = s.line();
        assert_structure(&line);
        assert!(
            line.contains(&format!(
                "2 {NOTE_FILES} (c4, c5, +4 {NOTE_NAMES_MORE} {NOTE_MORE_QUIET})"
            )),
            "{line}"
        );
    }

    #[test]
    fn listing_should_OmitPlannedLegend_When_NoPlannedCheckRowRemains() {
        let config = default_config();
        let all = coverage_section(&config, None);
        assert!(!all.contains(PLANNED_LEGEND), "{all}");
        let supported = coverage_section(&config, Some("supported"));
        assert!(!supported.contains(PLANNED_LEGEND), "{supported}");
    }

    #[test]
    fn enabled_opt_in_should_ReportOutcomePerCheck_When_Named() {
        let mut s = RustSummary {
            entry: Some(Entry::Batch),
            n: 1,
            f: 1,
            ..RustSummary::default()
        };
        s.enabled_opt_in = vec!["a".into(), "b".into(), "c".into(), "d".into()];
        s.enabled_outcome.insert("a".into(), EnabledOutcome::Ran(0));
        s.enabled_outcome.insert("b".into(), EnabledOutcome::Ran(1));
        s.enabled_outcome.insert(
            "c".into(),
            EnabledOutcome::NothingToCheck("no layers declared", "architecture.layers"),
        );
        s.enabled_outcome.insert(
            "d".into(),
            EnabledOutcome::NotRun(NotRunReason::SingleFileMode),
        );
        let group = s
            .groups(DETAIL_LEVELS[0])
            .into_iter()
            .find(|g| g.starts_with(GROUP_ENABLED_OPT_IN))
            .expect("enabled group");
        for part in [
            format!("a ({OUTCOME_RAN}, 0 findings)"),
            format!("b ({OUTCOME_RAN}, 1 finding)"),
            format!("d ({OUTCOME_DID_NOT_RUN_OPEN}single-file mode)"),
        ] {
            assert!(group.contains(&part), "{part}: {group}");
        }
        assert!(
            !group.contains("c ("),
            "idle check is not in the active group: {group}"
        );
        let idle = s
            .groups(DETAIL_LEVELS[0])
            .into_iter()
            .find(|g| g.starts_with(GROUP_ENABLED_IDLE))
            .expect("idle group");
        assert_eq!(
            idle,
            format!("{GROUP_ENABLED_IDLE}: c (no layers declared)")
        );
    }

    #[test]
    fn layering_should_ReportDidNotRun_When_NoLayersDeclared() {
        let mut config = default_config();
        let mut c = check(&config, "rust-file-size");
        c.name = "layering".to_string();
        config.checks.push(c.clone());
        let mut rec = DispatchRecord::new(Entry::Batch);
        rec.add_rust_file("src/a.rs");
        rec.dispatched_whole_repo(&c, &result("layering", 0));
        let s = summarize(&rec, &config);
        assert_eq!(
            s.enabled_outcome["layering"],
            EnabledOutcome::NothingToCheck("no layers declared", "architecture.layers")
        );
        assert!(!s.ran_names.contains(&"layering".to_string()));
        config.architecture.layers = vec!["domain".into(), "infra".into()];
        let s = summarize(&rec, &config);
        assert_eq!(s.enabled_outcome["layering"], EnabledOutcome::Ran(0));
        assert!(s.ran_names.contains(&"layering".to_string()));
    }

    #[test]
    fn opt_in_off_classes_should_CoverEveryOptInRow_When_Listed() {
        let rows = optin_rows();
        assert!(!rows.is_empty());
        // Per-file opt-ins are listed by hand so a new one is a deliberate choice.
        const PER_FILE: &[&str] = &[
            "duplicate-code-fuzzy",
            "split-loop-rust",
            "primitive-obsession-rust",
            "rust-error-context",
            "test-no-assertion-rust",
            "lost-error-cause-rust",
            "table-driven-test-candidate-rust",
        ];
        for name in rows {
            let snippet = optin_snippet(name).expect("opt-in row");
            assert!(
                PER_FILE.contains(&name) || snippet.contains("architecture_checker"),
                "{name} is neither an architecture check nor a listed per-file opt-in"
            );
        }
    }

    #[test]
    fn note_pointers_should_ResolveToRealFiles_When_Printed() {
        for url in [NOTE_WRONG_FINDING_URL, OPT_IN_DOC_URL] {
            // Both are printed only on `hint:` lines (see `hint_lines_should_...`).
            let rel = url
                .strip_prefix(DOCS_URL_BASE)
                .unwrap_or_else(|| panic!("{url} must start with {DOCS_URL_BASE}"));
            let path = rel.split('#').next().unwrap_or(rel);
            assert!(
                Path::new(env!("CARGO_MANIFEST_DIR")).join(path).is_file(),
                "{path} must exist"
            );
        }
        let doc = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/rust-parity.md"),
        )
        .expect("docs/rust-parity.md");
        assert!(doc.contains("<a id=\"opt-in\"></a>"), "opt-in anchor");
    }

    #[test]
    fn summary_should_OmitPlannedAndNotApplicableCounts_When_TheyAreNonZero() {
        let (rec, config) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 2)]);
        let s = summarize(&rec, &config);
        assert!(s.a > 0, "fixture must have a non-zero group");
        let line = s.line();
        assert!(!line.contains(GROUP_PLANNED), "{line}");
        assert!(!line.contains(GROUP_NOT_APPLICABLE), "{line}");
        // They stay on the per-check surfaces.
        let full = full_note_lines(&config).join("\n");
        assert!(full.contains("Not applicable"), "{full}");
    }

    #[test]
    fn summary_should_ClassifyRegistryNamedCheck_When_NamedAfterItsChecker() {
        // `encapsulate-variable` is the registry name behind default `go-encapsulate-variable`.
        let mut config = default_config();
        let mut renamed = check(&config, "go-encapsulate-variable");
        renamed.name = "encapsulate-variable".to_string();
        config.checks.push(renamed.clone());
        let mut rec = DispatchRecord::new(Entry::Batch);
        rec.add_rust_file("src/a.rs");
        rec.dispatched_whole_repo(&renamed, &result("encapsulate-variable", 1));
        let s = summarize(&rec, &config);
        assert_eq!(s.u, 0, "no unclassified check: {}", s.line());
        assert_eq!(s.unmapped_findings, 0);
    }

    #[test]
    fn summary_should_ClassifyEveryRegisteredName_When_ConfiguredUnderItsRegistryName() {
        // The harness-style config: one check per registry name, all configured.
        let mut config = default_config();
        for (field, name) in crate::registry_names() {
            if field == "default" || config.checks.iter().any(|c| c.name == name) {
                continue;
            }
            let mut c = check(&config, "rust-file-size");
            c.name = name.clone();
            c.checker = None;
            c.architecture_checker = None;
            match field {
                "architecture_checker" => c.architecture_checker = Some(name),
                _ => c.checker = Some(name),
            }
            config.checks.push(c);
        }
        let mut rec = DispatchRecord::new(Entry::Batch);
        rec.add_rust_file("src/a.rs");
        for c in &config.checks {
            rec.dispatched_whole_repo(c, &result(&c.name, 0));
        }
        let s = summarize(&rec, &config);
        assert!(config.checks.iter().any(|c| c.name == "package-size"));
        assert!(s.n > 0, "{}", s.line());
        assert_eq!(s.u, 0, "unclassified checks in: {}", s.line());
    }

    #[test]
    fn summary_should_CountExemptNonRustNameAsNotApplicable_When_ItHasNoRustRow() {
        let java = "bulk-fetch-linear-scan-java";
        assert!(crate::language_parity::exempts_rust_row(java));
        let rec = DispatchRecord::new(Entry::Batch);
        let base = summarize(&rec, &default_config());
        let mut config = default_config();
        let mut c = check(&config, "rust-file-size");
        c.name = java.to_string();
        c.checker = Some(java.to_string());
        config.checks.push(c);
        let s = summarize(&rec, &config);
        assert_eq!(s.u, base.u, "exempt name is not unclassified: {}", s.line());
        assert_eq!(s.a, base.a + 1, "counted not applicable: {}", s.line());
    }

    #[test]
    fn summary_should_OmitDetailsAndZeroGroups_When_NoGaps() {
        let mut s = RustSummary {
            entry: Some(Entry::Batch),
            n: 3,
            f: 2,
            r: 4,
            ..RustSummary::default()
        };
        assert_eq!(
            s.line(),
            format!("{NOTE_PREFIX}3 {NOTE_CHECKS_RAN} 2 {NOTE_FILES}, 4 {NOTE_FINDINGS}")
        );
        s.r = 0;
        let line = s.line();
        assert!(line.ends_with(NOTE_ZERO_FINDINGS), "{line}");
        assert!(!line.contains(NOTE_DETAILS));
    }

    #[test]
    fn summary_should_ShowZeroFindingsWithGaps_When_ExplicitCleanRun() {
        let line = summary_line(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 0)]);
        assert!(
            line.contains(NOTE_ZERO_FINDINGS) && line.contains(NOTE_DETAILS),
            "{line}"
        );
    }

    #[test]
    fn summary_should_NeverSayZeroRustFindings_When_HookEntry() {
        let line = summary_line(Entry::Hook, &["src/a.rs"], &[("rust-file-size", 0)]);
        assert!(
            line.contains(NOTE_THIS_EDIT) && !line.contains(NOTE_ZERO_FINDINGS),
            "{line}"
        );
        let with = summary_line(Entry::Hook, &["src/a.rs"], &[("rust-file-size", 1)]);
        assert!(with.contains(&format!(", 1 {NOTE_FINDINGS}")), "{with}");
    }

    #[test]
    fn explicit_run_should_PrintNoChecksRan_When_NoCheckDispatched() {
        let (mut rec, config) = record(Entry::Batch, &[], &[]);
        rec.add_rust_file("src/a.rs");
        rec.skip_file("src/big.rs", SkipReason::SizeCap);
        let line = note_lines(&rec, &config, NotesMode::Summary).remove(0);
        assert_structure(&line);
        assert!(
            line.starts_with(&format!("{NOTE_PREFIX}{NOTE_NO_CHECKS_RAN} (")),
            "{line}"
        );
        assert!(line.contains(SkipReason::SizeCap.as_str()));
        assert!(!line.contains(NOTE_CHECKS_RAN) && !line.contains(NOTE_ZERO_FINDINGS));
    }

    #[test]
    fn hook_entry_should_PrintNoChecksRanOnThisEdit_When_NothingDispatched() {
        let mut rec = DispatchRecord::new(Entry::Hook);
        rec.skip_file("src/big.rs", SkipReason::SizeCap);
        let line = note_lines(&rec, &default_config(), NotesMode::Summary).remove(0);
        assert!(
            line.starts_with(&format!(
                "{NOTE_PREFIX}{NOTE_NO_CHECKS_RAN} on {NOTE_THIS_EDIT} ("
            )),
            "{line}"
        );
    }

    #[test]
    fn explicit_run_should_NotSayNoChecksRan_When_OnlyUnmappedChecksFound() {
        let mut config = default_config();
        let mut plugin = check(&config, "rust-file-size");
        plugin.name = "my-plugin".to_string();
        plugin.checker = None;
        plugin.command = Some("my-plugin-cmd".to_string());
        config.checks.push(plugin.clone());
        let mut rec = DispatchRecord::new(Entry::Batch);
        rec.add_rust_file("src/a.rs");
        rec.dispatched(&plugin, "src/a.rs", &result("my-plugin", 1));
        let s = summarize(&rec, &config);
        assert_eq!((s.n, s.r, s.u, s.unmapped_findings), (0, 0, 1, 1));
        let line = s.line();
        assert!(
            line.starts_with(&format!("{NOTE_PREFIX}{NOTE_NO_PARITY_RECORD}")),
            "{line}"
        );
        assert!(!line.contains(NOTE_NO_CHECKS_RAN), "{line}");
        assert_eq!(line.matches(GROUP_UNMAPPED).count(), 1, "{line}");
    }

    #[test]
    fn r_should_ExcludeUnmappedCheckFindings_When_CountedCheckAlsoFound() {
        let mut config = default_config();
        let mut cmd = check(&config, "rust-file-size");
        cmd.name = "user-lint".to_string();
        cmd.checker = None;
        cmd.command = Some("user-lint-cmd".to_string());
        config.checks.push(cmd.clone());
        let mut rec = DispatchRecord::new(Entry::Batch);
        rec.add_rust_file("src/a.rs");
        rec.dispatched(
            &check(&config, "rust-file-size"),
            "src/a.rs",
            &result("rust-file-size", 1),
        );
        rec.dispatched(&cmd, "src/a.rs", &result("user-lint", 1));
        let s = summarize(&rec, &config);
        assert_eq!((s.n, s.r, s.u), (1, 1, 1));
    }

    #[test]
    fn mixed_run_should_CountOnlyRustFileFindings_When_GoFileAlsoChecked() {
        let config = default_config();
        let mut rec = DispatchRecord::new(Entry::Batch);
        rec.add_rust_file("src/a.rs");
        let c = check(&config, "rust-file-size");
        rec.dispatched(&c, "main.go", &result("rust-file-size", 5));
        rec.dispatched(&c, "src/a.rs", &result("rust-file-size", 0));
        let s = summarize(&rec, &config);
        assert_eq!((s.n, s.r, s.f), (1, 0, 1));
        let go_only = summarize(&rec, &config);
        assert!(go_only.line().contains(NOTE_ZERO_FINDINGS));
    }

    #[test]
    fn skipped_files_should_BeCountedInSNotF_When_CapsHit() {
        let (mut rec, config) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 0)]);
        rec.skip_file("src/big.rs", SkipReason::SizeCap);
        rec.skip_file("src/bad.rs", SkipReason::ParseError);
        let s = summarize(&rec, &config);
        assert_eq!(s.f, 1);
        assert_eq!(s.skipped.values().sum::<usize>(), 2);
        let full = s.groups(DETAIL_LEVELS[0]).join(NOTE_GROUP_SEP);
        assert!(full.contains(&format!("{GROUP_SKIPPED}: 2 (")), "{full}");
        assert!(s.line().contains(&format!("{GROUP_SKIPPED}: 2")));
    }

    #[test]
    fn enabled_opt_in_should_CountInNAndBeNamed_When_ConfigEnablesIt() {
        let mut config = default_config();
        let mut c = check(&config, "rust-file-size");
        c.name = "import-cycles".to_string();
        config.checks.push(c.clone());
        let mut rec = DispatchRecord::new(Entry::Batch);
        rec.add_rust_file("src/a.rs");
        rec.dispatched_whole_repo(&c, &result("import-cycles", 0));
        let s = summarize(&rec, &config);
        assert_eq!(s.enabled_opt_in, vec!["import-cycles".to_string()]);
        assert!(s.n >= 1);
        let full = s.groups(DETAIL_LEVELS[0]).join(NOTE_GROUP_SEP);
        assert!(
            full.contains(&format!("{GROUP_ENABLED_OPT_IN}: import-cycles")),
            "{full}"
        );
        assert!(s.line().contains(GROUP_ENABLED_OPT_IN));
    }

    #[test]
    fn truncation_should_DropInFixedOrder_When_LineExceedsLimit() {
        let long = |n: usize| format!("{}-name", "x".repeat(n));
        let mut s = RustSummary {
            entry: Some(Entry::Batch),
            n: 2,
            f: 3,
            r: 1,
            p: 5,
            a: 5,
            ..RustSummary::default()
        };
        s.enabled_opt_in = (0..6).map(|_| long(120)).collect();
        s.ran_names = vec!["a".into(), "b".into()];
        s.ran_findings.insert("a".into(), 1);
        s.promoted
            .insert("v0.2.0".into(), (0..6).map(|_| long(120)).collect());
        s.skipped.insert(SkipReason::SizeCap, 2);
        s.skipped.insert(SkipReason::ParseError, 1);
        let line = s.line();
        assert_structure(&line);
        // Names collapse to counts before the skip breakdown or the URL go.
        assert!(
            line.contains(&format!("{GROUP_ENABLED_OPT_IN}: 6")),
            "{line}"
        );
        assert!(
            line.contains(&format!("{GROUP_NEW_DEFAULT_OPEN}v0.2.0: 6")),
            "{line}"
        );
        for must in [
            format!("2 {NOTE_CHECKS_RAN}"),
            format!("1 {NOTE_FINDINGS}"),
            NOTE_DETAILS.to_string(),
        ] {
            assert!(line.contains(&must), "{must}: {line}");
        }
        // Each level drops strictly more than the previous one.
        let lens: Vec<usize> = DETAIL_LEVELS
            .iter()
            .map(|d| {
                let mut parts = vec![s.head(d.ran_names)];
                parts.extend(s.groups(*d));
                parts.join(NOTE_GROUP_SEP).len()
            })
            .collect();
        assert!(lens.windows(2).all(|w| w[0] > w[1]), "{lens:?}");
    }

    #[test]
    fn notes_should_ResolveFlagOverConfigOverDefault_When_ResolvingMode() {
        let mut config = default_config();
        assert_eq!(resolve_notes(None, &config), NotesMode::Summary);
        config.notes = Some(NotesMode::Full);
        assert_eq!(resolve_notes(None, &config), NotesMode::Full);
        assert_eq!(resolve_notes(Some(NotesMode::Off), &config), NotesMode::Off);
        let (rec, config) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 1)]);
        assert!(note_lines(&rec, &config, NotesMode::Off).is_empty());
    }

    #[test]
    fn notes_full_should_ListEveryNonSupportedCheck_When_RequestedWithOneSummary() {
        let (rec, config) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 1)]);
        let lines = note_lines(&rec, &config, NotesMode::Full);
        assert_eq!(
            lines.iter().filter(|l| l.starts_with(NOTE_PREFIX)).count(),
            1,
            "exactly one summary line"
        );
        let per_check: Vec<&String> = lines
            .iter()
            .filter(|l| !l.starts_with(NOTE_PREFIX) && !l.starts_with(HINT_PREFIX))
            .collect();
        assert!(
            per_check
                .iter()
                .all(|l| l.starts_with(NOTE_LINE_PREFIX) && l.is_ascii())
        );
        let has = |name: &str| {
            per_check
                .iter()
                .any(|l| l.starts_with(&format!("{NOTE_LINE_PREFIX}{name}: ")))
        };
        assert!(has("go-blank-imports") && has("lcom") && has("import-cycles"));
        assert!(!has("rust-file-size"));
        assert!(
            per_check
                .iter()
                .all(|l| l.chars().count() <= MAX_LINE_CHARS + NOTE_LINE_PREFIX.len())
        );
    }

    #[test]
    fn model_check_should_BeCountedUnsupportedOnlyFromParityRow_When_ResultIsEmpty() {
        let config = default_config();
        // No Planned check row remains, so nothing is counted P.
        let (rec, _) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 0)]);
        let s = summarize(&rec, &config);
        assert_eq!(s.p, 0);
        assert!(
            !full_note_lines(&config)
                .iter()
                .any(|l| l.contains("Planned"))
        );
        // A Supported whole-repo check with an empty result is silent and counted in N when run.
        let mut with = config.clone();
        let mut c = check(&config, "go-encapsulate-variable");
        c.name = "import-cycles".to_string();
        with.checks.push(c.clone());
        let mut rec = DispatchRecord::new(Entry::Batch);
        rec.add_rust_file("src/a.rs");
        rec.dispatched_whole_repo(&c, &result("import-cycles", 0));
        assert!(summarize(&rec, &with).n >= 1);
        // The same check from a single-file entry point lands in X (single-file mode).
        let mut single = DispatchRecord::new(Entry::SingleFile);
        single.add_rust_file("src/a.rs");
        single.dispatched(&c, "src/a.rs", &result("import-cycles", 0));
        let s = summarize(&single, &with);
        assert_eq!(s.n, 0);
        assert!(
            s.not_run
                .get(&NotRunReason::SingleFileMode)
                .is_some_and(|n| *n >= 1)
        );
    }

    #[test]
    fn scope_excluded_check_should_CountInXNotN_When_NoRsFileMatchesScope() {
        let mut config = default_config();
        let mut c = check(&config, "rust-file-size");
        c.name = "import-cycles".to_string();
        c.scope = vec!["**/*.go".to_string()];
        config.checks.push(c.clone());
        let mut rec = DispatchRecord::new(Entry::Batch);
        rec.add_rust_file("src/a.rs");
        rec.dispatched_whole_repo(&c, &result("import-cycles", 0));
        let s = summarize(&rec, &config);
        assert!(
            s.not_run
                .get(&NotRunReason::ScopeExcluded)
                .is_some_and(|n| *n >= 1)
        );
        assert!(!s.ran_names.contains(&"import-cycles".to_string()));
        assert_eq!(
            s.enabled_outcome["import-cycles"],
            EnabledOutcome::NotRun(NotRunReason::ScopeExcluded)
        );
    }

    #[test]
    fn model_build_failure_should_MoveModelChecksToXAndAddLine_When_Reported() {
        let mut config = default_config();
        let mut c = check(&config, "rust-file-size");
        c.name = "import-cycles".to_string();
        c.checker = None;
        c.command = None;
        c.architecture_checker = Some("import-cycles".to_string());
        config.checks.push(c);
        let mut rec = DispatchRecord::new(Entry::Batch);
        rec.add_rust_file("src/a.rs");
        rec.set_model_build_failed("parse error in src/a.rs");
        let lines = note_lines(&rec, &config, NotesMode::Summary);
        assert!(
            lines[0].starts_with(NOTE_MODEL_BUILD_FAILED_OPEN)
                && lines[0].ends_with(NOTE_MODEL_BUILD_FAILED_TAIL)
        );
        let s = summarize(&rec, &config);
        assert!(
            s.not_run
                .get(&NotRunReason::ModelBuildFailed)
                .is_some_and(|n| *n >= 1)
        );
    }

    #[test]
    fn alias_rows_should_BeExcludedFromEveryCount_When_RustSiblingServesGoNamedCheck() {
        // Every alias row is skipped by `summarize`; none exists until a Go-named row gains a
        // Sibling/OptIn reach, so this iterates whatever rows are aliases today.
        let config = default_config();
        let (rec, _) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 0)]);
        let counted = {
            let s = summarize(&rec, &config);
            s.p + s.a + s.k + s.d + s.x + s.u + s.n
        };
        let aliases = checker_rows()
            .filter(|(_, r)| alias_of(r.name).is_some())
            .count();
        let non_alias = universe(&config)
            .iter()
            .filter(|n| alias_of(n).is_none())
            .count();
        assert!(
            counted <= non_alias,
            "{counted} > {non_alias} (aliases: {aliases})"
        );
    }

    #[test]
    fn rust_coverage_json_should_CarryCountsAndNoNoteText_When_Serialized() {
        let (rec, config) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 1)]);
        let json = summarize(&rec, &config).to_json();
        for key in ["n", "f", "r", "p", "a", "k", "d", "x", "u"] {
            assert!(json[key].is_u64(), "{key}");
        }
        assert!(json["skipped"].is_object() && json["enabled_opt_in"].is_array());
        assert!(!json.to_string().contains(NOTE_LINE_PREFIX));
    }

    #[test]
    fn single_file_entry_should_NotDispatchCrossFileCheck_When_RunOnRsFile() {
        let repo = crate::test_support::TempRepo::new(
            "single-dispatch",
            &[("src/lib.rs", "pub fn f() {}\n")],
        );
        let config = default_config();
        let registry = crate::plugin::Registry::load(&repo.root().join("no-registry.json"));
        let run_ctx = crate::run_context::RunContext::load(repo.root()).unwrap();
        let mut rec = DispatchRecord::new(Entry::SingleFile);
        let file = repo.root().join("src/lib.rs");
        crate::check::run_checks_for_trigger_recorded(
            &config.checks,
            "batch",
            crate::check::DispatchTarget {
                repo_root: repo.root(),
                file_path: &file,
                changed_lines: None,
            },
            &registry,
            &run_ctx,
            &mut rec,
        )
        .unwrap();
        let ran = rec.dispatched_checks();
        assert!(
            ran.contains(&"rust-file-size") && ran.contains(&"duplicate-code"),
            "{ran:?}"
        );
        assert!(!ran.contains(&"duplicate-code-cross-file"), "{ran:?}");
        let s = summarize(&rec, &config);
        assert!(
            s.not_run
                .get(&NotRunReason::SingleFileMode)
                .is_some_and(|n| *n >= 1)
        );
    }

    // ---- output contract (Task 1.8f) -------------------------------------------------

    /// Parses `<name>: <label>[ <detail>][ <suffix>...]` against the closed constant sets;
    /// any other token is an error.
    fn parse_check_line(line: &str) -> Result<(String, Label), String> {
        let (name, rest) = line.split_once(": ").ok_or("no `: `")?;
        if name.is_empty() || name.contains(' ') {
            return Err(format!("bad name {name:?}"));
        }
        let label = Label::ALL
            .iter()
            .filter(|l| rest.starts_with(l.as_str()))
            .max_by_key(|l| l.as_str().len())
            .ok_or_else(|| format!("no closed label in {rest:?}"))?;
        let mut tail = &rest[label.as_str().len()..];
        let mut detail_seen = false;
        let mut suffix_rank = 0;
        while !tail.is_empty() {
            let part = tail.strip_prefix(' ').ok_or("missing space")?;
            // A line cut to the length limit ends in `...` inside its last field.
            if part.ends_with(LINE_TRUNCATION_MARK) && !part.contains(')') {
                return Ok((name.to_string(), *label));
            }
            let end = part
                .rfind(')')
                .map(|_| closing_paren(part))
                .ok_or("no `)`")?;
            let token = &part[..=end];
            tail = &part[end + 1..];
            let form = |open: &str| token.starts_with(open) && token.ends_with(')');
            if form(DETAIL_REASON_OPEN) || form(DETAIL_SEE_OPEN) || form(DETAIL_ALIAS_OPEN) {
                if detail_seen || suffix_rank > 0 {
                    return Err(format!("detail out of place: {token}"));
                }
                detail_seen = true;
                continue;
            }
            let rank = [
                SUFFIX_NEW_DEFAULT_OPEN,
                SUFFIX_NOT_RUN_OPEN,
                SUFFIX_ENABLE_OPEN,
            ]
            .iter()
            .position(|o| form(o))
            .ok_or_else(|| format!("unknown token {token}"))?
                + 1;
            if rank <= suffix_rank {
                return Err(format!("suffix out of order: {token}"));
            }
            suffix_rank = rank;
        }
        Ok((name.to_string(), *label))
    }

    /// Index of the `)` that closes the `(` opening `part` (nesting-aware).
    fn closing_paren(part: &str) -> usize {
        let mut depth = 0;
        for (i, c) in part.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return i;
                    }
                }
                _ => {}
            }
        }
        part.len() - 1
    }

    #[test]
    fn check_lines_should_FollowGrammar_When_ListedOrNotesFull() {
        let mut config = config_with(vec![command_check("my-lint")], &["rust-file-size"]);
        let mut on = check_template();
        on.name = "import-cycles".into();
        config.checks.push(on);
        for e in coverage_entries(&config) {
            let line = e.status.line(&e.name);
            let (name, label) = parse_check_line(&line).unwrap_or_else(|er| panic!("{line}: {er}"));
            assert_eq!((name.as_str(), label), (e.name.as_str(), e.status.label));
        }
        for line in full_note_lines(&config) {
            let body = line.strip_prefix(NOTE_LINE_PREFIX).expect("note: prefix");
            parse_check_line(body).unwrap_or_else(|er| panic!("{line}: {er}"));
        }
        for bad in [
            "x: Mystery",
            "x: Supported (bogus: 1)",
            "x: Supported (not run: single-file mode) (new default in v1)",
            "x: Planned (see #1) (see #2)",
            "x: Supported extra",
        ] {
            assert!(parse_check_line(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn check_list_json_should_UseStatusSlug_When_Serialized() {
        let config = config_with(vec![command_check("my-lint")], &[]);
        let json = coverage_json(&config, None).unwrap();
        let text = json.to_string();
        assert!(text.is_ascii() && !text.contains(NOTE_LINE_PREFIX) && !text.contains('\u{1b}'));
        let slugs = status_slugs();
        let labels: Vec<&str> = Label::ALL.iter().map(|l| l.as_str()).collect();
        for obj in json.as_array().unwrap() {
            let status = obj["status"].as_str().unwrap();
            assert!(
                slugs.contains(&status) && !labels.contains(&status),
                "{status}"
            );
            for key in ["check", "suffixes", "opt_in", "rust_name"] {
                assert!(obj.get(key).is_some(), "{key} in {obj}");
            }
            if status == "not-applicable" {
                assert!(obj["reason"].is_string());
            }
            if status == "planned" {
                assert!(obj["issue"].is_u64(), "{obj}");
            }
        }
        let off = coverage_json(&config, Some("opt-in-off")).unwrap();
        assert!(
            off.as_array()
                .unwrap()
                .iter()
                .all(|o| o["status"] == "opt-in-off" && o["opt_in"] == true)
        );
        assert!(coverage_json(&config, Some("nope")).is_err());
    }

    #[test]
    fn notes_should_BeAsciiFixedLabels_When_RunViaCliAndMcpText() {
        // Both text paths build their note lines with `note_lines`, which emits no ANSI and no
        // non-ASCII, and prefixes every line with `note: `; machine output never contains one.
        let (rec, config) = record(Entry::Batch, &["src/a.rs"], &[("rust-file-size", 1)]);
        let lines = note_lines(&rec, &config, NotesMode::Full);
        assert!(lines.iter().all(|l| {
            (l.starts_with(NOTE_LINE_PREFIX) || l.starts_with(HINT_PREFIX))
                && l.is_ascii()
                && !l.contains('\u{1b}')
        }));
        assert!(lines.iter().all(|l| !l.contains('\n')));
        let json = summarize(&rec, &config).to_json().to_string();
        assert!(!json.contains(NOTE_LINE_PREFIX));
    }

    #[test]
    fn project_rust_file_should_ExcludeVendorTestdataTarget_When_PathChecked() {
        assert!(is_project_rust_file(Path::new("src/lib.rs")));
        for p in [
            "vendor/x/y.rs",
            "a/testdata/z.rs",
            "target/debug/b.rs",
            "src/main.go",
        ] {
            assert!(!is_project_rust_file(Path::new(p)), "{p}");
        }
    }
}
