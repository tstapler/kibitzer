# Agent-facing API: usability audit and steering design

Audience of this page: the maintainer deciding roadmap O2, O3 and O5 (`docs/roadmap.md`, Section 7). Audience of the API it audits: an LLM agent first, a human second. Nothing here is built; every proposal names the test that would show it worked.

Evidence labels: **VERIFIED** = I read the cited file or ran the command and saw the output. **INFERRED** = reasoned, not run. Token figures are chars/4, an estimate. Other projects' numbers are their own measurements, not reproduced.

Build used for runs: `target/debug/kibitzer` (built 2026-11-21; `src/mcp.rs` is unmodified in the working tree, `git status`), driven over stdio JSON-RPC by a small script (scratchpad `mcpcall.py`). The installed `~/.cargo/bin/kibitzer` 0.1.30 returns a slightly different payload (29,083 chars, 22 tools), so numbers below are per-build.

## 1. Summary and recommendation

The surface works for an agent that already knows what to call. It is weak at the three moments that steer behavior: **discovery** (13 of 22 tools are not named in the server instructions, and local transcripts hold 12 Kibitzer MCP calls among 340,405 tool calls across 5,520 transcript files), **the finding-to-action step** (the hook footer sends the agent to a URL and never names the one tool that reports a false positive), and **negative results** (empty or "passed" responses that cannot be told apart from "not checked" or "wrong id").

Recommended order, cheapest and most reversible first (all additive; nothing removed):

| # | Change | Fixes finding | Gate |
|---|---|---|---|
| 1 | Rewrite hook footer to name the three exits (fix, `kibitzer:ignore`, `report_false_positive`) in <= 240 chars, no URL | F1 | Golden test on size; live A/B on fix/ignore/report rates |
| 2 | Add `status`, `not_checked`, `next_steps` to every JSON tool; make unknown node / unsupported language explicit | F2, F3 | Contract test over all tools (Section 4) |
| 3 | Tool annotations (`readOnlyHint` etc.), consistent `path`, gate or document `apply_refactor` | F5 | Schema snapshot test |
| 4 | Rewrite instructions and the 5 key descriptions (Section 5) | F1, F4 | Fresh-agent comparison (Section 8) |
| 5 | `toolset` option (`core`/`full`), default `full` until the comparison says otherwise | F4 (O3) | Section 8 decision rule |
| 6 | Log MCP calls locally (tool, status, bytes, no content) | enables all measurement | None; it is the prerequisite for deprecating anything |

## 2. Audit findings (ranked by likely cost to an agent)

| Rank | Finding | Evidence | Cost to the agent |
|---|---|---|---|
| F1 | The hook footer outweighs the finding and points at a URL, not a tool | Footer is up to 638 chars every failing firing (`src/hook_footer.rs:17`). Median finding text is 364 chars (p90 1,483, p99 5,174, n=6,995 failing hook-log records, `~/.cache/kibitzer/hook-log.jsonl`). `report_false_positive` is not named in any hook output (grep of `src/hook.rs`, `hook_footer.rs`, `hook_note.rs`; its only mention in the hook path is a doc comment, `src/task_stop.rs:265`). The footer says "see https://.../reporting-false-positives.md" (`hook_footer.rs:6-10`) | Agent must fetch a page to learn the exit; the cheap path (the MCP tool) is not offered at the point of need. Replay: 1 report call in 2,584 matched findings (Section 3.5) |
| F2 | Negative results are ambiguous | `list_callers` with a wrong node id, a TS id missing the absolute-path prefix, a bare name, and a Rust function all return `{"edges":[],"truncated":false}` (identical shape to "no callers"; run in fixture `fx2`). `list_architecture_symbols` with `kind:"class"` or `package:"nope"` returns `total_matched:0` with no hint. `run_checks` on a Rust file returns `all checks passed` plus a separate `note:` line saying 5 checks ran and 1 did not | An agent reads "zero callers" as "safe to change". This is the failure the roadmap's "say what you did not check" principle (Section 3) exists for, but only `run_checks` implements it |
| F3 | Errors have four shapes and `isError` is never set | `isError:false` on a refusal (`revert_refactor` before 2026-12-20: `{"error":"write tools are disabled...","code":"opt_in_required"}`); `{"error": msg}` (`json_error`, `src/mcp.rs:383`); prose (`"error queuing false-positive report: ..."`, `mcp.rs:896`; `"error reading config: ..."`, `mcp.rs:914`); and JSON-RPC `-32602` with serde text for bad params (`apply_refactor` with `plan:{}` -> ``missing field `id` ``). `run_checks` on a missing file returns 7 per-check advisory lines `reading ...: No such file` (1,946 chars) rather than one error | Harness cannot treat failures as failures; agent must parse four formats; only `write_tools_disabled` tells it what to do next |
| F4 | Payload and response sizes are not budgeted | `tools/list` is 30,482 chars (about 7,620 tokens) plus 936 chars of instructions: **about 7,850 tokens** per session where tools load eagerly. The 12 refactor tools are 13,706 chars (45%) and most are Go-only. On this repo: `list_architecture_symbols` default page is 79,349 chars (about 19,800 tokens, 200 of 1,330 symbols; 15 fields per symbol, absolute paths repeated); `architecture_assessment` is 19,773 chars and ends `+504 more finding(s) not shown (top 20 per check)` with no way to see them, and 34 of 85 listed lines are under `examples/` or `testdata/`; `list_checks` is 13,401 chars for 65 checks | Context spent before any work; truncation without a next step |
| F5 | Parameter and safety inconsistencies | `run_checks` takes `file_path`, all 21 others take `path`; `path` is required on each of those 21, so every call spells a path (`run_checks({path})` fails with `-32602`). At audit time `apply_refactor` wrote files with no `allow_write_tools` check while the split tools had one; since 2026-12-20 all four share `refuse_if_write_tools_disabled` in `src/mcp.rs`. 0 of 22 tools carry MCP annotations (`readOnlyHint`, `destructiveHint`). Tool order is not semantic: `apply_split_refactor` first, `report_false_positive` last | Wrong-first-call retries; a write tool is indistinguishable from a read tool to the harness |

