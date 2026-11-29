#!/usr/bin/env python3
"""Quick differential run: ansible-playbook vs ransible on one playbook, normalised stdout diff.
Usage: tests/tools/cmp.py [-i inv] PLAYBOOK [extra args...]   (RANSIBLE=/path/to/binary)"""
import difflib, os, re, subprocess, sys

args = sys.argv[1:]
inv = []
if args and args[0] == '-i':
    inv, args = ['-i', args[1]], args[2:]
rs = os.environ.get('RANSIBLE', 'target/debug/ransible')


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
    return out


a = subprocess.run(['ansible-playbook'] + inv + args, capture_output=True, text=True,
                   env=dict(os.environ, ANSIBLE_NOCOLOR='1'))
r = subprocess.run([rs, 'playbook'] + inv + args, capture_output=True, text=True,
                   env=dict(os.environ, NO_COLOR='1'), stdin=subprocess.DEVNULL, timeout=300)
d = list(difflib.unified_diff(norm(a.stdout + a.stderr), norm(r.stdout + r.stderr), 'ansible', 'ransible', lineterm='', n=1))
print('\n'.join(d[:int(os.environ.get('LINES', '60'))]) if d else 'SAME')
