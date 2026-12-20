#!/usr/bin/env python3
"""Differential module-matrix audit across the Proxmox OS lab.

Runs a portable module playbook (file/copy/template/lineinfile/stat/slurp/find/
command/shell/assert/fetch) through real Ansible and ransible on every host in
the pattern, compares the per-host JSON summary produced by both engines, and
asserts a second run is idempotent (changed=0).

Usage:
    python3 tests/tools/lab_module_audit.py
    python3 tests/tools/lab_module_audit.py --pattern linux --inventory tests/proxmox/inventory.ini
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time


PLAYBOOK = r"""---
- hosts: __PATTERN__
  gather_facts: false
  vars:
    matrix_dir: /tmp/ransible-lab-matrix
  tasks:
    - name: clean previous tree
      file: {path: "{{ matrix_dir }}", state: absent}
    - name: create directory
      file: {path: "{{ matrix_dir }}", state: directory, mode: "0755"}
      register: r_dir
    - name: copy content
      copy: {dest: "{{ matrix_dir }}/f.txt", content: "hello\n"}
      register: r_copy
    - name: template file
      template: {src: "tpl.j2", dest: "{{ matrix_dir }}/t.txt"}
      register: r_tpl
    - name: edit line
      lineinfile: {path: "{{ matrix_dir }}/f.txt", line: "world"}
      register: r_line
    - name: stat file
      stat: {path: "{{ matrix_dir }}/f.txt"}
      register: r_stat
    - name: slurp file
      slurp: {src: "{{ matrix_dir }}/f.txt"}
      register: r_slurp
    - name: find files
      find: {paths: "{{ matrix_dir }}", patterns: "*.txt"}
      register: r_find
    - name: command echo
      command: echo hi
      changed_when: false
      register: r_cmd
    - name: shell pipeline
      shell: "printf 'a\\nb\\n' | wc -l"
      changed_when: false
      register: r_shell
    - name: check expectations
      assert:
        that:
          - r_dir.changed
          - r_copy.changed
          - r_tpl.changed
          - r_line.changed
          - r_stat.stat.exists
          - r_stat.stat.isreg
          - r_stat.stat.size == 12
          - (r_slurp.content | length) > 0
          - r_find.matched == 2
          - r_cmd.stdout == "hi"
          - r_shell.stdout | trim == "2"
    - name: write summary on target
      copy:
        dest: "{{ matrix_dir }}/summary.json"
        content: "{{ {
          'dir_changed': r_dir.changed,
          'copy_changed': r_copy.changed,
          'tpl_changed': r_tpl.changed,
          'line_changed': r_line.changed,
          'stat_exists': r_stat.stat.exists,
          'stat_size': r_stat.stat.size,
          'stat_mode': r_stat.stat.mode,
          'slurp_len': r_slurp.content | length,
          'find_matched': r_find.matched,
          'find_files': r_find.files | map(attribute='path') | map('basename') | sort,
          'cmd_rc': r_cmd.rc,
          'cmd_stdout': r_cmd.stdout,
          'shell_stdout': r_shell.stdout | trim
        } | to_json }}"
    - name: fetch summary
      fetch:
        src: "{{ matrix_dir }}/summary.json"
        dest: "{{ local_out }}/{{ inventory_hostname }}.json"
        flat: true
    - name: cleanup target tree
      file: {path: "{{ matrix_dir }}", state: absent}
"""

TEMPLATE = "templated={{ 6 * 7 }}\n"

CHECK_PLAYBOOK = r"""---
- hosts: __PATTERN__
  gather_facts: false
  vars:
    check_dir: /tmp/ransible-lab-check
  tasks:
    - name: ensure clean
      file: {path: "{{ check_dir }}", state: absent}
    - name: create directory (check)
      file: {path: "{{ check_dir }}", state: directory, mode: "0755"}
      register: c_dir
    - name: copy file (check)
      copy: {dest: "{{ check_dir }}/f.txt", content: "hello\n"}
      register: c_copy
    - name: stat file (check)
      stat: {path: "{{ check_dir }}/f.txt"}
      register: c_stat
    - name: stat directory (check)
      stat: {path: "{{ check_dir }}"}
      register: c_dstat
    - name: check-mode contract
      assert:
        that:
          - c_dir.changed
          - c_copy.changed
          - not c_stat.stat.exists
          - not c_dstat.stat.exists
