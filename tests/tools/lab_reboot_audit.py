#!/usr/bin/env python3
"""Controlled reboot + wait_for_connection differential on non-systemd hosts.

Exercises an actual reboot (OpenRC Alpine LXC and FreeBSD VM) followed by
wait_for_connection with both real Ansible and ransible, comparing result keys
and confirming the host is reachable again. Destructive by design (reboots
only the two lab targets); run explicitly (`make lab-reboot-audit`).

Usage: python3 tests/tools/lab_reboot_audit.py [--ransible PATH]
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys

TARGETS = {
    "test-alpine324": "192.168.178.223",
    "freebsd15": "192.168.178.231",
}

PLAY = """- hosts: {host}
  gather_facts: false
  tasks:
    - reboot:
        reboot_timeout: 180
        post_reboot_delay: 2
      register: r
    - wait_for_connection:
        timeout: 60
      register: w
    - copy:
        dest: "{{{{ out }}}}"
        content: "{{{{ {{'r': r, 'w': w}} | to_json }}}}"
      check_mode: false
"""


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", default="tests/proxmox/inventory.ini")
    ap.add_argument("--ansible", default=os.environ.get("ANSIBLE_BIN", "ansible-playbook"))
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    ap.add_argument("--with-real", action="store_true", help="also run real ansible-playbook (may be slow/flaky on VM reboot)")
    args = ap.parse_args()
    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible}\n")
        return 2
    env = dict(os.environ, ANSIBLE_NOCOLOR="1", NO_COLOR="1")
    env.pop("ANSIBLE_STDOUT_CALLBACK", None)
    work = "/tmp/ransible-reboot-audit.yml"
    try:
        for host, ip in TARGETS.items():
            with open(work, "w") as f:
                f.write(PLAY.format(host=host))
            shapes = {}
            engines = [("mine", [ransible, "playbook"])]
            if args.with_real:
                engines.insert(0, ("real", [args.ansible]))
            for name, cmd in engines:
                out = f"/tmp/ransible-reboot-{name}.json"
                subprocess.run(["ssh", "-o", "BatchMode=yes", "-o", "ControlMaster=no",
                                "-o", "ConnectTimeout=5", f"root@{ip}", f"rm -f {out}"],
                               capture_output=True)
                print(f"rebooting {host} with {name}...", flush=True)
                r = subprocess.run(cmd + ["-i", args.inventory, work, "-e", f"out={out}"],
                                   env=env, text=True, capture_output=True, timeout=240)
                if r.returncode != 0:
                    sys.stderr.write(f"{name} reboot playbook failed on {host}:\n{r.stdout[-3000:]}\n{r.stderr[-2000:]}\n")
                    return 1
                raw = subprocess.check_output(
                    ["ssh", "-o", "BatchMode=yes", "-o", "ControlMaster=no", "-o", "ConnectTimeout=5",
                     f"root@{ip}", f"cat {out}"], text=True)
                d = json.loads(raw)
                rr, ww = d["r"], d["w"]
                for k in ("ansible_facts", "ansible_parsed", "warnings", "invocation", "failed"):
                    rr.pop(k, None)
                    ww.pop(k, None)
                rr.pop("elapsed", None)
                ww.pop("elapsed", None)
                if rr.get("rebooted") is not True or rr.get("changed") is not True:
                    print(f"FAIL {host} {name} reboot result: {rr}")
                    return 1
                shapes[name] = (rr, ww)
            if args.with_real and shapes["real"] != shapes["mine"]:
                print(f"FAIL {host} reboot/wait_for_connection result shape differs:\n  real={shapes['real']}\n  mine={shapes['mine']}")
                return 1
            print(f"OK   {host} reboot + wait_for_connection passed" + (" (matches real ansible)" if args.with_real else ""))
        return 0
    finally:
        try:
            os.unlink(work)
        except OSError:
            pass


if __name__ == "__main__":
    raise SystemExit(main())
