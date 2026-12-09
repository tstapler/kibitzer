# UX Research: go-tooling-ux-gaps

Sources consulted: `src/split_sim/mod.rs` (lines 481–558, render_text; lines 216–295, assign),
`src/hook_footer.rs` (advisory_footer pattern), `src/go_package_focus.rs` (coverage.notes),
`src/hotspots.rs`, `src/glob.rs`, `src/config.rs` (lines 719–755, 775–788, 1016–1042),
`src/main.rs` (Cli, ArchitectureAction, GoAction enums), `src/split_sim/tests.rs`
(coverage.notes assertions), `project_plans/go-tooling-ux-gaps/requirements.md`.

---

## Gap 1 — auto-assign test files

### How coverage.notes surfaces today

In `render_text()` (`src/split_sim/mod.rs:554–556`), every entry in `coverage.notes` is emitted as
`note: {n}` on its own line, after the main body. This is the established channel for
diagnostics that are not blockers — things the user should know but that do not block the split.

Existing notes follow a terse, lowercase, sentence-fragment style:

```
note: Shared-state detection is syntactic …
note: 3 unexported symbols were pruned from the model …
```

### Silent vs. echoed auto-assignment

Auto-assignment should be **silent by default**: printing 29 auto-assignment confirmations for a
real-world package with many test files would drown the output. The parts field of the JSON/text
output already reflects the final assignment, so a user can verify it there.

The exception is a `_test.go` with no source counterpart (AC-3): emit a single `coverage.notes`
entry per orphan file, e.g. `note: foo_integration_test.go has no source counterpart and was
left unassigned`. This follows the existing note style and avoids the abstain that currently
makes the tool unusable.

### Comparable UX: `go test ./...`

`go test ./...` treats `_test.go` files as first-class: it compiles and runs them, never
mentions them in output, and never abstains because they exist. The parallel for split-sim:
treat test files as participants to be assigned, not as obstacles to report.

### Message for a matched-but-no-source case

The clearest message puts the filename first (what the user named) before the diagnosis:

> `note: bar_integration_test.go: no matching bar.go found; could not auto-assign — list it
> explicitly in a --partition to include it`

Keeps the existing period-terminated sentence style and echoes the `--partition` flag name so
the user knows exactly what to do.

---

## Gap 2 — `--suggest` output format and depth

### Output format: echo the `--partition` syntax

The existing `--partition NAME=file1.go,file2.go` flag is the natural input format for the user.
`--suggest` output should produce one or more ready-to-paste `--partition` lines, e.g.:

```
suggested partition (receiver-type grouping):
  --partition handlers=handler.go,handler_helpers.go \
  --partition store=store.go,store_impl.go,store_test.go

feasibility: FEASIBLE: no hard blockers, no production cycles
```

This lets the user copy-paste the suggestion directly into the next invocation.

### How many candidates: top-3 with ranking

One candidate is cleaner to read; three candidates allow the user to pick a split that fits
their naming intent. The go-package-focus check already computes components (the natural source
of grouping candidates), and each component cluster is an independent candidate. Recommended:
emit up to 3 candidates, ranked by feasibility (FEASIBLE first, then fewest hard blockers),
each with its own inline feasibility pre-check result — same FEASIBLE/NOT FEASIBLE line that
`render_text()` already emits for user-supplied partitions. This follows the existing pattern
from `render_text()` lines 489–497 verbatim.

### Should `--suggest` include feasibility pre-check results?

Yes. The existing `render_text()` structure for a user-supplied partition is:

```
split-sim <package>
FEASIBLE / NOT FEASIBLE
BLOCKER: … / WARNING: …
must export (N):
  …
reverse deps (distinct packages): …
note: …
```

Each suggested candidate should emit the same block so the user can compare candidates
side-by-side without running split-sim again. This reuses 100% of the existing render path —
`--suggest` becomes a wrapper that generates N partition specs and calls
`split_sim::run()` + `render_text()` for each.

---

## Gap 4 — cycle verbosity

### Current rendering

`render_text()` lines 505–507:
```rust
let _ = writeln!(s, "  {} -> {} via {}", e.from, e.to, e.symbols.join(", "));
```

No truncation. A real run produced 1,000+ chars per edge line.

### Comparable tools

- **`go build`**: reports a cycle as a one-line "import cycle not allowed" with the package
  names; never lists symbols.
- **`golangci-lint` (cyclop/depguard)**: truncates long chains with `...` after a fixed number
  of elements. The exact cutoff varies by linter but is typically 5–10 items.
- **kibitzer hook footer**: sheds parts in `TRIM_ORDER` and uses `Rules: foo, bar, ...` for the
  rule list truncation (`src/hook_footer.rs:259`), not `(+N more)`.

### Recommended format

Align with the requirements' proposed `A -> B via Foo, Bar (+47 more)`:

```
  A -> B via Foo, Bar (+47 more)
```

This is clearer than `...` because the user knows exactly how many symbols were omitted.
The cap of 10 (AC-11) matches the cycle edge symbol list. Use the existing `max_ref_sites`
field (default 20) as the ceiling for the symbol list as well, keeping a single tuneable.

### Existing conventions in kibitzer output

The `SplitSimOpts.max_ref_sites = 20` field already governs site truncation per symbol/edge
(`src/split_sim/mod.rs:34–42`). The cycle edge symbol list should use the same value so users
only need to know one flag (`--max-ref-sites`) to increase verbosity. The existing AC-12 wires
`--max-ref-sites` through the CLI; the cycle edge cap follows automatically.

