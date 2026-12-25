# `java-error-context`: backtest and known false positives

Default-on, advisory, `**/*.java`. Flags `catch (X e) { throw e; }` in a file that elsewhere wraps with `throw new Y("msg", e)`.

## Method

Corpus: `apache/cassandra` (3,407 non-test `.java` files, from `~/code/github.com/apache/cassandra`) and `apache/kafka` (3,844 non-test `.java` files, shallow clone of trunk, 2026-12-24). Test directories are excluded. Every file ran through `kibitzer check native <check> <file>`, once with the pre-change build and once with this change. Sweep helper and lists are scratch files, not committed. Transcript replay (`kibitzer check backtest <check> --only-new`) scanned 1,906 local transcripts and reconstructed 0 Java snapshots, so it exercised nothing for these checks.

Labels are by the check's author (not an independent judge). ADR-006 and the owner's ruling still require a fresh independent labeler before the default-on status is final; that pass is owed.

## Results

| Build | cassandra | kafka | total |
|---|---|---|---|
| before | 7 | 15 | 22 |
| after | 0 | 0 | 0 |

All 22 before-findings were the same idiom: `catch (Narrow e) { throw e; } catch (Exception e) { throw new W("..", e); }`. A sibling catch does not see what another catch throws, so the narrow rethrow is how the author exempts `Narrow` from the wrapping below it. 22 of 22 false (author-labeled; Wilson 95% interval for the false rate 85%-100%).

## Fixes

- A bare rethrow followed by a later `catch` of the same `try` that has a non-empty body is skipped. A later catch with an empty body just swallows, so it does not explain the rethrow and the check fires. Recount on `apache/cassandra` at `c103032`: 0 findings. A stricter rule (only a later `throw new ..` exempts) brought 4 findings back (`DatabaseDescriptor.java:1871`, `AsyncProfilerService.java:247,294`, `LocalLog.java:571`); all 4 were read and are the narrow-then-log idiom, so the stricter rule was not kept.
- The wrapping-convention test now accepts a concatenated or `String.format(..)` message, not only a literal. The old test missed `throw new X("read " + path, e)`, so the check was silent in files that clearly wrap (seeded recall 0/5 before, 5/5 after, with case 03 retired; the earlier 0/6 to 5/6 counted case 03, which now sits in `RETIRED.md`).

## Known limits

- After the fix the check finds nothing on 7,251 corpus files, so there is no corpus true positive to show and no false-positive rate to bound. It stays default-on because it is now silent where it was wrong; this is a retention call, not a demonstrated-precision call.
- Recall loss: a real lost-context rethrow that happens to precede another catch is no longer reported. Seeded case `java-error-context__exception-handling__03` is excluded for this reason (`testdata/seeded-recall/RETIRED.md`).

## Independent labeling (apache/cassandra, PR head d590a22)

An independent labeler ran the post-fix build on `apache/cassandra` and got 0 findings, so there was no sample to label. It stays default-on.
