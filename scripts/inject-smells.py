#!/usr/bin/env python3
"""Inject known smells into real corpus code and measure checker recall (docs/smell-injection.md).

Complements scripts/seeded-recall.py: those cases are one author's idea of a smell, these start from
code that real reviewers accepted. A mutation inserts one smell into one function of a gofmt'd Go
file. A *hit* is a finding for the target rule on the mutated file beyond what the original already
had (rule-count delta), so findings the checker already reports on the untouched file never count.

Mutations are written from the catalog description of each smell, blind to checker thresholds.
A `noop` mutation is the control: it must show 0 hits or the harness is counting something else.

  inject-smells.py run --repos ~/code/github.com/etcd-io/etcd ... [--per-repo 40] [--seed 1]
                       [--bin B] [--rules a,b] [--json OUT]
"""
import argparse
import importlib.util
import json
import os
import random
import re
import shutil
import subprocess
import sys
import tempfile
from collections import defaultdict
from pathlib import Path

_spec = importlib.util.spec_from_file_location(
    "seeded_recall", Path(__file__).with_name("seeded-recall.py"))
recall = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(recall)

CHECKER = "syntax-rules"
FUNC_RE = re.compile(r"^func (?:\([^)]*\) )?\w+\(([^)]*)\)([^{\n]*)\{$")
MIN_LINES, MAX_LINES = 30, 600


def top_level_funcs(lines):
    """(header_idx, end_idx, params, tail) for single-line-header funcs ending at a column-0 `}`."""
    out = []
    for i, line in enumerate(lines):
        m = FUNC_RE.match(line)
        if not m:
            continue
        for j in range(i + 1, len(lines)):
            if lines[j] == "}":
                out.append((i, j, m.group(1), m.group(2).strip()))
                break
            if lines[j].startswith("func "):
                break
    return out


def _with_body(lines, fn, prefix, suffix=""):
    i, j, _, _ = fn
    return "\n".join(lines[: i + 1] + prefix.splitlines() + lines[i + 1: j] + suffix.splitlines() + lines[j:]) + "\n"


def _add_params(lines, fn, extra):
    i, _, params, _ = fn
    sep = ", " if params.strip() else ""
    header = lines[i].replace(f"({params})", f"({params}{sep}{extra})", 1)
    return lines[:i] + [header] + lines[i + 1:]


def m_noop(lines, fn):
    return "\n".join(lines) + "\n"


def m_long_parameter_list(lines, fn):
    return "\n".join(_add_params(lines, fn, ", ".join(f"extra{k} int" for k in range(1, 8)))) + "\n"


def m_flag_argument(lines, fn):
    new = _add_params(lines, fn, "verbose bool")
    return _with_body(new, fn, "if verbose {\n_ = 1\n} else {\n_ = 2\n}")


def m_deep_nesting(lines, fn):
    return _with_body(lines, fn, "if true {\n" * 6, "}\n" * 6)


def m_long_function(lines, fn):
    return _with_body(lines, fn, "\n".join(f"_ = {k}" for k in range(1, 121)))


def m_unreachable_code(lines, fn):
    return _with_body(lines, fn, "return\n_ = 0") if not fn[3] else None


def m_replace_magic_literal(lines, fn):
    return _with_body(lines, fn, "_ = 31536000\n_ = 86400 * 7919\n_ = 4242 + 1337")


def m_consolidate_conditional(lines, fn):
    return _with_body(lines, fn, "if 1 > 2 {\nreturn\n}\nif 3 > 4 {\nreturn\n}\nif 5 > 6 {\nreturn\n}") if not fn[3] else None


def m_decompose_conditional(lines, fn):
    return _with_body(lines, fn, "if 1 < 2 && 3 < 4 || 5 < 6 && 7 < 8 || 9 < 10 && 11 < 12 {\n_ = 1\n}")


def m_remove_control_flag(lines, fn):
    return _with_body(lines, fn,
                      "done := false\nfor i := 0; i < 3; i++ {\nif !done {\n_ = i\nif i == 1 {\ndone = true\n}\n}\n}")


def m_extract_variable(lines, fn):
    return _with_body(lines, fn, "_ = (1+2)*(3+4)*(5+6)/(7+8) + (9+10)*(11+12)*(13+14)/(15+16) - (17+18)*(19+20)")


MUTATIONS = {
    "noop": m_noop,
    "long-parameter-list": m_long_parameter_list,
    "flag-argument": m_flag_argument,
    "deep-nesting": m_deep_nesting,
    "long-function": m_long_function,
    "unreachable-code": m_unreachable_code,
    "replace-magic-literal": m_replace_magic_literal,
    "consolidate-conditional": m_consolidate_conditional,
    "decompose-conditional": m_decompose_conditional,
    "remove-control-flag": m_remove_control_flag,
    "extract-variable": m_extract_variable,
}


