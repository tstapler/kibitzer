# Pitfalls: incremental graph maintenance and a resident model cache

Scope: what goes wrong when `ArchModel` is updated per file and kept resident in the daemon, and the design response to each. Labels: VERIFIED (opened or ran it, cited) or INFERRED (general engineering knowledge, not checked against a source here).

## What kibitzer already has (VERIFIED)

- `ModelCache` is a single-slot, in-process cache. Key is `(repo_root, include_private)`; a mismatch replaces the slot. Freshness is the exact equality of `(path, mtime secs+nanos, len)` for every input file, and any difference rebuilds the whole model (`src/arch_model.rs:1209-1300`, `src/cache.rs:15-30`). A concurrent double rebuild is accepted: last writer wins, no generation counter (`src/arch_model.rs:1265-1271`). It was introduced in #29 and only `mcp.rs`/`lsp.rs` use it (`git log -S'ModelCache'`: 376fe7b).
- The daemon is one process per user (socket under a trusted runtime dir, `src/daemon.rs:54-65`) that serves every repo and worktree; its result cache is a `Mutex<Cache>` loaded from `~/.cache/kibitzer/cache.json` (`src/daemon.rs:105-117`). A thread is spawned per connection. There is no idle timeout or memory bound in `daemon.rs` (grep for `idle|evict|MAX_` found nothing).
- Lifecycle machinery already exists: version string in every reply, and a version mismatch makes the client discard the answer and ask the old daemon to exit (`src/daemon.rs:32-41, 642-647`); an exclusive owner lock plus a 3 s predecessor wait (`:120-185`); wedged-holder displacement (`src/daemon_lock.rs:401`); a 10 s spawn debounce behind a non-blocking gate lock (`:651-706`); child in its own process group so a hook timeout does not kill it (`:733-738`); probe timeout 750 ms, check timeout 30 s (`:356-359`).
- Stamps are captured before the work runs, so a racing edit can only make a stamp older than the data (a later miss), never a stale hit (`src/daemon.rs:279-286`, `src/cache.rs:33-35`).
- Past bugs in this area, all about races and lifecycle: stop-offset clobber between concurrent hooks fixed by per-session files rather than locking (`project_plans/stop-hook-session-scope/decisions/adr-001-per-session-offset-files.md`); two kibitzer versions retiring and respawning each other on every hook, fixed by keeping the spawn debounce in force (`src/daemon.rs:649-653`); the hook marker remove-then-create race (`:689-691`).

## Ranked risks

