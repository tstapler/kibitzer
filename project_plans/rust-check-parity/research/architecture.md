# Research: Architecture — rust-check-parity

Method: reads of `src/checkers/`, `src/config.rs`, `src/symbol_extract.rs`, `src/hierarchy_checks.rs`, `src/arch_model.rs`, `src/declarations.rs`, plus prior `project_plans/{bash-shell-support,type-hierarchy-graph,architecture-export}/research/architecture.md`. VERIFIED = file opened or command run this session; INFERRED = reasoning.

## 1. How per-language checkers are organized (and what ports to Rust cheaply)

There are three patterns, not two. Rust parity should pick per check family:

| Pattern | Example | Rust cost |
|---|---|---|
| **Declarative per-language spec + macro** | `src/checkers/sentinel_return_java.rs` is ~15 lines of `LangSpec { catch_kinds, function_kinds, return_kinds, nullable_type_markers }` fed to `sentinel_checker!` in `sentinel_return.rs:144`. One file per language, near-zero logic. VERIFIED. | Lowest. A `sentinel_return_rust.rs` is one spec plus tests. But Rust has no `catch`: the "error path" is `Err(..)` arms / `.unwrap_or(-1)`, so `catch_kinds` does not map. Needs a design decision (see risk below), not just a spec. |
| **Shared engine + `LangRuleConfig` table** | `checkers/rules.rs` `lang_config(Language)` (`rules.rs:947` has `Language::Rust => rust_lang_config()`). Rust is already a first-class row here: `syntax-rules-rust`, `comment-quality-rust`. VERIFIED. Bash was added as one new arm plus `fn` hooks (bash-shell-support research, section 5). | Already done for the rules family. Any new rule in that engine gets Rust for free if the Rust row fills the new field. |
| **Hand-written single-language checker** | `primitive_obsession.rs` (`language() = Go`, `file_globs = **/*.go`), `go_*`, `java_*`, `introduce_special_case.rs`, `split_loop.rs`. Logic and Go node kinds are fused. | Highest. Each needs either generalization into a per-language spec or a sibling `_rust.rs` file. |

Recommendation (INFERRED from the above): do not write N `*_rust.rs` copies of Go logic. For each Go-only checker, extract the language-specific bits (node kinds, param extraction, type-primitive set) into a spec struct and register one checker per language, following `sentinel_checker!` and `LangRuleConfig`. `primitive-obsession` (a primitive set plus a parameter-list walk) and `parameter-object` fit this directly; `rules.rs` already has Rust `parameters` handling (`rules.rs:443-451`, `rust_*_params`) to reuse. The Java file-per-language layout is fine when the spec is declarative; it is the wrong shape when logic differs per language.

Per-language-variant touch points: the bash-shell-support research already lists every site (`Language::ALL`, `tree_walk::comment_kinds`, `file_size`, `inline_ignores/hint.rs` wildcard arm, etc.). Rust is already a variant, so that checklist does not recur. The reusable lesson is that wildcard `_ =>` arms are the silent-gap source (`hint.rs`); parity work should grep `Language::Rust` against `Language::Java` and diff the two sets rather than trust the baseline in requirements.md.

Registry facts the guard depends on (VERIFIED): native checkers register through `inventory::submit!(CheckerFactory)` and are enumerated by `checker::registry()` (`checker.rs:270`), each exposing `language() -> Option<Language>` and `file_globs()`. Architecture checkers are in a separate `architecture_checks::registry()` (`architecture_checks.rs:74`, six entries) plus `lookup_model` (`:753`) for `ArchModelChecker`s, plus `declaration_checks::lookup`. The hierarchy checks are `whole_repo_check(name, name)` entries (`config.rs:912-923`), so they resolve via the model path, not `checker::registry()`.

## 2. Type-hierarchy checks: do Rust traits map soundly?

How the model is built (VERIFIED):
- `declarations.rs` is NOT the hierarchy source. It is a flat declaration list for content/naming rules, has no Rust arm (explicit comment at `declarations.rs:116-123`), and no inheritance data. The requirements.md baseline lumps it in wrongly.
- Hierarchy checks read `ArchModel.type_edges` (`TypeRelationEdge { from, to, kind: Extends|Implements, resolved }`), built from raw sites by `extract_type_relation_sites_for_file` (`symbol_extract.rs:1738`) and resolved in `arch_model::resolve_type_edges` (`arch_model.rs:888`). The gate is `type_relation_supports` (`symbol_extract.rs:1679`): Go, TS/TSX, JS, Java, Kotlin only. Rust and Python are out (Python is not a "parity" topic here but shows the gate is a plain allowlist).
- `hierarchy_checks::resolved_extends` (`hierarchy_checks.rs:26`) trusts only resolved `Extends` edges between modeled `Type` symbols. `Implements` appears in `hierarchy_checks.rs:283` and in `single_call_site_delegation.rs:63-85` (interface-method carve-out), not in the inheritance-shaped checks.
- Per-language edge sources: Java `extends`/`implements` keywords give the kind at walk time (`java_class_type_relations`, `java_interface_type_relations`); TS/JS likewise (`ts_class_heritage_relations`); Kotlin has a single `delegation_specifiers` list with `kind_hint: None`, kind decided at resolve time from the target's `SymbolKind` (`kotlin_delegation_type_relations`); Go uses embedded struct fields (`go_embedded_type_relations`) and embedded interfaces, also `kind_hint` ambiguous, resolved by target kind. Per the type-hierarchy-graph research (section 2), Go and Kotlin need the whole-repo `SymbolKind` index to choose Extends vs Implements.

