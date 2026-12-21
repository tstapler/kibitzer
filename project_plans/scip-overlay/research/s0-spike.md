# S0 spike: what `rust-analyzer scip` gives on ripgrep

Measurement only; no Kibitzer code changed. Setup: ripgrep at `3fce3b5` (`ignore-0.4.33`), `rust-analyzer 1.98.1 (48a229c 2026-09-01)`, Linux/Manjaro, warm cargo cache.

```
rust-analyzer scip . --output rg.scip      # exit 0
```

Analysis: [`s0-analyze.py`](s0-analyze.py), run as `uv run --with 'protobuf>=7.36' python s0-analyze.py` next to `rg.scip` and a `scip_pb2.py` generated from upstream `scip.proto` (`protoc --python_out=.`). Sample seed 200.

## The four numbers (acceptance criterion 3)

| # | Measure | Result |
|---|---|---|
| 1 | `rust-analyzer scip` runtime on ripgrep | **12.8 s** wall (rust-analyzer's own log: 12.4 s) |
| 2 | Artifact size | **8,317,507 bytes** (8.3 MB), 104 documents |
| 3 | Enclosing-range coverage | **99.2 %** (10,566 / 10,654) of in-repo call references fall inside a definition's `enclosing_range`, so a caller can be attributed. Every one of the 3,674 function definitions carries an `enclosing_range` (100 %). |
| 4 | Disagreement, SCIP vs. heuristic, 50-call sample | **27 / 50 = 54 %** differ: **4** resolve to a different target (8 %), **23** the heuristic leaves unresolved (46 %). 23 agree. |

Strata of the 50 (stratified by SCIP symbol shape, seeded random within each): 17 free fn, 17 inherent/impl method, 16 trait method.

| Stratum | agree | heuristic unresolved | heuristic wrong target |
|---|---|---|---|
| free fn (17) | 15 | 2 | 0 |
| inherent/impl method (17) | 6 | 9 | 2 |
| trait method (16) | 2 | 12 | 2 |

Full population (all 10,654 in-repo call references, not just the sample): 5,998 agree (56.3 %), 3,496 unresolved (32.8 %), 1,160 wrong target (10.9 %). Free fns: 80 % agree. Methods: 50 % agree. Trait methods: 2 %.

## Caveats (read before using these numbers)

- **The "heuristic" is an emulation.** Kibitzer extracts no Rust call sites today, so there is nothing to run. `s0-analyze.py` applies the algorithm of `resolve_one_call_edge` / `resolve_in` (`src/arch_model.rs:705`, `:654`) to call sites *taken from SCIP*: bare name against free fns, `.`/`::`-qualified against methods then free fns, same-crate preferred, unambiguous global match, else unresolved. A real Epic 6 extractor would have to find call sites itself, so its recall can only be lower than this. The numbers therefore flatter the heuristic.
- **"Agree" counts only calls to in-repo functions** (10,654). The other 10,035 call-like references target external crates and `std`. For those, 2,459 (24.5 %) would be resolved by the name heuristic to an unrelated in-repo function of the same name, because the heuristic has no notion of "external". SCIP leaves them unmapped. That is a false-positive source the 50-call sample does not show (it is drawn from in-repo targets only).
- **Crate = package** is approximated as `crates/<name>`; the root crate is `.`.
- **Sample size**: 50 is small; the full-population figures above are the better estimate. The sample figure (54 %) and the population figure (43.7 % differ) are in the same range.
- Only ripgrep was measured (one repo, one rust-analyzer version). servo and deno are not measured.
- Joining by position was not exercised here: this spike read occurrences straight from SCIP. Column handling (non-ASCII, several calls per line) is S1/S2 work and is covered by the design's Section 3 fixture.

## Examples of the 4 wrong-target cases

| Call site | SCIP target | Name heuristic picked |
|---|---|---|
| `crates/printer/src/standard.rs:2937` `.search_reader(` | `Searcher::search_reader` | free fn `search::search_reader` (test helper) |
| `crates/ignore/src/incremental.rs:1199` `.path(` | `TempDir::path` | free fn `standard::tests::path` |
| `crates/matcher/src/lib.rs:1232` `.captures(` | `Matcher::captures` (trait) | free fn `test_matcher::captures` |
| `crates/matcher/src/lib.rs:1129` `.shortest_match(` | `Matcher::shortest_match` (trait) | free fn `test_matcher::shortest_match` |

Cause: a `recv.method()` falls through from `methods_by_name` (ambiguous or absent) to `functions_by_name`, where a same-named free function in another module wins. Type information is what separates them.

## Go / no-go reading (inputs to D-S1 to D-S3, owner decides)

- **Cost is low.** 12.8 s and 8.3 MB on ripgrep. servo is far larger; unmeasured.
- **Enclosing ranges are sufficient** (99.2 %). The design's position-containment join works without a `SymbolNode` end line. The 88 misses are not yet characterised (likely module-level `const`/`static` initialisers).
- **The overlay has something to fix.** Even with oracle call sites, a name-only resolver agrees with the compiler on 56 % of in-repo calls overall and 2 % of trait-method calls, and mis-resolves 11 %. That is well under ADR-004's 70 % bar, so on this evidence the heuristic route is a no-go for methods, and SCIP is the plausible Rust call-graph route (which is exactly what D-S3 asks about). Free fns alone (80 %) clear the bar.
- Treat this as one data point from one repo with an emulated baseline; Epic 6's own 50-call spike (ADR-004) should reuse the same sample.
