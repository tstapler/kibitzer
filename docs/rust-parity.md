# Rust check parity

Last verified: 2026-12-24

Which kibitzer checks serve a Rust project, which do not apply to Rust and why, and which are
planned. The tables are generated from `src/rust_parity.rs`, and `cargo test rust_parity` fails
if this page drifts from them or if a registered check has no row.

> There are no `Planned` rows left; a future one cites its own open issue. The umbrella
> [#184](https://github.com/tstapler/kibitzer/issues/184) is closed.

## What you get by default

A Rust project gets these checks with no configuration, because their scope includes `**/*.rs`:

- `rust-file-size`: flags a file over the size threshold.
- `syntax-rules-rust`: the shared syntax rules (long function, deep nesting, `replace-magic-literal`, and so on).
- `comment-quality-rust`: comments that restate code, marketing language, commented-out code.
- `duplicate-code` and `duplicate-code-cross-file`: repeated function bodies, in one file or across files.
- `inline-ignore`: malformed or unknown `kibitzer:ignore` directives.
- `file-complexity-rust` and `rust-ignored-error`: the Rust ports of the Go checks of the same family.
- `isp-fat-interface-rust`: a trait with many required methods whose callers each use only a few ([why it is default](isp-fat-interface-false-positives.md)).
- `go-encapsulate-variable`: a plain-`pub` field assigned from another file (module) through a parameter, for a struct that has its own inherent (non-trait) `&mut self` methods; `Drop`/`Iterator` impls do not count.
- `single-call-site-delegation-rust`: a private function or method whose whole body forwards to one call and that has exactly one call site (`docs/single-call-site-delegation-false-positives.md`).
- `api-compat-rust`: breaking changes to public Rust API between a file's base and edited version.
- `feature-envy-rust`: a method that reads another struct's fields far more than its own (whole-repo, batch run; see [feature-envy-false-positives](feature-envy-false-positives.md)).
- `god-class`: a struct whose inherent methods together exceed WMC 47, ATFD 5 and TCC 0.33
  (`docs/god-class-false-positives.md`). Whole-repo, batch run; the default is scoped to `**/*.rs`,
  so the Go arm of the same name (anchored to `.go` files) stays opt-in.
- `bulk-fetch-linear-scan-rust`: a `list*`/`get_all*`/`fetch_all*` result searched with `.find`/`.position` (or a returning `for` loop) for one parameter match ([false-positive record](bulk-fetch-linear-scan-rust-false-positives.md)).
- `sentinel-return-rust`: an explicit `return None`/`return Err(..)` that hand-propagates a failure in a function that also uses `?` ([false-positive record](sentinel-return-rust-false-positives.md)).
- `remove-middle-man-rust`: a type whose inherent methods nearly all forward to one field
  (`docs/remove-middle-man-false-positives.md`). It is a whole-repo check, so it runs in batch
  mode, not per edit; turn it off with `kibitzer check disable remove-middle-man-rust`.

<a id="opt-in"></a>

## Opt-in checks and how to enable them

An opt-in check is registered and works on Rust, but is off until you add it to
`.kibitzer/inspect.json`. A per-file check such as `duplicate-code-fuzzy` is enabled like this
(see `docs/suppressing-checks.md` for the full config model):

```json
{
  "checks": [
    {
      "name": "duplicate-code-fuzzy",
      "checker": "duplicate-code-fuzzy",
      "severity": "advisory",
      "scope": ["**/*.rs"]
    }
  ]
}
```

`list_callers` and `list_callees` are opt-in in a different way: they need a precomputed SCIP
index, listed under `architecture.scip`. See [scip-overlay.md](scip-overlay.md).

Why off by default: an opt-in check is either structural (it needs your architecture
config to say anything) or still being measured for false positives on real Rust code
(ADR-006); a check graduates to the defaults once its measured false-positive rate allows it.

The structural opt-in checks are whole-repo checks and use `architecture_checker` instead of
`checker`. `layering`, `component-deps`, `content-rules` and `naming-rules` also need an `architecture`
section that names your components or rules. Each snippet below is generated from the check
registry and compared with this page by a test, so it cannot drift:

#### `duplicate-code-fuzzy`

```json
{
  "checks": [
    {
      "name": "duplicate-code-fuzzy",
      "checker": "duplicate-code-fuzzy",
      "severity": "advisory",
      "scope": [
        "**/*.rs"
      ]
    }
  ]
}
```

#### `split-loop-rust`

```json
{
  "checks": [
    {
      "name": "split-loop-rust",
      "checker": "split-loop-rust",
      "severity": "advisory",
      "scope": [
        "**/*.rs"
      ]
    }
  ]
}
```

#### `primitive-obsession-rust`

```json
{
  "checks": [
    {
      "name": "primitive-obsession-rust",
      "checker": "primitive-obsession-rust",
      "severity": "advisory",
      "scope": [
        "**/*.rs"
      ]
    }
  ]
}
```

#### `rust-error-context`

```json
{
  "checks": [
    {
      "name": "rust-error-context",
      "checker": "rust-error-context",
      "severity": "advisory",
      "scope": [
        "**/*.rs"
      ]
    }
  ]
}
```

#### `test-no-assertion-rust`

```json
{
  "checks": [
    {
      "name": "test-no-assertion-rust",
      "checker": "test-no-assertion-rust",
      "severity": "advisory",
      "scope": [
        "**/*.rs"
      ]
    }
  ]
}
```

#### `lost-error-cause-rust`

```json
{
  "checks": [
    {
      "name": "lost-error-cause-rust",
      "checker": "lost-error-cause-rust",
      "severity": "advisory",
      "scope": [
        "**/*.rs"
      ]
    }
  ]
}
```

#### `package-size-rust`

```json
{
  "checks": [
    {
      "name": "package-size-rust",
      "architecture_checker": "package-size-rust",
      "severity": "advisory"
    }
  ]
}
```

#### `table-driven-test-candidate-rust`

```json
{
  "checks": [
    {
      "name": "table-driven-test-candidate-rust",
      "checker": "table-driven-test-candidate-rust",
      "severity": "advisory",
      "scope": [
        "**/*.rs"
      ]
    }
  ]
}
```

#### `import-cycles`

```json
{
  "checks": [
    {
      "name": "import-cycles",
      "architecture_checker": "import-cycles",
      "severity": "advisory"
    }
  ]
}
```

#### `instability`

```json
{
  "checks": [
    {
      "name": "instability",
      "architecture_checker": "instability",
      "severity": "advisory"
    }
  ]
}
```

#### `layering`

```json
{
  "checks": [
    {
      "name": "layering",
      "architecture_checker": "layering",
      "severity": "advisory"
    }
  ]
}
```

Set `architecture.layers` to module names ordered high to low (for example `["ui", "db"]`);
a module may import only later layers. Rust modules match by `::` segment.

#### `coupling`

```json
{
  "checks": [
    {
      "name": "coupling",
      "architecture_checker": "coupling",
      "severity": "advisory"
    }
  ]
}
```

#### `component-deps`

```json
{
  "checks": [
    {
      "name": "component-deps",
      "architecture_checker": "component-deps",
      "severity": "advisory"
    }
  ]
}
```

#### `dip-concrete-coupling`

```json
{
  "checks": [
    {
      "name": "dip-concrete-coupling",
      "architecture_checker": "dip-concrete-coupling",
      "severity": "advisory"
    }
  ]
}
```

#### `content-rules`

```json
{
  "checks": [
    {
      "name": "content-rules",
      "architecture_checker": "content-rules",
      "severity": "advisory"
    }
  ]
}
```

#### `naming-rules`

```json
{
  "checks": [
    {
      "name": "naming-rules",
      "architecture_checker": "naming-rules",
      "severity": "advisory"
    }
  ]
}
```

#### `extract-superclass-rust`

```json
{
  "checks": [
    {
      "name": "extract-superclass-rust",
      "architecture_checker": "extract-superclass-rust",
      "severity": "advisory"
    }
  ]
}
```

#### `parameter-object-rust`

```json
{
  "checks": [
    {
      "name": "parameter-object-rust",
      "architecture_checker": "parameter-object-rust",
      "severity": "advisory"
    }
  ]
}
```

#### `pull-up-method-rust`

```json
{
  "checks": [
    {
      "name": "pull-up-method-rust",
      "architecture_checker": "pull-up-method-rust",
      "severity": "advisory"
    }
  ]
}
```

## Where the notes appear

The `note:` and `warning:` lines travel on the same channel as the findings on every path:
standard output for `kibitzer run` and the MCP `run_checks` text, the `additionalContext` of
the hook payload for advisory findings, and standard error before exit code 2 for blocking
findings. Machine-readable output carries the counts as a `rust_coverage` object and never a
bare `note:` line; `kibitzer check list --language rust --json` prints one object per check
with a `status` keyword (never the label text). Set `notes` to `off`, `summary` or `full` in
`.kibitzer/inspect.json`, or pass `--notes`.

The one-line `note:` summary reports only what a Rust author can act on: the count of checks that
ran and their findings (check names appear only when the line fits `MAX_NOTE_CHARS`, 320),
opt-in checks available to enable, checks newly on by default, and a pointer to
`kibitzer check list --language rust` for the full status list. A separate `hint:` line carries the
false-positive pointer (ignore one site with `kibitzer:ignore`, or report a general error at an
absolute URL, since a repo-relative path does not resolve for a Homebrew install); it prints only
when the run has Rust findings. Real output from `kibitzer 0.1.35` on a copy of ripgrep
`crates/core/main.rs` (2026-12-26; 231 characters for the `note:` line):

```text
note: Rust: 18 checks ran on 1 file, 15 findings; 19 opt-in checks available but off (enable: kibitzer check enable <name>); new default in v0.1.34: 6; new default in v0.1.35: 3; all Rust checks: kibitzer check list --language rust
hint: finding wrong? one-off or accepted: add kibitzer:ignore <rule> -- <why> above the line; a check that is wrong in general: report it (https://github.com/tstapler/kibitzer/blob/master/docs/reporting-false-positives.md)
```

"N opt-in checks available but off" is a count of checks you
could turn on, not findings; an opt-in row is an
architecture check or a per-file check such as `duplicate-code-fuzzy`.
Once you enable an opt-in check, it is listed as `enabled opt-in: <name> (<outcome>)`, where the
outcome is `ran, N findings` (it ran and found N), or `did not run: <reason>` (for example
`no layers declared; declare architecture.layers in .kibitzer/inspect.json, see <url>` for
`layering`, which has nothing to check until `architecture.layers` is set, or `single-file mode`
when run on one file). The same next step applies to `component-deps`
(`architecture.components`), `content-rules` (`architecture.content_rules`) and `naming-rules`
(`architecture.naming_rules`). A check that ran with
`0 findings` looked at your code and found nothing; it is not silently off. The "not built yet" and "not applicable" counts
are left out of that line; `kibitzer check list --language rust` still lists every check with
its status. A check configured under its registry name (for example `package-size`, the
checker behind the default `go-package-size`) is classified as that default check rather than
counted as unclassified.

### Measured cost of the notes

Measured 2026-12-20 with `hyperfine -N --warmup 5 --runs 60` on a release build of `238b217`
(a 2-file Rust repo copied from ripgrep `crates/core`, default config; wall time of the whole
process, so process start is included):

| Command | Mean wall time |
|---|---|
| `kibitzer check list --language rust` | 2.3 ms (1.9 to 3.0) |
| `kibitzer check list` (all checks) | 20.0 ms (18.3 to 61.8) |
| `kibitzer explain rust` | 1.7 ms (100-run loop, not hyperfine) |
| `kibitzer run --notes off .` | 123.2 ms (+/- 8.1) |
| `kibitzer run --notes summary .` (default) | 124.2 ms (+/- 8.4) |
| `kibitzer run --notes full .` | 126.6 ms (+/- 10.4) |

The summary note costs about 1 ms and the full note about 3 ms on a 123 ms run, both inside the run-to-run
spread, so the note formatting is not measurable against the checks themselves at this size. The cost
was not measured on a large repo.

<a id="suppress"></a>

## Notes wording

The `note:` line is checked with fresh readers, each shown one real line and asked what it
means and what to do next. The wording lives in `src/rust_parity/coverage.rs`. The formal gate
(Task 1.9f) needed an owner read as well; no owner decision on the wording is recorded.

- Round 1 (3 readers): P1 and P2 passed, P3 0 of 3, P4 half. Caused: naming the checks that
  ran, spelling out "available but off" so the opt-in count is not read as findings, a
  per-check outcome for enabled opt-in checks, a false-positive pointer, and singular "file".
- Round 2 (3 readers): all three passed the pass rule, P3 3 of 3, P4 half. Caused: a next step
  on an idle opt-in check (config key plus doc URL), a `kibitzer:ignore` hint plus an absolute
  URL instead of a repo-relative path, `all Rust checks:` in place of `details:`, and the
  opt-in count naming its classes. The line limit rose from 400 to 700 characters because the
  next-step and URL text push a line with one idle opt-in check to about 690.
- Round 2 passed, but the line was too long: 495 characters by default and 691 with one idle
  opt-in check, printed on every explicit run. That defeats the one low-noise line the policy
  asks for, so the wording was restructured rather than the limit raised again.
- Restructure: the `note:` line keeps the counts, at most two check names then `+N more`, the
  opt-in-off count with its enable command, and `all Rust checks:`; an enabled opt-in check
  shows only `layering (did not run: no layers declared)`. The next step and the false-positive
  route moved to separate `hint:` lines that print only when they apply: one per run naming the
  `architecture.*` key for each idle enabled check, and one when the run has Rust findings
  (report a general error; per-site `kibitzer:ignore` is already taught by the `[kibitzer]`
  footer). The limit was 310 characters at this point (measured 246 by default, 306 with one idle
  check). The JSON form carries the same hints under `hints`.
- A reader's "9 findings vs 10 printed lines" was checked: the 10 lines are 9 findings plus the
  one-line `kibitzer:ignore` hint, so the count matches the finding entries.

- Round 3 (3 readers, restructured layout): all three passed the pass rule, P3 3 of 3, P4 2 of
  3 clean. Shared confusions: the `(architecture, duplicate-code)` list read as a partial list
  of check names (so `duplicate-code`, which is on, looked off); `+4 more` hid which checks
  ran; `enabled opt-in: layering (did not run: ...)` read as contradictory; "report a general
  error" did not say when to use it versus `kibitzer:ignore`.
- Round 3 changes: the opt-in count is back to `9 opt-in checks available but off (enable:
  ...)`; the note names the checks that produced findings first, then `+N more ran with no
  findings` (counts only if the line cannot fit); an idle enabled check reads `enabled but
  idle: layering (no layers declared)` with the hint line carrying the config key (the JSON
  outcome status for it is unchanged); the false-positive hint says `one-off or accepted:
  add kibitzer:ignore <rule> -- <why> above the line; a check that is wrong in general: report
  it (<url>)`, printed only when the run has Rust findings; `kibitzer check list --language
  rust` ends with a one-line `Planned` / `Planned-unapproved` legend when it shows such rows.
  The limit is 320 characters (measured 246 by default, 295 with an idle check).
- The hint carries `kibitzer:ignore` itself because the `[kibitzer] to dismiss...` footer needs
  an ignorable finding: `kibitzer run`, the hook and MCP `run_checks` each print it only when
  a failure has an inline anchor, so a Rust run with findings from a non-ignorable check would
  otherwise carry no `kibitzer:ignore` pointer.

- Round 4 (3 fresh readers, wording after the round 3 changes): all three passed P1-P4. This
  is the last round run.

What has been run:

- Run: rounds 1 to 4, each with fresh agents shown the real formatter output; round 4 passed
  P1-P4 for all three readers. The gate needs four reviewers, three fresh agents and the owner.
- Owner: no owner read or decision on P1-P4 is recorded. The literal-string pin tests (`summary_wording_should_MatchPinnedText_When_ConstantsRead`,
  `doc_legend_should_EqualLabelConstants_When_Rendered`, both in `src/rust_parity/wording_pins.rs`) make a
  wording change edit the constant and its pin together.
- Dependencies of the gate script: built are Tasks 1.8b, 1.8c, 1.8e, 1.8f, 1.8g, 1.9c, 1.9e
  and 1.9g, plus the [Walkthrough](#walkthrough) the gate's end-to-end script follows.
- Reader material is rebuilt from the current binary on demand (ripgrep `crates/core/main.rs`,
  default and layering-enabled config, `kibitzer check list --language rust`, `kibitzer explain rust`);
  keep it complete, since an earlier truncated copy misled readers.

Output on `kibitzer 0.1.35` (checked 2026-12-26 on a copy of ripgrep `crates/core/main.rs`): the
default `note:` line is 231 characters and 250 with `rust-error-context` enabled, and in that
second run the line prints `enabled opt-in: 1` without the check name. A line over `MAX_NOTE_CHARS`
(320) drops detail in the order of `DETAIL_LEVELS` in `src/rust_coverage.rs`, enabled opt-in names
first; why the name is absent at 250 characters was not investigated. Earlier figures in these
round notes (246, 295, 306) were measured on earlier builds and are not current.

## How to suppress

- One finding: write a `kibitzer:ignore <rule> -- <why>` comment at the flagged line.
- A whole check: add its name to `disabled` in `.kibitzer/inspect.json`.
- A path: exclude it in the check's `scope` with a `!glob` entry.

All three are described in `docs/suppressing-checks.md`. If a check is wrong in general, not
just at one site, report it with `report_false_positive` (`docs/reporting-false-positives.md`)
instead of suppressing it.

`kibitzer explain <check>` prints a check's Rust status, enable snippet, suppress routes and
false-positive doc offline; `kibitzer explain rust` prints the overview of labels and counts.

Which to use: `kibitzer:ignore` when this one site is acceptable; `report_false_positive` when
the check is wrong in general (the report feeds the false-positive docs and does not silence
anything); `disabled` only when you never want the check.

Whole-repo model checks cannot take `kibitzer:ignore` (a comment is reported as an unknown
rule). The Rust opt-ins `parameter-object-rust`, `pull-up-method-rust` and
`extract-superclass-rust` have their own names, so `kibitzer check disable <name>` turns off the
Rust side alone. `god-class` keeps one name for every language and is on by default only for
Rust: `kibitzer check disable god-class` turns it off, and a `scope` entry such as `"!**/*.rs"`
skips Rust (findings in excluded files are dropped). Details in `docs/suppressing-checks.md`, "Whole-repo
model checks and `scope`".

## Walkthrough

One finding, from first sight to a decision. The commands were run on a one-file crate whose
function nests six `if`s.

1. **Run.** `kibitzer run .` prints the finding, the `note:` line and a `hint:` line:

   ```text
   [advisory] ./src/lib.rs — syntax-rules-rust: ./src/lib.rs:1: [deep-nesting] body nests 6 levels deep (over 4) — ...
   note: Rust: 14 checks ran on 1 file (syntax-rules-rust, +13 more ran with no findings), 1 findings; 9 opt-in checks available but off (enable: kibitzer check enable <name>); all Rust checks: kibitzer check list --language rust
   ```

   Zero findings means the checks that ran found nothing, not that the code is free of design smells.

2. **See what was and was not checked.** `kibitzer check list --language rust` prints a status per
   check ([Status legend](#status-legend)). `kibitzer explain rust` explains the counts.
3. **Read about the check.** `kibitzer explain syntax-rules-rust` shows its status and how to suppress it.
4. **Fix it, or decide.**
   - This site is acceptable: add `// kibitzer:ignore deep-nesting -- <why>` above the flagged
     line. The next run reports `1 finding suppressed inline`.
   - The check is wrong in general: report it (`docs/reporting-false-positives.md`).
   - This repo never wants it: `kibitzer check disable syntax-rules-rust` (`--dry-run` previews the edit).
5. **Get more coverage.** `kibitzer check enable <name>` turns on a check listed as
   `Opt-in (off by default)`, for example `layering`.

## Status legend

The closed label set used by this page and, from Story 1.8, by `list_checks`, `kibitzer check list`.

| Label | Meaning |
|---|---|
| `Supported` | On by default and fires on Rust. |
| `Supported (opt-in, enabled)` | Opt-in and enabled in this repo's config. In the `note:` line it reads `enabled opt-in: <name> (ran, N findings)` or `(did not run: <reason>)`, or `enabled but idle: <name> (<why>)` when its config is empty. |
| `Opt-in (off by default)` | Works on Rust; add it to your config to turn it on. |
| `Disabled (by config)` | Turned off by `disabled` in this repo's config. |
| `Not applicable for Rust` | No Rust equivalent; the reason is given. |
| `Planned` | Work is tracked in the linked issue. |
| `Planned-unapproved` | Planned, but the owner has not approved the work yet. |
| `Unmapped (no Rust parity record)` | A plugin or `command` check with no parity row. |

After the label, one detail form may follow and then the suffixes, always in this order. A test
compares this table with the constants in `src/rust_parity/coverage.rs`.

| Kind | Form |
|---|---|
| Detail | `(reason: <why>)` |
| Detail | `(see #<issue>)` |
| Detail | `(alias of <name>)` |
| Detail | `(alias of <name>, sibling unaffected)` |
| Suffix | `(new default in vX.Y.Z)` |
| Suffix | `(not run: <reason>)` |
| Suffix | `(enable: <command>)` |

## Contents

- [Default checks](#default-checks)
- [Non-default checks](#non-default-checks)
- [Features](#features)
- [Mapping table](#mapping-table)
- [type_edges consumer audit](#type_edges-consumer-audit)
- [field_accesses consumer audit](#field_accesses-consumer-audit)
- [What changed](#what-changed)

## Default checks

One row per entry in `default_checks()`. The last column is "no" for a `Planned-unapproved` row
that still needs the owner's approval.

| Check | Status | Detail | Owner approval |
|---|---|---|---|
| `inline-ignore` | Supported |  | n/a |
| `markdown-link-integrity` | Not applicable for Rust | (reason: Checks Markdown documentation rather than source code, so there is no Rust-specific version.) | n/a |
| `primitive-obsession` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `file-complexity` | Supported |  | n/a |
| `duplicate-code` | Supported |  | n/a |
| `duplicate-code-cross-file` | Supported |  | n/a |
| `remove-subclass` | Not applicable for Rust | (reason: Rust has no class inheritance; traits cannot carry fields or constructors, so there is no hierarchy to refactor.) | n/a |
| `extract-superclass` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `collapse-hierarchy` | Not applicable for Rust | (reason: Rust has no class inheritance; traits cannot carry fields or constructors, so there is no hierarchy to refactor.) | n/a |
| `push-down-method` | Not applicable for Rust | (reason: Trait methods cannot be pushed down into implementors the way class methods move to subclasses.) | n/a |
| `push-down-field` | Not applicable for Rust | (reason: Rust has no class inheritance; traits cannot carry fields or constructors, so there is no hierarchy to refactor.) | n/a |
| `pull-up-method` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `pull-up-constructor-body` | Not applicable for Rust | (reason: Rust has no class inheritance; traits cannot carry fields or constructors, so there is no hierarchy to refactor.) | n/a |
| `pull-up-field` | Not applicable for Rust | (reason: Rust has no class inheritance; traits cannot carry fields or constructors, so there is no hierarchy to refactor.) | n/a |
| `go-blank-imports` | Not applicable for Rust | (reason: Rust has no blank-import pitfall; `use x as _` is the required form for trait-only imports.) | n/a |
| `go-ignored-error` | Supported |  | n/a |
| `go-error-context` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `go-type-switch-density` | Not applicable for Rust | (reason: Rust `match` is exhaustive, so the compiler already reports a missing variant instead of a density check.) | n/a |
| `introduce-special-case` | Not applicable for Rust | (reason: Rust `Option` and `Result` combinators already are the special-case object this check suggests.) | n/a |
| `go-encapsulate-collection` | Not applicable for Rust | (reason: The borrow checker already stops callers mutating a collection field they only hold by shared reference.) | n/a |
| `go-encapsulate-variable` | Supported |  | n/a |
| `go-type-switch-clustering` | Not applicable for Rust | (reason: Rust `match` is exhaustive, so the compiler already reports a missing variant instead of a clustering check.) | n/a |
| `go-bulk-fetch-linear-scan` | Supported |  | n/a |
| `go-table-driven-test-candidate` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `java-ignored-error` | Supported |  | n/a |
| `typescript-ignored-error` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `rust-ignored-error`.) | n/a |
| `javascript-ignored-error` | Not applicable for Rust | (reason: Applies to JavaScript files only; Rust files use `rust-ignored-error`.) | n/a |
| `python-ignored-error` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `rust-ignored-error`.) | n/a |
| `kotlin-ignored-error` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `rust-ignored-error`.) | n/a |
| `typescript-error-context` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `rust-error-context`.) | n/a |
| `javascript-error-context` | Not applicable for Rust | (reason: Applies to JavaScript files only; Rust files use `rust-error-context`.) | n/a |
| `python-error-context` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `rust-error-context`.) | n/a |
| `kotlin-error-context` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `rust-error-context`.) | n/a |
| `java-error-context` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `typescript-lost-exception-cause` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `lost-error-cause-rust`.) | n/a |
| `javascript-lost-exception-cause` | Not applicable for Rust | (reason: Applies to JavaScript files only; Rust files use `lost-error-cause-rust`.) | n/a |
| `python-lost-exception-cause` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `lost-error-cause-rust`.) | n/a |
| `kotlin-lost-exception-cause` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `lost-error-cause-rust`.) | n/a |
| `java-swallowed-interrupt` | Not applicable for Rust | (reason: Rust has no checked thread interruption, so there is no swallowed interrupt to flag.) | n/a |
| `java-lost-exception-cause` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `sentinel-return-java` | Supported |  | n/a |
| `sentinel-return-kotlin` | Supported |  | n/a |
| `sentinel-return-javascript` | Supported |  | n/a |
| `go-file-size` | Not applicable for Rust | (reason: Applies to Go files only; Rust files use `rust-file-size`.) | n/a |
| `go-package-size` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `parameter-object` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `typescript-file-size` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `rust-file-size`.) | n/a |
| `tsx-file-size` | Not applicable for Rust | (reason: Applies to TSX files only; Rust files use `rust-file-size`.) | n/a |
| `javascript-file-size` | Not applicable for Rust | (reason: Applies to JavaScript files only; Rust files use `rust-file-size`.) | n/a |
| `python-file-size` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `rust-file-size`.) | n/a |
| `java-file-size` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `rust-file-size`.) | n/a |
| `kotlin-file-size` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `rust-file-size`.) | n/a |
| `rust-file-size` | Supported |  | n/a |
| `remove-setting-method-rust` | Supported |  | n/a |
| `bash-file-size` | Not applicable for Rust | (reason: Applies to shell scripts only; Rust files use `rust-file-size`.) | n/a |
| `syntax-rules-go` | Not applicable for Rust | (reason: Applies to Go files only; Rust files use `syntax-rules-rust`.) | n/a |
| `syntax-rules-typescript` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `syntax-rules-rust`.) | n/a |
| `syntax-rules-tsx` | Not applicable for Rust | (reason: Applies to TSX files only; Rust files use `syntax-rules-rust`.) | n/a |
| `syntax-rules-javascript` | Not applicable for Rust | (reason: Applies to JavaScript files only; Rust files use `syntax-rules-rust`.) | n/a |
| `syntax-rules-python` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `syntax-rules-rust`.) | n/a |
| `syntax-rules-java` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `syntax-rules-rust`.) | n/a |
| `syntax-rules-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `syntax-rules-rust`.) | n/a |
| `syntax-rules-rust` | Supported |  | n/a |
| `syntax-rules-bash` | Not applicable for Rust | (reason: Applies to shell scripts only; Rust files use `syntax-rules-rust`.) | n/a |
| `comment-quality-go` | Not applicable for Rust | (reason: Applies to Go files only; Rust files use `comment-quality-rust`.) | n/a |
| `comment-quality-typescript` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `comment-quality-rust`.) | n/a |
| `comment-quality-tsx` | Not applicable for Rust | (reason: Applies to TSX files only; Rust files use `comment-quality-rust`.) | n/a |
| `comment-quality-javascript` | Not applicable for Rust | (reason: Applies to JavaScript files only; Rust files use `comment-quality-rust`.) | n/a |
| `comment-quality-python` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `comment-quality-rust`.) | n/a |
| `comment-quality-java` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `comment-quality-rust`.) | n/a |
| `comment-quality-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `comment-quality-rust`.) | n/a |
| `comment-quality-rust` | Supported |  | n/a |
| `comment-quality-bash` | Not applicable for Rust | (reason: Applies to shell scripts only; Rust files use `comment-quality-rust`.) | n/a |
| `repetitive-sentence-structure` | Not applicable for Rust | (reason: Checks Markdown documentation rather than source code, so there is no Rust-specific version.) | n/a |
| `missing-paragraph-break` | Not applicable for Rust | (reason: Checks Markdown documentation rather than source code, so there is no Rust-specific version.) | n/a |
| `claude-skill-frontmatter` | Not applicable for Rust | (reason: Checks Claude Code skill files rather than source code, so there is no Rust-specific version.) | n/a |
| `claude-skill-xref` | Not applicable for Rust | (reason: Checks Claude Code skill files rather than source code, so there is no Rust-specific version.) | n/a |
| `claude-skill-dangling-symlink` | Not applicable for Rust | (reason: Checks Claude Code skill files rather than source code, so there is no Rust-specific version.) | n/a |

