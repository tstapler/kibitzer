# Research: FEATURES — check x language coverage matrix (Rust column)

**Date**: 2026-11-14. **Build**: `cargo build` of master at `ba62829` (v0.1.30), `target/debug/kibitzer`.

Confidence labels: **VERIFIED** = I ran `kibitzer check native|architecture` on a Rust fixture and saw output (fixtures in the session scratchpad, not committed). **READ** = read from source; the cited path states the gate. **INFERRED** = follows from a shared code path I verified, but I did not run that exact check.

Caveat on empty output: a silent run on a Rust fixture is not proof of "unsupported". For every Go-only checker I cite the source gate (`fn language() -> Some(Language::Go)` or an equivalent) instead.

## 1. Inventory (counts derived by command)

| Fact | Count | How derived |
|---|---|---|
| Default checks (`config::default_checks()`) | **65** | Per-group count of `native_check(`/`whole_repo_check(` calls in `src/config.rs`: core 6, hierarchy 8, go_exception 10, java_exception 7, file_size 11, syntax_rules 9, comment_quality 9, prose 2, claude_kb 3. The 3 `test_quality_checks()` entries are not chained into defaults and are excluded. |
| Registered native `Checker`s | **66** | `kibitzer check list`, excluding the `test-no-assertion (rule)` line. 53 `state: on`, 13 `state: off`. |
| `inventory::submit!` sites | 40 | `grep -rn "inventory::submit" src` (one site can register several checkers: `rules.rs`, `file_size.rs`, `comment_quality.rs`, `sentinel_return.rs`). |
| Default checks that run on `.rs` today | **6** | `duplicate-code`, `duplicate-code-cross-file`, `rust-file-size`, `syntax-rules-rust`, `comment-quality-rust`, `inline-ignore`. Requirements.md said "~7"; the extras (import graph, `magic-literal`) are not separate checks. `syntax-rules-rust` carries 8 of its 10 rules (see 3.2). |
| Whole-repo architecture checkers (`check architecture <name>`) | 6 import-graph + 21 model + 2 declaration = **29** | `architecture_checks::registry()` (6), `model_registry()` (21), `declaration_checks::registry()` (2). `component-deps` is registered but rejected by name in `check architecture` (needs config); not run. |
| Whole-repo checks in `default_checks()` | 12 | 8 hierarchy + `go-package-size` + `parameter-object` + `go-encapsulate-variable` + `go-type-switch-clustering`. |

### 1.1 Why Rust is thin: the four infrastructure gates

Most gaps trace to four shared gates, not to per-check code. Fixing a gate unblocks several checks at once.

| Gate | Where | Rust status |
|---|---|---|
| `Language` of the checker | `fn language()` on each `Checker` (`primitive_obsession.rs:31`, `introduce_special_case.rs:79`, `split_loop.rs:27`, `complexity.rs:42` all return `Some(Language::Go)`) | Per-checker; those four are Go-only by construction. |
| `SymbolNode::params` | `symbol_extract.rs:600` `extract_params`: Go and TS/TSX only | **Not populated for Rust.** Blocks `parameter-object`. |
| Call graph | `symbol_extract.rs:966` `call_graph_supports`: Go, TS, TSX, JS | **No Rust call edges.** Also zeroes `is_pure_delegation`/`is_constant_return` for Rust (`symbol_extract.rs:545-556`). Blocks `list_callers`/`list_callees`, `unreferenced-private-symbol`, `single-call-site-delegation`, `remove-middle-man`, `remove-setting-method`, `push-down-method`, `feature-envy`, `isp-fat-interface`. |
| Field access / struct fields | `symbol_extract.rs:1247` `field_access_supports` and `:1211` `extract_struct_field_types_for_file`: **Go only** | No `self.field` accesses, no struct field model for Rust. Blocks `lcom`, `god-class`, `feature-envy`, `extract-superclass`, `push-down-field`, `pull-up-field`, `encapsulate-variable`. |
| Type relations | `symbol_extract.rs:1679` `type_relation_supports`: Go, TS, TSX, JS, Java, Kotlin. A unit test at `:3172` pins Rust and Python to `false`. | **No `Extends`/`Implements` edges for Rust**, so every hierarchy check and `list_supertypes`/`list_subtypes` is inert. |

