# Validation Plan: api-compat-visibility-escalation

**Date**: 2026-12-26 · Complexity 1: one test per requirement. No UX surface or migration.

## Happy Path Scenario
Given a merge base with a private `func doWork()`, when the user renames it to `DoWork` and runs `api-compat-go`, then exactly one `additive (review needed)` finding shows both declarations and the remediation.

## Requirement → Test Mapping
Inputs and expected text come from plan.md "Story 2" (backlog table and acceptance bullets); its other bullets are extra edge cases, not repeated here. Files: T = `src/api_compat/tests.rs`, C = `src/checkers/api_compat.rs`, F = `src/config.rs`.

| Requirement | File | Test | Type |
|---|---|---|---|
| R1 one finding, before/after, remediation | C | `check_should_ReportOnePromotionWithRemediation_When_GoFuncExported` (new; assert the remediation text too) | Integration |
| R2 Go | T | `compare_should_ReportPromotion_When_GoNameCapitalized` | Unit |
| R3 Rust | T | `compare_should_ReportPromotion_When_RustItemBecomesPub` | Unit |
| R4 Python | T | `compare_should_ReportPromotion_When_PythonNameExposed` (rename and `__all__`) | Unit |
| R5 JavaScript | T | `compare_should_ReportPromotion_When_JsBindingOrMemberExposed` (include `_x`->`x`, absent from plan) | Unit |
| R6 TypeScript/TSX | T | `compare_should_ReportPromotion_When_TsPrivateModifierDropped` (run as both `TypeScript` and `Tsx`; plan has no TSX case) | Unit |
| R7 name absent from base | T | `compare_should_ReportNothing_When_PublicNameIsNew` | Unit |
| R8 removal and escalation independent | T | `compare_should_ReportBoth_When_OneRemovalAndOnePromotion` | Unit |
| R9 members not repeated | T | `compare_should_ReportOwnerOnly_When_StructAndMethodPromoted` | Unit |
| R10 docs row and limits | `docs/api-compat-check.md` | Review against plan task 3.2 | Manual |
| R11 per-language backtest and FP rate | `scripts/api-compat-backtest.sh` | Plan task 3.1, baseline vs head; rates recorded in the doc | Manual |
| R12 advisory | F | `default_checks_register_api_compat_for_every_supported_language_as_advisory` (existing) | Unit |
| R13 diff-only | C | `check_should_StaySilent_When_FileIsNewOrOnlyPrivateCodeChanged` (existing) | Integration |
| R14 no new dependency | `Cargo.toml` | `git diff --exit-code $(git merge-base master HEAD) -- Cargo.toml Cargo.lock` | Static |
| R15 no config needed | F | Same existing test as R12 (registered in `default_checks()`) | Unit |
| R16 no extra git calls | `src/api_compat/` | After commit: `base.rs` unchanged, and no added `git_command`/`git_stdout`/`Command::new` line under this directory | Static |

## Test Stack and Coverage
`cargo test api_compat` (built-in harness; temporary git repo for checker tests). Coverage: `cargo tarpaulin --out Stdout`, target ≥80% line.

**Coverage**: 16/16 requirements (9 new tests for R1-R9, 2 existing tests for R12, R13 and R15, 2 static checks, 2 manual).
