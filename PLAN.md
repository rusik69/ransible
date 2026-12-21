# Compatibility plan: closing the gap with ansible-core 2.22+

Working plan for the compatibility work on ransible (Rust reimplementation of Ansible,
v0.3.0). Status snapshot: baseline aligned with **ansible-core 2.22.1** (see
`COMPATIBILITY.md`, "Round 5" + "Round 6"); 49 probe fixtures + compat fixtures +
~40 container e2e cases + two differential audit harnesses (`keyaudit.py`,
`erraudit.py`). Method is unchanged and probe-first: measure real `ansible-playbook`
behaviour (freeze -> compare), implement, justify every change with a probe/e2e
case, `make check` before every commit. Unsupported features fail loudly; never
commit secrets.

Round 6 (2026-12-19) added argument-validation parity (order, apt canonical name,
internal args, ansible.legacy labels, action-plugin pre-checks, type validation),
YAML `Origin:` error blocks, and the keyaudit/erraudit harnesses. See
`COMPATIBILITY.md` "Round 6" and `IMPROVEMENTS.md` for the full 100-item round-6
plan and what is blocked on per-distro containers or multi-day module work.

Round 7 (2026-12-20) is the OS/distro compatibility pass driven by the full
Proxmox lab (`tests/proxmox/inventory.ini`): interpreter discovery
(`discovered_interpreter_python` + warning + `ansible_python_interpreter` var),
Linux distribution facts matching ansible-core 2.22's OSDIST_LIST scan across
Debian/Ubuntu/Alpine/Rocky/AlmaLinux/Arch/openSUSE/Fedora, complete FreeBSD facts and
network/hardware/mount/device/network/capability parity, and the
`tests/tools/lab_facts_audit.py` differential audit now green on all 11 lab
hosts (10 Linux distros including Fedora 43, Rocky 10, Ubuntu 26.04 + FreeBSD). Fact gathering is Python-free on targets:
all probe/helper commands are shell/Rust, and Python is invoked only when an
interpreter exists, for optional `ansible_python` metadata. See `COMPATIBILITY.md` "Round 7",
`IMPROVEMENTS_ROUND7.md` for the 100-item round-7 plan, `make lab-audit` and
`make lab-freebsd-audit` (FreeBSD pkgng/sysrc/service/user/group/cron/mount
module differentials), and `make lab-windows-audit` (win2025 loud-rejection
error matrix). Round 7 follow-ups completed after the initial release: SELinux
enforcing facts/stat context (Fedora 43 Cloud VM), snap/apt behavior (Ubuntu
24.04 Cloud VM), loop+LVM `filesystem`/`lvg`/`lvol` (privileged `test-lvm`
container), OpenRC/FreeBSD reboot + wait_for_connection, `launchd`/`homebrew_services`,
`dense`/`unixy` callbacks, podman aliases/pod/play, server login/logout audit,
Playwright UI e2e, bounded parallel fact-gathering benchmark (`forks 1/4/8 =
28.52/8.20/6.90 s`), and macOS CI stable-fact/homebrew/launchd audits. See
`COMPATIBILITY.md` Unreleased and `IMPROVEMENTS_ROUND7.md` items 21-22, 29,
37, 43, 57, 59, 66-68, 89, 94-98.

Workstreams are executed roughly in the order below; each one lands with its
acceptance criteria met before the next starts.

## A. Secret masking parity (2.22 headline) — core done (2026-12-05), gaps remain

ansible-core 2.22 registers secrets and masks them everywhere as `$REDACTED$`:
vault passwords, `--ask-pass`/`--ask-become-pass`, `no_log` option values, and
private `vars_prompt` results. Related 2.22 changes: `no_log` option values now
keep their **real** value in results (old behaviour replaced it), `uri` response
keys are no longer sanitized, `run_command` no longer rewrites password-like
commands. New in 2.22: `register_secret`/`mask_secrets` filters and the
`_SECRETS_INPUT_FILES` config.

