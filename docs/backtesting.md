# Backtesting checkers against real transcripts

`kibitzer check backtest <name>` runs a native checker against real historical file
edits pulled from Claude Code session transcripts (`~/.claude/projects/*/*.jsonl`),
without needing the historical file content to still exist on disk or in git. It
exists to answer two questions before a checker ships or changes:

- **Does it work?** Does it actually fire on the kinds of edits it's meant to catch?
- **Is it noisy?** How often does it fire on edits that shouldn't have tripped it —
  i.e. false positives — across a broad sample of real work?

## Usage

```sh
kibitzer check backtest primitive-obsession
kibitzer check backtest replace-magic-literal   # a syntax-rules rule id: replays every syntax-rules-<lang> checker, keeps that rule's findings
kibitzer check backtest feature-envy            # a model checker (whole-repo architecture model), replayed like any other
kibitzer check backtest all --only-new
kibitzer check backtest duplicate-code --transcripts-dir ~/.claude/projects
```

- `name` is a checker name from `kibitzer check list`, or `all` to run every
  registered per-file checker. A whole-repo model checker (e.g.
  `single-call-site-delegation` or `remove-middle-man`, see `kibitzer check architecture`) can also be
  named explicitly; it is replayed against a model built from each reconstructed
  file alone, so cross-file signals (callers or implementers in other files) are
  not visible. `all` does not include model checkers.
- `--transcripts-dir` defaults to `~/.claude/projects` and accepts either a
  projects root (one subdirectory per project, each full of `.jsonl` files) or
  a single project directory with `.jsonl` files directly inside it — both
  shapes are scanned in the same pass.
