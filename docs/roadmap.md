# Roadmap: user journeys and how Kibitzer steers its users and the LLMs it runs beside

This page says which journeys Kibitzer should support, through which surfaces, and how it
talks to the two audiences that read its output: the people who configure and review, and the
LLM agents that act on each finding. It is the place to decide *how to run with* a new feature
before building it. Items link to the evidence for their status. Nothing here is a schedule:
sequencing is by dependency and by the evidence gate each theme needs.

Status words: **Works** (shipped, doc or test cited), **Partial**, **Open** (no way to do it
today), **In flight** (built, not yet merged; none at present). **VERIFIED** means I ran
it or read the cited file; **INFERRED** means reasoned, not run.

## 1. What Kibitzer is for

Advisory, diff-aware quality checks for AI agents, CI and local development (`CLAUDE.md`). It
does not edit code on its own and it never needs the project to build. Its one differentiator
against code-intelligence tools such as CodeGraph, spannercg and Serena (Section 6) is that it
**judges** code (checks, thresholds, suppression, false-positive discipline); they **retrieve**
it. The roadmap should widen what Kibitzer can judge and how trustworthily, and borrow retrieval
only where a check needs better input.

## 2. Surfaces (how Kibitzer reaches people and agents)

From `kibitzer --help` (VERIFIED):

| Surface | Command | Audience | Notes |
|---|---|---|---|
| Edit hook | `kibitzer hook`, `kibitzer install` | An agent mid-edit | `PostToolUse` after each Edit/Write, plus a `Stop` re-check of touched files (`docs/getting-started.md`) |
| Batch / CI | `kibitzer run` | CI, a reviewer, a maintainer | Whole-repo run, exit code, `--deny-blocking-suppression` |
| MCP server | `kibitzer mcp` | An agent that asks questions | 22 tools in this session's tool list: checks, architecture queries, refactors, `report_false_positive` |
| Editor | `kibitzer lsp` | A human in an editor | Findings as diagnostics (`docs/lsp.md`) |
| Direct | `kibitzer check ...`, `kibitzer architecture ...`, `kibitzer explain ...` | A human or a script | `architecture affected` exists and was validated on stapler-squad (`docs/affected-validation.md`) |
| Telemetry | `kibitzer status`, `kibitzer check backtest` | The maintainer | Hook-log statistics and replay of real transcript edits (`docs/backtesting.md`) |

## 3. How we steer the LLM (and the human reading over its shoulder)

Every finding is text an agent will act on, so the text is part of the product. Channels, in the
order an agent meets them:

1. **Finding message.** Names the check, symbol and line, states the fix, says how to suppress.
   The Rust message contract is defined in the parity plan (Task 1.9a; merged) and applies to
   contract-scoped Rust output only.
