# test-no-assertion (Go, Python, Kotlin): known false positives

Opt-in (off by default) for every language: `kibitzer check enable test-no-assertion-go` (or `-python`, `-kotlin`).
The Rust arm has its own page, [test-no-assertion-rust-false-positives.md](test-no-assertion-rust-false-positives.md).
Evidence, counts and the owner's rulings: [test-no-assertion-promotion.md](test-no-assertion-promotion.md).

The checker reads one file at a time, so an oracle it cannot see is a false positive. Measured causes on the corpus:

| Language | Cause | Where it shows up |
|---|---|---|
| Python | assertion helper in another file or a base class (`self.run_wrapper_test`, django `check_html`, home-assistant fixtures) | servo, django, home-assistant: 26 of 39 false positives |
| Python | Playwright `expect`, a deprecated-constant helper, a function that is not a test | django, home-assistant |
| Kotlin | assertion helper in another file or a parent test base | ktor: 61 of 78 |
| Kotlin | same-file helper or a framework retry/callback oracle not followed | ktor |
| Go | `var _ Iface = ...` compile-time interface check (now counted as an oracle when the value is `new(T)`, `(*T)(nil)` or a literal) | terraform `Test*_impl` |
| Go | a deliberately failing demo behind a build tag | kubernetes `ktesting/examples` |

Go smoke tests whose only oracle is "does not panic, hang or race" are not false positives by the checker's own claim, and
the owner ruled they are legitimate tests; they are why Go stays opt-in. Escape hatch for helpers the checker cannot see:
`assertion_helpers` in the check's `options`.

Go compile-time oracle (`var _ Iface = <value>` in a test body counts as an assertion): what it accepts and its limits.

- Accepted values: `new(T)` / `new(G[int])`, `(*X)(<literal>)`, `&T{..}` and `T{..}` with inert elements (literals, `nil`, names, selectors, nested inert composites).
- `new(..)` is accepted only when the file has no identifier `new` outside a call's callee position (a parameter, result, short var,
  range/if/switch binding, var block, `func new`, generic or not, or a field). A `new` declared in a sibling file of the package is not visible.
- `(*fp)(nil)` where `fp` is a func-pointer variable is accepted: it is syntactically identical to a pointer conversion.
- Named-type conversions are deliberately not accepted and stay flagged: `http.HandlerFunc(nil)`, `F(nil)`, `io.Reader(nil)`, `T(0)`.
  So are parenthesized names and generic calls such as `(Make[int])(x)` and `Make[int](x)`, which may run user code.
