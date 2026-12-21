#!/usr/bin/env python3
"""Differential storage-module audit on the privileged test-lvm lab container.

Runs filesystem (ext4 on /dev/loop0), lvg and lvol (on /dev/loop1) twice to
verify create + idempotence against real Ansible, comparing registered results.
The host is cleaned up afterwards (VG/PV removed, loops detached, images deleted).

Usage: python3 tests/tools/lab_storage_audit.py [--host test-lvm] [--ip 192.168.178.233]
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys

PLAY = """- hosts: test-lvm
  gather_facts: false
  tasks:
    - filesystem:
        dev: /dev/loop0
        fstype: ext4
      register: f1
    - filesystem:
        dev: /dev/loop0
        fstype: ext4
      register: f2
    - lvg:
        vg: testvg
        pvs: /dev/loop1
      register: g1
    - lvg:
        vg: testvg
        pvs: /dev/loop1
      register: g2
    - lvol:
        vg: testvg
        lv: testlv
        size: 52m
      register: v1
    - lvol:
        vg: testvg
        lv: testlv
        size: 52m
      register: v2
    - copy:
        dest: "{{ out }}"
        content: "{{ {'f1':f1,'f2':f2,'g1':g1,'g2':g2,'v1':v1,'v2':v2} | to_json }}"
"""

CLEAN = r"""
mknod /dev/loop0 b 7 0 2>/dev/null || true
mknod /dev/loop1 b 7 1 2>/dev/null || true
vgremove -ff testvg >/dev/null 2>&1 || true
pvremove -ff /dev/loop0 /dev/loop1 >/dev/null 2>&1 || true
losetup -d /dev/loop0 2>/dev/null || true
losetup -d /dev/loop1 2>/dev/null || true
rm -f /tmp/rb-lvm0.img /tmp/rb-lvm1.img
"""

SETUP = CLEAN + r"""
truncate -s 60M /tmp/rb-lvm0.img
truncate -s 200M /tmp/rb-lvm1.img
losetup /dev/loop0 /tmp/rb-lvm0.img
losetup /dev/loop1 /tmp/rb-lvm1.img
"""


def ssh(ip: str, script: str, check: bool = True) -> subprocess.CompletedProcess:
    r = subprocess.run(["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", f"root@{ip}", script],
                       text=True, capture_output=True)
    if check and r.returncode != 0:
        sys.stderr.write(f"ssh {ip} failed: {script[:200]}\n{r.stdout}\n{r.stderr}\n")
        raise SystemExit(2)
    return r


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--host", default="test-lvm")
    ap.add_argument("--ip", default="192.168.178.233")
    ap.add_argument("--inventory", default="tests/proxmox/inventory.ini")
    ap.add_argument("--ansible", default=os.environ.get("ANSIBLE_BIN", "ansible-playbook"))
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    args = ap.parse_args()
    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible}\n")
        return 2
    # Prerequisite check: host reachable, loop devices available.
    pre = ssh(args.ip, "grep -q . /etc/lvm/lvm.conf && command -v lvm losetup mkfs.ext4", check=False)
    if pre.returncode != 0:
        print(f"SKIP {args.host} not reachable or missing LVM/loop tooling")
        return 0
    work = "/tmp/ransible-storage-audit.yml"
    try:
        with open(work, "w") as f:
            f.write(PLAY)
        results = {}
        env = dict(os.environ, ANSIBLE_NOCOLOR="1", NO_COLOR="1")
        env.pop("ANSIBLE_STDOUT_CALLBACK", None)
        for name, cmd in [
            ("real", [args.ansible]),
            ("mine", [ransible, "playbook"]),
        ]:
            ssh(args.ip, SETUP)
            out = f"/tmp/ransible-storage-{name}.json"
            ssh(args.ip, f"rm -f {out}")
            r = subprocess.run(cmd + ["-i", args.inventory, work, "-e", f"out={out}",
                                      "-e", "ansible_python_interpreter=/usr/bin/python3"],
                               env=env, text=True, capture_output=True)
            if r.returncode != 0:
                sys.stderr.write(f"{name} failed:\n{r.stdout[-3000:]}\n{r.stderr[-2000:]}\n")
                return 1
            raw = ssh(args.ip, f"cat {out}").stdout
            d = json.loads(raw)
            for k in d:
                for drop in ("ansible_facts", "ansible_parsed", "warnings", "invocation", "failed"):
                    d[k].pop(drop, None)
            results[name] = d
        if results["real"] != results["mine"]:
            print("FAIL storage module results differ")
            for k in sorted(set(results["real"]) | set(results["mine"])):
                if results["real"].get(k) != results["mine"].get(k):
                    print(f"  {k}: real={results['real'].get(k)} mine={results['mine'].get(k)}")
            return 1
        print(f"OK   {args.host} storage matrix matches real ansible (filesystem/lvg/lvol create+idempotence)")
        return 0
    finally:
        ssh(args.ip, CLEAN + "rm -f /tmp/ransible-storage-*.json", check=False)
        try:
            os.unlink(work)
        except OSError:
            pass


if __name__ == "__main__":
    raise SystemExit(main())
