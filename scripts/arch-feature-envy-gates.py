#!/usr/bin/env python3
"""Story 5.0.1 offline prototype: write-mode gates as post-filters over batch feature-envy findings.

Not shipped behaviour. Reads the shipped checker's output (`kibitzer check architecture
feature-envy <repo>`) and the batch model (`kibitzer architecture export --include-private`)
and labels every finding with the pre-registered gates (docs/arch-model-incremental.md,
"Story 5.0.1 pre-registration"):

  g_no_unresolved_call   no call edge with resolved=false starts at the method
  g_no_shared_id         the method id is declared in exactly one symbol entry
  g_not_interface        the dominant target type is not an interface symbol
  g_ratio_5_1            dominant accesses >= 5x (other foreign + own accesses)
  g_no_unresolved_type   no type edge with resolved=false starts at the method
  (field accesses carry no resolved flag, so there is no field gate)

Rungs: c1 = shipped, c2 = c1 + no_unresolved_call + no_shared_id + not_interface,
c2b = c2 + ratio_5_1 + no_unresolved_type.  Resolved-edges-only, not-generated, not-test,
delegation and orchestrator guards are already inside the shipped check.

Subcommands:
  gate   --repo-slug S --findings F --export E            -> JSON lines on stdout
  sample --seed N --n K --rung R FILE...                   -> seeded sample of gate output
"""
import argparse
import collections
import json
import random
import re
import sys

LINE = re.compile(
    r"^(?P<file>.+?):(?P<line>\d+): \[feature-envy:(?P<label>[^\]]+)\] "
    r"(?P<id>\S+?::\S+?) \((?P<rel>[^)]*)\): (?P<foreign>\d+) (?:foreign field accesses|foreign accesses) "
    r"\((?P<dn>\d+) to (?P<dom>\S+)\) vs (?P<local>\d+) own"
)


def load_export(path):
    model = json.load(open(path))
    sym_entries = collections.Counter()
    kinds = {}
    for pkg in model["packages"].values():
        for s in pkg["symbols"]:
            sym_entries[s["id"]] += 1
            kinds[s["id"]] = s["kind"]
    unres_call = collections.Counter(e["from"] for e in model["call_edges"] if not e["resolved"])
    unres_type = collections.Counter(e["from"] for e in model["type_edges"] if not e["resolved"])
    return sym_entries, kinds, unres_call, unres_type


def gate(args):
    sym_entries, kinds, unres_call, unres_type = load_export(args.export)
    for raw in open(args.findings):
        raw = raw.rstrip("\n")
        m = LINE.match(raw)
        if not m:
            if raw.strip():
                print(f"unparsed finding line: {raw[:200]}", file=sys.stderr)
            continue
        sid, foreign, dn, local = m["id"], int(m["foreign"]), int(m["dn"]), int(m["local"])
        rest = (foreign - dn) + local
        g = {
            "g_no_unresolved_call": unres_call[sid] == 0,
            "g_no_shared_id": sym_entries[sid] == 1,
            "g_not_interface": kinds.get(m["dom"]) != "interface",
            "g_ratio_5_1": dn >= 5 * rest if rest else True,
            "g_no_unresolved_type": unres_type[sid] == 0,
        }
        c2 = g["g_no_unresolved_call"] and g["g_no_shared_id"] and g["g_not_interface"]
        rec = {
            "repo": args.repo_slug,
            "file": m["rel"].rsplit(":", 1)[0],
            "line": int(m["line"]),
            "id": sid,
            "label": m["label"],
            "foreign": foreign,
            "dominant_n": dn,
            "dominant": m["dom"],
            "local": local,
            "unresolved_calls": unres_call[sid],
            "gates": g,
            "rungs": {"c1": True, "c2": c2, "c2b": c2 and g["g_ratio_5_1"] and g["g_no_unresolved_type"]},
            "text": raw,
        }
        print(json.dumps(rec))


def sample(args):
    recs = []
    for path in args.files:
        for line in open(path):
            r = json.loads(line)
            if r["rungs"][args.rung]:
                recs.append(r)
    recs.sort(key=lambda r: (r["repo"], r["file"], r["line"]))
    rng = random.Random(args.seed)
    picked = recs if len(recs) <= args.n else rng.sample(recs, args.n)
    print(f"# rung={args.rung} pool={len(recs)} seed={args.seed} n={len(picked)}", file=sys.stderr)
    for r in sorted(picked, key=lambda r: (r["repo"], r["file"], r["line"])):
        print(json.dumps(r))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    g = sub.add_parser("gate")
    g.add_argument("--repo-slug", required=True)
    g.add_argument("--findings", required=True)
    g.add_argument("--export", required=True)
    g.set_defaults(fn=gate)
    s = sub.add_parser("sample")
    s.add_argument("--seed", type=int, required=True)
    s.add_argument("--n", type=int, required=True)
    s.add_argument("--rung", choices=["c1", "c2", "c2b"], required=True)
    s.add_argument("files", nargs="+")
    s.set_defaults(fn=sample)
    args = ap.parse_args()
    args.fn(args)


if __name__ == "__main__":
    main()
