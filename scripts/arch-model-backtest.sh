#!/usr/bin/env bash
# Before/after harness for ArchModel changes (docs/arch-model-incremental.md).
# Usage: scripts/arch-model-backtest.sh <repo>...
#   <repo> is a path, an owner/name under $CODE_ROOT, or an alias: ripgrep, stapler-squad,
#   servo, deno, kubernetes.
# Builds the baseline (master) and the current tree as release binaries in separate target
# dirs, runs `architecture export --include-private` on each repo with both, and prints wall
# time, peak RSS and an output verdict. Exit 1 if any repo's output differs, naming the first
# differing symbol or edge as file:line.
# Env: ARCH_BASE_REV (default master), ARCH_BASE_BIN / ARCH_HEAD_BIN (skip the build and use
# these binaries), ARCH_RUNS (timed runs per side, default 1; min is reported, base and head
# alternate), ARCH_OUT (default ~/.cache/kibitzer-arch-model-backtest; not /tmp, which is
# often a small tmpfs), CODE_ROOT (default ~/code/github.com),
# ARCH_ENFORCE_GATES=1 (also exit 1 on wall time or peak RSS over base x ARCH_GATE, default 1.05).
set -euo pipefail

case "${1:-}" in
  -h | --help) sed -n 2,13p "$0"; exit 0 ;;
