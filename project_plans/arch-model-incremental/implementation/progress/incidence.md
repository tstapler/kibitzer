# Task 1.5.1a result: incidence of cross-file placement-advice opportunities

Run 2026-12-22 on host `onyx` (Linux), kibitzer release build at `551f04f`, via
`ARCH_INCIDENCE_CACHE=<dir> scripts/arch-incidence-count.sh` (default transcripts dir `~/.claude/projects`,
shape `<project>/*.jsonl`, 1859 files). Output contains aggregate counts only.

## Result

| Measure | Value |
|---|---|
| Edit/Write/MultiEdit events on Go/TS/JS/Rust files | 732 (rust 550, go 83, ts 55, js 44), in 28 sessions, 16 repos |
| Resolved (repo still on disk, file in the model) | 587 (rust 464, go 60, ts 23, js 40) |
| Unresolved | 145 (repo deleted: 70, file not in model: 75) |
| **Applicable edits** | **2** (both JS), in 1 session |
| Ratio | 2/587 = 0.34 percent of resolved; 2/732 = 0.27 percent of all |
| Ratio over non-Rust resolved edits | 2/123 = 1.6 percent |

Near zero. The problem statement is NOT supported by this corpus (it is also not refuted; see caveats).

## Definition (the plan's wording is "a symbol written in that edit is referenced mostly from one other file")

An edit is applicable when the edited file is in the model and some symbol declared in the edit text
(a declaration keyword followed by the symbol name in `new_string`/`content`) has: at least 2 reference
sites outside its own file, at least 2 of them from a single other file, and that file holds a strict
majority of ALL its reference sites (`call_edges` + `type_edges`, same-file sites included in the total).
The model is `kibitzer architecture export --include-private` per repo root.

## Caveats

- The model is built from each repo's CURRENT on-disk state, not its state at edit time (transcripts do not
  carry whole-repo content). Later refactors and deleted repos bias this either way; deleted repos are
  unresolved, never applicable.
- The model has call edges for Go/TS/JS only (verified: Rust edge counts are 0 in the export of this repo), so
  the 464 resolved Rust edits cannot be applicable by construction. Only 123 resolved edits could count.
- 28 sessions and 16 repos is a small, single-user sample, dominated by Rust work in this project.
- This measures how often the structural precondition holds, not whether advice would have been acted on or
  was wanted (that is the Story 5.4.1 replay).
- Declaration matching is a regex over the edit text; it can miss declarations in unusual syntax.
- Rerun cost is dominated by exporting large repos (about 300 MB models for the stapler-squad worktrees);
  `ARCH_INCIDENCE_CACHE` reuses exports across runs.
