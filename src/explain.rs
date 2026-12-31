//! `kibitzer explain <check>` and `kibitzer explain rust` (Task 1.9e): the offline docs
//! pointer for users without a checkout. Everything printed derives from the parity tables
//! and the closed label set, so it always matches the installed binary.

use crate::config::{Config, known_check_names, nearest_name};
use crate::rust_parity::{
    Coverage, Detail, Label, STATUS_LABELS, alias_of, coverage_for, find_checker_row,
    optin_snippet, status_for,
};

pub const EXIT_OK: u8 = 0;
pub const EXIT_UNKNOWN: u8 = 1;

/// The topic that prints the overview the Rust summary line points at.
pub const TOPIC_RUST: &str = "rust";

/// Checks that have a `docs/<name>-false-positives.md`; a test keeps it equal to the files.
const FALSE_POSITIVE_DOCS: &[&str] = &[
    "bulk-fetch-linear-scan-rust",
    "comment-quality",
    "duplicate-code-cross-file",
    "duplicate-code",
    "extract-superclass",
    "extract-variable",
    "feature-envy",
    "file-complexity",
    "file-complexity-rust",
    "go-blank-imports",
    "go-encapsulate-collection",
    "go-encapsulate-variable",
    "god-class",
    "go-error-context",
    "go-ignored-error",
    "go-primitive-obsession",
    "java-error-context",
    "java-ignored-error",
    "java-lost-exception-cause",
    "java-swallowed-interrupt",
    "go-type-switch-clustering",
    "introduce-special-case",
    "isp-fat-interface",
    "lcom",
    "lost-error-cause-rust",
    "package-size-rust",
    "markdown-link-integrity",
    "parameter-object",
    "primitive-obsession-rust",
    "pull-up-constructor-body",
    "pull-up-field",
    "pull-up-method",
    "push-down-field",
    "push-down-method",
    "remove-setting-method",
    "rust-error-context",
    "remove-middle-man",
    "rust-ignored-error",
    "sentinel-return",
    "sentinel-return-rust",
    "single-call-site-delegation",
    "split-loop",
    "split-loop-rust",
    "table-driven-test-candidate-rust",
    "test-no-assertion",
    "test-no-assertion-rust",
];

/// Last line of every `explain <check>` output: when to report and when to ignore.
pub const REPORT_VS_IGNORE: &str = "Finding wrong? If the check is wrong in general, use report_false_positive (MCP, or see docs/reporting-false-positives.md); if this one site is acceptable, add a `kibitzer:ignore <check> -- <why>` comment above it.";

/// `REPORT_VS_IGNORE` for whole-repo checks, which a `kibitzer:ignore` comment cannot reach.
const REPORT_VS_DISABLE: &str = "Finding wrong? If the check is wrong in general, use report_false_positive (MCP, or see docs/reporting-false-positives.md). A single site cannot be ignored for whole-repo checks.";

/// The tag-pinned doc URL for a check that has a false-positive doc.
pub(crate) fn false_positive_doc_url(name: &str) -> Option<String> {
    // These Rust opt-ins are documented on the base check's page.
    let name = match name {
        "extract-superclass-rust" => "extract-superclass",
        "isp-fat-interface-rust" => "isp-fat-interface",
        "feature-envy-rust" => "feature-envy",
        "parameter-object-rust" => "parameter-object",
        "pull-up-method-rust" => "pull-up-method",
        "remove-setting-method-rust" => "remove-setting-method",
        "remove-middle-man-rust" => "remove-middle-man",
        "single-call-site-delegation-rust" => "single-call-site-delegation",
        "test-no-assertion-go"
        | "test-no-assertion-typescript"
        | "test-no-assertion-javascript"
        | "test-no-assertion-python"
        | "test-no-assertion-java"
        | "test-no-assertion-kotlin" => "test-no-assertion",
        other => other,
    };
    FALSE_POSITIVE_DOCS.contains(&name).then(|| docs_url(name))
}

fn docs_url(name: &str) -> String {
    format!(
        "https://github.com/tstapler/kibitzer/blob/v{}/docs/{name}-false-positives.md",
        env!("CARGO_PKG_VERSION")
    )
}

