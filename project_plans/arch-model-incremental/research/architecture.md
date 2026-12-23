# Architecture research: incremental ArchModel and a resident model for the hook path

Date: 2026-12-22. Branch `feat/incremental-arch-model`. Labels: VERIFIED = I ran it or opened the cited lines; INFERRED = reasoning from verified facts, not tested.

Method for all timings: a scratch copy of the tree (`/tmp/claude-1000/s/733633306318/scratchpad/inst`) with `Instant` brackets added to `build_model` and `run_export`, built with `cargo build --release` into a separate target dir. The repo source was not touched. The instrumented binary's output on ripgrep is byte-identical to the stock release binary's (`cmp` printed "identical"), and its wall time matches (0.52-0.54 s vs 0.49 s). Host: 24 cores, but the whole pipeline is single-threaded (user time is about equal to wall time; no `rayon` in `Cargo.toml`).

## (a) Where `architecture export` time goes

All runs use `--include-private`. Numbers are ms unless stated; two runs shown for ripgrep.

| Phase | ripgrep run 1 / 2 | stapler-squad (Go+TS, 5,982 files) | servo (190,629 files) |
|---|---|---|---|
| file walk (`walk_and_collect_files`, a `git ls-files` style walk) | 25 / 20 | 324 | 4,738 |
| import graph (`import_graph::build`) | 203 / 212 | 4,117 | 26,009 |
| read file contents | 18 / 9 | 543 | 5,945 |
| `build_model` total | 283 / 266 | 8,832 | 53,320 |
| of which tree-sitter parse | 155 / 144 | 2,414 | 21,517 |
| of which `function_value_names` | 0 / 0 | 2,227 | 9,656 |
| of which symbol extraction | 72 / 68 | 860 | 7,042 |
| of which call-site extraction | 0 / 0 | 1,031 | 6,272 |
| of which type-relation site extraction | 41 / 40 | 597 | 5,234 |
| of which field-access + struct-field + Go imports | 0 | 1,313 | 9 |
| global resolution (call + field + aliases + type + promoted) | 0.6 | 82 | 233 |
| SCIP overlay (not configured here; see below) | n/a | n/a | n/a |
| JSON serialization | 2.2 / 2.5 | 120 | 455 |
| process wall (`time`) | 540 / 520 | 14,100 | 98,600 (91 s in an earlier run) |
| peak RSS | 55 MB | 432 MB | 1,428 MB |
| output JSON size | 2.1 MB | 84 MB | 282 MB |

Sources: instrumented binary stderr lines `[TIMING] ...`, run against `scratchpad/rg`, `~/code/github.com/tstapler/stapler-squad` and `scratchpad/servo`; RSS from `getrusage(RUSAGE_CHILDREN)` via `scratchpad/rss.py`. VERIFIED. Servo's copy has 195,354 files because it includes the whole tree (wpt etc.); it is the corpus clone, not a trimmed set. Servo's call-edge count (519,638 raw sites) comes from its TS/JS files; ripgrep (Rust only) has 0 heuristic call sites (VERIFIED, `raw_call_sites=0`).

SCIP overlay, measured on ripgrep with `rg-ra.scip` (8.3 MB, rust-analyzer) configured through a temporary `.kibitzer/inspect.json` in the scratch copy (removed afterwards): `build_model` rose from about 270 ms to 640-684 ms. `Overlay::apply` itself is 21-32 ms; the rest (about 340 ms) is `Overlay::load` (read and decode the artifact, convert positions) plus cloning every symbol into `all_symbols` (`src/arch_model.rs:508-513, 574-579`). The load runs on every build; nothing caches the decoded index. Whole-process wall time went from 0.52 s to 1.1-1.4 s. VERIFIED; the split between decode and symbol cloning is INFERRED, since `Overlay::load` was not bracketed separately.

### Findings

