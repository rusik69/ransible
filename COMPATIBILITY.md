# Compatibility with Ansible

Status is *measured*: `make e2e` runs each case with real `ansible-playbook` and with `ransible`
against fresh systemd containers (podman) and compares changed/failed/unreachable counts,
remote state and idempotence (second run = 0 changes).

## Unreleased

- **Full `ansible-config dump` parity**: all 218 base options plus every plugin-type
  section (608 lines for `--type all`) now match ansible-core 2.22, including env/ini
  precedence and formatting for bool/int/float/list/path/pathspec/pathlist/tmppath,
  absolute config paths, source annotations, and `--only-changed`. Verified across
  defaults and env/ansible.cfg overrides.
- **Native `community.general.xml`**: pure-Rust XML DOM + XPath 1.0 module
  (namespaces, predicates, `value`/`attribute`, `state: absent`,
  `add_children`/`set_children` with YAML or XML input, `insertbefore`/
  `insertafter`, `count`, `print_match`, `content: text|attribute`,
  `pretty_print`, `backup`, check mode and diff) preserving source attribute
  and namespace-declaration order. Matches real Ansible byte-for-byte on the
  `xml`, `xmlcheck` and `xmledge` probe fixtures (39 result checks).
- **Lookup expansion**: `community.general.dig` now parses SVCB/HTTPS, URI,
  CERT, EUI48 and EUI64 records in flat text mode (HTTPS output matches real
  Ansible for `cloudflare.com`), while flat=0 keeps the plugin's
  `supported_types` field set.
- **Native Kubernetes modules**: `kubernetes.core.k8s` (`create`/`update`/
  `patch`/`replace`/`apply`/`delete`, labels, `delete_all`, `wait`,
  `wait_condition`, `diff`, `hidden_fields`, check mode), `k8s_info`
  (`resources`/`api_found`, selectors, `metadata_only`, wait) and `k8s_scale`
  (`replicas`, `current_replicas`, `resource_version`, wait, check mode)
  backed by the target `kubectl` CLI. Exercised with a deterministic fake
  `kubectl` state machine; no Python Kubernetes client needed.

## Release v0.7.1 (2026-12-24)

- **Facts parity hardening**: `setup` preserves multiline environment values
  (such as `SUDO_COMMAND`), reports `ansible_is_chroot` when `/proc/1/root`
  cannot be read, and parses empty `capsh --print` capability lists like
  Ansible. `local-facts-audit` matches all 104 keys on the self-hosted runner.
- **All CI self-hosted**: every `ci.yml` and `release.yml` job runs on the
  Proxmox `ci-runner`; cross-target type checks use `make check-targets`,
  macOS compatibility audits run locally with fake tools, and each job isolates
  its pipx environment and collections.
- **Rootless e2e reliability**: the `e2e` job installs the required collections
  and `jmespath`/`ansible.windows`, injects SSH keys into cached images,
  retries container startup while stale rootless ports release, and requires
  SSH readiness before tests.
- **Audit harness fixes**: probe fixtures install their optional Python
  libraries and pin `umask 022`; `keyaudit` resets case-owned paths between
  engines; timezone `diff` matches Ansible. Full 25-case e2e and all 13 CI
  jobs pass.

## Release v0.7.0 (2026-12-22)

- **Release pipeline**: `.github/workflows/release.yml` runs only on the self-hosted
  Proxmox runner and publishes Linux x86_64 glibc + static musl archives with
  `SHA256SUMS` and build provenance; macOS/Windows/aarch64 remain source builds.
- **Native package modules**: `community.general.sysupgrade`, `opkg`,
  `slackpkg`, `xbps` and `portage` with result-key/message/argv/check-mode/
  idempotence parity; verified against real Gentoo/Portage 3.0.67 on the new
  `test-gentoo` LXC and deterministic package-manager doubles.
- **Native ZFS modules**: `community.general.zfs` and `zpool` backed by target
  `zfs`/`zpool`: dataset/snapshot/clone/volume CRUD, create-only properties,
  property diffs, pool/vdev lifecycle and check-mode dry runs; verified against
  real Ansible on FreeBSD 15 with file-backed ZFS pools.
- **Native lookups**: `community.general.passwordstore` (pass/gopass, subkeys,
  create/overwrite/preserve/timestamp/backup, secret redaction) and
  `community.general.keyring` (OS credential stores); lookup failure messages
  preserve FQCN spelling.

- **SELinux + cloud VM lab coverage**: Fedora 43 Cloud VM `test-fedora43-vm`
  (targeted/enforcing) and Ubuntu 24.04 Cloud VM `test-ubuntu2404-vm` (snapd
  2.78) added to the lab. SELinux facts now parse `SELINUXTYPE` and all
  `ansible_selinux` keys match real Ansible (`status=enabled`, `mode=enforcing`,
  `config_mode=enforcing`, `type=targeted`, policyvers=35); `stat` with
  `get_selinux_context=true` returns the real `[user, role, type, range]`
  context. Verified by `make lab-selinux-audit` and `make lab-facts-audit`
  (14/14 hosts).
- **Facts fixes from VM coverage**: device links (`ids`/`uuids`/`labels`/`paths`)
  plural mapping and partition UUIDs, Linux DNS `options` as a map, btrfs bind
  mount `,bind`, interfaces module/pciid/speed from sysfs, Alpine interface
  readdir ordering, Fedora `ansible_selinux.type`; full differential matches on
  all 14 lab hosts including the VMs.
- **Snap**: native `community.general.snap` parity for present/absent/
  enabled/disabled, check mode, version map, result keys (`snap_names`,
  `snaps_installed`/`removed`/`enabled`/`disabled`, `cmd`, `classic`, `channel`,
  `revision`) and apt+snap interaction on Ubuntu 24.04 VM; verified run+check in
  `make lab-snap-audit`.
- **Reboot/wait_for_connection**: platform-specific reboot behavior (Alpine
  `reboot`, FreeBSD `/sbin/shutdown -r +Ns` and `/sbin/sysctl kern.boottime`,
  macOS `who -b`), actual reboot verification on Alpine OpenRC LXC and FreeBSD
  VM (`make lab-reboot-audit`).
- **Storage modules**: privileged Debian `test-lvm` container (loop devices +
  LVM); `filesystem`/`lvg`/`lvol` create + idempotence match real Ansible,
  including `lvol` result keys, create `msg`, shrink wording, and missing-VG
  failure in check mode (`make lab-storage-audit`).
- **Homebrew services / launchd**: native `homebrew_services` and `launchd`
  modules (plist `RunAtLoad`/`KeepAlive` via `plutil`, launchctl state/lifecycle,
  all states + check mode); Darwin `service` routes to launchd. Differential
  audits with fake brew/launchctl/plutil pass in `make homebrew-services-audit`
  and `make launchd-audit`.
- **Podman aliases/modules**: `podman_image`/`network`/`volume`/`container`,
  `podman_pod` lifecycle and `podman_play`; connection tests cover podman/docker
  exec argv and kubectl context/namespace/container. Kubernetes `k8s` wait/diff
  modules remain explicit unsupported.
- **Callbacks**: native `community.general.unixy` and `community.general.dense`
  (plus existing selective/actionable). Dense output matches real bytes on the
  mixed local playbook; unixy result/task/recap lines match real formatting
  (including verbose dumps).
- **Server/UI**: login, logout and password-change activity-stream audit entries;
  Playwright browser e2e (`tests/ui/e2e.mjs`, `make ui-e2e`) verified job event
  drill-down and workflow visual editor save; wired into CI `ui-smoke` job,
  alongside macOS fact/homebrew/launchd audits in `macos-audit` (self-hosted
  Linux local/fake-tool audits).
- **Performance**: bounded parallel fact gathering measured on 11 lab hosts
  (forks 1/4/8 = 28.52/8.20/6.90 s, 4.13x speedup; `make lab-parallel-bench`);
  release benchmark 1/50/500 hosts tasks50 = 98 ms / 2.54 s / 43.48 s.
- **Native `community.general.dig` lookup**: built-in DNS client (UDP with TCP
  fallback, EDNS0, resolv.conf nameservers/search/ndots, `@nameserver`, qtype
  suffix/option, PTR reverse names) with flat strings or flat=0 record
  dictionaries for A/AAAA/CNAME/MX/NS/PTR/TXT/SRV/SOA/CAA and other common
  types. Matches real Ansible on common queries; `lookup(..., wantlist=...)`
  filtering and empty lookup list results fixed.
- **Selective callback**: `ANSIBLE_STDOUT_CALLBACK=community.general.selective` /
  `stdout_callback` renders only `print_action`-tagged tasks and failures with
  exact header/rule/recap formatting and suppressed-task dots; verified
  byte-identical against real Ansible. `community.general.actionable` emits
  real's exact removed-plugin error.
- **Connection/remote-user/port keywords**: task and play keywords now feed
  `ansible_connection`/`ansible_user`/`ansible_port` during connection
  resolution (`connection: local` works with explicitly listed hosts).

## Release v0.6.3 (2026-12-21)

- `ransible config dump` plugin sections for ansible-core 2.22 defaults:
  `BECOME`, `CACHE`, `CALLBACK`, `CLICONF`, `CONNECTION`, `HTTPAPI`, `INVENTORY`,
  `LOOKUP`, `NETCONF`, `SHELL`, `VARS`.
- `-t/--type all|base|<plugin-type>`, specific plugin-name filtering, and
  `--only-changed`/`--changed-only`; every emitted line matches real
  `ansible-config dump` for each tested type.


- **`ransible config dump` plugin sections**: `-t/--type`
  (`all`/`base`/plugin types), specific plugin filtering, and `--only-changed`,
  with ansible-core 2.22 plugin-default output for `BECOME`, `CACHE`,
  `CALLBACK`, `CLICONF`, `CONNECTION`, `HTTPAPI`, `INVENTORY`, `LOOKUP`,
  `NETCONF`, `SHELL`, and `VARS`. Every line matches real `ansible-config dump`
  for each supported type; base `(default)`/`(env: ...)`/config-path source
  annotations remain.

## Release v0.6.2 (2026-12-21)

- Native `ansible.utils.validate` JSON-schema filter: drafts 4/6/7/2019-09/2020-12,
  `draft`/`check_format` options, task vars/env, Python jsonschema 4.x error
  dictionaries, `$ref` evaluation-path schema paths, and oneOf ordering.
  Matches real Ansible across 18 schemas in the `ansible_validate` probe fixture.
- Allowed MIT-0 transitive dependency license in `cargo-deny`.


