# Build vs buy: incremental architecture model

Date: 2026-12-22. Labels: VERIFIED (command run or file opened) / INFERRED.

## Bottom line

Extend the in-repo pattern; do not adopt a framework. The gap is that `ModelCache` invalidates the whole model on any one stamp change, and nothing keeps a model resident for the hook. Build a per-file patch on top of the existing `Stamp` fingerprint and `ModelCache`, held in the daemon. Gate it with a differential oracle (incremental vs full rebuild) because the patch logic is the risky, hand-rolled part. Recommended order: (4) extend in-repo, (3) oracle as a hard gate, then optionally (1a) tree-sitter incremental reparse only if the Phase 2 profile shows parsing dominates.

## What the repo already has (VERIFIED)

- `Stamp` (mtime secs/nanos + len), `stamp()` in `src/cache.rs:13-30`; comment says it is `pub(crate)` precisely so `ModelCache` reuses it.
- `ModelCache` in `src/arch_model.rs:1241-1300`: single slot, key `(repo_root, include_private)`, holds `Arc<ArchModel>` plus one stamp per input file; any stamp diff or file-set change triggers a full `build()`. Used by `src/mcp.rs` and `src/lsp.rs` only.
- Daemon (`src/daemon.rs`) already holds a per-file check `Cache` over a Unix socket (`RunChecks` / `Ping` / `Shutdown`), with version-mismatch retirement. No model op.
- Parsing: `cache.parse(language, source)` (`src/checker.rs:464-476`) calls `parser.parse(source, None)`, so no old tree is passed: every parse is from scratch. Trees are not retained.
- Dependencies: `tree-sitter = "0.26"` plus per-language grammars (`Cargo.toml:25-51`). No salsa, no sqlite, no rayon listed in the matched lines.

## 1. Existing OSS

