# `feature-envy` check — known false positives and tuning

`feature-envy` (Go, TypeScript, JavaScript, Java and Kotlin, `src/feature_envy.rs`, opt-in) and `feature-envy-rust` (Rust,
`src/rust_feature_envy.rs`, **on by default**) are Fowler's *Feature Envy* / *Move Function*: a
method that reads another type's data far more than its own. Advisory, batch-only, whole-repo.

## Rust rules (`feature-envy-rust`)

| Gate | Why |
|---|---|
| Inherent methods taking `self`; trait-impl methods and associated fns are skipped | A trait fixes a method's shape; an associated fn has no own state to compare. |
| Foreign reads are `param.field` on a **typed parameter** of another struct declared once in the repo | A value the method built itself (`let ctx = Ctx { .. }`) is scratch state, not foreign data. An ambiguous struct name is never counted. |
| Nested `fn` items are not part of the method | They are separate units (a helper `fn` inside a method was charged to it in the first build). |
| Reads of one struct only: that struct needs at least 5 distinct fields read, at least 33% of (foreign + own) | Reads spread over several parameters have no single Move target. |
| At least 4 field reads in total, at least 1 own `self` field | A method with no own state is a free-standing helper. |
| Receiver is not an orchestrator or delegation type (`*Builder`, `*Service`, `*Config`, ...) and the envied type has methods | Same lists as the Go check; a method-less record has no behaviour to move logic onto. |

Method calls are not counted: the Rust model has no call edges, so only field reads. A
`recv.field()` accessor call is never a read.

## Known false-positive patterns

| Pattern | Status |
|---|---|
| Field-by-field mappers and argument unpackers (`fn marker(&self, p: TimelineMarker) -> Reply`, building a cache key from an options struct) | Reported; a `From`/`into` impl is often the better home, so this is arguably the same advice, not a clean false positive. |
| Pairs of types that exist together (`ModuleMapData` and its snapshot data) | Reported. |
| Reads near the 33% bar (a 5-versus-10 method) | Reported; weakest findings. |

## Backtest (2026-12-23, release build, `kibitzer check architecture feature-envy-rust <repo>`)

Public corpora have been through code review, so low counts there are not treated as evidence of a
bad check (owner decision 2026-12-23); the ADR-006 30-finding sample was not required.

| Build | ripgrep | servo | deno |
|---|---|---|---|
| First (every typed `let` counted, reads summed across all types, nested fns included) | 0 | 16 | 34 |
| Final (parameters only, one envied type, nested fns skipped) | 0 | 10 | 29 |

Final run: 39 findings. 25 of the 29 deno findings are `cli/lsp/tsc.rs`, where each `TsJsServer`
method unpacks the same 5 fields of a `&DocumentModule` (specifier, media type, compiler options
key, scope, notebook URI) into one request call. That is one real design smell repeated 25 times,
not 25 independent defects.

Author-read triage of 10 of the other 14 (not independent; the other 4 were not read):
5 read as real envy (`layout_text_run`, `layout_into_line_items`, `pre_page_load`,
`start_synchronous_page_load`, `poll_write_response_with`), 4 are mappers or argument unpackers
(`Emitter::marker`, `WebGLShader::compile`, `Font::shape_text`, `create_child_permissions`), 1 is
unclear (`clone_package`). No finding was a misread of the code (a wrong type, a wrong receiver).
Because the sample is small and read by its author, this is evidence that the check is not
demonstrably noisy, not a measured false-positive rate.

Transcript replay (`kibitzer check backtest feature-envy-rust`): 0 findings over 1155 snapshots
(409 edits unreconstructable).

## Default-on decision

Default-on, by the owner's promotion rule of 2026-12-23: (a) the hand-built tests in
`src/rust_feature_envy.rs` show it firing on an envious method and staying silent on own-state
dominated, few-read, associated-fn, trait-impl, orchestrator, method-less-record and accessor-call
shapes, plus regression tests for the three post-backtest fixes (nested fns skipped, typed
parameters only, one envied type); (b) the corpus findings above are real design smells or debatable mappers, none a misread;
(c) no false-positive rate is demonstrated bad. Opt out with `kibitzer check disable feature-envy-rust`.

Known gaps: no call-based variant (no Rust call edges); typed locals other than parameters are not
seen; a field reached through a `for` binding or a closure parameter is not seen.

## Suppression

Whole-repo checks take no per-line directive on the flagged site other than
`kibitzer:ignore feature-envy-rust -- <why>` at the finding's `file:line`; or disable the check
(`kibitzer check disable feature-envy-rust`); see `docs/suppressing-checks.md`.

## TypeScript, JavaScript, Java and Kotlin (opt-in, T3.6a)

`feature-envy` runs the Go walk through the `LocalTypes` adapters with the same thresholds. Own
accesses come from the model's field data, foreign ones from typed parameters and locals (see the
ceilings in `docs/god-class-false-positives.md`), calls from the call edges. Test files are skipped,
and so are TypeScript/JavaScript `constructor`s and Java constructors: copying a parameter into the
new object is their job (mostly builder-copy constructors).
Getter-style access (`d.getA()`) is a call, not a field read, so a Java or Kotlin method that reaches
foreign data only through getters is not reported; calls count only for a type whose fields the
walker also saw read in that method.
A Kotlin `fun Foo()` inside `Foo` is a factory, not a constructor, and is judged. Overloads share an
id and their edges, so they are reported as one method at the first overload. Reads on
standard-library types are not foreign data (`docs/god-class-false-positives.md`).

`check enable feature-envy` resolves to `feature-envy-rust`, so these arms are enabled with an
explicit entry (`{"name":"feature-envy","architecture_checker":"feature-envy","severity":"advisory","scope":["**/*.ts"],"triggers":["batch"]}`).
An existing unscoped `feature-envy` entry (formerly the Go-only opt-in) now also reaches TypeScript,
JavaScript, Java and Kotlin; add a `scope` to keep it to Go. Same-named nested classes (`Row`,
`Impl`) are judged separately, keyed by file and declaration line, even two in one file.

Backtest at head (2026-12-31, debug build, `kibitzer check architecture feature-envy <repo>`, counts
only, not triaged): apache/cassandra 101, angular/angular 8, ktorio/ktor 8, android/nowinandroid 0.
Visitor classes (`AnimationAstBuilderVisitor`) read the node they visit by design and are an expected
false-positive shape, not yet in the orchestrator suffix list because that list is shared with Go.
Python has no arm (no field data). Test code is skipped by the same layout rules as `god-class`
(`docs/god-class-false-positives.md`).

TypeScript recall gaps (known limits, a review probe plus a re-run on this branch): a parameter typed
`Readonly<Data>`, and an arrow-function property (`calc = (d: Data) => ...`), are not judged; a
non-null assertion `d!.a` is not counted as a read of `Data`; a `static` method has no receiver, so it
is skipped by design. `.tsx` behaves like `.ts`.

Cassandra's count includes many nested `Serializer` classes (one per file, same-named): their
`serialize`/`serializedSize` methods read the object they serialize by design, an expected
false-positive shape alongside the visitors above.
