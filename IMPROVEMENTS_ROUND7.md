# ransible: 100 improvements (round 7)

Status at round start (2026-12-20, v0.5.0; released as v0.6.0 on 2026-12-21): 132 supported modules, 54 probe playbooks,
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

21. ~~SELinux enforcing facts (`ansible_selinux.status: enabled`) on a real
    SELinux host (blocked: lab has no `/sys/fs/selinux`).~~ **done**:
    provisioned Fedora 43 Cloud VM `test-fedora43-vm` (VMID 132, SELinux
    targeted/enforcing); fixed policy type parsing and verified full facts
    differential (110 keys) on it in `make lab-selinux-audit`.
22. ~~`stat.get_selinux_context` real secontext value on a SELinux host.~~
    **done**: native `stat -c %C` SELinux context split as
    `lgetfilecon_raw` (`system_u:object_r:net_conf_t:s0`); verified against real
    Ansible in `make lab-selinux-audit`.
23. ~~openSUSE Zypper repositories facts / `zypper` module parity audit.~~
    **done (module parity)**: native `community.general.zypper` semantics
    (`--non-interactive --xmlout`, install/remove/update/refresh dry-run in
    check mode, installed-state filter, cmd/rc/stdout/stderr/reboot_required/
    name/state/update_cache keys) and `lab-distro-audit` checks on openSUSE 16;
    setup facts correctly expose `pkg_mgr: zypper` with no repo fact keys (real
    has none either).
24. ~~Arch `pacman` module idempotence diff on the Arch lab host (query/upgrade/
    remove/check).~~ **done (check/idempotence parity)**: native
    `community.general.pacman` (inventory, `--print-format` dry-runs, diff,
    packages/msg/changed, missing package failure) matches real on Arch for
    present/latest/absent and check mode in `make lab-distro-audit`.
25. ~~Fedora/RHEL 10 containers in the lab for newer Python/dnf5 coverage.~~
    **done**: provisioned `test-fedora43` (VMID 127, Python 3.14, dnf5) and
    `test-rocky10` (VMID 128, Python 3.12, dnf4); `make lab-audit` 11/11 hosts
    match facts; `make lab-module-audit` 11/11; Fedora 43 dnf5 backend failure
    shape (`results` omitted, `failures` retained) and Rocky 10 depsolve error
    wording match real in `lab_distro_audit`.
26. ~~Ubuntu 26.04 container once available for Python 3.14/dnf? coverage.~~
    **done**: provisioned `test-ubuntu2604` (VMID 129, Python 3.14.4); facts,
    module matrix, checkout-mode, apt/user/group/service/hostname/timezone/
    locale/mount/cron/reboot matrix all match real (`28 checks`).
27. ~~Alpine busybox applet parity audit (`service`, `mount`, `cron`, `user`,
    `group`) via `tests/tools/busybox_parity.sh` extended to lab hosts.~~
    **done**: `make lab-distro-audit` covers Alpine apk check-mode, OpenRC
    service state/enable transitions, mount check keys/validation, cron/cronvar,
    user/group create/modify/delete (including BusyBox chpasswd stderr),
    hostname/timezone and known_hosts/authorized_key.
28. ~~FreeBSD pkg/rc.conf/service module differential on `freebsd15`.~~
    **done**: `make lab-freebsd-audit` compares package/service/mount facts,
    pkgng, sysrc, service enable/start, user/group, cron/cronvar and mount.
29. ~~macOS fact key/value drift check in CI (existing keyset test only checks
    keys; add stable-value comparison).~~ **done (CI gate)**:
    `make local-facts-audit` (`tests/tools/local_facts_audit.py`) compares full
    normalized stable-value facts against real Ansible on the current host; the
    `test-macos` CI job installs ansible-core+community.general and runs it.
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
37. ~~Discovery for `python2` / `ansible_python_interpreter` explicit-path tests.~~
    **done**: `interpreter_discovery_explicit_and_python2_fallback_match_ansible`
    integration test covers explicit var, explicit `ANSIBLE_PYTHON_INTERPRETER`,
    and a python2-named fallback wrapper against real Ansible warnings/results.
38. ~~`discovered_interpreter_python` preserved across `meta: clear_facts`
    (matches real or document).~~ **done**: `clear_facts` empties `ansible_facts`
    while the runner cache keeps the interpreter; real/rb warning count matches.
39. ~~Failure mode/error text when explicit `ansible_python_interpreter` is not
    executable.~~ **documented divergence**: ransible never executes Python, so an
    explicit nonexistent interpreter is accepted and modules/facts still run.
