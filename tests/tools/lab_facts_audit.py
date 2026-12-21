#!/usr/bin/env python3
"""Differential fact-gathering audit across all reachable test-lab hosts.

Runs `setup` through both the real `ansible` CLI and `ransible` for every host
in the given pattern, then compares the fact key sets and all stable values.
Volatile counters (memory/free, mount usage, timestamps, environment, loadavg)
are ignored; ordering-only differences in holders/virtualization tech lists are
normalized away.

Usage:
    python3 tests/tools/lab_facts_audit.py
    python3 tests/tools/lab_facts_audit.py --pattern 'linux' --inventory tests/proxmox/inventory.ini

Exit status 0 when all stable keys/values match, 1 otherwise.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile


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


def run(cmd, env=None, cwd=None, allow_fail=False):
    proc = subprocess.run(cmd, env=env, cwd=cwd, text=True, capture_output=True)
    if proc.returncode != 0 and not allow_fail:
        sys.stderr.write(f"command failed ({proc.returncode}): {' '.join(cmd)}\n")
        sys.stderr.write(proc.stdout[-4000:] + proc.stderr[-4000:])
        raise SystemExit(2)
    return proc


SUBSETS = ["min", "hardware", "network", "virtual", "!all", "min,!hardware"]


def subset_audit(args, env) -> int:
    failures = 0
    work = tempfile.mkdtemp(prefix="ransible-lab-subsets-")
    try:
        for sub in SUBSETS:
            rd = os.path.join(work, "real-" + sub.replace("!", "not"))
            md = os.path.join(work, "mine-" + sub.replace("!", "not"))
            os.makedirs(rd)
            os.makedirs(md)
            run(
                [
                    args.ansible,
                    "-i",
                    args.inventory,
                    args.pattern,
                    "-m",
                    "setup",
                    "-a",
                    f"gather_subset={sub}",
                    "--tree",
                    rd,
                ],
                env=env,
                allow_fail=True,
            )
            run(
                [
                    os.path.abspath(args.ransible),
                    "adhoc",
                    args.pattern,
                    "-i",
                    args.inventory,
                    "-m",
                    "setup",
                    "-a",
                    f"gather_subset={sub}",
                    "-t",
                    md,
                ],
                env=env,
                allow_fail=True,
            )
            hosts = sorted(set(os.listdir(rd)) & set(os.listdir(md)))
            bad = 0
            for host in hosts:
                with open(os.path.join(rd, host)) as fh:
                    real_raw = json.load(fh)
                with open(os.path.join(md, host)) as fh:
                    mine_raw = json.load(fh)
                if "ansible_facts" not in real_raw or "ansible_facts" not in mine_raw:
                    continue
                rk = set(real_raw["ansible_facts"])
                mk = set(mine_raw["ansible_facts"])
                if rk != mk:
                    bad += 1
                    print(
                        f"FAIL subset={sub} {host}: missing={sorted(rk - mk)} extra={sorted(mk - rk)}"
                    )
            if bad:
                failures += bad
            else:
                print(f"OK   subset={sub} ({len(hosts)} hosts)")
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return failures


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", default="tests/proxmox/inventory.ini")
    ap.add_argument("--pattern", default="linux:freebsd:snap:selinux:storage")
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    ap.add_argument("--ansible", default=os.environ.get("ANSIBLE_BIN", "ansible"))
    ap.add_argument("--keep", action="store_true", help="keep temporary fact trees")
    ap.add_argument(
        "--subsets",
        action="store_true",
        help="also compare gather_subset key sets across the lab",
    )
    ap.add_argument(
        "--golden-dir",
        default="tests/fixtures/lab_facts",
        help="directory for normalized fact snapshots",
    )
    ap.add_argument(
        "--update-golden",
        action="store_true",
        help="write normalized ransible fact snapshots to --golden-dir",
    )
    ap.add_argument(
        "--golden-only",
        action="store_true",
        help="offline regression: compare ransible facts to golden snapshots without real ansible",
    )
    args = ap.parse_args()

    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible} (run cargo build)\n")
        return 2

    work = tempfile.mkdtemp(prefix="ransible-lab-facts-")
    real_dir = os.path.join(work, "real")
    mine_dir = os.path.join(work, "mine")
    os.makedirs(real_dir)
    os.makedirs(mine_dir)
    env = dict(os.environ)
    env["ANSIBLE_STDOUT_CALLBACK"] = "minimal"
    env["ANSIBLE_NOCOLOR"] = "1"
    env["NO_COLOR"] = "1"
    try:
        # Unreachable hosts make either runner exit non-zero; keep whatever was
        # collected and report one-sided hosts as skipped.
        if not args.golden_only:
            run(
                [
                    args.ansible,
                    "-i",
                    args.inventory,
                    args.pattern,
                    "-m",
                    "setup",
                    "--tree",
                    real_dir,
                ],
                env=env,
                allow_fail=True,
            )
        run(
            [
                ransible,
                "adhoc",
                args.pattern,
                "-i",
                args.inventory,
                "-m",
                "setup",
                "-t",
                mine_dir,
            ],
            env=env,
            allow_fail=True,
        )
        mine_hosts = set(os.listdir(mine_dir))
        failures = 0
        if args.golden_only:
            golden_dir = os.path.abspath(args.golden_dir)
            checked = 0
            for host in sorted(mine_hosts):
                with open(os.path.join(mine_dir, host)) as fh:
                    mine_raw = json.load(fh)
                if "ansible_facts" not in mine_raw:
                    print(f"SKIP {host} (no facts gathered: unreachable/failed)")
                    continue
                path = os.path.join(golden_dir, host + ".json")
                if not os.path.exists(path):
                    failures += 1
                    print(f"FAIL {host} (missing golden snapshot {path})")
                    continue
                with open(path) as fh:
                    golden = json.load(fh)
                mine = {
                    k: v
                    for k, v in norm(mine_raw["ansible_facts"]).items()
                    if k not in VOLATILE_TOP
                }
                checked += 1
                missing = sorted(set(golden) - set(mine))
                extra = sorted(set(mine) - set(golden))
                diffs = [
                    k
                    for k in sorted(set(golden) & set(mine))
                    if golden[k] != mine[k]
                ]
                if missing or extra or diffs:
                    failures += 1
                    print(f"FAIL {host} (golden mismatch)")
                    if missing:
                        print(f"  missing keys: {missing}")
                    if extra:
                        print(f"  extra keys:   {extra}")
                    for k in diffs[:10]:
                        print(f"  value diff: {k}")
                else:
                    print(f"OK   {host} ({len(mine)} fact keys vs golden)")
            print(f"\n{checked - failures}/{checked} hosts matched golden snapshots")
            return 1 if failures or checked == 0 else 0
        real_hosts = set(os.listdir(real_dir))
        hosts = sorted(real_hosts & mine_hosts)
        skipped = sorted(real_hosts ^ mine_hosts)
        if not hosts:
            sys.stderr.write("no hosts had facts collected by both runners\n")
            return 2
        for host in skipped:
            print(f"SKIP {host} (reachable by only one runner)")
        checked = 0
        for host in hosts:
            with open(os.path.join(real_dir, host)) as fh:
                real_raw = json.load(fh)
            with open(os.path.join(mine_dir, host)) as fh:
                mine_raw = json.load(fh)
            if "ansible_facts" not in real_raw or "ansible_facts" not in mine_raw:
                skipped.append(host)
                print(f"SKIP {host} (no facts gathered: unreachable/failed)")
                continue
            checked += 1
            real = norm(real_raw["ansible_facts"])
            mine = norm(mine_raw["ansible_facts"])
            if args.update_golden:
                gdir = os.path.abspath(args.golden_dir)
                os.makedirs(gdir, exist_ok=True)
                snap = {
                    k: v for k, v in mine.items() if k not in VOLATILE_TOP
                }
                with open(os.path.join(gdir, host + ".json"), "w") as fh:
                    json.dump(snap, fh, sort_keys=True, separators=(",", ":"))
                    fh.write("\n")
            missing = sorted(set(real) - set(mine))
            extra = sorted(set(mine) - set(real))
            diffs = [
                k
                for k in sorted(set(real) & set(mine))
                if k not in VOLATILE_TOP and real[k] != mine[k]
            ]
            if missing or extra or diffs:
                failures += 1
                print(f"FAIL {host}")
                if missing:
                    print(f"  missing keys: {missing}")
                if extra:
                    print(f"  extra keys:   {extra}")
                for k in diffs:
                    print(f"  value diff: {k}")
                    print(f"    real: {json.dumps(real[k], sort_keys=True)[:400]}")
                    print(f"    mine: {json.dumps(mine[k], sort_keys=True)[:400]}")
            else:
                print(f"OK   {host} ({len(real)} fact keys)")
        print(f"\n{checked - failures}/{checked} hosts matched")
        if skipped:
            print(f"skipped unreachable: {', '.join(skipped)}")
        if checked == 0:
            return 2
        if args.subsets:
            failures += subset_audit(args, env)
        return 1 if failures else 0
    finally:
        if args.keep:
            print(f"kept fact trees in {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
