# Real-world backtest repos

A fixed set of large, well-regarded open-source repos (plus `stapler-squad`, Tyler's
own Go monorepo) used to sanity-check a native checker against real code before/after
it ships — a complement to `docs/backtesting.md`'s transcript-based backtest, which
only covers edits kibitzer has actually seen in a Claude Code session. This list exists
so picking the corpus doesn't have to be redone (or re-argued) each time.

Cloned via `scripts/clone-backtest-repos.sh`, one shallow (`--depth 1`) clone per repo,
into `~/code/github.com/<owner>/<repo>` per the repo-placement convention in
`~/.claude/CLAUDE.md` — outside this repo, not committed here.

| Repo                     | Language(s)      | Why chosen |
|--------------------------|------------------|------------|
| `kubernetes/kubernetes`  | Go               | Largest widely-referenced real-world Go codebase; broad style variance across many contributors. |
| `apache/cassandra`       | Java             | Large, mature, well-regarded Java codebase (build tooling aside). |
| `android/nowinandroid`   | Kotlin           | Google's official, actively-maintained modern-Kotlin/Jetpack-Compose sample app — idiomatic sealed-class/interface hierarchies and the no-primary-constructor Android View idiom the type-hierarchy-graph feature's Kotlin extraction depends on getting right. |
| `tstapler/stapler-squad` | Go               | Tyler's own in-progress monorepo — already checked out locally (see below), not re-cloned by the script. |
| `servo/servo`            | Rust             | Large browser-engine Rust codebase, heavy real-world generics/trait use. |
| `BurntSushi/ripgrep`     | Rust             | Small, famously clean, idiomatic Rust codebase — a useful low-noise counterpoint to `servo`'s size. |
| `denoland/deno`          | Rust + TypeScript | Covers both a large Rust codebase and its own TS standard library/runtime code in one repo. |
| `microsoft/vscode`       | TypeScript       | Canonical large-scale, well-regarded TypeScript application codebase — the JS/TS pick requested 2026-09-07. |
| `prometheus/prometheus`  | Go (+ TS/React UI) | Second Go repo: a different domain (monitoring server, TSDB, PromQL parser) and a leaner, single-module style than `kubernetes`; Apache-2.0. Added 2026-12-24. |
| `django/django`          | Python           | Large, mature Python library with real modules, class hierarchies and a decade of review; BSD-3-Clause. Added 2026-12-24 (the corpus had no Python application). |
| `home-assistant/core`    | Python           | Application-scale Python (21k `.py`, async, thousands of small integration packages); Apache-2.0. Added 2026-12-24. |
| `spring-projects/spring-framework` | Java (+ Kotlin) | Second Java repo: framework code with deep interface/abstract-class hierarchies and heavy use of checked exceptions, unlike `cassandra`'s server style; Apache-2.0. Added 2026-12-24. |
| `ktorio/ktor`            | Kotlin           | Second Kotlin repo and the first non-Android one: server/client library, coroutines, DSLs, `expect`/`actual` multiplatform source sets; Apache-2.0. Added 2026-12-24. |
| `angular/angular`        | TypeScript       | Second TS repo: framework/compiler code (decorators, generics, class hierarchies) rather than `vscode`'s application style; MIT. Added 2026-12-24. |
| `kubernetes/website`     | Markdown (prose) | The k8s docs site source — large, heavily-edited real-world prose corpus (`content/en/docs/`); added 2026-09-21 for backtesting `repetitive-sentence-structure`/`missing-paragraph-break` (issue #92). |
| `gitlabhq/gitlabhq`      | Markdown (prose) | Enormous, actively-maintained `doc/` tree — the single largest pure-prose corpus in this list. |
| `docker/docs`            | Markdown (prose) | Docker's docs site source, all markdown. |
| `mdn/content`            | Markdown (prose) | MDN Web Docs, 14,000+ pages — very consistent editorial style, a low-noise prose counterpoint the way `ripgrep` is for Rust. |
| `microsoft/vscode-docs`  | Markdown (prose) | VS Code's public docs. |
| `rust-lang/book`         | Markdown (prose) | The Rust Book — well-edited, idiomatic technical prose; another low-noise counterpoint. |
| `rust-lang/rustc-dev-guide` | Markdown (prose) | Smaller, clean technical prose corpus. |
| `tstapler/dotfiles`      | Markdown (Claude skills) | 500+ skill/agent/command files under `.claude/`; the only corpus entry with a large skill tree, and the baseline `lint-claude-kb` findings the `claude-skill-*` checks must reproduce (`docs/claude-skill-checks-backtest.md`). Already local at `~/dotfiles`, not cloned by the script. |

`stapler-squad` is not cloned by the script — it's already present locally (e.g.
`~/Programming/stapler-squad`, or a `~/.stapler-squad/workspaces/*/worktrees/*` worktree
checkout); point the checker at whichever local checkout is current instead.

