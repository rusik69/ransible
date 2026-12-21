#!/usr/bin/env bash
# Rebuild the Proxmox Linux LXC test lab described in AGENTS.md/CLAUDE.md.
# Run on the Proxmox host (root), or via:
#   ssh root@192.168.178.41 bash -s < tests/proxmox/rebuild_lab.sh
# Existing containers with the same VMIDs are left untouched unless --recreate
# is passed (destructive). The BSD/Windows VMs are managed separately.
set -euo pipefail

RECREATE=0
if [[ "${1:-}" == "--recreate" ]]; then RECREATE=1; fi

# VMID|hostname|IP|template
LAB=(
  "120|test-debian13|192.168.178.221|hdd:vztmpl/debian-13-standard_13.6-1_amd64.tar.zst"
  "121|test-ubuntu2404|192.168.178.222|hdd:vztmpl/ubuntu-24.04-standard_24.04-2_amd64.tar.zst"
  "122|test-alpine324|192.168.178.223|hdd:vztmpl/alpine-3.24-default_20261105_amd64.tar.xz"
  "123|test-rocky9|192.168.178.224|hdd:vztmpl/rockylinux-9-default_20240912_amd64.tar.xz"
  "124|test-almalinux10|192.168.178.225|hdd:vztmpl/almalinux-10-default_20250930_amd64.tar.xz"
  "125|test-arch|192.168.178.226|hdd:vztmpl/archlinux-base_20260420-1_amd64.tar.zst"
  "126|test-opensuse16|192.168.178.227|hdd:vztmpl/opensuse-16.0-default_20260116_amd64.tar.xz"
  "127|test-fedora43|192.168.178.228|hdd:vztmpl/fedora-43-default_20260115_amd64.tar.xz"
  "128|test-rocky10|192.168.178.229|hdd:vztmpl/rockylinux-10-default_20251001_amd64.tar.xz"
  "129|test-ubuntu2604|192.168.178.230|hdd:vztmpl/ubuntu-26.04-standard_26.04-1_amd64.tar.zst"
  "130|test-lvm|192.168.178.233|hdd:vztmpl/debian-13-standard_13.6-1_amd64.tar.zst"
)

if ! command -v pct >/dev/null 2>&1; then
  echo "pct not found: run this script on the Proxmox host" >&2
  exit 2
fi

KEY_FILE="${LAB_AUTHORIZED_KEYS:-/root/.ssh/authorized_keys}"
if [[ ! -f "$KEY_FILE" ]]; then
  echo "authorized_keys not found: $KEY_FILE" >&2
  exit 2
fi

# Prefer the local pveam template if the pinned filename is absent.
resolve_template() {
  local wanted="$1"
  if [[ -f "/var/lib/vz/template/cache/$(basename "$wanted")" ||
        -f "/var/lib/vz/template/cache/$(basename "${wanted%.tar.*}").tar.zst" ||
        -f "/var/lib/vz/template/cache/$(basename "${wanted%.tar.*}").tar.xz" ]]; then
    echo "$wanted"
    return
  fi
  local stem
  stem="$(basename "$wanted" | sed -E 's/-standard.*|-[0-9].*//')"
  local found
  found="$(find /var/lib/vz/template/cache -maxdepth 1 -type f -name "${stem}*" | sort | tail -1)"
  if [[ -z "$found" ]]; then
    echo "missing template for $wanted (and no fallback matching $stem*)" >&2
    return 1
  fi
  echo "local:vztmpl/$(basename "$found")"
}

for row in "${LAB[@]}"; do
  IFS='|' read -r vmid hostname ip wanted_tpl <<<"$row"
  if pct status "$vmid" >/dev/null 2>&1; then
    if [[ "$RECREATE" == "1" ]]; then
      echo "destroying existing CT $vmid ($hostname)"
      pct stop "$vmid" >/dev/null 2>&1 || true
      pct destroy "$vmid" --force 1
    else
      echo "CT $vmid ($hostname) already exists; starting if stopped"
      pct status "$vmid" | grep -q running || pct start "$vmid"
      continue
    fi
  fi
  tpl="$(resolve_template "$wanted_tpl")"
  echo "creating CT $vmid $hostname ($ip) from $tpl"
  unpriv=1
  extra=()
  if [[ "$vmid" == "130" ]]; then
    unpriv=0
    extra=(--features nesting=1,keyctl=1)
  fi
  pct create "$vmid" "$tpl" \
    --hostname "$hostname" --cores 1 --memory 512 --swap 256 \
    --rootfs local-lvm:4 --net0 "name=eth0,bridge=vmbr0,ip=$ip/24,gw=192.168.178.1,type=veth" \
    --nameserver 1.1.1.1 --unprivileged "$unpriv" --features nesting=1,keyctl=1 \
    --onboot 1 --tags "test;linux"
  if [[ "$vmid" == "130" ]]; then
    cat >> /etc/pve/lxc/130.conf <<'LXT'
lxc.cgroup2.devices.allow: b 7:* rwm
lxc.cgroup2.devices.allow: c 10:237 rwm
lxc.cgroup2.devices.allow: c 10:236 rwm
lxc.cgroup2.devices.allow: b 252:* rwm
lxc.cgroup2.devices.allow: b 253:* rwm
lxc.mount.entry: /dev/loop-control dev/loop-control none bind,optional,create=file
lxc.mount.entry: /dev/mapper/control dev/mapper/control none bind,optional,create=file
LXT
  fi
  pct push "$vmid" "$KEY_FILE" /root/.ssh/authorized_keys --perms 600
  pct start "$vmid"
  for _ in $(seq 1 30); do
    if pct exec "$vmid" -- true >/dev/null 2>&1; then break; fi
    sleep 1
  done
  # Ensure SSH is installed/enabled; python3 is present for real Ansible targets.
  case "$hostname" in
    test-alpine324)
      pct exec "$vmid" -- sh -c 'apk add --no-cache openssh python3 >/dev/null && rc-update add sshd default >/dev/null && /etc/init.d/sshd start >/dev/null' || true
      ;;
    test-arch)
      pct exec "$vmid" -- sh -c 'pacman -Sy --needed --noconfirm openssh python >/dev/null && systemctl enable --now sshd >/dev/null' || true
      ;;
    test-debian13|test-ubuntu2404|test-ubuntu2604)
      pct exec "$vmid" -- sh -c 'systemctl enable --now ssh >/dev/null 2>&1 || systemctl enable --now sshd >/dev/null 2>&1 || true' || true
      ;;
    test-fedora43|test-rocky10)
      pct exec "$vmid" -- sh -c 'dnf install -y openssh-server python3 >/dev/null 2>&1; systemctl enable --now sshd >/dev/null 2>&1 || true' || true
      ;;
    test-lvm)
      pct exec "$vmid" -- sh -c 'apt-get update -qq >/dev/null 2>&1 && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq openssh-server python3 lvm2 e2fsprogs util-linux >/dev/null 2>&1' || true
      pct exec "$vmid" -- sh -c 'cat >/etc/lvm/lvm.conf <<"LVM"
devices { obtain_device_list_from_udev=0 }
activation { udev_sync=0 udev_rules=0 }
LVM
systemctl enable --now ssh >/dev/null 2>&1 || true' || true
      ;;
    *)
      pct exec "$vmid" -- sh -c 'systemctl enable --now sshd >/dev/null 2>&1 || true' || true
      ;;
  esac
done
echo "Linux lab rebuild complete."
