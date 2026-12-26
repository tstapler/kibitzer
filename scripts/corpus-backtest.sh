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
# repo-relative paths, sorted: the same line format and repo slug (see --list) that
# scripts/backtest-triage.py uses. That script re-runs the checker itself and has no
# findings-file input; it also silently drops architecture findings that carry no `:line:`
# ("0 findings this run"), so --arch output is for reading and diffing, not triage. --sample N
# also writes a seeded N-line sample next to it as <slug>.sample.txt.
#
# A file whose check runs longer than --timeout seconds (default 60, env CORPUS_FILE_TIMEOUT) is
# killed (SIGTERM, then SIGKILL 5 s later) and counted in the `timeouts` column. An invocation
# that crashes (exit >= 2) or fails with exit 1 and no findings is counted in `errors`; a repo
# fails the run when at least 3 files and 5% of the files errored or timed out (1-2 bad files
# get a note), on any error or timeout in --arch mode, or when the runner itself fails.
# Exit 2 is a usage error. Environment: KIBITZER_BIN, CODE_ROOT, KIBITZER_CORPUS_OUT,
# CORPUS_NO_CLONE=1, CORPUS_FILE_TIMEOUT (see docs/backtest-repos.md).
#
# The check must apply to --lang: bare `syntax-rules` is the Go catalog, the other languages
# use `syntax-rules-<lang>`. A check whose registered globs share no extension with the language
# is refused unless --force; on partial overlap only the overlapping extensions are scanned.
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
CODE_ROOT=${CODE_ROOT:-${HOME:+$HOME/code/github.com}}
CB_OUT=${KIBITZER_CORPUS_OUT:-${HOME:+$HOME/.cache/kibitzer-corpus-backtest}}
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
CB_WRAP='out=$("${CB_TIMEOUT_BIN:-timeout}" -k 5 "$0" "$1" check "$2" "$3" -- "$4"); rc=$?
[ -z "$out" ] || printf "%s\n" "$out"
case $rc in
  0) ;;
  124 | 137) echo "corpus-timeout: $4" >&2 ;;
  1) [ -n "$out" ] || echo "corpus-error: exit 1 without findings: $4" >&2 ;;
  *) echo "corpus-error: exit $rc: $4" >&2 ;;
esac
exit 0'

