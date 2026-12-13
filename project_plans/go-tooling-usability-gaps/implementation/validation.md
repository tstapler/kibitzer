# Validation Plan: go-tooling-usability-gaps

**Date**: 2026-12-10

## Happy Path Scenario

Given a package where `alpha.go` and `beta.go` each declare a type with a method, `helpers_test.go` declares `type fake struct{}` and `beta_test.go` declares `func (f *fake) Run()`, when the user runs `split-sim --suggest`, then `helpers_test.go` and `beta_test.go` are in the same part as `beta.go` and no candidate reports `method_separated_from_receiver_type`.

## Rules for every new fixture test

- Include two unrelated source types, and assert the candidate list is non-empty. With one group, `suggest` returns no candidates and "no blocker" passes vacuously.
- Assert that files share a part in **every** candidate, not only that no blocker fired. Cases B3, C1, C3 and C4 separate files without a blocker today. `part_holding` reads only candidate 1, so add an `assert_same_part(&r, &[files])` helper.
- Give each `lib_model` call a unique tag; the temp directory name is built from it.

Case IDs (A1, B3, C1, D1) refer to [`../research/pitfalls.md`](../research/pitfalls.md).

## Requirement to Test Mapping

Requirements:

- REQ-1: AC6, a receiver type and all its methods share a part (source, `_test.go`, or both)
- REQ-2: generic receivers stay fixed
- REQ-3: `export_test.go` methods on source types stay fixed
- REQ-4: explicit `--partition` overrides auto-assignment (AC2)
- REQ-5: `package foo_test` types are not merged with in-package types of the same name
- REQ-6: CI `test` check on PR #197 passes
- REQ-7: AC1-5 and AC7-22 do not regress

IDs: U = new unit test, F = new fixture test (writes files, builds the model), E = existing test that must pass unmodified, V = verification step.

### REQ-1

| ID | Test File | Test Name | Type | Scenario |
|----|-----------|-----------|------|----------|
| U1 | `src/split_sim/receivers.rs` | `file_decls_lists_only_top_level_types` | Unit | Happy: top-level and grouped `type ( ... )` names listed in `FileDecls.types`; function-local type absent |
| U3 | `src/split_sim/receivers.rs` | `file_decls_records_local_aliases_and_skips_qualified_targets` | Unit | `type G = Alpha` and `type P = *Alpha` recorded; `type Q = other.T` skipped |
| U4 | `src/split_sim/receivers.rs` | `key_for_resolves_alias_chains_and_terminates_on_a_cycle` | Unit | `ReceiverTypes::key_for` resolves an alias of an alias declared in another file; `type A = B; type B = A` returns |
| U5 | `src/symbol_extract.rs` | `go_receiver_type_name_unwraps_parentheses_and_pointers` | Unit | `(*Alpha)`, `*(Alpha)`, `(Alpha)`, `(*Stack[T])` give the base name |
| F1 | `src/split_sim/tests.rs` | `suggest_keeps_a_test_only_type_with_its_methods` | Integration | Happy, table over A1-A6 and A8. A1: part `beta` lists `beta.go`, `beta_test.go`, `helpers_test.go`. A8: do not assert feasible (`build_tag` blockers expected) |
| F2 | `src/split_sim/tests.rs` | `separating_a_test_only_type_from_its_method_is_a_blocker` | Integration | Error: `a=alpha.go,helpers_test.go b=beta.go,beta_test.go` reports a blocker naming `fake.Run`. Second case: test files omitted from the flags and placed apart by filename (A2) also reports it |
| F3 | `src/split_sim/tests.rs` | `test_only_group_follows_its_anchor_in_every_candidate` | Integration | Three source groups, loose `util.go`, `test_only` group anchored on `util_test.go`: group follows `util.go` in all three candidates; loose part in candidates 1 and 3 is still named `helpers` |
| F4 | `src/split_sim/tests.rs` | `unanchored_test_only_group_joins_the_lexically_first_part` | Integration | No member has a counterpart, and the largest group's part (`zeta`) is not lexically first: group joins `alpha` |
| F5 | `src/split_sim/tests.rs` | `suggest_does_not_group_by_function_local_types` | Integration | D1: two source files with a local `type row` stay in different parts; two test files with a local `type tc` stay unlisted |
| F6 | `src/split_sim/tests.rs` | `suggest_keeps_methods_of_a_generated_type_together` | Integration | C4: type in a generated file; `gen_methods.go` and `export_test.go` share a part |
| F7 | `src/split_sim/tests.rs` | `suggest_keeps_a_parenthesized_receiver_with_its_type` | Integration | C3: `func (a (*Alpha)) Paren()` in `delta.go` shares `alpha.go`'s part |
| F8 | `src/split_sim/tests.rs` | `suggest_keeps_alias_receiver_methods_with_the_aliased_type` | Integration | C1: `alpha.go`, `gamma.go` (alias only, no symbols), `delta.go` share a part. C2: `export_test.go` aliasing `Beta` lands with `beta.go`. Alias of an alias |
| F9 | `src/split_sim/tests.rs` | `separating_an_alias_receiver_method_is_a_blocker` | Integration | Error: method separated from the aliased type reports a blocker; method separated from the alias-declaring file also reports one |

