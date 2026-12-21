# Stack Research: go-tooling-ux-gaps

## 1. CLI framework: clap version and patterns

**clap 4** (derive feature) — `Cargo.toml` line 20: `clap = { version = "4", features = ["derive"] }`.

The top-level `Cli` struct (`src/main.rs:93–98`) uses `#[derive(Parser)]` with:

```rust
#[command(name = "kibitzer", about = "Cross-language code/doc inspection")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
```

There is **no `version()` or `version_short()` attribute** on `#[command]` and no `Version` variant in `Command`. The `--version`/`kibitzer version` subcommand (gap 7) is a net-new addition. Clap 4 auto-generates `--version` from `Cargo.toml` when `version()` is added to `#[command]`; a `Version` subcommand would be a separate `Command` variant routing to `println!("{}", env!("CARGO_PKG_VERSION"))`.

Existing subcommand pattern for a simple subcommand with no flags: `Status` (no args, dispatches directly).

## 2. `SplitSimOpts.max_ref_sites` — current plumbing

`SplitSimOpts` is defined in `src/split_sim/mod.rs:33–42`:

```rust
pub struct SplitSimOpts {
    /// Cap on `file:line` sites listed per symbol or edge (counts are never capped).
    pub max_ref_sites: usize,
}
impl Default for SplitSimOpts {
    fn default() -> Self { Self { max_ref_sites: 20 } }
}
```

The CLI `SplitSim` variant in `ArchitectureAction` (`src/main.rs:371–383`) exposes `--partition`, `--path`, and `--format`, but **does not expose `--max-ref-sites`**. The `run_split_sim()` helper at `src/main.rs:1116` calls `split_sim::run(…, &SplitSimOpts::default())` — hardcoded at 20. The field is reachable via MCP (`split_sim` MCP tool passes through `SplitSimOpts`) and in tests, but not via CLI. Gap 4 would add `#[arg(long, default_value_t = 20)] max_ref_sites: usize` to the `SplitSim` variant and plumb it through `run_split_sim`.

## 3. Clap `--version` pattern in this codebase

No existing `version()` attr — the `#[command]` block at `src/main.rs:94` has only `name` and `about`. Two implementation options in clap 4:

- **Auto flag**: add `version = env!("CARGO_PKG_VERSION")` to `#[command]` — clap 4 then auto-generates `--version` / `-V`.
- **Subcommand**: add a `Version` variant to `Command` and print `CARGO_PKG_VERSION` manually — mirrors `Status` (no-args variant).

The requirements call for both `kibitzer --version` and `kibitzer version`, which means both paths: the `#[command(version)]` attribute for the flag form, plus a `Version` variant for the subcommand form.

## 4. Glob support — `--exclude-glob`

`src/glob.rs` exists and is already `mod glob` in `main.rs` (line 27). It provides:

- `glob_to_regex(pattern: &str) -> Regex` — internal, converts `**`/`*`/`?` glob to anchored regex.
- `pub fn matches_scope(rel_path: &str, scopes: &[String]) -> bool` — the public API; supports positive globs and `!`-prefixed negative patterns (gitignore-style).

There is **no dedicated `GlobSet` type** — patterns are compiled per-call. For `--exclude-glob` on `architecture hotspots`, the new flag would take `Vec<String>` and call `matches_scope(rel_path, &exclude_globs)` (or inline `glob_to_regex`) to filter the file list before scoring. The existing `scope` field on `Check` uses the same `matches_scope` function throughout `src/run.rs` and `src/checker.rs`.

No third-party glob crate is in `Cargo.toml` — the in-house `glob.rs` is the only mechanism.

## 5. `config::default_checks()` — registration pattern for new checks

`default_checks()` (`src/config.rs:775–788`) chains sub-functions by checker family:

```rust
pub fn default_checks() -> Vec<Check> {
    core_checks()
        .into_iter()
        .chain(hierarchy_checks())
        .chain(go_exception_checks())
        .chain(java_exception_checks())
        .chain(rust_checks())
        .chain(file_size_checks())
        .chain(syntax_rules_checks())
        .chain(comment_quality_checks())
        .chain(prose_checks())
        .chain(claude_kb_checks())
        .collect()
}
```

**Two helper constructors** exist:

- `native_check(name, severity, scope)` — per-file native checker, triggers `["PostToolUse", "batch", "Stop"]`.
- `whole_repo_check(name, architecture_checker)` — architecture-checker-based, triggers `["batch"]` only (batch-only by design).

**`go-package-size` is already registered** in `file_size_checks()` (`src/config.rs:1019`) via `whole_repo_check("go-package-size", "package-size")`, backed by `PackageSizeChecker` in `src/architecture_checks.rs:319`. It runs batch-only. Gap 5 ("New `go-package-size` check for hook mode") means adding a **native per-file counterpart** that fires on `PostToolUse`/`Stop` without needing the full architecture model — likely a new `Checker` impl that counts lines in the changed `.go` files and reports when a package exceeds the threshold. It would sit alongside the existing `whole_repo_check` entry.

`MAX_TYPE_NODES = 60` is defined at `src/go_package_focus.rs:36`. The `go-package-focus` file-level fallback (gap 3) triggers when `graph.type_count() > MAX_TYPE_NODES` (line 191), which currently bails with "package too large to cluster" (line 640). The fix is to substitute a file-granularity report when that threshold is exceeded rather than aborting.

## Key source locations

| Concern | File | Lines |
|---|---|---|
| `Cli` / `Command` enum | `src/main.rs` | 93–204 |
| `ArchitectureAction::SplitSim` | `src/main.rs` | 371–383 |
| `ArchitectureAction::Hotspots` | `src/main.rs` | 331–341 |
| `SplitSimOpts` / `max_ref_sites` | `src/split_sim/mod.rs` | 33–42 |
| `glob_to_regex` / `matches_scope` | `src/glob.rs` | 1–53 |
| `default_checks()` | `src/config.rs` | 775–788 |
| `native_check` / `whole_repo_check` | `src/config.rs` | 719–755 |
| `file_size_checks` (go-package-size) | `src/config.rs` | 1016–1041 |
| `PackageSizeChecker` | `src/architecture_checks.rs` | 319–363 |
| `MAX_TYPE_NODES` | `src/go_package_focus.rs` | 36 |
