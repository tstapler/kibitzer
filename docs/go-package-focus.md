# Go package focus

`go-package-focus` is an **advisory** check that asks one question of a Go package: do two
or more groups of types in it never reference each other? It produces review leads, never a
verdict. Package size, compile time and "SOLID scores" are not evidence of lost focus, and
no output of this check is CI-gateable (see [ADR-001](../project_plans/go-package-focus/decisions/adr-001-advisory-only-no-ci-gate.md)).

Run it: `kibitzer check architecture go-package-focus <dir>` (text), or
`kibitzer go package-focus <dir> [--mode size-only|graph-only|combined]` (JSON).
It is registered in the architecture model registry but is **not** in `default_checks()`
yet; see [Threshold decisions](#threshold-decisions).

## What it measures

Every method collapses into its receiver type's node, so a single type whose methods fall
into groups is never reported here (that is Extract Class territory, see the inventory
below). Types and free functions are then joined by:

- resolved call edges inside the package (calls from `init()` are ignored),
- field accesses that reach another type's field,
- embedding / `implements` edges,
- parameter types (a function taking `*ParseContext` belongs with `ParseContext`).

A package qualifies when it has at least 2 components that each hold at least 2 types and at
least 4 types overall. Non-`.go` files, `_test.go` files and generated files are excluded.

## Existing receiver and SOLID signals

| Signal | Source | Scope | Known coverage gaps |
| --- | --- | --- | --- |
| LCOM | `src/architecture_checks.rs` `LcomChecker` | method groups within one type | does not see whole-package responsibilities |
| God Class | `src/god_class.rs` | one type (ATFD/WMC/TCC) | syntactically typed locals only |
| Extract Class candidates | `src/extract_class.rs` | method groups within one type | methods without field accesses are left out |
| ISP fat interface | `src/isp_fat_interface.rs` | interface vs. its actual consumers | embedded/promoted methods, consumers reached through fields, containers, some returns, dot imports |
| DIP concrete coupling | `src/architecture_checks.rs` `DipConcreteCouplingChecker` | package-pair imports | concrete dependencies alone are not violations |
| Instability / abstractness | `src/architecture_checks.rs` `InstabilityChecker` | package-level `Ce`/`Ca` | counts distinct package pairs since the `fan_in_out` fix |
| OCP, LSP | none | none | not inferable statically; no check claims them |

`go-package-focus` does not duplicate these: the type super-node rule means a finding always
spans at least two types.

## Split decision checklist

Answer these before acting on a finding. Act only if every "yes" below holds.

1. Can you name the capability each component owns, in a few words?
2. Does one component own its state and dependencies (no field or lock the other reaches into)?
3. Is there a credible caller that needs only one of them? (One caller is enough; several is stronger.)
4. Are the resulting imports acyclic, in one direction?
5. Would the split avoid exporting private state or locks, and avoid clients importing both packages to do anything useful?
6. Would an in-package alternative (reorganize files, refactor a type) fix the same problem more cheaply?

Prefer `internal/` for the extracted package. Public support and module versioning are separate decisions.

## Keep-together signals

The check stays silent (or, where noted, marks the finding `[informational]`) when it sees:

- a shared parse/session context all symbols receive (cohesive large parser),
- package-level `sync`/`atomic`/`chan` variables (shared lock or state machine; silent, and the variable names are not surfaced),
- `init()` registration (the init edge is not a connection),
- a generated-file banner,
- `main` or `cmd/` packages with 5 or more distinct imports (wiring, reported `[informational]`),
- `_test.go`-only import cycles.

## Enforcement vs. advice

| Kind | Example | Gate in CI? |
| --- | --- | --- |
| Dependency policy | forbidden imports, declared layer direction (`dependency-rules`) | Yes, these are agreed facts |
| Structural advice | `go-package-focus`, instability, LCOM, God Class | No, advisory only |

An inferred responsibility boundary is a hypothesis; a forbidden import is a rule.

## Output

First line of an advisory finding:

```text
[go-package-focus] Candidate split in <pkg>: separate <A> from <B> (advisory)
```

Followed by one line per component (types, declaration count, state fields, unresolved
calls), then cross-boundary edges, import direction, required new exports, cycle risks, at
least one `contrary evidence:` line, and a `Coverage:` line. Size-only results and wiring
packages start `[go-package-focus] [informational]`.

### Programmatic output

`kibitzer go package-focus <dir>` prints a JSON array, one object per qualifying package,
ordered by package path:

| Field | Type | Meaning |
| --- | --- | --- |
| `package` | string | package path |
| `level` | `"advisory"` \| `"informational"` | |
| `hypothesis` | string | named responsibility hypothesis |
| `components[]` | object | `label`, `types[]`, `symbols[]` (declaration ids), `state_fields[]`, `external_calls[]` (unresolved callee text) |
| `cross_boundary_edges` | string[] | resolved references crossing the boundary; always empty today, because a report exists only when none cross |
| `import_direction` | string | direction a split would need |
| `required_new_exports` | string[] | symbols a split would have to export; always empty today, for the same reason |
| `cycle_risks` | string[] | cycle notes (test-file edges are ignored) |
| `contrary_evidence` | string[] | always at least one item |
| `coverage` | object | `private_symbols_skipped`, `generated_files_skipped`, `files_with_parse_errors`, `test_import_edges_excluded`, `unresolved_edges`, `notes[]` |

## Known coverage gaps

- `kibitzer go package-focus` runs the checker directly: it reads only `go_package_focus_max_type_nodes` from `.kibitzer/inspect.json`, so a repo's `disabled` list does not apply to it.
- **Return types, struct field types and interface satisfaction** are not edges. Two components can look disconnected while one returns the other's type.
- **Parameter-type matching** is a plain identifier scan; a local type name that coincides with a parameter or generic type-parameter name creates a false edge (this errs toward silence).
- **Generics**: type-parameterized code may inflate or hide edges (noted in `coverage.notes`).
- **Embedded interfaces** and promoted methods are only seen through explicit embedding edges.
- **Dynamic calls** (function values, reflection, interface dispatch) are unresolved; the count is in `coverage.unresolved_edges`.
- **Build tags / platform variants**: one configuration is modeled.
- **Incomplete history**: no change-history corroboration exists yet.
- **External consumers** of the package are unknown.
- Package-level shared state is detected from source text (`var` declarations mentioning `sync.`, `atomic.` or `chan `) and suppresses the whole package, a deliberately conservative rule.

## Threshold decisions

Provisional, not calibrated. Constants live in `src/go_package_focus.rs`.

| Constant | Value | Note |
| --- | --- | --- |
| types per component | 2 | graph-only mode uses 1, and requires at least 2 type nodes in total |
| minimum type nodes | 4 | the plan proposed 6, but 2 components x 2 types already implies 4, and 6 would reject the decoder/storage case |
| maximum type nodes | 60 | above it type clustering is skipped; an `[informational]` file-level fallback is emitted instead (see "Large packages"). Configurable, see below |
| size-only | 15 files or 120 symbols | informational only |

### Large packages

Above the type-node cap the report stays informational (never `advisory`) and, instead of
an empty note, groups the package's files by shared types: two files land in one group when
they declare, or define methods on, the same type. Each group is a `components` entry labelled
with its file names; files declaring no types form their own group, labelled with the
prefix `(files declaring no types) `. When every file is linked through shared types there are fewer than two
groups, so no split is suggested and only the "too large to cluster" lead remains. The grouping
ignores calls between groups, so treat it as a starting point for `split-sim`.

Raise or lower the cap in `.kibitzer/inspect.json`:

```json
{ "architecture": { "go_package_focus_max_type_nodes": 120 } }
```

### Package size in hook mode

`go-package-size-hook` is a default check that fires on `PostToolUse` when a saved `.go` file's
package directory passes 2000 non-test, non-generated lines or 20 files. It reports once per saved
file at line 1, even when the edit does not touch line 1, so every edit to a non-test file in an
oversized package reports it (see the
[diff-scoping backtest](#backtest-of-the-size-hooks-diff-scoping-exemption-2026-12-10)). Saves of
`_test.go` files never trigger it. The batch `go-package-size`
check is separate. Override the thresholds in `.kibitzer/inspect.json`; the entry replaces the
default, so it must repeat `checker`, `severity` and `triggers` (omitting `triggers` runs it on
every trigger). Unknown option keys are ignored, and a non-integer value is a config error:

```json
{
  "checks": [{
    "name": "go-package-size-hook",
    "checker": "go-package-size-hook",
    "severity": "advisory",
    "triggers": ["PostToolUse"],
    "options": { "lines": 3000, "files": 30 }
  }]
}
```

With `"severity": "blocking"`, edits to an already oversized package are blocked too, including
edits that shrink it: this check has no git-HEAD baseline.

`architecture hotspots --exclude-tests` and `--exclude-glob <glob>` drop test and generated files
from the churn report. Globs match the repo-root-relative path and are anchored there (`*` does
not cross `/`), so write `**/*_gen.go`, not `*_gen.go`. `[` is a literal, not a character class;
a pattern that matches nothing excludes nothing.

### Backtest of the large-package fallback and hook check (2026-12-08)

Against `stapler-squad` (debug build, `--mode combined`): 8 reports, 3 of them above the 60-type
cap (`server/mcp`, `server/services`, `session`). Before this change all 3 were an empty
"too large to cluster" note; now they carry 14, 93 and 103 file groups. Most groups are
single-type files, so the grouping is a starting point rather than a recommendation.
`split-sim --suggest` on `server/mcp`, `session/mux` and `executor` produced 1-3 candidates
each with no `method_separated_from_receiver_type` blocker; every candidate was still
infeasible, for real reasons (build-tagged/platform files, production import cycles).
`kibitzer check backtest go-package-size-hook`: 15 snapshots, 2 findings, both packages genuinely
over the limit (9637 lines/48 files, 5548 lines). `architecture hotspots --exclude-tests` removed
the two `_test.go` entries from a top-8 list.

### Backtest of the follow-up fixes (2026-12-10)

Release builds of `master` (3254a59) and this change. `check native go-package-size-hook`, one
file per package directory: identical output on 127 `stapler-squad` directories (16 fire) and the
first 600 of `kubernetes` (27 fire). `split-sim --suggest` is identical on the 9 `stapler-squad`
packages with external test files. Intended differences, covered by tests rather than this
comparison: hook mode reports the size finding even when the edit misses line 1, and a `blocking`
size finding is no longer downgraded as predating the edit.

### Backtest of the size hook's diff-scoping exemption (2026-12-10)

Release builds of `master` (3254a59) and this change. Each non-test `.go` file was sent to
`kibitzer hook` as two `PostToolUse` payloads: an `Edit` of one unique line other than line 1, and a
`Write` of the whole file. "Reports" counts payloads whose output names `go-package-size-hook`.

| Corpus | Files (package dirs) | `Edit` reports, before | `Edit` reports, after | `Write` reports, before and after |
| --- | --- | --- | --- | --- |
| `stapler-squad` (d320c038c), all files | 746 (106) | 0 | 485 (65%), in 16 dirs | 485 |
| `kubernetes` (0ba07e08), first 600 files | 600 (238) | 0 | 78 (13%), in 6 dirs | 78 |

Before, diff scoping dropped the line-1 finding from every such edit. After, an edit reports exactly
when a rewrite of the same file would. The cost is repetition: in a repo with large packages most
edits carry the advisory. Raise the thresholds or disable the check if that is too noisy.

`kibitzer check backtest go-package-size-hook` does not exercise this: transcript replay never
applies diff scoping. It gave the same result for both builds (8 snapshots, 2 findings).

The later review fixes to `split-sim` (shell-quoted `--partition` lines, bounded alias chains) left
`--suggest --format text` byte-identical to 3aa1e91 on 33 of 106 `stapler-squad` package
directories, 15 of them with suggested partitions; the run stopped at its time limit.

### Smaller behavior changes (2026-12-10)

These are covered by tests, not by a corpus comparison.

| Change | Test |
| --- | --- |
| `go-package-focus` findings are always advisory, including informational reports | `informational_reports_are_still_capped_at_advisory_never_blocking` |
| In the large-package fallback, a group of files without types is labelled `(files declaring no types)` | `large_package_typeless_file_lands_in_a_helpers_group_not_counted_as_type_group` |
| `kibitzer go package-focus` honors `go_package_focus_max_type_nodes` | `package_focus_honors_the_configured_type_node_cap` (`tests/go_cli.rs`) |
| `go-package-size-hook` rejects a non-integer `lines` or `files` option | `non_integer_option_is_a_config_error` |
| `architecture hotspots` ignores an `--exclude-glob` longer than 512 bytes | `glob_length_limit_is_inclusive` |
| The MCP `split_sim` tool caps `max_ref_sites` at 1000 | `effective_max_ref_sites_defaults_and_caps` |

### Backtest of oversized generated files in the size hook (2026-12-10)

A generated file too large to read whole no longer counts toward the file total. Release builds of
`master` (af3b579) and this change gave identical `go-package-size-hook` output, one file per
package directory, on `kubernetes` (0ba07e08: 246 reports before and after) and `stapler-squad`
(d320c038c: 16 before and after). The only Go file
over 2 MiB in `kubernetes` is in a directory that does not fire. The change is covered by
`oversized_generated_file_does_not_count`.

### Backtest of the generic receiver fix (2026-12-10)

Methods on `Stack[T]` were owned by `Stack[T]`, never matching type `Stack`. Compared with 33c9604:

- `go package-focus` on `stapler-squad`, `client-go`, `apiserver`, `apimachinery`: owners lose
  their type parameters and methods and fields join their type; `apimachinery` is unchanged.
- The six architecture checkers on the same four trees, and `split-sim --suggest` on their 12
  packages with generic receivers: identical.
- `kibitzer run` on 11 of the 12 directories with generic receivers: one new finding,
  `extract-superclass` on `synctrack`'s `AsyncTracker[T]` and `SingleFileTracker`, which do share
  three fields. `stapler-squad/session` exceeded the 90s limit and was not compared this way.

### Backtest of test-file methods in `--suggest` (2026-12-10)

Compared with 0a7a827 on 58 packages (Go standard library, `stapler-squad`, `apimachinery`,
`client-go`): candidates with a `method_separated_from_receiver_type` blocker fell from 14 of 101 to
1. The remaining one (`net/http`) is a false blocker: `package http` and `package http_test` test
files each declare `dumpConn` and `roundTripFunc`, and the blocker check matches types by name.

### Mode comparison

Fixtures (`testdata/dogfood-architecture/`):

| Package | Truth | size-only | graph-only | combined | Verdict |
| --- | --- | --- | --- | --- | --- |
| `mixed_concerns` | split | no finding | advisory | advisory | accept (graph, combined); size-only abstains |
| `cohesive_parser` | keep | no finding | no finding | no finding | accept (correct silence) |
| `shared_lock` | keep | no finding | no finding | no finding | accept (correct silence) |

Real corpus: `kubernetes/staging/src/k8s.io/apimachinery/pkg` (commit as cloned under
`~/code/github.com/kubernetes/kubernetes`). Totals: size-only 7 informational leads,
graph-only 50 findings, combined 8 (6 advisory, 2 "too large to cluster"). Verdicts are the
author's reading of type names and file layout, not owner-reviewed:

| Package | Mode(s) | Verdict | Rationale |
| --- | --- | --- | --- |
| `util/net` | combined | accept | interface/route probing vs. `PortRange` parsing are unrelated capabilities in separate files |
| `util/strategicpatch` | combined | reject | `kindItem`/`sliceItem` are helpers used by the patch code through locals; the edge is invisible to the model |
| `util/managedfields/internal` | combined | reject | `Manager`/`TypeConverter` are coupled through interface signatures (return types untracked) |
| `watch` | combined | abstain | `StreamWatcher` returns `Event`, an untracked edge; a `watch/stream` extraction may still be reasonable |
| `runtime/testing` | combined | abstain | test fixtures; a split is possible but low value |
| `api/validate` | combined | abstain | 832 unresolved edges and generics make the evidence weak |
| `api/validate/constraints` | graph-only only | reject | `Integer`/`Unsigned` are sibling constraint types of one capability |
| `conversion/queryparams` | graph-only only | reject | `Marshaler`/`Unmarshaler` are mirror interfaces |
| `runtime`, `apis/meta/v1` | combined | not adjudicated | too large to cluster |

Reading: graph-only is far too noisy (50 findings, sampled ones rejected); combined removes
most of that but still rejects 2 of its 3 decided cases (1 accept). Roughly **2 of 3 decided
combined findings were false positives**, far above the 20% bar the plan set, from a sample of
three decisions, which is too small to be a rate. **Do not add `go-package-focus` to
`default_checks()`** until the model tracks return/field types and the adjudication is
repeated on more packages with the owner.

### Wider Go corpus (2026-10-24)

`kibitzer go package-focus <repo> --mode <m>`, reports / of which advisory (the rest are
informational), release build at the commit of this change, repos as cloned under
`~/code/github.com`:

| Repo | size-only | graph-only | combined |
| --- | --- | --- | --- |
| `kubernetes/kubernetes` | 109 / 0 | 1114 / 921 | 113 / 100 |
| `etcd-io/etcd` | 16 / 0 | 62 / 58 | 9 / 8 |
| `caddyserver/caddy` | 7 / 0 | 21 / 17 | 5 / 1 |
| `cli/cli` | 6 / 0 | 155 / 61 | 9 / 5 |
| `prometheus/prometheus` | 18 / 0 | 77 / 71 | 13 / 9 |

Graph-only is unusable at this scale (hundreds of advisories on kubernetes). Combined is
still roughly 100 advisories on kubernetes, far too many to review as defaults.

Adjudicated sample, author's reading of type names, unreviewed by the owner:

| Package | Verdict | Rationale |
| --- | --- | --- |
| `caddy/modules/logging` | reject | independent encoders/writers are registered Caddy modules; one package is the plugin convention |
| `etcd/etcdutl` | reject | cobra command implementations (`HashKV` printers, `migrate`) grouped as one CLI |
| `etcd/pkg/featuregate` | reject | `Feature`/`FeatureGate` are coupled through return and field types, which the model does not track |
| `etcd/.../v2stats` | reject | `LeaderStats` and `ServerStats` are siblings of one stats capability |
| `etcd/.../etcdhttp` | accept | health-check endpoints vs. peer-member handlers are separate HTTP capabilities |
| `etcd/client/pkg/testutil` | abstain | grab-bag test helpers; a split is possible but low value |
| `etcd/server/embed` | abstain | `Config` vs. CORS `accessController`; coupling through fields not visible |
| `etcd/.../storage/schema` | abstain | migration actions vs. backends; unclear without call-site reading |
| `etcd/.../storage/wal` | abstain | WAL decoding vs. version visitor; unclear |

1 accept, 4 reject, 4 abstain: the precision picture matches the apimachinery sample (most
decided findings are false positives), so the "do not add to `default_checks()`" decision
stands. The recurring false-positive shapes are plugin/command registries, types coupled
through return/field types, and sibling types of one capability.

Refactor check: the output of all three modes is byte-identical before and after the cleanup commit on etcd, caddy, cli and prometheus.

Transcript replay (`kibitzer check backtest go-package-focus`, 4584 transcripts, 2119
snapshots): 0 findings. Expected, since replay builds a model from one file at a time and
this check needs the whole package; it shows the check does not fire on single-file edits,
not that it is quiet on real packages.

## Build cost (separate axis)

`kibitzer go build-cost <dir>` runs `go build -debug-actiongraph` twice (cold, then warm)
with a private `GOCACHE`, so the shared cache is never cleared or written, and prints action,
compiled and cache-hit counts. On Go below 1.19, or above the newest tested version (1.26),
it prints a diagnostic and exits 0; the same applies when no `go` binary is on `PATH`. `-debug-actiongraph` is internal Go machinery with an
unversioned schema; the parser reads only `Mode` and `Cmd`. Do not run it from per-edit
hooks, and do not read build seconds as evidence about responsibilities. See
[ADR-002](../project_plans/go-package-focus/decisions/adr-002-build-cost-debug-actiongraph.md).

Example on a 7-action module with Go 1.26: cold 3 compiled / 0 cache hits, warm 0 compiled / 3 cache hits.

## `fan_in_out` correction

Coupling (`Ce`/`Ca`) now counts each distinct `(from, to)` package pair once; before, every
import statement in every file counted. Backtest before/after on `kubernetes/kubernetes` and
`BurntSushi/ripgrep` (release builds of `ad3202d` vs. this change):

| Check | Repo | Findings before | Findings after | Notes |
| --- | --- | --- | --- | --- |
| coupling | kubernetes | 1896 lines | 1243 | 631 distinct finding identities removed, 0 added; counts such as "imported by 25 distinct packages" were raw edge counts (17 distinct for `k8s.io/api/batch/v1beta1`) |
| coupling | ripgrep | 4 | 0 | all four were raw-edge counts (e.g. `ignore` "imported by 27") |
| instability | kubernetes | 370 | 381 | 29 identities removed, 40 added |
| dip-concrete-coupling | kubernetes | 1222 | 1241 | 173 removed, 194 added, same cause as instability |
| instability, dip-concrete-coupling | ripgrep | 8, 5 | 8, 5 | unchanged |

The added instability and DIP findings are not new problems: deduplication lowers `Ca` more
than `Ce` for packages imported from many files, so `I = Ce/(Ca+Ce)` moves across the 0.3
threshold in both directions. Example: `k8s.io/api/batch/v1beta1` had `Ca` 25 (raw) vs. 17
(distinct) and now reports `I=0.23`, in the zone of pain. This is a metric correction, not
"only removals"; the plan's expectation of removals only did not hold for the
`I`-threshold checks.

Reproduce with `scripts/fan-in-out-backtest.sh ad3202d` (builds the baseline in a throwaway worktree, prints identity counts with numbers normalized; re-run on 2026-10-24 with identical counts; the script uses `$CARGO_TARGET_DIR` for the current tree and needs several GB, so keep it off a small tmpfs). Not every change is a removal: `coupling` only loses findings, while `instability` and `dip-concrete-coupling` also gain some, all traced to the `Ca` shift above.

## Changing thresholds

Backtest first: [backtesting.md](backtesting.md) and [backtest-repos.md](backtest-repos.md).
