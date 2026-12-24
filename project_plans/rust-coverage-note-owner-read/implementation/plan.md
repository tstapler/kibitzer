# Implementation Plan: rust-coverage-note-owner-read

**Feature**: Close the owner's read of the Rust `note:` line (Task 1.9f) and correct what the docs say it prints.
**Date**: 2026-12-24
**Status**: Ready for implementation (AC0-AC4 blocked on the owner)
**ADRs**: None

This plan supersedes `project_plans/rust-coverage-note-owner-read/plan.md`, which stays in place.
Do not follow that file's Task B (it has no owner-only rule for the answers) or its Task D comment
text (it states that the owner confirmed the wording by P1-P4).

---

## Rules for the implementer

- Only the owner answers P1-P4. No task writes, infers or pre-fills an answer, or says the owner
  confirmed anything, until the reply to owner-action request
  `e9a8c4f1-c27c-40e7-ba26-b47a3e01c226` arrives. Record their words verbatim.
- No change to wording, `MAX_NOTE_CHARS` or drop order unless the owner chooses it (Story 1.3.1).
- Already done: commit `a47f69b` removed PROVISIONAL from `src/rust_parity/wording_pins.rs`.

## Pattern Decisions

| Component | Pattern Chosen | Source | Alternative Rejected | Reason |
|-----------|---------------|--------|---------------------|--------|
| Gate closure | Correct the docs now; record the owner's reply when it arrives | requirements.md | Close the item on the 2026-12-22 acceptance | No P1-P4 answers exist, so the gate would stay unproven |
| Doc correction | One dated paragraph added under "Notes wording" | research/pitfalls.md | Rewrite the round-by-round history and legend rows | The history records what was measured then, and a test parses the legend table |
| Name collapse (OQ5) | Document it and leave the code | research/ux.md | Reorder `DETAIL_LEVELS` now | It reopens the reader gate and needs a backtest, so the owner decides |

## Tech Debt Disposition

None identified. No `research/architecture.md` exists, and the unconditional work touches no source.

## Migration Plan

N/A - complexity 1

## Observability Plan

N/A - complexity 1

## Risk Control

N/A - complexity 1

## Unresolved Questions

- [ ] OQ1-OQ4 (P1-P4) - blocks Story 1.2.1 - owner: repository owner
- [ ] OQ5 (accept the dropped name, or fix the drop order) - blocks Story 1.3.1 - owner: repository owner
- [ ] AC0 names the date 2026-12-24. If the reply arrives later, record the real date and report
  the mismatch; do not backdate - blocks Story 1.2.1 - owner: repository owner

## Dependency Visualization

```text
1.1.1a doc correction --> 1.4.1a cargo test, draft PR
owner reply (wake) --> 1.2.1a record verbatim --+--> 1.4.1a (rerun)
                                                +--(only if the owner chooses a change)--> 1.3.1a --> 1.4.1a (rerun)
```

---

## Phase 1: Close the owner read

### Epic 1.1: Accurate docs (doable now)

**Goal**: The section the owner is asked about matches what a run prints.

#### Story 1.1.1: Say what a current run prints
**As a** reader of `docs/rust-parity.md`, **I want** the collapsed-count forms stated, **so that** I
do not expect a check name the note no longer carries.
**Acceptance Criteria**: supports AC0-AC4; no backlog criterion of its own.
**Files**: `docs/rust-parity.md`

##### Task 1.1.1a: Add the paragraph (XS)
Add at the end of "## Notes wording", just before "## How to suppress":

```markdown
Current output differs from the round notes above (checked 2026-12-24, `kibitzer 0.1.34`, on a
copy of ripgrep `crates/core/main.rs`). A note over 320 characters (`MAX_NOTE_CHARS`) drops
enabled opt-in names first (`DETAIL_LEVELS` in `src/rust_coverage.rs`), so these runs printed a
count with no check name or outcome (the idle run also lost the ran-check and new-default
names): `enabled opt-in: 1` with `rust-error-context` enabled (319
characters), and `enabled but idle: 1` with `layering` enabled and no layers (225; only the
`hint:` line names `layering`). A default run printed 300 characters, not 246. The named forms
under [Where the notes appear](#where-the-notes-appear) and [Status legend](#status-legend) apply
only when the line fits.
```

