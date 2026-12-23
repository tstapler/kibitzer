# Incremental / resident ArchModel: measurements, gates and decisions

Working document for the `arch-model-incremental` project (`project_plans/arch-model-incremental/`). It holds the measured baselines, the numeric gates every later story is checked against, and the spike results that fix ADR-003's thresholds. Labels: MEASURED = a command I ran, output recorded here; WORKING = a value from the plan or derived from measurements, pending owner sign-off; GAP = not measured, with the reason.

**Sign-off status: owner sign-off on every WORKING value below is still pending.** The values are what Stories 2-6 are built and checked against until the owner replaces them; replacing a value means editing this table and the "Source" column.

## Environment

- Host `onyx`: AMD Ryzen 9 7900X (12 cores, 24 threads), 61 GB RAM, NVMe, Linux 6.6. `nproc` = 24.
- Shared machine: other agents build and test concurrently. Load average during these runs was 10 to 40 (`uptime`). Single-run wall times varied by up to 1.5x between two runs of the same binary (stapler-squad 8.9 s vs 13.6 s); the tables below use the minimum of N runs with base and head alternating. A 5 percent wall-time gate is only meaningful on a quiet machine or with min-of-N.
- The export pipeline is single-threaded (`research/architecture.md`, (a)).
- Corpus clones (HEAD at measurement time, from `~/code/github.com`): ripgrep `3fce3b5` (237 tracked files), stapler-squad `d320c038c` (6,009), servo `7821ec2dd` (195,565), deno `60e01b1d` (14,836), kubernetes `0ba07e08` (31,261). `git ls-files | wc -l` for the counts. All five clones were already present; `scripts/clone-backtest-repos.sh` was not run.

## Harness: `scripts/arch-model-backtest.sh`

```
scripts/arch-model-backtest.sh ripgrep stapler-squad servo deno kubernetes
```

Builds `master` (a detached worktree under `~/.cache/kibitzer-arch-model-backtest/base`) and the current tree as release binaries in separate target dirs, runs `architecture export --include-private` on each repo with both, and prints wall time, peak RSS (`getrusage` of the child) and an output verdict. Env knobs: `ARCH_RUNS` (min of N), `ARCH_BASE_BIN` / `ARCH_HEAD_BIN` (skip builds), `ARCH_BASE_REV`, `ARCH_ENFORCE_GATES=1` (exit 1 when wall or RSS exceeds base x 1.05). Exit 1 and the first differing symbol or edge as `file:line` when output differs. Self-test: `scripts/arch-model-backtest-selftest.sh` (both validation C-2 tests pass).

Verdicts: `output: identical` is byte equality. `identical (canonical; byte order differs)` means the sorted symbol, edge and counter sets are equal but the bytes are not.

**Finding: export is not byte-deterministic on every repo.** Two runs of the *same* binary on stapler-squad and kubernetes produce different bytes but equal canonical sets (ripgrep, deno and servo are byte-identical run to run). The likely cause (INFERRED, not isolated) is `ArchModel::file_import_aliases`, a `BTreeMap<PathBuf, HashMap<..>>` whose inner `HashMap` serializes in random order (`src/arch_model.rs`, `file_import_aliases`). Story 2.2.2's "byte-identical export" criterion cannot hold on Go repos until that serialization is ordered, or the criterion has to be "canonical-identical". Raised for the owner; no code changed here.

## Baselines (Task 1.1.1b)

MEASURED with `ARCH_RUNS=3 scripts/arch-model-backtest.sh ripgrep stapler-squad deno` and `ARCH_RUNS=2 scripts/arch-model-backtest.sh servo kubernetes`. Base is `master` (`ae506fc`); head is the tree with Story 1.2.1 applied. Wall = min of N, RSS = min of N peak.

| Repo | Base wall (s) | Head wall (s) | Head/base | Base RSS (MB) | Head RSS (MB) | Output |
|---|---|---|---|---|---|---|
| ripgrep | 0.472 | 0.474 | 1.004 | 50 | 48 | identical |
| stapler-squad | 9.271 | 9.110 | 0.983 | 432 | 431 | identical (canonical) |
| deno | 12.555 | 12.318 | 0.981 | 412 | 412 | identical |
| servo | 59.877 | 56.166 | 0.938 | 1,395 | 1,395 | identical |
| kubernetes | 54.065 | 48.322 | 0.894 | 3,305 | 3,305 | identical (canonical) |

