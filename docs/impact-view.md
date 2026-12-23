# Impact view: `get_impact` MCP tool

Answers "what does changing this symbol, or this file, break?" over MCP
(roadmap journey A5, issue #242). It reverse-walks `ArchModel::call_edges`, the same edges
`list_callers` uses, from one symbol or from every symbol in one file.

## Use

| Argument | Default | Meaning |
|---|---|---|
| `path` | required | Any path inside the repo. |
| `node` / `file` | exactly one required | A `SymbolNode` id, or a repo-relative file path. |
| `depth` | 3 (max 10) | Caller hops to follow. |
| `limit` | 50 (max 500) | Cap on each of `symbols`, `files` and `tests`. |
| `include_private` | true | Include unexported symbols (a private function's callers are the usual question). |

No config file is needed. The response carries `status`, the three capped lists, the
uncapped `affected_*_count` totals, `more` and a `tail` string ("+N more ..."), per-source
edge counts (`edge_sources.scip` / `.heuristic`, per the edge-source reporting from #206),
`unresolved_count`, `possible_unresolved_count` and `not_checked`.

A caller with no symbol node, such as a call inside a module-level anonymous callback
(`describe('x', () => { it('works', () => { core() }) })`, id `<module-level callback @N>`), is
listed in `symbols`, `files` and `tests` (when its file is a test file) with the call site's file
and line, and counted in `module_level_callers`.

`status` is `ok`, `partial`, `not_found` or `unsupported`. `partial` means the lists are a lower
bound: unresolved call sites plausibly call an affected function (a bare name the resolver found
ambiguous, or `pkg.Name` with `pkg` matching the target's package; `x.Run()`-style sites that
share only the last name are counted in `possible_unresolved_count` and never downgrade status), the `depth` cap cut the walk, or files
failed to parse, or `include_private: false` pruned private symbols (`private_symbols_skipped > 0`), whose calls are
missing from the graph, so private callers go unreported. `unsupported` covers Rust without a SCIP index and any language with no call
edges. For a `file` target, a symbol called by another symbol in the same file is reported as
affected. `tests` is the subset of affected symbols in test files (`*_test.go`,
`*.test.*`/`*.spec.*`, or under `test`/`tests`/`__tests__`).

Known limit: this is symbol-level and call-edge-only. Type-hierarchy, field-access and import
impact (what `architecture affected` covers at package level for Go) are not included.

## Backtest (release build, corpus repos, `file` target, defaults)

Driven over MCP stdio against the working tree on 2026-12-22. `secs` is the get_impact call
including the model build when it is the first call in the session; later calls reuse the
cached model.

| Repo | File | secs | bytes | status | affected symbols / files / tests | `more` (symbols/files/tests) |
|---|---|---|---|---|---|---|
| go-chi/chi | mux.go | 0.19 | 17,449 | partial | 162 / 45 / 111 | 112 / 0 / 61 |
| go-chi/chi | middleware/logger.go | 0.02 | 1,393 | partial | 4 / 4 / 1 | 0 / 0 / 0 |
| spf13/cobra | command.go | 0.21 | 14,468 | partial | 457 / 35 / 288 | 407 / 0 / 238 |
| spf13/cobra | args.go | 0.02 | 13,698 | partial | 71 / 11 / 56 | 21 / 0 / 6 |
| kubernetes/kubernetes | apimachinery/.../wait/wait.go | 0.87 (the session's first call, on a wrong path, took 46.6 s to build the model) | 22,927 | partial | 917 / 413 / 625 | 867 / 363 / 575 |
| kubernetes/kubernetes | pkg/kubelet/kubelet.go | 0.95 | 16,449 | partial | 99 / 19 / 48 | 49 / 0 / 0 |
| microsoft/vscode | src/vs/base/common/strings.ts | 70.9 (cold model build) | 14,691 | partial | 168 / 55 / 5 | 118 / 5 / 0 |
| microsoft/vscode | src/vs/base/common/event.ts | 0.79 | 14,854 | partial | 267 / 71 / 6 | 217 / 21 / 0 |
| BurntSushi/ripgrep | crates/globset/src/lib.rs | 0.46 | 483 | unsupported | n/a | n/a |

Output stays at or under about 23 KB at the default `limit` of 50 even where the full answer is
900 symbols across 400 files; cost is dominated by the one-time model build (47 to 71 s on
kubernetes/vscode), not the walk. Every Go/TS result is `partial` on these large repos because
name-based unresolved counts are nonzero (chi 222, cobra 5, kubernetes 5,869 to 18,019, vscode
31,298 to 134,698): the tool says so rather than implying completeness. There is no
pre-change build to compare against since the tool is new.
