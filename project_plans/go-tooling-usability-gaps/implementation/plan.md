# Implementation Plan: go-tooling-usability-gaps

**Feature**: `split-sim --suggest` keeps every Go receiver type with its methods, including types declared only in `_test.go` files (AC6).
**Date**: 2026-12-10
**Status**: Ready for implementation
**ADRs**: None (no new dependency or non-standard technology)

Complexity 2 (assumed; `requirements.md` has no field). Case IDs such as A1, B3 and C1 refer to the tables in [`../research/pitfalls.md`](../research/pitfalls.md).

---

## Approach

Grouping and blocker detection both match methods to types by bare name, from model data that lacks two facts: the file's package clause, and whether a type is top-level. Collect both from source inside `split_sim`, build one receiver index from them, and use it in `suggest.rs` and `sections.rs`. Then let `--suggest` group test files by that index and attach any test-only group to a part that has source files.

Alternatives considered:

| Approach | Strength | Weakness | Verdict |
|---|---|---|---|
| Scoped receiver index shared by grouping and blockers | Grouping and blockers cannot disagree | `split_sim` parses each file for two extra facts | **Chosen** |
| Make `auto_assign_tests` follow receiver types | Also fixes hand-written partitions | Contradicts the criterion that an unlisted `foo_test.go` follows `foo.go` | Rejected |
| Simulate, then move files named in `method_separated_from_receiver_type` blockers and re-simulate | Reuses the existing detector | The detector reports false blockers (B1, B2, B4) and misses real ones (B3, C1, C3) | Rejected |

---

## Domain Glossary

| Term | Definition | Notes |
|------|-----------|-------|
| `FileDecls` | Per-file facts from the syntax tree: package clause name, top-level type names, top-level type aliases (alias to local target name) | New, `src/split_sim/receivers.rs` |
| `ReceiverKey` | `(package clause name, type name)`: the identity of a receiver type | `lib::fake` and `lib_test::fake` are different keys |
| `ReceiverTypes` | Index from `ReceiverKey` to its top-level type declarations and its methods | Single source of truth for grouping and blockers |
| `ReceiverGroups` | Result of `receiver_groups`: `groups`, `loose`, `test_only` | Replaces the current tuple |
| `groups` | File groups containing at least one source file with a type or method | Only these count toward the "at least two groups" gate |
| `loose` | Source files with no top-level type and no method | Unchanged meaning |
| `test_only` | Groups made only of `_test.go` files that must stay together | Never a part of their own |
| anchor | The part a `test_only` group joins: the one holding the `foo.go` counterpart of its lexically first member that has one, else part 0 | |

---

## Pattern Decisions

| Component | Pattern Chosen | Source | Alternative Rejected | Reason |
|-----------|---------------|--------|---------------------|--------|
| `ReceiverTypes` | One in-memory index built once per use (Transaction Script around it) | PoEAA | Separate matching logic in `suggest.rs` and `sections.rs` | The current bug class is exactly two matchers with different rules |
| `ReceiverKey` | Newtype struct | type-driven design | `format!("{package}::{name}")` string id | The string id merges `foo` and `foo_test` |
| Package scope | Package clause name (`lib`, `lib_test`) | Go spec | `(is_external_test_package, name)` bool from research; "declared in a non-test file" rule | The clause name is exact and also covers A6, where source files are `lib_test` too |
| Where the new facts live | `FileDecls` inside `split_sim` | Smallest blast radius | New fields on `SymbolNode` | Would change the cached model and every `SymbolNode` literal for one consumer |
| Grouping | Existing `crate::union_find` | in repo | `go_package_focus::file_clusters`, `go/packages` helper, `petgraph` | See `../research/build-vs-buy.md` |
| Test-only groups | Attach to a part after parts are named | | Add them to `groups`; append them to `loose` | The first can propose a tests-only part; the second breaks the `files == &loose` naming check (`suggest.rs:198`) |

---

## Extraction gaps: include or document

AC6 says "each receiver type with its methods", and these gaps split them **silently** (no blocker), so the default is to fix when the fix is local.

