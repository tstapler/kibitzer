#!/usr/bin/env python3
"""Tests for scripts/inject-smells.py. Run: python3 -I scripts/test_inject_smells.py"""
import contextlib
import importlib.util
import io
import json
import os
import random
import shutil
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("inject", Path(__file__).with_name("inject-smells.py"))
inject = importlib.util.module_from_spec(spec)
spec.loader.exec_module(inject)

GO = """package p

func Add(a int, b int) int {
\treturn a + b
}

func Log(msg string) {
\tprintln(msg)
}
"""
BIG = "package p\n\n" + "".join(f"func F{k}(a int) {{\n\tprintln(a)\n}}\n\n" for k in range(10))

# Fake checker: reports `rule` at the line of the first line containing MARKER in code.go.
FIND = ("n=$(grep -n '{marker}' code.go | head -1 | cut -d: -f1)\n"
        "[ -n \"$n\" ] && {{ echo \"code.go:$n: [{rule}] m\"; exit 1; }}\nexit 0\n")


def finder(marker, rule):
    return FIND.format(marker=marker, rule=rule)


def fake_binary(directory, script):
    path = Path(directory) / "fake-kibitzer"
    path.write_text("#!/bin/sh\n" + script)
    path.chmod(0o755)
    return str(path)


def make_repo(root, name="repo"):
    repo = Path(root) / name
    repo.mkdir()
    (repo / "a.go").write_text(BIG)
    return repo


def run_main(*argv):
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        try:
            rc = inject.main(list(argv))
        except SystemExit as exit_:
            rc = exit_.code
    return rc, out.getvalue(), err.getvalue()


@unittest.skipIf(shutil.which("gofmt") is None, "gofmt not installed")
class MutationTests(unittest.TestCase):
    def funcs(self, source=GO):
        return inject.top_level_funcs(source.splitlines())

    def apply(self, name, fn_index=0, source=GO):
        return inject.MUTATIONS[name](source.splitlines(), self.funcs(source)[fn_index])

    def test_finds_top_level_functions_and_results(self):
        self.assertEqual([(f[2], f[3]) for f in self.funcs()], [("a int, b int", "int"), ("msg string", "")])

    def test_func_typed_and_variadic_parameters_are_not_targeted(self):
        src = "package p\n\nfunc A(f func(int) error, n int) {\n}\n\nfunc B(a ...int) {\n}\n\nfunc C(x int) {\n}\n"
        self.assertEqual([f[2] for f in self.funcs(src)], ["x int"])

    def test_every_mutation_produces_parseable_go_or_declines(self):
        for name in inject.MUTATIONS:
            for idx in range(2):
                out = self.apply(name, idx)
                if out is not None:
                    self.assertIsNotNone(inject.gofmt(out), f"{name} produced unparseable Go")

    def test_noop_adds_only_a_comment(self):
        out = self.apply("noop")
        self.assertEqual(out.replace(" // kibitzer-inject-noop", ""), GO)
        self.assertEqual(len(out.splitlines()), len(GO.splitlines()))

    def test_mutation_strengths_are_pinned(self):
        self.assertIn("extra7 int", self.apply("long-parameter-list"))
        self.assertIn("verbose bool", self.apply("flag-argument"))
        self.assertEqual(self.apply("deep-nesting").count("if true {"), 6)
        self.assertGreaterEqual(self.apply("long-function").count("_ = "), 120)
        self.assertEqual(self.apply("replace-magic-literal").count("_ = 31536000"), 3)
        self.assertIn("for !done {", self.apply("remove-control-flag"))
        self.assertIn("a(b(c(d(e(f(1))))))", self.apply("extract-variable"))

    def test_go_checker_mutation_strengths_are_pinned(self):
        self.assertIn("kibitzerInjected, _ := ", self.apply("go-ignored-error"))
        ctx = self.apply("go-error-context")
        self.assertEqual(ctx.count("%w"), 2)
        self.assertIn("return kibitzerInjectedErr", ctx)
        self.assertEqual(self.apply("go-type-switch-density").count("case "), 5)
        self.assertIn('import _ "example.invalid/kibitzerInjected"', self.apply("go-blank-imports"))

    def test_the_blank_import_goes_right_after_the_package_clause(self):
        out = self.apply("go-blank-imports").splitlines()
        self.assertEqual(out[0], "package p")
        self.assertEqual(out[2], 'import _ "example.invalid/kibitzerInjected"')

    def test_blank_import_mutation_declines_a_file_without_a_package_clause(self):
        self.assertIsNone(inject.m_go_blank_imports(["func A() {", "}"], (0, 1, "", "")))

    def test_return_mutations_decline_functions_with_results(self):
        for name in ("unreachable-code", "consolidate-conditional"):
            self.assertIsNone(self.apply(name, 0), name)
            self.assertIsNotNone(self.apply(name, 1), name)


