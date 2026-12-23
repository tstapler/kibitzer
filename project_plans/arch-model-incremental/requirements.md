# Requirements: arch-model-incremental

**Date**: 2026-12-22
**Type**: feature addition
**Complexity**: 3 — system design

## Problem Statement
Architecture checks cannot run on every write. A check such as "this symbol is referenced mostly from
another file, so it belongs there" needs the architecture graph (symbols, import edges, call edges).
Today the graph is built from scratch per process, so the per-write PostToolUse hook, a short-lived
process, cannot consult it at a useful cost. For the agent making the edit, that means structural
advice arrives late or never.

**Evidence status**: the mechanism and the baseline cost are measured; the incidence of the harm is
not. Falsifier, run as Story 1.5.1 before Epic 3 and reported at owner decision D-1(a): count, over
the `~/.claude/projects/*/*.jsonl` transcripts (the `kibitzer check backtest` replay), the edits where
cross-file placement advice (a symbol referenced mostly from another file) would have applied. If the
count is near zero the problem statement is not supported and the owner sees that before the gated
epics start. No incidence is claimed until that count exists.

## Baseline
- `kibitzer architecture export` builds the whole `ArchModel`: about 0.5 s on ripgrep and 52 s with
  3.3 GB peak on kubernetes (`docs/scip-overlay.md`, measured 2026-12-22, ripgrep re-measured).
- `ModelCache` (`src/arch_model.rs`) is used only by `mcp.rs` and `lsp.rs`. It stats every input file
  and rebuilds the whole model if any stamp differs, so the file the agent just wrote is always a miss.
- The hook path reuses only per-file check results (`src/cache.rs`, mtime/len stamps). Nothing
  persists a model between processes.
- The SCIP overlay is re-read on every model build.
- Where the time goes is measured (`research/architecture.md`, 2026-12-22): per-file parsing and extraction dominate (servo `build_model` 53.3 s, of which 49.7 s is the per-file loop and 233 ms the global resolution passes); on ripgrep `import_graph` is about 200 ms and `build_model` about 270 ms, and the SCIP overlay load is about 340 ms per build. Every file is parsed twice today (once by `import_graph::build`, once by `build_model`). Story 1.2.1 makes the phase timings reproducible.

## Users / Consumers
Honest target user: the repo owner dogfooding kibitzer across their own Claude Code sessions (hook,
daemon, agents). There is no external user research; other users are a hypothesis until the value
metric below says otherwise.

- The PostToolUse hook (`kibitzer hook`) and the daemon (`src/daemon.rs`), for architecture checks.
- MCP tools (`list_callers`, `list_callees`, `list_architecture_symbols`) and the LSP server, which
  already hold a `ModelCache`.
- Agents and humans who receive the findings.

## Success Metrics
- A per-write architecture lookup (symbol references, import edges for one file) completes within the
  hook latency budget on ripgrep and servo after the model is warm. Target to be fixed by the Epic 1 profile
  (research stage); working target p95 under 200 ms daemon-side and, measured end to end on the hook
  process (spawn, connect, daemon, print), p95 under 300 ms (INFERRED working values) for ripgrep-sized
  repos, with the model update cost proportional to the edited file, not the repo. The worktree sweep
  that catches out-of-band edits is a bounded O(repo) term inside this SLO: on repos where a full sweep
  exceeds 20 percent of the daemon-side SLO (40 ms) it is rate-limited (`sweep_min_interval_ms`) and findings are only
  allowed while the last sweep is younger than a published staleness bound, so the O(repo) cost never
  makes a single hook slower than the abort deadline.
- The incrementally updated model is **identical** to a from-scratch build of the same tree on the
  backtest corpus (ripgrep, servo, deno, kubernetes, stapler-squad): same symbols, same edges, same
  `source` per edge. Any difference is a blocker.
- **Conditional on Story 5.0.1 clearing the bar:** at least one architecture check that needs
  cross-file references runs from the hook path with a one-sided 95 percent upper bound on its
  false-positive rate of at most 30 percent on a held-out sample of n >= 32 triaged findings (at most
  4 FP at n = 32), and at most 1 finding per 50 edits on the `kibitzer check backtest` transcript
  replay. If no check clears (a real possibility, see Feasibility Risks), this metric is reported
  unmet, the resident model ships default OFF behind `architecture.incremental=false`, and the value
  claim is relabelled "faster full export (one parse per file, deterministic order) plus an
  incremental resident model for later MCP/LSP/export use" (pre-registered pivot, ADR-004; owner
  decision D-1(a) before Epic 3).