### 1a. tree-sitter incremental reparse (`Tree::edit` + `parse(src, Some(&old))`)
- Pros: already a dependency; reuses unchanged subtrees; documented model is edit the old tree, then reparse against it ([tree-sitter docs](https://tree-sitter.github.io/tree-sitter/using-parsers/3-advanced-parsing.html)). A third-party crate claims 5-10x for small edits ([adze docs](https://docs.rs/crate/adze/0.8.0/source/src/incremental.rs)); vendor claim, INFERRED, not a benchmark.
- Cons: needs the edit's byte/point ranges and the retained old tree per file (memory in the daemon). Node identity is not preserved across a reparse ([emacs bug thread](https://debbugs.gnu.org/db/60/60656.html)), so symbol extraction must rerun on the new tree anyway. It speeds only the parse step; the profile has not shown parsing dominates (requirements.md: where 0.5 s goes is not measured). A hook gets a file path and often full-file content, not an exact edit delta, so mostly reparse-from-scratch of one file is already cheap (INFERRED).
- Verdict: Viable, conditional. Defer until the profile says single-file parse is a measurable share of per-write cost; re-parsing one file from scratch likely suffices.

### 1b. salsa (demand-driven memoized queries)
- Facts: actively maintained, last push 2026-12-21, not archived (VERIFIED: `gh api repos/salsa-rs/salsa`). docs.rs shows 0.28.x releases (search result; versions across sources disagree, so pin from crates.io before use). rust-analyzer ships a fork `ra_ap_salsa` ([docs.rs](https://docs.rs/crate/ra_ap_salsa/latest)).
- Pros: exactly the model of "inputs change, derived queries recompute only what depends on them", including early cutoff when a recomputed value is unchanged. Directly addresses the incoming-edge rabbit hole (file B's resolution depends on a query over the name index, not a hand-maintained reverse index).
- Cons: a rewrite, not an extension. `build_model` (`src/arch_model.rs:480`) and its global passes (`build_call_target_indexes` :725, `build_type_relation_indexes` :825) would have to be recast as queries with tracked structs. API has had many breaking releases (lib.rs lists 15 releases, 9 breaking for `salsa-macro-rules`). Fine-grained query tracking adds memory overhead, a concern given kubernetes already peaks at 3.3 GB. Dependency weight and learning cost versus a repo whose whole-model passes are plain functions. Gains only matter if the daemon is resident, which it must be anyway.
- Verdict: Viable for a later rewrite; Not recommended for this project. Revisit if incremental patching proves unmanageable in the oracle (see 3).

### 1c. rust-analyzer approach / `ra_ap_*` crates
- Facts: rust-analyzer released 2026-12-21 (VERIFIED: `gh api .../releases/latest`). `ra_ap_*` are republished internals (hir, ide, etc.).
- Pros: real Rust name resolution, the thing tree-sitter lacks (requirements: Rust has no heuristic call edges).
- Cons: Rust only; these crates are explicitly not a stable API (INFERRED from the ra_ap naming/version scheme 0.0.x, e.g. `ra_ap_salsa 0.0.269`); loading a workspace requires cargo metadata and build scripts, which violates the constraint that Kibitzer never runs the user's build (requirements.md Constraints); heavy compile and RAM. Ridx evaluation (PR #215) covers the rustc-derived route separately.
- Verdict: Not recommended. Copy the idea (inputs + derived queries + cutoff), not the crates.

### 1d. stack-graphs
- Facts: `github/stack-graphs` is archived, last push 2025-09-09 (VERIFIED: `gh api repos/github/stack-graphs --jq '{archived,pushed_at}'` returned `archived:true`). Crates remain on crates.io (tree-sitter-stack-graphs 0.10.0 on [docs.rs](https://docs.rs/crate/tree-sitter-stack-graphs/latest)). Design goal was incremental per-file name resolution ([paper](https://www.arxiv.org/pdf/2211.01224)).
- Pros: the per-file-graph-then-stitch design is the right shape for incremental resolution.
- Cons: unmaintained; coverage limited to JS/TS/Python/Java (DeepWiki summary, INFERRED); Kibitzer targets Go, Rust, Kotlin, etc.; would add a second graph beside `ArchModel`.
- Verdict: Not recommended.

### 1e. Sourcegraph SCIP
- Facts: active, last push 2026-12-22 (VERIFIED `gh api repos/sourcegraph/scip`). SCIP is already consumed read-only as an overlay (#206, `src/scip_overlay.rs`).
- Pros: precise compiler-grade edges for languages with an indexer.
- Cons: a snapshot format with no incremental mode upstream, and indexers are not run by Kibitzer. A write invalidates the overlay for that file regardless (stale-file rule). The repo already decided against SCIP as the universal cache (requirements.md Out of Scope).
- Verdict: Viable only as the existing opt-in overlay; Not recommended as the incremental store.

### 1f. Glean (Meta)
- Facts: active, last push 2026-12-22 (VERIFIED `gh api repos/facebookincubator/Glean`). Meta's post states the target of indexing cost O(changes), realistic floor O(fanout) ([engineering.fb.com](https://engineering.fb.com/2024/12/19/developer-tools/glean-open-source-code-indexing/)). Mechanism (stacked immutable databases) from a secondary summary only, INFERRED.
- Pros: the O(changes)/O(fanout) framing is a good SLO definition for our update path.
- Cons: server-class system (Haskell, its own DB, schema language, per-language indexers); wildly oversized for a local hook; not embeddable in a Rust CLI.
- Verdict: Not recommended. Borrow the O(fanout) cost model only.

## 2. SaaS

Not applicable. Kibitzer is a local tool with data classified internal, no network, and runs in a per-write hook with a latency budget (requirements.md NFRs). A hosted index (Sourcegraph Cloud, etc.) adds network round-trips to a hot path, ships private source off-machine, and cannot see uncommitted edits, which is the whole point of a write-time check. Verdict: Not recommended.

## 3. LLM-generated bespoke diff/merge vs a tested library

No tested library covers this specific job: patching a custom `ArchModel` (symbols keyed by shared `directory::name` ids, heuristic call edges with `EdgeSource`, SCIP overlay edges). Salsa is the closest, and it needs the rewrite in 1b. So some bespoke patch logic is unavoidable under the recommended path. The question is how to make it safe.

When a hand-rolled per-file patch is reckless:
- Global passes are folded in. Call edge resolution consults whole-repo indexes (same-package preference, global-unique fallback, implicit/explicit import alias; see tests at `src/arch_model.rs:1917-2137`). A patch that updates only the edited file's outgoing edges misses file B's call that now resolves (or becomes ambiguous) because A added or removed a same-named symbol. That is the incoming-edge rabbit hole.
- Shared symbol ids merge same-named symbols and cfg variants; delete/rename/move in the diff can split or merge them wrongly.
- Edge coalescing and counts (`fan_in_out`) are order-dependent in ways a diff does not see (INFERRED; confirm in Phase 3 plan).
- The author is a model reasoning from prose: it will pass its own hand-picked tests. Failures show up only on real corpus shapes (generated files, cfg, ambiguous names).

Safeguard: a differential-test oracle. Define `full(tree)` = existing `build_model_from_files`; `incr(tree)` = patched model. Required properties:
1. Equality after canonicalization: same symbol set, same edges, same `source` per edge (matches the success metric in requirements.md). Sort and compare; report a minimal diff (missing/extra symbol or edge, owning file).
2. Mutation sequences, not single edits: for each corpus repo (ripgrep, servo, deno, kubernetes, stapler-squad), apply N random operations drawn from add symbol, delete symbol, rename, move symbol between files, add/delete file, edit body only, add a same-named symbol in another package, cfg toggle; after each step, assert `incr == full`. Seeded RNG, seed printed on failure; shrink to the shortest failing sequence.
3. Replay real history: walk `git log` on ripgrep and apply each commit's file changes as the incremental stream. Real shapes beat synthetic ones; this is the same discipline as `scripts/fan-in-out-backtest.sh`.
4. Runtime guard in production: on a sampled fraction (and always in debug builds) run the full rebuild in the background and compare; on divergence, fall back to full, log, increment the counter requirements.md already calls for.
5. Property: patch order independence (applying edits A,B vs B,A reaches the same model).

Rule: the patch path is not allowed to ship default-on until the oracle passes on the whole corpus with zero diff (requirements.md: any difference is a blocker). The oracle also bounds the design: if the cheap local patch cannot pass it, widen the recompute to the affected set (edited file plus files whose unresolved or ambiguous call names intersect its changed symbol names), the O(fanout) approach from 1f, rather than patching ad hoc.

Verdict: Hand-rolled patch with oracle: Recommended. Hand-rolled patch without oracle: Not recommended.

## 4. Fork/adapt in-repo pattern

- `cache.rs` stamps: reuse as is for per-file dirty detection. Cheap (one `metadata` call per file), already exact-equality (VERIFIED `src/cache.rs:22-30`). Limitation: mtime+len can miss a same-length edit within one mtime tick; the hook knows which file it just wrote, so treat the hook's file as dirty unconditionally and use stamps only for files changed outside the hook (git checkout, formatter), the stated daemon-lifecycle rabbit hole.
- `ModelCache` (`src/arch_model.rs:1241`): extend. It already compares per-path stamps; today a diff means rebuild. Change `get_or_build` to compute the dirty set (stamp differs, new, or deleted) and pass it to a patch function, falling back to `build()` above a threshold or on any oracle mismatch. Its single-slot, in-memory design needs no eviction policy, which suits a bounded-memory daemon. Note the lock is released around the build; a patch path must handle concurrent hooks (patch against a cloned `Arc` and compare-and-swap, or serialize in the daemon).
- Daemon: add an op (`ArchQuery` or similar) next to `RunChecks`; the per-file check `Cache` there is the model for persistence-free residency plus version retirement.
- Per-file check cache (`Cache`, `Stamps::capture` before the run): copy its "capture stamps before computing" discipline so a slow run on old content cannot store results under newer stamps (`src/cache.rs:33-35`).
- Pros: smallest diff; no new dependency; keeps `build_model_from_files` as the oracle's reference for free.
- Cons: bespoke patch logic is the risk (section 3); retaining per-file contributions (symbols, outgoing edges, unresolved names) in the model is a refactor of `build_model`'s structure.
- Verdict: Recommended.

## Summary table

| Option | Verdict |
|---|---|
| In-repo extension (ModelCache + stamps + daemon) | Recommended |
| Differential oracle gate | Recommended (mandatory) |
| tree-sitter incremental reparse | Viable, only if profile shows parse dominates |
| salsa | Viable later; Not recommended now |
| ra_ap_* / rust-analyzer | Not recommended |
| stack-graphs | Not recommended (archived 2025-09-09) |
| SCIP as incremental store | Not recommended (keep as overlay) |
| Glean | Not recommended (borrow cost model) |
| SaaS | Not applicable |

## Gaps

- No profile yet: tree-sitter reparse and salsa value both depend on it.
- Salsa version/maintenance stated from docs.rs search snippets that disagree; verify on crates.io before any decision to adopt.
- `ra_ap_*` current stability not independently checked (crates.io fetch returned nothing).
- Glean mechanism taken from a secondary summary.
