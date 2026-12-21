# ADR-002: Parity guard is a typed const table in `src/rust_parity.rs` with an explicit reachability enum

**Status**: Accepted (redesigned after Phase 3 review; amended in repair round 3: datum list, MCP/hotspots rows, opt-in self-reference, umbrella issue)
**Date**: 2026-11-14

## Context
Requirements need a test that fails when a default check lacks a Rust classification. Whole-repo checks have empty `scope`, so a `*.rs` glob cannot prove support (`research/features.md` 6.10). The first draft had defects: rows for non-default checks contradicted the stale-row test; there was no way to say "covered by a differently named check" (`go-error-context` is served by `error-context-rust`); a "whole-repo language gate" was assumed but does not exist (hierarchy checks sniff extensions, `parameter-object` has no gate); `Supported` was a hand-flipped label with no proof it fires on Rust. ADR-006 also disagreed with the first ADR-002 on opt-in rows.

## Decision
Three tables, one enum, in `src/rust_parity.rs` (`DEFAULT_PARITY`, `NON_DEFAULT_PARITY`, `FEATURE_PARITY`):

```rust
enum RustParity {
    Supported { via: Reach },          // Rust is served; `via` says how to prove it
    NotApplicable(&'static str),       // non-empty reason
    Planned(&'static str),             // must contain `#<issue>`
}
enum Reach {
    ScopeGlob,                          // this check's own scope admits x.rs and language() == Rust (or None for text checks)
    Sibling(&'static str),              // covered by a differently named registered check, e.g. "error-context-rust"
    ExtractorEmits(&'static str),       // named extractor datum exists for Rust. Open list, one proof per datum: "params" | "type_edges" | "trait_provenance" | "declarations" | "import_graph" | "field_accesses" | "complexity"
    OptIn(&'static str),                // implemented, registered but off by default; names the registered check (an opt-in sibling's own row names itself, intentionally: the guard proves it is registered, absent from default_checks() and fires)
}
```

- `DEFAULT_PARITY: &[(&str, RustParity)]` is keyed on `default_checks()` names, checked in both directions (missing and stale).
- `NON_DEFAULT_PARITY: &[(&str, RustParity)]` covers registered-but-not-default **checks** (`lcom`, `god-class`, `feature-envy`, `isp-fat-interface`, `single-call-site-delegation`, `remove-middle-man`, `remove-setting-method`, `content-rules`/`naming-rules`, opt-in Rust siblings). Its stale-row test checks names against one test helper, the registry union of ALL FOUR registries: `checker::registry` (`checker.rs:270`), `architecture_checks::registry` (`architecture_checks.rs:74`, six structural checkers only), the model-checker registry behind `architecture_checks::model_registry`/`lookup_model` (`:740-753`; `lcom`, `god-class`, `feature-envy`, `isp-fat-interface`, `single-call-site-delegation`, `remove-middle-man`, `remove-setting-method`, hierarchy checks), and `declaration_checks::registry` (`declaration_checks.rs:34`). Per-row `test-no-assertion-*` globs are expanded into `-go`/`-python`/`-kotlin` registered names before the check. The same reason/issue-ref validation applies.
- `FEATURE_PARITY: &[(&str, RustParity)]` is a third set for rows that are not checkers: `affected` (config/CLI surface, `arch_export.rs:349`), `hotspots`, split/refactor operations, `list_callers`/`list_callees`, and other MCP tools including `list_supertypes`/`list_subtypes` (`Supported{ExtractorEmits("type_edges")}`). `DEFAULT_PARITY` stays keyed strictly on `default_checks()` names, so a non-check name never goes there. It is exempt from the stale-name test (no registry holds these names) but every row still needs a non-empty reason (`NotApplicable`) or an issue ref (`Planned`, `#NNN`), and `Supported` rows still need a `RUST_FIXTURES` entry.
- Per-`Reach` proof tests: `ScopeGlob` matches a sample `x.rs` via `crate::glob`; `Sibling(n)` requires `n` to be a registered name that itself has a `Supported` row, looked up in both `DEFAULT_PARITY` and `NON_DEFAULT_PARITY`. When the sibling ships opt-in (absent from `default_checks()`), the Go/Java row uses `Supported{OptIn(n)}` instead of `Sibling(n)`, so the table never says Rust is served by default when it is not; `docs/rust-parity.md` carries the doc note. `ExtractorEmits` runs a Rust fixture and asserts the datum is non-empty; `OptIn(n)` requires `n` registered and absent from `default_checks()`.
- **Positive-fixture proof.** An explicit table `RUST_FIXTURES: &[(&str, fn() -> usize)]` maps every `Supported` row's check name (the serving check for `Sibling`/`OptIn`) to a function that runs a Rust positive fixture and returns the finding count; the guard asserts every `Supported` row has an entry and the count is >= 1. This defends "supported but never fires" (`research/pitfalls.md` 1). Fixtures are the ones the stories already write (DoD-P step 3), referenced rather than duplicated. The thirteen rows that are `Supported` from day one (`duplicate-code`, `duplicate-code-cross-file`, `duplicate-code-fuzzy`, `rust-file-size`, `syntax-rules-rust` including `replace-magic-literal`, `comment-quality-rust`, `inline-ignore`, `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`) have no story fixture, so Task 1.5f writes them; the structural ones use `ExtractorEmits("import_graph")` in `NON_DEFAULT_PARITY`. `RUST_FIXTURES` entries take a harness enum (`PerFile(src)` via `check_rust_source`, `TempRepo(files)` that builds a temp repo and runs the whole-repo or model checker through its registry entry), so model and whole-repo checks (`parameter-object`, `duplicate-code-cross-file`) are drivable.
- `docs/rust-parity.md` must list every row of all three tables.
- Placeholder `#TBD-<epic>` is not used: `Planned` rows carry a real `#NNN` from the start, namely the single `UMBRELLA_ISSUE` const created under owner decision D1 (Task 1.5e), refined to per-epic issues in Story 7.2. The strict `#NNN` check is on from Story 1.5. A `Planned` row for a deferral also needs an owner-approval flag in `docs/rust-parity.md`, enforced by Story 7.2/8.1.
- No "whole-repo language gate" rule: reachability for model checks is `ExtractorEmits` only.

## Consequences
Adding a default check forces a classification in the same PR; opt-in is a first-class, proven state (reconciles ADR-006: opt-in checks have a `NON_DEFAULT_PARITY` row `Supported{via: OptIn}` and a doc note). Tests: a `NON_DEFAULT_PARITY` row naming a model checker such as `god-class` passes the stale test; a `FEATURE_PARITY` row such as `affected` is not checked against any registry. The enum name stays language-neutral for a future Java/Kotlin guard (not built now). `go-error-context` and kin are `Supported{via: Sibling("error-context-rust")}`, not a lie as `NotApplicable`.
