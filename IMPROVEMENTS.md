# ransible: 100 improvements (round 6)

Status snapshot (2026-12-19, v0.3.0, workstreams A–L of `PLAN.md` all landed):
132 supported modules, 49 probe fixtures, 40 e2e cases, empty `optaudit.baseline`,
`NOOP_OPTS` down to measured no-ops, baseline aligned with ansible-core 2.22.1.
The round-5 compatibility plan is nearly exhausted; this list covers what is
*still* open plus everything a project at this maturity needs next.

Method (unchanged): probe real `ansible-playbook` vs ransible, freeze as
`tests/fixtures/probe/*` (offline) or `tests/e2e/cases/*` (podman), fix, then
`make check`. Every item lands with a probe/e2e case or a unit test. Unsupported
features fail loudly, never silently no-op.

Items are grouped by area, not ranked by importance; within a group the order is
roughly the recommended execution order. Each item is one PR-sized batch.

## A. Close the remaining compatibility gaps — 1–18

1. Commit or finish the in-flight check-mode `copy` shapes work
   (`src/modules/files.rs`, `src/modules/mod.rs`, untracked `copycheck` fixture):
   the uncommitted diff adds the action-plugin check-mode shape matrix
   (differing content answered by the controller, identical content via the file
   module, `remote_src` executing the module). Freeze it, `make check`, land it.
2. ~~SELinux-enabled fact branch~~ — **partially done (round 6b)**: the Rocky
   e2e container now carries `python3-libselinux` and the `selinux-facts` case
   pins the lib-present/disabled branch; the *enforcing* branch still needs a real
   SELinux host (libkrun podman VM has no `/sys/fs/selinux`).
3. ~~`stat.get_selinux_context` on real SELinux hosts~~ — **blocked (round 6b)**:
   same SELinux-host limitation as item 2; the non-SELinux placeholder path is
   covered, the `secontext` value path is not.
4. Recursive-copy residual differences (workstream L): make walk order match
   real's readdir order (or document the divergence as unobservable), and replace
   the flat circular-symlink seen-set with real's per-branch ancestor set.
5. Full `ansible-config dump -t all` (~608 entries incl. per-plugin-type
   sections): emit plugin-section defaults so `ansible-config dump -t all` diffs
   shrink to a documented, whitelisted remainder.
6. Source-annotate CLI-provided values in the config dump (real ansible tracks the
   command line as a config source): `--extra-vars`, `-i`, `--become-flags` etc.
   should appear with their real annotation in the dump.
7. ssh pipelining: `ANSIBLE_PIPELINING`/`ansible_pipelining` currently has no
   effect. ransible already streams over a single ssh session, so this is a
   documented no-op — either wire the flag through to `ssh -o` tuning or keep it
   in the documented-ignored list with a measured note (do not leave it silent).
8. Interpreter discovery: real ansible emits `discovered_interpreter_python` and
   warns when a different interpreter is later discovered. Either implement the
   fact + warning or keep the documented divergence and add a probe that pins the
   exact wording ransible produces (so drift is caught).
9. ~~`password_hash` platform divergence~~ — **done (round 6b)**: differential
   e2e on the Debian-full container pins the documented behaviour.
10. `attr` filter divergence (real does python `getattr`, errors on dicts;
    ransible accesses keys): either match real's error or document it in the
    probe fixture with an explicit expected-error line.
11. String-literal escape divergence (jinja2 keeps backslashes raw, minijinja
    processes escapes): add a probe fixture feeding escape-sensitive YAML vars
    (the existing workaround) *and* a unit test pinning ransible's behaviour so
    the divergence is measured, not assumed.
12. Lenient-input class for result tests (`is_abs` on an int errors in real,
    returns a bool in ransible): enumerate the affected tests in a fixture with
    expected ransible output, so the lenient set is explicit.
13. `extract` filter: listed by `ansible-doc -l`, broken in real ansible. Keep
    unimplemented but add the loud-failure message to a probe so the "broken
    upstream" claim stays measured.
14. ~~`machine_id`/`selinux`/facts parity on Linux/alpine~~ — **done (round 6b)**:
    the `facts-keys` e2e case runs the key-set + value differential on the Rocky
    and Debian-full containers (Linux), complementing the macOS integration test.
