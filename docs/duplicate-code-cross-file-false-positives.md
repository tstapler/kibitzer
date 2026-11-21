# `duplicate-code-cross-file` check — known false positives

Tracks confirmed false-positive firings of the `duplicate-code-cross-file` kibitzer
check (`src/checkers/duplicate_cross_file_checker.rs`), wired up via the
`PostToolUse` hook. Check new occurrences against this list before
re-investigating a firing from scratch.

## Mechanism (confirmed by reading the source)

Shares its window-hashing logic with `duplicate-code`
(`docs/duplicate-code-false-positives.md`) through `qualifying_window`/
`qualifying_windows` in `src/checkers/duplicate_code.rs`: a 6-line window
(`MIN_BLOCK_LINES`) over whitespace-trimmed lines, filtered only for blank
lines and a 60-character minimum (`MIN_BLOCK_CHARS`), fires once a window's
exact text repeats across at least 3 files (`MIN_OCCURRENCES`,
`spans_multiple_files`). No exclusion for a window that falls entirely inside
a file's leading `import`/`use` block was the gap (issue #102), now closed — see
the Fixed entry below.

## Scale (backtest on the corpus)

On `servo/servo` the check reported 16,220 findings; 15,208 were under `tests/wpt/tests`
(vendored web-platform-tests, where one `async_test` boilerplate block repeats across
hundreds of files) and the output was 102 MB, because each finding listed every other
location (up to 551). Two defaults now bound this: the default scope excludes
`!**/tests/wpt/**` (path relative to the repo root, so it applies when running from the
root), and a finding names at most 3 other locations, then `+N more` (the "N other file(s)"
count still reports the total, which counts locations, not distinct files). A repo with
its own vendored tests adds a `!` entry to this check's `scope` (`docs/suppressing-checks.md`).
A batch run keeps the index in memory and writes it once; findings match the per-file path
(byte-identical on ripgrep and `deno/ext`; full servo and deno exceeded 6,000 s before).

## Fixed

### 2026-09-23 — tstapler/stelekit (feat/graph-creation-name-description) — shared import block flagged as duplicated logic

- **Repo**: `tstapler/stelekit` (branch `feat/graph-creation-name-description`), files:
  - `kmp/src/jvmTest/kotlin/dev/stapler/stelekit/ui/StelekitViewModelSyncStateTest.kt:7`
  - `kmp/src/jvmTest/kotlin/dev/stapler/stelekit/ui/StelekitViewModelSyncStateIntegrationTest.kt:7`
  - `kmp/src/businessTest/kotlin/dev/stapler/stelekit/git/GitSyncServiceRateLimitRetryTest.kt:6`
- **What changed**: added a new jvmTest file (`GitSetupScreenScreenshotTest.kt`) and
  extracted a shared `buildTestGitSyncService()` fixture out of the two
  `StelekitViewModelSyncState*Test.kt` files, touching their import lists in the
  process.
- **Why it's a false positive**: the flagged 6-line block is six `import`
  statements (`arrow.core.Either`/`left`/`right`,
  `dev.stapler.stelekit.db.GraphLoader`/`GraphWriter`,
  `dev.stapler.stelekit.error.DomainError`) that the three files share only
  because they use the same libraries — there is no function to "extract,"
  and each file's own compiler dictates the exact import list it needs.
- **Mechanism**: `qualifying_window`/`qualifying_windows`
  (`src/checkers/duplicate_code.rs`) had no import/use-block exclusion — a scope
  problem, not a matching-logic problem (every match was a genuine verbatim repeat).
- **Fixed by**: `leading_import_end` computes the end of each file's leading
  contiguous import/use/package preamble (blank lines and comments allowed; first
  other line ends it), and `in_preamble` skips any window lying entirely inside it.
  Applied in `find_duplicate_blocks` and in the cross-file indexes
  (`index_cross_file_windows`, `file_windows`), so `kibitzer check duplicates` and the
  `PostToolUse` checker are both covered. Covers `.kt`, `.java`, `.go` (including
  grouped `import (...)` with quoted paths), `.rs`, `.py`, `.js`, `.ts`, `.tsx`,
  `.jsx`; unrecognised extensions are not suppressed. A window starting after the
  preamble, or a genuine duplicated block after it, still flags.
