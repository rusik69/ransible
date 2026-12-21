#!/usr/bin/env python3
"""Cross-distro differential audit across the Proxmox OS lab.

Covers the per-distro compatibility matrix on Debian 13, Ubuntu 24.04,
Alpine 3.24, Rocky 9/10, AlmaLinux 10, Arch, openSUSE Leap 16, Fedora 43,
Ubuntu 26.04 and FreeBSD 15:

- package modules (apt/apk/dnf/pacman/zypper/pkgng): check-mode idempotence,
  missing-package error wording, deep result comparison
- user/group: missing-group wording, deterministic create/modify/delete traces
  (uid/gid 4242, fully cleaned up)
- service missing-unit wording (systemd, OpenRC, rc.d) + OpenRC enable check
- missing binary error wording
- hostname facts + check-mode rename
- timezone valid/invalid check
- mount check-mode keys/missing-src validation
- cron create/idempotent/absent trace where crontab exists (restores backup)
- reboot and community.general.shutdown check-mode result keys (never reboot)

Usage: python3 tests/tools/lab_distro_audit.py [--hosts h1,h2] [--workers 4]
"""
from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import subprocess
import sys
import threading

INV_DEFAULT = "tests/proxmox/inventory.ini"
HOSTS_DEFAULT = [
    "test-debian13",
    "test-ubuntu2404",
    "test-alpine324",
    "test-rocky9",
    "test-almalinux10",
    "test-arch",
    "test-opensuse16",
    "test-fedora43",
    "test-rocky10",
    "test-ubuntu2604",
    "freebsd15",
]
PACKAGES = {
    "test-debian13": ("apt", "bash", "tzdata"),
    "test-ubuntu2404": ("apt", "bash", "tzdata"),
    "test-alpine324": ("apk", "busybox", "busybox"),
    "test-rocky9": ("dnf", "bash", "findutils"),
    "test-almalinux10": ("dnf", "bash", "findutils"),
    "test-arch": ("pacman", "bash", "linux-firmware"),
    "test-opensuse16": ("zypper", "bash", "python3"),
    "test-fedora43": ("dnf", "bash", "findutils"),
    "test-rocky10": ("dnf", "bash", "tzdata"),
    "test-ubuntu2604": ("apt", "bash", "tzdata"),
    "freebsd15": ("community.general.pkgng", "FreeBSD-acct", "FreeBSD-acct"),
}
USER = "ransible_audit_usr"
GROUP = "ransible_audit_grp"
MISSING_GROUP = "ransible_missing_grp"
CRON = "ransible_audit_cron"

PRINT_LOCK = threading.Lock()


def note(msg: str) -> None:
    with PRINT_LOCK:
        print(msg, flush=True)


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
            "changed" in obj or "failed" in obj or "ansible_facts" in obj
        ):
            return obj
    return None


def norm(obj, keep_facts=False):
    if obj is None:
        return None
    obj = dict(obj)
    obj.pop("ansible_parsed", None)
    obj.pop("invocation", None)
    facts = obj.get("ansible_facts")
    if isinstance(facts, dict):
        facts = dict(facts)
        facts.pop("discovered_interpreter_python", None)
        if facts or keep_facts:
            obj["ansible_facts"] = facts
        else:
            obj.pop("ansible_facts", None)
    if not keep_facts and isinstance(obj.get("ansible_facts"), dict) and not obj["ansible_facts"]:
        obj.pop("ansible_facts", None)
    return obj


