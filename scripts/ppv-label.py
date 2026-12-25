#!/usr/bin/env python3
"""Precision (PPV) of a checker on real code, judged by independent labelers (docs/ppv-results.md).

`sample` runs the checker over corpus repos at its default config and draws a seeded sample of
findings per rule, spread over the repos. It writes blinded packets for labelers (rule definition,
message, code excerpt; no verdict, no other labeler's answer) and a key that maps packet ids back to
repo, file and line. `score` reads one or two labelers' answers per rule and reports precision, a
Wilson upper bound (z=1.96) on the false-positive rate (the ship bar is <= 40%, ADR-006) read two
ways, and agreement. Strict counts needs_discussion and labeler disagreement as false; lenient counts
only findings every labeler called false_positive, so it is a floor, not a neutral alternative.

  ppv-label.py sample --repos etcd=~/code/github.com/etcd-io/etcd ... --checker syntax-rules \\
      --glob '*.go' --rules flag-argument,long-function --per-rule 32 --seed 1 --out DIR --bin B
  ppv-label.py score --dir DIR --labelers A B [--json OUT]

A labeler writes DIR/labels-<name>/<rule>.json (protocol v2, see RUBRIC and docs/ppv-results.md):
[{"id": "...", "match": yes | no | cannot_judge, "actionable": yes | no | na, "reason": "..."}].
`match` asks whether the finding is what the rule defines; `actionable` asks, only for matches,
whether a maintainer would want it fixed. The two are reported separately. The v1 form
{"id", "verdict": true_positive | false_positive | needs_discussion} still scores, with the old
(strict, `backtest-triage.py gate`-style) reading.

  ppv-label.py size --p 0.25            # findings needed per rule for a decisive Wilson bound
  ppv-label.py sample ... --gold gold.json --gold-from-triage 3   # seed calibration items
"""
import argparse
import math
import importlib.util
import json
import random
import re
import sys
from collections import defaultdict
from pathlib import Path


def _load(name, filename):
    spec = importlib.util.spec_from_file_location(name, Path(__file__).with_name(filename))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


triage = _load("backtest_triage", "backtest-triage.py")
VERDICTS = triage.VERDICTS
BEFORE, AFTER = 5, 70
MAX_CONTEXT = 400
BAR = 0.40
FUNC_START = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+|export\s+|static\s+)*(?:func|def|fn|function)\b")
CLASSES = ("useful", "low_value", "not_match", "cannot_judge")

RUBRIC = """Answer two separate questions for each finding. Do not run kibitzer; do not read docs/, src/,
any triage records or another labeler's file. The packet gives the whole enclosing function; open the
file under repo_dir if you need callers or surrounding code.

1. match: is the finding what the rule definition says, at the stated threshold?
   yes = the code does what the finding claims (count the construct yourself; do not trust the message).
   no  = it does not (miscounted, wrong construct, generated/unreachable-by-design, rule misread).
   cannot_judge = you lack a specific fact (say which in `reason`); doubt about taste is NOT a reason.
2. actionable (only when match is yes, else write na): would a maintainer of this repo want the
   change the rule suggests, given what the code is for? yes = they would plausibly accept a PR.
   no = the match is real but the code is fine as is (idiomatic, generated, test table, trivial).
   Decide; "reasonable people disagree" is not an answer, pick the likelier one.
Write one line of reason naming the concrete fact that decided it."""


def rule_definition(docs_path, rule):
    """The catalog row for `rule` in docs/syntax-rules.md, or None."""
    for line in Path(docs_path).read_text().splitlines():
        if line.startswith(f"| `{rule}`"):
            cells = [c.strip() for c in re.split(r"(?<!\\)\|", line)[1:-1]]
            return {"rule": rule, "threshold": cells[3] if len(cells) > 3 else "",
                    "description": cells[-1].replace("\\|", "|")}
    return None


def pick(findings, n, seed, rule):
    """n findings spread round-robin over repos; the draw depends only on (seed, rule, finding set)."""
    by_repo = defaultdict(list)
    for f in sorted(findings, key=lambda f: (f["repo"], f["file"], f["line"])):
        by_repo[f["repo"]].append(f)
    rng = random.Random(f"{seed}:{rule}")
    for repo in sorted(by_repo):
        rng.shuffle(by_repo[repo])
    chosen = []
    while len(chosen) < n and any(by_repo.values()):
        for repo in sorted(by_repo):
            if by_repo[repo] and len(chosen) < n:
                chosen.append(by_repo[repo].pop())
    return sorted(chosen, key=lambda f: (f["repo"], f["file"], f["line"]))


