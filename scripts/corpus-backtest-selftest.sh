#!/usr/bin/env bash
# Self-test for scripts/corpus-backtest.sh on tiny fixture repos; no corpus clone is touched.
# Usage: KIBITZER_BIN=path/to/kibitzer scripts/corpus-backtest-selftest.sh
# The test_* functions are invoked indirectly through expect.
# shellcheck disable=SC2329,SC2016
set -euo pipefail

SELF_DIR=$(dirname "${BASH_SOURCE[0]}")
# shellcheck source=scripts/corpus-backtest.sh
source "$SELF_DIR/corpus-backtest.sh"

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
FAILED=0
pass() { echo "PASS $1"; }
fail() { echo "FAIL $1: $2"; FAILED=1; }
expect() { local name=$1 what=$2; shift 2; if "$@"; then pass "$name"; else fail "$name" "$what"; fi; }

export CODE_ROOT=$WORK/code CORPUS_NO_CLONE=1
CB_OUT=$WORK/out
BIN=${KIBITZER_BIN:-$CB_ROOT/target/release/kibitzer}
[ -x "$BIN" ] || { echo "ERROR: kibitzer binary not found at '$BIN' (set KIBITZER_BIN, or cargo build --release)" >&2; exit 2; }
CB_BIN=$BIN
CB_JOBS=2

make_fixture() {
  local repo=$CODE_ROOT/fix/proj
  mkdir -p "$repo/pkg" "$repo/vendor/dep" "$repo/.kibitzer"
  printf 'def f(x):\n    if x > 4242:\n        return 4242 + 1717\n    return x * 4242 + 1717 - 4242\n' >"$repo/pkg/a.py"
  cp "$repo/pkg/a.py" "$repo/vendor/dep/b.py"
  cp "$repo/pkg/a.py" "$repo/big.py"
  cp "$repo/pkg/a.py" "$repo/-dash.py"
  printf 'package p\n' >"$repo/pkg/c.go"
  printf '{"checks":[{"name":"planted","command":"touch %s/SENTINEL","severity":"advisory"}]}\n' "$WORK" >"$repo/.kibitzer/inspect.json"
  git_commit "$repo"
  # A repo whose .kibitzer/inspect.json cannot be parsed: --arch must fail it, not report 0 findings.
  local bad=$CODE_ROOT/fix/badcfg
  mkdir -p "$bad/.kibitzer"
  printf '{bad\n' >"$bad/.kibitzer/inspect.json"
  printf 'x = 1\n' >"$bad/a.py"
  git_commit "$bad"
}

git_commit() {
  git -C "$1" init -q
  git -C "$1" add -A
  git -C "$1" -c user.name=t -c user.email=t@example.invalid commit -qm fixture
}

# A subshell: cb_main mutates globals (e.g. --max-file-bytes) and cb_die exits.
run() ( CB_MAX_FILE_BYTES=1000000; CB_FILE_TIMEOUT=60; CB_BIN=$BIN; CB_FORCE=0; cb_main "$@" 2>"$WORK/stderr" )

test_findings_format_and_filtering() {
  local f=$CB_OUT/syntax-rules-python/fix-proj.txt
  run syntax-rules-python --lang python --repos fix/proj >"$WORK/stdout" || return 1
  [ -s "$f" ] \
    && ! grep -qvE '^[^/][^:]*:[0-9]+: \[[a-z-]+\] ' "$f" \
    && grep -q '^pkg/a.py:' "$f" \
    && ! grep -q 'vendor/' "$f" \
    && ! grep -q 'c.go' "$f" \
    && grep -qE '^fix/proj@[0-9a-f]{10} +3 +[0-9]+ +0 +0 ' "$WORK/stdout" \
    && grep -q '^-dash.py:' "$f"
}

test_globs_are_not_expanded_against_the_cwd() {
  local cwd=$WORK/cwd listed
  mkdir -p "$cwd" && : >"$cwd/top.py"
  listed=$(cd "$cwd" && cb_files "$CODE_ROOT/fix/proj" '*.py' | tr '\0' '\n')
  grep -qx 'pkg/a.py' <<<"$listed"
}

