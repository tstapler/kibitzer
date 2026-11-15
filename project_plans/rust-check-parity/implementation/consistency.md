# Cross-artifact consistency: rust-check-parity

> **SUPERSEDED (repair round 5)**: this report was written against the plan as of repair round 3 and is kept as history only; its counts below (31 stories, 86 task headings, 30 glossary rows, 6 day-one rows) no longer describe the plan. Current counts, recounted by command after repair round 5: 8 epics, 38 stories, 131 task headings (13 XS, 80 S, 38 M), 37 glossary terms, 24 requirement IDs (REQ-1..REQ-24) in `validation.md`. The authoritative cross-checks now live in the plan's "Repair round 5" recount and in Task 1.5h (check-name verification against the registries); do not cite this file as evidence of a current recount.

Scope: `requirements.md`, `implementation/plan.md` (incl. both repair logs), `decisions/ADR-001..006`. No `design/ux.md` exists, so UX-Plan alignment is skipped.
Counts re-derived by command: 8 epics, 31 stories, 86 task headings, 30 glossary rows (all match the plan header). The effort-table arithmetic also checks out.

Tally: **2 BLOCKER, 11 CONCERN, 8 NITPICK (21 total)**.

## BLOCKER

**B1. Plan table placement contradicts ADR-002 and Task 1.5b (plan.md "Parity classification" row "Supported by this plan: model checks" vs ADR-002 and Task 1.5b).**
The classification row puts "hierarchy relations tooling (`ExtractorEmits("type_edges")`)" in `DEFAULT_PARITY`. `list_supertypes`/`list_subtypes` are MCP tools, not checks. ADR-002 keys `DEFAULT_PARITY` strictly on `default_checks()` names, with a stale-row test. Task 1.5b sends "MCP tools" to `FEATURE_PARITY`. As written, a row for a non-check name in `DEFAULT_PARITY` fails the guard's own stale test.
Resolution: move the row to `FEATURE_PARITY` (e.g. `list_supertypes`/`list_subtypes`, `Supported{ExtractorEmits("type_edges")}` with a `RUST_FIXTURES` entry).

**B2. Requirements success metric is not met by the plan's Planned rows (requirements.md Success Metrics vs plan.md classification "Planned" row, Story 7.2).**
The amended metric lets a "should support" gap end as Planned only "with an issue ref and owner-approved NO-GO", and ties the amendment to the call-graph gate. The plan marks about 14 further checks as Planned (`go-bulk-fetch-linear-scan`, `go-table-driven-test-candidate`, `extract-superclass`, `go-package-size`, `go-encapsulate-variable`, `split-loop-go`, `test-no-assertion-*`, `lcom`, `god-class`, `feature-envy`, `isp-fat-interface`, `single-call-site-delegation`, `remove-middle-man`, `remove-setting-method`). Story 7.2 only checks that each carries an open `#NNN`. No task or wall-clock-blocker row obtains the owner approval of those deferrals. The research tags them GAP-DEFER (features.md:159), but requirements demand approval or implementation.
Resolution: add an owner-approval step (in Task 1.5e or 7.2a) for the non-call-graph Planned list, or reword the requirements metric so a research-classified GAP-DEFER with an issue ref qualifies.

## CONCERN

**C1. Epic 4 goal contradicts ADR-006 and the classification table.** Epic 4 says "The Go/Java entries get `Supported{Sibling(..)}` rows". ADR-006, ADR-002, the glossary and the classification table say the ignored-error and sentinel families use `OptIn(name)` when the sibling ships opt-in, which ADR-006 expects for both. Resolution: reword the Epic 4 goal to "`Sibling` or `OptIn` per ship decision".

**C2. `ExtractorEmits` datum set drift.** ADR-002 enumerates `"params" | "type_edges" | "trait_provenance"`. The plan adds `ExtractorEmits("declarations")` (Story 1.3, classification table) and uses `type_edges` on a non-check (B1). Resolution: add `"declarations"` to ADR-002's list, or state the list is open.

**C3. Existing Rust support named in requirements is missing from the plan's "Supported today" list.** Requirements baseline lists import-graph and magic-literal handling, and ADR-005 names `replace-magic-literal`. The plan's day-one `Supported` rows are six (`duplicate-code`, `duplicate-code-cross-file`, `rust-file-size`, `syntax-rules-rust`, `comment-quality-rust`, `inline-ignore`). Rows and fixtures for `replace-magic-literal` and the import-cycle checks are not in the classification table or Task 1.5f. Task 1.5b derives rows at test time, so the guard would catch it, but Task 1.5f's fixture list would be incomplete. Resolution: classify them explicitly (Supported with fixtures, or NotApplicable) and add them to Task 1.5f.

