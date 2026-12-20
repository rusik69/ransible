# ransible: 100 improvements (round 7)

Status snapshot (2026-12-20, v0.5.0): 132 supported modules, 54 probe playbooks,
40 container e2e cases, plus the Proxmox OS lab (`tests/proxmox/inventory.ini`,
7 Linux distros + FreeBSD + Windows). Round 6 closed the remaining compatibility
ledger except for items blocked on SELinux hosts or multi-day plugin work.

This round is driven by the first full differential audit across the Proxmox
OS matrix (Debian 13, Ubuntu 24.04, Alpine 3.24, Rocky 9, AlmaLinux 10, Arch,
openSUSE Leap 16, FreeBSD 15) using `tests/tools/lab_facts_audit.py`. Items are
grouped by area; `~~done~~` means landed and verified in this round, `**done**`
means landed earlier and re-verified here.

## A. Cross-distro fact parity — 1–20

1. ~~Interpreter discovery: probe `INTERPRETER_PYTHON_FALLBACK` over the
   connection, emit `discovered_interpreter_python` in `ansible_facts` plus the
   real `[WARNING]: Host '...' is using the discovered Python interpreter...`
   line, expose the warning in the task result that triggered discovery.~~
2. ~~Respect `ansible_python_interpreter` / `ANSIBLE_PYTHON_INTERPRETER` and
   `auto_silent` (no discovery, no warning, no invented fact).~~ Also ported all
   fact helper probes (loadavg, SELinux, statvfs/df mounts, interface order) to
   shell/Rust so targets need no Python; Python runs only when present for
   optional discovery/`ansible_python` metadata.
3. ~~Use the discovered interpreter path for fact gathering and report it as
   `ansible_python.executable` so facts match real Ansible on every distro.~~
4. ~~Skip discovery for implicit localhost (matches real's
   `ansible_playbook_python` behavior).~~
5. ~~Linux distribution facts follow ansible-core 2.22's OSDIST_LIST scan:
   `/etc/redhat-release` for Rocky/AlmaLinux (variety RedHat), `/etc/alpine-release`
   for Alpine, allow-empty `/etc/arch-release` for Archlinux without
   `distribution_file_parsed`, SUSE openSUSE Leap release `0`, Debian best-version
   `13.6` from `/etc/debian_version` with `distribution_minor_version`, and
   `distribution_file_path`/`variety`.~~
6. ~~`ansible_lsb` only from real `lsb_release -a` or `/etc/lsb-release`; never
   synthesize it from `/etc/os-release` (it is `{}` on minimal images).~~
7. ~~Linux `processor_vcpus` = `threads_per_core * processor_count *
   processor_cores` from cpuinfo (not `nproc`, which is affinity-bounded);
   `processor_nproc` stays the affinity count like real.~~
8. ~~`system_capabilities_enforced` flips to `False` with empty capabilities when
   `capsh --print` reports `Current: =ep`.~~
9. ~~`all_ipv4_addresses` excludes `127.*` and `all_ipv6_addresses` excludes
   `::1` like real's Linux network collector.~~
10. ~~Network interface ordering follows real's `/sys/class/net` readdir order;
    interface facts include ethtool features, timestamping modes, hw timestamp
    filters and `phc_index` when `ethtool` is installed.~~
11. ~~`locally_reachable_ips` parses `ip -4/-6 route show table local` (no
    `type local`, works with busybox `ip` on Alpine), keeps only `local` routes
    and dedupes in order.~~
12. ~~FreeBSD network facts via the GenericBsdIfconfig parser: `ifconfig -a`,
    `route -n get [-inet6] default`, FreeBSD media line parsing, per-interface
    facts, `default_ipv4`/`default_ipv6`, `all_ipv4/6_addresses`, `interfaces`.~~
13. ~~FreeBSD hardware facts: `processor` from `dmesg.boot` CPU lines,
    `processor_count` from `hw.ncpu`, memory from `vm.stats.vm.*`, swap from
    `swapinfo -k`, uptime from `kern.boottime`, `/etc/fstab` mounts with
    statvfs sizes.~~
14. ~~FreeBSD `devices` shape (drive -> slice list from `/dev`), `pkg_mgr:
    pkgng`, `service_mgr: bsdinit`, `virtualization_type/role/tech_*` from
    `kern.vm_guest`/`kldstat`, no Linux-only keys (`cmdline`, `lvm`,
    `memory_mb`, `device_links`, `distribution_file_*`, processor extras).~~
