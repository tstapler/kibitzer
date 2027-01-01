# Native syntax rule catalog

`kibitzer check native <checker-name> <file>` runs a catalog of purely
syntactic, tree-sitter-based code-smell rules in a single parse pass
(`src/rules.rs`). Each finding is prefixed `[rule-id]` so output stays
greppable per-rule even though all rules run together.

The catalog is language-parameterized: one `SyntaxRulesChecker` instance is
registered per supported language, each under its own checker name (`lookup()`
matches on exact name, so each needs a distinct one — see `src/checker.rs`'s
`registry()`):

| Language   | Checker name                  | File globs                              |
|------------|--------------------------------|------------------------------------------|
| Go         | `syntax-rules`                 | `**/*.go`                                 |
| TypeScript | `syntax-rules-typescript`      | `**/*.ts`                                 |
| TSX        | `syntax-rules-tsx`             | `**/*.tsx`                                |
| JavaScript | `syntax-rules-javascript`      | `**/*.js`, `**/*.jsx`, `**/*.mjs`, `**/*.cjs` |
| Python     | `syntax-rules-python`          | `**/*.py`                                 |
| Java       | `syntax-rules-java`            | `**/*.java`                               |
| Kotlin     | `syntax-rules-kotlin`          | `**/*.kt`, `**/*.kts`                     |
| Rust       | `syntax-rules-rust`            | `**/*.rs`                                 |
| Bash       | `syntax-rules-bash`            | `**/*.sh`, `**/*.bash`                    |

The rules and their thresholds are the same across languages
(`rules::CATALOG` is language-agnostic), except `consolidate-conditional` and `remove-control-flag`, which are on for Go (the latter) or opt-in for Go and for TypeScript, JavaScript, Python, Java and Kotlin; only the underlying tree-sitter node
kinds each language's `lang_config()` entry checks against differ. **For Go, eight of these rules are off by default** (`long-function`, `deep-nesting`, `long-parameter-list`, `flag-argument`, `extract-variable`, `decompose-conditional`, `consolidate-conditional`, `replace-magic-literal`); see [Go opt-in rules](#go-opt-in-rules):

