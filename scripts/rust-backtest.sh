#!/usr/bin/env bash
# Baseline-vs-head corpus backtest for one named checker (rust-check-parity Story 1.6).
#
#   scripts/rust-backtest.sh <check> [--base REV] [--head-bin PATH] [--repos a/b,c/d | --lang L]
#                                    [--seed N] [--sample-size N] [--no-store]
#   scripts/rust-backtest.sh --self-test
#   scripts/rust-backtest.sh --time [--noise] [--runs N] [--checks a,b] [--base REV]
#                                   [--head-bin PATH] [--repos a/b,c/d | --lang L]
#
# --lang L (go python java kotlin ts js jvm rust) runs the preset in scripts/corpus-presets.json; with
# --repos too, those repos must belong to the preset. The same file holds each repo's tracked-file
# cap (a snapshot of a repo over its cap fails instead of being truncated), each preset's measured
# noise floor, and `disable`: checks switched off in whole-registry runs and gates for that preset
# (the cross-file duplicate index cannot finish on repos this large).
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
# --time (Story 1.7): wall-time budget gate. Total: whole-registry `kibitzer run` on baseline
# and head, N runs each (default 3), interleaved and sequential; median delta against
# max(10%, 2x noise). Breakdown: for each --checks name (default: checks the head registers
# and the baseline does not) a single-check run per build; the check's added seconds as a
# percentage of the baseline total must stay under max(5%, 2x noise). --noise runs one build
# N times and prints the spread (max-min)/median, the figure to record in docs/backtesting.md.
# Exit 1 on any breach.
#
# Sourced (not executed) by scripts/registry-diff-gate.sh, which reuses every bt_* function.
set -euo pipefail

BT_ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
BT_CACHE=${KIBITZER_BACKTEST_CACHE:-$HOME/.cache/kibitzer-rust-backtest}
CODE_ROOT=${CODE_ROOT:-$HOME/code/github.com}
BT_CORPUS_CONFIG=$BT_ROOT/scripts/corpus-config.json
BT_PRESETS=${BT_PRESETS:-$BT_ROOT/scripts/corpus-presets.json}
BT_EXCLUDE_DIRS="target third_party vendor node_modules tests .kibitzer .claude"
BT_SNAPSHOT_VERSION=x2
# Files over this size are skipped: vendored bundles (deno cli/tsc/00_typescript.js is 9 MB)
# make per-file checkers run for hours without telling us anything about Rust.
BT_MAX_FILE_BYTES=${BT_MAX_FILE_BYTES:-1000000}
# Wall-clock bound per `kibitzer run`; a timeout fails the run instead of passing silently.
BT_RUN_TIMEOUT=${BT_RUN_TIMEOUT:-2400}
BT_RUST_REPOS=(BurntSushi/ripgrep servo/servo denoland/deno)

# Timing budget (docs/backtesting.md, "Timing budget"): fixed proposal plus the measured noise
# floor in percent, worst of servo/deno, see docs/backtesting.md (owner decision D2 pending). Override per run via env.
BT_BUDGET_TOTAL_PCT=${BT_BUDGET_TOTAL_PCT:-10}
BT_BUDGET_CHECK_PCT=${BT_BUDGET_CHECK_PCT:-5}
BT_NOISE_FROM_ENV=${BT_NOISE_PCT:+1}
BT_NOISE_PCT=${BT_NOISE_PCT:-15.8}

bt_log() { echo "[backtest] $*" >&2; }

# bt_preset <lang> <repos|noise|noise_cpu|disable|timeout> -> the preset's field, one value per
# line (empty when the field is unset); exit 2 for an unknown preset.
bt_preset() {
  python3 -I - "$BT_PRESETS" "$1" "$2" <<'PY'
import json, sys
path, lang, field = sys.argv[1:4]
presets = json.load(open(path))["presets"]
if lang not in presets:
    sys.exit(f"unknown --lang '{lang}' (presets: {' '.join(sorted(presets))})")
value = presets[lang].get({"noise": "noise_pct", "noise_cpu": "noise_cpu_pct"}.get(field, field))
for item in value if isinstance(value, list) else ([] if value is None else [value]):
    print(item)
PY
}

