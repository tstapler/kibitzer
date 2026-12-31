#!/usr/bin/env python3
"""build_sample.py EXTRACTED.jsonl OUT.md : blind sample, with no tag, group or label."""
import json, os, re, sys

def file_context(r):
    lines = open(os.path.join(r['dir'], r['file']), errors='replace').read().split('\n')
    if len(lines) <= 45:
        return 'whole file', '\n'.join(lines)
    end = next((i for i, l in enumerate(lines) if l.startswith('package ')), 0)
    head = [l for l in lines[:end] if l.strip() and not re.search(r'(?i)copyright|licen[sc]e|SPDX|warrant|permission|apache', l)]
    return 'file header', '\n'.join(head[:15] + lines[end:end + 1])

out = ['# Sample', '', 'Read `LABELING.md` first.', '']
for r in map(json.loads, open(sys.argv[1])):
    url = f"https://github.com/{r['repo']}/blob/{r['sha']}/{r['file']}#L{r['line']}"
    kind, ctx = file_context(r)
    out += [f"## {r['id']}  {r['repo']}  {r['file']}:{r['line']}  {r['func']}", '', url, '']
    if kind == 'whole file':
        out += ['Whole file:', '', '````go', ctx.rstrip(), '````', '']
    else:
        out += ['File header:', '', '````go', ctx, '````', '', 'Function:', '', '````go', r['code'], '````', '']
    for h in r['helpers']:
        out += [f"Called helper in `{h['file']}`:", '', '````go', h['code'], '````', '']
open(sys.argv[2], 'w').write('\n'.join(out))
