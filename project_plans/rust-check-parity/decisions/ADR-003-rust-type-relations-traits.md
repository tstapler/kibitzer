# ADR-003: Rust type relations: `impl Trait for Type` is Implements, supertraits are Extends; Type-to-Type hierarchy checks stay N/A

**Status**: Accepted (amended in repair round 3: `list_supertypes`/`list_subtypes` parity row lives in `FEATURE_PARITY`; whole-registry diff gate on Task 1.4c)
**Date**: 2026-11-14

## Context
Hierarchy checks read `ArchModel.type_edges`, gated by `type_relation_supports` (`src/symbol_extract.rs` ~L1679), not `declarations.rs` (requirements.md baseline corrected). Rust has no struct inheritance. A pinned test (~L3172) asserts Rust is unsupported.

## Decision
Add Rust to `type_relation_supports`: `impl_item` with a `trait` field gives `Implements` (`kind_hint` set at walk time); `trait_item` bounds give `Extends` between two `Interface` symbols. Blanket and external-type impls are dropped. The five Type-to-Type hierarchy checks (`remove-subclass`, `collapse-hierarchy`, `push-down-field`, `pull-up-field`, `pull-up-constructor-body`) are already inert on Rust edges because `resolved_extends` (`hierarchy_checks.rs:18`) keeps only `Extends` edges whose endpoints are in `type_index` (`SymbolKind::Type` only); Rust trait edges are `Interface`/`Implements`. No per-check allow-list is added; a regression test on the Story 1.4 fixtures proves silence (N/A, reasons in the parity table). The real risk is the other `type_edges` consumers (about 12, incl. `single_call_site_delegation.rs`, `isp_fat_interface.rs`, `middle_man.rs`, `feature_envy.rs`, `god_class.rs`, `extract_class.rs`, `extract_superclass.rs`, `lsp.rs`, `arch_export.rs`, `arch_diagram.rs`, `mcp.rs`, `go_package_focus.rs`, `split_sim/refs.rs`): Task 1.4c audits each `Implements` consumer, adds an allow-list only where one would begin firing on Rust, and checks export/diagram goldens. `pull-up-method` gets a new Implements-based sibling-grouping strategy in `pull_up_common.rs` (restructure, Story 5.1). Update the pinned tests.

Parity bookkeeping: `list_supertypes`/`list_subtypes` are MCP tools, not checks, so their Rust row is `FEATURE_PARITY` `Supported{ExtractorEmits("type_edges")}` with a `RUST_FIXTURES` entry (ADR-002). Because enabling Rust `type_edges` changes shared model output, Task 1.4c also runs the whole-registry before/after diff gate (all registered checkers plus `architecture_assessment` on ripgrep, servo, deno, isolated caches, committed expected-diff list).

## Consequences
Unlocks `list_supertypes`/`list_subtypes` and `pull-up-method`. Derive-generated impls are invisible (accepted false negative). Recall caveat: resolution is same-package then globally unique (`arch_model.rs:802`), and Rust traits mostly live in other modules with colliding bare names (`Error`, `Config`), so many edges stay unresolved; Task 5.2a measures the resolved fraction on ripgrep and servo and records it.
