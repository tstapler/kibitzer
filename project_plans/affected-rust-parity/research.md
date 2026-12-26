# Research: affected-rust-parity

> **Superseded, not implemented.** #248 ported `affected` first: crate names rather than
> module keys, a `--lang` flag, and different bail-outs. See
> [rust-parity.md](../../docs/rust-parity.md) for what shipped.

**Date**: 2026-12-24

## 1. What the Go implementation does (confirmed by reading `src/affected.rs`)

`compute_affected` has four phases:

1. **Diff**: `diff_changed_files` unions committed (`git diff --name-status -z -M <base>...HEAD`)
   and working-tree (`git diff --name-status -z HEAD` + `git ls-files --others`) changes.

2. **Bail-out fast-path**: `matches_any_bail_out_glob` checks the changed-file list against
   `config.effective_bail_out_globs()`. Current defaults: `**/go.mod`, `**/go.sum`, `**/*.proto`.

3. **Package-clause change** (Go-only): `detect_package_clause_changes` runs a batched
   `git diff -U0` over all Modified `.go` files and bails out if any changed its `package`
   line. This check is Go-specific; Rust has no analogous concept.

4. **Model build + reverse BFS**: builds `ArchModel` from files_for(`Language::Go`), builds
   `PackageIndex`, resolves changed files to seed package keys, BFS-walks the reverse
   adjacency, returns `AffectedResult::Packages`.

## 2. Rust graph infrastructure (confirmed by reading `src/import_graph.rs`)

`build_rust` already:
- Finds `Cargo.toml` upward to identify crate root (`find_cargo_toml_upward`).
- Reads `[package].name` from `Cargo.toml` for the crate key (`rust_crate_key`).
- Derives module key from filesystem path relative to `src/`: e.g. `src/affected.rs` →
  `kibitzer::affected`; `src/lib.rs` → `kibitzer` (crate root).
- Extracts `use crate::*`, `use self::*`, `use super::*` paths — resolves only relative
  paths (a deliberate v1 limitation; external-crate `use` paths are dropped).

`rust_module_key` and `rust_crate_key` are both `pub(crate)` and have tests. The
`ImportGraph` and `ArchModel.import_edges` already carry Rust edges when Rust files are
included in the model build.

## 3. What must change in `compute_affected`

### 3a. Bail-out globs

`config.rs::default_bail_out_globs` must add `**/Cargo.toml` and `**/Cargo.lock`.
Both are unbounded-blast-radius files for a Rust project (Cargo.toml changes metadata
and dependency graph; Cargo.lock pins all transitive dependencies). The doc comment must
be updated to list all five globs.

No other structural change to `config.rs` is needed; `AffectedConfig.extra_bail_out_globs`
already allows repos to add more.

### 3b. File-extension predicates in `affected.rs`

Currently `is_go_path` gates three code paths:
1. `detect_package_clause_changes` — Go-only; skips non-`.go` files. No change needed
   for Rust (Rust has no package-clause concept).
2. The `Deleted`/`Renamed{old}` filter — currently `old_path.filter(|p| is_go_path(p))`.
   For Rust parity, this filter must also pass `.rs` files. Proposed:
   `old_path.filter(|p| is_go_path(p) || is_rust_path(p))`, where `is_rust_path`
   mirrors `is_go_path` with `.rs` extension.

### 3c. Model build

Currently:
```rust
let go_files = import_graph::files_for(&all_files, Language::Go)...;
let model = arch_model::build_model_from_files(&repo_root, &go_files, &PruneConfig {...})?;
```

For Rust parity, the model must also include Rust files. The simplest approach:
include both `Language::Go` and `Language::Rust` files in a single `build_model_from_files`
call. `arch_model::build_model_from_files` already handles multi-language inputs — it
delegates to `import_graph::build` which calls both `build_go` and `build_rust` based on
file extensions present.

Proposed change: replace `go_files` with `go_files + rust_files`, or more simply, pass
all `all_files` and let the model filter to supported languages via `language_for_path`.
However, the existing comment notes that including JS/TS keys (directory-path-shaped)
is dangerous for `go test $PKGS` consumers. The safe v1 approach: include Go + Rust files
only, explicitly excluding JS/TS/Python/Java/Kotlin.

### 3d. PackageIndex is already language-agnostic

`PackageIndex.by_file` and `by_dir` just map `Path -> &str`; they work for any language's
package-keyed model. No changes needed.

### 3e. `resolve_removed_path` extension

The `resolve_removed_path` semantics are language-agnostic: "does this directory still
have any file in the model?" — works for Rust too. No change needed once `.rs` files are
in the model and `old_path.filter` is extended (3b).

## 4. Test gap analysis

Existing test suite covers Go-only paths. Required new tests (minimum):
1. `compute_affected_returns_rust_module_and_its_importer_when_rust_file_changes` — 
   the Rust-equivalent of the happy-path Go transitive importer test.
2. `compute_affected_bails_out_when_cargo_toml_changes` — Cargo.toml bail-out.
3. `compute_affected_bails_out_when_cargo_lock_changes` — Cargo.lock bail-out.
4. `compute_affected_does_not_bail_out_when_deleted_non_rs_file_in_rust_free_directory` —
   Rust analog of the existing non-Go delete regression test.

The existing `TempGitRepo` harness in `src/affected.rs` already handles arbitrary file
writes and git operations; Rust test fixtures just need `.rs` files and a `Cargo.toml`.

## 5. Rust parity status update

`src/rust_parity.rs` line 451 currently reads:
```rust
unapproved("affected", "#232").group(Group::Feature),
```

After this project ships, it must be:
```rust
supported("affected").group(Group::Feature),
```

The `cargo test rust_parity` gate will fail if `docs/rust-parity.md` is out of sync.

## 6. Backtest approach

`kibitzer check backtest` is for per-file native checkers; `affected` is not a checker.
The Rust backtest for `affected` follows the same method as `docs/affected-validation.md`:
run `kibitzer architecture affected --base <parent-sha>` on real Rust corpus commits from
`docs/backtest-repos.md` and verify the output is never narrower than expected (i.e., a
changed file's module always appears in the result). The corpus is `BurntSushi/ripgrep`
or `servo/servo` (cloned via `scripts/clone-backtest-repos.sh`).

No existing Python comparison script exists for Rust (there is no `test-affected.py`
equivalent for Rust projects). The validation is therefore "changed module key appears
in output" — not a comparison against an independent oracle.

## 7. Known limitations (accepted, not blockers)

- `#[path = "..."]` overrides: `rust_module_key` skips files it can't resolve; they
  are silently absent from the seed set, potentially under-reporting. This is the same
  v1 limitation `import_graph.rs` already documents.
- Bare external-crate `use foo::Bar` imports: not resolved, so no edge is produced.
  Under-reporting only (safe direction: more bail-outs via `__ALL__` are possible in
  degenerate cases, but the result is never an unsafely narrowed set).
- Uniform-path `use foo::Bar` for a same-crate module: same unresolved limitation.
  Only `crate::`, `self::`, `super::` are currently resolved.
