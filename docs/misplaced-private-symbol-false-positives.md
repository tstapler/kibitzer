# `misplaced-private-symbol` check — pre-registration and known false positives

Tracks `misplaced-private-symbol` ("single-caller-file affinity"), a placement check
proposed after the Story 5.0.1 go/no-go (`docs/arch-model-incremental.md`, ADR-004 under
`project_plans/arch-model-incremental/decisions/`) found call-graph feature-envy has 87 to
100 percent false positives. Its false positives are role-defined (mappers, endpoints,
interface implementations, visitors), plus unresolved call edges and generated callers. This
check uses a signal that role does not explain away: who calls a private function.

## Pre-registration

Written and committed BEFORE any output of the new check on any corpus repo was read or
counted. Nothing in this section is edited after the commit that introduces it; later
deviations go in "Deviations" below with their reason. Same protocol as
`docs/arch-model-incremental.md` "Story 5.0.1 pre-registration".

### The signal (predicate v1, fixed before running)

A finding is a Go package-level function `f` (not a method) such that:

1. `f` is unexported, declared in non-test file F, and F is not generated.
2. Over the non-test resolved call edges to `f`, there is at least one caller and every
   caller's file is the same single file G, with G different from F. Callers inside F: none.
   Callers in test files are ignored (they neither count nor disqualify), but `f` with only
   test callers is not flagged.
3. Suppressions (each only removes findings): `f` referenced as a value (`used_as_value`);
   any unresolved call edge anywhere whose callee's last name segment equals `f`'s name;
   F declares only one symbol; F is `f`'s stronger home, i.e. `f`'s signature text mentions a
   type declared in F; the bare name occurs in any `.go` file of the package directory other
   than F and G (generated files and test files included, since the model skips generated
   files and a generated caller is invisible to the call graph); F or G under `testdata`,
   `vendor` or `third_party`; `main`/`init`.
4. Methods are out of scope in v1 (the owning type's file wins, and method-set/interface
   satisfaction is not in the Go model). Add them only if function precision leaves room, as
   a separate logged step.

Advisory message names G and the caller functions.

### Corpus (fixed by name, not by output)

- **Selection (Go):** `tstapler/stapler-squad` (`d320c038c`), `kubernetes/kubernetes`
  (`0ba07e086`), `hashicorp/nomad` (`df630b26e`), `hashicorp/terraform` (`44fcc1316`),
  `hashicorp/vault` (`7649ad40d`), `istio/istio` (`d0f7ef54a`), `argoproj/argo-cd`
  (`4e6829804`), `helm/helm` (`9b88efd62`), `grafana/grafana` (`e40de7898`),
  `cockroachdb/cockroach` (`d30c905ff`). Clones under `~/code/github.com`
  (`scripts/clone-backtest-repos.sh`, `docs/backtest-repos.md`), not re-pulled.
- **Held-out, never run before this check:** unused repos in order, starting at
  `prometheus/prometheus` (`c052a79dc`), then `etcd-io/etcd`, `traefik/traefik`,
  `tailscale/tailscale`, `minio/minio`, `containerd/containerd`, `go-gitea/gitea`,
  `rclone/rclone`, `syncthing/syncthing`. Add repos in that order until the pooled finding
  count is at least 32; then draw.

### Bars

- **Selection sample:** pool all findings over the selection repos, sort by `repo/file:line`,
  draw `random.Random(20261224).sample(pool, 32)`. At most 9 FP of 32 to proceed to held-out.
  Tuning the predicate on the selection sample is allowed only before the held-out run and is
  logged below with pre and post FP counts. After tuning, the same 32 stay the sample (the
  draw is not redone); a re-run that drops a sampled finding counts it as removed, with its
  verdict.
- **Held-out sample:** `random.Random(20261225).sample(pool, n)`, `n >= 32` (n = 32 unless
  the pool is larger and the owner asks otherwise; pre-registered n = 32). At most 4 FP of 32
  (one-sided 95 percent Clopper-Pearson upper bound at most 30 percent, i.e.
  `P(X <= x | p = 0.30) <= 0.05`; n=32 -> 4). No predicate change after the held-out run.
- **Volume floor:** at least 64 total findings across the ten selection repos (predicate as
  of the selection run). Below that the check "cannot produce a usable volume" and does not
  clear the bar regardless of FP rate.
- **Noise:** at most 1 finding per 50 edits on a MULTI-FILE `kibitzer check backtest
  misplaced-private-symbol` transcript replay (`docs/backtesting.md`). The replay must build
  a cross-file model; if the replay builds a one-file model, the check cannot fire there and
  noise is reported as "cannot be measured", which does not clear this bar.
