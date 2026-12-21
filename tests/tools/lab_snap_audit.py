#!/usr/bin/env python3
"""Differential snap + apt audit on the seeded Ubuntu 24.04 VM (snapd present).

Runs real Ansible and ransible through a mixed snap matrix (install, idempotent,
disable, enable, remove) plus an `apt: name=snapd state=present` idempotence
task, in both --check and execute modes, comparing registered results. Cleans
up hello-world and remote temp files afterwards.

Usage: python3 tests/tools/lab_snap_audit.py [--host test-ubuntu2404-vm] [--ip 192.168.178.234]
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys

PLAY = """- hosts: test-ubuntu2404-vm
  gather_facts: false
  tasks:
    - apt:
        name: snapd
        state: present
      register: a1
    - community.general.snap:
        name: hello-world
        state: present
      register: s1
    - community.general.snap:
        name: hello-world
        state: present
      register: s2
    - community.general.snap:
        name: hello-world
        state: disabled
      register: s3
    - community.general.snap:
        name: hello-world
        state: enabled
      register: s4
    - community.general.snap:
        name: hello-world
        state: absent
      register: s5
    - copy:
        dest: "{{ out }}"
        content: "{{ {'a1':a1,'s1':s1,'s2':s2,'s3':s3,'s4':s4,'s5':s5} | to_json }}"
      check_mode: false
"""


def ssh(ip: str, script: str, check: bool = True) -> subprocess.CompletedProcess:
    r = subprocess.run(["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", f"root@{ip}", script],
                       text=True, capture_output=True)
    if check and r.returncode != 0:
        sys.stderr.write(f"ssh {ip} failed: {script[:200]}\n{r.stdout}\n{r.stderr}\n")
        raise SystemExit(2)
    return r


def clean(ip: str) -> None:
    ssh(ip, "snap remove hello-world >/dev/null 2>&1 || true; rm -f /tmp/ransible-snap-*.json", check=False)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--host", default="test-ubuntu2404-vm")
    ap.add_argument("--ip", default="192.168.178.234")
    ap.add_argument("--inventory", default="tests/proxmox/inventory.ini")
    ap.add_argument("--ansible", default=os.environ.get("ANSIBLE_BIN", "ansible-playbook"))
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    args = ap.parse_args()
    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible}\n")
        return 2
    if ssh(args.ip, "command -v snap snapd >/dev/null 2>&1", check=False).returncode != 0:
        print(f"SKIP {args.host} not reachable or snapd absent")
        return 0
    work = "/tmp/ransible-snap-audit.yml"
    env = dict(os.environ, ANSIBLE_NOCOLOR="1", NO_COLOR="1")
    env.pop("ANSIBLE_STDOUT_CALLBACK", None)
    try:
        with open(work, "w") as f:
            f.write(PLAY)
        for mode, label in [([], "run"), (["--check"], "check")]:
            results = {}
            for name, cmd in [("real", [args.ansible]), ("mine", [ransible, "playbook"])]:
                clean(args.ip)
                out = f"/tmp/ransible-snap-{label}-{name}.json"
                r = subprocess.run(cmd + mode + ["-i", args.inventory, work, "-e", f"out={out}",
                                                 "-e", "ansible_python_interpreter=/usr/bin/python3"],
                                   env=env, text=True, capture_output=True)
                if r.returncode != 0:
                    sys.stderr.write(f"{name} failed ({label}):\n{r.stdout[-3000:]}\n{r.stderr[-2000:]}\n")
                    return 1
                d = json.loads(ssh(args.ip, f"cat {out}").stdout)
                for k in d:
                    for drop in ("ansible_facts", "ansible_parsed", "warnings", "invocation", "failed"):
                        d[k].pop(drop, None)
                results[name] = d
            if results["real"] != results["mine"]:
                print(f"FAIL snap/apt mismatch ({label})")
                for k in sorted(set(results["real"]) | set(results["mine"])):
                    if results["real"].get(k) != results["mine"].get(k):
                        print(f"  {k}:\n    real={results['real'].get(k)}\n    mine={results['mine'].get(k)}")
                return 1
        print(f"OK   {args.host} snap/apt matrix matches real ansible (run + check)")
        return 0
    finally:
        clean(args.ip)
        try:
            os.unlink(work)
        except OSError:
            pass


if __name__ == "__main__":
    raise SystemExit(main())
