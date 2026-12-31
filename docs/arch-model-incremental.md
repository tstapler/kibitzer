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

**Finding: export is not byte-deterministic on every repo.** Two runs of the *same* binary on stapler-squad and kubernetes produce different bytes but equal canonical sets (ripgrep, deno and servo are byte-identical run to run). The likely cause (INFERRED, not isolated) is `ArchModel::file_import_aliases`, a `BTreeMap<PathBuf, HashMap<..>>` whose inner `HashMap` serializes in random order (`src/arch_model.rs`, `file_import_aliases`). Story 2.2.2's "byte-identical export" criterion cannot hold on Go repos until that serialization is ordered, or the criterion has to be "canonical-identical". Raised for the owner; no code changed in Epic 1. Superseded: cause confirmed and fixed in Story 2.2.3 (see the byte-determinism entry below).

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

- Owner sign-off on the WORKING values above (Task 1.3.1a). The byte-determinism finding is superseded by Story 2.2.3 (fixed).
- Hook end-to-end p50/p95/p99 and the daemon-side component: measured by `scripts/arch-oracle-replay.sh --hook-path` once Task 2.1.1e exists.
- Cold-cache sweep numbers (needs root or a fresh boot).
- Incidence count (Story 1.5.1): recorded in `project_plans/arch-model-incremental/implementation/progress/incidence.md` and ADR-004 (2 of 587 resolved edits).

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

Recorded after the pre-registration commit `45e64d9`; none changes the bar or the held-out list.

1. **Ratio unit.** The 5:1 dominant-target ratio is computed per dominant foreign type from the finding's own counts (dominant accesses versus all other foreign accesses plus own-receiver accesses), not per foreign file, because the shipped finding text carries per-type counts only. Task 5.3.1a inherits this definition.
2. **Field-edge gate is vacuous.** `field_accesses` carry no `resolved` flag, so "zero unresolved field edges" cannot be tested; the stricter rung's extra gate is "no unresolved type edge from the method id", which is also vacuous in practice (0 findings were removed by it). The binding gate in both rungs is "no unresolved call edge from the method".
3. **First candidate 3 and 4 draw discarded.** The first seeded draw for `unreferenced-private-symbol` and `single-call-site-delegation` did not apply the pre-registered Go-only scope (it contained minified JS, vendored `.cjs` and docs assets). I viewed 11 of those 32 entries only to see that they were non-Go, assigned no verdicts, and redrew with the same seed from the `.go`-restricted pool (330 and 1,263 findings). Only the second draw was triaged.
4. **Selection corpus exhausted.** Candidate 2 yielded 29 findings and the stricter rung 13 over all ten selection repos, below n = 32 and n = 64. Per the pre-registered rule the whole pool was triaged and the shortfall is reported rather than filled from the held-out list.
5. **Judge.** One reviewer (the implementing agent) read the code and labelled every finding; the independent-judge protocol in `docs/backtest-triage/README.md` was not run. `needs_discussion` verdicts were counted as FP, as pre-registered.

## Story 5.0.1 results (Tasks 5.0.1b, 5.0.1c, 5.0.1f)

Run 2026-12-22 on host `onyx`. Binary: kibitzer built from `e8403eb` plus the Story 5.1.1a working tree for feature-envy parity only; every candidate number below comes from the pre-change binary (`~/.cache/kibitzer-5-0-1/kibitzer-base`). Commands per repo: `kibitzer check architecture <checker> <repo>` and `kibitzer architecture export --include-private`; gates by `scripts/arch-feature-envy-gates.py` (offline, not shipped behaviour); samples by `scripts/arch-feature-envy-gates.py sample --seed 20261222`; verdicts in `docs/backtest-triage/<owner>-<repo>/<rule>.jsonl` (one line each, `permalink` pinned to the commit read). Selection repos at: stapler-squad `d320c038c`, kubernetes `0ba07e086`, nomad `df630b26e`, terraform `44fcc1316`, vault `7649ad40d`, istio `d0f7ef54a`, argo-cd `4e6829804`, helm `9b88efd62`, grafana `e40de7898`, cockroach `d30c905ff`.

