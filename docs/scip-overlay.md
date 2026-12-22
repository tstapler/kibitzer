# SCIP overlay for call edges

Kibitzer resolves calls by name. Give it a precomputed [SCIP](https://github.com/scip-code/scip)
index and it uses the compiler's answer instead, in the files the index covers. Without one,
nothing changes. Kibitzer never runs an indexer, a language server or your build.

For Rust the index is the only source of call edges, so `list_callers`/`list_callees` need it.

## Set it up

1. Build an index at the commit you are working on:

   | Language | Command |
   |---|---|
   | Rust | `rust-analyzer scip . --output rust.scip` |
   | Go (run in each module) | `scip-go index --output go.scip ./...` |
   | TypeScript/JavaScript | `scip-typescript index --output ts.scip` |

2. List the files in `.kibitzer/inspect.json`, relative to the repo root:

   ```json
   { "architecture": { "scip": ["rust.scip", "go.scip"] } }
   ```

Each run that uses one prints a line such as
`[kibitzer] scip: 104 file(s) covered, 14289 call edge(s) added, 0 corrected, 0 confirmed, 6085 unresolved`.

`list_callers`/`list_callees` report `source` (`scip` or `heuristic`) on each edge, and
`unresolved_count`: when it is not zero, the list may be incomplete.

## Rules

- SCIP changes a heuristic edge only when it names a different function, or a target outside
  the indexed code. A reference to a variable, field or destructured import names no function,
  so the heuristic edge stays.
- A source file modified after the index was written keeps its heuristic edges, with a warning.
  So fetch or build the index after checking out.
- A missing or unreadable index is a warning, never a failure.
- The index's `project_root` must be the repo or a directory inside it. An index built in a
  different checkout path (for example on a CI runner) is skipped with a warning.

## Limits

- **Shared symbol ids.** Kibitzer's ids are `directory::name`, so `cfg` variants and
  same-named functions in sibling files share one. An edge to such an id does not say which.
- **TypeScript declaration files.** Where code binds an implementation through a `.d.ts` type
  or an injected global (deno's `core.createLazyLoader`, `process.nextTick`), SCIP names the
  declaration, and a correct heuristic edge becomes unresolved.
- **Go modules.** `scip-go` indexes one module. A call into an unindexed module of the same
  repo looks external and is demoted, so index every module.
- Only the config found from the repo root is read; `--config` does not change the index list.

## Backtest

Run on 2026-12-21 with `scripts/scip-backtest.py`, which exports the call graph with and
without the index and checks every differing edge against the index using Google's protobuf
decoder, not Kibitzer's. Exports used `--include-private`.

Corpus: ripgrep `3fce3b5`, servo `7821ec2dd`, deno `60e01b1d` (checkout had 166 locally
modified paths), kubernetes `0ba07e08`. Indexers: rust-analyzer 1.98.1, scip-go 0.2.10 and
scip-typescript 0.6.2. deno uses a Rust index plus a TypeScript index of `ext/`,
`cli/tsc/`, `runtime/`, `libs/` and `tools/`. kubernetes uses the root module plus 33 staging
modules (34 indexes, 541 MB).

| Call edges | ripgrep | servo | deno | kubernetes |
|---|---|---|---|---|
| Without index | 0 | 519,638 | 145,855 | 623,087 |
| With index | 14,289 | 653,670 | 327,607 | 623,087 |
| Added (Rust), resolved | 8,204 | 66,444 | 56,831 | 0 |
| Added (Rust), target external | 5,988 | 65,803 | 122,818 | 0 |
| Added (Rust), target in index but not one modeled symbol | 97 | 1,785 | 2,103 | 0 |
| Unresolved by heuristic, now resolved | 0 | 0 | 459 | 56,058 |
| Retargeted to a different function | 0 | 0 | 32 | 22,069 |
| Demoted: target external | 0 | 0 | 483 | 56,842 |
| Demoted: target in index but not one modeled symbol | 0 | 0 | 907 | 1,767 |
| **Unexplained** | **0** | **0** | **0** | **0** |

"Explained" means the index has a reference with that name, in that call, whose definition
matches the new edge (or has none, for "external"). 12 deno and 5,648 kubernetes edges
matched on a later line of a multi-line chain, which is weaker evidence than a same-line match.

Hand checks of sampled edges:

- **Right.** `resp.Body.Close()`, testify's `assert.Equal` and `sync.Mutex.Lock` had resolved to
  unrelated in-repo functions and are now unresolved. `framework.ExpectNoError` moved from a
  method on another type to the function in `test/e2e/framework`.
- **Lost.** On deno TypeScript, demotions (1,390) outnumber gains (491). Many are right
  (`endsWith`, `push` matched to in-repo functions); the declaration-file cases above are not.
  Index TypeScript with that in mind.

Indexing only kubernetes' root module demotes 67,635 edges as external instead of 56,842.

Cost of building the index (24 cores, warm caches): ripgrep 8 s, kubernetes root module
about 2 min, deno Rust 5.5 min, servo 9 min. Cost of reading it: `architecture export`
took 0.8 s without and 0.9 s with on ripgrep, and 51.8 s and 51.7 s on kubernetes (peak
memory 3.3 GB either way).
