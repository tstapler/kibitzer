# split-sim: what-if for Go package splits

`kibitzer architecture split-sim <package> --partition NAME=f1.go,f2.go --partition NAME2=... [--path DIR] [--format json|text]`
and the MCP tool `split_sim` answer "is this split feasible, and what would it change?" without editing
anything. Go only. Advisory: exits 0 even for an infeasible split, and abstains with a reason when the
input can't be analysed (unknown package, unassigned files, fewer than two parts).

Reports: import cycles (production vs test-only warning), the exported-surface delta, callers to
rewrite, blockers (`init()`, build tags/platform filename suffixes, cgo, shared unexported fields or
package-level locks, methods separated from their receiver), warnings for generated files, distinct-package
before/after reverse-dependency counts per part, and coverage diagnostics. Sharing through parameters,
interface fields or unexported types is not detected; identifier matches for package-level vars/consts are
syntactic, so strings, comments and shadowing locals can add spurious references. See also
`go-package-focus` (`docs/go-package-focus.md`), which answers *should* a package be split.

`path` is the Go module root (the MCP tool does not walk up to the enclosing repo).

## `--suggest`

`split-sim <package> --suggest` proposes up to three partitions and simulates each. Files that share a
receiver type stay in one part, because Go forbids declaring a method outside its type's package. A type
is matched by package clause and name, through parentheses and local aliases, so a `foo_test` type is
never confused with a `foo` type. `_test.go` files that must stay together but have no source file among
them join the part holding a member's `foo.go`, else the lexically first part.

A package file that fails to parse makes `split-sim` abstain if it declares a method or a receiver type,
and is an `unparsed_file` warning otherwise. A file skipped as generated that declares
methods on other files' types, or types other files have methods on, is a warning when it has Go's `// Code generated ... DO NOT EDIT.` header, and
an `unanalyzed_file` blocker when it only mentions "do not edit".

Limitations:

- A generated file is not placed in any part, so a split that separates the methods of a type it declares
  can read as feasible. Regenerate after splitting.
- A suggested split is not guaranteed to compile. Using a `_test.go` identifier from another part is
  reported as `test_symbol_used_across_parts`, but only for functions and types.
- A hand-written `--partition` that omits `_test.go` files places them by filename. If that separates a
  type from its methods, the blocker says so; list the files to fix it.
- Call and type references resolve by name; when `foo` and `foo_test` declare the same one, they resolve
  to `foo`'s.
- Unexported field access through an alias receiver is not detected.
- A file whose name starts with `_` is analyzed although Go ignores it.
- A hand-written file that merely mentions "do not edit" or "code generated" is skipped by the model; if it
  declares methods, no split of that package reads as feasible until the line is reworded.

## Verification

Ground truth: the real split is performed in a sibling fixture (`testdata/split-sim/*-after`), and
`kibitzer architecture affected`'s reverse-BFS is run on it; the tests
`reverse_dep_counts_match_affected_after_the_real_split_*` in `src/split_sim/tests.rs` assert equality.

| Fixture | Before (direct/transitive) | After, part 1 | After, part 2 |
|---|---|---|---|
| `legal-split` | 2 / 3 | P1: 1 / 2 | P2: 2 / 4 |
| `fanout-split` | 3 / 4 | P1: 2 / 3 | P2: 1 / 2 |

Note: sibling parts count as reverse dependencies of each other when one uses the other, which is why
`legal-split` P2 shows 4 transitive against 3 before.

## Backtest

Real package: `github.com/tstapler/stapler-squad/session` (166 `.go` files), split `backlog*.go` vs the rest,
release build, `--path` at the module root: 7.2 s wall clock including the `include_private: true` model build.
Result: not feasible; 1 production cycle, 22 blockers (platform-tagged files, `init()` in `state_machine.go:68`,
methods separated from receivers, `Storage.repo` accessed across parts, a package-level lock), 1 generated-file
warning. The findings match what a real split of that package would hit. Only this one package was run;
the larger corpus repos (`docs/backtest-repos.md`) have not been run.

## `--suggest` backtest: receiver grouping

Before (`0f764c4`) and after release builds, `split-sim <package> --suggest --format json`, on all 237
directories with at least two source files and one test file in `stapler-squad` and Kubernetes'
`apimachinery`, `client-go` and `apiserver`.

| | Before | After |
|---|---|---|
| Packages with candidates | 184 | 183 |
| Candidates / feasible | 393 / 195 | 391 / 193 |
| Candidates abstaining | 2 | 0 |
| Candidates separating a method from its type | 0 | 0 |
| `unanalyzed_file` blockers | n/a | 3 |
| Warnings: generated file / test symbol across parts | n/a | 60 / 942 |
| Summed wall time | 967 s | 970 s |

Every change in partitions or feasibility:

- `apiserver/pkg/admission/plugin/webhook/generic` now abstains (its 2 candidates were both feasible):
  `composite_webhook_source_test.go` declares methods and uses Go 1.26's `new(value)`, which does not parse.
  Two other packages with such files, but no methods in them, get an `unparsed_file` warning instead.
- `stapler-squad/session` and `stapler-squad/server/services` have 103 and 93 receiver groups, over the
  64-part limit, so candidate 1 used to abstain. The smallest groups now share its last part (both
  candidates are infeasible, and account for 193 of the test-symbol warnings).
- `stapler-squad/session`: `history_detector.go` and `pty_discovery.go` are no longer glued to
  `hibernation_sweeper.go` by a function-local `type candidate` that all three declare.

The 3 `unanalyzed_file` blockers are one file, `meta/v1/types_swagger_doc_generated.go` (38 methods under a
non-standard "DO NOT EDIT" banner), across that package's candidates, which were already infeasible.

An independent check using `go/types` found every method in a part with its receiver type (27,840
placements, 0 violations). No method in the corpus has a parenthesized receiver, so the receiver-name fix
changes nothing for other checks there.
