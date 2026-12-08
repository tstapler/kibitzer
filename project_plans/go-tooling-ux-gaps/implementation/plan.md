# Implementation Plan: go-tooling-ux-gaps

**Feature**: Seven small usability fixes for split-sim, go-package-focus, hotspots and hook mode
**Date**: 2026-12-08
**Status**: Ready for implementation
**ADRs**: none required (all fits in existing extension points)

---

## Domain Glossary

| Term | Definition |
|------|-----------|
| `split-sim` | `kibitzer architecture split-sim` — read-only feasibility simulation for splitting one Go package into N parts |
| `ArchModel` | In-memory representation of a repo's packages, symbols, and import edges (`src/arch_model.rs`) |
| `PartitionSpec` | A named list of files assigned to one part of a proposed split (`src/split_sim/mod.rs:27-30`) |
| `SplitSimResult` | Full result of a feasibility simulation; `abstained` field is `Some(reason)` when the model cannot answer |
| `CoverageDiagnostics` / `coverage.notes` | The explainer section appended to every result noting what the model cannot see |
| `PackageSizeChecker` | Existing `ArchitectureChecker` that counts Go package lines; batch-only by design |
| `ArchitectureChecker` | Trait for whole-repo checks; config enforces `triggers: ["batch"]` only (config.rs:532) |
| `Checker` | Trait for per-file native checks; can run in hook mode with `triggers: ["PostToolUse"]` |
| `max_ref_sites` | Cap on file:line sites listed per symbol/edge; already exists on `SplitSimOpts` (default 20), not yet on CLI or symbol lists |
| `too_large_report` | Current stub in `go_package_focus.rs:632` that emits an empty informational when `> MAX_TYPE_NODES` |
| `MAX_TYPE_NODES` | Constant (60) beyond which the type-graph clustering in `go-package-focus` is skipped |
| `hotspot` | A file scored by `revisions × complexity` — `src/hotspots.rs` |
| `assign()` | The `split_sim/mod.rs` function that maps `PartitionSpec` files to `file_part`; currently abstains when any non-generated file is unassigned |
| Stem-match | Pairing `foo_test.go` to `foo.go` to infer the test file's part assignment |
| External test package | A `_test.go` file with `package foo_test` (not `package foo`); cycle-safe by design in Go |

---

## Pattern Decisions

### Gap 2 `--suggest`: Approach comparison

| Approach | Description | Decision |
|----------|-------------|----------|
| **Receiver-type clustering** (chosen) | Group `pkg.symbols` by `SymbolNode.parent` (receiver type) → dominant file → `PartitionSpec`. Each candidate passed through existing `run()` for feasibility. Up to 3 candidates. | Reuses `assign()` + `run()` exactly; no new data structures; degenerate-split detection is a cheap size check. |
| Community detection via import sub-graph | Treat cross-file calls as edges; union-find connected components as parts | Over-engineered for the typical 5-20 file package; `union_find.rs` is available but the edge data needed isn't pre-computed at this granularity. Rejected. |
| File-size-balanced binary split with receiver constraint | Two-part split maximizing size balance while keeping receiver types together | Only produces one candidate; doesn't satisfy AC-5's "at least one candidate." Could be a future v2. Rejected. |

### Gap 5 hook mode: Approach comparison

| Approach | Description | Decision |
|----------|-------------|----------|
| **New native `Checker` impl** (chosen) | A `GoPackageSizeHookChecker` struct implementing `Checker` (not `ArchitectureChecker`). On hook invocation for a `.go` file, reads siblings in the same directory, sums lines, compares to thresholds. | Only approach compatible with `triggers: ["PostToolUse"]` — config.rs:532 blocks any `ArchitectureChecker` from non-batch triggers. |
| Reuse `PackageSizeChecker` | Add `PostToolUse` trigger to existing checker | Structurally impossible: config.rs:532 hard-blocks this for all `ArchitectureChecker` impls. Rejected. |
| Shell command check in `.kibitzer/inspect.json` | Per-repo config calling a script | Doesn't ship out-of-the-box; requires per-project setup; misses the "default checks" intent. Rejected for the default catalog; remains valid as a customization pattern. |

