#!/usr/bin/env python3
"""Offline evaluation: does history-free vocabulary similarity predict where a Go func belongs?

Protocol and kill criteria are pre-registered in docs/similarity-placement-eval.md.
Reuses the co-change run's labelled moves and stable symbols (JSON from scripts/cochange-eval.py).

  python3 -I scripts/similarity-eval.py --moves MOVES.json --stable STABLE.json --out DIR \
      squad=<repo> terraform=<gitdir> nomad=<gitdir> helm=<gitdir>
"""
import argparse, json, math, random, re, subprocess, sys
from collections import Counter, defaultdict

MS = [0.0, 0.05, 0.10, 0.15, 0.20, 0.30]
BIG_COMMIT = "72b7aff5"
GEN_PATH = re.compile(r"(zz_generated|\.pb\.go$|_gen\.go$|generated|/vendor/|^vendor/|third_party|testdata|\.pb\.gw\.go$)")
FUNC_RE = re.compile(r"^func\s*(?:\(\s*\w*\s*\*?\s*(\w+)(?:\[[^\]]*\])?\s*\)\s*)?(\w+)")
STRIP_RE = re.compile(r"//[^\n]*|/\*.*?\*/|\"(?:\\.|[^\"\\\n])*\"|`[^`]*`|'(?:\\.|[^'\\\n])*'", re.S)
IDENT_RE = re.compile(r"[A-Za-z_]\w*")
SUB_RE = re.compile(r"[A-Z]+(?=[A-Z][a-z])|[A-Z]?[a-z]+|[A-Z]+")
IMPORT_BLOCK = re.compile(r"^import\s*\((.*?)^\)", re.S | re.M)
IMPORT_LINE = re.compile(r'^\s*(?:import\s+)?(?:([\w.]+)\s+)?"([^"]+)"', re.M)
STOP = set("""break default func interface select case defer go map struct chan else goto package switch
const fallthrough if range type continue for import return var bool byte complex64 complex128 error float32
float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr true false iota nil
append cap close complex copy delete imag len make new panic print println real recover any""".split())


def git(repo, *args, inp=None):
    r = subprocess.run(["git", "-C", repo, *args], capture_output=True, errors="replace", text=True, input=inp)
    if r.returncode:
        raise RuntimeError(f"git {args}: {r.stderr[:200]}")
    return r.stdout


def subtokens(ident):
    out = []
    for part in ident.split("_"):
        for t in SUB_RE.findall(part):
            t = t.lower()
            if len(t) >= 2:
                out.append(t)
    return out


def blank_keep_nl(m):
    s = m.group(0)
    return "\n" * s.count("\n")


def strip_src(text):
    return STRIP_RE.sub(blank_keep_nl, text)


def raw_idents(stripped):
    return [i for i in IDENT_RE.findall(stripped) if i not in STOP]


def tokcount(idents):
    c = Counter()
    for i in idents:
        for t in subtokens(i):
            c[t] += 1
    return c


def import_tokens(text):
    names = []
    for blk in IMPORT_BLOCK.findall(text):
        names += IMPORT_LINE.findall(blk)
    for m in re.finditer(r'^import\s+(?:([\w.]+)\s+)?"([^"]+)"', text, re.M):
        names.append((m.group(1) or "", m.group(2)))
    out = []
    for alias, path in names:
        last = path.rstrip("/").split("/")[-1]
        if re.fullmatch(r"v\d+", last) and "/" in path:
            last = path.rstrip("/").split("/")[-2]
        out.append(alias if alias and alias not in ("_", ".") else last.replace("-", "_").replace(".", "_"))
    return out


