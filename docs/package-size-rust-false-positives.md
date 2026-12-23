# package-size-rust: backtest and known false positives

Opt-in, advisory, whole-repo. The Rust sibling of `go-package-size`: it sums lines per module
directory and reports one above 2000 (the same threshold).

- A module directory is the direct `.rs` files of one directory inside a Cargo crate, plus the
  `foo.rs` that roots `foo/`. Child directories are their own modules.
- Not counted: generated files, `tests/`, `benches/`, `examples/` paths, `tests.rs`, `build.rs`,
  `#[cfg(test)]`/`#[test]` items, and files declared by `#[cfg(test)] mod name;`.
- Comments and blank lines count, as in the Go check.

## Enable

```json
{ "checks": [ { "name": "package-size-rust", "architecture_checker": "package-size-rust",
                "severity": "advisory" } ] }
```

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

## Judgment (by the check's author, so not an independent judgment)

30 shipped findings, seed 3, judged from the module's file list and file sizes, not by reading
every file. False positive: no file in the directory exceeds 1000 lines and each already holds
one concept, so a split would only move files around. **6 of 30 false positives (20%), Wilson
95% upper bound 37%.** The bound is under the ADR-006 40% bar, but promotion needs an
independent judge and an owner spot-check, so the check stays opt-in.

- False (6): `deno_npm_cache`, `servo-webxr-api`, `servo-base`, `servo-xpath`, the `servo-script`
  crate root and `servo-script-webgpu` (36 one-interface files).
- True (24): all others, for example `deno::lsp` (30687 lines, 31 files),
  `deno_napi` and `servo-script::event_loop`.

## Known limits

- A directory holding one very large file is reported here and by `rust-file-size`.
- One-type-per-file directories (common in servo's DOM) can exceed the threshold without any
  tangle.
- A test-only file without a `#[cfg(test)]` on its `mod` line and not named `tests.rs` counts.

## Transcript replay

Not applicable: `check backtest` replays per-file checkers, and this is a whole-repo check.