# bt_noise_for <lang>: sets BT_NOISE_PCT to the preset's measured noise floor unless the caller
# exported BT_NOISE_PCT or the preset has none yet.
bt_noise_for() {
  local measured
  [ -z "$BT_NOISE_FROM_ENV" ] || return 0
  measured=$(bt_preset "$1" "$([ "${BT_TIME_METRIC:-wall}" = cpu ] && echo noise_cpu || echo noise)")
  [ -z "$measured" ] || BT_NOISE_PCT=$measured
}

# bt_manifest_cap <owner/repo> -> the repo's max_tracked_files, empty when it has no entry.
bt_manifest_cap() {
  python3 -I - "$BT_PRESETS" "$1" <<'PY'
import json, sys
cap = json.load(open(sys.argv[1]))["repos"].get(sys.argv[2], {}).get("max_tracked_files")
print("" if cap is None else cap)
PY
}

# bt_repo_csv <repos-csv> <lang> -> the repo list to run, comma-joined: --lang alone is the preset,
# --repos alone is as given, both is a subset of the preset (a repo outside it is an error), neither is
# the empty string (the Rust default).
bt_repo_csv() {
  local repos=$1 lang=$2 preset repo
  [ -n "$lang" ] || { echo "$repos"; return; }
  preset=$(bt_preset "$lang" repos) || return 2
  if [ -z "$repos" ]; then echo "$preset" | paste -sd, -; return; fi
  for repo in ${repos//,/ }; do
    grep -qxF "$repo" <<<"$preset" || { bt_log "ERROR: $repo is not in the '$lang' preset ($(paste -sd, - <<<"$preset"))"; return 2; }
  done
  echo "$repos"
}

# bt_without <config-in> <config-out> <check>[,<check>...]: copy of a corpus config with the named
# checks dropped from `checks` and listed in `disabled` (which also turns off defaults).
bt_without() {
  python3 -I - "$1" "$2" "$3" <<'PY'
import json, sys
cfg = json.load(open(sys.argv[1]))
drop = set(sys.argv[3].split(","))
cfg["checks"] = [c for c in cfg["checks"] if c["name"] not in drop]
cfg["disabled"] = sorted(set(cfg.get("disabled", [])) | drop)
json.dump(cfg, open(sys.argv[2], "w"), indent=1)
PY
}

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
  local cap tracked
  cap=$(bt_manifest_cap "$repo")
  tracked=$(git -C "$src" ls-files -z | tr -cd '\0' | wc -c)
  if [ -n "$cap" ] && [ "$tracked" -gt "$cap" ]; then
    bt_log "ERROR: $repo has $tracked tracked files, over its max_tracked_files $cap in $BT_PRESETS; raise the cap deliberately (the snapshot is never truncated)"
    return 1
  fi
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
  bt_log "snapshot $repo @${sha:0:10}: $total files ($rs .rs; $tracked tracked, cap ${cap:-none}), $skipped excluded by dir (dirs: $BT_EXCLUDE_DIRS), $big over $BT_MAX_FILE_BYTES bytes; whole tree, never truncated"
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
  # `time` of the group reports the CPU seconds (user + system, children included) next to wall time:
  # on a shared machine wall time carries other jobs' load, CPU time mostly does not.
  local TIMEFORMAT='%U %S'
  { time (cd "$BT_ISO/home" && timeout "$BT_RUN_TIMEOUT" "${BT_ENV[@]}" "$bin" run "$snap" --config "$cfg" >"$out.out" 2>"$out.err"); } 2>"$out.cpu.raw" || {
    [ $? -ne 124 ] || touch "$out.timeout"
  }
  awk -v s="$start" -v e="$(date +%s.%N)" 'BEGIN{printf "%.1f\n", e-s}' >"$out.secs"
  awk 'NF == 2 {printf "%.1f\n", $1 + $2}' "$out.cpu.raw" >"$out.cpu"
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
trunc = re.compile(r"… \d+ more line\(s\) truncated — see everything, run:")
# kibitzer's own `note:` lines (Rust coverage summary) are not findings: keep them out of the
# per-check sets and totals and list them separately.
def load(path):
    by = collections.defaultdict(set)
    notes = []
    current = "<unparsed>"
    for line in open(path, encoding="utf-8", errors="replace"):
        line = line.rstrip("\n").replace(snap + "/", "").replace(snap, "<root>")
        if line.startswith("note: "):
            notes.append(line)
            continue
        if line.startswith("hint: "):
            continue
        m = pat.match(line)
        if m:
            current = m.group(1)
        elif line.startswith("[kibitzer]"):
            current = "<unparsed>"
        line = trunc.sub("… N more line(s) truncated — see everything, run:", line)
        by[current].add(line)
    return by, notes
(base, base_notes), (head, head_notes) = load(base_p), load(head_p)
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
for tag, notes in (("baseline", base_notes), ("head", head_notes)):
    for line in notes:
        print(f"  note ({tag}, not a finding): {line[:200]}")
sys.exit(1 if bad else 0)
PY
}