| Gap | Decision | Why |
|---|---|---|
| C1/C2 type alias receivers (`type G = Alpha`; `func (g *G) Extra()`) | **Fix** (Task 1.1.3b) | `FileDecls` already walks top-level type declarations; recording aliases and resolving the method's owner through them stays inside `split_sim` |
| C3/C5 parenthesized receivers (`func (a (*Alpha)) P()`, `*(Alpha)`) | **Fix** (Task 1.1.3a) | A few lines in `go_receiver_type_name`; today it returns the text `(*Alpha)` as a type name, which is wrong for every consumer |
| C4 receiver type declared in a generated file: the method files split from **each other** | **Fix**, no extra code | `ReceiverTypes` links methods sharing a key even when no declaration is visible; covered by a test |
| C4 the generated file itself is not placed in any part | **Document** | The model deliberately omits generated files (`arch_model.rs:474`); changing that affects every architecture check, and a split requires regenerating the file anyway |
| D1 function-local types merge unrelated files | **Fix**, via top-level filtering | Required for the main fix: otherwise table-test locals such as `tc` or `args` would chain test files together |

Documented limitations (added to `docs/split-sim.md` in Task 1.1.4a):

- A generated file declaring a receiver type is not placed or checked.
- A hand-written `--partition` that omits `_test.go` files still places them by filename; if that separates a test-only type from its methods, the blocker reports it and listing the files fixes it.
- Call and type references are still resolved by `package::name`; when `foo` and `foo_test` declare the same name, references resolve to the `foo` one.

---

## Tech Debt Disposition

None identified. There is no `research/architecture.md`, and the touched modules are small (`suggest.rs` 276 lines, `sections.rs` 392).

---

## Observability Plan

- **Logs / metrics / alerts**: none. Local read-only CLI analysis.

## Risk Control

- **Feature flag**: not gated.
- **Rollback procedure**: revert the commits.
- **Staged rollout**: full on merge.
- **Main risk**: `method_blockers` becomes quieter. Tests in Task 1.1.1b assert both that false blockers disappear and that real separations (existing test `separating_a_generic_type_from_its_method_is_a_blocker`, plus a new in-package test-only one) still report.

## Unresolved Questions

None.

## Dependency Visualization

```
1.1.1a receivers.rs ──> 1.1.1b blockers ──> 1.1.2a suggest ──> 1.1.3b aliases ──┐
                                                                                ├─> 1.1.4a backtest + docs ──> 1.1.4b gate
1.1.3a parenthesized receivers (independent) ───────────────────────────────────┘
```

---

## Review concern resolutions

Both reviews returned CONCERNS with no blockers. These amend the tasks below and win where they differ.

| Concern | Resolution | Task |
|---|---|---|
| Arch 1: the alias-declaring file is not tied to its methods | Alias-declaring files join the key's linked files and must share the method's part; the C1 test asserts it | 1.1.3b |
| Arch 2: `key_for(file_decls, name)` cannot resolve package-wide aliases | `key_for` is a `ReceiverTypes` method that always resolves aliases | 1.1.1a |
| Arch 3: duplicate-id tie-break is partial | Full order: non-`_test` clause, then top-level, then `(file, line)`; applies to methods too | 1.1.1b |
| Adv 1: moving a test-only group can strand test files that use its helpers | Documented limitation; do not claim a suggested split compiles | 1.1.4a |
| Adv 2: a generated type's methods split by hand reads feasible | Say so in the generated-file limitation | 1.1.4a |
| Adv 3: single-source-group fixtures pass vacuously | Every fixture has a second source type and asserts candidates are non-empty | 1.1.1b, 1.1.2a, 1.1.3 |
| Adv 4: nothing pushes or checks CI | Push and confirm CI `test` passes on PR #197 before review | 1.1.4b |
| Minor: no `ParenthesizedType` variant in `GoKind` | Add it | 1.1.3a |
| Minor: `--suggest` text omits the external-test note | Print each candidate's `coverage.notes` | 1.1.2a |
| Minor: anchor fallback differs from unlisted-test placement | Fallback is the lexically first part name | 1.1.2a |
| Minor: an alias-only file has no symbols | `ReceiverTypes::new` iterates `pkg.files` | 1.1.1a |
| Minor: field access through an alias receiver is dropped | Documented limitation: `resolve_field_access_edges` in `arch_model.rs` drops the access before `split_sim` sees it | 1.1.4a |

## Pre-mortem preventions

From [`pre-mortem.md`](pre-mortem.md). All are in scope and amend the tasks below.

