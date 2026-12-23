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