Ranking is by (likelihood x damage to the user's trust in the advice), not by implementation effort. Rank 1-3 are blockers for default-on.

### 1. Incremental model silently diverges from a full rebuild (stale edges)

Why it happens (INFERRED, but the shape is in the requirements' rabbit holes): a per-file update replaces file A's symbols and outgoing edges, but resolution of calls in unchanged file B depends on A (new same-named function, a deleted target, a changed `directory::name` shared id). Edge coalescing and shared ids across `cfg` variants make a per-file diff merge or split edges wrongly. The failure is invisible: the model looks plausible and the check advises from a wrong graph.

Design response:
- Define correctness as `incremental(tree) == full_build(tree)` on symbols, edges and per-edge `source`, and enforce it in three places: (a) a differential test that applies a scripted sequence of edits (add/delete/rename a file, add/remove a same-named symbol, change a signature) to a fixture repo and compares against a fresh build after every step; (b) a property test (proptest or hand-rolled seeded generator) that generates random edit sequences over a small multi-file fixture; (c) a corpus backtest that replays real git history (checkout N commits of ripgrep, apply file diffs one by one, compare to full build at each step). This is how other incremental systems are tested; the technique is "oracle = from-scratch build" (INFERRED; rust-analyzer and Salsa-based tools use the same oracle approach, not checked in this pass).
- Dirty set, not diff: on update re-resolve every file whose edges reference a name the edited file defined or removed (reverse index name -> referencing files). Where that cannot be bounded cheaply, mark the model degraded and rebuild fully rather than guess.
- Debug builds and a sampled 1-in-N production check run the oracle and count divergences (requirements already ask for the counter); any divergence logs, falls back to full rebuild, and disables incremental for that repo until restart.

### 2. Daemon serves a model for a tree that changed outside the hook (git operations, formatters, editors)

Why it happens: the hook only sees the file the agent just wrote. `git checkout`, `git pull --rebase`, `git stash pop`, cargo fmt, codegen and `mv` change many files with no hook. The stamp-compare design catches them only if the daemon re-stats files. Re-stat of every file on every hook is the cost the feature is trying to remove (stat of ~100k files is not free; kubernetes scale is unmeasured).

Design response:
- Cheap global fence before trusting the resident model: compare `.git/HEAD` content, the index mtime (`.git/index`), and the resolved HEAD commit. A change forces a revalidation pass (stat all tracked files, from `git ls-files` or the walker) and a rebuild of only the files whose stamp differs, or a full rebuild above a threshold (e.g. more than a fixed fraction of files differ). This also covers branch switches and worktree changes.
- Between fences, validate lazily: each lookup stats only the files the answer depends on (the edited file and the files that reference its symbols), not the whole repo.
- Optional later: an inotify/FSEvents watcher in the daemon; not needed for correctness if the fence above exists, and watchers have their own overflow and rename-event pitfalls (INFERRED).

### 3. mtime and length are not a reliable change stamp

- Coarse mtime granularity (1 s on some filesystems, 2 s on FAT, tests on tmpfs/NFS with attribute caching) means two writes within a tick with equal length look identical. Kibitzer's `Stamp` stores nanoseconds (VERIFIED `src/cache.rs:17-18`) but the filesystem may supply fewer significant digits; same length plus same-tick edits is the exact blind spot (INFERRED; the same class as git's "racy git" problem, where git re-checks content for files modified in the same tick as the index).
- NFS/network mounts: client attribute caches can return an old mtime for seconds (INFERRED).
- Editors and tools that write a temp file and rename give a new inode with whatever mtime the temp file had, including preserved older mtimes (`cp -p`, `rsync -t`, `git checkout` sets now; archive extraction preserves old). A stamp equal to the cached one after a replace is possible (INFERRED).
- Clock steps backwards (NTP, VM resume) can make a newer write have an older mtime. `Stamp` is compared by equality, not ordering, which tolerates this (VERIFIED `src/arch_model.rs:1256`).

Design response: for the one file the hook just handled, the PostToolUse payload already names it and the tool just wrote it, so treat it as dirty unconditionally and re-parse (no stamp trust). Use stamps only for the other files, and add the racy-tick rule: if a file's mtime is within the last 2 s of the time the stamp was captured, store the stamp as "unconfirmed" and re-check content hash on next use. Hash content (blake3 or the existing hasher) only for files whose stamp is ambiguous. State the filesystems tested (ext4 local, tmpfs); NFS is documented as best-effort with the full-rebuild fence.

### 4. Hook latency budget: slow update blocks the agent

VERIFIED from the Claude Code hooks reference (https://code.claude.com/docs/en/hooks, saved at `/home/tstapler/.stapler-mcp/cache/read-website/output/20106b0f3bee09dd540039d6a1a5294fbfbe0ae0b182affd4138cf3caa31e0c6.md`): command hooks default to a 600 s timeout, `UserPromptSubmit` lowers it to 30 s, `SessionEnd` has 1.5 s. A synchronous PostToolUse hook blocks until it returns. A command hook can set `async: true`, runs in the background, cannot block or change behavior, and its `additionalContext` is delivered on the next turn. The docs I read do not state PostToolUse-specific timeout behavior beyond these defaults, so the effect of a slow hook is "the agent waits", not "the hook is skipped" (INFERRED from the 600 s default; no kibitzer hook timeout is configured in `~/.claude/settings.json`, the two `timeout: 5` entries there belong to the ponytail hooks).

So the real budget is not a timeout; it is user-perceived stall on every edit. A hook that is occasionally 52 s (kubernetes cold rebuild) stalls the session.

Design response:
- Hard internal deadline for the architecture check (working value: well under the 200 ms target on warm path, a few seconds absolute). On a miss (daemon cold, model absent, update would exceed the deadline) the hook returns no architecture advice and starts the daemon warm-up in the background instead of building in the foreground. Advice is late once, not slow every time.
- Only the per-file path runs in the hook; whole-repo build always happens in the daemon.
- Consider `async: true` for the architecture hook only if advice arriving one turn late is acceptable; since the check advises on the edit just made, a synchronous deadline-bounded call is the first choice. Decision belongs in Phase 3.
- Log update time, fallback reason and resident size per call (requirements' observability list).

### 5. Resident memory growth and multi-repo residency

Facts: kubernetes peaks at 3.3 GB for one model build (VERIFIED in `requirements.md` baseline, citing `docs/scip-overlay.md`). The daemon is one per user and serves every repo and worktree (VERIFIED above) but `ModelCache` is one slot, so a daemon serving two repos alternately would thrash with full rebuilds (INFERRED from the single-slot design). Per-file incremental state (reverse indexes, per-file edge sets) adds memory on top of the model. Arc-held models returned to long-lived callers keep old generations alive (INFERRED).

Design response:
- Bounded LRU keyed `(repo_root, include_private)` with a byte budget (config key, default sized so kubernetes-class repos are not resident unless configured); evict whole models, never partial ones.
- Do not hold model plus overlay plus a copy for rollback; update in place under a write lock, or copy-on-write only the touched file's entries.
- Idle shutdown or idle eviction (e.g. drop models after N minutes unused) so the daemon does not pin gigabytes after the session ends.
- Report resident bytes per model in `kibitzer status`; a regression test that repeats update/revert 1000 times and asserts flat size (catches leaked edge entries from deleted files).
- Memory-bound escape hatch: above the budget the check is skipped for that repo with a one-time notice, not a rebuild per edit.

### 6. Daemon lifecycle: stale daemon after upgrade, crashes, concurrent hooks

Already handled for result caching (see "What kibitzer already has"). New exposure from a resident model:
- Upgrade: the model schema must be part of the version handshake; a mismatched daemon already gets retired (VERIFIED `src/daemon.rs:642-647`), and the model is in-memory only (out of scope to persist), so there is no on-disk migration. Keep it that way; if model persistence is ever added, put a schema version and a checksum in the file and treat any mismatch as absent.
- Crash recovery: the model is lost, the next hook finds a dead socket, debounced respawn (10 s) happens, and the new daemon starts cold. During that window every call must degrade to "no architecture advice", never to a foreground rebuild (see risk 4). Warm-up should be a background thread inside the daemon so the first request after spawn is not the one that pays.
- Concurrent hooks: Claude Code can run tool calls in parallel and several sessions share the daemon. Two updates to the same repo must serialize per repo (a per-repo `RwLock`/mutex, with readers on an immutable `Arc` snapshot) and apply in order of file write time, not arrival order; otherwise an older edit's re-parse can land after a newer one. The existing pattern to copy is "capture stamps before work" (`src/daemon.rs:279-286`): record the stamp before parsing, and discard the result if the file's stamp has changed since (then re-queue). `ModelCache`'s current "last writer wins, no generation counter" is not safe once updates are incremental, since a stale writer can now overwrite a newer incremental update (INFERRED from `src/arch_model.rs:1265-1271`); add a generation counter.
- Multiple worktrees of one repo have different `repo_root`s, so they get separate models (and separate memory). Worktrees share `.git` but not the index, so the git fence in risk 2 must read the per-worktree `HEAD`/index paths (`git rev-parse --git-dir`), not assume `<root>/.git`.
- Mutex poisoning: an update that panics mid-way must not leave a half-applied model. The current code recovers a poisoned mutex (`lock_cache`, `src/daemon.rs:348-352`) for a map that stays valid; a half-applied incremental update does not. On panic, drop that repo's model (full rebuild next time), not the poison-recovery shortcut.

### 7. Deletions, renames and moves (the case the check advises on)

Edge cases: delete of file A must remove its outgoing edges and every incoming edge whose target was in A (or turn them into unresolved edges); rename is delete plus add and may be seen as two separate hook events or none (a `mv` in Bash gives no PostToolUse Edit/Write event at all, INFERRED). Git moves across many files arrive as risk 2.

Design response: the differential test (risk 1) must include delete, rename and move steps. Handle "file no longer stats" as delete on the next lookup that touches it. Pair this with the git fence for moves done through Bash.

### 8. False-positive risk of "move this symbol to another file" advice

The check this feature enables is the highest-noise kind in the catalog: it is a heuristic over a call graph that, for Rust, has no heuristic call edges at all (requirements: "Rust has no heuristic call edges"), and for Go/TS/JS drops receivers and misses reflection, interface dispatch and generated code (`docs/push-down-method-false-positives.md` known patterns table: "Callers in unmodeled files", "Reflection or interface dispatch", "Not filtered"). Advice fires on every edit of the symbol, so one wrong rule repeats.

How kibitzer has handled FP rates so far (VERIFIED by opening `docs/push-down-method-false-positives.md`): a per-check `docs/<name>-false-positives.md` with a gates table, a known-FP pattern table with status (mitigated / not filtered), a backtest over the standard corpus plus held-out repos "named before any of this check's output on them was seen", hit-by-hit reading by a reviewer, and an honest small-n statement ("not yet contradicted, not a measured 0%"). There are 31 such pages (`ls docs/*false-positives.md`). Reviewer-found FPs became guards (the `snap.m()` receiver check).

Design response for this check:
- Precision over recall by construction: require several gates (all resolved callers in exactly one other file; no callers in the symbol's own file other than tests excluded; not exported or public API in a library crate; no unresolved edges touching the symbol; symbol not in a shared-id collision; file is not generated; not a trait impl or method needed for dispatch). Silence on any ambiguity.
- Only fire once per `(symbol, target file)` per session, not on every edit, and never on an edit that did not touch the symbol or its callers (so unrelated edits are not nagged); a `kibitzer:ignore` suppression works as for other checks (`docs/suppressing-checks.md`).
- Only Go and TS/JS first (the languages with resolved call edges); Rust fires only on SCIP-backed edges and only when the file is unmodified since the index (the overlay's stale-file rule), or not at all.
- Noise budget: set the bar before Phase 3 picks the rule, e.g. at most 1 finding per 50 edits on the transcript replay (`kibitzer check backtest`) and a hand-labeled corpus FP rate target stated in the check's FP doc. Ship it advisory, default-on only if the held-out repos meet the bar; otherwise opt-in with an opt-out key per the CLAUDE.md "ships on by default" rule being the goal but the bar overriding it.
- Add the check to `default_checks()` and write `docs/<name>-false-positives.md` as part of the landing, per CLAUDE.md.

### 9. Cost of correctness checks themselves

Running the oracle on every update defeats the speedup. Response: oracle on in debug builds and tests, on a 1-in-N sample (or on idle) in release, with its own time budget. If divergence ever occurs in the backtest, treat it as a blocker (requirements already state this).

## Summary table

| # | Risk | Impact | Response (one line) |
|---|---|---|---|
| 1 | Incremental != full rebuild | Wrong advice, silent | Oracle diff/property/history-replay tests; dirty set via reverse name index; fallback and disable on divergence |
| 2 | Changes outside the hook | Stale model | Git HEAD/index fence, lazy per-dependency stat, bulk threshold to full rebuild |
| 3 | mtime/len unreliable | Missed changes | Always re-parse the hook's file; racy-tick content hash; document FS limits |
| 4 | Hook stall | Agent waits every edit | Hard deadline, no foreground build, warm up in daemon |
| 5 | Memory growth/multi-repo | OOM, thrash | LRU with byte budget, idle eviction, status reporting, leak test |
| 6 | Lifecycle and races | Stale or torn model | Version handshake (exists), per-repo lock, generation counter, drop model on panic, per-worktree git dir |
| 7 | Delete/rename/move | Dangling edges | Differential test steps; delete-on-missing; fence for Bash moves |
| 8 | FP of move advice | Trust loss | Strict gates, once per pair, language limits, stated noise budget, FP doc and held-out backtest |
| 9 | Oracle cost | Defeats speedup | Debug/sampled only |

## Open gaps (not resolved by this pass)

- Whether Claude Code runs PostToolUse hooks for parallel tool calls concurrently was not verified; assume yes.
- No measurement of stat cost at kubernetes scale; the lazy-validation design in risk 2 assumes it is too high to do per hook (INFERRED).
- The exact fraction at which a bulk change should trigger a full rebuild needs the Phase 2 profile.
