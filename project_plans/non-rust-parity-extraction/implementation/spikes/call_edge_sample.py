"""T3.3a/b spike: sample call sites for Python, Java, Kotlin and score two resolvers.

    uv run --with tree-sitter --with tree-sitter-python==0.23.6 --with tree-sitter-java==0.23.5 \
        --with tree-sitter-kotlin python -I call_edge_sample.py dump <lang> <checkout> [--seed 200] [--per N] [--cap N]
    ... python -I call_edge_sample.py score <lang> <checkout> call-edge-verdicts/<lang>.txt [--seed N] [--cap N] [--all] [--table]

`dump` lists, per call form, the drawn call sites whose callee name has a definition in the project (a call with no
same-named definition is external by construction and is not drawn). `score` reads one label per line
(`<id> <def key | ext>`) and prints both resolvers' counts; `--all` ignores the per-form quota, `--table` prints the
sample as markdown. Resolver A is today's `arch_model::resolve_call_edges` (bare name, same package first, else
globally unique, else unresolved). Resolver B resolves by the type named at the call site. Both leave unmatched or
ambiguous calls unresolved. See call-edges.md.
"""
import collections, os, random, re, sys
import tree_sitter as ts

LANG = sys.argv[2]
ROOT = os.path.abspath(sys.argv[3])
SEED = int(sys.argv[sys.argv.index('--seed') + 1]) if '--seed' in sys.argv else 200
QUOTA = {'free': 17, 'self': 17, 'type': 16}
if LANG == 'python':
    QUOTA = {'free': 24, 'self': 24, 'type': 2}  # `Type.m()` is rare: only 2 in-repo calls exist, the other forms fill 50
if LANG == 'java':
    QUOTA = {'bare': 24, 'this': 6, 'type': 20}  # only 7 `this.m()` calls exist; gson mostly uses implicit this

if LANG == 'python':
    import tree_sitter_python as g
    EXT = '.py'
elif LANG == 'java':
    import tree_sitter_java as g
    EXT = '.java'
else:
    import tree_sitter_kotlin as g
    EXT = '.kt'
    QUOTA = {'bare': 24, 'this': 10, 'type': 16}  # run with --cap 3: SegmentPool.* alone is most `Type.m()` calls
PARSER = ts.Parser(ts.Language(g.language()))


def files():
    out = []
    for d, ds, fs in os.walk(ROOT, followlinks=True):
        ds[:] = [x for x in ds if x not in ('.venv', 'venv', '.git', 'test', 'tests', 'build', 'docs', 'examples', 'benchmarks', 'samples')
                 and not (LANG == 'kotlin' and 'test' in x.lower())]
        for f in fs:
            if f.endswith(EXT):
                p = os.path.join(d, f)
                rel = os.path.relpath(p, ROOT)
                if LANG == 'java' and '/main/' not in '/' + rel:
                    continue
                out.append(rel)
    return sorted(out)


def txt(n):
    return n.text.decode()


def child(n, t):
    return next((c for c in n.children if c.type == t), None)


CLASS_TYPES = {
    'python': {'class_definition'},
    'java': {'class_declaration', 'interface_declaration', 'enum_declaration', 'record_declaration'},
    'kotlin': {'class_declaration', 'object_declaration', 'interface_declaration'},
}[LANG]
FUNC_TYPES = {
    'python': {'function_definition'},
    'java': {'method_declaration', 'constructor_declaration'},
    'kotlin': {'function_declaration'},
}[LANG]
CALL_TYPES = {'python': {'call'}, 'java': {'method_invocation'}, 'kotlin': {'call_expression'}}[LANG]


def name_of(n):
    f = n.child_by_field_name('name')
    return txt(f) if f is not None else None


