#!/usr/bin/env python3
"""Offline evaluation: does git co-change coupling predict where a Go function belongs?

Protocol and kill criteria are pre-registered in docs/cochange-placement-eval.md.
Run with `python3 -I scripts/cochange-eval.py --out DIR NAME=GITDIR ...` (GITDIR is a
git dir or repo with full history since 2024-01-01; no checkout needed).
"""
import argparse, difflib, hashlib, json, math, random, re, subprocess, sys
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor

WINDOW_SINCE = "2024-01-01"
MINE_SINCE = "2025-01-01"
T0 = "2025-12-22"
MASS = 30
MIN_HIST = 3
BODY_RATIO = 0.6
TAUS = [0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9]
TAU0 = 0.5
SEED = 20261222
N_STABLE = 300

FUNC_RE = re.compile(r"^func\s*(?:\(\s*\w*\s*\*?\s*(\w+)(?:\[[^\]]*\])?\s*\)\s*)?(\w+)")
GEN_PATH = re.compile(r"(zz_generated|\.pb\.go$|_gen\.go$|generated|/vendor/|^vendor/|third_party|testdata|\.pb\.gw\.go$)")


def git(repo, *args, check=True):
    r = subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True, errors="replace")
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


def numstat_table(repo):
    tbl, subj, ct = {}, {}, {}
    cur = None
    out = git(repo, "log", "--no-merges", f"--since={WINDOW_SINCE}", "--numstat", "--no-renames",
              "--format=@@C@@%H%x09%ct%x09%s")
    for ln in out.split("\n"):
        if ln.startswith("@@C@@"):
            h, t, s = ln[5:].split("\t", 2)
            cur = h
            tbl[h] = {}
            subj[h] = s
            ct[h] = int(t)
        elif ln and cur:
            a, d, p = ln.split("\t", 2)
            tbl[cur][p] = (int(a) if a != "-" else 0) + (int(d) if d != "-" else 0)
    return tbl, subj, ct


def mine_moves(repo, tbl, subj, stats):
    out = git(repo, "log", "--no-merges", f"--since={MINE_SINCE}", "-p", "-M", "-U0", "--format=@@C@@%H %P",
              "--", "*.go")
    commits = []  # (hash, parent, files{path:{removed,added,new,deleted}})
    cur = None
    path = None
    inhunk = False
    for ln in out.split("\n"):
        if ln.startswith("@@C@@"):
            parts = ln[5:].split()
            cur = {"h": parts[0], "p": parts[1] if len(parts) > 1 else None, "files": {}}
            commits.append(cur)
            path = None
        elif ln.startswith("diff --git "):
            m = re.match(r"diff --git a/(.*) b/(.*)$", ln)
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
                        blocks.append(blk); blk = []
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
                    r = difflib.SequenceMatcher(None, rb, ab).quick_ratio() >= BODY_RATIO and \
                        difflib.SequenceMatcher(None, rb, ab).ratio()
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
                stats["excl_F_deleted"] += 1; continue
            if g["new"] and pair_ct[(m["F"], m["G"])] >= 3:
                stats["excl_split_new_G"] += 1; continue
            if c["p"]:
                nF = git(repo, "show", f"{c['p']}:{m['F']}", check=False).count("\nfunc ")
                if nF and pair_ct[(m["F"], m["G"])] / nF > 0.5:
                    stats["excl_split_majority"] += 1; continue
            bh = (m["key"], hashlib.sha1(norm(m["body"]).encode()).hexdigest())
            if bh in seen_hash:
                stats["excl_duplicate"] += 1; continue
            seen_hash.add(bh)
            m["G_new"] = g["new"]
            m["same_dir"] = m["F"].rsplit("/", 1)[0] == m["G"].rsplit("/", 1)[0] if "/" in m["F"] and "/" in m["G"] else m["F"].count("/") == m["G"].count("/") == 0
            del m["body"]
            moves.append(m)
    return moves


def span_of(repo, rev, path, key):
    src = git(repo, "show", f"{rev}:{path}", check=False).split("\n")
    for i, ln in enumerate(src):
        if ln.startswith("func ") and func_key(ln) == key:
            if ln.rstrip().endswith("}") and "{" in ln:
                return i + 1, i + 1
            for j in range(i + 1, len(src)):
                if src[j].rstrip() == "}":
                    return i + 1, j + 1
    return None


