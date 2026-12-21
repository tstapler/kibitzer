# Pitfalls: keeping Go types with their methods in `split-sim --suggest`

## Method

VERIFIED rows were run with `target/debug/kibitzer architecture split-sim ex.com/ss/lib
--path <fixture> --suggest` (built from this worktree). Every fixture passes `go vet`.
Each had `alpha.go` (`type Alpha` + method) and `beta.go` (`type Beta` + method) plus the
files listed. Only candidate 1 was inspected. INFERRED rows come from reading code.

## Root cause of the reported bug

- `test_file_methods` keeps a test-file method only if its type is declared in a
  **non-test** file ([suggest.rs:46-52](../../../src/split_sim/suggest.rs)).
- So test-only types never enter `files` (suggest.rs:66) and are skipped again at
  suggest.rs:88.
- `auto_assign_tests` then places each test file independently, by filename: with its
  `foo.go`, else in the lexically first part
  ([mod.rs:251-268](../../../src/split_sim/mod.rs)). It never looks at types.

## A. Test-only type split from its methods (in scope)

| # | Layout | Result today | Where |
|---|---|---|---|
| A1 | `helpers_test.go`: `type fake`; `beta_test.go`: method (the reported repro) | **Separated** (VERIFIED) | suggest.rs:49-51, mod.rs:253-259 |
| A2 | `alpha_test.go`: type; `beta_test.go`: method. Both have source counterparts | **Separated** (VERIFIED) | mod.rs:253-254 |
| A3 | `zz_test.go` (no counterpart): type; `beta_test.go`: method | **Separated** (VERIFIED) | mod.rs:255-259 |
| A4 | `x_test.go`: type; `y_test.go`: method. Neither has a counterpart | Together, **only by accident**: both fall to the first part (VERIFIED) | mod.rs:255-259 |
| A5 | Methods in several test files (`alpha_test.go`, `beta_test.go`), type in `helpers_test.go` | **Separated** (VERIFIED) | same |
| A6 | A1 with every file in `package lib_test` | **Separated** (VERIFIED) | same |
| A7 | `export_test.go` extends `Alpha` **and** declares `type fake`; `beta_test.go` has `fake`'s method | **Separated** (VERIFIED). `export_test.go` is in `files`, but the `fake` symbol is dropped by the per-symbol filter, so no union happens | suggest.rs:88-90 |
| A8 | `//go:build foo` / `!foo` test files each declaring `fake`, method in one | **Separated** (VERIFIED), plus expected `build_tag` blockers | same |

A7 matters for the fix: admitting only test-only *files* is not enough. The filter at
line 88 is per `(file, owner)`, so test-only ownership has to pass it too.

## B. `package foo` vs `package foo_test` (same type name)

Nothing in `receiver_groups` or `method_blockers` reads the package clause. Both
packages share one model key, and symbol ids are `pkg::Name`.

| # | Layout | Result today |
|---|---|---|
| B1 | xtest file declares its own `Beta` **and** its method (`aaa_test.go` or `zzz_test.go`) | Grouping correctly ignores it (suggest.rs:48), but `method_blockers` resolves `Beta.Z` to the source `Beta` and reports a **false hard blocker** (VERIFIED, both filenames) |
| B2 | In-package `fake` in `alpha_test.go`; unrelated xtest `fake` in `beta_test.go`, each with its own method | **False hard blocker** (VERIFIED) |
| B3 | xtest double `type Alpha` in `zz_test.go`, its method in xtest `beta_test.go` | `beta_test.go` is wrongly grouped with source `alpha.go` and split from `zz_test.go`; **no blocker reported** (VERIFIED) |
| B4 | In-package `fake` (`h_test.go`), xtest `fake` (`i_test.go`), xtest method (`beta_test.go`) | Method split from its real type `i_test.go`; blocker names the wrong one, `h_test.go` (VERIFIED) |

Cause of the blocker errors: `ctx.symbols()` collects into a `HashMap` by id, so one
same-named declaration silently wins
([refs.rs:50-56](../../../src/split_sim/refs.rs),
[sections.rs:236-250](../../../src/split_sim/sections.rs)). `field_blockers`
(sections.rs:273-284) uses the same lookup (INFERRED to share the problem).

