# Smell injection: recall on real code

> Go results for `long-function`, `deep-nesting`, `long-parameter-list`, `flag-argument`, `extract-variable`, `decompose-conditional`, `consolidate-conditional` and `replace-magic-literal` were measured with those rules on. They are opt-in for Go as of 2026-12-26 and do not fire under the default config.

`scripts/inject-smells.py` measures a checker's recall on code that reviewers already accepted. It
takes real corpus files, inserts one smell into one function, and counts a **hit** when the target
rule reports a finding inside that function and the function had no such finding before. This
removes the one-author limit of [`seeded-recall-results.md`](seeded-recall-results.md) and cannot be
inflated by findings the checker already reports on the untouched file. It does not measure false
positives; corpus backtests do.

```
python3 -I scripts/inject-smells.py run --repos ~/code/github.com/etcd-io/etcd ... \
    --per-repo 40 --seed 1 --bin target/release/kibitzer --json out.json
python3 -I scripts/test_inject_smells.py
```

Scope: Go (default; `--lang python|typescript|javascript|java|kotlin` below), the `syntax-rules` checker (ten rules) plus four per-file `go-*` checkers (below), plus controls: `noop` (a trailing
comment on the function header; it must score 0 hits, and the run exits 2 if it does not). The
function is chosen at random per (seed, file, rule), so a run on a rule subset picks the same
functions as a full run. Exit code 2 also covers any checker error and a run that measured nothing.

## Run (binary built from 0.1.33, seed 1)

Five repos (etcd, kubernetes, helm, terraform, nomad), up to 40 files of 30-600 lines each, one
random applicable function per file and rule. Files with a `// Code generated ... DO NOT EDIT`
header are not sampled: the checker skips them for several rules, so they only produce false misses.
Two kinds of trial are left out of the recall denominator: `skipped` (no function the mutation fits;
12 per rule, 141 for the two return-based rules, which need a function without results) and
`saturated` (the chosen function already had the rule, so a gain cannot be seen). A second run was
byte-identical.

| mutation | hits | 95% Wilson | saturated |
|---|---|---|---|
| noop (control) | 0/188 | 0.00-0.02 | 0 |
| long-parameter-list | 188/188 | 0.98-1.00 | 0 |
| flag-argument | 185/185 | 0.98-1.00 | 3 |
| deep-nesting | 182/182 | 0.98-1.00 | 6 |
| long-function | 168/168 | 0.98-1.00 | 20 |
| unreachable-code | 59/59 | 0.94-1.00 | 0 |
| consolidate-conditional | 59/59 | 0.94-1.00 | 0 |
| decompose-conditional | 187/187 | 0.98-1.00 | 1 |
| replace-magic-literal | 185/185 | 0.98-1.00 | 3 |
| remove-control-flag | 188/188 | 0.98-1.00 | 0 |
| extract-variable | 188/188 | 0.98-1.00 | 0 |

### Go checkers (`go-*`), same repos, seed 1, 0.1.33 binary

Each trial runs one checker. Three of the four print `path:line: message` with no `[rule]`
(`go-type-switch-density` does print one); a finding counts for the checker's own name. A **hit
must sit on a line that carries the token `kibitzerInjected`**: the line that defines the smell
(not every inserted line, e.g. a closing `}` has none). A file that already contains the token is
skipped. A finding the mutation merely unmasks elsewhere in the function does not count, and
saturation does not apply to these rules. `go-blank-imports` is file-level: the import is added after the `package`
line.

| mutation | hits | 95% Wilson |
|---|---|---|
| go-ignored-error (`v, _ := lookup(1)`) | 188/188 | 0.98-1.00 |
| go-error-context (two `%w` wraps + `if e != nil { return e }`) | 188/188 | 0.98-1.00 |
| go-type-switch-density (5-case `switch x.(type)`) | 188/188 | 0.98-1.00 |
| go-blank-imports (`import _ "net/http/pprof"`, no comment) | 188/188 | 0.98-1.00 |
| control: `_, e := lookup(1)` (blank in the first slot) | 0/188 | 0.00-0.02 |
| control: wrapped return, convention established | 0/188 | 0.00-0.02 |
| control: 3-case type switch (threshold is 4) | 0/188 | 0.00-0.02 |
| control: blank import with a trailing comment | 0/188 | 0.00-0.02 |

The controls are near misses that must score 0 hits; the run exits 2 if any control or `noop` hits.
`noop` itself only exercises `syntax-rules` (0/188). The 12 skipped per rule are files without a
single-line function header, including for the file-level `go-blank-imports`, which does not need one.

