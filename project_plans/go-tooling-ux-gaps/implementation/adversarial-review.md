# Adversarial Review: go-tooling-ux-gaps

**Date**: 2026-12-08
**Verdict**: BLOCKED

---

## Blockers

- [ ] **Gap 5 naming collision is unresolved and will cause silent correctness bugs** — The plan acknowledges the risk at Story 2.3.1 task 3 ("the names may collide — confirm `config.rs`'s disambiguation path; if needed, use `go-package-size-hook`") but defers the decision without committing. This is not safe to defer: `default_checks()` currently contains `whole_repo_check("go-package-size", "package-size")` at `src/config.rs:1019`. If a `native_check("go-package-size", ...)` is added to the same list, `default_checks()` will contain two entries with the same name. `merge_checks` (`src/config.rs:1106`) does NOT deduplicate the defaults list — it only uses name matching when merging a *local* config's overrides. Two same-named defaults produce: (a) both fire on batch → double-reporting; (b) `disabled: ["go-package-size"]` removes both entries; (c) a local `inspect.json` override with that name replaces only the first occurrence via `merged.iter_mut().find(...)`, leaving the second intact. There is no duplicate-name validation in `validate()` (`src/config.rs:451–551`) for the built-in list. The plan must commit to `go-package-size-hook` (or any name other than `go-package-size`) as the native checker name before implementation begins.

---

## Concerns

- [ ] **Gap 4 MCP schema update absent from plan** — `features.md:115–117` explicitly scopes the work: "Add `#[arg(long, default_value_t = 20)] max_ref_sites: usize` to the `SplitSim` variant and pass it through `SplitSimOpts`. **Plumb it to the MCP tool's JSON schema** (`schemars::JsonSchema` on `SplitSimOpts`)." Story 1.2.1 has no task for `SplitSimRequest` in `src/mcp.rs:188–197` or the MCP handler at line 1519, which calls `SplitSimOpts::default()`. After the CLI fix, the MCP `split_sim` tool will still silently truncate at 20 regardless of what agents want. If the requirement is strictly "CLI only," the plan should state that explicitly and document the MCP gap; as written it delivers partial coverage while the research said both surfaces need the fix.

- [ ] **Gap 5 approach deviates from research recommendation without documented rationale** — `features.md:145–147` recommends Option 1: "Add `'hook'` to the trigger list in `whole_repo_check()` or give `go-package-size` its own `Check` entry with both triggers." The plan chose Option 2 (new native `Checker`) and cites `config.rs:532` as blocking Option 1 ("config.rs:532 hard-blocks this for all `ArchitectureChecker` impls"). That rule is: "architecture_checker with a trigger other than `batch` is a config-load error." But Option 1 as described in the research is NOT about adding a PostToolUse trigger to the existing `ArchitectureChecker` — it's about giving `go-package-size` its own `Check` entry with `triggers: ["batch", "PostToolUse"]` backed by a *native `Checker`* (not an `architecture_checker`). The pattern decisions table should address why the research's Option 1 was rejected; as written the rejection cites a constraint that doesn't apply to the actual form of Option 1 the research proposes.

- [ ] **Gap 1 orphan note will be inaccurate for the unassigned-source-file case** — Story 2.1.1 task 2 generates a coverage note: `"_test.go file <name> has no matching source file; assigned to <first_part>."` This note fires when `file_part.get(&source)` returns `None` — which happens both when (a) the stem source file genuinely doesn't exist in the package, AND (b) the stem source file exists in `pkg_files` but was not explicitly assigned to any partition. In case (b), the note says "no matching source file" but `helpers.go` is in the package — it is just also unassigned. While this will often be caught by the subsequent "unassigned non-test files" error, a user who misconfigures a partition will see a misleading diagnostic. The plan should distinguish the two sub-cases: use "source file not assigned to any part" for case (b) vs. "source file not found in package" for case (a).

---

## Minors

- **Gap 2 `--suggest` error path uses a runtime check instead of a clap group** — Making `required = false` and manually checking `partitions.is_empty() && !suggest` in the match arm produces a runtime error rather than a clap parse-time error. This is correct behavior but the plan doesn't specify the mechanism. The right call is `Cli::command().error(clap::error::ErrorKind::MissingRequiredArgument, "one of --partition or --suggest is required")`. Without naming the API, an implementor may use `eprintln! + process::exit` instead, which skips clap's formatted help block.

- **Gap 3 severity gate has an ownership ordering gap** — Story 2.2.1 task 2 proposes gating `severity_override` on `level != Level::Informational`. The current `check()` closure (`src/go_package_focus.rs:131–140`) calls `report.anchor.take()` which mutably borrows `report` before `level` is ever bound. The plan's pseudo-code "if level != Level::Informational" doesn't mention reading `level` from `report.level` before the take. Implementation must bind `let level = report.level;` before the `report.anchor.take()` call; the plan should spell this out to avoid an implementor reading `level` after the mutable borrow.

- **Gap 3 clustering is weaker than the research recommendation** — `features.md:98` recommends file-level cohesion clustering via `model.call_edges` restricted to the target package. The plan uses dominant-receiver grouping (the Gap 2 heuristic), which ignores free functions and cross-type calls. This is a known tradeoff documented in the pattern-decisions table, but neither the plan nor its unit tests validate that the dominant-receiver heuristic produces fewer single-cluster (no-suggestion) results than the file-level approach. The backtest false-positive target (< 10% single-cluster) is set without a comparison baseline from the research's recommended approach.

- **Gap 7 manual `Version` subcommand duplicates clap's built-in** — Story 1.1.1 task 2 adds a manual `Version` enum variant that prints `kibitzer {}`, `env!("CARGO_PKG_VERSION")`. clap 4's `#[command(version)]` (task 1) already registers `--version` / `-V` with the same output format. Two diverging code paths can drift: if clap changes its version format in a future upgrade, the subcommand won't follow. Consider relying solely on clap's built-in and not adding a manual `Version` variant; `kibitzer version` behavior would then be an alias only if clap supports subcommand aliases for `--version`, which it does not natively — if the requirement is strictly `kibitzer version` as a subcommand, document why the manual path is needed despite the duplication risk.

---

## Re-review (iteration 1)

**Date**: 2026-12-08
**Verdict**: CONCERNS

**Gap 5 naming collision — RESOLVED.** The plan now commits to `"go-package-size-hook"` throughout Story 2.3.1 without any "if needed" deferral. The Pattern Decisions table (line ~50) explicitly states the check entry is named `go-package-size-hook`; Task 1 sets `name()` to `"go-package-size-hook"`; Task 3 wires `file_size_checks()` using `"go-package-size-hook"` with an explicit note about avoiding the collision with the existing `whole_repo_check("go-package-size", "package-size")`; Task 4's JSON example uses `"go-package-size-hook"`; Task 5's acceptance check is `cargo test go_package_size_hook`. All 6 tasks are consistent — the name `"go-package-size"` does not appear as an implementation target anywhere in Story 2.3.1.

**`default_checks_ids_are_unique()` test — EXISTS.** Confirmed at `src/config.rs:1587–1595`. The test calls `default_checks()`, collects names, deduplicates, and asserts no length change. This will catch a future regression if the hook checker is accidentally registered under the collision name.

**Gap 4 MCP schema concern — RESOLVED.** Story 1.2.1 Task 4 now explicitly tasks updating `src/mcp.rs`'s `SplitSimRequest` to accept `max_ref_sites: Option<usize>` and pass it through to `SplitSimOpts`. Both CLI and MCP surfaces are covered.

The original Concerns and Minors from the prior review remain outstanding and were not re-reviewed per scope.
