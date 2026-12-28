# Language parity

Last verified: 2026-12-27

Which check families serve each language besides Rust. This page is generated from `src/language_parity.rs` (run `cargo test language_parity::tests::bless_doc -- --ignored` to rewrite it); `cargo test language_parity` fails if it drifts from the table or if a registered check has no row. Rust has its own page, [rust-parity.md](rust-parity.md).

Codes: `D` default on, `O` registered but off by default, `G` a port that is not built yet (tracked by the umbrella issue until Task T5.4), `E` an analogue that needs evidence before anyone builds it, `N` not applicable (reason below). `D` and `O` are derived from the check registry, not stored. Cells for the shared whole-repo checks (rows 24 to 43) and the Go type-switch cell (row 20) come from the extractor capability table and are confirmed by per-language fixtures (`testdata/language-parity-model/`, Task T0.3g). `syntax-rules-go` is `D` at name level only: 8 of its 10 Go rules are opt-in through `enable_rules` (#299, #300, #309).

## Matrix

| # | Family | Go | TypeScript | JavaScript | Python | Java | Kotlin |
|---|---|---|---|---|---|---|---|
| 1 | `syntax-rules` | D | D | D | D | D | D |
| 2 | `syntax-rules-conditional` | D | G | G | G | G | G |
| 3 | `comment-quality` | D | D | D | D | D | D |
| 4 | `file-size` | D | D | D | D | D | D |
| 5 | `duplicate-code` | D | D | D | D | D | D |
| 6 | `duplicate-code-fuzzy` | O | O | O | O | O | O |
| 7 | `inline-ignore` | D | D | D | D | D | D |
| 8 | `api-compat` | D | D | D | D | G | G |
| 9 | `sentinel-return` | N | O | D | O | D | D |
| 10 | `test-no-assertion` | O | G | G | O | G | O |
| 11 | `ignored-error` | D | G | G | G | O | G |
| 12 | `error-context` | D | G | G | G | D | G |
| 13 | `lost-exception-cause` | N | G | G | G | O | G |
| 14 | `swallowed-interrupt` | N | N | N | N | O | E |
| 15 | `file-complexity` | D | G | G | G | G | G |
| 16 | `primitive-obsession` | D | G | N | E | G | G |
| 17 | `bulk-fetch-linear-scan` | D | G | G | G | G | G |
| 18 | `table-driven-test` | D | E | E | E | E | E |
| 19 | `split-loop` | O | G | G | G | G | G |
| 20 | `type-switch` | D | E | E | E | E | E |
| 21 | `introduce-special-case` | D | E | E | E | E | E |
| 22 | `encapsulate-collection` | D | E | E | E | E | E |
| 23 | `blank-imports` | D | N | N | N | N | N |
| 24 | `package-size` | D | G | G | G | G | G |
| 25 | `package-focus` | O | N | N | N | N | N |
| 26 | `parameter-object` | D | D | G | G | G | G |
| 27 | `feature-envy` | O | G | G | G | G | G |
| 28 | `god-class` | O | G | G | G | G | G |
| 29 | `lcom` | O | E | E | E | E | E |
| 30 | `isp-fat-interface` | O | G | N | E | G | G |
| 31 | `remove-middle-man` | O | O | O | G | G | G |
| 32 | `single-call-site-delegation` | O | O | O | G | G | G |
| 33 | `remove-setting-method` | O | G | G | G | G | G |
| 34 | `encapsulate-variable` | D | G | G | G | G | G |
| 35 | `extract-superclass` | D | G | G | G | G | G |
| 36 | `pull-up-method` | D | D | D | G | D | D |
| 37 | `pull-up-constructor-body` | N | D | D | G | D | D |
| 38 | `pull-up-field` | D | G | G | G | G | G |
| 39 | `push-down-method` | D | G | G | G | G | G |
| 40 | `push-down-field` | D | G | G | G | G | G |
| 41 | `remove-subclass` | D | D | D | G | G | G |
| 42 | `collapse-hierarchy` | D | G | G | G | G | G |
| 43 | `unreferenced-private-symbol` | O | O | O | G | G | G |
| 44 | `structural` | O | O | O | O | O | O |

Totals over 44 families and 264 cells: D 70, O 36, G 111, E 28, N 19.

## Registered names

| Family | Names by language |
|---|---|
| `syntax-rules` | Go: `syntax-rules-go`; TypeScript: `syntax-rules-typescript`, `syntax-rules-tsx`; JavaScript: `syntax-rules-javascript`; Python: `syntax-rules-python`; Java: `syntax-rules-java`; Kotlin: `syntax-rules-kotlin` |
| `syntax-rules-conditional` | Go: `syntax-rules-go` |
| `comment-quality` | Go: `comment-quality-go`; TypeScript: `comment-quality-typescript`, `comment-quality-tsx`; JavaScript: `comment-quality-javascript`; Python: `comment-quality-python`; Java: `comment-quality-java`; Kotlin: `comment-quality-kotlin` |
| `file-size` | Go: `go-file-size`; TypeScript: `typescript-file-size`, `tsx-file-size`; JavaScript: `javascript-file-size`; Python: `python-file-size`; Java: `java-file-size`; Kotlin: `kotlin-file-size` |
| `duplicate-code` | Go: `duplicate-code`, `duplicate-code-cross-file`; TypeScript: `duplicate-code`, `duplicate-code-cross-file`; JavaScript: `duplicate-code`, `duplicate-code-cross-file`; Python: `duplicate-code`, `duplicate-code-cross-file`; Java: `duplicate-code`, `duplicate-code-cross-file`; Kotlin: `duplicate-code`, `duplicate-code-cross-file` |
| `duplicate-code-fuzzy` | Go: `duplicate-code-fuzzy`; TypeScript: `duplicate-code-fuzzy`; JavaScript: `duplicate-code-fuzzy`; Python: `duplicate-code-fuzzy`; Java: `duplicate-code-fuzzy`; Kotlin: `duplicate-code-fuzzy` |
| `inline-ignore` | Go: `inline-ignore`; TypeScript: `inline-ignore`; JavaScript: `inline-ignore`; Python: `inline-ignore`; Java: `inline-ignore`; Kotlin: `inline-ignore` |
| `api-compat` | Go: `api-compat-go`; TypeScript: `api-compat-typescript`, `api-compat-tsx`; JavaScript: `api-compat-javascript`; Python: `api-compat-python` |
| `sentinel-return` | TypeScript: `sentinel-return-typescript`; JavaScript: `sentinel-return-javascript`; Python: `sentinel-return-python`; Java: `sentinel-return-java`; Kotlin: `sentinel-return-kotlin` |
| `test-no-assertion` | Go: `test-no-assertion-go`; Python: `test-no-assertion-python`; Kotlin: `test-no-assertion-kotlin` |
| `ignored-error` | Go: `go-ignored-error`; Java: `java-ignored-error` |
| `error-context` | Go: `go-error-context`; Java: `java-error-context` |
| `lost-exception-cause` | Java: `java-lost-exception-cause` |
| `swallowed-interrupt` | Java: `java-swallowed-interrupt` |
| `file-complexity` | Go: `file-complexity` |
| `primitive-obsession` | Go: `primitive-obsession` |
| `bulk-fetch-linear-scan` | Go: `go-bulk-fetch-linear-scan` |
| `table-driven-test` | Go: `go-table-driven-test-candidate` |
| `split-loop` | Go: `split-loop-go` |
| `type-switch` | Go: `go-type-switch-density`, `go-type-switch-clustering` |
| `introduce-special-case` | Go: `introduce-special-case` |
| `encapsulate-collection` | Go: `go-encapsulate-collection` |
| `blank-imports` | Go: `go-blank-imports` |
| `package-size` | Go: `go-package-size` |
| `package-focus` | Go: `go-package-focus` |
| `parameter-object` | Go: `parameter-object`; TypeScript: `parameter-object` |
| `feature-envy` | Go: `feature-envy` |
| `god-class` | Go: `god-class` |
| `lcom` | Go: `lcom` |
| `isp-fat-interface` | Go: `isp-fat-interface` |
| `remove-middle-man` | Go: `remove-middle-man`; TypeScript: `remove-middle-man`; JavaScript: `remove-middle-man` |
| `single-call-site-delegation` | Go: `single-call-site-delegation`; TypeScript: `single-call-site-delegation`; JavaScript: `single-call-site-delegation` |
| `remove-setting-method` | Go: `remove-setting-method` |
| `encapsulate-variable` | Go: `go-encapsulate-variable` |
| `extract-superclass` | Go: `extract-superclass` |
| `pull-up-method` | Go: `pull-up-method`; TypeScript: `pull-up-method`; JavaScript: `pull-up-method`; Java: `pull-up-method`; Kotlin: `pull-up-method` |
| `pull-up-constructor-body` | TypeScript: `pull-up-constructor-body`; JavaScript: `pull-up-constructor-body`; Java: `pull-up-constructor-body`; Kotlin: `pull-up-constructor-body` |
| `pull-up-field` | Go: `pull-up-field` |
| `push-down-method` | Go: `push-down-method` |
| `push-down-field` | Go: `push-down-field` |
| `remove-subclass` | Go: `remove-subclass`; TypeScript: `remove-subclass`; JavaScript: `remove-subclass` |
| `collapse-hierarchy` | Go: `collapse-hierarchy` |
| `unreferenced-private-symbol` | Go: `unreferenced-private-symbol`; TypeScript: `unreferenced-private-symbol`; JavaScript: `unreferenced-private-symbol` |
| `structural` | Go: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`; TypeScript: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`; JavaScript: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`; Python: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`; Java: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`; Kotlin: `import-cycles`, `instability`, `layering`, `coupling`, `component-deps`, `dip-concrete-coupling` |

## Gaps and exclusions

| Family | Language | Status |
|---|---|---|
| `syntax-rules-conditional` | TypeScript | Planned: #298 |
| `syntax-rules-conditional` | JavaScript | Planned: #298 |
| `syntax-rules-conditional` | Python | Planned: #298 |
| `syntax-rules-conditional` | Java | Planned: #298 |
| `syntax-rules-conditional` | Kotlin | Planned: #298 |
| `api-compat` | Java | Planned: #298 |
| `api-compat` | Kotlin | Planned: #298 |
| `sentinel-return` | Go | Not applicable: Go returns an error value and has no catch block, so there is no sentinel return inside one. |
| `test-no-assertion` | TypeScript | Planned: #298 |
| `test-no-assertion` | JavaScript | Planned: #298 |
| `test-no-assertion` | Java | Planned: #298 |
| `ignored-error` | TypeScript | Planned: #298 |
| `ignored-error` | JavaScript | Planned: #298 |
| `ignored-error` | Python | Planned: #298 |
| `ignored-error` | Kotlin | Planned: #298 |
| `error-context` | TypeScript | Planned: #298 |
| `error-context` | JavaScript | Planned: #298 |
| `error-context` | Python | Planned: #298 |
| `error-context` | Kotlin | Planned: #298 |
| `lost-exception-cause` | Go | Not applicable: Go has no exception cause chain; wrapping an error is covered by `go-error-context`. |
| `lost-exception-cause` | TypeScript | Planned: #298 |
| `lost-exception-cause` | JavaScript | Planned: #298 |
| `lost-exception-cause` | Python | Planned: #298 |
| `lost-exception-cause` | Kotlin | Planned: #298 |
| `swallowed-interrupt` | Go | Not applicable: This language has no checked thread-interrupt exception that a catch block can swallow. |
| `swallowed-interrupt` | TypeScript | Not applicable: This language has no checked thread-interrupt exception that a catch block can swallow. |
| `swallowed-interrupt` | JavaScript | Not applicable: This language has no checked thread-interrupt exception that a catch block can swallow. |
| `swallowed-interrupt` | Python | Not applicable: This language has no checked thread-interrupt exception that a catch block can swallow. |
| `swallowed-interrupt` | Kotlin | Evidence gate: T4.1a |
| `file-complexity` | TypeScript | Planned: #298 |
| `file-complexity` | JavaScript | Planned: #298 |
| `file-complexity` | Python | Planned: #298 |
| `file-complexity` | Java | Planned: #298 |
| `file-complexity` | Kotlin | Planned: #298 |
| `primitive-obsession` | TypeScript | Planned: #298 |
| `primitive-obsession` | JavaScript | Not applicable: JavaScript has no declared parameter or field types, so there is no primitive type to flag. |
| `primitive-obsession` | Python | Evidence gate: T4.1b |
| `primitive-obsession` | Java | Planned: #298 |
| `primitive-obsession` | Kotlin | Planned: #298 |
| `bulk-fetch-linear-scan` | TypeScript | Planned: #298 |
| `bulk-fetch-linear-scan` | JavaScript | Planned: #298 |
| `bulk-fetch-linear-scan` | Python | Planned: #298 |
| `bulk-fetch-linear-scan` | Java | Planned: #298 |
| `bulk-fetch-linear-scan` | Kotlin | Planned: #298 |
| `table-driven-test` | TypeScript | Evidence gate: T4.1c |
| `table-driven-test` | JavaScript | Evidence gate: T4.1c |
| `table-driven-test` | Python | Evidence gate: T4.1c |
| `table-driven-test` | Java | Evidence gate: T4.1c |
| `table-driven-test` | Kotlin | Evidence gate: T4.1c |
| `split-loop` | TypeScript | Planned: #298 |
| `split-loop` | JavaScript | Planned: #298 |
| `split-loop` | Python | Planned: #298 |
| `split-loop` | Java | Planned: #298 |
| `split-loop` | Kotlin | Planned: #298 |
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
| `package-size` | TypeScript | Planned: #298 |
| `package-size` | JavaScript | Planned: #298 |
| `package-size` | Python | Planned: #298 |
| `package-size` | Java | Planned: #298 |
| `package-size` | Kotlin | Planned: #298 |
| `package-focus` | TypeScript | Not applicable: Measures Go package build cost, which has no equivalent in this language's module system. |
| `package-focus` | JavaScript | Not applicable: Measures Go package build cost, which has no equivalent in this language's module system. |
| `package-focus` | Python | Not applicable: Measures Go package build cost, which has no equivalent in this language's module system. |
| `package-focus` | Java | Not applicable: Measures Go package build cost, which has no equivalent in this language's module system. |
| `package-focus` | Kotlin | Not applicable: Measures Go package build cost, which has no equivalent in this language's module system. |
| `parameter-object` | JavaScript | Planned: #298 |
| `parameter-object` | Python | Planned: #298 |
| `parameter-object` | Java | Planned: #298 |
| `parameter-object` | Kotlin | Planned: #298 |
| `feature-envy` | TypeScript | Planned: #298 |
| `feature-envy` | JavaScript | Planned: #298 |
| `feature-envy` | Python | Planned: #298 |
| `feature-envy` | Java | Planned: #298 |
| `feature-envy` | Kotlin | Planned: #298 |
| `god-class` | TypeScript | Planned: #298 |
| `god-class` | JavaScript | Planned: #298 |
| `god-class` | Python | Planned: #298 |
| `god-class` | Java | Planned: #298 |
| `god-class` | Kotlin | Planned: #298 |
| `lcom` | TypeScript | Evidence gate: T4.1g |
| `lcom` | JavaScript | Evidence gate: T4.1g |
| `lcom` | Python | Evidence gate: T4.1g |
| `lcom` | Java | Evidence gate: T4.1g |
| `lcom` | Kotlin | Evidence gate: T4.1g |
| `isp-fat-interface` | TypeScript | Planned: #298 |
| `isp-fat-interface` | JavaScript | Not applicable: JavaScript has no interface declarations, so there is no fat interface to split. |
| `isp-fat-interface` | Python | Evidence gate: T4.1h |
| `isp-fat-interface` | Java | Planned: #298 |
| `isp-fat-interface` | Kotlin | Planned: #298 |
| `remove-middle-man` | Python | Planned: #298 |
| `remove-middle-man` | Java | Planned: #298 |
| `remove-middle-man` | Kotlin | Planned: #298 |
| `single-call-site-delegation` | Python | Planned: #298 |
| `single-call-site-delegation` | Java | Planned: #298 |
| `single-call-site-delegation` | Kotlin | Planned: #298 |
| `remove-setting-method` | TypeScript | Planned: #298 |
| `remove-setting-method` | JavaScript | Planned: #298 |
| `remove-setting-method` | Python | Planned: #298 |
| `remove-setting-method` | Java | Planned: #298 |
| `remove-setting-method` | Kotlin | Planned: #298 |
| `encapsulate-variable` | TypeScript | Planned: #298 |
| `encapsulate-variable` | JavaScript | Planned: #298 |
| `encapsulate-variable` | Python | Planned: #298 |
| `encapsulate-variable` | Java | Planned: #298 |
| `encapsulate-variable` | Kotlin | Planned: #298 |
| `extract-superclass` | TypeScript | Planned: #298 |
| `extract-superclass` | JavaScript | Planned: #298 |
| `extract-superclass` | Python | Planned: #298 |
| `extract-superclass` | Java | Planned: #298 |
| `extract-superclass` | Kotlin | Planned: #298 |
| `pull-up-method` | Python | Planned: #298 |
| `pull-up-constructor-body` | Go | Not applicable: Go has no constructors or inheritance, so there is no constructor body to pull up. |
| `pull-up-constructor-body` | Python | Planned: #298 |
| `pull-up-field` | TypeScript | Planned: #298 |
| `pull-up-field` | JavaScript | Planned: #298 |
| `pull-up-field` | Python | Planned: #298 |
| `pull-up-field` | Java | Planned: #298 |
| `pull-up-field` | Kotlin | Planned: #298 |
| `push-down-method` | TypeScript | Planned: #298 (TS/JS class methods are never exported, so the model prunes them and the check never fires) |
| `push-down-method` | JavaScript | Planned: #298 (TS/JS class methods are never exported, so the model prunes them and the check never fires) |
| `push-down-method` | Python | Planned: #298 |
| `push-down-method` | Java | Planned: #298 |
| `push-down-method` | Kotlin | Planned: #298 |
| `push-down-field` | TypeScript | Planned: #298 |
| `push-down-field` | JavaScript | Planned: #298 |
| `push-down-field` | Python | Planned: #298 |
| `push-down-field` | Java | Planned: #298 |
| `push-down-field` | Kotlin | Planned: #298 |
| `remove-subclass` | Python | Planned: #298 |
| `remove-subclass` | Java | Planned: #298 |
| `remove-subclass` | Kotlin | Planned: #298 |
| `collapse-hierarchy` | TypeScript | Planned: #298 (TS/JS class methods are never exported, so the model prunes them and the check never fires) |
| `collapse-hierarchy` | JavaScript | Planned: #298 (TS/JS class methods are never exported, so the model prunes them and the check never fires) |
| `collapse-hierarchy` | Python | Planned: #298 |
| `collapse-hierarchy` | Java | Planned: #298 |
| `collapse-hierarchy` | Kotlin | Planned: #298 |
| `unreferenced-private-symbol` | Python | Planned: #298 |
| `unreferenced-private-symbol` | Java | Planned: #298 |
| `unreferenced-private-symbol` | Kotlin | Planned: #298 |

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
