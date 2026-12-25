#!/usr/bin/env bash
# Self-tests for scripts/rust-backtest.sh and scripts/registry-diff-gate.sh (validation.md rows
# for Story 1.6). Usage: scripts/rust-backtest-selftest.sh [backtest|gate|cache|all]
# Uses KIBITZER_BIN (default: release build of the current tree) on tiny fixture repos; no
# corpus clone is touched.
set -euo pipefail

SELF_DIR=$(dirname "${BASH_SOURCE[0]}")
# shellcheck source=scripts/rust-backtest.sh
source "$SELF_DIR/rust-backtest.sh"

WORK=$(mktemp -d "$BT_CACHE/selftest.XXXXXX" 2>/dev/null || { mkdir -p "$BT_CACHE" && mktemp -d "$BT_CACHE/selftest.XXXXXX"; })
trap 'rm -rf "$WORK"' EXIT
FAILED=0
pass() { echo "PASS $1"; }
fail() { echo "FAIL $1: $2"; FAILED=1; }
expect() { # expect <name> <description> <command...>: passes when the command succeeds
  local name=$1 what=$2
  shift 2
  if "$@"; then pass "$name"; else fail "$name" "$what"; fi
}

git_fixture() { # git_fixture <dir>: commits everything under <dir>
  git -C "$1" init -q
  git -C "$1" add -A
  git -C "$1" -c user.name=selftest -c user.email=selftest@example.invalid commit -qm fixture
}

# A tiny repo whose Rust file trips syntax-rules-rust (magic literal), at CODE_ROOT/fix/proj.
make_corpus() {
  local repo=$WORK/code/fix/proj
  mkdir -p "$repo/src" "$repo/target" "$repo/third_party" "$repo/tests" "$repo/.kibitzer"
  printf 'fn f(x: i32) -> i32 {\n    if x > 4242 { return 4242 + 1717; }\n    x * 4242 + 1717 - 4242\n}\n' >"$repo/src/a.rs"
  printf 'fn t() {}\n' | tee "$repo/target/x.rs" "$repo/third_party/y.rs" "$repo/tests/z.rs" >/dev/null
  printf '{"checks":[{"name":"planted","command":"touch %s/SENTINEL","severity":"advisory"}]}\n' "$WORK" >"$repo/.kibitzer/inspect.json"
  git_fixture "$repo"
  export CODE_ROOT=$WORK/code
}

count_check() { grep -c " — $1: " "$2" || true; }

test_enumeration() {
  local snap
  snap=$(bt_snapshot fix/proj 2>/dev/null)
  [ -f "$snap/src/a.rs" ] && [ ! -e "$snap/target" ] && [ ! -e "$snap/third_party" ] && [ ! -e "$snap/tests" ] && [ ! -e "$snap/.kibitzer" ]
}

test_clone_missing() {
  # shellcheck disable=SC2016  # $1 and $CODE_ROOT expand inside the generated stub
  printf '#!/usr/bin/env bash\necho "$1" >"%s/clone-called"\nmkdir -p "$CODE_ROOT/$1/.git"\n' "$WORK" >"$WORK/clone-stub.sh"
  chmod +x "$WORK/clone-stub.sh"
  BT_CLONE_CMD=$WORK/clone-stub.sh bt_require_repo absent/repo 2>/dev/null && [ "$(cat "$WORK/clone-called")" = absent/repo ]
}

# The planted `command` check must not run through the harness invocation, and MUST run through
# a plain `kibitzer run` (negative control: proves the plant is live and the test not vacuous).
test_sentinel() {
  local repo=$CODE_ROOT/fix/proj
  rm -f "$WORK/SENTINEL"
  bt_run "$BIN" sentinel-harness "$BT_CORPUS_CONFIG" "$repo" "$WORK/sentinel"
  [ ! -e "$WORK/SENTINEL" ] || { echo "sentinel created by the harness invocation" >&2; return 1; }
  (cd "$WORK" && "$BIN" run "$repo" >/dev/null 2>&1) || true
  [ -e "$WORK/SENTINEL" ] || { echo "negative control: plain run did not execute the planted check" >&2; return 1; }
  rm -f "$WORK/SENTINEL"
}

