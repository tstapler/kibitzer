# sentinel-return-rust: backtest and known false positives

**Default-on for Rust** (promoted 2026-12-25 after a precision pass; it was demoted to opt-in on 2026-12-22).
Turn it off with `kibitzer check disable sentinel-return-rust`, or suppress one site with
`kibitzer:ignore sentinel-return-rust -- <why>`.

Advisory, `**/*.rs`. Flags an explicit `return None` / `return Err(..)` that hand-propagates a
failure inside a function that also uses `?`. A return counts only when it is the whole arm
value or the only statement of its block, reached from the failure branch without passing through
an `else`, a nested `match` or a loop, and it sits in the failure branch of a fallible value:

- a plain `None` / `Err(e)` / `Err(_)` match arm: no guard, and no sibling arm that handles `Err`/`None`
  differently (a specific variant, a guard or a catch-all),
- a `let Some(..) = .. else { .. }` / `let Ok(..) = .. else { .. }` block,
- an `if let Err(..) = ..` branch, or an `if <expr>.is_none()` / `if <expr>.is_err()` whose condition
  ends in that call (no `&&`/`||`; a `.is_none()` buried inside a closure does not count).

Skipped: functions not returning `Option<_>`/`Result<_, _>`, constructor-like names (`new`,
`try_new`, `default`, `from_*`, `try_from*`), test code, and closures, `async` blocks and nested
functions (their own exit scope). The fix is `?` with `.ok_or(..)` / `.map_err(..)`.

## Backtest record (2026-12-25)

- **Baseline / head**: baseline = origin/master at `a7c8705` (the build before the first pass; the merge base is now `0cb6801`), head = this PR's final commit.
- **Command**: `scripts/corpus-backtest.sh sentinel-return-rust --lang rust --repos <13 repos>`, run from an empty
  directory (the harness glob bug is fixed in PR 294), isolated HOME/XDG per repo.
- **Corpus (13 public repos, pinned commits)**: ripgrep `3fce3b5`, servo `7821ec2`, deno `60e01b1`, bevy `d2fc315`,
  nushell `ec48483`, uv `26bb5c7`, wasmtime `2984ebe`, fd `d5e5384`, helix `ffcec2e`, zellij `f9f665b`, atuin `1c0ee69`,
  cargo `02e765c`, zed `653d9b9`. The eight repos beyond the documented five were shallow-cloned for this run.
- **Before/after findings** (baseline -> head): ripgrep 4 -> 3, servo 53 -> 50, deno 182 -> 120, bevy 53 -> 41, nushell
  117 -> 93, uv 279 -> 112, wasmtime 47 -> 34, fd 0 -> 0, helix 9 -> 3, zellij 38 -> 25, atuin 113 -> 32, cargo 29 -> 18,
  zed 74 -> 40: **998 -> 571, 427 removed, 0 added** (583 before the `!x.is_none()` and refutable-pattern fixes) (per-repo `comm` of sorted `path:line` lines).
- **Why findings left**: matches whose other arms special-case errors (`Err(e) if e.kind() == NotFound => ..` followed by
  `Err(e) => return Err(e)`), specific-variant arms, failure arms with a conditional fallback, `if` conditions with a
  nested `.is_none()`, and returns in `async` blocks. Unit fixtures for each are in `src/checkers/sentinel_return_rust.rs`.
- **Sample**: 80 findings drawn with a seeded shuffle (seed 20261225) from the 998-finding baseline set. Five were
  removed by the fixes (author and independent labeler both called all five false), leaving 75. The head set is a subset
  of the baseline set, so the 75 survivors are a uniform sample of the 583 head findings. The labelled sample predates the last two fixes (12 further findings left), so it is 75 of 583 on the earlier build, not a census of the 571.
- **Judges and rubric**: the rubric was written before judging. The independent labeler is a separate agent that never saw
  the author's labels, had to open the whole enclosing function for each finding, and did (80 of 80). The author labeled
  separately. Both sets of labels are in `docs/backtest-triage/<repo>/sentinel-return-rust.jsonl` (verdict = the independent
  labeler's, the author's in the note).
- **Rates on the 75 survivors, needs_discussion counted as false**:
  - independent labeler: 61 true positive, 6 false positive, 8 needs_discussion: **14/75 = 18.7%**, Wilson 95%
    interval 11.5% to 28.9% (upper bound 28.9%, bar 40%);
  - author: 72 true positive, 0 false positive, 3 needs_discussion: 3/75 = 4.0%, Wilson upper bound 11.1%.
  They disagree on 17 of 75. Most are the independent labeler calling a stylistic `ok_or_else` rewrite needs_discussion
  (generic `serde::de::Error::custom` needs a turbofish, a long new error) or noticing the failing value is reused later.
  The independent figure is the one used.
- **Ship rule** (owner, 2026-12-24): Wilson upper bound <= 40% with a fresh independent labeler; the 30-finding minimum is
  waived. Met on the sample. Not met: a census of every corpus finding.
- **Old evidence**: the 2026-11-19 figure "0 of 22 false positives" used a lax rubric ("expressible with `?`" counted as
  true) on 4 ripgrep and 18 servo findings and did not look at sibling arms. This record supersedes it. One of those 4
  ripgrep findings (`crates/searcher/src/searcher/mod.rs:1010`, a guarded sibling arm) is no longer reported.

False-positive shapes the independent labeler still found (still reported): the `Err` value is reused later, so
`ok_or(err)` would move it (`uv-distribution/src/distribution_database.rs:1341`); a `match` whose other arms are
errors too (`nu-command/src/experimental/job_unfreeze.rs:52`); `.is_none()` used as a presence test inside a
string-keyed `match` arm; a `let` pattern that fails for two reasons (`uv-requirements-txt/src/requirement.rs:58`);
a borrowed `Result` re-read later (`uv-build-commands/src/lib.rs:352`). Each needs value-flow analysis the
checker does not have.

## Hand-built examples (all in the unit tests)

Fires: `Err(e) => return Err(e)` and `Err(e) => return Err(E::from(e))`, `let Some(..) = .. else { return None }`,
`if x.is_none() { return None; }`, `None => return None` in a plain match, extra `Ok(..)` arms beside the failure arm.
Does not fire: specific-variant arm, guarded arm, catch-all or sibling `Err`/`None` arm, failure arm with an `if`/`else`
fallback, `.is_none()` inside a closure in the condition, `async` block, closure, test code, constructors, no `?` in the
function, side effects before the return.

## Known limits

- A `!x.is_none()` / `!x.is_err()` test is no longer read as the failure branch; `!x.is_ok()` and `!x.is_some()` are
  not recognised either way (they are failure branches but are not flagged).
- A refutable inner pattern in a `let` (`let Some(Enum::V(p)) = x else { return None }`) is skipped, since `ok_or(..)?`
  cannot replace it. Tuple patterns of plain bindings still fire.
- A `None` arm that has specific `Some(A)` / `Some(B)` siblings is still flagged; the checker does not require the
  other arm to be one catch-all `Some(x)`, and the independent census found these to be `needs_discussion`.

- The `?`-presence gate is per function, so a function whose only `?` is far from the flagged
  return still fires.
- `.ok_or(..)` conversions of `Option` to a new error are flagged; if you consider the explicit
  `else { return Err(..) }` clearer, suppress with `kibitzer:ignore sentinel-return-rust`. Many of the independent
  labeler's `needs_discussion` verdicts are this.
- No type information: whether `?` would infer the error type, or the failing value is moved, is not checked.
