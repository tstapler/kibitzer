#!/usr/bin/env python3
"""extract.py FINDINGS.jsonl OUT.jsonl : attach each finding's comment, source and called local helpers."""
import json, os, re, sys

def mask(src):
    """Same length as src, with comment and string contents blanked, for brace matching."""
    pat = re.compile(r'//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\\n])*"|`[^`]*`|\'(?:\\.|[^\'\\\n])+\'', re.S)
    return pat.sub(lambda m: re.sub(r'[^\n]', ' ', m[0]), src)

def block(lines, masked, at):
    """(start, end) 0-based inclusive line span of the func at `at`, with the comment above it."""
    start = at
    while start and lines[start - 1].strip().startswith(('//', '/*', '*')):
        start -= 1
    depth, seen = 0, False
    for i in range(at, len(lines)):
        for c in masked[i]:
            if c == '{':
                depth, seen = depth + 1, True
            elif c == '}':
                depth -= 1
        if seen and depth <= 0:
            return start, i
    return start, len(lines) - 1

def load(path):
    src = open(path, errors='replace').read()
    return src.split('\n'), mask(src).split('\n')

def cut(lines, a, b):
    out = lines[a:b + 1]
    if len(out) > 120:
        out = out[:100] + [f'// ... {len(out) - 110} lines omitted ...'] + out[-10:]
    return '\n'.join(out)

rows = [json.loads(l) for l in open(sys.argv[1])]
for r in rows:
    path = os.path.join(r['dir'], r['file'])
    lines, masked = load(path)
    at = r['line'] - 1
    while at and not lines[at].startswith('func '):
        at -= 1
    a, b = block(lines, masked, at)
    r['code'] = cut(lines, a, b)
    r['build_tags'] = [l for l in lines[:15] if l.startswith(('//go:build', '// +build'))]
    body = '\n'.join(masked[at:b + 1])
    body = body[body.find('{') + 1:]
    names = []
    for n in re.findall(r'(?<![\w.])([A-Za-z_]\w*)\s*\(', body):
        if n not in names and n not in ('func', 'if', 'for', 'switch', 'return', 'len', 'make', 'panic', 'append'):
            names.append(n)
    helpers = []
    folder = os.path.dirname(path)
    siblings = sorted(f for f in os.listdir(folder) if f.endswith('.go') and os.path.isfile(os.path.join(folder, f))
                      and not os.path.islink(os.path.join(folder, f)))
    for n in names:
        if len(helpers) == 3:
            break
        for f in siblings:
            hl, hm = load(os.path.join(folder, f))
            hit = next((i for i, l in enumerate(hm) if re.match(rf'func {n}\s*[\[(]', l)), None)
            if hit is not None:
                helpers.append({'file': os.path.join(os.path.dirname(r['file']), f), 'code': cut(hl, *block(hl, hm, hit))})
                break
    r['helpers'] = helpers
open(sys.argv[2], 'w').writelines(json.dumps(r) + '\n' for r in rows)
print(len(rows))
