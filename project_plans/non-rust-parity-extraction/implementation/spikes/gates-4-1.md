# Evidence gates T4.1a, c, d, e, f

Report only; no checker code changes. Gate bar: `docs/check-ideas.md` (lines 98 and 154): 2+ independent occurrences of the same recurring agent mistake, backed by a confirmed transcript occurrence. Corpus hits are not transcript occurrences, and the same doc (line 132) records `duplicate-code` being built ahead of one after a corpus backtest. So a corpus-driven BUILD below is an exception to the written bar, and each such verdict says so. Each gate ends with BUILD, N with counts, or an owner question; no gate here is an unconditional BUILD.

## Verdicts

| Task | Check | Verdict |
|---|---|---|
| T4.1a | `swallowed-interrupt`, Kotlin | Bar not met on transcripts (0 occurrences). Owner question: accept a corpus-only exception (BUILD opt-in, evidence is 1 repo) or N. Do not start T4.2j until answered. |
| T4.1c | parametrized-test candidate | Bar not met on transcripts (1 occurrence, 1 session). Owner question: accept a corpus-only exception (BUILD opt-in for py/java/kt/ts, 4 of 4 read corpus sites real) or N. Do not start T4.2a until answered. |
| T4.1d | type-switch density and clustering | Owner question: Python only, or N. 2 clear sites, both Python; Kotlin hits are sealed-hierarchy `when`. |
| T4.1e | `introduce-special-case` | N. 0 of 15 read corpus sites is a null-object candidate; 0 transcript occurrences. |
| T4.1f | `encapsulate-collection` | Kotlin: N. Java: owner question (293 syntactic hits, 2 of 6 read look like real leaks, no transcript signal). |

## Method and limits

All counts below come from throwaway Python prototypes (regex plus brace matching, no type resolution), not from a kibitzer build. They were scratch scripts, are not committed and no longer exist, so the counts below cannot be re-derived by a reviewer; treat them as unverified author figures (only repo SHAs, `.kt` file counts and the cited site files were independently rechecked). Counts are hit counts for a syntactic detector; the "read" counts are sites I opened and judged. The labeler is the author, not independent, so none of this supports default-on promotion (the repo promotion rule needs a 40% false-positive upper bound from an independent labeler).

Corpus (commits from the local clones): `ktorio/ktor` 9114b4f, `android/nowinandroid` a49ed25, `spring-projects/spring-framework` e10abff, `django/django` bb4be85, `home-assistant/core` fbfbe487, `apache/cassandra` c103032, `angular/angular` 70ea353, `microsoft/vscode` 7a332eb7. Test paths are excluded from the d, e, f counts and included in the c counts, which are about tests.

Transcripts: 9,211 `~/.claude/projects/**/*.jsonl` files at the 2026-12-29 snapshot (a later `find` gives 9,214; the fragment counts below were taken on an earlier snapshot of 9,207 files and the newer files were not rescanned). 755 contain an Edit, Write or MultiEdit on a `.kt/.java/.py/.ts/.tsx/.js/.jsx` file, giving 4,551 written fragments: py 2,515; ts 1,062; tsx 545; kt 213 (+2 kts); js 213; java 1. Kotlin comes from 23 sessions and effectively one project (stelekit); Java is 1 write. Fragments from Edit `new_string` are partial functions, so cross-function clustering cannot be measured from transcripts. The `docs/check-ideas.md` mining already found transcript mistake mining sparse; a transcript count of 0 here means "no occurrence in these fragments", not "the pattern is impossible".

## T4.1a: Kotlin swallowed-interrupt (`CancellationException` swallowed)

Definition used: a `catch (e: Throwable|Exception|CancellationException)` after a `try` whose body calls a suspend function, with no `throw`, `ensureActive`, `isActive`, `cancel(` or `is CancellationException` in the catch and no earlier `catch (CancellationException) { throw }`. "Suspend function" = a name declared `suspend fun` somewhere in the repo and never declared non-suspend, plus a fixed list (`delay`, `await`, `join`, `receive`, `send`, `withContext`, ...).

| Repo | `.kt` files | `catch (Throwable\|Exception)` | detector sites (non-test) |
|---|---|---|---|
| nowinandroid | 310 | 1 | 0 |
| ktor | 2,495 | 473 | 43 (96 incl. tests) |
| spring-framework | 396 | 4 | 0 (1 test) |

