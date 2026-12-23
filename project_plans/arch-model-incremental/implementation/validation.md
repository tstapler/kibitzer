# Validation Plan: arch-model-incremental

**Date**: 2026-12-22
**Complexity**: 3 (system design). No `design/ux.md` exists (infrastructure), so there is no UX acceptance section.
**Inputs**: [requirements.md](../requirements.md), [plan.md](plan.md), ADR-001..004 under [../decisions/](../decisions/). Test names use the plan's Domain Glossary (`FileFacts`, `ModelState`, `ArchQuery`, `ArchAnswer`, `SkipReason`, `RebuildReason`, `CanonicalModel`, `MutationOp`, `NameSidecar`, `EdgeIndex`, `PathOrder`).

## Happy Path Scenario
Given a warm resident `ModelState` for a Go repo built from a clean tree (baseline: from-scratch build per process, 0.5 s ripgrep, 52 s kubernetes), when the agent writes one file and the PostToolUse hook sends `ArchQuery`, then the daemon re-parses only that file, answers within the SLO (end to end on the hook process p95 <= 300 ms, daemon-side component p95 <= 200 ms), the resulting model equals a from-scratch `build_model` of the same tree (`CanonicalModel` diff empty, both `include_private` values), and the selected cross-file check reports the misplaced symbol naming the other file and reference count.

## Where the tests can live (verified against the tree)
Existing layout, checked with `ls` on 2026-12-22:
- Inline `#[cfg(test)] mod tests` in the modules the plan edits: `src/arch_model.rs:1377`, `src/import_graph.rs:1520`, `src/feature_envy.rs:364`, `src/config.rs:1380`, `src/hook.rs:311`, `src/cache.rs:281`, `src/daemon.rs:834,857,913,1079,1276`; `src/scip_overlay.rs:480` points at a `src/scip_overlay/` test directory.
- Integration tests under `tests/`: `tests/daemon_spawn.rs` (daemon spawn model for `ArchQuery` and protocol tests), `tests/hook_contract.rs` (hook model for hook-path replay), `tests/mcp_socket.rs`, `tests/go_cli.rs`.
- Existing scripts to model on: `scripts/fan-in-out-backtest.sh` (baseline worktree vs head), `scripts/clone-backtest-repos.sh`, `scripts/backtest-triage.py` (with `scripts/test_backtest_triage.py`), `scripts/corpus-config.json`; `kibitzer check backtest` is wired in `src/main.rs` (`mod backtest`, `src/backtest.rs`; docs `docs/backtesting.md`).
- New files named by the plan (do not exist yet; created by the stories cited): `src/file_facts.rs`, `src/arch_assemble.rs`, `src/arch_state.rs`, `src/arch_resident.rs`, `src/edge_index.rs`, `src/arch_model_oracle.rs` (test-only), `testdata/arch-oracle/{go,ts,rust}/`, `scripts/arch-model-backtest.sh`, `scripts/arch-oracle-replay.sh`. New integration test files proposed here: `tests/arch_query_daemon.rs` and `tests/arch_hook_path.rs`.
- Names below use `snake_case` `subject_should_X_when_Y`. `oracle` tests are all named `oracle_*` so `cargo test oracle` selects them (plan Story 2.1.1).

## Requirement IDs
Derived from requirements.md: SM-1..SM-5 (Success Metrics, in order; SM-3 is conditional on Story 5.0.1, SM-5 is the value metric), S-1..S-8 (In Scope bullets, in order; the Stop-hook fix was removed from In Scope and is context only, see "Context checks"), C-1..C-3 (Constraints: no-config/opt-out, backtest-before-landing, SCIP stays precomputed and never runs an indexer), N-1 (performance SLO), N-2 (scalability and bounded resident memory), N-3 (security: local trust boundary), O-1 (Observability), R-1 (Risk Control). Total 21.

| ID | Requirement |
|---|---|
| SM-1 | Per-write lookup within the SLO, measured end to end on the hook process (working p95 300 ms, daemon-side component 200 ms; re-fixed by Story 1.3.1) on ripgrep and servo when warm; update cost proportional to the edited file |
| SM-2 | Incremental model identical to a from-scratch build on the corpus (ripgrep, servo, deno, kubernetes, stapler-squad): same symbols, edges, `source`; any difference is a blocker |
| SM-3 | Conditional on Story 5.0.1: at least one cross-file architecture check runs from the hook path with held-out FP one-sided 95% upper bound <= 30% (n >= 32) and <= 1 finding per 50 edits; if none clears, reported unmet and the pivot (default OFF, relabelled claim) applies |
| SM-4 | No regression in existing checks or full-export time on the corpus, within the +5 percent wall/RSS tolerance and the Story 2.2.3 `PathOrder` output change recorded as an owner-accepted-pending deviation (requirements.md Success Metrics; owner has NOT yet signed off, gate is implement then ask) |
| SM-5 | Value: share of emitted findings acted on (next edit to the flagged file moves or changes the flagged symbol), measured in the Story 5.4.1 replay; problem-statement falsifier count from Story 1.5.1 |
| S-1 | Profile of build time plus permanent env-gated `KIBITZER_ARCH_TIMING` output |
| S-2 | Single parse per file in the full build via the `FileFacts` seam |
| S-3 | Protocol-version field in the daemon handshake; bounded warm-up (size estimate, concurrency cap) |
| S-4 | Promote `feature_envy`'s `EdgeIndex` to a shared index; no change to other checks, MCP or LSP |
| S-5 | Per-file incremental update of `ArchModel` and a model resident in the daemon across hook invocations |
| S-6 | SCIP overlay edges under incremental updates (stale-file rule) |
| S-7 | One architecture check run from the hook using references across files |
| S-8 | Equivalence test: incremental result equals a full rebuild |
| C-1 | Works with no `.kibitzer/inspect.json`; ships on by default with an opt-out key |
| C-2 | Backtest before landing: before/after against the pre-change build, `kibitzer check backtest`, corpus run |
| C-3 | Kibitzer never runs an indexer or the user's build; files modified after the SCIP index keep heuristic edges |
| N-1 | Performance SLO: per-write update plus lookup under the hook budget (SLO end to end on the hook process p95 300 ms with daemon-side component p95 200 ms; abort deadline 500 ms) |
| N-2 | Scalability: kubernetes (3.3 GB peak) must not get worse; resident daemon memory bounded and reported |
| N-3 | Security: `ArchQuery` socket ownership/mode check, `repo_root`/path scoping inside the worktree (no symlink escape), marker file location and mode, bounded slot count |
| O-1 | Observability: per-write log, equivalence-failure counter, hook latency percentiles in `kibitzer status` |
| R-1 | Risk control: opt-out key, default on only after the equivalence backtest passes, divergence falls back to full rebuild and logs |

