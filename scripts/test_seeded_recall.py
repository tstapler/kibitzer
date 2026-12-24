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
            result = json.loads(out.read_text())["checkers"]["c"]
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
            self.assertEqual(json.loads(out.read_text())["checkers"]["c"]["fire"], [1, 1])

    def test_findings_without_a_path_prefix_still_count(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01")
            binary = fake_binary(tmp, 'echo "[c] pkg::T declares 9 methods"; exit 1\n')
            out = Path(tmp) / "out.json"
            self.assertEqual(recall.main(["run", "--bin", binary, "--cases", str(cases), "--json", str(out)]), 0)
            self.assertEqual(json.loads(out.read_text())["checkers"]["c"]["fire"], [1, 1])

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
            self.assertEqual(json.loads(out.read_text())["checkers"]["c"]["fire"], [1, 1])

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


class RunCaseTests(unittest.TestCase):
    def _spec(self, tmp, **fields):
        case_dir = Path(tmp) / "case"
        case_dir.mkdir(exist_ok=True)
        return {"checker": "c", "mode": "native", "target": "a.go", "dir": case_dir, "expect": "fire", **fields}

    def test_output_on_exit_zero_is_not_a_finding(self):
        with tempfile.TemporaryDirectory() as tmp:
            rules, error = recall.run_case(fake_binary(tmp, "echo 'a note'; exit 0\n"), self._spec(tmp))
        self.assertEqual((rules, error), ([], None))

    def test_a_crash_code_is_an_error_not_a_miss(self):
        with tempfile.TemporaryDirectory() as tmp:
            for code in (2, 101, 139):
                with self.subTest(code=code):
                    _, error = recall.run_case(fake_binary(tmp, f"exit {code}\n"), self._spec(tmp))
                    self.assertIsNotNone(error)

    def test_a_crash_code_with_finding_like_stdout_is_still_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = fake_binary(tmp, 'echo "a.go:1: [r] looks like a finding"; exit 2\n')
            rules, error = recall.run_case(binary, self._spec(tmp))
            self.assertIsNotNone(error)

    def test_stderr_output_is_an_error_even_at_exit_zero(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = fake_binary(tmp, "echo 'error: parse failure' >&2; exit 0\n")
            self.assertIsNotNone(recall.run_case(binary, self._spec(tmp))[1])

    def test_a_finding_line_starting_with_error_is_still_a_finding(self):
        with tempfile.TemporaryDirectory() as tmp:
            rules, error = recall.run_case(fake_binary(tmp, "echo 'a.go:1: [r] Error: x'; exit 1\n"), self._spec(tmp))
            self.assertEqual((rules, error), (["r"], None))

    def test_a_hung_checker_times_out_as_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, error = recall.run_case(fake_binary(tmp, "sleep 5\n"), self._spec(tmp), timeout=0.2)
            self.assertIn("timed out", error)

    def test_a_checker_waiting_on_stdin_does_not_hang(self):
        with tempfile.TemporaryDirectory() as tmp:
            _, error = recall.run_case(fake_binary(tmp, "cat >/dev/null; exit 0\n"), self._spec(tmp), timeout=5)
            self.assertIsNone(error)

    def test_the_command_line_and_cwd_are_what_the_docs_say(self):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "log"
            binary = fake_binary(tmp, f'echo "$@" > {log}; pwd >> {log}; exit 0\n')
            recall.run_case(binary, self._spec(tmp))
            recall.run_case(binary, self._spec(tmp, mode="architecture", target="."))
            self.assertEqual(log.read_text().split("\n")[0], "check architecture c .")
            native = self._spec(tmp)
            recall.run_case(binary, native)
            self.assertEqual(log.read_text().split("\n")[0], "check native c a.go")
            self.assertTrue(log.read_text().split("\n")[1].endswith("/case"))

    def test_rule_matching_is_exact(self):
        self.assertFalse(recall.verdict({"expect": "fire", "rule": "nest"}, ["deep-nesting"]))
        self.assertTrue(recall.verdict({"expect": "fire", "rule": "deep-nesting"}, ["deep-nesting"]))


class JsonAndFilterTests(unittest.TestCase):
    def test_json_records_noisy_twins_severity_and_errors(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01", severity="subtle")
            add_case(cases, "c__x__01-clean", expect="quiet", twin_of="c__x__01")
            add_case(cases, "d__y__01", checker="d")
            out = Path(tmp) / "out.json"
            binary = fake_binary(tmp, 'case "$*" in *" d "*) echo oops >&2; exit 1;; esac\necho "a.go:1: [r] m"; exit 1\n')
            self.assertEqual(recall.main(["run", "--bin", binary, "--cases", str(cases), "--json", str(out)]), 2)
            result = json.loads(out.read_text())
            self.assertEqual(len(result["errors"]), 1)
            checker = result["checkers"]["c"]
            self.assertEqual(checker["noisy"], ["c__x__01-clean"])
            self.assertEqual(checker["misses"], [])
            self.assertEqual(checker["severity"]["subtle"], [1, 1])
            self.assertEqual(checker["severity"]["moderate"], [0, 0])

    def test_the_checker_filter_limits_what_runs(self):
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01")
            add_case(cases, "d__y__01", checker="d")
            out = Path(tmp) / "out.json"
            binary = fake_binary(tmp, 'echo "a.go:1: [r] m"; exit 1\n')
            recall.main(["run", "--bin", binary, "--cases", str(cases), "--checker", "d", "--json", str(out)])
            self.assertEqual(list(json.loads(out.read_text())["checkers"]), ["d"])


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

    def test_twin_must_be_a_fire_case_of_the_same_checker_and_not_itself(self):
        for fields in ({"twin_of": "c__x__02-clean"}, {"twin_of": "d__y__01"}, {"twin_of": "c__x__02"}):
            with self.subTest(fields=fields), tempfile.TemporaryDirectory() as tmp:
                add_case(tmp, "c__x__01")
                add_case(tmp, "d__y__01", checker="d")
                add_case(tmp, "c__x__02-clean", expect="quiet", twin_of="c__x__01")
                add_case(tmp, "c__x__02", expect="quiet", **{"twin_of": "c__x__01", **fields})
                with self.assertRaises(SystemExit):
                    recall.load_cases(tmp)

    def test_an_excluded_positive_requires_an_excluded_twin(self):
        with tempfile.TemporaryDirectory() as tmp:
            add_case(tmp, "c__x__01", excluded="invalid")
            add_case(tmp, "c__x__01-clean", expect="quiet", twin_of="c__x__01")
            with self.assertRaises(SystemExit):
                recall.load_cases(tmp)

    def test_target_must_stay_inside_the_case_dir(self):
        for target in ("/etc/passwd", "../x.go", "-flag"):
            with self.subTest(target=target), tempfile.TemporaryDirectory() as tmp:
                case_dir = add_case(tmp, "c__x__01", target=target)
                if target == "-flag":
                    (case_dir / "-flag").write_text("package a\n")  # exists, so only the flag rule can reject it
                with self.assertRaises(SystemExit):
                    recall.load_cases(tmp)

    def test_a_valid_pair_loads(self):
        with tempfile.TemporaryDirectory() as tmp:
            add_case(tmp, "c__x__01")
            add_case(tmp, "c__x__01-clean", expect="quiet", twin_of="c__x__01")
            self.assertEqual(len(recall.load_cases(tmp)), 2)


class SyntaxAndTagTests(unittest.TestCase):
    def test_a_tag_in_the_message_body_is_not_the_rule(self):
        with tempfile.TemporaryDirectory() as tmp:
            spec = {"checker": "c", "mode": "native", "target": "a.go", "dir": Path(tmp), "expect": "fire"}
            for line, rule in (("a.go:3: [deep-nesting] uses m[0] here", "deep-nesting"),
                               ("a.go:3: uses m[0] here, no tag", "c"),
                               ("[pkg] 9 methods", "pkg")):
                binary = fake_binary(tmp, f"echo '{line}'; exit 1\n")
                self.assertEqual(recall.run_case(binary, spec)[0], [rule], line)

    def test_validate_syntax_flags_unparseable_go_and_python(self):
        with tempfile.TemporaryDirectory() as tmp:
            good = add_case(tmp, "c__x__01")
            (good / "a.go").write_text("package a\n\nfunc f() {}\n")
            bad = add_case(tmp, "c__x__02")
            (bad / "a.go").write_text("package a\n\nfunc f( {\n")
            self.assertEqual(recall.main(["validate", "--cases", tmp]), 0)
            self.assertEqual(recall.main(["validate", "--cases", tmp, "--syntax"]), 2)
            py = add_case(Path(tmp) / "py", "c__y__01", target="a.py")
            (py / "a.py").write_text("def f(:\n")
            self.assertEqual(recall.main(["validate", "--cases", str(Path(tmp) / "py"), "--syntax"]), 2)

    def test_a_relative_binary_path_still_works_from_the_case_dir(self):
        import os
        with tempfile.TemporaryDirectory() as tmp:
            cases = Path(tmp) / "cases"
            add_case(cases, "c__x__01")
            fake_binary(tmp, 'echo "a.go:1: [r] m"; exit 1\n')
            old = os.getcwd()
            os.chdir(tmp)
            try:
                self.assertEqual(recall.main(["run", "--bin", "./fake-kibitzer", "--cases", str(cases)]), 0)
            finally:
                os.chdir(old)

    def test_non_string_fields_and_path_twins_are_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            add_case(Path(tmp) / "a", "c__x__01", target=5)
            with self.assertRaises(SystemExit):
                recall.load_cases(Path(tmp) / "a")
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "sub"
            add_case(root, "c__x__01")
            add_case(root, "c__x__01-clean", expect="quiet", twin_of="../sub/c__x__01")  # resolves to a real case
            with self.assertRaises(SystemExit):
                recall.load_cases(root)


class PpvTests(unittest.TestCase):
    def test_out_of_range_probabilities_are_rejected(self):
        with self.assertRaises(SystemExit):
            recall.main(["ppv", "--recall", "1.5", "--fp-per-unit", "0.01", "--prevalence", "0.1"])
        with self.assertRaises(SystemExit):
            recall.main(["ppv", "--recall", "0.5", "--fp-per-unit", "0.01", "--prevalence", "2"])

    def test_ppv_matches_the_closed_form(self):
        import io
        from contextlib import redirect_stdout
        buffer = io.StringIO()
        with redirect_stdout(buffer):
            recall.main(["ppv", "--recall", "0.8", "--fp-per-unit", "0.01", "--prevalence", "0.01"])
        self.assertIn("44.7%", buffer.getvalue())  # 0.008 / (0.008 + 0.0099)


if __name__ == "__main__":
    unittest.main()
