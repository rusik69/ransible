#!/usr/bin/env python3
"""Freeze the normalised full stdout of real ansible-playbook for tests/fixtures/flow/NAME.yml.
Optional NAME.ini (inventory, default inv_local.ini) and NAME.args (extra flags).
Usage: tests/tools/freeze_flow.py NAME [NAME ...]"""
import os, re, subprocess, sys

root = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
d = os.path.join(root, 'tests', 'fixtures', 'flow')


def norm(t):
    out, skip = [], False
    for l in t.split('\n'):
        if l.startswith(('[ERROR]', '[WARNING]', '[DEPRECATION')):
            skip = True
            continue
        if skip:
            if l.strip() == '':
                skip = False
            continue
        if not l.strip() or re.match(r'^\s*\d+\s{2,}\S', l) or re.match(r'^\s+\^ column', l):
            continue
        l = re.sub(r'"(start|end|delta)": "[^"]*"', r'"\1": "X"', l)
        l = re.sub(r'\d{4}-\d\d-\d\d \d\d:\d\d:\d\d\.\d+', 'TS', l)
        out.append(l)
    return '\n'.join(out) + '\n'


for n in sys.argv[1:]:
    ini = os.path.join(d, n + '.ini')
    if not os.path.exists(ini):
        ini = os.path.join(root, 'tests', 'fixtures', 'compat', 'inv_local.ini')
    af = os.path.join(d, n + '.args')
    extra = open(af).read().split() if os.path.exists(af) else []
    r = subprocess.run(['ansible-playbook', '-i', ini, os.path.join(d, n + '.yml')] + extra,
                       capture_output=True, text=True, env=dict(os.environ, ANSIBLE_NOCOLOR='1'), cwd=root)
    open(os.path.join(d, n + '.expected'), 'w').write(norm(r.stdout + r.stderr))
    print('froze', n)