## Requirement -> Test Mapping

Type column: Unit, Unit-err (error path), Integration. Test file paths marked (new) are created by the cited story.

### SM-1 Per-write latency
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| SM-1 | `src/arch_state.rs` (new, Story 3.1.1) tests | `apply_file_change_should_report_names_dirty_empty_and_one_file_reparsed_when_body_only_edit` | Unit | Happy path: body edit re-parses 1 file, no `DirtyNames` |
| SM-1 | `src/arch_resident.rs` (new, Story 4.2.1) tests | `arch_query_should_return_deadline_exceeded_when_hook_deadline_ms_is_1` | Unit-err | Error path: deadline 1 ms on ripgrep `crates/core/flags/defs.rs` gives `Skipped(DeadlineExceeded)` |
| SM-1 | `src/arch_model_oracle.rs` (new, Story 2.1.1e) `oracle_hook_path_replay_*`, driven by `scripts/arch-oracle-replay.sh --hook-path` | `oracle_hook_path_replay_should_report_p95_update_at_most_200ms_on_ripgrep_and_servo` | Integration | Warm ripgrep and servo, typical file and largest file; p95 <= 200 ms (Story 3.4.1), numbers next to full-build wall time |
| SM-1 | `scripts/arch-oracle-replay.sh --hook-path` through the real `kibitzer hook` binary (Story 1.3.1 gate, Story 6.2.1) | `hook_e2e_p95_should_be_at_most_300ms_and_report_daemon_side_component_separately_when_100_edits_replay_on_ripgrep` | Integration | The SLO is end to end on the hook process (spawn, connect, handshake, daemon, print); daemon-side update plus lookup p95 <= 200 ms is reported as a component; both working values fixed by Story 1.3.1 |

### SM-2 Incremental equals full (corpus)
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| SM-2 | `src/arch_model_oracle.rs` (new, Story 2.1.1a) | `canonical_model_diff_should_name_the_single_differing_edge_and_file_when_one_call_edge_differs` | Unit | Happy path: diff names `a.go:12 -> b.go::Run` and file `a.go` |
| SM-2 | `src/arch_model_oracle.rs` | `oracle_should_fail_and_print_seed_7_with_at_most_3_ops_when_apply_ignores_delete_file` | Unit-err | Broken apply stub; harness must catch it, print seed, shrink |
| SM-2 | `src/arch_model_oracle.rs` (Story 3.4.1a) | `oracle_fixture_sweep_should_have_zero_diffs_for_seeds_1_to_200_both_include_private_values` | Integration | 200 seeds per fixture (Go, TS, Rust), both `include_private` values, fail on any diff |
| SM-2 | `src/arch_model_oracle.rs` (Story 3.4.1b) via `scripts/arch-oracle-replay.sh <repo> --commits N` | `oracle_history_replay_should_match_full_rebuild_on_100_percent_of_steps_for_corpus` | Integration | ripgrep last 200 commits (Rust), stapler-squad and trimmed kubernetes subtree (Go), deno subset (TS); 100% of steps equal; report >= 20 same-named add/remove commits or the shortfall |

### SM-3 Cross-file check on hook path, FP rate measured
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| SM-3 | `src/feature_envy.rs` (existing tests at `:364`, new cases, Story 5.3.1c) | `scoped_feature_envy_should_report_order_total_reads_pricing_7_times_when_method_written` | Unit | Happy path: finding text with `pricing.go`, count 7 vs 1, `file:line` |
| SM-3 | `src/feature_envy.rs` tests | `scoped_feature_envy_should_stay_silent_when_unresolved_edge_or_broken_file_or_repeat_session_key` | Unit-err | Silent on ambiguity, on `broken` edited file, and on second write for same `SessionDedupKey` |
| SM-3 | `tests/arch_hook_path.rs` (new, Story 5.4.1b; model: `tests/hook_contract.rs`) | `hook_path_findings_should_equal_batch_findings_on_answered_edits_when_session_replayed` | Integration | Replay of ripgrep-style and stapler-squad edits; answered vs `NoAnswerYet`/`Skipped` fractions recorded; finding sets equal on answered edits |
| SM-3 | `tests/arch_hook_path.rs` (Story 5.4.1b) | `hook_path_replay_should_have_no_answer_yet_fraction_at_most_30_percent_and_time_to_first_answer_within_gate_on_ripgrep_and_stapler_squad` | Integration | Fresh daemon per replayed session; `arch_no_answer_yet` over total queries <= 30 percent; time to first answer within the Story 1.3.1 gate; Story 6.2.1 fails on a miss |
| SM-3 | `git log` order check, run by `scripts/arch-oracle-replay.sh --check-gate` (Task 5.0.1e) | (gate) `gate_should_show_adr_004_result_and_d1a_commit_before_first_epic_3_or_4_commit` | Integration | The ADR-004 result commit and the D-1(a) record precede the first commit touching `src/arch_state.rs` or `src/arch_resident.rs`; the stricter feature-envy rung (dominant-target ratio >= 5:1, zero unresolved edges, n >= 64 selection sample) is reported in ADR-004 |
| SM-3 | `kibitzer check backtest <check>` over `~/.claude/projects/*/*.jsonl`; `scripts/backtest-triage.py` over corpus runs | (gate) | Integration | Held-out FP: one-sided 95% upper bound <= 30% on n >= 32 (<= 4 FP at n = 32); noise <= 1 finding per 50 edits; parity: real check reproduces Task 5.0.1b prototype finding set |

