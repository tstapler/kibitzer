# test-no-assertion-rust: backtest and known false positives

**Opt-in (off by default)**: enable with `kibitzer check enable test-no-assertion-rust`. It shipped default-on in
Epic 1 and was demoted on 2026-12-22 under ADR-006 (n >= 30 across >= 2 repos, Wilson 95% upper
bound <= 40%): 1 false of 24 findings; the sample is under 30.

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

Triage of all 24 final findings: 1 false positive (`test_validate_classifier`: the oracle is
`.validate().expect(..)`), 23 true positives (smoke tests: `println!`/`unwrap()` only,
`test_exit` shutdown tests, compile-time trait checks such as `is_supported::<T>()`).
**FP rate 1/24 = 4%** (bar: 20%). The v0 numbers are not a rate: 34 of ripgrep's 39 were
`glue.rs` builder tests (`.test()` asserts inside the same-file `SearcherTester`).

## Known limits

- `.expect(..)` / `.unwrap()` on a validating call is not counted as an oracle.
- Helpers defined in another file are unresolved, so a test that only calls them is flagged.
