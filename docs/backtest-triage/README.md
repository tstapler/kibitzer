# Backtest finding triage

Tracks a true/false-positive verdict per finding on the real-world backtest
corpus (`docs/backtest-repos.md`), across repeated runs — so re-running a
checker after a change shows only what's actually new, instead of re-reading
the same thousands of already-judged findings every time.

Each repo gets its own directory, `docs/backtest-triage/<repo-slug>/`, holding
one `<rule-id>.jsonl` shard per rule — this keeps any single file small even
as a repo's triage history grows, and keeps a git diff scoped to the rule
that changed. One line per triaged finding, keyed by `(file, line, rule)` —
`file` is relative to the repo root so the store stays valid regardless of
where the repo happens to be cloned locally. Each record:

```json
{
  "file": "cmd/kubeadm/app/phases/upgrade/postupgrade.go",
  "line": 99,
  "rule": "flag-argument",
  "verdict": "true_positive",
  "note": "why",
  "commit": "0ba07e0866bb1e3d67464b2d3e01f6bde6fe9963",
  "permalink": "https://github.com/kubernetes/kubernetes/blob/0ba07e0866bb1e3d67464b2d3e01f6bde6fe9963/cmd/kubeadm/app/phases/upgrade/postupgrade.go#L99"
}
```

`commit`/`permalink` are stamped automatically by `mark --repo-dir DIR` from
that clone's current `HEAD` and `git remote get-url origin` — pinning the
verdict to the exact code it was made against, one click away, without
anyone re-deriving the SHA or URL by hand. `end_line` (optional, via
`mark --end-line N`) extends the permalink to a range (`#L99-L110`) for a
finding that isn't a single line.

`verdict` is one of `true_positive`, `false_positive`, `needs_discussion` (a
real hit whose value as a lint is genuinely debatable — e.g. an idiomatic
Rust builder setter that mechanically matches a rule but reads as a defensible
style choice to some).

## Workflow

```sh
# Re-run a checker and diff against what's already triaged:
scripts/backtest-triage.py run \
  --repo-slug kubernetes-kubernetes \
  --repo-dir ~/code/github.com/kubernetes/kubernetes \
  --checker syntax-rules --glob '*.go' --rule flag-argument

# Record a verdict for one of the findings it lists as NEW — pass --repo-dir
# so the commit + GitHub permalink get stamped in automatically:
scripts/backtest-triage.py mark \
  --repo-slug kubernetes-kubernetes --repo-dir ~/code/github.com/kubernetes/kubernetes \
  --file cmd/kubeadm/app/phases/upgrade/postupgrade.go --line 99 --rule flag-argument \
  --verdict true_positive --note "why"

# List what's been triaged so far (optionally filtered):
scripts/backtest-triage.py list --repo-slug kubernetes-kubernetes --verdict false_positive
```

`run` exits 1 if there are any NEW (untriaged) findings — usable as a
"nothing new to review" gate once a repo's backlog is fully triaged, though
with 12k+ findings across the current corpus that's a long way off; for now
just treat NEW as the reading list for the next triage session. `--show-known`
also prints the already-triaged findings inline (useful for reviewing a
`needs_discussion` bucket together, say).

