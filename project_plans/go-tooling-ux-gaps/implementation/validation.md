# Validation Plan: go-tooling-ux-gaps

**Date**: 2026-12-08

## Happy Path Scenario

Given a kibitzer installation on a Go repository with a multi-file package containing `server.go`, `server_test.go`, `client.go`, and `client_test.go`, when the user runs `architecture split-sim --partition core=server.go --partition helpers=client.go`, then the result is a non-abstained `SplitSimResult` with `server_test.go` auto-assigned to `core`, `client_test.go` auto-assigned to `helpers`, cycle edges truncated to 20 symbols each, and `kibitzer --version` prints `kibitzer X.Y.Z` and exits 0.

---

## Requirement → Test Mapping

| Requirement | Test File | Test Name | Type | Scenario |
|-------------|-----------|-----------|------|----------|
| AC-1: `_test.go` auto-assigned to source counterpart's part | `src/split_sim/mod.rs` | `assign_should_auto_assign_test_file_when_source_file_is_assigned` | Unit | `a.go` in `core`, `a_test.go` auto-assigned to `core`, appears in `result.parts["core"]` |
| AC-1: `_test.go` auto-assigned to source counterpart's part | `src/split_sim/mod.rs` | `assign_should_not_auto_assign_test_file_when_source_file_is_absent` | Unit | `orphan_test.go` with no `orphan.go` in package — no silent drop, falls to coverage.notes |
| AC-1: `_test.go` auto-assigned to source counterpart's part | `tests/split_sim_integration.rs` | `split_sim_assigns_test_file_to_matching_source_part_in_real_model` | Integration | `ArchModel` built from fixture package; `assign()` stem-matches `a_test.go` → `core` |
| AC-2: Explicit `--partition` overrides auto-assignment | `src/split_sim/mod.rs` | `assign_should_honor_explicit_partition_when_test_file_explicitly_assigned` | Unit | `--partition helpers=a_test.go`, `a.go` in `core` → `a_test.go` stays in `helpers` |
| AC-2: Explicit `--partition` overrides auto-assignment | `src/split_sim/mod.rs` | `assign_should_not_override_explicit_assignment_with_stem_match` | Unit | Explicit partition spec already contains `a_test.go`; auto-assign pass must not overwrite it |
| AC-2: Explicit `--partition` overrides auto-assignment | `tests/split_sim_integration.rs` | `split_sim_explicit_partition_beats_auto_assign_in_full_run` | Integration | Full `run()` via `ArchModel`; `--partition helpers=a_test.go` overrides stem-match of `a.go → core` |
| AC-3: Orphan `_test.go` with no source file noted in `coverage.notes` | `src/split_sim/mod.rs` | `assign_should_note_orphan_test_file_in_coverage_notes` | Unit | `orphan_integration_test.go` with no `orphan.go` → `SplitSimResult.coverage.notes` contains warning |
| AC-3: Orphan `_test.go` with no source file noted in `coverage.notes` | `src/split_sim/mod.rs` | `assign_should_still_produce_result_when_only_orphan_test_files_unassigned` | Unit | Orphan test-only files must not cause `Err` return; result is `Ok` with note |
| AC-3: Orphan `_test.go` with no source file noted in `coverage.notes` | `tests/split_sim_integration.rs` | `split_sim_orphan_test_file_emits_coverage_note_not_abstain` | Integration | `ArchModel` with `foo_integration_test.go` and no `foo.go`; `result.abstained` is `None` |
| AC-4: No abstain when only unassigned files are `_test.go` | `src/split_sim/mod.rs` | `assign_should_not_abstain_when_only_test_files_are_unassigned` | Unit | All non-test files assigned; several `_test.go` left unassigned → `result.abstained` is `None` |
| AC-4: No abstain when only unassigned files are `_test.go` | `src/split_sim/mod.rs` | `assign_should_abstain_when_non_test_source_file_is_unassigned` | Unit | `b.go` unassigned alongside `b_test.go` → `result.abstained` is `Some(_)` (source file still triggers abstain) |
| AC-4: No abstain when only unassigned files are `_test.go` | `tests/split_sim_integration.rs` | `split_sim_full_run_does_not_abstain_with_unassigned_test_files_only` | Integration | `ArchModel` with 3 non-test files all in partitions plus 2 unassigned `_test.go`; run succeeds |
| AC-5: `--suggest` produces at least one candidate partition | `src/split_sim/mod.rs` | `suggest_should_return_at_least_one_candidate_when_multiple_receiver_types_exist` | Unit | Package with `Server` and `Client` receiver types → `suggest()` returns `len >= 1` |
| AC-5: `--suggest` produces at least one candidate partition | `src/split_sim/mod.rs` | `suggest_should_return_note_not_candidates_when_package_has_single_receiver_type` | Unit | All symbols on one receiver type → `suggest()` returns `Err` with note text |
| AC-5: `--suggest` produces at least one candidate partition | `tests/split_sim_integration.rs` | `split_sim_suggest_produces_candidate_on_real_multi_receiver_package` | Integration | `ArchModel` built from `testdata/multi_receiver_pkg/`; `suggest()` returns `>= 1` `PartitionSpec` |
| AC-6: Suggested partition avoids `method_separated_from_receiver_type` blockers | `src/split_sim/mod.rs` | `suggest_should_keep_receiver_type_with_its_methods_in_same_part` | Unit | Receiver-type split assigns all `Server` methods to one part; zero `method_separated_from_receiver_type` blockers |
| AC-6: Suggested partition avoids `method_separated_from_receiver_type` blockers | `src/split_sim/mod.rs` | `suggest_candidate_has_zero_receiver_separation_blockers_when_well_clustered` | Unit | Each `PartitionSpec` from `suggest()` groups receiver + methods; `run()` blocker list excludes `method_separated_from_receiver_type` |
| AC-6: Suggested partition avoids `method_separated_from_receiver_type` blockers | `tests/split_sim_integration.rs` | `split_sim_suggest_candidate_passes_feasibility_without_receiver_blocker` | Integration | `run()` on each candidate from `suggest()`; none produce `method_separated_from_receiver_type` blocker |
| AC-7: `--suggest` output includes feasibility pre-check for each candidate | `src/split_sim/mod.rs` | `suggest_should_include_feasibility_result_for_each_candidate` | Unit | Each element returned by `suggest()` is paired with a `SplitSimResult` from `run()` |
| AC-7: `--suggest` output includes feasibility pre-check for each candidate | `src/split_sim/mod.rs` | `suggest_feasibility_check_reports_blocker_when_cycle_exists_in_candidate` | Unit | Synthetic candidate with known cycle → `SplitSimResult.blockers` non-empty for that candidate |
| AC-7: `--suggest` output includes feasibility pre-check for each candidate | `tests/split_sim_integration.rs` | `split_sim_suggest_runs_full_cycle_analysis_per_candidate` | Integration | `ArchModel` for package with known cross-part cycle; at least one candidate's feasibility block names the cycle |
| AC-8: Large packages get file-level fallback rather than empty message | `src/go_package_focus.rs` | `too_large_report_should_emit_cluster_groups_when_multiple_receiver_clusters_exist` | Unit | 90-node package, 2 receiver clusters → report message contains `"file-level grouping suggests"` |
| AC-8: Large packages get file-level fallback rather than empty message | `src/go_package_focus.rs` | `too_large_report_should_emit_no_split_suggestion_when_all_symbols_share_one_receiver` | Unit | 90-node package, all symbols same receiver → message does NOT contain cluster suggestion |
| AC-8: Large packages get file-level fallback rather than empty message | `tests/go_package_focus_integration.rs` | `go_package_focus_large_package_emits_cluster_report_not_empty_informational` | Integration | `ArchModel` for fixture package with 65 type nodes; `check()` output contains cluster grouping |
| AC-9: `MAX_TYPE_NODES` configurable | `src/go_package_focus.rs` | `check_should_not_trigger_fallback_when_node_count_below_configured_cap` | Unit | Config override `max_type_nodes: 80`, package has 70 nodes → no fallback report |
| AC-9: `MAX_TYPE_NODES` configurable | `src/go_package_focus.rs` | `check_should_use_default_cap_when_no_config_override_present` | Unit | No override in config, package has 65 nodes → fallback triggers at default 60 |
| AC-9: `MAX_TYPE_NODES` configurable | `tests/go_package_focus_integration.rs` | `go_package_focus_respects_max_type_nodes_from_inspect_json` | Integration | Fixture `.kibitzer/inspect.json` with `"max_type_nodes": 80`; 70-node package does not get fallback |
| AC-10: Fallback documented in `docs/go-package-focus.md` | `tests/docs_coverage.rs` | `docs_should_mention_large_package_fallback_in_go_package_focus_doc` | Unit | Assert `docs/go-package-focus.md` contains `"MAX_TYPE_NODES"` or `"file-level grouping"` |
| AC-10: Fallback documented in `docs/go-package-focus.md` | `tests/docs_coverage.rs` | `docs_should_describe_configurable_max_type_nodes_in_go_package_focus_doc` | Unit | Assert doc mentions configurable threshold or `.kibitzer/inspect.json` override |
| AC-11: Cycle edge prints at most 10 symbols plus `(+N more)` when truncated | `src/split_sim/sections.rs` | `cycle_edge_should_cap_symbols_to_max_ref_sites_and_append_overflow_count` | Unit | 15-symbol edge, `max_ref_sites = 10` → `symbols.len() == 10` and text contains `(+5 more)` |
| AC-11: Cycle edge prints at most 10 symbols plus `(+N more)` when truncated | `src/split_sim/sections.rs` | `cycle_edge_should_not_add_overflow_marker_when_symbol_count_at_or_below_cap` | Unit | 8 symbols, `max_ref_sites = 10` → no `(+N more)` in rendered output |
| AC-12: `--max-ref-sites N` flag is threaded through CLI | `tests/cli_integration.rs` | `cli_should_pass_max_ref_sites_flag_to_split_sim_opts` | Unit | `SplitSimOpts` constructed from CLI args with `--max-ref-sites 5` → `opts.max_ref_sites == 5` |
| AC-12: `--max-ref-sites N` flag is threaded through CLI | `tests/cli_integration.rs` | `cli_should_reject_non_numeric_max_ref_sites_flag` | Unit | `--max-ref-sites abc` → clap parse error, non-zero exit |
| AC-12: `--max-ref-sites N` flag is threaded through CLI | `tests/cli_integration.rs` | `cli_max_ref_sites_flag_produces_truncated_cycle_output_in_full_run` | Integration | End-to-end `cargo run -- architecture split-sim --max-ref-sites 3`; cycle output has ≤ 3 symbols per edge |
| AC-13: Symbol list capped to `max_ref_sites` | `src/split_sim/sections.rs` | `capped_should_truncate_symbol_list_to_max_ref_sites_in_cycle_edge` | Unit | 25 symbols constructed, default `max_ref_sites = 20` → `symbols.len() == 20` |
| AC-13: Symbol list capped to `max_ref_sites` | `src/split_sim/sections.rs` | `capped_should_preserve_all_symbols_when_count_below_cap` | Unit | 5 symbols, `max_ref_sites = 20` → `symbols.len() == 5`, no truncation |
| AC-14: `go-package-size-hook` registered in `default_checks()`, runs in hook mode | `src/checkers/go_package_size_hook.rs` | `go_package_size_hook_should_emit_finding_when_package_exceeds_lines_threshold` | Unit | Synthetic 2,500-line package, default threshold 2,000 → one `CheckResult` finding at `Informational` |
| AC-14: `go-package-size-hook` registered in `default_checks()`, runs in hook mode | `src/checkers/go_package_size_hook.rs` | `go_package_size_hook_should_not_emit_finding_when_package_is_below_threshold` | Unit | 1,500-line package → empty `Vec<CheckResult>` |
| AC-14: `go-package-size-hook` registered in `default_checks()`, runs in hook mode | `tests/hook_integration.rs` | `hook_mode_invokes_go_package_size_hook_checker_on_go_file_save` | Integration | Synthetic PostToolUse event for `service.go` in 2,500-line fixture dir; `default_checks()` pipeline emits finding |
| AC-15: Check configurable via `.kibitzer/inspect.json` | `src/checkers/go_package_size_hook.rs` | `go_package_size_hook_should_use_config_override_for_lines_threshold` | Unit | `CheckConfig` with `lines = 3000`; 2,500-line package → no finding |
| AC-15: Check configurable via `.kibitzer/inspect.json` | `src/checkers/go_package_size_hook.rs` | `go_package_size_hook_should_validate_config_keys_lines_files_type_nodes` | Unit | Config with unknown key → finding still emits (unknown keys are ignored, not errors) |
| AC-15: Check configurable via `.kibitzer/inspect.json` | `tests/hook_integration.rs` | `hook_mode_respects_inspect_json_lines_override_for_go_package_size` | Integration | `.kibitzer/inspect.json` with `"lines": 3000`; 2,500-line package → no finding from hook |
| AC-16: Check fires at most once per package per hook invocation | `src/checkers/go_package_size_hook.rs` | `go_package_size_hook_should_emit_exactly_one_finding_per_invocation_per_file` | Unit | Single `check(file, source, config)` call → at most one `CheckResult` returned (not one per sibling file) |
| AC-16: Check fires at most once per package per hook invocation | `src/checkers/go_package_size_hook.rs` | `go_package_size_hook_should_skip_test_files_to_avoid_double_counting` | Unit | `check()` called on `service_test.go` → empty `Vec<CheckResult>` returned |
| AC-16: Check fires at most once per package per hook invocation | `tests/hook_integration.rs` | `hook_mode_emits_one_finding_per_saved_file_not_per_package_sibling` | Integration | 3-file package; PostToolUse fires for `a.go` → exactly 1 finding, not 3 |
| AC-17: `--exclude-tests` excludes `_test.go` files from hotspot results | `src/hotspots.rs` | `analyze_should_exclude_test_files_when_exclude_tests_flag_set` | Unit | Hotspot list containing `service_test.go`; `exclude_tests = true` → result does not contain `service_test.go` |
| AC-17: `--exclude-tests` excludes `_test.go` files from hotspot results | `src/hotspots.rs` | `analyze_should_include_test_files_when_exclude_tests_not_set` | Unit | Same list; `exclude_tests = false` → `service_test.go` present in results |
| AC-17: `--exclude-tests` excludes `_test.go` files from hotspot results | `tests/hotspot_integration.rs` | `hotspots_exclude_tests_removes_all_test_go_files_in_full_analysis` | Integration | `analyze()` on fixture repo containing `_test.go` files; `--exclude-tests` → none in output |
| AC-18: `--exclude-glob <pattern>` excludes matching files | `src/hotspots.rs` | `analyze_should_exclude_files_matching_glob_pattern` | Unit | `exclude_globs = ["vendor/**"]`; `vendor/dep.go` present → not in result |
| AC-18: `--exclude-glob <pattern>` excludes matching files | `src/hotspots.rs` | `analyze_should_not_exclude_files_when_glob_does_not_match` | Unit | `exclude_globs = ["vendor/**"]`; `src/server.go` → still in result |
| AC-18: `--exclude-glob <pattern>` excludes matching files | `tests/hotspot_integration.rs` | `hotspots_exclude_glob_removes_matching_files_in_full_analysis` | Integration | `analyze()` with `--exclude-glob 'generated/**'`; generated files absent from output |
| AC-19: Without `--exclude-tests`, behavior unchanged | `src/hotspots.rs` | `analyze_should_include_test_files_by_default_matching_prior_behavior` | Unit | `analyze()` with no exclude flags and a list containing `_test.go` → `_test.go` files present in results |
| AC-19: Without `--exclude-tests`, behavior unchanged | `src/hotspots.rs` | `analyze_should_not_change_non_test_file_scores_when_exclude_tests_set` | Unit | `exclude_tests = true`; non-test file scores are identical to `exclude_tests = false` run |
| AC-20: `kibitzer --version` prints version string, exits 0 | `tests/version.rs` | `version_flag_should_print_version_string_and_exit_zero` | Unit | Assert output of `--version` contains `env!("CARGO_PKG_VERSION")` |
| AC-20: `kibitzer --version` prints version string, exits 0 | `tests/version.rs` | `version_flag_should_not_exit_nonzero_when_invoked_alone` | Unit | `kibitzer --version` → `ExitCode::SUCCESS` |
| AC-20: `kibitzer --version` prints version string, exits 0 | `tests/cli_integration.rs` | `cli_version_flag_produces_correct_output_in_process_run` | Integration | `std::process::Command::new("kibitzer").arg("--version")` → stdout contains crate version, status 0 |
| AC-21: `kibitzer version` subcommand works | `tests/version.rs` | `version_subcommand_should_print_same_version_string_as_flag` | Unit | `kibitzer version` output equals `kibitzer --version` output |
| AC-21: `kibitzer version` subcommand works | `tests/version.rs` | `version_subcommand_should_exit_zero` | Unit | `Command::Version` match arm returns `ExitCode::SUCCESS` |
| AC-21: `kibitzer version` subcommand works | `tests/cli_integration.rs` | `cli_version_subcommand_produces_same_output_as_version_flag` | Integration | `std::process::Command::new("kibitzer").arg("version")` → same stdout as `--version`, status 0 |
| AC-22: Version output is machine-parseable (`kibitzer X.Y.Z`) | `tests/version.rs` | `version_output_should_match_machine_parseable_format` | Unit | Assert output matches regex `^kibitzer \d+\.\d+\.\d+` |
| AC-22: Version output is machine-parseable (`kibitzer X.Y.Z`) | `tests/version.rs` | `version_output_should_not_include_extra_whitespace_or_trailing_newline_issues` | Unit | Trimmed output exactly equals `kibitzer X.Y.Z` with no additional tokens |

