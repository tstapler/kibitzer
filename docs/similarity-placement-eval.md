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

Run (raw JSON in the scratchpad, not committed; `--report` reprints the metrics):

    python3 -I scripts/similarity-eval.py --moves out_all/moves_eval.json --stable out_all/stable_eval.json \
        --out OUT squad=<stapler-squad> terraform=<bare> nomad=<bare> helm=<bare>
    python3 -I scripts/similarity-eval.py --out OUT --report

All 150 moves and 300 stable symbols were analysable (no `F_missing` or `no_span`).

### Sets and scorable fractions

| set | moves | commits | G new at move commit | G exists, other package | scorable pkg | scorable repo |
|---|---|---|---|---|---|---|
| all | 150 | 31 | 28 | 7 | 115 (76.7%) | 122 (81.3%) |
| de-duplicated (no `72b7aff`) | 55 | 30 | 28 | 7 | 20 (36.4%) | 27 (49.1%) |
| isolated (1 move per commit, proxy) | 17 | 17 | 9 | 2 | 6 | 8 |

The 150 set is 95/150 one nomad commit; 95 of the 115 pkg-scorable moves come from it.

### Top-1 / top-3 recall on scorable moves

Flagged-and-correct unless marked "ranking only" (the predictor with no margin).

| set, variant | chance top-1 | ranking only top-1 / top-3 | B1 shared-ids top-1 / top-3 | B2 largest top-1 / top-3 |
|---|---|---|---|---|
| 150, pkg | 3.6% | 31/115 = 27.0% / 57 = 49.6% | 38/115 = 33.0% / 48.7% | 1/115 = 0.9% / 14.8% |
| 55, pkg | 11.6% | 11/20 = 55.0% / 17 = 85.0% | 8/20 = 40.0% / 80.0% | 1/20 = 5.0% / 45.0% |
| 150, repo | 0.1% | 10/122 = 8.2% / 27 = 22.1% | n/a | n/a |
| 55, repo | 0.3% | 5/27 = 18.5% / 10 = 37.0% | n/a | n/a |
| isolated, pkg | 8.0% | 0/6 / 4/6 | 1/6 / 4/6 | 1/6 / 3/6 |
| isolated, repo | 0.2% | 0/8 / 1/8 | n/a | n/a |

Flagged top-1 recall by margin M (scorable moves; stable flag rate from the 300 stable
symbols, one-sided 95 percent Clopper-Pearson upper bound in brackets):

| variant | M | 150 top-1 | 55 top-1 | stable flags /100 [UB] | per 50 edits |
|---|---|---|---|---|---|
| pkg | 0.00 | 30/115 = 26.1% | 11/20 = 55.0% | 28.7 [33.3] | 14.3 |
| pkg | 0.05 | 24.3% | 45.0% | 21.0 [25.2] | 10.5 |
| pkg | 0.10 | 20.0% | 30.0% | 15.3 [19.2] | 7.7 |
| pkg | 0.15 | 7.0% | 10.0% | 11.7 [15.2] | 5.8 |
| pkg | 0.20 | 2.6% | 0.0% | 6.0 [8.8] | 3.0 |
| pkg | 0.30 | 1.7% | 0.0% | 2.3 [4.3] | 1.2 |
| repo | 0.00 | 10/122 = 8.2% | 18.5% | 49.7 [54.6] | 24.8 |
| repo | 0.10 | 5.7% | 7.4% | 24.3 [28.8] | 12.2 |
| repo | 0.20 | 2.5% | 0.0% | 10.3 [13.7] | 5.2 |
| repo | 0.30 | 1.6% | 0.0% | 3.7 [6.0] | 1.8 |

(The script prints every M for both sets and the per-commit macro average, which is below
6 percent for pkg at every M and below 3 percent for repo; the per-commit macro view is the
honest one given the dominant commit.) Top-3 flagged recall at pkg M=0.10 is 31.3 percent
(150) and 45.0 percent (55).

### Operating point (per the pre-registration)

