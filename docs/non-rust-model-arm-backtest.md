# Model-arm checks on non-Go corpora (T3.7a)

Counts and an unlabeled sample for the Go-arm model checks that already run on
TypeScript, Java, Kotlin and Python code. Nothing here promotes a check or changes a
default: there are no verdicts, so there is no Wilson bound. Some of these checks are
already default-on for some languages (`pull-up-method` and `pull-up-constructor-body`
on TypeScript, JavaScript, Java and Kotlin; `remove-subclass` on TypeScript and
JavaScript), so the counts below split into a shipped surface and a gate-only surface
(see "How to read it" and `docs/language-parity.md`).

## What was run

One repo per language from `scripts/corpus-presets.json`, shallow-cloned. They are not
all the smallest of their preset: `nowinandroid` is, but for Java `cassandra` has a lower
`max_tracked_files` cap than `spring-framework` (11400 against 15000), and the `js`
preset (`eslint/eslint`) was not run; JavaScript counts below are the `.js` files inside
the Python and TypeScript repos. One preset at a time, with
`scripts/registry-diff-gate.sh` run from an empty directory:

```sh
scripts/registry-diff-gate.sh <empty-expected-diff> --base-bin $R --head-bin $R \
  --lang <preset> --repos <repo> --no-assessment
```

`$R` is a release build of `origin/master`, used for both sides, so the gate is a
determinism check and the expected diff is empty
(`docs/non-rust-parity-expected-diff/T3-7a.txt`). The gate configures every registered
name (173) with no language scope and with the committed `scripts/corpus-config.json`,
and disables `duplicate-code-cross-file` for the preset. So the gate counts describe the
unscoped registry, not the default-on or the opt-in surface of any language (the ktor
opt-in run below is the exception). They come from the head side's findings.

Which build produced which column:

- ktor and django were rerun on `7ab56059` (release build, both sides the same binary,
  `GATE PASS`, 2501 findings in 35 checks and 2424 in 27). Every per-check count in
  their columns below matches the earlier numbers. The rerun cloned django at
  `bb4be85f88aa`, later than the `f4fa8276` pinned in the table and in the sample's
  permalinks; the counts are equal anyway.
- nowinandroid, spring-framework and angular columns are from the earlier runs on
  `99cb031e`. Their outputs were not kept and they were not rerun here (about 1300 s
  and 1100 s of gate wall time for spring and angular). To recount one, run the command
  above for its preset and count `<repo>.head.out` lines per check name.

| Language | Repo | Commit | Snapshot files | Findings (checks firing) | Wall time |
|---|---|---|---|---|---|
| Kotlin | `android/nowinandroid` | `2982e63cb691ad49cd009aab43dc206fee6699c2` | 714 | 301 (14) | 41 s |
| Kotlin | `ktorio/ktor` | `9114b4f6d02a7ada26502525c3a144e9742e5e83` | 2929 | 2501 (35) | 510 s |
| Python | `django/django` | `f4fa8276dde1587cdc79d5eb6c97ab3122f680b7` | 4461 | 2424 (27) | 163 s |
| Java | `spring-projects/spring-framework` | `afe05864294a9a6f85adf9c18fa7867fb1955163` | 11420 | 13223 (42) | 1332 s |
| TypeScript | `angular/angular` | `cc84d0dcd204001988a4ff0214d71c4066f46199` | 11733 | 16896 (56) | 1072 s |

Wall times are for the base and head runs together on an overloaded machine, so
they are not timing evidence.

## Model-arm findings per repo

Only the non-Go, non-Rust arms and the Go-arm bare names that ran on those files.
`parameter-object` is left out (T3.1c covers its corpus run) and so are the `-rust`
names that fired on Angular's Rust files.

