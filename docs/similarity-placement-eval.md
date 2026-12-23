# Does history-free vocabulary similarity predict where a function belongs?

Offline experiment. No Kibitzer source change. Script: `scripts/similarity-eval.py`.
Question: can a signal computed only from the current tree (so it also works for a
brand-new symbol at write time) name the file a function belongs in? Earlier attempts
failed their bars: call-graph feature envy (87-100 percent FP), single-caller-file affinity
(81-97 percent FP, recall 0/3, `docs/misplaced-private-symbol-false-positives.md`), git
co-change (0/150 top-1 recall, `docs/cochange-placement-eval.md` on branch
`eval/cochange-placement`, commit `7c39344`).

## Pre-registration (committed before any result was computed)

### Data (reused, not re-mined)

- Labelled moves: the 150 moves in `out_all/moves.json` of the co-change run (stapler-squad,
  terraform, nomad, helm; Go; mined with the rules in the co-change doc). They sit in 31
  commits; nomad `72b7aff` holds 95. The **de-duplicated set** is the other 55 moves in 30
  commits. Both sets are reported; the verdict needs both.
- Stable symbols: the 300 in `out_all/stable_eval.json` (75 per repo, seed 20261222), each at
  its recorded snapshot commit `t0`. "Stable" = same key in the same file at T0 and HEAD.
- Repos: bare clones under the scratchpad (helm, nomad, terraform) and the local
  stapler-squad `main`. Everything is read with `git ls-tree` / `git cat-file` at a fixed
  commit; no working tree is used.

### Predictor (no leakage: the PARENT commit's tree only)

For a move, the tree is the parent of the move commit; for a stable symbol, its `t0` tree.
`F` and `G` are mapped back through rename detection (`git diff -M parent commit`) when the
move commit renamed them; if that fails the move is unscorable.

1. Files: non-test `.go` files, excluding generated ones (`GEN_PATH` of the co-change script
   or a `Code generated` header in the first 20 lines), `vendor/`, `third_party/`, `testdata/`.
   `_test.go` files are never candidates and never counted in IDF.
2. Tokens: comments and string literals are stripped; identifiers (`[A-Za-z_]\w*`) minus Go
   keywords and predeclared names; each split on snake_case, camelCase and acronym
   boundaries, lower-cased, tokens of length >= 2 kept. A file also gets one token per
   import's last path element (import strings are otherwise stripped).
3. Symbol bag `s`: tokens of the whole top-level func span (signature, receiver, parameter and
   result types, body: identifiers, referenced types, package aliases, callee names). The
   function name's tokens count 3 times. Symbol spans are found by the same line scan
   (`^func` to the closing `}` at column 0); doc comments are stripped as comments.
4. Weights: `tf = 1 + ln(count)`, `idf = ln((N+1)/(df+1)) + 1` with `N` and `df` over all
   eligible files of the tree (repo-wide). Vectors are `tf*idf`; similarity is cosine.
5. `F'` = F with s's token counts subtracted (s excluded from its own file's vocabulary).
   Candidate `C` != F. `sim(s,F')` is the incumbent.
6. Candidate sets: **pkg** = other eligible files in F's directory; **repo** = every other
   eligible file. Two variants, both reported.
7. Flag "belongs in C*" (`C*` = argmax over candidates) when
   `sim(s,C*) - sim(s,F') >= M`, `M` in `{0.00, 0.05, 0.10, 0.15, 0.20, 0.30}`.

### Operating point

Per variant, the operating M is the **largest M** whose flagged-and-correct top-1 recall on
the 150 set (over scorable moves, definition below) is at least 30 percent. If no M reaches
30 percent, no operating point exists (kill 1 fires); for the stable-symbol rate and the
32-flag read use the fallback M = the smallest M in the list whose stable flag rate is at
most 5 percent (the most generous point for the method). The point is chosen on the 150
set but its recall must also hold on the 55 set.

### Baselines (no margin, pure ranking over the same candidate set, candidates != F)

- B1 "most shared identifiers": the candidate with the most distinct raw (unsplit)
  identifiers in common with s, no IDF.
- B2 "largest file": the largest candidate by bytes.
- Also the no-margin ranking of the predictor (M = -inf) to separate "ranking quality" from
  "flagging". Expected chance top-1 = mean of `1/|candidates|`, reported.

### Metrics

- Scorable move = F's span found at the parent AND G exists at the parent (and, for **pkg**,
  G is in F's directory). Report the scorable fraction of 150 and of 55, and separately
  the count where G is NEW at the move commit (unpredictable by this method).
- Top-1 and top-3 recall = correct among scorable, and also over ALL moves (abstain = miss).
  Top-1 under flagging requires the flag and `C* = G`. Also report a per-commit macro
  average (each of the 31 commits weighted equally) because one commit dominates.
- Proxy for genuine corrections: the co-change manual read found about 17 percent (4/24).
  I cannot reproduce which 20+ moves were genuine without re-reading diffs, so the proxy is
  the **isolated moves** subset: moves whose commit moved exactly one labelled symbol
  (17 commits). Reported as a proxy, not as genuine corrections.
- False-flag rate on the 300 stable symbols at the operating point: flags per 100 symbols,
  expected false advisories per 50 edits (`50 * rate`), one-sided 95 percent Clopper-Pearson
  upper bound. Also flagged share broken down by destination being the largest candidate
  (size bias) and by variant.
- Read of 32 flagged stable symbols (random, seed 1, or all if fewer flagged). Each gets a
  verdict (plausible "belongs elsewhere" vs not) and a one-line reason, recorded in this
  doc. Borderline counts as FP. Single reviewer, one reader (me), reading the function and
  the destination file's contents, not a blind or multi-rater read. Bar: <= 4 FP of 32
  passes; the 95 percent upper bound on FP share is reported honestly for n = 32.

### Kill criteria (the similarity signal is declared unusable if any holds)

1. Top-1 recall on scorable moves below 30 percent at every M, on the 150 set or on the 55
   set (an operating point must work on both).
2. Stable-symbol false-flag rate above 5 percent at the operating point.
3. More than 30 percent FP among the 32 read flags (more than 4 FP of 32).

A variant survives only if no criterion fires for it.

### Stated limits (written up front)

- Labels are "moved", not "belonged elsewhere"; the co-change read found most moves were
  feature- or split-driven. A flagged stable symbol may truly be misplaced, so the flag rate
  is an upper bound on FP; the 32-read is the check on that.
- The 55-move set contains few scorable moves (G existing at the parent); small n.
- A regex scanner stands in for a parser; spans with unusual formatting are skipped and
  counted.
- Single reviewer; Go only.

## Results

(to be filled after the run)
