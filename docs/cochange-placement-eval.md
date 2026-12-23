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

(filled in after the run)
