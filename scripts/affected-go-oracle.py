#!/usr/bin/env python3
"""Oracle for `kibitzer architecture affected --lang go`: `go list` import data (including test and
external-test imports, what `go list -test -deps` follows) gives each package's reverse closure; for
a sample of packages the script touches a non-test file, runs kibitzer and reports packages the
oracle reaches that kibitzer did not print ("missing"; must be 0).

usage: affected-go-oracle.py <kibitzer-binary> <go-repo-dir>   (works on a scratch copy of the repo)
"""
import subprocess, sys, os, shutil, random, json
kib, src = sys.argv[1], sys.argv[2]
import tempfile
dst = os.path.join(tempfile.mkdtemp(prefix='affected-go-oracle-'), os.path.basename(src))
shutil.rmtree(dst, ignore_errors=True)
shutil.copytree(src, dst, symlinks=True)
def sh(*a, **k): return subprocess.run(a, cwd=dst, capture_output=True, text=True, **k)
fmt='{{.ImportPath}}|{{.Dir}}|{{join .Imports " "}}|{{join .TestImports " "}}|{{join .XTestImports " "}}'
out = sh('go','list','-test=false','-f',fmt,'./...').stdout.splitlines()
pk={}
for l in out:
    ip,d,i,t,x = l.split('|')
    pk[ip]=(d,set(i.split()),set(t.split()),set(x.split()))
mods=set(pk)
rev={}
def add(a,b):
    rev.setdefault(b,set()).add(a)
for ip,(d,i,t,x) in pk.items():
    for b in i|t|x:
        if b in mods and b!=ip: add(ip,b)
def closure(s):
    seen={s}; st=[s]
    while st:
        c=st.pop()
        for p in rev.get(c,()):
            if p not in seen: seen.add(p); st.append(p)
    return seen
# only xtest-only edges count for classification
rev_noxt={}
for ip,(d,i,t,x) in pk.items():
    for b in i|t:
        if b in mods and b!=ip: rev_noxt.setdefault(b,set()).add(ip)
def closure2(s):
    seen={s}; st=[s]
    while st:
        c=st.pop()
        for p in rev_noxt.get(c,()):
            if p not in seen: seen.add(p); st.append(p)
    return seen
random.seed(1)
cands=[ip for ip in pk if any(f.endswith('.go') and not f.endswith('_test.go') for f in os.listdir(pk[ip][0]))]
sample=random.sample(cands,min(15,len(cands)))
tot_missing=tot_missing_noxt=0; extras=0; n=0
for D in sample:
    d=pk[D][0]
    f=next(f for f in sorted(os.listdir(d)) if f.endswith('.go') and not f.endswith('_test.go'))
    with open(os.path.join(d,f),'a') as fh: fh.write('\n// kibitzer-probe\n')
    r=sh(kib,'architecture','affected','--path','.','--base','HEAD','--lang','go')
    sh('git','checkout','-q','--',os.path.relpath(os.path.join(d,f),dst))
    got=set(r.stdout.split())
    if '__ALL__' in got: print(D,'__ALL__'); continue
    want=closure(D); w2=closure2(D)
    miss=want-got; miss2=w2-got
    tot_missing+=len(miss); tot_missing_noxt+=len(miss2); extras+=len(got-want); n+=1
    if miss: print(' ',D.split('/',3)[-1],'missing',len(miss),sorted(miss)[:3])
print(os.path.basename(src),'sampled',n,'oracle-pairs missing (incl xtest):',tot_missing,'missing (excluding xtest edges):',tot_missing_noxt,'extra:',extras)
