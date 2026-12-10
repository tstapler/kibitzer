#!/usr/bin/env bash
# Replays the last N commits of a local repo through the api-compat checkers: for each commit C,
# checks out C in a throwaway worktree and runs the checker on every changed file with the
# comparison ref pinned to C~1. Prints `<sha> <finding>` lines; summary counts go to stderr.
# Usage: scripts/api-compat-backtest.sh <repo-dir> <checker-suffix> <file-ext> [N=100]
set -euo pipefail
repo=$(cd "$1" && pwd); lang=$2; ext=$3; n=${4:-100}
kib=${KIBITZER_BIN:-kibitzer}
wt=$(mktemp -d)
trap 'git -C "$repo" worktree remove --force "$wt" >/dev/null 2>&1 || true' EXIT
git -C "$repo" worktree add --detach "$wt" HEAD >/dev/null 2>&1
commits=0; files=0; findings=0
for c in $(git -C "$repo" log --no-merges --format=%H -n "$n" -- "*.$ext"); do
  git -C "$repo" rev-parse -q --verify "$c~1" >/dev/null || continue
  git -C "$wt" checkout -q -f --detach "$c"
  commits=$((commits + 1))
  while IFS= read -r f; do
    [ -f "$wt/$f" ] || continue
    files=$((files + 1))
    out=$(cd "$wt" && KIBITZER_API_COMPAT_BASE="$c~1" "$kib" check native "api-compat-$lang" "$f" 2>/dev/null || true)
    [ -n "$out" ] || continue
    findings=$((findings + $(printf '%s\n' "$out" | wc -l)))
    printf '%s\n' "$out" | sed "s/^/${c:0:9} /"
  done < <(git -C "$repo" diff --name-only --diff-filter=M "$c~1" "$c" -- "*.$ext")
done
echo "commits=$commits files=$files findings=$findings" >&2
