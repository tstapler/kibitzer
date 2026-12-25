#!/usr/bin/env python3
"""Mine real "a Go function moved from file F to file G" events from git history.

Extracted from the co-change placement experiment (scripts/cochange-eval.py on branch
eval/cochange-placement; docs/cochange-placement-eval.md). The moves are ground truth for
*refactoring that people actually did*, usable to build backtest cases for `kibitzer refactor go`
or to measure recall of a placement idea (neither use is validated here). They are NOT ground
truth for "this symbol was in the wrong file": in the experiment, one reviewer read 24 moves
(commit subjects and paths only, not diffs) and judged 4 (about 17%, a 95% interval of roughly
5-37%) to be genuine placement corrections; the rest were feature-driven, file splits or platform
splits. That sample was drawn under the experiment's filters, which this script reproduces.

Limitation: a path that git still quotes (a `"` or tab in the name) is skipped, not mined.

A move: in one non-merge commit, a top-level `func` is removed from non-test file F and a func
with the same key (`Recv.Name` or `Name`) is added to a different file G with a body
similarity (difflib ratio) of at least 0.6. Excluded and counted: commits touching more than 30
files, `Revert` commits, F deleted, G newly created with at least 3 symbols moving into it (a
split), more than half of F's funcs moving to the same G, generated/vendor/testdata paths, and
duplicate (key, normalised body) pairs from backports.

Usage: python3 -I scripts/mine-go-moves.py [--since 2025-01-01] [--out moves.jsonl] REPO...
(REPO is a git dir or checkout with history; no checkout needed.) One JSON object per move.
"""
import argparse
import difflib
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
from collections import Counter

MINE_SINCE = "2025-01-01"
MASS = 30
BODY_RATIO = 0.6

FUNC_RE = re.compile(r"^func\s*(?:\(\s*\w*\s*\*?\s*(\w+)(?:\[[^\]]*\])?\s*\)\s*)?(\w+)")
GEN_PATH = re.compile(r"(zz_generated|\.pb\.go$|_gen\.go$|generated|/vendor/|^vendor/|third_party|testdata|\.pb\.gw\.go$)")


def _git_cmd(repo, args):
    # Hardened for untrusted repos: no fsmonitor, no system config, unquoted non-ASCII paths.
    return ["git", "-C", repo, "-c", "core.fsmonitor=false", "-c", "core.quotepath=off",
            "-c", "diff.noprefix=false", "-c", "diff.mnemonicPrefix=false", *args]


def git_lines(repo, *args):
    """Stream a git command's stdout line by line (a `log -p` of a big repo is not buffered)."""
    env = {**os.environ, "GIT_CONFIG_NOSYSTEM": "1"}
    # stderr goes to a temp file, not a pipe: an unread full pipe would block git.
    with tempfile.TemporaryFile("w+", errors="replace") as err_file:
        proc = subprocess.Popen(_git_cmd(repo, args), stdout=subprocess.PIPE, stderr=err_file,
                                text=True, errors="replace", env=env)
        try:
            yield from (line.rstrip("\n") for line in proc.stdout)
            if proc.wait():
                err_file.seek(0)
                raise RuntimeError(f"git {args}: {err_file.read(300)}")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            proc.stdout.close()


def git(repo, *args, check=True):
    env = {**os.environ, "GIT_CONFIG_NOSYSTEM": "1"}
    r = subprocess.run(_git_cmd(repo, args), capture_output=True, text=True, errors="replace", env=env)
    if check and r.returncode:
        raise RuntimeError(f"git {args}: {r.stderr[:300]}")
    return r.stdout


def is_candidate_path(p):
    return p.endswith(".go") and not p.endswith("_test.go") and not GEN_PATH.search(p)


def func_key(line):
    m = FUNC_RE.match(line)
    if not m:
        return None
    return (m.group(1) + "." if m.group(1) else "") + m.group(2)


def split_funcs(lines):
    """Whole top-level funcs inside a block of removed/added lines: [(key, body)]."""
    out, cur = [], None
    for ln in lines:
        if cur is None:
            if ln.startswith("func "):
                k = func_key(ln)
                if ln.rstrip().endswith("}") and "{" in ln:
                    if k:
                        out.append((k, ln))
                elif k:
                    cur = (k, [ln])
        else:
            cur[1].append(ln)
            if ln.rstrip() == "}":
                out.append((cur[0], "\n".join(cur[1])))
                cur = None
    return out


def norm(body):
    return re.sub(r"\s+", "", body)


def numstat_table(repo, since):
    tbl, subj = {}, {}
    cur = None
    out = git(repo, "log", "--no-merges", f"--since={since}", "--numstat", "--no-renames",
              "--format=@@C@@%H%x09%s")
    for ln in out.split("\n"):
        if ln.startswith("@@C@@"):
            h, s = ln[5:].split("\t", 1)
            cur = h
            tbl[h] = {}
            subj[h] = s
        elif ln and cur:
            a, d, p = ln.split("\t", 2)
            tbl[cur][p] = (int(a) if a != "-" else 0) + (int(d) if d != "-" else 0)
    return tbl, subj