- **`ansible.utils.validate` filter**: native JSON-schema validation via the
  `jsonschema` crate (Draft 4/6/7/2019-09/2020-12), `draft`/`check_format`
  options (kwargs, `ansible_validate_jsonschema_*` vars, environment), and
  Python-jsonschema-shaped error dictionaries. Matches real Ansible across the
  `ansible_validate` probe fixture (18 schemas covering types, required,
  enum/const, numeric/string/array/object constraints, patternProperties,
  combinators, formats, `$ref`, nested properties, and multiple criteria).

## Release v0.6.1 (2026-12-21)

Round-7 follow-up release.

- **New lab coverage**: Fedora 43 (dnf5/Python 3.14), Rocky Linux 10.0,
  Ubuntu 26.04 LTS added to the Proxmox lab (11 hosts total including
  FreeBSD 15) with golden fact snapshots and full audit passes.
- **Facts / package managers**: Fedora distribution codename and `dnf5`
  `pkg_mgr`; Fedora dnf5 failure result shape; Rocky 10 depsolve error
  wording; `apt_repository` PPA apt-key/gpg checks, Launchpad HTTP 404 wording,
  and apt-key export failure/result parity across Debian 13, Ubuntu 24.04
  and 26.04.
- **Modules & filters**: `no_log` module option secrets (result retains values,
  display masks `$REDACTED$`); native `community.general.merge_variables`,
  `dependent`, `to_prettytable`, `hashids_encode`/`hashids_decode`,
  `random_pet`, and `json_query` backtick-plain literals.
- **CLI**: shared `--inventory-file`, password-file (`--connection-password-file`,
  `--become-password-file`) and `--sftp-extra-args`/`--scp-extra-args`/`-J`
  compatibility flags; `--version` propagated to subcommands.
- **Portability**: Unix-only SIGINT handling/libc dependency, verified across
  all 8 release build targets.

## Release v0.6.0 (2026-12-21)

Cross-distro compatibility release (Round 7). Validated across the Proxmox lab
(Debian 13, Ubuntu 24.04, Alpine 3.24, Rocky 9, AlmaLinux 10, Arch, openSUSE
Leap 16, FreeBSD 15, plus the Windows error matrix).

- **Facts & interpreter discovery**: Python-free fact probes on targets; real
  `discovered_interpreter_python` metadata, override precedence and warning
  wording when Python is present; ansible-core 2.22 OSDIST_LIST distribution
  facts; complete FreeBSD hardware/network/mount/devices/service facts; Linux
  network, mounts, block devices, capability and virtualization parity.
- **Modules**: native `community.general.apk`/`pacman`/`zypper`/`pkgng`/`sysrc`,
  apt/dnf check-mode simulation and error parity, OpenRC/FreeBSD service and
  user/group paths, FreeBSD package/service facts, mount/fstab and
  known_hosts/authorized_key result parity, check-safe
  `community.general.shutdown`.
- **CLI/ops**: `--step` prompts, SIGINT exit 99 without flushing handlers,
  fact-cache/gathering environment parity, hostname/timezone/locale_gen parity.
- **Lab & CI**: `make lab-distro-audit` (11 hosts: Debian 13, Ubuntu 24.04/26.04,
  Alpine 3.24, Rocky 9/10, AlmaLinux 10, Arch, openSUSE Leap 16, Fedora 43,
  FreeBSD 15), golden fact snapshots
  (`make lab-golden-audit`), `make lab-all`, nightly lab workflow, Linux lab
  rebuild script.

