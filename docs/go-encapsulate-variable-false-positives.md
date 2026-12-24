# `go-encapsulate-variable` check — known false positives

Tracks noise from `go-encapsulate-variable` (`src/encapsulate_variable.rs`). Check new
occurrences here before re-investigating.

## Mechanism

A write `x.Field = v` / `x.Field++` is flagged when `Field` is uppercase-first, the declaring
package differs from the writer's, and the declaring type's name does not end in a
`DTO_SUFFIXES` entry. `x` must be syntactically typed `pkg.T` / `*pkg.T` (parameter, `var`,
`:=` composite literal). Test files are skipped. `pkg.Var.Field = v` and writes through call
results or interface values are not seen. Suppress one site with
`// kibitzer:ignore encapsulate-variable -- <reason>`.

## Backtest log

### kubernetes/kubernetes (`kibitzer check architecture encapsulate-variable`, debug build, ~3m50s)

| Run | Allowlist | Findings |
|-----|-----------|----------|
| 1 | the 9 required suffixes (`Config`, `Options`, `Opts`, `Params`, `Args`, `Request`, `Response`, `Settings`, `Result`) | 2161 |
| 2 | + `Configuration`, `Status`, `Spec`, `Stats`, `Condition`, `Info`, `Record`, `Row` | 997 |

Run 1 was dominated by API/data-shaped types (322 `*Configuration`, 237 `*Status`, 128
`*Condition`, 126 `*Spec`, 109 `*Stats`, 101 `*Row`), all public-and-mutable by design, hence
the added suffixes. Run 2's top types are still data structs (`Pod`, `Table`, `Event`,
`APIResource`, `Device`, ...). 408 of the 997 are under `staging/src`, 227 under `pkg/apis`
(conversion/defaulting/fuzzer code that fills API objects).

**Triage of run 2** — sample of 13 findings (every 83rd line of 997), judged from the
finding text and package paths only; the code was not opened, so this is an estimate (n=13):

- Likely false positive (API object filled by conversion/defaulting/fuzz/test-util code): 11
  (`SetDefaults_MutatingWebhook`, `copyHPAScalingRules`, `Convert_*`, `fuzzDNS`,
  `v1FuzzerFuncs`, `FakeNodeHandler.UpdateStatus`, `ConvertToTable`, `downloadLegacy`,
  `registerResourceHandlers`, `buildLeafTemplate`, `securityContextFromPodSecurityContext`).
- Plausible true positive: 2 (`GracefulTerminationManager.GracefulDeleteRS` writing
  `ipvs/util.RealServer.Weight`; `checkRegistry.EvaluatePod` writing
  `api.LevelVersion.Version`).

Not established: a full-corpus true-positive rate. Remaining noise is "filling a type from
another API package"; a per-package scope (e.g. skip declaring packages named `*/api/*`,
`*/apis/*`) is a candidate follow-up, not done here.

### Second corpus repo and extra Go repos (same build, run-2 allowlist)

`docs/backtest-repos.md` lists only two Go repos: kubernetes and `stapler-squad`;
`BurntSushi/ripgrep` and the other corpus repos are not Go, so this Go-only check does not
apply to them. caddy and casbin were run in addition.

| Repo | Findings | Reading |
|------|----------|---------|
| tstapler/stapler-squad (corpus) | 107 | Types by count: `BacklogItemUpdate` 21, `ReviewItem` 18, `Rule` 15, `PipelineModeContentFields` 9, `ProfileDefaults` 8, `ItemSourceUpdate` 6, ... — update/input/payload structs filled by callers, i.e. mostly data-shaped types; individual findings were not opened, so true-positive count is unknown. |
| caddyserver/caddy | 80 | 25 shown (every other line) all in `caddyconfig/httpcaddyfile`: the Caddyfile adapter filling `caddytls.*`/`caddyhttp.*` JSON-config structs (`ACMEIssuer.Challenges`, `Server.AutoHTTPS`, `TLS.Automation`, ...) — config-builder pattern, judged false positives from the finding text. Lines 26+ not read. |
| casbin/casbin | 10 | All 10 in `util_log.go`: `Enforcer` filling `log.LogEntry` fields (`Subject`, `Object`, `RuleCount`, `Error`, ...) — a plain log record, judged false positive. |

### Run 3 — structural exemptions (release build)

Decision: keep the check in `default_checks()` (the item requires it) and cut the dominant
noise structurally rather than ship the ~85% estimated false-positive rate from run 2. Added
the `Entry` suffix and an exemption for types declared under an `api`/`apis` path segment.

| Repo | Run 2 | Run 3 |
|------|-------|-------|
| kubernetes/kubernetes | 997 | 287 |
| casbin/casbin | 10 | 0 |
| caddyserver/caddy | 80 | 80 |

The run-3 Kubernetes findings were not re-triaged, so their true-positive rate is unknown.
caddy's builder-package pattern (`caddyconfig/httpcaddyfile`) is deliberately not exempted;
suppress with `kibitzer:ignore` or file a follow-up for a configurable scope.

Extractor limits: locals are keyed by bare name per function without block scoping, closure
parameters are not collected, and for promoted fields the reported type is the one named on
the local, not the embedded declarer.

On these two repos no finding looked like a real encapsulation gap; that is a reading of the
text, not of the code, so treat "0 true positives" as unverified. Candidate follow-up: a
suffix for record types (`Entry`) and/or a package-scope exemption for builder packages.

## Rust arm (issue #218): default-on

`src/encapsulate_variable_rust.rs`, same check name and `kibitzer:ignore encapsulate-variable`
directive, same `DTO_SUFFIXES`. Module = file. Mechanism, all syntactic:

