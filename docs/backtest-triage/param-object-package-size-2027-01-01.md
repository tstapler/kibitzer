# `parameter-object` and `package-size-<lang>` corpus runs for TS/JS/Python/Java/Kotlin (T3.1c, T3.6j, 2027-01-01)

Plan tasks T3.1c and T3.6j (`project_plans/non-rust-parity-extraction/implementation/plan.md`): run
`parameter-object` over the five non-Go languages and the opt-in `package-size-<lang>` names, and record
counts plus an unlabeled sample. **No check is promoted, the `parameter-object` exclusion is not lifted, and no
`language-parity.md` cell moves.** The sample carries no verdict; labeling by an independent labeler is a
separate later step, and no false-positive rate is claimed here. A promotion needs the owner's rule (every
finding triaged, Wilson 95% upper bound of the false-positive rate at most 40%, an independent labeler).

## Procedure

- Build: debug build of `origin/master` `5c3a8e10` (v0.1.38), **plus one local measurement change that is not
  in this PR**: `EXCLUDED_LANGUAGES` in `src/parameter_object.rs` emptied. On the shipped build `parameter-object`
  is silent for JavaScript, Python, Java and Kotlin (`in_excluded_language`); it printed 0 findings on django
  and eslint before the change, and the code gives the same for Java and Kotlin. TypeScript is not excluded, so
  angular's count is the shipped behaviour. The only source difference between the two runs is this one hunk:

  ```diff
  -const EXCLUDED_LANGUAGES: &[Language] = &[
  -    Language::JavaScript,
  -    Language::Python,
  -    Language::Java,
  -    Language::Kotlin,
  -];
  +const EXCLUDED_LANGUAGES: &[Language] = &[];
  ```
- Machine under heavy load (load average 14 to 17), one check on one repo at a time, so timings are not recorded.
- Clones (shallow, one commit each, at the SHAs the T3.7 runs used; newer than the pins in
  `docs/backtest-repos.md`):

| Repo | Language | Commit |
|---|---|---|
| `django/django` | Python | `6826994b54ae1bda423839601b630dcb849cf749` |
| `eslint/eslint` | JavaScript | `1f911d79da7333141dcb4cc2ab6cd57da2aa9a11` (the pin) |
| `angular/angular` | TypeScript | `cc84d0dcd204001988a4ff0214d71c4066f46199` |
| `android/nowinandroid` | Kotlin | `2982e63cb691ad49cd009aab43dc206fee6699c2` |
| `ktorio/ktor` | Kotlin | `5a35a5544c707a34163cff20c2ac5ea2796e7ad2` |
| `apache/cassandra` | Java | `afbf83d68d22b5106082adc076b26606aa33b58d` |

- Command, per check, from an empty directory with `HOME`, `XDG_CACHE_HOME`, `KIBITZER_DUPLICATE_INDEX_DIR`
  and `KIBITZER_BACKTEST_CACHE` under a private directory and no config file:
  `kibitzer check architecture <name> <repo-dir>`. That path runs the checker unscoped.
- Findings in files of another language than the repo's are dropped from the counts: angular 3 `.js`,
  cassandra 59 `.py`, ktor 1 `.py`, django 2 `.js` (all `parameter-object`); `package-size-*` directories that
  hold no file of the repo's language are dropped the same way (ktor 1).
- Not run: Spring (Java), home-assistant (Python) and vscode/deno (TS/JS), because of machine load. Each
  language has one repo except Kotlin (two), so no cross-repo claim is made for the others.

## Counts (every finding printed; counted by extension with the sampling script over the stored output)

| Check | django (py) | eslint (js) | angular (ts) | nowinandroid (kt) | ktor (kt) | cassandra (java) |
|---|---|---|---|---|---|---|
| `parameter-object` | 695 | 118 | 1,119 | 37 | 412 | 4,219 |
| `package-size-<lang>` | 69 | 26 | 116 | 0 | 37 | 148 |

`package-size-*` agrees with the T3.7b to T3.7d counts (69, 26, 116, 0, 148; ktor 38 there, 37 here after the
language filter). angular `parameter-object` reproduces T3.7d: its 1,138 was a raw line count of the output
file, which includes 19 continuation lines of multi-line messages; the `.ts` finding count there is 1,119, and
after stripping the corpus path prefix the two runs' finding lines are identical (`diff` of the sorted lines is
empty). T3.7d's page (`tsjs-group-2026-12-31.md`) still carries the 1,138 line count.

Shape notes for a labeler's rubric, not verdicts (regex counts over the printed paths, so indicative):
findings whose path has a `test`, `tests`, `docs`, `examples`, `benchmark(s)` or `testing` directory segment:
django 96 of 695, eslint 39 of 118, angular 115 of 1,119, nowinandroid 1 of 37, ktor 54 of 412, cassandra 933
of 4,219. Python and JavaScript parameters carry no type, so a group is keyed on the name alone (for example
eslint `docs/_examples/.../test-file.js:9`, 29 functions sharing `(a, b)`). Kotlin groups can be generated
interop stubs (ktor `ktor-network/androidNative32/src/SocketUtils.androidNative32.kt:12`). `package-size-*`
prints a directory, not `file:line`, and counts test and tooling directories as packages.

## Sample

`docs/backtest-triage/param-object-package-size-2027-01-01.sample.json` holds 326 findings: all of a
(repo, check) pair's findings when it has 30 or fewer, otherwise one random finding from each of 30 equal strata
of the sorted list (seed 37), drawn by `param-object-package-size-2027-01-01.mk_sample.py` next to this page (not by
`scripts/backtest-triage.py sample`; the script cannot be re-run from the repo alone, because the per-check
output and the clones are not committed). Each record has file, line, rule, message, repo, sha, check, a
permalink (null for `package-size-*`) and the pair's total (`stratum_size`). It has no verdict field and no
triage-store rows exist for it. Thirty per pair is chosen so that one language can reach the 30-finding
minimum of the ADR-006 rule (`--min-n 30`) with a single labeled repo; it does not by itself meet the
promotion rule.

## Pending

- Independent labeling of the sample (separate task), then the Wilson bound per language and the decision
  whether `EXCLUDED_LANGUAGES` loses that language (T3.1c) and whether `package-size-<lang>` moves (T3.6j).
- Spring, home-assistant, vscode and deno, if the labeler needs a second repo per language.
