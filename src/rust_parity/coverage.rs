//! Runtime coverage signal (Story 1.8): maps a check name to one label of the closed set by
//! joining the parity tables with config and run state. Every user-facing string here is a
//! constant so Task 1.9f can revise the wording in one place.

use super::{Reach, RustParity, STATUS_LABELS, Table, find_checker_row, status_label};

/// Detail forms (policy item 10): exactly one may follow the label.
pub const DETAIL_REASON_OPEN: &str = "(reason: ";
pub const DETAIL_SEE_OPEN: &str = "(see ";
pub const DETAIL_ALIAS_OPEN: &str = "(alias of ";
pub const DETAIL_ALIAS_UNAFFECTED_TAIL: &str = ", sibling unaffected)";

/// Suffix forms (policy item 10), always printed in this order.
pub const SUFFIX_NEW_DEFAULT_OPEN: &str = "(new default in ";
pub const SUFFIX_NOT_RUN_OPEN: &str = "(not run: ";
pub const SUFFIX_ENABLE_OPEN: &str = "(enable: ";

/// Header and footer of the Rust coverage section appended to `list_checks`/`check list`.
pub const SECTION_HEADER: &str = "rust coverage:";
pub const OPT_IN_POINTER: &str =
    "see docs/rust-parity.md#opt-in for the opt-in checks (off by default)";

/// Closing line of the listing when it shows a planned row; definitions follow the status
/// legend in `docs/rust-parity.md`.
pub const PLANNED_LEGEND: &str = "Planned: work is tracked in the linked issue; Planned-unapproved: planned, but the owner has not approved the work yet";

/// The enable command for an opt-in check; the argument is the Rust-served check name.
pub const ENABLE_COMMAND_PREFIX: &str = "kibitzer check enable ";

/// Longest per-check line, in characters (a longer reason is cut with `...`).
pub const MAX_LINE_CHARS: usize = 160;
pub const LINE_TRUNCATION_MARK: &str = "...";

/// The closed label set as a type; `as_str` yields the exact [`STATUS_LABELS`] entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Label {
    Supported,
    SupportedOptInEnabled,
    OptInOff,
    Disabled,
    NotApplicable,
    Planned,
    PlannedUnapproved,
    Unmapped,
}

impl Label {
    pub const ALL: [Label; 8] = [
        Label::Supported,
        Label::SupportedOptInEnabled,
        Label::OptInOff,
        Label::Disabled,
        Label::NotApplicable,
        Label::Planned,
        Label::PlannedUnapproved,
        Label::Unmapped,
    ];

    pub fn as_str(self) -> &'static str {
        STATUS_LABELS[self as usize]
    }

    /// Keyword slug used by the `status` filter and the JSON `status` field.
    pub fn slug(self) -> &'static str {
        match self {
            Label::Supported => "supported",
            Label::SupportedOptInEnabled => "opt-in-enabled",
            Label::OptInOff => "opt-in-off",
            Label::Disabled => "disabled",
            Label::NotApplicable => "not-applicable",
            Label::Planned => "planned",
            Label::PlannedUnapproved => "planned-unapproved",
            Label::Unmapped => "unmapped",
        }
    }

    /// Whether the check is built for Rust and so counts in N when it runs.
    pub fn is_supported(self) -> bool {
        matches!(self, Label::Supported | Label::SupportedOptInEnabled)
    }
}

/// Slug group accepted by the `status` filter: enabled and off-by-default opt-in checks.
pub const STATUS_GROUP_OPT_IN: &str = "opt-in";

/// Labels a `status` filter value selects; `None` for an unknown value.
pub fn labels_for_status(filter: &str) -> Option<Vec<Label>> {
    if filter == STATUS_GROUP_OPT_IN {
        return Some(vec![Label::SupportedOptInEnabled, Label::OptInOff]);
    }
    Label::ALL
        .iter()
        .find(|l| l.slug() == filter)
        .map(|l| vec![*l])
}

pub fn status_slugs() -> Vec<&'static str> {
    Label::ALL
        .iter()
        .map(|l| l.slug())
        .chain(std::iter::once(STATUS_GROUP_OPT_IN))
        .collect()
}

