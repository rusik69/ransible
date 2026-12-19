#!/usr/bin/env python3
"""Idempotence differential audit: run each case twice through real
ansible-playbook and ransible on the local connection, then compare the second
run's observable result — a second identical run must report `changed: false` on
both engines with the same result shape.

For every case in tests/tools/idemaudit.cases the harness generates a two-task
playbook (run, register, print shape) and executes it twice; between engines the
harness resets the fixture paths it owns. Divergence in the second run's
`changed`/key set is either an idempotence bug or a result-shape drift; both are
findings. Distro-specific modules belong in the e2e suite instead.

Inherently engine- or environment-specific shape drift is whitelisted in
tests/tools/idemaudit.baseline (one `module key` per line, with a reason
comment).

Usage: tests/tools/idemaudit.py             # full audit, exit 1 on drift
       tests/tools/idemaudit.py file copy   # audit only the named modules
"""
import os
import shutil
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
INV = os.path.join(ROOT, 'tests/fixtures/compat/inv_local.ini')
CASES = os.path.join(ROOT, 'tests/tools/idemaudit.cases')
BASELINE = os.path.join(ROOT, 'tests/tools/idemaudit.baseline')
WORK = '/tmp/ransible-idemaudit'

NOISE = {'ansible_facts', 'warnings', 'invocation', 'ansible_parsed', 'deprecations'}


def load_cases():
    """Parse idemaudit.cases: `module<TAB>yaml-args` per line (# comments, blank ok)."""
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


def reset_workdir():
    shutil.rmtree(WORK, ignore_errors=True)
    os.makedirs(WORK, exist_ok=True)


def play(module, args):
    """One-task playbook: run module, print its observable result shape."""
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
        "        msg: \"IDEM={{ r.changed }}|{{ r.failed | default(false) }}|"
        "{{ r.keys() | sort | list | difference("
        "['ansible_facts','warnings','invocation','ansible_parsed','deprecations'])"
        " | join(',') }}\"\n"
    )


def run(engine, pb):
    if engine == 'ansible':
        cmd = ['ansible-playbook', '-i', INV, pb]
        env = dict(os.environ, ANSIBLE_NOCOLOR='1')
    else:
        rs = os.environ.get('RANSIBLE', os.path.join(ROOT, 'target/debug/ransible'))
        cmd = [rs, 'playbook', '-i', INV, pb]
        env = dict(os.environ, NO_COLOR='1')
    p = subprocess.run(cmd, capture_output=True, text=True, env=env,
                       stdin=subprocess.DEVNULL, timeout=120)
    return p.stdout + p.stderr


def shape_from(out):
    """Extract the `changed|failed|keys` tuple from the debug msg line."""
    for line in out.splitlines():
        line = line.strip()
        if not line.startswith('"msg": "IDEM='):
            continue
        body = line[len('"msg": "IDEM='):]
        if body.endswith('"'):
            body = body[:-1]
        changed, failed, keys = body.split('|', 2)
        return (changed, failed,
                set(k for k in keys.split(',') if k and k not in NOISE))
    return None


def main():
    only = set(sys.argv[1:])
    cases = [(m, a) for m, a in load_cases() if not only or m in only]
    base = load_baseline()
    tmp = os.path.join(ROOT, 'tests/tools/.idemaudit.yml')
    findings = []
    for module, args in cases:
        reset_workdir()
        with open(tmp, 'w') as f:
            f.write(play(module, args))
        try:
            shapes = {}
            for eng in ('ansible', 'ransible'):
                reset_workdir()
                run(eng, tmp)  # first run: creates the state
                shapes[eng] = shape_from(run(eng, tmp))  # second run: must be a no-op
        except subprocess.TimeoutExpired:
            findings.append((module, 'TIMEOUT', '-', '-'))
            continue
        a, r = shapes['ansible'], shapes['ransible']
        if a is None or r is None:
            findings.append((module, 'NO-OUTPUT', f'ansible={a} ransible={r}'))
            continue
        if a[0] != r[0]:
            findings.append((module, 'changed2', f'ansible={a[0]} ransible={r[0]}'))
        if a[0] == 'True':
            findings.append((module, 'not-idempotent', f'ansible changed2={a[0]}'))
        if a[0] != r[0] or a[1] != r[1]:
            findings.append((module, 'failed2', f'ansible={a[1]} ransible={r[1]}'))
        for k in sorted(a[2] - r[2]):
            if (module, k) not in base:
                findings.append((module, k, 'ansible-only'))
        for k in sorted(r[2] - a[2]):
            if (module, k) not in base:
                findings.append((module, k, 'ransible-only'))
    shutil.rmtree(WORK, ignore_errors=True)
    os.path.exists(tmp) and os.remove(tmp)
    if findings:
        print('idempotence drift (module what detail):')
        for finding in findings:
            print('  ' + ' '.join(str(x) for x in finding))
        print(f'{len(findings)} finding(s); whitelist in idemaudit.baseline or fix.')
        return 1
    print(f'idempotence audit clean: {len(cases)} cases, second runs identical.')
    return 0


if __name__ == '__main__':
    sys.exit(main())
