#!/usr/bin/env bash
# Wall-clock comparison of ransible vs ansible-playbook on local hosts.
#   tests/bench/bench.sh [ransible-binary] [hosts]
# Uses hyperfine when installed, otherwise a simple best-of-3 timing loop.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
RANSIBLE="${1:-$HERE/../../target/release/ransible}"
N="${2:-1}"
INV="$(mktemp)"; trap 'rm -f "$INV"' EXIT
for i in $(seq 1 "$N"); do echo "h$i ansible_connection=local"; done > "$INV"
run_a() { ANSIBLE_NOCOLOR=1 ANSIBLE_HOST_KEY_CHECKING=False ansible-playbook -i "$INV" "$HERE/tasks50.yml" >/dev/null 2>&1; }
run_r() { NO_COLOR=1 "$RANSIBLE" playbook -i "$INV" "$HERE/tasks50.yml" >/dev/null 2>&1; }
if command -v hyperfine >/dev/null; then
  hyperfine -w 1 -r 5 "ANSIBLE_NOCOLOR=1 ansible-playbook -i $INV $HERE/tasks50.yml" "NO_COLOR=1 $RANSIBLE playbook -i $INV $HERE/tasks50.yml"
else
  best() { local b=999999; for _ in 1 2 3; do s=$(date +%s%N); "$1"; e=$(date +%s%N); t=$(( (e-s)/1000000 )); [ $t -lt $b ] && b=$t; done; echo $b; }
  echo "hosts=$N tasks=50"
  echo "ansible-playbook: $(best run_a) ms"
  echo "ransible:         $(best run_r) ms"
fi
