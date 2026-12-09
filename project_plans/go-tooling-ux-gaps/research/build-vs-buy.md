# Build vs. Buy: go-tooling-ux-gaps

Examined: `Cargo.toml`, `src/glob.rs`, `src/union_find.rs`, `src/hook.rs`,
`src/architecture_checks.rs`, `src/hotspots.rs`, `src/go_package_focus.rs`,
`src/split_sim/mod.rs`, `src/main.rs`.

---

## Summary table

| Gap | Verdict | Rationale |
|-----|---------|-----------|
| 1 — auto-assign `_test.go` | Build | String manipulation + BTreeMap lookup; no library needed |
| 2 — `--suggest` receiver-aware grouping | Build | BTreeMap grouping over ArchModel symbol data; not complex enough for a graph library |
| 3 — `go-package-focus` file-level fallback | Build | Reuse existing `union_find.rs`; petgraph not in Cargo.toml |
| 4 — cycle truncation + `--max-ref-sites` | Build | `SplitSimOpts.max_ref_sites` already exists; thread it through CLI |
| 5 — `go-package-size` check in hook mode | Build | Extend existing `PackageSizeChecker`; dedup needs new per-package session state |
| 6 — `--exclude-tests` / `--exclude-glob` | Build using existing `glob.rs` | In-house `matches_scope()` already handles `**/*.pb.go`; no `globset` crate needed |
| 7 — `kibitzer --version` | Buy (clap built-in) | Single `#[command(version)]` attribute; `kibitzer version` subcommand is a ~5-line addition |

---

## Per-gap analysis

### Gap 1 — Auto-assign `_test.go` to split-sim parts

**Verdict: build.**

The logic is: for each unassigned `_test.go` file, strip the `_test.go` suffix to get `foo.go`, look up which part owns `foo.go` in the existing `BTreeMap<String, usize>` assignment map, and assign the test file to the same part. No library required. AC-3 (no matching source file) adds a note to `coverage.notes`, which is an existing `Vec<String>` on `CoverageDiagnostics`.

### Gap 2 — `split-sim --suggest` receiver-aware grouping

**Verdict: build.**

No graph library is in `Cargo.toml` — `petgraph` is absent. The existing
`ArchModel` already carries `SymbolNode` entries tagged by kind (including
method/receiver relationships), so grouping files by dominant receiver type
is straightforward: iterate `model.packages[package].symbols`, bucket each
method into its receiver type's group, then map each type group back to the
files that define it. The result is a `Vec<PartitionSpec>` (the same type
`split-sim` already accepts). For AC-7 the suggestion pipeline calls the
existing `split_sim::run()` on each candidate, which is a pure function.

The heuristic is a single-pass BTreeMap accumulation, not a graph algorithm.
A `petgraph` dependency would be over-engineering here.

### Gap 3 — `go-package-focus` file-level fallback for packages > `MAX_TYPE_NODES`

**Verdict: build; reuse `union_find.rs`.**

The existing `src/union_find.rs` provides union-find over a dense index space,
already used by `LcomChecker`. A file-level cohesion fallback needs: (a) build
a file×file co-assignment matrix from receiver-type overlap, (b) union-find
files that share a dominant receiver type. The module is small (46 lines) and
has no library dependencies. `petgraph` is not in `Cargo.toml` and adding it
for this use case is not warranted — the graph here is at most a few dozen
nodes (file count in a package).

AC-9 (make `MAX_TYPE_NODES` configurable) requires adding a field to the
`ArchitectureConfig` and `.kibitzer/inspect.json` schema — a pure build task,
no external crate.

### Gap 4 — Cycle output truncation + `--max-ref-sites` CLI flag

**Verdict: build; `SplitSimOpts.max_ref_sites` already exists.**

`SplitSimOpts` (`src/split_sim/mod.rs:34`) already has a `max_ref_sites: usize`
field (default 20) that caps site listings. It is not currently exposed as a
CLI flag. The work is:
1. Add `#[arg(long, default_value_t = 20)]` for `--max-ref-sites` in the
   `architecture split-sim` subcommand parser in `src/main.rs`.
2. Apply a parallel `max_symbols_per_edge` cap to the cycle-edge `symbols`
   field in `src/split_sim/cycles.rs`.

No new crate or algorithm is needed.

### Gap 5 — `go-package-size` check in hook mode

**Verdict: build.**

There is already a `PackageSizeChecker` in `src/architecture_checks.rs` (line
319) that implements `ArchitectureChecker` (the import-graph–based trait). It
runs in batch mode via `architecture run`, not as a default hook check.

The new `go-package-size` check for hook mode needs a different integration
path: register in `config::default_checks()` as a native per-file checker, like
`go-file-size`. For AC-16 (fire at most once per package per hook invocation),
`src/hook.rs` dedupes by `tool_use_id` (one tool call), not by package name.
Package-level dedup requires a small piece of new session state: a
`HashSet<String>` of already-reported packages, populated during a single
`kibitzer hook` run. This is new logic with no existing hook to reuse, but it
is straightforward — roughly 20 lines in the hook dispatch path.

The existing `PackageSizeChecker::check()` already handles generated-file
exclusion and line counting from `graph.file_packages`, so the measurement
logic can be adapted directly.

### Gap 6 — `architecture hotspots --exclude-tests` and `--exclude-glob`

**Verdict: build, using existing `glob.rs`.**

`src/glob.rs` exports `matches_scope(rel_path, scopes)` which supports:
- `**/*.pb.go` (double-star prefix)
- `!vendor/**` (negation)
- Exact directory scopes

Confirmed by reading `glob.rs` lines 42–53 and its test suite (lines 56–105).
The `globset` and `ignore` crates are **not** in `Cargo.toml`.

The hotspots `analyze()` function in `src/hotspots.rs` already has a
`.go`-extension filter and a generated-file filter per file. Adding
`--exclude-tests` is a one-line `ends_with("_test.go")` guard.
`--exclude-glob` passes the pattern through `matches_scope()` against the
repo-root-relative path already in the loop.

The clap flags are two additional `#[arg(long)]` entries on the
`GoAction::Hotspots` subcommand.

### Gap 7 — `kibitzer --version`

**Verdict: buy (clap built-in).**

The `Cli` struct in `src/main.rs` (line 93) currently has:

```rust
#[command(name = "kibitzer", about = "Cross-language code/doc inspection")]
struct Cli { … }
```

Adding `version` to the `#[command(…)]` attribute is all that is needed for
`kibitzer --version`:

```rust
#[command(name = "kibitzer", version, about = "Cross-language code/doc inspection")]
```

clap reads `CARGO_PKG_VERSION` at compile time — no extra build script or crate
needed. AC-20 and AC-22 are satisfied by this single attribute addition.

For AC-21 (`kibitzer version` subcommand), a minimal `Version` variant in the
`Command` enum with a ~3-line handler printing `env!("CARGO_PKG_VERSION")` is
the smallest addition. No custom version-output library is needed.

There is no reason to build custom version output: the clap built-in format
(`kibitzer 0.1.30`) is already machine-parseable (matches AC-22).

---

## Dependency audit

| Crate | In `Cargo.toml`? | Needed for these gaps? |
|-------|-----------------|------------------------|
| `petgraph` | No | No — `union_find.rs` and BTreeMap suffice for Gaps 2/3 |
| `globset` | No | No — `src/glob.rs` covers all needed patterns |
| `ignore` | No | No |

No new crate additions are required for any of the seven gaps.