def _indent(line):
    return len(line) - len(line.lstrip())


def function_span(text, line):
    """(start, end) 1-based inclusive of the function enclosing `line`, or None.

    Indentation-based, so it needs no parser: the function runs from its `func/def/fn/function`
    line to the last line before the next non-blank line at the same or shallower indent, plus a
    lone closing brace at that indent.
    """
    start = next((k for k in range(min(line, len(text)), max(0, line - MAX_CONTEXT), -1)
                  if FUNC_START.match(text[k - 1])), None)
    if start is None:
        return None
    base = _indent(text[start - 1])
    end = start
    first = text[start - 1].rstrip()
    if "{" in first and first.endswith("}") and first.count("{") == first.count("}"):
        return (start, start) if start >= line else None  # one-line function
    opened = first.endswith(("{", ":"))
    for k in range(start + 1, len(text) + 1):
        row = text[k - 1]
        if not row.strip():
            continue
        if not opened:  # still inside a multi-line signature
            opened = row.rstrip().endswith(("{", ":"))
            end = k
            continue
        if _indent(row) <= base:
            end = k if row.strip() in ("}", ")", "};", "end") else end
            break
        end = k
    return (start, end) if end >= line else None


def excerpt(repo_dir, rel_file, line):
    """Numbered lines of the whole enclosing function (capped at MAX_CONTEXT), else a fixed window.

    Returns (lines, context) where context records what was shown so a labeler and the report can
    tell a complete function from a truncated one.
    """
    text = (Path(repo_dir) / rel_file).read_text(errors="replace").split("\n")
    if line > len(text):
        return [], {"kind": "missing", "start": line, "end": line, "truncated": False}
    span = function_span(text, line)
    if span:
        lo, hi = span
        truncated = hi - lo + 1 > MAX_CONTEXT
        hi = min(hi, lo + MAX_CONTEXT - 1)
        kind = "function"
    else:
        lo, hi, truncated, kind = max(1, line - BEFORE), min(len(text), line + AFTER), True, "window"
    lines = [f"{'>' if k == line else ' '}{k:5} {text[k - 1]}" for k in range(lo, hi + 1)]
    return lines, {"kind": kind, "start": lo, "end": hi, "truncated": truncated}


def wilson_lower(k, n, z=1.96):
    """Lower Wilson bound on a rate k/n."""
    if not n:
        return 0.0
    p, d = k / n, 1 + z * z / n
    centre = p + z * z / (2 * n)
    return max(0.0, (centre - z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n))) / d)


def required_n(rate, bar=BAR, cap=2000):
    """Smallest n at which an observed failure `rate` gives a decisive Wilson verdict against `bar`.

    Decisive means the 95% upper bound is <= bar (rate below the bar) or the lower bound is > bar
    (rate above it). A rate within a hair of the bar needs more than `cap` and returns None.
    """
    for n in range(10, cap + 1):
        k = round(rate * n)
        if (rate <= bar and triage.wilson_upper(k, n) <= bar) or (rate > bar and wilson_lower(k, n) > bar):
            return n
    return None


def load_gold(path):
    """Synthetic gold items: [{rule, file, line, code, message, match, actionable, note}], `code` the
    full function text starting at line `line` of `file`."""
    items = json.loads(Path(path).read_text())
    for g in items:
        for field in ("rule", "file", "line", "code", "message", "match"):
            if field not in g:
                sys.exit(f"{path}: gold item missing {field!r}: {g.get('file')}")
        if g["match"] not in ("yes", "no"):
            sys.exit(f"{path}: gold match must be yes|no")
    return items


def triage_gold(pool, rule, repos, per_verdict):
    """Findings in `pool` that docs/backtest-triage already judged true/false; used as gold on `match`."""
    picks, rest = [], []
    taken = defaultdict(int)
    for f in sorted(pool, key=lambda f: (f["repo"], f["file"], f["line"])):
        rec = triage.load_shard(f["repo"], rule).get((f["file"], f["line"], rule))
        verdict = rec and rec.get("verdict")
        if verdict in ("true_positive", "false_positive") and taken[verdict] < per_verdict:
            taken[verdict] += 1
            picks.append((f, "yes" if verdict == "true_positive" else "no"))
        else:
            rest.append(f)
    return picks, rest


