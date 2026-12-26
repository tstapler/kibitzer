#!/usr/bin/env python3
"""Compile-check harness for pull-up-method-rust (docs/pull-up-method-false-positives.md).

Each fixture is a `before` crate (impls carry the duplicate method) and an `after` crate (the
hand refactor: default method with the same body in the trait, deleted from the impls, trait
signature kept). Per fixture it records: does kibitzer fire on `before`, does `before` compile
(else the fixture is invalid), does `after` compile, and does an optional probe print the same
output on both sides. The pass criterion is: no fixture fires and then fails or changes behavior.

usage: scripts/pull_up_compile_check.py --bin PATH [--fixtures MODULE] [--out DIR] [--filter SUBSTR] [--jobs N]
"""
import argparse, concurrent.futures, importlib.util, json, os, pathlib, shutil, subprocess, sys, threading

SIG = "fn run(&self, n: u32) -> String"
STD = "let m = n + 1;\n        m.to_string()"
PROBE = ('use app::Tr;\nfn main() {\n    println!("{} {}", app::a::A.run(5), app::b::B.run(5));\n}\n')


class Fx:
    def __init__(self, name, cls, body=STD, expect="fire", top="", mid="", post="", a="", b="",
                 sig=SIG, tsig=None, edition="2021", files=None, head="", probe=False, note="",
                 toml_extra=""):
        self.__dict__.update(locals())
        del self.__dict__["self"]

    def tree(self, after):
        sig = self.sig
        m = "" if after else f"{sig} {{\n        {self.body}\n    }}"
        tb = f" {{\n        {self.body}\n    }}" if after else ";"
        subs = {"@@M@@": m, "@@TB@@": tb, "@@SIG@@": sig, "@@TSIG@@": self.tsig or sig,
                "@@BODY@@": self.body}
        if self.files is None:
            files = {
                "Cargo.toml": None,
                "src/lib.rs": (
                    f"{self.head}{self.top}\n"
                    f"pub mod a {{\n    use super::Tr;\n{self.a}\n    pub struct A;\n    impl Tr for A {{\n    @@M@@\n    }}\n}}\n"
                    f"pub mod b {{\n    use super::Tr;\n{self.b}\n    pub struct B;\n    impl Tr for B {{\n    @@M@@\n    }}\n}}\n"
                    f"{self.mid}\npub trait Tr {{\n    @@TSIG@@@@TB@@\n}}\n{self.post}\n"
                ),
            }
            if self.probe:
                files["examples/probe.rs"] = PROBE
        else:
            files = dict(self.files)
        out = {}
        for path, text in files.items():
            if text is None:
                ed = f'edition = "{self.edition}"\n' if self.edition else ""
                text = f'[package]\nname = "app"\nversion = "0.1.0"\n{ed}{self.toml_extra}\n[lib]\npath = "src/lib.rs"\n\n[workspace]\n'
            for k, v in subs.items():
                text = text.replace(k, v)
            out[path] = text
        return out


def load_fixtures(path):
    spec = importlib.util.spec_from_file_location("fixtures", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod.FIXTURES


def write_tree(root, tree):
    shutil.rmtree(root, ignore_errors=True)
    for rel, text in tree.items():
        p = root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)


def run(cmd, cwd, env, timeout=300, only_stdout=False):
    try:
        r = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout)
        return r.returncode, (r.stdout if only_stdout else r.stdout + r.stderr)
    except subprocess.TimeoutExpired:
        return 124, "timeout"


tl = threading.local()


def tgt(base, n):
    if not hasattr(tl, "id"):
        tl.id = n
    return str(base / f"t{tl.id}")


