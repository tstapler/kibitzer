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

Per-language checks (`<base>-<lang>`, for example `syntax-rules-kotlin`, `split-loop-typescript`) use the
same commands; two things differ from a Go-only repo. A repo's shards are keyed by the rule id the check
prints, and every `syntax-rules-<lang>` prints the same ids (`long-function`), so one shard can hold
records from several languages of a mixed repo (`denoland-deno`: Rust and TypeScript). Pass `--glob` to
`run`, `sample`, `list` and `gate` to scope the store to one language, and repeat it for a language that
registers several globs (`--glob '*.kt' --glob '*.kts'`, JavaScript `'*.js' '*.jsx' '*.mjs' '*.cjs'`):
without it, the other language's records show as STALE in `run` and are pooled by `gate`. A check that
prints no `[rule]` prefix is keyed by its own name, hyphens and language suffix included.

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

Each Rust check has `docs/backtest-triage/{burntsushi-ripgrep,servo-servo,denoland-deno}/<check>.sample.txt`
(a seeded sample of up to 50 findings from a single-check `kibitzer run`, written by
`scripts/rust-backtest.sh`; an empty file means the check found nothing there) and, where a
`docs/<check>-false-positives.md` records a verdict for an individual finding,
`<check>.jsonl` (verdicts, keyed `(file, line, rule)`). Sample lines come from the script's
snapshot, which leaves out any directory named `tests`, so a count can be lower than a
whole-clone `backtest-triage.py run` for test-focused checks (for example `test-no-assertion-rust`).
A check's store shard is named after the rule id it prints, which can differ from the check name
(`test-no-assertion-rust` writes rule `test-no-assertion`, so `--rule test-no-assertion-rust` loads an empty shard: pass `--rule test-no-assertion`).

### Rust backfill status (2026-12-24)

Findings come from `kibitzer check native|architecture <check>` over the full clones at the pinned
commits: ripgrep `3fce3b5`, servo `7821ec2`, deno `60e01b1`. A `*` is a count from the
single-check `kibitzer run` instead (the check has no per-file or architecture entry point that
reproduces it, or the per-file pass did not finish). "Triaged" counts stored verdicts that still match
a current finding; "Unknown" is everything else. The upper bound is Wilson 95% on (false positive +
needs_discussion) over triaged findings (the `gate` subcommand defaults to Clopper-Pearson, `--max-fp 0.30 --min-n 32`; Wilson is opt-in via `--method wilson`); it is a number, not a verdict: most
triaged sets are tiny (n of 1 to 4 gives an uninformative bound) and judged by the check's author, not independently.
Every verdict is copied from the quoted doc; none was made for this table.

