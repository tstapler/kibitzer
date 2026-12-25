# Rule language design note: a Datalog-style layer for Kibitzer checks

Status: proposal, docs only. No Kibitzer source changed. Labels: **VERIFIED** (opened or ran it; source cited), **INFERRED** (reasoned, not checked).

Owner's framing: define checks "in like a dataflow type language", with "recursive rules that are complex and varied, while still returning rich results."

> **Status: proposal for the owner, nothing here is decided.** Sections 3.4 and 6 and the `suppressed` anti-join (relation 22) read as decisions but depend on the open questions in section 9 (Q1 runtime-loaded rules, Q2, Q5 suppression behavior, Q8). The recommendation rests on one nesting rule over Go only; the other rules, the multi-language case and a speed comparison against the native checks are untested.

## 1. Problem and requirements

Today each check is Rust that walks a tree-sitter tree by hand. `LangRuleConfig` ([src/checkers/rules.rs:260](../src/checkers/rules.rs)) holds per-language kind tables (`function_kinds`, `nesting_kinds`, `density_boundary_kinds`, closures, ternaries); everything else is bespoke traversal. A prior gap analysis (scratchpad `codegraph-gap.md`, VERIFIED by grep at 6e187c3) found: 64 `walk_preorder` call sites, 678 raw child/cursor traversals in 56 files, 229 `.parent()` climbs, 37 self-recursive `fn(Node)` helpers, ~30 ancestor-loop idioms, 0 tree-sitter `Query` uses, no `.scm` files, `ast-grep` not a dependency. The call graph (`edge_index.rs`, SCIP overlay, `list_callers`/`get_impact`) and git history (`history_index.rs`, `change_coupling.rs`) live in separate Rust structures with no shared query surface.

Requirements derived from six existing checks (each documented in [docs/syntax-rules.md](syntax-rules.md) unless noted):

| # | Test-case check | What it needs from a rule language |
|---|---|---|
| T1 | `deep-nesting` (> 4 levels; `else if` chain is one flat branch; Go `func_literal` adds a level, `docs/syntax-rules.md:32`, `rules.rs:21`) | Recursion over the tree (depth is a fixpoint), per-language "adds a level" tables, a threshold, and a *witness chain* for the message. |
| T2 | `unreachable-code` (statement after unconditional `return`/`break`/`continue`/panic; skip a Go label some `goto` targets; skip parse-error nodes; skip generated files; `:35`) | Sibling order, negation ("no goto targets this label"), cross-statement join in one function, file-level scope facts. |
| T3 | `decompose-conditional` (5+ logical operators in one `if`/ternary condition; counts a flat run, `:38`) | Aggregation (`count`) over descendants of a node, stopping at closure boundaries. Non-recursive; the easy case. |
| T4 | `extract-variable` (nesting *depth* of mixed `&&`/`\|\|` and calls, threshold 5, closure/literal boundaries not counted, `:37`) | Recursion + `max` aggregate + boundary kinds (`density_boundary_kinds`). Distinguishes "flat run = 1 level" from "mixed = +1": needs operator-equality joins between parent and child. |
| T5 | `single-call-site-delegation-rust` (`docs/single-call-site-delegation-false-positives.md`) and transitive callers (`list_callers`, `get_impact`) | Graph reachability over call edges (transitive closure), `count` of callers/call sites, edge `source` (`scip` vs `heuristic`) carried through to the result, `unresolved_count` honesty. |
| T6 | Change coupling (`src/change_coupling.rs`: >=10 shared commits, >=10 revisions, >=50% coupling, commits touching >50 files ignored) | Joins over a *history* relation, two counts and a ratio, a noise filter expressed as a rule, batch-only evaluation. |

Cross-cutting requirements:

- R1 **Recursion**: tree depth, call-graph closure, label reachability.
- R2 **Aggregation**: `count` (more than N), `max`, ratios; counts must be explainable (see section 5).
- R3 **Rich results**: a finding is a node plus a *derivation* (which facts, which rule), not a string.
- R4 **Multi-language from one rule body**: per-language kind tables become *facts*, not Rust structs.
- R5 **No config required** (CLAUDE.md "Work without a config file"); rules ship in the binary and a config only tunes thresholds.
- R6 **Hook-path speed**: checks run per edit; the history relation must stay CLI/batch-only (`history_index.rs` is on a CLI-only allowlist, VERIFIED in `docs/history-index.md`).
- R7 **Backtestable**: before/after finding diffs over the corpus must stay byte-comparable (CLAUDE.md "Backtest every functional change").