/// Why a Supported check did not run in an invocation (closed set, policy item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum NotRunReason {
    SingleFileMode,
    ScopeExcluded,
    NoChangedLines,
    ModelBuildFailed,
    TimeCap,
}

impl NotRunReason {
    pub fn as_str(self) -> &'static str {
        match self {
            NotRunReason::SingleFileMode => "single-file mode",
            NotRunReason::ScopeExcluded => "scope-excluded",
            NotRunReason::NoChangedLines => "no changed lines",
            NotRunReason::ModelBuildFailed => "model build failed",
            NotRunReason::TimeCap => "time cap",
        }
    }
}

/// What the parity tables say about a check, before config or run state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coverage {
    Supported,
    OptIn,
    NotApplicable(&'static str),
    Planned { issue: &'static str, approved: bool },
    Unmapped,
}

/// The runtime answer for `name`: any name with no checker row (plugin, user `command`
/// check, a new check before its row lands) is `Unmapped`.
pub fn coverage_for(name: &str) -> Coverage {
    let Some((table, row)) = find_checker_row(name) else {
        // T0.3h-exempt names have no row by design; they are not Rust checks, not unmapped ones.
        return if crate::language_parity::exempts_rust_row(name) {
            Coverage::NotApplicable("Applies to a non-Rust language only.")
        } else {
            Coverage::Unmapped
        };
    };
    match row.parity {
        RustParity::NotApplicable(reason) => Coverage::NotApplicable(reason),
        RustParity::Planned {
            issue,
            needs_approval,
        } => Coverage::Planned {
            issue,
            approved: !needs_approval,
        },
        RustParity::Supported { .. } if status_label(table, &row.parity) == STATUS_LABELS[2] => {
            Coverage::OptIn
        }
        RustParity::Supported { .. } => Coverage::Supported,
    }
}

/// The Rust sibling serving a Go/Java-named check, when `name` is an alias row (glossary:
/// `Sibling(x)`/`OptIn(x)` with `x` not the row's own name).
pub fn alias_of(name: &str) -> Option<&'static str> {
    let (_, row) = find_checker_row(name)?;
    match row.parity {
        RustParity::Supported {
            via: Reach::Sibling(x) | Reach::OptIn(x),
        } if x != row.name => Some(x),
        _ => None,
    }
}

/// Config and run state that changes a check's label.
#[derive(Debug, Clone, Copy, Default)]
pub struct CheckState {
    /// The check is in the effective config (an opt-in check is enabled iff true).
    pub in_config: bool,
    /// The user listed the check in `disabled`.
    pub disabled: bool,
    /// Set only for a Supported check that did not run in this invocation.
    pub not_run: Option<NotRunReason>,
    /// Release that promoted the check to a default (Task 1.9d); `None` until then.
    pub promoted_in: Option<&'static str>,
}