- **pkg**: no M reaches 30 percent flagged top-1 on the 150 set (best 26.1 percent at
  M=0.00). So no operating point exists (kill 1). On the 55 set alone M=0.10 is the largest M
  at or above 30 percent (6/20), and there the stable flag rate is 15.3 percent.
  Fallback point (smallest M with stable flag rate <= 5 percent) = M=0.30: recall 1.7
  percent (150) and 0/20 (55), flag rate 2.3 percent.
- **repo**: no M reaches 30 percent on either set (best 8.2 / 18.5 percent). Fallback M=0.30.

### Size and test/generated contamination

Candidates exclude `_test.go` and generated files by construction. The top candidate sat in
the largest decile of files for only 3/46 stable pkg flags at M=0.10 (12/86 at M=0.00), and
B2 (largest file) scores 0.9 percent, so size bias toward catch-all files is not what drives
the flags. The 150-set pkg recall of the raw-identifier baseline B1 (33.0 percent) beat the IDF
cosine ranking (27.0 percent): the IDF weighting adds nothing over counting shared names there.

### Read of flagged stable symbols (single reviewer, me, reading signature, body head and the
destination file's function list)

Pre-registered fallback (M=0.30) leaves only 7 pkg flags, fewer than 32, so I also read a
random 32 of the 46 pkg flags at M=0.10 (`random.Random(1)`), the point where the 55 set first
reaches 30 percent. The 7 M=0.30 flags were read too (4 fall in the sample, 3 added: #32-#34).
"FP" = not a plausible "belongs elsewhere", borderline counted FP.

- Sample of 32 (#0-#31): **0 plausible, 32 FP (100 percent; the 95 percent upper bound on
  the plausible share is about 9 percent, n=32)**. Reasons, abbreviated: methods that belong
  with their receiver type in its own file (#1-#4, #6-#10, #14, #16, #18-#20, #22, #24-#26, #28,
  #29, #31 -- moving `Help`, `Synopsis`, `Run`, `Path`, `Teardown` to a sibling command file
  would be wrong); one-function-per-command file conventions (#0, #11, #21, #23, #30);
  platform-split files (#17 freebsd->darwin); borderline only (#5 `RequestNamespace` to
  `namespace.go`, #12, #13 `getResource` to `resource.go`, #15 `Resource.merge`, #27, #32).
  #22 `AuthenticatedIdentity.String` points at `identity.go` but the type is defined in
  `structs.go:509`, so it stays.
- The 7 at M=0.30: 6 FP (#11, #26, #29, #31, #32, #33 `readStateV2` to `version3.go`), 1
  plausible (#34 helm `convertOptions` to `getter.go`, which defines `getterOptions` and
  `Option` that it consumes). 6/7 = 86 percent FP.

Dominant failure mode: the cosine picks a sibling of the *same shape* (every command's `Help`
or `Synopsis` is lexically near every other command's), not the file that owns the concept.

### Verdict against the pre-registered kill criteria

1. Top-1 recall below 30 percent at every M on the 150 set (pkg best 26.1 percent, repo best
   8.2 percent): **triggered**. The 55 set reaches 30 percent at pkg M=0.10 but only with
   n=20 scorable moves.
2. Stable false-flag rate above 5 percent at the operating point: **triggered** wherever
   recall is at least 30 percent (pkg M=0.10 on the 55 set: 15.3 percent, UB 19.2); the
   under-5-percent point (M=0.30) has about 0-2 percent recall.
3. More than 4 FP of 32 read flags: **triggered** (32/32 FP at M=0.10; 6/7 at M=0.30).

History-free similarity is declared unusable as a write-time "belongs in file C" advisory.

### Not determined

- Whether a parser-based (tree-sitter) symbol model, type-ownership features (a method
  never leaves its receiver's package-level home) or a learned model changes this; these were
  not tried. A "methods stay with their receiver file" rule would remove most flags above.
- The genuine-correction subset: I could not reproduce which 20+ moves were genuine without
  re-reading diffs; the isolated-move proxy (n=6 scorable) is far too small to say anything,
  and shows 0/6 top-1.
- The read is single reviewer, one pass, signature plus body head, not a blind or multi-rater
  read; "plausible" is subjective. Pre-registered M list was coarse (no tuning beyond it).
- Only Go and only four repos; the one dominant nomad commit makes the 150 set unrepresentative.
- Moves with G new at the move commit (28 of 150) are unscorable by design.