Rust mapping (INFERRED from grammar facts in `symbol_extract.rs:172-195,277-292`, not yet tested against `tree-sitter-rust`):
- `impl Trait for Type` gives an `impl_item` with `trait` and `type` fields; `rust_impl_type_name` already reads `type`. This is soundly an **`Implements`** edge Type -> Trait (target kind is `Interface` because `trait_item` is in `interface_kinds`). It does not need kind inference: the `trait` field is the keyword equivalent, so `kind_hint = Some(Implements)`.
- Supertraits `trait A: B + C` (`trait_bounds` on `trait_item`) map to **`Extends`** between two `Interface` symbols, analogous to Java `interface_declaration extends`. Java's `java_interface_type_relations` is the template.
- Rust has no struct inheritance and struct "embedding" is composition. So `Extends` Type -> Type never exists for Rust.

Consequence per check (INFERRED, to be confirmed in the check-by-check classification):
- `remove-subclass`, `collapse-hierarchy`, `push-down-*`, `pull-up-*`, `extract-superclass`: all require resolved Type-to-Type `Extends`. They are **not applicable** to Rust, with the reason "no implementation inheritance; trait impls are Implements edges". Enabling `type_relation_supports(Rust)` would be harmless to them (no Type-to-Type edges, so nothing fires) but is also useless.
- Plausible Rust analogues exist only on the trait side: duplicated default-method bodies across `impl Trait for X` blocks (pull-up-method toward a trait default method), `isp-fat-interface` on fat traits, and `single-call-site-delegation`'s Implements carve-out (which gets correct Rust behavior the moment Implements edges exist). Those are candidates for "supported", not for the inheritance checks.
- Recommended order: (a) add Rust to `type_relation_supports` with `impl Trait for Type` -> Implements and supertraits -> Extends(Interface-to-Interface); this unlocks `single-call-site-delegation`, `isp-fat-interface`, `list_supertypes`/`list_subtypes` MCP for Rust; (b) classify the Type-to-Type inheritance checks N/A with the reason above. Caveats to test: `impl<T> Trait for Vec<T>` (target type is external, so `from` has no modeled symbol, drop silently); blanket impls; same trait implemented in `#[cfg(test)]` modules (use `is_ignorable_file`/`#[cfg(test)]` filtering, see #161); derive macros produce no `impl_item` in the tree (a hidden Implements edge, acceptable false negative).

## 3. Parity-guard test design

Goal: fail when a default check has no Rust classification.

- **Source of truth for "default checks"**: `config::default_checks()` (`config.rs:775`), keyed on `Check.name`. Not `checker::registry()`: that includes opt-in and plugin checkers, and the hierarchy checks are not in it (they resolve via the model path, see section 1). This matches the CLAUDE.md contract ("a new native checker goes in `default_checks()`").
- **Classification table**: a new file `src/rust_parity.rs` (or `src/checkers/rust_parity.rs`), `pub(crate) const RUST_PARITY: &[(&str, RustParity)]` where `enum RustParity { Supported, NotApplicable(&'static str), Planned(&'static str) }`. Keep it a plain const slice (no registration macro), so a reviewer sees every row in one diff. The `Planned` variant is for the migration window only; the end-state test forbids it.
- **Assertions** (as `#[cfg(test)]` tests in the same module):
  1. every name in `default_checks()` appears in `RUST_PARITY` exactly once (message names the missing check and says "classify it as Supported/NotApplicable");
  2. every `RUST_PARITY` name exists in `default_checks()` (catches rename/removal drift);
  3. `NotApplicable` reason is non-empty and not a placeholder (length floor);
  4. no `Planned` in the final state (a `const ALLOW_PLANNED: bool = false` flipped when the last gap lands, or simply removing the variant at that point);
  5. for `Supported`: check that Rust is actually reachable: either the check's `scope` contains a glob matching `x.rs` (use `crate::glob`), or it is an `architecture_checker`/`whole_repo_check` (empty scope, batch-only; for those, additionally assert `type_relation_supports`/the checker's own language gate admits Rust where relevant). This prevents "classified Supported" while the scope is `**/*.go`, exactly the current state of `primitive-obsession`.
