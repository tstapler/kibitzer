# `remove-middle-man` / `remove-middle-man-rust` — known false positives

Fowler's Remove Middle Man: a type whose methods almost all just forward to one of its own fields
adds indirection without behavior. `remove-middle-man` (Go, TS/JS) is opt-in and unchanged.
`remove-middle-man-rust` (`src/middle_man.rs`, extraction in `src/symbol_extract.rs`) is the Rust
port, **on by default for Rust** (decision D6 reversed by the owner on 2026-12-23, issue #228;
`docs/rust-parity.md`, "What changed"). Turn it off with `kibitzer check disable remove-middle-man-rust`.

## What it flags

A type with at least 3 counted methods where at least 80% are a pure forward to one named field:
`fn foo(&self, a, b) { self.inner.foo(a, b) }`, also through `return`, `?` and `.await`.

Counted methods are inherent `&self`/`self` methods outside `#[cfg(test)]`. Not counted, so they
neither help nor hurt the ratio: `impl Trait for X` methods (the trait forces the signature),
associated fns with no receiver (`new`), test code. Not a forward: a different callee name, extra,
missing or reordered arguments (`self.root.join("x")`, `self.api.bind(self.id, name)`), a deeper chain
(`self.a.b.foo()`), a call chained off a call, a closure, several statements. Skipped on purpose:
tuple-field newtypes (`struct W(Inner)`, the idiomatic way to hide or re-trait a type), forwards to a
field declared in the same file as a std container (`Vec`, `HashMap`, `String`, ...; a private-collection
wrapper such as `struct Stack { items: Vec<u8> }`), and type names
ending `Adapter`, `Wrapper`, `Proxy` or `Decorator`.

## Promotion evidence (owner rule 2026-12-23)

Public corpora have been through review, so a low count there does not count against a check, and the
ADR-006 30-finding sample is not required. The case for default-on rests on three things.

**(a) Hand-built examples** (unit tests in `src/middle_man.rs`, run through the real model pipeline).
Fires on: a facade whose methods all forward (3/3); the `return x;`, `x?` and `x.await` forms;
forwards of several parameters. Silent on: methods that add work (`+ 1`, a `let`, a second call);
mixed fields below 80%; deep chains, call chains and closures; forwards with extra or reordered
arguments; tuple newtypes; types with fewer than 3 methods; `*Adapter`-named types; trait-impl
methods; associated fns; `#[cfg(test)]` modules. `declares_self_receiver` is tested on each receiver form.

**(b) Corpus run** (2026-12-23, release build, `kibitzer check architecture remove-middle-man-rust`):

| Repo | First build | Final build |
|---|---|---|
| BurntSushi/ripgrep | 3 | 2 |
| denoland/deno | 4 | 0 |
| servo/servo | 4 | 2 |

Judged by the author, not independently. The first build matched any `self.field.call(..)`. Of its
11 findings, 3 were worth acting on and 8 were false. Seven of the false ones, and the rule each produced:

- `DenoDir` (14/15): `self.root.join("x")` builds a path, it does not forward. Fixed by requiring
  the callee to have the method's own name.
- `BrowserWindow` and `Dock` (deno, 22/27 and 4/4): `self.api.bind(self.window_id, name)` adds the
  window id, a handle-plus-id binding. Fixed by requiring the arguments to be exactly the method's
  parameters.
- `LayerManager` (servo): passes an extra `&mut ()`, wraps a `Box<dyn ...>`. Same argument rule.
- `Override` (ripgrep): `num_ignores` calls `num_whitelists` and the reverse, so it is not a forward.
  Same name rule.
- `IncrementalCache` (deno) and `HashMapTracedValues` (servo): tuple newtypes, an intentional wrapper.
  Fixed by skipping tuple-field delegation.

The 4 findings that remain, with this author's judgement:

| Finding | Verdict |
|---|---|
| servo `WebGLVertexArrayObject` and `WebGLVertexArrayObjectOES` (13/13 forwards to `array_object`) | Worth acting on: a pure facade. Mitigation to weigh: the DOM binding may need the outer type. |
| ripgrep `LineBufferReader` (4/5 to `line_buffer`) | Worth acting on, weakly: the type exists to pair a reader with a buffer. |
| ripgrep `DirEntry` (10/11 to `dent`) | False positive: the field is a private enum, so callers cannot "talk to it directly"; the wrapper is the public API. |

3 of 4 worth acting on (author's judgement). That is far too few to put a number on the rate. It
is also not evidence of a bad rate: no run produced a finding class the rules did not already
remove, and the 4 are all of the "type is a thin facade" shape the check is named for.

`kibitzer check backtest remove-middle-man-rust`, 2026-12-23: 1870 transcripts scanned, 1155
snapshots checked, 409 edits unreconstructable, no findings.

Re-run 2026-12-23 after the same-named-type fix: ripgrep 2, deno 0, servo 2, the same findings as
the final build, so the fix removed none of them. Re-run after the std-container field exemption
(review of PR #251): ripgrep 2, deno 0, servo 2, unchanged.

**(c) False-positive rate not demonstrated bad.** The only measured rate is the first build's
(8 of 11 false), which produced the three rules above; the final build's 1 of 4 is a sample too small to judge.
Decision: default-on, as an advisory check that cannot block, with a one-line off switch.

## Known false-positive classes still open

- A public type wrapping a private inner type or enum (`DirEntry`): the field is not reachable by
  callers, so the advice cannot be followed without widening the API. The extractor has no field
  visibility, so this is not detected.
- A type that must exist for a framework (a DOM binding, an `#[op2]` class) and cannot be removed.
- Forwarding through a `Box<dyn Trait>` or `Arc<dyn Trait>` field is dispatch, not a middle man; the
  field type is not read, so it is flagged when the forward is pure.
- Same-named types in different modules of one crate (`mod a { struct Error }`, `mod b { struct Error }`)
  were merged into one type, so their forwards were summed. Fixed: a type name declared more than
  once in a package is skipped (a missed finding, not a wrong one), as `anchor_rust_type_site` does.

## Suppressing

`kibitzer:ignore remove-middle-man-rust -- <why>` above the first delegating method (the anchor
line the finding prints), `disabled: ["remove-middle-man-rust"]`, or a `!glob` in the check's
`scope`; see `docs/suppressing-checks.md`.

## Go arm: promotion triage (2026-12-25), stays opt-in

All 7 Go findings (kubernetes 5, prometheus 2) were triaged and independently labeled blind: 7 false, 0
true; Wilson 95% upper bound 100%, against the 40% limit. Each is a deliberate wrapper: API-server
`rest.Storage` shims, a private `*os.File` adapter, a type injecting an extra argument, a renaming
adapter, an AST wrapper node, a decorator. The Rust arm's rules (same-named callee, exact parameters,
skip adapters and decorators) are not in the Go arm. Records:
`docs/backtest-triage/{kubernetes-kubernetes,prometheus-prometheus}/remove-middle-man.jsonl`; see
`docs/backtest-triage/go-arms-2026-12-25.md`.
Caveat: the labelers used few tool calls (the isp labeler 4), so their reading was shallow, and "rubric written first, author labeled first" is the author's account, not verifiable from the repo.
