#!/usr/bin/env python3
"""Oracle for `kibitzer architecture affected --lang rust`: `cargo metadata --no-deps` gives the
workspace members and their path dependencies; the reverse closure of the crates owning each
commit's changed files is compared with kibitzer's output at each of the last N non-merge commits.
Crates outside the workspace (e.g. an excluded `fuzz`) are reported by kibitzer only and are listed
separately. Commits where kibitzer prints `__ALL__` are counted, not compared.

usage: affected-cargo-oracle.py <kibitzer-binary> <rust-repo-dir> [N=60]
"""
import json, os, subprocess, sys, tempfile

kib, repo = sys.argv[1], os.path.abspath(sys.argv[2])
n = int(sys.argv[3]) if len(sys.argv) > 3 else 60
wt = os.path.join(tempfile.mkdtemp(prefix='affected-cargo-oracle-'), 'wt')

def sh(*a, cwd=None):
    return subprocess.run(a, cwd=cwd, capture_output=True, text=True)

commits = sh('git', 'rev-list', '--no-merges', '-n', str(n), 'HEAD', cwd=repo).stdout.split()
sh('git', 'worktree', 'add', '--detach', wt, 'HEAD', cwd=repo)
stats = dict(compared=0, bail=0, equal=0, only_kibitzer=0, missing=0, not_rust=0)
try:
    for c in commits:
        sh('git', 'checkout', '-q', '-f', c, cwd=wt)
        changed = sh('git', 'diff', '--name-only', f'{c}~1', c, cwd=wt).stdout.split()
        meta = json.loads(sh('cargo', 'metadata', '--no-deps', '--format-version', '1', cwd=wt).stdout or '{}')
        pkgs = {p['name']: os.path.dirname(p['manifest_path']) for p in meta.get('packages', [])}
        if not any(f.endswith(('.rs', 'Cargo.toml', 'Cargo.lock')) for f in changed):
            stats['not_rust'] += 1
            continue
        out = sh(kib, 'architecture', 'affected', '--path', wt, '--base', f'{c}~1', '--lang', 'rust').stdout.split()
        if '__ALL__' in out:
            stats['bail'] += 1
            continue
        rev = {}
        for p in meta.get('packages', []):
            for d in p['dependencies']:
                if d['name'] in pkgs:
                    rev.setdefault(d['name'], set()).add(p['name'])
        seeds = {name for name, d in pkgs.items()
                 for f in changed if os.path.join(wt, f).startswith(d + os.sep)}
        seen, stack = set(seeds), list(seeds)
        while stack:
            for q in rev.get(stack.pop(), ()):
                if q not in seen:
                    seen.add(q)
                    stack.append(q)
        got = set(out)
        stats['compared'] += 1
        stats['missing'] += len(seen - got)
        extra = got - seen
        stats['equal' if not extra else 'only_kibitzer'] += 1
        if seen - got or extra:
            print(c[:8], 'oracle-only', sorted(seen - got), 'kibitzer-only', sorted(extra))
finally:
    sh('git', 'worktree', 'remove', '--force', wt, cwd=repo)
print(stats)
