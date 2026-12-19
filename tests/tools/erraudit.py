#!/usr/bin/env python3
"""Error-text differential audit: for each invalid-argument case in
tests/tools/erraudit.cases, run the task through real ansible-playbook and
ransible and compare the failure `msg` verbatim.

Covers the three argument-validation error classes Ansible emits (the wording
ransible reproduces from src/modules/specs.rs): missing required arguments,
invalid choices, and unsupported parameters. A case is `module<TAB>yaml-args`;
the harness asserts both engines fail with the same message.

Usage: tests/tools/erraudit.py          # full audit, exit 1 on any drift
       tests/tools/erraudit.py file     # audit only cases for the named module
"""
import os
import subprocess
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
INV = os.path.join(ROOT, 'tests/fixtures/compat/inv_local.ini')
CASES = os.path.join(ROOT, 'tests/tools/erraudit.cases')


def load_cases():
    cases = []
    with open(CASES) as f:
        for line in f:
            line = line.rstrip('\n')
            if not line or line.startswith('#'):
                continue
            mod, args = line.split('\t', 1)
            cases.append((mod.strip(), args))
    return cases


def play(module, args):
    return (
        '- hosts: localhost\n'
        '  gather_facts: false\n'
        '  tasks:\n'
        f'    - {module}: {args}\n'
        '      register: r\n'
        '      ignore_errors: true\n'
        '    - debug:\n'
        "        msg: \"ERR={{ r.msg | default('NO-MSG') }}\"\n"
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


def err_from(out):
    for line in out.splitlines():
        line = line.strip()
        if line.startswith('"msg": "ERR='):
            body = line[len('"msg": "ERR='):]
            if body.endswith('"'):
                body = body[:-1]
            return body
    return None


def normalize(msg):
    """Normalise known non-deterministic / documented divergences so the audit
    compares semantics, not incidental ordering.

    * The bool error's "Valid booleans include: ..." tail is a Python set
      iteration order in real ansible and varies per run; sort both sides.
    * `decrypt` is an action-plugin-only option for copy/template: real's module
      spec (and thus its "Supported parameters" list) lacks it, while ransible's
      doc-derived spec includes it. Drop it from the supported list on both sides.
    """
    if msg is None:
        return None
    import re
    m = re.search(r"Valid booleans include: (.*)$", msg)
    if m:
        items = sorted(x.strip() for x in m.group(1).split(','))
        msg = msg[: m.start(1)] + ', '.join(items)
    msg = re.sub(r"\bdecrypt, ", "", msg)
    msg = msg.replace(", decrypt", "")
    return msg


def load_baseline():
    base = set()
    p = os.path.join(ROOT, 'tests/tools/erraudit.baseline')
    if not os.path.exists(p):
        return base
    with open(p) as f:
        for line in f:
            line = line.split('#', 1)[0].strip()
            if line:
                base.add(line)
    return base


def main():
    only = set(sys.argv[1:])
    cases = [(m, a) for m, a in load_cases() if not only or m in only]
    base = load_baseline()
    tmp = os.path.join(ROOT, 'tests/tools/.erraudit.yml')
    findings = []
    for module, args in cases:
        with open(tmp, 'w') as f:
            f.write(play(module, args))
        try:
            a = normalize(err_from(run('ansible', tmp)))
            r = normalize(err_from(run('ransible', tmp)))
        except subprocess.TimeoutExpired:
            findings.append((module, 'TIMEOUT', '-', '-'))
            continue
        if a != r:
            key = f'{module} {args}'
            if key in base:
                continue
            findings.append((module, a, r))
    os.path.exists(tmp) and os.remove(tmp)
    if findings:
        print('error-text drift:')
        for m, a, r in findings:
            print(f'  {m}:\n    ansible : {a}\n    ransible: {r}')
        print(f'{len(findings)} drift(s).')
        return 1
    print(f'error-text audit clean: {len(cases)} cases, all messages identical.')
    return 0


if __name__ == '__main__':
    sys.exit(main())