| Check | Mode | Findings rg/servo/deno | Total | Triaged | TP | FP | ND | Unknown | Wilson 95% upper (FP+ND / triaged) | Source |
|---|---|---|---|---|---|---|---|---|---|---|
| `rust-file-size` | default | 32/289/353 | 674 | 0 | 0 | 0 | 0 | 674 | n/a | no doc |
| `syntax-rules-rust` | default | 177/3474/5156 | 8807 | 46 | 35 | 6 | 5 | 8761 | 38% | no doc |
| `comment-quality-rust` | default | 250/455/303 | 1008 | 0 | 0 | 0 | 0 | 1008 | n/a | [comment-quality-false-positives.md](../comment-quality-false-positives.md) |
| `duplicate-code` | default | 67/353/1269 | 1689 | 0 | 0 | 0 | 0 | 1689 | n/a | no doc |
| `duplicate-code-cross-file` | default | 35/818*/701* | 1554 | 0 | 0 | 0 | 0 | 1554 | n/a | no doc |
| `inline-ignore` | default | 0/0/0 | 0 | 0 | 0 | 0 | 0 | 0 | n/a | [suppressing-checks.md](../suppressing-checks.md) |
| `file-complexity-rust` | default | 19/292/492 | 803 | 19 | 19 | 0 | 0 | 784 | 17% | [file-complexity-rust-false-positives.md](../file-complexity-rust-false-positives.md) |
| `rust-ignored-error` | default | 69/2217/2334 | 4620 | 0 | 0 | 0 | 0 | 4620 | n/a | [rust-ignored-error-false-positives.md](../rust-ignored-error-false-positives.md) |
| `isp-fat-interface-rust` | default | 0/0/0 | 0 | 0 | 0 | 0 | 0 | 0 | n/a | [isp-fat-interface-false-positives.md](../isp-fat-interface-false-positives.md) |
| `encapsulate-variable` | default | 0/1/10 | 11 | 11 | 0 | 4 | 7 | 0 | 100% | [go-encapsulate-variable-false-positives.md](../go-encapsulate-variable-false-positives.md) |
| `single-call-site-delegation-rust` | default | 0/2/4 | 6 | 6 | 5 | 1 | 0 | 0 | 56% | [single-call-site-delegation-false-positives.md](../single-call-site-delegation-false-positives.md) |
| `feature-envy-rust` | default | 0/10/29 | 39 | 35 | 30 | 0 | 5 | 4 | 29% | [feature-envy-false-positives.md](../feature-envy-false-positives.md) |
| `remove-middle-man-rust` | default | 2/2/0 | 4 | 4 | 3 | 1 | 0 | 0 | 70% | [remove-middle-man-false-positives.md](../remove-middle-man-false-positives.md) |
| `remove-setting-method-rust` | default | 0/0/0 | 0 | 0 | 0 | 0 | 0 | 0 | n/a | [remove-setting-method-false-positives.md](../remove-setting-method-false-positives.md) |
| `bulk-fetch-linear-scan-rust` | default | 0/1/0 | 1 | 1 | 0 | 1 | 0 | 0 | 100% | [bulk-fetch-linear-scan-rust-false-positives.md](../bulk-fetch-linear-scan-rust-false-positives.md) |
| `god-class` | default | 0/0/2 | 2 | 2 | 2 | 0 | 0 | 0 | 66% | [god-class-false-positives.md](../god-class-false-positives.md) |
| `primitive-obsession-rust` | opt-in | 0/1/3 | 4 | 3 | 2 | 1 | 0 | 1 | 79% | [primitive-obsession-rust-false-positives.md](../primitive-obsession-rust-false-positives.md) |
| `sentinel-return-rust` | default | 3/50/120 | 173 | 29 | 28 | 0 | 1 | 144 | 17% | [sentinel-return-rust-false-positives.md](../sentinel-return-rust-false-positives.md) |
| `rust-error-context` | opt-in | 1/0/12 | 13 | 13 | 13 | 0 | 0 | 0 | 23% | [rust-error-context-false-positives.md](../rust-error-context-false-positives.md) |
| `lost-error-cause-rust` | opt-in | 0/248/409 | 657 | 0 | 0 | 0 | 0 | 657 | n/a | [lost-error-cause-rust-false-positives.md](../lost-error-cause-rust-false-positives.md) |
| `package-size-rust` | opt-in | 6*/77*/62* | 145 | 0 | 0 | 0 | 0 | 145 | n/a | [package-size-rust-false-positives.md](../package-size-rust-false-positives.md) |
| `table-driven-test-candidate-rust` | opt-in | 13/26/78 | 117 | 0 | 0 | 0 | 0 | 117 | n/a | [table-driven-test-candidate-rust-false-positives.md](../table-driven-test-candidate-rust-false-positives.md) |
| `split-loop-rust` | opt-in | 0/0/0 | 0 | 0 | 0 | 0 | 0 | 0 | n/a | [split-loop-rust-false-positives.md](../split-loop-rust-false-positives.md) |
| `test-no-assertion-rust` | opt-in | 5/19/229 | 253 | 24 | 23 | 1 | 0 | 229 | 20% | [test-no-assertion-rust-false-positives.md](../test-no-assertion-rust-false-positives.md) |
| `parameter-object-rust` | opt-in | 27/1004/869 | 1900 | 0 | 0 | 0 | 0 | 1900 | n/a | [parameter-object-false-positives.md](../parameter-object-false-positives.md) |
| `pull-up-method-rust` | opt-in | 0/0/0 | 0 | 0 | 0 | 0 | 0 | 0 | n/a | [pull-up-method-false-positives.md](../pull-up-method-false-positives.md) |
| `extract-superclass-rust` | opt-in | 1/14/6 | 21 | 0 | 0 | 0 | 0 | 21 | n/a | [extract-superclass-false-positives.md](../extract-superclass-false-positives.md) |
| `duplicate-code-fuzzy` | opt-in | 7*/237*/540* | 784 | 0 | 0 | 0 | 0 | 784 | n/a | no doc |

Gaps, by cause (a gap is stated rather than filled with an invented verdict):

- **Counts only, no per-finding verdicts in the doc.** `rust-file-size`, `comment-quality-rust`,
  `duplicate-code`, `duplicate-code-cross-file`, `duplicate-code-fuzzy`, `inline-ignore`,
  `parameter-object-rust`, `pull-up-method-rust`, `extract-superclass-rust`,
  `table-driven-test-candidate-rust`, `remove-setting-method-rust` (0 findings), `split-loop-rust` (0
  findings; its only documented findings are in `libm`, outside the corpus), `isp-fat-interface-rust` (0
  findings; the 5 raw findings the doc judged no longer fire).