def find_spans(stripped):
    """{key: (start_line, end_line)} for top-level funcs; first occurrence wins."""
    lines = stripped.split("\n")
    spans, i = {}, 0
    while i < len(lines):
        ln = lines[i]
        if ln.startswith("func "):
            m = FUNC_RE.match(ln)
            key = ((m.group(1) + ".") if m and m.group(1) else "") + m.group(2) if m else None
            j = i
            if not (ln.rstrip().endswith("}") and "{" in ln):
                j = i + 1
                while j < len(lines) and lines[j].rstrip() != "}":
                    j += 1
            if key and key not in spans:
                spans[key] = (i, min(j, len(lines) - 1))
            i = j + 1
        else:
            i += 1
    return spans


class Repo:
    def __init__(self, name, path):
        self.name, self.path = name, path
        self.cache = {}  # blob sha -> info or None (ineligible by content)
        self.trees = {}

    def tree(self, commit):
        if commit in self.trees:
            return self.trees[commit]
        out = git(self.path, "ls-tree", "-r", "-l", commit)
        ents = {}
        for ln in out.split("\n"):
            if not ln:
                continue
            meta, p = ln.split("\t", 1)
            _, _, sha, size = meta.split()
            if p.endswith(".go") and not p.endswith("_test.go") and not GEN_PATH.search(p):
                ents[p] = (sha, int(size) if size != "-" else 0)
        need = sorted({s for s, _ in ents.values() if s not in self.cache})
        if need:
            r = subprocess.run(["git", "-C", self.path, "cat-file", "--batch"], input="\n".join(need).encode() + b"\n",
                               capture_output=True)
            buf, pos = r.stdout, 0
            for sha in need:
                nl = buf.index(b"\n", pos)
                hdr = buf[pos:nl].split()
                n = int(hdr[2])
                body = buf[nl + 1:nl + 1 + n].decode("utf-8", "replace")
                pos = nl + 1 + n + 1
                head = "\n".join(body.split("\n", 20)[:20])
                if "Code generated" in head and "DO NOT EDIT" in head:
                    self.cache[sha] = None
                    continue
                st = strip_src(body)
                ids = raw_idents(st)
                tc = tokcount(ids)
                for t in tokcount(import_tokens(body)).items():
                    tc[t[0]] += t[1]
                self.cache[sha] = {"tc": tc, "ids": set(ids), "st": st}
        files = {p: (sha, size) for p, (sha, size) in ents.items() if self.cache[sha] is not None}
        T = TreeIndex(self, files)
        self.trees[commit] = T
        if len(self.trees) > 6:
            self.trees.pop(next(iter(self.trees)))
        return T

    def renames(self, parent, commit):
        out = git(self.path, "diff", "-M", "--name-status", parent, commit)
        m = {}
        for ln in out.split("\n"):
            f = ln.split("\t")
            if f and f[0].startswith("R") and len(f) == 3:
                m[f[2]] = f[1]
        return m


class TreeIndex:
    def __init__(self, repo, files):
        self.repo, self.files = repo, files
        self.paths = sorted(files)
        self.idx = {p: i for i, p in enumerate(self.paths)}
        N = len(self.paths)
        df = Counter()
        for p in self.paths:
            df.update(repo.cache[files[p][0]]["tc"].keys())
        self.idf = {t: math.log((N + 1) / (d + 1)) + 1 for t, d in df.items()}
        self.postings = defaultdict(list)
        self.norm = []
        for i, p in enumerate(self.paths):
            tc = repo.cache[files[p][0]]["tc"]
            ss = 0.0
            for t, c in tc.items():
                w = (1 + math.log(c)) * self.idf[t]
                ss += w * w
                self.postings[t].append((i, w))
            self.norm.append(math.sqrt(ss))
        self.bydir = defaultdict(list)
        for p in self.paths:
            self.bydir[p.rsplit("/", 1)[0] if "/" in p else ""].append(p)

    def info(self, p):
        return self.repo.cache[self.files[p][0]]

    def vec(self, tc):
        return {t: (1 + math.log(c)) * self.idf.get(t, 0.0) for t, c in tc.items() if c > 0 and t in self.idf}

    def sims(self, svec):
        """cosine of svec against every file."""
        sn = math.sqrt(sum(w * w for w in svec.values())) or 1.0
        acc = defaultdict(float)
        for t, sw in svec.items():
            for i, w in self.postings.get(t, ()):
                acc[i] += sw * w
        return {self.paths[i]: v / (sn * self.norm[i]) for i, v in acc.items() if self.norm[i]}, sn

    def sim_fprime(self, F, stc, svec, sn):
        ftc = self.info(F)["tc"]
        ctc = Counter({t: c - stc.get(t, 0) for t, c in ftc.items() if c - stc.get(t, 0) > 0})
        cv = self.vec(ctc)
        cn = math.sqrt(sum(w * w for w in cv.values()))
        if not cn:
            return 0.0
        return sum(w * cv.get(t, 0.0) for t, w in svec.items()) / (sn * cn)


