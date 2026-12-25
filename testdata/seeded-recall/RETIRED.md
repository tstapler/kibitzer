# Retired and excluded cases

The protocol forbids editing a case after seeing a result. A case that turns out not to be a valid
instance of its smell is marked with an `excluded` reason in its case.json (it stays on disk and is
left out of the statistics). Reasons come from an analysis of each miss against Fowler's catalog and
the checker source; they are judgements, and a reviewer can reverse any of them.

| case | why excluded |
|---|---|
| `syntax-rules__consolidate-conditional__06` | nested-if merge is a different catalog entry (Collapse Nested Conditional), not Consolidate Conditional Expression |
| `sentinel-return-java__05` | null return from `read` is an expected absence, not a swallowed error |
| `sentinel-return-kotlin__05` | narrow catch on a nullable return type: absence is part of the contract |
| `sentinel-return-typescript__05` | narrow ENOENT catch that rethrows other errors: absence is the contract |
| `collapse-hierarchy__sensor-temp__06` | the subtype adds a unique method, so the hierarchy is not collapsible |
| `single-call-site-delegation__hash-delegate__03` | the delegate has two statements, so it is not a pure delegation |
| `parameter-object__page-clump__05-clean` | the 'refactored' twin still repeats an (org, page) parameter group in three functions: a real residual clump |
| `pull-up-constructor-body__* (12 dirs)` | not applicable to Go: documented that the checker never fires on Go |
| `java-error-context__exception-handling__03` (+ clean twin) | narrow rethrow ahead of a broader wrapping catch is the exempting idiom (7/7 and 15/15 false on cassandra and kafka), not lost context |
| `java-ignored-error__exception-handling__04` (+ clean twin) | empty catch around `close()` in a `finally` is best-effort cleanup during failure handling; kept excluded after the cleanup-call narrowing because `close()` is exactly what that narrowing still exempts (documented known limit) |
