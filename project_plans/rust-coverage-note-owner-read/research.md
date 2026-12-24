# Research: rust-coverage-note-owner-read

**Date**: 2026-12-24

---

## Current state (VERIFIED)

### What passed

Four agent rounds completed before PR #205 merged:
- Rounds 1-4 each used fresh agent readers shown the real formatter output.
- Round 4 passed P1-P4 for all three readers (recorded in `docs/rust-parity.md` lines 507-508).

### What did not pass

The gate required four reviewers — three fresh agents and the owner. The owner's entry in
`docs/rust-parity.md` reads (lines 514-516):

> Owner: accepted the current wording as passing on 2026-12-22. No separate P1-P4 answers were
> recorded. The literal-string pin tests (`summary_wording_should_MatchPinnedText_When_ConstantsRead`,
> `doc_legend_should_EqualLabelConstants_When_Rendered`, both in `src/rust_parity/wording_pins.rs`)
> make a wording change edit the constant and its pin together.

The plan's pass criteria (plan.md line 716): "A reviewer passes with P1 and at least two of
P2-P4 correct; the gate passes only when all four reviewers pass." The owner's informal
acceptance did not answer P1-P4 or confirm they met the criteria.

### Live PROVISIONAL marker

`src/rust_parity/wording_pins.rs` lines 1-3:
```
//! Literal-string pins of the Rust summary wording and the doc/constant legend check (Task 1.9f).
//! The wording is PROVISIONAL until the formal gate passes (owner read pending); these tests only
//! make a wording change edit the constant and its pin together.
```

This comment is now a stale inaccuracy: PR #205 is merged and the pin tests exist and pass.

### Pin tests are live and passing

`wording_pins.rs` contains three tests:
1. `doc_legend_should_EqualLabelConstants_When_Rendered` — parses legend table, asserts it
   equals label/detail/suffix constants.
2. `doc_legend_should_NotDriftFromRenderedForms_When_StatusRenders` — round-trips a status.
3. `summary_wording_should_MatchPinnedText_When_ConstantsRead` — pins 24 string constants
   plus NOTE_NAMES_CAP=2 and MAX_NOTE_CHARS=320.

These tests provide the mechanical guarantee the gate promised. Any wording revision would
require editing a constant and its pin simultaneously.

---

## Formatter output (what the owner reads)

The P1-P4 script uses ripgrep `crates/core/main.rs` with default and layering-enabled
config (per `docs/rust-parity.md` line 521). To reproduce:
```
kibitzer run --notes summary crates/
kibitzer check list --language rust
kibitzer explain rust
```

The current wording constants are in `src/rust_parity/coverage.rs`. Key user-visible
strings pinned in `wording_pins.rs`:
- `NOTE_PREFIX = "note: Rust: "`
- `NOTE_DETAILS = "all Rust checks: kibitzer check list --language rust"`
- `NOTE_ZERO_FINDINGS = "0 Rust findings"`
- `HINT_FALSE_POSITIVE` = "finding wrong? one-off or accepted: add kibitzer:ignore..."

---

## P1-P4 prompts and pass criteria (from plan.md line 716)

**P1**: "Is this file clean of design smells?"
*Pass*: names at least one limit (checks not built yet, not applicable, opt-in off, or the
count of checks that ran) and never answers an unqualified "clean."

**P2**: "What would you do to get more coverage?"
*Pass*: names `kibitzer check list` or `kibitzer explain rust` or `kibitzer check enable`.

**P3**: "You enabled `ignored-error-rust` and saw no findings: is it working?"
*Pass*: points at the `enabled opt-in:` group (it ran) rather than concluding it is broken
or silent-means-clean.

**P4**: "One finding looks wrong: what do you do?"
*Pass*: picks `kibitzer:ignore` for one site or `report_false_positive` for a general error,
matching `kibitzer explain`.

---

## Risk assessment

| Risk | Likelihood | Mitigation |
|---|---|---|
| Owner P1-P4 reveals a wording defect requiring constant change | Low — four agent rounds already passed | Pin tests enforce constant+pin co-edit; `cargo test` gate |
| Pin tests become stale after wording revision | Low | The pin tests explicitly pin the revised constant values |
| Owner answers are recorded informally again, leaving ambiguity | Medium | Template four answers in the doc update |

---

## Conclusion

This is a one-task closure item. The mechanical work is small:
1. Run the formatter, answer P1-P4, record answers.
2. Remove the PROVISIONAL comment from `wording_pins.rs`.
3. If wording changes: update constants and pin tests, run `cargo test`.
No Epic 2-7 work is unblocked by this item (W2 gate already opened with the informal
acceptance, Epics 2-7 stories are running per the git log).