### 2.1 Tool inventory (VERIFIED from `tools/list`)

Group, size, response shape. "Gate" is `allow_write_tools`. Counts: checks 3, architecture query 3, call graph 2, type hierarchy 2, refactor 12.

| Tool | Desc chars | Required | Optional (default) | Response | Size cap / truncation signal | Says what to do next |
|---|---|---|---|---|---|---|
| `list_checks` | 445 | path | config, language, status | prose | none; 13.4k chars | no |
| `run_checks` | 88 | file_path | config, trigger (batch), notes | prose | 20 findings per check, `+N more` tail (`mcp.rs:710`) | partly: `Dismiss ...` line; `note: ...` line |
| `architecture_assessment` | 228 | path | config, scope, include_diagram (true) | prose + Mermaid | top 20 per check, `+N more`; no paging | no |
| `list_architecture_symbols` | 314 | path | package, kind, level (code), scope, include_private (false), limit (200, max 1000), cursor | JSON | `next_cursor`, `total_matched` | no |
| `get_architecture_node` | 286 | path, node | none | JSON `kind: package/symbol/not_found` | n/a | `hint` only when pruned |
| `list_callers` / `list_callees` | 457 / 429 | path, node | depth (1, max 10) | JSON `{node, depth, truncated, edges}` | `truncated` (means "more beyond depth"), no count of unresolved | no |
| `list_supertypes` / `list_subtypes` | 1,182 / 1,167 | path, node | depth, limit, cursor, include_private | JSON | `next_cursor`, `possibly_pruned`, `hint` | `hint` for non-type nodes |
| `suggest_refactors` | 343 | path | scope | JSON `{suggestions, abstained, truncated}` | `truncated` | yes: each suggestion carries the plan call |
| `list_refactor_operations`, `list_refactor_candidates`, `simulate_refactor`, `simulate_split`, `split_sim`, `plan_refactor`, `plan_split_refactor` | 157-545 | path + op args | varies | JSON | varies | `split_sim` abstains with a reason; others no |
| `apply_refactor` | 273 | path, plan | none | JSON | n/a | no; gated since 2026-12-20 (`allow_write_tools: false` opts out) |
| `apply_split_refactor`, `revert_refactor`, `verify_refactor` | 305 / 169 / 132 | path, plan_id | none | JSON; refusal `{error, code:"write_tools_disabled"}` | n/a | refusal names the opt-out key |
| `report_false_positive` | 631 | check_name, file, what_changed, why_false_positive | mechanism, repo, session | prose confirmation naming the queue and the `kibitzer:ignore` alternative | n/a | yes (best in the set) |

Other measured facts: median description 314 chars, longest 1,182; 75 parameter descriptions, only 48 unique, so 2,407 of 8,052 parameter-description chars (30%) are repeated text; several leak implementation names (`MAX_CALL_DEPTH`, `ArchModel::field_accesses`, `SymbolNode::id`); `plan_id`, `partition` and the `plan` body have empty or one-line descriptions; `apply_refactor`'s inline plan schema is 3,320 chars. `split_sim` (514-char description, `{name, files}`) and `simulate_split` (270, `{name, symbols}`) are near-synonyms with different partition shapes. The instructions name 9 of 22 tools; the 13 unnamed are 11 refactor tools (all but `split_sim`) and the two hierarchy tools.

### 2.2 Representative calls (fixture: Go package, TS file, Rust crate; plus this repo)