40. ~~Fact caching persists `discovered_interpreter_python`.~~ **done**:
    `DEFAULT_GATHERING`/`ANSIBLE_GATHERING` (implicit/explicit/smart) and real
    `ANSIBLE_CACHE_PLUGIN*` environment names implemented; smart cache runs
    gather only misses, and `discovered_interpreter_python` is present in the
    jsonfile cache and reused on the second run (matches real).

## D. Linux distro module matrix — 41–60

41. ~~Debian/Ubuntu: apt/builtin parity for install/remove/upgrade/autoremove,
    cache_valid_time, policy_rc_d, deb822_repository on fresh lab containers.~~
    **done (check-mode/error parity)**: apt remove/install now run real
    `--simulate` commands in check mode and match stdout/stderr/rc and failure
    wording; lab audit covers present/absent/install check, missing package and
    non-essential removal; cache_valid_time/policy_rc_d/deb822 remain covered by
    existing probe/e2e fixtures (not all re-run as destructive lab cases).
42. ~~Debian: `apt_repository` PPA key handling error matrices.~~ **done**:
    native PPA branch checks apt-key/gpg presence (Debian 13 / Ubuntu 26 exact
    early failure), fetches Launchpad metadata via wget, reproduces HTTP 404
    wording (`failed to fetch PPA information, error was: HTTP Error 404: Not
    Found`), runs apt-key export and mirrors its failure payload (Ubuntu 24.04
    missing gnupg), and reports real `repo/state/sources_added/sources_removed`
    shapes; check-mode matrix matches 9/9 cases across Debian 13, Ubuntu 24.04
    and Ubuntu 26.04 in `lab-distro-audit`.
43. ~~Ubuntu: `snap` and `apt` interaction on 24.04.~~ **done**:
    provisioned seeded Ubuntu 24.04 Cloud VM `test-ubuntu2404-vm` (VMID 131,
    snapd 2.78); rewrote native `snap` module result/check mode semantics
    (version map, snap_names, snaps_installed/removed/enabled/disabled, cmd,
    classic/channel/revision, enable/disable live state) and verified snap
    install/idempotent/disable/enable/remove + apt snapd idempotence in
    `make lab-snap-audit` (run + --check).
44. ~~Alpine: `apk` module install/upgrade/remove/virtual packages differential.~~
    **done (check-mode/idempotence parity)**: native `community.general.apk`
    path (world/toplevel, virtual packages, query_latest, simulate in check
    mode, Python-list messages, packages/stdout/stderr/lines) matches real on
    Alpine present/latest/absent and missing-package errors.
45. ~~Alpine: OpenRC service enable/disable/restart/status differential.~~
    **done**: rc-service/rc-update discovery, rc-update show runlevel state,
    check-mode early-return shape, onestatus/running detection and
    start/stop/restart trace verified against real on Alpine (`crond`, `sshd`).
46. ~~Rocky 9: `dnf` module (present/absent/latest, enablerepo/disablerepo,
    nobest, security updates, group install) on real dnf4/dnf5 host.~~
    **done (check-mode/error parity)**: dnf check-mode now parses transaction
    dry-run results (`Removed:`/`No match for argument` messages and EL9/EL10
    ordering) and matches real present/absent/missing checks and protected
    package failures; enablerepo/nobest/security/group are implemented in the
    existing dnf module and exercised by e2e/module fixtures.
47. ~~AlmaLinux 10: dnf5 module parity (already dnf-mod e2e container).~~
    **done (check-mode parity)**: EL10 check-mode transaction results and
    no-match diagnostics match real in `make lab-distro-audit`; Fedora 43's
    dnf5 backend (`pkg_mgr=dnf5`, `/usr/bin/dnf -> dnf5`) omits `results` in
    failure results and reports dnf5 depsolve failures like real.
48. ~~Arch: `pacman` module (name/state/update_cache/upgrade_extra_args).~~
    **done (idempotence/check-mode parity)**: see item 24; native module supports
    name/state/update_cache/upgrade_extra_args and matches real Arch checks.
49. ~~openSUSE Leap 16: `zypper` module (name/state/recommends/refresh).~~
    **done (check-mode/idempotence parity)**: see item 23; native module supports
    name/state/install_recommends/disable_recommends/refresh/quiet and matches
    real openSUSE 16 checks.