## e2e matrix (tests/e2e/cases)
| Case | Role / playbook | Status |
|---|---|---|
| app | local role w/ dependency, template, handlers, git, become_user | PASS |
| git-pip | geerlingguy.git, geerlingguy.pip | PASS |
| nginx | geerlingguy.nginx | PASS |
| security-ntp | geerlingguy.security, geerlingguy.ntp | PASS |
| apache, redis, postgresql, memcached, haproxy, java, nodejs, php, docker, certbot, pip-venv | geerlingguy roles | PASS |
| mysql | geerlingguy.mysql (native mysql_db/mysql_user via `mysql` CLI) | PASS |
| users, apt-mod, systemd-mod, uri-mod, modules2, archive-mod, stat-mod, dnf-mod (Rocky Linux 9 image, run manually: `E2E_VARIANT=rocky E2E_DOCKERFILE=Dockerfile.rocky make e2e-case CASE=dnf-mod`; passes locally on arm64, but the Rocky container's sshd drops connections on the hosted CI runners, so it is not in CI) | module parity probes: every task's changed/ok state, return-key set and resulting remote state compared with real Ansible (user/group, apt, systemd/service, uri/get_url, cronvar/acl/patch/…) | PASS |
| g-pip, g-ruby | geerlingguy.pip, geerlingguy.ruby | PASS |
| varnish | geerlingguy.varnish: Ansible's own run is unstable on the current Ubuntu image (apt repository key task); excluded from CI, kept for manual runs | n/a |

Offline tests (`cargo test`) additionally pin variable precedence, loop/skip output, module results,
inventory formats and ~90 filter/lookup results to real Ansible output (`tests/fixtures/prec`,
`tests/fixtures/compat`).

## Core features
| Area | Status |
|---|---|
| INI / YAML inventory, groups, ranges, patterns, group_vars/host_vars (inventory & playbook dir) | done |
| Dynamic inventory scripts (`--list`, `_meta.hostvars`) | done |
| Variable precedence (defaults < inventory < facts < play vars < vars_files < role vars < task vars < set_fact < role params < extra-vars) | done |
| Roles (deps, defaults, vars, handlers, tasks_from), include/import tasks & roles, blocks, handlers/listen, tags | done |
| Loops: loop, with_items/list/dict/first_found/fileglob/nested/subelements/together/sequence/indexed_items | done |
| `when`, `register`, `until`, `changed_when`, `failed_when`, `delegate_to`, `run_once`, `serial`, `environment`, `omit` | done |
| Jinja2 + Ansible filters/tests/lookups (core set) | done (see `src/template.rs`) |
| Ansible Vault 1.1/1.2: encrypted files, inline `!vault`, `vault` subcommand; interoperable with `ansible-vault` | done |
| SSH + local connections, sudo become (`ansible_ssh_pipelining` and the sftp/scp transfer mode are accepted but have no effect: commands and file contents already stream over a single ssh session) | done |
| `async`/`poll: 0` + `async_status`, `max_fail_percentage`, `any_errors_fatal`, rescue vars (`ansible_failed_task/result`) | done |
| `ansible.cfg` + `ANSIBLE_*` env, SSH password (needs `sshpass`) and become password, `docker`/`podman` connections, `-k/-K/-T/--start-at-task/--list-tags`, `ansible-playbook`/`ansible`/`ansible-vault` argv0 names, shell completions | done |
| `strategy: free` (each host runs the play at its own pace; `hostvars` of other hosts are not visible during the play), `add_host`, `group_by` | done |
| Collections: `ransible galaxy collection install ns.name[==ver]` (galaxy.ansible.com), roles inside collections by FQCN (`ns.coll.role`), `ansible-galaxy` argv0; Python plugins/modules inside collections are not executed (the common collection modules are native) | done |
| Vault ids (`--vault-id label@file|prompt`, labelled 1.2 headers; failures to decrypt a vars file are hard errors) | done |
| AWX-style web UI + REST API in the same binary (`ransible serve`): projects, inventories, credentials, templates, jobs with live output, users/roles, dashboard | done incl. schedules, notifications, activity stream, workflows with approvals, surveys, teams and object-level grants, built-in HTTPS, remote workers, SSO through a trusted reverse proxy, built-in OIDC login (authorization code + PKCE, `--oidc-*` flags) and LDAP bind login (`--ldap-*` flags, needs the OpenLDAP client tools) |

## Keywords, CLI and output
| Area | Status |
|---|---|
| `import_playbook` with `vars`/`when`/`tags`, `order:`, templated `serial` (floor like Ansible), `module_defaults`, `check_mode:`/`diff:` keywords, `loop_control` (`label`, `index_var`, `extended`, `loop_var`), `no_log` censoring, `--limit @file`, `group[a:b]` subscripts, leading `!`/`&` patterns | done |
| Inventory: INI literal_eval values, `host:port`, `ansible_group_priority`, multiple `-i`, `constructed` plugin (compose/groups/keyed_groups), TOML, `ansible-inventory --list --yaml/--export` | done |
| stdout callbacks: `default`, `minimal`, `oneline`, `null`, `json`, `result_format=yaml`; `ANSIBLE_CALLBACKS_ENABLED=profile_tasks,timer`; `dense` (live terminal redraw) is not implemented | done / partial |
| Connections: local, ssh (retries, ProxyJump via `ansible_ssh_common_args`), docker/podman/nerdctl, kubectl, lxc/lxd, chroot, buildah; become: sudo, su, doas, pbrun, dzdo, pfexec, ksu, machinectl (`become_flags`, `become_exe`) | done |
| Not supported (fail with an explicit message): `winrm`/`psrp` connections, `win_*` modules, `runas` become, Python-based collection modules | by design |
| Extra CLIs: `ransible doc`, `config`, `pull` (ansible-pull), `galaxy role init|list|remove`, `galaxy collection init|list|build`, `man` | done |
| AWX API extras: webhooks (GitHub/GitLab), `/api/v2/config/`, Prometheus `/metrics`, stdout `format=txt|ansi|json|html`, project update-on-launch, smart inventories (`kind: smart`, `host_filter` with name/group lookups), instance groups (`workers.instance_group`, templates run on `group:<name>`), custom credential types (env / extra_vars / file injectors; env is applied to local runs only), OIDC and LDAP login | done |

## Performance
`tests/bench/bench.sh` times 50 `command` tasks on local hosts (debug build, loaded laptop, so
indicative only): 1 host — ansible-playbook 13.2 s vs ransible 0.25 s; 20 hosts — 73.7 s vs 1.1 s.

## Modules (native)
See `ransible doc -l` for the full, authoritative list (it is generated from the dispatch table and checked by a unit test). Highlights: command shell raw script copy template file lineinfile blockinfile replace stat find fetch unarchive archive get_url uri apt yum dnf pacman zypper apk pip npm gem user group cron cronvar at systemd service mount lvg lvol filesystem parted acl capabilities iptables ufw firewalld selinux seboolean sefcontext git docker_container docker_image docker_network docker_volume docker_compose_v2 mysql_* postgresql_* htpasswd ssh_config nmcli patch expect and the control modules (debug set_fact assert fail meta add_host group_by …).

Anything else fails with `unsupported module 'x'` (never a silent no-op).

## ansible.builtin coverage
All 71 `ansible.builtin` modules are supported (import_*/include_* are handled by the executor).
`dpkg_selections`, `subversion`, `sysvinit` added (e2e: `legacy-mod`). Also added: `lineinfile search_string`,
`include_vars` dir options (`files_matching`, `extensions`, `ignore_files`, `depth`), `pip virtualenv*`,
`debug verbosity`. Known remaining ignored options: SELinux `seuser/serole/selevel`, `unsafe_writes`,
`find limit/age_stamp`, `set_stats aggregate/per_host`, `wait_for search_regex`, some `git`/`dnf` advanced flags.

## Round 4: depth audit (in progress)
- **Argument validation** (`src/modules/specs.rs`, generated from `ansible-doc -j` by `tests/tools/genspec.py`):
  unknown options, missing required options and invalid `choices` fail with Ansible's wording
  (`Unsupported parameters for (X) module: ...`, `missing required arguments: ...`, `value of state must be one of: ...`).
- **Option audit** (`tests/tools/optaudit.baseline`): a unit test fails when a documented option is neither handled in
  code nor on the baseline list (the backlog of options still ignored; shrink it, never grow it).
- **Probe fixtures** (`tests/fixtures/probe/*.yml` + `.expected`, frozen with `tests/tools/freeze.sh` from real Ansible):
  blockinfile, fetch, wait_for, find, git, copy, file, lineinfile, command, template. `probe_fixtures_match_ansible` replays them.
- Result-shape fixes found by probing: `exception` placeholder on failures, `changed_when_result`, `diff` lists,
  copy/lineinfile/blockinfile/replace/command/raw/fetch/find/wait_for keys, template newline handling and custom
  delimiters, registered values are never re-templated (Ansible marks them unsafe).
- Known deviations: unquoted decimal `mode: 640` is treated as octal 0640 (Ansible: 01200); Python-regex error
  texts differ; `copy` of a directory reports the quirky Ansible result only approximately.

### Round 4 additions
- Option audit baseline is now empty: every option documented by `ansible-doc` for `ansible.builtin` is either implemented
  or listed in `NOOP_OPTS` (`src/modules/mod.rs`: SELinux labels, `unsafe_writes`, python-bootstrap switches, TLS knobs curl
  handles itself, BSD-only user options). New modules/options must keep `documented_options_are_implemented_or_baselined` green.
- `setup` rewritten (`src/modules/facts.rs`): ~100 fact keys matching real Ansible on Debian/Ubuntu containers (hardware,
  DMI, devices, mounts, dns, env, date_time, lsb, ssh host keys, virtualization tech, capabilities ...), `gather_subset`,
  `filter`, `fact_path` local facts; fact gathering inherits the play's `become`/`environment` (e2e case `facts-keys`).
- `yum_repository` renders like Python's RawConfigParser (sorted sections/options, `repo`/`diff` result);
  `deb822_repository` follows the module's sorted field order; `package_facts` supports apt/rpm/pacman/apk with Ansible's entry keys.
- Check mode: modules without support (`uri`, `wait_for`, `tempfile`, `expect`, `raw`, `script`) skip with Ansible's messages.
- `environment` is exported (not a command prefix), merged play < block < task, and accepts a list of dicts.
- Unknown `ansible.builtin.*`/`ansible.legacy.*` module names abort before the run (`couldn't resolve module/action`).
- Not covered: Windows modules, `deb822_repository`/`package_facts` e2e (the stock container lacks python3-debian/python3-apt,
  so real Ansible cannot run them there), interface/network facts, LVM/devices detail.

### Round 4, part 2
- Probe fixtures now also cover: assemble, assert/fail, async/async_status, debug/ping/set_stats/group_by, environment, filters
  (160+ expressions), lookups, loops (`loop_control`, `with_*`), script, engine flow (block/rescue/no_log/throttle/delegate/until),
  ini_file, regex (look-around/back-references), include_vars, check mode.
- Behaviour fixes found that way: registered results of `no_log` tasks stay complete; printing an undefined value is an error;
  `with_sequence k=v`; loop results carry `msg`/`ansible_index_var`; `assert` prints its result (and fails with the expanded
  `fatal`); `async_status` job bookkeeping/cleanup; `csvfile`/`url` lookups, `subelements`, `combine(list_merge=...)`,
  `human_readable(unit=...)`, ~20 missing builtin filters/tests; `ansible_version` is 2.21.1.
- e2e additions: `accounts-cron` (user aging, authorized_key, cron), `systemd-results`, `net-facts`, `facts-keys`, `pkg-misc`.

### Round 5: ansible-core 2.22 alignment
Homebrew upgraded ansible-core 2.21 → 2.22 (ansible 15.1.0, python3.15); all probe baselines were re-frozen
against 2.22.1. Behaviour differences found and matched:
- **`ansible_parsed`** (new in 2.22): the task executor marks results of *executed* modules with `ansible_parsed: true`.
  It is absent from action-plugin-only tasks (`debug`, `set_fact`, `add_host`, `meta`, `gather_facts`, `noop`,
  `group_by`, `include_vars`, `assert`, `fail`, `pause`, `set_stats`, `validate_argument_spec`,
  `wait_for_connection`, `fetch`, `script`, `raw`), from skipped tasks, and from controller-answered results
  (`copy`/`template` with `force: false` over an existing dest — the action plugin never runs the module).
  The key is `Destination.NOT_CALLBACK`: registered variables carry it, callback output never prints it
  (stripped in `src/events.rs`).
- **`add_path_info`** (new in 2.22, `ansible.module_utils.basic`): every module result carrying a `path`/`dest`
  key is supplemented with file facts (`uid`, `gid`, `owner`, `group`, `mode`, `state`, `size`) when the file
  exists — e.g. `community.general.archive` results. Ransible mirrors this per module (`add_file_facts`).
- **`yum_repository`**: 2.22 dropped 10 options (`async`, `deltarpm_metadata_percentage`, `gpgcakey`,
  `http_caching`, `keepalive`, `metadata_expire_filter`, `mirrorlist_expire`, `protect`,
  `ssl_check_cert_permissions`, `ui_repoid_vars`); `specs.rs` was regenerated from `ansible-doc`, so ransible
  now rejects them with Ansible's wording.
- **`stat`**: platform-dependent fields `birthtime`/`flags`/`generation` (BSD/macOS `st_birthtime`/`st_flags`/`st_gen`).
- **`patch`** rewritten to `ansible.posix.patch` semantics: `src` required, `required_one_of` dest/basedir,
  `os.access`-style error wording, `is_already_applied` via `patch --dry-run`, apply with `--batch --reject-file=-`.
- **`get_url`**: HTTP failures report `msg: "Request failed with msg <response>"` (as `fetch_url`'s `info['msg']`).
- **`archive`** (community.general 14.1.0 semantics): fails with `Error, no source paths were found` only when the
  *expanded* path list is empty (everything excluded / no glob match); literal missing paths exit `changed: false`
  with the paths listed in `missing`; `dest_state` is `absent`/`archive`/`compress` by destination state/extension.
- Smaller 2.22 quirks: `debug` adds `msg: "Verbosity threshold not met."` when the task `verbosity` exceeds the
  display verbosity; `raw` in check mode reports `Task \`raw\` did not execute due to check_mode`;
  `with_together`/`with_zip` pad shorter lists with `None` like Python's `zip(*, strict=False)`.
- `ansible_version` reported by ransible is now 2.22.1 (matching the real core).
- New probe fixtures: replace, stat, slurp, unarchive, archive, patch, geturl, loops2 (+ flow fixture until_retries).
- Environment note: freezing the `unarchive` probe on macOS needs GNU tar (`brew install gnu-tar`) — real
  Ansible's `unarchive` refuses to handle tar archives without a GNU-flavoured `tar`/`gtar`.
- **`password_hash` platform dependence (measured):** with an explicit salt, real ansible's output differs by
  platform. On Linux (libxcrypt) `crypt_gensalt_rn` mangles the caller-supplied salt bytes (deterministically,
  length-preserving: `saltsalt` -> `n34PoBLM`); on macOS (Apple libcrypt has no `crypt_gensalt_rn`, so ansible
  builds the saltstring directly) the salt is honoured. Plain `crypt()` honours an explicit salt string on both.
  ransible honours the salt everywhere (matching macOS/passlib semantics — the portable, documented behaviour);
  the `filters` probe fixture asserts only the platform-neutral length, and full-hash correctness is covered by
  the `p18` compat fixture on both CI platforms.

### Secret masking (ansible-core 2.22)
ansible-core 2.22 registers secrets and masks every occurrence as `$REDACTED$` in display output
(console + json callbacks). Measured and matched:
- `register_secret` filter: validates (non-string -> "Secret must be a string"; empty-after-trim ->
  "Secret must not be empty after trimming whitespace"), registers the value, returns it **unchanged** —
  the `$REDACTED$` seen in output comes from display-layer masking, not the filter.
- `mask_secrets` filter: replaces every registered secret found in the value; optional `mask_placeholder`.
- Masking is **display-level**: registered variables keep their real value (a `no_log` task's registered
  result is complete); task banners/task names are masked too (verified via the `secrets` probe fixture).
- Registry semantics mirror `SecretMasker`: values stripped of `" \t\r\n"` before registration, empty-after-strip
  ignored, exact-substring case-sensitive matching, overlapping/touching spans merge into one placeholder.
- `password` lookup registers the generated/loaded password (as real ansible does).
- Also implemented in workstream K: `vars_prompt` private values auto-register; `_SECRETS_INPUT_FILES` /
  `_ANSIBLE_SECRETS_INPUT_FILES` parses, validates, and registers secrets (including executable inputs); and
  `no_log` option-value registration was verified with the root-capable BusyBox `user` differential.
  Vault/`--ask-pass` values never surface in output, so registration is unobservable.

### Workstream C: accepted-but-ignored options audit (NOOP_OPTS)
Every documented option ansible accepts that ransible used to ignore is now either implemented
(probe-verified against real ansible) or a measured no-op. Semantics were measured against
ansible-core 2.22.1 sources (`ansible-doc -s` + module code), one option at a time:

- **Implemented:**
  - `slurp.armor` (2.21+, default true): `false` -> content is the file as a utf-8 string,
    `encoding: utf-8` (probe `slurp`).
  - `stat.get_selinux_context` (default false): `true` -> `selinux_context: [null, null, null]`
    on non-SELinux hosts, matching `selinux_initial_context()` (probe `stat`). Real SELinux
    hosts would get real contexts — not reachable on macOS/CI; tracked in PLAN.md.
  - `find.read_whole_file` (default false) with `contains`: `false` -> pattern anchored at the
    beginning of each line (`re.match`); `true` -> search anywhere (`re.search`) (probe `find`).
  - `include_vars` dir-mode extension validation: unknown-extension files **fail the task**
    with ansible's wording by default; `ignore_unknown_extensions: true` skips them; the
    `extensions` option widens the accepted set; single-file mode never validates
    (probe `include_vars`).
  - `include_vars.hash_behaviour: merge`: deep-merges loaded hashes into existing host vars
    for keys that already exist (`combine_vars(merge=True)`; probe `include_vars`).
  - `copy.local_follow` (default true dereferences): `false` recreates source symlinks as
    symlinks on the destination (controller-side sources; probe `copy`).
- **Measured no-ops (= parity), documented in `NOOP_OPTS`:** python-bootstrap options
  (`apt.auto_install_module_deps`, `dnf5.auto_install_module_deps`,
  `apt_repository.install_python_apt`, `deb822_repository.install_python_debian` — ransible
  modules are native, nothing to bootstrap), platform-restricted options (`user.authorization`
  Illumos-only, `user.login_class` BSD-only), perf knobs (`gather_facts.parallel`,
  `unarchive.io_buffer_size`), display-only switches (`pause.echo`, `expect.echo`,
  `assert.quiet`), and `set_fact.key_value` (the `key=value' notation is parsed by the
  playbook parser, not the module).

### Workstream D: module/facts coverage (2.22)
- `setup.device_links` now carries the `paths` key (real 2.22 `get_all_device_links` emits
  ids/uuids/labels/paths/masters; ransible previously lacked `paths`).
- `git` CVE-2026-84503 (argument injection via dash-leading repo URLs, e.g.
  `--upload-pack=…` → RCE): ransible inserts `--` before the repo positional in `ls-remote`
  (clone=false) and `clone`. Real ansible-core 2.22.1 does not fully contain the fix, so
  this is a defensive hardening; covered by the integration test
  `git_dash_lead_repo_cannot_inject_options` (asserts no injection and "pwned=no").
- dnf5 parity verified: dnf5 routes to the `dnf()` implementation; option sets identical
  except the two documented no-ops (`dnf.use_backend`, `dnf5.auto_install_module_deps`).
- `tempfile` parity fix: replaced the `mktemp {base}/{prefix}XXXXXX{suffix}` shell-out (BSD
  vs GNU mktemp disagree on non-trailing X templates; GNU rejects them outright) with python
  `tempfile` semantics — name = prefix + 8 random chars `[a-z0-9_]` + suffix generated in
  Rust, created exclusively (file 0600 via `umask 077`+noclobber, dir 0700 via
  `mkdir -m`), with the real module's prefix/suffix component-validation failure wording.
- New probe fixtures (frozen vs real ansible 2.22.1, all matching): `cron` (uses
  `cron_file`; macOS TCC blocks user crontab for both implementations), `shell` (confirms
  real shell expansion semantics for unset vars), `tempfile` (random-name shape + file/dir
  existence), `expect` (needs the `expect` binary on target; freeze machine needs `pexpect`).
- Follow-up workstreams completed: BusyBox `user`/`group` (Alpine), macOS `setup` facts parity,
  real SELinux host facts/`stat` contexts, and recursive-copy result shapes.

### Workstream E: template engine audit (2026-12-06)
Measured against real ansible-core 2.22.1 (homebrew ansible 15.1.0).

Parity matrix (name level): all 124 builtin filters, 82 tests and 25 lookups that
`ansible-doc -l` lists exist by name in ransible; unknown names fail loudly, so the scan
is meaningful. Semantic audit of every previously-uncovered filter/test (44 filters,
52 tests) against real ansible found these gaps, all now fixed and covered by the
`tpl_parity` probe fixture:

- `pprint`: was minijinja's builtin (trailing commas, multi-line); now python
  `pprint.pformat` parity (sorted dict keys, single line, python repr semantics).
  Limitation: python's width-80 wrapping is not replicated (single line only).
- `realpath`: was `std::fs::canonicalize` (required the path to exist); now python
  `os.path.realpath` semantics (absolutise against cwd, resolve symlinks
  component-wise, collapse `.`/`..`, works for non-existent paths).
- `urlize`: was an identity no-op; now markupsafe/jinja2 parity (html-escape text,
  wrap URL-ish tokens in anchors, `www.` gains an `https://` href, bare emails become
  `mailto:` anchors, trailing punctuation stays outside the link).
- `file`/`stat` mode: an *int* `mode:` is the raw permission mask (python parity:
  `mode: 640` decimal == 0o1200 → `--w------T` + sticky); a *str* mode is parsed as
  octal/symbolic (`mode: "640"` → 0o640). Previously ransible parsed everything as
  octal-ish text.
- stat mode special bits on macOS: BSD `stat -f %Lp` drops setuid/setgid/sticky, so
  stat/file results under-reported modes and the file module was non-idempotent for
  special-bit modes; BSD branches now use `%p` (full mode incl. type bits) masked to
  0o7777 (`norm_mode`), matching python's `stat.S_IMODE`.
- `started`/`finished` tests: real ansible returns True when the key is absent
  (non-async result); ransible now matches (minijinja `get_attr` yields
  `Ok(Undefined)` rather than an error for missing keys).

Documented divergences (deliberately not fixed):

- `attr` filter: real ansible does python `getattr` (errors on dicts); ransible's
  minijinja `attr` accesses keys. Obscure filter, python-object oriented.
- `extract` filter: listed by `ansible-doc -l` but errors on every input tried —
  broken in real ansible; not implemented.
- String-literal escapes: jinja2 keeps backslashes in string literals raw
  (`"a\\b"` is 4 chars), minijinja processes escape sequences (3 chars). Templates
  that rely on jinja-level escapes behave differently; YAML-level escapes
  (double-quoted scalars) are processed identically by both. Probe fixtures feed
  escape-sensitive inputs via YAML vars to stay comparable.
- Lenient-input class for result tests: some real-ansible tests error on unexpected
  input types (e.g. `is_abs` on an int raises); ransible is lenient and returns a
  boolean instead.

### Workstream F: CLI/config (2026-12-06)
- `config dump` now matches `ansible-config dump` byte-for-byte for every option ransible
  honours (verified by the `config_dump_matches_ansible` integration test against the real
  binary under a clean env): value-source annotations `(default)` / `(env: ANSIBLE_X)` /
  config-file path, python repr values (`True`/`False`, `None`, `['a', 'b']`), alphabetical
  order, `CONFIG_FILE() = None`.
- New env/config support: `ANSIBLE_BECOME_FLAGS` (+ ini `[privilege_escalation]
  become_flags`, + `--become-flags` CLI flag, wired into connections), `ANSIBLE_STDOUT_CALLBACK`,
  `ANSIBLE_CALLBACKS_ENABLED`, `ANSIBLE_FORCE_COLOR`/`ANSIBLE_NOCOLOR`, `~`-expansion of env
  `ANSIBLE_ROLES_PATH`.

`ANSIBLE_*` environment matrix (run-affecting vars ransible honours):

| env var | honoured | notes |
|---|---|---|
| `ANSIBLE_CONFIG` | yes | config file override (highest precedence) |
| `ANSIBLE_INVENTORY` | yes | |
| `ANSIBLE_ROLES_PATH` | yes | `~`-expanded |
| `ANSIBLE_REMOTE_USER` | yes | |
| `ANSIBLE_FORKS` | yes | |
| `ANSIBLE_HOST_KEY_CHECKING` | yes | |
| `ANSIBLE_PRIVATE_KEY_FILE` | yes | |
| `ANSIBLE_VAULT_PASSWORD_FILE` | yes | |
| `ANSIBLE_BECOME` / `_BECOME_USER` / `_BECOME_METHOD` / `_BECOME_FLAGS` | yes | become_flags new in F |
| `ANSIBLE_SSH_ARGS` | yes | |
| `ANSIBLE_TIMEOUT` | yes | |
| `ANSIBLE_STDOUT_CALLBACK` / `ANSIBLE_CALLBACKS_ENABLED` / `ANSIBLE_CALLBACK_RESULT_FORMAT` | yes | display |
| `ANSIBLE_FORCE_COLOR` / `ANSIBLE_NOCOLOR` / `NO_COLOR` | yes | force wins over nocolor |
| `ANSIBLE_LIBRARY` | yes | checked for role/task path resolution |
| `ANSIBLE_PIPELINING` | **no** | ransible has no ssh pipelining (perf-only) |
| any other `ANSIBLE_<OPTION>` | **no** | real ansible maps every config option to an env override; ransible honours the run-affecting subset above and ignores the rest |
| `ANSIBLE_ADMIN_PASSWORD`, `ANSIBLE_SECRET_KEY`, `ANSIBLE_EXTERNAL_URL`, `ANSIBLE_SERVER`, `ANSIBLE_WORKER_TOKEN`, `ANSIBLE_DATA_DIR` | yes | ransible server extensions, not ansible-core options |

Full `ansible-config dump -t all` parity is implemented: all base and plugin options,
env/ini overrides, source annotations, and `--only-changed` match real ansible byte-for-byte
after normalising the random `DEFAULT_LOCAL_TMP` suffix.

### Workstream G: forward-looking ansible-core 2.24/2.25 (tracked 2026-12-06)
Announced removals affecting Ansible-compatible engines, measured against the 2.22
changelog/porting guide and ransible sources:

- **2.24: rc-based failure inference removed.** In 2.22 a result with a non-zero `rc` and no
  `failed` key fails the task (with a runtime deprecation warning); in 2.24 `rc` receives no
  special handling (task stays ok). Ransible determines failure **only** from the explicit
  `failed` result key (`src/executor/module_run.rs`) — it never inferred failure from `rc`,
  i.e. it already behaves like 2.24 here. No action needed; ransible's own modules always set
  `failed` explicitly. Third-party python modules are unsupported (fail loudly), so the
  inference difference cannot surface.
- **2.25: `skipped` removed from module/action results.** Modules must not return a `skipped`
  key (use `when:`). Ransible's modules never emit a `skipped` result key (skip is a task-level
  status); the result-key read path in `module_run.rs` becomes dead upstream and stays harmless.
- Other 2.24/2.25 removals are python plugin-API only (`module_utils.six`, `get_all_subclasses`,
  `AnsibleActionSkip`, `run_cmd(live=)`, `heuristic_log_sanitize`, `remove_values`/`sanitize_keys`)
  — not applicable to ransible's native modules.
- Community direction: `apt_key`/`apt_repository` deprecated in favour of `deb822_repository`
  (ransible implements `deb822_repository` in `src/modules_extra/`).

When 2.24/2.25 land, re-run the probe-drift CI jobs (pinned to the previous minor) to catch
new behaviour before baselining.

### Workstream H: BusyBox user/group modules (2026-12-06)
Measured against real ansible-core 2.22.1 (homebrew ansible 15.1.0) on alpine:3.20
(BusyBox 1.36.1) over ssh. Real ansible picks the `BusyBox`/`Alpine`/`Buildroot`
subclasses of `user`/`group` by *distribution*; ransible detects BusyBox userland by
tooling instead (`useradd`/`groupadd` absent while `adduser`/`addgroup` present).
Edge case: Alpine with the `shadow` package installed has both tool families — real
ansible still uses the BusyBox classes there, ransible then uses the shadow-utils
path; the end state converges (both produce `name:x:...` passwd entries).

`user` on BusyBox now mirrors `BusyBox.create_user`/`remove_user`/`modify_user`
command-for-command:

- create: `adduser -D [-u] [-G] [-g] [-h] [-s] [-H] [-k] [-K UMASK=] [-S] [-K UID_MIN/MAX=]`,
  then `chpasswd --encrypted` with `name:password` on stdin (stored verbatim in
  /etc/shadow, like real ansible), then `adduser name group` per additional group.
  `non_unique`, `expires`, `password_lock` semantics match `_build_password_string`
  (lock prepends `!`, unlock strips one leading `!`, a lone `!` stays, unset keeps an
  already-locked account locked). `-K` options fail exactly like real ansible
  (busybox adduser rejects them).
- absent: `deluser name [--remove-home]`; `force` has no BusyBox equivalent (ignored,
  parity).
- modify: group membership via `adduser name group`/`delgroup name group` (symmetric
  difference vs. the /etc/group member lists, primary group excluded by gid), password
  via `chpasswd --encrypted` (update_password honoured), uid/gid/comment/home/shell via
  a direct /etc/passwd line rewrite (same field-for-field comparison as the real class).
  `expires` and `password_expire_account_disable` are ignored (the real BusyBox class
  ignores them too); `password_expire_min/max/warn` go through the shared chage loop
  (fails loudly when chage is absent, as on real ansible).
- missing-home creation after modify now matches ansible main() on every platform:
  the home dir is created when missing (except the PLACEHOLDER_HOME_DIRS set
  `/nonexistent`, `/dev/null`, `/var/empty`), regardless of whether `home:` was given.

`group` on BusyBox mirrors `BusyBoxGroup`: create via
`addgroup [-g GID] [-S] [-K GID_MIN/MAX=]` (no `-o` for non_unique — addgroup has
none); `state: absent` with `force:` fails with the real module's exact message
("The force option is not supported for group deletion on this platform."); a gid
change rewrites /etc/group in place after the `:gid:`-in-use check (which fails with
`gid 'X' in use`, including under --check).

Verification: `tests/tools/busybox_parity.sh` — differential test that runs the same
user/group scenario with ransible and real ansible-playbook against a fresh alpine
container over ssh and compares recap columns, per-task changed breakdown and state
snapshots (/etc/passwd, /etc/group, /etc/shadow, id output, home dir modes) across
two runs. PASS.

### Workstream I: macOS setup facts parity (2026-12-06)
Measured against real ansible-core 2.22.1 (homebrew ansible 15.1.0) on macOS
localhost: real's `setup` exposed 99 `ansible_facts` keys, ransible 92 — ransible
was missing the whole network fact family plus Darwin hardware keys, and emitted 33
Linux-only keys real does not produce on Darwin. Both key sets now match exactly
(modulo `discovered_interpreter_python`, below); stable fact values match too.

- `setup` on Darwin now mirrors ansible's Darwin collectors:
  - network (`GenericBsdIfconfigNetwork`, network/generic_bsd.py): GATHER collects
    `ifconfig -a` and `route -n get [-inet6] default`; a Rust port of the parser
    produces per-interface facts keyed by interface name (device, flags, ipv4[],
    ipv6[], macaddress, mtu, type, options, media/status/lladdr where present),
    `interfaces` (name-sorted), `all_ipv4_addresses`/`all_ipv6_addresses` (real's
    exclusion rules: 127.*, ::1/::1/128, fe80::1%lo0) and `default_ipv4`/
    `default_ipv6` merged with `merge_default_interface` semantics (interface
    fields minus address lists, plus the matching address entry; `{}` when the
    route lookup yields nothing).
  - hardware (`DarwinHardware`, hardware/darwin.py): `model`/`product_name`
    (= `hw.model`), `osversion`/`osrevision` (`kern.osversion`/`kern.osrevision`),
    `processor`/`processor_cores`/`processor_vcpus` as sysctl strings (the
    machdep.cpu branch; system_profiler fallback when brand_string is absent),
    `memtotal_mb` (`hw.memsize`), `memfree_mb` (vm_stat wired+active+inactive
    pages × `hw.pagesize`), `uptime_seconds` (`kern.boottime`), `loadavg`
    (`sysctl vm.loadavg` — two-decimal precision vs real's full-precision
    `os.getloadavg()`; key parity is the contract).
  - distribution: `distribution`=MacOSX, `distribution_version` from
    `sw_vers -productVersion`, `distribution_release`=kernel release (real's
    `platform.release()`); the Linux-only `distribution_file_*` keys are
    suppressed on Darwin.
  - `pkg_mgr`=homebrew (brew→homebrew mapping), `service_mgr`=launchd,
    `user_gecos` via `dscacheutil` (getent is absent on macOS), empty
    `virtualization_*` (ansible has no Darwin virtualization collector).
  - `selinux`: real's `HAVE_SELINUX` is the loadability of `libselinux.so.1`
    (its compat shim CDLLs it); when it cannot load, real reports
    `{"status": "Missing selinux Python library"}` and
    `selinux_python_present: false`. Ransible now probes the same library via
    ctypes on every platform — which also makes `selinux_python_present` correct
    on Linux (true wherever libselinux exists, matching real).
- Linux-only keys suppressed on Darwin: DMI family (bios_*, board_*, chassis_*,
  product_serial/uuid/version, system_vendor, form_factor), machine_id,
  cmdline/proc_cmdline, devices/device_links, lvm, mounts, memory_mb,
  swapfree_mb/swaptotal_mb, processor_count/nproc/threads_per_core,
  distribution_file_parsed/path/variety.

Known divergences (documented, not chased):
- `discovered_interpreter_python` — emitted only by real ansible; it is an
  artifact of ansible's interpreter-discovery pipeline, which ransible does not
  implement. Excluded from the parity test.
- `machine_id` — ransible emits the key (empty string) when /etc/machine-id is
  absent (alpine); real omits it entirely. Linux-side; candidate follow-up.
- `selinux.type` — on selinux-enabled systems real adds a `type` key (policy type
  via the selinux library); ransible's enabled branch reports
  status/mode/config_mode/policyvers only. Candidate follow-up.

Verification: integration test
`setup_facts_keyset_matches_ansible_on_macos` (tests/integration.rs) compares the
`ansible_facts` key sets of both engines on macOS (skips off macOS or when real
ansible is absent); e2e case `facts-keys` (ubuntu containers) still passes.

### Workstream J: facts residue (2026-12-07)

- `machine_id` now follows real's platform.py exactly: dbus file first, then
  /etc/machine-id, key omitted when neither file has content (alpine parity,
  verified differentially vs real ansible 2.22.1).
- `loadavg` now comes from `os.getloadavg()` on every platform (real's
  LoadAvgFactCollector), giving full double precision on Linux and Darwin
  instead of the 2-decimal /proc and sysctl views. Verified identical values
  on macOS and alpine.
- `selinux` facts now mirror real's SelinuxFactCollector via the same ctypes
  call sequence as its compat shim, adding the `type` key and int `policyvers`
  on selinux-enabled systems. The enabled branch is unverified (no SELinux
  host available); the library-missing branch is verified on macOS/alpine and
  the disabled branch on ubuntu (e2e facts-keys).

### Workstream K: vars_prompt + secrets input files (2026-12-07)

- `vars_prompt` implemented (play-level) with do_var_prompt parity: entry
  templating, -e-only suppression, prompt message formats, hidden private input,
  confirm loop, default fallback, the to_text(None)->'None' quirk, private
  secret registration, encrypt hashing, unsafe -> never-re-templated, deduped
  non-interactive warning. Probe fixture `vars_prompt` (frozen vs real 2.22.1).
- `_SECRETS_INPUT_FILES` implemented: pathlist resolution parity ({{CWD}}, ~,
  env vars, relative->absolute), executable files run with stdout parsed,
  validation error bodies identical to `_secret_input.py`, dump line matches
  byte-for-byte, unit-tested.
- no_log option values: probed, no observable gap (copy.content identical on
  both engines; root-only options covered by the BusyBox parity test).

### Workstream L: recursive-copy result shape (2026-12-08)

- `copy` of a directory now reproduces the real action plugin's shape rule
  exactly: a source tree with exactly one regular file yields that file's module
  result (last-module-wins `changed` quirk included); any other tree (including
  an empty one) yields the minimal `{dest, src, changed}` shape with a
  trailing-slash `dest` and no `ansible_parsed` key.
- rsync trailing-slash semantics for `src`, `local_follow` symlink handling
  (file symlinks dereferenced and counted as files, directory symlinks walked
  with a circular guard, broken symlinks recorded as symlinks), and REAL_FILE_ARGS
  forwarding to the directory/symlink file-module calls (owner/group/mode/
  directory_mode now reach subdirectories and symlinks, like real).
- Empty source dir: `changed: false`, nothing created (real parity).
- Probe fixture `copydir` (10 cases) is byte-identical to real 2.22.1.

## Round 6: validation parity, audit harnesses, hygiene (2026-12-19)

A second compatibility pass focused on argument validation, error wording and
the audit tooling that finds future drift. Measured against ansible-core 2.22.1
(homebrew ansible 15.1.0) on localhost.

### Validation parity (`src/modules/mod.rs`, `tests/tools/genspec.py`)

- **Argument-validation order** now matches ansible's `ArgumentSpecValidator`:
  required arguments, then choices/types, then unsupported parameters. Previously
  ransible reported unsupported-parameters first, so a task with both a missing
  required option and an unknown option failed with the wrong message.
- **`apt` canonical option name**: the docs present `name` with aliases
  `[package, pkg]`, but the module's runtime `argument_spec` uses `package` as the
  key with `[pkg, name]` aliases. ansible's messages use the runtime key, so
  `genspec.py` now reconciles doc options against the runtime spec (the only
  builtin module with this divergence).
- **Internal arguments** (`_diff_peek`, `_original_basename`) appear in the
  "Supported parameters" list only for modules whose runtime `argument_spec`
  actually contains them (`file`: both, `copy`: `_original_basename`); the docs
  never mention them, so this is captured from the module source at gen time.
- **`ansible.legacy` labels**: `uri` and `assemble` are executed by their action
  plugins under the `ansible.legacy` namespace, so their validation messages say
  `(ansible.legacy.uri)` / `(ansible.legacy.assemble)`; added to the label set
  (alongside command/shell/script/raw).
- **Action-plugin pre-checks** run before the module's argument spec is checked
  (the module never executes on these failures, so no `ansible_parsed`):
  - `copy`/`template`: src/content/dest presence, src+content mutual exclusion,
    in the action plugin's order (`src (or content) is required`,
    `dest is required`, `src and content are mutually exclusive`,
    `can not use content with a dir as dest`); `template` checks src+dest together
    (`src and dest are required`).
  - `template` delegates to the copy action plugin: its "Supported parameters"
    list and label are copy's (`ansible.legacy.copy`), and its own jinja options
    (trim_blocks, lstrip_blocks, delimiters, ...) are consumed with non-strict
    coercion and are therefore excluded from strict type validation.
  - `unarchive`: copy/remote_src mutual exclusion, src/dest presence, and the
    `dest '<x>' must be an existing dir` stat (which needs the connection).
