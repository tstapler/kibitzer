# Backlog grooming and ranked roadmap (2026-12-24)

Written against `master` at [`074038d`](https://github.com/tstapler/kibitzer/commit/074038d69e28992090d28028d3a05018343b4123) on 2026-12-24 and refreshed on 2026-12-26 for PRs that merged since (through #305, `578282b`); sections 1-3 and 6.3 carry the refreshed state.
[`roadmap.md`](roadmap.md) holds the user journeys; this page says what to do next and how to prove it worked.
This page itself changes no code (the same PR makes small status edits in `roadmap.md`, ADR-004, the SCIP decisions and the G1 draft).
[#268](https://github.com/tstapler/kibitzer/pull/268) (smell injection) merged as `4464081` while this was being written.

**VERIFIED** means the cited file, issue, PR or log was opened, or the command run, for this page.
It does not mean the underlying measurement was re-run. **INFERRED** means reasoned from those sources.

## 1. Open issues

Six were open as of 2026-12-24 (`gh issue list --state open`), with no duplicates. The actions below were taken on 2026-12-24
with the owner's approval.

| Issue | State on `master` | Proposed action |
|---|---|---|
| [#102](https://github.com/tstapler/kibitzer/issues/102) duplicate-code flags import blocks | Fixed by `e6f612d` (#127). VERIFIED | Closed |
| [#122](https://github.com/tstapler/kibitzer/issues/122) Go checks flag stdlib idioms | Fixed by `20f26ed` (#126). VERIFIED (commit message) | Closed |
| [#117](https://github.com/tstapler/kibitzer/issues/117) delegation vs interface methods | Explicit `implements` is handled; Go structural satisfaction is not ([module docs](https://github.com/tstapler/kibitzer/blob/074038d/src/single_call_site_delegation.rs#L10-L16)). VERIFIED | Retitled to the Go gap |
| [#138](https://github.com/tstapler/kibitzer/issues/138) Go package focus | Checker (opt-in) and `kibitzer go build-cost` shipped; most adjudicated findings were false ([doc](go-package-focus.md)). VERIFIED | Narrowed to adjudication review and return/field types |
| [#213](https://github.com/tstapler/kibitzer/issues/213) Rust coverage-note wording | Owner accepted the wording | Closed |
| [#232](https://github.com/tstapler/kibitzer/issues/232) port `affected` to Rust | Closed 2026-12-25; done in [#248](https://github.com/tstapler/kibitzer/pull/248) (`1f8e11a`) and [#305](https://github.com/tstapler/kibitzer/pull/305) (`578282b`). VERIFIED | Done |

## 2. Open PRs

All five PRs open on 2026-12-24 merged by 2026-12-25 (`gh pr view`): [#265](https://github.com/tstapler/kibitzer/pull/265) `6aa9683`,
[#269](https://github.com/tstapler/kibitzer/pull/269) `7e2250f`, [#267](https://github.com/tstapler/kibitzer/pull/267) `a7c8705`,
[#266](https://github.com/tstapler/kibitzer/pull/266) `2b5751d`, [#248](https://github.com/tstapler/kibitzer/pull/248) `1f8e11a`. VERIFIED.

The owner's 2026-12-23 rule drops ADR-006's 30-finding sample for Rust promotions
([record](rust-parity.md#what-changed)). Several checks shipped under it in v0.1.34, including
`feature-envy-rust`, `remove-setting-method-rust` and `isp-fat-interface-rust`, with no measured rate;
`bulk-fetch-linear-scan-rust` is merged (v0.1.35). Among the since-merged PRs, #267 had zero corpus findings and
#266 three; #265 sampled 27.5% and 32.5% false. Track `report_false_positive` entries, shipped checks first
(INFERRED recommendation).

## 3. Owner decisions (answered 2026-12-24)

| Question | Answer | What follows |
|---|---|---|
| [ADR-004](../project_plans/arch-model-incremental/decisions/ADR-004-first-hook-check-chosen-by-early-go-no-go.md) D-1(a) | Build the resident model, default off, no hook check | Epics 3-4 unblocked. First consumer: MCP queries. Set an adoption target; the latency values (300 ms, 200 ms, 500 ms) are still working values |
| PathOrder output order ([#241](https://github.com/tstapler/kibitzer/pull/241)) | Accepted | SM-4 deviation closed |
| [G1](../project_plans/test-effectiveness-critique/decisions/G1-decision.DRAFT.md): `test-no-assertion-go` | Build a strict-only mode, then evaluate ([#285](https://github.com/tstapler/kibitzer/pull/285), open draft) | Gate G1 was dropped on 2026-12-24 ([`test-no-assertion-promotion.md`](test-no-assertion-promotion.md)); the per-language evidence rule replaces it. [#299](https://github.com/tstapler/kibitzer/pull/299) merged with all arms opt-in |
| SCIP [D-S1 to D-S3](../project_plans/scip-overlay/decisions.md) | All recommendations accepted | No rework |
| #213 Rust coverage-note wording | Good as is | Issue closed |

[`roadmap.md`](roadmap.md) still leaves O3 (size of the MCP tool set) and O6 (process) open.

## 4. Themes

| Theme | Items |
|---|---|
| Measurement | PPV denominator, recall beyond Go `syntax-rules`, steering effect |
| Precision | `duplicate-code-cross-file` fragments, #117 |
| Recall | Class-C gaps from the seeded suite |
| Rust parity | Promotions merged; track false-positive reports |
| Architecture and packages | Epics 3-4 for MCP, #138 |
| Stale docs | [`roadmap.md`](roadmap.md) predates #247 (whole-repo inline ignores: A3, O4, Section 3), shows `affected` as unapproved and cites #248 as draft though it merged (C4, `roadmap.md:95`) and a finished triage as in progress (M2) |

## 5. What past outcomes say

- **Write-time placement did not pass.** All four candidates failed the pre-registered screen (at most 9 false
  positives of 32); observed rates were 78.1% to 100% ([ADR-004 result](../project_plans/arch-model-incremental/decisions/ADR-004-first-hook-check-chosen-by-early-go-no-go.md)).
  Triage was Go only, by one reviewer.
  Separately, 2 of 587 resolved Go, TS, JS and Rust edits were applicable (Rust could not count). VERIFIED.
- **Seeded recall is 189/350 (54%)** with 349/349 clean twins quiet; without exclusions, 189/362 (52%) and
  361/362 ([results](seeded-recall-results.md), kibitzer 0.1.33, one author). VERIFIED.
- **Injection recall is 100%** on 10 Go `syntax-rules` mutations (Go `syntax-rules` slice only; extended by [#278](https://github.com/tstapler/kibitzer/pull/278) and [#281](https://github.com/tstapler/kibitzer/pull/281)), with a no-op control at 0/188
  ([injection doc](https://github.com/tstapler/kibitzer/blob/4464081/docs/smell-injection.md)). These are blatant
  smells, so it is a ceiling, not recall on organic code. VERIFIED.

## 6. Ranked roadmap

Ranked by expected value against strength of evidence. The ranking is a judgment (INFERRED).
Every functional change also needs the backtest `CLAUDE.md` requires: before/after on the
[corpus](backtest-repos.md), and `kibitzer check backtest` on transcripts.

### 1. Cut `duplicate-code-cross-file` fragment findings

- **Evidence:** 15 of 44 sampled cassandra findings (34%) and 9 of 40 vscode findings (22%) were false, nearly all
  one mechanism: parameter lists, block tails, Javadoc ([triage](duplicate-code-cross-file-false-positives.md)). VERIFIED.
- **Value:** removes one mechanism behind most of the false positives. It does not address the larger low-value
  share (50% cassandra, 68% vscode).
- **Proof:** re-run both corpora; report findings removed, true positives lost (the 11 labelled ones must survive),
  and a fresh sample's true-positive, low-value and false-positive shares with intervals.

### 2. Measure whether findings change what the agent does

- **Evidence:** [`roadmap.md` T3](roadmap.md) says steering behavior is unmeasured. VERIFIED.
- **Value:** recall and precision do not show that advice gets acted on; this decides how much the items below matter.
- **Proof:** from transcripts and the hook log, the share of findings fixed, suppressed, reported or ignored, by check.
  A with/without-steering comparison must block the CLI in the control arm.

### 3. Give PPV a denominator (partly done)

- **Done:** labeler-judged precision for the Go `syntax-rules` checks merged in [#288](https://github.com/tstapler/kibitzer/pull/288),
  [#290](https://github.com/tstapler/kibitzer/pull/290) and [#301](https://github.com/tstapler/kibitzer/pull/301)
  ([results](ppv-results.md)). VERIFIED. The #301 re-measure (kibitzer 0.1.34 at `f2d9cea`, after #293; seed 11, labelers E and F, eight rules)
  found no Go rule under the 40% bar on the actionable axis: Wilson upper bounds of 84% to 99% strict and 63% to 96% lenient
  ([section](ppv-results.md#re-measure-after-293-go-seed-11-labelers-e-and-f)). [#300](https://github.com/tstapler/kibitzer/pull/300) (`8d054fb`)
  then demoted the three failing rules (`consolidate-conditional`, `flag-argument`, `replace-magic-literal`) to opt-in via `enable_rules`.
- **Still open:** `seeded-recall.py ppv` needs false positives per scanned unit, which triage does not record, and
  [`seeded-recall-results.md`](seeded-recall-results.md) gives no combined PPV. VERIFIED.
- **Value:** turns recall plus corpus noise into one default-on criterion.
- **Proof:** triage output carries unit counts; publish PPV for default checks at stated prevalences. Seeded recall
  reflects one author, and injection recall is a ceiling, so label an injection-based PPV as an upper bound.

### 4. Fix the 18 class-C recall gaps

- **Evidence:** `encapsulate-variable` misses package-level variables (5), `go-bulk-fetch-linear-scan` misses common
  forms (5), `go-encapsulate-collection` (3), `comment-quality-*` narration (3), a negative-literal bug in
  `go-table-driven-test-candidate` (1), self-recursion in `unreferenced-private-symbol` (1)
  ([results](seeded-recall-results.md)). VERIFIED as documented, not re-run.
- **Value:** known shapes that the checks miss (`unreferenced-private-symbol` is opt-in). Start with the literal bug and package-level variables.
- **Proof:** the failing seeded cases fire and twins stay quiet, plus corpus false positives before/after.
  Fixing against these cases makes them non-blind, so confirm on new cases.

### 5. Measure recall where it is unmeasured

In order of what each could reveal (INFERRED):

| Gap | Why | Proof |
|---|---|---|
| `duplicate-code-cross-file` | Seeded 0/6 is a harness artifact: one target file per call | Multi-file cases with a third copy; recall with interval |
| Native `*-rust` checkers | The seeded table covers `syntax-rules-rust` and no other `-rust` checker, though several are newly default | Seeded Rust cases with clean twins |

### 6. Report a run-level count of hidden findings

- **Evidence:** 20 lines per file and check hid results, so vscode has about 2,940 findings rather than 955
  ([triage](duplicate-code-cross-file-false-positives.md)). VERIFIED. The trailer says lines were truncated;
  a run-level total was not checked.
- **Value:** ad hoc counts from `kibitzer run` are otherwise lower bounds. The triage script is unaffected: it
  keeps the full output of each check.
- **Proof:** a run-level total that matches an uncapped count on the same corpus.

### 7. Reduce `parameter-object` noise

- **Evidence:** on by default for Go and TypeScript; of 40 sampled findings about 14 looked real and 20 were
  noise, out of 2,410 on kubernetes and 3,231 on vscode ([record](parameter-object-false-positives.md)). VERIFIED.
- **Value:** probably more noise in volume than item 1 (INFERRED). Ranked lower because the noise has several
  shapes rather than one known mechanism.
- **Proof:** same seeded sample before and after, with true findings retained.

### 8. Lower priority

| Item | Why it is low | Proof if taken up |
|---|---|---|
| #117 Go structural interfaces | Opt-in check; 31 of 32 false in the ADR-004 sample (candidate 4, [results](arch-model-incremental.md#story-501-results-tasks-501b-501c-501f); 26 of 32 if every `needs_discussion` counts as a true positive), and the triage notes attribute none to interface satisfaction | A sample that shows this cause |
| #138 return and field types | Opt-in; the doc names these untracked edges as a blocker to default-on | Repeat the adjudication on more packages, with the owner |

### Standing promotion rule

Since 2026-12-24 on the Rust side: [#303](https://github.com/tstapler/kibitzer/pull/303) (`1d87d96`) made `sentinel-return-rust` a Rust default after a precision pass; [#302](https://github.com/tstapler/kibitzer/pull/302) (`f92f457`) did a precision pass on `rust-error-context`, which stays opt-in. [#296](https://github.com/tstapler/kibitzer/pull/296) (non-Rust parity extraction plan, plan only) and [#289](https://github.com/tstapler/kibitzer/pull/289) (rule-language design note) are merged; no implementation of either is ranked on this page.

Owner rule (2026-12-24): promote a check to default-on when the Wilson 95% upper bound of its false-positive rate is at most 40%, with `needs_discussion` counted false, and a fresh independent labeler confirms the labels; the 30-finding minimum is waived ([record](test-no-assertion-promotion.md)).

### Not recommended

Another write-time placement check on the current heuristic call graph. In the ADR-004 run, 637 of 666
`feature-envy` findings had an unresolved call, and gating them out left 1 true positive in 29
([results](arch-model-incremental.md#story-501-results-tasks-501b-501c-501f)). Revisit if precise (SCIP or
type-checked) edges are available, under the same pre-registered bar.
