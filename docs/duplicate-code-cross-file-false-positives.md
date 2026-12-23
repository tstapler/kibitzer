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
location (up to 551). Two defaults now bound this: the default scope excludes the vendored layouts
(`!**/tests/wpt/tests/**`, `!**/tests/wpt/mozilla/tests/**`, `!**/tests/wpt/webgl/**`,
`!**/tests/wpt/webgpu/**`, `!**/tests/wpt/suite/**`; paths relative to the repo root, so they apply when
running from the root), and a finding names at most 3 other locations, then `+N more` (the "N other
file(s)" count still reports the total, which counts locations, not distinct files). A project's own
`tests/wpt` directory is *not* excluded: on servo every `.js/.py/.rs/.ts` file under `tests/wpt` sits
in one of those vendored subtrees (0 outside them), and a repo with other vendored tests adds a `!`
entry to this check's `scope` (`docs/suppressing-checks.md`).
A batch run keeps the index in memory and writes it once; findings match the per-file path
(byte-identical on ripgrep and `deno/ext`; full servo and deno exceeded 6,000 s before).

## Corpus triage: `apache/cassandra` and `microsoft/vscode` (2026-12-20)

Run with only this check (`{"checks":[{"name":"duplicate-code-cross-file","checker":"duplicate-code-cross-file","severity":"advisory"}]}`),
a fresh `KIBITZER_DUPLICATE_INDEX_DIR`, the release binary built from `238b217`, run from the repo
root. Verdicts are stored in `docs/backtest-triage/apache-cassandra/duplicate-code-cross-file.jsonl`
(commit `c103032`) and `docs/backtest-triage/microsoft-vscode/duplicate-code-cross-file.jsonl`
(commit `7a332eb`); each record carries a permalink to the first location.

| Repo | Wall time | Findings shown | Hidden by the per-file 20-line cap | Where |
|---|---|---|---|---|
| `apache/cassandra` | 282 s | 575 | 10 | `test/unit` 262, `src/java` 195, `test/distributed` 64, other 54 |
| `microsoft/vscode` | 1003 s | 955 | 1986 | `src/vs` 665, `extensions/copilot` 172, other 118 |

Counting note: the earlier figures (578 and 1006) counted the `... N more line(s) truncated` trailer
lines that also contain the check name (3 and 51 of them). `check_result::describe` shows at most 20
lines per file and check (`src/check_result.rs:149`), so a repo-wide `kibitzer run` count is a lower
bound: vscode has about 2,940 findings, not 955.

Labels: **true positive** (genuine, extractable duplication), **low-value** (a real repeat that is
not worth extracting: test boilerplate, declarative config, data tables, vendored mirrors, generated
code; stored as `needs_discussion`), **false positive** (the window is not a unit that could be
extracted). Samples are stratified by the directory of the reported (first) file, not
proportionally, so read each row as its own sample.

| Repo / stratum | Sampled (of population) | True positive | Low-value | False positive |
|---|---|---|---|---|
| cassandra `test/unit` | 21 (262) | 1 | 14 | 6 |
| cassandra `src/java` | 14 (195) | 3 | 4 | 7 |
| cassandra `test/distributed` | 4 (64) | 0 | 3 | 1 |
| cassandra other (`tools/stress`, `test/harry`, `test/simulator`, `test/microbench`) | 5 (54) | 3 | 1 | 1 |
| **cassandra total** | **44 (575)** | **7 (16%)** | **22 (50%)** | **15 (34%)** |
| vscode `src/vs`, non-test | 20 | 3 | 12 | 5 |
| vscode `src/vs`, test | 8 | 0 | 8 | 0 |
| vscode `extensions/copilot` | 7 (172) | 0 | 3 | 4 |
| vscode other | 5 | 1 | 4 | 0 |
| **vscode total** | **40 (955)** | **4 (10%)** | **27 (68%)** | **9 (22%)** |

The vscode `src/vs` population (665) was split by hand into the two rows above only for sampling.

### What the false positives share

One mechanism covers nearly all 24: the 6-line window is a fragment that is not a unit of logic, so
there is nothing to extract.

- Parameter or argument list (cassandra 4, vscode 8): the window is a run of parameters or call
  arguments, usually an overridden signature or a dependency-injection constructor. Examples:
  `test/unit/org/apache/cassandra/index/StubIndex.java:114` vs `src/java/org/apache/cassandra/index/SingletonIndexGroup.java:74`;
  `src/vs/platform/userDataSync/common/tasksSync.ts:35` vs `keybindingsSync.ts:72`.
- Tail of a block (cassandra 9, vscode 1): the window starts on a closing brace and holds a `catch`
  that rethrows, for example `test/unit/org/apache/cassandra/repair/asymmetric/ReduceHelperTest.java:72`
  vs `src/java/org/apache/cassandra/hints/HintsService.java:85` (and 22 more files).
- Javadoc text (cassandra 2): `src/java/org/apache/cassandra/db/SinglePartitionReadQuery.java:86` vs
  `SinglePartitionReadCommand.java:184`.

These appear in `src` as often as in tests (cassandra `src/java` 7 of 14, tests 8 of 28), so they are not a
directory problem. No code change was made here; a mechanism fix (skip windows that start inside a
parameter list or on a closing delimiter) needs its own backtest.

True positives worth acting on, for calibration: `src/java/org/apache/cassandra/db/marshal/TypeParser.java:215`
vs `cql3/functions/types/DataTypeClassNameParser.java:304` (copied parser loop);
`serializers/SetSerializer.java:75` vs `ListSerializer.java:74`; vscode
`src/vs/editor/contrib/inlineCompletions/browser/hintsWidget/hoverParticipant.ts:31` vs
`colorPicker/browser/hoverColorPicker/hoverColorPickerParticipant.ts:40`;
`extensions/json-language-features/server/src/utils/runner.ts:9` vs `css-language-features/server/src/utils/runner.ts:9`.

### Decision: no new default scope exclusion

- Tests: by path pattern about 365 of 575 cassandra findings (63%) and 366 of 955 vscode findings
  (38%) are in test files. In the samples, test files were 2 true positive, 18 low-value and 8 false
  positive of 28 in cassandra, and 0, 9 and 0 of 9 in vscode. Low precision, but the noise is mostly
  low-value repeats, not wrong findings, and the false-positive mechanisms above hit `src` too. Excluding
  tests would drop 2 true positives from 28 and treat a symptom, so the data does not clearly support
  it. Unlike `tests/wpt` (94% of the servo output, vendored third-party code), these are the project's own
  tests. A repo that does not want test duplication reported adds a `!` entry to this check's `scope`.
- Generated code: 53 of 955 vscode findings (5.5%, by path pattern `generated/` and `keyboardLayouts`)
  and none in cassandra. The 3 sampled were all low-value. Too few to justify a default; not changed.
- Vendored mirrors are a separate case: `extensions/copilot/src/util/vs` mirrors `src/vs`, and three
  sampled findings (vscode `src/vs/base/common/diff/diffChange.ts:35`, `.../observableInternal/utils/utils.ts:69`,
  copilot test fixtures) pair a file with its mirror. Left to repo `scope` entries.
- Limits: 44 and 40 findings per repo, hand-labelled by one reader; the rates are indicative, not tight.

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