- **Argument type validation** (`bool`/`int`/`float`) reproduces ansible's
  `argument '<x>' is of type <native> and we were unable to convert to <want>:
  <why>` wording. Documented divergence: the bool error's "Valid booleans
  include: ..." tail is a Python set iteration order in real ansible and is not
  deterministic across runs; ransible emits a fixed order.

### YAML parse errors (`src/playbook.rs`)

- Parse failures now render ansible's `Origin:` block: `Origin: <file>:<line>:<col>`,
  a blank line, a numbered source excerpt around the offending line and a
  `^ column N` caret. Documented divergence: the message wording comes from
  serde_yaml ("mapping values are not allowed in this context ..."), which differs
  from ansible's own YAML parser ("Colons in unquoted values must be followed by
  a non-space character."); the Origin format and location match.

### Audit harnesses (`tests/tools/`)

- **`keyaudit.py`** (return-key differential): runs every module in
  `keyaudit.cases` through real ansible-playbook and ransible on the local
  connection and diffs the sorted result-key sets (noise keys filtered). 17
  localhost-safe modules, clean vs real ansible. CI job + `make keyaudit`.
- **`erraudit.py`** (error-text differential): runs every invalid-argument case in
  `erraudit.cases` and compares the failure `msg` verbatim, normalising the two
  known non-deterministic/action-plugin-only classes. 20 cases, clean. CI job +
  `make erraudit`.