| # | Risk | Prevention | Task |
|---|---|---|---|
| P1-1 | Verification is circular: grouping and blockers share one index | Independent oracle: a scratch `go/types` program checks that every method shares a part with its receiver type's file and no `.go` file goes missing. Zero violations over the corpus and the fixtures is the exit criterion | 1.1.4a |
| P1-2 | A file the model skips (generated-looking, or unparseable) takes its methods with it while the result reads feasible | `split_sim` detects package `.go` files absent from the model: abstain on a parse failure; for a generated-looking file that declares methods or types, group it by receiver, or emit a hard blocker. Test both | 1.1.5 (new) |
| P2-3 | Alias resolution too broad | Resolve through an alias only when no concrete declaration of that name exists in the clause; link an alias file only when a method uses that alias. One test each | 1.1.3b |
| P2-4 | A moved test-only group strands test files that use its helpers | Add a `coverage.notes` warning when a `_test.go` symbol is referenced from another part (supersedes "documented limitation" for Adv 1) | 1.1.2a |
| P3-5 | Relative `--path` silently empties `FileDecls` | Read the `norm`-ed path, abstain on read failure, run the reproduction with a relative `--path` | 1.1.2a, 1.1.4b |

---

## Triad review decisions

These are the latest amendments and win over any earlier text, including the limitation lists.

**Skipped files (Task 1.1.5a)**
- List the package directory's `.go` files in `split_sim/mod.rs`, from the model's repo root. Ignore names starting with `_` or `.`, files with `//go:build ignore`, and files whose package clause is neither the package's nor its `_test` form.
- Parse failure (`model.pruning.files_with_parse_errors`): abstain and name the file if it may declare a method or receiver type; otherwise an `unparsed_file` warning. (Amended after the backtest: Go 1.26 `new(value)` does not parse, and abstaining on files with no methods lost suggestions for two Kubernetes packages.)
- Standard Go generated header (`^// Code generated .* DO NOT EDIT\.$`) with methods or receiver types: a **warning** note naming the file ("regenerate after splitting"). A hard blocker would mark most generated-code packages infeasible.
- Skipped by the model's looser heuristic but without that header, and declaring a method or receiver type: **hard blocker** `unanalyzed_file` naming the file.
- A skipped file is never added to `partitions` or `result.parts`.
- The `unanalyzed_file` detail states cause and fix: a line contains "do not edit" or "code generated" without the standard header; reword it so the file is analyzed, or add the header if it really is generated.
- `SuggestResult` gains `abstained: Option<String>` (candidates empty), rendered as a top-level `ABSTAINED: <reason>` line.
- Oracle: files reported by `unanalyzed_file`, and skipped files with no methods or types, are not violations.

**`--suggest` abstain and text output**
- Check read and parse failures before the `groups.len() < 2` gate; print `ABSTAINED:` naming the file. A read failure never defaults to empty `FileDecls`.
- Under each verdict, print hard blocker details (first 5, then `(+N more)`) and candidate-specific warnings (stranded test helper, external test file, generated file) as `WARNING:` lines. Print generic caveats once.

**Order and tasks**
- `(1.1.1a | 1.1.3a) -> 1.1.1b -> 1.1.2a -> 1.1.3b -> 1.1.5a -> 1.1.4a -> 1.1.4c -> 1.1.4b`: 9 tasks.
- New Task 1.1.4c: the `go/types` oracle. Exit criterion is zero violations (warnings from generated files excepted).
- 1.1.3a also touches `src/node_kind.rs`; 1.1.3b may touch `suggest.rs` and `sections.rs`.
- The backtest records before/after wall time. Parse each file once for `FileDecls`.
- The anchor fallback is the lexically first part name. No suggested split is claimed to compile.

---

## Phase 1: Keep receiver types with their methods

### Epic 1.1: AC6

**Goal**: no `--suggest` candidate separates a type from its methods, and no `method_separated_from_receiver_type` blocker is false because of a same-named type.

#### Story 1.1.1: One scoped receiver index for blockers
**As a** `split-sim` user, **I want** methods matched only to types in their own package clause, **so that** a test double does not make a valid split look infeasible.

**Acceptance Criteria**:
- External test packages are not merged with in-package types of the same name (B1, B2).
  - *Given* `beta.go` declaring `lib::Beta` and `zzz_test.go` (`package lib_test`) declaring its own `Beta` with method `Z`, *When* `--suggest` runs, *Then* no candidate has a `method_separated_from_receiver_type` blocker.
- A real separation still reports.
  - *Given* `helpers_test.go` with `type fake struct{}` and `beta_test.go` with `func (f *fake) Run()`, *When* run with `--partition a=alpha.go,helpers_test.go --partition b=beta.go,beta_test.go`, *Then* the result has a `method_separated_from_receiver_type` blocker naming `fake.Run`.

