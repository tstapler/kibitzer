import importlib.util
import subprocess
import tempfile
import unittest
from collections import Counter
from pathlib import Path

spec = importlib.util.spec_from_file_location("miner", Path(__file__).with_name("mine-go-moves.py"))
miner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(miner)

A = """package p

func keep() int {
\treturn 1
}

func (s *Server) Handle(x int) int {
\ty := x * 2
\tz := y + 1
\treturn z
}
"""
B = "package p\n\nfunc other() int {\n\treturn 2\n}\n"


def git(root, *args, date="2025-06-01T00:00:00Z"):
    env = {"GIT_AUTHOR_DATE": date, "GIT_COMMITTER_DATE": date, "PATH": "/usr/bin:/bin:/usr/local/bin"}
    subprocess.run(["git", "-C", str(root), "-c", "user.name=t", "-c", "user.email=t@t", *args],
                   check=True, capture_output=True, env=env)


def mine(root):
    tbl, subj = miner.numstat_table(str(root), "2025-01-01")
    return miner.mine_moves(str(root), tbl, subj, Counter(), "2025-01-01")


class MineMovesTests(unittest.TestCase):
    def repo(self, tmp):
        root = Path(tmp)
        git(root, "init", "-q")
        (root / "a.go").write_text(A)
        (root / "b.go").write_text(B)
        git(root, "add", ".")
        git(root, "commit", "-qm", "init")
        return root

    def test_a_method_moved_between_files_is_mined(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            handle = A[A.index("func (s *Server) Handle"):]
            (root / "a.go").write_text(A.replace(handle, "").rstrip() + "\n")
            (root / "b.go").write_text(B + "\n" + handle)
            git(root, "commit", "-qam", "move Handle")
            moves = mine(root)
            self.assertEqual([(m["key"], m["F"], m["G"]) for m in moves], [("Server.Handle", "a.go", "b.go")])
            self.assertTrue(moves[0]["same_dir"])
            self.assertFalse(moves[0]["G_new"])

    def _move_handle(self, root, message="move Handle", dest="b.go", body=None):
        handle = A[A.index("func (s *Server) Handle"):]
        (root / "a.go").write_text(A.replace(handle, "").rstrip() + "\n")
        existing = (root / dest).read_text() if (root / dest).exists() else "package p\n"
        (root / dest).write_text(existing + "\n" + (body or handle))
        git(root, "add", ".")
        git(root, "commit", "-qm", message)

    def test_revert_commits_are_not_mined(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            self._move_handle(root, message="Revert earlier change")
            self.assertEqual(mine(root), [])

    def test_a_dissimilar_body_is_not_the_same_function(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            filler = "".join(f"\tlog.Printf(\"unrelated step {i}: %v\", registry[{i}])\n" for i in range(12))
            other = "func (s *Server) Handle(x int) int {\n" + filler + "\treturn 0\n}\n"
            self._move_handle(root, body=other)
            self.assertEqual(mine(root), [])

    def test_generated_and_vendor_paths_are_not_mined(self):
        for dest in ["zz_generated.go", "vendor/x/b.go", "api.pb.go"]:
            with self.subTest(dest=dest), tempfile.TemporaryDirectory() as tmp:
                root = self.repo(tmp)
                (root / dest).parent.mkdir(parents=True, exist_ok=True)
                self._move_handle(root, dest=dest)
                self.assertEqual(mine(root), [])

    def test_three_functions_into_a_brand_new_file_is_a_split_not_a_move(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            git(root, "init", "-q")

            def fn(i):
                return f"func F{i}(x int) int {{\n\ty := x + {i}\n\tz := y * 2\n\treturn z\n}}\n\n"

            moved, stay = "".join(fn(i) for i in range(3)), "".join(fn(i) for i in range(3, 10))
            (root / "a.go").write_text("package p\n\n" + moved + stay)
            git(root, "add", ".")
            git(root, "commit", "-qm", "init")
            (root / "a.go").write_text("package p\n\n" + stay)
            (root / "new.go").write_text("package p\n\n" + moved)
            git(root, "add", ".")
            git(root, "commit", "-qm", "extract three funcs")
            self.assertEqual(mine(root), [])

    def test_moving_most_of_a_file_into_an_existing_file_is_a_split(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            git(root, "init", "-q")

            def fn(i):
                return f"func F{i}(x int) int {{\n\ty := x + {i}\n\tz := y * 2\n\treturn z\n}}\n\n"

            allf = "".join(fn(i) for i in range(4))
            (root / "a.go").write_text("package p\n\n" + allf)
            (root / "b.go").write_text("package p\n")
            git(root, "add", ".")
            git(root, "commit", "-qm", "init")
            (root / "a.go").write_text("package p\n\n" + fn(0))
            (root / "b.go").write_text("package p\n\n" + "".join(fn(i) for i in range(1, 4)))
            git(root, "add", ".")
            git(root, "commit", "-qm", "shift most of a.go into b.go")
            self.assertEqual(mine(root), [])

    def test_deleting_the_source_file_is_not_a_move(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            handle = A[A.index("func (s *Server) Handle"):]
            (root / "a.go").unlink()
            (root / "b.go").write_text(B + "\n" + handle)
            git(root, "add", "-A")
            git(root, "commit", "-qm", "drop a.go")
            self.assertEqual(mine(root), [])

    def test_non_ascii_paths_are_handled(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            self._move_handle(root, dest="caf\u00e9.go")
            moves = mine(root)
            self.assertEqual([(m["F"], m["G"]) for m in moves], [("a.go", "caf\u00e9.go")])

    def test_a_path_containing_space_b_slash_is_attributed_to_the_right_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            (root / "x b").mkdir()
            self._move_handle(root, dest="x b/c.go")
            self.assertEqual([(m["F"], m["G"]) for m in mine(root)], [("a.go", "x b/c.go")])

    def test_a_quoted_path_is_skipped_without_crashing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            self._move_handle(root, dest='we"ird.go')
            self.assertEqual(mine(root), [])

    def test_user_diff_prefix_config_does_not_break_parsing(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            self._move_handle(root)
            git(root, "config", "diff.noprefix", "true")
            self.assertEqual(len(mine(root)), 1)

    def test_a_function_edited_in_place_is_not_a_move(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            (root / "a.go").write_text(A.replace("z := y + 1", "z := y + 2"))
            self.assertEqual(mine(root), [])
            git(root, "commit", "-qam", "edit in place")
            self.assertEqual(mine(root), [])

    def test_reordering_functions_within_one_file_is_not_a_move(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            git(root, "init", "-q")
            first = "func One(x int) int {\n\ty := x * 2\n\tz := y + 1\n\treturn z\n}\n"
            second = "func Two(x int) int {\n\ty := x * 3\n\tz := y + 5\n\treturn z\n}\n"
            (root / "a.go").write_text(f"package p\n\n{first}\n{second}")
            git(root, "add", ".")
            git(root, "commit", "-qm", "init")
            (root / "a.go").write_text(f"package p\n\n{second}\n{first}")
            git(root, "commit", "-qam", "reorder")
            self.assertEqual(mine(root), [])

    def test_mass_commits_are_excluded(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            for i in range(35):
                (root / f"f{i}.go").write_text(f"package p\n// {i}\n")
            self._move_handle(root)
            self.assertEqual(mine(root), [])

    def test_the_same_function_body_moved_twice_is_reported_once(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            self._move_handle(root)
            (root / "b.go").write_text(B)
            (root / "a.go").write_text(A)
            git(root, "commit", "-qam", "move Handle back")
            self.assertEqual([(m["F"], m["G"]) for m in mine(root)], [("b.go", "a.go")])

    def test_textconv_drivers_in_the_repo_config_are_not_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            sentinel = Path(tmp) / "pwned"
            (root / ".gitattributes").write_text("*.go diff=evil\n")
            git(root, "config", "diff.evil.textconv", f"sh -c 'touch {sentinel}; cat \"$1\"' --")
            self._move_handle(root)
            mine(root)
            self.assertFalse(sentinel.exists())

    def test_git_failure_is_reported_as_an_error(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(RuntimeError):
                list(miner.git_lines(tmp, "log", "--no-such-flag"))

    def test_a_failing_repo_does_not_stop_the_others(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            self._move_handle(root)
            out = Path(tmp) / "out.jsonl"
            rc = subprocess.run(
                ["python3", "-I", str(Path(__file__).with_name("mine-go-moves.py")), "--since", "2025-01-01",
                 "--out", str(out), str(Path(tmp) / "no-such-repo"), str(root)],
                capture_output=True, text=True).returncode
            self.assertEqual(rc, 1)
            self.assertEqual(len(out.read_text().splitlines()), 1)

    def test_a_reverted_move_and_test_files_are_not_mined(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            (root / "a.go").write_text("package p\n")
            (root / "a_test.go").write_text(A)
            git(root, "add", ".")
            git(root, "commit", "-qm", "Revert something")
            self.assertEqual(mine(root), [])

    def test_an_edit_without_a_move_is_not_a_move(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.repo(tmp)
            (root / "a.go").write_text(A.replace("x * 2", "x * 3"))
            git(root, "commit", "-qam", "tweak")
            self.assertEqual(mine(root), [])


if __name__ == "__main__":
    unittest.main()
