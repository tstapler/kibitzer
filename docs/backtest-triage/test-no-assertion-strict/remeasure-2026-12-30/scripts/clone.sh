#!/bin/sh
# clone.sh DEST_ROOT OWNER/REPO : shallow clone with only *.go checked out.
d=$1/$2
[ -d "$d/.git" ] && exit 0
mkdir -p "$(dirname "$d")"
export GIT_LFS_SKIP_SMUDGE=1 GIT_TERMINAL_PROMPT=0
if timeout 300 git clone -q --depth 1 --single-branch --filter=blob:none --no-checkout "https://github.com/$2" "$d" &&
  git -C "$d" sparse-checkout set --no-cone '*.go' >/dev/null 2>&1 &&
  timeout 300 git -C "$d" checkout -q 2>/dev/null; then :; else echo "FAIL $2"; rm -rf "$d"; fi
