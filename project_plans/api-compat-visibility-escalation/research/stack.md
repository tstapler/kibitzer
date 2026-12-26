# Stack

**No new dependency.** Everything needed is in [Cargo.toml](../../../Cargo.toml) (lines 25-45):
`tree-sitter` 0.26, `tree-sitter-go` 0.25, `-rust` 0.24, `-python` 0.23, `-javascript` 0.23,
`-typescript` 0.23 (covers TSX). Baseline text comes from the existing `base_source`
(`src/api_compat/base.rs`), so no extra git calls.

## Where it plugs in
`diff_symbols` (`src/api_compat/mod.rs`) skips added symbols unless `on_add` is set, and every
extractor drops private declarations early. So the change needs a second view of the **base** tree:
the identities of its non-public declarations. A promotion is a head public symbol whose key is
absent from base public symbols but matches a base private identity.

## Node kinds (names marked * checked in the crates' `node-types.json`; others as used in `src/api_compat/`)

| Language | Declarations | Privacy signal |
|---|---|---|
| Go | `function_declaration`, `method_declaration`*, `type_spec`*, `const_declaration`, `var_declaration`, `field_declaration`*, `method_elem`* | No node: first character of the name not uppercase. Receiver type must be exported for methods |
| Rust | `function_item`, `struct_item`, `enum_item`, `union_item`, `trait_item`, `type_item`, `const_item`, `static_item`, `mod_item`*, `impl_item`, `field_declaration`* | `visibility_modifier`* absent, or text other than `pub` (`pub(crate)`, `pub(super)`, `pub(in ..)`) |
| Python | `function_definition`, `class_definition`, `decorated_definition`*, `assignment`* (`__all__`) | No node: `_` prefix, or omitted from `__all__` |
| JavaScript | `lexical_declaration`*, `variable_declaration`, `function_declaration`, `class_declaration`, `method_definition`, `field_definition`* | Not under `export_statement`* and not named by an `export_specifier`*; `private_property_identifier`* or `_x` |
| TypeScript/TSX | JS kinds plus `interface_declaration`, `type_alias_declaration`, `enum_declaration`, `public_field_definition`*, `function_signature`* | As JS, plus `accessibility_modifier`* = `private`/`protected` |

## Pitfalls (inferred from the extractor code, not run)
- Go casing: compare names case-insensitively so `id`->`ID` and `url`->`URL` match; require the
  lowercase name to be gone from head, so a new `Foo()` wrapper around a kept `foo` stays silent.
  Methods need the receiver type's case change handled too (`server.run` -> `Server.Run`).
- Member suppression: skip a promotion whose parent was itself just promoted.
- JS/TS `export default localName` keys as `default`, so match on the local name.
- Python `__all__` additions: the name must already be defined in base, not newly written or imported.
- Rust: items inside a private `mod` are not walked; promoting the `mod` yields one finding.