- **Recall:** mine same-name function moves between files in `tstapler/stapler-squad`
  `git log -p` for the last two years: non-test `.go` files, a function name removed (`-func
  name(`) from file F and added (`+func name(`) in a different file G in the same commit.
  Exclude pure splits: commits where G is added in that commit and at least 3 symbols move
  from the same F into it (labelled "split", excluded). Recall = fraction of moved
  unexported package-level functions that the check flags in the parent commit's tree with
  F as the finding file and G as the named destination (strict); report also the lenient
  fraction (flagged at all in F). Bar: strict at least 30 percent. If mining is too noisy to
  read (hand-verify every candidate move), say so instead of reporting a number.
- **Ship rule:** `default_checks()` entry only if the held-out FP bar, volume floor, noise
  bar and recall bar are all met. Otherwise the checker ships registered but OFF
  (`kibitzer check architecture misplaced-private-symbol` only), documented as not clearing
  the bar, with the results.

### Triage rubric (decided now)

A finding is a true positive only if moving the function into G's file (or, when G's package
differs, accepting that G's package is its better home) is a change a reasonable reviewer
would make. False positive: callers in generated or gitignored output, linter or analyzer
fixtures, reflection or registration by name, the function being a deliberate seam
(constructor or helper for a type or concept that lives in F), or F being the file that owns
its concept. Borderline, `needs_discussion` and "the caller is one of several equal homes" count
as FP. One reviewer reads the flagged code (declaration, every call site, F's surrounding
declarations) at the pinned commit for every sampled finding and records one line of reason
via `scripts/backtest-triage.py mark`, label VERIFIED. The independent-judge protocol is not
run; this is recorded as a limit.

### Pre-registered stop rule

If the selection sample exceeds 9 FP, or the held-out sample exceeds its allowance, the check
is reported as failed and not tuned further on that data.

## Result: does not clear the bar; shipped OFF

Run 2026-12-22 on host `onyx`. Binary: kibitzer built from this branch (predicate v1 for the
first run, v2 after the logged tuning below). Command per repo:
`kibitzer check architecture misplaced-private-symbol <repo>`. Samplers and triage reads
were done by the implementing agent; verdicts are in
`docs/backtest-triage/<owner>-<repo>/misplaced-private-symbol.jsonl` (64 records, label
VERIFIED: every sampled finding's declaration, call sites and file context were read at the
pinned commit).

### Volume (findings over the ten selection repos)

| Repo | v1 | v2 |
|---|---|---|
| stapler-squad | 30 | 7 |
| kubernetes | 202 | 56 |
| nomad | 53 | 11 |
| terraform | 92 | 20 |
| vault | 390 | 19 |
| istio | 132 | 33 |
| argo-cd | 23 | 9 |
| helm | 39 | 2 |
| grafana | 173 | 57 |
| cockroach | 577 | 142 |
| total | 1,711 | 356 |

Volume floor (at least 64): met by both.

### Selection sample, v1 (pre-registered draw, seed 20261224, n = 32)

1 TP, 31 FP (96.9 percent, one-sided 95 percent upper bound 99.8 percent). Fails the
screen of at most 9 FP. FP classes among the 31 (counted from the verdict notes): 4 enterprise or OSS stubs and 1
platform split; 8 registration or constructor functions called from a registry (vault
`pathX(b)`, kubernetes controller descriptors, roachtest `registerX`); 15 functions the file
owns by concept (constructs a type declared in F, pairs with a sibling in F, or F is named
for it); 3 borderline. The first 20 of helm's 39 v1 findings (read, not sampled) are mostly cobra `newXCmd`
constructors of the same registration class.

### Tuning on the selection sample (logged, before any held-out run)

Predicate v2 added five suppressions, each a post-filter: F or G has a `//go:build` or
`// +build` header; the function's signature or body mentions a type declared in F; a
word of the function name matches a word of F's file stem, or another symbol in F shares two
words with it; the sole caller functions call private functions defined in at least four
distinct files (registry caller); and, from the start, a qualified `recv.name()` call that the
resolver mapped to the function is disqualifying (bare-call text check). Pre-tuning FP on the
sample: 31 of 32. Post-tuning: 4 FP and 1 TP survive; 27 sampled findings were removed (all FP).
That 4-of-32 is not evidence: the suppressions were written by reading those 32.

### Selection redraw, v2 (extra, deviation 1; seed 20261226, n = 32 from the 356)

