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

## Reproducing

```
python3 -I scripts/ppv-label.py sample --repos etcd=… helm=… --glob '*.go' \
  --rules long-function,… --per-rule 32 --seed 1 --out DIR --bin kibitzer
# a labeler writes DIR/labels-<name>/<rule>.json
python3 -I scripts/ppv-label.py score --dir DIR --labelers A B
```
