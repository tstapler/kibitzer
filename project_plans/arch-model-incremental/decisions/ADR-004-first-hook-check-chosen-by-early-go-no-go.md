# ADR-004: The first hook-path architecture check is chosen by an early, measured go/no-go (feature-envy for Go only if it clears the bar)

**Status**: Accepted (Story 5.0.1 result recorded 2026-12-22; D-1(a) answered 2026-12-24)
**Date**: 2026-12-22 (revised after review; the earlier "feature-envy is already backtested" rationale was wrong)

## Context

No model checker runs on the hook today (`src/task_stop.rs:34-36`). `research/features.md` section 3 ranks the candidates. `feature-envy` is Go only and opt-in (`src/feature_envy.rs` header; `field_access_supports` returns true for Go only, `src/symbol_extract.rs:1471-1473`). **Its measured quality is poor**: `project_plans/feature-envy-detection/decisions/validation.md` records 87.5 percent FP (28/32) on the shipped build and at least 93.75 percent FP (30/32) on the held-out sample, acceptance criterion 2 (FP <= 30 percent at n >= 32) not met, an owner waiver, and the checker left opt-in. So feature-envy has no evidence yet that it can meet a per-write noise budget, and a per-write "move this" rule is the highest-noise kind in the catalog (`research/pitfalls.md` risk 8; Rust has no heuristic call edges). The other candidates: `unreferenced-private-symbol` (call edges, Go/TS/JS, needs incoming edges, Rust covered by rustc `dead_code`), `single-call-site-delegation` (has measured FP data in `docs/single-call-site-delegation-false-positives.md`), import-edge checks (cheapest to maintain per file).

## Decision

1. **Part of the infrastructure is justified independently of the check; the resident model is not.** Epics 1-2 (profile, oracle, `FileFacts` seam with one parse per file, `PathOrder`) and the owned `EdgeIndex` promotion (Story 5.1.1a) are valuable for the full export on their own and are NOT gated on any check outcome. Epics 3-4 (incremental update, resident model) exist to serve checks on every write; if no check clears the bar below, their value claim is unmet, so they ARE gated: no Epic 3 or Epic 4 task starts until Story 5.0.1 has reported and D-1(a) is recorded. Of Epic 2, only Stories 2.3.1/2.3.2 (per-file import splitting) serve only the incremental path; they run ungated as an accepted risk.
2. **Early go/no-go (Story 5.0.1), a blocking pre-registered gate: it branches after Epic 1's harness and timings, runs in parallel with Epic 2, and is a hard join in front of Story 3.1.1 (enforced in the plan's dependency diagram, wave plan and critical path).** Candidates are measured through the existing batch path on the corpus, with the bar and the sample split written down (timestamped commit) before any candidate output is read:
   - **Samples.** A *selection sample* (n >= 32 triaged findings per candidate, drawn from the corpus repos named in the commit) is used to rank candidates and to tune the prototype gates; a *held-out sample* (n >= 32 triaged findings from different repos, or different directories of the same repos, never opened during selection) is used once, for the single selected candidate. Testing up to four candidates in sequence on one sample would otherwise pick a winner by luck, so the bar below is applied only on the held-out sample, and the number of candidates tried is reported next to the result.
   - **FP bar, with its statistics.** The selected check must satisfy a one-sided 95 percent Clopper-Pearson upper bound on the FP rate of at most 30 percent on the held-out sample. Computed (binomial tail, `P(X <= x | p = 0.30) <= 0.05`): n = 32 allows at most 4 FP (12.5 percent observed), n = 48 at most 8, n = 64 at most 12, n = 96 at most 21. A bare point estimate of 30 percent at n = 32 is not the bar, since a check with a true FP rate near 40 percent passes that about one time in eight by chance. Larger n loosens the required observed rate, never the 30 percent bound.
   - **Noise bar.** At most 1 finding per 50 edits on the `kibitzer check backtest` transcript replay (binding for every candidate; for `unreferenced-private-symbol` it is the ONLY write-time evidence, see decision 3).
   - **Candidates, in order:** (1) `feature-envy` (Go) as shipped; (2) `feature-envy` with the write-mode gates, **prototyped offline inside Story 5.0.1** (Task 5.0.1b) as post-filters over the batch findings (resolved edges only, no unresolved edge from the symbol, no shared-id collision, not generated, not test, not interface-dispatch, delegation and orchestrator guards), measured on the corpus with the batch model; the real implementation in Task 5.3.1a must reproduce the prototype's finding set on the same input (a parity test), so the early number is not discarded; (3) `unreferenced-private-symbol`; (4) `single-call-site-delegation` or another `features.md` candidate. The first candidate whose selection-sample numbers look viable is confirmed on the held-out sample; if the held-out bound fails, that candidate is rejected and the next is tried on a fresh held-out sample (not the same one).