6 TP, 26 FP (81.3 percent, one-sided 95 percent upper bound 93.6 percent). The 6 TPs: a
file-pattern validator parked in a 133-declaration `status.go` (cockroach), `ensureExpectedType`
used only by `expr.go`, a partition-duplicate check used only by partition generation, an
`assumedUnreachable` helper whose only user is `buffered_sender.go`, a
constraint-validation helper in a 121-declaration `helpers.go`, and a node comparator whose
type is declared in the caller's file. The remaining FPs are the same two families (the file
owns the concept; registration by convention) plus 8 borderline, which count as FP.

Held-out bar (at most 4 FP of 32) cannot be met by a predicate whose fresh selection draw is
81 percent FP. Per the pre-registered stop rule the check is reported failed and not tuned
further. **The held-out repos were not run** (not consumed): prometheus/prometheus onward are
still unused for the next candidate.

### Recall (stapler-squad, last two years, `git log -p`, 1,411 commits)

The miner found 88 same-name function moves between non-test `.go` files; 50 were unexported
and not auto-labelled split. Hand classification of those 50: 15 pure splits of one file into
new files (`caf68a8a6`, `d5e43d34e`, `41a0038b2`; excluded as split), 14 cross-package
re-declarations (an unexported function cannot move across packages), 10 `main`/`printUsage`
renames of CLI binaries, 4 platform splits into build-tagged files (`getTerminalSizeIOCTL`), 1
generated `init`, and 6 entries that are 3 distinct moves each repeated by a merge or rebase
commit: `filterBranches` and `checkpointToProto` (`4259db841`, replayed by `a4aac67c5`) and
`newTimeoutCommandExecutor` (`b81e65d1a`, `f8802c8b3`). Recall of predicate v2 on the parent
trees: 0 of 3 flagged, strict and lenient. Cause (VERIFIED by `grep` on the parent trees): the
callers moved in the same commit as the callee, so at the parent commit the callers were still
in F. A move of a function together with its callers is invisible to a check that needs the
callers to be elsewhere. n = 3 is too small for a rate; the bar (30 percent) is unmet.

### Noise

`kibitzer check backtest misplaced-private-symbol`: 0 findings over 1,154 snapshots (407 edits
unreconstructable). This cannot be measured: the replay models each reconstructed file in
isolation, so a cross-file check cannot fire in it. Same limitation as the Story 5.0.1
single-file replay. The bar (at most 1 per 50 edits on a multi-file replay) is not cleared;
no multi-file replay exists to measure it.

### Bars

| Bar | Result |
|---|---|
| Selection sample at most 9 FP of 32 | v1: 31 FP (fail). v2 on the same 32: 4 FP, but tuned on them. v2 fresh redraw: 26 FP (fail). |
| Held-out at most 4 FP of 32 | Not run (stop rule). Expected to fail. |
| Volume at least 64 | Met (1,711 / 356). |
| Noise at most 1 per 50 edits, multi-file replay | Cannot be measured. |
| Recall at least 30 percent | 0 of 3 (n too small). |

### What shipped

`misplaced-private-symbol` is registered as an architecture checker (`kibitzer check
architecture misplaced-private-symbol <repo>`; `architecture_checker` in a repo's own
config) and is NOT in `default_checks()`. Methods are not covered (v1 scope).

### What a better signal would need

The 6 TPs share one trait the predicate cannot see: F is a large catch-all file (`status.go`,
`helpers.go`, `exec_util.go` class) and the function is specific to G's topic. Restricting to
F with at least about 60 declarations and no lexical tie would raise precision but was not
tried, because tuning further on the selection repos is not allowed to substitute for the
held-out run, and the stop rule applies.

## Log

- 2026-12-22 first run and results above.

## Deviations

1. **Extra selection redraw.** After tuning, a second n = 32 sample was drawn from the v2
   pool (seed 20261226) to get an estimate not contaminated by the tuning reads. Not in the
   pre-registration; it only adds evidence, and its result (81 percent FP) is what ends the
   run.
2. **Bare-call verification and v2 suppressions** were added before the held-out run and are
   listed above. The bare-call text check was added before any corpus output was read.
3. **Split definition for recall.** The miner labelled a split by "G new and at least 3
   symbols from the same F"; three commits that spread fewer symbols per (F, G) pair over
   several new files were labelled split by hand under the same intent ("many symbols at
   once"). Excluding them or not does not change 0 of 3 versus 0 of 18.
4. **Test files.** The pre-registration says callers in test files are ignored, but also that
   a test file mentioning the name disqualifies; the implementation follows the second (a
   test mention in another file suppresses).
5. **Judge.** One reviewer (the implementing agent); the independent-judge protocol was not
   run. Borderline verdicts were counted FP as pre-registered; 8 of the 26 v2 FP are borderline.
