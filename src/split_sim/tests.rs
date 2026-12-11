//! Fixture-backed acceptance tests. Fixtures live in `testdata/split-sim/<name>/`; set
//! `UPDATE_EXPECTED=1` to rewrite the committed snapshots in `testdata/split-sim/expected/`.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::*;
use crate::affected::{AffectedResult, compute_affected};
use crate::arch_model::PruneConfig;
use crate::config::AffectedConfig;

const PKG: &str = "ex.com/ss/lib";

fn fixture_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("testdata/split-sim")
        .join(name)
}

fn model(dir: &Path, include_private: bool) -> ArchModel {
    let files = crate::check::walk_and_collect_files(dir).unwrap();
    crate::arch_model::build_model_from_files(dir, &files, &PruneConfig { include_private })
        .unwrap()
}

fn spec(name: &str, files: &[&str]) -> PartitionSpec {
    PartitionSpec {
        name: name.into(),
        files: files.iter().map(|f| f.to_string()).collect(),
    }
}

fn simulate(fixture: &str, parts: &[PartitionSpec]) -> SplitSimResult {
    run(
        &model(&fixture_dir(fixture), true),
        PKG,
        parts,
        &SplitSimOpts::default(),
    )
}

fn ab() -> Vec<PartitionSpec> {
    vec![spec("P1", &["a.go"]), spec("P2", &["b.go"])]
}

fn kinds(r: &SplitSimResult, severity: BlockerSeverity) -> Vec<&str> {
    r.blockers
        .iter()
        .filter(|b| b.severity == severity)
        .map(|b| b.kind.as_str())
        .collect()
}

#[test]
fn legal_split_has_no_cycles_or_blockers_and_lists_exact_promotions() {
    let r = simulate("legal-split", &ab());
    assert!(r.abstained.is_none(), "{:?}", r.abstained);
    assert!(r.cycles.is_empty());
    assert!(r.blockers.is_empty(), "{:?}", r.blockers);
    assert!(r.feasible);
    let promote: Vec<&str> = r
        .exported_surface_delta
        .must_export
        .iter()
        .map(|e| e.symbol.as_str())
        .collect();
    assert_eq!(promote, ["ex.com/ss/lib::helper"]);
    let callers: Vec<&str> = r
        .callers_to_rewrite
        .iter()
        .map(|c| c.symbol.as_str())
        .collect();
    assert_eq!(
        callers,
        [
            "ex.com/ss/lib::Alpha",
            "ex.com/ss/lib::Beta",
            "ex.com/ss/lib::helper"
        ]
    );
}

#[test]
fn cycle_creating_split_names_the_edges_and_symbols() {
    let r = simulate("cycle-creating", &ab());
    assert!(!r.feasible);
    assert_eq!(r.cycles.len(), 1);
    let c = &r.cycles[0];
    assert_eq!(c.severity, CycleSeverity::Production);
    let edge = |from: &str, to: &str| {
        c.edges
            .iter()
            .find(|e| e.from.ends_with(from) && e.to.ends_with(to))
            .unwrap()
    };
    assert_eq!(edge("#P1", "#P2").symbols, ["ex.com/ss/lib::b1"]);
    assert_eq!(edge("#P2", "#P1").symbols, ["ex.com/ss/lib::a2"]);
    assert_eq!(edge("#P1", "#P2").sites, ["lib/a.go:3"]);
}

#[test]
fn private_shared_state_reports_the_unexported_field_and_the_indirect_sharing_caveat() {
    let r = simulate("private-shared-state", &ab());
    assert!(!r.feasible);
    let fields: Vec<&str> = r
        .blockers
        .iter()
        .filter(|b| b.kind == "shared_unexported_state")
        .map(|b| b.detail.as_str())
        .collect();
    assert!(fields.iter().any(|d| d.contains("Store.mu")), "{fields:?}");
    assert!(fields.iter().any(|d| d.contains("Store.n")), "{fields:?}");
    assert!(r.coverage.notes.iter().any(|n| n.contains("not detected")));
}

#[test]
fn init_function_is_a_hard_blocker_without_ordering_analysis() {
    let r = simulate("init-registration", &ab());
    let init = r
        .blockers
        .iter()
        .find(|b| b.kind == "init_function")
        .expect("init blocker");
    assert_eq!(init.severity, BlockerSeverity::Hard);
    assert_eq!(init.file.as_deref(), Some("lib/b.go"));
    assert!(init.detail.contains("not analysed"));
    assert!(!r.feasible);
}

#[test]
fn build_tagged_file_is_a_blocker() {
    let r = simulate("build-tag-variant", &ab());
    let tag = r
        .blockers
        .iter()
        .find(|b| b.kind == "build_tag")
        .expect("build tag blocker");
    assert_eq!(
        (tag.severity, tag.file.as_deref(), tag.line),
        (BlockerSeverity::Hard, Some("lib/b.go"), Some(1))
    );
}

#[test]
fn test_only_cycle_is_a_labelled_warning_not_a_blocker() {
    let r = simulate(
        "test-only-cycle",
        &[spec("P1", &["a.go", "a_test.go"]), spec("P2", &["b.go"])],
    );
    assert_eq!(r.cycles.len(), 1);
    assert_eq!(r.cycles[0].severity, CycleSeverity::TestOnly);
    assert!(r.cycles[0].edges.iter().any(|e| e.test_only));
    assert!(kinds(&r, BlockerSeverity::Hard).is_empty());
    assert!(
        r.feasible,
        "a test-only cycle must not make the split infeasible"
    );
    assert!(render_text(&r).contains("WARNING: test-only import cycle"));
}

#[test]
fn generated_file_in_partition_warns_that_it_is_absent_from_the_model() {
    let r = simulate(
        "generated-file",
        &[
            spec("P1", &["a.go"]),
            spec("P2", &["b.go", "zz_generated.go"]),
        ],
    );
    assert!(r.abstained.is_none(), "{:?}", r.abstained);
    let w = r
        .blockers
        .iter()
        .find(|b| b.kind == "generated_file_in_partition")
        .expect("warning");
    assert_eq!(w.severity, BlockerSeverity::Warning);
    assert!(w.detail.contains("absent from the model"));
    assert!(r.feasible);
}

#[test]
fn pruned_private_symbols_are_disclosed_not_hidden() {
    let pruned = model(&fixture_dir("legal-split"), false);
    assert!(pruned.pruning.private_symbols_skipped > 0);
    let r = run(&pruned, PKG, &ab(), &SplitSimOpts::default());
    assert!(r.coverage.private_symbols_skipped > 0);
    assert!(
        r.coverage
            .notes
            .iter()
            .any(|n| n.contains("may be undercounted")),
        "{:?}",
        r.coverage.notes
    );
    let full = simulate("legal-split", &ab());
    assert!(
        !full
            .coverage
            .notes
            .iter()
            .any(|n| n.contains("may be undercounted"))
    );
}

