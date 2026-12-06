#!/usr/bin/env bash
# BusyBox user/group parity (workstream H): run the same user/group scenario with
# ransible and with real ansible-playbook against a fresh Alpine (BusyBox) target
# over ssh; compare recap columns and remote state snapshots.
#
#   tests/tools/busybox_parity.sh
# needs: podman, ansible-playbook, ssh. Env: BB_IMAGE (default alpine:3.20),
#        BB_PORT (default 2223), RANSIBLE (default target/debug/ransible).
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
RANSIBLE="${RANSIBLE:-$ROOT/target/debug/ransible}"
IMAGE="${BB_IMAGE:-alpine:3.20}"
PORT="${BB_PORT:-2223}"
CONTAINER="rb-bb-parity"

command -v podman >/dev/null || { echo "podman required"; exit 2; }
command -v ansible-playbook >/dev/null || { echo "ansible-playbook required"; exit 2; }
podman info >/dev/null 2>&1 || podman machine start >/dev/null 2>&1
[ -x "$RANSIBLE" ] || (cd "$ROOT" && cargo build -q) || exit 2
podman image exists "$IMAGE" 2>/dev/null || podman pull -q "$IMAGE" >/dev/null

WORK="$(mktemp -d)"
cleanup() { podman rm -f "$CONTAINER" >/dev/null 2>&1; rm -rf "$WORK"; }
trap cleanup EXIT

ssh-keygen -q -t ed25519 -N "" -f "$WORK/key" 2>/dev/null
podman rm -f "$CONTAINER" >/dev/null 2>&1
podman run -d --name "$CONTAINER" -p "127.0.0.1:$PORT:22" "$IMAGE" sleep infinity >/dev/null
podman exec "$CONTAINER" sh -c '
  apk add --no-cache openssh python3 >/dev/null 2>&1
  ssh-keygen -A >/dev/null 2>&1
  mkdir -p /root/.ssh && chmod 700 /root/.ssh
  /usr/sbin/sshd
' || { echo "failed to provision container"; exit 2; }
cat "$WORK/key.pub" | podman exec -i "$CONTAINER" sh -c 'cat >> /root/.ssh/authorized_keys'
SSH="ssh -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -i $WORK/key -p $PORT root@127.0.0.1"
for _ in $(seq 1 60); do $SSH true 2>/dev/null && break; sleep 1; done
$SSH true 2>/dev/null || { echo "ssh to container failed"; exit 2; }

# pristine baseline of the account databases (restored before each engine run)
for f in passwd group shadow; do $SSH "cat /etc/$f" > "$WORK/$f.baseline"; done

cat > "$WORK/inventory.ini" <<EOF
[bb]
bbtest ansible_host=127.0.0.1 ansible_port=$PORT
[all:vars]
ansible_user=root
ansible_ssh_private_key_file=$WORK/key
ansible_ssh_common_args='-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null'
EOF

