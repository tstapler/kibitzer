"""Tests for ppv-label.py on synthetic packets; no kibitzer binary or corpus needed."""
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

spec = importlib.util.spec_from_file_location("ppv_label", Path(__file__).with_name("ppv-label.py"))
ppv = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ppv)

GO = """package p

func Top(a int) int {
	if a > 0 {
		return 1
	}
	return 0
}

func Sig(
	a int,
	b int,
) error {
	return nil
}
"""


def lab(i, match, actionable="na", reason="r"):
    return {"id": i, "match": match, "actionable": actionable, "reason": reason}


class FunctionContext(unittest.TestCase):
    def test_whole_function_from_inner_line(self):
        self.assertEqual(ppv.function_span(GO.splitlines(), 5), (3, 8))

    def test_multiline_signature_is_not_cut_short(self):
        self.assertEqual(ppv.function_span(GO.splitlines(), 10), (10, 15))

    def test_one_line_function_does_not_swallow_the_next_lines(self):
        text = ["package p", "func one() { return }", "var y = 2", "var z = 3"]
        self.assertEqual(ppv.function_span(text, 2), (2, 2))
        self.assertIsNone(ppv.function_span(text, 3))

    def test_line_past_end_of_file_yields_no_excerpt(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "x.go").write_text("package p\n")
            lines, ctx = ppv.excerpt(d, "x.go", 99)
        self.assertEqual((lines, ctx["kind"]), ([], "missing"))

    def test_no_function_falls_back_to_window(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "x.txt").write_text("\n".join(f"l{k}" for k in range(300)))
            lines, ctx = ppv.excerpt(d, "x.txt", 100)
        self.assertEqual((ctx["kind"], ctx["truncated"]), ("window", True))
        self.assertEqual(len(lines), ppv.BEFORE + ppv.AFTER + 1)

    def test_long_function_is_capped_and_flagged(self):
        body = "func Big() {\n" + "\tx()\n" * 600 + "}\n"
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "b.go").write_text(body)
            lines, ctx = ppv.excerpt(d, "b.go", 1)
        self.assertEqual((ctx["kind"], ctx["truncated"], len(lines)), ("function", True, ppv.MAX_CONTEXT))


class Sizing(unittest.TestCase):
    def test_required_n_is_decisive_at_that_n(self):
        n = ppv.required_n(0.20)
        self.assertLessEqual(ppv.triage.wilson_upper(round(0.2 * n), n), ppv.BAR)
        self.assertGreater(ppv.triage.wilson_upper(round(0.2 * (n - 1)), n - 1), ppv.BAR - 1e-9) if n > 10 else None

    def test_rate_at_the_bar_is_undecidable(self):
        self.assertIsNone(ppv.required_n(ppv.BAR, cap=500))

    def test_wilson_lower_below_upper(self):
        self.assertLess(ppv.wilson_lower(10, 30), ppv.triage.wilson_upper(10, 30))


class Axis(unittest.TestCase):
    def test_pass_fail_inconclusive(self):
        self.assertEqual(ppv.axis(0, 0, 40)["status"], "PASS")
        self.assertEqual(ppv.axis(30, 0, 40)["status"], "FAIL")
        self.assertEqual(ppv.axis(5, 20, 40)["status"], "INCONCLUSIVE")

    def test_strict_is_at_least_lenient(self):
        a = ppv.axis(5, 10, 40)
        self.assertGreaterEqual(a["strict_upper"], a["lenient_upper"])


class Scoring(unittest.TestCase):
    def setUp(self):
        self.ids = [f"r-{k:03d}" for k in range(1, 7)]
        self.key = {"r-005": {"gold": {"match": "yes", "actionable": "yes"}},
                    "r-006": {"gold": {"match": "no"}}}

    def labels(self, rows):
        return {r["id"]: ppv.label_class(r, "t")[0] for r in rows}

    def test_two_axes_are_reported_separately(self):
        a = self.labels([lab("r-001", "yes", "yes"), lab("r-002", "yes", "no"), lab("r-003", "no"),
                         lab("r-004", "yes", "yes"), lab("r-005", "yes", "yes"), lab("r-006", "no")])
        b = self.labels([lab("r-001", "yes", "yes"), lab("r-002", "yes", "yes"), lab("r-003", "no"),
                         lab("r-004", "yes", "yes"), lab("r-005", "yes", "no"), lab("r-006", "yes", "yes")])
        row = ppv.score_rule_v2("r", self.ids, [a, b], self.key)
        self.assertEqual(row["n"], 4)  # gold excluded
        self.assertEqual(row["match"], {"yes": 3, "no": 1, "disputed": 0})
        self.assertEqual(row["useful"], {"yes": 2, "no": 1, "disputed": 1})
        self.assertEqual(row["gold"][0], {"n": 2, "correct": 2})
        self.assertEqual(row["gold"][1], {"n": 2, "correct": 0})

    def test_cannot_judge_counts_as_disputed(self):
        a = self.labels([lab(i, "cannot_judge", reason="file not visible") for i in self.ids])
        b = self.labels([lab(i, "yes", "yes") for i in self.ids])
        row = ppv.score_rule_v2("r", self.ids, [a, b], {})
        self.assertEqual((row["cannot_judge"], row["match"]["disputed"]), (6, 6))

    def test_cannot_judge_is_not_a_definite_not_useful(self):
        a = self.labels([lab("r-001", "yes", "no")])
        b = self.labels([lab("r-001", "cannot_judge", reason="callers not visible")])
        row = ppv.score_rule_v2("r", ["r-001"], [a, b], {})
        self.assertEqual(row["useful"], {"yes": 0, "no": 0, "disputed": 1})

    def test_gold_only_packet_scores_without_crashing(self):
        ids = ["r-001", "r-002"]
        key = {"r-001": {"gold": {"match": "yes", "actionable": "yes"}}, "r-002": {"gold": {"match": "no"}}}
        a = self.labels([lab("r-001", "yes", "yes"), lab("r-002", "no")])
        row = ppv.score_rule_v2("r", ids, [a, a], key)
        self.assertEqual((row["n"], row["not_match_axis"]["status"]), (0, "NO_DATA"))

    def test_cannot_judge_requires_reason(self):
        with self.assertRaises(SystemExit):
            ppv.label_class({"id": "x", "match": "cannot_judge", "reason": " "}, "t")

    def test_match_yes_requires_actionable(self):
        with self.assertRaises(SystemExit):
            ppv.label_class({"id": "x", "match": "yes", "actionable": "na"}, "t")


