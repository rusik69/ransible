#!/bin/sh
# Freeze real Ansible's output for probe playbooks: tests/tools/freeze.sh blockinfile1 [more...]
cd "$(dirname "$0")/../.." || exit 1
for n in "$@"; do
  ANSIBLE_NOCOLOR=1 ansible-playbook -i tests/fixtures/compat/inv_local.ini "tests/fixtures/probe/$n.yml" > "tests/fixtures/probe/$n.expected" 2>&1
  echo "froze $n"
done
