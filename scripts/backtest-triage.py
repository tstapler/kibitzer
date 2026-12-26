#!/usr/bin/env python3
"""Tracks true/false-positive triage decisions for kibitzer findings on the
real-world backtest corpus (docs/backtest-repos.md), across repeated runs.

Each repo gets its own directory, docs/backtest-triage/<repo-slug>/, holding
one <rule-id>.jsonl shard per rule — this keeps any single file small even as
a repo's triage history grows, and keeps a git diff scoped to the rule that
changed. One line per triaged finding, keyed by (file, line, rule). `run`
re-executes a checker over the repo and reports which findings are already
triaged (with their verdict) versus new/unreviewed versus stale (triaged
before, not produced this run — the code or the checker changed). `mark`
records or updates one verdict, and — given `--repo-dir` — stamps it with the
repo's current commit SHA and a GitHub permalink to the exact line(s), so a
verdict is traceable back to the code that earned it without re-deriving
either by hand. See docs/backtest-triage/README.md for the workflow.

Stdlib only, deliberately — this is a triage-bookkeeping script, not a new
kibitzer feature; it doesn't need a dependency for what dict + json already do.
"""
from __future__ import annotations

import argparse
import fnmatch
import json
import math
import os
import random
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

TRIAGE_DIR = Path(__file__).resolve().parent.parent / "docs" / "backtest-triage"
FINDING_RE = re.compile(r"^(?P<file>.+):(?P<line>\d+): (?:\[(?P<rule>[\w-]+)\] )?(?P<message>.*)$")
VERDICTS = ("true_positive", "false_positive", "needs_discussion")
GITHUB_REMOTE_RE = re.compile(r"github\.com[:/]+(?P<owner>[^/]+)/(?P<repo>[^/]+?)(?:\.git)?$")

Key = tuple[str, int, str]


SAFE_COMPONENT_RE = re.compile(r"^[\w][\w.-]*$")


def _safe_component(value: str, what: str) -> str:
    """A slug or rule id becomes a path component under TRIAGE_DIR: reject `..`, separators."""
    if not SAFE_COMPONENT_RE.match(value) or ".." in value:
        sys.exit(f"invalid {what}: {value!r}")
    return value


def repo_store_dir(repo_slug: str) -> Path:
    return TRIAGE_DIR / _safe_component(repo_slug, "repo slug")


def shard_path(repo_slug: str, rule: str) -> Path:
    return repo_store_dir(repo_slug) / f"{_safe_component(rule, 'rule id')}.jsonl"


def _read_jsonl(path: Path) -> dict[Key, dict]:
    entries: dict[Key, dict] = {}
    if not path.exists():
        return entries
    for line in path.read_text().splitlines():
        line = line.strip()
        if not line:
            continue
        rec = json.loads(line)
        entries[(rec["file"], rec["line"], rec["rule"])] = rec
    return entries


def load_shard(repo_slug: str, rule: str) -> dict[Key, dict]:
    return _read_jsonl(shard_path(repo_slug, rule))


def load_all(repo_slug: str) -> dict[Key, dict]:
    entries: dict[Key, dict] = {}
    store_dir = repo_store_dir(repo_slug)
    if not store_dir.is_dir():
        return entries
    for shard in sorted(store_dir.glob("*.jsonl")):
        entries.update(_read_jsonl(shard))
    return entries


def save_shard(repo_slug: str, rule: str, entries: dict[Key, dict]) -> None:
    path = shard_path(repo_slug, rule)
    path.parent.mkdir(parents=True, exist_ok=True)
    ordered = sorted(entries.values(), key=lambda r: (r["file"], r["line"]))
    path.write_text(
        "".join(json.dumps(rec, sort_keys=True, ensure_ascii=False) + "\n" for rec in ordered)
    )


def repo_owner_and_name(repo_dir: Path) -> tuple[str, str]:
    url = subprocess.run(
        ["git", "-C", str(repo_dir), "remote", "get-url", "origin"],
        capture_output=True, text=True, check=True,
    ).stdout.strip()
    m = GITHUB_REMOTE_RE.search(url)
    if not m:
        sys.exit(f"couldn't parse a github owner/repo out of remote url: {url!r}")
    return m.group("owner"), m.group("repo")