**Naming note**: The features research (Option 1) described giving `go-package-size` a `Check` entry with `triggers: ["batch", "PostToolUse"]` backed by a native `Checker`. The plan implements this same concept (native `Checker` for hook mode), just with a separate check entry named `go-package-size-hook` to avoid the naming collision with the existing architecture checker — `whole_repo_check("go-package-size", "package-size")` is already registered in `default_checks()` for `PackageSizeChecker`. The constraint in `config.rs:532` applies only to `architecture_checker` checks, not to native `Checker` impls.

---

## Tech Debt Disposition

- `SplitSimOpts.max_ref_sites` has been defined since the start but never exposed on the CLI. Gap 4 pays this down.
- `too_large_report()` currently returns no actionable guidance, making `go-package-focus` a silent no-op for large packages. Gap 3 pays this down.
- `kibitzer --version` / `kibitzer version` is a standard CLI expectation; its absence is friction every time a user wants to file a bug report. Gap 7 pays this down.

---

## Migration Plan

N/A — no schema or data changes. All changes are additive to existing JSON output shapes (new fields in `SplitSimResult.parts`, new notes in `CoverageDiagnostics.notes`) or CLI-only additions.

---

## Observability Plan

- All seven gaps produce human-readable output changes only. No metrics, tracing, or structured logging additions are required.
- Gap 5's new checker emits findings via the standard `CheckResult` path, which the existing `hook_log.rs` already records.
- Backtest runs for Gaps 1, 2, 3, 5 provide the before/after numbers that serve as the "did the change work" evidence.

---

## Risk Control

| Risk | Likelihood | Mitigation |
|------|-----------|------------|
| Gap 1 auto-assign silently drops an external test package into the wrong part | Medium | Mandatory `coverage.notes` warning for external test packages (`package foo_test`); backtest required |
| Gap 2 `--suggest` cycles on a package with no dominant receiver type | Low | Degenerate-split guard: if all suggested candidates have only one non-empty part, emit a note and no suggestion |
| Gap 3 fallback `too_large_report` severity leaks `Advisory` via `check()` override | High (confirmed in research) | Gate the severity override in `check()` on `level == Advisory` only; unit test for `Informational` level preservation |
| Gap 5 fires multiple times on a multi-file save (e.g. `git checkout`) | Low | AC-16 is naturally satisfied: each PostToolUse event is one file; no cross-invocation state needed |
| Gap 7 version attribute conflict with existing `name`/`about` attributes | Low | clap 4 `#[command(version)]` is additive; no conflict |

---

## Unresolved Questions

None — all AC items have clear implementation paths from the research. The one borderline question (Gap 3: should a single-group fallback emit anything?) is resolved: a package whose files all share the same dominant receiver group gets no split suggestion (would not reduce complexity), only the existing `too_large_report` informational.

---

## Dependency Visualization

```
Phase 1 (no backtest required):
  Gap 7 (--version)        → standalone, src/main.rs only
  Gap 4 (cycle truncation) → src/split_sim/sections.rs only
  Gap 6 (hotspot --exclude)→ src/hotspots.rs + src/main.rs

Phase 2 (backtest required):
  Gap 1 (test auto-assign) → src/split_sim/mod.rs (assign fn)
                              depends on: Gap 4 complete (shares sections.rs)
  Gap 2 (--suggest)        → src/split_sim/mod.rs (new suggest fn)
                              src/main.rs (new --suggest flag)
                              depends on: Gap 1 (auto-assign must work first
                                          so suggest output is consistent)
  Gap 3 (large-pkg fallback)→ src/go_package_focus.rs (too_large_report)
                              src/config.rs (check() severity gate)
  Gap 5 (hook pkg-size)    → src/checkers/ (new GoPackageSizeHookChecker)
                              src/config.rs (wire into file_size_checks())
                              independent of Gaps 1/2/3
```

---

## Phase 1: Additive / Zero-backtest Gaps (4, 6, 7)

### Epic 1.1: CLI completeness

**Scope**: Gap 7 (`kibitzer --version`) and the `kibitzer version` subcommand.

#### Story 1.1.1 — `kibitzer --version` and `kibitzer version` (XS)

**Files**: `src/main.rs` (2 edits)

**Given** kibitzer 0.1.30 installed; **When** `kibitzer --version`; **Then** output = `kibitzer 0.1.30`, exit 0. Same for `kibitzer version`.

**Tasks**:

1. Add `version` to the `#[command(...)]` attribute at `src/main.rs:94`:
   ```
   #[command(name = "kibitzer", about = "Cross-language code/doc inspection", version)]
   ```
   This wires both `--version` and `-V` via clap's built-in handling. Output format: `kibitzer X.Y.Z` (clap default).

