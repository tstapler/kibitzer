# kibitzer

Advisory, diff-aware code/doc quality checks for AI agents, CI, and local dev.

## Default check catalog

`config::default_checks()` (`src/config.rs`) runs everywhere by default,
pylint-style — no `.kibitzer/inspect.json` required. This is the standard: a
new native per-file checker that doesn't need repo-specific setup (an
architecture model, a `command` a project must supply) goes in
`default_checks()` as part of landing it, not as a follow-up someone has to
remember. `comment-quality-<lang>` (`docs/comment-quality.md`) is wired in
this way, alongside `syntax-rules-<lang>` (`docs/syntax-rules.md`),
`markdown-link-integrity`, `api-compat-<lang>` (`docs/api-compat-check.md`), `primitive-obsession`, `duplicate-code`,
`duplicate-code-cross-file`, `introduce-special-case`
(`docs/introduce-special-case-false-positives.md`), `parameter-object` (`docs/parameter-object-false-positives.md`), `go-type-switch-clustering` (`docs/go-type-switch-clustering-false-positives.md`), `remove-middle-man-rust` (`docs/remove-middle-man-false-positives.md`), `isp-fat-interface-rust` (`docs/isp-fat-interface-false-positives.md`), `file-complexity`, `feature-envy-rust` (`docs/feature-envy-false-positives.md`), `bulk-fetch-linear-scan-rust` (`docs/bulk-fetch-linear-scan-rust-false-positives.md`), `sentinel-return-rust` (`docs/sentinel-return-rust-false-positives.md`), `god-class` (default entry is scoped to `**/*.rs`; the Go arm's findings are anchored to `.go` files so they stay opt-in via `kibitzer check enable god-class` in a repo with `.go` files, `docs/god-class-false-positives.md`), `inline-ignore` (reports
malformed `kibitzer:ignore` directives; the directives themselves are applied to
every checker's findings, see `docs/suppressing-checks.md`), the Go-specific
`single-call-site-delegation-rust` (`docs/single-call-site-delegation-false-positives.md#rust`), the Go-specific
`go-blank-imports`/`go-ignored-error`/`go-error-context`, `test-no-assertion-go` (`docs/test-no-assertion-promotion.md`; the Python, Kotlin and Rust arms stay opt-in on the same per-language evidence rule), `java-error-context` (`docs/java-error-context-false-positives.md`; `java-ignored-error`, `java-swallowed-interrupt` and `java-lost-exception-cause` are opt-in, see their `docs/java-*-false-positives.md`), and the type-hierarchy
checks `remove-subclass`/`extract-superclass`/`collapse-hierarchy` and
`push-down-method`/`push-down-field`/`pull-up-method`/`pull-up-constructor-body`/`pull-up-field`
(`docs/hierarchy-cleanup-checks.md` and each `docs/<name>-false-positives.md`, including their measured false-positive rates), and the mechanical
markdown-prose checks `repetitive-sentence-structure`/`missing-paragraph-break`
(see `docs/prose-checks.md`, which also covers five backtested-but-opt-in
prose checks and how to wire in Vale for configurable, project-specific
style rules). A local `.kibitzer/inspect.json` overlays the defaults rather
than replacing them — see `docs/suppressing-checks.md` for how a repo
disables or scopes one. A separately installed checker (`kibitzer plugin
install|list|remove|status`) is chained in alongside these defaults the
same way — see `docs/plugins.md`.
`testdata/comment-quality-corpus/` holds a hand-labeled how/why/ambiguous
comment corpus for training/testing/tuning a future comment-quality
classifier — see its README for provenance and known limitations.

## Work without a config file

Almost every tool and check must work with no `.kibitzer/inspect.json`. A config
is for tuning or opting out (for example `"allow_write_tools": false`, `disabled`,
`scope`), never a prerequisite for a feature to function. A new capability ships on
by default and gets an opt-out key; it does not get an opt-in key.

## Backtest every functional change

Any change to what kibitzer does — a new or modified checker, a metric or counting
semantics (e.g. `fan_in_out`), thresholds, parsing/model-building, or a change to which
files or edits a check sees — needs a backtest before it lands, not just unit tests. Pure
docs, comment, or test-only changes are exempt. Record what you ran and the before/after
numbers in the PR or the relevant `docs/` page; a changed result you can't explain is a
blocker. For a change to existing behavior, compare against the pre-change build
(`scripts/fan-in-out-backtest.sh` is the model: baseline worktree vs. head, same corpus).
The two tools below are the means; for a new checker the full procedure follows.

## Writing a new check

Before landing a new native checker (or a meaningful change to an existing one's
rules/thresholds), backtest it, not just unit-test it — a check that only ever ran
against its own test fixtures hasn't been checked for real-world noise. Two
complementary tools, both required, not either/or:

- `kibitzer check backtest <name>` (`docs/backtesting.md`) replays real historical
  edits from Claude Code session transcripts (`~/.claude/projects/*/*.jsonl`) — answers
  "does it fire on the edits it's meant to catch, and how often does it fire on ones it
  shouldn't."
- The real-world repo corpus (`docs/backtest-repos.md`): a fixed set of large,
  well-regarded public codebases (`kubernetes/kubernetes`, `apache/cassandra`,
  `servo/servo`, `BurntSushi/ripgrep`, `denoland/deno`, `microsoft/vscode`) plus
  `stapler-squad`, cloned via `scripts/clone-backtest-repos.sh`. Run the new checker
  against the whole tree (`kibitzer run <repo>` or `kibitzer check native <name> <file>`
  piped from `find`) to see how it behaves at a scale and style diversity no hand-built
  fixture set can approximate. Use `scripts/backtest-triage.py`
  (`docs/backtest-triage/README.md`) to track true/false-positive triage across repeated
  runs instead of re-reading raw output every time.

A checker that hasn't been run against this corpus at least once isn't done — see
`docs/check-ideas.md` for the "confirmed transcript occurrence" bar new check ideas are
already held to; the public-code corpus is the same discipline applied on the output
side (does it fire cleanly at scale) rather than the input side (is there evidence this
problem happens).

## Cutting a release

Release automation is `cargo-dist` (`.github/workflows/release.yml`, autogenerated —
don't hand-edit it; regenerate with `dist init` / `dist generate` if it needs to change).
It triggers only on a pushed version tag, not on merge to `master`.

1. Merge the feature/fix PR to `master` first. Releases bundle whatever's on `master`
   at tag time — don't tag mid-PR.
2. Bump the version in `Cargo.toml` (`[package].version`), then run `cargo build` so
   `Cargo.lock`'s matching entry updates too. Commit both files together, push to `master`.
3. Tag and push: `git tag vX.Y.Z && git push origin vX.Y.Z`. This is what fires the
   `Release` workflow — a commit alone does nothing.
4. Watch it: `gh run list --workflow=release.yml --limit 1`, then
   `gh run view <id> --json status,conclusion,jobs`. Expect `plan`,
   `build-local-artifacts` (per target), `build-global-artifacts`, `host`,
   `publish-homebrew-formula`, `announce` — all `success`. On a plain PR push (no tag),
   only `plan`/`test` run and the rest correctly show `skipped`; don't mistake that for
   a broken pipeline.
5. Confirm the Homebrew tap actually updated — CI reporting `success` isn't proof by
   itself: `gh api repos/tstapler/homebrew-tap/contents/Formula/kibitzer.rb --jq '.content' | base64 -d | grep version`.
6. Upgrade your local install for real, don't hand-patch the Cellar binary:
   `brew upgrade kibitzer` (add `HOMEBREW_NO_AUTO_UPDATE=1` if `brew update`'s full
   index refresh is slow and you just need this one formula). Verify with
   `brew list --versions kibitzer` and `kibitzer --help`.

No changelog file is maintained yet — the GitHub Release body is auto-generated by
cargo-dist from commit history since the last tag.
