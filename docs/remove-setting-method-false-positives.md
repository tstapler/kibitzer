# `remove-setting-method-rust` check: evidence, known false positives and tuning

`remove-setting-method-rust` (`src/remove_setting_method/rust.rs`, issue #229) is the Rust arm of
Fowler's *Remove Setting Method*. The Go check, `remove-setting-method`, is described in
[remove-setting-method.md](remove-setting-method.md) and is unchanged. The Rust check is on by
default (advisory, batch-only, whole-repo), decided on the evidence below.

## What it reports

A method that passes all of these gates:

| Gate | Why |
|---|---|
| Inherent `impl` block, production code | A trait impl's signature is fixed by the trait; `#[cfg(test)]` code is not shipped. |
| Name is `set_` plus at least one more character | The Rust spelling of a setter. |
| Not plain `pub` (`pub(crate)`, `pub(super)`, `pub(in ..)` and private pass) | A plain `pub` setter is public API; callers outside the repo are invisible. |
| Signature is exactly `(&mut self, v)`, no return type | A `-> &mut Self` or `-> Self` setter is a builder; a `&self` or zero-argument method is not a setter. |
| Body is only `self.<field> = v` | Validation, normalization (`v.trim()`), a second write or a call is behavior a constructor argument cannot replace. |
| Each constructor calls it at most once, not in a `for`/`while`/`loop`, and no other setter of the type writes the same field | One constructor argument cannot replace a setter that runs several times or a field written by two setters. |
| Every mention of the name is a plain `recv.set_x(..)` call written directly in a constructor of the same type (`new`, `default`, `new_*`, `with_*`, `from_*`; no `self` parameter) | Any other mention keeps the setter: another method, a closure, a macro argument, a function value (`Self::set_x`), test code, another type's constructor, another file's code. |

Callers are matched by name alone over every `.rs` file of the model, so a same-named setter on
another type can only suppress a finding. Rust has no call edges in the model, so the check reads
the sources itself.

A setter with **no** mention at all is not reported: rustc's `dead_code` lint already reports an
unused private or crate-visible method, and a duplicate of a compiler warning is noise.

## Why it is on by default

ADR-006's 30-finding sample was not applied. The owner decided on 2026-12-23 that a low or zero
count on ripgrep, servo and deno is not evidence of a bad check, because those projects removed
their defects in review. The case rests on three things.

**(a) Hand-built positives and negatives** (tests in `src/remove_setting_method/rust.rs`, run by
`cargo test remove_setting_method`):

| Example | Result |
|---|---|
| `fn set_name(&mut self, v) { self.name = v; }` called only by `new` | Fires |
| Same, with the constructor named `new_with_name`, `with_name`, `from_name` or `default`; setter `pub(crate)` | Fires |
| Generic type `impl<T> W<T>` | Fires |
| Two such setters in one type | Both fire, in line order |
| Also called by `fn rename(&mut self, ..)` or from another file | Silent |
| Nothing calls it | Silent (`dead_code` reports it) |
| Plain `pub fn set_name` | Silent |
| Validation (`if v.is_empty() { return; }`), second write, `v.trim().to_string()`, `v.clone()`, two arguments, no argument, `&self` receiver | Silent |
| Fluent `-> &mut Self` builder setter | Silent |
| `impl Named for C { fn set_name .. }` | Silent |
| Call inside a closure or a macro argument in the constructor | Silent |
| Setter passed as a function value (`Conn::set_name`) | Silent |
| `new_name(&mut self)` calling it (has a `self`, so not a constructor) | Silent |
| Constructor of a different type calls it | Silent |
| Same-named setter on another type called elsewhere | Silent (suppressed by name) |
| Constructor calls the setter on a parameter or any local not built as `Type { .. }` / `Type::..(..)` / `Self` (so it may be another type) | Silent (receiver must be a local of the impl type) |
| Setter in `#[cfg(test)]`, a call from test code, names `reset_name`, `settle`, `set_` | Silent |

**(b) Corpus** (release build, `kibitzer check architecture remove-setting-method-rust <repo>`,
2026-12-23):

| Repo | Findings | Time | Candidate shapes |
|---|---|---|---|
| BurntSushi/ripgrep | 0 | 1s | 1 |
| denoland/deno | 0 | 34s | 0 non-pub of 4 |
| servo/servo | 0 | 139s | 6 non-pub of 12 |
| this repo | 0 | under 5s | not counted |

"Candidate shapes" is a separate regex count of one-line `set_x(&mut self, v) { self.x = v }`
methods that are not plain `pub`; it ignores the impl context, so it is an upper bound. Of the 7,
6 were read against their callers with `grep` and are correctly silent: `set_pos` (ripgrep
`searcher/core.rs`, called from several methods), `set_mute`, `set_pending_frame`, `set_seekable`,
`set_origin_clean` and `set_mode` (servo, each called from ordinary methods or other types). The
seventh, `set_text`, is in a servo unit-test file, which the check skips. `kibitzer check backtest remove-setting-method-rust` replayed 1,155 snapshots from
1,868 session transcripts with no findings. The public corpus therefore gives no true positive and
no false positive; it shows only that the check is quiet and fast on code that has been reviewed.

**(c) False-positive rate**: not measured, because there are no corpus findings to judge. It is
**not demonstrated to be bad**: 0 findings, 0 wrong, and every non-public candidate that was
inspected was a correct silence. Treat the first real-world findings as the data that decides
whether to demote it.

## Known gaps and false-positive risks

| Pattern | Status |
|---|---|
| A caller built inside a macro by token pasting (`paste!`, `concat_idents!`) so the identifier `set_x` never appears | Invisible; the finding would be wrong. Not seen in the corpus. |
| Setter used only through `#[cfg(feature = ..)]` code | Counted: the check reads every `cfg` branch as source text. |
| A setter body of the form `self.x = v.into()` or `self.x = Some(v)` | Not reported (a call or wrapper is not a plain assignment). A missed finding, not a false one. |
| Setters in a binary crate that are plain `pub` | Not reported, because a binary crate is indistinguishable from a library at this level. |
| Constructor names outside `new`/`default`/`new_*`/`with_*`/`from_*` (for example `build`, `open`) | The call is read as a non-constructor mention, so the setter is kept. A missed finding. |

## Suppression

A whole-repo model check cannot take `kibitzer:ignore`. Turn it off with
`kibitzer check disable remove-setting-method-rust`, or add `!path/**` to its `scope`. A finding
that is wrong in general: `report_false_positive`.
