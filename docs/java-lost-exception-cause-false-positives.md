# `java-lost-exception-cause`: backtest and known false positives

Opt-in (off by default; re-measured 2026-12-25, still over the bar), advisory, `**/*.java`. Flags `throw new XException(..)` inside a `catch` that does not pass the caught exception (or `e.getCause()`) as a constructor argument (SonarQube S1166).

## Method

Corpus: `apache/cassandra` (3,407 non-test `.java` files, from `~/code/github.com/apache/cassandra`) and `apache/kafka` (3,844 non-test `.java` files, shallow clone of trunk, 2026-12-24). Test directories are excluded. Every file ran through `kibitzer check native <check> <file>`, once with the pre-change build and once with this change. Sweep helper and lists are scratch files, not committed. Transcript replay (`kibitzer check backtest <check> --only-new`) scanned 1,906 local transcripts and reconstructed 0 Java snapshots, so it exercised nothing for these checks.

The author labels below are not an independent judgment; the independent labeler's numbers in the next section supersede them for the default-on decision.

## Results

| Build | cassandra | kafka | total |
|---|---|---|---|
| before | 276 | 242 | 518 |
| after | 257 | 182 | 439 |

False means the cause is already chained, logged, or says nothing the message does not. Before: a seeded sample of 60 from the 276 cassandra findings (seed 7) had 5 clear false positives (cause logged with the stack, cause carried by a local alias, or a comment naming the rewrite as deliberate) and about 5 more where the dropped exception was a bare `IllegalArgumentException` from `Enum.valueOf`.

After: a sample of 60 from the pooled 443 findings of an intermediate build (seed 11, cassandra and kafka). 2 clear false positives (a cause logged as `e.getCause()`, a cause nested inside a wrapper constructor; both fixed afterwards and verified gone) and 12 where the dropped exception is a `ClassCastException` or `Enum.valueOf` `IllegalArgumentException` that adds nothing beyond the message, or a same-type rethrow. Counting all 14 as false: **14 of 60 (23%), Wilson 95% interval 14%-35%** (author-labeled). This was measured on an intermediate build, not the final one, and the sample was not redrawn after the later fixes; do not read it as the rate of the current build.

Most true findings follow cassandra's deliberate pattern of translating to a client-facing `ConfigurationException`, `InvalidRequestException` or `MarshalException` without a cause. They are real by S1166 but a maintainer may keep them; the check is advisory.

## Fixes

- A cause held in a local declared in the catch (`Throwable c = e.getCause();`, `Throwable e2 = writer.abort(t);`) counts. A local built from `String.format(..)`, `toString()` or `e.getMessage()` does not.
- A logging statement before the throw that takes the exception (`logger.error("..", e)`, `e.getCause()` as the argument) or `e.printStackTrace()` counts. "Logging" means a method named like `trace`/`debug`/`info`/`warn`/`error`/`fatal`/`log`/`print*`/`format`, so `cleanup(e)`, `list.add(e)` and `JVMStabilityInspector.inspectThrowable(e)` do not. The statement must dominate the throw: same block or an enclosing block, not under an `if`, in a nested try or in a lambda. Logging only `e.getMessage()` does not.
- Logging also counts through a cast (`log.error("m", (Throwable) e)`), Log4j2's fluent `.withThrowable(e)`/`.setCause(e)`, and an earlier statement in the same old-style `switch` group as the throw. `throw new X("x", (Throwable) e)`, `unwrap(e)` and `Throwables.getRootCause(e)` as direct constructor arguments count as carrying the cause.
- A comment (or run of consecutive comments) directly above the throw counts only if it states intent: it must contain one of intentional/deliberate/purpose/design/wrap/cause/rethrow/trace/caught/exception/original (whole words). `// TODO`, `// cleanup` and `/* */` do not.
- A local counts as carrying the cause only if it is the exception, `getCause()`, `getSuppressed()[i]` (casts and parentheses peeled), or a call taking the exception whose name is unwrap-style (`unwrap`, `root`, `cause`, `abort`, `wrap`) or whose local is declared `..Exception`/`..Error`/`..Throwable`. `int code = classify(e)`, `boolean r = isRetryable(e)` and `String m = describe(e)` do not.
- A cause inside a nested wrapper counts only when the wrapper's type name ends in `Exception`/`Error`/`Throwable` (`new FSReadError(new IOException("..", e), f)`); `new Foo(e)` does not.

