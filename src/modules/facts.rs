//! Built-in module: setup (fact gathering), modelled on ansible.builtin.setup.
#![allow(unused_imports)]
use super::*;

/// Shell that prints `@@name` section headers followed by raw text, parsed by `setup`.
const GATHER: &str = r##"
sec() { printf '@@%s\n' "$1"; }
PYBIN=${RS_PY:-$(command -v python3 2>/dev/null || command -v python 2>/dev/null)}
sec uname; echo "$(uname -s)|$(uname -r)|$(uname -m)|$(uname -v)|$(uname -n)"
sec hostname; hostname -s 2>/dev/null || hostname
sec fqdn; hostname -f 2>/dev/null || hostname
sec id; id -un; id -u; id -g; id -gn; id -ru; id -rg; _u=$(id -un); _p=$(getent passwd "$_u" 2>/dev/null); [ -n "$_p" ] || _p=$(awk -F: -v u="$_u" '$1 == u { print }' /etc/passwd 2>/dev/null); if [ -n "$_p" ]; then printf '%s\n' "$_p" | cut -d: -f6; printf '%s\n' "$_p" | cut -d: -f7; printf '%s\n' "$_p" | cut -d: -f5 | cut -d, -f1; else echo "$HOME"; echo "$SHELL"; fi
sec osrelease; cat /etc/os-release 2>/dev/null
sec distfiles
for f in /etc/altlinux-release /etc/oracle-release /etc/slackware-version /etc/centos-release /etc/redhat-release /etc/vmware-release /etc/os-release /etc/system-release /etc/alpine-release /etc/arch-release /etc/SuSE-release /etc/gentoo-release /etc/lsb-release /etc/debian_version; do
  if [ -f "$f" ]; then printf 'FILE|%s\n' "$f"; cat "$f" 2>/dev/null; printf '\nENDFILE|%s\n' "$f"; fi
done
sec lsbrelease; lsb_release -a 2>/dev/null; echo ---; cat /etc/lsb-release 2>/dev/null
sec machineid_dbus; cat /var/lib/dbus/machine-id 2>/dev/null
sec machineid_etc; cat /etc/machine-id 2>/dev/null
sec cmdline; cat /proc/cmdline 2>/dev/null
sec meminfo; cat /proc/meminfo 2>/dev/null
sec getloadavg
if [ -r /proc/loadavg ]; then set -- $(cat /proc/loadavg 2>/dev/null); [ -n "${1:-}" ] && printf '%s\n%s\n%s\n' "$1" "$2" "$3"; else set -- $(sysctl -n vm.loadavg 2>/dev/null); [ "${1:-}" = "{" ] && printf '%s\n%s\n%s\n' "$2" "$3" "$4"; fi
sec uptime; cut -d' ' -f1 /proc/uptime 2>/dev/null
sec cpuinfo; cat /proc/cpuinfo 2>/dev/null
sec nproc; nproc 2>/dev/null
sec dmi; for f in bios_date bios_vendor bios_version board_asset_tag board_name board_serial board_vendor board_version chassis_asset_tag chassis_serial chassis_type chassis_vendor chassis_version product_name product_serial product_uuid product_version sys_vendor; do printf '%s=%s\n' $f "$(cat /sys/devices/virtual/dmi/id/$f 2>/dev/null)"; done
sec resolv; cat /etc/resolv.conf 2>/dev/null
sec env; awk 'BEGIN { for (k in ENVIRON) { v = ENVIRON[k]; gsub(/\\/, "\\\\\\\\", v); gsub(/\n/, "\\n", v); printf "%s=%s\n", k, v } }'
sec fips; cat /proc/sys/crypto/fips_enabled 2>/dev/null
sec hostnqn; cat /etc/nvme/hostnqn 2>/dev/null
sec iqn; grep -h '^InitiatorName=' /etc/iscsi/initiatorname.iscsi 2>/dev/null
sec chroot
if [ -n "${debian_chroot:-}" ]; then echo true; else
  a=$(stat -c %d:%i / 2>/dev/null); b=$(stat -c %d:%i /proc/1/root/. 2>/dev/null)
  if [ -n "$b" ]; then [ "$a" != "$b" ] && echo true || echo false
  else
    ino=$(stat -c %i / 2>/dev/null); rootino=2
    fst=$(stat -f -c %T / 2>/dev/null)
    case "$fst" in btrfs*) rootino=256;; xfs*) rootino=128;; esac
    [ -n "$ino" ] && [ "$ino" != "$rootino" ] && echo true || echo false
  fi
