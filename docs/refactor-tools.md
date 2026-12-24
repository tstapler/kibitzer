# Refactor tools

Six MCP tools let an agent go from an architecture finding to a mechanical refactor:
three read-only tools that are always available, and three write tools that are inert
unless the repository opts in. Currently one operation is supported: `split_package`.
For Go, whole files move to new sub-packages and importers are rewritten. For Rust, top-level
items move to new child modules and the old paths are re-exported (see
[Rust modules](#rust-modules)).

Every tool takes `path` (any path inside the repo). Every response is JSON. Errors have
the shape `{"error": "<message>", "code": "<code>"}`. Listed collections are capped at
50 items, with a `*_truncated` flag and a count alongside.

## Opting out of write tools

`apply_refactor`, `apply_split_refactor`, `verify_refactor` and `revert_refactor` work with no
config. A `.kibitzer/inspect.json` that contains the following makes them return
`write_tools_disabled` and change nothing (an unparseable config also refuses):

```json
{ "allow_write_tools": false }
```

Read-only tools never check this flag.

## Uncommitted changes

`apply_refactor` refuses (`dirty tree: <files> has uncommitted changes`) when any file the plan
touches is modified, staged or untracked in git, so a refactor never mixes with your unreviewed
edits. Other dirty files are ignored, and a directory that is not a git repo is not checked.
Pass `"allow_dirty": true` on the request to apply anyway. (`apply_split_refactor` already
refuses any dirty tree.)

## Read-only tools

### `suggest_refactors`

Request: `{"path": "/repo", "scope": ["example.com/app/svc"]}` (`scope` optional; package
prefixes; empty means the whole repo).

Response:

```json
{
  "suggestions": [
    {
      "operation": "split_package",
      "package": "example.com/app/svc",
      "partition": [{"name": "svcstore", "symbols": ["Store", "NewStore"]}],
      "evidence": {"cycles_resolved": 1, "importers_affected": 3},
      "feasible": true,
      "blockers": [],
      "mcp_call": "plan_split_refactor(operation=\"split_package\", args={...})"
    }
  ],
  "abstained": [
    {"operation": "split_package", "package": "example.com/app/util",
     "reason": "in an import cycle, but its files form a single connected component: no clean partition to propose"}
  ],
  "truncated": false
}
```

It abstains, with a reason, rather than recommending on thin evidence.

### `simulate_split`

Request: `{"path": "/repo", "package": "example.com/app/svc", "partition": [{"name": "svcstore", "symbols": ["Store"]}]}`.
Symbols not listed stay in the original package.

Response:

```json
{
  "feasible": true,
  "blocker": "",
  "violations_resolved": 1,
  "violations_introduced": 0,
  "importers_affected": 3,
  "importer_list": ["example.com/app/api"],
  "importer_list_truncated": false
}
```

### `plan_split_refactor`

Request: `{"path": "/repo", "operation": "split_package", "args": {"package": "...", "partition": [...]}}`.
Never writes to the working tree; the plan is persisted under the worktree's git dir
(so plans survive a socket reconnect and are scoped to the worktree).

Response:

```json
{
  "plan_id": "9f2c4a1e7b3d5c60",
  "staleness_token": "f38b5e0dd5ead95fd645b416093177d3c3cbc210",
  "operation": "split_package",
  "edits": [{"file": "svc/store.go", "kind": "write", "description": "move to svcstore"}],
  "edit_count": 1,
  "edits_truncated": false,
  "importers_touched": ["api/handler.go"],
  "importers_truncated": false,
  "exported_surface_changes": ["svc.Store -> svcstore.Store"],
  "verification_steps": ["go build ./..."],
  "touched_paths": ["svc/store.go", "svcstore/store.go", "api/handler.go"],
  "touched_paths_truncated": false
}
```

`touched_paths` lets callers in other worktrees detect overlap before applying.

## Write tools

All three take `{"path": "/repo", "plan_id": "<id from plan_split_refactor>"}`.

### `apply_split_refactor`

Applies the plan atomically, stages (does not commit) the changes, then runs the plan's
verification steps. If verification fails the tree is rolled back.

Response: `{"applied": true, "rolled_back": false, "diff_summary": "...", "verification": {...}}`.

Refusals (no file is changed):

| `code` | Cause |
|---|---|
| `write_tools_disabled` | a found config sets `allow_write_tools` to `false`, or does not parse |
| `unknown_plan` | no such plan id |
| `stale_plan` | HEAD moved since `plan_split_refactor` (`staleness_token` mismatch) |
| `dirty_tree` | uncommitted changes in the working tree |
| `lock_conflict` | another session's plan holds a lock on an overlapping path |
| `not_applicable` | the plan was already applied or reverted |

### `verify_refactor`

Re-runs the verification steps of an applied plan. Response: the verification result.

### `revert_refactor`

Restores every file the plan touched to its pre-apply content, provided the files are
still uncommitted and unmodified since apply. Response:
`{"reverted": true, "files": ["svc/store.go", ...]}`.

## Rust modules

`split_package` works on a Rust module with no configuration. The `package` is the module key
the architecture model reports (`mycrate::util` for `src/util.rs`); `partition` names child
modules and the top-level items (`struct`, `enum`, `fn`, `trait`, `const`, `static`, `type`)
that move into them. `impl` blocks, with their attributes and doc comments, move with the type
they implement. Items you do not list stay behind.

For `src/util.rs` and a group `counter`, the plan writes `src/util/counter.rs` (for `lib.rs`,
`main.rs` or `mod.rs` the child sits beside the file) and rewrites `src/util.rs` to declare
`mod counter;` and re-export the moved items with the visibility they had (`pub use`,
`pub(crate) use`, or a private `use` when the remainder still calls the item). Importers
therefore need no edits: `importers_touched` still lists the module's importers, but no plan
edit touches them. The child file gets copies of the parent's `use` lines (under
`#![allow(unused_imports)]`; a bare relative `use Item::*;` naming a parent item becomes
`use super::Item::*;`) and `use super::{..}` lines for names it takes
from the remainder or from another group.

A moved item whose own visibility, or whose method or field visibility, is `pub(super)`,
`pub(in ..)` or `pub(self)` is refused (`unsupported_visibility`): those paths mean something
else one module deeper.

What the plan does to visibility, and reports in `exported_surface_changes`:

- A private item, method or field of a moved item is widened to `pub(super)` only when another
  part of the module, or a module nested under it (which sees the parent's private items), names it.
- Tuple-struct fields widen together with the struct's name.

Inside a moved item, a leading `self::` is rewritten to `super::` and a leading `super::` to
`super::super::` (paths inside nested inline `mod`s are left alone), and names read through
inline format captures (`println!("{LIMIT}")`, `{:w$}`) count as references.

`simulate_split` is feasible when the partition is valid and no two parts depend on each other.
References are found by identifier name, not type resolution, so a local variable that shadows a
moved name can add a spurious dependency; a mutual dependency is reported as
`violations_introduced` with the symbols involved. `cargo check --all-targets` against the
nearest `Cargo.toml` is the verification step, so `apply_split_refactor` rolls back a split that
does not compile. It builds default features for the host target only, so a module behind a
`cfg`-gated `mod` is refused at plan time instead of being verified vacuously.

Refusals specific to Rust (`plan_split_refactor` reports `infeasible` with the reason):

| Cause | Reason text contains |
|---|---|
| a listed symbol is not a top-level item | `not a top-level item` |
| group name is a Rust keyword or not `[a-z_][a-z0-9_]*` | `must match` |
| group name equals an existing item, `mod` or `use` name | `collides` |
| moved item carries a `cfg` attribute | `cfg attribute` |
| the module (or an ancestor) is declared under a `#[cfg]`-gated `mod`, or has an inner `#![cfg]` | `cfg-gated` |
| moved item is `pub(super)`, `pub(self)` or `pub(in ..)` | `changes meaning in a child module` |
| two parts reference each other | `new module cycle` |
| module is not under a crate's `src/`, or is a `src/bin/<name>.rs` root | `only modules under` / `binary root` |

Known gaps: the remainder keeps its old `use` lines, so a split can leave an unused-import
warning there; `macro_rules!` items, `mod` items and `use` items cannot be moved; `suggest_refactors`
does not propose Rust splits (it only reads the Go cycle evidence); if the crate does not build
before the split, verification fails and the split is rolled back.

Backtest numbers are in [backtest-repos.md](backtest-repos.md#rust-module-split-split-refactor-ops).

## Safety properties

- Edits are confined to the repository root; any plan path escaping it is rejected.
- Concurrent sessions: applying takes a per-path lock; the second of two overlapping
  plans is refused with `lock_conflict`.
- Plan state is on disk, not in the per-session model, so it works through the shared
  socket server (`--socket`) and stdio alike.

## Finding hints

Architecture findings gain an optional `operation` field:

```json
{"name": "split_package", "mcp_call": "plan_split_refactor(...)", "feasible": true, "blocker": ""}
```

It is advisory only: it does not change severity or suppression, and findings serialized
before the field existed still deserialize (`#[serde(default)]`).
