# Precision (PPV) of the Go syntax-rules checks

Measured 2026-12-24 with `scripts/ppv-label.py` on a local release build of 0.1.3x (the exact
binary was not recorded; a rerun should note `kibitzer --version` and the commit). This is the
precision side of the promotion rule: injection recall (`docs/smell-injection.md`) says a check
fires on a planted smell; this says whether what it fires on in real code is a real smell.

## Method

- **Corpus.** Go only. Four repos for the common rules (etcd, helm, terraform, nomad), eight for the
  rare ones (those plus kubernetes, cockroach, containerd, prometheus). Default config, `*.go`.
- **Sample.** Up to 32 findings per rule, seed 1, spread round-robin over repos so one repo cannot
  dominate. `unreachable-code`, `decompose-conditional` and `extract-variable` found fewer than 32
  in the four repos, so they were re-sampled from the eight.
- **Labelers.** Two fresh `general-purpose` agents per rule, run independently. Each got the rule's
  catalog row, the finding and a code excerpt, and was told not to run kibitzer or read `docs/`,
  `src/`, the triage store or the other labeler's file. Verdicts: `true_positive`, `false_positive`,
  `needs_discussion`. The author did not label.
- **Scoring.** Two readings, because `needs_discussion` is large:
  - *Strict* (the `backtest-triage.py gate` default): `needs_discussion` and any labeler
    disagreement count as false positives. Wilson 95% upper bound on that rate.
  - *Lenient*: only a finding both labelers called `false_positive` counts.
  The ship bar is a Wilson upper bound of at most 40% (ADR-006 and the owner's promotion rule).
  Lenient is a floor: it treats every `needs_discussion` as not false, so it is not a neutral
  alternative to strict. Both are produced by `scripts/ppv-label.py score`.

## Protocol v2 (`ppv-label.py` as of this change)

The numbers below were measured under the v1 protocol above. v2 changes how the next run is labeled;
the v1 `score` path is unchanged and still reads v1 label files.

- **Two questions, not one verdict.** `match`: is it what the rule defines at the stated threshold
  (yes / no / cannot_judge)? `actionable`, asked only of matches: would a maintainer want it fixed?
  Reported separately as match precision and useful precision, each with strict and lenient Wilson
  bounds and a PASS / FAIL / INCONCLUSIVE status. In v1, 73 of 187 `needs_discussion` reasons said
  "mechanical / low value / marginal / debatable", 58 cited test code and 52 "idiomatic/readable":
  a match plus a taste judgment, which v2 forces the labeler to decide. `cannot_judge` needs a named
  missing fact.
- **Whole-function context.** Packets carry the full enclosing function (capped at 400 lines, with a
  `truncated` flag) instead of a fixed 75-line excerpt.
- **Sizing.** `ppv-label.py size --p RATE` gives the n at which an observed failure rate is decisive
  against the 40% bar; `score` prints it for INCONCLUSIVE rows (about 34 at a 25% rate, 88 at 30%).
- **Calibration.** `sample --gold FILE` seeds synthetic items with known answers
  (`testdata/ppv-gold/`), `--gold-from-triage K` seeds findings already judged in `docs/backtest-triage/`.
  They are shuffled in, excluded from precision, and scored per labeler.

Pilot (deep-nesting, Go, seed 2, 32 findings plus 4 gold, two fresh labelers): see the end of this page.

## Results

| rule | n | TP | FP | ND | strict FP upper | both-FP | lenient FP upper | κ |
|---|---|---|---|---|---|---|---|---|
| extract-variable | 32 | 16 | 6 | 10 | 66% | 6 | 35% | 0.85 |
| long-parameter-list | 32 | 13 | 5 | 14 | 74% | 5 | 32% | 0.80 |
| consolidate-conditional | 32 | 12 | 5 | 15 | 77% | 5 | 32% | 0.61 |
| deep-nesting | 32 | 11 | 4 | 17 | 80% | 4 | 28% | 0.62 |
| decompose-conditional | 32 | 9 | 13 | 10 | 84% | 13 | 58% | 0.91 |
| long-function | 32 | 8 | 9 | 15 | 87% | 9 | 45% | 0.67 |
| flag-argument | 32 | 8 | 4 | 20 | 87% | 4 | 28% | 0.55 |
| replace-magic-literal | 32 | 5 | 8 | 19 | 93% | 8 | 42% | 0.49 |
| unreachable-code | 32 | 0 | 32 | 0 | 100% | 32 | 100% | n/a |

TP/FP/ND are the consensus verdicts (labelers agree, else `needs_discussion`). κ is n/a for
`unreachable-code` because both labelers gave the same verdict on all 32 (chance agreement is 1);
it is full agreement, not a missing measurement.

## What it says

- **No rule clears the bar on the strict reading**, the one `backtest-triage.py gate` uses.
  Of the 120 findings that are false under strict only because of `needs_discussion` or
  disagreement (not a unanimous false_positive), 68 are both labelers saying `needs_discussion`
  ("matches the definition, reasonable reviewers would disagree"), 51 are one `needs_discussion`
  against a definite verdict, and 1 is a true-positive-vs-false-positive clash (a reviewer's count, then
  recomputed independently by a second reviewer). So the strict number is mostly a judged "marginal"; the 51 one-sided cases are labeler disagreement.
- **On the lenient floor** extract-variable, long-parameter-list, consolidate-conditional,
  deep-nesting and flag-argument fall under 40%; replace-magic-literal and long-function sit just
  over it; decompose-conditional and unreachable-code are well over. Which reading the promotion
  rule intends is the owner's call; this page does not pick one.
- **`unreachable-code` is judged wrong on every sample (0 of 32), but the sample is narrow.**
  27 of 32 come from Prometheus and 26 from one file, `openmetrics2lex.l.go`; the 32 findings sit in
  only 7 files. In that lexer the `goto yystate0` after `return` is technically dead; the
  labelers called it a false positive because the file is generated (`// Code generated by golex.
  DO NOT EDIT.`, line 1, a marker `docs/syntax-rules.md` says kibitzer recognizes), so this
  rule apparently does not consult it. Of the other six, three are goto-target labels flagged
  although reachable (one is in `promlex.l.go`, also a generated lexer, so 27 of 32 are generated),
  one is a Go template file, and two are a lone `return` with nothing after it, where a labeler
  suspected the parser misreads `new(expr)` (not confirmed by me). Treat this as evidence
  of generated-file and label handling gaps, not a measured precision for typical code.
- **`replace-magic-literal`** has the lowest agreement (κ 0.49) and 5 true positives of 32.
  Directionally like its existing triage record (312 of 433 false positives in
  `docs/backtest-triage/`, mixed languages and recorded before later false-positive fixes, so only weak support).

## Limits

- Blinding is partial: a numbered `src/rN` link hides the repo name, but `readlink` and the sibling `key/` directory reveal which items are gold, and all gold items share one link. Use a fresh `--out` per sample (re-sampling into an existing directory leaves stale packets and links).
- The labelers' files are not committed. The results table recomputes from itself, but the counts derived from the labels (the ND reason tallies, the 68 / 51 / 1 breakdown, the `unreachable-code` file concentration, the pilot κ and split numbers) are the author's reported figures, not repo-backed ones.
- Go only; Python and TypeScript are not measured. (v2 tooling is language-agnostic; the function
  finder is indentation-based and untested outside Go.)
- Two labelers who are the same model family. Independent of the author, but not of each other's
  blind spots. Several labelers said in their chat reports (not stored in the label files) that they judged from
  the excerpt without opening the file, which
  matters most for `deep-nesting` and `long-function` (excerpts are cut off).
- n = 32 per rule (the bar is n ≥ 30); the intervals are wide. Seed 1 only.
- Repo spread is uneven when a repo has few findings: consolidate-conditional is etcd 2, helm 2,
  nomad 14, terraform 14; decompose-conditional 7/3/3/7/5/6/1 over seven repos. Round-robin is by
  repo only, not by file or function.
- Packet excerpts (5 lines before, 70 after) did not mark the flagged line, and labelers could read
  the full file but often did not; the script now marks it with `>`.
- The labeler prompt defined `needs_discussion` as "matches but reasonable reviewers disagree". A
  stricter prompt would move findings out of it in either direction.
- No check was promoted or demoted from this.

## Protocol v2 pilot: deep-nesting

**This validates the protocol, not the rule.** Nothing below is a precision result for `deep-nesting`: one
rule, one language, n=32, same-model labelers, and the bound is inconclusive. Do not quote "69%" as the rule's
false-positive rate.

Two runs on the same four repos (nomad, helm, terraform, etcd), 32 findings + 4 synthetic gold items,
two fresh labelers each time. Run 1 used seed 2 and a catalog row that did not say how nesting is counted;
run 2 used seed 3 after the row stated that the function body counts as level 1 (checked: 3 nested `if`s
don't fire, 4 do). v1 numbers are from the table above (seed 1).

| | v1 (seed 1) | v2 run 1 (seed 2) | v2 run 2 (seed 3) |
|---|---|---|---|
| consensus needs_discussion / cannot_judge | 17 of 32 | 0 of 32 | 0 of 32 |
| items where labelers split | 15 of 32 | 3 of 32 (match axis) | 0 of 32 on match; 2 disputed on actionable |
| κ | 0.62 (3 classes) | 0.63 (4 classes) | 0.90 (4 classes); 1.00 on the match axis alone |
| gold items correct, A / B | n/a | 4 of 4 / 4 of 4 | 4 of 4 / 4 of 4 |
| match yes / disputed / no | n/a | 3 / 3 / 26 | 15 / 0 / 17 |
| useful yes / disputed / no | n/a | 2 / 0 / 30 | 7 / 2 / 23 |
| strict upper bound on the share of findings that do not match the rule definition (the tool's `FP(def)` column) | n/a | n/a | 69%, INCONCLUSIVE (n~48 needed) |

Run 2 drew a different sample (seed 3) than run 1 (seed 2), so the rise in `match yes` from 3 to 15 of 32
is consistent with the stated convention removing definition ambiguity but is not a same-sample comparison;
rerun seed 2 to isolate it. What remains in run 2:
17 `no match`, almost all findings whose fifth level exists only if a closure (`t.Run`, `go func`,
an `Execute…` callback) is counted. The checker counts closures as a nesting level; both labelers read
"nested control-flow constructs" as excluding them. That is a real definition/behavior gap in `deep-nesting`,
not labeler noise, and the closure question is the next thing to settle. Only 7 of 32 findings were
judged worth acting on. The two gold negatives that the checker message calls "5 and 6 levels" were
correctly rejected (they are flat `else if` chains).

Caveats: the κ values are not like-for-like (v1 is 3-class on seed 1; run 2's 17 `no match` items are one easy
pattern, and the rubric asks labelers to commit rather than say "reasonable people disagree", which raises
agreement). Both labelers are the same model, and the catalog row was edited after run 1 on the same repos.
The `useful` axis counts every `no match` finding as not useful, so it is not independent of `match`. The
gold set was weak (two obvious 7-deep, two obvious flat; chance on the match axis alone is about 1 in 16), so
two boundary items were added (exactly at the threshold, and just under it), each checked against the
checker; run 2 predates them.

**Which axis gates promotion.** The promotion rule is stated as a false-positive rate on what a user sees,
so it should gate on the `actionable` (useful) axis, with a Wilson 95% upper bound of at most 40% from a
fresh, independent labeler's sample. `match` is a necessary diagnostic (it separates a checker bug from a
taste call) but is not sufficient. Whether closures count as nesting is an owner decision between changing
the checker and changing the catalog wording; the labelers' reading is not authoritative.

## Re-measure after #286/#287 (Go, seed 7, labelers C and D)

**This is a measurement. It promotes and demotes nothing.** Master at c5b1b08 (includes #286, #287, #288),
`kibitzer 0.1.34` release build, `syntax-rules` on `*.go`, default config. Eight repos: etcd, nomad, helm,
terraform, kubernetes, prometheus, vault, consul. Seed 7, up to 40 findings per rule spread over repos,
two new `general-purpose` labelers (C, D) per rule batch, no prior labels seen. `deep-nesting` also carried the
6 gold items. Labelers were told the function body is level 1 and to write "closure-only" in the reason when
a finding reaches the threshold only by counting a closure; `match` was otherwise judged per the catalog text.
Scored with `ppv-label.py score`; bounds are Wilson 95% on the failure rate, bar 40%.

| rule | n | match y/disp/n | useful y/disp/n | actionable strict upper | lenient upper | status | k |
|---|---|---|---|---|---|---|---|
| consolidate-conditional | 40 | 39/1/0 | 8/7/25 | 90% | 76% | FAIL | 0.59 |
| decompose-conditional | 40 | 40/0/0 | 9/9/22 | 88% | 69% | INCONCLUSIVE (tool: n~13) | 0.50 |
| deep-nesting | 40 | 21/2/17 | 8/6/26 | 90% | 78% | FAIL (gold 6/6, 6/6) | 0.73 |
| extract-variable | 35 (all) | 35/0/0 | 12/5/18 | 79% | 67% | INCONCLUSIVE (tool: n~25) | 0.71 |
| flag-argument | 40 | 40/0/0 | 0/3/37 | 100% | 97% | FAIL | -0.03 |
| long-function | 40 | 40/0/0 | 5/7/28 | 95% | 82% | FAIL | 0.49 |
| long-parameter-list | 40 | 38/2/0 | 7/3/30 | 91% | 86% | FAIL | 0.67 |
| replace-magic-literal | 40 | 38/0/2 | 6/6/28 | 93% | 82% | FAIL | 0.65 |
| unreachable-code | 1 (all) | 1/0/0 | 1/0/0 | 79% | 79% | insufficient findings | n/a |

Versus v1 (strict upper bounds 66-100%, none passing; **not the same measure**: v1 `true_positive` asked whether a finding is a real smell, v2 `actionable` asks whether a maintainer would accept the fix, which is why `flag-argument` went from 8 of 32 true positives to 0 of 40 useful, on a different seed and repo set before #286/#287): the `match` axis passes the bar for every rule except
`deep-nesting` (63% strict; 17 of 40 are `no match`, nearly all closure-only). The gating `actionable` axis
does not pass anywhere: strict 79-100%, lenient 67-97%. The gap is mostly not checker error (match is 95%+ for
seven rules); labelers judge most real matches not worth acting on (test code, idiomatic Go, generated
or table-driven code). `unreachable-code` fires once across the eight repos, so it cannot be measured; the
#286 false positives are gone, but this run says nothing about its precision.

Limits: both labelers are the same model; one language; n=35-40, wide intervals; the `useful` axis counts every
`no match` as not useful, so it is not independent of `match`; `flag-argument` k is uninformative (nearly all "no").
The batch-2 labelers took about 1.5 minutes each and said they relied on packet messages for most counts, so a
separate audit re-judged 6 findings per rule blind to the labels and recounted 23 of the packet messages
(literal counts, operator counts, consecutive same-value `if`s): all 23 were accurate. The audit's own
`actionable` calls agreed with C and D 3-6 of 6 per rule with no systematic bias. Two caveats from it: both
labelers marked a generated Consul `structs.deepcopy.go` `deep-nesting` finding as matching (generated files
should be `no match`), so `deep-nesting` match is slightly overstated; and `extract-variable` match rests on the
tool's depth metric, which the audit could not reproduce exactly (several hits are flat guard chains a person
would call two levels deep). The headline does not flip under plausible corrections: counting every disputed
`extract-variable` item as useful gives about 49% useful, still far from the roughly 60% needed for a failure
bound near 40%. Labelers C and D split on blank `_` parameters in
long-parameter-list. The sampler is per-repo round-robin, not a uniform draw, and "disputed" counts as failure
in strict.

Decisive n: no rule is near the bar on `actionable` (lenient 67% at best), so more findings would mostly confirm
FAIL. Only `extract-variable` and `decompose-conditional` are INCONCLUSIVE by the tool; `extract-variable` is
exhausted (35 findings in eight repos).

## Re-measure after #293 (Go, seed 11, labelers E and F)

`kibitzer` 0.1.34 release build of `master` at f2d9cea (includes #286, #287, #291 closure handling, #293 Go precision fixes),
`syntax-rules` on `*.go`, default config. The same eight repos as the seed-7 re-measure. Seed 11, up to 40 findings per
rule, two new `general-purpose` labelers (E, F) who were told not to read the earlier labels or the fixes; each labeler
labeled all eight rules, split across two agent runs per labeler. Both are the same model family as the author of the
checks, and blinding was by instruction only (not enforced), so "independent" here means fresh labelers with no
shared context, not a different labeler population. The `deep-nesting` packet also carried the six gold items from
`testdata/ppv-gold/go-deep-nesting.json`; both labelers got 6 of 6. Data (packets, key, both labelers' labels, repo
paths made relative) is under `testdata/ppv/remeasure-s11/`;
`python3 -I scripts/ppv-label.py score --dir testdata/ppv/remeasure-s11 --labelers E F` reproduces the table.
`unreachable-code` fires about once across the corpus and was not sampled.

| rule | n | useful yes/disputed/no | strict UB | lenient UB | verdict (actionable axis) | match-axis strict UB |
|---|---|---|---|---|---|---|
| consolidate-conditional | 40 | 4/3/33 | 96% | 91% | FAIL | 9% |
| flag-argument | 40 | 2/2/36 | 99% | 96% | FAIL | 13% |
| replace-magic-literal | 40 | 8/4/28 | 90% | 82% | FAIL | 20% |
| long-function | 40 | 4/14/22 | 96% | 69% | INCONCLUSIVE | 9% |
| long-parameter-list | 40 | 10/9/21 | 86% | 67% | INCONCLUSIVE | 9% |
| decompose-conditional | 40 | 10/10/20 | 86% | 65% | INCONCLUSIVE | 9% |
| deep-nesting | 40 | 11/10/19 | 84% | 63% | INCONCLUSIVE | 9% |
| extract-variable | 23 (all) | 6/7/10 | 87% | 63% | INCONCLUSIVE | 14% |

Bounds are Wilson 95% on the failure rate; the bar is 40% on the `actionable` axis (the promotion axis). The
inconclusive rows are inconclusive only in the tool's sense that a larger n could in principle bring a bound under
40%; none is near it (best lenient bound 63%), so more findings would mostly confirm FAIL.

What it says:

- No Go rule passes the bar on the actionable axis. The match axis ("is this what the rule defines") passes for every
  rule (strict bound at most 20%). `deep-nesting` had 17 of 40 "no match" in the earlier seed-7 re-measure, mostly
  closure-only nesting; it has 0 of 40 now.
- Against the seed-7 re-measure the actionable counts moved little: `deep-nesting` 8 to 11 useful, `long-function`
  shifted from 28 to 22 "no", `long-parameter-list` 7 to 10, `consolidate-conditional` fell from 8 to 4. The samples
  and labelers differ (and the sample is a per-repo round-robin, not a uniform draw), so these differences are not
  evidence that any single fix did or did not help.
- Agreement (Cohen's kappa, classification): consolidate-conditional 0.68, decompose-conditional 0.48, deep-nesting 0.50,
  extract-variable 0.37, flag-argument 0.54, long-function 0.21, long-parameter-list 0.54, replace-magic-literal 0.72.
  `long-function` agreement is weak: most of its "useful" calls are "disputed".
- The match axis is close to vacuous: apart from the gold items, only 3 of about 300 findings were marked
  no-match (E: 1 `flag-argument`, 2 `replace-magic-literal`; F: 2 `replace-magic-literal`), so "passes" there says little.
  The gold items sit together under one source root and may be recognizable as synthetic.
- E and F disagree systematically on the actionable axis: E marks more findings actionable (`long-function` 17 vs 5,
  `decompose-conditional` 18 vs 12, `deep-nesting` 23 vs 15). E's reasons are templated (`deep-nesting`: 5 distinct
  reasons over 46 items), consistent with its script-based counting.
- `extract-variable` has 23 findings now against 35 in the seed-7 re-measure; that drop is after the #293 exemptions.
- Labeler caveats: E counted `deep-nesting` levels with its own small Go-AST script (it did not run kibitzer) and,
  for `decompose-conditional` and `extract-variable`, counted operators by eye on a sample. Neither labeler's
  output was audited by a third party here, unlike the seed-7 round. `extract-variable` is exhausted (23 findings).
- The labelers' working notes (`labels-F/*.txt`) are not committed.

Consequence (the owner's promotion rule, see above): a
default-on check that still exceeds 40% after being fixed and re-measured is demoted. The three FAIL rows
(`consolidate-conditional`, `flag-argument`, `replace-magic-literal`) are demoted to opt-in for Go in a separate PR.
The five inconclusive rows were demoted too (see the update below).

## Reproducing

```
python3 -I scripts/ppv-label.py sample --repos etcd=… helm=… --glob '*.go' \
  --rules long-function,… --per-rule 32 --seed 1 --out DIR --bin kibitzer
# a labeler writes DIR/labels-<name>/<rule>.json
python3 -I scripts/ppv-label.py score --dir DIR --labelers A B
```

Data for this section (packets, key, both labelers' labels, repo paths made relative) is committed under `testdata/ppv/remeasure-s7/`; `python3 -I scripts/ppv-label.py score --dir testdata/ppv/remeasure-s7 --labelers C D` reproduces the table.

Update 2026-12-26: the five INCONCLUSIVE rows (`long-function`, `long-parameter-list`, `decompose-conditional`,
`deep-nesting`, `extract-variable`) are also demoted to opt-in for Go, on the owner's direction. Their lenient Wilson
upper bounds are 63-69% and strict 84-96%; none is under the 40% bar, so the promotion evidence rule leaves none
default-on. Other languages are unchanged; see "Go opt-in rules" in `syntax-rules.md`.

Backtest of the demotion (`kibitzer check native syntax-rules <file>` per file, baseline = `master` fcc1d13 release build vs
head, over etcd, `kubernetes/pkg/kubelet`, syncthing, caddy and gin; 2,849 `.go` files, 1,105 of them in etcd): the five
rules had 1,689 default findings (long-function 1,197, deep-nesting 371, long-parameter-list 101, decompose-conditional 15,
extract-variable 5); head reports 0 findings on those files, and no finding that the baseline lacked. Non-Go
(`syntax-rules-rust`, `-typescript`, `-python` on ripgrep, vscode `src/vs/base`, django `db`: 665, 1,445 and 514 findings) is
byte-identical.
