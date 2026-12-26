# Validation: affected-rust-parity

> **Superseded, not implemented.** #248 ported `affected` first: crate names rather than
> module keys, a `--lang` flag, and different bail-outs. See
> [rust-parity.md](../../docs/rust-parity.md) for what shipped.

**Date**: 2026-12-24

## Adversarial review

The following concerns were considered and adjudicated before accepting the plan.

### Concern 1: Rust module keys in a polyglot repo break `go test $PKGS` consumers

**Verdict**: accepted risk, documented. The plan's scope explicitly excludes a
`--language` flag. The existing `docs/affected-validation.md` already documents the
same risk for JS/TS keys. The doc comment in `run_affected` will be updated to state
that in a polyglot repo the caller must filter keys by language prefix.

### Concern 2: `PackageClauseChanged` bail-out is never triggered for Rust — is there
a Rust-specific structural-change bail-out that is missing?

Rust module structure is path-derived, not declaration-derived. Moving a `.rs` file
without `git mv` leaves the old path as `Deleted` and the new path as `Added` — handled
by the `PackageFullyRemoved` bail-out if the old directory empties. Moving with `git mv`
is a `Renamed` entry, handled by existing rename logic. There is no Rust equivalent of
silently changing a package name in-place. No new bail-out needed.

**Verdict**: no gap.

### Concern 3: `default_bail_out_globs` now triggers on `**/Cargo.toml` for existing Go
repos that happen to have a Rust sub-crate

**Verdict**: correct and desired behavior. A Cargo.toml change in a Go+Rust monorepo IS
an unbounded-blast-radius event for the Rust portion of the repo. The `__ALL__` sentinel
signals "run everything" — which is the safe choice for a consumer it doesn't know yet.

### Concern 4: `reverse_bfs` only walks edges that were actually in the model — Rust
uniform-path imports (`use foo::Bar` without `crate::` prefix) are not resolved and
produce no edges. A change to module `foo` won't reach `bar` that imports it via
`use foo::Bar`.

**Verdict**: accepted v1 limitation, already documented in `import_graph.rs`. The result
is conservative under-reaching (some affected modules may be missed). The same limitation
applies to Go's stdlib imports and JS's bare specifiers. The "never silently narrow"
invariant only holds for the edges the graph actually contains; unresolved imports are an
accepted gap, not a correctness violation the plan must fix.

### Concern 5: The `PackageIndex.by_dir` lookup for a deleted Rust file — what is a
"Rust module's directory"?

For Go, one directory == one package. For Rust, the concept is weaker: a directory may
contain multiple `.rs` files all belonging to different modules (e.g. `src/foo.rs` and
`src/bar.rs` are siblings but separate modules). The `by_dir` lookup returns the *first*
package key found for a directory, which for Rust would be the first `.rs` file's module
key. If the last `.rs` file in a directory is deleted, `resolve_removed_path` returns
`None` (no surviving `.rs` file → no key in `by_dir`), triggering `PackageFullyRemoved`.
This is correct: if no `.rs` file survives in that directory, no module from that
directory exists in the working-tree model — bail out is the safe choice.

**Verdict**: semantically correct for Rust; no special-casing needed.

## Acceptance criteria checklist (pending implementation)

| # | Criterion | Status |
|---|-----------|--------|
| 0 | `cargo test` passes on `master` before any change | pending |
| 1 | `compute_affected` on a Rust-only repo returns Rust module keys, not empty | pending |
| 2 | `Cargo.toml` change triggers `__ALL__` bail-out | pending |
| 3 | `Cargo.lock` change triggers `__ALL__` bail-out | pending |
| 4 | Existing Go `affected` tests all still pass | pending |
| 5 | `cargo test rust_parity` passes with updated `docs/rust-parity.md` row | pending |
| 6 | Backtest numbers recorded (before: empty; after: module list) | pending |
| 7 | A non-`.rs` file delete in a Rust-free directory does not bail out | pending |