- **Where it lives**: not `config.rs` tests. `config.rs` is 2181 lines with a 1192-2181 test module (about 1000 lines of tests), and the closest existing precedent (`config.rs:2158`, `inline-ignore` scope vs `Language::ALL`) shows tests there are tied to config internals. A dedicated module keeps the table next to a doc, and an optional second test can assert `docs/rust-parity.md` (the committed matrix from requirements) lists every row, generated from the same const, so doc and guard cannot drift. This answers requirements.md's open question.
- **Generalization**: shape the table as `(&str, LanguageParity)` keyed by `Language` only if the owner later wants Java/Kotlin guards; do not build it now (out of scope), but keep the enum name language-neutral enough to rename.
- Existing similar guards to mirror: `checker.rs` tests `from_extension_recognizes_every_language_variant` and `no_two_languages_claim_the_same_extension`, and `registry_contains_a_file_size_checker_per_language`.

## 4. Tech-debt disposition for hotspots

| File | Size | Disposition | Reasoning |
|---|---|---|---|
| `src/checkers/rules.rs` | 5607 lines (wc, VERIFIED) | **Extend as-is** | Rust already has a `rust_lang_config()` row and helpers. If new Rust rules need extra hooks, add a `LangRuleConfig` field (bash precedent, which absorbed a whole language with only hook fns). Refactoring a 5.6K-line file mid-parity would add review noise to a change already needing backtests per checker. Known smell (`slog_key_predicate` misnamed as a generic literal-exemption hook) is a separate rename. |
| `src/config.rs` | 2181 lines | **Isolate via seam** | Do not add a Rust matrix or the guard here. `default_checks()` is already split into family functions (`core_checks`, `hierarchy_checks`, ...) specifically to avoid merge conflicts (doc comment at `config.rs:~765`); new Rust families should follow that, e.g. `rust_checks()` chained in `default_checks()`, plus the guard in its own module. Widening a Go-only check's `scope` (e.g. `primitive-obsession` to `**/*.rs`) is a one-line edit in `core_checks`, acceptable inline. |
| `src/symbol_extract.rs` | large (not measured) | **Extend as-is** | `type_relation_supports` + `walk_type_relations` already dispatch per language by match arm; add a Rust arm and two small functions beside the Java/Kotlin ones, following the existing file convention. |
| Go-only checkers (`primitive_obsession.rs`, etc.) | small each | **Refactor-first per checker** (local, not repo-wide) | Extract the Go node-kind logic behind a language spec before adding Rust, rather than copying; do it inside that checker's own PR so the backtest compares before/after on Go (behavior must not change; CLAUDE.md requires the baseline-worktree comparison). Reject a global "split into per-language modules" refactor: out of scope. |

Risks flagged for the plan (INFERRED unless stated):
- Sentinel-return in Rust: `return Err(..)` is idiomatic, not a sentinel; `-1`/`None`-on-error patterns are `Option`/`Result` mishandling and clippy-adjacent. Expect high FP; the 40% opt-in bar (requirements.md) probably applies. Decide from a backtest, not from the spec.
- `?` and macro bodies: tree-sitter does not parse macro bodies as expressions (`macro_invocation` token trees), so Rust-fed checks silently under-report inside `println!`/`vec!`/custom macros. Document as known limit per check; do not attempt macro expansion.
- Backtest corpus: `clone-backtest-repos.sh` already includes servo, deno, ripgrep (CLAUDE.md), so Rust-heavy scale testing is available without new infrastructure.
- The `hint.rs`-style wildcard-arm trap: when widening a checker's language gate, grep the checker for `_ =>` arms keyed on `Language`.

## Summary
- Reuse the declarative-spec shape (`sentinel_checker!` / `LangRuleConfig`) per Go-only checker rather than copying files; extract-then-add inside each checker's PR.
- Rust hierarchy: model `impl Trait for Type` as `Implements` and supertraits as `Extends(Interface->Interface)` via `type_relation_supports`; the Type-to-Type inheritance checks (remove-subclass, push-down/pull-up, collapse, extract-superclass) are not applicable, because `declarations.rs` is not the source and Rust has no struct inheritance.
- Guard lives in a new `src/rust_parity.rs` const table keyed on `default_checks()` names with both-direction and scope-reachability assertions; dispositions: `rules.rs` extend as-is, `config.rs` isolate via seam (`rust_checks()` family + separate guard module).
