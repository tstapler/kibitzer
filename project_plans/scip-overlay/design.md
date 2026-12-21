# Design note: SCIP overlay for call and reference edges

**Status**: Draft for owner review. Not scheduled. Nothing here is built.
**Related**: umbrella #184; `project_plans/rust-check-parity/decisions/ADR-004-rust-call-graph-spike-gate.md`; plan Epic 6 (Rust call graph).
**Origin**: technique evaluation of [spannercg](https://github.com/cloudspannerecosystem/spannercg) and [Serena](https://github.com/oraios/serena). Both lean on compiler-grade reference resolution (spannercg through optional SCIP artifacts, Serena through language servers). Kibitzer resolves calls with tree-sitter heuristics.

Evidence labels: **VERIFIED** (I ran it or read the cited file) and **INFERRED** (reasoned, not run).

## 1. Problem

Kibitzer's call graph is heuristic and Go/TS/JS only:

- `call_graph_supports` returns true only for Go, TypeScript, Tsx and JavaScript (`src/symbol_extract.rs:1156`). VERIFIED.
- Resolution is by name: a bare identifier is looked up among functions, a qualified call among methods by its last segment (`resolve_one_call_edge`, `src/arch_model.rs:705`). Ambiguity yields an `unresolved` edge. VERIFIED.
- Rust has no call edges at all, so `list_callers`/`list_callees` are `Planned (see #184)` (`docs/rust-parity.md:445`). VERIFIED.
- Known false-positive source for call-graph checks: callers in files the model does not cover (`docs/push-down-method-false-positives.md:25`). VERIFIED.

Epic 6 plans a hand-written Rust resolver behind a go/no-go spike (>= 70% correct on a 50-call sample; ADR-004). For Rust, `recv.method()` and trait dispatch need type information that tree-sitter does not have.

## 2. Proposal

Let a repo supply a precomputed **SCIP index** (<https://github.com/scip-code/scip>, Apache-2.0) as an optional input. Where it covers a file, its reference occurrences replace Kibitzer's name-based guess; where it does not, behavior is unchanged.

- Kibitzer never runs a language server or the project's build. A platform job or the developer produces `index.scip` (for Rust: `rust-analyzer scip <path>`; rust-analyzer 1.98.1 is installed here).
- **Absent file means identical output.** No SCIP, no change.
- It is a resolver, not a new checker. It improves `call_edges`, so `list_callers`, `list_callees` and the call-graph checks get better input.

### Non-goals

- Running or embedding rust-analyzer, an LSP client, or a build.
- Symbol editing, rename, memory, a dashboard, or a shared remote graph (the other things spannercg and Serena do).
- Replacing tree-sitter extraction. SCIP supplies edges, not symbols or the checks' other inputs.

## 3. What rust-analyzer actually emits

Fixture: a 6-line crate (`S`, inherent method `d`, trait `T` with default `t`, free fns `a` and `b`, with `a` calling all of them on one line). `rust-analyzer scip .` took 4.4 s and wrote a 2,826-byte file. Decoded with `protoc --decode=scip.Index`. VERIFIED, one tiny crate only.

| Finding | Consequence for the design |
|---|---|
| `position_encoding` is `UTF8CodeUnitOffsetFromLineStart`; positions are 0-based line and column in the deprecated repeated `range` field (not the newer `single_line_range` oneof). | The reader must handle both encodings and convert to Kibitzer's 1-based lines. |
| Four calls on one line (`b() + s.d() + s.t() + S.d()`) appear as separate occurrences with distinct columns. | `RawCallSite` carries only `line` (`src/symbol_extract.rs:1146`). Column is needed to tell calls on one line apart, so the join cannot be line-only. |
| Definition occurrences (role bit `Definition = 0x1`) carry an `enclosing_range` spanning the whole item (fn `d` at line 1, cols 9-36; `a` at line 5, cols 0-53). Reference occurrences carry the **target's** enclosing range, not the caller's. | The caller of a reference is the definition whose enclosing range contains the reference position. This needs no `SymbolNode` end line. |
| Symbols are strings: `rust-analyzer cargo fx 0.1.0 impl#[S]d().` (inherent), `...T#t().` (trait method), `...b().` (free fn). | Do not parse these to find names. Join by position instead (below). |
| Operators resolve to external references (`core ... Add<Self>add()`), and `local N` symbols appear for bindings. | Ignore `local` symbols and symbols in external packages that have no `SymbolNode`. |

## 4. Design

### 4.1 Input and config

- New optional `architecture.scip: ["path/to/index.scip", ...]` in `.kibitzer/inspect.json`. Relative paths are relative to the repo root. One artifact per language, as spannercg recommends.
- A missing, empty or unreadable file is a **warning line in the run output and a no-op**, never an error that fails a check run.
- `Metadata.project_root` is checked against the repo root; a mismatch warns and skips the artifact, since document paths would not join.

### 4.2 Reader

A small hand-written decoder for the five messages needed (`Index`, `Document`, `Occurrence`, `SymbolInformation`'s symbol string only, `SymbolRole`), or `prost` with the checked-in `scip.proto`; decide in Task S1. Field numbers confirmed against the upstream `scip.proto` (`Index.documents = 2`, `Document.relative_path = 1`, `occurrences = 2`, `Occurrence.range = 1`, `symbol = 2`, `symbol_roles = 3`). VERIFIED. No new runtime dependency may be added without owner review (see Section 8).

### 4.3 Join (the load-bearing decision)

Join on **file + position**, never on symbol-string text.

1. **Definitions.** For each definition occurrence, find the `SymbolNode` in the same file whose declaration line matches the occurrence line. That gives `scip_symbol -> SymbolNode::id`. A definition with no matching node (a closure, a macro-generated item) maps to nothing.
2. **References.** For each non-definition occurrence of a symbol that has a mapped definition: the callee is the mapped `SymbolNode`; the caller is the `SymbolNode` whose definition `enclosing_range` contains the occurrence position (innermost wins). Emit `CallEdge { resolved: true, file, line }`.
3. **Unmapped target** (external crate, closure, ambiguous): leave it unresolved with the callee text, exactly as today.
4. **Existing edges** for the same `(file, line, callee)`: SCIP wins when it resolves; a heuristic edge SCIP does not contradict is kept. When they disagree, SCIP wins and the disagreement is counted in the run's summary note (see 4.5).

For Go/TS/JS, where `RawCallSite` already exists, the overlay is a second opinion that can upgrade `unresolved` edges and correct wrong ones. For Rust it is the **only** source of edges, because no Rust call sites are extracted.

### 4.4 Determinism and caching

- Edge order is sorted by `(file, line, column, callee id)` before merging, so output is stable regardless of the artifact's occurrence order (the same class of bug fixed for `replace-magic-literal`).
- The artifact's content hash is part of the model cache key; a changed SCIP file must not serve a cached model.
- A stale artifact (source files newer than the index, or document hashes that no longer match) warns and is not trusted for the affected files. Position joins on edited files would silently mis-attribute edges.

### 4.5 Surfacing

- One summary line per run when an overlay is active: artifacts used, files covered, edges added, edges corrected, edges SCIP could not map. No per-edge noise.
- `list_callers`/`list_callees` responses gain an `unresolved` count and a `source` per edge (`scip` or `heuristic`) so an agent can weigh trust. (This is the JSON-field shape the Epic 6 AC already asks for the count of.)
- Rust parity table: `list_callers`/`list_callees` stay `Planned` until a SCIP artifact is present and the overlay passes its backtest; the `explain` text says what is needed (`rust-analyzer scip`).

## 5. How this changes Epic 6

ADR-004's spike measures a hand-written resolver against a 70% bar. The overlay gives a second route:

- **Go on heuristics** (>= 70% on the sample): Stories 6.2-6.4 proceed as written. The overlay is an optional accuracy upgrade.
- **No-go on heuristics:** instead of recording `Planned` rows, the rows can ship as **opt-in, requires a SCIP artifact**, with accuracy measured against the artifact rather than a sample read by hand.
- Either way the spike should add a measurement: the rate at which SCIP-resolved edges disagree with the heuristic resolver on the same ripgrep calls. That number is the evidence for or against the overlay.
- Prior data point, not a pass or fail: [CodeGraph](https://github.com/colbymchenry/codegraph) (MIT) reports 86.7% "fair coverage" for Rust on ripgrep using tree-sitter heuristics, with no SCIP. Its metric is the share of files with at least one resolved cross-file dependent ("Measured cross-file coverage" in its README), not the share of calls resolved correctly, so it is not comparable to ADR-004's 70% sample bar. It suggests a heuristic route may be viable; our 50-call sample decides.

This is a proposed amendment to ADR-004, to be decided by the owner (D3 in the plan pre-approved the threshold rule, not this alternative).

## 6. Alternatives considered

| Option | Why not (or later) |
|---|---|
| Language servers via LSP (Serena's route) | Needs a running server per language, a built project and process management inside a short-lived CLI. SCIP gives the same references from a file. INFERRED. |
| Hand-written Rust resolver only (ADR-004 as written) | Trait dispatch and `recv.method()` need type information; the 70% threshold exists because of that. Remains the fallback and the baseline to measure against. |
| Embed spannercg or a shared graph | Node, WASM and Spanner; contradicts Kibitzer's local, offline model. |
| Copy Serena code | The Serena application is GPL-3.0-or-later (its `LICENSE`) and Kibitzer is MIT. Ideas only; SolidLSP is MIT but is an LSP layer we are not adopting. |

## 7. Risks

| Risk | Mitigation |
|---|---|
| Stale artifact silently mis-joins edits | Section 4.4 staleness check and a warning; never a failure. |
| rust-analyzer needs a buildable project, proc macros, many minutes on large repos | Not on Kibitzer's path; the artifact is built by the user or CI. Measure the runtime on ripgrep and servo and record it in the docs (not measured yet). |
| Positions differ by encoding (UTF-8 vs UTF-16 columns) | Read `position_encoding` per document; convert; test with a non-ASCII fixture. |
| Merge rule hides real heuristic wins | Count and report disagreements; backtest before default behavior changes. |
| Maintenance of a new input format | Narrow reader, fixture tests, version-pin the `scip.proto` field numbers used. |

## 8. Plan and verification

Cost classes follow `~/.claude/skills/sdd/skills/ESTIMATION.md` (no human-time estimates). Wall-clock blockers: owner decision on Section 5, and an artifact built from a real corpus repo.

| Task | Class | Output |
|---|---|---|
| S0 Spike: decode a ripgrep SCIP file; measure runtime, size, enclosing-range coverage, and the edge disagreement rate vs the heuristic resolver on a 50-call sample | M | Report in `research/`, go/no-go |
| S1 Reader (hand decoder vs `prost`), fixtures incl. non-ASCII and multi-call lines | M | `src/scip.rs` + tests |
| S2 Join and merge into `call_edges` (Section 4.3), deterministic order, cache key | M | `src/arch_model.rs` |
| S3 Config, warnings, summary line, `source` field in `list_callers`/`list_callees` | S | config + MCP |
| S4 Backtest per repo rule: with-and-without diff on ripgrep, servo, deno (Rust), kubernetes (Go); record numbers in `docs/` | M | before/after table |
| S5 Docs: how to build an artifact per language; parity-table wording | S | `docs/` |

Verification before any default changes:

- **No artifact means a byte-identical run** (existing tests plus a gate run with an empty expected diff).
- **Artifact present:** the backtest table (edges added, corrected, unmapped) with every changed result explained. A changed result you cannot explain is a blocker, per the repo's backtest rule.
- Unit tests named `should_X_When_Y`, including the one-line multi-call case from Section 3.

Dependency note: a `prost`-style dependency adds a crate to the release build; a hand decoder avoids it. Owner decides in S1.

## 9. Open questions for the owner

1. Pursue S0 now (alongside Epic 6's spike) or after Epic 6's go/no-go?
2. Is a decoder dependency acceptable, or hand-written only?
3. Should Rust call-graph rows be allowed to ship opt-in "requires a SCIP artifact" if the heuristic spike is no-go (Section 5)?

## 10. User journeys this would help

These are open: none can be completed today (status checked against the code and docs cited). Proposed for a GitHub issue; see the draft below.

| # | Journey | Today | With the overlay |
|---|---|---|---|
| J1 | A Rust author asks "who calls this function?" via `list_callers` | Not available for Rust (`docs/rust-parity.md:445`). VERIFIED | Answered from the SCIP index, with unresolved calls counted. |
| J2 | An agent plans a signature change and asks for the blast radius | No impact view; for Go/TS/JS the call graph is name-based and may say `unresolved`. INFERRED | Callers across the repo with trustworthy edges, from a diff. |
| J3 | A reviewer sees a `push-down-method` or hierarchy finding and wants to know it is not caused by callers in unmodeled files | Known false-positive source (`docs/push-down-method-false-positives.md:25`). VERIFIED | Compiler-resolved callers shrink the unmodeled set. |
| J4 | Rust checks that need call edges (`feature-envy`, `single-call-site-delegation`, `remove-middle-man`, `isp-fat-interface`) | Recorded as `Planned` unless Epic 6 goes (plan Story 6.3b, 6.5). VERIFIED | Can be re-evaluated against real edges. |
| J5 | A team indexes in CI once and every developer's agent gets accurate edges without local setup | No supported way to hand Kibitzer precomputed analysis. INFERRED | Commit or fetch `index.scip`; Kibitzer reads it. |
| J6 | A maintainer wants to trust or distrust an edge | Edges are either resolved or not; no provenance. VERIFIED (`CallEdge` has no source field) | Each edge says whether SCIP or the heuristic produced it. |
| J7 | A multi-language repo wants the same accuracy across Go, TS and Rust | Accuracy differs per language; Rust has none. VERIFIED | One artifact per language, one merge rule. |

### Draft GitHub issue (not yet posted)

**Title**: SCIP overlay for call and reference edges: open user journeys

**Body**:

Kibitzer's call graph is name-based and Go/TS/JS only. This tracks the user journeys a precomputed SCIP index would unblock, and gates the work on measurement. Design: `project_plans/scip-overlay/design.md`.

Open journeys: J1 callers for Rust; J2 blast radius from a change; J3 fewer unmodeled-caller false positives in hierarchy checks; J4 re-evaluating the call-graph-dependent Rust checks; J5 index once in CI, consume everywhere; J6 edge provenance; J7 consistent accuracy across languages.

Acceptance (all measured, none assumed): no artifact gives byte-identical output; with an artifact, a with/without backtest table on ripgrep, servo, deno and kubernetes with every difference explained; `list_callers`/`list_callees` report `unresolved` and `source`; owner decisions D-S1 (spike timing), D-S2 (decoder dependency), D-S3 (opt-in Rust rows on a no-go) recorded.

Related: #184, ADR-004.