Implication: the fix must key ownership on `(is_external_test_package, type name)`.
Merging by bare name would violate the requirement that xtest types stay distinct. And
because the acceptance check is "no `method_separated_from_receiver_type` blocker",
`method_blockers` needs the same key, or correct partitions still report blockers.
`is_external_test_package` already exists (mod.rs:232); `suggest` would need file
contents or a model-level flag to use it.

## C. Other ways a type and its methods get separated (outside the `_test.go`-only bug)

| # | Layout | Result today | Cause |
|---|---|---|---|
| C1 | `type G = Alpha` in `gamma.go`, `func (g *G) Extra()` in `delta.go` | **Separated from `alpha.go`, no blocker** (VERIFIED) | Aliases produce no symbol: only `TypeSpec` is extracted ([symbol_extract.rs:399-403](../../../src/symbol_extract.rs)); blocker lookup `continue`s (sections.rs:250) |
| C2 | `export_test.go`: `type X = Alpha` + method on `X` | Not grouped; landed with `Alpha` only because `alpha` is the first part (VERIFIED). With a `Beta` target it would separate (INFERRED) | same |
| C3 | Parenthesized receiver `func (a (*Alpha)) Paren()` | **Separated, no blocker** (VERIFIED) | `go_receiver_type_name` unwraps only pointer and generic nodes (symbol_extract.rs:340-358) |
| C4 | Type in a generated file; methods in `gen_methods.go` and `export_test.go` | The two method files land in different parts, **no blocker** (VERIFIED). Generated file is absent from the model | arch_model.rs:474; suggest.rs:49-51 |
| C5 | Receiver `*(Alpha)` or alias of a generic type | Same class as C1/C3 (INFERRED, not run) | |

## D. Over-grouping and false blockers from function-local types

The symbol walk recurses into function bodies, so local types become package symbols
(symbol_extract.rs `walk`, line 845).

- D1: two source files each with a function-local `type row` are **merged into one
  group** (VERIFIED).
- D2: a local type in a test file named like a source type can shadow it in the
  `HashMap` lookup, or make `types.contains` at suggest.rs:48 treat a real extension as
  the file's own (INFERRED; the one fixture run showed no blocker). A fix that groups
  test-only types would also link unrelated test files sharing a local name such as
  `tc` or `args`, which is common in table tests. This becomes much more visible once
  test-only types are grouped, so the fix should consider top-level types only.

## E. Handled today

- Generic receivers `Stack[T]` (symbol_extract.rs:352-356; test at tests.rs `suggest_keeps_a_generic_type_with_its_methods`).
- `export_test.go` / `client_test.go` methods on source types (suggest.rs:35-54; tests.rs:836).
- Test double declaring its type and methods in **one** file is not merged in grouping (tests.rs:885), but see B1.
- Build-tag duplicate types in source files are unioned (VERIFIED), with `build_tag` blockers.
- Explicit `--partition` wins: auto-assignment only visits unassigned files (mod.rs:246-249).
- Source-file method on a test-only type cannot compile, so needs no handling.

## F. Traps for the fix

1. **Test-only groups must not become parts.** A test-only group counted in `groups`
   changes the `groups.len() < 2` gate (suggest.rs:158) and can propose a part holding
   only tests, named `part` (suggest.rs:124-135). Attach it to a source-bearing part.
2. **List every file of a multi-file test group explicitly in one part.** Any file left
   out is re-placed by filename (mod.rs:251-268).
3. **Test groups can bridge source groups.** If a file in the test group also extends a
   source type (A7), union them all; they must share a part.
4. **Don't list all test files.** tests.rs:589 and tests.rs:902 assert that unrelated
   and single-file-double test files stay unlisted. Only multi-file ownership needs listing.
5. **All three candidate shapes** (suggest.rs:167-191) must keep the attachment,
   including the `files == &loose` naming check (suggest.rs:198), which stops matching
   if test files are appended to `loose`.
6. **Hand-written partitions** that omit test files still hit A1-A3, because the bug is
   also in `auto_assign_tests`. AC6 is about `--suggest`, so fixing only `suggest.rs`
   satisfies it, but a fix in `auto_assign_tests` would cover both. It must still never
   override explicit assignments.

## Suggested minimum scope

A1-A8 plus the package-clause key (B1-B4), restricted to top-level types (D). C1-C4 are
real but pre-existing extraction gaps unrelated to `_test.go`; since this criterion has
failed review three times on edge cases, either fix them or list them as known
limitations up front.
