# Requirements: api-compat visibility escalation

Complexity: 1

Source: [kibitzer#189](https://github.com/tstapler/kibitzer/issues/189) ("public API changes that expose
internal-only behavior") and stapler-squad backlog item 6fa5ad38. The base detector merged in
[PR #192](https://github.com/tstapler/kibitzer/pull/192); it reports nothing when a private
declaration becomes public. This project adds only that.

## Functional

A declaration that was not public at the merge base and is public in the working tree yields exactly
one `additive (review needed)` finding with before/after declarations and the existing remediation.

| Language | Private to public means |
|---|---|
| Go | lowercase name to capitalized name (first-letter or initialism casing), old name gone |
| Rust | no `pub` / `pub(..)` to bare `pub` |
| Python | `_name` to `name` (old name gone), or added to `__all__` |
| JavaScript | unexported declaration to `export`; `#x`/`_x` member to `x` |
| TypeScript/TSX | as JavaScript, plus `private`/`protected` member to public |

- A name absent from the base (public and private) produces no finding.
- Removal and escalation findings in one file are independent.
- One finding per promotion: members of a newly promoted type or module are not repeated.
- Document the new row and limits in `docs/api-compat-check.md`; backtest each language and record
  the false-positive rate there.

## Non-functional

Advisory, diff-only (git + tree-sitter), no new dependency, no config needed, no extra git calls.

## Out of scope

New languages; type resolution; cross-file moves.
