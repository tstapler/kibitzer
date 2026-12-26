# Rust coverage note: owner read of the wording (Task 1.9f)

Issue: https://github.com/tstapler/kibitzer/issues/213 (closed 2026-12-24). The Rust coverage note
shipped in PR #205 (merged 2026-12-21) without an owner read of the wording recorded.

## Facts

- The note wording is in `src/rust_parity/coverage.rs` and pinned by `src/rust_parity/wording_pins.rs`.
- Four fresh-reader rounds are recorded in `docs/rust-parity.md#notes-wording`.
- No owner read, acceptance or waiver of the wording is recorded in this repo. The closed issue
  carries a comment, which is not treated as a decision here.

## Scope of this change

- Remove claims of an owner decision from `docs/rust-parity.md`, `wording_pins.rs` and `coverage.rs`
  comments; say "no owner decision recorded".
- Replace stale wording and measurements in `docs/rust-parity.md` with output re-measured on
  `kibitzer 0.1.35`.
- Documentation and comments only; no behavior change.

## Acceptance

- `cargo fmt --check`, `cargo test rust_parity`, `rust_coverage` and `explain` pass.
- `kibitzer run` reports no NEW markdown-link findings on the changed docs (`docs/rust-parity.md` has 30
  existing `#opt-in` findings, unchanged by this PR).
- `grep -rniE "owner (accepted|closed|waive)" docs/rust-parity.md src/rust_parity` finds nothing.
