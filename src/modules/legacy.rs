//! Built-in modules: dpkg_selections, subversion, sysvinit.
#![allow(unused_imports)]
use super::*;

pub(super) fn dpkg_selections(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let sel = st(a, "selection").ok_or_else(|| anyhow!("missing required arguments: selection"))?;
    if !["install", "hold", "deinstall", "purge"].contains(&sel.as_str()) {
        return Ok(fail(format!(
            "value of selection must be one of: install, hold, deinstall, purge, got: {sel}"
        )));
    }
    if ctx.conn.exec("command -v dpkg >/dev/null")?.rc != 0 {
        return Ok(fail("Failed to find required executable \"dpkg\" in paths"));
    }
    let o = ctx
        .conn
        .exec(&format!("dpkg --get-selections {}", q(&name)))?;
    let before = o
        .stdout
        .split_whitespace()
        .nth(1)
        .unwrap_or("not present")
        .to_string();
    let changed = before != sel;
    if changed && !ctx.check {
        let o = ctx.conn.exec(&format!(
            "printf '%s %s\\n' {} {} | dpkg --set-selections",
            q(&name),
            q(&sel)
        ))?;
        if o.rc != 0 {
            return Ok(fail(o.stderr.trim().to_string()));
        }
    }
    let mut r = res(changed);
    r.insert("before".into(), before.into());
    r.insert("after".into(), sel.into());
    Ok(r)
}

pub(super) fn subversion(a: &Args, ctx: &Ctx) -> Result<Res> {
    let repo = st(a, "repo").ok_or_else(|| anyhow!("missing required arguments: repo"))?;
    let dest = st(a, "dest");
    let rev = st(a, "revision").unwrap_or_else(|| "HEAD".into());
    let export = bo(a, "export", false);
    let force = bo(a, "force", false);
    let mut auth = String::new();
    if let Some(u) = st(a, "username") {
        auth += &format!(" --username {}", q(&u));
    }
    if let Some(p) = st(a, "password") {
        auth += &format!(" --password {}", q(&p));
    }
    if !bo(a, "validate_certs", true) {
        auth += " --trust-server-cert";
    }
    let bin = st(a, "executable").unwrap_or_else(|| "svn".into());
    let svn = format!("{} --non-interactive{auth}", q(&bin));
    let Some(dest) = dest else {
        return Ok(fail("missing required arguments: dest"));
    };
    let d = q(&dest);
    let sh = |c: &str| ctx.conn.exec(c);
    if sh(&format!("command -v {}", q(&bin)))?.rc != 0 {
        return Ok(fail(format!(
            "Failed to find required executable \"{bin}\" in paths"
        )));
    }
    let info_rev = |p: &str| -> Result<String> {
        let o = sh(&format!("{svn} info {p} | sed -n 's/^Revision: //p'"))?;
        Ok(o.stdout.trim().to_string())
    };
    let info_url = |p: &str| -> Result<String> {
        let o = sh(&format!("{svn} info {p} | sed -n 's/^URL: //p'"))?;
        Ok(o.stdout.trim().to_string())
    };
    let mut r;
    if sh(&format!("test -d {d}/.svn"))?.rc != 0 {
        if ctx.check {
            return Ok(res(true));
        }
        let sub = if export {
            if force { "export --force" } else { "export" }
        } else if bo(a, "in_place", false) {
            "checkout --force"
        } else {
            "checkout"
        };

        let o = sh(&format!("{svn} {sub} -r {} {} {d}", q(&rev), q(&repo)))?;
        if o.rc != 0 {
            return Ok(fail(format!("{}{}", o.stdout.trim(), o.stderr.trim())));
        }
        r = res(true);
        r.insert("after".into(), info_rev(&d)?.into());
    } else {
        if export || !bo(a, "update", true) {
            return Ok(res(false));
        }
        let before = info_rev(&d)?;
        if ctx.check {
            return Ok(res(false));
        }
        let verb = if bo(a, "switch", true) && info_url(&d)? != repo {
            format!("switch {} ", q(&repo))
        } else {
            "update ".to_string()
        };
        let o = sh(&format!("{svn} {verb}-r {} {d}", q(&rev)))?;
        if o.rc != 0 {
            return Ok(fail(format!("{}{}", o.stdout.trim(), o.stderr.trim())));
        }
        let after = info_rev(&d)?;
        r = res(before != after);
        r.insert("before".into(), before.into());
        r.insert("after".into(), after.into());
    }
    Ok(r)
}

pub(super) fn sysvinit(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let n = q(&name);
    let script = format!("/etc/init.d/{name}");
    let sh = |c: &str| ctx.conn.exec(c);
    if sh(&format!("test -x {}", q(&script)))?.rc != 0 {
        // real sysvinit: module_utils.service.fail_if_missing ->
        // 'Could not find the requested service %s: %s' % (service, msg), msg='' here
        return Ok(fail(format!(
            "Could not find the requested service {name}: "
        )));
    }
    let running = |ctx: &Ctx| -> Result<bool> {
        if let Some(p) = st(a, "pattern") {
            return Ok(ctx.conn.exec(&format!("pgrep -f {} >/dev/null", q(&p)))?.rc == 0);
        }
        Ok(ctx.conn.exec(&format!("{} status", q(&script)))?.rc == 0)
    };
    let mut changed = false;
    let mut r = Map::new();
    if let Some(en) = a.get("enabled").and_then(loose_bool) {
        let cur = sh(&format!("ls /etc/rc[2-5].d/S??{n} >/dev/null 2>&1"))?.rc == 0;
        if cur != en {
            changed = true;
            if !ctx.check {
                let lvls = list(a, "runlevels").join("");
                let cmd = if sh("command -v update-rc.d >/dev/null")?.rc == 0 {
                    format!("update-rc.d {n} {}", if en { "defaults" } else { "remove" })
                } else if lvls.is_empty() {
                    format!("chkconfig {n} {}", if en { "on" } else { "off" })
                } else {
                    format!(
                        "chkconfig --level {lvls} {n} {}",
                        if en { "on" } else { "off" }
                    )
                };
                let o = sh(&cmd)?;
                if o.rc != 0 {
                    return Ok(fail(format!("{}{}", o.stdout.trim(), o.stderr.trim())));
                }
            }
        }
        r.insert("enabled".into(), en.into());
    }
    if let Some(state) = st(a, "state") {
        let was = running(ctx)?;
        let (want_run, action) = match state.as_str() {
            "started" => (true, "start"),
            "stopped" => (false, "stop"),
            "restarted" => (true, "restart"),
            "reloaded" => (true, "reload"),
            s => return Ok(fail(format!("unsupported state '{s}'"))),
        };
        let always = matches!(state.as_str(), "restarted" | "reloaded");
        if always || was != want_run {
            changed = true;
            if !ctx.check {
                let extra = st(a, "arguments")
                    .map(|x| format!(" {x}"))
                    .unwrap_or_default();
                let o = if bo(a, "daemonize", false) && matches!(action, "start" | "restart") {
                    sh(&format!(
                        "nohup {} {action}{extra} >/dev/null 2>&1 </dev/null &",
                        q(&script)
                    ))?
                } else {
                    sh(&format!("{} {action}{extra}", q(&script)))?
                };
                if o.rc != 0 {
                    return Ok(fail(format!("{}{}", o.stdout.trim(), o.stderr.trim())));
                }
            }
        }
        r.insert("name".into(), name.clone().into());
        r.insert("results".into(), json!({}));
    }
    r.insert("changed".into(), changed.into());
    Ok(r)
}