2. **Hook context after an edit.** `additionalContext` carries findings plus a pointer for
   reporting a false positive and for suppressing (VERIFIED: this session's hook output).
3. **Stop re-check.** Surfaces findings the per-edit check missed because they sat outside the
   edited lines (VERIFIED: hook output this session).
4. **MCP server instructions and tool descriptions.** Tell the agent which tool to call and when
   to call `report_false_positive` instead of noting a miss in the transcript.
5. **Coverage note and `explain`.** One `note: Rust: ...` line per run says what ran and what is
   off; `kibitzer explain <check>` / `explain rust` give the legend (merged; wording still
   pending the owner's read, `docs/rust-parity.md`).

### Steering principles (proposed, from evidence)

| Principle | Evidence | What it means for us |
|---|---|---|
| **Say what you did not check.** An agent that sees silence assumes the code is clean. | The coverage-note work: round-1 readers read a missing finding as "fixed" until the note said what had not run. | Keep the one-line coverage note; extend the idea to any new tool that can return partial results (counts of `unresolved`, files skipped). |
| **Prefer few, strong tools over a menu, but measure before cutting.** | CodeGraph reports that one strong tool steered agents better than a menu of narrow ones and now lists one by default; those are its own measurements (VERIFIED in its README, not reproduced). Kibitzer lists 22. | Open question O3 below. Do not consolidate on their say-so; run our own comparison first. |
| **Signal staleness, never serve it silently.** | CodeGraph prepends a banner naming files that changed since the last sync. The SCIP overlay design needs the same for stale artifacts (`project_plans/scip-overlay/design.md`, 4.4). | Every precomputed input (SCIP file, cached model) states its age and what it does not cover. |
| **Be honest about context cost.** | CodeGraph's own README says its answers leave about 80% more retrieval context resident at the end of a session. | Cap output (done for `architecture_assessment` and for `duplicate-code-cross-file`, which printed 102 MB on servo before it named at most 3 other locations per finding; the capped servo run has not been repeated, `docs/duplicate-code-cross-file-false-positives.md`). New tools get a size cap and a "+N more" tail by default. |
| **Measure with the control arm uncontaminated.** | CodeGraph blocked its own CLI in both benchmark arms after finding the control arm reached it in 26 of 28 unblocked runs. | Any "does steering change what agents do" experiment blocks Kibitzer's CLI in the control arm too. |
| **A finding must be dismissible and reportable.** | The hint line on every note; `kibitzer:ignore`; `report_false_positive`. | Keep both on every new check. Whole-repo checks honor `scope` (shipped on this branch, `0fd21c0`) but not inline ignores yet. |

## 4. User journeys

Grouped by who is acting. "Evidence" is where the status was checked.

### 4.1 An agent mid-edit

| # | Journey | Status | Evidence |
|---|---|---|---|
| A1 | Edit a file, see only findings the edit introduced | Works | Diff-aware scoping; hook output this session |
| A2 | Learn that a finding is wrong and say so without leaving the loop | Works | `report_false_positive` MCP tool; Rust language recorded and echoed (`c116ca1`) |
| A3 | Dismiss one accepted finding with a reason | Works for per-file checks; **Open** for whole-repo checks | `docs/suppressing-checks.md` ("Whole-repo model checks and `scope`") |
| A4 | Ask who calls a symbol before changing it, in Rust | Works with a SCIP artifact | `docs/scip-overlay.md`; issue #200, J1 |
| A5 | Ask what a signature change breaks | Works for Go/TS/JS (and Rust with a SCIP artifact); symbol-level, capped | `get_impact` MCP tool, `docs/impact-view.md` (#242); `architecture affected` stays CLI-only |
| A6 | Know whether a clean result means "clean" or "not checked" | Partial | Coverage note (merged); partial results in other tools carry no count |

### 4.2 A human in an editor or terminal

| # | Journey | Status | Evidence |
|---|---|---|---|
| H1 | Get findings as inline diagnostics | Works | `docs/lsp.md` |
| H2 | Find out what Kibitzer checks for Rust and what is off | Works | `kibitzer check list --language rust`, `kibitzer explain rust` (`3d6917f`) |
| H3 | Turn on an opt-in check, or off one that is wrong for Rust | Partial | `check enable`; `check disable --rust` refuses model checks and points at a `scope` entry |
| H4 | Understand why a finding fired and how to fix it | Partial | `explain <check>`; per-check false-positive docs |

### 4.3 CI and reviewers

| # | Journey | Status | Evidence |
|---|---|---|---|
| C1 | Fail or annotate a PR on blocking findings | Works | `kibitzer run`, exit code |
| C2 | Run the whole check set on a huge monorepo within a CI budget | Partial | `duplicate-code-cross-file` now finishes on cassandra (206 s) and vscode (945 s); full servo 1,590 s (before the location cap). The whole registry with that check on has not been timed |
| C3 | Trust that a new release does not change findings unexpectedly | Works | Whole-registry diff gate with committed expected-diff files (`docs/rust-parity-expected-diff/`) |
| C4 | Know which tests a change affects | Partial | `kibitzer architecture affected` (validated for Go; Rust crates and mixed repos in #248 (merged), see `docs/rust-parity.md`) |

### 4.4 The maintainer and the platform team

| # | Journey | Status | Evidence |
|---|---|---|---|
| M1 | Add a check with evidence it is quiet at scale | Works | The backtest rule and corpus in `CLAUDE.md`, `docs/backtest-repos.md` |
| M2 | Triage corpus findings into true, low-value and false positives | Partial | `scripts/backtest-triage.py`; the cassandra and vscode `duplicate-code-cross-file` triage is in progress |
| M3 | Hand Kibitzer precomputed analysis from CI so every developer's agent gets it | **Open** | #200, J5 (SCIP overlay) |
| M4 | See which edges and findings came from a precise source and which from a heuristic | **Open** | #200, J6 |
| M5 | Roll the tool out to a team repo with the hook preinstalled | Partial | `kibitzer install` writes the user's `settings.json`; a committed team config is the open part (INFERRED) |

## 5. Themes, in dependency order

| Theme | Why | Gate before default-on |
|---|---|---|
| **T1 Rust check parity** (umbrella #184, closed; per-check issues listed in `docs/rust-parity.md`; `project_plans/rust-check-parity/`) | Closes the gap between Go/TS checks and Rust | W2 gate: wording read by the owner, both E1-d PRs merged; one backtest per shared-engine change |
| **T2 Trustworthy call and reference edges** (#200; `project_plans/scip-overlay/design.md`) | Unblocks A4, A5, C4, M3, M4 and the call-graph checks | Spike S0 measures runtime, coverage and disagreement rate; owner decisions D-S1 to D-S3 |
| **T3 Steering evaluation** | The principles in Section 3 are borrowed; we have not measured whether they change agent behavior on Kibitzer's own output | A small replay study using `check backtest` on session transcripts: does the agent fix, ignore or report a finding, by message wording and note presence |
| **T4 Output footprint discipline** | Large repos made a check emit 102 MB | Every tool and check states its cap and truncation tail; tests pin the caps |
| **T5 Surface consolidation (question, not a plan)** | 22 MCP tools vs CodeGraph's one-tool finding | Own comparison only; see O3 |

T2 and T1 interact: ADR-004 gates the Rust call graph on a 70% correct-resolution sample. CodeGraph
publishes **86.7% "fair coverage"** for Rust on ripgrep using heuristic resolution, but that metric
is the share of files with at least one resolved cross-file dependent (its README, "Measured
cross-file coverage"), not the share of calls resolved correctly, so it neither meets nor misses
our bar. Treat it as a hint that a heuristic route may be viable, to be settled by our own
50-call sample.

## 6. Prior art (what we looked at, and what we take from it)

Read from each repo's README and, for spannercg, its usage doc (VERIFIED); behavior was not run.

| Project | What it is | Licence / maturity | Take | Do not take |
|---|---|---|---|---|
| [CodeGraph](https://github.com/colbymchenry/codegraph) (80,560 stars, v1.6.7, 2026-11-30) | Local SQLite code graph, MCP server, file-watcher auto-sync, installer for ~20 agents, optional prompt hook, `affected` and `cycles` commands | MIT | Staleness banner; measured honesty about context footprint; contamination-controlled benchmark method; marker-fenced steering text written into the agent's instruction file; one strong tool | Its numbers (self-measured, on its own harness); a watcher daemon, which fits retrieval but not an advisory checker |
| [spannercg](https://github.com/cloudspannerecosystem/spannercg) (379 stars, pre-1.0) | CodeGraph derived, shared graph in Cloud Spanner; SCIP artifacts for compiler-exact edges | MIT | The SCIP overlay idea (#200); "index once in CI, everyone reads" | Cloud Spanner, a shared remote store |
| [Serena](https://github.com/oraios/serena) (32,406 stars, v2.1.0) | LSP/JetBrains-backed symbol retrieval, editing, refactoring, memory | App GPL-3.0-or-later, SolidLSP MIT | Symbol-level thinking about token cost; configuration layers | Any code (GPL vs our MIT); symbolic editing and memory, out of scope for an advisory checker |

The steering idea worth testing first is CodeGraph's instruction-file section. The installer
writes a short marker-fenced block into `CLAUDE.md`/`AGENTS.md`/`GEMINI.md` so agents and subagents
that never see the MCP guidance still learn the command. `kibitzer install` now writes such a block by default (#244; `--no-steering` opts out,
`kibitzer uninstall` removes it, see `docs/getting-started.md`); whether it changes behavior is still
unmeasured (T3), and the optional prompt hook half of O2 is not built.

## 7. Open decisions for the owner

| # | Question | Needed for |
|---|---|---|
| O1 | Pursue the SCIP spike alongside Epic 6, or after its go/no-go? Allow a decoder dependency? Allow opt-in Rust call-graph rows on a no-go? | T2 (#200) |
| O2 | Should `kibitzer install` also write a marker-fenced steering section into the instruction file, and should an optional prompt hook front-load findings? | T3 |
| O3 | Is the 22-tool MCP surface a problem for agents? Run our own few-vs-many comparison before consolidating. | T5 |
| O4 | Whole-repo checks honor `scope` now; should they also honor inline `kibitzer:ignore`? | A3 |
| O5 | Add `affected` and an impact view to the MCP surface for non-Rust languages? | A5, C4 |
| O6 | Should this roadmap's journey table become the acceptance list new GitHub issues copy from (as #200 does)? | Process |

## 8. How to use this page

New feature proposal: name the journey it completes (Section 4), say which surface carries it and
how the LLM will be steered (Section 3), name the evidence gate (Section 5), and link the issue.
A journey that is **Open** with no issue gets one, listing the journey ids it covers, and is
imported into the owner's backlog.
