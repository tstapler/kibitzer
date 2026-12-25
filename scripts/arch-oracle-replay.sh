#!/usr/bin/env bash
# History replay for the resident-model oracle: clones <repo> to a temp directory, checks out
# each of the last N first-parent commits and compares the swept resident model with a full
# build. Usage: scripts/arch-oracle-replay.sh <repo> [commits] [subdir]
set -euo pipefail
repo=$(cd "$1" && pwd)
commits=${2:-50}
subdir=${3:-}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
git clone -q --shared "$repo" "$work/clone"
KIBITZER_REPLAY_CLONE="$work/clone" KIBITZER_REPLAY_COMMITS="$commits" \
    KIBITZER_REPLAY_SUBDIR="$subdir" \
    cargo test --release --manifest-path "$(dirname "$0")/../Cargo.toml" \
    replay_history -- --ignored --nocapture
