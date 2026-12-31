# Language parity

Last verified: 2026-12-27

Which check families serve each language besides Rust. This page is generated from `src/language_parity.rs` (run `cargo test language_parity::tests::bless_doc -- --ignored` to rewrite it); `cargo test language_parity` fails if it drifts from the table or if a registered check has no row. Rust has its own page, [rust-parity.md](rust-parity.md).

Codes: `D` default on, `O` registered but off by default, `G` a port that is not built yet (tracked by the umbrella issue until Task T5.4), `E` an analogue that needs evidence before anyone builds it, `N` not applicable (reason below). `D` and `O` are derived from the check registry, not stored. Cells for the shared whole-repo checks (rows 24 to 43) and the Go type-switch cell (row 20) come from the extractor capability table and are confirmed by per-language fixtures (`testdata/language-parity-model/`, Task T0.3g). `syntax-rules-go` is `D` at name level only: 8 of its 10 Go rules are opt-in through `enable_rules` (#299, #300, #309). Row 2 (`syntax-rules-conditional`) is `D` for the same reason: `consolidate-conditional` and `remove-control-flag` fire in TypeScript, JavaScript, Python, Java and Kotlin only with `enable_rules`. `test-no-assertion` is `D` for Go in the same partial sense: only empty or TODO-only test bodies are reported by default.

## Matrix

| # | Family | Go | TypeScript | JavaScript | Python | Java | Kotlin |
|---|---|---|---|---|---|---|---|
| 1 | `syntax-rules` | D | D | D | D | D | D |
| 2 | `syntax-rules-conditional` | D | D | D | D | D | D |
| 3 | `comment-quality` | D | D | D | D | D | D |
| 4 | `file-size` | D | D | D | D | D | D |
| 5 | `duplicate-code` | D | D | D | D | D | D |
| 6 | `duplicate-code-fuzzy` | O | O | O | O | O | O |
| 7 | `inline-ignore` | D | D | D | D | D | D |
| 8 | `api-compat` | D | D | D | D | O | O |
| 9 | `sentinel-return` | N | O | D | O | D | D |
| 10 | `test-no-assertion` | D | O | O | O | O | O |
| 11 | `ignored-error` | D | O | O | O | O | O |
| 12 | `error-context` | D | O | O | O | D | O |
| 13 | `lost-exception-cause` | N | O | O | O | O | O |
| 14 | `swallowed-interrupt` | N | N | N | N | O | E |
| 15 | `file-complexity` | D | O | O | O | O | O |
| 16 | `primitive-obsession` | D | O | N | E | O | O |
| 17 | `bulk-fetch-linear-scan` | D | O | O | O | O | O |
| 18 | `table-driven-test` | D | E | E | E | E | E |
| 19 | `split-loop` | O | O | O | O | O | O |
| 20 | `type-switch` | D | E | E | E | E | E |
| 21 | `introduce-special-case` | D | E | E | E | E | E |
| 22 | `encapsulate-collection` | D | E | E | E | E | E |
| 23 | `blank-imports` | D | N | N | N | N | N |
| 24 | `package-size` | D | O | O | O | O | O |
| 25 | `package-focus` | O | N | N | N | N | N |
| 26 | `parameter-object` | D | D | G | G | G | G |
| 27 | `feature-envy` | O | O | O | G | O | O |
| 28 | `god-class` | O | O | O | G | O | O |
| 29 | `lcom` | O | E | E | E | E | E |
| 30 | `isp-fat-interface` | O | O | N | E | O | O |
| 31 | `remove-middle-man` | O | O | O | O | O | O |
| 32 | `single-call-site-delegation` | O | O | O | O | O | O |
| 33 | `remove-setting-method` | O | O | O | G | O | O |
| 34 | `encapsulate-variable` | D | G | G | G | G | G |
| 35 | `extract-superclass` | D | G | G | G | G | G |
| 36 | `pull-up-method` | D | D | D | G | D | D |
| 37 | `pull-up-constructor-body` | N | D | D | G | D | D |
| 38 | `pull-up-field` | D | G | N | G | G | G |
| 39 | `push-down-method` | D | G | G | G | G | G |
| 40 | `push-down-field` | D | G | G | G | G | G |
| 41 | `remove-subclass` | D | D | D | G | G | G |
| 42 | `collapse-hierarchy` | D | G | G | G | G | G |
| 43 | `unreferenced-private-symbol` | O | O | O | O | O | O |
| 44 | `structural` | O | O | O | O | O | O |

Totals over 44 families and 264 cells: D 76, O 99, G 41, E 28, N 20.

## Registered names

| Family | Names by language |
|---|---|
| `syntax-rules` | Go: `syntax-rules-go`; TypeScript: `syntax-rules-typescript`, `syntax-rules-tsx`; JavaScript: `syntax-rules-javascript`; Python: `syntax-rules-python`; Java: `syntax-rules-java`; Kotlin: `syntax-rules-kotlin` |
| `syntax-rules-conditional` | Go: `syntax-rules-go`; TypeScript: `syntax-rules-typescript`, `syntax-rules-tsx`; JavaScript: `syntax-rules-javascript`; Python: `syntax-rules-python`; Java: `syntax-rules-java`; Kotlin: `syntax-rules-kotlin` |
| `comment-quality` | Go: `comment-quality-go`; TypeScript: `comment-quality-typescript`, `comment-quality-tsx`; JavaScript: `comment-quality-javascript`; Python: `comment-quality-python`; Java: `comment-quality-java`; Kotlin: `comment-quality-kotlin` |
| `file-size` | Go: `go-file-size`; TypeScript: `typescript-file-size`, `tsx-file-size`; JavaScript: `javascript-file-size`; Python: `python-file-size`; Java: `java-file-size`; Kotlin: `kotlin-file-size` |
| `duplicate-code` | Go: `duplicate-code`, `duplicate-code-cross-file`; TypeScript: `duplicate-code`, `duplicate-code-cross-file`; JavaScript: `duplicate-code`, `duplicate-code-cross-file`; Python: `duplicate-code`, `duplicate-code-cross-file`; Java: `duplicate-code`, `duplicate-code-cross-file`; Kotlin: `duplicate-code`, `duplicate-code-cross-file` |
| `duplicate-code-fuzzy` | Go: `duplicate-code-fuzzy`; TypeScript: `duplicate-code-fuzzy`; JavaScript: `duplicate-code-fuzzy`; Python: `duplicate-code-fuzzy`; Java: `duplicate-code-fuzzy`; Kotlin: `duplicate-code-fuzzy` |
| `inline-ignore` | Go: `inline-ignore`; TypeScript: `inline-ignore`; JavaScript: `inline-ignore`; Python: `inline-ignore`; Java: `inline-ignore`; Kotlin: `inline-ignore` |
| `api-compat` | Go: `api-compat-go`; TypeScript: `api-compat-typescript`, `api-compat-tsx`; JavaScript: `api-compat-javascript`; Python: `api-compat-python`; Java: `api-compat-java`; Kotlin: `api-compat-kotlin` |
| `sentinel-return` | TypeScript: `sentinel-return-typescript`; JavaScript: `sentinel-return-javascript`; Python: `sentinel-return-python`; Java: `sentinel-return-java`; Kotlin: `sentinel-return-kotlin` |
| `test-no-assertion` | Go: `test-no-assertion-go`; TypeScript: `test-no-assertion-typescript`; JavaScript: `test-no-assertion-javascript`; Python: `test-no-assertion-python`; Java: `test-no-assertion-java`; Kotlin: `test-no-assertion-kotlin` |
| `ignored-error` | Go: `go-ignored-error`; TypeScript: `typescript-ignored-error`; JavaScript: `javascript-ignored-error`; Python: `python-ignored-error`; Java: `java-ignored-error`; Kotlin: `kotlin-ignored-error` |
| `error-context` | Go: `go-error-context`; TypeScript: `typescript-error-context`; JavaScript: `javascript-error-context`; Python: `python-error-context`; Java: `java-error-context`; Kotlin: `kotlin-error-context` |
| `lost-exception-cause` | TypeScript: `typescript-lost-exception-cause`; JavaScript: `javascript-lost-exception-cause`; Python: `python-lost-exception-cause`; Java: `java-lost-exception-cause`; Kotlin: `kotlin-lost-exception-cause` |
| `swallowed-interrupt` | Java: `java-swallowed-interrupt` |
| `file-complexity` | Go: `file-complexity`; TypeScript: `file-complexity-typescript`; JavaScript: `file-complexity-javascript`; Python: `file-complexity-python`; Java: `file-complexity-java`; Kotlin: `file-complexity-kotlin` |
| `primitive-obsession` | Go: `primitive-obsession`; TypeScript: `primitive-obsession-typescript`; Java: `primitive-obsession-java`; Kotlin: `primitive-obsession-kotlin` |
| `bulk-fetch-linear-scan` | Go: `go-bulk-fetch-linear-scan`; TypeScript: `bulk-fetch-linear-scan-typescript`; JavaScript: `bulk-fetch-linear-scan-javascript`; Python: `bulk-fetch-linear-scan-python`; Java: `bulk-fetch-linear-scan-java`; Kotlin: `bulk-fetch-linear-scan-kotlin` |
| `table-driven-test` | Go: `go-table-driven-test-candidate` |
| `split-loop` | Go: `split-loop-go`; TypeScript: `split-loop-typescript`; JavaScript: `split-loop-javascript`; Python: `split-loop-python`; Java: `split-loop-java`; Kotlin: `split-loop-kotlin` |
| `type-switch` | Go: `go-type-switch-density`, `go-type-switch-clustering` |
| `introduce-special-case` | Go: `introduce-special-case` |
| `encapsulate-collection` | Go: `go-encapsulate-collection` |
| `blank-imports` | Go: `go-blank-imports` |
| `package-size` | Go: `go-package-size`; TypeScript: `package-size-typescript`; JavaScript: `package-size-javascript`; Python: `package-size-python`; Java: `package-size-java`; Kotlin: `package-size-kotlin` |
| `package-focus` | Go: `go-package-focus` |
| `parameter-object` | Go: `parameter-object`; TypeScript: `parameter-object` |
| `feature-envy` | Go: `feature-envy`; TypeScript: `feature-envy`; JavaScript: `feature-envy`; Java: `feature-envy`; Kotlin: `feature-envy` |
| `god-class` | Go: `god-class`; TypeScript: `god-class`; JavaScript: `god-class`; Java: `god-class`; Kotlin: `god-class` |
| `lcom` | Go: `lcom` |
| `isp-fat-interface` | Go: `isp-fat-interface`; TypeScript: `isp-fat-interface-typescript`; Java: `isp-fat-interface-java`; Kotlin: `isp-fat-interface-kotlin` |
| `remove-middle-man` | Go: `remove-middle-man`; TypeScript: `remove-middle-man`; JavaScript: `remove-middle-man`; Python: `remove-middle-man-python`; Java: `remove-middle-man-java`; Kotlin: `remove-middle-man-kotlin` |
| `single-call-site-delegation` | Go: `single-call-site-delegation`; TypeScript: `single-call-site-delegation`; JavaScript: `single-call-site-delegation`; Python: `single-call-site-delegation-python`; Java: `single-call-site-delegation-java`; Kotlin: `single-call-site-delegation-kotlin` |
| `remove-setting-method` | Go: `remove-setting-method`; TypeScript: `remove-setting-method`; JavaScript: `remove-setting-method`; Java: `remove-setting-method`; Kotlin: `remove-setting-method` |
| `encapsulate-variable` | Go: `go-encapsulate-variable` |
| `extract-superclass` | Go: `extract-superclass` |
| `pull-up-method` | Go: `pull-up-method`; TypeScript: `pull-up-method`; JavaScript: `pull-up-method`; Java: `pull-up-method`; Kotlin: `pull-up-method` |
| `pull-up-constructor-body` | TypeScript: `pull-up-constructor-body`; JavaScript: `pull-up-constructor-body`; Java: `pull-up-constructor-body`; Kotlin: `pull-up-constructor-body` |
| `pull-up-field` | Go: `pull-up-field` |
| `push-down-method` | Go: `push-down-method` |
| `push-down-field` | Go: `push-down-field` |
| `remove-subclass` | Go: `remove-subclass`; TypeScript: `remove-subclass`; JavaScript: `remove-subclass` |
| `collapse-hierarchy` | Go: `collapse-hierarchy` |
| `unreferenced-private-symbol` | Go: `unreferenced-private-symbol`; TypeScript: `unreferenced-private-symbol`; JavaScript: `unreferenced-private-symbol`; Python: `unreferenced-private-symbol-python`; Java: `unreferenced-private-symbol-java`; Kotlin: `unreferenced-private-symbol-kotlin` |
| `structural` | Go: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`; TypeScript: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`; JavaScript: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`; Python: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`; Java: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`; Kotlin: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling` |

## Gaps and exclusions

| Family | Language | Status |
|---|---|---|
| `sentinel-return` | Go | Not applicable: Go returns an error value and has no catch block, so there is no sentinel return inside one. |
| `lost-exception-cause` | Go | Not applicable: Go has no exception cause chain; wrapping an error is covered by `go-error-context`. |
| `swallowed-interrupt` | Go | Not applicable: This language has no checked thread-interrupt exception that a catch block can swallow. |
| `swallowed-interrupt` | TypeScript | Not applicable: This language has no checked thread-interrupt exception that a catch block can swallow. |
| `swallowed-interrupt` | JavaScript | Not applicable: This language has no checked thread-interrupt exception that a catch block can swallow. |
| `swallowed-interrupt` | Python | Not applicable: This language has no checked thread-interrupt exception that a catch block can swallow. |
| `swallowed-interrupt` | Kotlin | Evidence gate: T4.1a |
| `primitive-obsession` | JavaScript | Not applicable: JavaScript has no declared parameter or field types, so there is no primitive type to flag. |
| `primitive-obsession` | Python | Evidence gate: T4.1b |
| `table-driven-test` | TypeScript | Evidence gate: T4.1c |
| `table-driven-test` | JavaScript | Evidence gate: T4.1c |
| `table-driven-test` | Python | Evidence gate: T4.1c |
| `table-driven-test` | Java | Evidence gate: T4.1c |
| `table-driven-test` | Kotlin | Evidence gate: T4.1c |
| `type-switch` | TypeScript | Evidence gate: T4.1d |
| `type-switch` | JavaScript | Evidence gate: T4.1d |
| `type-switch` | Python | Evidence gate: T4.1d |
| `type-switch` | Java | Evidence gate: T4.1d |
| `type-switch` | Kotlin | Evidence gate: T4.1d |
| `introduce-special-case` | TypeScript | Evidence gate: T4.1e |
| `introduce-special-case` | JavaScript | Evidence gate: T4.1e |
| `introduce-special-case` | Python | Evidence gate: T4.1e |
| `introduce-special-case` | Java | Evidence gate: T4.1e |
| `introduce-special-case` | Kotlin | Evidence gate: T4.1e |
| `encapsulate-collection` | TypeScript | Evidence gate: T4.1f |
| `encapsulate-collection` | JavaScript | Evidence gate: T4.1f |
| `encapsulate-collection` | Python | Evidence gate: T4.1f |
| `encapsulate-collection` | Java | Evidence gate: T4.1f |
| `encapsulate-collection` | Kotlin | Evidence gate: T4.1f |
| `blank-imports` | TypeScript | Not applicable: Blank imports are a Go construct; this language has no import-for-side-effect pitfall of this shape. |
| `blank-imports` | JavaScript | Not applicable: Blank imports are a Go construct; this language has no import-for-side-effect pitfall of this shape. |
| `blank-imports` | Python | Not applicable: Blank imports are a Go construct; this language has no import-for-side-effect pitfall of this shape. |
| `blank-imports` | Java | Not applicable: Blank imports are a Go construct; this language has no import-for-side-effect pitfall of this shape. |
| `blank-imports` | Kotlin | Not applicable: Blank imports are a Go construct; this language has no import-for-side-effect pitfall of this shape. |
| `package-focus` | TypeScript | Not applicable: Measures Go package build cost, which has no equivalent in this language's module system. |
| `package-focus` | JavaScript | Not applicable: Measures Go package build cost, which has no equivalent in this language's module system. |
| `package-focus` | Python | Not applicable: Measures Go package build cost, which has no equivalent in this language's module system. |
| `package-focus` | Java | Not applicable: Measures Go package build cost, which has no equivalent in this language's module system. |
| `package-focus` | Kotlin | Not applicable: Measures Go package build cost, which has no equivalent in this language's module system. |
| `parameter-object` | JavaScript | Planned: #298 |
| `parameter-object` | Python | Planned: #298 |
| `parameter-object` | Java | Planned: #298 |
| `parameter-object` | Kotlin | Planned: #298 |
| `feature-envy` | Python | Planned: #298 (Python field data missed the recall bar (T3.2a), so ATFD and TCC have nothing to read.) |
| `god-class` | Python | Planned: #298 (Python field data missed the recall bar (T3.2a), so ATFD and TCC have nothing to read.) |
| `lcom` | TypeScript | Evidence gate: T4.1g |
| `lcom` | JavaScript | Evidence gate: T4.1g |
| `lcom` | Python | Evidence gate: T4.1g |
| `lcom` | Java | Evidence gate: T4.1g |
| `lcom` | Kotlin | Evidence gate: T4.1g |
| `isp-fat-interface` | JavaScript | Not applicable: JavaScript has no interface declarations, so there is no fat interface to split. |
| `isp-fat-interface` | Python | Evidence gate: T4.1h |
| `remove-setting-method` | Python | Planned: #298 |
| `encapsulate-variable` | TypeScript | Planned: #298 |
| `encapsulate-variable` | JavaScript | Planned: #298 |
| `encapsulate-variable` | Python | Planned: #298 |
| `encapsulate-variable` | Java | Planned: #298 |
| `encapsulate-variable` | Kotlin | Planned: #298 |
| `extract-superclass` | TypeScript | Planned: #298 (TS/JS class methods are never exported, so the model prunes them and the check never fires) |
| `extract-superclass` | JavaScript | Planned: #298 (TS/JS class methods are never exported, so the model prunes them and the check never fires) |
| `extract-superclass` | Python | Planned: #298 (Python attribute access is not extracted (`field_accesses` is off for Python in language_caps), so the field-data checks cannot see it) |
| `extract-superclass` | Java | Planned: #298 (Ported in T3.6c/T3.6e with per-language engine tests; the default scope excludes this language until a corpus run lifts it) |
| `extract-superclass` | Kotlin | Planned: #298 (Ported in T3.6c/T3.6e with per-language engine tests; the default scope excludes this language until a corpus run lifts it) |
| `pull-up-method` | Python | Planned: #298 (Ported in T3.6g/T3.6h; the default scope excludes this language until a corpus run lifts it) |
| `pull-up-constructor-body` | Go | Not applicable: Go has no constructors or inheritance, so there is no constructor body to pull up. |
| `pull-up-constructor-body` | Python | Planned: #298 (Ported in T3.6g/T3.6h; the default scope excludes this language until a corpus run lifts it) |
| `pull-up-field` | TypeScript | Planned: #298 (Ported in T3.6c/T3.6e with per-language engine tests; the default scope excludes this language until a corpus run lifts it) |
| `pull-up-field` | JavaScript | Not applicable: JavaScript fields carry no declared type text, and pull-up-field only matches a name together with its type, so it can never fire. |
| `pull-up-field` | Python | Planned: #298 (Python attribute access is not extracted (`field_accesses` is off for Python in language_caps), so the field-data checks cannot see it) |
| `pull-up-field` | Java | Planned: #298 (Ported in T3.6c/T3.6e with per-language engine tests; the default scope excludes this language until a corpus run lifts it) |
| `pull-up-field` | Kotlin | Planned: #298 (Ported in T3.6c/T3.6e with per-language engine tests; the default scope excludes this language until a corpus run lifts it) |
| `push-down-method` | TypeScript | Planned: #298 (TS/JS class methods are never exported, so the model prunes them and the check never fires) |
| `push-down-method` | JavaScript | Planned: #298 (TS/JS class methods are never exported, so the model prunes them and the check never fires) |
| `push-down-method` | Python | Planned: #298 (Ported in T3.6g/T3.6h; excluded by default scope. Only public methods survive the model's exported-only prune (Java `public`, Python no leading underscore), so most methods are never seen) |
| `push-down-method` | Java | Planned: #298 (Ported in T3.6g/T3.6h; excluded by default scope. Only public methods survive the model's exported-only prune (Java `public`, Python no leading underscore), so most methods are never seen) |
| `push-down-method` | Kotlin | Planned: #298 (Ported in T3.6g/T3.6h; the default scope excludes this language until a corpus run lifts it) |
| `push-down-field` | TypeScript | Planned: #298 (Ported in T3.6c/T3.6e with per-language engine tests; the default scope excludes this language until a corpus run lifts it) |
| `push-down-field` | JavaScript | Planned: #298 (Ported in T3.6c/T3.6e with per-language engine tests; the default scope excludes this language until a corpus run lifts it) |
| `push-down-field` | Python | Planned: #298 (Python attribute access is not extracted (`field_accesses` is off for Python in language_caps), so the field-data checks cannot see it) |
| `push-down-field` | Java | Planned: #298 (Ported in T3.6c/T3.6e with per-language engine tests; the default scope excludes this language until a corpus run lifts it) |
| `push-down-field` | Kotlin | Planned: #298 (Ported in T3.6c/T3.6e with per-language engine tests; the default scope excludes this language until a corpus run lifts it) |
| `remove-subclass` | Python | Planned: #298 (Ported in T3.6g/T3.6h; the default scope excludes this language until a corpus run lifts it) |
| `remove-subclass` | Java | Planned: #298 (Ported in T3.6g/T3.6h; the default scope excludes this language until a corpus run lifts it) |
| `remove-subclass` | Kotlin | Planned: #298 (Ported in T3.6g/T3.6h; the default scope excludes this language until a corpus run lifts it) |
| `collapse-hierarchy` | TypeScript | Planned: #298 (TS/JS class methods are never exported, so the model prunes them and the check never fires) |
| `collapse-hierarchy` | JavaScript | Planned: #298 (TS/JS class methods are never exported, so the model prunes them and the check never fires) |
| `collapse-hierarchy` | Python | Planned: #298 (Ported in T3.6g/T3.6h; excluded by default scope. Only public methods survive the model's exported-only prune (Java `public`, Python no leading underscore), so most methods are never seen) |
| `collapse-hierarchy` | Java | Planned: #298 (Ported in T3.6g/T3.6h; excluded by default scope. Only public methods survive the model's exported-only prune (Java `public`, Python no leading underscore), so most methods are never seen) |
| `collapse-hierarchy` | Kotlin | Planned: #298 (Ported in T3.6g/T3.6h; the default scope excludes this language until a corpus run lifts it) |

## Names outside the table

| Name | Reason |
|---|---|
| `api-compat-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `bulk-fetch-linear-scan-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `comment-quality-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `extract-superclass-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `feature-envy-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `file-complexity-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `isp-fat-interface-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `lost-error-cause-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `package-size-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `parameter-object-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `primitive-obsession-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `pull-up-method-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `remove-middle-man-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `remove-setting-method-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `rust-error-context` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `rust-file-size` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `rust-ignored-error` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `sentinel-return-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `single-call-site-delegation-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `split-loop-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `syntax-rules-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `table-driven-test-candidate-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `test-no-assertion-rust` | Rust-only name; Rust has its own guard in `rust_parity.rs`. |
| `bash-file-size` | Bash is outside the gap table (open question Q3): it has no types or error idiom, so only these names apply. |
| `comment-quality-bash` | Bash is outside the gap table (open question Q3): it has no types or error idiom, so only these names apply. |
| `syntax-rules-bash` | Bash is outside the gap table (open question Q3): it has no types or error idiom, so only these names apply. |
| `ai-vocabulary-density` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `claude-skill-dangling-symlink` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `claude-skill-frontmatter` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `claude-skill-xref` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `content-rules` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `em-dash-overuse` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `filler-phrase-density` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `formulaic-ai-openers` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `go-package-size-hook` | Hook-only twin of `go-package-size`, which carries the Go cell of the package-size row. |
| `hollow-qualifier-phrasing` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `markdown-link-integrity` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `missing-paragraph-break` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `naming-rules` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `repetitive-sentence-structure` | Language-agnostic; it checks documents or configuration, not one language's source. |
| `sentence-length-uniformity` | Language-agnostic; it checks documents or configuration, not one language's source. |
