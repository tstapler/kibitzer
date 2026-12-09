# go-tooling-ux-gaps: Feature & Edge-Case Research

Investigated 2026-12-08. All code citations point to `src/` relative to the worktree root.

---

## Gap 1 — `split-sim` auto-assigns `foo_test.go`

### Current behavior

`assign()` (`src/split_sim/mod.rs:216–294`) builds `pkg_files` from `pkg.files` in the ArchModel.
Test files are included in that set. If the caller's partition specs don't cover every file in
`pkg_files`, line 281 returns an error: "files not assigned to any part: …". There is no
special-case for `_test.go` files; they must be explicitly listed or the whole invocation
errors.

### Proposed fix

Auto-assign any `_test.go` not covered by a partition spec to the part that contains the
corresponding source file (stem stripped of `_test`), falling back to the first part if no
matching source file is found.

### Edge cases

| Scenario | Root cause | Recommended behavior |
|---|---|---|
| `suite_test.go`, `helpers_test.go`, `testmain_test.go` | No matching stem (`suite.go` absent) | Fall back to the lexically first part that holds at least one non-test file, or the first part overall if the package is test-only. |
| `foo_test.go` where `package foo_test` (external test package) | Detected by `scan.external_test` in `src/split_sim/scan.rs:FileScan`; already tracked per file | Same stem-matching rule applies. External test packages import the package under test, so they can never introduce production import cycles — the cycle detector in `src/split_sim/cycles.rs` already tags `test_only: true` for such edges (via `refs::is_test_file` and `Ref::external_test`). Auto-assignment to any part is safe; stem-match is still the clearest heuristic. |
| Stem matches multiple parts (e.g. if `foo.go` appears twice) | Already blocked: `assign()` returns `"{file} is assigned to both {prev} and …"` before we reach the auto-assign logic | No new case; test file inherits whichever part owns the stem. |
| `internal_test.go` with multiple non-test stems in the same part | Multiple valid receivers | Assign to the part whose files include any stem match; if multiple parts tie, fall back to first part. Document in output as a coverage note. |
| Package is entirely `_test.go` files (integration test package modeled separately) | `go_symbols()` in `go_package_focus.rs:166` already filters test files via `is_test_path()` | `split-sim` doesn't use `go_symbols`; it works from `pkg.files`. An all-test package should likely abstain with a clear reason ("all files are test files; no production split candidate"). |

### Implementation notes

- `refs::is_test_file()` (`src/split_sim/refs.rs:19`) already does `file.ends_with("_test.go")` —
  reuse this, don't duplicate.
- The stem is `file.strip_suffix("_test.go").unwrap() + ".go"`. Normalize with `resolve_file()`
  before the lookup.
- Add a `Blocker` with severity `Warning` (not `Hard`) for every auto-assigned test file so the
  caller sees what happened — same pattern as `generated_file_in_partition`.

---

## Gap 2 — `split-sim --suggest` / receiver-aware grouping

### No existing implementation

There is no `--suggest` mode anywhere in `src/split_sim/`. The closest analog is
`go_package_focus.rs`'s `TypeGraph::build()` (line 253), which performs union-find over types
grouped by shared call/field/embedding edges. That graph is already computed per package.

### Receiver-aware grouping heuristics

| File profile | Heuristic | Confidence |
|---|---|---|
| File defines exactly one receiver type (`Foo`) and all its methods | Assign to the part named after `Foo` | High |
| File defines multiple receiver types from different union-find components | Report as "ambiguous"; user must split the file first or accept it in one part | Medium |
| File contains only free functions | Group by which component those functions are most strongly connected to (call-edge count); tie-break to first component | Low — same uncertainty as today's unresolved edges |
| File contains only `var`/`const`/`init()` | Likely shared state; block the split (already a blocker via `scan::FileScan.init_line` and `scan::FileScan.values`) | Automatic blocker |

### Open question: source of truth

`TypeGraph` is built from `ArchModel` and lives in `go_package_focus.rs`. `split-sim` doesn't
currently use it. Two options:
1. Re-build a lightweight receiver index from `pkg.symbols` (kind `Method`, field `parent`) inside
   `split_sim/mod.rs` — no new dependency on `go_package_focus`.
2. Export `TypeGraph::build` and call it from `run_with_sources` — code reuse but couples the two
   modules.

Option 1 is lower risk for a first version; Option 2 would be needed if we want --suggest to also
detect disconnected components (the full package-focus logic).

