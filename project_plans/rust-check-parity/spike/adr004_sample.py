"""ADR-004 spike (Story 6.1): name-only Rust call resolution scored against rust-analyzer's SCIP.

Run next to `scip_pb2.py` (protoc --python_out) with `rg.scip` from `rust-analyzer scip .`:
    uv run --with protobuf python -I adr004_sample.py <ripgrep-checkout> rg.scip
`-I` drops the current directory from sys.path, so scip_pb2 is added explicitly.
"""
import collections, random, re, sys

sys.path.append('.')
import scip_pb2 as pb

root, scip_path = sys.argv[1], sys.argv[2]
idx = pb.Index()
idx.ParseFromString(open(scip_path, 'rb').read())


FREE = 'free fn'


def rng(r):
    r = list(r)
    return (r[0], r[1], r[0], r[2]) if len(r) == 3 else tuple(r)


def is_fn(s):
    return s.endswith('().') and not s.startswith('local ')


def descriptor(sym):
    return sym.split(' ', 4)[-1]


def fn_name(sym):
    return re.search(r'([A-Za-z_]\w*)`?(\([^)]*\))\.$', sym).group(1)


def self_type(sym):
    """Type a method hangs off: the impl's Self type, or the trait for trait items."""
    d = descriptor(sym)
    m = re.search(r'impl#\[`?(?:&(?:\'\w+ )?(?:mut )?)?([A-Za-z_]\w*)', d)
    if m:
        return m.group(1)
    m = re.search(r'([A-Za-z_]\w*)#[^/#]*\(\S*\)\.$', d)
    return m.group(1) if m else None


def crate(path):
    p = path.split('/')
    return '/'.join(p[:2]) if p[0] == 'crates' else '.'


defs, enclosing = {}, collections.defaultdict(list)
for d in idx.documents:
    for o in d.occurrences:
        if o.symbol_roles & 1 and is_fn(o.symbol):
            defs.setdefault(o.symbol, d.relative_path)
            if o.enclosing_range:
                enclosing[d.relative_path].append((rng(o.enclosing_range), o.symbol))

free, methods, typed = (collections.defaultdict(list) for _ in range(3))
for sym, path in defs.items():
    entry = (crate(path), sym)
    if '#' in descriptor(sym):
        methods[fn_name(sym)].append(entry)
        typed[(self_type(sym), fn_name(sym))].append(entry)
    else:
        free[fn_name(sym)].append(entry)


def pick(candidates, caller_crate):
    """arch_model.rs `resolve_in`: unique in-crate match, else unique global, else unresolved."""
    same = [c for c in candidates if c[0] == caller_crate]
    if len(same) == 1:
        return same[0][1]
    return candidates[0][1] if len(candidates) == 1 else None


src, calls = {}, []
for d in idx.documents:
    lines = src.setdefault(d.relative_path, open(f'{root}/{d.relative_path}', 'rb').read().split(b'\n'))
    for o in d.occurrences:
        if o.symbol_roles & 1 or not is_fn(o.symbol):
            continue
        line, col, _, end = rng(o.range)
        pre = lines[line][:col].decode('utf8', 'replace')
        post = lines[line][end:].decode('utf8', 'replace')
        # Call sites only: drops `use` paths, doc links and fn-as-value mentions.
        if not re.match(r'\s*(::<.*>)?\s*\(', post):
            continue
        qualifier = re.search(r'([A-Za-z_]\w*)(?:::<[^()]*>)?::$', pre)
        if re.search(r'\bself\.$', pre):
            form = 'self.method'
        elif qualifier and qualifier.group(1)[0].isupper():
            form = 'Type::method'
        elif pre.endswith('.'):
            continue  # other receivers are outside ADR-004's three forms
        else:
            form = FREE
        spans = [(r, s) for r, s in enclosing[d.relative_path]
                 if (r[0], r[1]) <= (line, col) <= (r[2], r[3])]
        caller = min(spans, key=lambda x: (x[0][2] - x[0][0], x[0][3] - x[0][1]))[1] if spans else None
        name, cc = lines[line][col:end].decode(), crate(d.relative_path)

        # A: what arch_model does today (bare name; qualified tries methods first).
        today = pick(methods.get(name, []), cc) if form != FREE or pre.endswith('::') else None
        today = today or pick(free.get(name, []), cc)
        # B: a Rust-aware extractor that uses the syntax these three forms carry.
        if form == FREE:
            typed_guess = pick(free.get(name, []), cc)
        else:
            ty = qualifier.group(1) if form == 'Type::method' else None
            if ty in (None, 'Self'):
                ty = self_type(caller) if caller and '#' in descriptor(caller) else None
            typed_guess = pick(typed.get((ty, name), []), cc)

        truth = o.symbol if o.symbol in defs else None
        calls.append(dict(where=f'{d.relative_path}:{line + 1}', form=form, truth=truth,
                          a=today, b=typed_guess, text=lines[line].decode('utf8', 'replace').strip()))


def verdict(c, key):
    if c[key] == c['truth']:
        return 'correct'
    return 'unresolved' if c[key] is None else 'wrong'


def rate(rows, key):
    n = collections.Counter(verdict(c, key) for c in rows)
    return f"{n['correct']}/{len(rows)} = {100 * n['correct'] / len(rows):.0f}% (unresolved {n['unresolved']}, wrong {n['wrong']})"


forms = [(FREE, 17), ('Type::method', 17), ('self.method', 16)]
# "correct" on an external callee means leaving it unresolved.
for label, population in [('in-repo callee', [c for c in calls if c['truth']]), ('every call site', calls)]:
    random.seed(200)
    sample = []
    for form, quota in forms:
        sample += random.sample([c for c in population if c['form'] == form], quota)
    print(f'\n== {label}: population {len(population)}, sample {len(sample)}')
    for key, title in [('a', 'today (arch_model)'), ('b', 'type-aware')]:
        print(f'  {title:20} sample     {rate(sample, key)}')
        print(f'  {title:20} population {rate(population, key)}')
        for form, _ in forms:
            print(f'      {form:14} {rate([c for c in population if c["form"] == form], key)}')
    if '--dump' in sys.argv and label == 'in-repo callee':
        for i, c in enumerate(sample, 1):
            print(f"{i:2} {c['form']:12} A={verdict(c, 'a'):10} B={verdict(c, 'b'):10} {c['where']}\n     {c['text'][:110]}\n     -> {c['truth'].split(' ', 4)[-1]}")
