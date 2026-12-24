# `god-class` check: corpus results and known false positives

`god-class` (`src/god_class.rs`) flags a type only when WMC > 47, ATFD > 5 and TCC < 0.33 all
hold. The Go arm is opt-in; the Rust arm is on by default (see Rust, below). Go results are described
in the module's doc comment.

## Rust

The Rust arm (`src/rust_cohesion.rs`) runs under the same name. It judges inherent, non-test
methods; WMC uses the Rust complexity rules of `file-complexity-rust`; ATFD counts `(type, field)`
pairs read through a parameter or `let` whose struct type is written out; TCC uses `self.<field>`
accesses.

### Promoted to a Rust default (2026-12-24, v0.1.34)

Owner approval 2026-12-24: the 30-finding bar is waived because open-source corpora have had their
defects removed in review, so few findings are not evidence of a bad check. The default entry is
scoped to `**/*.rs` (`config::rust_checks()`), so the Go arm of the same name stays opt-in. Turn it
off with `kibitzer check disable god-class` or a `!glob` in `scope`.

**Hand-built examples** (generated, run with `kibitzer check architecture god-class <dir>`, release
build of this branch). Each type has 8 methods reading one `self` field each and 7 fields of a
foreign struct, so WMC > 47, ATFD 7, TCC 0.

| Shape | Result |
|---|---|
| plain `pub` methods; generic `G<T>`; foreign fields reached through a `let r: &Req` local; `#[derive]`/`#[cfg]` on the type; `async fn` methods | fires (5/5) |
| `pub(crate)` or private methods | silent: the model holds only plain-`pub` methods, a false negative |
| every method reads the same `self` field (cohesive state machine); big cohesive parser | silent |
| no foreign field reads; foreign reads through accessor calls (`r.a()`) | silent |
| trait-impl methods; associated functions without `self`; `#[cfg(test)]` module; `tests/` file | silent |
| builder with a setter per field; type with 3 methods; `macro_rules!`-generated type | silent |
| 12 facade methods sharing one `self` field | silent |
| enum with 12 `match` methods over a foreign struct | **fired before the fix below, silent after** |

Positives fire 5/5 and negatives are silent 14/14 on the final build. The enum row was the one real
defect found: TCC is 0 by construction for a type with no fields, so an enum can never pass the
cohesion gate. The Rust arm now judges only types declared with at least one field.

**Corpus run (2026-12-24, release build, `kibitzer check architecture god-class <repo>`)**, clones at
ripgrep `3fce3b5`, servo `7821ec2dd`, deno `60e01b1d`, and this repo.

| Repo | Findings before the enum fix | After |
|---|---|---|
| BurntSushi/ripgrep | 0 | 0 |
| servo/servo | 0 | 0 |
| denoland/deno | 3 | 2 |
| tstapler/kibitzer | 0 | 0 |

Triage of all three deno findings, **by the author of the change, not an independent labelling**:

- `TsServer` (`cli/lsp/ts_server.rs:37`, 28 methods, TCC 0.00): **false positive**. A single-variant
  enum that forwards one method per language-server request. Fixed by the enum exclusion.
- `Workspace` (`libs/config/workspace/mod.rs:540`, WMC 90, 43 methods, TCC 0.08): **true**. Six
  fields, and lint/fmt/test/bench config resolution, npm overrides, lockfile and `node_modules`
  policy all hang off one type.
- `SharedConn` (`libs/http_h1/conn.rs:288`, WMC 106, ATFD 20, TCC 0.28): **true, weakly**. The
  struct's own comment says the request-body reader and the response writer share it, and each
  operation has a `_with` and a `_with_scratch` twin.

After the fix: 0 false of 2 findings. 1 of 3 before it (33%, Wilson 95% interval 6%-79%); three
findings cannot show a rate, and the check's remaining evidence is the examples above. The earlier
2026-12-22 run reported 4 deno findings; `WorkspaceResolver`, the fourth, was not found on the
current deno clone (not investigated: the clone's revision then was not recorded).

`kibitzer check backtest god-class` (2026-12-24, 1864 transcripts, 1162 snapshots checked, 424
edits unreconstructable): no findings.

## Known false positives

- Request/response facades with one method per operation.
- Only plain `pub` methods are in the model (`pub(crate)` and private ones are not), so private
  helpers count toward none of the three metrics and a god class whose bulk is private is missed.
- A struct whose fields are all behind one wrapper type, or a tuple struct, may be skipped when the
  model records no named fields for it.
