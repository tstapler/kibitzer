# lost-error-cause-rust: backtest and known false positives

Opt-in, advisory, `**/*.rs`. Flags `.map_err(|_| E)` (or a named parameter the closure body never
reads): the source error is dropped. Skipped: test code, `tests/`/`benches/`/`examples/`,
generated files, a `()` replacement, and receivers whose error says nothing (`try_from`,
`try_into`, `try_unwrap`, `set`, `send`, `recv`, `lock`, `try_lock`, argument-less `read`/`write`,
`timeout`, `downcast`, `into_inner`, `into_string`, `env::var`, RustCrypto `new_from_slice(s)` and
`decrypt_padded*`, and an awaited `..rx` oneshot receiver). The check has no type information.

## Enable

```json
{ "checks": [ { "name": "lost-error-cause-rust", "checker": "lost-error-cause-rust",
                "severity": "advisory", "scope": ["**/*.rs"] } ] }
```

## Backtest (2026-12-22, release build)

`git ls-files '*.rs'` (minus `vendor/`, `third_party/`, `target/`), each file through
`kibitzer check native lost-error-cause-rust`. Commits: ripgrep `3fce3b5`, deno `60e01b1`,
servo `7821ec2`.

| Build | ripgrep | deno | servo | total |
|---|---|---|---|---|
| first cut | 0 | 478 | 322 | 800 |
| shipped | 0 | 418 | 248 | 666 |

The exclusions came from a seeded sample (seed 1) of the first cut: `map_err(|_| ())`,
`Rc::try_unwrap`, `env::var`, `new_from_slices` and a oneshot receiver.

## Judgment (by the check's author, so not an independent judgment)

30 shipped findings, seed 2, pooled over deno and servo. False positive: the dropped error type
carries nothing beyond "it failed" (unit, opaque, or a single variant), so there was no cause to
keep. **9 of 30 false positives (30%), Wilson 95% upper bound 48%.** That is above the ADR-006
40% bar, so the check stays opt-in.

- False (9): `p384` `Signature::from_der` and `ed25519` `from_bytes` (opaque `signature::Error`),
  an `Ipv4Addr` parse, an AEAD `decrypt_in_place_detached`, `Url::set_username` (`()`),
  `elliptic_curve` `validate_public_key` (opaque), a generated `FromStr` (`Err = ()`), canvas
  `arc` (unit `IndexSizeError`), and deno's single-cause `slhdsa::public_from_private`.
- True (21): base64, DER/PKCS#8/SPKI, `syn`, integer and cron parse errors; `io::Error`;
  GStreamer `BoolError`; RSA and random-generator failures replaced by a bare variant.

Seven of the true ones are servo WebCrypto or media code where the web specification fixes the
error kind. The cause could still go into the message, but a reader who counts "spec fixes the
error" as intentional should treat those as false too: 16 of 30.

## Known limits

- Opaque error types outside the list above are still flagged (the main false-positive class).
- A closure that uses the error only inside a `tracing` call counts as keeping it.
- ripgrep produced no findings, so the pooled sample covers two repos.

## Transcript replay (2026-12-22)

`kibitzer check backtest lost-error-cause-rust --only-new`: 169 reconstructed snapshots, no findings.
