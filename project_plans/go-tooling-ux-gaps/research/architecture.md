# Research: Architecture — go-tooling-ux-gaps

**Date**: 2026-12-08

## Prior work this builds on

- `project_plans/pkg-split-sim/research/architecture.md` — split-sim's ArchModel integration, Tarjan cycle detection, private-symbol scope, coverage diagnostics. Not re-derived here.
- `project_plans/go-package-focus/research/architecture.md` — `fan_in_out` bug, ArchModelChecker trait, TypeGraph, extract_class vs. go-package-focus distinction, ArchFinding shape. Not re-derived here.

---

## Gap 1: Auto-assign `_test.go` files in `assign()`

**Location**: `src/split_sim/mod.rs:216-295`

`assign()` builds `pkg_files: BTreeSet<String>` (line 251-255) from `pkg.files`, which includes `*_test.go` files. The unassigned check (lines 277-290) returns a hard error listing every unassigned file — including test files. Users must therefore explicitly name every `*_test.go` in their partition specs.

**Where the auto-assign logic goes**: between line 276 (end of the `for spec in specs` loop) and line 277 (the `let unassigned` computation). The natural insert point is:

```rust
// Auto-assign _test.go files to the same part as their production counterpart.
for f in &pkg_files {
    if !f.ends_with("_test.go") || file_part.contains_key(f) {
        continue;
    }
    // foo_test.go -> foo.go  (strip the _test suffix before the extension)
    let stem = &f[..f.len() - "_test.go".len()];
    let prod = format!("{stem}.go");
    if let Some(part) = file_part.get(&prod) {
        file_part.insert(f.clone(), part.clone());
    }
    // If the production file is itself unassigned or absent, fall through to the
    // unassigned check — the error message already names the file.
}
```

**Data available**: `pkg_files` contains the normalized paths (produced by `norm(&model.repo_root, f)` at line 253). The strip is a string suffix transform: `foo_test.go` → `foo.go`. No model walk is required; the BTreeSet lookup is O(log n).

**Edge case**: external test files (`package foo_test`) have no production counterpart in the same directory if the production file isn't in the partition. These fall through naturally to the unassigned error — correct behavior, since the user chose not to include them.

---

## Gap 2: `split-sim --suggest` receiver-aware grouping

**Location**: new entry point in `src/split_sim/mod.rs`; does not modify `run()` or `assign()`.

The `ArchModel` has `SymbolNode.parent: Option<String>` which carries the receiver type name for methods, `None` for free functions. `PackageNode.symbols: Vec<SymbolNode>` with `SymbolNode.file: PathBuf` gives per-file symbol membership.

**Heuristic**: a "receiver-dominant file" is one where the plurality of symbols share the same `parent`. Group files by their dominant receiver type, then propose one part per group.

**Suggested function signature**:

```rust
pub fn suggest(
    model: &ArchModel,
    package: &str,
) -> Result<Vec<PartitionSpec>, String>
```

**Algorithm sketch**:
1. Get `pkg = model.packages.get(package)`.
2. For each file `f` in `pkg.files` (filtered to non-test), collect `pkg.symbols` where `s.file == f` → group by `s.parent` → find the dominant receiver type (most symbols).
3. Group files by their dominant receiver type. Free-function-heavy files (`parent.is_none()`) go into a separate `"util"` part or are attached to the type they most frequently call (via `model.call_edges`).
4. Return one `PartitionSpec` per group: `name` = dominant type (or `"util"`), `files` = the grouped files.

This is a heuristic, not a formal split — the caller should pipe the output through `run()` to validate it. The function returns `Vec<PartitionSpec>` which is the same input type `run()` accepts.

**No new structs needed**: reuses `PartitionSpec` from `src/split_sim/mod.rs:27`.

---

## Gap 3: `too_large_report()` file-level fallback

**Location**: `src/go_package_focus.rs:632-646`

Currently returns a single-line `PackageFocusReport::informational` with the message "clustering skipped, so no evidence for or against a split" when `graph.type_count() > MAX_TYPE_NODES` (60).

**What data is available**: `pkg.symbols: Vec<SymbolNode>` (via `PackageNode.symbols`), where `SymbolNode.file: PathBuf` and `SymbolNode.parent: Option<String>`. `pkg.files: Vec<PathBuf>` lists the package's files.