fn label_meaning(label: Label) -> &'static str {
    match label {
        Label::Supported => "on by default and fires on Rust",
        Label::SupportedOptInEnabled => "opt-in and enabled in this repo's config",
        Label::OptInOff => "works on Rust; add it to your config to turn it on",
        Label::Disabled => "turned off by `disabled` in this repo's config",
        Label::NotApplicable => "no Rust equivalent; the reason is given",
        Label::Planned => "work is tracked in the linked issue",
        Label::PlannedUnapproved => "planned, but the owner has not approved the work yet",
        Label::Unmapped => "a plugin or `command` check with no Rust parity record",
    }
}

/// Every name `explain` resolves: the registry plus checks named in the effective config.
fn resolvable(config: &Config) -> Vec<String> {
    let mut names = known_check_names();
    names.extend(config.checks.iter().map(|c| c.name.clone()));
    names.sort();
    names.dedup();
    names
}

/// Output lines and exit code for `kibitzer explain <topic>`.
pub fn explain(topic: &str, config: &Config) -> (u8, Vec<String>) {
    if topic == TOPIC_RUST {
        return (EXIT_OK, rust_overview());
    }
    let names = resolvable(config);
    if !names.iter().any(|n| n == topic)
        && let Some(info) = GO_OPT_IN_RULE_INFO.iter().find(|i| i.rule == topic)
    {
        return (EXIT_OK, go_opt_in_rule_page(info));
    }
    if !names.iter().any(|n| n == topic) {
        let hint = nearest_name(topic, &names)
            .map(|n| format!("; did you mean \"{n}\"?"))
            .unwrap_or_default();
        return (
            EXIT_UNKNOWN,
            vec![format!(
                "unknown check \"{topic}\"{hint}. Run `kibitzer check list` to see check names, or `kibitzer explain rust` for the overview."
            )],
        );
    }
    (EXIT_OK, check_page(topic, config))
}

fn check_page(name: &str, config: &Config) -> Vec<String> {
    let state_of = |n: &str| crate::rust_coverage::state_in(config, n);
    let status = status_for(name, &state_of);
    let mut out = vec![
        name.to_string(),
        format!("Rust status: {}", status.render()),
    ];
    out.extend(rust_name_line(name));
    if let Detail::Reason(reason) = &status.detail {
        out.push(format!("Why: {reason}"));
    }
    out.extend(default_lines(name));
    out.extend(go_opt_in_rule_lines(name));
    out.extend(strict_lines(name));
    out.extend(suppress_lines(name));
    out.push(match false_positive_doc_url(name) {
        Some(url) => format!("false-positive doc: {url}"),
        None => "false-positive doc: none yet".to_string(),
    });
    out.push(
        if crate::check_enable::is_model_level(name) && !takes_site_ignore(name) {
            REPORT_VS_DISABLE.to_string()
        } else {
            REPORT_VS_IGNORE.replace("<check>", name)
        },
    );
    out
}

/// One opt-in Go rule's `explain` page content. `strict`/`lenient` are the Wilson 95% upper
/// bounds of the false-positive rate from the independent re-measure (docs/syntax-rules.md,
/// "Go opt-in rules"); the promotion bar is 40%.
struct GoOptInRuleInfo {
    rule: &'static str,
    flags: &'static str,
    strict: u8,
    lenient: u8,
}

const GO_OPT_IN_RULE_INFO: &[GoOptInRuleInfo] = &[
    GoOptInRuleInfo {
        rule: "consolidate-conditional",
        flags: "two or more consecutive `if` statements that each return the same value",
        strict: 96,
        lenient: 91,
    },
    GoOptInRuleInfo {
        rule: "flag-argument",
        flags: "a boolean parameter the body branches on directly",
        strict: 99,
        lenient: 96,
    },
    GoOptInRuleInfo {
        rule: "replace-magic-literal",
        flags: "a literal that appears 3 or more times in one file and could be a named constant",
        strict: 90,
        lenient: 82,
    },
    GoOptInRuleInfo {
        rule: "long-function",
        flags: "a function body over 40 lines",
        strict: 96,
        lenient: 69,
    },
    GoOptInRuleInfo {
        rule: "long-parameter-list",
        flags: "a parameter list naming more than 6 identifiers",
        strict: 86,
        lenient: 67,
    },
    GoOptInRuleInfo {
        rule: "decompose-conditional",
        flags: "a condition with 5 or more logical operators or ternaries",
        strict: 86,
        lenient: 65,
    },
    GoOptInRuleInfo {
        rule: "deep-nesting",
        flags: "a body nested more than 4 levels deep",
        strict: 84,
        lenient: 63,
    },
    GoOptInRuleInfo {
        rule: "extract-variable",
        flags: "an expression whose operator/call nesting reaches 5 levels",
        strict: 87,
        lenient: 63,
    },
];

