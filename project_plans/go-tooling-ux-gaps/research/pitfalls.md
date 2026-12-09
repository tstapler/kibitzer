# Pitfalls and Risks: go-tooling-ux-gaps

Sources verified against the codebase at HEAD (5627e8a). All file/line references are
repo-relative.

---

## Gap 1 — `split-sim` auto-assignment of test files

### How the abstain path actually fires

`src/split_sim/mod.rs:251-290`: `assign()` builds `pkg_files` from `pkg.files`, which
includes all files the ArchModel found in the package — including every `_test.go`. Any
file in `pkg_files` that is not in `file_part` after the loop triggers the error at
line 282: `"files not assigned to any part: ..."`. Auto-assignment must intercept this
path before the error is returned.

### External test packages (`package foo_test`)

A `_test.go` file that uses `package foo_test` (not `package foo`) is an external test
package. It imports the whole original package from outside. The ArchModel's `Ref` struct
(`src/split_sim/refs.rs:37`) already carries `external_test: bool`, and
`src/split_sim/sections.rs:31` excludes `external_test` refs from cycle detection with the
comment "imports the package under test, so it can never close an import cycle."

Auto-assigning `foo_external_test.go` to the part containing `foo.go` is therefore cycle-safe.

After the split, however, the external test file will import *only* its assigned part,
losing access to symbols in the other parts. Split-sim cannot model the resulting compile
failures — it treats each part as a new package and does not check whether external test
imports remain complete. The `coverage.notes` field (AC-3) is the right place to surface
this risk.

### Orphan test files (no matching source file)

A file like `helpers_test.go` with no `helpers.go` has no "home" under the receiver-match
heuristic. AC-3 says to note it in `coverage.notes` rather than abstaining. This is correct,
but the implementation must decide: does the orphan get auto-assigned to a default part
(e.g., the first part alphabetically, or the largest part), or is it left unassigned and
only noted? Leaving it unassigned violates AC-4 if the user expects the simulation to
proceed. Assigning it arbitrarily could produce a misleading result. The safest contract:
assign orphan test files to the lexicographically first part and add a note naming the file
and explaining the assignment.

### Backtest required

This changes the abstain path: a partition that previously returned `ABSTAINED` with
unassigned `_test.go` files will now proceed to full simulation. Any check on the existing
backtest corpus that exercised this path will produce different output. Per CLAUDE.md
("Backtest every functional change"), this MUST be backtested with
`kibitzer check backtest split-sim` before landing.

---

## Gap 2 — `split-sim --suggest` / receiver-aware grouping

### Suggested partition may still fail

AC-7 requires the output to include a feasibility pre-check. Users will naturally assume
that a `--suggest` output is a valid partition. If the feasibility check shows cycles or
blockers, the output must make this unmistakably clear — a "here is a suggested split (but
it doesn't work)" result is worse UX than no suggestion. The output format should lead with
the feasibility verdict, not bury it.

### Free-function pile

Receiver-type grouping places each method file with its receiver type's file. Free functions
(no receiver) have no natural home. If there are many free functions, they will all end up
in a single overflow part, making that part oversized and defeating the purpose of the
grouping. The heuristic must decide: group free functions by their call graph proximity to
receiver types, or assign them to whichever part they have the most references to. Neither
is correct in all cases; the coverage notes must flag how free functions were placed.

### Symbol data already exists, file data does not

The `method_blockers` function in `src/split_sim/sections.rs:235-270` already iterates
over `pkg.symbols` to find methods and their `parent` receiver type, so the receiver-type
grouping heuristic can reuse this traversal. What the ArchModel does NOT provide is a
direct "which file is the primary file for type T" index — it must be derived by scanning
`pkg.symbols` and grouping by `symbol.parent`. A receiver type whose methods span several
files (a common Go idiom) will produce multiple candidate "home files" for that type,
requiring a tie-breaking rule.

### Number of candidate partitions

Producing N candidate partitions where N > 3 creates decision paralysis. The output should
produce exactly one partition per grouping strategy (e.g., one "by dominant receiver") and
label it clearly. If the heuristic yields degenerate splits (all files in one part,
or more parts than the minimum 2), it should not emit a suggestion at all — emit a note
explaining why no suggestion is available instead.

