#!/usr/bin/env bash
# Baseline-vs-head corpus backtest for one named checker (rust-check-parity Story 1.6).
#
#   scripts/rust-backtest.sh <check> [--base REV] [--head-bin PATH] [--repos a/b,c/d]
#                                    [--seed N] [--sample-size N] [--no-store]
#   scripts/rust-backtest.sh --self-test
#
# What it does, per corpus repo (default: BurntSushi/ripgrep, servo/servo, denoland/deno):
#   1. builds <REV> (default: merge-base with master) in a git worktree with its OWN
#      CARGO_TARGET_DIR, and the current tree the same way; both release builds are cached
#      by commit SHA under $KIBITZER_BACKTEST_CACHE (default ~/.cache/kibitzer-rust-backtest,
#      NOT /tmp: it is a small tmpfs);
#   2. snapshots the repo (git ls-files minus target/ third_party/ vendor/ node_modules/
#      tests/ and any .kibitzer/ .claude/ config) into a hardlinked scratch tree, whole tree,
#      no file cap;
#   3. runs `kibitzer run <snapshot> --config scripts/corpus-config.json` once per build, each
#      with its own HOME and XDG_{CACHE,CONFIG,DATA,RUNTIME} dirs wiped before the run
#      (the model cache is keyed on crate version only, so a shared cache would fake
#      "identical"); the cloned repo's own .kibitzer/inspect.json is never read (explicit
#      --config disables the upward walk, and the snapshot omits it), proven by --self-test;
#   4. prints per-repo finding counts for baseline and head, the finding diff, and writes a
#      seeded sample of head findings to docs/backtest-triage/<slug>/<check>.sample.txt.
#
# Sourced (not executed) by scripts/registry-diff-gate.sh, which reuses every bt_* function.
set -euo pipefail

BT_ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
BT_CACHE=${KIBITZER_BACKTEST_CACHE:-$HOME/.cache/kibitzer-rust-backtest}
CODE_ROOT=${CODE_ROOT:-$HOME/code/github.com}
BT_CORPUS_CONFIG=$BT_ROOT/scripts/corpus-config.json
BT_EXCLUDE_DIRS="target third_party vendor node_modules tests .kibitzer .claude"
BT_SNAPSHOT_VERSION=x2
# Files over this size are skipped: vendored bundles (deno cli/tsc/00_typescript.js is 9 MB)
# make per-file checkers run for hours without telling us anything about Rust.
BT_MAX_FILE_BYTES=${BT_MAX_FILE_BYTES:-1000000}
# Wall-clock bound per `kibitzer run`; a timeout fails the run instead of passing silently.
BT_RUN_TIMEOUT=${BT_RUN_TIMEOUT:-2400}
BT_RUST_REPOS=(BurntSushi/ripgrep servo/servo denoland/deno)

bt_log() { echo "[backtest] $*" >&2; }

bt_require_repo() {
  local repo=$1
  if [ ! -d "$CODE_ROOT/$repo/.git" ]; then
    bt_log "$repo missing under $CODE_ROOT; running the clone script"
    CODE_ROOT=$CODE_ROOT "${BT_CLONE_CMD:-$BT_ROOT/scripts/clone-backtest-repos.sh}" "$repo" >&2
  fi
  [ -d "$CODE_ROOT/$repo/.git" ] || { bt_log "ERROR: $repo not available (stapler-squad is not cloned by the script)"; return 1; }
}

# bt_build_rev <rev> -> prints the path of a release binary built from <rev> (cached by SHA).
bt_build_rev() {
  local sha tree target
  sha=$(git -C "$BT_ROOT" rev-parse "$1^{commit}")
  tree=$BT_CACHE/builds/$sha target=$BT_CACHE/targets/$sha
  if [ ! -x "$BT_CACHE/bin/$sha/kibitzer" ]; then
    mkdir -p "$BT_CACHE/builds" "$BT_CACHE/bin/$sha"
    [ -d "$tree" ] || git -C "$BT_ROOT" worktree add --detach "$tree" "$sha" >&2
    bt_log "building baseline $sha (target $target)"
    (cd "$tree" && CARGO_TARGET_DIR=$target cargo build --release -q >&2)
    cp "$target/release/kibitzer" "$BT_CACHE/bin/$sha/kibitzer"
  fi
  echo "$BT_CACHE/bin/$sha/kibitzer"
}