### SM-4 No regression in existing checks and full export
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| SM-4 | `src/arch_assemble.rs` (new, Story 2.2.2) tests | `build_model_should_equal_assemble_of_extract_all_when_run_on_fixtures_for_both_include_private` | Unit | Happy path: refactor is byte-identical on fixtures |
| SM-4 | `src/feature_envy.rs` tests (Story 5.1.1) | `batch_feature_envy_findings_should_be_identical_when_edge_index_is_the_owned_shared_type` | Unit-err | Regression guard: batch findings unchanged on stapler-squad fixture |
| SM-4 | `scripts/arch-model-backtest.sh ripgrep stapler-squad servo deno kubernetes` (Story 1.1.1) | `output: identical` verdict plus gates | Integration | Export byte-identical (Story 2.2.2); wall time <= baseline x 1.05 and peak RSS <= baseline x 1.05 (ripgrep <= 57.8 MB, kubernetes <= 3.47 GB) on all five; only differences are the Story 2.2.3 recorded tie cases |
| SM-4 | `scripts/fan-in-out-backtest.sh <baseline-rev>` pattern extended to `feature-envy` and the other existing checks | existing-check finding sets identical on five repos | Integration | Zero changed finding sets beyond Story 2.2.3 recorded differences |

| SM-4 | `scripts/arch-model-backtest.sh` over `testdata/arch-oracle/java/` and `testdata/arch-oracle/python/` (Task 2.2.2d) | `output: identical` on the non-corpus-language fixtures | Integration | Pre-mortem #6: Java and Python fixture repos are in the byte-identical gate; any difference is a blocker |
| SM-4 | `src/arch_model.rs` tests (Task 2.2.2e) | `legacy_build_env_switch_should_reproduce_pre_seam_export_when_kibitzer_arch_legacy_build_is_1` | Unit-err | Escape hatch: with the env switch the full build equals the pre-change output on the fixtures; documented as removed one release after the default flip |

### SM-5 Value metric and problem falsifier
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| SM-5 | `scripts/backtest-triage.py` tests (`scripts/test_backtest_triage.py`, Task 5.4.1d) | `acted_on_classifier_should_count_finding_when_next_edit_moves_or_changes_flagged_symbol` | Unit | Happy path: finding followed by an edit that moves or changes the symbol is counted as acted on |
| SM-5 | `scripts/test_backtest_triage.py` | `acted_on_classifier_should_not_count_finding_when_next_edit_touches_unrelated_symbol_or_session_ends` | Unit-err | Unrelated edit or end of session is not acted on |
| SM-5 | `scripts/arch-incidence-count.sh` (Task 1.5.1a) and the Story 5.4.1d replay | (gate) incidence count and acted-on share recorded with n in `docs/arch-model-incremental.md` | Integration | Falsifier: applicable edits / total edits / sessions over `~/.claude/projects/*/*.jsonl`; no threshold, the owner reads it at D-1(a) and D-1(b); transcripts unavailable is reported, not skipped silently |

### S-1 Profile and `KIBITZER_ARCH_TIMING`
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| S-1 | `src/arch_model.rs` tests (existing module `:1377`, Story 1.2.1a) | `arch_build_timings_should_sum_to_at_least_95_percent_of_total_when_timing_enabled_on_3_file_go_fixture` | Unit | Happy path |
| S-1 | `src/arch_export.rs` tests (existing file `src/arch_export.rs`) | `run_export_should_print_nothing_extra_to_stderr_and_keep_stdout_identical_when_timing_unset` | Unit-err | Opt-out path: unset env var gives byte-identical stdout, no extra stderr |
| S-1 | `tests/go_cli.rs` style CLI test, new `tests/arch_timing_cli.rs` | `export_should_emit_walk_import_graph_read_parse_extract_resolve_overlay_serialize_lines_when_env_set` | Integration | `KIBITZER_ARCH_TIMING=1 kibitzer architecture export --include-private` on a fixture; all eight phase lines on stderr; on ripgrep via `scripts/arch-model-backtest.sh`, `import_graph` about 200 ms and `build_model` about 270 ms recorded |

### S-2 Single parse per file (`FileFacts`)
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| S-2 | `src/file_facts.rs` (new, Story 2.2.1) tests | `extract_file_facts_should_match_old_loop_symbol_count_and_sites_when_run_on_ripgrep_defs_rs_fixture` | Unit | Happy path (fixture copy of `crates/core/flags/defs.rs`) |
| S-2 | `src/file_facts.rs` tests | `extract_file_facts_should_hold_imports_and_package_clause_only_when_go_file_is_broken` | Unit-err | Broken file keeps import-graph part, no model part (ADR-002 decision 4) |
| S-2 | `src/arch_model.rs` tests (Task 2.2.1c) | `build_model_should_parse_each_file_exactly_once_when_two_file_rust_fixture_built` | Integration | Debug parse counter equals 2 (was 4); broken and generated files still counted once; memory gate via `scripts/arch-model-backtest.sh` (RSS <= +5%) |

### S-3 Protocol field and bounded warm-up
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| S-3 | `src/daemon.rs` tests (existing, Task 4.1.1a) | `handshake_should_carry_protocol_field_defaulting_to_0_when_absent` | Unit | Happy path: serde default, old peers parse |
| S-3 | `src/daemon.rs` tests | `client_should_report_daemon_too_old_when_fake_old_daemon_answers_bad_request` | Unit-err | Fake old daemon; `Skipped(DaemonTooOld)` and restart requested |
| S-3 | `tests/arch_query_daemon.rs` (new; model: `tests/daemon_spawn.rs`) | `cold_arch_query_should_return_no_answer_yet_then_answer_with_single_flight_build_and_skip_too_large` | Integration | Fresh daemon on stapler-squad: first query `NoAnswerYet` within deadline, two simultaneous cold queries start one build, later `Answer`; budget below estimate gives `Skipped(TooLarge{..})` once; second cold repo with `warmup_concurrency=1` gives `Skipped(WarmupBusy)`; `build_model` calls on hook thread = 0 |
| S-3 | `tests/arch_query_daemon.rs` | `first_hook_of_session_should_start_prewarm_and_record_time_to_first_answer_when_edited_file_is_unrelated` | Integration | Pre-warm on the first hook, not the first `ArchQuery` naming a file; time to first answer recorded and shown in `kibitzer status` |
| S-3 | `src/arch_resident.rs` tests (Task 4.2.1c) | `arch_query_should_return_skipped_unsupported_language_and_build_no_slot_when_only_rust_files_edited` | Unit-err | `Skipped(UnsupportedLanguage)` has an owner test; resident bytes stay 0; logged once per repo and language |