# bt_check_counts <check> <out-file> -> number of findings the file holds for <check>
# Defaults are disabled in single-check mode, so every non-trailer line belongs to the check
# (continuation lines of a multi-finding header carry no check name).
bt_check_counts() { grep -vcE "^(\[kibitzer\]|note: |hint: |[[:space:]])" "$2" || true; }

bt_slug() { echo "${1//\//-}" | tr '[:upper:]' '[:lower:]'; }

bt_sample() {
  local check=$1 head_out=$2 snap=$3 seed=$4 n=$5 dest=$6
  python3 -I - "$check" "$head_out" "$snap" "$seed" "$n" "$dest" <<'PY'
import random, sys
check, path, snap, seed, n, dest = sys.argv[1:7]
import re
header = re.compile(r"^\[[^\]]+\] .*? — " + re.escape(check) + r": ")
lines = sorted({header.sub("", l.rstrip("\n").replace(snap + "/", "")) for l in open(path, encoding="utf-8", errors="replace") if not l.startswith(("[kibitzer]", "note: ", "hint: ", " ", "\t"))})
picked = sorted(random.Random(int(seed)).sample(lines, min(int(n), len(lines))))
open(dest, "w").write("".join(l + "\n" for l in picked))
print(f"sample {len(picked)}/{len(lines)} (seed {seed}) -> {dest}", file=sys.stderr)
PY
}

# bt_series <bin> <tag> <config> <snapshot> <out-prefix> <runs>: sequential runs, one wall
# time per line appended to <out-prefix>.times.
bt_series() {
  local bin=$1 tag=$2 cfg=$3 snap=$4 out=$5 runs=$6 i
  : >"$out.times"
  : >"$out.cputimes"
  for ((i = 1; i <= runs; i++)); do
    bt_run "$bin" "$tag" "$cfg" "$snap" "$out.r$i"
    cat "$out.r$i.secs" >>"$out.times"
    cat "$out.r$i.cpu" >>"$out.cputimes"
    [ ! -e "$out.r$i.timeout" ] || bt_log "WARNING: run $i of $tag hit BT_RUN_TIMEOUT ($BT_RUN_TIMEOUT s); its time is a floor"
  done
}