#[test]
fn abstains_with_a_reason_on_bad_input() {
    let m = model(&fixture_dir("legal-split"), true);
    let opts = SplitSimOpts::default();
    let reason = |pkg: &str, parts: &[PartitionSpec]| run(&m, pkg, parts, &opts).abstained.unwrap();
    assert!(reason("no/such", &ab()).contains("not in the model"));
    assert!(reason(PKG, &[spec("P1", &["a.go", "b.go"])]).contains("at least two"));
    assert!(reason(PKG, &[spec("P1", &["a.go"]), spec("P2", &[])]).contains("no files"));
    assert!(reason(PKG, &[spec("P1", &["a.go"]), spec("P2", &["a.go"])]).contains("both"));
    assert!(reason(PKG, &[spec("P1", &["a.go", "b.go"]), spec("P2", &["b.go"])]).contains("both"));
    assert!(
        reason(
            PKG,
            &[spec("P1", &["a.go"]), spec("P2", &["b.go", "typo.go"])]
        )
        .contains("typo.go")
    );
    assert!(!run(&m, PKG, &[spec("P1", &["a.go"]), spec("P2", &[])], &opts).feasible);
}

#[test]
fn abstains_without_reading_files_outside_the_root() {
    let m = model(&fixture_dir("legal-split"), true);
    let reads = std::cell::RefCell::new(Vec::<String>::new());
    let read = |p: &str| {
        reads.borrow_mut().push(p.to_string());
        None
    };
    for escape in ["../secret.go", "/etc/passwd", "sub/../../x.go"] {
        let parts = [spec("P1", &["a.go", escape]), spec("P2", &["b.go"])];
        let r = run_with_sources(&m, PKG, &parts, &SplitSimOpts::default(), &read);
        assert!(r.abstained.is_some(), "{escape} should abstain");
    }
    assert!(
        reads.borrow().is_empty(),
        "read called with {:?}",
        reads.borrow()
    );
}

#[test]
fn abstains_on_oversized_partition_input() {
    let m = model(&fixture_dir("legal-split"), true);
    let many: Vec<PartitionSpec> = (0..=MAX_PARTS)
        .map(|i| spec(&format!("P{i}"), &["a.go"]))
        .collect();
    let r = run(&m, PKG, &many, &SplitSimOpts::default());
    assert!(r.abstained.unwrap().contains("exceeds"));
}

#[test]
fn output_is_deterministic_and_matches_committed_snapshots() {
    let cases: Vec<(&str, Vec<PartitionSpec>)> = vec![
        ("legal-split", ab()),
        ("cycle-creating", ab()),
        ("private-shared-state", ab()),
        ("init-registration", ab()),
        ("build-tag-variant", ab()),
        (
            "test-only-cycle",
            vec![spec("P1", &["a.go", "a_test.go"]), spec("P2", &["b.go"])],
        ),
        (
            "generated-file",
            vec![
                spec("P1", &["a.go"]),
                spec("P2", &["b.go", "zz_generated.go"]),
            ],
        ),
    ];
    for (name, parts) in cases {
        let first = serde_json::to_string_pretty(&simulate(name, &parts)).unwrap();
        let second = serde_json::to_string_pretty(&simulate(name, &parts)).unwrap();
        assert_eq!(first, second, "{name}: two runs differ");
        let snapshot = fixture_dir("expected").join(format!("{name}.json"));
        if std::env::var_os("UPDATE_EXPECTED").is_some() {
            std::fs::create_dir_all(snapshot.parent().unwrap()).unwrap();
            std::fs::write(&snapshot, format!("{first}\n")).unwrap();
        }
        let expected = std::fs::read_to_string(&snapshot)
            .unwrap_or_else(|_| panic!("missing {}", snapshot.display()));
        assert_eq!(
            expected.trim_end(),
            first,
            "{name}: snapshot drifted (UPDATE_EXPECTED=1 to refresh)"
        );
    }
}

#[test]
fn partition_flags_parse_and_reject_reserved_delimiters() {
    let ok = parse_partition_flags(&["P1=a.go,b.go".into(), "P2=c.go".into()]).unwrap();
    assert_eq!(
        (ok[0].name.as_str(), ok[0].files.len(), ok[1].files.len()),
        ("P1", 2, 1)
    );
    assert!(parse_partition_flags(&["P1".into()]).is_err());
    assert!(parse_partition_flags(&["P1=".into()]).is_err());
    assert!(parse_partition_flags(&["P1=a=b.go".into()]).is_err());
}

#[test]
fn scan_finds_init_build_tags_cgo_values_and_platform_suffixes() {
    let src = "//go:build linux\n\npackage x_test\n\nimport \"C\"\n\nvar (\n\ta = 1\n\tmu sync.Mutex\n)\n\nconst K = 2\n\nfunc init() {}\n";
    let s = scan::scan(src);
    assert_eq!(
        (s.build_tag_line, s.cgo_line, s.init_line, s.external_test),
        (Some(1), Some(5), Some(14), true)
    );
    let names: Vec<(&str, bool)> = s
        .values
        .iter()
        .map(|v| (v.name.as_str(), v.is_lock))
        .collect();
    assert_eq!(names, [("a", false), ("mu", true), ("K", false)]);
    assert_eq!(
        scan::platform_suffix("x_linux_amd64.go").as_deref(),
        Some("linux_amd64")
    );
    assert_eq!(
        scan::platform_suffix("x_windows_test.go").as_deref(),
        Some("windows")
    );
    assert_eq!(scan::platform_suffix("plain.go"), None);
}

// --- Ground truth: simulated reverse-dep counts vs. `kibitzer architecture affected` on the
// --- tree after performing the real split (testdata/split-sim/<name>-after).

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn copy_tree(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            std::fs::create_dir_all(&dest).unwrap();
            copy_tree(&entry.path(), &dest);
        } else {
            std::fs::copy(entry.path(), dest).unwrap();
        }
    }
}

/// Importers `affected` reports when a file in `package_dir` changes (the package itself excluded).
fn affected_importers(repo: &Path, package_dir: &str, package_key: &str) -> Vec<String> {
    let file = std::fs::read_dir(repo.join(package_dir))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "go"))
        .unwrap();
    let original = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("{original}\n// touched\n")).unwrap();
    let result = compute_affected(repo, "HEAD", &AffectedConfig::default()).unwrap();
    std::fs::write(&file, original).unwrap();
    let AffectedResult::Packages(mut pkgs) = result else {
        panic!("affected bailed out")
    };
    pkgs.retain(|p| p != package_key);
    pkgs.sort();
    pkgs
}

fn committed_copy(fixture: &str) -> crate::test_dir::TestDir {
    let dir = crate::test_support::unique_temp_dir(&format!("split-sim-gt-{fixture}"));
    copy_tree(&fixture_dir(fixture), &dir);
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.email", "test@example.com"]);
    git(&dir, &["config", "user.name", "Test"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "base"]);
    dir
}

