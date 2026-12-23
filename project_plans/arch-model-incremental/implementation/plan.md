# Implementation Plan: arch-model-incremental

**Feature**: A per-file incremental `ArchModel`, resident in the daemon, so architecture checks can run on every write; the first consumer is a hook-path check chosen by an early measured go/no-go (feature-envy for Go only if it clears the bar).
**Date**: 2026-12-22 (revised after architecture and adversarial review)
**Status**: Ready for Epics 1-2 and Story 5.1.1a. Epics 3-4 are blocked by the Story 5.0.1 gate and owner decision D-1(a) (see Step 0.5 and Unresolved Questions); Phase 4 pre-mortem P1 items #1-#4 are adopted in this revision; triad repair iteration 1 adds the P2 mitigations (#5-#8), a security NFR (Story 4.7.1), the incidence falsifier (Story 1.5.1) and UX/product specification gaps
**ADRs**: [ADR-001](../decisions/ADR-001-resident-model-in-daemon-supersedes-no-daemon-rpc.md) (resident model in daemon, protocol version, bounded warm-up; supersedes the "no daemon RPC" half of architecture-export ADR-002), [ADR-002](../decisions/ADR-002-filefacts-seam-and-full-rebuild-oracle.md) (`FileFacts` seam, unparseable and pruning semantics, canonical order, oracle), [ADR-003](../decisions/ADR-003-invalidation-fence-and-hook-deadline.md) (invalidation fence plus measured worktree sweep; SLO vs abort deadline), [ADR-004](../decisions/ADR-004-first-hook-check-chosen-by-early-go-no-go.md) (first hook check chosen by an early go/no-go)

Inputs: [requirements.md](../requirements.md); research under `../research/` (`architecture.md`, `pitfalls.md`, `features.md`, `stack.md`, `build-vs-buy.md`; no `ux.md`, this is infrastructure); [architecture-review.md](architecture-review.md) and [adversarial-review.md](adversarial-review.md), whose blockers and scope-changing concerns this revision resolves. Labels follow the research: VERIFIED = measured or opened; INFERRED = reasoning.

Context only: the failing Stop hooks were fixed outside this repo (dotfiles `hooks.json` and `~/.claude/settings.json`); nothing in this plan touches them.

---

## Step 0.5 - Approaches considered

| Approach | Key strength | Key weakness |
|---|---|---|
| A. Per-file facts + shared assemble, patch in a resident daemon model, full build as oracle (chosen) | Matches the measured profile (parse dominates, resolution is 0.26 percent of servo), zero new crates, reuses the daemon's lifecycle | Hand-written patch logic; the incoming-edge hazard is real and needs the oracle |
| B. Just make the full build faster (single parse, rayon) and rebuild per hook | Simplest, no equivalence risk | Servo is about 90 s and kubernetes 52 s; even a 3x win cannot meet a per-write budget on large repos. The single-parse win is taken inside A's seam |
| C. Salsa-style query graph, or a persisted SQLite model loaded per hook | Automatic dependency tracking (salsa); no resident memory (SQLite) | Salsa is a rewrite with heavy dependency and per-query memory (kubernetes already 3.3 GB); SQLite pays load cost per hook and still needs invalidation |

Chosen: A. Gating rule (resolves the tension between "infrastructure is independently valuable" and "the only consumer may not exist", ADR-004 decision 1): **Epics 1-2 are ungated.** The profile, the oracle, the single-parse `FileFacts` seam and the `PathOrder` canonicalisation are valuable for the full export on their own (one parse per file, a reproducible profile, deterministic output); Story 5.1.1a (owned `EdgeIndex`) is also infrastructure and does not depend on Story 5.0.1. **Epics 3-4 are gated:** no Epic 3 or Epic 4 task starts until Story 5.0.1 has reported and owner decision D-1(a) is recorded, because the resident model's value claim (checks on every write) is unmet if no hook check clears the bar. Of Epic 2, only Stories 2.3.1 and 2.3.2 (per-file import splitting, used only by the incremental path) serve nothing but Epics 3-4; they run ungated as an accepted risk (about 0.33M CU table value, per Stories 2.3.1/2.3.2) and the owner may hold them at the same gate. If no check clears, the pivot is pre-registered in Story 5.0.1: the resident model stays behind `architecture.incremental=false` (default OFF) and the deliverable is relabelled "faster full export plus an incremental model for later MCP/LSP/export use", a different value claim that needs the owner's D-1(a) answer before Epic 3.

**D-1(a) interim ordering (no idle waiting).** While the owner decision is pending, only Epics 1-2 (including 2.3.1/2.3.2 as the accepted risk above) and Story 5.1.1a proceed; that work is enough to keep agent waves busy until the gate result and the owner answer arrive. If those stories finish first, the plan stops at the gate checkpoint and reports; no Epic 3 or Epic 4 task, and no work on Stories 5.2.1-5.4.1, starts early to fill the time. Story 1.5.1 (the incidence falsifier) and Story 5.0.1 run in this window so the owner decides with both numbers.

---

## Domain Glossary
*(Exact names below are used in code, tests and comments.)*