- **Sampled but not listed.** `rust-ignored-error` (52 sampled), `lost-error-cause-rust`
  (30 sampled, seed 2), `file-complexity-rust` servo (20 of the
  then-299, seed 1), `syntax-rules-rust` (only the older `replace-magic-literal` and `flag-argument` records exist). The
  doc gives the rate but not which findings were read, so no record is written.
- **Not keyable.** `package-size-rust` findings name a module, with no `file:line`, and
  `backtest-triage.py run --mode architecture` prints none for this check (0 findings, against
  145 from `kibitzer run`), so the 6 false and 3 named true crates in the doc cannot be stored
  under the `(file, line, rule)` key.
- **Outside the corpus.** The god-class verdicts for bevy, nushell, zed and wasmtime, the
  `split-loop-rust` `libm` findings, and the registry-crate `primitive-obsession-rust` findings have no
  store directory here.
- **Partly labelled.** `feature-envy-rust` (4 of 39 unread), `primitive-obsession-rust` (1 of 4: deno `Boundary`),
  `sentinel-return-rust` is labelled by sample, not census (29 of 173 on these three repos; the 75-finding sample across 10 repos is in the check's doc). The 4 feature-envy "mapper or unpacker" findings
  and the "unclear" one are stored as `needs_discussion`, because the doc gives no verdict word for them.
- **Triage data that predates this table.** The `syntax-rules-rust` row's 46 triaged findings are earlier
  `replace-magic-literal` and `flag-argument` records, not Rust-doc backfill.

Round trip, for the checks whose findings are all triaged (`backtest-triage.py run`, exit 0, `NEW (untriaged): 0`):
`single-call-site-delegation-rust` (deno 4, servo 2), `encapsulate-variable` (deno 10, servo 1),
`remove-middle-man-rust` (ripgrep 2), `god-class` (deno 2), `bulk-fetch-linear-scan-rust` (servo 1),
`file-complexity-rust` (ripgrep 19), the opt-in `rust-error-context`, and `sentinel-return-rust` (ripgrep) and
`test-no-assertion-rust`. `run --mode architecture` strips the leading `./` the architecture checkers print, so
those keys match the store.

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

## Rubric templates and the labeler prompt (non-Rust parity)

Applies to every `<base>-<lang>` check that a corpus task wants to promote (plan
`project_plans/non-rust-parity-extraction/implementation/plan.md`, section 6.3; the owner's 2026-12-24
promotion rule). Order of work: (1) copy the family's row below into `docs/<check>-<lang>-false-positives.md`
under `## Rubric`, fill the language slots, and commit it; (2) only then draw the sample
(`scripts/corpus-backtest.sh <check> --lang <lang> --sample N --seed N`, or `backtest-triage.py sample`); (3) hand the labeler the
prompt below; (4) `mark` the labeler's verdicts into the store; (5) pool with `gate`. Record the rubric commit SHA
in the doc. A rubric edited after judging voids those labels: re-draw with a new seed and a fresh labeler.

Verdicts for every family: `true_positive` = the finding names a real instance of the smell and the suggested
change is applicable and would improve the code a maintainer owns; `false_positive` = the shape is not there,
the idiom is exempt, the code is generated, test or vendored, or the suggested change would alter behavior or
not compile; `needs_discussion` = a reasonable maintainer could go either way (counted as a false positive by
`gate`). Read the whole enclosing function or type, not the flagged line.

| Family (checks) | `true_positive` when | `false_positive` when | Slots to fill per language, before judging |
|---|---|---|---|
| Conditional smells (`consolidate-conditional`, `remove-control-flag`) | consecutive guards return the same value and merge into one condition without changing evaluation order; the flag is only written and read as the loop condition and a `break`/`return` would do | a guard has a side effect or a different return; the flag is read in the body or after the loop; a labeled break would be needed | the language's early-exit statements; what counts as a "call in the condition" |
| `split-loop` | one loop accumulates two or more independent results and splitting it gives two loops each with one purpose | the accumulators share a read of the loop state, the loop breaks early on one of them, or one pass is needed for a stream or iterator | the language's accumulate and append idioms; whether the iterable can be traversed twice |
| `file-complexity` | the file is hard to read because of the nesting or decision density the message reports | the density is a table, generated code, a parser or state machine whose shape is the point, or one flat `switch`/`match` | the node kinds counted (`nesting_kinds`); whether a flat dispatch is exempt |
| `primitive-obsession` | a field or parameter of a primitive type can be confused with another in the same record or signature and a newtype or value object would prevent a real mix-up | a plain data, wire, DTO or build-config record, a derive or annotation-generated type, or a single `String` | the language's value-object idiom (newtype, record, data class, branded type); serialization exemptions |
| `bulk-fetch-linear-scan` | a list is fetched in bulk and then searched per item in a loop, and a keyed lookup or a single query exists or is easy to add | the list is small by construction, the scan is the only access path, or the callee has no keyed variant | which calls count as bulk fetches; the language's find and index idioms |
| `test-no-assertion` | a test has no assertion, verification, expected-exception or failure-on-condition call | the oracle is a helper that asserts (follow it), a framework `expect` annotation, a snapshot or golden check, or a **deliberate no-panic, hang or race smoke test (owner ruling 2026-12-25: legitimate, so false)** | the framework's assertion vocabulary (JUnit, AssertJ, Jest, pytest, `testing`); how tests are identified |
| `api-compat` | a public symbol is removed or its signature changes incompatibly between the two revisions | the symbol is not public in that language's sense (access modifier, `_` prefix, `internal`, package-private, export list), is test-only, or the change is compatible | the language's visibility rules and what counts as breaking |
| Error idioms (`*-ignored-error`, `*-error-context`, `*-lost-*-cause`, `*-swallowed-*`, `sentinel-return-*`) | the error is dropped, passed through bare, or its cause is lost in a position where the caller or log could use it | an idiomatic empty handler (best-effort cleanup, cancel-then-wait, reflection fallback), a callee that cannot fail, or a documented sentinel contract | the language's error model and its idiomatic suppressions |
| Model smells (`feature-envy`, `god-class`, `isp-fat-interface`, `remove-middle-man`, `single-call-site-delegation`, `remove-setting-method`, `encapsulate-variable`, `extract-superclass`, `parameter-object`, `package-size`) | the type or package really shows the smell by the check's own definition and the named refactor is applicable | a framework-imposed shape (DTO, handler, generated adapter), a deliberate facade, or an interface fixed by an external contract | which declarations the model sees; which framework shapes to exempt |

Judge on the same footing as the check: a finding the check cannot fix by design (value-flow it does not
model) is still a `false_positive`; note the class so the FP doc can list it.

### Labeler prompt

Give a fresh agent (not one that wrote or reviewed the check) this prompt with the three inputs filled in. It
must not receive the checker source, the author's labels, the expected rate or this section's other rows.

```text
You are labeling findings from a static-analysis check, for a decision about whether the check ships on by default.
Inputs: (1) the rubric file <path> at commit <sha>; (2) the sample: <path>, one finding per line as `file:line: message`;
(3) read-only checkouts at the pinned commits: <repo>=<dir>@<sha> ...
For each finding open the file at that commit and read the whole enclosing function or type, then apply the rubric
exactly as written. Do not edit the rubric, search for the checker's source, or look for other labels.
Return one JSON object per line and nothing else:
{"file": "...", "line": N, "verdict": "true_positive|false_positive|needs_discussion", "note": "one sentence naming the deciding fact"}
Label every line of the sample; if you cannot open a file, return verdict "needs_discussion" and say why in the note.
```

After the labels come back, `mark` them (the `note` goes in unchanged). The labeler returns only `file`, `line`, `verdict` and `note`, so the author supplies `--rule` (the check's rule id, which the sample's own lines carry as `rule`) and `--repo-slug` for each `mark` call; map each returned `file:line` back to its sample line to read the rule, never infer it from the note. Then pool the repos:

```sh
scripts/backtest-triage.py gate --repo-slug apache-cassandra spring-projects-spring-framework \
  --rule <rule> --glob '*.java' --method wilson --max-fp 0.40 --min-n 0
```

`--min-n 0` because the owner waived the 30-finding bar on 2026-12-24 (`docs/god-class-false-positives.md`); report
the per-repo counts next to the pooled bound, since whether the two-repo requirement still applies is open (plan Q9).
The `Judge` line of the backtest record names the labeler's agent identity and the rubric SHA.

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

## Java exception-check verdicts (2026-12-25)

The `java-lost-exception-cause`, `java-ignored-error` and `java-swallowed-interrupt` shards under `apache-cassandra/` and `apache-kafka/` were labeled by four LLM agents (Sonnet) applying a rubric the author wrote, and the same agents did the full triage and the confirmation. They are not an independent labeler in the owner's sense. The kafka shards come from a shallow clone of `https://github.com/apache/kafka.git` at commit `36e4530`; the PR reviewer had no kafka clone, so the kafka counts were not reproduced.