class Repo:
    def __init__(self, name, path):
        self.name, self.path = name, path
        self.tbl, self.subj, self.ct = numstat_table(path)
        self._files = {}

    def files_at(self, rev):
        if rev not in self._files:
            self._files[rev] = {p for p in git(self.path, "ls-tree", "-r", "--name-only", rev).split("\n") if is_candidate_path(p)}
        return self._files[rev]

    def hist(self, rev, F, key):
        """Commits (strictly <= rev, rev given as parent) touching the symbol's span; None if unlocatable."""
        sp = span_of(self.path, rev, F, key)
        if not sp:
            return None
        out = git(self.path, "log", "--no-merges", f"--since={WINDOW_SINCE}", f"-L{sp[0]},{sp[1]}:{F}",
                  "--format=@@C@@%H", rev, check=False)
        res, cur = {}, None
        for ln in out.split("\n"):
            if ln.startswith("@@C@@"):
                cur = ln[5:]
                res[cur] = 0
            elif cur and ln[:1] in "+-" and not ln.startswith(("+++", "---")):
                res[cur] += 1
        return res

    def score(self, rev, F, key):
        """Return None if abstain, else (ranked [(file, score)], n_hist)."""
        h = self.hist(rev, F, key)
        if h is None:
            return None, 0, "no_span"
        hs = [c for c in h if len(self.tbl.get(c, {})) <= MASS]
        if len(hs) < MIN_HIST:
            return None, len(hs), "short_history"
        exist = self.files_at(rev)
        co = Counter()
        other = 0
        for c in hs:
            files = self.tbl.get(c, {})
            if files.get(F, 0) > h[c]:
                other += 1
            for p in files:
                if p != F and p in exist:
                    co[p] += 1
        n = len(hs)
        so = other / n
        ranked = sorted(((p, k / n - so) for p, k in co.items()), key=lambda t: (-t[1], t[0]))
        return ranked, n, "ok"

    def baseline(self, rev, F):
        out = git(self.path, "log", "--no-merges", f"--since={WINDOW_SINCE}", "--format=%H", rev, "--", F).split()
        hs = [c for c in out if len(self.tbl.get(c, {})) <= MASS]
        if len(hs) < MIN_HIST:
            return None
        exist = self.files_at(rev)
        co = Counter(p for c in hs for p in self.tbl.get(c, {}) if p != F and p in exist)
        return sorted(((p, k / len(hs)) for p, k in co.items()), key=lambda t: (-t[1], t[0]))


def cp_upper(k, n, alpha=0.05):
    """One-sided (1-alpha) Clopper-Pearson upper bound by bisection."""
    if n == 0:
        return 1.0
    if k >= n:
        return 1.0
    lo, hi = 0.0, 1.0
    for _ in range(60):
        mid = (lo + hi) / 2
        cdf = sum(math.comb(n, i) * mid**i * (1 - mid) ** (n - i) for i in range(k + 1))
        if cdf > alpha:
            lo = mid
        else:
            hi = mid
    return hi