| Check | nowinandroid | ktor | django | spring-framework | angular |
|---|---|---|---|---|---|
| `feature-envy` | 0 | 8 | 0 | 17 | 8 |
| `god-class` | 0 | 2 | 0 | 7 | 28 |
| `isp-fat-interface-<lang>` | 0 | 2 | n/a | 55 | 7 |
| `package-size-<lang>` | 0 | 28 | 20 (+1 JS) | 197 (+1 Kotlin) | 113 (+20 JS) |
| `remove-middle-man[-<lang>]` | 0 | 0 | 0 | 2 | 1 |
| `single-call-site-delegation[-<lang>]` | 0 | 14 | 16 | 70 (+1 Kotlin) | 243 (242 TS, 1 JS) |
| `extract-superclass` | 0 | 5 | 0 | 72 | 0 |
| `pull-up-method` | 0 | 1 | 3 | 22 | 0 |
| `pull-up-constructor-body` | 0 | 0 | 1 | 10 | 0 |
| `pull-up-field` | 0 | 24 | 0 | 51 | 5 |
| `push-down-method` | 0 | 0 | 26 | 82 | 0 |
| `push-down-field` | 0 | 0 | 0 | 2 | 0 |
| `remove-subclass` | 0 | 0 | 19 | 2 | 0 |
| `collapse-hierarchy` | 0 | 2 | 61 | 10 | 0 |

The ktor and django columns count the head run's findings per check name in the gate's
`<repo>.head.out`.

### Opted-in view on ktor

The gate's view is unscoped. To see what an opted-in user gets on one repo, ktor at
`9114b4f6d02a` was copied to a scratch directory and each family was enabled with
`kibitzer check enable <name> --lang kotlin` (for `feature-envy` the command prints an
entry instead of writing one, and that entry was added to `.kibitzer/inspect.json` by
hand). Then `kibitzer run ktor` on `7ab56059`, 849 findings in total, counted per
check name:

| Check | Gate (unscoped) | Opted in |
|---|---|---|
| `feature-envy` | 8 | 8 |
| `god-class` | 2 | 2 |
| `isp-fat-interface-kotlin` | 2 | 2 |
| `package-size-kotlin` | 28 | 28 |
| `single-call-site-delegation-kotlin` | 14 | 14 |
| `remove-middle-man-kotlin` | 0 | 0 |
| `pull-up-method` (default-on) | 1 | 1 |
| `pull-up-constructor-body` (default-on) | 0 | 0 |
| `pull-up-field` | 24 | 0 (`check enable`: not built yet) |
| `extract-superclass` | 5 | 0 (not built yet) |
| `collapse-hierarchy` | 2 | 0 (not built yet) |
| `push-down-method`, `push-down-field`, `remove-subclass` | 0 | 0 (not built yet) |

So for Kotlin on ktor the opt-in checks report what the gate reports, and the gate-only
hierarchy names report nothing, which is the "Gate-only surface" claim below measured
rather than read off `hierarchy_scope`. The same opted-in run was not done for the
other four repos.

How to read it:

- Zero on nowinandroid is real, not a scoping miss: the same config reports
  `god-class`, `feature-envy`, `isp-fat-interface-kotlin` and
  `remove-middle-man-kotlin` on the `testdata/language-parity-model/*/kt` fixtures.
  nowinandroid is a small app (714 files); ktor is the Kotlin repo with model-arm
  findings (8 `feature-envy`, 2 `god-class`, 2 `isp-fat-interface-kotlin`, 5
  `extract-superclass`, 24 `pull-up-field`).
- Shipped surface (default-on today, no config, checked with `kibitzer check enable
  <name> --lang <language>` on `7ab56059`, which answers "already enabled by default"):
  - `pull-up-method` and `pull-up-constructor-body` for TypeScript, JavaScript, Java and
    Kotlin. `hierarchy_scope` in `src/config.rs` excludes only Python for them. What
    users get on these corpora: spring 22 and 10, ktor 1 and 0, angular 0 and 0.
  - `remove-subclass` for TypeScript and JavaScript only (angular: 0). The fixtures
    `testdata/language-parity-model/remove-subclass/{ts,js}` fire under a default
    `kibitzer run`.
