import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("recall", Path(__file__).with_name("seeded-recall.py"))
recall = importlib.util.module_from_spec(spec)
spec.loader.exec_module(recall)


def fake_binary(directory, body):
    path = Path(directory) / "fake-kibitzer"
    path.write_text("#!/bin/sh\n" + body)
    path.chmod(0o755)
    return str(path)


def add_case(root, case_id, **fields):
    case_dir = Path(root) / case_id
    case_dir.mkdir(parents=True)
    (case_dir / "a.go").write_text("package a\n")
    spec = {"checker": "c", "mode": "native", "target": "a.go", "smell": "s", "expect": "fire",
            "severity": "moderate", **fields}
    (case_dir / "case.json").write_text(json.dumps(spec))
    return case_dir


class VerdictTests(unittest.TestCase):
    def test_fire_needs_a_finding_and_quiet_needs_none(self):
        self.assertTrue(recall.verdict({"expect": "fire"}, ["r"]))
        self.assertFalse(recall.verdict({"expect": "fire"}, []))
        self.assertTrue(recall.verdict({"expect": "quiet"}, []))
        self.assertFalse(recall.verdict({"expect": "quiet"}, ["r"]))

    def test_rule_narrows_which_findings_count(self):
        fire = {"expect": "fire", "rule": "long-function"}
        self.assertTrue(recall.verdict(fire, ["long-function"]))
        self.assertFalse(recall.verdict(fire, ["deep-nesting"]))
        quiet = {"expect": "quiet", "rule": "long-function"}
        self.assertTrue(recall.verdict(quiet, ["deep-nesting"]))
        self.assertFalse(recall.verdict(quiet, ["long-function"]))


class WilsonTests(unittest.TestCase):
    def test_known_values(self):
        low, high = recall.wilson(7, 40)
        self.assertAlmostEqual(high, 0.3195, places=3)
        self.assertAlmostEqual(low, 0.0875, places=3)
        self.assertEqual(recall.wilson(0, 0), (0.0, 1.0))
        self.assertAlmostEqual(recall.wilson(10, 10)[1], 1.0, places=6)


class RunTests(unittest.TestCase):
    def test_run_reports_recall_and_clean_twin_noise(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01")
            add_case(cases, "c__x__02")
            add_case(cases, "c__x__01-clean", expect="quiet", twin_of="c__x__01")
            binary = fake_binary(tmp, 'case "$PWD" in *c__x__02) exit 0;; esac\n'
                                      'case "$PWD" in *clean) exit 0;; esac\necho "a.go:1: [r] smell"; exit 1\n')
            out = Path(tmp) / "out.json"
            rc = recall.main(["run", "--bin", binary, "--cases", str(cases), "--json", str(out)])
            self.assertEqual(rc, 0)
            result = json.loads(out.read_text())["c"]
            self.assertEqual(result["fire"], [1, 2])
            self.assertEqual(result["quiet"], [1, 1])
            self.assertEqual(result["misses"], ["c__x__02"])

    def test_findings_without_a_rule_tag_still_count(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01")
            binary = fake_binary(tmp, 'echo "a.go:6: untagged finding text"; exit 1\n')
            out = Path(tmp) / "out.json"
            self.assertEqual(recall.main(["run", "--bin", binary, "--cases", str(cases), "--json", str(out)]), 0)
            self.assertEqual(json.loads(out.read_text())["c"]["fire"], [1, 1])

    def test_findings_without_a_path_prefix_still_count(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01")
            binary = fake_binary(tmp, 'echo "[c] pkg::T declares 9 methods"; exit 1\n')
            out = Path(tmp) / "out.json"
            self.assertEqual(recall.main(["run", "--bin", binary, "--cases", str(cases), "--json", str(out)]), 0)
            self.assertEqual(json.loads(out.read_text())["c"]["fire"], [1, 1])

    def test_exit_one_with_no_output_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01")
            self.assertEqual(recall.main(["run", "--bin", fake_binary(tmp, "exit 1\n"), "--cases", str(cases)]), 2)

    def test_a_checker_error_is_not_counted_as_a_miss(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01")
            binary = fake_binary(tmp, "echo \"Error: no checker named 'c' registered\" >&2; exit 1\n")
            self.assertEqual(recall.main(["run", "--bin", binary, "--cases", str(cases)]), 2)

    def test_excluded_cases_do_not_count(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01")
            add_case(cases, "c__x__02", excluded="not a valid instance")
            out = Path(tmp) / "out.json"
            binary = fake_binary(tmp, 'case "$PWD" in *02) exit 0;; esac\necho "a.go:1: [r] m"; exit 1\n')
            self.assertEqual(recall.main(["run", "--bin", binary, "--cases", str(cases), "--json", str(out)]), 0)
            self.assertEqual(json.loads(out.read_text())["c"]["fire"], [1, 1])

    def test_a_missing_binary_is_a_clean_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01")
            self.assertEqual(recall.main(["run", "--bin", "/no/such/kibitzer", "--cases", str(cases)]), 2)

    def test_min_recall_uses_the_wilson_lower_bound(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            for i in range(3):
                add_case(cases, f"c__x__0{i}")
            binary = fake_binary(tmp, 'echo "a.go:1: [r] m"; exit 1\n')
            self.assertEqual(recall.main(["run", "--bin", binary, "--cases", str(cases), "--min-recall", "0.3"]), 0)
            self.assertEqual(recall.main(["run", "--bin", binary, "--cases", str(cases), "--min-recall", "0.9"]), 1)


class ValidateTests(unittest.TestCase):
    def _expect_exit(self, **fields):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp)
            add_case(cases, "c__x__01")
            if fields:
                add_case(cases, "c__x__02", **fields)
            with self.assertRaises(SystemExit):
                recall.load_cases(cases)

    def test_malformed_cases_are_rejected(self):
        self._expect_exit(expect="maybe")
        self._expect_exit(mode="sideways")
        self._expect_exit(severity="catastrophic")
        self._expect_exit(target="missing.go")
        self._expect_exit(expect="quiet")  # no twin_of
        self._expect_exit(expect="quiet", twin_of="nope")

    def test_a_valid_pair_loads(self):
        with tempfile.TemporaryDirectory() as tmp:
            add_case(tmp, "c__x__01")
            add_case(tmp, "c__x__01-clean", expect="quiet", twin_of="c__x__01")
            self.assertEqual(len(recall.load_cases(tmp)), 2)


class PpvTests(unittest.TestCase):
    def test_ppv_matches_the_closed_form(self):
        import io
        from contextlib import redirect_stdout
        buffer = io.StringIO()
        with redirect_stdout(buffer):
            recall.main(["ppv", "--recall", "0.8", "--fp-per-unit", "0.01", "--prevalence", "0.01"])
        self.assertIn("44.7%", buffer.getvalue())  # 0.008 / (0.008 + 0.0099)


if __name__ == "__main__":
    unittest.main()