| Call | Result (abridged) | What the agent must infer |
|---|---|---|
| `run_checks` on `svc.go` | `[Advisory] go-ignored-error: ...:24: discards the last return value via _ ...` then `Dismiss a judged finding: // kibitzer:ignore go-ignored-error -- <why>, on its own line directly above line 24` | Good: finding, rule id, and one exit. The report exit is absent |
| `run_checks` on `app.ts`, `lib.rs` | `all checks passed` (+ for Rust a `note: Rust: 5 checks ran on 1 file ... not run here: 1`) | For TS: nothing says which checks ran. For Rust the note never names the unrun check |
| `run_checks` with `notes:"full"` on `lib.rs` | 9,754 chars, 92 lines, to say "passed" | `full` is the only way to learn what is off; it costs 9.7k chars |
| `list_callers` Go `Report` | one resolved edge, `truncated:false` | fine |
| `list_callees` Go `Run` at depth 1 | 2 edges (`Report` resolved, `os.Remove` unresolved), `truncated:true` | `truncated:true` here means "more exists beyond depth 1", not "output was cut"; unresolved edges are not counted |
| `list_callers` TS `web/app.ts::parse` | `edges:[]` | The real id is `<abs path>/web::parse`; the wrong guess looks identical to "no callers" |
| `list_callers` Rust `fxrs::read` | `edges:[]` | Rust has no call edges (`docs/rust-parity.md`); the response does not say so |
| `get_architecture_node` unknown id | `{"kind":"not_found",...,"exists_but_pruned":false}` | Good: explicit. The other node-taking tools lack this |
| `split_sim` with an empty part | 947-char JSON of empty fields and `abstained:"part b has no files"` | Correct but verbose; the reason is the only useful field |
| `revert_refactor` when opted out | `{"error":"write tools are disabled by \"allow_write_tools\": false ...","code":"write_tools_disabled"}` | Best error in the set: names the fix |
| `report_false_positive` | **not called**: it appends to the shared queue (`mcp.rs:894-896`, `default_queue_path()`), and the tool has no queue-dir parameter | Read the code only; the confirmation text is `false_positive.rs:61-76` |

### 2.3 Other steering channels

| Channel | Observed (real output) | Assessment |
|---|---|---|
| PostToolUse `additionalContext` | Finding line(s), blank line, 3-sentence footer, `Dismiss a judged finding: // kibitzer:ignore <rule> -- <why>, on its own line directly above line N`, `Rules: <ids>` (seen live this session on `svc.go` and `lib.rs`) | Dismiss is concrete and copy-pasteable (good). Report exit is a URL (F1). Footer is constant size regardless of finding count |
| Stop re-check | `kibitzer re-checked N file(s) touched this task (unscoped - ...)` then `file: check: description` lines (`src/task_stop.rs:247-258`); emitted as `hookSpecificOutput.additionalContext` with `hookEventName:"Stop"` (`task_stop.rs:190-195`) | No footer, so no exit offered. UNVERIFIED: whether Claude Code surfaces `additionalContext` for a `Stop` event (it is documented for `PostToolUse`); I did not check |
| Finding wording | Concrete imperative: `rust-ignored-error` ("propagate with `?`, or use `.expect(\"why this cannot fail\")`"). Hedged: `primitive-obsession` ("consider a newtype/value object instead"), `duplicate-code` ("consider extracting a shared function"), `syntax-rules` (rule tag `long-function`, then "consider Fowler's Extract Function (URL)"). Names the problem only: `go-blank-imports` ("has no adjacent comment explaining the side effect") | Wording quality varies per check; see 3.5 for the outcome data |
| `note:` / `hint:` lines | `hint: finding wrong? one-off or accepted: add kibitzer:ignore <rule> -- <why> above the line; a check that is wrong in general: report it (https://...reporting-false-positives.md)` (end of `run_checks` on `hook.rs`) | Same URL-not-tool problem as F1 |
| Check names | The displayed name `syntax-rules-rust` is not accepted by `kibitzer check native` (`syntax-rules`); `kibitzer check native comment-quality` and `parameter-object` return `no checker named ... registered` | An agent cannot reproduce a finding from the name shown |
| CLI help | `kibitzer --help` lists 14 commands; `check` is described as "for wiring into .kibitzer/inspect.json's shell-command checks" (maintainer framing); `status` takes no options; `explain` is absent from this build (in flight) | Fine for a human maintainer; not written for an agent deciding what to run |

### 2.4 Heuristic scorecard

