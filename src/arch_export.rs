//! `kibitzer architecture export` — walks a repo, builds the shared `ArchModel`
//! (`arch_model::build_model`), and writes it as pretty-printed JSON. Mirrors
//! `install.rs`'s `--dry-run`/pretty-print/write convention exactly (Story 2.1.1).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use anyhow::{Context, Result};

use crate::arch_model::{
    ArchBuildTimings, ArchModel, ModelLevel, PruneConfig, build_model_timed,
    collect_repo_files_timed, timing_enabled,
};
use crate::checker::Language;
use crate::config::find_config;

/// Whether `build_model` (via `symbol_extract.rs`'s `LangSymbolConfig` table)
/// recognizes this file's extension — `Language::for_path` is the single source of
/// truth (see its doc comment: a hand-rolled copy of this exact check once existed
/// here independently and silently missed `Rust`, the same miss `arch_model.rs`'s own
/// former copy made). Lets this command cheaply detect the "no supported languages"
/// case up front, before doing any parsing.
fn has_supported_extension(path: &Path) -> bool {
    Language::for_path(path).is_some_and(Language::has_symbol_extraction)
}

/// First few package keys of `model`, so a scope that matched nothing shows what it was
/// matched against (the glob applies to these keys, not to import paths).
fn package_key_hint(model: &ArchModel) -> String {
    const SHOWN: usize = 5;
    let keys: Vec<&str> = model
        .packages
        .keys()
        .take(SHOWN)
        .map(String::as_str)
        .collect();
    if keys.is_empty() {
        return String::new();
    }
    let more = if model.packages.len() > SHOWN {
        ", …"
    } else {
        ""
    };
    format!(" (model package keys: {}{more})", keys.join(", "))
}

/// Prints the phase breakdown to stderr when `KIBITZER_ARCH_TIMING` is set; silent otherwise.
fn report_timings(timings: &mut ArchBuildTimings, export_start: Instant) {
    if timing_enabled() {
        timings.total = export_start.elapsed();
        eprint!("{}", timings.report());
    }
}

