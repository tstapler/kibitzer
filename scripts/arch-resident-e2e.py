#!/usr/bin/env python3
"""End-to-end check and measurement of the resident architecture model over real MCP stdio.

Clones <repo> twice into a temp directory: one copy opts in (`architecture.incremental`), one
does not. Both get the same edits; every MCP answer from the opted-in copy is compared with
the batch answer from the other. Daemon, cache and runtime directory are private to the run.

Usage: scripts/arch-resident-e2e.py <kibitzer-binary> <repo> [rounds]
       scripts/arch-resident-e2e.py --hook-path <kibitzer-binary> <repo> [edits]

`--hook-path` (measurement only, not a check) applies one edit at a time through the real
`kibitzer hook`, timing it end to end, then times the MCP query that follows.
"""

import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

SOURCE_SUFFIXES = (".go", ".rs", ".ts", ".js", ".py", ".java", ".kt")


class Mcp:
    def __init__(self, binary, env, cwd):
        self.proc = subprocess.Popen(
            [binary, "mcp"], env=env, cwd=cwd, stdin=subprocess.PIPE,
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        self.next_id = 0
        self.call("initialize", {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "arch-e2e", "version": "0"}})
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def send(self, message):
        self.proc.stdin.write(json.dumps(message) + "\n")
        self.proc.stdin.flush()

    def call(self, method, params):
        self.next_id += 1
        self.send({"jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params})
        while True:
            line = self.proc.stdout.readline()
            if not line:
                raise RuntimeError("MCP server exited")
            reply = json.loads(line)
            if reply.get("id") == self.next_id:
                return reply["result"]

    def tool(self, name, arguments):
        start = time.monotonic()
        result = self.call("tools/call", {"name": name, "arguments": arguments})
        return result["content"][0]["text"], (time.monotonic() - start) * 1000

    def close(self):
        self.proc.kill()
        self.proc.wait()


def addition(rel, round_no):
    """A new function at the end of the file; a comment where that would not parse."""
    name = f"arch_e2e_{round_no}"
    templates = {".go": f"func {name}() {{}}", ".rs": f"fn {name}() {{}}",
                 ".ts": f"function {name}() {{}}", ".js": f"function {name}() {{}}",
                 ".py": f"def {name}():\n    pass"}
    return f"\n{templates.get(Path(rel).suffix, f'// {name}')}\n"


def git(cwd, *args):
    return subprocess.run(["git", "-C", str(cwd), *args], check=True,
                          capture_output=True, text=True).stdout


def daemon_pids(runtime):
    pids = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            cmd = (entry / "cmdline").read_bytes().split(b"\0")
            env = (entry / "environ").read_bytes()
        except OSError:
            continue
        if b"daemon" in cmd and f"XDG_RUNTIME_DIR={runtime}".encode() in env.split(b"\0"):
            pids.append(int(entry.name))
    return pids


def rss_mb(pid, field="VmRSS"):
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith(field):
            return int(line.split()[1]) // 1024
    return 0


def percentile(values, pct):
    ordered = sorted(values)
    return ordered[max(1, -(-len(ordered) * pct // 100)) - 1]


def hook(binary, env, copy, rel, added):
    """One `PostToolUse` through the real hook process; returns its wall time in ms."""
    event = {"hook_event_name": "PostToolUse", "tool_name": "Edit", "cwd": str(copy),
             "tool_input": {"file_path": str(copy / rel), "old_string": "",
                            "new_string": added}}
    start = time.monotonic()
    done = subprocess.run([binary, "hook"], env=env, cwd=copy, input=json.dumps(event),
                          capture_output=True, text=True)
    elapsed = (time.monotonic() - start) * 1000
    if done.returncode not in (0, 2):
        sys.exit(f"hook failed ({done.returncode}): {done.stderr[-500:]}")
    return elapsed


def summary(name, values):
    print(f"{name}: p50 {percentile(values, 50):.0f} ms, p95 {percentile(values, 95):.0f} ms, "
          f"p99 {percentile(values, 99):.0f} ms (n={len(values)})")


def replay_hook_path(binary, env, copies, servers, files, queries, outcome, edits):
    on = copies["on"]
    times = {name: [] for name in (
        "hook e2e, incremental off", "hook e2e, incremental on",
        "query after hook, resident", "query after hook, fallback")}
    for edit in range(1, edits + 1):
        rel = files[(edit * 7919) % len(files)]
        added = addition(rel, edit)
        for name, label in (("off", "off"), ("on", "on")):
            with open(copies[name] / rel, "a") as handle:
                handle.write(added)
            times[f"hook e2e, incremental {label}"].append(
                hook(binary, env, copies[name], rel, added))
        tool, arguments = queries(on)[edit % 3]
        _, elapsed = servers["on"].tool(tool, arguments)
        source = "resident" if outcome() is None else "fallback"
        times[f"query after hook, {source}"].append(elapsed)
    for name, values in times.items():
        if values:
            summary(name, values)


def main():
    hook_path = sys.argv[1] == "--hook-path"
    args = sys.argv[2:] if hook_path else sys.argv[1:]
    binary, repo = os.path.abspath(args[0]), Path(args[1]).resolve()
    rounds = int(args[2]) if len(args) > 2 else (100 if hook_path else 20)
    # Lines appear as they happen, and `timeout` still runs the cleanup below.
    sys.stdout.reconfigure(line_buffering=True)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit("terminated"))
    work = Path(tempfile.mkdtemp(prefix="arch-e2e-"))
    runtime, cache = work / "run", work / "cache"
    runtime.mkdir(mode=0o700)
    env = {**os.environ, "XDG_RUNTIME_DIR": str(runtime), "XDG_CACHE_HOME": str(cache)}
    env.pop("KIBITZER_NO_AUTO_DAEMON", None)
    copies = {}
    for name, enabled in (("on", True), ("off", False)):
        copy = work / name
        subprocess.run(["git", "clone", "-q", "--shared", str(repo), str(copy)], check=True)
        (copy / ".kibitzer").mkdir(exist_ok=True)
        (copy / ".kibitzer" / "inspect.json").write_text(
            json.dumps({"architecture": {"incremental": enabled}}))
        copies[name] = copy
    on, off = copies["on"], copies["off"]
    log = cache / "kibitzer" / "arch-mcp-queries.jsonl"
    servers = {name: Mcp(binary, env, path) for name, path in copies.items()}
    failures = 0
    try:
        listing, _ = servers["off"].tool(
            "list_architecture_symbols",
            {"path": str(off), "kind": "function", "include_private": True, "limit": 1000})
        symbols = json.loads(listing)["symbols"]
        symbol = symbols[len(symbols) // 2]["symbol"]["id"].replace(str(off), "ROOT")
        files = [f for f in git(off, "ls-files").splitlines()
                 if f.endswith(SOURCE_SUFFIXES) and (off / f).is_file()]

        def queries(root):
            node = symbol.replace("ROOT", str(root))
            return [
                ("list_callers", {"path": str(root), "node": node, "depth": 3}),
                ("list_callees", {"path": str(root), "node": node, "depth": 3}),
                ("get_impact", {"path": str(root), "node": node}),
                ("get_architecture_node", {"path": str(root), "node": node}),
            ]

        def outcome():
            return json.loads(log.read_text().splitlines()[-1]).get("fallback")

        start = time.monotonic()
        servers["on"].tool(*queries(on)[0])
        print(f"first query: {outcome()}")
        while outcome() is not None:
            if time.monotonic() - start > 600:
                sys.exit(f"never warmed: {outcome()}")
            time.sleep(0.2)
            servers["on"].tool(*queries(on)[0])
        print(f"time to first resident answer: {time.monotonic() - start:.2f} s")
        if hook_path:
            replay_hook_path(binary, env, copies, servers, files, queries, outcome, rounds)
            print(subprocess.run([binary, "status"], env=env, cwd=on, capture_output=True,
                                 text=True).stdout)
            return

        # The batch server caches one model per prune, so most rounds after an edit rebuild.
        times = {"resident": [], "batch": [], "batch after edit": [],
                 "resident after edit": [], "fallback": []}
        compared = 0
        for round_no in range(rounds + 1):
            if round_no:
                rel = files[(round_no * 7919) % len(files)]
                for copy in (on, off):
                    with open(copy / rel, "a") as handle:
                        handle.write(addition(rel, round_no))
            asked_on, asked_off = queries(on), queries(off)
            if round_no:
                # The edited file's own symbols: a model that missed the edit differs here.
                # Only Go, TS and JS: `get_impact` by file is unsupported elsewhere.
                asked_on.append(("get_impact", {"path": str(on), "file": rel}))
                asked_off.append(("get_impact", {"path": str(off), "file": rel}))
            for index, ((tool, args_on), (_, args_off)) in enumerate(zip(asked_on, asked_off)):
                resident, resident_ms = servers["on"].tool(tool, args_on)
                reason = outcome()
                batch, batch_ms = servers["off"].tool(tool, args_off)
                compared += 1
                if resident.replace(str(on), "ROOT") != batch.replace(str(off), "ROOT"):
                    failures += 1
                    print(f"DIFF round {round_no} {tool}: {resident[:200]} != {batch[:200]}")
                after = " after edit" if round_no and index == 0 else ""
                if reason is None:
                    times["resident" + after].append(resident_ms)
                else:
                    times["fallback"].append(resident_ms)
                    print(f"fallback round {round_no} {tool}: {reason}")
                times["batch after edit" if after else "batch"].append(batch_ms)

        print(f"compared {compared} answers, {failures} differ")
        for name, values in times.items():
            if values:
                print(f"{name}: p50 {percentile(values, 50):.0f} ms, "
                      f"p95 {percentile(values, 95):.0f} ms (n={len(values)})")
        for pid in daemon_pids(runtime):
            print(f"daemon RSS {rss_mb(pid)} MB, peak {rss_mb(pid, 'VmHWM')} MB")
        source = sum((on / f).stat().st_size for f in files)
        print(f"tracked source: {source / 1e6:.1f} MB in {len(files)} files")
        print(subprocess.run([binary, "status"], env=env, cwd=on, capture_output=True,
                             text=True).stdout)
    finally:
        for server in servers.values():
            server.close()
        for pid in daemon_pids(runtime):
            os.kill(pid, signal.SIGKILL)
        shutil.rmtree(work, ignore_errors=True)
    # Fallback answers are batch output, so they would compare equal whatever the model holds.
    if times["fallback"]:
        print(f"{len(times['fallback'])} answers after warm-up were not resident")
    sys.exit(1 if failures or times["fallback"] else 0)


if __name__ == "__main__":
    main()