fn go_opt_in_rule_page(info: &GoOptInRuleInfo) -> Vec<String> {
    let snippet = serde_json::json!({ "options": { "enable_rules": [info.rule] } });
    vec![
        format!("{} (syntax-rules rule, Go: off by default)", info.rule),
        format!("Flags: {}.", info.flags),
        format!(
            "Why off: independent re-measure gave a false-positive upper bound of {}% (strict) / {}% (lenient); the bar to be on by default is 40%.",
            info.strict, info.lenient
        ),
        format!(
            "Enable per repo: set {snippet} on the syntax-rules-go check in .kibitzer/inspect.json (the entry needs a `severity`)."
        ),
        "A `kibitzer:ignore` comment for it reports [unused-ignore] until the rule is enabled.".to_string(),
        "Details and precision exemptions: docs/syntax-rules.md, \"Go opt-in rules\". Other languages are unchanged.".to_string(),
    ]
}

/// The Go syntax-rules rules that are off by default and how to turn them on.
fn go_opt_in_rule_lines(name: &str) -> Vec<String> {
    if name != "syntax-rules-go" {
        return Vec::new();
    }
    let rules = crate::checkers::rules::GO_OPT_IN_RULES;
    let snippet = serde_json::json!({ "options": { "enable_rules": rules } });
    vec![
        format!(
            "Opt-in rules (off by default for Go; other languages are unchanged): {}",
            rules.join(", ")
        ),
        format!(
            "Enable per repo: set {} on this check in .kibitzer/inspect.json (the entry needs a `severity`).",
            snippet
        ),
        "A `kibitzer:ignore <rule>` comment for a rule that is not enabled reports [unused-ignore]; see docs/syntax-rules.md.".to_string(),
    ]
}

/// How to narrow the Go test check to likely defects. The option is read from the config only, so
/// `kibitzer check native` does not honor it.
fn strict_lines(name: &str) -> Vec<String> {
    if name != "test-no-assertion-go" {
        return Vec::new();
    }
    vec![
        "Strict mode: set \"options\": {\"strict_only\": true} on this check in .kibitzer/inspect.json to report only empty stubs and discarded results.".to_string(),
        "strict_only is read by `kibitzer run` and the config only; `kibitzer check native` ignores it.".to_string(),
    ]
}

fn rust_name_line(name: &str) -> Option<String> {
    let row_name = find_checker_row(name).and_then(|(_, r)| r.rust_name);
    match (alias_of(name), row_name) {
        (Some(sibling), _) => Some(format!("Rust name: {sibling}")),
        (None, Some(rn)) if rn != name => Some(format!("Rust name: {rn}")),
        (None, Some(_)) => Some("Rust name: same name (this check covers Rust itself)".into()),
        (None, None) if matches!(coverage_for(name), Coverage::NotApplicable(_)) => {
            Some("Rust name: (no Rust equivalent)".into())
        }
        (None, None) => None,
    }
}

/// Whole-repo checks whose findings a `kibitzer:ignore` comment is documented and tested to
/// dismiss (`tests/god_class_cli.rs`); the other model checks keep the generic advice.
fn takes_site_ignore(name: &str) -> bool {
    matches!(name, "god-class" | "package-size-rust")
}

