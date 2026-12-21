# Requirements: go-tooling-ux-gaps

## Source
Backlog item: "Go tooling: small usability gaps in split-sim, package-focus, hotspots and hook mode"

Filed by an AI agent (Claude Code) while running `go package-focus`, `architecture split-sim`, and `architecture hotspots` on a large Go monorepo (~11k non-test lines, 28 non-test files, 29 test files, 112 type nodes).

---

## Problem Statement

Seven small but concrete usability gaps were found during real usage. None is a blocker, but each creates unnecessary friction: users either receive no output where actionable output is possible, or receive output that is hard to act on.

---

## Gaps and Acceptance Criteria

### Gap 1 — `split-sim` abstains when test files are not explicitly listed

**Observed:** The first run returned `ABSTAINED: files not assigned to any part` and listed 29 `_test.go` files. The user had to explicitly list all test files in the partition to proceed.

**Desired:** `split-sim` should auto-assign `foo_test.go` to whichever part contains `foo.go`. An explicit `--partition` assignment still wins.

**AC-1:** When a `_test.go` file is not listed in any partition, `split-sim` auto-assigns it to the part that contains its non-test counterpart `foo.go`. The assignment is reflected in the `parts` field of the output.

**AC-2:** An explicit `--partition` assignment for a `_test.go` file overrides the auto-assignment.

**AC-3:** A `_test.go` file with no matching source file (e.g. `foo_integration_test.go` with no `foo.go`) is noted in `coverage.notes` rather than causing an abstain.

**AC-4:** `split-sim` does not abstain solely due to unassigned `_test.go` files when all non-test source files are assigned.

---

### Gap 2 — `split-sim` has no `--suggest` / receiver-aware grouping mode

**Observed:** `split-sim` only validates a user-supplied partition; it cannot propose one. The dominant blocker in the real run was `method_separated_from_receiver_type`, which a receiver-aware grouping would have avoided.

**Desired:** A `--suggest` (or `--by-receiver`) mode that groups files by receiver type (methods and their receiver type together), separating workflow code from helper code.

**AC-5:** `architecture split-sim --suggest <package>` (or `--by-receiver`) produces at least one candidate partition grouped by dominant receiver type, without requiring a `--partition` flag.

**AC-6:** The suggested partition avoids `method_separated_from_receiver_type` blockers by keeping each receiver type with its methods in the same part.

**AC-7:** The output of `--suggest` includes a feasibility pre-check for each candidate (runs the same cycle/blocker analysis as a user-supplied partition).

---

### Gap 3 — `go-package-focus` gives no guidance for packages above the 60-node cap

**Observed:** Two packages returned `informational: package too large to cluster (112 type nodes > 60)` with no component suggestions. These are the packages that most need split advice.

**Desired:** Add a file-level fallback (e.g. file co-assignment clustering) for packages above `MAX_TYPE_NODES`, or make the threshold configurable.

**AC-8:** Packages above `MAX_TYPE_NODES` receive a file-level fallback report (grouping files by shared receiver types or import cohesion) rather than an empty informational message.

**AC-9 (alternative):** The `MAX_TYPE_NODES` cap is configurable via `.kibitzer/inspect.json` or a CLI flag, with the current value (60) as the default.

**AC-10:** The fallback or configurable behavior is documented in `docs/go-package-focus.md`.

---

### Gap 4 — `split-sim` cycle output is very long (>1,000 chars per edge)

**Observed:** Each cycle edge printed every symbol on one line, making the output hard to scan.

**Desired:** A summary mode that prints counts per edge plus the top N symbols, with the full list behind `--verbose` or `--max-ref-sites`.

**AC-11:** By default, each cycle edge prints at most 10 symbols plus a `(+N more)` count when truncated.

**AC-12:** A `--max-ref-sites N` flag (already defined in `SplitSimOpts`) is threaded through the CLI so users can increase or disable the cap.

**AC-13:** The existing `max_ref_sites` limit in `SplitSimOpts` (default 20) already caps site listings; the cycle edge symbol list is similarly capped to `max_ref_sites` or a separate configurable limit.

---

### Gap 5 — No package-level size check in hook mode

**Observed:** The PostToolUse hook runs `go-file-size` and `file-complexity` per file, but nothing flags a package growing past a size limit.

**Desired:** A configurable `go-package-size` check that fires in hook mode when a package exceeds a threshold (lines, files, or type-node count).

**AC-14:** A new `go-package-size` check is registered in `config::default_checks()` and runs in hook mode when a `.go` file is saved.

**AC-15:** The check is configurable via `.kibitzer/inspect.json`: `lines`, `files`, and `type_nodes` thresholds are independently settable.

**AC-16:** The check fires at most once per package per hook invocation (not once per file saved in that package).

---

### Gap 6 — `hotspots` mixes test files with source files

**Observed:** Two of the top 15 hotspot results were `_test.go` files.

**Desired:** Add `--exclude-tests` flag to exclude `_test.go` files; ideally also an `--exclude-glob` for generated files or other patterns.

**AC-17:** `architecture hotspots --exclude-tests` excludes `_test.go` files from the results.

**AC-18:** `architecture hotspots --exclude-glob <pattern>` excludes files matching the glob from the results (e.g. `**/*.pb.go` for protobuf-generated files).

**AC-19:** When `--exclude-tests` is omitted, behavior is unchanged (test files are included, same as today).

---

### Gap 7 — `kibitzer --version` is rejected

**Observed:** `kibitzer --version` returns `unexpected argument '--version'`. This makes it hard to verify which binary a hook is running.

**Desired:** `kibitzer --version` prints the current version and exits 0.

**AC-20:** `kibitzer --version` prints the version string from `Cargo.toml` and exits 0.

**AC-21:** `kibitzer version` (subcommand form) also works and prints the same output, for scripting compatibility.

**AC-22:** The version output is machine-parseable (e.g. `kibitzer 0.4.2`).

---

## Out of Scope

- Splitting items into separate GitHub issues (the filer offered this; a single project plan covering all 7 items is preferred for now).
- Language support beyond Go for items 1–6.
- Full automatic split-sim execution with code rewriting (Gap 2 is suggest-only, not apply).
