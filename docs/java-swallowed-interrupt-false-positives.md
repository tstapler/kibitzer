# `java-swallowed-interrupt`: backtest and known false positives

Opt-in (off by default), advisory, `**/*.java`. Flags `catch (InterruptedException ..)` whose body neither calls `.interrupt()`, throws, nor carries a comment (SonarQube S2142).

## Method

Corpus: `apache/cassandra` (3,407 non-test `.java` files, from `~/code/github.com/apache/cassandra`) and `apache/kafka` (3,844 non-test `.java` files, shallow clone of trunk, 2026-12-24). Test directories are excluded. Every file ran through `kibitzer check native <check> <file>`, once with the pre-change build and once with this change. Sweep helper and lists are scratch files, not committed. Transcript replay (`kibitzer check backtest <check> --only-new`) scanned 1,906 local transcripts and reconstructed 0 Java snapshots, so it exercised nothing for these checks.

The author labels below are not an independent judgment; the independent labeler's numbers in the next section supersede them for the default-on decision.

## Results

| Build | cassandra | kafka | total |
|---|---|---|---|
| before | 17 | 56 | 73 |
| after | 11 | 31 | 42 |

False means the interrupt is not lost at that site. Removed findings (31): `interrupted = true;` flags restored after a retry loop (4 in cassandra, e.g. `Awaitable.java`), and the exception forwarded as a value (`failed.put(g, ie)`, `new InterruptException(e)`, `cause = e;`; 25 in kafka, mostly admin CLI commands). Counting every removed finding as false gives about 35 of 73 before (48%, Wilson 95% upper bound 59%).

The 42 remaining findings were all read. Four are borderline and counted false: `HintsDispatcher.java:475` (reports interruption through its return value), `KafkaEventQueue.java:135` and `KerberosLogin.java:196,222` (the thread is exiting). **4 of 42 (10%), Wilson 95% interval 4%-22%** (author-labeled). The other 38 drop the flag with a log line, a default return, or nothing.

## Fixes

- A body that assigns `true` to a local whose name contains "interrupt" is skipped (deferred restore) only when that flag is read somewhere else in the file (`if (interrupted) Thread.currentThread().interrupt()`, a loop condition). An assignment nothing reads, or one inside a lambda or anonymous class in the catch, does not count.
- A body that forwards the caught exception as a value is skipped: `return e;`, `x = e;` where `x` is read elsewhere, or passing it (bare or inside a new `..Exception`/`..Error`) to a failure sink (`fail`, `tryFailure`, `completeExceptionally`, `setException`, `onError`, `onFailure`, `reject`, or a non-logging call on a receiver whose name contains fail/error/exception/throwable/cause, such as `failed.put(g, e)`). `list.add(e)`, `ignore(e)`, `Objects.requireNonNull(e)`, `String.valueOf(e)`, a never-read `lastError = e`, code under `if (false)` and code in a lambda still fire. Logging calls and reading from the exception do not count.
- Recount on `apache/cassandra` at `c103032` after the tightening: still 11, the same sites.

## Known limits

- The flag idiom is matched by the variable name containing "interrupt" plus a read of the flag (known limit: a name-only match is kept); that the read leads to `interrupt()` is not verified.
- `catch (ExecutionException | InterruptedException e) { x = e.getCause(); }` is still flagged: the cause of an interrupt is null, so the interrupt is lost.
- Recall: forwarding the exception to a handler that ignores it is now missed.

## Independent labeling (apache/cassandra, PR head d590a22)

A fresh independent labeler sampled the post-fix build on `apache/cassandra` only (the kafka clone was not available to them), with strict labeling: a borderline site counts as false. Result: 6 of 11 false = 54.5% (28.0%-78.7%); with borderlines flipped, 0% (0%-25.9%). The result hinges on 6 borderline sites where the interrupt becomes a returned status or abort. These numbers supersede the author-labeled rates above for the default-on decision. The labeler's per-site labels are not available here; the classes below are summarized from their report. Over the 40% bar, so the check is **opt-in** as of this change.

## Re-measure (2026-12-25, unchanged checker)

No checker change. All 53 findings (cassandra 11 at `c103032`, kafka 42 at `36e4530`) were labeled blind by LLM labeler agents (rubric written by the author; see the caveat below) (verdicts in `docs/backtest-triage/apache-*/java-swallowed-interrupt.jsonl`). Cassandra: 3 true, 5 false, 3 borderline. Kafka: 6 true, 22 false, 14 borderline. All: 9 true, 27 false, 17 borderline. FP rate with the 17 borderlines counted as false positives: 44 of 53 = 83.0% (Wilson 95% 70.8%-90.8%). FP rate with the 17 borderlines counted as true positives: 27 of 53 = 50.9% (37.9%-63.9%). Even the most lenient reading has a point estimate above 40%, so the check stays **opt-in**. The borderlines are interrupts turned into a returned status or a printed error; whether those count is the open question, not a mechanical bug.

The borderlines are interrupts turned into a returned status or a printed error; whether those count is the open question, not a mechanical bug.

**Labeler caveat:** the four labelers were LLM agents (Sonnet) applying a rubric the author wrote, and the same agents did both the full triage and the confirmation. This is not an independent labeler in the owner's sense (a separate party that never sees the author's rubric or labels), so these rates do not satisfy the promotion rule's independence requirement. No decision depends on it: all three checks stay opt-in. **Kafka clone:** a shallow `git clone --depth 1 https://github.com/apache/kafka.git` of trunk at commit `36e4530`; the kafka counts were not reproduced by the PR reviewer, who had no kafka clone.

## Known false classes

Work needed before re-promotion (not fixed in this PR):

- (4) An interrupt converted to a returned status or outcome is counted as a swallow. Real misses the labeler found (borderline): `LocalLog.java:854` and `AccordResult.java:90`.

## Enable

`kibitzer check enable java-swallowed-interrupt` writes the entry below. Or add it by hand:

```json
{ "checks": [ { "name": "java-swallowed-interrupt", "checker": "java-swallowed-interrupt", "severity": "advisory", "scope": ["**/*.java"] } ] }
```