# cb_uint <option> <value> <min>: prints the value as a plain decimal (leading zeros stripped,
# at most 15 digits) or dies.
cb_uint() {
  [[ $2 =~ ^[0-9]{1,15}$ ]] || cb_die "$1 must be a non-negative integer of at most 15 digits, got '$2'"
  local n=$((10#$2))
  [ "$n" -ge "$3" ] || cb_die "$1 must be at least $3, got '$2'"
  echo "$n"
}

cb_log() { echo "[corpus] $*" >&2; }
cb_die() { cb_log "ERROR: $*"; exit 2; }
cb_slug() { echo "${1//\//-}" | tr '[:upper:]' '[:lower:]'; }

cb_usage() { sed -n '2,/^set -euo/p' "${BASH_SOURCE[0]}" | sed '$d; s/^# \{0,1\}//'; }

# cb_files <repo-dir> <globs> -> NUL-separated repo-relative file list on stdout.
cb_files() {
  local dir=$1 globs=$2 pathspecs=()
  # read -a, not an unquoted `for g in $globs`: that expands `*.rs` against the cwd.
  read -ra pathspecs <<<"$globs"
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
    XDG_DATA_HOME="$iso/data" XDG_RUNTIME_DIR="$iso/run" KIBITZER_DUPLICATE_INDEX_DIR="$iso/dup" CB_TIMEOUT_BIN="${CB_TIMEOUT_BIN:-timeout}")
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
  local dir=$CODE_ROOT/$repo slug out errf start end nfiles=0 nfind errs ntimeout nerr xrc=0
  slug=$(cb_slug "$repo")
  mkdir -p "$CB_OUT/$check"
  out=$CB_OUT/$check/$slug.txt
  errf=$CB_OUT/$check/$slug.err
  cb_iso "$check-$slug"
  start=$(date +%s.%N)
  if [ "$arch" = 1 ]; then
    nfiles=1
    (cd "$dir" && "${CB_ENV[@]}" bash -c "$CB_WRAP" "$CB_FILE_TIMEOUT" "$CB_BIN" architecture "$check" . \
      >"$out.raw" 2>"$errf") || xrc=$?
  else
    local list=$CB_OUT/iso/$check-$slug/files.lst
    cb_files "$dir" "${CB_SCAN_GLOBS:-${CB_GLOBS[$lang]}}" >"$list"
    nfiles=$(tr -cd '\0' <"$list" | wc -c)
    # One process per file: `check native` takes a single FILE. cwd is the repo root so reported
    # paths are repo-relative; stderr is collected for the timeout/error counts below.
    (cd "$dir" && xargs -0 -a "$list" -r -P "$CB_JOBS" -n1 "${CB_ENV[@]}" bash -c "$CB_WRAP" \
      "$CB_FILE_TIMEOUT" "$CB_BIN" native "$check" >"$out.raw" 2>"$errf") || xrc=$?
    [ "$nfiles" -gt 0 ] || cb_log "WARNING: no $lang files (${CB_SCAN_GLOBS:-${CB_GLOBS[$lang]}}) in $repo; wrong --lang for this repo?"
  fi
  # The wrapper always exits 0, so a nonzero status is xargs itself failing (bad -P, command not
  # runnable, a child killed): that must not read as "0 findings".
  [ "$xrc" -eq 0 ] || echo "corpus-error: runner exit $xrc" >>"$errf"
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
  if [ "$sample" -gt 0 ]; then cb_sample "$out" "$sample" "$seed"; else rm -f "${out%.txt}.sample.txt"; fi
  printf '%-34s %8s %9s %8s %7s %9ss  %s\n' "$repo@$(git -C "$dir" rev-parse --short=10 HEAD 2>/dev/null || echo no-commits)" "$nfiles" "$nfind" "$ntimeout" "$nerr" \
    "$(awk -v s="$start" -v e="$end" 'BEGIN{printf "%.1f", e-s}')" "$out"
  [ "$errs" -eq 0 ] || cb_log "note: $errs stderr line(s) ($ntimeout timeouts, $nerr errors) for $repo, see $errf"
  # A crashing binary, unparsable config or mass timeouts must not read as "few findings": fail
  # when at least 3 invocations and 5% of the files errored or timed out (any, in --arch mode,
  # or when the runner itself failed); 1-2 bad files in a small repo only get a note.
  local bad=$((nerr + ntimeout))
  if [ "$xrc" -ne 0 ] || { [ "$bad" -gt 0 ] && { [ "$arch" = 1 ] || { [ "$bad" -ge 3 ] && [ $((bad * 20)) -ge "$nfiles" ]; }; }; }; then
    cb_log "ERROR: $nerr errors and $ntimeout timeouts in $nfiles invocation(s) for $repo (limit 3 and 5%): $(grep -m1 . "$errf")"
    return 1
  fi
  [ "$bad" -eq 0 ] || cb_log "note: $bad of $nfiles invocation(s) errored or timed out for $repo (below the failure limit of 3 and 5%)"
}

# cb_check_lang <check> <lang>: sets CB_SCAN_GLOBS to the language globs the check's registered
# globs cover. No overlap (bare `syntax-rules` is the Go catalog) is refused unless --force; partial
# overlap warns and scans only the overlap. Checks without globs in `check list` are not judged.
cb_check_lang() {
  local check=$1 lang=$2 line globs g want registered=" " covered="" missing=""
  CB_SCAN_GLOBS=""
  cb_iso check-list
  line=$(cd "$CB_ISO/home" && "${CB_ENV[@]}" "$CB_BIN" check list 2>/dev/null | grep -m1 "^$check: " || true)
  globs=$(sed -n 's/.*globs: \([^)]*\), state:.*/\1/p' <<<"$line")
  [ -n "$globs" ] || return 0
  for g in ${globs//,/ }; do registered+="${g##*.} "; done
  for want in ${CB_GLOBS[$lang]}; do
    if [[ $registered == *" ${want##*.} "* ]]; then covered+="${covered:+ }$want"; else missing+=" $want"; fi
  done
  [ -n "$missing" ] || return 0
  if [ -n "$covered" ]; then
    CB_SCAN_GLOBS=$covered
    cb_log "WARNING: $check is registered for globs [$globs]; scanning only $covered of --lang $lang (not$missing)"
    return 0
  fi
  [ "${CB_FORCE:-0}" = 1 ] && { cb_log "WARNING: $check is registered for globs [$globs], sharing none of --lang $lang; --force given"; return 0; }
  cb_die "$check is registered for globs [$globs], which do not cover any of --lang $lang ($missing ); use the per-language check (e.g. syntax-rules-$lang) or --force"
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
  CB_SCAN_GLOBS=""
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
  CB_JOBS=$(cb_uint --jobs "$CB_JOBS" 1) || exit 2
  CB_MAX_FILE_BYTES=$(cb_uint --max-file-bytes "$CB_MAX_FILE_BYTES" 1) || exit 2
  sample=$(cb_uint --sample "$sample" 0) || exit 2
  seed=$(cb_uint --seed "$seed" 0) || exit 2
  if ! [[ $CB_FILE_TIMEOUT =~ ^[0-9]{1,6}(\.[0-9]+)?$ ]] || ! awk -v t="$CB_FILE_TIMEOUT" 'BEGIN{exit !(t > 0)}'; then
    cb_die "--timeout must be a positive number of seconds with at most 6 integer digits (0 would disable it), got '$CB_FILE_TIMEOUT'"
  fi
  [ -z "$lang" ] || [ -n "${CB_GLOBS[$lang]:-}" ] || cb_die "unknown --lang '$lang' (known: ${!CB_GLOBS[*]})"
  if [ "$list" = 1 ]; then cb_list "$lang"; return 0; fi
  [ -n "$check" ] || { cb_usage >&2; return 2; }
  [ -n "$lang" ] || cb_die "--lang is required"
  [[ $check =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*$ ]] || cb_die "invalid check name '$check'"
  command -v "$CB_BIN" >/dev/null || [ -x "$CB_BIN" ] || cb_die "kibitzer binary '$CB_BIN' not found (--bin / KIBITZER_BIN)"
  local resolved
  resolved=$(command -v "$CB_BIN" || true)
  if [ -n "$resolved" ]; then CB_BIN=$resolved; elif [ -f "$CB_BIN" ]; then CB_BIN=$PWD/$CB_BIN; fi
  # Absolute paths: the per-repo runs `cd` into the repo, where a relative one would not resolve.
  [[ $CB_BIN != */* || $CB_BIN == /* ]] || CB_BIN=$(cd "$(dirname "$CB_BIN")" && pwd)/$(basename "$CB_BIN")
  [ -x "$CB_BIN" ] || cb_die "kibitzer binary '$CB_BIN' is not executable"
  [ -n "$CODE_ROOT" ] && [ -n "$CB_OUT" ] || cb_die "HOME is unset: set CODE_ROOT and KIBITZER_CORPUS_OUT (or --out)"
  if command -v timeout >/dev/null; then CB_TIMEOUT_BIN=timeout
  elif command -v gtimeout >/dev/null; then CB_TIMEOUT_BIN=gtimeout
  else cb_die "neither timeout nor gtimeout is on PATH (install GNU coreutils)"; fi
  mkdir -p "$CB_OUT" || cb_die "cannot create --out '$CB_OUT'"
  CB_OUT=$(cd "$CB_OUT" && pwd)
  [ "$arch" = 1 ] || cb_check_lang "$check" "$lang"
  [ -n "$repos" ] || repos=${CB_REPOS[$lang]// /,}

  local rc=0 repo t0
  t0=$(date +%s)
  printf '%-34s %8s %9s %8s %7s %10s  %s\n' "repo@commit ($check, $lang)" "files" "findings" "timeouts" "errors" "elapsed" "findings file"
  local seen=" "
  for repo in ${repos//,/ }; do
    repo=${repo#./}; repo=${repo%/}
    [[ $seen != *" ${repo,,} "* ]] || { cb_log "note: $repo listed twice, running it once"; continue; }
    seen+="${repo,,} "
    cb_require_repo "$repo" || { rc=1; continue; }
    cb_run_repo "$check" "$lang" "$repo" "$arch" "$sample" "$seed" || rc=1
  done
  cb_log "total elapsed $(($(date +%s) - t0))s, jobs $CB_JOBS, exit $rc"
  return "$rc"
}

# Sourced by scripts/corpus-backtest-selftest.sh; only run when executed.
if [ "${BASH_SOURCE[0]}" = "$0" ]; then cb_main "$@"; fi