- **`checkaudit.py`** (check-mode differential): runs every case in
  `checkaudit.cases` with `--check` and diffs the result shape (`changed`,
  `skipped`, sorted key set). 32 cases, clean. CI job + `make checkaudit`.
- **`idemaudit.py`** (idempotence differential): runs every case in
  `idemaudit.cases` twice and diffs the second run's shape — a second identical
  run must report `changed: false` on both engines. 23 cases, clean. CI job +
  `make idemaudit`.

Fixes the check-mode/idempotence audits surfaced (all verified against real
ansible-core 2.22.1):

- `file`: check mode reports the on-disk facts (gid/group/mode/owner/size/state/
  uid) only for an existing path; a path check mode would create returns
  `changed` + `path`/`dest` only (and `state: absent` for the absent no-op).
- `git`: check mode on a not-yet-cloned dest still runs `git ls-remote` against
  the repo (mirroring `get_remote_head()`), so an unreachable repo/ref fails the
  task instead of silently predicting `changed: true`.
- `sysctl`: `state=absent` on a key missing from the file is a no-op —
  `changed: false`, and the file is not created (real sysctl.py never sets
  `write_file` there).
- `known_hosts`: the result always carries a `diff` dict (compute_diff's
  before/after with `/dev/null` header when the file is missing), and echoes the
  supplied params (`name`, `key`, `path`, `hash_host` — with the documented
  defaults), matching real's `results = copy.copy(module.params)`.