**What changed during review.** (1) The first judge counted any new finding of the rule inside the
function. A fresh reviewer showed that a mutation with two `%w` wraps and no bare passthrough still
scored 15 hits, because opening the checker's gate unmasked passthroughs already in the function.
Hits are now tied to the inserted line. The first version's 184/180/187/188 matched on the inserted
line anyway, so the table did not change in substance. (2) The first `go-error-context` mutation added
one wrap and scored 143/180 (79%): all 37 misses were the checker's own gate, which stays silent
unless a file has two `%w` sites or no more bare returns than wraps
(`wrapping_convention_established`, `src/checkers/go_error_context.rs`). The mutation was changed
after seeing that. The 100% is therefore for passthrough detection **once the gate is open**; it
says nothing about how often the gate is open, which was 80% of these trials without the change. The
mutations run in a directory with no `go.mod`, and `go-ignored-error` uses a bare-identifier callee,
so its callee-resolution suppression is not exercised.

`unreferenced-private-symbol` is not in this slice: it needs the whole-repo model
(`src/unreferenced_symbols.rs`), not a per-file `check native` run.

The two return-based rows are measured only on files that have a function without results, so they
are not comparable to the other rows. 100% is a ceiling for blatant injections, not a recall estimate
for organic smells: see the limits.

## Python and TypeScript (`--lang python|typescript`)

`syntax-rules-python` and `syntax-rules-typescript`, seed 1, 0.1.33 binary, up to 60 files per repo
of 30-600 lines. Python: django and home-assistant/core. TypeScript: vscode, angular, grafana and
deno. Language support is in `scripts/inject-langs.py`.

```
python3 -I scripts/inject-smells.py run --lang python --repos ~/code/github.com/django/django \
    ~/code/github.com/home-assistant/core --per-repo 60 --bin target/release/kibitzer
```

Only the rules that apply: `consolidate-conditional` and `remove-control-flag` are Go-only. Each
mutation is a self-contained block inserted before the function's first statement (after a Python
docstring), so a hit's span is the function. Every rule in the table also has a **near-miss control**
that must score 0 hits. Parameter and length controls are sized per function: five parameters in
total (the rule fires on six), or padded to exactly 40 lines from the `def`/`function` line to the
closing line. That is one under the firing size in TypeScript (41 fires); in Python the checker counts
body lines without the `def` line, so the control is two under (42 total lines fires). A function
already at or past the size is declined for the control.

| mutation | Python hits | TypeScript hits |
|---|---|---|
| noop (control) | 0/97 | 0/137 |
| long-parameter-list | 96/96 | 137/137 |
| flag-argument | 97/97 | 137/137 |
| deep-nesting | 96/96 | 130/130 |
| long-function | 91/91 | 125/125 |
| unreachable-code | 97/97 | 137/137 |
| replace-magic-literal | 93/93 | 132/132 |
| decompose-conditional | 97/97 | 137/137 |
| extract-variable | 97/97 | 137/137 |
| control: flag only forwarded, not branched on | 0/96 | 0/135 |
| control: exactly five parameters | 0/96 | 0/137 |
| control: padded to exactly 40 lines | 0/95 | 0/130 |
| control: 3 nested `if`s | 0/95 | 0/128 |
| control: `return` inside an `if`, then a statement | 0/97 | 0/137 |
| control: a literal twice | 0/93 | 0/134 |
| control: 4 logical operators | 0/97 | 0/136 |
| control: three nested calls (the rule fires at five levels) | 0/97 | 0/137 |

Wilson 95% lower bounds are 0.96 (Python) and 0.97 (TypeScript). 100% is a ceiling for blatant
injections, as above. Skipped (no applicable function): 23 trials in Python and 81 in TypeScript,
plus 22 sampled TypeScript files whose original did not pass `tsc` as valid syntax. Zero checker
errors. The full TypeScript table is a single 15-minute run; a smaller TypeScript run (two repos, 20
files each) agreed with it.

How candidates are found, and what that excludes:

- **Python** uses `ast`: module-level functions and class methods whose `def` header is one line,
  that have a body statement on a later line, and have no `*` in the header (so no `*args`/`**kwargs`,
  and also no default such as `a=2*3`). Test files
  (`test_*`, `*_test.py`, `conftest.py`, `tests/`), `migrations/` and generated files are left out.
  Validity is `ast.parse`.
