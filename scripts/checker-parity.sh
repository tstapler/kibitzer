#!/usr/bin/env bash
# Before/after parity for any whole-repo architecture checker, the fan-in-out-backtest.sh
# pattern: runs the checker with a baseline and a head binary over corpus repos and requires
# byte-identical output (use it to prove a refactor changed no findings; a fix that is meant to
# change findings should be diffed, not gated, e.g. `--diff`).
# Usage: scripts/checker-parity.sh [--diff] <checker> <base-bin> <head-bin> <repo-dir>...
# Exit 1 on any difference unless --diff (then only report removed/added counts).
# Output goes to $PARITY_OUT (default ~/.cache/kibitzer-checker-parity), not /tmp.
set -euo pipefail
usage() {
  cat <<'USAGE'
Usage: scripts/checker-parity.sh [--diff] <checker> <base-bin> <head-bin> <repo-dir>...
Compares `kibitzer check architecture <checker> <repo>` between two binaries. Exit 1 on any
difference unless --diff (then only report removed/added counts). Output goes to $PARITY_OUT
(default ~/.cache/kibitzer-checker-parity).
USAGE
}
if [[ "${1:-}" == "--help" ]]; then usage; exit 0; fi
if [[ $# -lt 4 ]]; then usage >&2; exit 2; fi
diff_mode=0
if [[ "$1" == "--diff" ]]; then diff_mode=1; shift; fi
CHECKER=$1; BASE=$2; HEAD=$3; shift 3
if [[ -z "${PARITY_OUT:-}" && -z "${HOME:-}" ]]; then
  echo "set PARITY_OUT or HOME" >&2; exit 2
fi
OUT=${PARITY_OUT:-$HOME/.cache/kibitzer-checker-parity}
mkdir -p "$OUT"
status=0
# A binary that cannot run (missing, not executable) must not pass as "identical output".
run_checker() { # <bin> <repo> <outfile> -> prints exit code
  local rc=0
  "$1" check architecture "$CHECKER" "$2" >"$3" 2>&1 || rc=$?
  echo "$rc"
}
for dir in "$@"; do
  abs=$(cd "$dir" && pwd -P) || { echo "ERROR  $dir is not a directory" >&2; exit 2; }
  tag=${CHECKER}_$(basename "$abs")_$(printf %s "$abs" | cksum | cut -d' ' -f1)
  rc_base=$(run_checker "$BASE" "$dir" "$OUT/$tag.before.txt")
  rc_head=$(run_checker "$HEAD" "$dir" "$OUT/$tag.after.txt")
  if [[ $rc_base -ge 126 && $rc_base -le 127 ]] || [[ $rc_head -ge 126 && $rc_head -le 127 ]]; then
    echo "ERROR  $tag: binary could not run (exit base=$rc_base head=$rc_head)" >&2; exit 2
  fi
  # An unregistered checker exits 1 like "findings found"; reject it by its message.
  if grep -qE '^(Error: )?no (architecture )?checker named' "$OUT/$tag.before.txt" "$OUT/$tag.after.txt"; then
    echo "ERROR  $tag: checker '$CHECKER' is not registered in one of the binaries" >&2; exit 2
  fi
  # Exit 0 = clean, 1 = findings; anything else (usage error, crash) is not a comparable result.
  if [[ $rc_base -gt 1 || $rc_head -gt 1 ]]; then
    echo "ERROR  $tag: checker failed (exit base=$rc_base head=$rc_head); see $OUT/$tag.*.txt" >&2; exit 2
  fi
  n=$(wc -l <"$OUT/$tag.before.txt")
  if [[ $rc_base -eq $rc_head ]] && cmp -s "$OUT/$tag.before.txt" "$OUT/$tag.after.txt"; then
    echo "identical  $tag ($n lines)"
    continue
  fi
  removed=$(comm -23 <(sort "$OUT/$tag.before.txt") <(sort "$OUT/$tag.after.txt") | wc -l)
  added=$(comm -13 <(sort "$OUT/$tag.before.txt") <(sort "$OUT/$tag.after.txt") | wc -l)
  echo "DIFFERENT  $tag (before $n lines exit $rc_base, removed $removed, added $added, head exit $rc_head)"
  if [[ $diff_mode -eq 0 ]]; then
    diff "$OUT/$tag.before.txt" "$OUT/$tag.after.txt" | head -5 || true
    status=1
  fi
done
exit $status
