# test-no-assertion: per-language promotion evidence (2026-12-25)

Since 2026-12-30 one Go subset, `empty-stub`, is on by default ([evidence](test-effectiveness.md#empty-stub-on-by-default)); the decision below is about the full checks.

Decision: **all four arms (`-go`, `-python`, `-kotlin`, `-rust`) stay opt-in.** The first pass of this evidence put Go over the
rule, and the owner then ruled that deliberate no-panic, hang or race smoke tests are legitimate tests, not true positives for the
default-on bar. A blind relabel under that ruling, relayed by the coordinator session (33 Go findings: 8 true positives, 1 false positive,
24 `needs_discussion`; 76% false with `needs_discussion` counted false, Wilson 95% upper bound 87.2%; the files were not given to this
author), fails rule 3, so Go is not promoted. The Go numbers below are the first-pass numbers under the original rubric, which counted
smoke tests as true positives; they are kept as the evidence trail, not as a promotion case.

## The rule, and what gate G1 was

Each language is judged alone. A check goes default-on only if all four hold:

1. hand-built positive and negative examples behave;
2. every corpus finding is triaged and labeled;
3. the Wilson 95% upper bound of the false-positive rate is at most 40%;
4. a fresh, independent labeler, which never sees the author's labels, confirms the labels (the owner's own spot-check does not count).

The 30-finding minimum is waived. **Gate G1** was the gate named in
[ADR-004](../project_plans/test-effectiveness-critique/decisions/ADR-004-static-check-scope-and-promotion-bar.md)
(step 4: register the rules but "do not chain into `default_checks()` until the owner accepts per-rule triaged precision at gate G1").
Its draft ([G1-decision.DRAFT.md](../project_plans/test-effectiveness-critique/decisions/G1-decision.DRAFT.md)) also wanted a
G0 H4 floor, a latency budget commit and a hook per-file cap. Per the owner's interview answer ("Evidence rule per language. Drop gate G1"),
G1 is dropped; the per-language rule above replaces it. The hook cap (`config::test_quality_hook_cap`) stays unset.

## Method

- Build under test: this PR merged with `origin/master` 031e7c3. "Baseline" below is a release build of a7c8705 (master when the measurements started); the head Go findings were re-collected after merging 031e7c3.
- Findings: `kibitzer check native test-no-assertion-<lang> <file>` over every `*_test.go` / `*.py` / `*.kt` / `*.rs` file of each repo
  (the collector script is not committed; the command is the one in `docs/backtest-repos.md`). `.venv/` inside the servo clone is excluded.
- Corpus repos are the ones in `docs/backtest-repos.md` for the language, plus extra repos where the documented corpus is thin or the rule had
  been tuned on it (tuned: kubernetes and stapler-squad for Go; nowinandroid for Kotlin):
  Kotlin `ktorio/ktor`; held-out Go `gohugoio/hugo`, `etcd-io/etcd`, `prometheus/prometheus`, `caddyserver/caddy`, `hashicorp/terraform`;
  held-out Python `django/django`, `home-assistant/core` (a seeded sample of 20 findings each, seed 42 over the sorted finding list, via Python `random.Random(42).shuffle`).
- Labels: the author-side verdict is the stored triage where it was still valid for the same repo commit, otherwise a labeling agent given
  only the rubric and the source. The independent verdict is from separate fresh agents (never shown the author labels, any triage, the
  checker source or these docs; they label from the corpus source only). Disagreements were reconciled by the author reading the source.
  The labelers are the same model family as the author, which is a limit of this evidence.
- Rubric (written before labeling): a finding is a **true positive** if nothing in the test can fail it except a crash, panic or timeout,
  after following helpers into other files, parent classes, macros and library test-support code. An empty stub, a discarded result and a
  "does not panic" smoke test are all true positives (the checker's claim is accurate; whether the test is worthless is not the question).
  It is a **false positive** if an oracle exists that the checker missed, or the function is not a runnable test. `needs_discussion` counts
  as a false positive in every rate below.
- Records: `docs/backtest-triage/<repo-slug>/test-no-assertion-<lang>.jsonl`. Each record keeps `verdict` (final), `author_verdict`,
  `independent_verdict` and both notes. Rates below are recounted from those files.

## Results

| Language | Corpus | n | TP | FP | needs_discussion | FP rate | Wilson 95% upper | Independent labeler | Decision |
|---|---|---|---|---|---|---|---|---|---|
| Go | kubernetes 26, stapler-squad 33 | 59 | 58 | 0 | 1 | 1.7% | 9.0% | agreed on 58 of 59 | |
| Go, held out | hugo 7, etcd 8, prometheus 2, caddy 2, terraform 8 | 27 | 23 | 4 | 0 | 14.8% | 32.5% | sole labeler | |
| **Go pooled, original rubric** | 7 repos | 86 | 81 | 4 | 1 | 5.8% | 12.9% | | **opt-in** (owner ruling above) |
| Python | servo 29, cassandra 19 | 48 | 36 | 12 | 0 | 25.0% | 38.8% | agreed on 48 of 48 | opt-in (see below) |
| Python, held-out sample | django 20, home-assistant 20 | 40 | 13 | 27 | 0 | 67.5% | 79.9% | sole labeler | |
| Python pooled | 4 repos | 88 | 49 | 39 | 0 | 44.3% | 54.7% | | **opt-in** |
| Kotlin | nowinandroid 1, ktor 151 | 152 | 74 | 75 | 3 | 51.3% | 59.1% | agreed on 149 of 152 (ktor); nowinandroid disputed | **opt-in** |
| Rust | ripgrep 5, servo 19, deno 229 | 253 | 57 | 191 | 5 | 77.5% | 82.2% | agreed on 243 of 253 | **opt-in** |

### Go: passed under the original rubric, not promoted after the owner's ruling

- Rule 1: `GO_CASES` fixtures in `src/checkers/test_quality_tests.rs` and the new blank-typed-var test (positives and negatives) pass.
- Rule 2: every finding of both corpora and the held-out repos is labeled (86 records).
- Rule 3 under the original rubric (smoke tests are true positives): pooled 5 of 86 (4 terraform false positives and the single `needs_discussion`), Wilson upper bound 12.9%; the documented corpus alone is 1 of 59, 9.0%. Under the owner's ruling this fails (see the top of this page).
- Rule 4: the independent labelers returned 31 + 32 true positives and 1 false positive on the pre-fix kubernetes and stapler-squad findings.
  The one disagreement is `kubernetes` `TestTimeout` (`test/utils/ktesting/examples/without_ktesting/example_test.go`), a deliberately failing
  demo behind `//go:build example`; kept as `needs_discussion`.
- **A fix came out of the held-out run.** Before the fix, terraform's `Test*_impl` tests (a body of only `var _ Iface = new(T)`) were
  flagged: 42 of the 65 held-out findings (and 5 of the 38 stapler-squad ones). The independent labelers split on them (they fail the build if
  the interface breaks, so they are a compile-time oracle). The checker now counts a blank-named typed `var _ T = ...` as an assertion
  (`COMPILE_TIME_CHECK` in `src/checkers/test_no_assertion.rs`), and only when the value cannot run user code: `new(T)`, `(*T)(nil)`,
  `&T{}`, `T{}`, `nil`. `var _ Iface = New()` and an untyped `var _ = f()` call a function at run time and are still flagged. Effect measured
  against the baseline build, same repos and commits: kubernetes 26 to 26, caddy 2 to 2, etcd 8 to 8, hugo 7 to 7, prometheus 2 to 2,
  terraform 46 to 8 (38 removed), stapler-squad 38 to 33 (5 removed); no finding was added. The 4 terraform findings that remain are
  `Test*_impl` tests with a call on the right, or in a file that has a parameter named `new` (`internal/terraform/hook_test.go`); the independent labelers called them false positives and they are recorded as such.
- Spot read by the author: 4 of the 23 held-out true positives (etcd empty stub, etcd discarded result, hugo smoke test, prometheus race test) confirmed from source.
- Limits: the documented Go corpus was tuned against, so its 0 false positives are post-fix. Held-out evidence is 27 findings in 5 repos, and
  small repos contribute 2 to 8 findings each. Earlier same-family held-out rounds are in `docs/backtest-triage/oracle-tagger/` and
  `project_plans/test-effectiveness-critique/decisions/G1-decision.DRAFT.md`.

### Python: fails rule 3 once held-out data is added

The documented corpus alone is 12 of 48 with an upper bound of 38.8%, which clears 40%. The held-out sample (seeded, drawn after seeing the
bound was close) is 27 of 40 false positives, and the pooled bound is 54.7%. Causes (final FP, independent cause tag): cross-file assertion helpers 26
(home-assistant fixtures and mqtt helpers, servo's inherited `self.run_wrapper_test`), django's `check_html` base-class helper 8, Playwright `expect` 2,
a deprecated-constant helper 2, not a test 1. The root cause is shared with `docs/backtest-triage/apache-cassandra/SUMMARY-test-no-assertion-python.md`:
helpers defined in another file or base class are unresolved. Stays opt-in until cross-file helper resolution exists.

### Kotlin: fails rule 3

ktor is 75 false positives and 2 `needs_discussion` of 151. Causes (independent cause tags over its 78 non-TP labels): assertion helpers in another file or a parent test base 61, same-file
helper not followed 7, other 10. nowinandroid contributes one finding (a Compose `performScrollToNode`, a weak implicit oracle).
Stays opt-in.

### Rust: fails rule 3

The two previously triaged repos were 5 and 19 findings (ripgrep, servo). deno adds 229 findings, 186 false positives and 4 `needs_discussion` after reconciliation. The independent labeler's 183 non-TP deno labels
by cause tag: pty `console.expect*` matchers 100, embedded JS that throws on mismatch (`execute_script`, `run_test2`) 71, same-file generic helpers 4, other 8.
The prior record (`docs/test-no-assertion-rust-false-positives.md`) claimed 23 true positives of 24; the independent labeler found the
labels wrong for ripgrep `queries` (a local `t!` macro expanding to `assert_eq!`), servo `c_api_tests` and `c_integration_tests` (assertions in `tests/capi/lib.rs`),
and servo `compile_test` (`compiletest::run_tests`). Reconciled: ripgrep 1 of 5 and servo 5 of 19 are false positives or `needs_discussion`.
Stays opt-in.

## Disagreements and their reconciliation

Of the 512 triage records that carry both an author and an independent verdict, 14 differ and 498 agree (`jq` over `docs/backtest-triage/*/test-no-assertion-*.jsonl`: 579 records, 67 of them from the held-out Go and Python samples that have only the independent verdict). The author read the source for each disagreement:

| Finding | Author | Independent | Final |
|---|---|---|---|
| ripgrep `literal.rs:895` queries | TP (stale triage) | FP (macro `t!` is `assert_eq!`) | FP |
| servo `tests/capi/tests/c_api_tests.rs:6`, `c_integration_tests.rs:6` | TP (stale triage) | FP (assert in `lib.rs`) | FP |
| servo `compile_test.rs:45` | TP (stale triage) | FP (`compiletest::run_tests`) | FP |
| servo `hyper_serde/tests/supported.rs:28` | TP | FP (trait-bound compile check) | needs_discussion |
| deno `ops.rs:2042` test_external | FP | TP | FP (`op_external_process` does `assert_eq!`) |
| deno `desktop.rs:6389`, `modules/tests.rs:2128`, `misc.rs:850`, `http_h1/conn.rs:2333` | mixed | mixed | needs_discussion |
| kubernetes `example_test.go:30` TestTimeout | TP | FP (build tag) | needs_discussion |
| nowinandroid `TopicScreenTest.kt:121`, ktor `LoggingTest.kt:399`, `BaseTestTest.kt:38` | mixed | mixed | needs_discussion |

## Reproducing

```sh
find ~/code/github.com/hashicorp/terraform -name '*.go' -not -path '*/.git/*' -print0 \
  | xargs -0 -n1 -P8 kibitzer check native test-no-assertion-go
python3 -c 'from math import sqrt; k,n=5,86; p=k/n; z=1.96; d=1+z*z/n; c=p+z*z/(2*n); h=z*sqrt(p*(1-p)/n+z*z/(4*n*n)); print((c-h)/d,(c+h)/d)'
```

Enable an arm with `kibitzer check enable test-no-assertion-rust`, or add its entry to `checks` in `.kibitzer/inspect.json`
(`kibitzer check enable` writes Rust entries only). `assertion_helpers` names project-specific helpers the checker cannot see.
False-positive classes for the Go, Python and Kotlin arms: [test-no-assertion-false-positives.md](test-no-assertion-false-positives.md).
