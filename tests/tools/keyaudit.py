#!/usr/bin/env python3
"""Return-key differential audit: run each module through real ansible-playbook and
ransible on the local connection, then diff the sorted result-key sets.

For every module in tests/tools/keyaudit.cases the harness generates a one-task
playbook that registers the module result and prints its key set via debug. Both
engines run it; any key present in one engine and absent in the other is a parity
finding. Keys that are inherently engine- or environment-specific are whitelisted
in tests/tools/keyaudit.baseline (one `module key` per line, with a reason comment).

Usage: tests/tools/keyaudit.py            # full audit, exit 1 on unwhitelisted drift
       tests/tools/keyaudit.py stat copy  # audit only the named modules
"""
import os
import shutil
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
INV = os.path.join(ROOT, 'tests/fixtures/compat/inv_local.ini')
CASES = os.path.join(ROOT, 'tests/tools/keyaudit.cases')
BASELINE = os.path.join(ROOT, 'tests/tools/keyaudit.baseline')

# Keys the executor/callback layer adds or strips regardless of module; they are
# not module return keys and are never compared.
NOISE = {'ansible_facts', 'warnings', 'invocation', 'ansible_parsed', 'deprecations'}

# Paths created by stateful cases in keyaudit.cases. Both engines must see the
# same initial state (otherwise the engine that runs second sees an existing
# destination and reports different return keys).
STATE_PATHS = (
    '/tmp/ransible-keyaudit',
    '/tmp/ransible-keyaudit-copy',
    '/tmp/ransible-keyaudit-line',
    '/tmp/ransible-keyaudit-block',
    '/tmp/ransible-keyaudit-crypttab',
)


def reset_state():
    for path in STATE_PATHS:
        if os.path.isdir(path) and not os.path.islink(path):
            shutil.rmtree(path)
        elif os.path.lexists(path):
            os.unlink(path)


def load_cases():
    """Parse keyaudit.cases: `module<TAB>yaml-args` per line (# comments, blank ok)."""
    cases = []
    with open(CASES) as f:
        for line in f:
            line = line.rstrip('\n')
            if not line or line.startswith('#'):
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
    """One-task playbook: run module, print its sorted key set (noise filtered)."""
    return (
        '- hosts: localhost\n'
        '  gather_facts: false\n'
        '  tasks:\n'
        f'    - {module}: {args}\n'
        '      register: r\n'
        '    - debug:\n'
        # the join separator is a single-quoted YAML scalar so the double-quoted
        # msg stays parseable (an unescaped `"` inside would break the scalar)
        "        msg: \"KEYS={{ r.keys() | sort | list | difference("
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


def keys_from(out):
    """Extract the comma-joined key list from the debug msg line."""
    for line in out.splitlines():
        line = line.strip()
        if not line.startswith('"msg": "KEYS='):
            continue
        body = line[len('"msg": "KEYS='):]
        if body.endswith('"'):
            body = body[:-1]
        return set(k for k in body.split(',') if k and k not in NOISE)
    return None


def main():
    only = set(sys.argv[1:])
    cases = [(m, a) for m, a in load_cases() if not only or m in only]
    base = load_baseline()
    tmp = os.path.join(ROOT, 'tests/tools/.keyaudit.yml')
    findings = []
    for module, args in cases:
        with open(tmp, 'w') as f:
            f.write(play(module, args))
        try:
            reset_state()
            a = keys_from(run('ansible', tmp))
            reset_state()
            r = keys_from(run('ransible', tmp))
        except subprocess.TimeoutExpired:
            findings.append((module, 'TIMEOUT', '-'))
            continue
        if a is None or r is None:
            findings.append((module, 'NO-OUTPUT', f'ansible={a} ransible={r}'))
            continue
        only_ansible = a - r
        only_ransible = r - a
        for k in sorted(only_ansible):
            if (module, k) not in base:
                findings.append((module, k, 'ansible-only'))
        for k in sorted(only_ransible):
            if (module, k) not in base:
                findings.append((module, k, 'ransible-only'))
    os.path.exists(tmp) and os.remove(tmp)
    if findings:
        print('return-key drift (module key side):')
        for m, k, side in findings:
            print(f'  {m} {k} {side}')
        print(f'{len(findings)} finding(s); whitelist in keyaudit.baseline or fix.')
        return 1
    print(f'return-key audit clean: {len(cases)} modules, no unwhitelisted drift.')
    return 0


if __name__ == '__main__':
    sys.exit(main())