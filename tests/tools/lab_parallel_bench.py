#!/usr/bin/env python3
"""Measure bounded parallel fact gathering (`-f`/forks) across the Proxmox lab.

Times `setup` fact gathering for forks=1,4,8,16 on the default Linux+FreeBSD
lab set and reports wall-clock speedups. Fact gathering is parallelized in
bounded chunks by the runner's `forks` setting (throttle/forks cap concurrency).

Usage: python3 tests/tools/lab_parallel_bench.py [--ransible PATH] [--forks 1,4,8,16]
"""
from __future__ import annotations

import argparse
import os
import subprocess
import sys
import time


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", default="tests/proxmox/inventory.ini")
    ap.add_argument("--pattern", default="linux:freebsd")
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    ap.add_argument("--forks", default="1,4,8,16")
    ap.add_argument("--runs", type=int, default=2)
    args = ap.parse_args()
    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible}\n")
        return 2
    env = dict(os.environ)
    env.pop("SSH_AUTH_SOCK", None)
    env.pop("ANSIBLE_STDOUT_CALLBACK", None)
    env["NO_COLOR"] = "1"
    times = {}
    for f in [int(x) for x in args.forks.split(",")]:
        best = None
        for _ in range(max(1, args.runs)):
            start = time.monotonic()
            r = subprocess.run([ransible, "adhoc", args.pattern, "-i", args.inventory,
                                "-m", "setup", "-f", str(f)],
                               env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            if r.returncode != 0:
                sys.stderr.write(f"fact gathering failed with forks={f}\n")
                return 1
            dt = time.monotonic() - start
            best = dt if best is None else min(best, dt)
        times[f] = best
        print(f"forks={f:2d}  {best:.2f}s")
    base = times[min(times)]
    if 8 in times and 1 in times:
        speedup = times[1] / times[8]
        print(f"speedup f8 vs f1: {speedup:.2f}x")
        if speedup < 1.1:
            print("WARNING: expected measurable parallel speedup (f8 vs f1)")
            return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
