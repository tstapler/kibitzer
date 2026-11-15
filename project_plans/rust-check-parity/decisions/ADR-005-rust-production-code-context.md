# ADR-005: One `RustProdContext` decides what is production Rust

**Status**: Accepted
**Date**: 2026-11-14

## Context
Inline `#[cfg(test)]` modules defeat the path-based `is_test_file` (Rust returns `None`). `magic_literal_context.rs` matches the exact string `#[cfg(test)]`, missing `cfg(all(test, ..))` (`research/pitfalls.md` 1, 2, 6). Rust generators emit `@generated`/`automatically generated`, not Go's `Code generated` header.

## Decision
New leaf module `src/rust_syntax.rs` (no dependency on `checkers` or `arch_model`, so `symbol_extract.rs`, checkers and config-level code can all import it; today's dependency direction is checkers to symbol_extract): tree-based `cfg(test)` detection (`test` required by the predicate: `test`, `all(test, ..)`; `any(test, ..)` is production), `#[test]` fns, `#![cfg(test)]`, path exclusion (`tests/`, `benches/`, `examples/`, `build.rs`), and generated markers (`file_size::is_generated` re-uses it). `magic_literal_context.rs` is refactored to use it (existing tests green). Every ported tree checker applies it. Model-level checks cannot hold a tree, so `symbol_extract.rs` evaluates it at extraction and stores `SymbolNode.is_test_code` / `in_trait_impl` (Task 1.2c); `hotspots` applies it inside `total_complexity` for Rust.

## Consequences
`replace-magic-literal` behavior can change slightly for `cfg(all(test, ..))`; Task 1.1b records a before/after on the corpus.