# bt_time_report <label> <noise-only:0|1> <base.times> <head.times> [<check> <base.times> <head.times>]...
bt_time_report() {
  python3 -I - "$BT_BUDGET_TOTAL_PCT" "$BT_BUDGET_CHECK_PCT" "$BT_NOISE_PCT" "$@" <<'PY'
import statistics, sys
total_b, check_b, noise = float(sys.argv[1]), float(sys.argv[2]), float(sys.argv[3])
label, noise_only, base_f, head_f = sys.argv[4:8]
rest = sys.argv[8:]
read = lambda p: [float(x) for x in open(p).read().split()]
base = read(base_f)
med = statistics.median
spread = (max(base) - min(base)) / med(base) * 100
print(f"== {label}: baseline runs {base} s, median {med(base):.1f} s, spread (max-min)/median {spread:.2f}%")
if noise_only == "1":
    print(f"NOISE {label} {spread:.2f}%")
    sys.exit(0)
head = read(head_f)
tot_thr, chk_thr = max(total_b, 2 * noise), max(check_b, 2 * noise)
delta = (med(head) - med(base)) / med(base) * 100
bad = delta > tot_thr
print(f"   head runs {head} s, median {med(head):.1f} s")
print(f"   TOTAL delta {delta:+.2f}% vs threshold {tot_thr:.2f}% = max({total_b}%, 2 x noise {noise}%): {'FAIL' if bad else 'PASS'}")
for i in range(0, len(rest), 3):
    name, bf, hf = rest[i:i + 3]
    b, h = read(bf), read(hf)
    added = med(h) - med(b)
    pct = added / med(base) * 100
    over = pct > chk_thr
    bad |= over
    print(f"   CHECK {name}: single-check median base {med(b):.1f} s, head {med(h):.1f} s, adds {added:+.1f} s = {pct:+.2f}% of baseline total vs {chk_thr:.2f}% = max({check_b}%, 2 x noise {noise}%): {'FAIL' if over else 'PASS'}")
if len(rest) == 0:
    print("   CHECK breakdown: none requested and none new in head (pass --checks a,b)")
sys.exit(1 if bad else 0)
PY
}

