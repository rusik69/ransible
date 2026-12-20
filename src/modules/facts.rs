//! Built-in module: setup (fact gathering), modelled on ansible.builtin.setup.
#![allow(unused_imports)]
use super::*;

/// Shell that prints `@@name` section headers followed by raw text, parsed by `setup`.
const GATHER: &str = r#"
sec() { printf '@@%s\n' "$1"; }
sec uname; echo "$(uname -s)|$(uname -r)|$(uname -m)|$(uname -v)|$(uname -n)"
sec hostname; hostname -s 2>/dev/null || hostname
sec fqdn; hostname -f 2>/dev/null || hostname
sec id; id -un; id -u; id -g; id -gn; id -ru; id -rg; echo "$HOME"; echo "$SHELL"; getent passwd "$(id -un)" | cut -d: -f5 | cut -d, -f1
sec osrelease; cat /etc/os-release 2>/dev/null
sec lsbrelease; lsb_release -a 2>/dev/null; echo ---; cat /etc/lsb-release 2>/dev/null
sec machineid_dbus; cat /var/lib/dbus/machine-id 2>/dev/null
sec machineid_etc; cat /etc/machine-id 2>/dev/null
sec cmdline; cat /proc/cmdline 2>/dev/null
sec meminfo; cat /proc/meminfo 2>/dev/null
sec getloadavg; python3 -c '
import os
try:
    print("\n".join(str(x) for x in os.getloadavg()))
except OSError:
    pass
' 2>/dev/null
sec uptime; cut -d' ' -f1 /proc/uptime 2>/dev/null
sec cpuinfo; cat /proc/cpuinfo 2>/dev/null
sec nproc; nproc 2>/dev/null
sec dmi; for f in bios_date bios_vendor bios_version board_asset_tag board_name board_serial board_vendor board_version chassis_asset_tag chassis_serial chassis_type chassis_vendor chassis_version product_name product_serial product_uuid product_version sys_vendor; do printf '%s=%s\n' $f "$(cat /sys/devices/virtual/dmi/id/$f 2>/dev/null)"; done
sec resolv; cat /etc/resolv.conf 2>/dev/null
sec env; env
sec fips; cat /proc/sys/crypto/fips_enabled 2>/dev/null
sec hostnqn; cat /etc/nvme/hostnqn 2>/dev/null
sec iqn; grep -h '^InitiatorName=' /etc/iscsi/initiatorname.iscsi 2>/dev/null
sec chroot; if [ "$(stat -c %d:%i / 2>/dev/null)" = "$(stat -c %d:%i /proc/1/root/. 2>/dev/null)" ]; then echo false; else echo true; fi
sec apparmor; [ -d /sys/kernel/security/apparmor ] && echo enabled || echo disabled
sec selinux; python3 -c '
import ctypes
try:
    lib = ctypes.CDLL("libselinux.so.1", use_errno=True)
    missing = [n for n in ("is_selinux_enabled", "is_selinux_mls_enabled", "lgetfilecon_raw", "matchpathcon", "security_policyvers", "selinux_getenforcemode", "security_getenforce", "lsetfilecon", "selinux_getpolicytype") if not hasattr(lib, n)]
    if missing:
        raise ImportError(missing)
except Exception:
    print("lib=0")
else:
    print("lib=1")
    def probe(name, fmt):
        try:
            print(fmt % getattr(lib, name)())
        except (AttributeError, OSError):
            print(name + "=err")
    probe("is_selinux_enabled", "enabled=%d")
    probe("security_policyvers", "policyvers=%d")
    probe("security_getenforce", "enforce=%d")
    try:
        mode = ctypes.c_int()
        rc = lib.selinux_getenforcemode(ctypes.byref(mode))
        print("configmode_rc=%d configmode=%d" % (rc, mode.value))
    except (AttributeError, OSError):
        print("configmode=err")
    try:
        con = ctypes.c_char_p()
        rc = lib.selinux_getpolicytype(ctypes.byref(con))
        print("policytype_rc=%d policytype=%s" % (rc, con.value.decode() if con.value else ""))
        lib.freecon(con)
    except (AttributeError, OSError):
        print("policytype=err")
