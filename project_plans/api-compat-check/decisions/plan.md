# Implementation Plan: API Compatibility Change Check

## Architecture

### New Module: `src/api_compat.rs`

A shared library module providing:
- `PublicSymbol` struct: `{ name: String, kind: SymbolKind, signature: String, line: usize }`
- `SymbolKind` enum: `Function`, `Method`, `Type`, `Constant`, `Variable`
- `ChangeKind` enum: `Breaking` (removed, renamed, incompatible signature), `Additive` (new optional/variadic param, new overload)
- `extract_public_symbols(source: &str, tree: &Tree, lang: Language) -> Vec<PublicSymbol>`
  — dispatches to per-language extractors
- `diff_symbols(base: &[PublicSymbol], head: &[PublicSymbol]) -> Vec<ApiChange>`
  — identifies added, removed, and signature-changed symbols; classifies each
- `base_source(repo_root: &Path, path: &Path) -> Option<String>`
  — calls `git show <merge-base>:<path>` within `git_cmd::with_git_budget`

### New Checkers: `src/checkers/api_compat_*.rs`

One per language, following the `sentinel_return_<lang>` pattern. Each:
1. Declares `name()` = `"api-compat-<lang>"`, `language()`, `file_globs()`
2. In `check(file, ctx)`:
   a. Calls `api_compat::base_source(repo_root_from_file, file)` — if `None` (new file, git unavailable), returns `Ok(vec![])`.
   b. Parses the base source with the same grammar cache.
   c. Calls `extract_public_symbols` on both base and head.
   d. Calls `diff_symbols` and formats each `ApiChange` as a `Finding`.
3. Registered via `inventory::submit! { CheckerFactory(...) }`.

Files to create:
- `src/api_compat.rs`
- `src/checkers/api_compat_go.rs`
- `src/checkers/api_compat_rust.rs`
- `src/checkers/api_compat_python.rs`
- `src/checkers/api_compat_javascript.rs`
- `src/checkers/api_compat_typescript.rs`

### Registration

`src/checkers/mod.rs`: add `pub mod api_compat_go; pub mod api_compat_rust; pub mod api_compat_python; pub mod api_compat_javascript; pub mod api_compat_typescript;`

`src/config.rs`: add `fn api_compat_checks() -> Vec<Check>` (initially NOT chained into `default_checks()` — registered for `kibitzer check native api-compat-go` use but not auto-enabled). Chain into `default_checks()` after backtest.

`src/main.rs` (or `src/api_compat.rs`): `pub mod api_compat;` declaration.

### Finding Message Format

```
api-compat: <ChangeKind>: <Symbol> signature changed
  before: <base_signature>
  after:  <head_signature>
  Preserve the public contract, add a compatible overload, or document and version this change.
```

For removals:
```
api-compat: breaking: exported <Symbol> was removed (or renamed)
  before: <base_signature>
  Preserve the symbol or provide a deprecated alias before removing.
```

## Task Breakdown

### Task 1 — `src/api_compat.rs`: shared types and `base_source` (3h backend)
Implement `PublicSymbol`, `SymbolKind`, `ChangeKind`, `ApiChange`. Implement `base_source()` using `git_cmd::git_command` and `with_git_budget`. Add `diff_symbols()` with change classification logic.

### Task 2 — Go extractor (3h backend)
In `api_compat.rs::extract_public_symbols` for `Language::Go`: walk AST for `function_declaration`, `method_declaration`, `type_spec`, `const_spec`, `var_spec` where the name node starts with an uppercase letter. Extract canonical signature (first line of the declaration). Write unit tests with go fixture source strings.

### Task 3 — Rust extractor (3h backend)
For `Language::Rust`: walk AST for `function_item`, `impl_item` children, `struct_item`, `enum_item`, `trait_item`, `type_item` with `pub` visibility. Handle `pub(crate)` as non-public. Write unit tests.

### Task 4 — Python extractor (2h backend)
For `Language::Python`: walk AST for top-level `function_definition`, `class_definition`, `decorated_definition` where name does not start with `_`. Check for `__all__` assignment node; if present, only include names listed there. Write unit tests.

### Task 5 — JavaScript extractor (2h backend)
For `Language::JavaScript`: walk AST for `export_statement` wrapping `function_declaration`, `class_declaration`, `variable_declaration`. Handle `export default` as a special symbol name `default`. Write unit tests.