### S-4 Shared `EdgeIndex`
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| S-4 | `src/edge_index.rs` (new, Story 5.1.1) tests | `incoming_should_exclude_deleted_file_edges_and_equal_full_build_when_b_go_deleted` | Unit | Happy path |
| S-4 | `src/edge_index.rs` tests | `edge_index_should_equal_rebuild_after_every_oracle_step_when_maintained_per_file` | Unit-err | Incremental index vs rebuild over `MutationOp` sequences (stale incoming edge is the failure mode) |
| S-4 | `src/feature_envy.rs` tests plus corpus run of `scripts/fan-in-out-backtest.sh` pattern | `batch_feature_envy_findings_should_be_identical_on_ripgrep_servo_deno_kubernetes_stapler_squad` | Integration | Pre-change vs post-change build, identical on all five; `git diff` shows no change to MCP/LSP files |

### S-5 Per-file incremental update and daemon residency
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| S-5 | `src/arch_state.rs` tests (Stories 3.1.1, 3.2.1) | `apply_file_change_should_equal_full_rebuild_when_symbol_added_removed_renamed_or_moved` | Unit | Happy path: dirty-name re-resolution, shared id, pruning flip (`run` -> `Run`) both `include_private` values |
| S-5 | `src/arch_state.rs` tests | `apply_file_change_should_return_rebuild_required_when_manifest_package_clause_unsupported_language_or_build_error` | Unit-err | `RebuildRequired(ManifestChanged / PackageClauseChanged / UnsupportedLanguageImports / BuildError)`, model unchanged |
| S-5 | `src/arch_state.rs` tests | `apply_file_change_should_keep_import_edges_and_drop_symbols_when_file_becomes_broken` | Unit-err | Broken file: `files_with_parse_errors` lists it, `Applied{broken:true}`, equals full build |
| S-5 | `src/arch_resident.rs` tests (Story 4.1.1c) | `arch_registry_should_equal_full_rebuild_of_newer_tree_when_two_concurrent_updates_finish_out_of_order` | Integration | Per-repo lock, file read under lock, no generation counter; same lost-update shape as open issue #207 |
| S-5 | `src/arch_resident.rs` tests | `arch_registry_should_drop_slot_and_log_panic_in_update_when_apply_panics` | Unit-err | Injected panic drops slot; no poison-recovery shortcut |
| S-5 | `src/arch_resident.rs` tests (Story 4.3.1c) | `sweep_should_reparse_formatter_and_sed_edited_files_and_apply_codegen_created_file_and_catch_mv` | Integration | Out-of-band edits (gofmt, `sed -i`, `cp`, `mv`, `git checkout` of 80 files); model equals full rebuild; no finding names a moved target |
| S-5 | `tests/arch_query_daemon.rs` | `arch_query_should_answer_from_resident_slot_across_hook_invocations_when_daemon_stays_up` | Integration | Two sequential hook processes share one resident slot over the socket |
| S-5 | `src/arch_resident.rs` tests (Task 4.1.1c) | `arch_registry_should_build_second_include_private_slot_only_via_registry_api_and_never_from_hook_or_dispatch` | Unit-err | Second-slot lazy build is a registry-API-only test (no MCP caller exists); hook and daemon dispatch paths cannot trigger it |
| S-5 | `src/arch_resident.rs` tests (Task 4.3.1d) | `finding_should_be_dropped_when_target_file_changed_out_of_band_after_last_sweep_on_rate_limited_slot` | Unit-err | Unconditional pre-emit re-validation, independent of the sweep rule; at most 2 parses attributable |
| S-5 | `src/arch_resident.rs` tests (Task 4.3.1d) | `arch_query_should_return_skipped_stale_beyond_bound_when_last_sweep_older_than_t_for_cross_file_claim` | Unit-err | `Skipped(StaleBeyondBound)` at T + 1 ms; findings allowed at 1 ms; edited-file-only findings unaffected |
| S-5 | `tests/arch_two_writers.rs` (new, Task 4.3.1e; real files and a second process) | `two_writers_should_not_produce_finding_naming_moved_target_or_ambiguous_callee_when_sweep_not_forced` | Integration | A second writer renames the dominant target and adds a callee twin between two hook queries; the harness does not force a sweep; no finding names the old target |

### S-6 SCIP overlay under update
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| S-6 | `src/scip_overlay/` tests (existing dir, Story 3.3.1a) | `overlay_apply_should_be_byte_identical_when_split_into_resolve_site_and_rust_edges_file` | Unit | Happy path: split entry points reproduce `Overlay::apply` |
| S-6 | `src/arch_state.rs` tests (Task 3.3.1c) | `apply_file_change_should_drop_scip_edges_for_file_when_edited_then_restored_with_newer_mtime` | Unit-err | `EditThenRevert` and `TouchFile`: staleness is `mtime > built_at`, edges absent, equals full rebuild at that mtime |
| S-6 | `src/arch_state.rs` tests | `apply_file_change_should_reapply_overlay_to_unedited_covered_file_when_twin_callee_added` | Unit-err | `TwinSymbolInScipCoveredFile`: `u.go` edges and `source` equal full rebuild |
| S-6 | `src/arch_model_oracle.rs` plus `scripts/arch-model-backtest.sh ripgrep` with `rg-ra.scip` | `oracle_overlay_should_load_overlay_once_across_ten_updates_and_match_full_rebuild` | Integration | Overlay load count = 1 over 10 updates; export identical with overlay on ripgrep |

