#!/usr/bin/env bash
# Self-tests for scripts/arch-model-backtest.sh (validation.md row C-2).
# Usage: scripts/arch-model-backtest-selftest.sh [identical|missing-edge|all]
# Uses the release build of the current tree as both sides (no baseline build); the corpus
# clones (ripgrep, stapler-squad) come from CODE_ROOT. A missing clone is a FAIL, not a skip.
set -euo pipefail

SELF_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(git rev-parse --show-toplevel)
KIBITZER_BIN=${KIBITZER_BIN:-${CARGO_TARGET_DIR:-$ROOT/target}/release/kibitzer}
WORK=$(mktemp -d "${TMPDIR:-/tmp}/arch-backtest-selftest.XXXXXX")
trap 'rm -rf "$WORK"' EXIT
FAILED=0
pass() { echo "PASS $1"; }
fail() { echo "FAIL $1: $2"; FAILED=1; }

backtest_script_should_print_identical_and_two_wall_times_within_15_percent_when_no_code_difference() {
  local name=backtest_script_should_print_identical_and_two_wall_times_within_15_percent_when_no_code_difference
  local out
  out=$(ARCH_BASE_BIN=$KIBITZER_BIN ARCH_HEAD_BIN=$KIBITZER_BIN ARCH_RUNS=${ARCH_RUNS:-7} ARCH_OUT="$WORK/out" \
    "$SELF_DIR/arch-model-backtest.sh" ripgrep) || { fail "$name" "script failed: $out"; return; }
  echo "$out"
  grep -q 'output: identical' <<<"$out" || { fail "$name" "no identical verdict"; return; }
  local ratio
  ratio=$(awk '/^ripgrep/ {print $4}' <<<"$out")
  python3 -I -c "import sys; sys.exit(0 if abs(float('$ratio') - 1) <= 0.15 else 1)" \
    || { fail "$name" "wall ratio $ratio outside 15 percent"; return; }
  pass "$name"
}

# Head wrapper: runs the real binary, then deletes the first call edge from the written JSON
# and records its file:line in $WORK/removed.
make_broken_head() {
  cat >"$WORK/broken-head.sh" <<EOF
#!/usr/bin/env bash
"$KIBITZER_BIN" "\$@" || exit \$?
out=
while [ \$# -gt 0 ]; do [ "\$1" = --out ] && out=\$2; shift; done
python3 -I - "\$out" "$WORK/removed" <<'PY'
import json, sys
m = json.load(open(sys.argv[1]))
e = m["call_edges"].pop(0)
json.dump(m, open(sys.argv[1], "w"), indent=2)
open(sys.argv[2], "w").write("%s:%s" % (e["file"], e["line"]))
PY
EOF
  chmod +x "$WORK/broken-head.sh"
}

backtest_script_should_exit_1_and_name_missing_edge_when_one_call_edge_removed() {
  local name=backtest_script_should_exit_1_and_name_missing_edge_when_one_call_edge_removed
  make_broken_head
  local out rc=0
  out=$(ARCH_BASE_BIN=$KIBITZER_BIN ARCH_HEAD_BIN="$WORK/broken-head.sh" ARCH_OUT="$WORK/out2" \
    "$SELF_DIR/arch-model-backtest.sh" stapler-squad 2>&1) || rc=$?
  echo "$out"
  [ "$rc" -eq 1 ] || { fail "$name" "expected exit 1, got $rc"; return; }
  local removed
  removed=$(cat "$WORK/removed")
  grep -qF "$removed" <<<"$out" || { fail "$name" "output does not name $removed"; return; }
  pass "$name"
}

case "${1:-all}" in
  identical) backtest_script_should_print_identical_and_two_wall_times_within_15_percent_when_no_code_difference ;;
  missing-edge) backtest_script_should_exit_1_and_name_missing_edge_when_one_call_edge_removed ;;
  all)
    backtest_script_should_print_identical_and_two_wall_times_within_15_percent_when_no_code_difference
    backtest_script_should_exit_1_and_name_missing_edge_when_one_call_edge_removed ;;
  *) echo "usage: $0 [identical|missing-edge|all]"; exit 2 ;;
esac
exit "$FAILED"
