.PHONY: ui-smoke check-targets dist all build release test e2e e2e-case fmt fmt-check lint audit deny security check clean install ci keyaudit erraudit checkaudit idemaudit lab-audit lab-module-audit lab-subset-audit lab-windows-audit lab-freebsd-audit lab-distro-audit lab-golden-audit lab-all
CARGO ?= cargo
all: build

build:
	$(CARGO) build

release:
	$(CARGO) build --release

test:
	$(CARGO) test --all-targets

# Differential tests vs real ansible-playbook (needs podman + ansible-playbook)
e2e: build
	tests/e2e/run.sh

# make e2e-case CASE=nginx
e2e-case: build
	tests/e2e/run.sh $(CASE)

fmt:
	$(CARGO) fmt --all

fmt-check:
	$(CARGO) fmt --all -- --check

lint:
	$(CARGO) clippy --all-targets -- -D warnings

audit:
	$(CARGO) audit

deny:
	$(CARGO) deny check

security: audit deny

check: fmt-check lint test

ci: check security

install:
	$(CARGO) install --path .

clean:
	$(CARGO) clean
	rm -rf tests/e2e/.work dist

TARGETS ?= x86_64-unknown-linux-gnu x86_64-unknown-linux-musl aarch64-unknown-linux-gnu aarch64-unknown-linux-musl x86_64-apple-darwin aarch64-apple-darwin x86_64-pc-windows-msvc aarch64-pc-windows-msvc

# Type-check every release target locally (CLI-only: the server feature bundles SQLite, a C build that needs a
# target C toolchain; CI builds the full binary natively per target)
check-targets:
	@for t in $(TARGETS); do rustup target add $$t >/dev/null 2>&1; echo "== $$t"; $(CARGO) check -q --no-default-features --target $$t || exit 1; done

# Build a release archive for the host platform into dist/
dist: release
	@mkdir -p dist && tar -C target/release -czf dist/ransible-$$(uname -s | tr A-Z a-z)-$$(uname -m).tar.gz ransible && ls -l dist

# Return-key differential audit vs real ansible-playbook (needs ansible-playbook)
keyaudit: build
	python3 tests/tools/keyaudit.py

# Error-text differential audit vs real ansible-playbook (needs ansible-playbook)
erraudit: build
	python3 tests/tools/erraudit.py

# Check-mode differential audit vs real ansible-playbook (needs ansible-playbook)
checkaudit: build
	python3 tests/tools/checkaudit.py

# Idempotence differential audit vs real ansible-playbook (needs ansible-playbook)
idemaudit: build
	python3 tests/tools/idemaudit.py

# Differential fact audit across the Proxmox lab (see tests/proxmox/inventory.ini)
lab-audit: build
	python3 tests/tools/lab_facts_audit.py

# Differential module-matrix + idempotence audit across the Proxmox lab
lab-module-audit: build
	python3 tests/tools/lab_module_audit.py

# Differential gather_subset key-set audit across the Proxmox lab
lab-subset-audit: build
	python3 tests/tools/lab_facts_audit.py --subsets

# Windows VM error-matrix audit (winrm/psrp/win_* fail loudly)
lab-windows-audit: build
	python3 tests/tools/lab_windows_audit.py

# Differential FreeBSD module audit (facts/service/pkgng/sysrc/user/group/mount/cron)
lab-freebsd-audit: build
	python3 tests/tools/lab_freebsd_audit.py

# Cross-distro differential audit (packages/user/group/service/hostname/timezone/mount/cron/reboot)
lab-distro-audit: build
	python3 tests/tools/lab_distro_audit.py

# Offline regression: ransible facts vs captured golden snapshots (no real ansible)
lab-golden-audit: build
	python3 tests/tools/lab_facts_audit.py --golden-only

# Run every lab differential audit (nightly CI)
lab-all: lab-audit lab-golden-audit lab-subset-audit lab-module-audit lab-freebsd-audit lab-distro-audit lab-windows-audit

# Wall-clock comparison vs ansible-playbook (tests/bench/bench.sh HOSTS="1 50 500")
bench: release
	tests/bench/bench.sh target/release/ransible $${HOSTS:-1}

# Smoke-test the embedded web UI in jsdom (needs node + `npm install` in tests/ui)
ui-smoke: build
	@d=$$(mktemp -d); mkdir -p $$d/proj; printf -- '- hosts: all\n  gather_facts: no\n  tasks:\n    - debug: msg=hi\n' > $$d/proj/site.yml; echo smoke-pass-123 > $$d/pw; \
	$(CARGO) run -q -- serve --listen 127.0.0.1:18199 --data-dir $$d/data --admin-password-file $$d/pw >/dev/null 2>&1 & pid=$$!; sleep 3; \
	(cd tests/ui && BASE=http://127.0.0.1:18199 ADMIN_PW=smoke-pass-123 node smoke.mjs $$d/proj); rc=$$?; kill $$pid 2>/dev/null; rm -rf $$d; exit $$rc