Compared with `research/architecture.md`: ripgrep 0.52 s and 55 MB there vs 0.47 s and 50 MB here; stapler-squad 14.1 s there vs 9.3 s here; servo 98.6 s there vs 59.9 s here; kubernetes 3.3 GB there vs 3,305 MB here. The research runs were taken under heavier machine load, so wall times here are the lower, quieter figures; RSS agrees within 10 percent.

Head/base below 1.0 on the large repos is machine noise (the same code ran in both), not a speedup: base and head differ only by Story 1.2.1's `Instant` brackets.

## Phase timings (Story 1.2.1)

`KIBITZER_ARCH_TIMING=1 kibitzer architecture export ...` prints one stderr line per phase; unset prints nothing extra. MEASURED on ripgrep (one run):

```
[kibitzer] timing import_graph.rust 179.5 ms
[kibitzer] timing walk 24.7 ms
[kibitzer] timing import_graph 179.5 ms
[kibitzer] timing read 2.0 ms
[kibitzer] timing parse 136.5 ms
[kibitzer] timing extract 111.3 ms
[kibitzer] timing resolve 0.6 ms
[kibitzer] timing overlay 0.0 ms
[kibitzer] timing serialize 2.8 ms
[kibitzer] timing other 0.7 ms
[kibitzer] timing total 458.2 ms
```

Research values for comparison: `import_graph` 203-212 ms, `build_model` 266-283 ms (here parse + extract + resolve = 248 ms). `extract` is the per-file loop minus `parse`, so it includes package keying, the generated-file check and the type-site and call-site passes. With timing on or off, the JSON output file is byte-identical and stdout differs only in the `--out` path.

Before/after (master vs head, `ARCH_RUNS=5` ripgrep, `ARCH_RUNS=3` stapler-squad): ripgrep 0.468 s vs 0.465 s (0.994), identical; stapler-squad 9.262 s vs 8.961 s (0.968), identical (canonical). Both within noise; the full five-repo run is in the table above.

## Numeric gates (Story 1.3.1)

| Gate | Value | Status | Source |
|---|---|---|---|
| SLO: hook end to end, warm, p95 (spawn, connect, handshake incl. 750 ms probe path, daemon update plus lookup, print) | <= 300 ms on ripgrep and servo | WORKING | plan; scale evidence: warm `kibitzer hook` Write round trip today is 32-35 ms (192 ms cold), `research/architecture.md` (a) finding 5 |
| Daemon-side update plus lookup, warm, p95 (reported as a component, never as the SLO) | <= 200 ms on ripgrep and servo | WORKING | plan; worst single file on ripgrep re-extracts in about 90 ms, an average file in about 2.4 ms (`research/architecture.md` (a) finding 4) |
| Abort deadline `architecture.hook_deadline_ms` | default 500 ms, at least 2.5x the 200 ms daemon-side value | WORKING | ADR-003 decision 6 |
| Time to first answer after the first hook of a session | <= 2 x the repo's full-build wall time | WORKING | formula from plan, values below |
| `NoAnswerYet` fraction over a session replay | <= 30 percent of queries | WORKING | plan |
| Full-export wall time | <= base x 1.05 on all five repos | WORKING | plan; needs a quiet machine or min-of-N (see Environment) |
| Full-export peak RSS (one gate) | <= base x 1.05 on all five repos; kubernetes <= 3.47 GB | WORKING | plan; base RSS in the table above (3,305 MB x 1.05 = 3,470 MB) |
| Update time | p95 <= SLO (300 ms end to end) on ripgrep and servo | WORKING | plan |
| Oracle gate | zero diffs | WORKING | plan |

Time-to-first-answer gate values (2 x the minimum full-build wall time measured above): ripgrep 0.94 s, stapler-squad 18.5 s, deno 24.6 s, servo 112 s, kubernetes 96.6 s. The plan's "stapler-squad about 28 s" came from the research's 14.1 s run under heavier load; with the quieter 9.3 s the formula gives 18.5 s. The ripgrep RSS cap of 57.8 MB in the plan (55 MB x 1.05) is looser than base x 1.05 = 52.5 MB from today's 50 MB baseline; the stricter relative gate applies.

