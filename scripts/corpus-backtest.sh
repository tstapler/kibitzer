#!/usr/bin/env bash
# Language-agnostic corpus backtest for one named checker (docs/backtest-repos.md).
#
#   scripts/corpus-backtest.sh <check> --lang <lang> [--repos a/b,c/d] [--arch] [--jobs N]
#                              [--bin PATH] [--out DIR] [--max-file-bytes N] [--timeout SECS]
#                              [--sample N --seed N] [--force]
#   scripts/corpus-backtest.sh --list [--lang <lang>]
#
# Languages: go rust python java kotlin typescript (.ts) tsx javascript. .mts/.cts are not scanned:
# syntax-rules-typescript registers only **/*.ts.
#
# Runs ONE checker over every corpus repo of one language and prints, per repo, the files
# scanned, the findings, and the elapsed seconds. Default mode is a per-file native checker
# (`kibitzer check native <check> <file>` over each tracked file of the language); --arch runs
# an architecture checker (`kibitzer check architecture <check> <repo>`) instead.
#
# Findings go to <out>/<check>/<owner-repo-slug>.txt (default out:
# ~/.cache/kibitzer-corpus-backtest), one `path:line: [rule] message` line per finding with
# repo-relative paths, sorted: the shape scripts/backtest-triage.py parses, so a run can be fed
# straight into `backtest-triage.py` (use the same <owner-repo-slug>, see --list). --sample N
# also writes a seeded N-line sample next to it as <slug>.sample.txt.
#
# A file whose check runs longer than --timeout seconds (default 60, env CORPUS_FILE_TIMEOUT) is
# killed (SIGTERM, then SIGKILL 5 s later) and counted in the `timeouts` column. An invocation
# that crashes (exit >= 2) or fails with exit 1 and no findings is counted in `errors`; a repo
# whose every file errored (any error in --arch mode) fails the run.
#
# The check must apply to --lang: bare `syntax-rules` is the Go catalog, the other languages
# use `syntax-rules-<lang>`. A check whose registered globs do not cover the language is
# refused unless --force.
#
# Isolation: every repo runs under `env -i` with a freshly wiped HOME, XDG_{CACHE,CONFIG,DATA,
# RUNTIME} and KIBITZER_DUPLICATE_INDEX_DIR, so no user config, plugin or cached index leaks
# in or out, and two harnesses can run concurrently. Files are listed with `git ls-files`
# minus vendored/generated dirs and files over --max-file-bytes (default 1 MB). Native mode
# never reads the repo's .kibitzer/inspect.json; --arch does read it for the architecture config
# (without running its `command` checks).
#
# Repos missing under $CODE_ROOT (default ~/code/github.com) are cloned through
# scripts/clone-backtest-repos.sh unless CORPUS_NO_CLONE=1; those not clonable are skipped
# with a warning, and the exit status is 1 if any repo was skipped or failed to run.
set -euo pipefail

CB_ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
CODE_ROOT=${CODE_ROOT:-$HOME/code/github.com}
CB_OUT=${KIBITZER_CORPUS_OUT:-$HOME/.cache/kibitzer-corpus-backtest}
CB_BIN=${KIBITZER_BIN:-kibitzer}
CB_EXCLUDE_DIRS="target third_party vendor node_modules .kibitzer .claude"
CB_MAX_FILE_BYTES=1000000
CB_FILE_TIMEOUT=${CORPUS_FILE_TIMEOUT:-60}
CB_JOBS=$(nproc 2>/dev/null || echo 4)

# language -> file globs and default repos (docs/backtest-repos.md keeps the pinned SHAs).
declare -A CB_GLOBS=(
  [go]='*.go' [rust]='*.rs' [python]='*.py' [java]='*.java' [kotlin]='*.kt *.kts'
  [typescript]='*.ts' [tsx]='*.tsx' [javascript]='*.js *.jsx *.mjs *.cjs'
)
declare -A CB_REPOS=(
  [go]='kubernetes/kubernetes prometheus/prometheus'
  [rust]='BurntSushi/ripgrep servo/servo denoland/deno'
  [python]='django/django home-assistant/core'
  [java]='apache/cassandra spring-projects/spring-framework'
  [kotlin]='android/nowinandroid ktorio/ktor'
  [typescript]='microsoft/vscode angular/angular'
  [tsx]='angular/angular prometheus/prometheus'
  [javascript]='microsoft/vscode'
)