15. ~~`deb822_repository`/`package_facts` e2e~~ — **done (round 6b)**:
    `Dockerfile.debian-full` (python3-apt/python3-debian) + the `deb822-pkgfacts`
    e2e case (create/idempotent/inline-key/absent + package_facts apt parity).
16. dnf in CI: `dnf-mod` passes locally on arm64 but the Rocky container's sshd
    drops connections on hosted runners. Either fix the sshd config for CI or run
    dnf cases via `podman exec` connection; until then keep the manual note.
17. `varnish` case is skipped (real ansible's own run is unstable on the current
    Ubuntu image): pin an older ansible-core for that case or rework the apt
    repository key task so it can run in CI.
18. `--ansible-compat=<ver>` selector: a flag that switches fact defaults,
    message wording and option validation to a target ansible-core version, with a
    deltas table in COMPATIBILITY.md. Unlocks the 2.16/2.18/2.22 probe matrix
    (item 31) without re-freezing everything per version.

## B. Verification depth: audits that find gaps automatically — 19–32

19. Return-key audit harness: run every module through both engines on a
    generated minimal task; diff sorted key sets and value types; emit a table
    into COMPATIBILITY.md automatically (replaces manual key auditing).
20. Check-mode audit harness: every module with `--check --diff`; assert no remote
    change and same `changed` as a normal run (extends the `copycheck` shape work).
21. Idempotence audit: run every e2e case twice, assert second-run `changed=0`
    unless the case is whitelisted with a reason file.
22. Option-semantics audit: for each documented option, generate a probe that sets
    it to a non-default value and compares results (replaces "mentioned in source"
    confidence with measured behaviour).
23. Error-text audit: invalid-argument matrix per module (wrong type, missing
    required, bad choice, mutually exclusive) vs real wording; diff the messages.
24. Fuzz targets (cargo-fuzz): inventory INI/YAML parser, playbook YAML, vault,
    Jinja expression evaluator; 60 s runs in a nightly CI job.
25. Flake hunt: repeat probe + integration tests 20× under CPU stress in CI
    nightly; fix timing-dependent fixtures (async, wait_for, retries).
26. Probe-drift job extension: the existing drift jobs compare against
    macOS-frozen baselines on Linux; add the reverse (Linux-frozen vs macOS) and
    the previous-minor pin for both, so drift is caught in every direction.
27. Version matrix for probes: run the probe suite against ansible-core 2.16,
    2.18 and latest; expectations keyed per version where they differ (needs
    item 18).
28. `ANSIBLE_*` env coverage audit: real ansible maps *every* config option to an
    env override; ransible honours a documented subset. Generate the full list,
    mark each honoured/ignored, and fail CI when a new ansible-core option appears
    upstream (extend the 2.24/2.25 forward-tracking habit to every release).
29. Module-doc parity: `ransible doc <module>` vs `ansible-doc <module>` — diff
    option names, types, defaults, descriptions; the specs are generated from
    `ansible-doc` already, so this is a generated-vs-rendered check.
30. Recap/summary parity audit: play recap, host statistics, per-task counters
    under mixed ok/changed/failed/skipped/unreachable/rescued/ignored states.
31. Golden-file CLI tests: `--list-tasks`, `--list-hosts`, `--list-tags`,
    `--syntax-check`, `--start-at-task`, `--step`, `-v`..`-vvvv` output vs real
    ansible, byte-identical where feasible (extends `doc_config_syntax_check_and_pull`).
32. Ad-hoc CLI parity: `ansible` argv0 with `-m -a -b -o --one-line -B/-P -t`
    **done**: argv0 dispatch; minimal output by default, `-o/--one-line` oneline
    style; `--list-hosts`; `-B/--background`/`-P/--poll`; `-t/--tree` (TreeSink
    writes per-host JSON like real `_dump_results`); `-o` no longer collides with
    ransible's `--output json` (now long-only; server jobs updated). Verified
    identical for debug/command/list-hosts/tree; remaining real `-o` emits
    deprecation warnings (not replicated).
    goldens; `ansible-inventory --list/--graph/--yaml/--toml/--vars/--export`
    goldens; `ansible-vault` all subcommands + vault ids; `ansible-galaxy`
    list/install/init; `ansible-pull`; `ansible-console` basics.