### Pinned commits for the 2026-12-24 additions

Shallow clones (`--depth 1`); `.git` and tree sizes from `du`, file counts from
`git ls-files '*.<ext>' | wc -l` in each clone. Re-clones track upstream tip, so these SHAs
are what the numbers in this repo were measured against, not what a fresh clone gets.

| Repo | Commit | Commit date | Tree / `.git` | Tracked files | Language files |
|---|---|---|---|---|---|
| `django/django` | `bb4be85f88aa6535bcebf2cf2f7ea5661d8b45b5` | 2026-12-22 | 61 MB / 13 MB | 7,109 | 2,943 `.py` |
| `home-assistant/core` | `fbfbe487f2be7b3f57ee56e292c9a76cefd2f2d3` | 2026-12-24 | 319 MB / 48 MB | 31,980 | 21,318 `.py` |
| `spring-projects/spring-framework` | `e10abffd4398bfd17280ced2a992d348c8f0de8a` | 2026-12-24 | 83 MB / 17 MB | 11,477 | 9,305 `.java`, 396 `.kt` |
| `ktorio/ktor` | `9114b4f6d02a7ada26502525c3a144e9742e5e83` | 2026-12-24 | 82 MB / 23 MB | 3,333 | 2,495 `.kt`, 170 `.kts` |
| `angular/angular` | `70ea353a47673476d46724308220a7db1747e77d` | 2026-12-23 | 149 MB / 59 MB | 11,817 | 6,294 `.ts`, 30 `.tsx`, 181 `.mts` |
| `prometheus/prometheus` | `c052a79dc7fd0f2df2219ffe336f510b0d149b72` | 2026-10-16 | 34 MB / 7 MB | 1,707 | 746 `.go`, 100 `.ts`, 148 `.tsx` |

Licences are the `LICENSE` file in each clone (BSD-3-Clause, Apache-2.0, MIT; no copyleft).
The six add about 0.8 GB on a `/home` that was 96% full, so clone them only where there is
room (`df -h`); `scripts/clone-backtest-repos.sh <owner/repo>...` clones just the named repos.
Licence SPDX ids were read from the GitHub API and the `LICENSE` files. Home Assistant is
the timing-heavy one (21k `.py` files, one process per file); pass `--repos django/django`
for a quick Python run. No new Rust repo was added: ripgrep, servo and deno already cover it.

## Language-agnostic harness: `scripts/corpus-backtest.sh`

`scripts/rust-backtest.sh` is baseline-vs-head and Rust-only. `scripts/corpus-backtest.sh`
is the single-build counterpart for any language: one checker, one language, every corpus
repo of that language.

```sh
scripts/corpus-backtest.sh --list [--lang kotlin]          # languages, repos, triage slugs
scripts/corpus-backtest.sh <check> --lang <lang> [--repos a/b,c/d] [--arch] [--jobs N] \
    [--bin PATH] [--out DIR] [--max-file-bytes N] [--timeout SECS] [--sample N --seed N] [--force]
```

