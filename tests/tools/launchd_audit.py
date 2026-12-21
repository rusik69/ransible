#!/usr/bin/env python3
"""Differential audit for community.general.launchd with fake launchctl/plutil.

Runs a deterministic playbook exercising started/idempotent/restarted/stopped/
enabled/disabled/reloaded/unloaded against real Ansible and ransible, in both
execute and --check modes. Works on Linux and macOS (fake tools shadow PATH).

Usage: python3 tests/tools/launchd_audit.py [--ransible PATH]
"""
from __future__ import annotations

import argparse
import json
import os
import plistlib
import shutil
import subprocess
import sys
import tempfile
import textwrap

LAUNCHCTL = """#!/bin/sh
st=$(cat "$FAKE_LAUNCHD_STATE" 2>/dev/null || echo unloaded)
case "$1" in
 list) if [ "$st" = unloaded ]; then exit 0; fi; if [ "$st" = started ]; then printf '1234\\t0\\tcom.example.demo\\n'; else printf -- '-\\t0\\tcom.example.demo\\n'; fi;;
 load) echo stopped > "$FAKE_LAUNCHD_STATE";;
 unload) echo unloaded > "$FAKE_LAUNCHD_STATE";;
 start) echo started > "$FAKE_LAUNCHD_STATE";;
 stop) echo stopped > "$FAKE_LAUNCHD_STATE";;
esac
"""

PLUTIL = """#!{py}
import sys, plistlib, json
args = sys.argv[1:]
def load(p):
    with open(p, 'rb') as f: return plistlib.load(f)
def save(p, d):
    with open(p, 'wb') as f: plistlib.dump(d, f)
if args[:2] == ['-convert', 'json']:
    d = load(args[-1]); print(json.dumps(d, default=str)); sys.exit(0)
if args[0] == '-extract':
    key, p = args[1], args[-1]; d = load(p)
    if key not in d: sys.exit(1)
    v = d[key]
    if isinstance(v, bool): print('true' if v else 'false')
    else: print(v)
    sys.exit(0)
if args[0] in ('-replace', '-insert'):
    key = args[1]; assert args[2] == '-bool'
    val = args[3].upper() in ('YES', 'TRUE', '1'); p = args[-1]; d = load(p)
    d[key] = val; save(p, d); sys.exit(0)
sys.stderr.write('bad plutil %r\\n' % args); sys.exit(2)
"""

PLAY = """- hosts: localhost
  gather_facts: false
  tasks:
    - community.general.launchd:
        name: com.example.demo
        state: "{{ item.state | default(omit) }}"
        enabled: "{{ item.enabled | default(omit) }}"
        force_stop: "{{ item.force_stop | default(omit) }}"
      register: r
      loop:
        - {state: started}
        - {state: started}
        - {state: restarted}
        - {state: stopped}
        - {state: stopped}
        - {state: stopped, enabled: true}
        - {state: stopped, enabled: false}
        - {state: reloaded}
        - {state: unloaded}
    - copy:
        dest: "{{ out }}"
        content: "{{ r.results | map('dict2items') | list | to_json }}"
"""


def decode(raw):
    out = []
    for item in raw:
        d = {kv["key"]: kv["value"] for kv in item}
        for k in ["ansible_facts", "ansible_parsed", "ansible_loop_var", "warnings", "item"]:
            d.pop(k, None)
        out.append(d)
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--ansible", default=os.environ.get("ANSIBLE_BIN", "ansible-playbook"))
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    args = ap.parse_args()
    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible}\n")
        return 2
    chk = subprocess.run(["ansible-doc", "-j", "community.general.launchd"], text=True, capture_output=True)
    if chk.returncode != 0:
        print("SKIP community.general.launchd not installed")
        return 0
    work = tempfile.mkdtemp(prefix="ransible-launchd-audit-")
    try:
        bindir = os.path.join(work, "bin"); os.makedirs(bindir)
        home = os.path.join(work, "home")
        agents = os.path.join(home, "Library", "LaunchAgents"); os.makedirs(agents)
        plist = os.path.join(agents, "com.example.demo.plist")
        with open(plist, "wb") as f:
            plistlib.dump({"Label": "com.example.demo", "RunAtLoad": False,
                           "KeepAlive": False, "ProgramArguments": ["/bin/true"]}, f)
        state = os.path.join(work, "state")
        lc = os.path.join(bindir, "launchctl")
        with open(lc, "w") as f: f.write(LAUNCHCTL)
        os.chmod(lc, 0o755)
        pl = os.path.join(bindir, "plutil")
        with open(pl, "w") as f: f.write(PLUTIL.format(py=sys.executable))
        os.chmod(pl, 0o755)
        env = dict(os.environ)
        env.update({"PATH": bindir + ":" + env["PATH"], "FAKE_LAUNCHD_STATE": state,
                    "HOME": home, "ANSIBLE_NOCOLOR": "1", "NO_COLOR": "1"})
        env.pop("ANSIBLE_STDOUT_CALLBACK", None)
        inv = os.path.join(work, "inv.ini")
        with open(inv, "w") as f: f.write("localhost ansible_connection=local\n")
        play = os.path.join(work, "play.yml")
        with open(play, "w") as f: f.write(PLAY)
        for mode in ([], ["--check"]):
            for label, cmd, out in [
                ("real", [args.ansible], os.path.join(work, "real.json")),
                ("ransible", [ransible, "playbook"], os.path.join(work, "mine.json")),
            ]:
                with open(state, "w") as f: f.write("unloaded\n")
                with open(plist, "wb") as f:
                    plistlib.dump({"Label": "com.example.demo", "RunAtLoad": False,
                                   "KeepAlive": False, "ProgramArguments": ["/bin/true"]}, f)
                r = subprocess.run(cmd + ["-i", inv, play, "-e", f"out={out}",
                                          "-e", "ansible_python_interpreter=/usr/bin/python3"] + mode,
                                   env=env, text=True, capture_output=True)
                if r.returncode != 0:
                    sys.stderr.write(f"{label} failed ({mode}):\n{r.stdout}\n{r.stderr}\n")
                    return 2
            real = decode(json.load(open(os.path.join(work, "real.json"))))
            mine = decode(json.load(open(os.path.join(work, "mine.json"))))
            if real != mine:
                print(f"FAIL launchd mismatch ({mode or 'run'})")
                for i, (a, b) in enumerate(zip(real, mine)):
                    if a != b:
                        print(f"  item {i}:\n    real={a}\n    mine={b}")
                return 1
        print("OK   launchd matches real ansible (run + check)")
        return 0
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
