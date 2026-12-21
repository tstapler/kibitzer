# Architecture Review: go-tooling-usability-gaps
**Date**: 2026-12-10
**Verdict**: CONCERNS

Checked against `src/split_sim/` and `src/symbol_extract.rs` in this worktree. There is no
architecture constitution (`docs/adr/` does not exist). `kibitzer run src/split_sim --trigger batch`
reported only advisory file-size, function-length, nesting, literal and unmatched-component findings.
The design (one scoped receiver index shared by grouping and blockers, test-only groups attached
after naming, no new dependency) matches `research/build-vs-buy.md` and is sound.

## Blockers

None.

## Concerns

- [ ] Task 1.1.3b / Story 1.1.3: the file declaring an alias is not tied to the methods that use it. In the C1 fixture, `gamma.go` (`type G = Alpha`) has no model symbol, so it stays `loose` and candidate 1 puts it in `helpers`, away from `delta.go` (`func (g *G) Extra()`). `scan.rs` records only var/const uses, so no reference, cycle or blocker would appear, and a split that does not compile can be reported FEASIBLE (inferred from code, not run). The acceptance criterion only checks `alpha.go` and `delta.go`. Remediation: have `ReceiverTypes` record, per key, the files declaring each alias that a method resolves through; union them in `receiver_groups` and require them in the method's part in `method_blockers`. Assert that `gamma.go` shares the part in the `--suggest` test.
- [ ] Tasks 1.1.1a, 1.1.1b, 1.1.3b: `key_for(file_decls, type_name)` takes one file's facts, but alias resolution needs the merged per-package alias map held by `ReceiverTypes`. As specified, `field_blockers` would build its key without resolving aliases and could disagree with `method_blockers`. Remediation: make it a method, `ReceiverTypes::key_for(&self, decls, name)`, that always resolves, and use it for methods, field accesses and grouping.
- [ ] Task 1.1.1b: the `Ctx::symbols()` tie-break is defined for a "top-level declaration", but method ids (`pkg::fake.Run`) also collide between `foo` and `foo_test`, and `FileDecls.types` says nothing about methods. Remediation: state the order as (non-`_test` clause, then top-level for types, then `(file, line)`), and add a test with a same-named method on both sides.

## Nitpicks

- Task 1.1.2a: `FileDecls::default()` on a read failure gives `package: ""`, a key that matches across unrelated unreadable files. Skip the file (`Option<FileDecls>`) instead.
- Task 1.1.1a: `FileScan.external_test` becomes derivable from `decls.package`; derive it so the two cannot drift. Using both `package_name` and `parse` also parses each file twice, so read the clause from the one tree.
- Task 1.1.1a: `scan.rs`'s module comment describes a line-oriented heuristic scan; update it when adding syntax-tree facts.
- Task 1.1.2a: `receiver_groups` (50 lines) and `suggest` (70 lines) are already over the length check. Put key linking and anchor attachment in separate functions, which also allows unit tests without a temp directory.
- Task 1.1.2a: say explicitly that a test file in no qualifying key is dropped before components are split, so it cannot become a one-file `test_only` group.
- Tech Debt Disposition: "touched modules are small" omits `mod.rs` (635 lines) and `tests.rs` (905), both over the file-size check. Putting new unit tests in `receivers.rs` avoids growing `tests.rs` further.
