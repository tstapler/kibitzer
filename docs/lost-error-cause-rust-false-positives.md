# lost-error-cause-rust: backtest and known false positives

Opt-in (off by default; this PR is an exemption pass, not a promotion, and the re-measures below leave it opt-in), advisory, `**/*.rs`. Flags `.map_err(|_| E)` (or a named parameter the closure body never
reads): the source error is dropped. The check has no type information, so every exemption below
is a judgement about the common callee with that name. Skipped: test code, `tests/`/`benches/`/`examples/`,
generated files, a `()`, `{}` or `unreachable!()` replacement, and receivers whose error cannot be
a useful `source`:

- channels, locks and cells: `try_unwrap`, `timeout`, `downcast`, `into_inner`, `into_string`, an awaited
  `..rx` oneshot receiver; argument-less `read`/`write` (with arguments they are I/O); `u8::try_from(x)` and
  `let a: u8 = x.try_into()?` into a primitive, `NonZero*` or array type, `buf[..32].try_into()` (a range
  whose length is a literal, `i..i + 4` included; `buf[a..b]` and `x.as_slice().try_into()` into an unknown
  type fire) (`TryFromIntError`/`TryFromSliceError` are unit structs), `u8::try_from` and
  `std::num::NonZeroU32::try_from` by the whole path (`mycrate::NonZeroU32::try_from` and `other::u8::try_from`
  fire), `v8::Local::<T>::try_from` and `let o: v8::Local<T> = v.try_into()` (a `DataError` that the
  replacement message usually restates; borderline, see Round 6), rustls `ServerName::try_from`, and
  `Signature`/`SigningKey`/`VerifyingKey`/`SecretKey`/`PublicKey`/`EncodedPoint::try_from` (opaque
  `signature::Error`) unless a foreign crate imports the type; `Config::try_from`, `Url::try_from`,
  `Duration::try_from` and an untyped `try_into()` fire. `try_send`, `try_lock` on a file, `try_recv`,
  `recv_timeout(d)` and `env::var` fire (their enums tell full from closed, poisoned from busy, and so on).
  `JoinHandle::join`'s `Err` is a panic payload (`Box<dyn Any + Send>`), which is not an `Error`.