2. Add a `Version` variant to the `Command` enum (`src/main.rs:100-204`) with doc comment `/// Print the version and exit.`, matching the pattern of other zero-arg variants (`Hook`, `Status`). In the `match` arm, print `kibitzer {}`, `env!("CARGO_PKG_VERSION")` and return `ExitCode::SUCCESS`.

3. Add unit test `tests/version.rs` (or inline in `main.rs`): assert `kibitzer --version` output contains the crate version string from `CARGO_PKG_VERSION`.

**Acceptance check**: `cargo run -- --version` and `cargo run -- version` both print `kibitzer X.Y.Z`, exit 0.

---

### Epic 1.2: split-sim cycle output trimming

**Scope**: Gap 4 — apply the existing `max_ref_sites` cap to the `symbols` list on `CycleEdge`.

#### Story 1.2.1 — Cap symbol list on cycle edges (XS)

**Files**: `src/split_sim/sections.rs` (1 edit), `src/main.rs` (1 edit)

**Given** a cycle edge with 67 symbols; **When** `split-sim` runs with default options; **Then** the `symbols` field contains 20 entries and the text render reads `A -> B via Foo, Bar, … (+47 more)`.

**Tasks**:

1. In `src/split_sim/sections.rs`, locate the `CycleEdge` construction (lines ~75-88). The `sites` field already calls `capped(...)` with `max_sites`. Add the same call for `symbols`:
   ```rust
   symbols: capped(
       rs.iter().map(|r| r.symbol.clone()).collect::<BTreeSet<_>>().into_iter().collect(),
       max_sites,
   ),
   ```
   The `capped()` helper already exists in this file. `max_sites` is the same variable already in scope.

2. Expose `--max-ref-sites` on the CLI. In `src/main.rs`, add to the `SplitSim` variant:
   ```rust
   /// Maximum reference sites (and symbols) to list per cycle edge or surface entry.
   /// Default: 20.
   #[arg(long, default_value_t = 20)]
   max_ref_sites: usize,
   ```
   Pass it through to `SplitSimOpts { max_ref_sites }` instead of `SplitSimOpts::default()`. **Note on AC-11**: AC-11 in requirements.md states "at most 10 symbols"; the plan uses `max_ref_sites = 20` as the canonical default to keep symbol and site caps identical. This resolves the ambiguity in requirements in favor of the existing `SplitSimOpts` default (20). The effective cap is `max_ref_sites` regardless of the value; "10" in AC-11 was an initial estimate, not a hardcoded constant.

3. Add unit test: construct a `CycleEdge` with 25 symbols via the sections builder, assert `symbols.len() == 20`.

4. Update `src/mcp.rs`'s `SplitSimRequest` struct (or its handler) to accept an optional `max_ref_sites: Option<usize>` field. When present, use it in the `SplitSimOpts` construction; default to 20 when absent. This ensures the MCP `split_sim` tool surface respects the same cap as the CLI.

**Acceptance check**: `cargo test split_sim` passes; manually verify JSON output with a known large-cycle package shows truncated symbols.

---

### Epic 1.3: hotspots exclusion flags

**Scope**: Gap 6 — `architecture hotspots --exclude-tests` and `--exclude-glob <pattern>`.

#### Story 1.3.1 — Hotspot test/glob exclusion flags (XS)

**Files**: `src/hotspots.rs` (2 edits), `src/main.rs` (1 edit)

**Given** a repo where `service_test.go` has churn × complexity score 500; **When** `architecture hotspots --exclude-tests`; **Then** `service_test.go` does not appear in results.

**Tasks**:

1. Add `exclude_tests: bool` and `exclude_globs: Vec<String>` parameters to the `analyze` function signature in `src/hotspots.rs`. In `score_file()` (or the equivalent filter point), skip a file if `exclude_tests && path ends with _test.go`.

2. For glob exclusion, call `crate::glob::matches_scope(rel_path, &[glob_pattern])` for each glob in `exclude_globs`. Skip files where any glob matches. No new crate needed — `glob.rs` is already used elsewhere.