class Lab:
    def __init__(self, inventory: str, ransible: str):
        self.inv = inventory
        self.ransible = os.path.abspath(ransible)
        self.env = dict(os.environ)
        # A stale SSH agent socket makes ssh hang on the lab key auth.
        self.env.pop("SSH_AUTH_SOCK", None)
        self.env.setdefault("NO_COLOR", "1")
        self.env.setdefault("ANSIBLE_NOCOLOR", "1")
        self.ansible_hosts = {}
        self.load_inventory()

    def run(self, cmd, inp=None, timeout=50):
        kw = dict(
            text=True,
            capture_output=True,
            timeout=timeout,
            env=self.env,
        )
        if inp is None:
            # Ansible aborts if inherited stdin is non-blocking (e.g. background jobs).
            kw["stdin"] = subprocess.DEVNULL
        else:
            kw["input"] = inp
        return subprocess.run(cmd, **kw)

    def load_inventory(self):
        p = self.run(
            ["ansible-inventory", "-i", self.inv, "--list"], timeout=30
        )
        if p.returncode != 0:
            sys.stderr.write(f"inventory load failed: {p.stderr}\n")
            raise SystemExit(2)
        data = json.loads(p.stdout)
        self.ansible_hosts = data.get("_meta", {}).get("hostvars", {})

    def host_addr(self, host):
        hv = self.ansible_hosts.get(host, {})
        return hv.get("ansible_user", "root"), hv.get("ansible_host", host)

    def ssh(self, host, cmd, inp=None, timeout=30):
        user, addr = self.host_addr(host)
        return self.run(
            [
                "ssh",
                "-o",
                "BatchMode=yes",
                "-o",
                "ConnectTimeout=5",
                f"{user}@{addr}",
                cmd,
            ],
            inp=inp,
            timeout=timeout,
        )

    def engine(self, kind, host, module, args="", extra=(), timeout=50, keep_facts=False):
        cmd = (
            ["ansible", "-i", self.inv, host, "-m", module]
            if kind == "real"
            else [self.ransible, "adhoc", host, "-i", self.inv, "-m", module]
        )
        if args:
            cmd += ["-a", args]
        cmd += list(extra)
        p = self.run(cmd, timeout=timeout)
        obj = extract_json(p.stdout + "\n" + p.stderr)
        if obj is None and p.returncode != 0:
            # one retry for transient ssh/connection hiccups
            p = self.run(cmd, timeout=timeout)
            obj = extract_json(p.stdout + "\n" + p.stderr)
        if obj is None and p.returncode != 0:
            lines = [
                l.strip()
                for l in (p.stdout + "\n" + p.stderr).splitlines()
                if l.strip()
                and not l.strip().startswith(
                    ("[WARNING]", "[ERROR]", "/opt/", "from cryptography")
                )
            ]
            return p.returncode, {"_raw": lines[-1] if lines else ""}
        return p.returncode, norm(obj, keep_facts)

    def cleanup_user_group(self, host, freebsd):
        if freebsd:
            self.ssh(
                host,
                f"pw userdel -n {USER} >/dev/null 2>&1 || true; "
                f"pw groupdel {GROUP} >/dev/null 2>&1 || true; "
                f"rm -f /var/mail/{USER} /var/spool/mail/{USER}",
            )
        else:
            self.ssh(
                host,
                f"id -u {USER} >/dev/null 2>&1 && "
                "(command -v userdel >/dev/null 2>&1 && userdel "
                f"{USER} || deluser {USER}) >/dev/null 2>&1; "
                f"grep -q '^{GROUP}:' /etc/group 2>/dev/null && "
                "(command -v groupdel >/dev/null 2>&1 && groupdel "
                f"{GROUP} || delgroup {GROUP}) >/dev/null 2>&1; "
                f"rm -f /var/mail/{USER} /var/spool/mail/{USER}; true",
            )

    def prep_group(self, host, freebsd):
        if freebsd:
            self.ssh(host, f"pw groupadd -g 4242 -n {GROUP}")
        else:
            p = self.ssh(
                host,
                f"command -v groupadd >/dev/null 2>&1 && groupadd -g 4242 {GROUP} || addgroup -g 4242 {GROUP}",
            )
            if p.returncode != 0:
                raise RuntimeError(f"prep group failed on {host}: {p.stderr}")


def check_pair(failures, label, a, b, show=True):
    if a != b:
        failures.append(label)
        if show:
            note(f"FAIL {label}")
            note("  real: " + json.dumps(a, sort_keys=True)[:1200])
            note("  mine: " + json.dumps(b, sort_keys=True)[:1200])
        return False
    return True


