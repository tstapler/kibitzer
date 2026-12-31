# Python group corpus run for the call-edge model checks (T3.7c, 2026-12-31)

Plan task T3.7c (`project_plans/non-rust-parity-extraction/implementation/plan.md`): run the merged,
opt-in Python arms of the model checks over the Python corpus and record counts and a stratified sample.
**No check is promoted and no `language-parity.md` cell moves.** The 39 sample findings carry verdicts (see
Labels); that is a spot check, not promotion evidence. A promotion needs the owner's rule (every finding
triaged, Wilson 95% upper bound of the false-positive rate at most 40%, an independent labeler), and this
sample is 39 of 203 findings on one repo.

## Procedure

- Build: debug build of `bd5c2904` (`origin/master` on the run date). `origin/master` is now `b765abde`; the
  only difference is the v0.1.37 release commit (`git diff --stat bd5c2904 origin/master -- src` is empty), so
  the counts were not re-run and no checker code differs. The machine was under heavy load
  (load average 26), so one check ran on one repo at a time and the timings are indicative only.
- Clone (shallow, `--depth 1`, tip on the run date; newer than the pin in `docs/backtest-repos.md`):

| Repo | Commit | Commit date | Files scanned |
|---|---|---|---|
| `django/django` | `6826994b54ae1bda423839601b630dcb849cf749` | 2026-12-31 | `.py` only (non-`.py` findings are dropped) |

- Command, per check: `kibitzer check architecture <name> <repo-dir>` from an empty directory, with `HOME`,
  `XDG_CACHE_HOME` and `KIBITZER_DUPLICATE_INDEX_DIR` under a private directory and no config file. That path
  runs the checker unscoped, so the scope entry that keeps the Python hierarchy checks off by default
  (`src/config.rs`, T3.6h) does not apply.
- Names run: `package-size-python`, `remove-middle-man-python`, `single-call-site-delegation-python`,
  `unreferenced-private-symbol-python`, and the call-edge and type-edge checks `collapse-hierarchy`,
  `remove-subclass`, `push-down-method`, `pull-up-method`, `pull-up-constructor-body`. `feature-envy` and
  `god-class` were also run to record that they have no Python arm.
- Control for the zero columns: `kibitzer architecture export --path <django> --out <file>` builds a model
  with 685 packages, 4,103 import edges, 179,080 call edges and 9,851 type edges, and the other names
  produce findings on the same run. So the zeros are results, not a failure to run.
- Python field data is NO-GO (`docs/language-parity.md`, planned in #298): the model holds 52 field
  accesses for 2,943 `.py` files, so the field-data checks were not run. `remove-subclass` is the one
  hierarchy check here whose "no field of the subtype is read by any method" condition is then nearly
  vacuous (`docs/hierarchy-cleanup-checks.md`); the rubric should expect that.

## Counts (every finding printed, recounted with `wc -l` and a script over the stored output)

| Check | django |
|---|---|
| `collapse-hierarchy` | 61 |
| `feature-envy` | 0 (no Python arm) |
| `god-class` | 0 (no Python arm) |
| `package-size-python` | 69 |
| `pull-up-constructor-body` | 1 |
| `pull-up-method` | 2 |
| `push-down-method` | 32 |
| `remove-middle-man-python` | 0 |
| `remove-subclass` | 18 |
| `single-call-site-delegation-python` | 13 |
| `unreferenced-private-symbol-python` | 7 |

`pull-up-constructor-body` (1), `pull-up-method` (2) and `remove-middle-man-python` (0) cannot meet a
Wilson upper bound of 40% on this repo alone and need more repos. `package-size-python` prints no
`file:line`, and it counts Django's test directories as packages (for example `admin_changelist`), so its
sample records carry the message only.

## Sample

`docs/backtest-triage/python-group-2026-12-31.sample.json` holds 39 findings: all of a check's findings when
it has 6 or fewer, otherwise one random finding from each of 6 equal strata of the sorted list (seed 37),
drawn by the one-off `python-group-2026-12-31.mk_sample.py` next to this page (not by
`scripts/backtest-triage.py sample`). Each record has file, line, rule, message, repo, commit, a permalink
and the check's total (`stratum_size`). The sample file itself has no verdict field; the verdicts are in the
triage store (next section). `mk_sample.py` is a record of the draw, not a runnable tool: `T` is a
placeholder for the task directory that held `out/<slug>-<check>.txt` and the clone, and neither is committed.

## Labels

Commit `cccdc54a` adds one verdict to each of the 39 sampled findings in
`docs/backtest-triage/django-django/<check>.jsonl` (8 shards; recounted from the stored rows: 31
`false_positive`, 7 `needs_discussion`, 1 `true_positive`). The commit message calls them independent
labels; this page cannot verify who labeled beyond that commit's author line, so treat independence as the
commit's claim. Per check, with the sampled count:

| Check | false_positive | needs_discussion | true_positive |
|---|---|---|---|
| `collapse-hierarchy` | 6 | 0 | 0 |
| `package-size-python` | 4 | 2 | 0 |
| `pull-up-constructor-body` | 0 | 1 | 0 |
| `pull-up-method` | 0 | 1 | 1 |
| `push-down-method` | 5 | 1 | 0 |
| `remove-subclass` | 5 | 1 | 0 |
| `single-call-site-delegation-python` | 5 | 1 | 0 |
| `unreferenced-private-symbol-python` | 6 | 0 | 0 |

The store keys `package-size-python` rows by directory name with line 0 (for example `admin_widgets`), while
the sample records for it have `file` and `line` null because the checker prints no `file:line`; the 6 store
keys were derived by hand from each message's directory. The other 33 join on (file, line, rule).

## Pending (prerequisite not merged or no data, not guessed)

- `parameter-object` for Python: T3.1c has not landed (`docs/language-parity.md` lists it Planned: #298).
- Python field-data checks (`feature-envy`, `god-class`, `extract-superclass`, `pull-up-field`,
  `push-down-field`, `remove-setting-method`, `lcom`): no Python arm until field data exists.
- `home-assistant/core` (21k `.py` files) was not run: the machine load did not allow it. Everything above
  is one repo, so no cross-repo claim is made.
