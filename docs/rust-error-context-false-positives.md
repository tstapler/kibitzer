# rust-error-context: backtest and known false positives

**Default-on for Rust** (promoted 2026-12-25 after a precision pass; it was demoted to opt-in on 2026-12-22).
Turn it off with `kibitzer check disable rust-error-context`, or suppress one site with
`kibitzer:ignore rust-error-context -- <why>`.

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

Added in the 2026-12-25 precision pass (each has a unit test):

- Bare-name calls to a closure parameter, a local binding or any same-file function, and `self.f(..)` / `Self::f(..)`
  to a same-file function, are project code.
- In a file that mentions `fs_err` or `walkdir`, method calls are silent (their errors already name the path; the
  receiver type is unknown). An explicit `std::` path still fires.
- Reading `std::io::stdin()` is silent.
- A method name shared with project code (`read`, `write`, `open`, `create`, `connect`, `bind`, `accept`, `spawn`,
  `output`, `status`, `wait`, `metadata`, `copy`, `rename`) fires only when the receiver text looks like an IO object
  (file, path, fs, stream, socket, child, process, command, cmd, ...). `spawn`/`output`/`status`/`wait`/`parse` also
  need std's argument count (none, except `thread::Builder::spawn`).
- `serde_json::to_string`/`to_string_pretty`/`to_vec`/`to_vec_pretty`/`to_value`, `current_dir` and `current_exe`
  are silent: there is no operand for the context to name.

## Backtest record (2026-12-25)

- **Baseline / head**: baseline `a7c8705` (origin/master), head = this PR.
- **Command**: `scripts/corpus-backtest.sh rust-error-context --lang rust --repos <13 repos>`, run from an empty
  directory (the harness glob bug is fixed in PR 294), isolated HOME/XDG per repo.
- **Corpus (13 public repos, pinned commits)**: ripgrep `3fce3b5`, servo `7821ec2`, deno `60e01b1`, bevy `d2fc315`,
  nushell `ec48483`, uv `26bb5c7`, wasmtime `2984ebe`, fd `d5e5384`, helix `ffcec2e`, zellij `f9f665b`, atuin `1c0ee69`,
  cargo `02e765c`, zed `653d9b9`. The eight repos beyond the documented five were shallow-cloned for this run.
  servo and bevy have no findings.
- **Before/after findings** (baseline -> head): ripgrep 1 -> 1, deno 12 -> 11, nushell 1 -> 0, uv 46 -> 18, wasmtime
  63 -> 50, helix 8 -> 8, zellij 16 -> 15, atuin 34 -> 26, cargo 6 -> 4, zed 415 -> 329 (servo, bevy, fd 0 -> 0):
  **602 -> 462, 140 removed, 0 added** (per-repo `comm` of sorted `path:line` lines).
- **Sample**: all 12 findings on the documented five repos at the intermediate build, plus 60 drawn with a seeded
  shuffle (seed 777) from the other eight repos: 72 rows. The last fix (serialisation and process-state calls) removed
  12 of them, so 60 survive and are in the head set. The documented-repo rows are a census and the other rows a sample,
  so the pooled rate is unweighted; it is 60 of 462, not a census.
- **Judges and rubric**: the rubric was written before judging. The independent labeler is a second agent (an earlier
  74-finding labeler that did not open sources was discarded; its 35% was not used). This one never saw the author's
  labels and had to open the enclosing function and the callee's real definition where it lives in the checkout; it
  opened about 25 callee definitions and judged std/serde/tokio callees from knowledge. The author labeled separately.
  Both are in `docs/backtest-triage/<repo>/rust-error-context.jsonl` (verdict = the independent labeler's).
- **Rates on the 60 survivors, needs_discussion counted as false**:
  - independent labeler: 50 true positive, 8 false positive, 2 needs_discussion: **10/60 = 16.7%**, Wilson 95%
    interval 9.3% to 28.0% (upper bound 28.0%, bar 40%);
  - author: 53 true positive, 2 false positive, 5 needs_discussion: 7/60 = 11.7%, Wilson upper bound 22.2%.
  They disagree on 6 of 60: the independent labeler opened definitions the author had not (ripgrep's `ColorError`
  names the spec; zed's `RealFs::read_dir` and `update_crate_package_fields` already add context), called a stdout
  write and a test-fixture file false, and misread one operand that ends in `.context(..)`. The independent figure is used.
- **Ship rule**: owner's, 2026-12-24: Wilson upper bound <= 40% with a fresh independent labeler, 30-finding minimum waived.
  Met on the sample. Not met: a census of every corpus finding.
- **Old evidence**: the 2026-11-19 "0 of 13 false positives" was the author's own labeling of 13 findings (1 ripgrep,
  12 deno) with no independent check, and it is superseded by this record.

Still reported and false: a project method whose name is on the list and whose receiver text looks like IO (zed's
`fs.read_dir` already wraps with the path), a library that wraps errors with the path but is not `fs_err`/`walkdir`
(`atuin`'s `StopFile::create`), and error types whose `Display` already names the input (`ripgrep`'s `ColorError`).
These need the callee's definition; the checker is per file.

## Hand-built examples (all in the unit tests)

Fires: `std::fs::read("x")?`, `tokio::fs::read(..).await?`, `file.read_to_string(..)?`, `child.wait()?`, `cmd.output()?`,
`s.parse()?`, `serde_json::from_slice(..)?`, `serde_json::to_writer(..)?`, a bare `read(a)?` with no local definition.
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
