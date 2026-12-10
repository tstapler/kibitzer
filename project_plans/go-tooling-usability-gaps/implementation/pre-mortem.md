# Pre-mortem: go-tooling-usability-gaps
**Date**: 2026-12-10

## Failure Modes

| # | Failure | First Symptom | Prevention | Severity |
|---|---------|--------------|------------|----------|
| 1 | A fourth review finds another Go layout that separates a type from its methods, because every check is a hand-picked fixture or kibitzer's own blocker. Grouping and blockers will share one index, so a case the index misses is missed by both, and the backtest's "zero method blockers" still passes. | The reviewer's fixture passes `go vet`, `--suggest` says FEASIBLE with no blocker, and the type and method are in different parts. | Add an oracle that does not use `ReceiverTypes`: a scratch Go program using `go/types` that resolves each method's receiver base type (through aliases) and checks that the declaring file and the method's file share a part in every candidate, and that every `.go` file in the directory is in a part (or is an unlisted test file that `result.parts` places). Run it in Task 1.1.4a on every corpus package and on a generated matrix of fixtures (type, method, alias, each placed in source, in-package test with and without counterpart, external test, build-tagged, generated). | P1 |
| 2 | Files dropped from the model take their methods with them. `looks_generated` matches "do not edit" or "code generated" on any line (`arch_model.rs:324`), and a file tree-sitter cannot parse is skipped before it reaches `pkg.files` (`arch_model.rs:481-494`). The plan documents only a generated file that *declares* a receiver type. | A method file is absent from `result.parts` while the candidate reads FEASIBLE. Reproduced on the current build (see below). | Add a task: in `split_sim`, find the package directory's `.go` files that the model skipped. Abstain on a parse failure. For a skipped file, read its receivers and types with `FileDecls` and group it, or emit a hard blocker naming it. Do not change `looks_generated` globally. Add both reproductions as tests. | P1 |
| 3 | Alias resolution (Task 1.1.3b) is applied too broadly. (a) With `type Handle = Alpha` under `!alt` and `type Handle struct{}` plus its method under `alt`, merging aliases per package moves the method to `Alpha`, away from the struct. The current build groups them correctly. (b) `type ID = string` and `= any` have plain-identifier targets, so linking every alias-declaring file unions unrelated files. | (a) `handle_alt.go` and `close_alt.go` land in different parts with only `build_tag` blockers. (b) Packages that had candidates now report "looks cohesive". (Both INFERRED from the plan; the code does not exist yet.) | In 1.1.3b: resolve a name through an alias only when the package clause has no non-alias top-level declaration of it (or link both). Link an alias file only when a method resolves through that alias. Add one test for each case. | P2 |
| 4 | A suggested split moves a test-only group away from other test files that use its helpers, so executing it fails `go vet`, which a reviewer reads as AC6 still broken. The plan only documents this. | `alpha_test.go: undefined: newFake` after applying a FEASIBLE candidate. | In 1.1.2a, add a coverage note or warning blocker to the candidate when a symbol defined in a `_test.go` file is referenced from another part, and print it in `--suggest` text. Count these in the backtest. | P2 |
| 5 | `suggest` reads files with a path that fails to resolve (a raw `pkg.files` entry joined to a relative `--path` repeats the prefix), and the planned "default on failure" turns this into empty `FileDecls`. Tests use absolute temp directories, so they pass. | `--path some/dir --suggest` returns "no file declares a type or method" or wrong groups. | Pass the `norm`-ed path to `read_regular_in_root`; on read failure abstain with a note instead of defaulting. Run the 1.1.4b reproduction with a relative `--path`. | P3 |

## Reproductions for #2

Run on the build of this worktree before any AC6 change. Both fixtures pass `go vet` (Go 1.26.4). Each has `alpha.go` (`type Alpha` and a method), `beta.go` (`type Beta` and a method), `helpers_test.go` (`type fake struct{}`) and a `beta_test.go`:

| `beta_test.go` after `package lib` | Candidate 1 `parts` | Result |
|---|---|---|
| `// Golden values: do not edit by hand.` then `func (f *fake) Run() {}` | `alpha`: `alpha.go`, `helpers_test.go`; `beta`: `beta.go` | `feasible: true`, no blockers, `generated_files_skipped: 1` |
| `var p = new(42)` then `func (f *fake) Run() {}` | same | `feasible: true`, no blockers, `generated_files_skipped: 0` |

## P1 Items (address before implementation)
- [ ] #1: add the independent `go/types` oracle and fixture matrix to Task 1.1.4a, and make "zero oracle violations" the exit criterion in place of "zero method blockers".
- [ ] #2: add a task that handles files the model skipped (abstain, group, or hard blocker), with both reproductions as tests; narrow the generated-file limitation to match.
