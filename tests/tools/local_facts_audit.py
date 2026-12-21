#!/usr/bin/env python3
"""Differential fact audit for the current host (Linux, macOS, FreeBSD).

Runs `setup` through real `ansible` and `ransible` against a local explicit
inventory host, compares normalized fact key sets and stable values, and exits
non-zero on any drift. Used by the macOS CI job (item 67) and runnable on any
lab or development host.

Usage: python3 tests/tools/local_facts_audit.py [--ransible PATH] [--ansible PATH]
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile

# Keep in sync with lab_facts_audit.py (volatile counters normalized away).
VOLATILE_TOP = {
    "ansible_date_time",
    "ansible_env",
    "ansible_loadavg",
    "ansible_uptime_seconds",
    "ansible_memfree_mb",
    "ansible_swapfree_mb",
    "ansible_memory_mb",
}
MOUNT_VOLATILE = {
    "block_available",
    "block_used",
    "size_available",
    "inode_available",
    "inode_used",
}


def norm(value, key=""):
    if isinstance(value, dict):
        out = {}
        for k, v in value.items():
            base = k[len("ansible_"):] if k.startswith("ansible_") else k
            if base == "holders" and isinstance(v, list):
                out[k] = sorted(v)
            elif base in ("virtualization_tech_guest", "virtualization_tech_host") and isinstance(v, list):
                out[k] = sorted(v)
            elif base == "mounts" and isinstance(v, list):
                out[k] = [
                    {mk: norm(mv, mk) for mk, mv in m.items() if mk not in MOUNT_VOLATILE}
                    for m in v
                ]
            else:
                out[k] = norm(v, k)
        return out
    if isinstance(value, list):
        return [norm(v, key) for v in value]
    return value


def run(cmd, env):
    return subprocess.run(cmd, env=env, text=True, capture_output=True)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--ansible", default=os.environ.get("ANSIBLE_BIN", "ansible"))
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    args = ap.parse_args()
    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible} (run cargo build)\n")
        return 2
    if not shutil.which(args.ansible):
        sys.stderr.write(f"ansible not found: {args.ansible}\n")
        return 2
    work = tempfile.mkdtemp(prefix="ransible-local-facts-")
    try:
        inv = os.path.join(work, "inv.ini")
        with open(inv, "w") as fh:
            fh.write("localhost ansible_connection=local\n")
        real_dir = os.path.join(work, "real")
        mine_dir = os.path.join(work, "mine")
        os.makedirs(real_dir)
        os.makedirs(mine_dir)
        env = dict(os.environ)
        env["ANSIBLE_STDOUT_CALLBACK"] = "minimal"
        env["ANSIBLE_NOCOLOR"] = "1"
        env["NO_COLOR"] = "1"
        r = run([args.ansible, "-i", inv, "all", "-m", "setup", "--tree", real_dir], env)
        if r.returncode != 0:
            sys.stderr.write(f"real ansible setup failed:\n{r.stdout[-2000:]}\n{r.stderr[-2000:]}\n")
            return 2
        r = run([ransible, "adhoc", "all", "-i", inv, "-m", "setup", "-t", mine_dir], env)
        if r.returncode != 0:
            sys.stderr.write(f"ransible setup failed:\n{r.stdout[-2000:]}\n{r.stderr[-2000:]}\n")
            return 2
        with open(os.path.join(real_dir, "localhost")) as fh:
            real = json.load(fh)["ansible_facts"]
        with open(os.path.join(mine_dir, "localhost")) as fh:
            mine = json.load(fh)["ansible_facts"]
        real = {k: v for k, v in norm(real).items() if k not in VOLATILE_TOP}
        mine = {k: v for k, v in norm(mine).items() if k not in VOLATILE_TOP}
        missing = sorted(set(real) - set(mine))
        extra = sorted(set(mine) - set(real))
        diffs = [k for k in sorted(set(real) & set(mine)) if real[k] != mine[k]]
        if missing or extra or diffs:
            print("FAIL local facts mismatch")
            if missing:
                print("  missing keys:", missing)
            if extra:
                print("  extra keys:  ", extra)
            for k in diffs:
                rv, mv = real[k], mine[k]
                print(f"  DIFF {k}:\n    real={str(rv)[:500]}\n    mine={str(mv)[:500]}")
            return 1
        print(f"OK   local facts match real ansible ({len(real)} keys)")
        return 0
    finally:
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