15. ~~Linux `mounts` include dump/passno, statvfs block/inode/size fields and
    `uuid: N/A`; real filter (`device` path/`:/`, fstype != none); FreeBSD mounts
    omit `uuid`/dump/passno and keep fstab entries without statvfs data.~~
16. ~~Linux block devices: integer `sectors`, integer partition
    `sectorsize`, `scheduler_mode`, `support_discard` from
    `discard_max_hw_bytes`/`discard_granularity`, `serial` from NVMe sysfs,
    device `links` (ids/labels/masters/paths/uuids), holders from dm names,
    global `device_links.masters` built from sysfs slaves.~~
17. ~~Linux `system_vendor` raw DMI value (no case normalization).~~
18. ~~Linux `user_shell`/`user_dir` from passwd (`getent`/`/etc/passwd`) rather
    than `$SHELL`/`$HOME`, matching real on non-login shells.~~
19. ~~FreeBSD devices drive regex includes `da*` so `/dev/da0` slices appear.~~
20. ~~Add the same key-set + stable-value differential for Windows once the
    replacement win2025 VM is available (currently excluded: ransible fails
    loudly on winrm/psrp; verify the error matrix only).~~ **done (error matrix)**:
    `make lab-windows-audit` verifies SSH reachability of win2025 and loud
    rejection for winrm/psrp/`win_ping`/`ansible.windows.win_ping`. Real Ansible
    facts over SSH need Python on the target and its winrm path needs pywinrm
    (absent in the lab), so Windows fact differential stays out of scope.

## B. Distro-specific fact detail — 21–30

21. SELinux enforcing facts (`ansible_selinux.status: enabled`) on a real
    SELinux host (blocked: lab has no `/sys/fs/selinux`).
22. `stat.get_selinux_context` real secontext value on a SELinux host.
23. openSUSE Zypper repositories facts / `zypper` module parity audit.
24. Arch `pacman` module idempotence diff on the Arch lab host (query/upgrade/
    remove/check).
25. Fedora/RHEL 10 containers in the lab for newer Python/dnf5 coverage.
26. Ubuntu 26.04 container once available for Python 3.14/dnf? coverage.
27. Alpine busybox applet parity audit (`service`, `mount`, `cron`, `user`,
    `group`) via `tests/tools/busybox_parity.sh` extended to lab hosts.
28. ~~FreeBSD pkg/rc.conf/service module differential on `freebsd15`.~~
    **done**: `make lab-freebsd-audit` compares package/service/mount facts,
    pkgng, sysrc, service enable/start, user/group, cron/cronvar and mount.
29. macOS fact key/value drift check in CI (existing keyset test only checks
    keys; add stable-value comparison).
30. ~~Fact subset filtering (`gather_subset` combinations) differential per distro.~~
    **done**: `make lab-subset-audit` matches 8/8 hosts for 6 subset expressions.

## C. Interpreter discovery follow-ups — 31–40

31. ~~`INTERPRETER_PYTHON` / `interpreter_python` config-file source support.~~
    **done**: `[defaults] interpreter_python` + `ANSIBLE_PYTHON_INTERPRETER` via `Config`.
32. ~~`ansible_interpreter_python_fallback` list precedence from inventory/play vars.~~
    **done**: accepts list or comma-separated string and overrides the default list.
33. ~~Warning once per host per run across multiple plays and delegated hosts.~~
    **done**: per-host discovery cache on `Runner` (plus reuse from facts); verified
    two-play playbook prints the warning once like real.
34. ~~Missing-interpreter warning wording when no candidate exists.~~
    **done**: emits real's `No python interpreters found for host 'x' (tried [...])`
    warning and continues Python-free.
35. ~~Discovery with become enabled (`sudoable=False` parity) verified under sudo.~~
    **done**: discovery runs on the bare connection before become wrapping.
36. ~~Discovery output in JSON/oneline callbacks (`warnings` result field).~~
    **done**: JSON events keep `warnings`; terse/default displays strip them like real's
    `_dump_results` (warnings print via the `[WARNING]` channel).
37. Discovery for `python2` / `ansible_python_interpreter` explicit-path tests.
38. ~~`discovered_interpreter_python` preserved across `meta: clear_facts`
    (matches real or document).~~ **done**: `clear_facts` empties `ansible_facts`
    while the runner cache keeps the interpreter; real/rb warning count matches.
