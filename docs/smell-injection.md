# Smell injection: recall on real code

`scripts/inject-smells.py` measures a checker's recall on code that reviewers already accepted. It
takes real corpus files, inserts one smell into one function, and counts a **hit** when the target
rule reports a finding inside that function and the function had no such finding before. This
removes the one-author limit of [`seeded-recall-results.md`](seeded-recall-results.md) and cannot be
inflated by findings the checker already reports on the untouched file. It does not measure false
positives; corpus backtests do.

```
python3 -I scripts/inject-smells.py run --repos ~/code/github.com/etcd-io/etcd ... \
    --per-repo 40 --seed 1 --bin target/release/kibitzer --json out.json
python3 -I scripts/test_inject_smells.py
```

Scope: Go, the `syntax-rules` checker (ten rules) plus four per-file `go-*` checkers (below), plus a `noop` control (a trailing
comment on the function header; it must score 0 hits, and the run exits 2 if it does not). The
function is chosen at random per (seed, file, rule), so a run on a rule subset picks the same
functions as a full run. Exit code 2 also covers any checker error and a run that measured nothing.

## Run (binary built from 0.1.33, seed 1)

Five repos (etcd, kubernetes, helm, terraform, nomad), up to 40 files of 30-600 lines each, one
random applicable function per file and rule. Files with a `// Code generated ... DO NOT EDIT`
header are not sampled: the checker skips them for several rules, so they only produce false misses.
Two kinds of trial are left out of the recall denominator: `skipped` (no function the mutation fits;
12 per rule, 141 for the two return-based rules, which need a function without results) and
`saturated` (the chosen function already had the rule, so a gain cannot be seen). A second run was
byte-identical.

| mutation | hits | 95% Wilson | saturated |
|---|---|---|---|
| noop (control) | 0/188 | 0.00-0.02 | 0 |
| long-parameter-list | 188/188 | 0.98-1.00 | 0 |
| flag-argument | 185/185 | 0.98-1.00 | 3 |
| deep-nesting | 182/182 | 0.98-1.00 | 6 |
| long-function | 168/168 | 0.98-1.00 | 20 |
| unreachable-code | 59/59 | 0.94-1.00 | 0 |
| consolidate-conditional | 59/59 | 0.94-1.00 | 0 |
| decompose-conditional | 187/187 | 0.98-1.00 | 1 |
| replace-magic-literal | 185/185 | 0.98-1.00 | 3 |
| remove-control-flag | 188/188 | 0.98-1.00 | 0 |
| extract-variable | 188/188 | 0.98-1.00 | 0 |

### Go checkers (`go-*`), same repos, seed 1, 0.1.33 binary

Four per-file Go checkers print no `[rule]`, so a finding counts for the checker's own name. Same
trial rules as above; `go-blank-imports` is file-level (the import is added after the `package`
line and the whole file is the span, so a file that already had the finding is `saturated`).

| mutation | hits | 95% Wilson | saturated |
|---|---|---|---|
| go-ignored-error (`v, _ := lookup(1)`) | 184/184 | 0.98-1.00 | 4 |
| go-error-context (two `%w` wraps + `if e != nil { return e }`) | 180/180 | 0.98-1.00 | 8 |
| go-type-switch-density (5-case `switch x.(type)`) | 187/187 | 0.98-1.00 | 1 |
| go-blank-imports (`import _ "net/http/pprof"`, no comment) | 188/188 | 0.98-1.00 | 0 |

The noop control stayed 0/188. **Disclosure:** the first `go-error-context` mutation added one `%w`
wrap and scored 143/180 (79%). All 37 misses were the checker's own gate, not a rule gap: it stays
silent unless the file has two `%w` sites, or no more bare passthroughs than wraps
(`wrapping_convention_established`, `src/checkers/go_error_context.rs`). The mutation was changed to
establish a convention (two wraps, on other names so the passthrough is not seen as already wrapped)
after seeing that, and the 100% above is for files where the checker is allowed to speak. In a file
with one existing wrap and several bare returns, an added bare return is not flagged by design.

`unreferenced-private-symbol` is not in this slice: it needs the whole-repo model
(`src/unreferenced_symbols.rs`), not a per-file `check native` run.

The two return-based rows are measured only on files that have a function without results, so they
are not comparable to the other rows. 100% is a ceiling for blatant injections, not a recall estimate
for organic smells: see the limits.

## What changed during review

Two review rounds changed the first version of this harness, and the first version's numbers should
not be quoted.

- It reported 0/188 on `replace-magic-literal`, `remove-control-flag` and `extract-variable`, and this
  page called that a likely checker gap. The mutations could not trigger those rules as
  `docs/syntax-rules.md` defines them (three different literals instead of one repeated three times; a
  flag read inside the loop body; a flat expression instead of a deeply nested condition). That claim
  is retracted. The three mutations were rewritten after the zeros were seen, so they are not blind in
  the sense of the original protocol; they were fixed against the rule definitions, not tuned until
  they fired.
- After that fix the same rules, plus `consolidate-conditional` and `decompose-conditional`, still
  showed about 90%. Every one of those misses was in a generated file, which the checker skips by
  design. Generated files are no longer sampled.
- It scored a trial a miss when the function already carried the rule (understating `long-function`),
  and its no-op control added a line, which two functions sitting exactly at the `long-function`
  threshold turned into a false hit.

## Limits

- **Crude mutations.** They add a smell without making the surrounding code coherent (dummy `_ = N`
  statements, undefined callees). A hit shows the checker sees that shape; a miss would need
  checking against the rule definition before it is read as a checker gap.
- **Blatant smells.** Synthetic injections are the easy case; the seeded suite's `subtle` tier
  recalls far less. Do not read 100% as recall on organic smells.
- **Rules that read several functions** (duplication, feature envy, hierarchy checks) cannot be
  injected this way.
- **Header coverage.** Only single-line function headers without func-typed or variadic parameters
  are mutated; generics-heavy and multi-line headers are never targeted.
- **Default config only.** The checker runs on a copy named `code.go` in a temp directory, so a
  repo's `.kibitzer/inspect.json` thresholds and overrides do not apply.
- **Go and `syntax-rules` only.** Other languages and the architecture checkers are not covered.
- **Blind-authoring is an assertion.** The mutations were written from catalog descriptions, not
  from checker thresholds; nothing in the repository history can show that.
