# package-size-rust: backtest and known false positives

On by default for Rust (owner approval 2026-12-24, v0.1.34), advisory, whole-repo (batch mode only).
The Rust sibling of `go-package-size`: it sums lines per module directory and reports one above 2000
(the same threshold). Turn it off with `kibitzer check disable package-size-rust`.

- A module directory is the direct `.rs` files of one directory inside a Cargo crate, plus the
  `foo.rs` that roots `foo/`. Child directories are their own modules.
- Not counted: generated files, `tests/`, `benches/`, `examples/` paths, `tests.rs`, `build.rs`,
  `#[cfg(test)]`/`#[test]` items, and files declared by `#[cfg(test)] mod name;`.
- Comments and blank lines count, as in the Go check.

## Backtest (2026-12-22, release build)

`kibitzer run <repo>` with only this check enabled. Commits: ripgrep `3fce3b5`, deno
`60e01b1`, servo `7821ec2`.

| Build | ripgrep | deno | servo | total |
|---|---|---|---|---|
| crates with a `src/` directory only (import-graph module keys) | 6 | 3 | 1 | 10 |
| every crate, first cut | 7 | 66 | 77 | 150 |
| shipped | 6 | 62 | 77 | 145 |

The first cut missed deno and servo crates that keep `lib.rs` beside `Cargo.toml`, so the check
reads every `.rs` file itself. The exclusions that followed removed test-support crates under
`tests/` and `grep-searcher`'s `#[cfg(test)] mod testutil;`.

## Promotion to default-on (2026-12-24)

Owner rule of 2026-12-24: the ADR-006 30-finding bar is waived, because open-source corpora have had
their defects removed in review, so low counts are not evidence against a check. Promote when (1)
hand-built positive and negative examples behave, (2) every corpus finding is triaged, and (3) the
false-positive rate is not demonstrated bad. Owner approval: 2026-12-24.

**1. Hand-built examples** (`package_size_rust_tests` in `src/architecture_checks.rs`, all pass):

| Shape | Expected | Result |
|---|---|---|
| two 1001-line files in one module directory | fires, `2002 > 2000` | fires |
| `foo.rs` (1500) beside `foo/a.rs` (600) | one finding, 2100 | fires |
| one 2400-line trait/generic/macro/builder file behind `#[cfg(feature)]` | fires | fires |
| crate with `lib.rs` beside `Cargo.toml` (no `src/`) | fires | fires |
| a `src/bin/*.rs` binary of 2100 lines and a workspace member at 2400 | two findings, one per crate | fires |
| inline `#[cfg(test)] mod tests`, `// @generated`, `tests.rs`, `#[cfg(test)] mod x;` files | silent | silent |
| `tests/`, `benches/`, `examples/`, `build.rs` of 3000 lines each | silent | silent |
| module of exactly 2000 lines; deep child directories each under 2000 | silent | silent |
| ten 900-line leaf modules in separate directories | silent | silent |

**2. Corpus triage** (release build, same commits as the backtest above; every finding judged, not
sampled; verified: the counts 6, 62, 77 reproduce the 2026-12-22 run, kibitzer is 7 at `af3b579`).
Rule, applied the same way to every finding: **false positive** when the module's largest
production file is at most 1100 lines, because every file is already below the file-size bar and a
split only moves files between directories; **true positive** when a file above 1100 lines makes the
module over-sized. Per-file sizes came from `wc -l` with a trailing `#[cfg(test)] mod` cut off.
This is the author's judgment, not an independent one.

| Repo | Findings | True | False | False names |
|---|---|---|---|---|
| ripgrep `3fce3b5` | 6 | 4 | 2 | `grep-regex`, `grep-searcher::searcher` |
| deno `60e01b1` | 62 | 53 | 9 | `deno::lsp::testing`, `deno::tools::coverage`, `deno::tools::lint`, `deno::tools::test::reporters`, `deno_ffi`, `deno_kv`, `deno_webgpu`, `deno_cache_dir`, `deno_npm_cache` |
| servo `7821ec2` | 77 | 46 | 31 | `servo-script` (crate root), `servo-script-bindings`, `servo-script-webgpu`, `servo-script::dom::{audio,bindings,bluetooth,canvas,css,execcommand::commands,fetch,html::form_controls::input_type,media,performance,serviceworker,webgpu,webrtc,worklet}`, `servo-script::layout_dom`, `servo-devtools::actors(+::inspector)`, `servo-media-audio`, `servo-media-gstreamer`, `servo-canvas`, `servo-bluetooth`, `servo-layout::fragment_tree`, `servo-base`, `servo-paint-api`, `servo-webxr-api`, `servo-xpath`, `servo-capi`, `servoshell` |
| kibitzer `af3b579` | 7 | 5 | 2 | `kibitzer::split_sim`, `kibitzer::test_effectiveness` |
| **Total** | **152** | **108** | **44** | |

**3. False-positive rate**: 44 of 152 = 28.9%, Wilson 95% interval 22.3% to 36.6%, under ADR-006's
40% bar. By repo: deno 14.5%, ripgrep and kibitzer small samples, servo 40.3% (interval 30.0% to
51.4%) because its DOM layer is one interface per file. The earlier author-only sample was 6 of 30
(20%). Not demonstrated bad, so the check is promoted.

Most true positives also trip `rust-file-size` (a file above 1100 lines). The check's own
contribution is the multi-file module whose size is spread across many mid-size files (the
`kibitzer`, `kibitzer::checkers` and `deno_node::ops` shapes).

## Known limits

- A directory holding one very large file is reported here and by `rust-file-size`.
- One-type-per-file directories (common in servo's DOM) can exceed the threshold without any
  tangle.
- A test-only file without a `#[cfg(test)]` on its `mod` line and not named `tests.rs` counts.

## Transcript replay

Not applicable: `check backtest` replays per-file checkers, and this is a whole-repo check.
