# `god-class` check: corpus results and known false positives

`god-class` (`src/god_class.rs`) flags a type only when WMC > 47, ATFD > 5 and TCC < 0.33 all
hold. It is opt-in. Go results are described in the module's doc comment.

## Rust

The Rust arm (`src/rust_cohesion.rs`) runs under the same name. It judges inherent, non-test
methods; WMC uses the Rust complexity rules of `file-complexity-rust`; ATFD counts `(type, field)`
pairs read through a parameter or `let` whose struct type is written out; TCC uses `self.<field>`
accesses.

### Corpus run (2026-12-22, release build, `kibitzer check architecture god-class`)

| Repo | Rust findings |
|---|---|
| BurntSushi/ripgrep | 0 |
| denoland/deno | 4 |
| servo/servo | 0 |

**Judged by the author of the check, so this is not an independent labelling**, from the type's
method list: `Workspace`, `WorkspaceResolver` and `SharedConn` plausibly do too much; `TsServer`
is a request facade with one method per language-server request, so splitting it would not help.
**1/4 false (25%), Wilson 95% interval 5%-70%.** Four findings from one repo are too few to judge,
and the check stays opt-in.

`kibitzer check backtest god-class`, 2026-12-22 over 1843 session transcripts (1132 snapshots checked, 403 edits unreconstructable): no findings.

## Known false positives

- Request/response facades with one method per operation.
- Only methods exported at least to the crate are in the model, so private helpers count toward
  none of the three metrics.
