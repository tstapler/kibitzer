import os
import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest


spec = importlib.util.spec_from_file_location("triage", Path(__file__).with_name("backtest-triage.py"))
triage = importlib.util.module_from_spec(spec)
spec.loader.exec_module(triage)


def git(root, *args):
    subprocess.run(["git", "-C", str(root), *args], check=True, capture_output=True)


from unittest.mock import patch

class CorpusFilesTests(unittest.TestCase):
    def test_git_enumeration_is_hardened_and_bounded(self):
        with patch.dict(os.environ, {"GIT_DIR": "/untrusted", "GIT_CONFIG_COUNT": "1"}):
            with patch.object(triage.subprocess, "run") as run:
                triage._corpus_git(Path("/repo"), "ls-files")
                args, options = run.call_args
                self.assertEqual(args[0][:3], ["git", "-c", "core.fsmonitor=false"])
                self.assertFalse(any(key.startswith("GIT_") for key in options["env"]))
                self.assertEqual(options["timeout"], 30)

    def test_path_globs_and_ignored_root(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            git(root, "init", "-q")
            (root / "src").mkdir()
            (root / "src/a.go").write_text("package a\n")
            (root / "a.go").write_text("package a\n")
            for pattern in ["*.go", "**/*.go", "src/*.go", "**/src/*.go"]:
                with self.subTest(pattern=pattern):
                    expected = sorted(str(p.relative_to(root)) for p in root.rglob(pattern) if p.is_file())
                    self.assertEqual(triage.corpus_files(root, pattern), expected)
            (root / ".gitignore").write_text("snapshot/\n")
            (root / "snapshot").mkdir()
            (root / "snapshot/a.go").write_text("package a\n")
            self.assertEqual(triage.corpus_files(root / "snapshot", "*.go"), ["a.go"])

    def test_nested_git_roots_respect_ignores_and_path_globs(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            git(root, "init", "-q")
            child = root / "module"
            child.mkdir()
            git(child, "init", "-q")
            (child / "a.go").write_text("package a\n")
            (child / ".gitignore").write_text("ignored.go\n")
            (child / "ignored.go").write_text("package a\n")
            git(child, "add", ".")
            git(child, "-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "-qm", "initial")
            for staged in [False, True]:
                if staged:
                    git(root, "add", "module")
                with self.subTest(staged=staged):
                    self.assertEqual(triage.corpus_files(root, "*.go"), ["module/a.go"])
                    self.assertEqual(triage.corpus_files(root, "module/*.go"), ["module/a.go"])

    def test_external_symlink_is_not_scanned(self):
        with tempfile.TemporaryDirectory() as temporary, tempfile.TemporaryDirectory() as external:
            root = Path(temporary)
            git(root, "init", "-q")
            outside = Path(external) / "a.go"
            outside.write_text("package a\n")
            (root / "link.go").symlink_to(outside)
            self.assertEqual(triage.corpus_files(root, "*.go"), [])


class RegressionTests(unittest.TestCase):
    def _run(self, produced, verdict, fail_on_known_fp):
        with tempfile.TemporaryDirectory() as temporary, patch.object(triage, "TRIAGE_DIR", Path(temporary)):
            triage.save_shard("s", "r", {("f.go", 1, "r"): {
                "file": "f.go", "line": 1, "rule": "r", "verdict": verdict, "note": ""}})
            args = triage.argparse.Namespace(
                mode="architecture", glob=None, repo_dir=temporary, checker="c", kibitzer_bin="k",
                rule="r", repo_slug="s", show_known=False, fail_on_known_fp=fail_on_known_fp)
            with patch.object(triage, "run_checker", return_value=produced), \
                    patch("sys.stdout", new_callable=__import__("io").StringIO):
                try:
                    triage.cmd_run(args)
                except SystemExit as e:
                    return e.code
                return 0

    def test_known_false_positive_still_firing_fails_only_when_asked(self):
        still = [{"file": "f.go", "line": 1, "rule": "r", "message": "m"}]
        self.assertEqual(self._run(still, "false_positive", True), 1)
        self.assertEqual(self._run(still, "false_positive", False), 0)

    def test_fixed_false_positive_and_true_positives_pass(self):
        still = [{"file": "f.go", "line": 1, "rule": "r", "message": "m"}]
        self.assertEqual(self._run([], "false_positive", True), 0)
        self.assertEqual(self._run(still, "true_positive", True), 0)


class RunnableCheckerTests(unittest.TestCase):
    def _fake(self, directory, script):
        path = Path(directory) / "fake-kibitzer"
        path.write_text("#!/bin/sh\n" + script)
        path.chmod(0o755)
        return str(path)

    def test_an_unregistered_checker_is_an_error_not_zero_findings(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = self._fake(tmp, "echo \"no architecture checker named 'x' registered\"; exit 1\n")
            with self.assertRaises(SystemExit):
                triage.run_checker(Path(tmp), "x", None, fake, "architecture")

    def test_a_crashing_checker_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(SystemExit):
                triage.run_checker(Path(tmp), "x", None, self._fake(tmp, "echo boom >&2; exit 2\n"), "architecture")

    def test_exit_one_without_any_output_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(SystemExit):
                triage.run_checker(Path(tmp), "x", None, self._fake(tmp, "exit 1\n"), "architecture")

    def test_exit_one_with_findings_and_exit_zero_are_fine(self):
        with tempfile.TemporaryDirectory() as tmp:
            found = self._fake(tmp, "echo 'a.go:3: [r] msg'; exit 1\n")
            self.assertEqual(len(triage.run_checker(Path(tmp), "x", None, found, "architecture")), 1)
            clean = self._fake(tmp, "exit 0\n")
            self.assertEqual(triage.run_checker(Path(tmp), "x", None, clean, "architecture"), [])

    def test_dot_slash_prefix_is_stripped_so_keys_match_the_store(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = self._fake(tmp, "echo './crates/a.rs:3: [r] msg'; exit 1\n")
            found = triage.run_checker(Path(tmp), "x", None, fake, "architecture")
            self.assertEqual(found[0]["file"], "crates/a.rs")

    def test_exit_one_with_header_before_findings_is_not_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            fake = self._fake(tmp, "printf 'header\\na.go:3: [r] msg\\nb.go:4: [r] about no checker named x\\n'; exit 1\n")
            self.assertEqual(len(triage.run_checker(Path(tmp), "x", None, fake, "architecture")), 2)

    def test_an_unregistered_native_checker_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "a.go").write_text("package a\n")
            fake = self._fake(tmp, "echo \"Error: no checker named 'x' registered\" >&2; exit 1\n")
            with self.assertRaises(SystemExit):
                triage.run_checker(Path(tmp), "x", "**/*.go", fake, "native")

    def _two_files(self, tmp):
        for n in ("a.go", "b.go"):
            (Path(tmp) / n).write_text("package a\n")

    def test_a_run_where_every_file_is_unreadable_is_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            self._two_files(tmp)
            fake = self._fake(tmp, 'echo "Error: reading $4: bad" >&2; exit 1\n')
            with self.assertRaises(SystemExit):
                triage.run_checker(Path(tmp), "x", "**/*.go", fake, "native")

    def test_one_unreadable_file_among_readable_ones_is_skipped(self):
        with tempfile.TemporaryDirectory() as tmp:
            self._two_files(tmp)
            fake = self._fake(tmp, '[ "$4" = a.go ] && { echo "Error: reading a.go: bad" >&2; exit 1; }\n'
                                   'echo "b.go:1: [r] msg"; exit 1\n')
            self.assertEqual(len(triage.run_checker(Path(tmp), "x", "**/*.go", fake, "native")), 1)

    def test_a_reading_error_about_another_path_is_still_fatal(self):
        with tempfile.TemporaryDirectory() as tmp:
            self._two_files(tmp)
            fake = self._fake(tmp, '[ "$4" = a.go ] && { echo "Error: reading other.go: bad" >&2; exit 1; }\n'
                                   'echo "b.go:1: [r] msg"; exit 1\n')
            with self.assertRaises(SystemExit):
                triage.run_checker(Path(tmp), "x", "**/*.go", fake, "native")

    def test_clean_files_are_not_counted_as_skipped(self):
        with tempfile.TemporaryDirectory() as tmp:
            self._two_files(tmp)
            fake = self._fake(tmp, "exit 0\n")
            self.assertEqual(triage.run_checker(Path(tmp), "x", "**/*.go", fake, "native"), [])

    def test_skips_are_reported_with_a_count(self):
        import contextlib, io
        with tempfile.TemporaryDirectory() as tmp:
            self._two_files(tmp)
            fake = self._fake(tmp, '[ "$4" = a.go ] && { echo "Error: reading a.go: bad" >&2; exit 1; }\nexit 0\n')
            err = io.StringIO()
            with contextlib.redirect_stderr(err):
                triage.run_checker(Path(tmp), "x", "**/*.go", fake, "native")
            self.assertIn("skipped unreadable file a.go", err.getvalue())
            self.assertIn("1 of 2 file(s) were unreadable", err.getvalue())

    def test_a_reading_error_for_a_longer_name_is_not_this_files_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            self._two_files(tmp)
            fake = self._fake(tmp, '[ "$4" = a.go ] && { echo "Error: reading a.go.bak: bad" >&2; exit 1; }\nexit 0\n')
            with self.assertRaises(SystemExit):
                triage.run_checker(Path(tmp), "x", "**/*.go", fake, "native")

    def test_findings_on_stdout_beat_a_reading_error_on_stderr(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "a.go").write_text("package a\n")
            fake = self._fake(tmp, "echo 'Error: reading a.go: bad' >&2; echo 'a.go:1: [r] m'; exit 1\n")
            self.assertEqual(len(triage.run_checker(Path(tmp), "x", "**/*.go", fake, "native")), 1)

    def test_empty_exit_one_without_the_reading_error_is_still_fatal(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / "a.go").write_text("package a\n")
            fake = self._fake(tmp, "echo 'Error: something else' >&2; exit 1\n")
            with self.assertRaises(SystemExit):
                triage.run_checker(Path(tmp), "x", "**/*.go", fake, "native")

    def test_a_crashing_native_checker_is_an_error_not_zero_findings(self):
        for body in ("exit 101\n", "exit 1\n"):
            with tempfile.TemporaryDirectory() as tmp:
                (Path(tmp) / "a.go").write_text("package a\n")
                fake = self._fake(tmp, body)
                with self.assertRaises(SystemExit):
                    triage.run_checker(Path(tmp), "x", "**/*.go", fake, "native")


class GateTests(unittest.TestCase):
    def test_clopper_pearson_matches_the_documented_bar(self):
        # docs/arch-model-incremental.md: at n=32, 4 FP clears a 30% bar and 5 does not.
        self.assertLessEqual(triage.clopper_pearson_upper(4, 32), 0.30)
        self.assertGreater(triage.clopper_pearson_upper(5, 32), 0.30)
        self.assertLessEqual(triage.clopper_pearson_upper(6, 40), 0.30)
        self.assertGreater(triage.clopper_pearson_upper(7, 40), 0.30)

    def test_clopper_pearson_edges(self):
        self.assertAlmostEqual(triage.clopper_pearson_upper(0, 1), 0.95, places=6)
        self.assertEqual(triage.clopper_pearson_upper(5, 5), 1.0)
        with self.assertRaises(ValueError):
            triage.clopper_pearson_upper(0, 0)

    def test_wilson_upper_matches_the_documented_one_liner(self):
        # README one-liner: k=7, n=40 -> upper end of the Wilson 95% interval.
        self.assertAlmostEqual(triage.wilson_upper(7, 40), 0.31950, places=4)
        self.assertLess(triage.wilson_upper(0, 30), 0.12)
        with self.assertRaises(ValueError):
            triage.wilson_upper(0, 0)

    def test_slugs_and_rules_cannot_escape_the_store(self):
        for bad in ["../x", "a/b", "", ".hidden/../x", "..", "a..b"]:
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                triage.shard_path("ok", bad)
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                triage.repo_store_dir(bad)
        self.assertEqual(triage.shard_path("a-b_c.d", "flag-argument").name, "flag-argument.jsonl")

    def _store(self, root, slug, verdicts):
        for i, verdict in enumerate(verdicts):
            triage.save_shard(slug, "r", {**triage.load_shard(slug, "r"), ("f.go", i + 1, "r"): {
                "file": "f.go", "line": i + 1, "rule": "r", "verdict": verdict, "note": ""}})

    def test_gate_counts_pool_repos_and_treat_borderline_as_configured(self):
        with tempfile.TemporaryDirectory() as temporary, patch.object(triage, "TRIAGE_DIR", Path(temporary)):
            self._store(temporary, "a", ["true_positive", "false_positive", "needs_discussion"])
            self._store(temporary, "b", ["false_positive", "true_positive"])
            self.assertEqual(triage.gate_counts(["a", "b"], "r", "fp"), (3, 5, 1))
            self.assertEqual(triage.gate_counts(["a", "b"], "r", "tp"), (2, 5, 1))
            self.assertEqual(triage.gate_counts(["a", "b"], "r", "exclude"), (2, 4, 1))
            self.assertEqual(triage.gate_counts(["a"], None, "fp"), (2, 3, 1))

    def _gate(self, verdicts, **overrides):
        with tempfile.TemporaryDirectory() as temporary, patch.object(triage, "TRIAGE_DIR", Path(temporary)):
            self._store(temporary, "g", verdicts)
            opts = dict(repo_slug=["g"], rule="r", method="clopper-pearson", max_fp=0.30,
                        min_n=32, alpha=0.05, borderline="fp")
            opts.update(overrides)
            with patch("sys.stdout", new_callable=__import__("io").StringIO), \
                    patch("sys.stderr", new_callable=__import__("io").StringIO):
                try:
                    triage.cmd_gate(triage.argparse.Namespace(**opts))
                except SystemExit as e:
                    return e.code
                return 0

    def test_gate_passes_at_four_of_thirty_two_and_fails_at_five(self):
        def verdicts(fp):
            return ["false_positive"] * fp + ["true_positive"] * (32 - fp)
        self.assertEqual(self._gate(verdicts(4)), 0)
        self.assertEqual(self._gate(verdicts(5)), 1)

    def test_gate_fails_below_min_n_even_with_no_false_positives(self):
        self.assertEqual(self._gate(["true_positive"] * 31), 1)
        self.assertEqual(self._gate(["true_positive"] * 31, min_n=30), 0)

    def test_gate_borderline_mode_changes_the_decision(self):
        base = ["true_positive"] * 27 + ["needs_discussion"] * 6
        self.assertEqual(self._gate(base, borderline="fp"), 1)
        self.assertEqual(self._gate(base, borderline="tp"), 0)

    def test_gate_wilson_uses_the_adr_006_bar(self):
        # 10/40: Wilson upper ~0.40 -> fails 0.40 at n=40 only when above; 7/40 passes (0.3195).
        seven = ["false_positive"] * 7 + ["true_positive"] * 33
        self.assertEqual(self._gate(seven, method="wilson", max_fp=0.40, min_n=30), 0)
        fifteen = ["false_positive"] * 15 + ["true_positive"] * 25
        self.assertEqual(self._gate(fifteen, method="wilson", max_fp=0.40, min_n=30), 1)

    def test_gate_exits_2_when_nothing_is_triaged_and_rejects_unknown_verdicts(self):
        self.assertEqual(self._gate([]), 2)
        with tempfile.TemporaryDirectory() as temporary, patch.object(triage, "TRIAGE_DIR", Path(temporary)):
            self._store(temporary, "g", ["flase_positive"])
            with self.assertRaises(SystemExit):
                triage.gate_counts(["g"], "r", "fp")

    def test_clopper_pearson_is_stable_for_large_n_and_validates_inputs(self):
        self.assertAlmostEqual(triage.clopper_pearson_upper(1000, 2000), 0.5186, places=3)
        self.assertAlmostEqual(triage.clopper_pearson_upper(100, 100000), 0.0012, places=4)
        for k, n, alpha in [(-1, 5, 0.05), (6, 5, 0.05), (0, 5, 0.0), (0, 5, 1.5)]:
            with self.subTest(k=k, n=n, alpha=alpha), self.assertRaises(ValueError):
                triage.clopper_pearson_upper(k, n, alpha)

    def test_sample_handles_fewer_findings_than_n_and_orders_output(self):
        findings = [{"file": f"f{i}.go", "line": i, "rule": "r", "message": "m"} for i in (3, 1, 2)]
        with tempfile.TemporaryDirectory() as temporary, patch.object(triage, "TRIAGE_DIR", Path(temporary)):
            args = triage.argparse.Namespace(
                mode="architecture", glob=None, repo_dir=temporary, checker="c", kibitzer_bin="k",
                rule="r", repo_slug="s", n=10, seed=1)
            with patch.object(triage, "run_checker", return_value=findings), \
                    patch("sys.stdout", new_callable=__import__("io").StringIO) as out, \
                    patch("sys.stderr", new_callable=__import__("io").StringIO):
                triage.cmd_sample(args)
            lines = [__import__("json").loads(line)["line"] for line in out.getvalue().splitlines()]
            self.assertEqual(lines, [1, 2, 3])

    def test_sample_is_seeded_and_independent_of_checker_output_order(self):
        findings = [{"file": f"f{i}.go", "line": i, "rule": "r", "message": "m"} for i in range(1, 21)]
        def draw(found, seed):
            with tempfile.TemporaryDirectory() as temporary, patch.object(triage, "TRIAGE_DIR", Path(temporary)):
                args = triage.argparse.Namespace(
                    mode="architecture", glob=None, repo_dir=temporary, checker="c", kibitzer_bin="k",
                    rule="r", repo_slug="s", n=5, seed=seed)
                with patch.object(triage, "run_checker", return_value=found), \
                        patch("sys.stdout", new_callable=__import__("io").StringIO) as out:
                    triage.cmd_sample(args)
                return out.getvalue()
        first = draw(findings, 7)
        self.assertEqual(first, draw(list(reversed(findings)), 7))
        self.assertEqual(len(first.strip().splitlines()), 5)
        self.assertNotEqual(first, draw(findings, 8))


if __name__ == "__main__":
    unittest.main()