Read sites (author-labeled): first pass over 11 sites with a looser, non-suspend-filtered detector: true 4 (`LoggingUtils.kt:49 tryReadText`, `CacheStorage.kt:26 write`, `WebSocketSession.kt:166 close` with an empty catch, `ShutDownUrl.kt:53` which exits 1 on cancellation); false 7 (non-suspend try bodies such as `JWTUtils`, `PartialContentUtils`, `SessionTrackerByValue`; a `Endpoint.kt` completion callback; a `WebSocketUpgrade.kt` catch already guarded by `cause !is CancellationException`; a `ServerPipeline.kt` loop that forwards the cause with `close(cause)`). Second pass over 8 of the 43: true 1 (`Scalar.kt:44`, logs cancellation as an error and continues with `null`), borderline 1 (`BOMRemover.kt:35`, `break` after the catch), and 6 where I read only the `try` head and not the catch body (`Nonce.kt`, `websocket/builders.kt`, `RawWebSocketCommon.kt`, `ServletReader.kt`, `TLSClientHandshake.kt`, `ByteChannels.kt`), so they are unlabeled. Ktor mostly propagates by `close(cause)` or `cancel(cause)`, so the detector is noisy on that style. Also 7 non-test `runCatching { <suspend call> }` sites (all ktor; 26 with tests); not read.

Transcripts: 12 `catch (Throwable|Exception)` and 12 `catch (CancellationException)` in written Kotlin, 0 `runCatching`. The 9 catch fragments I opened all have `catch (e: CancellationException) { throw e }` first. 0 swallowing occurrences.

Verdict: bar not met on transcripts (0 occurrences). Corpus-driven exception: the count of real sites is not a clean 5. It mixes two passes: 4 true from the looser non-suspend-filtered first pass (not a precision estimate for the intended detector) plus 1 from the second pass, where of 8 read sites 1 is true, 1 borderline and 6 unlabeled (of 43 filtered sites, 35 were never opened). `ShutDownUrl.kt` (cancellation treated as failure, arguably intended) is the weakest; `BOMRemover.kt` is borderline. The only precedent is the Java trio (`java-swallowed-interrupt`), which is also corpus-only: its doc (`docs/java-swallowed-interrupt-false-positives.md` line 7) says the transcript replay reconstructed 0 Java snapshots. Owner question: accept the corpus-only exception (BUILD opt-in) or N. Caveats for T4.2j: evidence is a single repo, nowinandroid and spring have none, the agent transcripts already follow the idiom, and the design needs a callee-is-suspend test (name-only matching is the dominant false-positive source above).

## T4.1c: parametrized-test candidate

Detector (mirrors `go_table_driven_test.rs`): 3+ test functions in one file whose bodies, with string/number/boolean/null literals normalized, are identical and have at least 8 tokens. Sources: py `def test*`; java and kt `@Test` methods; ts `it(`/`test(` arrow callbacks.

| Lang | Test files / tests scanned | Groups of 3+ | of which 20+ tokens | 40+ tokens | Repos |
|---|---|---|---|---|---|
| py (django `tests/`, home-assistant `tests/`) | 7,877 / 81,718 | 3,167 | 683 | 123 | home-assistant 2,942, django 225 |
| java (cassandra `test/`, spring) | 4,702 / 36,207 | 398 | 282 | 168 | spring 262, cassandra 136 |
| kt (ktor, nowinandroid, spring) | 416 / 2,359 | 29 | 19 | 8 | ktor 21, spring 5, nowinandroid 3 |
| ts (vscode `src/`, angular `packages/`) | 2,676 / 46,852 | 1,000 | 864 | 571 | angular 596, vscode 404 |

The 8-token floor is too low for py (many 8-20 token groups are trivial assertions); the 20-token column is the number to carry into a build. Only 2,578 of the 3,167 py groups sit in files that already use `parametrize`/`subTest` (those candidates are still real, merging near-duplicate functions that carry different decorators), and 45 of 398 java groups, 0 kt, 2 ts.

