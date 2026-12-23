# History index

`src/history_index.rs` keeps a persistent index of a repo's non-merge commits (sha, committer
time, subject, files touched) so history signals read one cached structure instead of each
running `git log`. `architecture hotspots` is the first consumer.

- **Location:** `$XDG_CACHE_HOME/kibitzer/history/<hash of repo toplevel>.jsonl` (else
  `~/.cache/kibitzer/history/`). No config needed. `KIBITZER_HISTORY_INDEX=0` keeps it in
  memory only; an unwritable cache dir degrades the same way (with a stderr note).
- **Update:** the file records the `HEAD` it covers. New commits are `HEAD_old..HEAD`
  (appended). If `HEAD_old` is no longer an ancestor (rebase, force-push, branch switch to a
  diverged branch) the index is rebuilt. Deepening a shallow clone also rebuilds (the
  `.git/shallow` hash is part of the header).
- **Order:** "recent N" is the N newest by (committer time, sha), identical for cold and
  incremental builds. This can differ from `git log -n N` only at a boundary of equal
  timestamps or clock skew.
- **Robustness:** a torn tail or unknown format version drops to a rebuild; duplicate shas
  are ignored on load.
- **Not indexed yet:** per-symbol (hunk-level) history. That needs `git log -p -U0`, about
  14x the cost of `--name-only` on nomad (3.6 s vs 0.26 s, 1,447 commits since 2024), and
  attributing hunks to functions via hunk-header context resolved 62-68% of hunks on
  helm, terraform and nomad (prototype, not validated against `git log -L`).

## Backtest (`architecture hotspots`, before/after)

Baseline is the released 0.1.33 binary (the `git log` path); head is this change. Same
repo, `--limit`, `--top 50`; output compared byte for byte, with the index cold (built),
warm (loaded), and, for one repo, extended incrementally after a 40-commit advance.

| Repo | Commits | limit 1000 | limit 50000 | Result |
|---|---|---|---|---|
| kibitzer | 421 | identical | identical | 50 lines |
| stapler-squad | 3,731 | identical | identical | 50 lines |
| nomad (since 2024-01, shallow) | 2,836 non-merge | identical | identical | 50 lines |
| stapler-squad, incremental (HEAD~40 then HEAD) | 3,731 | n/a | incremental == cold == baseline | 50 lines |

Wall time is dominated by complexity scoring, not git: nomad 2.76 s baseline vs 2.60 s cold
vs 2.50 s warm at limit 1000. The index does not make hotspots meaningfully faster; it
exists as the shared substrate for further history signals.

The nomad backtest caught a real bug in the first design (`<newest indexed commit>..HEAD`
re-added side-branch commits after a merge, moving one file from 10 to 11 revisions on warm
runs); fixed by recording the indexed `HEAD`, with a regression test.