---

## Gap 6 — hotspots exclusion flags

### Should `--exclude-tests` be the default?

No. AC-19 explicitly requires unchanged behavior when the flag is omitted. This matches the
`git log --no-merges` pattern: exclusion is opt-in, not opt-out. Users who want test hotspots
(a legitimate use case — a test file that changes constantly alongside a complex class is signal,
not noise) should not have to opt back in.

### Comparable patterns users know

- `git log --no-merges` — boolean opt-in exclusion flag, off by default.
- `find . -not -name '*_test.go'` — glob-based exclusion.
- `golangci-lint exclude-rules` — glob/pattern exclusions in config.

### Glob syntax

Use kibitzer's in-house `glob.rs` `matches_scope()` for `--exclude-glob`. The function already
handles `**`, `*`, `?`, and `!`-prefixed negative patterns. This is the same mechanism used by
the `scope` field on every `Check` in `default_checks()`, so the syntax is already documented
and familiar to kibitzer users who have written `.kibitzer/inspect.json`.

Recommended flag signature:
```
--exclude-tests          Exclude _test.go files from results
--exclude-glob <pattern> Exclude files matching this glob (repeatable;
                         same **-syntax as .kibitzer/inspect.json scope)
```

The two flags compose: `--exclude-tests` is shorthand for
`--exclude-glob '**/*_test.go'`, so it can be implemented as sugar over the same code path.

---

## Gap 7 — `--version`

### Flag vs. subcommand: discoverability in a hook context

A hook calling `kibitzer` to verify the binary version does it inline:

```bash
kibitzer --version 2>/dev/null | head -1
```

`kibitzer --version` (flag form) is the POSIX convention and is what users type first. The
subcommand form (`kibitzer version`) is a secondary convenience for scripts that want to match
against subcommand-structured output. Requirements AC-20 through AC-22 call for both.

### Implementation: clap 4 auto-generates the flag

Adding `version = env!("CARGO_PKG_VERSION")` to the `#[command]` attribute (`src/main.rs:94`)
makes clap 4 auto-generate `--version`/`-V` without any match arm. A `Version` variant in
`Command` handles the subcommand form:

```rust
/// Print the version and exit.
Version,
```

Dispatch: `Command::Version => { println!("kibitzer {}", env!("CARGO_PKG_VERSION")); }`.

### Build metadata

AC-22 says output must be machine-parseable and uses `kibitzer 0.4.2` as the example. No build
metadata (commit SHA, build date) is needed for the initial implementation. The plain
`kibitzer {semver}` format parses unambiguously with `awk '{print $2}'` or a semver library.
Build metadata can be added later by embedding `CARGO_PKG_VERSION` with a `+<sha>` suffix if
needed; the base format stays stable.

---

## Gap 5 — `go-package-size` in hook mode (cooldown UX)

### Current situation

`go-package-size` is registered as `whole_repo_check("go-package-size", "package-size")`
(`src/config.rs:1019`), backed by `PackageSizeChecker` in `src/architecture_checks.rs:319`.
It runs batch-only — no PostToolUse hook. AC-14 wants a hook-mode counterpart.

### Why a hook version is noisy

A package with 50 files, saved one at a time, would fire the check 50 times per session for
the same finding. The `hook_log.rs` daemon-note system already solves an analogous problem
(rate-limit to once per hour per distinct note kind). AC-16 says "at most once per package per
hook invocation" — meaning per-file trigger, not per-session. This is already satisfiable
because a native `Checker` impl receives one file per invocation; the checker can count lines
in the saved file's directory on disk (not the full model) and fire at most one finding.

### Recommended cooldown design

**Within a single hook invocation (PostToolUse for one file save):** fire at most once per
package. Since each PostToolUse hook call receives exactly one file, this means the native
checker simply checks whether the file being saved belongs to a package that already exceeded
the threshold. No cross-invocation state is needed; each hook call is independent.

**Advisory-only framing:** like all other hook-mode findings, the finding is advisory. The user
can suppress it with `// kibitzer:ignore go-package-size -- intentionally large` at the package
doc comment, using the standard inline-ignore mechanism.

**Threshold UX:** AC-15 says `lines`, `files`, and `type_nodes` thresholds are configurable via
`.kibitzer/inspect.json`. The hook-mode checker can use the `lines` and `files` thresholds
(countable from disk without an architecture model) but not `type_nodes` (which requires a
full model build). Document this limitation in the check's finding message: "type_nodes
threshold not checked in hook mode; run `kibitzer check architecture go-package-size .` for
full analysis."

---

## Summary table

| Gap | Surface | Key UX decision |
|-----|---------|-----------------|
| 1 (auto-assign tests) | `coverage.notes` / `parts` JSON | Silent assignment; orphan files emit a single `note:` per file |
| 2 (--suggest) | CLI flag + text output | Echo `--partition` syntax; up to 3 candidates; include full feasibility block per candidate |
| 4 (cycle verbosity) | text output | `A -> B via Foo, Bar (+N more)`; cap = `max_ref_sites` (default 20, same as site cap) |
| 6 (hotspots exclusions) | CLI flags | `--exclude-tests` opt-in; `--exclude-glob` uses existing `glob.rs` `matches_scope` syntax |
| 7 (--version) | CLI | `#[command(version)]` for `--version`/`-V`; `Version` subcommand variant for `kibitzer version`; no build metadata initially |
| 5 (hook cooldown) | PostToolUse hook output | Fire at most once per package per invocation (natural since each call is one file); disk-countable thresholds only in hook mode |
