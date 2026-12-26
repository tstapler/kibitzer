> **Superseded** by `implementation/`. Do not follow this file: it predates the owner-only rule for
> P1-P4.

# Validation: rust-coverage-note-owner-read

**Date**: 2026-12-24

---

## Requirements traceability

| AC | Requirement | Plan task | Validation method |
|---|---|---|---|
| AC1 | Owner P1-P4 answers recorded in `docs/rust-parity.md` | Task B | Manual review: each answer names the criterion met |
| AC2 | P1 names at least one limit, no unqualified "clean" | Task B | Manual check of recorded P1 answer |
| AC3 | P2 names `kibitzer check list`, `explain rust`, or `check enable` | Task B | Manual check of recorded P2 answer |
| AC4 | P3 points at `enabled opt-in:` group, not "broken" or "silent" | Task B | Manual check of recorded P3 answer |
| AC5 | P4 picks `kibitzer:ignore` or `report_false_positive` | Task B | Manual check of recorded P4 answer |
| AC6 | `wording_pins.rs` module comment no longer says PROVISIONAL | Task D | `grep -c "PROVISIONAL" src/rust_parity/wording_pins.rs` returns 0 |
| AC7 | `cargo test` green | Task E | Test run output shows all tests pass |
| AC8 | If constants changed: pin tests updated and legend test passes | Task C | `cargo test rust_parity` |

---

## Automated checks

```bash
# AC6
grep -c "PROVISIONAL" src/rust_parity/wording_pins.rs
# expected: 0

# AC7
cargo test

# AC8 (if Task C ran)
cargo test -p kibitzer rust_parity
```

---

## Open questions / risks

1. **Wording revision path not tested in advance.** The conditional Task C path (revise
   constants) is well-understood from the original plan but has not been exercised on this
   repo state. If constants change, run `cargo test` specifically on `rust_parity::wording_pins`
   tests to catch any pin mismatch immediately.

2. **Gate closure retroactive effect on W2.** Epics 2-7 stories already started (W2 gate
   was treated as open with the informal acceptance). This closure is a documentation fix,
   not a blocker; no Epics 2-7 stories need to pause.