def stable_symbols(repo):
    t0 = git(repo.path, "rev-list", "-1", f"--before={T0}", "HEAD").strip()
    head_gen = set(git(repo.path, "grep", "-l", "Code generated", "HEAD", "--", "*.go", check=False).replace("HEAD:", "").split("\n"))
    def funcs(rev):
        d = defaultdict(list)
        for ln in git(repo.path, "grep", "-n", "^func ", rev, "--", "*.go", check=False).split("\n"):
            m = re.match(r"^[^:]+:(.+?):(\d+):(func .*)$", ln)
            if not m:
                continue
            p = m.group(1)
            if not is_candidate_path(p) or p in head_gen:
                continue
            k = func_key(m.group(3))
            if k:
                d[(p, k)].append(1)
        return {k for k, v in d.items() if len(v) == 1}
    return t0, funcs(t0) & funcs("HEAD")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--min-hist", type=int, default=3, help="exploratory only; the pre-registered value is 3")
    ap.add_argument("repos", nargs="+")
    a = ap.parse_args()
    global MIN_HIST
    MIN_HIST = a.min_hist
    import os
    os.makedirs(a.out, exist_ok=True)
    res = {"repos": {}}
    all_moves, repos = [], {}
    for spec in a.repos:
        name, path = spec.split("=", 1)
        r = Repo(name, path)
        repos[name] = r
        stats = Counter()
        mv = mine_moves(path, r.tbl, r.subj, stats)
        for m in mv:
            m["repo"] = name
        res["repos"][name] = {"mining": dict(stats), "labelled": len(mv),
                              "same_dir": sum(m["same_dir"] for m in mv)}
        all_moves += mv
        print(name, dict(stats), "labelled", len(mv), file=sys.stderr)
    json.dump(all_moves, open(f"{a.out}/moves.json", "w"), indent=1)
    res["labelled_total"] = len(all_moves)

    def eval_move(m):
        r = repos[m["repo"]]
        if not m["parent"]:
            return {**m, "status": "no_parent"}
        ranked, n, st = r.score(m["parent"], m["F"], m["key"])
        base = r.baseline(m["parent"], m["F"])
        top = [p for p, _ in (ranked or [])]
        return {**m, "status": st, "n_hist": n, "G_exists": m["G"] in r.files_at(m["parent"]),
                "ranked": (ranked or [])[:5],
                "base_top": [p for p, _ in (base or [])][:3], "base_ok": base is not None,
                "top1": top[:1] == [m["G"]] if ranked else False,
                "in3": m["G"] in top[:3]}

    with ThreadPoolExecutor(8) as ex:
        ev = list(ex.map(eval_move, all_moves))
    json.dump(ev, open(f"{a.out}/moves_eval.json", "w"), indent=1)

    # stable sample
    rng = random.Random(SEED)
    per = N_STABLE // len(repos)
    stable = []
    sym_total = 0
    for name, r in repos.items():
        t0, syms = stable_symbols(r)
        sym_total += len(syms)
        res["repos"][name]["stable_pool"] = len(syms)
        pick = rng.sample(sorted(syms), min(per, len(syms)))
        stable += [{"repo": name, "t0": t0, "F": p, "key": k} for p, k in pick]

    def eval_stable(s):
        r = repos[s["repo"]]
        ranked, n, st = r.score(s["t0"], s["F"], s["key"])
        return {**s, "status": st, "n_hist": n, "ranked": (ranked or [])[:5]}

    with ThreadPoolExecutor(8) as ex:
        sv = list(ex.map(eval_stable, stable))
    json.dump(sv, open(f"{a.out}/stable_eval.json", "w"), indent=1)

    # metrics
    N = len(ev)
    res["n_moves"] = N
    res["ceiling"] = {"G_exists_at_parent": sum(1 for e in ev if e.get("G_exists")),
                      "scorable": sum(1 for e in ev if e["status"] == "ok"),
                      "base_scorable": sum(1 for e in ev if e.get("base_ok")),
                      "G_in_cochange_set": sum(1 for e in ev if e.get("ranked") is not None and any(p == e["G"] for p, _ in e.get("ranked", [])))}
    res["baseline"] = {"top1": sum(1 for e in ev if e.get("base_top", [None])[:1] == [e["G"]]),
                       "top3": sum(1 for e in ev if e["G"] in e.get("base_top", []))}
    nS = len(sv)
    # implied PPV base rate: moves per symbol-year
    yrs = (365 * 2 - 0) / 365.0  # mining window ~ 2025-01-01..2026-12 (approx; see doc)
    res["sweep"] = []
    for tau in TAUS:
        t1 = sum(1 for e in ev if e["status"] == "ok" and e["ranked"] and e["ranked"][0][1] >= tau and e["ranked"][0][0] == e["G"])
        t3 = sum(1 for e in ev if e["status"] == "ok" and e["ranked"] and e["ranked"][0][1] >= tau and e["G"] in [p for p, _ in e["ranked"][:3]])
        flagged_moves = sum(1 for e in ev if e["status"] == "ok" and e["ranked"] and e["ranked"][0][1] >= tau)
        fl = sum(1 for s in sv if s["status"] == "ok" and s["ranked"] and s["ranked"][0][1] >= tau)
        res["sweep"].append({"tau": tau, "recall_top1": t1 / N if N else 0, "top1": t1, "recall_top3": t3 / N if N else 0,
                             "moves_flagged": flagged_moves, "stable_flagged": fl, "stable_n": nS,
                             "flag_rate": fl / nS if nS else 0, "flag_ub95": cp_upper(fl, nS),
                             "false_advisories_per_50": 50 * fl / nS if nS else 0,
                             "precision_among_flagged_moves": (t1 / flagged_moves) if flagged_moves else None})
    res["stable_scorable"] = sum(1 for s in sv if s["status"] == "ok")
    res["stable_status"] = dict(Counter(s["status"] for s in sv))
    res["moves_status"] = dict(Counter(e["status"] for e in ev))
    res["pool_symbols_total"] = sym_total
    json.dump(res, open(f"{a.out}/summary.json", "w"), indent=1)
    print(json.dumps(res, indent=1))


if __name__ == "__main__":
    main()