# Wrapper "build" that runs the real binary but drops syntax-rules-rust lines and appends a
# synthetic finding of a second check, so the pair differs in exactly two named checks.
make_different_build() {
  # shellcheck disable=SC2016  # the wrapper's $@ and $1 are meant to expand when it runs
  printf '#!/usr/bin/env bash\n"%s" "$@" | grep -v " — syntax-rules-rust: "\n[ "$1" = run ] && echo "[advisory] x — synthetic-extra: only in head"\nexit 0\n' "$BIN" >"$WORK/different-bin"
  chmod +x "$WORK/different-bin"
}

run_pair() { # run_pair <base-bin> <head-bin> <tag>
  local snap
  snap=$(bt_snapshot fix/proj 2>/dev/null)
  bt_run "$1" "$3-base" "$BT_CORPUS_CONFIG" "$snap" "$WORK/$3.base"
  bt_run "$2" "$3-head" "$BT_CORPUS_CONFIG" "$snap" "$WORK/$3.head"
  PAIR_SNAP=$snap
}

test_known_different_pair() {
  run_pair "$BIN" "$WORK/different-bin" different
  [ "$(cat "$WORK/different.base.cache")" != "$(cat "$WORK/different.head.cache")" ] || { echo "builds shared a cache dir" >&2; return 1; }
  ! bt_diff fixture "$WORK/different.base.out" "$WORK/different.head.out" "$PAIR_SNAP" /dev/null >"$WORK/different.report" 2>&1 \
    && grep -q "DIFF syntax-rules-rust" "$WORK/different.report" && grep -q "DIFF synthetic-extra" "$WORK/different.report"
}

test_identical_pair() {
  run_pair "$BIN" "$BIN" identical
  bt_diff fixture "$WORK/identical.base.out" "$WORK/identical.head.out" "$PAIR_SNAP" /dev/null >/dev/null
}

# Gate semantics, all with the fixture repo as the whole corpus and --no-assessment off.
gate() { # gate <expected-file> [extra args]
  local expected=$1
  shift
  BT_OUT=$WORK/gate-out-$RANDOM bash "$SELF_DIR/registry-diff-gate.sh" "$expected" --base-bin "$BASE_BIN" --head-bin "$HEAD_BIN" --repos fix/proj "$@" >"$WORK/gate.log" 2>&1
}

test_gate_empty_fails() { : >"$WORK/empty.txt"; ! gate "$WORK/empty.txt" --no-assessment && grep -q "UNLISTED" "$WORK/gate.log"; }
test_gate_partial_fails() {
  printf 'syntax-rules-rust  # only one of the two differences\n' >"$WORK/partial.txt"
  ! gate "$WORK/partial.txt" --no-assessment && grep -q "synthetic-extra.*UNLISTED" "$WORK/gate.log" && grep -q "syntax-rules-rust.*(listed)" "$WORK/gate.log"
}
test_gate_listed_passes() {
  printf 'syntax-rules-rust fix/proj  # removed by the wrapper\nsynthetic-extra  # added by the wrapper\n' >"$WORK/listed.txt"
  gate "$WORK/listed.txt" --no-assessment && grep -q "GATE PASS" "$WORK/gate.log"
}
test_gate_identical_passes() { HEAD_BIN=$BIN BASE_BIN=$BIN gate "$WORK/empty.txt" && grep -q "no difference" "$WORK/gate.log"; }

