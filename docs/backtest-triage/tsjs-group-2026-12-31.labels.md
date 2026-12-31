# Independent labels for the TS/JS group sample (T3.7d, 2026-12-31)

A single labeler read each of the 61 sampled findings in `tsjs-group-2026-12-31.sample.json` at the
pinned SHAs (`eslint/eslint` `1f911d79`, `angular/angular` `cc84d0dc`, shallow clones) and wrote
`tsjs-group-2026-12-31.labels.jsonl` (one line per finding: `idx`, `repo`, `sha`, `check`, `rule`, `file`, `line`, `message`, `verdict`, `note`; `idx` is the index into `findings` of the sample file).
The labeler reports not having seen any author triage; that is not verifiable from this repo, so the owner's "independent labeler" condition is **not established** here. Verdicts use the store's values (`docs/backtest-triage/README.md`). Rubric: `true_positive` when the finding names a real smell a maintainer would
act on; `false_positive` when the code is a visitor, framework callback, template-bound or public API member, test or
vendored data, or the check's own claim is wrong; `needs_discussion` when reasonable reviewers split.

The Wilson 95% upper bound counts `needs_discussion` as a false positive. Rows are per check and repo (n is 6, or 1 for
`remove-middle-man`), so no row pools repos or languages, and every bound is far above the 40% promotion cap.
**No check qualifies for promotion from this sample**; the sample is also too small to rank checks.

This file is a one-off outside the per-repo store (`scripts/backtest-triage.py mark` was not used), so
`backtest-triage.py list` does not see these rows. The raw check output behind the sample is not committed;
`tsjs-group-2026-12-31.mk_sample.py` documents how it was drawn.

| Check | Repo | n | true_positive | false_positive | needs_discussion | Wilson 95% upper bound of FP rate |
|---|---|---|---|---|---|---|
| `feature-envy` | `angular/angular` | 6 | 0 | 4 | 2 | 100% |
| `god-class` | `angular/angular` | 6 | 3 | 1 | 2 | 81% |
| `isp-fat-interface-typescript` | `angular/angular` | 6 | 1 | 5 | 0 | 97% |
| `package-size-javascript` | `eslint/eslint` | 6 | 1 | 5 | 0 | 97% |
| `package-size-typescript` | `angular/angular` | 6 | 2 | 4 | 0 | 90% |
| `parameter-object` | `angular/angular` | 6 | 0 | 5 | 1 | 100% |
| `remove-middle-man` | `angular/angular` | 1 | 0 | 1 | 0 | 100% |
| `single-call-site-delegation` | `angular/angular` | 6 | 0 | 6 | 0 | 100% |
| `single-call-site-delegation` | `eslint/eslint` | 6 | 2 | 4 | 0 | 90% |
| `unreferenced-private-symbol` | `angular/angular` | 6 | 0 | 4 | 2 | 100% |
| `unreferenced-private-symbol` | `eslint/eslint` | 6 | 0 | 6 | 0 | 100% |
| Total | | 61 | 9 | 45 | 7 | |

Findings worth fixing, not just counting:

- `unreferenced-private-symbol` fires on members that are not private (`handleInitClick`, `getFinalKeyframe`,
  `biggerEquals`, `exportProfilerResults`) and on framework callbacks, template-bound methods, named function
  expressions and dynamic table lookups (`descIN`).
- `single-call-site-delegation` counts call sites by name, so a same-named method elsewhere is counted as the
  call site (`getCursorOffset`), and it flags public API members and non-delegating bodies.
- `isp-fat-interface-typescript` flags visitor interfaces, whose partial use by implementers is by design.
- `package-size-*` counts test directories, fixtures and vendored files toward the total.
- `parameter-object` groups same-named parameters across unrelated functions and interface implementations.