- **TypeScript** has no parser available to a script (TypeScript 7's `tsc` has no JS API), so
  functions and methods are found by a regex on one-line headers whose closing brace sits alone at the
  header's indentation. Arrow functions, multi-line headers, getters/setters, overloads and
  object-literal methods are not targeted; in a probe of 40 sampled vscode and angular files, 18 had no
  targetable function, which is most of the skips. Validity is "`tsc --noEmit` reports no TS1xxx
  (syntactic) diagnostic", so a mutation that is only a type error is still accepted; a `tsc` that
  fails (TS5xxx/TS6xxx option errors, an odd exit code, a timeout) stops the run instead of reading as
  "no errors". `.d.ts`,
  `.test.ts`, `.spec.ts`, `__tests__/` and generated files are left out.

A control caught a wrong assumption: the first `control-deep-nesting` used four nested `if`s and
scored 95 hits, because `deep-nesting` counts the function body as a level (four nested `if`s
report "5 levels deep"). Three is the near miss. `docs/syntax-rules.md` says "> 4 levels" without
saying the body counts, which reads as five nested constructs.

No Python or TypeScript mutation was rewritten after a miss; the one control that was changed
(deep-nesting) is the case above. Nothing here shows how the checkers behave on organic smells.

Limits specific to these languages: "valid" means the file still parses, not that it still means the
same thing. A mutation can in principle add a duplicate parameter (Python's `ast.parse` and `tsc`'s
TS1xxx set both accept it); the mutations skip functions that already have a `verbose` or `extraN`
parameter to avoid the cases that can occur. `RealBinaryLanguageTests` run each mutation and
control against the real binary on small samples (a decorated, documented Python function and a
generic TypeScript method among them), not on corpus code. These tests are run by hand: no CI job
runs any `scripts/test_*.py` file.

## JavaScript, Java and Kotlin (`--lang javascript|java|kotlin`)

`syntax-rules-javascript`, `-java` and `-kotlin`; language support is in `scripts/inject-langs-cfamily.py`.
Same method as Python and TypeScript: a regex finds one-line function headers whose closing brace sits
alone at the header's indentation, a mutation is a self-contained block inserted before the first body
statement, and every rule in the table has a near-miss control that must score 0 hits. Validity is
"still parses": `node --check`, `javac` stopped after parsing, and `kotlinc` with no `syntax error`
diagnostic (a corpus file's unresolved references are not syntax errors). A tool that fails in any other
way stops the run, as `tsc` does. `kotlinc` costs about 2 s a call, so keep `--per-repo` small for Kotlin.

```
python3 -I scripts/inject-smells.py run --lang java --repos ~/code/github.com/apache/cassandra \
    ~/code/github.com/spring-projects/spring-framework --per-repo 25 --bin target/release/kibitzer
```

Two Java findings from the first runs: the discovery regex backtracked exponentially on some headers (a run spent 77 CPU minutes on one file, fixed by requiring a single space between return-type tokens), and a constructor matched as a method whose return type is its modifier (`public Foo(int a) {`), where `long-parameter-list` never fires, so 3 of 21 early trials missed; constructors are now skipped. `cassandra` puts `{` on its own line, so almost every function is skipped there (25 of 25 files in the first run); the Java rows are effectively `spring-framework`.

A hit is a new finding of the target rule anywhere in the function's window (header or first annotation line to the end of the grown body), not strictly on the mutation line; a finding of that rule already present before the mutation makes the trial saturated, not a hit. The `noop` control appends `// kibitzer-inject-noop` to the function header, so it is behaviourally, not byte-for-byte, a no-op. Discovery ignores lines over 400 characters (regex backtracking bound).

A checker reports a function with annotations (`@Override`, `@OptIn(...)`) at its first annotation line, so
the hit window starts there, not at the `fun`/method header. The first Kotlin run judged from the header and
missed 7 of 9 long-parameter-list, 1 of 9 deep-nesting and 2 of 9 long-function hits for that reason; those
numbers are retracted and the table below is the rerun.

Results (2026-12-26, `fcc1d13` release build, seed 1, whole-function windows, controls must be 0):

| Language | Repos | Trials per rule | Mutations | Controls | noop |
|---|---|---|---|---|---|
| JavaScript | `denoland/deno`, `microsoft/vscode` | 30 per repo | all seven rules 100% (35 to 39 judged each, Wilson 95% lower bound 0.90 to 0.91) | 0/38 to 0/39 each | 0/39 |
| Kotlin | `ktorio/ktor`, `android/nowinandroid` | 12 per repo | all eight rules 100% (11 to 13 judged each, lower bound 0.74 to 0.77) | 0/12 to 0/13 each | 0/13 |
| Java | `spring-projects/spring-framework`, `apache/cassandra` | 40 per repo | all eight rules 100% (31 to 32 judged each, lower bound 0.89) | 0/31 to 0/32 each | 0/32 |

The numbers are small for Kotlin (about 2 s per `kotlinc` call and the machine at load 60 to 140), so the
interval is wide; the claim is "no miss seen", not "at least 95%".

Rules: the eight core rules and their controls, as for TypeScript. `flag-argument` is not in the
JavaScript catalog (`docs/syntax-rules.md`: a no-op on untyped parameters). The two Tier 1 conditional
smells, `consolidate-conditional` and `remove-control-flag` (plan T1.5), are in all three catalogs with
their controls but are **pending**: `syntax-rules` implements them for Go only, so they are left out of
the default rule set and score 0 hits until a language's check lands. Select them with `--rules`; when a
language's check lands, move its rules out of `PENDING` in `inject-langs-cfamily.py` and drop them from
`RealBinaryCFamilyTests.test_the_pending_rules_are_not_implemented_yet_outside_go`. Their shapes are
copied from the Go mutations and have not been run against any non-Go checker.

Per-checker Tier 1 families (`split-loop`, `bulk-fetch-linear-scan`, `primitive-obsession`,
`test-no-assertion`) have no mutations yet: none of them is registered for these languages, so a mutation
could not be tested. Add one in each port's PR (plan T1.1c to T1.4b) next to its checker, using the
`MARKER` approach of the `go-*` rules.

## What changed during review

Two review rounds changed the first version of this harness, and the first version's numbers should
not be quoted.

- It reported 0/188 on `replace-magic-literal`, `remove-control-flag` and `extract-variable`, and this
  page called that a likely checker gap. The mutations could not trigger those rules as
  `docs/syntax-rules.md` defines them (three different literals instead of one repeated three times; a
  flag read inside the loop body; a flat expression instead of a deeply nested condition). That claim
  is retracted. The three mutations were rewritten after the zeros were seen, so they are not blind in
  the sense of the original protocol; they were fixed against the rule definitions, not tuned until
  they fired.
- After that fix the same rules, plus `consolidate-conditional` and `decompose-conditional`, still
  showed about 90%. Every one of those misses was in a generated file, which the checker skips by
  design. Generated files are no longer sampled.
- It scored a trial a miss when the function already carried the rule (understating `long-function`),
  and its no-op control added a line, which two functions sitting exactly at the `long-function`
  threshold turned into a false hit.

## Limits

- **Crude mutations.** They add a smell without making the surrounding code coherent (dummy `_ = N`
  statements, undefined callees). A hit shows the checker sees that shape; a miss would need
  checking against the rule definition before it is read as a checker gap.
- **Blatant smells.** Synthetic injections are the easy case; the seeded suite's `subtle` tier
  recalls far less. Do not read 100% as recall on organic smells.
- **Rules that read several functions** (duplication, feature envy, hierarchy checks) cannot be
  injected this way.
- **Header coverage.** Only single-line function headers without func-typed or variadic parameters
  are mutated; generics-heavy and multi-line headers are never targeted.
- **Default config only.** The checker runs on a copy named `code.go` in a temp directory, so a
  repo's `.kibitzer/inspect.json` thresholds and overrides do not apply.
- **Go, Python, TypeScript, JavaScript, Java and Kotlin only, per-file checkers.** Go also has four `go-*` checkers; Rust, Bash and the architecture (whole-repo) checkers are not covered. Every language except Go covers `syntax-rules` only.
- **Blind-authoring is an assertion.** The mutations were written from catalog descriptions, not
  from checker thresholds; nothing in the repository history can show that.

### Near misses pinned against the real binary

The run above only uses one near miss per checker. `RealBinaryTests` in `scripts/test_inject_smells.py`
(skipped without a kibitzer binary; uses `KIBITZER_BIN`, else `kibitzer` on PATH of any version, else `target/debug/kibitzer`; a `KIBITZER_BIN` that does not exist is an error) also checks, on a small file, that each
mutation hits and each control misses, and that these stay silent: `v, _ := m[k]` (comma-ok),
a type switch with three cases plus `default:`, an error reassigned with `%w` before the bare
return, and a single `%w` wrap beside several bare returns. Not covered: a callee that resolves to a
non-error return, and a blank import justified by a block comment above it.