### Task 6 — TypeScript extractor (2h backend)
For `Language::TypeScript`: extend JS extractor with `public` class method detection (`method_definition` with `accessibility_modifier: public`). Include type annotation in signature extraction (`type_annotation` nodes). Write unit tests.

### Task 7 — Per-language checker wiring (2h backend)
Create `src/checkers/api_compat_*.rs` files for all five languages. Each calls `base_source`, parses base, calls `extract_public_symbols` + `diff_symbols`, formats `Finding`s. Register via `inventory::submit!`.

### Task 8 — Fixtures and integration tests (3h test)
Create `testdata/api-compat/` with before/after fixture files for each language covering: added optional param, removed symbol, renamed symbol, private-only change (no finding). Add integration tests in a `src/checkers/api_compat_typescript.rs` test module for each AC.

### Task 9 — Backtest and false-positive triage (2h test)
Run `kibitzer check native api-compat-go` over `kubernetes/kubernetes`, `api-compat-typescript` over `microsoft/vscode`, etc. Triage false positives with `scripts/backtest-triage.py`. Document rate in `docs/api-compat-check.md`.

### Task 10 — Documentation (1h docs)
Write `docs/api-compat-check.md`: language-specific scope, known non-detections (dynamic exports, generated files, `__all__` partial coverage), suppression via `kibitzer:ignore api-compat-<lang>`, false-positive rate from backtest.

### Task 11 — Wire into `default_checks()` after backtest gate (1h backend)
Once backtest is clean: add `fn api_compat_checks() -> Vec<Check>` returning all five checks at `Severity::Advisory`, chain into `default_checks()`. Update `default_checks_ids_are_unique` test count.

## Adversarial Review

**Risk: Git budget exhaustion in hook mode**
In `PostToolUse`, each changed file calls `git show` for the base version. With `HOOK_GIT_BUDGET = 5s` and `BASELINE_TIMEOUT = 2s`, editing 3+ files in quick succession could exhaust the budget and silently skip the check. Mitigation: call `with_git_budget` from the checker — if the budget is already exhausted on entry, return `Ok(vec![])` with no error. Document this known limitation.

**Risk: New-file false negatives**
When a file is new (not in base), `git show <base>:<path>` returns a non-zero exit. The checker correctly returns no findings — there is no "before" API to compare. This is correct behavior, not a false negative.

**Risk: Merge-base resolution failure**
If the branch has no common history with `origin/master` (shallow clone, force-pushed base), `git merge-base` fails. The checker returns `Ok(vec![])` and logs a debug-level note. The check's absence in this case is safer than a spurious finding.

**Risk: Generated-file noise**
Proto-generated files (`*.pb.go`, `*_generated.go`, `*.gen.ts`) will fire on API changes that are driven by the schema. Mitigation: add a default suppression scope excluding `**/*.pb.go`, `**/*_generated.go`, `**/*.gen.ts`, `**/generated/**` in `api_compat_checks()`. Configurable via `.kibitzer/inspect.json`.

**Risk: TypeScript declaration merging**
Module augmentation (`declare module "foo" { export interface Bar { ... } }`) adds to a public API in a way that is never breaking. The TypeScript extractor must skip `ambient_module_declaration` and `declare` nodes to avoid false positives from intentional declaration merging.

**Risk: Python `__all__` partial coverage**
If `__all__` is defined but incomplete, public symbols not listed may be missed. The check documents this: when `__all__` is present, only listed names are checked; symbols not in `__all__` are not checked even if they are public by naming convention. This is a known limitation, not a defect.

**Risk: Counter-example — deliberate API evolution**
A maintainer who intentionally adds an optional parameter with full backward compatibility (default value preserves old behavior exactly) will get an `additive` finding. This is correct: the check is advisory, and the finding's remediation says "document or version the intentional change." The maintainer suppresses it via `kibitzer:ignore api-compat-<lang>` with a rationale comment.

## Implementation deviations (recorded at verify)

- One `src/api_compat/` module (types, diff, per-language extractors) plus a single parametrized `ApiCompatChecker` registering six names, instead of one checker file per language.
- `kind` is a `&'static str`, not a `SymbolKind` enum.
- Chained into `default_checks()` at Advisory after the backtest in `docs/api-compat-check.md`.
- Generated/test-file exclusion is in the checker, not `api_compat_checks()` scope.
