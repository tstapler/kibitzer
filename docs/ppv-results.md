# Precision (PPV) of the Go syntax-rules checks

Measured 2026-12-24 with `scripts/ppv-label.py` on the 0.1.33 release binary. This is the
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
  The ship bar is a Wilson upper bound of at most 40% (ADR-006, `promotion_evidence_rule`).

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

TP/FP/ND are the consensus verdicts (labelers agree, else `needs_discussion`). Raw numbers:
`scripts/ppv-label.py score`.

## What it says

- **No rule clears the bar on the strict reading**, and the strict reading is the one the existing
  gate uses. The strict number mostly measures how often two reasonable reviewers disagree about
  whether a mechanical match is worth flagging, not how often the check is wrong.
- **On the lenient reading** extract-variable, long-parameter-list, consolidate-conditional,
  deep-nesting and flag-argument fall under 40%; replace-magic-literal and long-function sit just
  over it; decompose-conditional and unreachable-code are well over. Which reading the promotion
  rule intends is the owner's call; this page does not pick one.
- **`unreachable-code` is wrong on every sample (0 of 32).** Both labelers marked all 32 false;
  labeler B's grouping (not re-verified by me): 25 are the generated Prometheus lexer's `goto yystate0` after `return` (the generator emits
  it on purpose); the rest are goto-target labels (reachable), a single `return` with nothing after
  it, and a Go template file. That points at generated-file and `goto`/label handling, not at
  threshold tuning.
- **`replace-magic-literal`** has the lowest agreement (κ 0.49) and 5 true positives of 32.
  Consistent with its existing triage record (312 of 433 false positives, `docs/backtest-triage/`).

## Limits

- Go only; Python and TypeScript are not measured.
- Two labelers who are the same model family. Independent of the author, but not of each other's
  blind spots. Several labelers said they judged from the excerpt without opening the file, which
  matters most for `deep-nesting` and `long-function` (excerpts are cut off).
- n = 32 per rule (the bar is n ≥ 30); the intervals are wide. Seed 1 only.
- The labeler prompt defined `needs_discussion` as "matches but reasonable reviewers disagree". A
  stricter prompt would move findings out of it in either direction.
- The sample is unweighted over findings, not over repos; a rule dominated by one repo's style is
  not penalised for it beyond the round-robin.
- No check was promoted or demoted from this.

## Reproducing

```
python3 -I scripts/ppv-label.py sample --repos etcd=… helm=… --glob '*.go' \
  --rules long-function,… --per-rule 32 --seed 1 --out DIR --bin kibitzer
# a labeler writes DIR/labels-<name>/<rule>.json
python3 -I scripts/ppv-label.py score --dir DIR --labelers A B
```