**Files**: `src/split_sim/receivers.rs` (new), `src/split_sim/scan.rs`, `src/split_sim/mod.rs`, `src/split_sim/sections.rs`, `src/split_sim/refs.rs`, `src/split_sim/tests.rs`

##### Task 1.1.1a: Add `FileDecls` and `ReceiverTypes` (S)
- New `receivers.rs`:
  - `FileDecls { package: String, types: BTreeSet<String>, aliases: BTreeMap<String, String> }` (`aliases` stays empty until 1.1.3b).
  - `file_decls(src: &str) -> FileDecls`, using `crate::go_syntax::{parse, package_name}`. Visit only **direct children** of the root: `type_declaration` then `type_spec`.
  - `ReceiverKey { package, type_name }` (derive `Ord`).
  - `ReceiverTypes::new(root, pkg, decls_for_file)` building `declarations: BTreeMap<ReceiverKey, Vec<&SymbolNode>>` (only `Type`/`Interface` symbols whose name is in that file's `types`) and `methods: BTreeMap<ReceiverKey, Vec<&SymbolNode>>` (keyed by the method file's clause and `parent`). `decls_for_file` is a closure so both `ctx.scans` and `suggest` can supply it.
  - `key_for(file_decls, type_name) -> ReceiverKey`.
- `scan.rs`: add `decls: FileDecls` to `FileScan`, filled in `scan()`.
- `mod.rs`: `mod receivers;`.
- Unit tests: top-level vs. function-local type; grouped `type ( ... )` block; `lib` vs. `lib_test`.
- Files: `src/split_sim/receivers.rs`, `src/split_sim/scan.rs`, `src/split_sim/mod.rs`

##### Task 1.1.1b: Use the index in blocker and symbol lookup (S)
- `sections.rs` `method_blockers`: for each key with declarations, report a method only when **no** declaration of that key is in the method's part (build-tag variants have several; `build_tag` blockers still fire for them). Name the first declaration by `(file, line)` in the message. Keep the kind and message format.
- `sections.rs` `field_blockers`: resolve the type with the accessing file's key, same "no declaration in this part" rule.
- `refs.rs` `Ctx::symbols()`: on duplicate ids, make the winner deterministic: a top-level declaration in a non-`_test` package clause beats an external-test or function-local one.
- Tests: B1 (both filenames `aaa_test.go`, `zzz_test.go`), B2, the explicit-partition real separation above, and an xtest type sharing a name with a source struct with an unexported field (no `shared_unexported_state`).
- Files: `src/split_sim/sections.rs`, `src/split_sim/refs.rs`, `src/split_sim/tests.rs`

#### Story 1.1.2: `--suggest` groups test-only types
**As a** `split-sim` user, **I want** test files that share a type kept in one part, **so that** the suggested split compiles.

**Acceptance Criteria**:
- AC6: a type and its methods share a part when declared in source files, `_test.go` files, or both (A1-A8).
  - *Given* `alpha.go` (`type Alpha` + method), `beta.go` (`type Beta` + method), `helpers_test.go` (`type fake struct{}`), `beta_test.go` (`func (f *fake) Run()`), *When* `--suggest` runs, *Then* candidate 1's part `beta` lists `beta.go`, `beta_test.go` and `helpers_test.go`, and no candidate has a `method_separated_from_receiver_type` blocker.
- `export_test.go` methods on source types stay fixed, including when the same file also declares a test-only type (A7).
  - *Given* `export_test.go` with `func (a *Alpha) Peek()` and `type fake struct{}`, and `beta_test.go` with `func (f *fake) Run()`, *When* `--suggest` runs, *Then* one part lists `alpha.go`, `export_test.go` and `beta_test.go`.
- Generic receivers stay fixed.
  - *Given* `stack.go` with `type Stack[T any] struct{ n int }` and `push.go` with `func (s *Stack[T]) Push(v T) {}`, *When* `--suggest` runs, *Then* both are in one part.
- An explicit `--partition` assignment still overrides auto-assignment.
  - *Given* the AC6 fixture, *When* `--partition a=alpha.go,helpers_test.go --partition b=beta.go` runs, *Then* `parts["a"]` contains `helpers_test.go`.