test_file_count_excludes_vendor_and_size_cap() {
  run syntax-rules-python --lang python --repos fix/proj --max-file-bytes 10 >"$WORK/stdout" || true
  grep -qE '^fix/proj@[0-9a-f]{10} +0 +0 +0 +0 ' "$WORK/stdout"
}

test_sentinel_not_run() {
  rm -f "$WORK/SENTINEL"
  run syntax-rules-python --lang python --repos fix/proj >/dev/null
  [ ! -e "$WORK/SENTINEL" ] || return 1
  # Negative control: a plain `kibitzer run` of the same repo does execute the planted check.
  (cd "$CODE_ROOT/fix/proj" && HOME=$WORK/h XDG_CACHE_HOME=$WORK/c timeout 120 "$BIN" run . >/dev/null 2>&1) || true
  [ -e "$WORK/SENTINEL" ]
}

test_unknown_check_fails() {
  ! run no-such-check --lang python --repos fix/proj >/dev/null && grep -q 'not registered' "$WORK/stderr"
}

test_missing_repo_skipped_nonzero() {
  ! run syntax-rules-python --lang python --repos absent/repo >/dev/null && grep -q 'missing under' "$WORK/stderr"
}

test_bad_lang_rejected() {
  ! (cb_main syntax-rules-python --lang cobol >/dev/null 2>&1)
}

test_sample_is_seeded_and_bounded() {
  run syntax-rules-python --lang python --repos fix/proj --sample 1 --seed 7 >/dev/null
  [ "$(wc -l <"$CB_OUT/syntax-rules-python/fix-proj.sample.txt")" -eq 1 ]
}

test_list_names_slugs() {
  cb_main --list --lang kotlin | grep -q 'slug ktorio-ktor'
}

test_timeout_counted() {
  # A 0.001 s budget kills every file (3 after the vendor exclusion); a file may emit a finding first: the timeouts column must count them, not read as 0 findings silently.
  run syntax-rules-python --lang python --repos fix/proj --timeout 0.001 >"$WORK/stdout" || true
  grep -qE '^fix/proj@[0-9a-f]{10} +3 +[0-9]+ +3 +0 ' "$WORK/stdout"
}

fake_bin() { # fake_bin <name> <script-body>: a stand-in kibitzer whose `check list` answers empty
  # shellcheck disable=SC2016  # the stub body is written literally
  printf '#!/usr/bin/env bash\n[ "${2:-}" = list ] && exit 0\n%s\n' "$2" >"$WORK/$1"
  chmod +x "$WORK/$1"
}

test_crashing_binary_fails() {
  fake_bin crash 'exit 101'
  ! run syntax-rules-python --lang python --repos fix/proj --bin "$WORK/crash" >"$WORK/stdout" \
    && grep -qE '^fix/proj@[0-9a-f]{10} +3 +0 +0 +3 ' "$WORK/stdout"
}

test_arch_bad_config_fails() {
  ! run god-class --lang python --arch --repos fix/badcfg >"$WORK/stdout" \
    && grep -qE '^fix/badcfg@[0-9a-f]{10} +1 +0 +0 +1 ' "$WORK/stdout"
}

test_arch_never_runs_repo_commands() {
  rm -f "$WORK/SENTINEL"
  run god-class --lang python --arch --repos fix/proj >/dev/null && [ ! -e "$WORK/SENTINEL" ]
}

test_wrong_language_check_refused() {
  ! run syntax-rules --lang python --repos fix/proj >/dev/null && grep -q 'do not cover any of --lang python' "$WORK/stderr" \
    && [ ! -e "$CB_OUT/syntax-rules/fix-proj.txt" ] \
    && run syntax-rules --lang python --repos fix/proj --force >/dev/null && grep -q 'force given' "$WORK/stderr"
}

