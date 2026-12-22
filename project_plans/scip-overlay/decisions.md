# SCIP overlay: owner decisions D-S1, D-S2, D-S3

**Status: Proposed, awaiting the owner.** Guidance requests `262519e7`, `263e0b39` and `7f08dda1` all read `pending` on 2026-12-22. An earlier revision recorded these as accepted; no owner reply was confirmed. The S1-S5 code already follows the recommendations below, so a different answer means reworking it. Evidence: [`research/s0-spike.md`](research/s0-spike.md). Design: [`design.md`](design.md) Sections 5 and 9.

## D-S1: Spike timing relative to Epic 6

- **Question**: run S0 now, alongside Epic 6's spike (ADR-004), or only after Epic 6's go/no-go?
- **Facts**: S0 is done and cost 12.8 s of tool time on ripgrep. It shows a name-only resolver (emulated with oracle call sites) agrees with the compiler on 56 % of in-repo calls and 50 % of method calls.
- **Recommendation**: **now, in parallel.** The measurement is already in hand; waiting would only delay Epic 6's spike, which can reuse the same sample and compare against it.
- **Decision: _pending_**

## D-S2: Decoder dependency

- **Question**: hand-written decoder for the five SCIP messages, or `prost` with a checked-in `scip.proto`?
- **Facts**: the fields needed are few (`Index.documents = 2`, `Document.relative_path = 1`, `occurrences = 2`, `Occurrence.range = 1`, `symbol = 2`, `symbol_roles = 3`, `enclosing_range`, `Metadata.project_root`). Real artifact: 8.3 MB. `prost` adds a crate to the cargo-dist release build and needs owner approval per `design.md` Section 4.2.
- **Recommendation**: **hand-written**, with fixtures from `rust-analyzer scip` and field numbers pinned in a comment. No new runtime dependency; the message subset is stable and small. Revisit if the reader needs more than these messages.
- **Decision: _pending_**

## D-S3: Opt-in Rust rows requiring a SCIP artifact

- **Question**: if the heuristic Rust call graph is a no-go, may `list_callers`/`list_callees` ship for Rust as opt-in, "requires a SCIP artifact"?
- **Facts**: the S0 sample is under ADR-004's 70 % bar for methods (see report), though free fns clear it. Rows stay `Planned` today (`docs/rust-parity.md`).
- **Recommendation**: **yes, opt-in only**: with no artifact the rows stay `Planned` and output is unchanged; with an artifact they are `Supported (opt-in)` once the S4 backtest passes with every difference explained.
- **Decision: _pending_**
