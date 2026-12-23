#!/usr/bin/env bash
# Task 1.5.1a (arch-model-incremental): how often would cross-file placement advice have applied?
#
# Over Claude Code transcripts (<dir>/<project>/*.jsonl, same shape `kibitzer check backtest`
# reads) counts Edit/Write/MultiEdit events on Go/TS/JS/Rust files, and of those the ones where a
# symbol declared in the edit is "referenced mostly from one other file" per the batch ArchModel.
#
# Applicable edit = edited file is in the model AND some symbol declared in the edit text has
#   ext >= 2 reference sites outside its own file, top other file holds >= 2 of them, and that
#   file holds a strict majority of ALL reference sites (call_edges + type_edges, same-file included).
#
# APPROXIMATION: the model is built from each repo's CURRENT on-disk state (not the state at edit
# time), because transcripts do not carry whole-repo content. Deleted repos/files are counted as
# unresolved, never as applicable. Output is aggregate counts only (no paths, no text).
#
# Usage: scripts/arch-incidence-count.sh [transcripts-dir] [path-to-kibitzer]
set -euo pipefail

case "${1:-}" in
  -h | --help) sed -n 2,16p "$0"; exit 0 ;;
esac

TDIR="${1:-$HOME/.claude/projects}"
KIB="${2:-$(dirname "$0")/../target/release/kibitzer}"
[ -x "$KIB" ] || { echo "kibitzer binary not found: $KIB" >&2; exit 2; }
[ -d "$TDIR" ] || { echo "transcripts unavailable: $TDIR (problem statement stays 'not evidenced')"; exit 0; }

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

TDIR="$TDIR" KIB="$KIB" WORK="$WORK" python3 -I - <<'PY'
import collections, glob, json, os, re, subprocess

TDIR, KIB, WORK = os.environ["TDIR"], os.environ["KIB"], os.environ["WORK"]
CACHE = os.environ.get("ARCH_INCIDENCE_CACHE")  # optional dir to reuse exported models across reruns
EXT = {".go": "go", ".ts": "ts", ".tsx": "ts", ".js": "js", ".jsx": "js", ".mjs": "js",
       ".cjs": "js", ".rs": "rust"}
DECL = r"(?:func|fn|type|struct|enum|trait|class|interface|const|let|var|function|def|static)"

def edits():
    for f in sorted(glob.glob(os.path.join(TDIR, "*", "*.jsonl"))):
        sid = f
        with open(f, errors="replace") as fh:
            for line in fh:
                if '"tool_use"' not in line:
                    continue
                try:
                    msg = json.loads(line).get("message")
                except ValueError:
                    continue
                if not isinstance(msg, dict) or not isinstance(msg.get("content"), list):
                    continue
                for b in msg["content"]:
                    if not isinstance(b, dict) or b.get("type") != "tool_use":
                        continue
                    i, n = b.get("input") or {}, b.get("name")
                    p = i.get("file_path")
                    if not p or os.path.splitext(p)[1] not in EXT:
                        continue
                    if n == "Write":
                        yield sid, p, i.get("content") or ""
                    elif n == "Edit":
                        yield sid, p, i.get("new_string") or ""
                    elif n == "MultiEdit":
                        yield sid, p, "\n".join(e.get("new_string") or "" for e in i.get("edits") or [])

repo_cache = {}
def repo_of(path):
    d = os.path.dirname(path)
    while d and not os.path.isdir(d):
        nd = os.path.dirname(d)
        if nd == d:
            return None
        d = nd
    if d in repo_cache:
        return repo_cache[d]
    r = subprocess.run(["git", "-C", d, "rev-parse", "--show-toplevel"], capture_output=True, text=True)
    repo_cache[d] = r.stdout.strip() if r.returncode == 0 else None
    return repo_cache[d]

def norm(root, f):
    return os.path.normpath(os.path.relpath(f, root) if os.path.isabs(f) else f)

model_cache = {}
def model_of(root):
    if root in model_cache:
        return model_cache[root]
    out = os.path.join(WORK, "m%d.json" % len(model_cache))
    cached = os.path.join(CACHE, root.strip("/").replace("/", "_") + ".json") if CACHE else None
    if cached and os.path.exists(cached):
        out = cached
    m = None
    try:
        if out != cached:
            subprocess.run([KIB, "architecture", "export", "--path", root, "--out", out, "--include-private"],
                           capture_output=True, timeout=180, check=True)
            if cached:
                os.makedirs(CACHE, exist_ok=True)
                os.replace(out, cached)
                out = cached
        raw = json.load(open(out))
        files = {}
        for pkg in raw["packages"].values():
            for s in pkg["symbols"]:
                files.setdefault(norm(root, s["file"]), []).append(s)
        refs = collections.defaultdict(collections.Counter)
        for e in raw.get("call_edges", []) + raw.get("type_edges", []):
            refs[e["to"]][norm(root, e["file"])] += 1
        allfiles = {norm(root, f) for pkg in raw["packages"].values() for f in pkg["files"]}
        m = (files, refs, allfiles)
    except Exception:
        m = None
    model_cache[root] = m
    return m

def applicable(sym, own, refs):
    c = refs.get(sym["id"])
    if not c:
        return False
    total = sum(c.values())
    ext = {f: n for f, n in c.items() if f != own}
    if sum(ext.values()) < 2 or not ext:
        return False
    top = max(ext.values())
    return top >= 2 and top * 2 > total

tot = collections.Counter(); app = collections.Counter(); res_lang = collections.Counter()
sessions_all, sessions_app = set(), set()
unres = collections.Counter(); resolved = 0
for sid, path, text in edits():
    lang = EXT[os.path.splitext(path)[1]]
    tot[lang] += 1; sessions_all.add(sid)
    root = repo_of(path)
    if not root:
        unres["repo_gone"] += 1; continue
    m = model_of(root)
    if m is None:
        unres["export_failed_or_timeout"] += 1; continue
    files, refs, allfiles = m
    rel = os.path.normpath(os.path.relpath(path, root))
    if rel not in allfiles:
        unres["file_not_in_model"] += 1; continue
    resolved += 1; res_lang[lang] += 1
    hit = False
    for s in files.get(rel, []):
        name = s["name"].split(".")[-1]
        if re.search(DECL + r"\s+(?:\([^)]*\)\s*)?" + re.escape(name) + r"\b", text) and applicable(s, rel, refs):
            hit = True; break
    if hit:
        app[lang] += 1; sessions_app.add(sid)

T, A = sum(tot.values()), sum(app.values())
print("transcripts_dir_files=%d" % len(glob.glob(os.path.join(TDIR, "*", "*.jsonl"))))
print("total_edits(go/ts/js/rust)=%d  sessions_with_such_edits=%d  repos_seen=%d  models_built=%d"
      % (T, len(sessions_all), len({v for v in repo_cache.values() if v}), sum(1 for v in model_cache.values() if v)))
print("resolved_edits(denominator for ratio)=%d  unresolved=%s" % (resolved, dict(unres)))
print("applicable_edits=%d  ratio_of_resolved=%.4f  ratio_of_total=%.4f  sessions_with_applicable=%d"
      % (A, A / resolved if resolved else 0, A / T if T else 0, len(sessions_app)))
print("by_language total=%s resolved=%s applicable=%s" % (dict(tot), dict(res_lang), dict(app)))
nr = resolved - res_lang["rust"]
print("NOTE: the model has call edges for Go/TS/JS only (Rust has none), so Rust edits cannot be applicable;"
      " non-Rust resolved=%d applicable=%d ratio=%.4f" % (nr, A, A / nr if nr else 0))
PY
