# Independent labels for the TS/JS group sample (T3.7d, 2026-12-31)

An independent labeler read each of the 61 sampled findings in `tsjs-group-2026-12-31.sample.json` at the
pinned SHAs (`eslint/eslint` `1f911d79`, `angular/angular` `cc84d0dc`, shallow clones) and wrote
`tsjs-group-2026-12-31.labels.jsonl` (one line per finding: `idx`, `check`, `file`, `line`, `verdict`, `note`).
The labeler had not seen any author triage. Rubric: `tp` when the finding names a real smell a maintainer would
act on; `fp` when the code is a visitor, framework callback, template-bound or public API member, test or
vendored data, or the check's own claim is wrong; `needs_discussion` when reasonable reviewers split.

The Wilson 95% upper bound counts `needs_discussion` as a false positive. Per-check n is 6 (1 for
`remove-middle-man`, 12 for the two larger strata), so every bound is far above the 40% promotion cap.
**No check qualifies for promotion from this sample**; the sample is also too small to rank checks.

| Check | n | tp | fp | needs_discussion | Wilson 95% upper bound of FP rate |
|---|---|---|---|---|---|
| `feature-envy` | 6 | 0 | 4 | 2 | 100% |
| `god-class` | 6 | 3 | 1 | 2 | 81% |
| `isp-fat-interface-typescript` | 6 | 1 | 5 | 0 | 97% |
| `package-size-javascript` | 6 | 1 | 5 | 0 | 97% |
| `package-size-typescript` | 6 | 2 | 4 | 0 | 90% |
| `parameter-object` | 6 | 0 | 5 | 1 | 100% |
| `remove-middle-man` | 1 | 0 | 1 | 0 | 100% |
| `single-call-site-delegation` | 12 | 2 | 10 | 0 | 95% |
| `unreferenced-private-symbol` | 12 | 0 | 10 | 2 | 100% |
| Total | 61 | 9 | 45 | 7 | |

Findings worth fixing, not just counting:

- `unreferenced-private-symbol` fires on members that are not private (`handleInitClick`, `getFinalKeyframe`,
  `biggerEquals`, `exportProfilerResults`) and on framework callbacks, template-bound methods, named function
  expressions and dynamic table lookups (`descIN`).
- `single-call-site-delegation` counts call sites by name, so a same-named method elsewhere is counted as the
  call site (`getCursorOffset`), and it flags public API members and non-delegating bodies.
- `isp-fat-interface-typescript` flags visitor interfaces, whose partial use by implementers is by design.
- `package-size-*` counts test directories, fixtures and vendored files toward the total.
- `parameter-object` groups same-named parameters across unrelated functions and interface implementations.