Read sites: 4 of 4 real: `MergeIteratorComparisonTest.java:126-146` (three tests, only the overlap float differs), `MimeTypeTests.java:260-272` (parse a quoted-parameter string, assert the parameter), `security_integration_spec.ts:462-478` (angular; only the template differs), `RouterFunctionDslTests.kt:93-128` (spring; four tests differ only in the URL). Python: 3 groups named in the sample (`home-assistant` `test_trigger.py` files with `_each/_first/_all` variants) were not opened beyond names and token counts.

Transcripts: 241 py test-file writes, 128 kt, 695 ts, 161 tsx. Same detector on each fragment: 1 group (py `test_inject_smells.py`, three tests, 1 session); 0 in kt, ts, tsx. 0 transcript writes use `parametrize` or `ParameterizedTest`; 34 ts/js writes (11 sessions) use `test.each`/`it.each`.

Verdict: bar not met on transcripts (1 occurrence, 1 session, not 2 independent). Corpus-driven exception: BUILD for T4.2a, py, java, kt, ts as opt-in only if the owner accepts it. Corpus occurrence is plentiful and read sites held up, but this is not an agent-mistake check. Min-token floor of 20 recommended; test-framework gating (pytest/JUnit5/`test.each`) still needed.

## T4.1d: type-switch density and clustering

Detector: per function, `isinstance`/`instanceof`/Kotlin `when (x) { is ... }` with 3+ distinct types on one subject ("chain"); clustering = 2+ functions in one file with chains on the same subject sharing 2+ types. This is stricter than the real `go-type-switch-clustering` rule in both directions: that rule needs 2+ methods of one type switching on the same receiver-rooted subject with 2+ cases and does not require case-type overlap (`docs/go-type-switch-clustering-false-positives.md` lines 3 and 72), while this prototype ignores receiver rooting. The "files with clustering" counts below therefore do not measure what the Go rule would flag.

| Lang | Functions | Chains (non-test) | Files with clustering |
|---|---|---|---|
| py (django, home-assistant `homeassistant/`) | 80,603 | 170 (django 49, core 121) | 6 |
| java (cassandra `src/`, spring) | 99,268 | 77 (cassandra 28, spring 49) | 3 |
| kt (ktor, nowinandroid, spring) | 10,314 | 77 (ktor 75, nowinandroid 2) | 7 (all ktor; 8 pairs) |
| ts (vscode `src/`, angular `packages/`) | 170,961 | 104 (vscode 45, angular 59) | 3 (all angular) |

Read 5 of the 19 clustered files. Clear: `django/utils/formats.py` (`localize` and `localize_input` repeat the same `str, bool, number, datetime, date, time` isinstance ladder) and `home-assistant/helpers/template/__init__.py` (`render_complex` and `is_complex` both switch on `list, Mapping, Template`). Weak: `home-assistant/helpers/json.py` (shares only `dict, list`), `WebSocketWriter.kt` (sealed `Frame` hierarchy, `when` is exhaustive). False: `DefaultEnginePipeline.kt` (exception-to-status mapping versus log filtering: different purposes), and cassandra `PathUtils.java` (exception `instanceof` in two helpers) and spring `ObjectUtils.java` (inherently type-dispatching utility) were judged by name from the output, not opened.

Transcripts: 2 py chains (2 sessions: JSON-shape `dict/list/str` code) and 15 kt chains (7 sessions, stelekit), all dispatching over a sealed hierarchy (`CellValue`, `TableEdit`, `CommitterEvent`); 0 java/ts. Clustering across functions is not measurable from fragments.

Verdict: owner question. Two clear occurrences, both Python, in two repos; the Kotlin/Java/TS hits are mostly idiomatic exhaustive dispatch, and transcripts show no agent mistake. Options: (1) build a Python-only clustering check (T4.2c scoped to py); (2) N. Recommendation: N for kt, java and ts; py is the owner's call because two sites is the bar's floor and the labeler is not independent.

## T4.1e: `introduce-special-case` (repeated null checks)

Detector (mirrors the Go rule): `if x == null|!= null` (py `is None`) with an `else` or a method call on `x` in the next 400 characters, `x` typed syntactically from a declaration in the preceding 2,500 characters, type not in a primitive/JDK-common list, 3+ times across 2+ files, non-test files.