### Volume (findings over the ten selection repos, Go)

| Candidate | Findings | Note |
|---|---|---|
| 1. feature-envy as shipped | 666 | cockroach 308, grafana 97, nomad 75, vault 70, terraform 44, kubernetes 37, istio 17, argo-cd 14, stapler-squad 2, helm 2 |
| 2. + write-mode gates (prototype) | 29 | 637 of 666 fail "no unresolved call edge" (537 fail the 5:1 ratio), 0 by shared-id, 0 by interface target |
| 2b. stricter rung (5:1, zero unresolved) | 13 | needs n >= 64: shortfall, rung cannot produce a usable volume |
| 3. unreferenced-private-symbol (Go only) | 330 | after dropping 1,305 JS/TS findings (minified and vendored files dominate) |
| 4. single-call-site-delegation (Go only) | 1,263 | |

The "no unresolved call edge" gate fails 96 percent of feature-envy findings (637 of 666) because most method bodies contain at least one call the heuristic resolver leaves unresolved (the stapler-squad export has 142,634 unresolved against 55,519 resolved call edges). A write-time check gated this strictly is nearly silent.

### Selection-sample triage (every finding read in the checked-out source)

| Candidate | n | TP | FP | FP rate | One-sided 95% upper bound | Findings per 50 edits (transcript replay) | Verdict |
|---|---|---|---|---|---|---|---|
| 1. feature-envy shipped | 32 | 0 | 32 | 100% | 100% | n/a (single-file replay; 0 of 1,153 snapshots, cannot see cross-file signals) | fails viability |
| 2. prototype gates | 29 (whole pool) | 1 | 28 | 96.6% | 99.8% | n/a (single-file replay) | fails; n < 32 |
| 2b. stricter rung | 13 (whole pool) | 1 | 12 | 92.3% | 99.6% | n/a (single-file replay) | fails; n < 64 |
| 3. unreferenced-private-symbol | 32 | 7 | 25 | 78.1% | 89.3% | 0.22 (5 new findings) to 0.56 (13 incl. pre-existing) | fails viability |
| 4. single-call-site-delegation | 32 | 1 | 31 | 96.9% | 99.8% | n/a (single-file replay) | fails viability |

Viability screen (pre-registered): at most 9 FP of 32 (30 percent). No candidate came within 15 FP of it, so no candidate went to the held-out sample, and **the held-out repos (`prometheus/prometheus`, `etcd-io/etcd`, `traefik/traefik`, `tailscale/tailscale`, `minio/minio`, `containerd/containerd`, `go-gitea/gitea`, `rclone/rclone`, `syncthing/syncthing`) were never run**. Number of candidates tried: 4 (5 rungs).

Sensitivity: counting every `needs_discussion` as a true positive moves candidate 1 to 31/32 FP, candidate 2 to 27/29, candidate 2b to 11/13 and candidate 4 to 26/32; none gets near 30 percent. Candidate 2's 29 findings include candidate 1's sample entry `trackPlanningStats`, judged identically in both.

What the false positives are (feature-envy, 59 of 60 distinct findings judged): RPC endpoint request builders (nomad), planner visitors and `Replica` methods (cockroach), `Format(ctx)` formatter methods, mappers between wire and domain structs, interface implementations, and optimizer rule helpers. The gates cannot see "this method is the type's declared job", the same cause as the earlier project's 87.5 to 93.75 percent (`project_plans/feature-envy-detection/decisions/validation.md`). The one true positive (`genValidations.hasValidationsImpl`, kubernetes) is a recursive walk over `typeNode` that uses its receiver only to recurse.

