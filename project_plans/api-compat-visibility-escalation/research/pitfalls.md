# Pitfalls: detecting "private became public" with a per-file diff

Based on `src/api_compat/*.rs` and `src/checkers/api_compat.rs`. Items marked (run) were probed with
the installed `kibitzer`; the rest come from reading code and are untested.

## Cross-language rules

| Pitfall | Design rule |
|---|---|
| "Not in base public set" looks like promotion for any new symbol | Extractors also return a **hidden inventory** of base declarations. Escalate only on a positive match there AND the key is absent from base public. |
| Parent and members both reported (`server` to `Server`, private Rust `mod` made `pub`) | Suppress a finding when **any ancestor** is promoted or newly public. `parent` is not enough: items inside a Rust `mod` have none (`rust.rs` `public_item`). |
| `on_add` already reports the same member (run: Go `I{close()}` to `I{Close()}` emits "added to an existing public type") | Escalation replaces the `on_add` finding for that key. |
| Field, method and function share a key (`S::name` field vs `name()` getter in Rust) | Inventory is keyed by (key, namespace: type / value / field / callable). A new getter beside a private field is not a promotion. |
| Wrapper or getter added, private original kept (`Parse` calls `parse`) | For renaming promotions, require the old name to be **gone** from the working tree. |
| Normalization collides (`id`/`iD`/`ID`; several private candidates) | Compare only same owner and same namespace; one finding per head key; several candidates means pick the exact first-letter form, else the first. Never strip interior `_`. |
| Overloads, `cfg` variants, redefinitions give several decls per key | Dedupe by head key. If any base declaration of the key was public, it is not an escalation. |
| Removal and escalation interact | Escalation reads only hidden-base x public-head; removal logic and rename hint stay unchanged. |
| New `removed: false` findings skip the Go sibling filter | A private name still declared in a sibling `.go` file is not "gone". `go_sibling_symbols` returns public symbols only, so it needs the inventory too. |

## Go

- `exported()` is first-letter only. Match `name`/`Name` and initialisms (`url`/`URL`, `httpClient`/`HTTPClient`, `userId`/`UserID`) by case-insensitive equality; `_name` to `Name` is not covered by the spec.
- Exported methods on an unexported receiver are absent from base public. When the type is exported, report only the type. The inventory needs owner keys normalized the same way.
- Skip `package main` for the inventory too. `internal/` is not special-cased (existing limit).
- Private in sibling file, public here (a move plus promotion) is cross-file: silent, document it.
- `type Server = server` (alias wrapper) is not extracted: document it.

## Rust

- Hidden means no modifier or `pub(..)`. `pub(crate)` to `pub` is a promotion; `pub(super)` to `pub(crate)` is not.
- `#[cfg]` pairs (`pub fn f` + private `fn f`): public in base, so silent. Both private then both `pub`: one finding.
- `impl` methods of a private struct are skipped entirely; after the struct turns `pub`, report the struct only.
- Enum variants and trait members have no visibility; only the owner can be promoted. Trait impls stay ignored.
- `pub use` of a private item is **not detected** (run): `items()` never reads `use_declaration`. `docs/api-compat-check.md` says the re-export statement is compared, which is wrong for Rust.
- `mod x;` to `pub mod x;` is one finding; the file's contents are cross-file. A `pub mod` inside a private `mod` must not count as public-reachable.

## Python

- Strip leading underscores for `_x`/`__x` to `x`; never touch dunders. If `_x` remains (`x = _x`, or a new wrapper), silent.
- `@property def x` beside a kept `self._x` is silent (attributes are not extracted).
- `__all__` added to or changed: escalate only names with a base `def`/`class` that was non-public. Imports and constants listed in it have no inventory entry: silent.
- `__all__` **deleted**: every unlisted non-underscore def becomes public at once. That is true by the spec, but noisy: check it in the backtest.
- `__all__ += other.__all__` or `.extend()` gives a partial list, which fakes "was not public". If base `__all__` has any non-literal part, skip `__all__`-based escalation.
- `_Foo` to `Foo`: report the class, not its methods or `__init__`.

## JavaScript / TypeScript

- `export { a as b }` and `export default foo`: the public key differs from the local name. Match on the **local binding**, and escalate only if that binding was exported under no name at base (else `export const x` to default is a removal, not a promotion).
- `export default class Foo` keys members `default.x`; suppress them under the promoted owner.
- Base using CommonJS (`module.exports`, `exports.x`, TS `export =`) has its API invisible: an ESM migration would flag everything. Skip escalation for such a base.
- `locals` is a name-keyed `HashMap` (overloads and `interface X` + `const X` overwrite) and ignores `declare` statements. Use a presence set for the inventory.
- `export {x}` of an import, or `export ... from`, is a re-export, not a promotion: imports stay out of the inventory.
- Wrappers (`export default memo(C)`, `export const x = wrap(y)`) are silent: document it.
- TS `_x` without a modifier is already public (`is_private_member` only treats it as private in JS), so TS `_x` to `x` is a plain rename. `private _x` to `x` counts if `_x` is gone.
- `private` to `protected` is silent (both hidden today). A private get/set pair: setters are skipped, so one finding at most; a lone `private set` made public is missed.
- `private constructor` made public: constructor is in the hidden set. A constructor parameter `private x` to `public x` already changes the constructor signature: do not add a second finding.
- Keys carry the `static ` prefix, so a static/instance switch is not a promotion.