Languages: `go rust python java kotlin typescript tsx javascript`. `typescript` is `.ts` only and
`tsx` is `.tsx` only, because `syntax-rules-typescript` registers only `**/*.ts` and
`syntax-rules-tsx` only `**/*.tsx` and each parses with its own grammar (Kotlin registers two
globs and JavaScript four, which the harness scans as registered); `.mts`/`.cts` files (181
`.mts` in angular) are not scanned. Default mode runs
`kibitzer check native <check> <file>` over each tracked file of the language (`--arch` runs
`kibitzer check architecture <check> <repo>` instead). Each repo gets a wiped `HOME`,
`XDG_*` and `KIBITZER_DUPLICATE_INDEX_DIR` under `env -i`, so no user config, plugin or cache
leaks in and a concurrent run cannot share the duplicate index; the repo's own
`.kibitzer/inspect.json` is never read by `check native` (proved in the self-test by a
planted `command` check, with `kibitzer run` as the negative control). It prints, per repo,
files scanned, findings, elapsed seconds and the findings path, and exits 1 if a repo was
missing, the check is not registered, or it could not run. Findings are written to
`<out>/<check>/<owner-repo-slug>.txt` (default `~/.cache/kibitzer-corpus-backtest`), sorted,
as `path:line: [rule] message` with repo-relative paths in native mode: the same line format and
repo slug (`--repo-slug`) that `scripts/backtest-triage.py` uses. That script re-runs the
checker itself and has no findings-file input, so a harness run is for reading and diffing; to
record verdicts use `backtest-triage.py run`/`mark`. In `--arch` mode the harness keeps every
non-empty line, since architecture findings (for example `[package-size-rust] module ...`)
carry no `:line:`; `backtest-triage.py run --mode architecture` silently drops such findings
("0 findings this run"), so lineless architecture findings cannot be triaged with it.
`scripts/corpus-backtest-selftest.sh` tests the script's logic on a fixture repo
(`KIBITZER_BIN=... scripts/corpus-backtest-selftest.sh`).

Environment and exit codes: `KIBITZER_BIN` (binary, default `kibitzer` on `PATH`; `--bin`),
`CODE_ROOT` (default `~/code/github.com`), `KIBITZER_CORPUS_OUT` (default
`~/.cache/kibitzer-corpus-backtest`; `--out`), `CORPUS_NO_CLONE=1` (never clone, skip missing
repos with a warning), `CORPUS_FILE_TIMEOUT` (per-file seconds, default 60; `--timeout`). With
`HOME` unset, `CODE_ROOT` and `KIBITZER_CORPUS_OUT` must be given. `timeout` (or `gtimeout`) must
be on `PATH`. Exit 0: every repo ran within the failure limits; 1: a repo was missing or failed
(see below); 2: a usage error (bad option, unknown check or language, missing binary).

A file whose check exceeds `--timeout` (default 60 s) is killed and counted in the `timeouts`
column. Excluded: `target third_party vendor node_modules .kibitzer .claude`, symlinks and
files over `--max-file-bytes` (default 1 MB).

The check must apply to `--lang`: bare `syntax-rules` is the Go catalog (`kibitzer check list`
shows `language: Go, globs: **/*.go`); the other languages use `syntax-rules-python`,
`-java`, `-kotlin`, `-typescript`, `-javascript`, `-rust`. The harness refuses a check whose
registered globs share no extension with the language unless `--force`; on partial overlap
(for example `test-no-assertion-kotlin` registers only `**/*.kt`) it warns and scans only the
overlapping extensions. A crash (exit 2 or more) or an exit 1 with no findings is counted in
the `errors` column; the repo fails the run when at least 3 files and 5% of the files errored
or timed out (1-2 bad files get a note), on any error or timeout under `--arch`, or when the
runner itself fails. Numeric options are validated and exit 2 on a bad value (integers of at
most 15 digits, leading zeros read as decimal, `--timeout` greater than 0). A repeated
`--repos` entry runs once, a repo with no files of the language warns, and a relative `--out`
or `--bin` (including a bare name found only in the current directory) is resolved to an
absolute path. `--repos` entries are normalised (`./x/y/`, any case) before the duplicate check.
A SIGTERM-ignoring process is SIGKILLed 5 s after
the timeout. Native mode never reads a repo's `.kibitzer/inspect.json`; `--arch` does read it
for the architecture config (it does not run its `command` checks).

First runs (2026-12-24, 24 jobs on a busy machine, so times are indicative only), build of
`2b5751d` plus this change, no checker changes:

