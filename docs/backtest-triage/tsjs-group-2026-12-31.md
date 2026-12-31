# TS/JS group corpus run for the model-arm checks (T3.7d, 2026-12-31)

Plan task T3.7d (`project_plans/non-rust-parity-extraction/implementation/plan.md`): run the merged, opt-in
TypeScript and JavaScript arms of the model checks over the TS/JS corpus and record counts and an unlabeled
sample. **No check is promoted and no `language-parity.md` cell moves.** The sample file itself carries no verdicts; a
single labeler's verdicts are in `tsjs-group-2026-12-31.labels.md` (9 true_positive, 45 false_positive, 7
needs_discussion). A promotion needs the owner's rule (every finding triaged, Wilson 95% upper bound of the
false-positive rate at most 40%, an independent labeler); the sample is not every finding, no bound is under
40%, and independence is not established.

## Procedure

- Build: debug build of `bd5c2904`. `origin/master` on the run date (`b765abde`) differs from it only in
  `Cargo.toml`, `Cargo.lock` and `tests/golden/check_enable.txt` (version bump), so the checkers are the same.
  The machine was under heavy load (load average 16 to 35), so one check ran on one repo at a time and the
  timings are indicative only.
- Clones (shallow, one commit each):

| Repo | Commit | Commit date | Files scanned |
|---|---|---|---|
| `eslint/eslint` (JavaScript) | `1f911d79da7333141dcb4cc2ab6cd57da2aa9a11` (the pin) | n/a | 1,492 `.js` (21 `.ts` exist; their findings are not counted) |
| `angular/angular` (TypeScript) | `cc84d0dcd204001988a4ff0214d71c4066f46199` (tip, newer than the pin in `docs/backtest-repos.md`) | 2026-12-30 | 6,295 `.ts` (`.js` findings are not counted) |

- Command, per check: `kibitzer check architecture <name> <repo-dir>` from an empty directory, with `HOME`,
  `XDG_CACHE_HOME` and `KIBITZER_DUPLICATE_INDEX_DIR` under a private directory and no config file. That path
  runs the checker unscoped, so a scope entry that keeps a check off by default does not apply.
- Names run: `package-size-javascript`, `package-size-typescript`, `feature-envy`, `god-class`,
  `isp-fat-interface-typescript`, `remove-middle-man`, `single-call-site-delegation`,
  `unreferenced-private-symbol`, `remove-setting-method`, `pull-up-method`, `pull-up-constructor-body`,
  `remove-subclass`, and `parameter-object`. A name without a language suffix covers both languages, so a
  finding is counted for the repo's language only (by file extension).
- Controls for the zero columns: `kibitzer architecture export --path <repo> --out <file>` builds a model with
  - eslint: 219 packages, 10 import edges, 37,155 call edges, 662 field accesses, 20 type edges;
  - angular: 1,699 packages, 10,915 import edges, 372,287 call edges, 19,257 field accesses, 2,079 type edges.

  Other names produce findings on the same runs, so the zeros are results, not a failure to run. eslint has
  almost no classes (20 type edges), so zeros for the class-shaped checks there say little.
- `isp-fat-interface` has no JavaScript arm (`N` in `docs/language-parity.md`), and the hierarchy checks
  `push-down-method`, `collapse-hierarchy` and `extract-superclass`, `lcom` and the field-level
  `pull-up-field`/`push-down-field` have no TS/JS name registered, so they were not run.

## Counts (every finding printed, recounted with `wc -l` and the sampling script over the stored output)

| Check | eslint (JS) | angular (TS) |
|---|---|---|
| `feature-envy` | 0 | 8 |
| `god-class` | 0 | 28 |
| `isp-fat-interface-typescript` | 0 | 7 |
| `package-size-javascript` | 26 | not run |
| `package-size-typescript` | not run | 116 |
| `remove-middle-man` | 0 | 1 |
| `single-call-site-delegation` | 45 | 244 |
| `unreferenced-private-symbol` | 18 | 198 |
| `remove-setting-method` | 0 | 0 |
| `pull-up-method` | 0 | 0 |
| `pull-up-constructor-body` | 0 | 0 |
| `remove-subclass` | 0 | 0 |
| `parameter-object` | no JS arm | 1,138 |

Raw line counts differ from these where findings fell in the other language: angular
`single-call-site-delegation` printed 245 lines (1 `.js`) and `unreferenced-private-symbol` 412 (214 `.js`);
eslint `package-size-typescript` printed 1 line (`lib/types`), counted for neither column.

`package-size-*` prints a directory, not `file:line`, so its sample records carry the message only. The
angular `package-size-typescript` list includes test and tooling directories. `parameter-object` is already
default-on for TypeScript; it is recorded here as data only.

## Sample

`docs/backtest-triage/tsjs-group-2026-12-31.sample.json` holds 61 findings: all of a check's findings when it
has 6 or fewer, otherwise one random finding from each of 6 equal strata of the sorted list (seed 37), drawn
by the one-off `tsjs-group-2026-12-31.mk_sample.py` next to this page (not by
`scripts/backtest-triage.py sample`). Each record has file, line, rule, message, repo, commit, a permalink and
the check's total (`stratum_size`). It carries no verdict field; verdicts are in the separate labels file, and no triage-store rows exist for it.
The `rule` field is the emitted rule id (`feature-envy:move-field` and `:move-function` for `feature-envy`);
the labels file records both `check` and `rule`. The raw run output is not committed.

## Pending (prerequisite not merged or no data, not guessed)

- `parameter-object` for JavaScript: no arm until T3.1c lands (`docs/language-parity.md`: `G`).
- `remove-middle-man` (1), `isp-fat-interface-typescript` (7) and `feature-envy` (8) on angular cannot meet a
  Wilson upper bound of 40% on one repo; every zero column needs a repo with class hierarchies.
- `microsoft/vscode` and `denoland/deno` were not run: the machine load did not allow it, and deno is mostly
  Rust. Everything above is one repo per language, so no cross-repo claim is made.
