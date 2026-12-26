# Build vs. buy: rust-coverage-note-owner-read

Scope: recording the owner's P1-P4 read, a comment fix, and at most a wording tweak (possibly OQ5,
`enabled opt-in: 1` with no name or outcome). The note already has priority-based shortening:
`DETAIL_LEVELS` drop order against `MAX_NOTE_CHARS = 320` (`src/rust_coverage.rs`, `line()`), with
the constants in `src/rust_parity/coverage.rs`. `CheckStatus::line` separately cuts listing lines
at 160 characters.

No web search or crate survey was run; the library and SaaS entries rest on general knowledge.

## 1. OSS library (priority-based truncation, e.g. a width-aware truncate crate)

- Pros: handles display width and Unicode boundaries.
- Cons: the generic helpers I know of cut text; they do not drop whole semantic groups in priority
  order or collapse names to counts, which is what this note does. Adds a dependency and a rewrite
  for a wording chore.
- Verdict: reject.

## 2. SaaS (e.g. a hosted copy or wording review tool)

- Pros: could flag readability problems.
- Cons: cannot stand in for the owner's read, which is the gate. Sends repo output outside and adds
  a network dependency for a one-off.
- Verdict: reject.

## 3. Hand-written new code

- Pros: could special-case OQ5 directly.
- Cons: a second shortening path beside the existing one, which pin and budget tests would not cover.
- Verdict: reject.

## 4. Reuse the existing in-repo budget logic

- Pros: already implemented and tested. A wording change is a constant plus its pin. An OQ5 fix
  would likely be a change to the `DETAIL_LEVELS` order or the `active.len()` fallback in
  `src/rust_coverage.rs`.
- Cons: keeping the name costs characters, so another detail must drop first. An OQ5 fix also
  touches `src/rust_coverage.rs`, which the current constraints in `requirements.md` and `plan.md`
  do not allow (they list only `coverage.rs` and `wording_pins.rs`).
- Verdict: adopt. No new dependency. If the owner asks for the OQ5 fix, widen the plan's file list
  first and backtest the before and after note output, as `CLAUDE.md` requires for functional
  changes.
