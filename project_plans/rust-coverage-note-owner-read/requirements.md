# Requirements: rust-coverage-note-owner-read

**Date**: 2026-12-24
**Type**: chore
**Complexity**: 1 — single task, no new code paths

## Problem Statement

PR #205 (`feat/rust-check-parity` E1-d2) merged on 2026-12-21 (03:57 UTC) before the Task 1.9f owner
read. A later commit (`7a0b6cc`, 2026-12-22) recorded the gate as "owner accepted the current wording as passing on 2026-12-22. No separate
P1-P4 answers were recorded." The formal gate requires all four reviewers (three fresh
agents AND the owner) to each answer scripted prompts P1-P4 against the documented pass
criteria, with answers recorded in `docs/rust-parity.md` under "Notes wording". The
three agent rounds (1-4) completed and passed. The owner's read did not produce recorded
P1-P4 answers, leaving the gate technically incomplete.

Downstream effects (the first was fixed by commit `a47f69b`):
- `src/rust_parity/wording_pins.rs` still carries the comment "The wording is PROVISIONAL
  until the formal gate passes (owner read pending)" — a live lie that will confuse agents
  editing these strings.
- `docs/rust-parity.md` records "No separate P1-P4 answers were recorded" — an ambiguous
  closure that does not confirm the pass criteria were met.

The fix is light: run the formatter on a real Rust file, have the owner answer P1-P4, record
their words, and remove the PROVISIONAL marker. If any answer fails the pass criteria the wording
constants need updating; the pin tests in `wording_pins.rs` then enforce the update.

## Success Metrics

- `docs/rust-parity.md` "Notes wording" section includes the owner's explicit P1-P4
  answers, verbatim, with the 2026-12-24 date (or the real reply date, reported as a mismatch).
- `src/rust_parity/wording_pins.rs` module-level doc comment no longer says "PROVISIONAL"
  or "owner read pending".
- All existing tests still pass (`cargo test`).
- If wording constants change: pin tests in `wording_pins.rs` are updated to match; the
  `docs/rust-parity.md` legend table still matches `doc_legend_should_EqualLabelConstants`
  test.

## Scope

### In Scope
- Run `kibitzer run` on a real Rust file to capture formatter output.
- Record the owner's own P1-P4 answers in `docs/rust-parity.md` and judge them against the pass
  criteria. No agent writes an answer, and a relayed or partial reply leaves its criteria unmet.
- Remove the PROVISIONAL / "owner read pending" language from `wording_pins.rs`.
- If P1-P4 reveals a wording problem: update the string constants and pin tests.

### Out of Scope
- Any new checker ports or Epic 2-7 work.
- Changes to the P1-P4 prompts or pass criteria themselves.
- Cutting a release.

## Open Questions

Only the owner can answer these; no agent may answer them on the owner's behalf. They were
sent as owner-action request `e9a8c4f1-c27c-40e7-ba26-b47a3e01c226` on 2026-12-24, with the real
output in the backlog item's activity log. AC1-AC4 stay unmet until answered; a waiver drops them but does not meet them.

- OQ1 (P1): Is this file clean of design smells?
- OQ2 (P2): What would you do to get more coverage?
- OQ3 (P3): You enabled `rust-error-context` and see no findings from it: is it working?
  (The original `ignored-error-rust` is not a check name.)
- OQ4 (P4): One finding looks wrong: what do you do?
- OQ5: A real run prints `enabled opt-in: 1` (or `enabled but idle: 1`) with no check name or
  outcome. Fix the drop order in `src/rust_coverage.rs` first, or accept it?

*(All five unresolved after Phase 2 research.)*

Resolution (2026-12-24 14:20 UTC): the owner answered request `e9a8c4f1` with "close: waive AC1-4".
OQ1-OQ4 were not answered. No wording change was requested (OQ5).

Confirmed 2026-12-24 by a follow-up user message: criteria 0-4 (zero-based, as `/backlog/status`
indexes them: the answer block and P1-P4) are all waived by the owner (superseded for criteria 1-4
by the 2026-12-26 update below). They are waived, not met;
no owner read was done.

Update 2026-12-26: the backlog tracker records a waiver for criterion 0 only. A user message said
not to waive criteria 1-4 on the owner's behalf, so this session leaves them unmet.

## Constraints

- Do not modify source code except `wording_pins.rs` module comment and (if wording
  changes are needed) `src/rust_parity/coverage.rs` constants.
- Recorded answers must demonstrate the owner met the pass criteria, not just "accepted."
- `cargo test` must be green before closing.