| Heuristic | Score | Evidence |
|---|---|---|
| Discoverability of the right tool | Weak | 9 of 22 named in instructions; order arbitrary; 12 calls total in local transcripts |
| Name and description clarity | Mixed | Good: `report_false_positive`, `get_architecture_node`. Overlap: `split_sim`/`simulate_split`, `simulate_refactor`/`plan_refactor`, `list_checks`/`run_checks`/`architecture_assessment` (three "run checks" tools of different scope) |
| Parameter ergonomics | Weak | `file_path` vs `path`; required absolute `path`; internal identifiers in descriptions |
| Partial-result signaling | Weak outside `run_checks` | F2 |
| Error recoverability | Weak | F3; one good example (`write_tools_disabled`) |
| Size and truncation | Mixed | Caps exist (20 per check, pagination) but 3 of 5 caps give no way to see the rest; no cap on `list_checks` |
| JSON vs prose consistency | Weak | 3 prose tools, 19 JSON tools, `run_checks` mixes finding lines with `note:` lines in one string |
| Write-tool safety | Mixed | All four write tools share one opt-out gate with a good refusal (audit found `apply_refactor` bypassing it; fixed 2026-12-20) |

### 2.5 Replay study (what agents did after a finding)

Method (VERIFIED, scripts in the scratchpad `replay.py`): take hook-log records with at least one failing check and a `tool_use_id` (6,962 distinct ids, 2026-08 to 2026-12-20 by `timestamp_unix`); find the transcript line holding that id (`grep -rlF -f`, 806 transcript files out of 1,782 contain at least one); classify the next K assistant tool calls: `ignore` = an edit whose new text contains `kibitzer:ignore`; `report` = a `report_false_positive` call; `edit_same_file` = an Edit/Write to the flagged file (a fix **or** any other edit, not distinguishable here); else `other`.

| K (next tool calls examined) | matched | edit_same_file | ignore | report | other |
|---|---|---|---|---|---|
| 1 | 2,584 | 307 (11.9%) | 8 (0.3%) | 0 | 2,269 (87.8%) |
| 3 | 2,584 | 402 (15.6%) | 23 (0.9%) | 1 (0.04%) | 2,158 (83.5%) |
| 6 | 2,584 | 458 (17.7%) | 25 (1.0%) | 1 (0.04%) | 2,100 (81.3%) |

By check at K=3 (n >= 100): `markdown-link-integrity` 44.9% edit-same-file (n=118), `go-primitive-obsession` 29.0% (138), `syntax-rules-go` 19.7% (407), `go-ignored-error` 18.3% (252), `syntax-rules-rust` 12.9% (518, ignore 2.5%), `rust-file-size` 9.1% (110), `duplicate-code-cross-file` 7.8% (153), `syntax-rules-python` 4.3% (326), `syntax-rules-javascript` 3.1% (159).

Limits, stated plainly: (1) 2,584 of 6,962 failing records (37%) had a transcript on disk; the rest are unmatched (retention, subagent transcripts, other machines), so the sample is not random. (2) `other` includes "agent read it and judged it acceptable without comment", "agent never saw it", and "agent fixed it later"; the numbers bound ignoring from above, not below. (3) `edit_same_file` over-counts fixes. (4) Wording and note presence are confounded with check type, so the table cannot say wording changes behavior; it only shows the spread (3% to 45%) that an A/B should target. (5) Across all 340,405 tool calls in the same transcripts, 12 are Kibitzer MCP calls (5 `report_false_positive`, 3 `architecture_assessment`, 2 `run_checks`, 1 `suggest_refactors`, 1 `list_refactor_candidates`), vs 2,195 for the `stapler-squad` MCP server; the denominator of sessions that had Kibitzer MCP registered is unknown, so this is a floor on discovery cost, not a rate.

## 3. Proposed surface (compatibility-preserving)