| Lang | Types with 3+ checks in 2+ files | Occurrences |
|---|---|---|
| java (cassandra `src/`, spring) | 205 (of 855 types seen) | 1,497 |
| kt (ktor, nowinandroid, spring) | 1 | 4 |
| ts (vscode `src/`, angular `packages/`) | 7 | 26 |
| py (django, home-assistant) | 3 | 24 |

The java count is dominated by library types (`Method`, `ByteBuffer`, `Runnable`, `InputStream`, `Field`, `Charset`) that a null object cannot be added to, and by lookup-miss sentinels. Read 15 sites across `ColumnFamilyStore`, `Keyspace`, `EndpointState`, `MediaType`, `ReactiveAdapter`: 0 are null-object candidates; each is "absent entity, return or throw" (`if (cfs == null) return;`) or optional-attribute handling, the Go doc's "nil as domain sentinel" row.

Transcripts: 235 null-check `if`s in non-test writes (py 149, ts 47, kt 38, java 1); 16 typed non-primitive ones; 0 types with 3+ checks across 2+ sessions.

Verdict: N. 0 confirmed corpus occurrences out of 15 read, 0 transcript occurrences; Java and Kotlin have `Optional`, `?.` and `Objects.requireNonNull` as the standard answer and no null-object convention.

## T4.1f: `encapsulate-collection` (getter returns the mutable collection)

Detector: Java `public <List|Set|Map|Collection|...><..> getX() { return [this.]x; }` where `x` is a `private|protected` field of a mutable collection type in the same file whose initializer is not `unmodifiable*`, `*.of`, `Immutable*`, `copyOf`. Kotlin: a non-private `val|var` of `MutableList|MutableSet|MutableMap|MutableCollection|ArrayList|HashMap|HashSet`, or `fun x(): MutableList<..> = x`.

| Lang | Hits | Files | Repos |
|---|---|---|---|
| java (cassandra `src/`, spring) | 293 | 224 | spring 203, cassandra 90 |
| kt (ktor, nowinandroid, spring) | 63 | 34 | ktor 63 (nowinandroid 0, spring 0) |

Read 6 java and 6 kt sites. Java: real leaks 2 (`IndexRestrictions.getCustomIndexExpressions`, `DefaultWebFilterChain.getFilters`), by-design or internal 4 (`MutablePersistenceUnitInfo` is a mutable holder; `SplitMutations.accordMutations`, `UnifiedCompactionStrategy.getSSTables` are inner or internal helpers; `DefaultFragmentsRendering.fragments` is a value object). Kotlin: 0 of 6; five are ktor plugin config DSL properties (`XForwardedHeadersConfig.forHeaders`) that are mutable on purpose and one (`ConnectionOptions.kt`) is a local `var` the prototype wrongly matched, so the Kotlin hit count is overstated.

Transcripts: 1 Java write; Kotlin 1 hit, a local `var out: MutableList<` in 1 session. 0 occurrences.

Verdict: Kotlin N (public mutable collections in ktor are DSL config, idiomatic `List` return types are the read-only view, 0 of 6 read). Java owner question: 293 syntactic sites exist and the shape is the same as `go-encapsulate-collection`, but only 2 of 6 read are leaks, bean-style getters are pervasive, and nothing in transcripts shows demand.

## Corrections to the plan

- Plan row 22 names the Go check `go-encapsulate-collection`; confirmed present as `src/checkers/go_encapsulate_collection.rs` (narrow single-statement `return recv.field`). The prototype above applies the same shape.
- Plan row 14 maps to `java-swallowed-interrupt` (`src/checkers/java_swallowed_interrupt.rs`, backtested on cassandra and kafka); the Kotlin analogue is a different bug class (cancellation, not thread interrupt), so it cannot reuse that checker's recognizer.
- Row 18 (`table-driven-test-candidate`): Go and Rust checks exist (`go_table_driven_test.rs`, `table_driven_test_rust.rs`).
- Rows 20, 21 and 22 (`go-type-switch-density`/`go-type-switch-clustering`, `introduce-special-case`, `go-encapsulate-collection`): there is no Rust check. `src/rust_parity.rs` (origin/master, lines 188-207) marks all four `not_applicable` for Rust (exhaustive `match`, `Option`/`Result` combinators, the borrow checker). Planners for T4.2c, T4.2e and T4.2g must not assume a Rust check to port from.
- No non-Go core was extracted yet for any of rows 18, 20, 21, 22.