## 2. Fact schema

Facts are extracted once per file (and per repo for graph/history) into typed relations. Node ids are file-local integers; a node is `(file, id)` globally. Columns are `name: type`. Relations marked (G) are repo-wide, (H) history-only.

AST and syntax (from tree-sitter; extraction is the only language-specific Rust):

1. `node(id, kind, start_byte, end_byte, start_line)` - every node. Kind is the grammar string (typed enums in `node_kind.rs` generate the vocabulary).
2. `child(parent, child, idx, field)` - `field` may be empty. Positional children matter for Kotlin, where `body_finder` is positional (`rules.rs:287`).
3. `next_sibling(a, b)` - derived but materialised, since T2 reasons about "the statement after".
4. `named(id)`, `is_error(id)`, `is_missing(id)` - parse-health facts; replaces ~10 ad hoc `has_error()` sites.
5. `text(id, str)` - only for leaf kinds a rule asks for (identifiers, operators, literals), lazily.

Language policy (replaces `LangRuleConfig` fields; one fact row per kind per language):

6. `kind_role(lang, kind, role)` - roles: `function`, `closure`, `if`, `else_wrapper`, `chain`, `loop`, `switch`, `ternary`, `logical_op`, `block`, `call`, `literal_boundary`, `comment`, `diverges`. Example: `kind_role("go","func_literal","closure")`.
7. `nesting_weight(lang, kind, w)` - 1 for `if`/`for`/`switch`/`select`; closures get a per-language weight (see Q3); `w=0` for an `else if` chain member.
8. `file_lang(file, lang)`, `file_kind(file, role)` with roles `test`, `generated`, `template` (from `FileKind::classify`, which the gap analysis says 13 `is_test_file` and 10 generated-detector duplicates should delegate to).

Scope, flow, and symbols:

9. `enclosing_function(node, fn)` - derived by rule from 1, 2, 6; shown in the worked rules rather than hard-coded.
10. `label_def(fn, name, node)` and `goto_target(fn, name, node)` (Go) - for T2.
11. `diverges(stmt)` - derived: `return`/`break`/`continue` kinds, or a call to `panic` / macro `unreachable!`.
12. `binds(scope_node, name, decl_node)` and `refs(use_node, name, decl_node)` - from `ScopeMap`; `decl_node` empty when unresolved.
13. `logical_op(node, op)` - `&&`, `||`, `and`, `or` with the operator string (today handled as string literals in `complexity.rs:369`, `rules.rs:2341`, `split_loop_rust.rs:518`).

Call graph and symbols (G):

14. `symbol(id, kind, name, file, node, pkg, exported)` - from `arch_model`.
15. `call_edge(from_sym, to_sym, site_node, source)` - `source` in `{heuristic, scip}`.
16. `unresolved_call(site_node, name)` - the honesty relation; today `unresolved_count`.
17. `implements(type_sym, iface_sym)` / `extends(sub, sup)` - type hierarchy checks.
18. `import_edge(file, target, kind)` - from `import_graph.rs`.

History (H):

19. `commit(sha, time, subject)` and `touches(sha, file)` - from `history_index.rs` (sha, committer time, subject, files).
20. `rename(sha, old, new)` - not indexed today; INFERRED to be needed for coupling across renames.

Findings and suppression:

21. `finding(rule, node, severity, message_template)` - the output relation every rule derives.
22. `suppressed(rule, node)` - from `kibitzer:ignore` directives, so suppression is a rule, not a post-pass (see Q5).
23. `threshold(rule, name, value)` - the config surface; default rows ship in the binary (R5).

Estimated size, INFERRED from the prototype below: ~1 `node` row and ~1 `child` row per tree node; a 1,927-line Go file had 15,516 nodes. Facts for `text` must be lazy or memory is dominated by strings.

## 3. Candidate designs

### 3.1 Evidence base (all external claims cited)

