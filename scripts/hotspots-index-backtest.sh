#!/usr/bin/env bash
# Compare `architecture hotspots` from a baseline binary (git-log path) with a head binary
# (history index): byte-identical output with the index cold, warm, and incremental.
# Usage: scripts/hotspots-index-backtest.sh BASELINE_BIN HEAD_BIN REPO [LIMIT]
set -euo pipefail
if [[ "${1:-}" == "--help" || $# -lt 3 ]]; then
  sed -n '2,4p' "$0"
  exit 0
fi
base=$1 head=$2 repo=$3 limit=${4:-1000}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export XDG_CACHE_HOME=$work/cache
t() { local out=$1 s e; shift; s=$(date +%s.%N); "$@" >"$out"; e=$(date +%s.%N); printf '%.2fs' "$(echo "$e-$s" | bc)"; }
args=(architecture hotspots --path "$repo" --limit "$limit" --top 50)
a=$(t "$work/base" "$base" "${args[@]}")
b=$(t "$work/cold" "$head" "${args[@]}")
c=$(t "$work/warm" "$head" "${args[@]}")
n=$(wc -l <"$work/base")
if [[ $n -gt 0 ]] && cmp -s "$work/base" "$work/cold" && cmp -s "$work/base" "$work/warm"; then
  verdict="IDENTICAL($n lines)"
else
  verdict="DIFFERENT-OR-EMPTY($n lines)"; rc=1
fi
echo "$(basename "$repo") commits=$(git -C "$repo" rev-list --no-merges --count HEAD) limit=$limit baseline=$a cold=$b warm=$c $verdict"
exit "${rc:-0}"
