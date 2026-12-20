#!/usr/bin/env python3
"""Differential FreeBSD module audit across the Proxmox OS lab.

Compares real Ansible (ansible-core + community.general + ansible.posix) with
ransible on freebsd15 for:
- package_facts / service_facts / mount_facts
- community.general.sysrc (present/absent/value_present/value_absent, tmp file)
- community.general.pkgng (idempotent present + absent --check)
- ansible.posix.mount (idempotent check + result keys)
- service rc.conf enable/disable check mode + idempotent start
- user/group lookup + deterministic create/delete (uid/gid 4242)
- cronvar/cron absent no-ops

Usage:
    python3 tests/tools/lab_freebsd_audit.py
    python3 tests/tools/lab_freebsd_audit.py --host freebsd15
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys


def run(cmd, env=None, allow_fail=False):
    p = subprocess.run(cmd, env=env, text=True, capture_output=True)
    if p.returncode != 0 and not allow_fail:
        sys.stderr.write(f"command failed ({p.returncode}): {' '.join(cmd)}\n")
        sys.stderr.write(p.stdout[-2000:] + p.stderr[-2000:])
        raise SystemExit(2)
    return p


def extract_json(text: str):
    dec = json.JSONDecoder()
    for i, ch in enumerate(text):
        if ch != "{":
            continue
        try:
            obj, _ = dec.raw_decode(text[i:])
        except json.JSONDecodeError:
            continue
        if isinstance(obj, dict) and (
            "changed" in obj or "ansible_facts" in obj or "failed" in obj
        ):
            return obj
    return None


def strip_result(obj: dict) -> dict:
    if obj is None:
        return None
    o = dict(obj)
    o.pop("ansible_facts", None)
    return o


def norm_mount_facts(f: dict) -> dict:
    f = json.loads(json.dumps(f))
    for mp in f.get("mount_points", {}).values():
        for k in list(mp):
            if k.startswith(("size_", "block_", "inode_")):
                mp.pop(k)
    return f


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", default="tests/proxmox/inventory.ini")
    ap.add_argument("--host", default="freebsd15")
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    ap.add_argument("--ansible", default=os.environ.get("ANSIBLE_BIN", "ansible"))
    ap.add_argument(
        "--ansible-inventory", default=os.environ.get("ANSIBLE_INVENTORY_BIN", "ansible-inventory")
    )
    args = ap.parse_args()

    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible}\n")
        return 2
    env = dict(os.environ)
    env["NO_COLOR"] = "1"
    env["ANSIBLE_NOCOLOR"] = "1"
    env["ANSIBLE_STDOUT_CALLBACK"] = "minimal"

    inv = run([args.ansible_inventory, "-i", args.inventory, "--host", args.host], env=env)
    hv = json.loads(inv.stdout)
    host_addr = hv.get("ansible_host", args.host)
    host_user = hv.get("ansible_user", "root")

    def rsh(cmd: str) -> str:
        p = run(
            [
                "ssh",
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=5",
                f"{host_user}@{host_addr}",
                cmd,
            ],
            env=env,
        )
        return p.stdout

    def run_engine(engine: str, module: str, margs: str | None = None, extra=()):
        if engine == "real":
            cmd = [args.ansible, "-i", args.inventory, args.host, "-m", module]
        else:
            cmd = [ransible, "adhoc", args.host, "-i", args.inventory, "-m", module]
        if margs:
            cmd += ["-a", margs]
        cmd += list(extra)
        p = run(cmd, env=env, allow_fail=True)
        return strip_result(extract_json(p.stdout + "\n" + p.stderr))

    failures = 0

    def check(label: str, real, mine, normalize=None):
        nonlocal failures
        if normalize:
            real, mine = normalize(real), normalize(mine)
        if real == mine and real is not None:
            print(f"OK   {label}")
        else:
            failures += 1
            print(f"FAIL {label}")
            print("  real:", json.dumps(real, sort_keys=True)[:1200])
            print("  mine:", json.dumps(mine, sort_keys=True)[:1200])

    # facts modules
    for mod, key in [("package_facts", "packages"), ("service_facts", "services")]:
        pa = run(
            [args.ansible, "-i", args.inventory, args.host, "-m", mod],
            env=env,
            allow_fail=True,
        )
        pr = run(
            [ransible, "adhoc", args.host, "-i", args.inventory, "-m", mod],
            env=env,
            allow_fail=True,
        )
        ja = extract_json(pa.stdout + "\n" + pa.stderr) or {}
        jr = extract_json(pr.stdout + "\n" + pr.stderr) or {}
        fa = (ja.get("ansible_facts") or {}).get(key)
        fr = (jr.get("ansible_facts") or {}).get(key)
        check(f"{mod} {key}", fa, fr)

    pa = run(
        [args.ansible, "-i", args.inventory, args.host, "-m", "mount_facts"],
        env=env,
        allow_fail=True,
    )
    pr = run(
        [ransible, "adhoc", args.host, "-i", args.inventory, "-m", "mount_facts"],
        env=env,
        allow_fail=True,
    )
    ja = extract_json(pa.stdout + "\n" + pa.stderr) or {}
    jr = extract_json(pr.stdout + "\n" + pr.stderr) or {}
    check(
        "mount_facts mount_points (stable fields)",
        ja.get("ansible_facts"),
        jr.get("ansible_facts"),
        normalize=norm_mount_facts,
    )

    # sysrc state machine on a temp rc.conf
    tmp = "/tmp/ransible-sysrc-audit.conf"
    sysrc_steps = [
        ("present create", "name=testvar value=abc", True),
        ("present idempotent", "name=testvar value=abc", True),
        ("value_present b", "name=testlist state=value_present value=b", True),
        ("value_present b idem", "name=testlist state=value_present value=b", True),
        ("value_present c", "name=testlist state=value_present value=c", True),
        ("value_absent c", "name=testlist state=value_absent value=c", True),
        ("absent testlist", "name=testlist state=absent", True),
        ("absent missing", "name=not_there_var state=absent", True),
    ]

    def sysrc_trace(engine: str):
        rsh(f"rm -f {tmp}; touch {tmp}")
        trace = []
        for _label, margs, with_path in sysrc_steps:
            m = margs + (f" path={tmp}" if with_path else "")
            res = run_engine(engine, "community.general.sysrc", m)
            content = rsh(f"cat {tmp} 2>/dev/null || true")
            trace.append((res, content))
        rsh(f"rm -f {tmp}")
        return trace

    tr = sysrc_trace("real")
    tm = sysrc_trace("ransible")
    for (label, _, _), a, b in zip(sysrc_steps, tr, tm):
        check(f"sysrc {label}", {"result": a[0], "file": a[1]}, {"result": b[0], "file": b[1]})

    # pkgng: no-mutation checks on an installed base package
    for label, margs, extra in [
        ("pkgng present cached idempotent", "name=FreeBSD-acct state=present cached=true", ()),
        ("pkgng absent check", "name=FreeBSD-acct state=absent", ("--check",)),
    ]:
        check(
            label,
            run_engine("real", "community.general.pkgng", margs, extra),
            run_engine("ransible", "community.general.pkgng", margs, extra),
        )

    # service: rc.conf-enabled check + idempotent started
    for label, margs, extra in [
        ("service started+enabled idempotent", "name=cron state=started enabled=yes", ()),
        ("service enable check change", "name=cron enabled=no", ("--check",)),
        ("service enable check nochange", "name=cron enabled=yes", ("--check",)),
    ]:
        check(
            label,
            run_engine("real", "service", margs, extra),
            run_engine("ransible", "service", margs, extra),
        )

    # user/group lookups
    for label, mod, margs in [
        ("user root lookup", "user", "name=root"),
        ("user missing absent", "user", "name=ransible_absent_usr state=absent"),
        ("group wheel lookup", "group", "name=wheel"),
        ("group missing absent", "group", "name=ransible_absent_grp state=absent"),
    ]:
        check(label, run_engine("real", mod, margs), run_engine("ransible", mod, margs))

    # deterministic create/delete scenarios
    def user_create(engine: str):
        rsh("pw userdel -n ransible_audit_usr >/dev/null 2>&1 || true")
        res = run_engine(
            engine,
            "user",
            "name=ransible_audit_usr state=present uid=4242 group=wheel shell=/bin/sh home=/tmp/ransible_audit_usr create_home=no",
        )
        rsh("pw userdel -n ransible_audit_usr >/dev/null 2>&1 || true")
        return res

    def group_create(engine: str):
        rsh("pw groupdel ransible_audit_grp >/dev/null 2>&1 || true")
        res = run_engine(
            engine,
            "group",
            "name=ransible_audit_grp state=present gid=4242",
        )
        rsh("pw groupdel ransible_audit_grp >/dev/null 2>&1 || true")
        return res

    check("user create deterministic", user_create("real"), user_create("ransible"))
    check("group create deterministic", group_create("real"), group_create("ransible"))

    # cron/cronvar absent no-op
    check(
        "cron absent no-op",
        run_engine("real", "cron", "name=ransible_audit_cron state=absent"),
        run_engine("ransible", "cron", "name=ransible_audit_cron state=absent"),
    )
    check(
        "cronvar absent no-op",
        run_engine("real", "cronvar", "name=RANSIBLE_AUDIT_VAR state=absent"),
        run_engine("ransible", "cronvar", "name=RANSIBLE_AUDIT_VAR state=absent"),
    )

    # mount check-mode result/keys (fstab must be untouched)
    fstab_before = rsh("cat /etc/fstab")
    for label, margs in [
        (
            "mount check idempotent",
            "path=/ state=mounted fstype=ufs opts=rw,noatime src=/dev/gpt/rootfs dump=1 passno=1",
        ),
        (
            "mount check mismatch",
            "path=/ state=mounted fstype=ufs opts=rw src=/dev/gpt/rootfs",
        ),
    ]:
        check(
            label,
            run_engine("real", "ansible.posix.mount", margs, ("--check",)),
            run_engine("ransible", "ansible.posix.mount", margs, ("--check",)),
        )
    if rsh("cat /etc/fstab") != fstab_before:
        failures += 1
        print("FAIL /etc/fstab mutated during check-mode mount audit")

    print(f"\nFreeBSD lab audit failures: {failures}")
    return 1 if failures else 0


if __name__ == "__main__":
    raise SystemExit(main())
