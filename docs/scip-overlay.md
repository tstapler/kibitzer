# SCIP overlay for call edges

Kibitzer resolves calls by name. Give it a precomputed [SCIP](https://github.com/scip-code/scip)
index and it uses the compiler's answer instead, in the files the index covers. Without one,
nothing changes. Kibitzer never runs an indexer, a language server or your build.

For Rust the index is the only source of call edges, so `list_callers`/`list_callees` need it.

## Set it up

1. Build an index at the commit you are working on:

   | Language | Command |
   |---|---|
   | Rust | `rust-analyzer scip . --output rust.scip`, or `ridx scip . -o rust.scip` (faster; needs ridx 0.5.0+ and Rust 1.100.0 installed beside the project's toolchain; see [the evaluation](#evaluation-ridx-as-a-rust-index-producer)) |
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
- **One cfg per Rust index.** Both Rust indexers see one feature set and target, so calls in
  code behind another `#[cfg]` have no edges. `ridx scip --all-features` or `--target <triple>`
  (a second file) widens it; rust-analyzer's feature set follows its own configuration.
- **Percent-encoded roots.** The overlay decodes only `%20` in `project_root`, so a repo path
  with other special or non-ASCII characters is skipped with the "not inside" warning.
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

## Evaluation: ridx as a Rust index producer

**Verdict: adopt as an optional SCIP producer.** [ridx](https://github.com/alex09x/rust-intelligence)
(`ridx scip`) writes a SCIP file the overlay reads unchanged, so no Kibitzer source changes. It is
documented as an alternative to `rust-analyzer scip`, not a default and not a built-in: Kibitzer still
never runs an indexer. Do not read ridx's own `.ridx` shards directly. They are format version 5 and an
internal detail of a one-person project; SCIP is the stable interface. Issue #214.

Run on 2026-12-22 with ridx 0.5.1 (release tarball, sha256 checked), kibitzer 0.1.31 built from this
branch, `architecture export --include-private`, on the same checkouts as the backtest above.
Edge sets were compared as multisets of `(file, line, from, to, resolved)` from the two exports. The
comparison script is not committed. Because ids are `directory::name` (see Limits), equal sets do not
prove both tools picked the same overload or `cfg` variant.

| | ridx 0.5.1 | rust-analyzer (ripgrep: 1.100.1) | Kibitzer without index |
|---|---|---|---|
| ripgrep call edges | 14,285 | 14,289 (re-run) | 0 |
| ripgrep SCIP documents | 103 | 104 | 0 |
| ripgrep unresolved | 6,085 | 6,085 | n/a |
| ripgrep time to index | 4.6 s (`index 4.62 s, export 0.32 s`) | 15.1 s (`rust-analyzer scip`, this run; the backtest above recorded 8 s with 1.98.1 and warm caches) | n/a |
| servo call edges added | 128,177 | 134,032 (rust-analyzer 1.98.1, from the backtest above, not re-run) | 0 |
| servo SCIP documents | 1,506 | not recorded | 0 |
| servo time to index | 144 s | about 9 min (note above; cache state of either run not compared) | n/a |

**Why choose ridx:** speed (about 3x on ripgrep, 3.7x on servo, a different rust-analyzer version
on servo) at the same edge count. It resolves nothing the table's rust-analyzer row does not, so
if rust-analyzer's time is acceptable, keep it.

1. **Format and export.** `ridx scip [PATH] --output FILE` writes a standard SCIP file (symbol scheme
   `rust-intelligence`, UTF-8 byte ranges; `docs/integration.md` section 11 in the ridx repo). It needs no
   language server. The overlay accepted it with no changes. The `.ridx` shard format is documented
   (`docs/ARCHITECTURE.md`) but versioned and internal.
2. **Resolution.** The tree-sitter graph has no Rust call edges, so "edges tree-sitter misses" is all
   of them and the useful comparison is with rust-analyzer. On
   ripgrep the two sets share 14,285 edges; ridx has none rust-analyzer lacks, and rust-analyzer has four
   ridx lacks. All four sit in `#[cfg(feature = "pcre2")]` (`crates/core/search.rs:349,373`) or
   `#[cfg(windows)]` (`crates/ignore/src/pathutil.rs:35,75`) code, which ridx's single-cfg index does not
   see (`--all-features` and `--target` select another). I did not isolate trait-dispatch,
   macro-generated or cross-crate edges: the exported edges do not record how they were resolved, so the
   claim is only "same set as rust-analyzer on ripgrep". ridx documents that calls written inside a
   `macro_rules!` body and calls of std macros (`println!`) are not in the file. On servo ridx adds 95.6%
   of rust-analyzer's count (128,177 / 134,032, a different rust-analyzer version). The 5,855-edge gap
   is unexplained: it was not diffed per edge. ridx reported that part of the workspace did not
   compile (three `servo-media-examples` targets not indexed; several `-sys` build scripts such as
   gstreamer and libudev failed), but nothing here ties those to the gap.
3. **Cost.** It needs exactly Rust 1.100.0 beside the project's own toolchain
   (`rustup toolchain install 1.100.0 --profile minimal --component rust-src`: 679 MB, 18 s here).
   The prebuilt binary did not need `rustc-dev`. It runs `cargo check` including build scripts and
   proc macros, so it executes the project's code; index only trusted repos (rust-analyzer's default workspace
   load also runs them; not tested here). It writes `target/ridx*` in the repo, makes this the index `ridx lsp` reads next, and caches shards under
   `~/.cache/ridx`: 56 MB after ripgrep, 1.1 GB after servo as well. An opt-in producer run in CI or by hand is fine; it
   must never be required, per the no-config rule.
4. **Maturity.** Weak, and the main reason not to go further than "optional". The repo was created
   2026-10-05; 51 stars (as of 2026-12-22); one contributor (all commits by one account); 37 releases, 0.5.1 on 2026-12-22.
   `ridx scip` itself first shipped in 0.5.0 (CHANGELOG 2026-12-21; GitHub release 2026-12-22, 12 hours before 0.5.1), and the implements/implemented-by
   relationships are labelled "next release". Dual-licensed Apache-2.0 or MIT. Treat output as
   unverified until the backtest is rerun on each upgrade.

Revisit if: ridx tracks stable Rust (it pins 1.100.0 today), a second maintainer appears, or a
rerun on deno or another corpus repo shows a gap (only ripgrep matched closely; deno was not run here).