def bases_of(n):
    names = []
    if LANG == 'python':
        sc = n.child_by_field_name('superclasses')
        if sc is not None:
            for c in sc.named_children:
                if c.type == 'identifier':
                    names.append(txt(c))
                elif c.type == 'attribute':
                    names.append(txt(c).split('.')[-1])
    else:
        def walk(x):
            if x.type in ('type_identifier', 'identifier') and x.parent.type in (
                    'user_type', 'superclass', 'super_interfaces', 'type_list', 'extends_interfaces', 'generic_type', 'scoped_type_identifier'):
                names.append(txt(x))
            for c in x.children:
                if c.type in ('class_body', 'interface_body', 'enum_body', 'type_arguments', 'value_arguments', 'block'):
                    continue
                walk(c)
        for c in n.children:
            if c.type in ('superclass', 'super_interfaces', 'extends_interfaces', 'delegation_specifiers'):
                walk(c)
        # keep only the head of a generic or scoped name
        names = [x for x in names if x[:1].isupper()]
    return names


class Def:
    def __init__(s, file, line, cls, name, pkg, recv=None):
        s.file, s.line, s.cls, s.name, s.pkg, s.recv = file, line, cls, name, pkg, recv

    @property
    def key(s):
        return f'{s.file}::{s.cls + "." if s.cls else ""}{s.name}'


class Cls:
    def __init__(s, file, line, name, bases, outer, pkg):
        s.file, s.line, s.name, s.bases, s.outer, s.pkg = file, line, name, bases, outer, pkg


defs, classes, calls, imports = [], [], [], {}
ALL_CALLS = [0]  # every call node inside a function body, in scope or not


def pkg_of(rel, tree):
    if LANG == 'python':
        return os.path.dirname(rel)
    for c in tree.root_node.children:
        if c.type == 'package_declaration' or c.type == 'package_header':
            return re.sub(r'(^package\s+|;|\s)', '', txt(c))
    return ''


def ext_receiver(n):
    """Simple name of a Kotlin extension function's receiver type, else None."""
    if LANG != 'kotlin':
        return None
    for c in n.children:
        if c.type == 'identifier' and c.id == (n.child_by_field_name('name') or c).id:
            return None
        if c.type in ('user_type', 'nullable_type'):
            u = c if c.type == 'user_type' else next((x for x in c.children if x.type == 'user_type'), None)
            ident = next((x for x in (u.children if u else []) if x.type == 'identifier'), None)
            return type_param_bound(n, txt(ident)) if ident else None
    return None


def type_param_bound(fn_node, name):
    """`S : BufferedSink` receivers resolve to their bound; any other name is returned as is."""
    tps = next((c for c in fn_node.children if c.type == 'type_parameters'), None)
    for tp in (tps.children if tps else []):
        idents = [x for x in tp.children if x.type == 'identifier']
        bound = next((x for x in tp.children if x.type == 'user_type'), None)
        if tp.type == 'type_parameter' and idents and txt(idents[0]) == name and bound is not None:
            b = next((x for x in bound.children if x.type == 'identifier'), None)
            return txt(b) if b else name
    return name


def collect(rel):
    src = open(os.path.join(ROOT, rel), 'rb').read()
    tree = PARSER.parse(src)
    pkg = pkg_of(rel, tree)
    imap = {}
    imports[rel] = imap
    lines = src.decode(errors='replace').splitlines()
    if LANG != 'python':
        for ln in lines:
            m = re.match(r'import\s+(?!static\s)([\w.]+?)(?:\s+as\s+(\w+))?\s*;?\s*$', ln)
            if m:
                imap[m.group(2) or m.group(1).split('.')[-1]] = m.group(1)

    def walk(n, cls, fn):
        t = n.type
        if LANG == 'python' and t in ('import_statement', 'import_from_statement'):
            py_imports(n, rel, imap)
        if t in CLASS_TYPES:
            nm = name_of(n)
            if nm:
                c = Cls(rel, n.start_point[0] + 1, nm, bases_of(n), cls.name if cls else None, pkg)
                classes.append(c)
                for ch in n.children:
                    walk(ch, c, None)
                return
        if t in FUNC_TYPES:
            nm = name_of(n)
            if nm and not (fn and LANG == 'python' and cls is None and False):
                d = Def(rel, n.start_point[0] + 1, cls.name if (cls and fn is None) else None, nm, pkg, ext_receiver(n))
                defs.append(d)
                for ch in n.children:
                    walk(ch, cls, d)
                return
        if t in CALL_TYPES and fn is not None:
            record(n, rel, cls, fn, lines, pkg)
        for ch in n.children:
            walk(ch, cls, fn)

    walk(tree.root_node, None, None)


