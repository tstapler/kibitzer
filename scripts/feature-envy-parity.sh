#!/usr/bin/env bash
# Batch feature-envy before/after parity (Task 5.1.1a): thin wrapper over checker-parity.sh.
# Usage: scripts/feature-envy-parity.sh [--diff] <base-bin> <head-bin> <repo-dir>...
# Exit 1 on any difference (unless --diff). Outputs now go to $PARITY_OUT (default
# ~/.cache/kibitzer-checker-parity, files named feature-envy_<owner>_<repo>.*); outputs cached by
# the previous version of this script under ~/.cache/kibitzer-feature-envy-parity are not reused.
set -euo pipefail
here=$(dirname "$0")
if [[ "${1:-}" == "--diff" ]]; then
  shift
  exec "$here/checker-parity.sh" --diff feature-envy "$@"
fi
exec "$here/checker-parity.sh" feature-envy "$@"
