# `god-class` check: corpus results and known false positives

`god-class` (`src/god_class.rs`) flags a type only when WMC > 47, ATFD > 5 and TCC < 0.33 all
hold. The Go arm is opt-in; the Rust arm is on by default (see Rust, below). Go results are described
in the module's doc comment.

**What the Rust arm finds.** Types that read many fields of other structs' public data (ATFD > 5)
plus a few very large state objects. It does not find god classes in general: in an independent run
over the corpus, 43 types had WMC > 47, TCC < 0.33 and at least 20 methods, and only 5 of them
passed ATFD. Rust code reaches other types' data through accessor calls, which ATFD does not count.
See [Recall gap](#recall-gap).

## Rust

The Rust arm (`src/rust_cohesion.rs`) runs under the same name. It judges inherent, non-test
methods; WMC uses the Rust complexity rules of `file-complexity-rust`; ATFD counts `(type, field)`
pairs read through a parameter or `let` whose struct type is written out; TCC uses `self.<field>`
accesses.

### Promoted to a Rust default (2026-12-24, v0.1.35)

Owner approval 2026-12-24: the 30-finding bar is waived because open-source corpora have had their
defects removed in review, so few findings are not evidence of a bad check. The default entry is
scoped to `**/*.rs` (`config::rust_checks()`). The Go arm's findings are anchored to the type's first
`.go` file, so that scope drops them and the Go arm stays opt-in, including in a mixed Go and Rust
repo (`tests/god_class_cli.rs`). Go users opt in with a `checks` entry named `god-class` that has no
`scope`, as the same test does; `kibitzer check enable god-class` reports "already enabled by default"
and writes nothing. Turn the Rust arm off with `kibitzer check disable god-class` or a `!glob` in
`scope`; a `kibitzer:ignore god-class -- <why>` comment above the type also works (tested end to end).

Judged types: structs with at least one field, named or positional (a tuple struct's fields count as
`0`, `1`, ...; `self.0` reads are tracked). Enums and unit structs are skipped (TCC is 0 by
construction). Statefulness and the type's own fields are keyed by the package-qualified id, so a
same-named stateful type in another module, crate or language does not change a verdict. A type used
as foreign data is resolved by bare name only when that name is declared once among the Rust structs;
tuple structs do not count toward that ambiguity and are not counted as foreign data.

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

Positives fire 5/5 and negatives are silent 14/14 on the final build. These examples were built by the
author of the check to fit its rules, so they show only that rule 1 behaves as designed on synthetic
input, not how often real code looks like them. The enum row was the one real
defect found: TCC is 0 by construction for a type with no fields, so an enum can never pass the
cohesion gate. The Rust arm now judges only types declared with at least one field.

**Corpus run (2026-12-24, release build, `kibitzer check architecture god-class <repo>`)**, clones at
ripgrep `3fce3b5`, servo `7821ec2dd`, deno `60e01b1d`, bevy `d2fc315`, nushell `ec48483` and this
repo. The build before this section's fixes (PR head `41e8dc5`) and the build after give the same
findings on every repo below.

| Repo | Findings |
|---|---|
| BurntSushi/ripgrep | 0 |
| servo/servo | 0 |
| denoland/deno | 2 (3 before the enum fix) |
| bevyengine/bevy | 1 |
| nushell/nushell | 2 |
| tstapler/kibitzer | 0 |

Triage, **by the author of the change and an independent review round, not a blind labelling**:

- `TsServer` (deno, `cli/lsp/ts_server.rs:37`, 28 methods, TCC 0.00): **false positive**. A
  single-variant enum that forwards one method per language-server request. Fixed by the enum
  exclusion; it is not in the counts below.
- `Workspace` (deno, `libs/config/workspace/mod.rs:540`, WMC 90, 43 methods, TCC 0.08): **true**. Six
  fields, and lint/fmt/test/bench config resolution, npm overrides, lockfile and `node_modules`
  policy all hang off one type.
- `SharedConn` (deno, `libs/http_h1/conn.rs:288`, WMC 106, ATFD 20, TCC 0.28): **true, weakly**. The
  struct's own comment says the request-body reader and the response writer share it, and each
  operation has a `_with` and a `_with_scratch` twin.
- `Mesh` (bevy, `crates/bevy_mesh/src/mesh.rs:230`, WMC 270, ATFD 7, 123 methods): **true**.
- `EngineState` (nushell, `crates/nu-protocol/src/engine/engine_state.rs:140`, WMC 192, ATFD 18, 97
  methods): **true**.
- `Session` (nushell, `crates/nu-tui/src/session.rs:201`, WMC 177, ATFD 6, 59 methods): **true**.
- `Runner` (wasmtime, `cranelift/isle/veri`): **false or weak**. About 14 one-line setters plus one
  400-line `run()`, so it is a long-method smell, not a god class. Reported by the independent
  review round; not re-run for this section (wasmtime is not in the corpus clone set).

Of the 6 findings on these non-author repos, 5 are true (one weakly: `SharedConn`) and 1 is false or
weak (`Runner`). Six findings cannot
establish a precision; the remaining evidence is the synthetic table above.

**`WorkspaceResolver`.** The 2026-12-22 doc reported 4 deno findings, including `WorkspaceResolver`.
The 4th finding could not be reproduced on any build: master, this PR and the build that wrote that
doc each give exactly 3 findings on the local deno clone (2 after the enum fix), with
`WorkspaceResolver` absent. The cause (a different deno revision, or a different result of the older
build) is unknown.

### Recall gap

ATFD is the gate that silences most candidates. In an independent run, 43 types had WMC > 47,
TCC < 0.33 and at least 20 methods; only 5 passed ATFD (> 5 direct foreign-field reads through an
explicitly typed local or parameter). Examples that match by size but have ATFD 0 or too low: bevy
`World` (136 methods, ATFD 0), cargo `GlobalContext`, deno `CliFactory`, clap `Command`, cargo
`Workspace`. Rust code reaches another type's data through accessor calls (`r.a()`), which the check
does not count. So a quiet result is weak evidence that a repo has no god classes.

Other blind spots: only plain `pub` methods are in the model, so a type whose bulk is `pub(crate)` or
private methods, which is the usual shape of a Rust god class, is missed; and a tuple struct is
never counted as foreign data (a type reading `o.0` of a tuple struct gets no ATFD credit for it),
though a tuple struct is judged as the god class itself.

`kibitzer check backtest god-class` (2026-12-24, 1864 transcripts, 1162 snapshots checked, 424
edits unreconstructable): no findings.

## Known false positives

- Request/response facades with one method per operation.
- Only plain `pub` methods are in the model (`pub(crate)` and private ones are not), so private
  helpers count toward none of the three metrics and a god class whose bulk is private is missed.
- A struct whose fields are all behind one wrapper type has few distinct `self` fields and is judged
  on those.