| Area | Change | Compatibility | Measured reason |
|---|---|---|---|
| Envelope | Add `status`, `not_checked`, `next_steps`, `truncation` to every JSON tool response (Section 4) | Additive keys; existing keys keep their meaning | F2, F3 |
| Prose tools | Add `format: "text" \| "json"` to `list_checks`, `run_checks`, `architecture_assessment`; default stays `text` and gains a trailing `next:` line | Additive param | F2; prose cannot carry `not_checked` structurally |
| `path` | `run_checks` accepts `path` as an alias of `file_path` (both documented, `file_path` kept); `path` becomes optional on all tools, defaulting to the server's working directory | Additive; absence used to be an error | F5 |
| Errors | Set MCP `isError: true` on `status:"error"` and `"write_tools_disabled"`; unify to `{status, error:{code, message}, next_steps}` while keeping the top-level `error` string key for one release | `error` key retained; `isError` is a harness-visible change, ship in its own release | F3 |
| Annotations | `readOnlyHint:true` on 16 tools (all but `apply_refactor`, `apply_split_refactor`, `revert_refactor`, `verify_refactor`, `plan_split_refactor`, `report_false_positive`); `destructiveHint:true` on the first three of those | Metadata only | F5 |
| `apply_refactor` gate | Done: all four write tools are on by default; `allow_write_tools: false` opts out (D4) | Behavior change recorded in D4 | F5 |
| Toolsets | `toolset: core \| full` in `.kibitzer/inspect.json` and `kibitzer mcp --toolset`; `core` = `run_checks`, `list_checks`, `report_false_positive`, `architecture_assessment`, `list_architecture_symbols`, `get_architecture_node`, `list_callers`, `list_callees` (11,581 chars, about 2,900 tokens, 62% less than today); default `full` | Opt-in; nothing removed | F4; O3 |
| Synonyms | Mark `simulate_split` "Deprecated: use `split_sim`" in its description; mark `simulate_refactor` as the dry-run of `plan_refactor`; no removal | Description only | F1, scorecard |
| Large responses | `list_architecture_symbols`: add `fields` (projection, default `id,name,kind,file,line`) and relative paths; `architecture_assessment`: add `exclude` and `limit`, default exclude `examples/**`, `testdata/**`? (owner decision D5), append `how_to_see_more` | New params default to today's behavior except `fields`/relative paths, which are a default change: ship `fields` opt-in first | F4 |
| `list_checks` | Group scope globs by language and print each distinct glob list once; add `names_only` | Additive | F4 (13.4k chars) |
| Telemetry | `kibitzer mcp` appends `{ts, tool, status, bytes_out, args_keys}` (no content) to a local jsonl, read by `kibitzer status` | Local file only, off by switch | No MCP usage data exists; cannot justify any removal without it |
| Rust call graph | `list_callers`/`list_callees` return `status:"unsupported"` with `reason` and the SCIP/`rust-analyzer scip` pointer once #200 lands, and `unsupported` with the parity-doc pointer before | Additive | F2, `project_plans/scip-overlay/design.md` 4.5 |
| New tool | `impact` (O5): given changed files or a base ref, return affected packages and tests; wraps `kibitzer architecture affected` for Go packages and Cargo crates (`__ALL__` becomes `status:"not_narrowed"`) | New, read-only | `docs/affected-validation.md`; see D3 |

Nothing is removed. Any later removal needs: 2 releases of the deprecation text, zero logged calls in the telemetry above, and an owner decision.

## 4. Response contract (one envelope for every tool)

```json
{
  "status": "ok | partial | not_found | unsupported | write_tools_disabled | error",
  "results": { },
  "truncation": { "returned": 20, "total": 524, "next": {"tool": "run_checks", "args": {"path": "..."}} },
  "not_checked": [ { "what": "call edges for Rust", "why": "no call-site extractor", "how": "see list_checks language=rust" } ],
  "next_steps": [ { "tool": "list_architecture_symbols", "args": {"path": "...", "package": "..."}, "when": "to find the exact node id" } ],
  "dismiss": { "ignore": "// kibitzer:ignore <rule> -- <why> above the line",
               "report": { "tool": "report_false_positive", "when": "the finding is wrong, not merely unwanted" } }
}
```

Rules, each testable by a contract test that calls every tool in the fixture and asserts the keys:

| Rule | Test |
|---|---|
| `status` is always present and is one of the six values | JSON-schema check on every response of every tool |
| `ok` with an empty `results` is allowed only when `not_checked` is `[]`; otherwise `status` is `partial` | Fixture: Rust `list_callers` must be `unsupported`, wrong node must be `not_found` |
| `not_found` and `unsupported` always carry a non-empty `next_steps` | Assert |
| Every capped list carries `truncation` with `returned`, `total`, and either a `next` call or a stated reason it cannot be paged | Assert on `architecture_assessment` over this repo (today: `+504 more` and nothing) |
| `dismiss` appears only when `results` contains findings; the prose form is one line | Assert; byte budget below |
| Response bytes: `next_steps` + `not_checked` + `dismiss` <= 600 chars; whole response default cap documented per tool | Snapshot test |

Per-tool application:

| Tools | `status` values used | `not_checked` carries | `next_steps` carries |
|---|---|---|---|
| `run_checks` | ok, partial, not_found (missing file: one error, not 7), error | checks that did not run for this language, by name | `list_checks` with `language`; `report_false_positive` shape |
| `list_checks` | ok | n/a | `run_checks` |
| `architecture_assessment` | ok, partial | files excluded by `scope`/size, findings over the per-check cap | call that lists the hidden findings |
| `list_architecture_symbols`, `get_architecture_node` | ok, not_found | pruned private symbols (`possibly_pruned`) | `include_private`, correct `package` spelling nearest match |
| `list_callers`, `list_callees` | ok, partial, not_found, unsupported | `unresolved` count and source per edge (`scip` or `heuristic`, per SCIP design 4.5) | `get_architecture_node`, `list_architecture_symbols` to find the id |
| `list_supertypes`, `list_subtypes` | ok, partial | the Go structural-interface caveat as a machine-readable entry | `get_architecture_node` |
| refactor family | ok, not_found, write_tools_disabled, error | verification not run | next stage in plan -> simulate -> apply -> verify -> revert |
| `report_false_positive` | ok, error | n/a | `kibitzer:ignore` alternative for acceptable sites; queue location |

## 5. Steering copy (each line tied to a finding)

