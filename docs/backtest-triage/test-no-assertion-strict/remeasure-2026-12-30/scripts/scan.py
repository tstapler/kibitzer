#!/usr/bin/env python3
"""scan.py BIN OUT.jsonl REPO_DIR... : test-no-assertion-go findings tagged empty-stub or discarded-result."""
import concurrent.futures as cf, json, os, re, subprocess, sys
binary, out, repos = sys.argv[1], sys.argv[2], sys.argv[3:]
env = dict(os.environ, KIBITZER_ORACLE_TAGS='1')

def git(repo, *args):
    return subprocess.run(['git', '-C', repo, '-c', 'core.fsmonitor=false', *args],
                          capture_output=True, check=True).stdout.decode('utf-8', 'surrogateescape')

def files(repo):
    for f in git(repo, 'ls-files', '-z', '--', '*_test.go').split('\0'):
        if f and 'vendor' not in f.split('/'):
            p = os.path.join(repo, f)
            if os.path.isfile(p) and not os.path.islink(p) and os.path.getsize(p) < 1_000_000:
                yield f

def one(job):
    repo, f = job
    try:
        r = subprocess.run([binary, 'check', 'native', 'test-no-assertion-go', '--', f], cwd=repo,
                           capture_output=True, text=True, errors='replace', env=env, timeout=60)
    except subprocess.TimeoutExpired:
        return repo, f, None
    if r.returncode >= 2:
        return repo, f, None
    found, cur = [], None
    for line in r.stdout.splitlines():
        m = re.match(r'^\S+?:(\d+):.*?\[test-no-assertion\] (\w+):', line)
        if m:
            cur = {'file': f, 'line': int(m[1]), 'func': m[2], 'tag': None}
            found.append(cur)
        t = re.search(r'\[tag=([\w-]+)\]', line)
        if t and cur:
            cur['tag'] = t[1]
    return repo, f, found

jobs = [(r, f) for r in repos for f in files(r)]
bad, rows, total = [], [], 0
shas = {r: git(r, 'rev-parse', 'HEAD').strip() for r in repos}
with cf.ThreadPoolExecutor(12) as ex:
    for repo, f, found in ex.map(one, jobs):
        if found is None:
            bad.append(f'{repo}/{f}')
            continue
        total += len(found)
        name = '/'.join(repo.rstrip('/').split('/')[-2:])
        rows += [dict(repo=name, dir=repo, sha=shas[repo], **x) for x in found
                 if x['tag'] in ('empty-stub', 'discarded-result')]
rows.sort(key=lambda x: (x['repo'], x['file'], x['line']))
with open(out, 'w') as fh:
    fh.writelines(json.dumps(x) + '\n' for x in rows)
stubs = [x for x in rows if x['tag'] == 'empty-stub']
print(f'repos={len(repos)} files={len(jobs)} errors={len(bad)} findings={total} strict={len(rows)} '
      f'empty_stub={len(stubs)} stub_repos={len({x["repo"] for x in stubs})}')
for b in bad:
    print('ERR', b)
