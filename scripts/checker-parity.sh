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
OUT=${PARITY_OUT:-$HOME/.cache/kibitzer-checker-parity}
mkdir -p "$OUT"
status=0
for dir in "$@"; do
  tag=${CHECKER}_$(basename "$(dirname "$dir")")_$(basename "$dir")
  "$BASE" check architecture "$CHECKER" "$dir" >"$OUT/$tag.before.txt" 2>&1 || true
  "$HEAD" check architecture "$CHECKER" "$dir" >"$OUT/$tag.after.txt" 2>&1 || true
  n=$(wc -l <"$OUT/$tag.before.txt")
  if cmp -s "$OUT/$tag.before.txt" "$OUT/$tag.after.txt"; then
    echo "identical  $tag ($n lines)"
    continue
  fi
  removed=$(comm -23 <(sort "$OUT/$tag.before.txt") <(sort "$OUT/$tag.after.txt") | wc -l)
  added=$(comm -13 <(sort "$OUT/$tag.before.txt") <(sort "$OUT/$tag.after.txt") | wc -l)
  echo "DIFFERENT  $tag (before $n lines, removed $removed, added $added)"
  if [[ $diff_mode -eq 0 ]]; then
    diff "$OUT/$tag.before.txt" "$OUT/$tag.after.txt" | head -5
    status=1
  fi
done
exit $status