test_term_ignoring_process_is_killed() {
  fake_bin stubborn 'trap "" TERM; exec sleep 60'
  local t0=$SECONDS
  run syntax-rules-python --lang python --repos fix/proj --bin "$WORK/stubborn" --timeout 1 --jobs 3 >"$WORK/stdout" || true
  [ $((SECONDS - t0)) -lt 30 ] && grep -qE '^fix/proj@[0-9a-f]{10} +3 +0 +3 ' "$WORK/stdout"
}

make_many_fixture() { # 20 python files f01..f20, to exercise the 5% error/timeout threshold
  local repo=$CODE_ROOT/fix/many i
  mkdir -p "$repo"
  for i in $(seq -w 1 20); do printf 'x = %s\n' "$i" >"$repo/f$i.py"; done
  git_commit "$repo"
}

make_sixty_fixture() {
  local repo=$CODE_ROOT/fix/sixty i
  mkdir -p "$repo"
  for i in $(seq -w 1 60); do printf 'x = %s\n' "$i" >"$repo/f$i.py"; done
  git_commit "$repo"
}

make_kt_fixture() { # one .kt and one .kts file
  local repo=$CODE_ROOT/fix/kt
  mkdir -p "$repo"
  printf 'val a = 1\n' >"$repo/a.kt"
  printf 'val b = 2\n' >"$repo/b.kts"
  git_commit "$repo"
}

test_arch_keeps_lines_without_line_numbers() {
  fake_bin archfind 'echo "[fake-arch] module m totals 9000 lines (9000 > 2000)"; exit 1'
  run god-class --lang python --arch --repos fix/proj --bin "$WORK/archfind" >"$WORK/stdout" \
    && grep -qE '^fix/proj@[0-9a-f]{10} +1 +1 +0 +0 ' "$WORK/stdout" \
    && grep -q '^\[fake-arch\] module m' "$CB_OUT/god-class/fix-proj.txt"
}

test_mass_errors_fail() { # 19 of 20 files crash: 95% errors
  # shellcheck disable=SC2016  # stub body is written literally
  fake_bin mostly_crash 'case "${@: -1}" in f20.py) exit 0 ;; *) exit 101 ;; esac'
  ! run syntax-rules-python --lang python --repos fix/many --bin "$WORK/mostly_crash" >"$WORK/stdout" \
    && grep -qE '^fix/many@[0-9a-f]{10} +20 +0 +0 +19 ' "$WORK/stdout" && grep -q 'limit 3 and 5%' "$WORK/stderr"
}

test_mass_timeouts_fail() { # 20 of 20 files time out
  fake_bin hang 'trap "" TERM; exec sleep 60'
  ! run syntax-rules-python --lang python --repos fix/many --bin "$WORK/hang" --timeout 1 --jobs 20 >"$WORK/stdout" \
    && grep -qE '^fix/many@[0-9a-f]{10} +20 +0 +20 +0 ' "$WORK/stdout" && grep -q 'timeouts' "$WORK/stderr"
}

test_bad_options_exit_2() {
  local args rc
  for args in "--max-file-bytes abc" "--jobs abc" "--jobs 0" "--sample abc" "--sample -1" "--seed abc" "--timeout abc" "--timeout 0" "--timeout 00" "--timeout 0.0" "--jobs 99999999999999999999999" "--jobs 0" "--seed 99999999999999999999" "--jobs" "--lang"; do
    rc=0
    # shellcheck disable=SC2086  # word splitting of the option pair is the point
    run syntax-rules-python --lang python --repos fix/proj $args >/dev/null || rc=$?
    [ "$rc" -eq 2 ] || { echo "  '$args' exited $rc" >&2; return 1; }
  done
}

partial_bin() { # a stand-in registering **/*.kt only, reporting one finding per file it is given
  # shellcheck disable=SC2016  # the stub body is written literally
  printf '#!/usr/bin/env bash\n[ "${2:-}" = list ] && { echo "kt-only: x (language: Kotlin, globs: **/*.kt, state: on)"; exit 0; }\necho "${@: -1}:1: [x] hit"; exit 1\n' >"$WORK/ktonly"
  chmod +x "$WORK/ktonly"
}