- Root cause of false class (1): the check treated every caught type as carrying a diagnostic cause. A catch whose every alternative is a value-conversion failure (`NumberFormatException`, `ClassCastException`, `UnknownHostException`, `ClassNotFoundException`, `Buffer{Under,Over}flowException`, `*IndexOutOfBoundsException`, `DateTimeParseException`, `ParseException`, `PatternSyntaxException`, `URISyntaxException`, `MalformedURLException`, `CharacterCodingException`, `MarshalException`), or a lone `IllegalArgumentException` around a `valueOf`/`parse*` call, is skipped. Types match by simple name, no type resolution.
- Root cause of false class (2): cause-carrying recognition covered only a few syntactic shapes. A conditional (`Throwable e = w == null ? t : w.abort(t)`) now counts when either branch carries the exception, and `getTargetException()`/`getException()` count like `getCause()`.

## Known limits

- No type resolution: whether the thrown type even has a cause constructor is unknown.
- Comment intent is a word list (known limit, not fixed: it is a mechanical check), so a comment that explains the rewrite without any listed word does not exempt, and one that merely contains a listed word does.
- Recall: catches that log the exception and then throw a message-only exception are no longer reported. A log of `e.getCause().getMessage()` is not a record of the exception.
- Recount on `apache/cassandra` at `c103032` after the independent review's fixes: 260 (before 276, previous head 257). The 3 findings that came back were read: `UnbootstrapAndLeave.java:206` is a real loss (`inspectThrowable(e)` then a log and a throw of `e.getCause().getMessage()`); `StorageProxy.java:659,776` translate a `WriteTimeoutException` into a `CasWriteTimeoutException` copying its fields under a comment that explains the translation, not the cause, so they are low-value true findings by S1166. Kafka was not recounted for this revision; the kafka figures above are from the previous build.

## Independent labeling (apache/cassandra, PR head d590a22)

A fresh independent labeler sampled the post-fix build on `apache/cassandra` only (the kafka clone was not available to them), with strict labeling: a borderline site counts as false. Result: 36 of 40 false = 90.0% (Wilson 95%: 76.9%-96.0%); with borderlines flipped to true, 80.0% (65.2%-89.5%). These numbers supersede the author-labeled rates above for the default-on decision. The labeler's per-site labels are not available here; the classes below are summarized from their report. Over the 40% bar, so the check is **opt-in** as of this change.

## Re-measure after the class (1)/(2) fix (2026-12-25)

Build: master `a7c8705` plus the fix. Same corpus, pre-change build vs this build, one `kibitzer check native` run per non-test `.java` file: cassandra (`c103032`) 260 -> 145, kafka (shallow clone of trunk, `36e4530`) 198 -> 126; no finding is new. All 271 findings were labeled blind by four LLM labeler agents (none saw the author's labels or the fix; see the caveat below; per-site verdicts in `docs/backtest-triage/apache-cassandra/java-lost-exception-cause.jsonl` and `docs/backtest-triage/apache-kafka/java-lost-exception-cause.jsonl`).

| Scope | Findings | true | false | borderline | FP rate, borderline counted as false positive (Wilson 95%) | FP rate, borderline counted as true positive (Wilson 95%) |
|---|---|---|---|---|---|---|
| cassandra | 145 | 32 | 104 | 9 | 77.9% (70.5%-83.9%) | 71.7% (63.9%-78.4%) |
| kafka | 126 | 17 | 102 | 7 | 86.5% (79.5%-91.4%) | 81.0% (73.2%-86.9%) |
| all | 271 | 49 | 206 | 16 | 81.9% (76.9%-86.0%) | 76.0% (70.6%-80.7%) |

**Labeler caveat:** the four labelers were LLM agents (Sonnet) applying a rubric the author wrote, and the same agents did both the full triage and the confirmation. This is not an independent labeler in the owner's sense (a separate party that never sees the author's rubric or labels), so these rates do not satisfy the promotion rule's independence requirement. No decision depends on it: all three checks stay opt-in. **Kafka clone:** a shallow `git clone --depth 1 https://github.com/apache/kafka.git` of trunk at commit `36e4530`; the kafka counts (198 to 126 for `java-lost-exception-cause`) were not reproduced by the PR reviewer, who had no kafka clone.

The author blind-labeled a random 36 sites across the three Java checks (22 of them for this check) before reading the independent labels and agreed on 24 of 36; 9 of the 12 disagreements are borderline-vs-clear splits. The rate stays far over the 40% bar, so the check **stays opt-in**.

## Known false classes

Remaining after the fix (labelers' classes): a rethrow whose new message already embeds `e.getMessage()` or `e.toString()` (CLI/argument validation, JSON decode errors), user-input translation to a client-facing exception, and same-type rethrows that only improve the message (Kafka `TimeoutException`, `InvalidStateStoreException`). These are by-design S1166 hits that maintainers keep, not a mechanical misparse; excluding them needs a decision about what the check is for, not another exemption list.

## Enable

`kibitzer check enable java-lost-exception-cause` writes the entry below. Or add it by hand:

```json
{ "checks": [ { "name": "java-lost-exception-cause", "checker": "java-lost-exception-cause", "severity": "advisory", "scope": ["**/*.java"] } ] }
```
