# History index

`src/history_index.rs` keeps a persistent index of a repo's non-merge commits (sha, committer
time, subject, files touched) so history signals read one cached structure instead of each
running `git log`. `architecture hotspots` is the first consumer.

- **Location:** `$XDG_CACHE_HOME/kibitzer/history/<hash of repo toplevel>.jsonl` (else
  `~/.cache/kibitzer/history/`), owner-only (0600 file, 0700 directory). No config needed.
  `KIBITZER_HISTORY_INDEX=0` keeps it in memory only, as does an unwritable cache dir
  (with a stderr note) or no absolute cache base (`HOME` and `XDG_CACHE_HOME` unset).
- **Update:** the file records the `HEAD` it covers. New commits are `HEAD_old..HEAD`
  (appended). If `HEAD_old` is no longer an ancestor (rebase, force-push, switching to a
  diverged branch) the index is rebuilt, so alternating between diverged branches costs a
  full rebuild each time. Deepening a shallow clone also rebuilds (the `.git/shallow` hash is
  in the header).
- **Order:** "recent N" is the N newest by committer time. Equal-second commits keep
  insertion order, which for a cold build is `git log`'s. Two caveats at the window edge: under
  clock skew, and for equal-second commits on merged branches, a warm (incrementally extended)
  index can order the tie differently from a cold build or `git log -n N`, by about one commit.
- **Cost model:** the first run reads the whole history even for a small `--limit` (the old
  path read only `-n limit`); later runs read only new commits. On a 150k-commit repo the
  correctness reviewer measured a 6.5 s cold build and 0.5 s warm.
- **Robustness:** paths are stored inline in each commit line, duplicate shas are ignored on
  load and on extend, and a torn tail or unknown format version drops to a rebuild. Racing
  writers can duplicate work but not corrupt the index.
- **Hook/daemon safety:** the cold build runs unbounded `git log`, so the module is on the
  CLI-only allowlist in `git_cmd.rs`, and a test fails if any module other than `hotspots.rs`
  calls `HistoryIndex::open`. A hook or daemon consumer must read the cache without refreshing
  it.
- **Filenames:** `core.quotepath=off`, so non-ASCII names are stored as written; the old
  `git log` path (no such flag) emitted them git-quoted and `hotspots` dropped them, so output
  differs from 0.1.33 for repos with such files (the backtest repos have none). Names git still
  quotes (a quote, backslash or newline in the path) stay in git's quoted form.
- **Not indexed yet:** per-symbol (hunk-level) history, which needs `git log -p -U0`.

## Backtest

`scripts/hotspots-index-backtest.sh BASELINE_BIN HEAD_BIN REPO [LIMIT]` runs
`architecture hotspots --limit LIMIT --top 50` with the released binary (the `git log` path) and
with this change, index cold then warm, and fails unless the output is byte-identical and
non-empty (expected for repos without non-ASCII file names, see above). Result at this change: IDENTICAL for 16 of 16 combinations (kibitzer, stapler-squad,
ripgrep, and nomad as a 2024-and-later shallow clone, each at `--limit` 10, 100, 1000, 50000).
Incremental extension (index at `HEAD~40`, then `HEAD`) on stapler-squad was identical to the
baseline at `--limit` 100 and 50000 (manual: check out the older commit, run, check out the
newer one, run, compare).

Wall time is dominated by complexity scoring, not git, and noisy run to run (single runs of
cold, warm and baseline vary by tens of percent). The index is not a hotspots speedup; it is the
substrate for further history signals.

Two real defects the backtest and review caught during development: `<newest indexed
commit>..HEAD` re-added side-branch commits after a merge (fixed by recording the indexed
`HEAD`); and ordering equal-second commits by sha moved a file from 12 to 11 revisions at
`--limit 100` on nomad (fixed by insertion-order ties). Both have regression tests.
