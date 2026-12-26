#!/usr/bin/env python3
"""Seeded-recall suite: does a checker fire on a smell that is really there?

Corpus runs (docs/backtest-repos.md, scripts/backtest-triage.py) measure false positives only.
This measures the other half: each case under testdata/seeded-recall/cases/<id>/ is a small
program with a known smell (expect=fire) or its refactored clean twin (expect=quiet), and a
case.json naming the checker. See testdata/seeded-recall/README.md for the authoring protocol.

  seeded-recall.py run [--bin kibitzer] [--cases DIR] [--checker NAME] [--json OUT] [--min-recall F]
  seeded-recall.py validate [--cases DIR]      # schema check only; never runs a checker
  seeded-recall.py ppv --recall R --fp-per-unit F --prevalence P [P ...]

Exit codes (run): 0 ok, 1 a --min-recall bar failed, 2 a case is malformed or the checker errored.
"""
import argparse
import json
import math
import re
import shutil
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

EXPECTS = ("fire", "quiet")
MODES = ("native", "architecture")
REQUIRED = ("checker", "mode", "target", "smell", "expect")
SEVERITIES = ("blatant", "moderate", "subtle")


def wilson(k, n, z=1.96):
    """Two-sided 95% Wilson interval (low, high) for k of n."""
    if n <= 0:
        return (0.0, 1.0)
    p = k / n
    d = 1 + z * z / n
    centre = p + z * z / (2 * n)
    half = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n))
    return (max(0.0, (centre - half) / d), min(1.0, (centre + half) / d))


def load_cases(root, only_checker=None):
    cases = []
    for meta in sorted(Path(root).glob("*/case.json")):
        try:
            spec = json.loads(meta.read_text())
        except json.JSONDecodeError as error:
            raise SystemExit(f"{meta}: invalid JSON: {error}")
        missing = [key for key in REQUIRED if key not in spec]
        if missing:
            raise SystemExit(f"{meta}: missing {missing}")
        if spec["expect"] not in EXPECTS or spec["mode"] not in MODES:
            raise SystemExit(f"{meta}: expect must be one of {EXPECTS}, mode one of {MODES}")
        for key in ("target", "twin_of", "checker"):
            if key in spec and not isinstance(spec[key], str):
                raise SystemExit(f"{meta}: {key} must be a string")
        if "/" in spec.get("twin_of", "") or spec.get("twin_of") in (".", ".."):
            raise SystemExit(f"{meta}: twin_of must be a case id, not a path")
        target = spec["target"]
        if Path(target).is_absolute() or ".." in Path(target).parts or target.startswith("-"):
            raise SystemExit(f"{meta}: target {target!r} must be a relative path inside the case dir")
        if not (meta.parent / target).exists():
            raise SystemExit(f"{meta}: target {target!r} does not exist")
        if spec["expect"] == "quiet" and "twin_of" not in spec:
            raise SystemExit(f"{meta}: a quiet case must name its positive via twin_of")
        if spec["expect"] == "fire" and spec.get("severity") not in SEVERITIES:
            raise SystemExit(f"{meta}: a fire case needs severity in {SEVERITIES}")
        if spec["expect"] == "quiet":
            twin_meta = meta.parent.parent / spec["twin_of"] / "case.json"
            if not twin_meta.exists():
                raise SystemExit(f"{meta}: twin_of {spec['twin_of']!r} is not another case")
            twin = json.loads(twin_meta.read_text())
            if twin.get("expect") != "fire" or twin.get("checker") != spec["checker"]:
                raise SystemExit(f"{meta}: twin_of must be a fire case of the same checker")
            if twin.get("excluded") and not spec.get("excluded"):
                raise SystemExit(f"{meta}: its positive is excluded, so this twin must be too")
        if only_checker and spec["checker"] != only_checker:
            continue
        spec["id"] = meta.parent.name
        spec["excluded"] = spec.get("excluded")
        spec["dir"] = meta.parent
        cases.append(spec)
    return cases


TAG_RE = re.compile(r"^(?:.+?:\d+: )?\[([^\]]+)\]")
MISSING_CHECKER_RE = re.compile(r"no (?:architecture )?checker named")
TIMEOUT_SECONDS = 120


