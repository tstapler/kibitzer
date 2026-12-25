# `java-swallowed-interrupt`: backtest and known false positives

Default-on, advisory, `**/*.java`. Flags `catch (InterruptedException ..)` whose body neither calls `.interrupt()`, throws, nor carries a comment (SonarQube S2142).

## Method

Corpus: `apache/cassandra` (3,407 non-test `.java` files, from `~/code/github.com/apache/cassandra`) and `apache/kafka` (3,844 non-test `.java` files, shallow clone of trunk, 2026-12-24). Test directories are excluded. Every file ran through `kibitzer check native <check> <file>`, once with the pre-change build and once with this change. Sweep helper and lists are scratch files, not committed. Transcript replay (`kibitzer check backtest <check> --only-new`) scanned 1,906 local transcripts and reconstructed 0 Java snapshots, so it exercised nothing for these checks.

Labels are by the check's author (not an independent judge). ADR-006 and the owner's ruling still require a fresh independent labeler before the default-on status is final; that pass is owed.

## Results

| Build | cassandra | kafka | total |
|---|---|---|---|
| before | 17 | 56 | 73 |
| after | 11 | 31 | 42 |

False means the interrupt is not lost at that site. Removed findings (31): `interrupted = true;` flags restored after a retry loop (4 in cassandra, e.g. `Awaitable.java`), and the exception forwarded as a value (`failed.put(g, ie)`, `new InterruptException(e)`, `cause = e;`; 25 in kafka, mostly admin CLI commands). Counting every removed finding as false gives about 35 of 73 before (48%, Wilson 95% upper bound 59%).

The 42 remaining findings were all read. Four are borderline and counted false: `HintsDispatcher.java:475` (reports interruption through its return value), `KafkaEventQueue.java:135` and `KerberosLogin.java:196,222` (the thread is exiting). **4 of 42 (10%), Wilson 95% interval 4%-22%** (author-labeled). The other 38 drop the flag with a log line, a default return, or nothing.

## Fixes

- A body that assigns `true` to a local whose name contains "interrupt" is skipped (deferred restore).
- A body that passes the caught exception to a non-logging call or constructor, assigns it, or returns it is skipped. Logging calls (`warn`, `error`, `println`, ...) and reading from it (`e.getMessage()`) do not count.

## Known limits

- The flag idiom is matched by name only; the later `interrupt()` call is not verified.
- `catch (ExecutionException | InterruptedException e) { x = e.getCause(); }` is still flagged: the cause of an interrupt is null, so the interrupt is lost.
- Recall: forwarding the exception to a handler that ignores it is now missed.
