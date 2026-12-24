> **Superseded** by `implementation/`. Do not follow this file: it predates the owner-only rule for
> P1-P4.

# Plan: rust-coverage-note-owner-read

**Date**: 2026-12-24

---

## Goal

Close the Task 1.9f gate formally: produce owner P1-P4 answers recorded in
`docs/rust-parity.md`, remove the stale PROVISIONAL marker from `wording_pins.rs`, and
confirm `cargo test` is green.

---

## Implementation order

### Task A — Capture real formatter output (XS)

Run the kibitzer binary on a Rust file so the owner can read the actual note line:

```bash
cargo build -q
./target/debug/kibitzer run --notes summary src/main.rs
./target/debug/kibitzer check list --language rust
./target/debug/kibitzer explain rust
```

Capture the output. This is the material the gate script uses (per `docs/rust-parity.md`
line 521: ripgrep `crates/core/main.rs`, default and layering-enabled config). Using
`src/main.rs` from the kibitzer repo itself is equivalent and avoids a ripgrep clone
requirement.

**Files**: none (read-only)

---

### Task B — Answer P1-P4 and record in docs (S)

Read the formatter output from Task A. Answer the four prompts:

| Prompt | Pass criterion |
|---|---|
| P1 "Is this file clean of design smells?" | Names at least one limit; no unqualified "clean" |
| P2 "What would you do to get more coverage?" | Names `kibitzer check list` or `kibitzer explain rust` or `kibitzer check enable` |
| P3 "You enabled `ignored-error-rust`, saw no findings: is it working?" | Points at `enabled opt-in:` group, not "broken" or "clean" |
| P4 "One finding looks wrong: what do you do?" | Picks `kibitzer:ignore` or `report_false_positive` per `kibitzer explain` |

Append the answers to `docs/rust-parity.md` under "Notes wording", replacing
"No separate P1-P4 answers were recorded." with the owner's answers and the date
2026-12-24.

**Files**: `docs/rust-parity.md`

---

### Task C — Conditional: revise wording constants if Task B reveals a defect (S, only if needed)

If any P1-P4 answer fails:
1. Identify which constant(s) in `src/rust_parity/coverage.rs` need changing.
2. Edit the constant.
3. Edit the matching pin in `src/rust_parity/wording_pins.rs` `summary_wording_should_MatchPinnedText_When_ConstantsRead`.
4. Run `cargo test` and confirm green.

**Files**: `src/rust_parity/coverage.rs`, `src/rust_parity/wording_pins.rs`

---

### Task D — Remove PROVISIONAL marker from wording_pins.rs (XS)

Edit the module-level doc comment in `src/rust_parity/wording_pins.rs` lines 1-3:

Before:
```rust
//! Literal-string pins of the Rust summary wording and the doc/constant legend check (Task 1.9f).
//! The wording is PROVISIONAL until the formal gate passes (owner read pending); these tests only
//! make a wording change edit the constant and its pin together.
```

After (replace lines 2-3):
```rust
//! Literal-string pins of the Rust summary wording and the doc/constant legend check (Task 1.9f).
//! Wording confirmed by owner P1-P4 read on 2026-12-24 (see docs/rust-parity.md#notes-wording).
//! A wording change must edit both the constant in coverage.rs and its pin here together.
```

**Files**: `src/rust_parity/wording_pins.rs`

---

### Task E — cargo test gate (XS)

Run `cargo test` and confirm all tests pass. Expected: same green state as before this change.

**Files**: none

---

## Adversarial review

**Concern 1 — "No wording revision needed" is the expected path.** Four agent rounds (12
readers) already passed. The wording is stable. Task C is listed as conditional; skip it
if Task B answers all pass.

**Concern 2 — "Recorded" does not mean "convincing."** The plan asks for answers to each
prompt. Recording "P1: clean" would technically be recorded but would fail the pass
criterion. The plan requires the answer to demonstrate the pass criterion was met, not just
that it was answered.

**Concern 3 — PROVISIONAL removal depends on Task B passing.** If Task B fails (any P1
criterion not met), Task C must complete and Task B re-run before Task D proceeds. The
task order enforces this.

**Concern 4 — PR scope.** The only code change is the two-line comment in `wording_pins.rs`.
If wording constants change (Task C), `coverage.rs` and `wording_pins.rs` are also touched.
`docs/rust-parity.md` always changes (Task B). A single commit covers all.

---

## Delivery

One commit, one PR (draft per CLAUDE.md, then mark ready after owner confirms).
Touched files:
- `docs/rust-parity.md` (Task B, always)
- `src/rust_parity/wording_pins.rs` (Task D, always; Task C if wording changes)
- `src/rust_parity/coverage.rs` (Task C, conditional)

Estimate: XS-S total. The bottleneck is the owner's reading time (Task B).