What it corrects, checked while planning:

| Claim in the doc | Real output |
|---|---|
| Idle reads `enabled but idle: layering (no layers declared)` | `enabled but idle: 1` |
| Enabled reads `enabled opt-in: <name> (<outcome>)` | `enabled opt-in: 1` |
| 246 characters by default, 295 with an idle check | 300 and 225 |

- Code: `DETAIL_LEVELS`, `groups()` and `line()` in `src/rust_coverage.rs`.
- Default and idle output: `/tmp/claude-1000/s/912155862548/scratchpad/owner-read-output.txt`.
- Enabled opt-in output: `kibitzer check enable rust-error-context`, then `kibitzer run .`, on a
  copy of the same demo crate.
- `git diff v0.1.34 HEAD -- src` changes only `wording_pins.rs`, so the installed binary matches
  the note code here.
- Do not edit the legend table; `legend_cells` in `wording_pins.rs` parses it.

Out of scope, noticed and left alone: "Where the notes appear" also says "first six then `+N more`"
(`NOTE_NAMES_CAP` is 2) and shows an old example line; the `MAX_NOTE_CHARS` comment in
`src/rust_parity/coverage.rs` repeats 246/295. Report these in the PR body.

### Epic 1.2: Owner's read (blocked on the owner)

**Goal**: The owner's answers are on record, or the item says plainly that they are not.

#### Story 1.2.1: Record the reply
**As a** maintainer, **I want** the owner's verbatim answers in the doc, **so that** the gate result
can be checked.
**Acceptance Criteria** (each example applies only once the reply exists; `<owner's words>` is
never filled in by an agent):
- AC0: owner answer block dated 2026-12-24.
  - *Given* request `e9a8c4f1` has a reply dated 2026-12-24, *When* the scheduled wake reads it,
    *Then* "Notes wording" gains a block headed `Owner read, 2026-12-24` with each prompt as sent
    and `<owner's words>` under it.
- AC1 (P1): names at least one limit and never answers an unqualified "clean".
  - *Given* the line `note: Rust: 15 checks ran on 1 file (...), 17 findings; 22 opt-in checks
    available but off ...`, *When* the owner's P1 answer is recorded, *Then* AC1 is met only if the
    answer names a limit such as the 22 checks that are off; a bare "yes, clean" is not met.
- AC2 (P2): names `kibitzer check list`, `kibitzer explain rust` or `kibitzer check enable`.
  - *Given* the same line, *When* the P2 answer is recorded, *Then* AC2 is met only if it names
    one of those three commands.
- AC3 (P3): points at the `enabled opt-in:` group (the check ran), not "broken" or "clean".
  - *Given* `rust-error-context` enabled and the line showing `enabled opt-in: 1`, *When* the P3
    answer is recorded, *Then* AC3 is met only if it reads that group as "the check ran".
- AC4 (P4): picks `kibitzer:ignore` (one site) or `report_false_positive` (general error).
  - *Given* the `[rust-ignored-error]` finding at `crates/core/main.rs:143`, *When* the P4 answer
    is recorded, *Then* AC4 is met only if it picks one of those two routes.

**Files**: `docs/rust-parity.md`

##### Task 1.2.1a: Record and judge (XS)
- Until the reply arrives, edit nothing for this story and end the turn on the scheduled wake; do
  not poll.
- Quote the reply verbatim, with each prompt as the owner saw it (the Task 1.9f P3 names
  `ignored-error-rust`, which is not a check name).
- A relayed or paraphrased answer is not the owner's. A partial reply records only the prompts
  answered. Note that P3 as sent names `rust-error-context`, a deviation from the Task 1.9f script.
- Label the met/not-met judgement as the agent's reading against the criterion.
- Run `/backlog/done-N` only for a passing answer. On a failing answer, record it, leave the
  criterion unmet and ask the owner whether to change the wording.