Candidate 3's 25 FPs: 15 are called from generated code (13 `build<Op>Props` methods called from optgen output that is gitignored, one template method, one forwarding method), 5 are cross-file calls the checker missed, 3 are linter or analyzer fixtures, 1 is an `!enterprise` stub, 1 is a ruleguard rule loaded by name. Its 7 true positives are dead test helpers (a whole-repo word search finds only the declaration), a real but low-value finding, and not placement advice.

Candidate 3 write-time evidence (transcript replay, single-file model, `--only-new`): 5 findings of 1,153 snapshots; `extractSelectors` is a VERIFIED false positive (defined in `postcss.config.js`, used from `postcss.shared.js`), the four `prompt_sections.go` helpers (`forSeed`, `forItem`, `forItemID`, `onFailSection`) are UNVERIFIED (no such symbol exists in the current checkouts). Without `--only-new`, 6 more findings repeat `registerOwnerActionTools`, a VERIFIED false positive (called from `tool_modules.go`). The replay noise bar (at most 1 per 50 edits) is met by every candidate, but it measures nothing for cross-file checks and is binding only as the plan says.

### Limits and gaps

- Go only; TS/JS and Rust were not measured (Rust has no call edges, TS/JS candidates were dominated by minified files).
- One reviewer, one pass; the independent-judge protocol was not run (Deviation 5).
- The transcript replay builds the model from one reconstructed file, so candidates 1, 2 and 4 cannot fire there; "0 per 50 edits" would be absence of signal, not evidence of low noise.
- Triage permalinks are pinned to the clone commits above; the clones are shallow and must not be re-pulled before the records are re-read.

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

Byte-identity clarification (coordinator, Epic 1 gap 3): the export is not byte-deterministic on Go repos (two runs of the pre-change binary differ in bytes but are canonically equal), so the pure-refactor proof is (a) canonical equality on all five repos and (b) byte equality where the pre-change export is itself deterministic (ripgrep, deno, servo and the five fixtures: verdict `identical` with no "byte order differs" note). The cause is probably the inner `HashMap` of `file_import_aliases` (INFERRED); it is an output change owned by Story 2.2.3 (fixed there; superseded).

Deviations from plan.md, with reasons:

- `FileFacts` carries the file's own `PackageKey` (and, for Go/Java/Kotlin, the file's package identity computed with the per-run `go.mod` memo), not a package-independent form. Symbol ids and site ids embed the key and a second parse is forbidden, so a package-independent form would need a stamping pass over every id-bearing field. The key is still a pure function of the file (path, package clause, `go.mod` on disk); a package-clause change is `RebuildRequired(PackageClauseChanged)` in Epic 3 anyway.
- `PackageKey`, `SymbolId`, `CalleeName` are newtypes at the facts/sidecar seam; `symbol_extract` internals (`build_id` and the site extractors) still take `&str`, so the "does not type-check" example is not enforced there.
- `resolve_in` and the other `resolve_*` passes are `pub(crate)` but stay in `arch_model.rs` (moving ~400 lines with their tests was out of scope for a pure refactor); `assemble`, the accumulation pass and `NameSidecar` live in `arch_assemble.rs`.
- The legacy switch `KIBITZER_ARCH_LEGACY_BUILD=1` (Task 2.2.2e) selects the old two-parse path in `build_model_from_files` and `architecture export`; its test exercises the internal `legacy` argument (`build_model_from_files_mode`) rather than the env var, because setting a process-wide env var in a parallel test run is racy.
- `extract_file_facts_should_match_old_loop_...ripgrep_defs_rs_fixture` is replaced by the corpus backtest above (ripgrep byte-identical); a 246 KB copy of `defs.rs` was not vendored.
- A Rust file over a syntax cap that the import graph still needs is parsed a second time (plain parse), because the capped parser discards its tree; the parse counter is 1 for every other file.

File sizes (`wc -l`): `src/arch_model.rs` 3,570 -> 3,375 (shorter); `src/architecture_checks.rs` 2,727 -> 2,727 (unchanged).