"""


def run(cmd, env, allow_fail=False):
    proc = subprocess.run(cmd, env=env, text=True, capture_output=True)
    if proc.returncode != 0 and not allow_fail:
        sys.stderr.write(f"command failed ({proc.returncode}): {' '.join(cmd)}\n")
        sys.stderr.write(proc.stdout[-3000:] + proc.stderr[-3000:])
        raise SystemExit(2)
    return proc


def recap_changed(stdout: str) -> dict[str, int]:
    out = {}
    for line in stdout.splitlines():
        m = re.match(r"^(\S+)\s+:\s+ok=\d+.*changed=(\d+)", line)
        if m:
            out[m.group(1)] = int(m.group(2))
    return out


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--inventory", default="tests/proxmox/inventory.ini")
    ap.add_argument("--pattern", default="linux:freebsd")
    ap.add_argument("--ransible", default=os.environ.get("RANSIBLE_BIN", "target/debug/ransible"))
    ap.add_argument("--ansible", default=os.environ.get("ANSIBLE_BIN", "ansible-playbook"))
    ap.add_argument("--keep", action="store_true")
    args = ap.parse_args()

    ransible = os.path.abspath(args.ransible)
    if not os.path.exists(ransible):
        sys.stderr.write(f"ransible binary not found: {ransible}\n")
        return 2
    work = tempfile.mkdtemp(prefix="ransible-lab-modules-")
    pb = os.path.join(work, "matrix.yml")
    with open(pb, "w") as fh:
        fh.write(PLAYBOOK.replace("__PATTERN__", args.pattern))
    with open(os.path.join(work, "tpl.j2"), "w") as fh:
        fh.write(TEMPLATE)

    env = dict(os.environ)
    env["ANSIBLE_STDOUT_CALLBACK"] = "minimal"
    env["ANSIBLE_NOCOLOR"] = "1"
    env["NO_COLOR"] = "1"

    results = {}
    failures = 0
    try:
        for engine, cmd0 in (
            ("real", [args.ansible]),
            ("mine", [ransible, "playbook"]),
        ):
            out_dir = os.path.join(work, f"out-{engine}")
            os.makedirs(out_dir, exist_ok=True)
            base = [*cmd0, pb, "-i", args.inventory, "-e", f"local_out={out_dir}"]
            first = run(base, env, allow_fail=True)
            # second run must be idempotent (changed=0)
            second = run(base, env, allow_fail=True)
            recaps = recap_changed(second.stdout)
            bad_idem = {h: c for h, c in recaps.items() if c != 0}
            if first.returncode != 0 or second.returncode != 0 or bad_idem:
                failures += 1
                print(f"FAIL {engine} playbook run (rc={first.returncode}/{second.returncode}, non-idempotent={bad_idem})")
                print(first.stdout[-2500:])
                print(second.stdout[-2500:])
            results[engine] = {}
            for fn in sorted(os.listdir(out_dir)):
                if fn.endswith(".json"):
                    with open(os.path.join(out_dir, fn)) as fh:
                        results[engine][fn[:-5]] = json.load(fh)

        # Check-mode contract: both engines report changes and leave no state.
        check_pb = os.path.join(work, "check.yml")
        with open(check_pb, "w") as fh:
            fh.write(CHECK_PLAYBOOK.replace("__PATTERN__", args.pattern))
        for engine, cmd0 in (
            ("real", [args.ansible]),
            ("mine", [ransible, "playbook"]),
        ):
            cp = run(
                [*cmd0, check_pb, "-i", args.inventory, "--check", "--diff"],
                env,
                allow_fail=True,
            )
            if cp.returncode != 0:
                failures += 1
                print(f"FAIL {engine} check-mode playbook (rc={cp.returncode})")
                print(cp.stdout[-2000:])

        # Inventory --list JSON parity (when ansible-inventory is installed).
        if shutil.which("ansible-inventory"):
            ri = run(
                ["ansible-inventory", "-i", args.inventory, "--list"],
                env,
                allow_fail=True,
            )
            mi = run(
                [ransible, "inventory", "--list", "-i", args.inventory],
                env,
                allow_fail=True,
            )
            try:
                if ri.returncode != 0 or mi.returncode != 0 or json.loads(ri.stdout) != json.loads(mi.stdout):
                    failures += 1
                    print("FAIL inventory --list parity")
                else:
                    print("OK   inventory --list parity")
            except json.JSONDecodeError:
                failures += 1
                print("FAIL inventory --list parity (invalid JSON)")

        hosts = sorted(set(results["real"]) & set(results["mine"]))
        skipped = sorted(set(results["real"]) ^ set(results["mine"]))
        for h in skipped:
            print(f"SKIP {h} (summary from only one engine)")
        for h in hosts:
            if results["real"][h] == results["mine"][h]:
                print(f"OK   {h}")
            else:
                failures += 1
                print(f"FAIL {h}")
                for k in sorted(set(results["real"][h]) | set(results["mine"][h])):
                    a = results["real"][h].get(k)
                    b = results["mine"][h].get(k)
                    if a != b:
                        print(f"  {k}: real={a!r} mine={b!r}")
        print(f"\n{len(hosts) - sum(1 for h in hosts if results['real'][h] != results['mine'][h])}/{len(hosts)} hosts matched module matrix + idempotence + check-mode + inventory")
        return 1 if failures else 0
    finally:
        if args.keep:
            print(f"kept workdir {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
