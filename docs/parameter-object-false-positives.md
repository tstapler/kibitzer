# `parameter-object` check — corpus results and known false positives

`parameter-object` (`src/parameter_object.rs`) flags a `(name, type)` parameter group of
2+ that recurs exactly across 3+ functions/methods (Fowler's *Introduce Parameter
Object*). It runs by default at Advisory severity, batch trigger only. Parameter data
exists for Go, TypeScript/TSX and Rust (`SymbolNode::params`); other languages are skipped.
Rust is a separate, opt-in name, `parameter-object-rust` ([Rust](#rust)).

Reproduce: `kibitzer check architecture parameter-object <repo-dir>` (clone the corpus
with `scripts/clone-backtest-repos.sh`).

## Corpus run (final build)

| Repo | Findings | Notes |
|---|---|---|
| kubernetes/kubernetes | 2410 | Go; see triage below |
| microsoft/vscode | 3231 | TypeScript; see triage below |
| BurntSushi/ripgrep | 0 | Rust; see [Rust](#rust) |
| apache/cassandra | 0 | Java, no param extraction |
| denoland/deno | 155 | TypeScript; scannable since `import_graph` skips non-UTF-8 files instead of aborting |
| servo/servo | 0 | Rust; see [Rust](#rust) (also scannable after the same fix) |

`kibitzer check backtest parameter-object` (replayed through `backtest::ModelBacked`)
scanned 3227 transcripts / 2400 snapshots and produced 5 findings, all the same group
(`itemID string, sb *strings.Builder`, 3 helpers in one `stapler-squad` file, seen across
5 edit snapshots). Each snapshot builds its model from one file alone, so only clusters
inside a single edited file can appear. The corpus run above is the main evidence.

## Triage

The checker includes unexported symbols (`needs_private_symbols`), since repeated groups
mostly live in internal helpers. An earlier exported-only run produced 1211 (k8s) and 275
(vscode) findings.

Method: read a 40-finding sample (20 per repo, `shuf` with a fixed seed) of the final
build and classified each by eye. This is a judgement call, not a ground-truth label set.

- About 14 of 40 looked like real candidates (e.g. `uid, gid`; `deltaTop, lineHeight,
  lineNumber`; `action, annotations, eventtype, reason`; `parentToolCallId, session`).
- About 20 of 40 were noise: (`db, sql`), (`params, signal`), (`..., level`),
  (`ctx, width`), `_`-prefixed names, callback parameters, framework hook shapes.
- The rest were ambiguous.
- A 20-finding deno sample: about 6 plausibly real (`address, port`; `dirfd, pathLen,
  pathPtr`), the rest noise (Node-API shapes such as `cb, data` and `actual, expected`, a
  121-function `a number, b number` group in a `tests/registry` fixture, untyped
  parameters grouped by name alone).
- The noise share is well above the ~20% false-positive target and the volume is high, so
  the check stays Advisory. A repo that finds it too loud can narrow it via
  `.kibitzer/inspect.json` (see `docs/suppressing-checks.md`) or extend
  `architecture.parameter_object_suppress`.

## False-positive classes

1. **Blank params** (`_ *v1.Pod, _ string`) grouped as if named. Params named `_` or
   unnamed are dropped.
   Functions with more than 10 usable params are skipped entirely.
2. **Injected services** (`logService ILogService`, `ServicesAccessor`) in VS Code. (m)
   Types shaped `I` + capital + lowercase (so not Go's `ID`), and `ServicesAccessor`, are
   dropped. Heuristic; it will also drop a real `IFoo` data interface.
3. **Interface implementations**: the same full signature on methods of 3+ distinct
   types. Skipped; a `ctx` parameter doesn't defeat the match. Free functions implementing one callback type (e.g. 23 k8s
   `validate.*` functions sharing `fldPath, op`) are still flagged.
4. **Test and fixture code**: `_test.go`, `*.test.ts`, `*.spec.ts` and `fixtures/`
   or `testdata/` directories. Skipped. Test helpers under other paths
   (`test/e2e/...`) are still flagged.
5. **Go `testing` boilerplate** (`t *testing.T`, `b *testing.B`). Added to the default
   suppression list with `ctx context.Context`.

## Remaining known false positives (not mitigated)

- **Untyped TypeScript parameters** (`cb, data`) match on name alone, so unrelated functions
  that happen to reuse names group together.
- **Node-API polyfills** mirror Node's own signatures (`actual, expected`, `cb, data`).
- **Fixture trees outside `fixtures/`/`testdata/`** (e.g. `tests/registry/...`) are scanned.

- **Framework conventions** that repeat by contract: k8s conversion functions
  (`in *X, s conversion.Scope`), `(newObj, oldObj runtime.Object)` strategy hooks,
  `(w http.ResponseWriter, req *http.Request)`. Add them to
  `architecture.parameter_object_suppress` per repo; setting that key replaces the
  default list outright.
- **Old/new pairs** (`newPod, oldPod`): a legitimate pair, rarely a missing type.
- **Printf-style tails** (`format string, args ...interface{}`).
- **Callback parameters** (`handler (event: any) => void, node EventTarget`).
- **TypeScript rest/destructured params** (`...args`, `{a, b}`) are not extracted, unlike
  Go variadics.
- **Overlapping clusters**: a function can belong to several reported clusters, since only
  strictly-contained subsets with the same member count are collapsed.

## Rust

`parameter-object-rust` is opt-in (`kibitzer check enable parameter-object-rust`). It skips
`impl Trait for X` methods (the trait fixes the signature; this is the Rust analogue of the Go
`ctx`/`*testing.T` suppression), `#[cfg(test)]`/`#[test]` code and `tests/`, `benches/`,
`examples/` and `build.rs`. Lifetimes are erased, so `&'a Config` and `&'b Config` group.
A single function with three same-typed parameters does not fire: the check needs the group to
recur across 3 functions (`primitive-obsession-rust` covers the struct-field case).

### Corpus run (2026-12-22, release build, `kibitzer check architecture parameter-object-rust`)

Snapshots as `scripts/rust-backtest.sh` makes them (tracked files minus `tests/`, vendored dirs).

| Repo | Findings |
|---|---|
| BurntSushi/ripgrep | 27 |
| denoland/deno | 869 |
| servo/servo | 1004 |

Before this change all three were 0 (Rust was gated out of the checker).

### Judged sample

30 findings, 10 per repo (`random.Random(42)` over the sorted findings). **Judged by the author of
the check, so this is not an independent labelling.** True positive: the parameters are data that
belong together and a reviewer would plausibly accept a struct. False positive: a runtime handle or
context is in the group, the pairing is incidental, or the group comes from `cfg` variants of one
function.

| Repo | True | False |
|---|---|---|
| ripgrep | 3 | 7 |
| deno | 3 | 7 |
| servo | 4 | 6 |

**20/30 false (67%), Wilson 95% interval 49%-81%.** The upper bound is far above the 40% bar, so
the Rust arm is opt-in.

### Rust false-positive classes

- **Runtime handles**: `scope: &mut v8::PinScope` (deno), `cx: &mut JSContext` and
  `&LayoutContext` (servo) travel with everything.
- **`cfg` variants**: three `#[cfg(..)]` definitions of one `from_entry_os` count as three
  functions (ripgrep `crates/ignore/src/walk.rs`).
- **Idiomatic trait API shapes**: `haystack: &[u8], at: usize` across `Matcher` default methods.
- **WebIDL constructor plumbing** in servo (`window`, `cx`, `options`, `context`).

### Transcript backtest

`kibitzer check backtest parameter-object-rust`, 2026-12-22 over 1843 session transcripts (1132 snapshots checked, 403 edits unreconstructable): 70 findings, 32 not marked
pre-existing. They were not judged individually.