## C. Engine and language semantics — 33–48

33. Multi-host loop output ordering: stream per-item results in completion order
    like the default callback; add a deterministic option for tests; probes with
    sleeps to force interleaving.
34. `serial` batching output: per-batch play banners, `order`,
    `max_fail_percentage`, `run_once` with `serial`, `forks` ceiling.
35. `any_errors_fatal` at play/block/task levels, `ignore_unreachable`,
    `ignore_errors` in blocks, `rescue` counters, recap rescued/ignored accuracy.
36. ~~`until/retries/delay` output~~ — **done**: `retries: N` = N retries after
    the initial run (total N+1 attempts; `until` without `retries` defaults to 4
    attempts), retry message `(N retries left).` + `Result was: <pretty json>`
    when verbose (`verbosity > 2` or `_ansible_verbose_always`, unless
    `_ansible_verbose_override`), callback result carries `attempts`/`retries`,
    registered final failure `attempts = total - 1` like real; debug results
    carry `_ansible_verbose_always` (stripped from registered loop/top-level
    results); probe `engine_retry`.
37. `delegate_to`/`delegate_facts`/`connection:` per task, `local_action`,
    `run_once` + `serial`; `ansible_delegated_vars` during delegation.
38. `no_log` per option in server job logs and `-vvv` invocation output;
    `ANSIBLE_NO_LOG`; redaction of password-like module args.
39. `-v`..`-vvvv` exactness: invocation blocks, connection lines, module args
    with defaults generated from the option specs (`invocation.module_args`).
40. Variable precedence: full 22-level matrix with a probe per adjacent pair
    (extends `variable_precedence_matches_ansible`).
41. Magic vars exactness: `hostvars`, `groups`, `group_names`,
    `inventory_hostname_short`, `ansible_play_*`, `omit`, `vars`, `environment`,
    `ansible_dependent_role_names`, `ansible_inventory_sources`,
    `ansible_parent_role_*`.
42. Templating details: `jinja2_native`, `!unsafe`, `ansible_managed` format,
    undefined handling in nested `default`/`is defined`/`|mandatory`, `ternary`,
    `omit` placeholder, lookup `wantlist`/`errors`, filter-plugin error wording.
43. Python-vs-Rust regex differences for every regex-taking filter/test/module
    (`regex_search`, `regex_replace`, `match/search/regex`, `replace`,
    `lineinfile`): named groups, flags, `\g<>`, possessive; error texts.
44. YAML/Jinja syntax errors: exact message + `Origin:` block with line/column
    and excerpt for common mistakes.
45. Check-mode keyword matrix: `check_mode: true/false` per task, `diff:
    true/false`, `--diff` formatting (binary files, large files, no-newline
    marker, `before_header`).
46. Handlers: `listen` topics, `notify` in blocks/roles/includes,
    `flush_handlers` in blocks, handlers in included roles, `force_handlers`,
    run-once handler semantics with `serial`. **verified**: `listen` topics +
    named notify are byte-identical to real (probe `handlers_listen`).
47. Tags/`when` inheritance matrix (roles, includes vs imports, blocks,
    `tags: always/never`, `--tags untagged/tagged/all`), `import_playbook` with
    vars/tags/when, `import_role`/`include_role` `apply`/`public`/
    `handlers_from`/`allow_duplicates`.
48. ~~Strategy plugins~~ — **done**: `linear`/`free`/`host_pinned`/`debug` accepted
    (FQCN forms too), unknown strategies rejected with real's
    `Invalid play strategy specified: X`; host_pinned caps concurrency at `forks`;
    free/host_pinned defer the TASK banner to the first result (single banner for
    a shared task) like DefaultCallback. Probe `strategies`. Remaining: free/host_pinned
    multi-host result order is completion-order (nondeterministic in real too).
    details (`serial` lists/percent) with probes; document what `host_pinned`
    means for ransible's executor.

## D. Facts and platform coverage — 49–58