39. ~~Failure mode/error text when explicit `ansible_python_interpreter` is not
    executable.~~ **documented divergence**: ransible never executes Python, so an
    explicit nonexistent interpreter is accepted and modules/facts still run.
40. Fact caching persists `discovered_interpreter_python`.

## D. Linux distro module matrix — 41–60

41. Debian/Ubuntu: apt/builtin parity for install/remove/upgrade/autoremove,
    cache_valid_time, policy_rc_d, deb822_repository on fresh lab containers.
42. Debian: `apt_repository` PPA key handling error matrices.
43. Ubuntu: `snap` and `apt` interaction on 24.04.
44. Alpine: `apk` module install/upgrade/remove/virtual packages differential.
45. Alpine: OpenRC service enable/disable/restart/status differential.
46. Rocky 9: `dnf` module (present/absent/latest, enablerepo/disablerepo,
    nobest, security updates, group install) on real dnf4/dnf5 host.
47. AlmaLinux 10: dnf5 module parity (already dnf-mod e2e container).
48. Arch: `pacman` module (name/state/update_cache/upgrade_extra_args).
49. openSUSE Leap 16: `zypper` module (name/state/recommends/refresh).
50. RHEL-family: `firewalld`/`service_facts`/`package_facts` on lab hosts.
51. Debian-family: `hostname`, `timezone`, `locale_gen` differential.
52. Alpine: `hostname`, `timezone`, `cron` busybox differential.
53. ~~`service_facts`/`sysvinit`/`openrc`/`systemd` service_mgr detection matrix.~~
    **done**: service_mgr facts match real on all 8 lab hosts (systemd, openrc,
    bsdinit); `service_facts` exercised on all Linux lab hosts.
54. `user`/`group` module (create/lock/shell/home/groups/remove) across all
    Linux lab distros.
55. `cron`/`cronvar`/`at` module across distros with cron installed.
56. `authorized_key`/`known_hosts` on all lab hosts.
57. `reboot`/`wait_for_connection` behavior on non-systemd (Alpine OpenRC, FreeBSD).
58. `mount`/`fstab`/`swap` on Linux and FreeBSD.
59. `filesystem`/`lvg`/`lvol` on lab hosts with loop devices.
60. `reboot`/shutdown module safety: check mode must never reboot.

## E. BSD & macOS coverage — 61–68

61. ~~FreeBSD `pkgng` module install/remove/audit differential.~~ **done**:
    native `pkgng` (community.general) with present/latest/absent, check mode,
    update/cached/globs, autoremove and exact result keys; verified install,
    idempotence, remove, absent/check-mode against community.general on FreeBSD 15.
62. ~~FreeBSD `service` (rc.conf + rc.d) differential.~~ **done**: FreeBSD
    `pw`/sysrc path for enabled/disabled (rcvar discovery + sysrc verification),
    onestart/onestop/onereload/onestatus state handling, check-mode early return
    and `enabled`/`state`/`name` result keys match real.
63. ~~FreeBSD `sysrc`, `user`/`group`, `cron`, `mount`, `fstab` differential.~~
    **done**: `sysrc` (present/absent/value_present/value_absent, jail/path/delim),
    FreeBSD `user` (pw/chpass, groups lookup, lock, create/modify/delete) and
    `group` (pw groupadd/mod/del), cron/cronvar result shape, FreeBSD
    `mount_facts` (mount_points/aggregate_mounts/ansible_context/statfs) and
    `mount` fstab logical comparison + result keys all match real in
    `make lab-freebsd-audit`.
