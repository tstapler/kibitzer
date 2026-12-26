# package-size-rust: backtest and known false positives

Opt-in, advisory, whole-repo (batch mode only). The Rust sibling of `go-package-size`: it sums
production lines per module directory and reports a module that is large, spread over several
oversized files, and not dominated by one of them. It stays opt-in: after narrowing, the author's
own labeling still finds most findings are not defects (see Promotion decision).

- A module directory is the direct `.rs` files of one directory inside a Cargo crate, plus the
  `foo.rs` that roots `foo/`. Child directories are their own modules.
- Not counted: generated files, `tests/`, `benches/`, `examples/` paths, `tests.rs`, `build.rs`,
  `#[cfg(test)]`/`#[test]` items, and files declared by `#[cfg(test)] mod name;`.
- Comments and blank lines count, as in the Go check.
- Reported only when all four hold (constants in `src/architecture_checks.rs`):
  1. more than 6000 production lines (the first cut used the Go bar of 2000);
  2. at least 3 files over 500 lines, `rust-file-size`'s bar (the Go check's own comment describes
     the shape as "several oversized files, not just one");
  3. no file holds 60% or more of the module (then the problem is that file, which `rust-file-size`
     reports);
  4. not a flat registry: fewer than 12 files, or a median file of at least 300 lines (one command,
     DOM interface or op per file).
- The finding is anchored to line 1 of the module's root file (`mod.rs`, `lib.rs`, `main.rs`, or the
  `foo.rs` that roots `foo/`), else its largest file. `scope` and `kibitzer:ignore` therefore apply:
  put `// kibitzer:ignore package-size-rust -- <why>` in the first 10 lines of that file.

## Enable

```json
{ "checks": [ { "name": "package-size-rust", "architecture_checker": "package-size-rust",
                "severity": "advisory" } ] }
```

## Why the first cut was narrowed

2000 lines is routine for a Rust module directory. Walking the corpus (every directory of
production `.rs` files, tests/benches/examples excluded; `wc -l`, so approximate), the share of
directories above each bar:

| Repo | directories | > 2000 | > 4000 | > 6000 | > 10000 |
|---|---|---|---|---|---|
| ripgrep | 18 | 7 | 3 | 3 | 1 |
| deno | 153 | 68 | 44 | 30 | 14 |
| servo | 208 | 78 | 43 | 25 | 9 |
| bevy | 259 | 92 | 43 | 27 | 12 |
| nushell | 223 | 65 | 32 | 15 | 6 |

A bar that a third of all directories clear flags normal code. Raising the line bar alone does
not separate defects either (the 6000 bar still leaves cohesive engines such as `bevy_ecs::query`),
hence the file-shape conditions above. A cheap cohesion signal was tried and rejected: the
connected components of sibling-to-sibling `use super::x` / `crate::...::x` references. It did not
separate the labeled true positives from the false positives (for example `deno::lsp` and
`deno_crypto` are both one component), so it was not added.

## Backtest (2026-12-24, release build)

`kibitzer check architecture package-size-rust <repo>` (the whole tree, no snapshot exclusions),
baseline = the first cut at `d57f79a`, head = this change. Corpus commits: ripgrep `3fce3b5`, deno
`60e01b1`, servo `7821ec2`, bevy `d2fc315`, nushell `ec48483`, kibitzer `af3b579`, plus this
repo's tree.

| Repo | before (first cut) | after |
|---|---|---|
| ripgrep | 6 | 1 |
| deno | 62 | 22 |
| servo | 77 | 9 |
| bevy | 74 | 17 |
| nushell | 54 | 4 |
| kibitzer `af3b579` | 7 | 0 |
| kibitzer (this tree) | 8 | 0 |
| **total, first six** | **280** | **53** |

## Judgment (by the change's author, so not an independent judgment)

Every one of the 53 findings was labeled (no sampling), from the directory's file list with sizes
and file names, plus the crate it sits in. Definition, applied the same way throughout:

- **True positive**: the directory mixes two or more separable responsibilities (file names fall into
  groups that serve different concerns), so a reviewer could reasonably ask to nest one group into its
  own submodule.
- **False positive**: one cohesive concern (a parser, a query engine, a resolver); or a catalog of
  peer items such as widgets, ops, DOM interfaces or syscalls; or a module already organized with
  subdirectories whose flat remainder is cohesive.
- When in doubt the finding is labeled false positive.

Result: **11 true, 42 false. False-positive rate 79.2%, Wilson 95% interval 66.5% to 88.0%.**

True positives: `bevy_ecs::entity`, `bevy_render`, `bevy_ui`, deno `cli` root, `deno::lsp`,
`denort`, `deno_napi`, `deno_core`, `deno_resolver`, `servo-net`, `servo-script::event_loop`.
False positives (42): every other finding, by group: bevy ECS engine modules (`query`, `schedule`,
`system`, `world`, `entity_access`, `pbr::render`) and `bevy_reflect`, `bevy_asset`, `bevy_pbr`,
`bevy_ui_render`, `bevy_inspector`, `bevy_gizmos`; widget and control catalogs (`bevy_feathers::controls`,
`bevy_ui_widgets`, `deno_webgpu`, `deno_crypto`, `deno_node::ops`, `deno_web`, `deno::tools`,
`nu-command::filesystem`, `servo-script::dom::{indexeddb,stream,window,node}`); single-concern engines
(`deno_http`, `deno_node_crypto`, `deno_node_sqlite`, `deno_cli_parser`, `deno_core::{runtime,uv_compat}`,
`node_resolver`, `deno_npm::resolution`, `deno_ops::op2`, `ast_buffer`, `web::console`, `nu-parser`,
`nu-protocol::value`, `nu-tui`, `ignore`, `servo-layout` and its `display_list` and `flow::inline`).

Reconciling the earlier numbers. The first author-labeled sample (6 of 30 false, 20%, and the
2026-12-24 triage of 44 of 152, 28.9%) called a finding false only when the module's largest file was
at most 1000 or 1100 lines. That measures overlap with `rust-file-size`, not whether splitting the
directory helps: 50 of today's 53 findings have a file above 1100 lines, so that rule would call them
all true. An independent labeler measured about 68% false on the first cut; labeled with the
definition above, the narrowed set is 79% false, so narrowing removed most of the volume (280 to 53)
but not the share of findings a reviewer would dismiss. The 53 labels are the author's, made with a
rubric that leans false-positive; an independent re-label would likely land between this figure and
68%.

## Promotion decision

Not promoted. The owner's rule is a Wilson upper bound on the false-positive rate of at most 40%;
the measured lower bound is already 66.5%. The hand-built examples pass
(`package_size_rust_tests` in `src/architecture_checks.rs` and `tests/package_size_rust_cli.rs`), but
what distinguishes the true positives (a grab-bag of unrelated concerns) from the false ones (a big
cohesive concern) is semantic, and no signal the model offers separated them. A candidate for a
future attempt is a name-cluster signal (files sharing a stem prefix that already look like a
missing submodule), which would need its own backtest.

## Known limits

- One-type-per-file directories can pass the registry condition when their files are medium sized.
- A big cohesive engine (an ECS query layer, a parser) is reported although it should not be split.
- A test-only file without a `#[cfg(test)]` on its `mod` line and not named `tests.rs` counts.

## Transcript replay

Not applicable: `check backtest` replays per-file checkers, and this is a whole-repo check.
