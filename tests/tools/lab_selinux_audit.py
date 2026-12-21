#!/usr/bin/env python3
"""Differential SELinux fact + stat context audit on the enforcing Fedora VM.

Runs the fact differential (ansible_selinux enabled/enforcing/targeted/type/
config_mode/status/policyvers plus the full facts key set) and compares
`stat: get_selinux_context=true` output against real Ansible on /etc/hosts.

Usage: python3 tests/tools/lab_selinux_audit.py
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys

PLAY = """- hosts: test-fedora43-vm
  gather_facts: false
  tasks:
    - stat:
        path: /etc/hosts
        get_selinux_context: true
      register: st
    - copy:
        dest: "{{ out }}"
        content: "{{ st.stat | to_json }}"
      check_mode: false
"""


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", default="tests/proxmox/inventory.ini")
    ap.add_argument("--ip", default="192.168.178.235")
    ap.add_argument("--ansible", default=os.environ.get("ANSIBLE_BIN", "ansible-playbook"))
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    args = ap.parse_args()
    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible}\n")
        return 2
    # 1. Full fact differential on the enforcing host (includes ansible_selinux).
    r = subprocess.run([sys.executable, "tests/tools/lab_facts_audit.py", "--pattern", "selinux",
                        "--inventory", args.inventory, "--ansible", "ansible", "--ransible", ransible],
                       text=True, capture_output=True)
    print(r.stdout, end="")
    if r.returncode != 0:
        sys.stderr.write(r.stderr)
        return 1
    # 2. stat.get_selinux_context real secontext list.
    work = "/tmp/ransible-selinux-audit.yml"
    with open(work, "w") as f:
        f.write(PLAY)
    env = dict(os.environ, ANSIBLE_NOCOLOR="1", NO_COLOR="1")
    env.pop("ANSIBLE_STDOUT_CALLBACK", None)
    try:
        results = {}
        for name, cmd in [("real", [args.ansible]), ("mine", [ransible, "playbook"])]:
            out = f"/tmp/ransible-sel-{name}.json"
            r = subprocess.run(["ssh", "-o", "BatchMode=yes", "-o", "ControlMaster=no",
                                f"root@{args.ip}", f"rm -f {out}"], capture_output=True)
            r = subprocess.run(cmd + ["-i", args.inventory, work, "-e", f"out={out}",
                                      "-e", "ansible_python_interpreter=/usr/bin/python3"],
                               env=env, text=True, capture_output=True)
            if r.returncode != 0:
                sys.stderr.write(f"{name} stat playbook failed:\n{r.stdout}\n{r.stderr}\n")
                return 1
            raw = subprocess.check_output(["ssh", "-o", "BatchMode=yes", "-o", "ControlMaster=no",
                                           f"root@{args.ip}", f"cat {out}"], text=True)
            results[name] = json.loads(raw)
        rc = results["real"].get("selinux_context")
        mc = results["mine"].get("selinux_context")
        if not rc or any(x is None for x in rc) or rc != mc:
            print(f"FAIL stat selinux context: real={rc} mine={mc}")
            return 1
        print(f"OK   selinux facts + stat.get_selinux_context ({':'.join(rc)}) match real ansible")
        return 0
    finally:
        try:
            os.unlink(work)
        except OSError:
            pass


if __name__ == "__main__":
    raise SystemExit(main())