### S-7 One hook-path architecture check
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| S-7 | `src/check.rs` tests (existing `src/check.rs`, Task 5.2.1b) | `run_checks_for_trigger_should_return_no_architecture_findings_when_slot_cold_or_skipped` | Unit-err | Cold daemon: exit 0, no build, silent |
| S-7 | `src/architecture_checks.rs` tests (existing, Task 5.2.1a) | `scoped_checker_default_should_return_nothing_and_batch_check_signature_unchanged` | Unit | Default trait method returns nothing; batch checkers unchanged |
| S-7 | `tests/arch_hook_path.rs` | `hook_should_emit_finding_for_edited_file_via_arch_query_when_slot_warm_and_check_enabled` | Integration | Warm daemon, Go fixture, edit writes misplaced method; at most 2 file parses attributable to the check |
| S-7 | `src/feature_envy.rs` tests (Task 5.3.1b) | `scoped_feature_envy_message_should_name_symbol_files_counts_next_step_ignore_hint_and_report_false_positive_and_say_why_when_caller_side` | Unit | Finding text contract: symbol, current file, other file, counts, what to do next, exact `kibitzer:ignore <check> -- <why>` hint, `report_false_positive` pointer, "fired because" clause on a caller-side edit; second location survives scope filtering (issue #209) |
| S-7 | `src/feature_envy.rs` / `src/arch_resident.rs` tests (Task 5.3.1b) | `scoped_feature_envy_should_cap_findings_per_session_and_dedup_across_slot_eviction_but_repeat_once_after_daemon_restart` | Unit-err | 30 qualifying methods give 5 findings and `suppressed_by_cap` = 25; dedup set survives slot eviction; a daemon restart may repeat once (documented) |
| S-7 | `docs/feature-envy-on-write-false-positives.md` completeness check via `markdown-link-integrity` and `scripts/backtest-triage.py` | (doc gate) | Integration | Gates table, known-FP table, counts, small-n statement exist (Story 5.4.1) |

Note: if Story 5.0.1 selects "none cleared" or the fallback check, the S-7 and SM-3 test names above rename to the selected check; the gate numbers do not change (ADR-004).

### S-8 Equivalence test
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| S-8 | `src/arch_model_oracle.rs` (Story 2.1.1, first commit before any Epic 3 commit) | `oracle_should_pass_with_full_rebuild_stub_before_any_incremental_code_exists` | Unit | Happy path: harness proven on the stub |
| S-8 | `src/arch_model_oracle.rs` | `oracle_should_compare_broken_file_field_by_field_when_break_syntax_op_applied` | Unit-err | `files_with_parse_errors` as sorted set; imports, `file_packages`, `import_edges` kept; cap and generated-and-broken cases |
| S-8 | `src/arch_model_oracle.rs` | `oracle_should_agree_on_path_order_when_inputs_permuted_or_untracked_file_added` | Unit-err | `PathOrder` per pass (cfg twins, short names, `by_package`, promoted fields, `foo.go` vs `foo/x.go`) |
| S-8 | `src/arch_model_oracle.rs` (Task 3.4.1d) | `oracle_pass_coverage_report_should_show_every_order_dependent_pass_exercised_and_exit_nonzero_when_an_op_is_removed` | Unit-err | Seven passes mapped to `MutationOp`s with non-zero step counts; removing `CfgTwinTypeVsInterface` zeroes the `by_package` row; any uncovered pass blocks default-on |
| S-8 | `scripts/arch-model-backtest.sh` (before/after of Story 2.2.3) | clean-checkout diff empty on five repos; with >= 50 untracked files, each differing output attributed to one of seven passes | Integration | Any unattributed difference is a blocker |

### C-1 No config required; opt-out key
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| C-1 | `src/config.rs` tests (existing `:1380`, Task 4.5.1b) | `architecture_config_should_default_incremental_true_and_all_keys_optional_when_no_inspect_json` | Unit | Happy path (after the Story 6.1.1 flip; before it, default `false` is asserted and the test is gated by a `#[cfg]` of the flip commit) |
| C-1 | `src/config.rs` tests | `architecture_incremental_false_should_make_arch_query_return_skipped_disabled` | Unit-err | Opt-out key honoured; slots dropped; full-build path unchanged |
| C-1 | `src/config.rs` tests (Task 4.5.1c; issue #208) | `architecture_config_should_warn_naming_nearest_key_and_leave_json_output_unchanged_when_key_is_typoed` | Unit-err | `architecture.incrementl` warns on stderr, `--json` stdout unchanged; the default flip (Story 6.1.1) is blocked until this or #208 is in |
| C-1 | `tests/arch_query_daemon.rs` | `arch_query_should_answer_with_no_config_file_and_return_disabled_when_key_false` | Integration | No `.kibitzer/inspect.json`; then key false; plus `kibitzer:ignore <check> -- why` suppresses the finding |

### C-2 Backtest before landing
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| C-2 | `scripts/arch-model-backtest.sh` (Story 1.1.1) self-test, new `scripts/arch-model-backtest-selftest.sh` (model: `scripts/rust-backtest-selftest.sh`) | `backtest_script_should_print_identical_and_two_wall_times_within_15_percent_when_no_code_difference` | Unit | Ripgrep master vs head with no diff |
| C-2 | `scripts/arch-model-backtest-selftest.sh` | `backtest_script_should_exit_1_and_name_missing_edge_when_one_call_edge_removed` | Unit-err | Deliberately broken head on stapler-squad |
| C-2 | `docs/arch-model-incremental.md` final table (Story 6.2.1) | `kibitzer check backtest <check>` plus corpus runs recorded | Integration | Table has wall time, peak RSS, update time, resident bytes, p95 hook latency, equivalence per repo for all five; every gate marked pass or fail; any fail is a blocker |

### C-3 SCIP precomputed; no indexer or user build run
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| C-3 | `src/scip_overlay/` tests | `overlay_should_keep_heuristic_edges_for_files_modified_after_index_built_at` | Unit | Happy path (stale-file rule) |
| C-3 | `src/arch_resident.rs` tests | `arch_registry_should_never_spawn_indexer_or_build_process_when_warming_or_sweeping` | Unit-err | Process-spawn spy: only `git rev-parse --git-dir`, `git ls-files`, `git ls-files --others` allowed; no `scip`, `rust-analyzer`, `cargo`, `go build` |
| C-3 | `tests/arch_query_daemon.rs` | `arch_query_should_answer_without_scip_file_and_use_overlay_when_present` | Integration | Both configurations answer; identical to full rebuild per config |

### N-1 Performance SLO
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| N-1 | `src/arch_resident.rs` tests (Story 4.3.1) | `sweep_cost_should_be_logged_as_arch_sweep_ms_and_never_exceed_deadline` | Unit | Happy path |
| N-1 | `src/arch_resident.rs` tests | `arch_query_should_not_call_build_model_on_hook_thread_when_slot_cold` | Unit-err | Foreground build count = 0 |
| N-1 | `tests/arch_query_daemon.rs` (Task 4.1.1c) | `eight_parallel_hooks_should_all_answer_or_skip_within_deadline_with_no_starvation` | Integration | N = 8 parallel `ArchQuery` hooks on one repo; every one returns within the abort deadline, none starves |
| N-1 | `scripts/arch-oracle-replay.sh --hook-path` on ripgrep and servo; stat-sweep spike (Story 1.4.1) | `p95 update plus lookup <= 200 ms; abort deadline default 500 ms (>= 2.5x SLO); p95 arch_sweep_ms within the rule's budget (per-query if <= 40 ms at p95)` | Integration | Servo uses the raised budget if not resident by default and states it |

### N-2 Scalability and bounded memory
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| N-2 | `src/arch_resident.rs` tests (Story 4.4.1c) | `arch_registry_should_keep_resident_bytes_within_1_percent_after_1000_edit_revert_cycles` | Unit | Leak test on ripgrep fixture |
| N-2 | `src/arch_resident.rs` tests | `arch_registry_should_return_too_large_or_over_budget_once_when_budget_100mb_and_servo_sized_repo` | Unit-err | `Skipped(TooLarge)` or `Skipped(OverBudget)`, logged once, never a per-edit rebuild; LRU and idle eviction drop whole slots |
| N-2 | `src/arch_resident.rs` tests (Task 4.4.1d) | `arch_registry_should_not_rewarm_slot_evicted_for_budget_in_same_session_and_run_warmup_at_low_priority` | Unit-err | Eviction cooldown: second query answers `Skipped(OverBudget)`, no rebuild |
| N-2 | `src/arch_resident.rs` tests (Task 4.4.1a) | `over_budget_notice_should_go_to_hook_log_and_status_once_per_repo_and_never_to_agent_context` | Unit | One-time notice with the specified wording and remedy |
| N-2 | `scripts/arch-model-backtest.sh` under the laptop-class limit (Task 6.2.1b) | (gate) time to first answer, `NoAnswerYet` fraction and resident bytes under 4 cores / 8 GB cap (working definition) vs Story 1.3.1 gates and the default budget | Integration | A miss is a blocker like the others |
| N-2 | `scripts/arch-model-backtest.sh kubernetes servo` (Tasks 4.4.1c, 6.2.1a) | steady-state bytes table and full-export peak RSS | Integration | Kubernetes full export <= 3.47 GB (+5% of 3.3 GB); bytes-per-file coefficient and default-resident set recorded in `docs/arch-model-incremental.md` |

### N-3 Security: local trust boundary
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| N-3 | `src/daemon.rs` tests (Task 4.7.1a) | `arch_query_client_should_send_when_socket_is_owned_by_current_uid_with_mode_0600` | Unit | Happy path: owner-only socket accepted |
| N-3 | `src/daemon.rs` tests (Task 4.7.1a) | `arch_query_client_should_refuse_and_log_when_socket_owned_by_other_uid_or_group_or_world_accessible` | Unit-err | Mode 0666 or foreign owner: nothing sent, cause logged, `Skipped(Disabled)` |
| N-3 | `src/arch_resident.rs` tests (Task 4.7.1b) | `arch_query_should_reject_file_path_outside_repo_root_symlink_escape_and_non_worktree_root_and_create_no_slot` | Unit-err | `../../etc/passwd`, symlink escape, repo root that is not an owned git worktree root; slot count capped (default 8) |
| N-3 | `tests/arch_query_daemon.rs` (Task 4.7.1c) | `disable_marker_should_be_mode_0600_in_user_state_dir_and_ignored_when_path_is_a_symlink` | Integration | Marker location, mode, symlink refusal |

### O-1 Observability
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| O-1 | `src/hook_log.rs` tests (existing file) | `arch_query_log_line_should_contain_update_ms_files_reparsed_outcome_and_resident_bytes` | Unit | One update, one line with those fields |
| O-1 | `src/arch_resident.rs` tests (Task 4.5.1a) | `oracle_divergence_should_log_owning_file_increment_counter_and_disable_slot_when_stale_edge_injected` | Unit-err | Counter = 1, later queries `Skipped(Disabled)` |
| O-1 | `src/arch_resident.rs` tests (Task 4.5.1b) | `shadow_oracle_should_detect_stale_edge_on_third_update_when_oracle_sample_every_is_1000` | Unit-err | Early-life 1-in-1 window (`oracle_shadow_updates`, default 50) detects what 1-in-1000 would not; past the window the rate tapers and hook latency is unchanged (comparison off-path) |
| O-1 | `src/status.rs` tests (Task 4.6.1c) | `status_should_print_one_line_when_feature_off_or_daemon_down_and_show_n_and_na_p99_below_100_samples` | Unit | Compact output: single architecture line when off or daemon not running; per-slot state names; `n=` beside percentiles |
| O-1 | `src/status.rs` tests (Task 4.6.1c) | `status_should_show_reason_timestamp_and_remedy_for_divergence_disabled_circuit_open_and_pivot_off_states` | Unit-err | Persisted divergence marker, circuit-open and pivot default-OFF each print reason, time and remedy |
| O-1 | `docs/arch-model-incremental.md` completeness check (Task 6.1.1c) | (doc gate) per-key default/unit table in three tiers, per-`SkipReason` remediation table, "why am I not seeing findings" section, dedup behaviour | Integration | Every `architecture.*` key and every `SkipReason` appears in the doc |
| O-1 | `src/status.rs` tests (existing file, Task 4.6.1b) | `status_should_print_p50_p95_p99_hits_fallbacks_skips_resident_mb_and_divergences_after_100_queries` | Integration | 100 recorded queries rendered by `kibitzer status`; flags divergence, double eviction, p95 above SLO |

### R-1 Risk control
| Requirement | Test File | Test Name | Type | Scenario |
|---|---|---|---|---|
| R-1 | `src/arch_resident.rs` tests (Story 4.5.1) | `divergence_marker_should_persist_across_daemon_restart_and_clear_on_version_change_or_status_reset` | Unit | Marker keyed by repo root and kibitzer version |
| R-1 | `src/arch_resident.rs` tests | `arch_query_should_fall_back_to_background_rebuild_when_fence_changes_80_files_above_bulk_threshold` | Unit-err | Never serves the old model; `NoAnswerYet` or revalidated |
| R-1 | `src/arch_resident.rs` tests (Task 4.1.1d) | `circuit_breaker_should_disable_slot_for_session_after_k_panics_or_deadline_misses_and_start_no_rebuild` | Unit-err | Fourth query after 3 panics in the window returns `Skipped(Disabled)` cause `CircuitOpen` |
| R-1 | `src/arch_state.rs` tests (Task 3.3.1d) | `overlay_covered_file_should_answer_skipped_disabled_with_overlay_covered_cause_when_fallback_active` | Unit-err | Overlay-covered oracle rows (ripgrep with `rg-ra.scip`, Go SCIP fixture) pass or the file falls back to `Skipped(Disabled)` |
| R-1 | `tests/arch_query_daemon.rs` | `default_flip_should_require_oracle_gate_green_and_replays_equal_with_incremental_on_and_off` | Integration | Release binary, replays with default on and off; findings equal; recorded latency meets Story 1.3.1 gates; flip blocked on unexplained change |

## UX Acceptance Tests
Not applicable as a separate design doc: infrastructure, no `design/ux.md`. User-visible text surfaces (finding text contract, `kibitzer status` lines and states, the one-time OverBudget notice, the docs troubleshooting section) are covered above under S-7, N-2 and O-1.

## Context checks (not requirements)
The Stop-hook fix lives outside this repo (dotfiles `hooks.json`, `~/.claude/settings.json`) and was removed from In Scope. Informational only: `tests/hook_contract.rs` already exercises `kibitzer hook` with sample Stop and PostToolUse events, and `grep -c 'cargo/bin/kibitzer'` over both dotfiles files should be 0; no row above depends on them.

## Migration test
Not applicable (plan.md "Migration Plan: not applicable"): no schema or persisted-data change. The only persisted file, the divergence disable marker, is covered by the R-1 persistence test; the additive `protocol` handshake field and `#[serde(default)]` config keys are covered by S-3 and C-1.

## Test Stack
- **Unit**: Rust built-in `#[test]` with `assert_eq!`/`assert!`, inline `mod tests` per module; `tempfile`-style fixture trees under `testdata/arch-oracle/`; seeded `MutationOp` generator (seed printed on failure).
- **Integration**: `cargo test --test <name>` files under `tests/` that spawn the real binary and daemon (model: `tests/daemon_spawn.rs`, `tests/hook_contract.rs`); a fake old daemon and process-spawn spy as test doubles; corpus runs through `scripts/arch-model-backtest.sh`, `scripts/arch-oracle-replay.sh`, `scripts/fan-in-out-backtest.sh` pattern, `kibitzer check backtest`, `scripts/backtest-triage.py`.
- **E2E / UX**: none (no UI).

## Commands
| Purpose | Command |
|---|---|
| All unit and integration tests | `cargo test` |
| Oracle only (fixture sweep, replays on stub or real apply) | `cargo test oracle` |
| One module | `cargo test --lib arch_state`, `cargo test --lib arch_resident`, `cargo test --lib file_facts`, `cargo test --lib edge_index`, `cargo test --lib feature_envy` |
| Integration files | `cargo test --test arch_query_daemon`, `cargo test --test arch_hook_path`, `cargo test --test arch_timing_cli`, `cargo test --test hook_contract` |
| Before/after export, RSS, wall time, canonical diff | `scripts/arch-model-backtest.sh ripgrep stapler-squad servo deno kubernetes` (needs clones from `scripts/clone-backtest-repos.sh`) |
| History and hook-path replay | `scripts/arch-oracle-replay.sh <repo> [--hook-path]` |
| Existing-check regression | `scripts/fan-in-out-backtest.sh <baseline-rev>` pattern over `feature-envy` and the other existing checks |
| Transcript replay (noise bar) | `kibitzer check backtest <check>` |
| FP triage | `scripts/backtest-triage.py` (self-test: `python3 -I scripts/test_backtest_triage.py`) |
| Doc links | `kibitzer run docs/` with `markdown-link-integrity` |

## Numeric pass/fail thresholds (must match plan.md)
| Gate | Threshold | Plan source |
|---|---|---|
| Hook end-to-end p95, warm (SLO: spawn, connect, daemon, print) | <= 300 ms on ripgrep and servo (INFERRED working value; owner sign-off fixes final) | Story 1.3.1, 5.4.1, 6.2.1 |
| Daemon-side update plus lookup p95, warm (component) | <= 200 ms on ripgrep and servo (working; owner sign-off fixes final) | Story 1.3.1, 3.4.1 |
| `NoAnswerYet` fraction over a session replay | <= 30 percent of queries | Story 1.3.1, 5.4.1 |
| Time to first answer after the first hook of a session | <= 2 x the full-build wall time on the repo (ripgrep about 1 s, stapler-squad about 28 s; working) | Story 1.3.1, 4.2.1, 5.4.1 |
| Staleness bound T | no cross-file finding when the last full sweep is older than `architecture.staleness_bound_ms` (set from Story 1.4.1) | Story 4.3.1 |
| Early-life shadow oracle | 1-in-1 sampling for the first `oracle_shadow_updates` (default 50) updates per slot | Story 4.5.1 |
| Pass coverage | every one of the seven order-dependent passes exercised by >= 1 `MutationOp` | Story 3.4.1 |
| Stricter feature-envy rung | dominant-target ratio >= 5:1, zero unresolved edges from the symbol, n >= 64 selection sample | Story 5.0.1 |
| Gate order | ADR-004 result and D-1(a) recorded before the first Epic 3 or Epic 4 commit | Story 5.0.1, Task 5.0.1e |
| Abort deadline | default 500 ms, >= 2.5x SLO; query beyond it returns `Skipped(DeadlineExceeded)` | Story 1.3.1, 4.1.1 |
| Full-export wall time | <= baseline x 1.05 on all five repos | Story 1.3.1, 2.2.1 |
| Full-export peak RSS | <= baseline x 1.05 on all five repos; ripgrep <= 57.8 MB; kubernetes <= 3.47 GB | Story 1.3.1, 2.2.1 |
| Oracle diffs | 0 across seeds 1-200 per fixture, both `include_private`, and 100% of replay steps | Story 3.4.1 |
| Phase timings | phases sum >= 95% of total | Story 1.2.1 |
| Parses per file | exactly 1 (2-file Rust fixture: counter 2) | Story 2.2.1 |
| Foreground `build_model` on hook thread | 0 | Story 4.2.1 |
| Leak test | resident bytes within 1% after 1000 edit/revert cycles | Story 4.4.1 |
| Sweep rule | per-query if <= 40 ms p95, else rate-limited | Story 1.4.1 |
| Check held-out FP | one-sided 95% upper bound <= 30%; n=32: <= 4 FP, n=48: <= 8, n=64: <= 12, n=96: <= 21 | Story 5.0.1 |
| Check noise | <= 1 finding per 50 edits on transcript replay | Story 5.0.1, 5.4.1 |
| Check file parses | <= 2 per query attributable to the check, including pre-emit target re-validation | Story 4.3.1, 5.3.1 |
| `daemon.rs` growth | < 80 added lines; `arch_model.rs` not longer than before | Story 4.1.1, 2.2.2 |
| Incidence falsifier (Story 1.5.1) | count, total, ratio and sessions recorded; no threshold (owner reads at D-1(a)) | Story 1.5.1 |
| Acted-on share (Story 5.4.1d) | recorded with n; no threshold (owner reads at D-1(b)) | Story 5.4.1 |
| Findings per session | <= `architecture.max_findings_per_session` (default 5) | Story 5.3.1 |
| Circuit breaker | 3 panics or deadline misses in 10 minutes (working) opens it for the session | Story 4.1.1 |
| Parallel hooks | N = 8 with no starvation | Story 4.1.1 |
| Socket | owner uid, mode 0600, else `Skipped(Disabled)` | Story 4.7.1 |
| Laptop-class gate | 4 cores, 8 GB cap (working definition) meets time-to-first-answer, `NoAnswerYet` and residency gates | Story 6.2.1 |
| Update history coverage | >= 20 same-named add/remove commits exercised, or shortfall reported | Story 2.1.1 |

## Coverage Targets and How to Measure

| Stack | Coverage command | Target |
|---|---|---|
| Rust | `cargo llvm-cov --summary-only` (referenced in `Cargo.toml` comment; `cargo tarpaulin --out Stdout` is the template's alternative) | >= 80% line on the new modules `src/file_facts.rs`, `src/arch_assemble.rs`, `src/arch_state.rs`, `src/arch_resident.rs`, `src/edge_index.rs`; no drop in `src/arch_model.rs`, `src/import_graph.rs`, `src/feature_envy.rs` |

- All public service methods (`apply_file_change`, `assemble`, `ArchRegistry` query, `ModelState::view`): happy path and error paths covered above.
- All external integrations (daemon socket, `git` subprocesses, SCIP file): one unit-level double plus at least one integration test (S-3, S-5, C-3, O-1).
- Every `RebuildReason` and `SkipReason` variant is produced by at least one test (exhaustive-match audit in S-5, N-1, N-2, R-1).

## Counts
Counted with `awk` over the mapping tables (rows starting `| <ID> |` with a Type column): 99 rows total across 21 requirements (21 of 21 have a happy-path, an error-path and an integration row; S-9 was removed from requirements, 3 rows dropped, 21 rows added by the triad repair).
- Unit happy-path: 24. Unit error-path: 39. Total unit: 63.
- Integration: 36, of which 22 are named `cargo test` functions and 14 are script or doc gates with commands and numeric thresholds but no single test function (SM-1 end-to-end replay, SM-3 backtest gate, SM-3 gate-order check, three SM-4 script rows incl. Java/Python, SM-5 incidence/acted-on gate, S-7 doc gate, S-8 backtest row, C-2 final table, N-1 replay row, N-2 laptop-class and kubernetes rows, O-1 docs gate).
- UX acceptance tests: 0 (infrastructure). Migration test: N/A.
- Requirements covered: 21/21.
- Caveat: `src/status.rs` has no existing test module (grep count 0); the O-1 status tests add one.

## Gaps and risks in test design
- The Stop-hook fix is no longer a requirement (context only, see "Context checks"); it has no automated in-repo test.
- SM-3/S-7 test names assume feature-envy; Story 5.0.1 may select another check or "none cleared" (ADR-004, owner decision D-1). In that case S-7 and SM-3 integration tests rename or are deferred, and the metric is reported unmet, not silently passed.
- The C-1 default-on assertion cannot go green until Story 6.1.1 flips the default after Story 3.4.1 and 4.5.1 pass; before that, the same test asserts default `false`.
- Servo SLO measurement may require a raised `architecture.resident_budget_mb` (plan Unresolved Questions); the test records the budget used.
- Latency numbers (end-to-end 300 ms, daemon-side 200 ms, abort 500 ms), the `NoAnswerYet` and time-to-first-answer gates and the sweep cadence, bulk fraction and staleness bound T are working values until Story 1.3.1 and 1.4.1 are done; thresholds above update with the owner sign-off recorded in `docs/arch-model-incremental.md`.
- Epics 3-4 are gated by Story 5.0.1 and D-1(a) (plan Step 0.5). Under the pre-registered pivot, tests under SM-1 (hook latency), SM-3, S-7 and the check-dependent rows of S-5/N-1 are deferred with the stories they cover, and the report says so; Epic 1-2 rows (S-1, S-2, S-4 part, S-8 harness rows, SM-4, SM-5 incidence row, C-2) run regardless; the N-3, R-1 circuit-breaker and status rows are Epic 4 and defer with it.
