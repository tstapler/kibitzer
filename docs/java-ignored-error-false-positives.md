# `java-ignored-error`: backtest and known false positives

Default-on, advisory, `**/*.java` excluding `**/test/**`. Flags a `catch` with no statements and no comment, unless the parameter is named `ignore`, `ignored`, `unused`, `expected` or `suppressed`.

## Method

Corpus: `apache/cassandra` (3,407 non-test `.java` files, from `~/code/github.com/apache/cassandra`) and `apache/kafka` (3,844 non-test `.java` files, shallow clone of trunk, 2026-12-24). Test directories are excluded. Every file ran through `kibitzer check native <check> <file>`, once with the pre-change build and once with this change. Sweep helper and lists are scratch files, not committed. Transcript replay (`kibitzer check backtest <check> --only-new`) scanned 1,906 local transcripts and reconstructed 0 Java snapshots, so it exercised nothing for these checks.

Labels are by the check's author (not an independent judge). ADR-006 and the owner's ruling still require a fresh independent labeler before the default-on status is final; that pass is owed.

## Results

| Build | cassandra | kafka | total |
|---|---|---|---|
| before | 17 | 1 | 18 |
| after | 14 | 1 | 15 |

The 3 removed findings were all `try { agent.onException(t); } catch (Throwable t2) { }` inside another catch body (`AbstractLockLoop.java:240,313`, `Task.java:557`): a last-resort report while an error is already being handled, where a second failure has nowhere to go.

All 15 remaining findings were read. None is false under this definition: an empty catch that a reader cannot tell is intentional, which is what the message asks the author to fix with a comment. **0 of 15 false, Wilson 95% upper bound 20%** (author-labeled). Three of them swallow a self-describing expected exception (`AlreadyExistsException` in `StressProfile.java:277,290,307`) and could be argued either way; counting them false gives 3 of 15 (20%, upper bound 43%).

## Fixes

- An empty catch nested in another `catch` body or in a `finally` block of the same method is skipped. A lambda or method boundary stops the search.

## Known limits

- Recall: empty `catch` around `close()` in a `finally` (the classic best-effort cleanup) is no longer reported. Seeded case `java-ignored-error__exception-handling__04` is excluded for this reason.
- Empty catches of `InterruptedException` are reported by both this check and `java-swallowed-interrupt`.
