# Stack research: how the `note: Rust:` line is built

Read at commit `a66f350`, crate version 0.1.34. No cargo run; line references are from source.
No new dependencies are needed: this is std plus the existing `serde_json`.

## Path from run to line

| Step | Where |
|---|---|
| Callers | `src/run.rs:328`, `src/mcp.rs:1251`, `src/hook_note.rs:117` call `note_lines` |
| Entry | `note_lines`, `src/rust_coverage.rs:933`: `summarize`, then `line()`, then hints; strips unsafe characters |
| Counts | `summarize`, `src/rust_coverage.rs:494`: fills `enabled_opt_in`, `enabled_outcome`, `promoted` (`:537`) |
| Head | `head` `:710`, `ran_names_suffix` `:673` (at most `NOTE_NAMES_CAP` = 2 names, rest `+N more`) |
| Groups | `groups` `:766` |
| Budget | `line` `:868`: first of `DETAIL_LEVELS` that fits `MAX_NOTE_CHARS` |

Constants are in `src/rust_parity/coverage.rs`: `MAX_NOTE_CHARS` = 320 (`:379`), `NOTE_NAMES_CAP`
(`:345`), `GROUP_ENABLED_OPT_IN` (`:399`), `PROMOTED_IN` (`:403`). `MAX_LINE_CHARS` = 160 (`:31`)
is for listing lines, not the note.

## Why `enabled opt-in: <name> (ran, N findings)` becomes `enabled opt-in: 1`

- `groups`, `src/rust_coverage.rs:810`: when `detail.names` is false the value is
  `active.len().to_string()`. The count drops the name and the outcome together. The idle group
  does the same at `:822`.
- `DETAIL_LEVELS[1]` (`:593`, `names: false` at `:601`) is the step that does it. It is the first
  thing dropped. Order: enabled names, promoted names, skip reasons, ran-check names.
- `line` (`:877`) takes the first level with `chars().count() <= 320`, else the last level.

INFERRED cause on a real run: the `new default in v0.1.34:` group (`:832`) lists six names
(`PROMOTED_IN`), live for every 0.1.x build. That pushes the line past 320, so level 1 still does
not fit and level 2 collapses the promoted names too. Enabled names stay dropped, since levels
are cumulative.

Lengths of a hand-built line (20 checks, 1 finding, 8 opt-in off, one enabled
`rust-error-context`; assumed counts, not captured output; computed with python):

| Variant | Chars |
|---|---|
| Level 0 (everything named) | 458 |
| Level 1 (`enabled opt-in: 1`) | 423 |
| Level 2 (promoted also a count) | 272 |
| Not a current level: enabled named, promoted a count | 307 |

So swapping the first two drop steps would keep the enabled name in this case. Whether to fix is
the owner's OQ5.

The 246/295 measurements in the doc comment at `coverage.rs:377` and in `docs/rust-parity.md`
predate or omit the promoted group.

## Tests that apply

| Test | Where | Covers |
|---|---|---|
| `summary_wording_should_MatchPinnedText_When_ConstantsRead` | `src/rust_parity/wording_pins.rs` | 24 literal strings, cap 2, limit 320, hint text and URL. Not drop order |
| `doc_legend_should_EqualLabelConstants_When_Rendered` | `wording_pins.rs` | `docs/rust-parity.md` "Status legend" labels, detail and suffix openers against constants |
| `doc_legend_should_NotDriftFromRenderedForms_When_StatusRenders` | `wording_pins.rs` | suffix rendering |
| `truncation_should_DropInFixedOrder_When_LineExceedsLimit` | `src/rust_coverage.rs:1635` | asserts `enabled opt-in: 6` and strictly shrinking levels; a reorder touches this |
| `enabled_opt_in_should_ReportOutcomePerCheck_When_Named` | `:1310` | outcome text at level 0 only |
| `enabled_opt_in_should_CountInNAndBeNamed_When_ConfigEnablesIt` | `:1615` | name present in `groups(DETAIL_LEVELS[0])`, not in `line()` |
| `assert_structure` | `:1120` | one ASCII line within the limit |
| `src/run.rs:641`, `tests/hook_contract.rs:1054-1094`, `tests/run_rust_coverage_note.rs` | | presence only |

No test asserts that a real promoted-default run names the enabled check in the final line.

The legend test does not read the prose under "Notes wording" or the opt-in paragraph. That prose
has drifted: `docs/rust-parity.md:413` says "the first six then `+N more`" (the cap is 2), and the
example at `:420` is an old layout.

## Constraints to reconcile

- The `wording_pins.rs` header no longer says PROVISIONAL (lines 1-3; commit `a47f69b`), although
  `requirements.md` still lists removing it.
- A drop-order fix lives in `src/rust_coverage.rs`, which `requirements.md` "Constraints" does not
  allow editing, and changes the order set by item 1 of
  `project_plans/rust-check-parity/implementation/plan.md:621`.