- Unrelated and single-file test files stay unlisted (`tests.rs:589`, `tests.rs:902`).
  - *Given* `fake_test.go` (`package lib_test`) declaring `Server` and `Client` with their methods, *When* `--suggest` runs, *Then* no candidate partition lists `fake_test.go`.

**Files**: `src/split_sim/suggest.rs`, `src/split_sim/mod.rs`, `src/split_sim/tests.rs`

##### Task 1.1.2a: Rewrite `receiver_groups` and attach test-only groups (M)
- Delete `test_file_methods`. Read each package file with `super::read_regular_in_root(&model.repo_root, f)` into `FileDecls` (default on failure; `run` already abstains on unreadable files). Build `ReceiverTypes`.
- For each key, the linked files are those with a declaration or a method. Union:
  - every linked **source** file (current behaviour);
  - linked **test** files only when the key has at least one method **and** spans two or more files. This keeps single-file doubles and unrelated test files unlisted.
- Do the union over keys, not per file, so one file bridges all its keys (A7).
- Split components into `groups` (has a source file) and `test_only`. `loose` is source files in no key.
- Keep the `groups.len() < 2` gate and all three proposal shapes based on `groups` and `loose` only.
- After each proposal's `PartitionSpec`s are built and named, append each `test_only` group (bare names) to its anchor part.
- For each listed external-test file, push the existing "external test file ... imports the full package" note into `result.coverage.notes`. Extract the message from `auto_assign_tests` into a helper in `mod.rs` so both use it; otherwise listing the file would drop the warning.
- Do not change `auto_assign_tests` placement.
- Update the doc comments on `receiver_groups` and `suggest`.
- Tests (extend with `lib_model`, `assert_no_separated_methods`, `part_holding`; assert all candidates):
  - Table test for A1-A6 and A8 (A8: only assert no method blocker; `build_tag` blockers are expected).
  - A7.
  - B3 and B4: the xtest method file shares a part with the xtest type's file.
  - D1: two source files, each with its own top-level type and a function-local `type row`, land in different groups; two test files with a local `type tc` stay unlisted.
  - C4: generated type file, methods in `gen_methods.go` and `export_test.go` share a part.
  - Three source groups plus a loose file plus a test-only group whose counterpart is the loose file: the group follows it in all three candidates, and the loose part in candidates 1 and 3 is still named `helpers`.
  - Explicit-partition override.
- Files: `src/split_sim/suggest.rs`, `src/split_sim/mod.rs`, `src/split_sim/tests.rs`

#### Story 1.1.3: Receivers written through parentheses or an alias
**As a** `split-sim` user, **I want** these receivers matched to their real type, **so that** a split is not reported feasible when Go would reject it.

**Acceptance Criteria**:
- A parenthesized receiver belongs to its base type.
  - *Given* `alpha.go` with `type Alpha` and `delta.go` with `func (a (*Alpha)) Paren() {}`, *When* `--suggest` runs, *Then* both files are in one part.
- An alias receiver belongs to the aliased type.
  - *Given* `alpha.go` with `type Alpha`, `gamma.go` with `type G = Alpha`, `delta.go` with `func (g *G) Extra() {}`, *When* `--partition a=alpha.go,gamma.go --partition b=beta.go,delta.go` runs, *Then* a `method_separated_from_receiver_type` blocker is reported; and `--suggest` puts `alpha.go` and `delta.go` in one part.

**Files**: `src/symbol_extract.rs`, `src/split_sim/receivers.rs`, `src/split_sim/tests.rs`

##### Task 1.1.3a: Unwrap parenthesized receiver types (XS)
- In `go_receiver_type_name` (`symbol_extract.rs:340`), loop while the node is `PointerType` or `ParenthesizedType`, then apply the existing `GenericType` step.
- Unit tests: `(*Alpha)`, `*(Alpha)`, `(Alpha)`, `(*Stack[T])`.
- Files: `src/symbol_extract.rs`

##### Task 1.1.3b: Resolve alias receivers (XS)
- `file_decls`: also record direct `type_alias` nodes whose target, after unwrapping pointer and parentheses, is a plain `type_identifier`. Skip qualified (other-package) targets.
- `ReceiverTypes`: merge aliases per package clause and resolve each method's owner through them before building its key. Bound the chain by the alias count so invalid cyclic input terminates.
- Tests: C1 (both assertions above), C2 (`export_test.go` aliasing `Beta`, which is not the first part), alias of an alias.
- Files: `src/split_sim/receivers.rs`, `src/split_sim/tests.rs`