49. ~~Per-distro fact goldens~~ — **done (round 6b)**: the `facts-keys` e2e case
    runs the key-set + stable-value differential on Rocky (RHEL family) and
    Debian-full (Debian family); the macOS integration test covers Darwin.
50. ~~Hardware facts breadth~~ — **done (round 6b)**: `facts-keys` now pins
    devices/mounts/memory_mb/processor_*/lvm/dmi stable shapes on Linux.
51. ~~Network facts breadth~~ — **done (round 6b)**: the `net-facts` e2e case
    covers the interface key set, default_ipv4/ipv6 and locally_reachable_ips.
52. ~~`gather_subset`/`ansible_local`/`gather_facts: smart`~~ — **done (round
    6b)**: `ansible_local` keeps its prefix (namespace_facts exception), loadavg
    is its own subset, `extra`/`loadavg` subsets honored, `gather_facts: smart`
    reuses fact-cache entries.
53. macOS/BSD basics: facts and a core module set (`command`, `copy`, `file`,
    `service` via launchctl, `user`, `pkgng`/`homebrew`) on FreeBSD/macOS targets;
    or document and gate explicitly.
54. BusyBox breadth beyond user/group: `apt`/`apk` on alpine, `service` via
    openrc, `mount`/`fstab` on busybox, `cron` via busybox crontab.
55. ~~SELinux/AppArmor facts on a policy-enabled container~~ — **partially done
    (round 6b)**: the `selinux-facts` e2e case pins the libselinux-present
    disabled branch on Rocky; the *enforcing* branch needs a real SELinux host
    (the libkrun podman VM has no `/sys/fs/selinux`). `sefcontext`/`seboolean`
    modules remain e2e-container material.
56. Windows facts/modules: keep `win_*` failing loudly, but add detection of
    `ansible_connection=winrm`/`psrp` that fails early with an accurate message
    and docs pointer (already partially done in `extra2.rs`; finish the
    detection + message matrix).
57. Interpreter discovery on targets (python3.x paths, `ansible_python_interpreter`
    per host/group) — currently ransible assumes a fixed interpreter; measure what
    real does per distro and match or document.
58. ~~Fact caching plugins~~ — **done (round 6b)**: `src/factcache.rs` implements
    `memory`/`jsonfile`/`yaml` with `fact_caching_timeout`, `gather_facts: smart`
    cache reuse, and loud failures for `pickle`/`redis`/`memcached`/unknown.

## E. Modules: coverage and correctness — 59–72

59. `ansible.posix` full surface: **done** — `rhel_facts` added (round 6b, e2e
    sysmods); the rest (`authorized_key`, `firewalld`, `mount`, `seboolean`,
    `selinux`, `sysctl`, `synchronize`, `acl`, `patch`, `at`, `firewalld_info`)
    were already present. `profile` does not exist in ansible.posix 2.2.2.
60. `community.general` high-traffic modules: `htpasswd`, `timezone`, `nmcli`,
    `modprobe`, `ufw`, `kernel_blacklist`, `locale_gen`, `alternatives`,
    `capabilities`, `filesystem` done; **open**: `xml`, `json_query`, `sysrc`.
61. `community.general` storage/system: `lvg`, `lvol`, `parted`, `crypttab`
    (round 6b), `usb_facts` (round 6b), `pids` (round 6b) done; **open**: `zfs`,
    `zpool`, `sysupgrade`.
62. `community.general` package managers: `npm`, `gem`, `pacman`, `zypper`,
    `flatpak`, `snap`, `homebrew`, `apk` done; **open**: `pkgng`, `opkg`,
    `portage`, `slackpkg`, `xbps`.
63. `community.docker`: `docker_container`, `docker_image`, `docker_network`,
    `docker_volume`, `docker_compose_v2`, `docker_container_exec`, `docker_login`,
    `docker_prune` (CLI-based, idempotence via inspect).
64. `containers.podman`: `podman_container`, `podman_image`, `podman_network`,
    `podman_volume`, `podman_pod`, `podman_play`.
65. `kubernetes.core`: `k8s`, `k8s_info`, `helm`, `helm_repository` via
    `kubectl`/`helm` CLIs (apply/delete/wait, diff).