- If the owner waives the read instead, record the waiver in their words as a waiver. AC1-AC4 stay
  unmet; use `/backlog/fail-N`.
- Files: `docs/rust-parity.md`

### Epic 1.3: Wording or drop-order change (conditional)

**Goal**: Runs only if the owner asks for a change (OQ5 or a failed prompt). Otherwise skip.

#### Story 1.3.1: Apply the owner's choice
**As the** owner, **I want** only the change I chose applied and re-read, **so that** the gate
covers the text that ships.
**Acceptance Criteria**:
- AC7: if constants in `coverage.rs` change, the pins are updated.
  - *Given* the owner asks for different text for `GROUP_ENABLED_OPT_IN` (now `enabled opt-in`),
    *When* the constant changes, *Then* its literal in
    `summary_wording_should_MatchPinnedText_When_ConstantsRead` changes in the same commit. If no
    constant changes, AC7's condition does not apply; say so.

**Files**: `src/rust_coverage.rs`, `src/rust_parity/coverage.rs`,
`src/rust_parity/wording_pins.rs`, `docs/rust-parity.md`

##### Task 1.3.1a: Change, backtest, reopen the gate (S)
- Change only what the owner named. A drop-order fix is in `DETAIL_LEVELS`
  (`src/rust_coverage.rs`), outside the files `requirements.md` allows, so record the owner's
  choice as widening that list.
- Update the affected tests, including `truncation_should_DropInFixedOrder_When_LineExceedsLimit`
  and the pins.
- Backtest as `CLAUDE.md` requires: baseline build against head on the same corpus (default, idle
  opt-in, enabled opt-in, skipped file). Put note lengths and surviving names in the PR.
- Reopen the gate: fresh agent readers and an owner re-read
  (`project_plans/rust-check-parity/implementation/plan.md:716`).
- Correct the Task 1.1.1a paragraph to match the new output.

### Epic 1.4: Verify and ship

#### Story 1.4.1: Show the gate is green
**As a** reviewer, **I want** the test output and the open criteria stated, **so that** an unmet
gate is not merged as done.
**Acceptance Criteria**:
- AC5: no PROVISIONAL.
  - *Given* commit `a47f69b`, *When* `src/rust_parity/wording_pins.rs` is searched for
    `PROVISIONAL`, *Then* there is no match.
- AC6: `cargo test` passes.
  - *Given* the branch with the doc edit, *When* `cargo test` runs, *Then* it exits 0, including
    `doc_legend_should_EqualLabelConstants_When_Rendered`, and the output is shown.

**Files**: none

##### Task 1.4.1a: Test and open the draft PR (XS)
- Run `cargo test` and show the output before any completion claim.
- Open the PR as a draft. Its `Fixes https://github.com/tstapler/kibitzer/issues/213` line would
  close the issue on merge, so keep it a draft and state at the top that AC0-AC4 are unmet while
  the owner has not answered.
- Run sdd:6-verify, then `/backlog/review`, then `/backlog/status`. If the owner never replies,
  the end state is: doc and comment fixed, AC0-AC4 unmet and reported as blocked, PR draft.

---

## Effort estimate

| Story | Tasks | Class | Raw tokens | Output share | CU (with x1.5-2 verification) | Wall-clock blocker |
|---|---|---|---|---|---|---|
| 1.1.1 doc paragraph | 1 | XS | <30k | 10% | 40-70k | none |
| 1.2.1 record reply | 1 | XS | <30k | 10% | 40-70k | owner reply |
| 1.3.1 conditional change | 1 | S | 30-80k | 15% | 70-260k | owner choice and re-read |
| 1.4.1 test and PR | 1 | XS | <30k | 5% | 40-60k | CI |

- Size band: Small. About 0.2M CU without Story 1.3.1, about 0.5M with it.
- Critical path: one agent wave per step now (1.1.1, then 1.4.1), then the same after each owner reply.
- Overrun checkpoint: more than 25% above the CU for the completed stories.
- Wall-clock blockers: P1-P4 answers and the OQ5 choice (owner); CI on the PR.
- Bands and weights INFERRED; recalibrate after the first implementer run.
