# Validation: API Compatibility Change Check

## Plan vs. Requirements Traceability

| AC | Plan Coverage | Status |
|----|--------------|--------|
| AC-1 Go callable changes | Task 2 (Go extractor) + Task 8 (fixture) | ✓ covered |
| AC-2 Go removed/renamed symbol | Task 2 + `diff_symbols` breaking classification | ✓ covered |
| AC-3 Rust callable changes | Task 3 (Rust extractor) + Task 8 | ✓ covered |
| AC-4 Rust removed/renamed `pub` symbol | Task 3 + breaking classification | ✓ covered |
| AC-5 Python public callable changes | Task 4 (Python extractor) + Task 8 | ✓ covered |
| AC-6 Python removed/renamed public symbol | Task 4 + breaking classification | ✓ covered |
| AC-7 JS exported callable changes | Task 5 (JS extractor) + Task 8 | ✓ covered |
| AC-8 JS removed/renamed export | Task 5 + breaking classification | ✓ covered |
| AC-9 TS callable and typed signature changes | Task 6 (TS extractor) + Task 8 | ✓ covered |
| AC-10 TS removed/renamed or narrowed visibility | Task 6 + breaking classification | ✓ covered |
| AC-11 Private changes: no finding | Task 8 (negative fixtures for all languages) | ✓ covered |
| AC-12 Finding content (name, before/after, risk, remediation) | Task 7 (Finding format in plan) | ✓ covered |
| AC-13 No build required | `base_source` uses `git show` + tree-sitter only | ✓ covered |
| AC-14 Registered in `default_checks()` Advisory | Task 11 (gated behind backtest) | ✓ covered |
| AC-15 Documentation | Task 10 | ✓ covered |
| AC-16 Backtest | Task 9 | ✓ covered |

## Identified Gaps and Open Issues

### Gap 1: `base_source` needs repo-root discovery from a file path
The `Checker::check(file, ctx)` method receives a file path but no explicit repo root. The existing `git_cmd.rs` pattern uses a `repo_root: &Path` parameter. Resolution: `base_source` calls `git rev-parse --show-toplevel` on the file's directory to find the repo root, using the same `git_command` sanitation. Add a `repo_root_for(path)` helper in `git_cmd.rs` if one does not already exist (not found in the read portion of `git_cmd.rs`).

### Gap 2: Grammar cache for base source parsing
The checker currently receives `ctx.tree` for the head version. Parsing the base source requires a second parse of the same grammar. The `GrammarCache` in `checker.rs` is scoped to one file per invocation. The api-compat checker will call `tree_sitter::Parser::new()` and parse the base source inline — not ideal for performance, but consistent with how ad-hoc tree-sitter use works in tests. If this becomes a performance issue, `GrammarCache` can be extended to accept multiple sources per file.

### Gap 3: Rust `pub(crate)` and `pub(super)` visibility
The plan says treat `pub(crate)` as non-public. This is correct for external API consumers, but a crate's own tests and integration tests use `pub(crate)` items as "internal public." The extractor should treat only bare `pub` as the external API surface, matching `cargo semver-checks` behavior. `pub(crate)`, `pub(super)`, `pub(in path)` → not checked.

### Gap 4: `export default` in TypeScript/JavaScript
The plan notes `export default` → symbol name `default`. Renaming the default export (changing what `export default` points to, or removing it) should be `breaking`. This needs an explicit test fixture (AC-10 implicitly covers it but should be made explicit in Task 8).

### Gap 5: Backtest gate is task-sequencing, not code
Task 11 (wire into `default_checks()`) is gated on Task 9 (backtest). This is a process gate, not a code gate. The plan is correct, but the implementer must remember not to merge Task 11 before Task 9's results are documented.

## Feasibility Assessment

**Tree-sitter coverage**: All five required languages (Go, Rust, Python, JavaScript, TypeScript) have tree-sitter grammars already wired into Kibitzer (`checker.rs::Language::ts_language`). No new grammar dependencies are needed.

**Git infrastructure**: `git_cmd.rs` provides all primitives needed. The `base_source` function is straightforward to add: `git show <merge-base-sha>:<path>` with `bounded_output`. Risk: the merge-base SHA itself requires a git call (`git merge-base HEAD origin/master`) that also counts against the budget; budget must cover both calls.

**Complexity per language**: Go and TypeScript are the most complex (Go method receivers, TS type annotations and declaration merging). Python is simpler (name-convention based). JavaScript is simpler than TypeScript (no type annotations). Rust is medium (visibility keywords are explicit, but `impl` blocks require linking methods to their type).

**Estimated total cost**: 11 tasks, most are 2–3h of agent-time. Rust/TS extractors and integration tests are the highest-uncertainty items. Backtest triage is human-in-the-loop.

## Recommended Task Sequencing

1. Task 1 (shared types + git infra) — blocks all others
2. Tasks 2–6 (extractors) — parallel after Task 1
3. Task 7 (checker wiring) — after all extractors
4. Task 8 (fixtures + integration tests) — after Task 7
5. Task 9 (backtest) — after Task 8
6. Task 10 (docs) — after Task 9
7. Task 11 (default_checks wiring) — only after Task 9 results are clean

## Decision: Proceed

The design is sound. Concrete mitigations exist for all main implementation risks (git budget, generated-file noise, TypeScript declaration merging). A backtest gate before `default_checks()` inclusion prevents shipping a noisy checker, and every acceptance criterion is traceable to a specific task.

**Recommended priority**: P2 — this is a targeted detection gap with a confirmed real-world origin case; it blocks a whole class of breaking-change PRs from automatic review. Not P1 because existing manual review catches it and no existing functionality is broken.