# Per-invocation wrapper, run as `bash -c "$CB_WRAP" <secs> <bin> <native|architecture> <check> <target>`.
# Findings go to stdout; a timeout, or a crash / failure without findings, is reported on stderr
# as `corpus-timeout:` / `corpus-error:` lines (exit 1 with findings is the normal "found" status).
# shellcheck disable=SC2016  # single-quoted on purpose: expanded by the inner bash -c
CB_WRAP='out=$(timeout -k 5 "$0" "$1" check "$2" "$3" -- "$4"); rc=$?
[ -z "$out" ] || printf "%s\n" "$out"
case $rc in
  0) ;;
  124 | 137) echo "corpus-timeout: $4" >&2 ;;
  1) [ -n "$out" ] || echo "corpus-error: exit 1 without findings: $4" >&2 ;;
  *) echo "corpus-error: exit $rc: $4" >&2 ;;
esac'

cb_log() { echo "[corpus] $*" >&2; }
cb_die() { cb_log "ERROR: $*"; exit 2; }
cb_slug() { echo "${1//\//-}" | tr '[:upper:]' '[:lower:]'; }

cb_usage() { sed -n '2,/^set -euo/p' "${BASH_SOURCE[0]}" | sed '$d; s/^# \{0,1\}//'; }

# cb_files <repo-dir> <globs> -> NUL-separated repo-relative file list on stdout.
cb_files() {
  local dir=$1 globs=$2 pathspecs=() g
  for g in $globs; do pathspecs+=("$g"); done
  git -C "$dir" -c core.fsmonitor=false ls-files -z --cached -- "${pathspecs[@]}" \
    | python3 -I -c '
import os, sys
root, excluded, cap = sys.argv[1], set(sys.argv[2].split()), int(sys.argv[3])
for rel in sys.stdin.buffer.read().split(b"\0"):
    if not rel:
        continue
    text = rel.decode("utf-8", "surrogateescape")
    if excluded & set(text.split("/")[:-1]):
        continue
    path = os.path.join(root, text)
    if os.path.islink(path) or not os.path.isfile(path) or os.path.getsize(path) > cap:
        continue
    sys.stdout.buffer.write(rel + b"\0")
' "$dir" "$CB_EXCLUDE_DIRS" "$CB_MAX_FILE_BYTES"
}

# cb_iso <tag> -> (re)creates a wiped private HOME/XDG/duplicate-index tree and sets CB_ENV.
cb_iso() {
  local iso=$CB_OUT/iso/$1
  rm -rf "$iso"
  mkdir -p "$iso/home" "$iso/cache" "$iso/config" "$iso/data" "$iso/run" "$iso/dup"
  chmod 700 "$iso/run"
  CB_ISO=$iso
  CB_ENV=(env -i PATH="$PATH" HOME="$iso/home" XDG_CACHE_HOME="$iso/cache" XDG_CONFIG_HOME="$iso/config"
    XDG_DATA_HOME="$iso/data" XDG_RUNTIME_DIR="$iso/run" KIBITZER_DUPLICATE_INDEX_DIR="$iso/dup")
}

cb_require_repo() {
  local repo=$1
  [ -d "$CODE_ROOT/$repo/.git" ] && return 0
  [ "${CORPUS_NO_CLONE:-0}" = 1 ] && { cb_log "WARNING: $repo missing under $CODE_ROOT (CORPUS_NO_CLONE=1)"; return 1; }
  cb_log "$repo missing under $CODE_ROOT; running the clone script"
  CODE_ROOT=$CODE_ROOT "$CB_ROOT/scripts/clone-backtest-repos.sh" "$repo" >&2 || true
  [ -d "$CODE_ROOT/$repo/.git" ] || { cb_log "WARNING: $repo not available, skipping"; return 1; }
}

# cb_sample <findings-file> <n> <seed>: seeded n-line sample to <findings-file minus .txt>.sample.txt
cb_sample() {
  python3 -I -c '
import random, sys
lines = open(sys.argv[1], encoding="utf-8", errors="replace").read().splitlines()
picked = sorted(random.Random(int(sys.argv[3])).sample(lines, min(int(sys.argv[2]), len(lines))))
open(sys.argv[4], "w").write("".join(l + "\n" for l in picked))
' "$1" "$2" "$3" "${1%.txt}.sample.txt"
}