| Check | Repo | Files | Findings | Timeouts | Errors | Elapsed |
|---|---|---|---|---|---|---|
| `syntax-rules-python` | `django/django` | 2,943 | 2,487 | 0 | 0 | 51.9 s |
| `syntax-rules-python` | `home-assistant/core` | 21,316 | 27,256 | 0 | 0 | 129.6 s |
| `syntax-rules-java` | `spring-projects/spring-framework` | 9,265 | 2,828 | 0 | 0 | 50.8 s |
| `syntax-rules-kotlin` | `ktorio/ktor` | 2,665 | 2,523 | 0 | 0 | 32.9 s |
| `syntax-rules-typescript` | `angular/angular` (`.ts`) | 6,287 | 10,791 | 0 | 0 | 45.6 s |
| `syntax-rules-tsx` | `angular/angular` (`.tsx`) | 30 | 6 | 0 | 0 | 0.5 s |
| `package-size-rust` (`--arch`) | `BurntSushi/ripgrep` | 1 | 6 | 0 | 0 | 2.2 s |
| `instability` (`--arch`) | `BurntSushi/ripgrep` | 1 | 8 | 0 | 0 | 2.9 s |
| `go-ignored-error` | `prometheus/prometheus` | 746 | 415 | 0 | 0 | 4.4 s |
| `java-swallowed-interrupt` | `spring-projects/spring-framework` | 9,265 | 19 | 0 | 0 | 56.2 s |
| `test-no-assertion-python` | `django/django` | 2,943 | 281 | 0 | 0 | 14.2 s |

An earlier draft of this table ran bare `syntax-rules` (the Go catalog) on Python, Java, Kotlin
and TypeScript files, and counted `.tsx` files with the TypeScript catalog; those numbers were
meaningless and are replaced above. The last three rows were re-measured after the `errors`
column was added.

The Go `syntax-rules` checker on the Java file
`spring-expression/src/test/java/org/springframework/expression/spel/SpelCompilationCoverageTests.java`
(8,574 lines) ran past 690 s, and still had not finished at the 20 s limit when re-measured,
while `syntax-rules-java` takes 1.1 s wall on it (71 output lines). This is the Go checker
fed Java source, which is outside its domain, so it is a low-priority hardening item (a
reviewer measured superlinear growth on error-recovered trees), not a Java checker problem.

Use a private build and cache when other agents share the machine:
`CARGO_TARGET_DIR=<private> cargo build --release`, then `--bin <private>/release/kibitzer`.
The harness is a measurement tool, not a before/after diff: for a change to existing
behavior still run it with the baseline binary and the head binary and diff the two
`.txt` files (`diff` or `comm -3`), or use `scripts/rust-backtest.sh` for Rust.

## Running a checker against the corpus

```sh
# One language's syntax-rules checker against one repo, whole tree:
find ~/code/github.com/kubernetes/kubernetes -name '*.go' -print0 \
  | xargs -0 -n1 kibitzer check native syntax-rules

# Every checker `kibitzer run` knows about (uses default_checks(), no
# .kibitzer/inspect.json needed) against one repo:
kibitzer run ~/code/github.com/BurntSushi/ripgrep
```

Filter to one rule's findings by grepping the `[rule-id]` prefix in the message, e.g.
`grep '\[flag-argument\]'`.

To triage findings as true/false positive and track that across repeated runs
instead of re-reading the same output each time, use
`scripts/backtest-triage.py` — see `docs/backtest-triage/README.md`.

## Rust corpus harness and transcript coverage (rust-check-parity)

