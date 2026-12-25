# ADR-001: Extract each check's core by tier (Spec table, Idiom recognizers, capability-gated model checks); keep one registered name per language

**Status**: Draft (proposed; awaiting owner approval of the plan)
**Date**: 2026-12-25
**Supersedes**: nothing. Completes the intent of `project_plans/rust-check-parity/decisions/ADR-001-spec-extraction-not-per-language-copies.md` (called "Rust ADR-001" below), which chose spec extraction but was followed in only part of the code.

## Context

Rust ADR-001 chose "extract a Spec/core, register one sibling checker per language". Reading the code at `a7c8705` shows three different shapes of check, and one extraction method does not fit all three (evidence: `requirements.md` section 1, and plan section 2):

1. **Vocabulary-only checks.** The only per-language difference is node-kind names and a few word lists. `sentinel_return.rs` (`LangSpec`, 175 lines including the registration macro, plus 50 to 76 lines per language file) and `rules.rs` (`LangRuleConfig`) already work this way. `split_loop.rs` and `split_loop_rust.rs` are the counter-example: 13 same-named helpers written twice, one identical, two near-identical and the rest diverged, so folding them is a merge of diverged logic.
2. **Idiom checks.** The error-handling family (`ignored-error`, `error-context`, `lost-exception-cause`) differs by language semantics (Go multi-return `error`, Java `catch`, Rust `Result` and `?`), not only by node-kind names. A node-kind table cannot express "the last return value is an `error` and is discarded". The Go, Java and Rust implementations share only the five `Checker` trait methods.
3. **Model checks.** `parameter-object`, `feature-envy`, `god-class` and the hierarchy checks run over `ArchModel`, so they are language-neutral by design. Their reach per language is set by what the extractor emits (`params` for Go, TS/TSX and Rust only; `field_accesses` for Go and Rust only; call edges for Go, TS/TSX, JS and Rust; type relations for every language except Python and Bash; all VERIFIED in `src/symbol_extract.rs` `extract_params`, `field_access_supports`, `call_graph_supports`, `type_relation_supports`) and by in-check `extension == "go"`/`"rs"` filters and `Arm::Rust` branches.

A `Checker` has exactly one `language()` and registered names are unique (Rust ADR-001 context; `config::default_checks_ids_are_unique`), so a core cannot be one multi-language registered checker without changing the checker framework.

## Decision

1. **Tier 1, Spec-core.** For vocabulary-only checks, move the algorithm into a core module that takes a `const` `<Name>Spec` of node kinds and word lists, following `sentinel_return.rs`. Each language is one small file plus tests. Applies to: `split-loop`, `file-complexity`, `primitive-obsession`, `bulk-fetch-linear-scan`, `table-driven-test-candidate`, the `syntax-rules` conditional smells, and `test-no-assertion` (already a profile).
2. **Tier 2, Idiom core.** For idiom checks, extract only what is truly shared: the scan driver, test and generated skipping, exemption lists, thresholds, finding construction and message wording. The language supplies a recognizer (`fn sites(&self, ctx) -> Vec<Site>`) and its vocabulary. Do not force a node-kind table onto an idiom.
3. **Tier 3, capability-gated model checks.** Replace every `extension == "go"`/`"rs"` filter and `Arm::Rust` branch by one `LanguageCapabilities` table (one exhaustive `match` per `Language`, the style of `api_compat::supports`, `src/api_compat/mod.rs:113`) and a shared arm selector. A model check declares which capabilities it needs; the extractor work that makes a capability true for a new language is a separate, spike-gated task.
4. **One registered name per (family, language)** stays (Rust ADR-001 points 2 to 5a). A new name keeps its family's existing style: suffix (`sentinel-return-<lang>`, `split-loop-<lang>`, `test-no-assertion-<lang>`, `syntax-rules-<lang>`) or prefix (`go-`, `java-`, `rust-` for the error family and `*-file-size`); a family with no instance yet uses the suffix form. Shipped Rust names differ from Rust ADR-001's plan (`rust-ignored-error`, not `ignored-error-rust`), so the guard keys on registered names, not on a derived pattern. No `Checker::language()` change.
5. **Extractor-data changes and filter-lifting ports ship gated.** A change that makes a capability true for a new language (`extract_params`, `call_graph_supports`, `type_relation_supports`, field data), and a port that removes a `go`/`rs` filter from a default whole-repo check (`extract-superclass`, `pull-up-field`, `push-down-field`, `go-encapsulate-variable`), and field-data tasks specifically (they feed the default-on `pull-up-field` and `push-down-field`, which have no language filter), would make the default-on whole-repo checks (`hierarchy_checks()`, `parameter-object`, `config.rs:1132-1141,1317`, `scope` empty) fire on that language at merge. Each such change ships with the language excluded (a scope exclusion or per-language flag, default off), or under a new opt-in name where the existing entry is pinned to one language (`package-size-<lang>`); the evidence task for the affected rows lifts it. Per-file spec checks are always registered opt-in first (plan section 3).
6. **Adapters are plain `const` data or small functions**, never trait objects holding state, so they can later be re-expressed as facts if the rule-language proposal (PR #289) is accepted (open question Q1).
7. **Rule of three for spec fields.** A field is added to a `Spec` only when two languages need it. `LangRuleConfig` (30 fields over 123 lines, `rules.rs:264-386`) is the cautionary example; a spec that grows past 15 fields is split by sub-rule (INFERRED threshold).
8. **Extraction PRs are behavior-identical for Go and Rust.** Each is proven by the registry diff gate (`scripts/registry-diff-gate.sh`) with an empty expected-diff, before any new language is added on top of it in a separate PR.

## Alternatives rejected

- **One universal `Spec` for all checks.** Tier 2 and Tier 3 differences are semantic, not lexical; the table would become a second language.
- **Copy per language (what the Rust ports mostly did).** N copies of each fix, and idioms leak across languages (`if err != nil` into Rust was the named risk in the Rust plan).
- **Make `Checker::language()` multi-valued.** Touches every checker and the parse dispatch; rejected in Rust ADR-001 for the same reason.
- **Delegate to external linters** (ruff, ESLint, detekt, errorprone). Not diff-aware, needs a toolchain and a buildable project; not default-on capable. Optional complement only.

## Consequences

- Every Tier 1 and Tier 2 story starts with a Go (and Rust) extraction PR that must be a no-op, then adds languages. This spends cost up front to make each later language cheap; the metric is S4 in `requirements.md`.
- The Go arms of model checks that re-walk Go source (`collect_typed_locals`, `find_method_node` in `god_class.rs`) need a per-language local-type-resolution adapter before a second language can use them; that is the largest single piece of Tier 3 and is spike-gated.
- `LanguageCapabilities` becomes the one place that answers "which languages does this feed", which the generalized guard (ADR-002) reads.
