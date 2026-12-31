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
repo (`tests/god_class_cli.rs`). `kibitzer check enable god-class` is repo-aware: when the repo has
`.go` files it adds a `god-class` entry scoped to Rust and Go to `.kibitzer/inspect.json` (an entry
replaces the scoped default by name, so Rust stays on and Go joins, but the TypeScript, JavaScript,
Java and Kotlin arms below stay off), and it is idempotent; with no `.go` files it
writes nothing and says the Go arm is opt-in. `kibitzer check disable god-class` adds the name to
`disabled` and also removes an explicit `god-class` entry (an entry survives `disabled`); on a repo
with `.go` but no `.rs` files it does not write a no-op `disabled`, so on such a repo `disable` with no entry changes nothing and adding `.rs` files later turns the Rust arm on (put `god-class` in `disabled` by hand to keep it off everywhere). A `!glob` in `scope` or a
`kibitzer:ignore god-class -- <why>` comment above the type also works (tested end to end).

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
ripgrep `3fce3b5`, servo `7821ec2dd`, deno `60e01b1d`, bevy `d2fc315`, nushell `ec48483`, zed
`51241d4` (shallow clone) and this repo. The build before this section's fixes (PR head `41e8dc5`) and the build after give the same
findings on every repo below.

| Repo | Findings |
|---|---|
| BurntSushi/ripgrep | 0 |
| servo/servo | 0 |
| denoland/deno | 2 (3 before the enum fix) |
| bevyengine/bevy | 1 |
| nushell/nushell | 2 |
| tstapler/kibitzer | 0 |
| zed-industries/zed | 10 |

Triage, **by the author of the change (deno, bevy, nushell) and an independent reviewer who is not
the author (zed, `Runner`), not a blind labelling**. The zed labels come from the reviewer reading
each type's declaration, fields and methods; they are weakly verified, and none was checked by
running the type's callers:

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

Zed (10 findings; the 10 reproduce from the 2026-12-24 clone above, with the same method counts the
reviewer recorded; fields/methods as read by the reviewer):

| Type | File | Fields / methods | Label |
|---|---|---|---|
| `Workspace` | `crates/workspace/src/workspace.rs:1700` | 71 / 179 | true |
| `Project` | `crates/project/src/project.rs:218` | 38 / 198 | true |
| `LspStore` | `crates/project/src/lsp_store.rs:4966` | 17 / 85 | true |
| `Pane` | `crates/workspace/src/pane.rs:399` | 39 / 79 | true |
| `AcpThread` | `crates/acp_thread/src/acp_thread.rs:3913` | 46 / 166 | true |
| `Repository` | `crates/project/src/git_store.rs:838` | 21 / 82 | true, weakly |
| `AgentPanel` | `crates/agent_ui/src/agent_panel.rs:1225` | 37 / 63 | weak: a UI controller |
| `ThreadView` | `crates/agent_ui/src/conversation_view/thread_view.rs:733` | 75 / 45 | weak: TCC 0.33 prints as `0.33 < 0.33`, borderline |
| `WorktreeStore` | `crates/project/src/worktree_store.rs:280` | 8 / 31 | false, weakly: an RPC-handler store; ATFD is probably protobuf request fields |
| `Database` | `crates/collab/src/db/queries/rooms.rs:7` | n/a / 19 | false, weakly: the `impl` is split across files and this finding sees only 19 methods |

Tally over all 16 findings (6 earlier + 10 zed): 9 true (deno `Workspace`, `Mesh`, `EngineState`,
`Session`, and zed `Workspace`, `Project`, `LspStore`, `Pane`, `AcpThread`), 4 true or weak
(`SharedConn`, `Repository`, `AgentPanel`, `ThreadView`), 3 false or weak (`Runner`,
`WorktreeStore`, `Database`). The 3 false or weak of 16 is about 19%. The sample is small, five of
the sixteen labels come from one reviewer's reading, and the bevy/nushell/deno labels are the
author's, so treat it as a rough rate, not a measured precision. The synthetic table above is the
only other evidence.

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

False negatives from how types are found: an `impl` on a `type` alias is not attributed to the
aliased struct, and a struct generated by `macro_rules!` is not in the model, so neither is judged.
When two structs share a name and the `impl` is in a third module, the `impl` cannot be attributed
to either, so it stays silent (`src/rust_cohesion.rs`, tested).

Other blind spots: only plain `pub` methods are in the model, so a type whose bulk is `pub(crate)` or
private methods, which is the usual shape of a Rust god class, is missed; and a tuple struct is
never counted as foreign data (a type reading `o.0` of a tuple struct gets no ATFD credit for it),
though a tuple struct is judged as the god class itself.

`kibitzer check backtest god-class` (2026-12-24, 1864 transcripts, 1162 snapshots checked, 424
edits unreconstructable): no findings.

## Known false positives

- Wide-API, low-cohesion types that are not a god class: a UI controller (`AgentPanel`), an
  RPC-handler store (`WorktreeStore`), or a database handle whose `impl` is split across files
  (`Database`). The "foreign data" ATFD counts can be message or ORM row fields rather than another
  type's state, and a type whose methods all dispatch one request each has TCC near 0 by shape.
