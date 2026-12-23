# `extract-superclass` check: corpus results and known false positives

`extract-superclass` (`src/extract_superclass.rs`) flags two types of one module whose methods
touch largely the same field names (Jaccard 0.5 or more, at least 2 shared, at least 4 methods
with field accesses each). Go runs under `extract-superclass`, on by default.

## Rust

Rust is a separate, opt-in name, `extract-superclass-rust`
(`kibitzer check enable extract-superclass-rust`). A trait cannot hold fields, so the advice is to
move the shared fields into a struct both types embed. Only inherent, non-test methods count, and
at most 3 pairs are reported per module.

### Corpus run (2026-12-22, release build, `kibitzer check architecture extract-superclass-rust`)

| Repo | Findings | True | False |
|---|---|---|---|
| BurntSushi/ripgrep | 0 | 0 | 0 |
| denoland/deno | 2 | 1 | 1 |
| servo/servo | 7 | 4 | 3 |

All 9 findings were judged by reading both struct definitions. **Judged by the author of the
check, so this is not an independent labelling. 4/9 false (44%), Wilson 95% interval 19%-73%.**
The sample is under 30 and the upper bound is above the 40% bar, so the check is opt-in.

- True: `ColorPicker`/`SelectElement`/`ContextMenu` (3 pairs, shared embedder-control state),
  `Snapshot`/`SharedSnapshot` (shared image metadata), `PathDescriptor`/`PathQueryDescriptor`.
- False: `BufView`/`BufMutView` (a deliberate immutable/mutable pair with different inner types),
  and the three Btleplug GATT wrappers (a two-field handle with accessors).

`kibitzer check backtest extract-superclass-rust`, 2026-12-22 over 1843 session transcripts (1132 snapshots checked, 403 edits unreconstructable): no findings.

## Known false positives

- Fields are compared by name only, so same-named fields of different types count as shared.
- Deliberate view/mutable-view and owned/borrowed pairs.