def evaluate(fx, args, slot):
    out = pathlib.Path(args.out) / fx.name
    env = dict(os.environ)
    env["CARGO_TARGET_DIR"] = str(pathlib.Path(args.out) / "_target" / f"t{slot}")
    env["XDG_CACHE_HOME"] = str(pathlib.Path(args.out) / "_cache" / f"t{slot}")
    env["KIBITZER_DUPLICATE_INDEX_DIR"] = str(pathlib.Path(args.out) / "_dup" / f"t{slot}")
    env["CARGO_NET_OFFLINE"] = "true"
    res = {"name": fx.name, "cls": fx.cls, "expect": fx.expect}
    for side in ("before", "after"):
        d = out / side
        write_tree(d, fx.tree(side == "after"))
        if side == "before":
            rc, txt = run([args.bin, "check", "architecture", "pull-up-method-rust", str(d)], d, env)
            res["fired"] = "pull-up-method-rust:" in txt
            res["kib"] = txt.strip()[:300]
        cmd = ["cargo", "check", "--offline", "--all-targets", "--quiet"]
        if args.toolchain:
            cmd.insert(1, "+" + args.toolchain)
        rc, txt = run(cmd, d, env)
        res[side + "_ok"] = rc == 0
        if rc != 0:
            res[side + "_err"] = [l for l in txt.splitlines() if l.startswith("error")][:3]
    res["behavior_same"] = None
    if fx.probe and res["before_ok"] and res["after_ok"]:
        outs = []
        for side in ("before", "after"):
            rc, txt = run(["cargo", "run", "--offline", "--quiet", "--example", "probe"], out / side, env, only_stdout=True)
            outs.append((rc, txt.strip()))
        res["behavior_same"] = outs[0] == outs[1]
        res["behavior"] = outs
    return res


def run_stdout(txt):
    return "\n".join(l for l in txt.splitlines() if not l.startswith(("warning", " ", "=")) and l.strip())


def verdict(r):
    if not r["before_ok"]:
        return "INVALID"
    if r["fired"]:
        if not r["after_ok"]:
            return "BAD-compile"
        if r["behavior_same"] is False:
            return "BAD-behavior"
        return "ok-fire" if r["expect"] != "silent" else "fire-unexpected-but-compiles"
    if not r["after_ok"] or r["behavior_same"] is False:
        return "silent-needed"
    return "silent-recall-loss"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--bin", required=True)
    ap.add_argument("--fixtures", default=str(pathlib.Path(__file__).with_name("pull_up_compile_fixtures.py")))
    ap.add_argument("--out", required=True)
    ap.add_argument("--filter", default="")
    ap.add_argument("--jobs", type=int, default=6)
    ap.add_argument("--toolchain", default="")
    ap.add_argument("--json", default="")
    args = ap.parse_args()
    fxs = [f for f in load_fixtures(args.fixtures) if args.filter in f.name]
    names = [f.name for f in fxs]
    assert len(names) == len(set(names)), "duplicate fixture names"
    results = []
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as ex:
        futs = {}
        slots = list(range(args.jobs))
        lock = threading.Lock()

        def work(fx):
            with lock:
                slot = slots.pop()
            try:
                return evaluate(fx, args, slot)
            finally:
                with lock:
                    slots.append(slot)

        for r in ex.map(work, fxs):
            r["verdict"] = verdict(r)
            results.append(r)
    counts = {}
    for r in results:
        counts.setdefault(r["cls"], {}).setdefault(r["verdict"], 0)
        counts[r["cls"]][r["verdict"]] += 1
        flag = "" if r["verdict"] in ("ok-fire", "silent-needed") else "  <--"
        print(f'{r["name"]:<14} {r["cls"]:<3} fired={int(r["fired"])} before={int(r["before_ok"])} after={int(r["after_ok"])} {r["verdict"]}{flag}')
        if r["verdict"].startswith("BAD") or r["verdict"] == "INVALID":
            print("      ", r.get("before_err") if r["verdict"] == "INVALID" else r.get("after_err") or r.get("behavior"))
    tot = {}
    for c, d in sorted(counts.items()):
        print(c, d)
        for k, v in d.items():
            tot[k] = tot.get(k, 0) + v
    print("TOTAL", len(results), tot, "fired:", sum(r["fired"] for r in results))
    if args.json:
        pathlib.Path(args.json).write_text(json.dumps(results, indent=1))
    bad = sum(v for k, v in tot.items() if k.startswith("BAD") or k == "INVALID")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