@unittest.skipIf(shutil.which("gofmt") is None, "gofmt not installed")
class TrialTests(unittest.TestCase):
    def trial(self, script, rule="long-parameter-list", source=GO, seed=1):
        with tempfile.TemporaryDirectory() as tmp:
            binary = fake_binary(tmp, script)
            return inject.run_trial(binary, rule, inject.MUTATIONS[rule], source, random.Random(seed), tmp)[0]

    def test_new_finding_inside_the_mutated_function_is_a_hit(self):
        self.assertEqual(self.trial(finder("extra7 int", "long-parameter-list")), "hit")

    def test_a_function_that_already_had_the_rule_is_saturated_not_a_miss(self):
        script = ("echo 'code.go:3: [long-parameter-list] m'; echo 'code.go:7: [long-parameter-list] m'; exit 1\n")
        self.assertEqual(self.trial(script), "saturated")

    def test_a_finding_in_a_different_function_is_a_miss(self):
        script = "echo 'code.go:99: [long-parameter-list] m'; exit 1\n"
        self.assertEqual(self.trial(script), "miss")

    def test_plain_findings_are_attributed_to_the_checker_named_by_the_rule(self):
        script = ("n=$(grep -n 'kibitzerInjected, _' code.go | head -1 | cut -d: -f1)\n"
                  "[ \"$3\" = go-ignored-error ] && [ -n \"$n\" ] && { echo \"code.go:$n: discards it\"; exit 1; }\nexit 0\n")
        self.assertEqual(self.trial(script, rule="go-ignored-error"), "hit")

    def test_a_file_level_finding_outside_any_function_is_a_hit(self):
        script = "n=$(grep -n 'kibitzerInjected' code.go | cut -d: -f1)\n[ -n \"$n\" ] && { echo \"code.go:$n: blank\"; exit 1; }\nexit 0\n"
        self.assertEqual(self.trial(script, rule="go-blank-imports"), "hit")

    def test_a_finding_the_mutation_only_unmasked_elsewhere_is_not_a_hit(self):
        # Reported on a line that does not carry the injected text: e.g. a gate opened by the mutation.
        script = "echo 'code.go:1: unmasked'; exit 1\n"
        for rule in inject.GO_RULES:
            self.assertEqual(self.trial(script, rule=rule), "miss", rule)

    def test_each_go_rule_runs_its_own_checker(self):
        for rule in inject.GO_RULES:
            marker = inject.MARKER[rule]
            script = (f'[ "$3" = {rule} ] || exit 0\n'
                      f"n=$(grep -n '{marker}' code.go | head -1 | cut -d: -f1)\n"
                      '[ -n "$n" ] && { echo "code.go:$n: m"; exit 1; }\nexit 0\n')
            self.assertEqual(self.trial(script, rule=rule), "hit", rule)

    def test_a_control_scores_a_hit_if_the_checker_fires_on_its_near_miss(self):
        marker = inject.MARKER["go-ignored-error"]
        script = f"n=$(grep -n '{marker}' code.go | head -1 | cut -d: -f1)\n" '[ -n "$n" ] && { echo "code.go:$n: m"; exit 1; }\nexit 0\n'
        self.assertEqual(self.trial(script, rule="control-go-ignored-error"), "hit")
        self.assertEqual(self.trial("exit 0\n", rule="control-go-ignored-error"), "miss")

    def test_the_controls_are_near_misses_of_their_rule(self):
        src = GO
        ctrl = lambda n: inject.MUTATIONS[n](src.splitlines(), inject.top_level_funcs(src.splitlines())[0])
        self.assertIn("_, kibitzerInjected :=", ctrl("control-go-ignored-error"))
        self.assertEqual(ctrl("control-go-type-switch-density").count("case "), 3)
        self.assertIn("// registers handlers", ctrl("control-go-blank-imports"))
        wrapped = ctrl("control-go-error-context")
        self.assertIn('return fmt.Errorf("kibitzerInjected: %w", kibitzerInjectedErr)', wrapped)
        self.assertEqual(wrapped.count("%w"), 3)

    def test_a_finding_on_the_line_before_the_marker_is_a_miss(self):
        script = ("n=$(grep -n 'kibitzerInjected' code.go | head -1 | cut -d: -f1)\n"
                  '[ -n "$n" ] && { echo "code.go:$((n-1)): m"; exit 1; }\nexit 0\n')
        self.assertEqual(self.trial(script, rule="go-error-context"), "miss")

    def test_a_marked_line_finding_from_another_rule_is_a_miss(self):
        script = ("n=$(grep -n 'kibitzerInjected' code.go | head -1 | cut -d: -f1)\n"
                  '[ -n "$n" ] && { echo "code.go:$n: [other-rule] m"; exit 1; }\nexit 0\n')
        self.assertEqual(self.trial(script, rule="go-type-switch-density"), "miss")

    def test_a_file_that_already_contains_the_marker_is_skipped(self):
        src = GO + "\n// kibitzerInjected\n"
        self.assertEqual(self.trial("exit 0\n", rule="go-ignored-error", source=src), "skip")

    def test_a_different_rule_firing_is_a_miss(self):
        self.assertEqual(self.trial(finder("extra7 int", "other-rule")), "miss")

    def test_a_crash_on_the_original_is_an_error(self):
        self.assertEqual(self.trial("echo boom >&2; exit 2\n"), "error")

    def test_a_crash_on_the_mutated_file_is_an_error_not_a_miss(self):
        script = "grep -q 'extra7 int' code.go && { echo boom >&2; exit 2; }\nexit 0\n"
        self.assertEqual(self.trial(script), "error")

    def test_noop_control_is_a_miss_for_a_deterministic_checker(self):
        self.assertEqual(self.trial("echo 'code.go:3: [x] m'; exit 1\n", "noop"), "miss")

    def test_noop_control_hits_when_the_comment_changes_the_findings(self):
        self.assertEqual(self.trial(finder("kibitzer-inject-noop", "x"), "noop"), "hit")

    def test_a_finding_in_the_adjacent_function_is_a_miss(self):
        two = "package p\n\nfunc A(a int) {\n\tprintln(a)\n}\n\nfunc B(b int) {\n\tprintln(b)\n}\n"
        script = "echo 'code.go:6: [long-parameter-list] m'; exit 1\n"
        for seed in range(6):
            self.assertEqual(self.trial(script, source=two, seed=seed), "miss")

    def test_saturation_looks_at_the_function_before_it_grew(self):
        before = [(40, "long-function")]
        after = [(40, "long-function"), (10, "long-function")]
        self.assertEqual(inject.judge("long-function", before, after, (3, 5), (3, 125)), "hit")
        self.assertEqual(inject.judge("long-function", [(4, "long-function")], after, (3, 5), (3, 125)), "saturated")

    def test_gofmt_rejects_unparseable_source(self):
        self.assertIsNone(inject.gofmt("package p\nfunc {"))

    def test_no_applicable_function_is_a_skip(self):
        self.assertEqual(self.trial("exit 0\n", "flag-argument", "package p\n\nvar X = 1\n"), "skip")

    def test_the_function_choice_depends_only_on_seed_file_and_rule(self):
        a = inject.trial_rng(1, "x.go", "deep-nesting").random()
        self.assertEqual(a, inject.trial_rng(1, "x.go", "deep-nesting").random())
        self.assertNotEqual(a, inject.trial_rng(1, "x.go", "long-function").random())
        self.assertNotEqual(a, inject.trial_rng(2, "x.go", "deep-nesting").random())


if os.environ.get("KIBITZER_BIN") and not Path(os.environ["KIBITZER_BIN"]).exists():
    raise SystemExit(f"KIBITZER_BIN does not exist: {os.environ['KIBITZER_BIN']}")
# KIBITZER_BIN, else a kibitzer on PATH (any version), else this checkout's debug build.
REAL = next((c for c in (os.environ.get("KIBITZER_BIN"), shutil.which("kibitzer"),
                         str(Path(__file__).resolve().parents[1] / "target/debug/kibitzer")) if c and Path(c).exists()), None)


@unittest.skipUnless(REAL and shutil.which("gofmt"), "needs a kibitzer binary (KIBITZER_BIN) and gofmt")
class RealBinaryTests(unittest.TestCase):
    """Pins that each mutation really triggers its checker and each near miss does not."""
    SRC = "package p\n\nfunc A(a int) {\n\tprintln(a)\n}\n\nfunc B(b int) int {\n\treturn b\n}\n"

    def verdict(self, rule, source=None):
        with tempfile.TemporaryDirectory() as tmp:
            return inject.run_trial(REAL, rule, inject.MUTATIONS[rule], source or self.SRC, random.Random(1), tmp)[0]

    def test_mutations_hit_and_controls_miss(self):
        for rule in inject.GO_RULES:
            self.assertEqual(self.verdict(rule), "hit", rule)
            self.assertEqual(self.verdict(f"control-{rule}"), "miss", f"control-{rule}")

    def test_other_near_misses_of_the_checkers_do_not_fire(self):
        near = {
            "go-ignored-error": "v, _ := m[k]\n_ = v",
            "go-type-switch-density": "switch kibitzerInjected := x.(type) {\ncase int:\n_ = kibitzerInjected\ncase string:\n_ = kibitzerInjected\n"
                                      "case bool:\n_ = kibitzerInjected\ndefault:\n_ = kibitzerInjected\n}",
        }
        for rule, body in near.items():
            mutate = lambda lines, fn, body=body: inject._with_body(lines, fn, body)
            with tempfile.TemporaryDirectory() as tmp:
                got = inject.run_trial(REAL, rule, mutate, self.SRC, random.Random(1), tmp)[0]
            self.assertEqual(got, "miss", rule)

    def test_a_same_variable_wrapped_earlier_is_not_a_passthrough(self):
        body = ('kibitzerInjectedErr = fmt.Errorf("kibitzerInjected: %w", kibitzerInjectedErr)\nkibitzerInjectedErr = fmt.Errorf("kibitzerInjected: %w", kibitzerInjectedErr)\n'
                "if kibitzerInjectedErr != nil {\nreturn kibitzerInjectedErr\n}")
        mutate = lambda lines, fn: inject._with_body(lines, fn, body)
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(inject.run_trial(REAL, "go-error-context", mutate, self.SRC, random.Random(1), tmp)[0], "miss")

    def test_a_single_wrap_with_extra_bare_returns_stays_silent(self):
        body = ('_ = fmt.Errorf("kibitzerInjected: %w", kibitzerInjectedCause1)\n'
                "if kibitzerInjectedErr != nil {\nreturn kibitzerInjectedErr\n}\nif kibitzerInjectedErr != nil {\nreturn kibitzerInjectedErr\n}")
        mutate = lambda lines, fn: inject._with_body(lines, fn, body)
        with tempfile.TemporaryDirectory() as tmp:
            self.assertEqual(inject.run_trial(REAL, "go-error-context", mutate, self.SRC, random.Random(1), tmp)[0], "miss")


