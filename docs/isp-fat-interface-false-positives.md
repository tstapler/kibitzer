# `isp-fat-interface-rust` check — default-on decision, false positives and limits

`isp-fat-interface-rust` (`src/isp_fat_interface_rust.rs`) is the Rust arm of `isp-fat-interface`
(`src/isp_fat_interface.rs`), the Interface Segregation check: a trait many functions depend on,
each using a small slice of it. Advisory, batch-only, **on by default for Rust** since v0.1.34. The
Go check `isp-fat-interface` is unchanged and stays opt-in; its first false-positive sample (26 findings, 2026-12-25) is at the end of this page.

## What it requires

| Gate | Why |
|---|---|
| Trait has at least 5 *required* methods (no default body) | A provided method costs an implementor nothing, so an `Iterator`-style trait with one required method is not fat. |
| At least 3 functions take the trait | One or two callers is a data point, not a pattern. |
| The heaviest caller uses at most half of the required methods | If one caller already needs most of it, splitting decouples nothing. |
| A caller is a parameter typed `&dyn T`, `&mut dyn T`, `Box`/`Arc`/`Rc`/`Option`/`Vec`/`Pin` of one (wrapper matched on its last path segment, so `std::sync::Arc<dyn T>` counts; `[Box<dyn T>]` slices too), `impl T`, or a generic `T` bounded by it (inline, `where`, or on the enclosing `impl`) | The syntactic shapes where the trait is visible in a signature. |
| A caller that passes the parameter to anything other than a method call, or calls a provided method, counts as using every required method | It may reach any method that way. Without this rule the first corpus run reported 5 findings that were plumbing, not narrow use (below). |
| A caller that never touches the parameter is not counted | An unused or merely stored handle says nothing about need. |
| `#[cfg(test)]` code, and a parameter shadowed by `let`, are skipped | Test doubles and rebinding are not consumers. |

## Default-on decision (owner rule of 2026-12-23)

Public corpora have been through code review, so a low or zero finding count there is not evidence
of a bad check, and ADR-006's 30-finding sample is not required. Default-on needs (a) hand-built
examples showing it fires on defect shapes and stays silent on idiomatic ones, (b) any corpus
findings honestly triaged, and (c) a false-positive rate that is not demonstrated bad.

**Chosen: default-on.** Evidence and its limits:

### (a) Hand-built examples (author-built, `cargo test isp_fat_interface_rust` and `src/rust_parity/fixtures.rs`)

Fires on:

- An 8-method `Storage` trait with five functions each calling 1 or 2 methods, through
  `&dyn`, `Box<dyn>`, `impl` and a generic bound.
- A 6-method trait reached through a `where T: Trait` clause and through an `impl<T: Trait>` block.

Silent on:

- A caller that uses most of the trait (a driver calling 5 of 6 methods plus three thin readers).
- A trait whose callers forward the handle to another function, including via a handle-returning
  method call such as `s.clone()` or `s.as_ref()` (any call to a method the trait does not declare).
- A trait with fewer than 5 required methods, or with only 2 callers.
- An `Iterator`-style trait: one required method, the rest provided.
- A caller of a provided method, a caller that rebinds its parameter with `let` (counted as whole-trait use, not dropped), a never-used parameter, and callers inside
  `#[cfg(test)]`.

### (b) Corpus (2026-12-23, release build, `kibitzer check architecture isp-fat-interface-rust`)

| Repo | Traits with 5+ required methods | Of those, 3+ callers seen (counted before the unused-caller rule) | Findings |
|---|---|---|---|
| BurntSushi/ripgrep | 1 | 0 | 0 |
| denoland/deno | 19 | 2 | 0 |
| servo/servo | 50 | 6 | 0 |

`kibitzer check backtest isp-fat-interface-rust`, 2026-12-23 over 1867 session transcripts (1155
snapshots checked, 409 edits unreconstructable): no findings.

The first build had no forwarding rule and reported 5 raw findings. Author-judged, not
independent:

| Finding | Judgement |
|---|---|
| servo `FetchResponseListener` (5 required, 4 callers, max 0 used) | False: callers store the handle and never call a method. Fixed by not counting such callers. |
| servo `ImageCache` (14 required, 10 callers, max 1 used) | False: 9 of 10 callers hand the handle on. Fixed by the forwarding rule. |
| deno `File` (37 required, 5 callers, max 2 used) | Unclear: 3 of 5 callers forward it to wrappers. The trait is large, but the callers do not show which parts they need. |
| servo `NameMember` (5 required, 3 callers, max 2 used) | Arguably true: read accessors and write accessors could be separate traits. A design opinion, not a defect. |
| servo-xpath `Node` (19 required, 4 callers) | Arguably true: three callers use 1 method each and one forwards. A deliberate abstraction boundary, so low value. |