def commit_sha(repo_dir: Path) -> str:
    return subprocess.run(
        ["git", "-C", str(repo_dir), "rev-parse", "HEAD"],
        capture_output=True, text=True, check=True,
    ).stdout.strip()


def build_permalink(owner: str, repo: str, sha: str, rec: dict) -> str:
    line, end_line = rec["line"], rec.get("end_line")
    fragment = f"L{line}" if not end_line or end_line == line else f"L{line}-L{end_line}"
    return f"https://github.com/{owner}/{repo}/blob/{sha}/{rec['file']}#{fragment}"


# Keep in sync with `SKIP_DIRS` in src/check.rs, which `kibitzer run` applies.
SKIP_DIRS = frozenset({
    ".git", "node_modules", "vendor", "target", "dist", "build", ".next",
    "__pycache__", ".venv", "venv", ".tox", ".gradle", ".mvn", "out",
})


def matches_recursive_glob(path: Path, pattern: str) -> bool:
    parts = path.parts
    tokens = ("**", *Path(pattern).parts)

    def match(i: int, j: int) -> bool:
        if j == len(tokens):
            return i == len(parts)
        if tokens[j] == "**":
            return match(i, j + 1) or (i < len(parts) and match(i + 1, j))
        return i < len(parts) and fnmatch.fnmatchcase(parts[i], tokens[j]) and match(i + 1, j + 1)

    return match(0, 0)


def _corpus_git(root: Path, *args: str) -> subprocess.CompletedProcess:
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    return subprocess.run(
        ["git", "-c", "core.fsmonitor=false", "-C", str(root), *args],
        capture_output=True, env=env, timeout=30,
    )


def as_globs(glob: str | list[str] | None) -> list[str]:
    """`--glob` is repeatable (a language can register several: JavaScript has four); a lone string works too."""
    return [glob] if isinstance(glob, str) else list(glob or [])


def in_scope(rel_path: str, globs: list[str]) -> bool:
    return not globs or any(matches_recursive_glob(Path(rel_path), g) for g in globs)


def scope_store(store: dict[Key, dict], globs: list[str]) -> dict[Key, dict]:
    """A repo's shards mix languages (the rule id `long-function` is shared by every `syntax-rules-<lang>`),
    so a per-language run, list or gate sees only the records whose file matches its glob(s)."""
    return {key: rec for key, rec in store.items() if in_scope(rec["file"], globs)}


def corpus_files(repo_dir: Path, glob: str) -> list[str]:
    """Files matching `glob`, honoring .gitignore and SKIP_DIRS like `kibitzer run`.

    Falls back to a plain walk when `repo_dir` isn't a git checkout.
    """
    repo_dir = repo_dir.resolve()
    ignored = _corpus_git(repo_dir, "check-ignore", "-q", ".")
    listed = _corpus_git(repo_dir, "ls-files", "-z", "--cached", "--others", "--exclude-standard")
    if ignored.returncode == 1 and listed.returncode == 0:
        candidates = [os.fsdecode(p) for p in listed.stdout.split(b"\0") if p]
    else:
        candidates = [str(p.relative_to(repo_dir)) for p in repo_dir.rglob("*") if p.is_file()]
    files = set()
    for rel in candidates:
        path = repo_dir / rel
        if SKIP_DIRS.intersection(Path(rel).parts) or (path.is_symlink() and path.is_dir()):
            continue
        if not path.resolve().is_relative_to(repo_dir):
            continue
        if path.is_dir() and (path / ".git").exists():
            files.update(
                str(Path(rel) / child) for child in corpus_files(path, "*")
                if matches_recursive_glob(Path(rel) / child, glob)
            )
        elif matches_recursive_glob(Path(rel), glob) and path.is_file():
            files.add(rel)
    return sorted(files)


CHECKER_MISSING_RE = re.compile(r"^(?:Error: )?no (?:architecture )?checker named", re.M)


def _require_runnable(result: subprocess.CompletedProcess, checker: str) -> None:
    """A mistyped checker or a crashed binary must not read as '0 findings, everything fixed'.

    Applies to the per-file native run as well as the whole-repo run: exit 0 is clean, exit 1 is
    findings, anything else (or exit 1 with no output) is an error."""
    output = result.stdout + result.stderr
    if CHECKER_MISSING_RE.search(output):
        sys.exit(f"checker {checker!r} is not registered: {output.strip()[:200]}")
    if result.returncode not in (0, 1):
        sys.exit(f"checker {checker!r} failed (exit {result.returncode}): {output.strip()[:200]}")
    if result.returncode == 1 and not result.stdout.strip():
        sys.exit(f"checker {checker!r} exited 1 with no output: {output.strip()[:200]}")


