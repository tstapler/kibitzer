#!/usr/bin/env python3
"""Inject known smells into real corpus code and measure checker recall (docs/smell-injection.md).

Complements scripts/seeded-recall.py: those cases are one author's idea of a smell, these start from
code that real reviewers accepted. A mutation inserts one smell into one function of a gofmt'd Go
file. A *hit* is a finding for the target rule located inside the mutated function, in a function
that had no such finding before. A function that already carried the rule cannot show a gain, so
that trial is counted as `saturated` and left out of the recall denominator.

The `go-*` mutations are judged differently: a hit must be on a line the mutation inserted (see MARKER).
Controls (`noop`, and a near miss per go-* rule) must show 0 hits or the harness is counting
something else.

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
from types import SimpleNamespace
from collections import defaultdict
from pathlib import Path

_spec = importlib.util.spec_from_file_location(
    "seeded_recall", Path(__file__).with_name("seeded-recall.py"))
recall = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(recall)
_lspec = importlib.util.spec_from_file_location("inject_langs", Path(__file__).with_name("inject-langs.py"))
langs = importlib.util.module_from_spec(_lspec)
_lspec.loader.exec_module(langs)
_cspec = importlib.util.spec_from_file_location("inject_langs_cfamily", Path(__file__).with_name("inject-langs-cfamily.py"))
cfamily = importlib.util.module_from_spec(_cspec)
_cspec.loader.exec_module(cfamily)

SYNTAX_RULES = "syntax-rules"
# Params may not contain parentheses: a func-typed parameter would be cut at its first `)`.
FUNC_RE = re.compile(r"^func (?:\([^)]*\) )?\w+\(([^()]*)\)([^{\n]*)\{$")
FINDING_LINE_RE = re.compile(r"^.+?:(\d+): \[([^\]]+)\]")
# The go-* checkers print `path:line: message` with no `[rule]`; their rule is the checker name.
PLAIN_FINDING_RE = re.compile(r"^.+?:(\d+): \S")
MIN_LINES, MAX_LINES = 30, 600
GENERATED_RE = re.compile(r"^// Code generated .* DO NOT EDIT\.?$", re.M)
SKIP_DIRS = {".git", "vendor", "testdata", "node_modules", "third_party"}
HIT, MISS, SKIP, SATURATED = "hit", "miss", "skip", "saturated"
NL = "\n"


def top_level_funcs(lines):
    """(header_idx, end_idx, params, tail) for single-line-header funcs ending at a column-0 `}`."""
    out = []
    for i, line in enumerate(lines):
        m = FUNC_RE.match(line)
        if not m or "..." in m.group(1):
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
    return NL.join(lines[: i + 1] + prefix.splitlines() + lines[i + 1: j] + suffix.splitlines() + lines[j:]) + NL


def _add_params(lines, fn, extra):
    i, _, params, _ = fn
    sep = ", " if params.strip() else ""
    header = lines[i].replace(f"({params})", f"({params}{sep}{extra})", 1)
    return lines[:i] + [header] + lines[i + 1:]


def _void_only(mutate):
    """Return/branch mutations need a function with no results, or the inserted `return` is invalid."""
    return lambda lines, fn: None if fn[3] else mutate(lines, fn)


def m_noop(lines, fn):
    """Trailing comment on the header: changes the bytes but not any line count, which length rules read."""
    return NL.join(lines[: fn[0]] + [lines[fn[0]] + " // kibitzer-inject-noop"] + lines[fn[0] + 1:]) + NL


def m_long_parameter_list(lines, fn):
    return NL.join(_add_params(lines, fn, ", ".join(f"extra{k} int" for k in range(1, 8)))) + NL


def m_flag_argument(lines, fn):
    return _with_body(_add_params(lines, fn, "verbose bool"), fn, "if verbose {\n_ = 1\n} else {\n_ = 2\n}")


def m_deep_nesting(lines, fn):
    return _with_body(lines, fn, "if true {\n" * 6, "}\n" * 6)


def m_long_function(lines, fn):
    return _with_body(lines, fn, NL.join(f"_ = {k}" for k in range(1, 121)))


def m_unreachable_code(lines, fn):
    return _with_body(lines, fn, "return\n_ = 0")


def m_replace_magic_literal(lines, fn):
    return _with_body(lines, fn, "_ = 31536000\n_ = 31536000\n_ = 31536000")


def m_consolidate_conditional(lines, fn):
    return _with_body(lines, fn, "if 1 > 2 {\nreturn\n}\nif 3 > 4 {\nreturn\n}\nif 5 > 6 {\nreturn\n}")


def m_decompose_conditional(lines, fn):
    return _with_body(lines, fn, "if 1 < 2 && 3 < 4 || 5 < 6 && 7 < 8 || 9 < 10 && 11 < 12 {\n_ = 1\n}")


def m_remove_control_flag(lines, fn):
    return _with_body(lines, fn, "done := false\nfor !done {\ndone = true\n}")


def m_extract_variable(lines, fn):
    return _with_body(lines, fn, "if a(b(c(d(e(f(1)))))) > 0 {\n_ = 1\n}")


def m_go_ignored_error(lines, fn):
    return _with_body(lines, fn, "kibitzerInjected, _ := kibitzerInjectedLookup(1)\n_ = kibitzerInjected")


def m_go_error_context(lines, fn):
    """The checker stays silent unless the file shows a wrapping convention (two %w sites), so add two,
    on other names so the passthrough is not treated as already wrapped."""
    wraps = "\n".join(f'_ = fmt.Errorf("kibitzerInjected: %w", kibitzerInjectedCause{k})' for k in (1, 2))
    return _with_body(lines, fn, f"{wraps}\nif kibitzerInjectedErr != nil {{\nreturn kibitzerInjectedErr\n}}")


def m_go_type_switch_density(lines, fn):
    cases = "".join(f"case {t}:\n_ = kibitzerInjected\n" for t in ("int", "string", "bool", "float64", "[]byte"))
    return _with_body(lines, fn, f"switch kibitzerInjected := anything.(type) {{\n{cases}}}")


def m_go_blank_imports(lines, fn):
    """File-level: a blank import with no comment, right after the package clause."""
    at = next((k for k, line in enumerate(lines) if line.startswith("package ")), None)
    if at is None:
        return None
    return NL.join(lines[: at + 1] + ["", 'import _ "example.invalid/kibitzerInjected"'] + lines[at + 1:]) + NL


def m_control_go_ignored_error(lines, fn):
    """Near miss: the blank is in the first slot, which the rule leaves alone."""
    return _with_body(lines, fn, "_, kibitzerInjected := kibitzerInjectedLookup(1)\n_ = kibitzerInjected")


def m_control_go_error_context(lines, fn):
    """Near miss: the convention is established and the error is wrapped, not passed through bare."""
    wraps = "\n".join(f'_ = fmt.Errorf("kibitzerInjected: %w", kibitzerInjectedCause{k})' for k in (1, 2))
    return _with_body(lines, fn, f'{wraps}\nif kibitzerInjectedErr != nil {{\nreturn fmt.Errorf("kibitzerInjected: %w", kibitzerInjectedErr)\n}}')


def m_control_go_type_switch_density(lines, fn):
    cases = "".join(f"case {t}:\n_ = kibitzerInjected\n" for t in ("int", "string", "bool"))
    return _with_body(lines, fn, f"switch kibitzerInjected := anything.(type) {{\n{cases}}}")


def m_control_go_blank_imports(lines, fn):
    mutated = m_go_blank_imports(lines, fn)
    return None if mutated is None else mutated.replace('"example.invalid/kibitzerInjected"', '"example.invalid/kibitzerInjected" // registers handlers', 1)


MUTATIONS = {
    "noop": m_noop,
    "long-parameter-list": m_long_parameter_list,
    "flag-argument": m_flag_argument,
    "deep-nesting": m_deep_nesting,
    "long-function": m_long_function,
    "unreachable-code": _void_only(m_unreachable_code),
    "replace-magic-literal": m_replace_magic_literal,
    "consolidate-conditional": _void_only(m_consolidate_conditional),
    "decompose-conditional": m_decompose_conditional,
    "remove-control-flag": m_remove_control_flag,
    "extract-variable": m_extract_variable,
    "go-ignored-error": m_go_ignored_error,
    "go-error-context": m_go_error_context,
    "go-type-switch-density": m_go_type_switch_density,
    "go-blank-imports": m_go_blank_imports,
    "control-go-ignored-error": m_control_go_ignored_error,
    "control-go-error-context": m_control_go_error_context,
    "control-go-type-switch-density": m_control_go_type_switch_density,
    "control-go-blank-imports": m_control_go_blank_imports,
}
# Mutations whose rule belongs to another checker; everything else is a syntax-rules rule.
GO_RULES = ("go-ignored-error", "go-error-context", "go-type-switch-density", "go-blank-imports")
# A near-miss control is scored against the rule it must NOT trigger; it must show 0 hits.
TARGET_RULE = {**{r: r for r in GO_RULES}, **{f"control-{r}": r for r in GO_RULES}}
CHECKER_FOR = dict(TARGET_RULE)
# Token that appears on the lines of a go-* mutation that matter and nowhere in the corpus source
# (run_trial skips a file that contains it). A hit must be on such a line, so a finding the mutation
# merely unmasked elsewhere in the function (e.g. by opening a checker's gate) is not one.
MARKER = dict.fromkeys(GO_RULES, "kibitzerInjected")


def gofmt(source):
    """Formatted source, or None if it does not parse."""
    done = subprocess.run(["gofmt", "-e"], input=source, capture_output=True, text=True)
    return done.stdout if done.returncode == 0 else None


GO = SimpleNamespace(
    name="go", ext=".go", checker=SYNTAX_RULES, discover=lambda source: top_level_funcs(source.splitlines()), normalise=gofmt, mutations=MUTATIONS,
    # The checker skips generated files for several rules, so they would only add false misses.
    is_candidate=lambda path, text: not GENERATED_RE.search(text), skip_dirs=SKIP_DIRS)
LANGS = {"go": GO, **langs.LANGS, **cfamily.LANGS}
TITLES = {"go": "Go", "python": "Python", "typescript": "TypeScript", "javascript": "JavaScript", "java": "Java", "kotlin": "Kotlin"}


def findings(binary, source, scratch, checker=SYNTAX_RULES, ext=".go"):
    """([(line, rule)], None) for `source`, or (None, error)."""
    name = f"code{ext}"
    (Path(scratch) / name).write_text(source)
    spec = {"checker": checker, "mode": "native", "target": name, "dir": str(scratch)}
    stdout, err = recall.run_case_output(binary, spec)
    if err:
        return None, err
    found = []
    for line in stdout.splitlines():
        m = FINDING_LINE_RE.match(line)
        if m:
            found.append((int(m.group(1)), m.group(2)))
        elif checker != SYNTAX_RULES and (m := PLAIN_FINDING_RE.match(line)):
            found.append((int(m.group(1)), checker))
    return found, None


def in_span(found, rule, lo, hi):
    return [f for f in found if lo <= f[0] <= hi and (rule is None or f[1] == rule)]


def candidate_files(repo, rng, count, lang=GO):
    files = []
    for root, dirs, names in os.walk(repo):
        dirs[:] = sorted(d for d in dirs if d not in lang.skip_dirs)
        files += [os.path.join(root, n) for n in sorted(names) if n.endswith(lang.ext) and not n.endswith("_test.go")]
    rng.shuffle(files)
    picked = []
    for path in files:
        try:
            text = Path(path).read_text(errors="replace")
        except OSError:
            continue
        if not lang.is_candidate(path, text) or not MIN_LINES <= len(text.splitlines()) <= MAX_LINES:
            continue
        picked.append(path)
        if len(picked) == count:
            break
    return picked


def judge(rule, before, after, span_before, span_after):
    """Verdict for one mutated function given findings before and after."""
    if rule == "noop":
        return HIT if len(in_span(after, None, *span_after)) > len(in_span(before, None, *span_before)) else MISS
    if in_span(before, rule, *span_before):
        return SATURATED
    return HIT if in_span(after, rule, *span_after) else MISS


def on_marked_lines(found, source, marker):
    """Findings located on a line of `source` that contains `marker`."""
    text = source.splitlines()
    return [f for f in found if 0 < f[0] <= len(text) and marker in text[f[0] - 1]]


def run_trial(binary, rule, mutate, original, rng, scratch, lang=GO):
    """-> (verdict, detail); verdict is hit/miss/skip/saturated/error."""
    target = TARGET_RULE.get(rule) or (rule[len("control-"):] if rule.startswith("control-") else rule)
    lines = original.splitlines()
    funcs = lang.discover(original)
    rng.shuffle(funcs)
    checker = CHECKER_FOR.get(rule, lang.checker)
    marker = MARKER.get(target)
    if marker and marker in original:
        return SKIP, "file already contains the injection marker"
    before, err = findings(binary, original, scratch, checker, lang.ext)
    if err:
        return "error", err
    for fn in funcs:
        mutated = mutate(lines, fn)
        formatted = lang.normalise(mutated) if mutated is not None else None
        if formatted is None:
            continue
        after, err = findings(binary, formatted, scratch, checker, lang.ext)
        if err:
            return "error", err
        grown = len(formatted.splitlines()) - len(lines)
        if marker:
            marked = on_marked_lines(after, formatted, marker)
            return (HIT if any(f[1] == target for f in marked) else MISS), ""
        lo = (fn[6] if len(fn) > 6 else fn[0]) + 1   # a finding on an annotated function sits on its first annotation
        return judge(target, before, after, (lo, fn[1] + 1), (lo, fn[1] + 1 + grown)), ""
    return SKIP, "no applicable function"


def trial_rng(seed, path, rule):
    """Per (file, rule) stream so a run on a rule subset picks the same functions as a full run."""
    return random.Random(f"{seed}:{path}:{rule}")


def collect(binary, repos, rules, per_repo, seed, lang=GO):
    stats = defaultdict(lambda: defaultdict(lambda: defaultdict(int)))
    errors = []
    with tempfile.TemporaryDirectory() as scratch:
        for repo in repos:
            for path in candidate_files(repo, random.Random(f"{seed}:{repo}"), per_repo, lang):
                formatted = lang.normalise(Path(path).read_text(errors="replace"))
                if formatted is None:
                    stats["_unparseable"][repo.name]["n"] += 1
                    continue
                for rule in rules:
                    verdict, detail = run_trial(binary, rule, lang.mutations[rule], formatted,
                                                trial_rng(seed, path, rule), scratch, lang)
                    if verdict == "error":
                        errors.append({"file": path, "rule": rule, "error": detail})
                    else:
                        stats[rule][repo.name][verdict] += 1
    return stats, errors


def summarise(stats, rules):
    report = {}
    for rule in rules:
        total = defaultdict(int)
        for counts in stats[rule].values():
            for key, n in counts.items():
                total[key] += n
        hit, miss = total[HIT], total[MISS]
        lo, hi = recall.wilson(hit, hit + miss) if hit + miss else (0.0, 1.0)
        report[rule] = {"hit": hit, "miss": miss, "skip": total[SKIP], "saturated": total[SATURATED],
                        "wilson_lo": lo, "wilson_hi": hi,
                        "by_repo": {r: dict(c) for r, c in stats[rule].items()}}
    return report


def print_report(report):
    for rule, r in report.items():
        n = r["hit"] + r["miss"]
        print(f"{rule:26} {r['hit']:4}/{n:<4} ({(r['hit'] / n if n else 0):4.0%})  "
              f"95% {r['wilson_lo']:.2f}-{r['wilson_hi']:.2f}  skipped {r['skip']}  saturated {r['saturated']}")


def resolve_inputs(args):
    binary = shutil.which(args.bin) or args.bin
    lang = LANGS[args.lang]
    needs = {"go": "gofmt", "typescript": "tsc"}.get(lang.name) or getattr(lang, "needs", None)
    if not Path(binary).exists() or (needs and shutil.which(needs) is None):
        sys.exit(f"need a kibitzer binary{f' and {needs} on PATH' if needs else ''}")
    repos = [Path(r).expanduser() for r in args.repos]
    missing = [str(r) for r in repos if not r.is_dir()]
    if missing:
        sys.exit(f"repo path not found: {', '.join(missing)}")
    rules = list(dict.fromkeys(args.rules.split(","))) if args.rules else list(getattr(lang, "default_rules", lang.mutations))
    unknown = [r for r in rules if r not in lang.mutations]
    if unknown:
        sys.exit(f"unknown mutation(s): {', '.join(unknown)}")
    return str(Path(binary).resolve()), repos, rules, lang


def cmd_run(args):
    binary, repos, rules, lang = resolve_inputs(args)
    stats, errors = collect(binary, repos, rules, args.per_repo, args.seed, lang)
    report = summarise(stats, rules)
    print_report(report)
    unparseable = sum(c["n"] for c in stats["_unparseable"].values())
    if unparseable:
        print(f"{unparseable} sampled file(s) were not valid {TITLES[lang.name]} source and were not measured")
    for e in errors[:10]:
        print(f"ERROR {e['rule']} {e['file']}: {e['error']}", file=sys.stderr)
    if args.json:
        Path(args.json).write_text(json.dumps({"errors": errors, "unparseable_files": unparseable, "rules": report}, indent=2))
    unmeasured = [rule for rule, r in report.items() if not r["hit"] + r["miss"]]
    if unmeasured:
        print(f"no trials were measured for: {', '.join(unmeasured)} (no usable files, every trial "
              "skipped or saturated, or a mutation that never yields valid Go)", file=sys.stderr)
        return 2
    controls = [r for r in report if r == "noop" or r.startswith("control-")]
    return 2 if errors or any(report[r]["hit"] for r in controls) else 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    run = sub.add_parser("run")
    run.add_argument("--lang", choices=sorted(LANGS), default="go")
    run.add_argument("--repos", nargs="+", required=True)
    run.add_argument("--per-repo", type=int, default=40)
    run.add_argument("--seed", type=int, default=1)
    run.add_argument("--bin", default="kibitzer")
    run.add_argument("--rules", help="comma-separated subset (default: every mutation of the language except those a "
                                     "checker does not implement yet, which are marked pending; include noop)")
    run.add_argument("--json")
    run.set_defaults(func=cmd_run)
    args = ap.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
