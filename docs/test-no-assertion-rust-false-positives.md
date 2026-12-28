# test-no-assertion-rust: backtest and known false positives

**Opt-in (off by default)**: enable with `kibitzer check enable test-no-assertion-rust`. It shipped default-on in
Epic 1 and was demoted on 2026-12-22 under ADR-006. Re-measured 2026-12-25 under the owner's per-language rule
(`docs/test-no-assertion-promotion.md`): **196 of 253 findings are false positives or `needs_discussion` (77.5%, Wilson 95% upper
bound 82.2%)**, so it stays opt-in. The 24 ripgrep and servo findings below were re-labeled by an independent labeler (5 are
not true positives, not 1); deno adds 229 findings, 190 of them false positives or `needs_discussion`, mostly pty `console.expect*` matchers (100) and
embedded JS that throws on mismatch (71).

Advisory, `**/*.rs`. Reuses the `test-no-assertion` checker with the Rust `TestCodeProfile`
(`src/test_code/rust.rs`): flags a `#[test]` / `#[tokio::test]` fn whose body and same-file
helpers contain no assertion macro or call. `#[ignore]`, `#[should_panic]` and snapshot macros
(`assert_snapshot!`, `expect![`) exempt a test.

## Rust-specific tuning

| Change | Why |
|---|---|
| Helper lookup resolves by last `.`/`::` segment, depth 4 (others: 2) | `SearcherTester::new(..).test()` and `test_sniff -> _sup -> _classification -> _full -> _with_flags` chains |
| Macros named `assert*`, `debug_assert*`, `test_*` count | `synstructure::test_derive!` |
| `assert` anywhere in a macro's token tree counts | `match_domstring_ascii!(s, "abc" => assert!(true), ..)` |

## Backtest (2026-11-19, release build)

Command: `find <repo> -name '*.rs' | xargs -n1 kibitzer check native test-no-assertion-rust`.

| Repo (.rs files) | v0: profile only | + method/path resolution | + depth 4, macros |
|---|---|---|---|
| BurntSushi/ripgrep (110) | 39 | 5 | 5 |
| servo/servo (1650) | 82 | 82 | 19 |

Review follow-up: a `test_`-prefixed call counted as an oracle only when it is a macro (it had hidden a
same-file `test_*_inner` helper with no assertion), and `assert` must be an identifier token, not text
inside a string. That added 4 servo findings (`hang_monitor_tests.rs`, all true positives: the helper
only checks that nothing hangs).

Original triage of the 24 findings: 1 false positive (`test_validate_classifier`: the oracle is
`.validate().expect(..)`), 23 true positives. **Superseded**: the independent re-label found ripgrep `queries`
(a local `t!` macro expanding to `assert_eq!`), servo `c_api_tests` and `c_integration_tests` (the assertion is in `tests/capi/lib.rs`)
and `compile_test` (`compiletest::run_tests`) are false positives too, and 2 more are `needs_discussion`.
Triage files: `docs/backtest-triage/{burntsushi-ripgrep,servo-servo,denoland-deno}/test-no-assertion-rust.jsonl`. The v0 numbers are not a rate: 34 of ripgrep's 39 were
`glue.rs` builder tests (`.test()` asserts inside the same-file `SearcherTester`).

## Known limits

- `.expect(..)` / `.unwrap()` on a validating call is not counted as an oracle.
- Not recognized as oracles (the dominant deno causes): a pty `console.expect*` / `expect_*` matcher, JavaScript run through
  `execute_script` / `run_test2` that throws on mismatch, a local macro that expands to `assert_eq!`, and a helper in another crate or file that asserts.
- Helpers defined in another file are unresolved, so a test that only calls them is flagged.
