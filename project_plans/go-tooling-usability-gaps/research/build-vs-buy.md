# Build vs. buy: grouping Go files by receiver type (AC6)

**Verdict: fix the existing union-find code in `src/split_sim/suggest.rs`. Add no dependency.**

## Root cause (from reading the code; reproduction not run)

- `test_file_methods` (`suggest.rs:35-54`) admits a test file only when it adds a method to
  a type declared in a **non-test** file. A type in `helpers_test.go` with a method in
  `beta_test.go` matches nothing, so both files are dropped from `receiver_groups`
  (`suggest.rs:62-67`).
- `auto_assign_tests` (`mod.rs:239-271`) then places them by filename: `beta_test.go`
  follows `beta.go`, and `helpers_test.go` (no `helpers.go`) goes to the lexically first
  part. `method_blockers` (`sections.rs:236-270`) reports the separation.

The gap is which files enter the grouping, not the grouping algorithm.

## Options

### 1. Extend the existing union-find (recommended)

- Pros: small change; uses `crate::union_find` and symbols already in `ArchModel`;
  `--partition` override is unaffected because `auto_assign_tests` only visits unassigned files.
- Cons: we own the Go scoping rules (test vs. external test package); matching is syntactic,
  and build tags are not evaluated by this grouping.
- Verdict: **adopt**.

### 2. Reuse `go_package_focus::file_clusters` (`go_package_focus.rs:695`)

- Pros: already unions every file sharing a type, test files included if passed in.
- Cons: returns `Component`s labelled for a report; keys types by bare name, so it would merge
  `package foo_test` types with in-package ones; merges all untyped files; does not decide
  where a test-only group should land.
- Verdict: **reject**. Extracting a shared helper is a refactor outside this bug's scope.

### 3. `golang.org/x/tools/go/packages` (+ `go/types`) via a Go helper

- Pros: compiler-accurate receiver resolution, including aliases, build tags and test
  package variants (`Tests: true`).
- Cons: kibitzer is Rust and parses with tree-sitter, so this means shipping or building a Go
  binary, requiring a Go toolchain and loadable module at run time, and keeping two models in
  step. It still would not choose partitions.
- Verdict: **reject**.

### 4. Existing Go tools (`gopls`, `rsc.io/rf`, `goda`)

- Pros: maintained; `gopls` and `rf` can help carry out a move.
- Cons: as far as I know, none proposes a file partition constrained by receiver types
  (from background knowledge; no web search or tool trial done).
- Verdict: **reject**.

### 5. A union-find crate (e.g. `petgraph::unionfind`)

- Pros: union by rank.
- Cons: new direct dependency to replace a 23-line module (`src/union_find.rs`) at file-count
  scale; does not touch the bug.
- Verdict: **reject**.

## Notes for the implementer (inferred, untested)

- Admit a test file when its method's receiver type is declared in **another file** of the same
  package scope, whether that file is source or test.
- Key types by `(is_external_test, name)`. `FileScan::external_test` / `is_external_test_package`
  (`mod.rs:232`) already detect `package foo_test`.
- A test-only group (the reproduction) must not become a part of its own with no source files.
  Attach it to one source part, e.g. that of a sibling source file (`beta.go`), with a fallback
  when there is no sibling. If its files have siblings in different parts, put all of them in
  one; the source groups need not be merged.
- `method_blockers` looks types up by `package::name` (`sections.rs:248`), so same-named types in
  `foo` and `foo_test` may collide there too. Cover this with a test.