**GAP: the end-to-end hook numbers (p50/p95/p99 per edit over a 100-edit replay through the real `kibitzer hook`, with the daemon-side component alongside) cannot be measured yet.** `scripts/arch-oracle-replay.sh --hook-path` is Task 2.1.1e and does not exist, and no resident model exists to query. The 300 ms and 200 ms values stay WORKING until Story 5.4.1 and 6.2.1 measure them; the evidence above only shows the budget is not obviously tight (an average edited file costs low single-digit ms of re-extraction, the worst ripgrep file about 90 ms, the existing hook round trip 32-35 ms).

## Stat-sweep spike (Story 1.4.1)

Method: `scratchpad` scripts, not kept (reproduction: the commands below). File lists from `git ls-files -z`. `stat` is `lstat` over every tracked file from a native Rust program (`std::fs::symlink_metadata`, 1 / 8 / 24 threads, scoped threads over contiguous chunks), 10 runs after a warm-up pass; git commands are timed from process spawn to exit via `subprocess`, 10 runs. Figures are p50 / p95 in ms. Python thread-pool stat timings were discarded: they were slower than serial (GIL and executor overhead), so they say nothing about parallel `lstat`.

**GAP: cold page cache.** Dropping caches needs root (`sudo -n` asks for a password), so only warm-cache numbers exist. Cold numbers on a large repo will be higher than every figure here; the rule below was applied to warm numbers and must be re-checked on a cold-cache machine before the default is trusted.

| Repo | Tracked files | `lstat` all, 1 thread | 8 threads | 24 threads | `git ls-files` (count) | `git ls-files --others --exclude-standard` | with 1,000 untracked | `git status --porcelain=v2 -z` |
|---|---|---|---|---|---|---|---|---|
| ripgrep | 237 | 0.4 / 0.7 | 0.2 / 0.3 | 0.3 / 0.4 | 4.2 / 5.2 | 4.9 / 5.6 | 6.9 / 7.2 | 5.4 / 7.3 |
| stapler-squad | 6,009 | 11.3 / 13.2 | 1.7 / 2.7 | 1.8 / 3.4 | 5.0 / 5.5 | 22.3 / 23.6 | 24.2 / 26.1 | 24.8 / 32.3 |
| kubernetes | 31,261 | 70.2 / 73.6 | 9.6 / 10.6 | 7.9 / 10.0 | 11.1 / 12.4 | 97.2 / 105.2 | 93.1 / 97.3 | 108.4 / 111.3 |
| servo | 195,565 | 427 / 458 | 59.7 / 63.8 | 41.0 / 42.5 | 47.8 / 49.6 | 248.6 / 257.2 | 244.3 / 254.6 | 284.1 / 299.3 |

The 1,000-untracked-file variant created `zz-kibitzer-spike-untracked/` with 1,000 one-byte files inside each clone and removed it afterwards (script printed `cleanup ok: True` for every repo); it adds about 2 ms on ripgrep and nothing measurable on the large repos, whose `--others` scan is dominated by walking the tree.

**Per-query stat set** (the edited file, files referencing its symbols, files defining the symbols it calls): 40 `lstat`s took p50 0.1 ms / p95 0.1 ms on every repo (warm). A few dozen stats per query are free next to the SLO.

**Warm-up size estimate:** `git ls-files` count time (p95) is 5.2 ms ripgrep, 5.5 ms stapler-squad, 12.4 ms kubernetes, 49.6 ms servo; cheap enough to run at warm-up to size the build.

### Applying the ADR-003 rule

Rule: the full sweep, (a) stat of the resident set plus (b) `git ls-files --others --exclude-standard`, runs on every query if it costs at most 40 ms at p95 (20 percent of the 200 ms daemon-side budget); otherwise it is rate-limited at `sweep_min_interval_ms`.

| Repo | Sweep p95, serial stat | Sweep p95, 8-thread stat | Decision |
|---|---|---|---|
| ripgrep | 0.7 + 5.6 = 6.3 ms | 5.9 ms | per-query |
| stapler-squad | 13.2 + 23.6 = 36.8 ms | 26.3 ms | per-query (serial is within 8 percent of the limit, so a loaded machine can cross it; use the 8-thread stat or the interval) |
| kubernetes | 73.6 + 105.2 = 178.8 ms | 115.8 ms | rate-limited |
| servo | 458 + 257.2 = 715 ms | 321 ms | rate-limited |

