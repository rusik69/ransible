#!/usr/bin/env python3
"""Check-mode differential audit: run each case through real ansible-playbook and
ransible with `--check`, then diff the observable result shape.

For every case in tests/tools/checkaudit.cases the harness generates a one-task
playbook that registers the module result and prints `changed`, `skipped` and the
sorted non-noise key set via debug. Both engines run it in check mode; any
difference in changed/skipped or key set is a parity finding. Nothing on the
target should actually change (that is what check mode promises); the harness
verifies the cheap part for the tmp paths it owns — side-effect probes belong in
the e2e suite.

Inherently engine- or environment-specific shape drift is whitelisted in
tests/tools/checkaudit.baseline (one `module key` per line, with a reason
comment).

Usage: tests/tools/checkaudit.py              # full audit, exit 1 on drift
       tests/tools/checkaudit.py file copy    # audit only the named modules
"""
import os
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
INV = os.path.join(ROOT, 'tests/fixtures/compat/inv_local.ini')
CASES = os.path.join(ROOT, 'tests/tools/checkaudit.cases')
BASELINE = os.path.join(ROOT, 'tests/tools/checkaudit.baseline')

NOISE = {'ansible_facts', 'warnings', 'invocation', 'ansible_parsed', 'deprecations'}


def load_cases():
    """Parse checkaudit.cases: `module<TAB>yaml-args` per line (# comments, blank ok)."""
    cases = []
    with open(CASES) as f:
        for line in f:
            line = line.rstrip('\n')
            if not line.strip() or line.lstrip().startswith('#'):
                continue
            mod, args = line.split('\t', 1)
            cases.append((mod.strip(), args))
    return cases


def load_baseline():
    base = set()
    if not os.path.exists(BASELINE):
        return base
    with open(BASELINE) as f:
        for line in f:
            line = line.split('#', 1)[0].strip()
            if line:
                base.add(tuple(line.split()))
    return base


def play(module, args):
    """One-task playbook: run module in check mode, print its observable shape."""
    return (
        '- hosts: localhost\n'
        '  gather_facts: false\n'
        '  tasks:\n'
        f'    - {module}: {args}\n'
        '      register: r\n'
        '      ignore_errors: true\n'
        '    - debug:\n'
        # the join separator is a single-quoted YAML scalar so the double-quoted
        # msg stays parseable (an unescaped `"` inside would break the scalar)
        "        msg: \"SHAPE={{ r.changed }}|{{ r.skipped | default(false) }}|"
        "{{ r.keys() | sort | list | difference("
        "['ansible_facts','warnings','invocation','ansible_parsed','deprecations'])"
        " | join(',') }}\"\n"
    )


def run(engine, pb):
    if engine == 'ansible':
        cmd = ['ansible-playbook', '-i', INV, pb, '--check']
        env = dict(os.environ, ANSIBLE_NOCOLOR='1')
    else:
        rs = os.environ.get('RANSIBLE', os.path.join(ROOT, 'target/debug/ransible'))
        cmd = [rs, 'playbook', '-i', INV, pb, '--check']
        env = dict(os.environ, NO_COLOR='1')
    p = subprocess.run(cmd, capture_output=True, text=True, env=env,
                       stdin=subprocess.DEVNULL, timeout=120)
    return p.stdout + p.stderr


def shape_from(out):
    """Extract the `changed|skipped|keys` tuple from the debug msg line."""
    for line in out.splitlines():
        line = line.strip()
        if not line.startswith('"msg": "SHAPE='):
            continue
        body = line[len('"msg": "SHAPE='):]
        if body.endswith('"'):
            body = body[:-1]
        changed, skipped, keys = body.split('|', 2)
        return (changed, skipped,
                set(k for k in keys.split(',') if k and k not in NOISE))
    return None


def main():
    only = set(sys.argv[1:])
    cases = [(m, a) for m, a in load_cases() if not only or m in only]
    base = load_baseline()
    tmp = os.path.join(ROOT, 'tests/tools/.checkaudit.yml')
    findings = []
    for module, args in cases:
        with open(tmp, 'w') as f:
            f.write(play(module, args))
        try:
            a = shape_from(run('ansible', tmp))
            r = shape_from(run('ransible', tmp))
        except subprocess.TimeoutExpired:
            findings.append((module, 'TIMEOUT', '-', '-'))
            continue
        if a is None or r is None:
            findings.append((module, 'NO-OUTPUT', f'ansible={a} ransible={r}'))
            continue
        if a[0] != r[0]:
            findings.append((module, 'changed', f'ansible={a[0]} ransible={r[0]}'))
        if a[1] != r[1]:
            findings.append((module, 'skipped', f'ansible={a[1]} ransible={r[1]}'))
        for k in sorted(a[2] - r[2]):
            if (module, k) not in base:
                findings.append((module, k, 'ansible-only'))
        for k in sorted(r[2] - a[2]):
            if (module, k) not in base:
                findings.append((module, k, 'ransible-only'))
    os.path.exists(tmp) and os.remove(tmp)
    if findings:
        print('check-mode drift (module what detail):')
        for finding in findings:
            print('  ' + ' '.join(str(x) for x in finding))
        print(f'{len(findings)} finding(s); whitelist in checkaudit.baseline or fix.')
        return 1
    print(f'check-mode audit clean: {len(cases)} cases, shapes identical.')
    return 0


if __name__ == '__main__':
    sys.exit(main())