### Backtest required

New code path producing new output on packages that did not previously emit anything. Run
against the real-world corpus (`docs/backtest-repos.md`) and the session-transcript
backtest before landing.

---

## Gap 3 — `go-package-focus` file-level fallback for large packages

### Severity must stay informational

`src/go_package_focus.rs:632-646`: `too_large_report()` already calls
`PackageFocusReport::informational(...)`, which sets `level: Level::Informational`. The
`check()` method at line 138 overrides severity to `Severity::Advisory` unconditionally
for all reports, regardless of `level`. A new fallback must preserve the `Informational`
distinction at the `Level` layer, and the severity override in `check()` must be gated on
`level == Level::Advisory` to avoid promoting informational fallback results to advisory.
Getting this wrong silently changes the signal for the caller (MCP, CLI output, hook mode).

### Large package may be intentionally cohesive

The `MAX_TYPE_NODES = 60` threshold (line 36) exists precisely because the type-graph
algorithm does not scale above that bound, not because every package above 60 nodes is
poorly focused. File-level clustering (grouping by shared receiver types or import
co-assignment across files) is a weaker signal than graph-component separation. A large
cohesive package — one where every file shares the same dominant type — will generate a
"you should split this" suggestion that is a false positive. The fallback should produce
a suggestion only when file-level clustering yields at least two groups with a minimum
file count per group (analogous to `MIN_TYPES_PER_COMPONENT` for the graph path).

### Fallback precision vs. graph precision

File-level clustering will have a higher false-positive rate than the reference-graph path.
A backtest against the corpus is mandatory here — the before state (empty informational)
and after state (populated informational or advisory) must both be measured. Without a
baseline, it is impossible to tell if the fallback fires on packages that shouldn't be
flagged.

### Backtest required

The `too_large_report()` path currently emits an empty-components informational. Any change
to that output (adding a fallback) produces different output for every large package in the
corpus. Per CLAUDE.md, this MUST be backtested.

---

## Gap 4 — Cycle edge symbol truncation + `--max-ref-sites` CLI flag

### Symbols are currently uncapped; sites are already capped

`src/split_sim/sections.rs:80-86`: The `symbols` field of a `CycleEdge` is built from a
`BTreeSet<_>` with no truncation — only `sites` goes through `capped()` (line 86). The
`max_ref_sites` opt (the existing `SplitSimOpts::max_ref_sites = 20`) already caps site
listings but has no effect on the symbol list. The fix needs to add a parallel cap on
symbols, either reusing `max_ref_sites` for both (simplest, cleanest) or introducing a
separate `max_symbols_per_edge` option (adds complexity with little gain).

### Zero-means-unlimited convention must be documented

If `--max-ref-sites 0` is meant to disable the cap, it must be documented explicitly in the
CLI help text and in the `SplitSimOpts` struct's doc comment. Without a convention, a user
passing `0` expecting "unlimited" and getting "show nothing" is a silent data loss.

### Flag already in `SplitSimOpts` but not in the CLI

`SplitSimOpts::max_ref_sites` is defined (line 35) and used in `run()`/`run_with_sources()`
(line 442), but `main.rs`'s `SplitSim` subcommand has no corresponding `--max-ref-sites`
argument and always passes `SplitSimOpts::default()`. Threading the flag through is an
additive CLI change with no effect on the existing default path.

### No backtest required

This gap adds a new flag and applies an existing cap to a previously uncapped field. The
default behavior (`max_ref_sites = 20`, symbols uncapped) is preserved until the flag is
passed. The existing `max_ref_sites` behavior does not change. No backtest is required.

---

## Gap 5 — `go-package-size` in hook mode

### Architecture checkers cannot run in hook mode — this is enforced

`src/config.rs:532-540` and `whole_repo_check()` at line 742-755: `whole_repo_check()`
creates a check with `triggers: vec!["batch".to_string()]`. The config validator explicitly
rejects any `architecture_checker` check with a non-`batch` trigger. The existing
`PackageSizeChecker` (defined in `src/architecture_checks.rs:319`) implements
`ArchitectureChecker`, which requires an `ImportGraph` — a whole-repo artifact that is not
available in hook mode.