fn default_lines(name: &str) -> Vec<String> {
    if let Some(entry) = crate::opt_in::entry_for(name) {
        let snippet = serde_json::to_string_pretty(&serde_json::json!({ "checks": [entry] }))
            .unwrap_or_default();
        let narrowed = crate::config::NARROWED_DEFAULTS.contains(&name);
        let mut out = vec![
            if narrowed {
                format!(
                    "Default: on for empty or TODO-only tests only; turn off with `kibitzer check disable {name}`. The full check is opt-in."
                )
            } else {
                "Default: off (opt-in)".to_string()
            },
            format!("Enable: kibitzer check enable {name}"),
            "Or add this to .kibitzer/inspect.json:".to_string(),
        ];
        out.extend(snippet.lines().map(|l| format!("  {l}")));
        return out;
    }
    match coverage_for(name) {
        Coverage::OptIn => {
            let mut out = vec![
                "Default: off (opt-in)".to_string(),
                format!("Enable: kibitzer check enable {name}"),
            ];
            if let Some(snippet) = optin_snippet(name) {
                out.push("Or add this to .kibitzer/inspect.json:".into());
                out.extend(snippet.lines().map(|l| format!("  {l}")));
            }
            out
        }
        Coverage::Supported if name == "god-class" => vec![
            "Default: on for Rust only (the default entry is scoped to **/*.rs)".into(),
            "Go arm: opt-in; `kibitzer check enable god-class` adds an entry scoped to Rust and Go when the repo has .go files".into(),
        ],
        Coverage::Supported => vec!["Default: on".into()],
        Coverage::Unmapped => {
            vec!["Default: not classified for Rust (plugin or `command` check)".into()]
        }
        Coverage::Planned { .. } | Coverage::NotApplicable(_) => {
            vec!["Default: nothing to enable for Rust".into()]
        }
    }
}

fn suppress_lines(name: &str) -> Vec<String> {
    let mut out = vec!["Suppress:".to_string()];
    if name == "package-size-rust" {
        out.push(
            "  one site: add `kibitzer:ignore package-size-rust -- <why>` at the head of the module root file the finding is anchored to".into(),
        );
        out.push(format!(
            "  whole check: kibitzer check disable {name}, or narrow its \"scope\" in .kibitzer/inspect.json"
        ));
    } else if takes_site_ignore(name) {
        out.push(
            "  one site: add `kibitzer:ignore god-class -- <why>` above the flagged type".into(),
        );
        out.push(
            "  whole check: kibitzer check disable god-class (also removes a Go opt-in entry); or add \"!**/*.rs\" to a god-class entry's scope to skip Rust only".into(),
        );
    } else if crate::check_enable::is_model_level(name) {
        out.push("  one site: not available for whole-repo checks yet".into());
        let reach = if crate::check_enable::is_shared_model_check(name) {
            " (turns it off for every language)"
        } else {
            ""
        };
        out.push(format!(
            "  whole check: kibitzer check disable {name}{reach}"
        ));
    } else {
        out.push(format!(
            "  one site: add `kibitzer:ignore {name} -- <why>` above the flagged line"
        ));
        out.push(format!(
            "  whole check: kibitzer check disable {name}, or list it under \"disabled\" in .kibitzer/inspect.json"
        ));
    }
    out
}

fn rust_overview() -> Vec<String> {
    let mut out = vec![
        "kibitzer and Rust".to_string(),
        "Every Rust run prints one `note: Rust:` line saying how much was checked. It counts checks that ran, so `0 Rust findings` means those checks found nothing, not that every possible smell was ruled out.".into(),
        String::new(),
        "Status labels (one per check):".into(),
    ];
    out.extend(
        Label::ALL
            .iter()
            .map(|l| format!("  {}: {}", STATUS_LABELS[*l as usize], label_meaning(*l))),
    );
    out.extend([
        String::new(),
        "What the counts mean:".into(),
        "  checks ran / findings: Rust checks that ran on these files, and how many findings they reported".into(),
        "  not built yet: Planned checks with no Rust version yet".into(),
        "  not applicable: checks with no Rust equivalent (the reason is shown by `kibitzer explain <check>`)".into(),
        "  opt-in checks available but off: built for Rust but not enabled in this repo".into(),
        "  not run here: a Rust check that could not run in this invocation (the reason is shown)".into(),
        String::new(),
        "See every check and its status: kibitzer check list --language rust".into(),
        "Enable an opt-in check: kibitzer check enable <name> (add --dry-run to preview)".into(),
        "Explain one check: kibitzer explain <check>".into(),
        "Suppress: `kibitzer:ignore <check> -- <why>` for one site, `kibitzer check disable <name>` for a whole check. Whole-repo model checks (the Go checks) take a `scope` entry such as \"!**/*.rs\" to skip Rust, but not a kibitzer:ignore comment; see docs/suppressing-checks.md.".into(),
        "Wrong finding? A check that is wrong in general: report_false_positive (docs/reporting-false-positives.md). One site that is fine: kibitzer:ignore.".into(),
    ]);
    out
}

