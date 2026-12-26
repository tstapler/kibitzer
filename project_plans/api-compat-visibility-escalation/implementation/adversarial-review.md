# Adversarial Review: api-compat-visibility-escalation

**Date**: 2026-12-26
**Verdict**: CLEAN (re-review of the revised plan, by reading; nothing implemented or run)

## Blockers
- [x] Already-public JS/TS bindings could be reported as promoted. Resolved: rule 1 now disqualifies any base
  public symbol whose `local` or `key` equals the identity, whatever its kind; the hidden set difference uses
  the same test; both directions are acceptance cases. No new blocker found.

## Concerns
- [x] The earlier five (aliased `const` export, `default` double finding, verbatim backlog tests, Python
  dunders, owner-prefix normalization) each now have a rule or task plus a test in the plan.

## Minors
- Rule 1's `key` clause also suppresses a real promotion when base had `export { other as parse }` beside a
  private `parse` that head now exports as `parse`. The key's signature change should still be reported.
- The Go sibling set in `compare` must be injectable for tests.
- Rule 7 should detect CommonJS from the AST, not by substring.
