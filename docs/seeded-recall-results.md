# Seeded-recall results

> Go recall for `long-function`, `deep-nesting`, `long-parameter-list`, `flag-argument`, `extract-variable`, `decompose-conditional`, `consolidate-conditional` and `replace-magic-literal` was measured with those rules on. They are opt-in for Go as of 2026-12-26 and do not fire under the default config.

First run of the suite in `testdata/seeded-recall/` (protocol and case format: its README) against
kibitzer 0.1.33 (`scripts/seeded-recall.py run`). Corpus runs measure false positives; this measures
recall on authored smells. Everything below is a measurement of agreement with one author's idea of each
smell, written blind to the checkers, not a population rate.

**Totals.** With the 25 exclusions in `RETIRED.md` left out: 189 of 350 seeded smells fired (54%) and 349
of 349 clean twins stayed quiet. **Without any exclusion: 189 of 362 (52%) and 361 of 362 twins quiet.**
"Quiet" means no finding for the case's own rule: a twin can still trip a different rule. A review
re-ran the 139 non-excluded `syntax-rules*` twins with no rule filter and 9 emitted another finding
(for example `flag-argument` on `syntax-rules__deep-nesting__01-clean`).
Show both: the exclusions were decided after seeing results, only misses and the one noisy twin were reviewed
(the hits were not audited for validity), and every exclusion moved a number in the checkers' favour.
By severity (with exclusions): blatant 72/112 (64%), moderate 68/131 (52%), subtle 49/107 (46%).
Pooling checkers is only a headline; read the per-checker table.

## Recall per checker

Most checkers have 5-6 positives (the `syntax-rules` rows pool 20 or 59), so most intervals are wide (6/6 is
61%-100%; 0/6 is 0%-39%).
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
| `collapse-hierarchy` | default | 0/5 | 0%-43% | b 0/2, m 0/2, s 0/1 | 5/5 |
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

An analyst per checker family read the checker source and docs for every missed case and classified it. The
classes are the analysts' judgement; the thresholds quoted were confirmed by running the case, and for a subset
the analyst also rewrote the case until it fired (`long-function` #05, `consolidate-conditional` #05,
`extract-variable` #02, `go-bulk-fetch-linear-scan` 02/04, `go-encapsulate-collection` 04,
`go-table-driven-test-candidate` 04/06). The rest are read from source, not reproduced.

| class | meaning | misses |
|---|---|---|
| A | the case is not a valid instance of the smell (now `excluded`) | 6 |
| B | the checker deliberately does not flag this shape (a cited threshold or rule) | 140 |
| C | genuine recall gap or bug | 18 |
| D | harness or applicability problem (documented never-fires-on-Go, boundary-sized cases) | 9 |

The 173 misses are before exclusions; 12 of them are in excluded cases, leaving 161 in the table above.
The native-checker analyst labelled `duplicate-code-cross-file` and `split-loop-go` as both B and D; they are
counted once, as B.

B is not all "false-positive tuning". Many cite a threshold or rule that the checker's docs tie to corpus
false positives: `push-down-field` is unexported-only (an early build was 12 of 12 false, 4 of 20 on the
documented build), and `feature-envy` skips method-less record types, a rule whose documented false-positive
rate was still 81% on the corpus build and at least 93.75% held out
(`project_plans/feature-envy-detection/decisions/validation.md`). The analyst reports show about 29 misses
that do not: `go-file-size`'s 500-line cap is a style-guide number; `unreachable-code` has no control-flow
analysis (a scope limit); `pull-up-method` drops one-line bodies (corpus rate 0 of 21); `extract-superclass`
borrows its 4-method floor from another check; `remove-middle-man`'s 0.8 ratio came from a backlog item;
and `god-class` and `go-package-focus` implement a different smell (a God Class metric, type-graph focus)
than the function-grab-bag and Large Class cases the authors wrote. The split of the 140 into
FP-driven and not is not tabulated in the reports, so no total is given for it. Corpus false-positive rates
are not uniformly high: `god-class` is 1 of 4 on its documented build.

Two readings the table hides:

- `replace-magic-literal` fires only on a literal repeated 3+ times, so recall on the catalog's definition
  ("any unexplained literal") is about zero by contract; the suite cannot say whether that is right.
- `go-error-context` caught only its two "subtle" cases and missed the blatant and moderate ones: it needs two
  or more `%w` wraps in the file (or no more bare returns than wraps), so the severity labels run opposite to
  detectability.
- `duplicate-code` needs 3 occurrences. Cases 01 and 02 have three copies and fire; three of the four misses have two, and the fourth renames
  identifiers, which neither the exact-text nor the literal-only fuzzy check matches.
  `duplicate-code-cross-file` (0/6) is not a clean measurement: the harness gives it one target file per call,
  and the analyst found it quiet with two files and firing with a third copy. Treat that row, including its
  "twins quiet" cell, as unmeasured.

The 18 class-C items worth acting on (the analyst rewrote the case until it fired for the starred ones):

- `encapsulate-variable` never sees package-level variables, the canonical Go case (5 of 6 misses).
- `go-bulk-fetch-linear-scan`* requires `for _, v := range` with `v.F == param`; indexed access,
  `strings.EqualFold` and `slices.IndexFunc` forms are missed (5).
- `go-encapsulate-collection`* accepts only a bare `return recv.field`; a lock+defer, a re-slice or a nested
  selector is missed (3).
- `go-table-driven-test-candidate`*: a negative literal (`-5`) defeats the literal normaliser, a bug (1).
- `comment-quality-*`: no rule for comments that narrate every line (3).
- `unreferenced-private-symbol`: a function that is only self-recursive is kept alive by its own call edge (1).

Not counted in the 18, but worth a look: `sentinel-return-*` suppress on the function name (`find*`) and on a
nullable declared type with no call-site check, which also drops genuine swallowed errors (the analyst rated
it a possible C).

Not applicable on Go: `pull-up-constructor-body` never fires on Go by documented design (12 case dirs excluded).

## What this does and does not show

- It answers the question the corpus cannot: a checker at 0/6 here (`feature-envy`, `god-class`,
  `push-down-*`) is silent on what the author would call the smell. That can be the right trade, where the
  corpus false-positive rate was high (`feature-envy` 81%+), but it is not uniformly so (`god-class` 1 of 4),
  and either way those checkers cannot be relied on to catch those shapes.
- A checker near 100% here (`go-ignored-error`, `primitive-obsession`, `parameter-object`, `remove-subclass`,
  `pull-up-field`) is not thereby precise: precision still comes from the corpus.
- **PPV needs both halves.** `seeded-recall.py ppv --recall R --fp-per-unit F --prevalence P...` combines this
  recall with a corpus false-positive rate *per scanned unit* (function or file), which the triage store
  does not record yet (it records per finding). Until a unit count is added to the triage output, any PPV
  number would rest on an assumed denominator; none is given here.
- Authors are one model; many cases within a checker are template-variations. Treat the table as a first
  measurement. The next step that most improves it is injecting smells into real corpus code (not written
  by the author) and replaying transcript edits (`kibitzer check backtest`).

## Known limits of the harness

- A checker exits 0 with no output on a file it cannot parse, so a broken case would look like a miss (or a
  clean twin). `seeded-recall.py validate --syntax` parses the Go and Python targets (all 724 cases pass);
  the TypeScript, Java, Kotlin and Rust cases were checked by their authors with the local toolchain only.
- `run` drops a case whose checker errored from the table and exits 2; the exit code, not the table, carries that.