**C4. `hotspots` has no parity row.** Story 2.4 changes it, but `FEATURE_PARITY` is defined as `affected`, split/refactor ops, `list_callers`/`list_callees` and MCP tools. Resolution: add `hotspots` to `FEATURE_PARITY` and flip it in Task 2.4b.

**C5. Requirements In Scope examples have no story.** Requirements name "`unwrap`/`expect` context" and "split-loop". The plan has no `unwrap`/`expect` story. `split-loop-go` is only Planned (features.md:75 marks it GAP-DEFER, opt-in even for Go). Resolution: amend the requirements example list to match research, or add the stories.

**C6. `declared_method_names` purpose contradicts its consumer.** Task 1.2c says it lets `pull-up-method` answer "trait already has `name`", and it covers both signature declarations and defaults. Story 5.1 and Task 5.1a instead exclude only when an `in_trait_default` symbol exists, and the positive case is a declared-but-undefaulted `fn name(&self)`. Using `declared_method_names` for exclusion would kill the positive fixture, so the field has no consumer. Resolution: drop the field, or define it as defaults-only and use it in 5.1a.

**C7. "Numeric sentinel" glossary vs spec.** The glossary defines `-1`/`0`/`usize::MAX`. The Pattern Decisions row and Task 4.4a give `SentinelKinds` as `Null`, `None`, `NegativeInt`, which has no `0` or `usize::MAX` kind. Resolution: add a `MaxInt`/`Zero` kind or narrow the glossary.

**C8. FP decision thresholds disagree.** Wall-clock blockers mention "opt-in/default calls for checks that land between 25% and 55% FP" as an owner decision, while ADR-006 is a mechanical rule (<= 40% per repo and n >= 10, else opt-in). Task 2.3a says "target n >= 20 per repo ... fewer flagged weak" while ADR-006 and the glossary say weak means n < 10. Resolution: delete the 25-55% band or define it as the owner-override zone in ADR-006, and align the weak threshold.

**C9. Requirements Risk Control vs ADR-001 point 4.** Requirements say each checker lands behind its own `default_checks()` entry so it can be disabled. Model checks (`parameter-object`, `pull-up-method`) keep one name for Go and Rust, so Rust cannot be disabled independently. ADR-001 #5 and the config test cover only siblings. Resolution: document this exception in `docs/rust-parity.md` and the requirements Risk Control.

**C10. Dependency drift for E4.** The Dependency Visualization lists E4 as `(1.1,1.5)`, while the critical-path text says each of E2/E3/E4 depends on 1.1, 1.5 and 1.6, and every E4 story has a backtest task using the 1.6 harness. Resolution: add 1.6 (and 1.7 for timing) to the E4 label.

**C11. Registration mechanism wording.** Task 4.1a says "Checker + `inventory::submit!`", while ADR-001 and DoD-P 5 say registration is a `rust_checks()` `native_check(...)` entry. These are probably both needed (registry plus default entry), but 4.1a/4.2a/4.3a never say so, and the `inventory` route would not appear in `default_checks()`. Resolution: state both steps in DoD-P 5.

## NITPICK

- N1. Plan header says "6 ADRs (ADR-001/002/003/004/005/006 amended)", but ADR-003, ADR-005 and ADR-006 show plain `Accepted` and ADR-004 shows `Proposed`. Reword to "referenced".
- N2. ADR-004 says NO-GO "converts those rows" (Stories 6.2-6.4) to Planned, while Story 6.5 keeps `push-down-method` `NotApplicable`. Align the ADR wording.
- N3. Glossary `trait provenance` lists three fields. Task 1.2c adds `in_trait_impl`, `is_test_code` and `declared_method_names` too (the first two appear in `trait-impl context`; the third nowhere).
- N4. Task order inside Story 1.5 is 1.5a, 1.5e, 1.5b, 1.5c, 1.5f, 1.5g, 1.5d (non-monotonic), and Story 1.7's task heading follows the `Files` line.
- N5. An opt-in sibling's own row is `Supported{OptIn(<own name>)}` (ADR-006/classification), which is self-referential. State it in ADR-002.
- N6. `src/checkers/sentinel_return_rust.rs` (Story 4.4) is not named in the node-kind gate list, unlike the Task 4.0a files, although DoD-P 2 says every new file is added.
- N7. Requirements Open Question "Should the parity-guard test live in `config.rs` tests or a dedicated file?" is answered by the plan (`src/rust_parity.rs`) but is still unmarked.
- N8. The plan cites `~/.claude/skills/sdd/ESTIMATION.md`, which does not exist. The file is at `~/.claude/skills/sdd/skills/ESTIMATION.md`.