1. Resolution is not the cost. Global resolution is 0.26% of servo's wall time (233 ms of 98 s) and 82 ms of stapler-squad's 14 s. The per-file loop is the cost: parse + extraction passes are 49.7 s of servo's 53.3 s `build_model` (93%). VERIFIED.
2. Each file is parsed twice. `build_model` parses every file (`src/arch_model.rs:531-541`), and `import_graph::build` has already parsed the same files per language (`src/import_graph.rs:65-102`, e.g. `build_rust` at 1488, `build_qualified_name_language` pass 1 at 229). On ripgrep the import graph is 40% of wall time (205 of 520 ms); on servo it is 26 s of about 91 s. The second parse is also why `import_graph::build` cannot be skipped: it supplies the package key for every file (`ImportGraph::file_packages`, `import_graph.rs:36`). VERIFIED for the double parse and its cost; sharing one parse would be a from-scratch speedup independent of the incremental work (INFERRED saving: roughly the import-graph parse share).
3. Everything except resolution scales with total files. What scales with the edited file: parse, symbol extraction, call/field/type-site extraction, `function_value_names` for that one file. What scales with the repo: walk, the import-graph's cross-file resolution, the whole-repo symbol indexes inside `resolve_call_edges` (`arch_model.rs:725-746`), and serialization. A hook that holds the model resident does not need walk, read-all, or serialize.
4. Single-file cost, measured on the worst case: ripgrep's largest source file (`crates/core/flags/defs.rs`, 8,161 lines, 246 KB) copied alone into a one-crate scratch repo: `build_model` 53-57 ms (parse 24, extract 17, type sites 8) plus `import_graph::build` 34 ms, so about 90 ms for the biggest file in the repo. An average ripgrep file is about 2.4 ms (266 ms / 110 supported files, INFERRED from counts: 228 files minus 118 with no supported language). Per-file cost is roughly linear in size (INFERRED from the two data points), so a typical edited file is low single-digit ms, well inside a 200 ms p95.
5. Current hook round trip, for scale: `kibitzer hook` on a Write event for a ripgrep file took 32-35 ms warm (192 ms on the cold first call), three runs, with a daemon already running. VERIFIED. The architecture lookup would add to that.
6. Memory is output-dominated. Peak RSS is about 5x the JSON size on stapler-squad (432 MB vs 84 MB) and about 5x on servo (1,428 MB vs 282 MB), INFERRED to track the in-memory model plus the held source strings (`files: &[(PathBuf, String)]` keeps every source resident through the build, `arch_export.rs` / `collect_repo_files`, `arch_model.rs:1308-1322`). Kubernetes is documented at 3.3 GB peak (`docs/scip-overlay.md`, not re-run here).

## (b) Build pipeline: per-file pure vs global

Entry: `build_model(repo_root, files, import_graph, prune)` at `src/arch_model.rs:480`. Callers: `arch_export.rs:70`, `build_model_from_files` (`arch_model.rs:1328`, used by `check.rs:1227`, `affected.rs:578`, `load_cached_model`).

