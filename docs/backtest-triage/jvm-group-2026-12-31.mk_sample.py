# One-off sampler for jvm-group-2026-12-31.sample.json (not backtest-triage.py sample). Usage: mk_sample.py <work-dir>
# Expects <work-dir>/out/<slug>-<check>.txt (check output) and <work-dir>/corpus/<owner>-<repo> clones; kept as the record of the method (those inputs are not committed, so it is not re-runnable from the repo alone).
import glob, os, re, json, random, subprocess
import sys
T = sys.argv[1]
REPOS = {'nia': ('android/nowinandroid', 'corpus/android-nowinandroid'),
         'ktor': ('ktorio/ktor', 'corpus/ktorio-ktor'),
         'cass': ('apache/cassandra', 'corpus/apache-cassandra'),
         'spring': ('spring-projects/spring-framework', 'corpus/spring-projects-spring-framework')}
EXT = {'cass': {'.java'}, 'spring': {'.java'}, 'ktor': {'.kt', '.kts'}, 'nia': {'.kt', '.kts'}}
shas = {k: subprocess.check_output(['git', '-C', f'{T}/{v[1]}', 'rev-parse', 'HEAD'], text=True).strip() for k, v in REPOS.items()}
PER = 6
rng = random.Random(37)
counts, sample = {}, []
for f in sorted(glob.glob(f'{T}/out/*.txt')):
    b = os.path.basename(f)[:-4]
    slug, check = b.split('-', 1)
    if slug not in REPOS: continue
    root = f'{T}/{REPOS[slug][1]}/'
    recs = []
    for l in open(f):
        l = l.rstrip('\n')
        if not l: continue
        m = re.match(r'(.+?):(\d+): (?:\[([\w:-]+)\] )?(.*)$', l)
        if m and m.group(1).startswith('/'):
            path = m.group(1).replace(root, '')
            if os.path.splitext(path)[1] not in EXT[slug]: continue
            raw = m.group(3) or check
            rec = {'file': path, 'line': int(m.group(2)), 'rule': raw.split(':')[0], 'message': m.group(4)}
            if raw != rec['rule']: rec['raw_rule'] = raw  # store key drops the ':suffix', as backtest-triage.py does
            recs.append(rec)
        else:
            recs.append({'file': None, 'line': None, 'rule': check, 'message': re.sub(r'^\[[\w-]+\] ', '', l)})
    counts.setdefault(REPOS[slug][0], {})[check] = len(recs)
    recs.sort(key=lambda r: (r['file'] or '', r['line'] or 0, r['message']))
    if len(recs) <= PER: pick = recs
    else:  # one random pick from each of PER equal strata of the sorted list
        n = len(recs); pick = [recs[rng.randrange(i*n//PER, (i+1)*n//PER)] for i in range(PER)]
    for r in pick:
        r.update(repo=REPOS[slug][0], sha=shas[slug], check=check,
                 permalink=(f"https://github.com/{REPOS[slug][0]}/blob/{shas[slug]}/{r['file']}#L{r['line']}" if r['file'] else None),
                 stratum_size=len(recs))
        sample.append(r)
json.dump({'seed': 37, 'per_repo_check': PER, 'shas': {REPOS[k][0]: v for k, v in shas.items()}, 'counts': counts, 'findings': sample, 'note': 'sample as drawn, no verdict fields; no triage-store rows exist for it. rule is the key form scripts/backtest-triage.py uses (raw_rule keeps a ":suffix" form)'},
          open(f'{T}/sample.json', 'w'), indent=1)
print(len(sample)); print(json.dumps(counts))