## Non-default checks

Registered checks that no default entry runs.

| Check | Status | Detail | Owner approval |
|---|---|---|---|
| `duplicate-code-fuzzy` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `bulk-fetch-linear-scan-rust` | Supported |  | n/a |
| `table-driven-test-candidate-rust` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `package-size-rust` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `lost-error-cause-rust` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `import-cycles` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `instability` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `layering` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `coupling` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `component-deps` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `dip-concrete-coupling` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `content-rules` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `naming-rules` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `lcom` | Not applicable for Rust | (reason: Shared-field cohesion does not separate responsibilities in Rust data types, newtypes, handles and facade structs: 2 of 26 prototype findings on ripgrep, deno and servo were worth acting on.) | n/a |
| `extract-superclass-rust` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `parameter-object-rust` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `pull-up-method-rust` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `isp-fat-interface` | Supported |  | n/a |
| `single-call-site-delegation` | Supported |  | n/a |
| `remove-middle-man` | Supported |  | n/a |
| `remove-setting-method` | Supported |  | n/a |
| `feature-envy` | Supported |  | n/a |
| `unreferenced-private-symbol` | Not applicable for Rust | (reason: The `dead_code` rustc lint already reports unused private items.) | n/a |
| `go-package-focus` | Not applicable for Rust | (reason: Measures Go package build cost, which has no equivalent in Cargo crates and modules.) | n/a |
| `api-compat-java` | Not applicable for Rust | (reason: Checks that language's public API; Rust is covered by `api-compat-rust`.) | n/a |
| `api-compat-kotlin` | Not applicable for Rust | (reason: Checks that language's public API; Rust is covered by `api-compat-rust`.) | n/a |
| `split-loop-go` | Not applicable for Rust | (reason: Applies to Go files only; Rust files use `split-loop-rust`.) | n/a |
| `split-loop-java` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `split-loop-rust`.) | n/a |
| `split-loop-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `split-loop-rust`.) | n/a |
| `split-loop-python` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `split-loop-rust`.) | n/a |
| `remove-middle-man-python` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `remove-middle-man-rust`.) | n/a |
| `remove-middle-man-java` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `remove-middle-man-rust`.) | n/a |
| `remove-middle-man-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `remove-middle-man-rust`.) | n/a |
| `single-call-site-delegation-python` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `single-call-site-delegation-rust`.) | n/a |
| `single-call-site-delegation-java` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `single-call-site-delegation-rust`.) | n/a |
| `single-call-site-delegation-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `single-call-site-delegation-rust`.) | n/a |
| `unreferenced-private-symbol-python` | Not applicable for Rust | (reason: Applies to Python files only; the `dead_code` rustc lint already reports unused private items in Rust.) | n/a |
| `unreferenced-private-symbol-java` | Not applicable for Rust | (reason: Applies to Java files only; the `dead_code` rustc lint already reports unused private items in Rust.) | n/a |
| `unreferenced-private-symbol-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; the `dead_code` rustc lint already reports unused private items in Rust.) | n/a |
| `package-size-typescript` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `package-size-rust`.) | n/a |
| `package-size-javascript` | Not applicable for Rust | (reason: Applies to JavaScript files only; Rust files use `package-size-rust`.) | n/a |
| `package-size-python` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `package-size-rust`.) | n/a |
| `package-size-java` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `package-size-rust`.) | n/a |
| `package-size-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `package-size-rust`.) | n/a |
| `isp-fat-interface-typescript` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `isp-fat-interface-rust`.) | n/a |
| `isp-fat-interface-java` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `isp-fat-interface-rust`.) | n/a |
| `isp-fat-interface-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `isp-fat-interface-rust`.) | n/a |
| `test-no-assertion-go` | Not applicable for Rust | (reason: Applies to Go files only; Rust files use `test-no-assertion-rust`.) | n/a |
| `test-no-assertion-typescript` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `test-no-assertion-rust`.) | n/a |
| `test-no-assertion-javascript` | Not applicable for Rust | (reason: Applies to JavaScript files only; Rust files use `test-no-assertion-rust`.) | n/a |
| `test-no-assertion-java` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `test-no-assertion-rust`.) | n/a |
| `test-no-assertion-python` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `test-no-assertion-rust`.) | n/a |
| `test-no-assertion-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `test-no-assertion-rust`.) | n/a |
| `file-complexity-typescript` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `file-complexity-rust`.) | n/a |
| `file-complexity-javascript` | Not applicable for Rust | (reason: Applies to JavaScript files only; Rust files use `file-complexity-rust`.) | n/a |
| `file-complexity-python` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `file-complexity-rust`.) | n/a |
| `file-complexity-java` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `file-complexity-rust`.) | n/a |
| `file-complexity-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `file-complexity-rust`.) | n/a |
| `bulk-fetch-linear-scan-typescript` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `bulk-fetch-linear-scan-rust`.) | n/a |
| `bulk-fetch-linear-scan-javascript` | Not applicable for Rust | (reason: Applies to JavaScript files only; Rust files use `bulk-fetch-linear-scan-rust`.) | n/a |
| `bulk-fetch-linear-scan-python` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `bulk-fetch-linear-scan-rust`.) | n/a |
| `sentinel-return-typescript` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `sentinel-return-rust`.) | n/a |
| `primitive-obsession-typescript` | Not applicable for Rust | (reason: Applies to TypeScript files only; Rust files use `primitive-obsession-rust`.) | n/a |
| `primitive-obsession-java` | Not applicable for Rust | (reason: Applies to Java files only; Rust files use `primitive-obsession-rust`.) | n/a |
| `primitive-obsession-kotlin` | Not applicable for Rust | (reason: Applies to Kotlin files only; Rust files use `primitive-obsession-rust`.) | n/a |
| `sentinel-return-python` | Not applicable for Rust | (reason: Applies to Python files only; Rust files use `sentinel-return-rust`.) | n/a |
| `sentence-length-uniformity` | Not applicable for Rust | (reason: Checks Markdown documentation rather than source code, so there is no Rust-specific version.) | n/a |
| `hollow-qualifier-phrasing` | Not applicable for Rust | (reason: Checks Markdown documentation rather than source code, so there is no Rust-specific version.) | n/a |
| `filler-phrase-density` | Not applicable for Rust | (reason: Checks Markdown documentation rather than source code, so there is no Rust-specific version.) | n/a |
| `formulaic-ai-openers` | Not applicable for Rust | (reason: Checks Markdown documentation rather than source code, so there is no Rust-specific version.) | n/a |
| `em-dash-overuse` | Not applicable for Rust | (reason: Checks Markdown documentation rather than source code, so there is no Rust-specific version.) | n/a |
| `ai-vocabulary-density` | Not applicable for Rust | (reason: Checks Markdown documentation rather than source code, so there is no Rust-specific version.) | n/a |