' 2>/dev/null
sec date; date '+%Y|%m|%d|%H|%M|%S|%s|%Z|%z|%A|%u|%V|%j|%y'; date -u '+%Y%m%dT%H%M%SZ|%Y-%m-%dT%H:%M:%SZ'
sec capsh; command -v capsh >/dev/null 2>&1 && capsh --print 2>/dev/null
sec virt; systemd-detect-virt 2>/dev/null; systemd-detect-virt --container 2>/dev/null; systemd-detect-virt --vm 2>/dev/null; [ -f /.dockerenv ] && echo dockerenv; [ -f /run/.containerenv ] && echo containerenv; grep -qa 'container=' /proc/1/environ 2>/dev/null && tr '\0' '\n' </proc/1/environ | sed -n 's/^container=//p'
sec pkgmgr; for m in apt-get dnf yum zypper apk pacman brew pkg; do command -v $m >/dev/null 2>&1 && { echo $m; break; }; done
sec svcmgr; if [ -d /run/systemd/system ]; then echo systemd; elif [ -f /sbin/openrc ]; then echo openrc; else cat /proc/1/comm 2>/dev/null; fi
sec python; PY=$(command -v python3 || command -v python); [ -n "$PY" ] && $PY -c 'import sys,ssl;print(sys.executable);print("%d.%d.%d.%s.%d"%(sys.version_info[0],sys.version_info[1],sys.version_info[2],sys.version_info[3],sys.version_info[4]));print(sys.implementation.name);print(hasattr(ssl,"SSLContext"))' 2>/dev/null
sec systemd; systemctl --version 2>/dev/null | head -2
sec sshkeys; for t in ecdsa ed25519 rsa; do f=/etc/ssh/ssh_host_${t}_key.pub; [ -r $f ] && { printf '%s ' $t; cat $f; }; done
sec blocks; for d in /sys/block/*; do n=$(basename $d); printf '%s|%s|%s|%s|%s|%s|%s\n' "$n" "$(cat $d/size 2>/dev/null)" "$(cat $d/queue/rotational 2>/dev/null)" "$(cat $d/removable 2>/dev/null)" "$(cat $d/queue/hw_sector_size 2>/dev/null)" "$(cat $d/device/model 2>/dev/null)" "$(cat $d/device/vendor 2>/dev/null)"; for p in $d/$n*; do [ -d $p ] && printf '  %s|%s|%s\n' "$(basename $p)" "$(cat $p/size 2>/dev/null)" "$(cat $p/start 2>/dev/null)"; done; done
sec mounts; awk '$3 ~ /^(ext[234]|xfs|btrfs|vfat|zfs|nfs4?|f2fs|ntfs3?|reiserfs|jfs)$/ {print $1"|"$2"|"$3"|"$4}' /proc/mounts 2>/dev/null
sec ip; ip -4 route get 1.1.1.1 2>/dev/null | head -1
sec ip6; ip -6 route get 2606:4700:4700::1111 2>/dev/null | head -1
sec ipaddr; command -v ip >/dev/null 2>&1 && ip -o addr show 2>/dev/null
sec iplink; command -v ip >/dev/null 2>&1 && ip -o link show 2>/dev/null
sec netspeed; for n in /sys/class/net/*; do printf '%s=%s\n' "$(basename $n)" "$(cat $n/speed 2>/dev/null)"; done
sec localroutes4; command -v ip >/dev/null 2>&1 && ip -4 route show table local type local 2>/dev/null
sec localroutes6; command -v ip >/dev/null 2>&1 && ip -6 route show table local type local 2>/dev/null
sec lvm; command -v vgs >/dev/null 2>&1 && echo present
sec timezone; date +%Z
if [ "$(uname)" = Darwin ]; then
  sec ifconfig; ifconfig -a 2>/dev/null
  sec route4; route -n get default 2>/dev/null
  sec route6; route -n get -inet6 default 2>/dev/null
  sec darwinsysctl; for k in hw.model kern.osversion kern.osrevision hw.memsize hw.pagesize hw.ncpu hw.physicalcpu hw.logicalcpu machdep.cpu.brand_string machdep.cpu.core_count kern.boottime; do printf '%s=%s\n' "$k" "$(sysctl -n "$k" 2>/dev/null)"; done
  sec vmstat; vm_stat 2>/dev/null
  sec swvers; sw_vers -productVersion 2>/dev/null
  sec usergecos; dscacheutil -q user -a name "$(id -un)" 2>/dev/null | sed -n 's/^gecos: //p' | head -1
  sec sysprof; sysctl -n machdep.cpu.brand_string >/dev/null 2>&1 || /usr/sbin/system_profiler SPHardwareDataType 2>/dev/null
fi
"#;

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

pub(super) fn setup(a: &Args, ctx: &Ctx) -> Result<Res> {
    let o = ctx.conn.exec(GATHER)?;
    if o.rc != 0 && o.stdout.is_empty() {
        return Ok(fail(format!("fact gathering failed: {}", o.stderr.trim())));
    }
    let s = sections(&o.stdout);
    let sec = |n: &str| s.get(n).cloned().unwrap_or_default();
    let first = |n: &str| sec(n).into_iter().next().unwrap_or_default();
    let un: Vec<String> = first("uname").split('|').map(String::from).collect();
    let ug = |i: usize| un.get(i).cloned().unwrap_or_default();
    let system = ug(0);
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
    let ver = osv("VERSION_ID");
    let distro = match osv("NAME").as_str() {
        "Red Hat Enterprise Linux" => "RedHat".to_string(),
        "CentOS Linux" | "CentOS Stream" => "CentOS".to_string(),
        "Rocky Linux" => "Rocky".to_string(),
        "Amazon Linux" => "Amazon".to_string(),
        d => d.split_whitespace().next().unwrap_or("").to_string(),
    };
    let codename = {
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
                // the distro library real ansible consults parses it from there
                // (distro.codename() -> _os_release VERSION). Match that.
                let v = osv("VERSION");
                match v.rsplit_once(" (") {
                    Some((_, rest)) => rest.trim_end_matches(')').trim().to_string(),
                    None => String::new(),
                }
            }
        }
    };
    let host = first("hostname");
    let fqdn = first("fqdn");
    // macOS facts follow ansible's Darwin collectors (hardware/darwin.py,
    // network/darwin.py): different key set and value shapes than Linux.
    let darwin = system == "Darwin";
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
    put("distribution_release", codename.clone().into());
    if darwin {
        // ansible's DistributionFiles has no os-release on macOS: the Darwin branch
        // hardcodes distribution=MacOSX, version from sw_vers, release = platform.release()
        // (which is `uname -r`, the Darwin kernel version)
        put("distribution", "MacOSX".into());
        let swv = first("swvers");
        put("distribution_version", swv.clone().into());
        put(
            "distribution_major_version",
            swv.split('.').next().unwrap_or("").into(),
        );
        put("distribution_release", ug(1).into());
    } else {
        put("distribution_file_variety", family.into());
        put("distribution_file_parsed", true.into());
        put(
            "distribution_file_path",
            if osr.is_empty() {
                ""
            } else {
                "/etc/os-release"
            }
            .into(),
        );
    }
    put("os_family", family.into());
    // lsb
    {
        let l = sec("lsbrelease");
        let mut lsb = Map::new();
        let get = |k: &str| -> Option<String> {
            l.iter().find_map(|x| {
                x.strip_prefix(&format!("{k}:"))
                    .or_else(|| x.strip_prefix(&format!("{k}=")))
                    .map(|v| v.trim().trim_matches('"').to_string())
            })
        };
        let rel = get("Release")
            .or_else(|| get("DISTRIB_RELEASE"))
            .unwrap_or_default();
        if !rel.is_empty() || !osr.is_empty() {
            let id = get("Distributor ID")
                .or_else(|| get("DISTRIB_ID"))
                .unwrap_or_else(|| distro_name(&osv("NAME")));
            let rel = if rel.is_empty() { ver.clone() } else { rel };
            lsb.insert("id".into(), id.into());
            lsb.insert("release".into(), rel.clone().into());
            lsb.insert(
                "major_release".into(),
                rel.split('.').next().unwrap_or("").into(),
            );
            lsb.insert(
                "codename".into(),
                get("Codename")
                    .or_else(|| get("DISTRIB_CODENAME"))
                    .unwrap_or(codename.clone())
                    .into(),
            );
            lsb.insert(
                "description".into(),
                get("Description")
                    .or_else(|| get("DISTRIB_DESCRIPTION"))
                    .unwrap_or_else(|| osv("PRETTY_NAME"))
                    .into(),
            );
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
    if !darwin {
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
    // real's loadavg collector uses os.getloadavg() on every platform (full
    // double precision — not the 2-decimal /proc/loadavg or sysctl view), so the
    // GATHER script probes it via python on both platforms.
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
            1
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
        put("processor_vcpus", nproc.into());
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
            d("sys_vendor")
                .map(|v| {
                    let mut c = v.chars();
                    c.next()
                        .map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase())
                        .unwrap_or_default()
                })
                .unwrap_or_else(|| "NA".into())
                .into(),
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
            m.insert("options".into(), Value::Array(opts));
        }
        put("dns", Value::Object(m));
    }
    // environment of the connection
    {
        let mut env = Map::new();
        for l in sec("env") {
            if let Some((k, v)) = l.split_once('=')
                && !k.is_empty()
                && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                env.insert(k.to_string(), v.into());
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
        // Mirror real's SelinuxFactCollector exactly: HAVE_SELINUX is the
        // loadability of libselinux.so.1 *and* the presence of its full funcmap
        // (compat/selinux.py raises ImportError otherwise). The GATHER probe
        // calls the same C functions the collector calls and reports each result
        // or `=err` on (AttributeError, OSError), matching the per-key
        // try/except of the collector.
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
                    Some(0) => find("policytype_rc=")
                        .and_then(|rest| rest.split_once("policytype=").map(|(_, t)| t))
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
            let cur = c
                .iter()
                .find_map(|l| l.strip_prefix("Current: "))
                .unwrap_or("");
            let caps: Vec<Value> = cur
                .split('=')
                .next()
                .unwrap_or("")
                .split(',')
                .filter(|x| !x.is_empty())
                .map(Value::from)
                .collect();
            put("system_capabilities", Value::Array(caps));
            put("system_capabilities_enforced", "True".into());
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
    } else {
        let v = sec("virt");
        let kind = v.first().cloned().unwrap_or_default();
        let cont = v.get(1).cloned().unwrap_or_default();
        let (vtype, role, guest) = if !cont.is_empty() && cont != "none" {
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
        put("virtualization_type", vtype.into());
        put("virtualization_role", role.into());
        put(
            "virtualization_tech_guest",
            Value::Array(guest.into_iter().map(Value::from).collect()),
        );
        put("virtualization_tech_host", json!([]));
    }
    put(
        "pkg_mgr",
        match first("pkgmgr").as_str() {
            "apt-get" => "apt".to_string(),
            "brew" => "homebrew".to_string(),
            x => x.to_string(),
        }
        .into(),
    );
    // service_mgr.py maps MacOSX to launchd (macOS is always >= 10.4)
    if darwin {
        put("service_mgr", "launchd".into());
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
    if !darwin {
        put(
            "lvm",
            if sec("lvm").is_empty() {
                Value::from("N/A")
            } else {
                json!({"lvs": {}, "vgs": {}, "pvs": {}})
            },
        );
    }
    // block devices (simplified)
    if !darwin {
        let mut devs = Map::new();
        let mut cur: Option<Dev> = None;
        let flush = |c: Option<Dev>, devs: &mut Map<String, Value>| {
            if let Some((n, mut d, parts)) = c {
                d.insert("partitions".into(), Value::Object(parts));
                devs.insert(n, Value::Object(d));
            }
        };
        for l in sec("blocks") {
            if let Some(p) = l.strip_prefix("  ") {
                let f: Vec<&str> = p.split('|').collect();
                if let Some((_, _, parts)) = &mut cur
                    && f.len() >= 3
                {
                    let sectors = f[1].parse::<u64>().unwrap_or(0);
                    parts.insert(
                        f[0].into(),
                        json!({
                            "sectors": sectors.to_string(), "sectorsize": 512,
                            "size": human_size(sectors * 512),
                            "start": f[2], "holders": [], "uuid": null,
                            "links": {"ids": [], "labels": [], "masters": [], "uuids": []},
                        }),
                    );
                }
                continue;
            }
            flush(cur.take(), &mut devs);
            let f: Vec<&str> = l.split('|').collect();
            if f.len() < 7 {
                continue;
            }
            let sectors = f[1].parse::<u64>().unwrap_or(0);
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
            let mut d = Map::new();
            d.insert("holders".into(), json!([]));
            d.insert("host".into(), "".into());
            d.insert(
                "links".into(),
                json!({"ids": [], "labels": [], "masters": [], "uuids": []}),
            );
            d.insert("model".into(), model);
            d.insert("removable".into(), f[3].into());
            d.insert("rotational".into(), f[2].into());
            d.insert("sas_address".into(), Value::Null);
            d.insert("sas_device_handle".into(), Value::Null);
            d.insert("sectors".into(), sectors.to_string().into());
            d.insert("sectorsize".into(), f[4].into());
            d.insert("size".into(), human_size(sectors * 512).into());
            d.insert("support_discard".into(), "0".into());
            d.insert("vendor".into(), vendor);
            d.insert("virtual".into(), 1.into());
            cur = Some((f[0].to_string(), d, Map::new()));
        }
        flush(cur.take(), &mut devs);
        put("devices", Value::Object(devs));
        put(
            "device_links",
            json!({"ids": {}, "labels": {}, "masters": {}, "paths": {}, "uuids": {}}),
        );
    }
    // mounts
    if !darwin {
        let mut ms = vec![];
        for l in sec("mounts") {
            let f: Vec<&str> = l.split('|').collect();
            if f.len() == 4 {
                ms.push(json!({"mount": f[1], "device": f[0], "fstype": f[2], "options": f[3]}));
            }
        }
        put("mounts", Value::Array(ms));
    }
    // network (only when a default route is known)
    if !darwin {
        let route = first("ip");
        let src = route
            .split(" src ")
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .unwrap_or("");
        let dev = route
            .split(" dev ")
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .unwrap_or("");
        if !src.is_empty() {
            put("default_ipv4", json!({"address": src, "interface": dev}));
        }
    }
    // network interfaces
    if darwin {
        // GenericBsdIfconfigNetwork: parse `ifconfig -a` output plus the default
        // routes from `route -n get [-inet6] default`
        let iflines = sec("ifconfig");
        if !iflines.is_empty() {
            let (ifs, all4, all6) = parse_bsd_ifconfig(&iflines);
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
            for l in &links {
                let mut head = l.splitn(3, ':');
                let (_, name, rest) = (head.next(), head.next(), head.next());
                let (Some(name), Some(rest)) = (name, rest) else {
                    continue;
                };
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
                if let Some(sp) = parse_kv(&sec("netspeed"))
                    .into_iter()
                    .find(|(k, _)| *k == name)
                    .and_then(|(_, v)| v.parse::<i64>().ok())
                    && sp > 0
                {
                    m.insert("speed".into(), sp.into());
                }
                ifs.insert(name, m);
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
                    all4.push(addr.into());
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
                    all6.push(addr.into());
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
            let names: Vec<Value> = ifs.keys().map(|k| Value::from(k.clone())).collect();
            put("interfaces", Value::Array(names));
            {
                let route_ips = |s: Vec<String>| -> Vec<Value> {
                    s.iter()
                        .filter_map(|l| l.split_whitespace().nth(1).map(Value::from))
                        .collect()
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
                let (fam_key, ipkey) = if key == "default_ipv4" {
                    ("ipv4", "ipv4")
                } else {
                    ("ipv6", "ipv6")
                };
                let _ = ipkey;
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
            for (n, m) in ifs {
                let key = n.replace(['-', '.', ':'], "_");
                put(&key, Value::Object(m));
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

/// (name, device attributes, partitions) while parsing the block-device section.
type Dev = (String, Map<String, Value>, Map<String, Value>);

fn distro_name(n: &str) -> String {
    n.split_whitespace().next().unwrap_or("").to_string()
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
fn parse_bsd_ifconfig(lines: &[String]) -> BsdIfconfig {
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
