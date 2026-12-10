# Requirements: go-tooling-usability-gaps

Source: backlog item 6b063312-0baa-4506-9992-6519eede4873,
[issue #188](https://github.com/tstapler/kibitzer/issues/188).

The full gap descriptions and the 22 acceptance criteria are in
[`../go-tooling-ux-gaps/requirements.md`](../go-tooling-ux-gaps/requirements.md).
Most of that work is merged (PR #191) or in draft PR #197. This document covers
what is still open.

## Open requirement: AC6

> The suggested partition avoids `method_separated_from_receiver_type` blockers by
> keeping each receiver type with its methods in the same part.

The review at `e3fb05d` marked this PARTIAL: `split-sim --suggest` still separates a
type from its methods when the type is declared only in `_test.go` files.

Reproduction (compiles under `go vet`):

| File | Contents |
|---|---|
| `alpha.go` | `type Alpha` and a method |
| `beta.go` | `type Beta` and a method |
| `helpers_test.go` | `type fake struct{}` |
| `beta_test.go` | `func (f *fake) Run()` |

Expected: `helpers_test.go` and `beta_test.go` land in the same part, and the
suggestion reports no `method_separated_from_receiver_type` blocker.

### Must hold

- A receiver type and all its methods share a part, whether the type and methods are
  declared in source files, `_test.go` files, or both.
- Earlier fixes stay fixed: generic receivers (`Stack[T]`), and `export_test.go`
  methods on source types.
- An explicit `--partition` assignment still overrides auto-assignment (AC2).
- External test packages (`package foo_test`) are not merged with in-package types of
  the same name.

## Also required before shipping

- CI `test` check on PR #197 passes.
- AC1-5 and AC7-22 do not regress.

## Out of scope

Anything beyond the 22 acceptance criteria.