def record(n, rel, cls, fn, lines, pkg):
    ALL_CALLS[0] += 1
    q = None
    name = None
    if LANG == 'python':
        f = n.child_by_field_name('function')
        if f.type == 'identifier':
            name = txt(f)
            form = 'free'
        elif f.type == 'attribute':
            obj, name = f.child_by_field_name('object'), txt(f.child_by_field_name('attribute'))
            if obj.type != 'identifier':
                return
            q = txt(obj)
            if q in ('self', 'cls'):
                form = 'self'
            elif q[:1].isupper():
                form = 'type'
            else:
                tgt = imports[rel].get(q)
                form = 'free' if tgt and tgt[0] == 'mod' else None
        else:
            return
    elif LANG == 'java':
        name = txt(n.child_by_field_name('name'))
        obj = n.child_by_field_name('object')
        if obj is None:
            form = 'bare'
        elif obj.type in ('this', 'super'):
            form, q = 'this', txt(obj)
        elif obj.type == 'identifier':
            q = txt(obj)
            form = 'type' if q[:1].isupper() else None
        else:
            return
    else:
        f = n.children[0]
        if f.type == 'identifier':
            name = txt(f)
            form = 'bare'
        elif f.type == 'navigation_expression' and len(f.children) == 3:
            obj, name = f.children[0], txt(f.children[2])
            if obj.type in ('this_expression', 'super_expression'):
                form, q = 'this', txt(obj)
            elif obj.type == 'identifier':
                q = txt(obj)
                form = 'type' if q[:1].isupper() else None
            else:
                return
        else:
            return
    if LANG != 'java' and form in ('free', 'bare') and name[:1].isupper():
        return  # constructor call
    calls.append(dict(recv=fn.recv, file=rel, line=n.start_point[0] + 1, form=form, q=q, name=name, cls=cls.name if cls else None,
                      fn=fn.name, pkg=pkg, src=lines[n.start_point[0]].strip()[:150]))


def index():
    by_name = collections.defaultdict(list)
    for d in defs:
        by_name[d.name].append(d)
    cls_by_name = collections.defaultdict(list)
    for c in classes:
        cls_by_name[c.name].append(c)
    return by_name, cls_by_name


def py_mod_file(dotted, rel=None, level=0):
    """Repo file for a dotted module path (relative to `rel`'s package when level > 0), else None."""
    base = dotted.replace('.', '/')
    if level:
        up = os.path.dirname(rel)
        for _ in range(level - 1):
            up = os.path.dirname(up)
        tops = [up]
        base = base if dotted else ''
    else:
        tops = sorted(os.listdir(ROOT))
    for top in tops:
        stem = f'{top}/{base}'.rstrip('/')
        for cand in (stem + '.py', stem + '/__init__.py'):
            if os.path.exists(os.path.join(ROOT, cand)):
                return cand


def py_imports(n, rel, imap):
    """alias -> ('mod', file) for a module bound by name, ('sym', file, name) for `from m import x`."""
    if n.type == 'import_statement':
        for c in n.named_children:
            if c.type == 'aliased_import':
                f = py_mod_file(txt(c.child_by_field_name('name')))
                if f:
                    imap[txt(c.child_by_field_name('alias'))] = ('mod', f)
            elif c.type == 'dotted_name' and '.' not in txt(c):
                f = py_mod_file(txt(c))
                if f:
                    imap[txt(c)] = ('mod', f)
        return
    m = n.child_by_field_name('module_name')
    raw = txt(m)
    level = len(raw) - len(raw.lstrip('.'))
    dotted = raw.lstrip('.')
    mf = py_mod_file(dotted, rel, level)
    for c in n.named_children[1:]:
        name = c.child_by_field_name('name') if c.type == 'aliased_import' else c
        if name is None or name.type != 'dotted_name':
            continue
        alias = txt(c.child_by_field_name('alias')) if c.type == 'aliased_import' else txt(name)
        sub = py_mod_file((dotted + '.' if dotted else '') + txt(name), rel, level)
        if sub:
            imap[alias] = ('mod', sub)
        elif mf:
            imap[alias] = ('sym', mf, txt(name))