---

## Gap 3 — `go-package-focus` fallback for packages > 60 type nodes

### Current behavior

`analyze_package()` (`go_package_focus.rs:177`) returns `too_large_report()` (line 632) when
`graph.type_count() > MAX_TYPE_NODES` (60). The report is `Informational` with no components
and `hypothesis: "package too large to cluster (N type nodes > 60)"`.

### Why MAX_TYPE_NODES = 60 exists

Comment at line 36: "Provisional thresholds; `docs/go-package-focus.md` ("Threshold decisions")
records why." The cap is a performance/quality guard — union-find over 60+ types with many
cross-edges tends to yield a single giant component, producing noise.

### Alternative fallback approaches

| Approach | Evidence quality | Implementation cost |
|---|---|---|
| **File-level cohesion clustering**: count resolved cross-file call edges within the package; group files with the fewest cuts (a minimum-cut / community-detection pass on `model.call_edges` restricted to the package) | Good — exploits the same call graph already in `ArchModel` | Medium. Requires a small graph partition algorithm operating on files rather than type-nodes. |
| **Dominant-receiver grouping** (see Gap 2): map each file to its most common receiver type; group by that | Moderate — ignores free functions and cross-type calls | Low — reuses Gap 2 heuristic |
| **Directory-based grouping**: Go large packages that already use subdirectory layout (e.g. `net/http/internal`) can be detected via `pkg.files` path segments | Very low for packages that haven't started splitting; useful only as a naming hint | Trivial |
| **Import-graph-based grouping**: treat files as nodes, draw edges for `import` dependencies inferred from symbol use; run community detection | Moderate — import edges are coarser than call edges | Medium — `model.import_edges` is package-level, not file-level |

**Recommended first step**: file-level cohesion clustering from `model.call_edges`. Restrict edges
to those whose `from` and `to` symbol IDs both belong to the target package; derive the file for
each symbol via `pkg.symbols`; build a file-to-file adjacency map; output the two or three densest
clusters. Gate on a minimum inter-cluster cut size to suppress noise.

---

## Gap 4 — `split-sim` cycle edge verbosity / `--max-ref-sites`

### Current state

`SplitSimOpts` (`src/split_sim/mod.rs:33`) already has `max_ref_sites: usize` defaulting to 20.
The CLI `SplitSim` variant in `src/main.rs:371–383` does **not** expose `--max-ref-sites`. The
MCP tool (`src/mcp.rs`) would also need to surface it.

### Work required

Add `#[arg(long, default_value_t = 20)] max_ref_sites: usize` to the `SplitSim` variant and
pass it through `SplitSimOpts`. Plumb it to the MCP tool's JSON schema
(`schemars::JsonSchema` on `SplitSimOpts`).

No logic changes needed — the cap is already respected inside `run_with_sources`.

---

## Gap 5 — `go-package-size` in hook mode with configurable thresholds

### Current state

`config.rs:1019` registers `go-package-size` as a `whole_repo_check("go-package-size", "package-size")`.
`whole_repo_check()` (line 742) sets `triggers: vec!["batch".to_string()]` — batch-only, never hook
mode.

`PackageSizeChecker` (`src/architecture_checks.rs:319`) uses a single hardcoded threshold:
`MAX_PACKAGE_LINES = 2000` (line 317). It fires **once per package** (not per file), emitting a
single message with the total line count.

### Hook mode design

A hook fires per changed file, not per package. Options:
1. Keep the check batch-only but add it to hook triggers too: re-run the full package sum whenever
   any `.go` file in that package changes. This is the simplest approach — no new per-file check
   needed.
2. Add a separate native per-file check that estimates whether the **file being saved** pushes its
   package over the threshold (by keeping a cached per-package running total). Harder to keep
   consistent.

**Recommendation**: Option 1. Add `"hook"` to the trigger list in `whole_repo_check()` or give
`go-package-size` its own `Check` entry with both triggers. The check already reads files from
disk, which is acceptable in hook mode for a package-scoped advisory.

### Configurable thresholds

Three proposed dimensions: `lines`, `files`, `type_nodes`.

- `lines`: already implemented via `MAX_PACKAGE_LINES`. Expose via `ArchitectureConfig` or a
  per-check `options` map (the `Check.options` field exists but is currently unused for this check).
- `files`: add a file-count threshold alongside the line count. `pkg.files.len()` is available
  without reading file contents.
