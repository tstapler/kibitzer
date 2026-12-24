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

### Promotion recheck (2026-12-24, current master, debug build): stays opt-in

Owner rule of 2026-12-24 waives the 30-finding bar (zero findings is not evidence against a check),
so the question is the false-positive rate and the hand-built cases. Both are against promotion.

Corpus (`kibitzer check architecture extract-superclass-rust <repo>`, filtered to this check):
ripgrep 1, deno 6, servo 14, kibitzer 0. These are higher than the 2026-12-22 run (0/2/7) because
master has moved since. All 21 judged by reading both struct definitions, by the author of this
recheck (not independent).

| Repo | Findings | True | False |
|---|---|---|---|
| BurntSushi/ripgrep | 1 | 0 | 1 (`Glob`/`GlobBuilder`) |
| denoland/deno | 6 | 4 | 2 (`OffscreenCanvas`/`UnsafeWindowSurface`: same field names, unrelated types; `BufView`/`BufMutView`) |
| servo/servo | 14 | 8 | 6 (3 Btleplug GATT wrappers; `Attr`/`ContentAttributeData`, a deliberate lightweight variant; `DroppableWebGLFramebuffer` vs `TransformFeedback` and vs `VertexArrayObject`, sharing only `context`/`id`) |
| kibitzer | 0 | 0 | 0 |

True: the 3 WebGPU wrapper pairs (shared `instance`/`error_handler`/`label`), `PathDescriptor`
pair, `Snapshot` pair, 3 Tee read-request/underlying-source pairs, `DroppableWebGLBuffer` vs
`TransformFeedback`, and the 3 webview_delegate controls. **9/21 false (43%), Wilson 95% interval
24%-64%.** The lower bound is still above 0 and the point estimate is above the 40% bar.

Hand-built Rust examples (run for real):

- Fires on the defect shape: two services duplicating `base_url`/`timeout`/`retries`/`token`
  (67%); two shapes duplicating `x`/`y`/`color`/`label` (100%).
- Silent: trait-impl methods, disjoint fields, one shared field, three methods, `#[cfg(test)]`
  types, two-field types.
- Fires but should not: a builder and the type it builds (`Config`/`ConfigBuilder`, and ripgrep's
  `Glob`/`GlobBuilder`). This is a structural, idiomatic pair, not a duplication defect, and it is
  the same false-positive class as the `BufView`/`BufMutView` view pair. Identical generic
  twins (`W<T>`/`V<T>`) and a `Parser`/`Cursor` pair sharing `pos`/`len` also fire; judged
  borderline true.

Decision: stay opt-in. The idiomatic builder/product pair and name-only field matching are known,
frequent false-positive shapes. A fix would be to skip a pair where one type's methods are
`self -> Self`/`build` builders or whose fields are matched by name only with different types;
promote after that is backtested.

## Known false positives

- Fields are compared by name only, so same-named fields of different types count as shared.
- Deliberate view/mutable-view and owned/borrowed pairs.