#[cfg(test)]
#[allow(non_snake_case)]
mod tests {
    use super::*;

    fn defaults() -> Config {
        Config {
            checks: crate::config::default_checks(),
            ..Default::default()
        }
    }

    fn text(lines: &[String]) -> String {
        lines.join("\n")
    }

    #[test]
    fn explain_should_Resolve_When_NameIsAnyRegisteredCheck() {
        let config = defaults();
        let names = known_check_names();
        assert!(!names.is_empty());
        for name in &names {
            let (code, lines) = explain(name, &config);
            assert_eq!(code, EXIT_OK, "{name}: {lines:?}");
            let body = text(&lines);
            assert!(
                Label::ALL.iter().any(|l| body.contains(l.as_str())),
                "{name}: no closed label in {body}"
            );
            assert!(
                !body.contains("opt-in check for another language"),
                "{name}"
            );
            assert!(lines.last().unwrap().contains("report_false_positive"));
            assert_eq!(
                lines.last().unwrap().contains("kibitzer:ignore"),
                !crate::check_enable::is_model_level(name) || takes_site_ignore(name),
                "{name}"
            );
        }
    }

    #[test]
    fn explain_should_MentionStrictOnly_When_TestNoAssertionGo() {
        let body = text(&explain("test-no-assertion-go", &defaults()).1);
        assert!(body.contains("strict_only"), "{body}");
        assert!(body.contains("kibitzer check native"), "{body}");
        let other = text(&explain("test-no-assertion-rust", &defaults()).1);
        assert!(!other.contains("strict_only"), "{other}");
    }

    #[test]
    fn explain_should_GiveARulePage_When_TopicIsAGoOptInRule() {
        let rules = crate::checkers::rules::GO_OPT_IN_RULES;
        assert_eq!(GO_OPT_IN_RULE_INFO.len(), rules.len());
        for rule in rules {
            let (code, lines) = explain(rule, &defaults());
            let out = text(&lines);
            assert_eq!(code, EXIT_OK, "{rule}");
            assert!(
                out.contains(&format!("\"enable_rules\":[\"{rule}\"]")),
                "{rule}: {out}"
            );
            assert!(out.contains("40%"), "{rule}");
        }
        assert_eq!(explain("no-such-rule", &defaults()).0, EXIT_UNKNOWN);
    }

    #[test]
    fn explain_should_ListEveryGoOptInRule_When_SyntaxRulesGo() {
        let body = text(&explain("syntax-rules-go", &defaults()).1);
        for rule in crate::checkers::rules::GO_OPT_IN_RULES {
            assert!(body.contains(rule), "{rule} missing: {body}");
        }
        assert!(body.contains("enable_rules"), "{body}");
        let other = text(&explain("syntax-rules-rust", &defaults()).1);
        assert!(!other.contains("enable_rules"), "{other}");
    }

    #[test]
    fn explain_should_DescribeFileHeadIgnore_When_PackageSizeRust() {
        let (code, lines) = explain("package-size-rust", &defaults());
        assert_eq!(code, EXIT_OK);
        let body = text(&lines);
        assert!(
            body.contains("kibitzer:ignore package-size-rust -- <why>"),
            "{body}"
        );
        assert!(!body.contains("not available for whole-repo"), "{body}");
    }

    #[test]
    fn explain_should_BeAscii_When_AnyTopic() {
        let config = defaults();
        let mut topics = known_check_names();
        topics.push(TOPIC_RUST.to_string());
        for topic in topics {
            let (_, lines) = explain(&topic, &config);
            let body = text(&lines);
            assert!(body.is_ascii(), "{topic}: non-ASCII output");
            assert!(!body.contains('\u{1b}'), "{topic}: ANSI escape");
        }
    }

    #[test]
    fn explain_should_LabelUnmapped_When_CheckIsPluginOrCommand() {
        let mut config = defaults();
        let mut extra = config.checks[0].clone();
        extra.name = "my-company-lint".to_string();
        config.checks.push(extra);
        let (code, lines) = explain("my-company-lint", &config);
        assert_eq!(code, EXIT_OK);
        assert!(text(&lines).contains(Label::Unmapped.as_str()), "{lines:?}");
        assert!(text(&lines).contains("false-positive doc: none yet"));
    }