3. **Feature-envy (Go) is chosen only if it clears the bar.** Otherwise the named fallback is `unreferenced-private-symbol`, then another `features.md` check with measured FP. **Honest limits of the fallback.** The goal in `requirements.md` is placement advice ("this belongs in another file"); `unreferenced-private-symbol` is dead-code detection and does not serve it. On a write path it also fires on a private helper written before its caller (`src/unreferenced_symbols.rs` flags any private function with no resolved call edge), so a batch-corpus FP rate does not predict its write-time FP; the transcript replay is the binding criterion for it. If `unreferenced-private-symbol` (or any non-placement check) is the only survivor, **the placement goal is unmet**: this is stated in the PR and in `docs/arch-model-incremental.md`, and shipping it is escalated to owner decision D-1 rather than silently substituted for the original goal. If none clears the bar, no hook check ships by default and the requirements' third success metric is reported unmet; infrastructure still ships. The check's gate set (resolved edges only, no unresolved edge from the symbol, no shared-id collision, not generated, not test, not interface-dispatch, existing delegation and orchestrator guards, one finding per `(symbol, target)` per session, `kibitzer:ignore` works) applies to whichever check wins.
4. **TS/JS feature-envy is out of scope for this project.** It needs a new model-level field-access extractor (new `RawFieldAccessSite`s in `FileFacts`, resolution, oracle coverage) beyond a walker; it is a follow-up issue only. TS/JS coverage on the hook path comes from `unreferenced-private-symbol` if that is the chosen check. Rust fires only on SCIP-backed edges of files unmodified since the index, otherwise silent.
5. **Input for the foreign-access (ATFD) walker.** `feature_envy` takes foreign field accesses from `god_class::collect_foreign_field_accesses`, which re-reads and re-parses files from disk (`src/god_class.rs:116-137`, Go grammar only). On the hook path the walker runs over the transient tree that `FileFacts` extraction already produced for the edited file (kept for the duration of the request, then dropped), plus the model's `field_accesses` (own accesses) and the shared `EdgeIndex`. No disk re-parse beyond the edited file; any further re-parse (at most the dominant target's file) counts against the deadline.
6. **Opt-in fallback is an owner decision.** CLAUDE.md says a new capability ships on by default with an opt-out key, never opt-in. If the chosen check misses the noise bar in Story 5.4.1 after being chosen by the go/no-go, shipping it opt-in overrides that rule and needs the owner's recorded sign-off (Unresolved Question D-1, with a wall-clock-blocker entry in the plan). The bar wins over default-on by default; the owner can change that.
7. Works with no config; opt-out through the standard `disabled` entry.

## Alternatives rejected

- **A new "misplaced symbol" rule.** No existing backtest data; FP unknown. Revisit after the pipeline proves out.
- **Committing to feature-envy up front.** Rejected: its measured FP is 87.5 to 93.75 percent; five epics must not rest on it.
- **`async: true` delivery of findings.** See ADR-001.

## Consequences

- Story 5.0.1 costs a corpus run per candidate early plus an offline gate prototype (wall-clock blocker: corpus clones, owner review of the bar and of the sample split).
- Story 5.1.1a (owned `EdgeIndex`) is infrastructure and does not depend on the chosen check or on this gate; Stories 5.2.1-5.4.1 depend on the chosen check, and their text is written against "the chosen check", naming feature-envy only as the first candidate. Story 5.1.1b needs Story 3.1.1 and so starts after the gate.
- **Pre-registered pivot.** If no candidate clears the bar (or the only survivor is a non-placement check the owner declines), the resident model stays behind `architecture.incremental=false` (default OFF), no hook check ships, and the deliverable is relabelled "faster full export plus an incremental resident model for later MCP/LSP/export use": a different value claim whose consumers are follow-up work. Whether Epics 3-4 then proceed, ship the non-placement check, or stop after Epic 2 is owner decision D-1(a), required before Epic 3 starts, not at Story 6.1.1.
- The stricter feature-envy rung (dominant-target ratio at least 5:1, zero unresolved edges from the symbol, n >= 64 selection sample, measured offline) is part of the candidate ladder between the plain prototype and `unreferenced-private-symbol`.

## Result of Story 5.0.1 (Task 5.0.1d, recorded 2026-12-22): none cleared

Full method, per-repo volumes, deviations and gaps are in `docs/arch-model-incremental.md` ("Story 5.0.1 pre-registration" at commit `45e64d9`, then "Story 5.0.1 results"). Verdicts, each pinned to a commit permalink with a one-line reason, are in `docs/backtest-triage/<owner>-<repo>/<rule>.jsonl`.