3. In `src/main.rs`, add to the `Hotspots` variant:
   ```rust
   /// Exclude _test.go files from the report.
   #[arg(long)]
   exclude_tests: bool,
   /// Exclude files matching this glob pattern (repeat for multiple patterns).
   #[arg(long = "exclude-glob")]
   exclude_globs: Vec<String>,
   ```
   Wire through to `analyze(path, limit, top, exclude_tests, exclude_globs)`. **Empty-result state**: When all files are excluded (e.g. a repo with only `_test.go` files), `analyze()` returns an empty `Vec<Hotspot>`. The existing output path prints nothing (zero rows), which is the correct behavior — same as running on an empty repo. No special message is needed; callers can check the count. Document this in the unit test: "empty exclusion result emits no output lines."

   **Malformed glob**: If `--exclude-glob <pattern>` contains an invalid pattern (e.g. unmatched `[`), `glob::matches_scope` returns `false` (does not panic). No special error handling is needed; a malformed pattern silently excludes nothing. Note this in CLI help text: "Invalid patterns are ignored."

4. Update `docs/go-package-focus.md` with a note that `architecture hotspots --exclude-tests` is available (one sentence, no new section needed).

5. Unit test: create a hotspot list including a `_test.go` entry; assert `--exclude-tests` removes it; assert a matching glob also removes it.

**Acceptance check**: `cargo test hotspot` passes; `cargo run -- architecture hotspots --exclude-tests` omits `_test.go` files.

---

## Phase 2 Prerequisite: Establish Backtest Baselines

**Gate**: Before writing any Phase 2 code, run the following baseline measurements and record the results in the PR or in `project_plans/go-tooling-ux-gaps/implementation/baselines.md`:

1. **Gap 1 baseline**: `kibitzer check backtest split-sim` on the existing Claude Code session transcripts — record the count of `ABSTAINED` results specifically caused by unassigned `_test.go` files. This is the "before" number the post-implementation backtest compares against. Without a pre-implementation baseline the before count cannot be verified.

2. **Gap 2 baseline**: For 3-5 large Go packages from the corpus, record whether `architecture split-sim` currently produces any output for them (most will abstain or fail — this is the before state for the `--suggest` mode).

3. **Gap 3 baseline**: For packages above `MAX_TYPE_NODES` in the 5 public backtest repos, record the current output (expected: `informational: package too large to cluster`). Count of packages affected = the denominator for the < 10% false-positive rate target.

**Rationale**: The plan's backtest requirements state "before/after numbers" but Phase 2 stories only specify the after-step. Without a gated before-measurement, the before number will be estimated or reconstructed post-implementation, making the backtest metric unverifiable.

---

## Phase 2: Backtest-required Gaps (1, 2, 3, 5)

### Epic 2.1: split-sim robustness

**Scope**: Gaps 1 (test auto-assign) and 2 (`--suggest` mode).

#### Story 2.1.1 — Auto-assign `_test.go` files in split-sim (S)

**Files**: `src/split_sim/mod.rs` (1 edit in `assign()`), unit tests

**Given** a package with files `a.go`, `a_test.go`, `b.go`, `b_test.go`; partition `--partition core=a.go --partition helpers=b.go`; **When** split-sim runs; **Then** `a_test.go` is assigned to `core`, `b_test.go` is assigned to `helpers`, the result is not abstained, and `result.parts["core"]` contains both `a.go` and `a_test.go`.

**Tasks**:

1. In `assign()` (`src/split_sim/mod.rs:216`), after the loop that builds `file_part` from explicit specs (line ~276), add an auto-assign pass before the `unassigned` check:

   ```rust
   // Auto-assign _test.go files whose non-test counterpart was explicitly assigned.
   let auto_assignable: Vec<String> = unassigned
       .iter()
       .filter(|f| f.ends_with("_test.go"))
       .filter_map(|f| {
           let stem = f.strip_suffix("_test.go").unwrap();
           let source = format!("{stem}.go");
           file_part.get(&source).map(|part| (f.clone(), part.clone()))
       })
       .collect::<Vec<_>>();
   for (test_file, part) in auto_assignable {
       // Note external test packages in coverage.notes (cycle-safe but reader should know).
       file_part.insert(test_file, part);
   }
   ```
   After this pass, re-derive `unassigned`. Any `_test.go` with no matching source file falls into the lexically first part and gets a `coverage.notes` entry: `"_test.go file <name> has no matching source file; assigned to <first_part>."`. **⚠️ Pre-mortem P1 (external test packages):** For every auto-assigned file whose `package` declaration is `package foo_test` (external test), ALSO emit a mandatory `coverage.notes` warning: `"external test file <name> imports the full package; after split it will only import <part> — verify test imports compile before executing this split."` This warning is required by AC-3 and must appear in the acceptance check.