#### Story 1.1.5: Files the model skips are never silently dropped
**As a** `split-sim` user, **I want** to be told when a file with methods is outside the analysis, **so that** "feasible" is not reported for a split Go would reject.

**Acceptance Criteria**:
- *Given* a package `.go` file that fails to parse, *When* `split-sim` runs, *Then* it abstains and names the file.
- *Given* a file skipped as generated-looking that declares a method on a package type, *When* `--suggest` runs, *Then* the file shares that type's part, or the result carries a hard blocker naming it.

##### Task 1.1.5a: Detect skipped files (S)
- In `split_sim`, compare the package directory's `.go` files with `pkg.files`. Apply the criteria above.
- Tests: one per criterion (P1-2 fixtures in `pre-mortem.md`).
- Files: `src/split_sim/mod.rs`, `src/split_sim/suggest.rs`, `src/split_sim/tests.rs`

#### Story 1.1.4: Backtest, document, verify
**As a** maintainer, **I want** before/after numbers on real Go code, **so that** every changed result is explained.

**Acceptance Criteria**:
- Backtest recorded, as `CLAUDE.md` requires.
  - *Given* a release build of the pre-change commit and one of the finished branch, *When* both run `--suggest --format json` on the same corpus packages, *Then* `docs/split-sim.md` records the counts and a cause for every package whose output differs.
- The other 21 acceptance criteria do not regress, and CI `test` on PR #197 passes.
  - *Given* the finished branch, *When* `cargo test` runs and CI runs on PR #197, *Then* both pass.

**Files**: `docs/split-sim.md`

##### Task 1.1.4a: Before/after backtest and docs (S)
- Baseline: the commit before the first implementation commit, built in a separate worktree (model: `scripts/fan-in-out-backtest.sh`), output outside `/tmp`. Keep the driver script in the scratchpad and quote the command in the doc.
- Corpus: `~/code/github.com/tstapler/stapler-squad`, and `staging/src/k8s.io/{apimachinery,client-go,apiserver}` under `~/code/github.com/kubernetes/kubernetes` (each is its own module root for `--path`). Run every directory that has at least two non-test `.go` files and one `_test.go` file.
- Record, before and after: packages run; packages with candidates; abstentions; candidates with a `method_separated_from_receiver_type` blocker; `shared_unexported_state` blocker count; feasible candidates; packages whose partitions changed.
- Expected: zero method blockers in suggested candidates after. Explain any that remain, and every changed partition (test-only type grouped, local type no longer merging, alias, parenthesized receiver, same-named xtest type). An unexplained change blocks the task.
- Count parenthesized receivers in the corpus, because `go_receiver_type_name` also feeds other checks. If any exist, diff those checks' output on the affected repo too.
- `docs/split-sim.md`: add a short `--suggest` grouping description, the three documented limitations, and the backtest numbers.
- Files: `docs/split-sim.md`

##### Task 1.1.4b: Verification gate (XS)
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
- Recreate the reproduction on disk, confirm `go vet ./...` passes on it, run `--suggest`, and show the output.
- Confirm `tests.rs` assertions at lines 589 and 902 (line numbers as of `92bc89f`) are unmodified and passing.
- Files: none

---

## Effort estimate

| Story | Tasks | Class | Raw tokens | Output share | CU | Wall-clock blocker |
|---|---|---|---|---|---|---|
| 1.1.1 receiver index and blockers | 2 | S + S | 110k | 12% | 163k | None |
| 1.1.2 suggest grouping | 1 | M | 130k | 12% | 192k | None |
| 1.1.3 parentheses and aliases | 2 | XS + XS | 45k | 12% | 67k | None |
| 1.1.4 backtest and gate | 2 | S + XS | 75k | 8% | 99k | Corpus run time; CI on PR #197 |
| **Total** | **7** | | **360k** | | **521k** | |

- With the ×1.5-2 verification multiplier: about 0.8-1.0M CU (Medium band). Bands and weights INFERRED, with no cache discount; recalibrate after the first implementer run.
- **Critical path**: 6 agent waves (1.1.1a with 1.1.3a in parallel; then 1.1.1b, 1.1.2a, 1.1.3b, 1.1.4a, 1.1.4b). `tests.rs` is shared, so those are serial.
- **Overrun checkpoint**: report if spend exceeds the CU for completed stories by more than 25%.
- **Wall-clock blockers**: corpus backtest run (implementer); CI on PR #197 (GitHub Actions); human review and merge (owner).