**Server instructions** (replaces the 936-char text; about 900 chars; F1, F2, discoverability):

> Kibitzer judges code (checks, architecture); it does not search it. After editing a file call `run_checks`. A response listing `not_checked` is not a clean bill. For structure: `architecture_assessment` (report), `list_architecture_symbols` (slice, use `fields`). Before changing a function: `list_callers`; `status` other than `ok`, or `unresolved` > 0, means the answer may be incomplete, so follow `next_steps`. For each finding choose one: fix it; add `kibitzer:ignore <rule> -- <why>` above the line if you accept it; call `report_false_positive` if the check is wrong about code you did not change. Go-only refactor tools (`plan_*`, `simulate_*`, `apply_*`) need `allow_write_tools`; start with `suggest_refactors`.

**Tool descriptions** (target <= 350 chars each):

| Tool | Draft | Problem it answers |
|---|---|---|
| `run_checks` | "Run every in-scope check on one file and list findings, plus `not_checked` (checks that did not run for this language). Call after editing. 'No findings' with a non-empty `not_checked` is not 'clean'. Each finding shows how to dismiss it." | F2; current text is 88 chars and says nothing about scope |
| `report_false_positive` | "Report that a check fired on code your edit did not change, or misreads a pattern. Not for findings you merely accept (use a `kibitzer:ignore <rule> -- <why>` comment). Fill `what_changed` and `why_false_positive` with facts. Does not silence the check; it queues a triage report." | F1; the hook never names it |
| `list_callers` | "Who calls `node` (id from `list_architecture_symbols`). Go/TS/JS only. `status:\"not_found\"` means the id is wrong; `unsupported` means this language has no call edges; `unresolved` counts calls the resolver could not follow, so a short list is a lower bound." | F2 |
| `architecture_assessment` | "Whole-repo report: import cycles, layering, coupling, complexity. Output is capped per check; `truncation` says how many are hidden and how to list them. Large (about 20k chars on a 1,270-file repo): prefer `scope` or `list_architecture_symbols` for one package." | F4 |
| `list_architecture_symbols` | "List symbols in the repo model, paginated. Pass `package`, `kind` (type, interface, function, method) or `scope` to narrow, and `fields` to cut size (default page is 79k chars on a 1,330-symbol repo). Use the returned `id` as `node` in other tools." | F4 |

**Instruction-file block** that `kibitzer install` could write (marker-fenced, idempotent: replace between markers, never append twice; about 600 chars; opt-in via `--instructions`, per D1):

```
<!-- kibitzer:begin v1 -->
## Kibitzer
After you edit code, Kibitzer may print findings. For each one: fix it, or add
`kibitzer:ignore <rule> -- <why>` above the line if you accept it, or call the MCP tool
`report_false_positive` if the check is wrong about code you did not change.
"Passed" is not "clean" when the output lists `not checked`.
Before changing a Go/TS function, call `list_callers`; an empty list with `status` other
than `ok` is not "no callers".
<!-- kibitzer:end -->
```

Testable: the block is under 700 chars; running `install` twice yields identical file bytes; removing the markers by hand and re-running restores one block.

## 6. Hook output design

| Element | Today | Proposed | Budget |
|---|---|---|---|
| Findings | one line per finding, up to 20 per check | at most 8 lines total per hook, then `+N more: run_checks({path})`; keep `file:line check: message` | p50 stays at 364 chars; cap p99 at 2,000 (today 5,174; max logged 27,346) |
| Footer | 3 sentences + 2 URLs, up to 638 chars | one line naming the three exits, URL only when MCP is not registered | <= 240 chars, enforced by a test beside `hook_footer.rs`'s existing 638 pin |
| Not-checked | absent except the first-Rust-edit note | a single `not checked: ...` line when any applicable check did not run | <= 120 chars |
| Stop recheck | findings only | same exits line, and the sentence "these may predate your edit" | <= 240 chars |
| Never | n/a | no marketing words ("consider", "worth") in a finding that has one concrete fix; no URL to a doc an agent must fetch to learn the exit; no repeated text across firings in one session (suppress footer after first firing, repeat only the exits line) | Test: second firing in a session has no footer prose |

Footer draft (about 200 chars): `Next: fix it | // kibitzer:ignore <rule> -- <why> (above line N) | report_false_positive(check_name, file, what_changed, why_false_positive) if the check is wrong.` Estimated saving: (638 - 200) chars on every failing firing; the 6,995 logged failing firings would have carried about 3.1M fewer chars (about 770k tokens, INFERRED from the cap, not measured per firing).

The `Stop` hook's `additionalContext` behavior needs one check against Claude Code's hook documentation before its wording is tuned (UNVERIFIED above).

## 7. Error and partial-result design

