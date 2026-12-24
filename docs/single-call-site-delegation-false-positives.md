# `single-call-site-delegation` check — known false positives

Tracks false-positive firings of `single-call-site-delegation`
(`src/single_call_site_delegation.rs`, with the shape test and call extraction in
`src/symbol_extract.rs` and call resolution in `src/arch_model.rs`). Check new occurrences
against this list before re-investigating from scratch. Interface-implementation misfires are
tracked as #117 and are not repeated here, except where TypeScript makes them much larger.

<a id="rust"></a>

## Rust: `single-call-site-delegation-rust` (on by default)

The Go/TS check above is opt-in and measured 96.9% false positives on Go
(`docs/arch-model-incremental.md`, candidate 4), so the Rust port does not reuse its rules as they
stand. It ships as a separate name, `single-call-site-delegation-rust`, **on by default** for Rust
(owner decision, 2026-12-23, reversing D6 in `docs/rust-parity.md`). `kibitzer check disable
single-call-site-delegation-rust` or a `!glob` in its `scope` turns it off. The Go/TS check skips
`.rs` files, so a mixed repo is not reported twice.

**Evidence rule.** Public corpora have been through code review, so a low or zero count there is not
evidence of a bad check, and ADR-006's 30-finding sample is not required. The case rests on (a)
hand-built positive and negative examples, (b) the corpus findings that do exist, triaged honestly,
and (c) a false-positive rate that is not demonstrated bad.

### What it flags

A private (no `pub`, no `pub(crate)`) function or method whose whole body forwards to one call and
that has exactly one call site in the repo. "Forwards" is stricter than the Go check: every argument
and the method receiver must be a parameter, `self`, or a field of a parameter, so a wrapper that
supplies a constant, builds a value, or chains off another call is a transformation and is not
flagged.

Not flagged, and why:

- Trait impl and trait default methods (the trait dictates them; this is the Rust half of #117, no
  type-implements-trait edge needed).
- A method forwarding to a call on its own field (`self.items.insert(k, v)`), or passing `self.field`
  as an argument: that is encapsulation (`remove-middle-man` territory, #228), not Inline Function.
- Generic fns and `impl Trait` parameters (the non-generic-inner idiom), a turbofish call
  (`f::<136>(x)`), `unsafe`/`extern`/`async` fns, tail `?` or `.await`, tuple-struct and variant
  constructors (`Some(x)`), closures, and `main`.
- Anything with an attribute other than `inline`, `must_use`, `allow`, `expect`, `doc`,
  `deprecated`, `cold`, `track_caller`; any fn inside an `impl` carrying such an attribute (`#[op2]`,
  `#[wasm_bindgen]`, `#[pymethods]`); any parameter carrying an attribute (`#[smi]`).
- A name used as a value (`.map(thin)`, `Self::thin` as an argument, a struct field, a `let`), or
  named in an attribute string (`#[serde(default = "thin")]`).
- `#[cfg(test)]` and `#[test]` code.

Call sites are counted through macro arguments (`println!("{}", thin(x))` is a call site), `static`
and `const` initializers, and module-level closures, so an unseen caller does not turn a two-caller
function into a one-caller one.

### (a) Hand-built examples

Each row is a test in `src/single_call_site_delegation.rs` (`rust_*`) or `src/symbol_extract.rs`
(`is_pure_delegation_*_rust_*`). The parity fixture and `tests/single_call_site_delegation_rust_cli.rs`
cover the default-on path with no config file.

| Shape | Result |
|---|---|
| `fn parse(raw) { parse_impl(raw) }` plus one caller | flagged |
| `return base();`, bare `sink();`, `Self::build()`, `self.load_impl(n)` | flagged |
| two call sites; one real call plus one inside `println!` | silent |
| call in a `static` initializer plus one real call | silent |
| used as `.map(t)` or `.map(Self::t)`; `#[serde(default = "t")]` | silent |
| `impl Display for X { fn fmt(..) { self.render(f) } }`; trait default method | silent |
| `pub fn`, `pub(crate) fn`, generic wrapper, `Some(x)`, `f()?; Ok(1)` | silent |
| `#[no_mangle] extern fn`; `#[cfg(test)]` helper; `#[op2] impl` method | silent |
| `s.lines().next()`, `helper(x, 1)`, `helper(make(x))`, `helper::<4>(x)`, `helper(&self.state)` | silent |
| `self.items.clear()`, `self.inner.load_all()` | silent |
| `fn t() { go() }` where `go` is defined in two modules | `t` flagged: it has one call site, and the ambiguous callee gets no edge |

### (b) Corpus run (2026-12-23)

`kibitzer check architecture single-call-site-delegation-rust <repo>`, release build, shallow clones
from `scripts/clone-backtest-repos.sh`: ripgrep `3fce3b5` (110 `.rs` files, 1 s), deno `60e01b1`
(1,052 files, 16 s), servo `7821ec2` (1,650 files, about 80 s).

| Repo | First cut (receiver and argument rules absent) | Final |
|---|---|---|
| ripgrep | 2 | 0 |
| deno | 54 | 4 |
| servo | 69 | 2 |

Re-run after the PR #255 review fixes (value uses in const/static/match-arm/block-tail/closure
bodies, `use .. as` aliases, `<S>::f` qualifiers all now suppress): same commits. A later fix (std method
calls no longer resolve to same-named free fns) moved deno from 3 to 4 (new: `ext/process/lib.rs`
`is_empty`); re-measured on the PR head (ripgrep 0, deno 4, servo 2). The zero-argument rule below
changed none of these counts.

