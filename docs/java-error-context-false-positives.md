# `java-error-context`: backtest and known false positives

Default-on, advisory, `**/*.java`. Flags `catch (X e) { throw e; }` in a file that elsewhere wraps with `throw new Y("msg", e)`.

## Method

Corpus: `apache/cassandra` (3,407 non-test `.java` files, from `~/code/github.com/apache/cassandra`) and `apache/kafka` (3,844 non-test `.java` files, shallow clone of trunk, 2026-12-24). Test directories are excluded. Every file ran through `kibitzer check native <check> <file>`, once with the pre-change build and once with this change. Sweep helper and lists are scratch files, not committed. Transcript replay (`kibitzer check backtest <check> --only-new`) scanned 1,906 local transcripts and reconstructed 0 Java snapshots, so it exercised nothing for these checks.

Labels in the Results section are by the check's author. Two independent reviewers then ran the post-fix build (see the last section); no independent labeler has a sample to label for this check, because it finds nothing on the corpus.

## Results

| Build | cassandra | kafka | total |
|---|---|---|---|
| before | 7 | 15 | 22 |
| after | 0 | 0 | 0 |

A later independent review re-ran kafka trunk `7e1a42e` (3,956 `.java` files) and found 16 findings on the base build and 1 on the first post-fix build. The 1 was `ConnectorConfig.java:657`, a false positive fixed below. Current head: cassandra `c103032` 0, kafka `7e1a42e` 16 on base, 0 now (commands: `kibitzer check native java-error-context <file>` over each file list).

All 22 before-findings were the same idiom: `catch (Narrow e) { throw e; } catch (Exception e) { throw new W("..", e); }`. A sibling catch does not see what another catch throws, so the narrow rethrow is how the author exempts `Narrow` from the wrapping below it. 22 of 22 false (author-labeled; Wilson 95% interval for the false rate 85%-100%).

## Fixes

- A bare rethrow followed by a later `catch` of the same `try` whose body is not completely empty is skipped (a statement or a comment such as `// ignore and use the default`). A comment-only later catch is the same keep-it-out-of-the-catch-all idiom (`ConnectorConfig.java:657`). Only a literally empty `catch (Exception e) { }` leaves the rethrow unexplained and fires.
- The wrapping-convention test is stricter: a `throw new XException(<message>, .., c)` must sit inside a `catch` whose own variable `c` is passed as the cause, with a string literal, concatenation or `String.format(..)` as the message. `throw new ConfigException(name, value, "Duplicate alias provided.")` and `throw new X(key.name(), value)` no longer make a file count as wrapping. Recount on `apache/cassandra` at `c103032`: 0 findings. A stricter rule (only a later `throw new ..` exempts) would bring 4 findings back (`DatabaseDescriptor.java:1871`, `AsyncProfilerService.java:247,294`, `LocalLog.java:571`); all 4 were read and are the narrow-then-log idiom, so the stricter rule was not kept.
- The wrapping-convention test now accepts a concatenated or `String.format(..)` message, not only a literal. The old test missed `throw new X("read " + path, e)`, so the check was silent in files that clearly wrap (seeded recall 0/5 before, 5/5 after, with case 03 retired; the earlier 0/6 to 5/6 counted case 03, which now sits in `RETIRED.md`).

## Known limits

- After the fix the check finds nothing on 7,251 corpus files (cassandra and kafka), so there is no corpus true positive to show and no false-positive rate to bound. It stays default-on because it is now silent where it was wrong; this is a retention call, not a demonstrated-precision call.
- Recall loss: a real lost-context rethrow that happens to precede another catch is no longer reported. Seeded case `java-error-context__exception-handling__03` is excluded for this reason (`testdata/seeded-recall/RETIRED.md`).

## Independent labeling (apache/cassandra, PR head d590a22)

An independent labeler ran the post-fix build on `apache/cassandra` and got 0 findings, so there was no sample to label. A second independent reviewer (PR head 278e258) found the one kafka false positive above, since fixed. It stays default-on; as noted under Known limits, that is a retention call, not a demonstrated-precision call.