2. Update the `unassigned` check: if the remaining unassigned files are ALL `_test.go` with no matching source (orphans already handled above), do not return `Err`; instead assign each to the lexically first part name and push a `coverage.notes` note. Use distinct note text for the two orphan sub-cases:
   - If `stem + ".go"` is NOT in `pkg_files`: note = `"<name>: source file not found in package; auto-assigned to <first_part>"`
   - If `stem + ".go"` IS in `pkg_files` but not in `file_part`: note = `"<name>: source file <stem>.go not assigned to any part; auto-assigned to <first_part> — assign <stem>.go explicitly to avoid this"`

3. AC-2 (explicit override): explicit `--partition foo=a_test.go` already works because `file_part` is built before the auto-assign pass; the auto-assign only touches files not yet in `file_part`.

4. Unit tests:
   - Stem-match: `a.go → core`, `a_test.go` auto-assigned to `core`.
   - Orphan: `orphan_test.go` with no `orphan.go` → assigned to lexically first part, `coverage.notes` contains the warning.
   - Explicit override: `--partition helpers=a_test.go` with `a.go` in `core` → `a_test.go` stays in `helpers`.
   - AC-4: partition with all non-test files assigned and several unassigned `_test.go` → no abstain.

5. **Backtest**: run `kibitzer check backtest gap1-test-autoassign` against Claude Code session transcripts after implementation. Record before (abstain count on packages with test files) vs. after (auto-assign count, orphan note count) in a comment on this PR.

**Acceptance check**: `cargo test split_sim` passes; backtest numbers recorded; `coverage.notes` includes the external-test import warning for every `package foo_test` file auto-assigned.

---

#### Story 2.1.2 — `split-sim --suggest` mode (M)

**Files**: `src/split_sim/mod.rs` (new `suggest()` fn), `src/main.rs` (new `--suggest` flag + branch), `src/split_sim/sections.rs` (render support)

**Given** a package where `server.go` and `server_test.go` define methods on `Server`, and `client.go` defines methods on `Client`; **When** `architecture split-sim --suggest mypkg`; **Then** output includes at least one candidate partition keeping `Server` and `Client` receiver types together, echoes `--partition server=server.go,server_test.go --partition client=client.go` syntax, and includes a feasibility block for each candidate.

**Tasks**:

1. Add `pub fn suggest(model: &ArchModel, package: &str) -> Result<Vec<PartitionSpec>, String>` in `src/split_sim/mod.rs`. Algorithm:
   - Retrieve `pkg.symbols`; group by `SymbolNode.parent` (receiver type, or `""` for package-level functions).
   - For each receiver type, find the dominant file (most symbols in that type).
   - Group receiver types by dominant file → one part per dominant file.
   - Collapse if fewer than 2 non-empty parts → return an `Err` with a note ("no dominant receiver-type split found; package may be cohesive").
   - Return up to 3 candidates: receiver-type split, alphabetical binary split (fallback for receiver-type degenerate), and (if applicable) test/non-test split. Each is a `Vec<PartitionSpec>`.

2. In `src/main.rs`, add `--suggest` as an optional flag to `SplitSim` variant. When set, `--partition` is not required (make it `required = false`). In the match arm, branch: if `suggest` → call `suggest()`, print each candidate with its feasibility block; if `partitions.is_empty()` and not `suggest` → clap error "one of --partition or --suggest is required".

3. AC-7: each candidate is passed through `run()` to produce a `SplitSimResult` for its feasibility pre-check. **Output ordering** (pre-mortem P2 requirement): each candidate block MUST lead with its feasibility verdict line (`FEASIBLE: ...` or `NOT FEASIBLE: BLOCKER: ...`) BEFORE the `--partition` flags. Users read the first line first; burying a BLOCKER below copy-pasteable flags causes them to act on a broken partition. Format per candidate:
   ```
   --- candidate 1 (receiver-type split) ---
   FEASIBLE: no hard blockers, no production cycles
   --partition handlers=handler.go,handler_test.go \
   --partition store=store.go,store_impl.go
   ```
   Add an integration test that asserts the word `FEASIBLE` or `BLOCKER` appears on the first non-empty line of each candidate block in the text output.

4. Unit tests:
   - Degenerate package (all symbols in one receiver type) → returns note, no candidates.
   - Two-receiver package → at least one candidate returned.
   - Suggested partition is valid input to `run()` without abstaining (integration test).