def audit_host(lab: Lab, host: str, failures: list):
    ok_count = 0
    freebsd = host == "freebsd15"
    uname = lab.ssh(host, "uname -s").stdout.strip()
    freebsd = freebsd or uname == "FreeBSD"

    # --- package module matrix ---
    mod, pkg_present, pkg_absent = PACKAGES[host]
    for label, args in [
        ("present existing check", f"name={pkg_present} state=present"),
        ("absent missing check", "name=ransible_nosuchpkg state=absent"),
        ("present missing check", "name=ransible_nosuchpkg state=present"),
        ("absent existing check", f"name={pkg_absent} state=absent"),
    ]:
        a = lab.engine("real", host, mod, args, ["--check"])
        b = lab.engine("ransible", host, mod, args, ["--check"])
        if check_pair(failures, f"{host} {mod} {label}", a, b):
            ok_count += 1
    if host in ("test-debian13", "test-ubuntu2404", "test-ubuntu2604"):
        a = lab.engine("real", host, "apt", "name=zsh state=present", ["--check"])
        b = lab.engine("ransible", host, "apt", "name=zsh state=present", ["--check"])
        if check_pair(failures, f"{host} apt install check", a, b):
            ok_count += 1

    # --- user / group ---
    lab.cleanup_user_group(host, freebsd)
    try:
        a = lab.engine(
            "real", host, "user", f"name={USER} group={MISSING_GROUP} state=present"
        )
        b = lab.engine(
            "ransible", host, "user", f"name={USER} group={MISSING_GROUP} state=present"
        )
        if check_pair(failures, f"{host} user missing group", a, b):
            ok_count += 1

        traces = {}
        for kind in ("real", "ransible"):
            lab.cleanup_user_group(host, freebsd)
            lab.prep_group(host, freebsd)
            trace = [
                lab.engine(
                    kind, host, "group", f"name={GROUP} gid=4242 state=present"
                ),
                lab.engine(
                    kind, host, "group", f"name={GROUP} gid=4242 state=present"
                ),
                lab.engine(
                    kind,
                    host,
                    "user",
                    f"name={USER} uid=4242 group={GROUP} shell=/bin/sh "
                    f"home=/tmp/{USER} create_home=no state=present",
                ),
                lab.engine(
                    kind,
                    host,
                    "user",
                    f"name={USER} uid=4242 group={GROUP} shell=/bin/sh "
                    f"home=/tmp/{USER} create_home=no state=present",
                ),
                lab.engine(
                    kind,
                    host,
                    "user",
                    f"name={USER} shell=/sbin/nologin state=present",
                ),
                lab.engine(kind, host, "user", f"name={USER} state=absent"),
                lab.engine(kind, host, "group", f"name={GROUP} state=absent"),
            ]
            traces[kind] = trace
            lab.cleanup_user_group(host, freebsd)
        if check_pair(failures, f"{host} user/group trace", traces["real"], traces["ransible"]):
            ok_count += 1
    finally:
        lab.cleanup_user_group(host, freebsd)

    # --- service / command error wording ---
    for mod, args, label in [
        ("service", "name=ransible_missing_svc state=started", "service missing"),
        ("command", "ransible_missing_bin_xyz", "command missing binary"),
    ]:
        a = lab.engine("real", host, mod, args)
        b = lab.engine("ransible", host, mod, args)
        if check_pair(failures, f"{host} {label}", a, b):
            ok_count += 1

    if host == "test-alpine324":
        for args, extra in [
            ("name=sshd state=started", []),
            ("name=sshd enabled=yes", ["--check"]),
            ("name=sshd enabled=yes", []),
            ("name=sshd enabled=no", ["--check"]),
        ]:
            a = lab.engine("real", host, "service", args, extra)
            b = lab.engine("ransible", host, "service", args, extra)
            if check_pair(failures, f"{host} service {args} {' '.join(extra)}", a, b):
                ok_count += 1
        tr = {}
        for kind in ("real", "ransible"):
            lab.ssh(host, "rc-service crond start >/dev/null 2>&1 || true")
            tr[kind] = [
                lab.engine(kind, host, "service", f"name=crond state={st}")
                for st in ("stopped", "stopped", "started", "restarted", "started")
            ]
        lab.ssh(
            host,
            "rc-service crond start >/dev/null 2>&1 || true; "
            "rc-update add crond default >/dev/null 2>&1 || true",
        )
        if check_pair(failures, f"{host} service crond transitions", tr["real"], tr["ransible"]):
            ok_count += 1

    # --- hostname facts / check-mode rename ---
    check_hostname_name = host if host != "freebsd15" else "freebsd15"
    for name in (check_hostname_name, f"{host}-renamed"):
        a = lab.engine(
            "real", host, "hostname", f"name={name}", ["--check"], keep_facts=True
        )
        b = lab.engine(
            "ransible", host, "hostname", f"name={name}", ["--check"], keep_facts=True
        )
        if check_pair(failures, f"{host} hostname {name}", a, b):
            ok_count += 1

    # --- known_hosts / authorized_key temp-file traces ---
    key = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIIq4P6gwBK4oJbqeBuwtlt/mGED16N1NOdJH45cTCL6j test@ransible"
    kh_bad = f"name=example.com key='{key}' path=/tmp/ransible_audit_kh"
    kh_ok = f"name=example.com key='example.com {key}' path=/tmp/ransible_audit_kh"
    ak_ok = f"user=root key='{key}' path=/tmp/ransible_audit_ak manage_dir=no"
    for mod, steps, prep in [
        (
            "known_hosts",
            [kh_bad, kh_ok, kh_ok, kh_ok + " state=absent"],
            "rm -f /tmp/ransible_audit_kh",
        ),
        (
            "authorized_key",
            [ak_ok, ak_ok, ak_ok + " state=absent"],
            "rm -f /tmp/ransible_audit_ak",
        ),
    ]:
        traces = {}
        for kind in ("real", "ransible"):
            lab.ssh(host, prep)
            traces[kind] = [lab.engine(kind, host, mod, a) for a in steps]
            lab.ssh(host, prep)
        if check_pair(failures, f"{host} {mod} trace", traces["real"], traces["ransible"]):
            ok_count += 1

    # --- timezone check (valid + invalid) ---
    for name in ("UTC", "Not/AZone"):
        a = lab.engine("real", host, "timezone", f"name={name}", ["--check"])
        b = lab.engine("ransible", host, "timezone", f"name={name}", ["--check"])
        if check_pair(failures, f"{host} timezone {name}", a, b):
            ok_count += 1

    # --- locale_gen check (Debian/Ubuntu) ---
    if host in ("test-debian13", "test-ubuntu2404", "test-ubuntu2604"):
        for args in [
            "name=C.UTF-8 state=present",
            "name=en_US.UTF-8 state=present",
            "name=C.UTF-8 state=absent",
            "name=NoSuch.UTF-8 state=present",
        ]:
            a = lab.engine("real", host, "locale_gen", args, ["--check"])
            b = lab.engine("ransible", host, "locale_gen", args, ["--check"])
            if check_pair(failures, f"{host} locale_gen {args}", a, b):
                ok_count += 1

    # --- apt_repository PPA error matrix (Debian/Ubuntu) ---
    if host in ("test-debian13", "test-ubuntu2404", "test-ubuntu2604"):
        for args in [
            "repo=ppa:deadsnakes/ppa state=present",
            "repo=ppa:invaliduser/notapackage state=present",
            "repo=ppa:deadsnakes/ppa state=absent",
        ]:
            a = lab.engine("real", host, "apt_repository", args, ["--check"])
            b = lab.engine("ransible", host, "apt_repository", args, ["--check"])
            if check_pair(failures, f"{host} apt_repository {args}", a, b):
                ok_count += 1

    # --- mount check-mode matrix ---
    for args in [
        "path=/tmp/x state=absent",
        "path=/tmp/x state=unmounted",
        "path=/tmp/x state=present fstype=ext4",
        "path=/tmp/x state=present src=/dev/sda2 fstype=ext4 opts=rw dump=1 passno=2",
        "path=/tmp/x state=mounted src=/dev/sda2 fstype=ext4 opts=rw dump=1 passno=2",
    ]:
        a = lab.engine("real", host, "mount", args, ["--check"])
        b = lab.engine("ransible", host, "mount", args, ["--check"])
        if check_pair(failures, f"{host} mount {args}", a, b):
            ok_count += 1

    # --- cron trace where crontab exists ---
    if lab.ssh(host, "command -v crontab >/dev/null 2>&1").returncode == 0:
        orig = lab.ssh(host, "crontab -l 2>/dev/null || true").stdout

        def restore_cron():
            if orig.strip():
                lab.ssh(host, "crontab -", inp=orig)
            else:
                lab.ssh(host, "crontab -r 2>/dev/null || true")

        try:
            traces = {}
            for kind in ("real", "ransible"):
                restore_cron()
                traces[kind] = [
                    lab.engine(
                        kind,
                        host,
                        "cron",
                        f"name={CRON} job=/bin/true minute=0 hour=0 state=present",
                    ),
                    lab.engine(
                        kind,
                        host,
                        "cron",
                        f"name={CRON} job=/bin/true minute=0 hour=0 state=present",
                    ),
                    lab.engine(kind, host, "cron", f"name={CRON} state=absent"),
                    lab.engine(kind, host, "cron", f"name={CRON} state=absent"),
                ]
                restore_cron()
            if check_pair(failures, f"{host} cron trace", traces["real"], traces["ransible"]):
                ok_count += 1
            vtrace = {}
            for kind in ("real", "ransible"):
                restore_cron()
                vtrace[kind] = [
                    lab.engine(
                        kind,
                        host,
                        "cronvar",
                        "name=RANSIBLE_AUDIT_VAR value=hello state=present",
                    ),
                    lab.engine(
                        kind,
                        host,
                        "cronvar",
                        "name=RANSIBLE_AUDIT_VAR value=hello state=present",
                    ),
                    lab.engine(
                        kind,
                        host,
                        "cronvar",
                        "name=RANSIBLE_AUDIT_VAR value=world state=present",
                    ),
                    lab.engine(
                        kind,
                        host,
                        "cronvar",
                        "name=RANSIBLE_AUDIT_VAR state=absent",
                    ),
                ]
                restore_cron()
            if check_pair(failures, f"{host} cronvar trace", vtrace["real"], vtrace["ransible"]):
                ok_count += 1
        finally:
            restore_cron()

    # --- reboot/shutdown check mode must never execute ---
    for mod in ("reboot", "community.general.shutdown"):
        a = lab.engine("real", host, mod, "", ["--check"])
        b = lab.engine("ransible", host, mod, "", ["--check"])
        if check_pair(failures, f"{host} {mod} check mode", a, b):
            ok_count += 1

    note(f"OK   {host} ({ok_count} checks)")


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", default=INV_DEFAULT)
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    ap.add_argument("--hosts", default=",".join(HOSTS_DEFAULT))
    ap.add_argument("--workers", type=int, default=4)
    args = ap.parse_args()
    hosts = [h.strip() for h in args.hosts.split(",") if h.strip()]
    lab = Lab(args.inventory, args.ransible)
    failures: list[str] = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as ex:
        futs = [ex.submit(audit_host, lab, h, failures) for h in hosts]
        for fut in futs:
            try:
                fut.result()
            except Exception as exc:  # keep auditing other hosts
                failures.append(f"exception: {exc}")
                note(f"FAIL exception: {exc}")
    if failures:
        note(f"\n{len(failures)} failures: {', '.join(failures[:10])}")
        return 1
    note(f"\n{len(hosts)}/{len(hosts)} hosts matched distro audit matrix")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