    #[test]
    fn explain_should_SuggestNearest_When_NameIsUnknown() {
        let (code, lines) = explain("duplicate-code-fuzy", &defaults());
        assert_eq!(code, EXIT_UNKNOWN);
        assert!(
            text(&lines).contains("did you mean \"duplicate-code-fuzzy\""),
            "{lines:?}"
        );
        let (code, lines) = explain("zzzzzzzz", &defaults());
        assert_eq!(code, EXIT_UNKNOWN);
        assert!(!text(&lines).contains("did you mean"));
    }

    #[test]
    fn explain_should_PrintEnableCommandAndSnippet_When_CheckIsOptIn() {
        let (_, lines) = explain("duplicate-code-fuzzy", &defaults());
        let body = text(&lines);
        assert!(
            body.contains("kibitzer check enable duplicate-code-fuzzy"),
            "{body}"
        );
        assert!(body.contains("\"checks\""), "{body}");
        assert!(body.contains(Label::OptInOff.as_str()), "{body}");
    }

    #[test]
    fn explain_should_GiveReasonAndNoRustName_When_CheckIsNotApplicable() {
        let (_, lines) = explain("remove-subclass", &defaults());
        let body = text(&lines);
        assert!(body.contains(Label::NotApplicable.as_str()), "{body}");
        assert!(body.contains("(no Rust equivalent)"), "{body}");
        assert!(body.contains("Why: "), "{body}");
    }

    #[test]
    fn explain_should_NotPromiseRustScopeRoute_When_CheckIsModelLevel() {
        let (_, lines) = explain("parameter-object", &defaults());
        let body = text(&lines);
        assert!(
            body.contains("not available for whole-repo checks yet"),
            "{body}"
        );
        assert!(!body.contains("!**/*.rs"), "{body}");
    }

    #[test]
    fn explain_should_PinDocsUrlToVersionTag_When_FalsePositiveDocExists() {
        let (_, lines) = explain("parameter-object", &defaults());
        let want = format!(
            "https://github.com/tstapler/kibitzer/blob/v{}/docs/parameter-object-false-positives.md",
            env!("CARGO_PKG_VERSION")
        );
        assert!(text(&lines).contains(&want), "{lines:?}");
        assert!(!text(&lines).contains("blob/master"));
    }

    #[test]
    fn explain_rust_should_ListEveryLabelAndTheCommands_When_TopicIsRust() {
        let (code, lines) = explain(TOPIC_RUST, &defaults());
        assert_eq!(code, EXIT_OK);
        let body = text(&lines);
        for label in Label::ALL {
            assert!(body.contains(label.as_str()), "missing {}", label.as_str());
        }
        for cmd in [
            "kibitzer check list --language rust",
            "kibitzer check enable <name>",
            "kibitzer:ignore",
            "report_false_positive",
        ] {
            assert!(body.contains(cmd), "missing {cmd}");
        }
    }

    #[test]
    fn false_positive_docs_should_EqualFilesOnDisk_When_ListIsCompared() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
        let mut on_disk: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                e.file_name()
                    .to_str()?
                    .strip_suffix("-false-positives.md")
                    .map(String::from)
            })
            .filter(|n| n != "reporting")
            .collect();
        on_disk.sort();
        let mut listed: Vec<String> = FALSE_POSITIVE_DOCS.iter().map(|s| s.to_string()).collect();
        listed.sort();
        assert_eq!(listed, on_disk);
    }

    #[test]
    fn explain_should_FitTheAdvice_When_CheckIsARustModelCheck() {
        let page = explain("extract-superclass-rust", &Config::default())
            .1
            .join("\n");
        assert!(
            page.contains("docs/extract-superclass-false-positives.md"),
            "{page}"
        );
        assert!(
            !page.contains("every language") && !page.contains("kibitzer:ignore"),
            "{page}"
        );
        let shared = explain("lcom", &Config::default()).1.join("\n");
        assert!(
            shared.contains("every language") && !shared.contains("kibitzer:ignore"),
            "{shared}"
        );
        let god = explain("god-class", &Config::default()).1.join("\n");
        assert!(
            god.contains("kibitzer:ignore god-class") && !god.contains("cannot be ignored"),
            "{god}"
        );
        assert!(
            god.contains("Rust only") && god.contains("check enable god-class"),
            "{god}"
        );
    }
}