- receiver- or argument-gated (the name alone is not enough; without the shape they fire). Receiver text is
  split into whole-word tokens on `_`, camelCase, acronym ends and letter/digit boundaries (`hsm_signing_key`
  is `hsm`, `signing`, `key`; `HKDF_SHA256` is `hkdf`, `sha`, `256`; `tx1` is `tx`, `1`), so a hint is a word,
  not a substring (`recv` is not `cv`, `monkey_patch` is not `key`); "last identifier" below means the nearest
  named place of the receiver, found on the syntax tree by walking back through parentheses, `*`, `&`, `?`,
  `.await`, indexing and the pass-through methods `unwrap`/`expect`/`clone`/`lock`/`borrow`/`borrow_mut`/
  `as_ref`/`as_mut`/`take`/`read`/`write`/`deref` (`self.rx.lock().await.recv()`, `self.rxs[0].recv()` and
  `self.thread.take().unwrap().join()` name `rx`, `rxs` and `thread`; `thread::spawn(f).join()` names `spawn`;
  any other call names its callee, so `private_key.expanded_key()` names `expanded_key`):
  - `send` with at most one argument on a last identifier of `tx`/`sender`/`chan`/`channel` or their plurals, unless the
    receiver names `ipc` (`req.send()`, `mailer.send(msg)`, `socket.send(buf)`, `ipc_tx.send(v)` fire); `set`
    with one argument on `once`/`cell`/`oncecell`/`oncelock` or a `SCREAMING_CASE` static; zero-argument `lock` unless the receiver names `file`/`fd`/`flock`;
  - zero-argument `join` on a last identifier naming `handle`/`thread`/`worker`/`jh`/`spawn` (`pool.join()` fires);
  - zero-argument `recv` on a last identifier naming `rx`/`receiver` (or their plurals), unless the receiver names `broadcast`/
    `bcast`/`ipc`/`zmq`/`sock`/`socket` (`ipc_rx.recv()` and `sock.recv()` fire);
  - `Condvar::wait(guard)` and `wait_timeout`/`wait_while`/`wait_timeout_while` (two or more arguments) on a
    receiver naming `cond`/`cv` (`proc.wait(flags)` and `child.wait()` fire);
  - zero-argument `take()` on a receiver naming `reflect`, zero-argument `encoded()` on `stream`/`media`;
  - `sign`, `try_sign`, `sign_randomized`, `sign_prehash(_with_rng)`, `sign_ctx` on a receiver naming
    the exact last identifier `key_pair`/`signing_key`/`private_key`/`secret_key`/`expanded_key`/`ecdsa_key`, unless it also names `rsa`/`pss`/
    `pkcs1` (`kms.sign(m)`, `signer.sign(m)`, `key.sign(a, b, c, d)`, `hsm_signing_key.sign(m)` fire);
  - `try_fill_bytes`/`fill` on the last identifier `thread_rng`/`std_rng`/`small_rng`/`chacha_rng`/`chacha20_rng`, not `osrng`/
    `getrandom` (a bare `rng` may hold an `OsRng`, so it fires; so do `getrandom::fill(..)` and `reader.fill(..)`);
  - `expand(info, okm)` with exactly two arguments on `hkdf`/`hk`/`kdf`/`prk` or as `Hkdf::expand` (HKDF
    `InvalidLength`; `tmpl.expand(a, b)` fires);
  - `to_str` on a receiver naming `header(s)`/`hdr(s)` anywhere in the chain (`parts.headers.get(K).unwrap().to_str()`, `res.headers()["x"].to_str()`; `CStr::to_str`'s `Utf8Error` has an offset, and `value.to_str()` fires);
  - `Url` setters (`set_username`/`set_password`/`set_ip_host`/`set_port`/`set_scheme`/`path_segments_mut`) on a
    receiver naming `url`; GStreamer `set_state` on `pipeline`/`element`/`playbin`/`pipe`/`bin`, and `link_many`
    as `Element::link_many`;
  - `encapsulate`/`decapsulate(_slice)` on a receiver naming `key`, or `ek`/`dk`;
  - Servo canvas `arc`/`arc_to`/`ellipse` on `path`/`canvas`/`ctx`/`context`; SpiderMonkey
    `has_own_property(cx, obj, name)` with three arguments.
- opaque crypto errors: RustCrypto `new_from_slice(s)`, `*_padded_*`, `*_in_place*`, `try_apply_keystream`;
  `ring`/`aws-lc` `open_in_place`, `seal_in_place_*`, `try_assume_unique_for_key`;
  every non-`*_der`/`*_pem` method on `UnboundKey`, `EncapsulationKey`, `DecapsulationKey`, `Ed25519KeyPair`,
  `EcdsaKeyPair`, `RsaKeyPair` (`Unspecified`/`KeyRejected`); `from_components` on `dsa`'s `Components`/
  `VerifyingKey`/`SigningKey` (not `RsaPrivateKey::from_components`, whose `rsa::Error` is real);
  `to_sec1_der`; `Signature::from_der` (`signature::Error`);
  `validate_public_key`, `from_sec1_bytes`, and `from_bytes`/`from_slice` only on an
  `EncodedPoint`/`SecretKey`/`PublicKey`/`SigningKey`/`VerifyingKey`/`Signature` path that does not go through
  `secp256k1`/`openssl`/`bitcoin`/`libp2p`/`ssh_key`/`pgp`/`iroh`/`iroh_base`, either in the call path or in a
  real `use` item that imports the type (`use secp256k1::PublicKey; PublicKey::from_slice(b)` fires; a
  commented-out `use` does not count) (`secp256k1::PublicKey::from_slice` returns a distinguishing enum; `postcard::from_bytes`, `serde_json::from_slice` and `BitString::from_bytes` also fire).
- unit or message-only errors: `Url::from_file_path`/`from_directory_path`/`to_file_path`;
  GStreamer `pull_sample`/`pull_preroll`/`sync_state_with_parent`/`into_mapped_buffer_readable` (`BoolError`,
  `StateChangeError`); SpiderMonkey `get_typed_array`/`create_buffer_source`/`define_dictionary_property`/
  `from_jsval` (`Result<_, ()>`); `or_cancel` (unit `Canceled`); `ResourceTable` `get`/`take`/`take_any`/`close`
  when the receiver text contains `resource_table` (variant-only `ResourceError`); `.parse::<Schedule>()` and
  `Schedule::from_str` only in a file with a real `use crate::cron::Schedule;` or `use crate::cron::{Schedule, ..};`
  item (comments stripped; deno's unit-struct error; the `cron` crate's is richer).
- surfaced errors: `.map_err(|_| err)` where the body is exactly `e`, `err`, `error`, `cause`, `source`,
  `original`, `first_err` or `first_error` (an earlier error already in hand replaces a fallback's; `msg`,
  `message` and `default_err` fire); a `()`, `{}`, comment-only or `unreachable!()` body in any of its forms
  (bare, braced, path-qualified).
- `.parse::<Ipv4Addr|Ipv6Addr|IpAddr|SocketAddr|SocketAddrV4|SocketAddrV6>()`, `IpAddr::from_str(s)`,
  or `let x: IpAddr = s.parse()?` where the annotation's top-level type is the address and this
  `parse` is what the `let` initializes (through `?`/`.await` only). A nested argument
  (`make(s.parse::<u16>()?)`), a `.into()` chain and `Config<IpAddr>` fire. `AddrParseError` is
  message-only.
- zero-argument `str::parse` into a primitive (`u16`, `f64`, `bool`, ..; or no turbofish and no
  non-primitive `let` annotation) and `str::from_utf8`/`String::from_utf8`, when the replacement
  value (the closure's tail expression, not an earlier statement) names the input variable
  (`.map_err(|_| E::Port(s.to_string()))`, `"{s}"` in a format string). `.len()`, string-literal text,
  slice bounds (`buf[..n]`) and unrelated variables do not count; `parser.parse(input)`,
  `DateTime::parse(s)`, `parse::<Uuid>()` and `parse::<UserType>()` fire. `NonZero*` counts only bare or
  under `std::num`/`core::num` (`other::NonZeroU32` fires). Judgment call: `ParseIntError` has an
  `IntErrorKind` (empty, invalid digit, overflow), so under the fieldless-enum ruling these echo
  exemptions also hide a real cause; they stay because the replacement names the input and the kind is
  rarely what a reader needs.
- surfaced errors: `.map_err(|_| err)` where the body is exactly one of the eight names `e`, `err`, `error`,
  `cause`, `source`, `original`, `first_err`, `first_error` (an earlier error already in hand replaces a
  fallback's; `msg`, `message`, `error_msg` and `default_err` fire); a `()`, `{}`, comment-only or
  `unreachable!()` body in any form (bare, braced, path-qualified). There is no key-lookup exemption
  (`get_entity`, `get_by_id` and the like fire).
- a trailing comment after the closure's tail value no longer defeats the input-echo exemption, `self.field`
  inputs match `self.field` in the replacement, and path-qualified `NonZero*` turbofish targets
  (`std::num::NonZeroU32`) keep the echo exemption.
- `.map(..)` chains are peeled to the real callee.

## Turn on

Off by default. Enable it as described under [opt-in](rust-parity.md#opt-in-checks-and-how-to-enable-them) in `docs/rust-parity.md`.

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
40% bar, which is why the check is opt-in.

- False (9): `p384` `Signature::from_der` and `ed25519` `from_bytes` (opaque `signature::Error`),
  an `Ipv4Addr` parse, an AEAD `decrypt_in_place_detached`, `Url::set_username` (`()`),
  `elliptic_curve` `validate_public_key` (opaque), a generated `FromStr` (`Err = ()`), canvas
  `arc` (unit `IndexSizeError`), and deno's single-cause `slhdsa::public_from_private`.
- True (21): base64, DER/PKCS#8/SPKI, `syn`, integer and cron parse errors; `io::Error`;
  RSA and random-generator failures replaced by a bare variant. This list originally also counted
  GStreamer `BoolError` sites (about 6) as true; that was wrong, a `BoolError` carries only a message,
  and the 2026-12-24 rework below treats it as false and exempts the common GStreamer calls.

Seven of the true ones are servo WebCrypto or media code where the web specification fixes the
error kind. The cause could still go into the message, but a reader who counts "spec fixes the
error" as intentional should treat those as false too: 16 of 30.

## Known limits

- Opaque error types outside the list above are still flagged (the main false-positive class).
  Measured leftovers: `try_generate` (opaque RNG error), a `match`/block receiver such as
  `match k { .. => c.decrypt_padded_vec(..) }.map_err(|_| ..)` (the callee is not visible), and
  GStreamer calls with generic names (`add`, `build`, `set_audio_track`).
- `BufWriter::into_inner` is exempt with `Mutex::into_inner`, but its `IntoInnerError` carries an
  `io::Error`: a known false negative.
- `reqwest`'s `.send().await.map_err(|_| ..)` is missed because `send` is exempt for channels.
- A closure that uses the error only inside a `tracing` call counts as keeping it.
- Literals and `use` items are scanned by a small tokenizer, not the parser: char literals (`'"'`), lifetimes,
  raw strings (`r#".."#`) and nested block comments are handled, but a macro that builds a `use` or a string
  from tokens is not seen. A `use` glob from a foreign key crate (`use secp256k1::*;`) marks every key type in
  the file as foreign, and a glob from `crate::cron` counts as importing `Schedule`.
- `Cow::Borrowed(..)`/`Cow::Owned(..)` replacements are exempt (the rejected input becomes the error); a
  real cause can hide there, which is the same borderline class as `v8::Local` below.
- Exemptions match the callee by name only, so a user type whose method collides (a custom
  `set`, `send`, `get`/`take` on a `resource_table`-named field, `expand`, `lock`) is silenced even
  when its error carries a cause; not fixed.
- ripgrep produced no findings, so the pooled sample covers two repos.

## Transcript replay

2026-12-22: `kibitzer check backtest lost-error-cause-rust --only-new`: 169 reconstructed snapshots, no
findings. Repeated 2026-12-24 for the exemption rework, base build and new build: 1892 transcripts,
174 snapshots, 430 edits unreconstructable, 0 findings with and without `--only-new`. No Rust
`.map_err(|_| ..)` edits occur in the replayable transcripts, so this checks only that nothing
crashes or fires spuriously; it says nothing about recall.

## Promotion review (2026-12-24): promotion proposed, reworked after review, not promoted

Owner decision 2026-12-24: the ADR-006 30-finding bar is waived because public corpora have had
their defects removed in review; promote only if the false-positive rate is not demonstrated bad.
(The check stayed opt-in; see Round 3 at the end.)

**1. Hand-built examples** (`kibitzer check native lost-error-cause-rust`). Positive file, 7 defect
shapes: 6 fire; `reqwest`'s `.send().await.map_err(|_| ..)` is missed because `send` is exempt for
channels. Negative file, 23 idiomatic shapes: the first run flagged `m.lock().map(|g| *g)
.map_err(..)` and `h.join().map_err(..)`; both were fixed (`.map(..)` is peeled; `join` is exempt).
The first `join` exemption matched by name only and silenced `Url::join`, which has a real
`ParseError`; it is now zero-argument only, and a unit test pins both sides.

**2. Corpus counts** (release build, `git ls-files '*.rs'` minus `vendor/`, `third_party/`, `target/`,
each file through `kibitzer check native lost-error-cause-rust`; ripgrep `3fce3b5`, deno `60e01b1`,
servo `7821ec2`, plus kibitzer itself).

| Build | ripgrep | deno | servo | kibitzer |
|---|---|---|---|---|
| master (before this PR) | 0 | 408 | 247 | 4 |
| first promotion cut (PR head) | 0 | 368 | 230 | 4 |
| after review rework | 0 | 283 | 171 | 2 |

The rework removed 85 deno and 59 servo findings relative to the first cut (by callee name: `get`
18, `parse` 16, `from_bytes` 14, `create_buffer_source` 10, `from_slice` 13 and the opaque/unit classes
above). Nothing it removed is a
`from_der`/`from_pkcs8_der`/`to_der`/`to_pkcs8_der`/`from_pkcs1_der`, `serde_json`, `syn`,
`io::Error`, `rsa`, `argon2` or `h2` site: those are all still flagged. The two kibitzer findings
removed (`src/mcp.rs:707`, `pit_xml.rs:326`) are `.parse()`/`from_utf8` sites whose replacement
interpolates the input; the remaining two (`src/plugin.rs:203`, `pit_xml.rs:120`) stay because the
replacement does not name the input.

**3. False-positive rate of the reworked build.** Two earlier measurements bracket the problem: the
author's seeded samples gave 27.5% to 32.5%, and an independent labeler (100 findings, opened call
sites and callee error types) gave 43% (95% interval 34% to 53%) on the first cut. The rework
exempts the callee classes that labeler and a second reviewer found false, then was re-measured
with two seeded samples:

- Tuning sample: seed 1, 30 findings each from deno and servo. Used only to find the remaining
  classes (canvas `arc*`, SpiderMonkey `Result<_, ()>`); its rate is not reported.
- Final sample: seed 20261224, 50 findings each from deno and servo, drawn from the final build's output
  with the tuning sample excluded. Each site was opened. A site is false when the callee's error is
  unit, opaque, message-only or `Infallible`; true when it carries structured detail (a position, a
  nested source, or variants that distinguish reasons).

| Reading | deno | servo | pooled (n=100) | Wilson 95% interval |
|---|---|---|---|---|
| Literal (variant-only enums count as true) | 4 of 50 | 8 of 50 | 12% | 7.0% to 19.8% |
| Strict (fieldless-variant enums count as false) | 15 of 50 | 22 of 50 | 37% | 28.2% to 46.8% |

False under both readings: `aws-lc` `generate_pkcs8` and `to_pkcs8` (`Unspecified`), `KeyRejected`,
`dsa` `from_components`, `find_child` (its `Err` is a node list), `Blob::get_bytes` (`()`),
`encoded()` (`BoolError`), four `try_generate` calls (opaque RNG error), and an AES-CBC
`decrypt_padded_vec` behind a `match` (`UnpadError`). Added by the strict reading: `url::ParseError`,
`faster_hex`, `aes_kw`, `base64ct`, `postcard`, `mime`, `argon2`, deno's own `MlKemError`/`MlDsaError`/
`SlhDsaError`, GStreamer `FlowError`, `time` and the like.

**Verdict.** Under the literal reading the upper bound (19.8%) is below the old 40% bar. Under the
strict reading it is 46.8%, above the bar, so "the rate is not demonstrated bad" holds only on the
literal reading. Caveats that push the other way: the author of the checker labeled its own output;
the exemption list was informed by callee inventories of the same two repos (not by the final
sample's labels); 67 of the 100 sites are crypto code and 21 of the 50 servo sites are WebCrypto,
where the web specification fixes the error kind, so a reviewer who counts "spec fixes the error" as
intentional would label many true sites false. A second independent labeling of the final sample
(`/tmp` working files are not kept) was not done. Callee error types opened in the sources: Servo
`IndexSizeError`, `TimeRangesError`, `AudioSinkError`/`PlayerError`, `Blob::get_bytes`, `find_child`,
`MediaStream::encoded`, `create_buffer_source`, `has_own_property`, `define_dictionary_property`,
`get_typed_array`, the compression `io::Error`s; deno's `MlKemError`, `MlDsaError`, `SlhDsaError`,
`parse_jsr_dep_value`. Inferred from the crates' public API without opening them: `der`, `pkcs8`,
`spki`, `pkcs1`, `rsa`, `sec1`, `x509_parser`, `base64`, `base64ct`, `aes_kw`, `dsa`, `aws-lc-rs`,
`gstreamer`, `mime`, `postcard`, `argon2`, `time`, `h2`, `faster_hex`.

**4. Round-2 fixes (exemption precision).** The echo, address, `recv`/`fill` and RNG exemptions were
narrowed (see the exemption list above; each leak has a unit test). Same corpus commits, release
builds of the PR head before the fixes and after, union of two runs per build (a single run drops 0-2
findings under machine load); nushell and bevy are new rows.

| Build | deno | servo | nushell | bevy | kibitzer |
|---|---|---|---|---|---|
| PR head (before round 2) | 283 | 171 | 97 | 51 | 2 |
| round 2 | 288 | 171 | 103 | 51 | 2 |

11 findings newly appear (deno 5, nushell 6) and none disappear: the echo exemption no longer
fires on a string literal that merely contains the variable's name, on `.len()`, on a slice bound,
on non-primitive targets (`HeaderValue`, `Uri`, `Url`, winnow's `.parse(s)`) or on a log statement
inside the closure. Under the owner ruling that a fieldless enum that distinguishes the failure
(`url::ParseError`, `ParseIntError`, `argon2::Error`, `getrandom::Error`) is a real cause, 8 of the 11
are true (2 `ParseIntError`, `url::ParseError` x2, `Utf8Error`, 3 winnow `ParseError`s) and 3 false
(`InvalidHeaderValue`, `InvalidUri`, `chrono_tz` parse with the input already in the message).

Fresh sample, seed 20261225, 40 findings from the round-2 output pooled over deno, servo, nushell,
bevy, each site opened (callee error types mostly inferred from the crates' public API, not opened):
**11 of 40 false (27.5%, Wilson 95% interval 16.1% to 42.8%)** under that ruling. False: GStreamer
`BoolError`, `Err(Box<dyn Reflect>)` rejected values (not an `Error`), `signature::Error`
(`p384` `from_der`), `StripPrefixError`, cases where the replacement already carries
the same detail (`ShellError` to `ShellError`), `fmt::Error` as the replacement (no room for a
source), and one unverified `Result<(), ()>` guess. The independent reviewer's equivalent was 23%
(15.8% to 32.2%).

## Round 3 (2026-12-24): one more exemption pass, re-measured; stays opt-in

Owner ruling for this round: a fieldless enum that distinguishes the failure counts as a real cause
(`url::ParseError`, `mime::ParseError`, `argon2::Error`, base64 `DecodeError`, `getrandom::Error`).
Owner rule: promote default-on only if the Wilson 95% upper bound of the false-positive rate is at most
40%. The independent round-3 labeler found 49 of 102 false (48.0%, 38.6% to 57.6%) at PR head `804ac27`.
That labeler's per-site labels were not kept, so every number below that relabels those 102 sites is the
check's author's, not independent. It also labels more leniently than the independent reviewer did (41
false of 102 by my labels, against their 49), so the "after" rate is probably understated.

**Changes.** Exemptions added for the false classes the reviewer named (opaque `signature::Error`,
`Unspecified`, `KeyRejected`; unit-struct errors; rejected values; same-info replacements for key lookups;
`Condvar::wait` poison), plus a `.map_err(|_| err)` rule. Exemptions removed because they hid real causes, relative to PR head `804ac27`:
`try_recv()`, `recv_timeout(d)`, `env::var`. On master `try_recv` and `recv_timeout` already fired; only
`env::var` changed against master. Nits fixed: trailing comment after the closure tail, comment-only
block, `self.field` input, path-qualified `NonZero*`. One kibitzer self-hit (`src/plugin.rs:203`) was fixed
in the source (the error is now interpolated) instead of exempted. A first cut of two exemptions was too wide and
was caught by the corpus diff: an any-method rule on `EncapsulationKey`/`DecapsulationKey` hid 6 servo
`from_public_key_der`/`from_pkcs8_der` sites (real `spki`/`pkcs8` errors) and `from_components` by name hid
`RsaPrivateKey::from_components` (real `rsa::Error`). Both are narrowed and pinned by unit tests.

**Corpus counts** (release builds, `find <repo> -name '*.rs'` minus `target/`, each file through
`kibitzer check native lost-error-cause-rust`; same checkouts as the labeled sample; kibitzer is `src`,
`crates`, `tests`):

| Build | deno | servo | nushell | bevy | kibitzer | total |
|---|---|---|---|---|---|---|
| PR head `804ac27` | 288 | 171 | 103 | 51 | 2 | 615 |
| round 3 | 273 | 165 | 101 | 36 | 1 | 576 |

Keyed by `file:line`: 46 findings disappear and 7 appear. All 7 new ones are `env::var(..).map_err(|_| ..)`
sites in deno `provenance.rs`; the replacement says the variable is not set, which is what `VarError::NotPresent`
says, so they are true under the ruling but low value.

**Same 102 sites, relabeled by the author.** 22 of the 102 go silent; all 22 were labeled false, so no
labeled-true site is lost (recall loss on the sample: 0 of 61 true). 80 still fire. Of those, 19 are false:
`to_sec1_der` through a variable (#22), `find_child`, an ohos `play()` that maps one `MediaInstanceError` to
another, RSA `sign` behind a `match` (2), four `ShellError` to `ShellError` replacements, `TryReserveError`
mapped to `OutOfMemory`, a generic `V::Error` replaced by a better message, bevy `spawn_empty_at` (2), `wrap`/`wrap_into`/`push`
(3), basis `prepare_transcoding` (unverified), a replaced `AssetLoadError`, and `Interval::new`.

| Sample | False | n | Rate | Wilson 95% |
|---|---|---|---|---|
| 102 sites before, independent labeler | 49 | 102 | 48.0% | 38.6% to 57.6% |
| 102 sites before, author's relabel | 41 | 102 | 40.2% | 31.2% to 49.9% |
| same sites that still fire, author's relabel | 19 | 80 | 23.8% | 15.8% to 34.1% |

That last row is in-sample: the exemptions were written from those labels, so it overstates the gain.

**Fresh sample (author-labeled, not independent).** 45 findings drawn at random (seed 20261226) from the round-3
output of deno, servo, nushell and bevy, restricted to files that contain none of the 102 sites (pool of 250).
Each site was opened with its surrounding lines, and callee error types were mostly inferred from the crates'
public API, not opened. A site is false when the error is unit, opaque, message-only, a rejected value, or the
replacement carries the same information; uncertain sites were labeled false.

**16 of 45 false: 35.6%, Wilson 95% interval 23.2% to 50.2%.** The three `env::var` sites count as true.
False: seven `ShellError` to `ShellError` replacements in nushell (`into_list`, `value_to_f64`, `as_int`,
`coerce_str`, `call.req`, `build_value`, polars `column`), bevy `systems_with_access`/`get_param`, `try_update`
(rejected value), jiff `Offset::from_seconds` to the same out-of-range error, servo `TimeRangesError`, and
four unverified unit-error guesses (`url_from_file_path`, `copy_data_from`, `create_audio_context`,
`consume_ncname`).

Pooling the 80 still-firing relabeled sites with the 45 fresh ones gives 35 of 125 (28.0%, 20.9% to 36.4%),
under the bar, but the 80 are in-sample and the fresh sample alone is not.

**Decision: stays opt-in.** The out-of-sample estimate has an upper bound of 50.2%, above 40%, and the
author's labels are more lenient than the independent reviewer's. The dominant remaining class is a
`ShellError` or same-domain error replaced by an equally informative one, which the check cannot see without
types. A zero-argument `as_*`/`coerce_*` accessor rule would remove several of those, but it was not added,
because tuning on the fresh sample would make it no longer fresh; it needs its own fresh sample.

**Hand-built fixtures** (38 files; should-fire `F*`, should-be-silent `S*`, ambiguous `X*`). Fires: 16 of 20
`F` files (silent by design: `.ok()`, `unwrap_or_default`, `unwrap_or_else`, tokio `timeout`). `F07`
(`try_recv()` with a replacement error) now fires. Silent: 8 of 10 `S` files; `S02` (a local unit struct)
and `S09` (`String::from_str`, `Infallible`) still fire. `X`: silent for `send` (rejected value), `try_from`,
`Ipv4Addr` via a `parse`, and a ring signing call; fires for `recv_timeout`, `from_str_radix`, `Regex::new`
and `mime`, all of which are true under the ruling.

**Known gaps.** `to_sec1_der` and other calls through a `let` variable are invisible. `.ok()`,
`.unwrap_or*` and `?`-less forms are not handled (the check covers `map_err` only). `try_send`, `try_lock`
and `recv()` were left exempt although `TrySendError`/`TryLockError` also distinguish variants; the
reviewer did not name them. Replayed transcripts were not re-run for this round.

## Round 4 (2026-12-24): reviewer defects fixed; stays opt-in

An independent reviewer found round-3 exemptions that hid real causes under the fieldless-enum ruling.
Fixed, each with a unit test and a neighbour that stays flagged:

- The key-lookup exemption (`get_entity`, `get_entity_mut`, `get_by_id`, `get_mut_by_id`,
  `get_mut_assume_mutable_by_id` plus an echoed key) is removed. In bevy these return `EntityNotSpawnedError`,
  `EntityMutableFetchError` and `GetEntityMutByIdError`, fieldless enums that distinguish failures the
  replacement collapses, and the rule also silenced `repo.get_by_id(id)` on any type. The round-3 text calling
  these "same-info replacements" was wrong for them. 14 bevy findings return.
- The `sign` family and `fill`/`try_fill_bytes` were exempt on any receiver without an RSA or OS-RNG hint
  (`kms.sign(m)`, `signer.sign(m)`, `let rng = OsRng; rng.fill(..)`). They now need a key-like or
  thread/std/small/ChaCha-RNG receiver.
- Name-only exemptions now need a receiver or argument shape (listed above): `expand`, `to_str`, the `Url`
  setters, `set_state`, `encapsulate`/`decapsulate`, `link_many`, `arc*`/`ellipse`, `has_own_property`,
  `take`, `encoded`, `wait*`, `join`, `recv`. `Schedule` needs deno's import. Foreign key crates are excluded
  from the `from_bytes`/`from_slice` exemption. `try_send` and `try_lock` fire. The surfaced-error rule takes
  only error-like names. `unreachable!()` is handled the same bare, braced and path-qualified, and a
  `NonZero*` target needs a `std::num`/`core::num` path.

**Corpus counts** (release builds, same checkouts and method as round 3, before = PR head `31c8c39`):

| Build | deno | servo | nushell | bevy | kibitzer | total |
|---|---|---|---|---|---|---|
| round 3 (`31c8c39`) | 273 | 165 | 101 | 36 | 1 | 576 |
| round 4 | 281 | 167 | 101 | 50 | 1 | 600 |

By `file:line`, 0 findings disappear and 24 appear. I opened and labeled all 24 (author's labels, not
independent): 16 true, 8 false.

- True under the ruling (16): the 14 bevy lookups above, a tokio `try_send` whose closure inspects the exit
  error (`cron/socket.rs:506`), and `CStr::to_str` (`zlib/mod.rs:572`).
- False (8): two `aws_lc_rs::rand::SystemRandom::fill` (`Unspecified`, the receiver is `rng`), two
  `HeaderValue::to_str` through a receiver named `hval`, `rand::rng().try_fill_bytes` (`Infallible`), a std
  `recv.recv()` whose receiver is named `recv`, and two `try_lock` calls (`std_fs.rs:1178`,
  `file_system.rs:613`; probably tokio's unit `TryLockError`, not opened). These are the cost of requiring a
  shape; I did not add `hval`/`recv` hints so as not to tune on what I just measured.

**Earlier fresh sample.** The 16 of 45 (35.6%, 23.2% to 50.2%) from round 3 was drawn from the `31c8c39`
output. Round 4 removes no finding, so those 45 are still a valid sample of those 576 findings, but the
population is now 600. Treating the 24 new findings as a fully labeled stratum, the pooled estimate is about
(0.356 x 576 + 8) / 600 = 35.5%, with an approximate normal interval from the 45-site sample of 22% to 49%
(a hand calculation, not a Wilson interval). It stays above 40% at the upper end, so the check stays
opt-in. The 102-site figures above predate round 4 and are stale for the same reason. No new independent
sample was drawn.

## Round 5 (2026-12-24): second independent review; stays opt-in

Fixed after the second review: `send`, `set`, `try_from`, `try_into` and `lock` were name-only and hid
reqwest/UDP/lettre `send` errors, any `set`, and `Config`/`Url`/`Duration::try_from`; they are now gated as
listed above. Receiver hints match whole words, not substrings. The `Schedule` and foreign-key-crate checks
read real `use` items. A string literal that merely contains the parameter's name is no longer a use of it
(`|error| E::Msg("error parsing config")` fires). The stale key-lookup bullet is removed. Each has a unit
test and a neighbour that stays flagged. See the corpus diff against `132a49a` in the PR description.

An independent reviewer's fresh sample of 40 sites from the round-4 output (reported by the coordinator; I
did not label it): 15 of 40 false, 37.5%, Wilson 95% interval 24.2% to 53.0%. The author's 16 of 45 was
35.6% (23.2% to 50.2%). Both upper bounds are above 40%, so the check stays opt-in.

**Round 5 corpus diff** (release builds, same checkouts and method; before = `132a49a`, keyed by `file:line`):

| Build | deno | servo | nushell | bevy | kibitzer | total |
|---|---|---|---|---|---|---|
| round 4 (`132a49a`) | 281 | 167 | 101 | 50 | 1 | 600 |
| round 5 | 371 | 189 | 112 | 50 | 1 | 723 |

0 findings disappear and 123 appear. By nearby callee text (a grep, so approximate): `try_from` 90 (mostly
`v8::Local::<T>::try_from`, `der`/`spki` decoders), `try_into` 15, `send` 5, `set` 3, `to_str` 2, other 8.
The gating trades recall for precision in the other direction: `try_from`, `try_into`, `send`, `set` and
`lock` were exempt by name and now fire unless the shape shows a unit/opaque error.

Author labels (not independent) on a random 40 of the first 144 new findings (seed 20261227; the count
fell from 144 to 123 after the two tweaks below): **15 of 40 false, 37.5%, Wilson 95% interval 24.2% to
53.0%** (true: `v8::Local::try_from` `DataError`s and `der`/`spki` decoders; false: `rsa` `Signature::try_from`
(3), unannotated slice-to-array `try_into` (2), `Box::try_from(path)` with the rejected path as the new
error (3), `TokioSender::send`/`self.0.send` rejected values (3), `HeaderValue::to_str` through a receiver named
`value`, canvas `arc`, `V8Arg::try_from`, `AbsolutePathBuf::try_from`). Two tweaks were then made from
that sample, so it is no longer out-of-sample for them: `rsa` is no longer a foreign-key crate (its
`Signature::try_from` is the opaque `signature::Error`), and `.as_slice()`/`.as_bytes()`/`.as_ref()`
receivers count as slices for `try_into`. After them 35 of the 40 still fire, and the 5 that went silent were
all labeled false, leaving 10 of 35 false (28.6%, in-sample). The 123 are not otherwise labeled.

## Round 6 (2026-12-24): third independent review; stays opt-in

Fixed after the third review (each has a unit test and a neighbour that stays flagged):

- Receiver hints are read from the syntax tree through pass-through adapters, so the 13 chain shapes the
  review listed (`self.thread.take().unwrap().join()`, `rx.lock().unwrap().recv()`, `self.rxs[0].recv()`,
  `self.tx.clone().send(v)`, `self.pipeline.lock().unwrap().set_state(s)`, `thread::spawn(f).join()`, ...) are
  exempt again; the same walk recovers the `path`/`canvas` hint for `arc`/`ellipse`.
- `to_str` accepts `headers`/`hdrs` and a `.headers()` ancestor anywhere in the chain.
- Tokens: all-caps names no longer split letter by letter (`TX`, `CHANNEL`, `HKDF_SHA256`), and digits are
  boundaries (`tx1`, `rx2`, `cv1`, `pipeline1`, `handle1`).
- `mentions`/`variables` share one scanner that handles `'"'`, lifetimes and raw strings with backslashes
  (`r"C:\"`) or hashes. The `use` scanner blanks comments and strings first (so `"**/*.rs"` no longer opens a
  block comment and a raw string holding `use ..;` does not count), matches `use` as a whole word at the start
  of an item (`let in_use = 1; use ..;` works), and requires the exact path: `crate::cron::other::Schedule`
  and `{X, other::Schedule}` no longer count as `crate::cron::Schedule`.
- Recall: `ipc` receivers keep `send` findings; `try_into` is exempt only for a primitive/`NonZero`/array/
  `v8::Local` target or a literal-length range (an `.as_slice()`/`.as_bytes()`/`.as_ref()` source into an unknown
  type fires again); `try_from` checks the full type path; a `use secp256k1::*;` glob counts as foreign.
- Exempt, and borderline (the replacement already restates the cause or the rejected input becomes the error):
  `v8::Local<T>` `try_from`/`try_into`, `Cow::Borrowed`/`Cow::Owned` replacements. Also exempt: `SCREAMING_CASE`
  `.set(v)` (a `OnceLock` static) and rustls `ServerName::try_from` (unit `InvalidDnsNameError`).

**Round 6 corpus recount** (release builds, same checkouts and method, keyed by `file:line`):

| Build | deno | servo | nushell | bevy | kibitzer | total |
|---|---|---|---|---|---|---|
| round 4 (`132a49a`) | 281 | 167 | 101 | 50 | 1 | 600 |
| round 5 (`2d625b6`) | 371 | 189 | 112 | 50 | 1 | 723 |
| round 6 | 297 | 190 | 104 | 50 | 1 | 642 |

Against `132a49a`: 0 disappear and 42 appear (servo 23, deno 16, nushell 3). Against `2d625b6`: 91 disappear
(deno 74, servo 9, nushell 8: the `v8::Local` shapes, `Cow` echoes, chain-hinted receivers) and 10 appear (servo
`.as_slice().try_into()` into an inferred type, which the review asked to flag again).

**Labels** (author, not independent; borderline and uncertain counted as false). A seeded random 40 (seed
20261228) of the 48 findings new since `132a49a` in the first round-6 build: **32 of 40 false, 80.0%, Wilson 95%
interval 65.2% to 89.5%**. False: slice-to-array `try_into`/`Key::try_from(slice)` (the unit `TryFromSliceError`,
16), `Sender::send`/`OnceLock::set` rejected values (7), rustls `ServerName::try_from` (2), `HeaderValue::
to_str` through a receiver named `value` (2), `Duration` into a `quinn` timeout, `V8Arg::try_from` (a `strum` unit
error), `AbsolutePathBuf::try_from(pwd)` with `pwd` echoed, `v8` key conversion, `GenericSender::send` (uncertain).
True (8): `der`/`spki`/`pkcs8` decoders (`SubjectPublicKeyInfoRef::try_from`, `PrivateKeyInfo::try_from`,
`SecretDocument` encoding, a `BitStringRef` conversion). After the `SCREAMING_CASE` `set` and `ServerName` tweaks
(made after labeling, so no longer out of sample) 6 of the 48 went silent, all labeled false, leaving 42. I labeled
the 8 unsampled findings too, so the final 42 are a census: **31 of 42 false, 73.8%, Wilson 95% interval 58.9% to
84.7%** (11 true: 8 above plus 3 `der` decoders). This is the `try_from`/`try_into` gating's fire class, not the
whole check: round-5 samples of the rest were 35% to 38% false, and a count-weighted point estimate over all 642
is about 38%, which is an estimate and not an interval. The upper bounds stay above 40%, so the check stays opt-in.