inject_langs = inject.langs
PY = inject.LANGS["python"]
TS = inject.LANGS["typescript"]
PY_SRC = ('"""mod"""\nimport os\n\n\ndef top(a, b=2):\n    """doc"""\n    return a + b\n\n\n'
          "def one(x): return x\n\n\ndef star(*args):\n    return args\n\n\n"
          "def wide(\n    a,\n    b,\n):\n    return a\n\n\nclass C:\n    def method(self, v: int) -> int:\n"
          "        if v:\n            return 1\n        return 2\n\n    async def amethod(self):\n        return 3\n")
TS_SRC = ("export function top(a: number, b?: string): number {\n  return a;\n}\n\n"
          "const arrow = (x: number) => {\n  return x;\n};\n\n"
          "export class K {\n  private m(v: number): void {\n    if (v) {\n      return;\n    }\n  }\n\n"
          "  empty(): void {\n  }\n\n  static async s<T>(t: T): Promise<T> {\n    return t;\n  }\n}\n\n"
          "function multi(\n  a: number,\n): number {\n  return a;\n}\n")
HAS_TSC = shutil.which("tsc") is not None


class PythonTests(unittest.TestCase):
    def funcs(self):
        return PY.discover(PY_SRC)

    def test_discovers_functions_and_methods_but_not_awkward_headers(self):
        names = [PY_SRC.splitlines()[f[0]].strip() for f in self.funcs()]
        self.assertEqual(names, ["def top(a, b=2):", "def method(self, v: int) -> int:", "async def amethod(self):"])

    def test_body_index_and_indent_are_taken_from_the_first_statement(self):
        top, method, _ = self.funcs()
        self.assertEqual((top[4], top[5]), ("    ", 6))        # after the docstring, so it stays the docstring
        self.assertEqual(method[4], "        ")

    def test_every_python_mutation_yields_valid_python_or_declines(self):
        for name, mutate in PY.mutations.items():
            for fn in self.funcs():
                out = mutate(PY_SRC.splitlines(), fn)
                self.assertIsNotNone(PY.normalise(out), f"{name} on {fn[0]}")

    def test_python_mutation_strengths_are_pinned(self):
        top = self.funcs()[0]
        apply = lambda n: PY.mutations[n](PY_SRC.splitlines(), top)
        self.assertIn("extra7: int = 0", apply("long-parameter-list"))
        self.assertIn("verbose: bool = False", apply("flag-argument"))
        self.assertEqual(apply("deep-nesting").count("if True:"), 6)
        self.assertGreaterEqual(apply("long-function").count("_ = "), 120)
        self.assertEqual(apply("replace-magic-literal").count("31536000"), 3)
        self.assertIn("a(b(c(d(e(f(1))))))", apply("extract-variable"))
        self.assertEqual(apply("control-deep-nesting").count("if True:"), 3)
        self.assertEqual(apply("control-replace-magic-literal").count("31536000"), 2)
        self.assertIn("_ = verbose", apply("control-flag-argument"))

    def test_a_mutation_leaves_the_docstring_a_docstring(self):
        import ast as _ast
        out = PY.mutations["deep-nesting"](PY_SRC.splitlines(), self.funcs()[0])
        top = [n for n in _ast.parse(out).body if isinstance(n, _ast.FunctionDef) and n.name == "top"][0]
        self.assertEqual(_ast.get_docstring(top), "doc")

    def test_an_empty_parameter_list_gets_no_leading_comma(self):
        src = "def nop():\n    return 0\n"
        fn = PY.discover(src)[0]
        out = PY.mutations["long-parameter-list"](src.splitlines(), fn)
        self.assertTrue(out.startswith("def nop(extra1: int = 0, "), out)

    def test_a_clashing_parameter_name_is_not_mutated(self):
        src = "def h(verbose, extra1):\n    return 0\n"
        fn = PY.discover(src)[0]
        for rule in ("flag-argument", "control-flag-argument", "long-parameter-list"):
            self.assertIsNone(PY.mutations[rule](src.splitlines(), fn), rule)

    def test_the_parameter_control_stops_at_exactly_five(self):
        src = "def h(a, b):\n    return 0\n"
        out = PY.mutations["control-long-parameter-list"](src.splitlines(), PY.discover(src)[0])
        self.assertEqual(inject_langs._param_count(out.splitlines()[0].split("(", 1)[1].rsplit(")", 1)[0]), 5)
        five = "def h(a, b, c, d, e):\n    return 0\n"
        self.assertIsNone(PY.mutations["control-long-parameter-list"](five.splitlines(), PY.discover(five)[0]))

    def test_the_function_control_pads_to_exactly_forty_lines(self):
        fn = self.funcs()[0]
        out = PY.mutations["control-long-function"](PY_SRC.splitlines(), fn)
        grown = next(f for f in PY.discover(out) if out.splitlines()[f[0]].startswith("def top"))
        self.assertEqual(grown[1] - grown[0] + 1, 40)
        long_src = "def big(a):\n" + "    _ = 1\n" * 45
        self.assertIsNone(PY.mutations["control-long-function"](long_src.splitlines(), PY.discover(long_src)[0]))

    def test_a_function_already_at_forty_lines_is_declined_for_the_length_control(self):
        src = "def big(a):\n" + "    _ = 1\n" * 39
        fn = PY.discover(src)[0]
        self.assertEqual(fn[1] - fn[0] + 1, 40)
        self.assertIsNone(PY.mutations["control-long-function"](src.splitlines(), fn))

    def test_python_control_strengths_are_pinned(self):
        top = self.funcs()[0]
        apply = lambda n: PY.mutations[n](PY_SRC.splitlines(), top)
        self.assertIn("if 1 < 2 and 3 < 4 or 5 < 6 and 7 < 8 or 9 < 10:", apply("control-decompose-conditional"))
        self.assertIn("a(b(c(1))) > 0", apply("control-extract-variable"))
        self.assertEqual(apply("decompose-conditional").count(" and ") + apply("decompose-conditional").count(" or "), 5)

    def test_py_normalise_always_ends_with_a_newline(self):
        self.assertEqual(PY.normalise("x = 1"), "x = 1\n")

    def test_noop_adds_only_a_comment(self):
        out = PY.mutations["noop"](PY_SRC.splitlines(), self.funcs()[0])
        self.assertEqual(out.replace("  # kibitzer-inject-noop", ""), PY_SRC)

    def test_unparseable_python_is_rejected(self):
        self.assertIsNone(PY.normalise("def f(:\n"))
        self.assertEqual(PY.discover("def f(:\n"), [])

    def test_a_trial_writes_code_py_and_judges_the_inserted_function(self):
        script = ("n=$(grep -n 'extra7' code.py | head -1 | cut -d: -f1)\n"
                  '[ -n "$n" ] && { echo "code.py:$n: [long-parameter-list] m"; exit 1; }\nexit 0\n')
        with tempfile.TemporaryDirectory() as tmp:
            verdict = inject.run_trial(fake_binary(tmp, script), "long-parameter-list",
                                       PY.mutations["long-parameter-list"], PY_SRC, random.Random(1), tmp, PY)[0]
        self.assertEqual(verdict, "hit")

    def test_the_python_checker_name_is_used(self):
        script = '[ "$3" = syntax-rules-python ] || exit 3\nn=$(grep -n extra7 code.py | head -1 | cut -d: -f1)\n' \
                 '[ -n "$n" ] && { echo "code.py:$n: [long-parameter-list] m"; exit 1; }\nexit 0\n'
        with tempfile.TemporaryDirectory() as tmp:
            verdict = inject.run_trial(fake_binary(tmp, script), "long-parameter-list",
                                       PY.mutations["long-parameter-list"], PY_SRC, random.Random(1), tmp, PY)[0]
        self.assertEqual(verdict, "hit")

    def test_a_control_that_the_checker_fires_on_scores_a_hit(self):
        script = ("n=$(grep -n 'verbose' code.py | head -1 | cut -d: -f1)\n"
                  '[ -n "$n" ] && { echo "code.py:$n: [flag-argument] m"; exit 1; }\nexit 0\n')
        with tempfile.TemporaryDirectory() as tmp:
            verdict = inject.run_trial(fake_binary(tmp, script), "control-flag-argument",
                                       PY.mutations["control-flag-argument"], PY_SRC, random.Random(1), tmp, PY)[0]
        self.assertEqual(verdict, "hit")

    def test_candidates_exclude_tests_generated_files_and_other_extensions(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            body = "x = 1\n" * 40
            for rel, text in {"a.py": body, "test_a.py": body, "b_test.py": body, "conftest.py": body,
                              "tests/c.py": body, "gen.py": "# Generated by tool\n" + body, "d.txt": body,
                              "venv/e.py": body, "pkg/f.py": body}.items():
                (root / rel).parent.mkdir(parents=True, exist_ok=True)
                (root / rel).write_text(text)
            picked = sorted(str(Path(p).relative_to(root)) for p in inject.candidate_files(root, random.Random(1), 20, PY))
        self.assertEqual(picked, ["a.py", "pkg/f.py"])


class TypeScriptTests(unittest.TestCase):
    def funcs(self):
        return TS.discover(TS_SRC)

    def test_discovers_declarations_and_methods_but_not_arrows_or_awkward_headers(self):
        names = [TS_SRC.splitlines()[f[0]].strip() for f in self.funcs()]
        self.assertEqual(names, ["export function top(a: number, b?: string): number {",
                                 "private m(v: number): void {", "static async s<T>(t: T): Promise<T> {"])

    def test_control_flow_headers_are_not_functions(self):
        src = "function f(a: number): void {\n  if (a) {\n    void 1;\n  }\n  for (const x of y) {\n    void x;\n  }\n}\n"
        self.assertEqual([f[0] for f in TS.discover(src)], [0])

    def test_a_nested_block_closer_does_not_end_a_column_zero_function(self):
        src = "export function z(a: number): void {\n  if (a) {\n    void 1;\n  }\n  void 2;\n}\n"
        self.assertEqual([(f[0], f[1]) for f in TS.discover(src)], [(0, 5)])

    def test_object_type_parameters_and_arrows_are_not_split_by_the_param_counter(self):
        self.assertIsNone(inject_langs._param_count("cb: (x: number) => void, b: number"))
        self.assertEqual(inject_langs._param_count("a: Map<string, number>, b"), 2)
        self.assertEqual(TS.discover("export function o(a: {x: number}): void {\n  void 1;\n}\n"), [])

    def test_rest_parameters_are_not_targeted(self):
        self.assertEqual(TS.discover("export function r(...args: number[]): void {\n  void 1;\n}\n"), [])

    def test_a_clashing_parameter_name_is_not_mutated(self):
        src = "export function h(verbose: boolean): void {\n  void 1;\n}\n"
        fn = TS.discover(src)[0]
        for rule in ("flag-argument", "control-flag-argument"):
            self.assertIsNone(TS.mutations[rule](src.splitlines(), fn), rule)

    def test_typescript_controls_have_the_pinned_shapes(self):
        src = "export function h(a: number, b: Array<string, number>): void {\n  void 1;\n}\n"
        fn = TS.discover(src)[0]
        out = TS.mutations["control-long-parameter-list"](src.splitlines(), fn)
        self.assertEqual(inject_langs._param_count(out.splitlines()[0].split("(", 1)[1].rsplit(")", 1)[0]), 5)
        self.assertIn("a(b(c(1))) > 0", TS.mutations["control-extract-variable"](src.splitlines(), fn))
        padded = TS.mutations["control-long-function"](src.splitlines(), fn)
        self.assertEqual(len(padded.splitlines()), 40)

    def test_a_tsc_tool_error_of_the_6xxx_family_is_also_an_error(self):
        if not HAS_TSC:
            self.skipTest("tsc not installed")
        done = type("D", (), dict(returncode=1, stdout="error TS6046: Argument for option is invalid.", stderr=""))
        orig = inject_langs.subprocess.run
        inject_langs.subprocess.run = lambda *a, **k: done
        try:
            with self.assertRaises(RuntimeError):
                inject_langs.ts_syntax_errors("let x = 1;\n")
        finally:
            inject_langs.subprocess.run = orig

    def test_an_unexpected_tsc_exit_code_is_an_error(self):
        if not HAS_TSC:
            self.skipTest("tsc not installed")
        done = type("D", (), dict(returncode=139, stdout="", stderr=""))
        orig = inject_langs.subprocess.run
        inject_langs.subprocess.run = lambda *a, **k: done
        try:
            with self.assertRaises(RuntimeError):
                inject_langs.ts_syntax_errors("let x = 1;\n")
        finally:
            inject_langs.subprocess.run = orig

    def test_a_broken_tsc_is_an_error_not_zero_syntax_errors(self):
        done = type("D", (), dict(returncode=1, stdout="error TS5023: Unknown compiler option '--bogus'.", stderr=""))
        orig = inject_langs.subprocess.run
        inject_langs.subprocess.run = lambda *a, **k: done
        try:
            if not HAS_TSC:
                self.skipTest("tsc not installed")
            with self.assertRaises(RuntimeError):
                inject_langs.ts_syntax_errors("let x = 1;\n")
        finally:
            inject_langs.subprocess.run = orig

    def test_indent_comes_from_the_first_body_line(self):
        top, method, _ = self.funcs()
        self.assertEqual((top[4], method[4]), ("  ", "    "))

    def test_typescript_mutation_strengths_are_pinned(self):
        top = self.funcs()[0]
        apply = lambda n: TS.mutations[n](TS_SRC.splitlines(), top)
        self.assertIn("extra7?: number", apply("long-parameter-list"))
        self.assertIn("verbose?: boolean", apply("flag-argument"))
        self.assertEqual(apply("deep-nesting").count("if (true) {"), 6)
        self.assertGreaterEqual(apply("long-function").count("void "), 120)
        self.assertEqual(apply("replace-magic-literal").count("31536000"), 3)
        self.assertEqual(apply("control-deep-nesting").count("if (true) {"), 3)
        self.assertEqual(apply("control-replace-magic-literal").count("31536000"), 2)

    def test_noop_adds_only_a_comment(self):
        out = TS.mutations["noop"](TS_SRC.splitlines(), self.funcs()[0])
        self.assertEqual(out.replace(" // kibitzer-inject-noop", ""), TS_SRC)

    @unittest.skipUnless(HAS_TSC, "tsc not installed")
    def test_every_typescript_mutation_yields_valid_typescript(self):
        for name, mutate in TS.mutations.items():
            for fn in self.funcs():
                self.assertIsNotNone(TS.normalise(mutate(TS_SRC.splitlines(), fn)), f"{name} on {fn[0]}")

    @unittest.skipUnless(HAS_TSC, "tsc not installed")
    def test_a_syntax_error_is_rejected_but_a_type_error_is_not(self):
        self.assertIsNone(TS.normalise("function f( {\n"))
        self.assertIsNotNone(TS.normalise("let x: Missing = 1;\n"))

    def test_candidates_exclude_declarations_tests_and_generated_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            body = "const x = 1;\n" * 40
            for rel, text in {"a.ts": body, "a.d.ts": body, "a.test.ts": body, "b.spec.ts": body,
                              "__tests__/c.ts": body, "gen.ts": "// @generated\n" + body, "d.js": body,
                              "node_modules/e.ts": body, "src/f.ts": body}.items():
                (root / rel).parent.mkdir(parents=True, exist_ok=True)
                (root / rel).write_text(text)
            picked = sorted(str(Path(p).relative_to(root)) for p in inject.candidate_files(root, random.Random(1), 20, TS))
        self.assertEqual(picked, ["a.ts", "src/f.ts"])

    def test_a_trial_writes_code_ts_and_uses_the_typescript_checker(self):
        script = ('[ "$3" = syntax-rules-typescript ] || exit 3\nn=$(grep -n extra7 code.ts | head -1 | cut -d: -f1)\n'
                  '[ -n "$n" ] && { echo "code.ts:$n: [long-parameter-list] m"; exit 1; }\nexit 0\n')
        ts = type("T", (), dict(vars(TS)))
        ts.normalise = lambda source: source  # no tsc needed for this test
        with tempfile.TemporaryDirectory() as tmp:
            verdict = inject.run_trial(fake_binary(tmp, script), "long-parameter-list",
                                       TS.mutations["long-parameter-list"], TS_SRC, random.Random(1), tmp, ts)[0]
        self.assertEqual(verdict, "hit")


@unittest.skipUnless(REAL, "needs a kibitzer binary (KIBITZER_BIN)")
class RealBinaryLanguageTests(unittest.TestCase):
    """Pins that each Python/TypeScript mutation really triggers its rule and each near miss does not."""
    SAMPLES = {"python": "def f(a):\n    return a\n", "typescript": "export function f(a: number): number {\n  return a;\n}\n"}

    def verdict(self, lang, rule):
        if lang == "typescript" and not HAS_TSC:
            self.skipTest("tsc not installed")
        with tempfile.TemporaryDirectory() as tmp:
            L = inject.LANGS[lang]
            return inject.run_trial(REAL, rule, L.mutations[rule], self.SAMPLES[lang], random.Random(1), tmp, L)[0]

    PLACEMENT = {
        "python": ("import functools\n\n\n@functools.cache\ndef decorated(a, b=dict(x=(1, 2)), *, c=None) -> int:\n"
                   '    """Doc."""\n    # comment\n    return a\n\n\nclass K:\n    async def run(self, v: int = f(1)):\n'
                   "        return v\n"),
        "typescript": ("export class K<T> {\n  /** doc */\n  static async s<U extends keyof T>(t: U, n?: number): Promise<U> {\n"
                       "    // comment\n    return t;\n  }\n}\n"),
    }

    def test_mutations_hit_on_decorated_documented_and_generic_functions(self):
        for lang, src in self.PLACEMENT.items():
            L = inject.LANGS[lang]
            if lang == "typescript" and not HAS_TSC:
                continue
            for rule in L.mutations:
                if rule == "noop" or rule.startswith("control-"):
                    continue
                with tempfile.TemporaryDirectory() as tmp:
                    got = inject.run_trial(REAL, rule, L.mutations[rule], src, random.Random(1), tmp, L)[0]
                self.assertIn(got, ("hit", "skip"), f"{lang} {rule}")
                if rule in ("long-parameter-list", "deep-nesting", "extract-variable"):
                    self.assertEqual(got, "hit", f"{lang} {rule}")

    def test_mutations_hit_and_their_near_misses_miss(self):
        for lang in ("python", "typescript"):
            for rule in inject.LANGS[lang].mutations:
                if rule == "noop" or rule.startswith("control-"):
                    continue
                self.assertEqual(self.verdict(lang, rule), "hit", f"{lang} {rule}")
        for lang in ("python", "typescript"):
            for rule in inject.LANGS[lang].mutations:
                if rule == "noop" or rule.startswith("control-"):
                    self.assertEqual(self.verdict(lang, rule), "miss", f"{lang} {rule}")


JS = inject.LANGS["javascript"]
JAVA = inject.LANGS["java"]
KT = inject.LANGS["kotlin"]
CFAMILY = inject.cfamily
JS_SRC = ("export function top(a, b) {\n  return a + b;\n}\n\nconst arrow = (x) => {\n  return x;\n};\n\n"
          "class K {\n  static async s(t) {\n    if (t) {\n      return t;\n    }\n    return 1;\n  }\n\n  get g() {\n    return 2;\n  }\n}\n")
JAVA_SRC = ("package p;\n\nimport java.util.List;\n\npublic class K<T> {\n    public static <U> List<U> top(List<U> a, int b) throws Exception {\n"
            "        return a;\n    }\n\n    private void m(int v) {\n        if (v > 0) {\n            return;\n        } else if (v < 0) {\n"
            "            return;\n        }\n        synchronized (this) {\n            v++;\n        }\n    }\n\n"
            "    abstract void absent(int v);\n\n    K(int v) {\n        v++;\n    }\n}\n")
KT_SRC = ("package p\n\nclass K {\n    private fun m(v: Int): Int {\n        if (v > 0) {\n            return v\n        }\n        return 2\n    }\n\n"
          "    fun <T> g(t: T): T = t\n\n    suspend fun cb(f: (Int) -> Unit) {\n        f(1)\n    }\n}\n\n"
          "fun top(a: Int, b: String = \"x\"): Int {\n    return a\n}\n")
CFAMILY_TOOLS = {"javascript": "node", "java": "javac", "kotlin": "kotlinc"}


class CFamilyTests(unittest.TestCase):
    def names(self, lang, src):
        return [src.splitlines()[f[0]].strip() for f in lang.discover(src)]

    def test_javascript_finds_functions_and_methods_but_not_arrows_or_getters(self):
        self.assertEqual(self.names(JS, JS_SRC), ["export function top(a, b) {", "static async s(t) {"])

    def test_java_finds_methods_but_not_control_flow_constructors_or_abstract_methods(self):
        self.assertEqual(self.names(JAVA, JAVA_SRC), [
            "public static <U> List<U> top(List<U> a, int b) throws Exception {", "private void m(int v) {"])

    def test_kotlin_finds_block_bodied_funs_but_not_expression_bodies_or_function_typed_params(self):
        self.assertEqual(self.names(KT, KT_SRC), ["private fun m(v: Int): Int {", "fun top(a: Int, b: String = \"x\"): Int {"])

    def test_body_indent_and_index_come_from_the_first_body_line(self):
        fn = JAVA.discover(JAVA_SRC)[0]
        self.assertEqual((fn[4], fn[5]), ("        ", 6))

    def test_pathological_headers_do_not_blow_up_discovery(self):
        import time
        cases = [(KT, "fun f(a: Int)" + " " * 3000 + ":" + " " * 3000 + "x"),
                 (JAVA, "    " + "public " * 3000 + "int f(int a)" + " " * 3000 + "x"),
                 (KT, "fun f(a: Int)" + " " * 190 + ":" + " " * 190 + "x"),
                 (JAVA, "    " + "public " * 50 + "int f(int a)" + " " * 50 + "x")]
        for lang, line in cases:
            start = time.monotonic()
            lang.discover(line + "\n")
            self.assertLess(time.monotonic() - start, 0.5)

    def test_kotlin_return_type_tail_is_still_captured(self):
        src = "class K {\n    fun f(a: Int)  :  List<Int>  {\n        return x\n    }\n}\n"
        self.assertEqual([fn[3] for fn in KT.discover(src)], [":  List<Int>"])

    def test_java_constructors_are_not_functions_to_mutate(self):
        src = "class K {\n    public K(int a) {\n        b();\n    }\n    public int f(int a) {\n        return a;\n    }\n}\n"
        self.assertEqual([fn[0] for fn in JAVA.discover(src)], [4])

    def test_a_finding_on_an_annotation_line_counts_as_inside_the_annotated_function(self):
        src = "class K {\n    @Override\n    @SuppressWarnings(\"x\")\n    public int f(int a) {\n        return a;\n    }\n}\n"
        fn = JAVA.discover(src)[0]
        self.assertEqual((fn[0], fn[6]), (3, 1))
        script = ('grep -q extra7 code.java && { echo "code.java:2: [long-parameter-list] m"; exit 1; }\nexit 0\n')
        patched = type("L", (), dict(vars(JAVA)))
        patched.normalise = lambda source: source
        with tempfile.TemporaryDirectory() as tmp:
            verdict = inject.run_trial(fake_binary(tmp, script), "long-parameter-list", JAVA.mutations["long-parameter-list"],
                                       src, random.Random(1), tmp, patched)[0]
        self.assertEqual(verdict, "hit")

    def test_pending_rules_are_in_the_catalog_but_not_in_the_default_rules(self):
        for lang in (JS, JAVA, KT):
            self.assertIn("consolidate-conditional", lang.mutations)
            self.assertIn("control-remove-control-flag", lang.mutations)
            self.assertEqual(set(lang.mutations) - set(lang.default_rules), set(CFAMILY.PENDING), lang.name)
            self.assertEqual(set(lang.pending), set(CFAMILY.PENDING))
        self.assertNotIn("flag-argument", JS.mutations)       # a no-op on plain JavaScript
        self.assertNotIn("control-flag-argument", JS.mutations)

    def test_mutation_strengths_are_pinned(self):
        for lang, src in ((JS, JS_SRC), (JAVA, JAVA_SRC), (KT, KT_SRC)):
            fn = lang.discover(src)[0]
            apply = lambda n: lang.mutations[n](src.splitlines(), fn)
            self.assertIn("extra7", apply("long-parameter-list"), lang.name)
            self.assertEqual(apply("deep-nesting").count("if (true) {"), 6, lang.name)
            self.assertEqual(apply("control-deep-nesting").count("if (true) {"), 3, lang.name)
            self.assertEqual(apply("replace-magic-literal").count("31536000"), 3, lang.name)
            self.assertEqual(apply("control-replace-magic-literal").count("31536000"), 2, lang.name)
            self.assertGreaterEqual(apply("long-function").count("kibitzerSink("), 120, lang.name)
            self.assertEqual(apply("consolidate-conditional").count("return"), src.count("return") + 3, lang.name)
            self.assertEqual(apply("control-consolidate-conditional").count("return"), src.count("return") + 2, lang.name)
            self.assertIn("while (!done)", apply("remove-control-flag"), lang.name)
            self.assertIn("kibitzerSink(done", apply("control-remove-control-flag"), lang.name)
        self.assertIn("boolean verbose", JAVA.mutations["flag-argument"](JAVA_SRC.splitlines(), JAVA.discover(JAVA_SRC)[0]))
        self.assertIn("verbose: Boolean = false", KT.mutations["flag-argument"](KT_SRC.splitlines(), KT.discover(KT_SRC)[0]))

    def test_the_parameter_and_length_controls_stop_at_the_threshold(self):
        src = "class K {\n    int h(int a, List<String> b) {\n        return a;\n    }\n}\n"
        fn = JAVA.discover(src)[0]
        out = JAVA.mutations["control-long-parameter-list"](src.splitlines(), fn)
        self.assertEqual(inject_langs._param_count(out.splitlines()[1].split("(", 1)[1].rsplit(")", 1)[0]), 5)
        self.assertEqual(len(JAVA.mutations["control-long-function"](src.splitlines(), fn).splitlines()), len(src.splitlines()) + 40 - 3)

    def test_a_clashing_parameter_name_is_not_mutated(self):
        src = "class K {\n    int h(boolean verbose) {\n        return 1;\n    }\n}\n"
        fn = JAVA.discover(src)[0]
        for rule in ("flag-argument", "control-flag-argument"):
            self.assertIsNone(JAVA.mutations[rule](src.splitlines(), fn), rule)

    def test_candidates_exclude_tests_generated_files_and_other_extensions(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for rel in ("src/Main.java", "src/FooTest.java", "src/test/Helper.java", "src/GenIT.java", "src/Gen.java.txt",
                        "src/main/kotlin/Main.kt", "src/commonTest/kotlin/X.kt", "src/UtilTests.kt", "lib/a.js", "lib/a.min.js",
                        "lib/a.test.js", "lib/__tests__/b.js", "lib/c.jsx"):
                (root / rel).parent.mkdir(parents=True, exist_ok=True)
                (root / rel).write_text("// plain\n" + "x\n" * 40)
            (root / "lib/gen.js").write_text("// Code generated by x. DO NOT EDIT\n" + "x\n" * 40)
            for lang, expect in ((JAVA, ["Main.java"]), (KT, ["Main.kt"]), (JS, ["a.js"])):
                got = sorted(Path(p).name for p in inject.candidate_files(root, random.Random(1), 20, lang))
                self.assertEqual(got, expect, lang.name)

    def test_a_broken_tool_is_an_error_not_valid_source(self):
        orig = CFAMILY.subprocess.run
        for lang, tool in CFAMILY_TOOLS.items():
            if shutil.which(tool) is None:
                continue
            CFAMILY.subprocess.run = lambda *a, **k: type("D", (), dict(returncode=137, stdout="", stderr="killed"))
            try:
                with self.assertRaises(RuntimeError, msg=lang):
                    inject.LANGS[lang].normalise("x\n")
            finally:
                CFAMILY.subprocess.run = orig

    def test_a_missing_tool_is_an_error(self):
        orig = CFAMILY.shutil.which
        CFAMILY.shutil.which = lambda name: None
        try:
            for lang in (JS, JAVA, KT):
                with self.assertRaises(RuntimeError, msg=lang.name):
                    lang.normalise("x\n")
        finally:
            CFAMILY.shutil.which = orig

    @unittest.skipIf(shutil.which("node") is None, "node not installed")
    def test_every_javascript_mutation_parses_and_a_syntax_error_is_rejected(self):
        for name, mutate in JS.mutations.items():
            for fn in JS.discover(JS_SRC):
                self.assertIsNotNone(JS.normalise(mutate(JS_SRC.splitlines(), fn)), f"{name} on {fn[0]}")
        self.assertIsNone(JS.normalise("function f( {\n"))

    @unittest.skipIf(shutil.which("javac") is None, "javac not installed")
    def test_every_java_mutation_parses_and_a_syntax_error_is_rejected(self):
        for name, mutate in JAVA.mutations.items():
            for fn in JAVA.discover(JAVA_SRC):
                self.assertIsNotNone(JAVA.normalise(mutate(JAVA_SRC.splitlines(), fn)), f"{name} on {fn[0]}")
        self.assertIsNone(JAVA.normalise("class A { void f( { } }\n"))
        self.assertIsNotNone(JAVA.normalise("class A { int f() { return missing(); } }\n"), "a semantic error is not a syntax error")

    @unittest.skipIf(shutil.which("kotlinc") is None, "kotlinc not installed")
    def test_kotlin_mutations_parse_and_a_syntax_error_is_rejected(self):
        fn = KT.discover(KT_SRC)[0]
        for name in ("long-parameter-list", "flag-argument", "deep-nesting", "consolidate-conditional", "remove-control-flag"):
            self.assertIsNotNone(KT.normalise(KT.mutations[name](KT_SRC.splitlines(), fn)), name)
        self.assertIsNone(KT.normalise("fun f(a: Int): Int {\n    return g(\n}\n"))
        self.assertIsNotNone(KT.normalise("fun f(): Int {\n    return missing()\n}\n"), "a semantic error is not a syntax error")

    def test_a_trial_writes_the_language_extension_and_uses_its_checker(self):
        for lang, src in ((JS, JS_SRC), (JAVA, JAVA_SRC), (KT, KT_SRC)):
            script = (f'[ "$3" = {lang.checker} ] || exit 3\nn=$(grep -n extra7 code{lang.ext} | head -1 | cut -d: -f1)\n'
                      f'[ -n "$n" ] && {{ echo "code{lang.ext}:$n: [long-parameter-list] m"; exit 1; }}\nexit 0\n')
            patched = type("L", (), dict(vars(lang)))
            patched.normalise = lambda source: source
            with tempfile.TemporaryDirectory() as tmp:
                verdict = inject.run_trial(fake_binary(tmp, script), "long-parameter-list",
                                           lang.mutations["long-parameter-list"], src, random.Random(1), tmp, patched)[0]
            self.assertEqual(verdict, "hit", lang.name)

    @unittest.skipIf(shutil.which("node") is None, "node not installed")
    def test_a_javascript_run_skips_the_pending_rules_unless_asked(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            repo.mkdir()
            (repo / "ok.js").write_text("export function f(a) {\n  return a;\n}\n" + "// pad\n" * 30)
            out_json = Path(tmp) / "o.json"
            rc, _, _ = run_main("run", "--lang", "javascript", "--repos", str(repo), "--bin", fake_binary(tmp, "exit 0\n"),
                                "--json", str(out_json))
            default = set(json.loads(out_json.read_text())["rules"])
            rc2, _, _ = run_main("run", "--lang", "javascript", "--repos", str(repo), "--bin", fake_binary(tmp, "exit 0\n"),
                                 "--rules", "consolidate-conditional", "--json", str(out_json))
            asked = set(json.loads(out_json.read_text())["rules"])
        self.assertEqual(default, set(JS.default_rules))
        self.assertEqual(asked, {"consolidate-conditional"})
        self.assertEqual((rc, rc2), (0, 0))

    def test_a_missing_tool_refuses_the_run(self):
        original = inject.shutil.which
        inject.shutil.which = lambda name: None if name == "kotlinc" else original(name)
        try:
            with tempfile.TemporaryDirectory() as tmp:
                rc, _, err = run_main("run", "--lang", "kotlin", "--repos", tmp, "--bin", fake_binary(tmp, "exit 0\n"))
        finally:
            inject.shutil.which = original
        self.assertIn("kotlinc", str(rc) + err)


@unittest.skipUnless(REAL, "needs a kibitzer binary (KIBITZER_BIN)")
class RealBinaryCFamilyTests(unittest.TestCase):
    """Pins that each JavaScript/Java/Kotlin mutation triggers its rule and each near miss does not."""
    SAMPLES = {"javascript": "export function f(a) {\n  return a;\n}\n",
               "java": "class A {\n    int f(int a) {\n        return a;\n    }\n}\n",
               "kotlin": "fun f(a: Int): Int {\n    return a\n}\n"}

    def verdict(self, lang, rule):
        L = inject.LANGS[lang]
        patched = type("L", (), dict(vars(L)))
        patched.normalise = lambda source: source   # the parse tools are covered by CFamilyTests; kotlinc is slow
        with tempfile.TemporaryDirectory() as tmp:
            return inject.run_trial(REAL, rule, L.mutations[rule], self.SAMPLES[lang], random.Random(1), tmp, patched)[0]

    def test_mutations_hit_and_their_near_misses_miss(self):
        for lang in self.SAMPLES:
            for rule in inject.LANGS[lang].default_rules:
                expected = "hit" if not (rule == "noop" or rule.startswith("control-")) else "miss"
                self.assertEqual(self.verdict(lang, rule), expected, f"{lang} {rule}")

    def test_the_pending_rules_are_not_implemented_yet_outside_go(self):
        # When T1.5 lands a language's rule this fails: move the rule out of PENDING and drop it here.
        for lang in self.SAMPLES:
            for rule in ("consolidate-conditional", "remove-control-flag"):
                self.assertEqual(self.verdict(lang, rule), "miss", f"{lang} {rule}")


@unittest.skipIf(shutil.which("gofmt") is None, "gofmt not installed")
class RunTests(unittest.TestCase):
    def run_cli(self, script, *extra, rules="long-parameter-list"):
        with tempfile.TemporaryDirectory() as tmp:
            repo = make_repo(tmp)
            binary = fake_binary(tmp, script)
            out_json = Path(tmp) / "out.json"
            rc, out, err = run_main("run", "--repos", str(repo), "--bin", binary, "--per-repo", "5",
                                    "--rules", rules, "--json", str(out_json), *extra)
            data = json.loads(out_json.read_text()) if out_json.exists() else None
            return rc, out, err, data

    def test_a_healthy_run_exits_zero_and_writes_json(self):
        rc, out, _, data = self.run_cli(finder("extra7 int", "long-parameter-list"))
        self.assertEqual(rc, 0)
        self.assertEqual(data["rules"]["long-parameter-list"]["hit"], 1)
        self.assertIn("long-parameter-list", out)

    def test_a_checker_error_exits_two(self):
        rc, _, err, data = self.run_cli("echo boom >&2; exit 2\n")
        self.assertEqual(rc, 2)
        self.assertEqual(len(data["errors"]), 1)
        self.assertIn("ERROR", err)

    def test_an_error_alongside_measured_trials_still_exits_two(self):
        script = "grep -q 'verbose bool' code.go && { echo boom >&2; exit 2; }\n" + finder("extra7 int", "long-parameter-list")
        rc, _, _, data = self.run_cli(script, rules="long-parameter-list,flag-argument")
        self.assertEqual(data["rules"]["long-parameter-list"]["hit"], 1)
        self.assertEqual(len(data["errors"]), 1)
        self.assertEqual(rc, 2)

    def test_a_finding_on_a_line_the_mutation_added_counts_as_inside_the_function(self):
        rc, _, _, data = self.run_cli(finder("_ = 120", "long-function"), rules="long-function")
        self.assertEqual((rc, data["rules"]["long-function"]["hit"]), (0, 1))

    def test_a_python_run_uses_python_files_and_reports_unparseable_ones(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            repo.mkdir()
            (repo / "ok.py").write_text("def f(a):\n    return a\n" + "x = 1\n" * 30)
            (repo / "bad.py").write_text("def f(:\n" + "x = 1\n" * 30)
            (repo / "ignored.go").write_text(BIG)
            script = ("n=$(grep -n 'extra7' code.py | head -1 | cut -d: -f1)\n"
                      '[ -n "$n" ] && { echo "code.py:$n: [long-parameter-list] m"; exit 1; }\nexit 0\n')
            out_json = Path(tmp) / "o.json"
            rc, out, _ = run_main("run", "--lang", "python", "--repos", str(repo), "--bin", fake_binary(tmp, script),
                                  "--rules", "long-parameter-list", "--json", str(out_json))
            data = json.loads(out_json.read_text())
        self.assertEqual((rc, data["rules"]["long-parameter-list"]["hit"], data["unparseable_files"]), (0, 1, 1))
        self.assertIn("not valid Python", out)

    def test_a_control_hit_exits_two_for_python(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            repo.mkdir()
            (repo / "ok.py").write_text("def f(a):\n    return a\n" + "x = 1\n" * 30)
            script = ("n=$(grep -n 'verbose' code.py | head -1 | cut -d: -f1)\n"
                      '[ -n "$n" ] && { echo "code.py:$n: [flag-argument] m"; exit 1; }\nexit 0\n')
            rc, _, _ = run_main("run", "--lang", "python", "--repos", str(repo), "--bin", fake_binary(tmp, script),
                                "--rules", "control-flag-argument")
        self.assertEqual(rc, 2)

    def test_the_default_rules_follow_the_language(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "repo"
            repo.mkdir()
            (repo / "ok.py").write_text("def f(a):\n    return a\n" + "x = 1\n" * 30)
            out_json = Path(tmp) / "o.json"
            run_main("run", "--lang", "python", "--repos", str(repo), "--bin", fake_binary(tmp, "exit 0\n"),
                     "--json", str(out_json))
            rules = set(json.loads(out_json.read_text())["rules"])
        self.assertEqual(rules, set(PY.mutations))
        self.assertNotIn("remove-control-flag", rules)

    def test_typescript_without_tsc_is_refused(self):
        original = inject.shutil.which
        inject.shutil.which = lambda name: None if name == "tsc" else original(name)
        try:
            with tempfile.TemporaryDirectory() as tmp:
                repo = Path(tmp) / "repo"
                repo.mkdir()
                rc, _, err = run_main("run", "--lang", "typescript", "--repos", str(repo),
                                      "--bin", fake_binary(tmp, "exit 0\n"))
        finally:
            inject.shutil.which = original
        self.assertIn("tsc", str(rc) + err)

    def test_a_noop_hit_exits_two(self):
        rc, _, _, _ = self.run_cli(finder("kibitzer-inject-noop", "x"), rules="noop")
        self.assertEqual(rc, 2)

    def test_a_go_control_hit_exits_two(self):
        script = "n=$(grep -n 'kibitzerInjected' code.go | head -1 | cut -d: -f1)\n[ -n \"$n\" ] && { echo \"code.go:$n: m\"; exit 1; }\nexit 0\n"
        rc, _, _, _ = self.run_cli(script, rules="control-go-ignored-error")
        self.assertEqual(rc, 2)

    def test_a_rule_that_measured_nothing_exits_two_even_if_others_did(self):
        original = inject.MUTATIONS["deep-nesting"]
        inject.MUTATIONS["deep-nesting"] = lambda lines, fn: "package p\nfunc {\n"  # never valid Go
        try:
            rc, _, err, data = self.run_cli(finder("extra7 int", "long-parameter-list"),
                                            rules="long-parameter-list,deep-nesting")
        finally:
            inject.MUTATIONS["deep-nesting"] = original
        self.assertEqual(data["rules"]["long-parameter-list"]["hit"], 1)
        self.assertEqual(rc, 2)
        self.assertIn("deep-nesting", err)

    def test_a_run_that_measures_nothing_exits_two(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "empty"
            repo.mkdir()
            rc, _, err = run_main("run", "--repos", str(repo), "--bin", fake_binary(tmp, "exit 0\n"))
        self.assertEqual(rc, 2)
        self.assertIn("no trials were measured", err)

    def test_a_missing_repo_path_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            rc, _, _ = run_main("run", "--repos", f"{tmp}/nope", "--bin", fake_binary(tmp, "exit 0\n"))
        self.assertIn("repo path not found", str(rc))

    def test_a_relative_bin_path_works(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = make_repo(tmp)
            fake_binary(tmp, finder("extra7 int", "long-parameter-list"))
            cwd = os.getcwd()
            os.chdir(tmp)
            try:
                rc, _, err = run_main("run", "--repos", str(repo), "--bin", "./fake-kibitzer",
                                      "--per-repo", "5", "--rules", "long-parameter-list")
            finally:
                os.chdir(cwd)
        self.assertEqual(rc, 0, err)

    def test_a_repeated_rule_is_measured_once(self):
        rc, _, _, data = self.run_cli(finder("extra7 int", "long-parameter-list"),
                                      rules="long-parameter-list,long-parameter-list")
        self.assertEqual((rc, data["rules"]["long-parameter-list"]["hit"]), (0, 1))

    def test_unparseable_files_are_reported(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = make_repo(tmp)
            (repo / "bad.go").write_text("package p\n" + "func {\n" * 40)
            out_json = Path(tmp) / "o.json"
            rc, out, _ = run_main("run", "--repos", str(repo), "--bin", fake_binary(tmp, "exit 0\n"),
                                  "--per-repo", "5", "--rules", "long-parameter-list", "--json", str(out_json))
            self.assertEqual(json.loads(out_json.read_text())["unparseable_files"], 1)
            self.assertIn("not valid Go", out)

    def test_unknown_mutation_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            rc, _, _ = run_main("run", "--repos", tmp, "--bin", fake_binary(tmp, "exit 0\n"), "--rules", "nope")
        self.assertNotIn(rc, (0, None))

    def test_candidate_files_filter_and_limit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "vendor").mkdir()
            body = "package p\n" + "var X = 1\n" * 40
            for rel in ("a.go", "b.go", "a_test.go", "vendor/v.go"):
                (root / rel).write_text(body)
            (root / "tiny.go").write_text("package p\n")
            (root / "huge.go").write_text("package p\n" + "var X = 1\n" * (inject.MAX_LINES + 5))
            (root / "gen.go").write_text("// Code generated by protoc. DO NOT EDIT.\n" + body)
            self.assertEqual(sorted(Path(p).name for p in inject.candidate_files(root, random.Random(1), 10)),
                             ["a.go", "b.go"])
            self.assertEqual(len(inject.candidate_files(root, random.Random(1), 1)), 1)


if __name__ == "__main__":
    unittest.main()
