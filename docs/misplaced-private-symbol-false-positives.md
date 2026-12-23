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

## Log

(Results are appended below, after the run.)

## Deviations

(None yet.)
