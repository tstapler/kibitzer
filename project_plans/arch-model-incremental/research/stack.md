# Stack research: per-file incremental ArchModel in the daemon

Labels: VERIFIED = opened or ran it (path:line / command); INFERRED = reasoning, not tested.

## 1. What is already a dependency (VERIFIED, `Cargo.toml`, `Cargo.lock`)

- Parsing: `tree-sitter 0.26` plus grammars go/ts/js/python/java/kotlin-ng/rust/bash. No rayon.
- Concurrency: `std::thread` + `Arc<Mutex<_>>` in the daemon; `tokio` (rt-multi-thread) only for MCP/LSP.
- Serialization: `serde`, `serde_json`, `sha2`. No bincode, rkyv, rusqlite.
- `dashmap 5.5.3` is in Cargo.lock only transitively via `tower-lsp 0.20` (`Cargo.lock:361`, `:1692`); it is not a direct dependency.
- Not in Cargo.lock at all: `notify`, `rayon`, `rusqlite`, `arc-swap`, `im`, `salsa`, `bincode`, `rkyv` (grep of `Cargo.lock` found only dashmap). Local registry has notify 8.2.0, rayon 1.12, rusqlite 0.41, arc-swap 1.7.1, bincode 1.3.3, but they are just cached sources.

## 2. Daemon IPC today (VERIFIED, `src/daemon.rs`)

- Unix socket, newline-delimited JSON, one `UnixListener`, a `std::thread::spawn` per connection (`daemon.rs:97-118`).
- `Request` enum `{RunChecks{cwd,file_path,trigger,changed_lines,unlocated_deletion}, Ping, Shutdown}` (`:17-30`); `Response{ok,version,results,error}` (`:37-47`). Version-mismatched daemons are retired by the client.
- State shared across connections is a single `Arc<Mutex<Cache>>` of per-file check results (mtime/len stamps, `src/cache.rs`), persisted to disk after every request (`handle_run_checks`, `:270-348`).
- Hook path: `hook.rs` -> `run_checks_smart` -> `try_run_checks_via_daemon`; on failure it spawns a daemon in the background (debounced) and runs checks in-process (`run_checks_smart`). Timeouts: probe 750 ms, check 30 s (`:356-359`).
- Consequence: a resident model fits as a second field next to `Cache` in the daemon (for example `Arc<RwLock<ResidentModel>>` per repo root). No new IPC needed. The `RunChecks` handler already receives `cwd` and `file_path`. The hook already pays one socket round trip, so the incremental update happens inside the handler. `ModelCache` (`arch_model.rs:1241`, single slot, whole-model stamp compare) is reachable only from mcp/lsp, not from `daemon.rs` (INFERRED from the requirements; I did not grep every call site).

## 3. Model build shape (VERIFIED, `src/arch_model.rs`)

- `build_model(repo_root, files:&[(PathBuf,String)], import_graph, prune)` (`:480`) is one sequential `for (path, source) in files` loop (`:523`) that parses with `GrammarCache::new()` (a fresh cache per file, `:531`) and accumulates raw call/field/type sites. Global passes (`build_call_target_indexes` `:725`, `build_type_relation_indexes` `:825`, overlay load `:507`) then resolve them.
- `ArchModel` is `Clone + Serialize + Deserialize` (`:303`), with `#[serde(default)]` already used for forward compatibility. The `skip_serializing` derived indexes (`struct_field_*`) mean a serialized model is not a full image.
- The shape implies the natural incremental unit: keep per-file raw facts (symbols, raw sites) as the stored form, and rerun only the cheap global resolution. This is INFERRED; the profile (Agent 2/Phase 2) decides whether resolution or parsing dominates.

## 4. Candidate techniques, evaluated

| Option | Fits? | Verdict |
|---|---|---|
| tree-sitter incremental parse (`parser.parse(src, Some(&old_tree))` + `InputEdit`) | The hook gets the whole new file contents, not byte-precise edits, and `changed_lines` are line ranges. Keeping every `Tree` resident costs memory. Parse of one file is milliseconds. | Skip. Reparse the single changed file from scratch. Only revisit if the profile shows one-file parse > ~10 ms. INFERRED (not measured here). |
| salsa (query memoization) | Would give automatic dependency tracking, but requires restructuring `build_model` into queries and adds a large macro-heavy dependency. | Reject for now: disproportionate; hand-written per-file fact cache gives the same effect for this one pipeline. INFERRED. |
| `dashmap` / `arc-swap` / `im` persistent maps | Daemon is thread-per-connection with an existing `Mutex`. Writers are rare (one per edit), readers are checks within the same request. A `Mutex`/`RwLock<HashMap<PathBuf, FileFacts>>` is enough. `arc-swap` would help only if readers must never block on an update (MCP queries in parallel). | Start with `std::sync::RwLock` plus `Arc<ArchModel>` snapshots (the existing `ModelCache` already hands out `Arc<ArchModel>`, `:1256`). Zero new dependencies. `arc-swap` is the first optional add if lock contention shows up. |
| `notify` file watcher | Needed only to catch changes outside the hook (git checkout, formatter). Adds inotify/FSEvents threads, event storms and a new dependency. | Not in the minimal path. Use stat validation (the existing mtime/len `cache::stamp`) of known files on each request, plus a directory-listing diff for adds/deletes, which is what `ModelCache` already does (`:1260-1278`) but per file instead of whole-model. Add `notify` only if stat sweeps prove too slow on kubernetes-size trees. |
| rayon | `build_model`'s file loop is sequential today. Parallel parse would speed the cold build, not the per-write update. | Out of the per-write path. Candidate for an independent cold-start win; needs its own backtest. |
| SQLite (`rusqlite`), `bincode`, `rkyv` | Persistence across daemon restarts is out of scope in requirements. The existing `Cache` already persists via JSON. | Reject for this feature. If restart cost later matters, `serde_json` (already present) or `bincode` is the smallest step. SQLite is only justified with query-on-disk (no resident model). |

## 5. Recommended minimal-dependency path

1. No new crates. Add a `ResidentModel` to the daemon next to `Arc<Mutex<Cache>>` (`daemon.rs:106`): per-repo `HashMap<PathBuf, FileFacts>` (stamp + the per-file symbols and raw sites that `build_model` collects inside its loop) and the assembled `Arc<ArchModel>`.
2. On `RunChecks`, restamp the edited file, reparse only it, replace its `FileFacts`, rerun the global resolution passes, and swap the `Arc<ArchModel>`. Cost is then parse(one file) + resolution(all raw sites). If the profile shows resolution is the bulk, narrow it to affected names, which is the exactness vs. staleness decision noted in requirements.
3. Validate the rest of the tree lazily by stat on access; on any mismatch (or mismatch count above a threshold) fall back to a full rebuild and log it, matching the requirements' risk control.
4. Prove equivalence with a test that compares the incrementally updated `ArchModel` to `build_model` output via the derived `PartialEq` (`arch_model.rs:303`).
5. Defer, in order, only if measurements force them: `arc-swap` (read contention), `rayon` (cold build), `notify` (external-change detection), `bincode` (restart persistence). Do not adopt salsa, SQLite or rkyv.

## 6. Gaps

- Not measured: parse vs. resolution vs. overlay time (Phase 2 profile), resident memory on kubernetes, and the hook's real latency budget.
- Not verified: which call sites besides mcp.rs/lsp.rs touch `ModelCache`; whether `GrammarCache::new()` per file (`:531`) is itself a meaningful cost.