This means implementing AC-14 (hook mode) and AC-15 (configurable thresholds) requires a
*new* native checker implementation that reads the package's files from disk per-save, not
a reuse of `PackageSizeChecker`. The existing `PackageSizeChecker` can remain as the batch
variant; a new native checker handles hook mode. The two must share threshold logic or
drift apart.

### AC-16 (once per package) is not implementable with the current hook dedup mechanism

`src/hook.rs:176-183`: `crate::dedup::claim(tool_use_id)` deduplicates by `tool_use_id`
to prevent double-firing when two hook registrations match the same tool call. It is NOT
a package-level dedup: if the user saves `a.go` and then `b.go` in the same package within
one session, two separate `tool_use_id` values arrive and both pass the dedup gate. The
hook architecture has no package-level state between invocations.

Implementing AC-16 requires either:
- A per-session on-disk or in-memory cache keyed by `(package, session_id)` that tracks
  whether the check has already fired for this package in the current session, or
- A debounce / time-window approach (fire only if N seconds have elapsed since the last
  firing for this package), or
- Accepting that the check fires once per file save (not once per package) and softening
  AC-16 to a documentation note rather than a strict contract.

Option one introduces new state management that does not exist elsewhere in the codebase.
Option two introduces timer/clock dependencies that add complexity and test fragility.
Option three is the simplest path that ships something useful: emit the check on every
`.go` file save in the package, and note in the docs that the finding will repeat per-file
until the package is below threshold.

### Backtest required

A new hook-mode native checker fires on every `.go` save in an over-threshold package.
Backtest against the session-transcript corpus to verify false-positive rate before landing.

---

## Gap 6 — `hotspots --exclude-tests` and `--exclude-glob`

### `--exclude-tests` is a path-string filter — straightforward but glob.rs must be checked

`src/hotspots.rs:103`: `score_file()` already gates on `file.ends_with(".go")`. Adding
`if exclude_tests && file.ends_with("_test.go") { return None; }` is minimal. No behavior
change to the existing path.

`--exclude-glob` requires a glob matcher. `src/glob.rs` exists and should be verified as
supporting the patterns users will pass (e.g., `**/*.pb.go`). If `glob.rs`'s patterns
differ from shell-glob semantics, the CLI help text must call this out.

### Neither flag changes existing behavior

Both flags are off by default (AC-19: when `--exclude-tests` is omitted, behavior is
unchanged). No backtest required.

---

## Gap 7 — `kibitzer --version`

### One-line fix, no behavioral change

`src/main.rs:93-98`: The `Cli` struct uses `#[command(name = "kibitzer", about = "...")]`
but has no `version` or `propagate_version` attribute. Clap reads the version from
`Cargo.toml`'s `[package].version` automatically when `#[command(version)]` is added.
This is a one-line attribute addition.

### `version` subcommand (AC-21) requires a new `Command` variant

Adding `Command::Version` requires a new arm in the `Command` enum and a handler in the
match block in `main()`. It must print the same string as `--version` for consistency.
Clap's built-in `--version` output format is `kibitzer X.Y.Z` (satisfying AC-22); the
subcommand handler must match this exactly.

### No backtest required

Purely additive; no existing check behavior changes.

---

## Backtest summary

| Gap | Backtest required | Reason |
|-----|------------------|--------|
| 1 — test file auto-assign | Yes | Changes the abstain path; previously-abstaining partitions now proceed |
| 2 — `--suggest` mode | Yes | New code path; new output on packages with no prior output |
| 3 — large-package fallback | Yes | Changes `too_large_report()` output from empty to populated |
| 4 — cycle truncation + `--max-ref-sites` | No | Additive flag; default behavior unchanged |
| 5 — `go-package-size` hook mode | Yes | New native checker; must measure false-positive rate |
| 6 — `--exclude-tests` / `--exclude-glob` | No | Additive flags; default behavior unchanged |
| 7 — `kibitzer --version` | No | Additive attribute; no check behavior changes |
