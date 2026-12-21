#!/usr/bin/env python3
"""Differential audit for community.general.homebrew_services with a fake `brew`.

Builds a deterministic fake Homebrew executable (services info/start/stop/restart),
runs the same mixed loop playbook with real Ansible and ransible, and compares the
registered results (present/idempotent/restarted/absent, check and execute mode).
Works on Linux and macOS; skips with exit 0 when community.general is not installed.

Usage: python3 tests/tools/homebrew_services_audit.py [--ransible PATH]
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

FAKE_BREW = """#!/bin/sh
if [ "$1" = services ] && [ "$2" = info ] && [ "$4" = --json ]; then
  st=$(cat "$FAKE_BREW_STATE" 2>/dev/null || echo stopped)
  if [ "$st" = started ]; then pid=1234; else pid=0; fi
  printf '[{"name":"%s","status":"%s","pid":%s}]\\n' "$3" "$st" "$pid"
  exit 0
fi
if [ "$1" = services ] && [ "$2" = start ]; then echo started > "$FAKE_BREW_STATE"; exit 0; fi
if [ "$1" = services ] && [ "$2" = stop ]; then echo stopped > "$FAKE_BREW_STATE"; exit 0; fi
if [ "$1" = services ] && [ "$2" = restart ]; then echo started > "$FAKE_BREW_STATE"; exit 0; fi
echo "unexpected: $*" >&2; exit 1
"""

PLAY = """- hosts: localhost
  gather_facts: false
  tasks:
    - community.general.homebrew_services:
        name: "{{ item.name }}"
        state: "{{ item.state }}"
        path: "{{ fake_bin }}"
      register: r
      loop:
        - {name: nginx, state: present}
        - {name: nginx, state: present}
        - {name: nginx, state: restarted}
        - {name: nginx, state: absent}
        - {name: nginx, state: absent}
    - copy:
        dest: "{{ out }}"
        content: "{{ r.results | map('dict2items') | list | to_json }}"
"""


def run(cmd, env):
    return subprocess.run(cmd, env=env, text=True, capture_output=True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--ansible", default=os.environ.get("ANSIBLE_BIN", "ansible-playbook"))
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    args = ap.parse_args()
    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible}\n")
        return 2
    # Is the collection/module available to real Ansible?
    chk = subprocess.run(["ansible-doc", "-j", "community.general.homebrew_services"],
                         text=True, capture_output=True)
    if chk.returncode != 0:
        print("SKIP community.general.homebrew_services not installed")
        return 0
    work = tempfile.mkdtemp(prefix="ransible-homebrew-services-")
    try:
        bindir = os.path.join(work, "bin")
        os.makedirs(bindir)
        brew = os.path.join(bindir, "brew")
        with open(brew, "w") as fh:
            fh.write(FAKE_BREW)
        os.chmod(brew, 0o755)
        state = os.path.join(work, "state")
        inv = os.path.join(work, "inv.ini")
        with open(inv, "w") as fh:
            fh.write("localhost ansible_connection=local\n")
        play = os.path.join(work, "play.yml")
        with open(play, "w") as fh:
            fh.write(PLAY)
        base_env = dict(os.environ)
        base_env.update({
            "ANSIBLE_NOCOLOR": "1",
            "NO_COLOR": "1",
            "FAKE_BREW_STATE": state,
            "FAKE_BIN": bindir,
        })
        for mode in ([], ["--check"]):
            real_out = os.path.join(work, "real.json")
            mine_out = os.path.join(work, "mine.json")
            with open(state, "w") as fh:
                fh.write("stopped\n")
            env = dict(base_env, FAKE_BREW_STATE=state)
            r = run([args.ansible, "-i", inv, play, "-e", f"fake_bin={bindir}", "-e", f"out={real_out}",
                     "-e", "ansible_python_interpreter=/usr/bin/python3"] + mode, env)
            if r.returncode != 0:
                sys.stderr.write(f"real playbook failed ({mode}):\n{r.stdout}\n{r.stderr}\n")
                return 2
            with open(state, "w") as fh:
                fh.write("stopped\n")
            r = run([ransible, "playbook", "-i", inv, play, "-e", f"fake_bin={bindir}",
                     "-e", f"out={mine_out}", "-e", "ansible_python_interpreter=/usr/bin/python3"] + mode, env)
            if r.returncode != 0:
                sys.stderr.write(f"ransible playbook failed ({mode}):\n{r.stdout}\n{r.stderr}\n")
                return 2
            real_raw = json.load(open(real_out))
            mine_raw = json.load(open(mine_out))
            # dict2items map yields [{"key":..,"value":..}, ...]; compare registered items
            def decoded(raw):
                out = []
                for item in raw:
                    d = {kv["key"]: kv["value"] for kv in item}
                    d.pop("ansible_facts", None)
                    d.pop("ansible_parsed", None)
                    d.pop("ansible_loop_var", None)
                    d.pop("warnings", None)
                    # ignore loop bookkeeping key order; compare canonical JSON
                    out.append(d)
                return out
            r1, r2 = decoded(real_raw), decoded(mine_raw)
            if r1 != r2:
                print(f"FAIL homebrew_services mismatch ({mode or 'run'})")
                for i, (a, b) in enumerate(zip(r1, r2)):
                    if a != b:
                        print(f"  item {i}:\n    real={a}\n    mine={b}")
                return 1
        print("OK   homebrew_services matches real ansible (run + check)")
        return 0
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