def run_native_outputs(repo_dir: Path, checker: str, glob: str | list[str], kibitzer_bin: str) -> list[str]:
    files = sorted({f for g in as_globs(glob) for f in corpus_files(repo_dir, g)})

    def check_one(rel_path: str) -> str | None:
        """Checker stdout, or None for a file kibitzer could not read."""
        result = subprocess.run(
            [kibitzer_bin, "check", "native", checker, rel_path],
            cwd=repo_dir,
            capture_output=True,
            text=True,
        )
        if (result.returncode == 1 and not result.stdout.strip()
                and re.match(re.escape(f"Error: reading {rel_path}") + r"(\s|:|$)", result.stderr)):
            return None
        _require_runnable(result, checker)
        return result.stdout

    with ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
        outputs = list(pool.map(check_one, files))
    skipped = [f for f, out in zip(files, outputs) if out is None]  # None, not falsy: clean files give ""
    for rel_path in skipped:
        print(f"skipped unreadable file {rel_path}", file=sys.stderr)
    if skipped:
        print(f"{len(skipped)} of {len(files)} file(s) were unreadable and not checked", file=sys.stderr)
    if files and len(skipped) == len(files):
        sys.exit(f"checker {checker!r}: every one of the {len(files)} file(s) was unreadable; nothing was checked")
    return [out or "" for out in outputs]


def run_checker(
    repo_dir: Path, checker: str, glob: str | list[str] | None, kibitzer_bin: str, mode: str = "native"
) -> list[dict]:
    if mode == "architecture":
        # Whole-repo checker (see `check::lookup_any_architecture_checker`) — one
        # invocation over the repo root, not a per-file loop.
        result = subprocess.run(
            [kibitzer_bin, "check", "architecture", checker, "."],
            cwd=repo_dir,
            capture_output=True,
            text=True,
        )
        _require_runnable(result, checker)
        outputs = [result.stdout]
    else:
        outputs = run_native_outputs(repo_dir, checker, glob, kibitzer_bin)

    findings = []
    for stdout in outputs:
        for line in stdout.splitlines():
            m = FINDING_RE.match(line)
            if not m:
                continue
            findings.append(
                {
                    # `check architecture ... .` prints `./path`; store keys have no `./`.
                    "file": m.group("file").removeprefix("./"),
                    "line": int(m.group("line")),
                    # Not every native checker self-prefixes its message with
                    # "[rule-id]" (e.g. go-blank-imports, primitive-obsession) —
                    # fall back to the checker name so those aren't silently dropped.
                    "rule": m.group("rule") or checker,
                    "message": m.group("message"),
                }
            )
    return findings


def print_finding(f: dict, indent: str = "    ") -> None:
    print(f"{indent}{f['file']}:{f['line']}: [{f['rule']}] {f['message']}")
    if f.get("permalink"):
        print(f"{indent}  {f['permalink']}")


def diff_against_store(
    findings: list[dict], store: dict[Key, dict]
) -> tuple[dict[str, list[dict]], list[dict], list[dict]]:
    seen_keys = set()
    by_verdict: dict[str, list[dict]] = {v: [] for v in VERDICTS}
    new: list[dict] = []

    for f in findings:
        key = (f["file"], f["line"], f["rule"])
        seen_keys.add(key)
        rec = store.get(key)
        if rec is None:
            new.append(f)
        else:
            by_verdict.setdefault(rec["verdict"], []).append({**f, **rec})

    stale = [rec for key, rec in store.items() if key not in seen_keys]
    return by_verdict, new, stale