/// `parts`: (part name, directory it becomes in the `-after` tree).
fn assert_reverse_deps_match_ground_truth(
    fixture: &str,
    parts: &[PartitionSpec],
    dirs: &[(&str, &str)],
) {
    let sim = simulate(fixture, parts);
    assert!(sim.abstained.is_none(), "{:?}", sim.abstained);

    let before = committed_copy(fixture);
    let truth_before = affected_importers(&before, "lib", PKG);
    assert_eq!(
        sim.reverse_dep_impact.before.transitive_packages, truth_before,
        "{fixture}: before"
    );
    assert_eq!(sim.reverse_dep_impact.before.transitive, truth_before.len());

    let after = committed_copy(&format!("{fixture}-after"));
    for (part, dir) in dirs {
        let key = format!("ex.com/ss/{dir}");
        let truth = affected_importers(&after, dir, &key);
        let sim_part = sim
            .reverse_dep_impact
            .after
            .iter()
            .find(|d| d.node.ends_with(&format!("#{part}")))
            .unwrap();
        let mapped: Vec<String> = {
            let mut v: Vec<String> = sim_part
                .transitive_packages
                .iter()
                .map(|p| {
                    dirs.iter()
                        .find(|(n, _)| p.ends_with(&format!("#{n}")))
                        .map_or(p.clone(), |(_, d)| format!("ex.com/ss/{d}"))
                })
                .collect();
            v.sort();
            v
        };
        assert_eq!(mapped, truth, "{fixture}: after {part}");
        assert_eq!(sim_part.transitive, truth.len());
    }
    let _ = std::fs::remove_dir_all(before);
    let _ = std::fs::remove_dir_all(after);
}

#[test]
fn reverse_dep_counts_match_affected_after_the_real_split_legal_split() {
    assert_reverse_deps_match_ground_truth("legal-split", &ab(), &[("P1", "p1"), ("P2", "p2")]);
}

#[test]
fn reverse_dep_counts_match_affected_after_the_real_split_fanout_split() {
    let parts = [spec("P1", &["a.go", "b.go"]), spec("P2", &["c.go"])];
    assert_reverse_deps_match_ground_truth("fanout-split", &parts, &[("P1", "p1"), ("P2", "p2")]);
    let sim = simulate("fanout-split", &parts);
    // The split narrows fan-out: P2 is reached by fewer packages than the original package was.
    assert!(sim.reverse_dep_impact.after[1].transitive < sim.reverse_dep_impact.before.transitive);
}

/// Copies `cycle-creating` into a fresh temp dir and adds the given `lib/` files.
fn fixture_with_extra_lib_files(
    tag: &str,
    extra: &[(&str, &str)],
) -> (crate::test_dir::TestDir, ArchModel) {
    let dir = crate::test_dir::TestDir::new(&format!("kibitzer-splitsim-{tag}-"));
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    let src = fixture_dir("cycle-creating");
    std::fs::copy(src.join("go.mod"), dir.join("go.mod")).unwrap();
    for f in ["a.go", "b.go"] {
        std::fs::copy(src.join("lib").join(f), dir.join("lib").join(f)).unwrap();
    }
    for (name, body) in extra {
        std::fs::write(dir.join("lib").join(name), body).unwrap();
    }
    let m = model(&dir, true);
    (dir, m)
}

fn run_default(m: &ArchModel, parts: &[PartitionSpec]) -> SplitSimResult {
    run(m, PKG, parts, &SplitSimOpts::default())
}

