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

`pull-up-method-rust` is on by default for Rust (owner approval 2026-12-24; opt out with
`kibitzer check disable pull-up-method-rust` or `disabled: ["pull-up-method-rust"]`). Siblings are the
`impl Trait for X` blocks of one local trait; the advice is a default method on that trait. A
method is compared only with methods of the same trait (including type arguments, so `From<A>` and
`From<B>` never merge) and the same whole signature. Skipped: traits that already have a default
for the method, bodies that mention `self` or `Self` (a default method cannot see the implementor's
fields), bodies naming any all-caps constant, `#[cfg(test)]` impls, bodies under 2 lines, and
groups held by half of the implementors or fewer. Inherent `impl` blocks are not compared.

### Promotion evidence (2026-12-24, release build on master 9608f23)

The ADR-006 30-finding bar was waived by the owner: public corpora have had their defects removed
in review, so zero findings is not evidence against the check.

1. **Hand-built examples** (each run with `kibitzer check architecture pull-up-method-rust <dir>`).
   Fires (5 of 5 true): three impls with an identical 2-line `label(&self, n)` body; two impls of a
   generic method `put<T: ToString>`; two impls of a `make(&self, x)` body; two impls whose body
   uses only std calls and a free `size::<T>()`; and a 3-implementor trait where two share a 2-line
   body (2 of 3, over half) and the third differs. Silent (9 of 9 correct): trait already has a
   default; bodies using `self.x`, `Self`, or an all-caps `LIMIT`; `Conv<u8>` vs `Conv<u16>` for one
   type; 2 of 4 implementors sharing a body (not over half); one-line bodies; `Display`/`Default`
   (foreign traits); impls generated by `macro_rules!`; `#[cfg(test)]` mock impls.
2. **Corpus** (docs/backtest-repos.md): ripgrep 0, servo 0, deno 0, kibitzer 0 findings, so there is
   nothing to triage as true or false (4 repos, 0 findings; wall time 1 s, 89 s, 18 s for
   ripgrep, servo, deno). Zero is not read as evidence of quality, only as no demonstrated noise.
3. **Known false-positive shape, constructed and confirmed.** Two impls in different files whose
   identical body calls `helper(x)`, with `helper` imported from a different module in each file
   (`use crate::a_util::helper` vs `use crate::b_util::helper`), fire, although a default method on
   the trait would bind `helper` to a single scope. The model has no symbol resolution inside
   bodies, so this is not filtered. It never occurred in the corpus (0 findings), so the measured
   rate is 0 of 0; the shape is rare because it needs byte-identical bodies over differently
   resolved names. The same shape written with a `use` inside each body is silent because the
   `use` line makes the bodies differ.
