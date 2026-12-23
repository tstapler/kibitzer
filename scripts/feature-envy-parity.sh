#!/usr/bin/env bash
# Batch feature-envy before/after parity (Task 5.1.1a), the fan-in-out-backtest.sh pattern:
# runs the same checker with a baseline and a head binary over corpus repos and requires
# byte-identical output. Usage: scripts/feature-envy-parity.sh <base-bin> <head-bin> <repo-dir>...
# Exit 1 on any difference. Output goes to $PARITY_OUT (default ~/.cache/kibitzer-feature-envy-parity), not /tmp.
set -euo pipefail
BASE=${1:?baseline kibitzer binary}; HEAD=${2:?head kibitzer binary}; shift 2
OUT=${PARITY_OUT:-$HOME/.cache/kibitzer-feature-envy-parity}
mkdir -p "$OUT"
status=0
for dir in "$@"; do
  tag=$(basename "$(dirname "$dir")")_$(basename "$dir")
  "$BASE" check architecture feature-envy "$dir" >"$OUT/$tag.before.txt" 2>&1 || true
  "$HEAD" check architecture feature-envy "$dir" >"$OUT/$tag.after.txt" 2>&1 || true
  n=$(wc -l <"$OUT/$tag.before.txt")
  if cmp -s "$OUT/$tag.before.txt" "$OUT/$tag.after.txt"; then
    echo "identical  $tag ($n lines)"
  else
    echo "DIFFERENT  $tag"; diff "$OUT/$tag.before.txt" "$OUT/$tag.after.txt" | head -5; status=1
  fi
done
exit $status
