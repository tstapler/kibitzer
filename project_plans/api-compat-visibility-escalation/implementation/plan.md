# Implementation Plan: api-compat-visibility-escalation

**Feature**: report a private declaration that became public as `additive (review needed)` in `api-compat-<lang>`
**Date**: 2026-12-26 · **Status**: Ready for implementation · **ADRs**: None
**Migration / Observability / Risk Control**: N/A — complexity 1

## Design

- `Scope { Public, All }` is passed to every extractor. `Public` is today's behavior, except the alias fix in 1.2. `All` is the same walk with the visibility gates off. Hidden = base `All` minus the symbols public at base, using the test in rule 1.
- `PublicSymbol` gains `local: Option<String>`, the local binding when the exported name differs (JS `export default x`, `export default class Foo`, `export { a as b }`). Identity = `local` or `key`; a member of a renamed owner first has its owner prefix rewritten to the owner's `local` (`default.x`->`Foo.x`, `B.x`->`A.x` under `export {A as B}`). All comparisons below (hidden difference, owner match, `head_keys`, ancestors) use this normalized identity.
- New `src/api_compat/promotion.rs`: `promotions(lang, base_public, base_all, head_public, head_keys) -> Vec<ApiChange>`. `diff_symbols` stays unchanged.
- `mod.rs::compare(...)` composes extraction, `diff_symbols`, the Go sibling filter and promotions; checker and tests both call it. No extra git calls.

Matching rules for a head public symbol `s`:

1. Public at base, so skip `s` and drop from hidden. JS/TS: any base public symbol whose `local` or `key` equals the identity, whatever its kind. Go, Rust, Python: `(identity, kind)` is in base public.
2. Candidate `h` in hidden: same owner prefix and same `kind`, and either the same identity, or a renamed leaf with equal fold where `h.key` is absent from `head_keys` (head `All` keys; for Go also sibling files).
3. Fold: Go = case-insensitive; Python and JS/TS = strip leading `_`/`#` (after any `static `); Rust = none. Python dunders (`__x__`) are never folded. Several candidates: the exact first-letter form, else the first.
4. Skip if any ancestor (key prefix before `.` or `::`) is public in head but not in base.
5. One finding per head key; it replaces any `on_add` finding (`before` = None) for that key. For key `default`, a `diff_symbols` finding with a `before` (default export changed) wins and the promotion is dropped, so there is never both a breaking and an additive finding. `before` = `h.signature`, `after` = `s.signature`.
6. A `default export` of an identifier matches on `local` and ignores `kind`.
7. No promotions when the base inventory is unreliable: JS/TS base with `module.exports`, `exports.` or `export =`; Python base `__all__` with any non-literal part (`+=` non-list, `.extend`, `.append`, concatenation).

## Pattern Decisions

| Component | Chosen | Alternative rejected | Reason |
|---|---|---|---|
| Inventory | `Scope` flag, set difference | (a) `hidden` flag on every symbol; (b) a separate private-only walker per language | (a) changes the public path's data flow; (b) duplicates five walks |
| Escalation | Separate function after `diff_symbols` | A `base_private` parameter inside `diff_symbols` | Removal and rename-hint logic stay untouched |
| Tooling | Extend `src/api_compat/` | cargo-semver-checks, apidiff, griffe, API Extractor | See `research/build-vs-buy.md` |

## Tech Debt Disposition

None identified.

## Unresolved Questions

None.

## Dependencies

`1.1 (Go/Rust/Python scope) -> 1.2 (ECMAScript) -> 2.1 (promotion + wiring) -> 2.2 (fixtures) -> 3.1 (backtest) -> 3.2 (docs)`

## Story 1: full inventory per language

**Acceptance**: *Given* `package a; func Foo(){}; func bar(){}`, *When* extracted with `Scope::All`, *Then* keys are `Foo`, `bar`; with `Public`, only `Foo`. Existing tests pass unchanged.

- **1.1** (S) `mod.rs` (`Scope`, `local`, `extract_symbols`; `extract_public_symbols` wraps it), `go.rs`, `rust.rs`, `python.rs`.
  - Go: keep the `package main` skip; bypass the name and receiver gates.
  - Rust: bypass `is_pub` and `pub_types`, including private `mod` bodies, fields and impl methods.
  - Python: ignore `__all__` and underscores; all methods except setters and deleters. Add `dunder_all_is_partial`.
- **1.2** (S) `ecmascript.rs`: `All` keeps private class members, then runs `declaration()` over each non-export top-level node (not the `locals` map) into a separate Vec, strips `export ` from those signatures and appends. Imports stay out. Set `local` at the three rename sites. Fix `export {x as z}` of a `const`/`let`, which emits no symbol today: `declaration()` takes the local name (declarator filter) and the export name (key) separately.

## Story 2: promotion findings

**Backlog cases** (verbatim tests; each asserts `len == 1`, `Additive`, and the exact `before` and `after` text):

