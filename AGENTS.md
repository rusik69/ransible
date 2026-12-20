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

## Probe fixtures (differential tests without containers)
`tests/fixtures/probe/NAME.yml` (+ optional `NAME.args`, e.g. `--check`) are run through real `ansible-playbook`
by `tests/tools/freeze.sh NAME` which writes `NAME.expected`; `probe_fixtures_match_ansible` replays them with ransible and
compares every printed `"..."` result line. Keep probes deterministic (no absolute host paths, no interpreter-discovery
warnings, no timing races). `tests/tools/optaudit.baseline` must stay empty-or-shrinking (see `documented_options_*` test).
`tests/tools/keyaudit.baseline` / `erraudit.baseline` / `checkaudit.baseline` /
`idemaudit.baseline` whitelist accepted drift in the differential audits (empty
unless a divergence is known and deliberate).

## Conventions
- Compatibility is measured, not assumed: any behaviour change should be justified by an e2e case or a test.
- Modules must be idempotent, report `changed` accurately, and honour `check`/`diff`.
- Unsupported features must fail loudly (`unsupported module 'x'`), never silently no-op.
- Keep third-party roles out of git (`tests/e2e/cases/*/setup.sh` clones them; they are ignored).
- Never commit secrets, vault passwords or private keys (see `.gitignore`).
- Roadmap: `COMPATIBILITY.md` (status) and the plan in `~/.claude/plans/` if present.
