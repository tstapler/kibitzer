#!/usr/bin/env bash
# History replay for the resident-model oracle: clones <repo> to a temp directory, checks out
# each of the last N first-parent commits and compares the swept resident model with a full
# build. Usage: scripts/arch-oracle-replay.sh <repo> [commits] [subdir]
#
# `--hook-path <repo> [edits]` instead times edits through the real `kibitzer hook` and the
# query that follows (measurement only).
set -euo pipefail
if [[ ${1:-} == --hook-path ]]; then
    shift
    manifest="$(dirname "$0")/../Cargo.toml"
    cargo build --release --manifest-path "$manifest"
    target=$(cargo metadata --no-deps --format-version 1 --manifest-path "$manifest" |
        python3 -I -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
    exec python3 -I "$(dirname "$0")/arch-resident-e2e.py" --hook-path "$target/release/kibitzer" "$@"
fi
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