**File-level grouping approach**: replace the stub with a file-grouped fallback that emits one cluster per non-test file:

```rust
fn too_large_report(model: &ArchModel, pkg: &PackageNode, graph: &TypeGraph) -> PackageFocusReport {
    // Group symbols by file, exclude test files.
    let mut by_file: BTreeMap<&Path, Vec<&SymbolNode>> = BTreeMap::new();
    for s in &pkg.symbols {
        if !is_test_path(model, &s.file) {
            by_file.entry(&s.file).or_default().push(s);
        }
    }
    // ... emit one responsibility cluster per file, using parent-grouped symbol names
}
```

Each file-level cluster includes:
- The file path as the responsibility label
- `symbols`: all `SymbolNode.id`s in that file, grouped by `SymbolNode.parent` (receiver type) first
- No cross-boundary call or import data (the TypeGraph was too large to build); the message notes this

The `PackageFocusReport` struct (from go_package_focus.rs) already carries a `Vec<Cluster>` (from the prior architecture research); the file-level fallback populates the same field, just with coarser grouping.

**Message to surface**: change the advisory from "clustering skipped" to "package too large to cluster (N type nodes > 60); showing file-level grouping — treat these as rough responsibility zones, not validated clusters."

---

## Gap 4: Cycle edge symbol truncation

**Root cause**: `src/split_sim/mod.rs:506` renders cycle edges with no cap on the symbols list:

```rust
let _ = writeln!(s, "  {} -> {} via {}", e.from, e.to, e.symbols.join(", "));
```

`CycleEdge.symbols: Vec<String>` (`src/split_sim/mod.rs:56`) is built in `src/split_sim/sections.rs:80-85` by collecting all symbols crossing the edge into a `BTreeSet` and converting to `Vec`. No truncation. The parallel `sites` field IS capped via `capped(rs.iter().map(|r| site(r)).collect(), max_sites)` at `sections.rs:86`.

**Fix location**: `src/split_sim/sections.rs`, same point where `sites` is capped. `max_sites` is passed down from `SplitSimOpts.max_ref_sites` (default 20). Apply the same `capped()` call to symbols:

```rust
symbols: capped(
    rs.iter().map(|r| r.symbol.clone()).collect::<BTreeSet<_>>().into_iter().collect(),
    max_sites,
),
```

No changes to `CycleEdge`'s struct shape or the render path in `mod.rs`. The cap produces a `Vec<String>` where the last element is `"… N more"` when truncated — consistent with what `capped()` already emits for sites.

**Alternative**: a separate `MAX_SYMBOLS_PER_EDGE` constant distinct from `max_ref_sites`. Given the two fields serve the same usability goal (preventing wall-of-text output), sharing `max_ref_sites` is simpler and correct.

---

## Gap 5: `go-package-size` arch check in hook mode

**Current state**: `whole_repo_check("go-package-size", "package-size")` in `file_size_checks()` at `src/config.rs:1019`. `whole_repo_check()` hardcodes `triggers: vec!["batch".to_string()]` (config.rs:750). The underlying `PackageSizeChecker` is an `ArchitectureChecker` (not `ArchModelChecker`) with signature `fn check(&self, graph: &ImportGraph, ...)`.

**What "hook mode" means here**: the `"stop"` trigger fires when the hook session ends (after a file edit sequence), and is distinct from `"batch"`. Adding `"stop"` to `go-package-size`'s trigger list causes it to run after edit sessions.

**Approach**: the existing `whole_repo_check()` helper hardcodes `"batch"`. To add `"stop"`, either:

1. Inline the Check construction for `go-package-size` specifically:
   ```rust
   Check {
       triggers: vec!["batch".to_string(), "stop".to_string()],
       ..whole_repo_check("go-package-size", "package-size")
   }
   ```
   This is the minimal change — no new helper, no new checker.

2. Add a `whole_repo_check_with_triggers(name, arch_checker, triggers)` helper.

The "new checker file" language in the requirements may refer to a companion `ArchModelChecker` (registered in `model_registry()`) that provides symbol-level detail — which files are largest, which types dominate — when the ArchModel is available. This would be separate from `PackageSizeChecker` which is ImportGraph-only.

**Recommendation**: land option 1 (trigger extension) first, since it's one line. The richer ArchModel-based version is follow-on scope.

**Registration point**: `file_size_checks()` in `src/config.rs:1016-1041` is the right place, consistent with the existing `go-package-size` entry at line 1019.

