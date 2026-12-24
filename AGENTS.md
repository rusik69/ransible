# AGENTS.md

Guidance for AI coding agents (and humans) working on **ransible**: an Ansible-compatible
automation runner in Rust. Goal: run existing Ansible inventories/playbooks/roles unchanged.

## Layout
- `src/main.rs` CLI (clap): `playbook`, `adhoc`, `inventory`.
- `src/inventory.rs` INI/YAML inventory, group/host vars, host patterns.
- `src/playbook.rs` YAML -> `Play`/`Task`/`Role` models (k=v args, `with_*`, keyword inheritance).
- `src/template.rs` Jinja2 via minijinja + Ansible filters/tests/lookups; `src/filters2.rs` / `src/filters3.rs` extra filters and tests (`ansible.utils.*`, `community.general.*`); `src/lookup.rs` lookup plugins (`file`, `ini`, `csvfile`, `random_string`, `filetree`, ...); `src/pyre.rs` Python-flavoured regex; `src/pyfmt.rs` Python-style JSON/YAML/repr formatting.
- `src/executor/` run engine: `mod.rs` types/helpers, `vars.rs` variable layers + connection construction (unsupported connection plugins fail loudly), `tasks.rs` per-host task execution/loops/retries, `module_run.rs` one module call (connection/become/async/validation), `loops.rs` `with_*` constructs, `flow.rs` blocks/includes/roles/handlers (linear/free/host_pinned/debug strategies), `play.rs` plays/batches/strategy/recap.
- `src/modules/` built-in modules: `mod.rs` helpers + dispatch (`run`), grouped by area in `command.rs`, `files.rs`, `pkg.rs`, `system.rs`, `net.rs`, `control.rs`; `extra2.rs`, `dnf.rs`, `storage.rs`, `containers.rs`, `postgres.rs`, `supported.rs` (module registry + docs), `src/modules_extra/` (ini/sysctl/archive/language packages/repos), `mysql.rs` for more; `filters2.rs` extra Jinja filters.
- `src/events.rs` structured run events + console styles (`default`/`minimal`/`oneline`/`null`/`json`/`result_format=yaml`), `TreeSink` (adhoc `-t`), custom stats (`set_stats`), display options (`display_ok_hosts`/`display_skipped_hosts`), unknown stdout-callback rejection. `src/factcache.rs` fact caching (`memory`/`jsonfile`/`yaml`). `src/server/` (feature `server`): axum REST API, SQLite, job runner; `web/` embedded SPA; `src/server/remote.rs` + `src/worker.rs` remote execution, `oidc.rs`/`ldap.rs` logins, `smart.rs` smart inventories.
- `src/modules/specs.rs` option specs generated from `ansible-doc` (`tests/tools/genspec.py`): unknown/required/choices/type validation with Ansible's wording. The generator also reconciles doc options against each module's runtime `argument_spec` (canonical names like apt's `package`, internal args like `_diff_peek`/`_original_basename`). `src/modules/facts.rs` is the `setup` module, `src/pyre.rs` Python-flavoured regex (fancy-regex fallback).
- `src/conn.rs` local/ssh connection (shells out to `ssh`; `become` via sudo) plus docker/podman/kubectl/lxc/chroot/buildah exec connections. Adhoc CLI parity lives in `src/main.rs` (`ansible` argv0 dispatch, `-o`/`-B`/`-P`/`-t`/`--list-hosts`); `IMPROVEMENTS.md` is the rolling 100-item status ledger.
- `tests/integration.rs` fast offline tests; `tests/e2e/` differential tests vs real Ansible.
- `tests/tools/keyaudit.py` / `erraudit.py` / `checkaudit.py` / `idemaudit.py` differential audit harnesses (return-key sets, error wording, check-mode shapes, idempotence vs real Ansible); `tests/bench/bench.sh` timing comparison with optional `BENCH_BASELINE` regression guard (`make keyaudit` / `erraudit` / `checkaudit` / `idemaudit` / `bench`).

## Commands (see `Makefile`)
- `make check` fmt + clippy (`-D warnings`) + tests. Run before every commit.
- `make e2e` / `make e2e-case CASE=nginx` run ransible and `ansible-playbook` on fresh
  podman containers and compare recap, remote state and idempotence. Needs `podman` and `ansible-playbook`.
- `make ui-smoke` jsdom smoke test of the embedded UI (needs node; `npm install` in `tests/ui`).
- `make keyaudit` / `make erraudit` / `make checkaudit` / `make idemaudit` differential audits vs real Ansible
  (return-key sets; error wording; check-mode shapes; second-run idempotence). Need `ansible-playbook`.
- `make security` cargo-audit + cargo-deny.

## Releases
- A release is triggered by pushing an annotated `v*` tag; `.github/workflows/release.yml`
  runs **only** on the self-hosted Proxmox runner (`runs-on: [self-hosted, linux, x64, ransible]`),
  never GitHub-hosted runners. It builds Linux x86_64 glibc and static musl archives, writes
  `SHA256SUMS` + build provenance and publishes the GitHub Release. macOS, Windows and Linux
  aarch64 remain source-build targets (checked with `make check-targets`), not published binaries.
- From the `omp` container (SSH key already authorized for `git@github.com:rusik69/ransible.git`):
  1. `git pull --ff-only`; bump `version` in `Cargo.toml` (and `Cargo.lock` if needed),
     update `COMPATIBILITY.md`/release notes.
  2. `make check` (and `make check-targets`); optionally `make release`.
  3. `git commit -am "Release vX.Y.Z"`; `git tag -a vX.Y.Z -m "Release vX.Y.Z"`;
     `git push origin main vX.Y.Z`.
- No `gh` CLI or GitHub token is needed for container releases; SSH push access + tag push
  suffices. When bumping the version, keep the Dockerfile/CI version references in sync if any.

## Probe fixtures (differential tests without containers)
`tests/fixtures/probe/NAME.yml` (+ optional `NAME.args`, e.g. `--check`) are run through real `ansible-playbook`
by `tests/tools/freeze.sh NAME` which writes `NAME.expected`; `probe_fixtures_match_ansible` replays them with ransible and
compares every printed `"..."` result line. Keep probes deterministic (no absolute host paths, no interpreter-discovery
warnings, no timing races). `tests/tools/optaudit.baseline` must stay empty-or-shrinking (see `documented_options_*` test).
`tests/tools/keyaudit.baseline` / `erraudit.baseline` / `checkaudit.baseline` /
`idemaudit.baseline` whitelist accepted drift in the differential audits (empty
unless a divergence is known and deliberate).

## Proxmox dev + OS-test lab

Primary development and all OS-matrix testing happen in the Proxmox lab at
`root@192.168.178.41` (LAN `192.168.178.0/24`), not on the laptop.

- External USB HDD `/dev/sdb1` (ext4, label `2tb`) is mounted at `/mnt` via
  `/etc/fstab` (`nofail,x-systemd.device-timeout=15s`). PVE directory storage
  `hdd` at `/mnt/vmstore` (`is_mountpoint /mnt`) holds the heavy test VM disks
  (`freebsd15` 230 and `win2025` 240, qcow2); `omp` (110) and the Linux test
  LXCs stay on internal `local-lvm`.

### Dev container: LXC 110 `omp` (Debian 13) — `ssh root@192.168.178.210`

- 4 cores / 8 GB RAM / 40 GB disk, static `192.168.178.210`, onboot.
- Repo checkout: `/root/ransible` (cloned over SSH; `git push` works from here).
- Toolchain: Rust 1.100.1 + `clippy`/`rustfmt` in `/root/.cargo/bin` (also
  reachable from login shells); `ansible-core 2.22.1` in `/opt/ansible-venv`
  (`ansible-playbook`/`ansible-doc`/`ansible-config` symlinked into
  `/usr/local/bin`); Node.js v20.19.2 + npm 9.2.0 with jsdom installed in
  `tests/ui/node_modules`; build/test deps (`gcc`, `clang`, `cmake`,
  `pkg-config`, `libssl-dev`, `zip`/`unzip`, `expect`, `sshpass`, `patch`,
  `acl`/`attr`, `rsync`, `socat`, `procps`, `lsof`, `iproute2`, `dig`).
- `omp` 19.8.6 at `/usr/local/bin/omp`, configured for DeepSeek via
  `/root/.omp/agent/config.yml`:
  `modelRoles: { default: opencode-go/deepseek-v4.1-flash:high }`, with the
  `opencode-go` credential imported from the laptop (`omp auth export | jq`
  filtered to that provider). The Proxmox host itself has the same omp +
  DeepSeek config.
- The container's root key `/root/.ssh/id_ed25519` (comment `omp-proxmox-110`)
  is authorized on the Proxmox host and on every test target below, so tests
  can run from the container over SSH.
- Standard flow: `ssh root@192.168.178.210`, `cd /root/ransible`, `omp`
  (or `cargo`/`make check`). Verified green in this container: `make check`
  (fmt + clippy + unit/integration/probe/server tests against real
  ansible-core 2.22.1) and `make ui-smoke` (jsdom).

### CI runner: LXC 111 `ci-runner` (Debian 13) — `ssh root@192.168.178.211`

- Dedicated 4 cores / 4 GB RAM / 24 GB rootfs on `local-lvm`, static
  `192.168.178.211`, `onboot=1`, `features=nesting=1,keyctl=1`, root SSH keys
  from `/etc/pve/priv/authorized_keys`.
- Repository-scoped self-hosted GitHub Actions runner for
  `rusik69/ransible`: `/home/ghrunner/actions-runner`, user `ghrunner`,
  systemd service `actions.runner.rusik69-ransible.ci-runner-ransible.service`,
  labels `self-hosted`, `Linux`, `X64`, `ransible`. Toolchain: Rust stable
  (rustup with rustfmt/clippy), Node.js/npm, pipx, musl-tools, build-essential,
  `pkg-config`, `libssl-dev`, `expect`, `sshpass`, `rsync`, `socat`.
- Playwright UI jobs need Chromium and its shared libraries preinstalled on
  `ci-runner` (jobs run as `ghrunner` and have no `sudo`):
  `su - ghrunner -c 'cd <repo>/tests/ui && npm install && npx playwright install chromium'`
  and, once as root, `cd <repo>/tests/ui && npx playwright install-deps chromium`.
  The probe-drift jobs install `ansible.utils`, `netaddr`, `pexpect`,
  `jsonschema`, `hashids`, `prettytable` and `petname` themselves via
  `ansible-galaxy`/`pipx inject`, each in its own
  `${{ github.workspace }}/.pipx-*` home so a previous `ansible-core` install
  cannot be reused. The `expect` probe also needs `pexpect` in the target
  system Python (`ghrunner` user site); probe jobs install it with
  `python3 -m pip install --user --break-system-packages pexpect`.
- `ci-runner` runs all CI jobs, including rootless-podman `e2e` and the
  macOS compatibility audits (`macos-audit`: local fact diffs plus fake-tool
  Homebrew/launchd audits). For rootless podman the LXC needs an extended id
  map (`lxc.idmap: u/g 0 100000 131072`, host `/etc/subuid`/`/etc/subgid`
  `root:100000:131072`), `/dev/net/tun` passed through
  (`lxc.cgroup2.devices.allow: c 10:200 rwm` +
  `lxc.mount.entry: /dev/net/tun dev/net/tun none bind,create=file 0 0`), and
  `/etc/subuid`/`/etc/subgid` in the container set to
  `ghrunner:65000:65536` (must map gid 65534 for apt). After changing a subid
  map, clear `ghrunner`'s stale rootless storage/cache once
  (`rm -rf ~ghrunner/.local/share/containers ~ghrunner/.config/containers`).
- `.github/workflows/release.yml` also runs only this runner; never add GitHub-hosted
  runners (`ubuntu-latest`, `macos-*`, `windows-*`) to the release workflow.
- `.github/workflows/ci.yml` runs all jobs (including `e2e`, `macos-audit` and
  cross-target `make check-targets`) on this runner; every job has an
  owner guard (`github.repository == 'rusik69/ransible'` and
  `github.actor == 'rusik69'`, plus push `head_commit.author.username ==
  'rusik69'` or `workflow_dispatch`). CI has no `pull_request` trigger so fork
  PRs never reach the runner; the repo's fork-PR workflow approval policy is
  `all_external_contributors`. `macos-audit` uses the Linux fake-tool audits
  because no macOS host is available in the Proxmox lab; real macOS behavior
  remains covered by manual/local runs.

### Linux OS targets — LXC containers (use these, not laptop podman)

Create/add Linux test distros as LXC (`pct`), never as VMs. All are static IP
on `vmbr0`, `root` SSH key auth, `python3` installed for real-Ansible targets,
`onboot=1`, tags `test;linux`.

| VMID | hostname | OS | IP |
|---|---|---|---|
| 120 | `test-debian13` | Debian 13 (trixie) | 192.168.178.221 |
| 121 | `test-ubuntu2404` | Ubuntu 24.04 LTS | 192.168.178.222 |
| 122 | `test-alpine324` | Alpine Linux 3.24 | 192.168.178.223 |
| 123 | `test-rocky9` | Rocky Linux 9 | 192.168.178.224 |
| 124 | `test-almalinux10` | AlmaLinux 10 | 192.168.178.225 |
| 125 | `test-arch` | Arch Linux | 192.168.178.226 |
| 126 | `test-opensuse16` | openSUSE Leap 16.0 | 192.168.178.227 |
| 127 | `test-fedora43` | Fedora 43 (Container Image) | 192.168.178.228 |
| 128 | `test-rocky10` | Rocky Linux 10.0 | 192.168.178.229 |
| 129 | `test-ubuntu2604` | Ubuntu 26.04 LTS | 192.168.178.230 |
| 130 | `test-lvm` | Debian 13 (privileged, loop/LVM) | 192.168.178.233 |
| 131 | `test-ubuntu2404-vm` | Ubuntu 24.04 Cloud VM (snapd) | 192.168.178.234 |
| 132 | `test-fedora43-vm` | Fedora 43 Cloud VM (SELinux enforcing) | 192.168.178.235 |
| 133 | `test-gentoo` | Gentoo (OpenRC, Portage 3.0.67) | 192.168.178.236 |

`test-gentoo` is an unprivileged Gentoo OpenRC LXC used for real Portage and
package-module parity (`community.general.portage`); its static IP is
192.168.178.236 (the earlier .233 conflicted with `test-lvm`).
`test-lvm` is privileged with loop/dmsetup cgroup allows and udev-less LVM
config (`udev_sync=0`, `udev_rules=0`, `obtain_device_list_from_udev=0`), used by
`make lab-storage-audit`. `test-ubuntu2404-vm` is provisioned from the Ubuntu
24.04 cloud qcow2 with cloud-init (`root` SSH key, static IP); `test-fedora43-vm`
is provisioned from Fedora 43 Cloud Base qcow2 similarly and boots SELinux
targeted/enforcing. Both cloud VMs use 1024 MB RAM. Lab groups in
`tests/proxmox/inventory.ini`: `linux`,
`freebsd`, `windows`, `storage`, `gentoo`, `snap`, `selinux`.

Templates on `local` (`pveam available --section system`): Debian 12/13,
Ubuntu 24.04/26.04/26.10, Alpine 3.23/3.24, Rocky 9/10, AlmaLinux 9/10,
Arch, openSUSE 15.6/16.0, Fedora 43/44, CentOS 9/10, Devuan, Gentoo.
Example provisioning (SSH to Proxmox host):
`pct create 127 local:vztmpl/<template>.tar.zst --hostname test-x --cores 1 --memory 512 --swap 256 --rootfs local-lvm:4 --net0 name=eth0,bridge=vmbr0,ip=192.168.178.228/24,gw=192.168.178.1,type=veth --nameserver 1.1.1.1 --unprivileged 1 --features nesting=1,keyctl=1 --onboot 1 --tags "test;linux"`,
then `pct push <vmid> /root/.ssh/authorized_keys /root/.ssh/authorized_keys --perms 600`.
Ensure `sshd` + `python3` are installed/enabled per distro.

### BSD / Windows targets — VMs (use VMs, never Linux VMs)

| VMID | name | OS | IP | notes |
|---|---|---|---|---|
| 230 | `freebsd15` | FreeBSD 15.0-RELEASE-p14 | 192.168.178.231 | BIOS, virtio-scsi 8G qcow2 on `hdd`, 512 MB (balloon min 256 MB); `root` SSH key auth; `python3` at `/usr/local/bin/python3`; virtio-balloon built into GENERIC + `qemu-guest-agent` installed/enabled; console on VGA |
| 240 | `win2025` | Windows Server 2025 Standard Evaluation (Server Core) | 192.168.178.232 | machine `q35`, OVMF + Secure Boot keys (`efidisk0 ... pre-enrolled-keys=1`), vTPM 2.0, 2 cores / 2 GB, 32G SATA qcow2 on `hdd`, `e1000`; install ISO + `windows-unattend.iso`; Administrator SSH key access + OpenSSH Server configured on first logon; virtio-win Balloon/vioserial drivers + QEMU guest agent; balloon min 1024 MB |

- FreeBSD 15 uses `nuageinit`, which only reads **network-config v2**; Proxmox's
  generated v1 config is silently ignored. The VM therefore boots a custom
  cloud-init ISO `/var/lib/vz/template/iso/freebsd-ci-230.iso` (attached as
  `ide2`) containing `meta-data`, `network-config` v2 and a `#!/bin/sh`
  `user-data` script that enables `sshd` (`server_enable`, host keys,
  `PermitRootLogin yes`) and writes `/root/.ssh/authorized_keys`. To change the
  VM's cloud-init, regenerate that ISO and change the `instance-id` so
  nuageinit runs it on the next boot. Boot takes ~1–3 minutes; console is VGA
  (no serial getty by default).
- Windows install media: `/var/lib/vz/template/iso/WindowsServer2025-Eval.iso`
  (eval ISO) + `/var/lib/vz/template/iso/windows-unattend.iso` (autounattend
  with UEFI partition layout, `/IMAGE/NAME = Windows Server 2025 Standard
  Evaluation` = the Server Core image; the Desktop Experience image adds
  ` (Desktop Experience)`, product key `MFY9F-XBN2F-TYFMP-CCV49-RMYVH`,
  static IP `192.168.178.232/24 gw 192.168.178.1 dns 1.1.1.1`, auto-logon and
  FirstLogonCommands to set the static IP, install/start OpenSSH Server, open
  firewall TCP 22 (`netsh advfirewall firewall add rule ...`) and write
  `/ProgramData/ssh/administrators_authorized_keys` from the omp container's
  key `/root/.ssh/id_ed25519.pub`, fixing its ACL with
  `icacls ... /inheritance:r /grant Administrators:F /grant SYSTEM:F`). Keep
  each `CommandLine` short (< ~2 KB UTF-16): WCM rejects longer values with
  "Value is invalid" and setup fails at oobeSystem with "Windows could not
  complete the installation". During install boot order is `ide0;sata0`; press
  a key in the VNC console during "Press any key to boot from CD or DVD". If
  the installer shows the upgrade/clean-install dialog, the GUI pointer can be
  driven via QMP `/var/run/qemu-server/240.qmp` `input-send-event` (absolute
  usb-tablet events; `qm sendkey` may not reach the installer UI) — clicking
  **No** does the clean install. After install the VM has `boot: order=sata0`
  so reboots go straight to Windows; the ISOs remain attached as `ide0`/`ide1`
  for reinstalls (set boot order `ide0;sata0` again). Administrator password
  is in the unattend ISO on the Proxmox host (do not commit secrets).
  Virtio drivers are installed from `/var/lib/vz/template/iso/virtio-win.iso`
  (attached temporarily as `ide2`, then deleted): `pnputil /add-driver ...
  Balloon\2k25\amd64\balloon.inf /install`, `vioserial\2k25\amd64\vioser.inf
  /install`, and `msiexec /i guest-agent\qemu-ga-x86_64.msi /qn`; `QEMU-GA`
  service is Automatic, `BALLOON` driver running, `balloon: 2048` in `qm`.
  Verified from the omp container: static IP `192.168.178.232`, hostname
  `win2025-test`, `InstallationType=Server Core`, no `C:\Windows\explorer.exe`,
  `sshd` Running, key-only SSH as `Administrator` with PowerShell as default
  shell, `qm agent 240 ping` OK, 4 GB RAM visible, boots from `hdd`.
- FreeBSD 230: `virtio_balloon` is built into GENERIC (`vtballoon0`), and
  `qemu-guest-agent` is installed via pkg with `qemu_guest_agent_enable=YES`;
  `qm agent 230 ping` OK, `balloon: 1024` in `qm`, 2 GB RAM visible.
- For BSD/Windows tests, reach VMs via `ssh root@192.168.178.41` -> `qm` or
  directly via their static IPs from the `omp` container (FreeBSD: `root`;
  Windows: `Administrator`).
- `omp`'s key is already authorized on the Proxmox host
  (`/etc/pve/priv/authorized_keys`), the Proxmox host's `/root/.ssh/id_rsa.pub`
  is authorized in `omp`, and both directions were verified over SSH.

### Running tests against the lab

- Repo inventory: `tests/proxmox/inventory.ini` (groups `linux`, `freebsd`,
  `windows`; root user, Windows overrides to `Administrator`) is meant to be
  used from the `omp` container.
- From `omp`: `ansible -i tests/proxmox/inventory.ini linux:freebsd -m ping`
  and `ransible adhoc "linux:freebsd" -i tests/proxmox/inventory.ini -m ping`
  both work for the 8 Linux/FreeBSD targets; use `--limit`/group names for OS
  subsets (e.g. Debian-family, RHEL-family, Alpine, Arch, SUSE).
- Full gate: `make check` inside the `omp` container (fast/probe/differential
  tests use locally installed ansible-core 2.22.1). The old laptop remains a
  fallback only; do not run OS-specific module tests against macOS.
- `tests/e2e` (podman) still exists for local container parity; on the
  Proxmox lab prefer the LXC/VM targets above for per-distro real-OS testing.
- Additional lab targets: `make lab-selinux-audit`, `make lab-snap-audit`,
  `make lab-storage-audit`, `make lab-parallel-bench`, and destructive
  `make lab-reboot-audit` (Alpine/FreeBSD actual reboot + wait_for_connection).

## Conventions
- Compatibility is measured, not assumed: any behaviour change should be justified by an e2e case or a test.
- Modules must be idempotent, report `changed` accurately, and honour `check`/`diff`.
- Unsupported features must fail loudly (`unsupported module 'x'`), never silently no-op.
- Keep third-party roles out of git (`tests/e2e/cases/*/setup.sh` clones them; they are ignored).
- Never commit secrets, vault passwords or private keys (see `.gitignore`).
- Roadmap: `COMPATIBILITY.md` (status) and the plan in `~/.claude/plans/` if present.
