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

A labeler writes DIR/labels-<name>/<rule>.json: [{"id": "...", "verdict": true_positive |
false_positive | needs_discussion, "reason": "..."}]. needs_discussion counts as a false positive, like
`backtest-triage.py gate`'s default.
"""
import argparse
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
BAR = 0.40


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


def excerpt(repo_dir, rel_file, line):
    # split on "\n" only: str.splitlines also splits on \f and U+2028, which drifts line numbers.
    text = (Path(repo_dir) / rel_file).read_text(errors="replace").split("\n")
    lo, hi = max(1, line - BEFORE), min(len(text), line + AFTER)
    return [f"{'>' if k == line else ' '}{k:5} {text[k - 1]}" for k in range(lo, hi + 1)]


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
    pool = defaultdict(list)
    for slug, repo_dir in repos.items():
        for f in triage.run_checker(repo_dir, args.checker, args.glob, args.bin):
            if f["rule"] in rules:
                pool[f["rule"]].append({**f, "repo": slug})
    out = Path(args.out)
    (out / "packets").mkdir(parents=True, exist_ok=True)
    (out / "key").mkdir(exist_ok=True)
    for rule in rules:
        definition = rule_definition(args.docs, rule)
        if definition is None:
            sys.exit(f"no catalog row for rule {rule!r} in {args.docs}")
        chosen = pick(pool[rule], args.per_rule, args.seed, rule)
        packets, key = [], {}
        for k, f in enumerate(chosen, 1):
            pid = f"{rule}-{k:03d}"
            repo_dir = repos[f["repo"]]
            packets.append({"id": pid, "repo_dir": str(repo_dir), "file": f["file"], "line": f["line"],
                            "message": f["message"], "code": excerpt(repo_dir, f["file"], f["line"])})
            key[pid] = {"repo": f["repo"], "file": f["file"], "line": f["line"],
                        "commit": triage.commit_sha(repo_dir)}
        (out / "packets" / f"{rule}.json").write_text(json.dumps(
            {"rule": rule, "definition": definition, "available": len(pool[rule]), "findings": packets}, indent=1))
        (out / "key" / f"{rule}.json").write_text(json.dumps(key, indent=1))
        print(f"{rule:24} sampled {len(chosen):3} of {len(pool[rule])} findings "
              f"({len({f['repo'] for f in chosen})} repos)")


def kappa(pairs):
    """Cohen's kappa for two labelers' verdicts, or None when chance agreement is total."""
    n = len(pairs)
    if not n:
        return None
    observed = sum(a == b for a, b in pairs) / n
    counts_a, counts_b = defaultdict(int), defaultdict(int)
    for a, b in pairs:
        counts_a[a] += 1
        counts_b[b] += 1
    chance = sum(counts_a[v] * counts_b[v] for v in VERDICTS) / (n * n)
    return None if chance == 1 else (observed - chance) / (1 - chance)


def load_labels(directory, rule, ids):
    path = directory / f"{rule}.json"
    if not path.exists():
        sys.exit(f"missing labels: {path}")
    labels = {}
    try:
        items = json.loads(path.read_text())
    except json.JSONDecodeError as err:
        sys.exit(f"{path}: not valid JSON ({err})")
    if not isinstance(items, list):
        sys.exit(f"{path}: expected a JSON array of {{id, verdict, reason}}")
    for item in items:
        if not isinstance(item, dict) or "id" not in item or "verdict" not in item:
            sys.exit(f"{path}: every entry needs an id and a verdict, got {item!r}")
        if item["verdict"] not in VERDICTS:
            sys.exit(f"{path}: bad verdict {item['verdict']!r} for {item['id']}")
        if item["id"] in labels:
            sys.exit(f"{path}: duplicate id {item['id']}")
        labels[item["id"]] = item["verdict"]
    if set(labels) != set(ids):
        sys.exit(f"{path}: ids do not match the packet (missing {sorted(set(ids) - set(labels))[:3]}, "
                 f"unknown {sorted(set(labels) - set(ids))[:3]})")
    return labels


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


def cmd_score(args):
    out = Path(args.dir)
    if len(set(args.labelers)) != len(args.labelers):
        sys.exit("--labelers must be distinct names")
    rows = []
    for packet_path in sorted((out / "packets").glob("*.json")):
        rule = packet_path.stem
        ids = [f["id"] for f in json.loads(packet_path.read_text())["findings"]]
        labelers = [load_labels(out / f"labels-{name}", rule, ids) for name in args.labelers]
        rows.append(score_rule(rule, ids, labelers))
    print(f"{'rule':24} {'n':>3} {'TP':>3} {'FP':>3} {'ND':>3} {'precision':>9} {'strict UB':>9} {'lenient UB':>10} {'kappa':>6}  bar(strict)")
    for r in rows:
        k = "n/a" if r["kappa"] is None else f"{r['kappa']:.2f}"
        pct = lambda v: "n/a" if v is None else f"{v:.0%}"
        print(f"{r['rule']:24} {r['n']:3} {r['true_positive']:3} {r['false_positive']:3} {r['needs_discussion']:3} "
              f"{pct(r['precision']):>9} {pct(r['fp_upper']):>9} {pct(r['fp_upper_lenient']):>10} {k:>6}  "
              f"{'PASS' if r['pass'] else 'FAIL'}")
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
    sc = sub.add_parser("score")
    sc.add_argument("--dir", required=True)
    sc.add_argument("--labelers", nargs="+", required=True)
    sc.add_argument("--json")
    sc.set_defaults(func=cmd_score)
    args = ap.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