#[test]
fn unlisted_test_file_follows_its_source_file() {
    let (dir, m) = fixture_with_extra_lib_files(
        "stem",
        &[
            ("a_test.go", "package lib\n"),
            ("b_test.go", "package lib\n"),
        ],
    );
    let r = run_default(&m, &ab());
    assert!(r.abstained.is_none(), "{:?}", r.abstained);
    assert!(r.parts["P1"].iter().any(|f| f.ends_with("a_test.go")));
    assert!(r.parts["P2"].iter().any(|f| f.ends_with("b_test.go")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn explicit_test_file_assignment_beats_auto_assignment() {
    let (dir, m) = fixture_with_extra_lib_files("explicit", &[("a_test.go", "package lib\n")]);
    let parts = [spec("P1", &["a.go"]), spec("P2", &["b.go", "a_test.go"])];
    let r = run_default(&m, &parts);
    assert!(r.abstained.is_none(), "{:?}", r.abstained);
    assert!(r.parts["P2"].iter().any(|f| f.ends_with("a_test.go")));
    assert!(!r.parts["P1"].iter().any(|f| f.ends_with("a_test.go")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn orphan_and_external_test_files_are_noted_not_abstained() {
    let (dir, m) = fixture_with_extra_lib_files(
        "orphan",
        &[
            ("zzz_integration_test.go", "package lib_test\n"),
            ("a_test.go", "package lib_test\n"),
        ],
    );
    let r = run_default(&m, &ab());
    assert!(r.abstained.is_none(), "{:?}", r.abstained);
    let notes = r.coverage.notes.join("\n");
    assert!(
        notes.contains("zzz_integration_test.go: no matching source file"),
        "{notes}"
    );
    assert!(
        notes.contains("external test file") && notes.contains("a_test.go"),
        "{notes}"
    );
    assert!(
        r.parts["P1"]
            .iter()
            .any(|f| f.ends_with("zzz_integration_test.go"))
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unassigned_source_file_still_abstains_even_with_test_files() {
    let (dir, m) =
        fixture_with_extra_lib_files("unassigned-src", &[("b_test.go", "package lib\n")]);
    let r = run_default(&m, &[spec("P1", &["a.go"]), spec("P2", &["a.go"])]);
    assert!(r.abstained.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn cycle_edge_symbols_are_capped_with_an_omitted_count() {
    let m = model(&fixture_dir("cycle-creating"), true);
    let r = run(&m, PKG, &ab(), &SplitSimOpts { max_ref_sites: 0 });
    let edge = &r.cycles[0].edges[0];
    assert!(edge.symbols.is_empty());
    assert_eq!(edge.symbols_omitted, 1);
    assert!(render_text(&r).contains("(+1 more)"));
    let full = run_default(&m, &ab());
    assert_eq!(full.cycles[0].edges[0].symbols_omitted, 0);
}

fn lib_model(tag: &str, files: &[(&str, &str)]) -> (crate::test_dir::TestDir, ArchModel) {
    let dir = crate::test_dir::TestDir::new(&format!("kibitzer-suggest-{tag}-"));
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(dir.join("go.mod"), "module ex.com/ss\n\ngo 1.21\n").unwrap();
    for (name, body) in files {
        std::fs::write(dir.join("lib").join(name), body).unwrap();
    }
    let m = model(&dir, true);
    (dir, m)
}

const SERVER: &str =
    "package lib\n\ntype Server struct{ n int }\n\nfunc (s *Server) Start() int { return s.n }\n";
const CLIENT: &str =
    "package lib\n\ntype Client struct{ n int }\n\nfunc (c *Client) Dial() int { return c.n }\n";

#[test]
fn suggest_groups_files_by_receiver_type_and_checks_feasibility() {
    let (dir, m) = lib_model(
        "two",
        &[
            ("server.go", SERVER),
            (
                "server_extra.go",
                "package lib\n\nfunc (s *Server) Stop() {}\n",
            ),
            ("client.go", CLIENT),
            ("server_test.go", "package lib\n"),
        ],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    assert!(!r.candidates.is_empty(), "{:?}", r.notes);
    let c = &r.candidates[0];
    assert_eq!(c.partitions.len(), 2);
    let with_server = c
        .partitions
        .iter()
        .find(|p| p.files.contains(&"server.go".to_string()))
        .expect("a part holds server.go");
    assert!(with_server.files.contains(&"server_extra.go".to_string()));
    assert!(!with_server.files.contains(&"server_test.go".to_string()));
    assert!(c.result.abstained.is_none(), "{:?}", c.result.abstained);
    assert!(
        c.result
            .blockers
            .iter()
            .all(|b| b.kind != "method_separated_from_receiver_type")
    );
    assert!(c.result.feasible, "{:?}", c.result.blockers);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_render_leads_with_the_verdict_before_the_flags() {
    let (dir, m) = lib_model("render", &[("server.go", SERVER), ("client.go", CLIENT)]);
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    let text = suggest::render_text(&r);
    let block = text
        .split("--- candidate 1")
        .nth(1)
        .expect("candidate 1 rendered");
    let verdict = block.find("FEASIBLE").expect("verdict present");
    let flags = block.find("--partition").expect("flags present");
    assert!(verdict < flags, "{block}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_render_surfaces_the_must_export_count_in_the_feasible_verdict() {
    let (dir, m) = lib_model(
        "must-export",
        &[
            ("h.go", "package lib\n\nfunc helper() int { return 1 }\n"),
            (
                "b.go",
                "package lib\n\ntype B struct{ n int }\n\nfunc (b *B) Get() int { return helper() + b.n }\n",
            ),
            ("c.go", CLIENT),
        ],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    let text = suggest::render_text(&r);
    assert!(text.contains("FEASIBLE (must export 1)"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_helpers_part_name_does_not_collide_with_a_typed_group_file_named_helpers() {
    let (dir, m) = lib_model(
        "helpers-collide",
        &[
            ("helpers.go", SERVER),
            ("client.go", CLIENT),
            ("util.go", "package lib\n\nfunc Util() int { return 1 }\n"),
        ],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    for c in &r.candidates {
        let names: std::collections::BTreeSet<_> = c.partitions.iter().map(|p| &p.name).collect();
        assert_eq!(names.len(), c.partitions.len(), "{:?}", c.partitions);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_reports_a_note_when_one_type_spans_every_file() {
    let (dir, m) = lib_model(
        "one",
        &[
            ("a.go", SERVER),
            ("b.go", "package lib\n\nfunc (s *Server) Stop() {}\n"),
        ],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    assert!(r.candidates.is_empty());
    assert!(r.notes.iter().any(|n| n.contains("cohesive")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_puts_function_only_files_in_a_helpers_part() {
    let (dir, m) = lib_model(
        "helpers",
        &[
            ("server.go", SERVER),
            ("client.go", CLIENT),
            ("util.go", "package lib\n\nfunc Util() int { return 1 }\n"),
        ],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    let c = &r.candidates[0];
    assert!(
        c.partitions
            .iter()
            .any(|p| p.name == "helpers" && p.files == ["util.go"])
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn external_test_clause_is_found_behind_comments() {
    assert!(is_external_test_package(
        "// c\n/*\npackage docs say\n*/\npackage p_test\n"
    ));
    assert!(is_external_test_package("package p_test // x\n"));
    assert!(!is_external_test_package("/* a */\npackage p\n"));
    assert!(!is_external_test_package("package p\n"));
    assert!(is_external_test_package("/* x */ package foo_test\n"));
    assert!(is_external_test_package("/*\nmulti\n*/ package foo_test\n"));
    assert!(!is_external_test_package("package foo // package x_test\n"));
}

#[test]
fn suggest_offers_three_candidates_for_three_type_groups_plus_helpers() {
    let third =
        "package lib\n\ntype Cache struct{ n int }\n\nfunc (c *Cache) Get() int { return c.n }\n";
    let (dir, m) = lib_model(
        "three",
        &[
            ("server.go", SERVER),
            ("client.go", CLIENT),
            ("cache.go", third),
            ("util.go", "package lib\n\nfunc Util() int { return 1 }\n"),
        ],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    assert_eq!(r.candidates.len(), 3, "{:?}", r.notes);
    assert_eq!(r.candidates[0].partitions.len(), 4);
    assert_eq!(r.candidates[1].partitions.len(), 2);
    assert_eq!(r.candidates[2].partitions.len(), 3);
    assert!(r.candidates.iter().all(|c| c.result.abstained.is_none()));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_says_so_when_a_package_has_no_types_to_group_by() {
    let (dir, m) = lib_model(
        "no-types",
        &[
            ("a.go", "package lib\n\nfunc A() int { return 1 }\n"),
            ("b.go", "package lib\n\nfunc B() int { return 2 }\n"),
        ],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    assert!(r.candidates.is_empty());
    assert!(
        r.notes[0].contains("no file declares a type"),
        "{:?}",
        r.notes
    );
    let _ = std::fs::remove_dir_all(dir);
}

const GENERIC_TYPES: [(&str, &str); 2] = [
    // One type parameter with a pointer receiver; several with a value receiver.
    ("[T any]", "func (s *Stack[T]) Push(v T) {}\n"),
    (
        "[K comparable, V any]",
        "func (s Stack[K, V]) Push(k K) {}\n",
    ),
];

fn generic_stack_model(
    tag: &str,
    params: &str,
    method: &str,
) -> (crate::test_dir::TestDir, ArchModel) {
    lib_model(
        tag,
        &[
            (
                "stack.go",
                &format!("package lib\n\ntype Stack{params} struct{{ n int }}\n"),
            ),
            ("push.go", &format!("package lib\n\n{method}")),
            ("client.go", CLIENT),
        ],
    )
}

#[test]
fn suggest_keeps_a_generic_type_with_its_methods() {
    for (i, (params, method)) in GENERIC_TYPES.iter().enumerate() {
        let (dir, m) = generic_stack_model(&format!("generic-suggest-{i}"), params, method);
        let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
        let with_type = r.candidates[0]
            .partitions
            .iter()
            .find(|p| p.files.contains(&"stack.go".to_string()))
            .expect("a part holds stack.go");
        assert!(
            with_type.files.contains(&"push.go".to_string()),
            "{params}: {:?}",
            r.candidates[0].partitions
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn separating_a_generic_type_from_its_method_is_a_blocker() {
    for (i, (params, method)) in GENERIC_TYPES.iter().enumerate() {
        let (dir, m) = generic_stack_model(&format!("generic-blocker-{i}"), params, method);
        let parts = [
            PartitionSpec {
                name: "types".into(),
                files: vec!["stack.go".into()],
            },
            PartitionSpec {
                name: "rest".into(),
                files: vec!["push.go".into(), "client.go".into()],
            },
        ];
        let r = run(&m, PKG, &parts, &SplitSimOpts::default());
        assert!(!r.feasible, "{params}");
        assert!(
            r.blockers
                .iter()
                .any(|b| b.kind == "method_separated_from_receiver_type"),
            "{params}: {:?}",
            r.blockers
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Every candidate must satisfy Go's rule that a method lives with its receiver type.
fn assert_no_separated_methods(r: &suggest::SuggestResult) {
    assert!(!r.candidates.is_empty(), "{:?}", r.notes);
    for c in &r.candidates {
        assert!(
            c.result
                .blockers
                .iter()
                .all(|b| b.kind != "method_separated_from_receiver_type"),
            "{}: {:?}",
            c.label,
            c.result.blockers
        );
    }
}

fn part_holding<'a>(r: &'a suggest::SuggestResult, file: &str) -> &'a PartitionSpec {
    r.candidates[0]
        .partitions
        .iter()
        .find(|p| p.files.iter().any(|f| f == file))
        .unwrap_or_else(|| panic!("{file} is in no part: {:?}", r.candidates[0].partitions))
}

#[test]
fn suggest_keeps_test_file_methods_with_their_receiver_type() {
    // `export_test.go` has no source counterpart; `client_test.go` has one, but its method
    // belongs to a type from another file.
    for (i, test_file) in ["export_test.go", "client_test.go"].iter().enumerate() {
        let (dir, m) = lib_model(
            &format!("test-methods-{i}"),
            &[
                ("client.go", CLIENT),
                ("server.go", SERVER),
                (
                    test_file,
                    "package lib\n\nfunc (s *Server) Peek() int { return s.n }\n",
                ),
            ],
        );
        let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
        assert_no_separated_methods(&r);
        let part = part_holding(&r, "server.go");
        assert!(part.files.iter().any(|f| f == test_file), "{part:?}");
        assert_eq!(part.name, "server", "a part is named after a source file");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn suggest_joins_types_that_one_test_file_extends() {
    let third =
        "package lib\n\ntype Cache struct{ n int }\n\nfunc (c *Cache) Get() int { return c.n }\n";
    let (dir, m) = lib_model(
        "test-methods-joined",
        &[
            ("cache.go", third),
            ("client.go", CLIENT),
            ("server.go", SERVER),
            (
                "export_test.go",
                "package lib\n\nfunc (s *Server) Peek() {}\n\nfunc (c *Client) Peek() {}\n",
            ),
        ],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    assert_no_separated_methods(&r);
    let part = part_holding(&r, "server.go");
    assert!(part.files.iter().any(|f| f == "client.go"), "{part:?}");
    assert!(!part.files.iter().any(|f| f == "cache.go"), "{part:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_ignores_a_test_double_that_reuses_a_type_name() {
    let (dir, m) = lib_model(
        "test-double",
        &[
            ("client.go", CLIENT),
            ("server.go", SERVER),
            (
                "fake_test.go",
                "package lib_test\n\ntype Server struct{}\n\nfunc (Server) Start() {}\n\ntype Client struct{}\n\nfunc (Client) Dial() {}\n",
            ),
        ],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    assert!(!r.candidates.is_empty(), "{:?}", r.notes);
    let listed = r.candidates[0]
        .partitions
        .iter()
        .any(|p| p.files.iter().any(|f| f == "fake_test.go"));
    assert!(!listed, "{:?}", r.candidates[0].partitions);
    let _ = std::fs::remove_dir_all(dir);
}

const ALPHA: &str = "package lib\n\ntype Alpha struct{ n int }\n\nfunc (a *Alpha) A() {}\n";
const BETA: &str = "package lib\n\ntype Beta struct{ n int }\n\nfunc (b *Beta) B() {}\n";

/// Suggests splits of `alpha.go` + `beta.go` plus `extra`, so there are always two groups.
fn suggest_with(
    tag: &str,
    extra: &[(&str, &str)],
) -> (crate::test_dir::TestDir, ArchModel, suggest::SuggestResult) {
    let mut files = vec![("alpha.go", ALPHA), ("beta.go", BETA)];
    files.extend_from_slice(extra);
    let (dir, m) = lib_model(tag, &files);
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    (dir, m, r)
}

/// `files` share a part in every candidate: several separations used to raise no blocker.
fn assert_same_part(r: &suggest::SuggestResult, files: &[&str]) {
    assert!(!r.candidates.is_empty(), "{:?}", r.notes);
    for c in &r.candidates {
        let holds = |p: &&PartitionSpec| files.iter().all(|f| p.files.iter().any(|g| g == f));
        assert!(
            c.partitions.iter().any(|p| holds(&p)),
            "{files:?} are not together in {}: {:?}",
            c.label,
            c.partitions
        );
    }
}

fn separated(r: &SplitSimResult) -> Vec<&str> {
    r.blockers
        .iter()
        .filter(|b| b.kind == "method_separated_from_receiver_type")
        .map(|b| b.detail.as_str())
        .collect()
}

#[test]
fn suggest_keeps_a_test_only_type_with_its_methods() {
    const TYPE: &str = "package lib\n\ntype fake struct{}\n";
    const RUN: &str = "package lib\n\nfunc (f *fake) Run() {}\n";
    const X_TYPE: &str = "package lib_test\n\ntype fake struct{}\n";
    const X_RUN: &str = "package lib_test\n\nfunc (f *fake) Run() {}\n";
    let cases: [&[(&str, &str)]; 5] = [
        &[("helpers_test.go", TYPE), ("beta_test.go", RUN)],
        &[("alpha_test.go", TYPE), ("beta_test.go", RUN)],
        &[("fakes_test.go", TYPE), ("run_test.go", RUN)],
        &[("helpers_test.go", X_TYPE), ("beta_test.go", X_RUN)],
        &[
            ("helpers_test.go", TYPE),
            ("beta_test.go", RUN),
            ("alpha_test.go", "package lib\n\nfunc (f fake) Stop() {}\n"),
        ],
    ];
    for (i, case) in cases.iter().enumerate() {
        let (dir, _, r) = suggest_with(&format!("test-only-{i}"), case);
        let files: Vec<&str> = case.iter().map(|(f, _)| *f).collect();
        assert_same_part(&r, &files);
        assert_no_separated_methods(&r);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn test_only_group_follows_the_counterpart_of_one_of_its_files() {
    let (dir, _, r) = suggest_with(
        "anchor",
        &[
            ("helpers_test.go", "package lib\n\ntype fake struct{}\n"),
            ("beta_test.go", "package lib\n\nfunc (f *fake) Run() {}\n"),
        ],
    );
    assert_same_part(&r, &["beta.go", "beta_test.go", "helpers_test.go"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_keeps_a_test_only_type_declared_under_two_build_tags() {
    let (dir, _, r) = suggest_with(
        "tagged-fake",
        &[
            (
                "a_test.go",
                "//go:build x\n\npackage lib\n\ntype fake struct{}\n",
            ),
            (
                "b_test.go",
                "//go:build !x\n\npackage lib\n\ntype fake struct{}\n",
            ),
            ("run_test.go", "package lib\n\nfunc (f *fake) Run() {}\n"),
        ],
    );
    assert_same_part(&r, &["a_test.go", "b_test.go", "run_test.go"]);
    assert_no_separated_methods(&r);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_joins_a_source_type_and_a_test_only_type_in_export_test() {
    let (dir, m, r) = suggest_with(
        "export-and-fake",
        &[
            (
                "export_test.go",
                "package lib\n\nfunc (a *Alpha) Peek() {}\n\ntype fake struct{}\n",
            ),
            ("beta_test.go", "package lib\n\nfunc (f *fake) Run() {}\n"),
        ],
    );
    assert_same_part(&r, &["alpha.go", "export_test.go", "beta_test.go"]);
    let split = run_default(
        &m,
        &[
            spec("a", &["alpha.go", "beta_test.go"]),
            spec("b", &["beta.go", "export_test.go"]),
        ],
    );
    assert_eq!(separated(&split).len(), 2, "{:?}", split.blockers);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn explicit_partition_wins_and_separating_a_test_only_type_is_a_blocker() {
    let (dir, m, _) = suggest_with(
        "explicit-fake",
        &[
            ("helpers_test.go", "package lib\n\ntype fake struct{}\n"),
            ("beta_test.go", "package lib\n\nfunc (f *fake) Run() {}\n"),
        ],
    );
    let r = run_default(
        &m,
        &[
            spec("a", &["alpha.go", "helpers_test.go"]),
            spec("b", &["beta.go"]),
        ],
    );
    assert!(r.parts["a"].iter().any(|f| f.ends_with("helpers_test.go")));
    assert!(
        separated(&r).iter().any(|d| d.contains("fake.Run")),
        "{:?}",
        r.blockers
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_does_not_group_by_function_local_types() {
    let (dir, m) = lib_model(
        "local-types",
        &[
            (
                "alpha.go",
                "package lib\n\ntype Alpha struct{}\n\nfunc fa() { type row struct{}; _ = row{} }\n",
            ),
            (
                "beta.go",
                "package lib\n\ntype Beta struct{}\n\nfunc fb() { type row struct{}; _ = row{} }\n",
            ),
            (
                "x_test.go",
                "package lib\n\nfunc tx() { type tc struct{}; _ = tc{} }\n",
            ),
            (
                "y_test.go",
                "package lib\n\nfunc ty() { type tc struct{}; _ = tc{} }\n",
            ),
        ],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    assert!(!r.candidates.is_empty(), "{:?}", r.notes);
    assert_ne!(
        part_holding(&r, "alpha.go").name,
        part_holding(&r, "beta.go").name
    );
    for p in r.candidates.iter().flat_map(|c| &c.partitions) {
        assert!(!p.files.iter().any(|f| f.ends_with("_test.go")), "{p:?}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggest_keeps_parenthesized_receivers_with_their_type() {
    let receivers = [
        "(a (*Alpha))",
        "(a *(Alpha))",
        "(a (Alpha))",
        "(a * /* c */ Alpha)",
        "(a ( /* c */ Alpha))",
    ];
    for (i, receiver) in receivers.iter().enumerate() {
        let body = format!("package lib\n\nfunc {receiver} Paren() {{}}\n");
        let (dir, _, r) = suggest_with(&format!("paren-{i}"), &[("delta.go", &body)]);
        assert_same_part(&r, &["alpha.go", "delta.go"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn suggest_keeps_alias_receivers_with_the_aliased_type_and_the_alias() {
    let (dir, m, r) = suggest_with(
        "alias",
        &[
            ("gamma.go", "package lib\n\ntype G = Alpha\ntype H = G\n"),
            ("delta.go", "package lib\n\nfunc (h *H) Extra() {}\n"),
        ],
    );
    assert_same_part(&r, &["alpha.go", "gamma.go", "delta.go"]);
    assert_no_separated_methods(&r);
    for apart in ["delta.go", "gamma.go"] {
        let together: Vec<&str> = ["alpha.go", "gamma.go", "delta.go"]
            .into_iter()
            .filter(|f| *f != apart)
            .collect();
        let split = run_default(&m, &[spec("a", &together), spec("b", &["beta.go", apart])]);
        assert!(
            !separated(&split).is_empty(),
            "{apart}: {:?}",
            split.blockers
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_alias_no_method_uses_links_nothing() {
    let (dir, _, r) = suggest_with(
        "unused-alias",
        &[(
            "names.go",
            "package lib\n\ntype Name = Alpha\ntype Text = string\n",
        )],
    );
    assert_ne!(
        part_holding(&r, "names.go").name,
        part_holding(&r, "alpha.go").name
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn same_named_external_test_type_causes_no_blocker() {
    for (i, name) in ["aaa_test.go", "zzz_test.go"].iter().enumerate() {
        let (dir, _, r) = suggest_with(
            &format!("xtest-same-name-{i}"),
            &[(
                name,
                "package lib_test\n\ntype Beta struct{ n int }\n\nfunc (b *Beta) Z() int { return b.n }\n",
            )],
        );
        assert_no_separated_methods(&r);
        for c in &r.candidates {
            assert!(c.result.feasible, "{name}: {:?}", c.result.blockers);
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn external_test_methods_stay_with_the_external_test_type_and_keep_the_warning() {
    let (dir, m, r) = suggest_with(
        "xtest-methods",
        &[
            ("h_test.go", "package lib\n\ntype double struct{}\n"),
            ("i_test.go", "package lib_test\n\ntype double struct{}\n"),
            (
                "j_test.go",
                "package lib_test\n\nfunc (d double) Run() {}\n",
            ),
        ],
    );
    assert_same_part(&r, &["i_test.go", "j_test.go"]);
    assert_no_separated_methods(&r);
    let text = suggest::render_text(&r);
    assert!(text.contains("WARNING external test file"), "{text}");
    let split = run_default(
        &m,
        &[
            spec("a", &["alpha.go", "h_test.go", "j_test.go"]),
            spec("b", &["beta.go", "i_test.go"]),
        ],
    );
    let blockers = separated(&split);
    assert!(
        blockers.len() == 1 && blockers[0].contains("i_test.go"),
        "{blockers:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn using_a_test_helper_from_another_part_is_warned() {
    let (dir, m, _) = suggest_with(
        "stranded-helper",
        &[
            ("alpha_test.go", "package lib\n\nfunc use() { helper() }\n"),
            ("beta_test.go", "package lib\n\nfunc helper() {}\n"),
        ],
    );
    let r = run_default(&m, &[spec("a", &["alpha.go"]), spec("b", &["beta.go"])]);
    let warning = r
        .blockers
        .iter()
        .find(|b| b.kind == "test_symbol_used_across_parts")
        .expect("warning");
    assert_eq!(warning.severity, BlockerSeverity::Warning);
    assert!(
        warning.detail.contains("beta_test.go"),
        "{}",
        warning.detail
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unparseable_package_file_abstains_and_names_it() {
    let (dir, m, r) = suggest_with(
        "unparseable",
        &[("broken.go", "package lib\n\nfunc (a *Alpha) Broken( {\n")],
    );
    assert!(r.candidates.is_empty());
    let text = suggest::render_text(&r);
    assert!(
        text.contains("ABSTAINED:") && text.contains("broken.go"),
        "{text}"
    );
    let split = run_default(&m, &[spec("a", &["alpha.go"]), spec("b", &["beta.go"])]);
    assert!(
        split
            .abstained
            .as_deref()
            .is_some_and(|a| a.contains("broken.go")),
        "{:?}",
        split.abstained
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unparseable_file_without_receivers_is_a_warning_not_an_abstention() {
    let (dir, _, r) = suggest_with(
        "unparseable-no-methods",
        &[(
            "broken_test.go",
            "package lib

type row struct{}

func broken( {\n",
        )],
    );
    assert!(r.abstained.is_none(), "{:?}", r.abstained);
    assert!(!r.candidates.is_empty(), "{:?}", r.notes);
    let text = suggest::render_text(&r);
    assert!(
        text.contains("WARNING unparsed_file lib/broken_test.go"),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn skipped_file_with_methods_is_a_blocker_unless_really_generated() {
    let cases = [
        ("// Please do not edit by hand.\n", "unanalyzed_file", false),
        (
            "// Code generated by gen. DO NOT EDIT.\n",
            "generated_file_with_receivers",
            true,
        ),
    ];
    for (i, (header, kind, feasible)) in cases.iter().enumerate() {
        let body = format!("{header}\npackage lib\n\nfunc (a *Alpha) Hidden() {{}}\n");
        let (dir, _, r) = suggest_with(&format!("skipped-{i}"), &[("hidden.go", &body)]);
        let result = &r.candidates[0].result;
        assert!(
            result.blockers.iter().any(|b| b.kind == *kind),
            "{:?}",
            result.blockers
        );
        assert_eq!(result.feasible, *feasible, "{:?}", result.blockers);
        let text = suggest::render_text(&r);
        assert!(text.contains("hidden.go"), "{text}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn methods_of_a_generated_type_stay_together() {
    let (dir, _, r) = suggest_with(
        "generated-type",
        &[
            (
                "zz_generated.go",
                "// Code generated by gen. DO NOT EDIT.\n\npackage lib\n\ntype Gen struct{}\n",
            ),
            ("gen_methods.go", "package lib\n\nfunc (g *Gen) One() {}\n"),
            ("export_test.go", "package lib\n\nfunc (g *Gen) Two() {}\n"),
        ],
    );
    assert_same_part(&r, &["gen_methods.go", "export_test.go"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_generated_header_only_counts_before_the_package_clause() {
    let (dir, _, r) = suggest_with(
        "header-in-string",
        &[(
            "emit.go",
            "package lib\n\nconst header = `\n// Code generated by p. DO NOT EDIT.\n`\n\nfunc (a *Alpha) Header() string { return header }\n",
        )],
    );
    let result = &r.candidates[0].result;
    assert!(!result.feasible, "{:?}", result.blockers);
    assert!(result.blockers.iter().any(|b| b.kind == "unanalyzed_file"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unparsed_file_with_an_unformatted_method_abstains() {
    let (dir, _, r) = suggest_with(
        "unformatted-method",
        &[("n.go", "package lib\n\nfunc(a Alpha) N( {\n")],
    );
    assert!(r.abstained.is_some(), "{:?}", r.candidates);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn listing_an_unparsed_file_does_not_abstain() {
    let (dir, m, _) = suggest_with(
        "listed-unparsed",
        &[("broken.go", "package lib\n\nfunc broken( {\n")],
    );
    let r = run_default(
        &m,
        &[
            spec("a", &["alpha.go", "broken.go"]),
            spec("b", &["beta.go"]),
        ],
    );
    assert!(r.abstained.is_none(), "{:?}", r.abstained);
    assert!(r.blockers.iter().any(|b| b.kind == "unparsed_file"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn gitignored_file_with_methods_is_a_blocker() {
    let (dir, _) = lib_model(
        "gitignored",
        &[
            ("alpha.go", ALPHA),
            ("beta.go", BETA),
            ("local.go", "package lib\n\nfunc (a *Alpha) Local() {}\n"),
        ],
    );
    std::fs::write(dir.join(".gitignore"), "local.go\n").unwrap();
    git(&dir, &["init", "-q"]);
    let r = suggest::suggest(&model(&dir, true), PKG, &SplitSimOpts::default());
    let result = &r.candidates[0].result;
    assert!(!result.feasible, "{:?}", result.blockers);
    assert!(result.blockers.iter().any(|b| b.kind == "unanalyzed_file"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn more_receiver_groups_than_the_part_limit_still_simulate() {
    let files: Vec<(String, String)> = (0..MAX_PARTS + 2)
        .map(|i| {
            (
                format!("t{i:02}.go"),
                format!("package lib\n\ntype T{i} int\n\nfunc (T{i}) M() {{}}\n"),
            )
        })
        .collect();
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(f, s)| (f.as_str(), s.as_str()))
        .collect();
    let (dir, m) = lib_model("many-groups", &refs);
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    let first = &r.candidates[0];
    assert_eq!(first.partitions.len(), MAX_PARTS);
    assert!(
        first.result.abstained.is_none(),
        "{:?}",
        first.result.abstained
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_only_group_anchored_on_a_loose_file_follows_it_in_every_candidate() {
    let (dir, _, r) = suggest_with(
        "loose-anchor",
        &[
            ("gamma.go", "package lib\n\ntype Gamma struct{}\n"),
            ("util.go", "package lib\n\nfunc Util() {}\n"),
            ("helpers_test.go", "package lib\n\ntype fake struct{}\n"),
            ("util_test.go", "package lib\n\nfunc (f *fake) Run() {}\n"),
        ],
    );
    assert_eq!(r.candidates.len(), 3);
    assert_same_part(&r, &["util.go", "util_test.go", "helpers_test.go"]);
    assert_eq!(part_holding(&r, "util.go").name, "helpers");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_part_holding_only_a_skipped_file_abstains() {
    let (dir, m, _) = suggest_with(
        "empty-part",
        &[("broken.go", "package lib\n\nfunc broken( {\n")],
    );
    let r = run_default(
        &m,
        &[
            spec("a", &["alpha.go", "beta.go"]),
            spec("b", &["broken.go"]),
        ],
    );
    assert!(
        r.abstained.as_deref().is_some_and(|a| a.contains("part b")),
        "{:?}",
        r.abstained
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn skipped_file_with_a_self_contained_type_is_not_a_blocker() {
    let (dir, _, r) = suggest_with(
        "self-contained",
        &[(
            "debug.go",
            "// Please do not edit by hand.\n\npackage lib\n\ntype dbg struct{}\n\nfunc (dbg) Do() {}\n",
        )],
    );
    let result = &r.candidates[0].result;
    assert!(result.feasible, "{:?}", result.blockers);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn skipped_siblings_that_go_would_not_build_here_raise_nothing() {
    const METHOD: &str = "package lib\n\nfunc (a *Alpha) Hidden() {}\n";
    const OTHER: &str = "package other\n\nfunc (a *Alpha) Hidden() {}\n";
    let go_build = format!("//go:build ignore\n\n{METHOD}");
    let plus_build = format!("// +build ignore\n\n{METHOD}");
    // (case, excluded file, its body)
    let cases = [
        ("go-build-ignore", "hidden.go", go_build.as_str()),
        ("plus-build-ignore", "hidden.go", plus_build.as_str()),
        ("other-package", "hidden.go", OTHER),
        ("underscore-name", "_hidden.go", METHOD),
        ("dot-name", ".hidden.go", METHOD),
    ];
    for (case, name, body) in cases {
        // Written after the model is built, so each is a sibling the model doesn't list.
        let (dir, m) = lib_model(case, &[("alpha.go", ALPHA), ("beta.go", BETA)]);
        std::fs::write(dir.join("lib").join(name), body).unwrap();
        let found = skipped::inspect(&m, PKG).unwrap();
        assert!(found.is_empty(), "{case}: {found:?}");

        // Control: without the excluding feature the same sibling is a blocker.
        std::fs::remove_file(dir.join("lib").join(name)).unwrap();
        std::fs::write(dir.join("lib/hidden.go"), METHOD).unwrap();
        let found = skipped::inspect(&m, PKG).unwrap();
        assert_eq!(found.len(), 1, "{case}: {found:?}");
        assert_eq!(found[0].kind, "unanalyzed_file", "{case}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn assert_only_unreadable_warning(m: &ArchModel, file: &str) {
    let found = skipped::inspect(m, PKG).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        (found[0].kind.as_str(), found[0].severity),
        ("unreadable_file", BlockerSeverity::Warning)
    );
    assert_eq!(found[0].file.as_deref(), Some(file));
}

#[test]
fn oversized_sibling_is_an_unreadable_file_warning() {
    let (dir, m) = lib_model("oversized-sibling", &[("alpha.go", ALPHA)]);
    let big = std::fs::File::create(dir.join("lib/big.go")).unwrap();
    big.set_len(MAX_SOURCE_BYTES + 1).unwrap();
    assert_only_unreadable_warning(&m, "lib/big.go");
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn sibling_linking_outside_the_root_is_an_unreadable_file_warning() {
    let (dir, m) = lib_model("outside-link", &[("alpha.go", ALPHA)]);
    let outside = dir.with_extension("outside.go");
    std::fs::write(&outside, "package lib\n\nfunc (a *Alpha) Out() {}\n").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("lib/link.go")).unwrap();
    assert_only_unreadable_warning(&m, "lib/link.go");
    let _ = std::fs::remove_file(outside);
    let _ = std::fs::remove_dir_all(dir);
}

/// For a file that fails to parse, a `type (` block or a declaration of a type that has methods
/// elsewhere may tie it to the split; any other type does not. The leading broken `func` keeps
/// the parser from recovering the declarations, so only the line match can see them.
#[test]
fn unparsed_file_abstains_only_for_a_type_block_or_a_receiver_type() {
    let cases = [
        ("block", "type (\n\trow int\n)\n", true),
        ("indented-block", "  type (\n\trow int\n)\n", false),
        ("receiver-type", "type Alpha struct{}\n", true),
        ("unrelated-type", "type row struct{}\n", false),
    ];
    for (case, decl, abstains) in cases {
        let body = format!("package lib\n\nfunc broken( {{\n{decl}");
        let (dir, m, r) = suggest_with(&format!("unparsed-{case}"), &[("broken.go", &body)]);
        assert!(
            m.pruning
                .files_with_parse_errors
                .iter()
                .any(|f| f.ends_with("broken.go")),
            "{case}: fixture must fail to parse"
        );
        if abstains {
            assert!(
                r.abstained
                    .as_deref()
                    .is_some_and(|a| a.contains("broken.go")),
                "{case}: {:?}",
                r.abstained
            );
        } else {
            assert!(r.abstained.is_none(), "{case}: {:?}", r.abstained);
            let found = skipped::inspect(&m, PKG).unwrap();
            assert_eq!(found.len(), 1, "{case}: {found:?}");
            assert_eq!(found[0].kind, "unparsed_file", "{case}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn suggest_abstains_when_a_package_file_cannot_be_read() {
    let (dir, m) = lib_model(
        "unreadable-member",
        &[("alpha.go", ALPHA), ("beta.go", BETA)],
    );
    let grown = std::fs::OpenOptions::new()
        .write(true)
        .open(dir.join("lib/beta.go"))
        .unwrap();
    grown.set_len(MAX_SOURCE_BYTES + 1).unwrap();
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    assert!(r.candidates.is_empty());
    assert_eq!(
        r.abstained.as_deref(),
        Some("could not read source files: lib/beta.go")
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A method on `Alpha` behind a "do not edit" line, which the model skips.
const SKIPPED_METHOD: &str = "// Please do not edit by hand.\n\npackage lib\n\n";

#[test]
fn skipped_files_are_listed_in_notes_when_there_is_nothing_to_split() {
    let hidden = format!("{SKIPPED_METHOD}func (a *Alpha) Hidden() {{}}\n");
    let (dir, m) = lib_model(
        "cohesive-skipped",
        &[("alpha.go", ALPHA), ("hidden.go", &hidden)],
    );
    let r = suggest::suggest(&m, PKG, &SplitSimOpts::default());
    assert!(r.candidates.is_empty());
    assert!(
        r.notes
            .iter()
            .any(|n| n.starts_with("BLOCKER unanalyzed_file lib/hidden.go")),
        "{:?}",
        r.notes
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn each_candidate_lists_at_most_five_blockers_and_counts_the_rest() {
    let files: Vec<(String, String)> = (0..7)
        .map(|i| {
            (
                format!("hidden{i}.go"),
                format!("{SKIPPED_METHOD}func (a *Alpha) H{i}() {{}}\n"),
            )
        })
        .collect();
    let extra: Vec<(&str, &str)> = files
        .iter()
        .map(|(f, s)| (f.as_str(), s.as_str()))
        .collect();
    let (dir, _, r) = suggest_with("capped-details", &extra);
    assert_eq!(r.candidates.len(), 1);
    let text = suggest::render_text(&r);
    assert_eq!(
        text.matches("  BLOCKER unanalyzed_file").count(),
        5,
        "{text}"
    );
    assert!(text.contains("\n  (+2 more)\n"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn suggested_partition_flags_quote_a_hostile_file_name() {
    let (dir, _, r) = suggest_with(
        "hostile-name",
        &[("b;id;$(id).go", "package lib\n\ntype Evil struct{}\n")],
    );
    let text = suggest::render_text(&r);
    assert!(
        text.contains("--partition 'b;id;$(id)=b;id;$(id).go'"),
        "{text}"
    );
    assert!(text.contains("--partition alpha=alpha.go"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_method_may_join_any_build_variant_of_its_type() {
    let (dir, m) = lib_model(
        "variant-parts",
        &[
            ("a.go", "//go:build x\n\npackage lib\n\ntype T struct{}\n"),
            ("b.go", "//go:build !x\n\npackage lib\n\ntype T struct{}\n"),
            ("run.go", "package lib\n\nfunc (t *T) Run() {}\n"),
            ("other.go", "package lib\n\nfunc Other() {}\n"),
        ],
    );
    // `run.go` shares a part with the second-sorted variant, so "first declaration only" fails.
    let with_variant = run_default(
        &m,
        &[
            spec("p", &["a.go", "other.go"]),
            spec("q", &["b.go", "run.go"]),
        ],
    );
    assert!(
        with_variant.abstained.is_none(),
        "{:?}",
        with_variant.abstained
    );
    assert!(
        separated(&with_variant).is_empty(),
        "{:?}",
        with_variant.blockers
    );
    let third = run_default(
        &m,
        &[
            spec("p", &["a.go", "other.go"]),
            spec("q", &["b.go"]),
            spec("r", &["run.go"]),
        ],
    );
    assert_eq!(separated(&third).len(), 1, "{:?}", third.blockers);
    let _ = std::fs::remove_dir_all(dir);
}