64. ~~FreeBSD `pkg` facts / `package_facts` support check.~~ **done**:
    `package_facts` detects `pkg` on FreeBSD and parses `pkg query` fields
    (version/revision/port_epoch types, origin, installed, automatic, arch,
    category, prefix, vital); 501 installed packages match real exactly.
    `service_facts` FreeBSD path uses `service -e` + describe/status and matches
    all 32 services (including real's `pid: N/A` quirk and unknown-only rows).
65. ~~FreeBSD `jail` connection plugin (explicit unsupported or implement).~~
    **done (explicit unsupported)**: `ansible_connection=jail` fails loudly with
    `unsupported connection plugin 'jail'`; real's jail plugin also fails on the
    controller because `jls` is absent.
66. macOS `homebrew`/`launchctl` service module integration test expansion.
67. macOS facts stable-value differential vs real in CI.
68. BSD network facts on OpenBSD/NetBSD (document/gate explicitly if unsupported).

## F. Lab audit harnesses — 69–80

69. ~~Commit `tests/tools/lab_facts_audit.py` (key set + stable value diff,
    volatile/mount-counter sets normalized) and make it the facts regression
    gate.~~ **done**: 8/8 lab hosts match.
70. ~~Extend the lab audit to run a module matrix playbook (command/file/copy/
    lineinfile/stat/find/slurp/template) via both engines and diff JSON lines.~~
    **done**: `tests/tools/lab_module_audit.py`; 8/8 hosts match summaries.
71. ~~Add `make lab-audit` target that builds and runs the fact + module audits.~~
    **done**: `make lab-audit`, `make lab-module-audit`, `make lab-subset-audit`.
72. ~~Check-mode differential across the lab distro matrix.~~
    **done**: check-mode playbook asserts changed flags and untouched remote state on
    8/8 hosts in `lab_module_audit.py`.
73. ~~Idempotence second-run differential across lab hosts.~~
    **done**: module matrix runs twice per engine; second run `changed=0` on 8/8 hosts.
74. Error-wording differential for missing package/service/binary per distro.
75. ~~`gather_subset` differential across all distro families.~~
    **done**: `make lab-subset-audit` (6 subset expressions × 8 hosts).
76. ~~Raw `ansible` adhoc output parity for `ping`/`command`/`setup` per distro
    (currently adhoc minimal output includes `ansible_parsed`/`warnings`
    keys real adhoc omits — track and align).~~ **done**: terse renderer strips
    `ansible_parsed`/`warnings`; ping adhoc output matches real.
77. ~~Differential for `ansible-inventory --list/--graph` on the lab inventory.~~
    **done**: `lab_module_audit.py` diffs `--list` JSON; `--graph`/`--yaml --list`
    verified identical.
78. Capture lab fact snapshots as golden files for offline regression.
79. Nightly lab job: run `lab_facts_audit.py` and module matrix on schedule.
80. Lab container rebuild script for reproducible fresh OS images.

## G. Engine, output and CLI — 81–90

81. ~~`ansible_parsed` in adhoc minimal output: strip internal keys like real's
    minimal callback (see item 76).~~ **done**.
82. `--step` interactive prompt parity.
83. Ctrl-C 99 + handler flush semantics.
84. ~~`vars_prompt` support (identified in PLAN round A gaps).~~ **done**
    (implemented earlier, probe `vars_prompt`).
85. ~~`_SECRETS_INPUT_FILES` config support.~~ **done** (`src/secrets.rs`,
    `_ANSIBLE_SECRETS_INPUT_FILES`, config dump line).
86. `no_log` option values real-value retention on privilege-capable module.
87. `ansible-playbook --help` / `ransible man` text parity for shared flags.
88. ~~Shell completions updated for new flags (vault-id forms, server flags).~~
    **done**: clap_complete output includes vault-id / become-flags / server flags.
89. Callback `dense` and community.general unixy/selective/actionable.
90. Config dump plugin sections (round 6 item 5) + CLI source annotations (item 6).

## H. Modules, server, performance, docs — 91–100

91. `community.general` open modules: `xml`, `json_query`, `sysrc`, `zfs`,
    `zpool`, `sysupgrade`, `pkgng`, `opkg`, `portage`, `slackpkg`, `xbps`.
92. `ansible.utils.validate` JSON-schema filter.
93. `community.general` lookups: `dig`, `random_pet`, `passwordstore`,
    `keyring`, `merge_variables`, `dependent`; filters `to_prettytable`,
    `hashids_*`.
94. Kubernetes/docker/podman plugin matrix completion (podman_pod/play, k8s
    wait/diff).
95. Server: OIDC/LDAP end-to-end CI containers, RBAC/audit polish.
96. UI: job-event drill-down, workflow visual editor, Playwright e2e.
97. Performance: lazy `hostvars`/`resolve_vars` caching; benchmark 1/50/500.
98. Fact-gathering parallelism (bounded) and measured speedup.
99. ~~README/docs refresh: remove stale "not yet supported" list, document
    interpreter discovery, lab audit workflow, supported OS matrix.~~ **done**:
    README + PLAN + COMPATIBILITY round 7 updated.
100. Release v0.6.0 with round-7 notes, all-target build check and security scan.
