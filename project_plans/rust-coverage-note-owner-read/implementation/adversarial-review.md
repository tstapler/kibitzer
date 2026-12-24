# Adversarial Review: rust-coverage-note-owner-read

**Date**: 2026-12-24
**Verdict**: CONCERNS

## Blockers
None.

## Concerns
- [ ] `requirements.md` still tells an agent to answer the prompts: line 24 ("answer P1-P4, record the answers") and In Scope line 43 ("Answer P1-P4 against the pass criteria"). This contradicts its Open Questions section, and line 33 allows a "pass / no revision needed" record in place of the owner's words. Recommendation: say "record the owner's verbatim P1-P4 answers" and drop the shortcut.
- [ ] The superseded `../plan.md` stays in place. Its Task B has an agent answer P1-P4, and its Task D writes "confirmed by owner". `../validation.md` traces to those tasks and numbers criteria AC1-AC8, while the implementation plan uses AC0-AC7. A note inside the new plan does not protect a reader who opens the old files. Recommendation: delete the old plan or put a "superseded, do not execute" header on it, and have phase 4 rewrite `validation.md` against `implementation/plan.md`.
- [ ] The proposed paragraph understates the idle run. It says the line drops enabled opt-in names first, but the 225-character line also dropped the ran-check names and the new-default names (`15 checks ran on 1 file, 17 findings; ...`). The last `DETAIL_LEVELS` step was reached. Recommendation: add that the idle run lost every check name in the `note:` line, including the checks that produced findings.
- [ ] Story 1.4.1 ends at a draft PR. It has no `sdd:6-verify`, `/backlog/review` or `/backlog/status` step, and it does not say what state to report if the owner never replies. Recommendation: add those steps, with AC0-AC4 reported as unmet.

## Minors
- A partial reply (some prompts answered, or OQ5 unanswered) has no rule. Leave unanswered prompts marked unanswered.
- Task 1.2.1a should state that answers relayed by another agent or session do not count; only the owner's reply to request `e9a8c4f1` does.
- P3 was sent with `rust-error-context` in place of `ignored-error-rust`, while `requirements.md` puts prompt changes out of scope. Record the substitution as a deviation next to the answer.
- `owner-read-output.txt` does not contain the enabled opt-in run that Task 1.1.1a relies on.

## Claims checked
- Installed `kibitzer 0.1.34` on a fresh copy of the demo crate: default `note:` line 300 characters; with `rust-error-context` enabled, 319 characters and `enabled opt-in: 1`.
- `owner-read-output.txt`: idle run prints `enabled but idle: 1`, and only the `hint:` line names `layering`. The 225 figure matches the plan's table.
- `DETAIL_LEVELS`, `groups()` and `line()` in `src/rust_coverage.rs` match the drop-order description, apart from the omission above.
- `git diff v0.1.34 HEAD --stat -- src` lists only `src/rust_parity/wording_pins.rs`.
- No task in `implementation/plan.md` has an agent write or claim the owner's answers.