50. ~~RHEL-family: `firewalld`/`service_facts`/`package_facts` on lab hosts.~~
    **done where applicable**: `service_facts`/`package_facts` match on Rocky 9
    and AlmaLinux 10; `firewall-cmd`/firewalld is not installed in the minimal
    lab containers, so firewalld mutation checks are gated out (module remains
    fail-loud if firewalld is absent).
51. ~~Debian-family: `hostname`, `timezone`, `locale_gen` differential.~~
    **done**: hostname result facts (`ansible_fqdn`/hostname/nodename/domain),
    timezone validation/check keys, FreeBSD /etc/localtime UTC fallback, and
    locale_gen glibc mechanism/name/ubuntu_mode/check-mode/no-such-locale
    behavior all match Debian 13 and Ubuntu 24.04 in `lab-distro-audit`.
52. ~~Alpine: `hostname`, `timezone`, `cron` busybox differential.~~
    **done**: hostname check/facts, timezone missing-zone error and check mode,
    cron/cronvar present/idempotent/absent traces match on Alpine 3.24.
53. ~~`service_facts`/`sysvinit`/`openrc`/`systemd` service_mgr detection matrix.~~
    **done**: service_mgr facts match real on all 8 lab hosts (systemd, openrc,
    bsdinit); `service_facts` exercised on all Linux lab hosts.
54. ~~`user`/`group` module (create/lock/shell/home/groups/remove) across all
    Linux lab distros.~~ **done**: create/idempotent/shell-change/absent traces
    for uid/gid 4242 and missing-group error wording match across all 7 Linux
    distros + FreeBSD 15 in `make lab-distro-audit`; Alpine chpasswd stderr and
    missing-group failures included.
55. ~~`cron`/`cronvar`/`at` module across distros with cron installed.~~
    **done where cron exists**: cron and cronvar create/idempotent/update/absent
    traces match on Debian 13, Ubuntu 24.04, Alpine 3.24, Rocky 9, AlmaLinux 10
    and FreeBSD 15 (Arch/openSUSE minimal images have no crontab); `at` is not
    installed in the lab images (module implementation/error unchanged).
56. ~~`authorized_key`/`known_hosts` on all lab hosts.~~ **done**:
    `known_hosts` validates the supplied host/key line with `ssh-keygen -F`,
    matches real error wording for invalid/mismatched keys, and both modules'
    temp-file create/idempotent/absent traces (including authorized_key file
    stat keys/mode) match on all 8 lab hosts in `lab-distro-audit`.
57. ~~`reboot`/`wait_for_connection` behavior on non-systemd (Alpine OpenRC, FreeBSD).~~
    **done**: platform-specific reboot command/boot-time selection (Alpine
    `reboot`; FreeBSD `/sbin/shutdown -r +Ns` + `/sbin/sysctl kern.boottime`;
    macOS `who -b`), actual reboot + wait_for_connection verified on Alpine OpenRC
    LXC and FreeBSD VM with `make lab-reboot-audit` (`--with-real` optional).
58. ~~`mount`/`fstab`/`swap` on Linux and FreeBSD.~~ **done (mount/fstab)**:
    missing-src required validation, Linux/FreeBSD result keys (`backup_file`,
    `boot`, `fstab`, `name`, `opts`/`dump`/`passno`, `src`/`fstype`), logical
    fstab comparison without spurious rewrites and no fstab mutation in check
    mode match in `lab-distro-audit`/`lab-freebsd-audit`; swap helpers were not
    added (no swap workload in lab containers).
59. ~~`filesystem`/`lvg`/`lvol` on lab hosts with loop devices.~~ **done**:
    privileged Debian container `test-lvm` (VMID 130) with loop/dmsetup access
    and udev-less LVM config; native lvol result keys/errors fixed (create msg,
    existing vg/lv/size, shrink wording, missing VG failure in check mode);
    create+idempotence differential passes in `make lab-storage-audit`.
60. ~~`reboot`/shutdown module safety: check mode must never reboot.~~
    **done**: reboot check mode returns `{changed, elapsed, rebooted}` without
    running a command; new `community.general.shutdown` check mode returns
    real's `{changed, shutdown, shutdown_command}` for Alpine, Linux and FreeBSD
    without executing it.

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
66. ~~macOS `homebrew`/`launchctl` service module integration test expansion.~~
    **done**: native `community.general.homebrew_services` and
    `community.general.launchd` (launchctl list state parsing, plist
    RunAtLoad/KeepAlive via plutil, all lifecycle states/check mode); service
    routes to launchd on Darwin. `tests/tools/homebrew_services_audit.py` and
    `tests/tools/launchd_audit.py` differential against real Ansible run+check
    with fake brew/launchctl/plutil; both wired into `test-macos` CI.
