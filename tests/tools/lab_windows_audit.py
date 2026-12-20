#!/usr/bin/env python3
"""Windows lab error-matrix audit (win2025 via SSH/PowerShell).

Ransible does not implement Windows targets (winrm/psrp connections and win_*
modules are out of scope).  This script verifies the loud-failure contract on
the real Windows VM in the Proxmox lab:

- the host is reachable over SSH (key auth as Administrator);
- `ansible_connection=winrm` fails with `unsupported connection plugin 'winrm'`;
- `ansible_connection=psrp` fails with `unsupported connection plugin 'psrp'`;
- `win_ping` / `ansible.windows.win_ping` fail with the Windows unsupported
  message instead of silently succeeding on the controller.

Usage:
    python3 tests/tools/lab_windows_audit.py
    python3 tests/tools/lab_windows_audit.py --inventory tests/proxmox/inventory.ini --host win2025
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys


def run(cmd):
    return subprocess.run(cmd, text=True, capture_output=True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", default="tests/proxmox/inventory.ini")
    ap.add_argument("--host", default="win2025")
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    ap.add_argument("--ansible-inventory", default="ansible-inventory")
    args = ap.parse_args()

    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible}\n")
        return 2

    # resolve inventory address and check SSH reachability
    inv = run([args.ansible_inventory, "-i", args.inventory, "--host", args.host])
    if inv.returncode != 0:
        print(f"FAIL inventory resolution for {args.host}")
        print(inv.stderr[-1000:])
        return 1
    hv = json.loads(inv.stdout)
    host = hv.get("ansible_host", args.host)
    user = hv.get("ansible_user", "Administrator")
    ssh = run(
        [
            "ssh",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=5",
            f"{user}@{host}",
            "hostname",
        ]
    )
    if ssh.returncode != 0 or args.host not in ssh.stdout and "win2025" not in ssh.stdout:
        print(f"FAIL ssh reachability for {user}@{host}: {ssh.stderr[-500:]}")
        return 1
    print(f"OK   ssh reachability ({user}@{host})")

    checks = [
        (
            "winrm connection rejected",
            ["-e", "ansible_connection=winrm", "-m", "command", "-a", "hostname"],
            "unsupported connection plugin 'winrm'",
        ),
        (
            "psrp connection rejected",
            ["-e", "ansible_connection=psrp", "-m", "command", "-a", "hostname"],
            "unsupported connection plugin 'psrp'",
        ),
        (
            "win_ping rejected",
            ["-m", "win_ping"],
            "Windows targets (winrm/psrp) are not supported by ransible",
        ),
        (
            "ansible.windows.win_ping rejected",
            ["-m", "ansible.windows.win_ping"],
            "Windows targets (winrm/psrp) are not supported by ransible",
        ),
    ]
    failures = 0
    for label, extra, needle in checks:
        p = run(
            [
                ransible,
                "adhoc",
                args.host,
                "-i",
                args.inventory,
                "--output",
                "json",
                *extra,
            ]
        )
        blob = p.stdout + p.stderr
        if needle in blob and p.returncode != 0:
            print(f"OK   {label}")
        else:
            failures += 1
            print(f"FAIL {label}: rc={p.returncode} needle={needle!r}")
            print(blob[-1500:])
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