66. `community.mysql`/`community.postgresql` full surface: `mysql_replication`,
    `mysql_info`, `postgresql_info`, `postgresql_slot`, `postgresql_table`,
    `postgresql_schema`.
67. `community.crypto`: `openssl_privatekey`, `openssl_csr`, `x509_certificate`
    (self-signed/own CA), `openssl_pkcs12`, `get_certificate`, `luks_device`.
68. `ansible.utils` filters/tests: `ipaddr` family complete, `ipv4/ipv6/ipsubnet/
    network_in_usable`, `cidr_merge`, `get_path`, `index_of`, `consolidate`,
    `keep_keys/remove_keys/replace_keys`, `validate`, `usable_range`.
    **done** (probe `filters_utils`): all except `validate` (JSON-schema
    filter — still open).
69. `community.general` filters: `dict_kv`, `groupby_as_dict`, `lists_mergeby`,
    `from_csv`, `from_ini`, `to_ini`, `json_query` custom funcs, `version_sort`,
    `counter`, `unicode_normalize`, `time_to_seconds`, `to_prettytable`,
    `random_mac`, `hashids_*`.
    **done** (probe `filters_utils`): dict_kv/from_ini/to_ini/counter/
    unicode_normalize/to_seconds family (incl. to_time_unit year/month kwargs)/
    random_mac (seeded via PyRandom). **open**: to_prettytable, hashids_*.
70. `community.general` lookups: `dig`, `random_string`, `random_pet`,
    `passwordstore`, `keyring`, `filetree`, `flattened`, `merge_variables`,
    `dependent`. **done**: `random_string`, `flattened`, `filetree` (probe
    `filetree`: walk/exclude/subdir/state/mode). **open**: `dig`, `random_pet`
    (needs petname lib), `passwordstore`, `keyring`, `merge_variables`,
    `dependent`.
71. Inventory plugins: `aws_ec2`, `gcp_compute`, `azure_rm`, `docker_containers`,
    `vmware_vm_inventory`, `constructed`/`generator`, `script` (JSON),
    `advanced_host_list`, `ini` edge cases, `nmap`, `virtualbox`.
72. Connection/become plugin matrix completion: `docker`, `podman`, `kubectl`,
    `lxc/lxd`, `chroot`, `buildah`, `local` with become variants, `ssh`
    ControlPersist tuning, `paramiko_ssh`/`psrp`/`winrm` explicit unsupported
    messages; become: `su`, `doas`, `pbrun`, `pfexec`, `dzdo`, `ksu`, `machinectl`,
    `sesu`, `sudo -E`, `become_pass` prompts.
    **done**: connections local/ssh/smart/docker/podman/nerdctl/kubectl/lxc/lxd/
    chroot/buildah (+FQCN stripping); any other connection plugin (winrm, psrp,
    paramiko_ssh, unknown) now fails loudly `unsupported connection plugin 'x'`
    instead of falling back to ssh; become methods already present. **open**:
    `sudo -E` edge, `sesu`, become plugin config (`become_plugins` path).

## F. Callbacks, output and CLI polish — 73–80

73. Callback `dense` (live terminal redraw) — the one stdout callback still
    missing; golden terminal tests with `ANSIBLE_STDOUT_CALLBACK=dense`.
74. Callback `unixy` + `selective` + `actionable` + `counter_enabled` completeness
    vs real; `profile_tasks`/`timer` already wired — verify their output goldens.
    **done**: unknown `ANSIBLE_STDOUT_CALLBACK` / `stdout_callback` errors
    `Could not load 'x' callback plugin.` (exit 1) instead of silently falling
    back to default; known styles default/minimal/oneline/null/json/yaml.
    **open**: community.general unixy/selective/actionable/counter_enabled.
75. ~~`result_format=yaml`~~ — **done**: `ANSIBLE_CALLBACK_RESULT_FORMAT` + `[defaults]
    callback_result_format` config; yaml output verified identical to real for
    ok/changed/skipped/failed/debug results.
76. Color/style parity: `ANSIBLE_COLOR`, per-host coloring, `display_skipped_hosts`,
    `display_ok_hosts`, `show_custom_stats`, `stdout_callback` config precedence.
    **done**: display_skipped_hosts / display_ok_hosts (env + config; lazy banner
    parity), show_custom_stats + set_stats collection/aggregation (per-host/_run,
    dict merge, + for nums/str/lists, aggregate=false overwrite), stdout_callback
    env-over-config precedence. Open: per-color ANSIBLE_COLOR_* customization.