| Case | Today (measured) | Proposed |
|---|---|---|
| Unknown node id | `edges: []`, `truncated:false` | `status:"not_found"`, `next_steps: [list_architecture_symbols{...}]`, nearest ids by edit distance (<= 3) |
| Language without call edges | `edges: []` | `status:"unsupported"`, `reason`, pointer to parity doc or SCIP overlay |
| Missing file in `run_checks` | 7 advisory lines `reading ...: No such file` | one `status:"not_found"` entry |
| Bad parameters | JSON-RPC `-32602` with serde text | keep the protocol error; wrap the serde message with the parameter name and a corrected example call |
| Write tool when opted out | good (`write_tools_disabled`) | add `isError:true`; keep text |
| Cap reached | `+504 more ... not shown` | `truncation` with a call that lists them |
| Empty filter result | `total_matched:0` | add `status:"ok"` plus `next_steps` listing valid `kind` values and package names when a filter was supplied and nothing matched |
| Unresolved calls | not counted | `not_checked` entry with count; per-edge `source` |

## 8. Evaluation plan

Cost classes follow `~/.claude/skills/sdd/skills/ESTIMATION.md` (bands there are INFERRED). No calendar durations are given; wall-clock blockers are named.

**Study A: replay and live A/B of hook wording (cheapest, run first).**

| Item | Plan |
|---|---|
| Question | Does a footer that names the exits change the fix, ignore and report rates? |
| Design | Hash the session id; variant B (new footer) vs A (current), logged in `hook-log.jsonl` as a new `variant` field; outcome classified by the extended `replay.py` (same method as 2.5, with `edit_same_file` split into fix vs unrelated by re-running the flagged check on the post-edit file) |
| Sample size | Baseline edit-same-file about 15%; detecting +5 points (absolute) at alpha 0.05, power 0.8 needs about 800 findings per arm (two-proportion formula, 2 x 7.84 x 0.1275 / 0.05^2); 6,962 failing records accumulated in 117 days (about 60 a day), so about 1,600 total is roughly 27 days of the maintainer's own volume, or about 70 days if outcomes must come from transcripts (37% matched, 2.5). Classifying from the next hook-log firing on the same file avoids the transcript dependency. Wall-clock blocker: accrual |
| Metrics | fix rate, `kibitzer:ignore` rate, `report_false_positive` calls, rate of ignores with an empty `<why>`, footer chars per firing |
| Decision | Ship B if the fix rate does not drop and ignore-with-reason or report rises; revert if the fix rate falls by 3 points or more with the interval excluding zero |
| Cost class | S to implement (log field, variant switch, extended script), near-zero marginal tokens |

**Study B: controlled fresh-agent comparison (the O2/O3 evidence).**

| Item | Plan |
|---|---|
| Arms | A: control (current instructions and tools), Kibitzer CLI blocked. B: new instructions + descriptions + envelope, `toolset:full`. C: B with `toolset:core`. D: B plus the instruction-file block. Block `kibitzer` on `PATH` in every arm so no arm reaches the CLI (CodeGraph blocked its CLI in both arms after its control reached it in 26 of 28 unblocked runs: its own measurement, motivates the control, not reproduced here) |
| Tasks | 20 seeded tasks across the Go/TS/Rust fixture style: 8 "change this function, who breaks" (callers, including 2 with wrong-id traps and 2 Rust), 6 "edit and handle the finding" (3 true positives, 3 seeded false positives), 4 whole-repo review, 2 write-tool refusals |
| Replicates | 5 per task per arm: 4 arms x 20 x 5 = 400 runs, each an M-class run (80-180k raw tokens, INFERRED), so about 32-72M raw tokens; run in waves of 20 |
| Primary metrics | correct first tool (by task key), calls to a correct answer, tokens to a correct answer, false "clean" claims (agent says safe or clean while `not_checked` or `unresolved` was non-empty), false-positive reports filed on true positives (misuse) |
| Secondary | tools/list tokens per arm, wrong-parameter retries (`-32602` count) |
| Analysis | per-arm proportions with 95% intervals; paired by task; no p-hacking across metrics: the primary is "false clean claims" and "tokens to correct answer" |
| What changes the decision | If B does not cut false clean claims by at least half versus A, drop the envelope work and keep only descriptions (Section 3 rows 1, 3). If C matches B on correctness and uses fewer tokens, make `core` the default for new installs (O3). If D beats B on correct first tool by 10 points or more, ship the instruction block as default-on at install (O2); if it is within 3 points, keep it opt-in. If arms are equal on everything, record that the surface was not the bottleneck and stop |
| Cost class | L (split into harness build S, task authoring M, run waves M each) plus the 400 runs above. Wall-clock blocker: none beyond run throughput |
| Prerequisite | The fixture repos must be realistic enough that agents do not solve tasks without tools; pilot 2 tasks per arm first to check the control arm does not saturate |

## 9. Migration and compatibility

