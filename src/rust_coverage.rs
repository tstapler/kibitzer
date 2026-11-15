//! Rust coverage signal at run time (Story 1.8): the per-check listing shared by MCP
//! `list_checks` and `kibitzer check list`, and (Task 1.8c) the aggregated run summary.
//! Every count and label derives from `rust_parity`, never from empty results.

use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::rust_parity::{
    CheckState, CheckStatus, Label, OPT_IN_POINTER, SECTION_HEADER, checker_rows,
    labels_for_status, status_for, status_slugs,
};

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
    lines.join("\n")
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

#[cfg(test)]
mod tests {
    #![allow(non_snake_case)]

    use super::*;
    use crate::config::{Check, Severity, default_checks};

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