What Rust does have in the architecture model: types (`struct`/`enum`/`union`), traits as `Interface` symbols, free functions, `impl` methods with parent type (`rust_impl_type_name`, `symbol_extract.rs:187`), `pub`-visibility export, `end_line`, and a bespoke import-graph resolver (`import_graph.rs:1185-1472`, `crate::`/`self::`/`super::`/`mod` handling).

## 2. Classification key

- **SUPPORTED**: runs on Rust today.
- **N/A**: no sound Rust analogue; reason given.
- **GAP-SHOULD-PORT**: closest Rust analogue named, priority P1 (high) to P3, and estimated false-positive (FP) risk against the project's 40% bar.
- **GAP-DEFER**: a real analogue exists but it is blocked on infrastructure, low value, or opt-in-only for every language.

Priority reflects (value to Rust users) x (low infra cost), not a commitment. FP risk is my estimate from the Go/Java behavior of the same check; it is **UNVERIFIED** until each is backtested per CLAUDE.md.

## 3. The matrix

Column legend: **Def?** = in `default_checks()`. **Langs today** = languages the check really handles, from the gate cited.

### 3.1 Per-file native checks

| Check | Def? | Langs today | Rust cell | Confidence / evidence | Rust analogue, priority, FP risk |
|---|---|---|---|---|---|
| `duplicate-code` | yes | Go TS TSX JS Py Java Kt **Rs** Sh | SUPPORTED | READ `duplicate_code.rs:45-53` globs include `*.rs` | Macro bodies are opaque to line hashing; see edge cases. |
| `duplicate-code-cross-file` | yes | same set | SUPPORTED | READ config.rs core_checks | same |
| `duplicate-code-fuzzy` | no (opt-in) | same set | SUPPORTED | READ `kibitzer check list` globs | opt-in everywhere |
| `rust-file-size` | yes | one per language | SUPPORTED | READ `file_size.rs:80` LangConfig | |
| `syntax-rules-rust` (8 of 10 rules) | yes | all 9 languages, two rules Go-only | SUPPORTED, see 3.2 | VERIFIED: fired `long-parameter-list`, `flag-argument`, `deep-nesting`, `unreachable-code`, `decompose-conditional`, `replace-magic-literal` on `c.rs` | |
| `comment-quality-rust` | yes | 9 languages | SUPPORTED | VERIFIED: fired `verbose-comment` x2 and `commented-out-code` on `c.rs` | |
| `inline-ignore` | yes | scope globs include `*.rs` | SUPPORTED | READ `kibitzer check list` globs | |
| `primitive-obsession` | yes | Go only | GAP-SHOULD-PORT | READ `primitive_obsession.rs:31` `Some(Language::Go)` | Params of one primitive type piling up (`fn f(a: String, b: String, c: String)`; also `u64`/`bool`). Priority **P2**, FP **medium**: Rust's newtype culture makes it a valid smell, but it overlaps `long-parameter-list` and `parameter-object`, and `&str` pairs are common (`key, value`). Count only owned/by-value primitives and exclude `self`. |
| `file-complexity` | yes | Go only | GAP-SHOULD-PORT | READ `complexity.rs:42,105,131` hard-codes `lang_config(Language::Go).function_kinds` | Cyclomatic complexity per `function_item`, N+ complex functions per file. Priority **P1** (cheap, language-neutral idea; also feeds `hotspots` and file-complexity docs). FP **medium**: a flat `match` with many arms inflates cyclomatic count; count the `match` as +1 or +arms with a higher threshold. Skip `#[cfg(test)]` modules and `tests/`. |
| `go-blank-imports` | yes | Go only | N/A | READ globs `*.go` | `use foo as _;` is the *required* way to import a trait for its methods; it has no "side-effect import" meaning. |
| `go-ignored-error` | yes | Go only | GAP-SHOULD-PORT | READ globs `*.go` | `let _ = fallible();`, `fallible().ok();`, `Err(_) => {}` empty arm. Priority **P2**. FP **high** (about the highest in this table): `let _ = tx.send(..)`, `let _ = writeln!(s, ..)` into a `String`, `let _ = fs::remove_file` best-effort cleanup are idiomatic. rustc's `unused_must_use` already covers the silent case, so only the explicit-discard forms remain. Likely ships opt-in; restrict to receivers that are not `write!`/`send`. |
| `go-error-context` | yes | Go only | GAP-SHOULD-PORT | READ globs `*.go` | Bare `?` or `.map_err(Into::into)` passthrough in a file that already uses `.context()`/`.with_context()`/`.map_err(|e| ...)` elsewhere. Priority **P2**. FP **medium**: trailing `?` is the norm; the "file already adds context elsewhere" guard (same as Go) is what keeps it narrow. Needs a gate on `anyhow`/`eyre` usage; `thiserror` `#[from]` conversions are fine and must not fire. |
| `go-type-switch-density` | yes | Go only | N/A | READ globs `*.go` | `match` on an `enum` is exhaustive and compiler-checked; the Open/Closed pressure Go's `switch x.(type)` signals is what the enum is for. The analogue (`downcast_ref` chains on `dyn Any`) is rare. |
| `introduce-special-case` | yes | Go only | N/A | READ `introduce_special_case.rs:79` | Repeated nil-check-then-branch has no Rust form: `Option<T>` plus combinators (`unwrap_or_default`, `map_or`) *is* the special-case mechanism. |
| `go-encapsulate-collection` | yes | Go only | N/A | READ globs `*.go` | A getter returning `&Vec<T>` is an immutable borrow; the borrow checker prevents the aliasing the Go check guards. A `&mut Vec<T>` getter is possible but rare and deliberate. |
| `go-bulk-fetch-linear-scan` | yes | Go only | GAP-DEFER | READ globs `*.go` | `list_*()`/`all()` result then `.iter().find(|x| x.id == id)`. Go relies on `List*/GetAll*/FindAll*` naming; Rust naming is less regular. Priority P3, FP **medium-high**. |
| `go-table-driven-test-candidate` | yes | Go only (`*_test.go`) | GAP-DEFER | READ globs | 3+ `#[test] fn` with identical bodies except literals; rstest/`macro_rules!` loops are the fix. Priority P3, FP medium. `duplicate-code-fuzzy` partly covers it. |
| `java-ignored-error` | yes | Java only | GAP-SHOULD-PORT (merged with `go-ignored-error`) | READ globs | Empty `Err(_) => {}` / `if let Err(_) = x {}` arm with no comment. One Rust checker covers both rows. |
| `java-error-context` | yes | Java only | GAP-SHOULD-PORT (merged with `go-error-context`) | READ globs | see `go-error-context` |
| `java-swallowed-interrupt` | yes | Java only | N/A | READ globs | No `InterruptedException`; thread interruption is not a Rust concept. |
| `java-lost-exception-cause` | yes | Java only | GAP-SHOULD-PORT | READ globs | `.map_err(|_| MyError::X)` or `Err(_) => return Err(MyError::X)` that drops the source error when `MyError` has no `source`. Priority **P2**. FP **medium**: deliberately opaque errors are common at API edges. |
| `sentinel-return-java` / `-kotlin` / `-javascript` | yes | one per language | see next row | READ `sentinel_return.rs` macro `sentinel_checker!` | |
| `sentinel-return-typescript` / `-python` | no (opt-in, above FP bar) | TS / Py | see next row | READ `kibitzer check list` `state: off` | |
| `sentinel-return-rust` (new) | n/a | none | GAP-SHOULD-PORT | READ: no `sentinel_return_rust.rs` exists | `return -1` / `return 0` / `usize::MAX` / `None` inside an `Err(_)` arm or `unwrap_or(-1)` in a function whose return type is a bare integer. Priority **P2**, FP **high** for `None`/`0` (`Err(_) => return None` is idiomatic in `Option` fns). Ship opt-in like TS/Python unless a backtest shows < 40%; restrict to numeric sentinels. Requirements.md names this explicitly. |
| `split-loop-go` | no (opt-in) | Go only | GAP-DEFER | READ `split_loop.rs:27` | `for` body with independent accumulators; Rust's iterator adaptors and `fold` make the pattern rarer. Opt-in even for Go; P3. |
| `test-no-assertion-{go,python,kotlin}` | no (opt-in, ADR-004) | Go Py Kt | GAP-DEFER | READ `test_no_assertion.rs:30` `SUPPORTED` | `#[test]` fn with no `assert*!`, `?`-returning `Result`, or `#[should_panic]`. `src/test_code/rust.rs` already models Rust test functions, so infra exists. Opt-in group has no default decision (G1); P3. |
| `markdown-link-integrity` | yes | markdown | N/A | READ globs `*.md` | Non-code. |
| `repetitive-sentence-structure`, `missing-paragraph-break` | yes | markdown | N/A | READ | Non-code. |
| Opt-in prose: `ai-vocabulary-density`, `filler-phrase-density`, `formulaic-ai-openers`, `sentence-length-uniformity`, `em-dash-overuse`, `hollow-qualifier-phrasing` | no | markdown | N/A | READ | Non-code. |
| `claude-skill-frontmatter`, `claude-skill-xref`, `claude-skill-dangling-symlink` | yes | `.claude/**` | N/A | READ | Non-code. |