def cmd_sample(args):
    repos = {}
    for item in args.repos:
        slug, _, path = item.partition("=")
        repos[slug] = Path(path).expanduser().resolve()
        if not repos[slug].is_dir():
            sys.exit(f"repo path not found: {path}")
    rules = args.rules.split(",")
    for rule in rules:
        if rule_definition(args.docs, rule) is None:
            sys.exit(f"no catalog row for rule {rule!r} in {args.docs}")
    gold_items = load_gold(args.gold) if args.gold else []
    pool = defaultdict(list)
    for slug, repo_dir in repos.items():
        for f in triage.run_checker(repo_dir, args.checker, args.glob, args.bin):
            if f["rule"] in rules:
                pool[f["rule"]].append({**f, "repo": slug})
    out = Path(args.out)
    (out / "packets").mkdir(parents=True, exist_ok=True)
    (out / "key").mkdir(exist_ok=True)
    links = {}

    def neutral(path):
        """A numbered symlink standing in for a repo path, so a packet does not show whether a finding
        came from a real checkout or a gold fixture."""
        path = Path(path).resolve()
        if path not in links:
            link = out / "src" / f"r{len(links) + 1}"
            link.parent.mkdir(exist_ok=True)
            if link.is_symlink():
                link.unlink()
            link.symlink_to(path)
            links[path] = link
        return links[path]

    for rule in rules:
        definition = rule_definition(args.docs, rule)
        if definition is None:
            sys.exit(f"no catalog row for rule {rule!r} in {args.docs}")
        gold_found, remaining = triage_gold(pool[rule], rule, repos, args.gold_from_triage)
        chosen = pick(remaining, args.per_rule, args.seed, rule)
        entries = [(f, repos[f["repo"]], None) for f in chosen]
        entries += [(f, repos[f["repo"]], {"match": m, "source": "triage"}) for f, m in gold_found]
        gold_repo = out / "src-gold"
        for g in (g for g in gold_items if g["rule"] == rule):
            target = gold_repo / g["file"]
            target.parent.mkdir(parents=True, exist_ok=True)
            pad = (f"package {Path(g['file']).parent.name}\n" + "\n" * (g["line"] - 2)) if g["line"] > 1 else ""
            target.write_text(pad + g["code"].rstrip("\n") + "\n")
            entries.append(({"repo": "gold", "file": g["file"], "line": g["line"], "message": g["message"]},
                            gold_repo, {"match": g["match"], "actionable": g.get("actionable"), "source": "synthetic"}))
        random.Random(f"{args.seed}:{rule}:order").shuffle(entries)
        packets, key = [], {}
        for k, (f, repo_dir, gold) in enumerate(entries, 1):
            pid = f"{rule}-{k:03d}"
            lines, context = excerpt(repo_dir, f["file"], f["line"])
            if not lines:
                print(f"warning: {f['file']}:{f['line']} is past the end of the file; skipped", file=sys.stderr)
                continue
            packets.append({"id": pid, "repo_dir": str(neutral(repo_dir)), "file": f["file"], "line": f["line"],
                            "message": f["message"], "context": context, "code": lines})
            key[pid] = {"repo": f["repo"], "file": f["file"], "line": f["line"],
                        "commit": triage.commit_sha(repo_dir) if gold is None or gold["source"] == "triage" else None}
            if gold:
                key[pid]["gold"] = gold
        if not packets:
            print(f"{rule:24} no findings sampled; no packet written", file=sys.stderr)
            continue
        (out / "packets" / f"{rule}.json").write_text(json.dumps(
            {"rule": rule, "protocol": 2, "instructions": RUBRIC, "definition": definition,
             "available": len(pool[rule]), "findings": packets}, indent=1))
        (out / "key" / f"{rule}.json").write_text(json.dumps(key, indent=1))
        n_gold = sum("gold" in v for v in key.values())
        print(f"{rule:24} wrote {len(packets) - n_gold:3} of {len(pool[rule])} findings "
              f"({len({v['repo'] for v in key.values() if 'gold' not in v})} repos) + {n_gold} gold; "
              f"{sum(p['context']['truncated'] for p in packets)} truncated")