- Gate-only surface (the no-scope config makes them fire; a default run or an opt-in
  does not): `extract-superclass`, `pull-up-field` and `push-down-field` on TypeScript,
  JavaScript, Java and Kotlin; `push-down-method`, `remove-subclass` and
  `collapse-hierarchy` on Java and Kotlin (the scope excludes them); every hierarchy
  name on Python (the scope is `!**/*.py`). `push-down-method` on TypeScript and
  JavaScript is a different case: the scope does not exclude it, but the model prunes
  TS/JS class methods, so it is registered and never fires (angular: 0).
  `check enable` answers "not built yet (see #298)" for each, except JavaScript
  `pull-up-field`, which it answers with "not applicable". `collapse-hierarchy` is
  also "not built yet" for TypeScript and JavaScript even though `hierarchy_scope` does
  not exclude them, and its `ts` and `js` fixtures give no finding under a default run,
  so it is gate-only on every non-Go language. These counts show what a corpus run
  would face if the exclusions were lifted (T3.7b-d).
- The other model checks (`feature-envy`, `god-class`, `isp-fat-interface-*`,
  `remove-middle-man*`, `single-call-site-delegation*`, `package-size-*` outside Go)
  are opt-in, so their counts are also an unscoped-registry view.
- Python field data missed the T3.2a recall bar, so `feature-envy` and
  `god-class` are zero on django by design (`docs/language-parity.md`, the `feature-envy`
  and `god-class` Python rows of the detail table: `Planned: #298`).

## Pending, not guessed

| Item | Waits on |
|---|---|
| `parameter-object` corpus run for JavaScript, Python, Java, Kotlin | T3.1c |
| `feature-envy`, `god-class` on Python | Python field data (`Planned: #298`) |
| `isp-fat-interface` on Python | evidence gate T4.1h |
| Lifting the gate-only hierarchy names (see "Gate-only surface") on Java, Kotlin, Python, TypeScript, JavaScript | per-language scope lift after a corpus run (T3.7b-d) |
| Verdicts for the shipped `pull-up-method` and `pull-up-constructor-body` findings on Java, Kotlin, TypeScript and JavaScript | a recorded independent labeler under the T0.5a rubric |
| Re-labeling under the T0.5a rubric by a recorded independent labeler, Wilson bounds, and any `O` to `D` promotion | the rubric of T0.5a and a fresh labeler |

## Sample

`docs/backtest-triage/non-rust-model-arm-sample.json` holds 281 findings across four
repos (spring-framework 115, angular 61, django 55, ktor 50; ktor is the Kotlin repo, and
nowinandroid has no model-arm findings to sample): up to 10 per (repo, check), drawn
round-robin across the top two path components with `random.seed(37)`. Whole-package
checks (`package-size-*`, `isp-fat-interface-*`) carry `package:<dir>` in `file`, no
`line` and no permalink; the others carry a commit-pinned permalink. Two findings can
share `(repo, check, file, line)` (two interfaces in one package, two
`extract-superclass` pairs on one line), so each entry has an `id`, the first 12 hex
digits of the SHA-1 of `repo|check|file|line|message`, which is unique in the file.

It is a flat file, not the per-repo-slug layout of `docs/backtest-triage/README.md`, and
`scripts/backtest-triage.py` was not used: that layout stores verdicts, and there are
none to store.

The sample file carries no verdict, and neither does the triage store. An earlier
commit (`4740dc51`) put 228 verdicts into `docs/backtest-triage/<repo>/<rule>.jsonl`
with no labeler or rubric recorded. `scripts/backtest-triage.py` reads that store for
its Wilson and Clopper-Pearson rates, so they were removed from it: the promotion
evidence rule needs a recorded independent labeler, and these were not one. They stay
in git history and are not evidence. Nothing here derives a false-positive rate.

Limits: the sample is capped per check, so rare layouts inside a check with
hundreds of findings (`package-size-java`, `single-call-site-delegation`) are
thin; the repos are one per language, so a pooled two-repo claim is not
possible from this run (Kotlin has two repos, nowinandroid with no findings and ktor
with 50 sampled, and no verdicts on either).