## Story 2.2.3: `PathOrder` and its before/after backtest (MEASURED 2026-12-22)

**Change.** `arch_assemble::path_order_key` (bytewise repo-relative path string, `/` separators, `str::cmp`) orders the files in: `assemble` (stable sort of the `FileFacts`, so all seven passes see sorted paths), `build_repo_model` (input paths, so `graph_from_parts` pushes `import_edges` in sorted order), and the legacy `build_model_from_files_mode` / `collect_repo_files_timed` (input to `import_graph::build`). Also `ArchModel::file_import_aliases` now serializes its inner `HashMap` in key order (`serialize_sorted_aliases`); the in-memory type is unchanged.

**Byte-determinism (Epic 1 gap 3): fixed.** Cause confirmed as the `file_import_aliases` inner `HashMap`: before, two runs of the pre-change binary differed in bytes on stapler-squad and kubernetes (the backtest verdict "canonical; byte order differs" on both); after, two runs of the head binary are byte-equal on all five repos (ripgrep, stapler-squad, deno, kubernetes, servo; same path form on both runs).

**Premise that did not hold.** The plan says a tracked-only tree is unchanged by the sort because git emits bytewise order. The walker does not emit git order: `check::git_visible_files` ends with `files.sort()` on `PathBuf`, which is component-wise (`foo/x.go` before `foo.go`, and `a-b/x` before `a/x`). So the old order was `PathBuf::cmp` for tracked and untracked files alike (untracked files never trailed), and switching to bytewise changes order on clean checkouts too. Positions where the two orders differ in `git ls-files --cached --others` order: ripgrep 10 of 237, stapler-squad 292 of 6,009, deno 1,435 of 14,836, kubernetes 559 of 31,261, servo 51,242 of 195,565.

**Backtest.** Base = `54892c5` (Story 2.2.2 head), head = this change, `scripts/arch-model-backtest.sh` with `ARCH_BASE_REV=54892c5`, `architecture export --include-private`, one run per side. Case 1: `git clone` of each repo's HEAD (tracked files only). Case 2: a reflink copy of case 1 plus 90 untracked files per repo (45 source files copied twice: `0u_<name>` sorting before the original, with Go `string` fields rewritten to `int` so cfg-twin ties have different values, and `<stem>_u.<ext>` sorting after it; kubernetes 88, two ignored by `.gitignore`). Differences below were classified by `analyze.py` (scratchpad; per top-level section: byte-equal, order-only multiset-equal, or set-different).

| repo | case 1 (clean) | case 2 (+untracked) |
|---|---|---|
| ripgrep | byte-identical | byte-identical |
| stapler-squad | order-only: `call_edges` (pass 5) | order-only: `call_edges` |
| deno | order-only: `call_edges`, `type_edges` (pass 5), `pruning.files_with_parse_errors` | same |
| kubernetes | order-only: `call_edges`, `field_accesses`, `type_edges` (pass 5), `import_edges` (pass 7) | same |
| servo | order-only: `call_edges`, `type_edges` (pass 5), `import_edges` (pass 7), `pruning.files_with_parse_errors` | same |

No section has a set difference in any run: no tie-case value changed (`struct_field_types`, `package_short_names`, `by_package`, promoted-field owner), `PackageNode.files`/`symbols` are order-identical, counters and `pruned_symbol_ids` are equal. The injected twins changed no output (INFERRED reason: `0u_`/`_u` names sort the same under both comparators within one directory, and the old code did not trail untracked files). Verdicts from the script: ripgrep identical; stapler-squad and kubernetes "identical (canonical; byte order differs)" in both cases; servo and deno "DIFFERENT" only because the script's canonical diff compares `pruning.files_with_parse_errors` as an ordered list.