- `--only-new` drops findings that also fired against the file's content
  immediately before the edit — i.e. keeps only findings the edit itself
  introduced, mirroring what the live `PostToolUse` hook would actually have
  flagged (it downgrades pre-existing violations via a git-HEAD baseline
  comparison; backtest does the analogous comparison against transcript history
  instead of git, since there's no repo checkout to diff against).

Output is one line per finding: `<transcript>#<seq> <file>:<line>: [<checker>] <message>`,
tagged `(pre-existing)` when it also fired before the edit. Exit code is `1` if any
non-pre-existing finding was reported, `0` otherwise (with `--only-new` this makes it
usable as a pass/fail gate in a review workflow).

## How reconstruction works

A transcript is a JSONL file of `assistant`/`user`/etc. records. The tool never
touches the filesystem paths the transcript mentions — it only reads the JSONL
itself, replaying two things:

1. **`Read` tool results.** A whole-file `Read` (no `offset`/`limit`) returns its
   content as a `cat -n`-formatted string in the matching `tool_result` record,
   joined by `tool_use_id`. Stripping the `{n}\t` prefix off each line reconstructs
   the file's content at that point — this seeds "known content" for a path.
2. **`Write`/`Edit`/`MultiEdit` tool uses.** `Write` replaces the known content for
   a path outright (its `content` field is the new file, full stop) and is always
   treated as an unscoped rewrite — there's no "before" to compare against, so a
   `Write` snapshot's findings are never marked pre-existing. `Edit`/`MultiEdit`
   apply their `old_string`/`new_string` pairs onto the last known content for that
   path; the resulting before/after pair is what gets checked.

Only `Write`/`Edit`/`MultiEdit` produce a checkable snapshot — a bare `Read` updates
the known-content map but is never itself backtested, matching how the live hook
never fires on a `Read`.

## Caching

Results are cached persistently at `$XDG_CACHE_HOME/kibitzer/backtest-cache.json`
(or `~/.cache/kibitzer/backtest-cache.json`), keyed per transcript by its
mtime+size and the sorted set of checker names run against it. A transcript is
only re-reconstructed and re-checked when its content changed or the checker
selection differs from what produced the cached entry — everything else is a
cache hit. This is transparent and automatic; there's no flag to disable it.
Delete the cache file to force a full recompute (e.g. after a checker change
you want reflected without touching the transcripts, since the checker
selection alone doesn't distinguish "checker renamed" from "checker behavior
changed").

## Limitations (read before trusting a result)

- **No seed, no snapshot.** An `Edit` on a path with no prior `Read`/`Write` in the
  same transcript — or whose `old_string` isn't found in the last known content
  (often because an earlier tool this reconstruction doesn't model, like a shell
  command, changed the file) — is skipped and counted as "unreconstructable" in the
  summary line, not silently guessed at.
- **Windowed reads don't seed.** A `Read` with `offset`/`limit` only returns part of
  the file; using it as a seed would silently truncate the reconstructed content, so
  it's ignored.
- **`replace_all` is applied as a single replacement.** `apply_edit` does a
  first-occurrence `old_string` → `new_string` swap regardless of the edit's
  `replace_all` flag. Most edits aren't `replace_all`, so this undercounts
  duplicate replacements far less often than treating every edit as
  unreconstructable would overcount misses.
- **No cross-validation against tool success.** The reconstruction doesn't check
  whether the transcript's own `tool_result` reported an error for that `Edit`/
  `Write` (e.g. a rejected edit, a permission denial) — it assumes every tool_use it
  can apply actually happened. A failed edit that nonetheless matched its
  `old_string` would produce a spurious snapshot.
- **No true repo root.** Checkers are glob-matched against the transcript's raw
  `file_path` (often absolute), not a path relative to some detected repo root. Most
  checker globs (`**/*.go`, etc.) still match correctly since `**/` matches any
  prefix including none, but a checker with a narrower glob relying on repo-relative
  structure may not scope the way it would live.
- **Best-effort, not authoritative.** This is meant to surface trends and give
  concrete examples across a corpus of real edits, not to reproduce history exactly.
  Treat every finding as something to go look at, not as ground truth on its own.

## Workflow: validating a new or changed checker

1. Implement or modify the checker and run it against your test fixtures as usual
   (`cargo test`).
2. Run `kibitzer check backtest <name> --only-new` against your own
   `~/.claude/projects` (or point `--transcripts-dir` at a shared corpus of
   transcripts, if one exists) to see what it would have flagged across real past
   edits.
3. Review the flagged snapshots. For each:
   - **Correctly caught something real** — good, keep going.
   - **False positive** — tune the checker, or if the false positive is a known,
     accepted tradeoff, log it in `docs/<checker-name>-false-positives.md` following
     the existing convention (see `docs/go-primitive-obsession-false-positives.md`,
     `docs/markdown-link-integrity-false-positives.md`).
   - **Missed something real** — a historical edit you know should have fired but
     didn't; use it to write a new regression test for the checker directly (the
     backtest tool has no auto-repro-as-test feature; that's a manual step).
4. Iterate until the noise level is acceptable, then ship.
5. For an existing checker, re-run the backtest periodically or after any change to
   confirm it's still catching real issues without regressing on false-positive rate.

## Rust corpus before/after harness

Transcript backtests only see edits kibitzer has been shown. For a Rust-enabled checker also
run `scripts/rust-backtest.sh <check>` (baseline-worktree build vs head over ripgrep, servo and
deno; see `docs/backtest-repos.md`) and, for any story touching a shared engine or registering
a sibling, `scripts/registry-diff-gate.sh docs/rust-parity-expected-diff/<pr>.txt`. Both give
each build its own cache directory: the model cache is keyed on crate version only, so a
shared `cache.json` would make a changed extractor look unchanged. Record the cache mode,
per-repo counts and timings in the checker's `docs/<name>-false-positives.md` (template in
`docs/backtest-triage/README.md`).

### Timing budget

`scripts/rust-backtest.sh --time` (Story 1.7) times `kibitzer run` with the whole registry on
the baseline and head builds (default 3 runs each, interleaved, sequential, isolated
HOME/XDG per run) on ripgrep, servo and deno, and prints the per-build medians, the total
delta, and a pass/fail line per threshold. `--checks a,b` adds a single-check run per build
for those checks (default: checks the head registers and the baseline does not) and reports
the seconds each adds as a percentage of the baseline total. `--noise` runs one build N times
and prints the spread. Exit status 1 on any breach.

Thresholds are `max(fixed budget, 2 x measured noise)`:

| Threshold | Fixed budget | Noise floor | In force |
|---|---|---|---|
| Total `kibitzer run` delta, head vs baseline (median of 3) | +10% | 15.8% | 31.6% |
| One new check's added time, as % of baseline total | +5% | 15.8% | 31.6% |

The fixed budgets are the plan's proposal; owner decision D2 (confirm or change) is
unanswered, so the proposal is in force and `BT_BUDGET_TOTAL_PCT` / `BT_BUDGET_CHECK_PCT` /
`BT_NOISE_PCT` override it per run.

**Noise floor, measured 2026-11-14**: 3 runs of one build (baseline `54dc1c3`, release, the
whole default registry, `scripts/corpus-config.json`, the harness snapshot: tracked files minus
`target/ third_party/ vendor/ node_modules/ tests/`, files over 1 MB skipped, whole tree
otherwise). Spread is (max - min) / median.

| Repo | Runs (s) | Median | Spread |
|---|---|---|---|
| BurntSushi/ripgrep | 7.1, 6.9, 7.2 | 7.1 | 4.23% |
| servo/servo | 659.6, 741.1, 760.4 | 741.1 | 13.60% |
| denoland/deno | 1456.5, 1405.6, 1234.9 | 1405.6 | 15.77% |

The three repos ran as three concurrent chains on a 24-core shared machine (ripgrep finished in
under a minute, servo and deno overlapped), so the figures include inter-process contention
and are an upper bound on the noise of a quiet sequential `--time` run. The in-force noise
floor is the worst of servo and deno, 15.8%. That makes the thresholds loose (31.6%); a
recalibration on a quiet machine (`--time --noise`, then set `BT_NOISE_PCT`) tightens them
toward the fixed budget. Each story records its timing line (per-build medians, total delta,
per-check additions, pass/fail) in its PR and `docs/<name>-false-positives.md`.

### Timing on the language presets (E0, T0.4d)

`scripts/rust-backtest.sh --time --lang L` runs the presets of `docs/backtest-repos.md`. Every run now also
records CPU seconds (user + system of the `kibitzer run` and its children, from the shell's `time`);
`BT_TIME_METRIC=cpu` judges those instead of wall seconds, and `--noise` prints both spreads. Wall time is
unusable for calibration on this shared machine: while the figures below were taken the load average was 60
to 140 on 24 cores, and one build's three identical runs spread by 29% to 104% of wall time. CPU time of the
same runs spread by 0.4% to 16.5%.

Noise = (max - min) / median of 3 sequential baseline runs, release build `fcc1d13`, whole default registry
except `duplicate-code-cross-file` (switched off by the preset), `scripts/corpus-config.json`, one repo per
preset (the smallest that finishes), the five original presets run concurrently (the `js` row was measured later, alone, with 5 runs, so it is a quieter figure). The Rust precedent above ran the same
way, so these are upper bounds on a quiet machine too, and one machine state each.

| Preset (repo) | CPU runs (s) | CPU spread | Wall spread | Threshold, one check: max(5%, 2 x CPU spread) |
|---|---|---|---|---|
| go (`prometheus/prometheus`) | 241.7, 240.4, 235.0 | 2.79% | 56.14% | 5.58% |
| python (`django/django`) | 102.5, 98.4, 98.8 | 4.15% | 28.88% | 8.30% |
| java (`spring-projects/spring-framework`) | 321.9, 296.8, 282.6 | 13.24% | 104.42% | 26.48% |
| kotlin (`ktorio/ktor`) | 113.4, 113.2, 112.9 | 0.44% | 35.18% | 5.00% |
| js (`eslint/eslint`) | 42.3, 42.4, 41.9, 42.9, 39.3 (5 runs) | 8.51% | 37.50% | 17.02% |
| ts (`angular/angular`) | 738.0, 624.9, 686.3 | 16.48% | 97.80% | 32.96% |

`noise_cpu_pct` in `scripts/corpus-presets.json` holds the CPU figures (`jvm` takes the larger of java and
kotlin) and `--time --lang L` with `BT_TIME_METRIC=cpu` uses them for both thresholds. `noise_pct` (wall)
is deliberately left unset, so a wall-time `--lang` run keeps the Rust 15.8% floor until someone measures
it on a quiet machine. The Java spread is the least trustworthy: its three runs fell from 322 s to 283 s as
the load dropped, so part of it is contention rather than the checkers; re-measure it on a quiet machine
before trusting a threshold tighter than 26%.

**Unit benchmark, `RustProdContext` on a servo-sized file** (`rust_syntax::tests::
rust_prod_context_should_Finish_When_ServoSizedFile`, Task 1.2c's precondition): a generated
300,000-byte file (servo's largest `.rs` is 294,558 bytes) with 90,769 nodes, `is_production`
asked of every node: 380 ms in a release build. `accesses_self` does not exist yet; Task 1.2c
adds its own row to the same benchmark.

### Untrusted-input caps

Non-Rust files get their own, higher depth cap (`MAX_TREE_DEPTH_NON_RUST` = 2,500 in
`src/checker.rs`) in `GrammarCache::parse`: the tree walkers recurse per level, and a generated
20,000-term `&&` chain in a Go file overflowed the stack and aborted `kibitzer run` (reproduced on
v0.1.35). A left-associative `a + b + c` or an `else if` chain nests one level per term (two per
branch in TypeScript), so the Rust figure of 512 would skip ordinary 250-branch files; the
v0.1.35 release build (`kibitzer run` on a one-file git repo holding `if p(x) && ... {` for Go, or
`if (p(x) && ...)` for TS) passed at 5,000 terms and aborted at 10,000, so 2,500 keeps a 2x margin
(release only; the debug-build margin was not measured). Cost, not only stack, grows with depth:
run time is roughly quadratic in chain length (a solo release run took about 34 s at 1,000 terms
and minutes at 2,400, reviewer measurements); `master` has the same cost, since it analysed these
files uncapped, so the cap bounds it rather than adds it. Lowering the cap trades skipped files for
speed. A skipped file prints `note: <file> skipped: depth cap exceeded` and loses every check.
Some paths parse outside `GrammarCache` (`import_graph`, `declarations`, `go_call_resolution`,
`file_facts`'s model-ineligible re-parse) and are not capped; `collect_js_imports` is iterative
because a 60,000-term TS file reached it uncapped. Other walkers on those paths are unaudited.
Measured with the 512 figure (before the cap was raised): kubernetes (17,853 candidate files)
skipped 1 generated file (`api.pb.go`), vscode (13,138) skipped 0, django and cassandra skipped 0 (the last three re-measured by the reviewers); those runs were not repeated
at 2,500, which can only skip fewer files (and, per the cost note above, analyse slower ones).
`hotspots.rs` and `test_support.rs` still use the Rust figure (512, `rust_syntax::MAX_TREE_DEPTH`).

A `.rs` file is third-party input. `GrammarCache::parse` (`src/checker.rs`) enforces these for
Rust before any checker or the model builder sees a tree, and `rust_syntax::record_skip` prints
`note: <file> skipped for Rust checks: <size|depth|time> cap exceeded` (non-Rust files skipped by the depth cap read `skipped:` without "for Rust checks") once per file and cap:

| Cap | Value | Enforced | Calibration |
|---|---|---|---|
| Size | 2 MiB (`MAX_FILE_BYTES`, equal to the live hook's `MAX_NATIVE_CHECK_BYTES`) | before parse, and for raw-text checkers on `.rs` paths | largest `.rs` in the corpus: ripgrep 246,353 B, servo 294,558 B, deno 628,215 B; 0 of 2,812 files over (survey walks the whole checkouts, not just the harness snapshot) |
| Depth | 512 nodes (`MAX_TREE_DEPTH`), iterative check | after parse | deepest real file: ripgrep 45, servo 131, deno 58; 0 files over; recursive extraction passes at depth 480 on a default 2 MiB test-thread stack |
| Time | 10 s per file (`FILE_TIME_CAP`) | parse aborts via tree-sitter's progress callback; a checker run that exceeds it afterwards has its findings dropped (checkers cannot be preempted) | slowest corpus parse 87 ms (deno) |

Reproduce the survey: `KIBITZER_CAP_SURVEY=<repo dir> cargo test --release --bin kibitzer
rust_caps_survey -- --ignored --nocapture`. Adversarial fixtures live in
`test_support::adversarial` (3 MiB file, 10,000-deep nesting, 100,000 repeated `self.`
tokens on one line, `self.a.a...` chain); `assert_robust_on_adversarial_rust` runs them through
a checker and every Rust-capable registered checker is run in
`checkers_should_SkipWithNote_When_FileExceedsSizeOrDepthCap`; later sibling checkers are
covered by the same registry walk
(`new_checker_registration_should_RunRobustnessFixtures_When_RustSiblingAdded`).
Whole adversarial run, release build: all 3 fixtures through every Rust-capable checker in
under 2 s total (unit tests plus model build, 1.56 s).

**Whole-registry gate with the caps** (`scripts/registry-diff-gate.sh
docs/rust-parity-expected-diff/E1-a.txt --base 54dc1c3`, 2026-11-14, head = commit with Task
1.7b): GATE PASS. The only diffs are the two already-listed `syntax-rules-rust` ones (servo
-2, deno -5; ripgrep none), identical to the pre-caps run, so no entry was added to
`E1-a.txt`. No `skipped for Rust checks` note appeared in any run. Wall time, baseline vs
head (base and head ran concurrently, so this is not a `--time` budget measurement): ripgrep
18.6 vs 19.1 s, servo 1118.3 vs 1118.8 s, deno 1966.8 vs 1967.5 s.
