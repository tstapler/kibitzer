# ADR-004: Rust call graph is gated on a measured go/no-go spike

**Status**: Proposed (decision pending Story 6.1 report; amended in repair round 3: threshold rule pre-approved by the owner under decision D3, wording aligned with Story 6.5)
**Date**: 2026-11-14

## Context
`call_graph_supports` is Go/TS/JS only. Rust method calls are `call_expression` over `field_expression`; without type info `recv.method()` and trait dispatch are ambiguous (`research/stack.md` section 2). The call graph blocks `list_callers/callees`, `push-down-method`, and six deferred checks that stay `Planned (needs approval)` unless this spike is GO (`feature-envy`, `isp-fat-interface`, `single-call-site-delegation`, `remove-middle-man`, `remove-setting-method`, `go-encapsulate-variable`; the plan's "Deferral dispositions" is authoritative). The earlier "nine" counted checks the plan later pulled into Epic 7 without the call graph (`lcom`, `god-class`, `extract-superclass` need field accesses, not calls).

## Decision
Run Story 6.1 first (in parallel with Epics 2-4). GO requires >= 70% correct resolution on a 50-call manual sample of free-fn, `Type::method` and `self.method` calls in ripgrep; unresolved calls must be reported as unresolved, never guessed. GO unlocks Stories 6.2-6.4. NO-GO sets the `list_callers`/`list_callees` rows to `Planned(#issue)` with the spike report as the reason (Story 6.5); `push-down-method` is unaffected and stays `NotApplicable` (Story 6.4's gate decides separately). The owner pre-approves this threshold rule in the single up-front decision request (D3), so the decision after the report is mechanical and the owner is notified and may veto; an owner-approved NO-GO satisfies the requirements success metric (amended: a gap is "implemented, or recorded as Planned with issue ref and owner-approved NO-GO"). `push-down-method` is not part of the GO payload by default: it stays `NotApplicable` (trait methods cannot be pushed down, `research/features.md` 3.3) unless the measured-count gate in Story 6.4 passes.

## Consequences
Plan cost is explicit and follows the plan's task classes (Tasks 6.1a M + 6.1b M + 6.1c S = 130 + 130 + 55): spike 315k raw tokens (about 466k CU) always, about 795k raw more (Stories 6.2-6.4, about 1,177k CU) only on GO; the earlier "~150k / ~900k" figures were wrong. Field-access feasibility is reported in the same spike for `lcom`/`god-class`.