- **Value (findings acted on):** measured in the Story 5.4.1 replay as the share of emitted findings
  where the next edit to the flagged file moves or changes the flagged symbol. Reported next to the
  FP bound; no pass threshold is invented here, the owner reads it with the D-1(b) decision.
- No regression in existing checks' behavior or in full-export time on the corpus, with two explicit
  deviations (**not yet signed off by the owner; the gate is: implement, then ask**):
  (1) a measured tolerance of +5 percent on full-export wall time and peak RSS (kubernetes at most
  3.47 GB) instead of strict equality, because the single-parse refactor changes allocation patterns;
  (2) Story 2.2.3's `PathOrder` canonicalisation is a deliberate full-export output change: tie cases
  of order-dependent maps and, for repos with untracked files, `PackageNode.files`/`symbols` and edge
  `Vec` order change. Every differing output is listed in `docs/arch-model-incremental.md`; a clean
  checkout (tracked files only) must show an empty diff. Until the owner accepts both, treat them as
  proposals; any difference outside the listed ones is a blocker.

## Size
Large (3–15M CU) — INFERRED: model refactor to support per-file updates, daemon residency, a
profile and backtest harness, one consuming check, plus the hook fix. Full scope is the default.

**Wall-clock blockers**: backtest runs on servo/deno/kubernetes (minutes each, corpus clones must exist
per `scripts/clone-backtest-repos.sh`); PR #215 (ridx evaluation) awaiting merge, which this work
does not depend on; owner review of the check's rule choice.

## Constraints
- Works with no `.kibitzer/inspect.json`; a config only tunes or opts out (CLAUDE.md). The incremental
  model and its checks ship on by default with an opt-out key.
- Backtest before landing: before/after numbers against the pre-change build, per CLAUDE.md and
  `scripts/fan-in-out-backtest.sh`; a new checker also needs `kibitzer check backtest` and the
  real-world corpus run.
- Kibitzer never runs an indexer or the user's build. SCIP stays a precomputed, commit-pinned,
  opt-in snapshot; files modified after the index keep heuristic edges.
- Draft PRs only; stage explicit files only; Git, not jj.

## Non-functional Requirements
- **Performance SLO**: per-write model update plus lookup under the hook budget (see Success Metrics).
- **Scalability**: kubernetes-sized repos (3.3 GB peak today) must not get worse; resident memory in
  the daemon must be bounded and reported.
- **Security classification**: internal (local developer tool, no network). Local trust boundary for
  `ArchQuery`: the daemon socket stays owner-only (mode 0600, as today at `src/daemon.rs:100`) and the
  client and daemon verify ownership and mode; a `repo_root`/file path outside the worktree root is
  rejected (no symlink escape); the persisted disable marker lives in the user state directory with
  mode 0600 and is never read through a symlink; resident memory is bounded by the budget.
- **Data residency**: no special requirements.

## Scope
### In Scope
- Profile of where model build time goes, including a permanent env-gated phase-timing output
  (`KIBITZER_ARCH_TIMING`) so the profile is reproducible and satisfies Observability Requirements.
- Single parse per file in the full build, delivered by the `FileFacts` seam (not a separate epic).
- Protocol-version field in the daemon handshake (the crate version does not change per feature), and
  bounded warm-up (size estimate, concurrency cap) so default-on never starts a runaway background build.
- Promoting `feature_envy`'s existing `EdgeIndex` into a shared index the hook check reads; no change to
  other existing checks and no change to MCP/LSP (`ModelCache` adoption is a follow-up issue).
- Safety machinery for the incremental model: a git-fence plus sampled worktree sweep with a staleness
  bound and unconditional pre-emit target re-validation (invalidation fence), a sampled production
  oracle with an early-life 1-in-1 shadow window, a persisted per-repo disable marker, the `PathOrder`
  canonical order for every order-dependent pass, and splitting the import graph into per-file raw
  imports plus resolution.
- Per-file incremental update of `ArchModel` (that file's symbols, outgoing edges, and incoming edges
  that name its symbols) and a model resident in the daemon across hook invocations.
