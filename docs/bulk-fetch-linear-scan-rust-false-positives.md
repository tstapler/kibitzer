# bulk-fetch-linear-scan-rust: backtest and known false positives

Opt-in, advisory, `**/*.rs`, the Rust sibling of `go-bulk-fetch-linear-scan`. Flags a
`list*`/`get_all*`/`find_all*`/`fetch_all*`/`load_all*` result searched with `.find`/`.position`,
or a `for` loop that returns or breaks, on `element.key == function_parameter`. Skipped: test
code and generated files. Name-based, so it cannot tell whether a keyed lookup exists.

## Enable

```json
{ "checks": [ { "name": "bulk-fetch-linear-scan-rust", "checker": "bulk-fetch-linear-scan-rust",
                "severity": "advisory", "scope": ["**/*.rs"] } ] }
```

## Backtest (2026-12-22, release build)

`git ls-files '*.rs'` (minus `vendor/`, `third_party/`, `target/`), each file through
`kibitzer check native bulk-fetch-linear-scan-rust`. Commits: ripgrep `3fce3b5`, deno
`60e01b1`, servo `7821ec2`.

| ripgrep | deno | servo | total |
|---|---|---|---|
| 0 | 0 | 1 | 1 |

## Judgment (by the check's author, so not an independent judgment)

The one finding is servo's `components/webdriver_server/lib.rs` `handle_switch_to_window`, which
scans `get_all_webview_ids()` for a matching handle string. Judged a false positive: the list
comes over IPC from the embedder, is small, and there is no keyed query for a handle string.
**1 of 1, Wilson 95% upper bound 100%.** One sample says almost nothing (ADR-006 needs 30), so
the check stays opt-in and its precision is unmeasured.

## Known limits

- A fetch under another name (`all()`, `users()`) is not seen.
- A scan in a different function from the fetch is not seen.

## Transcript replay (2026-12-22)

`kibitzer check backtest bulk-fetch-linear-scan-rust --only-new`: 169 reconstructed snapshots, no findings.