5. **Backtest**: run `kibitzer check backtest gap2-suggest` on 3-5 large Go packages from the corpus (`kubernetes/kubernetes`, `stapler-squad`). Record: candidate count per package, blocker rate on suggested partitions, false-positive rate (packages that got a useless single-part candidate). Target: ≥ 1 valid multi-part candidate per non-trivial package.

**Acceptance check**: `cargo test split_sim` passes; `architecture split-sim --suggest <pkg>` produces at least one `--partition`-formatted candidate with a feasibility block; backtest numbers recorded.

---

### Epic 2.2: go-package-focus large-package fallback

**Scope**: Gap 3 — replace the empty `too_large_report()` stub with a file-level grouping report.

#### Story 2.2.1 — File-level fallback for `> MAX_TYPE_NODES` packages (M)

**Files**: `src/go_package_focus.rs` (replace `too_large_report()`), `src/config.rs` (gate severity override), `docs/go-package-focus.md` (one-sentence note)

**Given** a package with 90 type nodes (above the 60-node cap) where `server.go` and `handler.go` both define methods on types in `server.go`, and `client.go` has only self-contained types; **When** `go-package-focus` runs; **Then** the informational report groups files by shared receiver types and suggests `server.go + handler.go` as one cluster, `client.go` as another, without promoting severity to `Advisory`.

**Tasks**:

1. Replace the body of `too_large_report()` in `src/go_package_focus.rs:632`. The new implementation:
   - Builds a `BTreeMap<PathBuf, Vec<&SymbolNode>>` over `model.packages[package].symbols`, keyed by `symbol.file`.
   - Groups files by dominant receiver type: for each file, the receiver type with the most symbols in that file is its "signature type"; files sharing a signature type (or one that appears as a dependency within the package) form a cluster.
   - If fewer than 2 clusters, return the original empty-informational (no split to suggest).
   - Otherwise, return an informational `PackageFocusReport` whose message lists the clusters: `"large package (N type nodes > MAX_TYPE_NODES); file-level grouping suggests N clusters: [cluster1: file1.go, file2.go] [cluster2: file3.go]"`.
   - Severity: `Informational` (unchanged from current stub).

2. Gate the severity override in `check()`. The existing code unconditionally overrides `Level::Informational` to `Advisory` when the check fires. **Note**: bind `let level = report.level;` BEFORE `report.anchor.take()` (which mutably borrows `report`), then use `level` in the severity gate condition. Add a guard: `if level != Level::Informational { /* existing override */ }`. This ensures the fallback report always stays informational as required by AC-8/AC-10. **⚠️ Landing blocker (pre-mortem P1):** A named unit test `severity_gate_does_not_upgrade_informational` MUST pass before this story merges — it must assert that `check()` returns a `Severity::Informational` finding (not `Advisory`) when `too_large_report()` fires. Without this test the borrow-ordering bug (omitting the `let level` binding) silently promotes all large-package results to `Advisory`.

3. Add one sentence to `docs/go-package-focus.md` under the existing "Limitations" or "Large packages" section: "When a package exceeds `MAX_TYPE_NODES`, `go-package-focus` emits a file-level grouping report instead of skipping entirely; see Gap 3 in the changelog."

4. Unit tests:
   - Package with 2 receiver types across 3 files → 2 clusters reported.
   - Package with all symbols in one receiver type → no split suggestion (falls through to original empty-informational).
   - Severity of fallback report is `Informational`, not `Advisory`.

5. **Backtest**: run `kibitzer check native go-package-focus <file>` on each file in the 5 backtest repos' largest packages (by type-node count). Record: packages above cap that now produce a cluster report vs. the previous empty-informational. False-positive rate target: < 10% single-cluster (no-suggestion) packages.

**Acceptance check**: `cargo test go_package_focus` passes; on a large package the informational message contains cluster groupings; backtest numbers recorded.

---

### Epic 2.3: go-package-size hook mode

**Scope**: Gap 5 — a new native `Checker` that fires in hook mode and reports package-level size.

#### Story 2.3.1 — `go-package-size` native hook checker (M)

**Files**: `src/checkers/go_package_size_hook.rs` (new file), `src/checkers/mod.rs` (register), `src/config.rs` (`file_size_checks()` wiring), `docs/go-package-focus.md` (brief note)