### 3.2 `syntax-rules-<lang>` sub-rules (one checker, ten rules)

| Rule | Rust | Evidence |
|---|---|---|
| `long-function`, `deep-nesting`, `long-parameter-list`, `flag-argument`, `unreachable-code`, `replace-magic-literal`, `extract-variable`, `decompose-conditional` | SUPPORTED | `rules.rs:1384-1436` `rust_lang_config`; VERIFIED firing for 6 of the 8 (`long-function` and `extract-variable` were not exercised by my fixture; both READ-supported). |
| `consolidate-conditional` | **GAP-DEFER** | Gated `if self.lang == Language::Go` at `rules.rs:1603` -> `walk_go_conditional_smells`. VERIFIED: two consecutive `if x { return 5; }` guards in `c.rs` produced no finding. Rust analogue exists (consecutive `if c { return v; }`); P3, FP medium (nil-guard-pair class was already "debatable" in Go's backtest). |
| `remove-control-flag` | **GAP-DEFER** | Same Go-only gate. VERIFIED: `let mut done = false; while !done { done = true; }` produced no finding. Rust analogue valid (`loop`/`while` plus a bool); P3, FP low (Go backtest: 8 hits across 4 repos, all valid). |

### 3.3 Whole-repo checks in `default_checks()`

| Check | Def? | Langs today | Rust cell | Confidence / evidence | Rust analogue, priority, FP risk |
|---|---|---|---|---|---|
| `remove-subclass` | yes | Go, TS/JS (docs; needs `Extends` edges + `is_constant_return`) | N/A | READ `symbol_extract.rs:1679` (no Rust relations); `docs/hierarchy-cleanup-checks.md` | No inheritance. A supertrait leaf whose methods all return constants is not a meaningful smell. |
| `extract-superclass` | yes | Go only (needs field accesses) | GAP-DEFER | READ docs table; `field_access_supports` Go only | Two types in a module with overlapping method sets -> "extract a trait". Needs Rust field/method modeling; low value (Rust favors composition). P3. |
| `collapse-hierarchy` | yes | Go, TS/JS | N/A | READ docs table | Supertrait that adds <20% over its parent is rare and usually deliberate (marker/blanket traits). |
| `push-down-method` | yes | Go, TS/JS (call graph) | N/A | READ docs table | Trait methods cannot be "pushed down" to one implementor without breaking the trait contract. Default-method-only-used-by-one-impl needs a call graph; skip. |
| `push-down-field` | yes | Go only | N/A | READ docs table | Traits have no fields. |
| `pull-up-method` | yes | Go, TS/JS, Java, Kotlin | **GAP-SHOULD-PORT** | READ docs table; body-hash approach reusable | Identical (normalized) method bodies across 2+ `impl Trait for X` blocks where the trait has no default for it -> "move to a default trait method". Needs `impl Trait for Type` relation extraction (new `Implements` edges for `impl_item` with a `trait` field) and the pull-up grouping to accept `Implements` as a sibling relation; today it trusts only `Extends`. Priority **P2** (best of the hierarchy family: sound mapping). FP **medium**: identical trivial accessors across impls (`fn id(&self) -> u32 { self.id }` is textually identical but cannot be pulled up since `self.id` differs per type) must be excluded by requiring no field access, or by size floor. |
| `pull-up-constructor-body` | yes | TS/JS, Java, Kotlin | N/A | READ docs table | No constructors; `new` is an ordinary associated function with no super call. |
| `pull-up-field` | yes | Go only | N/A | READ docs table | Traits have no fields. |
| `go-package-size` (`package-size`) | yes | Go only | GAP-DEFER | READ `architecture_checks.rs:344` filters `.go` | Aggregate module/crate line count via `graph.file_packages`, which already maps `.rs` files to module keys. Per-file `rust-file-size` covers the main signal; P3, FP low. |
| `parameter-object` | yes | Go, TS/TSX (`SymbolNode::params`) | **GAP-SHOULD-PORT** | READ `parameter_object.rs:4`: "only Go and TypeScript/TSX populate" params | Add a Rust arm to `extract_params` (`symbol_extract.rs:600`): `parameters` -> `parameter` (pattern, type), skipping `self_parameter`. Priority **P2**, FP **low-medium** (same exact-subset matching as Go; Rust fns with `&Config, &Path` groups are real candidates). Small, mostly mechanical. |
| `go-encapsulate-variable` | yes | Go only | GAP-DEFER | READ `encapsulate_variable.rs:80` parses with `Language::Go`; needs field accesses | Exported mutable global: `pub static mut` (already `unsafe`, compiler-gated) or `pub static X: Mutex<..>`. Rare; P3. |
| `go-type-switch-clustering` | yes | Go only | N/A | READ | Same reason as `go-type-switch-density`. |

### 3.4 Whole-repo checks not in `default_checks()` (reachable through `check architecture` / `architecture_assessment`)

| Check | Rust cell | Evidence | Note |
|---|---|---|---|
| `import-cycles` | SUPPORTED | VERIFIED: 2-module `use crate::` cycle reported as `cyc::b -> cyc::a -> cyc::b` | Bespoke Rust resolver, `import_graph.rs:1185+` with tests at `:2827+`. |
| `layering`, `coupling` | SUPPORTED | INFERRED (same import graph); not run, they need layer config | |
| `component-deps` | SUPPORTED (INFERRED) | Needs config components; not run | |
| `instability` | SUPPORTED | VERIFIED: fired "zone of pain" on `fx::b` | Package key is the module path (`fx::b`). |
| `dip-concrete-coupling` | SUPPORTED (INFERRED) | Uses import edges plus `abstractness()`; trait symbols count as `Interface` | No finding on my fixture, which is not proof either way. |
| `lcom` | GAP-DEFER | READ `architecture_checks.rs:943` excludes non-`.go` methods explicitly | Needs field accesses (`self.x` in `impl` bodies); P3. |
| `god-class` | GAP-DEFER | READ `god_class.rs:132` parses `Language::Go`; needs field accesses | P3; WMC/ATFD need Rust body walkers. |
| `feature-envy` | GAP-DEFER | READ `feature_envy.rs` header "Go only"; needs call edges + field accesses | |
| `isp-fat-interface` | GAP-DEFER | READ `isp_fat_interface.rs:118,151` needs call edges to consumers | Fat-trait is a sound analogue, but needs call graph. P3. |
| `unreferenced-private-symbol` | N/A | READ `unreferenced_symbols.rs:130` gates on `call_graph_supports` | rustc's `dead_code` lint already does this with full type information. |
| `single-call-site-delegation` | GAP-DEFER | READ header: needs `call_edges` + `is_pure_delegation` | Blocked on call graph. |
| `remove-middle-man` | GAP-DEFER | READ `middle_man.rs:60-74`: needs `type_edges` + `is_pure_delegation` | Blocked on call graph and relation edges. |
| `remove-setting-method` | GAP-DEFER | READ `remove_setting_method.rs:38,64`: `call_edges` + `field_accesses` | Rust setters are idiomatic for builders. |
| `encapsulate-variable` (model checker behind `go-encapsulate-variable`) | GAP-DEFER | see 3.3 | |
| `go-package-focus` | N/A | READ name and `go_package_focus.rs` | Go build-cost-specific. |
| `content-rules`, `naming-rules` (declaration checkers) | **GAP-SHOULD-PORT** | READ `declarations.rs:117-124`: comment states "No Rust arm yet" | Map `struct_item`->Struct, `enum_item`->Enum, `trait_item`->Interface, `function_item`->Function in `build()`. Priority **P2**; config-driven (user supplies rules), so FP risk is **n/a**. Cheap. Note `declarations::build` is `#[allow(dead_code)]` in the comment but is consumed by the live `AnyArchitectureChecker::Declaration` arm; the comment may be stale (UNVERIFIED). |

## 4. Non-check surfaces

| Surface | Rust status | Evidence | Disposition |
|---|---|---|---|
| MCP `list_callers` / `list_callees` | **Gap**: Go/TS/JS only | tool description in `mcp.rs`, `call_graph_supports` | GAP-SHOULD-PORT **P2**. Highest user-visible gap, but the hardest: `recv.method()` resolution without type info is ambiguous in Rust (trait dispatch, generics); the Go path resolves by receiver type text. Expect `unresolved`-heavy output; start with free functions and `Type::method` paths. |
| MCP `list_supertypes` / `list_subtypes` | **Gap**: no relations for Rust | `type_relation_supports`, pinned by test `symbol_extract.rs:3172` | GAP-SHOULD-PORT **P2**: supertrait bounds (`trait A: B`) as `Extends`, `impl T for X` as `Implements`. Same work as `pull-up-method`; also changes that test's expectation, so any Rust relation work must update it. |
| MCP `list_architecture_symbols`, `get_architecture_node`, `architecture_assessment` | **Partial**: symbols, packages and import graph work; call/field/relation sections empty for Rust | `symbol_extract.rs:277` Rust config | Document the limit; no code needed. |
| MCP `run_checks`, `list_checks`, `report_false_positive`, LSP | Language-agnostic (driven by `Check.scope` globs) | `config.rs`; `docs/lsp.md:24` already lists `rust` | SUPPORTED. |
| `hotspots` (`kibitzer ... hotspots`) | **Gap**: `.go` only | `hotspots.rs:103,118` | GAP-SHOULD-PORT **P2**; unlocked by the `file-complexity` port (shared cyclomatic function). |
| `affected` (test-impact) | Go only by design (emits `go test` package paths) | `affected.rs:560-580` | GAP-DEFER: Rust analogue is `cargo test -p`; own feature. |
| `split_sim`, `suggest_refactors`, `simulate_split`, `plan/apply/verify/revert_split_refactor`, `refactor` CLI, `go_refactor/*` | Go only (`split_sim/mod.rs:229` rejects non-`.go`; `refactor_split.rs:690`; `refactor/catalog.rs:22` returns `[]` for non-Go) | docs `refactor-tools.md`: "Go only; whole files move" | GAP-DEFER: Rust module-split is a different operation (`mod`, `pub(crate)`, `use` rewriting) and is mutation, not advisory. |
| `go_build_cost`, `go_package_focus` | Go-specific | names | N/A |
| `test_effectiveness` | Rust adapter present | `src/test_code/rust.rs`, `src/test_effectiveness/adapters` | SUPPORTED (READ, not run; out of scope for check parity). |
| Docs | **Gap**: no coverage matrix anywhere; `hierarchy-cleanup-checks.md` "Languages" column omits Rust silently; `docs/lsp.md` is the only Rust mention outside syntax-rules/comment-quality/duplicate docs | grep of `docs/*.md` | The committed matrix (requirements success metric 1) is the fix; add Rust to the hierarchy table as "N/A (no inheritance)" or "ported". |

## 5. Gap summary (for planning, not a commitment)

| Priority | Item | Infra needed | FP risk (UNVERIFIED) |
|---|---|---|---|
| P1 | `file-complexity` for Rust (+ shared cyclomatic fn) | New Rust `function_kinds` and decision-point walker; replace the hard-coded `Language::Go` in `complexity.rs:105,131` | medium (match arms) |
| P2 | `parameter-object` | Rust arm in `extract_params` | low-medium |
| P2 | `primitive-obsession` for Rust | per-file checker, can reuse the same param extraction | medium |
| P2 | `go-error-context` analogue (Rust `?` passthrough) | per-file checker | medium |
| P2 | `go-ignored-error`/`java-ignored-error` analogue (explicit discard) | per-file checker | **high**; probably opt-in |
| P2 | `java-lost-exception-cause` analogue (`map_err(|_| ..)`) | per-file checker | medium |
| P2 | `sentinel-return-rust` | uses `sentinel_checker!` macro | **high** for `None`; opt-in |
| P2 | `pull-up-method` via `impl Trait for` | Rust type relations in `symbol_extract.rs` | medium |
| P2 | `content-rules`/`naming-rules` declarations | Rust arm in `declarations::build` | n/a |
| P2 | `hotspots` for Rust | follows `file-complexity` | low |
| P2 | `list_supertypes`/`list_subtypes` | same relations work as `pull-up-method` | n/a |
| P2 | `list_callers`/`list_callees` | Rust call-site extraction + resolution | n/a; resolution quality is the risk |
| P3 / defer | `consolidate-conditional`, `remove-control-flag`, `split-loop`, `go-bulk-fetch-linear-scan`, `go-table-driven-test-candidate`, `test-no-assertion`, `go-package-size`, `lcom`, `god-class`, `feature-envy`, `isp-fat-interface`, `single-call-site-delegation`, `remove-middle-man`, `remove-setting-method`, `go-encapsulate-variable`, `extract-superclass`, `affected`, split/refactor ops | field-access and call-graph extraction for Rust (a shared prerequisite for 9 of these) | varies |

## 6. Edge cases and traps for implementers

1. **`?` operator.** A naive port of `go-error-context` (`if err != nil { return err }`) maps to `?`, which appears on nearly every line. Without the "file already adds context elsewhere" guard it would flag every Rust file. The guard is the whole design; `thiserror` `#[from]` conversions must not count as a bare passthrough.
2. **`let _ =` is deliberate.** Channel sends, `writeln!` into `String`, best-effort cleanup. Any "ignored Result" check needs an allow-list or ships opt-in. rustc's `unused_must_use` already catches the silent case, so kibitzer only adds value on the explicit-discard forms.
3. **Macros.** `macro_rules!` bodies and many `derive`/attribute expansions are token trees to tree-sitter, not statements. Checks that count statements, parameters or calls see nothing inside them (false negatives), and checks that hash lines (`duplicate-code`) may match macro-invocation boilerplate (false positives). Port decisions should say whether macro invocations (`macro_invocation` nodes) are skipped.
4. **`#[cfg(test)]` and `tests/`.** `is_test_file` (`checkers/mod.rs:55`) matches the `tests/` directory but not inline `#[cfg(test)] mod tests` inside a source file, which is the common Rust layout. `replace-magic-literal` already handles `#[cfg(test)]` items (issue #142, `docs/syntax-rules.md`); any new checker that counts functions (`file-complexity`, `primitive-obsession`) must reuse that skip or it will inflate on test modules (see #161).
5. **Methods are `function_item` inside `impl_item`.** `SymbolKind::Method` and `parent` come from walking up to the enclosing `impl_item` (`rust_impl_type_name`). Trait *declarations* without bodies (`function_signature_item`) produce no symbol, so trait-method counts (fat trait, `pull-up`) cannot be read from the current symbol table. `impl Trait for X` methods carry parent `X`, not the trait; two `impl` blocks for one type merge under one parent.
6. **Trait impls vs inherent impls.** Many checks reason about "methods of a type". Rust splits them across `impl X` and `impl Trait for X`, often in different files. Whole-repo checks keyed by `{pkg}::{type}.{name}` ids (`middle_man.rs:90`) will conflate same-named methods from different traits.
7. **Visibility.** `rust_is_exported` treats only plain `pub` as exported; `pub(crate)`/`pub(super)` are private (`symbol_extract.rs:156-168`). `instability`/`isp` style checks that depend on exported surface therefore undercount for crates that use `pub(crate)` heavily.
8. **Package key.** Rust "packages" in the architecture model are module paths (`fx::b`), including `mod.rs`/`main.rs`/`lib.rs` collapsing (`import_graph.rs:1299-1303`). Findings that name a package show `crate::module`, not a directory.
9. **Hierarchy checks are inert, not broken.** They run, find no `Extends` edges, and report nothing. If Rust relations are ever added, the five checks that accept `Extends` only will start seeing supertrait edges and may fire on Rust unexpectedly; each needs an explicit per-language allow-list first.
10. **Parity-guard test design.** `Language::ALL` (`checker.rs:85`) already exists as a "forgetting to update costs" guard. A test that iterates `default_checks()` and demands a Rust classification can key off check `name` plus a static table; whole-repo checks have empty `scope`, so a glob match on `*.rs` is not enough to derive "supports Rust". The test needs an explicit map, not a derivation. That answers requirements.md's open question toward a dedicated test file (the table is large and non-config), but that is a design call for the planning phase.
11. **Backtest data.** `kibitzer check backtest` replays Claude Code transcripts; `docs/backtest-repos.md` lists `servo`, `deno` and `ripgrep` as the Rust-heavy corpus. Whether transcripts contain enough Rust edits is unmeasured here (requirements.md already flags this).

## 7. What I did not verify

- `layering`, `coupling`, `component-deps`, `dip-concrete-coupling`, `package-size` were not run with positive-control fixtures (they need layer config or thresholds).
- `duplicate-code*`, `rust-file-size`, `inline-ignore` on Rust were classified from source globs, not run with a positive control.
- All FP-risk estimates and priorities are judgments, not measurements.
- Default-check count of 65 is a per-function `grep` tally (minus the 3 test-quality entries that share the same line range), not a runtime `default_checks().len()`; the registry count of 66 and the 53-on/13-off split come from `kibitzer check list`. These are internally consistent (53 on = 65 defaults minus 8 hierarchy minus 4 whole-repo non-hierarchy), which is my cross-check.