def proj(rel):
    return rel.split('/')[0] if LANG == 'python' else ''


def resolve_A(call, by_name):
    """Today's algorithm: free fns for a bare call, methods then free fns for a qualified one."""
    cands = [d for d in by_name.get(call['name'], []) if proj(d.file) == proj(call['file'])]
    qualified = call['q'] is not None
    pools = ([[d for d in cands if d.cls], [d for d in cands if not d.cls]] if qualified
             else [[d for d in cands if not d.cls]])
    for pool in pools:
        same = [d for d in pool if d.pkg == call['pkg']]
        if len(same) == 1:
            return same[0]
        if len(pool) == 1:
            return pool[0]
    return None


def chain_names(cname, by_cls, pj, seen=None, near=None):
    """`cname` then its base class names, transitively; a base name shared by unrelated classes ends the walk."""
    seen = seen if seen is not None else []
    if cname in seen:
        return seen
    seen.append(cname)
    cs = sorted((c for c in by_cls.get(cname, []) if proj(c.file) == pj), key=lambda c: c.file != near)
    if len({(c.pkg, c.name) for c in cs}) != 1:
        return seen
    for c in cs:
        for b in c.bases:
            chain_names(b, by_cls, pj, seen, near)
    return seen


def member_in_chain(cname, name, by_cls, pj, skip_self=False, near=None, pkg=None):
    """Nearest definition of `name` along `cname`'s base chain; every expect/actual half of a class counts as its own members."""
    for i, cn in enumerate(chain_names(cname, by_cls, pj, near=near)):
        if i == 0 and skip_self:
            continue
        for c in sorted(by_cls.get(cn, []), key=lambda c: c.file != near):  # same source set first
            if pkg is not None and i == 0 and c.pkg != pkg:
                continue  # `Type.m()` already picked one package's `Type`; a same-named class elsewhere is not it
            hit = [d for d in defs if d.file == c.file and d.cls == c.name and d.name == name]
            if hit and proj(c.file) == pj:
                return hit[0]
    return None


def kotlin_this_call(call, by_name, by_cls):
    """Implicit/explicit `this` call: member of the receiver chain, else an extension on it.

    In a member extension the extension receiver (`recv`) shadows the dispatch receiver (`cls`).
    """
    q = call['q'] or ''
    if '@' in q:
        owners = [q.split('@')[1]]
    elif call['recv'] and q != 'super':
        owners = [call['recv']] + ([call['cls']] if call['form'] == 'bare' and call['cls'] else [])
    else:
        owners = [call['cls'] or call['recv']]
    pj = proj(call['file'])
    for owner in filter(None, owners):
        h = member_in_chain(owner, call['name'], by_cls, pj, skip_self=(q == 'super'), near=call['file'])
        if h:
            return h
        chain = chain_names(owner, by_cls, pj, near=call['file'])
        if q == 'super':
            chain = chain[1:]
        exts = [d for d in by_name.get(call['name'], []) if d.recv and not d.cls]
        for cname in chain:
            m = [d for d in exts if d.recv == cname]
            same = [d for d in m if d.pkg == call['pkg']]
            for pool in (same, m):
                if pool and len({d.file for d in pool}) == 1:
                    return pool[0]
    return None


