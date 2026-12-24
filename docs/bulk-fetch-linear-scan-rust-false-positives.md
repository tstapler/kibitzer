# bulk-fetch-linear-scan-rust: backtest and known false positives

On by default (v0.1.34), advisory, `**/*.rs`, the Rust sibling of `go-bulk-fetch-linear-scan`. Flags a
`list*`/`get_all*`/`find_all*`/`fetch_all*`/`load_all*` result searched with `.find`/`.position`,
or a `for` loop that returns or breaks, on `element.key == function_parameter`. Skipped: test
code and generated files. Name-based, so it cannot tell whether a keyed lookup exists.

## Turn it off

`kibitzer check disable bulk-fetch-linear-scan-rust`, or a `!glob` in a `.kibitzer/inspect.json`
`scope` override (see `suppressing-checks.md`).

## Promotion to default (owner approval 2026-12-24)

Rule: the ADR-006 30-finding bar is waived because public corpora have been through review, so a
low count is not evidence against a check. Promote iff hand-built examples behave, every corpus
finding is triaged, and the false-positive rate is not shown to be bad.

### 1. Hand-built examples (run with `kibitzer check native bulk-fetch-linear-scan-rust`)

Fires (4 of 4): `let users = repo.list_users().unwrap(); users.into_iter().find(|u| u.id == id)`;
`get_all_orders().await?` then a `for` that returns on `o.reference == order_ref`;
`db.fetch_all_items().iter().position(|i| i.name == name)`; a `&self` method doing
`self.store.load_all()` then `.find(|a| a.email == email)`.

Silent (6 files, 12 shapes): `HashMap::get` and `repo.get_user(id)`; `listen()` (prefix `list` must
be followed by `_` or end); `.find` on a predicate that is not a parameter (`i.active`, `!=`,
`i.size > limit`); `.filter(..).count()`/`.collect()`; `.any`; a `for` that visits every match
without returning; a comparison against a non-parameter local; slices passed as parameters
(`args.iter().find(..)`); `#[cfg(test)]` modules and `tests/` paths; a `macro_rules!` body.

Known false-positive shapes found by trying to break it (3 of 3 hand-built, all name-based, none
fixed): a `list()` or `list_entries()` accessor that returns an in-memory slice or collected map
values (`self.list().iter().find(|i| i.name == name)`), and a `list_options()` over a small static
table. The check cannot see that no keyed query exists. This is the same documented limit as before;
the advisory message tells the reader to "query by that key", which is a no-op when there is none.

### 2. Corpus run (2026-12-24, debug build of this branch)

`git ls-files '*.rs'` (minus `vendor/`, `third_party/`, `target/`), each file through
`kibitzer check native bulk-fetch-linear-scan-rust`. Commits: ripgrep `3fce3b5`, deno `60e01b1`,
servo `7821ec2dd` (unchanged since the 2026-12-22 run), kibitzer `9608f23`.

| repo | files | findings |
|---|---|---|
| ripgrep | 110 | 0 |
| deno | 1052 | 0 |
| servo | 1650 | 1 |
| kibitzer | 305 | 0 |
| tstapler/dunnage, disk-cleanup-cargo, zerobrew, tymux, stapler-mcp | 412 + 405 + 78 + 78 + 70 | 0 |
| total | 4,160 | 1 |

The one finding (servo `components/webdriver_server/lib.rs:1346`, `handle_switch_to_window`):
`self.get_all_webview_ids().into_iter().find(|id| id.to_string() == parameters.handle)`. The shape
is the defect shape, but judged a false positive in practice (my judgment, so not independent): the
set is the embedder's open webviews (a handful), the WebDriver handle is the stringified id so
there is no keyed query to call, and the list comes over IPC regardless. **0 true / 1 false.** The
shape is real but low impact; the finding is advisory and suppressible with `kibitzer:ignore`.

### 3. False-positive rate

1 finding in 4,160 files, 1 false in practice, about one advisory per 4,000 files. With one sample
the rate is unmeasured rather than shown bad; the check is quiet enough that the cost of a
false positive is one suppressible line. Transcript replay (below) found nothing.

Decision: promote. Rows moved to `Supported` in `rust-parity.md`.

## Known limits

- A fetch under another name (`all()`, `users()`) is not seen.
- A scan in a different function from the fetch is not seen.

## Transcript replay (2026-12-22)

`kibitzer check backtest bulk-fetch-linear-scan-rust --only-new`: 169 reconstructed snapshots, no findings.
