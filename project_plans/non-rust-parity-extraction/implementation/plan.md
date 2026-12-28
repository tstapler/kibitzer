# Plan: non-Rust parity through extraction of the language-neutral core

**Date**: 2026-12-25
**Base**: `origin/master` at `a7c8705` at the time of writing (master has moved since; counts are as of that commit)
**Inputs**: `../requirements.md`, `../decisions/ADR-001-three-tier-extraction.md`, `../decisions/ADR-002-generalized-parity-guard.md`, `project_plans/rust-check-parity/` (precedent), `docs/rust-parity.md`
**Estimation**: `~/.claude/skills/sdd/skills/ESTIMATION.md` (cost classes, agent waves, named blockers; no human time). Bands and weights are INFERRED and recalibrate after the first implementer run.
**Labels**: VERIFIED (command run or source opened) and INFERRED.

Plan only. Nothing here is built until the owner approves it. Task IDs are `T<epic>.<story><letter>`; a `*` after a class marks a conditional task (gated by a spike or an evidence gate).

---

## 1. Per-language parity gap table

### 1.1 How the table was derived

- **Rows** are check families: the non-Rust-only and Go-origin rows of `docs/rust-parity.md` ("Default checks", "Non-default checks", "Features"), grouped by what a language would have to supply, plus the language-neutral families that already cover every language.
- **Per-file cells** (rows 1 to 23) come from the registry: `kibitzer check list` from a debug build of `a7c8705` (`CARGO_TARGET_DIR` under `~/.cache/kibitzer-wave/extraction/`), the `(language: X, ... state: on|off)` field of each line, saved and parsed by a script. Whole-repo and model checks (rows 24 to 44) come from reading each checker's language gate plus the extractor capability functions (section 2.2). Model-check cells are therefore **INFERRED from source, not from a run**; each model-check cell is confirmed with a one-file fixture in Task T0.3g before any port is scheduled, and the table is corrected where the fixture disagrees.
- **Columns**: Go, TypeScript (TypeScript and TSX share a grammar family; each registers its own names, so one column covers both), JavaScript, Python, Java, Kotlin. Rust is done (`docs/rust-parity.md`). Bash is excluded: it has `syntax-rules-bash`, `comment-quality-bash`, `bash-file-size` and `duplicate-code` and no types or error idiom, so every other family is `N` (open question Q3).
- **Cell codes**: `D` default on; `O` registered, off by default; `G` a port of an existing Go or Rust check whose idiom exists in that language and is not built (for rows 26 and 36 to 42 the extractor change is itself the port, and the field-data tasks T3.2b-e feed rows 38 and 40: it makes a default-on whole-repo check fire on the language, so it ships gated off, ADR-001 point 5, and the evidence task lifts the gate; the filter-lifting ports of rows 24, 34, 35, 38 and 40 likewise ship excluded or under a new opt-in name); `E` an analogue of an existing check that needs an evidence gate before anyone builds it (`docs/check-ideas.md` bar); `N` proposed not applicable (reason recorded in the guard; owner may overrule).

### 1.2 The table

| # | Family (registered names) | Go | TS | JS | Py | Java | Kt | Tier |
|---|---|---|---|---|---|---|---|---|
| 1 | `syntax-rules` core eight rules | D | D | D | D | D | D | - |
| 2 | `syntax-rules` `consolidate-conditional`, `remove-control-flag` | D | G | G | G | G | G | 1 |
| 3 | `comment-quality` | D | D | D | D | D | D | - |
| 4 | `*-file-size` | D | D | D | D | D | D | - |
| 5 | `duplicate-code`, `duplicate-code-cross-file` | D | D | D | D | D | D | - |
| 6 | `duplicate-code-fuzzy` | O | O | O | O | O | O | - |
| 7 | `inline-ignore` | D | D | D | D | D | D | - |
| 8 | `api-compat-*` | D | D | D | D | G | G | 1 |
| 9 | `sentinel-return-*` | N | O | D | O | D | D | - |
| 10 | `test-no-assertion-*` | O | G | G | O | G | O | 1 |
| 11 | ignored-error (`go-ignored-error`, `java-ignored-error`) | D | G | G | G | O | G | 2 |
| 12 | error-context (`go-error-context`, `java-error-context`) | D | G | G | G | D | G | 2 |
| 13 | lost-exception-cause (`java-lost-exception-cause`) | N | G | G | G | O | G | 2 |
| 14 | swallowed-interrupt (`java-swallowed-interrupt`) | N | N | N | N | O | E | 2 |
| 15 | `file-complexity` | D | G | G | G | G | G | 1 |
| 16 | `primitive-obsession` | D | G | N | E | G | G | 1 |
| 17 | bulk-fetch-linear-scan (`go-bulk-fetch-linear-scan`) | D | G | G | G | G | G | 1 |
| 18 | table-driven / parametrized test candidate | D | E | E | E | E | E | E4 |
| 19 | `split-loop-*` | O | G | G | G | G | G | 1 |
| 20 | type-switch density and clustering | D | E | E | E | E | E | E4 |
| 21 | `introduce-special-case` | D | E | E | E | E | E | E4 |
| 22 | `go-encapsulate-collection` | D | E | E | E | E | E | E4 |
| 23 | `go-blank-imports` | D | N | N | N | N | N | - |
| 24 | package-size (`go-package-size`) | D | G | G | G | G | G | 3 |
| 25 | `go-package-focus` | O | N | N | N | N | N | - |
| 26 | `parameter-object` | D | D | G | G | G | G | 3 |
| 27 | `feature-envy` | O | G | G | G | G | G | 3 |
| 28 | `god-class` | O | G | G | G | G | G | 3 |
| 29 | `lcom` | O | E | E | E | E | E | E4 |
| 30 | `isp-fat-interface` | O | G | N | E | G | G | 3 |
| 31 | `remove-middle-man` | O | O | O | G | G | G | 3 |
| 32 | `single-call-site-delegation` | O | O | O | G | G | G | 3 |
| 33 | `remove-setting-method` | O | G | G | G | G | G | 3 |
| 34 | `go-encapsulate-variable` | D | G | G | G | G | G | 3 |
| 35 | `extract-superclass` | D | G | G | G | G | G | 3 |
| 36 | `pull-up-method` | D | D | D | G | D | D | 3 |
| 37 | `pull-up-constructor-body` | N | D | D | G | D | D | 3 |
| 38 | `pull-up-field` | D | G | G | G | G | G | 3 |
| 39 | `push-down-method` | D | D | D | G | G | G | 3 |
| 40 | `push-down-field` | D | G | G | G | G | G | 3 |
| 41 | `remove-subclass` | D | D | D | G | G | G | 3 |
| 42 | `collapse-hierarchy` | D | D | D | G | G | G | 3 |
| 43 | `unreferenced-private-symbol` | O | O | O | G | G | G | 3 |
| 44 | structural family (`import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`) | O | O | O | O | O | O | - |

