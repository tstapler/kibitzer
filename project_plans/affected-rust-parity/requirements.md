# Requirements: affected-rust-parity

> **Superseded, not implemented.** #248 ported `affected` first: crate names rather than
> module keys, a `--lang` flag, and different bail-outs. See
> [rust-parity.md](../../docs/rust-parity.md) for what shipped.

**Date**: 2026-12-24
**Type**: feature addition (Rust parity port)
**Complexity**: 2 — extension of a proven Go feature onto a second language using existing graph
infrastructure; the core algorithms (`reverse_bfs`, `build_reverse_adjacency`, diff parsing)
are reused unchanged.

## Problem Statement

`kibitzer architecture affected` exists and ships for Go projects (v1, `src/affected.rs`).
It is listed as `Planned-unapproved` in `docs/rust-parity.md` for Rust, tracked in issue
#232.  A Rust project that invokes `kibitzer architecture affected --base <sha>` today gets
an empty package list — the entire `compute_affected` model-build step is scoped to `.go`
files only (explicit `is_go_path()` guards and `crate::import_graph::files_for(...,
Language::Go)` filtering), so any changed `.rs` files are silently ignored.

The import-graph infrastructure needed for Rust is already built:
`import_graph.rs::build_rust` extracts `use` paths from `.rs` files via tree-sitter,
`rust_module_key` maps a `.rs` file to a `crate_name::module::submodule` key, and
`rust_crate_key` reads `Cargo.toml` for the crate name.  What is missing is wiring
those into `compute_affected`'s model-build, seed-resolution, and bail-out logic.

## Baseline

- `src/affected.rs` — existing Go-only v1 implementation; all five bail-out triggers,
  `PackageIndex`, `reverse_bfs`, the full end-to-end test suite, and the real-world
  validation documented in `docs/affected-validation.md` are all in place and unchanged
  by this project.
- `src/import_graph.rs::build_rust` — Rust `use`-path extractor; `rust_module_key` and
  `rust_crate_key` are already `pub(crate)` and tested.
- `src/config.rs::default_bail_out_globs` — currently returns only
  `["**/go.mod", "**/go.sum", "**/*.proto"]`; this project adds
  `["**/Cargo.toml", "**/Cargo.lock"]` to cover the Rust ecosystem's equivalent
  unbounded-blast-radius files.

## Users / Consumers

Same single-user scope as Go `affected`: the repo maintainer (tstapler), via CI on a Rust
project or directly from the terminal.

## Success Metrics

- `kibitzer architecture affected --base <sha>` on a Rust-only repo returns a newline-
  separated list of Rust module keys for changed modules and their transitive importers.
- Changing `Cargo.toml` or `Cargo.lock` triggers `__ALL__` bail-out.
- Existing Go test suite passes unchanged — no regression on the Go-only path.
- Backtest run against at least one Rust corpus repo (ripgrep or servo) with before/after
  numbers recorded.
- `docs/rust-parity.md` table row for `affected` updated from `Planned-unapproved` to
  `Supported`, verified by `cargo test rust_parity`.

## Appetite

Small-to-medium. The graph-walk, BFS, diff-parsing, and bail-out plumbing all exist;
this is principally: (1) lifting the Go-only file filter, (2) adding Rust bail-out globs,
(3) removing the `PackageClauseChanged` check for Rust paths (no Rust equivalent),
(4) handling Rust module-fully-removed semantics, and (5) updating parity status.

## Constraints

- Must not regress the existing Go `affected` behavior.
- Rust module keys use `crate_name::module::submodule` notation, not Go import paths.
- No new language-dispatch flag in v1 — the same `compute_affected` call returns both
  Go and Rust keys from one invocation (consistent with how `kibitzer run` handles
  polyglot repos without a `--language` flag).
- Must backtest against real Rust code before shipping.

## Scope

### In Scope

- Lifting the `is_go_path()` / `Language::Go` restriction in `compute_affected` to also
  walk Rust files.
- Adding `**/Cargo.toml` and `**/Cargo.lock` to `default_bail_out_globs()` in
  `config.rs`.
- Dropping the `PackageClauseChanged` check for Rust paths (Rust module identity is
  path-derived; no equivalent concept).
- Handling Rust "package fully removed" (last `.rs` file in a module directory deleted)
  consistently with the existing Go logic.
- Updating `src/rust_parity.rs` to mark `affected` as `Supported`.
- Backtest run with recorded numbers.
- At minimum one integration test fixture for the Rust-only affected path.

### Out of Scope

- A `--language` flag to filter output by language.
- JS/TS, Python, Java, Kotlin support for `affected`.
- Daemon-cache-backed incremental recomputation.
- Full real-world Rust validation run analogous to the stapler-squad Go validation.

## Rabbit Holes

- **Mixed Go+Rust output in a polyglot repo**: a CI consumer feeding all output tokens
  to `go test` will choke on Rust keys. This is a CI-consumer problem; document it,
  do not solve it in v1.
- **`#[path = "..."]` overrides**: `rust_module_key` already documents this as an
  accepted v1 limitation; do not add `#[path]` parsing.
- **`build.rs`**: `**/Cargo.toml` covers adding a `build` key; individual `build.rs`
  files are left to `extra_bail_out_globs`.
