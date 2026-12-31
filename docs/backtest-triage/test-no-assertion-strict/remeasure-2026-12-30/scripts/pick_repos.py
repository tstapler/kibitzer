#!/usr/bin/env python3
"""pick_repos.py DATA_DIR N REPO_ROOT : first N Go repos by stars that no earlier round used or named."""
import glob, json, os, re, sys
data, n, wt = sys.argv[1], int(sys.argv[2]), sys.argv[3]
ev = os.path.expanduser('~/.cache/kibitzer-eval')
texts = []
paths = [f'{ev}/strict/{f}' for f in ('used.txt', 'repos.txt', 'mentions.txt')] + [f'{ev}/used10.txt']
for pat in (f'{ev}/heldout*/*', f'{ev}/round*/*', f'{wt}/docs/**/*', f'{wt}/project_plans/**/*',
            f'{wt}/testdata/test-quality/**/*', f'{wt}/scripts/*'):
    paths += glob.glob(pat, recursive=True)
for p in paths:
    if os.path.isfile(p) and not os.path.islink(p) and os.path.getsize(p) < 5_000_000:
        texts.append(open(p, errors='replace').read().lower())
blob = '\n'.join(texts)
flat = set(re.findall(r'[\w.-]+', blob))
local = {'/'.join(p.split('/')[-2:]).lower() for p in glob.glob(os.path.expanduser('~/code/github.com/*/*'))}
rows = {}
for line in open(f'{data}/search.jsonl'):
    r = json.loads(line)
    rows[r['fullName']] = r
out = []
for r in sorted(rows.values(), key=lambda r: (-r['stargazersCount'], r['fullName'])):
    name = r['fullName']
    low = name.lower()
    owner, repo = low.split('/')
    if r['isFork'] or r['isArchived'] or r['size'] > 256_000:
        continue
    hit = low in blob and re.search(r"(?<![\w.-])" + re.escape(low) + r"(?![\w-])", blob)
    if hit or low in local or f"{owner}_{repo}" in flat or f"{owner}-{repo}" in flat:
        continue
    out.append(name)
open(f'{data}/unseen-repos.txt', 'w').write(''.join(x + '\n' for x in out[:n]))
print(f'searched={len(rows)} eligible_unseen={len(out)} selected={min(n, len(out))} '
      f'lowest_stars={rows[out[min(n, len(out)) - 1]]["stargazersCount"]}')