| System | Recursion | Aggregation | Provenance | Incremental / scale | Packaging |
|---|---|---|---|---|---|
| **CodeQL (QL)** | Predicates that depend on themselves are evaluated as least fixed points; "based on Datalog" (the about-QL page's wording) with stratified semantics. [recursion](https://codeql.github.com/docs/ql-language-reference/recursion), [about QL](https://codeql.github.com/docs/ql-language-reference/about-the-ql-language) | `count`/`sum`/`avg` built in; monotonic aggregates allowed recursively (page not opened, INFERRED detail). [introduction](https://codeql.github.com/docs/writing-codeql-queries/introduction-to-ql) | Result rows plus path queries; not opened. | Database built per commit; not incremental in query. | Query packs. |
| **Souffle** | Semi-naive, compiled to C++. | Aggregates yes. | `explain` builds proof trees by backward subproof search, bounded by tree height; program-analysis proofs can be very tall. [Provenance for Large-scale Datalog](https://arxiv.org/pdf/1907.05045) | Doop on Souffle: parallel, "up to 4x" speedup over LogicBlox. [Doop port](https://www.doi.org/10.1145/1639949.1640108), [Doop repo](https://github.com/knowscieng/doop) | Doop ships rule sets as Datalog files. |
| **ascent** (Rust) | Embedded in Rust via macros; semi-naive; lattice columns. [docs](https://docs.rs/ascent), [repo](https://github.com/s-arash/ascent) | Aggregation, stratified negation; `ascent_par!` via rayon. | No built-in provenance seen in docs (INFERRED; not exhaustively checked). | In-process, batch. | Rules compile into the Rust binary (macro) or `ascent_run!` for local variables in scope. |
| **crepe** (Rust) | Semi-naive, stratified negation, auto-generated indices, Rust expressions in rules. [README](https://docs.rs/crate/crepe/latest) | No aggregates in the feature list I read (INFERRED). | None seen. | Author claims ~1000-node transitive closure comparable to compiled Souffle (author's own testing). | Macro; compile-time. |
| **datafrog** (Rust) | You write the iteration loop (`while iteration.changed()`); no rule syntax. [docs](https://docs.rs/datafrog) | Manual. | None. | Used for borrow-check style analyses (the Polonius link was not confirmed in results); last release 2.0.1 in Jan 2019 per lib.rs. | A library, not a language. |
| **DDlog / differential dataflow** | Datalog compiled to Differential Dataflow; incremental by design. [project](https://research.vmware.com/projects/differential-datalog-ddlog) | Yes. | Not checked. | Incremental view maintenance is its point; the repo is under a `vmware-archive` name and a 2023 preprint cites memory overhead ([source](https://www.preprints.org/manuscript/202307.2060)); archive status unconfirmed. | Compiler toolchain (Haskell) generates Rust; heavy for an embedded CLI (INFERRED). |
| **Nemo** (Rust, TU Dresden) | Datalog dialect with existential rules, stratified negation, datatypes; described as usable as a Rust crate with runtime-loaded rule files (the README confirms aggregates, stratified negation and existential rules; crate embedding and runtime loading are INFERRED, not confirmed). [site](https://iccl.inf.tu-dresden.de/web/Nemo/en), [repo](https://github.com/knowsys/nemo) | Aggregates exist in the language (not opened; INFERRED). | Research on proof graphs for aggregates is from the same group. [TGD 2026 paper](https://iccl.inf.tu-dresden.de/w/images/8/80/TGD2026.pdf) | In-memory columnar; scale on repo-size facts unmeasured here. | Rules are text files; embeddable API not exercised here. |
| **egglog** | Datalog + equality saturation (e-graphs); Rust crate. [repo](https://github.com/egraphs-good/egglog) | Via the e-graph/merge functions. | Explanations exist in e-graph tooling (not checked). | Single thread by default; optimisation oriented. | Crate. Wrong tool: Kibitzer does not need equivalence classes (INFERRED). |
| **Glean / Angle** | Declarative logic query language; recursion was not supported in older Angle per a 2022 talk (secondary source). [Meta post](https://engineering.fb.com/2024/12/19/developer-tools/glean-open-source-code-indexing/) | Not opened. | Query returns facts. | RocksDB facts; incremental indexing via stacked immutable databases (secondary wiki; Meta post defers detail). | Schemas per language, facts are the contract. |
| **Semgrep** | Pattern language; taint mode with `pattern-sources`/`-sanitizers`/`-sinks`; open-source taint is intra-procedural. [taint docs](https://semgrep.dev/docs/writing-rules/data-flow/taint-mode), [blog](https://semgrep.dev/blog/2021/taint-mode-is-now-in-beta) | None general (`metavariable-comparison` for numbers; not opened). | Dataflow trace in results. | Per-file. | YAML rule files in registry. |
| **GritQL** | Patterns plus `where` side conditions; `bubble` scopes. [syntax](https://docs.grit.io/language/syntax), [idioms](https://docs.grit.io/language/idioms) | No count aggregation found in docs I could retrieve. | Rewrite oriented. | Rust implementation. | Pattern libraries. |
| **ast-grep** | `inside`/`has`/`follows`/`precedes` with `stopBy`; `all`/`any`/`not`/`matches` composite and utility rules. [relational rules](https://ast-grep.github.io/guide/rule-config/relational-rule.html), [reference](https://ast-grep.github.io/reference/rule.html) | None; count needs a script over `--json` (VERIFIED in `codegraph-gap.md`, ast-grep 0.44.0). | Match span only. | Per-file, fast. | YAML. `ast-grep-config` is a Rust crate ([docs.rs](https://docs.rs/crate/ast-grep-config/0.44.0/source/src/rule/stop_by.rs)). |
| **tree-sitter queries** | S-expression patterns; no recursion. | No. | Capture names only. | Per-file, in the `tree-sitter` crate Kibitzer already uses. | `.scm` files. The C core does not run predicates; the Rust binding implements `#eq?` and `#match?`, others are user-defined. [predicates](https://tree-sitter.github.io/tree-sitter/using-parsers/queries/3-predicates-and-directives.html), [Query docs](https://docs.rs/tree-sitter/0.26.9/tree_sitter/struct.Query.html) |
| **Joern / CPG** | Traversal DSL in Scala over a code property graph; taint engine. [docs](https://docs.joern.io/), [traversal basics](https://docs.joern.io/traversal-basics/) | Scala collection ops. | Flow paths. | In-memory graph database. | Scripts. JVM dependency makes it unsuitable to embed. |

The pattern this table shows (VERIFIED as a reading of the sources above, not a measurement): systems that expose *recursion and aggregation* (CodeQL, Souffle, Nemo, ascent) are Datalog-family; systems that are easy to write rules in (Semgrep, ast-grep, GritQL, tree-sitter queries) are pattern-family with no counts or fixpoints. T1, T5 and T6 need the first family; the *leaves* of T2/T3/T4 are comfortably pattern-shaped.

### 3.2 The three candidates

**A. Embed a Rust Datalog engine, expose a Kibitzer Datalog surface.**
Fact extraction in Rust; rules in Datalog; engine is `ascent` for built-in rules (compiled into the binary) and a runtime interpreter if user-authored rules are wanted.
- For: recursion, stratified negation and `count`/`max` are first class; results are relations, so "rich results" fall out; one rule body serves all languages via `kind_role`. The prototype (section 7) ran a recursive nesting rule in 16 ms on 15.5k nodes.
- Against: `ascent`/`crepe` are compile-time macros, so a user cannot add a rule without rebuilding (INFERRED from "macros" in both docs; `ascent_run!` evaluates at invocation but the rule text is still Rust source). Runtime-loaded rules need an interpreter (Nemo is the only Rust-native runtime-loading engine found; its embedding ergonomics are unverified here) or our own small evaluator. Provenance is not provided by `ascent` (section 5 builds it by hand in the prototype). First build of the prototype including tree-sitter C compiled for more than two minutes of wall clock (VERIFIED: the first `cargo build --release` hit the 120 s tool timeout); `ascent_macro` cost per rule is unmeasured.

**B. tree-sitter queries plus Rust predicates.**
Write per-language `.scm` for shapes; add Rust glue for depth, counts, reachability.
- For: zero new dependency (`tree-sitter` 0.26 is present, 0 uses today); declarative leaf patterns; fast per file.
- Against: no recursion and no aggregation (the language is patterns; the binding only runs `#eq?`/`#match?`-class predicates, see table). T1, T5, T6 would remain Rust. Rules are per-grammar, so there is no multi-language rule body (R4 fails). It reduces the *traversal* boilerplate but is not the "dataflow type language" the owner described.

**C. ast-grep as a library or external tool.**
- For: mature rule YAML, 7+ languages, `inside`/`has`/`stopBy` express T3's descendant containment and T4's boundaries; users already can run `sg` (VERIFIED: both example rules ran at 0.44.0).
- Against: no count or recursion (VERIFIED for count); no access to Kibitzer-derived facts (cyclomatic, `FileKind`, call graph, history), which is exactly what T5/T6 need; `ast-grep-core` would bring a second tree-sitter binding set, version-skew risk with tree-sitter 0.26 (INFERRED, not checked). As an *external* tool it adds an install dependency, which conflicts with R5.

### 3.3 Comparison against requirements

| Req | A: Datalog | B: ts queries + Rust | C: ast-grep |
|---|---|---|---|
| R1 recursion (T1, T5) | native | Rust only | no |
| R2 count/max (T3, T4, T6) | native | Rust only | no |
| R3 derivation in result | buildable (sec. 5) | capture names | span only |
| R4 one rule, many languages | via `kind_role` facts | per-grammar `.scm` | per-grammar patterns |
| R5 no config | built-in rules compiled in | built-in `.scm` strings | needs `sg` or crate |
| R6 hook speed | measured 18-167 ms/file eval on 10-15k nodes across repeated runs by two people (best case 16 ms; excludes fact extraction; no baseline of the native `deep-nesting` check was taken) | fastest | fast |
| T6 history/T5 graph joins | relations join naturally | Rust | not possible |

### 3.4 Recommendation

Candidate A, staged, with tree-sitter queries as an *optional fact-extraction accelerator* inside it (not a rival rule language):

1. The durable asset is the **fact schema** (section 2), not the engine. Define it first and dump it (JSON/TSV) so any engine can be swapped in. Engine choice then stays reversible.
2. Start with `ascent` for **built-in** rules in the binary (matches R5: nothing to configure). Rules are reviewed in-repo; compile-time cost is paid by developers, not users.
3. Do not promise user-authored rules until Q1 is answered; if yes, evaluate Nemo as a runtime engine or write a small semi-naive interpreter for the Datalog subset the built-ins actually use (INFERRED to be feasible; the subset is join, negation, `count`/`max`, no existentials).
4. Keep ast-grep as the agent-facing pattern tool (as `codegraph-gap.md` recommends), and let rules *call into* it only if a leaf pattern cannot be expressed over `child`/`kind` facts.

What would falsify this (decide before building, see section 6 benchmarks):

- F1: `ascent` compile time on ~25 realistic rules adds more than ~20% to a clean `cargo build` or makes incremental rebuilds painful for check authors.
- F2: Fact extraction for the 8 grammars costs more per file than the current hand-rolled walks (hook path regression), or `node`/`child` fact memory on the largest corpus files (multi-MB generated files) blows the budget. Mitigation is lazy relations per rule (extract only needed kinds).
- F3: A re-expression of T1-T4 produces a finding diff against today's checker that cannot be explained (CLAUDE.md: "a changed result you can't explain is a blocker").
- F4: Authors find rules harder to write/review than the Rust they replace (judged on T1 and T2 rewritten by someone other than the designer).
- F5: Provenance (section 5) cannot be made cheap enough to keep always on in the hook path.

## 4. Proposed surface syntax

A Soufflé-flavoured subset (familiar to Datalog users; Soufflé's `explain` and `count` conventions are the model). One file per rule, with `.decl` for private relations. Sketch only; it has not been parsed by anything.

```
.rule deep-nesting
  lang: *
  severity: advisory
  threshold max_levels = 4
  message: "nests {max} levels deep (limit {max_levels}): {chain}"
```

Aggregates use `N = count : body`, `M = max D : body`. Negation is `!rel(...)`; stratification is checked at load. `finding(...)` is the only output relation. A rule never reads `suppressed`; the engine anti-joins it.

## 5. Recursion, aggregation, provenance, and three worked rules

### 5.1 Recursion

Semi-naive fixpoint (the standard evaluation strategy; ascent and crepe both document it). Recursion is needed for: nesting depth (T1), enclosing function (ancestor closure), call closure (T5). Risks: unbounded closure on cyclic call graphs is fine for set semantics; depth/size blowups are the cost to watch. Soufflé reports program-analysis proofs of very large height ([paper](https://arxiv.org/pdf/1907.05045)), a warning for provenance cost, not for evaluation.

### 5.2 Aggregation ("more than N")

`count`, `max`, `sum` over a body, in a stratum above the relation they range over (so non-recursive; CodeQL permits monotonic recursive aggregates but we do not need them, [recursion docs](https://codeql.github.com/docs/ql-language-reference/recursion)). Counts must be explainable: a count's explanation is the *set of witnesses*, not one proof. A 2026 TU Dresden paper argues standard proof trees explain one fact at a time and proposes proof graphs with witnesses for every element an aggregate ranges over ([TGD 2026](https://iccl.inf.tu-dresden.de/w/images/8/80/TGD2026.pdf)); we adopt the simple version: the result carries the witness list, capped (default 20) with "+N more", like `get_impact`'s "+N more" tail.

### 5.3 Provenance ("why did this fire")

Three levels, cheapest first:

1. **Rule + bindings** (always on): rule id, the head tuple, and the variable bindings of the *last* rule application. Free in any engine.
2. **Witness chain** (always on for rules that declare `witness`): the engine records, per derived tuple, one parent tuple (first derivation wins). VERIFIED feasible in the prototype below: a `via(node, fn, parent)` relation reconstructed the chain `if_statement@1137 > for_statement@1138 > if_statement@1140 > for_statement@1141`. Cost: one extra relation, roughly doubling derived tuples for that rule (INFERRED from 8,591 `depth` facts plus a similar `via` set).
3. **Full proof tree** (on demand, `kibitzer explain --proof`): Soufflé-style backward subproof search, depth-bounded. Not in the hook path.

### 5.4 Worked rule 1: deep-nesting (T1), recursion + max + closure weighting

```
.decl in_fn(n: node, f: node, d: int)          // n sits at nesting depth d inside function f
in_fn(F, F, 1)           :- node(F,K,..), kind_role(L,K,"function"), file_lang(file(F),L).
in_fn(C, F, D + W)       :- in_fn(P, F, D), child(P, C, _, _), node(C,K,..),
                            file_lang(file(C), L), nesting_weight(L, K, W),
                            !kind_role(L, K, "function").
in_fn(C, F, D)           :- in_fn(P, F, D), child(P, C, _, _), node(C,K,..),
                            file_lang(file(C), L), !nesting_weight(L, K, _),
                            !kind_role(L, K, "function").

.decl depth_of_fn(f: node, m: int)
depth_of_fn(F, M)        :- M = max D : in_fn(_, F, D), function(F).

finding("deep-nesting", F, "advisory") :-
    depth_of_fn(F, M), threshold("deep-nesting", "max_levels", T), M > T,
    !file_kind(file(F), "generated"), !suppressed("deep-nesting", F).
witness("deep-nesting", F, N) :- in_fn(N, F, M), depth_of_fn(F, M), nesting_weight(_, kind(N), _).
```

`else if` flattening is `nesting_weight(L, K, 0)` for chain members plus the `else_wrapper`/`chain` roles, so the rule body does not change per language. Closure weighting is one fact row per language (Go/Rust: 1; Q3 asks the owner for the Clojure-style "only deep closures count" policy). The prototype implements the first three clauses and `max`; it does **not** implement `else if` flattening, so its counts are not comparable to the shipped check (section 7).

### 5.5 Worked rule 2: transitive callers with a count threshold (T5)

```
.decl reaches(a: sym, b: sym)                  // a eventually calls b
reaches(A, B) :- call_edge(A, B, _, _).
reaches(A, C) :- reaches(A, B), call_edge(B, C, _, _).

.decl fan_in(f: sym, n: int, unresolved: int)
fan_in(F, N, U) :- symbol(F,..), N = count : reaches(_, F),
                   U = count : unresolved_call(_, name(F)).

finding("wide-blast-radius", F, "advisory") :-
    fan_in(F, N, U), N > 25, exported(F), !test_symbol(F).
// message carries: N callers (+U unresolved: lower bound), edge sources used.
```

The result row includes `source` per edge so a reader sees which callers came from SCIP vs heuristic, matching today's `list_callers` output. `unresolved` keeps the "lower bound" honesty already in `get_impact`. Single-call-site-delegation is the same relation with `N = count : call_edge(_, F, _, _), N = 1`.

### 5.6 Worked rule 3: change coupling with noise filter (T6, history, batch-only)

```
.decl big_commit(sha: string)
big_commit(S) :- touches(S, _), 50 < count : touches(S, _).     // MAX_FILES_PER_COMMIT

.decl co(a: file, b: file, shared: int)
co(A, B, N) :- touches(S, A), touches(S, B), A < B, !big_commit(S),
               N = count : (touches(S2, A), touches(S2, B), !big_commit(S2)).

.decl revs(f: file, r: int)
revs(F, R)  :- file(F), R = count : (touches(S, F), !big_commit(S)).

finding("change-coupling", A, "advisory") :-
    co(A, B, N), revs(A, RA), revs(B, RB),
    N >= 10, RA + RB - N >= 10, coupling(N, RA, RB) >= 0.5.   // coupling(): see below
```

`coupling()` is a placeholder: `change_coupling.rs` defines the coupling formula (code-maat style) and the rule must reproduce *that* formula exactly (R7); this note did not extract it, so the real inequality is a prototype-phase task. This rule is `H`-scoped, so it is registered batch-only like the Rust one.

## 6. Interaction with Kibitzer's rules

**No-config rule (R5).** Built-in Datalog rules compile into the binary and register in `default_checks()` like a native checker; thresholds are `threshold(rule, name, value)` rows, overridable in `.kibitzer/inspect.json`, never required. User-authored rule files would be an *additional* layer with an opt-out, consistent with "a new capability ships on by default and gets an opt-out key" (CLAUDE.md). The rule file location and whether user rules are in scope is Q1.

**Backtests (CLAUDE.md).** Moving an existing check to the engine is a "parsing/model-building change" in CLAUDE.md's terms, so each port needs a baseline-vs-head run on the corpus. Proposed model: `scripts/fan-in-out-backtest.sh` shape, comparing the old native checker's findings to the rule's findings per file, requiring a byte-identical finding set (location + rule id) or an explained diff list. A port that is byte-identical needs no re-labelling; a port that intentionally changes behavior goes through `kibitzer check backtest` and corpus triage as a new check does.

**Promotion evidence rule** (owner's rule, `memory/promotion_evidence_rule.md`: hand-built examples behave; every corpus finding triaged; Wilson 95% upper bound of FP rate <= 40%; an independent labeler's sample confirms). The engine does not change the standard. Two consequences:
- A pure port that is byte-identical to a default-on check inherits its evidence; it needs no new labeling. The diff must be *shown* identical, not assumed.
- *New* rules enabled by the language (T5-style fan-in thresholds, T6 coupling) are new checks: opt-in until they pass the promotion-evidence rule (this is deliberate and consistent with CLAUDE.md's ship-by-default: that rule applies to a checker that is fit to ship, and a new checker is not fit until it clears the false-positive bound). Provenance output actually helps the independent labeler, because witness chains make a finding checkable without re-reading the function (INFERRED benefit; to test in the prototype by having a labeler judge with and without witnesses).

## 7. Prototype (throwaway, outside the repo) - what was run

Location: `/tmp/claude-1000/s/733633306318/scratchpad/proto` (`Cargo.toml`, `src/main.rs`; not in the repo, not committed).

What it is: `ascent` 0.8.1 + `tree-sitter` 0.26 + `tree-sitter-go` 0.25. It parses a Go file, dumps `node`, `child`, `loc`, `function` and a `nesting_kind` table as facts, runs the recursive `depth` rule (section 5.4, minus `else if` flattening) with a `max` aggregate and a hand-built `via` provenance relation, and prints functions over 4 levels with the witness chain.

Output (VERIFIED by the author and independently re-run by a reviewer, who got the same node counts and witness chains; the prototype's `Cargo.toml`/`main.rs` live only in the scratchpad and are not committed here, so this is not reproducible from the repo):

```
== ss-wt/main.go (1,927 lines)
nodes=15516 depth_facts=8591 eval=16.3ms
functions=25 deep(>4)=1
DEEP fn@line 1125 max_depth=5
  because: if_statement@1137 > for_statement@1138 > if_statement@1140 > for_statement@1141

== syft internal/capabilities/internal/load_capabilities_test.go
nodes=10045 depth_facts=9744 eval=21.9ms
functions=25 deep(>4)=13
DEEP fn@line 157 max_depth=10
  because: for_statement@171 > if_statement@219 > for_statement@220 > if_statement@221 > if_statement@223 > for_statement@237 > for_statement@239 > for_statement@240 > if_statement@241
DEEP fn@line 1153 max_depth=6
  because: func_literal@1206 > for_statement@1207 > func_literal@1214 > for_statement@1218 > if_statement@1219
```

(The file paths are local checkouts; the second is `anchore/syft`.)

What this establishes: a recursive rule with a `max` aggregate over facts dumped from a real Go AST evaluates in tens of milliseconds for 10-15k-node files, and a witness chain (including closure weighting through `func_literal`) can be reconstructed with one extra relation.

What it does not establish (INFERRED / unrun):
- **Parity.** It treats `else if` as a nested `if` (Kibitzer flattens it, `docs/syntax-rules.md:32`), and counts every function-declaration subtree as one function with closures inside it. Its depth numbers are not comparable to the shipped `deep-nesting` and no finding-set diff was run.
- Evaluation time excludes fact extraction time and extraction memory (facts were pushed into Vecs; not profiled).
- Ascent compile-time cost of a rule set larger than one rule; runtime loading of rules; `ascent_par!`; multi-language `kind_role` facts (Go kind names were hard-coded in the prototype); call-graph and history relations. Nothing about Nemo was run.
- Large-file behavior: a 31k-node generated file (`spdxlicense/license_list.go`) produced 0 functions and was fast, but no multi-megabyte file was tried.

## 8. Smallest-prototype plan

Named blockers first, since they gate the waves:

- **B1 (owner decision, Q1):** are user-authored rules in scope, or only built-in? Gates whether wave 4 exists.
- **B2 (owner decision, Q3):** closure-weighting policy per language, if "closure depth" is to be a fact-table setting.
- **B3 (benchmark):** F1/F2 above. Measure ascent compile-time delta and fact-extraction cost/memory on the largest corpus files from `docs/backtest-repos.md`.
- **B4 (wall-clock):** corpus backtest runs and an independent labeler for any *new* rule; those are queue/time blockers, not agent effort.

Cost classes (agent work, per CLAUDE.md: no human-time units; classes are relative: S small, M medium, L large, in output-token weighted cost):

| Wave | Content | Agents | Cost class | Exit criterion |
|---|---|---|---|---|
| 0 | Fact dump command (`kibitzer ast-facts <file>`, TSV) for Go only: relations 1, 2, 4, 6, 7, 8, 13 | 1 | S | Output stable, diffable; no engine yet |
| 1 | In-binary `ascent` prototype for T1 (`deep-nesting`) over Go facts, finding-set diff vs native on the corpus | 1 builder + 1 independent diff reviewer | M | Byte-identical finding set, or every diff explained (F3) |
| 2 | Fact extraction for the other 7 grammars via `kind_role` rows; T3 and T2 (needs label/goto facts, 10) | 2-3 parallel (disjoint languages) | M | T3 parity on 4 corpus languages; T2 parity incl. the 61 -> 1 Go label case |
| 3 | Call-graph and history relations (14-16, 19), T5/T6 as *new, opt-in* rules; provenance level 2 in output | 2 parallel + reviewer | L | Rich result visible in `kibitzer explain`; opt-in until promotion rule satisfied |
| 4 (gated by B1) | Runtime rule loading: evaluate Nemo embedding vs a small interpreter | 1 research + 1 spike | M | Decision memo with measured compile/load/eval numbers |
| Gate after each wave | Backtest + `code:review`-style adversarial pass | 1-2 | S | Per CLAUDE.md |

Decision gates: stop after wave 1 if F1, F2 or F3 triggers; the fact dump (wave 0) remains useful either way (it is the structured substrate `codegraph-gap.md` asks for).

## 9. Open questions for the owner

1. **Scope:** built-in rules only, or user-authored rule files too (changes the engine choice from compile-time `ascent` to a runtime interpreter)?
2. **Surface:** is a Soufflé-style Datalog text acceptable, or should rules be Rust-embedded (`ascent!` blocks) for maintainers and the text syntax come later?
3. **Closures:** you said closures should not count until fairly deeply nested, configurable per language. Proposed shape: `nesting_weight(lang, "closure", w)` plus a `closure_free_depth(lang, n)` fact (closures nested deeper than n start counting). What defaults? (Not researched here beyond the existing Go/Rust `func_literal`/`closure_expression` weighting at `rules.rs:21` and `docs/syntax-rules.md:118`; per-language idiom research for Clojure, Kotlin lambdas, JS callbacks is open.)
4. **Provenance default:** always-on witness chain (cheap, level 2) or only on `explain`? Hook latency vs result richness.
5. **Suppression:** make `kibitzer:ignore` a `suppressed` fact the engine anti-joins, replacing the post-pass (`inline_post_pass`), or leave the post-pass? Moving it changes behavior for every checker.
6. **Parity discipline:** port existing checks only when byte-identical, or accept explained improvements as part of a port?
7. **Dataflow:** "dataflow type language" - do you mean (a) Datalog-style relational rules (this note), or (b) true intraprocedural value/taint flow (Semgrep taint mode style, [docs](https://semgrep.dev/docs/writing-rules/data-flow/taint-mode))? (b) needs CFG and def-use facts that do not exist in Kibitzer today; they would be new relations, and the Datalog engine would still be the right host.
8. **Dependencies:** acceptance of `ascent` (and its `rayon`/`syn`-heavy macro build) in a CLI that ships via `cargo-dist` to several targets?

## Sources not opened

**Reviewer note.** Counts quoted from the earlier gap analysis (64 `walk_preorder` call sites, 229 `.parent()` calls, 13 `is_test_file` definitions) were measured at an older commit; at 7e2250f a reviewer counted 70, 238 and 20 `fn` definitions named `is_test_file*` (not checked for duplication). "DDlog archive status" is resolved: the vmware-archive repository is archived. The "tree-sitter queries have no recursion" claim is true but the cited page does not say so.

Several claims above rest on search-result snippets, not on opened pages: Nemo's aggregate support, CodeQL monotonic aggregates, DDlog archive status, Glean incremental indexing detail, ascent/crepe provenance absence, egglog explanations. They are labeled INFERRED where used.
