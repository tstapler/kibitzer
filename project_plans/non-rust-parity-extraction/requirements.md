# Requirements: non-Rust parity through extraction of the language-neutral core

**Date**: 2026-12-25
**Status**: Draft for owner review (plan only; no product code is written until the owner approves `implementation/plan.md`)
**Base**: `origin/master` at `a7c8705` at the time of writing
**Predecessor**: `project_plans/rust-check-parity/` (umbrella #184, closed) and `docs/rust-parity.md`

Labels: **VERIFIED** (command run or source opened; cited) and **INFERRED** (reasoned, not run).

## 1. Problem

The Rust parity project proved the checks are worth porting, and it left a cost structure that does not scale to the other eight `Language` variants (`src/checker.rs:70`, VERIFIED: Go, TypeScript, Tsx, JavaScript, Python, Java, Kotlin, Rust, Bash).

1. **The ports are mostly copies, not shared cores.** `ADR-001` of the Rust project chose "extract a Spec/core, register one sibling per language" (`project_plans/rust-check-parity/decisions/ADR-001-spec-extraction-not-per-language-copies.md`). Only the syntax-rules engine (`LangRuleConfig`, `src/checkers/rules.rs:264`), `sentinel-return` (`LangSpec`, `src/checkers/sentinel_return.rs:16`, 50 to 76 lines per language file) and `test-no-assertion` (`TestCodeProfile`) follow it. VERIFIED by a same-name `fn` comparison of each Go/Java file against its Rust sibling (code before the first test-module attribute; the five `Checker` trait methods `check`, `name`, `description`, `language`, `file_globs` are excluded from the last column):

   | Pair | Non-test lines (Go or Java / Rust) | Same-named `fn`s beyond the trait methods |
   |---|---|---|
   | `split_loop.rs` / `split_loop_rust.rs` | 608 / 535 | 13 (18 same-named in total; 1 identical, see below) |
   | `go_error_context.rs` / `rust_error_context.rs` | 324 / 271 | 0 |
   | `go_ignored_error.rs` / `rust_ignored_error.rs` | 148 / 203 | 0 |
   | `java_lost_exception_cause.rs` / `lost_error_cause_rust.rs` | 447 / 1300 | 0 |
   | `isp_fat_interface.rs` / `isp_fat_interface_rust.rs` | 329 / 790 | 0 |
   | `encapsulate_variable.rs` / `encapsulate_variable_rust.rs` | 280 / 462 | 0 |
   | `remove_setting_method.rs` / `remove_setting_method/rust.rs` | 178 / 393 | 1 (`needs_private_symbols`, an `ArchModelChecker` method) |
   | `refactor_split.rs` / `refactor_split_rust.rs` | 1353 / 1634 | 0 |

   `split_loop` is one algorithm written twice and then diverged. Of the 13 same-named non-trait functions, one (`commit_update`) is identical and two (`scan_children`, `expand_deps`) are 0.92 to 0.94 similar by `difflib` ratio; the rest diverge (0.04 to 0.74, for example `scan_statements` 0.04, `accumulator_target` 0.19, `record_assignment` 0.21) (VERIFIED by `difflib.SequenceMatcher` on each function body). Folding it into one core is therefore a real merge of diverged logic, not a deletion. The others are independent implementations that happen to share a trait shape. Adding Python, TypeScript, JavaScript, Java and Kotlin the same way multiplies that by five.
2. **The model checks are language-neutral in design but Go-bound in code.** `feature_envy.rs`, `god_class.rs`, `isp_fat_interface.rs`, `encapsulate_variable.rs`, `extract_superclass.rs` and `remove_setting_method.rs` re-walk Go source, or filter on `extension == "go"`/`"rs"`, or branch into a Rust `Arm` (`parameter_object.rs:111`, `single_call_site_delegation.rs:175`, `middle_man.rs:62`). Which languages feed them is decided by scattered capability functions in `symbol_extract.rs` and `import_graph.rs` (see plan section 2.3).
3. **Nothing forces a non-Rust classification.** `src/rust_parity.rs` guards Rust only. A new check can ship with no decision about Python, Java or Kotlin, and the gap is invisible. `docs/rust-parity.md` documents that the `RustParity` enum name was kept language-neutral for exactly this future use (Rust `ADR-002`).

## 2. Goal

Reach a state where, for every (check family, language) pair in the plan's gap table, the pair is exactly one of: served by default, served opt-in with a measured reason, judged not applicable with a written reason, or planned under a real issue number, and a test fails when that stops being true. Do it by extracting the language-neutral core of each check (metrics, thresholds, grouping, exemptions, finding construction) out of per-language walkers, and by shrinking each language to a declared adapter surface.

The full scope is in scope. No row of the gap table is deferred by this document; ordering is by dependency and risk (spikes first), not by cutting.

## 3. Definitions

- **Core**: language-neutral logic. Example: the `split-loop` accumulator/guard analysis, the finding message, the thresholds.
- **Adapter surface**: what a language must supply to use a core. Three forms, chosen per check (plan section 3): a node-kind table (`Spec`), a recognizer function set (`Idiom`), or extractor data plus a capability flag (`LanguageCapabilities`).
- **Parity** (non-Rust): a cell of the gap table is `D` (default on), `O` (registered, opt-in), `N` (not applicable, reason recorded), or `G`/`E` (open work, `G` a port of a check whose idiom exists in that language, `E` an analogue that needs an evidence gate first). Parity is reached when no cell is `G` or `E`.
- **Default-on**: the promotion rule recorded in the owner's memory (2026-12-24) and in `project_plans/rust-check-parity/decisions/ADR-006-default-vs-opt-in-policy.md`: hand-built positive/negative examples behave; every corpus finding triaged; Wilson 95% upper bound of the false-positive rate at most 40%; and a fresh independent labeler confirms. Author-labeled numbers justify review, not default-on.

## 4. Success criteria

| ID | Criterion | How it is measured |
|---|---|---|
| S1 | Zero unclassified (check family, language) cells | The generalized guard test (`ADR-002`) passes; a new default check without rows fails CI |
| S2 | Zero `G` cells and zero unresolved `E` cells, each closed to `D`, `O`, `N` (with reason) or a `Planned` row naming a real issue | Count rows in `docs/language-parity.md` by status |
| S3 | Go and Rust behavior unchanged by every extraction | The registry diff gate shows an empty diff for every extraction PR (precedent: `docs/rust-parity-expected-diff/`) |
| S4 | Per-language adapter size is small and tracked | Non-test lines of each new language adapter file. Baseline for the target: the `sentinel-return` language files (50 to 76 lines). The target for a Tier 1 adapter is at most 150 non-test lines (INFERRED target; recalibrate after the first two languages land) |
| S5 | No default-on check exceeds the 40% false-positive bound | Wilson upper bound and an independent labeler recorded in each `docs/<check>-<lang>-false-positives.md` |
| S6 | No check works only with a config file | `CLAUDE.md` rule "Work without a config file"; each new capability ships on or opt-in by registration, with an opt-out key, never an opt-in key |

## 5. Constraints (from `CLAUDE.md` and prior decisions)

1. A new per-file checker that needs no repo-specific setup goes in `config::default_checks()` as part of landing it, or is registered opt-in with the measured reason (ADR-006). `CLAUDE.md` "Default check catalog" says a new per-file checker lands in `default_checks()`; this project departs from that for new per-language names, registering them opt-in and flipping to default only through the corpus task, on the basis of the owner's promotion rule (section 3), ADR-006 and the opt-in machinery in plan Task T0.3f.
2. Every functional change needs a backtest, not only unit tests (`CLAUDE.md` "Backtest every functional change"). A pure extraction that is behavior-identical still needs the before/after diff against a baseline worktree.
3. A `Checker` has one `language()` (`src/checker.rs`, ADR-001 of the Rust project). The extraction keeps one registered name per (family, language); it does not widen a Go checker to other grammars.
4. Release is `cargo-dist` on a pushed tag, owned by the owner (`CLAUDE.md` "Cutting a release"). The plan does not tag or release.
5. Docs-only for this PR: no product code, no config change, no registry change.

## 6. Non-goals (boundaries, not downscaling)

- No change to the Rust siblings' behavior. They are refactored onto the shared cores only when byte-identical.
- No change to the default/opt-in state of checks that are already registered (the Java exception trio, `sentinel-return-typescript`/`-python`, `split-loop-go`). Their re-measurement under the promotion rule is tracked separately; the guard will show them as `O`.
- No new checks that have no Go or Rust origin. The `E` rows are analogues of existing checks and pass the `docs/check-ideas.md` evidence bar first.
- No replacement of tree-sitter walking with a rule language. `docs/rule-language-design.md` (on open PR #289, proposal only) is an input to the adapter-surface decision; see open question Q1.

## 7. Open questions for the owner

These are decisions only the owner can make; the plan proceeds on the stated default and flags where a different answer changes the plan.

1. **Q1 adapter representation.** Const Rust tables (`Spec`/`Idiom`), as in `LangRuleConfig`, or a fact-schema first approach compatible with the Datalog proposal in PR #289? Plan default: const tables, kept as plain data so they can be re-expressed as `kind_role` facts later.
2. **Q2 `Language` granularity.** TypeScript and TSX are separate `Language` variants with separate registered names. Plan default: one `Spec` per grammar family, two registrations (as today).
3. **Q3 Bash.** The gap table excludes Bash (no types, no error idiom). Plan default: Bash stays text-family only (syntax-rules, comment-quality, file-size, duplicate-code), classified `N` for the rest in the guard.
4. **Q4 test-file and generated-file detector consolidation.** `docs/ast-helpers.md` lists 12 test-file and 8 generated-file detectors with different semantics and says the choice was left to the owner. Plan default: new cores use one `LanguageProfile` predicate; old detectors are migrated only where verified identical.
5. **Q5 analog checks (`E` cells).** Build only if the evidence gate finds occurrences; otherwise close as `N` with the counts recorded. Plan default as stated; the owner may override a specific row.
6. **Q6 dynamic-language scope.** For JavaScript and untyped Python, checks that need static types (`primitive-obsession`, `isp-fat-interface`) are `N` or `E` in the table. Stated as the plan's position, overridable.
7. **Q7 guard naming.** Keep `rust_parity.rs` as is and add `language_parity.rs` (plan default), or fold Rust into the new table.
8. **Q8 PR #289 sequencing.** Should the rule-language decision happen before the Tier 3 model-check work (which is where its fact schema would matter most)?
9. **Q9 promotion sample size.** Rust ADR-006 requires a pooled n of at least 30 from at least 2 repos that produced findings; the owner waived the 30-finding bar on 2026-12-24 (repo false-positive docs). Does the two-repo requirement still apply? Plan default: report per-repo, do not block on it.
