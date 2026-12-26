# Plan: affected-rust-parity

**Date**: 2026-12-24

> **Superseded, not implemented.** #248 ported `affected` first: crate names rather than
> module keys, a `--lang` flag, and different bail-outs. See
> [rust-parity.md](../../docs/rust-parity.md) for what shipped.

## Overview

Port `kibitzer architecture affected` from Go-only to also cover Rust projects. All core
algorithms (diff, bail-out glob check, BFS) are reused unchanged; the work is scoped to
lifting the Go-only file filter, adding Rust bail-out globs, and wiring Rust files into
the existing `PackageIndex` / `reverse_bfs` path.

## Stories

### Story 1 — Add Rust bail-out globs to `config.rs`

**File**: `src/config.rs`

Extend `default_bail_out_globs()` to add `**/Cargo.toml` and `**/Cargo.lock`:

```rust
pub fn default_bail_out_globs() -> Vec<String> {
    vec![
        "**/go.mod".to_string(),
        "**/go.sum".to_string(),
        "**/*.proto".to_string(),
        "**/Cargo.toml".to_string(),
        "**/Cargo.lock".to_string(),
    ]
}
```

Update the doc comment to list all five defaults. Update the existing tests
(`default_bail_out_globs_matches_go_mod_go_sum_and_proto_files_at_any_directory_depth`,
`default_bail_out_globs_contains_no_kibitzer_specific_source_path`) to include the new
globs. Add two new tests:
- `default_bail_out_globs_matches_cargo_toml_at_any_depth`
- `default_bail_out_globs_matches_cargo_lock_at_any_depth`

### Story 2 — Add `is_rust_path` and extend `compute_affected`'s language filter

**File**: `src/affected.rs`

Add a one-liner sibling of `is_go_path`:
```rust
fn is_rust_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some("rs")
}
```

Extend the `Deleted`/`Renamed{old}` path filter from Go-only to Go+Rust:
```rust
// Before:
let old_path = old_path.filter(|p| is_go_path(p));
// After:
let old_path = old_path.filter(|p| is_go_path(p) || is_rust_path(p));
```

The `PackageClauseChanged` check (`detect_package_clause_changes`) is called only on
`modified_paths` already filtered by `is_go_path(p)` inside its own body — no change
needed there; Rust files naturally pass through without triggering the bail-out.

Update the Go-only v1 comment in `compute_affected` to reflect that Rust is now also
included; remove the parenthetical "(2) parsing every JS/TS/Python/Java/Kotlin/Rust file"
clause (Rust is no longer excluded, but JS/TS/Python/Java/Kotlin still are) and tighten
the comment to name the still-excluded languages.

### Story 3 — Include Rust files in the ArchModel build

**File**: `src/affected.rs::compute_affected`

Currently:
```rust
let go_files: Vec<PathBuf> =
    crate::import_graph::files_for(&all_files, crate::checker::Language::Go)
        .into_iter()
        .cloned()
        .collect();
let model = arch_model::build_model_from_files(&repo_root, &go_files, &PruneConfig {...})?;
```

Change to include both Go and Rust files:
```rust
let model_files: Vec<PathBuf> = {
    use crate::checker::Language;
    use crate::import_graph::files_for;
    let mut v: Vec<PathBuf> = files_for(&all_files, Language::Go)
        .into_iter()
        .cloned()
        .collect();
    v.extend(files_for(&all_files, Language::Rust).into_iter().cloned());
    v
};
let model = arch_model::build_model_from_files(&repo_root, &model_files, &PruneConfig {...})?;
```

This keeps JS/TS/Python/Java/Kotlin files excluded (their directory-shaped keys would
corrupt Go CI output — documented in existing comments). The model now contains both Go
package keys and Rust module keys; `PackageIndex` and `reverse_bfs` are language-agnostic
and need no changes.

### Story 4 — Update `rust_parity.rs`

**File**: `src/rust_parity.rs`

Change line:
```rust
unapproved("affected", "#232").group(Group::Feature),
```
to:
```rust
supported("affected").group(Group::Feature),
```

Run `cargo test rust_parity` to confirm `docs/rust-parity.md` table row also updates
correctly (the doc is auto-generated from these constants).

### Story 5 — Tests

**File**: `src/affected.rs` (test module)

Add four integration tests using the existing `TempGitRepo` harness:

1. **`compute_affected_returns_rust_module_and_its_importer_when_rust_file_changes`**:
   Two files: `src/lib.rs` (crate root) and `src/widget.rs` (`use crate::widget` in
   another module). Edit `src/widget.rs`; expect both `kibitzer::widget` and the
   importing module in the result.

2. **`compute_affected_bails_out_when_cargo_toml_changes`**:
   A Rust-only repo. Add a `[dependencies]` entry to `Cargo.toml`. Expect
   `AffectedResult::BailOut(BailOutReason::GlobMatched { glob: "**/Cargo.toml", .. })`.

3. **`compute_affected_bails_out_when_cargo_lock_changes`**:
   Edit `Cargo.lock`. Expect `BailOutReason::GlobMatched { glob: "**/Cargo.lock", .. }`.

4. **`compute_affected_does_not_bail_out_when_non_rs_file_deleted_in_rust_free_directory`**:
   Same pattern as the existing Go non-`.go` delete regression; confirms the `is_rust_path`
   filter prevents a markdown delete from triggering `PackageFullyRemoved` in a Rust repo.

### Story 6 — Backtest

Run `kibitzer architecture affected --base <sha>` on a sampled set of commits from
`BurntSushi/ripgrep` (available from `scripts/clone-backtest-repos.sh`). Method:

1. Pick 5 commits from ripgrep's history spanning: (a) `.rs`-only change, (b) `Cargo.toml`
   change, (c) a rename, (d) a pure test-file change.
2. For each: `git worktree add --detach <wt> <sha>; kibitzer architecture affected --path <wt> --base <sha>^`.
3. Verify: (a) result is never narrower than the changed module itself; (b) Cargo.toml
   change produces `__ALL__`.
4. Record before (would have returned empty) and after (now returns module list) in this
   plan's Validation section.

### Story 7 — Update docs

**File**: `docs/rust-parity.md` (auto-generated by test; human-readable note to add)

After `cargo test rust_parity` regenerates the table row, add a dated entry to the
"What changed" section:

```markdown
### YYYY-MM-DD: `affected` is now Supported for Rust (vX.Y.Z)

- **What changed**: `kibitzer architecture affected --base <sha>` now walks the Rust
  import graph and returns Rust module keys for changed modules and their transitive
  importers.
- **Why**: Rust import graph already built in `import_graph.rs`; this project wired it
  into `compute_affected`.
- **Turn it off**: n/a — `affected` is a subcommand, not a default check.
```

## Implementation Order

1 → 2 → 3 (config, then affected.rs extension, then model build — each is independent
but 3 builds on 2's `is_rust_path`). 4 (parity status) after the above compile. 5
(tests) alongside or after 1–3. 6 (backtest) after tests pass. 7 (docs) last.

## Risk Register

| Risk | Mitigation |
|------|-----------|
| Mixed Go+Rust output breaks existing Go CI consumers | Out-of-scope for v1; document in `run_affected`'s doc comment |
| `rust_module_key` returns `None` for a file, leaving a changed module unresolved | Same handling as Go-only: silently skipped seed — conservative, never under-reporting |
| Performance regression from parsing Rust files in an existing Go-only repo | Rust parsing is additive; purely Go repos gain near-zero overhead (no `.rs` files) |
| `default_bail_out_globs` test update missed | Tests enumerate expected globs; CI catches it |
