# Seeded-recall results

First run of the suite in `testdata/seeded-recall/` (protocol and case format: its README) against
kibitzer 0.1.33 (`scripts/seeded-recall.py run`). Corpus runs measure false positives; this measures
recall on authored smells. Everything below is a measurement of agreement with one author's idea of each
smell, written blind to the checkers, not a population rate.

**Totals** (excluded cases left out, see `RETIRED.md`): 189 of 350 seeded smells fired (54%);
349 of 349 clean twins stayed quiet. By severity: blatant 72/112 (64%), moderate 68/131 (52%), subtle 49/107 (46%).
Pooling checkers is only a headline; read the per-checker table.

## Recall per checker

6 positives per checker (4-5 for some), so each interval is wide (6/6 is 61%-100%; 0/6 is 0%-39%).
"Default" means the checker is in `default_checks()`; opt-in checkers are off in a stock install, so their
recall does not describe default behaviour.

| checker | state | recall | 95% Wilson | by severity | twins quiet |
|---|---|---|---|---|---|
| `go-ignored-error` | default | 6/6 | 61%-100% | b 2/2, m 2/2, s 2/2 | 6/6 |
| `go-type-switch-density` | default | 6/6 | 61%-100% | b 2/2, m 2/2, s 2/2 | 6/6 |
| `parameter-object` | default | 6/6 | 61%-100% | b 2/2, m 2/2, s 2/2 | 5/5 |
| `primitive-obsession` | default | 6/6 | 61%-100% | b 2/2, m 2/2, s 2/2 | 6/6 |
| `pull-up-field` | default | 6/6 | 61%-100% | b 2/2, m 2/2, s 2/2 | 6/6 |
| `remove-subclass` | default | 6/6 | 61%-100% | b 2/2, m 2/2, s 2/2 | 6/6 |
| `single-call-site-delegation` | opt-in | 5/5 | 57%-100% | b 2/2, m 1/1, s 2/2 | 5/5 |
| `go-blank-imports` | default | 5/6 | 44%-97% | b 2/2, m 2/2, s 1/2 | 6/6 |
| `sentinel-return-python` | opt-in | 5/6 | 44%-97% | b 2/2, m 1/2, s 2/2 | 6/6 |
| `unreferenced-private-symbol` | opt-in | 5/6 | 44%-97% | b 2/2, m 2/2, s 1/2 | 6/6 |
| `sentinel-return-java` | default | 4/5 | 38%-96% | b 2/2, m 1/2, s 1/1 | 5/5 |
| `syntax-rules-java` | default | 16/20 | 58%-92% | b 4/5, m 8/10, s 4/5 | 20/20 |
| `syntax-rules-python` | default | 16/20 | 58%-92% | b 4/5, m 8/10, s 4/5 | 20/20 |
| `syntax-rules-rust` | default | 16/20 | 58%-92% | b 4/5, m 8/10, s 4/5 | 20/20 |
| `syntax-rules-typescript` | default | 16/20 | 58%-92% | b 4/5, m 8/10, s 4/5 | 20/20 |
| `go-file-size` | default | 4/6 | 30%-90% | b 2/2, m 2/2, s 0/2 | 6/6 |
| `go-table-driven-test-candidate` | default | 4/6 | 30%-90% | b 2/2, m 1/2, s 1/2 | 6/6 |
| `remove-middle-man` | opt-in | 4/6 | 30%-90% | b 2/2, m 2/2, s 0/2 | 6/6 |
| `sentinel-return-kotlin` | default | 3/5 | 23%-88% | b 2/2, m 0/2, s 1/1 | 5/5 |
| `sentinel-return-typescript` | opt-in | 3/5 | 23%-88% | b 2/2, m 0/2, s 1/1 | 5/5 |
| `comment-quality-go` | default | 3/6 | 19%-81% | b 2/2, m 0/2, s 1/2 | 6/6 |
| `comment-quality-python` | default | 3/6 | 19%-81% | b 2/2, m 0/2, s 1/2 | 6/6 |
| `comment-quality-typescript` | default | 3/6 | 19%-81% | b 2/2, m 0/2, s 1/2 | 6/6 |
| `go-encapsulate-collection` | default | 3/6 | 19%-81% | b 2/2, m 1/2, s 0/2 | 6/6 |
| `syntax-rules` | default | 28/59 | 35%-60% | b 12/20, m 10/20, s 6/19 | 59/59 |
| `duplicate-code` | default | 2/6 | 10%-70% | b 2/2, m 0/2, s 0/2 | 6/6 |
| `go-error-context` | default | 2/6 | 10%-70% | b 0/2, m 0/2, s 2/2 | 6/6 |
| `extract-superclass` | default | 1/6 | 3%-56% | b 1/2, m 0/2, s 0/2 | 6/6 |
| `go-bulk-fetch-linear-scan` | default | 1/6 | 3%-56% | b 1/2, m 0/2, s 0/2 | 6/6 |
| `isp-fat-interface` | opt-in | 1/6 | 3%-56% | b 0/2, m 1/2, s 0/2 | 6/6 |
| `collapse-hierarchy` | default | 0/5 | -0%-43% | b 0/2, m 0/2, s 0/1 | 5/5 |
| `duplicate-code-cross-file` | default | 0/6 | 0%-39% | b 0/2, m 0/2, s 0/2 | 6/6 |
| `encapsulate-variable` | default | 0/6 | 0%-39% | b 0/2, m 0/2, s 0/2 | 6/6 |
| `feature-envy` | opt-in | 0/6 | 0%-39% | b 0/2, m 0/2, s 0/2 | 6/6 |
| `go-package-focus` | opt-in | 0/6 | 0%-39% | b 0/2, m 0/2, s 0/2 | 6/6 |
| `god-class` | opt-in | 0/6 | 0%-39% | b 0/2, m 0/2, s 0/2 | 6/6 |
| `pull-up-method` | default | 0/6 | 0%-39% | b 0/2, m 0/2, s 0/2 | 6/6 |
| `push-down-field` | default | 0/6 | 0%-39% | b 0/2, m 0/2, s 0/2 | 6/6 |
| `push-down-method` | default | 0/6 | 0%-39% | b 0/2, m 0/2, s 0/2 | 6/6 |
| `remove-setting-method` | opt-in | 0/6 | 0%-39% | b 0/2, m 0/2, s 0/2 | 6/6 |
| `split-loop-go` | opt-in | 0/6 | 0%-39% | b 0/2, m 0/2, s 0/2 | 6/6 |

