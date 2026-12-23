# Getting started in a new repo

Wiring kibitzer into a project you haven't used it in before.

## 1. Install

See the README's [Install](../README.md#install) section (Homebrew or
`cargo install --path .`).

## 2. Try it with zero config

`config::default_checks()` (`src/config.rs`) ships a full catalog —
markdown link integrity, per-language file-size/comment-quality/syntax
checks, duplicate-code detection, and more — that runs with no
`.kibitzer/inspect.json` at all:

```bash
kibitzer run . --trigger batch
```

Example, against a repo with a dangling markdown anchor:

```
$ kibitzer run . --trigger batch
[BLOCKING] ./README.md — markdown-link-integrity: broken markdown link/anchor
./README.md:3: #does-not-exist -> no such heading in this doc
```

A `.kibitzer/inspect.json` is only needed to *customize* this — add
architecture checks (component dependency rules, naming rules), suppress a
specific default, or shell out to a project-local linter. See
`kibitzer schema` and `docs/suppressing-checks.md` for that; skip it if the
defaults already cover what you need.

> **Migrating from an older kibitzer**: the config file used to live at
> `.claude/inspect.json`, which collided with Claude Code's own `.claude/`
> directory. `.claude/inspect.json` is still read as a deprecated fallback
> (kibitzer prints a one-time warning) — move it to `.kibitzer/inspect.json`
> when convenient; there's no hard cutover date.

### Config discovery

Which config kibitzer uses, in priority order:

1. **`--config <path>` / the MCP `config` argument** — if given, that file is
   loaded and the walk below is skipped entirely. A missing or invalid file is
   an error, not a silent fallback. The analyzed repo root is the nearest
   `.git` entry above the target path (else the target directory), so the config
   can live outside the repo you're analyzing (no file written into a repo you
   only want to read). A relative path resolves against the process's working
   directory (for MCP, the server's, not the client's).
   Available on `kibitzer run`, `kibitzer architecture affected` (the other
   `architecture` subcommands need no config and reject the flag), and the MCP
   tools `list_checks`, `architecture_assessment` and `run_checks`. An explicit
   config is trusted like a repo-local one: its `command` checks run via `sh -c`.
2. **Walk upward from the target path.** In each directory, `.kibitzer/inspect.json`
   wins; if only the deprecated `.claude/inspect.json` exists there it is used
   with a one-time warning. If both exist, `.kibitzer/inspect.json` is used and
   the legacy file is ignored (never merged). The first directory with either
   file ends the walk.
3. **No config found anywhere: built-in defaults.** The default checks run and
   there are no `architecture.components`, so component dependency rules don't
   apply. MCP `list_checks`, `architecture_assessment` and `run_checks` start
   their output with `note: no .kibitzer/inspect.json found; using built-in
   defaults` so the result isn't mistaken for a repo-tuned run.

A found or explicit config *overlays* the defaults (see
`docs/suppressing-checks.md`). The MCP write tools work with no config; a
walk-found config turns them off with `"allow_write_tools": false`. The nearest
config wins wholesale, so a nearer `.kibitzer/inspect.json` without the key
re-enables them even if a legacy `.claude/inspect.json` or an ancestor's config
opts out. A write tool's optional `config` parameter can also opt out, but never
re-enable writes a walk-found config disabled. Top-level keys kibitzer doesn't
know (for example `allow_write_tool`) are ignored with a `warning:` that suggests
the nearest valid key; under `kibitzer run --json` the warnings are in a separate
`warnings` array, not in `lines`.

## 3. Register the `PostToolUse` hook

```bash
kibitzer install             # this project only: <cwd>/.claude/settings.json
kibitzer install --global    # every project: ~/.claude/settings.json
kibitzer install --dry-run   # preview the resulting file without writing it
kibitzer install --no-steering  # hooks only, skip the instruction-file block below
kibitzer uninstall           # undo it (add --global for the global install)
```

This merges `PostToolUse` (runs on every `Edit`/`Write`) and `Stop` hook
entries into `settings.json` using the resolved absolute path to the
installed binary — idempotent, safe to rerun, and it won't clobber other
hooks already configured there.

By default `install` also writes a short steering block (about 12 lines)
between `<!-- kibitzer-steering-start -->` and `<!-- kibitzer-steering-end -->`
markers in the agent instruction file, so agents and subagents that never see
MCP guidance still learn to fix real findings, add a `kibitzer:ignore`
comment for acceptable ones, call `report_false_positive` for wrong ones, and
run `kibitzer explain <check>`. The file is `CLAUDE.md` in the project (or
`~/.claude/CLAUDE.md` with `--global`); every existing `CLAUDE.md`,
`AGENTS.md` and `GEMINI.md` there is updated, and `CLAUDE.md` is created if
none exists. Re-running replaces only the fenced block, never text outside the
markers, and refuses to edit a file whose markers are half-written.
`kibitzer uninstall` removes the block (and deletes a file the removal leaves
empty) along with the hooks. There is no config key: the opt-out is
`--no-steering`, and a block you delete by hand stays deleted until the next
`install`.

Whether the block changes agent behavior (fix vs. ignore vs. report) is
unmeasured; see `docs/roadmap.md` theme T3. Method for the replay once
transcripts with and without the block exist: run `kibitzer check backtest`
over both sets and compare, per finding, whether the next edit fixes it,
adds a `kibitzer:ignore`, or calls `report_false_positive`.

## 4. The daemon (optional, auto-starts itself)

Repeat invocations (one per edit, via the hook) re-parse and re-check from
scratch unless a daemon is caching results. `kibitzer hook` auto-spawns one
in the background the first time it finds none reachable, so there's no
manual step — later hook calls in the same session just find it already
running. Manage it directly if you want:

```bash
kibitzer daemon start   # runs in the foreground — background it yourself
                         # ('&', a systemd unit, a launchd agent)
kibitzer daemon status  # "daemon is running" / "no daemon running" / "daemon not responding (pid N)"
kibitzer daemon stop
```

## 5. Verify it's actually firing

Don't trust a text grep for `"kibitzer"` in Claude Code's session
transcripts — it matches source code and conversation, not just real hook
runs. See `docs/checking-invocations.md` for the recipe that filters on
the structured `hook_success`/`hook_blocking_error` attachment types
instead.