| Term | Definition | Notes |
|---|---|---|
| `ArchModel` | The assembled whole-repo model: packages, symbols, import/call/field/type edges (`src/arch_model.rs:303`) | Existing; **no fields added** so `PartialEq`, serde and test literals compile unchanged |
| `FileFacts` | Everything extracted from one file that does not depend on other files, in two parts. Import-graph part (raw imports, package clause): present for every readable file of a supported language, INCLUDING broken, generated and over-cap files, because `import_graph::build` is not gated by those skips. Model part (symbols with `exported` bit, raw call/field/type sites, struct fields, function value names, Go alias input): present only for a file the full build does not skip. Plus parse status | New struct (`src/file_facts.rs`); the unit of incremental update. A broken file's facts hold the import-graph part and nothing else (ADR-002 decision 4) |
| `PackageKey` | Import-graph node key of a file's package (Go import path, JS/TS directory, Rust module path) | Newtype over `String`; a function of `(file path, package clause, module map)` owned by `ModelState` |
| `SymbolId` | `"{PackageKey}::{parent.}name"`, shared by same-named symbols in one package | Newtype; never parsed back into name parts |
| `CalleeName` | Last path segment of a raw call site's callee text; key of the sidecar index | Newtype |
| `RawCallSite` | An unresolved call site (caller file, line, callee text) | Existing (`arch_model.rs:415`) |
| `NameSidecar` | Index `CalleeName -> [RawCallSite]` plus `SymbolId -> set of defining files` (reference counted) | New; makes incoming-edge re-resolution exact and cheap |
| `FileEdges` | One file's call, field, type and import edges plus raw sites, stored in a per-file bucket | New; removing a file's edges is O(that file's edges), not an O(E) `retain` |
| `assemble` | Shared, order-independent step turning all `FileFacts` into an `ArchModel` for one `include_private` value (`src/arch_assemble.rs`) | `build_model` becomes `assemble(extract_all(files), include_private)` |
| `ModelState` | Per-slot pure state: `FileFacts` and `FileEdges` per file, sorted file set, `NameSidecar`, `broken` flags, owned `EdgeIndex`, stamps, cached overlay | New (`src/arch_state.rs`, no I/O, no clock, no threads); owned, never exposed as an `Arc<ArchModel>`; no generation counter (ADR-001 decision 3) |
| `ModelView` | `ModelView<'a>`: borrowed view of a `ModelState` (symbol lookup by id, type-to-methods, `EdgeIndex`, `broken` flags, packages) that scoped checks run against under the per-repo lock | New; `ModelState::view(&self)`, no cloning. Batch `ArchModelChecker::check` still takes `&ArchModel` (`architecture_checks.rs:712-716`) |
| `FileChange` | Sum type: `Upserted(source)` / `Deleted` | A source that does not parse is handled inside `Upserted`: contributions removed, `broken` set |
| `ApplyOutcome` | Sum type: `Applied{files_reparsed, names_dirty, broken, elapsed}` / `RebuildRequired(reason)` | `RebuildRequired` carries a `RebuildReason` |
| `RebuildReason` | Enum: `ManifestChanged` / `PackageClauseChanged` / `UnsupportedLanguageImports` / `BulkChange` / `OracleDivergence` / `PanicInUpdate` / `BuildError` | `BuildError` = a non-cap parse `Err`, which aborts the full build; the model is left unchanged and the same error is surfaced. Logged and counted |
| `DirtyNames` | Set of `CalleeName`s whose pruned symbol set changed in an update, including exported-status flips | Drives partial re-resolution |
| `Oracle` | The differential test/guard asserting `incremental == full` for both `include_private` values | Test harness and sampled production guard |
| `CanonicalModel` | Order-independent comparison form of an `ArchModel`: sorted symbols and edges keyed by `(from, to, file, line, source)`, package membership, counters, `files_with_parse_errors` (sorted set), `pruned_symbol_ids` (sorted multiset), `import_edges`, `file_packages`, `used_as_value` | Edge `Vec` order is not contract |
| `MutationOp` | Enum of oracle edit steps (see Story 2.1.1) | Seeded generator, seed printed on failure |
| `ResidentModel` | Slot in `ArchRegistry` for one `(RepoRoot, include_private)`: `ModelState`, per-repo lock, size, last-used | New (`src/arch_resident.rs`). The hook path warms one slot only, the one whose `include_private` equals the selected check's `needs_private_symbols()` (ADR-001 decision 3a) |
| `ArchRegistry` | Registry of slots with LRU, byte budget, idle sweep, warm-up scheduling, fence, sweep, stats | New (`src/arch_resident.rs`); socket-free API; `daemon.rs` only dispatches |
| `ArchQuery` | New daemon request: apply the hook file's change and answer architecture lookups | Next to `RunChecks` |
| `ArchAnswer` | Sum type: `Answer(findings)` / `NoAnswerYet` / `Skipped(SkipReason)` | A cold or over-deadline query is never a foreground rebuild |
| `SkipReason` | Enum: `WarmupBusy` / `TooLarge{files,est_mb}` / `DeadlineExceeded` / `OverBudget` / `Disabled` / `DaemonTooOld` / `UnsupportedLanguage` / `BuildFailed` / `StaleBeyondBound` | Logged and shown in `kibitzer status`. A slot that is still warming answers `NoAnswerYet`, not a skip (no `Warming` variant). `UnsupportedLanguage` and `StaleBeyondBound` each have an AC (Stories 4.2.1 and 4.3.1) |
| `StalenessBound` | `architecture.staleness_bound_ms` (T): the maximum age of the last completed full worktree sweep for which a finding may name a file other than the edited one | Set from Story 1.4.1 data; older than T answers `Skipped(StaleBeyondBound)` for cross-file claims (Story 4.3.1) |
| `GitFence` | The `(HEAD content, index mtime, HEAD commit)` triple of the per-worktree git dir (resolved once per slot) | Change forces revalidation; does not see formatter, `sed -i` or codegen edits (hence the sweep) |
| `WorktreeSweep` | Bounded sweep: stat of the resident file set plus `git ls-files --others --exclude-standard` (new out-of-band files); cadence and bulk threshold set from Story 1.4.1 data. Independent of cadence, each query stat-checks the edited file, its referencing files and the files defining the symbols it calls | ADR-003 decision 3 |
| `StampConfidence` | Enum: `Confirmed` / `Unconfirmed` (racy tick, content hash on next use) | Wraps `Stamp` (`src/cache.rs:13-30`), which needs `pub(crate)` field access |
| `EdgeIndex` | Per-symbol edge view promoted from `src/feature_envy.rs:126` (where `EdgeIndex<'a>` borrows `&'a ArchModel`) to `src/edge_index.rs` as an OWNED, incrementally updatable index over `SymbolId`s (resolved callees, incoming edges, own field accesses, type-to-methods map). The batch path builds the same type from an `ArchModel` | Replaces the earlier duplicate `AdjacencyIndex`; owned by `ModelState` |
| `SessionDedupKey` | `(SymbolId, target file)` pair, remembered per session | One finding per pair |
| `ArchBuildTimings` | Phase timings of one build (walk, import graph, read, parse, extract, resolve, overlay, serialize) | Emitted when `KIBITZER_ARCH_TIMING=1` |
| `ResidentStats` | Counters in `kibitzer status`: update time percentiles, files re-parsed, hit/fallback counts, resident bytes, oracle divergences | Observability surface |
| `SLO` / `HookDeadline` | SLO: measured END TO END on the hook process (spawn, connect, handshake, daemon update plus lookup, print): working p95 <= 300 ms; its daemon-side component (warm update plus lookup) p95 <= 200 ms. `architecture.hook_deadline_ms`: abort bound, default 500 ms | Pass/fail metrics vs abort, never confused (ADR-001 decision 6); both SLO numbers are INFERRED working values fixed in Story 1.3.1 |
| `PathOrder` | The single comparator for every ordering in the full build and `assemble`: bytewise order of the repo-relative path string (`str::cmp` on `/`-separated UTF-8), NOT `PathBuf::cmp` | Git order is bytewise (`foo.go` before `foo/x.go`); `PathBuf` order is component-wise (`foo/x.go` before `foo.go`) |

Glossary terms: 33 (counted with `grep -c '^| `'` over the table rows).

---

## Pattern Decisions

| Component | Pattern Chosen | Source | Alternative Rejected | Reason |
|---|---|---|---|---|
| `build_model` vs incremental | Seam: `FileFacts` + shared `assemble` (anti-corruption layer around legacy build) | Fowler (Gateway/seam), Feathers | Rewrite as salsa queries | Disproportionate; global passes are 0.26 percent of servo (ADR-002) |
| Resident model state | Repository of `ResidentModel` slots with Unit-of-Work style per-repo lock (bounded wait; file read under the lock, so no generation counter) | PoEAA (Repository, Unit of Work) | Single global `Mutex<Option<Model>>` | Multi-repo thrash; stale writers |
| Where it lives | Three new modules: `src/arch_state.rs` (pure `ModelState`, `apply_file_change`, `ModelView`), `src/arch_resident.rs` (registry, lock, fence, sweep, budget, status), `src/arch_assemble.rs` (full and per-file resolution); `assemble` in `arch_assemble.rs`; facts in `src/file_facts.rs`; `daemon.rs` is a dispatch arm | Single responsibility | Growing `daemon.rs` (1404 lines) and `arch_model.rs` (3423 lines), or one god module for state plus I/O | New responsibility, state testable without I/O or sockets |
| Slot eviction | Bounded LRU by byte budget plus idle timeout, plus pre-build size estimate | classic cache | Unbounded map | Daemon never exits on idle today (`research/pitfalls.md` risk 5) |
| Update path | Command: `FileChange` applied by `apply_file_change` | GoF Command | Ad hoc mutation | One entry point to test against the oracle |
| Edge storage | Per-file buckets; model owned under the per-repo lock | persistent-by-file structure | Flat `Vec` with `retain`; `Arc::make_mut` clone per update | O(file) update at servo scale (architecture review) |
| `ArchAnswer`, `FileChange`, `ApplyOutcome`, `RebuildReason`, `SkipReason`, `StampConfidence` | Sum types, exhaustive match | type-driven-design | `Option`/bool/strings | Make "cold, over deadline, unparseable" unrepresentable as a normal answer |
| `PackageKey`, `SymbolId`, `CalleeName` | Newtypes | type-driven-design | raw `String` | Prevent mixing names, ids and keys (the shared-id hazard) |
| Equivalence | Differential oracle with `CanonicalModel`, both `include_private` values | Test oracle pattern (`research/build-vs-buy.md` section 3) | Hand-picked unit tests | Author passes own tests; failures only show on corpus shapes |
| Invalidation | Fence + measured worktree sweep + lazy validation (polling, not push) | ADR-003 | `notify` watcher | New dependency, event storms |
| Check registration | Strategy (`ArchModelChecker` registry) | GoF Strategy, existing | New check framework | Already the repo's pattern |
| Overlay under update | Cached decorator, staleness recomputed per file from `mtime > built_at` | GoF Decorator | Event-driven dirty bit; re-load per build | 340 ms per build on ripgrep (VERIFIED); a dirty bit diverges after edit-then-revert |
| Fallback | Fail-closed to background rebuild or `Skipped` | resilience | Guess on ambiguity | Wrong advice is worse than late advice |

---

## Tech Debt Disposition

| Area | Existing Issue | Disposition | Justification |
|---|---|---|---|
| `src/arch_model.rs` `build_model` (`:480-627`) | One sequential function mixing per-file extraction and global resolution; order-dependent in six places (`or_insert` first-writer `:559-563`; `struct_field_types` last-writer `:603-606`; `by_package.insert` `:841`; promoted-field parent order `:1030-1075`; `pruned_symbol_ids` `:582`; `PackageNode`/edge `Vec` order) | Isolate via seam | Per-file loop is nearly pure and global passes are small; extract `FileFacts` + `assemble`, put every pass under one comparator (`PathOrder`, bytewise repo-relative path), keep the full build as the oracle (Stories 2.2.1-2.2.3) |
| `src/import_graph.rs` | Per-language two-pass builders re-parse every file `build_model` also parses; not gated by parse errors, generated banner or the Rust cap (`:204-262`, `:462-463`), which is current behaviour and is kept | Isolate via seam | Facts carry raw imports and the package clause (single parse) as a separate import-graph part so broken, generated and over-cap files keep their imports exactly as today; Stories 2.3.1/2.3.2 split extraction from resolution for Rust/Go/JS-TS, other languages fall back to background rebuild |
| `ModelCache` (`arch_model.rs:1241`) | Single slot, O(files) stamp compare, walk per call, last-writer-wins race | Leave as is | MCP/LSP adoption is deferred to a follow-up issue (out of scope; no change to those paths) |
| `src/feature_envy.rs` `EdgeIndex` (`:126`) and `type_has_methods` (`:75`) | Per-method edge view exists, but is rebuilt per run; `type_has_methods` scans every package per method | Extend | Promote to `src/edge_index.rs` as an OWNED index over `SymbolId`s (the existing type borrows `&'a ArchModel`) with incoming edges and a type-to-methods map, maintained per file by `ModelState`; the batch path builds the same type from an `ArchModel`; batch feature-envy findings must stay identical. Infrastructure, not check-specific: promoted even if the selected check is the fallback. (The earlier `architecture_checks.rs:997` citation was LCOM's `methods_with_own_signal`, not on this path, and `unreferenced-private-symbol` is not switched.) |
| `src/daemon.rs` (1404 lines) | Protocol, lifecycle, spawn debounce and cache dispatch already; no idle timeout | Leave plus thin arm | New resident code goes to `src/arch_resident.rs`; the daemon gains one registry field and one dispatch arm and the handshake protocol field |
| `src/arch_model.rs` (3423 lines), `src/architecture_checks.rs` (2727 lines) | Large files | Do not grow | `assemble` goes to `arch_assemble.rs`; a size check on both files is recorded at the end of Epic 2 |

---

## Migration Plan
Not applicable: no schema or persisted data changes. The only persisted file is a tiny "incremental disabled after divergence" marker (ADR-002 decision 7). The handshake gains a `protocol` field (absent = 0), so an old same-version daemon is retired (ADR-001 decision 1). `ArchitectureConfig` (`src/config.rs`) gains optional keys with defaults (additive, `#[serde(default)]`).

## Observability Plan
- **Logs** (per `ArchQuery`, structured, via the existing hook log `src/hook_log.rs`): `repo, file, outcome(Applied|NoAnswerYet|Skipped(reason)|Fallback(reason)), update_ms, lock_wait_ms, files_reparsed, names_dirty, resident_bytes`. Error paths log error + repo + file. An equivalence failure logs the minimal diff (owning file, missing/extra symbol or edge) and, in debug/test, the seed. `rust_syntax::record_skip` output on the resident path is routed through `hook_log`, not daemon stderr.
- **Metrics** (in `kibitzer status`, `src/status.rs`): `arch_query_latency_ms` p50/p95/p99; `arch_update_ms`; `arch_files_reparsed`; `arch_hits`, `arch_fallbacks{reason}`, `arch_no_answer_yet`, `arch_skipped{reason}`; `arch_resident_bytes` per slot and total vs budget; `arch_oracle_divergences`; `arch_warmup_ms`; `arch_time_to_first_answer_ms`; `arch_hook_e2e_ms` (end to end on the hook process, the SLO metric); `arch_sweep_ms`; `arch_last_sweep_age_ms` (vs the staleness bound). One entry per operation above 100 ms (warm-up, fallback rebuild, fence revalidation, sweep).
- **Alerts**: no pager (local tool). `kibitzer status` flags: any divergence ever recorded for a repo (incremental disabled for it, persisted), slot evicted by budget twice in a session (thrash), p95 above the SLO.

## Risk Control
- **Feature flags**: `architecture.incremental` (bool; shipped default `false` in intermediate commits, flips to `true` only after Story 3.4.1's gate passes), `architecture.resident_budget_mb`, `architecture.resident_idle_minutes`, `architecture.hook_deadline_ms`, `architecture.oracle_sample_every`, `architecture.oracle_shadow_updates` (early-life 1-in-1 shadow oracle window), `architecture.warmup_concurrency`, `architecture.sweep_min_interval_ms` and `architecture.sweep_bulk_fraction` (both set from Story 1.4.1 data, added in Task 4.3.1b), `architecture.staleness_bound_ms` (Task 4.3.1b), `architecture.max_findings_per_session` (Task 5.3.1b, default 5, INFERRED). Keys are tiered in `docs/arch-model-incremental.md` (Task 6.1.1c): **opt-out** (`incremental`), **memory tuning** (`resident_budget_mb`, `resident_idle_minutes`, `warmup_concurrency`), **expert** (`hook_deadline_ms`, `sweep_min_interval_ms`, `sweep_bulk_fraction`, `staleness_bound_ms`, `oracle_sample_every`, `oracle_shadow_updates`, `max_findings_per_session`); only the first two tiers are shown in the docs summary. Unknown or typo'd `architecture.*` keys must warn (issue #208, Task 4.5.1c). The hook check's opt-out is the standard `disabled` entry (`docs/suppressing-checks.md`). Everything works with no `.kibitzer/inspect.json`; keys only tune or opt out.
- **Flag coverage**: `architecture.incremental` gates every behaviour change that is new: `ArchQuery` handling, resident model, warm-up, sweep, hook-path check. Changes that are NOT behind the flag are limited to (a) env-gated timings (no output change), (b) the `FileFacts` refactor of the full build (byte-identical, Story 2.2.2 gate), (c) the `PathOrder` canonicalisation of every order-dependent pass in the full build (Story 2.2.3, the single deliberate output change; each differing output is listed in `docs/arch-model-incremental.md`; deterministic by design), (d) the protocol field (additive), (e) the `EdgeIndex` promotion (batch feature-envy findings identical). MCP/LSP and other existing checks are untouched.
- **Rollback**: set `architecture.incremental: false` (slots dropped, `ArchQuery` returns `Skipped(Disabled)`, the full-build path is unchanged); or revert the PR and the previous release. A per-repo divergence disable persists across daemon restart in the marker file and clears on a kibitzer version change or `kibitzer status --reset`.
- **Staged rollout**: default flips on only after the oracle passes with zero diffs on the whole corpus and the pass-coverage report (Story 3.4.1d) shows every order-dependent pass of `build_model` exercised by at least one `MutationOp`; whether the hook check ships on by default follows the noise bar (ADR-004), and shipping it opt-in is an owner decision (D-1). **Pre-registered pivot (Story 5.0.1):** if no check clears the bar, `architecture.incremental` stays `false` by default, the resident model is kept behind the flag and the deliverable is relabelled (see Step 0.5); the default-on flip then needs a fresh owner decision, not just the oracle gate.

---

## Unresolved Questions
- [ ] Latency numbers: SLO working values (end to end on the hook process p95 300 ms; daemon-side update plus lookup p95 200 ms; both INFERRED), the time-to-first-answer gate, the `NoAnswerYet` fraction gate, and abort deadline 500 ms (working). Re-fix all from the Epic 1 profile; no hook timeout is configured in `src/install.rs` and Claude Code's default is 600 s — blocks Task 4.2.1a — owner: implementer, with owner sign-off on the numbers.
- [ ] Worktree-sweep cadence (`sweep_min_interval_ms`), bulk-change fraction (`sweep_bulk_fraction`) and staleness bound T (`staleness_bound_ms`): set from the Story 1.4.1 measurements (stat-all-files on ripgrep, servo, kubernetes; `git status --porcelain=v2`). The earlier 5 percent figure was INFERRED and is withdrawn — blocks Tasks 4.3.1b and 4.3.1c — owner: implementer.
- [ ] Which check is first and does it clear the bar? Story 5.0.1 decides (bar: one-sided 95 percent upper bound on FP <= 30 percent on a held-out sample of n >= 32, i.e. at most 4 FP at n = 32; at most 1 finding per 50 edits on transcript replay). Feature-envy measured 87.5 percent FP (28/32) and at least 93.75 percent (30/32) held-out in `project_plans/feature-envy-detection/decisions/validation.md` — **blocks the start of every Epic 3 and Epic 4 task** and Stories 5.2.1-5.4.1; does NOT block Epics 1-2 or Story 5.1.1a (infrastructure) — owner: implementer; owner reviews the bar.
- [ ] **D-1 (owner decision, three parts)**: (a) **before Epic 3 starts (recorded with the Story 5.0.1 result, Task 5.0.1e):** if no check clears the early bar, or only `unreferenced-private-symbol` (dead-code detection, not placement) does, the placement goal is unmet; does the owner (i) continue Epics 3-4 under the relabelled deliverable with `architecture.incremental` default OFF, (ii) continue and ship the non-placement check, or (iii) stop after Epic 2 (Epics 3-4 and 5.2.1-5.4.1 deferred)? Never substituted silently; (b) if the chosen check misses the bar in Story 5.4.1, may it ship opt-in? (c) the default-on flip of the resident model when (a) was (i). CLAUDE.md says new capabilities ship on by default with an opt-out key, never an opt-in key. Default recommendation: (a)(i), (b) opt-in, recorded in `docs/arch-model-incremental.md` — (a) blocks Stories 3.1.1 and 4.1.1 (the first task of each epic); (b)/(c) block Task 6.1.1a — owner: repo owner (wall-clock blocker, see Effort).
- [ ] Which corpus repos are resident by default vs `Skipped(TooLarge)`? Story 4.4.1 measures steady-state bytes and the bytes-per-file coefficient; servo (1.4 GB build peak) may be skipped by the default budget, in which case the servo SLO measurement runs with a raised budget and says so — blocks Task 4.4.1b — owner: implementer.
- [ ] Does the SCIP overlay cache own its sources or become offset-indexed? Task 3.3.1a decides on measured resident cost — blocks Tasks 3.3.1b-c — owner: implementer.
- [ ] Corpus clones present and current (`scripts/clone-backtest-repos.sh`)? Kubernetes runs take minutes and 3.3 GB — blocks every corpus-running task: 1.1.1b, 1.4.1a, 2.1.1d, 2.1.1e, 2.2.2c, 2.2.3b, 3.4.1b, 3.4.1c, 4.4.1c, 5.0.1b, 5.0.1c, 5.1.1a (batch parity), 5.4.1b, 6.2.1a — owner: repo owner/environment.
- [ ] Whether Claude Code runs parallel-tool PostToolUse hooks concurrently (unverified in research; assumed yes) — affects only the Task 4.1.1c test; correctness does not depend on it (per-repo lock) — owner: implementer.
- [ ] Open issues this plan depends on or must cite (checked with `gh issue view <n> -R tstapler/kibitzer`, all OPEN): **#207** "Batch duplicate-index can overwrite concurrent hook writes" (same lost-update class as the resident model's concurrent hooks; referenced in Story 4.1.1c, not blocking, different store); **#208** "Config: typo'd keys fail open, and warnings leak into --json output" (a typo'd `architecture.incremental` would silently leave the resident model ON; Story 6.1.1 depends on #208 landing OR on Task 4.5.1c, which adds strict-key validation scoped to `architecture.*`; the default flip is blocked on one of the two); **#209** "Scope: retain_in_scope uses the anchor file only" (affects multi-location findings that name two files; Story 5.3.1 verifies the finding's second location survives scope filtering) - owner: implementer.
- [ ] Follow-ups, not in this project: MCP/LSP adoption of the resident state; TS/JS feature-envy (needs a model-level field-access extractor); both become issues at ship time.

## Dependency Visualization

```
UNGATED (Epics 1-2, plus 5.1.1a):
Phase 1  [1.1 harness+baseline] --> [1.2 timings] --> [1.3 SLO/deadline from profile (end to end on hook process)]
              |                                  \--> [1.5 incidence falsifier (transcript count)] --> reported with 5.0.1 at D-1(a)
              |                                  \--> [1.4 SPIKE stat sweep + size estimate]
              +--> [5.0 EARLY go/no-go: pick the hook check, incl. offline gate prototype]  ===> [5.0.1e D-1(a) recorded]
Phase 2  [2.1 ORACLE harness (first test)] --> [2.2.1 FileFacts + single parse] --> [2.2.2 assemble] --> [2.2.3 PathOrder for every pass + backtest]
                         |                                                  \--> [2.3 per-file import facts]   (incremental-only; ungated, accepted risk)
         [5.1.1a owned EdgeIndex promotion] (needs nothing from Epics 3-4; batch parity only)

   ############ BLOCKING GATE: Story 5.0.1 reported AND D-1(a) recorded; Epic 2 stories 2.1-2.2 complete ############
GATED (Epics 3-4 and the rest of Epic 5):
Phase 3  [3.1 apply_file_change core] --> [3.2 edge cases] --> [3.3 SCIP overlay]
                                                     v
                         [3.4 ORACLE GATE: corpus + history replay (Rust, Go, TS) + shadow oracle + pass-coverage report]  <== ship gate
Phase 4  [4.1 ArchQuery + protocol + registry] --> [4.2 warm-up/deadline/pre-warm] --> [4.3 fence + sweep + staleness bound + target re-validation]
                         |                                       |
                         +--> [4.4 LRU/budget/size gate] --------+--> [4.5 sampled+shadow oracle + persisted opt-out] --> [4.6 status] --> [4.7 local trust boundary]
Phase 5   [5.1.1b incremental EdgeIndex maintenance] (needs 3.1) --> [5.2 hook-path scoped checks] --> [5.3 chosen check] --> [5.4 backtest + hook-path parity + NoAnswerYet gate]
Phase 6   [6.1 default-on flip, docs, ADR note] <-- 3.4 + 4.5 + 5.4 --> [6.2 final before/after report]
```
Stories 5.2.1-5.4.1 are skipped or deferred if 5.0.1 reports "none cleared" and D-1(a) says so.

Parallel agent waves where files do not collide:
- Before the gate (and during the D-1(a) wait): {1.1, then 2.1.1a-c after 1.1.1a}; Story 1.5.1 (incidence falsifier) in parallel after 1.1; {1.4 and 5.0 in parallel with Epic 2, after 1.1/1.2}; {2.3.1 Rust/Go in parallel with JS/TS}; {5.1.1a in parallel with any Epic 2 story that does not touch `feature_envy.rs`}.
- After the gate: Epic 3 stories touch `arch_state.rs`, `arch_assemble.rs`, `file_facts.rs`; Story 5.1.1b also edits `arch_state.rs`, so it runs serially after 3.1.1 (not in parallel with it) and may run in parallel with Epic 4, which touches `arch_resident.rs`, `daemon.rs`, `config.rs`. Within Epic 4, 4.4, 4.6 and 4.7 (local trust boundary) all edit `arch_resident.rs`, so they run serially, and Task 4.1.1d (circuit breaker) runs inside Story 4.1.1's serial chain; 4.3 and 4.4 both add keys to `config.rs` and run serially as well.

---

## Phase 1: Measure, set numeric gates, pick the check

### Epic 1: Profile harness, timings, SLO and spikes
**Goal**: Reusable before/after harness, permanent phase timings, SLO and deadline fixed from data (SLO measured end to end on the hook process), and the two measurements ADR-003 needs. Ungated.

#### Story 1.1.1: Before/after backtest harness
**As a** maintainer, **I want** a script that builds a baseline worktree and the head, runs `architecture export` on corpus repos and compares output and timing, **so that** every later story can show before/after numbers (CLAUDE.md "Backtest every functional change").
**Acceptance Criteria**:
- `scripts/arch-model-backtest.sh <repo>...` builds baseline (master) and head release binaries in separate target dirs and prints wall time, peak RSS and a canonical-diff verdict per repo.
  - *Given* `ArchModel` build on ripgrep at master and head with no code difference, *When* the script runs, *Then* it prints `output: identical` and two wall times within 15 percent of each other (about 0.5 s).
- The script reports a non-identical verdict with the first differing symbol or edge and exits non-zero.
  - *Given* head with one call edge deliberately removed, *When* the script runs on stapler-squad, *Then* it exits 1 and names the missing edge's `file:line`.
- Baseline numbers for ripgrep, stapler-squad, servo, deno, kubernetes are recorded in `docs/arch-model-incremental.md`.
  - *Given* corpus clones from `scripts/clone-backtest-repos.sh`, *When* Task 1.1.1b runs, *Then* the doc contains wall time and peak RSS for all five repos (ripgrep about 0.5 s and 55 MB per `research/architecture.md`).
**Files**: `scripts/arch-model-backtest.sh` (model: `scripts/fan-in-out-backtest.sh`), `docs/arch-model-incremental.md`

##### Task 1.1.1a: Write the harness script (S)
- Copy the baseline-worktree pattern from `scripts/fan-in-out-backtest.sh`; add `/usr/bin/time -v` RSS capture and a sorted-JSON canonical diff (`jq` sort of symbols and edges).
- Files: `scripts/arch-model-backtest.sh`

##### Task 1.1.1b: Record baselines (S)
- Run on all five corpus repos; write numbers and the environment (24 cores, single-threaded pipeline) into `docs/arch-model-incremental.md`. Wall-clock blocker: corpus clones; servo and kubernetes take minutes.
- Files: `docs/arch-model-incremental.md`

#### Story 1.2.1: Permanent phase timings
**As a** maintainer, **I want** phase timings emitted by the real binary, **so that** the profile in `research/architecture.md` is reproducible and regressions are visible (in scope: requirements Scope, profile bullet).
**Acceptance Criteria**:
- With `KIBITZER_ARCH_TIMING=1`, `architecture export` prints `ArchBuildTimings` lines to stderr for walk, import graph, read, parse, extract, resolve, overlay, serialize; with it unset, nothing extra is printed and stdout is byte-identical.
  - *Given* ripgrep, *When* `KIBITZER_ARCH_TIMING=1 kibitzer architecture export --include-private` runs, *Then* stderr shows `import_graph` near 200 ms and `build_model` near 270 ms (the research's measured values) and stdout equals the unset run.
- A unit test asserts the phases sum to within 5 percent of total on a fixture repo.
  - *Given* a 3-file Go fixture, *When* a build runs with timings on, *Then* the phase sum is at least 95 percent of the measured total.
**Files**: `src/arch_model.rs`, `src/import_graph.rs`, `src/arch_export.rs`

##### Task 1.2.1a: `ArchBuildTimings` in `build_model` and `run_export` (S)
- Add the struct and `Instant` brackets; gated on the env var; no behaviour change.
- Files: `src/arch_model.rs`, `src/arch_export.rs`

##### Task 1.2.1b: Bracket `import_graph::build` (XS)
- Add walk and parse brackets; unit test for the sum.
- Files: `src/import_graph.rs`

#### Story 1.3.1: Fix the SLO, the abort deadline and the numeric gates from the profile
**As a** maintainer, **I want** every success metric to have a pass/fail number, **so that** later stories and Story 6.2.1 can fail on a miss.
**Acceptance Criteria**:
- The SLO is defined and measured end to end on the hook process: `kibitzer hook` spawn, daemon connect and handshake (including the 750 ms probe path in `daemon.rs`), daemon update plus lookup, and print. The daemon-internal time is reported as a component, never as the SLO. A harness mode (`scripts/arch-oracle-replay.sh --hook-path`, Task 2.1.1e) records both numbers per edit.
  - *Given* ripgrep with a warm daemon, *When* 100 edits replay through the real hook binary, *Then* the doc lists p50/p95/p99 end to end and the daemon-side component separately, and the gate applies to the end-to-end figure.
- Time to first answer and the `NoAnswerYet` fraction have numeric gates, fixed here from the measured full-build and warm-up times: time to first answer after the first hook of a session at most 2 x the full-build wall time on the repo (ripgrep about 1 s, stapler-squad about 28 s; INFERRED working values), and `NoAnswerYet` at most 30 percent of queries over a session replay.
  - *Given* the Story 1.1/1.2 numbers, *When* the owner reviews, *Then* both gates appear with the data that fixed them.
- `docs/arch-model-incremental.md` states, with the profile as evidence: SLO (working end-to-end p95 300 ms on ripgrep and servo, with the daemon-side warm update plus lookup component at p95 200 ms); abort deadline (default 500 ms, at least 2.5x the SLO); full-export wall time gate (within +5 percent of the baseline on all five repos); full-export peak RSS gate (**one gate**: within +5 percent of the baseline on all five repos, kubernetes at most 3.47 GB); update-time gate (p95 at most the SLO on ripgrep and servo); oracle gate (zero diffs).
  - *Given* the Story 1.1/1.2 numbers, *When* the owner reviews, *Then* the doc lists each number with its source and the owner's sign-off is recorded in the doc, replacing the working values in the plan.
**Files**: `docs/arch-model-incremental.md`

##### Task 1.3.1a: Record numbers and obtain owner sign-off (S)
- Files: `docs/arch-model-incremental.md`

#### Story 1.4.1: Spike - cost of the worktree sweep and warm-up size estimate
**As a** maintainer, **I want** the stat-sweep cost measured, **so that** ADR-003's mechanism and threshold come from data, not guesses.
**Acceptance Criteria**:
- Stat-all-files wall time (serial and parallel, cold and warm page cache), `git ls-files --others --exclude-standard` wall time (the out-of-band-new-file half of the sweep) and `git status --porcelain=v2 -z` wall time are measured on ripgrep, servo and kubernetes and recorded; the sweep cost is the sum of the first two.
  - *Given* the three clones, *When* the spike runs, *Then* the doc has a table of file count and the timings per repo, and a variant with 1,000 untracked files for the `--others` listing.
- The ADR-003 decision rule is applied: sweep per query if at most 40 ms at p95, else rate-limited at `sweep_min_interval_ms`; the bulk-change fraction and the interval are written down with the data that fixed them; `git ls-files` count time is recorded as the warm-up size estimate cost. The per-query stat set (edited file, files referencing its symbols, files defining the symbols it calls) is costed too (a few dozen stats) and recorded.
  - *Given* the table, *When* the rule is applied, *Then* each repo is assigned `per-query` or `rate-limited(T ms)` and the doc names T.
**Files**: `docs/arch-model-incremental.md`, scratch only

##### Task 1.4.1a: Measure stat sweep, `git ls-files --others`, `git status` and `git ls-files` (S)
- Wall-clock blocker: corpus clones; kubernetes minutes.
- Files: scratch + `docs/arch-model-incremental.md`

##### Task 1.4.1b: Apply the rule, set thresholds (S)
- Files: `docs/arch-model-incremental.md`, ADR-003 note

#### Story 1.5.1: Falsifier for the problem statement (incidence of placement-advice opportunities)
**As a** maintainer, **I want** a count of how often cross-file placement advice would have applied in real sessions, **so that** the problem statement is tested rather than assumed before the gated epics (about 47 percent of the estimate) are spent.
**Acceptance Criteria**:
- A replay in the style of `kibitzer check backtest` over `~/.claude/projects/*/*.jsonl` counts the Edit/Write events of supported-language files after which a symbol written in that edit is referenced mostly from one other file (the batch `ArchModel` at that point decides; no hook-path or incremental code is needed), and reports the count, the total edit count, the ratio and the number of distinct sessions, in `docs/arch-model-incremental.md`.
  - *Given* the transcript corpus, *When* Task 1.5.1a runs, *Then* the doc lists applicable edits, total edits, ratio and sessions, and the method (so it can be rerun); if the transcripts are unavailable the doc says so and the problem statement stays "not evidenced".
- The result is handed to the owner with the Story 5.0.1 result at D-1(a); the plan states no threshold and does not claim incidence.
  - *Given* a count near zero, *When* D-1(a) is recorded, *Then* the owner's answer cites the count.
**Files**: `scripts/arch-incidence-count.sh` (scratch unless kept), `docs/arch-model-incremental.md`

##### Task 1.5.1a: Count placement-advice opportunities over transcript edits (S)
- Wall-clock blocker: transcript availability. Cost class XS-S; rated S.
- Files: `scripts/arch-incidence-count.sh`, `docs/arch-model-incremental.md`

---

## Phase 2: The seam and the oracle

### Epic 2: `FileFacts`, `assemble`, and the equivalence oracle
**Goal**: An exact, order-independent oracle exists first; then `build_model` is refactored to `assemble(facts)` with one parse per file and identical output, then every order-dependent pass is put under one comparator (`PathOrder`) and backtested. Ungated by Story 5.0.1 (valuable for the full export on its own); Stories 2.3.1/2.3.2 serve only Epics 3-4 and run ungated as an accepted risk (Step 0.5).

#### Story 2.1.1: Differential oracle harness (first test written)
**As a** maintainer, **I want** `incremental == full` asserted after every step of seeded mutation sequences, for both `include_private` values, **so that** the patch logic cannot ship wrong silently (`research/pitfalls.md` risk 1).
**Acceptance Criteria**:
- `CanonicalModel::from(&ArchModel)` compares symbols and edges as sorted sets keyed by `(from, to, file, line, source)` plus package membership, counters, `files_with_parse_errors` and `used_as_value`, and reports a minimal diff with owning file.
  - *Given* two models differing by one call edge `a.go:12 -> b.go::Run`, *When* compared, *Then* the diff names exactly that edge and file `a.go`.
- A seeded `MutationOp` generator prints its seed on failure and shrinks to the shortest failing sequence. Ops: `AddFile`, `EditBody`, `DeleteFile`, `RenameFile`, `MoveSymbol`, `AddSameNamedSymbol`, `CfgTwinDifferentFieldTypes`, `CfgTwinTypeVsInterface`, `CfgTwinDifferentEmbeds`, `UntrackedToTracked`, `PackageFileSet01`, `RustCapCross`, `EditGoPackageClause`, `AddNestedGoMod`, `BreakSyntax`, `FlipGenerated`, `FlipExported`, `EditThenRevert`, `TouchFile`, `TwinSymbolInScipCoveredFile`, `OutOfBandWrite` (formatter, `sed -i`, or a new file from codegen or `cp`, none announced to the model; the harness forces a sweep before comparing, because a rate-limited sweep would otherwise make the incremental model legitimately differ).
  - *Given* a deliberately broken apply stub that ignores `DeleteFile`, *When* the oracle runs with seed 7 over the Go fixture, *Then* it fails, prints `seed=7` and a sequence of at most 3 ops ending in `DeleteFile`.
- The sweep runs for `include_private` true and false. `BreakSyntax` is compared field by field per ADR-002 decision 4: the full build drops a broken file's symbols, raw sites, struct fields and Go aliases and records it in `files_with_parse_errors`, but KEEPS its raw imports, package clause, `import_edges`, `file_packages` and graph node (`import_graph` is not error-gated, `import_graph.rs:204-262`, `:462-463`); `CanonicalModel` compares `import_edges` and `file_packages` too.
  - *Given* a Go fixture where `x.go` becomes unparseable, *When* the oracle compares, *Then* both models lack `x.go`'s symbols and both list `x.go` in `files_with_parse_errors` (as a sorted set).
  - *Given* broken `x.go` (package `a`) that imports package `b`, *When* the oracle compares, *Then* both models still contain the import edge `a -> b` and `x.go` in `file_packages`.
  - *Given* package `p` whose only file `p/x.go` becomes broken, *When* compared, *Then* both models have no `PackageNode` for `p` while `p` is still a node of the import graph (and its import edges remain).
  - *Given* package `q` going from 0 to 1 files (first file added) and from 1 to 0 files (last file deleted), *When* compared at each step, *Then* the `PackageNode` appears and disappears exactly as the full build computes, including a package whose symbols are all pruned (the node exists while a non-broken file exists).
  - *Given* a Rust fixture file growing past the syntax cap and shrinking back, *When* compared at each step, *Then* the file's symbols and sites vanish and return, `record_skip` is the only record (not `files_with_parse_errors`), and its import edges stay throughout.
  - *Given* a file that is both generated-banner and syntactically broken, *When* compared, *Then* it counts in `generated_files_skipped` and not in `files_with_parse_errors`, in both models.
  - *Given* a non-cap parse error injected by a stub, *When* the oracle drives `apply_file_change`, *Then* the full build returns `Err` and the incremental path returns `RebuildRequired(BuildError)` with the model unchanged.
- The harness resets `rust_syntax::record_skip` thread-local state between steps.
  - *Given* two builds in one process, *When* the second runs, *Then* its skip log does not include the first's skips.
- The harness runs against the current full build before any incremental code exists (incremental = full rebuild stub) and passes, and the commit adding it precedes every commit under Epic 3.
  - *Given* the stub, *When* `cargo test oracle` runs, *Then* all steps pass.
- Two replays exist: (1) a batch history replay walking `git log` of a corpus repo and applying each commit's file changes; (2) a hook-path replay applying edits one file at a time through the same entry point `ArchQuery` uses (Story 4.1.1), reporting per-edit latency.
  - *Given* ripgrep's last 50 commits, *When* the batch replay runs with the stub, *Then* it reports 50 matching steps.
- The history-replay corpus includes repos with heuristic call sites (stapler-squad Go/TS, a trimmed kubernetes Go subtree, deno TS) and reports the count of commits that add or remove a same-named function; ripgrep alone is not sufficient because it has zero heuristic call sites.
  - *Given* the Go and TS replays, *When* they run, *Then* the report states at least 20 same-named add/remove commits exercised (if the history has fewer, the shortfall is reported and synthetic mutation sequences cover it).
**Files**: `src/arch_model_oracle.rs` (test-only module), `testdata/arch-oracle/` fixtures, `scripts/arch-oracle-replay.sh`

##### Task 2.1.1a: `CanonicalModel` and diff reporter (S)
- Files: `src/arch_model_oracle.rs`

##### Task 2.1.1b: Seeded `MutationOp` generator with shrinking, plus ops 1-10 (`AddFile` through `CfgTwinDifferentEmbeds` in the list above) (M)
- Split from the earlier single M task (21 ops plus shrinking was borderline).
- Files: `src/arch_model_oracle.rs`

##### Task 2.1.1f: `MutationOp`s 11-21 (`UntrackedToTracked` through `OutOfBandWrite`) (S)
- Runs after 2.1.1b (same file); the pass-coverage report (Task 3.4.1d) maps all 21.
- Files: `src/arch_model_oracle.rs`

##### Task 2.1.1c: Fixture repos (S)
- Small multi-file Go and TS fixtures including a shared-id pair, cfg twins (differing field types; type vs interface; differing embeds), a generated file, a broken file that imports another package, a package whose only file is broken, a package whose file set goes 0-to-1 and 1-to-0, a Rust file crossing the syntax cap, a nested-`go.mod` candidate, a Go file with no resolvable `go.mod` (lands in the directory-keyed fallback `PackageNode`, `arch_model.rs:390-405`), an importer `a` of package `b` where the only non-broken file of `b` becomes broken (the `a`->`b` import edge must stay, because a broken file still registers `b`'s graph node) and where the last file of `b` is deleted (the edge must go), a SCIP-covered overlay fixture; a Rust fixture for the no-heuristic-edge case.
- Files: `testdata/arch-oracle/go/`, `testdata/arch-oracle/ts/`, `testdata/arch-oracle/rust/`

##### Task 2.1.1d: Batch history-replay script, Go/TS/Rust corpus (S)
- Files: `scripts/arch-oracle-replay.sh`

##### Task 2.1.1e: Hook-path replay driver with latency report (S)
- Files: `scripts/arch-oracle-replay.sh`, `src/arch_model_oracle.rs`

#### Story 2.2.1: Extract `FileFacts` with one parse per file
**As a** maintainer, **I want** a per-file `FileFacts` value built from a single parse, **so that** a file's contribution can be replaced and the full build parses each file once.
**Acceptance Criteria**:
- `extract_file_facts(path, source)` returns facts equal to what the old loop collected for that file, including each symbol's `exported` bit, the Go package clause and raw imports; it does not need the import graph or `PackageKey`. The import-graph part is produced for every readable supported-language file regardless of parse errors, the generated banner or the Rust cap; the model part only for a file the full build does not skip (ADR-002 decision 4). The full build's import behaviour is unchanged.
  - *Given* a broken Go file that imports `example.com/m/b`, *When* the full build runs before and after this story, *Then* `import_edges`, `file_packages` and the graph node are identical, and the file's facts carry imports and package clause and nothing else.
  - *Given* `crates/core/flags/defs.rs` from ripgrep, *When* extracted, *Then* symbol count and raw type-relation sites match the old loop's output for that file.
- `PackageKey`, `SymbolId`, `CalleeName` are newtypes; no raw `String` crosses the seam.
  - *Given* the compiler, *When* `build_id` is called with a `CalleeName`, *Then* it does not type-check.
- The full build produces each tree once, as part of extraction, and drops it; no tree is retained across phases. A debug counter of parses per file equals 1 (a broken or generated file included, since its import-graph part still needs one parse).
  - *Given* a 2-file Rust fixture, *When* the build runs in a test, *Then* the parse counter is 2 (it is 4 before this story).
- Single-parse gate (the one memory gate, from Story 1.3.1): peak RSS within +5 percent of the baseline on all five repos (kubernetes at most 3.47 GB) and wall time not worse than +5 percent; the measured wall-time change is recorded.
  - *Given* ripgrep, *When* the harness compares baseline and head, *Then* peak RSS is at most 57.8 MB and wall time at most baseline x 1.05.
**Files**: `src/file_facts.rs` (new), `src/arch_model.rs`, `src/symbol_extract.rs`, `src/import_graph.rs`

##### Task 2.2.1a: Define `FileFacts`, newtypes and `extract_file_facts` (M)
- Move the body of the per-file loop (`arch_model.rs:520-627`) into the function, keeping the four skip points and their order (unsupported language, generated, parse `Err`/cap, `has_error`); no behaviour change.
- Files: `src/file_facts.rs`, `src/arch_model.rs`

##### Task 2.2.1b: Raw imports and package clause in facts; `import_graph::build` consumes facts for Rust and Go (M)
- `import_graph::build` runs over facts instead of re-parsing, Rust and Go builders first; this folds the former single-parse epic into the seam. Split per language family (the module is 1500+ lines); 2.2.1b, 2.2.1d and 2.2.1e edit `import_graph.rs` and run serially.
- Files: `src/file_facts.rs`, `src/import_graph.rs`

##### Task 2.2.1d: Same for the JS/TS builder (M)
- Files: `src/file_facts.rs`, `src/import_graph.rs`

##### Task 2.2.1e: Same for the remaining languages (Java, Kotlin, Python, others) and the `build_model` wiring that passes facts to `import_graph::build` (S)
- Files: `src/import_graph.rs`, `src/arch_model.rs`

##### Task 2.2.1c: Parse counter test and memory/wall-time gate numbers (S)
- Files: `src/arch_model.rs` (tests), `docs/arch-model-incremental.md`

#### Story 2.2.2: `assemble` and sidecars; full build delegates (pure refactor)
**As a** maintainer, **I want** `build_model = assemble(extract_all)`, **so that** the full build stays the oracle and the incremental path reuses the same global passes.
**Acceptance Criteria**:
- Export is byte-identical to the pre-change build on all five corpus repos and all existing tests pass (this story changes no tie-break).
  - *Given* deno, *When* the harness runs, *Then* `output: identical` and wall time is within 5 percent of the Story 2.2.1 head.
- `assemble(facts, include_private)` lives in `src/arch_assemble.rs`; `arch_model.rs` does not grow; `resolve_in` is made `pub(crate)` (it is private at `arch_model.rs:701`) and the per-file and dirty-name resolution helpers live in `arch_assemble.rs` beside it, so the patch path calls the same function as the full build.
  - *Given* the diff, *When* line counts are compared, *Then* `arch_model.rs` is shorter than before.
- `NameSidecar` is built by `assemble`: callee-name index and `SymbolId -> defining files` with reference counts.
  - *Given* a Go fixture with `foo_linux.go` and `foo_windows.go` defining `pkg::Open`, *When* assembled, *Then* `defining_files("pkg::Open")` has 2 entries and removing one leaves the id present.
- Pruning is part of assembly: with `include_private=false`, call resolution runs against the pruned symbol set exactly as the old loop did.
  - *Given* a call whose only candidate is private, *When* assembled with `include_private=false`, *Then* the edge is unresolved and `pruned_symbol_ids` contains the callee, equal to the old build.
**Files**: `src/arch_assemble.rs` (new), `src/arch_model.rs`, `src/file_facts.rs`

##### Task 2.2.2a: Split global passes into `assemble` in the new module; make `resolve_in` `pub(crate)` (M)
- Files: `src/arch_assemble.rs`, `src/arch_model.rs`

##### Task 2.2.2b: `NameSidecar` (S)
- Files: `src/arch_assemble.rs`

##### Task 2.2.2c: Byte-identical gate on corpus (S)
- Run the harness; record in `docs/arch-model-incremental.md`; record file sizes of `arch_model.rs` and `architecture_checks.rs` before and after.
- Files: `docs/arch-model-incremental.md`

##### Task 2.2.2d: Non-corpus-language fixture repos (Java and Python) in the byte-identical gate (S)
- Pre-mortem #6: the five corpus repos are Rust, Go and TS; a Java and a Python fixture repo run through `scripts/arch-model-backtest.sh` guard the languages the oracle does not cover. Also run for Story 2.2.3's clean-checkout diff.
- Files: `testdata/arch-oracle/java/`, `testdata/arch-oracle/python/`, `scripts/arch-model-backtest.sh`

##### Task 2.2.2e: Old-build escape hatch (M)
- Pre-mortem #6: keep the pre-seam full-build path reachable through the env switch `KIBITZER_ARCH_LEGACY_BUILD=1` for one release, so a regression in single-parse or `PathOrder` is mitigable without reverting; a test asserts the switch reproduces the pre-change export on the fixtures. The switch and the retained path are removed in the release after the default flip (Task 6.1.1c records the removal as a follow-up issue).
- Files: `src/arch_model.rs`, `src/arch_export.rs`

#### Story 2.2.3: One comparator (`PathOrder`) for every pass in `assemble` and the full build, with a backtest
**As a** maintainer, **I want** `assemble` to be order-independent, **so that** incremental and full agree regardless of `git ls-files` order, and the effect on existing output is known exactly. This is the single deliberate output change of the project; Story 2.2.2 is byte-identical.
**Acceptance Criteria**:
- `build_model` sorts its input files by `PathOrder` (bytewise repo-relative path string, not `PathBuf::cmp`) once, and `assemble`/`apply_file_change` process files in that order in every pass: `package_short_names` first writer, `struct_field_types` last writer per `(type, field)`, `by_package.insert` last writer, promoted-field parent order, `pruned_symbol_ids` (duplicates kept, `private_symbols_skipped` equals its length, compared as a sorted multiset), `PackageNode.files`/`symbols`, edge `Vec` order, and `import_edges` `Vec` order (a seventh pass: `import_graph::build` receives the same `PathOrder`-sorted file list, because it pushes `graph.edges` in input order at `import_graph.rs:267-273` and `import_edges` is that vector cloned at `arch_model.rs:668`).
  - *Given* a cfg twin with differing field types in `a_linux.go` and `b_windows.go`, *When* assembled in either input order, *Then* the type recorded is that of `b_windows.go` and `CanonicalModel` is equal for both orders.
  - *Given* a Go package whose files declare different `package` names, *When* assembled in either order, *Then* the short name is the first by sorted path.
  - *Given* a twin that is a type in `a.go` and an interface in `b.go`, *When* assembled in either order, *Then* `by_package` kind is that of `b.go`.
  - *Given* twins `a.go` and `b.go` embedding different parents, *When* promoted-field resolution runs in either order, *Then* the owner is the first parent in sorted-path order.
  - *Given* `foo.go` and `foo/x.go`, *When* sorted, *Then* `foo.go` precedes `foo/x.go` (bytewise), matching git.
- A `git add` of an untracked file does not change the model.
  - *Given* a file moving from the untracked to the tracked part of `git ls-files` output, *When* assembled, *Then* the export is byte-identical, including `PackageNode` file and symbol order.
- Backtest, run per pass: full-build export before and after this story on ripgrep, servo, deno, kubernetes and stapler-squad, each on (1) a clean checkout (tracked files only; git order is already bytewise, so the expected diff is empty) and (2) a copy with at least 50 untracked files added. Every differing output is recorded with its pass and cause in `docs/arch-model-incremental.md`; expected differences are tie cases and, for case (2) only, `PackageNode.files`/`symbols` and edge `Vec` order; any other difference is a blocker.
  - *Given* the five repos, *When* the harness runs, *Then* case (1) reports an empty diff on all five, and case (2) lists the differing order or tie cases per repo, each attributed to one of the seven passes.
**Files**: `src/arch_assemble.rs`, `src/arch_model.rs`, `docs/arch-model-incremental.md`

##### Task 2.2.3a: `PathOrder` comparator, sort at `build_model` entry, `import_graph::build` input ordering (S)
- The seventh pass (`import_edges` order) lives in `import_graph.rs:267-273`, hence it is in Files.
- Files: `src/arch_assemble.rs`, `src/arch_model.rs`, `src/import_graph.rs`

##### Task 2.2.3c: `PathOrder` in the seven order-dependent passes of `assemble`, with per-pass fixtures (M)
- Split from the earlier single S task (seven passes plus fixtures). Runs after 2.2.3a.
- Files: `src/arch_assemble.rs`, `testdata/arch-oracle/go/`

##### Task 2.2.3b: Five-repo before/after backtest, clean and with untracked files, and record (S)
- Wall-clock blocker: corpus runs.
- Files: `docs/arch-model-incremental.md`

#### Story 2.3.1: Per-file raw imports and resolution split (Rust, Go, JS/TS)
**As a** maintainer, **I want** import extraction separate from import resolution for the languages the corpus uses, **so that** one file's import edges can be replaced without rebuilding the graph.
**Acceptance Criteria**:
- `import_graph::resolve(raw_imports, nodes)` yields the same `ImportGraph` as `build` for Rust, Go, JS/TS.
  - *Given* ripgrep, *When* old `build` and new extract+resolve run, *Then* the `ImportGraph::edges` sets are equal.
- Adding the first file of a new package re-resolves previously unresolved imports naming it.
  - *Given* Go file `a.go` importing `example.com/m/newpkg` (unresolved), *When* `newpkg/x.go` is added, *Then* the edge `a.go -> newpkg` appears without rebuilding other files.
- Package grouping honours the package clause and module map: `PackageKey` is computed by one function of `(path, package clause, module map)`.
  - *Given* `x_test.go` declaring `package foo_test`, *When* keyed, *Then* it groups under `foo` as in the full build.
**Files**: `src/import_graph.rs`, `src/file_facts.rs`

##### Task 2.3.1a: Rust and Go split (M)
- Files: `src/import_graph.rs`

##### Task 2.3.1b: JS/TS split (M)
- Files: `src/import_graph.rs`

##### Task 2.3.1c: Equality tests vs old `build` per language (S)
- Files: `src/import_graph.rs` (tests), `src/arch_model_oracle.rs`

#### Story 2.3.2: Unsupported-language marker
**As a** user of Java/Kotlin/Python repos, **I want** a write to a file whose import facts are not yet splittable to mark the model stale, **so that** no wrong answer is served.
**Acceptance Criteria**:
- A change to a file in a not-yet-split language yields `RebuildRequired(UnsupportedLanguageImports)`.
  - *Given* a Java file edit in a fixture, *When* `apply_file_change` runs, *Then* it returns `RebuildRequired(UnsupportedLanguageImports)` and the model is unchanged.
**Files**: `src/file_facts.rs`, `src/arch_state.rs`

##### Task 2.3.2a: Language support table and marker (S)
- Files: `src/file_facts.rs`

---

## Phase 3: Incremental update

### Epic 3: `ModelState` and `apply_file_change`
**Goal**: An update replaces one file's facts and re-resolves exactly what depends on it; equal to a full rebuild on the whole corpus for both `include_private` values.
**Gate (blocking, enforced by the dependency diagram, wave plan and critical path)**: no task of this epic starts until Story 5.0.1 has reported (Task 5.0.1d) and owner decision D-1(a) is recorded (Task 5.0.1e). The Epic 2 oracle (Story 2.1.1) and the `PathOrder` backtest (Story 2.2.3) must also be complete.

#### Story 3.1.1: Apply core
**As a** hook consumer, **I want** `apply_file_change(state, path, FileChange)`, **so that** the model reflects the write at a cost proportional to the file.
**Precondition (gate)**: Story 5.0.1 reported and D-1(a) recorded (Task 5.0.1e); Story 2.1.1's oracle committed. No task below starts before both.
**Acceptance Criteria**:
- Body-only edit: no `DirtyNames`; only the file's raw sites and outgoing edges are recomputed.
  - *Given* a `ModelState` for the Go fixture and an edit that changes a function body only, *When* applied, *Then* `names_dirty` is empty, `files_reparsed` is 1, and `CanonicalModel` equals a full rebuild.
- Symbol add/remove: only raw call sites whose `CalleeName` is in `DirtyNames` are re-resolved, including in unchanged files.
  - *Given* `b.go` calling `Run` resolved uniquely to `pkg::Run`, *When* `c.go` adds a second `Run` in another package, *Then* the `b.go` edge becomes unresolved exactly as a full rebuild computes, and no other `b.go` edge changes.
- Shared id: removing a symbol from one file keeps the id while another file defines it.
  - *Given* `foo_linux.go` and `foo_windows.go` both defining `pkg::Open`, *When* `foo_linux.go` is deleted, *Then* `pkg::Open` remains with defining file `foo_windows.go`.
- Type, field, alias and promoted-field edges, `used_as_value` and `package_short_names` re-derive for the affected package and its importers, using `PathOrder`.
  - *Given* a struct field declared in `a.go` and accessed from `b.go`, *When* `a.go` drops the field, *Then* the field edge from `b.go` disappears as in a full rebuild.
- Pruning-aware: with `include_private=false`, an edit flipping a symbol's exported status re-resolves its call sites and updates `pruned_symbol_ids` and `private_symbols_skipped` as a full build does.
  - *Given* Go function `run` called from `b.go`, *When* `a.go` renames it to `Run`, *Then* the `b.go` call edge resolves and the callee leaves `pruned_symbol_ids`, equal to a full rebuild for both `include_private` values.
- Update cost is O(file): removing one file's edges uses its bucket, not a scan; no `Arc<ArchModel>` clone per update.
  - *Given* servo scale (about 520k raw sites), *When* a typical file is edited, *Then* update p95 is within the SLO (Story 3.4.1 measures it).
**Files**: `src/arch_state.rs` (new), `src/arch_assemble.rs`, `src/file_facts.rs`

##### Task 3.1.1a: `ModelState`, `ModelView`, `FileChange`, `ApplyOutcome` types in the new pure module `arch_state.rs` (S)
- No I/O, no clock, no threads in this module, so the oracle drives it directly; `ModelState::view(&self) -> ModelView<'_>` borrows, never clones.
- Files: `src/arch_state.rs`

##### Task 3.1.1b: Per-file edge buckets; remove/insert a file's contributions (M)
- Remove by `SymbolNode.file`; update `PackageNode.files/symbols` in `PathOrder`; per-file import/field/type edges in `FileEdges`. Create a `PackageNode` when a package's first non-skipped file arrives (even if every symbol is pruned) and drop it when its last such file goes (0-to-1 and 1-to-0), as `build_model` does at `:548-555`; keep per-`(type, field)` provenance for `struct_field_types` and per-`(package, name)` provenance for `by_package`.
- Files: `src/arch_state.rs`, `src/arch_assemble.rs`

##### Task 3.1.1c: Dirty-name call re-resolution via `NameSidecar` (M)
- Re-resolve sites with matching `CalleeName` by calling the same `resolve_in` as the full build, now `pub(crate)` (`arch_model.rs:701-718`, Task 2.2.2a), over the slot's pruned symbol set.
- Files: `src/arch_state.rs`

##### Task 3.1.1d: Type, field, alias, promoted-field re-derivation (M)
- Per `research/architecture.md` (b), "What an incremental update of file F must recompute".
- Files: `src/arch_state.rs`, `src/arch_assemble.rs`

##### Task 3.1.1e: Pruning-aware symbol index maintenance (M)
- `FileFacts` holds all symbols with `exported`; maintain the pruned symbol index, `used_as_value`, `pruned_symbol_ids` and `private_symbols_skipped` per slot; re-resolve call sites when a symbol's exported status flips. Replaces "store unpruned, prune on read" (ADR-002 decision 2).
- Files: `src/arch_state.rs`

#### Story 3.2.1: Edge cases
**As a** user, **I want** deletes, moves, broken syntax, generated-flips and manifest edits handled correctly, **so that** the model never drifts silently.
**Acceptance Criteria**:
- A file that does not parse follows the field-by-field rule of ADR-002 decision 4: its model part is removed (symbols, raw call/field/type sites, struct fields, Go aliases, `PackageNode` membership), its import-graph part is KEPT (raw imports, package clause, `import_edges`, `file_packages`, graph node), it is recorded in `files_with_parse_errors`, and it gets a `broken` flag; the model equals a full build over the same tree. `FileFacts` for it holds imports and package clause and nothing else.
  - *Given* a file with intact facts, *When* an edit leaves a syntax error, *Then* its symbols and edges are gone, `files_with_parse_errors` lists it, the outcome is `Applied{broken:true}`, and `CanonicalModel` equals a full rebuild.
  - *Given* broken `a.go` that imports package `b`, *When* applied, *Then* the import edge to `b` is still in `import_edges` and `a.go` still in `file_packages`, equal to a full rebuild.
  - *Given* a package whose only file becomes broken, *When* applied, *Then* the `PackageNode` is gone, the import-graph node and its edges remain, and the model equals a full rebuild; *When* the file is fixed, *Then* the `PackageNode` returns.
- The `broken` flag suppresses cross-file findings involving the file (as edited file or as target) until it parses again.
  - *Given* a broken `a.go` whose symbol `Run` is called from `b.go`, *When* the check runs for `b.go`, *Then* no finding names `Run`; *When* `a.go` is fixed, *Then* the flag clears and findings are possible again.
- A Rust file crossing the syntax cap (`rust_cap_of`) loses its model part and calls `record_skip` (not in `files_with_parse_errors`), keeps its import-graph part, and regains everything when it shrinks back; a file that is both generated and broken counts as generated only (the generated check precedes the parse, `arch_model.rs:526-529`).
  - *Given* a Rust fixture file grown past the cap, *When* applied, *Then* the model equals a full rebuild, `files_with_parse_errors` is unchanged, and the skip is logged through `hook_log`; *Given* a generated-and-broken file, *Then* only `generated_files_skipped` increments.
- A parse `Err` that is not a Rust cap aborts the full build (`arch_model.rs:539`); the incremental path returns `RebuildRequired(BuildError)`, leaves the model unchanged, surfaces the same error in the hook log, and answers `Skipped(BuildFailed)` until a background rebuild succeeds.
  - *Given* an injected non-cap parse error, *When* applied, *Then* the model is byte-for-byte what it was before and the answer is `Skipped(BuildFailed)`.
- A generated-banner flip routes the model part to add/delete; the import-graph part stays.
  - *Given* `x.go` hand-written, *When* a write adds `// Code generated ... DO NOT EDIT.`, *Then* `x.go`'s symbols are removed and `generated_files_skipped` increments, its imports stay in `import_edges`, equal to a full rebuild.
- A manifest change or a Go `package` clause change forces a rebuild; a new nested `go.mod` does too.
  - *Given* an edit to `go.mod`, *When* applied, *Then* the outcome is `RebuildRequired(ManifestChanged)`; *Given* a `package` clause edit, *Then* `RebuildRequired(PackageClauseChanged)`.
- Delete, rename, move (a cross-directory move changes the id) pass the oracle.
  - *Given* function `Run` moved from `a/x.go` to `b/x.go`, *When* both writes apply, *Then* the model equals a full rebuild after the second write and callers of `Run` re-resolve.
**Files**: `src/arch_state.rs`, `src/import_graph.rs`

##### Task 3.2.1a: Unparseable (model part removed, import-graph part kept) with `broken` flag, generated flip, delete/rename/move (M)
- Files: `src/arch_state.rs`

##### Task 3.2.1b: Manifest, package-clause and nested `go.mod` changes -> `RebuildRequired` (S)
- Files: `src/arch_state.rs`, `src/import_graph.rs`

##### Task 3.2.1c: Path normalisation (symlinks, worktrees, outside repo; non-source files are a no-op) (S)
- Files: `src/arch_state.rs`

##### Task 3.2.1d: Rust cap transition, generated-precedence, non-cap `Err` -> `RebuildRequired(BuildError)`, empty-package lifecycle (S)
- Files: `src/arch_state.rs`

#### Story 3.3.1: SCIP overlay under update
**As a** user with a SCIP overlay configured, **I want** the decoded overlay cached and per-file staleness recomputed, **so that** updates avoid the 340 ms reload and match a full rebuild exactly.
**Acceptance Criteria**:
- `Overlay::apply` (whole-model, positional over `raw_call_sites`, `scip_overlay.rs:266-286`) is split into per-site `resolve_site` and per-file `rust_edges(file)` entry points; the full build uses them too and output is byte-identical.
  - *Given* ripgrep with `rg-ra.scip`, *When* the harness compares baseline and head, *Then* `output: identical`.
- The overlay is parsed once per slot and cached; `Overlay<'s>`'s borrowed sources are replaced by owned or offset-indexed data, with the resident cost counted in the budget.
  - *Given* ripgrep with `rg-ra.scip`, *When* ten updates apply, *Then* the load count is 1.
- A file's staleness is the existing `modified(path) > built_at` rule (`scip_overlay.rs:196`) recomputed per file at validation time, not an event-driven bit: edit-then-revert and an external `touch` equal a full rebuild at that mtime.
  - *Given* `crates/searcher/src/searcher/mod.rs` edited then restored byte-for-byte (mtime now newer than the index), *When* applied, *Then* its edges are absent (Rust has no heuristic edges) and `CanonicalModel` equals a full rebuild at that mtime.
- After a dirty-name re-resolution rewrites a heuristic edge in an unedited SCIP-covered file, the overlay is re-applied to that file's sites.
  - *Given* a SCIP-covered Go or TS fixture file `u.go` unedited, *When* `c.go` adds a twin of a callee `u.go` calls, *Then* `u.go`'s edges equal a full rebuild's, including `source`.
**Files**: `src/scip_overlay.rs`, `src/arch_state.rs`, `src/arch_model.rs`

##### Task 3.3.1a: Split `Overlay::apply`; owned or offset-indexed sources (M)
- `Overlay<'s>` borrows sources (`scip_overlay.rs:130-133`); decide owned sources (cost counted in the resident budget) vs offset indexing from measured size. Not a small task.
- Files: `src/scip_overlay.rs`

##### Task 3.3.1b: Cache the overlay in `ModelState`; per-file staleness from `mtime > built_at` (M)
- Files: `src/arch_state.rs`, `src/scip_overlay.rs`

##### Task 3.3.1c: Re-apply overlay after dirty-name re-resolution; oracle cases (S)
- Cases: `EditThenRevert`, `TouchFile`, `TwinSymbolInScipCoveredFile`.
- Files: `src/arch_state.rs`, `src/arch_model_oracle.rs`

##### Task 3.3.1d: Overlay-covered repos explicit in the oracle gate, and a disable fallback (S)
- Pre-mortem #8: the oracle gate includes ripgrep with `rg-ra.scip` and a Go SCIP fixture, both `include_private` values. If Task 3.3.1a proves costly and equality cannot be reached, the incremental path is disabled for overlay-covered files (answer `Skipped(Disabled)` with logged cause `overlay-covered`) instead of shipping approximate overlay handling; the choice and the measured cost are recorded in `docs/arch-model-incremental.md`.
  - *Given* an overlay-covered fixture where the fallback is active, *When* an edit to a covered file arrives, *Then* the answer is `Skipped(Disabled)` and the log line names `overlay-covered`.
- Files: `src/arch_state.rs`, `src/arch_model_oracle.rs`, `docs/arch-model-incremental.md`

> **Backtest inheritance (CLAUDE.md).** Stories 3.1.1, 3.2.1, 4.1.1, 4.3.1, 4.5.1, 4.6.1, 4.7.1, 5.2.1 and 5.3.1 change functional behaviour; each inherits its before/after numbers from the epic gates (Story 3.4.1 oracle for Epic 3, Story 4.4.1 residency/latency for Epic 4, Story 5.4.1 replays for Epic 5) and may not merge without a recorded run against the pre-change build.

#### Story 3.4.1: Oracle gate (blocks default-on)
**As a** maintainer, **I want** zero diffs on seeded sequences and history replay over the whole corpus, **so that** default-on is justified.
**Acceptance Criteria**:
- Fixture mutation sequences (at least 200 seeds per fixture, both `include_private` values) pass.
  - *Given* seeds 1-200 on the Go and TS fixtures, *When* `cargo test oracle` runs, *Then* zero failures.
- Corpus mutation sequences and history replays pass on Rust (ripgrep, last 200 commits), Go (stapler-squad and a trimmed kubernetes subtree) and TS (deno subset).
  - *Given* each replay, *When* run, *Then* 100 percent of steps match the full rebuild and the same-named add/remove commit count is reported (Story 2.1.1).
- Update time vs full rebuild is recorded and meets the SLO at servo scale, not only ripgrep.
  - *Given* ripgrep and servo warm, *When* a typical file and the largest file (`crates/core/flags/defs.rs` on ripgrep) are edited, *Then* update p95 is at most 200 ms on both repos and the numbers sit next to the full-build wall times (expected low single-digit ms and about 90 ms on ripgrep, INFERRED from the research).
- Pass-coverage report (pre-mortem P1 #2): a generated report maps each `MutationOp` to each of `build_model`'s order-dependent passes (`package_short_names` first writer, `struct_field_types` last writer, `by_package` last writer, promoted-field parent order, `pruned_symbol_ids` order/multiset, `PackageNode`/edge `Vec` order, `import_edges` order), counting how many oracle steps exercised each pass. A pass exercised by zero ops is a blocker for the default-on flip (Story 6.1.1) and either gets a new `MutationOp` or an explicit owner-signed exception in the doc.
  - *Given* the oracle run on the Go and TS fixtures, *When* the report is generated, *Then* every one of the seven passes shows at least one exercising op and a non-zero step count, and a deliberately removed op (`CfgTwinTypeVsInterface`) makes the `by_package` row show zero and the report exit non-zero.
**Files**: `src/arch_model_oracle.rs`, `scripts/arch-oracle-replay.sh`, `docs/arch-model-incremental.md`

##### Task 3.4.1a: Seeded fixture sweep as a normal `cargo test` target (S)
- Files: `src/arch_model_oracle.rs`

##### Task 3.4.1b: Corpus sequences on ripgrep, stapler-squad, servo, deno, kubernetes subset (M)
- Files: `src/arch_model_oracle.rs`, `scripts/arch-oracle-replay.sh`

##### Task 3.4.1c: Kubernetes run and recorded numbers (S)
- Wall-clock blocker: minutes per run, 3.3 GB.
- Files: `docs/arch-model-incremental.md`

##### Task 3.4.1d: Pass-coverage report mapping `MutationOp`s to `build_model`'s order-dependent passes (S)
- Files: `src/arch_model_oracle.rs`, `scripts/arch-oracle-replay.sh`

---

## Phase 4: Daemon residency

### Epic 4: `ArchQuery`, `ResidentModel`, lifecycle, observability
**Goal**: A bounded, correct, observable resident model; a cold hook never blocks and never starts an unbounded build.
**Gate (blocking)**: same as Epic 3: Story 5.0.1 reported and D-1(a) recorded before the first Epic 4 task; Epic 4 also follows the Epic 3 oracle gate (Story 3.4.1) on the critical path.

#### Story 4.1.1: Protocol and slot
**As a** hook, **I want** an `ArchQuery` request answered from a per-repo resident slot, **so that** I pay one socket round trip.
**Precondition (gate)**: Story 5.0.1 reported and D-1(a) recorded (Task 5.0.1e), plus Epic 3's critical path through Story 3.4.1 as sequenced below.
**Acceptance Criteria**:
- `Request::ArchQuery` is handled by a thin arm that calls `ArchRegistry` in `src/arch_resident.rs`; the handshake carries an explicit `protocol: u32` field (absent = 0) so an old same-version daemon is retired (`DAEMON_VERSION` is the crate version, `daemon.rs:34`, and does not change).
  - *Given* a running daemon at the same crate version without the field, *When* the new client sends `ArchQuery`, *Then* the old daemon is asked to exit and a new one starts; *Given* a fake old daemon answering `bad request`, *Then* the client reports `Skipped(DaemonTooOld)` and requests restart.
- Per-repo serialisation under a bounded lock wait: the daemon reads the file from disk under the lock, so the newest content always wins and no generation counter exists (ADR-001 decision 3). The lock is acquired by polling `try_lock` (1 ms sleep, no new crate) until the remaining abort deadline (500 ms default from request receipt); on timeout the answer is `Skipped(DeadlineExceeded)` and the slot is untouched. An update that has started always completes, so a slot is never half-applied.
  - *Given* two concurrent updates to one repo where the older edit's request finishes last, *When* both apply, *Then* the resulting model equals a full rebuild of the newer tree (the later lock holder read the newer file).
  - *Given* an update holding the lock past the deadline, *When* a second query arrives, *Then* it returns `Skipped(DeadlineExceeded)` after at most the deadline, the first update completes, and the model afterwards equals a full rebuild.
- The hook path queries exactly one slot per worktree, `(RepoRoot, selected_check.needs_private_symbols())` (existing checks derive this value the same way: `ArchModelChecker::needs_private_symbols`, default false, `architecture_checks.rs:723`, passed through `check.rs:1244`/`:1308`; `feature-envy` and `unreferenced-private-symbol` return true, so the hook slot is `include_private=true`, the larger model). The other value's slot is built lazily and only through the registry API, never by a hook. No MCP or export caller of it exists in this project (MCP/LSP adoption is a follow-up), so this is tested at the registry API only.
  - *Given* a hook-triggered `ArchQuery` for the selected check, *When* the registry is inspected, *Then* it holds one slot for that worktree and no `include_private` twin; *Given* a registry-API call `ArchRegistry::slot(repo, other_include_private)` made directly by a unit test, *Then* a second slot is built on demand and counted against the budget, and no code path outside that API (hook, daemon dispatch) can trigger it.
- A panic mid-update drops that repo's slot.
  - *Given* an injected panic in `apply_file_change`, *When* the next `ArchQuery` arrives, *Then* the slot is absent, `RebuildRequired(PanicInUpdate)` is logged, and the poison-recovery shortcut is not used.
- Per-slot circuit breaker (pre-mortem #7): after K panics or `DeadlineExceeded` answers within a window (working K = 3 in 10 minutes, INFERRED) the slot's incremental path is disabled for that repo for the session through the persisted-marker mechanism of Story 4.5.1 (reason `CircuitOpen`, logged and shown in `kibitzer status`), so a repeat-panic file cannot loop 52 s rebuilds.
  - *Given* a file whose update panics three times in a window, *When* the fourth query arrives, *Then* it returns `Skipped(Disabled)` with cause `CircuitOpen` and no rebuild starts.
- `daemon.rs` grows by a dispatch arm and a field only.
  - *Given* the diff, *When* reviewed, *Then* `daemon.rs` additions are under 80 lines and all registry logic is in `arch_resident.rs`.
**Files**: `src/daemon.rs`, `src/arch_resident.rs`, `src/hook.rs`

##### Task 4.1.1a: Protocol variant, `protocol` handshake field, `ArchAnswer`, `SkipReason`, fake-old-daemon test (M)
- Files: `src/daemon.rs`, `src/arch_resident.rs`

##### Task 4.1.1b: `ArchRegistry`, `ResidentModel` map, per-repo lock with polled bounded wait (M)
- Files: `src/arch_resident.rs`

##### Task 4.1.1c: Concurrency and panic tests, including N = 8 parallel hooks with no starvation (S)
- Cites issue #207 (batch duplicate-index lost update under concurrent hook writes) as the known pattern: the test reproduces the same shape (concurrent writers, older one finishing last) against the slot and asserts the newer tree wins.
- Files: `src/arch_resident.rs` (tests)

##### Task 4.1.1d: Per-slot circuit breaker (panics and deadline misses) (S)
- Files: `src/arch_resident.rs`

#### Story 4.2.1: Warm-up and deadline
**As a** user, **I want** a cold or slow query to return "no answer yet", **so that** the agent is never stalled by a full build and one edit never starts a runaway background build.
**Acceptance Criteria**:
- Cold slot: `NoAnswerYet` immediately; a single-flight background build runs; a later query answers.
  - *Given* a fresh daemon and stapler-squad (full build about 14 s), *When* the first `ArchQuery` arrives, *Then* it returns `NoAnswerYet` within the deadline and a later query returns `Answer` after warm-up completes; two simultaneous cold queries start one build.
- A warm-up build installs its `ModelState` under the lock and runs one forced worktree sweep before the slot first answers, so a file written after the build read it is re-parsed.
  - *Given* a file edited on disk while the background build runs, *When* the slot first answers, *Then* the model reflects the edit and equals a full rebuild.
- Pre-build size estimate and concurrency cap: file count from `git ls-files` times the calibrated bytes-per-file coefficient is compared to `architecture.resident_budget_mb` before any build; above it the answer is `Skipped(TooLarge{files, est_mb})`, logged once per repo; a global cap `architecture.warmup_concurrency` (default 1) yields `Skipped(WarmupBusy)` for further cold repos.
  - *Given* kubernetes at the default budget, *When* a Go file is edited, *Then* no build starts, the answer is `Skipped(TooLarge{...})`, and `kibitzer status` shows it once.
- Deadline expiry returns `Skipped(DeadlineExceeded)`.
  - *Given* `architecture.hook_deadline_ms: 1` and ripgrep warm, *When* a query runs on `crates/core/flags/defs.rs`, *Then* the hook gets `Skipped(DeadlineExceeded)` and a log line.
- No foreground full build exists on the hook path.
  - *Given* the hook binary, *When* a test counts `build_model` calls made on the hook's thread, *Then* the count is 0; only the daemon's warm-up thread builds.
- Pre-warm (pre-mortem P1 #4): the first hook of a session (a `SessionStart` hook if installed, otherwise the first Edit/Write of any supported-language file in the worktree) starts the single-flight warm-up for that worktree's slot, not only the first `ArchQuery` naming a file; a time-to-first-answer metric is recorded from that first hook to the first `Answer`, and `kibitzer status` shows it.
  - *Given* a fresh daemon and stapler-squad, *When* the first hook of a session arrives for an unrelated file, *Then* the warm-up starts at once and the recorded time to first answer is at most the Story 1.3.1 gate (2 x full-build wall time, working value).
- A warm-up starts only if the edited file's language has a usable consumer (Go, TS, JS for the selected check); otherwise the answer is `Skipped(UnsupportedLanguage)`, no slot is built and the skip is logged once per repo and language (gives `SkipReason::UnsupportedLanguage` its AC; also keeps Rust-first repos from paying resident memory for no answer).
  - *Given* an edit to a Rust file in a repo with no Go/TS/JS edit this session, *When* `ArchQuery` runs, *Then* the answer is `Skipped(UnsupportedLanguage)` and `resident_bytes` stays 0.
**Files**: `src/arch_resident.rs`, `src/daemon.rs`, `src/hook.rs`, `src/config.rs`

##### Task 4.2.1a: Fix SLO and deadline defaults from Story 1.3.1; add `architecture.hook_deadline_ms` and `architecture.warmup_concurrency` (S)
- Files: `src/config.rs`, `docs/arch-model-incremental.md`

##### Task 4.2.1b: Warm-up thread, `NoAnswerYet` path, single-flight, size-estimate gate, concurrency cap (M)
- Files: `src/arch_resident.rs`, `src/hook.rs`

##### Task 4.2.1c: First-hook pre-warm, time-to-first-answer metric, language gate and `Skipped(UnsupportedLanguage)` (S)
- Files: `src/arch_resident.rs`, `src/hook.rs`

#### Story 4.3.1: Invalidation (ADR-003)
**As a** user, **I want** changes made outside the hook (git checkout, formatter, `sed -i`, codegen) noticed, **so that** the model does not serve a stale tree.
**Acceptance Criteria**:
- The hook's file is always re-parsed; a same-length same-tick edit is not missed.
  - *Given* `a.go` rewritten within the same mtime tick with identical length, *When* `ArchQuery` names `a.go`, *Then* the new content's facts are used.
- A `GitFence` change triggers revalidation; above the bulk threshold (set from Story 1.4.1) the slot is marked stale and rebuilt in the background.
  - *Given* a warm ripgrep slot, *When* `git checkout` of another branch changes 80 files, *Then* the next query returns `NoAnswerYet` or revalidated facts and never the old model.
- The sweep sees files created out of band: `git ls-files --others --exclude-standard` compared with the resident file set.
  - *Given* a warm slot and a codegen run (or `cp`, or `git stash pop` of untracked files) that adds `gen_b.go` defining a second `Run`, *When* the next query (or forced sweep) runs, *Then* `gen_b.go` is applied, the previously unique `Run` edge from `b.go` becomes unresolved as in a full rebuild, and no finding cites the stale edge.
- Per query, regardless of the rate limit, the stat set includes the edited file, the files referencing its symbols AND the files defining the symbols the edited file calls, so a finding never names a moved or deleted target file.
  - *Given* a warm slot where `pricing.go` (the dominant target of a finding on `order.go`) was moved by `mv` outside the hook, *When* `order.go` is edited, *Then* no finding names `pricing.go`.
- The worktree sweep sees edits that move neither HEAD nor the index.
  - *Given* a warm slot and `gofmt -w` rewriting an unrelated tracked file, *When* the next query runs (or the next sweep interval elapses, per the Story 1.4.1 rule), *Then* that file's facts are re-parsed and the model equals a full rebuild; *Given* `sed -i` on another file, *Then* the same.
- A file that no longer stats is a delete; a Bash `mv` is caught at the next query.
  - *Given* `x.go` moved by Bash `mv` to `y.go`, *When* the next query touches `y.go`, *Then* `x.go`'s symbols are gone and `y.go`'s are present.
- The per-worktree git dir is resolved once per slot via `git rev-parse --git-dir` and cached.
  - *Given* a linked worktree, *When* the fence reads, *Then* it uses that path and no `git` subprocess runs per query.
- The sweep cost per query is logged as `arch_sweep_ms` and never exceeds the deadline.
  - *Given* servo warm, *When* queries run, *Then* p95 `arch_sweep_ms` is within the rule's budget from Story 1.4.1.
- Pre-emit re-validation is unconditional, independent of the sweep rule and of the rate limit (pre-mortem P1 #2/#3): before any cross-file finding is emitted, the edited file and the finding's target file are stat-checked and, if their stamp differs from the slot's, re-parsed and re-applied; the finding is then re-evaluated against the fresh facts and dropped if it no longer holds. At most 2 file parses are attributable to this step (counted in Story 5.3.1's parse counter).
  - *Given* a warm slot on a rate-limited repo and a finding whose target file `pricing.go` was edited out of band by `sed -i` so the claimed reference count no longer holds, *When* `order.go` is edited, *Then* the finding is not emitted (or is emitted with the fresh count) and the counter shows at most 2 parses.
- A published staleness bound: `architecture.staleness_bound_ms` (T, set from Story 1.4.1) is the maximum age of the last completed full worktree sweep for any finding that names a file other than the edited one; if the last sweep is older than T the answer for cross-file claims is `Skipped(StaleBeyondBound)` and the stale age is logged and shown in `kibitzer status`. A finding that involves only the edited file is unaffected. (Gives `SkipReason::StaleBeyondBound` its AC.)
  - *Given* a rate-limited repo (kubernetes-class, raised budget) where the last sweep finished T + 1 ms ago, *When* a query would emit a cross-file finding, *Then* the answer is `Skipped(StaleBeyondBound)` and no finding names another file; *Given* a sweep completed 1 ms ago, *Then* findings are allowed.
- Two writers, no forced sweep: a second writer (a second process modifying files in the same worktree, as two concurrent sessions would) changes a call target and adds a same-named symbol while hook queries run; the harness does NOT force a sweep before comparing (the test lives in `tests/arch_two_writers.rs`, Task 4.3.1e).
  - *Given* a warm slot, *When* a second writer renames the dominant target file and adds a twin of a callee `Run` between two hook queries, *Then* no emitted finding names the old target or the now-ambiguous callee, in the window before the next scheduled sweep, on a slot whose sweep is rate-limited.
**Files**: `src/arch_resident.rs`, `src/cache.rs`, `src/config.rs`, `tests/arch_two_writers.rs`

##### Task 4.3.1a: Fence, cached git dir, delete-on-missing, racy-tick hash (M)
- `Stamp` visibility change (`pub(crate)` fields) here.
- Files: `src/arch_resident.rs`, `src/cache.rs`

##### Task 4.3.1b: Worktree sweep (stat set plus `git ls-files --others`, per-query call-target stats) per the measured rule, bulk threshold; config keys `architecture.sweep_min_interval_ms`, `architecture.sweep_bulk_fraction`, `architecture.staleness_bound_ms` with defaults from Story 1.4.1 (M)
- Files: `src/arch_resident.rs`, `src/config.rs`

##### Task 4.3.1c: Tests: formatter rewrite, `sed -i`, codegen-created file, checkout, `mv` of a call target, bulk threshold (S)
- Files: `src/arch_resident.rs` (tests)

##### Task 4.3.1e: Two-writers integration test that does not force the sweep (S)
- Needs real files and a second process, so it lives in `tests/arch_two_writers.rs` (model: `tests/daemon_spawn.rs`), not inline in `arch_resident.rs`.
- Files: `tests/arch_two_writers.rs`

##### Task 4.3.1d: Unconditional pre-emit target re-validation and the staleness bound with `Skipped(StaleBeyondBound)` (S)
- Files: `src/arch_resident.rs`, `src/arch_state.rs`

#### Story 4.4.1: Memory bound
**As a** user with a laptop, **I want** a bounded resident footprint, **so that** the daemon never pins gigabytes.
**Acceptance Criteria**:
- Byte accounting per slot; LRU evicts whole slots over `architecture.resident_budget_mb`; a repo over budget is `Skipped(OverBudget)` with a one-time notice, never a per-edit rebuild. The notice channel is the hook log and `kibitzer status` only (never the agent's context, where it would be noise), once per repo and daemon lifetime, with the wording `architecture model skipped for <repo>: over budget (<est> MB > <budget> MB); raise architecture.resident_budget_mb or set architecture.incremental=false`.
  - *Given* budget 100 MB and servo (about 1.4 GB build peak), *When* queried, *Then* it returns `Skipped(TooLarge)` or `Skipped(OverBudget)` and logs once.
- Idle eviction after `architecture.resident_idle_minutes`.
  - *Given* a slot unused for the idle period, *When* the sweep runs, *Then* the slot is dropped and `resident_bytes` falls.
- Leak test: 1000 apply/revert cycles keep size flat.
  - *Given* ripgrep, *When* a file is edited and reverted 1000 times, *Then* resident bytes at the end are within 1 percent of the start.
- Steady-state bytes are measured on ripgrep, stapler-squad, servo, deno and kubernetes for the one hook slot (`include_private` = the selected check's value; the unwarmed twin costs nothing); the bytes-per-file coefficient and the resulting resident-vs-skipped table at the default budget are recorded (including whether servo is resident by default; if not, the servo SLO measurement states the raised budget).
  - *Given* the corpus repos, *When* warmed, *Then* `docs/arch-model-incremental.md` lists steady-state bytes and the default-resident set.
**Files**: `src/arch_resident.rs`, `src/config.rs`

##### Task 4.4.1a: Size accounting, LRU, idle sweep (M)
- Files: `src/arch_resident.rs`

##### Task 4.4.1b: Config keys, defaults, bytes-per-file coefficient (S)
- Files: `src/config.rs`

##### Task 4.4.1c: Leak test and residency measurements (S)
- Files: `src/arch_resident.rs` (tests), `docs/arch-model-incremental.md`

##### Task 4.4.1d: Eviction cooldown and low-priority warm-up (S)
- Pre-mortem #5: a slot evicted for budget is not re-warmed in the same session (answers `Skipped(OverBudget)`); the warm-up thread runs at low priority (`nice`-class) so a laptop with several repos is not pegged. Edits `arch_resident.rs`, so it runs serially with 4.4.1a and 4.6.1.
  - *Given* a slot evicted by the budget, *When* the same session queries it again, *Then* no rebuild starts and the answer is `Skipped(OverBudget)`.
- Files: `src/arch_resident.rs`

#### Story 4.5.1: Sampled production oracle, persisted opt-out
**As a** maintainer, **I want** divergence detected in the field and incremental disabled for that repo durably, **so that** a latent bug cannot give wrong advice repeatedly, even after a restart.
**Acceptance Criteria**:
- Debug builds and a 1-in-`architecture.oracle_sample_every` sample run a background full rebuild and compare; divergence logs the diff, increments `arch_oracle_divergences`, drops the slot, and persists a disable marker keyed by repo root and kibitzer version.
  - *Given* an injected stale edge in a resident slot, *When* the sample runs, *Then* a divergence line with the owning file is logged, the counter is 1, later queries return `Skipped(Disabled)`, and after a daemon restart they still do.
- Early-life shadow oracle (pre-mortem P1 #2): for the first `architecture.oracle_shadow_updates` updates of each slot (default 50, working value) the sample rate is 1 in 1 regardless of `oracle_sample_every`, then tapers to the configured rate; the comparison runs on a background thread off the hook path and never delays an answer. A divergence in this window has the same effect as above (log, counter, slot dropped, persisted marker).
  - *Given* a fresh slot with an injected stale edge on its 3rd update, *When* the 3rd update completes, *Then* the divergence is detected before the 4th query is answered, and with `oracle_sample_every: 1000` it would not have been (test asserts both).
  - *Given* a slot past its 50th update, *When* an update applies, *Then* the sample rate is the configured 1-in-N and the hook-path latency is unchanged (the comparison is off-path).
- A kibitzer version change or `kibitzer status --reset` clears the marker.
  - *Given* a marker from the previous version, *When* the new version's daemon starts, *Then* incremental is enabled again.
- `architecture.incremental: false` disables the resident model; with no config the post-gate default applies.
  - *Given* no `.kibitzer/inspect.json`, *When* a hook runs after the default flip, *Then* the incremental path is on; with the key false, `ArchQuery` returns `Skipped(Disabled)`.
**Files**: `src/arch_resident.rs`, `src/config.rs`

##### Task 4.5.1a: Sampled background oracle and divergence fallback (S)
- Files: `src/arch_resident.rs`

##### Task 4.5.1b: `architecture.incremental`, `oracle_sample_every` and `oracle_shadow_updates` keys; early-life 1-in-1 shadow window; persisted disable marker (S)
- Files: `src/config.rs`, `src/arch_resident.rs`, `docs/arch-model-incremental.md`

##### Task 4.5.1c: Unknown-key warning for `architecture.*` (issue #208) unless #208 has landed (S)
- With roughly ten new keys and a rollback that relies on `architecture.incremental: false`, a typo must not fail open silently. If #208's general fix has merged, this task only adds the `architecture.*` test rows; otherwise it adds strict-key validation scoped to the `architecture` block, warning on stderr and never into `--json` output. Story 6.1.1's default flip is blocked until one of the two is in.
  - *Given* `.kibitzer/inspect.json` with `architecture.incrementl: false`, *When* kibitzer loads the config, *Then* a warning names the unknown key and its nearest valid key, and `--json` output is unchanged.
- Files: `src/config.rs`

#### Story 4.6.1: Observability in `kibitzer status`
**As a** user, **I want** hook latency percentiles and model health in `kibitzer status`, **so that** I can see the feature working.
**Acceptance Criteria**:
- Status shows `arch_query_latency_ms` p50/p95/p99, hits, fallbacks by reason, skips by reason, `NoAnswerYet` count, resident bytes vs budget, divergence count, sweep time, last-sweep age vs the staleness bound, time to first answer, and end-to-end hook p95.
  - *Given* 100 recorded queries, *When* `kibitzer status` runs, *Then* it prints p95 and resident MB for each resident repo.
- The per-update log line carries `update_ms, files_reparsed, outcome, resident_bytes`.
  - *Given* one update, *When* the hook log is read, *Then* a line with those fields exists.
- Layout, not a counter wall: status shows a compact one-line summary per resident repo (state `cold` / `warming` / `ready` / `disabled` / `skipped(<reason>)`, resident MB vs budget, p95 with its sample count `n`, last-sweep age vs bound) and a "how to read this" line (healthy = `ready`, p95 under SLO, no divergences). Percentiles print `n=` and show `p99: n/a (n<100)` below 100 samples. When `architecture.incremental` is false, or the daemon is not running, status prints a single line (`architecture model: off (architecture.incremental=false)` or `not running (starts on first hook)`) and none of the counters.
  - *Given* the feature off, *When* `kibitzer status` runs, *Then* exactly one architecture line is printed; *Given* a daemon that is down, *Then* the line says so and exits 0; *Given* 40 recorded queries, *Then* p99 prints `n/a (n<100)`.
- Disabled and pivot states are visible with reason, timestamp and remedy: a divergence-disabled repo prints `disabled: oracle divergence at <time> in <file>; clears on a kibitzer upgrade or kibitzer status --reset; a circuit-open repo prints `disabled: circuit open (K panics/deadline misses) at <time>; same remedy`; the pivot's default-OFF state prints `off by default: no hook check cleared the bar (ADR-004); set architecture.incremental=true to opt in`. Each Skipped reason has a one-line remediation in the docs table (Task 6.1.1c).
  - *Given* a persisted divergence marker, *When* `kibitzer status` runs, *Then* the repo row shows the reason, the timestamp and the remedy text.
**Files**: `src/status.rs`, `src/hook_log.rs`, `src/arch_resident.rs`

##### Task 4.6.1a: Record latency histograms and counters (S)
- Files: `src/arch_resident.rs`, `src/hook_log.rs`

##### Task 4.6.1b: Render in `kibitzer status` (S)
- Files: `src/status.rs`

##### Task 4.6.1c: Compact/off/daemon-down output, per-slot state names, `n` for percentiles, disabled and pivot rows with reason, timestamp, remedy (S)
- Files: `src/status.rs`, `src/arch_resident.rs`

#### Story 4.7.1: Local trust boundary for `ArchQuery`
**As a** user of a shared machine, **I want** the resident model to accept queries only from me and only for my worktrees, **so that** another local process cannot query or poison a slot.
**Acceptance Criteria**:
- The daemon socket keeps owner-only mode (0600, reusing the existing mode set at `src/daemon.rs:100`); the client refuses to send `ArchQuery` over a socket not owned by the current uid or with group/world access, answering `Skipped(Disabled)` with a logged cause.
  - *Given* a socket owned by another uid or with mode 0666, *When* the hook sends `ArchQuery`, *Then* nothing is sent and the cause is logged.
- `ArchQuery` `repo_root` and `file_path` are validated after canonicalisation: the file must resolve inside the repo root (symlink escape rejected) and the repo root must be a git worktree root the requesting uid owns; otherwise `Skipped(Disabled)` and no slot is created. Resource exhaustion by many repos is bounded by the existing budget, LRU and `warmup_concurrency`, plus a registry cap on distinct slots (default 8, INFERRED).
  - *Given* `file_path = ../../etc/passwd` or a symlink pointing outside the repo, *When* queried, *Then* no slot is created and the answer is `Skipped(Disabled)`.
- The persisted disable marker lives in the user state directory (not the worktree), is created mode 0600, and is never read or written through a symlink.
  - *Given* a symlinked marker path, *When* the daemon loads markers, *Then* it ignores it and logs once.
**Files**: `src/arch_resident.rs`, `src/daemon.rs`, `src/hook.rs`

##### Task 4.7.1a: Socket ownership and permission check on client and daemon (S)
- Files: `src/daemon.rs`, `src/hook.rs`

##### Task 4.7.1b: `repo_root`/path scoping validation and the registry slot cap (S)
- Files: `src/arch_resident.rs`

##### Task 4.7.1c: Marker file location, mode and symlink refusal, with tests (S)
- Files: `src/arch_resident.rs`, `tests/arch_query_daemon.rs`

---

## Phase 5: First hook-path check

### Epic 5: Check selection, shared edge index, the chosen check
**Goal**: One cross-file check runs from the hook with strict gates, a measured noise budget and an FP doc. The check is chosen early by data. Story 5.0.1 runs right after Epic 1, in parallel with Epic 2, and is a blocking gate for Epics 3-4 (not for Epics 1-2): no Epic 3 or Epic 4 task starts before it reports and D-1(a) is recorded. Story 5.1.1a does not wait on it.

#### Story 5.0.1: Early go/no-go on the first hook check
**As a** maintainer, **I want** candidate checks re-measured before the expensive epics start, **so that** the sole consumer is not a check with a known 87.5 to 93.75 percent FP baseline.
**Gate semantics (blocking)**: this story is a pre-registered gate. Epics 3 and 4 (about 3.03M of the 6.50M CU, 47 percent) start only after Task 5.0.1d has recorded the result in ADR-004 AND Task 5.0.1e has recorded the owner's D-1(a) answer. The gate is enforced in the dependency diagram, the wave plan and the critical path, and each of Stories 3.1.1 and 4.1.1 lists it as its precondition. Epics 1-2 and Story 5.1.1a are not gated.
**Acceptance Criteria**:
- The bar, the sample split and the held-out repos are written down before any candidate output on them is read (timestamped commit): a *selection sample* (n >= 32 triaged findings per candidate) ranks candidates and tunes the prototype gates; a *held-out sample* (n >= 32, different repos or directories, never opened during selection) confirms the single selected candidate once. The FP bar is a one-sided 95 percent Clopper-Pearson upper bound of at most 30 percent on the held-out sample (binomial tail `P(X <= x | p = 0.30) <= 0.05`: n = 32 allows at most 4 FP, n = 48 at most 8, n = 64 at most 12, n = 96 at most 21); the noise bar is at most 1 finding per 50 edits on the `kibitzer check backtest` transcript replay. The number of candidates tried is reported with the result; a candidate that fails its held-out check is rejected and the next candidate gets a fresh held-out sample.
  - *Given* the repo list in `docs/backtest-repos.md`, *When* Task 5.0.1a runs, *Then* the doc names the selection and held-out repos, the bound rule and the table of allowed FP counts per n with a timestamped commit before Task 5.0.1c.
- Candidates, in order: `feature-envy` (Go, as shipped); `feature-envy` with the write-mode gates, built in Task 5.0.1b as an offline prototype (post-filters over the batch findings of the batch `ArchModel`: resolved edges only, no unresolved edge from the symbol, no shared-id collision, not generated, not test, not interface-dispatch, delegation and orchestrator guards) and measured on the corpus; `unreferenced-private-symbol`; `single-call-site-delegation` or another `features.md` candidate. Task 5.3.1a later must reproduce the prototype's finding set on the same input (parity test), so the early number binds the real implementation.
  - *Given* the corpus runs, *When* triage is done, *Then* ADR-004 records each candidate's n, TP, FP, FP rate, upper bound and findings per 50 edits, and names the selected check or "none cleared".
- `unreferenced-private-symbol` is dead-code detection, not placement advice, and fires on a private helper written before its caller; its batch FP rate does not predict write-time FP, so its transcript replay is binding. If it (or any non-placement check) is the only survivor, the placement goal is declared unmet in ADR-004 and the PR, and shipping it is escalated to owner decision D-1 rather than silently substituted.
  - *Given* a result where only `unreferenced-private-symbol` clears, *When* ADR-004 is updated, *Then* it says the placement goal is unmet and D-1 is raised.
- Stricter feature-envy rung (pre-mortem P1 #1), added between candidate 2 and 3: the Task 5.0.1b prototype also requires a dominant-target ratio of at least 5:1 (references to the single dominant foreign file versus the next foreign file plus own-type references) and a zero-unresolved-edge gate (no unresolved call, field or type edge from the symbol), and is measured offline at a selection sample of n >= 64 triaged findings. If the stricter rung produces fewer than 64 findings on the selection corpus, the shortfall is reported and the rung is treated as unable to produce a usable volume (not cleared).
  - *Given* the corpus runs, *When* triage is done, *Then* ADR-004 lists the stricter rung's n, TP, FP, upper bound and findings per 50 edits next to the plain prototype's.
- Pre-registered pivot (written down in Task 5.0.1a before any candidate output is read): if no candidate clears the bar, OR the only survivor is a non-placement check and the owner declines it, then (1) the resident model stays behind `architecture.incremental=false` (default OFF) and no hook check ships; (2) the deliverable is relabelled from "architecture checks on every write" to "faster full export (one parse per file, deterministic order) plus an incremental resident model for later MCP/LSP/export use", which is a different value claim whose consumers (MCP/LSP adoption) are follow-up work outside this project; (3) the requirements' third success metric is reported unmet in the PR; (4) Story 5.3.1 is skipped and Stories 5.2.1-5.4.1 are deferred; (5) whether Epics 3-4 proceed at all under the relabelled claim is owner decision D-1(a), required BEFORE Epic 3 starts.
  - *Given* a "none cleared" result, *When* Task 5.0.1e runs, *Then* ADR-004 records the pivot, `docs/arch-model-incremental.md` states the relabelled claim, Stories 5.2.1-5.4.1 are marked deferred with the reason, and the owner's D-1(a) answer ((i) continue relabelled with default OFF, (ii) continue and ship the non-placement check, (iii) stop after Epic 2) is recorded before any Epic 3 task is started.
- ADR-004 also records the Story 1.5.1 incidence count and a stated prior that a placement check clears the bar (treated as likely low given the 87.5 to 93.75 percent history), so the owner sees the expected value of the gated epics at D-1(a).
  - *Given* the result, *When* ADR-004 is read, *Then* it contains the count, the prior and the three candidates' bounds side by side.
- D-1(a) is obtained here, not at Story 6.1.1: even when a check clears, the owner reviews the bar and the selected check's rule and confirms continuation, so the owner is never first asked after the infrastructure exists.
  - *Given* a cleared result, *When* Task 5.0.1e runs, *Then* the doc records the owner's confirmation to continue, with the selected check and its n, FP count and upper bound.
**Files**: `project_plans/arch-model-incremental/decisions/ADR-004-first-hook-check-chosen-by-early-go-no-go.md`, `docs/backtest-triage/`, `docs/arch-model-incremental.md`, `scripts/` (prototype gate filter, scratch unless kept)

##### Task 5.0.1a: Fix the bar, sample split, candidate order, held-out repo list and the pre-registered pivot, in one timestamped commit before any candidate output is read (S)
- Files: `docs/arch-model-incremental.md`

##### Task 5.0.1b: Offline prototype of the write-mode gates as post-filters over batch findings (S)
- Cheap by construction: no model change, a filter over `feature-envy` batch output plus the batch `ArchModel` edges.
- Files: scratch script under `scripts/`, `docs/arch-model-incremental.md`

##### Task 5.0.1c: Run candidates on the corpus and transcript replay (M)
- Wall-clock blocker: corpus clones; servo/kubernetes minutes; transcript availability.
- Files: `docs/backtest-triage/`

##### Task 5.0.1f: Selection-sample triage across 4+ candidates (n >= 32 each) and the stricter rung (n >= 64) (M)
- Costed separately from the runs (5.0.1c): this is the triage labour, about 160 or more findings, run with `scripts/backtest-triage.py` and split across parallel triage agents. Runs after 5.0.1c, before 5.0.1d.
- Files: `docs/backtest-triage/`

##### Task 5.0.1d: Triage, confirm on the held-out sample, decide, record in ADR-004 (S)
- Files: ADR-004 file above

##### Task 5.0.1e: Record the result, apply the pre-registered pivot if needed, obtain owner decision D-1(a) before Epic 3 (XS)
- Wall-clock blocker: owner answer. This task is the release of the gate on Epics 3-4.
- Files: ADR-004 file above, `docs/arch-model-incremental.md`, this plan's status line

#### Story 5.1.1: Shared `EdgeIndex` (promoted from feature-envy)
**As a** check author, **I want** one per-symbol edge index with incoming and outgoing resolved edges and a type-to-methods map, **so that** a lookup is O(degree) and `type_has_methods` stops scanning every package.
**Dependencies**: Task 5.1.1a (the owned index and batch parity) does not depend on Story 5.0.1 or on any Epic 3-4 work, and runs ungated with Epic 2. Task 5.1.1b (incremental maintenance inside `ModelState`) needs Story 3.1.1 and therefore starts only after the gate.
**Acceptance Criteria**:
- `EdgeIndex` moves from `src/feature_envy.rs:126` to `src/edge_index.rs` as an OWNED index over `SymbolId`s: the existing `EdgeIndex<'a>` holds `HashMap<&'a str, Vec<&'a str>>` borrowed from `&'a ArchModel`, which cannot be owned and incrementally updated by `ModelState` (a self-referential borrow). The batch path builds the same type from an `ArchModel` through the same code; the index gains incoming edges and a type-to-methods map, is owned by `ModelState` (not a field of `ArchModel`), is maintained per file, and equals a rebuild after any oracle step. This is infrastructure, not check-specific: it lands even if the selected check is the fallback.
  - *Given* a Go fixture and a delete of `b.go`, *When* applied, *Then* `incoming("pkg::Run")` lacks `b.go` edges and equals the full build's.
- Batch feature-envy findings are identical before and after the move; no other existing check is changed.
  - *Given* stapler-squad, *When* the batch `feature-envy` check runs before and after, *Then* findings are identical.
  - *Given* the corpus (ripgrep, servo, deno, kubernetes, stapler-squad), *When* the batch `feature-envy` check runs on the pre-change and post-change builds (`scripts/fan-in-out-backtest.sh` pattern), *Then* findings are identical on every repo.
**Files**: `src/edge_index.rs` (new), `src/feature_envy.rs`, `src/arch_state.rs`

##### Task 5.1.1a: Promote `EdgeIndex` to an owned, `SymbolId`-keyed, incrementally updatable index; add incoming edges and type-to-methods map; batch path through the same type (M)
- Re-sized from S: owned ids or interning replace borrowed `&str`, and the batch findings must stay identical.
- Files: `src/edge_index.rs`, `src/feature_envy.rs`

##### Task 5.1.1b: Incremental maintenance and oracle coverage (S)
- Files: `src/arch_state.rs`, `src/arch_model_oracle.rs`

#### Story 5.2.1: Architecture checks on the hook path, scoped to the edited file
**As a** user, **I want** model checkers runnable from `kibitzer hook` through `ArchQuery`, **so that** structural advice arrives with the edit.
**Acceptance Criteria**:
- When a slot answers, `run_checks_for_trigger` no longer treats a whole-repo architecture check as trivially passing for a per-file caller (`check.rs:90-100`); with `NoAnswerYet` or `Skipped` it stays silent.
  - *Given* a cold daemon, *When* a Go file is written, *Then* the hook returns no architecture findings and exits 0 without a build.
- A scoped `ArchModelChecker` entry point (a new trait method with a default that returns nothing, so batch checkers are unchanged) receives the edited file, the transient tree from `FileFacts` extraction and a `&ModelView` (symbol lookup, type-to-methods, `EdgeIndex`, `broken` flags) produced by `ModelState::view` under the lock with no cloning; `ArchModelChecker::check(&ArchModel, ..)` keeps its signature for batch use.
  - *Given* a warm slot and an edit to `a.go`, *When* the checker runs, *Then* it evaluates only symbols of `a.go` and their direct callers, and no file other than `a.go` (plus at most the dominant target file, counted against the deadline) is re-read from disk.
**Files**: `src/check.rs`, `src/architecture_checks.rs`, `src/hook.rs`, `src/arch_state.rs`, `src/arch_resident.rs`

##### Task 5.2.1a: Scoped checker trait method and hook wiring (M)
- Files: `src/architecture_checks.rs`, `src/check.rs`, `src/hook.rs`

##### Task 5.2.1b: Batch behaviour unchanged tests (S)
- Files: `src/check.rs` (tests)

#### Story 5.3.1: The chosen check on write (feature-envy for Go if selected)
**As an** agent editing code, **I want** a finding when a symbol I just wrote is misplaced by the selected check's rule, **so that** I can move it.
**Acceptance Criteria** (written for feature-envy; the same gates apply to the fallback check):
- Fires only through all gates in ADR-004 and follows the finding text contract: it names the symbol, its current file, the other file, the reference counts (other vs own type), and what to do next (consider moving the symbol to the other file, or keeping it if the coupling is intended), and ends with the exact suppression hint `kibitzer:ignore <check> -- <why>` and a one-line pointer to `report_false_positive` (MCP tool) if the advice is wrong. When the edit was caller-side (the edit touched a caller, not the symbol), the text says why it fired ("fired because this edit changes a caller of `X`, which you may not have written").
  - *Given* method `Order.Total` in `order.go` reading `Pricing` 7 times from `pricing.go` and its own type once, *When* written, *Then* one finding reads "`Order.Total` (`order.go:12`) reads `Pricing` 7 times (`pricing.go:30`) vs 1 on its own type; consider moving it to `pricing.go`. Suppress with `kibitzer:ignore <check> -- <why>`; if this advice is wrong, call `report_false_positive`." with `file:line`; *Given* an edit to a caller of `Order.Total`, *Then* the same text adds the "fired because" clause.
- Multi-location findings survive scope filtering: both the edited file and the other file are retained (issue #209, `retain_in_scope` keeps the anchor file only); a test pins this and, if #209 is still open, the check constructs findings so the second location is carried in the message.
  - *Given* a finding naming `order.go` and `pricing.go`, *When* scope filtering runs, *Then* the emitted text still names `pricing.go`.
- Noise breadth bound: at most `architecture.max_findings_per_session` (default 5) distinct architecture findings per session, so a refactor writing 30 methods emits at most 5; the rest are counted in `kibitzer status` as `suppressed_by_cap`.
  - *Given* 30 methods each qualifying in one session, *When* written, *Then* 5 findings are emitted and `suppressed_by_cap` is 25.
- The foreign-access input comes from the transient tree already produced for the edited file plus `field_accesses` and `EdgeIndex`; no file other than the edited file is re-parsed except at most the dominant target's file, counted against the deadline.
  - *Given* a warm slot, *When* the check runs, *Then* a counter shows at most 2 file parses attributable to the check.
- Before emitting, the finding is re-validated against fresh facts of the edited file and the dominant target file (Task 4.3.1d, unconditional); a finding that no longer holds is dropped, and a cross-file finding is never emitted when the answer would be `Skipped(StaleBeyondBound)`.
  - *Given* a finding whose target was changed on disk after the last sweep, *When* the check is about to emit, *Then* it re-reads the target's facts and emits only if the rule still holds.
- Silent on ambiguity, and silent when the edited file is `broken`.
  - *Given* a method with one unresolved edge, *When* written, *Then* no finding; *Given* a syntactically broken edited file, *Then* no finding.
- One finding per `SessionDedupKey` (kept in the registry per session id from the hook event, bounded to the 64 most recent sessions, independent of slot eviction, in memory only). A daemon restart forgets it, so one repeat per pair after a restart is possible; this is documented in the docs' troubleshooting section, not hidden. None when the edit touches neither the symbol nor its callers.
  - *Given* the same method edited twice in one session, *When* the second write runs, *Then* no repeat; *Given* an edit to an unrelated function in the file, *Then* no finding.
- Works with no config; `kibitzer:ignore <check> -- why` suppresses.
  - *Given* no `.kibitzer/inspect.json`, *When* the same write occurs, *Then* the finding appears; with the ignore comment it does not.
- Registered in `default_checks()` only if Story 5.4.1 confirms the bar; otherwise the opt-in outcome is owner decision D-1.
  - *Given* Story 5.4.1's result, *When* the registry is built, *Then* the write-mode check is in `default_checks()` or documented as opt-in with the recorded owner decision.
**Files**: `src/feature_envy.rs`, `src/architecture_checks.rs`, `src/config.rs`, `docs/feature-envy-on-write-false-positives.md`

##### Task 5.3.1a: Scoped check over `ModelView` and `EdgeIndex`, transient-tree walker input and gates; parity test against the Task 5.0.1b prototype (M)
- Files: `src/feature_envy.rs`, `src/architecture_checks.rs`

##### Task 5.3.1b: Session dedup (registry-held, survives slot eviction), per-session cap, finding text contract with suppression and `report_false_positive` hint, caller-side "fired because" clause (S)
- Files: `src/feature_envy.rs`, `src/hook.rs`, `src/config.rs`

##### Task 5.3.1c: Unit and fixture tests for every gate (S)
- Files: `src/feature_envy.rs` (tests), `testdata/arch-oracle/go/`

#### Story 5.4.1: Backtest, noise budget, hook-path parity and FP doc
**As a** maintainer, **I want** the chosen check measured on the corpus, held-out repos, transcript replay and the hook path, **so that** the noise budget decides rollout.
**Acceptance Criteria**:
- Story 5.0.1's held-out repos and bar are used unchanged; the check's held-out FP upper bound (one-sided 95 percent, at most 30 percent) and findings per 50 edits (at most 1) are re-checked on the real implementation, which must also reproduce Task 5.0.1b's prototype finding set (parity test); Story 6.2.1 fails on a miss.
  - *Given* `kibitzer check backtest <check>` on `~/.claude/projects/*/*.jsonl`, *When* run, *Then* findings per 50 edits is recorded and compared to 1.
- Hook-path replay (not only the batch path): over a session replay, the count of edits answered vs `NoAnswerYet`/`Skipped` is recorded, and hook-path findings equal batch findings on the answered edits.
  - *Given* ripgrep-style and stapler-squad edit replays, *When* both paths run, *Then* the answered fraction is recorded and the finding sets are equal on answered edits.
- Release gates on the hook path (pre-mortem P1 #4), using the numbers fixed in Story 1.3.1: `NoAnswerYet` is at most 30 percent of queries over the session replay; time to first answer meets its gate on ripgrep and stapler-squad; end-to-end hook p95 (spawn, connect, daemon, print) is within the end-to-end SLO. Story 6.2.1 fails on a miss.
  - *Given* the replay with a fresh daemon per session, *When* results are tallied, *Then* `arch_no_answer_yet` over total queries, time to first answer and end-to-end p95 are recorded and compared to the three gates.
- Every corpus finding is triaged with `scripts/backtest-triage.py`; `docs/feature-envy-on-write-false-positives.md` (or the fallback check's doc) has a gates table, a known-FP pattern table, the counts and an honest small-n statement.
  - *Given* the corpus runs, *When* triage is done, *Then* the doc exists with those sections.
- Before/after numbers for existing checks and full export show no regression beyond the Story 2.2.3 recorded differences.
  - *Given* the harness, *When* run on all five repos, *Then* no existing finding set changes.
**Files**: `docs/feature-envy-on-write-false-positives.md`, `docs/backtest-triage/`, `docs/arch-model-incremental.md`

##### Task 5.4.1a: Fix the noise budget reuse and held-out list (S)
- Files: `docs/feature-envy-on-write-false-positives.md`

##### Task 5.4.1b: Transcript replay, hook-path replay and corpus runs (S)
- Wall-clock blocker: servo/kubernetes minutes.
- Files: `docs/backtest-triage/`

##### Task 5.4.1c: Triage and FP doc (S)
- Files: `docs/feature-envy-on-write-false-positives.md`

##### Task 5.4.1d: Value metric: share of findings acted on in the replay (S)
- A finding counts as acted on when the next edit to the flagged file moves or changes the flagged symbol; report the share next to the FP bound and findings per 50 edits, with n. No threshold is invented here; the owner reads it with D-1(b).
  - *Given* the transcript replay with findings, *When* the classifier runs, *Then* the doc lists emitted, acted-on, ignored-by-continuing and session-ended-without-edit counts.
- Files: `scripts/backtest-triage.py` (or a scratch script), `docs/feature-envy-on-write-false-positives.md`

---

## Phase 6: Ship

### Epic 6: Default-on, docs, final report

#### Story 6.1.1: Default-on flip and documentation
**As a** user, **I want** the feature on by default with documented opt-outs, **so that** it works with no config.
**Acceptance Criteria**:
- `architecture.incremental` defaults `true` only if Stories 3.4.1 (including the pass-coverage report with no uncovered order-dependent pass) and 4.5.1 passed; the owner has reviewed the check rule and decided D-1(b)/(c). If Story 5.0.1 took the pre-registered pivot, the default stays `false` unless D-1(c) says otherwise.
  - *Given* a clean tree with no config, *When* a Go edit occurs on a warm daemon, *Then* the model answers and the check obeys the noise-budget decision and D-1.
- Issue #208 gate: the default flip requires that typo'd `architecture.*` keys warn (either #208 merged or Task 4.5.1c landed), so the opt-out cannot fail open silently.
  - *Given* `architecture.incrementl: false` after the flip, *When* kibitzer loads the config, *Then* a warning names the unknown key.
- `docs/arch-model-incremental.md` documents the design, keys, limits (Rust has no heuristic call edges; NFS best-effort; unsupported-language fallback; the sweep's staleness bound) and measured numbers, lists the follow-up issues (MCP/LSP adoption, TS/JS feature-envy) and records the owner decision; `CLAUDE.md`'s default-check list mentions the check if default-on.
  - *Given* the repo, *When* `markdown-link-integrity` runs on the docs, *Then* no broken links.
- Backtest before the flip (CLAUDE.md): with the default on, run the Story 3.4.1 oracle and the Story 5.4.1 replays once more on the release binary and record before/after hook latency, memory and findings in `docs/arch-model-incremental.md`; the flip is blocked on a changed result nobody can explain.
  - *Given* the release build, *When* the replays run with the default on and off, *Then* findings are equal and the recorded latency meets the Story 1.3.1 gates.
- architecture-export ADR-002 gets a "Superseded in part by arch-model-incremental ADR-001" note.
  - *Given* ADR-002's header, *When* read, *Then* it links to ADR-001.
**Files**: `src/config.rs`, `docs/arch-model-incremental.md`, `CLAUDE.md`, `project_plans/architecture-export/decisions/ADR-002-in-process-architecture-model-cache-not-daemon-integrated.md`

##### Task 6.1.1a: Flip defaults after owner review and D-1 (S)
- Files: `src/config.rs`

##### Task 6.1.1b: ADR-002 supersession note (XS)
- Files: the architecture-export ADR-002 file above

##### Task 6.1.1c: Docs (key table, remediation table, troubleshooting), follow-up issues and CLAUDE.md list (S)
- Docs acceptance: (1) a per-key table with default and unit for every `architecture.*` key, grouped in three tiers (opt-out; memory tuning; expert), saying which key answers which complaint (`incremental` turns the model off; the standard `disabled`/`scope` entries turn only the placement finding off); (2) a per-`SkipReason` remediation table (cause, what the user sees in `kibitzer status`, one-line fix) covering `WarmupBusy`, `TooLarge`, `DeadlineExceeded`, `OverBudget`, `Disabled`, `DaemonTooOld`, `UnsupportedLanguage`, `BuildFailed`, `StaleBeyondBound`; (3) a "why am I not seeing findings" section walking the same table in the order a user should check, including "the feature is silent by design on ambiguity, broken files and cold slots"; (4) dedup behaviour (per session, forgotten on daemon restart) and the per-session cap; (5) the follow-up issues, including removal of the `KIBITZER_ARCH_LEGACY_BUILD` switch.
  - *Given* the docs page, *When* read, *Then* every key has a default and unit, every `SkipReason` has a remediation line, and the troubleshooting section exists.
- Files: `docs/arch-model-incremental.md`, `CLAUDE.md`

#### Story 6.2.1: Final before/after report
**As a** reviewer, **I want** one before/after table against the pre-change build on all five repos, **so that** the PR meets the CLAUDE.md backtest rule.
**Acceptance Criteria**:
- A table of wall time, peak RSS, update time, resident bytes, p95 hook latency and equivalence result per repo, with the commands, checked against the Story 1.3.1 gates: export wall time and peak RSS within +5 percent of baseline, update p95 at most the SLO on ripgrep and servo, oracle zero diffs, end-to-end hook p95, `NoAnswerYet` fraction and time to first answer within their gates, check FP and noise within the bar. The story fails on any miss.
  - *Given* ripgrep, servo, deno, kubernetes, stapler-squad, *When* the harness and oracle run on the final build, *Then* the table is complete, every gate is marked pass or fail, and any fail or oracle diff is a blocker.
**Files**: `docs/arch-model-incremental.md`

##### Task 6.2.1a: Run and record (S)
- Files: `docs/arch-model-incremental.md`

##### Task 6.2.1b: Laptop-class budget gate (S)
- Pre-mortem #5: all baselines come from a 24-core machine. Rerun the resident-memory, time-to-first-answer and `NoAnswerYet` gates under a laptop-class limit (working definition, INFERRED: 4 cores via `taskset` and an 8 GB memory cap via `systemd-run -p MemoryMax=8G`, default `resident_budget_mb`) and record pass/fail per repo; a miss is a blocker like the others.
  - *Given* ripgrep and stapler-squad under the limit, *When* the replays run, *Then* time to first answer, `NoAnswerYet` fraction and resident bytes are tabled against the Story 1.3.1 gates and the default budget.
- Files: `docs/arch-model-incremental.md`

---

## Risks carried from pitfalls.md (pre-mortem inputs)

| Risk (pitfalls.md #) | Where addressed |
|---|---|
| 1 Incremental != full rebuild | Story 2.1.1 first (both `include_private`, unparseable compared field by field including import edges); Story 3.4.1 gate; Story 4.5.1 sampled oracle with persisted fallback |
| 2 Changes outside the hook | Story 4.3.1 (ADR-003 fence plus measured worktree sweep) |
| 3 mtime/len unreliable | Task 4.3.1a (hook file always re-parsed, racy-tick hash) |
| 4 Hook stall | Story 4.2.1 (SLO vs abort deadline, no foreground build, size gate, concurrency cap) |
| 5 Memory growth | Story 4.4.1 (LRU, idle eviction, leak test, size estimate) |
| 6 Lifecycle and races | Story 4.1.1 (per-repo lock with bounded wait, file read under the lock, panic drops slot, per-worktree git dir, protocol field) |
| 7 Delete/rename/move | Story 3.2.1 and oracle ops |
| 8 FP of move advice | Story 5.0.1 early go/no-go, Story 5.3.1 gates, Story 5.4.1 noise budget and FP doc |
| 9 Oracle cost | Debug and sampled only (Story 4.5.1) |
| Pre-mortem #5 (memory, laptop) | Tasks 4.4.1d (eviction cooldown, low-priority warm-up), 6.2.1b (laptop-class gate) |
| Pre-mortem #6 (non-corpus languages) | Tasks 2.2.2d (Java/Python fixtures), 2.2.2e (`KIBITZER_ARCH_LEGACY_BUILD` escape hatch) |
| Pre-mortem #7 (panic loops, concurrency) | Tasks 4.1.1c (N = 8 parallel hooks), 4.1.1d (circuit breaker) |
| Pre-mortem #8 (overlay divergence) | Task 3.3.1d (overlay-covered oracle rows, disable fallback) |
| Local trust boundary (security NFR) | Story 4.7.1 |
| Open issues #207, #208, #209 | Tasks 4.1.1c, 4.5.1c and Story 6.1.1, Story 5.3.1 |

Highest-risk story: **3.1.1** (apply core: incoming-edge exactness under shared ids, pruning and order-independent passes); mitigated by Story 2.1.1 being written first and gated by Story 3.4.1.

---

## Effort estimate

Basis: bands and weights INFERRED; recalibrate after the first implementer run. Task classes from [ESTIMATION.md](/home/tstapler/dotfiles/.claude/skills/sdd/skills/ESTIMATION.md): XS 20k, S 55k, M 130k raw tokens (band midpoints). CU = raw x 0.9, assuming about 12 percent output and the rest mostly cached reads (0.88 x 0.37 + 0.12 x 5 = 0.93, rounded down). The last column applies the x1.75 verification multiplier (spec and quality review per story, `6-verify` layers, CI reruns).

| Story | Tasks | Classes | Raw tokens | Est. CU | With verification | Wall-clock blocker |
|---|---|---|---|---|---|---|
| 1.1.1 | 2 | S S | 110k | 99k | 173k | corpus clones; servo/kubernetes minutes |
| 1.2.1 | 2 | S XS | 75k | 68k | 119k |  |
| 1.3.1 | 1 | S | 55k | 50k | 88k | owner sign-off on SLO and deadline numbers |
| 1.4.1 | 2 | S S | 110k | 99k | 173k | corpus clones; servo/kubernetes minutes |
| 1.5.1 | 1 | S | 55k | 50k | 88k | transcript availability |
| 2.1.1 | 6 | S M S S S S | 405k | 365k | 639k |  |
| 2.2.1 | 5 | M M S M S | 500k | 450k | 788k |  |
| 2.2.2 | 5 | M S S S M | 425k | 383k | 670k | corpus run |
| 2.2.3 | 3 | S S M | 240k | 216k | 378k | corpus run (five repos) |
| 2.3.1 | 3 | M M S | 315k | 284k | 497k |  |
| 2.3.2 | 1 | S | 55k | 50k | 88k |  |
| 3.1.1 | 5 | S M M M M | 575k | 518k | 906k |  |
| 3.2.1 | 4 | M S S S | 295k | 266k | 466k |  |
| 3.3.1 | 4 | M M S S | 370k | 333k | 583k |  |
| 3.4.1 | 4 | S M S S | 295k | 266k | 466k | kubernetes minutes, 3.3 GB |
| 4.1.1 | 4 | M M S S | 370k | 333k | 583k |  |
| 4.2.1 | 3 | S M S | 240k | 216k | 378k | owner sign-off on latency numbers |
| 4.3.1 | 5 | M M S S S | 425k | 383k | 670k |  |
| 4.4.1 | 4 | M S S S | 295k | 266k | 466k |  |
| 4.5.1 | 3 | S S S | 165k | 149k | 261k |  |
| 4.6.1 | 3 | S S S | 165k | 149k | 261k |  |
| 4.7.1 | 3 | S S S | 165k | 149k | 261k |  |
| 5.0.1 | 6 | S S M S XS M | 445k | 401k | 702k | corpus runs per candidate; owner review of the bar; owner answer D-1(a) (releases the Epic 3-4 gate) |
| 5.1.1 | 2 | M S | 185k | 166k | 290k |  |
| 5.2.1 | 2 | M S | 185k | 166k | 290k |  |
| 5.3.1 | 3 | M S S | 240k | 216k | 378k | owner review of rule |
| 5.4.1 | 4 | S S S S | 220k | 198k | 347k | servo/kubernetes minutes; transcript availability |
| 6.1.1 | 3 | S XS S | 130k | 117k | 205k | owner review; owner decision D-1 |
| 6.2.1 | 2 | S S | 110k | 99k | 173k | kubernetes minutes |

Changes from the first plan: the single-parse epic is folded into Story 2.2.1; Story 4.7.1 (MCP/LSP) and the old Story 5.4.1 (TS/JS) are removed; Stories 1.3.1 (numeric gates), 1.4.1 (sweep spike), 2.2.3 (canonical tie-breaks), and 5.0.1 (early go/no-go) are new; Story 3.3.1 is M-heavy (the overlay borrows its sources). Triad repair iteration 1: Story 1.5.1 (incidence falsifier) and Story 4.7.1 (local trust boundary) are new; Task 2.1.1b split (new 2.1.1f); Task 2.2.1b split per language family (new 2.2.1d, 2.2.1e); Task 2.2.3a split (new 2.2.3c) and `import_graph.rs` added to its Files; Task 4.3.1c split (new 4.3.1e, two-writers in `tests/`); new Tasks 2.2.2d/e, 3.3.1d, 4.1.1d, 4.4.1d, 4.5.1c, 4.6.1c, 5.0.1f, 5.4.1d, 6.2.1b; Task 6.1.1c re-rated XS to S. Round-2 repair: Story 2.2.3 widened to every order-dependent pass; Story 3.2.1 gained Task 3.2.1d (Rust cap, generated precedence, non-cap `Err`, empty-package lifecycle); Story 5.0.1 gained Task 5.0.1b (offline gate prototype) and a held-out statistical rule; Task 5.1.1a re-sized S to M (owned `EdgeIndex`); `arch_state.rs` split out of `arch_resident.rs`; generation counter dropped.

Totals (recounted with `grep`, see Counts below; per-story rows rounded then summed): 6 epics, 29 stories, 95 tasks; raw about 7.22M tokens, about 6.50M CU (row sum 6.505M), about 11.39M CU with the verification multiplier (before the triad repair: 27 stories, 76 tasks, 5.84M raw, 5.26M CU, 9.21M with verification; the repair adds 19 tasks and 2 stories, about +1.24M CU, +2.18M with verification). Planning overhead is excluded. Size band: **Large (3-15M CU)**, still consistent with the requirements' INFERRED size; no downscaling asked.

Critical path in agent waves (INFERRED): 1.1 -> 1.2 -> 1.3 -> 2.2 -> 2.3 -> **GATE (join)** -> 3.1 (serial: its five tasks share `arch_state.rs`) -> 3.2 -> 3.3 -> 3.4 -> 4.1 -> 4.2 -> 4.3 -> 4.5 -> 5.2 -> 5.3 -> 5.4 -> 6.1 -> 6.2, about 21 serial waves plus the gate join (2.2.1's three import-graph tasks and Story 4.7.1 serialise on shared files; INFERRED). Story 5.0 (go/no-go, ending in Task 5.0.1e and the owner's D-1(a)) is NOT serial before Epic 2: it branches after 1.1/1.2 and runs in parallel with Epic 2, but it is a hard join in front of Story 3.1.1, so Epic 3 starts when BOTH Epic 2 (2.1-2.2, and 2.3 if run) AND Story 5.0.1 have finished. Whichever finishes later sets the start of Epic 3; the owner answer in Task 5.0.1e is a wall-clock blocker on that join, not agent work. Fan-out: Story 1.4.1 and the Story 5.0.1 corpus runs run in parallel with 2.1.1 after 1.1/1.2; Story 2.1.1 starts after Task 1.1.1a; Stories 2.3.1a/b run in 2 parallel agents; Task 5.1.1a runs ungated in parallel with Epic 2; Task 5.1.1b needs 3.1 and runs after the gate, parallel to Epic 4 only where files are disjoint (it edits `arch_state.rs`, so it is serial with Epic 3 tasks); Stories 4.3 and 4.4 share `config.rs`, and 4.4 and 4.6 share `arch_resident.rs`, so they run serially.

Overrun checkpoint: if CU spent exceeds the table value for completed stories by more than 25 percent, pause and report the delta and cause (informational, not a cut). Phase checkpoints: **the gate checkpoint** (all of Epic 1 including Story 1.5.1, Epic 2 and Story 5.0.1 complete, immediately before the first Epic 3 task; table cumulative about 2.52M CU, about 4.40M with verification) is also the kill-or-continue review: report spend against the table, the Story 5.0.1 result and the oracle pass rate on fixtures, and obtain D-1(a); Epics 3-4 remaining after it are about 3.03M CU (about 5.30M with verification), 47 percent of the table. The next checkpoint is after Story 3.1.1 against the oracle pass rate on fixtures (not only cost), and the end of Epic 3 (about 3.90M CU cumulative, about 6.82M with verification).

Wall-clock blockers and owners:
- Corpus clones present and current; long runs on servo, deno, kubernetes (minutes each, 3.3 GB on kubernetes) - repo owner/environment.
- Owner sign-off on the SLO and abort deadline numbers (Tasks 1.3.1a, 4.2.1a) - repo owner.
- Owner review of the Story 5.0.1 bar and of the chosen check's rule before default-on (Stories 5.0.1, 5.3.1, 6.1.1) - repo owner.
- **Owner decision D-1(a), before Epic 3: what happens if no placement check clears the early bar (relabelled deliverable with default OFF, ship the non-placement check, or stop after Epic 2), and confirmation to continue when one does** - repo owner; blocks Stories 3.1.1 and 4.1.1 (Task 5.0.1e). **D-1(b)/(c): opt-in fallback for the hook check and the default-on flip** (CLAUDE.md "no opt-in key" rule; placement goal) - repo owner; blocks Task 6.1.1a.
- Transcript corpus (`~/.claude/projects/*/*.jsonl`) available for `kibitzer check backtest` and the Story 1.5.1 incidence count - environment.
- D-1(a) interim ordering: while the owner answer is pending only Epics 1-2 and Story 5.1.1a proceed (Step 0.5); the owner answer has no stated SLA, so the plan stops at the gate checkpoint rather than idling inside Epic 3.
- PR #215 (ridx evaluation) awaiting merge; this work does not depend on it - none.

## Counts
Counted with `grep -c` after the last edit: 6 epics (`^### Epic`), 29 stories (`^#### Story`), 95 tasks (`^##### Task`).