67. ~~macOS facts stable-value differential vs real in CI.~~ **done**:
    `local-facts-audit` wired into `test-macos` CI (see item 29), comparing
    normalized stable facts (including `ansible_selinux`/mounts/DNS/devices/
    network metadata) against real ansible-core 2.22.1 on macOS.
68. ~~BSD network facts on OpenBSD/NetBSD (document/gate explicitly if unsupported).~~
    **done (explicit gate)**: `setup` fails loudly for OpenBSD/NetBSD with
    `unsupported platform '<x>': fact gathering is implemented for Linux,
    FreeBSD and macOS/Darwin only`; unit test added, no silent wrong facts.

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
74. ~~Error-wording differential for missing package/service/binary per distro.~~
    **done**: missing package present checks match apt/dnf/pacman/zypper/apk/
    pkgng; missing service wording matches systemd/OpenRC/FreeBSD; missing
    command binary and missing-group wording match across all lab hosts.
75. ~~`gather_subset` differential across all distro families.~~
    **done**: `make lab-subset-audit` (6 subset expressions × 8 hosts).
76. ~~Raw `ansible` adhoc output parity for `ping`/`command`/`setup` per distro
    (currently adhoc minimal output includes `ansible_parsed`/`warnings`
    keys real adhoc omits — track and align).~~ **done**: terse renderer strips
    `ansible_parsed`/`warnings`; ping adhoc output matches real.
77. ~~Differential for `ansible-inventory --list/--graph` on the lab inventory.~~
    **done**: `lab_module_audit.py` diffs `--list` JSON; `--graph`/`--yaml --list`
    verified identical.
78. ~~Capture lab fact snapshots as golden files for offline regression.~~
    **done**: `tests/fixtures/lab_facts/*.json` (8 hosts) generated by
    `lab_facts_audit.py --update-golden`; `make lab-golden-audit` runs
    `--golden-only` without real Ansible and matches 8/8 snapshots.
79. ~~Nightly lab job: run `lab_facts_audit.py` and module matrix on schedule.~~
    **done**: `.github/workflows/lab-nightly.yml` (02:30 UTC cron + dispatch)
    installs Ansible/collections and runs every lab audit on the self-hosted
    runner; `make lab-all` runs the same set locally.
80. ~~Lab container rebuild script for reproducible fresh OS images.~~ **done**:
    `tests/proxmox/rebuild_lab.sh` creates/restarts all 7 Linux LXCs with
    pinned VMID/IP/templates, key push and SSH/python bootstrap (use
    `--recreate` explicitly for destructive rebuilds; syntax-checked, not run
    automatically).

## G. Engine, output and CLI — 81–90

81. ~~`ansible_parsed` in adhoc minimal output: strip internal keys like real's
    minimal callback (see item 76).~~ **done**.
82. ~~`--step` interactive prompt parity.~~ **done**: prompts
    `Perform task: TASK: <name> (N)o/(y)es/(c)ontinue: ` for each task;
    `n` skips silently, `y` runs, `c` continues the rest of the run; verified
    against real prompt behavior and recap counts with piped y/n/c input.
83. ~~Ctrl-C 99 + handler flush semantics.~~ **done (verified behavior)**:
    SIGINT prints `[ERROR]: User interrupted execution` and exits 99
    immediately; notified handlers are not flushed on Ctrl-C (matches real
    ansible-playbook tested with and without `--force-handlers`).
84. ~~`vars_prompt` support (identified in PLAN round A gaps).~~ **done**
    (implemented earlier, probe `vars_prompt`).
85. ~~`_SECRETS_INPUT_FILES` config support.~~ **done** (`src/secrets.rs`,
    `_ANSIBLE_SECRETS_INPUT_FILES`, config dump line).
86. ~~`no_log` option values real-value retention on privilege-capable module.~~
    **done**: generated `specs::NO_LOG_OPTS` from runtime argument specs
    (`copy.content`, `get_url`/`uri.url_password`, `subversion.password`,
    `user.password`/`ssh_key_passphrase`, `yum_repository.password`/
    `proxy_password`); module option values register as display secrets while
    results keep real values. Verified against real: later debug output masks
    the `uri.url_password` value as `$REDACTED$`; check-mode-skipped uri and
    action-stripped `copy.content` do not register (matching real).