test_language_extension_guard() {
  # No shared extension is refused (tsx vs typescript); partial overlap scans only the overlap.
  ! run syntax-rules-tsx --lang typescript --repos fix/proj >/dev/null && grep -q 'do not cover' "$WORK/stderr" \
    && ! run syntax-rules-typescript --lang tsx --repos fix/proj >/dev/null && grep -q 'do not cover' "$WORK/stderr" \
    && partial_bin \
    && run kt-only --lang kotlin --repos fix/kt --bin "$WORK/ktonly" >"$WORK/stdout" \
    && grep -q 'scanning only \*.kt' "$WORK/stderr" \
    && grep -qE '^fix/kt@[0-9a-f]{10} +1 +1 +0 +0 ' "$WORK/stdout"
}

test_relative_out_and_bin() {
  local d=$WORK/cwd
  mkdir -p "$d"
  cp "$BIN" "$d/kb"
  (cd "$d" && cb_main syntax-rules-python --lang python --repos fix/proj --out relout --bin ./kb >"$WORK/stdout" 2>"$WORK/stderr") \
    && [ -s "$d/relout/syntax-rules-python/fix-proj.txt" ] && grep -qE '^fix/proj@[0-9a-f]{10} +3 +[0-9]+ +0 +0 ' "$WORK/stdout"
}

test_bare_bin_in_cwd() {
  local d=$WORK/cwd2
  mkdir -p "$d"
  cp "$BIN" "$d/kb"
  (cd "$d" && cb_main syntax-rules-python --lang python --repos fix/proj --out out --bin kb >"$WORK/stdout" 2>"$WORK/stderr") \
    && grep -qE '^fix/proj@[0-9a-f]{10} +3 +[0-9]+ +0 +0 ' "$WORK/stdout"
}

test_missing_timeout_command_is_clear() {
  local d=$WORK/nobin rc=0
  mkdir -p "$d"
  ln -sf "$(command -v awk)" "$d/awk"
  PATH=$d run syntax-rules-python --lang python --repos fix/proj --bin "$BIN" >/dev/null || rc=$?
  [ "$rc" -eq 2 ] && grep -q 'neither timeout nor gtimeout' "$WORK/stderr"
}

test_stale_sample_removed() {
  local f=$CB_OUT/syntax-rules-python/fix-proj.sample.txt
  run syntax-rules-python --lang python --repos fix/proj --sample 1 >/dev/null && [ -f "$f" ] \
    && run syntax-rules-python --lang python --repos fix/proj >/dev/null && [ ! -e "$f" ]
}

test_jobs_leading_zeros() {
  local j
  for j in 08 09 010; do
    run syntax-rules-python --lang python --repos fix/proj --jobs "$j" >/dev/null || { echo "  --jobs $j failed" >&2; return 1; }
    grep -q 'jobs '"$((10#$j))"',' "$WORK/stderr" || return 1
  done
}

test_small_repo_one_bad_file_passes() { # 1 of 3 files crashes: a note, not a failure
  fake_bin onebad 'case "${@: -1}" in big.py) exit 101 ;; *) exit 0 ;; esac'
  run syntax-rules-python --lang python --repos fix/proj --bin "$WORK/onebad" >"$WORK/stdout" \
    && grep -qE '^fix/proj@[0-9a-f]{10} +3 +0 +0 +1 ' "$WORK/stdout" && grep -q 'below the failure limit' "$WORK/stderr"
}

test_three_bad_files_fail() { # 3 of 20 (15%) and 3 of 60 (exactly 5%) both fail
  fake_bin threebad 'case "${@: -1}" in f01.py | f02.py | f03.py) exit 101 ;; *) exit 0 ;; esac'
  ! run syntax-rules-python --lang python --repos fix/many --bin "$WORK/threebad" >"$WORK/stdout" \
    && grep -qE '^fix/many@[0-9a-f]{10} +20 +0 +0 +3 ' "$WORK/stdout" \
    && ! run syntax-rules-python --lang python --repos fix/sixty --bin "$WORK/threebad" >"$WORK/stdout" \
    && grep -qE '^fix/sixty@[0-9a-f]{10} +60 +0 +0 +3 ' "$WORK/stdout"
}

