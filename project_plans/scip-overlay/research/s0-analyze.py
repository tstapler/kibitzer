import sys, random, collections, json, os
sys.path.insert(0,'.')
import scip_pb2 as pb
RG=os.path.expanduser('~/code/github.com/BurntSushi/ripgrep')
idx=pb.Index(); idx.ParseFromString(open('rg.scip','rb').read())
print('project_root',idx.metadata.project_root,'docs',len(idx.documents))
encs=collections.Counter(d.position_encoding for d in idx.documents); print('encodings',dict(encs))
def rng(r):
    r=list(r)
    return (r[0],r[1],r[0],r[2]) if len(r)==3 else tuple(r)
def contains(er,l,c):
    return (er[0],er[1])<=(l,c)<=(er[2],er[3])
def is_fn(s): return s.endswith('().') and not s.startswith('local ')
# definitions
defs={}   # symbol -> (doc, line)
fndefs=[] # (symbol, doc, line, has_enclosing)
doc_defs=collections.defaultdict(list) # doc -> [(enclosing, symbol)]
for d in idx.documents:
    for o in d.occurrences:
        if o.symbol_roles & 1 and is_fn(o.symbol):
            r=rng(o.range); has=len(o.enclosing_range)>0
            defs.setdefault(o.symbol,(d.relative_path,r[0]))
            fndefs.append((o.symbol,d.relative_path,r[0],has))
            if has: doc_defs[d.relative_path].append((rng(o.enclosing_range),o.symbol))
print('fn definitions',len(fndefs),'with enclosing_range',sum(1 for f in fndefs if f[3]))
def pkg(path):
    p=path.split('/'); return '/'.join(p[:2]) if p[0]=='crates' else '.'
def name(s):
    t=s[:-3]; 
    for sep in ('#',' ','/'):
        pass
    import re
    t=t.rstrip('`')
    m=re.search(r'([A-Za-z_][A-Za-z0-9_]*)(<[^>]*>)?$',t)
    return m.group(1) if m else t
def is_method(s): return '#' in s.split(' ',4)[-1]
fbn=collections.defaultdict(list); mbn=collections.defaultdict(list)
for sym,(path,line) in defs.items():
    (mbn if is_method(sym) else fbn)[name(sym)].append((pkg(path),sym))
def resolve_in(index,cp,n):
    c=index.get(n)
    if not c: return None
    sp=[x for x in c if x[0]==cp]
    if len(sp)==1: return sp[0][1]
    if len(c)==1: return c[0][1]
    return None
src={}
def line_text(path,l):
    if path not in src: src[path]=open(os.path.join(RG,path),'rb').read().split(b'\n')
    return src[path][l]
calls=[]
for d in idx.documents:
    for o in d.occurrences:
        if o.symbol_roles & 1 or not is_fn(o.symbol): continue
        r=rng(o.range)
        try: lt=line_text(d.relative_path,r[0])
        except Exception: continue
        pre=lt[:r[1]]
        qual='.' if pre.endswith(b'.') else ('::' if pre.endswith(b'::') else '')
        internal=o.symbol in defs
        caller=None;best=None
        for er,s in doc_defs.get(d.relative_path,[]):
            if contains(er,r[0],r[1]) and (best is None or (er[2]-er[0],er[3]-er[1])<(best[2]-best[0],best[3]-best[1])):
                best=er;caller=s
        s=o.symbol
        form='trait-method' if not is_method(s) is False and False else None
        body=s.split(' ',4)[-1]
        if '#' not in body: form='free-fn'
        elif 'impl#' in body: form='inherent-or-impl-method'
        else: form='trait-method'
        nm=name(s)
        qd=qual!=''
        h=resolve_in(mbn if qd else fbn,pkg(d.relative_path),nm) or (resolve_in(fbn,pkg(d.relative_path),nm) if qd else None)
        calls.append(dict(doc=d.relative_path,line=r[0]+1,col=r[1],sym=s,internal=internal,caller=caller,qual=qual or 'bare',form=form,heur=h))
tot=len(calls); ic=[c for c in calls if c['internal']]
print('call-like references total',tot,'internal',len(ic),'external',tot-len(ic))
print('internal with containing enclosing_range (caller found)',sum(1 for c in ic if c['caller']),'=',round(100*sum(1 for c in ic if c['caller'])/len(ic),1),'%')
def cls(c):
    if not c['internal']: return 'external-target'
    if c['heur'] is None: return 'heuristic-unresolved'
    return 'agree' if c['heur']==c['sym'] else 'disagree'
cnt=collections.Counter(cls(c) for c in calls); print('full population',dict(cnt))
cnti=collections.Counter(cls(c) for c in ic); print('internal only',dict(cnti))
for form in ('free-fn','inherent-or-impl-method','trait-method'):
    sub=[c for c in ic if c['form']==form]; print(form,len(sub),dict(collections.Counter(cls(c) for c in sub)))
for q in ('bare','.','::'):
    sub=[c for c in ic if c['qual']==q]; print('qual',q,len(sub),dict(collections.Counter(cls(c) for c in sub)))
# sample 50 internal calls stratified by form
random.seed(200)
strata={}
for c in ic: strata.setdefault((c['form']),[]).append(c)
sample=[]
quota={'free-fn':17,'inherent-or-impl-method':17,'trait-method':16}
for k,n in quota.items():
    pool=strata.get(k,[]); sample+=random.sample(pool,min(n,len(pool)))
print('sample',len(sample),dict(collections.Counter(c['form'] for c in sample)))
sc=collections.Counter(cls(c) for c in sample); print('sample classes',dict(sc))
dis=sc['disagree']+sc['heuristic-unresolved']
print('sample: heuristic != SCIP (disagree or unresolved):',dis,'/',len(sample),round(100*dis/len(sample),1),'%; strictly wrong-target:',sc['disagree'])
json.dump(sample,open('sample50.json','w'),indent=1)
# external: heuristic would resolve to an in-repo fn of same name
ext=[c for c in calls if not c['internal']]
print('external-target calls where heuristic wrongly resolves to an in-repo fn:',sum(1 for c in ext if c['heur']),'/',len(ext))