- `type_nodes`: requires an `ArchModel` (not just `ImportGraph`). `PackageSizeChecker::check`
  currently takes `_model: Option<&ArchModel>` — already plumbed, just unused. Enable when
  `model.is_some()`.

### Interaction with existing checks

- `go-file-size` fires per file when a single file is too large (batch + hook, native).
  `go-package-size` fires when the package total is too large. They're complementary.
- `file-complexity` fires on cyclomatic complexity per file, not package size.
- Risk of double-reporting: a package of many oversized files will fire both `go-file-size` (per
  file) and `go-package-size` (per package). That's intentional — they diagnose different problems.

---

## Gap 6 — `architecture hotspots --exclude-tests` and `--exclude-glob`

### Current behavior

`score_file()` (`src/hotspots.rs:102–131`) skips:
1. Non-`.go` files (line 103)
2. Files outside `scope` after canonicalization (lines 106–108)
3. Generated files (line 111: `is_generated(&source)`)
4. Files with zero complexity (line 121)

Test files (`_test.go`) are **not** currently excluded. `is_test_file()` from
`src/checkers/mod.rs:61` is not called here.

### Generated-file detection (for --exclude-glob context)

`is_generated()` (`src/checkers/file_size.rs:29`) looks for `// Code generated ... DO NOT EDIT.`
in the first 60 lines. It is content-based, not name-based.

Generated Go files common in real codebases:
- `*.pb.go` (protobuf) — always has the generated-code header
- `*_gen.go`, `*_generated.go` (mockery, wire, stringer, etc.) — usually have the header
- `zz_generated_*.go` (controller-gen for Kubernetes CRDs) — has the header
- `mock_*.go` (testify mock generation) — has the header

All of these are caught by the existing content-based `is_generated()` scan. A glob-based
`--exclude-glob` would let users exclude by name pattern for generators that don't emit the
standard header.

### Implementation notes for `--exclude-tests`

Add a boolean flag to the `Hotspots` CLI variant and pass it into `score_file()` via a new
parameter or by extending `AnalyzeOpts`. Inside `score_file()`, after the generated-file check,
call `is_test_file(&full_path)` and return `None` if the flag is set.

`is_test_file` in `src/checkers/mod.rs:61` checks both directory components (`test/`, `tests/`,
etc.) and the `_test.go` suffix — appropriate for hotspot analysis.

### Implementation notes for `--exclude-glob`

The glob crate is already a dependency (`src/glob.rs` wraps it). A `--exclude-glob` flag takes
one or more patterns; `score_file()` checks the repo-root-relative `file` string against each
before scoring. Keep glob matching against the repo-root-relative path (what `git log` emits), not
the absolute path, so patterns like `vendor/**` work naturally.

---

## Gap 7 — `kibitzer --version`

### Current state

`src/main.rs:94`:
```
#[command(name = "kibitzer", about = "Cross-language code/doc inspection")]
struct Cli { ... }
```

No `version` attribute. `clap`'s derive macro requires an explicit `version` attribute or
`#[command(version)]` (which reads `CARGO_PKG_VERSION` at compile time) to enable `--version`.

### Fix

Add `#[command(name = "kibitzer", about = "...", version)]` to `struct Cli`. This compiles
`env!("CARGO_PKG_VERSION")` in and wires both `-V` and `--version`. No runtime logic needed.

Current version: `0.1.30` (from `Cargo.toml:10`).

---

## Cross-cutting concerns

### Test-file identity: two definitions in play

`src/split_sim/refs.rs:19` has its own `is_test_file` (checks only `_test.go` suffix).
`src/checkers/mod.rs:61` has the broader one (suffix + directory components).

For Gap 1 (auto-assign) and Gap 2 (--suggest), the narrow definition is correct: Go test files
are always `*_test.go`, never identified by directory alone. For Gap 6 (hotspots), the broad
definition is appropriate since non-Go test suites live in `tests/` dirs.

### Hook mode and architecture checks

Adding hook triggers to `go-package-size` (Gap 5) means the check will run against an
`ImportGraph` built from just the changed file's context, not the full project. The existing
`PackageSizeChecker::check` reads files from disk at check time, so it will still see the full
package — the `ImportGraph` only needs to tell it which package the changed file belongs to.
Confirm this path works before shipping: hook mode's `graph.file_packages` must include the
changed file's package entry.