On every repo the `--others` listing is the larger term for the large repos once stat is parallel; the stat half is cheap. Levers outside this plan (git's untracked cache, fsmonitor) were not measured.

**Values written down (WORKING, derived, pending owner sign-off):**

- `architecture.sweep_min_interval_ms` = 5,000 ms. Basis: servo's 8-thread sweep is 321 ms at p95, so 5 s keeps the sweep under about 7 percent of one core on the largest repo, and about 2 percent on kubernetes (116 ms); it is also well above the 1 s order of a typical edit burst.
- `architecture.staleness_bound_ms` (T) = 15,000 ms, three sweep intervals, so a single skipped or slow sweep does not by itself trip `Skipped(StaleBeyondBound)`. This is a judgment, not a measurement (INFERRED).
- `architecture.sweep_bulk_fraction` = 0.002 (0.2 percent of the resident file set), with an absolute floor of 10 files and a cap of 100 files. Basis: at the profile's per-file cost (build_model 266 ms over 228 files on ripgrep = 1.2 ms; 8,832 ms over 5,982 on stapler-squad = 1.5 ms; 53,320 ms over 195,354 on servo = 0.27 ms, all `research/architecture.md`), the 100 ms half of the 200 ms daemon budget affords roughly 67 to 370 changed files per inline update; 0.2 percent of servo is 391 files and of stapler-squad 12, so the cap and floor keep the threshold inside that range. The earlier 5 percent figure is withdrawn: on stapler-squad it would be about 300 files, roughly 450 ms of re-extraction, over the budget. The floor and cap are my addition to the plan's single fraction; INFERRED from the per-file costs, not tested on a real checkout or rebase.

## Open items

- Owner sign-off on the WORKING values above (Task 1.3.1a), and a decision on the byte-determinism finding.
- Hook end-to-end p50/p95/p99 and the daemon-side component: measured by `scripts/arch-oracle-replay.sh --hook-path` once Task 2.1.1e exists.
- Cold-cache sweep numbers (needs root or a fresh boot).
- Incidence count (Story 1.5.1) is another worker's and not recorded here.

## Story 5.0.1 pre-registration (Task 5.0.1a)

Written and committed BEFORE any candidate output on the repos below was read or counted. Nothing in this section is changed after the commit that introduces it; any later deviation is recorded in a separate "Deviations" subsection with its reason.

### The bar

- **FP bar (held-out sample only):** one-sided 95 percent Clopper-Pearson upper bound on the FP rate of at most 30 percent, i.e. `P(X <= x | p = 0.30) <= 0.05`. Allowed FP count `x` by held-out `n` (computed with `math.comb`, exact binomial CDF): n=32 -> 4 (CDF 0.0189; 5 would be 0.0510), n=40 -> 6, n=48 -> 8, n=56 -> 10, n=64 -> 12, n=80 -> 16, n=96 -> 21.
- **Noise bar:** at most 1 finding per 50 edits on the `kibitzer check backtest <name>` transcript replay (`~/.claude/projects/*/*.jsonl`). The prototype gates only remove findings from the shipped checker's output, so the shipped checker's replay count is a valid upper bound on the prototype's.
- **Viability for held-out (selection sample only):** a candidate proceeds to the held-out sample if its selection-sample observed FP rate is at most 30 percent (n=32: at most 9 FP; n=64: at most 19 FP). This is a screening rule, not the bar.
- **Stricter feature-envy rung:** the prototype plus a dominant-target ratio of at least 5:1 and zero unresolved edges from the symbol, selection sample n >= 64. If the selection corpus yields fewer than 64 findings for this rung, the shortfall is reported and the rung counts as "unable to produce a usable volume (not cleared)".

### Sample split (Go repos in `~/code/github.com`, fixed by name, not by output)

Selection corpus, in the order repos are added until the sample size is reached: `kubernetes/kubernetes`, `tstapler/stapler-squad`, `hashicorp/nomad`, `hashicorp/terraform`, `hashicorp/vault`, `istio/istio`, `argoproj/argo-cd`, `helm/helm`, `grafana/grafana`, `cockroachdb/cockroach`.

Held-out corpus, never run during selection, in the order repos are added: `prometheus/prometheus`, `etcd-io/etcd`, `traefik/traefik`, `tailscale/tailscale`, `minio/minio`, `containerd/containerd`, `go-gitea/gitea`, `rclone/rclone`, `syncthing/syncthing`. A candidate that fails its held-out check consumes the held-out repos it was measured on; the next candidate gets the next unused repos from this list.

The earlier feature-envy project's held-out repos (`cli/cli`, `caddyserver/caddy`, `hashicorp/consul`) and its tuning repos (`kubernetes/kubernetes/pkg` and `staging`, stapler-squad) are not reused as held-out here. `kubernetes/kubernetes` and stapler-squad re-appear in the selection corpus only.

Scope: Go only for every candidate (feature-envy is Go only; TS/JS is not measured, so a TS/JS result for `unreferenced-private-symbol` and `single-call-site-delegation` is a GAP).

Sampling: pool all findings of a candidate over the selection repos (or held-out repos), sort by `repo/file:line`, draw `random.Random(seed).sample(list, n)` (seed 20261222 for selection, 20261223 for held-out, n = 32 or 64 per the rung; all findings if fewer). Each sampled finding is triaged by reading the flagged code at the pinned commit and recording a one-line reason via `scripts/backtest-triage.py mark`.

### Candidate order and definitions

1. `feature-envy` (Go) as shipped, `kibitzer check architecture feature-envy <repo>`.
2. `feature-envy` plus the offline write-mode prototype gates (script under `scripts/`, post-filters over the shipped findings and the batch `ArchModel` export): resolved edges only (a call edge counts only when `resolved`), no unresolved non-external call edge from the symbol, no shared-id collision (the symbol id is declared in one file only), not generated, not test, dominant target is not an interface, delegation and orchestrator guards (already inside the shipped check).
2b. Stricter rung: candidate 2 plus dominant-target ratio at least 5:1 (accesses to the dominant foreign type versus the sum of all other foreign accesses plus own-receiver accesses, counted from the finding's own numbers) and zero unresolved edges (no unresolved call edge and no unresolved type edge from the symbol).
3. `unreferenced-private-symbol`.
4. `single-call-site-delegation`.

Triage rubric (written before judging): feature-envy is a true positive when moving the method onto (or into the file of) the dominant foreign type is a refactor a reviewer would plausibly accept; a false positive when the method is an endpoint, mapper, orchestrator, logger or adapter whose job is to read the other type, or the counts are an artifact. `unreferenced-private-symbol` is a true positive when a whole-repo word search (non-vendored, tests included) finds no use of the name other than its declaration, and no interface satisfaction, linkname, reflection or generated use explains it; false positive otherwise. `single-call-site-delegation` is a true positive when the function is a pure forwarder with exactly one non-test call site and inlining it reads simpler; false positive when there are several call sites, it satisfies an interface or is used as a value, or the name carries real meaning (public seam, test hook). `needs_discussion` counts as a false positive for the bar.

### Pre-registered pivot

If no candidate clears the bar, OR the only survivor is a non-placement check and the owner declines it, then (1) the resident model stays behind `architecture.incremental=false` (default OFF) and no hook check ships; (2) the deliverable is relabelled from "architecture checks on every write" to "faster full export (one parse per file, deterministic order) plus an incremental resident model for later MCP/LSP/export use", a different value claim whose consumers (MCP/LSP adoption) are follow-up work outside this project; (3) the requirements' third success metric is reported unmet in the PR; (4) Story 5.3.1 is skipped and Stories 5.2.1-5.4.1 are deferred; (5) whether Epics 3-4 proceed at all under the relabelled claim is owner decision D-1(a), required before Epic 3 starts. If only `unreferenced-private-symbol` (or any non-placement check) clears, the placement goal is declared unmet and shipping it is escalated to D-1.

### Deviations

(none yet)

## Single-parse `FileFacts` and `assemble` (Stories 2.2.1 and 2.2.2)

Pure refactor: the full build is now `assemble(extract_all(files))` with one tree-sitter parse per file (`src/file_facts.rs`, `src/arch_assemble.rs`). The import graph is resolved from the raw imports in the same facts instead of a second parse (`import_graph::extract_import_part` / `graph_from_parts`; the old `import_graph::build` stays for callers that pass a prebuilt graph and for the legacy switch below).

MEASURED with `ARCH_BASE_REV=7e28b4c ARCH_RUNS=2 scripts/arch-model-backtest.sh stapler-squad deno servo kubernetes` and `ARCH_RUNS=3 ... ripgrep`. Base `7e28b4c` is the commit immediately before this change (oracle only), head is the working tree. Wall = min of N, RSS = min of N peak.

| Repo | Base wall (s) | Head wall (s) | Head/base | Base RSS (MB) | Head RSS (MB) | Output |
|---|---|---|---|---|---|---|
| ripgrep | 0.488 | 0.334 | 0.684 | 48 | 22 | identical (bytes) |
| stapler-squad | 9.227 | 7.158 | 0.776 | 431 | 291 | identical (canonical; byte order differs) |
| deno | 13.110 | 12.807 | 0.977 | 412 | 369 | identical (bytes) |
| servo | 61.330 | 45.424 | 0.741 | 1,394 | 1,344 | identical (bytes) |
| kubernetes | 43.838 | 34.478 | 0.786 | 3,305 | 938 | identical (canonical; byte order differs) |

Gates (Story 1.3.1, plan Story 2.2.1): wall at most base x 1.05 and peak RSS at most base x 1.05 on all five repos; ripgrep at most 57.8 MB, kubernetes at most 3.47 GB. All five pass with margin (head is faster and smaller everywhere). Java, Python, Go, TS and Rust fixtures (`testdata/arch-oracle/*`, copied outside the repo so `find_config` does not climb into it) are byte-identical base vs head.

Explanation of the faster, smaller head (INFERRED from the code diff, not separately profiled): the old Go/JS/Java/Python/Rust import-graph builders kept every parsed tree and source of a language alive until their second pass, then `build_model` parsed everything again and cloned the raw call-site vector, the field-access site vector and `import_graph.edges`. The new path parses once, drops each tree after extraction, moves the vectors, and clones the call sites only when a SCIP overlay needs them. Wall time falls because the import-graph parse is gone.

Byte-identity clarification (coordinator, Epic 1 gap 3): the export is not byte-deterministic on Go repos (two runs of the pre-change binary differ in bytes but are canonically equal), so the pure-refactor proof is (a) canonical equality on all five repos and (b) byte equality where the pre-change export is itself deterministic (ripgrep, deno, servo and the five fixtures: verdict `identical` with no "byte order differs" note). The cause is probably the inner `HashMap` of `file_import_aliases` (INFERRED); it is an output change owned by Story 2.2.3 and is not fixed here.

Deviations from plan.md, with reasons:

- `FileFacts` carries the file's own `PackageKey` (and, for Go/Java/Kotlin, the file's package identity computed with the per-run `go.mod` memo), not a package-independent form. Symbol ids and site ids embed the key and a second parse is forbidden, so a package-independent form would need a stamping pass over every id-bearing field. The key is still a pure function of the file (path, package clause, `go.mod` on disk); a package-clause change is `RebuildRequired(PackageClauseChanged)` in Epic 3 anyway.
- `PackageKey`, `SymbolId`, `CalleeName` are newtypes at the facts/sidecar seam; `symbol_extract` internals (`build_id` and the site extractors) still take `&str`, so the "does not type-check" example is not enforced there.
- `resolve_in` and the other `resolve_*` passes are `pub(crate)` but stay in `arch_model.rs` (moving ~400 lines with their tests was out of scope for a pure refactor); `assemble`, the accumulation pass and `NameSidecar` live in `arch_assemble.rs`.
- The legacy switch `KIBITZER_ARCH_LEGACY_BUILD=1` (Task 2.2.2e) selects the old two-parse path in `build_model_from_files` and `architecture export`; its test exercises the internal `legacy` argument (`build_model_from_files_mode`) rather than the env var, because setting a process-wide env var in a parallel test run is racy.
- `extract_file_facts_should_match_old_loop_...ripgrep_defs_rs_fixture` is replaced by the corpus backtest above (ripgrep byte-identical); a 246 KB copy of `defs.rs` was not vendored.
- A Rust file over a syntax cap that the import graph still needs is parsed a second time (plain parse), because the capped parser discards its tree; the parse counter is 1 for every other file.

File sizes (`wc -l`): `src/arch_model.rs` 3,570 -> 3,375 (shorter); `src/architecture_checks.rs` 2,727 -> 2,727 (unchanged).
