# Research: stack

From reading source at `2e1d987`; nothing was built or run.

## Root cause

`test_file_methods` (`src/split_sim/suggest.rs:34-54`) keeps a `(test file, type)` pair only
when the type is declared in a **non-test** file (the `!is_test_file(f)` clause). For `fake`,
declared in `helpers_test.go` with a method in `beta_test.go`, neither file passes the filter
at `suggest.rs:65` or `:87`. Both are left to `auto_assign_tests`
(`src/split_sim/mod.rs:239-271`), which places them independently:

- `beta_test.go` goes to the part holding `beta.go`.
- `helpers_test.go` has no `helpers.go`, so it goes to the lexically first part.

`method_blockers` (`src/split_sim/sections.rs:237-273`) then reports the split.

## What applies

| Item | Location | Use |
|---|---|---|
| `SymbolNode { name, kind, file, parent }` | `src/arch_model.rs:67` | `parent` is the receiver type name on methods |
| `PackageNode { files, symbols }` | `src/arch_model.rs:112` | External test files share the package key (`arch_model.rs:353-359`), so their symbols are mixed in |
| `union_find::{union, root}` | `src/union_find.rs` | Already used by `receiver_groups` |
| `refs::{is_test_file, norm}` | `src/split_sim/refs.rs:13-21` | Already imported by `suggest.rs` |
| `is_external_test_package(src)` | `src/split_sim/mod.rs:232` | Private, but visible to child module `suggest`; wraps `go_syntax::package_name` (`go_syntax.rs:133`) |
| `FileScan::external_test` | `src/split_sim/scan.rs:24` | Same fact; only built inside `run_with_sources` |
| `read_regular_in_root(root, rel)` | `src/split_sim/mod.rs:431` | Bounded, symlink-safe read; `suggest` can pass `model.repo_root` |
| `lib_model`, `assert_no_separated_methods`, `part_holding` | `src/split_sim/tests.rs:548, 813, 827` | Fixtures for the regression test |

`split-sim` builds its model with private symbols included (`src/main.rs:1174`), so `fake` is
visible.

## Design constraints

- **External test packages.** `ArchModel` symbols carry no package clause, and `suggest` does
  not currently read sources. Today the "declared in a non-test file" and "same file declares
  it" rules avoid merging test doubles. Linking test file to test file by type name needs a
  key of `(is_external_test_package, type name)`, or `package lib` and `package lib_test`
  types with the same name get merged.
- **Test-only groups.** A group holding only `_test.go` files must not become its own part
  (`part_name` would call it `part`, with no production code). It should be joined to a source
  group, for example the one holding a member's `foo.go` counterpart, with a defined fallback
  when no member has one (`helpers_test.go` + `fake_test.go`).
- **Counterpart files can be loose.** `beta.go` is typed in the reproduction, but a
  counterpart with only free functions sits in `loose`, and the test group must follow it.
- **`--partition`.** Changing only `suggest.rs` leaves explicit assignment untouched (AC2).
  `auto_assign_tests` also serves hand-written partitions and does not group by receiver.
- **Generics** need no work here: `parent` already matches the bare type name (commit
  `0a7a827`).

## Related risk (inferred, not reproduced)

`method_blockers` looks types up by id `package::Name` in a `HashMap` (`refs.rs:50-56`). An
in-package type and a `package foo_test` type with the same name would collide, the last one
winning, which could produce a false `method_separated_from_receiver_type`. The existing test
`suggest_ignores_a_test_double_that_reuses_a_type_name` (`tests.rs:886`) does not assert on
blockers. Worth asserting in the new tests.

## Dependencies

No new crates. `std` collections plus the in-repo helpers above are enough.
