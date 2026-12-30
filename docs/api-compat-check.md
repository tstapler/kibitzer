# api-compat: public API compatibility check

`api-compat-<lang>` flags a changed public contract before a reviewer has to spot it by hand.
It was raised by a Netflix Deck review where an exported method gained an optional parameter
whose call sites were safe but whose new contract exposed internal-only behavior.

Default check, **advisory** (`Severity::Advisory`), for Go, Rust, Python, JavaScript,
TypeScript and TSX: `api-compat-go`, `-rust`, `-python`, `-javascript`, `-typescript`,
`-tsx`. Run one by name: `kibitzer check native api-compat-go path/to/file.go`.

`api-compat-java` and `api-compat-kotlin` are **opt-in**: registered, reachable by name and with
`kibitzer check enable`, but not in `default_checks()` until they pass the promotion evidence rule
(a false-positive upper bound of at most 40% and an independent labeler). The backtest below is counts only.

## How it works

For each file the checker compares the working-tree version with the file at the merge base
and diffs the **public symbols** of the two. Only `git` (`rev-parse`, `merge-base`, `show`,
all bounded by `git_cmd`'s budget) and tree-sitter are used; no compiler, type-checker or
build. The merge base is `HEAD` against the first of `origin/HEAD`, `origin/master`,
`origin/main`, `master`, `main` that resolves, else `HEAD` itself (uncommitted edits against
the last commit). Set `KIBITZER_API_COMPAT_BASE=<rev>` to pin the comparison ref (used by
the backtest script; it overrides the default for the whole process). The resolved merge base
is reused only while `HEAD` and the candidate refs are unchanged (re-checked at most once per
second), so a commit, rebase or fetch is seen by the next request; the repo root is cached for
30 s. The daemon's result cache is also keyed on the baseline file, and for Go on the sibling
`.go` files, so those events invalidate cached findings too.

No finding when the file is new, outside a git repo, the baseline cannot be read in budget,
or the file is a test file or generated (`*.pb.go`, `zz_generated*`, `*_pb.ts`, `/gen/`,
`.d.ts`, `.css.ts`, or a `@generated` / `DO NOT EDIT` / `Code generated` banner).

## What it reports

| Change | Class |
|---|---|
| Public symbol removed, renamed, or no longer public/exported | breaking |
| Parameter removed, reordered, retyped, or a required one added | breaking |
| Return type changed | breaking |
| Optional parameter added (variadic, default value, `?`) | additive (review needed) |
| Previously private symbol made public | additive (review needed) |
| Member added to an existing Go interface / Rust trait (no default) | breaking |
| Required member added to an existing TS interface, variant added to a Rust enum | additive (review needed) |
| Only private / unexported code changed | no finding |
| New public symbol (no declaration of that name at the merge base) | no finding |

A finding is one line: the symbol, the class, `before:`/`after:` declarations, and a
remediation sentence. Breaking: *preserve the public contract, keep a deprecated alias or
compatible shim, or document and version the intentional break*. Additive: *keep the original
signature and move specialized behavior behind a private helper, or document the intentional
API change*. A removal is reported at line 1 (the symbol no longer has a line); when an added
symbol has the same parameters and return type the message names it as the likely rename.

## Private made public

A head public symbol is compared with the declarations that were **not** public at the merge base
(`src/api_compat/promotion.rs`). A match needs the same owner and the same kind, and is reported
once, with the old and new declarations:

| Language | Counts as made public |
|---|---|
| Go | `doWork` to `DoWork` (any casing change, including `url` to `URL`), old name gone |
| Rust | no modifier, `pub(crate)`, `pub(super)` or `pub(in ..)` to `pub`; a private `mod` made `pub` |
| Python | `_name` to `name` (old name gone), or a private definition added to `__all__` |
| JavaScript | a local declaration gains `export` (in any form); member `#x` or `_x` to `x` |
| TypeScript / TSX | as JavaScript, plus a `private`/`protected` member made public |
| Java | package-private member or type made `public` |
| Kotlin | `private` or `internal` declaration made public (no modifier, or `public`) |

Members of a type or module that was itself just made public are not repeated. When the default
export changes to point at a private declaration, only the breaking `default` change is reported.
No promotion is reported for a file whose base uses `module.exports`, `exports.` or `export =`,
or builds `__all__` at runtime, because its base API cannot be read.

## Language scope

| Language | Public means | Tracked |
|---|---|---|
| Go | Capitalized names | functions, methods (exported receiver only), types, consts, vars, struct fields (changed/removed), interface methods (changed/removed/added) |
| Rust | bare `pub`, reached through `pub mod` | functions, inherent `pub fn` methods, structs, enums, traits, aliases, consts, statics, mods, `pub` fields, variants, trait methods. `pub(crate)`/`pub(super)`/`pub(in ..)` are internal; trait-impl methods are not checked |
| Python | no leading `_`; a top-level `__all__` list replaces the convention | functions, classes, public methods and `__init__` |
| JavaScript | ES `export` (declarations, `export { a as b }`, `export default`, re-exports) | functions, classes and public members (not `#x` or `_x`), consts, arrow functions |
| TypeScript / TSX | as JavaScript, plus `private`/`protected` members are non-public | also interfaces and their members, type aliases, enums |
| Java (opt-in) | `public` types, top level and nested, with their `public` members; interface members unless `private` | classes, interfaces, enums (constants), records (components), annotation types (elements), methods, constructors, fields. Parameter types only, so a parameter rename, annotation or `final` is no change, in an overload group too; varargs count as optional. `@Override` methods are not API, and a class with no constructor has an implicit no-arg one, so adding a constructor is breaking. `protected` and package-private are non-public, so narrowing reports as removed. New abstract methods, record components and required annotation elements are breaking when added to an existing type; new enum constants are additive |
| Kotlin (opt-in) | no modifier or `public` (the default); `private`, `internal` and `protected` are non-public | classes, interfaces, enums (entries), objects, companions, functions (extension receivers in the key), properties (including `val`/`var` constructor parameters), primary and secondary constructors, type aliases. Parameter names count (named arguments) but parameter annotations do not; a default value or `vararg` makes a parameter optional; an unspecified return type is `Unit` for a block body and unknown for an expression body, and an explicit type added to or dropped from an inferred function or property type is no change. `override` members are not API; a class with no primary or secondary constructor has an implicit no-arg one |

Coverage is a compile-time decision: `api_compat::supports` matches `Language`
exhaustively, so adding a language fails to build until it is marked supported or given a
reason (Bash currently carries one).

Parameter comparison ignores what a caller cannot observe: Rust `mut` bindings, destructured
parameter names (TS compares the type annotation), Python annotations and default values,
and comments. Making a parameter optional is reported as additive, not breaking. Unannotated-to-annotated return types in Python/JS/TS are not changes.

## Known limits (non-detections and noise)

- **Java and Kotlin modifier-only changes** (`final`, `abstract`, `static`, `open`, `suspend`,
  `throws`, a property's setter visibility) are not classified on types, fields, properties or
  callables alike, and an added supertype or `implements` entry reads as a changed declaration
  (breaking). A Java method's or Kotlin function's own type parameters compare by position, so renaming
  `<T>` to `<U>` is no change; renaming a class's type parameter still reads as a change.
- **Kotlin test source sets.** The test-file exclusion matches whole directory components
  (`test`, `tests`, `spec`, `testing`) and `*Test.kt`-style names, not `commonTest`, `androidTest`
  or `jvmTest`, so a helper in one of those source sets reports like production code. Disable
  `api-compat-kotlin` for them with `scope` in `.kibitzer/inspect.json`.
- **Java and Kotlin overloads share one key**, so removing or changing one reports "has several
  declarations and one was changed or removed" rather than naming the overload; adding one is
  silent.
- **Java and Kotlin parse errors give no verdict.** Any syntax error in a Java file, and a Kotlin
  error at the top level or inside a function body or property initializer, skips the file, because
  the grammar drops later declarations and they would read as removed. Kotlin one-line class
  bodies the grammar wraps in a nested ERROR node are still read, but a one-line body with two
  members separated only by whitespace, and a one-line `companion object { .. }`, produce a
  top-level ERROR and are skipped; the multi-line forms are checked.

- **Per-file view.** A symbol moved to another file reports as removed. Go is exempt: a
  symbol that now lives in a sibling `.go` file of the same package is not reported. Moves
  between Rust modules or JS/TS/Python files are indistinguishable from removals.
- **Go casing is the visibility marker**, so making a Go name public is also a rename. The
  finding says "was private and is now public as `Name`"; an unrelated new `Name` added while the
  private `name` of the same kind is deleted reads the same way.
- **Promotions not detected**: a move to another file combined with a promotion; a Python import
  or constant added to `__all__`; `self._x` behind a new property; a JS wrapper (`export default
  memo(C)`) or `declare` statement; a lone `private set`; Go `_x` to `X` and `type A = a`; a
  change of kind at the same time (`const` to function); a Rust `pub use` of a private item.
- **Deleting `__all__`** makes every unprefixed definition public, so each private one is reported.
- **Dynamic exports are invisible**: CommonJS `module.exports`/`exports.x`, `__getattr__`,
  `globals()` assignment, `Object.assign` on exports, computed export names.
- **Re-exports are opaque**: `export * from` and `from x import *` are not resolved; only the
  JS/TS re-export statement itself is compared. Rust `pub use` statements are not read at all.
- **`__all__` is trusted.** When present, only listed names are checked, so a public name
  missing from `__all__` is not covered. A list built dynamically (`__all__ += other.__all__`)
  contributes only its literal names.
- **No type resolution.** Type changes are textual: `string` to `str` alias, or a type alias
  whose target changed, are not seen through. Changes that touch only generics or bounds
  (`F[T any]` to `F[T comparable]`, `f<T>` to `f<T: Copy>`) or qualifiers (`async`, `unsafe`)
  with identical parameters and return type are not reported. Parameter *names* are ignored
  in Go, Rust and TypeScript (not API there) but compared in Python (keyword arguments).
- **Property setters** (`@x.setter`, `set x()`) share the getter's key and are not tracked
  separately; tuple-struct fields and Go `type A = B` aliases are not tracked.
- **Reflection, macros and conventions the grammar cannot see**: Rust `macro_rules!`
  generated items, `#[non_exhaustive]`, Go build tags (platform variants of one function
  compare as separate files), Python decorators that register a function with a framework
  (the function reads as removed when deleted), `__slots__`/dataclass fields.
- **Generated code** is skipped by the path and banner rules above; other generators with
  no recognizable banner will produce findings. Disable per repo with `disabled` in
  `.kibitzer/inspect.json` or scope the check (docs/suppressing-checks.md).
- **Binaries and applications.** `pub` in a Rust binary crate, or `export` in an app's
  internal TS modules, is not a published API. The findings are correct about the contract
  but may not matter; scope the check to library paths.
- Interface/trait additions are judged without knowing who implements versus calls.
- **Not detected (reported in review, left as known limits)**: Go value-to-pointer receiver
  changes; a Rust trait method losing its default body; Rust `#[doc(hidden)]` and
  `#[non_exhaustive]` are not read, so a hidden `pub` item is treated as API and adding an
  enum variant is reported as additive even though it breaks exhaustive matches; `pub fn`
  replaced by a `pub use`/`from m import f` re-export reads as removed; inherent `impl`
  blocks for types declared in another file are not tracked; TS overload implementation
  signatures are compared like the overloads; `.mts`/`.cts` files and Go `internal/`
  packages are not special-cased.
- **A bad `KIBITZER_API_COMPAT_BASE`** (unresolvable ref) disables the check silently.
- **Edit-time anchoring.** These findings are exempt from the hook's changed-line scoping
  (a removal has no line in the edited file) and are reported at the declaration, or line 1
  for removals.

## Suppressing

Same mechanism as every check (docs/suppressing-checks.md): put
`kibitzer:ignore api-compat-go -- <concrete reason>` on the row above the flagged
declaration. A removal is anchored to line 1, so put the directive on the first line of the
file. Turn a language off with `"disabled": ["api-compat-tsx"]`.

## Backtest

Replay: `scripts/api-compat-backtest.sh <repo> <lang> <ext> [N]` checks out each of a
repo's last N non-merge commits touching `*.<ext>` in a throwaway worktree and runs the
checker on every modified file with the comparison ref pinned to the commit's parent
(`KIBITZER_API_COMPAT_BASE=<sha>~1`). That is the same comparison a PR review sees, applied
to real history. The corpus repos in `docs/backtest-repos.md` are shallow clones with no
history to replay, so repos with local history were used. `scripts/backtest-triage.py run`
re-executes a checker on a clean checkout, where a diff-based check finds nothing by design, so
the replay's findings are recorded with `scripts/backtest-triage.py mark` instead: one verdict per
finding in `docs/backtest-triage/<repo-slug>/api-compat-<lang>.jsonl`, the commit in the note.
The store is keyed by `(file, line, rule)`, so findings from different commits that share a key
(for example several removals anchored to line 1 of one file) collapse to one record.

Run 2026-12-08 on the final build, 150 commits per repo (100 for the smaller ones; kibitzer has
69 Rust commits):

| Repo | Language | Findings | True positive | Needs discussion | False positive |
|---|---|---|---|---|---|
| tstapler/go-git | Go | 5 | 2 | 2 | 1 |
| tstapler/stapler-squad | Go | 55 | 47 | 8 | 0 |
| tstapler/stapler-squad `web-app` | TypeScript | 32 | 15 | 17 | 0 |
| tstapler/kibitzer | Rust | 31 | 15 | 13 | 3 |
| tstapler/stelekit | Python | 5 | 5 | 0 | 0 |

128 findings, 4 false positives (3%), 120 verdicts stored (8 key collisions). Verdict rules:
a change to a callable's parameters, return type or declaration is a **true positive** whether or
not the maintainer intended it; a new member on an existing interface/trait is **needs
discussion** (it breaks implementers, not callers), as is a declaration that was only extended;
a removal is a **false positive** when `git grep` finds a definition of the same name in the same
directory at that commit (a move or split), otherwise a true positive. The rule is mechanical, so
a removal whose name is redefined for an unrelated purpose would be misjudged; the three Rust
false positives are `Finding` structs moved between modules. The replay of the first run
(165 findings, including tstapler/dotfiles Python and stapler-squad's earlier history) bounded the
false-positive rate at 11% (removals whose name was still referenced); the 3% above is the
measured rate for removals under the stricter definition test, and 11% stays the conservative
bound. Not re-run this time: tstapler/dotfiles (history needs a clean checkout of git-lfs
pointer files) and stelekit JavaScript (16 files, too thin to exercise the checker).

The replay also surfaced one real false positive, now fixed: a Go multi-value return list that
only gained a trailing comma was reported as a return-type change
(`go_trailing_comma_in_multi_value_return_is_not_a_change`).

False-positive classes found by the first replays, each fixed and covered by a test:

| Class | Example | Fix |
|---|---|---|
| Test files and `Test*` functions | `func TestWindowsValidPath` removed | skip files `is_test_file` matches |
| Generated protobuf TS | 9,553 findings from `*_pb.ts` | path markers and `@generated` banner |
| Added struct field / optional TS member / enum member | 25 of 58 Rust findings | no longer reported (adding is compatible for callers) |
| Comment-only edit inside a multi-line type | Go `Config.Core` anonymous struct | comments stripped from compared text |
| `mut self` to `self` | `Pending::commit` | binding modes ignored |
| Destructured parameters | `useTerminalStream({ a, b })` | compared by type annotation |
| Typing an untyped Python signature | `def main(args)` to `args: Namespace` | annotations and defaults ignored |
| Return annotation added in JS/TS/Python | `close()` to `close(): number` | not a change |
| `const` turned into a re-export | `visuallyHidden` | not a change |

### Java and Kotlin (opt-in, counts only)

Run 2026-12-29 with `scripts/api-compat-backtest.sh` on a debug build, history deepened as
needed: google/gson (Java, `-n 50`: 45 commits, 159 files, 3 findings: 1 abstract method added to an
internal abstract class, 1 promotion, 1 removal) and cashapp/turbine (Kotlin, `-n 150`: 89
commits, 198 files, 63 findings: 14 additive, 49 breaking, of which 12 "several declarations",
18 "no longer public", 6 "declaration changed", 4 parameter or return changes). Not triaged and not
independently labeled, so no rate is claimed and neither language is a default.

### Private made public

Run 2026-12-26: the pre-change build (`d3e1c29`) and the build with promotion detection replayed
the same commits. The only differences are added "was private and is now public" findings, except
two go-git "interface method added" breaking findings that a promotion replaced (the interface
already had the unexported method, so nothing outside the package could implement it).

| Language | Repos (commits replayed) | Promotions | False positive | Needs discussion |
|---|---|---|---|---|
| Go | go-git (1000), stapler-squad (1100) | 27 | 0 | 0 |
| Rust | kibitzer (333), ripgrep (500), zerobrew (255) | 5 | 0 | 0 |
| Python | dotfiles (150), stelekit (11), rich (600), click (600) | 3 | 0 | 0 |
| JavaScript | svelte (400) | 11 | 0 | 1 |
| TypeScript | stapler-squad (150) | 3 | 0 | 0 |
| TSX | stapler-squad (150) | 6 | 0 | 0 |

A finding is a false positive when the declaration was not private at the parent commit or is not
public at the commit. 0 of 55 (one-sided 95% upper bound 5%); the per-language samples are much
smaller, so Rust (0 of 5, bound 45%) and Python (0 of 3, bound 63%) say little on their own. The
verdicts were labeled by the change's author, not an independent labeler. The "needs discussion"
case is svelte's `SSRState.#title`, replaced by a new public `title` string. 51 records are stored
under `docs/backtest-triage/` (4 key collisions). These figures cover promotions only: the
removal and signature-change rate on JavaScript is still unmeasured.

`kibitzer check backtest api-compat-<lang>` over local session transcripts reported no promotions
(Rust: 62 other findings; the other five: none).
| Symbol moved within a Go package | `Repository` split into another file | sibling files consulted |
| Rename hint on empty parameter lists | `startup()` "renamed to" `endpoint()` | hint needs parameters |
| Vanilla-extract `.css.ts` exports | 13 removed style constants | skipped |

## Cost

Per file: one `git show` (repo root is cached for 30 s per directory; the merge base is re-validated once per second), then
two tree-sitter parses only when the file differs from its baseline. In a hook the root and
merge-base lookups add up to a few extra git calls per edit, all inside the 5 s hook git budget.