ransible had **none** of this. Done: process-wide secret registry (`src/secrets.rs`,
parity with `SecretMasker`: strip `" \t\r\n"`, exact-substring case-sensitive matching,
overlapping/touching spans merge), display-level masking in all sinks (console + JSON
lines + memory/API), the `register_secret`/`mask_secrets` filters, `password` lookup
registration, and the `secrets` probe fixture (frozen vs real ansible 2.22.1; banner
masking + custom placeholder included).

Remaining gaps (tracked, not yet done):
- `vars_prompt` private values auto-registered — ransible does not support `vars_prompt`
  at all (feature gap, not just masking)
- `no_log` option values: real 2.22 keeps the real value in results and registers it;
  needs a root-capable fixture/e2e to verify (no non-root builtin module has no_log options)
- vault password / `--ask-pass` / `--ask-become-pass` registration (values never reach
  output in ransible; parity is invisible — revisit if they ever surface)
- `_SECRETS_INPUT_FILES` config not supported

Scope:
- secret registry + output masking in all sinks (console/JSON/events)
- the two new filters (`register_secret`, `mask_secrets`)
- `_SECRETS_INPUT_FILES` config handling
- `no_log` real-values-in-results, uri/run_command 2.22 semantics

Acceptance: new `secrets` probe fixture frozen against real ansible 2.22.1
matches byte-for-byte ✓; masked output identical in console and JSON sinks ✓
(masking is display-level; registered variables keep real values, as in 2.22).

## B. Probe portability / CI matrix — done (2026-12-05)

Goal: probe fixtures must be platform-neutral (CI runs the probe tests on both
ubuntu and macos; the drift jobs compare against macOS-frozen baselines on Linux).

Done:
- `filters` fixture: `password_hash` with an explicit salt is platform-dependent
  **in real ansible itself** — Linux/libxcrypt's `crypt_gensalt_rn` mangles
  caller-supplied salt bytes (deterministically, length-preserving), macOS honours
  them. Neutralised to length-only assertions; full-hash correctness of ransible
  stays covered by the `p18` compat fixture (runs on both platforms).
- CI: the `probe-drift` job pinned `ansible-core==2.21.1` but the ubuntu-latest
  image preinstalls ansible-core via pipx, and `pipx install` without `--force`
  is a no-op — the "pin" silently ran the image's version. Fixed with `--force`
  on both drift jobs (pinned job = previous-version monitor, latest job = parity
  monitor that should be fully green).
- Remaining-fixture audit: CI probe-drift jobs ran every fixture on Linux; only
  `filters` drifted -> all fixtures are now platform-neutral on Linux.

## C. Silently-ignored options -> implement or fail loudly — done (2026-12-05)

Original list (`wait_for` `search_regex`, `find` `limit`/`age_stamp`, `set_stats`
`aggregate`/`per_host`, `unsafe_writes`, SELinux `seuser`/`serole`/`selevel`) was already
implemented (verified: literals referenced in module code, `optaudit.baseline` empty).

The `NOOP_OPTS` audit list (17 entries) was classified against `ansible-doc -s` and the
module sources (ansible 15.1.0 / core 2.22.1); every entry is now either implemented
(probe-verified) or a documented, measured no-op:

- **Implemented** (probe fixtures `slurp`, `stat`, `find`, `copy`, `include_vars`):
  - `slurp.armor` (new in 2.21, default true): `armor: false` returns the file as a
    utf-8 string with `encoding: utf-8` (was: always base64).
  - `stat.get_selinux_context`: `true` adds `selinux_context: [null, null, null]`
    (parity on non-SELinux hosts; real SELinux hosts would get real contexts — tracked below).
  - `find.read_whole_file` + `contains`: default `false` now anchors the pattern at the
    beginning of each line (`re.match` semantics, as real ansible); `true` searches anywhere
    (`re.search`). Previously the pattern was always unanchored.
  - `include_vars` dir mode: unknown-extension files now **fail the task** with ansible's
    wording (`'…' does not have a valid extension: yaml, yml, json`) unless
    `ignore_unknown_extensions: true` skips them (previously silently skipped always).
  - `include_vars.hash_behaviour: merge`: deep-merges loaded hashes into the existing host
    vars for keys that already exist (ansible `combine_vars(merge=True)` semantics).
  - `copy.local_follow` (default true): `false` recreates source symlinks as symlinks on the
    destination instead of dereferencing them (controller-side sources; the `remote_src`
    branch keeps listing only regular files/dirs, matching the previous behaviour).
  - Already implemented & now probe-verified: `command.expand_argument_vars` (probe
    `command` r14/r15), `set_fact` `key=value' notation (probe `stats_groupby`),
    `assert.quiet` (display-only knob).
- **Documented no-ops (= parity on Linux/macOS)**, kept in `NOOP_OPTS` with rationale:
  `apt.auto_install_module_deps`, `dnf5.auto_install_module_deps`,
  `apt_repository.install_python_apt`, `deb822_repository.install_python_debian`
  (bootstrap ansible's own python deps; ransible modules are native),
  `user.authorization` (Illumos-only), `user.login_class` (BSD-only),
  `set_fact.key_value` (k=v notation, parsed by the playbook parser),
  `gather_facts.parallel`, `unarchive.io_buffer_size` (perf knobs),
  `pause.echo`/`expect.echo` (interactive echo, never in the result payload).

Acceptance met: `optaudit.baseline` stays empty; every implemented option has a probe
fixture diffed against real ansible.

Remaining, tracked for later workstreams: `stat.get_selinux_context` on real SELinux hosts
(would need libselinux); recursive-copy result *shape* quirk (ansible returns the module
result when the source tree has exactly one regular file, else a minimal
`{dest, src, changed}` — see workstream D).

## D. Module/facts coverage — done (2026-12-06)

- `setup` `device_links` by-path (2.22) — done: `device_links` now carries the `paths` key
  (real 2.22 `get_all_device_links` emits ids/uuids/labels/paths/masters).
- `git` CVE-2026-84503 — done: `--` inserted before the repo positional in `ls-remote`
  (clone=false) and `clone`, blocking argument injection via dash-leading repo URLs
  (`--upload-pack=...` → RCE). Real ansible-core 2.22.1 (homebrew) does NOT fully contain
  the fix, so ransible hardens defensively; covered by the integration test
  `git_dash_lead_repo_cannot_inject_options`.
- dnf5 parity — verified OK, no code change: dnf5 routes to `dnf()`; option sets identical
  except `dnf.use_backend` / `dnf5.auto_install_module_deps` (documented no-ops); sslverify/
  validate_certs already handled.
- new probes: `cron`, `shell`, `tempfile`, `expect` — all frozen against real ansible
  2.22.1 and matching ransible. Notes:
  - `tempfile` exposed a real parity bug: ransible used `mktemp {base}/{prefix}XXXXXX{suffix}`;
    BSD mktemp (macOS) and GNU mktemp (Linux) disagree on templates whose XXXXX is not
    trailing (GNU rejects them outright). Replaced with python tempfile semantics: name =
    prefix + 8 random chars `[a-z0-9_]` + suffix generated in Rust, created exclusively
    (file 0600, dir 0700), plus prefix/suffix component validation using the real
    module's failure wording. The fixture normalises the random name (regex_replace) to
    stay deterministic.
  - `cron` probe uses `cron_file` (macOS TCC blocks user crontab for BOTH implementations).
  - `expect` probe needs the `expect` binary on target (both implementations shell out);
    the freeze machine additionally needs `pexpect` for the real module.

Deferred to dedicated follow-up workstreams (needs user sign-off):
- **BusyBox user module**: real `user.py` has a BusyBox class (adduser/chpasswd/deluser/
  delgroup, LOCK_INDICATOR `!`, direct /etc/passwd editing). Alpine-based targets have no
  useradd/usermod/userdel, so ransible's `user` fails entirely there.
- **macOS facts parity**: real ansible's macOS setup facts (65 keys) diverge from ransible's
  Linux-oriented GATHER script (92 keys on macOS): real has `discovered_interpreter_python`/
  `interfaces`/`loadavg`/`model`/`osrevision`/`osversion` that ransible lacks; ransible emits
  27 Linux-only keys (bios_*, board_*, chassis_*, device_links, devices, lvm, mounts,
  memory_mb, proc_cmdline, product_*, swap*, system_vendor, …) that real lacks on macOS.
  Full parity is a larger project.
- `stat.get_selinux_context` on real SELinux hosts (needs libselinux) — tracked under C.
- recursive-copy result *shape* quirk — tracked under C.

## E. Template engine audit — done (2026-12-06)

- Name-level audit vs ansible-core 2.22.1: all 124 builtin filters, 82 tests and 25
  lookups exist by name (bogus names fail loudly, so the scan is meaningful).
- Semantic audit of every previously-uncovered filter/test (44 filters, 52 tests) against
  real ansible: all match except the gaps below, now fixed:
  - `pprint` — python `pprint.pformat` parity (sorted keys, single line, python repr).
  - `realpath` — python `os.path.realpath` semantics (absolutise against cwd, resolve
    symlinks component-wise, works for non-existent paths; `canonicalize` required existence).
  - `urlize` — markupsafe/jinja2 parity (html-escape, anchors, `www.` → https href,
    bare emails → `mailto:`, trailing punctuation outside).
  - `mode: 640` (int) — python parity: an *int* mode is the raw permission mask
    (640 decimal == 0o1200 → `--w------T`); a *str* mode is parsed octal/symbolic.
  - `started`/`finished` tests — return True when the key is absent (non-async result).
  - stat mode special bits on macOS — BSD `stat -f %Lp` drops setuid/setgid/sticky;
    BSD branches now use `%p` and mask to 0o7777 (`norm_mode`), matching python's
    `stat.S_IMODE`. This also fixes file-module idempotence for special-bit modes.
- Probe fixture `tests/fixtures/probe/tpl_parity.yml` covers ~90 previously-uncovered
  filters/tests plus the int/str mode shapes; frozen against real ansible.
- Documented divergences (not fixed): `attr` on dicts (real does python `getattr`,
  errors; ransible accesses keys), `extract` (listed by `ansible-doc` but broken in real
  ansible), jinja2 keeps backslashes in string literals raw while minijinja processes
  escape sequences, lenient-input class for result tests (e.g. `is_abs` errors on real
  ansible for non-path input).

Acceptance met: parity matrix in `COMPATIBILITY.md` ("Workstream E"); probes cover every
gap found.

## F. CLI/config — done (2026-12-06)

- `ansible-config dump` parity for the run-affecting options ransible honours: real-format
  value-source annotations (`(default)` / `(env: ANSIBLE_X)` / config-file path), python
  repr for values (`True`/`False`, `None`, `['a', 'b']` list options), alphabetical order,
  `CONFIG_FILE() = None`. Verified by the `config_dump_matches_ansible` integration test
  (runs the real `ansible-config` under a clean env; skips when absent, e.g. CI).
- New env/config support: `ANSIBLE_BECOME_FLAGS` + `[privilege_escalation] become_flags`
  (+ `--become-flags` CLI flag), `ANSIBLE_STDOUT_CALLBACK`/`ANSIBLE_CALLBACKS_ENABLED`
  now feed the config (and dump), `ANSIBLE_FORCE_COLOR`/`ANSIBLE_NOCOLOR` colour control,
  `~` expansion for env `ANSIBLE_ROLES_PATH`.
- Env matrix documented in `COMPATIBILITY.md` ("Workstream F").

Tracked gaps (not done):
- full `ansible-config dump` (`-t all` prints ~608 entries incl. per-plugin-type sections);
  ransible dumps only its honoured subset, but every line matches real byte-for-byte.
- ransible does not implement ssh pipelining (`ANSIBLE_PIPELINING` has no effect).
- CLI-flag-provided values are not source-annotated in the dump (real ansible tracks the
  command line as a config source).

## G. Forward-looking: ansible-core 2.24/2.25 — done (2026-12-06)

- 2.24 rc-inference removal: ransible already matches the 2.24 semantics (failure comes only
  from the explicit `failed` key; rc is never inferred) — documented in `COMPATIBILITY.md`.
- 2.25 `skipped`-in-module-results removal: ransible modules never emit the key — documented.
- Other announced removals are python plugin-API only (not applicable); apt_key/apt_repository
  → deb822_repository direction noted (deb822_repository implemented).

Acceptance met: behaviour tracked in `COMPATIBILITY.md` ("Workstream G") before it lands upstream.

## H. BusyBox user/group modules — done (2026-12-06)

- Detection: `useradd`/`groupadd` absent while `adduser`/`addgroup` present → BusyBox
  mode (real ansible picks its BusyBox classes by distribution; ransible by tooling —
  documented edge case: Alpine + shadow package has both families, ransible then uses
  shadow-utils, end state converges).
- `user` busybox path mirrors `BusyBox.create_user`/`remove_user`/`modify_user`
  command-for-command (adduser -D flags, chpasswd --encrypted via stdin,
  `adduser name group` extras, deluser, /etc/passwd line rewrite, symmetric group
  membership diff); `expires`/`password_expire_account_disable` ignored like the real
  class; `-K` options fail like real ansible (busybox rejects them).
- `group` busybox path mirrors `BusyBoxGroup` (addgroup -g/-S, delgroup, force fails
  with the exact platform message, gid change rewrites /etc/group with the in-use
  check).
- Fixed: missing-home creation after modify now matches ansible main() on every
  platform (created when missing except PLACEHOLDER_HOME_DIRS, regardless of `home:`).
- Verified: `tests/tools/busybox_parity.sh` differential test (alpine container, ssh
  both engines, recap + per-task breakdown + state snapshots, two runs) — PASS;
  e2e cases users/accounts-cron/modules2 still pass on ubuntu.

## I. macOS setup facts parity — done (2026-12-06)

Measured against real ansible-core 2.22.1 (homebrew ansible 15.1.0) on macOS
localhost: real's `setup` produced 99 `ansible_facts` keys, ransible 92. Workstream I
closed the gap; both engines now expose identical key sets (modulo
`discovered_interpreter_python`, documented below).

- Network facts now mirror `GenericBsdIfconfigNetwork` (network/generic_bsd.py):
  the GATHER script collects `ifconfig -a` + `route -n get [-inet6] default` on
  Darwin; a Rust port of the parser builds per-interface facts (device/flags/ipv4[]/
  ipv6[]/macaddress/mtu/type/options/media… keyed by interface name), `interfaces`
  (sorted), `all_ipv4_addresses`/`all_ipv6_addresses` (with real's 127.*/::1/
  fe80::1%lo0 exclusions) and `default_ipv4`/`default_ipv6` via
  `merge_default_interface` semantics.
- Hardware facts now mirror `DarwinHardware` (hardware/darwin.py): `model`/
  `osversion`/`osrevision`/`product_name` from sysctl, `processor`/
  `processor_cores`/`processor_vcpus` as sysctl strings (machdep.cpu branch, with
  the system_profiler fallback), `memtotal_mb` from hw.memsize, `memfree_mb` from
  vm_stat (wired+active+inactive pages), `uptime_seconds` from kern.boottime,
  `loadavg` from `sysctl vm.loadavg` (2-decimal precision vs real's full-precision
  `os.getloadavg()` — key parity is the contract).
- Value parity fixes: `distribution`=MacOSX / `distribution_version` from
  `sw_vers -productVersion` / `distribution_release`=kernel release (real's Darwin
  branch), `pkg_mgr`=homebrew (brew mapping), `service_mgr`=launchd,
  `user_gecos` via dscacheutil (getent does not exist on macOS),
  `selinux`={"status":"Missing selinux Python library"} +
  `selinux_python_present` when libselinux.so.1 cannot be loaded (real's
  HAVE_SELINUX is the CDLL loadability of that library — probed via ctypes, now on
  every platform, which also fixes `selinux_python_present` on Linux), empty
  `virtualization_*` on Darwin (ansible has no Darwin virtual collector).
- Suppressed on Darwin (real does not emit them there): the 33 Linux-only keys
  (DMI/bios/board/chassis/product_serial…, machine_id, cmdline/proc_cmdline,
  devices/device_links, lvm, mounts, memory_mb, swap*, processor_count/nproc/
  threads_per_core, distribution_file_*).
- Verified: new integration test `setup_facts_keyset_matches_ansible_on_macos`
  (skips off macOS / without real ansible) compares the `ansible_facts` key sets
  of both engines; e2e `facts-keys` still passes on ubuntu.

Known divergences (documented, not chased):
- `discovered_interpreter_python` — real-only; artifact of ansible's interpreter
  discovery pipeline, which ransible does not implement.
- `machine_id` — ransible emits the key (empty) when /etc/machine-id is absent
  (alpine); real omits it. Linux-side, candidate follow-up.
- `selinux` on selinux-enabled systems: real adds a `type` key (policy type from
  the selinux library); ransible's enabled branch has status/mode/config_mode/
  policyvers only. Needs the library to mirror; candidate follow-up.

## J. Facts residue: machine_id / loadavg precision / selinux.type — done (2026-12-07)

Closed the three tracked fact divergences from workstreams D/I:
- `machine_id`: GATHER now probes `/var/lib/dbus/machine-id` then
  `/etc/machine-id` (real's platform.py `get_file_content(dbus) or
  get_file_content(etc)`), and the key is emitted only when the content is
  non-empty — alpine (neither file) now omits it exactly like real. Verified
  differentially against real ansible 2.22.1 on the alpine probe container.
- `loadavg`: real's LoadAvgFactCollector uses `os.getloadavg()` on every
  platform (full double precision). GATHER now probes it via python on both
  Linux and Darwin (replacing the 2-decimal `/proc/loadavg` / `sysctl
  vm.loadavg` views). Verified byte-identical values on macOS and alpine.
- `selinux`: the GATHER probe now mirrors real's compat/selinux.py shim exactly
  — CDLL('libselinux.so.1', use_errno=True) + presence check of the full
  funcmap (ImportError semantics), and calls the same C functions the real
  SelinuxFactCollector calls (is_selinux_enabled, security_policyvers,
  security_getenforce, selinux_getenforcemode, selinux_getpolicytype+freecon),
  with the collector's per-key (AttributeError, OSError) -> 'unknown' fallbacks
  and SELINUX_MODE_DICT {1 enforcing, 0 permissive, -1 disabled}. This adds the
  previously-missing `type` key and makes policyvers an int (as real emits).
  Verified: ubuntu e2e facts-keys passes (lib present, selinux disabled);
  macOS/alpine report 'Missing selinux Python library' as real does. The
  selinux-ENABLED branch (type/policyvers/config_mode/mode values) cannot be
  verified without an SELinux host — the ctypes call sequence mirrors the real
  shim 1:1, but treat it as unverified until such a host is available.

## K. vars_prompt + _SECRETS_INPUT_FILES + no_log residue — done (2026-12-07)

- `vars_prompt` (play-level): implemented with `Display.do_var_prompt` parity —
  entry structures are templated with play-scope vars first (real does
  `templar.template(play.vars_prompt)`), the prompt is skipped only for names
  provided via -e (extra vars; play/inventory vars do NOT suppress it), prompt
  message formats match (`{prompt} [{default}]: ` / `{prompt}: ` /
  `input for {vname}: `), private prompts read hidden (rpassword = getpass
  analogue, same choice as --ask-pass), `confirm` loops with
  `***** VALUES ENTERED DO NOT MATCH ****`, empty input falls back to `default`,
  and the `to_text(None) -> 'None'` quirk is mirrored (non-interactive stdin
  yields the string "None" for prompts without a default). Private non-empty
  values are registered in the secret registry (masked as $REDACTED$ everywhere,
  verified). `encrypt` hashes via the same native implementation as the
  `password_hash` filter; `unsafe: true` maps to ransible's never-re-templated
  variable mechanism. Non-interactive stdin prints the deduplicated
  `[WARNING]: Not prompting as we are not in interactive mode` (real's
  Display.warning dedupes process-wide). Probe fixture `vars_prompt` frozen
  against real 2.22.1; freeze.sh now redirects stdin from /dev/null so prompts
  can never hang a freeze.
- `_SECRETS_INPUT_FILES` / `_ANSIBLE_SECRETS_INPUT_FILES`: implemented with
  pathlist resolution parity ({{CWD}}, ~, $VAR/${VAR} expansion, relative ->
  absolute against the physical cwd), executable input files are run (stdout
  parsed, stderr passed through), validation mirrors `_secret_input.py`
  (mapping-only, version must be int 1 — bool rejected, secrets must be a
  sequence of strings; error message bodies identical), and every value is
  registered for masking. The `ansible-config dump` line matches byte-for-byte
  (including the resolved pathlist repr) and appears in the
  `config_dump_matches_ansible` test. Unit tests cover resolution + parsing.
- no_log option values (2.22 keeps real values in results): probed — the only
  non-root no_log option (copy.content) produces identical results on both
  engines (no invocation key in 2.22); the root-only ones (user.password,
  yum_repository.password, uri.url_password, debconf, subversion) are exercised
  by the workstream-H BusyBox differential test (user/chpasswd as root), which
  passes. No code change needed.
- Environment-dependent encrypt divergences (documented, not chased): this
  machine's passlib 1.9.0 lacks sha512/md5 (real errors, ransible hashes
  natively) and real's passlib rejects a 9-char bcrypt salt
  ("source length must != 1 mod 4") that ransible accepts. These stem from the
  target's crypt/passlib availability, not from semantics.

## L. Recursive-copy result shape — done (2026-12-08)

COMPATIBILITY.md claimed ransible reported the recursive-copy result shape
"only approximately". Probed the real action plugin
(`ansible/plugins/action/copy.py`) and mapped the full shape matrix empirically
against real 2.22.1 on localhost:

- The `_run` tail picks the shape: when a module executed and the source tree
  holds exactly one regular file, the task result IS the last module's result
  (the copy-module result for that file — or the file-module result when a
  directory/symlink module ran after it, which masks `changed`: a bug-compatible
  quirk real exhibits); otherwise the minimal `{dest, src, changed}` shape (no
  `ansible_parsed`, trailing-slash `dest`).
- `_walk_dirs` rel-path semantics: without a trailing slash on `src`, rel paths
  include the source dir name (rsync style); with one, they are relative to its
  contents. Symlinks to files are dereferenced with `local_follow=true` (they
  count as files); symlinks to directories are walked into (circular ones become
  symlink entries); `local_follow=false` records every symlink; broken symlinks
  are always symlink entries.
- An empty source tree yields `changed: false` and creates nothing (previously
  ransible created the dest dir and reported changed).
- `remote_src: true` short-circuits to the module on the target (uniform
  directory shape — already matched, kept as-is in `copy_dir_remote`).

Implemented in `src/modules/files.rs`: `copy_dir` dispatches to
`copy_dir_remote` (unchanged) or the new `copy_dir_local`, which mirrors
`_walk_dirs` (`walk_local`), the `_run` loops (files via `put_content_ex`,
directories/symlinks via the `file` module with REAL_FILE_ARGS filtering —
owner/group/mode/directory_mode now apply to subdirs and symlinks like real)
and the `_run` tail (incl. the file-module `path`->`dest` copy and the
minimal-shape `ansible_parsed` suppression).

Verified: new probe fixture `copydir` — a 10-case matrix (1-file dir, 2-file
dir, empty dir, symlink follow/no-follow, 1-file+empty-subdir, trailing slashes,
re-run, nested tree) — ransible output byte-identical to real 2.22.1 on every
compared line; e2e `modules2` passes; `make check` green.

Known residual differences (documented, not shape-observable in the fixtures):
walk order is sorted per level (real: readdir order — only observable when
several directory/symlink modules run, where real's own order is unstable);
the circular-dir-symlink guard is a flat seen-set vs real's per-branch ancestor
set.
