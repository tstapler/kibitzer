# Implementation Plan: rust-check-parity

**Feature**: Bring Rust to check parity with the other supported languages: port every applicable Go/Java-only default check to Rust, record every non-ported check as N/A (with reason) or Planned, and enforce it with a parity-guard test.
**Date**: 2026-11-14
**Status**: Revised after Phase 3 review, pre-mortem/consistency repair and triad iterations 1 and 2 (architecture-review B1-B3, adversarial-review B1-B3, pre-mortem P1 #1-#2, consistency B1-B2, triad UX blockers U1-U2 resolved; triad round 2 blockers E-B1 `component-deps` name and U-B1 note policy resolved; see "Phase 3 repair log", "Repair round 2", "Repair round 3", "Repair round 4 (triad iteration 1)", "Repair round 5 (triad iteration 2)", "Repair round 6 (triad iteration 3)" and "Repair round 7 (final, owner-approved)" at end; round 6 resolved triad round 3 UX blockers B1-B4, UX gaps G1-G13 and the engineering/product minors; round 7 resolved triad round 4 UX blockers B1-B5 and the UX, engineering and product gaps). Items under Unresolved Questions are each marked `resolve in task` with the task that closes them.
**ADRs**: ADR-001 (spec extraction, not file copies), ADR-002 (parity guard), ADR-003 (Rust type relations), ADR-004 (call-graph spike gate), ADR-005 (production-code context), ADR-006 (default vs opt-in policy)

**Counts (recounted by command after repair round 7, see the end of "Repair round 7"; round 7 added Task 1.8g, glossary terms `alias row` and `W2 gate`, validation rows and two PR rows (E1-d split, E7-f))**: 8 epics, 38 stories, 132 task headings (13 XS / 80 S / 39 M; round 7 added 1.8g, round 5 added 16: 1.4e, 1.5h, 1.7b, 1.8e, 1.8f, 1.9e, 1.9f, 1.9g, 3.2e, 3.2f, 4.4e, 4.4f, 5.1e, 7.1d, 7.1e, 7.3c; round 4 added Stories 1.8, 1.9 and tasks 1.8a-d, 1.9a-d, 7.4e, 7.4f, 7.6d, 7.7d, 8.3b); 6 ADRs referenced (ADR-001/002/003/004/006 amended; ADR-005 unchanged); 39 glossary terms (new in round 7: `alias row`, `W2 gate`; new in round 5: `summary note`; round 4: `coverage signal`, `status legend`, `owner review batch`).

Inputs: `requirements.md`, `research/{stack,features,architecture,pitfalls,build-vs-buy}.md`. Cost classes follow `~/.claude/skills/sdd/skills/ESTIMATION.md` (XS < 30k, S 30-80k, M 80-180k raw tokens per worker run; no L tasks). **Per-task Files bound**: 39 task headings carry no `Files:` line of their own (mostly XS/S doc, backtest and FP-record tasks); each of them inherits its story's `**Files**` list, and that inherited list (3-5 files) is the bound for the task: a task that must touch a file outside it says so in its bullet, and the M tasks carry their own Files lines. **Effort figures live only in this plan** ("Effort estimate"); `requirements.md` links here instead of copying numbers.

---

## Step 0.5: Approaches considered

| Approach | Strength | Weakness |
|---|---|---|
| A. Copy each Go/Java checker into `*_rust.rs` siblings | Fastest per check; no change to Go behavior | N copies of Go logic; every future fix lands N times; the Rust copy inherits Go idioms (`if err != nil`) that false-positive on Rust |
| B. Matrix + guard only, no ports (requirements' second alternative) | Cheapest; zero FP risk | Rust users still get a thin check set; fails the "every should-support gap implemented" success metric |
| C. **Spec-extract per Go-only checker, then register a Rust sibling checker under its own name in the same story** (chosen) | One engine per check, Rust is a data row; Go behavior pinned by a before/after backtest; matches `sentinel_checker!`/`LangRuleConfig` precedent | Touches working Go code, so each story carries a Go regression backtest |
| D. Delegate to clippy via plugin | Type-aware lints for free | Needs a toolchain and a compiling workspace; not default-on, not diff-aware; no counterpart for primitive-obsession/parameter-object (`build-vs-buy.md`) |

C is chosen. D is documented as an optional complement only (Story 8.2).

---

## Domain Glossary

| Term | Definition | Notes |
|---|---|---|
| `RustParity` | Enum in `src/rust_parity.rs`: `Supported{via: Reach}`, `NotApplicable(&'static str)`, `Planned(&'static str)` | Sum type, exhaustive `match`; the matrix doc is checked against it (ADR-002) |
| `Reach` | Enum: `ScopeGlob`, `Sibling(name)`, `ExtractorEmits(datum)`, `OptIn(name)` | How a `Supported` row proves Rust is served; each variant has its own guard test. `Sibling` lookup searches both default and non-default tables; a Go/Java row whose sibling ships opt-in uses `OptIn(name)`, not `Sibling` |
| `sibling checker` | A per-language registered checker `<base>-rust` sharing a `Spec`/core with the Go entry (the `sentinel_checker!` model) | One `language()` per instance, unique name; ADR-001 |
| `DEFAULT_PARITY` / `NON_DEFAULT_PARITY` / `FEATURE_PARITY` | Three `pub(crate)` const slices of `(&str, RustParity)`: one row per `default_checks()` name; one per registered-but-not-default check; one per non-checker feature (`affected`, `hotspots`, split/refactor ops, `list_callers`/`list_callees`, MCP tools such as `list_supertypes`/`list_subtypes`) | Default table is checked both ways against `default_checks()`; non-default against the union of all four registries (`checker::registry`, `architecture_checks::registry`, `architecture_checks::model_registry`/`lookup_model`, `declaration_checks::registry`); feature table is exempt from the stale test but needs a reason or `#NNN` |
| `parity guard` | The `#[cfg(test)]` tests in `src/rust_parity.rs` that fail on a missing, stale, empty-reason, unreachable, or never-firing row (`RUST_FIXTURES` proof) | Not a runtime feature |
| `rust_checks()` | New family function in `src/config.rs` chained into `default_checks()`; hosts Rust-only `native_check` entries | The seam (Tech Debt: `config.rs`) |
| `LangSpec` / `<Name>Spec` | Declarative per-language node-kind struct a shared checker engine consumes | Pattern of `sentinel_return.rs`; each extracted checker gets one |
| `spec extraction` | Refactoring a Go-only checker so Go node kinds move into a Go `Spec` value with no behavior change, then adding a Rust `Spec` | Always followed by a Go before/after backtest |
| `RustProdContext` | Tree + path predicate in leaf module `src/rust_syntax.rs` (no `checkers`/`arch_model` dependency): true when a node is production code (not `cfg(test)`, `tests/`, `benches/`, `examples/`, `build.rs`, `@generated`) | Reuses `magic_literal_context.rs` cfg(test) logic, widened (ADR-005) |
| `cfg(test) attribute` | Any `#[cfg(...)]` whose predicate requires `test`: `cfg(test)`, `cfg(all(test, ..))`; NOT `cfg(any(test, ..))` | `any(test, ..)` still compiles in production, so it is production code |
| `generated marker` | A leading-comment marker meaning generated: `@generated`, `automatically generated`, `Code generated ... DO NOT EDIT` | Extends `file_size::is_generated` for `.rs` |
| `trait-impl context` | A `function_item` inside an `impl_item` that has a `trait` field | Signature fixed by the trait; exempt from param-shape checks; stored on the symbol as `SymbolNode.in_trait_impl` |
| `trait provenance` | `SymbolNode` fields `via_trait: Option<String>` (trait of the enclosing `impl Trait for`), `in_trait_default: bool` (function inside a `trait_item`), `accesses_self: bool` (body contains `self.`/`Self::` field-or-assoc access); the two flags `in_trait_impl` and `is_test_code` (see `trait-impl context`, `RustProdContext`) are populated in the same pass | Populated at extraction (Task 1.2c); `#[serde(default)]` |
| `Implements edge` | `TypeRelationEdge{kind: Implements}` from implementor Type to Trait (`Interface`) for `impl Trait for Type` | `kind_hint = Some(Implements)` at walk time, no resolve-time inference |
| `Extends edge (Rust)` | `TypeRelationEdge{kind: Extends}` between two traits for `trait A: B + C` | Never Type-to-Type for Rust |
| `SymbolNode::params` | `Vec<(name, type)>` per function symbol, consumed by `parameter-object` | Rust arm skips `self_parameter`, normalizes lifetimes |
| `normalized type text` | Param type text with lifetimes erased (`&'a str` -> `&str`, `Formatter<'_>` -> `Formatter`) | Needed for exact-group matching |
| `passthrough ?` | `try_expression` whose operand carries no `.context`/`.with_context`/`.map_err` | Only flagged when the file already adds context elsewhere and uses `anyhow`/`eyre` |
| `explicit discard` | `let _ = <call>;`, `<call>.ok();` as a statement, empty `Err(_) => {}` arm | Allow-list: `send`, `write!`/`writeln!` into a `String`, `remove_file`-style cleanup |
| `lost cause` | `.map_err(\|_\| E)` or `Err(_) => return Err(E)` dropping the source error | Whether `E` can carry a `source`/`#[from]` is not determinable from syntax alone (INFERRED limit, documented in the FP doc) |
| `numeric sentinel` | a negative integer literal (`-1`) or a `MAX` constant (`usize::MAX`, `u32::MAX`) returned (`return -1`), yielded as an `Err(_) => -1` tail expression, or passed to `unwrap_or(-1)` in a fn returning a bare integer | `None` is excluded entirely (contract of `Option`); `0` is excluded too (high FP, features.md 3.1 `sentinel-return-rust` row); the tail-expression and `unwrap_or` forms need a new walker (Task 4.4b); kinds are `SentinelKinds::{NegativeInt, MaxInt}` |
| `pull-up candidate` | Normalized-identical method bodies across 2+ `impl Trait for X` blocks of the same trait (`via_trait` equal), trait has no default (`in_trait_default` symbol of that name under the trait), body has `accesses_self == false` | Mapped to "move to a trait default method"; a method is only compared with methods of the same `via_trait` |
| `positive fixture` | Test input that must produce >= 1 finding, proving the check can fire | Defends the silent-never-fires failure mode |
| `node-kind probe` | Test that runs `to_sexp()` on a real Rust snippet and asserts a kind string exists and appears | Only for kinds the generated `RustKind` enum lacks; where `RustKind` has a variant the compiler defends the typo and no probe is needed |
| `RustKind` | Generated typed node-kind enum in `src/node_kind.rs` (`RustKind::of(node)`) | Specs use variants, not `&str`; `scripts/check-node-kind-completeness.sh` (CI) gates raw `.kind()` comparisons |
| `backtest record` | Section in `docs/<name>-false-positives.md` with: n, sampling method, judge (a different agent than the author), per-repo FP rate and the pooled rate, each with Wilson 95% interval, whole-tree vs capped, before/after numbers, cache mode, per-story timing | pooled n < 30 or fewer than 2 repos with findings is labelled weak and cannot ship default (ADR-006) |
| `baseline worktree` | `git worktree` of the **parent of the story's first commit**, built to run the same corpus for before/after diff, with an isolated (or disabled) model cache per build | `scripts/fan-in-out-backtest.sh` is the model; the cache is keyed on crate version only (`cache.rs:105,127`) so shared caches would fake identical results |
| `FP bar` | 40% false-positive rate. Default-on requires the Wilson 95% UPPER bound of the pooled sample to be <= 40% with n >= 30 across >= 2 repos; otherwise the check ships opt-in (off in `default_checks()`, listed under opt-in docs) | Precedent: sentinel-return-typescript/python; rule in ADR-006 |
| `call-graph spike` | Time-boxed-by-cost experiment (Story 6.1) producing a go/no-go on Rust `list_callers`/`list_callees` | Output is ADR-004's decision, not code |
| `Planned row` | `RustParity::Planned(reason)` where reason names a GitHub issue (`#NNN`) | Always requires an issue ref; day-one rows point at the single `UMBRELLA_ISSUE`, refined to per-epic issues in Story 7.2 |
| `umbrella issue` | One GitHub issue (`UMBRELLA_ISSUE` const in `src/rust_parity.rs`) that every `Planned` row may cite until per-epic issues exist | Pre-chosen so an unanswered `gh` approval cannot block the guard (Owner decision request D1) |
| `whole-registry diff gate` | `scripts/registry-diff-gate.sh`: runs every registered checker plus `architecture_assessment` on ripgrep, servo and deno at the baseline (parent commit, isolated cache) and at head, and fails on any diff not in the committed expected-diff list | Task 1.6d; required for every story touching a shared engine (DoD-P 7f) |
| `owner decision request` | The single up-front message (Task 1.5e) that collects every owner decision D1-D7, each with a recommended default | Replaces task-by-task discovery of approvals |
| `coverage signal` | Runtime per-check Rust coverage derived from the parity tables joined with config and run state, drawn from the closed `status legend` label set; shown per check by `list_checks`/`kibitzer check list` and in aggregate by the `summary note` on explicit runs (Story 1.8) | One data source (`rust_parity.rs`), so docs, tests and runtime cannot disagree; zero findings is never the only signal |
| `status legend` | The ONE closed label set (Task 1.5d, line grammar in Story 1.8 policy item 10) used by `docs/rust-parity.md`, every runtime surface and the JSON `status` field: `Supported`, `Supported (opt-in, enabled)`, `Opt-in (off by default)`, `Disabled (by config)`, `Not applicable for Rust`, `Planned`, `Planned-unapproved`, `Unmapped (no Rust parity record)`. Labels carry NO embedded reason; the reason or issue is a separate parenthesised field and the closed suffix set is `(new default in vX.Y.Z)`, `(not run: <reason>)`, `(enable: <command>)` | Text only (no symbol- or color-only meaning); the doc carries one "last verified" date; JSON `status` is a keyword slug, never the label string |
| `alias row` | A parity row for a Go/Java-named check (`file-complexity`, `primitive-obsession`, `go-error-context`, `java-*` error checks, the sentinel family) whose Rust coverage is served by a differently named Rust sibling (`Sibling(x)`/`OptIn(x)` with `x` not the row's own name) | Shown on per-check surfaces only as `<go-name>: <sibling's label> (alias of <rust-name>)`; excluded from N, X, K, D, P, A and U, so each check is counted once, under its Rust sibling name (Story 1.8 policy item 11) |
| `W2 gate` | Task 1.9f has passed and both E1-d PRs (E1-d1, E1-d2) have merged | Every story of Epics 2-7 lists `W2 gate` in its Depends line; no such story starts before it (Story 1.9, Delivery) |
| `summary note` | The ONE aggregated `note:` line printed per explicit Rust run (`note: Rust: <N> checks ran on <F> files, <R> findings; not built yet: <P>; not applicable: <A>; opt-in off: <K>; ...; details: kibitzer explain rust`), N being the checks actually dispatched against `.rs` files, plus its truth-table variants; per-check lines exist only on `list_checks`, `kibitzer check list` and `notes=full`; the hook path prints it once per session on the first `.rs` edit, including the N = 0 form (Story 1.8 policy items 1-4) | Derived from the executor's dispatch record joined with `coverage_for`, never from empty results or the tables alone |
| `owner review batch` | One per epic PR: the FP spot-check lists (disputed plus 10 random per checker) and go-aheads collected into a single owner-facing message | Mitigates owner throughput (Risk Control) |

(Glossary terms: 39, counted with awk over the table rows.)

---

## Pattern Decisions

| Component | Pattern Chosen | Source | Alternative Rejected | Reason |
|---|---|---|---|---|
| Per-language node kinds of Go-only checkers | Strategy via declarative `Spec` struct + one shared core, one registered sibling checker per language (`file-complexity-rust`) | GoF Strategy; `sentinel_checker!` precedent | `*_rust.rs` copies of Go logic; widening a Go entry's scope; multi-language `Checker::language()` | One bug fix lands once; `Checker::language()` is single-valued and names are unique; ADR-001 |
| Rust production-code filter | Shared predicate object (`RustProdContext`) in leaf module `src/rust_syntax.rs`; evaluated at extraction for model checks (`SymbolNode.is_test_code`) | Specification pattern | Per-checker ad-hoc `#[cfg(test)]` string match | `compact == "#[cfg(test)]"` exact match misses `cfg(all(test,..))` (pitfalls 1); ADR-005 |
| Parity classification | Sum type `RustParity{Supported{via: Reach}, NotApplicable, Planned}` in three const tables plus `RUST_FIXTURES` firing proof | type-driven-design | Free-text doc only; derive support from `scope` globs; a nonexistent whole-repo language gate | Whole-repo checks have empty scope; model checks are reachable only via extractor data; ADR-002 |
| Hierarchy checks on Rust | Rely on `resolved_extends` (Type-only `type_index`) plus a regression test; audit and allow-list only the `Implements` consumers | Open/Closed; single choke point | Five per-check language constants | `Implements`/Interface edges are already invisible to the five Type-to-Type checks (`hierarchy_checks.rs:18`); the real risk is the ~12 other `type_edges` consumers; ADR-003 |
| Rust call graph | Spike-then-gate (explicit go/no-go) | Risk-first planning | Assume it lands | Resolution without type info is the riskiest item; ADR-004 |
| Error-idiom checks | Allow-list + "file already adds context" guard; all four siblings register **opt-in first** and are promoted only on passing data (ADR-006) | Go `go-error-context` precedent | Flag every bare `?`; default-on from day one | `?` is on nearly every Rust line (features 6.1); `?`, `let _ =` and `map_err` idioms are context-dependent (pre-mortem #3) |
| Rust config family | Seam function `rust_checks()` chained in `default_checks()` | Existing family-function convention in `config.rs` | Editing `core_checks` for every Rust entry | `config.rs` is 2181 lines; family fns exist to avoid merge conflicts |
| Newtypes in Rust implementation | Enums like `RustParity`/`Reach`; `NormalizedType(String)` for param-type text | type-driven-design | raw `String` compare | Prevents comparing raw vs normalized text |
| Sentinel (Rust) | `LangSpec` gains `error_arm_predicate` and a `SentinelKinds` bitset (`Null`, `None`, `NegativeInt`, `MaxInt`; existing five specs keep today's set; the Rust spec uses only `NegativeInt | MaxInt`, `0` and `None` excluded); a **new Rust walker** handles `Err(_) => -1` tail expressions and `unwrap_or(-1)` | Strategy | Reusing `return_kinds` walk alone | The shared walker only matches `return` nodes under a `catch_kinds` ancestor (`sentinel_return.rs:36-41`); the tail-expression and `unwrap_or` forms are not returns |

---

## Tech Debt Disposition

| Area | Existing Issue | Disposition | Justification |
|---|---|---|---|
| `src/checkers/rules.rs` (5607 lines) | Oversized; `slog_key_predicate` misnamed | Extend as-is | Rust row exists; new rules (Story 7.1) add a `LangRuleConfig` field only; refactoring mid-parity adds noise to a change that needs per-checker backtests |
| `src/config.rs` (2181 lines) | Oversized; Go-only scopes inline in `core_checks` | Isolate via seam (Task 1.5a) | `rust_checks()` family + the guard in its own module; each Rust sibling is a new entry there (never a widened Go scope) |
| `src/symbol_extract.rs` | `type_relation_supports`/`extract_params`/`call_graph_supports` are per-feature allow-lists | Extend as-is | Add Rust arms beside Java/Kotlin per file convention; no new instance of an existing violation |
| `primitive_obsession.rs`, `complexity.rs` (tree checkers; `parameter_object.rs` is a model checker made Rust-reachable by extractor data, not spec extraction) | Go kinds fused with logic (`complexity.rs:105,131` hard-code `lang_config(Language::Go)`) | Refactor-first per checker | Spec extraction is the first task of each story, Go-regression-backtested; no repo-wide per-language split (out of scope) |
| `src/declarations.rs` | "No Rust arm yet" comment and `#[allow(dead_code)]` attrs are stale: `declarations::build` has live callers at `src/main.rs:936`, `src/check.rs:1291`, `src/check.rs:1405` (VERIFIED by grep), so `content-rules`/`naming-rules` silently skip `.rs` today | Refactor-first (Task 1.3a) | Fix the comment and remove the stale `allow(dead_code)`, then add the arm |
| Shared engines (`complexity.rs`, `primitive_obsession.rs`, `pull_up_common.rs`, `sentinel_return.rs`, `symbol_extract.rs`/`arch_model.rs`) | Enabling Rust data or refactoring these can change other-language and existing-Rust output with no per-story test noticing | Extend with a gate | Whole-registry diff gate (Task 1.6d, DoD-P 7f) on every story that touches one; `symbol_extract.rs`/`arch_model.rs` changes also run a non-Go corpus repo |
| `src/pull_up_common.rs` / `src/pull_up_method.rs` | Shared engine (`find_pull_up_candidates`, `pull_up_common.rs:62`) groups siblings only through `Extends` | Refactor-first (Task 5.1a) | Extract sibling-grouping strategy with Go/TS/Java/Kotlin before/after backtest, then add the Implements strategy |
| Wildcard `_ =>` arms keyed on `Language` (`inline_ignores/hint.rs` trap) | Silent-gap source | Extend as-is + audit | Each story greps its touched checker for `Language`-keyed `_ =>` arms (in DoD-P) |

---

## Definition of Done for every ported checker (DoD-P)

Every story that makes a check run on Rust includes, as tasks or sub-steps:

1. **Spec/core extraction first** (Go-only per-file checkers): move Go kinds into a `Spec` with a language-neutral core; Go test suite green, Go backtest before/after byte-identical on a baseline worktree (baseline = parent of the story's first commit, isolated model cache). The Rust variant is a **sibling checker** registered under `<base>-rust` (ADR-001); never "widen" the Go entry.
2. **Typed kinds**: Rust specs use `RustKind` variants (`src/node_kind.rs`), not `&str`. Add every new file that compares node kinds to the file list in `scripts/check-node-kind-completeness.sh`, and run that script (CI runs it, `.github/workflows/ci.yml:45`); if a raw string is unavoidable, add a SEAM banner and adjust `EXPECTED_SEAM_COUNT` deliberately. A `to_sexp()` **node-kind probe** is required only for kinds `RustKind` lacks.
3. **Positive fixture** proving the Rust check fires (use new `check_rust_source`); the fixture is also registered in `RUST_FIXTURES` (ADR-002) so the guard proves the `Supported` row fires. The thirteen day-one `Supported` rows have no story fixture; Task 1.5f writes them.
4. **Negative fixtures**: macro body (`macro_rules!`, `println!` args), `impl Trait for X` method, `#[cfg(test)]` and `cfg(all(test,..))` module, `tests/` path, generated file. For model-level checks the same cases are fixtures through `SymbolNode.is_test_code`/`in_trait_impl` (Task 1.2c).
5. **Registration is two steps**: (1) a registry entry that makes the checker resolvable by name (`checker::registry`, e.g. `inventory::submit!`, or the model/declaration registry for the other kinds; the story confirms which applies), and (2) unless the check ships opt-in, a `native_check(...)` entry in `rust_checks()` so it appears in `default_checks()`. A new sibling is a new named entry, or, if it does not meet the ADR-006 default rule (Wilson 95% upper bound <= 40%, pooled n >= 30 across >= 2 repos; the error-idiom family starts opt-in regardless), registered opt-in with only step (1); parity row flipped from `Planned` to `Supported{via: ..}` in the correct table; unique-name test and a `disabled` config test pass (disabling the Go entry does not disable the Rust sibling). Also: (i) the existing `anchor_conformance_should_HaveFixtureOrExemption_When_DefaultCheckerAdded` (`src/inline_ignores/anchor_tests.rs`) passes, which means every new default `*-rust` sibling gets an anchor fixture or a documented exemption (`inline_ignores/tests.rs:1342` also iterates the whole registry); costed into each sibling's registration task. (ii) `grep` for hard-coded check-name lists (e.g. `SYNTAX_RULES_CHECKERS` near `mcp.rs:663`, and any list on the architecture-assessment path) and update any that must name the new sibling; Task 1.5g does the initial sweep and each sibling story repeats the grep.
6. **`docs/<name>-false-positives.md`** with a backtest record (see glossary).
7. **Backtest**: (a) transcript `kibitzer check backtest <name>` with the count of Rust edits that fired; (b) corpus run on `servo/servo`, `denoland/deno`, `BurntSushi/ripgrep` (all VERIFIED present under `~/code/github.com/`), whole tree excluding `target/`, `third_party/`, vendored dirs, **always with an explicit kibitzer config supplied by the script (a committed corpus config), never the cloned repo's own `.kibitzer/inspect.json`, so no `command` or plugin check of a third-party repo is ever executed** (Task 1.6a proves it with a planted `command` check); per-repo FP rate from a seeded sample compared to the 40% bar; (c) before/after versus a baseline worktree (parent of the story's first commit), each build with its own cache dir or cache disabled, choice recorded; (d) **Go-touching stories also run `kubernetes/kubernetes` (VERIFIED present locally) plus one other Go repo from `docs/backtest-repos.md`** and require identical Go findings; **stories touching `pull_up_common`, `sentinel_return`, `symbol_extract.rs`/`arch_model.rs` extraction or any other engine shared with JVM/TS/Python also run one corpus repo of those languages** (for example `apache/cassandra` for Java, `microsoft/vscode` for TS, both in `docs/backtest-repos.md`) with identical findings; (e) kibitzer's own repo is a smoke test only, never the FP estimate; (f) **whole-registry diff gate** (Task 1.6d) for every story that touches a shared engine (`complexity.rs`, `primitive_obsession.rs`, `pull_up_common.rs`, `sentinel_return.rs`, `symbol_extract.rs`, `arch_model.rs`, `cache.rs`, `rust_syntax.rs` consumers, `rules.rs`) and every story that registers a sibling: all registered checkers plus `architecture_assessment` on ripgrep, servo and deno, baseline vs head with isolated caches, compared to the committed expected-diff list for that story; any other diff blocks the story.
8. **Independent FP judging**: the author does not label its own sample. A different reviewer agent is given only the seeded finding list and the surrounding code (no author rationale) and labels each; the author's agent never sees the labels before the ship decision. The judge sees only code plus a written rubric defined before judging. The owner spot-checks all disputed items plus 10 random ones **before the registration commit**, not after. Ship decisions report the Wilson 95% interval alongside the rate and apply the ADR-006 rule: default-on only if the pooled Wilson 95% upper bound is <= 40% with n >= 30 across >= 2 repos; otherwise opt-in.
9. **Per-story timing line**: `kibitzer run` wall time on servo and deno, baseline vs head, median of 3, with a per-checker timing breakdown, against the noise-calibrated budget defined in Task 1.7a (threshold = max(fixed budget, 2x the measured baseline-vs-baseline noise)); a story exceeding it does not land. Story 8.3 only re-aggregates.
10. **PR slice**: the story lands in its epic's PR (see "Delivery: one PR per epic"), guard green, within the ~1.5k changed-line cap.
11. **Finding message contract (Rust vocabulary)**: **scope: the contract applies to the `*-rust` siblings and to Rust-specific model-check output (`parameter-object`, `pull-up-method`, `lcom`, `god-class`, `extract-superclass` on `.rs`) only. The thirteen day-one `Supported` checks (and every other pre-existing check) are EXEMPT: their message text is unchanged, E1-d's whole-registry diff stays empty for finding output, and the vocabulary corpus (Task 1.9a) contains only contract-scoped messages.** Every contract-scoped Rust finding uses Rust terms (trait, impl, `Result`, module, crate; never "interface", "struct embedding", `if err != nil`, "package", "subclass"), names the check, the symbol and the line, states the fix, and says how to suppress (`kibitzer:ignore <rule> -- <why>`, plus the sibling's `disabled` name when it has one). It carries a docs pointer as the command `kibitzer explain <check>` (Task 1.9e, offline) and, where a URL is printed, a tag-pinned one (`https://github.com/tstapler/kibitzer/blob/v<CARGO_PKG_VERSION>/docs/<name>-false-positives.md`, not `blob/master`, so pinned anchors match the installed binary), never a bare repo-relative path, because Homebrew users have no checkout. To keep per-finding text short, the long suppress and docs hint is printed once per check per run (on the first finding of that check); every finding still carries check, symbol, line, fix and the short pointer `(kibitzer explain <check>)`, and structured findings (JSON, MCP) carry `explain` and `suppress` fields on each finding. Threshold-driven findings (`file-complexity-rust`, `primitive-obsession-rust`, `package-size-rust`, `lcom`, `god-class`) print the measured value next to the threshold (for example `complexity 34 > 25`). Enforced by the shared vocabulary test (Task 1.9a); each story adds its message to that test's corpus. Vocabulary matching is word-boundary and ignores text inside quoted or backticked symbols (so an identifier named `Interface` in the user's code does not fail), allows the Cargo term "package", and the scan also covers the Rust-name column that `list_checks` prints for a Go/Java-named check (the mapping table of Task 1.5d), so check names that carry Go/Java vocabulary are always shown beside their Rust name.
12. **Opt-in and promotion trail**: a check registered opt-in gets a copy-paste `.kibitzer/inspect.json` enable snippet in `docs/rust-parity.md` (Task 1.8d) and an in-tool enable path (`kibitzer check enable <name>`, snippet printed inline by `list_checks`, Task 1.8e). A check promoted to default (ADR-006) adds a "what changed" entry to `docs/rust-parity.md`, names the check in the commit subject (for example `feat(rust): promote ignored-error-rust to default`), so the auto-generated release notes carry it, and carries a stateless version-tagged marker in tool output for its minor release line (Task 1.9d).
13. **Untrusted-input robustness**: every new Rust tree walk and textual scan (`accesses_self`, field accesses, `RustProdContext`, the error-idiom walkers, the sentinel walker) is iterative or depth-capped, runs under a per-file size cap and a per-file wall-time cap (Task 1.7b), and on an oversized, pathologically nested or adversarial file skips that file with a `note:` line instead of crashing, hanging or exhausting memory. The Task 1.7b fixtures (multi-MB generated `.rs`, 10,000-deep nested expression, a long line of repeated `self.` tokens) are run through each new checker's registration test.

---

## Migration Plan

Omitted: no schema or data changes. (`docs/backtest-triage/<repo>/<rule>.jsonl` shards are additive.) The `SymbolNode` fields added in Task 1.2c are `#[serde(default)]` additive; because extraction output changes (Rust symbols, `params`, `type_edges`, new flags) and the cache is keyed on crate version only (`src/cache.rs:105,127`), Task 1.2c also adds a cache-schema stamp so an upgraded binary never serves a pre-change Rust model, and Task 1.2e proves it by loading a cache written by the old binary with the new one.

## Observability Plan
- **Logs**: no new runtime logging; findings flow through the existing finding output.
- **Metrics**: none at runtime. Backtest records in `docs/<name>-false-positives.md` and `docs/backtest-triage/` are the observability surface (requirements).
- **Performance SLO**: the "existing per-check budget" does not exist (adversarial C8). Task 1.7a defines it: head wall time on servo and deno must be within +10% of baseline for `kibitzer run`, and no single new check may add more than 5% on its own (median of 3), **each threshold raised to 2x the measured noise floor when that is larger** (Task 1.7a first records baseline-vs-baseline variance, 3 runs of one build, because machine noise can exceed +5%). Measured per story with a per-checker timing breakdown (DoD-P step 9); Story 8.3 re-aggregates. The fixed thresholds are a proposal the owner confirms in Owner decision request D2.
- **Alerts**: no new alerts required.

## Risk Control
- **Feature flag**: none; each Rust sibling check is its own `default_checks()` entry (`file-complexity-rust`, ...), disableable via `.kibitzer/inspect.json` `disabled`. Disabling the Go entry does not disable the Rust sibling and vice versa (ADR-001). Checks that do not meet the ADR-006 default rule are registered opt-in, and the error-idiom family starts opt-in. **Exception**: the model-level checks (`parameter-object`, `pull-up-method`, and the Epic 7 model checks `lcom`, `god-class`, `extract-superclass`) keep one name for every language, so Rust cannot be disabled independently of Go for them; `docs/rust-parity.md` documents this and the guard row carries `ExtractorEmits`, not a sibling (ADR-001 point 4). The requirements Risk Control wording is amended to match. For these checks the per-site route is `kibitzer:ignore <rule> -- <why>` (`docs/suppressing-checks.md`); `docs/rust-parity.md` says so next to the exception, and each such Rust finding's text names the directive (DoD-P 11).
- **Owner throughput (named risk)**: D1-D7, FP spot-checks (disputed plus 10 random per checker) and 24 PR go-aheads (one per PR row of the "Delivery: one PR per epic" table, recounted by command in repair round 7) all need the owner. Mitigation: one decision request (Task 1.5e), one `owner review batch` per epic PR instead of per-checker pings, stated defaults for every unanswered item, and merges that wait on a go-ahead while the next epic's agent work continues on a rebased branch.
- **Security note**: the surface is tree-sitter parsing of untrusted source and scripts run over cloned third-party repos; no corpus code is executed, scripts only read and parse it, and `gh` writes are owner-gated (D1). **Control (repair round 7)**: kibitzer loads a repo's `.kibitzer/inspect.json`, whose `command` and plugin checks execute commands, so every corpus run (`scripts/rust-backtest.sh`, `scripts/registry-diff-gate.sh`, any story backtest) passes an explicit committed config and never lets a cloned repo's config load; Task 1.6a self-tests it with a planted `command` check that must not run. `kibitzer check enable`/`disable` rewrite `.kibitzer/inspect.json` only by write-temp-then-rename (Task 1.8e), so a crash cannot leave a truncated config.
- **Untrusted-input robustness**: tree-sitter input is third-party code, so the servo-sized throughput benchmark (Task 1.7a) is not enough; worst-case input is covered by DoD-P 13 and Task 1.7b (per-file size cap, depth cap, per-file time cap, skip with a `note:` line, adversarial fixtures for the textual `self.` scans), and the expected behavior is tested, not assumed (validation REQ-24).
- **Rollback procedure**: standard revert via PR close + revert commit; per-check, remove its `default_checks()` entry and set its parity row to `Planned`.
- **Staged rollout**: see "Delivery: one PR per epic" below. Each epic merges to `master` in order as its own draft PR (CLAUDE.md: draft by default), the parity guard green at every merge, no PR over ~1.5k changed lines; release tag is a separate owner decision (out of scope).
- **Severity**: Advisory only.

---

## Unresolved Questions
Each is marked with the task that resolves it; none is blocked on an unnamed owner.
- [ ] Do `kibitzer check backtest` transcripts contain enough Rust edits to be informative? — resolve in Task 1.6b (if sparse, corpus runs carry the evidence and the record says so).
- [ ] Count `?` (`try_expression`) as a decision point in `file-complexity-rust`? — resolve in Task 2.2a (default proposal: do not count `?`; count `match` arms, `&&`/`||`; recorded in the FP doc, revisit on backtest; owner decision D4 in the single up-front request).
- [ ] Default threshold for `file-complexity-rust` (reuse Go's, or calibrate)? — resolve in Task 2.3a (backtest result, then tyler).
- [ ] Does `plugin` output get diff-filtered by kibitzer (affects only the optional clippy doc)? — resolve while writing Task 8.2b.
- [ ] Call-graph go/no-go — mechanical under pre-approved ADR-004 rule (D3); owner notified after the Story 6.1 report; blocks Stories 6.2-6.4 only.
- [ ] Which deferrals are Implement vs Planned, and the `unwrap`/`expect` N/A — owner decision D6; resolve in Task 1.5e (request) and Story 7.2 (verification).
- [x] ~~Is the `#[allow(dead_code)]` comment in `declarations.rs` stale?~~ — Answered: yes. `declarations::build` has live callers (`src/main.rs:936`, `src/check.rs:1291`, `src/check.rs:1405`, VERIFIED by grep).
- [x] ~~Hierarchy-check allow-list shape~~ — Answered: no per-check allow-list; `resolved_extends` is the choke point (Task 1.4c audits `Implements` consumers instead).
- [x] ~~Should the parity-guard test live in `config.rs` tests or a dedicated file?~~ — Answered: dedicated module `src/rust_parity.rs` (ADR-002, validation REQ-19); also marked in `requirements.md`.

## Owner decision request (single, up front)

All owner decisions are collected in ONE message sent at the start of Epic 1 (Task 1.5e), each with a recommended default, so no approval is discovered task by task. Unanswered items follow the "if unanswered" column; only D1 can block, and its fallback below keeps the guard unblocked.

| # | Decision | Recommended default | If unanswered |
|---|---|---|---|
| D1 | Approve `gh` issue writes. Ask for ONE umbrella issue now (`Rust check parity: tracking`), per-epic issues later in Story 7.2. `gh issue list` (open) shows no existing Rust-parity issue (open: #138, #122, #117, #102), so the pre-chosen fallback is the new umbrella issue itself. | Approve umbrella now, per-epic later | Guard lands with `UMBRELLA_ISSUE` set to an owner-named existing issue; if none is named, 1.5b waits. Because every W2 story depends on Story 1.5 (the guard), a D1 stall gates ALL of W2, not only Task 1.5b; it is the one item that can idle the whole wave |
| D2 | Timing budget: +10% total / +5% per check, each raised to 2x measured noise (Task 1.7a) | Accept | Proceed with the proposal |
| D3 | Call graph: pre-approve ADR-004's rule (GO if >= 70% correct on the 50-call sample, else NO-GO with Planned rows) so the post-spike decision is mechanical; owner may still veto | Pre-approve | Rule applies; owner is notified, and Stories 6.2-6.4 start only after the notification |
| D4 | `?` counting in `file-complexity-rust` | Not counted; match arms and `&&`/`||` counted | Proceed with the default |
| D5 | `push-down-method` gate (>= 10 sites across >= 2 repos, >= 6 of 10 plausible, else `NotApplicable`) | Pre-approve the gate rule | Rule applies |
| D6 | Dispositions in "Deferral dispositions" below (Implement vs Planned) and the `unwrap`/`expect` N/A | Approve as listed | Implement items proceed; every "Planned (needs approval)" row stays flagged `unapproved` in `docs/rust-parity.md` and Story 7.2/8.1 do not close until approved |
| D7 | Ship rule for default-on: Wilson 95% upper bound <= 40%, pooled n >= 30, >= 2 repos; error-idiom checks start opt-in (ADR-006). This replaces the earlier "owner call between 25% and 55% FP" band. D7 also confirms the outcome-metric targets (requirements "Outcome metrics": default-on share >= half, pooled actionable rate >= 60% for the default-only set and >= 40% for the opt-in-only set). | Approve | Rule applies, and the proposed outcome-metric values stand (an unanswered D7 never leaves them undefined) |

## Wall-clock blockers (separate from token cost)
| Blocker | Owner | Affects |
|---|---|---|
| **Owner answers to the single decision request D1-D7 (Task 1.5e)**; only D1 can block (umbrella issue for the guard's `Planned` rows); an unanswered D1 with no named existing issue stalls Task 1.5b and therefore every W2 story and Stories 1.8/1.9 (all depend on Story 1.5) | tyler | 1.5b, whole guard, all of W2, 7.2 |
| **Owner read of the Task 1.9f usability gate (one human reviewer: the owner reads the formatter output and answers prompts P1-P4)**; the three agent readers run without waiting, but the gate passes only with the owner's answers recorded, so owner latency here idles E1-d2 and the whole W2 gate | tyler | 1.9f, E1-d1/E1-d2 merge, every Epic 2-7 story (W2 gate) |
| Owner confirmation of the push-down-method measured-count gate result (only if D5 is not pre-approved) | tyler | 6.4 |
| Call-graph go/no-go notification after the spike report (decision itself mechanical under D3) | tyler | Stories 6.2-6.4 |
| Corpus run wall time (servo ~1,650 `.rs`, deno ~1,052; baseline + head builds) | machine | every backtest task |
| Corpus availability for the non-Rust regression gates (DoD-P 7d, Tasks 1.2c, 4.4d, 5.1c): `kubernetes/kubernetes`, `apache/cassandra` (Java), `microsoft/vscode` (TS) and the "one other Go repo" = `tstapler/stapler-squad` (the only other Go entry in `docs/backtest-repos.md`) are all VERIFIED present by `ls` under `~/code/github.com/` on this machine on 2026-11-14 (so no clone wait here); a fresh machine or CI runner clones them with `scripts/clone-backtest-repos.sh` (shallow, idempotent; `stapler-squad` is not cloned by the script and must already be checked out), which is machine-owned clone time and disk | machine (owner for `stapler-squad` on a fresh machine) | 1.2c, 1.4e, 3.2d, 4.4d, 5.1c, 7.1c, 7.3b, whole-registry gate runs |
| Independent FP judging by a second reviewer agent, plus owner spot-check list | agent (not the author), owner | every backtest task |
| PR CI per epic PR (needs explicit build step; git-commit fixtures need identity per MEMORY.md) | CI | every epic PR, 8.4 |
| Owner go-ahead to mark each draft PR ready (CLAUDE.md: draft by default) | tyler | merge of every epic PR |
| Release tag after merge | tyler | out of scope |

## Effort estimate

**Basis (recomputed in repair round 5)**: every figure below is derived from the task headings, not estimated per epic. Class weights (midpoints of the `ESTIMATION.md` bands, INFERRED): XS 25k, S 55k, M 130k raw tokens per worker run; no L tasks. Output share assumed 12% for implementation runs (CU = in + 5 x out, so CU = raw x (0.88 + 5 x 0.12) = raw x 1.48); verification multiplier x1.75 per story (spec-compliance and quality review, CI reruns; `ESTIMATION.md` range 1.5-2). Backtest and corpus-run tasks are mostly input and tool output (output share nearer 5-10%), so the table is an upper bound for them (INFERRED). Per-PR CI and review rounds from the one-PR-per-epic rule are not separately costed. The round-4 table (7,425k raw) summed an epic column that did not follow from the task classes (the triad's tally was 8,710k); that error is corrected here, and round 5 adds 16 task headings (1.4e, 1.5h, 1.7b, 1.8e, 1.8f, 1.9e, 1.9f, 1.9g, 3.2e, 3.2f, 4.4e, 4.4f, 5.1e, 7.1d, 7.1e, 7.3c) and re-classes 1.4c/1.8c/1.9d. **Round 7 recompute**: Task 1.8c (formatter + executor dispatch record, M) is split from the new Task 1.8g (hook path in `src/hook.rs`, M), so Story 1.8 is 3 S + 4 M = 685k raw (was 555k) and the total is 132 task headings (13 XS, 80 S, 39 M); every Task 1.8e/1.8b/1.9f scope addition of round 7 stays inside its existing class (1.8e M, 1.8b M, 1.9f S: the scripted prompts are text, not code), INFERRED.

**Conditional and discounted tasks (none are silently discounted)**: the tally counts every task heading as if it runs (upper bound). Mutually exclusive or gated sets: Stories 6.2-6.4 run only on GO (6.4 also needs the measured-count gate; 795k raw) and Story 6.5 (25k) is the NO-GO alternative; Story 7.4 (630k) runs only if Task 7.3b passes, else one XS Planned-row task; Tasks 4.1b/4.1c are skipped if the Task 4.1a0 occurrence gate fails. Scenario totals are under the table.

Per-epic summary (raw k from the script over task classes; CU = x1.48 per story, rounded per row; verified = CU x1.75):

| Epic | Tasks | Raw tokens (k) | CU (k) | With verification x1.75 (k CU) |
|---|---|---|---|---|
| E1 Foundation (shared gates + guard + registry diff gate + Stories 1.8, 1.9) | 43 (6 XS, 29 S, 8 M) | 2,785 | 4,123 | 7,216 |
| E2 file-complexity + hotspots (P1) | 8 (6 S, 2 M) | 590 | 874 | 1,530 |
| E3 parameter-object + primitive-obsession | 9 (6 S, 3 M) | 720 | 1,065 | 1,864 |
| E4 Error-idiom family | 18 (1 XS, 11 S, 6 M) | 1,410 | 2,086 | 3,650 |
| E5 Trait-relation checks | 7 (1 XS, 4 S, 2 M) | 505 | 747 | 1,308 |
| E6 Call graph (spike 315 = 6.1a 130 + 6.1b 130 + 6.1c 55; conditional 6.2-6.4 = 795; NO-GO 6.5 = 25) | 13 (1 XS, 6 S, 6 M) | 1,135 | 1,680 | 2,941 |
| E7 Deferred tier (7.1-7.7; 8 checks pulled into scope, per-checker backtest tasks) | 26 (1 XS, 13 S, 12 M) | 2,300 | 3,404 | 5,958 |
| E8 Close-out (incl. Task 8.3b outcome metrics) | 8 (3 XS, 5 S) | 350 | 518 | 907 |
| **Total** | **132 (13 XS, 80 S, 39 M)** | **9,795** | **14,497** | **25,374** |

Per-story table (the `ESTIMATION.md` shape: story, tasks, classes, raw, output share, CU, verified CU, blocker). The likely output share is shown per row (12% for code and doc writing, 10% or 8% for judged-backtest stories that mostly read corpus output); CU is computed at 12% for every row.

| Story | Name | Tasks | Classes | Raw k | Likely out % (CU uses 12) | CU k | Verified CU k | Wall-clock blocker |
|---|---|---|---|---|---|---|---|---|
| 1.1 | Rust test helper and production-code context | 3 | 2 XS, 1 S | 105 | 12 | 155 | 271 | |
| 1.2 | Params and trait/test provenance | 5 | 4 S, 1 M | 350 | 12 | 518 | 907 | corpus runs (1.6d gate) |
| 1.3 | Rust declarations arm | 2 | 2 S | 110 | 12 | 163 | 285 | |
| 1.4 | Rust type relations (traits; 1.4c audit-only, 1.4e edits) | 5 | 1 XS, 3 S, 1 M | 320 | 12 | 474 | 830 | corpus runs |
| 1.5 | Seam, guard, decision request, name verification | 8 | 3 XS, 4 S, 1 M | 425 | 12 | 629 | 1,101 | D1 (owner `gh` approval) |
| 1.6 | Backtest harness and registry diff gate | 4 | 3 S, 1 M | 295 | 12 | 437 | 765 | |
| 1.7 | Timing budget and robustness caps | 2 | 2 S | 110 | 12 | 163 | 285 | D2 |
| 1.8 | Runtime coverage signal, opt-in enablement (1.8c formatter + dispatch record, 1.8g hook path) | 7 | 3 S, 4 M | 685 | 12 | 1,014 | 1,774 | |
| 1.9 | Vocabulary, docs pointer, FP reporting, explain, notes check | 7 | 7 S | 385 | 12 | 570 | 998 | Task 1.9f: three agent reads (no wait) plus the owner's read (owner latency, see Wall-clock blockers) |
| 2.1 | Spec-extract `complexity.rs` | 2 | 1 S, 1 M | 185 | 12 | 274 | 480 | corpus runs |
| 2.2 | `file-complexity-rust` | 2 | 2 S | 110 | 12 | 163 | 285 | |
| 2.3 | `file-complexity` Rust backtest | 2 | 1 S, 1 M | 185 | 8 | 274 | 480 | independent judge, owner spot-check |
| 2.4 | `hotspots` for Rust | 2 | 2 S | 110 | 12 | 163 | 285 | |
| 3.1 | `parameter-object` | 3 | 2 S, 1 M | 240 | 10 | 355 | 621 | independent judge, owner spot-check |
| 3.2 | `primitive-obsession-rust` | 6 | 4 S, 2 M | 480 | 10 | 710 | 1,243 | independent judge, owner spot-check |
| 4.0 | Shared error-pattern helpers | 2 | 2 S | 110 | 12 | 163 | 285 | |
| 4.1 | `error-context-rust` | 4 | 1 XS, 2 S, 1 M | 265 | 10 | 392 | 686 | independent judge, owner spot-check |
| 4.2 | `ignored-error-rust` | 3 | 2 S, 1 M | 240 | 10 | 355 | 621 | independent judge, owner spot-check |
| 4.3 | `lost-error-cause-rust` | 3 | 2 S, 1 M | 240 | 10 | 355 | 621 | independent judge, owner spot-check |
| 4.4 | `sentinel-return-rust` | 6 | 3 S, 3 M | 555 | 10 | 821 | 1,437 | independent judge, owner spot-check |
| 5.1 | `pull-up-method` via trait defaults | 5 | 3 S, 2 M | 425 | 10 | 629 | 1,101 | independent judge, owner spot-check |
| 5.2 | Supertypes/subtypes verification | 2 | 1 XS, 1 S | 80 | 12 | 118 | 207 | |
| 6.1 | Call-graph spike | 3 | 1 S, 2 M | 315 | 12 | 466 | 816 | owner notification after the report |
| 6.2 | Call-site extraction (GO only) | 3 | 1 S, 2 M | 315 | 12 | 466 | 816 | |
| 6.3 | MCP wiring (GO only) | 2 | 2 S | 110 | 12 | 163 | 285 | |
| 6.4 | `push-down-method` (GO and count gate) | 4 | 2 S, 2 M | 370 | 10 | 548 | 959 | owner notification of gate result |
| 6.5 | NO-GO fallback (alternative to 6.2-6.4) | 1 | 1 XS | 25 | 12 | 37 | 65 | |
| 7.1 | `consolidate-conditional`, `remove-control-flag` | 5 | 4 S, 1 M | 350 | 10 | 518 | 907 | independent judge, owner spot-check |
| 7.2 | Verify Planned rows and approvals | 2 | 1 XS, 1 S | 80 | 12 | 118 | 207 | owner D6 approvals, `gh` |
| 7.3 | Rust field accesses | 3 | 2 S, 1 M | 240 | 12 | 355 | 621 | |
| 7.4 | `lcom`, `god-class`, `extract-superclass` (7.3b pass only) | 6 | 2 S, 4 M | 630 | 10 | 932 | 1,631 | independent judge, owner spot-check |
| 7.5 | `package-size-rust` | 2 | 2 S | 110 | 10 | 163 | 285 | independent judge, owner spot-check |
| 7.6 | `test-no-assertion-rust`, table-driven candidate | 4 | 2 S, 2 M | 370 | 10 | 548 | 959 | independent judge, owner spot-check |
| 7.7 | `split-loop-rust`, `bulk-fetch-linear-scan-rust` | 4 | 4 M | 520 | 10 | 770 | 1,348 | independent judge, owner spot-check |
| 8.1 | Strict guard | 2 | 1 XS, 1 S | 80 | 12 | 118 | 207 | |
| 8.2 | Docs | 2 | 2 XS | 50 | 12 | 74 | 130 | |
| 8.3 | Performance SLO and outcome metrics | 2 | 2 S | 110 | 8 | 163 | 285 | |
| 8.4 | Self-review and draft PRs | 2 | 2 S | 110 | 12 | 163 | 285 | owner go-ahead per PR |

Scenario totals (recomputed in repair round 7 after Task 1.8c was split and 1.8g added: +130k raw, +193k CU, +337k verified): all tasks run (upper bound) 9,795k raw, 14,497k CU, 25,374k verified (XL band, informational). NO-GO in Epic 6 drops 6.2-6.4 (795k raw): 9,000k raw. Task 7.3b failing also drops Story 7.4 and adds one XS Planned-row task: minus 605k raw. Both: about 8,395k raw (about 12.4M CU, about 21.7M verified). The "Out %" column is the assumed output share used only to state the mix; every CU figure above uses 12% (the stated default), so the lower shares are slack, not a second calculation.

Recount command (rerun after any plan edit): an awk over the `Task` headings that maps the `(XS|S|M)` class in each heading to 25/55/130 and groups by the preceding `Story`/`Epic` heading; the output of the last run is the table above.

- **Critical path (agent waves)**: W1 E1: 1.1, 1.3, 1.5, 1.6 (Tasks 1.6a-c, then 1.6d), 1.7 (1.7a, 1.7b) start in parallel; Task 1.2c needs 1.1 and Task 1.2e needs 1.2c and Task 1.6a; Task 1.2c's whole-registry gate run needs Task 1.6d, so 1.2c cannot merge before 1.6d; 1.4 after 1.1 and 1.2c (1.4e after the 1.4c audit); Stories 1.8 and 1.9 after 1.5 (they read the parity tables; Task 1.9a also needs 1.5f for its initial corpus) and land in E1-d1 (Story 1.8) and E1-d2 (Story 1.9); 1.8c's formatter, 1.8g's hook path and 1.8f's contract test land first with the strings behind provisional constants (structure tests only), and 1.9f (notes wording check; depends on 1.8b, 1.8c, 1.8e, 1.8f, 1.8g, 1.9c, 1.9e, 1.9g) is the **W2 gate** that may revise the constants and then adds the literal pin tests; neither E1-d PR merges, and no Epic 2-7 story starts, before 1.9f passes (every one of those stories lists `W2 gate` in its Depends line); the whole of W2 also waits on D1 if it is unanswered (Story 1.5) and on the owner's read in 1.9f (Wall-clock blockers) -> W2 E2/E3/E4 stories in parallel (each depends on 1.1, 1.5, 1.6; E3 on 1.2 incl. 1.2c) -> W3 E5 (needs 1.2c, 1.4) with E6 spike running alongside W2 -> W4 E6 conditional + E7 (7.5-7.7 may start in W2, see their Depends-on lines) -> W5 E8. About 5 waves; backtest tasks are the long pole inside each wave.
- **Overrun checkpoints, in CU (recomputed on the class tally above)**: spend is compared as CU (`in + 1.25 cache write + 0.1 cache read + 5 out`; when the harness gives only raw tokens, convert at the 12% mix and say so). **Comparison basis (repair round 6)**: every checkpoint below compares IMPLEMENTATION-RUN CU (worker runs only, no review/verify spend) against the UNVERIFIED CU column (E1 4,123k, E7 3,404k); verification spend (review, CI reruns) is tracked separately and compared against the verification increment (verified minus unverified: E1 3,093k, E7 2,554k) with the same 25% pause (E1 3,866k, E7 3,193k) and no hard stop of its own. The x1.75 "verified" figures are therefore never compared with the 1.5x hard stops, so the estimate alone cannot trip them (7,216k verified for E1 would exceed the 6,185k hard stop by construction if the bases were mixed). (0) Per `ESTIMATION.md`, at every story boundary: if cumulative CU is more than 25% over the table value for the stories completed, pause and report the delta and its cause (a wrong estimate or a real surprise); this is informational, not a cut. (1) **E1 hard stop**: the E1 class tally is 2,785k raw = 4,123k CU, so the earlier 1.5 x 1,710k = 2,565k raw tripwire sat below the tally itself and would have tripped on estimate error alone. The hard stop is now 1.5 x 4,123k = 6,185k CU (about 4,179k raw): if E1 exceeds it, STOP and re-slice the remaining E1 PRs and re-baseline the classes before any W2 story starts; the 25% pause point is 5,154k CU. After the first ported checker (E2), recalibrate the S/M bands. When E1 is merged run the dated RICE re-rank checkpoint (requirements "Why now", owner confirms or changes the Epic 2-8 order) using the Task 1.6b count only; **falsifier (a) is evaluated later, after the first ported checker's backtest record exists (Story 2.3, E2 merged), because (a) needs both the Task 1.6b count AND corpus FP data and none exists after E1** (a near-zero 1.6b count alone at the E1 point only labels transcript backtests "weak"); the owner makes any stop call (requirements "Falsifier"). (2) **E7**: after Task 7.3b, the E7 tasks done are 7.1 (350k) + 7.3 (240k) + 7.5 (110k) + 7.6 (370k) + 7.7 (520k) = 1,590k raw = 2,353k CU; the pause point is 2,941k CU and the hard stop (re-slice 7.4 before it starts) is 3,530k CU. (3) **Effort delta if 7.4 does not run** (Task 7.3b gate fails): Story 7.4 is 630k raw (932k CU, 1,631k verified: 7.4a 130 + 7.4b 130 + 7.4c 55 + 7.4d 130 + 7.4e 130 + 7.4f 55) replaced by one XS Planned-row task (25k), so E7 drops by 605k raw (about 895k CU, about 1,567k verified) to 1,695k raw, and `lcom`/`god-class`/`extract-superclass` end `Planned (needs approval)`. (4) **E6 spike**: 315k raw (466k CU) by the plan's own classes (the earlier "about 150k" figure in this plan and ADR-004 was wrong); the GO payload adds 795k raw (1,177k CU).
- **Merge order vs waves**: waves describe parallel agent work; merging is serial in epic order (see "Delivery: one PR per epic"). Later-wave branches rebase onto `master` after their predecessor merges.
- **Sequencing for risk**: E1 gates first (they unblock most checks); the E6 spike starts in W2 so the go/no-go is known before E6 conditional work is scheduled.

## Delivery: one PR per epic

Replaces the earlier "one draft PR" (pre-mortem #1: a ~12M CU branch would go stale and be unreviewable). Rules:

- Each epic merges to `master` as its own PR, in epic order. Every PR opens with `gh pr create --draft` (CLAUDE.md) and is marked ready only on the owner's go-ahead.
- **Cap**: no PR over ~1.5k changed lines of code and tests (`git diff --shortstat master...HEAD`, excluding `docs/` and `docs/backtest-triage/*.jsonl` shards, which are reported separately). Over the cap, split at a story boundary or at a refactor-first/spec-extraction boundary; each slice must be independently mergeable.
- **Guard green at every PR**: `cargo test rust_parity`, `make ready`, `scripts/check-node-kind-completeness.sh`, and the whole-registry diff gate (Task 1.6d) with its expected-diff file for that PR. Partial progress is therefore always shippable.
- Each PR carries its own backtest records (DoD-P 6-9). The E1 1.5x overrun checkpoint is a hard stop before W2.
- Parity rows for a story flip in that story's PR; the guard's stale-row test forbids a row naming a sibling that has not landed.
- **W2 gate (one rule, referenced by every Epic 2-7 story's Depends line)**: no story of Epics 2-7 starts before Task 1.9f has passed and E1-d1 and E1-d2 have merged. The Depends lines, the dependency diagram, the critical path and this table all say the same thing; Epic 8 depends on the epics it audits and so inherits the gate.

| PR | Contents | Notes |
|---|---|---|
| E1-a | Stories 1.1, 1.5, 1.6 (incl. registry diff gate), 1.7 | Lands first: guard, seam, harness, budget, decision request. Everything after depends on it |
| E1-b | Story 1.2 incl. Tasks 1.2c-1.2e (params, provenance, cache stamp) | Whole-registry gate plus non-Go corpus repo; expected-diff lists Rust model flags only |
| E1-c | Stories 1.3, 1.4 (declarations, type relations, consumer audit) | Whole-registry gate; audit table committed |
| E1-d1 | Story 1.8 (runtime coverage signal, aggregated note formatter and dispatch record, hook path incl. `src/hook.rs`, opt-in discoverability, `kibitzer check enable`/`disable`, JSON output; strings behind provisional constants) | Needs the 1.5 tables and 1.7; whole-registry gate with an empty expected diff for finding output (only `list_checks`/`run_checks` notes change); split from E1-d2 at the 1.8/1.9 boundary to stay under the ~1.5k-line cap |
| E1-d2 | Story 1.9 (message vocabulary, `kibitzer explain`, `report_false_positive`, reporting guidance, promotion marker, Task 1.9f wording gate and literal pin tests) | Needs E1-d1; the pre-existing checks' finding text is exempt (DoD-P 11) so the whole-registry diff for finding output stays empty; **cannot merge until Task 1.9f passes, and 1.9f spans both PRs** (it reads the formatter from E1-d1 and the explain/report/suppress surfaces from E1-d2); its merge is the W2 gate. Story 1.7's Task 1.7b lands in E1-a (no longer "if not landed earlier") |
| Each epic PR | `owner review batch` in the PR description | FP spot-check lists and go-aheads for the epic in one message (Risk Control) |
| E2 | Stories 2.1-2.4 (split 2.1 spec extraction from 2.2-2.4 if over cap) | |
| E3-a / E3-b | Story 3.1 / Story 3.2 | |
| E4-a / E4-b / E4-c / E4-d | Stories 4.0+4.1 / 4.2 / 4.3 / 4.4 | Each sibling opt-in at first; 4.4 also gated by the non-Rust sentinel corpus |
| E5-a / E5-b | Task 5.1a-5.1c (refactor-first, cross-language gate) / rest of 5.1 and 5.2 | |
| E6-a / E6-b / E6-c | Spike report (code stays on a scratch branch) with 6.5 or 6.2-6.3 / 6.4 | GO/NO-GO decides which |
| E7-a ... E7-f | 7.1 / 7.3+7.4 / 7.5 / 7.6 / 7.7 / **7.2 (E7-f, last: Planned-row verification, per-epic issue refs, D6 approvals)** | Each slice within the cap; E7-f is its own PR so Story 7.2 is counted |

PR count by command after round 7: E1 5 (E1-a, b, c, d1, d2), E2 1, E3 2, E4 4, E5 2, E6 3, E7 6, E8 1 = 24 PR rows (round 6's 22 plus the E1-d split and E7-f).
| E8 | Stories 8.1-8.3 and the self-review of Story 8.4 | No giant final PR; E8 only closes out |


---

## Parity classification (target state, input to Task 1.5b)

Authoritative row source at implementation time is `default_checks()` plus the registry union (`checker::registry`, `architecture_checks::registry`, `architecture_checks::model_registry`/`lookup_model`, `declaration_checks::registry`); non-checker features go to `FEATURE_PARITY` (features.md counts 65, a grep tally; the runtime number overrides it and the guard catches drift). Names below are the real registered names; the `-rust` siblings are new.

| Class | Checks | Table / `Reach` |
|---|---|---|
| Supported today (default and non-default, thirteen rows with day-one fixtures) | default: `duplicate-code`, `duplicate-code-cross-file`, `rust-file-size`, `syntax-rules-rust` (its `replace-magic-literal` sub-rule gets its own assertion in the fixture, since ADR-005 and the requirements baseline name it), `comment-quality-rust`, `inline-ignore`; non-default structural checks: `duplicate-code-fuzzy`, `import-cycles`, `instability` (both VERIFIED firing on Rust, features 3.4), `layering`, `coupling`, `component-deps`, `dip-concrete-coupling` (INFERRED supported through the same import graph; Task 1.5f fixtures with a layer config in the `TempRepo` decide, and a row whose fixture does not fire becomes `Planned`) | defaults: `DEFAULT_PARITY` `Supported{ScopeGlob}`; structural: `NON_DEFAULT_PARITY` `Supported{ExtractorEmits("import_graph")}` |
| Supported by this plan: sibling checkers | new rows `file-complexity-rust` (E2, default only if it meets the ADR-006 rule), `primitive-obsession-rust` (3.2, same rule); **`error-context-rust`, `ignored-error-rust`, `lost-error-cause-rust`, `sentinel-return-rust` (E4) start opt-in** and are promoted only on passing data | `Supported{ScopeGlob}` in `DEFAULT_PARITY` when default; `NON_DEFAULT_PARITY` `Supported{OptIn(<own name>)}` when opt-in (the self-reference is intentional: the guard proves it is registered, absent from `default_checks()` and fires, ADR-002) |
| Go/Java entry served by a differently named Rust check | `file-complexity` -> `Sibling("file-complexity-rust")` or `OptIn(..)`, `primitive-obsession` -> `Sibling("primitive-obsession-rust")` or `OptIn(..)`; `go-error-context`/`java-error-context` -> `OptIn("error-context-rust")`, `java-lost-exception-cause` -> `OptIn("lost-error-cause-rust")`, `go-ignored-error`/`java-ignored-error` -> `OptIn("ignored-error-rust")`, the sentinel family -> `OptIn("sentinel-return-rust")` (all four error-idiom siblings start opt-in; `Sibling(..)` only after a promotion) | `DEFAULT_PARITY`, `Supported{Sibling}` (sibling default) or `Supported{OptIn}` (sibling opt-in, so the row never claims a default Rust user is served); the target must itself be `Supported` in either table and fire per `RUST_FIXTURES`; the final reach is set when the ship decision (ADR-006) is made |
| Supported by this plan: model checks | `parameter-object` (3.1, `ExtractorEmits("params")` + `is_test_code`/`in_trait_impl`), `pull-up-method` (5.1, `ExtractorEmits("trait_provenance")`), and in Epic 7 `lcom`, `god-class`, `extract-superclass` (`ExtractorEmits("field_accesses")`, gated by Task 7.3b) | `DEFAULT_PARITY` / `NON_DEFAULT_PARITY` by whether the check is default |
| Supported by this plan: MCP tools and commands (not checks) | `list_supertypes`/`list_subtypes` (Story 1.4/5.2, `Supported{ExtractorEmits("type_edges")}` with a `RUST_FIXTURES` entry; in E1-a they start `Planned("#<UMBRELLA_ISSUE>")` and flip to `Supported` in Task 1.4d), `hotspots` (Story 2.4; starts `Planned("#<UMBRELLA_ISSUE>")` and Task 2.4b flips it to `Supported{ExtractorEmits("complexity")}` with a `RUST_FIXTURES` entry running the hotspots ranking on a temp git repo) | `FEATURE_PARITY` (they are not in any checker registry; ADR-002 keys `DEFAULT_PARITY` strictly on `default_checks()` names) |
| Supported by this plan: syntax-rules sub-rules | `consolidate-conditional`/`remove-control-flag` (7.1) are rules inside `syntax-rules-rust` | same row as `syntax-rules-rust`, listed in doc |
| Non-default / config-driven | `content-rules`/`naming-rules` (1.3; `Planned(umbrella)` in E1-a, flipped by Task 1.3b) | `NON_DEFAULT_PARITY`, `Supported{ExtractorEmits("declarations")}` |
| NotApplicable (reason recorded) | `go-blank-imports` (`use x as _` is the required trait-import form), `go-type-switch-density`/`-clustering` (exhaustive `match`), `introduce-special-case` (`Option` combinators are the special case), `go-encapsulate-collection` (borrow checker), `java-swallowed-interrupt`, `remove-subclass`, `collapse-hierarchy`, `push-down-field`, `pull-up-constructor-body`, `pull-up-field` (no inheritance/fields on traits), `unreferenced-private-symbol` (rustc `dead_code`), `go-package-focus` (Go build-cost-specific), **`push-down-method`** (trait methods cannot be pushed down, features 3.3; stays N/A unless Story 6.4's measured-count gate passes), markdown/prose/claude-skill checks (non-code) | `DEFAULT_PARITY` / `NON_DEFAULT_PARITY` per whether the check is default |
| Deferral dispositions: see the table below | every item the research tagged GAP-DEFER | `NON_DEFAULT_PARITY` / `FEATURE_PARITY` / `DEFAULT_PARITY` per the owning table |

### Deferral dispositions (Owner decision D6)

The first draft left 14 checks `Planned`. The owner default is full scope, so each was re-examined for feasibility once the Epic 1 gates (params, `type_edges`, trait provenance, textual `self.` scan) exist. State per item (Implement = a story below; Planned (needs approval) = a `Planned` row that stays flagged `unapproved` until the owner approves it in D6):

| Item | Disposition | Reason |
|---|---|---|
| `go-package-size` (registered default entry, `config.rs:1005`, `whole_repo_check("go-package-size", "package-size")`; the engine `package-size` in `architecture_checks.rs:323` filters to `.go`) | **Implement** (Story 7.5, new sibling `package-size-rust`; the Go row keeps its name `go-package-size`) | `graph.file_packages` already maps `.rs` files to module keys (features 3.3); the engine is `.go`-bound, so a sibling is required, not conditional |
| `test-no-assertion-go`/`-python`/`-kotlin` (registered per-language names, `config.rs:847-849`; the `test-no-assertion-*` glob is expanded to these in the guard) | **Implement** (Story 7.6, `test-no-assertion-rust`, opt-in; `TestNoAssertionChecker::name_for(Language)` gains a Rust arm) | `src/test_code/rust.rs` already models Rust test fns (features 3.1) |
| `go-table-driven-test-candidate` | **Implement** (Story 7.6, opt-in) | per-file tree check over `#[test] fn` bodies; same test-code infra |
| `split-loop-go` (registered checker name, `src/checkers/split_loop.rs:20`; registered but not in `default_checks()`) | **Implement** (Story 7.7, `split-loop-rust`, opt-in) | per-file tree checker (`src/checkers/split_loop.rs`), Spec extraction as in ADR-001; rarer in iterator-heavy Rust, so expect opt-in |
| `go-bulk-fetch-linear-scan` | **Implement** (Story 7.7, `bulk-fetch-linear-scan-rust`, opt-in) | per-file; naming heuristics (`list_`, `all`, `get_all`, `find_all`) plus `.iter().find(..)`; FP medium-high so opt-in |
| `lcom` | **Implement** (Story 7.4), gated by Task 7.3b | needs field accesses; the textual `self.<field>` scan (Task 7.3a) supplies them; if measured recall fails the gate, falls back to Planned (needs approval) |
| `god-class` | **Implement** (Story 7.4), same gate | WMC from the Rust `ComplexitySpec` (Story 2.1/2.2), ATFD from Task 7.3a field accesses |
| `extract-superclass` | **Implement** (Story 7.4), same gate, opt-in | method-set overlap plus field accesses; features rates value low (composition), so opt-in |
| `go-encapsulate-variable` | **Planned (needs approval)** | readers/writers of a `static` need name resolution across files, not just `self.` text; `pub static mut` is already compiler-gated; rare (features 3.3) |
| `feature-envy` | **Planned (needs approval)** | needs call edges plus field accesses; flips to a story only if E6 is GO |
| `isp-fat-interface` | **Planned (needs approval)** | needs call edges to consumers; flips to a story only if E6 is GO |
| `single-call-site-delegation` | **Planned (needs approval)** | blocked on call edges and `is_pure_delegation`; flips only if E6 is GO (see also issue #117) |
| `remove-middle-man` | **Planned (needs approval)** | blocked on call graph and relation edges; flips only if E6 is GO |
| `remove-setting-method` | **Planned (needs approval)** | needs `call_edges`; Rust setters are idiomatic for builders (features 3.4) |
| `affected`, split/refactor ops | **Planned (needs approval)** | `FEATURE_PARITY`; own features (`cargo test -p` analogue; module-split is mutation, features section 4) |
| `list_callers`/`list_callees` | decided by Story 6.1 (D3) | `FEATURE_PARITY` |
| `unwrap`/`expect` context (requirements In Scope example) | **N/A, documented** | Rust-specific with no counterpart in another language, so requirements Out of Scope applies (clippy `unwrap_used` territory) unless Task 4.1a0's transcript count confirms occurrences; the count and date go in `docs/rust-parity.md` |

Of the 14 originally `Planned` checks, 8 become stories (the checkers in Epic 7) and 6 stay `Planned (needs approval)`. The success metric is not reworded downward: a gap ends as `Planned` only with an issue ref AND the owner's recorded approval (requirements.md, amended).

## Dependency Visualization

```
E1 Foundation
 1.1 test infra + rust_syntax.rs (RustProdContext) ─┬───────────────────────────┐
 1.2 params ──► 1.2c SymbolNode flags + trait provenance ──┬──────────┐        │
 1.3 declarations                                          │          │        │
 1.4 type relations (needs 1.1, 1.2c) ─────────────────────┼──────┐   │        │
 1.5 seam + guard (+1.5e decision request, umbrella issue) ┬───┐   │      │   │        │
 1.6 backtest harness + 1.6d registry-diff gate ───┼───┼─┐ │      │   │        │
 1.7 timing budget ────────────────────────────────┼───┼─┼─┤      │   │        │
                                                    ▼   ▼ ▼ ▼      ▼   ▼        │
        E2 complexity   E3 params(1.2,1.2c)   E4 errors   E5 traits(1.2,1.2c,1.4)│
        (1.1,1.5,1.6,1.7;    (1.1,1.5,1.6d,1.7,   (4.0,1.5,1.6,1.7,                │
         2.2 adds 1.9a)       1.9a)                 and 4.1-4.4 add 1.8,1.9a)       │
        [stories that register a checker (2.2, 3.x, 4.x, 5.1, 6.2+, 7.1, 7.5-7.7) need 1.9a (vocabulary corpus); 4.1-4.4 also need 1.8 (opt-in enablement path); shared-engine stories need 1.6d]
              │                                    │                             │
              └─> 2.4 hotspots                     │     6.1 SPIKE (after 1.1,1.4; parallel with E2-E4)
                                                   │            │ go/no-go (owner)
                                                   │      ┌─────┴─────┐
                                                   │   GO ▼           ▼ NO-GO
                                                   │  6.2 -> 6.3,6.4(gated)  6.5 Planned rows
                                                   ▼
 1.8/1.9 coverage signal + message vocabulary (need 1.5 incl. 1.5f, and 1.7; 1.9a creates rust_errors.rs; 1.9f needs 1.8b,1.8c,1.8e,1.8f,1.8g,1.9c,1.9e,1.9g and is the W2 GATE: E1-d2 does not merge and no Epic 2-7 story starts before it passes; land as E1-d1 + E1-d2 before E2)
 W2 gate (1.9f passed, E1-d1 + E1-d2 merged) ──► EVERY story of E2-E7 (each Depends line says `W2 gate`)
 D1 (owner `gh` approval) -> 1.5b -> Story 1.5 -> ALL of W2 (a D1 stall idles the whole wave)
 Edges carried by the story Depends-on lines and omitted above for width: 1.2c->1.4->6.1; 1.6a->1.7->1.8; 1.1->1.5f->1.8/1.9a->E2+; 1.7b->1.2c, 7.3 (Story 1.2 cites 1.7b: the `accesses_self` scan runs under the caps; 1.7b lands in E1-a, before E1-b)
                      E7 deferred tier (7.1 needs 1.1,1.5,1.6,1.6d,1.7; 7.3 needs 1.2c,1.6d,1.7b (7.3c audit before 7.3b gate); 7.4 needs 7.3 incl. 7.3b and 2.1/2.2;
                                        7.5-7.7 need 1.1,1.5,1.6,1.6d,1.7,1.9a and the W2 gate (they are independent of 7.3/7.4, so they start as soon as the gate opens);
                                        7.2 (PR E7-f) needs E6 go/no-go, 7.3b, 7.4-7.7 and verifies rows last)
                                                   ▼
                      E8 close-out (strict guard already on, docs, perf re-aggregate, self-review)
 Delivery: each epic (or slice) above is its own PR merged to master in order; the guard is green at every merge.
```

---

## Phase 1: Foundation

### Epic 1: Shared gates and scaffolding
**Goal**: Land every shared prerequisite once so each checker story is only its own logic. Delivered as five PRs (E1-a guard/harness, E1-b params/provenance/cache, E1-c declarations/type relations, E1-d1 runtime coverage signal, E1-d2 message vocabulary and the wording gate; see "Delivery: one PR per epic"), each guard-green and each running the whole-registry diff gate (Task 1.6d).

#### Story 1.1: Rust test helper and production-code context
**Depends on**: none (root story).
**As a** checker author, **I want** `check_rust_source` and a robust `RustProdContext`, **so that** every Rust check skips test/generated code the same way and fixtures are one line.
**Acceptance Criteria**:
- `check_rust_source(checker, src)` exists beside the other `check_*_source` wrappers.
  - *Given* any registered checker such as `rust-file-size` and a 600-line `.rs` source string, *When* `check_rust_source` runs it, *Then* it returns the same findings as `check_source_as(Language::Rust, ..)`.
- `RustProdContext` treats `cfg(all(test, feature="x"))` as test, `cfg(any(test, unix))` as production.
  - *Given* source `#[cfg(all(test, feature = "x"))] mod t { fn f() { 1000; } }`, *When* `is_production(node_of_1000)` is called, *Then* it returns false.
  - *Given* `#[cfg(any(test, unix))] fn g() {}`, *When* called on `g`'s body, *Then* it returns true.
- Path and marker exclusion.
  - *Given* paths `crates/a/tests/it.rs`, `crates/a/benches/b.rs`, `examples/e.rs`, `build.rs`, *When* `is_production_path` runs, *Then* all four are false; `crates/a/src/lib.rs` is true.
  - *Given* a file whose line 1 is `// This file is @generated by prost-build.`, *When* `is_generated_rust` runs, *Then* it returns true.
- The module is a leaf: `src/rust_syntax.rs` imports nothing from `checkers` or `arch_model` (checked by a `use` audit in the task), so `symbol_extract.rs` and checkers can both import it.
**Files**: `src/test_support.rs`, `src/rust_syntax.rs` (new, leaf), `src/main.rs`/`src/lib.rs` (mod decl), `src/checkers/magic_literal_context.rs`, `src/checkers/file_size.rs`, `scripts/check-node-kind-completeness.sh` (add file to list)

##### Task 1.1a: `check_rust_source` wrapper (XS)
- Add 3-line wrapper delegating to `check_source_as(Language::Rust, ..)`; one test.
- Files: `src/test_support.rs`

##### Task 1.1b: `rust_syntax.rs` leaf predicate (S)
- Extract the cfg(test) walk from `magic_literal_context.rs:54-170` into `src/rust_syntax.rs` using `RustKind` variants; widen to `cfg(all(test, ..))`, `#![cfg(test)]`, `#[test]` fns outside a cfg module; add `is_production_path` (`tests/`, `benches/`, `examples/`, `build.rs`) and `is_generated_rust` (`@generated`, `automatically generated`, existing `Code generated` header; `file_size::is_generated` re-uses it). `magic_literal_context.rs` re-uses it; its existing tests stay green (ADR-005). Run `scripts/check-node-kind-completeness.sh`.
- Files: `src/rust_syntax.rs`, `src/checkers/magic_literal_context.rs`, `src/checkers/file_size.rs`, `scripts/check-node-kind-completeness.sh`

##### Task 1.1c: Node-kind probe helper (XS)
- Add `assert_kinds_present(src, &[kinds])` test helper that parses with tree-sitter-rust and fails listing missing kinds; used only for kinds `RustKind` lacks (DoD-P step 2).
- Files: `src/test_support.rs`

#### Story 1.2: `SymbolNode::params` and trait/test provenance for Rust
**Depends on**: 1.1 (Task 1.2c), 1.6a (Task 1.2e), 1.6d (Task 1.2c's gate run), 1.7b (Task 1.2c's `accesses_self` textual scan runs under the robustness caps, DoD-P 13; 1.7b lands in E1-a).
**As a** `parameter-object`/`pull-up-method` maintainer, **I want** Rust params and impl/test provenance on symbols, **so that** model-level checks (which have no tree) can see Rust functions and skip test code and trait-fixed signatures.
**Acceptance Criteria**:
- Rust arm in `extract_params` skips `self_parameter`, handles pattern params, returns normalized type text.
  - *Given* `fn f(&self, cfg: &'a Config, (a, b): (i32, i32), mut n: u32)`, *When* `extract_params` runs, *Then* it returns `[("cfg","&Config"), ("<pattern#1>","(i32, i32)"), ("n","u32")]` (a per-position unique placeholder, so unrelated pattern params never group by name; pattern params are excluded from `parameter-object` groups) and does not panic.
- Lifetimes do not split identical groups.
  - *Given* `fn a(f: &mut Formatter<'_>)` and `fn b(f: &mut Formatter<'x>)`, *When* params are compared, *Then* the two `NormalizedType`s are equal.
- Provenance is populated at extraction.
  - *Given* `#[cfg(test)] mod t { fn helper(a: u8, b: u8) {} } impl Display for X { fn fmt(&self, f: &mut Formatter) -> fmt::Result { Ok(()) } } trait T { fn d(&self) { } }`, *When* the model is built, *Then* `helper.is_test_code == true`; `X::fmt.in_trait_impl == true` and `via_trait == Some("Display")`; `d` has `in_trait_default == true` and kind `Function` with parent `T` (not `Method`).
  - *Given* `impl X { fn id(&self) -> u32 { self.id } fn k() -> u8 { 1 } }`, *Then* `id.accesses_self == true`, `k.accesses_self == false`.
- Old caches still load and are then discarded (tested, Task 1.2e): *Given* a model cache built by the baseline binary (old schema; a Rust+Go fixture repo, cache dir shared with head), *When* the head binary loads it, *Then* it deserializes (`#[serde(default)]`), the cache-schema stamp mismatch discards it, the model is rebuilt, and the rebuilt Rust model carries the new fields (no stale Rust model survives an upgrade).
- Whole-registry diff gate (Task 1.6d) passes with an expected-diff list naming only the Rust-enabled checks (`parameter-object` stays unchanged until Story 3.1 flips it); any other diff across ripgrep, servo, deno blocks the story, and a JVM/TS corpus repo shows identical findings.
**Files**: `src/symbol_extract.rs`, `src/arch_model.rs`, `src/cache.rs`, `src/hierarchy_checks.rs` (`is_ignorable_file`), `src/parameter_object.rs` (filter)

##### Task 1.2a: `extract_params` Rust arm (S)
- Walk `parameters`: `parameter` (pattern, type), skip `self_parameter`, non-identifier patterns get a per-position placeholder and are excluded from groups; closures excluded.
- Files: `src/symbol_extract.rs`

##### Task 1.2b: Lifetime normalization + tests (S)
- Strip lifetimes from type text; tests for `impl Trait`, `dyn Trait`, generics, references.
- Files: `src/symbol_extract.rs`

##### Task 1.2c: `SymbolNode` provenance fields (M)
- Add `#[serde(default)]` fields to `SymbolNode` (`src/arch_model.rs:67`): `in_trait_impl: bool`, `is_test_code: bool` (from `RustProdContext`, cfg(test) and `#[test]`), `via_trait: Option<String>`, `in_trait_default: bool`, `accesses_self: bool` (textual `self.`/`Self::` scan of the body, because `field_access_supports` is Go-only; the textual rule is the documented accessor/field exclusion for Rust `pull-up-method`). Trait default methods are `Function` symbols under the trait (no `impl_item` ancestor), and `function_signature_item` declarations produce no symbol; `pull-up-method` answers "trait already has a default for `name`" from an `in_trait_default` symbol of that name under the trait, and a declared-but-undefaulted `fn name(&self);` is the positive case, so no separate declared-names field exists (the earlier `declared_method_names` had no consumer and is dropped). Compute `is_test_code`/`accesses_self` once per file during extraction, with a unit benchmark on a servo-sized file before this task merges (pre-mortem #4). Bump the cache-schema stamp (cache keyed only on crate version today, `cache.rs:105,127`).
- Run the whole-registry diff gate (Task 1.6d) and a non-Go corpus repo (DoD-P 7d, 7f); the committed expected-diff file lists only the Rust-enabled checks.
- Make `hierarchy_checks::is_ignorable_file`/`methods_of` (`hierarchy_checks.rs:55`) and `parameter_object.rs` consume `is_test_code`; `methods_of` stays Go-compatible but exposes `via_trait` so inherent and trait-impl methods of one type are not merged blindly (Display `fmt` vs Debug `fmt`).
- Depends on 1.1 (leaf predicate).
- Files: `src/arch_model.rs`, `src/symbol_extract.rs`, `src/cache.rs`, `src/hierarchy_checks.rs`, `src/parameter_object.rs`

##### Task 1.2d: Provenance fixtures (S)
- Fixtures above plus: two `impl` blocks for one type (merge case), `impl Display for A` and `impl Debug for B` with identical `fmt` bodies, derive (no symbol), macro-generated impl.
- Files: `src/symbol_extract.rs` (tests)

##### Task 1.2e: Old-schema cache discard test (S)
- Build the model cache with the baseline-worktree binary (old schema) on a small Rust+Go fixture repo, then run the head binary against the same cache dir; assert the stamp mismatch discards the cache, the rebuilt model has the new Rust fields, and Go symbols are unchanged. Also a `cache.rs` unit test for stamp mismatch. Depends on 1.2c and Task 1.6a (baseline worktree script).
- Files: `src/cache.rs` (tests), `scripts/rust-backtest.sh` (reuse)

#### Story 1.3: Rust `declarations.rs` arm; content-rules / naming-rules
**Depends on**: 1.1 (typed kinds and the node-kind gate list), 1.5 (the two rows it flips).
**As a** user with declaration rules, **I want** them to apply to `.rs`, **so that** config-driven rules work on every language.
**Acceptance Criteria**:
- `build()` maps `struct_item`->Struct, `enum_item`->Enum, `trait_item`->Interface, top-level `function_item`->Function.
  - *Given* `pub struct UserId(u64); trait Repo {} fn main() {}`, *When* `declarations::build(Rust, ..)` runs, *Then* it yields `[Struct UserId, Interface Repo, Function main]`.
- A naming rule fires on a Rust declaration.
  - *Given* a `naming-rules` config forbidding the suffix `Manager` and `pub struct CacheManager;`, *When* the declaration checker runs, *Then* one finding names `CacheManager`.
**Files**: `src/declarations.rs`, `src/architecture_checks.rs` (tests only), `docs/` (rule docs mention)
- Parity rows: `content-rules`/`naming-rules` are `NON_DEFAULT_PARITY` `Supported{ExtractorEmits("declarations")}` once this story lands; in PR E1-a (Task 1.5b) they are `Planned("#<UMBRELLA_ISSUE>")` (Planned(umbrella)), and Task 1.3b flips them to `Supported` together with their `RUST_FIXTURES` entries.

##### Task 1.3a: Fix stale comment and `allow(dead_code)`, add arm (S)
- `declarations::build` has live callers (`src/main.rs:936`, `src/check.rs:1291`, `src/check.rs:1405`, VERIFIED), so the "No Rust arm yet" comment (`declarations.rs:116-123`) and the `#[allow(dead_code)]` attrs (`:43,58,71,82`) are stale and `content-rules`/`naming-rules` silently skip `.rs` today. Fix the comment, remove the stale attrs, add `build_rust_declarations` modeled on `build_kotlin_declarations` using `RustKind`; `declarations.rs` is one of the node-kind-gate files (run `scripts/check-node-kind-completeness.sh`).
- Files: `src/declarations.rs`

##### Task 1.3b: Rule fixtures + node-kind probe (S)
- Positive and negative (macro-generated struct, `#[cfg(test)]` struct) fixtures through `content-rules`/`naming-rules`; flip the two parity rows from `Planned(umbrella)` to `Supported{ExtractorEmits("declarations")}` with `RUST_FIXTURES` entries.
- Files: `src/declarations.rs`, `src/rust_parity.rs`

#### Story 1.4: Rust type relations (traits)
**As a** user of `list_supertypes`/`list_subtypes`, **I want** Rust trait edges, **so that** relation-based tooling works on Rust (ADR-003).
**Acceptance Criteria**:
- `impl Trait for Type` produces an `Implements` edge; external types are dropped silently.
  - *Given* `trait Repo {} struct Db; impl Repo for Db {} impl Repo for Vec<u8> {}`, *When* the model is built, *Then* `type_edges` has exactly `Db -> Repo (Implements, resolved)` and nothing for `Vec<u8>`.
- Supertraits produce Interface-to-Interface `Extends`.
  - *Given* `trait A {} trait B {} trait C: A + B {}`, *When* the model is built, *Then* edges `C -> A` and `C -> B` of kind `Extends` exist.
- Hierarchy checks stay inert on Rust (regression test, no per-check allow-list).
  - *Given* the same model, *When* `remove-subclass`, `collapse-hierarchy`, `push-down-field`, `pull-up-field`, `pull-up-constructor-body` run, *Then* they report zero findings because `resolved_extends` only keeps edges between `SymbolKind::Type` symbols (`hierarchy_checks.rs:18`).
- Every other `type_edges` consumer is audited.
  - *Given* the consumer list (`middle_man.rs`, `isp_fat_interface.rs`, `feature_envy.rs`, `god_class.rs`, `extract_class.rs`, `extract_superclass.rs`, `lsp.rs`, `arch_export.rs`, `arch_diagram.rs`, `mcp.rs`, `go_package_focus.rs`, `split_sim/refs.rs`, `single_call_site_delegation.rs`), *When* each runs on the Story 1.4 fixtures, *Then* the audit table in `docs/rust-parity.md` records "fires / inert / allow-listed" per consumer and any that would begin firing on Rust is explicitly allow-listed; `arch_export`/`arch_diagram` golden outputs are unchanged for Go and checked for Rust.
- Recall caveat is stated: resolution is same-package then globally unique (`arch_model.rs:802`), so cross-module traits with colliding bare names stay unresolved; the measured resolved fraction is recorded in Task 5.2a.
- The pinned test at `symbol_extract.rs:3172` is updated.
  - *Given* the updated test, *When* `type_relation_supports(Language::Rust)` is asserted, *Then* it is true and `Python` stays false.
- Whole-registry diff gate (Task 1.6d): *Given* baseline (parent commit, isolated cache) and head, *When* every registered checker plus `architecture_assessment` runs on ripgrep, servo and deno, *Then* the only diffs are those in the committed expected-diff list (type-edge-bearing output such as `arch_export`/`arch_diagram` for Rust, and nothing from a check classed `Planned`); a JVM/TS corpus repo is identical.
- Parity: `list_supertypes`/`list_subtypes` get a `FEATURE_PARITY` row `Supported{ExtractorEmits("type_edges")}` with a `RUST_FIXTURES` entry (MCP tools are not checks, so never `DEFAULT_PARITY`). **Row timing**: in PR E1-a (Task 1.5b) these rows land as `Planned("#<UMBRELLA_ISSUE>")` (Planned(umbrella)), because the behavior lands here in E1-c; Task 1.4d flips them to `Supported` in the same commit that adds the `RUST_FIXTURES` entry, so the guard never claims support that does not fire yet.
**Depends on**: 1.1, 1.2c, 1.5 (the rows), 1.6d (gate).
**Files**: `src/symbol_extract.rs`, `src/arch_model.rs`, `src/rust_parity.rs`, `src/hierarchy_checks.rs` (test only), `src/single_call_site_delegation.rs`, `src/isp_fat_interface.rs` (allow-list only if audit requires), `src/mcp.rs` (test), `docs/rust-parity.md`

##### Task 1.4a: `impl ... for` -> Implements (S)
- Rust arm in `type_relation_supports` and `walk_type_relations`; read `impl_item.trait` (`type_identifier | scoped_type_identifier | generic_type`) and `.type`; `kind_hint = Some(Implements)`; skip test impls via `RustProdContext`; blanket `impl<T: B> A for T` dropped (unmodeled `from`). Depends on 1.1, 1.2c.
- Files: `src/symbol_extract.rs`

##### Task 1.4b: Supertraits -> Extends (S)
- `trait_item.bounds` (`trait_bounds`) -> `Extends` between traits; lifetimes and `?Sized` bounds ignored.
- Files: `src/symbol_extract.rs`

##### Task 1.4c: Audit `Implements`/`type_edges` consumers (M, audit-only: no consumer file is edited)
- Replaces the earlier per-check allow-list (redundant, architecture-review concern). Audit each of the ~13 consumers listed in the AC by running it on the Story 1.4 Rust fixtures; the output is the audit table (fires / inert / needs allow-list per consumer) committed to `docs/rust-parity.md`, plus the regression test that the five Type-to-Type checks stay silent. Edits to consumers are Task 1.4e, so this task touches at most three files and the audit read set (consumers) is read-only. This moves the old Task 6.3b evaluation up to E1.
- Files: `docs/rust-parity.md` (audit table), `src/hierarchy_checks.rs` (test only), `src/rust_parity.rs` (audit-table doc test)

##### Task 1.4e: Allow-lists for flagged consumers, pinned-test update, gate run (S)
- For each consumer the Task 1.4c table marks "needs allow-list" (`single_call_site_delegation.rs:63-85` and `isp_fat_interface.rs` are the known candidates; expect at most three consumers, and if the audit flags more, split the extra ones into a follow-up task at the PR boundary rather than widening this one), add the allow-list entry; update the pinned test at `symbol_extract.rs:3172`; run the whole-registry diff gate (Task 1.6d) with its committed expected-diff list. Depends on 1.4c.
- Files: `src/symbol_extract.rs` (pinned test), `src/single_call_site_delegation.rs`, `src/isp_fat_interface.rs` (only the flagged ones), `docs/rust-parity-expected-diff/`

##### Task 1.4d: MCP tool test (XS)
- `list_supertypes`/`list_subtypes` return the Rust edges from the two fixtures; update tool description if it names languages; flip the `FEATURE_PARITY` rows for `list_supertypes`/`list_subtypes` from `Planned(umbrella)` (set in E1-a by Task 1.5b) to `Supported{ExtractorEmits("type_edges")}` and add their `RUST_FIXTURES` entries (consistency B1).
- Files: `src/mcp.rs`, `src/rust_parity.rs`

#### Story 1.5: `rust_checks()` seam, parity guard, owner decision request
**Depends on**: 1.1 (Task 1.5f); owner decision D1 gates Task 1.5b (umbrella issue).
**As a** maintainer, **I want** a table and tests that fail when any registered check has no Rust classification or a `Supported` row that never fires, **so that** Rust parity cannot silently regress (ADR-002).
**Acceptance Criteria**:
- Every `default_checks()` name has exactly one row in `DEFAULT_PARITY`.
  - *Given* a new default check named `foo-check` with no row, *When* `cargo test rust_parity` runs, *Then* it fails with a message naming `foo-check` and "classify it as Supported/NotApplicable/Planned".
- Stale rows fail in both tables.
  - *Given* a row `go-blank-imports-old` not in `default_checks()`, *When* tests run, *Then* they fail naming it; a `NON_DEFAULT_PARITY` row not in the registry union also fails. The union is one test helper over ALL FOUR registries: `checker::registry` (`checker.rs:270`), `architecture_checks::registry` (`architecture_checks.rs:74`, six structural checkers), `architecture_checks::model_registry`/`lookup_model` (`:740-753`), and `declaration_checks::registry` (`declaration_checks.rs:34`). `test-no-assertion-*` rows are expanded to `-go`/`-python`/`-kotlin` names first.
  - *Given* a `NON_DEFAULT_PARITY` row `god-class` (an `ArchModelChecker` found only via `lookup_model`), *Then* the stale test passes; likewise `lcom`, `content-rules`.
  - *Given* a `FEATURE_PARITY` row `affected`, `list_callers` or a split op (not checkers), *Then* it is exempt from the stale test but still fails on an empty reason or a `Planned` without `#NNN`.
- `NotApplicable` needs a real reason; `Planned` needs an issue ref.
  - *Given* `NotApplicable("")` or `Planned("later")`, *When* tests run, *Then* they fail (empty reason / no `#NNN`).
- Each `Supported` row proves reachability by its `Reach` variant.
  - *Given* `primitive-obsession` (scope `**/*.go`) marked `Supported{ScopeGlob}`, *When* tests run, *Then* they fail citing scope; marked `Supported{Sibling("primitive-obsession-rust")}` it passes only if that sibling is registered, itself `Supported`, and scoped to `**/*.rs`.
  - *Given* `parameter-object` marked `ExtractorEmits("params")`, *When* tests run on a Rust fixture, *Then* `params` is non-empty, else fail.
  - *Given* `OptIn("x")` where `x` is in `default_checks()`, *Then* fail.
- Each `Supported` row fires on Rust.
  - *Given* a `Supported` row with no entry in `RUST_FIXTURES`, or whose fixture returns 0 findings, *When* tests run, *Then* they fail naming the row.
  - *Given* the thirteen day-one rows (`duplicate-code`, `duplicate-code-cross-file`, `duplicate-code-fuzzy`, `rust-file-size`, `syntax-rules-rust` including its `replace-magic-literal` sub-rule, `comment-quality-rust`, `inline-ignore`, `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`), *When* tests run, *Then* each has a fixture authored in Task 1.5f, so the guard does not fail on its first run and no row starts falsely `Planned` (a row whose fixture does not fire is reclassified, not left claiming support).
  - *Given* a model or whole-repo check (`parameter-object`, `duplicate-code-cross-file`), *Then* its fixture runs through the `TempRepo` harness (temp repo, model build, registry entry), not `check_rust_source`.
- Opt-in siblings stay honest.
  - *Given* `go-ignored-error` whose Rust sibling `ignored-error-rust` is registered but not in `default_checks()`, *Then* the row must be `Supported{OptIn(..)}` (not `Sibling`) and `docs/rust-parity.md` carries the note; `Sibling(n)` lookup searches both tables.
- Doc cannot drift.
  - *Given* `docs/rust-parity.md` missing the row `file-complexity-rust`, *When* tests run, *Then* they fail.
- No `#TBD` placeholders exist from the start; every `Planned` row carries a real `#NNN`: the single `UMBRELLA_ISSUE` const until per-epic issues exist (Task 1.5e, Story 7.2). The guard accepts only a real issue number in that const.
- Every `Planned` row flagged "needs approval" in the Deferral dispositions table carries an `approved: bool` in the doc matrix; Story 7.2 fails while any is unapproved.
**Files**: `src/rust_parity.rs` (new), `src/config.rs`, `src/main.rs` or `src/lib.rs` (mod), `docs/rust-parity.md` (new), `src/inline_ignores/anchor_tests.rs` (fixtures/exemptions for new siblings)

##### Task 1.5a: `rust_checks()` seam (XS)
- Add empty `rust_checks()` returning `Vec<Check>` and chain it in `default_checks()`; test that it is chained and that `default_checks_ids_are_unique` covers it. Add a config test pattern for sibling `disabled` independence (used by every sibling story).
- Files: `src/config.rs`

##### Task 1.5b: `DEFAULT_PARITY` / `NON_DEFAULT_PARITY` tables + `Reach` (M)
- Derive the real list from `default_checks()` and the registry union (all four registries) at test time (runtime count overrides the doc's 65); write all rows per the classification table into the three tables (`DEFAULT_PARITY`, `NON_DEFAULT_PARITY`, `FEATURE_PARITY`; `affected`, split/refactor ops, `list_callers`/`list_callees`, MCP tools go to `FEATURE_PARITY`); checks to be ported start `Planned("#<UMBRELLA_ISSUE>")` (the single umbrella from Task 1.5e), including `hotspots` and the Epic 7 checks until their stories land; the thirteen day-one rows follow the classification table; **`list_supertypes`/`list_subtypes` (behavior lands in Tasks 1.3/1.4 of E1-c) and `content-rules`/`naming-rules` (Story 1.3) land in E1-a as `Planned("#<UMBRELLA_ISSUE>")` (Planned(umbrella)) and flip to `Supported` in Tasks 1.4d and 1.3b respectively**, so the guard is green at the first PR; Go/Java entries served by siblings are `Supported{OptIn(..)}` (all four error-idiom siblings start opt-in) or `Supported{Sibling(..)}` (default siblings) only once the sibling lands. New sibling rows (`file-complexity-rust` etc.) are added in the story that registers the sibling, since the stale test fails a row not yet in `default_checks()`.
- Files: `src/rust_parity.rs`

##### Task 1.5c: Guard tests (S)
- Registry-union helper over all four registries; both-direction membership (default table vs `default_checks()`, non-default vs the union), `FEATURE_PARITY` exempt from the stale test but reason/issue-ref validated, an AC test that a `NON_DEFAULT_PARITY` row `god-class` passes the stale test, `Sibling` lookup across both tables, reason/issue-ref validation, one proof test per `Reach` variant, `RUST_FIXTURES` firing proof, doc-row consistency, unique-name check for siblings.
- Files: `src/rust_parity.rs`

##### Task 1.5d: `docs/rust-parity.md` (S)
- **Document structure (UX)**: the file opens with what a Rust user needs first, in this order: (1) "What you get by default" (the list of default-on Rust checks), (2) "Opt-in checks and how to enable them" (anchor `#opt-in`, the snippets of Task 1.8d and the `kibitzer check enable` command of Task 1.8e), (3) "How to suppress" (anchor `#suppress`: `kibitzer:ignore <rule> -- <why>`, the `disabled` list, the path-scoped disable for model-level checks per `docs/suppressing-checks.md`, and when to use `report_false_positive` instead, Task 1.9g), then a table of contents with stable anchors, then the matrix tables, the mapping table, the audit table, "What changed", and results. The test pins the anchors `#opt-in`, `#suppress` and `#what-changed` because tool output links to them.
- Matrix doc: one table per class (all three parity tables, plus a note on every `OptIn` row and on the model-check no-independent-disable exception), reasons copied from the consts, the `disabled` note for siblings, an owner-approval column for every `Planned (needs approval)` row, the `unwrap`/`expect` N/A note with its count, and the `type_edges` consumer audit table (Task 1.4c); link from `CLAUDE.md` catalog paragraph in Story 8.2. Also required (UX gaps): (i) the `status legend`, which is the ONE closed label set used by `docs/rust-parity.md`, `list_checks`, `kibitzer check list`, `kibitzer explain`, the summary counts and the JSON `status` field (text only, stable check-name prefix per row; constants in `src/rust_parity.rs`, Task 1.8a). **Eight labels, none carrying a reason or issue** (repair round 7, grammar in Story 1.8 policy item 10): `Supported`; `Supported (opt-in, enabled)`; `Opt-in (off by default)`; `Disabled (by config)`; `Not applicable for Rust`; `Planned`; `Planned-unapproved`; `Unmapped (no Rust parity record)`. The variable part is a separate parenthesised detail field (`(reason: <text>)` for N/A, `(see #N)` for Planned and Planned-unapproved, `(alias of <rust-name>)` for an alias row) followed by the closed suffix set in fixed order: `(new default in vX.Y.Z)`, `(not run: <reason>)` (only on `Supported`/`Supported (opt-in, enabled)`; reasons: `single-file mode`, `scope-excluded`, `no changed lines`, `model build failed`, `time cap`), `(enable: <command>)` (only on `Opt-in (off by default)`). No other label or suffix string may be printed anywhere (output-contract test, Task 1.8f); the enum names `OptIn`/`Supported{OptIn}` are internal and never shown. A test (Task 1.9f pin tests) parses the doc's legend table and asserts it equals the label, detail and suffix constants. The doc also carries one "last verified" date that the guard test compares to a const bumped on every table change; (ii) a **mapping table** "the check you know -> its Rust name -> default or opt-in" for every Go/Java check served by a sibling or by `ExtractorEmits` (for example `go-error-context` -> `error-context-rust`, opt-in; `parameter-object` -> same name, all languages); for an N/A check with no Rust name (for example `remove-subclass`) the Rust-name column reads `(no Rust equivalent)` and the reason column carries the user-facing explanation, and a "Walkthrough" section of the end-to-end developer flow (Story 1.9 AC) is added after "How to suppress"; (iii) an N/A **reason quality bar**: one user-facing sentence, names the Rust alternative (clippy lint, trait, borrow checker, `rustc` lint) when one exists, no kibitzer-internal jargon, enforced by a test (non-empty, <= 200 chars, contains no `TODO`/`#TBD`, starts with a capital letter); (iv) the model-level exception (cannot disable per language) with the `kibitzer:ignore` route; (v) the opt-in snippets section (Task 1.8d) and the "what changed" section (Task 1.9d).
- Files: `docs/rust-parity.md`

##### Task 1.5e: Owner decision request and umbrella issue (S) — sent first
- At the start of Epic 1, send the single decision request (plan section "Owner decision request", D1-D7) with the Deferral dispositions table (D6) attached, the recommended defaults, and the unanswered-item behavior. D1 asks for ONE `gh issue create` (umbrella `Rust check parity: tracking`); record its number as `UMBRELLA_ISSUE` in `src/rust_parity.rs`, which every day-one `Planned` row cites. If approval is not given, the owner names an existing issue (none of the four open issues, #138, #122, #117, #102, is a Rust-parity tracker, per `gh issue list`); the plan records the choice. Per-epic issues (E2-E7, one for `list_callers`/`list_callees`) are created later in Task 7.2a under the same approval. Record every answer in `docs/rust-parity.md`.
- Files: none (GitHub, message); number recorded in `src/rust_parity.rs`

##### Task 1.5f: Day-one `RUST_FIXTURES` and fixture harness (S)
- Author the Rust positive fixtures for the thirteen rows `Supported` from day one: `duplicate-code`, `duplicate-code-cross-file`, `duplicate-code-fuzzy`, `rust-file-size`, `syntax-rules-rust` (with a distinct assertion that the `replace-magic-literal` rule fires, ADR-005), `comment-quality-rust`, `inline-ignore`, and the structural checks `import-cycles` (2-module `use crate::` cycle, VERIFIED in features 3.4), `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling` (the last four need a layer/component config written by the `TempRepo` fixture; a fixture that cannot make its check fire reclassifies the row instead of claiming support). **Issue #102 caveat**: `duplicate-code` and `duplicate-code-cross-file` have an open false-positive bug on import/`use` blocks, which Rust `use` blocks will hit too; the fixtures for these two rows must duplicate real function bodies and must not rely on `use`-only duplication, or the guard would "prove" support through the bug; any Rust duplicate-code FP numbers are reported separately from #102 noise. **#102 watch**: at the start of this task run `gh issue view 102 --json state` and record the state in the task notes; if #102 is fixed before the fixtures land, the real-body fixtures stay valid unchanged and the "reported separately" caveat is dropped from the FP docs, and if it is still open the caveat stays until the Task 8.3b close-out re-checks it. Define the harness: per-file checks via `check_rust_source`; model and whole-repo checks (`duplicate-code-cross-file`, later `parameter-object`) via a `TempRepo(files)` helper that writes a temp repo, builds the model and runs the registry entry. Later stories add their own entries (DoD-P 3). Depends on 1.1, 1.5b.
- Files: `src/rust_parity.rs`, `src/test_support.rs`

##### Task 1.5g: Hard-coded check-name list sweep (XS)
- `grep` for hard-coded check-name lists (`SYNTAX_RULES_CHECKERS` near `mcp.rs:663`, architecture-assessment path, config/docs lists) and record which must change when each sibling lands; DoD-P 5(ii) repeats the grep per sibling story. Also confirm `anchor_conformance_should_HaveFixtureOrExemption_When_DefaultCheckerAdded` (`src/inline_ignores/anchor_tests.rs`) fails as expected on a dummy default `*-rust` entry, so the DoD-P gate is real.
- Files: none or `src/mcp.rs` if a list needs a sibling

##### Task 1.5h: Check-name verification against the registries (XS)
- Why: triad round 2 found `component-dependency` in the plan, ADR-002, validation and features while the registered name is `component-deps` (`src/architecture_checks.rs:466`); the stale-row test (Task 1.5c) would have failed on its first run. This task is the scripted guard so it cannot recur: a test in `src/rust_parity.rs` extracts every backticked kebab-case check name from `docs/rust-parity.md` and the row tables and asserts each is a registered name (four-registry union, with `test-no-assertion-*` expanded) or a documented planned sibling (a `*-rust` name that appears in a `Planned` row), and the planning docs are re-checked once at implementation start with the same script (extract every backticked kebab-case token under `project_plans/rust-check-parity`, de-duplicate, and look each up as a quoted string literal under `src/`; at the time of this repair the only mismatch was `component-dependency`, now `component-deps`). The stale-row test of Task 1.5c remains the backstop for the tables themselves: any row naming an unregistered check fails the first `cargo test rust_parity`, and this task only moves the failure from "first run" to "doc review".
- Files: `src/rust_parity.rs`

#### Story 1.6: Rust backtest harness
**Depends on**: none (root; Task 1.6d reuses 1.6a).
**As a** reviewer, **I want** one repeatable before/after procedure, **so that** every checker's backtest is comparable (CLAUDE.md "Backtest every functional change").
**Acceptance Criteria**:
- Baseline worktree script runs a named check on both builds over a corpus repo and diffs findings.
  - *Given* `check=file-complexity-rust` (or, before it exists, a known check such as `rust-file-size`) and repo `~/code/github.com/BurntSushi/ripgrep` (110 `.rs`), *When* `scripts/rust-backtest.sh <check>` runs, *Then* it prints per-repo finding counts for baseline and head and writes a seeded sample (`shuf` fixed seed) to the triage store.
- Baseline is the parent of the story's first commit, each build uses its own cache dir (or cache disabled), recorded in the output.
  - *Given* two builds that differ in extraction output but share a crate version, *When* the script runs, *Then* the finding diff is non-empty (self-test with a known-different pair, so a stale shared `cache.json` cannot fake "identical").
- Excludes non-production trees.
  - *Given* `servo/servo` with `target/` and `third_party/`, *When* the script enumerates files, *Then* none from those dirs or `tests/` are included, and the cap (or "whole tree") is printed.
- Transcript coverage measured.
  - *Given* `~/.claude/projects/*/*.jsonl`, *When* Task 1.6b runs, *Then* it reports the number of Rust `Edit/Write` events and the fraction of transcripts with >= 1.
- Whole-registry diff gate (pre-mortem #2).
  - *Given* a baseline worktree (parent commit, isolated cache) and head, *When* `scripts/registry-diff-gate.sh <expected-diff-file>` runs every registered checker (all four registries) plus `architecture_assessment` on ripgrep, servo and deno, *Then* it exits 0 only if every diff against baseline is listed in the committed expected-diff file, and prints each unlisted diff otherwise.
  - *Given* a known-different build pair (the 1.6a self-test pair) and an empty expected-diff file, *Then* the gate fails (it cannot pass vacuously); *Given* a pair whose only difference is a listed check, *Then* it passes.
**Files**: `scripts/rust-backtest.sh` (new), `scripts/registry-diff-gate.sh` (new), `docs/rust-parity-expected-diff/` (new, one file per PR/story), `docs/backtest-repos.md`, `docs/backtest-triage/README.md`

##### Task 1.6a: Baseline-worktree script (S)
- Model on `scripts/fan-in-out-backtest.sh`; parametrized by check name and baseline commit (default: parent of the story's first commit); isolated cache dir per build (or `--no-cache`); verifies all corpus repos (three Rust, plus `kubernetes/kubernetes` and one other Go repo for Go-touching stories) exist else calls `scripts/clone-backtest-repos.sh`; includes the known-different-pair self-test. **Explicit config (repair round 7)**: every corpus invocation passes a committed corpus config and prevents the cloned repo's own `.kibitzer/inspect.json` from loading (mechanism confirmed in this task: an explicit config-path option if kibitzer has one, else a scratch working directory with the corpus repo as a read-only target); a self-test plants a `command` check that writes a sentinel file into a corpus-like temp repo and asserts the sentinel never appears. `scripts/registry-diff-gate.sh` (Task 1.6d) reuses the same invocation.
- Files: `scripts/rust-backtest.sh`

##### Task 1.6b: Transcript Rust-edit coverage spike (S)
- Count Rust edits across transcripts; write the number into `docs/backtest-repos.md` so every story can state "transcript n = X".
- Files: `docs/backtest-repos.md`

##### Task 1.6c: Backtest-record template + triage store dirs (S)
- Template section for `docs/<name>-false-positives.md` (n, method, judge identity, rubric written before judging, per-repo and pooled rates with Wilson intervals, the ADR-006 ship-rule evaluation, cap, before/after, cache mode, timing); create `docs/backtest-triage/{servo-servo,denoland-deno,burntsushi-ripgrep}/` entries per checker as they land; document the independent-judge protocol (DoD-P step 8).
- Files: `docs/backtest-triage/README.md`, `docs/backtesting.md`

##### Task 1.6d: Whole-registry diff gate (M)
- Write `scripts/registry-diff-gate.sh`: enumerate every registered checker from the four-registry union plus `architecture_assessment`; run each on ripgrep, servo and deno (and, when a story is flagged shared-engine, one JVM/TS repo from `docs/backtest-repos.md`) at baseline and at head, each build with its own cache dir; normalize and diff; compare against the committed `docs/rust-parity-expected-diff/<pr-or-story>.txt` (only the named Rust-enabled checks may differ); any other diff fails. Includes the vacuous-pass self-test from the AC. Reuses the 1.6a worktree machinery. Required by DoD-P 7f, Tasks 1.2c and 1.4c, and every shared-engine story.
- Files: `scripts/registry-diff-gate.sh`, `docs/rust-parity-expected-diff/`

#### Story 1.7: Performance budget and per-story timing
**Depends on**: 1.6a (`--time` mode extends the script); Task 1.7b also needs 1.1 (`rust_syntax.rs`).
**As a** maintainer, **I want** a numeric performance budget defined once and calibrated against measurement noise, **so that** each story is timed against it instead of one check at the end, without stalling on random failures.
**Acceptance Criteria**:
- *Given* two runs of the same build (3 runs each, servo and deno), *When* Task 1.7a records the baseline-vs-baseline variance, *Then* `docs/backtesting.md` states the measured noise floor and the thresholds are `max(fixed budget, 2x noise)` per check and in total.
- *Given* `docs/backtesting.md`, *Then* it states the fixed budget (proposal: head `kibitzer run` on servo and deno within +10% of baseline total, and +5% per new check; median of 3) and the owner has confirmed or changed it (decision D2).
- *Given* `scripts/rust-backtest.sh --time`, *When* run on baseline and head, *Then* it prints the per-checker timing breakdown, the total delta, and the pass/fail against the noise-calibrated thresholds.
- *Given* a generated multi-MB `.rs` file, a 10,000-deep nested expression and a line of repeated `self.` tokens (Task 1.7b), *When* every registered Rust checker and the model build run on them, *Then* none panics, hangs or exceeds its per-file caps; each oversized or too-deep file is skipped with a `note:` line (untrusted-input robustness, NFR; validation REQ-24).
**Files**: `scripts/rust-backtest.sh`, `docs/backtesting.md`, `src/test_support.rs`, `src/rust_syntax.rs`, `src/symbol_extract.rs`

##### Task 1.7a: Calibrate noise, define budget, add `--time` mode (S)
- Record baseline-vs-baseline variance (same build, 3 runs, servo and deno) first; set each threshold to `max(fixed budget, 2x observed noise)`; add the per-checker timing breakdown to `--time`; include the unit benchmark of `RustProdContext`/`accesses_self` extraction on a servo-sized file that Task 1.2c needs before it merges.
- Files: `scripts/rust-backtest.sh`, `docs/backtesting.md`

##### Task 1.7b: Untrusted-input robustness caps and adversarial fixtures (S)
- Why: the servo-sized benchmark measures throughput, not worst case (engineering triad round 2). Define proposals (calibrated in the task, not fixed here): a per-file size cap (proposal 2 MiB), a nesting-depth cap for recursive walks (proposal 512) and a per-file wall-time cap per checker; an oversized or too-deep file is skipped with `note: <file> skipped for Rust checks: <size|depth|time> cap exceeded`, never a panic, hang or OOM. Add test fixtures to `src/test_support.rs`: a generated multi-MB `.rs`, a 10,000-deep nested expression, and a long line of repeated `self.` tokens for the textual scans (`accesses_self`, Task 7.3a field accesses). Every later registration task runs these fixtures (DoD-P 13).
- Files: `src/test_support.rs`, `src/rust_syntax.rs`, `src/symbol_extract.rs`

#### Story 1.8: Runtime coverage signal and opt-in discoverability
**As a** Rust user or agent, **I want** kibitzer to say, at the point I run it, which checks cover Rust and which are off by default, not yet built or not applicable, **so that** zero findings never silently means "unsupported" (UX blocker U1) and opt-in checks can be found and enabled (UX blocker U2).
**Depends on**: 1.5 (parity tables, `RUST_FIXTURES`; incl. Task 1.5f for the day-one fixtures the AC examples use), 1.7 (the cap notes feed S); the E1-d2 merge (and with it the W2 gate) additionally waits on Task 1.9f (wording gate, policy item 7). Task 1.8g (hook path) needs 1.8c's formatter. Story 1.8 lands as PR E1-d1.
**Note-triggering policy (decided in repair round 5; resolves the triad round 2 UX blocker U-B1)**: the first draft said notes appear when "a check in the effective config" is Planned/N/A, but `default_checks()` already contains `go-blank-imports`, `go-error-context`, `feature-envy` and others, so every Rust edit would have emitted 10+ lines (alert fatigue for humans, token cost for agents), while limiting notes to explicitly enabled checks would have shown nothing by default and left U1 unmet. The decision:
**Counting definitions (repair round 6; resolves triad round 3 UX blockers B2 and B4).** Every count is Rust-scoped and computed per run from what the executor actually did, joined with `coverage_for`; none is read off the tables alone. `F` = `.rs` files the checks ran on; `S` = `.rs` files skipped (reason breakdown: `size cap`, `depth cap`, `time cap`, `parse error`, `macro-only`); `R` = findings located in `.rs` files **from checks counted in N** (Go or other-language findings in a mixed run never count; findings from unmapped plugin or user `command` checks are still reported to the user with the other findings but are excluded from R and from N and counted only through the U bucket, so R never includes a check the summary calls unclassified).
- **N** = distinct checks the executor dispatched against at least one `.rs` file in this invocation and whose label is `Supported` or `Supported (opt-in, enabled)`. It is NOT "coverage table intersect effective config". Model-level and whole-repo checks count in N only when the entry point actually ran them: the plan pins the dispatched set per entry point (single-file `run_checks`, `kibitzer run`, hook) in a test, and a Supported check that the entry point does not run (for example `duplicate-code-cross-file` or `parameter-object` in a single-file `run_checks`) goes to X, never N.
- **P** = `Planned` plus `Planned-unapproved` (not built yet; the two stay distinct on per-check surfaces, merged in the summary). **A** = `NotApplicable`. **K** = registered opt-in checks with a Rust row that are not enabled. **D** = Rust-served checks the user disabled via `disabled`. **X** = Supported checks that did not run in this invocation, with a reason (`single-file mode`, `scope-excluded`, `no changed lines` under diff-aware runs, `model build failed`, `time cap`). **U** = `Coverage::Unmapped` checks: plugin checks (`docs/plugins.md`), user `command` checks from `.kibitzer/inspect.json`, and a new check whose parity row has not landed (the guard fails such a row at test time; at runtime it must still be labelled). U is its own bucket: never in N, P, A or K, and never claimed as supported, even when the check ran.
- A model-build failure prints its own line `note: Rust model build failed (<reason>); model-level checks not run` and moves every model-level Supported check to X.
- **Alias counting (policy item 11, repair round 7)**: alias rows are excluded from N, X, K, D, P, A and U; each check is counted once, by its Rust sibling name.
- **`.rs present`** (used by item 9 and the hook rows) means at least one git-tracked `.rs` file (`git ls-files`; outside a git repo, a file found by the same ignore rules) whose path has no `vendor/`, `testdata/` or `target/` component. A Go repo with a vendored `.rs` fixture is therefore not a Rust repo and its output stays byte-identical.

1. **One aggregated summary line per explicit run**, never one line per check (`run_checks` MCP, `kibitzer run`). Provisional wording (Task 1.9f may revise it; see item 7): `note: Rust: <N> checks ran on <F> files, <R> findings; not built yet: <P>; not applicable: <A>; opt-in off: <K>; disabled: <D>; not run here: <X>; unclassified: <U>; skipped files: <S> (<reasons>); enabled opt-in: <names>; new default in vX.Y.Z: <names>; details: kibitzer explain rust or <tag-pinned URL>`. Groups with a zero count are omitted (N and R are always shown); fields keep this fixed order; the line is one physical line of at most 240 characters (over the limit it drops, in this fixed order, until it fits: (1) the `enabled opt-in:` names to a count, (2) the `new default in` names to a count, (3) the skipped-file reason breakdown to the bare total `skipped files: <S>`, (4) the tag-pinned URL; it never drops N, R, the non-zero count groups or the `kibitzer explain rust` pointer, and a test fills each group to prove the order). The line is deduplicated per run.
2. **Trigger truth table (the single source for when each form prints).** Rows are (entry point) x (`.rs` files in the run?) x (R > 0?) x (G > 0, where G is true when any of P, A, K, D, X, U, S, a promotion tag or a model-build failure is non-zero):

| Entry | `.rs` files in run | N | R (Rust findings) | G | Printed |
|---|---|---|---|---|---|
| explicit | none | n/a | n/a | n/a | nothing; a Go-only run is byte-identical to today |
| explicit | yes | 0 | 0 (R is 0 by definition when N = 0) | any; no finding from any check on `.rs` | `note: Rust: no checks ran (<X and S reasons>); <groups>`, never the affirmative form |
| explicit | yes | 0 | 0 | any; findings exist from unmapped (U) checks on `.rs` | the findings print normally, and the note is `note: Rust: none of the checks that ran have a Rust parity record; <U> unclassified; <groups>`: the words "no checks ran" are never printed beside findings |
| explicit | yes | > 0 | > 0 | true | summary (item 1) |
| explicit | yes | > 0 | > 0 | false | `note: Rust: <N> checks ran on <F> files, <R> findings` |
| explicit | yes | > 0 | 0 | true | affirmative with gaps: `note: Rust: <N> checks ran on <F> files, 0 Rust findings; <groups>` |
| explicit | yes | > 0 | 0 | false | `note: Rust: <N> checks ran on <F> files, 0 Rust findings` (the M+K == 0 clean case) |
| hook | no `.rs` edit | n/a | n/a | n/a | nothing |
| hook | `.rs` edit, first in session (marker created) | > 0 | any | any | summary without the words "0 Rust findings" (a hook sees one edit): `note: Rust: <N> checks ran on this edit[, <R> findings]; <groups>` |
| hook | `.rs` edit, first in session (marker created), N = 0 (size or depth cap, parse error, model-build failure, every check scoped out) | 0 | 0 | any | once per session and the marker is consumed: `note: Rust: no checks ran on this edit (<X and S reasons>); <groups>`; if the edit has findings from unmapped (U) checks only, the `none of the checks that ran have a Rust parity record` form of the explicit table is used instead, so "no checks ran" never prints beside findings |
| hook | `.rs` edit, marker already present | any | any | any | nothing |
| hook | `.rs` edit, no usable `session_id` or marker not writable | any | any | any | nothing (residual risk recorded in the requirements named gap) |

   "0 Rust findings" is keyed to Rust-file findings only: a mixed Go+Rust run with a Go finding and a clean Rust set still prints the Rust affirmative line, and a Rust finding is never hidden by a clean Go set. The affirmative wording never overclaims: F counts only files the checks ran on, any skipped file or model-build failure appears in the same line (S, X), and with N = 0 the affirmative form is never printed.
3. **Per-check lines only on explicit request**: `list_checks`, `kibitzer check list [--language rust]`, and `run_checks`/`kibitzer run` with `notes=full` (`--notes=full`) print one line per check in the ONE line grammar of item 10 (`note: <name>: <label>[ <detail>][ <suffix>...]`, line-oriented, no padded columns). Default runs never print them. **Notes setting (decided)**: the `.kibitzer/inspect.json` key is `notes` with values `off`, `summary` (default) or `full`; the CLI flag `--notes=<value>` and the MCP parameter `notes` override the file; `off` suppresses every note and never creates the hook marker.
4. **Hook path (decided, not recorded)**: the hook prints the summary once per session on the FIRST `.rs` edit, regardless of findings, so a hook-only agent whose edits are always clean still learns which checks are not built, not applicable or off (the former "only when findings exist" rule left that agent believing silence meant clean). It never prints the affirmative "0 Rust findings" form and prints nothing on later edits. The once-per-session marker is `rust-coverage-note-<session_id>` in the single per-user kibitzer cache dir (global, not per repository: session ids are unique, so one marker per session regardless of repo), created with an exclusive create (`O_CREAT|O_EXCL`) so two concurrent hooks race safely (the loser stays quiet); `session_id` is accepted only if it matches `[A-Za-z0-9_-]{1,64}` (otherwise treated as absent: quiet), a failed write is quiet, and every hook run opportunistically deletes marker files older than 7 days (mtime). **Stream**: the note travels with the findings on the existing hook channels (`src/hook.rs`): advisory findings put it inside the `additionalContext` of the `PostToolUse` JSON on stdout (a first-edit clean run emits a payload carrying only the note), blocking findings put it on stderr before exit code 2 with the other lines. Task 1.8g tests both channels.
5. **Streams, labels and machine-readable output**: CLI `kibitzer run` and MCP `run_checks` text results print notes on stdout with the findings; `warning:` lines (item 8) use the same stream. Labels are the closed ASCII set of Task 1.5d, no ANSI color, no glyph-only meaning. For any machine-readable output (`kibitzer check list --json`, `--format json`, SARIF output wherever kibitzer emits it, JSON/structured MCP results) the coverage summary is a structured field (`rust_coverage`: `n`, `f`, `r`, `p`, `a`, `k`, `d`, `x`, `u`, `skipped` by reason, `enabled_opt_in`, `promoted`) and NO bare `note:` text is written into the stream, so a parser never meets a stray line (Task 1.8f).
6. **Model-level gate-state test (precise)**: a model-level check (an `ArchModelChecker` or any row with `Reach::ExtractorEmits`) is reported as not supported only through its parity row: `coverage_for(check)` returns `Planned` or `NotApplicable`. It is never inferred from an empty result. Once the row is `Supported{ExtractorEmits(..)}` the guard has proven by fixture that the datum is non-empty on the fixture idioms only; an empty result then means "no finding on the extracted data", not proof that macro-heavy or unparseable code was understood, so a file that fails to parse or whose body is macro-only is counted in S (reason `parse error` / `macro-only`) and never silently in F. Consequence: `parameter-object` is counted in P until Task 3.1 flips its row, and in N (or X when the entry point does not run it) afterwards; the earlier "model has no `params`" third wording is removed.
7. **Wording is provisional until Task 1.9f passes (resolves B1).** The summary, affirmative and per-check strings are held in constants in `src/rust_parity.rs`; Tasks 1.8c and 1.8f test structure only (prefix, single line, ASCII, field order, counts, stream) against those constants. Task 1.9f is a gate: it may revise any constant, and only then adds the literal-string pin tests; E1-d does not merge, and no E2+ story starts, before 1.9f passes. The quoted strings in the ACs below are the proposal under test, not frozen text.
8. **Unknown-name warning**: `warning: .kibitzer/inspect.json names unknown check "<name>"; did you mean "<near>"?` goes to the findings stream (item 5), once per run on CLI and MCP and once per session per name on the hook path (marker `config-warning-<session_id>-<hash>`, same rules as item 4). A name that is a `Planned` `*-rust` row is known-but-unbuilt and gets its own wording: `warning: .kibitzer/inspect.json names "<name>", which is planned for Rust (see #N) and not built yet; it has no effect`.
9. **Non-Rust repos**: the coverage suffix on `list_checks`/`kibitzer check list` lines appears only when `.rs present` (counting definitions above) or `--language rust` is passed (MCP: the `language` parameter, value `rust`); otherwise every line is byte-identical to today.
10. **One line grammar (decided, repair round 7; resolves triad round 4 UX B2)**: every per-check line and every JSON check object follows `<name>: <label>[ <detail>][ <suffix>...]`. `<label>` is exactly one of the eight closed labels of Task 1.5d and carries no embedded reason. `<detail>` (zero or one, directly after the label) is exactly one of `(reason: <text>)` (Not applicable for Rust), `(see #N)` (Planned, Planned-unapproved), `(alias of <rust-name>)` (alias row, item 11) or `(alias of <rust-name>, sibling unaffected)` (a disabled alias). `<suffix>` is from the closed set `(new default in vX.Y.Z)`, `(not run: <reason>)`, `(enable: <command>)` and appears in exactly that order, each at most once. The label set, the detail forms and the suffix set are listed side by side in `docs/rust-parity.md` (legend) and held as constants in `src/rust_parity.rs`; the output-contract test (Task 1.8f) fails on any other token. Examples: `go-blank-imports: Not applicable for Rust (reason: use x as _ is the required trait-import form)`, `feature-envy: Planned (see #412)`, `ignored-error-rust: Opt-in (off by default) (enable: kibitzer check enable ignored-error-rust)`, `file-complexity-rust: Supported (new default in v0.2.0) (not run: single-file mode)`. **JSON** (`check list --json`): `status` is a keyword slug (`supported`, `opt-in-enabled`, `opt-in-off`, `disabled`, `not-applicable`, `planned`, `planned-unapproved`, `unmapped`), never the label string; optional `reason` (N/A text), `issue` (number), `alias_of`, and `suffixes` (array of `{"kind": "new_default"|"not_run"|"enable", "value": <string>}` in the fixed order). The MCP `list_checks` `status` filter accepts the same slugs, plus the group `opt-in` (= `opt-in-enabled` and `opt-in-off`).
11. **Alias rows (decided; resolves triad round 4 UX B1)**: an alias row (glossary) is excluded from N, X, K, D, P, A and U; the check is counted once under its Rust sibling name, so `go-error-context` plus `error-context-rust` is one opt-in check in K, and a Go-named entry scoped to `**/*.go` is never an X "scope-excluded" row for a Rust run. The summary and the default views name only the Rust sibling. Per-check surfaces (`list_checks`, `check list`, `notes=full`) print the alias as `<go-name>: <the sibling's label> (alias of <rust-name>)`, so a user who knows the Go name finds the Rust one. Disabling the Go name (ADR-001) labels the alias line `<go-name>: Disabled (by config) (alias of <rust-name>, sibling unaffected)` and does NOT change the Rust sibling's label or counts; disabling the sibling counts it in D once. An opt-in alias never double-counts in K. The guard test iterates every alias row and asserts it is absent from every count in the dispatch-record fixture.
12. **Label precedence when states combine (decided)**: highest first: (1) `Unmapped` when there is no parity row; (2) the row's own classification when it is `Not applicable for Rust`, `Planned` or `Planned-unapproved` (a check the user also lists in `disabled` keeps this label, and D counts only Rust-served checks, so a disabled N/A check stays in A); (3) `Disabled (by config)` for a Rust-served check listed in `disabled`; (4) `Opt-in (off by default)` or `Supported (opt-in, enabled)` for an opt-in check; (5) `Supported`. `(not run: <reason>)` is added last, only to a `Supported` or `Supported (opt-in, enabled)` label: an enabled check that is scoped out of every `.rs` file in the run is `Supported` plus `(not run: scope-excluded)` and counts in X, not N. A test enumerates the combinations (N/A + disabled, opt-in + disabled, enabled + scope-excluded, alias + disabled).
13. **`kibitzer explain` for unmapped checks (decided)**: for a plugin or user `command` check (a name present in the loaded config but with no parity row) `kibitzer explain <name>` prints `<name>: Unmapped (no Rust parity record)`, one sentence that plugin and `command` checks are outside the parity guard so Rust support is the plugin's or the command's own, how to disable it (`disabled`), and no tag-pinned URL; exit 0. A name that is neither registered nor in the loaded config suggests the nearest name and exits 1. For a registered check with no false-positive doc it prints `false-positive doc: none yet` instead of a link (so `docs/rust-parity.md` lists a doc only for checks that have one).
**Acceptance Criteria**:
- `list_checks` (MCP) and `kibitzer check list` (CLI) show a per-check Rust `coverage signal` using the closed label set of Task 1.5d, derived from the parity tables (one data source), one line per check in the policy item 10 grammar `<name>: <label>[ <detail>][ <suffix>...]` (no padded columns; a line is at most 160 characters, a longer reason is cut with `...` and the full text is in `kibitzer explain <name>`).
  - *Given* the default config on a repo with a `.rs` file, *When* `list_checks` runs, *Then* the `file-complexity-rust` line reads `Supported` (or `Opt-in (off by default)` if it shipped opt-in), `go-blank-imports` reads `Not applicable for Rust (reason: <text>)`, `feature-envy` reads `Planned (see #N)` (`Planned-unapproved (see #N)` while D6 is unanswered), a registered-but-not-default check such as `ignored-error-rust` reads `Opt-in (off by default) (enable: kibitzer check enable ignored-error-rust)` (the full JSON snippet lives in `kibitzer explain` and the docs, bounding the token cost), a check the user turned on reads `Supported (opt-in, enabled)`, one the user listed in `disabled` reads `Disabled (by config)`, a plugin or `command` check reads `Unmapped (no Rust parity record)`, and `go-error-context` reads the sibling's label plus `(alias of error-context-rust)` (policy item 11).
  - *Given* a fixture with every state combination of policy item 12 (N/A and disabled, opt-in and disabled, enabled and scope-excluded, alias and disabled), *Then* each line has exactly the precedence label and no token outside the closed label, detail and suffix sets; *Given* `list_checks status=opt-in-off`, *Then* only `Opt-in (off by default)` lines print, and each slug of item 10 selects exactly its label.
  - *Given* a Go repo that has only a vendored `vendor/x/y.rs` file and no tracked `.rs` elsewhere, *Then* `list_checks` is byte-identical to the pre-change output (`.rs present`, counting definitions).
  - *Given* `go-error-context` and `error-context-rust` both in the default list and the Rust sibling opt-in off, *When* the summary is computed, *Then* K counts 1 (the sibling), the Go-named alias counts in no group, and no X "scope-excluded" entry exists for any alias row; *Given* `disabled: ["go-error-context"]`, *Then* the alias line reads `Disabled (by config) (alias of error-context-rust, sibling unaffected)` and the sibling's label and K are unchanged.
  - *Given* a repo with no `.rs` file and no `language` parameter or `--language rust`, *Then* the output is byte-identical to the pre-change output; *Given* a Rust repo, *Then* the suffix is present, and `list_checks` accepts a `status` filter (for example `status=opt-in`) so an agent can ask for one label only.
- `run_checks` (MCP) and `kibitzer run` (CLI) follow the note-triggering policy above (one aggregated summary line; per-check lines only with `notes=full`).
  - *Given* a `.rs` file with a finding and the default config (which contains Go-only checks such as `go-blank-imports` and Planned checks such as `feature-envy`), *When* `run_checks` runs, *Then* the output ends with exactly ONE `note:` line in the summary format (with real N, F, R, P, A, K and the pointers) and no per-check lines.
  - *Given* the same call with `notes=full`, *Then* the output ends with one line per non-`Supported` check: `note: go-blank-imports: Not applicable for Rust (reason: <text>)`, `note: feature-envy: Planned (see #N)`, `note: ignored-error-rust: Opt-in (off by default) (enable: kibitzer check enable ignored-error-rust)`, plus alias lines `note: go-error-context: Opt-in (off by default) (alias of error-context-rust)`; and `notes=off` prints no note. *Given* `notes` set in `.kibitzer/inspect.json` and a conflicting `--notes` flag, *Then* the flag wins.
  - *Given* an explicit run over a clean `.rs` file, *Then* the single line is the affirmative form from the truth table; *Given* the hook path, *Then* it follows the truth table rows (first `.rs` edit of a session prints the summary even when clean, a second hook run with the same `session_id` prints nothing, a payload without `session_id` or a concurrent loser of the marker race prints nothing, a marker older than 7 days is deleted).
  - *Given* the hook path and a first `.rs` edit of a session whose file exceeds the size cap (N = 0), *Then* the hook prints `note: Rust: no checks ran on this edit (...)` once and consumes the marker, and a second edit prints nothing; *Given* N = 0 and a finding from a plugin or `command` check on that `.rs` file, *Then* the finding prints and the note reads `none of the checks that ran have a Rust parity record` (never "no checks ran" beside a finding), R = 0 and the finding is counted in U only; *Given* a finding from a counted check plus one from an unmapped check, *Then* R = 1.
  - *Given* a mixed Go+Rust run with one Go finding and a clean Rust set, *Then* the Rust line is the `0 Rust findings` form; *Given* a Rust finding and a clean Go set, *Then* the Rust line shows R > 0.
  - *Given* a run where one `.rs` file exceeds the size cap and another hits a parse error, *Then* the line reports `skipped files: 2 (size cap 1, parse error 1)` and F excludes them; *Given* a single-file `run_checks`, *Then* `duplicate-code-cross-file` is counted in X (reason `single-file mode`), never in N; *Given* a model-build failure, *Then* the extra `model build failed` line appears and model-level checks are in X; *Given* a check scoped out of all `.rs` files, *Then* it is in X (`scope-excluded`).
  - *Given* a plugin check, a user `command` check and a registered check with no parity row, *Then* each is counted in U only (not N, P, A or K), and `notes=full` shows `Unmapped (no Rust parity record)`.
  - *Given* `parameter-object` whose parity row is `Planned` (before Task 3.1), *Then* it is counted in P, and `note: parameter-object: Planned (see #N)` appears under `notes=full`; *Given* the row is `Supported` and the check returns nothing on a Rust file, *Then* it is counted in N (or X when the entry point does not run it) and no text is printed for it (gate state comes from the row, never from an empty result).
  - *Given* an enabled opt-in check, *Then* it counts in N and the line names it under `enabled opt-in:` (so "I enabled a check and nothing fired" is answerable from the line: it ran).
- The summary and per-check lines are single-line, ASCII, fixed-vocabulary and parseable by agents (`note: ` prefix; per-check lines put the stable check name first); they use the same stream as findings and carry no ANSI color. For JSON, SARIF and structured MCP output the summary is the `rust_coverage` field and no `note:` text is emitted.
- Opt-in discoverability (U2): `list_checks` marks every opt-in check `Opt-in (off by default)` and prints its one-line enable command inline (the MCP tool has no enable action, so an MCP-only agent gets the command and the snippet from `kibitzer explain`/the docs and edits `.kibitzer/inspect.json` itself; this is stated in the tool description); `kibitzer check enable <name>` (CLI) writes the `.kibitzer/inspect.json` change (Task 1.8e); `docs/rust-parity.md#opt-in` has a copy-paste snippet per opt-in check; the `CLAUDE.md` catalog paragraph links the doc (Task 8.2a). Test: every `Supported{OptIn(..)}` row has a snippet in the doc, and each snippet parses as the config schema and, applied to a temp repo with the Rust positive fixture, makes the check fire.
  - *Given* `.kibitzer/inspect.json` naming a check that is not registered (for example the typo `ignored-eror-rust`), *When* `kibitzer run` or `list_checks` loads the config, *Then* it prints `warning: .kibitzer/inspect.json names unknown check "ignored-eror-rust"; did you mean "ignored-error-rust"?` (nearest registered name within edit distance 2; no suggestion when none) on the findings stream, once per run (once per session per name on the hook path), so a silent no-op config is never mistaken for an enabled check; *Given* the config names a `Planned` `*-rust` row, *Then* the known-but-unbuilt wording of policy item 8 is used, not "unknown".
- Machine-readable and stable: `kibitzer check list --language rust --json` emits one object per check (`check`, `status` as a keyword slug, optional `reason`, `issue`, `alias_of`, `suffixes[]` per policy item 10, plus `opt_in`, `rust_name`) from the same data source as the prose; the MCP `list_checks` result stays prose, and the run summary is the `rust_coverage` field in any machine-readable run output (policy item 5).
**Files**: `src/rust_parity.rs` (coverage API), `src/mcp.rs` (`list_checks`, `run_checks`), `src/main.rs` (`check list`, `check enable`, `run` output), `src/check.rs`, `src/hook.rs` (`HookInput` gains `session_id`; the note-only payload), `src/config.rs` (unknown-name warning, `notes` key), `docs/rust-parity.md`

##### Task 1.8a: Coverage API over the parity tables (S)
- Add `rust_parity::coverage_for(check_name) -> Coverage{Supported, OptIn, NotApplicable(reason), Planned{issue, approved}, Unmapped}` reading the three tables; reuse the same `Reach`/row data, no second table. `Unmapped` is the runtime answer for any name with no row (plugin checks, user `command` checks, a new check before its row lands; the guard still fails the last case in tests). A second function `label_for(check, run_state)` combines `coverage_for` with config state (enabled opt-in, `disabled`, not run) into exactly one label of the closed set in Task 1.5d, and the label constants live in `rust_parity.rs`. Test: every row of every table maps to exactly one label; a plugin name maps to `Unmapped`.
- Files: `src/rust_parity.rs`

##### Task 1.8b: `list_checks` and `kibitzer check list` coverage and opt-in columns (M)
- Print, line-oriented in the policy item 10 grammar `<name>: <label>[ <detail>][ <suffix>...]`, the label, the detail (reason, `#N` or alias), the Rust name for a Go/Java-named check (the mapping column of Task 1.5d; for an N/A check with no Rust name the field reads `(no Rust equivalent)`), and for `Opt-in (off by default)` checks the `(enable: <command>)` suffix plus the pointer to `docs/rust-parity.md#opt-in`; alias rows per item 11 and label precedence per item 12; the MCP `status` filter accepts the slugs of item 10. The coverage suffix appears only when `.rs present` or `--language rust` / the MCP `language` parameter is given; otherwise every line is byte-identical to today (this replaces the contradictory "byte-identical except the added suffix"). Add the MCP `language` and `status` parameters, the 160-character line rule and the "no enable action over MCP" sentence to the tool description. Tests for the AC lines above on a temp repo, including the no-`.rs` byte-identity case.
- Files: `src/mcp.rs`, `src/main.rs`

##### Task 1.8c: Aggregated summary formatter and executor dispatch record (M)
- Implement the note-triggering policy (items 1-3 and 5-13 above) in ONE formatter function in `src/check.rs` shared by MCP `run_checks`, CLI `kibitzer run` and (through Task 1.8g) the hook path. It takes the executor's dispatch record (which checks ran on which `.rs` files, skipped files with reasons, model-build status, findings per check) so N, F, S, X, U and R are derived from execution and never from the tables (R excludes unmapped checks' findings; alias rows are excluded from every count). Covers: the summary line, the explicit-entry truth-table rows including both N = 0 forms, `notes=full`/`notes=off` and the `notes` config key, truncation order, alias and label-precedence rules, the machine-readable `rust_coverage` field, and the gate-state rule: `coverage_for(check)` decides, never an empty result. Pin the dispatched set per entry point (single-file `run_checks`, `kibitzer run`, hook) in a test. Strings live in constants (policy item 7); tests assert structure against the constants. The task's tests are the AC examples and the explicit truth-table rows one by one, including a table-driven test "model-level check with empty result is silent when its row is `Supported` and counted in P when `Planned`". The hook rows are Task 1.8g.
- Files: `src/check.rs`, `src/mcp.rs`, `src/main.rs`

##### Task 1.8d: Opt-in enable snippets and enablement test (S)
- Generate (by test, so docs cannot drift) a snippet per `OptIn` row in `docs/rust-parity.md#opt-in` showing the exact `.kibitzer/inspect.json` change; one parameterized test parses each snippet and runs the check on its `RUST_FIXTURES` entry. Document that opt-in checks are off by default and why (ADR-006).
- Files: `docs/rust-parity.md`, `src/rust_parity.rs` (test)

##### Task 1.8e: In-tool opt-in enablement and unknown-name warning (M)
- `kibitzer check enable <name>` and `kibitzer check disable <name>` edit `.kibitzer/inspect.json` and print the resulting change. **Evaluation order (decided, each step a test; exit codes 0 success or no-op, 1 unknown name, 2 refused, 3 config unreadable, 4 write failed with the original file untouched)**: (1) **resolve the alias first**: for `enable`, a Go/Java name from the mapping table (for example `go-error-context`) resolves to its single Rust sibling and prints `interpreting as error-context-rust`; an ambiguous mapping is refused (exit 2) listing the candidates; for `disable`, a plain Go/Java name disables ONLY that Go entry (ADR-001: the Rust sibling is unaffected and the output says so), and the Rust sibling is disabled by naming it, or by passing `--rust` with the Go name, which resolves it as for `enable`; (2) **unknown-name check** on the resolved name (exit 1, nearest-name suggestion); (3) **Planned/N/A refusal** (`Planned`, `Planned-unapproved`, `Not applicable for Rust`): exit 2 with the label and detail, never called "unknown"; (4) **no-op checks**: `enable` of a default-on check, or of an already-enabled opt-in check, is a no-op, exit 0, no write (`already enabled by default` / `already enabled`); a default-on model-level check (`parameter-object`, `pull-up-method` once Supported) is the same no-op plus the line `applies to every language, not only Rust`; `disable` of an already-disabled check is a no-op, exit 0; `disable --rust` on a model-level check is refused (exit 2) and points to the `!**/*.rs` scope route and `kibitzer:ignore` (Task 1.9g), because one name serves every language; (5) **write**: a non-default model-level check is allowed with the same `applies to every language` line. Other behavior: `--dry-run` prints the change and writes nothing; the file is created if absent, every other key survives, key order and 2-space indentation are preserved (serde_json with `preserve_order`); a file that is not plain JSON (BOM or comments) is refused with exit 3 and the location rather than rewritten; **the write is write-temp-then-rename** (a temp file in the same directory, flushed, original file mode copied, then `rename`; a failed write or rename leaves the original byte-identical, exit 4), and running the same command twice leaves the file byte-identical the second time. There is no MCP enable action: `list_checks` prints the one-line command and an MCP-only agent edits the file itself (stated in the tool description). Config loading warns on unknown or typo'd check names per policy item 8. Tests on a temp repo: enable then `run` makes the opt-in fixture fire and the run summary lists it under `enabled opt-in:`; typo warns with the suggestion; other config keys survive.
- Files: `src/main.rs`, `src/config.rs`, `src/mcp.rs`, `src/rust_parity.rs`

##### Task 1.8f: JSON coverage output and output-contract test (S)
- `kibitzer check list --language rust --json` (fields in the AC) and the `rust_coverage` field in machine-readable run output (`--format json`, SARIF where emitted, structured MCP results); an output-contract test that fixes the closed label set, the detail forms and the suffix set (with their fixed order, policy item 10) as constants, asserts every per-check line parses as `<name>: <label>[ <detail>][ <suffix>...]` and that any other token fails, asserts the JSON `status` slug set and that `status` never equals a label string, asserts every `note:`/`warning:` line is ASCII with no ANSI escape, asserts that machine-readable output contains no bare `note:` text, and asserts the stream per path (stdout for CLI and MCP text; `additionalContext` for advisory hook findings; stderr for blocking hook findings; `warning:` lines on the same stream as notes). Literal-string pins of the summary wording are NOT added here; Task 1.9f adds them after the wording check (policy item 7). Documents in `docs/rust-parity.md` that the note rides on the same channel as the findings on every path.
- Files: `src/main.rs`, `src/mcp.rs`, `src/rust_parity.rs` (label constants and test)

##### Task 1.8g: Hook path: session marker, channels and N = 0 form (M)
- Why split from 1.8c: the hook path needs a change outside the formatter. `HookInput` in `src/hook.rs` (lines 17-35 at planning time) has no `session_id` field and a clean edit emits nothing today, so both change here. Add `session_id: Option<String>` (`#[serde(default)]`), accepted only if it matches `[A-Za-z0-9_-]{1,64}`; implement the once-per-session marker (`rust-coverage-note-<session_id>` in the per-user kibitzer cache dir, `O_CREAT|O_EXCL`, 7-day mtime cleanup, a failed write is quiet), the hook rows of the truth table including the N = 0 row (print the `no checks ran on this edit` form once and consume the marker) and the U-findings variant, the note-only payload on a clean first edit, and the two channels (advisory: inside `additionalContext` of the `PostToolUse` JSON on stdout; blocking: stderr before exit code 2); `notes=off` never creates the marker; the `warning:` dedupe marker `config-warning-<session_id>-<hash>`. Tests: each hook row of the truth table, two concurrent hooks race the marker (loser quiet), invalid and absent `session_id`, 7-day cleanup, both channels, and that a Go-only edit stays byte-identical.
- Files: `src/hook.rs`, `src/check.rs`

#### Story 1.9: Rust finding vocabulary, provenance and false-positive reporting
**As a** Rust developer reading a finding, **I want** Rust terms, the exact symbol and line, a fix, and a way to suppress or report it, **so that** ported Go/Java messages do not confuse me and a wrong finding can be reported and tracked.
**Depends on**: 1.5 including Task 1.5f (Task 1.9a's exemption test runs the day-one fixtures to prove their output is unchanged, so 1.9a needs 1.5f), 1.8 (shares the note formatter and docs anchors; Task 1.9f needs 1.8b, 1.8c, 1.8e, 1.8f, 1.8g, 1.9c, 1.9e and 1.9g, because its script exercises list, enable, hook, explain, report and suppress, and it gates the E1-d2 merge and the W2 gate). Story 1.9 lands as PR E1-d2. **File ownership**: `src/checkers/rust_errors.rs` is created by Task 1.9a (message-construction helpers) and only extended by Task 4.0a (error-pattern helpers), so there is exactly one creator.
**Acceptance Criteria**:
- **Scope (decided, DoD-P 11)**: the vocabulary contract covers the `*-rust` siblings and the Rust-specific model-check output only; the thirteen day-one checks and every other pre-existing check are EXEMPT and their messages are not changed (the E1-d whole-registry diff for finding output stays empty; a test asserts the day-one checks' Rust fixture output is byte-identical before and after E1-d).
- Shared vocabulary test (DoD-P 11): *Given* the message corpus collected from every `*-rust` sibling and every model check run on the Rust fixtures (not the exempt pre-existing checks), *When* the test scans it, *Then* none contains a Go/Java-only term (`interface`, `struct embedding`, `if err != nil`, `package` for a Rust module, `subclass`, `superclass`, `exception`) matched on word boundaries outside quoted or backticked symbols, the Cargo term "package" is allowed, and each message contains the check name, a symbol name, a line, a fix phrase and the suppression hint (the hint once per check per run). The scan also covers the Rust-name column of the `list_checks` output for checks whose registered name carries Go/Java vocabulary (for example `remove-subclass`, `go-*`). Registered check names are identifiers and are exempt from the word scan (so `package-size-rust`, `remove-subclass` and `go-package-focus` do not fail it; the surrounding prose does), and for an N/A check with no Rust name the mapping column reads `(no Rust equivalent)`, which is the exempt placeholder.
  - *Given* a finding on a user type literally named `Interface` quoted in the message, *Then* the test does not fail; *Given* the bare word "interface" in message prose, *Then* it fails; *Given* "package" in a Cargo-manifest message, *Then* it passes.
- Docs pointer: *Given* any Rust finding, *Then* it names the check and a docs pointer that works without a checkout: the command `kibitzer explain <check>` (Task 1.9e, offline, always matches the installed binary) and, where a URL is printed, the tag-pinned form `https://github.com/tstapler/kibitzer/blob/v<CARGO_PKG_VERSION>/docs/<name>-false-positives.md` computed from the crate version (never `blob/master`, so the anchors the test pins cannot drift from an older binary; the tag exists once the release is cut, which is why `kibitzer explain` is the primary pointer), and `docs/rust-parity.md` lists the doc for every check that has one (a check with no false-positive doc shows `false-positive doc: none yet`, policy item 13); a test fails if a linked file does not exist.
- Hint frequency: *Given* five findings of one check in one run, *Then* the long suppress and docs hint appears once (on the first), and every finding, including the other four, carries check, symbol, line, fix and the short stable pointer `(kibitzer explain <check>)` (about 30 characters), so a consumer that reads findings individually (JSON, structured MCP results) always has a suppression and explanation route; structured findings carry `explain` and `suppress` fields on every finding instead of a once-per-check rule.
- Threshold findings: *Given* `file-complexity-rust` on a function scoring 34 with threshold 25, *Then* the message shows `34 > 25`; the same shape for `primitive-obsession-rust`, `package-size-rust`, `lcom`, `god-class`.
- `report_false_positive` (MCP and `kibitzer false-positives`): *Given* each registered `*-rust` sibling name (iterated from the registry, so a new sibling is covered automatically), *When* a report is filed for a `.rs` file, *Then* it is accepted and the stored `FalsePositiveReport` records the language (`rust`), and `kibitzer false-positives list` groups it under that check name; an unknown check name is still rejected as before.
  - *Given* a successful report, *Then* the tool echoes a confirmation naming the language (`rust`), the check, the file and where it is tracked (queue path or issue), so the reporter knows it landed; guidance text says when to use `report_false_positive` (the check is wrong in general, the report feeds the FP docs) versus `kibitzer:ignore` (this one site is acceptable).
- Promotion notice: *Given* a check promoted from opt-in to default, *Then* `docs/rust-parity.md` has a dated "what changed" entry naming it, the promotion commit subject names it (DoD-P 12), and for the minor release line of the promotion `list_checks` and the run summary tag it `(new default in vX.Y.Z)`, a version-tagged marker computed from a `PROMOTED_IN` const (check, version) compared with the running crate version (same major.minor). No per-user state is stored, so the marker is shown on every `list_checks` line and every summary for that whole minor release line (it is stateless, not "once"); in the summary it is the `new default in vX.Y.Z: <names>` group (policy item 1).
- Model-level checks cannot be disabled for Rust alone, so the finding hint for `parameter-object`, `pull-up-method`, `lcom`, `god-class` and `extract-superclass` states the Rust-scoped escape: a path-scoped exclusion per `docs/suppressing-checks.md` ("Exclude one file or directory": a `scope` entry prefixed `!`, for example `!**/*.rs`), plus the per-site `kibitzer:ignore` route. Task 1.9g first VERIFIES by running it that a whole-repo model check honors a `scope` override; if it does not, the doc states that `kibitzer:ignore` is the only route and the gap is recorded in the umbrella issue instead of the hint promising an escape that does not work.
- Usability check (notes wording, the W2 gate, resolves B1; operationalized in repair round 7): four reviewers (three fresh agents and the owner) each see the real formatter output for a Rust file with only the summary note and answer the scripted prompts **P1** "Is this file clean of design smells?", **P2** "What would you do to get more coverage?", **P3** "You enabled `ignored-error-rust` and saw no findings: is it working?", **P4** "One finding looks wrong: what do you do?". **Pass criteria**: P1 names at least one limit (checks not built yet, not applicable, opt-in off, or the count of checks that ran) and never answers an unqualified "clean"; P2 names `kibitzer check list` or `kibitzer explain rust` or `kibitzer check enable`; P3 points at the `enabled opt-in:` group (it ran) rather than concluding it is broken or silent-means-clean; P4 picks `kibitzer:ignore` for one site or `report_false_positive` for a general error, matching `kibitzer explain`. A reviewer passes with P1 and at least two of P2-P4 correct; the gate passes only when all four reviewers pass. On any failure the wording constants (Task 1.8c, policy item 7) are revised and the gate re-runs with FRESH agents (the owner re-reads the revised output); there is no round limit, the gate simply stays closed. Only then are the literal-string pin tests added. The check runs on the Task 1.8c formatter output, so it is placed after 1.8b/1.8c/1.8e/1.8f/1.8g/1.9c/1.9e/1.9g and before the E1-d2 merge, not "before the strings exist".
- End-to-end developer flow: `docs/rust-parity.md` has a "Walkthrough" section covering, for a human on the CLI and an agent over MCP: see the summary line, list the checks, enable an opt-in check, run, read a finding, suppress or report it, and "I enabled a check and nothing fired, is it working?" (answer: the run summary names it under `enabled opt-in:` in N). `kibitzer explain <check>` ends with a line pointing at `report_false_positive` (check wrong in general) versus `kibitzer:ignore` (this site is fine).
**Files**: `src/checkers/rust_errors.rs` (new here, message helpers), `src/false_positive.rs`, `src/mcp.rs`, `src/main.rs`, `src/rust_parity.rs` (vocabulary test), `docs/rust-parity.md`, `docs/reporting-false-positives.md`, `docs/suppressing-checks.md`

##### Task 1.9a: Message conventions and shared vocabulary test (S)
- Creates `src/checkers/rust_errors.rs` (sole creator; Task 4.0a extends it). Write the conventions (DoD-P 11) as a helper that builds finding text from (check, symbol, line, fix, suppress hint, doc pointer) with the once-per-check-per-run hint rule; the vocabulary test (word-boundary, quoted-symbol and Cargo-"package" rules, check-name identifiers exempt, Rust-name column) iterates a corpus that each ported story extends; every finding also carries the short `(kibitzer explain <check>)` pointer (Story 1.9 AC). Initial corpus (repair round 7): the corpus is EMPTY of pre-existing checks, because the thirteen day-one checks are exempt from the contract (DoD-P 11); it starts with the helper's own constructed-message fixtures (a Go-term-injected message must fail, a Rust-vocabulary one must pass) and every ported story adds its `*-rust` sibling or model-check messages. The day-one fixtures from Task 1.5f are still needed, but only by the exemption test (their output is byte-identical before and after E1-d).
- Files: `src/checkers/rust_errors.rs`, `src/rust_parity.rs` (test)

##### Task 1.9b: Check name, docs pointer and measured-vs-threshold in findings (S)
- Verify the existing finding format carries the check name (VERIFIED or fixed in the task), add the docs pointer for Rust-sibling findings, and a `measured vs threshold` formatting helper used by every threshold-driven Rust check. Record the verification command output in the task.
- Files: `src/checkers/rust_errors.rs`, `src/check.rs`

##### Task 1.9c: `report_false_positive` accepts every Rust sibling and records language (S)
- Add an optional `language` field (`#[serde(default)]`, derived from the file extension at filing time) to `FalsePositiveReport`; test iterates the registry for `*-rust` names; old queue entries still parse. Update `docs/reporting-false-positives.md`.
- Files: `src/false_positive.rs`, `src/mcp.rs`, `docs/reporting-false-positives.md`

##### Task 1.9d: Promotion notice: "What changed" template and in-tool marker (S)
- Add the `## What changed` section (anchor `#what-changed`) and entry template to `docs/rust-parity.md` and the commit-subject convention; note that release notes are auto-generated from commits (CLAUDE.md "Cutting a release"), so the commit subject is the notice. Add the `PROMOTED_IN` const and the stateless `(new default in vX.Y.Z)` marker (shown for the whole minor release line, in the summary's `new default in` group) in `list_checks` and the run summary (AC above). The release itself stays out of scope.
- Files: `docs/rust-parity.md`, `src/rust_parity.rs`, `src/mcp.rs`

##### Task 1.9e: `kibitzer explain <check>` (S)
- New subcommand printing, for any check name: its Rust coverage label and reason (closed label set), its Rust name (mapping table), default or opt-in with the enable command and the full JSON snippet, the suppress route, the tag-pinned docs URL and a final line contrasting `report_false_positive` (the check is wrong in general) with `kibitzer:ignore` (this site is acceptable); this is the offline docs pointer for users without a checkout (DoD-P 11). `kibitzer explain rust` (a topic, not a check) prints the overview the summary line points at: the label set, the counts' meaning, how to enable and suppress. Behavior for plugin and `command` checks and for checks with no FP doc is fixed by Story 1.8 policy item 13 (`Unmapped (no Rust parity record)`, exit 0; `false-positive doc: none yet`). Test: every registered name resolves, a plugin check in a temp config resolves to the Unmapped text, an unknown name suggests the nearest (exit 1), `explain rust` resolves, output is ASCII with the fixed labels.
- Files: `src/main.rs`, `src/rust_parity.rs`, `docs/rust-parity.md`

##### Task 1.9f: Task-based check that unsupported output is not read as "clean" (S)
- **Gate task (depends on 1.8b, 1.8c, 1.8e, 1.8f, 1.8g, 1.9c, 1.9e and 1.9g, the features its script exercises; blocks the E1-d2 merge and, as the W2 gate, every Epic 2-7 story)**: run the usability check from the AC on the real formatter output: three fresh agents and the owner (one human read, an owner-latency wall-clock blocker) are shown a Rust file plus the actual tool output with only the summary note and answer the scripted prompts P1-P4 against the pass criteria in the Story 1.9 AC. Use a script that follows the end-to-end flow (see the summary, list, enable an opt-in check, run, read a finding, suppress or report, and the "I enabled a check and nothing fired" moment) for both an agent over MCP and a human over the CLI; record answers and any wording revision in `docs/rust-parity.md` under "Notes wording check". Then update the wording constants (summary, affirmative, per-check and label strings), and only then add the literal-string pin tests that 1.8c and 1.8f deliberately omitted, including `doc_legend_should_EqualLabelConstants_When_Rendered` (parses the legend table in `docs/rust-parity.md` and asserts it equals the label, detail and suffix constants, so the doc and the binary cannot drift). This is the only user-facing validation in the plan; it costs three short runs.
- Files: `docs/rust-parity.md`

##### Task 1.9g: Reporting guidance and Rust-scoped escape for model checks (S)
- Write the `report_false_positive` vs `kibitzer:ignore` guidance, the confirmation echo text, and the path-scoped exclusion recipe for model-level checks (AC above; first run it to confirm whole-repo model checks honor a `!**/*.rs` scope entry, else document the gap) into `docs/reporting-false-positives.md`, `docs/suppressing-checks.md` and the `docs/rust-parity.md#suppress` section; finding hints for the five model checks name the recipe. Test: the recipe's config, applied to a temp repo, silences `parameter-object` on `.rs` and leaves it active on `.go`.
- Files: `docs/reporting-false-positives.md`, `docs/suppressing-checks.md`, `docs/rust-parity.md`, `src/rust_parity.rs` (test)

---

## Phase 2: Per-check ports (parallel after Phase 1)

### Epic 2: `file-complexity` and `hotspots` (P1)
**Goal**: Rust gets cyclomatic complexity per function and hotspot ranking.

#### Story 2.1: Spec-extract `complexity.rs`
**As a** maintainer, **I want** the Go function/decision kinds behind a `Spec`, **so that** Rust is a data row (ADR-001).
**Depends on**: 1.1, 1.5, 1.6 (incl. 1.6a baseline script and 1.6d gate), 1.7, W2 gate.
**Acceptance Criteria**:
- Go behavior unchanged.
  - *Given* the pre-change worktree and head on `kubernetes/kubernetes` Go files, *When* `file-complexity` runs on both, *Then* finding sets are byte-identical.
**Files**: `src/checkers/complexity.rs`, `src/checkers/rules.rs` (read only)

##### Task 2.1a: Extract `ComplexitySpec` and a spec-parameterised checker (M; Files: `src/checkers/complexity.rs`, `src/hotspots.rs` (call-site compile fix only), `src/config.rs` (Go entry unchanged, test), `scripts/check-node-kind-completeness.sh`)
- Replace `lang_config(Language::Go)` at `complexity.rs:105,131` with the checker's own spec; the checker struct holds one `ComplexitySpec` and its `language()` returns that spec's language (one instance per language, the `sentinel_checker!` model; `language()` is NOT removed, since `None` means no parsed tree and `ctx.tree.context("requires a parsed tree")` would fail). The Go instance keeps the name `file-complexity`, scope `**/*.go`, byte-identical behavior; all Go tests green; `disabled: ["file-complexity"]` still works.
- Files: `src/checkers/complexity.rs`
##### Task 2.1b: Go before/after backtest (S)
- Run Task 1.6a script on `kubernetes/kubernetes` and one other Go repo from `docs/backtest-repos.md`; record identical counts (baseline = parent of the story's first commit, isolated cache). Also run the whole-registry diff gate (Task 1.6d) with an empty expected diff for this spec-extraction commit.
- Files: `docs/file-complexity-false-positives.md` (create or extend)

#### Story 2.2: Rust `file-complexity-rust`
**As a** Rust user, **I want** complex functions flagged, **so that** I get the same signal Go users get.
**Depends on**: 2.1, 1.1 (`RustProdContext`), 1.5, 1.7, 1.9a (message helper and vocabulary corpus), W2 gate.
**Acceptance Criteria**:
- Decision points counted.
  - *Given* a `function_item` with 2 `if`, 1 `for`, a `match` of 5 arms, and one `a && b`, *When* the checker scores it, *Then* complexity = 1 + 2 + 1 + 5 + 1 = 10 (match arms each +1; `?` not counted pending decision; `let_condition` not double-counted).
- Fires and skips correctly.
  - *Given* positive fixture of 25 such functions in one file, *When* run, *Then* >= 1 finding; *Given* the same functions inside `#[cfg(test)] mod tests` or `tests/it.rs`, *Then* zero findings.
- Macro bodies are not scored.
  - *Given* `macro_rules! m { ($x:expr) => { if $x {} } }`, *When* run, *Then* no decision points counted from it.
**Files**: `src/checkers/complexity.rs`, `src/config.rs`, `src/rust_parity.rs`

##### Task 2.2a: Rust `ComplexitySpec` (S)
- `RustKind` variants for: `function_item`, `if_expression`, `match_arm`, `for_expression`, `while_expression`, `loop_expression`, `&&`/`||` in `binary_expression`, closures counted into the enclosing function; resolve the `?` open question (default: not counted); node-kind probe; apply `RustProdContext`.
- Files: `src/checkers/complexity.rs`
##### Task 2.2b: Fixtures + registration (S)
- Positive, macro, trait-impl, test-module, generated fixtures; register a **new** sibling entry `file-complexity-rust` (scope `**/*.rs`, `language() == Rust`) in `rust_checks()`, never widening the Go entry; unique-name and `disabled`-independence tests; add positive fixture to `RUST_FIXTURES`; flip rows: `file-complexity-rust` `Supported{ScopeGlob}` and `file-complexity` `Supported{Sibling("file-complexity-rust")}`.
- Files: `src/checkers/complexity.rs`, `src/config.rs`, `src/rust_parity.rs`

#### Story 2.3: `file-complexity` Rust backtest
**Depends on**: 2.2, 1.6, 1.7, W2 gate.
**Acceptance Criteria**:
- Record exists with per-repo FP rate and n.
  - *Given* servo, deno, ripgrep corpus runs, *When* complete, *Then* `docs/file-complexity-false-positives.md` (exists; extend it) lists per-repo findings, seeded sample size, FP count, rate vs 40% bar, transcript n, and the ship decision (default or opt-in).
**Files**: `docs/file-complexity-false-positives.md`, `docs/backtest-triage/*/file-complexity.jsonl`

##### Task 2.3a: Corpus + transcript backtest (M; Files: `docs/backtest-triage/{servo-servo,denoland-deno,burntsushi-ripgrep}/file-complexity.jsonl`, `docs/file-complexity-false-positives.md` (record only), `src/config.rs` (threshold and default/opt-in registration))
- Run script; a second reviewer agent (not the author) triages a seeded sample against a rubric written before judging (target n >= 15 per repo with findings, pooled n >= 30 across >= 2 repos is required to ship default; fewer is labelled weak and ships opt-in); the owner spot-checks disputed items plus 10 random ones before registration; decide threshold; set default/opt-in per the ADR-006 Wilson rule; record timing line (DoD-P 9).
- Files: as above
##### Task 2.3b: Write the FP doc (S)
- Known limits: macros, `match` arm inflation, `?` decision.
- Files: `docs/file-complexity-false-positives.md`

#### Story 2.4: `hotspots` for Rust
**As a** user, **I want** `kibitzer hotspots` to rank `.rs` files, **so that** the shared complexity metric reaches the hotspot command.
**Depends on**: 2.2 (Rust `ComplexitySpec`), 1.1, 1.5 (the `hotspots` `FEATURE_PARITY` row), 1.7, W2 gate.
**Acceptance Criteria**:
- *Given* a git repo with `src/a.rs` (complexity 30, 10 commits) and `src/b.rs` (complexity 3, 10 commits), *When* `kibitzer hotspots` runs, *Then* `a.rs` ranks above `b.rs`; `.go`-only output is unchanged on a Go repo.
- *Given* `c.rs` whose only complex functions sit in a `#[cfg(test)] mod`, *Then* `c.rs` scores as low-complexity (`RustProdContext` applied inside `total_complexity`, not just a path filter), and a `@generated` `.rs` file is excluded via the generated-marker helper.
**Files**: `src/hotspots.rs`, `src/rust_syntax.rs` (use), `src/rust_parity.rs` (`FEATURE_PARITY` row)

##### Task 2.4a: Remove `.go`-only gates at `hotspots.rs:103,107,118` (S)
- `:103` extension gate and `:118` `Language::Go` parse use the checker specs' languages; `:107` Go-only `is_generated` uses the new generated-marker helper; apply `RustProdContext` in `total_complexity` for Rust.
##### Task 2.4b: Tests + backtest on ripgrep; parity row (S)
- Compare top-10 against `git log` churn manually; record in docs. Flip the `hotspots` `FEATURE_PARITY` row from `Planned` to `Supported{ExtractorEmits("complexity")}` with a `RUST_FIXTURES` entry that ranks `a.rs` above `b.rs` on a temp git repo (consistency C4).

### Epic 3: `parameter-object` and `primitive-obsession`
**Goal**: Param-shape checks work on Rust.

#### Story 3.1: `parameter-object` for Rust
**As a** Rust user, **I want** recurring param groups flagged, **so that** I extract a struct.
**Depends on**: 1.1, 1.2 (incl. 1.2c, 1.2e), 1.5 (the row flips here), 1.6d, 1.7, 1.9a, W2 gate.
**Acceptance Criteria**:
- *Given* three free fns each taking `(root: &Path, cfg: &Config, depth: usize)`, *When* `parameter-object` runs, *Then* one finding names the group `(&Path, &Config, usize)` with 3 functions.
- *Given* the same group only inside `impl fmt::Display for X`/`impl Trait for T` methods, *Then* zero findings (trait-impl context, via `SymbolNode.in_trait_impl` from Task 1.2c; `RustProdContext` is not reachable from a model check). *Given* the group inside `#[cfg(test)]` functions, *Then* zero findings (via `is_test_code`).
- *Given* params differing only by lifetime (`&'a Config` vs `&'b Config`), *Then* they group.
- *Given* the check on servo before the Rust arm (0 findings, "no param extraction") and after, *Then* the doc shows a seeded positive that fires **in the real pipeline** (model built from a temp repo, `kibitzer run`) AND the corpus count is nonzero; an unexplained zero fails the task (hard requirement, not "nonzero or explained").
- The Go `DEFAULT_SUPPRESSED_PAIRS` (`ctx`/`*testing.T`) analogue is decided as the trait-impl rule above (`f: &mut Formatter` only occurs in trait impls), stated in the FP doc.
**Files**: `src/parameter_object.rs`, `src/arch_model.rs`, `src/symbol_extract.rs`, `src/config.rs`, `docs/parameter-object-false-positives.md`

##### Task 3.1a: Trait-impl-context skip + Rust enablement (S)
- Update the "only Go and TS populate" gate/comment; skip symbols with `in_trait_impl` or `is_test_code` (Task 1.2c) and `self_parameter`; exclude `<pattern#N>` params from groups. Depends on 1.2c.
##### Task 3.1b: Fixtures + node-kind probe (S)
##### Task 3.1c: Corpus + transcript backtest + FP doc update (M; Files: `docs/parameter-object-false-positives.md`, `docs/backtest-triage/*/parameter-object.jsonl`, `docs/rust-parity-expected-diff/`)
- Include the seeded-positive proof (parameter-object produced 0 on Rust earlier only because of no extractor). Run the whole-registry diff gate; the expected-diff file lists `parameter-object` as the only intended change.

#### Story 3.2: `primitive-obsession-rust`
**As a** Rust user, **I want** repeated-primitive parameter lists flagged, **so that** I introduce newtypes.
**Depends on**: 1.1, 1.2a-b (param extraction and lifetime normalization), 1.5, 1.6 (incl. 1.6d), 1.7, 1.9a, W2 gate.
**Acceptance Criteria**:
- *Given* `fn f(a: String, b: String, c: String)`, *When* run, *Then* one finding; *Given* `fn f(&self, key: &str, value: &str)` (borrowed pair), *Then* none (only owned/by-value primitives counted; `self` excluded).
- *Given* the same shape in `impl From<X> for Y`, *Then* none.
- Go results unchanged: *Given* Go corpus before/after, *Then* identical findings.
**Files**: `src/checkers/primitive_obsession.rs`, `src/config.rs`, `src/rust_parity.rs`, `docs/go-primitive-obsession-false-positives.md` (real existing path; extend it with a Rust section rather than creating a new file)

##### Task 3.2a: Spec extraction (M; Files: `src/checkers/primitive_obsession.rs`, `src/checkers/mod.rs`, `src/config.rs` (Go entry test only), `scripts/check-node-kind-completeness.sh`)
- `PrimitiveSpec { function_kinds, param_extractor, primitive_set }` for Go; spec-parameterised checker with `language()` per instance (ADR-001); Go entry `primitive-obsession` unchanged; Go tests green.
##### Task 3.2b: Rust spec + sibling registration `primitive-obsession-rust` (S)
- Register a new sibling entry in `rust_checks()` (scope `**/*.rs`); parity rows `primitive-obsession-rust` `Supported{ScopeGlob}`, `primitive-obsession` `Supported{Sibling(..)}`. Primitives `i8..u128, isize, usize, f32, f64, bool, char, String`; unwrap by-value only; overlap with `long-parameter-list` documented.
##### Task 3.2c: Fixtures (S)
##### Task 3.2d: Go regression gate (S)
- `kubernetes/kubernetes` plus `tstapler/stapler-squad` before/after identical, plus the whole-registry diff gate (Task 1.6d) with an empty expected diff for the spec-extraction commit and the named diff for the sibling registration. Files: `docs/rust-parity-expected-diff/`, `docs/go-primitive-obsession-false-positives.md` (record only).
##### Task 3.2e: Rust corpus and transcript backtest, judged sample (M)
- Run the Task 1.6a script on servo, deno, ripgrep; independent judge, owner spot-check before registration, ADR-006 Wilson decision (default or opt-in), timing line. Files: `docs/backtest-triage/*/primitive-obsession-rust.jsonl`, `src/config.rs` (default/opt-in registration), `src/rust_parity.rs` (row reach).
##### Task 3.2f: FP doc (S)
- Rust section in the existing `docs/go-primitive-obsession-false-positives.md` with the backtest record (glossary) and known limits (overlap with `long-parameter-list`, newtypes already used). Files: `docs/go-primitive-obsession-false-positives.md`.

### Epic 4: Error-idiom family
**Goal**: Rust equivalents of `go-error-context`, `go-ignored-error`/`java-ignored-error`, `java-lost-exception-cause`, and `sentinel-return`, with FP discipline: **all four start opt-in** (`?`, `let _ =` and `map_err` idioms are context-dependent) and are promoted to default only if they pass the ADR-006 Wilson rule. Names follow ADR-001's suffix rule: `error-context-rust`, `ignored-error-rust`, `lost-error-cause-rust`, `sentinel-return-rust`. The Go/Java entries get `Supported{OptIn(..)}` rows, switching to `Supported{Sibling(..)}` only if a sibling is promoted to default.

#### Story 4.0: Shared Rust error-pattern helpers
**As a** checker author, **I want** one place for `match Err(..)` arm detection, receiver allow-list and `anyhow`/`eyre`/`thiserror` detection, **so that** 4.1-4.4 agree.
**Acceptance Criteria**:
- *Given* `match r { Err(_) => {} Ok(v) => v }`, *When* `err_arms(match_node)` runs, *Then* it returns one arm with an empty body.
- *Given* a file with `use anyhow::Context;`, *When* `uses_context_crate` runs, *Then* true; a `thiserror`-only file is false.
**Depends on**: 1.1, 1.5, 1.6, 1.7, 1.9a (which creates `src/checkers/rust_errors.rs`; this story only extends it with the error-pattern helpers, so the file has one creator), W2 gate.
**Files**: `src/checkers/rust_errors.rs` (extended; created by Task 1.9a), `src/checkers/mod.rs`

##### Task 4.0a: Helper module (S)
- Extend `src/checkers/rust_errors.rs` (created by Task 1.9a) with `err_arms`, the receiver allow-list and `uses_context_crate`; new files `error_context_rust.rs`, `ignored_error_rust.rs`, `lost_error_cause_rust.rs`, and `sentinel_return_rust.rs` (Story 4.4) use `RustKind` and are added to `scripts/check-node-kind-completeness.sh`.
##### Task 4.0b: Tests with node-kind probes (S)

#### Story 4.1: `error-context-rust` (passthrough `?`)
**Depends on**: 4.0, 1.6b (occurrence data), 1.8 (opt-in enablement path), 1.9a, W2 gate.
**Precondition (gate before any code)**: `research/pitfalls.md` 2.3 and requirements Out of Scope require a confirmed occurrence. Task 4.1a0 counts bare-`?`-without-context occurrences in Rust transcript edits (Task 1.6b data) and the corpus. Like the rest of the family, the check is always registered **opt-in first** (`NON_DEFAULT_PARITY` `Supported{OptIn}`); if no transcript occurrence is confirmed the doc also says the justification is corpus-only evidence, not transcript evidence; if neither source shows the pattern, demote the row to `Planned(#issue)` (approval needed, D6) and skip 4.1b/4.1c.
**Acceptance Criteria**:
- *Given* a file using `anyhow` with `.context("x")?` on three lines and a bare `read(p)?` in `pub fn load`, *When* run, *Then* one finding on the bare `?`.
- *Given* a file with only bare `?` and no context use, or a `thiserror` `#[from]` conversion, *Then* zero findings.
- *Given* `main`, tests, `build.rs`, then zero.
**Files**: `src/checkers/error_context_rust.rs` (new), `src/config.rs`, `docs/error-context-rust-false-positives.md`

##### Task 4.1a0: Occurrence gate (XS)
- Also count `.unwrap()`/`.expect(` in production code across Rust transcript edits (Task 1.6b data) and record the count and date in `docs/rust-parity.md`: the requirements example "`unwrap`/`expect` context" is a Rust-specific check with no counterpart elsewhere, so requirements Out of Scope applies and it becomes a story only if occurrences are confirmed (D6).
##### Task 4.1a: Checker + registration (S)
- Registry entry (`inventory::submit!` or the registry the story confirms) so the checker resolves by name; opt-in means no `rust_checks()` entry, and a promotion later adds the `native_check(...)` entry (DoD-P 5).
##### Task 4.1b: Fixtures + probes (S)
##### Task 4.1c: Backtest + FP doc (M; Files: `docs/error-context-rust-false-positives.md`, `docs/backtest-triage/*/error-context-rust.jsonl`, `src/config.rs`, `src/rust_parity.rs`); starts opt-in, promote only if the ADR-006 Wilson rule passes

#### Story 4.2: `ignored-error-rust` (explicit discard)
**Depends on**: 4.0, 1.8, 1.9a, W2 gate.
**Acceptance Criteria**:
- *Given* `let _ = std::fs::write(p, b);`, *When* run, *Then* one finding; *Given* `let _ = tx.send(1);` or `let _ = writeln!(s, "x");`, *Then* none (allow-list).
- *Given* `Err(_) => {}` with no comment, *Then* one finding; with a comment on it, none.
- *Given* `#[must_use]` bare statement, *Then* none (rustc's lint owns it).
**Files**: `src/checkers/ignored_error_rust.rs`, `src/config.rs`, `docs/ignored-error-rust-false-positives.md`

##### Task 4.2a: Checker (S)
##### Task 4.2b: Fixtures + probes (S)
##### Task 4.2c: Backtest + FP doc; starts opt-in, promote only if the ADR-006 Wilson rule passes (M; Files: `docs/ignored-error-rust-false-positives.md`, `docs/backtest-triage/*/ignored-error-rust.jsonl`, `src/config.rs`, `src/rust_parity.rs`)

#### Story 4.3: `lost-error-cause-rust`
**Depends on**: 4.0, 1.8, 1.9a, W2 gate.
**Acceptance Criteria**:
- *Given* `.map_err(|_| MyError::Parse)?`, *When* run, *Then* one finding; *Given* `.map_err(|e| MyError::Parse(e))` or `.map_err(MyError::Io)`, *Then* none.
- *Given* the function being an API-edge `pub fn` returning an opaque error type documented as opaque (`// kibitzer:ignore`), *Then* suppressed by the existing directive.
**Files**: `src/checkers/lost_error_cause_rust.rs`, `src/config.rs`, `docs/lost-error-cause-rust-false-positives.md`

##### Task 4.3a: Checker (S)
##### Task 4.3b: Fixtures + probes (S)
##### Task 4.3c: Backtest + FP doc (M; Files: `docs/lost-error-cause-rust-false-positives.md`, `docs/backtest-triage/*/lost-error-cause-rust.jsonl`, `src/config.rs`, `src/rust_parity.rs`); starts opt-in, promote only if the ADR-006 Wilson rule passes

#### Story 4.4: `sentinel-return-rust`
**As a** maintainer, **I want** the narrow numeric-sentinel form only, **so that** `Option::None` contracts do not fire.
**Depends on**: 4.0, 1.6d (shared `sentinel_return` engine), 1.8, 1.9a, W2 gate; non-Rust corpus repos per DoD-P 7d.
**Acceptance Criteria**:
- *Given* `fn idx(s: &str) -> i32 { match parse(s) { Ok(v) => v, Err(_) => return -1 } }`, *When* run, *Then* one finding.
- *Given* `fn f() -> Option<u8> { match g() { Err(_) => return None, ... } }`, *Then* none.
- *Given* `fn f() -> i32 { g().unwrap_or(-1) }`, *Then* one finding (new walker, Task 4.4b).
- *Given* `fn f() -> i32 { match g() { Ok(v) => v, Err(_) => -1 } }` (tail expression, no `return`), *Then* one finding (new walker); the existing walker would miss it.
- Existing sentinel checkers unchanged: *Given* Java/Kotlin/JS/TS/Python test suites, *Then* green and corpus identical before/after.
**Files**: `src/checkers/sentinel_return.rs`, `src/checkers/sentinel_return_rust.rs` (new), `src/config.rs`, `src/rust_parity.rs`, `docs/sentinel-return-false-positives.md`

##### Task 4.4a: `LangSpec` extension (M; Files: `src/checkers/sentinel_return.rs`, `src/checkers/mod.rs`, `src/config.rs` (existing-entry tests only), `scripts/check-node-kind-completeness.sh`)
- Add optional `error_arm_predicate` (`match_arm` with `Err` pattern) and a `SentinelKinds` bitset (`Null`, `None`, `NegativeInt`, `MaxInt`; the glossary's numeric sentinel is a negative literal or a `MAX` constant, `0` is excluded for FP reasons) consumed by `sentinel_value`; the existing five specs keep today's set so Java/Kotlin/JS/TS/Python corpus output is byte-identical; non-Rust specs set `None` for the predicate.
##### Task 4.4b: New Rust sentinel walker + numeric-only spec (M; Files: `src/checkers/sentinel_return_rust.rs` (new), `src/checkers/sentinel_return.rs`, `src/checkers/rust_errors.rs`, `src/config.rs`, `src/rust_parity.rs`)
- Costed as a new walker, not data: the shared walker only matches `return_kinds` nodes under a `catch_kinds` ancestor (`sentinel_return.rs:36-41`). The Rust walker handles `return -1` inside an `Err(_)` arm, `Err(_) => -1` tail expressions, and `unwrap_or(-1)`; `None` excluded. ADR-001's "one engine" claim is relaxed for this checker: shared spec/types, Rust-specific walker.
##### Task 4.4c: Fixtures + probes (S)
##### Task 4.4d: Cross-language regression and whole-registry diff gate (S)
- Java/Kotlin/JS/TS/Python suites green; corpus output byte-identical on `apache/cassandra` (Java), `microsoft/vscode` (TS) and a Python/Kotlin corpus repo from `docs/backtest-repos.md` (DoD-P 7d); whole-registry diff gate (DoD-P 7f) with the named expected diff. Gaps (tail-expression or `unwrap_or` forms not covered by any other-language corpus) are stated. Files: `docs/rust-parity-expected-diff/`, `docs/sentinel-return-false-positives.md` (record only).
##### Task 4.4e: Rust corpus and transcript backtest, judged sample (M)
- servo, deno, ripgrep; independent judge, owner spot-check before registration, ADR-006 Wilson decision; starts opt-in, promote only if the rule passes. Files: `docs/backtest-triage/*/sentinel-return-rust.jsonl`, `src/config.rs`, `src/rust_parity.rs`.
##### Task 4.4f: Sentinel FP doc (S)
- Rust section in `docs/sentinel-return-false-positives.md`: backtest record, numeric-only narrowing, `None`/`0` exclusions, limits. Files: `docs/sentinel-return-false-positives.md`.

### Epic 5: Trait-relation checks
**Goal**: Use the new `Implements`/`Extends` edges.

#### Story 5.1: `pull-up-method` via trait default methods
**As a** Rust user, **I want** duplicated method bodies across `impl Trait for X` flagged, **so that** I move them to a default method.
**Depends on**: 1.1, 1.2 (incl. 1.2c, 1.2e), 1.4 (incl. 1.4e), 1.5, 1.6d, 1.7, 1.9a, W2 gate; DoD-P 7d non-Rust corpus repos.
**Acceptance Criteria**:
- *Given* `trait Shape { fn name(&self) -> String; }` with `impl Shape for A` and `impl Shape for B` both having body `format!("{}-shape", "x")` (>= size floor), *When* run, *Then* one finding "move `name` to a default method on `Shape`".
- *Given* identical accessors `fn id(&self) -> u32 { self.id }`, *Then* none (`accesses_self == true`, the textual `self.`/`Self::` exclusion from Task 1.2c; `field_access_supports` is Go-only so there is no model-level field-access signal).
- *Given* `impl Display for A { fn fmt .. }` and `impl Debug for B { fn fmt .. }` with identical bodies, *Then* none (only methods with equal `via_trait` are compared); an inherent method and a trait-impl method of the same name do not merge.
- *Given* the trait already has a default for `name` (an `in_trait_default` symbol under the trait), or the impls are `is_test_code`, *Then* none.
- Go/TS/Java/Kotlin findings unchanged (before/after).
**Files**: `src/pull_up_common.rs`, `src/pull_up_method.rs`, `src/hierarchy_checks.rs` (`methods_of`), `src/arch_model.rs`, `src/rust_parity.rs`, `docs/pull-up-method-false-positives.md`, `docs/hierarchy-cleanup-checks.md`

##### Task 5.1a: Restructure `pull_up_common` sibling grouping (M; Files: `src/pull_up_common.rs`, `src/pull_up_method.rs`, `src/hierarchy_checks.rs` (`methods_of`), `src/arch_model.rs` (`via_trait` read only), `src/rust_parity.rs`)
- Refactor-first: extract "sibling groups by supertype" in `pull_up_common::find_pull_up_candidates` (`pull_up_common.rs:62`; shared with `pull-up-field` and `pull-up-constructor-body`) into a strategy: the existing `Extends`-over-`SymbolKind::Type` strategy (Go/TS/Java/Kotlin, via `resolved_extends`/`methods_of`) and a new `Implements`-over-`Interface` strategy where "supertype doesn't declare it" means no `in_trait_default` symbol of that name under the trait. The group `Key` includes `m.params`, and in the `Implements` strategy also `via_trait`, so Display `fmt` and Debug `fmt` never share a group (`via_trait` joins the `pull_up_common` group `Key`; the existing strategy leaves it `None`). This depends on Story 1.2 (E5 depends on 1.2, 1.2c, 1.4, 1.1). Go/TS/Java/Kotlin before/after gate first; reuse body-hash normalization.
##### Task 5.1b: Fixtures + probes (S) (incl. blanket impl, external-type impl, derive no-edge)
##### Task 5.1c: Cross-language before/after (S): Go/TS/Java/Kotlin corpus repos (for example `apache/cassandra`, `microsoft/vscode`) identical, plus the whole-registry diff gate (DoD-P 7d, 7f)
- Files: `docs/rust-parity-expected-diff/`, `docs/pull-up-method-false-positives.md` (record only).
##### Task 5.1d: Rust corpus backtest, judged sample (M) (transcripts cannot test cross-file checks faithfully; say so)
- servo, deno, ripgrep; independent judge, owner spot-check before registration, ADR-006 Wilson decision, timing line. Files: `docs/backtest-triage/*/pull-up-method.jsonl`, `src/rust_parity.rs`, `src/config.rs` (only if the decision changes registration).
##### Task 5.1e: Pull-up FP doc update (S)
- Rust section in `docs/pull-up-method-false-positives.md` and the Rust column of `docs/hierarchy-cleanup-checks.md` for `pull-up-method`. Files: `docs/pull-up-method-false-positives.md`, `docs/hierarchy-cleanup-checks.md`.

#### Story 5.2: Supertypes/subtypes verification and docs
**Depends on**: 1.4 (incl. 1.4d), 1.5, 1.7, W2 gate.
**Acceptance Criteria**:
- *Given* the Story 1.4 fixtures, *When* `list_supertypes(C)` runs, *Then* it returns `A, B`; `list_subtypes(Repo)` returns `Db`.
- *Given* `docs/hierarchy-cleanup-checks.md`, *Then* its Languages column lists Rust per check (Supported / N/A with reason).
**Files**: `src/mcp.rs`, `docs/hierarchy-cleanup-checks.md`

##### Task 5.2a: MCP end-to-end test on a corpus repo (S) (ripgrep traits)
- Also record the measured resolved/unresolved fraction of Rust `type_edges` on ripgrep and servo (recall caveat, ADR-003) in `docs/hierarchy-cleanup-checks.md`, not only toy fixtures.
##### Task 5.2b: Update hierarchy doc table (XS)

---

## Phase 3: Call graph (late, gated)

### Epic 6: Rust call graph (`list_callers`/`list_callees`, `push-down-method`)
**Goal**: Decide with evidence whether Rust call resolution is viable, then implement or record Planned rows (ADR-004).

#### Story 6.1: Spike and go/no-go
**As a** project owner, **I want** a measured resolution rate, **so that** I choose go or no-go on data.
**Depends on**: 1.1, 1.4 (type edges), 1.6, 1.7, W2 gate; runs in parallel with Epics 2-4. Spike cost is the sum of its own task classes: 6.1a M (130k) + 6.1b M (130k) + 6.1c S (55k) = 315k raw, not the earlier 150k.
**Acceptance Criteria**:
- *Given* ripgrep (110 `.rs`), *When* the spike resolver runs over all `call_expression`s, *Then* the report states resolved/unresolved/ambiguous counts per category (free fn, `Type::method`, `self.method`, `recv.method`, trait dispatch) and the rate of correct resolution on a 50-call manual sample.
- Go threshold stated up front: >= 70% of free-fn + `Type::method` + `self.method` calls resolved correctly on the sample; below that, NO-GO.
- *Given* the spike, *Then* it also reports feasibility of Rust field access (`self.field`) for `lcom`/`god-class` (informational Planned rows).
**Files**: `project_plans/rust-check-parity/research/call-graph-spike.md`, `decisions/ADR-004` (status updated), spike code on a scratch branch (not merged)

##### Task 6.1a: Prototype resolver on `Type::method`/free fns (M; Files: spike code on a scratch branch only: `src/symbol_extract.rs`, `src/arch_model.rs`, a scratch test file)
##### Task 6.1b: Extend to `self.method` and typed `recv.method` heuristics; measure (M; Files: the same scratch-branch files plus `project_plans/rust-check-parity/research/call-graph-spike.md` draft)
##### Task 6.1c: Report + go/no-go notification (S): applies the ADR-004 rule the owner pre-approved in D3; the owner is notified and may veto before 6.2-6.4 start

#### Story 6.2: Rust call-site extraction (conditional on GO)
**Depends on**: 6.1 (GO), 1.2c, 1.6d (gate: `symbol_extract.rs`/`arch_model.rs` are shared engines, DoD-P 7d, 7f), 1.7, 1.9a, W2 gate.
**Acceptance Criteria**:
- *Given* `fn a() { b(); S::c(); self.d(); } ` with `b`, `S::c`, `S::d` defined, *When* the model is built, *Then* `call_edges` contain `a -> b`, `a -> S::c`, `a -> S::d`; unresolved calls are emitted as unresolved, not guessed.
- `call_graph_supports(Rust)` true; `is_pure_delegation`/`is_constant_return` populated at `symbol_extract.rs:545-556`.
**Files**: `src/symbol_extract.rs`, `src/arch_model.rs`; update the pinned tests that assert Rust has no call-graph data: `symbol_extract.rs:3430` (`is_constant_return_false_for_rust_even_with_a_literal_body`) and `:3540`

##### Task 6.2a: Free-fn and path calls (M; Files: `src/symbol_extract.rs`, `src/arch_model.rs`, `scripts/check-node-kind-completeness.sh`)
##### Task 6.2b: Method calls via `field_expression` with receiver heuristics (M; Files: `src/symbol_extract.rs`, `src/arch_model.rs`)
##### Task 6.2c: `is_pure_delegation`/`is_constant_return` for Rust + macro-skip tests (S)

#### Story 6.3: MCP wiring (conditional on GO)
**Depends on**: 6.2, 1.5 (the `list_callers`/`list_callees` `FEATURE_PARITY` rows), 1.7, W2 gate.
**Acceptance Criteria**:
- *Given* ripgrep, *When* `list_callers` is called for a known fn, *Then* JSON lists callers and an `unresolved` count; the tool description no longer says "Go/TS/JS only".
**Files**: `src/mcp.rs`

##### Task 6.3a: Enable + tests (S)
##### Task 6.3b: Call-graph-dependent checks regression: `unreferenced-private-symbol` stays N/A (rustc `dead_code`), `single-call-site-delegation`/`remove-middle-man` re-evaluated against call edges (their `Implements` exposure was already audited in Task 1.4c); any that begin firing on Rust get explicit allow-list entries (S)

#### Story 6.4: `push-down-method` via trait defaults (conditional on GO **and** a measured-count gate)
**Gate (Task 6.4a0, before any checker code)**: `push-down-method` stays `NotApplicable` (research/features.md 3.3: trait methods cannot be pushed down; pitfalls 2.9 allows only a narrow trait-default case backed by a measured count). Count, across servo, deno and ripgrep, trait default methods that are overridden by or called from exactly one implementor. The checker is built only if the count is >= 10 distinct sites across >= 2 repos AND a seeded read of 10 of them shows >= 6 are plausible pushes; otherwise the row stays `NotApplicable` with the count and date recorded in the parity table and `docs/rust-parity.md`. The gate rule is pre-approved in decision D5; the owner is notified of the result.
**Depends on**: 6.2, 6.3 (GO); gate Task 6.4a0 first; 1.6d, 1.7, 1.9a, W2 gate.
**Acceptance Criteria** (apply only if the gate passes):
- *Given* a trait default method called only from `impl T for X` of 3 impls where only X overrides or uses it, *When* run, *Then* one finding; otherwise none.
- DoD-P applies (backtest, FP doc).
**Files**: `src/push_down_method.rs` (the real location), `src/config.rs`, `src/rust_parity.rs`, `docs/push-down-method-false-positives.md`

##### Task 6.4a0: Measured-count gate (S)
##### Task 6.4a: Checker branch in `push_down_method.rs` (M, only if gate passes; Files: `src/push_down_method.rs`, `src/config.rs`, `src/rust_parity.rs`)
##### Task 6.4b: Fixtures + probes (S)
##### Task 6.4c: Backtest + FP doc (M; Files: `docs/push-down-method-false-positives.md`, `docs/backtest-triage/*/push-down-method.jsonl`, `src/rust_parity.rs`)

#### Story 6.5: NO-GO fallback
**Depends on**: 6.1 (NO-GO), 1.5, W2 gate.
**Acceptance Criteria**:
- *Given* a NO-GO decision, *When* the parity table is updated, *Then* `list_callers`/`list_callees` rows are `Planned("#NNN: call-graph resolution below threshold, see call-graph-spike.md")` (`push-down-method` stays `NotApplicable`) and the matrix doc repeats the reason. An owner-approved NO-GO satisfies the amended requirements metric ("implemented, or recorded as Planned with issue ref and owner-approved NO-GO").
**Files**: `src/rust_parity.rs`, `docs/rust-parity.md`

##### Task 6.5a: Planned rows + issue (XS)

---

## Phase 4: Deferred tier and close-out

### Epic 7: Deferred tier
**Goal**: Ship every deferred item that becomes feasible once the Epic 1 gates land (8 checks, plus the `consolidate-conditional`/`remove-control-flag` rules), and give every remaining gap a tracked, owner-approved home. See "Deferral dispositions (Owner decision D6)" for the per-item Implement / Planned call. Story order in this file: 7.1, 7.2, then 7.3-7.7; execution order is 7.1, 7.3-7.7, and 7.2 last (it verifies every row).

#### Story 7.1: `consolidate-conditional` and `remove-control-flag` for Rust
**Depends on**: 1.1, 1.5 (parity rows), 1.6, 1.6d (`rules.rs` is a shared engine, DoD-P 7f; Task 7.1c needs the whole-registry gate), 1.7, 1.9a, W2 gate.
**Acceptance Criteria**:
- *Given* two consecutive `if x { return 5; }` guards, *When* `syntax-rules-rust` runs (same registered check, new rules; no new name), *Then* one `consolidate-conditional` finding (currently none, VERIFIED in features.md 3.2).
- *Given* `let mut done = false; while !done { done = true; }`, *Then* one `remove-control-flag` finding.
- *Given* the same code in `#[cfg(test)]`, *Then* none.
**Files**: `src/checkers/rules.rs`, `docs/syntax-rules.md`

##### Task 7.1a: Lift the Go gate at `rules.rs:1603` behind a `LangRuleConfig` field (S; Files: `src/checkers/rules.rs`)
##### Task 7.1b: Rust implementations + fixtures + probes (S; Files: `src/checkers/rules.rs`, `src/rust_parity.rs`)
##### Task 7.1c: Regression and whole-registry diff gate (S)
- Go/TS/Java/Kotlin/Python `syntax-rules` output byte-identical on the corpus repos, plus the whole-registry diff gate (`rules.rs` is shared) with the named expected diff (only `syntax-rules-rust`). Files: `docs/rust-parity-expected-diff/`, `docs/syntax-rules.md` (record only).
##### Task 7.1d: Rust corpus and transcript backtest, judged sample (M)
- servo, deno, ripgrep per sub-rule; the two sub-rules ship under `syntax-rules-rust`, so a rule that fails the ADR-006 Wilson rule is gated off by a `LangRuleConfig` default rather than a new check (Go's `consolidate-conditional` was "debatable"). Files: `src/checkers/rules.rs` (default gate only), `docs/backtest-triage/*/syntax-rules-rust.jsonl`, `src/rust_parity.rs`.
##### Task 7.1e: Syntax-rules FP doc (S)
- Rust section for the two sub-rules with the backtest record. Files: `docs/syntax-rules.md` (the only syntax-rules doc, VERIFIED by `ls docs | grep syntax-rules`; the Rust backtest record goes in a new section there).

#### Story 7.2: Verify Planned rows against tracking issues and owner approval (runs last in Epic 7)
(The umbrella issue and the owner decision request come from Task 1.5e; this story refines to per-epic issues, verifies, and confirms approvals.)
**Depends on**: the Epic 6 go/no-go (Story 6.1, and Story 6.5 if NO-GO), Task 7.3b (decides whether `lcom`/`god-class`/`extract-superclass` are `Supported` or `Planned`), Stories 7.4-7.7, and Task 1.8a (the `Planned` rows' `(see #N)` field reads the numbers this story finalizes), plus the W2 gate (inherited through 7.4-7.7 and stated here for completeness). **Delivery**: this story is PR E7-f (the sixth E7 slice), merged last in Epic 7.
**Acceptance Criteria**:
- *Given* each row still `Planned` after Stories 7.3-7.7 and Epic 6 (expected: `go-encapsulate-variable`, `feature-envy`, `isp-fat-interface`, `single-call-site-delegation`, `remove-middle-man`, `remove-setting-method`, `affected`, split/refactor ops, and `list_callers`/`list_callees` if E6 is NO-GO; the last three are `FEATURE_PARITY` rows), *When* the guard runs, *Then* each row carries `#NNN` of an open GitHub issue (a per-epic issue split out of the umbrella) with a one-line blocker, `gh issue view` on each number is run and its state shown, AND the `docs/rust-parity.md` approval column records the owner's D6 approval for it; any unapproved `Planned` row fails this story and Story 8.1.
- *Given* each item the plan moved from `Planned` to Implement (the Go-registered names `go-bulk-fetch-linear-scan`, `go-table-driven-test-candidate`, `go-package-size`, `split-loop-go`, `test-no-assertion-go`/`-python`/`-kotlin`, plus `extract-superclass`, `lcom`, `god-class`; each is served by its Rust sibling `bulk-fetch-linear-scan-rust`, `table-driven-test-candidate-rust`, `package-size-rust`, `split-loop-rust`, `test-no-assertion-rust`, or by `ExtractorEmits("field_accesses")` for the three model checks), *When* the guard runs, *Then* its row is `Supported` with a `RUST_FIXTURES` entry, or, only if its gate failed (Task 7.3b), `Planned` with approval as above.
**Files**: `src/rust_parity.rs`, `docs/rust-parity.md`

##### Task 7.2a: Create per-epic issues from the umbrella and refresh blockers (`gh`, covered by the Task 1.5e approval) (S)
##### Task 7.2b: Verify every `Planned` number resolves to an open issue and carries owner approval (XS)

#### Story 7.3: Rust field accesses by textual `self.<field>` scan
**As a** maintainer of the model checks that need field accesses, **I want** Rust field accesses available in the model, **so that** `lcom`, `god-class` and `extract-superclass` can run on Rust.
**Depends on**: 1.2c, 1.6d, 1.7 (per-check budget), 1.7b (robustness caps for the textual scan), W2 gate.
**Acceptance Criteria**:
- *Given* `impl A { fn f(&self) -> u8 { self.x + self.y } fn g(&mut self) { self.x = 1; } }`, *When* the model is built, *Then* the existing field-access data records `f -> {x, y}` and `g -> {x}`; accesses in macro bodies and `#[cfg(test)]` are not recorded; `field_access_supports(Rust)` is true and the Go path is unchanged.
- Recall gate (Task 7.3b): *Given* ripgrep and servo, *When* a seeded sample of 30 methods with field accesses is hand-checked, *Then* recall >= 80% and precision >= 90%; otherwise the dependent checks stay `Planned (needs approval)` and the gate result is recorded.
- Whole-registry diff gate: every other consumer of field accesses (`feature_envy`, `remove_setting_method`, `encapsulate_variable`, `extract_class`) is audited like Task 1.4c; any that begins firing on Rust is allow-listed, and the expected-diff list names only the intended checks.
**Files**: `src/symbol_extract.rs`, `src/arch_model.rs`, `src/rust_parity.rs`, `docs/rust-parity.md`

##### Task 7.3a: Textual field-access extraction (M; Files: `src/symbol_extract.rs`, `src/arch_model.rs`, `src/rust_syntax.rs`, `src/cache.rs` (schema stamp), `scripts/rust-backtest.sh` (benchmark mode))
- Extraction only; the consumer audit moved to Task 7.3c. Includes a servo-sized-file benchmark of the field-access scan (as Task 1.2c does for `accesses_self`): the extraction cost on the largest `.rs` file in servo must fit the Task 1.7a per-check budget before 7.3a merges, with the timing line recorded.
##### Task 7.3c: Field-access consumer audit and allow-lists (S, audit then at most three edits; runs after 7.3a and before 7.3b)
- Audit `feature_envy`, `remove_setting_method`, `encapsulate_variable`, `extract_class` on Rust fixtures like Task 1.4c (audit table appended to `docs/rust-parity.md`); add an allow-list only for a consumer that would begin firing on Rust, and if more than three need edits, split the rest at the PR boundary. Files: `docs/rust-parity.md`, `src/feature_envy.rs`, `src/encapsulate_variable.rs` (only the flagged consumers; `docs/rust-parity-expected-diff/`).
##### Task 7.3b: Recall/precision gate on ripgrep and servo + whole-registry diff gate (S; runs after 7.3c; Files: `docs/rust-parity.md` (gate result), `docs/rust-parity-expected-diff/`, `scripts/rust-backtest.sh`)

#### Story 7.4: `lcom`, `god-class`, `extract-superclass` for Rust (conditional on Task 7.3b)
**As a** Rust user, **I want** cohesion, size and trait-extraction signals, **so that** the structural checks reach Rust.
**Depends on**: 7.3 including Task 7.3b passing (if the gate fails this story does not run; see the effort delta in "Effort estimate"), Story 2.1/2.2 (Rust `ComplexitySpec` for WMC), Task 1.6d, 1.7, 1.9a, W2 gate.
**Acceptance Criteria**:
- *Given* a Rust struct whose `impl` methods split into two groups that touch disjoint fields, *When* `lcom` runs, *Then* one finding; *Given* a cohesive struct, *Then* none.
- *Given* a struct with many methods, high summed complexity and heavy foreign-field access, *When* `god-class` runs, *Then* one finding; trait-impl methods and `#[cfg(test)]` are excluded via `in_trait_impl`/`is_test_code`.
- *Given* two types with overlapping method names and shared field accesses, *When* `extract-superclass` runs, *Then* one finding worded as "extract a trait"; opt-in expected (features rates the value low).
- Go behavior byte-identical (these are shared model checks; the whole-registry diff gate and DoD-P 7d apply). Registered checks keep one name per model-check rule (no sibling, so Rust is not independently disableable; documented in `docs/rust-parity.md`).
**Files**: `src/architecture_checks.rs` (`lcom`, near `:943`), `src/god_class.rs`, `src/extract_superclass.rs`, `src/rust_parity.rs`, `docs/lcom-false-positives.md`, `docs/god-class-false-positives.md`, `docs/extract-superclass-false-positives.md` (new FP docs)

##### Task 7.4a: `lcom` Rust arm (M; Files: `src/architecture_checks.rs`, `src/arch_model.rs` (read), `src/rust_parity.rs`)
##### Task 7.4b: `god-class` Rust arm using the Rust `ComplexitySpec` and field accesses (M; Files: `src/god_class.rs`, `src/checkers/complexity.rs` (WMC accessor only), `src/rust_parity.rs`)
##### Task 7.4c: `extract-superclass` Rust arm (S; Files: `src/extract_superclass.rs`, `src/rust_parity.rs`)
##### Task 7.4d: `lcom` fixtures, corpus + transcript backtest, `docs/lcom-false-positives.md`, parity row (M; Files: `docs/lcom-false-positives.md`, `docs/backtest-triage/*/lcom.jsonl`, `src/rust_parity.rs`, `src/architecture_checks.rs` (fixtures))
##### Task 7.4e: `god-class` fixtures, corpus + transcript backtest, `docs/god-class-false-positives.md`, parity row (M; Files: `docs/god-class-false-positives.md`, `docs/backtest-triage/*/god-class.jsonl`, `src/rust_parity.rs`, `src/god_class.rs` (fixtures))
##### Task 7.4f: `extract-superclass` fixtures, corpus + transcript backtest, `docs/extract-superclass-false-positives.md`, parity row (S; Files: `docs/extract-superclass-false-positives.md`, `docs/backtest-triage/*/extract-superclass.jsonl`, `src/rust_parity.rs`)
- Tasks 7.4d-f are independent (own fixtures, own judged FP sample, own ADR-006 decision), so they can run in parallel; each is 3-5 files: its checker file, `src/rust_parity.rs`, its FP doc, its triage shards.

#### Story 7.5: `package-size-rust` (Rust sibling of `go-package-size`)
**Depends on**: 1.1, 1.5, 1.6, 1.6d (spec extraction of a shared architecture check), 1.7, 1.9a, W2 gate. Independent of 7.3/7.4, so it may start in W2 (right after the gate).
**Acceptance Criteria**:
- *Given* a crate with a module whose `.rs` files sum above the threshold, *When* `package-size-rust` runs (new sibling, pinned: the existing engine `package-size`, `architecture_checks.rs:323`, filters to `.go`, and the default entry is registered as `go-package-size`, `config.rs:1005`, so a Rust sibling is required; ADR-001), *Then* one finding naming the module key from `graph.file_packages` and showing measured lines vs threshold; test and generated files are excluded.
- *Given* the Go corpus, *Then* output is byte-identical (`architecture_checks.rs:344` spec extraction, DoD-P 1).
**Files**: `src/architecture_checks.rs`, `src/config.rs`, `src/rust_parity.rs`, `docs/package-size-rust-false-positives.md`

##### Task 7.5a: Spec extraction and Rust sibling `package-size-rust` (S)
- Record the pinned names in the task: registered Go entry `go-package-size`, engine `package-size`, new sibling `package-size-rust` (an `whole_repo_check("package-size-rust", ..)` entry beside `go-package-size`); parity rows use `go-package-size` (`Sibling` or `OptIn("package-size-rust")`) and `package-size-rust`.
##### Task 7.5b: Backtest + FP doc + parity rows (S)

#### Story 7.6: `test-no-assertion-rust` and `table-driven-test-candidate-rust`
**Depends on**: 1.1, 1.5, 1.6, 1.6d, 1.7, 1.9a, W2 gate. Independent of 7.3/7.4, so it may start in W2 (right after the gate).
**Acceptance Criteria**:
- *Given* `#[test] fn t() { f(); }` with no `assert*!`, no `?`-returning `Result`, no `#[should_panic]`, *When* `test-no-assertion-rust` runs, *Then* one finding; with `assert_eq!` or `-> Result<()>` using `?`, none (uses `src/test_code/rust.rs`).
- *Given* 3+ `#[test] fn` bodies identical except literals, *When* `table-driven-test-candidate-rust` runs, *Then* one finding suggesting `rstest`/a `macro_rules!` loop; two similar tests give none.
- Both ship opt-in unless they pass the ADR-006 Wilson rule (the Go analogues are opt-in/FP medium).
**Files**: `src/checkers/test_no_assertion.rs`, `src/checkers/go_table_driven_test.rs` (both VERIFIED present by `ls`; the Go table-driven checker is registered as `go-table-driven-test-candidate`, `config.rs:949`, and `test-no-assertion-go`/`-python`/`-kotlin` at `config.rs:847-849`), `src/test_code/rust.rs`, `src/config.rs`, `src/rust_parity.rs`, `docs/test-no-assertion-false-positives.md`

##### Task 7.6a: `test-no-assertion-rust` sibling (S)
##### Task 7.6b: `table-driven-test-candidate-rust` sibling with spec extraction (M; Files: `src/checkers/go_table_driven_test.rs`, `src/test_code/rust.rs`, `src/config.rs`, `src/rust_parity.rs`)
##### Task 7.6c: `test-no-assertion-rust` fixtures, corpus + transcript backtest, `docs/test-no-assertion-false-positives.md`, parity row (M; Files: `docs/test-no-assertion-false-positives.md`, `docs/backtest-triage/*/test-no-assertion-rust.jsonl`, `src/checkers/test_no_assertion.rs` (fixtures), `src/rust_parity.rs`)
##### Task 7.6d: `table-driven-test-candidate-rust` fixtures, corpus + transcript backtest, `docs/table-driven-test-candidate-false-positives.md`, parity row (S)

#### Story 7.7: `split-loop-rust` and `bulk-fetch-linear-scan-rust`
**Depends on**: 1.1, 1.5, 1.6, 1.6d, 1.7, 1.9a, W2 gate. Independent of 7.3/7.4, so it may start in W2 (right after the gate).
**Acceptance Criteria**:
- *Given* a `for` loop whose body has two independent accumulators, *When* `split-loop-rust` runs, *Then* one finding; an iterator `fold` gives none.
- *Given* `let xs = repo.list_users(); xs.iter().find(|u| u.id == id)`, *When* `bulk-fetch-linear-scan-rust` runs, *Then* one finding; a `HashMap` lookup gives none.
- Both opt-in unless they pass the ADR-006 Wilson rule; Go behavior byte-identical after spec extraction (`src/checkers/split_loop.rs`, registered as `split-loop-go`, `split_loop.rs:20`; the Go bulk-fetch check is registered as `go-bulk-fetch-linear-scan`, `config.rs:944`).
**Files**: `src/checkers/split_loop.rs`, `src/checkers/go_bulk_fetch_linear_scan.rs` (both VERIFIED present by `ls`), `src/config.rs`, `src/rust_parity.rs`, `docs/split-loop-false-positives.md` (existing, extend), `docs/go-bulk-fetch-linear-scan-false-positives.md` (new unless one exists)

##### Task 7.7a: `split-loop-rust` via spec extraction (M; Files: `src/checkers/split_loop.rs`, `src/config.rs`, `src/rust_parity.rs`, `scripts/check-node-kind-completeness.sh`)
##### Task 7.7b: `bulk-fetch-linear-scan-rust` (M; Files: `src/checkers/go_bulk_fetch_linear_scan.rs`, `src/config.rs`, `src/rust_parity.rs`, `scripts/check-node-kind-completeness.sh`)
##### Task 7.7c: `split-loop-rust` fixtures, corpus + transcript backtest, extend `docs/split-loop-false-positives.md`, parity row (M; Files: `docs/split-loop-false-positives.md`, `docs/backtest-triage/*/split-loop-rust.jsonl`, `src/checkers/split_loop.rs` (fixtures), `src/rust_parity.rs`)
##### Task 7.7d: `bulk-fetch-linear-scan-rust` fixtures, corpus + transcript backtest, `docs/go-bulk-fetch-linear-scan-false-positives.md`, parity row (M; Files: `docs/go-bulk-fetch-linear-scan-false-positives.md`, `docs/backtest-triage/*/bulk-fetch-linear-scan-rust.jsonl`, `src/checkers/go_bulk_fetch_linear_scan.rs` (fixtures), `src/rust_parity.rs`)

### Epic 8: Close-out
**Goal**: Strict guard, docs, perf SLO, and a self-review of every epic PR. E8 is its own small PR; there is no final all-in-one PR (see "Delivery: one PR per epic").

#### Story 8.1: Strict guard
**Depends on**: 1.5 (the guard), every per-check story whose row it audits (E2-E7), and Story 7.2 (per-epic issues and D6 approvals) so no row still cites the umbrella.
**Acceptance Criteria**:
- *Given* any `#TBD` row or a `Planned` without `#NNN`, *When* tests run, *Then* they fail. (The strict check is on since Story 1.5; this story confirms no flag or `#TBD` text remains.)
- *Given* the matrix doc, *Then* no `Planned` row is unapproved and no row still cites the umbrella issue where a per-epic issue exists (Story 7.2).
**Files**: `src/rust_parity.rs`
##### Task 8.1a: Grep that no `ALLOW_TBD`/`#TBD` remains (XS)
##### Task 8.1b: Full `cargo test` + `make ready` (S)

#### Story 8.2: Docs
**Depends on**: 1.8 (Task 1.8d, the `#opt-in` anchor and snippets), 1.5d (`docs/rust-parity.md` exists), 8.1 (matrix final).
**Acceptance Criteria**:
- *Given* `CLAUDE.md` "Default check catalog" paragraph, *Then* it names the Rust checks and links `docs/rust-parity.md` (only the factual catalog sentence is edited).
- *Given* `docs/plugins.md` or a new short section, *Then* clippy is documented as an optional complement.
- *Given* the `CLAUDE.md` catalog sentence, *Then* it also says that some Rust checks are opt-in and where to enable them (`docs/rust-parity.md#opt-in`, Task 1.8d).
**Files**: `CLAUDE.md`, `docs/rust-parity.md`, `docs/plugins.md`
##### Task 8.2a: Catalog paragraph + matrix link (XS)
##### Task 8.2b: Clippy-as-complement note (XS)

#### Story 8.3: Performance SLO
**Depends on**: 1.7a (budget), the per-story timing lines (DoD-P 9) and backtest records of every merged story in E2-E7, and `docs/backtest-triage/` for Task 8.3b.
**Acceptance Criteria**:
- *Given* servo and deno trees, *When* `kibitzer run` is timed on baseline worktree vs head (3 runs, median, isolated cache), *Then* the regression is reported per check and none exceeds the Task 1.7a budget; the per-story timing lines (DoD-P step 9) are aggregated here, so a regression is caught when introduced, not only at the end.
**Files**: `docs/rust-parity.md` (results section)
##### Task 8.3a: Timing run + record (S)
##### Task 8.3b: Outcome metrics report in `docs/rust-parity.md` (S)
- Record the requirements outcome metrics with commands: share of ported checks default-on vs opt-in (**denominator decided in repair round 7: every check this plan sets out to port, that is default-on + opt-in + the rows still `Planned` after Story 7.2, so a check that ends `Planned` counts against the share instead of vanishing from it**; count from `default_checks()` vs the opt-in rows vs the `Planned` rows; the `Planned (needs approval)` deferrals the owner approved in D6 are included, items documented N/A are not), pooled actionable rate per check and across the set from `docs/backtest-triage/` (the set-level rate includes every ported check's measured sample, default-on and opt-in alike, and the record also reports the default-only and opt-in-only pooled rates separately, because the 60% target equals the per-check bar and is informative only through the opt-in checks; **the opt-in-only set has its own threshold: pooled actionable rate >= 40%, below it reported as an outcome and fed to the falsifier evaluation, never a pass/fail of the feature**), the Task 1.6b Rust-edit floor and which backtests were labelled weak, and the falsifier evaluation (more than half opt-in or `Planned` means the learning is written down), each against the requirements targets (at least half default-on; pooled actionable rate at least 60%; Rust-edit floor informational). Also run and record the manual corpus-run check for the unmeasurable "silent means clean" job (requirements "Success Metrics": on servo, deno and ripgrep, every non-`Supported` default check appears in the summary counts and `notes=full` list, and no `Supported` check is missing from N) and state that no production signal exists for it. Files: `docs/rust-parity.md`.

#### Story 8.4: Self-review and per-epic draft PRs
**Depends on**: the PR it reviews at each point (8.4b runs per epic PR as it opens; 8.4a's final read-through needs every epic PR merged, so it follows 8.1-8.3).
**Acceptance Criteria**:
- *Given* each epic PR (E1-a ... E8) as it is opened, *When* adversarial self-review runs (every FP-doc claim has a command/output, every cross-reference exists), *Then* findings are fixed before the PR leaves draft; each PR is opened with `gh pr create --draft` to `master`, stays draft until the owner's go-ahead (CLAUDE.md), and `pr-ship` gates follow per MEMORY.md ordering (PR opens before Gates 2/3, stays draft, full `code:review`).
- *Given* the merged series, *When* the final read-through runs over `docs/rust-parity.md` and the parity tables on `master`, *Then* every claim has a source and the matrix agrees with the registries (the strict guard is green on `master`).
- *Given* any epic PR, *Then* `git diff --shortstat` (excluding `docs/` and triage shards) stays within ~1.5k changed lines, or the PR was split.
**Files**: PRs only
##### Task 8.4a: Adversarial re-read of docs and parity table per PR and on `master` after the last merge (S)
##### Task 8.4b: Draft PR per epic + full `code:review` (S)

---

## Phase 3 repair log

Resolved from `architecture-review.md` (B1-B3, concerns) and `adversarial-review.md` (B1-B3, concerns, minors).

| Review item | Resolution in this plan |
|---|---|
| Arch B1 / Adv B2 (registration) | ADR-001 amended: per-language sibling checkers (`file-complexity-rust`, `primitive-obsession-rust`, `error-context-rust`, `ignored-error-rust`, `lost-error-cause-rust`, `sentinel-return-rust`), suffix naming rule, `language()` kept per instance, `disabled` independence tested. "Widen existing entry" removed from DoD-P, Tasks 2.1a/2.2b/3.2b. |
| Arch B2 / Adv B1 (parity guard) | ADR-002 redesigned: `DEFAULT_PARITY`/`NON_DEFAULT_PARITY`, `Reach{ScopeGlob,Sibling,ExtractorEmits,OptIn}`, `RUST_FIXTURES` firing proof, nonexistent whole-repo gate dropped, ADR-006 reconciled. Story 1.5, parity classification, Story 7.2 rewritten. |
| Arch B3 / Adv B3, C6 (model-level skip) | New Task 1.2c/1.2d: `in_trait_impl`, `is_test_code`, `via_trait`, `in_trait_default`, `accesses_self` on `SymbolNode`; trait default methods and `methods_of` merge handled; E5/E3/1.4 depend on it; Display/Debug negative fixture. |
| Typed kinds (arch concern 1) | DoD-P step 2: `RustKind` + `scripts/check-node-kind-completeness.sh`; `to_sexp` probe only for kinds `RustKind` lacks. |
| Story 5.1 shape (arch concern 2) | Task 5.1a is a restructure of `pull_up_common` with a Go/TS/Java/Kotlin gate; Files corrected. |
| Task 1.4c (arch concern 3, Adv C1) | Allow-list dropped; replaced by an audit of ~12 `type_edges` consumers with recall caveat; 6.3b exposure evaluation moved up. |
| `declarations.rs` stale (arch concern 4) | Answered by grep (live callers); Task 1.3a fixes comment and `allow(dead_code)`; removed from open questions. |
| Cache key (arch concern 5, Adv C10) | Isolated cache per build, baseline = parent of story's first commit, self-test with known-different pair, cache-schema stamp in Task 1.2c. |
| `RustProdContext` layering (arch concern 6) | Leaf module `src/rust_syntax.rs`. |
| Sentinel scope (arch concern 7, Adv C4) | `SentinelKinds` bitset; new Rust walker Task 4.4b costed M; E4 +90k. |
| Adv C2 | `push-down-method` stays `NotApplicable` unless Story 6.4's measured-count gate (>= 10 sites across >= 2 repos, >= 6 of 10 plausible, owner confirms) passes. |
| Adv C3 | Task 4.1a0 occurrence gate; opt-in or `Planned` if no confirmed transcript occurrence. |
| Adv C5 | `requirements.md` success metric amended; ADR-004 states owner-approved NO-GO satisfies it; opt-in counts as implemented. |
| Adv C7 | DoD-P step 8 and ADR-006: independent reviewer agent judges, Wilson interval, owner spot-check list. |
| Adv C8 | Task 1.7a numeric budget (proposal +10% total / +5% per check), per-story timing (DoD-P step 9), Story 8.3 re-aggregates. |
| Adv C9 | Task 1.5e creates per-epic tracking issues at the start of Epic 1; owner approval is the first wall-clock blocker; no `#TBD`/`ALLOW_TBD`. |
| Adv C11 | Story 2.4: `RustProdContext` inside `total_complexity`, AC with cfg(test)-only complexity. |
| Adv C12 | Story 3.1: seeded positive in the real pipeline and nonzero corpus count are hard requirements. |
| Minors / nits | Glossary `lost cause` fixed; Story 1.1 AC wording fixed; doc path `docs/go-primitive-obsession-false-positives.md`; Go k8s + one other Go repo in DoD-P 7(d); pattern-param placeholder per-position unique and excluded from groups; `DEFAULT_SUPPRESSED_PAIRS` analogue stated; runtime check count overrides "65"; Story 6.2 lists `symbol_extract.rs:3430/:3540`; `push_down_method.rs` location; hotspots `:103,107,118`; status line and unresolved-question markers; naming convention unified. |

**Declined or partially taken**
- Adv B1(b) "key rows by check family": declined in favor of per-name rows with `Reach::Sibling`, which keeps the unique-name test and one row per registered name.
- Adv B1(c) "registry of `(row, fixture fn)`": taken as `RUST_FIXTURES`, but fixtures are the stories' existing positive fixtures referenced by function, not duplicated.
- Adv C10 "Cargo version bump": declined; a cache-schema stamp (Task 1.2c) plus isolated cache dirs in the harness avoid forcing a release-version change.
- Arch "add the new files to the gate's file list" is taken for new Rust files, but the exact `EXPECTED_SEAM_COUNT` change is left to implementation (depends on how many raw strings remain after `RustKind` use).
- The architecture review's skipped `kibitzer run` grounding was not redone; claims were checked with targeted greps (declarations callers, `Checker::language`, `SymbolNode`, `methods_of`).

## Repair round 2

Resolved from the `## Re-review` sections of `architecture-review.md` and `adversarial-review.md`.

| Review item | Resolution |
|---|---|
| Arch B2 remainder / Adv N1 (stale-row registry) | Registry union over all four registries (`checker::registry`, `architecture_checks::registry`, `architecture_checks::model_registry`/`lookup_model`, `declaration_checks::registry`) in Story 1.5, ADR-002, Tasks 1.5b/1.5c; third table `FEATURE_PARITY` for non-checkers (`affected`, split/refactor ops, `list_callers`/`list_callees`, MCP tools), exempt from the stale test but reason/issue-ref validated; `test-no-assertion-*` glob expansion; new AC that a `NON_DEFAULT_PARITY` `god-class` row passes. |
| Adv C-N2 | New Task 1.5f writes `RUST_FIXTURES` for the six day-one `Supported` rows and defines the `PerFile`/`TempRepo` harness for model and whole-repo checks (ADR-002, Story 1.5 ACs). |
| Adv C-N3 | Go/Java rows served by an opt-in sibling use `Supported{OptIn(..)}`, not `Sibling`; `Sibling` lookup searches both tables (ADR-002, ADR-006, classification table, Story 1.5 AC). |
| Adv C-N4 / C-N5 | DoD-P 5 adds `anchor_conformance_should_HaveFixtureOrExemption_When_DefaultCheckerAdded` (`src/inline_ignores/anchor_tests.rs`) for each new default `*-rust` sibling and a grep for hard-coded name lists; Task 1.5g does the initial sweep. |
| Minors | ADR-006 `rust-ignored-error` -> `ignored-error-rust`; Story 7.1 depends on 1.5; Task 5.1a: `via_trait` joins the `pull_up_common` group `Key`; Task 1.2c names the field `SymbolNode.declared_method_names`; `hierarchy_checks.rs:26` -> `:18` (plan and ADR-003); sibling rows are added in the story that registers them (Task 1.5b). |

Not re-verified against source in this round beyond the citations the reviews already marked VERIFIED. Header task count (86) matches `grep -c '^#### Task\|^##### Task'`.

## Repair round 3

Resolved from `pre-mortem.md` (P1 #1, #2; P2/P3 #3-#5) and `consistency.md` (B1, B2, C1-C11, N1-N8).

| Review item | Resolution |
|---|---|
| Pre-mortem P1 #2 (whole-registry diff gate) | New Task 1.6d (`scripts/registry-diff-gate.sh`, committed expected-diff lists, vacuous-pass self-test); DoD-P 7(f); AC in Stories 1.2 (with Task 1.2c) and 1.4 (Task 1.4c); required for every shared-engine story (2.1, 3.1, 3.2, 4.4, 5.1, 7.1, 7.3-7.4). New Task 1.2e proves an old-schema cached model is discarded (old binary writes the cache, new binary loads it). DoD-P 7(d) extended to a JVM/TS corpus repo for `pull_up_common`/`sentinel_return`/`symbol_extract.rs`/`arch_model.rs` stories. |
| Pre-mortem P1 #1 (one PR) | "Staged rollout" replaced by "Delivery: one PR per epic": serial merges in epic order, guard green at every PR, ~1.5k changed-line cap with named splits (E1-a/b/c, E3-a/b, E4-a..d, ...), draft PRs per CLAUDE.md, E1 1.5x overrun checkpoint is a hard stop. Epic 8 and Story 8.4 rewritten (E8 is a small PR; self-review runs per PR). DoD-P 10 added. |
| Pre-mortem #3 | ADR-006 rewritten: default-on needs Wilson 95% upper bound <= 40%, pooled n >= 30, >= 2 repos; judge sees code plus a pre-written rubric; owner spot-check precedes the registration commit; `error-context-rust`, `ignored-error-rust`, `lost-error-cause-rust`, `sentinel-return-rust` start opt-in (classification table, Epic 4, Tasks 4.1c-4.4d, glossary). |
| Pre-mortem #4 | Task 1.7a calibrates baseline-vs-baseline noise first; thresholds `max(fixed budget, 2x noise)`; per-checker timing breakdown; `RustProdContext`/`accesses_self` computed once per file with a benchmark before 1.2c merges. |
| Pre-mortem #5 | Single "Owner decision request" (D1-D7) with recommended defaults and unanswered behavior; ONE umbrella issue (`UMBRELLA_ISSUE`) replaces up-front per-epic issues, since `gh issue list` shows no open Rust-parity issue; per-epic issues move to Task 7.2a. Task 1.5e rewritten. |
| Consistency B1 | `list_supertypes`/`list_subtypes` and `hotspots` moved to `FEATURE_PARITY` (`Supported{ExtractorEmits("type_edges")}` / `("complexity")` with `RUST_FIXTURES` entries); Tasks 1.4d, 2.4b. |
| Consistency B2 | "Deferral dispositions" table: 14 Planned checks re-examined, 8 pulled into scope as Stories 7.3-7.7 (`go-package-size`, `test-no-assertion-*`, `go-table-driven-test-candidate`, `split-loop-go`, `go-bulk-fetch-linear-scan`, `lcom`, `god-class`, `extract-superclass`; the last three gated by Task 7.3b), 6 stay Planned (needs approval) (`go-encapsulate-variable`, `feature-envy`, `isp-fat-interface`, `single-call-site-delegation`, `remove-middle-man`, `remove-setting-method`); Story 7.2 and 8.1 fail on any unapproved Planned row; requirements success metric tightened (approval recorded), not reworded downward. |
| C1 | Epic 4 goal: `OptIn(..)` rows, `Sibling(..)` only after promotion. |
| C2 | ADR-002 datum list now open and includes `declarations`, `import_graph`, `field_accesses`, `complexity`. |
| C3 | Day-one rows grew from six to thirteen: `duplicate-code-fuzzy`, `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`, plus a `replace-magic-literal` assertion inside `syntax-rules-rust`; Task 1.5f fixtures; `unreferenced-private-symbol` and `go-package-focus` added as N/A. |
| C4 | `hotspots` row in `FEATURE_PARITY`, flipped in Task 2.4b. |
| C5 | `unwrap`/`expect` context: documented N/A tied to requirements Out of Scope (Task 4.1a0 counts occurrences; D6); `split-loop-go` becomes Story 7.7. Requirements In Scope examples amended. |
| C6 | `declared_method_names` dropped (no consumer); `pull-up-method` uses `in_trait_default`. |
| C7 | Numeric sentinel narrowed to negative literals and `MAX` constants (`SentinelKinds::{NegativeInt, MaxInt}`); `0` excluded for FP reasons. |
| C8 | 25-55% owner band deleted; ADR-006 mechanical rule is the only rule; weak = pooled n < 30; Task 2.3a aligned. |
| C9 | Risk Control and requirements wording: model checks keep one name and cannot be disabled per language. |
| C10 | E4 dependency label now `(1.1,1.5,1.6,1.7)`; diagram shows 1.6d. |
| C11 | DoD-P 5 states both steps (registry entry plus `rust_checks()` `native_check(...)` unless opt-in); Task 4.1a reworded. |
| N1-N8 | Header says "referenced"/lists amended ADRs; ADR-004 wording aligned with Story 6.5 and statuses marked amended; glossary `trait provenance` lists all fields; Story 1.5 tasks reordered (a, b, c, d, e, f, g) and Task 1.7a heading separated from the Files line; opt-in self-reference stated in ADR-002; `sentinel_return_rust.rs` added to the node-kind gate list (Task 4.0a); parity-guard location question marked answered in requirements; ESTIMATION.md path fixed. |

**Declined or adjusted**
- `0` is not a numeric sentinel (features.md:74 rates `None`/`0` FP high); narrowed the glossary instead of widening `SentinelKinds`.
- The umbrella issue number is not named: no existing open issue is a Rust-parity tracker, so the pre-chosen fallback is the new umbrella issue created under D1 (needs the owner's `gh` approval). If D1 is unanswered and no existing issue is named, Task 1.5b is the only item that waits.
- File paths for new Epic 7 checkers beyond those verified by `ls` (`go_bulk_fetch_linear_scan.rs`, `go_table_driven_test.rs`, `split_loop.rs`, `test_no_assertion.rs`, `extract_superclass.rs`, `god_class.rs`) are labelled as confirm-in-story.
- The E7 cost increase (+1,420k raw) is an estimate from task classes, INFERRED.
- Not re-run: no source citations were re-verified in this round beyond `gh issue list` and `ls` of `src/`, `src/checkers/`, `docs/`.

Recount by command after round 3 (`grep -c '^### Epic'`, `'^#### Story'`, `'^#### Task\|^##### Task'`, awk over glossary rows): 8 epics, 36 stories, 102 task headings, 33 glossary terms (matches the header at that time; superseded by round 4 below).

## Repair round 4 (triad iteration 1)

Resolved from the three triad reviews (product, UX, engineering; verdicts needs-work / needs-work / ready with non-blocking gaps). Source of every name below: `grep`/`ls` against `src/` in this round (VERIFIED), not recalled.

| Triad item | Resolution |
|---|---|
| UX U1 (silent zero vs unsupported) | New Story 1.8 (Tasks 1.8a-c): `list_checks`/`kibitzer check list` show a per-check Rust `coverage signal`; `run_checks`/`kibitzer run` emit `note: <check> is not yet supported for Rust (see #N)` or `... not applicable for Rust: <reason>` when a `.rs` file hits a Planned/N/A check or a model-level check has nothing to analyse. Data comes from the parity tables (`coverage_for`); validation rows added. Requirements success metric "Runtime visibility". |
| UX U2 (opt-in discoverability) | Story 1.8 AC and Task 1.8d: `list_checks` marks opt-in `off by default`; copy-paste `.kibitzer/inspect.json` snippet per opt-in row, tested; `CLAUDE.md` catalog link (Story 8.2 AC). Delivered in PR E1-d. |
| UX gaps (message vocabulary, docs pointer, FP reporting, promotion notice, thresholds) | Story 1.9 (Tasks 1.9a-d) and DoD-P 11-12: Rust-vocabulary message contract with a shared vocabulary test, check name and `docs/<name>-false-positives.md` pointer, measured-vs-threshold text, `report_false_positive` accepts every `*-rust` sibling and records language, "what changed" notice. |
| UX gaps (docs shape) | Task 1.5d extended: status legend (text labels), last-verified date, Go/Java-name -> Rust-name -> default/opt-in mapping table, N/A reason quality bar with a test, model-level no-per-language-disable note pointing to `kibitzer:ignore` (also in Risk Control, ADR-001, requirements). |
| Product G1-G3 | `requirements.md` rewritten as one spec: why-now, confirmed vs unconfirmed evidence (the `docs/check-ideas.md` bar is NOT met for the feature as a whole; stated), falsifier, personas and job to be done, outcome metrics (default-vs-opt-in share, actionable rate, Rust-edit sample floor), new Task 8.3b to measure them. |
| Product G4 | Key risky assumption "Go/Java idioms translate to Rust" with a per-check and set-level learn/stop criterion in requirements. |
| Product G5 | Size reconciled: XL band, about 7.4M raw / 11.0M CU / 19.2M verified, marked informational (effort table below recomputed by script). |
| Product G6 | Obsolete `unwrap`/`expect` In Scope example and "final list set by research" removed; Open Questions closed; one coherent statement. |
| Product G7 | Why-now and rough RICE/ICE (INFERRED) recorded in requirements, citing the owner's full-scope choice. |
| Product G8 | Owner throughput named as a risk with the batching mitigation (single decision request, per-epic `owner review batch`, stated defaults); glossary term and Delivery-table row added. |
| Eng: split L-sized tasks | 7.4d split into 7.4d (`lcom`), 7.4e (`god-class`), 7.4f (`extract-superclass`); 7.6c into 7.6c and 7.6d; 7.7c into 7.7c and 7.7d; one judged backtest and FP doc per checker. |
| Eng: dependencies | Depends-on lines added to Stories 7.5, 7.6, 7.7 (1.1, 1.5, 1.6, 1.6d; may start in W2) and 7.2 (E6 go/no-go, 7.3b, 7.4-7.7, 1.8a); 7.4 now names 7.3b passing; diagram updated; critical-path sentence fixed (Tasks 1.2c/1.2e need 1.6d/1.6a). |
| Eng: pinned names | Registered names verified: `go-package-size` (`config.rs:1005`, wrapping engine `package-size`, `architecture_checks.rs:323`, `.go`-filtered, so `package-size-rust` is required, not conditional), `go-table-driven-test-candidate` (`config.rs:949`), `go-bulk-fetch-linear-scan` (`config.rs:944`), `split-loop-go` (`src/checkers/split_loop.rs:20`, registered, not default), `test-no-assertion-go`/`-python`/`-kotlin` (`config.rs:847-849`). Used in the deferral table, Story 7.2, Story 7.5, ADR-001 and validation.md. |
| Eng: file paths | Stories 7.6/7.7 and validation rows 118-119 use `src/checkers/test_no_assertion.rs`, `src/checkers/go_table_driven_test.rs`, `src/checkers/split_loop.rs`, `src/checkers/go_bulk_fetch_linear_scan.rs` (all VERIFIED by `ls`). |
| Eng: overrun checkpoint | Checkpoint (2) after Task 7.3b added, E1 threshold recomputed (1.5x of 1,710k = 2,565k), plus the effort delta if 7.4 does not run (about -600k raw). |
| Eng: #102 | Task 1.5f: duplicate-code fixtures must not rely on `use`-only duplication; Rust duplicate-code FP reported separately. Validation row added. |
| Eng: perf, security | Servo-sized benchmark added to Task 7.3a; one-sentence security note in Risk Control (plan and requirements). |
| Eng: validation rows | Per-checker rows for `lcom`, `god-class`, `extract-superclass`, `test-no-assertion-rust`, `table-driven-test-candidate-rust`, `split-loop-rust`, `bulk-fetch-linear-scan-rust`; new REQ-20..REQ-22 rows for Stories 1.8/1.9. |
| Eng: pre-mortem staleness | `pre-mortem.md` annotated as historical with respect to the old plan size. |

**Declined or adjusted**
- Product "reconsider scope": the falsifier and kill criterion are stated as learn/stop criteria, not as cuts; no scope was removed (owner pursues full scope).
- A language-scoped `disabled` syntax (UX gap 5 option, for example `parameter-object:rust`) is not added: it changes config schema for every language and is outside this plan; the plan documents `kibitzer:ignore` as the per-site route and records the config option as a candidate in `docs/rust-parity.md` only if triage shows model-check noise on Rust.
- Effort numbers for Stories 1.8, 1.9 and the split tasks are INFERRED from the XS 25 / S 55 / M 130 task-class values; not measured. Source citations from rounds 1-3 were not re-verified except the names and paths listed above.

Recount by command after round 4 (`grep -c '^### Epic'`, `'^#### Story'`, `'^#### Task\|^##### Task'`, awk over glossary rows): 8 epics, 38 stories, 115 task headings, 36 glossary terms (matches the header).

## Repair round 5 (triad iteration 2)

Resolved from the three round-2 triad reviews (engineering needs-work, UX needs-work, product ready with minor gaps). The name verification below was scripted (backticked kebab-case tokens under `project_plans/rust-check-parity`, each looked up as a quoted literal under `src/`); everything else is an edit to planning docs only, no code.

| Triad item | Resolution |
|---|---|
| E-B1 `component-dependency` | Renamed to `component-deps` (registered at `src/architecture_checks.rs:466`) in the plan (classification table, Story 1.5 AC, Task 1.5f, round-3 log), ADR-002, validation row for REQ-2, and `research/features.md` (lines 17, 113, 177). The scripted lookup over 105 backticked names found no other registered-name mismatch (the remaining misses are new `*-rust` siblings, `foo-check`/`go-blank-imports-old` test dummies, tool and repo names, and prefix words such as `sentinel-return`). `implementation/architecture-review.md` still quotes the old name as history and was left untouched. New Task 1.5h plus validation row `doc_names_should_ExistInRegistries_When_MatrixRendered`; the Task 1.5c stale-row test remains the backstop. |
| U-B1 note policy | Decided and written into Story 1.8 (policy block, ACs, Task 1.8c), glossary (`summary note`), requirements Success Metrics, ADR-006 and validation: one aggregated summary line per explicit run, affirmative form on an explicit clean run, per-check lines only on `list_checks`, `kibitzer check list` or `notes=full`, hook path quiet on clean and at most once per session via a `session_id`-keyed marker (quiet when absent), notes on the findings stream, ASCII fixed labels, optional `--json`. Model-level gate state comes from the parity row (`coverage_for`), never from an empty result; the old "model has no `params`" wording was removed. |
| UX gaps | Docs pointer as URL or `kibitzer explain <check>` (Task 1.9e, DoD-P 11); hint printed once per check per run (DoD-P 11, Story 1.9 AC); vocabulary test word-boundary outside quoted symbols, Cargo "package" allowed, Rust-name column scanned (DoD-P 11, Task 1.9a); in-tool opt-in (`kibitzer check enable`, inline snippet, unknown-name warning: Task 1.8e); promotion marker `(new default in vX.Y.Z)` from a `PROMOTED_IN` const, no per-user state (Task 1.9d); model-check Rust-scoped escape by `!**/*.rs` scope entry, to be VERIFIED first (Task 1.9g; if whole-repo model checks ignore `scope` the doc says so); `report_false_positive` vs `kibitzer:ignore` guidance and confirmation echo (Story 1.9 AC, Task 1.9g); stream/labels/no ANSI/`--json` (Task 1.8f); `docs/rust-parity.md` order default, opt-in, suppress, then TOC and matrix (Task 1.5d); task-based "not read as clean" check (Task 1.9f). |
| Eng: effort arithmetic | Recomputed from task classes (XS 25 / S 55 / M 130, `ESTIMATION.md` midpoints) per story and per epic, with CU at 12% output share and x1.75 verification: 9,665k raw, 14,304k CU, 25,037k verified (round 4 said 7,425k raw, the triad tallied 8,710k, the correct figure after round 5's 16 added tasks is 9,665k). Conditional sets (6.2-6.4, 6.5, 7.4, 4.1b-c) are listed with scenario totals rather than silently discounted. Spike corrected to 315k raw in the plan, Story 6.1 and ADR-004 (was 150k). Checkpoints recomputed in CU; the E1 hard stop is 5,895k CU (1.5 x 3,930k), above E1's own tally, with a 25% pause point at 4,913k CU. |
| Eng: task sizing | 1.4c made audit-only with edits in new 1.4e; 7.3a split into extraction (7.3a) and consumer audit (new 7.3c); 3.2d, 4.4d, 7.1c split into gate / judged backtest / FP doc (3.2d-f, 4.4d-f, 7.1c-e); 5.1d split from new 5.1e. Files lists added to the M tasks in Epics 2-7 (2.1a, 2.3a, 3.1c, 3.2a, 4.1c-4.3c, 4.4a-b, 5.1a, 6.1a-b, 6.2a-b, 6.4a, 6.4c, 7.3a, 7.4a-e, 7.6b-c, 7.7a-d). Tasks 3.1c, 4.1c, 4.2c, 4.3c, 6.4c, 7.4d-e, 7.6c, 7.7c-d still bundle backtest plus FP doc in one M: they carry a single checker each and one judged run, so they were left as-is (the round-4 split rule). |
| Eng: dependencies | Depends-on lines added to every story without one (1.1, 1.2, 1.3, 1.5, 1.6, 1.7, 1.9, 2.1-2.4, 3.1-3.2, 4.0-4.4, 5.1-5.2, 6.1-6.5), 1.9a needs 1.5f, Story 7.1 adds 1.6d, Stories 7.1 and 7.3-7.7 add 1.7. `src/checkers/rust_errors.rs` now has one creator (Task 1.9a) and Task 4.0a only extends it. Rows for `list_supertypes`/`list_subtypes` and `content-rules`/`naming-rules` are `Planned(umbrella)` in E1-a and flip in Tasks 1.4d and 1.3b. |
| Eng: blockers, robustness, stale docs | Wall-clock table gained the corpus-availability row (`apache/cassandra`, `microsoft/vscode`, `kubernetes/kubernetes` and `tstapler/stapler-squad` VERIFIED present by `ls` under `~/code/github.com/`; clone script `scripts/clone-backtest-repos.sh`; `stapler-squad` is not cloned by it). New DoD-P 13, Task 1.7b, Story 1.7 AC, Risk Control bullet, requirements NFR and validation REQ-24 for untrusted-input robustness. `implementation/consistency.md` marked superseded with current counts; ADR-004 "nine deferred checks" corrected to the six that stay `Planned` unless GO. |
| Product minors | Outcome targets stated (at least half default-on, pooled actionable rate at least 60%, Rust-edit floor informational); falsifier stop call owned by the owner with the merged-epic state spelled out; the silent-means-clean measurement gap named and accepted with the manual corpus-run check (Task 8.3b) and Task 1.9f as substitutes; persona 2 marked hypothetical; dated RICE re-rank checkpoint after Epic 1 (requirements and effort checkpoints). |

**Declined or adjusted**
- No scope was cut or deferred; the owner pursues full scope. The round-4 "decision request" keeps D1-D7: the new outcome targets ride with D7 instead of adding a D8.
- Tasks that bundle backtest plus FP doc and were not asked to be split (3.1c, 4.1c-4.3c, 6.4c, 7.4d-e, 7.6c, 7.7c-d) were left bundled (see "Eng: task sizing").
- The aggregated-note policy trades per-check visibility on default runs for low noise; the per-check detail remains one flag away. The usability check (Task 1.9f) may revise the wording but not the one-line-per-run rule without a new decision.
- The path-scoped escape for model checks is stated as a recipe to verify, not as a verified fact (Task 1.9g).
- Effort numbers are INFERRED from task classes, not measured; recalibrate after the first implementer run.

Recount by command after round 5 (`grep -c '^### Epic'`, `'^#### Story'`, `'^#### Task\|^##### Task'`, awk over glossary rows, `grep -c '^| REQ-'` on `validation.md`): 8 epics, 38 stories, 131 task headings (13 XS, 80 S, 38 M), 37 glossary terms, 204 validation REQ rows covering REQ-1..REQ-24.

## Repair round 6 (triad iteration 3)

Resolved from the three round-3 triad reviews (engineering: no blockers, minor gaps; product: ready, minor gaps; UX: needs-work, blockers B1-B4 and gaps G1-G13). Planning docs only, no code. Detailed text lives in Story 1.8 (counting definitions, policy items 1-9, ACs, Tasks 1.8a-f), Story 1.9 and Task 1.5d.

| Triad item | Resolution |
|---|---|
| UX B1 wording validated after strings are pinned | Option chosen: the 1.8c/1.8f strings are PROVISIONAL constants (policy item 7); 1.8c/1.8f test structure only; Task 1.9f becomes an explicit gate (depends on 1.8c and 1.8f) that may revise the constants and only then adds literal pin tests; E1-d cannot merge and W2 cannot start before it passes. Dependencies fixed in Stories 1.8, 1.9, the critical path, the Delivery table, the diagram, validation and ADR-006. |
| UX B2 N defined from tables | N = checks the executor actually dispatched against at least one `.rs` file, with F (files run), S (skipped files by reason: size, depth, time cap, parse error, macro-only), X (Supported but not run: single-file mode, scope-excluded, no changed lines, model build failed, time cap) and a separate model-build-failure line; the dispatched set per entry point is pinned by test; the affirmative line reports skips and never prints when N = 0. |
| UX B3 trigger conditions | One truth table (policy item 2) over entry (explicit/hook) x `.rs` present x N x R x gaps; wording scoped to "0 Rust findings" and keyed to `.rs`-file findings only; the M+K == 0 clean case has its own row. |
| UX B4 Unmapped | Label `Unmapped (no Rust parity record)`, own bucket U (plugin checks, user `command` checks, a check before its row lands), never in N/P/A/K, never claimed as supported even when it ran. |
| UX G1 hook | Decided: summary once per session on the first `.rs` edit regardless of findings (never "0 Rust findings"); marker uses exclusive create, `session_id` validated `[A-Za-z0-9_-]{1,64}`, 7-day cleanup; stream decided from `src/hook.rs`: advisory in `additionalContext` (note-only payload on a clean first edit), blocking on stderr before exit 2. Residual risk (no usable `session_id`) recorded in requirements. |
| UX G2 states and labels | M split into P (not built yet; Planned-unapproved kept distinct per check) and A (N/A); new D (disabled), X (not run), U; ONE closed label set in Task 1.5d (8 labels plus `(not run: <reason>)`), reused by 1.8/1.9/glossary/JSON. |
| UX G3 non-Rust output | Suffix only when the repo has `.rs` files or `--language rust` / MCP `language`; otherwise byte-identical; MCP `status` filter; enable hint is one line, JSON snippet in explain/docs. |
| UX G4 machine formats | `rust_coverage` structured field for JSON/SARIF/structured MCP, no bare `note:` text; `notes=off` added. |
| UX G5 enable | Edge cases a-h with exit codes in Task 1.8e; warning stream and per-session dedupe; Planned `*-rust` names get known-but-unbuilt wording; MCP-only users get the command and edit the file. |
| UX G6 vocabulary vs names | Check names are identifiers exempt from the scan (rename declined, see below); mapping column for N/A rows reads `(no Rust equivalent)`. |
| UX G7 hints | Every finding carries `(kibitzer explain <check>)`; long hint once per check per run; structured findings carry `explain`/`suppress` fields. |
| UX G8 promotion marker | Reworded as stateless, shown for the whole minor release line, placed as the `new default in` group of the summary. |
| UX G9 flow | "Walkthrough" section of `docs/rust-parity.md` (Task 1.5d) and the 1.9f script, including "I enabled a check and nothing fired" (enabled opt-in names listed in the line); `explain` ends with `report_false_positive` vs `kibitzer:ignore`. |
| UX G10 URLs | Tag-pinned `blob/v<CARGO_PKG_VERSION>` URLs; `kibitzer explain rust` is the offline primary pointer in the summary. |
| UX G11 format | Line-oriented `<name>: <label> (<reason>)`, 160-character line rule; summary 240 characters, drop order specified. |
| UX G12 gate state | Softened to "supported on the fixture idioms"; parse-error and macro-only files count in S. |
| UX G13 requirements drift | Requirements Risk Control now names the `!**/*.rs` scope route, conditional on Task 1.9g. |
| Eng gaps | Depends-on lines added to Stories 8.1-8.4; dependency diagram edges added (1.9a, 1.8, 1.6d, 1.7b, D1 -> W2); PR go-aheads corrected from "about 13" to 22 (counted from the Delivery table: E1-a..d 4, E2 1, E3 2, E4 4, E5 2, E6 3, E7 5, E8 1) in plan and requirements; overrun checkpoints now state their basis (implementation-run CU vs the unverified column; verification tracked separately against its own increment, E1 2,949k, E7 2,554k) so the E1 hard stop (5,895k) cannot trip on estimate alone; D1 stall gates all of W2 (D1 row, wall-clock table, critical path); inherited Files bound stated for the 39 headings without their own Files line. |
| Product gaps | Effort figures live only in the plan (requirements Size links to it, no copied numbers); set-level actionable rate counts default-on and opt-in checks and reports each separately; falsifier (a) clarified: a near-zero Task 1.6b count alone feeds the dated re-rank and the "weak" label, not a stop. |

**Declined or adjusted**
- `package-size-rust` was NOT renamed (a rename touches every doc and ADR); check names are exempt from the vocabulary scan instead. Revisit at implementation if the owner prefers `module-size-rust`.
- No new tasks, stories, glossary terms or REQ rows were added (existing tasks absorbed the work), so the counts are unchanged; the effort table was not recomputed for the extra scope inside Tasks 1.8a-f/1.9a-f (INFERRED: it stays within the S/M classes already assigned, recalibrate after the first implementer run).
- Product gap 3 (a post-release demand signal for persona 2) was not in the requested list and is left open.
- The config key name for `notes` in `.kibitzer/inspect.json` is left to Task 1.8c. (Superseded in round 7: the key is `notes`, values `off|summary|full`, Story 1.8 policy item 3.)

Recount by command after round 6: 8 epics, 38 stories, 131 task headings, 37 glossary terms, 204 validation REQ rows covering 24 distinct REQ ids, 22 PR rows in the Delivery table.

## Repair round 7 (final, owner-approved)

Resolved from the three round-4 triad reviews (UX: needs-work, blockers B1-B5; engineering: needs-work, no blockers; product: small gaps). Planning docs only, no code. Every item below is a decision stated as a normative rule in the plan with a matching AC and validation row; nothing is deferred and no scope was cut.

| Triad item | Decision (where) | AC / validation |
|---|---|---|
| UX B1 alias counting | Go/Java-named rows served by a Rust sibling are `alias row`s: excluded from N, X, K, D, P, A, U; counted once under the Rust name; per-check surfaces show `(alias of <rust-name>)`; disabling the Go name labels the alias `Disabled (by config) (alias of <rust-name>, sibling unaffected)` and leaves the sibling's label and counts alone; opt-in aliases never double-count in K (Story 1.8 policy item 11, glossary, ADR-001 point 5a) | Story 1.8 AC alias bullet; validation `alias_rows_should_BeExcludedFromEveryCount_...`, `disabling_alias_should_LabelItAndLeaveSiblingUnchanged_...` |
| UX B2 line grammar | `<name>: <label>[ <detail>][ <suffix>...]`; eight labels with no embedded reason; detail forms `(reason: ..)`, `(see #N)`, `(alias of ..)`; closed suffix set in fixed order (promotion marker, not-run, enable hint); JSON `status` is a keyword slug plus optional `reason`, `issue`, `alias_of`, `suffixes[]` (policy item 10, Task 1.5d legend, glossary `status legend`, Task 1.8b/1.8f) | Story 1.8 ACs, 1.8f output-contract test; validation `check_lines_should_FollowGrammar_...`, `check_list_json_should_UseStatusSlug_...`, `list_checks_status_filter_...` |
| UX B3 message contract scope | The Rust vocabulary contract applies to `*-rust` siblings and Rust-specific model-check output only; the thirteen day-one checks are EXEMPT, E1-d's empty finding diff holds; Task 1.9a's initial corpus is empty of pre-existing checks and its day-one fixtures serve only the unchanged-output test (DoD-P 11, Story 1.9 AC, Task 1.9a) | Story 1.9 scope bullet; validation `day_one_checks_should_KeepMessagesUnchanged_...` |
| UX B4 truth table | Added explicit and hook rows for N = 0 (cap, parse error, model-build failure): print once per session in the `no checks ran` form and consume the marker; R counts findings only from checks in N; unmapped findings are reported but counted in U, and when they exist the note reads `none of the checks that ran have a Rust parity record` so "no checks ran" never prints beside findings (policy items 2 and counting definitions, Task 1.8g) | Story 1.8 AC N = 0 bullet; validation `explicit_run_should_PrintNoChecksRan_...`, `hook_should_PrintNoChecksRanOnceAndConsumeMarker_...`, `r_should_ExcludeUnmappedCheckFindings_...` |
| UX B5 enable/disable | Evaluation order: (1) resolve alias, (2) unknown name, (3) Planned/N/A refusal, (4) no-op (default-on, already enabled, default-on model-level with note), (5) write; `disable <go-name>` touches only the Go entry, `--rust` resolves the alias to the sibling, `disable --rust` on a model-level check is refused with the scope route; write-temp-then-rename; idempotent; exit codes 0-4 (Task 1.8e, ADR-001 point 5a) | validation `check_enable_should_ResolveAliasBefore...`, `check_disable_should_AffectOnlyGoEntry_...`, `check_enable_should_NoOpWithNote_...`, `check_enable_should_WriteTempThenRename_...` |
| UX gaps | Label precedence (item 12); truncation drop order extended to promoted names and skipped-file reasons (item 1); `.rs present` = tracked `.rs` outside `vendor/`, `testdata/`, `target/` (counting definitions, item 9); `list_checks` status slug per label (item 10); `kibitzer explain` for unmapped checks and checks with no FP doc (item 13, Task 1.9e); test tying the doc legend to the label constants (Task 1.5d, 1.9f pin test); 1.9f operationalized as scripted prompts P1-P4 with pass criteria; `notes` key decided (`off|summary|full`, flag and MCP param override the file); hook marker dir decided (per-user cache dir, keyed by session id) | validation `label_should_FollowPrecedence_...`, `summary_should_DropGroupsInFixedOrder_...`, `list_checks_should_BeByteIdentical_When_OnlyVendoredOrTestdataRsExists`, `explain_should_LabelUnmapped_...`, `doc_legend_should_EqualLabelConstants_...`, `notes_wording_gate_should_Pass_...`, `notes_setting_should_FollowPrecedence_...` |
| Eng: W2 gate | One defined `W2 gate` (1.9f passed, E1-d1 and E1-d2 merged) is in the Depends line of every story of Epics 2-7 (including 6.x, 7.x and 7.2) and agrees with the glossary, diagram, critical path and Delivery; Task 1.9f Depends now names 1.8b, 1.8c, 1.8e, 1.8f, 1.8g, 1.9c, 1.9e, 1.9g | validation `epic2_to_7_stories_should_ListW2GateInDepends_...` |
| Eng: owner latency | Wall-clock blockers row for the 1.9f owner read; Story 1.9 row blocker text says three agent reads plus the owner's read | n/a (planning text) |
| Eng: Task 1.8c split | 1.8c (formatter + executor dispatch record, M) and new 1.8g (hook path, M: `src/hook.rs` `HookInput.session_id`, marker, channels, note-only payload); `src/hook.rs` added to Story 1.8 and the task Files | validation hook rows |
| Eng: E1-d split | E1-d1 (Story 1.8) and E1-d2 (Story 1.9) at the 1.8/1.9 boundary; 1.9f spans both and gates E1-d2; Task 1.7b lands in E1-a | Delivery table |
| Eng: PR slicing | Story 7.2 is PR E7-f; PR rows: E1 5 + E2 1 + E3 2 + E4 4 + E5 2 + E6 3 + E7 6 + E8 1 = 24 (the engineering lens suggested 23 for the E1-d split alone; E7-f makes it 24); Risk Control and requirements say 24 | validation `delivery_table_should_List24PrRows_...` |
| Eng: diagram | 7.5-7.7 edges add 1.7 and 1.9a; Story 1.2 Depends cites 1.7b (its `accesses_self` scan runs under the caps; 1.7b is in E1-a) and the diagram edge reads `1.7b->1.2c, 7.3` | n/a |
| Eng: counts label | "204 validation REQ rows" is 24 requirement-definition rows plus 180 test rows; after this round 229 = 24 + 205 (the verification command in validation.md says so) | validation verification command |
| Eng: corpus config | DoD-P 7(b), Risk Control, requirements NFR/Security and Task 1.6a: corpus runs always pass an explicit committed config; self-test with a planted `command` check | validation `corpus_run_should_NotExecuteClonedRepoCommandCheck_...` |
| Eng: #102 | Task 1.5f records `gh issue view 102` state at task start and states what happens if it is fixed or still open | n/a |
| Product | Falsifier (a) is evaluated after the first ported checker's backtest record (Story 2.3), the post-E1 checkpoint uses only the Task 1.6b count; default-on share denominator = default-on + opt-in + rows still `Planned` after Story 7.2; the opt-in-only set has its own threshold (pooled actionable rate >= 40%, reported, not pass/fail); an unanswered D7 leaves the proposed values in force (plan checkpoints, D7 row, Task 8.3b, requirements) | validation `falsifier_a_should_UseFirstPortedCheckRecord_...`, `default_on_share_should_CountPlannedRowsInDenominator_...` |

**Effort recomputed** (class weights XS 25 / S 55 / M 130, CU = raw x 1.48, verified = CU x 1.75; script over the Task headings): Story 1.8 is now 7 tasks (3 S, 4 M) = 685k raw, 1,014k CU, 1,774k verified; E1 is 43 tasks (6 XS, 29 S, 8 M) = 2,785k raw, 4,123k CU, 7,216k verified; plan total 132 tasks (13 XS, 80 S, 39 M) = 9,795k raw, 14,497k CU, 25,374k verified. Checkpoints moved with it: E1 pause 5,154k CU, hard stop 6,185k CU (about 4,179k raw), verification increment 3,093k with a 3,866k pause; E7 unchanged. No task is class L; the 1.8c overload was fixed by the split, not by an L class.

**Declined or adjusted**
- None of the requested items was declined. Adjusted: the engineering PR count of 23 became 24 because the E7-f assignment (also requested) adds a PR row on top of the E1-d split; the label `Not applicable for Rust: <reason>` and `Planned (see #N)` were reshaped into a bare label plus a detail field (B2), so earlier round-5/6 text that quotes the old strings (the repair-log rows above and Story 8.2 prose) describes the pre-round-7 form.
- Residual: the owner's 1.9f read is an unavoidable human latency (listed as a blocker, not removed).

Recount by command after round 7: 8 epics (`grep -c '^### Epic'`), 38 stories, 132 task headings (13 XS / 80 S / 39 M), 39 glossary terms, 229 validation REQ rows (24 definition rows plus 205 test rows) covering 24 distinct REQ ids, 24 PRs in the Delivery table (12 table rows, with the slash- and range-grouped rows expanded: E1-a, b, c, d1, d2; E2; E3-a, b; E4-a to d; E5-a, b; E6-a to c; E7-a to f; E8).