/// Exactly one label of the closed set, by the precedence of policy item 12.
pub fn label_for(name: &str, state: &CheckState) -> Label {
    match coverage_for(name) {
        Coverage::Unmapped => Label::Unmapped,
        Coverage::NotApplicable(_) => Label::NotApplicable,
        Coverage::Planned { approved, .. } => {
            if approved {
                Label::Planned
            } else {
                Label::PlannedUnapproved
            }
        }
        _ if state.disabled => Label::Disabled,
        Coverage::OptIn if state.in_config => Label::SupportedOptInEnabled,
        Coverage::OptIn => Label::OptInOff,
        Coverage::Supported => Label::Supported,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Detail {
    None,
    Reason(&'static str),
    Issue(&'static str),
    Alias(&'static str),
    AliasSiblingUnaffected(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Suffix {
    NewDefault(String),
    NotRun(NotRunReason),
    Enable(String),
}

/// A check's label plus the detail and suffix fields of the line grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckStatus {
    pub label: Label,
    pub detail: Detail,
    pub suffixes: Vec<Suffix>,
    /// The Rust-served name when it differs from the checked name (for JSON `alias_of`).
    pub alias_of: Option<&'static str>,
}

impl CheckStatus {
    /// `<label>[ <detail>][ <suffix>...]`, the part of a line after `<name>: `.
    pub fn render(&self) -> String {
        let mut out = self.label.as_str().to_string();
        match &self.detail {
            Detail::None => {}
            Detail::Reason(r) => out.push_str(&format!(" {DETAIL_REASON_OPEN}{r})")),
            Detail::Issue(i) => out.push_str(&format!(" {DETAIL_SEE_OPEN}{i})")),
            Detail::Alias(x) => out.push_str(&format!(" {DETAIL_ALIAS_OPEN}{x})")),
            Detail::AliasSiblingUnaffected(x) => out.push_str(&format!(
                " {DETAIL_ALIAS_OPEN}{x}{DETAIL_ALIAS_UNAFFECTED_TAIL}"
            )),
        }
        for s in &self.suffixes {
            match s {
                Suffix::NewDefault(v) => out.push_str(&format!(" {SUFFIX_NEW_DEFAULT_OPEN}{v})")),
                Suffix::NotRun(r) => {
                    out.push_str(&format!(" {SUFFIX_NOT_RUN_OPEN}{})", r.as_str()))
                }
                Suffix::Enable(cmd) => out.push_str(&format!(" {SUFFIX_ENABLE_OPEN}{cmd})")),
            }
        }
        out
    }

    /// One grammar line, cut to [`MAX_LINE_CHARS`] with `...` when longer.
    pub fn line(&self, name: &str) -> String {
        let full = format!("{name}: {}", self.render());
        if full.chars().count() <= MAX_LINE_CHARS {
            return full;
        }
        let keep = MAX_LINE_CHARS - LINE_TRUNCATION_MARK.len();
        let cut: String = full.chars().take(keep).collect();
        format!("{cut}{LINE_TRUNCATION_MARK}")
    }
}

/// Label, detail and suffixes for `name`. `state_of` supplies the state of any check by
/// name, so an alias row can show its sibling's label (policy item 11).
pub fn status_for(name: &str, state_of: &dyn Fn(&str) -> CheckState) -> CheckStatus {
    let state = state_of(name);
    match alias_of(name) {
        Some(sibling) => alias_status(sibling, &state, state_of),
        None => own_status(name, &state),
    }
}

pub(super) fn alias_status(
    sibling: &'static str,
    state: &CheckState,
    state_of: &dyn Fn(&str) -> CheckState,
) -> CheckStatus {
    if state.disabled {
        return CheckStatus {
            label: Label::Disabled,
            detail: Detail::AliasSiblingUnaffected(sibling),
            suffixes: Vec::new(),
            alias_of: Some(sibling),
        };
    }
    let inner = status_for(sibling, state_of);
    CheckStatus {
        label: inner.label,
        detail: Detail::Alias(sibling),
        suffixes: inner
            .suffixes
            .into_iter()
            .filter(|s| !matches!(s, Suffix::Enable(_)))
            .collect(),
        alias_of: Some(sibling),
    }
}

fn own_status(name: &str, state: &CheckState) -> CheckStatus {
    let label = label_for(name, state);
    let detail = match coverage_for(name) {
        Coverage::NotApplicable(reason) => Detail::Reason(reason),
        Coverage::Planned { issue, .. } => Detail::Issue(issue),
        _ => Detail::None,
    };
    let mut suffixes = Vec::new();
    if label.is_supported() {
        if let Some(tag) = state.promoted_in {
            suffixes.push(Suffix::NewDefault(tag.to_string()));
        }
        if let Some(reason) = state.not_run {
            suffixes.push(Suffix::NotRun(reason));
        }
    }
    if label == Label::OptInOff {
        suffixes.push(Suffix::Enable(format!("{ENABLE_COMMAND_PREFIX}{name}")));
    }
    CheckStatus {
        label,
        detail,
        suffixes,
        alias_of: None,
    }
}

/// Rows of the checker tables (features excluded), alias rows included.
pub fn checker_rows() -> impl Iterator<Item = (Table, &'static super::ParityRow)> {
    super::all_rows().filter(|(t, _)| *t != Table::Feature)
}

// ---- run summary wording (Story 1.8, policy items 1-2) --------------------------------
// Pin tests in `wording_pins.rs` fix the literal text, so a wording change edits the constant
// and its pin together.

pub const NOTE_LINE_PREFIX: &str = "note: ";
pub const NOTE_PREFIX: &str = "note: Rust: ";
pub const NOTE_GROUP_SEP: &str = "; ";
pub const NOTE_CHECKS_RAN: &str = "checks ran on";
pub const NOTE_FILE: &str = "file";
pub const NOTE_FILES: &str = "files";
/// Names listed after the check count; the rest collapse to `+N more`.
pub const NOTE_NAMES_CAP: usize = 2;
pub const NOTE_NAMES_MORE: &str = "more";
/// Checks named first are those that produced findings; the rest are counted, not named.
pub const NOTE_MORE_WITH_FINDINGS: &str = "with findings";
pub const NOTE_MORE_QUIET: &str = "ran with no findings";
pub const NOTE_THIS_EDIT: &str = "this edit";
pub const NOTE_FINDINGS: &str = "findings";
pub const NOTE_ZERO_FINDINGS: &str = "0 Rust findings";
pub const NOTE_NO_CHECKS_RAN: &str = "no checks ran";
pub const NOTE_NO_PARITY_RECORD: &str = "none of the checks that ran have a Rust parity record";
pub const NOTE_NO_REASON: &str = "no check applied to these files";
pub const NOTE_MODEL_BUILD_FAILED_OPEN: &str = "note: Rust model build failed (";
pub const NOTE_MODEL_BUILD_FAILED_TAIL: &str = "); model-level checks not run";
pub const NOTE_DETAILS: &str = "all Rust checks: kibitzer check list --language rust";
/// Absolute URLs (repo-relative paths are unusable for Homebrew installs); the path after
/// [`DOCS_URL_BASE`] must exist in the repo.
pub const DOCS_URL_BASE: &str = "https://github.com/tstapler/kibitzer/blob/master/";
pub const NOTE_WRONG_FINDING_URL: &str =
    "https://github.com/tstapler/kibitzer/blob/master/docs/reporting-false-positives.md";
/// Second-line guidance, printed only when relevant. It carries the `kibitzer:ignore` route
/// itself because the `[kibitzer] to dismiss...` footer is not printed on every path that
/// prints the note (it needs an ignorable finding, and MCP/hook notes can arrive without it).
pub const HINT_PREFIX: &str = "hint: ";
pub const HINT_FALSE_POSITIVE: &str = "finding wrong? one-off or accepted: add kibitzer:ignore <rule> -- <why> above the line; a check that is wrong in general: report it (";
pub const HINT_FALSE_POSITIVE_CLOSE: &str = ")";
pub const HINT_NEEDS: &str = " needs ";
pub const HINT_IN: &str = " in ";
/// Where an idle opt-in check's reason points for how to enable it properly.
pub const OPT_IN_DOC_URL: &str =
    "https://github.com/tstapler/kibitzer/blob/master/docs/rust-parity.md#opt-in";
/// File that holds the `architecture` keys an idle opt-in check reads.
pub const OPT_IN_CONFIG_FILE: &str = ".kibitzer/inspect.json";
/// Longest summary line, in characters; a longer line drops detail in the order given by
/// `DETAIL_LEVELS` in `src/rust_coverage.rs`, starting with enabled opt-in names.
pub const MAX_NOTE_CHARS: usize = 320;

pub const GROUP_PLANNED: &str = "not built yet";
pub const GROUP_NOT_APPLICABLE: &str = "not applicable";
/// `<K> opt-in check(s) available but off (enable: ...)`: "off" is spelled out so the count
/// cannot be misread as a finding count. No class list: readers took it as a partial list of
/// check names and read `duplicate-code` (on by default) as off.
pub const GROUP_OPT_IN_OFF_NOUN: &str = "opt-in check";
pub const GROUP_OPT_IN_OFF_TAIL: &str = "available but off";
pub const NOTE_ENABLE_HINT: &str = "(enable: kibitzer check enable <name>)";
/// Per-check outcomes inside the enabled opt-in group.
pub const OUTCOME_RAN: &str = "ran";
pub const OUTCOME_DID_NOT_RUN_OPEN: &str = "did not run: ";
/// Enabled opt-in checks that ran with nothing to check (config empty); the hint line names
/// the config key.
pub const GROUP_ENABLED_IDLE: &str = "enabled but idle";
pub const GROUP_DISABLED: &str = "disabled";
pub const GROUP_NOT_RUN: &str = "not run here";
pub const GROUP_UNMAPPED: &str = "unclassified";
pub const GROUP_SKIPPED: &str = "skipped files";
pub const GROUP_ENABLED_OPT_IN: &str = "enabled opt-in";
pub const GROUP_NEW_DEFAULT_OPEN: &str = "new default in ";

/// Checks promoted to a Rust default, as `(check, release tag)`; Task 1.9d fills it.
pub const PROMOTED_IN: &[(&str, &str)] = &[
    ("bulk-fetch-linear-scan-rust", "v0.1.35"),
    ("feature-envy-rust", "v0.1.34"),
    ("go-encapsulate-variable", "v0.1.34"),
    ("god-class", "v0.1.35"),
    ("isp-fat-interface-rust", "v0.1.34"),
    ("remove-middle-man-rust", "v0.1.34"),
    ("remove-setting-method-rust", "v0.1.34"),
    ("sentinel-return-rust", "v0.1.35"),
    ("single-call-site-delegation-rust", "v0.1.34"),
];

/// The release tag of `name`'s promotion while the running crate is on that tag's minor line.
pub fn promoted_in(name: &str) -> Option<&'static str> {
    promoted_tag(PROMOTED_IN, env!("CARGO_PKG_VERSION"), name)
}

/// Stateless: no per-user storage, so the marker shows for the whole `major.minor` line.
pub(super) fn promoted_tag(
    table: &[(&'static str, &'static str)],
    running: &str,
    name: &str,
) -> Option<&'static str> {
    table
        .iter()
        .find(|(n, tag)| *n == name && same_minor_line(tag, running))
        .map(|(_, tag)| *tag)
}

fn same_minor_line(tag: &str, running: &str) -> bool {
    let minor = |v: &str| {
        let mut parts = v.trim_start_matches('v').split('.');
        Some((parts.next()?.to_string(), parts.next()?.to_string()))
    };
    matches!((minor(tag), minor(running)), (Some(a), Some(b)) if a == b)
}

/// Whole-repo-style checks that cannot run from a single-file entry point even though they
/// are registered per file (they need the repo index).
pub const SINGLE_FILE_UNSUPPORTED: &[&str] = &["duplicate-code-cross-file"];

/// Why a `.rs` file was not analysed (policy counting definitions, `S`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SkipReason {
    SizeCap,
    DepthCap,
    TimeCap,
    ParseError,
    MacroOnly,
}

impl SkipReason {
    pub fn as_str(self) -> &'static str {
        match self {
            SkipReason::SizeCap => "size cap",
            SkipReason::DepthCap => "depth cap",
            SkipReason::TimeCap => "time cap",
            SkipReason::ParseError => "parse error",
            SkipReason::MacroOnly => "macro-only",
        }
    }

    /// Keyword used as the JSON `skipped` key.
    pub fn slug(self) -> &'static str {
        match self {
            SkipReason::SizeCap => "size-cap",
            SkipReason::DepthCap => "depth-cap",
            SkipReason::TimeCap => "time-cap",
            SkipReason::ParseError => "parse-error",
            SkipReason::MacroOnly => "macro-only",
        }
    }
}

/// The `.kibitzer/inspect.json` change that enables the opt-in check `name`, as the doc shows
/// it; `None` when `name` is not an opt-in row. Generated, so the doc cannot drift (Task 1.8d).
pub fn optin_snippet(name: &str) -> Option<String> {
    if coverage_for(name) != Coverage::OptIn || alias_of(name).is_some() {
        return None;
    }
    let entry = if crate::checker::lookup(name).is_some() {
        serde_json::json!({
            "name": name,
            "checker": name,
            "severity": "advisory",
            "scope": ["**/*.rs"],
        })
    } else {
        serde_json::json!({
            "name": name,
            "architecture_checker": name,
            "severity": "advisory",
        })
    };
    serde_json::to_string_pretty(&serde_json::json!({ "checks": [entry] })).ok()
}

/// Names of every opt-in row, in table order.
pub fn optin_rows() -> Vec<&'static str> {
    checker_rows()
        .map(|(_, r)| r.name)
        .filter(|n| optin_snippet(n).is_some())
        .collect()
}