# --time verdicts on fabricated timing series (no builds, no corpus).
time_fixture() { # time_fixture <base-secs...> / <head-secs...> written to $WORK/t.base, $WORK/t.head
  printf '%s\n' 100 101 99 >"$WORK/t.base"
  printf '%s\n' "$@" >"$WORK/t.head"
}
test_time_total_fails() { time_fixture 120 121 119; ! BT_NOISE_PCT=0 bt_time_report r 0 "$WORK/t.base" "$WORK/t.head" | grep -q "PASS" ; }
test_time_noise_raises() { time_fixture 120 121 119; BT_NOISE_PCT=12 bt_time_report r 0 "$WORK/t.base" "$WORK/t.head" | grep -q "TOTAL delta.*PASS"; }
test_time_check_fails() {
  time_fixture 100 101 99
  printf '%s\n' 1 1 1 >"$WORK/c.base"
  printf '%s\n' 8 8 8 >"$WORK/c.head"
  ! BT_NOISE_PCT=0 bt_time_report r 0 "$WORK/t.base" "$WORK/t.head" newcheck "$WORK/c.base" "$WORK/c.head" >"$WORK/time.report" \
    && grep -q "CHECK newcheck.*FAIL" "$WORK/time.report"
}
test_time_noise_mode() { bt_time_report r 1 "$WORK/t.base" /dev/null | grep -q "NOISE r 2.00%"; }

# Old-schema cache discard (Task 1.2e): the baseline binary populates cache.json (no `schema`
# key); the head binary pointed at the same cache dir must discard it, not serve it, and its
# rebuilt model carries the Rust params/trait methods while Go symbols stay identical.
CACHE_BASE_REV=${KIBITZER_CACHE_BASE_REV:-032e92f^}

make_cache_fixture() {
  local d=$WORK/cachefix
  mkdir -p "$d/src"
  printf 'pub trait T { fn d(&self, a: i32, b: i32) -> i32 { a + b } }\npub struct S;\nimpl S { pub fn m(&self, cfg: &str, n: u32) -> u32 { n } }\n' >"$d/src/lib.rs"
  printf 'pub fn extra() {}\n' >"$d/src/extra.rs"
  printf 'package main\n\nfunc Add(a int, b int) int { return a + b }\nfunc main() { _ = Add(1, 2) }\n' >"$d/main.go"
  printf 'module fx\n\ngo 1.21\n' >"$d/go.mod"
  git_fixture "$d"
}

cache_hook() { # cache_hook <bin> <file>: one PostToolUse hook call against the shared cache dir
  printf '{"cwd":"%s","hook_event_name":"PostToolUse","tool_input":{"file_path":"%s","content":"x"}}' \
    "$WORK/cachefix" "$WORK/cachefix/$2" | "${BT_ENV[@]}" KIBITZER_NO_AUTO_DAEMON=1 timeout 120 "$1" hook >/dev/null 2>&1 || true
}

test_old_schema_cache_discarded() {
  local base head cache json
  base=$(bt_build_rev "$CACHE_BASE_REV") || return 1
  head=$BIN
  make_cache_fixture
  bt_iso cache-e2e
  cache=$BT_ISO/cache/kibitzer/cache.json
  cache_hook "$base" src/lib.rs
  cache_hook "$base" src/extra.rs
  json=$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print("schema" in d, len(d["entries"]))' "$cache") || return 1
  echo "baseline cache: (has schema key, entries) = $json"
  [ "$json" = "False 2" ] || { echo "baseline cache not old-schema with 2 entries"; return 1; }
  "${BT_ENV[@]}" "$base" architecture export --include-private --path "$WORK/cachefix" --out "$WORK/model.base.json" >/dev/null 2>&1
  cache_hook "$head" src/lib.rs
  json=$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d.get("schema"), len(d["entries"]))' "$cache") || return 1
  echo "head cache after one hook call on lib.rs: (schema, entries) = $json"
  [ "$json" = "1 1" ] || { echo "stamp mismatch did not discard the old entries"; return 1; }
  "${BT_ENV[@]}" "$head" architecture export --include-private --path "$WORK/cachefix" --out "$WORK/model.head.json" >/dev/null 2>&1
  python3 -I - "$WORK/model.base.json" "$WORK/model.head.json" <<'PY'
import json, sys
base, head = (json.load(open(p)) for p in sys.argv[1:3])
def syms(m, pkg):
    return {s["id"]: s for s in m["packages"][pkg]["symbols"]}
