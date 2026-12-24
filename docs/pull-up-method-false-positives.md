# `pull-up-method` check — known false positives and tuning

`pull-up-method` (`src/pull_up_method.rs`, engine in `src/pull_up_common.rs`) is Fowler's *Pull Up
Method*: ≥2 direct sibling subtypes of one supertype declare a same-named, same-signature method with
an identical body, and the supertype does not declare it. Advisory, batch-only, on by default.

Bodies are sliced from source using `SymbolNode::line..=end_line` and compared after dropping
whitespace and comment-only lines. A method with no `end_line`, an unreadable file, or fewer than 2 body
lines is skipped. Works for every language that has methods in the model (Go, TS/JS, Java, Kotlin).

## What it requires

| Gate | Why |
|---|---|
| Body opener is the first line ending in `{` | A `{` inside a Go return type (`interface{}`) is not the body. |
| Signature text equal (Java/Kotlin: parameter-list text; Go/TS: `params`) | `params` is empty outside Go/TS/JS; without this, same-text methods with different parameter types matched. |
| Go: every use of the receiver is `recv.member` with `member` declared on the supertype | A Go base cannot see its embedder. Same text over `s.SummaryOpts` vs `c.CounterOpts` binds to different types (4/4 Go samples in the first run). |
| Skip bodies using an `UPPER_SNAKE` token | The constant may differ per class. |
| Skip members nested inside another function | They belong to an anonymous/local class but are attributed to the enclosing class. |
| Same-named siblings are skipped | They are copies of one class; supertype resolution by name is unreliable there (vscode `ClassBlueprintSearch`). |
| More than half of the supertype's direct subtypes share the method | Two of hundreds under a base like `Disposable` is not a missing common method. |
| Go subtypes must be in the supertype's package; tests/fixtures/unresolved edges ignored | Embedding a foreign type is composition. |

## Known false-positive patterns

| Pattern | Status |
|---|---|
| Identical text that resolves to different static members/types per sibling (other than the `UPPER_SNAKE` and Go receiver cases) | Not filtered; the model has no symbol resolution inside bodies. |
| Intentional per-type duplication (generated code, protocol/IDL boilerplate) | Not filtered; use `kibitzer:ignore`. |
| Private methods that would need to become `protected` | Reported; the refactor is still valid. |

## Backtest (release build, final; `kibitzer check architecture pull-up-method <repo>`)

Every hit was read against the source by one reviewer.

**Standard corpus**: cassandra 16, kubernetes 2, vscode 2; nowinandroid, servo, ripgrep, deno, stapler-squad 0. All 20 are
plausible pull-up candidates (duplicated shard loops in the two memtables, `ListType`/`SetType`, `Direct`/`Standard` readers,
TS `capabilities` getters, Go `SignPod`): **0/20**.

**Held-out Go repos** (not used to design any guard): argo-cd, caddy, trivy, containerd, etcd, docker/compose, syft, pack, cli, coredns (ten Go repos named before any of this check's output on them was seen). 1 hit (containerd `Commit` on the two Windows
snapshotters, identical bodies over the embedded `windowsBaseSnapshotter`), plausible: **0/1**. No held-out Java/TS repo
was available.

Combined **0/21**. Iterations on the way: the first build gave 92 hits with 5 of 14 sampled wrong (36%); the Go receiver
guard, then the guards in the table above, got to the current figures. Transcript replay: 0 over 1818 snapshots.

## Suppression

Add `kibitzer:ignore pull-up-method -- <why>` above the flagged line, or disable the check per repo
(`disabled: ["pull-up-method"]`); see `docs/suppressing-checks.md`.

## Rust

