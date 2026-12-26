#!/usr/bin/env python3
"""JavaScript, Java and Kotlin support for scripts/inject-smells.py (docs/smell-injection.md).

Same shape as scripts/inject-langs.py: functions are found by a regex on one-line headers whose
closing brace sits alone at the header's indentation (there is no parser a script can call for all
three), a mutation is a self-contained block inserted before the function's first body statement, and
"valid" means the mutated file still parses (`node --check`, `javac` stopped after parsing,
`kotlinc` with no `syntax error` diagnostic), not that it still compiles.

`consolidate-conditional` and `remove-control-flag` are the Tier 1 conditional-smell rules of the
non-Rust parity extraction (plan T1.5); `syntax-rules` implements them for Go only, so for these
languages they are in the catalog but off by default (`pending`) until their checker lands.
"""
import importlib.util
import re
import shutil
import subprocess
import tempfile
from pathlib import Path
from types import SimpleNamespace

_spec = importlib.util.spec_from_file_location("inject_langs", Path(__file__).with_name("inject-langs.py"))
base = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(base)

NL = "\n"
CONTROL_WORDS = {"if", "for", "while", "switch", "catch", "with", "return", "else", "do", "try", "new",
                 "await", "synchronized", "when", "throw"}
TEST_DIRS = {"test", "tests", "__tests__", "e2e", "testing", "testdata", "generated", "build", "dist", "out"}
SKIP_DIRS = {".git", "node_modules", "vendor", "third_party", "build", "dist", "out", "target", ".gradle", "coverage"}

JS_DECL = re.compile(
    r"^(?P<ind>[ \t]*)(?:(?:export|default|static|async)\s+)*(?:function\*?\s+)?(?P<name>[\w$]+)\s*"
    r"\((?P<params>[^()]*)\)\s*\{$")
JAVA_DECL = re.compile(
    r"^(?P<ind>[ \t]+)(?:(?:public|protected|private|static|final|synchronized|abstract|default|native|strictfp)\s+)*"
    r"(?:<[^>()]+>\s+)?(?P<ret>[\w$.<>\[\]?,]+(?: [\w$.<>\[\]?,]+)*?)\s+(?P<name>[\w$]+)\((?P<params>[^()]*)\)"
    r"(?P<tail>\s*throws\s+[\w$.,\s]+?)?\s*\{$")
KOTLIN_DECL = re.compile(
    r"^(?P<ind>[ \t]*)(?:(?:public|private|protected|internal|override|open|abstract|final|inline|suspend|operator|"
    r"infix|tailrec|external|actual|expect)\s+)*fun\s+(?:<[^>()]+>\s+)?(?P<name>[\w$.`]+)\((?P<params>[^()]*)\)"
    r"(?P<tail>\s*:\s*[^{=\s](?:[^{=]*[^{=\s])?)?\s*\{$")


# Longer lines are not function headers; the cap also bounds regex backtracking on pathological input.
MAX_HEADER_CHARS = 400
JAVA_MODIFIERS = {"public", "protected", "private", "static", "final", "synchronized", "abstract", "default",
                  "native", "strictfp"}


def _first_line(lines, header):
    """Index of the first line of the declaration: the checker reports annotated Java/Kotlin functions at
    their first annotation line, so the judged span must start there."""
    i = header
    while i > 0 and lines[i - 1].strip().startswith("@"):
        i -= 1
    return i


def discover(decl):
    """(header_idx, end_idx, params, tail, indent, body_idx, first_idx) like the TypeScript finder plus the
    index of the first annotation line, for `decl` headers."""
    def find(source):
        lines = source.splitlines()
        out = []
        for i, line in enumerate(lines):
            m = decl.match(line) if len(line) <= MAX_HEADER_CHARS else None
            if not m or m["name"] in CONTROL_WORDS or "..." in m["params"] or "{" in m["params"]:
                continue
            if "ret" in decl.groupindex and set(m["ret"].split()) <= JAVA_MODIFIERS:
                continue    # a constructor: the modifier backtracked into the return type, and no checker rule reads it
            ind = m["ind"]
            for j in range(i + 1, len(lines)):
                if lines[j] == ind + "}":
                    if j > i + 1:
                        body = lines[i + 1]
                        out.append((i, j, m["params"], (m.groupdict().get("tail") or "").strip(),
                                    body[: len(body) - len(body.lstrip())] or ind + "  ", i + 1, _first_line(lines, i)))
                    break
                if lines[j].strip() and not lines[j].startswith(ind):
                    break
        return out
    return find