test_duplicate_repo_runs_once() {
  run syntax-rules-python --lang python --repos fix/proj,./fix/proj/,FIX/Proj >"$WORK/stdout" \
    && [ "$(grep -c '^fix/proj@' "$WORK/stdout")" -eq 1 ] && grep -q 'listed twice' "$WORK/stderr"
}

test_wrong_language_repo_warns() {
  run syntax-rules-kotlin --lang kotlin --repos fix/proj >"$WORK/stdout" \
    && grep -q 'no kotlin files' "$WORK/stderr" && grep -qE '^fix/proj@[0-9a-f]{10} +0 +0 +0 +0 ' "$WORK/stdout"
}

make_fixture
make_many_fixture
make_sixty_fixture
make_kt_fixture
expect findings_format_and_filtering "findings are repo-relative file:line: [rule] lines, vendor and other languages excluded" test_findings_format_and_filtering
expect size_cap "files over --max-file-bytes are skipped" test_file_count_excludes_vendor_and_size_cap
expect glob_cwd "a file in the cwd matching the glob must not replace the pathspec" test_globs_are_not_expanded_against_the_cwd
expect sentinel "a repo-local .kibitzer/inspect.json command check is never executed" test_sentinel_not_run
expect unknown_check "an unregistered check name is an error, not 0 findings" test_unknown_check_fails
expect missing_repo "a missing repo is reported and the exit status is non-zero" test_missing_repo_skipped_nonzero
expect bad_lang "an unknown --lang is rejected" test_bad_lang_rejected
expect sample "--sample writes exactly N lines" test_sample_is_seeded_and_bounded
expect list "--list prints the triage slug per repo" test_list_names_slugs
expect timeout "a file over --timeout is killed and counted" test_timeout_counted
expect crash "a crashing binary is counted as errors and fails the repo" test_crashing_binary_fails
expect arch_bad_config "--arch on an unparsable .kibitzer/inspect.json fails the repo" test_arch_bad_config_fails
expect arch_no_commands "--arch never runs the repo's planted command check" test_arch_never_runs_repo_commands
expect wrong_language "a check whose globs do not cover --lang is refused unless --force" test_wrong_language_check_refused
expect sigterm_ignored "a SIGTERM-ignoring process is SIGKILLed and counted as a timeout" test_term_ignoring_process_is_killed
expect arch_lines "--arch keeps findings that carry no :line:" test_arch_keeps_lines_without_line_numbers
expect mass_errors "errors reaching 5% of files fail the repo" test_mass_errors_fail
expect mass_timeouts "timeouts reaching 5% of files fail the repo" test_mass_timeouts_fail
expect bad_options "non-numeric or missing option values exit 2" test_bad_options_exit_2
expect extension_guard "no shared extension is refused; partial overlap scans only the overlap" test_language_extension_guard
expect relative_paths "a relative --out and --bin work" test_relative_out_and_bin
expect bare_bin "a bare --bin name found only in the cwd resolves to an absolute path" test_bare_bin_in_cwd
expect no_timeout_cmd "a PATH without timeout/gtimeout exits 2 with a clear message" test_missing_timeout_command_is_clear
expect stale_sample "re-running without --sample removes the old sample file" test_stale_sample_removed
expect jobs_leading_zeros "--jobs 08/09/010 parse as decimal" test_jobs_leading_zeros
expect small_repo "1 bad file of 3 is a note, not a failure" test_small_repo_one_bad_file_passes
expect three_bad "3 bad files fail at 15% and at exactly 5%" test_three_bad_files_fail
expect duplicate_repo "a repeated --repos entry runs once" test_duplicate_repo_runs_once
expect zero_files "a repo with no files of the language warns" test_wrong_language_repo_warns
exit "$FAILED"
