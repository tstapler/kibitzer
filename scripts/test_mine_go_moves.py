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
    tbl, subj, _ = miner.numstat_table(str(root), "2025-01-01")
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
