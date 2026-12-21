# API Compatibility Change Check

## Item ID
23729852-f0f6-4191-878f-0e666a4cba9d

## Problem Statement

A PR can change a public/exported API in ways that break downstream callers silently: adding an optional parameter that changes existing behavior when present, removing or renaming an exported symbol, reordering parameters, or narrowing a return type. Human reviewers catch these cases inconsistently. Kibitzer should detect and report public API changes automatically, before reviewers rely on manual API-surface review, for every language it supports.

Origin: Netflix Deck PR https://github.netflix.net/corp/spkr-deck-nflx/pull/5455 — an optional parameter was added to an exported `@netflix-spinnaker/core` method that silently stripped Angular `$$` keys when callers used the new parameter. A reviewer caught it; Kibitzer should flag it automatically.

## Target Users

- **Primary**: An AI coding agent (Claude Code hook, `PostToolUse`) or CI pipeline runner (`kibitzer run --batch`) working in a Go, Rust, Python, JavaScript, or TypeScript codebase.
- **Secondary**: A human developer reviewing a PR who wants a focused warning on API surface changes.

## Goals

1. Detect and report public/exported API changes in every language Kibitzer currently supports, using language-specific visibility conventions.
2. Classify each detected change as **breaking** (removed, renamed, type-incompatible change) or **additive-but-review-needed** (new optional parameter, new overload, widened return type).
3. Surface a before/after declaration diff and a concise remediation path alongside each finding.
4. Implement through the existing `Checker` trait and `registry()` so adding a new language requires an explicit compat-check decision.
5. Register the check in `default_checks()` as `Advisory` per ADR-004 — API compat findings are guidance, not a gate.

## Non-Goals

- Semantic type compatibility (e.g., `int32` → `int64` widening in Go without AST-level type checking).
- Build-system or linker-level ABI verification.
- Detecting indirect breaking changes via callers that live in a different repo.
- Java, Kotlin, or Bash coverage in the first implementation (not in the item's required language set; the registry adapter enforces explicit opt-in for each language added later).
- Detecting changes to `internal`/`private` package APIs (Go `internal/` packages, Python `_`-prefixed, Rust non-`pub`).

## Acceptance Criteria

### AC-1 — Go: exported callable changes produce a finding
A fixture `.go` file that adds an optional (variadic) parameter to an exported function, compared against its base version via `git show`, produces a finding naming the symbol and showing before/after signatures.

### AC-2 — Go: removed/renamed exported symbol produces a finding
A fixture where an exported Go function or type is removed or renamed between base and head produces a finding classified as `breaking`.

### AC-3 — Rust: exported callable changes produce a finding
A fixture `.rs` file that adds an optional parameter (or changes a function signature) on a `pub` function/method produces a finding with before/after.

### AC-4 — Rust: removed/renamed `pub` symbol produces a finding
Removal or rename of a `pub fn`, `pub struct`, `pub enum`, or `pub trait` produces a `breaking` finding.

### AC-5 — Python: public callable changes produce a finding
A fixture `.py` file where a function not prefixed with `_` gains a new default-valued parameter produces a finding; `__all__` exports are honored when present.

### AC-6 — Python: removed/renamed public symbol produces a finding
Removal of a module-level function or class not prefixed with `_` produces a `breaking` finding.

### AC-7 — JavaScript: exported callable changes produce a finding
A fixture `.js` file where an `export function` gains a new optional parameter produces a finding.

### AC-8 — JavaScript: removed/renamed export produces a finding
Removal of an `export` declaration produces a `breaking` finding.

### AC-9 — TypeScript: exported callable and typed signature changes produce a finding
A fixture `.ts` file where an exported function gains a new optional parameter, or a `public` class method's signature changes, produces a finding with before/after type signatures.

### AC-10 — TypeScript: removed/renamed export or narrowed visibility produces a finding
Removal of an `export` or narrowing a `public` → `private`/`protected` class member produces a `breaking` finding.

### AC-11 — Private/internal changes do not produce a finding
For each language, a fixture that changes only unexported/private symbols (Go lowercase, Rust non-`pub`, Python `_`-prefixed, JS/TS without `export`) does not produce a finding.

### AC-12 — Findings include symbol name, before/after declaration, risk classification, and remediation note
Every finding message names the symbol, shows the language-appropriate before/after declaration or signature, states `breaking` or `additive`, and includes a one-sentence remediation path (preserve the contract, add an overload/shim, or document/version the change).

### AC-13 — Check runs without a full project build
The check uses only `git show <base>:<path>` for the base version and tree-sitter AST parsing; no compiler, type-checker, or build tool is required.

### AC-14 — Registered in `default_checks()` as Advisory
The check (or per-language checks) are chained into `default_checks()` with `Severity::Advisory`, so they run out of the box with no `.kibitzer/inspect.json`.

### AC-15 — Documentation covers language-specific scope and known limitations
`docs/api-compat-check.md` documents: which language-level visibility conventions are detected, known non-detections (dynamic exports in JS/Python, generated declarations, `__all__` partial coverage), and how to suppress a finding via `kibitzer:ignore`.

### AC-16 — Backtest against the real-world corpus shows acceptable false-positive rate
The check is run against the full backtest corpus (see `docs/backtest-repos.md`) and false positives are triaged with `scripts/backtest-triage.py`; the result is recorded in the docs page. A checked-and-triaged rate is required before the check lands in `default_checks()`.

## Language Coverage Details

| Language | "Public" Convention | Symbol Types Checked |
|----------|--------------------|-----------------------|
| Go | Uppercase first letter | Functions, methods, types, constants, variables, interface methods |
| Rust | `pub` keyword | Functions, methods, structs, enums, traits, constants, type aliases |
| Python | Not `_`-prefixed (+ `__all__` if present) | Module-level functions, classes, callable signatures |
| JavaScript | `export` keyword | Functions, classes, arrow functions assigned to exports |
| TypeScript | `export` keyword + `public` class members | Functions, classes, public methods, typed signatures |

## Codebase Integration Points

- `src/checker.rs`: `Checker` trait and `Language` enum — new language-specific checkers implement this trait.
- `src/checker.rs::registry()`: uses `inventory::submit!` for registration — each new checker submits itself.
- `src/config.rs::default_checks()`: assembles the default catalog — the new check family is chained in here.
- `src/git_cmd.rs`: `git_command()`, `with_git_budget()`, `BASELINE_TIMEOUT` — used to retrieve the base version via `git show`.
- `src/affected.rs`: `ChangeStatus` and git diff parsing patterns — reference for how to identify changed files.
- Existing per-language checker pattern: `src/checkers/sentinel_return_*.rs` — the macro-driven per-language structure to follow.

## Open Questions

1. **Merge-base detection**: Should the check use `git merge-base HEAD origin/master` automatically, or rely on a configured `base_ref`? The `affected.rs` module has `--base` flag support; the hook mode needs a sensible default.
2. **Variadic vs. optional params in Go**: Go uses variadic `...T` for optional parameters. Should the check treat any new variadic parameter as `additive` or flag it as potentially behavior-changing?
3. **TypeScript `export default`**: Renaming the default export is breaking. The check needs to handle both named and default exports.
4. **Python `__all__` partial coverage**: If `__all__` is defined but incomplete, should symbols not in `__all__` still be checked?
5. **Per-language vs. single dispatcher**: One `api-compat-<lang>` checker per language (matching the `sentinel-return-<lang>` pattern) vs. one `api-compat-change` checker with internal language dispatch. Per-language is more consistent with the existing pattern and allows independent opt-in/opt-out in `.kibitzer/inspect.json`.
