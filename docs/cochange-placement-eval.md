# Does git co-change coupling predict where a function belongs?

Offline experiment. No Kibitzer source change. Script: `scripts/cochange-eval.py`.
Question: can history-based co-change evidence power a write-time "this symbol probably
belongs in a different file" advisory, where call-graph feature envy
(87-100 percent FP) and single-caller-file affinity (81-97 percent FP, recall 0/3,
`docs/misplaced-private-symbol-false-positives.md`) failed?

## Pre-registration (written and committed before any result was looked at)

### Corpus and windows

- Repos (Go): `tstapler/stapler-squad` (local `main`, history starts 2025-03), `hashicorp/terraform`,
  `hashicorp/nomad`, `helm/helm` (fresh clones with `--shallow-since=2024-01-01`; the
  `~/code/github.com` corpus clones are depth-1 and unusable for history).
  `kubernetes/kubernetes` is added (same window) only if the pooled labelled set is below 32.
- Predictor history window: from 2024-01-01 (or repo start) up to, and excluding, the
  commit being predicted. Moves are mined from 2025-01-01 to each repo's HEAD.
- Snapshot T0 = 2025-12-22 for the stable-symbol sample.

### Ground truth (a "move")

In one non-merge commit, over non-test `.go` files, a top-level `func` is removed from file F and
a func with the same key is added to a different file G. Key = `Recv.Name` (receiver type
name, pointer stripped) or `Name`. Removed and added bodies must have `difflib` ratio at
least 0.6. Excluded, each counted and reported:

1. commit touches more than 30 files (mass refactor);
2. F deleted in that commit, or G did not exist at the parent and at least 3 symbols move
   from F into it (split), or more than 50 percent of F's top-level funcs at the parent move
   to the same G;
3. generated files (`zz_generated`, `.pb.go`, `_gen.go`, `generated`, or a `Code generated`
   header), `vendor/`, `third_party/`, `testdata/`;
4. duplicates: same (key, normalized-body hash) already seen in an earlier commit (merge or
   backport duplicates), and commits whose subject starts with `Revert`.

Moves are labelled "same-dir" (F and G share a directory) or "cross-dir". Primary set = all.

### Predictor (leakage-safe)

Evaluated at the parent of the move commit (for stable symbols: the parent of T0). Only
commits strictly before it are used.

- `C(s)` = commits touching s's span, from
  `git log -L '/^func (RECV )?NAME\(/,/^}/:F'`, excluding commits touching more than 30 files.
  If `|C(s)| < 3` the predictor abstains (no flag; counted as a miss for recall).
- For each file X != F that exists at the parent: `share_X = |{c in C(s): c touched X}| / |C(s)|`.
- `share_F_other` = fraction of `C(s)` in which F changed more lines than the -L patch shows
  (that is, the commit also touched other code in F).
- `score_X = share_X - share_F_other`. Top-ranked destination `G*` = argmax. Flag when
  `score_G* >= tau`, `tau = 0.5` fixed now. A sweep over tau in {0.2, 0.3, ..., 0.9} is
  also reported; the operating point for the kill test is the largest tau whose top-1 recall
  is at least 30 percent (lowest flag rate).
- Known approximation: "touched other code in F" is changed-line-count based, not hunk based.

### Baseline

`G*` = the file with the highest co-change share with F over F's own commits before the
parent (ignoring s), same abstain rule at the file level. Reported: top-1 / top-3 recall.

### Metrics

- Recall top-1 / top-3 over all labelled moves (denominator = all labelled; abstains count
  as misses), plus the ceiling: share of moves where G existed at the parent, and share
  scorable (`|C(s)| >= 3`).
- False-flag rate: 300 stable symbols, equal share per repo (seed `random.Random(20261222)`),
  stable = same key present in the same file at T0 and at HEAD, non-test, non-generated,
  top-level funcs. Report flags per 100 symbols, one-sided 95 percent Clopper-Pearson upper
  bound, flags among scorable symbols only, and expected false advisories per 50 edits
  (`50 * flag rate`; edits to existing symbols only).
- Implied PPV: base rate `b` = labelled moves per symbol-year in the pooled corpus;
  `PPV = r*b / (r*b + f*(1-b))` with recall `r` and flag rate `f` at the operating point.
  This is what a write-time user would see.
- Manual read of at least 20 labelled moves (commit subject, F, G, symbol) classified as
  genuine placement correction / dependency-driven or feature-driven reorganisation /
  rename-or-cleanup / unclear. One reviewer; recorded as a limit.

### Kill criteria (declare co-change unusable if any holds)

- pooled labelled set below 32 moves;
- top-1 recall below 30 percent at any tau (so no operating point exists);
- false-flag rate on stable symbols above 5 percent at the recall-30 operating point.

The 300 stable symbols are not "known good": a flagged stable symbol may be genuinely
misplaced and never moved, so the flag rate is an upper bound on true FP. The kill rule is
still on the raw flag rate, because that is what a user sees as advisories.

### Structural limits stated up front