def symbol_bag(T, F, key):
    st = T.info(F)["st"]
    sp = find_spans(st).get(key)
    if not sp:
        return None
    seg = "\n".join(st.split("\n")[sp[0]:sp[1] + 1])
    ids = raw_idents(seg)
    stc = tokcount(ids)
    sbag = Counter(stc)
    name = key.split(".")[-1]
    for t in subtokens(name):
        sbag[t] += 2  # name tokens count 3x in total
    return stc, sbag, set(ids)


def predict(T, F, key):
    r = symbol_bag(T, F, key)
    if r is None:
        return {"status": "no_span"}
    stc, sbag, sids = r
    svec = T.vec(sbag)
    if not svec:
        return {"status": "empty_symbol"}
    sims, sn = T.sims(svec)
    fp = T.sim_fprime(F, stc, svec, sn)
    out = {"status": "ok", "simF": fp, "nfiles": len(T.paths)}
    pkgdir = F.rsplit("/", 1)[0] if "/" in F else ""
    pkg = [p for p in T.bydir[pkgdir] if p != F]
    for name, cands in (("pkg", pkg), ("repo", [p for p in T.paths if p != F])):
        ranked = sorted(cands, key=lambda p: (-sims.get(p, 0.0), p))[:3]
        out["v_" + name] = {
            "n": len(cands),
            "top": [(p, sims.get(p, 0.0)) for p in ranked],
            "rank_of": None,
        }
        if name == "pkg":
            b1 = sorted(cands, key=lambda p: (-len(sids & T.info(p)["ids"]), p))[:3]
            b2 = sorted(cands, key=lambda p: (-T.files[p][1], p))[:3]
            out["v_pkg"]["b1"], out["v_pkg"]["b2"] = b1, b2
            out["v_pkg"]["all"] = {p: sims.get(p, 0.0) for p in cands}
        else:
            out["v_repo"]["sims_of"] = None
    out["_sims"] = sims
    return out


def clopper_pearson_upper(k, n, alpha=0.05):
    if k >= n:
        return 1.0
    def cdf(p):
        return sum(math.exp(math.lgamma(n + 1) - math.lgamma(i + 1) - math.lgamma(n - i + 1)
                            + (i * math.log(p) if i else 0) + ((n - i) * math.log(1 - p) if n - i else 0))
                   for i in range(k + 1))
    lo, hi = 0.0, 1.0
    for _ in range(80):
        mid = (lo + hi) / 2
        if cdf(mid) > alpha:
            lo = mid
        else:
            hi = mid
    return hi


def margin(rec, var):
    top = rec["v_" + var]["top"]
    return (top[0][1] - rec["simF"]) if top and top[0][1] > 0 else None


def flagged(rec, var, M):
    mg = margin(rec, var)
    return mg is not None and mg >= M - 1e-12


def scorable(rec, var):
    if rec["status"] != "ok" or not rec["G_exists"]:
        return False
    return var == "repo" or bool(rec["G_same_pkg"])


def rate(k, n):
    return f"{k}/{n} = {100.0 * k / n:.1f}%" if n else f"{k}/0"