## Why the misses missed

An analyst read the checker source and docs for every missed case and classified it (judgement, not
independently reproduced; the thresholds quoted were each confirmed by running the case):

| class | meaning | misses |
|---|---|---|
| A | the case is not a valid instance of the smell (now `excluded`) | 6 |
| B | the checker deliberately does not flag this shape (cited threshold, documented as false-positive-driven) | 134 |
| C | genuine recall gap or bug | 18 |
| D | shape or applicability problem (opt-in/unsupported, boundary-sized case) | 15 |

Reading it: **most misses are the price of false-positive tuning**, not bugs. Examples: `feature-envy` skips
method-less record targets (an 81% false-positive rate before that rule); `push-down-field` is
unexported-only (12 of 12 early hits were false); `replace-magic-literal` fires only on a literal repeated
3+ times, so recall on the catalog's definition ("any unexplained literal") is about zero by contract;
`duplicate-code` needs 3 occurrences and every authored case had 2.

The 18 class-C items worth acting on (each reproduced by the analyst by changing the case until it fired):

- `encapsulate-variable` never sees package-level variables, the canonical Go case (5 of 6 misses).
- `go-bulk-fetch-linear-scan` requires `for _, v := range` with `v.F == param`; indexed access,
  `strings.EqualFold` and `slices.IndexFunc` forms are missed (5).
- `go-encapsulate-collection` accepts only a bare `return recv.field`; a lock+defer, a re-slice or a nested
  selector is missed (3).
- `go-table-driven-test-candidate`: a negative literal (`-5`) defeats the literal normaliser (a bug), and an
  `if got` vs `if !got` difference blocks a match (2).
- `comment-quality-*`: no rule for comments that narrate every line (3).
- `unreferenced-private-symbol`: a function that is only self-recursive is kept alive by its own call edge (1).

Not counted in the 18, but worth a look: `sentinel-return-*` suppress on the function name (`find*`) and on a
nullable declared type with no call-site check, which also drops genuine swallowed errors (the analyst rated
it a possible C).

Not applicable on Go: `pull-up-constructor-body` never fires on Go by documented design (12 case dirs excluded).

## What this does and does not show

- It answers the question the corpus cannot: a checker at 0/6 here (`feature-envy`, `god-class`,
  `push-down-*`) is silent on what the author, and Fowler's catalog, would call the smell. That may be the
  right trade (their corpus false-positive rates were 80%+), but it means they cannot be relied on to catch
  those shapes.
- A checker near 100% here (`go-ignored-error`, `primitive-obsession`, `parameter-object`, `remove-subclass`,
  `pull-up-field`) is not thereby precise: precision still comes from the corpus.
- **PPV needs both halves.** `seeded-recall.py ppv --recall R --fp-per-unit F --prevalence P...` combines this
  recall with a corpus false-positive rate *per scanned unit* (function or file), which the triage store
  does not record yet (it records per finding). Until a unit count is added to the triage output, any PPV
  number would rest on an assumed denominator; none is given here.
- Authors are one model; many cases within a checker are template-variations. Treat the table as a first
  measurement. The next step that most improves it is injecting smells into real corpus code (not written
  by the author) and replaying transcript edits (`kibitzer check backtest`).
