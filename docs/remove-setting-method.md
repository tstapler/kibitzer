# `remove-setting-method` check

Fowler's Remove Setting Method (`src/remove_setting_method.rs`,
[issue #57](https://github.com/tstapler/kibitzer/issues/57)). Run with
`kibitzer check architecture remove-setting-method`.

## Mechanism

Go, TypeScript/JavaScript, Java and Kotlin (opt-in); Rust is the separate `remove-setting-method-rust` (below). A setter is a method named `Set*`/`set*`
(uppercase after the prefix) that writes exactly one receiver field, reads no field, and makes
no calls. It is flagged when no call site names it (callee's last segment, resolved or not), or
every call site is a same-directory `New*`/`new*` function whose name contains the setter's
type name (or is bare `New`/`new`).

Outside Go the setter must be non-public, not `protected` and not annotated (`@Autowired`,
`@Inject`, `@JsonSetter`: a framework calls it by reflection) (a TS/JS method is never `exported`, so
an exported owning class stands in, whether by inline `export`, `export { T }`, `export default T`,
`export = T`, `module.exports = T`, `exports.X = T`, any `export` declaration (`const`, `let`, `var`,
`function`, `class`, `interface`) whose statement, to the next column-0 line, names `T` (a factory, a
subclass, a holder, a signature), a function or const that an export list or `module.exports` names and
whose own body names `T`, or a multi-line `{ .. }` object that lists it), every call must come from the owning type's constructor, that constructor body
must be flat (no nested braces or arrow, so a closure cannot run later) and call the setter on
`this` or unqualified (not on another instance), and every textual mention of the name (files that failed to parse included) must be accounted for by a declaration or a call edge. Python
has no field data and stays silent.

Skipped: exported setters outside an `internal/` path segment, test files, and types with an
`implements` edge. Callers match by name alone, so a same-named setter on another type
suppresses the finding (fewer findings, never more).

Known limits: guard-only setters (`if v == "" { return }; x.f = v`) and method values
(`register(x.setName)`) are invisible to the model; a fluent builder setter used only outside
the repo is indistinguishable from an unused one. A Java setter reached only through Kotlin
property syntax (`b.name = x`) leaves no mention of the setter name and can be flagged; this is
unverified and not guarded.

## Suppression

`kibitzer:ignore` directives are **not** applied to this check (architecture checks ignore them
except `encapsulate-variable`; see `suppressing-checks.md`). Scope or disable it through
`.kibitzer/inspect.json`. It is not in `default_checks()`: its false-positive rate is not yet
established on real code (see below), so it stays opt-in via `kibitzer check architecture`.

## Backtest (release build, final code)

| Repo | Findings | Time | Reading |
|------|----------|------|---------|
| kubernetes/kubernetes | 0 | 46s | — |
| tstapler/stapler-squad | 0 | 11s | — |
| cli/cli | 0 | 5s | — |
| go-chi/chi | 0 | <1s | — |
| caddyserver/caddy | 0 | 2s | — |
| hashicorp/terraform | 3 | 10s | `ResourceInstanceBuilder.SetAddr/SetResourceInstanceObjectSrc/SetProviderAddr` (`internal/stacks/stackstate/state_builder.go`); `grep -rnE` over the whole repo finds no caller, so true positives (dead builder API). Name-based grep would miss reflection callers. |

`kibitzer check backtest remove-setting-method` (transcript replay) scanned 4802 transcripts,
2030 snapshots checked, with no findings.

Not established: the "only called from constructors" branch fired on none of these repos, so it
is covered by unit tests only. The sample (3 findings, one pattern) is too small to claim a
false-positive rate. `cli/cli`, `go-chi/chi` and `caddy` are not in `docs/backtest-repos.md`;
they were added as extra Go repos.

## Rust

`remove-setting-method-rust` is on by default for Rust. It reads `.rs` sources directly because
Rust has no call edges, and reports only a non-`pub` `set_<field>(&mut self, v)` that does nothing
but `self.<field> = v` and is called only by its own type's constructors. A setter nothing calls is
left to rustc's `dead_code` lint. Gates, examples, corpus numbers and known gaps:
[remove-setting-method-false-positives.md](remove-setting-method-false-positives.md).