- The declaring struct has at least one plain-`pub` named field, an inherent (non-trait) `&mut self` method in some `impl` (Rust arm: `Drop::drop`, `Iterator::next` etc. do not count),
  and a name unique in the repo (so there is no module resolution to guess at).
- The parameter's type is written as a bare name or a `crate::`/`self::`/`super::` path. A foreign
  path (`ext::Account`) or a `use .. as Account` alias is not matched to the in-repo struct, and a
  parameter name re-bound in the body (including struct-pattern shorthand `let W { a } = s`) is dropped.
  A name imported by a `use` whose first segment is not `crate`/`self`/`super` or a repo file/directory stem (`use ext::Account;`) is also dropped.
- A function **parameter** typed `T`, `&T` or `&mut T` is assigned to (`x.f = v`, `x.f += v`,
  `x.f[i] = v`, `x.f.g = v`) from a different file than the one declaring `T`, outside `T`'s own `impl`.
- One finding per (file, function, type), at the first write, naming every field written.
- Not flagged: `&mut x.f` borrows, locals the function built (`let x = T { .. }`, `T::new()`),
  `pub(crate)` and private fields, plain-data structs with no `&mut self` method, test code
  and `tests/`, `benches/`, `examples/`.

### Why these narrowings

A first, wider cut (every write including `&mut x.f`, and locals built from `T { .. }`/`T::ctor()`)
gave 63 findings on servo and deno. Reading them showed two idioms that are not defects in Rust:
`&mut x.f` passed to a helper is how code splits a borrow across disjoint fields (most of the dropped findings),
and `let mut t = T::default(); t.flag = true;` is initialisation, not a bypass (the servo `EntityTypes`
cluster). Both were removed before the numbers below; the "not demonstrated bad" case rests on the
narrowed check, which was triaged after the narrowing, not on the first cut.

### Hand-built examples (the evidence the owner's 2026-12-23 rule asks for first)

Unit tests in `src/encapsulate_variable_rust.rs` and `tests/encapsulate_variable_cli.rs`.

| Shape | Result |
|---|---|
| `fn reset(a: &mut Account) { a.balance = 0; }`, `Account` in another file with `pub balance` and `fn deposit(&mut self, ..)` | fires |
| `a.balance += 2`, `a.history[0] = 3`, `a.pos.y = 4` | fires |
| `a.deposit(3)` (the setter route) | silent |
| `let r = &mut a.balance;`, `take(&mut a.history)` | silent |
| `let mut a = Account::new(); a.balance = 1;` and `Account { .. }` literals | silent |
| plain data struct, no `&mut self` method | silent |
| private field, `*Config` named type, same-file write, `#[cfg(test)]` write, duplicate type name | silent |
| `// kibitzer:ignore encapsulate-variable -- why` at the write | suppressed |

### Corpus backtest (debug build, `kibitzer check architecture encapsulate-variable <repo>`)

| Repo | Findings |
|---|---|
| BurntSushi/ripgrep | 0 (about 4s) |
| servo/servo | 1 |
| denoland/deno | 10 |
| casbin/casbin (Go arm unchanged) | 0, matching run 3 above |

The three Rust repos hold 2812 `.rs` files together. Re-run after the shadowing/generics fix: identical counts (0 / 1 / 10).
Re-run after restricting the mutator gate to inherent impls (trait `&mut self` methods such as `Drop::drop` no longer count): identical counts again (0 / 1 / 10), so none of the 11 findings depended on a trait-only mutator.

ripgrep, servo and deno have been through code review, so a low count is expected and is not
evidence against the check. Author-triage of all 11 (read from the source, not independent):

- Plausible true, 7: `servo/components/net/cookie_storage.rs:169` assigns `ServoCookie.creation_time`
  although `ServoCookie` has its own mutators (`touch`, `set_expiry_time_in_past`); six deno `napi`
  functions (`ext/napi/node_api.rs`, `js_native_api.rs`, `util.rs`) bump `Env.open_callback_scopes`,
  `next_async_id`, `last_error`, `last_exception` directly from three files instead of through `Env`.
  A maintainer could defend the napi sites as FFI bookkeeping, so "plausible", not "confirmed".
- False, 4: deno `ext/web/console` fills or brackets the `Ctx` options struct (`apply_options`,
  `finish_options`, `indentation_lvl += 4` around a call, `circular_error_message`), a builder-style
  state bag.

4 of 11 false (36%; a 95% Wilson interval is roughly 15% to 65% at n=11, so this is a small sample and
the interval is wide). No ADR-006 30-finding sample was taken, per the owner's 2026-12-23 rule.

### Default-on decision

Default-on. (a) The hand-built table above shows it fires on the defect shapes and stays silent on the
idiomatic ones. (b) The corpus findings, honestly triaged, are majority plausible-true, and the main
false cluster (`Ctx`) is a known shape. (c) A 36% false rate on 11 findings is not demonstrated bad, though the sample is small, mostly
from one repo (deno), and self-triaged after the rules were tuned on it. The Go arm's higher
early rate (about 85% in run 2) was cut structurally, not accepted, so it is not a precedent for
tolerating noise. Default-on is the owner's call (D6); revisit if
`report_false_positive` reports show the napi-style "FFI handle bookkeeping" shape recurring.

Shadowing: a parameter name rebound anywhere in the function body (`let` whose initialiser does
not mention the name, `for`, closure parameter, `if let`/`match` arm) is dropped; `let env =
check_env!(env)` re-derives the same variable and is kept, and a parameter whose type is a generic
parameter in scope (`fn f<Account>(x: &mut Account)`) is ignored; both trade recall for silence.

Known gaps: receivers that are not parameters (closure args, `for` bindings, call results) and
`pub(crate)` fields are not seen; type names are matched by bare name, so a repeated name is skipped.