- Handling of SCIP overlay edges under incremental updates (stale-file rule).
- One architecture check, run from the hook, that uses references across files (e.g. a symbol used
  mainly from another file); its rule is chosen at the early go/no-go (planning Story 5.0.1) from the backtest evidence; Epics 3-4 start only after that result and an owner decision.
- Equivalence test: incremental result equals a full rebuild.

### Out of Scope
- Making SCIP the universal cache or adding a `kibitzer index` runner (decided against in the wiki
  note "Kibitzer SCIP Storage Decision (2026)", INFERRED recommendation).
- Persisting the model to disk across daemon restarts (revisit only if the profile shows rebuild cost
  after restart matters).
- New language support or a new indexer.
- Editing the SCIP overlay's read format.
- The failing Stop hooks fix: done outside this repo (see Context below); nothing in this project
  touches it.

## Rabbit Holes
- Shared `directory::name` symbol ids merge same-named symbols and `cfg` variants; a per-file diff can
  merge or split edges wrongly. Needs an explicit decision.
- Incoming edges: changing file A can change resolution of calls in unchanged file B (a new
  same-named function). Exactness vs. staleness trade-off.
- Rust has no heuristic call edges, so a write to a Rust file has no call-edge answer until a reindex.
- Daemon lifecycle: residency, memory bound, invalidation when files change outside the hook (git
  checkout, formatter), and concurrent hooks.
- Deletions, renames and moves (the very thing the check wants to advise on).

## Alternatives Considered
- Make the full rebuild faster instead (cheaper if the profile shows parsing dominates).
- Persist the model to disk (SQLite) and load per hook; avoids a resident model but pays load cost.
- Lazy per-query resolution instead of a materialized graph.
- SCIP as the cache format: rejected in the wiki note; no incremental mode upstream.

## Feasibility Risks
- The model may not be separable per file (global passes such as symbol resolution or edge
  coalescing). The refactor size depends on the profile.
- Equivalence with a full rebuild may require rerunning global passes on affected files only.
- **The placement-advice check may never clear the false-positive bar.** Prior evidence is
  negative (feature-envy 87.5 percent FP, at least 93.75 percent held-out; no estimated prior that a
  stricter variant clears, treat it as likely low). Epics 3-4 (about 47 percent of the estimate) have
  no consumer unless Story 5.0.1 finds one. Mitigation: the early gate, the pre-registered pivot
  (default OFF, relabelled value claim, success metric 3 reported unmet) and the owner decision D-1(a)
  before any Epic 3 task. Epics 1-2 and Story 5.1.1a stand on their own value.
- Resident model default-on (Constraints) conflicts with the pivot's default OFF; the pivot is the
  documented exception and needs the owner's D-1(a)/(c) answer, not a silent default.

## Observability Requirements
Log per-write: update time, files re-parsed, cache hit or fallback to full rebuild, and resident
model size. Emit a counter for equivalence-check failures in debug builds. `kibitzer status` should
show hook latency percentiles for architecture checks.

## Risk Control
Opt-out config key (`architecture.incremental`, name fixed in planning), default on only after the
equivalence backtest passes; any divergence falls back to a full rebuild and logs it. Rollback is the
key plus the previous release.

## Context: hook fix (done in this session, outside the repo, not in scope)
Root cause: `plugins/core-hooks/hooks/hooks.json` in the dotfiles repo hard-coded
`$HOME/.cargo/bin/kibitzer hook`, and `~/.claude/settings.json` carried two more copies of that
path (one absolute). On this machine kibitzer is installed by Homebrew
(`/home/linuxbrew/.linuxbrew/bin/kibitzer`), so `~/.cargo/bin/kibitzer` does not exist and each
copy exited 127 on every Stop and every Edit/Write. Fix: the dotfiles `hooks.json` now uses
`kibitzer hook` (the form `llm-sync`'s dedup already treats as equal) and the six failing entries
were removed from `settings.json` (backup in the session scratchpad). All Stop and PostToolUse
commands now exit 0 when run with sample event JSON. The dotfiles change is uncommitted.

## Open Questions
- What latency budget does the hook really have? (profile and hook timeout setting)
- Which architecture check is first, and what is its false-positive bar?
- Is the resident model in the daemon or in a new long-lived hook helper?
- How should shared symbol ids be handled in a per-file diff?