**Given** a 2,500-line Go package saved via PostToolUse hook; **When** the hook fires for `service.go` in that package; **Then** kibitzer emits a `go-package-size-hook` finding at `Informational` level on `service.go`, reporting the package total and suggesting a split.

**Tasks**:

1. Create `src/checkers/go_package_size_hook.rs`. Implement the `Checker` trait:
   - `name()`: `"go-package-size-hook"`.
   - `triggers()`: `vec!["PostToolUse"]` — hook mode only (batch is covered by `PackageSizeChecker`).
   - `check(file, source, config)`:
     - If `file` does not end with `.go` or is a `_test.go`, return `vec![]` (avoid double-counting; `PackageSizeChecker` handles test files correctly in batch).
     - Determine the package directory: `file.parent()`.
     - Read all `.go` files in that directory (excluding generated files via the existing `is_generated()` helper from `checkers::file_size`). Sum lines.
     - Thresholds from config (via `CheckConfig.params` JSON field, keys `lines` and `files`; defaults: `lines = 2000`, `files = 20`). If either threshold exceeded, emit one finding at `Informational` level on `file` line 1: `"package <name> has <N> lines across <M> files (threshold: lines=<L>, files=<F>)"`.
   - AC-16 is naturally satisfied: each PostToolUse invocation processes one file; no cross-invocation state.

2. Register in `src/checkers/mod.rs` alongside other file-level checkers.

3. Wire into `src/config.rs`'s `file_size_checks()` function. The check uses `triggers: ["PostToolUse"]`; `default_checks()` already chains `file_size_checks()`. Use the name `"go-package-size-hook"` (not `"go-package-size"`) to avoid the collision with the existing architecture checker `PackageSizeChecker`, which is already registered as `whole_repo_check("go-package-size", "package-size")` in `default_checks()`.

4. AC-15: document `.kibitzer/inspect.json` override syntax in `docs/go-package-focus.md`. Thresholds are passed via the `options` key (not `params`) — per the `Check` struct at `src/config.rs:92`:
   ```json
   { "name": "go-package-size-hook", "options": { "lines": 3000, "files": 30 } }
   ```
   The checker reads thresholds via `config.options["lines"]` / `config.options["files"]` with defaults of 2000 / 20. Using `params` instead of `options` will silently run at defaults.

5. Unit tests:
   - Package with 2,100 lines → finding emitted.
   - Package with 1,500 lines → no finding.
   - `_test.go` file → no finding (test files are skipped at the file level).
   - Config override: `lines = 3000` → no finding at 2,100 lines.

6. **Backtest**: run `kibitzer check backtest gap5-pkg-size-hook` against Claude Code session transcripts (the hook fires on every `.go` save). Record: false-positive rate on sub-threshold packages; true-positive rate on packages that also trigger the batch `PackageSizeChecker`. Target: false-positive rate < 5%.

**Acceptance check**: `cargo test go_package_size_hook` passes; `cargo run -- hook` with a synthetic PostToolUse event for a large package emits the finding; backtest numbers recorded.

---

## Sizing Summary

| Epic | Stories | Tasks | Size | Backtest? |
|------|---------|-------|------|-----------|
| 1.1 CLI completeness (Gap 7) | 1 | 3 | XS | No |
| 1.2 Cycle truncation (Gap 4) | 1 | 3 | XS | No |
| 1.3 Hotspot exclusion (Gap 6) | 1 | 5 | XS | No |
| 2.1 split-sim robustness (Gaps 1+2) | 2 | 10 | S + M | Yes (both) |
| 2.2 large-pkg fallback (Gap 3) | 1 | 5 | M | Yes |
| 2.3 hook pkg-size (Gap 5) | 1 | 6 | M | Yes |
| **Total** | **7** | **32** | | 4 backtests |

## Recommended Implementation Order

1. Gap 7 (--version) — 15 min, zero risk, establishes `kibitzer version` for all subsequent manual testing.
2. Gap 4 (cycle truncation) — 20 min, single-file edit, clean up output for Gap 1/2 manual verification.
3. Gap 6 (hotspot exclusion) — 30 min, additive only.
4. Gap 1 (test auto-assign) — requires backtest; implement + backtest before Gap 2.
5. Gap 2 (--suggest) — depends on Gap 1 being stable; requires backtest.
6. Gap 3 (large-pkg fallback) — independent of Gaps 1/2; can run in parallel.
7. Gap 5 (hook pkg-size) — independent; run in parallel with Gap 3.
