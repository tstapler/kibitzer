# ADR-002: Generalize the parity guard to (check family, language), keep `rust_parity.rs` as the Rust view

**Status**: Draft (proposed; awaiting owner approval of the plan)
**Date**: 2026-12-25
**Builds on**: `project_plans/rust-check-parity/decisions/ADR-002-rust-parity-guard-const-table.md` ("Rust ADR-002"), `src/rust_parity.rs`, `src/rust_parity/{coverage,fixtures,tests}.rs`

## Context

Rust ADR-002 made "a registered default check has no Rust classification" a test failure. The same gap exists for the other languages and nothing detects it. At `a7c8705` the plan's gap table (plan section 1) has 264 cells (44 families by 6 languages), of which 107 are `G` (port exists in Go or Rust, absent for that language) and 28 are `E` (analogue, needs evidence). The Rust guard is keyed on check name, which suits Rust because the Rust served-by relation is almost always one named sibling. For the other languages the unit that needs a decision is the pair (family, language): `sentinel-return-*` is one family with five registered names, and a gap in one language is invisible in a per-name table.

## Decision

1. Add `src/language_parity.rs` with one const table `LANGUAGE_PARITY: &[FamilyRow]`, where a `FamilyRow` carries the family key (a stable id such as `error-context`), the registered names per language, and one `LangParity` per column language (Go, TypeScript with TSX, JavaScript, Python, Java, Kotlin); Bash is a single status per row, not a gap column:

   ```rust
   enum LangParity {
       Supported { via: Reach },            // proven: fires on a fixture, or registry-proven for day-one cells
       NotApplicable(&'static str),         // non-empty reason that meets the existing reason-quality test
       Planned(&'static str),               // must contain #<issue>, a real open issue
       EvidenceGate(&'static str),          // E cells: names the gate task/issue; allowed only until the gate runs
   }
   ```

   `Reach` is reused from `rust_parity.rs` (`ScopeGlob`, `Sibling`, `ExtractorEmits`, `OptIn`); `ExtractorEmits` is proven by `LanguageCapabilities` (ADR-001 point 3) instead of a hand-built fixture where possible.
2. The test iterates `Language::ALL` (`src/checker.rs:85`) so a new `Language` variant fails to compile or fails the test until every family has a cell for it, the same discipline as the exhaustive `match` in `api_compat::supports`.
3. Direction checks mirror Rust ADR-002: every `default_checks()` and registered per-file name belongs to exactly one family row (no orphan), and every name a row cites is registered (no stale).
4. `Supported` cells need a positive-fixture proof when the cell is new in this project; day-one cells (`D`/`O` already registered before this project) are proven by registry membership plus `language()` equality, so the guard does not require 110 new fixtures.
5. `docs/language-parity.md` lists every family row and is checked against the table by a drift test, as `docs/rust-parity.md` is.
6. `rust_parity.rs` is untouched. Rust is not folded into the new table (open question Q7), so the Rust guard keeps its names and its published doc anchors.
7. **Rust-side coupling.** `rust_parity.rs` requires a row for every default and every registered non-default name (`src/rust_parity/tests.rs:71-118`), so each new `<base>-<lang>` name also needs a `Not applicable for Rust` row. The rows for non-Rust names are derived from `LANGUAGE_PARITY` rather than written by hand (plan Task T0.3h); the published Rust doc text for existing rows stays byte-identical.
8. `EvidenceGate` rows expire: the guard fails if an `EvidenceGate` row remains once its gate task is marked done in the plan's task table (checked by a constant per row), so `E` does not become a permanent parking state.

## Consequences

- Adding a default check forces a decision for each column language in the same PR. This costs the author a few lines of `NotApplicable` reasons; it is the point.
- Two guards coexist (Rust by name, others by family). The cost of keeping them is lower than a migration that risks the Rust doc anchors that tool output links to (test `doc_should_PinAnchors_When_ToolOutputLinksToThem`, `src/rust_parity/tests.rs`).
- The `kibitzer check list --language <lang>` coverage section, today Rust-only, reads this table (plan Story 0.3).