# bt_build_head -> prints a release binary of the current working tree, keyed by HEAD sha plus
# a hash of any uncommitted change, built in its own target dir.
bt_build_head() {
  local sha dirty tag
  sha=$(git -C "$BT_ROOT" rev-parse HEAD)
  dirty=$(git -C "$BT_ROOT" diff HEAD | sha1sum | cut -c1-8)
  tag=$sha-$dirty
  if [ ! -x "$BT_CACHE/bin/$tag/kibitzer" ]; then
    mkdir -p "$BT_CACHE/bin/$tag"
    bt_log "building head $tag (target $BT_CACHE/targets/head)"
    (cd "$BT_ROOT" && CARGO_TARGET_DIR=$BT_CACHE/targets/head cargo build --release -q >&2)
    cp "$BT_CACHE/targets/head/release/kibitzer" "$BT_CACHE/bin/$tag/kibitzer"
  fi
  echo "$BT_CACHE/bin/$tag/kibitzer"
}

# bt_snapshot <owner/repo> -> prints a scratch copy of the repo's tracked files minus excluded
# dirs. It is `git init`ed so kibitzer treats it as its own repo root (a stray .git above
# $BT_CACHE must never be picked up) and walks it with git ls-files.
bt_snapshot() {
  local repo=$1 src sha dest
  bt_require_repo "$repo"
  src=$CODE_ROOT/$repo
  sha=$(git -C "$src" rev-parse HEAD)
  dest=$BT_CACHE/snapshots/${repo//\//_}-${sha:0:12}-$BT_SNAPSHOT_VERSION
  if [ ! -f "$dest.done" ]; then
    rm -rf "$dest"
    mkdir -p "$dest"
    git -C "$src" ls-files -z | python3 -I -c '
import os, shutil, sys
src, dest, excluded, cap = sys.argv[1], sys.argv[2], set(sys.argv[3].split()), int(sys.argv[4])
total = rs = skipped = big = 0
for rel in sys.stdin.buffer.read().split(b"\0"):
    if not rel:
        continue
    rel = rel.decode("utf-8", "surrogateescape")
    if excluded & set(rel.split("/")[:-1]) or rel.split("/")[-1] == ".kibitzer":
        skipped += 1
        continue
    s, d = os.path.join(src, rel), os.path.join(dest, rel)
    if not os.path.islink(s) and os.path.isfile(s) and os.path.getsize(s) > cap:
        big += 1
        continue
    if os.path.islink(s):
        os.makedirs(os.path.dirname(d), exist_ok=True)
        os.symlink(os.readlink(s), d)
    elif os.path.isfile(s):
        os.makedirs(os.path.dirname(d), exist_ok=True)
        try:
            os.link(s, d)
        except OSError:
            shutil.copy2(s, d)
    else:
        continue
    total += 1
    rs += rel.endswith(".rs")
print(f"{total} {rs} {skipped} {big}", file=sys.stderr)
' "$src" "$dest" "$BT_EXCLUDE_DIRS" "$BT_MAX_FILE_BYTES" 2>"$dest.counts"
    git -C "$dest" init -q
    touch "$dest.done"
  fi
  read -r total rs skipped big <"$dest.counts"
  bt_log "snapshot $repo @${sha:0:10}: $total files ($rs .rs), $skipped excluded by dir (dirs: $BT_EXCLUDE_DIRS), $big over $BT_MAX_FILE_BYTES bytes; whole tree, no file-count cap"
  echo "$dest"
}

# bt_iso <tag> [keep]: (re)creates $BT_CACHE/iso/<tag> and sets BT_ENV to an `env -i` prefix
# pointing HOME and every XDG dir into it, so no user config, plugin or cache leaks in.
bt_iso() {
  local iso=$BT_CACHE/iso/$1
  [ "${2:-}" = keep ] || rm -rf "$iso"
  mkdir -p "$iso/home" "$iso/cache" "$iso/config" "$iso/data" "$iso/run" "$iso/empty"
  chmod 700 "$iso/run"
  BT_ISO=$iso
  BT_ENV=(env -i PATH="$PATH" HOME="$iso/home" XDG_CACHE_HOME="$iso/cache" XDG_CONFIG_HOME="$iso/config"
    XDG_DATA_HOME="$iso/data" XDG_RUNTIME_DIR="$iso/run")
}

# bt_probe <bin> <field> <name> -> exit 0 when the build resolves <name> in that registry.
bt_probe() {
  local bin=$1 field=$2 name=$3 err
  bt_iso probe keep
  if [ "$field" = checker ]; then
    err=$("${BT_ENV[@]}" "$bin" check native "$name" /dev/null 2>&1 >/dev/null || true)
    [[ $err != *"no checker named"* ]]
  else
    err=$("${BT_ENV[@]}" "$bin" check architecture "$name" "$BT_ISO/empty" 2>&1 >/dev/null || true)
    [[ $err != *"no architecture checker named"* ]]
  fi
}

# bt_make_config <config-out> <bin> <field>:<name>... -> corpus config (committed base plus
# one check per name that <bin> actually resolves).
bt_make_config() {
  local out=$1 bin=$2 pair field name
  shift 2
  : >"$out.pairs"
  for pair in "$@"; do
    field=${pair%%:*} name=${pair#*:}
    if bt_probe "$bin" "$field" "$name"; then printf '%s\t%s\n' "$field" "$name" >>"$out.pairs"; fi
  done
  python3 -I - "$BT_CORPUS_CONFIG" "$out.pairs" "$out" "${BT_DISABLE_DEFAULTS_EXCEPT:-}" "${BT_DEFAULT_NAMES:-}" <<'PY'
import json, sys
base = json.load(open(sys.argv[1]))
if sys.argv[4]:
    # single-check mode: switch off every other default so only the named check runs
    base["disabled"] = [n.split("\t")[1].strip() for n in open(sys.argv[5]) if n.startswith("default\t")
                        and n.split("\t")[1].strip() != sys.argv[4]]
for line in open(sys.argv[2]):
    field, name = line.rstrip("\n").split("\t")
    base["checks"].append({"name": name, field: name, "severity": "advisory"})
json.dump(base, open(sys.argv[3], "w"), indent=1)
PY
}

# bt_run <bin> <iso-tag> <config> <snapshot> <out-prefix>: one `kibitzer run`, fresh isolated
# HOME/XDG dirs; writes <out-prefix>.out/.err/.secs and always returns 0 (findings exit 1).
bt_run() {
  local bin=$1 tag=$2 cfg=$3 snap=$4 out=$5 start
  bt_iso "$tag"
  start=$(date +%s.%N)
  rm -f "$out.timeout"
  (cd "$BT_ISO/home" && timeout "$BT_RUN_TIMEOUT" "${BT_ENV[@]}" "$bin" run "$snap" --config "$cfg" >"$out.out" 2>"$out.err") || {
    [ $? -ne 124 ] || touch "$out.timeout"
  }
  awk -v s="$start" -v e="$(date +%s.%N)" 'BEGIN{printf "%.1f\n", e-s}' >"$out.secs"
  echo "$BT_ISO/cache" >"$out.cache"
}

# bt_diff <label> <base.out> <head.out> <snapshot> [expected-file]
# Groups findings by check name, prints per-check counts and added/removed totals. Without an
# expected file it reports and returns 0. With one, returns 1 if any (repo, check) differs and
# is not listed; line format `<check> [repo]  # why`.
bt_diff() {
  python3 -I - "$@" <<'PY'
import collections, os, re, sys
label, base_p, head_p, snap = sys.argv[1:5]
expected = sys.argv[5] if len(sys.argv) > 5 else None
pat = re.compile(r"^\[[^\]]+\] .*? — ([A-Za-z0-9_.\-]+): ")
# replace-magic-literal is nondeterministic in the baseline build itself (which literal wins a
# tie, and so the line, count and "also lines" list, varies run to run; reproduced on one
# binary). Collapse it to one entry per (check, file) so only real appearance/disappearance
# of the rule in a file counts as a diff.
magic = re.compile(r"^(?:\[[^\]]+\] \S+ — [A-Za-z0-9_.\-]+: )?(\S+?):\d+: \[replace-magic-literal\] .*$")
trunc = re.compile(r"… \d+ more line\(s\) truncated — see everything, run:")
def load(path):
    by = collections.defaultdict(set)
    current = "<unparsed>"
    for line in open(path, encoding="utf-8", errors="replace"):
        line = line.rstrip("\n").replace(snap + "/", "").replace(snap, "<root>")
        m = pat.match(line)
        if m:
            current = m.group(1)
        elif line.startswith("[kibitzer]"):
            current = "<unparsed>"
        line = trunc.sub("… N more line(s) truncated — see everything, run:", line)
        m2 = magic.match(line)
        if m2:
            line = f"{m2.group(1)} [replace-magic-literal] (value, line and count vary run to run)"
        by[current].add(line)
    return by
base, head = load(base_p), load(head_p)
allowed = []
if expected is not None:
    for raw in open(expected):
        raw = raw.split("#", 1)[0].split()
        if raw:
            allowed.append((raw[0], raw[1] if len(raw) > 1 else None))
def listed(check):
    return any(c == check and (r is None or r == label) for c, r in allowed)
bad, diffs = [], 0
print(f"== {label}: baseline {sum(map(len, base.values()))} findings in {len(base)} checks, head {sum(map(len, head.values()))} in {len(head)}")
for check in sorted(set(base) | set(head)):
    b, h = base.get(check, set()), head.get(check, set())
    if b == h:
        continue
    diffs += 1
    status = ""
    if expected is not None:
        status = "  (listed)" if listed(check) else "  UNLISTED"
        if not listed(check):
            bad.append(check)
    print(f"  DIFF {check}: baseline {len(b)} -> head {len(h)}  -{len(b - h)} +{len(h - b)}{status}")
    for tag, s in (("-", sorted(b - h)), ("+", sorted(h - b))):
        for line in s[:int(os.environ.get("BT_DIFF_LINES", "3"))]:
            print(f"      {tag} {line[:200]}")
if not diffs:
    print("  no difference")
sys.exit(1 if bad else 0)
PY
}

# bt_check_counts <check> <out-file> -> number of findings the file holds for <check>
# Defaults are disabled in single-check mode, so every non-trailer line belongs to the check
# (continuation lines of a multi-finding header carry no check name).
bt_check_counts() { grep -vc "^\[kibitzer\]" "$2" || true; }

bt_slug() { echo "${1//\//-}" | tr '[:upper:]' '[:lower:]'; }

bt_sample() {
  local check=$1 head_out=$2 snap=$3 seed=$4 n=$5 dest=$6
  python3 -I - "$check" "$head_out" "$snap" "$seed" "$n" "$dest" <<'PY'
import random, sys
check, path, snap, seed, n, dest = sys.argv[1:7]
import re
header = re.compile(r"^\[[^\]]+\] .*? — " + re.escape(check) + r": ")
lines = sorted({header.sub("", l.rstrip("\n").replace(snap + "/", "")) for l in open(path, encoding="utf-8", errors="replace") if not l.startswith("[kibitzer]")})
picked = sorted(random.Random(int(seed)).sample(lines, min(int(n), len(lines))))
open(dest, "w").write("".join(l + "\n" for l in picked))
print(f"sample {len(picked)}/{len(lines)} (seed {seed}) -> {dest}", file=sys.stderr)
PY
}

bt_field_for() {
  local name=$1 bin
  for bin in "$@"; do :; done
  for bin in "${@:2}"; do
    if bt_probe "$bin" checker "$name"; then echo checker; return; fi
    if bt_probe "$bin" architecture_checker "$name"; then echo architecture_checker; return; fi
  done
}

bt_main() {
  local check="" base_rev="" head_bin="" repos="" seed=1 n=50 store=1
  while [ $# -gt 0 ]; do
    case $1 in
      --base) base_rev=$2; shift 2 ;;
      --head-bin) head_bin=$2; shift 2 ;;
      --repos) repos=$2; shift 2 ;;
      --seed) seed=$2; shift 2 ;;
      --sample-size) n=$2; shift 2 ;;
      --no-store) store=0; shift ;;
      --self-test) bt_self_test; return ;;
      -*) bt_log "unknown flag $1"; return 2 ;;
      *) check=$1; shift ;;
    esac
  done
  [ -n "$check" ] || { sed -n '2,6p' "${BASH_SOURCE[0]}" >&2; return 2; }
  base_rev=${base_rev:-$(git -C "$BT_ROOT" merge-base HEAD master)}
  local base_bin
  base_bin=$(bt_build_rev "$base_rev")
  [ -n "$head_bin" ] || head_bin=$(bt_build_head)
  local -a repo_list
  if [ -n "$repos" ]; then IFS=, read -ra repo_list <<<"$repos"; else repo_list=("${BT_RUST_REPOS[@]}"); fi

  local field
  field=$(bt_field_for "$check" "$head_bin" "$base_bin")
  [ -n "$field" ] || { bt_log "ERROR: '$check' is not registered in either build"; return 1; }
  local out=${BT_OUT:-$BT_CACHE/out/$check-$(date +%Y%m%d-%H%M%S)}
  mkdir -p "$out"
  "$head_bin" check names >"$out/names.txt"
  export BT_DISABLE_DEFAULTS_EXCEPT=$check BT_DEFAULT_NAMES=$out/names.txt
  bt_make_config "$out/base.json" "$base_bin" "$field:$check"
  bt_make_config "$out/head.json" "$head_bin" "$field:$check"
  unset BT_DISABLE_DEFAULTS_EXCEPT BT_DEFAULT_NAMES
  echo "check=$check ($field) base=$base_rev ($base_bin) head=$head_bin"
  echo "cache mode: isolated per build and per run (HOME/XDG_* wiped under $BT_CACHE/iso/<tag>); config: $BT_CORPUS_CONFIG (+ the check)"
  local repo snap
  for repo in "${repo_list[@]}"; do
    snap=$(bt_snapshot "$repo")
    local tag=${repo//\//_}
    bt_run "$base_bin" "$tag-base" "$out/base.json" "$snap" "$out/$tag.base" &
    bt_run "$head_bin" "$tag-head" "$out/head.json" "$snap" "$out/$tag.head" &
    wait
    printf '%s: baseline %s findings (%ss), head %s findings (%ss)\n' "$repo" \
      "$(bt_check_counts "$check" "$out/$tag.base.out")" "$(cat "$out/$tag.base.secs")" \
      "$(bt_check_counts "$check" "$out/$tag.head.out")" "$(cat "$out/$tag.head.secs")"
    BT_DIFF_LINES=${BT_DIFF_LINES:-5} bt_diff "$repo" "$out/$tag.base.out" "$out/$tag.head.out" "$snap" || true
    local dest=$out/$tag.sample.txt
    if [ "$store" = 1 ]; then
      dest=$BT_ROOT/docs/backtest-triage/$(bt_slug "$repo")/$check.sample.txt
      mkdir -p "$(dirname "$dest")"
    fi
    bt_sample "$check" "$out/$tag.head.out" "$snap" "$seed" "$n" "$dest"
  done
  echo "outputs: $out"
}

bt_self_test() { bash "$BT_ROOT/scripts/rust-backtest-selftest.sh" backtest; }

if [ "${BASH_SOURCE[0]}" = "$0" ]; then bt_main "$@"; fi
