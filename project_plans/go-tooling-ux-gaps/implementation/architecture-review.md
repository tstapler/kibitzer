# Architecture Review: go-tooling-ux-gaps
**Date**: 2026-12-08
**Verdict**: BLOCKED

## Blockers

- [ ] **Gap 5, Story 2.3.1 task 3** — Naming collision: the plan proposes `name() = "go-package-size"` for the new native `GoPackageSizeHookChecker`, but `file_size_checks()` already registers `whole_repo_check("go-package-size", "package-size")` in `default_checks()` (`src/config.rs:1019`). Both entries share the string key `"go-package-size"`. The test `default_checks_ids_are_unique()` (`src/config.rs:1588`) asserts `names.len() == sorted.dedup().len()` and will fail with two entries of the same name. The plan acknowledges this at task 3 ("if needed, use `go-package-size-hook`") but leaves the decision deferred to the PR. The name must be resolved before implementation: use `"go-package-size-hook"` as the native checker name and update the documented `inspect.json` override key in `docs/go-package-focus.md` to match.

## Concerns

- [ ] **Gap 3, Story 2.2.1 task 2** — Severity gate pseudocode is misleading: the plan writes `if level != Level::Informational { /* existing override */ }` using a bare `level` variable, but `check()` has no such local (`src/go_package_focus.rs:128-143`). The correct access path is `report.level`, read before `report.anchor.take()` consumes the struct. Recommended pattern: `let informational = report.level == Level::Informational;` before the take, then `severity_override: if informational { None } else { Some(Severity::Advisory) }`. An implementer following the pseudocode literally will get a compile error; clarify in the story.

- [ ] **Gap 1, Story 2.1.1** — External test package detection is underspecified: the stem-match algorithm detects `_test.go` files by filename suffix only. The plan calls for a `coverage.notes` warning "for external test packages (`package foo_test`)", but distinguishing internal (`package foo`) from external (`package foo_test`) requires inspecting the Go `package` declaration, not just the filename. The plan doesn't specify whether to parse the file header, check a `SymbolNode.package` metadata field, or fall back to treating all `_test.go` files as potentially external. If the warning is only meant to fire for external packages, the detection logic must be specified. If the warning fires for all `_test.go` files, the plan's framing is inaccurate.

## Re-review (iteration 1)

**Verdict**: CLEAN — blocker resolved.

Story 2.3.1 consistently uses `"go-package-size-hook"` for the new native checker name in every location that matters: `name()` return value (task 1), `config.rs` wiring note (task 3), and the `.kibitzer/inspect.json` override example (task 4). The Pattern Decisions table now includes a dedicated naming note explaining the rationale. The two distinct names (`"go-package-size"` for the existing architecture checker, `"go-package-size-hook"` for the new native checker) mean `default_checks_ids_are_unique()` (`src/config.rs:1588`) would pass. No remaining instance of `"go-package-size"` refers to the new checker.

## Nitpicks

- Story 1.1.1 adds both `#[command(version)]` (which wires clap's built-in `--version`/`-V`, exits before dispatch) and a `Version` variant in the `Command` enum (a subcommand). They serve different invocations — `kibitzer --version` vs. `kibitzer version`. Both are legitimate, but the plan should confirm both are required; if only `--version` is needed, the `Version` variant is unnecessary.

- Story 1.3.1 task 4 places a note about `architecture hotspots --exclude-tests` in `docs/go-package-focus.md`. Hotspots is a separate feature with no relation to go-package-focus; this note belongs in a hotspots doc (`docs/hotspots.md` or the CLI help string), not go-package-focus.md.