def report(out):
    mv = json.load(open(f"{out}/moves_sim.json"))
    st = json.load(open(f"{out}/stable_sim.json"))
    sets = {"150": mv, "55": [r for r in mv if r["commit"] != BIG_COMMIT]}
    cnt = Counter(r["commit"] for r in mv)
    sets["isolated"] = [r for r in mv if cnt[r["commit"]] == 1]
    L = []
    for sn, rs in sets.items():
        L.append(f"## set {sn}: {len(rs)} moves, {len({r['commit'] for r in rs})} commits")
        L.append(f"G NEW at move commit (G_exists False): {sum(1 for r in rs if not r['G_exists'])}; "
                 f"G exists but other package: {sum(1 for r in rs if r['G_exists'] and not r['G_same_pkg'])}")
        for var in ("pkg", "repo"):
            sc = [r for r in rs if scorable(r, var)]
            chance = sum(1.0 / r["v_" + var]["n"] for r in sc) / max(1, len(sc))
            L.append(f"[{var}] scorable {rate(len(sc), len(rs))}; chance top-1 {100 * chance:.1f}%")
            rk = "G_rank_" + var
            t1 = sum(1 for r in sc if r[rk] == 1)
            t3 = sum(1 for r in sc if r[rk] <= 3)
            L.append(f"  ranking only (no margin): top1 {rate(t1, len(sc))} top3 {rate(t3, len(sc))}")
            if var == "pkg":
                for b in ("b1", "b2"):
                    b1 = sum(1 for r in sc if r["v_pkg"][b][0] == r["G"])
                    b3 = sum(1 for r in sc if r["G"] in r["v_pkg"][b][:3])
                    L.append(f"  baseline {b}: top1 {rate(b1, len(sc))} top3 {rate(b3, len(sc))}")
            for M in MS:
                f1 = [r for r in sc if flagged(r, var, M) and r[rk] == 1]
                f3 = [r for r in sc if flagged(r, var, M) and r[rk] <= 3]
                nf = sum(1 for r in sc if flagged(r, var, M))
                bycommit = defaultdict(list)
                for r in rs:
                    bycommit[r["commit"]].append(r)
                macro = sum(sum(1 for r in g if scorable(r, var) and flagged(r, var, M) and r[rk] == 1) / len(g)
                            for g in bycommit.values()) / len(bycommit)
                L.append(f"  M={M:.2f}: flagged {rate(nf, len(sc))}; top1 flagged-correct {rate(len(f1), len(sc))} "
                         f"(of all {rate(len(f1), len(rs))}); top3 {rate(len(f3), len(sc))}; macro/commit {100 * macro:.1f}%")
    L.append("## stable symbols (300)")
    for var in ("pkg", "repo"):
        ok = [r for r in st if r["status"] == "ok" and r["v_" + var]["n"] > 0]
        L.append(f"[{var}] with candidates: {len(ok)}")
        for M in MS:
            fl = [r for r in ok if flagged(r, var, M)]
            ub = clopper_pearson_upper(len(fl), len(st))
            big = sum(1 for r in fl if r["v_" + var].get("top_in_largest_decile"))
            L.append(f"  M={M:.2f}: flags {len(fl)}/{len(st)} = {100 * len(fl) / len(st):.1f}/100 symbols, "
                     f"UB95 {100 * ub:.1f}%, per 50 edits {50 * len(fl) / len(st):.1f}; "
                     f"dest in largest decile {big}/{len(fl)}")
    return "\n".join(L)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--moves")
    ap.add_argument("--stable")
    ap.add_argument("--out", required=True)
    ap.add_argument("--report", action="store_true", help="print metrics from an existing --out run")
    ap.add_argument("repos", nargs="*")
    a = ap.parse_args()
    if a.report:
        print(report(a.out))
        return
    repos = {n: Repo(n, p) for n, p in (r.split("=", 1) for r in a.repos)}
    moves = json.load(open(a.moves))
    stable = json.load(open(a.stable))

    # ---- moves
    byparent = defaultdict(list)
    for i, m in enumerate(moves):
        byparent[(m["repo"], m["commit"], m["parent"])].append(i)
    res_moves = [None] * len(moves)
    for (rn, commit, parent), ids in byparent.items():
        R = repos[rn]
        T = R.tree(parent)
        ren = R.renames(parent, commit)
        for i in ids:
            m = moves[i]
            F = ren.get(m["F"], m["F"])
            G = ren.get(m["G"], m["G"])
            rec = {"i": i, "repo": rn, "commit": commit[:8], "key": m["key"], "F": F, "G": G,
                   "G_new_flag": m["G_new"], "G_exists": G in T.files, "F_exists": F in T.files}
            if F not in T.files:
                rec["status"] = "F_missing"
            else:
                p = predict(T, F, m["key"])
                rec.update({k: v for k, v in p.items() if k != "_sims"})
                if p["status"] == "ok":
                    sims = p["_sims"]
                    rec["G_sim"] = sims.get(G, 0.0) if G in T.files else None
                    rec["G_same_pkg"] = (G.rsplit("/", 1)[0] if "/" in G else "") == (F.rsplit("/", 1)[0] if "/" in F else "")
                    # rank of G among repo / pkg candidates (1-based), no margin
                    if G in T.files:
                        gs = sims.get(G, 0.0)
                        before = lambda p2: (-sims.get(p2, 0.0), p2) < (-gs, G)
                        rec["G_rank_repo"] = 1 + sum(1 for p2 in T.paths if p2 != F and before(p2))
                        if rec["G_same_pkg"]:
                            allp = rec["v_pkg"]["all"]
                            rec["G_rank_pkg"] = 1 + sum(1 for p2, v in allp.items() if v > gs or (v == gs and p2 < G))
                    rec["repo_size_rank_of_top"] = None
                    # size bias: is the top-1 candidate the largest candidate?
                    for var in ("pkg", "repo"):
                        cands = rec["v_" + var]
                        if cands["top"]:
                            top = cands["top"][0][0]
                            pool = [p2 for p2 in (T.bydir[F.rsplit("/", 1)[0] if "/" in F else ""] if var == "pkg" else T.paths) if p2 != F]
                            big = sorted(pool, key=lambda p2: -T.files[p2][1])[:max(1, len(pool) // 10)]
                            cands["top_in_largest_decile"] = top in big
                    rec["v_pkg"].pop("all", None)
            res_moves[i] = rec
    json.dump(res_moves, open(f"{a.out}/moves_sim.json", "w"), indent=1)

    # ---- stable
    res_st = []
    bytree = defaultdict(list)
    for s in stable:
        bytree[(s["repo"], s["t0"])].append(s)
    for (rn, t0), ss in bytree.items():
        T = repos[rn].tree(t0)
        for s in ss:
            rec = {"repo": rn, "t0": t0, "F": s["F"], "key": s["key"]}
            if s["F"] not in T.files:
                rec["status"] = "F_missing"
            else:
                p = predict(T, s["F"], s["key"])
                rec.update({k: v for k, v in p.items() if k != "_sims"})
                if p["status"] == "ok":
                    for var in ("pkg", "repo"):
                        cands = rec["v_" + var]
                        if cands["top"]:
                            top = cands["top"][0][0]
                            F = s["F"]
                            pool = [p2 for p2 in (T.bydir[F.rsplit("/", 1)[0] if "/" in F else ""] if var == "pkg" else T.paths) if p2 != F]
                            big = sorted(pool, key=lambda p2: -T.files[p2][1])[:max(1, len(pool) // 10)]
                            cands["top_in_largest_decile"] = top in big
                    rec["v_pkg"].pop("all", None)
            res_st.append(rec)
    json.dump(res_st, open(f"{a.out}/stable_sim.json", "w"), indent=1)
    print("wrote", a.out)


if __name__ == "__main__":
    main()