- Request/response facades with one method per operation.
- Only plain `pub` methods are in the model (`pub(crate)` and private ones are not), so private
  helpers count toward none of the three metrics and a god class whose bulk is private is missed.
- A struct whose fields are all behind one wrapper type has few distinct `self` fields and is judged
  on those.

## Go arm: promotion triage (2026-12-25), stays opt-in

All 14 findings on kubernetes (12) and prometheus (2) were triaged and independently labeled blind:
2 true, 3 needs_discussion, 9 false; FP+ND 12 of 14 = 85.7%, Wilson 95% upper bound 96.0%, against the
40% limit. Genuine hits: `Kubelet`, `kubeGenericRuntimeManager`. False: test doubles and e2e helpers,
the CSI gRPC adapter, the scheduler plugin dispatch table, the PromQL evaluator, `headAppender`. Records:
`docs/backtest-triage/{kubernetes-kubernetes,prometheus-prometheus}/god-class.jsonl`; procedure and
reconciliation in `docs/backtest-triage/go-arms-2026-12-25.md`.
Caveat: the labelers used few tool calls (the isp labeler 4), so their reading was shallow, and "rubric written first, author labeled first" is the author's account, not verifiable from the repo.

## TypeScript, JavaScript, Java and Kotlin arms (opt-in, T3.6b)

The Go arm's walk now runs through the `LocalTypes` adapters (`src/local_types/`), so the same WMC,
ATFD and TCC thresholds judge classes in `.ts`, `.tsx`, `.js`, `.java` and `.kt` files. All
methods count, private ones included (TypeScript and JavaScript class methods are never `exported`,
so the check now asks for private symbols; the Go and Rust arms filter on `exported` to judge the
same methods as before, `src/god_class.rs` tests). Test files are skipped.

Off by default: the default entry is scoped to `**/*.rs`. Opt in with
`kibitzer check enable god-class --lang typescript` (or `javascript`, `java`, `kotlin`), or an
explicit `god-class` entry (unscoped, it reaches every ported language).

Ceilings, each a syntactic limit of the adapters: ATFD only sees a parameter or local whose type is
written out (`d: Data`, `Data d`, `val d: Data`), plus `new Data()` in TypeScript, JavaScript and
Java `var`, so untyped JavaScript parameters and Kotlin `val d = Data()` are invisible; a
cross-package qualified type is dropped, not guessed; closures and lambdas are scanned for ATFD as
part of the method, but WMC counts a TypeScript, JavaScript, Java or Kotlin lambda as its own root
(Go sums closures into the method), so branches inside `run { }` or an arrow function do not add to
it. Reads on standard-library types (`String`, `Throwable`, `File`, `Date`, ...) are not foreign
data; the lists are by name (`is_library_type`), so a user type reusing one is not counted either.
Overloads share one symbol id; each overload's body is judged, and the cohesion graph has one node
per id, so a class of one overloaded method is never a god class. Python has no arm: its field data
missed the recall bar (T3.2a).

Outside Go, a class is keyed by its file too: same-named nested classes (`Builder`, `Companion`,
`Impl`) in one package are separate classes, not one merged type. The Go arm keeps its previous
counting (symbols resolved by id, a method defined in two build-tagged files counted twice, a method
reading one field twice counted as cohesive with itself) so its output is unchanged; Rust has its own
TCC. A TypeScript generic parameter (`m<T>(x: T)`) or an unresolved alias still reads as a foreign
type, an untriaged false-positive shape.

Keyed-by-file backtest (2026-12-31, debug build, counts only, not triaged): apache/cassandra 89,
ktorio/ktor 2, angular/angular 28, android/nowinandroid 0. Go output on cli/cli,
prometheus/prometheus, prometheus/client_golang and prometheus/alertmanager is byte-identical to master.

An existing config whose `god-class` entry has no `scope` (what `check enable` wrote before these
arms) now also reaches the TypeScript, JavaScript, Java and Kotlin files. Scope it to `**/*.rs` and
`**/*.go` to keep the previous behaviour; entries written now are scoped that way.

Backtest (2026-12-30, release build, `kibitzer check architecture god-class <repo>`, counts only,
not triaged): apache/cassandra 90, angular/angular 26, ktorio/ktor 3, denoland/deno 2 (TypeScript;
its 2 Rust findings are unchanged), android/nowinandroid 0, eslint/eslint 0. No default-on claim.

Review-fix backtest (2026-12-30, debug build, same command, counts only, not triaged), before
this fix and after: apache/cassandra god-class 90 to 96, ktorio/ktor 3 to 2, angular/angular 26 to
25, android/nowinandroid 0 to 0. On cassandra the anchor of 19 kept types moved to the first
overload; 3 types dropped (`AccordTracing`, `ProgressBarrier`, `Transformer`, TCC 0.32 and
0.16 before, now at or over 0.33 with one node per id) and 9 are new (`BTreeRow` WMC=132, audit
`Builder`, `RouteJournalIndex`, `StreamingState` and five nested `Serializer`s whose heavier overloads or other files were
masked by the one-symbol-per-id lookup). Reading the last overload for every one was the cause of
both directions.