## Features

MCP tools and commands that are not checkers. The `unwrap`/`expect` row is Not applicable:
clippy already covers it, and no transcript count has been taken yet (Task 4.1a0 records the
count and date here).

| Check | Status | Detail | Owner approval |
|---|---|---|---|
| `list_supertypes` | Supported |  | n/a |
| `list_subtypes` | Supported |  | n/a |
| `hotspots` | Supported |  | n/a |
| `list_callers` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `list_callees` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `affected` | Supported |  | n/a |
| `split-refactor-ops` | Supported |  | n/a |
| `unwrap-expect-context` | Not applicable for Rust | (reason: Unwrap and expect misuse is already covered by the clippy `unwrap_used` and `expect_used` lints.) | n/a |
| `primitive-obsession-rust` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `file-complexity-rust` | Supported |  | n/a |
| `sentinel-return-rust` | Supported |  | n/a |
| `rust-ignored-error` | Supported |  | n/a |
| `feature-envy-rust` | Supported |  | n/a |
| `remove-middle-man-rust` | Supported |  | n/a |
| `isp-fat-interface-rust` | Supported |  | n/a |
| `single-call-site-delegation-rust` | Supported |  | n/a |
| `god-class` | Supported |  | n/a |
| `rust-error-context` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `split-loop-rust` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `test-no-assertion-rust` | Opt-in (off by default) | (enable: see [opt-in](#opt-in)) | n/a |
| `api-compat-rust` | Supported |  | n/a |
| `api-compat-go` | Not applicable for Rust | (reason: Checks that language's public API; Rust is covered by `api-compat-rust`.) | n/a |
| `api-compat-python` | Not applicable for Rust | (reason: Checks that language's public API; Rust is covered by `api-compat-rust`.) | n/a |
| `api-compat-javascript` | Not applicable for Rust | (reason: Checks that language's public API; Rust is covered by `api-compat-rust`.) | n/a |
| `api-compat-typescript` | Not applicable for Rust | (reason: Checks that language's public API; Rust is covered by `api-compat-rust`.) | n/a |
| `api-compat-tsx` | Not applicable for Rust | (reason: Checks that language's public API; Rust is covered by `api-compat-rust`.) | n/a |
| `go-package-size-hook` | Not applicable for Rust | (reason: Applies to Go packages only; it has no Rust counterpart.) | n/a |

`kibitzer architecture hotspots` scores `.rs` files as revisions x summed cyclomatic complexity.
`kibitzer hotspots <path>` is shorthand for it with the default flags.
On a full ripgrep clone (`3e85c6c`, last 1000 non-merge commits, `--top 3 --exclude-tests`):

```text
score 34080: crates/core/flags/defs.rs (40 revisions x complexity 852)
score 9520: crates/ignore/src/walk.rs (35 revisions x complexity 272)
score 5848: crates/globset/src/lib.rs (34 revisions x complexity 172)
```

`crates/ignore/src/default_types.rs` has the most commits (108) but no functions, so it scores
nothing. A shallow clone has no churn to rank.

`kibitzer architecture affected --base <ref>` is a command, not a per-file check, so it needs no
config and is available by default. For Rust it maps changed files inside a crate directory (`.rs`, `Cargo.toml`, and
fixtures such as `.json`/`.sql` read by `include_str!`) to Cargo crates, closes over reverse dependencies between workspace crates (read from each
`Cargo.toml`, including `[dev-dependencies]`, `[build-dependencies]` and `package = "..."`
renames), and prints one crate name per line, ready for `cargo test -p <crate>`.
Language selection is manifest-based, never guessed from stray source files. `--lang auto` (the
default) detects every language present (Go: a `go.mod` or `go.work`; Rust: a `Cargo.toml` crate,
at any depth), runs each one's analyzer over its own roots (a nested module or crate is a root), and
prints the union, sorted and deduplicated. Go modules and packages come from git's file listing: `.gitignore`d paths, `vendor/`,
`node_modules/` and `testdata/` never count, while `build/`, `dist/`, `target/`, `venv/` and the
other batch-scan skip names do when a `go.mod` tree contains them. Cargo
is stricter about names: a crate under a directory called `build/`, `vendor/`, `out/`, `dist/` or
`testdata/` is a real crate when a workspace lists it in `members` or a kept crate depends on it by
`path`; only unclaimed ones are ignored, and `target/`, `node_modules/` and `.gitignore`d paths never
count. If either analyzer bails out, the merged result is `__ALL__`. The bail-out globs are
per language: `Cargo.lock`, `rust-toolchain(.toml)` and `.cargo/config(.toml)` fire only when Rust is
in scope, `go.mod`, `go.sum`, `go.work`, `go.work.sum`, `vendor.mod` and `vendor.sum` only when Go is in scope, and a `go.mod` or `Cargo.lock` under a
fixture directory (`testdata/`, `vendor/`, `target/`) never fires (`*.proto` fires for both). A `package` clause change bails out only
for a `.go` file the Go analyzer owns, and `--lang rust` never runs the Go analyzer. With no manifest
of either language, loose `.go` files are modelled anyway (GOPATH-style repos), also beside a Rust
crate when the diff touches a `.go` file (a real Go change must not read as the enclosing crate or as
nothing); a Rust crate with untouched stray `.go` files leaves them out. **Mixed-repo contract:** `auto`
prints Go import paths and crate names in one sorted list, so in a repo with both Go and Cargo
manifests an unguarded `go test $(kibitzer architecture affected --base ...)` receives crate names
too: pass `--lang go` for `go test`, `--lang rust` for `cargo test -p`. It bails out with `__ALL__` when a changed file
is a `Cargo.lock`, `rust-toolchain(.toml)`, `.cargo/config(.toml)`, or a manifest declaring
`[workspace]`, and when a workspace crate's manifest was deleted. A `Cargo.toml` nested inside another crate that no workspace lists in `members` (or reaches by `path` dependency) is treated as a test fixture: its files belong to the enclosing crate, and deleting it is not a removed package. The exceptions are standalone crates, which are reported by name rather than dropped: one named in an ancestor workspace's `exclude`, or one with its own `[workspace]` (such as `fuzz/`); deleting one bails out to `__ALL__`. This over-approximates: such a crate is not in the root workspace, so `cargo test -p <name>` from the root cannot build it, and a nested fixture that declares its own `[workspace]` is reported like a real crate. Other over-approximations: a Go-only edit also reports a root Rust crate when the diff touches a non-Rust file under that crate's directory, and a stray `.go` file next to a `go.work`-only root reports the package `.`. A file a crate pulls in from outside its directory with `#[path]`, `include!`, `include_str!` or `include_bytes!` (found by a `git grep` prefilter and a literal scan), or names in `[lib]`/`[[bin]]`/`[[test]]`/`[[example]]`/`[[bench]]` `path` or `build =`, seeds that crate as well as its own directory's crate. A non-Rust file under a crate directory (including a nested Go module under a root-package crate) also seeds that crate. `affected.extra_bail_out_globs` extends
the list. On the last 60 non-merge ripgrep commits (`3fce3b5`), 46 touched Rust or Cargo
files: 22 bailed out (all on `Cargo.lock` or the workspace manifest), and the other 24 matched a
`cargo metadata` reverse-dependency oracle, with `fuzz` (excluded from the workspace, depends on
`globset` by path) as the only difference, in 3 commits (`e7b0f89`, `f55548b`, `068a63e`). Before the
standalone-crate fix, kibitzer did not print `fuzz` in those commits either (the earlier version of
this sentence said it did); it now does, so there kibitzer lists one more crate than the oracle.
Go packages under `testdata/` (and `vendor/`) are never listed for any `--lang` (earlier versions listed
them; `go test ./...` ignores them). An edit under `testdata/` names the package in the directory above it. In a repo whose only Go is a
standalone `testdata/m` module (which `master` printed as `fx`) and with no Rust crate holding it, the same edit prints `__ALL__`:
such a module can only be tested by hand, so an empty set would read as "nothing to run". In a repo with real Go, a
`testdata/` edit with no package above it still prints nothing (listed under Known limits).
Never-empty rules (an empty set reads as "skip the tests" to a `[ -z "$PKGS" ]` guard): a path
changed both in a commit and in the working tree keeps both entries, so a later delete or rename is
not masked; a typechange (file replaced by a symlink) counts as an edit; an unrecognized git status
letter, or any changed path that is not valid UTF-8, prints `__ALL__`; `[patch.*]` and `[replace]`
`path` values claim their crates and add dependency edges to every crate depending on the patched
name; a crate whose `[package] name` cannot be parsed (or whose manifest cannot be read) prints
`__ALL__` when it is touched or when anything else seeds a crate it might depend on; a `.rs` file
that no crate owns (reached through `#[path]` or `[[bin]] path`) and a `clippy.toml`/`.clippy.toml`/`rustfmt.toml`/`.rustfmt.toml`
at a workspace root (or outside every crate) print `__ALL__`. A moved or dirty submodule (a gitlink in
`git diff --raw`, a nested repository, or a `.gitmodules` change) prints `__ALL__` because its crates and packages are
not part of this repo's graph. A changed `.go` file the model cannot attribute (parse error, merge-conflict
markers, `Code generated` header) still seeds its directory's package, from a sibling file or the `go.mod`
import path; with neither, it prints `__ALL__`. `Cargo.toml` is read by a line scan that first joins
multi-line arrays, inline tables and strings, so a multi-line `package` rename is seen; a `name` it cannot read
(escapes, a multi-line string) leaves the crate unnamed and prints `__ALL__`, never a blank line. The `git diff`
that looks for `package` clause changes pins `--src-prefix=a/ --dst-prefix=b/ --no-ext-diff`, so `diff.noprefix`,
`diff.mnemonicPrefix` and external diff drivers do not hide a change, `core.quotepath=false` keeps non-ASCII paths readable, the path is
read from the header by length so `a b/z.go` is not cut at ` b/`, a header it cannot read (a path with a tab or quote) over-approximates
to `__ALL__`, and the path list is batched under the OS argument limit, so a mass change cannot fail the call. Every `git` call goes
through the scrubbed helper (`git_cmd::git_command`), which also drops `GIT_LITERAL_PATHSPECS`, `GIT_GLOB_PATHSPECS`,
`GIT_NOGLOB_PATHSPECS` and `GIT_ICASE_PATHSPECS` (they change what `'*.go'` matches) next to `GIT_DIR`, `GIT_WORK_TREE` and the other
repo-redirecting variables; a git failure after the base resolves prints `__ALL__` instead of exiting 1 with empty output.
The `git grep` prefilter for `include*!`/`path = "..."` runs with `-a`, so a `.gitattributes` `-diff`/`binary` rule on `*.rs` cannot
hide a reference. `include*!` and `#[path]` references are read by a small tokenizer (comments, raw strings, line
continuations, `\u{..}` escapes, `concat!` pieces, `env!("CARGO_MANIFEST_DIR")` as the crate-dir anchor); a reference it cannot
resolve (a `macro_rules!` parameter, an identifier, an unknown `env!`) marks the crate opaque, and any non-Rust change outside that
crate's directory then seeds it. Git runs with colour and pager state forced off, so `color.ui=always` cannot wrap listed paths. With `core.sparseCheckout` on and a tracked
`.go`/`.rs`/manifest file left out of the working tree, it prints `__ALL__` (the graph is built from files on disk, so importers in
excluded directories would be missing). Go: imports of an external test package (`package b_test` in `b/`) now make `b` depend on what
they import; a changed file under `<dir>/testdata/` names the package in `<dir>` and its importers instead of printing an empty set.
Gaps: module granularity inside a crate, `#[cfg]`/feature-gated dependencies (counted as
always on), and path dependencies the lexical path normalisation cannot resolve (for example
through a symlink). `[workspace.dependencies]` renames are modelled.

## Mapping table

The check you know, its Rust name, and whether it is on by default. "same name" means the one
check serves every language.

| Check you know | Rust name | Availability |
|---|---|---|
| `inline-ignore` | same name | default |
| `primitive-obsession` | `primitive-obsession-rust` | opt-in |
| `file-complexity` | `file-complexity-rust` | default |
| `duplicate-code` | same name | default |
| `duplicate-code-cross-file` | same name | default |
| `remove-subclass` | (no Rust equivalent) | not yet available |
| `extract-superclass` | `extract-superclass-rust` | opt-in |
| `collapse-hierarchy` | (no Rust equivalent) | not yet available |
| `push-down-method` | (no Rust equivalent) | not yet available |
| `push-down-field` | (no Rust equivalent) | not yet available |
| `pull-up-method` | `pull-up-method-rust` | opt-in |
| `pull-up-constructor-body` | (no Rust equivalent) | not yet available |
| `pull-up-field` | (no Rust equivalent) | not yet available |
| `go-blank-imports` | (no Rust equivalent) | not yet available |
| `go-ignored-error` | `rust-ignored-error` | default |
| `go-error-context` | `rust-error-context` | opt-in |
| `go-type-switch-density` | (no Rust equivalent) | not yet available |
| `introduce-special-case` | (no Rust equivalent) | not yet available |
| `go-encapsulate-collection` | (no Rust equivalent) | not yet available |
| `go-encapsulate-variable` | same name | default |
| `go-type-switch-clustering` | (no Rust equivalent) | not yet available |
| `go-bulk-fetch-linear-scan` | `bulk-fetch-linear-scan-rust` | default |
| `go-table-driven-test-candidate` | `table-driven-test-candidate-rust` | opt-in |
| `java-ignored-error` | `rust-ignored-error` | default |
| `java-error-context` | `rust-error-context` | opt-in |
| `java-swallowed-interrupt` | (no Rust equivalent) | not yet available |
| `java-lost-exception-cause` | `lost-error-cause-rust` | opt-in |
| `sentinel-return-java` | `sentinel-return-rust` | default |
| `sentinel-return-kotlin` | `sentinel-return-rust` | default |
| `sentinel-return-javascript` | `sentinel-return-rust` | default |
| `go-package-size` | `package-size-rust` | opt-in |
| `parameter-object` | `parameter-object-rust` | opt-in |
| `rust-file-size` | same name | default |
| `remove-setting-method-rust` | same name | default |
| `syntax-rules-rust` | same name | default |
| `comment-quality-rust` | same name | default |
| `duplicate-code-fuzzy` | same name | opt-in |
| `bulk-fetch-linear-scan-rust` | same name | default |
| `table-driven-test-candidate-rust` | same name | opt-in |
| `package-size-rust` | same name | opt-in |
| `lost-error-cause-rust` | same name | opt-in |
| `import-cycles` | same name | opt-in |
| `instability` | same name | opt-in |
| `layering` | same name | opt-in |
| `coupling` | same name | opt-in |
| `component-deps` | same name | opt-in |
| `dip-concrete-coupling` | same name | opt-in |
| `content-rules` | same name | opt-in |
| `naming-rules` | same name | opt-in |
| `lcom` | (no Rust equivalent) | not yet available |
| `extract-superclass-rust` | same name | opt-in |
| `parameter-object-rust` | same name | opt-in |
| `pull-up-method-rust` | same name | opt-in |
| `isp-fat-interface` | `isp-fat-interface-rust` | default |
| `single-call-site-delegation` | `single-call-site-delegation-rust` | default |
| `remove-middle-man` | `remove-middle-man-rust` | default |
| `remove-setting-method` | `remove-setting-method-rust` | default |
| `feature-envy` | `feature-envy-rust` | default |
| `unreferenced-private-symbol` | (no Rust equivalent) | not yet available |
| `go-package-focus` | (no Rust equivalent) | not yet available |
| `primitive-obsession-rust` | same name | opt-in |
| `file-complexity-rust` | same name | default |
| `sentinel-return-rust` | same name | default |
| `rust-ignored-error` | same name | default |
| `feature-envy-rust` | same name | default |
| `remove-middle-man-rust` | same name | default |
| `isp-fat-interface-rust` | same name | default |
| `single-call-site-delegation-rust` | same name | default |
| `god-class` | same name | default |
| `rust-error-context` | same name | opt-in |
| `split-loop-rust` | same name | opt-in |
| `test-no-assertion-rust` | same name | opt-in |
| `api-compat-rust` | same name | default |

## type_edges consumer audit

Rust `impl Trait for Type` produces `Implements` edges and supertraits produce `Extends`
edges between traits. Each consumer of `type_edges` was run against a Rust fixture (traits with
supertraits, two `impl Repo for ...` types that delegate to an inner field) and then read for
what it does with an edge. Statuses: `fires` (Rust output now carries edge data), `inert` (no
change to Rust findings), `needs allow-list` (would begin reporting on Rust; none do).
The test `type_edge_consumers_should_BeUnchanged_When_RustEdgesPresent` runs every
model-based check with and without the edges and requires identical findings.

| Consumer | Status | Note |
|---|---|---|
| `middle_man.rs` | inert | Only suppresses findings for types that implement an interface; Rust has no `is_pure_delegation` yet, so it reports nothing. Re-audit in Task 6.3b. |
| `isp_fat_interface.rs` | inert | Reads no edges and matches Go interface syntax only. |
| `feature_envy.rs` | inert | Reads no edges. |
| `god_class.rs` | inert | Reads no edges. |
| `extract_class.rs` | inert | Reads no edges. |
| `extract_superclass.rs` | inert | Treats related types as non-candidates (suppress-only); the Rust name compares field accesses and reads no edges. |
| `lsp.rs` | inert | Reads no edges. |
| `arch_export.rs` | fires | Serializes the model, so Rust exports now include `type_edges`; Go output is unchanged. |
| `arch_diagram.rs` | inert | Draws package edges, not type edges; Go output is unchanged. |
| `mcp.rs` | fires | `list_supertypes` and `list_subtypes` return the Rust edges. |
| `go_package_focus.rs` | inert | Go-only check (Go package and `_test.go` rules). |
| `split_sim/refs.rs` | inert | Go-only (`.go` file scan). |
| `single_call_site_delegation.rs` | inert | Suppress-only (a type implementing a shared interface is skipped), and Rust has no `is_pure_delegation` or call edges yet. Re-audit in Task 6.3b. |

The five Type-to-Type hierarchy checks (`remove-subclass`, `collapse-hierarchy`,
`push-down-field`, `pull-up-field`, `pull-up-constructor-body`) stay silent on Rust because
`resolved_extends` keeps only edges between `Type` symbols, and Rust traits are `Interface`
symbols. A regression test in `src/hierarchy_checks.rs` pins this.

Recall caveat: a trait is resolved only in the same package or when its bare name is globally
unique, so cross-module traits with colliding names stay unresolved. A scoped trait target such
as `std::fmt::Debug` is kept as an unresolved edge, and an edge whose type is private may be
pruned from the default model. The resolved fraction on real code is measured in Task 5.2a.

## field_accesses consumer audit

The model records Rust `self.<field>` reads and writes (`src/rust_fields.rs`), including those
in macro arguments such as `write!(f, "{}", self.x)`; `#[cfg(test)]` methods and `macro_rules!`
bodies are skipped, and method calls are not accesses. A struct declared in another module than
its `impl` is matched when its name is unique.

| Consumer | Rust effect |
|---|---|
| `god_class.rs` | Fires, through the Rust arm (on by default, scoped to `**/*.rs`). |
| `extract_superclass.rs` | Fires only under `extract-superclass-rust`; `extract-superclass` filters to `.go`. |
| `architecture_checks.rs` (`lcom`) | Inert: filters methods to `.go`. |
| `feature_envy.rs`, `extract_class.rs`, `encapsulate_variable.rs`, `go_package_focus.rs`, `split_sim/sections.rs` | Inert: each selects Go files or packages first. |
| `remove_setting_method.rs` | The Go checker skips `.rs`: Rust has no call edges to vet a setter's callers. `remove-setting-method-rust` (`remove_setting_method/rust.rs`) reads the `.rs` sources itself, not `field_accesses`, and is on by default. |
| `remove_subclass.rs`, `push_down_field.rs` | Inert: they need `Extends` edges between types. |
| `arch_export.rs` | Fires: Rust exports now include `field_accesses`. |

Hand check of the Story 7.3 gate (2026-12-22, author-read, not independent): 29 `self` methods with
bodies sampled from ripgrep and servo (30 drawn, one was a bodiless trait declaration). Of 45 fields
read or written through `self`, 40 were recorded (recall 89%, bar 80%) and nothing extra was
(precision 40/40, bar 90%). The 5 misses are tuple fields (`self.0`, 3) and fields of a foreign type
(`impl .. for euclid::Point2D`, 2), neither of which has a named local struct in the model.

### Rust call edges

The model records Rust call sites (`src/rust_calls.rs`) so `single-call-site-delegation-rust` can
count callers: `f(x)`, `Type::f(x)`, `recv.f(x)`, and `name(` shapes inside macro arguments, `static`
and `const` initializers. Resolution is by name only, the same heuristic Go and TypeScript use
(`EdgeSource::Heuristic`), and a covered `architecture.scip` replaces the heuristic edges of the
files it covers.

| Consumer | Rust effect |
|---|---|
| `single_call_site_delegation.rs` | Fires as `single-call-site-delegation-rust`; the Go/TS check skips `.rs`. |
| `unreferenced_symbols.rs`, `middle_man.rs` | Inert: they gate on `call_graph_supports`, which still excludes Rust. |
| `feature_envy.rs`, `remove_setting_method.rs`, `go_package_focus.rs` | Inert: each selects Go files or skips `.rs`. |
| `push_down_method.rs` | Inert: it needs `Extends` edges, which Rust does not have. |
| `impact.rs`, `list_callers`, `list_callees` | Rust can now return heuristic edges without a SCIP artifact; they are name-resolved, not type-resolved. |

<a id="what-changed"></a>

## What changed

One dated entry per check turned on by default for Rust, newest first.

### 2026-12-24: `god-class` is now on by default for Rust (v0.1.35)

- **What changed**: `god-class` runs on every Rust run, scoped to `**/*.rs`. It flags a struct whose
  inherent methods exceed WMC 47, ATFD 5 and TCC 0.33 together. The Go arm of the same name stays
  opt-in (its findings are anchored to `.go` files, which the default's `**/*.rs` scope drops, also
  in a mixed repo). Enums and fieldless structs are not judged (TCC is 0 by construction for
  them); tuple structs are. It finds types that read many fields of other structs plus a few huge
  state objects, not god classes in general: ATFD silences about 88% of large, low-cohesion types,
  and private or `pub(crate)` methods are invisible.
- **Why**: owner rule 2026-12-24 (the 30-finding bar is waived; the 40% upper bound and the
  independent labeler are not; open-source corpora have had their defects removed in review). Hand-built examples, the corpus triage and the limits of that
  evidence: [god-class-false-positives.md](god-class-false-positives.md#rust).
- **Turn it off**: `kibitzer check disable god-class`, or a `!glob` in its `scope`.

### 2026-12-24: `bulk-fetch-linear-scan-rust` is now on by default for Rust (v0.1.35)

- **What changed**: the Rust port of `go-bulk-fetch-linear-scan` moves from opt-in to default.
  It flags a `list*`/`get_all*`/`find_all*`/`fetch_all*`/`load_all*` result searched with
  `.find`/`.position`, or a `for` loop that returns or breaks, on `element.key == parameter`.
- **Why**: owner decision 2026-12-24 (30-finding bar waived for public corpora). 4 positive and 6
  negative hand-built examples behave as intended, 1 triaged corpus finding in 4,160 Rust files, and
  no demonstrated false-positive problem:
  [the false-positive doc](bulk-fetch-linear-scan-rust-false-positives.md).
- **Turn it off**: `kibitzer check disable bulk-fetch-linear-scan-rust`, or a `!glob` in its `scope`.
- **Promotion commit**: `feat(rust): promote bulk-fetch-linear-scan-rust to a Rust default`.

### 2026-12-23: `single-call-site-delegation-rust` is now on by default for Rust (v0.1.34)

- **What changed**: new check, on from its first release. It flags a private function or method
  whose entire body forwards to one call and that has exactly one call site in the repo.
- **Why**: owner decision 2026-12-23 (D6 reversal) with a hand-built positive and negative example
  set and a corpus run; the numbers and the reasoning are in
  [the false-positive doc](single-call-site-delegation-false-positives.md#rust).
- **Turn it off**: `kibitzer check disable single-call-site-delegation-rust`, or a `!glob` in its `scope`.
- **Promotion commit**: `feat(rust): add single-call-site-delegation-rust as a Rust default`.

### 2026-12-23: `isp-fat-interface-rust` is now on by default for Rust (v0.1.34)

- **What changed**: `isp-fat-interface-rust` is new and runs on every Rust run. It flags a trait with
  at least 5 required methods that at least 3 functions take (as `&dyn Trait`, `Box<dyn Trait>`,
  `impl Trait` or a bounded generic), where no caller uses more than half of them.
- **Why**: owner decision of 2026-12-23: public corpora have been through code review, so zero
  findings there is not evidence of a bad check. The case is hand-built examples (fires on the
  defect shape, silent on idiomatic traits), 0 corpus findings after a forwarding guard that
  removed 5 raw ones, and no demonstrated false-positive rate. Details and the limits of that
  evidence: [isp-fat-interface-false-positives.md](isp-fat-interface-false-positives.md).
- **Turn it off**: `kibitzer check disable isp-fat-interface-rust`, or a `!glob` in its `scope`.
- **Promotion commit**: `feat(rust): add isp-fat-interface-rust and promote it to a Rust default`.

### 2026-12-23: `feature-envy-rust` is now on by default for Rust (v0.1.34)

- **What changed**: `feature-envy-rust` is new and runs on every Rust run; it never had an opt-in
  period.
- **Why**: owner decision of the same date (D6 reversal below). Hand-built positive and negative
  examples, 0 findings on ripgrep, 39 findings on servo and deno (25 are one repeated shape in
  deno `cli/lsp/tsc.rs`; the author read 10 of the other 14, not independent), and no demonstrated
  false-positive problem (not a measured rate): [feature-envy-false-positives](feature-envy-false-positives.md).
- **Turn it off**: `kibitzer check disable feature-envy-rust`, or a `!glob` in its `scope`.
- **Promotion commit**: `feat(rust): promote feature-envy-rust to a Rust default`.

### 2026-12-23: `remove-setting-method-rust` is now on by default for Rust (v0.1.34)

- **What changed**: new check, on from its first release (it was never opt-in). It reports a
  crate-private `set_<field>(&mut self, v)` whose whole body is `self.<field> = v` and whose only
  callers are the type's constructors (`new`, `new_*`, `with_*`, `from_*`, `default`).
- **Why**: owner decision 2026-12-23 that a public-corpus count is not the bar for a check whose
  true positives are rare; the hand-built positive and negative examples, the corpus run
  (0 findings on ripgrep, deno and servo, 7 candidate setters all correctly silent) and the
  absence of any demonstrated false positive are recorded in
  [remove-setting-method-false-positives.md](remove-setting-method-false-positives.md).
  ADR-006's 30-finding sample was not applied.
- **Turn it off**: `kibitzer check disable remove-setting-method-rust`, or a `!glob` in its `scope`.
- **Promotion commit**: `feat(rust): add remove-setting-method-rust, on by default`.

### 2026-12-23: `remove-middle-man-rust` is now on by default for Rust (v0.1.34)

- **What changed**: `remove-middle-man-rust` is new and runs on every Rust run (it was never opt-in
  first). Go and TS/JS `remove-middle-man` stays opt-in and unchanged.
- **Why**: owner decision 2026-12-23 that public corpora have been through review, so low counts
  there do not argue against a check. The evidence is hand-built positive and negative examples,
  corpus triage and a false-positive rate that is not demonstrated bad; see
  [remove-middle-man-false-positives.md](remove-middle-man-false-positives.md).
- **Turn it off**: `kibitzer check disable remove-middle-man-rust`, or a `!glob` in its `scope`.
- **Promotion commit**: `feat(rust): add remove-middle-man-rust as a Rust default`.

### 2026-12-25: `sentinel-return-rust` is now on by default for Rust (v0.1.35)

- **What changed**: it was demoted to opt-in on 2026-12-22; it now runs on every Rust run again, after a precision pass.
- **Why**: independent blind labeler, 75 findings sampled from 583 on 13 public repos: 6 false and 8 needs_discussion (14 of 75, 18.7%, Wilson 95% upper bound 28.9%). Details and the earlier lax-rubric 0/22 are in [docs/sentinel-return-rust-false-positives.md](sentinel-return-rust-false-positives.md).
- **Turn it off**: `kibitzer check disable sentinel-return-rust`, or `// kibitzer:ignore sentinel-return-rust -- <why>` at one site.

### 2026-12-23: `go-encapsulate-variable` is now on by default for Rust (v0.1.34)

- **What changed**: the check was `Planned-unapproved` for Rust; its Rust arm is new and runs on every Rust run.
- **Why**: hand-built positive and negative examples, 11 corpus findings on ripgrep, servo and deno (7 plausible true, 4 false, none on ripgrep), and no demonstrated false-positive problem. Evidence and the owner's evidence rule are in [docs/go-encapsulate-variable-false-positives.md](go-encapsulate-variable-false-positives.md).
- **Turn it off**: `kibitzer check disable go-encapsulate-variable`, or `// kibitzer:ignore encapsulate-variable -- <why>` at one write.
- **Promotion commit**: `feat(rust): port go-encapsulate-variable and make it a Rust default`.

Demoted on 2026-12-22, from default to opt-in, for missing ADR-006's bar (at least 30 sampled
findings across 2 repos, Wilson 95% upper bound of 40% or less): `split-loop-rust`,
`primitive-obsession-rust`, `sentinel-return-rust`, `rust-error-context` and
`test-no-assertion-rust`. To keep one, run `kibitzer check enable <check>`.
On ripgrep `crates/core`, the last four take the default run from 13 checks and 114 findings to 9
and 109.

Template for an entry:

```markdown
### YYYY-MM-DD: `<check>` is now on by default for Rust (vX.Y.Z)

- **What changed**: `<check>` ran only after `kibitzer check enable <check>`; it now runs on every Rust run.
- **Why**: the backtest result and the false-positive rate that justified it (link the doc).
- **Turn it off**: `kibitzer check disable <check>`, or a `!glob` in its `scope`.
- **Promotion commit**: `<subject of the commit that made the change>`.
```

Conventions:

- The promotion commit subject names the check, for example
  `feat(rust): promote import-cycles to a Rust default`. Release notes are generated from
  commit subjects (`CLAUDE.md`, "Cutting a release"), so that subject is the release notice.
- The promotion also adds `("<check>", "vX.Y.Z")` to `PROMOTED_IN` in
  `src/rust_parity/coverage.rs`. For the whole `X.Y` minor release line, `kibitzer check list`,
  `list_checks` and the run summary tag the check `(new default in vX.Y.Z)`; in the summary it
  is the `new default in vX.Y.Z: <names>` group. The marker is stateless (no per-user record),
  so it shows on every line for that minor line, not once, and it disappears from the next minor.

## Decisions recorded

- D6 (deferred checks), owner approval 2026-12-22, reversed for `remove-middle-man` by owner
  approval 2026-12-23 (built as `remove-middle-man-rust`, default-on, #228): these 8 rows stayed
  `Planned-unapproved`, with no per-check issue: `go-encapsulate-variable`, `isp-fat-interface`, `single-call-site-delegation`,
  `remove-middle-man`, `remove-setting-method`, `feature-envy`, `affected` and
  `split-refactor-ops`. The approval is to leave them unbuilt, not to build them.
  **Reversed 2026-12-23 (owner approval)** for the rows that have an open issue: build them, and
  make each default-on where hand-built examples, honestly triaged corpus findings and a
  not-demonstrably-bad false-positive rate support it. Public corpora have been through review,
  so ADR-006's 30-finding sample is not required for these. `isp-fat-interface` is built
  (#226) and is Supported via `isp-fat-interface-rust`.
  `split-refactor-ops` is built (#233) and `Supported`; it needs no config, see "Rust modules" in
  [refactor-tools.md](refactor-tools.md).
  Reversed for `feature-envy` (owner approval 2026-12-23, issue #230): it is built as
  `feature-envy-rust` and on by default, under the owner's promotion rule of the same date:
  public corpora have been through review, so low counts there do not count against a check, and
  the ADR-006 30-finding sample is not required. Evidence is hand-built positives and negatives,
  honestly triaged corpus findings and a false-positive rate that is not shown to be bad
  ([feature-envy-false-positives](feature-envy-false-positives.md)).
  Reversed for `remove-setting-method` (owner approval 2026-12-23, issue #229): it is built as
  `remove-setting-method-rust` and on by default; the other 7 rows are unchanged.
  Reversed for `remove-middle-man` (owner approval 2026-12-23, issue #228): it is built as
  `remove-middle-man-rust` and on by default; Go and TS/JS `remove-middle-man` stay opt-in.
  **Reversed 2026-12-23 (owner approval):** build them, and make each default-on where the evidence
  supports it. Public corpora such as ripgrep, servo and deno have been through code review, so a low
  finding count there is not evidence of a bad check and ADR-006's 30-finding sample is not required.
  The case is hand-built positive and negative examples, honestly triaged corpus findings, and a
  false-positive rate that is not demonstrated bad. `go-encapsulate-variable` (#218) is built and now
  `Supported`.
  Reversed 2026-12-23 (owner approval): build them, on by default where the evidence supports it.
  `single-call-site-delegation` is now `Supported` as `single-call-site-delegation-rust`, on by
  default (see [What changed](#what-changed)).
  Reversed 2026-12-23 (owner approval): the deferred rows are to be built. `affected` is now
  `Supported` ([#232](https://github.com/tstapler/kibitzer/issues/232)).
- D1 (umbrella issue `Rust check parity: tracking`): approved; the issue is
  [#184](https://github.com/tstapler/kibitzer/issues/184), now closed. The code constant
  `UMBRELLA_ISSUE` was removed; each `Planned` row carries its own issue.
- D4 (`?` in Rust complexity): the `?` operator does not count toward cyclomatic complexity. It
  is error-propagation shorthand, and counting it would flag every error-handling function.
  Counted decision points are `if`, `for`, `while`, `loop`, each `match` arm and each `&&`/`||`;
  `if let`/`while let` conditions and macro bodies add nothing extra. The rule lives in
  `rust_cyclomatic_complexity` (`src/checkers/complexity.rs`), which the Rust complexity
  checker reuses.