def cmd_size(args):
    print(f"bar {args.bar:.0%}; findings per rule for a decisive 95% Wilson verdict at an observed failure rate:")
    for rate in sorted(set(args.p or (0.10, 0.20, 0.25, 0.30, 0.50, 0.60))):
        n = required_n(rate, args.bar)
        print(f"  {rate:4.0%}  n = {n if n else '> 2000 (too close to the bar)'}")


def kappa(pairs, categories=VERDICTS):
    """Cohen's kappa for two labelers' answers, or None when chance agreement is total."""
    n = len(pairs)
    if not n:
        return None
    observed = sum(a == b for a, b in pairs) / n
    counts_a, counts_b = defaultdict(int), defaultdict(int)
    for a, b in pairs:
        counts_a[a] += 1
        counts_b[b] += 1
    chance = sum(counts_a[v] * counts_b[v] for v in categories) / (n * n)
    return None if chance == 1 else (observed - chance) / (1 - chance)


def label_class(item, path):
    """(class, match, actionable) of one v2 label; exits on a malformed one."""
    match, act = item.get("match"), item.get("actionable", "na")
    if match not in ("yes", "no", "cannot_judge"):
        sys.exit(f"{path}: bad match {match!r} for {item['id']}")
    if match == "cannot_judge":
        if not str(item.get("reason", "")).strip():
            sys.exit(f"{path}: cannot_judge needs a reason naming the missing fact ({item['id']})")
        return "cannot_judge", match, None
    if match == "no":
        return "not_match", match, None
    if act not in ("yes", "no"):
        sys.exit(f"{path}: match=yes needs actionable yes|no for {item['id']}, got {act!r}")
    return ("useful" if act == "yes" else "low_value"), match, act


def load_labels(directory, rule, ids):
    """({id: label}, protocol) where a label is a v1 verdict string or a v2 class."""
    path = directory / f"{rule}.json"
    if not path.exists():
        sys.exit(f"missing labels: {path}")
    labels, versions = {}, set()
    try:
        items = json.loads(path.read_text())
    except json.JSONDecodeError as err:
        sys.exit(f"{path}: not valid JSON ({err})")
    if not isinstance(items, list):
        sys.exit(f"{path}: expected a JSON array of {{id, verdict, reason}}")
    for item in items:
        if not isinstance(item, dict) or "id" not in item:
            sys.exit(f"{path}: every entry needs an id, got {item!r}")
        if item["id"] in labels:
            sys.exit(f"{path}: duplicate id {item['id']}")
        if "match" in item:
            labels[item["id"]] = label_class(item, path)[0]
            versions.add(2)
        else:
            if item.get("verdict") not in VERDICTS:
                sys.exit(f"{path}: bad verdict {item.get('verdict')!r} for {item['id']}")
            labels[item["id"]] = item["verdict"]
            versions.add(1)
    if not versions:
        sys.exit(f"{path}: empty label list")
    if len(versions) != 1:
        sys.exit(f"{path}: mixes v1 verdicts and v2 match/actionable labels")
    if set(labels) != set(ids):
        sys.exit(f"{path}: ids do not match the packet (missing {sorted(set(ids) - set(labels))[:3]}, "
                 f"unknown {sorted(set(labels) - set(ids))[:3]})")
    return labels, versions.pop()


def consensus(verdicts):
    """One verdict from several labelers: unanimous, else needs_discussion."""
    return verdicts[0] if len(set(verdicts)) == 1 else "needs_discussion"


def score_rule(rule, ids, labelers):
    final = {i: consensus([lab[i] for lab in labelers]) for i in ids}
    n = len(ids)
    counts = {v: sum(x == v for x in final.values()) for v in VERDICTS}
    fp = counts["false_positive"] + counts["needs_discussion"]
    unanimous_fp = sum(all(lab[i] == "false_positive" for lab in labelers) for i in ids)
    row = {"rule": rule, "n": n, **counts, "precision": counts["true_positive"] / n if n else None,
           "unanimous_fp": unanimous_fp,
           "fp_upper_lenient": triage.wilson_upper(unanimous_fp, n) if n else None,
           "fp_upper": triage.wilson_upper(fp, n) if n else None,
           "fp_upper_cp": triage.clopper_pearson_upper(fp, n) if n else None,
           "labelers": {}, "kappa": None, "pass": None}
    for k, lab in enumerate(labelers):
        row["labelers"][k] = {v: sum(lab[i] == v for i in ids) for v in VERDICTS}
    if len(labelers) == 2:
        row["kappa"] = kappa([(labelers[0][i], labelers[1][i]) for i in ids])
        row["agree"] = sum(labelers[0][i] == labelers[1][i] for i in ids)
    row["pass"] = bool(n) and n >= 30 and row["fp_upper"] <= BAR
    return row