Attribution: every difference is the old `PathBuf` component-wise order versus bytewise `PathOrder` reaching the edge `Vec`s (pass 5, `call_edges`/`field_accesses`/`type_edges`), the `import_edges` `Vec` (pass 7) and `files_with_parse_errors` (an eighth order-dependent `Vec`, not in ADR-002's list of seven; it follows the same file order). Evidence is the inversion counts above (zero set differences, order changes only where the two comparators disagree, ripgrep's output unaffected despite 10 inversions because none of them reorders anything it emits), not a per-edge trace.

Unit coverage: `src/arch_model_oracle.rs` `oracle_should_agree_on_path_order_when_inputs_permuted_or_untracked_file_added` and six `path_order_should_*` tests (cfg twin field types, differing package names, type vs interface by_package kind, differing embeds, `foo.go` vs `foo/x.go`, untracked-to-tracked move). Mutation check: removing the `PathOrder` sort in `build_model_from_files_mode` fails 5 oracle tests and replacing the comparator fails 1; removing the sort inside `assemble` alone fails none of them, because every oracle entry point already sorts. `assemble_should_equal_sorted_input_result_when_facts_arrive_reversed` covers that sort and fails with it removed. `export_should_serialize_file_import_aliases_in_key_order_when_a_file_has_many_aliases` covers the alias serializer (the fixtures have at most one alias per file) and fails with `serialize_with` removed.

Timing (single run, gates not enforced here): clean wall ratio 0.90 (ripgrep), 0.98, 0.91 (servo), 1.03 (deno), 0.90 (kubernetes); with untracked 0.94, 1.12 (stapler-squad), 0.92, 1.15 (deno), 1.04. The 1.12 and 1.15 are single-run noise candidates and are not re-measured.

## Story 5.1.1a: owned `EdgeIndex` parity (MEASURED 2026-12-22)

`EdgeIndex` moved from `src/feature_envy.rs` to `src/edge_index.rs` as an owned index (ids are `String` aliased `SymbolId`, no borrow of `ArchModel`), with incoming edges and a type-to-methods map added and `remove_file` / `add_model_file` for per-file maintenance. `scripts/feature-envy-parity.sh <base-bin> <head-bin> <repo>...` (the `fan-in-out-backtest.sh` pattern) runs the batch `feature-envy` check with the pre-change and post-change binaries and requires byte-identical output. Result: identical on stapler-squad (2 findings), kubernetes (37), ripgrep, deno and servo (0 each; Go-only check), and on the nine other Go repos of the Story 5.0.1 selection corpus (nomad 75, terraform 44, vault 70, istio 17, argo-cd 14, helm 2, grafana 97, cockroach 308; 666 findings in all), compared against the saved pre-change output. Not measured: the per-file maintenance path inside `ModelState` (Story 5.1.1b, gated).

## Resident model (Epics 3 and 4, MCP queries)

Off by default (ADR-004, D-1(a), option (i)). Opt a repo in with `.kibitzer/inspect.json`:

```json
{ "architecture": { "incremental": true } }
```

When on, the MCP tools `list_architecture_symbols`, `get_architecture_node`, `list_callers`,
`list_callees`, `list_supertypes`, `list_subtypes` and `get_impact` ask the daemon. The daemon
keeps one model per repo root, re-reads only the files that changed, and patches the model in
place. Whenever it cannot answer, the MCP server computes the answer the old
way, so the tool output does not depend on the setting. No hook check reads the model: a hook only pre-warms it (the daemon starts the build after an
edit to a source file in an opted-in repo, so the first query finds it ready).

### Keys (under `architecture`)