# ------------------------------------------------------------- validity

def _tool(name):
    path = shutil.which(name)
    if path is None:
        raise RuntimeError(f"{name} is not on PATH")
    return path


def _scratch_check(source, filename, argv, bad):
    """Run `argv(path)` on `source` written to `filename`; True when it parses. A tool that fails in an
    unexpected way raises, so a broken tool cannot read as "no syntax errors"."""
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / filename
        path.write_text(source)
        done = subprocess.run(argv(str(path), tmp), capture_output=True, text=True, cwd=tmp, timeout=180)
    return bad(done)


def js_normalise(source):
    def bad(done):
        if done.returncode not in (0, 1):
            raise RuntimeError(f"node --check failed (exit {done.returncode}): {done.stderr.strip()[:200]}")
        return done.returncode == 0
    ok = _scratch_check(source, "code.js", lambda p, _: [_tool("node"), "--check", p], bad)
    return (source if source.endswith(NL) else source + NL) if ok else None


def java_normalise(source):
    def bad(done):
        if done.returncode not in (0, 1):
            raise RuntimeError(f"javac failed (exit {done.returncode}): {done.stderr.strip()[:200]}")
        return done.returncode == 0
    ok = _scratch_check(source, "Code.java", lambda p, tmp: [
        _tool("javac"), "-proc:none", "-XDshould-stop.ifNoError=PARSE", "-XDshould-stop.ifError=PARSE", "-d", tmp, p], bad)
    return (source if source.endswith(NL) else source + NL) if ok else None


def kotlin_normalise(source):
    def bad(done):
        text = done.stdout + done.stderr
        # kotlinc reports unresolved references for corpus code without its classpath; only a syntax
        # diagnostic makes the file invalid. Anything else odd (a crash, no diagnostics but a failure) raises.
        if "error: syntax error" in text:
            return False
        if done.returncode not in (0, 1) or (done.returncode == 1 and "error:" not in text):
            raise RuntimeError(f"kotlinc failed (exit {done.returncode}): {text.strip()[:200]}")
        return True
    ok = _scratch_check(source, "code.kt", lambda p, tmp: [_tool("kotlinc"), "-nowarn", "-d", str(Path(tmp) / "out"), p], bad)
    return (source if source.endswith(NL) else source + NL) if ok else None


# ------------------------------------------------------------ mutations

class Dialect(SimpleNamespace):
    """The few places where the three languages differ."""


JS = Dialect(sink="kibitzerSink({k});", semi=";", extra=lambda k: f"extra{k}", verbose=None, flag_decl="let done = false;")
JAVA = Dialect(sink="kibitzerSink({k});", semi=";", extra=lambda k: f"int extra{k}", verbose="boolean verbose",
               flag_decl="boolean done = false;")
KT = Dialect(sink="kibitzerSink({k})", semi="", extra=lambda k: f"extra{k}: Int = 0", verbose="verbose: Boolean = false",
             flag_decl="var done = false")


def _body(snippet):
    return lambda lines, fn: base._insert_at(lines, fn[5], snippet, fn[4])


def _nested(sink, depth):
    return "if (true) {\n" * depth + sink.format(k=1) + "\n" + "}\n" * depth