def cmd_run(args: argparse.Namespace) -> None:
    if args.mode == "native" and not args.glob:
        sys.exit("--glob is required for --mode native")
    repo_dir = Path(args.repo_dir).expanduser().resolve()
    findings = run_checker(repo_dir, args.checker, args.glob, args.kibitzer_bin, args.mode)
    if args.rule:
        findings = [f for f in findings if f["rule"] == args.rule]

    # An architecture run reports whole-repo findings whatever --glob says, so only a native run may scope the store.
    store = scope_store(load_shard(args.repo_slug, args.rule) if args.rule else load_all(args.repo_slug),
                        as_globs(args.glob) if args.mode == "native" else [])
    by_verdict, new, stale = diff_against_store(findings, store)

    print(f"=== {args.repo_slug} / {args.checker}" + (f" [{args.rule}]" if args.rule else "") + " ===")
    print(f"{len(findings)} findings this run, {len(store)} previously triaged")
    for verdict in VERDICTS:
        items = by_verdict.get(verdict, [])
        print(f"  {verdict}: {len(items)}")
        if args.show_known:
            for f in items:
                print_finding(f)
    print(f"  NEW (untriaged): {len(new)}")
    for f in new:
        print_finding(f)
    if stale:
        print(f"  STALE (triaged before, not seen this run): {len(stale)}")
        for rec in stale:
            print(f"    {rec['file']}:{rec['line']}: [{rec['rule']}] verdict={rec['verdict']}")

    known_fp = by_verdict.get("false_positive", [])
    if args.fail_on_known_fp and known_fp:
        print(f"  REGRESSION: {len(known_fp)} finding(s) triaged as false_positive are still produced")
        for f in known_fp:
            print_finding(f)
        sys.exit(1)
    if new:
        sys.exit(1)


def cmd_mark(args: argparse.Namespace) -> None:
    if args.verdict not in VERDICTS:
        sys.exit(f"verdict must be one of {VERDICTS}, got {args.verdict!r}")

    rec = {
        "file": args.file,
        "line": args.line,
        "rule": args.rule,
        "verdict": args.verdict,
        "note": args.note or "",
    }
    if args.end_line:
        rec["end_line"] = args.end_line

    if args.repo_dir:
        repo_dir = Path(args.repo_dir).expanduser().resolve()
        owner, repo = repo_owner_and_name(repo_dir)
        sha = commit_sha(repo_dir)
        rec["commit"] = sha
        rec["permalink"] = build_permalink(owner, repo, sha, rec)

    store = load_shard(args.repo_slug, args.rule)
    store[(args.file, args.line, args.rule)] = rec
    save_shard(args.repo_slug, args.rule, store)
    print(f"marked {args.file}:{args.line} [{args.rule}] = {args.verdict}")
    if rec.get("permalink"):
        print(f"  {rec['permalink']}")


def cmd_list(args: argparse.Namespace) -> None:
    store = scope_store(load_shard(args.repo_slug, args.rule) if args.rule else load_all(args.repo_slug), as_globs(args.glob))
    for rec in sorted(store.values(), key=lambda r: (r["file"], r["line"], r["rule"])):
        if args.verdict and rec["verdict"] != args.verdict:
            continue
        note = f" — {rec['note']}" if rec.get("note") else ""
        print(f"{rec['file']}:{rec['line']}: [{rec['rule']}] {rec['verdict']}{note}")


def clopper_pearson_upper(k: int, n: int, alpha: float = 0.05) -> float:
    """One-sided exact upper bound on a binomial rate: the p where P(X <= k | p) = alpha."""
    if n <= 0 or not 0 <= k <= n:
        raise ValueError(f"need n > 0 and 0 <= k <= n, got k={k}, n={n}")
    if not 0 < alpha < 1:
        raise ValueError(f"alpha must be in (0, 1), got {alpha}")
    if k == n:
        return 1.0

    def cdf(p: float) -> float:
        # Log-space terms: math.comb(n, i) * p**i overflows a float for large n.
        log_p, log_q = math.log(p), math.log1p(-p)
        return sum(
            math.exp(
                math.lgamma(n + 1) - math.lgamma(i + 1) - math.lgamma(n - i + 1)
                + i * log_p + (n - i) * log_q
            )
            for i in range(k + 1)
        )

    lo, hi = k / n, 1.0
    for _ in range(100):
        mid = (lo + hi) / 2
        if mid <= 0.0 or mid >= 1.0:
            break
        if cdf(mid) > alpha:
            lo = mid
        else:
            hi = mid
    return hi


def wilson_upper(k: int, n: int, z: float = 1.96) -> float:
    """Upper end of the two-sided 95% Wilson interval (the ADR-006 ship rule's statistic)."""
    if n <= 0:
        raise ValueError("n must be positive")
    p = k / n
    d = 1 + z * z / n
    centre = p + z * z / (2 * n)
    half = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n))
    return (centre + half) / d


