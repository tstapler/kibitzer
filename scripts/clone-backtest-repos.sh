#!/usr/bin/env bash
# Clones the real-world backtest corpus (docs/backtest-repos.md) into
# ~/code/github.com/<owner>/<repo>, shallow and idempotent — safe to re-run; an
# existing clone is left untouched rather than re-fetched, since these repos are used
# for one-shot structural checks, not for staying current with upstream.
#
#   scripts/clone-backtest-repos.sh [owner/repo ...]     # no arguments: the whole manifest
#
# The repo list and per-repo caps come from scripts/corpus-presets.json (BT_PRESETS overrides).
# Before cloning, the estimated size of every missing repo (max_clone_mb; CLONE_UNLISTED_MB, default
# 1000, for a repo not in the manifest) plus CLONE_RESERVE_MB (default 20480) must fit in the free
# space of CODE_ROOT's filesystem, else nothing is cloned and the exit status is 3.
# CLONE_FREE_MB overrides the measured free space and CLONE_BASE_URL replaces https://github.com
# (both for the self-test).
set -euo pipefail

CODE_ROOT="${CODE_ROOT:-$HOME/code/github.com}"
PRESETS="${BT_PRESETS:-$(dirname "${BASH_SOURCE[0]}")/corpus-presets.json}"
BASE_URL="${CLONE_BASE_URL:-https://github.com}"
RESERVE_MB="${CLONE_RESERVE_MB:-20480}"
UNLISTED_MB="${CLONE_UNLISTED_MB:-1000}"

manifest() { # manifest <repos|cap|mb> [owner/repo]
  python3 -I - "$PRESETS" "$1" "${2:-}" "$UNLISTED_MB" <<'PY'
import json, sys
path, what, repo, unlisted = sys.argv[1:5]
repos = json.load(open(path))["repos"]
if what == "repos":
    print("\n".join(repos))
elif what == "mb":
    print(repos.get(repo, {}).get("max_clone_mb", unlisted))
else:
    print(repos.get(repo, {}).get("max_tracked_files", ""))
PY
}

free_mb() {
  if [ -n "${CLONE_FREE_MB:-}" ]; then echo "$CLONE_FREE_MB"; return; fi
  local probe=$CODE_ROOT
  while [ ! -d "$probe" ]; do probe=$(dirname "$probe"); done
  df -Pm "$probe" | awk 'NR==2 {print $4}'
}

if [ $# -gt 0 ]; then REPOS=("$@"); else mapfile -t REPOS < <(manifest repos); fi

need=0
missing=()
for repo in "${REPOS[@]}"; do
  [ -d "$CODE_ROOT/$repo/.git" ] && continue
  missing+=("$repo")
  need=$((need + $(manifest mb "$repo")))
done
free=$(free_mb)
if [ "${#missing[@]}" -gt 0 ] && [ "$((need + RESERVE_MB))" -gt "$free" ]; then
  echo "refusing to clone ${#missing[@]} repo(s): they need about ${need} MB plus a ${RESERVE_MB} MB reserve, but only ${free} MB is free under $CODE_ROOT. Free space or lower CLONE_RESERVE_MB." >&2
  exit 3
fi

for repo in "${REPOS[@]}"; do
  dest="$CODE_ROOT/$repo"
  if [ -d "$dest/.git" ]; then
    echo "skip (already cloned): $repo"
    continue
  fi
  echo "cloning: $repo -> $dest"
  mkdir -p "$(dirname "$dest")"
  git clone --depth 1 "$BASE_URL/$repo.git" "$dest"
  cap=$(manifest cap "$repo")
  tracked=$(git -C "$dest" ls-files | wc -l)
  if [ -n "$cap" ] && [ "$tracked" -gt "$cap" ]; then
    echo "WARNING: $repo has $tracked tracked files, over its max_tracked_files $cap; scripts/rust-backtest.sh will refuse to snapshot it until the cap is raised deliberately" >&2
  fi
done

echo
echo "tstapler/stapler-squad is deliberately not cloned here — use your existing local" \
     "checkout (e.g. ~/Programming/stapler-squad). See docs/backtest-repos.md."