# The scenario exercises the BusyBox code paths of both engines:
# create/modify/absent users, groups, chpasswd password handling, the
# options BusyBox adduser/addgroup reject (-K), the group force message,
# and the gid-in-use rewrite check.
cat > "$WORK/scenario.yml" <<'EOF'
- name: busybox user/group parity
  hosts: all
  gather_facts: false
  tasks:
    - name: fixture groups
      group:
        name: "{{ item }}"
        state: present
      loop: [probeaudio, probevideo]
    - name: group with gid
      group: {name: probegrp, gid: 3001}
    - name: system group
      group: {name: probegrp2, system: true}
    - name: second group holding gid 3002
      group: {name: probegrp4, gid: 3002}
    - name: group gid in use (fails on both engines)
      group: {name: probegrp, gid: 3002}
      ignore_errors: true
    - name: group gid_min (addgroup rejects -K on both engines)
      group: {name: probegrp3, gid_min: 4000}
      ignore_errors: true
    - name: create user
      user:
        name: probe1
        comment: "GECOS probe"
        home: /srv/probe1
        shell: /bin/sh
        uid: 2001
        group: wheel
        groups: [probeaudio, probevideo]
        password: "$6$salty$t6OaR4S36BvaEBXivNJPKk5/kxAlohTk57OcKpnE0YIbKCvTwyF.4QQMAmCWKNE9//wUZYZGGVxKoXSVy0oOL1"
    - name: create user again (idempotence)
      user:
        name: probe1
        comment: "GECOS probe"
        home: /srv/probe1
        shell: /bin/sh
        uid: 2001
        group: wheel
        groups: [probeaudio, probevideo]
        password: "$6$salty$t6OaR4S36BvaEBXivNJPKk5/kxAlohTk57OcKpnE0YIbKCvTwyF.4QQMAmCWKNE9//wUZYZGGVxKoXSVy0oOL1"
    - name: system user without home
      user: {name: probe2, system: true, create_home: false}
    - name: unknown group (fails on both engines)
      user: {name: probe9, group: nosuchgrp}
      ignore_errors: true
    - name: expires is ignored on BusyBox
      user: {name: probe1, expires: 1422403387}
    - name: password_expire_min fails (no chage on BusyBox)
      user: {name: probe1, password_expire_min: 7}
      ignore_errors: true
    - name: umask fails (adduser rejects -K)
      user: {name: probe3, umask: "022"}
      ignore_errors: true
    - name: password_lock true
      user: {name: probe1, password_lock: true}
    - name: password_lock false
      user: {name: probe1, password_lock: false}
    - name: group force absent fails with the exact platform message
      group: {name: probeaudio, state: absent, force: true}
      ignore_errors: true
    - name: modify shell/home/comment
      user: {name: probe1, shell: /bin/ash, home: /srv/probe1b, comment: changed}
    - name: append groups
      user: {name: probe1, groups: [probeaudio], append: true}
    - name: ghost absent
      user: {name: probe4, state: absent}
    - name: remove user with home
      user: {name: probe2, state: absent, remove: true}
    - name: delete groups
      group: {name: "{{ item }}", state: absent}
      loop: [probegrp, probegrp2, probegrp4, probeaudio, probevideo]
EOF

cat > "$WORK/snapshot.sh" <<'EOF'
grep -E '^probe' /etc/passwd /etc/group /etc/shadow 2>/dev/null | sort
id probe1 2>/dev/null
stat -c '%a %U %G %n' /srv/probe1 /srv/probe1b 2>/dev/null | sort
EOF

recap() { grep -E '^bbtest *: ok=' "$1" | sed 's/\x1b\[[0-9;]*m//g' | head -1; }
snap() { podman exec -i "$CONTAINER" sh -s < "$WORK/snapshot.sh" 2>&1; }

fail=0
for tool in ansible ransible; do
  # restore pristine account databases before each engine run
  $SSH 'cat > /etc/passwd' < "$WORK/passwd.baseline"
  $SSH 'cat > /etc/group' < "$WORK/group.baseline"
  $SSH 'cat > /etc/shadow' < "$WORK/shadow.baseline"
  for run in 1 2; do
    log="$WORK/$tool.$run.log"
    if [ "$tool" = ansible ]; then
      ANSIBLE_NOCOLOR=1 ANSIBLE_HOST_KEY_CHECKING=False ansible-playbook \
        -i "$WORK/inventory.ini" "$WORK/scenario.yml" > "$log" 2>&1
    else
      NO_COLOR=1 "$RANSIBLE" playbook "$WORK/scenario.yml" -i "$WORK/inventory.ini" > "$log" 2>&1
    fi
    recap "$log" > "$WORK/$tool.$run.recap"
    snap > "$WORK/$tool.$run.snap"
  done
done

a1="$(cat "$WORK/ansible.1.recap")"; r1="$(cat "$WORK/ransible.1.recap")"
a2="$(cat "$WORK/ansible.2.recap")"; r2="$(cat "$WORK/ransible.2.recap")"
if [ -z "$r1" ]; then echo "FAIL: ransible produced no recap"; tail -5 "$WORK/ransible.1.log"; fail=1; fi
[ "$a1" = "$r1" ] || { echo "FAIL: run1 recap differs"; echo "ansible : $a1"; echo "ransible: $r1"; fail=1; }
[ "$a2" = "$r2" ] || { echo "FAIL: run2 recap differs"; echo "ansible : $a2"; echo "ransible: $r2"; fail=1; }
for run in 1 2; do
  if ! diff -q "$WORK/ansible.$run.snap" "$WORK/ransible.$run.snap" >/dev/null; then
    echo "FAIL: run$run state snapshot differs"; diff "$WORK/ansible.$run.snap" "$WORK/ransible.$run.snap" | head -30; fail=1
  fi
done
if [ $fail = 0 ]; then echo "PASS: busybox user/group parity (recap + state, both runs)"; else exit 1; fi