def resolve_B(call, by_name, by_cls):
    name, q, form = call['name'], call['q'], call['form']
    if LANG == 'kotlin' and form in ('this', 'bare'):
        h = kotlin_this_call(call, by_name, by_cls)
        if h or form == 'this':
            return h
    here = [c for c in by_cls.get(call['cls'], []) if c.file == call['file']] if call['cls'] else []
    if form in ('self', 'this', 'bare') and not (LANG == 'kotlin' and form == 'bare' and not here):
        # Python 'self' and Java/Kotlin this/implicit-this: enclosing class, its bases, then outer classes.
        if form == 'bare' and LANG == 'python':
            pass
        elif here:
            c = here[0]
            while c:
                h = member_in_chain(c.name, name, by_cls, proj(c.file), skip_self=(q == 'super'), near=call['file'])
                if h:
                    return h
                outer = [x for x in by_cls.get(c.outer, []) if x.file == c.file] if c.outer else []
                c = outer[0] if outer else None
            if form != 'bare':
                return None
    if form == 'type':
        cs = [c for c in by_cls.get(q, []) if proj(c.file) == proj(call['file'])]
        fqn = imports[call['file']].get(q) if LANG != 'python' else None
        if fqn:  # an explicit import names the class: only that one, else it is external
            cs = [c for c in cs if f'{c.pkg}.{c.name}' == fqn]
        same = [c for c in cs if c.pkg == call['pkg']]
        cs = same if len(same) == 1 else cs
        if len({(c.pkg, c.name) for c in cs}) == 1:  # expect/actual halves are one symbol
            return member_in_chain(cs[0].name, name, by_cls, proj(call['file']), near=call['file'], pkg=cs[0].pkg)
        return None
    if LANG == 'python' and form == 'free':
        tgt = imports[call['file']].get(q or name)
        if q:
            f = tgt[1] if tgt and tgt[0] == 'mod' else None
            hit = [d for d in by_name.get(name, []) if not d.cls and d.file == f]
            return hit[0] if hit else None
        top = [d for d in by_name.get(name, []) if not d.cls and d.file == call['file']]
        if top:  # overloads share one name-level target
            return top[0]
        if tgt and tgt[0] == 'sym':
            hit = [d for d in by_name.get(tgt[2], []) if not d.cls and d.file == tgt[1]]
            if hit:
                return hit[0]
        return None
    if LANG == 'kotlin' and form == 'bare':
        fqn = imports[call['file']].get(name)
        top = [d for d in by_name.get(name, []) if not d.cls and not d.recv and (d.pkg == call['pkg'] or f'{d.pkg}.{d.name}' == fqn)]
        if top and len({d.file for d in top}) == 1:
            return top[0]
    return None


def norm(key):
    """Kotlin expect/actual halves of one class are one symbol: compare members without their file."""
    if LANG == 'kotlin' and '::' in key and '.' in key.split('::', 1)[1]:
        return key.split('::', 1)[1]
    return key


def load():
    for rel in files():
        collect(rel)
    return index()


def sample(by_name, by_cls):
    rnd = random.Random(SEED)
    pop = collections.defaultdict(list)
    ext_auto = collections.Counter()
    for i, c in enumerate(calls):
        c['id'] = i
        if c['form'] is None:
            continue
        if c['form'] in ('free',) and LANG == 'python':
            pass
        if not [d for d in by_name.get(c['name'], []) if proj(d.file) == proj(c['file'])]:
            ext_auto[c['form']] += 1
            continue
        pop[c['form']].append(c)
    cap = int(sys.argv[sys.argv.index('--cap') + 1]) if '--cap' in sys.argv else 10**9
    for f in pop:
        rnd.shuffle(pop[f])
        seen_pairs = collections.Counter()
        kept = []
        for c in pop[f]:
            seen_pairs[(c['q'], c['name'])] += 1
            if seen_pairs[(c['q'], c['name'])] <= cap:
                kept.append(c)
        pop[f] = kept
    return pop, ext_auto


def show(c, by_name, by_cls):
    a, b = resolve_A(c, by_name), resolve_B(c, by_name, by_cls)
    cands = [d for d in by_name[c['name']] if proj(d.file) == proj(c['file'])]
    print(f"[{c['id']}] {c['form']} {c['file']}:{c['line']} in {c['cls']}.{c['fn']}")
    print(f"    {c['src']}")
    print(f"    A={a.key if a else '-'}  B={b.key if b else '-'}")
    if len(cands) <= 5:
        print('    cands: ' + ' | '.join(f'{d.key}:{d.line}' for d in cands))
    else:
        print(f'    cands: {len(cands)} defs named {c["name"]}')