def _catalog(d):
    sink = d.sink
    semi = d.semi
    magic = lambda n: NL.join(sink.format(k=31536000) for _ in range(n))
    long_cond = "if (1 < 2 && 3 < 4 || 5 < 6 && 7 < 8 || 9 < 10 && 11 < 12) {\n  " + sink.format(k=1) + "\n}"
    near_cond = "if (1 < 2 && 3 < 4 || 5 < 6 && 7 < 8 || 9 < 10) {\n  " + sink.format(k=1) + "\n}"
    ret = "return" + semi

    def long_params(lines, fn):
        if re.search(r"\bextra\d", fn[2]):
            return None
        return NL.join(base._grow_header(lines, fn[0], fn[2], ", ".join(d.extra(k) for k in range(1, 8)))) + NL

    def flag(branch):
        def mutate(lines, fn):
            if d.verbose is None or re.search(r"\bverbose\b", fn[2]):
                return None
            return base._insert_at(base._grow_header(lines, fn[0], fn[2], d.verbose), fn[5], branch, fn[4])
        return mutate

    def noop(lines, fn):
        return NL.join(lines[: fn[0]] + [lines[fn[0]] + " // kibitzer-inject-noop"] + lines[fn[0] + 1:]) + NL

    flag_loop = d.flag_decl + "\nwhile (!done) {\n  done = true" + semi + "\n}"
    flag_read = d.flag_decl + "\nwhile (!done) {\n  " + sink.format(k="done") + "\n  done = true" + semi + "\n}"
    out = {
        "noop": noop,
        "long-parameter-list": long_params,
        "flag-argument": flag("if (verbose) {\n  " + sink.format(k=1) + "\n} else {\n  " + sink.format(k=2) + "\n}"),
        "deep-nesting": _body(_nested(sink, 6).rstrip(NL)),
        "long-function": _body(NL.join(sink.format(k=k) for k in range(2, 122))),
        "unreachable-code": _body(f"{ret}\n{sink.format(k=0)}"),
        "replace-magic-literal": _body(magic(3)),
        "decompose-conditional": _body(long_cond),
        "extract-variable": _body("if (a(b(c(d(e(f(1)))))) > 0) {\n  " + sink.format(k=1) + "\n}"),
        # Tier 1 conditional smells: no implementation outside Go yet (see the module docstring).
        "consolidate-conditional": _body(NL.join(f"if ({a} > {a + 1}) {{\n  {ret}\n}}" for a in (1, 3, 5))),
        "remove-control-flag": _body(flag_loop),
        # Near misses: each sits just under its rule's threshold or shape and must score 0 hits.
        "control-flag-argument": lambda lines, fn: None if d.verbose is None or re.search(r"\bverbose\b", fn[2]) else base._insert_at(
            base._grow_header(lines, fn[0], fn[2], d.verbose), fn[5], sink.format(k="verbose"), fn[4]),
        "control-long-parameter-list": lambda lines, fn: base._fill_params(lines, fn, d.extra),
        "control-long-function": lambda lines, fn: base._pad_to_forty(lines, fn, lambda k: sink.format(k=k)),
        "control-deep-nesting": _body(_nested(sink, 3).rstrip(NL)),
        "control-unreachable-code": _body(f"if (true) {{\n  {ret}\n}}\n{sink.format(k=0)}"),
        "control-replace-magic-literal": _body(magic(2)),
        "control-decompose-conditional": _body(near_cond),
        "control-extract-variable": _body("if (a(b(c(1))) > 0) {\n  " + sink.format(k=1) + "\n}"),
        "control-consolidate-conditional": _body(NL.join(f"if ({a} > {a + 1}) {{\n  {ret}\n}}" for a in (1, 3))),
        "control-remove-control-flag": _body(flag_read),
    }
    if d.verbose is None:
        del out["flag-argument"], out["control-flag-argument"]  # a no-op on plain JavaScript (docs/syntax-rules.md)
    return out


PENDING = ("consolidate-conditional", "remove-control-flag",
           "control-consolidate-conditional", "control-remove-control-flag")


def _lang(name, ext, checker, finder, normalise, dialect, is_candidate):
    mutations = _catalog(dialect)
    return SimpleNamespace(
        name=name, ext=ext, checker=checker, discover=discover(finder), normalise=normalise, mutations=mutations,
        is_candidate=is_candidate, skip_dirs=SKIP_DIRS, void_only=set(), needs={"javascript": "node", "java": "javac", "kotlin": "kotlinc"}[name],
        default_rules=[r for r in mutations if r not in PENDING], pending=[r for r in PENDING if r in mutations])


def _candidate(suffixes, name_endings):
    def is_candidate(path, text):
        p = Path(path)
        if p.name.endswith(name_endings) or p.name.endswith(".min.js") or p.suffix not in suffixes:
            return False
        if {part for part in p.parts} & TEST_DIRS or any(part.endswith(("Test", "Tests")) for part in p.parts):
            return False
        return not base.GENERATED.search(text[:2000])
    return is_candidate


JAVASCRIPT = _lang("javascript", ".js", "syntax-rules-javascript", JS_DECL, js_normalise, JS,
                   _candidate((".js",), (".test.js", ".spec.js")))
JAVA_LANG = _lang("java", ".java", "syntax-rules-java", JAVA_DECL, java_normalise, JAVA,
                  _candidate((".java",), ("Test.java", "Tests.java", "IT.java", "TestCase.java")))
KOTLIN = _lang("kotlin", ".kt", "syntax-rules-kotlin", KOTLIN_DECL, kotlin_normalise, KT,
               _candidate((".kt",), ("Test.kt", "Tests.kt")))
LANGS = {"javascript": JAVASCRIPT, "java": JAVA_LANG, "kotlin": KOTLIN}
