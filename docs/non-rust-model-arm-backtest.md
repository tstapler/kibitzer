# Model-arm checks on non-Go corpora (T3.7a)

Counts and a labeled sample for the Go-arm model checks that already run on
TypeScript, Java, Kotlin and Python code. Nothing here promotes a check: the labels
were not produced under the T0.5a rubric by a recorded independent labeler, so there
is no Wilson bound, and every name stays opt-in (see `docs/language-parity.md` for the per-language cells).

## What was run

One repo per language, the smallest preset repo in `scripts/corpus-presets.json`
for that language, shallow-cloned. One preset at a time, with
`scripts/registry-diff-gate.sh` run from an empty directory:

```sh
scripts/registry-diff-gate.sh <empty-expected-diff> --base-bin $R --head-bin $R \
  --lang <preset> --repos <repo> --no-assessment
```

`$R` is the release build of `origin/master` at `99cb031e`, used for both sides,
so the gate is a determinism check and the expected diff is empty
(`docs/non-rust-parity-expected-diff/T3-7a.txt`). The gate configures every
registered name (173) with no language scope and with the committed
`scripts/corpus-config.json`, and disables `duplicate-code-cross-file` for
the preset. The counts below come from the head side's findings.

| Language | Repo | Commit | Snapshot files | Findings (checks firing) | Wall time |
|---|---|---|---|---|---|
| Kotlin | `android/nowinandroid` | `2982e63cb691ad49cd009aab43dc206fee6699c2` | 714 | 301 (14) | 41 s |
| Python | `django/django` | `f4fa8276dde1587cdc79d5eb6c97ab3122f680b7` | 4461 | 2424 (27) | 163 s |
| Java | `spring-projects/spring-framework` | `afe05864294a9a6f85adf9c18fa7867fb1955163` | 11420 | 13223 (42) | 1332 s |
| TypeScript | `angular/angular` | `cc84d0dcd204001988a4ff0214d71c4066f46199` | 11733 | 16896 (56) | 1072 s |

Wall times are for the base and head runs together on an overloaded machine, so
they are not timing evidence.

## Model-arm findings per repo

Only the non-Go, non-Rust arms and the Go-arm bare names that ran on those files.
`parameter-object` is left out (T3.1c covers its corpus run) and so are the `-rust`
names that fired on Angular's Rust files.

| Check | nowinandroid | django | spring-framework | angular |
|---|---|---|---|---|
| `feature-envy` | 0 | 0 | 17 | 8 |
| `god-class` | 0 | 0 | 7 | 28 |
| `isp-fat-interface-<lang>` | 0 | n/a | 55 | 7 |
| `package-size-<lang>` | 0 | 20 (+1 JS) | 197 (+1 Kotlin) | 113 (+20 JS) |
| `remove-middle-man[-<lang>]` | 0 | 0 | 2 | 1 |
| `single-call-site-delegation[-<lang>]` | 0 | 16 | 70 (+1 Kotlin) | 243 (242 TS, 1 JS) |
| `extract-superclass` | 0 | 0 | 72 | 0 |
| `pull-up-method` | 0 | 3 | 22 | 0 |
| `pull-up-constructor-body` | 0 | 1 | 10 | 0 |
| `pull-up-field` | 0 | 0 | 51 | 5 |
| `push-down-method` | 0 | 26 | 82 | 0 |
| `push-down-field` | 0 | 0 | 2 | 0 |
| `remove-subclass` | 0 | 19 | 2 | 0 |
| `collapse-hierarchy` | 0 | 61 | 10 | 0 |

How to read it:

- Zero on nowinandroid is real, not a scoping miss: the same config reports
  `god-class`, `feature-envy`, `isp-fat-interface-kotlin` and
  `remove-middle-man-kotlin` on the `testdata/language-parity-model/*/kt` fixtures.
- The hierarchy rows (`extract-superclass`, `pull-up-*`, `push-down-*`,
  `remove-subclass`, `collapse-hierarchy`) fire on Python and Java here only
  because the gate config has no scope. For most of them `kibitzer check enable
  --lang <language>` answers "not built yet (see #298)" (`pull-up-method`,
  `pull-up-constructor-body` and `remove-subclass` instead report "already enabled
  by default" for TypeScript, JavaScript, Java and Kotlin), and
  `docs/language-parity.md` records the default scope as excluding the language. The numbers show what a corpus run
  would face; they are not a shipped surface.
- Python field data missed the T3.2a recall bar, so `feature-envy` and
  `god-class` are zero on django by design (`docs/language-parity.md`, rows 27 and
  28, Python cell: `Planned: #298`).

## Pending, not guessed

| Item | Waits on |
|---|---|
| `parameter-object` corpus run for JavaScript, Python, Java, Kotlin | T3.1c |
| `feature-envy`, `god-class` on Python | Python field data (`Planned: #298`) |
| `isp-fat-interface` on Python | evidence gate T4.1h |
| Hierarchy arms on Java, Kotlin, Python, TypeScript, JavaScript | per-language scope lift after a corpus run (T3.7b-d) |
| Re-labeling under the T0.5a rubric by a recorded independent labeler, Wilson bounds, and any `O` to `D` promotion | the rubric of T0.5a and a fresh labeler |

## Sample

`docs/backtest-triage/non-rust-model-arm-sample.json` holds 231 findings: up to
10 per (repo, check), drawn round-robin across the top two path components with
`random.seed(37)`. Whole-package checks (`package-size-*`,
`isp-fat-interface-*`) carry `package:<dir>` in `file` and no permalink; the
others carry a commit-pinned permalink.

The sample file itself carries no verdict. Verdicts are in the triage store
(`docs/backtest-triage/<repo>/<rule>.jsonl`, 32 files, 228 lines): 155
`false_positive`, 56 `needs_discussion`, 17 `true_positive`. The store keys on
(file, line, rule), so some sample rows share one key: two `isp-fat-interface-java` rows in
`org/springframework/web/servlet/function` and three
`isp-fat-interface-typescript` rows in `packages/compiler/src/output`. Each group
gets one verdict, which is why 231 rows give 228 lines. The commit history does not record who labeled or under which rubric, so
these verdicts are not counted as independent evidence here: no false-positive
rate or Wilson bound is derived from them, and no check is promoted.

Limits: the sample is capped per check, so rare layouts inside a check with
hundreds of findings (`package-size-java`, `single-call-site-delegation`) are
thin; the repos are one per language, so a pooled two-repo claim is not
possible from this run.
