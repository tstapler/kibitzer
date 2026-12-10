# Research: API Compatibility Change Check

## Codebase State (verified 2026-12-08)

### Checker Architecture

**`src/checker.rs`** — The `Checker` trait has: `name()`, `description()`, `language()`, `file_globs()`, `check(file, ctx)`. Checkers register via `inventory::submit! { CheckerFactory(...) }`. The `registry()` function collects all registered checkers.

**`Language` enum** covers: Go, TypeScript, Tsx, JavaScript, Python, Java, Kotlin, Rust, Bash. All have tree-sitter grammars wired in (`tree_sitter_go`, `tree_sitter_typescript`, `tree_sitter_javascript`, `tree_sitter_python`, `tree_sitter_rust`, etc.).

**`CheckContext`** carries `source: &str` and `tree: Option<&Tree>` — only the current-state file. There is no `base_source` field; a diff-aware checker must fetch the base version itself.

### Existing Diff/Git Infrastructure

**`src/git_cmd.rs`**: `git_command(repo_root)` returns a sandboxed `Command`. `with_git_budget(total, f)` bounds total git time per invocation. `BASELINE_TIMEOUT = 2s`, `HOOK_GIT_BUDGET = 5s`. Pattern for getting base file: `git show <sha>:<path>`.

**`src/affected.rs`**: `ChangeStatus` enum (Added, Modified, Deleted, Renamed), `ChangedFile`. Uses `git diff --name-status` to enumerate changed paths between a base ref and the working tree. The `resolve_base_sha` function (referenced in source) resolves a base ref to a SHA.

### Per-Language Checker Pattern

`src/checkers/sentinel_return_typescript.rs` illustrates the typical pattern:
```rust
sentinel_checker!(
    "sentinel-return-typescript",
    Language::TypeScript,
    &["**/*.ts"],
    LangSpec { ... },
    "description"
);
```
Per-language checkers are registered individually. The pattern for a new family `api-compat-<lang>` follows the same structure.

### Default Checks Registration

`src/config.rs::default_checks()` chains: `core_checks()`, `hierarchy_checks()`, `go_exception_checks()`, `java_exception_checks()`, `rust_checks()`, `file_size_checks()`, `syntax_rules_checks()`, `comment_quality_checks()`, `prose_checks()`, `claude_kb_checks()`.

Adding `api_compat_checks()` requires a new private function and a `.chain(api_compat_checks())` call. The function test `default_checks_ids_are_unique` will catch duplicate names; `default_checks_still_registers_all_nine_syntax_rules_checkers` test pattern should be replicated.

### Declarations Module

`src/declarations.rs` already parses Go, TypeScript/JavaScript, Java, Kotlin, Python for `DeclKind` (Struct, Class, Interface, Enum, Function) and extracts symbol names and line numbers. This is a **whole-repo batch** operation. The api-compat check needs **per-file, diff-aware** extraction of function/method signatures (not just names and kinds), which requires extending beyond what `declarations.rs` provides.

### Tree-Sitter Node Kinds

`src/node_kind.rs` has `GoKind`, `TypeScriptKind`, `PythonKind` enums for type-safe node kind references. New per-language signature extraction will need to query relevant node kinds:
- Go: `function_declaration`, `method_declaration`, `type_declaration`
- TypeScript/JS: `function_declaration`, `export_statement`, `method_definition`, `class_declaration`
- Rust: `function_item`, `impl_item`, `struct_item`, `enum_item`, `trait_item`
- Python: `function_definition`, `class_definition`, `decorated_definition`

### Existing Check Ideas Reference

`docs/check-ideas.md` — the "confirmed transcript occurrence" bar requires evidence of real-world occurrences. The Netflix Deck PR is the confirmed origin case. Backtest against the corpus is required before `default_checks()` inclusion (per `CLAUDE.md` backtest rules).

## Prior Art / External Tools

