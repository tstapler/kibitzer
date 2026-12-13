//! Hook-mode package size check: the batch-only `go-package-size` (an architecture checker)
//! cannot run on `PostToolUse`, so this per-file `Checker` sums the saved file's package
//! directory instead. Test files are skipped as the trigger, since the sum already ignores them.

use std::path::Path;

use anyhow::Result;

use crate::architecture_checks::MAX_PACKAGE_LINES;
use crate::checker::{CheckContext, Checker, Finding, Language, NativeSource, read_native_source};
use crate::checkers::file_size::is_generated;

const DEFAULT_MAX_LINES: usize = MAX_PACKAGE_LINES;
const DEFAULT_MAX_FILES: usize = 20;

pub struct GoPackageSizeHookChecker {
    max_lines: usize,
    max_files: usize,
}

impl Default for GoPackageSizeHookChecker {
    fn default() -> Self {
        Self {
            max_lines: DEFAULT_MAX_LINES,
            max_files: DEFAULT_MAX_FILES,
        }
    }
}

/// How many leading bytes of a too-large file are searched for a generated-code header.
const HEADER_PROBE_BYTES: u64 = 16 * 1024;

/// Whether a regular file too large to read whole carries a generated-code header.
fn large_file_is_generated(path: &Path) -> bool {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    // The path may have become a FIFO since it was classified: never block on open.
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
    else {
        return false;
    };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return false;
    }
    let mut head = Vec::new();
    let read = file.take(HEADER_PROBE_BYTES).read_to_end(&mut head);
    read.is_ok() && is_generated(&String::from_utf8_lossy(&head))
}

/// Non-test, non-generated `.go` files directly in `dir`, as `(file count, line count)`.
fn package_totals(dir: &Path) -> (usize, usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut files = 0;
    let mut lines = 0;
    for path in entries.flatten().map(|e| e.path()) {
        let is_source = path.extension().is_some_and(|e| e == "go")
            && !path.to_string_lossy().ends_with("_test.go");
        if !is_source {
            continue;
        }
        // Guarded read: FIFOs and devices are skipped, and an oversized hand-written file counts
        // toward the file total but not the line total rather than being read whole.
        match read_native_source(&path) {
            Ok(NativeSource::Text(source)) => {
                if is_generated(&source) {
                    continue;
                }
                files += 1;
                lines += source.lines().count();
            }
            Ok(NativeSource::TooLarge) => {
                if !large_file_is_generated(&path) {
                    files += 1;
                }
            }
            Err(_) => {}
        }
    }
    (files, lines)
}

impl Checker for GoPackageSizeHookChecker {
    fn name(&self) -> &str {
        "go-package-size-hook"
    }

    fn description(&self) -> &str {
        "flags a Go package whose directory grows past a line or file-count threshold (hook mode)"
    }

    fn language(&self) -> Option<Language> {
        None
    }

    fn file_globs(&self) -> &[&str] {
        &["**/*.go"]
    }

    /// The finding is about the package, anchored at line 1 only by convention.
    fn reports_whole_file_findings(&self) -> bool {
        true
    }

    fn check(&self, file: &Path, _ctx: &CheckContext) -> Result<Vec<Finding>> {
        if file.to_string_lossy().ends_with("_test.go") {
            return Ok(Vec::new());
        }
        let dir = match file.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        let (files, lines) = package_totals(dir);
        if lines <= self.max_lines && files <= self.max_files {
            return Ok(Vec::new());
        }
        Ok(vec![Finding {
            line: 1,
            message: format!(
                "[go-package-size-hook] package in {} has {lines} lines across {files} files \
                 (thresholds: lines={}, files={}) — consider splitting it (see `kibitzer architecture split-sim --help`)",
                dir.display(),
                self.max_lines,
                self.max_files
            ),
        }])
    }

    /// `options`: `{"lines": N, "files": M}`; absent keys keep the defaults, unknown keys are
    /// ignored, and a non-integer value is a config error.
    fn configure(&self, options: &serde_json::Value) -> Result<Option<Box<dyn Checker>>> {
        let read = |key: &str, default: usize| -> Result<usize> {
            match options.get(key) {
                None | Some(serde_json::Value::Null) => Ok(default),
                Some(v) => v
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or_else(|| {
                        anyhow::anyhow!(
                            "go-package-size-hook option `{key}` must be a non-negative integer"
                        )
                    }),
            }
        };
        Ok(Some(Box::new(Self {
            max_lines: read("lines", DEFAULT_MAX_LINES)?,
            max_files: read("files", DEFAULT_MAX_FILES)?,
        })))
    }
}