- History signals do not exist for a brand-new symbol (no commits touching its span). A
  write-time check on a new function cannot use this predictor at all; it applies only to
  edits of existing symbols with at least 3 prior commits. Compare against the incidence
  analysis in `project_plans/arch-model-incremental/implementation/progress/incidence.md`.
- Labels are "moved", not "belonged elsewhere"; many moves are feature or dependency
  driven. Survivorship: stable symbols must survive to HEAD in place.
- Follow-up window for `stapler-squad` is shorter than 12 months (HEAD is mid-2026).

## Results

Run: `python3 -I scripts/cochange-eval.py --out OUT squad=<repo> terraform=<clone> nomad=<clone> helm=<clone>`
(raw JSON kept in the scratchpad, not committed). `kubernetes` was not needed (labelled set >= 32).

### Labelled set (pre-registered rules)

| repo | commits with .go changes since 2025-01-01 | labelled moves | same-dir |
|---|---|---|---|
| stapler-squad | 1110 | 21 | 20 |
| terraform | 1621 | 8 | 5 |
| nomad | 934 | 111 | 107 |
| helm | 983 | 10 | 6 |
| **pooled** | | **150** | 138 |

Exclusions applied (counts of raw candidate moves): mass commits (>30 files) 114+38+39+26 commits
skipped; new-G splits 188 (squad) / 61 (nomad) / 3+3; F deleted 8/5/7; duplicates 2 (helm).

Caveat on the 150: they cluster in 31 distinct commits, and one nomad commit (`72b7aff`, "move
allocation-, deployment-, eval- and plan-related definitions out of structs.go") accounts for 95.
Excluding it leaves 55 moves in 30 commits. The pre-registered "< 32 moves" kill does not
fire at either count at the move level, but the effective sample is about 30 independent events.

### Predictor, pre-registered settings (tau = 0.5, min history 3)

- Moves with at least 3 prior commits touching the symbol's span (scorable): **5 of 150** (141
  `short_history`, 4 `no_span`, mostly files renamed in the move commit). Stable symbols: 19 of 300.
- Recall top-1 at every tau in {0.2..0.9}: **0/150 (0 percent)**; top-3: 0/150. No flagged move
  at any tau, so no recall-30 operating point exists. Ceiling: destination G existed at the
  parent for 122/150 (the rest are new files, which history cannot name).
- False-flag rate on 300 stable symbols (75 per repo, seed 20261222, pool 21,048 symbols):
  tau 0.5 -> 1/300 = 0.3 per 100 (95 percent upper bound 1.6 percent); tau 0.2 -> 4/300 = 1.3
  (UB 3.0 percent). This is low only because 281/300 stable symbols abstain: 94 percent of
  functions have fewer than 3 commits touching them in the window.
- Baseline (F's most co-changing file, ignoring s): top-1 1/150, top-3 2/150 at min history 3.

### Exploratory, not pre-registered: min history 1 (`--min-hist 1`)

- Scorable moves 50/150, scorable stable 112/300.
- Correct top-1 flagged: 0/150 at every tau. 5 moves are flagged at all, all with the wrong
  destination. G appears anywhere in the co-change ranking for 2/50 scorable moves (rank 1 and
  rank 7), and the rank-1 case scored below tau.
- Stable flag rate rises: tau 0.5 -> 12/300 = 4.0 percent (UB 6.4 percent); tau 0.2 -> 15/300 =
  5.0 percent (UB 7.6 percent).
- Baseline top-1 1/150, top-3 8/150 (5.3 percent).
- Implied PPV is 0 (recall 0), not computed further.

### Manual read (24 moves, one per sampled commit, chosen by `random.Random(1)`)

Read from commit subject plus F/G paths, not full diffs (a limit). Classes: feature-driven
(new code arrived and the symbol moved with it) 9; file-split / extraction refactor 7;
platform or build-tag split (`_unix.go`) 3; genuine placement correction, a symbol moved
alone to its natural home (dependency or concept ownership) 4; package relocation 1. So about
17 percent (4/24) look like "this was in the wrong file" events; most moves are side effects
of feature work or restructuring, which co-change coupling to the old file would not predict
(the symbol was changing with F because F was its feature).

### Verdict against the pre-registered kill criteria

- Labelled set < 32: not triggered (150 moves; ~31 independent commits).
- Top-1 recall < 30 percent at any tau: **triggered** (0 percent, with 5 scorable moves).
- False-flag > 5 percent at recall-30 point: undefined (no such point exists); at the
  exploratory thin-history setting the raw flag rate reaches 4-5 percent with 0 correct hits.

**Co-change placement is declared unusable for a write-time advisory.** Two independent reasons:
(1) coverage: most symbols, moved or stable, lack enough history; (2) where history exists,
it does not name the destination.

### Not determined

- Whether line-level co-change on a decade of history (the windows here are 2024-2026)
  would do better; whether kubernetes-scale repos differ (not run).
- Whether a different predictor family (identifier/import similarity to G, which needs no
  history and so also works for new symbols) would work; this experiment says nothing about it.
- The 17 percent genuine-correction share rests on one reviewer reading subjects, not diffs.
- Flagged stable symbols were not triaged for true misplacement (the flag rate is an upper
  bound on FP), but with 0 correct hits among moves the point is moot.