---

## UX Acceptance Tests

N/A — no design/ux.md; this is a pure CLI tool.

---

## Migration Tests

N/A — no schema or data changes (all additions are new fields or new CLI flags with no existing-output regressions).

---

## Test Stack

- **Unit**: Rust built-in `#[test]` with `assert_eq!` / `assert!`; fixture structs constructed inline; no external test runner needed
- **Integration**: Rust `#[test]` in `tests/` crate-level files; uses `tempdir` for filesystem fixtures and `std::process::Command` for CLI process invocations; `ArchModel` built from curated fixture packages under `testdata/`
- **E2E / UX**: N/A

---

## Coverage Targets and How to Measure

| Stack | Coverage command | Target |
|---|---|---|
| Rust | `cargo tarpaulin --out Stdout` | ≥80% line |

- All public service methods for each gap: happy path + error paths covered (see table above).
- All external integrations (file I/O, `ArchModel` construction, CLI process): at least one integration test per AC involving a data store.
- UX acceptance criteria: N/A.
- Backtest is required (not counted as tests above) for Gaps 1, 2, 3, and 5 before each lands — see `docs/backtesting.md` and the per-story backtest steps in `plan.md`.

---

## Test Count Summary

| Type | Count |
|------|-------|
| Unit — happy path | 22 |
| Unit — error path | 22 |
| Integration | 20 |
| UX acceptance | 0 (N/A) |
| Migration | 0 (N/A) |
| **Total** | **64** |

Requirements coverage: 22/22 ACs — each AC has at least 2 unit tests; ACs involving a data store or CLI invocation have 1 additional integration test.