**Handler stubs.** A fn with parameters whose single call takes none of them (`fn h(&self) {
Resp::success() }`, found on gravitational/teleport `rdpdr/scard.rs`, outside the corpus) used to pass
the "every argument is a parameter" rule vacuously. Such a call builds a value rather than forwarding,
so it is no longer flagged; a parameterless fn calling `Self::build()` still is.

The first cut accepted any one-call body. Reading its output showed the dominant misfires, and each
became a rule: iterator and builder chains (`s.lines().next().unwrap_or_default()`), wrappers that
supply a constant or turbofish, methods forwarding to their own field (`handle_*` event sinks,
`clear_damage`, `set_locked`), and `#[op2]` methods registered by a macro (`get_position`,
`set_icon_dark`). **These rules were tuned on this same sample, so the final numbers are not an
independent measurement.** The first-cut findings were not all labeled; only the shapes above were
read.

Final findings, all read in the clone:

| Finding | Verdict | Reason |
|---|---|---|
| [`deno cli/lsp/analysis.rs:164`](https://github.com/denoland/deno/blob/60e01b1dabc1fce03ccd819a01796b52496671a4/cli/lsp/analysis.rs#L164) `as_lsp_range_from_lint_diagnostic` | true positive | forwards two fields of its parameter to `as_lsp_range`; one caller at line 201 |
| [`deno cli/tools/bundle/html.rs:110`](https://github.com/denoland/deno/blob/60e01b1dabc1fce03ccd819a01796b52496671a4/cli/tools/bundle/html.rs#L110) `is_ascii_alpha` | true positive | renames `u8::is_ascii_alphabetic`; one caller at line 166 |
| [`deno cli/type_checker.rs:1593`](https://github.com/denoland/deno/blob/60e01b1dabc1fce03ccd819a01796b52496671a4/cli/type_checker.rs#L1593) `is_untagged_jsdoc_dynamic_import_range` | true positive | forwards `range.range.start`; one caller at line 1250 |
| [`deno ext/process/lib.rs:1572`](https://github.com/denoland/deno/blob/60e01b1dabc1fce03ccd819a01796b52496671a4/ext/process/lib.rs#L1572) `is_empty` | true positive | nested fn renaming `OsString::is_empty`; one caller at line 1581 |
| [`servo components/script/dom/globalscope/globalscope.rs:624`](https://github.com/servo/servo/blob/7821ec2dd43aeeefb1b65c4530732e6a1877f7f5/components/script/dom/globalscope/globalscope.rs#L624) `stream_handle_eof` | true positive | forwards to `controller_close_native`; one caller at line 688 |
| [`servo components/script/dom/fetch/headers.rs:497`](https://github.com/servo/servo/blob/7821ec2dd43aeeefb1b65c4530732e6a1877f7f5/components/script/dom/fetch/headers.rs#L497) `is_field_name` | false positive (needs discussion) | `is_token(name)` under the WHATWG term "field name"; the name carries spec meaning |

Five of six are true positives (83%); n is 6, so the Wilson 95% interval for the false-positive
rate is 3% to 56%. That is a small sample and does not reach ADR-006's bar; it is also not a
demonstrated-bad rate like the Go check's 31 of 32. The rate on code outside these three repos is
unmeasured. Findings are rare (6 across 2,812 files).

**Transcript replay.** `kibitzer check backtest single-call-site-delegation-rust`, 2026-12-23: 1,869
transcripts, 1,155 reconstructed snapshots, 409 edits unreconstructable, 0 findings. A whole-repo
model checker is replayed on one reconstructed file, so this cannot see cross-file callers; it shows
the check is silent on ordinary edits, not that it catches anything.

**Regression run (before and after).** Rust call sites now enter `ArchModel::call_edges`. Every
other model checker that could read them (`unreferenced-private-symbol`, `remove-middle-man`,
`push-down-method`, `remove-setting-method`, `feature-envy`, `god-class`, `extract-superclass-rust`)
was run with the pre-change binary (master at `e6c14a1`) and this build on servo and deno, and the
output compared byte for byte. Ripgrep ran all 23 registered model checkers on the first build
(before the two fixes below; it has no JS). Result: identical on all of them, after two fixes the
first servo comparison forced. Servo's `unreferenced-private-symbol`
dropped 43 JavaScript findings because a Rust `self.0(x)` call resolved to, and then masked, a
same-named JS getter named `0`. Call resolution now stays inside one side of the Rust/non-Rust line
(`resolve_call_edges`) and `unreferenced-private-symbol` ignores Rust's unresolved edges. One side
effect: a Go/TS/JS call no longer counts as a caller of a same-named Rust symbol either.
A default `kibitzer run` on ripgrep took 13 s against 12 s before.

### Known gaps

- Resolution is by name only (`resolve_one_call_edge`): a std method with the same name as a unique
  repo method (`x.get()` vs. a private `get`) counts as a call site, which can hide a finding or,
  for a function with no real caller, create a false single caller.
- Macro-generated functions and calls produced by `macro_rules!` expansion are invisible; token
  trees are scanned only for `name(` and `.name(` shapes. Module-level item macros
  (`thread_local!`, `lazy_static!`) and `macro_rules!` bodies get a synthetic caller, so calls in
  them count as sites.
- A function referenced only from another crate's `#[path]`/`include!` or a build script is not seen
  as having a second caller.
- Two `#[cfg]` variants of one fn share a name, so neither resolves and neither is flagged.
- Rust value uses and `use .. as` aliases in a descendant file module (`super::thin`) now suppress the
  finding; a macro call qualified as `<S>::f` or `S::<T>::f` counts as a `S.f` call site.

## Log

### 2026-10-19 — callback registration resolution

Same-package function and method value references set `SymbolNode.used_as_value`; the checker
does not recommend inlining those symbols. This covers `CheckPod: sysctlsV1Dot27`, object
shorthand, conditional callback arms and direct method references. Matching is conservative
by package and name, without lexical-shadow or receiver-type resolution. Controlled package
backtests removed six policy findings without adding findings in the checked describe, actions
and folding packages. The merged transcript CLI accepts architecture checkers, but models each
file in isolation; it does not reconstruct historical cross-file callers.

### 2026-10-12 — vscode/stapler-squad corpus backtest — callers resolved by name only

- **Repo**: `microsoft/vscode` `src/vs/platform/actions/common/actions.ts:499`
  (`MenuRegistry.getCommand`, whose sole "caller" is `CommandsRegistry.getCommand(...)`, a different
  class); `src/vs/workbench/api/test/common/extHostExtensionActivator.test.ts:275` (`reject`, "called"
  by the global `Promise.reject`).
- **Why it's a false positive**: the counted call site belongs to a different receiver.
- **Mechanism**: `resolve_one_call_edge` (`arch_model.rs:~605-643`) matches the last name segment
  regardless of receiver type. At least ~30 in vscode (agent heuristic lower bound; the true count
  needs type information).

### 2026-10-12 — vscode corpus backtest — TS class methods are never "exported"

- **Repo**: `microsoft/vscode` `src/vs/sessions/browser/parts/titlebarPart.ts:501`
  (`doCreateAuxiliaryTitlebarPart`, overridden in two other files); RPC endpoints such as
  `src/vs/workbench/api/browser/mainThreadLanguageFeatures.ts:179` whose one caller is in another
  process.
- **Why it's a false positive**: overridden/interface methods and cross-process endpoints can't
  be inlined.
- **Mechanism**: `js_ts_is_exported` (`symbol_extract.rs:85-89`) only checks for an
  `export_statement` parent, so every public method of an exported class is a candidate. The agent
  reports 3562 of 4227 findings are methods, about 2502 apparently public (regex, unverified).
  This is the TypeScript-scale instance of #117. In kubernetes, the agent's regex found 0 of 87
  method findings with a same-named interface method in the package.

### 2026-10-12 — vscode corpus backtest — builtin-wrapper hypothesis withdrawn

The original report misidentified `foldingRanges.ts:143` as a `Map.set` wrapper; it calls
`BitField.set`. A wrapper around a builtin can still be inlined into its caller: the
refactoring does not require the callee to be a repo function. No blanket exclusion is
justified by these examples.

## Fixed

### 2026-10-12 — kubernetes/stapler-squad/vscode corpus backtest — four caller-counting and shape bugs

- **Symptom**: findings for functions with several callers or call sites, or whose "delegation" is
  a closure. Examples: `setupCRDAndVerifySchema` and `pressKey` (called from `describe`/`it`
  callbacks, one recorded caller); `fileUserDataProvider.stat` (its own sole caller);
  `setField` (13 call sites in one component); `auth` (`return http.HandlerFunc(func(w, r) {...})`).
- **Mechanism**: (1) `walk_calls` dropped calls with no named enclosing function, so module-level
  `describe`/`Describe(func(){...})` callbacks contributed no callers; (2) `caller_counts` counted a
  self-edge as a caller; (3) it counted distinct callers, not call sites, while the message said
  "at that call site"; (4) `is_pure_delegation_body` accepted a call wrapping a closure.
- **Fixed by**: attributing a call inside a module-level anonymous function to a synthetic caller
  per outermost callback; ignoring self-edges; counting distinct call sites (message now says
  "exactly one call site"); rejecting a body whose statement contains an anonymous function.
  Re-run with the shipped binary, same kubernetes clone (A/B against the pre-change binary):
  489 → 263 findings; 13 findings are newly surfaced, and the three checked by hand
  (`deleteResourceQuota`, `increaseClusterSize`, `expectPodSuccess`) each have exactly one call site,
  previously hidden because it sat in a dropped callback. vscode went from 4227 to 2149 across the
  whole change set (not a controlled A/B). stapler-squad was not re-measured: it is a live repo and
  the pre-change binary hung on it.

### 2026-12-23 — PR 255 review — nested Rust modules and scoped model checks

A call from `app::sub::g` resolved against package `app` (the caller package was split at the first `::`), so a same-named root `helper` gained a phantom call site and `sub::helper` lost its real one. The split is now at the last `::`. Separately, a scoped model-based check (`**/*.rs`) no longer builds the whole-repo model when no file in the batch matches its scope. Ripgrep (110 `.rs` files): 0 findings before and after.

## Not logged here

Harness/corpus artifacts, not checker bugs: gitignored `stapler-squad/.claude/worktrees/` copies
(796 of 869 findings, since fixed by the walker change in `d3d6ffe`) and 258 vscode findings under
`/fixtures/` (verbatim copies of vscode source used as test input).