def axis(sure_fail, disputed, n):
    """Strict/lenient failure bounds for one question. A disputed item (labelers split, or one could
    not judge) is a failure under strict and a non-failure under lenient; the verdict is decisive only
    if both readings agree."""
    if not n:
        return {"fail": 0, "disputed": 0, "strict_upper": 0.0, "lenient_upper": 0.0, "lenient_lower": 0.0,
                "status": "NO_DATA", "n_needed": None}
    strict_k, lenient_k = sure_fail + disputed, sure_fail
    strict_up = triage.wilson_upper(strict_k, n)
    lenient_lo = wilson_lower(lenient_k, n)
    if strict_up <= BAR:
        status = "PASS"
    elif lenient_lo > BAR:
        status = "FAIL"
    else:
        status = "INCONCLUSIVE"
    rate = (strict_k + lenient_k) / 2 / n if n else 0
    return {"fail": sure_fail, "disputed": disputed, "strict_upper": strict_up, "lenient_upper": triage.wilson_upper(lenient_k, n),
            "lenient_lower": lenient_lo, "status": status,
            "n_needed": required_n(rate) if status == "INCONCLUSIVE" and 0 < rate < 1 else None}


def score_rule_v2(rule, ids, labelers, key):
    """Two reported precisions plus calibration. Gold items (key[id]['gold']) are scored against the
    answer they were seeded with and excluded from the precision numbers."""
    gold = {i for i in ids if key.get(i, {}).get("gold")}
    real = [i for i in ids if i not in gold]
    n = len(real)
    both = lambda i, pred: all(pred(lab[i]) for lab in labelers)
    none = lambda i, pred: not any(pred(lab[i]) for lab in labelers)
    is_match = lambda c: c in ("useful", "low_value")
    is_useful = lambda c: c == "useful"
    m_yes = sum(both(i, is_match) for i in real)
    m_no = sum(both(i, lambda c: c == "not_match") for i in real)
    u_yes = sum(both(i, is_useful) for i in real)
    u_no = sum(all(lab[i] in ("low_value", "not_match") for lab in labelers) for i in real)  # a definite "no", not a cannot_judge
    row = {"rule": rule, "n": n, "protocol": 2,
           "match": {"yes": m_yes, "no": m_no, "disputed": n - m_yes - m_no},
           "useful": {"yes": u_yes, "no": u_no, "disputed": n - u_yes - u_no},
           "cannot_judge": sum(any(lab[i] == "cannot_judge" for lab in labelers) for i in real),
           "not_match_axis": axis(m_no, n - m_yes - m_no, n),
           "not_useful_axis": axis(u_no, n - u_yes - u_no, n),
           "kappa_class": None, "kappa_match": None, "gold": {}}
    if len(labelers) == 2:
        a, b = labelers
        row["kappa_class"] = kappa([(a[i], b[i]) for i in real], CLASSES)
        row["kappa_match"] = kappa([(is_match(a[i]), is_match(b[i])) for i in real], (True, False))
        row["agree"] = sum(a[i] == b[i] for i in real)
    for k, lab in enumerate(labelers):
        checked = ok = 0
        for i in gold:
            want = key[i]["gold"]
            got = lab[i]
            checked += 1
            ok += got != "cannot_judge" and is_match(got) == (want["match"] == "yes") and (
                want["match"] == "no" or want.get("actionable") is None or is_useful(got) == (want["actionable"] == "yes"))
        row["gold"][k] = {"n": checked, "correct": ok}
    return row


