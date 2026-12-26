# `java-ignored-error`: backtest and known false positives

Opt-in (off by default), advisory, `**/*.java` excluding `**/test/**`. Flags a `catch` with no statements and no comment, unless the parameter is named `ignore`, `ignored`, `unused`, `expected` or `suppressed`.

## Method

Corpus: `apache/cassandra` (3,407 non-test `.java` files, from `~/code/github.com/apache/cassandra`) and `apache/kafka` (3,844 non-test `.java` files, shallow clone of trunk, 2026-12-24). Test directories are excluded. Every file ran through `kibitzer check native <check> <file>`, once with the pre-change build and once with this change. Sweep helper and lists are scratch files, not committed. Transcript replay (`kibitzer check backtest <check> --only-new`) scanned 1,906 local transcripts and reconstructed 0 Java snapshots, so it exercised nothing for these checks.

The author labels below are not an independent judgment; the independent labeler's numbers in the next section supersede them for the default-on decision.

## Results

| Build | cassandra | kafka | total |
|---|---|---|---|
| before | 17 | 1 | 18 |
| after | 14 | 1 | 15 |

The 3 removed findings were all `try { agent.onException(t); } catch (Throwable t2) { }` inside another catch body (`AbstractLockLoop.java:240,313`, `Task.java:557`): a last-resort report while an error is already being handled, where a second failure has nowhere to go.

All 15 remaining findings were read. None is false under this definition: an empty catch that a reader cannot tell is intentional, which is what the message asks the author to fix with a comment. **0 of 15 false, Wilson 95% upper bound 20%** (author-labeled). Three of them swallow a self-describing expected exception (`AlreadyExistsException` in `StressProfile.java:277,290,307`) and could be argued either way; counting them false gives 3 of 15 (20%, Wilson 95% upper bound 45.2%).

## Fixes

- An empty catch nested in another `catch` body or in a `finally` block of the same method is skipped only when its `try` body is made of cleanup/report calls, or is a try-with-resources with an empty body. A call name qualifies as a whole camelCase word list: a verb (`close`, `release`, `cleanup`, `abort`, `rollback`, `delete`, `discard`, `cancel`, `shutdown`, `stop`, `unlock`, `dispose`, `destroy`, `report`, `log`) alone or followed only by resource nouns (`closeQuietly`, `deleteTempFile`, `reportError`), or one of `addSuppressed`, `onException`, `onError`, `inspectThrowable` and the logger methods. `login`, `stopAndSave`, `deleteAllUserData` and `cancelOrder` do not qualify. `finally { try { writeData(); } catch (IOException e) { } }` and `catch (E e) { try { commit(); } catch (SQLException x) { } }` still fire. A lambda, method or constructor boundary stops the search.
- Recount on `apache/cassandra` at `c103032` after the narrowing: still 14, the same 14 sites; the 3 last-resort `agent.onException(t)` removals stay removed.

## Known limits

- Recall: empty `catch` around `close()` in a `finally` (the classic best-effort cleanup) is no longer reported, by design: it is the best-effort idiom, so the narrowing to cleanup/report calls does not restore it. Seeded case `java-ignored-error__exception-handling__04` stays excluded as a documented known limit (`testdata/seeded-recall/RETIRED.md`).
- The cleanup-name list is textual: a cleanup call under an unlisted name still fires, and an exact listed name that does real work (`delete()`, `stop()`) is exempted.
- Empty catches of `InterruptedException` are reported by both this check and `java-swallowed-interrupt`.

## Independent labeling (apache/cassandra, PR head d590a22)

A fresh independent labeler sampled the post-fix build on `apache/cassandra` only (the kafka clone was not available to them), with strict labeling: a borderline site counts as false. Result: 13 of 14 false = 92.9% (68.5%-98.7%); with borderlines flipped, 57.1% (32.6%-78.6%). These numbers supersede the author-labeled rates above for the default-on decision. The labeler's per-site labels are not available here; the classes below are summarized from their report. Over the 40% bar, so the check is **opt-in** as of this change.

## Re-measure (2026-12-25, unchanged checker)

No checker change. All 15 findings (cassandra 14 at `c103032`, kafka 1 at `36e4530`) were labeled blind by LLM labeler agents (rubric written by the author; see the caveat below) (verdicts in `docs/backtest-triage/apache-cassandra/java-ignored-error.jsonl` and `docs/backtest-triage/apache-kafka/java-ignored-error.jsonl`): 1 true, 12 false, 2 borderline. FP rate: 14 of 15 = 93.3% (Wilson 95% 70.2%-98.8%) with the 2 borderlines counted as false positives; 12 of 15 = 80.0% (54.8%-93.0%) with them counted as true positives. For the 40% bar to hold on 15 findings, the Wilson upper bound would need at most about 2 false positives; 12 are false, so the check stays **opt-in**.

**Labeler caveat:** the four labelers were LLM agents (Sonnet) applying a rubric the author wrote, and the same agents did both the full triage and the confirmation. This is not an independent labeler in the owner's sense (a separate party that never sees the author's rubric or labels), so these rates do not satisfy the promotion rule's independence requirement. No decision depends on it: all three checks stay opt-in. **Kafka clone:** a shallow `git clone --depth 1 https://github.com/apache/kafka.git` of trunk at commit `36e4530`; the kafka count was not reproduced by the PR reviewer, who had no kafka clone.

## Known false classes

Work needed before re-promotion (not fixed in this PR):

- (3) Idiomatic empty catches: `AlreadyExistsException`, cancel-then-`get()`, best-effort reporters, and reflection fallbacks. One real miss the labeler found: `RepairOption.java:229`.

## Enable

`kibitzer check enable java-ignored-error` writes the entry below; `check disable` removes it, and `kibitzer explain java-ignored-error` prints `Default: off (opt-in)`. Or add it by hand:

```json
{ "checks": [ { "name": "java-ignored-error", "checker": "java-ignored-error", "severity": "advisory", "scope": ["**/*.java", "!**/test/**"] } ] }
```

Keep `!**/test/**` in scope: a 2026-09-11 cassandra backtest found 86% of raw hits (147/170) in test code, mostly JUnit's `try { ...; fail(); } catch (X e) {}` idiom.
