#!/usr/bin/env python3
"""Tests for scripts/inject-smells.py. Run: python3 -I scripts/test_inject_smells.py"""
import importlib.util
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


def fake_binary(directory, script):
    path = Path(directory) / "fake-kibitzer"
    path.write_text("#!/bin/sh\n" + script)
    path.chmod(0o755)
    return str(path)


@unittest.skipIf(shutil.which("gofmt") is None, "gofmt not installed")
class MutationTests(unittest.TestCase):
    def funcs(self):
        return inject.top_level_funcs(GO.splitlines())

    def test_finds_top_level_functions_and_results(self):
        found = self.funcs()
        self.assertEqual([(f[2], f[3]) for f in found], [("a int, b int", "int"), ("msg string", "")])

    def test_every_mutation_produces_parseable_go_or_declines(self):
        for name, mutate in inject.MUTATIONS.items():
            for fn in self.funcs():
                out = mutate(GO.splitlines(), fn)
                if out is not None:
                    self.assertIsNotNone(inject.gofmt(out), f"{name} produced unparseable Go")

    def test_noop_is_identity(self):
        self.assertEqual(inject.m_noop(GO.splitlines(), self.funcs()[0]), GO)

    def test_long_parameter_list_adds_seven_params(self):
        out = inject.m_long_parameter_list(GO.splitlines(), self.funcs()[0])
        self.assertIn("extra7 int", out)

    def test_result_returning_functions_are_declined_for_return_mutations(self):
        with_result, no_result = self.funcs()
        self.assertIsNone(inject.m_unreachable_code(GO.splitlines(), with_result))
        self.assertIsNotNone(inject.m_unreachable_code(GO.splitlines(), no_result))


@unittest.skipIf(shutil.which("gofmt") is None, "gofmt not installed")
class TrialTests(unittest.TestCase):
    def trial(self, script, rule="long-parameter-list"):
        with tempfile.TemporaryDirectory() as tmp:
            binary = fake_binary(tmp, script)
            return inject.run_trial(binary, rule, inject.MUTATIONS[rule], GO, random.Random(1), tmp)[0]

    def test_new_finding_on_the_mutated_file_is_a_hit(self):
        script = "grep -q 'extra7 int' code.go && { echo 'code.go:3: [long-parameter-list] m'; exit 1; }\nexit 0\n"
        self.assertEqual(self.trial(script), "hit")

    def test_a_finding_the_original_already_had_is_not_a_hit(self):
        script = "echo 'code.go:3: [long-parameter-list] m'; exit 1\n"
        self.assertEqual(self.trial(script), "miss")

    def test_a_different_rule_firing_is_a_miss(self):
        script = "grep -q 'extra7 int' code.go && { echo 'code.go:3: [other-rule] m'; exit 1; }\nexit 0\n"
        self.assertEqual(self.trial(script), "miss")

    def test_a_crashing_checker_is_an_error_not_a_miss(self):
        self.assertEqual(self.trial("echo boom >&2; exit 2\n"), "error")

    def test_noop_flags_any_change_in_findings(self):
        script = "echo 'code.go:3: [x] m'; exit 1\n"
        self.assertEqual(self.trial(script, "noop"), "miss")

    def test_no_applicable_function_is_a_skip(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = fake_binary(tmp, "exit 0\n")
            src = "package p\n\nvar X = 1\n"
            verdict = inject.run_trial(binary, "flag-argument", inject.MUTATIONS["flag-argument"],
                                       src, random.Random(1), tmp)[0]
            self.assertEqual(verdict, "skip")


class RunTests(unittest.TestCase):
    def test_unknown_mutation_is_rejected(self):
        with self.assertRaises(SystemExit):
            inject.main(["run", "--repos", ".", "--bin", "/bin/true", "--rules", "nope"])

    def test_candidate_files_skip_tests_vendor_and_tiny_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "vendor").mkdir()
            body = "package p\n" + "var X = 1\n" * 40
            for rel in ("a.go", "a_test.go", "vendor/v.go"):
                (root / rel).write_text(body)
            (root / "tiny.go").write_text("package p\n")
            picked = inject.candidate_files(root, random.Random(1), 10)
            self.assertEqual([Path(p).name for p in picked], ["a.go"])


if __name__ == "__main__":
    unittest.main()