esac
[ $# -ge 1 ] || { sed -n 2,13p "$0"; exit 2; }

ROOT=$(git rev-parse --show-toplevel)
BASE_REV=${ARCH_BASE_REV:-master}
OUT=${ARCH_OUT:-$HOME/.cache/kibitzer-arch-model-backtest}
CODE_ROOT=${CODE_ROOT:-$HOME/code/github.com}
RUNS=${ARCH_RUNS:-1}
GATE=${ARCH_GATE:-1.05}
mkdir -p "$OUT"

if [ -z "${ARCH_BASE_BIN:-}" ]; then
  BASE_TREE="$OUT/base"
  if [ -d "$BASE_TREE" ]; then
    git -C "$BASE_TREE" checkout -q --detach "$BASE_REV"
  else
    git -C "$ROOT" worktree add --detach "$BASE_TREE" "$BASE_REV" >/dev/null
  fi
  (cd "$BASE_TREE" && CARGO_TARGET_DIR="$BASE_TREE/target" cargo build --release -q)
  ARCH_BASE_BIN="$BASE_TREE/target/release/kibitzer"
fi
if [ -z "${ARCH_HEAD_BIN:-}" ]; then
  (cd "$ROOT" && cargo build --release -q)
  ARCH_HEAD_BIN=${CARGO_TARGET_DIR:-$ROOT/target}/release/kibitzer
fi

resolve_repo() {
  case "$1" in
    ripgrep) echo "$CODE_ROOT/BurntSushi/ripgrep" ;;
    stapler-squad) echo "$CODE_ROOT/tstapler/stapler-squad" ;;
    servo) echo "$CODE_ROOT/servo/servo" ;;
    deno) echo "$CODE_ROOT/denoland/deno" ;;
    kubernetes) echo "$CODE_ROOT/kubernetes/kubernetes" ;;
    */*) if [ -d "$1" ]; then echo "$1"; else echo "$CODE_ROOT/$1"; fi ;;
    *) echo "$1" ;;
  esac
}

# run_timed <bin> <repo> <out.json>: prints "<wall seconds> <peak RSS MB>" on stdout.
run_timed() {
  python3 -I - "$@" <<'PY'
import resource, subprocess, sys, time
binary, repo, out = sys.argv[1:4]
t = time.monotonic()
r = subprocess.run([binary, "architecture", "export", "--path", repo, "--include-private", "--out", out],
                   stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
wall = time.monotonic() - t
if r.returncode != 0:
    sys.stderr.write(r.stderr)
    sys.exit(r.returncode)
print("%.3f %d" % (wall, resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss // 1024))
PY
}

# canonical_diff <before.json> <after.json>: exit 0 if equal as sorted sets, else print the
# first difference (kind, file:line) and exit 1.
canonical_diff() {
  python3 -I - "$@" <<'PY'
import json, sys
from collections import Counter

EDGE_KEYS = ["import_edges", "call_edges", "field_accesses", "type_edges"]

def canon(path):
    m = json.load(open(path))
    items = Counter()
    where = {}
    for pkg, node in m.get("packages", {}).items():
        for s in node.get("symbols", []):
            k = ("symbol", pkg, json.dumps(s, sort_keys=True))
            items[k] += 1
            where[k] = (s.get("file"), s.get("line"), s.get("id"))
        k = ("package-files", pkg, json.dumps(sorted(node.get("files", []))))
        items[k] += 1
        where[k] = (pkg, None, "package file set")
    for kind in EDGE_KEYS:
        for e in m.get(kind, []):
            k = (kind, "", json.dumps(e, sort_keys=True))
            items[k] += 1
            where[k] = (e.get("file"), e.get("line"), "%s -> %s" % (e.get("from"), e.get("to")))
    rest = {k: v for k, v in m.items() if k not in EDGE_KEYS and k != "packages"}
    k = ("counters", "", json.dumps(rest, sort_keys=True))
    items[k] += 1
    where[k] = (None, None, "top-level fields (pruning, file_import_aliases, ...)")
    return items, where

b, bw = canon(sys.argv[1])
a, aw = canon(sys.argv[2])
removed = b - a
added = a - b
if not removed and not added:
    sys.exit(0)
def show(tag, counter, where):
    for k in sorted(counter, key=lambda k: (str(where[k][0]), where[k][1] or 0, k))[:1]:
        f, line, what = where[k]
        loc = "%s:%s" % (f, line) if line is not None else str(f)
        print("  first %s: %s %s (%s)" % (tag, k[0], loc, what))
print("  %d removed, %d added" % (sum(removed.values()), sum(added.values())))
show("missing in head", removed, bw)
show("new in head", added, aw)
sys.exit(1)
PY
}

best() { # best <a> <b> ...: smallest number
  printf '%s\n' "$@" | sort -g | head -1
}

STATUS=0
printf '%-16s %-9s %-9s %-8s %-8s %-8s %s\n' repo base_s head_s ratio base_MB head_MB output
for arg in "$@"; do
  repo=$(resolve_repo "$arg")
  [ -d "$repo" ] || { echo "$arg: missing clone at $repo (scripts/clone-backtest-repos.sh)"; STATUS=1; continue; }
  tag=$(basename "$repo")
  bw=(); br=(); hw=(); hr=()
  for _ in $(seq "$RUNS"); do
    read -r w r < <(run_timed "$ARCH_BASE_BIN" "$repo" "$OUT/$tag.base.json"); bw+=("$w"); br+=("$r")
    read -r w r < <(run_timed "$ARCH_HEAD_BIN" "$repo" "$OUT/$tag.head.json"); hw+=("$w"); hr+=("$r")
  done
  bws=$(best "${bw[@]}"); hws=$(best "${hw[@]}")
  brs=$(best "${br[@]}"); hrs=$(best "${hr[@]}")
  ratio=$(python3 -I -c "print('%.3f' % (float('$hws') / float('$bws')))")
  rss_ratio=$(python3 -I -c "print('%.3f' % (float('$hrs') / float('$brs')))")
  if cmp -s "$OUT/$tag.base.json" "$OUT/$tag.head.json"; then
    verdict="output: identical"
  elif diff_out=$(canonical_diff "$OUT/$tag.base.json" "$OUT/$tag.head.json"); then
    verdict="output: identical (canonical; byte order differs)"
  else
    verdict="output: DIFFERENT"
    STATUS=1
  fi
  printf '%-16s %-9s %-9s %-8s %-8s %-8s %s\n' "$tag" "$bws" "$hws" "$ratio" "$brs" "$hrs" "$verdict"
  [ "$verdict" = "output: DIFFERENT" ] && echo "$diff_out"
  if [ "${ARCH_ENFORCE_GATES:-0}" = 1 ]; then
    python3 -I -c "import sys; sys.exit(0 if float('$ratio') <= $GATE and float('$rss_ratio') <= $GATE else 1)" \
      || { echo "  gate: wall ratio $ratio or RSS ratio $rss_ratio exceeds $GATE"; STATUS=1; }
  fi
done
exit "$STATUS"
