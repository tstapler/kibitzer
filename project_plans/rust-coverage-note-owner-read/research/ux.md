# UX research: the `note: Rust:` line

Expert read, not a user test. It does not answer P1-P4 or OQ1-OQ5. Evidence: a real run on
ripgrep `crates/core/main.rs` (captured output), and `src/rust_coverage.rs`. Lengths were
counted with a Python `len()` script; all strings are ASCII.

## Finding first: enabling `layering` erases every name (VERIFIED)

The captured idle run prints (225 chars):

```
note: Rust: 15 checks ran on 1 file, 17 findings; 21 opt-in checks available but off (enable: kibitzer check enable <name>); enabled but idle: 1; new default in v0.1.34: 6; all Rust checks: kibitzer check list --language rust
```

- It reads `enabled but idle: 1`, not `enabled opt-in: 1` as OQ5 says. `enabled opt-in: N`
  is the sibling form for an enabled check that ran and whose name was dropped
  (`groups()` in `src/rust_coverage.rs`). That form was not captured here.
- With nothing dropped the line is 349 chars. Dropping only the enabled name gives 321,
  one over the 320 limit. So `DETAIL_LEVELS` (`src/rust_coverage.rs:591`) goes on to drop the
  ran-check names, ending at 225. The dropped enabled name is never restored.
- Keeping the idle name and dropping the ran names would give 253, which fits.
- `docs/rust-parity.md` "Notes wording" says an idle check reads
  `enabled but idle: layering (no layers declared)`, measured 295. This real run does not.

## Mental model the line creates

| Segment | Human or agent likely infers | Problem |
|---|---|---|
| `15 checks ran on 1 file, 17 findings` | Coverage was broad; 17 things to look at | Works. 17 matches the printed findings (8+1+3+5). |
| `(a, b, +2 more with findings, +11 more ran with no findings)` | Where the findings are; the rest were clean | Useful but long (about 98 chars). "Ran with no findings" includes checks that may have had little to examine. |
| `21 opt-in checks available but off` | There is more to turn on | Clear. `<name>` must be looked up with `check list`. |
| `enabled but idle: 1` | Something is wrong with one check; which? | No name. Only the `hint:` line below says `layering`, and the reader has to infer that the two refer to the same check. |
| `enabled opt-in: 1` | "My opt-in check is working" or "one finding" | No name, no outcome, and no hint in the ran case. Ran, ran clean, and did not run all look alike. It costs space and answers nothing. |
| `new default in v0.1.34: 6` | 6 findings are new, or 6 checks are new since the reader's last run | Unit is missing. No names, and no action. It shows on every run for the whole 0.1.x line (`same_minor_line`), so "new" goes stale. About 32 chars of the 320. |

For an AI agent: the plain line is the risk in hook or transcript use. An agent that just ran
`check enable layering` sees no `layering` in the note and may conclude the enable worked.
It may also spend a `check list` call (about 130 lines here) to resolve a bare count. JSON
output keeps names and outcomes (`to_json`, `enabled_outcomes`), so the loss is in the text only.

## Comparable patterns (from recall, UNVERIFIED; no pages opened)

- Ruff: states a hidden count together with the flag that reveals it
  ("hidden fixes can be enabled with `--unsafe-fixes`"). Count plus action.
- RuboCop: pending new cops are listed by name with the version that added them and how to
  enable or disable each. It is widely disabled as noise, a warning about repeating
  "new in version" notices.
- Clippy and rustc: name the lint and why it is on (`#[warn(...)] on by default`) next to
  the finding, not in a run summary.
- ESLint, golangci-lint: a one-line total; check enablement lives in a separate listing command.

Shared pattern: a count earns its place only when it carries a unit and an action. Anything
about one specific thing the user configured names it.

## Candidate wordings (idle = `layering` enabled, no layers)

| Id | Change | Default | Idle | Tradeoff |
|---|---|---|---|---|
| Now | - | 300 | 225 (names lost) | - |
| N | Drop order only: drop ran names before idle names | 300 | 253 | Smallest fix, no new wording. Idle run loses ran names. |
| D | Remove `new default` segment | 273 | 322 | Keeps all reader-tested phrases, but still 2 over when idle. Needs N too. |
| A | Short `+2 with findings, 11 clean`; `off`; no `new default` | 232 | 212 (ran names lost) | "clean" overclaims. |
| B | `6 checks newly on by default in v0.1.34`; `layering enabled but checked nothing: ...` | 215 | 221 | Self-explaining; loses ran names. |
| C | Shortest | 169 | 181 | Loses names and the enable command when idle. |

Full strings for B, the clearest for the two weak segments:

```
note: Rust: 15 checks ran on 1 file, 17 findings (4 checks); 22 opt-in checks off (enable: kibitzer check enable <name>); 6 checks newly on by default in v0.1.34; all Rust checks: kibitzer check list --language rust
note: Rust: 15 checks ran on 1 file, 17 findings; 21 opt-in checks off (enable: kibitzer check enable <name>); layering enabled but checked nothing: no layers declared; all Rust checks: kibitzer check list --language rust
```

Ran-and-named form (198):

```
note: Rust: 15 checks ran on 1 file, 17 findings; incl. opt-in layering: 0 findings; 21 opt-in checks off (enable: kibitzer check enable <name>); all Rust checks: kibitzer check list --language rust
```

## Recommendation (for the owner to accept or reject)

1. Treat the enabled check's name as more important than the ran-check names and the
   `new default` segment. It is the one thing the user acted on.
2. Never print `enabled ...: N` without a name; print `name (outcome)` or omit the segment.
3. Either drop `new default` from the line (`check list` already tags each one) or give it a
   unit, as in B.

Changing wording or drop order reopens the reader gate and pin tests, and the drop order is
in `src/rust_coverage.rs`, outside the files requirements.md allows to change. Keep "available
but off" unless retested: round 3 restored it after readers misread the shorter form.