### REQ-2

| ID | Test File | Test Name | Type | Scenario |
|----|-----------|-----------|------|----------|
| E1 | `src/split_sim/tests.rs` | `suggest_keeps_a_generic_type_with_its_methods` | Integration | Happy: `Stack[T]` stays with `Push` |
| E2 | `src/split_sim/tests.rs` | `separating_a_generic_type_from_its_method_is_a_blocker` | Integration | Error: explicit separation still reports |

### REQ-3

| ID | Test File | Test Name | Type | Scenario |
|----|-----------|-----------|------|----------|
| E3 | `src/split_sim/tests.rs` | `suggest_keeps_test_file_methods_with_their_receiver_type` | Integration | Happy: `export_test.go` and `client_test.go` extensions |
| E4 | `src/split_sim/tests.rs` | `suggest_joins_types_that_one_test_file_extends` | Integration | One test file bridges two source types |
| F10 | `src/split_sim/tests.rs` | `suggest_joins_a_source_type_and_a_test_only_type_in_export_test` | Integration | A7: `alpha.go`, `export_test.go`, `beta_test.go` share a part |
| F11 | `src/split_sim/tests.rs` | `separating_an_export_test_method_from_its_source_type_is_a_blocker` | Integration | Error: explicit separation of `export_test.go` from `alpha.go` reports |

### REQ-4

| ID | Test File | Test Name | Type | Scenario |
|----|-----------|-----------|------|----------|
| F12 | `src/split_sim/tests.rs` | `explicit_partition_overrides_test_only_grouping` | Integration | Happy: `a=alpha.go,helpers_test.go b=beta.go` keeps `helpers_test.go` in `parts["a"]` |
| E6 | `src/split_sim/tests.rs` | `explicit_test_file_assignment_beats_auto_assignment` | Integration | Existing AC2 check |
| E7 | `src/split_sim/tests.rs` | `unlisted_test_file_follows_its_source_file` | Integration | `auto_assign_tests` placement unchanged |

The error path is F2: an explicit assignment that separates a type from its method is honored and reported.

### REQ-5

| ID | Test File | Test Name | Type | Scenario |
|----|-----------|-----------|------|----------|
| U2 | `src/split_sim/receivers.rs` | `receiver_key_differs_between_a_package_and_its_external_test_package` | Unit | `lib::fake` and `lib_test::fake` are distinct `ReceiverKey`s |
| F13 | `src/split_sim/tests.rs` | `same_named_external_test_type_causes_no_blocker` | Integration | Happy: B1 with the xtest file named `aaa_test.go` and `zzz_test.go`; B2 |
| F14 | `src/split_sim/tests.rs` | `suggest_keeps_external_test_methods_with_the_external_test_type` | Integration | B3 and B4: xtest method file shares a part with the xtest type's file |
| F15 | `src/split_sim/tests.rs` | `separating_an_external_test_method_blames_its_own_package_type` | Integration | Error: B4 split by hand; the blocker names `i_test.go`, not `h_test.go` |
| F16 | `src/split_sim/tests.rs` | `same_named_declarations_resolve_to_the_in_package_one` | Integration | xtest type shadowing a source struct with an unexported field gives no `shared_unexported_state`; a same-named method on both sides resolves to the non-`_test` one regardless of filename order |
| F17 | `src/split_sim/tests.rs` | `listed_external_test_file_keeps_its_import_warning_in_text_output` | Integration | A `test_only` xtest file listed by `--suggest` still produces the "external test file" note, in `coverage.notes` and in `suggest::render_text` |
| E5 | `src/split_sim/tests.rs` | `suggest_ignores_a_test_double_that_reuses_a_type_name` | Integration | Single-file double stays unlisted |
| E10 | `src/split_sim/tests.rs` | `orphan_and_external_test_files_are_noted_not_abstained` | Integration | Note text survives its extraction into a helper |