# cb_run_repo <check> <lang> <repo> <arch:0|1> <sample> <seed>: prints one summary row.
# Returns 1 when the checker is unknown or every invocation failed (any, in --arch mode).
cb_run_repo() {
  local check=$1 lang=$2 repo=$3 arch=$4 sample=$5 seed=$6
  local dir=$CODE_ROOT/$repo slug out errf start end nfiles=0 nfind errs ntimeout nerr
  slug=$(cb_slug "$repo")
  mkdir -p "$CB_OUT/$check"
  out=$CB_OUT/$check/$slug.txt
  errf=$CB_OUT/$check/$slug.err
  cb_iso "$check-$slug"
  start=$(date +%s.%N)
  if [ "$arch" = 1 ]; then
    nfiles=1
    (cd "$dir" && "${CB_ENV[@]}" bash -c "$CB_WRAP" "$CB_FILE_TIMEOUT" "$CB_BIN" architecture "$check" . \
      >"$out.raw" 2>"$errf") || true
  else
    local list=$CB_OUT/iso/$check-$slug/files.lst
    cb_files "$dir" "${CB_GLOBS[$lang]}" >"$list"
    nfiles=$(tr -cd '\0' <"$list" | wc -c)
    # One process per file: `check native` takes a single FILE. cwd is the repo root so reported
    # paths are repo-relative; stderr is collected for the timeout/error counts below.
    (cd "$dir" && xargs -0 -a "$list" -r -P "$CB_JOBS" -n1 "${CB_ENV[@]}" bash -c "$CB_WRAP" \
      "$CB_FILE_TIMEOUT" "$CB_BIN" native "$check" >"$out.raw" 2>"$errf") || true
  fi
  end=$(date +%s.%N)
  if grep -q "no \(architecture \)\?checker named" "$errf"; then
    cb_log "ERROR: checker '$check' is not registered in $CB_BIN: $(head -1 "$errf")"
    return 1
  fi
  # Keep only well-formed finding lines; sort for stable diffs.
  # Native findings are `path:line: ...`; architecture findings need not carry a line
  # (`[package-size-rust] module ...`), so --arch keeps every non-empty line.
  if [ "$arch" = 1 ]; then pattern='.'; else pattern='^[^[:space:]].*:[0-9]+: '; fi
  grep -E "$pattern" "$out.raw" | LC_ALL=C sort -u >"$out" || : >"$out"
  rm -f "$out.raw"
  nfind=$(wc -l <"$out")
  errs=$(grep -c . "$errf" || true)
  ntimeout=$(grep -c "^corpus-timeout: " "$errf" || true)
  nerr=$(grep -c "^corpus-error: " "$errf" || true)
  [ "$sample" -le 0 ] || cb_sample "$out" "$sample" "$seed"
  printf '%-34s %8s %9s %8s %7s %9ss  %s\n' "$repo@$(git -C "$dir" rev-parse --short=10 HEAD)" "$nfiles" "$nfind" "$ntimeout" "$nerr" \
    "$(awk -v s="$start" -v e="$end" 'BEGIN{printf "%.1f", e-s}')" "$out"
  [ "$errs" -eq 0 ] || cb_log "note: $errs stderr line(s) ($ntimeout timeouts, $nerr errors) for $repo, see $errf"
  # A crashing binary, unparsable config or mass timeouts must not read as "few findings": fail
  # when errors plus timeouts reach 5% of the files (any, in --arch mode).
  local bad=$((nerr + ntimeout))
  if [ "$bad" -gt 0 ] && { [ "$arch" = 1 ] || [ $((bad * 20)) -ge "$nfiles" ]; }; then
    cb_log "ERROR: $nerr errors and $ntimeout timeouts in $nfiles invocation(s) for $repo (limit 5%): $(grep -m1 . "$errf")"
    return 1
  fi
}

