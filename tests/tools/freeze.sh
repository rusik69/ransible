#!/bin/sh
# Freeze real Ansible's output for probe playbooks: tests/tools/freeze.sh blockinfile1 [more...]
cd "$(dirname "$0")/../.." || exit 1
for n in "$@"; do
  extra=""; [ -f "tests/fixtures/probe/$n.args" ] && extra="$(cat "tests/fixtures/probe/$n.args")"
  # shellcheck disable=SC2086
  # stdin from /dev/null keeps prompts (vars_prompt etc.) non-interactive, like CI
  ANSIBLE_NOCOLOR=1 ansible-playbook -i tests/fixtures/compat/inv_local.ini "tests/fixtures/probe/$n.yml" $extra > "tests/fixtures/probe/$n.expected" 2>&1 </dev/null
  echo "froze $n"
done