Per-file pure (function of the file's path, source, and its package key):
- Parse and error/generated filtering (`arch_model.rs:526-545`). `looks_generated` is source-only.
- Symbol extraction `extract_symbols_for_file` (`symbol_extract.rs:1070`) and ids built by `build_id` (`symbol_extract.rs:377`): `"{package_path}::{parent.}name"`.
- Raw call sites (`collect_call_sites`, `arch_model.rs:415`), raw field-access sites (434), raw type-relation sites (453), struct field types (`extract_struct_field_types_for_file`, used at 599-611), Go imports (557-567), function value names (569-571).
- Rust specifics: `RustProdContext` is built per file inside extraction (`symbol_extract.rs:1078`), so it is per-file too.

Global or cross-file:
- Package key: `package_key_for_file` (`arch_model.rs:393`) reads `ImportGraph::file_packages` / `excluded_files`. The key comes from per-language builders in `import_graph.rs`: Go uses a module-qualified import path found via go.mod (`build_qualified_name_language`, `import_graph.rs:204`); JS/TS the repo-relative directory (`build_js`, 564); Rust a crate-module path via `rust_module_key` (1282), which needs the nearest `Cargo.toml`. A new file in an existing directory is cheap, but a changed `go.mod` / `Cargo.toml` / Go `package` clause (or an `_test` package split) re-keys files other than the edited one.
- Import edges: two-pass in every builder. Pass 1 registers every file's package node, pass 2 resolves each import against `graph.nodes` (Rust: `resolve_rust_use_path(&raw, module, &graph.nodes)`, `import_graph.rs:1504`; Go/Java/Kotlin comment at 220-223). Adding or removing a package node can create or remove import edges owned by other files ("incoming" import edges). `ImportGraph::edges` is a flat `Vec<ImportEdge>` tagged with `file`/`line` (`import_graph.rs:15-21`, VERIFIED by field list), so outgoing edges of one file are removable by `file`.
- `used_as_value`: computed after the loop from a per-package union of value names across all files (`arch_model.rs:629-637`), so editing file A can flip `used_as_value` on symbols in B of the same package.
- Package short names: `package_short_names.entry(...).or_insert(name)` (`arch_model.rs:559-563`) is first-file-wins, so the result depends on file iteration order. A replacement must reproduce the same order or the incremental result can differ from a full build.
- Struct fields: `struct_field_types` (603-606) is last-writer-wins on `(package::type, field)` and `struct_fields` is a per-`(package, type)` set merged across files (607-610), so a struct declared across files (Go build-tag or cfg variants) merges. Field-access resolution (`resolve_field_access_edges`, 1004) reads that merged set and drops a site whose field name matches no declared field, so declaring a field in file A changes edges that originate in B.
- Call-edge resolution: `resolve_call_edges` (799) builds `functions_by_name` / `methods_by_name` over all packages (725-746) and resolves each raw site by last segment (`resolve_one_call_edge`, 752). `resolve_in` (701-718) picks a unique same-package match, else a globally unique match, else unresolved. Consequence: adding or deleting a same-named symbol anywhere changes resolution of every site naming it, in any file (INFERRED from reading; the flip from resolved to unresolved when a twin appears follows directly from the `len() == 1` tests at 711 and 714).
- Type edges and Go alias resolution: `resolve_file_import_aliases` (1095) needs `packages` complete; `resolve_type_edges` (967) runs after it (comment at 650-652) and uses a whole-repo type index (825); `resolve_promoted_field_accesses` (1030) walks resolved `Extends` edges transitively, so a change in one file's type edges can alter field edges of another package.
- SCIP overlay: `Overlay::load` (`scip_overlay.rs:150-160`) and `Overlay::apply` run after heuristic resolution and mutate `call_edges` in place (`arch_model.rs:639-646`). The staleness rule is per file: a file whose mtime is newer than the artifact is skipped and keeps heuristic edges (`scip_overlay.rs:190-205`). An edited file is therefore automatically "stale" and the rule already matches what an incremental update needs: re-resolve that file's sites heuristically and leave overlay edges of untouched files as they are. `apply` takes `raw_call_sites` and `all_symbols` (pruned ones included), which are not retained on `ArchModel`; the incremental path must hold them.
- Edge coalescing: I found none. `call_edges` is one edge per raw site (`resolve_call_edges` maps 1:1, `arch_model.rs:804-807`); field and type edges are filter-maps. The requirements doc's "edge coalescing" risk is therefore about ids, not dedup (see next).

Shared ids. Where created: `build_id` (`symbol_extract.rs:377`), called with the package key. The key is the import-graph node key, not literally a directory: Go import path, JS/TS directory, Rust module path (`import_graph.rs:36-39` comment, `1282`). Two files in one package that declare the same name get the same id; `package.symbols.push` keeps both (`arch_model.rs:585-588`), each carrying its own `file`. Edges reference ids only (`CallEdge.from/to`, `arch_model.rs:204-219`), not files, on the target side; the `file` on an edge is the call-site file. Consequences for a per-file diff:
1. Remove a file's symbols by `SymbolNode.file`, never by id, or a cfg twin in another file is deleted.
2. A symbol id is "gone" only when no file in that package still defines it; edges with `to == id` stay resolvable if a twin remains, but `resolve_in` now sees two candidates and returns unresolved (711-716), so resolution flips on both add and delete of a twin. Treat any add/remove of a name as dirty for that name.
3. Edges are not keyed by target name once resolved (the `to` is an id; the raw callee text is lost, kept only for unresolved edges). Re-resolving by name needs a sidecar index `callee_last_segment -> raw sites` that `build_model` today builds and discards (`raw_call_sites`, `arch_model.rs:493`). Parsing the name back out of an id is not safe (Rust module keys contain `::`, ids contain `::` and `.`; INFERRED).

What an incremental update of file F must recompute (INFERRED design, derived from the above):
- F's own facts: symbols (replace by `file == F`), raw call/field/type sites, struct fields, value names, Go imports, parse-error or generated status (including moving into or out of `pruning.files_with_parse_errors` / `generated_files_skipped`, and the `pruned_symbol_ids` / `private_symbols_skipped` counters, `arch_model.rs:676-684`).
- Outgoing edges: re-resolve F's raw sites; drop old edges with `file == F` (call, field, type, import).
- Incoming edges: for every symbol name added or removed in F (diff old vs new names), re-resolve all raw call sites in the repo whose last segment matches; for new/removed type names, re-resolve type sites naming them; for changed struct fields, re-resolve field sites for that `(package, type)`; for a changed package node set, re-resolve import `use`/`import` sites that previously failed.
- Package grouping: F's package key (and the keys of its siblings if the key derivation inputs changed: `go.mod`, `Cargo.toml`, `package` clause). Update `PackageNode.files` / `symbols` for that package only, keeping the original file order.
- `used_as_value` for the symbols of F's package; `package_short_names` and `file_import_aliases` for F's package and any importer of it; `struct_field_names` and promoted accesses for types reachable from changed types.
- SCIP: mark F stale (leave other files' overlay edges untouched); do not re-run the overlay.
- Deletions and renames: delete is "empty facts" plus the incoming-edge pass; rename is delete + add, and the dirty name set is the union.

Order dependence is the main equivalence hazard: `package.files` / `symbols` order, `or_insert`, last-writer-wins struct fields, and `call_edges` order all follow `files` iteration order. `ArchModel` derives `PartialEq` (`arch_model.rs:303`), but edge `Vec` order differs between an in-place patch and a rebuild; the equivalence test must compare sorted edge multisets or the model must canonicalize order. INFERRED; not tested.

## (c) Hook path and a resident model

Today (VERIFIED by reading):
- `kibitzer hook` (`src/hook.rs:169`) reads the event, dedups on `tool_use_id`, computes changed lines, then calls `run_checks_smart` (`daemon.rs:749`): try the daemon over a Unix socket (`try_run_checks_via_daemon`), else spawn one in the background and run in-process (`run_uncached`).
- The daemon (`run_daemon`, `daemon.rs:78`) is one thread per connection (108-117) over a single `Arc<Mutex<Cache>>`, loaded once from disk (`daemon.rs:106`). Its protocol is three requests: `RunChecks`, `Ping`, `Shutdown` (`daemon.rs:17-31`). It has no idle timeout (no `idle` match in the file) and retires itself only on version mismatch (`DAEMON_VERSION`, `daemon.rs:34`). `handle_run_checks` (270) runs `run_checks_for_trigger` for one file and caches per-file results by `(mtime, len)` stamp (`cache.rs`).
- Architecture checks never run in that path: `run_checks_for_trigger` treats a whole-repo architecture check as trivially passing for a per-file caller (`check.rs:90-100`). They run in batch (`run.rs`) and MCP (`mcp.rs:1017`) through `run_architecture_check` (`check.rs:1269`), which rebuilds the model from scratch for each check (`check.rs:1308`, `build_arch_model_for_check`).
- `ModelCache` (`arch_model.rs:1241`) is a single slot with an O(files) stamp comparison per `get_or_build` (1262-1271); `load_cached_model` (1354) also re-walks the repo on every call (1359). Servo's walk alone is 4.7 s, so even a "hit" costs seconds at that scale. ADR-002 chose in-process caching in MCP/LSP and explicitly rejected a daemon RPC for v1 as too large for its appetite, "flagged as a natural v2 follow-up" (`project_plans/architecture-export/decisions/ADR-002-in-process-architecture-model-cache-not-daemon-integrated.md`, "Alternatives Rejected" and "Consequences").

What the daemon would need to hold the model resident (INFERRED design):
1. State: `HashMap<RepoRoot, ResidentModel>` next to the `Cache` (`daemon.rs:106`), where `ResidentModel` = `ArchModel` + per-file facts + the name-keyed raw-site sidecar from (b) + the stamp set. Use an `RwLock` per repo so concurrent hooks read while one writer applies a per-file update; the per-connection thread model already supports this.
2. Protocol: a new request (for example `ArchQuery { cwd, file_path, ... }`). The version handshake means an old daemon is retired when kibitzer upgrades, so adding a variant is safe (VERIFIED handshake at `daemon.rs:34-47`).
3. Warm-up: first request for a repo builds from scratch (0.5 s ripgrep, 14 s stapler-squad, about 90 s servo, 52 s kubernetes). That must not block the hook: return "no answer yet" and build on a background thread (the same pattern `maybe_spawn_daemon` already uses for the daemon process).
4. Invalidation for changes outside the hook (git checkout, formatter, other tools): the hook-reported file is applied directly. Everything else needs a detector; options are (i) a stat sweep like `ModelCache` today (O(files) stats, plus no walk), (ii) comparing `git rev-parse HEAD` and `git status --porcelain` before a lookup, (iii) a file watcher (`notify` is not a dependency; `Cargo.toml` shows none). Recommend (ii) with a periodic (i) as a backstop. INFERRED; cost of (ii) on servo not measured.
5. Fallback: any divergence, parse failure of the daemon path, or equivalence-check failure drops the slot and rebuilds in the background, per the requirements' risk control.

Memory bound (measured proxies, VERIFIED; resident size INFERRED):
- Build-time peak RSS: ripgrep 55 MB, stapler-squad 432 MB, servo 1,428 MB, kubernetes 3.3 GB (documented). The resident model is smaller than build-time peak because sources and parse trees are dropped, but keeping per-file facts and the raw-site sidecar adds back roughly the size of the raw sites (519,638 on servo, 198,153 on stapler-squad). I did not measure the steady-state resident size; the build peak is an upper-bound proxy for the first build and a single-slot daemon would sit between JSON size and that peak.
- The daemon serves all repos for the user (one socket per user, `daemon.rs:57-77`), so one slot (ADR-002's choice) would thrash between two repos edited in alternation; a bounded LRU of 1-2 repos with a cap on file count (above which the check is skipped, reported in `kibitzer status`) keeps memory bounded. The daemon never exits on idle today, so an idle timeout or explicit eviction is needed to release a resident servo-sized model (about 1.4 GB). INFERRED.

Latency budget: no hook timeout setting was found in `src/install.rs` (grep for "timeout" returned nothing); the real limit lives in the user's Claude Code hook config, which I did not open, so the 200 ms working target in `requirements.md` is unconfirmed. Measured inputs: warm hook 32-35 ms, worst-case single-file update about 90 ms (ripgrep's largest file), typical file low single-digit ms. Lookups on the resident model should be hash-map reads. Re-resolving incoming call sites by name is the unmeasured term: on servo a full `resolve_call_edges` pass over 519,638 sites is 223 ms, so a name-indexed partial pass is needed, not a full pass, to keep servo under budget; on ripgrep a full pass is 0.4 ms and the simple approach would do.

## (d) Prior analysis and overlapping decisions

- `project_plans/architecture-export/research/architecture.md`, "`src/daemon.rs` cache mechanism" section: concluded the daemon cache "does not fit as-is" for a whole-repo model and recommended option (b), an in-memory-only model owned by the daemon, not extending the persisted per-file `Cache`; it also said this is "additive to `daemon.rs`, not a refactor". Same section: `build_model` should reuse the already-built `ImportGraph` rather than rebuild it, "fixing the double-build seen in `mcp.rs`". Finding 2 above shows a double parse remains inside `import_graph::build` vs `build_model`.
- `project_plans/architecture-export/requirements.md` (Out of Scope): "Real-time incremental updates ... (e.g. via the daemon)" was explicitly deferred to a follow-up. This project is that follow-up.
- ADR-002 (`.../decisions/ADR-002-...md`): single-slot, in-process, no disk persistence, no daemon RPC; "Flagged as a natural v2 follow-up once the in-process cache's real hit rate is observed". This work supersedes the "no daemon" half of ADR-002 and should say so in a new ADR; the single-slot choice needs revisiting for a multi-repo daemon.
- `project_plans/kibitzer/research/architecture.md` has no hit for incremental, resident, or model cache (grep returned nothing); it predates the model.
- `docs/scip-overlay.md`: overlay is a precomputed snapshot, stale files keep heuristic edges, and the baseline numbers (ripgrep 0.5 s, kubernetes 51.8 s and 3.3 GB). My ripgrep re-measurement agrees (0.49-0.54 s).
- Wiki notes by the earlier agent (`Kibitzer Current Cache Design`, `Kibitzer SCIP Storage Decision (2026)`) were not re-verified; I used only the measured facts above.

## Disposition for the touched area: Isolate via seam

`build_model`'s per-file loop (`arch_model.rs:520-627`) is already close to a pure function of one file plus its package key, and the global passes are tiny (0.26% of servo) and well separated after the loop, so the work is a seam, not a rewrite: extract a `FileFacts` value per file (symbols, raw sites, struct fields, value names, Go imports) and an `assemble`/`resolve` step that both the full build and the incremental update call, with the full build as the equivalence oracle. A refactor-first of `import_graph.rs` is not needed to start, but its per-language two-pass builders and its second parse are the part that cannot yet be updated per file and should be a later step (or keep calling `import_graph::build` and diff its output until it is split).
