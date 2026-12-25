# `java-lost-exception-cause`: backtest and known false positives

Opt-in (off by default), advisory, `**/*.java`. Flags `throw new XException(..)` inside a `catch` that does not pass the caught exception (or `e.getCause()`) as a constructor argument (SonarQube S1166).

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

## Known limits

- No type resolution: whether the thrown type even has a cause constructor is unknown.
- Comment intent is a word list (known limit, not fixed: it is a mechanical check), so a comment that explains the rewrite without any listed word does not exempt, and one that merely contains a listed word does.
- Recall: catches that log the exception and then throw a message-only exception are no longer reported. A log of `e.getCause().getMessage()` is not a record of the exception.
- Recount on `apache/cassandra` at `c103032` after the independent review's fixes: 260 (before 276, previous head 257). The 3 findings that came back were read: `UnbootstrapAndLeave.java:206` is a real loss (`inspectThrowable(e)` then a log and a throw of `e.getCause().getMessage()`); `StorageProxy.java:659,776` translate a `WriteTimeoutException` into a `CasWriteTimeoutException` copying its fields under a comment that explains the translation, not the cause, so they are low-value true findings by S1166. Kafka was not recounted for this revision; the kafka figures above are from the previous build.

## Independent labeling (apache/cassandra, PR head d590a22)

A fresh independent labeler sampled the post-fix build on `apache/cassandra` only (the kafka clone was not available to them), with strict labeling: a borderline site counts as false. Result: 36 of 40 false = 90.0% (Wilson 95%: 76.9%-96.0%); with borderlines flipped to true, 80.0% (65.2%-89.5%). These numbers supersede the author-labeled rates above for the default-on decision. The labeler's per-site labels are not available here; the classes below are summarized from their report. Over the 40% bar, so the check is **opt-in** as of this change.

## Known false classes

Work needed before re-promotion (not fixed in this PR):

- (1) Parse and validation errors rethrown as a user-facing message: `NumberFormatException`, `ClassCastException`, `UnknownHostException`, `Enum.valueOf`, `MarshalException`, `BufferUnderflowException`. About 30 of the 40 sampled findings. The original exception carries nothing the new message does not.
- (2) A derived or aliased cause variable is not always recognized (`e = writer.abort(t)` at `SSTableSimpleWriter:152`, `targetException` at `AbstractReplicationStrategy:264`).

## Enable

`kibitzer check enable java-lost-exception-cause` writes the entry below. Or add it by hand:

```json
{ "checks": [ { "name": "java-lost-exception-cause", "checker": "java-lost-exception-cause", "severity": "advisory", "scope": ["**/*.java"] } ] }
```