| Phase | Contents | Release rule |
|---|---|---|
| P0 (one release) | Annotations, new descriptions and instructions, `path` alias, `not_found`/`unsupported` additions, MCP telemetry, footer rewrite behind the A/B switch | All additive; golden tests updated in the same PR (`hook_footer.rs` pins 423 and 638) |
| P1 | `format:"json"` on prose tools; envelope keys on all JSON tools; `isError` | Own release, so a harness regression is attributable |
| P2 | `toolset`, `fields`, relative paths opt-in, `list_checks` grouping | Defaults unchanged |
| P3 | Defaults flipped only per the Section 8 decision rules; deprecated synonyms mentioned in release notes | Two releases of warning, zero logged calls, owner sign-off |

Every phase follows the repo's backtest rule (`CLAUDE.md`): changes to finding text or what an edit sees need the replay and corpus run; pure description or schema changes are exempt but need the contract test.

## 10. Risks

| Risk | Mitigation |
|---|---|
| A shorter footer removes the only place agents learn the false-positive exit if they never read the instructions | The footer keeps the exits line; A/B guards the fix rate |
| Naming `report_false_positive` in every footer raises misuse on true positives | Track `report` on findings the agent then fixed (a proxy for misuse) in Study A |
| `isError:true` makes some harnesses abort a turn or hide the body | Ship alone in P1; test in Claude Code first |
| Envelope inflates tiny responses | Budget of 600 chars for the three steering keys; omit empty keys |
| `core` toolset hides `split_sim`, which the instructions currently recommend | Instructions are generated per toolset |
| Writing into `CLAUDE.md`/`AGENTS.md` surprises users | Opt-in flag, markers, `--dry-run` as `install` already offers |
| Evaluation measures a harness quirk, not the surface | Pilot arm saturation check; blocked CLI in all arms; report intervals |
| Replay table is read as causal | It is stated as descriptive in 2.5; only Study A claims an effect |

## 11. Decisions needed from the owner

| # | Question | Recommendation | Evidence |
|---|---|---|---|
| D1 (answers O2) | Write the marker-fenced block at `install`? Add a prompt hook? | Block: yes, opt-in (`--instructions`) first, default-on only if Study B arm D clears 10 points. Prompt hook: no for now | The hook already costs a median 364 chars of finding plus up to 638 of footer per failing edit; agents rarely reach MCP (12 calls in 340,405) so the instruction file is the cheaper reach; no measurement of the block yet |
| D2 (sharpens O3) | Is 22 tools a problem? | Reword: "does `core` (8 tools, about 2,900 tokens) match `full` (22, about 7,600) on correctness?" Ship the option now; decide the default by Study B. Do not merge refactor tools into one `action`-style tool before telemetry shows how they are called | 45% of the payload is the Go-only refactor family; zero local calls to its tools in transcripts except 1 `suggest_refactors` and 1 `list_refactor_candidates` |
| D3 (answers O5) | Add `affected` and impact to MCP for non-Rust languages? | Yes, as one read-only `impact` tool in the envelope, covering Go packages and Cargo crates (the CLI already does both); `__ALL__` surfaces as `status:"not_narrowed"` with the reason. Only the symbol-level call graph stays `unsupported` for Rust until its gate passes | `docs/affected-validation.md` shows validation on 10 stapler-squad commits; the CLI sentinel is in-band, which an envelope fixes |
| D4 | Gate `apply_refactor` behind `allow_write_tools`? | **Superseded by the owner (2026-12-20): all four write tools are on by default and opt out with `"allow_write_tools": false`; no config is needed.** The error code is `write_tools_disabled`. | `mcp.rs:1357-1377` had no gate; tests `apply_refactor_should_RefuseWithOptInRequired_When_AllowWriteToolsUnset` and `..._NotRefuse_When_AllowWriteToolsSet` |
| D5 | Default-exclude `examples/**` and `testdata/**` from `architecture_assessment`? | Make it a documented default with an `include` override; 34 of 85 sampled lines on this repo came from them, but another repo might want them | `/tmp` fixture run, this repo |
| D6 | Fund Study A now and Study B after P0? | Yes; A is S-class and unlocks the footer change, B is L-class and gates P3 | Section 8 |

## 12. What I could not verify

- Whether Claude Code surfaces `additionalContext` for `Stop` (Section 2.3). Not checked against its docs.
- `report_false_positive` was never called (shared queue, no queue-dir parameter); its output text comes from `false_positive.rs:61-76`.
- `apply_refactor` ungated behavior is from reading the handler, not from running a write.
- The runs used the 2026-11-21 debug build; the installed 0.1.30 hook flagged `rust-ignored-error` on `lib.rs` where the debug build's `run_checks` said "all checks passed", so per-check Rust results differ by build. Payload sizes differ by about 5% between the two builds.
- The replay covers 37% of failing records and cannot separate fix from unrelated edits (2.5).
- Whether the Kibitzer MCP server was registered in the sessions behind the "12 calls" count is unknown.
- No agent sessions were spawned; Study B is a design only.
