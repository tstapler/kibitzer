"""One-off sampler for tsjs-group-2026-12-31.md: reads the stored run output, writes the unlabeled sample.

Needs <T>/out/<es|ng>-<check>.txt and the two clones under <T>/corpus/, neither committed; kept for the method."""
import glob, os, re, json, random, subprocess, sys

T = sys.argv[1]  # task dir holding out/ and corpus/
OUT = sys.argv[2]
REPOS = {
    'es': ('eslint/eslint', 'corpus/eslint-eslint', {'.js', '.mjs', '.cjs', '.jsx'}),
    'ng': ('angular/angular', 'corpus/angular-angular', {'.ts', '.tsx'}),
}
PER = 6
rng = random.Random(37)
shas = {k: subprocess.check_output(['git', '-C', f'{T}/{v[1]}', 'rev-parse', 'HEAD'], text=True).strip() for k, v in REPOS.items()}
counts, sample = {}, []
for f in sorted(glob.glob(f'{T}/out/*.txt')):
    slug, check = os.path.basename(f)[:-4].split('-', 1)
    if slug not in REPOS:
        continue
    repo, sub, exts = REPOS[slug]
    root = f'{T}/{sub}/'
    recs = []
    for l in open(f):
        l = l.rstrip('\n')
        if not l:
            continue
        m = re.match(r'(.+?):(\d+): (?:\[([\w:-]+)\] )?(.*)$', l)
        if m and m.group(1).startswith('/'):
            path = m.group(1).replace(root, '')
            if os.path.splitext(path)[1] not in exts:
                continue
            recs.append({'file': path, 'line': int(m.group(2)), 'rule': m.group(3) or check, 'message': m.group(4).replace(root, '')})
        else:
            msg = re.sub(r'^\[[\w-]+\] ', '', l).replace(root, '')
            d = msg.split(' totals ')[0]
            if check.startswith('package-size') and not (any(os.path.splitext(x)[1] in exts for x in os.listdir(root + d) if os.path.isfile(root + d + '/' + x))):
                continue  # directory holds no file of this repo's language
            recs.append({'file': None, 'line': None, 'rule': check, 'message': msg})
    counts.setdefault(repo, {})[check] = len(recs)
    recs.sort(key=lambda r: (r['file'] or '', r['line'] or 0, r['message']))
    n = len(recs)
    pick = recs if n <= PER else [recs[rng.randrange(i * n // PER, (i + 1) * n // PER)] for i in range(PER)]
    for r in pick:
        r.update(repo=repo, sha=shas[slug], check=check, stratum_size=n,
                 permalink=(f"https://github.com/{repo}/blob/{shas[slug]}/{r['file']}#L{r['line']}" if r['file'] else None))
        sample.append(r)
json.dump({'seed': 37, 'per_repo_check': PER, 'shas': {REPOS[k][0]: v for k, v in shas.items()},
           'counts': counts, 'findings': sample, 'note': 'no verdicts; unlabeled sample'}, open(OUT, 'w'), indent=1)
print(len(sample)); print(json.dumps(counts, indent=0))