- `git_config`: the `msg` contract — `"setting changed"` on change, `""` on
  no-op, `"no setting to unset"` for an absent no-op.

Platform-availability divergences (`service`/`apt`/`package`/`seboolean`/
`htpasswd` cannot run under real ansible on the macOS audit host) are out of the
localhost audit contract and belong to the container e2e suite; the cases files
document this.

- **Fuzz**: the Jinja/template evaluator joined the inventory/playbook/vault
  never-panic mutation fuzzers (`src/template.rs` `fuzz_tests`).

### Hygiene

- README "Supported"/"Not yet supported" rewritten (the old list still claimed
  Galaxy/Vault/free-strategy/async/callbacks were missing); stale server
  OIDC/LDAP "not yet" line corrected.
- Dependency bumps clear the `serde 1.0.229` yanked advisory; the rustls ring
  provider deprecation is documented (post-quantum KX needs aws-lc-rs, a second C
  toolchain the lean cross-target builds cannot carry).
- `IMPROVEMENTS.md` records the round-6 100-item plan and what landed vs what is
  blocked on per-distro containers / multi-day module work.

## Round 6b: container matrix, fact caching, gather_subset (2026-12-20)

The container-blocked items from round 6, unblocked with podman, plus fact
caching and the remaining `gather_subset` semantics.

### Container matrix (`tests/e2e/`)