87. ~~`ansible-playbook --help` / `ransible man` text parity for shared flags.~~
    **done (shared flag parity)**: added `--inventory-file` alias,
    `--connection-password-file`/`--conn-pass-file` and
    `--become-password-file`/`--become-pass-file` (with mutually-exclusive
    `-k`/`-K`, file/env password loading), `--sftp-extra-args` /
    `--scp-extra-args` (accepted; transfers use ssh streams), `-J` ask-vault,
    and `propagate_version` for subcommands. Help layout remains clap's own
    (not argparse byte-for-byte).
88. ~~Shell completions updated for new flags (vault-id forms, server flags).~~
    **done**: clap_complete output includes vault-id / become-flags / server flags.
89. ~~Callback `dense` and community.general unixy/selective/actionable.~~
    **done**: `selective` (print_action tasks/dots/exact rules), `actionable`
    removed-plugin error, plus new native `community.general.unixy`
    (Executing playbook, play/task/handler lines, ok/done/skipped/failed
    result formatting with msg/stdout/stderr and verbose dumps, recap) and
    `community.general.dense` (cursor-rewriting progress, per-host status
    colors, task numbering, destructor/recap). On the mixed local playbook
    `dense` output is byte-identical and `unixy` result lines match real
    Ansible; task/play `connection`/`remote_user`/`port` keywords also fixed.
90. ~~Config dump plugin sections (round 6 item 5) + CLI source annotations (item 6).~~
    **done (baseline)**: `ransible config dump` now renders plugin sections
    (`BECOME`, `CACHE`, `CALLBACK`, `CLICONF`, `CONNECTION`, `HTTPAPI`,
    `INVENTORY`, `LOOKUP`, `NETCONF`, `SHELL`, `VARS`) from embedded ansible-core
    2.22 defaults, supports `-t/--type` (`all`/`base`/plugin type), specific
    plugin-name filtering, and `--only-changed`. Every printed line matches real
    `ansible-config dump` for each type (`base`, `become`, `cache`, `callback`,
    `connection`, `inventory`, `lookup`, `shell`, `vars`); base value-source
    annotations `(default)` / `(env: ...)` / config path unchanged. Collection
    plugins installed only at runtime are not dynamically enumerated.

## H. Modules, server, performance, docs — 91–100

91. ~~`community.general` open modules: `xml`, `json_query`, `sysrc`, `zfs`,
    `zpool`, `sysupgrade`, `pkgng`, `opkg`, `portage`, `slackpkg`, `xbps`.~~
    **done**: `sysrc`/`pkgng` earlier; `json_query` verified with
    backtick-plain literals against real (jmespath installed), probe
    `random_pet_query`. Native `sysupgrade`, `opkg`, `slackpkg`, `xbps`,
    `portage`, `zfs` and `zpool` now match real Ansible on module result keys,
    messages, check mode, command argv and idempotence (deterministic fake
    package commands; real Gentoo/Portage 3.0.67 on `test-gentoo`; real OpenZFS
    file-vdev pools on `freebsd15`, including property/child/vdev diffs).
    Also added native `community.general.xml` (pure-Rust XML DOM + XPath 1.0,
    namespaces, children/value/attribute/count/print_match/content, pretty
    print, backup, check mode and diff) matching real Ansible byte-for-byte on
    the `xml`, `xmlcheck` and `xmledge` probes.
92. ~~`ansible.utils.validate` JSON-schema filter.~~ **done**: native filter
    backed by the `jsonschema` crate (Draft 4/6/7/2019-09/2020-12) with
    `check_format`, `draft`, env/vars options, Python jsonschema 4.x error
    dictionaries (`message`, `data_path`, `json_path`, `schema_path`,
    `relative_schema`, `expected`, `validator`, `found`), ref-inlined schema
    paths, and oneOf error ordering. New `ansible_validate` probe matches real
    on 18 schemas (types, required, enum/const, bounds, patterns, arrays,
    combinators, formats, nested props, patternProperties, `$ref`, multiple
    criteria).