def gate_counts(slugs: list[str], rule: str | None, borderline: str, globs: list[str] | None = None) -> tuple[int, int, int]:
    """(false positives, judged n, borderline) pooled over `slugs`. `borderline`
    (`needs_discussion`) counts as a false positive, a true positive, or is excluded."""
    fp = judged = borderline_n = 0
    for slug in slugs:
        store = scope_store(load_shard(slug, rule) if rule else load_all(slug), globs or [])
        for rec in store.values():
            verdict = rec["verdict"]
            if verdict not in VERDICTS:
                sys.exit(f"{slug}: unknown verdict {verdict!r} at {rec['file']}:{rec['line']}")
            if verdict == "needs_discussion":
                borderline_n += 1
                if borderline == "exclude":
                    continue
                fp += borderline == "fp"
            else:
                fp += verdict == "false_positive"
            judged += 1
    return fp, judged, borderline_n


def cmd_gate(args: argparse.Namespace) -> None:
    args.repo_slug = list(dict.fromkeys(args.repo_slug))
    if args.min_n < 0 or not 0 < args.alpha < 1:
        sys.exit("--min-n must be >= 0 and --alpha in (0, 1)")
    globs = as_globs(args.glob)
    fp, n, borderline_n = gate_counts(args.repo_slug, args.rule, args.borderline, globs)
    scope = ", ".join(args.repo_slug) + (f" [{args.rule}]" if args.rule else "") + (f" ({', '.join(globs)})" if globs else "")
    print(f"=== gate: {scope} ===")
    if n == 0:
        print("no triaged findings", file=sys.stderr)
        sys.exit(2)
    if args.method == "wilson":
        upper = wilson_upper(fp, n)
        label = "two-sided 95% Wilson upper bound"
    else:
        upper = clopper_pearson_upper(fp, n, args.alpha)
        label = f"one-sided {1 - args.alpha:.0%} Clopper-Pearson upper bound"
    print(f"judged n={n} (borderline {borderline_n} counted as {args.borderline}), false positives={fp}")
    print(f"FP rate {fp / n:.1%}, {label} {upper:.1%}")
    ok = n >= args.min_n and upper <= args.max_fp
    print(f"bar: n >= {args.min_n} and upper bound <= {args.max_fp:.0%} -> {'PASS' if ok else 'FAIL'}")
    if not ok:
        sys.exit(1)