`--repo-slug` is `<owner>-<repo>` (matching `docs/backtest-repos.md`'s table),
lowercased, e.g. `kubernetes-kubernetes`, `apache-cassandra`,
`burntsushi-ripgrep`, `denoland-deno`, `microsoft-vscode`,
`tstapler-stapler-squad`.

## Rust parity backtest records and independent judging

Each Rust-enabled checker gets `docs/backtest-triage/{burntsushi-ripgrep,servo-servo,denoland-deno}/<check>.jsonl`
(verdicts, written by `mark`) and `<check>.sample.txt` (the seeded sample written by
`scripts/rust-backtest.sh`). Create the entries as the checker lands; the three directories
already exist.

### Backtest-record template

Paste this under `## Backtest record` in `docs/<name>-false-positives.md`:

```markdown
## Backtest record

- **Check / build**: `<name>`, head `<sha>`, baseline `<sha>` (parent of the story's first commit)
- **Command**: `scripts/rust-backtest.sh <name> --base <sha> --seed <n> --sample-size <n>`
- **Cache mode**: isolated HOME/XDG dirs per build, wiped per run (or: cache disabled)
- **Scope**: whole tree, no cap (or: cap N files, why); excluded dirs as printed by the script
- **Config**: `scripts/corpus-config.json` only; no repo-local `.kibitzer/inspect.json`
- **Timing**: wall time per repo, baseline vs head, median of 3 (Task 1.7a budget)
- **Before/after**: findings baseline -> head per repo
- **Transcript backtest**: `kibitzer check backtest <name>`: n Rust edits fired of N Rust edits (see docs/backtest-repos.md; label "weak" when n is small)
- **Sample**: n per repo, seed, selection method
- **Judge**: agent identity (not the author), rubric file/commit written before judging
- **Rates**: FP rate per repo and pooled, each with Wilson 95% interval [lo, hi]
- **Ship rule (ADR-006)**: default-on only if pooled upper bound <= 40%, pooled n >= 30, findings in >= 2 repos; result: default / opt-in / weak
- **Owner spot-check**: disputed items + 10 random, done before the registration commit
```

The Wilson 95% interval for `k` false positives in `n`:
`python3 -I -c "from math import sqrt; k,n=7,40; p=k/n; z=1.96; d=1+z*z/n; c=p+z*z/(2*n); h=z*sqrt(p*(1-p)/n+z*z/(4*n*n)); print((c-h)/d,(c+h)/d)"`.

### Gate, sample and regression subcommands

`scripts/backtest-triage.py` also covers the steps around the judge:

- `sample --repo-slug S --repo-dir D --checker C --mode architecture --rule R --n 32 --seed 1`
  prints a seeded sample of untriaged findings as JSON lines for the judge. The draw depends
  only on the seed and the untriaged finding set (marking findings changes the draw), not on
  checker output order. It samples one slug, ordered by file, line and rule; the pre-registered
  cross-repo draw in `docs/arch-model-incremental.md` pools repos first.
- `gate --repo-slug S1 S2 ... --rule R [--method clopper-pearson|wilson] [--max-fp F] [--min-n N]
  [--borderline fp|tp|exclude]` pools the stored verdicts and prints the FP rate with an upper
  bound; exit 1 unless `n >= --min-n` and the bound is at most `--max-fp`. Two bars exist:
  the default (`clopper-pearson`, `--max-fp 0.30 --min-n 32`) is the write-time go/no-go in
  `docs/arch-model-incremental.md` (one-sided exact 95% bound; at n=32, 4 false positives pass
  and 5 fail); `--method wilson --max-fp 0.40 --min-n 30` is the ADR-006 ship rule above
  (two-sided Wilson 95%; ADR-006 also needs findings in at least 2 repos, which `gate` does not
  check). `needs_discussion` counts as a false positive by default (a borderline finding counts
  against the check). `gate` reads the store only, so a record whose finding no longer appears
  (`run` reports these as STALE) still counts toward n; clear stale records before gating.
  Example on the stored 5.0.1 triage: `unreferenced-private-symbol` 25/32,
  upper bound 89.3%, FAIL.
- `run ... --fail-on-known-fp` is the regression check: exit 1 if a finding already triaged
  `false_positive` is still produced. A fixed false positive shows up as STALE; so does one whose line merely shifted (as NEW plus
  STALE), so re-triage after the repo moves before trusting a failure.

`scripts/checker-parity.sh [--diff] <checker> <base-bin> <head-bin> <repo>...` compares any
architecture checker's output between two binaries (byte-identical, or `--diff` to just report
removed/added counts for a change that is meant to alter findings). `scripts/mine-go-moves.py`
mines real "function moved between files" commits from history (see its docstring for the rules
and the caveat that these are refactors people did, not proof the old placement was wrong).

### Independent-judge protocol (DoD-P step 8)

1. The author writes the rubric first (what counts as a true positive for this check, what is a
   false positive, what is `needs_discussion`) and commits it before any judging.
2. The author runs `scripts/rust-backtest.sh` and gets the seeded sample. The sample is fixed by
   `--seed`, so a re-run reproduces it.
3. A different reviewer agent gets only the sample lines, the surrounding source (read from the
   corpus checkout at the recorded commit) and the rubric. It is not given the author's
   rationale, the checker's source or the expected rate.
4. The judge returns one verdict per finding. The author's agent does not see the labels before
   the ship decision; `mark` writes them into the `.jsonl` store only afterwards.
5. The record reports the rate with its Wilson 95% interval and applies the ADR-006 rule.
6. The owner spot-checks every disputed finding plus 10 random ones before the registration
   commit.

## Caveats

- **Each record's `commit` is the ground truth for what was actually
  reviewed** — its `permalink` always resolves to the exact code a verdict
  was made against, even if the local clone moves on afterward. But a `run`
  diffs against the *current* file at its *current* line, keyed only by
  `(file, line, rule)` — if the repo advances and a triaged line shifts or
  its content changes, `run` has no way to know that and will still report it
  as already-triaged. `tstapler-stapler-squad` is the one corpus repo that's
  actually live (not a frozen `--depth 1` clone like the rest) — before
  trusting its triage results, check whether the triaged files changed
  between the record's `commit` and current `HEAD`
  (`git diff --name-only <old-commit> HEAD -- <file>`); if they did, re-open
  the permalink and re-verify rather than trusting the stale verdict.
- **A re-clone at a new commit invalidates the affected entries.** The other
  six repos are shallow-cloned once by `scripts/clone-backtest-repos.sh` and
  never `git pull`ed specifically to avoid this — if you ever delete and
  re-clone one, diff its old and new commits the same way before trusting any
  existing verdicts against the new code.
- **A `false_positive` verdict here doesn't change checker behavior.** This is
  a bookkeeping tool for the triage *loop*, not a suppression mechanism the
  checker itself reads. A `false_positive` finding worth encoding permanently
  still belongs in `docs/<checker-name>-false-positives.md` (see
  `.claude/skills/kibitzer-sample-review`) once its root cause is confirmed —
  that's the artifact that actually informs a future fix.
