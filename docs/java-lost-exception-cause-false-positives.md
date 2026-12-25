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

After: a sample of 60 from the pooled 443 findings of an intermediate build (seed 11, cassandra and kafka). 2 clear false positives (a cause logged as `e.getCause()`, a cause nested inside a wrapper constructor; both fixed afterwards and verified gone) and 12 where the dropped exception is a `ClassCastException` or `Enum.valueOf` `IllegalArgumentException` that adds nothing beyond the message, or a same-type rethrow. Counting all 14 as false: **14 of 60 (23%), Wilson 95% interval 14%-35%** (author-labeled). The sample was not redrawn after the last two fixes.

Most true findings follow cassandra's deliberate pattern of translating to a client-facing `ConfigurationException`, `InvalidRequestException` or `MarshalException` without a cause. They are real by S1166 but a maintainer may keep them; the check is advisory.

## Fixes

- A cause held in a local declared in the catch (`Throwable c = e.getCause();`, `Throwable e2 = writer.abort(t);`) counts. A local built from `String.format(..)`, `toString()` or `e.getMessage()` does not.
- A statement-level call that takes the exception (`logger.error("..", e)`, `e.getCause()` as the argument, `e.printStackTrace()`) before the throw counts. Logging only `e.getMessage()` does not.
- A comment directly above the throw counts. A comment elsewhere in the catch does not.
- A cause inside a nested wrapper (`new FSReadError(new IOException("..", e), f)`) counts.

## Known limits

- No type resolution: whether the thrown type even has a cause constructor is unknown.
- A comment directly above the throw silences it whatever it says.
- Recall: catches that log the exception and then throw a message-only exception are no longer reported.

## Independent labeling (apache/cassandra, PR head d590a22)

A fresh independent labeler sampled the post-fix build on `apache/cassandra` only (the kafka clone was not available to them), with strict labeling: a borderline site counts as false. Result: 36 of 40 false = 90.0% (Wilson 95%: 76.9%-96.0%); with borderlines flipped to true, 80.0% (65.2%-89.5%). These numbers supersede the author-labeled rates above for the default-on decision. The labeler's per-site labels are not available here; the classes below are summarized from their report. Over the 40% bar, so the check is **opt-in** as of this change.

## Known false classes

Work needed before re-promotion (not fixed in this PR):

- (1) Parse and validation errors rethrown as a user-facing message: `NumberFormatException`, `ClassCastException`, `UnknownHostException`, `Enum.valueOf`, `MarshalException`, `BufferUnderflowException`. About 30 of the 40 sampled findings. The original exception carries nothing the new message does not.
- (2) A derived or aliased cause variable is not always recognized (`e = writer.abort(t)` at `SSTableSimpleWriter:152`, `targetException` at `AbstractReplicationStrategy:264`).

## Enable

```json
{ "checks": [ { "name": "java-lost-exception-cause", "checker": "java-lost-exception-cause", "severity": "advisory", "scope": ["**/*.java"] } ] }
```