### REQ-6 and REQ-7

| ID | Where | Check | Type | Scenario |
|----|-------|-------|------|----------|
| E8 | `src/split_sim/tests.rs` | `suggest_offers_three_candidates_for_three_type_groups_plus_helpers` | Integration | REQ-7: candidate shapes unchanged |
| E9 | `src/split_sim/tests.rs` | `output_is_deterministic_and_matches_committed_snapshots` | Integration | REQ-7: no snapshot drift; do not set `UPDATE_EXPECTED` |
| V1 | scratch fixture | `go vet ./...`, then `kibitzer architecture split-sim ex.com/ss/lib --path <fixture> --suggest` | Manual end-to-end | REQ-1: the happy path scenario through the real CLI |
| V2 | corpus (plan Task 1.1.4a) | before/after `--suggest --format json` | Backtest | REQ-7: every changed partition explained; zero method blockers after, or each explained |
| V3 | local | `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` | Gate | REQ-7 |
| V4 | GitHub | push, then `gh pr checks 197` | CI | REQ-6 |

### Pre-mortem additions (REQ-1)

| ID | Test File | Test Name | Type | Scenario |
|----|-----------|-----------|------|----------|
| F18 | `src/split_sim/tests.rs` | `unparseable_package_file_abstains` | Integration | P1-2: abstain and name the file |
| F19 | `src/split_sim/tests.rs` | `generated_looking_file_with_methods_is_not_dropped` | Integration | P1-2: same part as its type, or a hard blocker |
| F20 | `src/split_sim/tests.rs` | `alias_does_not_override_a_concrete_declaration` | Integration | P2-3: alias in one build variant, struct in the other; unused aliases link nothing |
| F21 | `src/split_sim/tests.rs` | `stranded_test_helper_is_warned` | Integration | P2-4: `coverage.notes` names the cross-part `_test.go` reference |
| V5 | scratch `go/types` program | method/receiver oracle over corpus and fixtures | Backtest | P1-1: zero violations |

## UX Acceptance Tests

Omitted: CLI-only change, no `design/ux.md`. V1 and F17 cover the text output.

## Migration Test

N/A: no Migration Plan in `plan.md`.

## Not Covered

| Item | Why |
|------|-----|
| Field access through an alias receiver (resolution table, "Resolve through `key_for` in `field_blockers`") | **Plan gap.** The access never reaches `field_blockers`: `receiver_type` is the alias name (`symbol_extract.rs:1328`), and `resolve_field_access_edges` drops sites whose receiver type declares no such field (`arch_model.rs:905-916`). Inferred from code, not run. Either document it as a limitation or add an `arch_model.rs` change with a test |
| A suggested split compiles | Documented limitation: moving a `test_only` group can strand test files that use its helpers. No test performs a split and compiles it |
| Generated file declaring a receiver type is not placed; separating its methods by hand reads feasible | Documented limitation. F6 covers only the `--suggest` grouping |
| Call and type references between `foo` and `foo_test` names resolve to `foo` | Documented limitation |
| REQ-6 before push | Only V4 can show it |
| Per-AC test audit for AC1-5 and AC7-22 | Not done; REQ-7 relies on the existing suite plus V2. AC10 is documentation |

## Test Stack

- **Unit**: Rust built-in `#[test]` with `assert!` / `assert_eq!`
- **Integration**: same harness; temp-directory Go fixtures through `lib_model`, no test doubles
- **E2E**: manual CLI run (V1)

## Coverage Targets and How to Measure

| Stack | Coverage command | Target |
|---|---|---|
| Rust | `cargo llvm-cov --summary-only` (`cargo-tarpaulin` is not installed here) | At least 80% line on `split_sim/receivers.rs` and `split_sim/suggest.rs` |

Focused run during implementation: `cargo test split_sim`.
