# Smell injection: recall on real code

`scripts/inject-smells.py` measures a checker's recall on code that reviewers already accepted. It
takes real corpus files, inserts one smell into one function, and counts a **hit** when the mutated
file has more findings for the target rule than the original. This removes the one-author limit of
[`seeded-recall-results.md`](seeded-recall-results.md) and cannot be inflated by findings the checker
already reports on the untouched file. It does not measure false positives; corpus backtests do.

```
python3 -I scripts/inject-smells.py run --repos ~/code/github.com/etcd-io/etcd ... \
    --per-repo 40 --seed 1 --bin target/release/kibitzer --json out.json
python3 -I scripts/test_inject_smells.py
```

Scope of this first slice: Go, the `syntax-rules` checker, ten rules plus a `noop` control. Mutations
are written from each smell's catalog description without reading checker thresholds, and a mutation
is not changed after seeing a result. Exit code 2 if any checker call errors or the control scores a hit.

## First run (kibitzer 0.1.33, seed 1)

Five repos (etcd, kubernetes, helm, terraform, nomad), up to 40 files of 30-600 lines each, one
random applicable function per file and rule. Trials where no function fits are skipped and not counted
(the two return-based mutations need a function without results, hence their n of 62).

| mutation | hits | 95% Wilson |
|---|---|---|
| noop (control) | 0/188 | 0.00-0.02 |
| long-parameter-list | 182/186 (98%) | 0.95-0.99 |
| flag-argument | 185/186 (99%) | 0.97-1.00 |
| deep-nesting | 184/188 (98%) | 0.95-0.99 |
| long-function | 161/188 (86%) | 0.80-0.90 |
| unreachable-code | 62/62 (100%) | 0.94-1.00 |
| consolidate-conditional | 54/62 (87%) | 0.77-0.93 |
| decompose-conditional | 167/188 (89%) | 0.84-0.93 |
| replace-magic-literal | 0/188 | 0.00-0.02 |
| remove-control-flag | 0/188 | 0.00-0.02 |
| extract-variable | 0/188 | 0.00-0.02 |

The three rules at zero here were also missed in the seeded suite (6/6, 5/6, 6/6 seeded cases), so two independently authored sets agree. That makes a checker gap more likely than a bad mutation. It is INFERRED, not confirmed: the checker source
was not read.

## Limits

- **The mutations are crude.** They add a smell to a function without making the surrounding code
  coherent (no matching call sites, dummy `_ = N` statements). A hit shows the checker sees that
  shape; a miss on a rule other than the three above could be the mutation, not the checker.
- **High recall here is partly the point of the mutations.** Synthetic smells are blatant; the
  seeded suite's `subtle` tier recalls far less. Do not read 98% as the recall on organic smells.
- **One mutation per file, applied to a random function.** Rules that need interaction between
  functions (duplication, feature envy, hierarchy checks) cannot be injected this way.
- **Go only.** Other languages and the architecture checkers are not covered.