`pull-up-method-rust` is on by default for Rust from v0.1.35 (owner approval 2026-12-24; v0.1.34
shipped without it; opt out with `kibitzer check disable pull-up-method-rust` or
`disabled: ["pull-up-method-rust"]`). It is scoped to `**/*.rs`, so a repo with no Rust skips the model
build. Siblings are the `impl Trait for X` blocks of one local trait; the advice is a default method
on that trait. A method is compared only with methods of the same trait and the same whole
signature, with signature and body read from the syntax tree (tokens, not text layout, so a one-line
impl matches a formatted one). Silence a site with `// kibitzer:ignore pull-up-method-rust -- why` above
the method (end to end in `tests/pull_up_method_rust_cli.rs`).

### What it requires (Rust)

Each skip is a false-positive class an independent review found, where the suggested default method
would not compile or would change behavior.

| Skipped | Why (verified shape) |
|---|---|
| Trait already has a default; `#[cfg(test)]` impls; bodies under 2 lines or 2 statements; groups held by half of the implementors or fewer; same-named implementors | Variation points, platform copies, or noise. |
| Body or signature mentions `self`/`Self` | A default cannot see the implementor's fields, and `Self` is not the concrete type. This also covers return-type inference: `fn build(v: Vec<u8>) -> Self { v.clone().into() }` compiled per impl, but a default fails E0277 (`Self: From<Vec<u8>>`). |
| Body or signature names an impl-level type, const or lifetime parameter | `impl<T: Desc> Shape for A<T>` with body `T::describe()` gives E0433 when pulled up; `impl<const N: usize>` with `N * 2` gives E0425; `T: P` vs `T: Q` with `<T>::p()` call different traits; `size_of::<T>()`, `T::default()`. Real: rust-analyzer `Storage::sweep` (`crates/intern/src/gc.rs`). |
| Trait has associated types and the body or signature names one (`Self::Context`) | Each impl picks its own type. bevy `DlssFeature::suggested_jitter` (two different `Context` types); combine-4.6.9 `src/error.rs:871` `set_expected` (identical only because every impl has `type StreamError = Self`; E0308); rust-analyzer `Message::read` (relies on `type Buf = String`). |
| Trait has type arguments (`Conv<u8>`) | The body may fit one instantiation only. |
| Body names an all-caps identifier, now including single capitals (`K`) | Each module may define or import a different constant. |
| Body names a free function, macro, type or path that is not std/prelude, and an impl is not in the trait's own module | A moved body resolves in the trait's module: a private `helper` in `mod imp` gives E0425; cranelift-codegen-0.117.2 `src/isa/{aarch64,riscv64,s390x}/abi.rs` `gen_extend` names `Inst::Extend { .. }` where `Inst` is a different per-arch type (3 of 3 flagged before). Same-module impls still fire. |
| Body uses `write!`/`writeln!`, or calls a method that a trait declared in the repo or a non-prelude std trait provides (`write_all`, `hash`, `fmt`, ...), and an impl's module imports a trait the trait's own module does not | The method may resolve only through that `use`: an extension trait `Joiner` imported by `a.rs` and `b.rs` gives E0599 in the trait's file; `write!` to a `String` needs `use std::fmt::Write`. "Imports a trait" means a glob, `as _`, a repo trait, a std trait name, or an `*Ext` name; type imports are ignored, as are imports naming the trait, an implementing type, or something the method itself mentions. Limits: `use` paths are compared as text (`super::x::T` in two modules is "equal" though it can mean two items); the method check is by name (an inherent method sharing a repo trait's method name skips, an extension trait from an external crate whose name is not `*Ext` or a few popular ones is invisible); a `use` inside a function body travels with the body and is not counted. |
| A bare lowercase identifier in value position (`.map(helper)`, `vec![helper, v]`) that is not a local, parameter, nested item or prelude item | A function passed as a value is a free item just like a call: per-module `helper` gives E0425 when pulled up. Same module as the trait still fires. |
| Impls with differing `#[cfg(..)]` (impl, method, enclosing inline `mod`, or the `mod x;` declaration in the parent file; a module gated only by `feature = "x"` is not exclusive, since Cargo features are additive: wasmtime's `gc-null`/`gc-copying` heaps), or under platform directories/files (`windows`, `unix`, `macos`, `linux`, `wasm`, ...) | Only one copy exists per build. The parent declaration is found by the usual layout (`mod.rs`, `lib.rs`, `main.rs`, `dir.rs`); a `#[path]` module or unusual layout contributes no cfg. |
| Files with an `@generated` / `Code generated` header or under a `generated/` directory | fearless_simd `src/generated/*.rs` made 51 of the 55 registry hits. |

Known gaps (recall, not noise): a `where (): Trait` predicate (or any construct tree-sitter-rust cannot parse) anywhere in a file drops
the whole file from the model, because `file_facts.rs` returns `ModelSkip::ParseError` on any error node
(`src/file_facts.rs:294`); moxcms `Vector3fCmykLerp::interpolate` (2 of 3 identical marker-type impls) is missed this
way. Narrowing it means a partial-parse model shared by every architecture check, so it is not done here. Impls of
`Trait<A>` and `Trait<B>` (generic-trait arguments) are never grouped, and two traits with the same
name in one tree make the impl edge ambiguous (below).

Same-name-trait ambiguity: two traits with the same name in one tree (wasmtime's `winch` and `cranelift`
`TargetIsa`) leave the impl edge ambiguous, so cranelift's `page_size_align_log2` is silent when the
whole wasmtime tree is scanned and fires when `cranelift/` or the crate is scanned alone. A
`impl Trait for X` whose body is a single statement (servo `GenericDrawTarget::draw_surface_with_shadow`,
a `log::warn!` stub whose signatures also differ through `Self::SourceSurface`) is not flagged.

### Evidence

1. **Hand-built examples** (each run with `kibitzer check architecture pull-up-method-rust <dir>`).
   Fires: three impls with an identical 2-line `label(&self, n)` body; a generic method
   `put<T: ToString>`; a 3-implementor trait where two share a body (2 of 3); a one-line-per-impl
   layout; cranelift `page_size_align_log2` (`debug_assert_eq!(1 << 12, 0x1000); 12`, 3 of 5); wasmtime
   `write_gc_ref` (2 of 3). Silent: every row of the table above, each pinned by a failing-then-passing
   test in `src/pull_up_method.rs` (`rust_tests`).
2. **Independent corpus review** (fresh reviewers, 16 Rust repos plus ripgrep, servo, deno, kibitzer
   and about 2,600 registry crates). The first build produced 4 corpus findings: **1 true** (wasmtime
   `GcHeap::write_gc_ref`, `CopyingHeap`/`NullHeap`), **2 false** (bevy `suggested_jitter`, rust-analyzer
   `Storage::sweep`), **1 partial** (rust-analyzer `Message::read`). The registry sweep added
   combine `set_expected` and cranelift `gen_extend` (false) and 51 generated fearless_simd hits. The
   earlier "0 of 0, no demonstrated noise" was wrong: the check had never met these shapes.
3. **After the guards** (release build, same corpus): the 4 corpus findings drop to 1, wasmtime
   `write_gc_ref`; ripgrep, servo, deno, kibitzer and the other 15 repos report 0. Registry sweep:
   64 findings before, 1 after (cranelift-codegen-0.117.2 `page_size_align_log2`, true). The registry
   findings that disappeared were read against the source: rustls `fill` (a function-local `use` and a module-relative
   path), opentelemetry_sdk `batch_message_channel` (associated types), v8 `make_new_scope`
   (associated type and impl lifetimes) and cubecl `compile_instruction_trailing_zeros_scalar`
   (`Self`-typed signature) would not compile as defaults. Not every dropped hit was triaged;
   these are the four read.
4. **Cost**: the check was unscoped and built the whole model even with no Rust (62 s on
   kubernetes). With `scope = ["**/*.rs"]` the run short-circuits through `no_file_in_scope`.