Re-run after the shadowed-parameter fix (a `let` rebind keeps the consumer as whole-trait use): still 0 findings on all three repos.

After the two rules, 0 findings. That is 2 of 5 raw findings false, 2 arguable, 1 unclear. It is
too small to give a rate, and a rate from reviewed code would be uninformative anyway.

Re-run after review fixes (`dyn Trait + Send`/lifetime bounds recognised, exact-name shadow detection, one tree walk per file instead of per symbol; release build): still 0 findings on all three repos, in 2 s (ripgrep), 25 s (deno) and 92 s (servo), whole-run times including model build.

Review fix (PR #252, round 2): `T::f()` and `<T as Tr>::f()` calls on a generic bounding the parameter now count as that consumer calling `f` (receiver-less required fns were invisible, so a consumer using 5 of 6 looked like 3 of 6). A parameter wrapped in `Option`/`Vec`/`Pin`/slice, or `std::sync::Arc<..>`, is now a consumer; such a heavy consumer typically iterates or unwraps the handle, which counts as whole-trait use. Corpus re-run (release build): still 0 findings on ripgrep, deno and servo (servo about 46 s).

Review fix (PR #252): consumers were matched to a trait by bare name, so an external
(`tower::Handler`, `use tower::Handler`) or same-named small local trait was counted against an
unrelated fat trait. A name now resolves only when it is not imported from or pathed through a
non-local crate and no other same-named trait exists (candidate or not) outside the consumer's
own module directory. Regression tests: `cargo test isp_fat_interface_rust`. Corpus re-run
(debug build, `kibitzer check architecture isp-fat-interface-rust .`): still 0 findings on
ripgrep, deno and servo. The fix only removes attributions, so the corpus cannot show it; the
unit tests do.

### (c) False-positive rate

Not measured, and not demonstrated bad: there are no findings left to judge. The check is
conservative by construction (any caller that may use the whole trait suppresses it), so its
expected failure is silence, not noise. That is the reason for default-on despite no sample. If
real use shows noise, disable it with `kibitzer check disable isp-fat-interface-rust` and report
it (`docs/reporting-false-positives.md`).

## Known false negatives and remaining risks

- Callers that reach the trait through a struct field, a collection, or a return value are
  invisible; only parameters count. Few callers means silence, not a clean bill.
- A trait with several required methods that callers call through a re-export under another name
  is resolved by bare name: the same module directory first, otherwise only an unambiguous name
  across the repo.
- Supertraits and generic arguments are not followed (`trait A: B` counts only A's own methods).
- A public trait of a library may have many callers outside the repo that this check cannot see;
  it judges in-repo callers only.
- Cross-crate imports resolve a workspace crate by its directory names and `name =` lines in `Cargo.toml` (`-` mapped to `_`); a crate renamed in a dependent's `[dependencies]` (`package = "..."`) is treated as external.
- A deliberately wide abstraction boundary (a DOM node, a filesystem handle) can still be
  reported when its callers each use a few methods.

Suppress with `kibitzer check disable isp-fat-interface-rust`, or a `!glob` entry in its `scope`.
To dismiss one trait, put `// kibitzer:ignore isp-fat-interface-rust -- <why>` above its declaration; whole-repo findings are suppressed at their anchor line (`docs/suppressing-checks.md`).

## Go arm: promotion triage (2026-12-25), stays opt-in

The Go check `isp-fat-interface` now has a sample. All 26 findings (kubernetes 25, prometheus 1) were
triaged and independently labeled blind: 2 true, 1 needs_discussion, 23 false; FP+ND 24 of 26 = 92.3%,
Wilson 95% upper bound 97.9%, against the 40% limit. 23 are one cohesive public or plugin contract, and
interfaces of 5 to 7 methods are reported. Records: `docs/backtest-triage/{kubernetes-kubernetes,prometheus-prometheus}/isp-fat-interface.jsonl`
(keyed on the interface declaration, since findings print no `file:line`); see
`docs/backtest-triage/go-arms-2026-12-25.md`.
Caveat: the labelers used few tool calls (the isp labeler 4), so their reading was shallow, and "rubric written first, author labeled first" is the author's account, not verifiable from the repo.