inventory::submit! {
    crate::checker::CheckerFactory(|| vec![Box::new(GoPackageSizeHookChecker::default()) as Box<dyn Checker>])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg_dir(tag: &str, files: &[(&str, usize)]) -> crate::test_dir::TestDir {
        let dir = crate::test_support::unique_temp_dir(tag);
        for (name, lines) in files {
            std::fs::write(dir.join(name), "package p\n".repeat(*lines)).unwrap();
        }
        dir
    }

    fn run(checker: &dyn Checker, file: &Path) -> Vec<Finding> {
        checker
            .check(
                file,
                &CheckContext {
                    source: "",
                    tree: None,
                },
            )
            .unwrap()
    }

    #[test]
    fn flags_a_package_over_the_line_threshold() {
        let dir = pkg_dir("gpsh-over", &[("a.go", 1500), ("b.go", 600)]);
        let findings = run(&GoPackageSizeHookChecker::default(), &dir.join("a.go"));
        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("2100 lines across 2 files"));
    }

    #[test]
    fn ignores_a_package_under_both_thresholds() {
        let dir = pkg_dir("gpsh-under", &[("a.go", 1000), ("b.go", 500)]);
        assert!(run(&GoPackageSizeHookChecker::default(), &dir.join("a.go")).is_empty());
    }

    #[test]
    fn exactly_the_line_threshold_is_not_flagged() {
        let dir = pkg_dir("gpsh-line-edge", &[("a.go", 1500), ("b.go", 500)]);
        assert!(run(&GoPackageSizeHookChecker::default(), &dir.join("a.go")).is_empty());
    }

    #[test]
    fn exactly_the_file_threshold_is_not_flagged() {
        let names: Vec<String> = (0..20).map(|i| format!("f{i}.go")).collect();
        let files: Vec<(&str, usize)> = names.iter().map(|n| (n.as_str(), 1)).collect();
        let dir = pkg_dir("gpsh-file-edge", &files);
        assert!(run(&GoPackageSizeHookChecker::default(), &dir.join("f0.go")).is_empty());
    }

    #[test]
    fn flags_a_package_over_the_file_threshold() {
        let names: Vec<String> = (0..21).map(|i| format!("f{i}.go")).collect();
        let files: Vec<(&str, usize)> = names.iter().map(|n| (n.as_str(), 1)).collect();
        let dir = pkg_dir("gpsh-files", &files);
        assert_eq!(
            run(&GoPackageSizeHookChecker::default(), &dir.join("f0.go")).len(),
            1
        );
    }

    #[test]
    fn test_files_neither_trigger_nor_count() {
        let dir = pkg_dir("gpsh-tests", &[("a.go", 2100), ("a_test.go", 1500)]);
        let checker = GoPackageSizeHookChecker::default();
        assert!(run(&checker, &dir.join("a_test.go")).is_empty());
        let findings = run(&checker, &dir.join("a.go"));
        assert_eq!(findings.len(), 1);
        assert!(findings[0].message.contains("2100 lines across 1 files"));
    }

    #[test]
    fn generated_files_do_not_count() {
        let dir = pkg_dir("gpsh-gen", &[("a.go", 1500)]);
        let generated = format!(
            "// Code generated by x. DO NOT EDIT.\n{}",
            "package p\n".repeat(900)
        );
        std::fs::write(dir.join("gen.go"), generated).unwrap();
        assert!(run(&GoPackageSizeHookChecker::default(), &dir.join("a.go")).is_empty());
    }

    #[test]
    fn options_override_thresholds_and_unknown_keys_are_ignored() {
        let dir = pkg_dir("gpsh-cfg", &[("a.go", 1500), ("b.go", 600)]);
        let raised = GoPackageSizeHookChecker::default()
            .configure(&serde_json::json!({"lines": 3000, "bogus": true}))
            .unwrap()
            .unwrap();
        assert!(run(raised.as_ref(), &dir.join("a.go")).is_empty());
        let lowered = GoPackageSizeHookChecker::default()
            .configure(&serde_json::json!({"files": 1}))
            .unwrap()
            .unwrap();
        assert_eq!(run(lowered.as_ref(), &dir.join("a.go")).len(), 1);
    }

    #[test]
    fn non_integer_option_is_a_config_error() {
        let c = GoPackageSizeHookChecker::default();
        assert!(c.configure(&serde_json::json!({"lines": "3000"})).is_err());
        assert!(c.configure(&serde_json::json!({"files": -1})).is_err());
        assert!(c.configure(&serde_json::json!({"files": null})).is_ok());
    }

    #[test]
    fn oversized_file_counts_toward_files_but_not_lines() {
        let dir = pkg_dir("gpsh-toolarge", &[("a.go", 10)]);
        let big = std::fs::File::create(dir.join("big.go")).unwrap();
        big.set_len(crate::checker::MAX_NATIVE_CHECK_BYTES + 1)
            .unwrap();
        assert_eq!(package_totals(&dir), (2, 10));
    }

    #[test]
    fn oversized_generated_file_does_not_count() {
        let dir = pkg_dir("gpsh-gen-toolarge", &[("a.go", 10)]);
        let mut generated = "// Code generated by tool. DO NOT EDIT.\npackage p\n".to_string();
        generated.push_str(&"//\n".repeat(crate::checker::MAX_NATIVE_CHECK_BYTES as usize / 3 + 1));
        std::fs::write(dir.join("gen.go"), generated).unwrap();
        assert_eq!(package_totals(&dir), (1, 10));
    }

    #[test]
    fn generated_header_probe_stops_at_its_byte_cap() {
        let dir = pkg_dir("gpsh-probe-cap", &[]);
        let marker = "// Code generated by tool. DO NOT EDIT.\n";
        let padded = |pad: usize| format!("//{}\n{marker}", "x".repeat(pad));
        std::fs::write(dir.join("near.go"), padded(100)).unwrap();
        std::fs::write(dir.join("far.go"), padded(HEADER_PROBE_BYTES as usize)).unwrap();
        assert!(large_file_is_generated(&dir.join("near.go")));
        assert!(!large_file_is_generated(&dir.join("far.go")));
    }

    #[test]
    fn generated_header_probe_does_not_block_on_a_fifo() {
        let dir = pkg_dir("gpsh-probe-fifo", &[]);
        let fifo = dir.join("pipe.go");
        let status = std::process::Command::new("mkfifo").arg(&fifo).status();
        assert!(status.unwrap().success());
        assert!(!large_file_is_generated(&fifo));
    }

    /// The overlay example in docs/go-package-focus.md must load through the real config loader.
    #[test]
    fn documented_config_example_loads_and_applies_its_thresholds() {
        let doc = include_str!("../../docs/go-package-focus.md");
        let marker = doc
            .find("\"name\": \"go-package-size-hook\"")
            .expect("doc example");
        let start = doc[..marker].rfind("```json").expect("json fence") + "```json".len();
        let end = start + doc[start..].find("```").expect("closing fence");
        let dir = crate::test_support::unique_temp_dir("gpsh-doc-example");
        std::fs::create_dir_all(dir.join(".kibitzer")).unwrap();
        std::fs::write(dir.join(".kibitzer/inspect.json"), &doc[start..end]).unwrap();
        let (config, _) = crate::config::find_config(&dir)
            .unwrap()
            .expect("config found");
        let check = config
            .checks
            .iter()
            .find(|c| c.name == "go-package-size-hook")
            .expect("hook entry");
        let checker = GoPackageSizeHookChecker::default()
            .configure(check.options.as_ref().unwrap())
            .unwrap()
            .unwrap();
        // Over the default line limit, under the documented one.
        let pkg = pkg_dir("gpsh-doc-limits", &[("a.go", 2500)]);
        assert!(run(checker.as_ref(), &pkg.join("a.go")).is_empty());
        std::fs::write(pkg.join("b.go"), "package p\n".repeat(501)).unwrap();
        assert_eq!(run(checker.as_ref(), &pkg.join("a.go")).len(), 1);
    }

    #[test]
    fn is_registered_by_name() {
        assert!(crate::checker::lookup("go-package-size-hook").is_some());
    }
}