| Key | Default | Meaning |
|---|---|---|
| `incremental` | `false` | Opt in. |
| `resident_budget_mb` | 2048 | A repo's own model may not exceed it; all models together may not exceed the largest value among loaded repos. Capped at 8192. |
| `resident_idle_minutes` | 30 | An unused model is dropped after this (1 to 1440). |
| `query_deadline_ms` | 500 | Wait for a busy model before falling back. |
| `warmup_concurrency` | 1 | Warm-ups at once. |
| `oracle_shadow_updates` | 50 | Each of a model's first N updates is compared with a full build. |
| `oracle_sample_every` | 100 | After that, one update in N (0: never). |
| `sweep_bulk_fraction` | 0.2 | A sweep finding more changed files than this fraction (floor 50) rebuilds in the background. |
| `sweep_min_interval_ms` | 5000 | On a repo whose walk for new files takes over 40 ms, skip it for this long while nothing shows a change. 0: walk on every query. Capped at half of `staleness_bound_ms`. |
| `staleness_bound_ms` | 15000 | An answer whose last walk is older than this is refused. |

### Freshness

Every query stat-checks every tracked file and manifest, so edits and deletes are always seen.
The walk that discovers new files also runs when `HEAD`, the index, the checked-out ref,
`packed-refs` or `.git/info/exclude` change, or when a directory holding source (or its
`.gitignore`) changes. While the walk is skipped, two changes wait for the next one, at most
`sweep_min_interval_ms` later: a file created in a directory that held no walked file, and an
edit to `core.excludesFile`.

### When the batch path answers

`kibitzer status` counts resident answers and fallbacks, by reason.

| Reason | Meaning | What to do |
|---|---|---|
| `daemon_not_running`, `no_answer_yet` | Daemon or model still starting | Nothing |
| `warmup_busy` | Another repo is warming | Nothing |
| `deadline_exceeded` | The model was busy longer than `query_deadline_ms` | Raise the key if frequent |
| `too_large`, `over_budget` | Estimated or actual size exceeds the budget | Raise `resident_budget_mb`, or turn the model off |
| `overlay_covered` | The repo configures a SCIP index, which the resident path does not apply | Nothing |
| `disabled` | An oracle divergence, or 3 panics in 10 minutes | `kibitzer status --reset`; report a divergence as a bug |
| `untrusted`, `untrusted_socket` | Repo root or daemon socket is not owned privately by you | Fix ownership |
| `daemon_too_old` | An older daemon was retired | Nothing |
| `daemon_version_mismatch` | The daemon is newer than this MCP server | Restart the MCP server |
| `stale_beyond_bound` | The sweep itself took longer than `staleness_bound_ms` allows | Raise the key if frequent |
| `unsupported_language` | The repo holds no source the model reads | Nothing |
| `daemon_wedged`, `bad_reply`, `build_failed`, `panicked` | The daemon failed | Report it; the daemon discards its own output |

### How it differs from the plan

- **The import graph is not patched.** It is recomputed from cached per-file import lists when
  one file's list or presence changes. Above 16 changed files a sweep reassembles the model
  instead of patching it file by file. Patching a Python file whose symbols or base classes
  changed re-resolves every Python file.
- The walk is skipped on directory stamps and the git fence; the plan's `git ls-files --others`
  comparison and per-target stats are replaced by a stat of every tracked file.
- Pre-warm runs on a hook the running daemon serves, so the first hook after a daemon start
  does not pre-warm. It is not retried for 60 s for a repo that got no slot.
- The two-writers test is inline in `src/arch_resident_tests.rs` (the crate has no library for
  `tests/` to force a slow walk through).
