# Validation Plan: rust-coverage-note-owner-read

**Date**: 2026-12-24

Supersedes `../validation.md`. Complexity 1: one check per requirement. No new tests are written.

## Waiver (2026-12-24)

The owner closed request `e9a8c4f1` with "close: waive AC1-4". V0-V4 (criteria 0-4, zero-based)
are **WAIVED**: no owner read of P1-P4 was done, and none of them is met. This overrides the
BLOCKED status in the table below. V5 (OQ5): no wording change was requested.

## Happy Path Scenario

Given #205 merged with no recorded P1-P4 answers and the owner holding real `kibitzer run` output,
when the owner replies to request `e9a8c4f1-c27c-40e7-ba26-b47a3e01c226`, then "Notes wording" in
`docs/rust-parity.md` holds their verbatim answers and each is judged against its pass criterion.

## Owner-only rule (applies to V0-V4 and V5)

- Only the owner's own words in the reply to `e9a8c4f1` count. No agent-written, inferred,
  paraphrased or relayed answer satisfies a check, and no automated test stands in for one.
- Status stays **BLOCKED** until those words arrive. A partial reply unblocks only the prompts answered.
- A waiver is recorded as a waiver and meets none of AC0-AC4.
- The met/not-met judgement is labelled as the agent's reading.

## Requirement → Check Mapping

All checks are in `docs/rust-parity.md` "Notes wording" unless stated. Status is as of 2026-12-24.

### Owner checks (manual)

| ID | Requirement | Passes when | Status |
|----|-------------|-------------|--------|
| V0 | AC0: dated owner answer block | A block headed `Owner read, <reply date>` shows each prompt as sent with the owner's words, matching the reply character for character. A date other than 2026-12-24 is reported as a mismatch, not backdated. | BLOCKED |
| V1 | AC1 (P1, OQ1) | The owner's answer names at least one limit and is not an unqualified "clean". | BLOCKED |
| V2 | AC2 (P2, OQ2) | The owner's answer names `kibitzer check list`, `kibitzer explain rust` or `kibitzer check enable`. | BLOCKED |
| V3 | AC3 (P3, OQ3) | The owner's answer reads the `enabled opt-in:` group as "the check ran", not "broken" or "clean". The `rust-error-context` substitution for `ignored-error-rust` is noted as a deviation. | BLOCKED |
| V4 | AC4 (P4, OQ4) | The owner's answer picks `kibitzer:ignore` (one site) or `report_false_positive` (general error). | BLOCKED |
| V5 | OQ5: dropped check name | The owner's verbatim choice is recorded. "Accept": `git diff --merge-base master --stat -- src/rust_coverage.rs` prints nothing. "Fix": V8 applies, the widened file list is recorded, the backtest numbers are in the PR, and fresh readers plus the owner re-read. No reply: reported as open, no source change. | BLOCKED |

A failing answer in V1-V4 is recorded as given; the criterion stays unmet and the owner is asked
whether to change the wording.

### Agent-runnable checks

| ID | Requirement | Check | Passes when | Status |
|----|-------------|-------|-------------|--------|
| V6 | AC5: no PROVISIONAL or "owner read pending" | `git grep -nE "PROVISIONAL\|owner read pending" -- src/rust_parity/wording_pins.rs` | No match (exit 1) | PASS |
| V7 | AC6: tests pass | `cargo test` | Exit 0, output shown; rerun after any later edit | Not run |
| V8 | AC7: changed constants keep pins and legend in step | `summary_wording_should_MatchPinnedText_When_ConstantsRead` and `doc_legend_should_EqualLabelConstants_When_Rendered` (`src/rust_parity/wording_pins.rs`); for a drop-order change also `truncation_should_DropInFixedOrder_When_LineExceedsLimit` (`src/rust_coverage.rs`) | They pass within V7, with pin literals edited in the same commit as the constant. If no constant changes, AC7 does not apply; say so. | Conditional |
| V9 | Output captured from a real Rust file | Manual: the output given to the owner comes from `kibitzer run` on the copy of ripgrep `crates/core/main.rs` and is in the backlog item's activity log | The `note:` line is there unedited | Activity log not checked in this phase |
| V10 | No agent writes an answer | Manual: read `git diff --merge-base master -- docs/rust-parity.md` against the reply | No answer, confirmation or waiver is attributed to the owner beyond the reply text | Run before the PR and after each reply |
| V11 | Source edits limited to the allowed files | `git diff --merge-base master --stat -- src` | Only `wording_pins.rs`; `coverage.rs` or `rust_coverage.rs` only if the owner asked for that change (V5 or a failed prompt) | PASS |
| V12 | Out of scope: no checker ports or Epic 2-7 work, prompts and pass criteria unchanged, no release | `git diff --merge-base master --stat -- Cargo.toml project_plans/rust-check-parity`, plus V11 | Prints nothing; no version tag pushed | PASS (diff) |
| V13 | Plan Story 1.1.1: doc states the collapsed-count forms (supports AC0-AC4) | `git grep -n -e "enabled opt-in: 1" -e "enabled but idle: 1" -- docs/rust-parity.md` | Both forms appear; the legend table is unchanged (V7 parses it) | FAIL until Task 1.1.1a |

## UX Acceptance Tests

None: there is no `design/ux.md`. The reader-facing behaviour is what V1-V4 check.

## Test Stack

- **Unit**: existing Rust tests through `cargo test`
- **Integration**: N/A (no data store or external call)
- **E2E / UX**: manual owner read (V0-V5)
- **Migration**: N/A

## Coverage

No new code paths, so no line-coverage target. Requirement coverage: AC0-AC7, OQ1-OQ5 and the
scope and constraint items in `requirements.md` each have a check above.
