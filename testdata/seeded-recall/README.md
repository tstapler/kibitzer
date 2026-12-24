# Seeded-recall suite

Corpus backtests (`docs/backtest-repos.md`, `scripts/backtest-triage.py`) measure **false
positives** only. This suite measures the other half: **does the checker fire on a smell that
is really there?** Each case is a small program with a known smell (`expect: fire`) or its
refactored clean twin (`expect: quiet`). `scripts/seeded-recall.py run` reports recall per
checker (with a Wilson interval and a severity breakdown) and how often a checker fires on the
clean twin. Combined with a corpus false-positive rate it gives a PPV estimate
(`seeded-recall.py ppv`), which is a model at an assumed prevalence, not a measurement.

## Layout

```
testdata/seeded-recall/cases/<checker>__<smell-slug>__<NN>[-clean]/
    case.json
    <source files>
```

`case.json`:

| key | meaning |
|---|---|
| `checker` | name passed to `kibitzer check native\|architecture` |
| `mode` | `native` (one file) or `architecture` (whole directory) |
| `target` | file (native) or `.` (architecture), relative to the case dir |
| `smell` | the catalog smell or refactoring name (Fowler's catalog names are labels, not text) |
| `expect` | `fire` or `quiet` |
| `rule` | optional: only findings whose `[rule]` tag equals this count. Set it for catalog checkers (`syntax-rules*` emit many rules); omit it when the checker has one rule |
| `severity` | `blatant`, `moderate` or `subtle` (required for `fire`); see below |
| `twin_of` | for `quiet`: id of the positive case it refactors |
| `why` | one line: what makes this a real instance of the smell |
| `excluded` | optional reason string: the case is left out of the statistics (see `RETIRED.md`); a twin of an excluded case must be excluded too |

Every `fire` case should have a `quiet` twin: the same code after the textbook refactoring.

## Authoring protocol (blind)

1. **Write from the smell's definition, not from the checker.** Do not read the checker's
   source, its docs, its `*-false-positives.md`, or its thresholds. Pick sizes and shapes the way
   a reviewer would describe the smell. The point is to measure whether the checker agrees with
   a reasonable human, not to confirm the checker agrees with itself.
2. **Do not run the checker on your cases**, and never change a case's smell after seeing
   a result. A case that is wrong as code (does not compile, does not parse) is fixed with
   `go build`/`gofmt -e`/`python3 -m py_compile` etc. A case whose smell is wrong is kept on disk
   with an `excluded` reason in `case.json`, listed in `RETIRED.md`, and left out of the
   statistics; it is not edited to pass.
3. **Original code only.** Reconstruct examples from the catalog's description of each smell
   (name, symptom, motivation). Do not copy the book's code listings (copyrighted).
4. **Spread severity** across each checker's cases: roughly a third `blatant` (any reviewer
   flags it), a third `moderate` (a reviewer would likely flag it), a third `subtle` (real but
   a reviewer might let it through). A suite of only blatant cases measures nothing.
5. **Vary style**: domains, naming, sizes, idioms. At least 6 `fire` cases per checker
   (per language for catalog checkers); more where the checker has several rules.
6. `seeded-recall.py validate` checks the schema without running any checker.

## Reading the numbers

- Recall on `blatant` cases is a floor test; the `moderate`/`subtle` split is the informative
  number. A narrow interval needs n of 30+ per checker; most checkers here have fewer, so read
  the interval, not the point estimate.
- Authors are one model's idea of "representative". Treat recall as an estimate of agreement
  with that author, not a population rate. Real transcript edits (`kibitzer check backtest`)
  remain the other check.
- `quiet` twins show the checker is not simply firing on everything of that shape; they are
  not a false-positive rate (that comes from the corpus).