| Rule ID               | Category   | Default severity | Threshold             | Description |
|------------------------|------------|-------------------|------------------------|--------------|
| `long-function`        | complexity | advisory          | > 40 lines             | Function/method body spans more lines than this — Fowler's *Extract Function*. Exempt: a body that is a single `return` of a flat collection literal (Go composite literal, TS/JS array/object, Python list/dict) with no calls, ternaries, comprehensions or control flow — a table-test case list has nothing to extract. |
| `deep-nesting`         | complexity | advisory          | > 4 levels             | Function/method body nests control-flow constructs deeper than this — Fowler's *Replace Nested Conditional with Guard Clauses*. An `else if` chain is treated as one flat branch, not added nesting, in every language. The function body counts as level 1, so a Go function with four nested `if`s reports "5 levels deep" and fires (verified on `kibitzer check native syntax-rules`: 3 nested `if`s don't fire, 4 do). Closures/lambdas/callbacks are free up to a per-language depth and add a level only when nested deeper; see [Closures and `deep-nesting`](#closures-and-deep-nesting). |
| `long-parameter-list`  | style      | advisory          | > 5 identifiers        | Function/method parameter list names more identifiers than this. |
| `flag-argument`        | design     | advisory          | n/a                    | A boolean-typed parameter is branched on directly (an `if`/ternary condition, or an operand of one) inside the function body — Fowler's *Remove Flag Argument*. A parameter only ever forwarded to another call is not flagged. Requires a statically-known boolean type, so it's a no-op on plain JavaScript and on untyped Python parameters. |
| `unreachable-code`     | dead-code  | advisory          | n/a                    | A statement follows an unconditional `return`/`break`/`continue`/panic-call in the same `{ ... }` block — Fowler's *Remove Dead Code*. Only the first dead statement in a block is flagged (everything after it is dead by construction). Doesn't descend into `switch`/`match`/`when` case bodies. Go's `panic(...)` and Rust's `panic!`/`unreachable!`/`todo!`/`unimplemented!` count as diverging calls; other languages have no such built-in and are return/break/continue-only. Kotlin is return-only — `tree-sitter-kotlin-ng` 1.1.0 has no dedicated node kind for a bare `break`/`continue` (it parses as a plain identifier). Skipped whole-file: generated files (`Code generated ... DO NOT EDIT`) and Go text/template sources (a `// {{` comment). Skipped per statement: parse-error nodes (e.g. Go 1.26 `new(expr)`, which tree-sitter-go 0.25 can't parse) and a Go label that some `goto` in the function targets (reachable, and so is what follows it). Backtest: 61 Go findings across 30,812 corpus files before, 1 after (a real `return` followed by dead code in `vault/physical/postgresql/postgresql_test.go`); Rust/TypeScript/Java (25,093 files in ripgrep, bevy, deno, vscode, cassandra): 241 before and after, no file differs. |
| `replace-magic-literal` | duplication | advisory        | >= 3 occurrences (see [false-positive reductions](#replace-magic-literal-false-positive-reductions)) | A non-trivial numeric or string literal (not `0`, `1`, `-1`, `""`, or an empty collection literal) repeats at least this many times in one file with no bound named constant — Fowler's *Replace Magic Literal*. Excludes a literal that's the direct initializer of a `const`/`final`/`val`-style binding (Python: `SCREAMING_SNAKE_CASE`) referenced elsewhere by name; a `let`/non-const binding does not qualify. Bumped from AC2's literal `2` to `3` per a corpus backtest against a pre-committed 40% false-positive bar — see `project_plans/replace-magic-literal/decisions/ADR-001-magic-literal-exclusion-and-threshold-strategy.md`. |
| `extract-variable`     | readability | advisory          | nesting depth >= 5 | An `if`/ternary condition, or a `return`'s value, nests binary/logical operators and function calls this deep — Fowler's *Extract Variable* (née Introduce Explaining Variable). The metric is depth, not node count: a flat same-operator `&&`/`||` run and a receiver call chain (`a.b().c().d()`) each count as one level however long, while a call argument or a mixed `&&`/`||` operand adds a level. `user.isActive() && user.hasPermission(p)` (depth 2) is deliberately far under this. Rust tuple-struct/enum-variant constructors (`Some(x)`, `Err(E::A(x))`, an UpperCamelCase callee) are not counted; in other languages an uppercase callee is an exported function and is. The threshold came from a 2026-10-12 corpus backtest: depth 4 fired ~2,000 times on ordinary two-level conditions, depth 5 ~220 times on genuinely nested ones. Closure bodies and struct/map/array literals inside the expression are not counted. A `return` whose entire value is itself an if/ternary expression (Kotlin/Rust's `return if ... else ...`, TS/JS/Java's `return cond ? a : b`) is flagged once, at the nested if/ternary, not twice. |
| `decompose-conditional` | readability | advisory | 5+ `&&`, `\|\|`, `and`, `or`/ternary in one `if`/ternary condition | Fowler's *Decompose Conditional*. Counts every logical operator (a flat `a && b && c && d && e && f` counts 5, unlike `extract-variable`'s depth metric). `return` values are not checked. Applies to every language in the table, backtested on Go (Kubernetes `pkg`+`cmd`: 12 hits), TypeScript (vscode `workbench/contrib`, first 1,500 files: 41 hits; a 4-hit sample was all long guard/equality chains), Java (cassandra `db`, 533 files: 4 hits) and Rust (ripgrep `crates`, 95 files: 0 hits). Python and Kotlin are covered by unit tests only. It counts decision points with its own walker rather than reusing `cyclomatic_complexity` (#32), which is Go-only and would count a flat chain differently — see `project_plans/conditional-logic-smells/decisions/ADR-001-condition-complexity-helper.md`. Reproduce the backtest: `find <kubernetes>/pkg <kubernetes>/cmd -name '*.go' ! -name '*_test.go'` piped per file into `kibitzer check native syntax-rules <file>`, filtered by rule id (kubernetes @ 0ba07e08). |
| `consolidate-conditional` | design | advisory | 2+ consecutive `if`s returning the same value | Fowler's *Consolidate Conditional Expression*. **Return-only** (assign-same-value is deferred); opt-in for every language (see [Conditional smells in other languages](#conditional-smells-in-other-languages)). Skipped when an `if` has an `else`/init statement, a comment between the guards, a call in the condition, or a condition that reads the returned variable; the whole run is reported once. Kubernetes backtest: 50 hits; a 10-hit sample was mechanically valid, with nil-guard pairs the debatable class. |
| `remove-control-flag` | design | advisory | bool local written only with `true`/`false`, read only in its loop condition | Fowler's *Remove Control Flag*. On for Go; opt-in for TypeScript, JavaScript, Python, Java and Kotlin. Skipped when the flag is read in the body or after the loop, set from an expression, captured by a closure, set inside `select`/`switch`, written with both `true` and `false` (reset-and-recheck loops), or followed by more code in the same iteration (only a trailing `break`/`continue` is allowed). Backtest: kubernetes 0 hits; etcd 1, terraform 1, golang/go 6 (8 total, all loop-exit flags where `break`/`return` would work; one, etcd `election.go:221`, needs a labeled break). An earlier version without the single-value and nothing-after-write conditions gave 21 hits over the same repos, the 13 dropped hits were not all individually triaged; the ones sampled (etcd `cluster.go`, go `mono.go`, `mpagealloc.go`, `listgroups_unix.go`) were reset-and-recheck or mid-body flags where `break` would change behavior. |

Per-language node kinds (`src/rules.rs`'s `lang_config()`), verified against
each grammar's real `to_sexp()` output:

- **Go**: function-like — `function_declaration`, `method_declaration`.
  Nesting — `if_statement`, `for_statement`, `expression_switch_statement`,
  `type_switch_statement`, `select_statement`, `func_literal` (a nesting kind only past `closure_free_levels`, see [Closures](#closures-and-deep-nesting)). Chained
  `else if` is a bare `if_statement` directly in the `alternative` field.
  Parameters are counted per name under `parameter_declaration`/
  `variadic_parameter_declaration` (grouped names like `func f(a, b string)`
  count as two).
- **TypeScript/TSX**: function-like — `function_declaration`,
  `function_expression`, `generator_function_declaration`,
  `method_definition`, `arrow_function`. Nesting — `if_statement`,
  `for_statement`, `for_in_statement`, `while_statement`, `do_statement`,
  `switch_statement`, `arrow_function`, `function_expression`. Chained
  `else if` is wrapped in an intermediate `else_clause` node before the
  nested `if_statement` — unwrapped so it still counts as flat. Every
  parameter (including defaults, rest, destructuring, optional) is wrapped in
  its own `required_parameter`/`optional_parameter` node, so each wrapper
  counts as one parameter.
- **JavaScript**: same function-like/nesting/`else_clause` handling as
  TypeScript. `formal_parameters`' children are bare pattern nodes with no
  wrapper (`identifier`, `assignment_pattern`, `rest_pattern`,
  `object_pattern`, `array_pattern`); each *named* child counts as one
  parameter (unnamed punctuation children like `,` are filtered out).
- **Python**: function-like — `function_definition` (used for both top-level
  functions and class methods; a `@decorator` wraps it in a
  `decorated_definition` node, and `async def` produces a plain
  `function_definition` with no wrapper — neither needs special-casing since
  the walk recurses into every descendant regardless of kind). Nesting —
  `for_statement`, `while_statement`, `match_statement`, `lambda`. Chained
  `elif` is a distinct `elif_clause` node (not an `if_statement` wrapped in
  an `else_clause` like JS/TS) but shares the same `condition`/
  `consequence`/`alternative` fields, so it's recognized as a chain
  continuation rather than added nesting. `parameters`' children are bare
  pattern nodes (`identifier`, `default_parameter`, `typed_parameter`,
  `typed_default_parameter`, `list_splat_pattern` for `*args`,
  `dictionary_splat_pattern` for `**kwargs`) — each counts as one parameter,
  except the bare `positional_separator` (`/`) and `keyword_separator` (`*`)
  marker nodes, which name no parameter and are excluded from the count.
- **Java**: function-like — `method_declaration`, `lambda_expression`
  (`constructor_declaration` deliberately excluded — not yet verified against
  the grammar). Nesting — `for_statement`, `enhanced_for_statement`,
  `while_statement`, `do_statement`, `switch_expression`,
  `lambda_expression`. `if_statement` has proper `condition`/`consequence`/
  `alternative` fields (Go-like, no wrapper); `method_declaration` has proper
  `parameters` (`formal_parameters`, containing `formal_parameter` nodes) and
  `body` (`block`) fields.
- **Kotlin** (`tree-sitter-kotlin-ng`): function-like —
  `function_declaration` (unified across top-level functions and methods,
  like Python) and `anonymous_function` (the `fun(x: Int) { ... }` expression
  form). Neither exposes `body`/`parameters` as named fields — unlike every
  other supported language, `function_value_parameters` and `function_body`
  are purely positional children, found by node kind rather than
  `child_by_field_name` (see `body_finder`/`params_finder` on
  `LangRuleConfig`, and `kotlin_body`/`kotlin_params` in `src/rules.rs`).
  Nesting — `for_statement`, `while_statement`, `do_while_statement`,
  `when_expression`, `lambda_literal` (the `{ x -> ... }` literal form,
  treated as nesting-only, not function-like — its parameter list uses a
  different node kind than regular functions and is deliberately not
  counted), `anonymous_function`. `if_expression` only exposes `condition` as
  a named field; the then-branch and else/elif continuation are positional
  named children, resolved via `if_branches`'s field-then-positional
  fallback. `function_value_parameters` wraps `parameter` nodes; a `vararg`
  modifier produces a **sibling** `parameter_modifiers` node rather than
  nesting inside the `parameter`, so the counter filters to
  `kind() == "parameter"` to avoid over-counting.
- **Rust** (`tree-sitter-rust`): function-like — `function_item` only (covers
  free functions, inherent/trait `impl` methods, and default trait-method
  bodies alike — one node kind for all three). A trait method *declaration*
  with no body is the distinct `function_signature_item` kind, excluded from
  `function_kinds` (its `body_finder` lookup would return `None` anyway, same
  as Go interface methods). `if_expression` has proper `condition`/
  `consequence`/`alternative` fields (Go-like); a chained `else if` wraps in
  an intermediate `else_clause` (JS/TS-like). Nesting —
  `for_expression`/`while_expression`/`loop_expression`/`match_expression`/
  `closure_expression` (a closure is nesting-only, like Go's `func_literal` —
  its parameter list uses a different node kind, `closure_parameters`, not
  `parameters`). `parameters`' children are `parameter` nodes plus, for a
  method, a leading `self_parameter` (`&self`/`&mut self`/`self`) — excluded
  from the count the same way Go's implicit receiver never appears in its
  parameter list at all.

`flag-argument`'s boolean-type detection per language, verified against real
`to_sexp()` output (`bool_param_finder` in `src/rules.rs`): Go's plain `bool`
`type_identifier`; TS's `predefined_type` `boolean` inside a parameter's
`type_annotation` (plain JS parameters carry no `type` field at all, so the
check is a no-op there — it never guesses a boolean from a name or usage);
Python's `type` field on a `typed_parameter`/`typed_default_parameter` whose
text is exactly `bool` (an unannotated parameter is skipped, same reasoning
as JS); Java's primitive `boolean_type` or boxed `Boolean` `type_identifier`;
Kotlin's `user_type` wrapping an `identifier` reading `Boolean` (Kotlin has
no primitive-type keywords); Rust's by-value `primitive_type` reading `bool`
(a `&bool` reference parameter is deliberately not unwrapped). Destructured/
tuple/pattern parameters are skipped everywhere — only a plain named
parameter is a candidate. The condition side of the check reuses each
language's `if_kind` (so `else if`/`elif` conditions count too) plus, where
the grammar exposes a ternary with a `condition` field, that node kind too
(`ternary_expression` for TS/JS/Java; Python's `conditional_expression` and
Kotlin/Go/Rust, which have no ternary, are `None`).

`replace-magic-literal`'s literal node kinds and named-constant exclusion per
language (`literal_kinds`/`binding_finder` in `src/rules.rs`): Go's
`int_literal`/`float_literal`/`imaginary_literal`/`rune_literal`/
`interpreted_string_literal`/`raw_string_literal`, excluding a `const` spec's
initializer; TS/TSX/JS's `number`/`string` (a bare `predefined_type` keyword like
`x: string` shares the same node-kind name as the literal but is unnamed —
`walk_literals` requires `node.is_named()` to tell them apart), excluding a
`lexical_declaration`'s `const` (not `let`) initializer; Python's `integer`/`float`/
`string`, excluding a module- or function-level assignment whose target matches the
`^[A-Z][A-Z0-9_]*$` screaming-snake-case convention (Python has no `const` keyword);
Java's numeric/`string_literal`, excluding a `final` local/field's initializer;
Kotlin's numeric/string literal kinds, excluding a `val` (not `var`) initializer
(Kotlin has no separate `const` keyword usable at local scope); Rust's numeric/
`string_literal`/`raw_string_literal`, excluding a `const_item`/`static_item` (not a
`let_declaration`) initializer. Every exclusion additionally requires the binding's
name be referenced at least once beyond its own declaration — same-file,
non-scope-resolved (a same-named binding shadowed in a different function scope is
an accepted false negative; see ADR-001).

Thresholds are fixed constants in `src/checkers/rules.rs`, except the
`replace-magic-literal` options below.

### `replace-magic-literal` false-positive reductions

Backed by a hand-labeled sample of 70 of 2,399 real findings (63 false positives): 64% were in
test files, 70% were identifier-like strings, and the numerics were mostly small ints. These
filters apply on top of the base threshold of 3:

- **Test files** (`checkers::is_test_file`: `*_test.go`, `test_*.py`, `*.test.ts`, `tests/`
  directories, etc.) need >= 10 occurrences.
- **Identifier-like strings** (`^[\w\-./:#]{1,40}$` on the unquoted value: test ids, dict/log
  keys, paths) need >= 6 occurrences in the file. The planned ">= 3 files" arm is not
  implemented: a checker sees one file at a time.
- **Numeric allowlist** adds `2`-`10`, `16`, `100`, `1000` and `2026` to `0`/`1`/`-1`
  (numeric literals only; the string `"100"` is not exempt). Values such as `60`, `11.0`
  or `86400` still fire. Known cost: a repeated `10 * time.Minute` is no longer flagged.

Corpus result (12 repo/language runs over `docs/backtest-repos.md` clones, whole tree): 122,482
findings before, 32,293 after (-74%). A hand-labeled sample (`docs/backtest-triage/*/replace-magic-literal.jsonl`)
judged 33 of 35 removed findings and 28 of 36 remaining findings to be false positives, so the
post-change false-positive rate is still roughly 78% (n=36, wide interval). Most remaining noise is
test-like code `is_test_file` does not recognize (`test/e2e/`, in-crate `#[cfg(test)]`), fixtures and
generated files without a header marker.

A second round, backed by 80 fresh hand-labeled findings (50 design, 30 held-out), adds node-context
exclusions. Each is a tree-sitter node check, not a line regex:

- **Strings in test code are skipped entirely** (not just raised to 10): a string in a detected test
  file, or inside a Rust item (or file, via `#![cfg(test)]`) carrying `#[cfg(test)]`. Numerics in
  tests keep the >= 10 rule above, since dropping them lost 5 of 13 labeled true positives.
  `is_test_file` now also matches singular `test/`, `spec/` and `testing/` directories,
  `*TestBase.java`/`.kt`, `*_tests.py` and `*.integrationTest.ts(x)`. Paths under the working
  directory are judged relative to it, so a checkout under `~/test/` is not all test code. Other users of
  `is_test_file`: `duplicate-code-fuzzy`, `go-package-focus`, `middle-man`.
- **Rust `#[cfg(test)]` numerics** (issue #142): numerics inside a `#[cfg(test)]` item or
  `#![cfg(test)]` file are now skipped as well, so in-crate fixtures neither fire nor inflate
  production counts. This narrows the "numerics in tests keep >= 10" rule above to separate test
  *files* only; the earlier 5-of-13 lost-true-positive figure came from test files, not in-crate
  modules. `0.5` joins the numeric allowlist, and a string that is only a format placeholder
  (`"{p}"`, `"{}"`, `"{:?}"`) is never flagged. Backtest (`replace-magic-literal` findings, first
  1,500 `.rs` files per repo, baseline `6012779` vs. this change): servo 311 -> 285, ripgrep
  40 -> 28, deno 1032 -> 860, kibitzer 35 -> 30. Fewer findings everywhere; no triage of the
  removed set beyond the unit tests and the issue's reproduction.
- **Attributes and annotations**: a literal inside `#[..]`/`#![..]`, a Java/Kotlin `@Annotation(..)`,
  a Python/TS `@decorator(..)`, or a Go struct tag.
- **Type-suffixed or float spellings of allowlisted numbers**: digit separators, a type suffix
  (`u8`, `f32`, `L`, `f`) and a trailing `.0` are stripped before the allowlist, so `0u8`, `1f`,
  `1.0` and `1_u32` are treated as `0`/`1`. Radix-prefixed literals are left alone.
- **Numeric data-table rows**: a number in an array/tuple/list/composite literal that has
  >= 4 numeric elements (unary minus included). A 3-number row, or numbers passed as call
  arguments, still fire.
- **Single-character strings** (`","`, `'x'`).
- **Generated files** are detected from the `Code generated ... DO NOT EDIT.` marker within the
  first 60 lines (was 20), which covers protobuf headers behind a license block. This also
  affects `file-size`, `complexity`, `duplicate-code*`, `go-error-context`,
  `go-encapsulate-collection`, `go-type-switch-density`, `go-table-driven-test`, `test-no-assertion`, hotspots and the architecture file-complexity sum.

Measured on the 80 labeled findings: 28 of 41 design-set false positives and 20 of 26 held-out ones
are gone; 2 of 9 design true positives are lost (both from the broader test-file detection), 0 of 4
held-out. Corpus (25 repo/language runs, whole tree): 51,200 findings before, 17,213 after.

Deliberately not excluded (each cost labeled true positives): map-key strings, message-like
strings, and `1024`-style unit math.

Set these per check in `.kibitzer/inspect.json`, on the `syntax-rules-<lang>` check's `options`
(`options` applies to every rule of that checker; `replace-magic-literal` reads most; `deep-nesting` reads `closure_free_levels`):

| Option | Default | Effect |
|--------|---------|--------|
| `min_occurrences` | `3` | Base repetition threshold (must be >= 2). |
| `skip_tests` | `true` | Require >= 10 occurrences for numerics (and strings, when `skip_test_strings` is off) in test files; `false` uses `min_occurrences` there. |
| `skip_test_strings` | `true` | Ignore string literals in test files and Rust `cfg(test)` items entirely, independently of `skip_tests`: `skip_tests: false` alone does not re-enable test-file strings. `false` applies the `skip_tests` rule to them. |
| `skip_identifier_strings` | `true` | Require >= 6 occurrences for identifier-like strings; `false` uses `min_occurrences`. |
| `scope_aware` | `false` | When every use of a literal sits in ONE function, require `min_occurrences_local` instead of `min_occurrences`. Uses at module level (top-level tables) or spread over several functions keep `min_occurrences`. Test-file and identifier-string floors still apply via `max`, so locality only ever raises a threshold. The finding message gains "in N function(s)". Rust/Go/Python closures count toward their enclosing function; TS/JS arrow and function expressions, Java lambdas and Kotlin anonymous functions are their own scope. |
| `closure_free_levels` | per language (see [Closures](#closures-and-deep-nesting)) | `deep-nesting` only: how many outermost closure levels add no depth. `0` counts every closure. |
| `min_occurrences_local` | `4` | Threshold when `scope_aware` and all uses are in one function (must be >= 2; never lowers below `min_occurrences`). |

**`scope_aware` is off by default.** A hand-labeled backtest found locality is barely better than
random removal: over the corpus clones (12 repo/language runs, 32,291 findings) only 3.6% to 7.7%
of findings are single-function with 3 to 7 uses (local = 4 to 8). On a stratified sample of 60 of
those, 22% were true positives (a named constant would plausibly help), against 23% of 30 findings
that locality keeps. Estimated false positives removed vs true positives lost: local 4: 3.9% / 2.6%;
5: 5.4% / 5.1%; 6: 6.4% / 5.4%; 8: 7.8% / 7.5%. That does not beat the earlier "all uses within
40 lines" experiment (26 of 63 false positives removed, 2 of 7 true positives lost). Samples are
small and hand-labeled by one reviewer; see `docs/backtest-triage/*/replace-magic-literal.jsonl`
(notes tagged `scope-aware sample`). The intra-file `ScopeMap` (`src/scope.rs`) is shared
infrastructure other per-file checks can reuse.

`replace-magic-literal` is the rule most likely to hit table-driven-test/fixture
false positives (the corpus backtest above found this dominates its false-positive
set) — see `docs/suppressing-checks.md`'s "Exclude one file or directory" section for
a `scope` glob that drops a whole fixture file/directory (note: this excludes the
entire `syntax-rules-*` checker for that path, not just `replace-magic-literal` —
there's no per-rule scoping today), or `docs/accepting-findings.md`'s
`.kibitzer/accepted/` for keeping one specific, deliberately-repeated literal with a
written reason (`"rule": "replace-magic-literal"`).

`extract-variable`'s call/operator node kinds per language (`call_kinds`/`operator_kinds`
in `src/rules.rs`), verified against each grammar's real `to_sexp()` output: Go/TS/TSX/JS/
Kotlin/Rust all use one unified `call_expression`/`binary_expression` pair for every
call shape and every binary/logical operator (arithmetic, comparison, `&&`/`||` alike);
Java uses `method_invocation`/`binary_expression`; Python is the one grammar that splits
its operators into three distinct kinds — `boolean_operator` (`and`/`or`),
`comparison_operator` (`==`, `<`, etc.), and `binary_operator` (arithmetic) — and uses
`call` rather than `call_expression`. The density count ignores arithmetic/bitwise operators (without types a `+` can't be told
apart from string concatenation, which dominated an Apache Cassandra backtest), and stops
at closures, anonymous-class bodies, and struct/map/array literals
(`density_boundary_kinds`) and at any nested `if`/`elif`/ternary, whose own condition is
checked separately — so `return (a ? b : c)` reports once, at the ternary. Like
`replace-magic-literal`, the rule skips files carrying a `Code generated ... DO NOT EDIT`
header (Go-style marker only; other languages' generated-file headers aren't recognized).
Known remaining false-positive shape: a `return` of one call with many nested-call
arguments (e.g. a multi-argument factory call) can still reach the threshold.

### Go opt-in rules

For Go, eight rules are **off by default**: `consolidate-conditional`, `flag-argument` and `replace-magic-literal`
(demoted first, after the re-measure found each above the 40% false-positive bar), then `long-function`,
`long-parameter-list`, `decompose-conditional`, `deep-nesting` and `extract-variable` (demoted 2026-12-26 on the owner's
direction). An independent two-labeler re-measure on current `master` (seed 11, 40 findings each, 23 for
`extract-variable`; [ppv-results.md](ppv-results.md), "Re-measure after #293") gave Wilson upper bounds on the
actionable axis (strict/lenient) of 96%/91%, 99%/96% and 90%/82% for the first three, and 96%/69%, 86%/67%, 86%/65%,
84%/63% and 87%/63% for the later five: none under 40%, so under the promotion evidence rule none stays default-on, even
after the precision exemptions below. The other Go rules, and these rules in every other language, are unchanged. Turn
them back on per repo with `enable_rules` in the `syntax-rules-go` check's options (no `.kibitzer/inspect.json` is needed for any other check; the entry itself needs a `severity`):

```json
{"checks": [{"name": "syntax-rules-go", "checker": "syntax-rules", "scope": ["**/*.go"], "severity": "advisory",
             "options": {"enable_rules": ["flag-argument", "consolidate-conditional", "replace-magic-literal", "long-function", "long-parameter-list", "decompose-conditional", "deep-nesting", "extract-variable"]}}]}
```

An unknown name, or any `enable_rules` on a language with no opt-in rules (Rust, Bash), is rejected at config load. Opt-in findings
are dropped by rule id after the checker runs, so an existing `kibitzer:ignore <rule>` comment for one of them is reported as `[unused-ignore]` (it suppresses nothing) until the rule is enabled again; keep it if you plan to enable the rule.

### Conditional smells in other languages

`consolidate-conditional` and `remove-control-flag` also run for TypeScript, TSX, JavaScript, Python, Java and Kotlin,
**off by default**: name them in `enable_rules` of the `syntax-rules-<lang>` check's options (only these two names are
accepted there). Brace-less `if (c) return v;` counts as a guard. Python has no declaration syntax, so a flag is the
first `name = True|False` in the function and `for` loops never qualify (no condition). Kotlin's grammar parses
`true`/`false` and `break`/`continue` as plain identifiers, so they are matched by text. Whether either rule goes
on by default per language waits on the corpus run (`project_plans/non-rust-parity-extraction`, T1.5c).

Known gaps, all conservative (a flag is missed, never wrongly reported): `do { } while (c)` loops are not
analysed as the loop of a flag, and Java constructors are not analysed as functions, so a flag in either is silent.

### Go precision exemptions

The exemptions below apply to a rule whenever it runs for Go, including the opt-in rules once enabled.

Backed by the 32-finding-per-rule double-labeled PPV samples (`docs/ppv-results.md`;
rule counts below are findings where both labelers said false positive). Go only.

- **`decompose-conditional`**: skipped in `_test.go` files (10 of 10 test-file findings in the labeled sample were
  false positive or needs-discussion, 0 true positive by either labeler) and for a flat run of one
  operator with no call in it (`a || !b || c ...`; a list of facts, not nested logic). A run that has
  calls (`create_table.go`: six method-call terms, labeled true positive by both) and any condition
  mixing `&&` with `||` still fire.
- **`long-function`**: a body is measured without the lines strictly inside outermost call-free
  composite literals (table-test cases, fixtures; a literal that contains a call is not subtracted itself,
  but its call-free inner literals are). The exemption applies only when those literal lines are at least
  half the body and the remaining lines fit within 40; without the half-body guard, a few small literals
  pulled 42-45 line functions of real logic under the limit.
- **`replace-magic-literal`**: a Go rune literal (`'['`) and a one-character string written as an escape
  (`"\n"`) are exempt, extending the existing one-character-string rule.

Second round, from the independent two-labeler re-measure (`testdata/ppv/remeasure-s7/` (draft PR #290,
not yet merged); "actionable" axis, no Go rule passed the 40% false-positive bound). Each item below
is a cause the labelers' reasons clustered on; the `precision_exemptions` flag gates all of them.

- **Test and generated code** (`long-function`, `deep-nesting`, `long-parameter-list`, `flag-argument`):
  skipped in `_test.go`, test directories and Go's importable test-helper files (`testing.go`, `test.go`,
  `test_*.go`, `testing_*.go`, `*_testing.go`) and in `Code generated` files. The per-function pass used to run
  before the generated-file check, so generated `.pb.go`/`deepcopy.go` code still got findings. Among the findings both labelers judged not useful: `long-function` 28 (15 in `_test.go`, 1 helper
  file, 3 generated), `flag-argument` 37 (10 and 2), `deep-nesting` 8 (3 test, 2 generated),
  `replace-magic-literal` 26 (5 and 7 helper files), `long-parameter-list` 28 (5 and 2). `extract-variable`, `decompose-conditional`, `consolidate-conditional` skip test code
  too, and `replace-magic-literal` gives test-helper files the test-file threshold (10).
- **`long-parameter-list`**: Go flags 7+ names (the limit stays 5 elsewhere), and blank `_` parameters do not
  count. 22 of 40 labeled findings had exactly 6 names; one was useful to a single labeler, none to both. The
  `_` cases were interface or CE/enterprise stubs. (Checkstyle's `ParameterNumber` default is 7.)
- **`decompose-conditional`**: `len(x)`/`cap(x)` calls no longer make a flat single-operator chain "have calls";
  a flat chain inside an equality method (name contains `equal`/`equivalent`) is exempt even with calls
  (`!strings.EqualFold`, `!reflect.DeepEqual`); a condition made only of comparisons against numeric or rune
  literals joined by `&&`/`||`/`!` is exempt (character classes, `1 <= b && b <= 9`). Mixed `&&`/`||`
  conditions over variables, and flat chains of ordinary calls, still fire.
- **`consolidate-conditional`**: a run made only of `if a.X != b.X { return false }` guards (two non-constant
  operands, no call) is an `Equal` method's body and is not reported; a run that also holds any other guard
  still is.
- **`extract-variable`**: a call to a predeclared type (`int(x)`, `float64(x)`, `string(b)`) is a conversion and
  adds no nesting level.
- **`replace-magic-literal`**: exempt are import paths (the `import` line counted as an occurrence), strings
  holding a printf verb (`"%w while parsing: %q"`), the message argument of `fmt.Errorf`/`errors.New`/`Sprintf`/
  `log.*`/logger `Debug|Info|Warn|Error` (second argument for `Fprintf`), and three-digit octal file modes
  (`0o755`, `0644`). The message exemption is the broadest: a repeated `errors.New("not found")` that really
  wants a sentinel error is no longer reported.

Third round, from the s11 re-measure (`testdata/ppv/remeasure-s11/`, labelers E and F; 186 findings both labelers
judged not actionable). Each item is a structural class the labels clustered on; all are gated by
`precision_exemptions` and none changes a threshold.

- **`consolidate-conditional`**: a run of same-value guard returns is not reported when more than one statement
  (or any non-`return` statement) follows it, or when it sits in an equality function (`Equal`, `Equivalent`).
  A guard ladder ahead of real work is the guard-clause style `deep-nesting` recommends; a run that ends the
  block (`if a { return true }; if b { return true }; return false`) still folds into one return and still
  fires. 26 of 33 both-no findings, 4 of 4 both-yes kept.
- **`decompose-conditional`**: a flat single-operator chain whose terms are each a comparison or one predicate
  call that takes arguments (`strings.Contains(s, "x")`, `reflect.DeepEqual(a, b)`) is exempt: a comparison
  written as a call. No-argument method calls (`a.Ok()`, the `create_table.go` shape labeled true positive) and
  nested calls still count. 9 of 20 both-no, 10 of 10 both-yes kept.
- **`flag-argument`**: a flag read exactly once in the body, and not as the condition of an `if … else`, gates a block
  rather than selecting a mode, so it is not reported. 25 of 35 both-no; both both-yes findings read the flag more than once, kept. (Measured before the `if … else` carve-out, which can only keep more findings.)
- **`long-function`**: a body at least three quarters of which is one `switch`/`select` with four or more cases
  (wire codec, option parser) is a dispatch table, where Extract Function only relocates cases. 2 of 22 both-no.
- **`long-parameter-list`**: a `New*`/`new*` function with at most two scalar parameters wires collaborators;
  its signature is the dependency list. 4 of 21 both-no. A parameter typed `any`, `interface{}` or `map[K]any` is an
  untyped argument bag, not a collaborator, so the constructor still fires (`[]any`, `*any` and nested maps are not matched) (backtest against the v0.1.37 release build: prometheus plus four sub-trees, 123 findings
  before, 124 after; the one new finding is prometheus `NewTemplateExpander`, 8 parameters including `data any`).
- **`replace-magic-literal`**: numeric literals in Go test code are fixtures (ports, timestamps, table values) and
  are not reported, as test strings already were (`skip_tests: false` restores them). 14 of 26 both-no.

Not addressed, with reason: `deep-nesting` (19 both-no, all exactly 5 levels; no structural class beyond the
threshold itself) and `extract-variable` (10 both-no: builder/constructor DSL nesting and short commented
one-liners at exactly the threshold; a call-only-nesting exemption was not built). `long-function` barely over
40 lines (6) and interface-fixed signatures in `long-parameter-list` (3, needs type information) also remain.

Backtest (`kibitzer run` per repo, all eight rules enabled via `enable_rules`; `kubernetes`, `consul`, `nomad`,
`vault`, `terraform`, `prometheus`, `etcd`, `helm` at the s11 commits; baseline = `origin/master` `97b9ff7`, both
builds with the 20-line per-file summary cap lifted so findings cannot shift into view): 20,408 -> 17,755
findings, 0 added. Per rule: `consolidate-conditional` 154 -> 67, `decompose-conditional` 54 -> 41,
`flag-argument` 1,511 -> 464, `long-function` 11,975 -> 11,717, `long-parameter-list` 645 -> 546,
`replace-magic-literal` 4,017 -> 2,868, `deep-nesting` 2,024 and `extract-variable` 28 unchanged.
In-sample effect on the labeled s11 findings (joined by file:line:rule): 80 of 186 both-no findings removed,
0 of 55 both-yes removed (3 disputed removed). In-sample: not promotion evidence. Promotion still needs a fresh
independent re-measure.

Remaining after these, with no cause the checker can see: `flag-argument` (0 of 40 useful to either labeler on
non-test code: the flag chooses a small internal path or mirrors an interface), linear production bodies in
`long-function`, `UnmarshalJSON` and select-loop nesting in `deep-nesting`, builder-DSL nesting in
`extract-variable` (`compile.go` x6), and `"path"`-style field-name repetition in `replace-magic-literal`.

Backtest of the second round (same corpus, per-file output written atomically, master build `e99e3ec` vs this
change; 19,955 -> 8,984 findings, 10,975 removed): `long-function` 13,977 -> 5,017, `long-parameter-list`
645 -> 190, `flag-argument` 1,113 -> 836, `deep-nesting` 1,311 -> 878, `replace-magic-literal` 2,761 -> 1,964,
`consolidate-conditional` 99 -> 62, `decompose-conditional` 37 -> 27, `extract-variable` 11 -> 9. 0 findings
were added except 4 `replace-magic-literal` findings that moved: the import line was the first occurrence and
the finding re-anchored on the next one (same literal, still over threshold). Removals read: every
non-test `long-function`/`deep-nesting`/`flag-argument` removal (91/59/37) is in a `Code generated` file;
the 8 non-test `decompose-conditional` removals are `len(...) == 0` lists, a heartbeat-detection `&&` list and
character-class tests; 8 sampled `consolidate-conditional` removals were `Equal` guard chains, and a first
version that dropped every equality guard also removed two filter-predicate runs (`node_pool_endpoint.go`,
`api_gateway.go`), which is why only all-guard runs are exempt now; sampled `long-parameter-list` removals were
6-name lists and blank-parameter interface methods; 200 sampled `replace-magic-literal` removals split
131 format strings, 65 message strings, 4 file modes, none real logic.

First round: backtest (per-file `check native syntax-rules` over prometheus, vault, consul, nomad, raft; 30k Go files;
new build vs a build of `master`; 0 findings added, 1,284 removed): `decompose-conditional` 48 -> 37,
`long-function` 15,165 -> 13,977 (-7.8%), `replace-magic-literal` 2,846 -> 2,761. An earlier version
without the half-body guard removed 15.8% of `long-function` findings; a reviewer reading 16 of those found
5 were real logic in 42-45 line functions, which is why the guard exists. Smell injection (`scripts/inject-smells.py`, seed 1, 40 per repo, etcd/consul/nomad/prometheus/vault, final build): `long-function` 164/164, `decompose-conditional` 190/190, `replace-magic-literal` 188/188, `noop` 0/191. The earlier kubernetes/etcd/helm/terraform backtest (74 -> 29, 26,284 -> 22,159, 3,710 -> 3,579) predates the guard.

Declined in the first round, with the evidence (generated-file skipping and `testing.go` recognition were
adopted in the second round, above, once the labeled examples reached 3 generated `long-function` and 12
helper-file findings across rules; `is_test_file` itself is unchanged,
the Go helper-file names live in `go_precision.rs`; `mock/` is still not treated as test code): a table-driven carve-out when entries
contain calls or closures (`key_index_test.go`, `main_test.go`: the data is real but so is the logic
risk).

### Closures and `deep-nesting`

A closure, lambda or callback does not add a nesting level until it is itself nested deeper than the language's `closure_free_levels`. Control flow inside a free closure continues at the enclosing depth. Branches (`if`, loops, `switch`/`match`) always count. Default free levels (the outermost N closures per function):

| Language | Closure kinds | Default `closure_free_levels` |
|----------|---------------|-------------------------------|
| Go | `func_literal` | 2 |
| Rust | `closure_expression` | 2 |
| TypeScript/TSX/JavaScript | `arrow_function`, `function_expression` | 3 |
| Python | `lambda` | 2 (a lambda holds one expression, so this is rarely reachable) |
| Java | `lambda_expression` | 2 |
| Kotlin | `lambda_literal`, `anonymous_function` | 2 |
| Bash | none | 0 (no closures; `subshell` still counts) |

Override per check in `.kibitzer/inspect.json`: `{"options": {"closure_free_levels": 0}}` restores the old count-every-closure behavior; a larger number is more lenient. Like the other options, it is read from `syntax-rules-<lang>`'s `options`.

Why: a labeler pilot ([ppv-results.md](ppv-results.md), "Protocol v2 pilot: deep-nesting") judged 17 of 32 sampled Go findings "no match" because the fifth level existed only if a `func` literal (`t.Run`, `go func`, callbacks) counted. Both labelers excluded closures from "control-flow constructs". The owner chose to let closures stop counting until they are deeply nested, configurable per language.

Research on how other tools and style guides treat closures (VERIFIED = page opened and read; INFERRED = from memory or a search snippet, page not read):

- ESLint `max-nested-callbacks` defaults to 10, and counts only callbacks nested in callbacks: [eslint.org/docs/latest/rules/max-nested-callbacks](https://eslint.org/docs/latest/rules/max-nested-callbacks) (VERIFIED). Callback depth is treated as a separate, far more generous budget than block depth.
- ESLint `max-depth` defaults to 4 and counts nested blocks: [eslint.org/docs/latest/rules/max-depth](https://eslint.org/docs/latest/rules/max-depth) (VERIFIED). The page does not say whether a function boundary resets depth; that it does is INFERRED.
- gocognit increments nesting for a function literal but adds no complexity point for it: [github.com/uudashr/gocognit](https://github.com/uudashr/gocognit) (VERIFIED). So Go tooling counts closures as nesting, which is the behavior the pilot found unhelpful here.
- Kotlin's own guide says scope functions make code concise but advises against nesting them: [kotlinlang.org/docs/scope-functions.html](https://kotlinlang.org/docs/scope-functions.html) (VERIFIED). The page gives no one-or-two-levels allowance; it argues for restraint, so the Kotlin default is kept small (2) rather than generous.
- Pylint `too-many-nested-blocks` (`max-nested-blocks`, default 5) counts `if`/`for`/`while`/`try`/`with` blocks; lambdas and comprehensions are not blocks: [pylint docs](https://pylint.readthedocs.io/en/stable/user_guide/messages/refactor/too-many-nested-blocks.html) (INFERRED: the page fetched had no content on the check).
- Sonar S134 (default 3) and the Cognitive Complexity paper count nested lambdas/functions as nesting increments: [sonarsource.com/docs/CognitiveComplexity.pdf](https://www.sonarsource.com/docs/CognitiveComplexity.pdf) (INFERRED: PDF unreadable via fetch). Clippy's `cognitive_complexity` is similar (INFERRED, [clippy lint list](https://rust-lang.github.io/rust-clippy/master/index.html#cognitive_complexity), not read).

**The defaults are judgment calls, not measurements.** The only ecosystem figure found is ESLint's `max-nested-callbacks` of 10; no source was found for Go, Rust or Java closure-depth idioms. The numbers above are a compromise motivated by the labeler pilot and the backtest below. `closure_free_levels` is a per-nesting-path budget: sibling closures each get their own free levels; only enclosing closures count against it. Python's lambda holds a single expression, so its setting is effectively inert, and Python nested `def`s and Java/Kotlin anonymous-class members are not closure kinds (they are unchanged).

Backtest (`syntax-rules-<lang>` `deep-nesting` findings per file, master build vs this change, same corpus; findings added = 0 in every language):

| Language | Corpus | Before | After | Removed |
|----------|--------|-------:|------:|--------:|
| Go | etcd, nomad, helm, terraform | 1581 | 807 | 774 |
| Rust | ripgrep, bevy | 440 | 254 | 186 |
| TypeScript | vscode, deno | 5643 | 2778 | 2865 |
| Java | cassandra | 806 | 538 | 268 |
| Python | django | 169 | 165 | 4 |
| Kotlin | ktor, nowinandroid | 1600 | 51 | 1549 |

Every removed finding is closure-dependent by construction (its extra level came from a closure within the free levels). A read of 12 removed findings per major language found them dominated by `t.Run`/`go func`/benchmark/`suite()`/DSL wrapper callbacks; a minority (for example bevy `ui_node.rs` `GridTemplateAreas::parse`) have substantial real control flow plus one closure and are now missed. Kotlin dropped 97% at 3 free levels (ktor + nowinandroid: 1600 -> 51), because trailing-lambda DSLs (ktor `testApplication { routing { get { ... } } }`, Compose) put whole bodies in lambdas. A reviewer measured ktor alone at 0/1/2/3 free levels: 1553 / 605 / 170 / 49 findings, with 15 left when only control flow counts; 1381 of the 1504 findings removed at 3 were in test files. The shipped default is 2 (about 11% of the baseline remains). The Kotlin row in the table above was measured at 3; re-running ktor alone at the shipped default of 2 gives 170 findings (before: 1553). Note `try` is not a Kotlin nesting kind, a separate gap. Re-run on the 36 pilot Go findings at their original commits: all 17 labeled "no match" by both labelers stop firing, and all 15 labeled "match yes" by both still fire (4 synthetic gold items not rerun).

Defaults are a judgment call from this evidence plus the corpus backtest above, not a measured optimum: Go/Rust/Java/Python/Kotlin use 2 (a test-table callback inside a spawned goroutine or a `thread::spawn(move || iter.map(|x| ..))` is routine; Kotlin's own guide advises restraint with nested scope functions), TS/JS use 3 because callbacks are the dominant control structure there.

## Wiring into `.kibitzer/inspect.json`

```json
{
  "checks": [
    {
      "name": "go-syntax-rules",
      "checker": "syntax-rules",
      "severity": "advisory",
      "scope": ["**/*.go"],
      "triggers": ["Edit", "Write"]
    },
    {
      "name": "ts-syntax-rules",
      "checker": "syntax-rules-typescript",
      "severity": "advisory",
      "scope": ["**/*.ts"],
      "triggers": ["Edit", "Write"]
    }
  ]
}
```

### Bash caveats

`bash_lang_config` (`src/checkers/rules.rs`) was checked against the vendored `codegen/node-types/bash.json`:

- `return`, `break` and `continue` parse as plain `command` nodes (no `return_statement` etc.), so `unreachable-code` and the `return` side of `extract-variable` never fire.
- `function_definition` has no parameter list, so `long-parameter-list` and `flag-argument` never fire.
- `if_statement`'s `then` statements, `elif_clause` and `else_clause` are flat siblings, so `deep-nesting` under-counts nesting inside later branches (false negatives only).
- A quoted string made only of expansions (`"$@"`, `"${1}"`) is exempt from `replace-magic-literal`; a string mixing text and expansions is still flagged.
- Files are recognised by extension only (`.sh`, `.bash`). Extension-less scripts (`bin/*`, git hooks), `.zsh`/`.ksh`, `.bats`, `.envrc` and dotfiles like `.bashrc` are skipped silently: there is no shebang detection yet.
- `replace-magic-literal` reports nothing in a file whose parse tree has an error (tree-sitter-bash can mis-pair quotes after odd quoting earlier in the file; about 7% of 300 sampled scripts), and exempts redirect targets and plain command-argument numbers (`>&2`, `exit 2`), shell boolean/separator strings and `echo`/`printf` arguments. `long-function` uses the shared 40-line threshold, untuned for case-driven installer scripts.
