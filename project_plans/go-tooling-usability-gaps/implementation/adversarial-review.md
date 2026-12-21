# Adversarial Review: go-tooling-usability-gaps

**Date**: 2026-12-10
**Verdict**: CONCERNS

Checked by reading `suggest.rs`, `sections.rs`, `refs.rs`, `scan.rs`, `split_sim/mod.rs`, the relevant parts of `symbol_extract.rs`, `arch_model.rs` and `tests.rs`, and the PR #197 check status. No fixtures were run, so behavior claims below are inferred from code.

## Blockers

None. The core design (one package-clause-scoped, top-level-only receiver index) matches the root cause in the source and covers the AC6 reproduction.

## Concerns

- [ ] **Moving a test-only group can break other test files, and the candidate still reads FEASIBLE.** Grouping follows receiver links only. If `alpha_test.go` calls `newFake()` from `helpers_test.go`, moving `helpers_test.go` to `beta` (today it goes to the lexically first part, `mod.rs:255-259`) leaves that call unresolvable. Identifiers in `_test.go` files cannot be imported even when exported, but `exported_surface` (`sections.rs:97-123`) only lists them under `must_export`, and `feasible` ignores that (`mod.rs:507-510`). The gap exists today; the new anchor rule changes which splits hit it, and Story 1.1.2 promises "the suggested split compiles". — Add a warning when a `must_export` symbol is defined in a `_test.go` file, or list it as a fourth documented limitation and drop the compile claim. Either way, count these before and after in the Task 1.1.4a backtest.
- [ ] **Grouping and blockers still disagree when the type is in a generated file (C4).** `ReceiverTypes` links methods that share a key with no visible declaration, but Task 1.1.1b reports blockers only "for each key with declarations". A hand-written partition that separates `gen_methods.go` from `export_test.go` stays feasible with no blocker, although Go rejects it. This contradicts the stated strength of the chosen approach ("cannot disagree"), and the documented limitation ("not placed or checked") does not say the method files go unchecked. — In `method_blockers`, also report a declaration-less key whose methods span more than one part, with a test; or state this in the limitation.
- [ ] **Several acceptance fixtures yield no candidates.** `suggest` returns early when `groups.len() < 2` (`suggest.rs:158`). The B1 fixture (`beta.go` + `zzz_test.go`), the generic one (`stack.go` + `push.go`) and the parenthesized one (`alpha.go` + `delta.go`) each have one source group. "No candidate has a blocker" then passes vacuously, including for the external-test-package requirement, and "both are in one part" cannot be asserted. — Add a second unrelated source type to each (as `pitfalls.md` and `generic_stack_model` do) and assert through `assert_no_separated_methods`, which requires a non-empty candidate list.
- [ ] **The CI requirement has no task that can satisfy it.** The `test` check on PR #197 is failing now: `hook_should_FallBackWithinBound_And_ReplaceDaemon_When_HolderIsStopped` panics at `tests/daemon_spawn.rs:378` on `e3fb05d`. The apparent fix, `1284695`, is local only (branch is 3 commits ahead of origin). Task 1.1.4b runs local commands and no task pushes or reads the check. — Add a final step: push the branch, then confirm with `gh pr checks 197`; note that `1284695` is the intended fix and verify that it is.

## Minors

- `GoKind` appears to have no `ParenthesizedType` variant (no match for it in `src/`), so Task 1.1.3a also has to add one; the file list names only `symbol_extract.rs`.
- `suggest::render_text` never prints `result.coverage.notes`, so the external-test warning preserved in Task 1.1.2a is visible only in JSON output.
- An unanchored test-only group goes to part 0, while unlisted test files go to the lexically first part name (`mod.rs:334-338`). Counterpart-less helper files can end up apart; using the same rule for both would avoid it.
- `ReceiverTypes::new` must iterate `pkg.files`, not `pkg.symbols`, to collect aliases: a file holding only `type G = Alpha` has no symbols.
- Field accesses through an alias receiver are keyed by the alias name and dropped by `resolve_field_access_edges` (`arch_model.rs:904-928`), so `shared_unexported_state` still misses them. The method blocker covers most cases.
