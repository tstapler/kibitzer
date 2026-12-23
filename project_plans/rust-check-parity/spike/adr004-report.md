# Story 6.1 report: Rust call-graph spike (ADR-004)

**Verdict: GO.** A resolver that uses the type named at the call site gets **47/50 (94%)** right,
above ADR-004's 70% bar. The owner may veto (ADR-004).

**`list_callers` / `list_callees` ship.** They already do for Rust, opt-in, from a SCIP artifact
(PR #206), and that does not change here.

## Method

- Corpus: ripgrep `3e85c6c`; ground truth: `rust-analyzer scip` (rust-analyzer 1.100.1, 2026-11-25).
- Call forms: free fn (bare or `module::f`), `Type::method`, `self.method`. Other receivers are out of
  scope. Sample: 17 / 17 / 16, seed 200.
- Script: [`adr004_sample.py`](adr004_sample.py) (`--dump` prints the 50 rows with source line and target).
- I read the 50 dumped rows (source line against SCIP target) and found no wrong target. That is one
  reader, the same one who wrote the script, and only the first line of each call was shown.

## Result

| Resolver | 50-call sample | All 4,442 in-repo calls | All 5,537 call sites |
|---|---|---|---|
| Today's `arch_model` algorithm (bare name) | 28/50 (56%) | 61% | 65% |
| Type-aware (`Self`, `Type::`, enclosing impl) | **47/50 (94%)**, 0 wrong | 85% (3 wrong) | 87% (60 wrong) |

Type-aware, in-repo calls by form: free fn 80%, `Type::method` 87%, `self.method` 100%.
On "every call site" (std and external callees included, correct only if left unresolved) the
type-aware 50-call sample is 42/50 (84%).

Today's algorithm fails the bar (`Type::method` 15%), so GO holds only for an extractor that resolves
by type. Unmatched and ambiguous names are left unresolved, never guessed.

## Limits

- **Emulated extractor.** Call sites came from SCIP. A tree-sitter extractor does not parse macro
  arguments, and 5 of the 50 sampled calls sit inside `assert_eq!`, `eqnice!`, `matched!` or
  `literal!`. Counting all 5 as misses still gives 42/50 (84%).
- One repository. servo and deno were not measured.
- Differs from the [SCIP S0 spike](../../scip-overlay/research/s0-spike.md), which sampled by symbol
  kind and only emulated the bare-name algorithm.
- Field-access feasibility (also asked of this spike) was settled by building it: see
  [`docs/god-class-false-positives.md`](../../../docs/god-class-false-positives.md).

## Recommendation

Stories 6.2-6.4 are unlocked but not built here. Their value is now call edges with no SCIP artifact;
decide that separately from this criterion.
