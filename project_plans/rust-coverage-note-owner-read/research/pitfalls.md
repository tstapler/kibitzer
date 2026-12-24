# Pitfalls: closing the owner wording gate (Task 1.9f)

Checked 2026-12-24 at `a66f350`. cargo was not run; test behaviour below is from reading the source.

## 1. What goes wrong with a human-gated wording check

- **Acceptance recorded as a pass.** The gate needs P1-P4 answers from all four reviewers
  ([plan.md:716](../../rust-check-parity/implementation/plan.md)). `docs/rust-parity.md:463` says the
  owner accepted the wording "as passing the formal gate", while lines 514-515 say no answers were
  recorded. A waiver is a legitimate outcome, but it should be written as a waiver.
- **An agent answers for the owner.** `../plan.md` Task B says "Answer the four prompts" without
  naming the owner, and Task D pre-writes "Wording confirmed by owner P1-P4 read on 2026-12-24".
  Both contradict the Open Questions in `requirements.md`.
- **The gate is merged past.** The PR #205 body said "Not ready to merge ... the owner's own read is
  outstanding", and it was merged anyway.
- **The text read is not the text shipped.** The output has changed since the rounds and the
  2026-12-22 acceptance (section 3). Ask the owner to read current output, and record the commit or
  version with the answers.
- **P3 is ambiguous.** The original prompt names `ignored-error-rust`, which `requirements.md` says
  is not a check. Its pass criterion expects the `enabled opt-in:` group, but the current line can
  print that group (or `enabled but idle:`) as a bare count. Record the prompt as actually asked.

## 2. Statements contradicted by code or history

### PR #205 and timeline

`gh pr view 205`: `mergedAt 2026-12-21T03:57:19Z` (2026-12-20 19:57 PST), merge commit `279648c`.
The owner acceptance is commit `7a0b6cc`, 2026-12-22 12:42 PST, after the merge. So
`requirements.md:9-10` ("merged on 2026-12-20 with the Task 1.9f gate recorded as 'owner
accepted ... 2026-12-22'") is impossible. At merge, the doc said "Not run: the OWNER READ"
(`git show 279648c:docs/rust-parity.md`, line 297).

### Other `requirements.md` statements

- Lines 18-20 (`wording_pins.rs` still says PROVISIONAL): stale, fixed by `a47f69b`.
  `research.md`, `plan.md` and `validation.md` still treat it as open (AC6 is already met).
- "Pin tests ... enforce the update": only partly. They pin constants and caps
  (`src/rust_parity/wording_pins.rs`), not how `src/rust_coverage.rs` composes, orders or truncates
  the line.
- Constraint "source changes only in `wording_pins.rs` and `coverage.rs`": a fix for OQ5 (the
  dropped names) is in `src/rust_coverage.rs` (`DETAIL_LEVELS`, around line 590), so the constraint
  would block it, unless the fix is only raising `MAX_NOTE_CHARS`.

### `docs/rust-parity.md` "Notes wording" and nearby

Real run of installed `kibitzer 0.1.34` on a one-file crate, after `check enable layering`:

```text
note: Rust: 15 checks ran on 1 file (syntax-rules-rust, +14 more ran with no findings), 2 findings; 21 opt-in checks available but off (enable: kibitzer check enable <name>); enabled but idle: 1; new default in v0.1.34: 6; all Rust checks: kibitzer check list --language rust
hint: layering needs architecture.layers in .kibitzer/inspect.json (...)
```

| Doc statement | Actual |
|---|---|
| Lines 495-496: idle reads `enabled but idle: layering (no layers declared)` | `enabled but idle: 1`; only the hint names the check |
| Lines 478-479: enabled opt-in shows `layering (did not run: ...)` | Same, names dropped (superseded by round 3 anyway) |
| Lines 483, 501: 246 by default, 295 idle | 275 with idle, and only after dropping names and promoted names. `MAX_NOTE_CHARS` comment in `coverage.rs` repeats the old figures |
| Lines 412-417 ("first six then `+N more`", false-positive pointer in the note) | `NOTE_NAMES_CAP = 2`; the pointer is a `hint:` line |
| Line 420 example and line 558 walkthrough ("9 opt-in", "14 checks") | 22 opt-in by default, 15 checks, plus `new default in v0.1.34: 6` |
| Lines 514: owner accepted the "current wording" | The `new default` group comes from `PROMOTED_IN` entries added 2026-12-23, after acceptance |

No test covers the "Notes wording" prose or the examples; the doc test reads only "Status legend".

## 3. Risks of changing wording or the length budget

- **Truncation is silent.** `line()` picks the first `DETAIL_LEVELS` entry that fits
  `MAX_NOTE_CHARS` (320). Longer wording removes enabled names first, then promoted names, skip
  reasons and ran-check names. If even the last level is too long, it is printed over budget.
- **Raising the budget reverses a recorded decision.** Doc lines 474-476 restructured the note
  "rather than the limit raised again" (400 to 700 was rejected).
- **Output depends on the version.** `new default in v0.1.34` disappears on 0.2.0
  (`same_minor_line`), so a length measured today is not stable, and the next promotion adds to it.
- **Pins and doc move together.** A constant change needs the pin in `wording_pins.rs`
  (including its array length of 24 if a constant is added). A cap change needs
  `assert_eq!(MAX_NOTE_CHARS, 320)`. `src/rust_coverage.rs` tests assert structure and some exact
  substrings (for example line 1351). The doc legend must still match `STATUS_LABELS`.
- **Backtest rule.** A change to the note's text, budget or drop order changes what kibitzer does,
  so `CLAUDE.md` requires a backtest: baseline build vs head on the same corpus, comparing note
  length and which names survive (default, idle opt-in, several enabled, skipped files), with
  numbers in the PR. `check backtest <name>` is per checker and does not cover the note. The
  comment-only and docs-only closure path is exempt.
- **Gate rule on revision.** Plan line 716 requires fresh agent readers and an owner re-read after
  any wording revision. A revision without that reopens the gate.