if sys.argv[1] == 'dump':
    by_name, by_cls = load()
    pop, ext = sample(by_name, by_cls)
    sites = collections.Counter(c['form'] for c in calls if c['form'])
    print(f'# {LANG}: {ALL_CALLS[0]} call nodes inside function bodies, {len(calls)} recorded, in-scope by form {dict(sites)}; auto-external (no same-named def): {dict(ext)}; name-matched: { {k: len(v) for k, v in pop.items()} }')
    per = int(sys.argv[sys.argv.index('--per') + 1]) if '--per' in sys.argv else 24
    for form in QUOTA:
        print(f'\n## {form}')
        for c in pop[form][:per]:
            show(c, by_name, by_cls)
elif sys.argv[1] == 'score':
    by_name, by_cls = load()
    pop, ext = sample(by_name, by_cls)
    verdicts = {}
    for ln in open(sys.argv[4]):
        ln = ln.split('#')[0].strip()
        if ln:
            i, v = ln.split(None, 1)
            verdicts[int(i)] = v.strip()
    byid = {c['id']: c for c in calls}
    out = {}
    frozen = {}
    for form, quota in QUOTA.items():
        rows = []
        for c in pop[form]:
            if c['id'] not in verdicts:
                continue
            v = verdicts[c['id']]
            a, b = resolve_A(c, by_name), resolve_B(c, by_name, by_cls)
            truth = (b.key if b else 'ext') if v == 'ok' else v
            if '--freeze' in sys.argv:  # rewrite `ok` as the explicit target so the file no longer depends on resolver B
                frozen[c['id']] = truth
            rows.append((c, truth, a.key if a else 'ext', b.key if b else 'ext'))
        inrepo = [r for r in rows if r[1] != 'ext'][:None if '--all' in sys.argv else quota]
        extr = [r for r in rows if r[1] == 'ext']
        out[form] = (inrepo, extr, len(rows))
    if '--freeze' in sys.argv:
        for ln in open(sys.argv[4]):
            head = ln.split('#')[0].strip()
            if not head:
                print(ln.rstrip())
                continue
            i = int(head.split()[0])
            note = ln.split('#', 1)[1].strip() if '#' in ln else ''
            print(f"{i} {frozen.get(i, head.split(None, 1)[1])}" + (f"  # {note}" if note else ''))
        sys.exit(0)
    if '--table' in sys.argv:
        print('| # | form | site | call | resolver B | truth | B | A |\n|---|---|---|---|---|---|---|---|')
        for form, (inrepo, extr, _) in out.items():
            for r in inrepo + extr:
                c = r[0]
                tick = lambda x: 'ok' if norm(x) == norm(r[1]) else ('wrong' if x != 'ext' else 'missed')
                esc = lambda x: x.replace('|', '\\|').replace('`', "'")
                print(f"| {c['id']} | {form} | {c['file'].split('/', 1)[-1]}:{c['line']} | `{esc(c['src'][:70])}` | {r[3].split('::')[-1]} | {r[1].split('::')[-1]} | {tick(r[3])} | {tick(r[2])} |")
        sys.exit(0)
    tot = collections.Counter()
    for form, (inrepo, extr, nrows) in out.items():
        a = sum(norm(r[2]) == norm(r[1]) for r in inrepo)
        b = sum(norm(r[3]) == norm(r[1]) for r in inrepo)
        wrongB = sum(r[3] != 'ext' and norm(r[3]) != norm(r[1]) for r in inrepo)
        wrongA = sum(r[2] != 'ext' and norm(r[2]) != norm(r[1]) for r in inrepo)
        extB = sum(r[3] != 'ext' for r in extr)
        extA = sum(r[2] != 'ext' for r in extr)
        print(f'{form}: in-repo n={len(inrepo)} (judged {nrows}, ext among them {len(extr)}) A correct {a} wrong {wrongA} | B correct {b} wrong {wrongB} | name-matched externals wrongly resolved A {extA} B {extB}')
        tot.update(n=len(inrepo), A=a, B=b, wA=wrongA, wB=wrongB)
    print(f'TOTAL n={tot["n"]} A={tot["A"]} ({100*tot["A"]/max(tot["n"],1):.0f}%) B={tot["B"]} ({100*tot["B"]/max(tot["n"],1):.0f}%) wrongA={tot["wA"]} wrongB={tot["wB"]}')