def cmd_sample(args: argparse.Namespace) -> None:
    if args.mode == "native" and not args.glob:
        sys.exit("--glob is required for --mode native")
    repo_dir = Path(args.repo_dir).expanduser().resolve()
    findings = run_checker(repo_dir, args.checker, args.glob, args.kibitzer_bin, args.mode)
    if args.rule:
        findings = [f for f in findings if f["rule"] == args.rule]
    store = load_shard(args.repo_slug, args.rule) if args.rule else load_all(args.repo_slug)
    _, new, _ = diff_against_store(findings, store)
    # Sort first so the draw depends only on (--seed, the finding set), not checker output order.
    new.sort(key=lambda f: (f["file"], f["line"], f["rule"]))
    chosen = random.Random(args.seed).sample(new, min(args.n, len(new)))
    chosen.sort(key=lambda f: (f["file"], f["line"], f["rule"]))
    print(f"# {len(chosen)} of {len(new)} untriaged findings, seed={args.seed}", file=sys.stderr)
    for f in chosen:
        print(json.dumps(f, sort_keys=True, ensure_ascii=False))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p_run = sub.add_parser("run", help="run a checker against a repo and diff against triaged findings")
    p_run.add_argument("--repo-slug", required=True)
    p_run.add_argument("--repo-dir", required=True)
    p_run.add_argument("--checker", required=True)
    p_run.add_argument(
        "--mode",
        choices=("native", "architecture"),
        default="native",
        help="'architecture' runs a whole-repo checker (check::lookup_any_architecture_checker) "
        "once against the repo root instead of looping per file",
    )
    p_run.add_argument(
        "--glob", action="append",
        help="e.g. '*.go' — required for --mode native; repeat it for a language with several globs "
        "(JavaScript: '*.js' '*.jsx' '*.mjs' '*.cjs'). Also scopes the triage store to matching files, so a "
        "per-language run in a mixed-language repo does not report another language's records as STALE",
    )
    p_run.add_argument("--rule", help="filter to one rule id, e.g. flag-argument")
    p_run.add_argument("--show-known", action="store_true", help="also print already-triaged findings")
    p_run.add_argument(
        "--fail-on-known-fp",
        action="store_true",
        help="regression check: exit 1 if any finding triaged false_positive is still produced "
        "(a fixed one shows up as STALE; a finding whose line shifted shows as NEW plus STALE, "
        "so this cannot tell fixed from moved - re-triage after the repo moves)",
    )
    p_run.add_argument("--kibitzer-bin", default=os.environ.get("KIBITZER_BIN", "kibitzer"))
    p_run.set_defaults(func=cmd_run)

    p_mark = sub.add_parser("mark", help="record or update one finding's verdict")
    p_mark.add_argument("--repo-slug", required=True)
    p_mark.add_argument("--repo-dir", help="local clone root — used to stamp the commit SHA + a GitHub permalink")
    p_mark.add_argument("--file", required=True, help="path relative to the repo root")
    p_mark.add_argument("--line", required=True, type=int)
    p_mark.add_argument("--end-line", type=int, help="last line of the flagged section, if it spans more than one")
    p_mark.add_argument("--rule", required=True)
    p_mark.add_argument("--verdict", required=True, choices=VERDICTS)
    p_mark.add_argument("--note")
    p_mark.set_defaults(func=cmd_mark)

    p_list = sub.add_parser("list", help="list triaged findings for a repo")
    p_list.add_argument("--repo-slug", required=True)
    p_list.add_argument("--rule", help="filter to one rule id's shard")
    p_list.add_argument("--verdict", choices=VERDICTS)
    p_list.add_argument("--glob", action="append", help="only records whose file matches (repeatable)")
    p_list.set_defaults(func=cmd_list)

    p_gate = sub.add_parser(
        "gate",
        help="pooled FP rate and one-sided Clopper-Pearson upper bound over triaged findings; "
        "exit 1 unless n >= --min-n and the bound <= --max-fp",
    )
    p_gate.add_argument("--repo-slug", required=True, nargs="+")
    p_gate.add_argument("--rule", help="filter to one rule id's shard")
    p_gate.add_argument(
        "--method",
        choices=("clopper-pearson", "wilson"),
        default="clopper-pearson",
        help="clopper-pearson (+ --max-fp 0.30 --min-n 32) is the write-time go/no-go bar "
        "(docs/arch-model-incremental.md); wilson (+ --max-fp 0.40 --min-n 30) is the ADR-006 ship rule",
    )
    p_gate.add_argument("--glob", action="append", help="pool only records whose file matches (repeatable): one language of a mixed repo")
    p_gate.add_argument("--max-fp", type=float, default=0.30)
    p_gate.add_argument("--min-n", type=int, default=32)
    p_gate.add_argument("--alpha", type=float, default=0.05)
    p_gate.add_argument(
        "--borderline",
        choices=("fp", "tp", "exclude"),
        default="fp",
        help="how to count needs_discussion verdicts (default fp: borderline counts against the check)",
    )
    p_gate.set_defaults(func=cmd_gate)

    p_sample = sub.add_parser("sample", help="seeded sample of untriaged findings, as JSON lines for a judge")
    p_sample.add_argument("--repo-slug", required=True)
    p_sample.add_argument("--repo-dir", required=True)
    p_sample.add_argument("--checker", required=True)
    p_sample.add_argument("--mode", choices=("native", "architecture"), default="native")
    p_sample.add_argument("--glob", action="append")
    p_sample.add_argument("--rule")
    p_sample.add_argument("--n", type=int, required=True)
    p_sample.add_argument("--seed", type=int, required=True)
    p_sample.add_argument("--kibitzer-bin", default=os.environ.get("KIBITZER_BIN", "kibitzer"))
    p_sample.set_defaults(func=cmd_sample)

    args = parser.parse_args()
    try:
        args.func(args)
    except (subprocess.TimeoutExpired, OSError) as error:
        parser.exit(1, f"Corpus operation failed: {error}\n")


if __name__ == "__main__":
    main()