93. **done (subset)**: `merge_variables` (regex/prefix/suffix, initial value,
    override error/warn/ignore, deep/shallow/replace/keep dict merge,
    append/prepend/merge/replace/keep list merge, flatten/dedup
    transformations, groups mode), `dependent` (nested list/dict/expression
    evaluation with `item` context), and filters `to_prettytable` (matching
    prettytable rendering/alignment/errors) and `hashids_encode`/
    `hashids_decode` match real ansible/community.general on a new
    `extra_lookups`/`extra_filters` probe pair. Also added
    `community.general.random_pet` with generated petname word lists + probe
    `random_pet_query`, and verified `json_query` query literals/errors subset.
    **done (subset)**: native `community.general.dig` lookup using a small
    built-in DNS client (UDP + TCP fallback, EDNS0, `/etc/resolv.conf`
    nameserver/search/ndots handling, `@nameserver`, qtype suffix/option,
    PTR reverse names, flat strings and flat=0 dictionaries for common record
    types, NXDOMAIN/empty/fail_on_error/real_empty semantics). Matches real
    Ansible on A/AAAA/MX/TXT/NS/SOA/PTR/CAA/CNAME queries and flat=0 output;
    deterministic UDP/TCP/parser unit tests added. Fixed `lookup()` `wantlist`
    being forwarded to plugin option validation and empty lookup results
    returning a list instead of an empty string. Added native
    `community.general.passwordstore` (`pass`/`gopass`, subkeys, returnall/
    trailing newline, missing modes, create/overwrite, preserve/timestamp/
    backup, umask validation, secret redaction) and native
    `community.general.keyring` (Linux `secret-tool`, macOS `security`, Windows
    Credential Manager via PowerShell/CredRead; missing-library error parity).
    Lookup error messages now preserve the FQCN spelling from the template.
    Added flat-text parsing for SVCB/HTTPS (including alpn/port/ipv4hint/
    ipv6hint/ech parameters), URI, CERT, EUI48 and EUI64 (verified against
    real Ansible for `cloudflare.com` HTTPS). Exotic RR types not parsed
    explicitly still return raw hex text rather than failing.
94. ~~Kubernetes/docker/podman plugin matrix completion (podman_pod/play, k8s
    wait/diff).~~ **done**: native `containers.podman`
    aliases (`podman_image`/`network`/`volume`/`container` via podman engine),
    `podman_pod` lifecycle and `podman_play` (kube play/down); connection argv
    tests cover docker/podman `exec` and kubectl context/namespace/container.
    Native kubectl-backed `kubernetes.core.k8s` (create/update/patch/replace/
    apply/delete, wait/wait_condition, diff, hidden_fields, check mode),
    `k8s_info` (selectors, metadata_only, wait) and `k8s_scale` (replicas/
    current_replicas/resource_version, wait) close the wait/diff gap.
95. ~~Server: OIDC/LDAP end-to-end CI containers, RBAC/audit polish.~~
    **done**: existing server tests exercise full OIDC PKCE mock-IdP and LDAP
    bind/group-role login flows in CI (`make check`); added activity-stream
    audit entries for password login, logout and password change alongside the
    existing launch/cancel/CRUD/approval audit events.
96. ~~UI: job-event drill-down, workflow visual editor, Playwright e2e.~~
    **done**: job detail "Hosts & tasks" drill-down (event grouping, result
    JSON/diff expand, message) and SVG workflow visual editor exist; added
    real-browser Playwright e2e (`tests/ui/e2e.mjs`, `make ui-e2e`) verified
    locally: login, job stream/drill-down for `e2e-hi`, workflow editor add
    node+save persists graph; wired into `ui-smoke` CI job.
97. ~~Performance: lazy `hostvars`/`resolve_vars` caching; benchmark 1/50/500.~~
    **done (baseline)**: hostvars snapshots are skipped entirely unless the
    project scan finds `hostvars` (lazy `need_hostvars`), and `resolve_vars`
    short-circuits on untemplated maps/dependency batches. Release benchmark
    (`tests/bench/bench.sh` tasks50.yml): 1 host 98 ms, 50 hosts 2538 ms,
    500 hosts 43484 ms (all in the existing `make bench` harness).
98. ~~Fact-gathering parallelism (bounded) and measured speedup.~~ **done**:
    fact gathering runs in bounded chunks of `forks` (honors `-f`, default 5;
    capped by task `throttle`), verified by `tests/tools/lab_parallel_bench.py`
    / `make lab-parallel-bench`: 11-host setup forks 1/4/8 = 28.52/8.20/6.90 s
    (4.13x speedup at forks=8).
99. ~~README/docs refresh: remove stale "not yet supported" list, document
    interpreter discovery, lab audit workflow, supported OS matrix.~~ **done**:
    README + PLAN + COMPATIBILITY round 7 updated.
100. ~~Release v0.6.0 with round-7 notes, all-target build check and security
    scan.~~ **done**: Cargo version 0.6.0, release notes in `COMPATIBILITY.md`,
    `make check`, `make check-targets`, `make security`, annotated tag `v0.6.0`.
