#!/usr/bin/env bash
# Whole-registry diff gate (rust-check-parity Task 1.6d, DoD-P 7f).
#
#   scripts/registry-diff-gate.sh <expected-diff-file> [--base REV] [--base-bin PATH]
#       [--head-bin PATH] [--repos a/b,c/d] [--lang L] [--extra-repos x/y] [--no-assessment]
#       [--extra-disable CHECK[,CHECK]] [--extra-timeout SECS]
#   scripts/registry-diff-gate.sh --self-test
#
# Runs EVERY registered checker (checker::registry, architecture_checks::registry,
# architecture_checks::model_registry, declaration_checks::registry; listed by the hidden
# `kibitzer check names`, plus the baseline's `check list` so a removed checker still shows up)
# plus the MCP `architecture_assessment` tool over ripgrep, servo and deno at the baseline and
# at head, each build with its own isolated cache/HOME/XDG dirs and the committed corpus config
# (scripts/corpus-config.json; the cloned repo's own inspect.json never loads), then diffs
# findings per (repo, check). Exit 0 only if every differing check is listed in the expected
# diff file (docs/rust-parity-expected-diff/<pr-or-story>.txt: `<check> [repo]  # why`).
# Pass --extra-repos (e.g. apache/cassandra,microsoft/vscode) for shared-engine stories; they
# must show NO diff unless listed. --extra-disable switches the named checks off for the extra
# repos only (duplicate-code-cross-file is O(files^2) and cannot finish on cassandra/vscode);
# --extra-timeout (or BT_EXTRA_RUN_TIMEOUT) replaces BT_RUN_TIMEOUT for them.
#
# --lang L (go python java kotlin ts js jvm rust) runs the preset from scripts/corpus-presets.json
# instead of --repos (with --repos, a subset of it); a preset with `disable` switches those checks off for its repos exactly as
# --extra-disable does (the cross-file duplicate index cannot finish on repos this large), unless
# --extra-disable is given.
#
# A check name present in only one build is probed per build: a checker the baseline does not
# know is simply not configured there, so a new sibling shows up as `+` findings and must be
# listed.
set -euo pipefail

GATE_DIR=$(dirname "${BASH_SOURCE[0]}")
# shellcheck source=scripts/rust-backtest.sh
source "$GATE_DIR/rust-backtest.sh"

# gate_names <head-bin> <base-bin> -> sorted unique `<field>\t<name>` lines.
gate_names() {
  local head=$1 base=$2
  {
    "$head" check names | grep -v '^default'
    "$base" check names 2>/dev/null | grep -v '^default' || "$base" check list 2>/dev/null | sed -n 's/^\([a-z0-9_*-]*\): .*/checker\t\1/p'
  } | sort -u
}

