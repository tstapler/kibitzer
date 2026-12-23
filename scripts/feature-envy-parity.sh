#!/usr/bin/env bash
# Batch feature-envy before/after parity (Task 5.1.1a): thin wrapper over checker-parity.sh.
# Usage: scripts/feature-envy-parity.sh <base-bin> <head-bin> <repo-dir>...
# Exit 1 on any difference. Output goes to $PARITY_OUT (default ~/.cache/kibitzer-checker-parity).
exec "$(dirname "$0")/checker-parity.sh" feature-envy "$@"