def gofmt(source):
    """Formatted source, or None if it does not parse."""
    done = subprocess.run(["gofmt", "-e"], input=source, capture_output=True, text=True)
    return done.stdout if done.returncode == 0 else None


def findings(binary, source, scratch):
    """Rule list for `source`, or (None, error)."""
    target = Path(scratch) / "code.go"
    target.write_text(source)
    spec = {"checker": CHECKER, "mode": "native", "target": "code.go", "dir": str(scratch)}
    rules, err = recall.run_case(binary, spec)
    return (None, err) if err else (rules, None)


def candidate_files(repo, rng, count):
    files = []
    for root, dirs, names in os.walk(repo):
        dirs[:] = [d for d in dirs if d not in {".git", "vendor", "testdata", "node_modules", "third_party"}]
        files += [os.path.join(root, n) for n in names if n.endswith(".go") and not n.endswith("_test.go")]
    rng.shuffle(files)
    picked = []
    for path in files:
        try:
            n = len(Path(path).read_text(errors="replace").splitlines())
        except OSError:
            continue
        if MIN_LINES <= n <= MAX_LINES:
            picked.append(path)
        if len(picked) == count:
            break
    return picked


def run_trial(binary, rule, mutate, original, rng, scratch):
    """-> ('hit'|'miss'|'skip'|'error', detail)."""
    funcs = top_level_funcs(original.splitlines())
    rng.shuffle(funcs)
    for fn in funcs:
        mutated = mutate(original.splitlines(), fn)
        if mutated is None:
            continue
        formatted = gofmt(mutated)
        if formatted is None:
            continue
        base, err = findings(binary, original, scratch)
        if err:
            return "error", err
        after, err = findings(binary, formatted, scratch)
        if err:
            return "error", err
        target = rule if rule != "noop" else None
        gained = [r for r in after if (target is None or r == target)]
        had = [r for r in base if (target is None or r == target)]
        if target is None:
            return ("hit" if sorted(after) != sorted(base) else "miss"), "noop"
        return ("hit" if len(gained) > len(had) else "miss"), ""
    return "skip", "no applicable function"


def cmd_run(args):
    binary = shutil.which(args.bin) or args.bin
    if not Path(binary).exists() or shutil.which("gofmt") is None:
        sys.exit("need a kibitzer binary and gofmt on PATH")
    rules = args.rules.split(",") if args.rules else list(MUTATIONS)
    unknown = [r for r in rules if r not in MUTATIONS]
    if unknown:
        sys.exit(f"unknown mutation(s): {', '.join(unknown)}")
    rng = random.Random(args.seed)
    stats = defaultdict(lambda: defaultdict(lambda: {"hit": 0, "miss": 0, "skip": 0}))
    errors = []
    with tempfile.TemporaryDirectory() as scratch:
        for repo in args.repos:
            repo = Path(repo).expanduser()
            for path in candidate_files(repo, rng, args.per_repo):
                formatted = gofmt(Path(path).read_text(errors="replace"))
                if formatted is None:
                    continue
                for rule in rules:
                    verdict, detail = run_trial(binary, rule, MUTATIONS[rule], formatted, rng, scratch)
                    if verdict == "error":
                        errors.append({"file": path, "rule": rule, "error": detail})
                    else:
                        stats[rule][repo.name][verdict] += 1
    report = {"errors": errors, "rules": {}}
    for rule in rules:
        hit = sum(c["hit"] for c in stats[rule].values())
        miss = sum(c["miss"] for c in stats[rule].values())
        skip = sum(c["skip"] for c in stats[rule].values())
        lo, hi = recall.wilson(hit, hit + miss) if hit + miss else (0.0, 1.0)
        report["rules"][rule] = {"hit": hit, "miss": miss, "skip": skip, "wilson_lo": lo, "wilson_hi": hi,
                                 "by_repo": {r: dict(c) for r, c in stats[rule].items()}}
        print(f"{rule:26} {hit:4}/{hit + miss:<4} ({(hit / (hit + miss) if hit + miss else 0):4.0%})"
              f"  95% [{lo:.2f}, {hi:.2f}]  skipped {skip}")
    for e in errors[:10]:
        print(f"ERROR {e['rule']} {e['file']}: {e['error']}", file=sys.stderr)
    if args.json:
        Path(args.json).write_text(json.dumps(report, indent=2))
    noop_hits = report["rules"].get("noop", {}).get("hit", 0)
    if errors or noop_hits:
        return 2
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    run = sub.add_parser("run")
    run.add_argument("--repos", nargs="+", required=True)
    run.add_argument("--per-repo", type=int, default=40)
    run.add_argument("--seed", type=int, default=1)
    run.add_argument("--bin", default="kibitzer")
    run.add_argument("--rules", help="comma-separated subset (default: all, including noop)")
    run.add_argument("--json")
    run.set_defaults(func=cmd_run)
    args = ap.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
