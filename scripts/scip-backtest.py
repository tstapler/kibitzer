#!/usr/bin/env python3
"""With/without diff of call edges for a SCIP artifact, each difference checked against the index.

    uv run --with 'protobuf>=7.36' scripts/scip-backtest.py <kibitzer> <repo> <index.scip[,more.scip]> <pb2-dir>

<pb2-dir> holds scip_pb2.py generated from scip.proto, so the check does not reuse Kibitzer's
own decoder. The repo must have no .kibitzer/inspect.json; one is written and removed.
"""

import collections
import json
import pathlib
import re
import subprocess
import sys
import tempfile

# A node starts on its `fn` line or a few above the name; a call chain may span many lines.
DEF_SLACK, CHAIN_LINES = 3, 60


def export(binary, repo):
    with tempfile.NamedTemporaryFile(suffix=".json") as out:
        run = subprocess.run(
            [binary, "architecture", "export", "--include-private", "--path", repo, "--out", out.name],
            capture_output=True, text=True, check=True,
        )
        return json.load(open(out.name)), run.stderr


def rows(model):
    return collections.Counter(
        (e["file"], e["line"], e["from"], e["to"], e["resolved"]) for e in model["call_edges"]
    )


class Oracle:
    """Occurrences and definitions read straight from the index."""

    def __init__(self, pb2_dir, paths, repo):
        sys.path.insert(0, pb2_dir)
        self.refs = collections.defaultdict(list)
        self.defs = collections.defaultdict(set)
        self.lines = {}
        self.later_line = 0
        for path in paths:
            self.add(path, repo)

    def add(self, path, repo):
        import scip_pb2

        index = scip_pb2.Index()
        index.ParseFromString(pathlib.Path(path).read_bytes())
        root = pathlib.Path(index.metadata.project_root.removeprefix("file://"))
        prefix = root.resolve().relative_to(repo)
        for doc in index.documents:
            name = str(repo / prefix / doc.relative_path)
            for occ in doc.occurrences:
                self.add_occurrence(name, occ)

    def add_occurrence(self, name, occ):
        if occ.range:
            line, column, end = occ.range[0], occ.range[1], occ.range[-1]
        else:
            r = getattr(occ, occ.WhichOneof("typed_range"))
            line = getattr(r, "line", getattr(r, "start_line", 0))
            column, end = r.start_character, r.end_character
        symbol = f"{occ.symbol} {name}" if occ.symbol.startswith("local ") else occ.symbol
        if occ.symbol_roles & 1:
            self.defs[symbol].add((name, line + 1))
        else:
            self.refs[(name, line + 1)].append((column, end, symbol))

    def symbols_at(self, file, line, callee):
        """Per line of the call chain, the symbols referenced under `callee`'s last name."""
        if file not in self.lines:
            self.lines[file] = pathlib.Path(file).read_bytes().split(b"\n")
        name = symbol_name(callee).encode()
        for at in range(line, line + CHAIN_LINES):
            found = sorted(
                symbol
                for column, end, symbol in self.refs.get((file, at), [])
                if self.lines[file][at - 1][column:end] == name
            )
            if found:
                yield at, found


def lands_on(node, definitions):
    return any(node["file"] == f and 0 <= l - node["line"] <= DEF_SLACK for f, l in definitions)


def explain_resolved(nodes, definitions, old, to):
    """A resolved edge is justified when the indexed definition is a symbol carrying id `to`."""
    shared = nodes.by_id[to]
    if not any(lands_on(node, definitions) for node in shared):
        return None
    if old is None:
        cause = "added: resolved to the indexed definition"
    elif not old[4]:
        cause = "resolved a call the heuristic left open"
    else:
        cause = "retargeted to the indexed definition"
    return f"{cause}; id shared by several definitions" if len(shared) > 1 else cause


def explain_unresolved(nodes, definitions, old, name):
    if not definitions:
        kind = "external target (no definition in the index)"
    elif len(definitions) > 1 or not any(
        lands_on(node, definitions)
        for f, _ in definitions
        for node in nodes.by_file.get(f, [])
        if node["name"] == name
    ):
        kind = "in-index target with no single modeled symbol"
    else:
        return None
    return f"added unresolved: {kind}" if old is None else f"demoted: {kind}"


