# Reporting a suspected false positive

kibitzer's `PostToolUse` hook (`src/hook.rs`) is one-directional by design: it
runs checks and hands findings to the agent via `additionalContext`, but
nothing captures what the agent thinks of them. When a finding looks wrong,
the only trace today is whatever the agent happens to say in its own
transcript — invisible unless a human goes looking. This doc is the
convention for turning that into something durable and reviewable.

## When to file one

File a report when a check fires on an edit that, on inspection, didn't
actually introduce (or doesn't actually contain) the problem the check
claims — not when you simply disagree with the check's judgment call on a
genuine hit. If you're unsure which this is, read the checker's source
(`src/<checker>.rs`) first; a false-positive report should identify the
mechanism, not just the symptom.

For a genuine hit you've deliberately decided to keep (a real
`flag-argument` match on a CLI's standard `-v` toggle, say) — not a
misfire — see `docs/accepting-findings.md` instead.

## How to file one

Prefer the `report_false_positive` MCP tool (`src/mcp.rs`) over hand-editing
a doc — it's exposed on the same `kibitzer mcp` server as `list_checks`/
`run_checks`, so any session already talking to kibitzer can call it
directly with `check_name`, `file`, `what_changed`, `why_false_positive`,
and (if known) `mechanism`, `repo`, `session`. Because kibitzer runs as an
installed binary with no fixed relationship to this source checkout, the
report is queued locally
(`~/.local/share/kibitzer/false-positive-reports.jsonl` by default, or
`$XDG_DATA_HOME/kibitzer/false-positive-reports.jsonl`) rather than written
straight into the doc.

Each queued report records the file's language (`rust`, `go`, ...), taken from
its extension, so a report on a `.rs` file is grouped under its `*-rust` check
name and tagged `Language: rust.` when listed. The tool answers with a
confirmation naming the language, check, file and queue path; if you see no
confirmation, the report did not land. Reports queued before this field existed
still parse (the language is simply absent).

A maintainer periodically drains the queue with
`kibitzer check false-positives list` (optionally `--check <name>` to scope
it), which prints each entry pre-formatted for its
`docs/<checker-name>-false-positives.md` — e.g.
`docs/go-primitive-obsession-false-positives.md`,
`docs/markdown-link-integrity-false-positives.md`. Paste the printed
entries under each file's `## Log` section (create that heading if the file
is new), then run `kibitzer check false-positives clear` to empty the queue.

If the MCP tool isn't reachable, append directly to
`docs/<checker-name>-false-positives.md` under its `## Log` section instead,
following the same shape a queued entry renders as:

```markdown
### <date> — <repo/session> — <one-line summary>

- **Repo**: `<owner>/<repo>` (session `<session-name>`, if known), file
  `<path>`.
- **What changed**: what the edit actually did.
- **Why it's a false positive**: why the finding doesn't apply to this
  edit.
- **Mechanism** (if known): the specific source-level reason the check
  fired anyway — cite the function/file (e.g.
  `src/hook.rs::compute_changed_lines`). If you haven't traced it to a
  mechanism, say so explicitly rather than guessing.
```

Use the actual current date, not a placeholder.

Do not edit or delete existing entries you didn't investigate — append only.
A maintainer triages the log periodically and turns confirmed, high-signal
entries into fixes.

## Removing resolved entries

Once a logged entry's root cause has been fixed by a shipped commit — the
same mechanism, re-tested, no longer reproduces — delete the entry rather
than leaving it to accumulate. The commit that fixed it is the durable
record (cite it in the commit message that removes the entry); git history
for this file preserves the deleted text if it's ever needed again. Only
remove an entry once you've confirmed the fix actually covers it: re-read
the checker's current source (or re-run the backtest) and check that the
specific mechanism the entry describes is what changed, not just that
"some fix landed nearby."

Do not remove an entry just because:
- the checker it names was rewritten for unrelated reasons, if the specific
  failure mode described is still present or unverified against the new code
- a fix landed in a *different* system than the one the entry blames (e.g.
  the entry blames a repo's own shelled-out `doc_report.py`/`markdownlint-cli2`
  setup — a fix to kibitzer's native checker doesn't resolve it until that
  repo actually migrates to the native checker)
- the entry itself flags open questions or unverified corroboration (missing
  source access, "not fully explained," etc.) — resolve the open question
  first, don't drop the entry because it's inconvenient to chase down

## Report or ignore?

| Situation | Use |
|---|---|
| The check is wrong in general: the same misfire would hit other code | `report_false_positive` (feeds `docs/<check>-false-positives.md`; silences nothing) |
| The finding is correct or harmless at this one site and you are keeping it | `kibitzer:ignore <check> -- <why>` above the line |
| You never want the check in this repo | `disabled` in `.kibitzer/inspect.json` |

Both can apply: ignore the site to unblock yourself, and report the check if it
misfired. `kibitzer explain <check>` ends with this same guidance.

Whole-repo model checks (`parameter-object`, `pull-up-method`, `lcom`, `god-class`,
`extract-superclass`) cannot be ignored per site, but a `scope` entry such as `"!**/*.rs"` skips
Rust; see "Whole-repo model checks and `scope`" in `docs/suppressing-checks.md`. Besides that,
`report_false_positive` and `disabled` are the available levers.

## What this is not

This is not a suppression mechanism — filing a report does not silence the
check for anyone, including you, on a future run. If a finding is blocking
real work right now, that's a separate conversation with whoever owns the
project's `.kibitzer/inspect.json` (see `docs/suppressing-checks.md`), or —
for one specific, correctly-flagged finding you want to keep rather than
fix — dismiss it inline with a `kibitzer:ignore` comment
(`docs/suppressing-checks.md`), or use `docs/accepting-findings.md` where a
comment can't go. An inline ignore is not a report: if the checker misfired,
still file it through `report_false_positive` so the checker gets fixed.