class EndToEnd(unittest.TestCase):
    def write(self, root, name, rule, rows):
        d = root / f"labels-{name}"
        d.mkdir(exist_ok=True)
        (d / f"{rule}.json").write_text(json.dumps(rows))

    def test_score_cli_v2_and_v1_and_mixed(self):
        with tempfile.TemporaryDirectory() as t:
            root = Path(t)
            (root / "packets").mkdir()
            (root / "packets" / "r.json").write_text(json.dumps({"rule": "r", "findings": [{"id": "r-001"}, {"id": "r-002"}]}))
            for who in "AB":
                self.write(root, who, "r", [lab("r-001", "yes", "yes"), lab("r-002", "no")])
            out = root / "o.json"
            ppv.main(["score", "--dir", t, "--labelers", "A", "B", "--json", str(out)])
            self.assertEqual(json.loads(out.read_text())[0]["match"]["yes"], 1)
            for who in "AB":
                self.write(root, who, "r", [{"id": "r-001", "verdict": "true_positive"},
                                            {"id": "r-002", "verdict": "needs_discussion"}])
            ppv.main(["score", "--dir", t, "--labelers", "A", "B", "--json", str(out)])
            self.assertEqual(json.loads(out.read_text())[0]["needs_discussion"], 1)
            self.write(root, "B", "r", [lab("r-001", "yes", "yes"), lab("r-002", "no")])
            with self.assertRaises(SystemExit):
                ppv.main(["score", "--dir", t, "--labelers", "A", "B"])

    def test_rule_with_no_findings_writes_no_packet(self):
        with tempfile.TemporaryDirectory() as t:
            root = Path(t)
            (root / "docs.md").write_text("| `r` | smell | advisory | n/a | a rule |\n")
            repo = root / "repo"
            repo.mkdir()
            args = ppv.argparse.Namespace(repos=[f"x={repo}"], checker="c", glob="*.go", rules="r", per_rule=3, seed=1,
                                          out=str(root / "out"), bin="none", docs=str(root / "docs.md"),
                                          gold=None, gold_from_triage=0)
            orig = ppv.triage.run_checker
            ppv.triage.run_checker = lambda *a, **k: []
            try:
                ppv.cmd_sample(args)
            finally:
                ppv.triage.run_checker = orig
            self.assertFalse((root / "out/packets/r.json").exists())

    def test_empty_label_list_is_reported_as_empty(self):
        with tempfile.TemporaryDirectory() as t:
            d = Path(t) / "labels-A"
            d.mkdir()
            (d / "r.json").write_text("[]")
            with self.assertRaises(SystemExit) as cm:
                ppv.load_labels(d, "r", ["r-001"])
        self.assertIn("empty", str(cm.exception))

    def test_gold_is_seeded_and_hidden_in_packet(self):
        with tempfile.TemporaryDirectory() as t:
            root = Path(t)
            gold = [{"rule": "r", "file": "a/b.go", "line": 7, "code": "func F() {\n\tx()\n}\n",
                     "message": "m", "match": "no"}]
            (root / "gold.json").write_text(json.dumps(gold))
            (root / "docs.md").write_text("| `r` | smell | advisory | n/a | a rule |\n")
            repo = root / "repo"
            repo.mkdir()
            args = ppv.argparse.Namespace(repos=[f"x={repo}"], checker="c", glob="*.go", rules="r", per_rule=3, seed=1,
                                          out=str(root / "out"), bin="none", docs=str(root / "docs.md"),
                                          gold=str(root / "gold.json"), gold_from_triage=0)
            orig = (ppv.triage.run_checker, ppv.triage.commit_sha)
            ppv.triage.run_checker = lambda *a, **k: []
            ppv.triage.commit_sha = lambda d: "sha"
            try:
                ppv.cmd_sample(args)
            finally:
                ppv.triage.run_checker, ppv.triage.commit_sha = orig
            packet = json.loads((root / "out/packets/r.json").read_text())
            key = json.loads((root / "out/key/r.json").read_text())
            self.assertEqual(len(packet["findings"]), 1)
            self.assertNotIn("gold", json.dumps(packet["findings"]))
            self.assertNotIn("synthetic", json.dumps(packet["findings"]))
            self.assertRegex(packet["findings"][0]["repo_dir"], r"/src/r\d+$")
            self.assertEqual(key["r-001"]["gold"]["match"], "no")
            self.assertEqual(packet["findings"][0]["code"][0].split()[2], "func")  # [">", "7", "func", ...]


if __name__ == "__main__":
    unittest.main()