| Lang | Base -> head | `before` / `after` |
|---|---|---|
| Go | `func doWork() {}` -> `func DoWork() {}` | `func doWork()` / `func DoWork()` |
| Rust | `fn process() {}` -> `pub fn process() {}` | `fn process()` / `pub fn process()` |
| Python | `def _helper(x): pass` -> `def helper(x): pass` | `def _helper(x)` / `def helper(x)` |
| JS | `function fetch(url) {}` -> `export function fetch(url) {}` | `function fetch(url)` / `export function fetch(url)` |
| TS | `export class A { private execute() {} }` -> `export class A { execute() {} }` | `private execute()` / `execute()` |

**Acceptance** (each is a test; "one" means exactly one `Additive` finding with before and after):
- *Given* Go `func server()`, *When* it becomes `func Server()`, *Then* one; same for `url`->`URL` and `I{close()}`->`I{Close()}`.
- *Given* Rust `pub(crate) fn f()`, *When* it becomes `pub fn f()`, *Then* one. `pub(super)`->`pub(crate)`: none.
- *Given* Python `def _load()`, *When* renamed `load`, or listed in a literal `__all__`, *Then* one.
- *Given* JS `function parse(){}`, *When* it becomes `export function parse(){}` or `export default parse`, *Then* one; `#x`->`x` on an exported class: one.
- *Given* TS `export class A { private x: number }`, *When* `private` is dropped, *Then* one.
- *Given* `function parse(){}; export default parse`, *When* it becomes `export function parse(){}`, and the reverse, *Then* no promotion in either direction; same pair for `const x = 1; export {x}` and `export default x`.
- *Given* `export const x = 1` or `const x = 1; export {x}`, *When* it becomes `const x = 1; export {x as z}`, *Then* no promotion; removing the alias `z` reports a removal; newly adding it over an unexported `x` gives one.
- *Given* `export default other` and private `function parse(){}`, *When* it becomes `export default parse`, *Then* only the breaking `default` finding.
- *Given* `export default class Foo { private x }`, and `class A { private x }; export {A as B}`, *When* `private` is dropped, *Then* one for each; unchanged public members give none.
- *Given* Python `__getattr__` removed and `getattr__` added, *Then* no promotion.
- *Given* a public Go symbol removed while a sibling file has a private one of similar name, *Then* the removal is still reported.
- *Given* a name absent from base, *When* added as public, *Then* none.
- *Given* private `foo` kept and wrapper `Foo` added, *Then* none.
- *Given* private `struct S` with `fn m`, *When* both become `pub`, *Then* one, for `S` only.
- *Given* one public removal and one promotion in a file, *Then* two independent findings.
- *Given* a CommonJS base or partial `__all__`, *Then* none.
- *Given* a private Go name that now lives in a sibling file and `Name` added here, *Then* none.
- *Given* a private Rust field `name` and a new `pub fn name()`, or base `export const x` moved to `export default x`, *Then* no promotion.

Tasks:
- **2.1** (S) `promotion.rs`, `mod.rs::compare`, `checkers/api_compat.rs`. `go_sibling_symbols` extracts with `Scope::All`; call it only when the base and head public key sets differ.
- **2.2** (S) `testdata/api-compat/{go,rust,python,javascript,typescript}/promoted/{before,after}.<ext>`; in `tests.rs`, route `changes()` through `compare`, add a fixture loop and the negative table above; one end-to-end checker test.

## Story 3: evidence and docs

**Acceptance**: *Given* a baseline binary (pre-change worktree) and the head binary, *When* both replay the same commits, *Then* every diff line is a promotion, a replaced `on_add` finding, or an aliased-`const` change from the 1.2 fix, each has a triage verdict, and the docs table shows a per-language false-positive rate.

- **3.1** (M) Run `scripts/api-compat-backtest.sh` with `KIBITZER_BIN` for both builds, per language (TSX included with TypeScript); record with `scripts/backtest-triage.py mark`. JavaScript needs a repo with enough history, since the last run was too thin. Also run `kibitzer check backtest <name>` for each checker and record the counts. Fix or explain any false-positive class; check `__all__` deletion noise.
- **3.2** (S) `docs/api-compat-check.md`: new "What it reports" row `Previously private symbol made public | additive (review needed)`, a Go-casing known-limit note, the `default`-collision precedence, matching rules, backtest numbers. Limits: cross-file promotion; Python imports/constants in `__all__`; `self._x` attribute behind a new property; JS wrappers (`memo(C)`), `declare`, CommonJS base; `private set` alone; Go `_x`->`X` and `type A = a`; a simultaneous kind change. Correct the existing claim that Rust `pub use` statements are compared (they are not read).

## Effort estimate

| Story | Tasks | Class | Raw tokens | Output share | CU | Wall-clock blocker |
|---|---|---|---|---|---|---|
| 1 | 2 | S+S | ~100k | 15% | ~0.16M | none |
| 2 | 2 | S+S | ~130k | 15% | ~0.21M | none |
| 3 | 2 | M+S | ~180k | 10% | ~0.25M | none |

Sum ~0.62M CU; with x1.5–2 verification, ~0.9–1.25M (Medium). Critical path: 6 serial waves (1.1, 1.2, 2.1, 2.2, 3.1, 3.2). Overrun checkpoint: >25% over a completed story's CU. Blockers: CI and human PR review (owner: Tyler). Bands and weights INFERRED (CU assumes uncached input); recalibrate after the first run.
