"""One-off sampler for param-object-package-size-2027-01-01.md: reads stored run output, writes the unlabeled sample.

Needs <T>/out/<slug>-<check>.txt and the clones under <T>/corpus/, neither committed; kept for the method."""
import glob, os, re, json, random, subprocess, sys

T = sys.argv[1]  # task dir holding out/ and corpus/
OUT = sys.argv[2]
REPOS = {
    'dj': ('django/django', 'corpus/django-django', {'.py'}),
    'es': ('eslint/eslint', 'corpus/eslint-eslint', {'.js', '.mjs', '.cjs', '.jsx'}),
    'ng': ('angular/angular', 'corpus/angular-angular', {'.ts', '.tsx'}),
    'nia': ('android/nowinandroid', 'corpus/android-nowinandroid', {'.kt', '.kts'}),
    'kt': ('ktorio/ktor', 'corpus/ktorio-ktor', {'.kt', '.kts'}),
    'ca': ('apache/cassandra', 'corpus/apache-cassandra', {'.java'}),
}
PER = 30
_idx = {}


def dir_exts(root):
    # package key = directory path below a source root (cassandra: src/java/org/...), so index every suffix
    if root not in _idx:
        ix = {}
        for dp, _, fs in os.walk(root):
            if '/.git' in dp:
                continue
            es = {os.path.splitext(x)[1] for x in fs}
            parts = os.path.relpath(dp, root).split(os.sep)
            for i in range(len(parts)):
                ix.setdefault('/'.join(parts[i:]), set()).update(es)
        _idx[root] = ix
    return _idx[root]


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
        m = re.match(r'(/.+?):(\d+): (?:\[([\w:-]+)\] )?(.*)$', l)
        if m:
            path = m.group(1).replace(root, '')
            recs.append({'file': path, 'line': int(m.group(2)), 'rule': m.group(3) or check, 'message': m.group(4).replace(root, '')})
        elif l.startswith('[') and check.startswith('package-size'):
            msg = re.sub(r'^\[[\w-]+\] ', '', l).replace(root, '')
            recs.append({'file': None, 'line': None, 'rule': check, 'message': msg})
        elif l and recs:  # continuation of a multi-line message
            recs[-1]['message'] += '\n' + l.replace(root, '')
    kept = []
    for r in recs:
        if r['file']:
            if os.path.splitext(r['file'])[1] not in exts:
                continue
        else:
            d = r['message'].split(' totals ')[0]
            if not any(e in exts for e in dir_exts(root).get(d, ())):
                continue  # no directory with this package key holds a file of this repo's language
        kept.append(r)
    recs = kept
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