def mine_moves(repo, tbl, subj, stats, since=MINE_SINCE):
    out = git_lines(repo, "log", "--no-merges", f"--since={since}", "-p", "-M", "-U0", "--no-textconv", "--no-ext-diff",
                    "--format=@@C@@%H %P", "--", "*.go")
    commits = []  # (hash, parent, files{path:{removed,added,new,deleted}})
    cur = None
    path = None
    inhunk = False
    for ln in out:
        if ln.startswith("@@C@@"):
            parts = ln[5:].split()
            cur = {"h": parts[0], "p": parts[1] if len(parts) > 1 else None, "files": {}}
            commits.append(cur)
            path = None
        elif ln.startswith("diff --git "):
            # Same path on both sides (the common case) is unambiguous even if it contains " b/";
            # a rename has two different paths, where the split is a best effort.
            m = re.match(r"diff --git a/(.+) b/(\1)$", ln) or re.match(r"diff --git a/(.*) b/(.*)$", ln)
            if not m:  # quoted path: cannot be attributed, ignore its hunks
                path = None
                continue
            path = m.group(2)
            cur["files"][path] = {"rem": [], "add": [], "new": False, "del": False}
            inhunk = False
        elif path is None:
            continue
        elif ln.startswith("new file mode"):
            cur["files"][path]["new"] = True
        elif ln.startswith("deleted file mode"):
            cur["files"][path]["del"] = True
        elif ln.startswith("@@"):
            inhunk = True
            cur["files"][path]["rem"].append(None)  # hunk separator
            cur["files"][path]["add"].append(None)
        elif inhunk and ln.startswith("-"):
            cur["files"][path]["rem"].append(ln[1:])
        elif inhunk and ln.startswith("+"):
            cur["files"][path]["add"].append(ln[1:])
    moves = []
    seen_hash = set()
    for c in commits:
        h = c["h"]
        stats["commits_with_go"] += 1
        if len(tbl.get(h, {})) > MASS:
            stats["excl_mass_commits"] += 1
            continue
        if subj.get(h, "").startswith("Revert"):
            stats["excl_revert_commits"] += 1
            continue
        rem, add = {}, {}
        for p, f in c["files"].items():
            if not is_candidate_path(p):
                continue
            for part, dst in ((f["rem"], rem), (f["add"], add)):
                blocks, blk = [], []
                for l in part:
                    if l is None:
                        blocks.append(blk)
                        blk = []
                    else:
                        blk.append(l)
                blocks.append(blk)
                for b in blocks:
                    for k, body in split_funcs(b):
                        dst.setdefault(k, []).append((p, body))
        cand = []
        for k, rs in rem.items():
            for (fp, rb) in rs:
                best = None
                for (gp, ab) in add.get(k, []):
                    if gp == fp:
                        continue
                    matcher = difflib.SequenceMatcher(None, rb, ab)
                    r = matcher.quick_ratio() >= BODY_RATIO and matcher.ratio()
                    if r and r >= BODY_RATIO and (best is None or r > best[0]):
                        best = (r, gp, ab)
                if best:
                    cand.append({"key": k, "F": fp, "G": best[1], "ratio": round(best[0], 3), "body": rb,
                                 "commit": h, "parent": c["p"], "subject": subj.get(h, "")})
        if not cand:
            continue
        stats["raw_candidates"] += len(cand)
        pair_ct = Counter((m["F"], m["G"]) for m in cand)
        for m in cand:
            f, g = c["files"][m["F"]], c["files"][m["G"]]
            if f["del"]:
                stats["excl_F_deleted"] += 1
                continue
            if g["new"] and pair_ct[(m["F"], m["G"])] >= 3:
                stats["excl_split_new_G"] += 1
                continue
            if c["p"]:
                nF = git(repo, "show", f"{c['p']}:{m['F']}", check=False).count("\nfunc ")
                if nF and pair_ct[(m["F"], m["G"])] / nF > 0.5:
                    stats["excl_split_majority"] += 1
                    continue
            bh = (m["key"], hashlib.sha1(norm(m["body"]).encode()).hexdigest())
            if bh in seen_hash:
                stats["excl_duplicate"] += 1
                continue
            seen_hash.add(bh)
            m["G_new"] = g["new"]
            m["same_dir"] = m["F"].rsplit("/", 1)[0] == m["G"].rsplit("/", 1)[0] if "/" in m["F"] and "/" in m["G"] else m["F"].count("/") == m["G"].count("/") == 0
            del m["body"]
            moves.append(m)
    return moves


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("repos", nargs="+", help="git dir or checkout")
    ap.add_argument("--since", default=MINE_SINCE, help="mine commits since this date (default %(default)s)")
    ap.add_argument("--out", help="write JSON lines here (default stdout)")
    args = ap.parse_args()
    out = open(args.out, "w") if args.out else sys.stdout
    failed = 0
    for repo in args.repos:
        stats = Counter()
        try:
            tbl, subj = numstat_table(repo, args.since)
            moves = mine_moves(repo, tbl, subj, stats, args.since)
        except RuntimeError as error:
            print(f"{repo}: FAILED: {error}", file=sys.stderr)
            failed += 1
            continue
        for m in moves:
            out.write(json.dumps({"repo": repo, **m}, sort_keys=True) + "\n")
        commits = len({m["commit"] for m in moves})
        print(f"{repo}: {len(moves)} moves in {commits} commits; {dict(sorted(stats.items()))}", file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
