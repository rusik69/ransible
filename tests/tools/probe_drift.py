#!/usr/bin/env python3
"""Re-run every probe fixture through the *local* ansible-playbook and report drift against the
committed `.expected` files (the comparison the integration test does: result lines only).
Use in CI on Linux to catch fixtures that were frozen on another platform and are not portable.
Usage: tests/tools/probe_drift.py [name ...]"""
import os, subprocess, sys, tempfile, shutil

# Probe expectations are frozen with the usual 022 umask; keep non-interactive
# CI runners (often 002) deterministic.
os.umask(0o022)

root = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
probe = os.path.join(root, 'tests', 'fixtures', 'probe')
inv = os.path.join(root, 'tests', 'fixtures', 'compat', 'inv_local.ini')


def pick(text):
    # `ansible_parsed` appears in module results only with some ansible-core builds: ignore it
    text = text.replace("'ansible_parsed', ", "").replace('\\"ansible_parsed\\", ', "")
    return [l.strip() for l in text.split('\n') if l.strip().startswith('"') and 'fatal' not in l]


names = sys.argv[1:] or sorted(f[:-4] for f in os.listdir(probe) if f.endswith('.yml'))
bad = 0
for n in names:
    args = []
    af = os.path.join(probe, n + '.args')
    if os.path.exists(af):
        args = open(af).read().split()
    env = dict(os.environ, ANSIBLE_NOCOLOR='1')
    out = subprocess.run(['ansible-playbook', '-i', inv, os.path.join(probe, n + '.yml')] + args,
                         capture_output=True, text=True, env=env, cwd=root)
    want = pick(open(os.path.join(probe, n + '.expected')).read())
    got = pick(out.stdout + out.stderr)
    if want != got:
        bad += 1
        print(f'DRIFT {n}: {len(want)} vs {len(got)} lines')
        if not got:
            print('  output tail:', (out.stdout + out.stderr)[-600:].replace('\n', ' | '))
        for a, b in zip(want, got):
            if a != b:
                print('  frozen:', a[:200])
                print('  local :', b[:200])
                break
    else:
        print(f'ok    {n}')
sys.exit(1 if bad else 0)