- `Dockerfile.rocky` gains `python3-libselinux` so the SELinux fact branch is
  exercised (lib present, SELinux disabled in the libkrun VM — the disabled
  branch is what's verifiable here).
- `Dockerfile.debian-full` adds `python3-apt` + `python3-debian` so real ansible
  can run `deb822_repository`/`package_facts` deterministically (ransible modules
  are native and need neither).
- New e2e cases: `selinux-facts` (SELinux fact parity on the disabled branch),
  `deb822-pkgfacts` (deb822_repository create/idempotent/inline-key/absent +
  package_facts apt parity), and `facts-keys` extended with hardware fact value
  parity (devices/mounts/memory_mb/processor/lvm/dmi stable shapes).
- True SELinux-enforcing e2e (items 2/3/55's enabled branch) needs an SELinux
  host; the libkrun podman VM has no `/sys/fs/selinux` even with `--privileged`.

### Fact caching (`src/factcache.rs`, item 58)

- `fact_caching` / `fact_caching_connection` / `fact_caching_prefix` /
  `fact_caching_timeout` config (ansible.cfg `[defaults]` + `ANSIBLE_FACT_CACHING_*`
  env). Supported plugins: `memory` (default, process-local), `jsonfile`, `yaml`
  (file-backed). `pickle`/`redis`/`memcached`/`mongodb`/unknown fail loudly with
  an accurate message (exit 2), never a silent no-op.
- `gather_facts: smart` reuses cached facts for hosts that already have them and
  skips the setup task on a full hit; a miss gathers and stores. `gather_facts:
  true` always gathers (cache is write-through only for smart).

### gather_subset / ansible_local (item 52)

- `ansible_local` keeps its `ansible_` prefix in `ansible_facts` (ansible's
  `namespace_facts` strips the prefix from every fact *except* `ansible_local`);
  ransible's executor was stripping it too aggressively.
- `loadavg` is its own gather_subset (gathered under `all` or `loadavg`, not
  `hardware`), matching real's `LoadAvgFactCollector`.
- The `extra` subset and explicit `loadavg` subset are now honored by the
  `gather_subset` filter.
- `discovered_interpreter_python` was the one key-set divergence in round 6b;
  it is implemented in round 7 below.


## Round 6c: validation, filters, strategies, output/CLI, retries (2026-12-20)

Continuation of the round-6 plan (items 19-21, 32, 36, 42, 48, 60-61, 68-72,
75-76, 80, 93).

### Argument validation (`src/modules/mod.rs`, `tests/tools/genspec.py`)

- Validation order matches real: required arguments -> choices/types -> unsupported
  parameters (previously unsupported-params was reported first).
- Runtime `argument_spec` reconciliation: canonical option names/aliases come from
  each module's runtime spec (`apt` reports `package` with aliases `pkg`/`name`),
  and internal args (`_diff_peek`, `_original_basename`) are per-module instead of
  the previous "has a mode option" heuristic.
- `uri`/`assemble` failures use the `ansible.legacy.` action label like real.
- `copy`/`template`/`unarchive` action-plugin pre-checks run before module arg
  validation (`src (or content) is required`, `src and dest are required`, `src and
  content are mutually exclusive`, `can not use content with a dir as dest`).
- Bool/int/float type validation with Ansible's wording (the bool message's valid
  list order is nondeterministic in real Python, so that tail is canonicalised).

### Filters and lookups (`src/filters3.rs`, `src/lookup.rs`, probe `filters_utils`)

- `ansible.utils`: `get_path`, `index_of`, `keep_keys`, `remove_keys`,
  `replace_keys`, `consolidate`, `usable_range`, `network_in_usable`.
- `community.general`: `dict_kv`, `from_ini`, `to_ini`, `counter`,
  `unicode_normalize` (unicode-normalization crate), `to_time_unit` and the
  `to_seconds`/`to_milliseconds`/`to_minutes`/`to_hours`/`to_days`/`to_weeks`/
  `to_months`/`to_years` family, `random_mac` (seeded via `PyRandom`).
- Lookup `community.general.filetree` (walk, `exclude` regex, symlinks, state/src,
  mode/owner/group/size/mtime/ctime) — probe `filetree`.
- Open: `ansible.utils.validate`, `to_prettytable`, `hashids_*`;
  `dig`/`random_pet`/`passwordstore`/`keyring`/`merge_variables`/`dependent`.

### Engine / strategies / retries

- Strategy plugins: `linear`, `free`, `host_pinned` (forks-bounded), `debug`
  (non-interactive = linear); unknown strategy errors `Invalid play strategy
  specified: X` at play start (exit 1, after the PLAY banner). free/host_pinned
  defer the TASK banner to the first displayed result (single banner for a task
  shared by hosts) — probe `strategies`.
- `retries`/`until`: `retries: N` is N retries after the initial run (total N+1
  attempts); `until` without `retries` defaults to 4 attempts; retry line
  `FAILED - RETRYING: [host]: task (N retries left).` plus
  `Result was: <pretty json>` when verbose (`verbosity > 2` or
  `_ansible_verbose_always`, unless `_ansible_verbose_override`); callback result
  gains `attempts`/`retries`; final failed registered result has
  `attempts = total - 1` like real.
- `debug` results carry `_ansible_verbose_always` (stripped from registered
  top-level/loop results and callback JSON where real strips it); debug failures
  print cleaned pretty results, while task-args template/lookup failures stay
  compact.
- `command`: shell-builtin names are executed through `env` so `command: exit 3`
  fails with real's "Error executing command" rc=2 instead of running the shell
  builtin; rc-127 failures keep the argv `cmd` list.
- Handlers: `listen` topics + named notify verified identical (probe
  `handlers_listen`).

### Output, CLI and exit codes

- `display_ok_hosts` / `display_skipped_hosts` (`[defaults]` + env) suppress ok or
  skipped result lines and make the TASK banner lazy exactly like real's
  `_task_start`; `[defaults] callback_result_format` + `ANSIBLE_CALLBACK_RESULT_FORMAT`
  select yaml output; unknown `stdout_callback` errors `Could not load 'x' callback
  plugin.` (exit 1).
- `show_custom_stats` + `set_stats`: per-host (`_run` vs host) aggregation, deep
  dict merge, `+` for numbers/strings/lists, `aggregate: false` overwrite,
  mismatch ignored; `CUSTOM STATS:` block rendered like real's
  `v2_playbook_on_stats`.
- Exit codes: 1 generic error (missing playbook/invalid strategy), 2 host
  failures, 4 YAML/play-structure/unknown-module parser errors; top-level errors
  use `[ERROR]:` like ansible-core 2.22. Missing/failed inventory warns
  (`Unable to parse ...`, `No inventory was parsed ...`, `provided hosts list is
  empty ...`) and continues with implicit localhost, which no longer matches
  `all`. Integration test `playbook_exit_codes_and_parse_errors`.
- Ad-hoc CLI (`ansible` argv0): default `minimal` output, `-o/--one-line` ->
  `oneline`, `--list-hosts`, `-B/--background` + `-P/--poll`, `-t/--tree` (TreeSink
  writes per-host JSON via `_dump_results` rules), ransible's own `--output json`
  is long-only now (server job runner updated).
- Connections: any connection plugin outside
  local/ssh/smart/docker/podman/nerdctl/kubectl/lxc/lxd/chroot/buildah (including
  `winrm`, `psrp`, `paramiko_ssh`, unknown names) fails loudly
  `unsupported connection plugin 'x'` instead of falling back to ssh.

### Benchmarks

- `tests/bench/bench.sh` accepts a host list (e.g. `"1 50 500"`), a tasks file,
  `BENCH_RANSIBLE_ONLY`, and `BENCH_BASELINE` + `BENCH_MAX_REGRESSION_PCT` for a
  regression guard; `make bench` wraps it.

### Documented divergences (not chased)

- Real 2.22 prints `[ERROR]: Task failed: ...` + `Origin:` source excerpts for
  every failed task; ransible does not track per-node YAML positions for task
  failures, so those blocks are absent.
- `command`/`shell` result `start`/`end` timestamps are UTC in ransible (real uses
  local time).
- `-o` on adhoc does not emit real's deprecation warnings; community.general
  callbacks (`unixy`/`selective`/`actionable`/`counter_enabled`) remain
  unimplemented.


## Round 7: cross-distro fact parity and interpreter discovery (2026-12-20)

Driven by the first full `setup` differential across the Proxmox lab
(`tests/tools/lab_facts_audit.py`, `make lab-audit`): Debian 13, Ubuntu 24.04,
Alpine 3.24, Rocky 9, AlmaLinux 10, Arch, openSUSE Leap 16 and FreeBSD 15.
All 8 hosts now match real ansible-core 2.22.1 on the complete fact key set and
on every stable value (volatile counters, timestamps, environment and
holder/set ordering normalized by the audit).

### Interpreter discovery (`src/executor/module_run.rs`, `src/modules/facts.rs`)

- Discovers Python from `INTERPRETER_PYTHON_FALLBACK` (`python3.15` ... 3.9,
  `/usr/bin/python3`, `python3`, overridable via
  `ansible_interpreter_python_fallback`) on the target before the first
  Python-using module runs; skipped for pure action plugins, check-mode-skipped
  modules (`uri`, `wait_for`, `tempfile`, `expect`, ...) and implicit localhost.
- Discovery is only metadata: the probe uses shell `command -v`. If no
  interpreter is found, ransible records nothing and runs normally (modules and
  facts are native/shell); when one exists, Python is invoked only to populate
  `ansible_python`/`ansible_python_version` and the discovery fact/warning.
- Emits `discovered_interpreter_python` in `ansible_facts`, records it in the
  triggering task result (`ansible_facts` + `warnings` without the help link,
  matching real), prints the real `[WARNING]: Host 'x' is using the discovered
  Python interpreter at '/path', ... See https://docs.ansible.com/ansible-core/2.22/reference_appendices/interpreter_discovery.html ...`
  line once per host.
- Honors explicit `ansible_python_interpreter` / `ANSIBLE_PYTHON_INTERPRETER`
  (no discovery/warning/fact) and `auto`/`auto_silent`; passes the chosen
  interpreter to fact gathering so `ansible_python.executable` matches the
  discovered versioned path (e.g. `/usr/bin/python3.13`) on every distro.

### Linux distribution & system facts (`src/modules/facts.rs`)

- Emulates ansible-core's `DistributionFiles` OSDIST_LIST scan: `/etc/redhat-release`
  (Rocky/AlmaLinux, variety RedHat), `/etc/alpine-release` (Alpine, version from
  the file), allow-empty `/etc/arch-release` (Archlinux, no
  `distribution_file_parsed`), SUSE os-release (`openSUSE Leap`, release `0`),
  Debian best-version from `/etc/debian_version` (`13.6`, minor `6`) + codename
  from PRETTY_NAME, Ubuntu codename/version; `distribution_file_path`,
  `distribution_file_variety` and `distribution_file_parsed` now match.
- `lsb` only populated from actual `lsb_release -a` output or
  `/etc/lsb-release` (empty object on minimal images).
- `processor_vcpus` uses the cpuinfo formula (threads/core × sockets × cores);
  `processor_nproc` stays the affinity count; `system_capabilities_enforced`
  becomes `False` with empty capabilities for `Current: =ep`; `system_vendor`
  is raw DMI; `user_dir`/`user_shell` come from passwd, not `$HOME`/`$SHELL`.
- `locally_reachable_ips` parses `ip [-4|-6] route show table local` (busybox
  compatible), keeps `local` routes only, deduped in order.
- `all_ipv4_addresses` drops `127.*`, `all_ipv6_addresses` drops `::1`;
  `interfaces` follows real's `/sys/class/net` readdir order; ethtool features,
  timestamping, hw timestamp filters and `phc_index` are included when
  `ethtool` is present.
- Block devices: integer `sectors`/partition `sectorsize`, `scheduler_mode`,
  `support_discard` from `discard_max_hw_bytes`/`discard_granularity`, NVMe
  `serial`, full `links` maps and global `device_links` (ids/labels/masters/
  paths/uuids; masters from sysfs slaves), holders from dm names, PCI host
  description from `lspci -D`.
- Mounts: Linux includes dump/passno, statvfs block/inode/size fields and
  `uuid: "N/A"` with real's device/fstype filter; FreeBSD uses `/etc/fstab`
  entries plus statvfs data (no uuid/dump/passno, swap entries without stats).
- Virtualization host tech from `/sys/module` (`kvm`), Linux guest
  `container` marker added for lxc/docker/podman/openvz/containerd.

### FreeBSD facts (`src/modules/facts.rs`)

- Complete FreeBSD fact shape: GenericBsd network parsing (`ifconfig -a`,
  `route -n get [-inet6] default`, FreeBSD media line), memory from
  `vm.stats.vm.*`, swap from `swapinfo -k`, CPU from `dmesg.boot` +
  `hw.ncpu`, uptime from `kern.boottime`, fstab mounts with statvfs,
  `/dev` drive/slice `devices`, `pkg_mgr: pkgng`, `service_mgr: bsdinit`,
  virtualization from `kern.vm_guest`/`kldstat`, and no Linux-only keys
  (`cmdline`, `lvm`, `memory_mb`, `device_links`, `distribution_file_*`,
  processor extras).

### Python-free fact gathering (`src/modules/facts.rs`)

No target-side Python is used by the fact probes; Python is consulted only for
the optional `ansible_python` metadata when an interpreter is present:

- `loadavg`: `/proc/loadavg` on Linux, `sysctl -n vm.loadavg` on BSD/macOS
  (two-decimal precision, versus real's `getloadavg()` full precision — a
  documented precision divergence; value is volatile and excluded from the lab
  audit).
- `selinux`: library presence via `ldconfig -p`/lib paths, then
  `selinux_python_present`; status/enabled/policyvers/mode/type from
  `/sys/fs/selinux` and `/etc/selinux/config` instead of a Python ctypes probe.
- Mount sizes: Linux parses `/proc/mounts` and calls `stat -f -c
  '%S %b %f %a %c %d'` (GNU coreutils and busybox); FreeBSD parses `df -kP`,
  `df -iPk`, `dumpfs` (UFS `fsize`/`bsize`) and `stat -f %k` (msdosfs 512-byte
  blocks) per `/etc/fstab` entry.
- Interface order: `ls -U /sys/class/net` (readdir order) with `ip -o link`
  fallback for busybox (`ls -U` unsupported on Alpine).

Verified by running setup on all 8 lab hosts with an explicit nonexistent
`ansible_python_interpreter`: every non-Python fact key/value matched real
identical to the normal run; only `ansible_python`, `ansible_python_version` and
`discovered_interpreter_python` were absent.

### Verification

- New integration test `setup_facts_and_discovery_match_ansible` compares the
  selected distro/discovery facts against real `ansible-playbook` on an
  explicit inventory host (covers localhost discovery, not implicit).
- `make lab-audit` / `tests/tools/lab_facts_audit.py`: 8/8 lab hosts match.
- Lab smoke playbook (`file`/`copy`/`lineinfile`/`stat`/`slurp`/`find`/
  `command`/`shell`/`assert`) passes on all 8 hosts with the same changed count
  as real ansible.


### Round 7 follow-ups (2026-12-20)

- Interpreter config precedence: `ansible_python_interpreter` var >
  `[defaults] interpreter_python` / `ANSIBLE_PYTHON_INTERPRETER` (including
  `auto`/`auto_silent`); `ansible_interpreter_python_fallback` accepts a list or
  comma-separated string. Discovery results are cached per host for the run and
  reused from existing/cached facts (warning printed once; `meta: clear_facts`
  empties facts while keeping the cached path). When no interpreter exists the
  real `No python interpreters found for host 'x' (tried [...])` warning is
  emitted and ransible continues Python-free.
- Explicit nonexistent `ansible_python_interpreter` is accepted (documented
  divergence: ransible doesn't execute Python, so there is no failure).
- Ad-hoc terse callbacks strip `ansible_parsed` and `warnings` from the dumped
  result like real's `CallbackBase._dump_results`; JSON events retain warnings.
- Lab harnesses: `make lab-audit` (facts key/value), `make lab-subset-audit`
  (`gather_subset` key sets across 6 expressions x 8 hosts), and
  `make lab-module-audit` (module matrix summary diff + second-run idempotence +
  check-mode state contract + inventory `--list` JSON parity) all pass 8/8 hosts.


### Round 7 follow-ups: FreeBSD modules + Windows error matrix (2026-12-20)

- FreeBSD `package_facts`: detects `pkg` and mirrors ansible-core's PKG parser
  (`pkg query "%n\t%v\t%R\t%t\t%a\t%q\t%o\t%p\t%V"`): version `_revision`
  and `,port_epoch` splitting (epoch is an int 0 when absent, string otherwise),
  arch from `FreeBSD:15:amd64` -> `amd64`, category first path segment, prefix,
  installed timestamp, automatic/vital booleans. 501 packages exact match.
- FreeBSD `service_facts`: `service -e` enabled list, per-service `describe` +
  `status`; `running` sets `pid: "N/A"` (matching ansible-core 2.22's
  `stdout[0]` match bug), `is not running` -> `stopped`, otherwise `unknown`.
  32/32 services exact match.
- FreeBSD `service` module: rcvar discovery from `service <name> rcvar`, current
  value via `sysrc -n`, change via `sysrc key=YES|NO` then verified with
  `service <name> enabled`; state via `onestatus`/`onestart`/`onestop`/
  `onereload`; check-mode change returns `{changed: true, msg: "changing service
  enablement"}`; `enabled`/`state`/`name` result keys match real.
- New native modules: `community.general.sysrc` (present/absent/value_present/
  value_absent, `path`/`jail`/`delim`, value result semantics) and
  `community.general.pkgng` (present/latest/absent, cached, use_globs,
  rootdir/chroot/jail, ignore_osver, autoremove, check mode, stdout/stderr/
  lines, exact messages).
- FreeBSD `user` uses `pw useradd/usermod/userdel` + `chpass` + `pw lock/unlock`
  and reports group membership from `/etc/group` minus the primary group
  (`root` -> `operator`); `group` uses `pw groupadd/groupmod/groupdel` with
  `force` rejection on delete. User/group create/list/delete differentials match.
- FreeBSD `mount_facts` returns ansible-core 2.22's `mount_points`/
  `aggregate_mounts` shape (fstab entries + mounted `mount` entries such as
  `/dev`, `ansible_context`, statfs block/inode/size fields, `uuid: null`);
  volatile size fields vary only by the temporary module payload real Ansible
  copies to the target during execution. `ansible.posix.mount` fstab handling
  compares parsed fields (no spurious rewrite when formatting differs) and
  returns real's `src/opts/dump/passno/boot/fstab/backup_file/name/fstype` keys.
- `cronvar` returns `vars` as a list of variable names like real (was a map).
- Makefile/lab: `make lab-freebsd-audit` (`tests/tools/lab_freebsd_audit.py`)
  runs 26 differential checks on freebsd15 (facts, sysrc state machine, pkgng
  idempotent/check, service, user/group lookup + deterministic create/delete,
  cron/cronvar, mount check + fstab-untouched assertion). `make
  lab-windows-audit` (`tests/tools/lab_windows_audit.py`) verifies win2025 SSH
  reachability and loud rejection of winrm, psrp, win_ping and
  ansible.windows.win_ping. Windows fact gathering stays out of scope: real
  Ansible over SSH needs target Python and its winrm path needs pywinrm, neither
  present in the lab.


### Round 7 continued: cross-distro module audits + CLI/ops (2026-12-21)

- Package modules:
  - native `community.general.apk`: `/etc/apk/world` top-level checks, virtual
    package dependencies, `apk version` latest check, `--simulate` in check
    mode, Python-list messages (`installed ['busybox'] package(s)`), packages/
    stdout/stderr/lines and failure wording; matches real on Alpine 3.24.
  - native `community.general.pacman`: inventory (`pacman --query`,
    `--sync --list`, `--upgrades`), `--print-format` dry-runs, diff,
    packages/msg/changed, missing package failure, check-mode idempotence.
  - native `community.general.zypper`: `--non-interactive --xmlout` commands
    with `--dry-run` in check mode, installed filter, recommends/refresh/quiet
    options, exact cmd/rc/name/state/update_cache/reboot_required keys and XML
    error messages.
  - apt remove/install now execute real `--simulate` commands in check mode and
    report stdout/stderr; dnf check mode parses dry-run transactions (including
    EL9/EL10 result ordering and `No match for argument` no-op results).
- Service/OpenRC/FreeBSD: service failure messages use raw stderr/stdout (no
  command prefix); Alpine OpenRC uses `rc-service`/`rc-update` with `show`
  runlevel detection, check-mode early return and start/stop/restart parity.
- Fact gathering/timezone/hostname: `DEFAULT_GATHERING` (`ANSIBLE_GATHERING`)
  implicit/explicit/smart semantics and `ANSIBLE_CACHE_PLUGIN*` env names;
  smart cache gathers only misses and persists `discovered_interpreter_python`;
  hostname emits facts (`ansible_hostname`/`ansible_nodename`/`ansible_fqdn`/
  `ansible_domain`) and `name`; timezone validates `/usr/share/zoneinfo` on
  Linux, uses `setup-timezone` on Alpine and assumes UTC when FreeBSD
  `/etc/localtime` is absent; `locale_gen` returns real mechanism/name/
  ubuntu_mode keys, validation failure shape and check-mode behavior.
- Mount/keys: mount required-src errors and full result keys on Linux/FreeBSD
  without spurious fstab rewrites; `known_hosts` validates the supplied key
  host via `ssh-keygen -F`; `authorized_key` adds file stat keys (mode padded
  to 4 digits, owner/group/uid/gid/size/state=file).
- Reboot/shutdown: reboot check mode returns `{changed, elapsed:0,
  rebooted:true}`; `community.general.shutdown` added with check-safe
  platform-specific `shutdown_command`.
- CLI/signals: `--step` prompts per task (`y`/`n`/`c`), skipping without
  changing recap counts; SIGINT prints `[ERROR]: User interrupted execution`
  and exits 99 without flushing notified handlers (matches real).
- Lab harnesses:
  - `make lab-distro-audit` (`tests/tools/lab_distro_audit.py`): package,
    user/group, service, command, hostname, timezone, locale_gen, mount,
    known_hosts/authorized_key, cron/cronvar, reboot/shutdown checks across all
    8 lab hosts (4 workers; retries transient connection hiccups).
  - `make lab-golden-audit`: 8 normalized fact snapshots in
    `tests/fixtures/lab_facts/*.json` compared offline without real Ansible.
  - `make lab-all` and `.github/workflows/lab-nightly.yml` (nightly 02:30 UTC)
    run every lab audit; `tests/proxmox/rebuild_lab.sh` re-provisions the Linux
    LXC lab.
- Secrets/no_log: module `no_log` option values are registered as display
  secrets from generated `NO_LOG_OPTS` (runtime argument specs); results keep
  the real values and later output masks them (`uri.url_password` verified
  against real), while check-mode-skipped modules and action-stripped
  `copy.content` do not register.
- CLI: shared ansible-playbook flags/aliases now include
  `--inventory-file`, `--connection-password-file`/`--conn-pass-file`,
  `--become-password-file`/`--become-pass-file`, `--sftp-extra-args`,
  `--scp-extra-args`, `-J` ask-vault-password and propagated `--version` on
  subcommands; password file env vars (`ANSIBLE_CONNECTION_PASSWORD_FILE`,
  `ANSIBLE_BECOME_PASSWORD_FILE`) are honoured.
- Collection filters/lookups: native `community.general.merge_variables`,
  `dependent`, `to_prettytable`, `hashids_encode`/`hashids_decode`,
  `random_pet` (generated petname word lists), and `json_query` (including
  backtick-plain jmespath literals), verified against real with the new
  `extra_lookups`/`extra_filters`/`random_pet_query` probe fixtures.

### Round 7 modules, lookups and ZFS follow-up (2026-12-22)

- Added native package modules `community.general.sysupgrade`, `opkg`,
  `slackpkg`, `xbps` and `portage`; result keys, messages, check mode, argv and
  idempotence match real Ansible (deterministic fake package managers for
  sysupgrade/opkg/slackpkg/xbps and real Gentoo/Portage 3.0.67 on the new
  `test-gentoo` LXC).
- Added native `community.general.zfs` and `zpool` backed by the target's
  `zfs`/`zpool` commands: dataset/snapshot/clone/volume CRUD, create-only
  property validation, property diffs, pool create/destroy/add/remove, vdev
  layout normalization and check-mode dry runs. Compared byte-for-byte on
  result diff JSON against real Ansible on `freebsd15` with file-backed ZFS
  pools (normal and check-mode create/update/add/destroy, properties and
  idempotence).
- Added native lookup plugins `community.general.passwordstore` (pass/gopass)
  and `community.general.keyring` (OS credential stores); FQCN spelling is
  preserved in lookup failure messages, and `userpass` values are registered
  as redactable secrets like real Ansible.
- Added native `community.general.xml` (DOM + XPath 1.0, namespaces,
  children/value/attribute/count/print_match/content, pretty-print, backup,
  check mode and diff) and native kubectl-backed `kubernetes.core.k8s`,
  `k8s_info` and `k8s_scale` (create/update/patch/replace/apply/delete,
  wait/wait_condition, diff, selectors, scale). Verified by `xml`/`xmlcheck`/
  `xmledge` probes against real Ansible and a fake-kubectl module exercise.