- `--hook-path` measures; there is no hook check.
- One model slot per repo root, not per `(repo, include_private)` (ADR-001).
- A SCIP overlay is a fallback, not cached in the daemon (Task 3.3.1d's sanctioned option).
- The size estimate uses source bytes.
- The oracle runs off-thread, one comparison at a time, so not every update in the early window
  is compared when updates arrive faster than full builds finish.
- Added beyond the plan, for the first consumer (MCP queries): the daemon query request, the
  MCP fallback, and the query counter in `kibitzer status`.
- Known gaps: a file skipped for the Rust time cap stays skipped until it changes (the oracle
  can then report a divergence); two file names that differ only in non-UTF-8 bytes share one
  entry; two spellings of one repo path get two slots; a repo's own config sets the budget that
  bounds all slots.
- Import targets are matched by their spelling as well as their canonical path (fixed
  2026-12-31). Matching by canonical path alone consulted the disk each time the graph was
  recomputed, so a TS, JS or Python edge was lost when its target was briefly renamed away while
  an importer changed, and nothing recomputed it once the target returned unchanged. A target
  reachable only through a symlink can still be lost that way.
- A changed Java or Kotlin file that alters anything the type-aware resolver reads re-resolves
  the calls of every Java and Kotlin file.
- Not built: Epics 5 and 6.

### Adoption target (accepted by the owner 2026-12-30, unchanged)

Measured with `kibitzer status` over any 14 days with at least 100 MCP architecture queries from
opted-in repos:

1. at least 90% answered by the resident model,
2. resident p95 at most 500 ms,
3. zero oracle divergences.

Missing 1 or 2 means fixing the cause or removing the feature; any divergence already disables
the repo. If no repo is opted in, or fewer than 100 queries arrive in 14 days, the target is not
measurable and the consumer assumption (ADR-004) should be revisited. The counter is a local
log (`arch-mcp-queries.jsonl` in the cache directory, not rotated).

### Measurements (MEASURED 2026-12-30, final code; earlier runs 2026-12-24 and 2026-12-27)

One shared machine at 1-minute load 21 to 45, against 10 to 57 for the earlier runs. Times are
noisy and the two sets are not a controlled before/after comparison. "Before" is the first
version of this branch, which reassembled the model and walked the tree on every query.

**Real MCP stdio, resident against batch**
(`scripts/arch-resident-e2e.py <kibitzer> <repo> [rounds]`): the same edits and queries on two
clones, one opted in. Times in ms, p50 / p95.

| Repo (tracked source) | Answers compared, differing | Resident | Batch | Resident after an edit | Batch after an edit | First resident answer |
|---|---|---|---|---|---|---|
| ripgrep (1.9 MB), 20 rounds, before | 104, 0 | 29 / 41 (n=84) | 721 / 773 | 44 / 68 (n=20) | 735 / 784 | 2.0 s |
| ripgrep, final | 104, 0 | 36 / 46 (n=84) | 895 / 1168 | 40 / 64 (n=20) | 955 / 1116 | 2.2 s |
| stapler-squad (19.4 MB), 8 rounds, before | 44, 0 | 209 / 434 (n=36) | 7245 / 10050 | 498 / 727 (n=8) | 7379 / 11181 | 15.0 s |
| stapler-squad, final | 44, 0 | 250 / 590 (n=36) | 9871 / 12999 | 299 / 360 (n=8) | 10774 / 11889 | 20.6 s |

The stapler-squad resident p95 of 590 ms (n=36) is over the 500 ms target. The script runs a
batch query of about 10 s between resident queries, so each of them walks the tree again.

**Repeated runs on stapler-squad** (MEASURED 2026-12-31 at `70423594`, stapler-squad
`d320c038c`, 24 CPUs, five rounds of the two scripts above alternated; load is the 1-minute
average at the start and end of each run, not sampled in between). Resident times in ms.

| Run | MCP script: load | p50 / p95 (n=36) | after edit p95 (n=8) | Hook replay: load | query p50 / p95 / p99 (n=100) |
|---|---|---|---|---|---|
| 1 | 41 to 36 | 225 / 548 | 462 | 36 to 30 | 91 / 335 / 612 |
| 2 | 30 to 15 | 204 / 454 | 295 | 15 to 15 | 86 / 243 / 312 |
| 3 | 15 to 53 | 277 / 2702 | 2485 | 53 to 33 | 69 / 168 / 236 |
| 4 | 33 to 29 | 215 / 692 | 588 | 29 to 23 | 71 / 138 / 236 |
| 5 | 23 to 25 | 204 / 496 | 460 | 25 to 16 | 65 / 96 / 221 |

**The 500 ms target is not reliably met under the MCP script**: p95 was over it in 3 of 5 runs
(454 to 2702 ms, median 548), while p50 stayed at 204 to 277 ms. Run 3's load rose to 53
(72 in one sample taken during it), so its 2702 ms is probably contention (INFERRED). The hook
replay was under 500 ms at p95 in all five. No quiet-machine run exists, so these numbers do not
say what p95 is on an idle machine. All 220 compared answers matched the batch path. In the MCP
script's `kibitzer status` output only 63% to 83% of queries were resident, all fallbacks being
`no_answer_yet` or `daemon_not_running` before the first resident answer (16 to 30 s); the
script sends 65 to 122 queries a run, so this says little about the 90% target over 14 days.

Each round appends to one source file; the ripgrep edits cannot change the answers checked for
Rust (`get_impact` by file is unsupported there), so for Rust the history replay is the
evidence that edits are applied.

**Through the real hook** (`scripts/arch-oracle-replay.sh --hook-path <repo> [edits]`): 100
edits, each sent through `kibitzer hook` on both clones, then one MCP query on the opted-in
one. Times in ms, p50 / p95 / p99. Answers are not compared with batch here.

| Repo | Hook, model off | Hook, model on | Query after the hook, resident |
|---|---|---|---|
| ripgrep | 130 / 287 / 417 | 133 / 284 / 395 | 17 / 86 / 121 (n=100) |
| stapler-squad | 86 / 161 / 240 | 87 / 148 / 224 | 87 / 263 / 412 (n=100) |

**History replay** (`scripts/arch-oracle-replay.sh <repo> <commits> [subdir]`): the patched
model equalled a full build, order included, at every replayed commit. It does not exercise the
daemon. "Reassembled" commits changed more than 16 files.

| Repo | Commits: patched, reassembled, rebuilt | Files re-read | Update p50 / p95 ms, before to final | Full build p50 / p95 ms, final run |
|---|---|---|---|---|
| ripgrep | 200: 143, 1, 54 | 292 | 152 / 1897 to 102 / 1307 | 985 / 1239 |
| stapler-squad | 30: 26, 2, 1 | 228 | 723 / 2222 to 519 / 1790 | 9678 / 13341 |
| kubernetes `apimachinery` | 14 (shallow clone): 11, 0, 3 | 33 | 206 / 4049 to 78 / 1945 | 1490 / 1974 |
| deno | 20: 19, 0, 1 | 77 | 1146 / 1393 to 1287 / 6874 | 24693 / 30468 |

Deno's update times did not improve; its full build also read 25 s here against 15 s before, so
load may account for it (INFERRED).

**Oracle gate**: `KIBITZER_ORACLE_SEEDS=200 cargo test --release arch_resident_oracle`, Go,
TS, Rust, Python and Java, announced and swept, zero differences.

**Batch path unchanged** (`scripts/arch-model-backtest.sh`, base `origin/master` at
`00f5ac0a`): the export is identical on ripgrep, stapler-squad, deno, servo and kubernetes, and
peak RSS is within 6% (35 to 37 MB on ripgrep, under 1% elsewhere). Head-to-base wall-time
ratios, one run each: 0.72, 0.70, 0.65, 0.69, 0.94.

### Resident memory

Daemon RSS in the final e2e runs was 68 MB (peak 86) on ripgrep and 404 MB (peak 676) on
stapler-squad; before patching, 97 (peak 105) and 419 (peak 501), and an earlier, longer
stapler-squad run was read at 759 MB peak. The stapler-squad peak is about 35 bytes of RSS per
byte of source, under the pre-build estimate of 40 (`EST_BYTES_PER_SOURCE_BYTE`), so with the
2048 MB default, repos over about 51 MB of source answer `too_large`. The in-memory item count
is scaled by 4; on stapler-squad it read 612 MB, above RSS. Both factors rest on these two
repos only (INFERRED beyond them).

Not measured: deno, servo or kubernetes in the daemon; cold page cache.