`scripts/rust-backtest.sh <check>` is the one before/after procedure for a Rust-enabled
checker: it builds the baseline (default: merge-base with `master`; pass `--base` with the
parent of the story's first commit) and the current tree in their own `CARGO_TARGET_DIR`s,
snapshots `BurntSushi/ripgrep`, `servo/servo` and `denoland/deno` (whole tree, no file cap;
`target/`, `third_party/`, `vendor/`, `node_modules/`, `tests/`, `.kibitzer/` and `.claude/`
excluded), runs each build with its own wiped HOME/XDG cache dirs and the committed
`scripts/corpus-config.json`, then prints per-repo counts and the finding diff and writes a
seeded sample to `docs/backtest-triage/<repo-slug>/<check>.sample.txt`. Builds are cached by
commit SHA under `$KIBITZER_BACKTEST_CACHE` (default `~/.cache/kibitzer-rust-backtest`, not
`/tmp`). `scripts/registry-diff-gate.sh <expected-diff-file>` runs every registered checker
plus `architecture_assessment` the same way (DoD-P 7f); expected diffs live in
`docs/rust-parity-expected-diff/`. `scripts/rust-backtest-selftest.sh` proves both scripts:
a planted `command` check never runs, the known-different pair diffs non-empty, and the gate
cannot pass vacuously.

The corpus config is passed with `kibitzer run --config`, which skips the upward search for
`.kibitzer/inspect.json`. A cloned repo's own config, whose `command` and plugin checks would
execute, is therefore never loaded.

### Transcript Rust-edit coverage (Task 1.6b), measured 2026-11-14

`kibitzer check backtest` replays `Edit`/`Write` events from `~/.claude/projects`. Counting
tool-use events whose `file_path` ends in `.rs` (script: `python3 -I`, `json.loads` per line,
`tool_use` blocks named `Edit`, `Write`, `MultiEdit`):

| Glob | Transcripts | With >= 1 Rust edit | Fraction | Rust `Edit` | Rust `Write` | Projects with Rust edits |
|---|---|---|---|---|---|---|
| `~/.claude/projects/*/*.jsonl` (the plan's glob) | 4,931 | 59 | 1.2% | 876 | 110 | 37 |
| `~/.claude/projects/**/*.jsonl` (adds subagent transcripts) | 9,187 | 224 | 2.4% | 2,541 | 708 | 38 |

Transcript n = **986** Rust edits (876 + 110) on the plan's glob, out of 4,808 `Edit`/`Write`
events overall (20.5%). The distribution is lumpy: one session (`sleeper-mcp`) holds 427 of the
986 (43%), so the effective number of independent sessions is far below 59. A per-checker
transcript backtest on Rust therefore starts from at most 986 edits and usually only the subset
a given checker can fire on; label transcript results "weak" when the fired count is small and
let the corpus runs carry the evidence (open question in plan.md, Task 1.6b).

### First whole-registry gate run (E1-a, 2026-11-14)

Baseline `54dc1c3` (pre-Epic-1) vs head `c49babb`, `scripts/registry-diff-gate.sh
docs/rust-parity-expected-diff/E1-a.txt --base 54dc1c3`: 95 registered names (66 per-file
`checker`, 29 `architecture_checker`) plus `architecture_assessment` over the MCP stdio server,
isolated caches, `scripts/corpus-config.json`, whole tree minus excluded dirs and files over
1 MB (deno `cli/tsc/00_typescript.js`, 9 MB, made one run exceed 30 minutes). Result: GATE PASS.

| Repo | Files (`.rs`) | Findings baseline -> head | Checks with findings | Wall time baseline / head | Diff |
|---|---|---|---|---|---|
| `BurntSushi/ripgrep` | 208 (92) | 580 -> 580 | 14 | 32s / 23s | none |
| `servo/servo` | 2,576 (1,523) | 5,926 -> 5,924 | 22 | 1,077s / 1,075s | `syntax-rules-rust` -2 files |
| `denoland/deno` | 2,236 (927) | 12,008 -> 12,003 | 25 | 1,986s / 1,953s | `syntax-rules-rust` -3 files |

Total wall time 1,987s (3 repos x 2 builds in parallel, one single-threaded `kibitzer run` each).
Every difference is the `replace-magic-literal` rule no longer firing in Rust test code
(Story 1.1); each file is explained in `docs/rust-parity-expected-diff/E1-a.txt`.

Noise worth knowing: `replace-magic-literal` is nondeterministic in the baseline build (the same
binary reports a different literal, line and count per run on `cli/tsc/dts/lib.es2020.bigint.d.ts`),
so the harness compares it per (check, file) rather than per finding. Fixing the tie-break is a
separate change.

## Rust module split (`split-refactor-ops`)

Measured 2026-12-23 on `BurntSushi/ripgrep` at `3fce3b5` (a copy without `.git`/`target`),
whole tree, no file cap. The harness is the ignored test `backtest_rust_split_on_repo` in
`src/refactor_split_rust_tests.rs`:

```sh
KIBITZER_RUST_SPLIT_REPO=/path/to/ripgrep KIBITZER_RUST_SPLIT_SAMPLE=30 \
  cargo test --bin kibitzer backtest_rust_split -- --include-ignored --nocapture
```

It tries moving each capitalised top-level item (and its `impl` blocks) out of each of the 69
single-file modules into one new child module, then compiles an evenly spaced sample of the
planned splits (the plan's own `cargo check --all-targets` step, with the split written to disk
and restored afterwards).

| Outcome | Count |
|---|---|
| Candidates (module, item) | 228 |
| Planned (feasible, plan built) | 90 |
| Blocked: the two parts reference each other | 126 |
| Refused: module outside `src/` (benches, examples) | 9 |
| Refused: `cfg` attribute on the item | 2 |
| Refused: `pub(super)` visibility | 1 |

Compile check of 30 planned splits: 27 compile, 0 fail, 3 are in `globset`, which does not
build on stable Rust before the split either (`#![feature]`), so they prove nothing. The two
earlier harness runs found real bugs, both fixed before these numbers: a first run (12 sampled)
compiled 10 and failed on benches/examples modules (now refused), and a second (30 sampled)
compiled 20 and failed 10, from trait-only `use` imports the child did not copy, private items
that sibling-file children reach through `crate::`/`super::`, and tuple-struct fields.

Re-run after review fixes (cfg-gated `use` kept gated in the child; names from inline `mod`s and
macro bodies such as `thread_local!` imported): identical counts, 27 compile, 0 fail. Both fixes are
covered by end-to-end `cargo check` tests in `src/refactor_split_rust_tests.rs`.

Re-run after rebasing `self::`/`super::` paths in moved bodies and counting format-string captures as references: identical counts (228/90/126), 27 compile, 0 fail, so neither bug fired on ripgrep; both are covered by end-to-end tests.

Re-run after PR #253 review fixes (`self::x` between moved items now imports `x` instead of rewriting to `super::x`; relative `use` of a sibling `mod` goes via `super::`; calling a trait's method from another part now counts as mentioning the trait, so it is re-exported/imported): 228 candidates, 89 planned, 127 blocked by cycle (was 90/126; one split now correctly sees a trait-method dependency), 26 of 30 sampled compile, 0 fail, 4 unbuildable before the split (sample membership shifted with the plan count). Trait-method matching is by method name, so a shared name such as `new` can add a spurious dependency.

Re-run after rebasing bare relative `use Item::*;` into children and refusing scoped member visibility: identical to the previous run (228/89/127, 26 of 30 compile, 0 fail, 4 unbuildable before the split); neither fix fired on ripgrep.

Re-run after PR #260 review fixes (an inherent method's `fn` name and the tail of a foreign-qualified path such as `fmt::Result` no longer count as mentions of a same-named free item). Baseline at the PR head, same corpus and sample: 228 candidates, 82 planned, 115 blocked by cycle, 27 of 30 compile, 0 fail, 3 unbuildable before the split. After the fix: 88 planned, 109 blocked by cycle, 27 of 30 compile, 0 fail, 3 unbuildable. Six splits that were falsely refused are now planned.

Re-run at head (ripgrep 3fce3b5) after trait mentions were excluded from cycle detection, cfg-gate refusals were added, and `self::name` paths are refused when the item binds a local of the same name: 228 candidates, 82 planned, 125 blocked by cycle, 8 `plan_err_unsupported_module`, 9 blocked outside `src/`, 4 other blocked (2 cfg attribute, 1 `pub(super)`, 1 shadowed `self::Literal` in `Extractor`, which is a real hazard: `Literal(..)` is also a match-arm pattern there). Compile check: 27 compile, 0 fail, 3 unbuildable before the split. Earlier "89 planned / 127 blocked / 26 of 30" figures above are superseded.

Low counts of "planned" are expected from a clean, reviewed corpus (ripgrep modules are small and
tightly coupled, so most single-type moves are mutually dependent); they say little about
the feature. The hand-built round trip is in the same test file: `simulate_split`, then
`plan_split_refactor`, `apply_split_refactor` (real `cargo check`), `verify_refactor`, then
`revert_refactor`, and a split sabotaged to fail to compile rolls back. The same sequence run
through `kibitzer mcp` over stdio on a hand-built crate returned `feasible: true`, a plan
touching `src/util/counter.rs` and `src/util.rs`, `applied: true` with `verification.passed`
true, and a revert that left `git status` clean.