def cmd_score(args):
    out = Path(args.dir)
    if len(set(args.labelers)) != len(args.labelers):
        sys.exit("--labelers must be distinct names")
    rows = []
    for packet_path in sorted((out / "packets").glob("*.json")):
        rule = packet_path.stem
        ids = [f["id"] for f in json.loads(packet_path.read_text())["findings"]]
        key_path = out / "key" / f"{rule}.json"
        key = json.loads(key_path.read_text()) if key_path.exists() else {}
        loaded = [load_labels(out / f"labels-{name}", rule, ids) for name in args.labelers]
        if len({v for _, v in loaded}) != 1:
            sys.exit(f"{rule}: labelers used different protocol versions")
        labelers = [lab for lab, _ in loaded]
        rows.append(score_rule(rule, ids, labelers) if loaded[0][1] == 1 else score_rule_v2(rule, ids, labelers, key))
    v1 = [r for r in rows if r.get("protocol") != 2]
    v2 = [r for r in rows if r.get("protocol") == 2]
    if v1:
        print(f"{'rule':24} {'n':>3} {'TP':>3} {'FP':>3} {'ND':>3} {'precision':>9} {'strict UB':>9} {'lenient UB':>10} {'kappa':>6}  bar(strict)")
    for r in v1:
        k = "n/a" if r["kappa"] is None else f"{r['kappa']:.2f}"
        pct = lambda v: "n/a" if v is None else f"{v:.0%}"
        print(f"{r['rule']:24} {r['n']:3} {r['true_positive']:3} {r['false_positive']:3} {r['needs_discussion']:3} "
              f"{pct(r['precision']):>9} {pct(r['fp_upper']):>9} {pct(r['fp_upper_lenient']):>10} {k:>6}  "
              f"{'PASS' if r['pass'] else 'FAIL'}")
    if v2:
        print(f"{'rule':24} {'n':>3} | {'match y/d/n':>11} {'FP(def) up s/l':>14} {'verdict':>12} | "
              f"{'useful y/d/n':>12} {'not-useful up s/l':>17} {'verdict':>12} | {'CJ':>2} {'k-cls':>5} {'gold A/B':>9}")
    for r in v2:
        m, u, ma, ua = r["match"], r["useful"], r["not_match_axis"], r["not_useful_axis"]
        kc = "n/a" if r["kappa_class"] is None else f"{r['kappa_class']:.2f}"
        gold = "/".join(f"{g['correct']}of{g['n']}" for g in r["gold"].values()) or "-"
        need = lambda a: f" n~{a['n_needed']}" if a["n_needed"] else ""
        print(f"{r['rule']:24} {r['n']:3} | {m['yes']:3}/{m['disputed']:2}/{m['no']:2}   "
              f"{ma['strict_upper']:6.0%}/{ma['lenient_upper']:4.0%} {ma['status'] + need(ma):>12} | "
              f"{u['yes']:3}/{u['disputed']:2}/{u['no']:2}    {ua['strict_upper']:8.0%}/{ua['lenient_upper']:4.0%} "
              f"{ua['status'] + need(ua):>12} | {r['cannot_judge']:2} {kc:>5} {gold:>9}")
    if args.json:
        Path(args.json).write_text(json.dumps(rows, indent=2))


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("sample")
    s.add_argument("--repos", nargs="+", required=True, help="slug=path")
    s.add_argument("--checker", default="syntax-rules")
    s.add_argument("--glob", required=True)
    s.add_argument("--rules", required=True)
    s.add_argument("--per-rule", type=int, default=32)
    s.add_argument("--seed", type=int, default=1)
    s.add_argument("--out", required=True)
    s.add_argument("--bin", default="kibitzer")
    s.add_argument("--docs", default=str(Path(__file__).resolve().parents[1] / "docs" / "syntax-rules.md"))
    s.set_defaults(func=cmd_sample)
    s.add_argument("--gold", help="JSON of synthetic calibration items with known answers")
    s.add_argument("--gold-from-triage", type=int, default=0, metavar="K",
                   help="seed up to K true and K false findings already judged in docs/backtest-triage/")
    sz = sub.add_parser("size")
    sz.add_argument("--p", type=float, nargs="*", help="observed failure rate(s)")
    sz.add_argument("--bar", type=float, default=BAR)
    sz.set_defaults(func=cmd_size)
    sc = sub.add_parser("score")
    sc.add_argument("--dir", required=True)
    sc.add_argument("--labelers", nargs="+", required=True)
    sc.add_argument("--json")
    sc.set_defaults(func=cmd_score)
    args = ap.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