fi
sec apparmor; [ -d /sys/kernel/security/apparmor ] && echo enabled || echo disabled
sec selinux
libok=0
if command -v ldconfig >/dev/null 2>&1 && ldconfig -p 2>/dev/null | grep -q 'libselinux\.so\.1'; then libok=1; fi
if [ "$libok" = 0 ]; then for p in /lib*/libselinux.so.1 /lib/*/libselinux.so.1 /usr/lib*/libselinux.so.1 /usr/lib/*/libselinux.so.1 /usr/local/lib*/libselinux.so.1 /usr/local/lib/*/libselinux.so.1; do [ -e "$p" ] && { libok=1; break; }; done; fi
echo "lib=$libok"
if [ "$libok" = 1 ]; then
  if [ -r /sys/fs/selinux/enforce ]; then
    echo enabled=1
    pv=$(cat /sys/fs/selinux/policyvers 2>/dev/null); if [ -n "$pv" ]; then echo "policyvers=$pv"; else echo policyvers=err; fi
    en=$(cat /sys/fs/selinux/enforce 2>/dev/null); case "$en" in 1) echo enforce=1;; 0) echo enforce=0;; *) echo enforce=err;; esac
    cfg=$(sed -n 's/^SELINUX=//p' /etc/selinux/config 2>/dev/null | tr -d '"' | head -1)
    case "$cfg" in enforcing) echo configmode_rc=0; echo configmode=1;; permissive) echo configmode_rc=0; echo configmode=0;; disabled) echo configmode_rc=0; echo configmode=-1;; *) echo configmode_rc=-1;; esac
    pt=$(sed -n 's/^SELINUXTYPE=//p' /etc/selinux/config 2>/dev/null | tr -d '"' | head -1)
    if [ -n "$pt" ]; then echo policytype_rc=0; echo "policytype=$pt"; else echo policytype_rc=-1; fi
  else
    echo enabled=0
  fi
fi
sec date; date '+%Y|%m|%d|%H|%M|%S|%s|%Z|%z|%A|%u|%V|%j|%y'; date -u '+%Y%m%dT%H%M%SZ|%Y-%m-%dT%H:%M:%SZ'
sec capsh; cap=$(command -v capsh 2>/dev/null); [ -n "$cap" ] || for p in /sbin/capsh /usr/sbin/capsh; do [ -x "$p" ] && { cap=$p; break; }; done; [ -n "$cap" ] && "$cap" --print 2>/dev/null
sec virt; systemd-detect-virt 2>/dev/null; systemd-detect-virt --container 2>/dev/null; systemd-detect-virt --vm 2>/dev/null; [ -f /.dockerenv ] && echo dockerenv; [ -f /run/.containerenv ] && echo containerenv; grep -qa 'container=' /proc/1/environ 2>/dev/null && tr '\0' '\n' </proc/1/environ | sed -n 's/^container=//p'
sec bsdvirt; for k in kern.vm_guest hw.hv_vendor security.jail.jailed hw.model; do printf '%s=%s\n' "$k" "$(sysctl -n "$k" 2>/dev/null)"; done; kldstat -q -m vmm 2>/dev/null && echo vmm=1
sec pkgmgr; for m in apt-get dnf yum zypper apk pacman brew pkg pkgng; do if command -v $m >/dev/null 2>&1; then if [ "$m" = dnf ] && [ "$(readlink -f /usr/bin/dnf 2>/dev/null)" = /usr/bin/dnf5 ]; then echo dnf5; else echo $m; fi; break; fi; done
sec svcmgr; if [ -d /run/systemd/system ]; then echo systemd; elif [ -f /sbin/openrc ]; then echo openrc; elif [ "$(uname -s)" = FreeBSD ]; then echo bsdinit; else cat /proc/1/comm 2>/dev/null; fi
sec python; [ -n "$PYBIN" ] && $PYBIN -c 'import sys,ssl;print(sys.executable);print("%d.%d.%d.%s.%d"%(sys.version_info[0],sys.version_info[1],sys.version_info[2],sys.version_info[3],sys.version_info[4]));print(sys.implementation.name);print(hasattr(ssl,"SSLContext"))' 2>/dev/null
sec systemd; systemctl --version 2>/dev/null | head -2
sec sshkeys; for t in ecdsa ed25519 rsa; do f=/etc/ssh/ssh_host_${t}_key.pub; [ -r $f ] && { printf '%s ' $t; cat $f; }; done
sec blocks
holders_of() { for x in "$1"/holders/*; do [ -e "$x" ] || continue; b=$(basename "$x"); case "$b" in dm-*) n=$(cat "$x/dm/name" 2>/dev/null); printf '%s,' "${n:-$b}";; esac; done; }
for d in /sys/block/*; do
  n=$(basename $d)
  printf '%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s\n' "$n" "$(cat $d/size 2>/dev/null)" "$(cat $d/queue/rotational 2>/dev/null)" "$(cat $d/removable 2>/dev/null)" "$(cat $d/queue/hw_sector_size 2>/dev/null)" "$(cat $d/device/model 2>/dev/null)" "$(cat $d/device/vendor 2>/dev/null)" "$(cat $d/queue/logical_block_size 2>/dev/null)" "$(cat $d/queue/discard_granularity 2>/dev/null)" "$(cat $d/queue/discard_max_hw_bytes 2>/dev/null)" "$(cat $d/queue/scheduler 2>/dev/null)" "$(holders_of $d)" "$(ls $d/slaves 2>/dev/null | tr '\n' ',')" "$(readlink -f $d 2>/dev/null)" "$(cat $d/device/serial 2>/dev/null)"
  for p in $d/$n*; do
    [ -d "$p" ] || continue
    printf '  %s|%s|%s|%s|%s|%s|%s|%s\n' "$(basename $p)" "$(cat $p/size 2>/dev/null)" "$(cat $p/start 2>/dev/null)" "$(cat $p/queue/logical_block_size 2>/dev/null)" "$(cat $p/queue/hw_sector_size 2>/dev/null)" "$(holders_of $p)" "$(ls $p/slaves 2>/dev/null | tr '\n' ',')" "$(cat $p/partition 2>/dev/null)"
  done
done
sec hostvirt; for m in kvm vboxdrv; do [ -d /sys/module/$m ] && echo $m; done; [ -e /dev/kvm ] && echo kvm
sec netdevorder; if ls -U /sys/class/net >/dev/null 2>&1; then ls -U /sys/class/net 2>/dev/null; elif command -v find >/dev/null 2>&1; then find /sys/class/net -mindepth 1 -maxdepth 1 2>/dev/null | sed 's#^.*/##'; else ip -o link show 2>/dev/null | sed -n 's/^[0-9][0-9]*: \([^:@]*\).*/\1/p'; fi
sec lspci; command -v lspci >/dev/null 2>&1 && lspci -D 2>/dev/null
sec devlinks; for kind in id uuid label path; do for f in /dev/disk/by-$kind/*; do [ -L "$f" ] || continue; printf '%s|%s|%s\n' "$kind" "$(basename "$(readlink "$f")")" "$(basename "$f")"; done; done
sec findmnt; command -v findmnt >/dev/null 2>&1 && findmnt --list --noheadings --notruncate 2>/dev/null
sec lsblk_uuids; command -v lsblk >/dev/null 2>&1 && lsblk --list --noheadings --paths --output NAME,UUID 2>/dev/null
sec mounts; awk '$3 ~ /^(ext[234]|xfs|btrfs|vfat|zfs|nfs4?|f2fs|ntfs3?|reiserfs|jfs)$/ {print $1"|"$2"|"$3"|"$4}' /proc/mounts 2>/dev/null
sec fstab; cat /etc/fstab 2>/dev/null
sec mountstats
while read -r dev mnt fs opts dump passno rest; do
  [ -n "${passno:-}" ] || continue
  [ "$fs" = "none" ] && continue
  case "$dev" in /*|*:/*) ;; *) continue;; esac
  st=$(stat -f -c '%S %b %f %a %c %d' "$mnt" 2>/dev/null)
  if [ -n "$st" ]; then
    set -- $st
    fr=${1:-0}; blocks=${2:-0}; bfree=${3:-0}; bavail=${4:-0}; files=${5:-0}; favail=${6:-0}
    size_total=$((fr*blocks)); size_avail=$((fr*bavail)); used=$((blocks-bavail)); inode_used=$((files-favail))
    printf '%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s\n' "$dev" "$mnt" "$fs" "$opts" "$dump" "$passno" "$size_total" "$size_avail" "$fr" "$blocks" "$bavail" "$used" "$files" "$favail" "$inode_used"
  else
    printf '%s|%s|%s|%s|%s|%s|||||||||\n' "$dev" "$mnt" "$fs" "$opts" "$dump" "$passno"
  fi
done < /proc/mounts
sec df_k; df -kP 2>/dev/null
sec df_i; df -iPk 2>/dev/null
sec dumpfs
if command -v dumpfs >/dev/null 2>&1 && [ -r /etc/fstab ]; then
  while read -r dev mnt fs opts rest; do
    case "$dev" in ''|'#'*) continue;; esac
    case "$fs" in ufs|ffs) printf '==%s\n' "$dev"; dumpfs "$dev" 2>/dev/null | awk '/^fsize / || /^bsize / {print}';; esac
  done < /etc/fstab
fi
sec mountblk
if [ -r /etc/fstab ]; then
  while read -r dev mnt fs opts rest; do
    case "$dev" in ''|'#'*) continue;; esac
    printf '==%s|%s|%s\n' "$mnt" "$(stat -f '%k' "$mnt" 2>/dev/null)" "$fs"
  done < /etc/fstab
fi
sec bsdmem; sysctl -n vm.stats.vm.v_page_size vm.stats.vm.v_page_count vm.stats.vm.v_free_count vm.stats.vm.v_active_count vm.stats.vm.v_inactive_count vm.stats.vm.v_wire_count hw.ncpu 2>/dev/null
sec bsdswap; swapinfo -k 2>/dev/null
sec bsdproc; cat /var/run/dmesg.boot 2>/dev/null || dmesg 2>/dev/null
sec boottime; sysctl -n kern.boottime 2>/dev/null
sec devnodes; ls -1 /dev 2>/dev/null
sec ip; ip -4 route get 1.1.1.1 2>/dev/null | head -1
sec ip6; ip -6 route get 2606:4700:4700::1111 2>/dev/null | head -1
sec ipaddr; command -v ip >/dev/null 2>&1 && ip -o addr show 2>/dev/null
sec iplink; command -v ip >/dev/null 2>&1 && ip -o link show 2>/dev/null
sec netspeed; for n in /sys/class/net/*; do printf '%s=%s\n' "$(basename $n)" "$(cat $n/speed 2>/dev/null)"; done
sec netmeta; for n in /sys/class/net/*; do m=; p=; if [ -e "$n/device/driver/module" ]; then m=$(readlink -f "$n/device/driver/module" 2>/dev/null); m=${m##*/}; fi; if [ -e "$n/device" ]; then p=$(readlink "$n/device" 2>/dev/null); p=${p##*/}; fi; s=$(cat "$n/speed" 2>/dev/null); printf '%s|%s|%s|%s\n' "$(basename "$n")" "$m" "$p" "$s"; done
sec ethtool; if command -v ethtool >/dev/null 2>&1; then for n in /sys/class/net/*; do d=$(basename "$n"); [ -e "$n" ] || continue; printf '==%s\n' "$d"; ethtool -k "$d" 2>/dev/null; printf '%s\n' '--T'; ethtool -T "$d" 2>/dev/null; done; fi
sec localroutes4; command -v ip >/dev/null 2>&1 && ip -4 route show table local 2>/dev/null
sec localroutes6; command -v ip >/dev/null 2>&1 && ip -6 route show table local 2>/dev/null
sec lvm; command -v vgs >/dev/null 2>&1 && echo present
sec timezone; date +%Z
if [ "$(uname)" = Darwin ] || [ "$(uname)" = FreeBSD ]; then
  sec ifconfig; ifconfig -a 2>/dev/null
  sec route4; route -n get default 2>/dev/null
  sec route6; route -n get -inet6 default 2>/dev/null
fi
if [ "$(uname)" = Darwin ]; then
  sec darwinsysctl; for k in hw.model kern.osversion kern.osrevision hw.memsize hw.pagesize hw.ncpu hw.physicalcpu hw.logicalcpu machdep.cpu.brand_string machdep.cpu.core_count kern.boottime; do printf '%s=%s\n' "$k" "$(sysctl -n "$k" 2>/dev/null)"; done
  sec vmstat; vm_stat 2>/dev/null
  sec swvers; sw_vers -productVersion 2>/dev/null
  sec usergecos; dscacheutil -q user -a name "$(id -un)" 2>/dev/null | sed -n 's/^gecos: //p' | head -1
  sec sysprof; sysctl -n machdep.cpu.brand_string >/dev/null 2>&1 || /usr/sbin/system_profiler SPHardwareDataType 2>/dev/null
fi
"##;

fn sections(out: &str) -> std::collections::HashMap<String, Vec<String>> {
    let mut m: std::collections::HashMap<String, Vec<String>> = Default::default();
    let mut cur: Option<String> = None;
    for l in out.lines() {
        if let Some(n) = l.strip_prefix("@@") {
            cur = Some(n.to_string());
            m.entry(n.to_string()).or_default();
        } else if let Some(c) = &cur {
            m.get_mut(c).unwrap().push(l.to_string());
        }
    }
    m
}

fn parse_kv(lines: &[String]) -> Vec<(String, String)> {
    lines
        .iter()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().trim_matches('"').to_string()))
        .collect()
}

/// Facts that belong to the named gather subsets (Ansible's grouping).
fn subset_of(key: &str) -> &'static str {
    match key {
        "bios_date"
        | "bios_vendor"
        | "bios_version"
        | "board_asset_tag"
        | "board_name"
        | "board_serial"
        | "board_vendor"
        | "board_version"
        | "chassis_asset_tag"
        | "chassis_serial"
        | "chassis_vendor"
        | "chassis_version"
        | "devices"
        | "form_factor"
        | "product_name"
        | "product_serial"
        | "product_uuid"
        | "product_version"
        | "system_vendor"
        | "memfree_mb"
        | "memory_mb"
        | "memtotal_mb"
        | "swapfree_mb"
        | "swaptotal_mb"
        | "mounts"
        | "processor"
        | "processor_cores"
        | "processor_count"
        | "processor_nproc"
        | "processor_threads_per_core"
        | "processor_vcpus"
        | "uptime_seconds"
        | "lvm"
        | "device_links"
        | "flags" => "hardware",
        "virtualization_role"
        | "virtualization_type"
        | "virtualization_tech_guest"
        | "virtualization_tech_host" => "virtual",
        "default_ipv4"
        | "default_ipv6"
        | "interfaces"
        | "all_ipv4_addresses"
        | "all_ipv6_addresses"
        | "locally_reachable_ips" => "network",
        // collectors only part of the default "all" set
        "fibre_channel_wwn" | "iscsi_iqn" | "hostnqn" | "is_chroot" | "systemd" => "extra",
        "model" | "osversion" | "osrevision" => "hardware",
        // real's loadavg collector is its own gather_subset ('loadavg'), not part
        // of 'hardware': gather_subset=hardware excludes it, gather_subset=loadavg
        // (or 'all') includes it
        "loadavg" => "loadavg",
        _ => "min",
    }
}

fn unsupported_bsd(system: &str) -> bool {
    matches!(system, "OpenBSD" | "NetBSD")
}

pub(super) fn setup(a: &Args, ctx: &Ctx) -> Result<Res> {
    let script = match ctx.python {
        Some(py) if !py.is_empty() => format!("RS_PY={}\n{GATHER}", q(py)),
        _ => GATHER.to_string(),
    };
    let o = ctx.conn.exec(&script)?;
    if o.rc != 0 && o.stdout.is_empty() {
        return Ok(fail(format!("fact gathering failed: {}", o.stderr.trim())));
    }
    let s = sections(&o.stdout);
    let sec = |n: &str| s.get(n).cloned().unwrap_or_default();
    let first = |n: &str| sec(n).into_iter().next().unwrap_or_default();
    let un: Vec<String> = first("uname").split('|').map(String::from).collect();
    let ug = |i: usize| un.get(i).cloned().unwrap_or_default();
    let system = ug(0);
    if unsupported_bsd(&system) {
        bail!(
            "unsupported platform '{system}': fact gathering is implemented for Linux, FreeBSD and macOS/Darwin only"
        );
    }
    let idl = sec("id");
    let ig = |i: usize| idl.get(i).cloned().unwrap_or_default();
    let num = |t: String| {
        t.trim()
            .parse::<i64>()
            .map(Value::from)
            .unwrap_or(Value::Null)
    };
    let osr = parse_kv(&sec("osrelease"));
    let osv = |k: &str| {
        osr.iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let like = format!("{} {}", osv("ID"), osv("ID_LIKE"));
    let family = if system == "Darwin" {
        "Darwin"
    } else if like.contains("debian") || like.contains("ubuntu") {
        "Debian"
    } else if like.contains("rhel") || like.contains("fedora") || like.contains("centos") {
        "RedHat"
    } else if like.contains("suse") {
        "Suse"
    } else if like.contains("alpine") {
        "Alpine"
    } else if like.contains("arch") {
        "Archlinux"
    } else {
        system.as_str()
    };
    let darwin = system == "Darwin";
    let freebsd = system == "FreeBSD";
    let mut ver = osv("VERSION_ID");
    let mut distro = match osv("NAME").as_str() {
        "Red Hat Enterprise Linux" => "RedHat".to_string(),
        "CentOS Linux" | "CentOS Stream" => "CentOS".to_string(),
        "Rocky Linux" => "Rocky".to_string(),
        "Amazon Linux" => "Amazon".to_string(),
        d => d.split_whitespace().next().unwrap_or("").to_string(),
    };
    let allow_empty_codename = osv("ID").eq_ignore_ascii_case("fedora");
    let mut codename = {
        let c = osv("VERSION_CODENAME");
        if !c.is_empty() {
            c
        } else {
            let u = osv("UBUNTU_CODENAME");
            if !u.is_empty() {
                u
            } else {
                // RHEL-family os-release files carry the codename in the VERSION
                // attribute's parenthetical (e.g. Rocky's VERSION="9.9 (Blue Onyx)");
                // the distro library real ansible consults returns it for those
                // distros. Fedora's VERSION="43 (Container Image)" parenthetical is
                // a variant label, not a codename (real reports "").
                let id = osv("ID").to_lowercase();
                if matches!(
                    id.as_str(),
                    "rhel" | "centos" | "rocky" | "almalinux" | "ol" | "oracle" | "scientific"
                ) {
                    let v = osv("VERSION");
                    match v.rsplit_once(" (") {
                        Some((_, rest)) => rest.trim_end_matches(')').trim().to_string(),
                        None => String::new(),
                    }
                } else {
                    String::new()
                }
            }
        }
    };
    let mut dist_file_path: Option<String> = None;
    let mut dist_file_variety: Option<String> = None;
    let mut dist_file_parsed = false;
    let mut minor_version: Option<String> = None;
    if system == "Linux" {
        // Real ansible's DistributionFiles scanner (ansible-core 2.22):
        // guess from distro library data, then walk /etc release files in order.
        let distfiles = parse_dist_files(&sec("distfiles"));
        let getf = |p: &str| distfiles.get(p).map(|v| v.trim().to_string());
        let id = osv("ID").to_lowercase();
        // initial distro-library-style guess (distribution name / best version / codename)
        distro = match id.as_str() {
            "debian" => "Debian".to_string(),
            "ubuntu" => "Ubuntu".to_string(),
            "alpine" => "Alpine".to_string(),
            "rocky" => "Rocky".to_string(),
            "almalinux" => "AlmaLinux".to_string(),
            "rhel" => "RedHat".to_string(),
            "centos" => "CentOS".to_string(),
            "amzn" => "Amazon".to_string(),
            "arch" => "Archlinux".to_string(),
            "opensuse-leap" | "opensuse" | "opensuse-tumbleweed" | "sles" | "sled" => {
                "openSUSE".to_string()
            }
            _ => {
                let n = osv("NAME");
                if n.is_empty() {
                    system.clone()
                } else {
                    distro_name(&n)
                }
            }
        };
        if id == "debian" {
            if let Some(dv) = getf("/etc/debian_version")
                && regex::Regex::new(r"\d+\.\d+").unwrap().is_match(&dv)
            {
                ver = dv;
            }
        } else if id == "alpine"
            && let Some(av) = getf("/etc/alpine-release")
            && !av.is_empty()
        {
            ver = av;
        }
        if codename.is_empty() && osv("ID").eq_ignore_ascii_case("centos") {
            // CentOS Stream's OSDIST parser sets distribution_release=Stream from
            // the /etc/os-release text; CentOS Linux leaves it empty/NA.
            if osv("VERSION").contains("Stream") || osv("PRETTY_NAME").contains("Stream") {
                codename = "Stream".to_string();
            }
        }
        if codename.is_empty() && !allow_empty_codename {
            codename = "NA".to_string();
        }
        if ver.is_empty() {
            ver = "NA".to_string();
        }
        // OSDIST_LIST walk (subset relevant to standard Linux distributions)
        let redhat = getf("/etc/redhat-release");
        let alpine = getf("/etc/alpine-release");
        let arch_exists = distfiles.contains_key("/etc/arch-release");
        let osrel = getf("/etc/os-release");
        if let Some(rel) = redhat.as_deref().filter(|c| !c.is_empty()) {
            // SEARCH_STRING/alias path: first word unless it matches Red Hat/CentOS
            if rel.contains("CentOS Stream") {
                distro = "CentOS".to_string();
            } else if rel.contains("Red Hat") {
                distro = "RedHat".to_string();
            } else {
                distro = rel.split_whitespace().next().unwrap_or("").to_string();
            }
            dist_file_path = Some("/etc/redhat-release".into());
            dist_file_variety = Some("RedHat".into());
            dist_file_parsed = true;
        } else if let Some(av) = alpine.as_deref().filter(|c| !c.is_empty()) {
            distro = "Alpine".to_string();
            ver = av.trim().to_string();
            dist_file_path = Some("/etc/alpine-release".into());
            dist_file_variety = Some("Alpine".into());
            dist_file_parsed = true;
            // alpine-release has a single line; no codename
        } else if arch_exists {
            // allowempty entry: sets distribution/path/variety and stops before parse
            distro = "Archlinux".to_string();
            dist_file_path = Some("/etc/arch-release".into());
            dist_file_variety = Some("Archlinux".into());
        } else if let Some(osrel_data) = osrel
            .as_deref()
            .filter(|c| c.to_lowercase().contains("suse"))
        {
            distro = osv("NAME");
            ver = osv("VERSION_ID");
            if ver.is_empty() {
                ver = "NA".into();
            }
            if osrel_data.to_lowercase().contains("open") {
                if let Some(c) = regex::Regex::new(r#"(?m)^VERSION_ID="?[0-9]+\.?([0-9]*)"?"#)
                    .unwrap()
                    .captures(osrel_data)
                    .and_then(|c| c.get(1))
                {
                    codename = c.as_str().to_string();
                }
            } else if osrel_data.to_lowercase().contains("enterprise") {
                let minor = ver.split('.').nth(1).unwrap_or("");
                codename = if minor.is_empty() {
                    "0".into()
                } else {
                    minor.to_string()
                };
            }
            dist_file_path = Some("/etc/os-release".into());
            dist_file_variety = Some("SUSE".into());
            dist_file_parsed = true;
        } else if let Some(osrel_data) = osrel.as_deref() {
            if osrel_data.contains("Debian") || osrel_data.contains("Raspbian") {
                distro = "Debian".to_string();
                if let Some(c) = regex::Regex::new(r"PRETTY_NAME=[^(]+ \(?([^)]+?)\)")
                    .unwrap()
                    .captures(osrel_data)
                    .and_then(|c| c.get(1))
                {
                    codename = c.as_str().to_string();
                }
                if let Some(dv) = getf("/etc/debian_version")
                    && let Some(c) = regex::Regex::new(r"(\d+)\.(\d+)")
                        .unwrap()
                        .captures(&dv)
                        .and_then(|c| c.get(2))
                {
                    minor_version = Some(c.as_str().to_string());
                }
                dist_file_path = Some("/etc/os-release".into());
                dist_file_variety = Some("Debian".into());
                dist_file_parsed = true;
            } else if osrel_data.contains("Ubuntu") {
                distro = "Ubuntu".to_string();
                dist_file_path = Some("/etc/os-release".into());
                dist_file_variety = Some("Debian".into());
                dist_file_parsed = true;
            } else if osrel_data.contains("SteamOS") {
                distro = "SteamOS".to_string();
                dist_file_path = Some("/etc/os-release".into());
                dist_file_variety = Some("Debian".into());
                dist_file_parsed = true;
            } else if osrel_data.contains("Devuan") {
                distro = "Devuan".to_string();
                dist_file_path = Some("/etc/os-release".into());
                dist_file_variety = Some("Debian".into());
                dist_file_parsed = true;
            } else if osrel_data.contains("Linux Mint") || osrel_data.contains("Mint") {
                distro = "Linux Mint".to_string();
                dist_file_path = Some("/etc/os-release".into());
                dist_file_variety = Some("Debian".into());
                dist_file_parsed = true;
            } else {
                // NA default parser: NAME -> distribution, VERSION -> version when guessed NA
                let data_lines: Vec<&str> = osrel_data.lines().collect();
                for l in data_lines {
                    if let Some(rest) = l.strip_prefix("NAME=")
                        && distro.is_empty()
                    {
                        distro = rest.trim_matches(|c| c == '\'' || c == '"').to_string();
                    }
                    if let Some(rest) = l.strip_prefix("VERSION=")
                        && ver == "NA"
                    {
                        ver = rest.trim_matches(|c| c == '\'' || c == '"').to_string();
                    }
                }
                dist_file_path = Some("/etc/os-release".into());
                dist_file_parsed = true;
            }
        }
        // stock Debian/Ubuntu without os-release still identify from lsb-release
        if dist_file_path.is_none()
            && let Some(lsb) = getf("/etc/lsb-release")
            && (lsb.contains("Debian") || lsb.contains("Ubuntu"))
        {
            if lsb.contains("Ubuntu") {
                distro = "Ubuntu".into();
            } else {
                distro = "Debian".into();
            }
            dist_file_path = Some("/etc/lsb-release".into());
            dist_file_variety = Some("Debian".into());
            dist_file_parsed = true;
        }
    } else if freebsd {
        // Distribution.get_distribution_FreeBSD: platform.release() parsed for major.minor
        let rel = ug(1);
        distro = "FreeBSD".to_string();
        ver = rel.clone();
        codename = rel.clone();
        if let Some(c) = regex::Regex::new(r"(\d+)\.(\d+)-(RELEASE|STABLE|CURRENT|RC|PRERELEASE)")
            .unwrap()
            .captures(&rel)
        {
            ver = format!("{}.{}", &c[1], &c[2]);
        }
    } else if darwin {
        distro = "MacOSX".to_string();
    }
    let host = first("hostname");
    let fqdn = first("fqdn");
    // macOS facts follow ansible's Darwin collectors (hardware/darwin.py,
    // network/darwin.py): different key set and value shapes than Linux.
    let dsk = parse_kv(&sec("darwinsysctl"));
    let sk = |k: &str| -> String {
        dsk.iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let mut f: Map<String, Value> = Map::new();
    let mut put = |k: &str, v: Value| {
        f.insert(k.to_string(), v);
    };
    put("system", system.clone().into());
    put("kernel", ug(1).into());
    put("kernel_version", ug(3).into());
    put("architecture", ug(2).into());
    put("machine", ug(2).into());
    put(
        "userspace_bits",
        if ug(2).contains("64") { "64" } else { "32" }.into(),
    );
    if ug(2) == "x86_64" {
        put("userspace_architecture", "x86_64".into());
    }
    // CPE name as published in os-release (newer Ansible always reports the key, null when absent)
    put(
        "distribution_cpe_name",
        osr.iter()
            .find(|(k, _)| k == "CPE_NAME")
            .map(|(_, v)| Value::from(v.clone()))
            .filter(|v| v.as_str().is_some_and(|s| !s.is_empty()))
            .unwrap_or(Value::Null),
    );
    put("hostname", host.clone().into());
    put("nodename", ug(4).into());
    put("fqdn", fqdn.clone().into());
    put(
        "domain",
        fqdn.split_once('.').map(|(_, d)| d).unwrap_or("").into(),
    );
    put("user_id", ig(0).into());
    put("user_uid", num(ig(1)));
    put("user_gid", num(ig(2)));
    put("user_dir", ig(6).into());
    put("user_shell", ig(7).into());
    // real reads pwd.getpwnam().pw_gecos; on macOS that is the directory-service
    // GECOS field, which `dscacheutil` exposes (getent does not exist there)
    put(
        "user_gecos",
        if darwin { first("usergecos") } else { ig(8) }.into(),
    );
    put("real_user_id", num(ig(4)));
    put("real_group_id", num(ig(5)));
    put("effective_user_id", num(ig(1)));
    put("effective_group_id", num(ig(2)));
    put("distribution", distro.into());
    put("distribution_version", ver.clone().into());
    put(
        "distribution_major_version",
        ver.split('.').next().unwrap_or("").into(),
    );
    if let Some(m) = minor_version.clone() {
        put("distribution_minor_version", m.into());
    }
    put("distribution_release", codename.clone().into());
    if darwin {
        // ansible's DistributionFiles has no os-release on macOS: the Darwin branch
        // hardcodes distribution=MacOSX, version from sw_vers, release = platform.release()
        // (which is `uname -r`, the Darwin kernel version)
        let swv = first("swvers");
        put("distribution_version", swv.clone().into());
        put(
            "distribution_major_version",
            swv.split('.').next().unwrap_or("").into(),
        );
        put("distribution_release", ug(1).into());
    } else if let Some(p) = dist_file_path {
        put("distribution_file_path", p.into());
        if let Some(v) = dist_file_variety {
            put("distribution_file_variety", v.into());
        }
        if dist_file_parsed {
            put("distribution_file_parsed", true.into());
        }
    }
    put("os_family", family.into());
    // lsb: only actual `lsb_release -a` output or /etc/lsb-release content
    {
        let l = sec("lsbrelease");
        let mut lsb = Map::new();
        let get = |k: &str| -> Option<String> {
            l.iter().find_map(|x| {
                x.strip_prefix(&format!("{k}:"))
                    .or_else(|| x.strip_prefix(&format!("{k}=")))
                    .map(|v| v.trim().trim_matches('"').to_string())
                    .filter(|v| !v.is_empty())
            })
        };
        let id = get("Distributor ID").or_else(|| get("DISTRIB_ID"));
        let rel = get("Release").or_else(|| get("DISTRIB_RELEASE"));
        if let Some(id) = id {
            lsb.insert("id".into(), id.into());
        }
        if let Some(rel) = rel {
            lsb.insert("release".into(), rel.clone().into());
            lsb.insert(
                "major_release".into(),
                rel.split('.').next().unwrap_or("").into(),
            );
        }
        if let Some(c) = get("Codename").or_else(|| get("DISTRIB_CODENAME")) {
            lsb.insert("codename".into(), c.into());
        }
        if let Some(d) = get("Description").or_else(|| get("DISTRIB_DESCRIPTION")) {
            lsb.insert("description".into(), d.into());
        }
        put("lsb", Value::Object(lsb));
    }
    if !darwin {
        // real's platform.py: machine_id = get_file_content("/var/lib/dbus/machine-id")
        // or get_file_content("/etc/machine-id"); the key is only set when the
        // content is non-empty (so alpine, which has neither file, omits it).
        let dbus = sec("machineid_dbus");
        let etc = sec("machineid_etc");
        let mid = dbus
            .first()
            .filter(|s| !s.is_empty())
            .or_else(|| etc.first().filter(|s| !s.is_empty()));
        if let Some(m) = mid {
            put("machine_id", m.clone().into());
        }
    }
    // kernel command line
    if !darwin && !freebsd {
        let line = first("cmdline");
        let mut single = Map::new();
        let mut multi: Map<String, Value> = Map::new();
        for tok in line.split_whitespace() {
            let (k, v) = match tok.split_once('=') {
                Some((k, v)) => (k.to_string(), Value::from(v)),
                None => (tok.to_string(), Value::Bool(true)),
            };
            single.insert(k.clone(), v.clone());
            match multi.get_mut(&k) {
                Some(Value::Array(arr)) => arr.push(v),
                Some(old) => {
                    let o = old.clone();
                    *old = Value::Array(vec![o, v]);
                }
                None => {
                    multi.insert(k, v);
                }
            }
        }
        put("cmdline", Value::Object(single));
        put("proc_cmdline", Value::Object(multi));
    }
    // memory
    if darwin {
        // DarwinHardware.get_memory_facts: memtotal from hw.memsize; memfree is
        // total minus (wired+active+inactive pages * hw.pagesize) via vm_stat
        let total: i64 = sk("hw.memsize").parse().unwrap_or(0) / 1024 / 1024;
        let pagesize: i64 = sk("hw.pagesize").parse().unwrap_or(4096);
        let mut used_pages: i64 = 0;
        for l in sec("vmstat") {
            let l = l.trim_end_matches('.');
            if let Some((k, v)) = l.split_once(':')
                && matches!(
                    k.trim(),
                    "Pages wired down" | "Pages active" | "Pages inactive"
                )
                && let Ok(n) = v.trim().parse::<i64>()
            {
                used_pages += n;
            }
        }
        put("memtotal_mb", total.into());
        put(
            "memfree_mb",
            (total - used_pages * pagesize / 1024 / 1024).into(),
        );
    } else if freebsd {
        // FreeBSDHardware.get_memory_facts: sysctl vm.stats v_page_size/count/free
        let bm = sec("bsdmem");
        let n = |i: usize| -> i64 {
            bm.get(i)
                .and_then(|v| v.trim().parse::<i64>().ok())
                .unwrap_or(0)
        };
        let (pagesize, pagecount, freecount) = (n(0), n(1), n(2));
        put("memtotal_mb", (pagesize * pagecount / 1024 / 1024).into());
        put("memfree_mb", (pagesize * freecount / 1024 / 1024).into());
        let sw = sec("bsdswap");
        if let Some(last) = sw.iter().rev().find(|l| !l.trim().is_empty()) {
            let f: Vec<&str> = last.split_whitespace().collect();
            if f.len() >= 4
                && f[0] != "Device"
                && let (Ok(total), Ok(free)) = (f[1].parse::<i64>(), f[3].parse::<i64>())
            {
                put("swaptotal_mb", (total / 1024).into());
                put("swapfree_mb", (free / 1024).into());
            }
        }
    } else {
        let mem = parse_meminfo(&sec("meminfo"));
        let g = |k: &str| mem.get(k).copied().unwrap_or(0) / 1024;
        let (total, free) = (g("MemTotal"), g("MemFree"));
        let cache = g("Cached") + g("Buffers") + g("SReclaimable");
        let (st, sf) = (g("SwapTotal"), g("SwapFree"));
        put("memtotal_mb", total.into());
        put("memfree_mb", free.into());
        put("swaptotal_mb", st.into());
        put("swapfree_mb", sf.into());
        put(
            "memory_mb",
            json!({
                "real": {"total": total, "used": total - free, "free": free},
                "nocache": {"free": free + cache, "used": total - free - cache},
                "swap": {"total": st, "free": sf, "used": st - sf, "cached": g("SwapCached")},
            }),
        );
    }
    // loadavg / uptime
    // loadavg comes from /proc/loadavg (Linux) or sysctl vm.loadavg (BSD/macOS)
    // without requiring Python; real reports getloadavg() full precision, so
    // the two-decimal shell value is a documented precision divergence.
    {
        let l: Vec<f64> = sec("getloadavg")
            .iter()
            .filter_map(|x| x.trim().parse().ok())
            .take(3)
            .collect();
        if l.len() == 3 {
            put("loadavg", json!({"1m": l[0], "5m": l[1], "15m": l[2]}));
        }
    }
    if darwin {
        // kern.boottime prints "{ sec = N, usec = ... }"; real unpacks the binary form
        let boot: Option<i64> = sk("kern.boottime")
            .split_once("sec = ")
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .and_then(|s| s.trim_end_matches(',').parse().ok());
        put(
            "uptime_seconds",
            boot.and_then(|b| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|d| d.as_secs() as i64 - b)
            })
            .map(Value::from)
            .unwrap_or(Value::Null),
        );
    } else if freebsd {
        // FreeBSDHardware.get_uptime_facts: int(time.time() - kern.boottime.sec)
        let now = first("date")
            .split('|')
            .nth(6)
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0)
            });
        let boot = first("boottime")
            .split_once("sec = ")
            .and_then(|(_, r)| r.split_whitespace().next())
            .and_then(|v| v.trim_end_matches(',').parse::<i64>().ok());
        if let Some(b) = boot {
            put("uptime_seconds", (now - b).into());
        }
    } else {
        put(
            "uptime_seconds",
            first("uptime")
                .parse::<f64>()
                .map(|v| Value::from(v as i64))
                .unwrap_or(Value::Null),
        );
    }
    // cpu
    if darwin {
        // DarwinHardware.get_cpu_facts: the machdep.cpu branch reads sysctl values
        // verbatim (they stay strings, matching real's output); the fallback branch
        // uses system_profiler SPHardwareDataType
        let has_brand = dsk.iter().any(|(n, _)| n == "machdep.cpu.brand_string");
        if has_brand {
            put("processor", sk("machdep.cpu.brand_string").into());
            put("processor_cores", sk("machdep.cpu.core_count").into());
        } else {
            let mut name = String::new();
            let mut speed = String::new();
            for l in sec("sysprof") {
                if let Some((k, v)) = l.split_once(": ") {
                    match k.trim() {
                        "Processor Name" => name = v.trim().to_string(),
                        "Processor Speed" => speed = v.trim().to_string(),
                        _ => {}
                    }
                }
            }
            if !name.is_empty() {
                put("processor", format!("{} @ {}", name, speed).into());
            }
            put("processor_cores", sk("hw.physicalcpu").into());
        }
        let logical = sk("hw.logicalcpu");
        let vcpus = if !logical.is_empty() {
            logical
        } else {
            sk("hw.ncpu")
        };
        put("processor_vcpus", vcpus.into());
    } else if freebsd {
        // FreeBSDHardware.get_cpu_facts: dmesg.boot CPU/Logical lines + hw.ncpu
        let dmesg = sec("bsdproc");
        let mut procs: Vec<Value> = vec![];
        let mut cores: Option<String> = None;
        for l in &dmesg {
            if l.contains("CPU:")
                && let Some((_, rest)) = l.split_once("CPU:")
            {
                procs.push(Value::from(rest.trim().to_string()));
            }
            if l.contains("Logical CPUs per core") {
                let f: Vec<&str> = l.split_whitespace().collect();
                if let Some(v) = f.get(4) {
                    cores = Some((*v).to_string());
                }
            }
        }
        put("processor", Value::Array(procs));
        let ncpu = sec("bsdmem")
            .get(6)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if !ncpu.is_empty() {
            put("processor_count", ncpu.into());
        }
        if let Some(c) = cores {
            put("processor_cores", c.into());
        }
    } else {
        let cpu = sec("cpuinfo");
        let nproc = first("nproc").parse::<i64>().unwrap_or(1);
        let mut procs: Vec<String> = vec![];
        let mut idx = 0;
        let (mut vendor, mut model) = (String::new(), String::new());
        let mut physical = std::collections::BTreeSet::new();
        let mut cores_per = 0i64;
        let mut siblings = 0i64;
        let flush = |procs: &mut Vec<String>, idx: &mut i64, v: &str, m: &str| {
            if *idx >= 0 {
                procs.push(idx.to_string());
                if !v.is_empty() {
                    procs.push(v.to_string());
                    procs.push(m.to_string());
                }
            }
        };
        let mut seen = false;
        let mut cpu_flags: Option<Vec<Value>> = None;
        for l in &cpu {
            if let Some((k, v)) = l.split_once(':') {
                let (k, v) = (k.trim(), v.trim());
                match k {
                    "flags" => {
                        cpu_flags = Some(v.split_whitespace().map(Value::from).collect());
                    }
                    "processor" => {
                        if seen {
                            flush(&mut procs, &mut idx, &vendor, &model);
                        }
                        seen = true;
                        idx = v.parse().unwrap_or(0);
                    }
                    "vendor_id" => vendor = v.to_string(),
                    "model name" => model = v.to_string(),
                    "physical id" => {
                        physical.insert(v.to_string());
                    }
                    "cpu cores" => cores_per = v.parse().unwrap_or(0),
                    "siblings" => siblings = v.parse().unwrap_or(0),
                    _ => {}
                }
            }
        }
        if seen {
            flush(&mut procs, &mut idx, &vendor, &model);
        }
        let count = if physical.is_empty() {
            nproc
        } else {
            physical.len() as i64
        };
        let cores = if cores_per > 0 { cores_per } else { 1 };
        let threads = if cores_per > 0 && siblings > 0 {
            (siblings / cores_per).max(1)
        } else {
            round_div(siblings.max(1), cores)
        };
        put(
            "processor",
            Value::Array(procs.into_iter().map(Value::from).collect()),
        );
        if let Some(fl) = cpu_flags {
            put("flags", Value::Array(fl));
        }
        put("processor_count", count.into());
        put("processor_cores", cores.into());
        put("processor_threads_per_core", threads.into());
        put("processor_vcpus", (threads * count * cores).into());
        put("processor_nproc", nproc.into());
    }
    // DMI
    if !darwin {
        let dmi = parse_kv(&sec("dmi"));
        let d = |k: &str| {
            dmi.iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.clone())
                .filter(|v| !v.is_empty())
        };
        let na = |k: &str| d(k).unwrap_or_else(|| "NA".into());
        put("bios_date", na("bios_date").into());
        put("bios_vendor", na("bios_vendor").into());
        put("bios_version", na("bios_version").into());
        for k in [
            "board_asset_tag",
            "board_name",
            "board_serial",
            "board_vendor",
            "board_version",
            "chassis_asset_tag",
            "chassis_serial",
            "chassis_vendor",
            "chassis_version",
            "product_name",
            "product_serial",
            "product_uuid",
            "product_version",
        ] {
            put(k, na(k).into());
        }
        let ct = d("chassis_type").unwrap_or_default();
        let form = match ct.as_str() {
            "1" => "Other",
            "2" => "Unknown",
            "3" => "Desktop",
            "4" => "Low Profile Desktop",
            "5" => "Pizza Box",
            "6" => "Mini Tower",
            "7" => "Tower",
            "8" => "Portable",
            "9" => "Laptop",
            "10" => "Notebook",
            "11" => "Hand Held",
            "12" => "Docking Station",
            "13" => "All In One",
            "14" => "Sub Notebook",
            "15" => "Space-saving",
            "16" => "Lunch Box",
            "17" => "Main Server Chassis",
            "23" => "Rack Mount Chassis",
            "30" => "Tablet",
            "31" => "Convertible",
            "35" => "Mini PC",
            _ => "NA",
        };
        put("form_factor", form.into());
        put(
            "system_vendor",
            d("sys_vendor").unwrap_or_else(|| "NA".into()).into(),
        );
    }
    // Darwin hardware identification (DarwinHardware.get_mac_facts)
    if darwin {
        let model = sk("hw.model");
        put("model", model.clone().into());
        put("product_name", model.into());
        put("osversion", sk("kern.osversion").into());
        put("osrevision", sk("kern.osrevision").into());
    }
    // dns
    {
        let mut ns = vec![];
        let mut search = vec![];
        let mut opts = vec![];
        for l in sec("resolv") {
            let mut it = l.split_whitespace();
            match it.next() {
                Some("nameserver") => ns.extend(it.next().map(Value::from)),
                Some("search") | Some("domain") => search.extend(it.map(Value::from)),
                Some("options") => opts.extend(it.map(Value::from)),
                _ => {}
            }
        }
        let mut m = Map::new();
        m.insert("nameservers".into(), Value::Array(ns));
        if !search.is_empty() {
            m.insert("search".into(), Value::Array(search));
        }
        if !opts.is_empty() {
            let mut om = Map::new();
            for o in opts {
                if let Some(s) = o.as_str() {
                    om.insert(s.to_string(), Value::Bool(true));
                }
            }
            m.insert("options".into(), Value::Object(om));
        }
        put("dns", Value::Object(m));
    }
    // environment of the connection (awk emits one escaped line per variable)
    {
        let mut env = Map::new();
        for l in sec("env") {
            if let Some((k, v)) = l.split_once('=')
                && !k.is_empty()
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                let mut val = String::new();
                let mut it = v.chars();
                while let Some(c) = it.next() {
                    if c == '\\' {
                        match it.next() {
                            Some('n') => val.push('\n'),
                            Some('\\') => val.push('\\'),
                            Some(o) => {
                                val.push('\\');
                                val.push(o);
                            }
                            None => val.push('\\'),
                        }
                    } else {
                        val.push(c);
                    }
                }
                env.insert(k.to_string(), val.into());
            }
        }
        put("env", Value::Object(env));
    }
    put("fips", (first("fips").trim() == "1").into());
    put("hostnqn", first("hostnqn").into());
    put(
        "iscsi_iqn",
        first("iqn")
            .strip_prefix("InitiatorName=")
            .unwrap_or("")
            .to_string()
            .into(),
    );
    put("fibre_channel_wwn", json!([]));
    put("is_chroot", (first("chroot") == "true").into());
    put("apparmor", json!({"status": first("apparmor")}));
    {
        let se = sec("selinux");
        // Mirror real's SelinuxFactCollector without Python: HAVE_SELINUX is
        // whether libselinux.so.1 is loadable; enabled/policyvers/mode come from
        // selinuxfs (/sys/fs/selinux) and /etc/selinux/config.
        let find = |p: &str| se.iter().find_map(|l| l.strip_prefix(p));
        let libok = find("lib=").map(|v| v == "1").unwrap_or(false);
        let mut m = Map::new();
        if !libok {
            m.insert("status".into(), "Missing selinux Python library".into());
        } else {
            let int_of = |p: &str| find(p).and_then(|v| v.trim().parse::<i64>().ok());
            let mode_dict = |v: i64| match v {
                1 => Value::from("enforcing"),
                0 => Value::from("permissive"),
                -1 => Value::from("disabled"),
                _ => Value::from("unknown"),
            };
            if int_of("enabled=").unwrap_or(0) != 1 {
                m.insert("status".into(), "disabled".into());
            } else {
                m.insert("status".into(), "enabled".into());
                // policyvers: real catches (AttributeError, OSError) -> 'unknown'
                m.insert(
                    "policyvers".into(),
                    int_of("policyvers=")
                        .map(Value::from)
                        .unwrap_or_else(|| Value::from("unknown")),
                );
                // config_mode: real maps the rc of selinux_getenforcemode
                let cfg = match (int_of("configmode_rc="), int_of("configmode=")) {
                    (Some(0), Some(v)) => mode_dict(v),
                    _ => Value::from("unknown"),
                };
                m.insert("config_mode".into(), cfg);
                // mode: real maps security_getenforce() through the same dict
                m.insert(
                    "mode".into(),
                    int_of("enforce=")
                        .map(mode_dict)
                        .unwrap_or_else(|| Value::from("unknown")),
                );
                // type: real's selinux_getpolicytype wrapper raises OSError on
                // rc<0 (restype=_check_rc), which the collector maps to 'unknown'
                let ty = match int_of("policytype_rc=") {
                    Some(0) => se
                        .iter()
                        .find_map(|l| l.strip_prefix("policytype="))
                        .filter(|t| !t.is_empty())
                        .map(Value::from)
                        .unwrap_or_else(|| Value::from("unknown")),
                    _ => Value::from("unknown"),
                };
                m.insert("type".into(), ty);
            }
        }
        put("selinux", Value::Object(m));
        put("selinux_python_present", libok.into());
    }
    // date_time
    {
        let d: Vec<String> = first("date").split('|').map(String::from).collect();
        let u: Vec<String> = sec("date")
            .get(1)
            .map(|l| l.split('|').map(String::from).collect())
            .unwrap_or_default();
        let g = |i: usize| d.get(i).cloned().unwrap_or_default();
        let tz_off = g(8);
        put(
            "date_time",
            json!({
                "year": g(0), "month": g(1), "day": g(2), "hour": g(3), "minute": g(4), "second": g(5),
                "epoch": g(6), "epoch_int": g(6), "tz": g(7), "tz_dst": g(7), "tz_offset": tz_off,
                "weekday": g(9), "weekday_number": g(10), "weeknumber": g(11),
                "date": format!("{}-{}-{}", g(0), g(1), g(2)),
                "time": format!("{}:{}:{}", g(3), g(4), g(5)),
                "iso8601": u.get(1).cloned().unwrap_or_default(),
                "iso8601_basic": u.first().cloned().unwrap_or_default(),
                "iso8601_basic_short": u.first().map(|b| b.replace(['-', ':'], "").chars().take(15).collect::<String>()).unwrap_or_default(),
                "iso8601_micro": u.get(1).map(|v| v.replace('Z', ".000000Z")).unwrap_or_default(),
            }),
        );
    }
    // capabilities
    {
        let c = sec("capsh");
        if c.is_empty() {
            put("system_capabilities", "N/A".into());
            put("system_capabilities_enforced", "N/A".into());
        } else {
            let mut enforced = "NA";
            let mut caps: Vec<Value> = vec![];
            for l in &c {
                if let Some(rest) = l.strip_prefix("Current:") {
                    if rest.trim() == "=ep" {
                        enforced = "False";
                        caps.clear();
                    } else {
                        enforced = "True";
                        if let Some((_, rhs)) = l.split_once('=') {
                            caps = rhs.split(',').map(|x| x.trim()).map(Value::from).collect();
                        }
                    }
                }
            }
            put("system_capabilities_enforced", enforced.into());
            put("system_capabilities", Value::Array(caps));
        }
    }
    // virtualization
    if darwin {
        // ansible has no Darwin virtualization collector, so the generic base
        // defaults (all empty) are what real reports on macOS
        put("virtualization_type", "".into());
        put("virtualization_role", "".into());
        put("virtualization_tech_guest", json!([]));
        put("virtualization_tech_host", json!([]));
    } else if freebsd {
        // FreeBSDVirtual: sysctl kern.vm_guest / hw.hv_vendor / jail + kldstat
        let bv = parse_kv(&sec("bsdvirt"));
        let g = |k: &str| {
            bv.iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_default()
        };
        let mut guest: Vec<String> = vec![];
        let mut host: Vec<String> = vec![];
        let mut vtype = String::new();
        let mut role = String::new();
        let add = |gv: &mut Vec<String>, x: &str| {
            if !gv.iter().any(|s| s == x) {
                gv.push(x.to_string());
            }
        };
        for (key, val) in [
            ("kern.vm_guest", g("kern.vm_guest")),
            ("hw.hv_vendor", g("hw.hv_vendor")),
            ("security.jail.jailed", g("security.jail.jailed")),
            ("hw.model", g("hw.model")),
        ] {
            let lower = val.to_lowercase();
            if val.is_empty() {
                continue;
            }
            if lower.starts_with("kvm")
                || lower.starts_with("bochs")
                || lower.starts_with("smartdc")
                || val == "QEMU"
            {
                add(&mut guest, "kvm");
                if vtype.is_empty() {
                    vtype = "kvm".into();
                    role = "guest".into();
                }
            }
            if lower.contains("vmware") {
                add(&mut guest, "VMware");
                if vtype.is_empty() {
                    vtype = "VMware".into();
                    role = "guest".into();
                }
            }
            if val == "VirtualBox" {
                add(&mut guest, "virtualbox");
                if vtype.is_empty() {
                    vtype = "virtualbox".into();
                    role = "guest".into();
                }
            }
            if val.starts_with("HVM domU")
                || val.starts_with("XenPVH")
                || val.starts_with("XenPV")
                || val.starts_with("XenPVHVM")
            {
                add(&mut guest, "xen");
                if vtype.is_empty() {
                    vtype = "xen".into();
                    role = "guest".into();
                }
            }
            if val == "Hyper-V" {
                add(&mut guest, "Hyper-V");
                if vtype.is_empty() {
                    vtype = "Hyper-V".into();
                    role = "guest".into();
                }
            }
            if val == "Parallels" {
                add(&mut guest, "parallels");
                if vtype.is_empty() {
                    vtype = "parallels".into();
                    role = "guest".into();
                }
            }
            if val == "RHEV Hypervisor" {
                add(&mut guest, "RHEV");
                if vtype.is_empty() {
                    vtype = "RHEV".into();
                    role = "guest".into();
                }
            }
            if val == "bhyve" {
                add(&mut guest, "bhyve");
                if vtype.is_empty() {
                    vtype = "bhyve".into();
                    role = "guest".into();
                }
            }
            if key == "security.jail.jailed" && val == "1" {
                add(&mut guest, "jails");
                if vtype.is_empty() {
                    vtype = "jails".into();
                    role = "guest".into();
                }
            }
            if val == "OpenBSD" {
                add(&mut guest, "vmm");
                if vtype.is_empty() {
                    vtype = "vmm".into();
                    role = "guest".into();
                }
            }
        }
        if g("vmm") == "1" {
            add(&mut host, "bhyve");
            vtype = "bhyve".into();
            role = "host".into();
        }
        put("virtualization_type", vtype.into());
        put("virtualization_role", role.into());
        put(
            "virtualization_tech_guest",
            Value::Array(guest.into_iter().map(Value::from).collect()),
        );
        put(
            "virtualization_tech_host",
            Value::Array(host.into_iter().map(Value::from).collect()),
        );
    } else {
        let v = sec("virt");
        let kind = v.first().cloned().unwrap_or_default();
        let cont = v.get(1).cloned().unwrap_or_default();
        let (vtype, role, mut guest) = if !cont.is_empty() && cont != "none" {
            (
                cont.clone(),
                "guest",
                vec!["container".to_string(), cont.clone()],
            )
        } else if !kind.is_empty() && kind != "none" {
            (kind.clone(), "guest", vec![kind.clone()])
        } else {
            (String::new(), "NA", vec![])
        };
        if matches!(
            vtype.as_str(),
            "docker" | "lxc" | "podman" | "openvz" | "containerd"
        ) && !guest.iter().any(|g| g == "container")
        {
            guest.insert(0, "container".to_string());
        }
        put("virtualization_type", vtype.into());
        put("virtualization_role", role.into());
        put(
            "virtualization_tech_guest",
            Value::Array(guest.into_iter().map(Value::from).collect()),
        );
        // real reports host virtualization tech from loaded modules (/sys/module)
        let mut host_tech: Vec<String> = vec![];
        for m in sec("hostvirt") {
            let m = m.trim().to_string();
            if !m.is_empty() && !host_tech.contains(&m) {
                host_tech.push(m);
            }
        }
        put(
            "virtualization_tech_host",
            Value::Array(host_tech.into_iter().map(Value::from).collect()),
        );
    }
    put(
        "pkg_mgr",
        match (system.as_str(), first("pkgmgr").as_str()) {
            (_, "apt-get") => "apt".to_string(),
            (_, "brew") => "homebrew".to_string(),
            ("FreeBSD", _) => "pkgng".to_string(),
            (_, x) => x.to_string(),
        }
        .into(),
    );
    // service_mgr.py maps MacOSX to launchd (macOS is always >= 10.4)
    if darwin {
        put("service_mgr", "launchd".into());
    } else if freebsd {
        put("service_mgr", "bsdinit".into());
    } else {
        put("service_mgr", first("svcmgr").into());
    }
    {
        let py = sec("python");
        if py.len() >= 4 {
            let vparts: Vec<&str> = py[1].split('.').collect();
            let vi: Vec<Value> = vparts
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    if i == 3 {
                        Value::from(*p)
                    } else {
                        Value::from(p.parse::<i64>().unwrap_or(0))
                    }
                })
                .collect();
            let n = |i: usize| {
                vparts
                    .get(i)
                    .and_then(|p| p.parse::<i64>().ok())
                    .unwrap_or(0)
            };
            put(
                "python",
                json!({
                    "executable": py[0], "has_sslcontext": py[3] == "True", "type": py[2],
                    "version": {"major": n(0), "minor": n(1), "micro": n(2), "releaselevel": vparts.get(3).copied().unwrap_or("final"), "serial": n(4)},
                    "version_info": vi,
                }),
            );
            put(
                "python_version",
                format!("{}.{}.{}", n(0), n(1), n(2)).into(),
            );
        }
    }
    {
        let sd = sec("systemd");
        if let Some(l) = sd.first() {
            let ver = l.split_whitespace().nth(1).unwrap_or("").to_string();
            put(
                "systemd",
                json!({"version": ver.parse::<i64>().map(Value::from).unwrap_or(Value::from(ver)), "features": sd.get(1).cloned().unwrap_or_default()}),
            );
        }
    }
    for l in sec("sshkeys") {
        if let Some((t, rest)) = l.split_once(' ') {
            let mut it = rest.split_whitespace();
            if let (Some(kt), Some(k)) = (it.next(), it.next()) {
                put(&format!("ssh_host_key_{t}_public"), k.into());
                put(&format!("ssh_host_key_{t}_public_keytype"), kt.into());
            }
        }
    }
    if !darwin && !freebsd {
        put(
            "lvm",
            if sec("lvm").is_empty() {
                Value::from("N/A")
            } else {
                json!({"lvs": {}, "vgs": {}, "pvs": {}})
            },
        );
    }
    // block devices
    if freebsd {
        // FreeBSDHardware.get_device_facts: drive/slice names from /dev
        let drive_re =
            regex::Regex::new(r"^(ada?|da|a?cd|amrd|idad|ipsd|md|mfid|mlxd|twed|vtbd)\d+$")
                .unwrap();
        let slice_re = regex::Regex::new(
            r"^((?:ada?|da|a?cd|amrd|idad|ipsd|md|mfid|mlxd|twed|vtbd)\d+)[ps]\d+\w*$",
        )
        .unwrap();
        let mut names: Vec<String> = sec("devnodes")
            .into_iter()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect();
        names.sort();
        let mut map: std::collections::BTreeMap<String, Vec<Value>> = Default::default();
        for n in &names {
            if drive_re.is_match(n) {
                map.entry(n.clone()).or_default();
            } else if let Some(c) = slice_re.captures(n) {
                let base = c.get(1).unwrap().as_str().to_string();
                map.entry(base).or_default().push(Value::from(n.clone()));
            }
        }
        let devs: Map<String, Value> = map.into_iter().map(|(k, v)| (k, Value::Array(v))).collect();
        put("devices", Value::Object(devs));
    } else if !darwin {
        let lines = sec("blocks");
        let mut raw: Vec<(String, Vec<String>, Vec<Vec<String>>)> = vec![];
        for l in &lines {
            if let Some(p) = l.strip_prefix("  ") {
                if let Some(last) = raw.last_mut() {
                    last.2.push(p.split('|').map(String::from).collect());
                }
            } else {
                let f: Vec<String> = l.split('|').map(String::from).collect();
                if f.len() >= 15 {
                    raw.push((f[0].clone(), f, vec![]));
                }
            }
        }
        // device link maps: /dev/disk/by-* links plus the reverse slave map (masters)
        let mut maps: std::collections::BTreeMap<
            String,
            std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
        > = Default::default();
        for l in sec("devlinks") {
            let f: Vec<&str> = l.split('|').collect();
            if f.len() >= 3 {
                let kind = match f[0] {
                    "id" => "ids",
                    "uuid" => "uuids",
                    "label" => "labels",
                    "path" => "paths",
                    other => other,
                };
                maps.entry(kind.to_string())
                    .or_default()
                    .entry(f[1].to_string())
                    .or_default()
                    .insert(f[2].to_string());
            }
        }
        for (name, f, _) in &raw {
            for slave in csv_list(f.get(12).map(String::as_str).unwrap_or("")) {
                maps.entry("masters".to_string())
                    .or_default()
                    .entry(slave)
                    .or_default()
                    .insert(name.clone());
            }
        }
        let link_list = |kind: &str, name: &str| -> Vec<Value> {
            maps.get(kind)
                .and_then(|m| m.get(name))
                .map(|v| v.iter().cloned().map(Value::from).collect())
                .unwrap_or_default()
        };
        let make_links = |name: &str| -> Value {
            let mut o = Map::new();
            for kind in ["ids", "labels", "masters", "paths", "uuids"] {
                o.insert(kind.to_string(), Value::Array(link_list(kind, name)));
            }
            Value::Object(o)
        };
        let global = |kind: &str| -> Value {
            let m = maps.get(kind).cloned().unwrap_or_default();
            Value::Object(
                m.into_iter()
                    .map(|(k, v)| (k, Value::Array(v.into_iter().map(Value::from).collect())))
                    .collect(),
            )
        };
        put(
            "device_links",
            json!({
                "ids": global("ids"),
                "labels": global("labels"),
                "masters": global("masters"),
                "paths": global("paths"),
                "uuids": global("uuids"),
            }),
        );
        let mut lspci_map: std::collections::HashMap<String, String> = Default::default();
        for l in sec("lspci") {
            let mut it = l.splitn(2, ' ');
            if let (Some(id), Some(desc)) = (it.next(), it.next()) {
                lspci_map.insert(id.trim().to_string(), desc.trim().to_string());
            }
        }
        let pci_re = regex::Regex::new(r"[0-9a-f]{4}:[0-9a-f]{2}:[01][0-9a-f]\.[0-7]").unwrap();
        let mut devs = Map::new();
        for (name, f, parts) in &raw {
            let raw_size = f[1].trim().parse::<i64>().unwrap_or(0);
            let hsector = if f[4].trim().is_empty() {
                "512"
            } else {
                f[4].trim()
            };
            let sectorsize = if f[7].trim().is_empty() {
                hsector
            } else {
                f[7].trim()
            };
            let ss_i = sectorsize.parse::<i64>().unwrap_or(512).max(1);
            let sectors = raw_size * 512 / ss_i;
            let model = if f[5].trim().is_empty() {
                Value::Null
            } else {
                f[5].trim().into()
            };
            let vendor = if f[6].trim().is_empty() {
                Value::Null
            } else {
                f[6].trim().into()
            };
            let support_discard = if f[9].trim() == "0" {
                "0".to_string()
            } else {
                f[8].trim().to_string()
            };
            let sched = f[10].as_str();
            let scheduler_mode = match (sched.find('['), sched.rfind(']')) {
                (Some(a), Some(b)) if b > a => sched[a + 1..b].to_string(),
                _ => String::new(),
            };
            let host_desc = pci_re
                .find_iter(f.get(13).map(String::as_str).unwrap_or(""))
                .last()
                .and_then(|m| lspci_map.get(m.as_str()).cloned())
                .unwrap_or_default();
            let mut d = Map::new();
            d.insert(
                "holders".into(),
                Value::Array(
                    csv_list(f.get(11).map(String::as_str).unwrap_or(""))
                        .into_iter()
                        .map(Value::from)
                        .collect(),
                ),
            );
            d.insert("host".into(), host_desc.into());
            d.insert("links".into(), make_links(name));
            d.insert("model".into(), model);
            let mut pmap = Map::new();
            for p in parts {
                if p.len() < 8 || p[0].trim().is_empty() {
                    continue;
                }
                let pname = p[0].trim();
                let praw = p[1].trim().parse::<i64>().unwrap_or(0);
                let ph = if p[4].trim().is_empty() {
                    "512"
                } else {
                    p[4].trim()
                };
                let pss = if p[3].trim().is_empty() {
                    ph
                } else {
                    p[3].trim()
                };
                let pss_i = pss.parse::<i64>().unwrap_or(512).max(1);
                let psectors = praw * 512 / pss_i;
                let mut pm = Map::new();
                pm.insert(
                    "holders".into(),
                    Value::Array(
                        csv_list(p.get(5).map(String::as_str).unwrap_or(""))
                            .into_iter()
                            .map(Value::from)
                            .collect(),
                    ),
                );
                pm.insert("links".into(), make_links(pname));
                pm.insert("sectors".into(), psectors.into());
                pm.insert("sectorsize".into(), pss_i.into());
                pm.insert("size".into(), human_size((psectors * pss_i) as u64).into());
                pm.insert("start".into(), p[2].trim().into());
                let puuid = maps
                    .get("uuids")
                    .and_then(|m| m.get(pname))
                    .and_then(|s| s.iter().next())
                    .cloned()
                    .map(Value::from)
                    .unwrap_or(Value::Null);
                pm.insert("uuid".into(), puuid);
                pmap.insert(pname.to_string(), Value::Object(pm));
            }
            d.insert("partitions".into(), Value::Object(pmap));
            d.insert("removable".into(), f[3].trim().into());
            d.insert("rotational".into(), f[2].trim().into());
            d.insert("sas_address".into(), Value::Null);
            d.insert("sas_device_handle".into(), Value::Null);
            d.insert("scheduler_mode".into(), scheduler_mode.into());
            d.insert("sectors".into(), sectors.into());
            d.insert("sectorsize".into(), sectorsize.into());
            d.insert("size".into(), human_size((sectors * ss_i) as u64).into());
            d.insert("support_discard".into(), support_discard.into());
            d.insert("vendor".into(), vendor);
            d.insert("virtual".into(), 1.into());
            if let Some(serial) = f.get(14).map(|v| v.trim()).filter(|v| !v.is_empty()) {
                d.insert("serial".into(), serial.into());
            }
            devs.insert(name.clone(), Value::Object(d));
        }
        put("devices", Value::Object(devs));
    }
    // mounts
    if freebsd {
        use std::collections::HashMap;
        // df -kP: total/available 1024-byte blocks per mountpoint
        let mut dfk: HashMap<String, (i64, i64)> = HashMap::new();
        for l in sec("df_k").iter().skip(1) {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() >= 6 {
                let mnt = f[f.len() - 1].to_string();
                if let (Ok(total), Ok(avail)) = (f[1].parse::<i64>(), f[3].parse::<i64>()) {
                    dfk.insert(mnt, (total, avail));
                }
            }
        }
        // df -iPk: inode used/free per mountpoint
        let mut dfi: HashMap<String, (i64, i64)> = HashMap::new();
        for l in sec("df_i").iter().skip(1) {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() >= 9 {
                let mnt = f[f.len() - 1].to_string();
                if let (Ok(used), Ok(free)) = (f[5].parse::<i64>(), f[6].parse::<i64>()) {
                    dfi.insert(mnt, (used, free));
                }
            }
        }
        // dumpfs (UFS) fsize/bsize per device
        let mut dump: HashMap<String, (i64, i64)> = HashMap::new();
        let mut cur_dev: Option<String> = None;
        let mut cur_fsize: Option<i64> = None;
        let mut cur_bsize: Option<i64> = None;
        for l in sec("dumpfs") {
            if let Some(d) = l.strip_prefix("==") {
                if let Some(dev) = cur_dev.take()
                    && let (Some(fs), Some(bs)) = (cur_fsize, cur_bsize)
                {
                    dump.insert(dev, (fs, bs));
                }
                cur_dev = Some(d.trim().to_string());
                cur_fsize = None;
                cur_bsize = None;
            } else if l.starts_with("fsize ") {
                cur_fsize = l
                    .split_whitespace()
                    .nth(1)
                    .and_then(|v| v.parse::<i64>().ok());
            } else if l.starts_with("bsize ") {
                cur_bsize = l
                    .split_whitespace()
                    .nth(1)
                    .and_then(|v| v.parse::<i64>().ok());
            }
        }
        if let Some(dev) = cur_dev.take()
            && let (Some(fs), Some(bs)) = (cur_fsize, cur_bsize)
        {
            dump.insert(dev, (fs, bs));
        }
        // fallback stat -f %k per fstab mount
        let mut mountblk: HashMap<String, i64> = HashMap::new();
        for l in sec("mountblk") {
            let f: Vec<&str> = l.split('|').collect();
            if f.len() >= 3
                && let Some(mnt) = f[0].strip_prefix("==")
                && let Ok(k) = f[1].trim().parse::<i64>()
            {
                mountblk.insert(mnt.to_string(), k);
            }
        }
        let mut ms = vec![];
        for l in sec("fstab") {
            let t = l.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = t.split_whitespace().collect();
            if f.len() < 4 {
                continue;
            }
            let (dev, mnt, fs, opts) = (f[0], f[1], f[2], f[3]);
            let mut m = Map::new();
            m.insert("device".into(), dev.into());
            m.insert("mount".into(), mnt.into());
            m.insert("fstype".into(), fs.into());
            m.insert("options".into(), opts.into());
            if let Some(&(total_k, avail_k)) = dfk.get(mnt) {
                let size_total = total_k * 1024;
                let size_avail = avail_k * 1024;
                let (fsize, bsize) = if let Some(&(fsz, bsz)) = dump.get(dev) {
                    (fsz, bsz)
                } else if matches!(fs, "msdosfs" | "vfat" | "fat" | "exfat") {
                    (512, 512)
                } else if matches!(fs, "ufs" | "ffs") {
                    (4096, mountblk.get(mnt).copied().unwrap_or(32768))
                } else {
                    let k = mountblk.get(mnt).copied().unwrap_or(4096);
                    (k, k)
                };
                if fsize > 0 {
                    let blocks = size_total / fsize;
                    let bavail = size_avail / fsize;
                    m.insert("size_total".into(), size_total.into());
                    m.insert("size_available".into(), size_avail.into());
                    m.insert("block_size".into(), bsize.into());
                    m.insert("block_total".into(), blocks.into());
                    m.insert("block_available".into(), bavail.into());
                    m.insert("block_used".into(), (blocks - bavail).into());
                }
                if let Some(&(iused, ifree)) = dfi.get(mnt) {
                    m.insert("inode_total".into(), (iused + ifree).into());
                    m.insert("inode_available".into(), ifree.into());
                    m.insert("inode_used".into(), iused.into());
                }
            }
            ms.push(Value::Object(m));
        }
        put("mounts", Value::Array(ms));
    } else if !darwin {
        // Linux: findmnt marks bind mounts (source contains `]`), lsblk supplies
        // device UUIDs; uuid falls back to N/A.
        let mut bind_mounts: std::collections::HashSet<String> = Default::default();
        for l in sec("findmnt") {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() >= 2 && f[1].contains(']') {
                bind_mounts.insert(f[0].to_string());
            }
        }
        let mut uuids: std::collections::HashMap<String, String> = Default::default();
        for l in sec("lsblk_uuids") {
            let t = l.trim();
            if let Some((dev, uuid)) = t.rsplit_once(char::is_whitespace) {
                let dev = dev.trim();
                let uuid = uuid.trim();
                if !dev.is_empty() {
                    uuids
                        .entry(dev.to_string())
                        .or_insert_with(|| uuid.to_string());
                }
            }
        }
        let mut ms = vec![];
        for l in sec("mountstats") {
            let f: Vec<&str> = l.split('|').collect();
            if f.len() < 6 {
                continue;
            }
            let mut m = Map::new();
            let dev = f[0].to_string();
            let mnt = f[1].to_string();
            let opt = if bind_mounts.contains(&mnt) && !f[3].contains("bind") {
                format!("{},bind", f[3])
            } else {
                f[3].to_string()
            };
            m.insert("device".into(), dev.clone().into());
            m.insert("mount".into(), mnt.into());
            m.insert("fstype".into(), f[2].into());
            m.insert("options".into(), opt.into());
            m.insert(
                "dump".into(),
                f[4].trim().parse::<i64>().unwrap_or(0).into(),
            );
            m.insert(
                "passno".into(),
                f[5].trim().parse::<i64>().unwrap_or(0).into(),
            );
            if f.len() >= 15 {
                let labels = [
                    "size_total",
                    "size_available",
                    "block_size",
                    "block_total",
                    "block_available",
                    "block_used",
                    "inode_total",
                    "inode_available",
                    "inode_used",
                ];
                for (i, label) in labels.iter().enumerate() {
                    let v = f[6 + i].trim();
                    if !v.is_empty() {
                        m.insert((*label).into(), v.parse::<i64>().unwrap_or(0).into());
                    }
                }
            }
            let uuid = uuids
                .get(&dev)
                .cloned()
                .filter(|u| !u.is_empty())
                .unwrap_or_else(|| "N/A".to_string());
            m.insert("uuid".into(), uuid.into());
            ms.push(Value::Object(m));
        }
        put("mounts", Value::Array(ms));
    }
    // network interfaces
    if darwin || freebsd {
        // GenericBsdIfconfigNetwork: parse `ifconfig -a` output plus the default
        // routes from `route -n get [-inet6] default`
        let iflines = sec("ifconfig");
        if !iflines.is_empty() {
            let (ifs, all4, all6) = parse_bsd_ifconfig(&iflines, darwin);
            let names: Vec<Value> = ifs.keys().map(|k| Value::from(k.clone())).collect();
            put("interfaces", Value::Array(names));
            put("all_ipv4_addresses", Value::Array(all4));
            put("all_ipv6_addresses", Value::Array(all6));
            let mut d4 = parse_route_defaults(&sec("route4"));
            let mut d6 = parse_route_defaults(&sec("route6"));
            merge_default_interface(&mut d4, &ifs, "ipv4");
            merge_default_interface(&mut d6, &ifs, "ipv6");
            put("default_ipv4", Value::Object(d4));
            put("default_ipv6", Value::Object(d6));
            for (n, m) in ifs {
                let key = n.replace(['-', '.', ':'], "_");
                put(&key, Value::Object(m));
            }
        }
    } else {
        let links = sec("iplink");
        if !links.is_empty() {
            // `ip -o link`: "2: eth0: <FLAGS> mtu 1500 ... link/ether aa:bb:cc:dd:ee:ff brd ..."
            let mut ifs: std::collections::BTreeMap<String, Map<String, Value>> =
                Default::default();
            let mut order: Vec<(i64, String)> = vec![];
            for l in &links {
                let mut head = l.splitn(3, ':');
                let (idx_s, name, rest) = (head.next(), head.next(), head.next());
                let (Some(name), Some(rest)) = (name, rest) else {
                    continue;
                };
                let idx = idx_s
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .unwrap_or(0);
                let name = name.trim().split('@').next().unwrap_or("").to_string();
                let toks: Vec<&str> = rest.split_whitespace().collect();
                let mtu = toks
                    .iter()
                    .position(|t| *t == "mtu")
                    .and_then(|i| toks.get(i + 1))
                    .and_then(|v| v.parse::<i64>().ok())
                    .unwrap_or(0);
                let mac = toks
                    .iter()
                    .position(|t| t.starts_with("link/"))
                    .and_then(|i| toks.get(i + 1).map(|v| v.to_string()));
                let ltype = toks
                    .iter()
                    .find(|t| t.starts_with("link/"))
                    .map(|t| t.trim_start_matches("link/"))
                    .unwrap_or("");
                let up = rest.contains("UP") && !rest.contains("state DOWN");
                let mut m = Map::new();
                m.insert("device".into(), name.clone().into());
                m.insert("active".into(), up.into());
                m.insert(
                    "type".into(),
                    match ltype {
                        "ether" => "ether",
                        "loopback" => "loopback",
                        o => o,
                    }
                    .into(),
                );
                m.insert("mtu".into(), mtu.into());
                m.insert("promisc".into(), rest.contains("PROMISC").into());
                if let Some(mc) = mac.filter(|_| ltype != "loopback") {
                    m.insert("macaddress".into(), mc.into());
                }
                let mut have_meta = false;
                for l in sec("netmeta") {
                    let f: Vec<&str> = l.split('|').collect();
                    if f.len() >= 4 && f[0] == name {
                        if !f[1].trim().is_empty() {
                            m.insert("module".into(), f[1].trim().into());
                        }
                        if !f[2].trim().is_empty() {
                            m.insert("pciid".into(), f[2].trim().into());
                        }
                        if let Ok(sp) = f[3].trim().parse::<i64>() {
                            m.insert("speed".into(), sp.into());
                        }
                        have_meta = true;
                        break;
                    }
                }
                if !have_meta
                    && let Some(sp) = parse_kv(&sec("netspeed"))
                        .into_iter()
                        .find(|(k, _)| *k == name)
                        .and_then(|(_, v)| v.parse::<i64>().ok())
                {
                    m.insert("speed".into(), sp.into());
                }
                ifs.insert(name.clone(), m);
                order.push((idx, name));
            }
            order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
            // ethtool data (features/timestamping) when the tool is installed
            {
                let et = sec("ethtool");
                let mut dev: Option<String> = None;
                let mut ts = false;
                let mut features: Map<String, Value> = Map::new();
                let mut timestamping: Vec<Value> = vec![];
                let mut hw_filters: Vec<Value> = vec![];
                let mut phc: Option<i64> = None;
                let re_sof = regex::Regex::new(r"SOF_TIMESTAMPING_(\w+)").unwrap();
                let re_hwt = regex::Regex::new(r"HWTSTAMP_FILTER_(\w+)").unwrap();
                let re_phc = regex::Regex::new(r"PTP Hardware Clock: (\d+)").unwrap();
                let mut flush_dev = |dev: &Option<String>,
                                     features: &mut Map<String, Value>,
                                     ts: &mut bool,
                                     timestamping: &mut Vec<Value>,
                                     hw_filters: &mut Vec<Value>,
                                     phc: &mut Option<i64>| {
                    if let Some(d) = dev
                        && let Some(m) = ifs.get_mut(d)
                    {
                        if !features.is_empty() {
                            m.insert("features".into(), Value::Object(std::mem::take(features)));
                        }
                        if *ts {
                            m.insert(
                                "timestamping".into(),
                                Value::Array(std::mem::take(timestamping)),
                            );
                            m.insert(
                                "hw_timestamp_filters".into(),
                                Value::Array(std::mem::take(hw_filters)),
                            );
                            if let Some(p) = phc.take() {
                                m.insert("phc_index".into(), p.into());
                            }
                        }
                    }
                    features.clear();
                    timestamping.clear();
                    hw_filters.clear();
                    *phc = None;
                    *ts = false;
                };
                for l in &et {
                    if let Some(rest) = l.strip_prefix("==") {
                        flush_dev(
                            &dev,
                            &mut features,
                            &mut ts,
                            &mut timestamping,
                            &mut hw_filters,
                            &mut phc,
                        );
                        dev = Some(rest.trim().to_string());
                    } else if l.trim() == "--T" {
                        ts = true;
                    } else if ts {
                        if let Some(c) = re_phc.captures(l)
                            && let Ok(v) = c[1].parse::<i64>()
                        {
                            phc = Some(v);
                        }
                        for c in re_sof.captures_iter(l) {
                            timestamping.push(Value::from(c[1].to_lowercase()));
                        }
                        for c in re_hwt.captures_iter(l) {
                            hw_filters.push(Value::from(c[1].to_lowercase()));
                        }
                    } else if !l.is_empty()
                        && !l.trim_end().ends_with(':')
                        && let Some((k, v)) = l.split_once(": ")
                    {
                        let k = k.trim();
                        let v = v.trim();
                        if !k.is_empty() && !v.is_empty() {
                            features.insert(k.replace('-', "_"), v.into());
                        }
                    }
                }
                flush_dev(
                    &dev,
                    &mut features,
                    &mut ts,
                    &mut timestamping,
                    &mut hw_filters,
                    &mut phc,
                );
            }
            let (mut all4, mut all6): (Vec<Value>, Vec<Value>) = (vec![], vec![]);
            for l in sec("ipaddr") {
                let t: Vec<&str> = l.split_whitespace().collect();
                if t.len() < 4 {
                    continue;
                }
                let name = t[1]
                    .trim_end_matches(':')
                    .split('@')
                    .next()
                    .unwrap_or("")
                    .to_string();
                let fam = t[2];
                let (addr, prefix) = t[3].split_once('/').unwrap_or((t[3], "0"));
                let prefix: u32 = prefix.parse().unwrap_or(0);
                let Some(m) = ifs.get_mut(&name) else {
                    continue;
                };
                if fam == "inet" {
                    let mask = if prefix == 0 {
                        0u32
                    } else {
                        u32::MAX << (32 - prefix)
                    };
                    let ip: std::net::Ipv4Addr =
                        addr.parse().unwrap_or(std::net::Ipv4Addr::UNSPECIFIED);
                    let net = u32::from(ip) & mask;
                    let bc = net | !mask;
                    let brd = t
                        .iter()
                        .position(|x| *x == "brd")
                        .and_then(|i| t.get(i + 1))
                        .map(|s| s.to_string())
                        .unwrap_or_default();
                    let nm = std::net::Ipv4Addr::from(mask).to_string();
                    if !addr.starts_with("127.") {
                        all4.push(addr.into());
                    }
                    if !m.contains_key("ipv4") {
                        m.insert(
                            "ipv4".into(),
                            json!({
                                "address": addr, "broadcast": brd,
                                "netmask": nm, "network": std::net::Ipv4Addr::from(net).to_string(),
                                "prefix": prefix.to_string(),
                            }),
                        );
                    } else {
                        m.entry("ipv4_secondaries")
                            .or_insert_with(|| json!([]))
                            .as_array_mut()
                            .unwrap()
                            .push(json!({
                                "address": addr, "broadcast": std::net::Ipv4Addr::from(bc).to_string(),
                                "netmask": nm, "network": std::net::Ipv4Addr::from(net).to_string(),
                                "prefix": prefix.to_string(),
                            }));
                    }
                } else if fam == "inet6" {
                    if addr != "::1" {
                        all6.push(addr.into());
                    }
                    let scope = t
                        .iter()
                        .position(|x| *x == "scope")
                        .and_then(|i| t.get(i + 1))
                        .copied()
                        .unwrap_or("global");
                    m.entry("ipv6")
                        .or_insert_with(|| json!([]))
                        .as_array_mut()
                        .unwrap()
                        .push(
                            json!({"address": addr, "prefix": prefix.to_string(), "scope": scope}),
                        );
                }
            }
            let names_ordered: Vec<String> = {
                let mut out: Vec<String> = vec![];
                // real iterates glob('/sys/class/net/*'): match its readdir order
                for n in sec("netdevorder") {
                    let n = n.trim().to_string();
                    if n.is_empty() || out.contains(&n) || !ifs.contains_key(&n) {
                        continue;
                    }
                    out.push(n);
                }
                for (_, n) in order {
                    if !out.contains(&n) && ifs.contains_key(&n) {
                        out.push(n);
                    }
                }
                out
            };
            put(
                "interfaces",
                Value::Array(names_ordered.iter().cloned().map(Value::from).collect()),
            );
            {
                let route_ips = |s: Vec<String>| -> Vec<Value> {
                    let mut out: Vec<Value> = vec![];
                    for l in &s {
                        let mut it = l.split_whitespace();
                        if it.next() != Some("local") {
                            continue;
                        }
                        if let Some(a) = it.next() {
                            let v = Value::from(a);
                            if !out.contains(&v) {
                                out.push(v);
                            }
                        }
                    }
                    out
                };
                put(
                    "locally_reachable_ips",
                    json!({"ipv4": route_ips(sec("localroutes4")), "ipv6": route_ips(sec("localroutes6"))}),
                );
            }
            put("all_ipv4_addresses", Value::Array(all4));
            put("all_ipv6_addresses", Value::Array(all6));
            // default interface details
            for (key, route) in [
                ("default_ipv4", first("ip")),
                ("default_ipv6", first("ip6")),
            ] {
                let dev = route
                    .split(" dev ")
                    .nth(1)
                    .and_then(|r| r.split_whitespace().next())
                    .unwrap_or("");
                if dev.is_empty() {
                    put(key, json!({}));
                    continue;
                }
                let gw = route
                    .split(" via ")
                    .nth(1)
                    .and_then(|r| r.split_whitespace().next())
                    .unwrap_or("");
                let fam_key = if key == "default_ipv4" {
                    "ipv4"
                } else {
                    "ipv6"
                };
                if let Some(m) = ifs.get(dev) {
                    let mut d = Map::new();
                    d.insert("interface".into(), dev.into());
                    d.insert("gateway".into(), gw.into());
                    for k in ["macaddress", "mtu", "type"] {
                        if let Some(v) = m.get(k) {
                            d.insert(k.into(), v.clone());
                        }
                    }
                    if key == "default_ipv4" {
                        d.insert("alias".into(), dev.into());
                    }
                    if let Some(Value::Object(a4)) = m.get(fam_key) {
                        for (k, v) in a4 {
                            d.insert(k.clone(), v.clone());
                        }
                    } else if let Some(Value::Array(a6)) = m.get(fam_key)
                        && let Some(Value::Object(f)) = a6.first()
                    {
                        for (k, v) in f {
                            d.insert(k.clone(), v.clone());
                        }
                    }
                    put(key, Value::Object(d));
                }
            }
            for n in names_ordered {
                if let Some(m) = ifs.get(&n) {
                    let key = n.replace(['-', '.', ':'], "_");
                    put(&key, Value::Object(m.clone()));
                }
            }
        }
    }
    // local facts
    let mut local = Map::new();
    if let Some(dir) = st(a, "fact_path") {
        let o = ctx.conn.exec(&format!(
            "for f in {d}/*.fact; do [ -f \"$f\" ] || continue; printf '@@%s\\n' \"$(basename \"$f\" .fact)\"; if [ -x \"$f\" ]; then \"$f\"; else cat \"$f\"; fi; done 2>/dev/null",
            d = q(&dir)
        ))?;
        for (name, lines) in sections(&o.stdout) {
            let text = lines.join("\n");
            let v = serde_json::from_str::<Value>(&text).unwrap_or_else(|_| {
                // INI facts: sections of key=value
                let mut root = Map::new();
                let mut cur: Option<String> = None;
                for l in &lines {
                    let t = l.trim();
                    if t.starts_with('[') && t.ends_with(']') {
                        cur = Some(t[1..t.len() - 1].to_string());
                        root.insert(cur.clone().unwrap(), json!({}));
                    } else if let Some((k, v)) = t.split_once('=')
                        && let Some(c) = &cur
                        && let Some(Value::Object(m)) = root.get_mut(c)
                    {
                        m.insert(k.trim().to_lowercase(), v.trim().into());
                    }
                }
                Value::Object(root)
            });
            local.insert(name, v);
        }
    }
    // the `put` closure prepends `ansible_`; the local-facts key must not already
    // carry it (real's key is `ansible_local`, not `ansible_ansible_local`)
    put("local", Value::Object(local));
    // gather_subset / filter
    let subsets: Vec<String> = match a.get("gather_subset") {
        Some(Value::Array(v)) => v
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect(),
        Some(Value::String(s)) => s.split(',').map(|x| x.trim().to_string()).collect(),
        _ => vec!["all".into()],
    };
    let wanted = |sub: &str| -> bool {
        let mut on: std::collections::BTreeSet<&str> = ["min"].into_iter().collect();
        let mut seen_all = false;
        for s in &subsets {
            match s.as_str() {
                "all" => {
                    seen_all = true;
                    on.extend(["hardware", "network", "virtual", "extra", "loadavg"]);
                }
                "!all" => {
                    on = ["min"].into_iter().collect();
                    seen_all = true;
                }
                "min" => {}
                x if x.starts_with('!') => {
                    on.remove(&x[1..]);
                }
                x => {
                    on.insert(match x {
                        "hardware" => "hardware",
                        "network" => "network",
                        "virtual" => "virtual",
                        "extra" => "extra",
                        "loadavg" => "loadavg",
                        _ => "min",
                    });
                }
            }
        }
        let _ = seen_all;
        on.contains(sub)
    };
    let mut out = Map::new();
    let iface_keys: Vec<String> = f
        .get("interfaces")
        .and_then(|v| v.as_array())
        .map(|l| {
            l.iter()
                .filter_map(|x| x.as_str().map(|n| n.replace(['-', '.', ':'], "_")))
                .collect()
        })
        .unwrap_or_default();
    for (k, v) in f {
        let sub = if iface_keys.contains(&k) {
            "network"
        } else {
            subset_of(&k)
        };
        if wanted(sub) {
            out.insert(format!("ansible_{k}"), v);
        }
    }
    if let Some(filter) = st(a, "filter").or_else(|| {
        let l = list(a, "filter");
        (!l.is_empty()).then(|| l.join(","))
    }) {
        let pats: Vec<regex::Regex> = filter
            .split(',')
            .filter_map(|p| {
                regex::Regex::new(&format!(
                    "^{}$",
                    regex::escape(p).replace("\\*", ".*").replace("\\?", ".")
                ))
                .ok()
            })
            .collect();
        out.retain(|k, _| pats.iter().any(|r| r.is_match(k)));
    }
    let mut facts = out;
    // only the implicit play-level gathering marks the facts as gathered
    if a.contains_key("_ansible_gathering") {
        facts.insert("_ansible_facts_gathered".into(), true.into());
    }
    facts.insert("gather_subset".into(), json!(subsets));
    facts.insert("module_setup".into(), true.into());
    let mut r = res(false);
    r.insert("ansible_facts".into(), Value::Object(facts));
    Ok(r)
}

fn distro_name(n: &str) -> String {
    n.split_whitespace().next().unwrap_or("").to_string()
}

fn csv_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(|x| x.trim())
        .filter(|x| !x.is_empty())
        .map(String::from)
        .collect()
}

fn parse_dist_files(lines: &[String]) -> std::collections::HashMap<String, String> {
    let mut m = std::collections::HashMap::new();
    let mut cur: Option<String> = None;
    let mut buf = String::new();
    for l in lines {
        if let Some(p) = l.strip_prefix("FILE|") {
            cur = Some(p.to_string());
            buf.clear();
        } else if l.starts_with("ENDFILE|") {
            if let Some(p) = cur.take() {
                m.insert(p, buf.clone());
            }
        } else if cur.is_some() {
            if !buf.is_empty() {
                buf.push('\n');
            }
            buf.push_str(l);
        }
    }
    m
}

fn parse_meminfo(lines: &[String]) -> std::collections::HashMap<String, i64> {
    lines
        .iter()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            Some((
                k.trim().to_string(),
                v.split_whitespace().next()?.parse::<i64>().ok()?,
            ))
        })
        .collect()
}

/// python's round() for positive ints (banker's rounding not needed for core counts)
fn round_div(a: i64, b: i64) -> i64 {
    if b == 0 {
        return 0;
    }
    ((a as f64) / (b as f64)).round() as i64
}

fn human_size(bytes: u64) -> String {
    let units = ["Bytes", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{v:.2} {}", units[i])
}

/// ansible's `get_options`: the comma-separated list inside `<...>`.
fn bsd_get_options(s: &str) -> Vec<Value> {
    match s.find('<') {
        Some(i) => {
            let start = i + 1;
            match s.rfind('>') {
                Some(end) if end > start + 1 => s[start..end].split(',').map(Value::from).collect(),
                _ => vec![],
            }
        }
        None => vec![],
    }
}

/// socket.inet_ntoa(struct.pack('!L', n)) — dotted quad in network byte order.
fn inet_ntoa(n: u32) -> String {
    let b = n.to_be_bytes();
    format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
}

/// (interfaces keyed by device name, all_ipv4 list, all_ipv6 list)
type BsdIfconfig = (
    std::collections::BTreeMap<String, Map<String, Value>>,
    Vec<Value>,
    Vec<Value>,
);

/// Parse `ifconfig -a` output the way ansible's GenericBsdIfconfigNetwork does
/// (network/generic_bsd.py): per-interface dicts keyed by device name, plus the
/// all_ipv4/all_ipv6 address lists in ifconfig output order. Returns the
/// interfaces in a BTreeMap so `interfaces` comes out name-sorted like real's.
fn parse_bsd_ifconfig(lines: &[String], darwin: bool) -> BsdIfconfig {
    let mut ifs: std::collections::BTreeMap<String, Map<String, Value>> = Default::default();
    let (mut all4, mut all6): (Vec<Value>, Vec<Value>) = (vec![], vec![]);
    let mut current: Option<String> = None;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.is_empty() {
            continue;
        }
        if words[0] == "pass" {
            continue;
        }
        // interface header: "en0: flags=8863<UP,...> mtu 1500"
        if !line.starts_with(char::is_whitespace) && words.len() > 3 {
            let device = words[0].strip_suffix(':').unwrap_or(words[0]).to_string();
            let flags = bsd_get_options(words[1]);
            let mut m = Map::new();
            m.insert("device".into(), device.clone().into());
            m.insert("ipv4".into(), json!([]));
            m.insert("ipv6".into(), json!([]));
            let loopback = flags.iter().any(|v| v.as_str() == Some("LOOPBACK"));
            m.insert(
                "type".into(),
                if loopback { "loopback" } else { "unknown" }.into(),
            );
            m.insert("flags".into(), Value::Array(flags));
            m.insert("macaddress".into(), "unknown".into());
            if words.len() >= 5 {
                // newer FreeBSD shape: metric + mtu
                m.insert("metric".into(), words[3].into());
                m.insert("mtu".into(), words.get(5).copied().unwrap_or("").into());
            } else {
                m.insert("mtu".into(), words.get(3).copied().unwrap_or("").into());
            }
            ifs.insert(device.clone(), m);
            current = Some(device);
            continue;
        }
        let Some(name) = current.clone() else {
            continue;
        };
        let Some(m) = ifs.get_mut(&name) else {
            continue;
        };
        if words[0].starts_with("options=") {
            m.insert("options".into(), Value::Array(bsd_get_options(words[0])));
        } else if words[0] == "nd6" && words.len() > 1 {
            m.insert("options".into(), Value::Array(bsd_get_options(words[1])));
        } else if words[0] == "ether" && words.len() > 1 {
            m.insert("macaddress".into(), words[1].into());
            m.insert("type".into(), "ether".into());
        } else if words[0] == "media:" {
            if darwin {
                // Darwin's parse_media_line override: media is always 'Unknown'
                m.insert("media".into(), "Unknown".into());
                if words.len() > 1 {
                    m.insert("media_select".into(), words[1].into());
                }
                if words.len() > 2 {
                    if words[1] == "<unknown" && words[2] == "type>" {
                        m.insert("media_select".into(), "Unknown".into());
                        m.insert("media_type".into(), "unknown type".into());
                    } else {
                        // python words[2][1:-1]
                        let chars: Vec<char> = words[2].chars().collect();
                        let sliced: String = if chars.len() >= 2 {
                            chars[1..chars.len() - 1].iter().collect()
                        } else {
                            String::new()
                        };
                        m.insert("media_type".into(), sliced.into());
                    }
                }
                if words.len() > 3 {
                    m.insert(
                        "media_options".into(),
                        Value::Array(bsd_get_options(words[3])),
                    );
                }
            } else {
                // GenericBsdIfconfigNetwork.parse_media_line (e.g. FreeBSD)
                m.insert("media".into(), words.get(1).copied().unwrap_or("").into());
                if words.len() > 2 {
                    m.insert("media_select".into(), words[2].into());
                }
                if words.len() > 3 {
                    m.insert("media_type".into(), words[3].trim_start_matches('(').into());
                }
                if words.len() > 4 {
                    m.insert(
                        "media_options".into(),
                        Value::Array(bsd_get_options(words[4])),
                    );
                }
            }
        } else if words[0] == "status:" && words.len() > 1 {
            m.insert("status".into(), words[1].into());
        } else if words[0] == "lladdr" && words.len() > 1 {
            m.insert("lladdr".into(), words[1].into());
        } else if words[0] == "inet" {
            bsd_parse_inet_line(&words, m, &mut all4);
        } else if words[0] == "inet6" {
            bsd_parse_inet6_line(&words, m, &mut all6);
        } else if words[0] == "tunnel" {
            m.insert("type".into(), "tunnel".into());
        }
    }
    // detect_type_media: an ether-ish media line forces type=ether
    for m in ifs.values_mut() {
        if let Some(media) = m.get("media").and_then(|v| v.as_str())
            && media.to_lowercase().contains("ether")
        {
            m.insert("type".into(), "ether".into());
        }
    }
    (ifs, all4, all6)
}

/// GenericBsdIfconfigNetwork.parse_inet_line: one `inet` line -> address dict.
fn bsd_parse_inet_line(words: &[&str], m: &mut Map<String, Value>, all4: &mut Vec<Value>) {
    let mut words: Vec<String> = words.iter().map(|s| s.to_string()).collect();
    if words.len() > 1 && words[1] == "alias" {
        words.remove(1);
    }
    if words.len() < 2 {
        return;
    }
    let parse_v4 = |s: &str| -> u32 { s.parse::<std::net::Ipv4Addr>().map(u32::from).unwrap_or(0) };
    let mut address = Map::new();
    address.insert("address".into(), words[1].clone().into());
    let (addr_bin, mask_bin) = if let Some((ip, cidr)) = words[1].split_once('/') {
        // cidr-style address (NetBSD ifconfig -e)
        let n: u64 = cidr.parse().unwrap_or(0);
        address.insert("address".into(), ip.into());
        let mask = ((1u64 << 32) - (1u64 << 32 >> n)) as u32;
        address.insert("netmask".into(), inet_ntoa(mask).into());
        if words.len() > 5 {
            address.insert("broadcast".into(), words[3].clone().into());
        }
        (parse_v4(ip), mask)
    } else {
        // find the netmask by looking for the token, not by column position
        let idx = words
            .iter()
            .position(|w| w == "netmask")
            .map(|i| i + 1)
            .unwrap_or(3);
        let tok = words.get(idx).map(|s| s.as_str()).unwrap_or("");
        // python: re.match('([0-9a-f]){8}$', tok) -> '0x' + tok
        let nm = if tok.len() == 8
            && tok
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        {
            format!("0x{}", tok)
        } else {
            tok.to_string()
        };
        let mask = match nm.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16).unwrap_or(0),
            None => parse_v4(tok),
        };
        address.insert("netmask".into(), inet_ntoa(mask).into());
        (parse_v4(&words[1]), mask)
    };
    address.insert("network".into(), inet_ntoa(addr_bin & mask_bin).into());
    match words.iter().position(|w| w == "broadcast") {
        Some(i) if words.len() > i + 1 => {
            address.insert("broadcast".into(), words[i + 1].clone().into());
        }
        _ => {
            address.insert("broadcast".into(), inet_ntoa(addr_bin | !mask_bin).into());
        }
    }
    if !words[1].starts_with("127.") {
        all4.push(words[1].clone().into());
    }
    m.entry("ipv4")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .unwrap()
        .push(Value::Object(address));
}

/// GenericBsdIfconfigNetwork.parse_inet6_line: one `inet6` line -> address dict.
fn bsd_parse_inet6_line(words: &[&str], m: &mut Map<String, Value>, all6: &mut Vec<Value>) {
    if words.len() < 2 {
        return;
    }
    let mut address = Map::new();
    address.insert("address".into(), words[1].into());
    if let Some((ip, cidr)) = words[1].split_once('/') {
        address.insert("address".into(), ip.into());
        address.insert("prefix".into(), cidr.into());
        if words.len() > 5 {
            address.insert("scope".into(), words[5].into());
        }
    } else {
        if words.len() >= 4 && words[2] == "prefixlen" {
            address.insert("prefix".into(), words[3].into());
        }
        if words.len() >= 6 && words[4] == "scopeid" {
            address.insert("scope".into(), words[5].into());
        }
    }
    if !matches!(
        address["address"].as_str(),
        Some("::1") | Some("::1/128") | Some("fe80::1%lo0")
    ) {
        all6.push(address["address"].clone());
    }
    m.entry("ipv6")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .unwrap()
        .push(Value::Object(address));
}

/// GenericBsdIfconfigNetwork.get_default_interfaces: parse `route -n get default`
/// output lines of the form `key: value`.
fn parse_route_defaults(lines: &[String]) -> Map<String, Value> {
    let mut m = Map::new();
    for line in lines {
        let words: Vec<&str> = line.trim().split(": ").collect();
        if words.len() > 1 {
            match words[0] {
                "interface" => {
                    m.insert("interface".into(), words[1].into());
                }
                "gateway" => {
                    m.insert("gateway".into(), words[1].into());
                }
                "if address" | "local addr" => {
                    m.insert("address".into(), words[1].into());
                }
                _ => {}
            }
        }
    }
    m
}

/// GenericBsdIfconfigNetwork.merge_default_interface: copy the default-route
/// interface's fields (minus its address lists) plus the matching address entry
/// into the defaults dict.
fn merge_default_interface(
    defaults: &mut Map<String, Value>,
    ifs: &std::collections::BTreeMap<String, Map<String, Value>>,
    ip_type: &str,
) {
    let Some(ifname) = defaults
        .get("interface")
        .and_then(|v| v.as_str())
        .map(String::from)
    else {
        return;
    };
    let Some(ifinfo) = ifs.get(&ifname) else {
        return;
    };
    for (k, v) in ifinfo {
        if k != "ipv4" && k != "ipv6" {
            defaults.insert(k.clone(), v.clone());
        }
    }
    let arr = ifinfo
        .get(ip_type)
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut ipinfo: Vec<Value> = match defaults.get("address").and_then(|v| v.as_str()) {
        Some(a) => arr
            .iter()
            .filter(|x| x.get("address").and_then(|v| v.as_str()) == Some(a))
            .cloned()
            .collect(),
        None => vec![],
    };
    if ipinfo.is_empty() {
        ipinfo = arr;
    }
    if let Some(first) = ipinfo.first()
        && let Some(obj) = first.as_object()
    {
        for (k, v) in obj {
            defaults.insert(k.clone(), v.clone());
        }
    }
}

#[cfg(test)]
mod platform_tests {
    use super::unsupported_bsd;

    #[test]
    fn bsd_platform_gate_is_explicit() {
        assert!(unsupported_bsd("OpenBSD"));
        assert!(unsupported_bsd("NetBSD"));
        assert!(!unsupported_bsd("FreeBSD"));
        assert!(!unsupported_bsd("Linux"));
        assert!(!unsupported_bsd("Darwin"));
    }
}
