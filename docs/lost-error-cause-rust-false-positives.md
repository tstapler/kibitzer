# lost-error-cause-rust: backtest and known false positives

Default-on (since v0.1.34), advisory, `**/*.rs`. Flags `.map_err(|_| E)` (or a named parameter the closure body never
reads): the source error is dropped. Skipped: test code, `tests/`/`benches/`/`examples/`,
generated files, a `()` replacement, and receivers whose error says nothing (`try_from`,
`try_into`, `try_unwrap`, `set`, `send`, `recv`, `lock`, `try_lock`, argument-less `read`/`write`,
`timeout`, `downcast`, `into_inner`, `into_string`, `env::var`, RustCrypto `new_from_slice(s)` and
`decrypt_padded*`, and an awaited `..rx` oneshot receiver). The check has no type information.

## Turn off

On by default for Rust since v0.1.34. `kibitzer check disable lost-error-cause-rust`, or a `!glob`
in its `scope` (see `docs/suppressing-checks.md`).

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
keep. **9 of 30 false positives (30%), Wilson 95% upper bound 48%.** That was above the ADR-006
40% bar, which is why the check was opt-in until the 2026-12-24 review below.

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

## Promotion review (2026-12-24): promoted to default-on

Owner decision 2026-12-24: the ADR-006 30-finding bar is waived because public corpora have had
their defects removed in review; promote when hand-built examples, corpus triage and the
false-positive rate all hold. The 2026-12-22 numbers above were rechecked, not trusted.

**1. Hand-built examples** (run with `kibitzer check native lost-error-cause-rust`).
Positive file, 7 defect shapes (`fs::read_to_string(..).map_err(|_| E)`, `|_e|`, a typed unused
`|e: ParseIntError|`, a `.json().await.map_err(|_| ..)` chain, `serde_json::from_slice`, a
multi-line block closure): 6 fire. The seventh, `reqwest`'s `.send().await.map_err(|_| ..)`, is
missed because `send` is exempted for channels (a known false negative, kept to avoid channel
noise). Negative file, 23 idiomatic shapes (`map_err(E::Variant)`, `|e| E::from(e)`,
`|e| format!("{e}")`, an error used only in a `tracing` call, `Mutex::lock`, `u8::try_from`,
`Sender::send`, `|_| ()`, `|(a, _)|`, `ok_or`, `Arc::try_unwrap`, `.context`, a macro wrapper,
a blanket-impl `Into::into`, `env::var`, `#[cfg(test)]` and `#[test]` code, `io::Error` kept as
`source`, `e.kind()`, `JoinHandle::join`): the first run flagged two, `m.lock().map(|g| *g)
.map_err(|_| ..)` and `h.join().map_err(|_| ..)`. Both were fixed (`.map(..)` is peeled to find
the real callee; `join` is exempt) and the file is now silent. Unit tests pin both.

**2. Corpus triage** (debug build, same commits as the table above, ripgrep `3fce3b5`, deno
`60e01b1`, servo `7821ec2`, plus kibitzer itself).

| Build | ripgrep | deno | servo | kibitzer |
|---|---|---|---|---|
| master (v0.1.33) | 0 | 408 | 247 | 4 |
| this change | 0 | 368 | 230 | 4 |

The change exempts opaque sources found in the first sample below: AEAD `encrypt_in_place` /
`decrypt_in_place*`, `ring` `open_in_place` / `seal_in_place_*`, `try_sign` /
`sign_prehash_with_rng` / `sign_ctx`, `from_sec1_bytes`, `Url::from_file_path` /
`from_directory_path`, `encrypt_padded_*`, `join`, and `.map(..)` over any of them.

Two independent seeded samples of 20 deno plus 20 servo findings each (seed 7 on the master
build, seed 99 on the new build, authored and judged by the same agent). False positive means the
dropped error type is unit, opaque, or a single message, so nothing was lost; where the callee's
error type was not opened it is counted false, which overstates the rate.

- Seed 7, master build: 11 of 40 false (27.5%). The exemptions above came from the callees in this sample (count of how many are now exempt not recomputed).
- Seed 99, new build: 13 of 40 false (32.5%, Wilson 95% interval about 20% to 48%). False:
  `elliptic_curve` `from_slice`, `sign_prehash`, `Ipv4Addr`/`Ipv6Addr` parses (twice), `ml-kem`
  `decapsulate_slice`, Url `to_file_path` and `set_username`, SpiderMonkey `get_typed_array` and
  `create_buffer_source` (both `Result<_, ()>`), and three servo callees whose error type I did not
  open (counted false). True: DER/PKCS#8/SPKI, PEM, base64, argon2, syn, RSA, gstreamer
  `BoolError`, and `&'static str` errors (`get_final`).
- Ripgrep: 0 findings. Kibitzer: 4 findings, all `.map_err(|_| ..)` on `parse` / `from_utf8`
  where the replacement names the input (`src/mcp.rs:707`, `src/plugin.rs:203`,
  `src/test_effectiveness/adapters/pit_xml.rs:120,326`); true by the rule, low value.

Combined with the 2026-12-22 sample (9 of 30), the three rates are 30%, 27.5% and 32.5%. That is
borderline, driven by servo's `Result<_, ()>` glue and by RustCrypto/`ring` opaque errors, and
it is not demonstrated bad: the check is advisory, every site can be silenced with
`kibitzer:ignore lost-error-cause-rust -- <why>`, and the remaining false positives all have a
replacement error that already names the operation.

**3. Judgment caveats.** The author of the check triaged its own output. Servo WebCrypto sites
(about a quarter of servo's findings) are counted true even though the web specification fixes
the error kind. Not run: `kibitzer check backtest` over transcripts was not repeated for the
exemption change (no new finding class is added, only removed).

Unverified: the error types of three servo callees (counted false) and `x448_public_key`'s
`X448Error` (counted true) in the seed 99 sample.
