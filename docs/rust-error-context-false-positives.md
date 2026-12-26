# rust-error-context: backtest and known false positives

**Opt-in** (off by default). It was demoted on 2026-12-22 and re-measured on 2026-12-25 after a precision
pass; the fresh-repo sample still misses the owner's bar, so it stays opt-in. Enable it with the snippet in
[docs/rust-parity.md](rust-parity.md#opt-in) or `kibitzer check enable rust-error-context`.

Advisory, `**/*.rs`. Flags a `?` inside an anyhow-returning function when the operand is a
call to a well-known foreign fallible API (file/IO, parsing, process, network, or a path under `std::`, `serde_json::`, `toml::`,
`serde_yaml::`, `tokio::fs::`, `tokio::process::`) and the chain does not end in `.context(..)`, `.with_context(..)`,
`.wrap_err(..)`, `.wrap_err_with(..)`, `.map_err(..)` or `.ok_or*(..)`.

"Anyhow-returning" means the return type names `anyhow::`/`eyre::`, or is a one-argument
`Result<T>` in a file with `use anyhow::Result` (or an `anyhow::{.., Result}` import). Not
resolved: `type Result<T> = anyhow::Result<T>` aliases defined in another file. Skipped: `?`
inside closures/async blocks (return type unknown), tests (`#[test]`, `#[cfg(test)]`, `tests/`,
`benches/`, `examples/`), calls to same-file functions that already return anyhow, writes to
`stdout`/`stderr`, and bare path calls such as `index::read(..)` that only share a name.

Added in the 2026-12-25 precision passes (each has a unit test):

- Bare-name calls to a closure parameter, a local binding or any same-file function, and `self.f(..)` / `Self::f(..)`
  to a same-file function, are project code.
- A file whose code (not comments or strings) names `fs_err` or `walkdir` is silent for method calls and bare calls;
  `use fs_err as fs` also silences `fs::..` calls. An explicit `std::` path still fires.
- Reading `std::io::stdin()` is silent. A receiver word of `stdout`, `stderr`, `tty`, `term` or `terminal` is silent.
- Method names shared with project code fire only on an IO-looking receiver (file, path, fs, stream, socket, child,
  process, command, cmd, reader, writer, dir, pipe, ...): `read`, `write`, `open`, `create`, `connect`, `bind`,
  `accept`, `spawn`, `output`, `status`, `wait`, `metadata`, `copy`, `rename`, `remove_file`, `remove_dir(_all)`,
  `create_dir(_all)`, `read_dir`, `write_all`, `read_to_string`, `read_to_end`, `read_line`, `read_exact`,
  `set_permissions`, `canonicalize`, `set_nonblocking`, `send_to`, `recv_from`, `try_into`, `try_from`.
  `spawn`/`output`/`status`/`wait` also need std's argument count (none).
- `x.parse()` fires only as `parse::<primitive>()`; a bare `.parse()` is usually a project `FromStr`.
- Any `to_*` serialisation call other than `to_writer*` (for example `serde_json::to_string`, `toml::to_string_pretty`,
  `serde_yaml::to_string`), `current_dir` and `current_exe` are silent: there is no operand for context to name.
  `flush` is not checked at all.

## Backtest record (2026-12-25)

- **Baseline / head**: baseline = origin/master at `a7c8705` (the build before the first pass; the merge base is now
  `0cb6801`), head = this PR's final commit.
- **Command**: `scripts/corpus-backtest.sh rust-error-context --lang rust --repos <repos>`, run from an empty
  directory (the harness glob bug is fixed in PR 294).
- **Repos used for tuning (13, pinned)**: ripgrep `3fce3b5`, servo `7821ec2`, deno `60e01b1`, bevy `d2fc315`, nushell
  `ec48483`, uv `26bb5c7`, wasmtime `2984ebe`, fd `d5e5384`, helix `ffcec2e`, zellij `f9f665b`, atuin `1c0ee69`,
  cargo `02e765c`, zed `653d9b9`. Findings baseline -> final head: **602 -> 342**, uv 46 -> 18, wasmtime 63 -> 26,
  atuin 34 -> 18, zed 415 -> 248, deno 12 -> 10, helix 8 -> 4, zellij 16 -> 14, ripgrep 1 -> 0, nushell 1 -> 0,
  cargo 6 -> 4, servo, bevy, fd 0.
- **Fresh repos (never used for tuning, 8 with findings of 11 run)**: rust-analyzer `7a25ec2`, ruff `5efba1a`, mise
  `ea88107`, wezterm `5bd1a6a`, topgrade `7d07771`, cargo-deny `20320c6`, onefetch `e01dc56`, hyperfine `c516152`
  (delta, git-cliff and difftastic have no findings). Baseline build 447 findings, final head 251; 7 findings are new
  in the head because `parse::<primitive>()` is now recognised.
- **Judges**: the rubric (`rec_rubric.md` in the work dir) was fixed before judging. A new blind labeler, given only
  the rubric and a packet (enclosing signature plus 12 lines either side), judged every finding and was told to open
  project callee definitions. It opened about 7 definitions; xshell and duct were not in the local registry and were
  judged from memory.
- **Fresh sample**: at most 12 findings per repo, seeded, 72 findings from the 8 fresh repos (the pooled rate is
  unweighted across repos; it is a sample of 251, not a census).
- **Result, needs_discussion counted false**: 48 true positive, 19 false positive, 5 needs_discussion: **24/72 = 33.3%**
  false, Wilson 95% interval 23.5% to 44.8%. The upper bound is above the 40% bar, so the check is not promoted.
  Per repo (flagged-not-TP / sampled): rust-analyzer 8/12, cargo-deny 5/7, mise 4/12, ruff 3/12, wezterm 2/12,
  onefetch 1/3, topgrade 1/12, hyperfine 0/2.
- **Earlier evidence, superseded**: a 60-finding sample from the tuning repos gave 16.7% (upper bound 28.0%), but those
  repos were used to choose the heuristics. An independent census of 72 findings on nine other repos (starship, bat,
  zoxide, rustup, sccache, mdBook, nextest, just, yazi) reported by the PR reviewer gave 33 true positive, 30 false
  positive, 9 needs_discussion (upper bound 65.2%); this pass fixed the classes it found. The 2026-11-19 "0 of 13"
  was the author's own labeling of 13 findings with no independent check.

## Remaining false-positive classes (from the fresh sample, not fixed)

- **Command runners that name the command in their error** (xshell `cmd!(..).run()`, duct): 8 of the 19. The
  labeler judged this from memory; if xshell's error text did not name the command these 8 would be true positives.
- **Writes to a terminal passed as a writer** (`list(&mut std::io::stdout())`, serialising to a stdout handle held in a
  variable): 7. The receiver text does not say it is a terminal.
- **Test-fixture helper files** outside `tests/` and `#[cfg(test)]` (mise `src/testing.rs`): 2.
- **A caller that adds the context** one frame up (onefetch `Config::parse`), or an earlier `inspect_err` that logs the
  path (topgrade): 2.
- **Embedded or in-memory data parsed with no operand to name** (cargo-deny `from_utf8` on static bytes, wezterm
  gogh): 3 needs_discussion, plus a write to a pty `BufWriter`.
- **Project methods whose name is on the list** with an IO-looking receiver (zed's `fs.read_dir` already wraps with the
  path), a path-naming library other than `fs_err`/`walkdir`, and error types whose `Display` already names the input.
  These need the callee's definition; the checker is per file.

## Hand-built examples (all in the unit tests)

Fires: `std::fs::read("x")?`, `tokio::fs::read(..).await?`, `file.read_to_string(..)?`, `child.wait()?`, `cmd.output()?`,
`s.parse::<u32>()?`, `serde_json::from_slice(..)?`, `serde_json::to_writer(..)?`, a bare `read(a)?` with no local definition.
Does not fire: any chain ending in `.context`/`.with_context`/`.map_err`/`.ok_or*`, a typed-error function, closures,
tests, same-file functions and `self.f()`, closure parameters, `fs_err`/`walkdir` files (method calls), stdin reads,
`cmd.spawn(a, b)`, `x.parse(arg)`, `self.connection.write(q)`, in-memory serialisation, `current_exe`/`current_dir`.

## Known limits

- Recall is low by design: only foreign operations on the allow-list (`FOREIGN_FALLIBLE`,
  `src/checkers/rust_error_context.rs`) are checked.
- `type Result<T> = ..` aliases from another file are not recognised.
- The receiver heuristic is textual: a variable named `file` that is not a file still passes, and an IO value named
  `client` or `r` is not reported.
- The plan's configurable anyhow-type list (`inspect.json` options) was not built: detection is
  by return-type text and imports only.