Re-derived on 2026-12-26 for T0.3b from the live registry (`kibitzer check list`, `Checker::language()`, `config::default_checks()`) and the capability table; the guard (`src/language_parity/table.rs`) derives D/O from the registry on every run. One-file fixtures through `kibitzer check architecture` then corrected four cells: `push-down-method` and `collapse-hierarchy` never fire on TypeScript or JavaScript (class methods are never `exported`, so push-down skips them and collapse sees none), so rows 39 and 42 are `G` for TS and JS, not `D`. Totals after the correction: D 70, O 36, G 111, E 28, N 19 (264); section 1.3 above is the pre-correction count. Other caveats the letters cannot show: (1) row 9, TypeScript: `sentinel-return-typescript` globs only `**/*.ts`, there is no `sentinel-return-tsx`, so the `O` covers `.ts` and not `.tsx` (the guard records it in `TSX_GAPS`); (2) row 1, Go: `syntax-rules-go` is on by default, but 8 of its 10 Go rules (after #299, #300, #309) are opt-in through `enable_rules`, so the `D` holds at name level only; (3) the Java and Kotlin cells of rows 41 and 42 stay `G`: `remove-subclass` reads `is_constant_return` (needs the call graph) and `collapse-hierarchy` skips both languages; the guard enforces this through its capability lists. T0.3g (2026-12-27) re-ran every model-check cell (rows 24 to 43) and the structural row 44 through the `kibitzer check architecture` dispatch on per-language fixtures (`testdata/language-parity-model/`, `src/language_parity/model_fixtures.rs`): all 43 `Supported` cells fire, every fixture in a `G`, `N` or `E` cell is silent, and no further cell changed. Row 44: `import-cycles`, `coupling`, `instability`, `layering`, `component-deps` and `dip-concrete-coupling` all fire for the six languages (`layering` and `component-deps` with a `layers` config in the fixture).

Evidence for the less obvious cells: row 8 `api_compat::supports` rejects Java and Kotlin with "needs access-modifier extraction" and "needs visibility extraction" (`src/api_compat/mod.rs:121-122`). Row 10: `SUPPORTED` in `src/checkers/test_no_assertion.rs:30` lists Go, Python, Kotlin, Rust, although `TestCodeProfile::for_language` exists for every language (`src/test_code/mod.rs:158-163`). Rows 31, 32, 43: `middle_man.rs` header "covers Go and TS/JS (`symbol_extract::call_graph_supports`)". Rows 36 to 42: `docs/hierarchy-cleanup-checks.md` "Languages" column (for example `push-down-field` and `pull-up-field` "Go only", `remove-subclass` "Java/Kotlin never fire: `is_constant_return` is always false"). Row 34: `encapsulate_variable.rs:110` filters `extension == "go"`. Row 35: `extract_superclass.rs:122` the same. Row 26: `extract_params` has arms for Go, TS/TSX and Rust only (`src/symbol_extract.rs:699`). Row 44: `has_import_graph` is true for every language except Bash (`src/import_graph.rs:1667`).

### 1.3 Totals (recounted)

Command: parse the table above (rows `| <n> | ... |`, six language columns) and count cell codes; reproduced in section 10 ("Recount commands").

| Code | All cells | Go | TS | JS | Py | Java | Kt |
|---|---|---|---|---|---|---|---|
| D | 74 | 27 | 12 | 12 | 6 | 9 | 8 |
| O | 36 | 13 | 6 | 5 | 4 | 5 | 3 |
| G | 107 | 0 | 18 | 17 | 24 | 23 | 25 |
| E | 28 | 0 | 5 | 5 | 7 | 5 | 6 |
| N | 19 | 4 | 3 | 5 | 3 | 2 | 2 |
| Total | 264 | 44 | 44 | 44 | 44 | 44 | 44 |

Cells by the Tier column (`G` / `E`): Tier 1, 28 / 1; Tier 2, 12 / 1; Tier 3, 67 / 1; E4 rows (18, 20, 21, 22, 29), 0 / 25. Sum G 107, E 28. The five non-Go columns hold all 107 `G` and all 28 `E` cells; the Go column has none.

---

## 2. What the code says about the real seams

### 2.1 Three shapes of check (VERIFIED by reading; line counts by command in section 10)

| Shape | Examples | What differs per language | What is language-neutral |
|---|---|---|---|
| Vocabulary-only | `sentinel-return` (done), `syntax-rules` (done), `split-loop`, `file-complexity`, `primitive-obsession`, `bulk-fetch`, `table-driven` | Node-kind names, a few word lists | The whole algorithm, thresholds, message |
| Idiom | `ignored-error`, `error-context`, `lost-exception-cause` | What counts as an error value, a discard, a wrap | Scan driver, test/generated skipping, allow-lists, finding construction |
| Model | `parameter-object`, `feature-envy`, `god-class`, hierarchy checks, `remove-middle-man` | Nothing in the check; the extractor must emit the data | The metric, the thresholds, the grouping |

The extraction method differs per shape (ADR-001), which is why this plan has three tiers and not one framework.

### 2.2 Extractor capability matrix (VERIFIED in source)

This is the scattered state the capability table (Story 0.1) centralizes. `Y` means the extractor emits the datum for that language.

| Capability (source) | Go | TS/TSX | JS | Py | Java | Kt | Rust |
|---|---|---|---|---|---|---|---|
| symbols (`lang_symbol_config`, `symbol_extract.rs:248`; Bash has empty kinds) | Y | Y | Y | Y | Y | Y | Y |
| params (`extract_params`, `:699`) | Y | Y | - | - | - | - | Y |
| struct field types (`extract_struct_field_types_for_file`, `:1676`) | Y | - | - | - | - | - | Y |
| field accesses (`field_access_supports`, `:1715`) | Y | - | - | - | - | - | Y |
| call edges (`call_graph_supports` `:1379`, `call_edges_supported` `:1390`) | Y | Y | Y | - | - | - | Y |
| type relations (`type_relation_supports`, `:2150`) | Y | Y | Y | - | Y | Y | Y |
| import graph (`has_import_graph`, `import_graph.rs:1667`) | Y | Y | Y | Y | Y | Y | Y |
| api-compat (`api_compat::supports`, `api_compat/mod.rs:113`) | Y | Y | Y | Y | - | - | Y |
| test-no-assertion (`SUPPORTED`, `test_no_assertion.rs:30`) | Y | - | - | Y | - | Y | Y |

### 2.3 Where Go and Rust arms are written twice inside one check

`parameter_object.rs:111` (`arm == Arm::Rust`), `single_call_site_delegation.rs:135-175` (`is_rust_file`), `middle_man.rs:38-87` (`is_rust_file`), `remove_setting_method.rs:114` (`extension != "rs"`), `unreferenced_symbols.rs:240` (`extension != "rs"`), `extract_superclass.rs:122,139` (`go` and `rs` arms), `encapsulate_variable.rs:110`. Separate Rust modules exist for `isp_fat_interface_rust.rs` (790 non-test lines against 329), `encapsulate_variable_rust.rs` (462 against 280) and `remove_setting_method/rust.rs` (393 against 178). A third language added the same way would add a third arm to each.

### 2.4 Two existing models to copy

- `sentinel_return.rs` (Tier 1): core 175 lines including the registration macro, 50 to 76 lines per language (`sentinel_return_{java,kotlin,javascript,typescript,python}.rs`: 76, 52, 62, 62, 50 lines including tests).
- `TestCodeProfile::for_language` (`src/test_code/mod.rs:156`): an exhaustive per-`Language` dispatch already used for test-file and assertion vocabulary; the Story 0.2 profile extends this pattern instead of inventing a new one.

### 2.5 Tooling that already exists and is reused, not rebuilt

`scripts/registry-diff-gate.sh` (`--repos`, `--extra-repos`, expected-diff file), `scripts/rust-backtest.sh <check> --repos`, `scripts/backtest-triage.py` (Wilson upper bound, `:395`), `scripts/inject-smells.py` (Go, Python, TypeScript), `docs/backtest-triage/` store (per-repo directories exist, for example `apache-cassandra`, `android-nowinandroid`, `microsoft-vscode`), and the corpus table in `docs/backtest-repos.md` (django, home-assistant, spring-framework, ktor, angular, prometheus added 2026-12-24). The default repo list of the gate scripts is the Rust corpus; Story 0.4 adds language presets.

---

## 3. Architecture (summary of the ADRs)

- **Tier 1 Spec-core** (ADR-001 point 1): `<name>_core.rs` plus one `const <Name>Spec` per language file, registered with a `sentinel_checker!`-style macro. Each extraction PR is a no-op for Go and Rust, proven by the registry diff gate; languages are added in later PRs.
- **Tier 2 Idiom core** (point 2): shared driver and finding builder; each language supplies a recognizer.
- **Tier 3 capability-gated model checks** (point 3): one `LanguageCapabilities` table; checks declare required capabilities; per-language extractor work is spike-gated.
- **Guard** (ADR-002): `language_parity.rs`, family by language, `Language::ALL` iteration, `EvidenceGate` rows that expire.
- **Names**: one per language in the family's existing prefix or suffix style (ADR-001 point 4). An `N` cell registers nothing; it is a guard row with a reason.
- **Backtest-first**: no new checker lands before its corpus run (`CLAUDE.md`).
- **Ship opt-in until evidence**: every new per-language check name is registered opt-in (or excluded by scope) and only its corpus task flips it to default under section 6.3. `CLAUDE.md` says a new per-file checker goes in `default_checks()` as part of landing it; this plan departs from that for new per-language names on the basis of the owner's promotion rule (section 6.3, 2026-12-24), ADR-006 and the opt-in machinery of T0.3f, so a worker never adds a new name to `default_checks()` in a spec PR. An all-negative scope such as `!**/*.py` works (`glob::matches_scope`) but must also list `.pyi`, `.jsx`, `.mjs` and `.cjs` explicitly where they apply.

---

## 4. Epics, stories, tasks

Conditionality is transitive: T3.5b-e, T3.6a-h and T3.7a-d run only for languages whose T3.2a (field data) or T3.3a/b (call edges) spike was GO, and T4.2 tasks only after their T4.1 gate passes; each is marked `*` for that reason.

Class weights: XS < 30k, S 30 to 80k, M 80 to 180k raw tokens per worker run; no L tasks. Each task is one worker agent in one focused context (3 to 5 files). A task that must touch a sixth file says so. Backtest and label tasks are read-heavy (output share 5 to 10%).

### Epic 0: Foundation (capabilities, profile, guard, gates)

#### Story 0.1 Capability table (pure refactor; output-identical)

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T0.1a | `src/language_caps.rs`: exhaustive `match Language` returning the nine capability flags of section 2.2, values copied from today's predicates | `language_caps.rs`, `main.rs` | S | - |
| T0.1b | Rewire the seven predicates and the `extract_params` dispatch to read the table; a pin test compares the table with a frozen copy of the old results for all nine languages | `symbol_extract.rs`, `import_graph.rs`, `api_compat/mod.rs`, `checkers/test_no_assertion.rs` | S | T0.1a |
| T0.1c | Registry diff gate, empty expected-diff `docs/non-rust-parity-expected-diff/E0-1.txt`, on one repo per language preset | gate files | S | T0.1b, T0.4a |

#### Story 0.2 Language profile for new cores

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T0.2a | `LanguageProfile` (test-path predicate, generated-header predicate, comment kinds, function kinds) built on the `TestCodeProfile::for_language` pattern; used by new cores only, no old detector touched | `language_profile.rs`, `scope.rs` | S | - |
| T0.2b | Audit the 12 test-file and 8 generated-file detectors listed in `docs/ast-helpers.md`; migrate the ones proven identical; record the rest with the input that differs (Q4) | up to 5 files | M | T0.2a |
| T0.2c | Registry diff gate for the T0.2b migrations (each migrated detector is a behavior change unless proven identical), expected-diff file | gate files | S | T0.2b, T0.4a |

#### Story 0.3 Generalized parity guard (ADR-002)

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T0.3a | `language_parity.rs`: `LangParity`, `FamilyRow`, both-direction tests, `Language::ALL` iteration, reason-quality test reused from `rust_parity` | `language_parity.rs`, `main.rs` | M | T0.1a |
| T0.3b | Seed the 44 rows of section 1.2 with registered names, plus the exemption list for language-agnostic and Rust-only names (ADR-002 point 3); `NotApplicable` reasons for the 19 `N` cells; `Planned` rows cite the umbrella issue until Task T5.4 splits them | `language_parity.rs` | M | T0.3a |
| T0.3c | `LANG_FIXTURES` harness: positive fixture per new `Supported` cell, reusing the `PerFile`/`TempRepo` harness enum in `rust_parity/fixtures.rs` | `language_parity/fixtures.rs` | M | T0.3a |
| T0.3d | `docs/language-parity.md` generated from the table plus a drift test (precedent: `doc_matrix_should_ContainEveryRow_When_ParityTablesRendered`) | `docs/language-parity.md`, tests | S | T0.3b |
| T0.3e | Extend the per-check coverage section of `kibitzer check list` (`--language` already filters; the coverage section is Rust-only) to non-Rust languages and group output by family | `check.rs`, `rust_parity/coverage.rs` neighbors | M | T0.3b |
| T0.3f | `check enable` and `check disable` for non-Rust opt-ins: replace `JAVA_OPT_IN` (`config.rs:1256`) with a registry-driven table; alias rows per Rust ADR-001 5a; remove the Go/Rust hard-coding in `check_enable.rs` (`RepoLangs{go,rust}`, `enable_god_class`, `GOD_CLASS_GO_ENTRY`, about `:353-401`) so `check enable god-class` cannot enable a ported check for every language unscoped | `config.rs`, `check_enable.rs` | M | T0.3b |
| T0.3g | Confirm every model-check cell (rows 24 to 43) with a one-file fixture per language through `kibitzer check architecture`; correct section 1.2 where the fixture disagrees with the source reading | fixtures, plan table | M | T0.1b |
| T0.3h | Change the `rust_parity` validators to exempt registered names whose `Checker::language()` is non-Rust and that a `LANGUAGE_PARITY` row covers; existing rows, the doc text, the golden file and `wording_pins.rs` stay unchanged and are re-checked | `rust_parity/tests.rs`, `language_parity.rs`, `rust_parity/wording_pins.rs`, `docs/rust-parity.md` | M | T0.3b |

#### Story 0.4 Gates and corpus presets

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T0.4a | `--lang` presets for `scripts/registry-diff-gate.sh` and `scripts/rust-backtest.sh` (go: kubernetes, prometheus; python: django, home-assistant; jvm: cassandra, spring-framework, ktor, nowinandroid; ts: vscode, angular, deno) plus self-tests | the two scripts, `corpus-config.json` | M | - |
| T0.4b | File-cap manifests per repo and a `df` guard in `scripts/clone-backtest-repos.sh` (VERIFIED `/home` 89% used, 220G free; docs record it at 96% when the six repos were added) | clone script, manifest | S | - |
| T0.4c | `scripts/inject-smells.py`: JavaScript, Java, Kotlin catalogs (today Go, Python, TypeScript per `docs/smell-injection.md`) and a mutation per Tier 1 rule | script + its test | M | - |
| T0.4e | Add a JavaScript corpus repo to `docs/backtest-repos.md` (none exists today: the JS columns would otherwise have no corpus; the owner picks the repo, candidate selection and pin recorded in the doc) | docs, clone script | S | T0.4b |
| T0.4d | Timing budget: baseline-vs-baseline noise on the five presets, per-check threshold = max(5%, 2x noise) (precedent: Rust Task 1.7a) | scripts, doc | S | T0.4a |

#### Story 0.5 Independent-labeler protocol

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T0.5a | Rubric templates written before judging, one per family, and the labeler prompt; additions to `docs/backtest-triage/README.md` | docs | S | - |
| T0.5b | Confirm `scripts/backtest-triage.py` handles `-<lang>` check names and per-language store directories; add tests where it does not | script + test | S | - |

### Epic 1: Tier 1 Spec-core extractions and languages

Pattern per story: **a** extract the core from Go (and fold the Rust copy in) with an empty registry diff; **b..** add languages as separate PRs; **last** backtest, independent label, guard rows, FP doc.

#### Story 1.1 `split-loop` (Go 608, Rust 535 non-test lines; 13 same-named helpers, 1 identical, the rest diverged; the calibration story for the extraction method)

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T1.1a | Extract `split_loop_core` and `SplitLoopSpec` from `checkers/split_loop.rs`; Go as the first spec; empty registry diff (run with `--repos` from the Go preset; the default corpus has no Go) | `split_loop.rs`, `split_loop_core.rs` | M | T0.3a, T0.4a |
| T1.1b | Fold `split_loop_rust.rs` into the core as the Rust spec, merge the 13 same-named helpers (one identical, two near-identical, ten diverged: reconcile each against both corpora's behavior, not a deletion); empty registry diff on ripgrep, servo, deno | `split_loop_rust.rs` | M | T1.1a |
| T1.1c | `split-loop-typescript`, `split-loop-javascript` specs (`for`/`for-of`/`while`, `let` accumulators, `+=`/`push`); registered opt-in until its corpus task flips it | 2 spec files | S | T1.1b |
| T1.1d | `split-loop-python` spec (`for`/`while`, augmented assignment, `append`); registered opt-in until its corpus task flips it | spec file | S | T1.1b |
| T1.1e | `split-loop-java`, `split-loop-kotlin` specs; registered opt-in until its corpus task flips it | 2 spec files | M | T1.1b |
| T1.1f | Corpus run (vscode, angular, django, home-assistant, cassandra, spring, ktor), independent label, rows, `docs/split-loop-<lang>-false-positives.md`; flips opt-in to default only if the promotion rule (section 6.3) passes | docs | M | T1.1c-e, T0.5a, T0.3b |

#### Story 1.2 `file-complexity`

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T1.2a | Extract `ComplexitySpec` from `checkers/complexity.rs` (400 lines; Go) and re-point `file-complexity-rust` (reads `rules.rs` `nesting_kinds`) at it; empty registry diff (run with `--repos` from the Go preset; the default corpus has no Go) | `complexity.rs`, `rules.rs` | M | T0.3a, T0.4a |
| T1.2b | `file-complexity-typescript`, `-javascript`, `-python` specs from each language's `LangRuleConfig` kinds; registered opt-in until its corpus task flips it | 3 spec files | S | T1.2a |
| T1.2c | `file-complexity-java`, `-kotlin` specs; registered opt-in until its corpus task flips it | 2 spec files | S | T1.2a |
| T1.2d | Corpus run, independent label, rows, FP doc (note issue #274 asks for per-function cyclomatic/cognitive complexity; align wording, do not widen scope); flips opt-in to default only if the promotion rule (section 6.3) passes | docs | M | T1.2b-c, T0.3b, T0.5a |

#### Story 1.3 `primitive-obsession`

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T1.3a | Extract `PrimitiveSpec` (struct/field/parameter kinds and primitive type names) from `primitive_obsession.rs` and `primitive_obsession_rust.rs`; empty-diff gate with `--repos` from the Go preset | both files + core | S | T0.3a, T0.4a |
| T1.3b | `primitive-obsession-typescript`, `-java`, `-kotlin` specs (JavaScript is `N`; Python waits on gate T4.1b); registered opt-in until its corpus task flips it | 3 spec files | M | T1.3a |
| T1.3c | Corpus run, independent label, rows, FP doc; flips opt-in to default only if the promotion rule (section 6.3) passes | docs | M | T1.3b, T0.3b, T0.5a |

#### Story 1.4 `bulk-fetch-linear-scan`

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T1.4a | Extract `BulkFetchSpec` (list-call name prefixes, find/position shapes, loop kinds) from `go_bulk_fetch_linear_scan.rs` and `bulk_fetch_linear_scan_rust.rs`; empty-diff gate with `--repos` from the Go preset | both + core | M | T0.3a, T0.4a |
| T1.4b | Specs for TypeScript, JavaScript, Python, Java, Kotlin; registered opt-in until its corpus task flips it | 5 spec files (2 PRs) | M | T1.4a |
| T1.4c | Corpus run, independent label, rows, FP doc; flips opt-in to default only if the promotion rule (section 6.3) passes | docs | M | T1.4b, T0.3b, T0.5a |

#### Story 1.5 `syntax-rules` conditional smells (`consolidate-conditional`, `remove-control-flag`)

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T1.5a | Turn `rules/conditional_smells.rs` `walk_go_conditional_smells` into a spec-driven walk; the `self.lang == Language::Go` gate (`rules.rs:1655`) stays until T1.5b; empty diff (run with `--repos` from the Go preset; the default corpus has no Go) | `conditional_smells.rs`, `rules.rs` | M | T0.3a, T0.4a |
| T1.5b | Specs for the five languages; lift the gate behind a per-language flag, default off | `rules.rs`, specs | M | T1.5a |
| T1.5c | Corpus run, independent label, per-rule default-or-off decision per language; flips opt-in to default only if the promotion rule (section 6.3) passes | docs | M | T1.5b, T0.3b, T0.5a |

#### Story 1.6 `test-no-assertion` for TypeScript, JavaScript, Java

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T1.6a | Add TypeScript, JavaScript to `SUPPORTED` using `test_code/ts.rs`; register `test-no-assertion-typescript`, `-javascript`; fixtures; registered opt-in until its corpus task flips it | `test_no_assertion.rs`, `config.rs` | S | T0.1b |
| T1.6b | Same for Java via `test_code/java.rs` (`@Test`, JUnit, AssertJ vocabulary); registered opt-in until its corpus task flips it | same | S | T0.1b |
| T1.6c | Corpus run per language, independent label under the owner's 2026-12-24 rule (not the old G1 gate), rows; flips opt-in to default only if the promotion rule (section 6.3) passes | docs | M | T1.6a-b, T0.3b, T0.5a |

#### Story 1.7 `api-compat` Java and Kotlin

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T1.7d | Decouple `api_compat::supports(lang)` from default registration: the test `default_checks_register_api_compat_for_every_supported_language_as_advisory` (`config.rs:2032`) forces a default entry for every supported language, so first allow a supported-but-opt-in state | `config.rs`, `api_compat/mod.rs`, `checkers/api_compat.rs` (the hard-coded six-entry spec array filtered by `supports()`, `:143-155`), `api_compat/tests.rs` (`every_language_decides_on_api_compat_coverage`, `:75-83`, fails if `supports(Java)` flips before the registry gains Java and Kotlin entries), `daemon.rs:291` (cache key) | M | T0.1b |
| T1.7a | Java public-symbol extraction (access modifiers); registered opt-in | `api_compat/` | M | T1.7d, T0.3f |
| T1.7b | Kotlin public-symbol extraction (default-public visibility); registered opt-in | `api_compat/` | M | T1.7d, T0.3f |
| T1.7c | Full evidence rule for Java and Kotlin: `scripts/api-compat-backtest.sh` on cassandra, spring, ktor, nowinandroid, every finding triaged, Wilson bound, independent labeler, rows; promotion to default only if it passes | docs | M | T1.7a-b, T0.3b, T0.5a |

### Epic 2: Tier 2 Idiom core (error-handling family)

#### Story 2.0 Shared driver

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T2.0a | Define `ErrorIdiom` (recognizer returning `Site`s), shared scan driver, exemption lists, finding builder; migrate Go `ignored-error` onto it; empty diff (run with `--repos` from the Go preset; the default corpus has no Go) | `error_idiom.rs`, `go_ignored_error.rs` | M | T0.3a, T0.4a |
| T2.0b | Migrate Java and Rust `ignored-error` onto the driver; empty diff | 2 files | M | T2.0a |
| T2.0c | Migrate `error-context` for Go, Java, Rust; empty diff | 3 files | M | T2.0a |
| T2.0d | Share only the finding builder with `java_lost_exception_cause.rs` and `lost_error_cause_rust.rs` (1,300 lines, mostly Rust-specific); empty diff | 2 files | S | T2.0a |

#### Story 2.1 `ignored-error`

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T2.1a | TypeScript and JavaScript recognizer (empty `catch`, `.catch(() => {})`, unhandled floating promise excluded); registered opt-in until its corpus task flips it | 2 files | S | T2.0b |
| T2.1b | Python recognizer (bare `except: pass`, `except Exception: pass`, `contextlib.suppress` allow-list); registered opt-in until its corpus task flips it | file | S | T2.0b |
| T2.1c | Kotlin recognizer (empty `catch`, `runCatching` result dropped); registered opt-in until its corpus task flips it | file | S | T2.0b |
| T2.1d | Corpus run per language, independent label, rows; the Java trio stayed opt-in at the 40% bar, so these stay opt-in unless the promotion rule (section 6.3) passes | docs | M | T2.1a-c, T0.3b, T0.5a |

#### Story 2.2 `error-context`

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T2.2a | TypeScript, JavaScript (`throw e` or `return Promise.reject(e)` without wrapping or `cause`); registered opt-in until its corpus task flips it | 2 files | S | T2.0c |
| T2.2b | Python (`raise` without `from`, `raise X(str(e))`); registered opt-in until its corpus task flips it | file | S | T2.0c |
| T2.2c | Kotlin (`throw e` in `catch` without cause); registered opt-in until its corpus task flips it | file | S | T2.0c |
| T2.2d | Corpus run, independent label, rows; flips opt-in to default only if the promotion rule (section 6.3) passes | docs | M | T2.2a-c, T0.3b, T0.5a |

#### Story 2.3 `lost-exception-cause`

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T2.3a | TypeScript, JavaScript recognizer; registered opt-in until its corpus task flips it | 2 files | S | T2.0d |
| T2.3b | Python recognizer; registered opt-in until its corpus task flips it | file | S | T2.0d |
| T2.3c | Kotlin recognizer; registered opt-in until its corpus task flips it | file | S | T2.0d |
| T2.3d | Corpus run, independent label, rows; flips opt-in to default only if the promotion rule (section 6.3) passes | docs | M | T2.3a-c, T0.3b, T0.5a |

### Epic 3: Tier 3 extractor data and model checks

#### Story 3.0 Arm selector

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T3.0a | `ModelArm` selector reading `LanguageCapabilities` (registry-visible: it must keep the `-rust` registrations and Rust-scoped entries of `config.rs:1146-1176`, and its empty-diff gate covers those names); replace the `Arm::Rust`/`is_rust_file` branches in `parameter_object.rs`, `single_call_site_delegation.rs`, `middle_man.rs`, `remove_setting_method.rs`, `unreferenced_symbols.rs` (files 5, at the bound) | those five | M | T0.1b |
| T3.0b | Registry diff gate, empty expected-diff on all five presets | gate files | S | T3.0a, T0.4a |

#### Story 3.1 `params` extraction and `parameter-object`

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T3.1a | `extract_params` arms for JavaScript and Python (positional, defaults, `*args`/`**kwargs`, destructuring placeholders per the Rust `<pattern#N>` precedent); ships with `parameter-object` excluded for those languages (default-on whole-repo check, `config.rs:1317`) | `symbol_extract.rs` | S | T0.1b |
| T3.1b | Arms for Java and Kotlin; same exclusion | `symbol_extract.rs` | S | T0.1b |
| T3.1c | `parameter-object` corpus run for the four languages, independent label, rows; lifts the exclusion per language that passes | docs | M | T3.1a-b, T0.3b, T3.0a, T0.5a |

#### Story 3.2 Field data (spike-gated, as Rust Story 7.3)

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T3.2a | Spike: hand-check 30 methods per language for the field-access recall (bar 80%) and precision (bar 90%) used in `docs/rust-parity.md` (Story 7.3 gate); report GO or NO-GO per language | spike report | M | T0.1b |
| T3.2b | (runs on T3.2a GO for TS/JS) TypeScript and JavaScript struct fields and `this.x` accesses (`rust_fields.rs` is the structural precedent); field data feeds the default-on whole-repo `pull-up-field` and `push-down-field` (`config.rs:1135,1138`, no language filter; they read `struct_field_types`, `struct_field_names`, `field_accesses`), so this task ships with both excluded for the new languages by an all-negative scope listing every extension (`.pyi`, `.jsx`, `.mjs`, `.cjs` where they apply); T3.6c lifts it. It may also change `remove-subclass` for TS/JS (default; its condition "no field read by any method" is vacuously true without field accesses; INFERRED from `docs/hierarchy-cleanup-checks.md`), so the registry diff is expected to list it | extractor | M* | T3.2a |
| T3.2c | (runs on T3.2a GO for Python) Python `self.x` accesses and class attributes; field data feeds the default-on whole-repo `pull-up-field` and `push-down-field` (`config.rs:1135,1138`, no language filter; they read `struct_field_types`, `struct_field_names`, `field_accesses`), so this task ships with both excluded for the new languages by an all-negative scope listing every extension (`.pyi`, `.jsx`, `.mjs`, `.cjs` where they apply); T3.6c lifts it. It may also change `remove-subclass` for TS/JS (default; its condition "no field read by any method" is vacuously true without field accesses; INFERRED from `docs/hierarchy-cleanup-checks.md`), so the registry diff is expected to list it | extractor | M* | T3.2a |
| T3.2d | (runs on T3.2a GO for Java/Kotlin) Java and Kotlin (`this.x`, implicit field reads, Kotlin properties); field data feeds the default-on whole-repo `pull-up-field` and `push-down-field` (`config.rs:1135,1138`, no language filter; they read `struct_field_types`, `struct_field_names`, `field_accesses`), so this task ships with both excluded for the new languages by an all-negative scope listing every extension (`.pyi`, `.jsx`, `.mjs`, `.cjs` where they apply); T3.6c lifts it. It may also change `remove-subclass` for TS/JS (default; its condition "no field read by any method" is vacuously true without field accesses; INFERRED from `docs/hierarchy-cleanup-checks.md`), so the registry diff is expected to list it | extractor | M* | T3.2a |
| T3.2e | `ArchModel` schema addition, cache-schema stamp discards a stale model (tested), `arch_export` output; ships with the same exclusion | `arch_model.rs`, `cache.rs`, `arch_export.rs` | S* | T3.2b |

#### Story 3.3 Call edges (spike-gated, as Rust ADR-004)

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T3.3a | Spike Python: 50 manual call samples, GO at 70% correct resolution, unresolved reported as unresolved | spike report | M | T0.1b |
| T3.3b | Spike Java and Kotlin, same bar | spike report | M | T0.1b |
| T3.3c | Python call edges into `call_graph_supports`; ships with the call-edge consumers (rows 31, 32, 39, 43) excluded for Python | `symbol_extract.rs` | M* | T3.3a GO |
| T3.3d | Java call edges; same exclusion | same | M* | T3.3b GO |
| T3.3e | Kotlin call edges; same exclusion | same | M* | T3.3b GO |
| T3.3f | NO-GO alternative: `Planned(#issue)` rows with the report as reason | `language_parity.rs` | S* | T3.3a or b NO-GO |

#### Story 3.4 Python type relations

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T3.4a | Class-base extraction for `type_relation_supports` (`class A(B, C)`; `Protocol` and `ABC` as interfaces); ships with the hierarchy checks (`hierarchy_checks()`, `config.rs:1132-1141`, default-on) excluded for Python | `symbol_extract.rs` | M | T0.1b |
| T3.4b | Audit every `type_edges` consumer with and without Python edges (precedent: the type_edges consumer audit test in `docs/rust-parity.md`) | tests | S | T3.4a |

#### Story 3.5 Local-type resolution adapter

`god_class.rs` (`collect_typed_locals`, `find_method_node`, `resolve_qualified_type`) is the Go-only walker that `feature_envy.rs` and `isp_fat_interface.rs` import. It needs a per-language adapter before a second language can use it.

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T3.5a | Extract the Go walker behind a `LocalTypes` adapter; Go output unchanged; empty diff (run with `--repos` from the Go preset; the default corpus has no Go) | `god_class.rs`, `feature_envy.rs`, `isp_fat_interface.rs` | M | T3.0a, T0.4a |
| T3.5b | TypeScript and JavaScript adapter | adapter | M* | T3.5a, T3.2b |
| T3.5c | Python adapter | adapter | M* | T3.5a, T3.2c |
| T3.5d | Java adapter | adapter | M* | T3.5a, T3.2d |
| T3.5e | Kotlin adapter | adapter | M* | T3.5a, T3.2d |

#### Story 3.6 Model-check ports

Each port removes the `go`/`rs` filter in favor of the capability gate and adds the language arm. Every `G` cell of section 1.2 rows 24 to 43 is covered here.

| ID | Task | Rows | Class | After |
|---|---|---|---|---|
| T3.6a | `feature-envy` for TS/JS/Py/Java/Kt | 27 | M* | T3.5b-e |
| T3.6b | `god-class` | 28 | M* | T3.5b-e |
| T3.6c | `extract-superclass`, `pull-up-field`, `push-down-field` (field data); the three are default whole-repo entries (`config.rs:1135,1138,1141`, `extract_superclass.rs:122,139` filter on `go`/`rs`), so each ships with the new languages excluded by scope and the evidence task lifts it; for `pull-up-field` and `push-down-field` this task lifts the exclusion installed by T3.2b-d | 35, 38, 40 | M* | T3.2b-d, T3.0a |
| T3.6d | `isp-fat-interface` (TS, Java, Kotlin; JavaScript `N`, Python `E`) | 30 | M* | T3.5b, d, e, T3.3d-e |
| T3.6e | `remove-setting-method`, `go-encapsulate-variable`; `go-encapsulate-variable` is a default whole-repo check (`config.rs:1238`, `encapsulate_variable.rs:110`), so it ships with the new languages excluded and the evidence task lifts it | 33, 34 | M* | T3.2b-d, T3.0a |
| T3.6f | `remove-middle-man`, `single-call-site-delegation`, `unreferenced-private-symbol` for Python, Java, Kotlin | 31, 32, 43 | M* | T3.3c-e, T3.0a |
| T3.6g | Java and Kotlin hierarchy checks (`is_constant_return`, the `.java`/`.kt` skips in `collapse-hierarchy`, `push-down-method`); evidence, then lifts the exclusion | 39, 41, 42 | M* | T3.3d-e, T3.0a |
| T3.6h | Python hierarchy checks (`pull-up-method`, `pull-up-constructor-body`, `remove-subclass`, `collapse-hierarchy`, `push-down-method`); evidence, then lifts the Python exclusion | 36, 37, 39, 41, 42 | M* | T3.4a, T3.3c, T3.0a |
| T3.6i | Package-size for TS/JS/Py/Java/Kt over the import-graph package key, as new opt-in names `package-size-<lang>` (the `package-size-rust` precedent), because `go-package-size` is a default whole-repo check pinned to `.go` (`config.rs:1310`, `architecture_checks.rs:349`, test `package_size_ignores_non_go_files`) and extending it would report on five languages at merge | 24 | M | T0.1b |
| T3.6j | Package-size corpus run, independent label, rows (row 24) | 24 | M | T3.6i, T0.3b, T0.5a |

#### Story 3.7 Backtest and label (one per language group)

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T3.7a | Go-arm model checks on non-Go corpora: registry diff gate, expected-diff file, triage store; lifts only the gates that earlier tasks installed (ADR-001 point 5), for the rows it covers | docs | M* | T3.6a-b, T0.3b, T0.5a |
| T3.7b | JVM group (cassandra, spring, ktor, nowinandroid) | docs | M* | T3.6a-h, T3.6i, T3.1c, T0.5a |
| T3.7c | Python group (django, home-assistant) | docs | M* | T3.6a-h, T3.6i, T3.1c, T0.5a |
| T3.7d | TS/JS group (vscode, angular, deno) | docs | M* | T3.6a-h, T3.6i, T3.1c, T0.5a |

### Epic 4: Evidence-gated analogues (`E` cells)

#### Story 4.1 Gates

Each gate counts occurrences in the corpus and in transcripts (`docs/check-ideas.md` bar: a confirmed occurrence) and ends with build, or `N` with the counts, or an owner question.

| ID | Task | Rows | Class | After |
|---|---|---|---|---|
| T4.1a | `swallowed-interrupt` for Kotlin (`CancellationException` swallowed in `catch`) | 14 | S | - |
| T4.1b | `primitive-obsession` for Python (annotated parameters) | 16 | S | T1.3a |
| T4.1c | parametrized-test candidate (pytest `parametrize`, JUnit `@ParameterizedTest`, `test.each`) | 18 | S | - |
| T4.1d | type-switch density and clustering (`instanceof` chains, `isinstance`, Kotlin `when (x) { is ... }`) | 20 | S | - |
| T4.1e | `introduce-special-case` (repeated null checks) | 21 | S | - |
| T4.1f | `encapsulate-collection` (Java and Kotlin getters returning a mutable collection) | 22 | S | - |
| T4.1g | `lcom` per language (the Rust version was `N`: 2 of 26 prototype findings useful) | 29 | S | T3.2a |
| T4.1h | `isp-fat-interface` for Python (`Protocol`) | 30 | S | T3.5c |

#### Story 4.2 Conditional builds

Each build is a Tier 1 or Tier 3 core extraction plus languages, sized as a unit; cost is counted only in the "all gates pass" scenario (section 8).

| ID | Task | Rows | Class | After |
|---|---|---|---|---|
| T4.2a | Parametrized-test candidate core and specs | 18 | M* | T4.1c |
| T4.2b | Parametrized-test candidate backtest and label | 18 | M* | T4.2a |
| T4.2c | Type-switch core and specs | 20 | M* | T4.1d |
| T4.2d | Type-switch backtest and label | 20 | M* | T4.2c |
| T4.2e | Special-case core and specs | 21 | M* | T4.1e |
| T4.2f | Special-case backtest and label | 21 | M* | T4.2e |
| T4.2g | Encapsulate-collection specs | 22 | M* | T4.1f |
| T4.2h | Encapsulate-collection backtest and label | 22 | M* | T4.2g |
| T4.2i | `lcom` arms and backtest | 29 | M* | T4.1g |
| T4.2j | Swallowed-interrupt Kotlin, `primitive-obsession` Python, `isp` Python builds | 14, 16, 30 | M* | T4.1a, b, h |

### Epic 5: Close-out

| ID | Task | Files | Class | After |
|---|---|---|---|---|
| T5.1 | `docs/language-parity.md` complete; `CLAUDE.md` "Default check catalog" gets the per-language entries; a new roadmap theme T6 (`docs/roadmap.md` has T1 to T5 today) | docs | S | all |
| T5.2 | Per-check `docs/<check>-<lang>-false-positives.md` pages and the default/opt-in decision per cell under the promotion rule | docs | M | all |
| T5.3 | Measure S4 (adapter size per language) and S2 (open cells) and record in the plan | docs | S | all |
| T5.4 | Remove the temporary `Planned`-to-umbrella rows; split into per-epic issues | `language_parity.rs` | XS | all |
| T5.5 | Final whole-registry diff and a draft release note (no tag; the owner cuts releases) | docs | S | all |
| T5.6 | Close the umbrella issue with the recount | issue | XS | all |

---

## 5. Dependency diagram and waves

```mermaid
flowchart TD
  subgraph W0[Wave 0 foundation]
    T01[0.1 capabilities]
    T02[0.2 profile]
    T04[0.4 gates and presets]
    T05[0.5 labeler protocol]
  end
  T01 --> T03[0.3 parity guard]
  subgraph W1[Wave 1 no-op extractions]
    E11[1.1 split-loop core]
    E12[1.2 complexity core]
    E13[1.3 primitive core]
    E14[1.4 bulk-fetch core]
    E15[1.5 conditional smells core]
    E20[2.0 idiom core]
    T30[3.0 arm selector]
    E16[1.6 test-no-assertion TS/JS/Java]
    E17[1.7 api-compat Java/Kotlin]
    S32[3.2a field spike]
    S33[3.3a/b call spike]
    G41[4.1a, c-f evidence gates]
  end
  T03 --> W1
  T04 --> W1
  W1 --> W2
  subgraph W2[Wave 2 languages on cores]
    L1[1.1-1.5 language specs]
    L2[2.1-2.3 recognizers]
    P31[3.1 params]
    P34[3.4 Python type relations]
    P32[3.2b-e field data - on GO]
    P33[3.3c-f call edges - on GO]
    G41b[4.1b Python primitive gate]
  end
  W2 --> W3
  subgraph W3[Wave 3 model checks]
    A35[3.5 local-type adapters]
    P36[3.6 ports]
    B37[3.7 model backtests]
    G41gh[4.1g, 4.1h gates]
  end
  G41 --> W4
  G41b --> W4
  G41gh --> W4
  W3 --> W4[Wave 4 gated builds 4.2]
  W4 --> E5[Epic 5 close-out]
  W3 --> E5
```

| Wave | What runs concurrently | Serializes on |
|---|---|---|
| 0 | T0.1a-c, T0.2a, T0.4a-d, T0.5a-b (three agents) | T0.3 waits on T0.1a only |
| 1 | The six no-op extractions (T1.1a, T1.2a, T1.3a, T1.4a, T1.5a, T2.0a), T3.0a, T1.6a-b, T1.7d, spikes T3.2a, T3.3a-b, gates T4.1a, c, d, e, f (T4.1b waits on T1.3a, T4.1g on T3.2a, T4.1h on T3.5c, so they run in Waves 2 and 3) | One PR per extraction; shared files `config.rs`, `checkers/mod.rs`, `rules.rs` serialize the merges, so each story adds its own `<family>_checks()` function in `config.rs` (the existing convention) and merges rebase in order |
| 2 | T1.7a-b (after T0.3f), language specs of Epics 1 and 2 (about 30 small PRs), T3.1, T3.4, extractor work whose spike said GO | The Wilson/label step of each family |
| 3 | Local-type adapters, ports, model backtests | T3.5 before T3.6a, b, d; T3.2/T3.3 GO before their ports |
| 4 | Gated builds that passed their gate | Gate results |

Critical path in agent waves: T0.1a, T0.3a, T1.1a, T1.1b, T1.1c-e, T1.1f (the longest Tier 1 chain, six dependent runs); for Tier 3, T0.1a, T0.1b, T3.2a, T3.2b, T3.5b, T3.6a, T3.7b (seven dependent runs, and T4.2j has depth seven too: T0.1a, T0.1b, T3.0a, T3.5a, T3.5c, T4.1h, T4.2j; T3.5a depends on T3.0a, not on T3.2, so the chain through T3.0a is equally long: T0.1a, T0.1b, T3.0a, T3.5a, T3.5b, T3.6a, T3.7b). The calendar is set by the blockers in section 9, not by these chains.

---

## 6. Backtest and guard strategy

### 6.1 Guard (ADR-002)

1. T0.3 lands before any extraction story so every following PR can flip rows from `G` to `Supported` and the guard fails when a cell is left unclassified.
2. A row moves `G` to `Supported{via}` in the same PR that adds the checker (proof: registry plus a `LANG_FIXTURES` positive fixture), `E` to `NotApplicable` or `Supported` when its gate task closes, and `Planned` only with a real issue number.
3. `rust_parity.rs` keeps its tables and anchors, but it is **coupled to every new name**: `validate_default_rows` and `validate_non_default_rows` (`src/rust_parity/tests.rs:71-118`, VERIFIED) fail when a default check or any registered non-default check has no Rust row, and `docs/rust-parity.md` is drift-tested against the tables. So each new `<base>-<lang>` name needs a `Not applicable for Rust` row and a regenerated doc, at least 40 rows over the project if done by hand (each of the 40 Tier 1 and Tier 2 `G` cells adds a name; a TypeScript cell adds a TSX name too). T0.3h removes that cost with the validator exemption; until it lands, the worker adds the row in the same PR.
4. `cargo test rust_parity` and `cargo test language_parity` both run in every PR.

### 6.2 Backtests (CLAUDE.md "Backtest every functional change")

| Change type | Required evidence | Tooling |
|---|---|---|
| Pure extraction (Go/Rust unchanged) | Empty registry diff against a baseline worktree on the preset corpus, expected-diff file committed empty | `scripts/registry-diff-gate.sh <expected-diff> --repos <preset>` |
| New language on an existing core | Per-check corpus run on the preset, triage store entries, a seeded sample judged by an independent labeler, Wilson 95% bound | `scripts/rust-backtest.sh <check> --repos`, `scripts/backtest-triage.py`, rubric from T0.5a |
| New check recall | Smell-injection recall per language | `scripts/inject-smells.py` (T0.4c extends the language list) |
| Transcript replay | `kibitzer check backtest <name>` against `~/.claude/projects/*/*.jsonl` | existing |
| Extractor data change (Tier 3) | Whole-registry diff gate plus a stale-cache test (an old-schema cached model is discarded) | gate script, unit test |
| Timing | Per-checker timing, threshold max(5%, 2x noise) | T0.4d |

JavaScript has no corpus repo today; JS evidence comes from the repo added by T0.4e, and until it exists JS cells are judged on the TypeScript corpus only where the shared grammar family justifies it, stated per row.

Corpus presets (all in `docs/backtest-repos.md`): Go kubernetes, prometheus; Python django, home-assistant; Java cassandra, spring-framework; Kotlin ktor, nowinandroid; TypeScript vscode, angular, deno. Disk: `/home` has 220G free (VERIFIED `df -h /home`), and `docs/backtest-repos.md` records the six repos as about 0.8 GB; the repos are clones outside this repo.

### 6.3 Promotion rule (owner, 2026-12-24)

A check goes default-on only if hand-built examples behave, every corpus finding is triaged, the Wilson 95% upper bound is at most 40%, and a fresh independent labeler confirms. The error-idiom and dynamic-language checks are expected to start `O` (the Java trio and `sentinel-return-typescript`/`-python` did). A promotion flips the guard row from `OptIn` to `ScopeGlob`.

Rust ADR-006 as written also requires a pooled n of at least 30 from at least 2 repos that produced findings. The repo's false-positive docs record the owner's 2026-12-24 waiver of the 30-finding bar (`docs/god-class-false-positives.md:22`, `docs/bulk-fetch-linear-scan-rust-false-positives.md:15`); they do not say whether the two-repo requirement still applies, so it is open question Q9 and the corpus tasks report findings per repo in the meantime.

---

## 7. Review-gate loop expected per PR

Applies to every task that changes product code. One PR per story step, no PR over about 1.5k changed lines (precedent: Rust pre-mortem item 1).

1. **Worktree.** Worker agent in its own git worktree off `origin/master`; cargo with `CARGO_TARGET_DIR`, `XDG_CACHE_HOME`, `KIBITZER_DUPLICATE_INDEX_DIR` under `~/.cache/kibitzer-wave/<task>/`; stage explicit files only.
2. **Red first.** Fixtures (positive, negative, edge) before code.
3. **Local gates in CI order**: `cargo fmt --check`, `cargo clippy`, `cargo build` (a test that shells out to `target/debug/kibitzer` needs the explicit build, `repo_conventions` memory), `cargo test`, then `cargo test rust_parity` and `cargo test language_parity`. New per-language names are registered opt-in (section 3) and a spec PR never edits `default_checks()` to add them; the corpus task does, only on a pass. Definition of done for any task that adds a default-on name or promotes `O` to `D`: the test `anchor_conformance_should_HaveFixtureOrExemption_When_DefaultCheckerAdded` (`src/inline_ignores/anchor_tests.rs:520`) passes, which needs an `ANCHOR_FIXTURES`, `ANCHOR_EXEMPT` or `ANCHOR_PENDING` entry, and `TRAILING_EXEMPT` (`anchor_tests.rs:245`, beside `ANCHOR_EXEMPT` and `ANCHOR_PENDING`) and the `RULES` table (`src/inline_ignores/rules.rs:85`) are updated where they apply.
4. **Evidence gate.** The row of section 6.2 for the change type; numbers and commands recorded in the PR or the check's `docs/` page. An unexplained changed result is a blocker.
5. **Independent labeler** for any new default-on candidate: a different agent, given findings plus code and a rubric written first, never the author's rationale.
6. **Draft PR**, then Gate 2: the full `code:review` skill (five reviewers plus the skeptic pass), not a single subagent read (`pr_ship_ordering` memory). Then `github:pr-ship` for CI and review comments. The PR stays draft until both are done.
7. **Repair rounds capped at three.** What remains after round three is reported as owner decisions or polish, not looped.
8. **Never merged by the worker.** The owner (or the coordinator on the owner's instruction) marks ready and merges; releases follow `CLAUDE.md` "Cutting a release".

---

## 8. Risks and pre-mortem

| # | Failure | First symptom | Prevention | Severity |
|---|---|---|---|---|
| 1 | The universal-spec trap: one table grows until it is a second language (`LangRuleConfig` is already 30 fields over 123 lines in a 6,189-line file) | A `Spec` field used by one language only | ADR-001 rule of three; spec split by sub-rule past 15 fields; Tier 2 and 3 do not use tables | P1 |
| 2 | An extraction changes Go or Rust output silently, with no corpus coverage of the affected idiom | A finding vanishes on a repo outside the preset | No-op PR separate from language PRs; empty expected-diff; extra repos (`--extra-repos`) for shared engines | P1 |
| 3 | False-positive floods in Python and JavaScript (no static types; `except` and `catch` idioms are context-dependent) | `report_false_positive` entries, `disabled` entries for new names | Start dynamic-language and error-idiom checks `O`; promotion only on the 40% Wilson bound and an independent labeler | P1 |
| 4 | Registry sprawl: at least 40 new registered names (Tier 3 ports reuse existing names) make `check list` unreadable | `check list` output grows past one screen per language | T0.3e groups output by family; `--language` filter; `check enable <family> --lang` (T0.3f) | P2 |
| 5 | Extractor cost at scale (home-assistant has 21,318 `.py` files per `docs/backtest-repos.md`) | `kibitzer run` time multiplies after T3.2 | T0.4d noise calibration; per-checker timing; field data computed once per file during extraction | P2 |
| 6 | Spikes come back NO-GO and the Tier 3 ports for that language cannot start | T3.2a or T3.3a below bar | NO-GO is a valid outcome: `Planned` row with the report, guard still green (T3.3f); spikes run in Wave 1, before ports are scheduled | P2 |
| 7 | Merge conflicts in `config.rs`, `checker.rs`, `rules.rs` across about 60 PRs | rebase conflicts in the registration lists | One `<family>_checks()` function per story in `config.rs` (existing convention, `config.rs:975-981` comment); merge in dependency order | P2 |
| 8 | The guard turns into busywork or is gamed (`Planned` pointing at one umbrella forever) | Rows citing the umbrella at close-out | T5.4 removes umbrella references; `EvidenceGate` rows expire (ADR-002 point 8); strict `#NNN` check | P3 |
| 9 | The Datalog proposal (PR #289) lands and makes spec tables obsolete mid-project | Owner picks runtime-loaded rules | Specs are plain `const` data (ADR-001 point 5); decision Q1/Q8 asked up front, before Wave 3 | P3 |
| 10 | Disk exhaustion from corpus clones and per-worker `target/` dirs | Build or clone fails | T0.4b `df` guard and file caps; one shared baseline build per base SHA (the gate scripts cache by SHA); `target/` under `~/.cache/kibitzer-wave/` only | P3 |
| 11 | Every new registered name fails `cargo test rust_parity` until it has a Rust row and the Rust doc is regenerated, so each language PR is blocked on a Rust-side edit | CI red on a PR that touches no Rust behavior | T0.3h exempts them; until then the row is part of the PR's definition of done (section 6.1 item 3) | P2 |
| 12 | Evidence gates (Epic 4) are skipped to "get to parity" | Rows flipped to `D` with no occurrence count | Gate task is a prerequisite in the table; `EvidenceGate` rows expire | P3 |

### 8.1 Pre-mortem narrative

At close-out the project is considered a failure. The likely story: Tier 3 was started before the spikes finished, and field-access recall for TypeScript and Python came back below the bar, so the four ports built on it were written and shelved (risk 6, mitigated by Wave 1 ordering). Or the Python and JavaScript error checks were promoted to default on author-labeled numbers and users disabled them (risk 3, mitigated by the independent-labeler rule). Or a Tier 1 extraction subtly changed `split-loop-go` output and nobody saw it because the preset lacked a Go repo with the affected loop shape (risk 2, mitigated by the empty-diff PR and `--extra-repos`).

---

## 9. Effort estimate

**Basis.** Every figure is derived from the task tables in section 4 by a script that reads each `| T... |` row. Class weights are the midpoints of the `ESTIMATION.md` bands (XS 25k, S 55k, M 130k raw tokens per worker run; no L tasks), INFERRED. Assumed output share 12% for implementation runs, so CU = raw x 1.48 (CU = in + 5 x out). Verification multiplier x1.75 per story (`ESTIMATION.md` range 1.5 to 2). Backtest and label tasks are mostly input and tool output (output share nearer 5 to 10%), so the table is an upper bound for them. Per-PR CI and review rounds are inside the multiplier. Bands and weights INFERRED; recalibrate after the first implementer run.

**Conditional tasks** (class marked `*` in section 4) run only if their spike or evidence gate passes: Stories 3.2 and 3.3 are spike-gated, Stories 3.5 to 3.7 depend on them, Story 4.2 on its gates. T3.3f (55k) is the NO-GO alternative of Story 3.3. The columns count conditional tasks in "Raw k (cond.)" and in CU as if every gate passes; the scenarios follow the table.

| Story | Name | Tasks | Classes | Raw k (certain) | Raw k (cond.) | CU k (all) | Verified CU k (all) | Wall-clock blocker |
|---|---|---|---|---|---|---|---|---|
| 0.1 | Capability table | 3 (0 cond.) | 3 S | 165 | 0 | 244 | 427 |  |
| 0.2 | Language profile | 3 (0 cond.) | 2 S, 1 M | 240 | 0 | 355 | 622 | Q4 (owner) |
| 0.3 | Generalized parity guard | 8 (0 cond.) | 1 S, 7 M | 965 | 0 | 1,428 | 2,499 |  |
| 0.4 | Gates and corpus presets | 5 (0 cond.) | 3 S, 2 M | 425 | 0 | 629 | 1,101 | corpus clones, disk |
| 0.5 | Independent-labeler protocol | 2 (0 cond.) | 2 S | 110 | 0 | 163 | 285 |  |
| 1.1 | split-loop | 6 (0 cond.) | 2 S, 4 M | 630 | 0 | 932 | 1,632 | independent label |
| 1.2 | file-complexity | 4 (0 cond.) | 2 S, 2 M | 370 | 0 | 548 | 958 | independent label |
| 1.3 | primitive-obsession | 3 (0 cond.) | 1 S, 2 M | 315 | 0 | 466 | 816 | independent label |
| 1.4 | bulk-fetch-linear-scan | 3 (0 cond.) | 3 M | 390 | 0 | 577 | 1,010 | independent label |
| 1.5 | syntax-rules conditional smells | 3 (0 cond.) | 3 M | 390 | 0 | 577 | 1,010 | independent label |
| 1.6 | test-no-assertion TS/JS/Java | 3 (0 cond.) | 2 S, 1 M | 240 | 0 | 355 | 622 | independent label |
| 1.7 | api-compat Java/Kotlin | 4 (0 cond.) | 4 M | 520 | 0 | 770 | 1,347 | corpus run |
| 2.0 | Idiom core and migrations | 4 (0 cond.) | 1 S, 3 M | 445 | 0 | 659 | 1,153 |  |
| 2.1 | ignored-error | 4 (0 cond.) | 3 S, 1 M | 295 | 0 | 437 | 764 | independent label |
| 2.2 | error-context | 4 (0 cond.) | 3 S, 1 M | 295 | 0 | 437 | 764 | independent label |
| 2.3 | lost-exception-cause | 4 (0 cond.) | 3 S, 1 M | 295 | 0 | 437 | 764 | independent label |
| 3.0 | Arm selector | 2 (0 cond.) | 1 S, 1 M | 185 | 0 | 274 | 479 |  |
| 3.1 | params and parameter-object | 3 (0 cond.) | 2 S, 1 M | 240 | 0 | 355 | 622 | independent label |
| 3.2 | Field data (spike-gated) | 5 (4 cond.) | 1 S, 4 M | 130 | 445 | 851 | 1,489 | spike result |
| 3.3 | Call edges (spike-gated) | 6 (4 cond.) | 1 S, 5 M | 260 | 445 | 1,043 | 1,826 | spike result |
| 3.4 | Python type relations | 2 (0 cond.) | 1 S, 1 M | 185 | 0 | 274 | 479 |  |
| 3.5 | Local-type adapters | 5 (4 cond.) | 5 M | 130 | 520 | 962 | 1,684 |  |
| 3.6 | Model-check ports | 10 (8 cond.) | 10 M | 260 | 1040 | 1,924 | 3,367 |  |
| 3.7 | Model backtests | 4 (4 cond.) | 4 M | 0 | 520 | 770 | 1,347 | independent label |
| 4.1 | Evidence gates | 8 (0 cond.) | 8 S | 440 | 0 | 651 | 1,140 | occurrence counts |
| 4.2 | Conditional builds | 10 (10 cond.) | 10 M | 0 | 1300 | 1,924 | 3,367 |  |
| 5 | Close-out | 6 (0 cond.) | 2 XS, 3 S, 1 M | 345 | 0 | 511 | 894 |  |

Total: 124 task rows. Certain raw 8,265k, conditional raw 4,270k (the conditional figure includes T3.3f, 55k, the NO-GO alternative).

| Scenario | Raw k | CU k (x1.48) | Verified CU k (x1.75) | Size band (`ESTIMATION.md`, CU incl. verification) |
|---|---|---|---|---|
| Certain tasks only (every spike NO-GO, no gate passes; T3.3f runs) | 8,320 | 12,314 | 21,549 | XL (>15M) |
| Every spike GO and every gate passes (T3.3f does not run) | 12,480 | 18,470 | 32,323 | XL (>15M) |

Both scenarios land in the XL band, which is larger than a single feature request implies; the plan proceeds on the full scope (`ESTIMATION.md` "Scope default"). Per-epic raw k, certain / conditional: E0 1,905 / 0; E1 2,855 / 0; E2 1,330 / 0; E3 1,390 / 2,970; E4 440 / 1,300; E5 345 / 0.

**Overrun checkpoint**: if spend on completed stories runs more than 25% over the CU column, pause and report the delta and its cause; informational, not a cut line. The first checkpoint is after Story 1.1, the first full extraction-plus-languages story, where the S4 adapter-size target is also recalibrated.

### Wall-clock blockers (only place calendar time appears)

| Blocker | Owner | Affects |
|---|---|---|
| Approval of this plan and answers to Q1 to Q9 | Owner | Everything; Q1 and Q8 before Wave 3, Q4 before T0.2b |
| Corpus clones and disk headroom for the language presets | Owner (machine) | T0.4a-b onward |
| CI queue and review latency per PR | CI, reviewers | Every PR |
| Independent labeler runs | Agent, scheduled after the corpus run | Every default-on candidate |
| Releases and the Homebrew tap after merges | Owner (`CLAUDE.md` "Cutting a release") | The point at which a user sees a new check |

Duration is the critical path of waves plus the longest blocker chain; blockers, not code, set the calendar.

### Open questions for the owner

See `../requirements.md` section 7 (Q1 to Q9). Two bear directly on cost: Q4 (detector consolidation, T0.2b) and Q1/Q8 (rule-language sequencing).

---

## 10. Recount commands

All run on the worktree of `a7c8705` (base at time of writing); outputs were checked by hand against the tables above.

| What | Command | Result |
|---|---|---|
| `Language` variants | `sed -n 70,80p src/checker.rs` | 9 (Go, TypeScript, Tsx, JavaScript, Python, Java, Kotlin, Rust, Bash) |
| Registered per-file checker lines by language | `kibitzer check list` with the `(language: X ... state: Y)` field parsed by a script | 83 lines: any 26, Go 15, Rust 13, Java 7, Python 5, TypeScript 4, JavaScript 4, Kotlin 4, Tsx 3, Bash 2 (state on: 19, 13, 6, 4, 3, 3, 4, 3, 3, 2) |
| Gap-table cell counts | a script over the section 1.2 table rows, six columns | D 74, O 36, G 107, E 28, N 19; 264 cells; 44 rows |
| Rows with at least one `G` / `E` | same script | 28 / 8 |
| `docs/rust-parity.md` table rows | rows starting `| \`` in the three sections | Default checks 66, Non-default checks 36, Features 27 |
| Go/Rust duplicate-helper counts | `fn` names before the first test-module attribute, set intersection per pair | `split_loop`: 18 same-named, 13 beyond the five trait methods (similarity per function by `difflib`: 1 identical, 2 at 0.92 to 0.94, 10 at 0.04 to 0.74); every other pair 0 beyond trait methods (`requirements.md` table) |
| `LangRuleConfig` size | lines 264-386 of `src/checkers/rules.rs`, field lines counted | 123 lines, 30 fields |
| Task rows | grep for task-table rows whose first cell starts with T and a digit; conditional rows are those whose class ends in an asterisk | 124 rows, 34 conditional (32 M, 2 S), 90 certain |
| Disk | `df -h /home` | 1.9T size, 220G available, 89% used |