def explain(oracle, nodes, old, new):
    """Why `new` replaced `old` (None for an added edge), or None when the index disagrees."""
    file, line, _, to, resolved = new
    if not resolved and not re.match(r"[^\W\d]|\$|.*\.", to, re.S):
        return None  # a call target must be a name, not punctuation
    callee = nodes.by_id[to][0]["name"] if resolved else to
    for at, symbols in oracle.symbols_at(file, line, callee):
        for symbol in symbols:
            definitions = oracle.defs.get(symbol, set())
            if resolved:
                cause = explain_resolved(nodes, definitions, old, to)
            else:
                cause = explain_unresolved(nodes, definitions, old, symbol_name(callee))
            if cause:
                if at != line:
                    oracle.later_line += 1
                return cause
    # `use a::f as g`: the call-site text is the alias, so match any reference on the line.
    for _, _, symbol in oracle.refs.get((file, line), []) if resolved else []:
        cause = explain_resolved(nodes, oracle.defs.get(symbol, set()), old, to)
        if cause:
            return f"{cause}; called through an alias"
    return None


def symbol_name(callee):
    return callee.rsplit(".", 1)[-1].rsplit("::", 1)[-1].strip()


class Nodes:
    def __init__(self, model):
        self.by_file = collections.defaultdict(list)
        self.by_id = collections.defaultdict(list)
        for package in model["packages"].values():
            for symbol in package["symbols"]:
                if symbol["kind"] in ("function", "method"):
                    self.by_id[symbol["id"]].append(symbol)
                    self.by_file[symbol["file"]].append(symbol)


def main(binary, repo, artifact, pb2_dir):
    repo = pathlib.Path(repo).resolve()
    config = repo / ".kibitzer" / "inspect.json"
    if config.exists():
        sys.exit(f"{config} exists; refusing to overwrite it")
    made_dir = not config.parent.exists()
    without, _ = export(binary, str(repo))
    config.parent.mkdir(exist_ok=True)
    artifacts = [str(pathlib.Path(a).resolve()) for a in artifact.split(",")]
    config.write_text(json.dumps({"architecture": {"scip": artifacts}}))
    try:
        with_scip, log = export(binary, str(repo))
    finally:
        config.unlink()
        if made_dir:
            config.parent.rmdir()

    print("".join(l + "\n" for l in log.splitlines() if "scip" in l), end="")
    before, after = rows(without), rows(with_scip)
    removed, added = before - after, after - before
    print(f"call edges without={sum(before.values())} with={sum(after.values())} "
          f"unchanged={sum((before & after).values())} removed={sum(removed.values())} "
          f"new={sum(added.values())}")
    oracle, nodes = Oracle(pb2_dir, artifacts, repo), Nodes(with_scip)
    open_old = collections.defaultdict(list)
    for edge in sorted(removed.elements()):
        open_old[edge[:3]].append(edge)
    causes, unexplained = collections.Counter(), []
    for edge in sorted(added.elements()):
        old = open_old[edge[:3]].pop() if open_old[edge[:3]] else None
        cause = explain(oracle, nodes, old, edge)
        if cause:
            causes[cause] += 1
        else:
            unexplained.append((old, edge))
    unexplained += [(e, None) for edges in open_old.values() for e in edges]
    for cause, count in causes.most_common():
        print(f"  {count:>7}  {cause}")
    print(f"  {len(unexplained):>7}  UNEXPLAINED")
    print(f"  ({oracle.later_line} of the explained matched on a later line of a multi-line call chain)")
    for old, new in unexplained[:25]:
        print(f"    old={old}\n    new={new}")
    for name in ("packages", "import_edges", "type_edges", "field_accesses"):
        if without[name] != with_scip[name]:
            canonical = lambda v: sorted(json.dumps(x, sort_keys=True) for x in v)
            if isinstance(without[name], dict) or canonical(without[name]) != canonical(with_scip[name]):
                print(f"UNEXPECTED: {name} differs")


if __name__ == "__main__":
    main(*sys.argv[1:])