**`apidiff` (Go)**: The `golang.org/x/exp/apidiff` package does semantic API compatibility checking. It is reliable for Go but requires a full package build. The item requires build-free detection; `apidiff` is a reference for what constitutes a breaking vs. compatible change in Go, not an implementation dependency.

**`cargo semver-checks` (Rust)**: A Rust-specific SemVer breakage detector. Requires compiled artifacts (`.rmeta` files). Again: good reference for Rust breaking-change taxonomy, not a runtime dependency.

**`pyapi-compat`/`griffe` (Python)**: The `griffe` library parses Python source (not bytecode) for API surface analysis. It could be used as a reference or as a subprocess dependency, but tree-sitter parsing keeps the implementation consistent with the rest of Kibitzer.

## Key Design Decisions Needed

### Decision 1: Per-language checkers vs. single dispatcher
**Conclusion**: Per-language (`api-compat-go`, `api-compat-rust`, etc.) matches the `sentinel-return-<lang>` precedent and allows independent scoping, suppression, and opt-in/opt-out in `.kibitzer/inspect.json`.

### Decision 2: Merge-base discovery in hook mode
**Conclusion**: In `PostToolUse` hook mode, use `git merge-base HEAD origin/$(git symbolic-ref --short refs/remotes/origin/HEAD 2>/dev/null || echo master)`. Fallback: skip the check if the merge base cannot be resolved within `BASELINE_TIMEOUT`. In batch mode, accept `--base` like `affected.rs` does.

### Decision 3: `CheckContext` extension vs. self-contained base fetch
**Conclusion**: Self-contained. The checker calls `git show <base>:<path>` internally when it has a triggering file path and is within the git budget. Extending `CheckContext` with `base_source` is a larger refactor not justified by one check family.

### Decision 4: Signature representation for before/after diff
**Conclusion**: Language-specific "canonical signature" strings — e.g., Go `func Foo(a string) error`, Rust `pub fn foo(a: &str) -> Result<()>`, TypeScript `export function foo(a: string): void`. Extracted from the first line of the function/declaration node in the AST. This avoids pretty-printing a full re-serialized AST.

### Decision 5: Backtest before `default_checks()` inclusion
**Conclusion**: The check will be registered (via `inventory::submit!`) and reachable by name from day one, but NOT chained into `default_checks()` until it has been backtested against the corpus and the false-positive rate documented. Matching the pattern of `test_quality_checks()` (registered but not in defaults).

## False-Positive Risks

1. **Go init-only patterns**: Files that only add an `init()` function or unexported helpers — these should not fire.
2. **TypeScript declaration merging**: Module augmentation and `declare` blocks can "add" to a public API without breaking callers.
3. **Python re-exports**: A file that re-exports names from another module; changing the re-export target may or may not be breaking.
4. **JavaScript dynamic exports**: `module.exports = { ... }` patterns — the first version may compute exports dynamically, making static analysis unreliable.
5. **New files**: An entirely new file with new exports should not fire (no base version → not a change to existing API).
6. **Generated files**: Proto-generated Go/TypeScript, `pb.go`, `.gen.ts`, etc. — API changes in generated code are driven by the schema, not the user's intent, and may be noisy.

## Backtest Corpus Coverage Plan

| Repo | Expected signal | Expected noise source |
|------|----------------|----------------------|
| kubernetes/kubernetes | Real Go API additions/removals in core API types | Generated `zz_generated_*.go` files |
| servo/servo | Rust `pub` trait/impl changes | Autogenerated bindings |
| BurntSushi/ripgrep | Minimal public API (mostly binary) | Low true-positive rate expected |
| denoland/deno | TypeScript API surface changes | Node.js compat shim re-exports |
| apache/cassandra | Java (not in scope for v1) | — |
| microsoft/vscode | TypeScript, large export surface | Declaration merging, `d.ts` files |
| stapler-squad | Mixed Go/Rust/Python | Internal tooling exports |