# gate_assess <bin> <iso-tag> <config> <snapshot> <out-file>: call the MCP architecture_assessment
# tool over stdio; each output line becomes `[assess] <file> — architecture_assessment: <line>`
# so bt_diff buckets it like any other check.
gate_assess() {
  local bin=$1 tag=$2 cfg=$3 snap=$4 out=$5
  bt_iso "$tag"
  "${BT_ENV[@]}" timeout "$BT_RUN_TIMEOUT" \
    python3 -I - "$bin" "$snap" "$cfg" "$out" "$BT_ISO/home" <<'PY' || echo "assessment driver failed for $tag" >&2
import json, subprocess, sys
bin_, snap, cfg, out, cwd = sys.argv[1:6]
proc = subprocess.Popen([bin_, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                        stderr=subprocess.DEVNULL, text=True, cwd=cwd)
ident = 0
def rpc(method, params=None, notify=False):
    global ident
    msg = {"jsonrpc": "2.0", "method": method}
    if params is not None:
        msg["params"] = params
    if not notify:
        ident += 1
        msg["id"] = ident
    proc.stdin.write(json.dumps(msg) + "\n")
    proc.stdin.flush()
    while not notify:
        line = proc.stdout.readline()
        if not line:
            raise SystemExit(f"server died during {method}")
        reply = json.loads(line)
        if reply.get("id") == ident:
            return reply
rpc("initialize", {"protocolVersion": "2024-11-05", "capabilities": {},
                   "clientInfo": {"name": "registry-diff-gate", "version": "0"}})
rpc("notifications/initialized", notify=True)
reply = rpc("tools/call", {"name": "architecture_assessment",
                           "arguments": {"path": snap, "config": cfg, "include_diagram": False}})
text = "".join(c.get("text", "") for c in reply["result"]["content"])
with open(out, "w") as fh:
    for line in text.splitlines():
        fh.write(f"[assess] {snap} — architecture_assessment: {line}\n")
proc.stdin.close()
proc.wait(timeout=30)
PY
}

# gate_run_repo <repo> <base-bin> <head-bin> <out-dir> <assess 0|1> [<config-prefix> [<timeout>]]:
# all four runs of one repo. The config prefix selects <prefix>base.json/<prefix>head.json.
gate_run_repo() {
  local repo=$1 base=$2 head=$3 out=$4 assess=$5 pre=${6:-} snap tag=${1//\//_}
  [ -z "${7:-}" ] || BT_RUN_TIMEOUT=$7
  snap=$(bt_snapshot "$repo")
  echo "$snap" >"$out/$tag.snap"
  bt_run "$base" "$tag-base" "$out/${pre}base.json" "$snap" "$out/$tag.base" &
  bt_run "$head" "$tag-head" "$out/${pre}head.json" "$snap" "$out/$tag.head" &
  if [ "$assess" = 1 ]; then
    gate_assess "$base" "$tag-abase" "$out/${pre}base.json" "$snap" "$out/$tag.base.assess" &
    gate_assess "$head" "$tag-ahead" "$out/${pre}head.json" "$snap" "$out/$tag.head.assess" &
  fi
  wait
  if [ "$assess" = 1 ]; then
    cat "$out/$tag.base.assess" >>"$out/$tag.base.out"
    cat "$out/$tag.head.assess" >>"$out/$tag.head.out"
  fi
}

gate_main() {
  local expected="" base_rev="" base_bin="" head_bin="" repos="" lang="" extra="" assess=1
  local extra_disable="" extra_timeout=${BT_EXTRA_RUN_TIMEOUT:-}
  while [ $# -gt 0 ]; do
    case $1 in
      --base) base_rev=$2; shift 2 ;;
      --base-bin) base_bin=$2; shift 2 ;;
      --head-bin) head_bin=$2; shift 2 ;;
      --repos) repos=$2; shift 2 ;;
      --lang) lang=$2; shift 2 ;;
      --extra-repos) extra=$2; shift 2 ;;
      --no-assessment) assess=0; shift ;;
      --extra-disable) extra_disable=$2; shift 2 ;;
      --extra-timeout) extra_timeout=$2; shift 2 ;;
      --self-test) bash "$BT_ROOT/scripts/rust-backtest-selftest.sh" gate; return ;;
      -*) bt_log "unknown flag $1"; return 2 ;;
      *) expected=$1; shift ;;
    esac
  done
  repos=$(bt_repo_csv "$repos" "$lang") || return 2
  local preset_extra=0
  if [ -n "$lang" ] && [ -z "$extra_disable" ]; then
    extra_disable=$(bt_preset "$lang" disable | paste -sd, -)
    [ -z "$extra_disable" ] || { preset_extra=1; extra_timeout=${extra_timeout:-$(bt_preset "$lang" timeout)}; }
  fi
  [ -f "$expected" ] || { bt_log "ERROR: expected-diff file '$expected' not found (an empty file means no diff allowed)"; return 2; }
  if [ -z "$base_bin" ]; then
    base_rev=${base_rev:-$(git -C "$BT_ROOT" merge-base HEAD master)}
    base_bin=$(bt_build_rev "$base_rev")
  fi
  [ -n "$head_bin" ] || head_bin=$(bt_build_head)

  local out=${BT_OUT:-$BT_CACHE/out/gate-$(date +%Y%m%d-%H%M%S)}
  mkdir -p "$out"
  local -a pairs repo_list
  mapfile -t pairs < <(gate_names "$head_bin" "$base_bin" | tr '\t' ':')
  bt_make_config "$out/base.json" "$base_bin" "${pairs[@]}"
  bt_make_config "$out/head.json" "$head_bin" "${pairs[@]}"
  if [ -n "$extra_disable" ]; then
    bt_without "$out/base.json" "$out/x-base.json" "$extra_disable"
    bt_without "$out/head.json" "$out/x-head.json" "$extra_disable"
  fi
  echo "gate: base=$base_bin head=$head_bin expected=$expected"
  echo "registered names (union of builds): ${#pairs[@]}; configured at baseline: $(wc -l <"$out/base.json.pairs"), at head: $(wc -l <"$out/head.json.pairs")"
  echo "registry delta (head vs baseline): $(comm -13 <(sort "$out/base.json.pairs") <(sort "$out/head.json.pairs") | tr '\t' ':' | paste -sd' ' -)"
  echo "cache mode: isolated per build and per run, wiped before each run; config: $BT_CORPUS_CONFIG"
  if [ -n "$repos" ]; then IFS=, read -ra repo_list <<<"$repos"; else repo_list=("${BT_RUST_REPOS[@]}"); fi
  local -a extra_list=()
  [ -z "$extra" ] || { IFS=, read -ra extra_list <<<"$extra"; repo_list+=("${extra_list[@]}"); }
  [ "$preset_extra" = 0 ] || extra_list+=("${repo_list[@]}")

  local repo start
  start=$(date +%s)
  for repo in "${repo_list[@]}"; do bt_require_repo "$repo"; done
  for repo in "${repo_list[@]}"; do
    if [[ " ${extra_list[*]:-} " == *" $repo "* ]]; then
      echo "extra repo $repo: disabled [${extra_disable:-none}], timeout ${extra_timeout:-$BT_RUN_TIMEOUT}s"
      gate_run_repo "$repo" "$base_bin" "$head_bin" "$out" "$assess" "${extra_disable:+x-}" "$extra_timeout" &
    else
      gate_run_repo "$repo" "$base_bin" "$head_bin" "$out" "$assess" "" "" &
    fi
  done
  wait
  echo "corpus wall time: $(($(date +%s) - start))s (all repos in parallel, baseline and head concurrently)"

  local status=0 tag
  for repo in "${repo_list[@]}"; do
    tag=${repo//\//_}
    printf '%s: baseline %ss, head %ss; stderr lines baseline/head %s/%s\n' "$repo" "$(cat "$out/$tag.base.secs")" \
      "$(cat "$out/$tag.head.secs")" "$(wc -l <"$out/$tag.base.err")" "$(wc -l <"$out/$tag.head.err")"
    if [ -e "$out/$tag.base.timeout" ] || [ -e "$out/$tag.head.timeout" ]; then
      echo "  TIMEOUT after ${BT_RUN_TIMEOUT}s on $repo: results incomplete"
      status=1
    fi
    bt_diff "$repo" "$out/$tag.base.out" "$out/$tag.head.out" "$(cat "$out/$tag.snap")" "$expected" || status=1
  done
  if [ "$status" = 0 ]; then echo "GATE PASS: every diff is listed in $expected"; else echo "GATE FAIL: UNLISTED diffs above block the story"; fi
  echo "outputs: $out"
  return "$status"
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then gate_main "$@"; fi