def run_case_output(binary, spec, timeout=TIMEOUT_SECONDS):
    """Return (stdout, error text or None); stdout is empty when the checker found nothing.

    Exit 1 means findings. Anything else is an error, so a checker that crashed or could not parse the
    target is never counted as a miss or as a clean pass: an unexpected exit code, any stderr output,
    an unregistered checker, a timeout, or exit 1 with no output.
    """
    cmd = [binary, "check", "native" if spec["mode"] == "native" else "architecture",
           spec["checker"], spec["target"]]
    try:
        done = subprocess.run(cmd, cwd=spec["dir"], capture_output=True, text=True, errors="replace",
                              stdin=subprocess.DEVNULL, timeout=timeout)
    except subprocess.TimeoutExpired:
        return "", f"timed out after {timeout}s"
    if done.returncode not in (0, 1) or done.stderr.strip() or MISSING_CHECKER_RE.search(done.stdout):
        return "", (done.stderr + done.stdout).strip()[:300] or f"exit {done.returncode}"
    if done.returncode == 0:
        return "", None
    if not done.stdout.strip():
        return "", "exit 1 with no output"
    return done.stdout, None


def run_case(binary, spec, timeout=TIMEOUT_SECONDS):
    """Return (rules fired, error text or None)."""
    stdout, err = run_case_output(binary, spec, timeout)
    if err:
        return [], err
    # Not every checker prints `path:line:` or a [rule] tag; take the tag if any, else the checker name.
    rules = []
    for line in stdout.splitlines():
        if line.strip():
            tag = TAG_RE.search(line)
            rules.append(tag.group(1) if tag else spec["checker"])
    return rules, None


def verdict(spec, rules):
    """True if the case behaved as expected. `rule` narrows which findings count."""
    wanted = spec.get("rule")
    hits = [r for r in rules if wanted is None or wanted == r]
    return bool(hits) if spec["expect"] == "fire" else not hits


def summarise(results):
    by_checker = defaultdict(
        lambda: {"fire": [0, 0], "quiet": [0, 0], "misses": [], "noisy": [],
                 "severity": {s: [0, 0] for s in SEVERITIES}})
    for spec, ok in results:
        bucket = by_checker[spec["checker"]]
        if spec["expect"] == "fire":
            bucket["severity"][spec["severity"]][1] += 1
            bucket["severity"][spec["severity"]][0] += ok
        bucket[spec["expect"]][1] += 1
        bucket[spec["expect"]][0] += ok
        if not ok:
            bucket["misses" if spec["expect"] == "fire" else "noisy"].append(spec["id"])
    return by_checker


def cmd_run(args):
    binary = shutil.which(args.bin)
    if binary is None:
        print(f"kibitzer binary not found: {args.bin}", file=sys.stderr)
        return 2
    args.bin = str(Path(binary).resolve())  # cases run with cwd set to the case dir
    cases = load_cases(args.cases, args.checker)
    if not cases:
        print("no cases found", file=sys.stderr)
        return 2
    results, errors = [], []
    excluded = [spec for spec in cases if spec["excluded"]]
    cases = [spec for spec in cases if not spec["excluded"]]
    for spec in cases:
        rules, error = run_case(args.bin, spec)
        if error:
            errors.append(f"{spec['id']}: {error}")
            continue
        results.append((spec, verdict(spec, rules)))
    for line in errors:
        print(f"ERROR {line}", file=sys.stderr)
    summary = summarise(results)
    failed_bar = False
    print(f"{'checker':34} {'recall':>14} {'95% CI':>13} {'twins quiet':>12}")
    for checker, bucket in sorted(summary.items()):
        k, n = bucket["fire"]
        low, high = wilson(k, n)
        recall = f"{k}/{n} ({k / n:.0%})" if n else "-"
        interval = f"{low:.0%}-{high:.0%}" if n else "-"
        qk, qn = bucket["quiet"]
        print(f"{checker:34} {recall:>14} {interval:>13} {f'{qk}/{qn}' if qn else '-':>12}")
        split = ", ".join(f"{name} {kk}/{nn}" for name, (kk, nn) in bucket["severity"].items() if nn)
        if split:
            print(f"    by severity: {split}")
        if bucket["misses"]:
            print(f"    missed: {', '.join(bucket['misses'])}")
        if bucket["noisy"]:
            print(f"    fired on clean twin: {', '.join(bucket['noisy'])}")
        if args.min_recall is not None and n and low < args.min_recall:
            failed_bar = True
    if excluded:
        print(f"excluded from the statistics: {len(excluded)} cases (see RETIRED.md)")
    if args.json:
        Path(args.json).write_text(json.dumps(
            {"errors": errors, "checkers": {c: {"fire": b["fire"], "quiet": b["quiet"], "misses": b["misses"], "noisy": b["noisy"],
                 "severity": b["severity"]}
             for c, b in sorted(summary.items())}}, indent=2) + "\n")
    if errors:
        return 2
    return 1 if failed_bar else 0