assert syms(base, "fx") == syms(head, "fx"), "Go symbols changed"
bs, hs = syms(base, "src"), syms(head, "src")
assert bs["src::S.m"]["params"] == [], bs["src::S.m"]
assert hs["src::S.m"]["params"] == [["cfg", "&str"], ["n", "u32"]], hs["src::S.m"]
assert "src::T.d" not in bs and hs["src::T.d"]["parent"] == "T", sorted(hs)
print("model: Go symbols identical; Rust S.m params", hs["src::S.m"]["params"], "; trait default", "src::T.d parent", hs["src::T.d"]["parent"])
PY
}

test_sample_skips_non_findings() { # note:, hint: and indented explanation lines are not findings
  local d=$WORK/sample-filter out=$WORK/sample-filter/out.txt
  mkdir -p "$d"
  printf '%s\n' '[advisory] /s/a.rs — chk: /s/a.rs:3: chk: msg' '  Likely fix: assert' 'note: Rust: 1 checks ran' 'hint: finding wrong?' '[kibitzer] trailer' >"$out"
  bt_sample chk "$out" /s 1 50 "$d/sample.txt" 2>/dev/null
  [ "$(cat "$d/sample.txt")" = "a.rs:3: chk: msg" ] && [ "$(bt_check_counts chk "$out")" = 1 ]
}

main() {
  local which=${1:-all}
  BIN=${KIBITZER_BIN:-$(bt_build_head)}
  make_corpus
  make_different_build
  if [ "$which" != gate ] && [ "$which" != cache ]; then
    expect enumeration_should_ExcludeTargetAndThirdParty_When_ServoScanned "excluded dir present in snapshot" test_enumeration
    expect corpus_script_should_CloneMissingRepos_When_CorpusRepoAbsent "clone not triggered" test_clone_missing
    expect corpus_run_should_NotExecuteClonedRepoCommandCheck_When_InspectJsonHasCommand "sentinel check wrong" test_sentinel
    expect baseline_diff_should_BeNonEmpty_When_BuildsDifferButShareCrateVersion "pair diff empty or caches shared" test_known_different_pair
    expect identical_builds_should_ProduceEmptyDiff_When_CachesAreIsolated "identical pair differs" test_identical_pair
    time_fixture 100 101 99
    expect time_mode_should_Fail_When_TotalDeltaExceedsFixedBudget "20% slowdown passed at 10% budget" test_time_total_fails
    expect time_mode_should_Pass_When_DeltaWithinTwiceNoiseFloor "noise floor did not raise the threshold" test_time_noise_raises
    expect time_mode_should_Fail_When_SingleCheckAddsOverBudget "8% single-check addition passed at 5% budget" test_time_check_fails
    expect time_mode_should_ReportSpread_When_NoiseRun "noise spread wrong" test_time_noise_mode
    expect sample_should_SkipNoteHintAndIndentedLines_When_RunOutputHasThem "non-finding line sampled or counted" test_sample_skips_non_findings
  fi
  if [ "$which" = all ] || [ "$which" = cache ]; then
    expect cache_should_BeDiscardedAndRebuilt_When_OldSchemaCacheMeetsHeadBinary "old-schema cache survived or model not rebuilt" test_old_schema_cache_discarded
  fi
  if [ "$which" != backtest ] && [ "$which" != cache ]; then
    BASE_BIN=$BIN HEAD_BIN=$WORK/different-bin
    expect registry_diff_gate_should_Fail_When_ExpectedDiffEmptyAndBuildsDiffer "gate passed vacuously" test_gate_empty_fails
    expect registry_diff_gate_should_Fail_When_OnlyPartOfTheDiffIsListed "unlisted diff tolerated" test_gate_partial_fails
    expect registry_diff_gate_should_Pass_When_OnlyListedChecksDiffer "listed diff rejected" test_gate_listed_passes
    expect registry_diff_gate_should_Pass_When_BuildsIdenticalAndExpectedEmpty "identical rejected" test_gate_identical_passes
  fi
  if [ "$FAILED" = 0 ]; then echo "ALL SELF-TESTS PASSED"; else echo "SELF-TESTS FAILED"; return 1; fi
}

main "$@"
