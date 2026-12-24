# Backlog grooming and ranked roadmap (2026-12-24)

Snapshot of `master` at [`074038d`](https://github.com/tstapler/kibitzer/commit/074038d69e28992090d28028d3a05018343b4123).
[`roadmap.md`](roadmap.md) holds the user journeys; this page says what to do next and how to prove it worked.
No issue, PR or code was changed to produce it.

**VERIFIED** means the cited file, issue, PR or log was opened, or the command run, for this page.
It does not mean the underlying measurement was re-run. **INFERRED** means reasoned from those sources.

## 1. Open issues

Six are open (`gh issue list --state open`). I found no two that duplicate each other.

| Issue | State on `master` | Proposed action |
|---|---|---|
| [#102](https://github.com/tstapler/kibitzer/issues/102) duplicate-code flags import blocks | Fixed by `e6f612d` (#127); [recorded as fixed](duplicate-code-cross-file-false-positives.md). VERIFIED (log and doc) | Close |
| [#122](https://github.com/tstapler/kibitzer/issues/122) Go checks flag stdlib idioms | Fixed by `20f26ed` (#126): skips stdlib callbacks, slog keys, and all `primitive-obsession` findings in `_test.go`. VERIFIED (commit message) | Close |
| [#117](https://github.com/tstapler/kibitzer/issues/117) delegation vs interface methods | Explicit `implements` is handled; Go structural satisfaction is not ([module docs](https://github.com/tstapler/kibitzer/blob/074038d/src/single_call_site_delegation.rs#L10-L16)). VERIFIED | Retitle to the Go gap |
| [#138](https://github.com/tstapler/kibitzer/issues/138) Go package focus | Checker (opt-in) and `kibitzer go build-cost` shipped. Two samples are adjudicated, not owner-reviewed, with most decided findings false, so it stays out of the defaults ([doc](go-package-focus.md)). VERIFIED | Narrow to owner review of the adjudication and to tracking return and field types |
| [#213](https://github.com/tstapler/kibitzer/issues/213) Rust coverage-note wording | Waits on the owner reading it | Owner decision |
| [#232](https://github.com/tstapler/kibitzer/issues/232) port `affected` to Rust | Draft [#248](https://github.com/tstapler/kibitzer/pull/248) | Finish the PR (Section 2) |

## 2. Open PRs

Causes are from the CI job logs and `gh pr view`. VERIFIED.

| PR | Blocker |
|---|---|
| [#268](https://github.com/tstapler/kibitzer/pull/268) smell injection | Not a draft; its `test` check was still pending when last looked. Its body still says "about 90%" for five rules and "0/190"; the [branch doc](https://github.com/tstapler/kibitzer/blob/40e20b3/docs/smell-injection.md) says 100% and 0/188. Update the body before merging |
| [#265](https://github.com/tstapler/kibitzer/pull/265) lost-error-cause-rust | Conflicting; CI fails a clippy lint that #270 fixed on `master`, so rebase |
| [#269](https://github.com/tstapler/kibitzer/pull/269) package-size-rust | Same as #265. Its doc also says "v0.1.34", which was released without it |
| [#267](https://github.com/tstapler/kibitzer/pull/267) pull-up-method-rust | Conflicting |
| [#266](https://github.com/tstapler/kibitzer/pull/266) god-class | Clippy `disallowed_methods`: `std::env::temp_dir` in `tests/god_class_cli.rs:42` |
| [#248](https://github.com/tstapler/kibitzer/pull/248) Rust `affected` | A test runs `git commit` with no author identity in CI (`src/affected.rs:1053`) |

Some promotions waive ADR-006's 30-finding bar. One already shipped that way: `feature-envy-rust` is on by
default in v0.1.34 with [no measured rate](rust-parity.md). Among the drafts, #267 had zero corpus findings
and #266 three; #265 sampled 27.5% and 32.5% false. Track `report_false_positive` entries, shipped checks
first (INFERRED recommendation).

## 3. Decisions that block work

| Decision | Blocks | Evidence (VERIFIED) |
|---|---|---|
| **ADR-004 D-1(a):** stop after Epic 2, or build the resident model with no hook check | Epics 3-4 | [ADR-004](../project_plans/arch-model-incremental/decisions/ADR-004-first-hook-check-chosen-by-early-go-no-go.md) recommends stopping |
| **PathOrder acceptance:** the merged change reorders export output | Closing SM-4 | [#241 body](https://github.com/tstapler/kibitzer/pull/241), "Needs the owner"; [backtest](arch-model-incremental.md) found order-only differences |
| **SLO and abort deadline** (300 ms end to end, 200 ms daemon, 500 ms) | Nothing until D-1(a) picks Epics 3-4 | [Numeric gates](arch-model-incremental.md#numeric-gates-story-131): WORKING values, end-to-end latency unmeasured |
| **G1:** promote the strict `test-no-assertion-go` tier | Test-effectiveness default-on | [Draft](../project_plans/test-effectiveness-critique/decisions/G1-decision.DRAFT.md): 65 of 772 findings strict; preconditions missing |
| **D-S1, D-S2, D-S3:** SCIP spike timing, decoder dependency, opt-in Rust call rows | Confirming the S1-S5 code, which already follows the recommendations | [Decision file](../project_plans/scip-overlay/decisions.md): all three pending as of 2026-12-22 |

D-1(a) is the one to answer first: it also settles whether the SLO values matter.
[`roadmap.md`](roadmap.md) also leaves O3 (size of the MCP tool set) and O6 (process) open.

## 4. Themes

| Theme | Items |
|---|---|
| Measurement | PPV denominator, recall beyond Go `syntax-rules`, steering effect |
| Precision | `duplicate-code-cross-file` fragments, #117 |
| Recall | Class-C gaps from the seeded suite |
| Rust parity | #232/#248 and the promotion PRs. #232 is the only per-check parity issue still open |
| Architecture and packages | D-1(a), #138 |
| Stale docs | [`roadmap.md`](roadmap.md) predates #247 (whole-repo inline ignores: A3, O4, Section 3), shows `affected` as unapproved (C4) and a finished triage as in progress (M2) |

## 5. What past outcomes say

- **Write-time placement did not pass.** All four candidates failed the pre-registered screen (at most 9 false
  positives of 32); observed rates were 78.1% to 100% ([ADR-004 result](../project_plans/arch-model-incremental/decisions/ADR-004-first-hook-check-chosen-by-early-go-no-go.md)).
  Triage was Go only, by one reviewer.
  Separately, 2 of 587 resolved Go, TS, JS and Rust edits were applicable (Rust could not count). VERIFIED.
- **Seeded recall is 189/350 (54%)** with 349/349 clean twins quiet; without exclusions, 189/362 (52%) and
  361/362 ([results](seeded-recall-results.md), kibitzer 0.1.33, one author). VERIFIED.
- **Injection recall is 100%** on 10 Go `syntax-rules` mutations, with a no-op control at 0/188
  ([branch doc](https://github.com/tstapler/kibitzer/blob/40e20b3/docs/smell-injection.md), unmerged). These are blatant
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

### 3. Give PPV a denominator

- **Evidence:** `seeded-recall.py ppv` needs false positives per scanned unit, which triage does not record
  ([results](seeded-recall-results.md)). VERIFIED.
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
| Go `go-*` checkers on real code | Default ones range from 1/6 to 6/6 seeded; none injected | Extend `inject-smells.py`; no-op control stays 0 |
| Native `*-rust` checkers | The seeded table covers `syntax-rules-rust` and no other `-rust` checker, though several are newly default | Seeded Rust cases with clean twins |
| Python and TypeScript `syntax-rules` injection | Go hit 100%, so expect little unless a parser path differs | Same harness and control per language |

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
| #117 Go structural interfaces | Opt-in check, 31 of 32 false in the ADR-004 sample, and the triage notes attribute none to interface satisfaction | A sample that shows this cause |
| #138 return and field types | Opt-in; the doc names these untracked edges as a blocker to default-on | Repeat the adjudication on more packages, with the owner |

### Not recommended

Another write-time placement check on the current heuristic call graph. In the ADR-004 run, 637 of 666
`feature-envy` findings had an unresolved call, and gating them out left 1 true positive in 29
([results](arch-model-incremental.md#story-501-results-tasks-501b-501c-501f)). Revisit if precise (SCIP or
type-checked) edges are available, under the same pre-registered bar.