77. `--vault-id` forms and prompts: label selection, `prompt` type, missing-secret
    errors (partly done); goldens for each form.
78. Shell completions: extend `clap_complete` output to cover the new flags
    (become-flags, vault-id forms, server flags) and verify against
    `ansible-playbook --list-tags`-style UX.
79. `ransible man` / `--help` text parity with `ansible-playbook --help` for the
    shared flags; document ransible-only flags separately.
80. Exit codes and signal handling: `--step` interrupts, Ctrl-C during a play
    (handler flush semantics), SIGTERM in server jobs, exit code matrix
    (0 ok, 1 failures, 2 parser errors, 3 unreachable, 4 …) vs real.
    **done**: exit-code matrix verified vs real (0 ok, 1 generic error incl.
    missing playbook/invalid strategy, 2 host failures, 4 YAML/play-structure/
    unknown-module parser errors; `[ERROR]:` prefix); missing/failed inventory
    warns and falls back to implicit localhost (not matching `all`); integration
    test `playbook_exit_codes_and_parse_errors`. **open**: `--step`, Ctrl-C 99 +
    handler flush, SIGTERM in server jobs.

## G. Server / UI (AWX-style) — 81–90

81. AWX API compatibility: `awx` CLI smoke test in CI (`awx login/jobs/job_templates
    launch`), `job_events` shape, `stdout?format=txt|json|ansi`, launch prompts/
    surveys, workflow nodes, notifications (email/slack/webhook), RBAC naming parity.
82. OIDC end-to-end in CI against a Keycloak container: authorization code + PKCE,
    token/refresh, group mapping, logout.
83. LDAP end-to-end in CI against an OpenLDAP container: bind login, group mapping,
    fallback behaviour when the server is down.
84. UI: job-event drill-down per host/task parity, workflow visual editor,
    credential-type injectors UI, project sync status; extend jsdom smoke + add
    Playwright e2e in CI.
85. Server security hardening review: master-key rotation, credential write-only
    enforcement, CSRF on state-changing endpoints, rate limiting on login,
    audit of the SQL layer (rusqlite) for injection.
86. Webhook surface: GitHub/GitLab webhook signature verification, replay
    protection, event-to-template mapping goldens.
87. Prometheus `/metrics` completeness: job counters, queue depth, per-host
    status; document the metric names.
88. Instance groups / remote workers: `workers.instance_group` semantics, worker
    token rotation, worker offline detection, job dispatch fairness.
89. Smart inventories: `kind: smart` + `host_filter` lookups — e2e against a real
    inventory source; cache invalidation on inventory change.
90. Schedules/notifications/activity stream: cron expression parity with real
    AWX, notification dedup, activity-stream ordering and retention.

## H. Performance — 91–95

91. Lazy `hostvars`: compute per access instead of materialising; cached
    per-host variable layers; `resolve_vars` memoisation.
92. ssh connection multiplexing/pipelining: real `ControlPersist` + pipelining for
    the ssh connection plugin (currently single-session streaming only); measure
    at 1/50/500 hosts.
93. Benchmark harness in CI: `tests/bench/bench.sh` extended to 1/50/500 hosts
    with a regression guard (fail when ransible slows >X% vs the recorded baseline).
    **done**: multi-host arg (`"1 50 500"`), tasks-file arg,
    `BENCH_RANSIBLE_ONLY`, `BENCH_BASELINE` file + `BENCH_MAX_REGRESSION_PCT`
    guard (records missing entries, exits 1 on >PCT slowdown), `make bench`.
94. Fact-gathering parallelism: `gather_facts.parallel` is a documented no-op;
    implement bounded parallel fact collection per host and measure.
95. Memory/profile audit: `cargo flamegraph`/`dhat` on a 500-host play; find the
    hot paths (template rendering, variable resolution, ssh session setup).

## I. Repo hygiene, dependencies and release — 96–100

