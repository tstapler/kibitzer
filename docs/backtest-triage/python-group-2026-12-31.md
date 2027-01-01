# Python group corpus run for the call-edge model checks (T3.7c, 2026-12-31)

Plan task T3.7c (`project_plans/non-rust-parity-extraction/implementation/plan.md`): run the merged,
opt-in Python arms of the model checks over the Python corpus and record counts and a spread-out sample.
**No check is promoted and no `language-parity.md` cell moves.** The sample is unlabeled: no verdict is
recorded anywhere. A promotion needs the owner's rule (every finding triaged, Wilson 95% upper bound of the
false-positive rate at most 40%, an independent labeler), and this sample is 39 of 203 findings on one repo.

## Procedure

- Build: debug build of `bd5c2904` (`origin/master` on the run date). `origin/master` is now `b765abde`; the
  only difference is the v0.1.37 release commit (`git diff --stat bd5c2904 origin/master -- src` is empty), so
  the counts were not re-run and no checker code differs. The machine was under heavy load
  (load average 26), so one check ran on one repo at a time. No timings are recorded.
- Clone (shallow, `--depth 1`, tip on the run date; newer than the pin `bb4be85f` in `docs/backtest-repos.md`,
  which is the commit the existing `django-django/test-no-assertion-python.jsonl` rows use, so a later
  `backtest-triage.py run` will not line these counts up with the pin):

| Repo | Commit | Commit date | Files scanned |
|---|---|---|---|
| `django/django` | `6826994b54ae1bda423839601b630dcb849cf749` | 2026-12-31 | `.py` only (2,943 files; the `.py` filter dropped no finding in this run) |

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
- Python field data missed the recall bar (T3.2a; `docs/language-parity.md` lists the dependent checks Planned:
  #298, except `lcom`, which reads Evidence gate: T4.1g): the model from this run held 52 field accesses, all
  in `.js` files (the first is `django/contrib/gis/static/gis/js/OLMapWidget.js:49`), so Python contributed 0
  (the Python row of the capability table at `src/language_caps.rs:194` has `field_accesses` false). The field-data checks were not run. The
  `remove-subclass` condition "no field of the subtype is read by any method" is then vacuous for Python,
  not merely nearly so. INFERRED from that model export; `docs/hierarchy-cleanup-checks.md` says only that a
  declared-but-never-read field is invisible to `remove-subclass`, not this. The rubric should expect it.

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
it has 6 or fewer, otherwise 6 random findings spread across the list (seed 37; not one per equal stratum, so a
small check such as `unreferenced-private-symbol-python` has two from its first stratum and none of its last),
drawn by a one-off script that is not committed (not by `scripts/backtest-triage.py sample`), so the draw
is not reproducible from this repo; the sample file is the record. Each record has file, line, rule,
message, repo, sha (the triage store calls it `commit`; rename on import), a permalink (null, with file and
line, for the 6 `package-size-python` records), the check's total
(`stratum_size`) and `check` (a duplicate of `rule`). The sample has no verdict field and
nothing is added to the triage store: labeling is a separate step by a different labeler.

## Pending (prerequisite not merged or no data, not guessed)

- `parameter-object` for Python: T3.1c has not landed (`docs/language-parity.md` lists it Planned: #298).
- Python field-data checks (`feature-envy`, `god-class`, `extract-superclass`, `pull-up-field`,
  `push-down-field`, `remove-setting-method`, `lcom`): no Python arm until field data exists.
- `home-assistant/core` (21k `.py` files) was not run: the machine load did not allow it. Everything above
  is one repo, so no cross-repo claim is made.

Plan row T3.7c also depends on T3.1c and names home-assistant, so it stays open until both land.
