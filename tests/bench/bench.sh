#!/usr/bin/env bash
# Wall-clock comparison of ransible vs ansible-playbook on local hosts, with an
# optional regression guard against a recorded ransible baseline.
#
#   tests/bench/bench.sh [ransible-binary] [hosts] [tasks-file]
#
# `hosts` may be a single count or a space-separated list (e.g. "1 50 500").
# Env:
#   BENCH_RANSIBLE_ONLY=1      skip ansible-playbook (CI)
#   BENCH_BASELINE=<file>      compare ransible best-of-3 ms against the file;
#                              missing entries are appended
#   BENCH_MAX_REGRESSION_PCT   allowed slowdown vs baseline (default 30)
# Uses hyperfine when installed for single-host runs without a baseline,
# otherwise a simple best-of-3 timing loop.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
RANSIBLE="${1:-$HERE/../../target/release/ransible}"
HOSTS="${2:-1}"
TASKS="${3:-$HERE/tasks50.yml}"
BASELINE="${BENCH_BASELINE:-}"
MAX_PCT="${BENCH_MAX_REGRESSION_PCT:-30}"

run_a() { ANSIBLE_NOCOLOR=1 ANSIBLE_HOST_KEY_CHECKING=False ansible-playbook -i "$INV" "$TASKS" >/dev/null 2>&1; }
run_r() { NO_COLOR=1 "$RANSIBLE" playbook -i "$INV" "$TASKS" >/dev/null 2>&1; }
best() {
  local b=999999 s e t
  for _ in 1 2 3; do
    s=$(date +%s%N); "$1"; e=$(date +%s%N); t=$(( (e - s) / 1000000 ))
    [ "$t" -lt "$b" ] && b=$t
  done
  echo "$b"
}
baseline_get() { # file key -> ms or empty
  [ -f "$1" ] || return 0
  awk -v k="$2" '$1 == k { v = $2 } END { if (v != "") print v }' "$1"
}
baseline_put() { # file key ms
  local tmp; tmp="$(mktemp)"
  if [ -f "$1" ]; then awk -v k="$2" '$1 != k' "$1" > "$tmp"; fi
  echo "$2 $3" >> "$tmp"
  mv "$tmp" "$1"
}

rc=0
for N in $HOSTS; do
  INV="$(mktemp)"
  task_name="$(basename "$TASKS")"
  trap 'rm -f "$INV"' EXIT
  for i in $(seq 1 "$N"); do echo "h$i ansible_connection=local"; done > "$INV"

  if command -v hyperfine >/dev/null 2>&1 && [ -z "$BASELINE" ] && [ "${BENCH_RANSIBLE_ONLY:-}" != "1" ] && [ "$HOSTS" = "$N" ]; then
    hyperfine -w 1 -r 5 "ANSIBLE_NOCOLOR=1 ansible-playbook -i $INV $TASKS" "NO_COLOR=1 $RANSIBLE playbook -i $INV $TASKS"
    continue
  fi

  r_ms="$(best run_r)"
  echo "hosts=$N tasks=$task_name ransible=${r_ms}ms" >&2
  if [ "${BENCH_RANSIBLE_ONLY:-}" != "1" ]; then
    a_ms="$(best run_a)"
    echo "hosts=$N tasks=$task_name ansible-playbook=${a_ms}ms" >&2
    echo "ransible=$r_ms ms ansible-playbook=$a_ms ms"
  else
    echo "ransible=$r_ms ms"
  fi

  if [ -n "$BASELINE" ]; then
    key="$N/$task_name"
    prev="$(baseline_get "$BASELINE" "$key")"
    if [ -z "$prev" ]; then
      baseline_put "$BASELINE" "$key" "$r_ms"
      echo "baseline $key=$r_ms ms recorded" >&2
    else
      limit=$(( prev * (100 + MAX_PCT) / 100 ))
      if [ "$r_ms" -gt "$limit" ]; then
        echo "REGRESSION: $key ${prev}ms -> ${r_ms}ms (> ${MAX_PCT}%)" >&2
        rc=1
      fi
    fi
  fi
done
exit "$rc"
