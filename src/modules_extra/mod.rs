//! Additional built-in modules (system, packaging, config-file helpers).
use crate::modules::{
    Args, Ctx, Res, apply_attrs, attrs as _attrs, bo, dir_of, fail, list, put_content, read_text,
    res, st, write_text,
};
use crate::template::shell_quote as q;
use anyhow::{Result, anyhow};
use serde_json::{Value, json};

pub fn run(module: &str, a: &Args, ctx: &Ctx) -> Result<Res> {
    let _ = _attrs;
    match module {
        "ini_file" => ini_file(a, ctx),
        "sysctl" => sysctl(a, ctx),
        "known_hosts" => known_hosts(a, ctx),
        "reboot" => reboot(a, ctx),
        "shutdown" => shutdown(a, ctx),
        "set_stats" => {
            let mut r = res(false);
            r.insert(
                "ansible_stats".into(),
                json!({
                    "data": a.get("data").cloned().unwrap_or_else(|| json!({})),
                    "per_host": a.get("per_host").and_then(crate::playbook::loose_bool).unwrap_or(false),
                    "aggregate": a.get("aggregate").and_then(crate::playbook::loose_bool).unwrap_or(true),
                }),
            );
            Ok(r)
        }
        "assemble" => assemble(a, ctx),
        "archive" => archive(a, ctx),
        "npm" => npm(a, ctx),
        "gem" => gem(a, ctx),
        "debconf" => debconf(a, ctx),
        "ufw" => ufw(a, ctx),
        "yum_repository" => yum_repository(a, ctx),
        "alternatives" => alternatives(a, ctx),
        "mount" => mount(a, ctx),
        "snap" => snap(a, ctx),
        "firewalld" => firewalld(a, ctx),
        "rpm_key" => rpm_key(a, ctx),
        "modprobe" => modprobe(a, ctx),
        "selinux" => selinux(a, ctx),
        "git_config" => git_config(a, ctx),
        "crypttab" => crypttab(a, ctx),
        "pids" => pids(a, ctx),
        "usb_facts" => usb_facts(a, ctx),
        "rhel_facts" => rhel_facts(a, ctx),
        "launchd" => launchd(a, ctx),
        "sysupgrade" => sysupgrade(a, ctx),
        "opkg" => opkg(a, ctx),
        "slackpkg" => slackpkg(a, ctx),
        "xbps" => xbps(a, ctx),
        "zfs" => zfs(a, ctx),
        "zpool" => zpool(a, ctx),
        "portage" => portage(a, ctx),
        "xml" => xml(a, ctx),
        "k8s" => k8s(a, ctx),
        "k8s_info" => k8s_info(a, ctx),
        "k8s_scale" => k8s_scale(a, ctx),
        other => Err(anyhow!("unsupported module '{other}'")),
    }
}

fn run_sh(ctx: &Ctx, cmd: &str) -> Result<crate::conn::Output> {
    ctx.conn.exec(cmd)
}

fn ok_or_fail(o: crate::conn::Output, what: &str) -> Option<Res> {
    if o.rc != 0 {
        Some(fail(format!(
            "{what} failed: {}{}",
            o.stdout.trim(),
            o.stderr.trim()
        )))
    } else {
        None
    }
}

mod archive;
mod crypttab;
mod ini;
mod k8s;
mod langpkg;
mod pids;
mod pkgmgr;
mod portage;
mod sysmisc;
mod system;
mod xml;
mod zfs;
mod zpool;

#[allow(unused_imports)]
use archive::*;
#[allow(unused_imports)]
use crypttab::*;
#[allow(unused_imports)]
use ini::*;
use k8s::*;
#[allow(unused_imports)]
use langpkg::*;
#[allow(unused_imports)]
use pids::*;
use pkgmgr::*;
use portage::*;
#[allow(unused_imports)]
use sysmisc::*;
#[allow(unused_imports)]
pub(crate) use system::*;
use xml::*;
use zfs::*;
use zpool::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_adds_section_and_option() {
        let out = ini_set("[a]\nx = 1\n", "b", Some("y"), Some("2"), false, false);
        assert_eq!(out, "[a]\nx = 1\n[b]\ny = 2\n");
    }

    #[test]
    fn ini_replaces_and_removes() {
        let t = "[a]\nx = 1\ny = 2\n[b]\nx = 9\n";
        assert_eq!(
            ini_set(t, "a", Some("x"), Some("5"), false, false),
            "[a]\nx = 5\ny = 2\n[b]\nx = 9\n"
        );
        assert_eq!(
            ini_set(t, "a", Some("y"), None, true, false),
            "[a]\nx = 1\n[b]\nx = 9\n"
        );
        assert_eq!(ini_set(t, "a", None, None, true, false), "[b]\nx = 9\n");
    }

    #[test]
    fn ini_appends_inside_existing_section() {
        let out = ini_set(
            "[a]\nx = 1\n\n[b]\nq = 1\n",
            "a",
            Some("z"),
            Some("3"),
            false,
            true,
        );
        assert_eq!(out, "[a]\nx = 1\nz=3\n\n[b]\nq = 1\n");
    }
}
