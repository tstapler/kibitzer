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

`pull-up-method-rust` is **opt-in**: `kibitzer check enable pull-up-method-rust` (or an `architecture_checker`
entry in `.kibitzer/inspect.json`). It was proposed as a default in #267, and rounds 4-13 hardened it to the
point that every compile break and behavior change found by independent review is silenced, but round 14
still found four open name-resolution classes (evidence item 15), so promotion is blocked on a real
name-resolution layer. The hardening stays: it is the correctness bar for opt-in too. Siblings are the `impl Trait for X` blocks of one local trait; the advice is a default method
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
| Body or signature mentions `self`/`Self`, including an inline format capture (`format!("{self:?}")`, `"{self}"`) | A default cannot see the implementor's fields, and `Self` is not the concrete type. This also covers return-type inference: `fn build(v: Vec<u8>) -> Self { v.clone().into() }` compiled per impl, but a default fails E0277 (`Self: From<Vec<u8>>`). |
| Body or signature names an impl-level type, const or lifetime parameter | `impl<T: Desc> Shape for A<T>` with body `T::describe()` gives E0433 when pulled up; `impl<const N: usize>` with `N * 2` gives E0425; `T: P` vs `T: Q` with `<T>::p()` call different traits; `size_of::<T>()`, `T::default()`. Real: rust-analyzer `Storage::sweep` (`crates/intern/src/gc.rs`). |
| Trait has associated types and the body or signature names one (`Self::Context`) | Each impl picks its own type. bevy `DlssFeature::suggested_jitter` (two different `Context` types); combine-4.6.9 `src/error.rs:871` `set_expected` (identical only because every impl has `type StreamError = Self`; E0308); rust-analyzer `Message::read` (relies on `type Buf = String`). |
| Trait has type arguments (`Conv<u8>`) | The body may fit one instantiation only. |
| Body names an all-caps identifier, now including single capitals (`K`), also one captured inside a format string (`assert!(m <= 10, "over {LIM}")`, `{m:>W$}`) | Each module may define or import a different constant.
| A static declared inside the body is not safe because of its case | Covered by the body-declared items row below: any item declared in a body silences the group. |
| The body declares any item: `static` (also `static mut`, in a block, closure or `if`), `thread_local!`, `struct`, `enum`, `union`, `type`, `trait`, `impl`, `mod`, `const`, a nested `fn`, or a `use` in any form (`use super::*;`) | A function-local `static` or `thread_local!` is one cell per copy, and a default method has one for all implementors; a local `struct P;` gets a new type identity (`TypeId::of::<P>()` is equal across impls after the move, A.run() == B.run() goes from false to true). A `use super::*;` in a body resolves one module up from where it was written: from the trait's root module it is E0433 ("this `super` would go above the crate root"). No name or path analysis: any item makes the group silent, a single capital such as a local `struct P;` included. Recall cost: bodies with a local `const` or helper `fn` no longer fire. |
| Body names a free function, macro, type or path that is not std/prelude, and an impl is not in the trait's own module | A moved body resolves in the trait's module: a private `helper` in `mod imp` gives E0425; cranelift-codegen-0.117.2 `src/isa/{aarch64,riscv64,s390x}/abi.rs` `gen_extend` names `Inst::Extend { .. }` where `Inst` is a different per-arch type (3 of 3 flagged before). Same-module impls still fire. |
| Body invokes any macro that is not a std one (`STD_MACROS`): a `macro_rules!` defined anywhere in the crate or file (same module included), a path-qualified macro, any unknown name | The check reads the tokens written in the body, never the macro's expansion, which may name `Self` (`Self::NAME`, `size_of::<Self>()` is E0277 or E0599 after the move), a location (`line!()`, `Location::caller()`), or a function-local `static`. Coarse by design: definitions are not analysed. Recall cost: a body using a crate-local macro never fires, even when the macro is a pure helper. |
| Body reads a tuple field in macro arguments (`format!("{}", w.0)`, `vec![w.0, 1]`, `w.0.1`) | `.<digits>` after a `.` is a field name like any other and goes through the private-member rule (E0616 after the move). Matching is by name, so `t.0.1` on an ordinary tuple also counts as a use of a private field named `0` or `1` elsewhere. |
| An impl's module imports something the trait's module does not (a trait, a glob, `as _`) that could supply a method the body calls (`write!` counts as `write_fmt`; `i32::from_str(..)` as `from_str`) | The method may resolve only through that `use`: an extension trait `Joiner` imported by `a.rs` and `b.rs` gives E0599 in the trait's file; `write!` to a `String` needs `use std::fmt::Write`; `BufRead::lines`, `Read::bytes`/`take`, `Seek`, `ToSocketAddrs`, `Hasher`, `Shl`, `OsStrExt::as_bytes`, `BuildHasher` all failed this way under the old fixed 38-name list. The rule has no per-method list: each such import is looked up by its last segment, in the repo's traits (the methods that trait declares), the repo's types (never a trait), the std traits (`src/std_traits.rs`, generated from the std sources by `scripts/gen-std-traits.py`), and anything else is an external crate's name that could be any trait, so the body may then call only prelude-trait methods (`map`, `collect`, `clone`, `to_string`, `len`, `count`, ... excluding names a non-prelude std trait also declares: `take`, `chain`, `by_ref`, `is_empty`). A repo trait is judged by its own method names even when they equal a std method (`Len::len`). `use super::*` / `use child::*` are followed through the repo's files (depth 3) and judged by what they bring; `use super::*` from a module directly under the trait's own module imports exactly what the trait sees and never skips. Imports naming the trait, an implementing type, or an all-caps constant are ignored. Limits: absolute `use` paths are compared as text (see the same-text-import row for the relative ones); a trait declared in a macro is the item-macro row's; an external crate's trait that reuses a prelude method name is invisible; a `use` inside a function body travels with the body and is not counted. |
| The impl's module declares a trait (no `use` needed) with a method the body calls | `trait Scale` next to the impl is in scope there, not in the trait's module: E0599 when pulled up. |
| One module binds a prelude, std-crate or primitive name the body uses and the other module does not bind the same way (`use std::io::Result;`, `type Result<T> = ..`, `struct Vec;`, `fn drop() {}`, `mod core {}`, `type u8 = u16;`, `extern crate alloc;`, a glob that might: `use std::io::*;`, `use Opt::*;` where `Opt` has a `Some` variant) | `Result`/`Option`/`Vec`/`Box`/`Ok`/`Some`/`Default`/`From`/`drop`/`core`... resolve to the binding in one module and to std in the other: `Result<u8>` with `io::Result` is E0107 when pulled up, a trait-root `struct Vec` is E0107, `fn drop(){}` E0061, `mod core` E0433, `use Opt::*` E0308. Both directions are checked: the impl's module binding something the trait's lacks, and the trait's module binding something the impl's lacks (an impl module that does `use super::*` of the trait's own scope sees the same names and never differs). A glob over an enum is read through the repo's enum variants (`Kind::*` with variants `Left`, `Right` is harmless to a body naming `Vec`); an enum outside the repo could bring any prelude name. Conservative: a body mentioning `Vec` only as `std::vec::Vec` also skips. Behavior changed with no compile error too: a trait-root `fn size_of` (99 for `size_of::<u32>()`), `type u8 = u16` (`200u8.wrapping_add(100)` is 44, then 300). |
| The trait's module declares a trait with a method the body calls (`trait Dbl { fn to_string(&self) }` implemented for `u32`), imports a trait or glob that could supply a called method (`use std::borrow::Borrow;` makes `rc_refcell.borrow()` E0282) and the impl's module does not | The same rule as the impl side, mirrored: the default body sits in the trait's module and sees its traits and imports. Judged like the impl-module imports (repo traits by their methods, std traits by `src/std_traits.rs`, anything else by the prelude-only list); `use super::*` from the impl module imports exactly what the trait sees. |
| A module with an item-position macro invocation (`shadow!();`, `imports!();`, `mk!();`; `thread_local!` and `compile_error!` are exempt), on the impl or the trait side, and the body mentions a prelude/std-crate/primitive name, calls a method an imported trait could supply, or reads a field | The macro can expand to `pub type Result<T> = ..`, `use std::io::Write;` or a private `impl P { fn secret(..) }`, which no scan of the written source sees. Expansion is never evaluated: the module's bindings are treated as unknown, and only bodies that use nothing it could bind still fire. |
| Body invokes a std-named macro (`vec!`, `format!`, `println!`...) and the trait's file or an impl's file defines a `macro_rules!` of that name, anywhere | A local `vec!` defined between the impl modules and the trait changes what the moved body means with no compile error (`vec![1, 2].len()` becomes 0). Std macros are no longer excluded from the macro-order rule either. |
| The impls and the trait are not in one crate target | A default method is compiled in the trait's crate: `crate::util::h` that `app` defines is E0433 in `base`; a `#![no_std]`, `#![forbid(unsafe_code)]` or differently-editioned `base` rejects `Vec`, `std::mem::swap`, `unsafe`, `u8::try_from` or `[1u32, 2].into_iter()` semantics; `build.rs` env (`env!("MYVAR")`) exists in one crate only; `src/bin/a.rs` and `src/bin/b.rs` each call their own `crate::helper`. The target is the root file reached by following `mod x;` declarations upward (`lib.rs`, `main.rs`, each `src/bin/x.rs`, each `tests/x.rs`); a file whose declaration cannot be found (`#[path]`, a `mod` inside a macro) is its own root. No body is judged crate-independent: the check stays silent across targets. |
| Before edition 2021, a body that names `TryFrom`/`TryInto`/`FromIterator` or calls `try_from`/`try_into`/`from_iter`, where an impl's module does not import the trait the way the trait's module does | The three joined the prelude in 2021: `u8::try_from(n)` is E0599 in an edition-2015/2018 trait module that lacks `use std::convert::TryFrom;`. The edition is read from the nearest `Cargo.toml` with a `[package]` (a missing key is 2015; `edition.workspace = true` follows a `[workspace.package]` at or below the scanned root; no manifest, or a workspace out of reach, counts as unknown and is treated as before 2021). A body that writes the trait out in full (`std::convert::TryFrom::try_from(n)`) is also skipped. |
| A crate that denies unused imports (`#![deny(warnings)]`, `#![deny(unused_imports)]`, `unused`, also `forbid`) and an impl module has an import the trait's module also has, which the body needed | The impl's copy is unused once the method moves, which the lint turns into an error. The level is read from the crate root, from `[lints.rust]`/`[workspace.lints.rust]` in `Cargo.toml` (through `lints.workspace = true` too), and from any `#[deny(..)]`/`#![deny(..)]` attribute in a file of the same package (a module file, `#[deny(unused_imports)] mod b;`); a deny anywhere in the package counts for the whole package. Other imports (`use super::Tr;` stays used by the `impl`) and crates that only warn still fire. Not visible: `RUSTFLAGS="-D warnings"`, CI `cargo clippy -- -D warnings` and `.cargo/config.toml` flags, so a crate that gets its deny only there can still be flagged and then fail. |
| A deny/forbid of a lint that depends on which names are in scope (`unused_qualifications`, `unused_imports`, `unreachable_pub`, `unused_results`, `single_use_lifetimes`, `elided_lifetimes_in_paths`, `explicit_outlives_requirements`, `rust_2018_idioms`, `unused`, `warnings`) and the trait's module already has an item or import named like a word of the body | `std::cmp::max(n, 3)` is fine beside the impls, but with `use std::cmp::max;` in the trait's module it is an `unused_qualifications` error there. Coarse: any name match counts, locals included. The unused-import row's crate-wide detection now uses this wider lint list. |
| The trait has a where clause; an impl has a where clause whose subject is not a bare impl type parameter (`where u8: Into<T>`); or an impl has any where clause and the body calls `.into()`, `.try_into()`, `.from()`, `.parse()`, `.collect()`, `.sum()`, `.product()`, `.default()` or `.unwrap_or_default()` | A predicate with a concrete subject fixes inference in the impl but not in the default body (`let y = 5u8.into();` is E0283 after the move), and a trait-level `where u8: Into<Self>` makes the default body infer `Self` (E0308). Coarse: bodies are not analysed. Recall cost: generic impls with where clauses rarely fire. |
| Two imports with the same text that name different items: a bare `use inner::Ext;` while the importing module or the trait's module declares its own `mod inner` (edition 2018+), `self::x`/`super::x` paths, or a `pub use` that brings a std/external item under a name a repo type also uses (`use crate::prelude::Write;` where `prelude` re-exports `std::io::Write` and another module has a `struct Write`) | The text matches but the items do not: `Vec<u16>` has `tw` through one module's `Ext` and not the other, `write_all` needs the std trait. Only absolute paths (`crate::`, `std::`, `core::`, `alloc::`) are taken as the same item; in edition 2015 a bare path is relative to the crate root and is too. A re-export from outside the repo makes the imported name unknown, so the body may then call only prelude-trait methods. |
| Trait declaration takes `self` by value (`fn consume(self)`, `mut self`, `self: Self`) with no `where Self: Sized` and no `Sized` in the trait head | A default body cannot take an unsized `Self` by value (E0277). `where Self: Sized`, `trait T: Sized` and `&self` still fire (a `self: Box<Self>` receiver names `Self`, so the `Self` rule skips it). A trait with other supertraits that imply `Sized` (`: Clone`) is skipped too (conservative). |
| Body invokes a bare macro that the trait's module defines textually after the trait | `macro_rules!` is scoped by text: the default body sits before the definition (E0433/E0423 "cannot find macro"). A macro defined before the trait still fires. |
| Body uses a method or field whose name a private (or `pub(super)`/`pub(in ..)`) member declares, or a `crate::` path through an item only part of the crate can name, where an impl can reach it and the trait's module cannot | `pub use m::W; trait Op { fn run(&self, w: &W) -> u8; }` with `mod m { struct W { v: u8 } impl W { fn secret(&self) .. } .. impls .. }` gives E0616/E0624 after the move; `crate::a::helper(n)` with a private, `pub(self)`, `pub(in crate::a)` or `pub(super)` (from a nested module) `helper`, a private `mod u` or `struct Priv` in `a` gives E0603. The scope is read from the visibility (`pub(super)` is the parent of the declaring module, `pub(in crate::a)` is `a`), so `pub(super)` of a module directly under the crate root still fires. Fields and methods are matched by name (the receiver's type is not inferred) and path items by the names after `crate::`, so an unrelated private `len` in the same subtree also skips; `pub` and `pub(crate)` never skip. |
| Any word in a macro's arguments other than a literal, an operator, a hard keyword (`as if else match while loop in return break continue true false`), a member or path tail after `.`/`::`, a parameter of the method, or a top-level `let` binding of the method body that is declared before the macro and bound exactly once in the whole method (`vec![h; 2]`, `assert!(!ok(m))`, `vec![m as u64]`, `vec![Some(m)]`, `format!("{}", std::cmp::max(m, 1))`, `vec![(1..3).map(|x| x + m).count()]`, a nested macro, `vec![union(m)]`, `vec![cnt = m]`) | Macro arguments are bare tokens, so nothing is guessed: any other word may be a free function, constant, static, import or edition-dependent keyword (`union`, `default`, `gen`, `write`, `print`, `async`, `dyn`, `await` are function names in some editions) that resolves per module, and is judged like a call outside a macro (silent unless the impls sit in the trait's own module). Only a `name = value` after a `,` in a format-family macro is a label. Recall cost: any macro argument that names a std path, a prelude constructor, a closure or a block-bound name makes the group silent, even though nearly all of those are safe. |
| A name bound anywhere in the body (parameter, `let` at any depth, closure parameter, `for`/`if let`/`match` binding, nested `fn`) that the body also uses as a plain callee or a path head (`let zed = zed(m);`, `{ let zed = 1; } zed(m)`), or that a module declares as a function, constant, static or `use` leaf, where the impl is not in the trait's module | Which of the binding and the module-level (or glob-imported, `use path::*`) function a use means depends on scope and order, which are not modeled, so any name that is both bound and called is treated as free (E0425 when the trait's module lacks it). Recall cost: a local that shadows a name only the body itself calls is silent. Struct, enum and module names are a different namespace and do not count. |
| Body casts to a function pointer (`f as fn() -> u32 as usize`) or invokes `dbg!` | Code addresses differ per copy and `dbg!` prints its line. A panic's location inside a moved body (a hook that prints `info.location()`, an unwrap message line) also changes and is not detected: the two behavior differences the round-6 reviewer's set still shows.
| Impls with differing `#[cfg(..)]` (impl, method, enclosing inline `mod`, or the `mod x;` declaration in the parent file), or under platform directories/files (`windows`, `unix`, `macos`, `linux`, `wasm`, ...) | Only one copy exists per build. The parent declaration is found by the usual layout (`mod.rs`, `lib.rs`, `main.rs`, `dir.rs`); a `#[path]` module or unusual layout contributes no cfg. |
| Impls that all share one `#[cfg(..)]` gate on the impl or the method (`#[cfg(feature = "f")]`, `#[cfg(unix)]`) | The default method would move into an ungated trait: a body naming a gated helper or `std::os::unix::..` then fails to build in the default-feature or Windows build (E0425/E0433). A module gated only by `feature = "x"` (inline or `mod x;`) is the exception and still fires, since Cargo features are additive and the body can only use what every build has (wasmtime's `gc-null`/`gc-copying` heaps). |
| Body names an item or import written under a `#[cfg(..)]` in the impl's file or the trait's file | `#[cfg(feature = "f")] fn helper` or `#[cfg(feature = "f")] use std::collections::BTreeMap;` exists only when the gate holds. Names are matched by text across the whole file, so an unrelated gated item of the same name also skips. `#[cfg(test)]` is not a gate. |
| `super::x` inside a macro's arguments (`vec![super::h(n)]`, `assert_eq!(m, super::K)`, `matches!`, `format!("{}", super::probe())`) | A `super` path is relative to the module it is written in, and macro arguments are bare tokens: it is judged like the same path outside a macro (a free item per module). |
| The impl's signature text differs from the trait's declaration (a renamed or underscore parameter, `mut n`, a pattern parameter, differing generic or lifetime names, `where` versus inline bounds) | The default body takes the trait's parameter names and generics: `fn run(&self, count: u32)` in the trait and `n` in the body is E0425. Compared token by token with whitespace removed; an extra trailing `where` clause on the trait is accepted. |
| The impl, its method, or an enclosing module carries `#[allow(..)]`/`#[expect(..)]`, and a `deny`/`forbid` is written in the manifest (`[lints]`) or in any file of the package (a coarse approximation: it is treated as crate-wide, so it over-skips) | The lint attribute is lost when the body moves into the trait, so a denied lint (`unused_variables`, `deprecated`, `unsafe_code`) fails the build. A crate with no deny, or an impl with no allow, still fires. A `cfg_attr(.., deny(..))` at the root also counts. |
| The impl's module `use`s the trait's bare name from outside the crate (`use std::fmt::Display;`, `use core::..`, `use ::std::..`, a nested `{self, Display}`, a rename to the name, a glob such as `use std::fmt::*;` or `use serde::de::*;`, any path that is not `crate::`/`self::`/`super::`), the name is also bound by a `pub use` of an external path anywhere in the file, or the name is a well-known std/core trait (`Display`, `Debug`, `Error`, `Iterator`, `Default`, `From`, `Add`, `Write`, ..) that the impl's module does not import from the crate and that is not defined in that module | Impls are grouped by the bare trait name in `impl X for A`; with a local `trait Display` elsewhere, the impls of `std::fmt::Display` looked like implementors of the local one, and the suggested default method on a trait the repo does not own is impossible (E0046 after removing the methods). Impls spelled with a path (`impl fmt::Display`, `impl ::std::fmt::Display`) were already ungrouped. Coarse: a 2018 relative `use render::Display;` also counts as foreign. A trait the repo does not define is never a candidate. |
| The impl's trait does not provably resolve to the local trait of that name: the impl is not in the module that declares the trait and no `use` in its module resolves, by walking `crate::`/`self::`/`super::` paths through the module tree, to that module (a glob counts only when its target is that module itself, not a re-exporter), and the name is either a well-known std/core/alloc trait (the full prelude and the trait names of `fmt`, `io`, `hash`, `ops`, `iter`, `convert`, `borrow`, `marker`, `cmp`, `str`, `error`, `any`, `future`, `sync`, `net`, `time`, `collections`, ..) or is imported from outside the crate anywhere in the repo (`pub use serde::Visitor;`) | `use super::Hasher;` where `super` has `use std::hash::Hasher;`, `use crate::Hasher;` over `pub use std::hash::Hasher;`, `use crate::prelude::Hasher;` and `use super::*;` all name `std::hash::Hasher`, to which no default method can be added (E0046 after removing the methods). The previous rule counted any `crate::`/`self::`/`super::` path as local. Prelude traits (`ExactSizeIterator`, `Extend`, `ToOwned`, `FromIterator`, `Unpin`) need no `use` at all. Recall cost: a local trait re-exported through a prelude module and named like a std trait never fires. |
| A `deny(..)`/`forbid(..)` in effect at the trait (crate root, every ancestor `mod` declaration and file, the trait's own module and the trait item, including `#![forbid(unsafe_code)]` inside `pub mod t { .. }` and `cfg_attr`) that is not also in effect at every impl | A default method is checked under the trait's levels: `unsafe { .. }`, an unused variable or an unused `Result` that passes at the impl fails at the trait. Only the lint levels written in source are compared; `RUSTFLAGS` and CI `-D warnings` are not read. |
| An impl or an impl method carries an attribute other than any `#[inline(..)]` form (`#[inline]`, `#[inline(always)]`, `#[inline(never)]`), `#[must_use]`, `#[doc]`, `#[cfg]`, `#[allow]`, `#[expect]` (`#[track_caller]`, `#[cfg_attr(.., track_caller)]`, `#[tracing::instrument]`, `#[mycrate::hook]`) | The attribute changes behavior (panic locations, spans, wrappers) and would be lost or applied to every implementor. The finding text tells the author to carry `#[inline]`/`#[must_use]` over. |
| `#![no_implicit_prelude]` on the trait's module, an impl's module or any ancestor | Prelude names resolve differently across the moved body. |
| `no_std` in the crate root's attribute chain (`#![no_std]`, `#![cfg_attr(<any condition>, no_std)]`) or in an impl module's chain, and the body has any method call, any macro outside `core`'s prelude (`assert*`, `debug_assert*`, `matches`, `panic`, `unreachable`, `unimplemented`, `todo`, `concat`, `stringify`) or any capitalized name (`m.to_string()`, `format!(..)`, `String::new()`); the core-macro exemption keeps the cranelift `page_size_align_log2` finding (a `debug_assert_eq!` and a literal in a `no_std` crate) | In a `no_std` crate `to_string`, `format!`, `vec!` and `String` exist only through per-module `use alloc::..` imports, which the check cannot attribute to a call; moved to the trait's module the call is E0599 or "cannot find macro". Coarse by design, no name matching. Recall cost: under `no_std` only bodies of literals, operators, keywords, parameters, `let`s and core prelude macros fire. A std crate, a feature-gated std crate without `no_std`, and the wasmtime `write_gc_ref` shape (std-only impls) are unaffected. |
| Body mentions `Location` or `caller` (`std::panic::Location::caller().line()`), or declares a nested `fn` item (cast or called) | `Location::caller()` reports where the code is written, like `line!`; a nested `fn` has a code address and a name that move with the body. |
| Body invokes `line!`, `column!`, `file!`, `module_path!` or `dbg!`, in any path form (`core::file!()`, `std::line!()`, `::std::dbg!(..)`, `alloc::..`; every macro path is reduced to its last segment), or mentions `type_name`/`type_name_of_val` | These report where the code is written; the moved body reports the trait's position or type. No compile error, different output. Recall cost: a body whose impls and trait share one file and module is skipped too. |
| Files with an `@generated` / `Code generated` header or under a `generated/` directory (below the scanned root only: a checkout that itself lives under `generated/` or `linux/` is ordinary) | fearless_simd `src/generated/*.rs` made 51 of the 55 registry hits. | The same checks apply to the file that declares the trait, so advice never targets a file that regeneration overwrites: markers also read `automatically generated`, `auto-generated`, `DO NOT EDIT`, `Code generated`, prost, bindgen, tonic and protobuf in `//`, `/* */` and `#` header lines (first 10), and the directory list is `generated`, `gen`, `out`, `OUT_DIR`, `third_party`, `thirdparty`, `external`, `deps`, `vendored`, `vendor`.

Known gaps (recall, not noise): impls written with a qualified trait path (`impl crate::Shape for A`) are never grouped because the model's impl edge keeps the path text and does not resolve to the trait symbol (changing that is a model-wide change). Path calls on prelude types (`Vec::from_iter`, `String::from_str`) are not treated as method calls for the import rule (only built-in primitive paths are). The by-value `self` and private-member rules are by name, and a body mentioning a prelude name through a longer path skips if the module shadows it. `use super::*` more than three levels or through an inline child module is treated as an unknown glob.
Others: a `where (): Trait` predicate (or any construct tree-sitter-rust cannot parse) anywhere in a file drops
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
4. **Round 3: compile-checked fixtures** (an independent reviewer's 138 fixture pairs; each `before`
   crate is run through `kibitzer check architecture pull-up-method-rust`, and where it fires the
   suggested pull-up is applied by hand and run through `cargo check`). At d7473f8: 75 fixtures fired
   and 31 did not compile after the pull-up (std-trait imports k01-k19/j01/j10, shadowed prelude
   names h09/h10, by-value `self` f33/h02, a macro defined after the trait f13/h13, private members
   m01/m02/h21, `Len::len` h31, and the invalid `h20`). After this round: 45 fire and 44 compile
   (`h20` fires but its own `before` does not compile: it imports a missing `crate::cfg`). Silent
   again that compiled before (recall cost, all conservative): f43 (a module-local `struct Vec` with
   the body naming `std::vec::Vec`), h30 (a trait declared in the impl module whose method name
   equals a prelude one), k24 (`use std::default::Default`). Newly firing and compiling: f50
   (`use super::*` from a module directly under the trait's), j24, j27. Real shapes: wasmtime
   `write_gc_ref` and cranelift-codegen-0.117.2 `page_size_align_log2` still fire (their bodies use
   only a `pub` method, std macros and literals); the pull-ups could not be built with cargo here
   (`capstone` and wasmtime's dependency set are not in the offline registry), so those two are
   read, not compiled. Corpus and registry before/after d7473f8: the 20 repos report the same
   findings (1: wasmtime `write_gc_ref`; 0 elsewhere), and the registry sweep (2,592 crates) reports
   the same single finding.
5. **Round 4: scope, edition, crate-target, privacy, same-text-import and macro-expansion classes**
   (`scripts/pull_up_compile_check.py`, 131 fixture pairs in `scripts/pull_up_compile_fixtures.py`:
   A trait-module scope 30, B edition prelude 13, C cross-crate 13, D privacy 18, E same-text
   imports 7, F macro-expanded items 7, G deny-unused 4, K known-good and controls 39). Each fixture
   is a `before` crate and a hand-applied `after` crate; the harness runs
   `kibitzer check architecture pull-up-method-rust`, then `cargo check --offline --all-targets` on
   both sides, and for fixtures with a probe example compares stdout (a change with no compile error
   still counts as a failure). Run it with
   `python3 scripts/pull_up_compile_check.py --bin <kibitzer> --out <dir> --jobs 6`.
   - Before (e739fa6): 110 of the 131 fixtures fired; **45 were bad, 41 not compiling and 4
     compiling with changed output** (every class A to G reproduced, including `Borrow`, `type Result`,
     `use Opt::*`, `mod core`, a local `vec!`, `type u8 = u16`, `u8::try_from` in edition 2018,
     cross-crate `crate::` paths, `pub(super)`, macro-generated private methods, a same-text
     `use inner::Ext;`, a `pub use` of `std::io::Write` next to a repo `Write`, `shadow!();`,
     `imports!();`, and `#![deny(warnings)]`).
   - After: 64 fire and all 64 compile with identical probe output; 62 are silent because the
     pull-up would not compile or would change output; **5 are silent although the pull-up was
     fine (recall cost, all conservative)**: A18 (a std-named `vec!` defined after the trait, which
     the file-wide macro rule does not order), B13 (edition 2018 body that writes
     `std::convert::TryFrom::try_from` in full), C10 (impls in `app`, trait in `base`, std-only body:
     any cross-crate group is silent), C12 (the same split with edition-2018 imports in both) and
     F06 (an item macro that only expands to a `use` of the trait). 0 bad, 0 invalid.
   - Corpus and registry sweep (same 9 repos plus 2,592 registry crates before and after, run with
     `kibitzer check architecture pull-up-method-rust <dir>`): 1 finding before and 1 after, the
     identical cranelift-codegen-0.117.2 `page_size_align_log2` line. A trace build showed only 8
     groups reach the late guards in the whole sweep (7 blocked by guards that already blocked them
     before: rustls `fill` x5, object_store `sign`, cranelift `gen_extend`; 1 passes), so the sweep
     shows no recall loss but is a weak recall signal; the fixtures are the real measurement.
     wasmtime is not cloned on this machine, so `write_gc_ref` was not re-run end to end; its shape
     (a `pub` method, std macros, literals, one crate target) is the control pair in the unit tests
     and fixtures K01 to K39.
   - Unit tests: every new guard has a failing-then-passing test with a positive control in
     `src/pull_up_method.rs` (`rust_tests`), `src/pull_up_rust.rs` and `src/pull_up_crate.rs`, and a hand-run mutation pass over 20 mutants of the new rules (flipping a direction, a comparison or a
     lookup) is killed by those tests, except one equivalent mutant (the trait-side `<item>` check,
     which the impl-side check already covers).
   - Known gaps, left silent or unmodeled: the edition is read only from `Cargo.toml`
     (`edition.workspace = true` follows a workspace at or below the scanned root; a workspace above
     it counts as unknown, so a pre-2021 body using the three prelude traits goes silent); a
     `#![deny(unused_imports)]` anywhere in a crate-root file, including one in a comment, makes the
     deny rule apply; a `#[path]` or macro-declared module is its own crate root, so its impls never
     group with the trait; fields and private methods are matched by name, not receiver type;
     macro-expanded items are never evaluated; `cfg_attr`-gated lints are not read. Build-script
     env and `cfg` flags are covered only by the crate-target rule, not individually.
6. **Round 5: names inside macros, cfg gates, signatures** (an independent reviewer's 260 fixture
   pairs, built against 89e7969, re-run with the same harness on this change; the 131 round-4
   fixtures were re-run too).
   - Defects found: identifiers captured inside format strings were invisible to the `self`,
     all-caps and free-item rules (`assert!(m <= 10, "over {LIM}")`, `{tag}`, `{m:>W$}`,
     `format!("{self:?}")`: E0425 or E0277); `super::` inside macro arguments was not read as a
     module-relative path (`vec![super::h(n)]`: E0433); impls that all shared one `#[cfg(..)]` gate
     moved into an ungated trait (E0425/E0433), as did a body naming a gated helper or import.
     Smaller: a trait/impl parameter or generic name mismatch (`count` versus `n`), a lost
     `#[allow(..)]` under a crate `deny`, and `line!()`/`type_name_of_val` reading their position.
   - Before (89e7969): 130 of 260 fired; 34 did not compile or changed output after the pull-up
     (3 more fired on fixtures whose own `before` does not compile). After: 84 fire, 0 break, 168
     are silent, and 8 fixtures are invalid on their own (`before` fails `cargo check`).
   - Recall cost on the reviewer's set: 9 fixtures that compiled and fired before are now silent:
     `file!`/`column!`/`type_name_of_val` bodies (c02, c04, c05, k03, k08) and trait/impl signature
     text differences that happen to be harmless (`where` versus inline bounds, an alias, a
     differently named lifetime: h05, h06, h08, h09). 84 of the 93 compiling fires stay.
   - Round-4 fixtures on this change: 64 fire (all compile, same probe output), 62 silent because
     the pull-up breaks, 5 silent although it was fine (A18, B13, C10, C12, F06), 0 bad.
   - Corpus and registry (the same 9 repos plus 2,592 crates): 1 finding before and after, the
     cranelift `page_size_align_log2` line; see item 5; the cranelift `page_size_align_log2` shape (a `pub` method,
     std macros, literals, unchanged signature) still fires, and a feature-gated module of std-only
     impls still fires (wasmtime `write_gc_ref`), pinned by unit tests.
   - Unit tests: a failing-then-passing test with a neighbour that still fires per defect, and a
     hand-run pass of 15 mutants of the new rules (each guard removed or inverted) all killed.
   - Known gaps: format-string captures are read only in the listed macros (`format`, `print*`,
     `eprint*`, `write*`, `panic`, `assert*`, `debug_assert*`, `unreachable`, `todo`,
     `unimplemented`, `format_args`, `log`/`tracing` level macros, `bail`, `anyhow`, `ensure`); a
     user macro that forwards to `format!` is not. `cfg_attr(.., allow(..))` counts as an allow. The
     cfg-item rule matches names by text, so it over-skips.
7. **Round 6: guessing inside macro tokens** (an independent reviewer's 446 pairs built against
   3259cf6, plus the round-5 260 and the round-4 131).
   - Defects: `token_tree_names` read a unary `!` as a macro bang and a call as `name (` only after
     `(`/`[`/`,` (`assert!(!is_valid(m))`, `vec![h as fn(u32) -> u32]`, `vec![h; 2]`); locals were
     one body-wide set, so `let zed = zed();` or a closure parameter named like a module function
     hid the call; lint levels set in `Cargo.toml`, a module file or on a `mod` were invisible to the
     deny rules; `write!` nested in another macro, `dbg!` and fn-pointer casts were not handled.
   - Fix: the guess is replaced by one conservative rule (see the table row on macro arguments);
     a local that shares a name with a module-level function, constant, static or `use` leaf is
     skipped; lint levels are read from manifests and from every file of the package (coarse: one file's deny counts crate-wide for the allow rule; round 7 adds the exact trait-versus-impl chain).
   - Before (3259cf6): 194 of 446 fired (17 of them on fixtures whose own `before` does not build),
     43 broke. After: 147 fire, 299 silent, 2 break. The 2 are panic-location probes (x21, x22:
     a hook printing `info.location().line()`), not detected and listed as a known gap. 15 fixtures
     are invalid on their own. Recall cost on the fixtures that compiled and fired before: 4 now
     silent (x17, u27, s11, m13); the other 130 still fire (134 before).
   - Corpus and registry (same 9 repos plus 2,592 crates): 1 finding, the cranelift
     `page_size_align_log2` line, as before.
   - Round-5 set: 84 fire, 0 break (unchanged). Round-4 set: 64 fire, 0 bad (unchanged).
   - Known gaps: `RUSTFLAGS`/CI `-D warnings`; panic locations observed through hooks; pattern
     bindings inside macro tokens beyond `let`, `for` and closure parameters are treated as free
     (silent).
8. **Round 7: sound and coarse macro, local, lint and attribute rules** (an independent reviewer's
   378 pairs against 518e811: 119 fired, 41 broke, in 7 classes).
   - Defects: macro-token shapes patched one at a time (keyword-named functions such as `union`,
     `default`, `gen`, `write` were skipped as keywords; `name =` was skipped as a label, hiding
     `cnt = m` assignments to a static); a name both bound and called in one body (`let zed =
     zed(m);`, a block-local `zed` then `zed(m)`, with a per-module `zed` or a glob import); lint
     levels at the trait item, in a module's inner attributes or on a `mod` declaration that an
     impl does not share (`#![forbid(unsafe_code)]` around the trait, `#[deny(warnings)]` on it);
     impl methods with behavioral attributes (`#[track_caller]`, `#[tracing::instrument]`);
     `#![no_implicit_prelude]`.
   - Fix: the rules are coarse instead of precise (see the table rows). A macro's arguments keep the
     group only when every word is a literal, operator, hard keyword, member/path tail, method
     parameter or an earlier top-level `let` bound once. A name bound and called in one body is
     free. Lint attributes are collected along the whole module chain at the trait and at each impl;
     a level the trait has and an impl lacks silences the group. Any other attribute on an impl
     or method silences it. `no_implicit_prelude` anywhere in either chain silences it.
   - Result (kib-r7): rv7 376 distinct fixtures: 51 fire, 305 silent, 20 invalid on their own,
     1 break (x16, a panic-location probe through `catch_unwind`, known gap). rv6 (446): 2 break
     (x21, x22, the same known gap). rv5 (260): 81 fire, 0 break. Round-4 set (131): 62 fire,
     0 bad, 7 recall losses (2 more than before).
   - Recall cost, stated plainly: a body whose macro arguments name a std path, a prelude
     constructor (`Some`), a closure, a nested macro or a primitive type (`m as u64`) is now silent
     although almost all of those are safe, and a local that shares a name with a function the same
     body calls is silent. The corpus finding (cranelift `page_size_align_log2`, literals only) is
     unaffected; no wasmtime checkout is local, so the `write_gc_ref` shape is covered by unit tests
     only (std-only impls in a feature-gated module still fire).
   - Known gaps: panic locations observed through hooks or `catch_unwind`; `RUSTFLAGS`/CI
     `-D warnings`; lint levels set by `--cap-lints` or in `.cargo/config.toml`.
9. **Round 8: `no_std` and location probes** (an independent reviewer's 567 pairs against be2940c,
   clean apart from one class and one probe).
   - Defects: `#![no_std]` / `#![cfg_attr(.., no_std)]` was never read, so an `alloc::` import
     was treated as an unknown external crate whose methods are prelude-only, and `to_string`,
     `format!` or a prelude glob (`use crate::prelude::*;` re-exporting `alloc::..`) broke the
     moved body (8 pairs fired and broke, E0599 / "cannot find macro"). `Location::caller().line()`
     fired and printed different lines after the move.
   - Fix: `no_std` is collected with the lint chain; see the table rows. `Location`/`caller` join
     the `line!`/`file!` skip list; any nested `fn` item is silent.
   - Results (kib-r8): the reviewer's 9 fired-and-broke pairs (8 `no_std`, 1 `Location`) are now
     silent; rv8 f1-f14 (624): 221 fire, 0 break; with edition/strictness variants (2,262): 641 fire,
     0 break. rv7: 51 fire, 1 break (x16). rv6: 128 fire, 2 break (x21, x22). rv5: 80 fire
     (one fewer than round 7, a nested `fn`), 0 break. Round-4 set: 62 fire, 0 bad. Corpus and
     registry: 1 finding, cranelift `page_size_align_log2`.
   - A first cut that treated every macro as unsafe under `no_std` silenced that cranelift finding
     (`debug_assert_eq!` is in `core`'s prelude); the core prelude macros are now exempt.
10. **Round 9: items declared in a body** (an independent reviewer's 1,616 pairs against d29aaa0:
   157 invalid on their own, 466 fired, 36 broke, from 2 root causes; the 192 `no_std` pairs had 0
   breaks).
   - Defects: `use super::*;` inside a method body fired and the root-level default failed with E0433
     (`w_super_glob_mods`, `w_super_glob_late_mods`, `n_use_super_glob`); function-local `static`,
     `thread_local!`, `struct`/`enum`/`union` and nested `mod` items whose name is not all-caps fired
     and changed behavior (one copy per implementor became one copy, a local type's identity changed).
   - Fix: any item declared in the body silences the group (see the table row).
   - Results (kib-r9): the reviewer's fresh set (f1-f16, fl, s0: 1,487 pairs, 139 invalid) has 403 fired,
     0 compile break, 0 behavior change; the 106-pair multi-crate workspace set has 0 fired, 0 break.
     rv8: 220 fire in f1-f14 (was 221), 638 in the 2,262 variants, 0 break. rv7: 51 fire, 1 break
     (x16). rv6: 126 fire, 2 break (x21, x22). rv5: 78 fire (was 80), 0 break. Round-4 set: 61 fire
     (was 62), 0 bad. Recall cost: bodies declaring a helper `fn`, `const` or `use` no longer fire (the
     reviewer's `p_helper_local_shadow_item` positive). Corpus and registry: 1 finding, cranelift
     `page_size_align_log2`, whose body declares no item.
11. **Round 10: crate-local macros and tuple fields in macro arguments** (an independent reviewer's
   fresh pairs against 38a5a7e; 10 fired and broke, 2 classes).
   - Defects: a `macro_rules!` in the same module hid `Self::NAME`, `size_of::<Self>()`, `line!()`,
     `Location::caller()` and a function-local `static` from the check, which reads only the
     tokens written in the body (7 breaks, E0599, E0277 and behavior changes); `.0` inside macro
     arguments (`format!("{}", w.0)`, `vec![w.0, 1]`) was not treated as a private-member use
     (3 breaks, E0616).
   - Fix: a body that invokes any non-std macro is silent; `.<digits>` and the float-lexed `.0.1` in a
     token tree are field names. Two existing tests that expected a same-module `macro_rules!` to
     fire now expect silence.
   - Results (kib-r10): rv9 fresh set (1,487 pairs, 139 invalid): 395 fire (403 before), 0 compile
     break, 0 behavior change; multi-crate set (106): 0 fire. rv8: 219 fire in f1-f14 (220 before), 635
     in the 2,262 variants (638), 0 break. rv7: 51 fire, 1 break (x16). rv6: 123 fire (126), 2 break
     (x21, x22). rv5: 78 fire, 0 break. Round-4 set: 61 fire, 0 bad. Corpus and registry: 1 finding,
     cranelift `page_size_align_log2`. Recall cost: a body using a crate-local macro never fires.
12. **Round 11: qualified location macros, where-clauses, name-dependent lints** (an independent
   reviewer's fresh pairs against 41a91a5; 8 fired and broke, 3 classes).
   - Defects: `core::file!()`, `std::file!()`, `core::line!()` and `std::dbg!(..)` fired (the bare
     forms were silent) and printed other locations after the move; a where-clause predicate with a
     concrete subject (`where u8: Into<T>`, or `where u8: Into<Self>` on the trait) fixed inference
     in the impl only (E0283, E0308); under `#![deny(unused_qualifications)]` a trait-module import
     of a name the body spells as a path became an error.
   - Fix: macro paths are reduced to their last segment; any trait where clause, any impl where clause
     with a non-parameter subject, or an inference-driven call beside an impl where clause is silent;
     a deny of a name-dependent lint plus a destination item named in the body is silent.
   - Results (kib-r11): rv9 fresh set (1,487 pairs, 139 invalid): 395 fire, 0 compile break, 0
     behavior change; multi-crate set (106): 0 fire. rv8: 217 fire in f1-f14 (219 before), 629 in the
     2,262 variants (635), 0 break. rv7: 49 fire (51), 1 break (x16). rv6: 122 fire (123), 2 break
     (x21, x22). rv5: 78 fire, 0 break. Round-4 set: 61 fire, 0 bad. Corpus and registry: 1 finding,
     cranelift `page_size_align_log2`. Recall cost: generic impls with where clauses and bodies
     beside a name-dependent deny no longer fire.
13. **Round 12: foreign trait imported by its bare name** (8f936ea; one class).
   - Defect: `use std::fmt::Display;` plus `impl Display for A` in two modules, with an unrelated local
     `trait Display` in the repo, fired with "make it a default method on trait `Display`"; the
     fix cannot be applied to `std::fmt::Display`. The impl-header name was matched without reading
     the module's `use` items.
   - Fix: see the table row (foreign `use` of the name, foreign `pub use`, well-known std names
     without a local import); `impl fmt::Display`, `impl ::std::fmt::Display`, renames and globs are
     covered by the test.
   - Results (kib-r12): rv9 fresh set (1,487 pairs, 139 invalid): 391 fire (395 before), 0 compile
     break, 0 behavior change; multi-crate set (106): 0 fire. rv8: 217 fire in f1-f14, 629 in the
     2,262 variants, 0 break. rv7: 49 fire, 1 break (x16). rv6: 122 fire, 2 break (x21, x22). rv5: 77
     fire (78), 0 break. Round-4 set: 61 fire, 0 bad. Corpus and registry: 1 finding, cranelift
     `page_size_align_log2`. Recall cost: impls of a well-known std trait name with no local import
     (4 rv9 pairs) and of a trait imported from a relative path no longer fire.
14. **Round 13: import chains and generated trait files** (an independent reviewer's 102 pairs against
   5640c5b: 0 compile breaks, 0 behavior changes, 9 inapplicable suggestions in two classes).
   - Defects: the round-12 foreign-trait fix counted every `crate::`/`self::`/`super::` import as local
     (6 pairs: `use super::Hasher;`, `use crate::Hasher;` over a `pub use std::hash::Hasher;`,
     `use super::*;`, `use crate::prelude::Hasher;`, `std::io::Seek`) and its well-known list lacked
     prelude traits that need no `use`; a trait declared in a generated file (prost `@generated`,
     bindgen block comment, `generated/`) was suggested a default method that regeneration erases
     (3 pairs), as was a vendored crate under `third_party/` (seen, not counted).
   - Fix: see the two table rows.
   - Results (binary built from this change, identical to round 12): fresh set 1,487 pairs (139 invalid)
     391 fired, 0 compile breaks, 0 behavior changes; multi-crate set 106 pairs, 0 fired; rv8 624 pairs 217
     fired, variants 2,262 pairs 629 fired, 0 breaks; rv7 49 fire, 1 break (x16); rv6 122 fire, 2 breaks
     (x21, x22); rv5 77 fire, 0 breaks; own 131: 61 fire, 8 recall losses; corpus sweep (2,625 files of
     output) exactly 1 finding (cranelift `page_size_align_log2`). The recall cost is nil on every set.
15. **Round 14: promotion blocked (opt-in)** (independent review of 9dfd14e found four more defect
   classes, all in name resolution; the owner decided #267 ships opt-in). Known limits, not fixed:
   - A: a file under an inline `mod x { mod y; }`, a `#[path]` module, or a crate with a root other than
     `lib.rs` is treated as its own root, so a same-named foreign trait looks proven local.
   - B: a foreign trait reached through a glob re-export, a rename, a macro-provided import, or a
     re-export in another file is not seen as foreign.
   - C: an explicit import should beat a glob (`use a::*; use std::fmt::Display;`); the glob is
     consulted first.
   - D: a std-named macro shadowed per module by a dependency's macro, or by a `#[macro_use]` file
     defined after the trait, is taken for the std one.
   - Minor E (fixed here): header markers `generated by`, `is generated`, `was generated`, `auto generated`
     were missing from `looks_generated`.
   - Evidence for promotion: 1 finding across 9 repos plus 2,616 registry crates (the cranelift
     `page_size_align_log2` hit), 0 compile breaks and 0 behavior changes on the round-13 fixture sets. That is
     clean on the corpus but the open classes are in code a corpus rarely contains, so promotion
     waits for a name-resolution layer (module tree with `#[path]`, re-export and glob/explicit
     precedence, per-module macro scope) in place of the bare-name matching that `type_edges` use.
   - Backtest of the wiring change (measured against this branch's earlier default-on state: default
     catalog 79 -> 78 checks; against origin/master the check was already opt-in, so the delta there is 0; `kibitzer run` on a crate with two
     identical impl bodies: 0 findings by default, 1 after `kibitzer check enable pull-up-method-rust`).
16. **Cost**: the check was unscoped and built the whole model even with no Rust (62 s on
   kubernetes). With `scope = ["**/*.rs"]` the run short-circuits through `no_file_in_scope`.
