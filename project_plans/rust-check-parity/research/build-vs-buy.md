# Rust check parity: build vs. buy

Date: 2026-11-14. Evidence labels: VERIFIED (opened/ran) vs INFERRED. The web searches were standard-mode snippets; items marked UNVERIFIED need a direct crates.io / clippy-docs check before the plan relies on them.

## Decision constraints (from requirements.md and CLAUDE.md)

1. Diff-aware: findings must attach to edited hunks, like every other default check.
2. Default-on, no toolchain needed: a Rust user running `kibitzer run` or the hook must not need `cargo`, `clippy-driver`, or a buildable workspace.
3. Per-check backtest plus a false-positive doc, and a 40% FP bar for default-on.
4. Parity guard: a test fails when a default check lacks a Rust classification.

## Findings

- **Clippy overlap is real, but the lints are mostly opt-in.** `unwrap_used` and `expect_used` are in the `restriction` group (off by default). `cognitive_complexity` was moved to `nursery`. `too_many_arguments` is `complexity` (on by default). `large_enum_variant` is `perf`. `let_underscore_must_use` exists, but its group was not confirmed (UNVERIFIED). Sources: [clippy issue 5418](https://github.com/rust-lang/rust-clippy/issues/5418), [Klocwork unwrap_used](https://help.klocwork.com/2026.1/en-us/reference/rs.clippy.unwrap_used.htm), [stricter clippy config](https://emschwartz.me/your-clippy-config-should-be-stricter/), [clippy lib.rs](https://rust.googlesource.com/rust-clippy/+/4ee120633c84f01da12302c9541e62a2b0b9a90b/clippy_lints/src/lib.rs). The lint-name guesses `single_call_fn`, `wildcard_imports`, `needless_range_loop`, and `manual_*` were not individually verified.
- **Clippy needs a compiling crate.** It is a rustc driver (type-checked HIR), so it requires `cargo`, a resolvable dependency graph, and a full build. It reports on whole crates, not hunks. Kibitzer must filter its output to the diff itself. (Well-known behavior; INFERRED here, not re-verified this session.) Several lints, such as `needless_range_loop`, are type-aware, which a pure tree-sitter port cannot replicate.
- **Clippy has no counterpart for most of kibitzer's structural smells.** Kibitzer's `primitive-obsession`, `parameter-object`, `introduce-special-case`, `split-loop`, and the hierarchy checks have no clippy equivalent (only `too_many_arguments` overlaps `parameter-object`). The overlap is therefore narrow: error handling (`unwrap`/`expect`/ignored `Result`), argument count, and complexity.
- **Plugin mechanism fits as a delivery channel, not as parity.** `docs/plugins.md` and `src/plugin.rs` show plugins are a machine-local, per-arch binary, installed from a manifest with sha256, and auto-injected into every repo. That is opt-in per machine, so it is not default-on for users who never install it. (VERIFIED by reading `docs/plugins.md`.) Whether a plugin's findings are diff-filtered by kibitzer was not checked (open question).
- **tree-sitter-rust version.** Kibitzer pins `tree-sitter-rust = "0.24"` with `tree-sitter = "0.26"` (VERIFIED, `Cargo.toml`). docs.rs shows 0.24.2 as the newest surfaced; `cargo search tree-sitter-rust` was not run, so no newer release is confirmed. No bump is indicated by this research. See [docs.rs tree-sitter-rust](https://docs.rs/crate/tree-sitter-rust/latest).
- **rust-code-analysis (RCA).** Provides cyclomatic, cognitive, Halstead, LOC, MI, NArgs, NOM metrics over tree-sitter, MPL-2.0. Last release 0.0.25, reportedly more than three years old; a hard fork `big-code-analysis` 1.1.0 exists. It bundles its own pinned grammar versions, so it would add a second tree-sitter dependency set. Sources: [docs.rs RCA 0.0.24 metrics](https://docs.rs/crate/rust-code-analysis/0.0.24/source/src/metrics/mod.rs), [paper/SoftwareX](https://github.com/ElsevierSoftwareX/SOFTX-D-20-00050), [big-code-analysis](https://docs.rs/crate/big-code-analysis/latest). Maintenance status is UNVERIFIED against crates.io.
- **ast-grep / semgrep prior art.** [ast-grep Rust catalog](https://ast-grep.github.io/catalog/rust) is example-oriented (rewrites, dup exports), not a lint set. Semgrep's Rust rules are security-focused and audit-noisy ([registry](https://registry.semgrep.dev/), [Kudelski on Rust support](https://kudelskisecurity.com/research/advancing-rust-support-in-semgrep)). Neither supplies maintainability smells; useful only as pattern inspiration.
- **Kibitzer already has the in-repo template.** `src/checkers/` holds per-language ports (`sentinel_return_{java,javascript,kotlin,python,typescript}.rs`, `java_ignored_error.rs`, `go_ignored_error.rs`, `java_error_context.rs`, `java_lost_exception_cause.rs`) plus a shared `sentinel_return.rs` (VERIFIED by `ls`). `complexity.rs` has no Rust arm, and `declarations.rs:118` documents that Rust declarations are not extracted (VERIFIED), so function-level checks need that extractor first (`symbol_extract.rs` is the named Rust-side precedent).

## Options

### A. Adopt rust-code-analysis as a library (for complexity)
- Pros: tested cyclomatic/cognitive/Halstead implementations; removes need to hand-write complexity counting.
- Cons: stale upstream (or an immature fork); a second grammar stack and MPL-2.0 license obligations; metrics are per-function but kibitzer's `file-complexity` and `complexity` checks have their own semantics and thresholds, so output would need translating anyway; binary size and compile time grow.
- Verdict: **Not recommended** as a dependency. Use its cognitive/cyclomatic node-kind lists as a reference when extending `complexity.rs` to Rust.

### B. Clippy wrapper as a plugin
- Pros: gets type-aware lints (`needless_range_loop`, `manual_*`, `large_enum_variant`) that tree-sitter cannot; maintained by the Rust project.
- Cons: needs a toolchain and a compiling workspace (violates "no toolchain needed"); whole-crate, slow per-edit latency in hooks; plugin is machine-local and opt-in, so not default-on; most targeted lints are restriction/nursery; does not cover primitive-obsession, parameter-object, hierarchy, or split-loop at all; kibitzer's own refactor tooling would not apply. Users who already run clippy in CI gain little.
- Verdict: **Viable as a documented complement** (an optional `command` check or plugin for users with a toolchain), **Not recommended** as the parity mechanism.

### C. Fork/adapt existing kibitzer per-language ports
- Pros: reuses a proven shape (check registration, diff filtering, inline-ignore, daemon cache, FP-doc and backtest harness). Precedents exist for the exact concerns: error handling (`go_ignored_error`, `java_ignored_error`, `java_error_context`) and sentinel returns. Reviewers know the code. Correctness risk is lowest because the tested scaffolding and the Go/Java semantics are inherited, and only the Rust node kinds and idioms change.
- Cons: ports of Go error idioms false-positive on Rust (the `?` operator, `Result` conventions, noted in requirements.md); some ports depend on `declarations.rs`, which has no Rust extraction yet, so that is a prerequisite; hierarchy checks have no inheritance to port.
- Verdict: **Recommended** as the default approach for every gap judged applicable, starting from the closest existing port rather than a blank file.

### D. Bespoke native checkers written fresh (LLM-authored)
- Pros: can be tuned to Rust idioms (trait/impl mapping, `Result`/`Option`, macro skipping, `#[cfg(test)]`) without inheriting Go/Java assumptions.
- Cons: highest correctness risk. An LLM writing a tree-sitter checker from scratch tends to produce plausible-looking queries with node-kind typos (silently match nothing), mishandled macros/`cfg(test)`, and thresholds that were never calibrated. A fixture-only test suite will pass anyway. Without the reused scaffolding, diff-filtering and suppression behavior can drift from sibling checks. The mitigation is the backtest rule in CLAUDE.md (transcripts plus the servo/deno/ripgrep/kubernetes corpus), which is required either way.
- Verdict: **Viable only where no port exists** (e.g. a Rust-specific trait analogue of a hierarchy check, if research finds one is sound). Every such checker should be seeded from the nearest existing port and gated by the corpus backtest and the 40% FP bar.

## Correctness-risk comparison: reused ports vs. LLM-generated bespoke

Reuse (C) transfers three things bespoke code must re-earn: a tested harness (registration, diff scoping, ignore directives, cache), calibrated thresholds with documented FP rates, and a reviewed set of node-kind assumptions. LLM-generated bespoke checkers (D) fail quietly: a wrong node-kind string yields zero findings, which looks like a clean backtest. Mitigations if D is used: (1) assert each node kind against `tree-sitter-rust`'s `node-types.json` in a test; (2) require at least one true-positive on the real-repo corpus, not just fixtures; (3) require the transcript backtest to report a nonzero fire count on known-bad edits; (4) review diffs against the sibling port for harness divergence.

## Recommendation

1. Native ports (C) for the parity set, seeded from the closest existing checker; bespoke (D) only for gaps with no analogue.
2. Treat the missing Rust declaration extraction (`declarations.rs`) as the gating prerequisite for function-level checks.
3. Document clippy as an optional complement (B) for type-aware lints, and do not depend on it. Do not adopt RCA (A); mine it for complexity node kinds.

## Open items for later phases
- Confirm via `cargo search tree-sitter-rust` whether a newer grammar than 0.24.x exists.
- Confirm whether plugin findings go through kibitzer's diff filter.
- Verify the group and behavior of `let_underscore_must_use`, `single_call_fn`, `wildcard_imports`, `needless_range_loop` in the current clippy lint list.
