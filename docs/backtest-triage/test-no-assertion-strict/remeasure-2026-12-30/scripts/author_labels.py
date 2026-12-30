#!/usr/bin/env python3
"""author_labels.py EXTRACTED.jsonl OUT.jsonl : the implementing agent's labels, one reason per class."""
import collections, json, math, sys
FALSE = {
    'the comment states why the body is left untested, with no TODO': 'B002 B089 B135',
    'gotestsum stub package: a fixture run by another test (build tag, testdata-like path)': 'B011 B017 B033 B071',
    'comment says another test covers it': 'B036 B054 B057 B068 B070 B083 B114 B144',
    'deliberate placeholder or tooling fixture, stated in a comment or the name': 'B039 B062 B100 B126',
    'course exercise or template left blank on purpose': 'B040 B048 B120',
    'comment says to ignore the test: the approach is abandoned': 'B109 B140',
}
UNSURE = {'interview snippet file whose tests only demonstrate language behaviour': 'B016'}
STUB_REASONS = [  # first match on the function text wins
    ('t.Skip', 'calls a helper that only skips, under a TODO'),
    ('testMoveLeaderWithAuth', 'calls a helper that only skips, under a TODO'),
    ('TODO', 'TODO with no oracle: unfinished'),
    ('FIXME', 'FIXME with no oracle: unfinished'),
    ('//', 'body commented out or prose only, with no stated choice'),
    ('/*', 'body commented out or prose only, with no stated choice'),
    ('', 'empty body among real tests, with no stated choice'),
]
rows = [json.loads(l) for l in open(sys.argv[1])]
special = {i: (label, why) for label, group in (('FALSE', FALSE), ('UNSURE', UNSURE))
           for why, ids in group.items() for i in ids.split()}
assert set(special) <= {r['id'] for r in rows}
out = []
for r in sorted(rows, key=lambda r: r['id']):
    label, why = special.get(r['id']) or ('TRUE', next(w for k, w in STUB_REASONS if k in r['code']))
    out.append({k: r[k] for k in ('id', 'group', 'repo', 'sha', 'file', 'line', 'func', 'tag')}
               | {'label': label, 'reason': why})
open(sys.argv[2], 'w').writelines(json.dumps(x) + '\n' for x in out)

def wilson(k, n, z=1.96):
    p = k / n
    d = 1 + z * z / n
    c, h = p + z * z / (2 * n), z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n))
    return (c - h) / d, (c + h) / d

def rep(name, sel, fp=lambda x: x['label'] != 'TRUE'):
    k, n = sum(map(fp, sel)), len(sel)
    lo, hi = wilson(k, n)
    print(f'{name}: FP {k}/{n} = {k / n:.1%} Wilson95 {lo:.1%}-{hi:.1%} repos={len({x["repo"] for x in sel})}')

code = {r['id']: r['code'] for r in rows}
env_todo = lambda x: x['label'] != 'TRUE' or '暂不方便' in code[x['id']] or x['func'] in ('TestAgent', 'TestIntegrationPublishFlow')
for g in ('unseen', 'seen', None):
    s = [x for x in out if g is None or x['group'] == g]
    name = g or 'all'
    rep(name, s)
    by = collections.Counter(x['repo'] for x in s)
    top = by.most_common(1)[0]
    rep(f'  {name} without {top[0]} ({top[1]})', [x for x in s if x['repo'] != top[0]])
    first, seen_count = [], collections.Counter()
    for x in s:
        seen_count[x['repo']] += 1
        if seen_count[x['repo']] <= 3:
            first.append(x)
    rep(f'  {name} at most 3 per repo', first)
    rates = [sum(x['label'] != 'TRUE' for x in s if x['repo'] == r) / by[r] for r in by]
    print(f'  {name} mean of per-repo FP rates: {sum(rates) / len(rates):.1%}')
    rep(f'  {name} if reasoned TODO stubs counted as deliberate', s, env_todo)
    k, m = collections.defaultdict(int), by
    for x in s:
        k[x['repo']] += x['label'] != 'TRUE'
    import random
    rng, repos, stats = random.Random(1), list(by), []
    for _ in range(10000):
        pick = rng.choices(repos, k=len(repos))
        stats.append(sum(k[r] for r in pick) / sum(m[r] for r in pick))
    stats.sort()
    print(f'  {name} repo-level bootstrap 95%: {stats[250]:.1%}-{stats[9749]:.1%}')