96. Dependency freshness: add `cargo-outdated` (or `cargo machete`) to CI as an
    informational job; triage the current `Cargo.lock` (serde_yaml is deprecated
    upstream — evaluate `serde_yml`/`winnow`-based YAML; `rand 0.10`, `rustls
    0.23` are current). Keep `cargo-deny` green.
97. `make check` speed: the full `fmt + clippy -D warnings + tests` gate should
    run in <5 min; profile and split (fast unit tests vs slow compat tests) so
    PR feedback stays quick.
98. README accuracy: the "Not yet supported" section is stale (it still lists
    Galaxy collections, Vault, dynamic inventory, `free` strategy, become
    passwords, async, copy-of-directories, callbacks, basic facts — all now
    supported). Rewrite against the current COMPATIBILITY.md and add a
    "what ransible is not" paragraph (no Windows, no python modules).
99. Docs site: `docs/` (mdBook) — add a workstream/compatibility changelog page,
    a module support matrix generated from `ransible doc -l`, and a migration note
    from ansible-playbook (argv0 names, env vars, config file).
100. Release v0.4.0: tag after batches 1–3 land; release notes generated from
    COMPATIBILITY.md workstreams; verify the release workflow builds all 8 targets
    and that `cargo install` from the archive works on Linux (glibc+musl) and
    macOS (x86_64+aarch64).

## Sequencing

1. **Batch 1 (unblock + hygiene):** 1, 96, 97, 98 — land the in-flight work, fix
   the stale README, get dependency/CI hygiene green. Cheap, unblocks everything.
2. **Batch 2 (verification depth):** 19–32 — the audit harnesses find the next
   wave of gaps automatically; do this before writing more modules.
3. **Batch 3 (compatibility gaps):** 2–18 — close what the audits surface.
4. **Batch 4 (engine exactness):** 33–48 — probe-driven, cheap, high yield.
5. **Batch 5 (facts/platforms):** 49–58 — needs the Dockerfile matrix from 3.
6. **Batch 6 (modules):** 59–72 — by Galaxy popularity; stop-loss: implement only
   what a probe can verify.
7. **Batch 7 (output/CLI):** 73–80.
8. **Batch 8 (server/UI):** 81–90.
9. **Batch 9 (performance):** 91–95.
10. Cut v0.4.0 after batches 3 and 6; v0.5.0 after 9.

## Critical files

`src/modules/{mod,specs,files,command,pkg,dnf,system,net,control,extra2,storage,containers,postgres,legacy,facts}.rs`,
`src/modules_extra/*`, `src/executor/{module_run,tasks,flow,play,vars,loops}.rs`,
`src/template.rs`, `src/filters2.rs`, `src/lookup.rs`, `src/pyre.rs`, `src/events.rs`,
`src/conn.rs`, `src/inventory.rs`, `src/main.rs` (CLI), `src/server/*`, `web/`,
`tests/fixtures/probe/`, `tests/e2e/{cases,Dockerfile*,run.sh}`,
`tests/tools/{genspec.py,freeze.sh,probe_drift.py,cmp.py}`,
`.github/workflows/ci.yml`, `COMPATIBILITY.md`, `PLAN.md`, `README.md`, `docs/`.

## Reusable pieces

`modules::validate_args` + `specs.rs` (generated from `ansible-doc`),
`tests/tools/freeze.sh` + `probe_fixtures_match_ansible`,
`tests/tools/probe_drift.py`, `tests/e2e/run.sh` (+`E2E_VARIANT`/`E2E_DOCKERFILE`),
`PyRegex` (`src/pyre.rs`), `write_text`/`put_content_ex` result-shape helpers in
`files.rs`, `facts.rs` section-based gatherer, `NOOP_OPTS` as the measured-no-op
registry, `tests/tools/busybox_parity.sh` as the template for differential
container tests.

## Verification

- Per item: probe or e2e case frozen from real Ansible; `make check`
  (fmt + clippy `-D warnings` + tests); `make e2e-case CASE=<name>` for container
  items.
- Audits (items 19–23, 26–29) produce a diff report that must be empty or
  whitelisted with a reason.
- CI green (all jobs incl. probe-drift) before moving to the next batch; release
  tags via the existing release workflow.