# cb_check_lang <check> <lang>: refuses a check whose registered globs do not cover EVERY extension of <lang>
# (bare `syntax-rules` is the Go catalog). Checks without globs in `check list` are not judged.
cb_check_lang() {
  local check=$1 lang=$2 line globs g want
  cb_iso check-list
  line=$(cd "$CB_ISO/home" && "${CB_ENV[@]}" "$CB_BIN" check list 2>/dev/null | grep -m1 "^$check: " || true)
  globs=$(sed -n 's/.*globs: \([^)]*\), state:.*/\1/p' <<<"$line")
  [ -n "$globs" ] || return 0
  local registered=" " missing=""
  for g in ${globs//,/ }; do registered+="${g##*.} "; done
  for want in ${CB_GLOBS[$lang]}; do [[ $registered == *" ${want##*.} "* ]] || missing+=" $want"; done
  [ -n "$missing" ] || return 0
  [ "${CB_FORCE:-0}" = 1 ] && { cb_log "WARNING: $check is registered for globs [$globs], not covering$missing; --force given"; return 0; }
  cb_die "$check is registered for globs [$globs], which do not cover$missing of --lang $lang; use the per-language check (e.g. syntax-rules-$lang) or --force"
}

cb_list() {
  local lang=${1:-} l
  for l in $(printf '%s\n' "${!CB_REPOS[@]}" | sort); do
    [ -z "$lang" ] || [ "$lang" = "$l" ] || continue
    printf '%-11s globs=%-22s repos=%s\n' "$l" "${CB_GLOBS[$l]}" "${CB_REPOS[$l]}"
    for r in ${CB_REPOS[$l]}; do printf '%-11s   slug %s\n' "" "$(cb_slug "$r")"; done
  done
}

cb_main() {
  local check="" lang="" repos="" arch=0 list=0 sample=0 seed=1
  while [ $# -gt 0 ]; do
    case $1 in
      --lang | --repos | --jobs | --bin | --out | --max-file-bytes | --timeout | --sample | --seed)
        [ $# -ge 2 ] && [ -n "$2" ] || cb_die "$1 needs a value" ;;
    esac
    case $1 in
      --lang) lang=$2; shift 2 ;;
      --repos) repos=$2; shift 2 ;;
      --arch) arch=1; shift ;;
      --jobs) CB_JOBS=$2; shift 2 ;;
      --bin) CB_BIN=$2; shift 2 ;;
      --out) CB_OUT=$2; shift 2 ;;
      --max-file-bytes) CB_MAX_FILE_BYTES=$2; shift 2 ;;
      --timeout) CB_FILE_TIMEOUT=$2; shift 2 ;;
      --sample) sample=$2; shift 2 ;;
      --seed) seed=$2; shift 2 ;;
      --list) list=1; shift ;;
      --force) CB_FORCE=1; shift ;;
      -h | --help) cb_usage; return 0 ;;
      -*) cb_die "unknown option $1" ;;
      *) [ -z "$check" ] || cb_die "unexpected argument $1"; check=$1; shift ;;
    esac
  done
  [[ $CB_JOBS =~ ^[0-9]+$ && $CB_JOBS -ge 1 ]] || cb_die "--jobs must be a positive integer, got '$CB_JOBS'"
  [[ $CB_MAX_FILE_BYTES =~ ^[0-9]+$ ]] || cb_die "--max-file-bytes must be a non-negative integer, got '$CB_MAX_FILE_BYTES'"
  [[ $sample =~ ^[0-9]+$ ]] || cb_die "--sample must be a non-negative integer, got '$sample'"
  [[ $seed =~ ^[0-9]+$ ]] || cb_die "--seed must be a non-negative integer, got '$seed'"
  [[ $CB_FILE_TIMEOUT =~ ^[0-9]+(\.[0-9]+)?$ ]] || cb_die "--timeout must be a number of seconds, got '$CB_FILE_TIMEOUT'"
  [ -z "$lang" ] || [ -n "${CB_GLOBS[$lang]:-}" ] || cb_die "unknown --lang '$lang' (known: ${!CB_GLOBS[*]})"
  if [ "$list" = 1 ]; then cb_list "$lang"; return 0; fi
  [ -n "$check" ] || { cb_usage >&2; return 2; }
  [ -n "$lang" ] || cb_die "--lang is required"
  [[ $check =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*$ ]] || cb_die "invalid check name '$check'"
  command -v "$CB_BIN" >/dev/null || [ -x "$CB_BIN" ] || cb_die "kibitzer binary '$CB_BIN' not found (--bin / KIBITZER_BIN)"
  CB_BIN=$(command -v "$CB_BIN" || echo "$CB_BIN")
  [ "$arch" = 1 ] || cb_check_lang "$check" "$lang"
  [ -n "$repos" ] || repos=${CB_REPOS[$lang]// /,}

  local rc=0 repo t0
  t0=$(date +%s)
  printf '%-34s %8s %9s %8s %7s %10s  %s\n' "repo@commit ($check, $lang)" "files" "findings" "timeouts" "errors" "elapsed" "findings file"
  for repo in ${repos//,/ }; do
    cb_require_repo "$repo" || { rc=1; continue; }
    cb_run_repo "$check" "$lang" "$repo" "$arch" "$sample" "$seed" || rc=1
  done
  cb_log "total elapsed $(($(date +%s) - t0))s, jobs $CB_JOBS, exit $rc"
  return "$rc"
}

# Sourced by scripts/corpus-backtest-selftest.sh; only run when executed.
if [ "${BASH_SOURCE[0]}" = "$0" ]; then cb_main "$@"; fi