/// Runs `kibitzer architecture export`. Always exits `ExitCode::SUCCESS` on a successful
/// write, regardless of model contents (no pass/fail concept for export, per UX research);
/// nonzero only on genuine I/O/config errors, propagated via `anyhow`.
pub fn run_export(
    path: PathBuf,
    scope: Option<String>,
    out: PathBuf,
    dry_run: bool,
    include_private: bool,
) -> Result<ExitCode> {
    let repo_root = match find_config(&path)? {
        Some((_, root)) => root,
        None => path.clone(),
    };

    let export_start = Instant::now();
    let (graph, files, mut timings) = collect_repo_files_timed(&repo_root)?;
    if !files.iter().any(|(f, _)| has_supported_extension(f)) {
        println!(
            "no supported languages found under {}; nothing to export",
            path.display()
        );
        return Ok(ExitCode::SUCCESS);
    }

    let prune = PruneConfig { include_private };
    let (model, build_timings) = build_model_timed(&repo_root, &files, &graph, &prune)?;
    timings.merge(&build_timings);

    let export_model = if let Some(scope_glob) = &scope {
        let filtered = model.filtered(std::slice::from_ref(scope_glob), ModelLevel::Code);
        if filtered.packages.is_empty() && !model.packages.is_empty() {
            println!(
                "no packages matched scope \"{scope_glob}\" under {}; nothing to export{}",
                path.display(),
                package_key_hint(&model)
            );
            return Ok(ExitCode::SUCCESS);
        }
        filtered
    } else {
        model
    };

    let serialize_start = Instant::now();
    let rendered = serde_json::to_string_pretty(&export_model)? + "\n";
    timings.serialize = serialize_start.elapsed();
    if dry_run {
        print!("{rendered}");
    } else {
        if let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        std::fs::write(&out, &rendered).with_context(|| format!("writing {}", out.display()))?;
        println!("[kibitzer] wrote {}", out.display());
    }

    report_timings(&mut timings, export_start);

    let pruning = &export_model.pruning;
    if pruning.total_files_scanned > 0 {
        let fraction =
            pruning.unsupported_language_files as f64 / pruning.total_files_scanned as f64;
        if fraction >= 0.5 {
            println!(
                "warning: {}/{} files scanned have no supported language extension — this \
                 export may not represent most of the repo",
                pruning.unsupported_language_files, pruning.total_files_scanned
            );
        }
    }

    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::run_kibitzer;

    fn tmp_dir(name: &str) -> crate::test_dir::TestDir {
        crate::test_dir::TestDir::new(&format!("kibitzer-arch-export-test-{name}-"))
    }

    fn write_fixture(dir: &Path, rel: &str, contents: &str) -> PathBuf {
        let path = dir.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn run_export_writes_pretty_printed_arch_model_json_with_trailing_newline() {
        let dir = tmp_dir("writes-pretty");
        write_fixture(&dir, "go.mod", "module example.com/app\n\ngo 1.21\n");
        write_fixture(&dir, "pkg/a.go", "package pkg\n\nfunc A() {}\n");
        let out = dir.join("arch.json");

        let result = run_export(dir.to_path_buf(), None, out.clone(), false, false).unwrap();
        assert_eq!(result, ExitCode::SUCCESS);

        let contents = std::fs::read_to_string(&out).unwrap();
        assert!(contents.ends_with("\n"));
        assert!(!contents.ends_with("\n\n"));

        let parsed: serde_json::Value = serde_json::from_str(&contents).unwrap();
        let packages = parsed["packages"].as_object().unwrap();
        assert_eq!(packages.len(), 1);
        assert!(packages.contains_key("example.com/app/pkg"));

        // Pretty-printed (matching install.rs:35's convention) means multi-line, not a
        // single compact line.
        assert!(contents.lines().count() > 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_omits_derived_hierarchy_maps() {
        let dir = tmp_dir("derived-maps");
        write_fixture(
            &dir,
            "pkg/a.go",
            "package pkg\n\ntype Base struct{ N int }\n\ntype A struct{ Base }\n\nfunc (a *A) Bump() {\n\ta.N++\n}\n",
        );
        let out = dir.join("arch.json");
        let _ = run_export(dir.to_path_buf(), None, out.clone(), false, true).unwrap();

        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        let obj = parsed.as_object().unwrap();
        for key in [
            "struct_field_names",
            "struct_field_types",
            "promoted_field_accesses",
        ] {
            assert!(!obj.contains_key(key), "{key} leaked into the export");
        }
        assert!(
            obj.contains_key("type_edges"),
            "control: other model fields remain"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_dry_run_prints_json_and_writes_no_file() {
        // No go.mod here (deliberately): a bare go.mod file would itself count as an
        // "unsupported language" scanned file and could trip the >=50% warning line onto
        // stdout after the JSON, which this test needs to parse as JSON alone.
        let dir = tmp_dir("dry-run");
        write_fixture(&dir, "pkg/a.go", "package pkg\n\nfunc A() {}\n");
        let out = dir.join("arch.json");

        let output = run_kibitzer(&[
            "architecture",
            "export",
            "--path",
            dir.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--dry-run",
        ]);
        assert!(output.status.success());
        assert!(!out.exists(), "dry-run must not write the output file");

        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed: serde_json::Value =
            serde_json::from_str(&stdout).expect("dry-run stdout is the ArchModel JSON");
        assert_eq!(parsed["packages"].as_object().unwrap().len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_scope_filters_exported_packages() {
        // No go.mod: `import_graph::build_go` early-returns without one (it has nothing
        // to map local import paths back to), so these files never enter
        // `ImportGraph::file_packages` and `arch_model::package_key_for_file` falls back
        // to a plain repo-root-relative directory path — giving exactly "web/ui"/
        // "server/api" package keys, regardless of which languages import_graph.rs
        // extracts imports for elsewhere.
        let dir = tmp_dir("scope-filter");
        write_fixture(&dir, "web/ui/widget.go", "package ui\n\nfunc Widget() {}\n");
        write_fixture(
            &dir,
            "server/api/handler.go",
            "package api\n\nfunc Handler() {}\n",
        );
        let out = dir.join("arch.json");

        let result = run_export(
            dir.to_path_buf(),
            Some("web/**".to_string()),
            out.clone(),
            false,
            false,
        )
        .unwrap();
        assert_eq!(result, ExitCode::SUCCESS);

        let contents = std::fs::read_to_string(&out).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&contents).unwrap();
        let packages = parsed["packages"].as_object().unwrap();
        assert_eq!(packages.len(), 1);
        assert!(packages.keys().next().unwrap().starts_with("web/"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_reports_no_supported_languages_found_and_exits_zero() {
        let dir = tmp_dir("no-supported-languages");
        write_fixture(&dir, "README.md", "# hi\n");
        let out = dir.join("arch.json");

        let output = run_kibitzer(&[
            "architecture",
            "export",
            "--path",
            dir.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]);
        assert!(output.status.success());
        assert_eq!(output.status.code(), Some(0));
        assert!(!out.exists());

        let stdout = String::from_utf8_lossy(&output.stdout);
        let expected = format!(
            "no supported languages found under {}; nothing to export",
            dir.display()
        );
        assert!(
            stdout.contains(&expected),
            "expected stdout to contain {expected:?}, got {stdout:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scope_mismatch_hint_truncates_after_five_package_keys() {
        let dir = tmp_dir("hint-truncation");
        for i in 0..7 {
            write_fixture(&dir, &format!("pkg{i}/mod.py"), "def f():\n    pass\n");
        }
        let out = dir.join("arch.json");
        let output = run_kibitzer(&[
            "architecture",
            "export",
            "--path",
            dir.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--scope",
            "nonexistent/**",
        ]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains(", …)"), "got {stdout:?}");
        let keys = stdout.split("model package keys: ").nth(1).unwrap();
        assert_eq!(
            keys.split(", ").filter(|k| k.starts_with("pkg")).count(),
            5,
            "{stdout:?}"
        );
    }

    #[test]
    fn architecture_config_flag_is_rejected_outside_affected_and_parses_in_both_positions() {
        let dir = tmp_dir("arch-config-flag");
        let cfg = dir.join("c.json");
        std::fs::write(&cfg, "{}").unwrap();
        let c = cfg.to_str().unwrap();
        let d = dir.to_str().unwrap();

        let out_path = dir.join("o.json");
        let o = out_path.to_str().unwrap();
        let export = run_kibitzer(&[
            "architecture",
            "export",
            "--path",
            d,
            "--out",
            o,
            "--config",
            c,
        ]);
        assert!(!export.status.success());
        assert!(String::from_utf8_lossy(&export.stderr).contains("only used by"));

        // Both positions must reach the config loader (a bad path fails there, not in clap).
        let missing = dir.join("missing.json");
        let m = missing.to_str().unwrap();
        for args in [
            vec![
                "architecture",
                "affected",
                "--path",
                d,
                "--base",
                "HEAD",
                "--config",
                m,
            ],
            vec![
                "architecture",
                "--config",
                m,
                "affected",
                "--path",
                d,
                "--base",
                "HEAD",
            ],
        ] {
            let out = run_kibitzer(&args);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                !out.status.success() && stderr.contains("missing.json"),
                "{args:?}: {stderr}"
            );
        }
    }

    #[test]
    fn run_export_reports_no_packages_matched_scope_and_exits_zero() {
        let dir = tmp_dir("no-packages-matched-scope");
        write_fixture(&dir, "web/ui/widget.py", "def widget():\n    pass\n");
        write_fixture(&dir, "server/api/handler.py", "def handler():\n    pass\n");
        let out = dir.join("arch.json");

        let output = run_kibitzer(&[
            "architecture",
            "export",
            "--path",
            dir.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--scope",
            "nonexistent/**",
        ]);
        assert!(output.status.success());
        assert_eq!(output.status.code(), Some(0));
        assert!(!out.exists());

        let stdout = String::from_utf8_lossy(&output.stdout);
        let expected = format!(
            "no packages matched scope \"nonexistent/**\" under {}; nothing to export",
            dir.display()
        );
        assert!(
            stdout.contains(&expected),
            "expected stdout to contain {expected:?}, got {stdout:?}"
        );
        assert!(
            stdout.contains("(model package keys: ")
                && stdout.contains("server/api")
                && stdout.contains("web/ui"),
            "expected the hint to list the model's package keys, got {stdout:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_warns_when_unsupported_language_fraction_is_at_least_half() {
        let dir = tmp_dir("unsupported-fraction-warning");
        write_fixture(&dir, "pkg/a.go", "package pkg\n\nfunc A() {}\n");
        write_fixture(&dir, "pkg/b.go", "package pkg\n\nfunc B() {}\n");
        for i in 0..8 {
            write_fixture(&dir, &format!("notes/note{i}.txt"), "not code\n");
        }
        let out = dir.join("arch.json");

        let output = run_kibitzer(&[
            "architecture",
            "export",
            "--path",
            dir.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]);
        assert!(output.status.success());
        assert!(out.exists());

        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("warning: 8/10 files scanned have no supported language extension"),
            "expected stdout to contain the unsupported-fraction warning, got {stdout:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_completes_under_5s_on_benchmark_fixture() {
        let dir = tmp_dir("benchmark");
        write_fixture(&dir, "go.mod", "module example.com/app\n\ngo 1.21\n");
        write_fixture(
            &dir,
            "shared/base.go",
            "package shared\n\ntype Base struct{}\n",
        );
        write_fixture(
            &dir,
            "web/shared/base.ts",
            "export interface BaseShape { area(): number; }\n",
        );
        for i in 0..40 {
            let go_src = format!(
                "package pkg{i}\n\nimport \"example.com/app/shared\"\n\ntype Widget{i} struct{{\n\tshared.Base\n}}\n\nfunc (w Widget{i}) Do() {{}}\n\nfunc Handle{i}() {{}}\n"
            );
            write_fixture(&dir, &format!("svc{i}/widget.go"), &go_src);
            let ts_src = format!(
                "import {{ BaseShape }} from \"../shared/base\";\n\nexport interface Shape{i} extends BaseShape {{ area(): number; }}\n\nexport function make{i}(): Shape{i} {{ return null as unknown as Shape{i}; }}\n"
            );
            write_fixture(&dir, &format!("web/mod{i}/shape.ts"), &ts_src);
        }
        let out = dir.join("arch.json");

        let start = std::time::Instant::now();
        let result = run_export(dir.to_path_buf(), None, out.clone(), false, false).unwrap();
        let elapsed = start.elapsed();

        assert_eq!(result, ExitCode::SUCCESS);
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "run_export took {elapsed:?} on an 80-file benchmark fixture, expected well under 5s"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_export_exit_code_is_zero_across_empty_and_nonempty_outcomes() {
        // Non-empty: symbols present.
        let dir_a = tmp_dir("exit-code-nonempty");
        write_fixture(&dir_a, "pkg/a.go", "package pkg\n\nfunc A() {}\n");
        let out_a = dir_a.join("arch.json");
        let output_a = run_kibitzer(&[
            "architecture",
            "export",
            "--path",
            dir_a.to_str().unwrap(),
            "--out",
            out_a.to_str().unwrap(),
        ]);
        assert_eq!(output_a.status.code(), Some(0));
        let _ = std::fs::remove_dir_all(&dir_a);

        // Empty: no supported languages at all.
        let dir_b = tmp_dir("exit-code-no-languages");
        write_fixture(&dir_b, "README.md", "# hi\n");
        let out_b = dir_b.join("arch.json");
        let output_b = run_kibitzer(&[
            "architecture",
            "export",
            "--path",
            dir_b.to_str().unwrap(),
            "--out",
            out_b.to_str().unwrap(),
        ]);
        assert_eq!(output_b.status.code(), Some(0));
        let _ = std::fs::remove_dir_all(&dir_b);

        // Empty: scope matches nothing.
        let dir_c = tmp_dir("exit-code-zero-scope-match");
        write_fixture(&dir_c, "pkg/a.go", "package pkg\n\nfunc A() {}\n");
        let out_c = dir_c.join("arch.json");
        let output_c = run_kibitzer(&[
            "architecture",
            "export",
            "--path",
            dir_c.to_str().unwrap(),
            "--out",
            out_c.to_str().unwrap(),
            "--scope",
            "nonexistent/**",
        ]);
        assert_eq!(output_c.status.code(), Some(0));
        let _ = std::fs::remove_dir_all(&dir_c);
    }
}