# bt_time_main <noise:0|1> <runs> <checks-csv> <base-rev> <head-bin> <repos-csv> [<lang>]
# BT_TIME_METRIC=cpu (a preset's noise_cpu_pct applies) judges CPU seconds (user + system) instead of wall seconds.
bt_time_main() {
  local noise=$1 runs=$2 checks=$3 base_rev=$4 head_bin=$5 repos=$6 lang=${7:-}
  local ext=times
  [ "${BT_TIME_METRIC:-wall}" != cpu ] || ext=cputimes
  [ -z "$lang" ] || bt_noise_for "$lang"
  base_rev=${base_rev:-$(git -C "$BT_ROOT" merge-base HEAD master)}
  local base_bin
  base_bin=$(bt_build_rev "$base_rev")
  [ "$noise" = 1 ] || [ -n "$head_bin" ] || head_bin=$(bt_build_head)
  local -a repo_list
  if [ -n "$repos" ]; then IFS=, read -ra repo_list <<<"$repos"; else repo_list=("${BT_RUST_REPOS[@]}"); fi
  local out=${BT_OUT:-$BT_CACHE/out/time-$(date +%Y%m%d-%H%M%S)} rc=0
  mkdir -p "$out"
  if [ "$noise" = 1 ]; then head_bin=$base_bin; else "$head_bin" check names >"$out/names.txt"; fi
  echo "time mode: metric=${BT_TIME_METRIC:-wall} noise=$noise runs=$runs base=$base_rev ($base_bin) head=$head_bin; sequential, isolated HOME/XDG per run; budget total ${BT_BUDGET_TOTAL_PCT}% check ${BT_BUDGET_CHECK_PCT}% noise ${BT_NOISE_PCT}%"
  if [ "$noise" = 0 ] && [ -z "$checks" ]; then
    local field name
    while IFS=$'\t' read -r field name; do
      [ "$field" != default ] && [ -n "$name" ] || continue
      bt_probe "$base_bin" "$field" "$name" || checks+=${checks:+,}$name
    done <"$out/names.txt"
  fi
  bt_make_config "$out/base.json" "$base_bin"
  bt_make_config "$out/head.json" "$head_bin"
  local off
  off=$([ -z "$lang" ] || bt_preset "$lang" disable | paste -sd, -)
  if [ -n "$off" ]; then
    bt_without "$out/base.json" "$out/base.json.tmp" "$off" && mv "$out/base.json.tmp" "$out/base.json"
    bt_without "$out/head.json" "$out/head.json.tmp" "$off" && mv "$out/head.json.tmp" "$out/head.json"
    echo "preset '$lang' switches off for the whole-registry runs: $off"
  fi
  local repo snap tag
  for repo in "${repo_list[@]}"; do
    snap=$(bt_snapshot "$repo")
    tag=${repo//\//_}
    if [ "$noise" = 1 ]; then
      bt_series "$base_bin" "$tag-noise" "$out/base.json" "$snap" "$out/$tag.base" "$runs"
      bt_time_report "$repo [wall]" 1 "$out/$tag.base.times" /dev/null || rc=1
      bt_time_report "$repo [cpu]" 1 "$out/$tag.base.cputimes" /dev/null || rc=1
      continue
    fi
    : >"$out/$tag.base.times"
    : >"$out/$tag.head.times"
    : >"$out/$tag.base.cputimes"
    : >"$out/$tag.head.cputimes"
    local i
    for ((i = 1; i <= runs; i++)); do
      bt_run "$base_bin" "$tag-base" "$out/base.json" "$snap" "$out/$tag.base.r$i"
      bt_run "$head_bin" "$tag-head" "$out/head.json" "$snap" "$out/$tag.head.r$i"
      cat "$out/$tag.base.r$i.secs" >>"$out/$tag.base.times"
      cat "$out/$tag.head.r$i.secs" >>"$out/$tag.head.times"
      cat "$out/$tag.base.r$i.cpu" >>"$out/$tag.base.cputimes"
      cat "$out/$tag.head.r$i.cpu" >>"$out/$tag.head.cputimes"
    done
    local -a report_args=()
    local c field
    if [ -n "$checks" ]; then
      for c in ${checks//,/ }; do
        field=$(bt_field_for "$c" "$head_bin" "$base_bin")
        [ -n "$field" ] || { bt_log "ERROR: '$c' is not registered in either build"; return 1; }
        BT_DISABLE_DEFAULTS_EXCEPT=$c BT_DEFAULT_NAMES=$out/names.txt bt_make_config "$out/$c.base.json" "$base_bin" "$field:$c"
        BT_DISABLE_DEFAULTS_EXCEPT=$c BT_DEFAULT_NAMES=$out/names.txt bt_make_config "$out/$c.head.json" "$head_bin" "$field:$c"
        bt_series "$base_bin" "$tag-$c-base" "$out/$c.base.json" "$snap" "$out/$tag.$c.base" "$runs"
        bt_series "$head_bin" "$tag-$c-head" "$out/$c.head.json" "$snap" "$out/$tag.$c.head" "$runs"
        report_args+=("$c" "$out/$tag.$c.base.$ext" "$out/$tag.$c.head.$ext")
      done
    fi
    bt_time_report "$repo" 0 "$out/$tag.base.$ext" "$out/$tag.head.$ext" "${report_args[@]}" || rc=1
  done
  echo "outputs: $out"
  return $rc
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
  local check="" base_rev="" head_bin="" repos="" lang="" seed=1 n=50 store=1
  local time_mode=0 noise=0 runs=3 checks=""
  while [ $# -gt 0 ]; do
    case $1 in
      --base) base_rev=$2; shift 2 ;;
      --head-bin) head_bin=$2; shift 2 ;;
      --repos) repos=$2; shift 2 ;;
      --lang) lang=$2; shift 2 ;;
      --seed) seed=$2; shift 2 ;;
      --sample-size) n=$2; shift 2 ;;
      --no-store) store=0; shift ;;
      --time) time_mode=1; shift ;;
      --noise) noise=1; shift ;;
      --runs) runs=$2; shift 2 ;;
      --checks) checks=$2; shift 2 ;;
      --self-test) bt_self_test; return ;;
      -*) bt_log "unknown flag $1"; return 2 ;;
      *) check=$1; shift ;;
    esac
  done
  repos=$(bt_repo_csv "$repos" "$lang") || return 2
  if [ "$time_mode" = 1 ]; then bt_time_main "$noise" "$runs" "$checks" "$base_rev" "$head_bin" "$repos" "$lang"; return; fi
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