**Selected check: none cleared.** Candidates tried: 4 (feature-envy as shipped, feature-envy with write-mode gates plus its stricter rung, `unreferenced-private-symbol`, `single-call-site-delegation`), measured on the ten Go selection repos pre-registered in `45e64d9`. The pre-registered viability screen (at most 9 FP of 32 on the selection sample) was failed by every candidate, so none went to the held-out sample and the nine held-out repos were never run.

| Candidate | n | TP | FP | FP rate | One-sided 95% upper bound | Findings per 50 edits (replay) |
|---|---|---|---|---|---|---|
| 1. feature-envy as shipped | 32 of 666 | 0 | 32 | 100% | 100% | n/a (single-file replay) |
| 2. + write-mode gates (prototype) | 29 (whole pool, n < 32) | 1 | 28 | 96.6% | 99.8% | n/a (single-file replay) |
| 2b. stricter rung (5:1, zero unresolved) | 13 (whole pool, n < 64) | 1 | 12 | 92.3% | 99.6% | n/a (single-file replay) |
| 3. `unreferenced-private-symbol` | 32 of 330 (Go) | 7 | 25 | 78.1% | 89.3% | 0.22 to 0.56 |
| 4. `single-call-site-delegation` | 32 of 1,263 (Go) | 1 | 31 | 96.9% | 99.8% | n/a (single-file replay) |

- The write-mode gates keep 29 of 666 feature-envy findings (4.4 percent); 637 fail "no unresolved call edge". The stricter rung keeps 13 and cannot reach the required n = 64: reported as unable to produce a usable volume, not cleared. Even the 13 are 12 FP.
- Findings per 50 edits is n/a for candidates 1, 2, 2b and 4 because the transcript replay builds a one-file model; it is not evidence of low noise. Candidate 3 fires 0.22 (new findings) to 0.56 per 50 edits, and its write-time sample is 1 VERIFIED FP plus 4 UNVERIFIED.
- Candidate 3 is dead-code detection, not placement advice. Its 7 true positives are dead test helpers; most of its false positives are callers in generated code. It does not clear the bar either, so the "only non-placement check survives" branch does not arise.
- Caveats: single reviewer, Go only, `needs_discussion` counted as FP (flipping all of them to TP does not bring any candidate near 30 percent). Candidate 1's result agrees with the earlier project's 87.5 to 93.75 percent.

**Incidence (Story 1.5.1).** 2 applicable edits of 587 resolved edits (732 Go/TS/JS/Rust edits, 28 sessions, 16 repos, one user), `project_plans/arch-model-incremental/implementation/progress/incidence.md`. Caveats there: current-state model rather than edit-time, no Rust call edges, so only 123 non-Rust edits could count.

**Stated prior and outcome.** Prior: a placement check clears the bar is likely low given the 87.5 to 93.75 percent history. Outcome: consistent with the prior; the best placement rung left a 29-finding pool with 1 true positive.

**Effect on the decision.** The pre-registered pivot's trigger ("no candidate clears the bar") is met. Its steps (resident model behind `architecture.incremental=false`, deliverable relabelled to faster full export plus a resident model for later MCP/LSP use, third success metric reported unmet, Story 5.3.1 skipped, Stories 5.2.1-5.4.1 deferred) take effect when the owner answers D-1(a). Nothing in Epic 3 or 4 may start before that answer.

### Task 5.0.1e: D-1(a), answered below

Options (from the plan):

- (i) Continue Epics 3-4 under the relabelled claim, resident model default OFF, no hook check. Cost: about 3.03M CU (47 percent of the project). Value claim: MCP/LSP/export consumers, none of which exist yet.
- (ii) Continue and ship a non-placement check. No candidate cleared, so this has nothing to ship; shown for completeness.
- (iii) Stop after Epic 2 (plus the already-landed owned `EdgeIndex`, Story 5.1.1a). Keeps the one-parse-per-file seam, deterministic order and the oracle; defers the resident model until a consumer with measured demand exists.

Recommendation, from the evidence only: (iii). No candidate came within 48 points of the 30 percent bound, the incidence count (2 of 587) does not support the problem, and the gated epics' only stated consumer is a hook check that cannot ship. (i) is the choice if the owner wants the resident model for MCP/LSP regardless of hook checks; it should then name that consumer and a measurable adoption target first, since no number in this ADR supports it. (ii) is not available.

### Owner answers, 2026-12-24

- **D-1(a): option (i), against the recommendation above.** Continue Epics 3-4 under the relabelled claim: resident model default OFF, no hook check. First consumer: MCP queries. No measurable adoption target has been set yet.
- **PathOrder:** the output-order change from #241 is accepted (SM-4 deviation). The +5 percent wall/RSS gate and the SLO working values were not asked about.