def syntax_problem(spec):
    """Parse the case's target with the language toolchain, where we have one (Go, Python)."""
    target = spec["dir"] / spec["target"]
    if spec["mode"] != "native" or not target.is_file():
        return None
    if target.suffix == ".go" and shutil.which("gofmt"):
        done = subprocess.run(["gofmt", "-e", str(target)], capture_output=True, text=True, stdin=subprocess.DEVNULL)
        return done.stderr.strip()[:200] or None if done.returncode else None
    if target.suffix == ".py":
        done = subprocess.run([sys.executable, "-I", "-c", "import ast,sys; ast.parse(open(sys.argv[1]).read())", str(target)],
                              capture_output=True, text=True, stdin=subprocess.DEVNULL)
        return done.stderr.strip().splitlines()[-1][:200] if done.returncode else None
    return None


def cmd_validate(args):
    cases = load_cases(args.cases)
    if args.syntax:
        problems = [(spec["id"], issue) for spec in cases if (issue := syntax_problem(spec))]
        for case_id, issue in problems:
            print(f"SYNTAX {case_id}: {issue}", file=sys.stderr)
        if problems:
            return 2
    fire = sum(spec["expect"] == "fire" for spec in cases)
    print(f"{len(cases)} cases valid ({fire} fire, {len(cases) - fire} quiet)")
    return 0


def cmd_ppv(args):
    for name in ("recall", "fp_per_unit"):
        if not 0 <= getattr(args, name) <= 1:
            raise SystemExit(f"--{name.replace('_', '-')} must be in [0, 1]")
    if any(not 0 <= p <= 1 for p in args.prevalence):
        raise SystemExit("--prevalence values must be in [0, 1]")
    """P(real smell | finding) = r*pi / (r*pi + f*(1-pi)); f is false findings per scanned unit."""
    print(f"recall={args.recall:.2f}  false findings per unit={args.fp_per_unit:g}")
    print(f"{'prevalence':>12} {'PPV':>8}")
    for prevalence in args.prevalence:
        true_rate = args.recall * prevalence
        false_rate = args.fp_per_unit * (1 - prevalence)
        ppv = true_rate / (true_rate + false_rate) if true_rate + false_rate else float("nan")
        print(f"{prevalence:>12.3%} {ppv:>8.1%}")
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="cmd", required=True)
    run = sub.add_parser("run", help="run every case and print recall per checker")
    run.add_argument("--bin", default="kibitzer")
    run.add_argument("--cases", default=str(Path(__file__).resolve().parent.parent / "testdata/seeded-recall/cases"))
    run.add_argument("--checker")
    run.add_argument("--json")
    run.add_argument("--min-recall", type=float, help="exit 1 if a checker's Wilson lower bound is below this")
    run.set_defaults(fn=cmd_run)
    validate = sub.add_parser("validate", help="check case.json files only; runs no checker")
    validate.add_argument("--cases", default=str(Path(__file__).resolve().parent.parent / "testdata/seeded-recall/cases"))
    validate.add_argument("--syntax", action="store_true",
                          help="also parse each Go and Python target; a checker exits 0 silently on a file it cannot parse")
    validate.set_defaults(fn=cmd_validate)
    ppv = sub.add_parser("ppv", help="PPV at assumed smell prevalences (a model, not a measurement)")
    ppv.add_argument("--recall", type=float, required=True)
    ppv.add_argument("--fp-per-unit", type=float, required=True)
    ppv.add_argument("--prevalence", type=float, nargs="+", required=True)
    ppv.set_defaults(fn=cmd_ppv)
    args = parser.parse_args(argv)
    return args.fn(args)


if __name__ == "__main__":
    sys.exit(main())