---

## Gap 6: `architecture hotspots --exclude-tests` and `--exclude-glob`

**Current state**: `Hotspots` variant in `src/main.rs:331-341` has `path`, `limit`, `top` only. `run_hotspots()` at line 782-784 passes them straight through to `hotspots::analyze()`.

`hotspots::analyze()` at `src/hotspots.rs:66` takes `(path: &Path, limit: usize, top_n: usize) -> Result<Vec<Hotspot>>`. `Hotspot.file: String` (line 26) is the repo-root-relative file path as `git log` emits it.

**New args in main.rs `Hotspots` variant**:

```rust
/// Exclude _test.go files from the hotspot report.
#[arg(long)]
exclude_tests: bool,
/// Glob pattern to exclude from the report (repeatable).
#[arg(long, value_name = "GLOB")]
exclude_glob: Vec<String>,
```

**Implementation choice — post-filter vs. in-analyze**:

- **Post-filter** (apply after `analyze()` returns): simpler — no changes to `hotspots.rs`; filter `Vec<Hotspot>` on `Hotspot.file`, then `truncate(top)`. Correctly handles `--exclude-tests` since test files rarely win on score anyway, but would under-report the true top-N if many excluded files would have ranked in the top N.

- **In-analyze** (pass exclusion into `analyze()`): architecturally cleaner; `score_file()` already skips generated files and files outside scope, so adding a glob-exclusion check there follows the same pattern. Requires changing `analyze()`'s signature.

**Recommendation**: in-analyze, adding an `exclusion: &HotspotExclusion` parameter to `analyze()`:

```rust
pub struct HotspotExclusion {
    pub exclude_tests: bool,
    pub exclude_globs: Vec<String>,
}
```

`score_file()` gains a check: `if exclusion.exclude_tests && file.ends_with("_test.go") { return None; }` and a glob match against each `exclusion.exclude_globs` entry. The existing `glob::matches_scope` utility in `src/glob.rs` handles the glob matching.

**Dispatch path in main.rs** (`run_hotspots()`): destructure the new fields from `Hotspots`, construct `HotspotExclusion`, pass to `analyze()`.

---

## Gap 7: `kibitzer --version`

**Location**: `src/main.rs:93-98`

Current `Cli` struct:
```rust
#[derive(Parser)]
#[command(name = "kibitzer", about = "Cross-language code/doc inspection")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
```

**Fix**: add `version` to the `#[command(...)]` attribute:

```rust
#[command(name = "kibitzer", about = "Cross-language code/doc inspection", version)]
```

Clap's `version` shorthand reads `CARGO_PKG_VERSION` from the environment at compile time (set by Cargo automatically from `[package].version` in `Cargo.toml`). No `build.rs` is needed. The equivalent explicit form is `version = env!("CARGO_PKG_VERSION")`, but the bare `version` is idiomatic for clap 4's derive API.

There is no existing `build.rs` in this repo — confirmed by absence from the file tree. None is needed.

**Effect**: `kibitzer --version` prints `kibitzer X.Y.Z`; `kibitzer -V` works as the short form.

---

## Cross-cutting: `ArchModelChecker` vs `ArchitectureChecker`

From prior research (`go-package-focus/research/architecture.md` §4):

```rust
pub trait ArchModelChecker {
    fn name(&self) -> &str;
    fn check(&self, model: &ArchModel, config: &ArchitectureConfig) -> Vec<ArchFinding>;
    fn needs_private_symbols(&self) -> bool { false }
}
```

From this session (`src/architecture_checks.rs:49-72`), there is also:

```rust
pub trait ArchitectureChecker {
    fn name(&self) -> &str;
    fn check(&self, graph: &ImportGraph, config: &ArchitectureConfig, model: Option<&ArchModel>) -> Vec<ArchFinding>;
    fn needs_model(&self) -> bool { false }
    fn needs_private_symbols(&self) -> bool { false }
}
```

`PackageSizeChecker` implements `ArchitectureChecker` (ImportGraph-based). Gap 5's existing check lives here.

Checkers registered via `whole_repo_check()` with an `architecture_checker` name are dispatched through `architecture_checks::registry()` → `lookup()`.

For Gap 5's optional ArchModel-based companion, `model_registry()` from prior research (`src/architecture_checks.rs:567`) would be the registration point.
