//! Built-in modules: system.
#![allow(unused_imports)]
use super::*;

// ---------- packages / services / users ----------

pub(super) fn service(a: &Args, ctx: &Ctx) -> Result<Res> {
    // on systemd hosts `service` is the systemd module (same result keys)
    if ctx
        .conn
        .exec("command -v systemctl >/dev/null && test -d /run/systemd/system")?
        .rc
        == 0
        && st(a, "use").is_none_or(|u| u == "systemd" || u == "auto")
    {
        return systemd(a, ctx);
    }
    let name = match st_any(a, &["name", "service", "unit"]) {
        Some(n) => n,
        None if bo(a, "daemon_reload", false) || bo(a, "daemon_reexec", false) => {
            if !ctx.check {
                let o = ctx.conn.exec(if bo(a, "daemon_reexec", false) {
                    "systemctl daemon-reexec"
                } else {
                    "systemctl daemon-reload"
                })?;
                if o.rc != 0 {
                    return Ok(fail(o.stderr.trim().to_string()));
                }
            }
            return Ok(res(false));
        }
        None => return Ok(fail("missing required arguments: name")),
    };
    let systemd = ctx
        .conn
        .exec("command -v systemctl >/dev/null && test -d /run/systemd/system")?
        .rc
        == 0;
    let darwin = !systemd
        && ctx
            .conn
            .exec("test \"$(uname -s)\" = Darwin")
            .map(|o| o.rc == 0)
            .unwrap_or(false);
    if darwin {
        return crate::modules_extra::launchd(a, ctx);
    }
    let freebsd = !systemd
        && ctx
            .conn
            .exec("test \"$(uname -s)\" = FreeBSD")
            .map(|o| o.rc == 0)
            .unwrap_or(false);
    let openrc = !systemd && !freebsd && ctx.conn.exec("command -v rc-service")?.rc == 0;
    let mut changed = false;
    let n = q(&name);
    let run = |cmd: String| -> Result<()> {
        let o = ctx.conn.exec(&cmd)?;
        if o.rc != 0 {
            bail!("{cmd}: {}{}", o.stdout.trim(), o.stderr.trim());
        }
        Ok(())
    };
    if bo(a, "daemon_reload", false) && systemd && !ctx.check {
        run("systemctl daemon-reload".into())?;
    }
    if let Some(en) = a.get("enabled").and_then(loose_bool) {
        if freebsd {
            let rcv = ctx.conn.exec(&format!("service {} rcvar", q(&name)))?;
            let mut key = None;
            let mut default_val = String::new();
            for l in rcv.stdout.lines() {
                let t = l.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = t.split_once('=') {
                    key = Some(k.trim().to_string());
                    default_val = v.trim().trim_matches('"').to_string();
                    break;
                }
            }
            let Some(key) = key else {
                return Ok(fail("unable to determine rcvar".to_string()));
            };
            let want = if en { "YES" } else { "NO" };
            let cur = ctx.conn.exec(&format!("sysrc -n {}", q(&key)))?;
            let cur_val = if cur.rc == 0 {
                cur.stdout.trim().to_string()
            } else {
                default_val
            };
            if cur_val.to_uppercase() != want {
                changed = true;
                if ctx.check {
                    let mut r = res(true);
                    r.insert("msg".into(), "changing service enablement".into());
                    return Ok(r);
                }
                let o = ctx.conn.exec(&format!("sysrc {}={}", key, q(want)))?;
                if o.rc != 0 {
                    return Ok(fail("unable to set rcvar using sysrc".to_string()));
                }
                let now_en = ctx.conn.exec(&format!("service {} enabled", q(&name)))?.rc == 0;
                if now_en != en {
                    return Ok(fail(
                        "unable to set rcvar: sysrc did not change value".to_string(),
                    ));
                }
            }
        } else if !systemd {
            if openrc {
                let runlevel = st(a, "runlevel").unwrap_or_else(|| "default".into());
                let show = ctx.conn.exec("rc-update show")?;
                let mut need = true;
                let mut listed = false;
                for l in show.stdout.lines() {
                    let Some((svc, levels)) = l.split_once('|') else {
                        continue;
                    };
                    if svc.trim() != name {
                        continue;
                    }
                    listed = true;
                    let levels: Vec<&str> = levels.split_whitespace().collect();
                    if en == levels.contains(&runlevel.as_str()) {
                        need = false;
                    }
                    break;
                }
                if !listed && !en {
                    need = false;
                }
                if need {
                    changed = true;
                    if ctx.check {
                        // LinuxService.service_enable exits from the rc-update
                        // branch via module.exit_json(changed=...) in check mode.
                        return Ok(res(true));
                    }
                    if !ctx.check {
                        let action = if en { "add" } else { "delete" };
                        let cmd = format!("rc-update {action} {n} {}", q(&runlevel));
                        let o = ctx.conn.exec(&cmd)?;
                        if o.rc != 0 {
                            let msg = if !o.stderr.is_empty() {
                                format!(
                                    "Error when trying to {action} {name}: rc={} {}",
                                    o.rc,
                                    o.stderr.trim()
                                )
                            } else {
                                format!(
                                    "Failure for {action} {name}: rc={} {}",
                                    o.rc,
                                    o.stdout.trim()
                                )
                            };
                            return Ok(fail(msg));
                        }
                    }
                }
            } else if ctx.conn.exec("command -v update-rc.d")?.rc == 0 && !ctx.check {
                let _ = ctx.conn.exec(&format!(
                    "update-rc.d {n} {}",
                    if en { "defaults" } else { "disable" }
                ));
            } else if ctx.conn.exec("command -v chkconfig")?.rc == 0 && !ctx.check {
                let lvl = st(a, "runlevel")
                    .map(|r| format!(" --level {r}"))
                    .unwrap_or_default();
                let _ = ctx.conn.exec(&format!(
                    "chkconfig{lvl} {n} {}",
                    if en { "on" } else { "off" }
                ));
            }
        } else {
            let cur = ctx
                .conn
                .exec(&format!("systemctl is-enabled {n}"))?
                .stdout
                .trim()
                == "enabled";
            if cur != en {
                changed = true;
                if !ctx.check {
                    run(format!(
                        "systemctl {} {n}",
                        if en { "enable" } else { "disable" }
                    ))?;
                }
            }
        }
    }
    if let Some(state) = st(a, "state") {
        let active = if systemd {
            ctx.conn
                .exec(&format!("systemctl is-active {n}"))?
                .stdout
                .trim()
                == "active"
        } else if freebsd {
            ctx.conn.exec(&format!("service {n} onestatus"))?.rc == 0
        } else if openrc {
            let o = ctx.conn.exec(&format!("rc-service {n} status"))?;
            o.stdout.contains("started")
        } else {
            ctx.conn.exec(&format!("service {n} status"))?.rc == 0
        };
        let action = match state.as_str() {
            "started" if !active => Some("start"),
            "stopped" if active => Some("stop"),
            "restarted" => Some("restart"),
            "reloaded" => Some("reload"),
            _ => None,
        };
        if let Some(act) = action {
            changed = true;
            if !ctx.check {
                if systemd {
                    run(format!("systemctl {act} {n}"))?;
                } else {
                    let args = st(a, "arguments")
                        .map(|x| format!(" {x}"))
                        .unwrap_or_default();
                    let cmd = if freebsd {
                        let act = match act {
                            "start" => "onestart",
                            "stop" => "onestop",
                            "reload" => "onereload",
                            other => other,
                        };
                        format!("service{args} {} {act}", q(&name))
                    } else if openrc {
                        format!("rc-service {n} {act}{args}")
                    } else {
                        format!("service {n} {act}{args}")
                    };
                    let o = ctx.conn.exec(&cmd)?;
                    if o.rc != 0 {
                        let msg = if !o.stderr.is_empty() {
                            o.stderr
                        } else {
                            o.stdout
                        };
                        return Ok(fail(msg));
                    }
                }
            }
        }
    }
    let mut r = res(changed);
    r.insert("name".into(), name.into());
    if let Some(en) = a.get("enabled").and_then(loose_bool) {
        r.insert("enabled".into(), en.into());
    }
    if let Some(state) = st(a, "state") {
        r.insert(
            "state".into(),
            if matches!(state.as_str(), "reloaded" | "restarted" | "started") {
                "started".into()
            } else {
                "stopped".into()
            },
        );
    }
    Ok(r)
}

/// `getent <db> <key>` split into passwd/group fields (None when missing).
fn getent_rec(ctx: &Ctx, db: &str, key: &str) -> Result<Option<Vec<String>>> {
    let o = ctx.conn.exec(&format!("getent {db} {}", q(key)))?;
    if o.rc != 0 || o.stdout.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(
        o.stdout.trim().split(':').map(|s| s.to_string()).collect(),
    ))
}

fn num_or(v: &str) -> Value {
    v.parse::<i64>()
        .map(Value::from)
        .unwrap_or(Value::String(v.into()))
}

/// BusyBox userland detection: the shadow-utils tool is absent while the
/// BusyBox applet is present. Mirrors ansible's BusyBox/Alpine/Buildroot
/// subclasses of user/group, which drive adduser/deluser/delgroup/chpasswd/
/// addgroup instead of useradd/usermod/userdel/groupadd/groupmod/groupdel.
/// Note: on Alpine with the shadow package installed both tool families exist;
/// the real module still picks the BusyBox classes (distribution-based), while
/// ransible then uses the shadow-utils path — the end state converges either way.
fn busybox_userland(ctx: &Ctx, shadow_tool: &str, busy_tool: &str) -> bool {
    let cmd = format!(
        "command -v {shadow_tool} >/dev/null 2>&1 && exit 1; command -v {busy_tool} >/dev/null 2>&1"
    );
    ctx.conn.exec(&cmd).map(|o| o.rc == 0).unwrap_or(false)
}

/// Mirror of ansible user.py `_build_password_string` (LOCK_INDICATOR = '!'):
/// password wins over the current shadow value, which wins over '*';
/// password_lock=true prepends '!', =false strips one leading '!' (a lone '!' stays),
/// unset keeps an already-locked account locked.
fn build_password_string(password: Option<&str>, lock: Option<bool>, current: &str) -> String {
    let mut pw = match password {
        Some(p) => (*p).to_string(),
        None if !current.is_empty() => current.to_string(),
        None => "*".to_string(),
    };
    let currently_locked = current.starts_with('!');
    match lock {
        Some(true) => {
            if !pw.starts_with('!') {
                pw = format!("!{pw}");
            }
        }
        Some(false) => {
            if pw.starts_with('!') && pw != "!" {
                pw = pw.strip_prefix('!').unwrap_or(&pw).to_string();
            }
        }
        None => {
            if currently_locked && !pw.starts_with('!') {
                pw = format!("!{pw}");
            }
        }
    }
    pw
}

/// Current shadow password field for a user ("" when there is no shadow entry).
fn shadow_password(ctx: &Ctx, name: &str) -> Result<String> {
    let o = ctx.conn.exec(&format!("getent shadow {}", q(name)))?;
    Ok(o.stdout.trim().split(':').nth(1).unwrap_or("").to_string())
}

/// Groups whose /etc/group member list contains `name`, excluding the primary
/// group by gid — the grp.getgrall() view ansible's user_group_membership()
/// returns. Names are matched as whole comma-separated entries.
fn busybox_membership(ctx: &Ctx, name: &str, primary_gid: &str) -> Result<Vec<String>> {
    let pg = q(primary_gid);
    let cmd = format!(
        "while IFS=: read -r g _ gid mem; do case \",$mem,\" in *,{name},*) test \"$gid\" != {pg} && echo \"$g\";; esac; done < /etc/group"
    );
    let o = ctx.conn.exec(&cmd)?;
    Ok(o.stdout.lines().map(|l| l.to_string()).collect())
}

/// Failure result shaped like ansible's fail_json(name=..., msg=err, rc=rc).
fn cmd_fail(name: &str, cmd: &str, o: &crate::conn::Output) -> Res {
    let mut r = fail(format!("{cmd}: {}", o.stderr.trim()));
    r.insert("name".into(), name.into());
    r.insert("rc".into(), o.rc.into());
    r.insert("stderr".into(), o.stderr.clone().into());
    r.insert("stdout".into(), o.stdout.clone().into());
    r
}

/// BusyBox create path — mirrors ansible user.py `BusyBox.create_user`:
/// `adduser -D` with flags, then `chpasswd --encrypted` (stdin `name:pw`),
/// then `adduser name group` per additional group. Returns Some(failed
/// result) when a remote command fails, None on success.
fn busybox_create_user(a: &Args, ctx: &Ctx, name: &str) -> Result<Option<Res>> {
    let n = q(name);
    let mut f = String::from("adduser -D");
    if let Some(v) = st(a, "uid") {
        f += &format!(" -u {}", q(&v));
    }
    // non_unique has no BusyBox equivalent (adduser has no -o): parity, ignored.
    if let Some(v) = st(a, "group") {
        if getent_rec(ctx, "group", &v)?.is_none() {
            let mut r = fail(format!("Group {v} does not exist"));
            r.insert("name".into(), name.into());
            return Ok(Some(r));
        }
        f += &format!(" -G {}", q(&v));
    }
    if let Some(v) = st(a, "comment") {
        f += &format!(" -g {}", q(&v));
    }
    if let Some(v) = st(a, "home") {
        f += &format!(" -h {}", q(&v));
    }
    if let Some(v) = st(a, "shell") {
        f += &format!(" -s {}", q(&v));
    }
    if !bo(a, "create_home", true) {
        f += " -H";
    }
    if let Some(v) = st(a, "skeleton") {
        f += &format!(" -k {}", q(&v));
    }
    // BusyBox adduser rejects -K, so umask/uid_min/uid_max fail exactly like
    // they do with real ansible (parity: same command, same failure).
    if let Some(v) = st(a, "umask") {
        f += &format!(" -K UMASK={}", q(&v));
    }
    if bo(a, "system", false) {
        f += " -S";
    }
    for (opt, key) in [("UID_MIN", "uid_min"), ("UID_MAX", "uid_max")] {
        if let Some(v) = st(a, key) {
            f += &format!(" -K {opt}={}", q(&v));
        }
    }
    let cmd = format!("{f} {n}");
    let o = ctx.conn.exec(&cmd)?;
    if o.rc != 0 {
        return Ok(Some(cmd_fail(name, &cmd, &o)));
    }
    // chpasswd --encrypted reads `name:password` on stdin. At create time there
    // is no current password, so the string is the password param or '*' —
    // password_lock still applies (mirrors _build_password_string).
    let lock = a.get("password_lock").and_then(loose_bool);
    let pw_string = build_password_string(st(a, "password").as_deref(), lock, "");
    let o = ctx.conn.exec_stdin(
        "chpasswd --encrypted",
        format!("{name}:{pw_string}").as_bytes(),
    )?;
    if o.rc != 0 {
        return Ok(Some(cmd_fail(name, "chpasswd --encrypted", &o)));
    }
    // Additional groups: get_groups_set() at create time does NOT drop the
    // primary group (user_info() is False before creation), so every listed
    // group gets an `adduser name group` call. Validate first, like the real
    // module's get_groups_set does.
    let groups = list(a, "groups");
    if !groups.is_empty() {
        for g in &groups {
            if getent_rec(ctx, "group", g)?.is_none() {
                let mut r = fail(format!("Group {} does not exist", g));
                r.insert("name".into(), name.into());
                return Ok(Some(r));
            }
        }
        for g in &groups {
            let cmd = format!("adduser {n} {}", q(g));
            let o = ctx.conn.exec(&cmd)?;
            if o.rc != 0 {
                return Ok(Some(cmd_fail(name, &cmd, &o)));
            }
        }
    }
    Ok(None)
}

/// BusyBox modify path — mirrors ansible user.py `BusyBox.modify_user`:
/// group membership via `adduser name group`/`delgroup name group` (symmetric
/// difference), password via `chpasswd --encrypted`, then a direct /etc/passwd
/// rewrite. `expires` and `password_expire_account_disable` are ignored here
/// exactly like the real BusyBox class. Returns Some(failed result) on hard
/// failure; sets *changed when the target state differs.
fn busybox_modify_user(
    a: &Args,
    ctx: &Ctx,
    name: &str,
    cur: &[String],
    changed: &mut bool,
) -> Result<Option<Res>> {
    let n = q(name);
    // The group param (when given) must name an existing group, else fail like
    // the real module; its gid becomes the new primary gid.
    let primary_gid = cur.get(3).cloned().unwrap_or_default();
    let mut new_gid = primary_gid.clone();
    if let Some(g) = st(a, "group") {
        match getent_rec(ctx, "group", &g)? {
            Some(info) => new_gid = info.get(2).cloned().unwrap_or_default(),
            None => {
                let mut r = fail(format!("Group {g} does not exist"));
                r.insert("name".into(), name.into());
                return Ok(Some(r));
            }
        }
    }
    // Group membership: the groups param (validated, minus entries whose gid is
    // the primary gid) vs. current member lists — symmetric difference.
    let groups_param = list(a, "groups");
    if !groups_param.is_empty() {
        let mut want: Vec<String> = Vec::new();
        for g in &groups_param {
            match getent_rec(ctx, "group", g)? {
                Some(info) => {
                    if info.get(2).map(String::as_str) != Some(primary_gid.as_str()) {
                        want.push(g.clone());
                    }
                }
                None => {
                    let mut r = fail(format!("Group {} does not exist", g));
                    r.insert("name".into(), name.into());
                    return Ok(Some(r));
                }
            }
        }
        let current = busybox_membership(ctx, name, &primary_gid)?;
        // execute_command() is check-mode aware in the real module (commands are
        // simulated, rc=0): report changed, run nothing.
        for g in &want {
            if !current.contains(g) {
                *changed = true;
                if !ctx.check {
                    let cmd = format!("adduser {n} {}", q(g));
                    let o = ctx.conn.exec(&cmd)?;
                    if o.rc != 0 {
                        return Ok(Some(cmd_fail(name, &cmd, &o)));
                    }
                }
            }
        }
        if !bo(a, "append", false) {
            for g in &current {
                if !want.contains(g) {
                    *changed = true;
                    if !ctx.check {
                        let cmd = format!("delgroup {n} {}", q(g));
                        let o = ctx.conn.exec(&cmd)?;
                        if o.rc != 0 {
                            return Ok(Some(cmd_fail(name, &cmd, &o)));
                        }
                    }
                }
            }
        }
    }
    // Password: when password or password_lock is given, build the new password
    // string from the current shadow value and chpasswd it (update_password).
    let pw_param = st(a, "password");
    let lock = a.get("password_lock").and_then(loose_bool);
    if pw_param.is_some() || lock.is_some() {
        let current_pw = shadow_password(ctx, name)?;
        let new_pw = build_password_string(pw_param.as_deref(), lock, &current_pw);
        if st(a, "update_password").as_deref() != Some("on_create") && new_pw != current_pw {
            *changed = true;
            if !ctx.check {
                let o = ctx.conn.exec_stdin(
                    "chpasswd --encrypted",
                    format!("{name}:{new_pw}").as_bytes(),
                )?;
                if o.rc != 0 {
                    return Ok(Some(cmd_fail(name, "chpasswd --encrypted", &o)));
                }
            }
        }
    }
    // move_home: the real module runs usermod only when present; BusyBox systems
    // have none (it warns and skips) — mirror by skipping.
    if bo(a, "move_home", false)
        && let Some(h) = st(a, "home")
        && cur.get(5).map(String::as_str) != Some(h.as_str())
        && ctx.conn.exec("command -v usermod >/dev/null 2>&1")?.rc == 0
        && !ctx.check
    {
        let cmd = format!("usermod -d {} -m {}", q(&h), n);
        let o = ctx.conn.exec(&cmd)?;
        if o.rc != 0 {
            return Ok(Some(cmd_fail(name, &cmd, &o)));
        }
    }
    // /etc/passwd rewrite (BusyBox.modify_user "Manage user settings"): the
    // user's line is replaced with the desired 7-field entry when different.
    let uid = st(a, "uid").unwrap_or_else(|| cur.get(2).cloned().unwrap_or_default());
    let comment = st(a, "comment")
        .or_else(|| cur.get(4).cloned())
        .unwrap_or_default();
    let home = st(a, "home")
        .or_else(|| cur.get(5).cloned())
        .unwrap_or_default();
    let shell = st(a, "shell")
        .or_else(|| cur.get(6).cloned())
        .unwrap_or_default();
    let desired: Vec<String> = vec![name.into(), "x".into(), uid, new_gid, comment, home, shell];
    if cur != desired {
        *changed = true;
        if !ctx.check {
            let nl = q(&desired.join(":"));
            let cmd = format!(
                "tmp=$(mktemp /etc/.passwd.XXXXXX) && while IFS= read -r line; do case $line in {}:*) line={} ;; esac; printf '%s\\n' \"$line\"; done < /etc/passwd > \"$tmp\" && cat \"$tmp\" > /etc/passwd && rm -f \"$tmp\"",
                n, nl
            );
            let o = ctx.conn.exec(&cmd)?;
            if o.rc != 0 {
                return Ok(Some(cmd_fail(name, &cmd, &o)));
            }
        }
    }
    Ok(None)
}

pub(super) fn user(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    if ctx
        .conn
        .exec("test \"$(uname -s)\" = FreeBSD")
        .map(|o| o.rc == 0)
        .unwrap_or(false)
    {
        return freebsd_user(a, ctx, &name);
    }
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let n = q(&name);
    let pw = getent_rec(ctx, "passwd", &name)?;
    let exists = pw.is_some();
    let busybox = busybox_userland(ctx, "useradd", "adduser");
    let run = |cmd: String| -> Result<crate::conn::Output> {
        let o = ctx.conn.exec(&cmd)?;
        Ok(o)
    };
    let failed = |cmd: &str, o: &crate::conn::Output| -> Res {
        let mut r = fail(format!("{cmd}: {}", o.stderr.trim()));
        r.insert("name".into(), name.clone().into());
        r.insert("rc".into(), o.rc.into());
        r.insert("stderr".into(), o.stderr.clone().into());
        r.insert("stdout".into(), o.stdout.clone().into());
        r
    };
    let mut out = res(false);
    out.insert("name".into(), name.clone().into());
    if state == "absent" {
        out.insert("state".into(), "absent".into());
        if exists {
            out.insert("force".into(), bo(a, "force", false).into());
            out.insert("remove".into(), bo(a, "remove", false).into());
            if !ctx.check {
                let cmd = if busybox {
                    // BusyBox.remove_user: deluser name [--remove-home];
                    // force has no BusyBox equivalent (parity: ignored).
                    format!(
                        "deluser {n}{}",
                        if bo(a, "remove", false) {
                            " --remove-home"
                        } else {
                            ""
                        }
                    )
                } else {
                    format!(
                        "userdel {}{}{n}",
                        if bo(a, "force", false) { "-f " } else { "" },
                        if bo(a, "remove", false) { "-r " } else { "" }
                    )
                };
                let o = run(cmd.clone())?;
                if o.rc != 0 {
                    return Ok(failed(&cmd, &o));
                }
                if !o.stderr.is_empty() {
                    out.insert("stderr".into(), o.stderr.clone().into());
                    out.insert("stderr_lines".into(), lines(&o.stderr));
                }
            }
            out.insert("changed".into(), true.into());
        }
        return Ok(out);
    }
    if let Some(g) = st(a, "group")
        && getent_rec(ctx, "group", &g)?.is_none()
    {
        return Ok(fail(format!("Group {g} does not exist")));
    }
    let groups = list(a, "groups");
    for g in &groups {
        if getent_rec(ctx, "group", g)?.is_none() {
            return Ok(fail(format!("Group {g} does not exist")));
        }
    }
    let non_unique = bo(a, "non_unique", false);
    let append = bo(a, "append", false);
    let system = bo(a, "system", false);
    let create_home = bo(a, "create_home", true);
    let move_home = bo(a, "move_home", false);
    let expire_arg = |e: &str| -> Option<String> {
        let secs: f64 = e.parse().ok()?;
        if secs < 0.0 {
            return Some("''".into());
        }
        let days = (secs / 86400.0).floor() as i64;
        // civil-from-days (UTC)
        let z = days + 719468;
        let era = z.div_euclid(146097);
        let doe = z.rem_euclid(146097);
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        Some(format!("{y:04}-{m:02}-{d:02}"))
    };
    // Ansible passes `!<hash>` when the account must be locked
    let lock_pw = bo(a, "password_lock", false);
    let pw_arg = |p: &str| -> String {
        if lock_pw {
            format!("!{p}")
        } else {
            p.to_string()
        }
    };
    let mut flags = String::new();
    if let Some(v) = st(a, "uid") {
        flags += &format!(" -u {}", q(&v));
        if non_unique {
            flags += " -o";
        }
    }
    if let Some(v) = st(a, "group") {
        flags += &format!(" -g {}", q(&v));
    }
    if let Some(v) = st(a, "comment") {
        flags += &format!(" -c {}", q(&v));
    }
    if let Some(v) = st(a, "shell") {
        flags += &format!(" -s {}", q(&v));
    }
    if let Some(v) = st(a, "home") {
        flags += &format!(" -d {}", q(&v));
    }
    let gstr = groups.join(",");
    if !groups.is_empty()
        || a.get("groups")
            .is_some_and(|v| v.is_array() || v.is_string())
    {
        // handled per create/modify below
    }
    let mut changed = false;
    let mut created = false;
    if !exists {
        changed = true;
        created = true;
        if !ctx.check {
            if busybox {
                if let Some(f) = busybox_create_user(a, ctx, &name)? {
                    return Ok(f);
                }
            } else {
                let mut f = flags.clone();
                if !groups.is_empty() {
                    f += &format!(" -G {}", q(&gstr));
                }
                if let Some(v) = st(a, "password") {
                    f += &format!(" -p {}", q(&pw_arg(&v)));
                }
                if let Some(e) = st(a, "expires").and_then(|e| expire_arg(&e)) {
                    f += &format!(" -e {e}");
                }
                if system {
                    f += " -r";
                }
                for (opt, key) in [("UID_MIN", "uid_min"), ("UID_MAX", "uid_max")] {
                    if let Some(v) = st(a, key) {
                        f += &format!(" -K {opt}={}", q(&v));
                    }
                }
                f += if create_home { " -m" } else { " -M" };
                if let Some(v) = st(a, "skeleton")
                    && create_home
                {
                    f += &format!(" -k {}", q(&v));
                }
                let cmd = format!("useradd{f} {n}");
                let o = run(cmd.clone())?;
                if o.rc != 0 {
                    return Ok(failed(&cmd, &o));
                }
                if bo(a, "password_lock", false) && st(a, "password").is_none() {
                    let o = run(format!("usermod -L {n}"))?;
                    if o.rc != 0 {
                        return Ok(failed("usermod -L", &o));
                    }
                }
            }
        }
    } else {
        if busybox {
            let f = pw.clone().unwrap_or_default();
            if let Some(fr) = busybox_modify_user(a, ctx, &name, &f, &mut changed)? {
                return Ok(fr);
            }
        } else {
            let f = pw.clone().unwrap_or_default();
            let mut mods = String::new();
            let gid_of = |g: &str| -> Result<Option<String>> {
                if g.chars().all(|c| c.is_ascii_digit()) {
                    return Ok(Some(g.to_string()));
                }
                Ok(getent_rec(ctx, "group", g)?.and_then(|v| v.get(2).cloned()))
            };
            if let Some(w) = st(a, "uid")
                && f.get(2) != Some(&w)
            {
                mods += &format!(" -u {}{}", q(&w), if non_unique { " -o" } else { "" });
            }
            if let Some(w) = st(a, "group")
                && let Some(gid) = gid_of(&w)?
                && f.get(3) != Some(&gid)
            {
                mods += &format!(" -g {}", q(&w));
            }
            if let Some(w) = st(a, "comment")
                && f.get(4) != Some(&w)
            {
                mods += &format!(" -c {}", q(&w));
            }
            if let Some(w) = st(a, "shell")
                && f.get(6) != Some(&w)
            {
                mods += &format!(" -s {}", q(&w));
            }
            if let Some(w) = st(a, "home")
                && f.get(5) != Some(&w)
            {
                mods += &format!(" {}-d {}", if move_home { "-m " } else { "" }, q(&w));
            }
            if a.get("groups").is_some() {
                let have = ctx.conn.exec(&format!(
                    "id -nG {n} | tr ' ' '\\n' | grep -vx \"$(id -gn {n})\" | sort -u"
                ))?;
                let have: Vec<String> = have.stdout.lines().map(|s| s.to_string()).collect();
                let want: Vec<&String> = groups.iter().collect();
                let missing: Vec<&String> =
                    want.iter().filter(|g| !have.contains(g)).copied().collect();
                let primary_gid = f.get(3).cloned().unwrap_or_default();
                let want_non_primary: Vec<&String> = want
                    .iter()
                    .filter(|g| gid_of(g).ok().flatten().as_deref() != Some(primary_gid.as_str()))
                    .copied()
                    .collect();
                if append {
                    if !missing.is_empty() {
                        let mut all: Vec<String> = have.clone();
                        all.extend(missing.iter().map(|s| s.to_string()));
                        mods += &format!(" -G {}", q(&all.join(",")));
                    }
                } else {
                    let extra = have.iter().any(|h| !want_non_primary.contains(&h));
                    let lacking = want_non_primary.iter().any(|w| !have.contains(w));
                    if extra || lacking {
                        mods += &format!(" -G {}", q(&gstr));
                    }
                }
            }
            let shadow = ctx
                .conn
                .exec(&format!("getent shadow {n}"))?
                .stdout
                .trim()
                .split(':')
                .map(|s| s.to_string())
                .collect::<Vec<_>>();
            if let Some(w) = st(a, "password")
                && st(a, "update_password").as_deref() != Some("on_create")
                && shadow.get(1) != Some(&pw_arg(&w))
            {
                mods += &format!(" -p {}", q(&pw_arg(&w)));
            }
            if let Some(e) = st(a, "expires") {
                let cur = shadow.get(7).cloned().unwrap_or_default();
                let want_days = e.parse::<f64>().ok().map(|s| {
                    if s < 0.0 {
                        String::new()
                    } else {
                        ((s / 86400.0).floor() as i64).to_string()
                    }
                });
                if want_days.is_some_and(|w| w != cur)
                    && let Some(arg) = expire_arg(&e)
                {
                    mods += &format!(" -e {arg}");
                }
            }
            if !mods.is_empty() {
                changed = true;
                if !ctx.check {
                    let cmd = format!("usermod{mods} {n}");
                    let o = run(cmd.clone())?;
                    if o.rc != 0 {
                        return Ok(failed(&cmd, &o));
                    }
                }
            }
            if let Some(lock) = a
                .get("password_lock")
                .and_then(loose_bool)
                .filter(|_| st(a, "password").is_none())
            {
                let locked = shadow.get(1).is_some_and(|h| h.starts_with('!'));
                if lock != locked {
                    changed = true;
                    if !ctx.check {
                        let o = run(format!("usermod {} {n}", if lock { "-L" } else { "-U" }))?;
                        if o.rc != 0 {
                            return Ok(failed("usermod", &o));
                        }
                    }
                }
            }
        }
        // missing home directory (ansible main() does this for every platform;
        // PLACEHOLDER_HOME_DIRS are never physically created)
        if create_home && !ctx.check {
            let home = getent_rec(ctx, "passwd", &name)?
                .and_then(|v| v.get(5).cloned())
                .unwrap_or_default();
            if !home.is_empty()
                && ctx.conn.exec(&format!("test -d {}", q(&home)))?.rc != 0
                && !matches!(home.as_str(), "/nonexistent" | "/dev/null" | "/var/empty")
            {
                run(format!(
                    "mkdir -p {h} && cp -rT /etc/skel {h} 2>/dev/null; chown -R {n}: {h} && chmod 0755 {h}",
                    h = q(&home)
                ))?;
                changed = true;
            }
        }
    }
    // password aging via chage — ansible's set_password_expire (platform-
    // agnostic, called from main) covers only min/max/warn; password_expire_
    // account_disable is handled by the usermod-path modify, which BusyBox
    // replaces, so it is silently ignored there (parity).
    let aging_all = [
        ("password_expire_min", "-m", 3),
        ("password_expire_max", "-M", 4),
        ("password_expire_warn", "-W", 5),
        ("password_expire_account_disable", "-I", 6),
    ];
    let aging: &[(&str, &str, usize)] = if busybox { &aging_all[..3] } else { &aging_all };
    let shadow_now = if !exists && ctx.check {
        vec![]
    } else {
        ctx.conn
            .exec(&format!("getent shadow {n}"))?
            .stdout
            .trim()
            .split(':')
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
    };
    for (key, flag, idx) in aging {
        if let Some(v) = st(a, key)
            && shadow_now.get(*idx).map(|c| c.as_str()) != Some(v.as_str())
        {
            changed = true;
            if !ctx.check {
                let o = run(format!("chage {flag} {} {n}", q(&v)))?;
                if o.rc != 0 {
                    return Ok(failed("chage", &o));
                }
            }
        }
    }
    // ssh key
    let after = if ctx.check && !exists {
        None
    } else {
        getent_rec(ctx, "passwd", &name)?
    };
    if bo(a, "generate_ssh_key", false)
        && let Some(p) = &after
    {
        let home = p.get(5).cloned().unwrap_or_default();
        let file = st(a, "ssh_key_file").unwrap_or_else(|| {
            format!(
                "{home}/.ssh/id_{}",
                st(a, "ssh_key_type").unwrap_or_else(|| "rsa".into())
            )
        });
        let file = if file.starts_with('/') {
            file
        } else {
            format!("{home}/{file}")
        };
        let fq = q(&file);
        let has = ctx.conn.exec(&format!("test -f {fq}"))?.rc == 0;
        if !has && !ctx.check {
            let bits = st(a, "ssh_key_bits").unwrap_or_else(|| "0".into());
            let host = ctx.conn.exec("hostname")?.stdout.trim().to_string();
            let comment =
                st(a, "ssh_key_comment").unwrap_or_else(|| format!("ansible-generated on {host}"));
            let mut cmd = format!(
                "mkdir -p \"$(dirname {fq})\" && chown {n}: \"$(dirname {fq})\" && chmod 0700 \"$(dirname {fq})\" && ssh-keygen -q -t {} -C {} -N {} -f {fq}",
                q(&st(a, "ssh_key_type").unwrap_or_else(|| "rsa".into())),
                q(&comment),
                q(&st(a, "ssh_key_passphrase").unwrap_or_default())
            );
            if bits != "0" {
                cmd += &format!(" -b {}", q(&bits));
            }
            cmd += &format!(" && chown {n}: {fq} {fq}.pub");
            let o = run(cmd.clone())?;
            if o.rc != 0 {
                return Ok(failed("ssh-keygen", &o));
            }
            changed = true;
        } else if !has {
            changed = true;
        }
        out.insert("ssh_key_file".into(), file.clone().into());
        if let Ok(o) = ctx
            .conn
            .exec(&format!("ssh-keygen -l -f {fq}.pub 2>/dev/null"))
            && o.rc == 0
        {
            out.insert("ssh_fingerprint".into(), o.stdout.trim().to_string().into());
        }
        if let Ok(o) = ctx.conn.exec(&format!("cat {fq}.pub 2>/dev/null"))
            && o.rc == 0
        {
            out.insert("ssh_public_key".into(), o.stdout.trim().to_string().into());
        }
    }
    // result keys (what Ansible reports)
    if let Some(p) = after {
        out.insert(
            "uid".into(),
            num_or(p.get(2).map(String::as_str).unwrap_or("")),
        );
        out.insert(
            "group".into(),
            num_or(p.get(3).map(String::as_str).unwrap_or("")),
        );
        out.insert(
            "comment".into(),
            p.get(4).cloned().unwrap_or_default().into(),
        );
        out.insert("home".into(), p.get(5).cloned().unwrap_or_default().into());
        out.insert("shell".into(), p.get(6).cloned().unwrap_or_default().into());
    }
    out.insert("state".into(), "present".into());
    if created {
        out.insert("system".into(), system.into());
        out.insert("create_home".into(), create_home.into());
    } else {
        out.insert("append".into(), append.into());
        out.insert("move_home".into(), move_home.into());
    }
    out.insert("groups".into(), gstr.into());
    if a.get("password").is_some() {
        out.insert("password".into(), "NOT_LOGGING_PASSWORD".into());
    }
    if created && busybox {
        let msg = format!("chpasswd: password for '{name}' changed\n");
        out.insert("stderr".into(), msg.clone().into());
        out.insert("stderr_lines".into(), lines(&msg));
    }
    out.insert("changed".into(), changed.into());
    Ok(out)
}

pub(super) fn group(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    if ctx
        .conn
        .exec("test \"$(uname -s)\" = FreeBSD")
        .map(|o| o.rc == 0)
        .unwrap_or(false)
    {
        return freebsd_group(a, ctx, &name);
    }
    let absent = st(a, "state").as_deref() == Some("absent");
    let cur = getent_rec(ctx, "group", &name)?;
    let non_unique = bo(a, "non_unique", false);
    let system = bo(a, "system", false);
    let mut out = res(false);
    out.insert("name".into(), name.clone().into());
    out.insert(
        "state".into(),
        if absent { "absent" } else { "present" }.into(),
    );
    let busybox = busybox_userland(ctx, "groupadd", "addgroup");
    let mut cmd: Option<String> = None;
    if absent {
        if cur.is_some() {
            if busybox && bo(a, "force", false) && !ctx.check {
                // BusyBoxGroup.group_del fails loudly on force (exact real wording);
                // check mode never reaches group_del, so it does not fail there.
                let mut r =
                    fail("The force option is not supported for group deletion on this platform.");
                r.insert("name".into(), name.into());
                return Ok(r);
            }
            cmd = Some(if busybox {
                format!("delgroup {}", q(&name))
            } else {
                format!("groupdel {}", q(&name))
            });
        }
    } else {
        match &cur {
            None => {
                let mut c = if busybox {
                    String::from("addgroup")
                } else {
                    String::from("groupadd")
                };
                if let Some(g) = st(a, "gid") {
                    c += &format!(" -g {}", q(&g));
                    if non_unique && !busybox {
                        c += " -o";
                    }
                }
                if system {
                    c += if busybox { " -S" } else { " -r" };
                }
                for (opt, key) in [("GID_MIN", "gid_min"), ("GID_MAX", "gid_max")] {
                    if let Some(v) = st(a, key) {
                        c += &format!(" -K {opt}={}", q(&v));
                    }
                }
                cmd = Some(format!("{c} {}", q(&name)));
            }
            Some(f) => {
                if let Some(g) = st(a, "gid")
                    && f.get(2) != Some(&g)
                {
                    if busybox {
                        // BusyBoxGroup.group_mod: direct /etc/group rewrite. The
                        // in-use check runs even in check mode (parity); non_unique
                        // has no BusyBox equivalent and is ignored.
                        if ctx
                            .conn
                            .exec(&format!("grep -qF ':{}:' /etc/group", q(&g)))?
                            .rc
                            == 0
                        {
                            let mut r = fail(format!("gid '{}' in use", g));
                            r.insert("name".into(), name.into());
                            return Ok(r);
                        }
                        let members = f.get(3).cloned().unwrap_or_default();
                        let nl = q(&format!("{name}:x:{g}:{members}"));
                        cmd = Some(format!(
                            "tmp=$(mktemp /etc/.group.XXXXXX) && while IFS= read -r line; do case $line in {}:*) line={} ;; esac; printf '%s\\n' \"$line\"; done < /etc/group > \"$tmp\" && cat \"$tmp\" > /etc/group && rm -f \"$tmp\"",
                            q(&name),
                            nl
                        ));
                    } else {
                        cmd = Some(format!(
                            "groupmod -g {}{} {}",
                            q(&g),
                            if non_unique { " -o" } else { "" },
                            q(&name)
                        ));
                    }
                }
            }
        }
        out.insert("system".into(), system.into());
    }
    let changed = cmd.is_some();
    if let Some(c) = &cmd
        && !ctx.check
    {
        let o = ctx.conn.exec(c)?;
        if o.rc != 0 {
            let mut r = fail(format!(
                "{}: {}",
                c.split(' ').next().unwrap_or(""),
                o.stderr.trim()
            ));
            r.insert("name".into(), name.into());
            return Ok(r);
        }
    }
    if !absent {
        let gid = if ctx.check && cur.is_none() {
            st(a, "gid")
        } else {
            getent_rec(ctx, "group", &name)?.and_then(|f| f.get(2).cloned())
        };
        if let Some(g) = gid {
            out.insert("gid".into(), num_or(&g));
        }
    }
    out.insert("changed".into(), changed.into());
    Ok(out)
}

/// FreeBSD user module path: pw(8) + chpass(1), matching ansible user.py's
/// FreeBsdUser class (SHADOWFILE /etc/master.passwd, pw useradd/usermod/userdel).
fn freebsd_user(a: &Args, ctx: &Ctx, name: &str) -> Result<Res> {
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let n = q(name);
    let pw = getent_rec(ctx, "passwd", name)?;
    let exists = pw.is_some();
    let failed = |cmd: &str, o: &crate::conn::Output| -> Res {
        let mut r = fail(format!("{cmd}: {}", o.stderr.trim()));
        r.insert("name".into(), name.into());
        r.insert("rc".into(), o.rc.into());
        r.insert("stderr".into(), o.stderr.clone().into());
        r.insert("stdout".into(), o.stdout.clone().into());
        r
    };
    if state == "absent" {
        let mut out = res(false);
        out.insert("name".into(), name.into());
        out.insert("state".into(), "absent".into());
        if exists {
            out.insert("force".into(), bo(a, "force", false).into());
            out.insert("remove".into(), bo(a, "remove", false).into());
            if !ctx.check {
                let cmd = format!(
                    "pw userdel -n {n}{}",
                    if bo(a, "remove", false) { " -r" } else { "" }
                );
                let o = ctx.conn.exec(&cmd)?;
                if o.rc != 0 {
                    return Ok(failed(&cmd, &o));
                }
                if !o.stderr.is_empty() {
                    out.insert("stderr".into(), o.stderr.clone().into());
                    out.insert("stderr_lines".into(), lines(&o.stderr));
                }
            }
            out.insert("changed".into(), true.into());
        }
        return Ok(out);
    }
    if let Some(g) = st(a, "group")
        && getent_rec(ctx, "group", &g)?.is_none()
    {
        return Ok(fail(format!("Group {g} does not exist")));
    }
    let groups = list(a, "groups");
    for g in &groups {
        if getent_rec(ctx, "group", g)?.is_none() {
            let mut r = fail(format!("Group {g} does not exist"));
            r.insert("name".into(), name.into());
            return Ok(r);
        }
    }
    let append = bo(a, "append", false);
    let create_home = bo(a, "create_home", true);
    let move_home = bo(a, "move_home", false);
    let system = bo(a, "system", false);
    let lock = a.get("password_lock").and_then(loose_bool);
    let mut changed = false;
    let mut created = false;
    let mut out_stdout = String::new();
    let mut out_stderr = String::new();
    let mut rc_last: Option<i32> = None;
    if !exists {
        created = true;
        changed = true;
        if !ctx.check {
            let mut cmd = format!("pw useradd -n {n}");
            if let Some(v) = st(a, "uid") {
                cmd += &format!(" -u {}", q(&v));
                if bo(a, "non_unique", false) {
                    cmd += " -o";
                }
            }
            if let Some(v) = st(a, "comment") {
                cmd += &format!(" -c {}", q(&v));
            }
            if let Some(v) = st(a, "home") {
                cmd += &format!(" -d {}", q(&v));
            }
            if let Some(v) = st(a, "group") {
                cmd += &format!(" -g {}", q(&v));
            }
            if !groups.is_empty() {
                cmd += &format!(" -G {}", q(&groups.join(",")));
            }
            if create_home {
                cmd += " -m";
                if let Some(v) = st(a, "skeleton") {
                    cmd += &format!(" -k {}", q(&v));
                }
                if let Some(v) = st(a, "umask") {
                    cmd += &format!(" -K {}", q(&format!("UMASK={v}")));
                }
            }
            if let Some(v) = st(a, "shell") {
                cmd += &format!(" -s {}", q(&v));
            }
            if let Some(v) = st(a, "login_class") {
                cmd += &format!(" -L {}", q(&v));
            }
            if let Some(v) = st(a, "expires") {
                // FreeBSD pw useradd -e takes seconds since epoch.
                let secs = v.parse::<f64>().map(|s| s.floor() as i64).unwrap_or(0);
                cmd += &format!(" -e {}", if secs < 0 { 0 } else { secs });
            }
            if let Some(v) = st(a, "uid_min") {
                cmd += &format!(" -K {}", q(&format!("UID_MIN={v}")));
            }
            if let Some(v) = st(a, "uid_max") {
                cmd += &format!(" -K {}", q(&format!("UID_MAX={v}")));
            }
            let o = ctx.conn.exec(&cmd)?;
            if o.rc != 0 {
                return Ok(failed(&cmd, &o));
            }
            rc_last = Some(o.rc);
            out_stdout.push_str(&o.stdout);
            out_stderr.push_str(&o.stderr);
            if let Some(pwval) = st(a, "password") {
                let c = format!("chpass -p {} {n}", q(&pwval));
                let o = ctx.conn.exec(&c)?;
                rc_last = Some(o.rc);
                out_stdout.push_str(&o.stdout);
                out_stderr.push_str(&o.stderr);
                if o.rc != 0 {
                    return Ok(failed(&c, &o));
                }
            }
            if let Some(l) = lock {
                let act = if l { "lock" } else { "unlock" };
                let c = format!("pw {act} {n}");
                let o = ctx.conn.exec(&c)?;
                rc_last = Some(o.rc);
                out_stdout.push_str(&o.stdout);
                out_stderr.push_str(&o.stderr);
                if o.rc != 0 {
                    return Ok(failed(&c, &o));
                }
            }
        }
    } else {
        let f = pw.clone().unwrap_or_default();
        let mut cmd = format!("pw usermod -n {n}");
        let mut flags = String::new();
        let gid_of = |g: &str| -> Result<Option<String>> {
            if g.chars().all(|c| c.is_ascii_digit()) {
                return Ok(Some(g.to_string()));
            }
            Ok(getent_rec(ctx, "group", g)?.and_then(|v| v.get(2).cloned()))
        };
        if let Some(w) = st(a, "uid")
            && f.get(2) != Some(&w)
        {
            flags += &format!(" -u {}", q(&w));
            if bo(a, "non_unique", false) {
                flags += " -o";
            }
        }
        if let Some(w) = st(a, "comment")
            && f.get(4) != Some(&w)
        {
            flags += &format!(" -c {}", q(&w));
        }
        if let Some(w) = st(a, "home") {
            if (f.get(5) != Some(&w) && move_home)
                || (f
                    .get(5)
                    .map(|h| h != "/nonexistent" && h != "/dev/null")
                    .unwrap_or(true)
                    && ctx.conn.exec(&format!("test -e {}", q(&w)))?.rc != 0
                    && create_home)
            {
                flags += " -m";
            }
            if f.get(5) != Some(&w) {
                flags += &format!(" -d {}", q(&w));
            }
            if let Some(v) = st(a, "skeleton") {
                flags += &format!(" -k {}", q(&v));
            }
            if let Some(v) = st(a, "umask") {
                flags += &format!(" -K {}", q(&format!("UMASK={v}")));
            }
        }
        if let Some(w) = st(a, "group")
            && let Some(gid) = gid_of(&w)?
            && f.get(3) != Some(&gid)
        {
            flags += &format!(" -g {}", q(&w));
        }
        if let Some(w) = st(a, "shell")
            && f.get(6) != Some(&w)
        {
            flags += &format!(" -s {}", q(&w));
        }
        if let Some(v) = st(a, "login_class") {
            let cur_lc = ctx
                .conn
                .exec(&format!(
                    "awk -F: -v u={} '$1==u {{print $5}}' /etc/master.passwd",
                    q(name)
                ))?
                .stdout
                .trim()
                .to_string();
            if cur_lc != v {
                flags += &format!(" -L {}", q(&v));
            }
        }
        if a.get("groups").is_some() {
            let primary_gid = f.get(3).cloned().unwrap_or_default();
            let current = busybox_membership(ctx, name, &primary_gid)?;
            let want: Vec<String> = groups.clone();
            let diff = current.iter().any(|g| !want.contains(g))
                || want.iter().any(|g| !current.contains(g));
            let need = if append {
                want.iter().any(|g| !current.contains(g))
            } else {
                diff
            };
            if need {
                let new_groups = if append {
                    let mut all = current.clone();
                    for g in &want {
                        if !all.contains(g) {
                            all.push(g.clone());
                        }
                    }
                    all
                } else {
                    want.clone()
                };
                flags += &format!(" -G {}", q(&new_groups.join(",")));
            }
        }
        if let Some(v) = st(a, "expires") {
            let exp = v.parse::<f64>().map(|s| s.floor() as i64).unwrap_or(0);
            if exp > 0 {
                flags += &format!(" -e {exp}");
            }
        }
        if flags.is_empty() {
            // Real FreeBSD modify_user skips pw usermod when nothing differs.
        } else {
            changed = true;
            cmd += &flags;
            if !ctx.check {
                let o = ctx.conn.exec(&cmd)?;
                if o.rc != 0 {
                    return Ok(failed(&cmd, &o));
                }
                rc_last = Some(o.rc);
                out_stdout.push_str(&o.stdout);
                out_stderr.push_str(&o.stderr);
            }
        }
        let cur_pw = ctx
            .conn
            .exec(&format!(
                "awk -F: -v u={} '$1==u {{print $2}}' /etc/master.passwd",
                q(name)
            ))?
            .stdout
            .trim()
            .to_string();
        if let Some(pwval) = st(a, "password")
            && st(a, "update_password").as_deref() != Some("on_create")
            && cur_pw != pwval
        {
            changed = true;
            if !ctx.check {
                let c = format!("chpass -p {} {n}", q(&pwval));
                let o = ctx.conn.exec(&c)?;
                rc_last = Some(o.rc);
                out_stdout.push_str(&o.stdout);
                out_stderr.push_str(&o.stderr);
                if o.rc != 0 {
                    return Ok(failed(&c, &o));
                }
            }
        }
        if let Some(l) = lock {
            let locked = cur_pw.starts_with("*LOCKED*");
            if l != locked {
                changed = true;
                if !ctx.check {
                    let c = format!("pw {} {n}", if l { "lock" } else { "unlock" });
                    let o = ctx.conn.exec(&c)?;
                    rc_last = Some(o.rc);
                    out_stdout.push_str(&o.stdout);
                    out_stderr.push_str(&o.stderr);
                    if o.rc != 0 {
                        return Ok(failed(&c, &o));
                    }
                }
            }
        }
    }
    let after = getent_rec(ctx, "passwd", name)?;
    let mut out = res(changed);
    out.insert("name".into(), name.into());
    if let Some(p) = after {
        out.insert(
            "uid".into(),
            num_or(p.get(2).map(String::as_str).unwrap_or("")),
        );
        out.insert(
            "group".into(),
            num_or(p.get(3).map(String::as_str).unwrap_or("")),
        );
        out.insert(
            "comment".into(),
            p.get(4).cloned().unwrap_or_default().into(),
        );
        out.insert("home".into(), p.get(5).cloned().unwrap_or_default().into());
        out.insert("shell".into(), p.get(6).cloned().unwrap_or_default().into());
        let gid = p.get(3).cloned().unwrap_or_default();
        let mem = busybox_membership(ctx, name, &gid)?;
        out.insert("groups".into(), mem.join(",").into());
    }
    out.insert("state".into(), "present".into());
    if created {
        out.insert("system".into(), system.into());
        out.insert("create_home".into(), create_home.into());
    } else {
        out.insert("append".into(), append.into());
        out.insert("move_home".into(), move_home.into());
    }
    if a.get("password").is_some() {
        out.insert("password".into(), "NOT_LOGGING_PASSWORD".into());
    }
    if !out_stdout.is_empty() {
        out.insert("stdout".into(), out_stdout.into());
    }
    if !out_stderr.is_empty() {
        out.insert("stderr".into(), out_stderr.into());
    }
    let _ = rc_last;
    Ok(out)
}

fn freebsd_group(a: &Args, ctx: &Ctx, name: &str) -> Result<Res> {
    let absent = st(a, "state").as_deref() == Some("absent");
    let cur = getent_rec(ctx, "group", name)?;
    let mut out = res(false);
    out.insert("name".into(), name.into());
    out.insert(
        "state".into(),
        if absent { "absent" } else { "present" }.into(),
    );
    if absent {
        if cur.is_some() {
            if bo(a, "force", false) {
                let mut r =
                    fail("The force option is not supported for group deletion on this platform.");
                r.insert("name".into(), name.into());
                return Ok(r);
            }
            if !ctx.check {
                let cmd = format!("pw groupdel {}", q(name));
                let o = ctx.conn.exec(&cmd)?;
                if o.rc != 0 {
                    let mut r = fail(format!("pw groupdel: {}", o.stderr.trim()));
                    r.insert("name".into(), name.into());
                    return Ok(r);
                }
            }
            out.insert("changed".into(), true.into());
        }
        return Ok(out);
    }
    let mut cmd: Option<String> = None;
    match &cur {
        None => {
            let mut c = format!("pw groupadd {}", q(name));
            if let Some(g) = st(a, "gid") {
                c += &format!(" -g {}", q(&g));
                if bo(a, "non_unique", false) {
                    c += " -o";
                }
            }
            for (opt, key) in [("GID_MIN", "gid_min"), ("GID_MAX", "gid_max")] {
                if let Some(v) = st(a, key) {
                    c += &format!(" -K {}", q(&format!("{opt}={v}")));
                }
            }
            cmd = Some(c);
        }
        Some(f) => {
            if let Some(g) = st(a, "gid")
                && f.get(2) != Some(&g)
            {
                cmd = Some(format!(
                    "pw groupmod {} -g {}{}",
                    q(name),
                    q(&g),
                    if bo(a, "non_unique", false) {
                        " -o"
                    } else {
                        ""
                    }
                ));
            }
        }
    }
    let changed = cmd.is_some();
    if let Some(c) = &cmd
        && !ctx.check
    {
        let o = ctx.conn.exec(c)?;
        if o.rc != 0 {
            let mut r = fail(format!("pw: {}", o.stderr.trim()));
            r.insert("name".into(), name.into());
            return Ok(r);
        }
    }
    out.insert("system".into(), bo(a, "system", false).into());
    if let Some(g) = cur
        .as_ref()
        .and_then(|f| f.get(2))
        .cloned()
        .or_else(|| st(a, "gid"))
        .or_else(|| {
            if ctx.check {
                None
            } else {
                getent_rec(ctx, "group", name)
                    .ok()
                    .flatten()
                    .and_then(|f| f.get(2).cloned())
            }
        })
    {
        out.insert("gid".into(), num_or(&g));
    }
    out.insert("changed".into(), changed.into());
    Ok(out)
}

// ---------- network / vcs ----------

pub(super) fn hostname(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    let cur = ctx.conn.exec("hostname")?.stdout.trim().to_string();
    let fqdn = {
        let f = ctx
            .conn
            .exec("hostname -f 2>/dev/null")
            .map(|o| o.stdout.trim().to_string())
            .unwrap_or_default();
        if f.is_empty() { cur.clone() } else { f }
    };
    let changed = cur != name;
    if changed && !ctx.check {
        let o = ctx.conn.exec(&format!(
            "hostname {n} && echo {n} > /etc/hostname",
            n = q(&name)
        ))?;
        if o.rc != 0 {
            return Ok(fail(if o.stderr.trim().is_empty() {
                o.stdout.trim().to_string()
            } else {
                o.stderr.trim().to_string()
            }));
        }
    }
    let mut r = res(changed);
    r.insert("name".into(), name.clone().into());
    let hostname_short = name.split('.').next().unwrap_or(&name).to_string();
    let domain = fqdn
        .split_once('.')
        .map(|(_, d)| d.to_string())
        .unwrap_or_default();
    r.insert(
        "ansible_facts".into(),
        json!({
            "ansible_hostname": hostname_short,
            "ansible_nodename": name,
            "ansible_fqdn": fqdn,
            "ansible_domain": domain,
        }),
    );
    Ok(r)
}

pub(super) fn timezone(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    let mk = |changed: bool, before: &str, after: &str| -> Res {
        let mut r = res(changed);
        r.insert(
            "diff".into(),
            serde_json::json!({"before": {"name": before}, "after": {"name": after}}),
        );
        r
    };
    let linux = ctx.conn.exec("uname -s")?.stdout.trim() == "Linux";
    if linux
        && ctx
            .conn
            .exec(&format!("test -f /usr/share/zoneinfo/{}", q(&name)))?
            .rc
            != 0
    {
        return Ok(fail(format!(
            "Error message:\ngiven timezone \"{name}\" is not available"
        )));
    }
    if !linux {
        // BSD/macOS timezone path: /etc/localtime symlink under /usr/share/zoneinfo;
        // a missing /etc/localtime means UTC (real BSDTimezone assumption).
        let cur = if ctx.conn.exec("test -e /etc/localtime")?.rc != 0 {
            eprintln!("[WARNING]: Could not read /etc/localtime. Assuming UTC.");
            "UTC".to_string()
        } else {
            let target = ctx
                .conn
                .exec("readlink -f /etc/localtime 2>/dev/null")?
                .stdout
                .trim()
                .to_string();
            if let Some(rest) = target.strip_prefix("/usr/share/zoneinfo/") {
                rest.to_string()
            } else {
                "UTC".to_string()
            }
        };
        if cur == name {
            return Ok(mk(false, &cur, &cur));
        }
        if !ctx.check {
            let zonefile = format!("/usr/share/zoneinfo/{name}");
            if ctx.conn.exec(&format!("test -f {}", q(&zonefile)))?.rc != 0 {
                return Ok(fail(format!("{name} is not a recognized timezone")));
            }
            let o = ctx.conn.exec(&format!(
                "ln -s {z} /etc/localtime.ransible.tmp && mv -f /etc/localtime.ransible.tmp /etc/localtime",
                z = q(&zonefile)
            ))?;
            if o.rc != 0 {
                return Ok(fail("Could not update /etc/localtime"));
            }
        }
        return Ok(mk(true, &cur, &name));
    }
    if ctx
        .conn
        .exec("command -v timedatectl >/dev/null && timedatectl >/dev/null 2>&1")?
        .rc
        == 0
    {
        let cur = ctx
            .conn
            .exec("timedatectl show -p Timezone --value")?
            .stdout
            .trim()
            .to_string();
        if cur == name {
            return Ok(mk(false, &cur, &cur));
        }
        if !ctx.check {
            let o = ctx
                .conn
                .exec(&format!("timedatectl set-timezone {}", q(&name)))?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
            // Debian's timedated records the name in /etc/timezone; make that deterministic
            // (it is not always written before timedatectl returns)
            ctx.conn.exec(&format!(
                "test -f /etc/timezone && echo {} > /etc/timezone; true",
                q(&name)
            ))?;
        }
        return Ok(mk(true, &cur, &name));
    }
    // Debian-style: /etc/timezone holds the literal name (Ansible compares it verbatim);
    // otherwise fall back to the /etc/localtime symlink target.
    let has_file = ctx.conn.exec("test -f /etc/timezone")?.rc == 0;
    let cur = if has_file {
        ctx.conn
            .exec("cat /etc/timezone")?
            .stdout
            .trim()
            .to_string()
    } else {
        ctx.conn
            .exec("readlink -f /etc/localtime | sed 's|.*/zoneinfo/||'")?
            .stdout
            .trim()
            .to_string()
    };
    if cur == name {
        return Ok(mk(false, &cur, &cur));
    }
    if !has_file {
        let want = ctx
            .conn
            .exec(&format!(
                "readlink -f /usr/share/zoneinfo/{} | sed 's|.*/zoneinfo/||'",
                q(&name)
            ))?
            .stdout
            .trim()
            .to_string();
        if !want.is_empty() && cur == want {
            return Ok(mk(false, &cur, &cur));
        }
    }
    if !ctx.check {
        let alpine = ctx.conn.exec("test -f /etc/alpine-release")?.rc == 0;
        if alpine {
            let o = ctx.conn.exec(&format!("setup-timezone -z {}", q(&name)))?;
            if o.rc != 0 {
                return Ok(fail(if o.stderr.trim().is_empty() {
                    o.stdout.trim().to_string()
                } else {
                    o.stderr.trim().to_string()
                }));
            }
        } else {
            let o = ctx.conn.exec(&format!(
                "ln -sf /usr/share/zoneinfo/{n} /etc/localtime && echo {n} > /etc/timezone",
                n = q(&name)
            ))?;
            if o.rc != 0 {
                return Ok(fail(format!("unknown timezone {name}")));
            }
        }
    }
    Ok(mk(true, &cur, &name))
}

/// Split an authorized_keys line into (options, type, base64, comment).
fn parse_key_line(l: &str) -> Option<(String, String, String, String)> {
    let l = l.trim();
    if l.is_empty() || l.starts_with('#') {
        return None;
    }
    let is_type = |t: &str| {
        t.starts_with("ssh-") || t.starts_with("ecdsa-") || t.starts_with("sk-") || t == "rsa"
    };
    // options may contain quoted spaces: scan tokens outside quotes
    let mut idx = 0usize;
    let mut in_q = false;
    let bytes: Vec<char> = l.chars().collect();
    let mut start = 0usize;
    while idx <= bytes.len() {
        let end = idx == bytes.len() || (!in_q && bytes[idx].is_whitespace());
        if end {
            let tok: String = bytes[start..idx].iter().collect();
            if is_type(&tok) {
                let opts: String = bytes[..start].iter().collect::<String>().trim().to_string();
                let rest: String = bytes[idx..].iter().collect::<String>().trim().to_string();
                let (b64, comment) = match rest.split_once(char::is_whitespace) {
                    Some((b, c)) => (b.to_string(), c.trim().to_string()),
                    None => (rest.clone(), String::new()),
                };
                return Some((opts, tok, b64, comment));
            }
            start = idx + 1;
        } else if bytes[idx] == '"' {
            in_q = !in_q;
        }
        idx += 1;
    }
    None
}

pub(super) fn authorized_key(a: &Args, ctx: &Ctx) -> Result<Res> {
    let user = st(a, "user").ok_or_else(|| anyhow!("missing required arguments: user"))?;
    let key_arg = st(a, "key").ok_or_else(|| anyhow!("missing required arguments: key"))?;
    let exclusive = bo(a, "exclusive", false);
    let absent = st(a, "state").as_deref() == Some("absent");
    let manage_dir = bo(a, "manage_dir", true);
    let key_options = st(a, "key_options");
    let comment = st(a, "comment");
    let home = ctx
        .conn
        .exec(&format!("getent passwd {} | cut -d: -f6", q(&user)))?
        .stdout
        .trim()
        .to_string();
    if home.is_empty() {
        return Ok(fail(format!("user {user} does not exist")));
    }
    let path_arg = st(a, "path");
    let path = path_arg
        .clone()
        .unwrap_or_else(|| format!("{home}/.ssh/authorized_keys"));
    let cur = ctx
        .conn
        .get_bytes(&path)?
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    // wanted keys (one or several lines)
    let wanted: Vec<(String, String, String, String)> =
        key_arg.lines().filter_map(parse_key_line).collect();
    if wanted.is_empty() {
        return Ok(fail("invalid key specified"));
    }
    let mut lines: Vec<String> = cur.lines().map(String::from).collect();
    let mut changed = false;
    let ident = |k: &(String, String, String, String)| (k.1.clone(), k.2.clone());
    for w in &wanted {
        let pos = lines
            .iter()
            .position(|l| parse_key_line(l).is_some_and(|k| ident(&k) == ident(w)));
        if absent {
            if let Some(i) = pos {
                lines.remove(i);
                changed = true;
            }
            continue;
        }
        // the line to write: options from key_options (or the key's own), comment override
        let opts = key_options.clone().unwrap_or_else(|| w.0.clone());
        let com = comment.clone().unwrap_or_else(|| w.3.clone());
        let mut line = String::new();
        if !opts.is_empty() {
            line += &format!("{opts} ");
        }
        line += &format!("{} {}", w.1, w.2);
        if !com.is_empty() {
            line += &format!(" {com}");
        }
        match pos {
            Some(i) => {
                if lines[i].trim() != line {
                    lines[i] = line;
                    changed = true;
                }
            }
            None => {
                lines.push(line);
                changed = true;
            }
        }
    }
    if exclusive && !absent {
        let before = lines.len();
        lines.retain(|l| {
            parse_key_line(l).is_none_or(|k| wanted.iter().any(|w| ident(w) == ident(&k)))
        });
        if lines.len() != before {
            changed = true;
        }
    }
    if changed && !ctx.check {
        let new = if lines.is_empty() {
            String::new()
        } else {
            lines.join("\n") + "\n"
        };
        if manage_dir && path_arg.is_none() {
            let o = ctx.conn.exec(&format!(
                "install -d -m 700 -o {u} -g $(id -g {u}) {d}",
                u = q(&user),
                d = q(&dir_of(&path))
            ))?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
        }
        ctx.conn.put(&path, new.as_bytes(), Some("600"))?;
        ctx.conn.exec(&format!(
            "chown {u}:$(id -g {u}) {p}",
            u = q(&user),
            p = q(&path)
        ))?;
    }
    let mut r = res(changed);
    r.insert(
        "comment".into(),
        comment.map(Value::from).unwrap_or(Value::Null),
    );
    r.insert("exclusive".into(), exclusive.into());
    r.insert("follow".into(), bo(a, "follow", false).into());
    r.insert("key".into(), key_arg.into());
    r.insert(
        "key_options".into(),
        key_options.map(Value::from).unwrap_or(Value::Null),
    );
    r.insert("keyfile".into(), path.clone().into());
    r.insert("manage_dir".into(), manage_dir.into());
    r.insert(
        "path".into(),
        path_arg.map(Value::from).unwrap_or(Value::Null),
    );
    r.insert(
        "state".into(),
        if absent { "absent" } else { "present" }.into(),
    );
    r.insert("user".into(), user.into());
    r.insert(
        "validate_certs".into(),
        bo(a, "validate_certs", true).into(),
    );
    // ansible.builtin.authorized_key merges the stat result of the target file
    // when it exists (overwriting state with "file", adding owner/mode/size).
    if let Ok(o) = ctx.conn.exec(&format!(
        "stat -c '%u|%g|%U|%G|%a|%s' {p} 2>/dev/null || stat -f '%u|%g|%Su|%Sg|%Lp|%z' {p} 2>/dev/null",
        p = q(&path)
    )) && o.rc == 0
    {
        let f: Vec<&str> = o.stdout.trim().split('|').collect();
        if f.len() == 6 {
            r.insert("state".into(), "file".into());
            r.insert("uid".into(), num_or(f[0]));
            r.insert("gid".into(), num_or(f[1]));
            r.insert("owner".into(), f[2].into());
            r.insert("group".into(), f[3].into());
            let mode = if f[4].len() < 4 {
                format!("0{}", f[4])
            } else {
                f[4].to_string()
            };
            r.insert("mode".into(), mode.into());
            r.insert("size".into(), num_or(f[5]));
        }
    }
    Ok(r)
}

pub(super) fn cron(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name");
    let user = st(a, "user");
    let absent = st(a, "state").as_deref() == Some("absent");
    let env = bo(a, "env", false);
    let cron_file = st(a, "cron_file");
    let job = st(a, "job");
    let special = st(a, "special_time");
    let disabled = bo(a, "disabled", false);
    if (st(a, "insertafter").is_some() || st(a, "insertbefore").is_some()) && !env {
        return Ok(fail(
            "Insertafter and insertbefore parameters are valid only with env=yes",
        ));
    }
    if special.is_some()
        && ["minute", "hour", "day", "month", "weekday"]
            .iter()
            .any(|k| a.contains_key(*k))
    {
        return Ok(fail(
            "You must specify time and date fields or special time.",
        ));
    }
    if cron_file.is_some() && name.is_none() {
        return Ok(fail("cron_file parameter requires name"));
    }
    if env && name.is_none() {
        return Ok(fail(
            "You must specify 'name' while working with environment variables (env=yes)",
        ));
    }
    if !absent && !env && job.is_none() && name.is_some() {
        // existing job may still be updated by schedule only; a new one needs `job`
    }
    let target = cron_file.as_ref().map(|f| {
        if f.starts_with('/') {
            f.clone()
        } else {
            format!("/etc/cron.d/{f}")
        }
    });
    let uflag = user
        .as_ref()
        .map(|u| format!("-u {}", q(u)))
        .unwrap_or_default();
    let cur = match &target {
        Some(t) => ctx
            .conn
            .get_bytes(t)?
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default(),
        None => {
            ctx.conn
                .exec(&format!("crontab -l {uflag} 2>/dev/null"))?
                .stdout
        }
    };
    let mut ls: Vec<String> = cur.lines().map(String::from).collect();
    let orig = ls.clone();
    let g = |k: &str| st(a, k).unwrap_or_else(|| "*".to_string());
    let owner = user.clone().unwrap_or_else(|| "root".into());
    if env {
        let n = name.clone().unwrap();
        let value = st(a, "value");
        let prefix = format!("{n}=");
        let pos = ls.iter().position(|l| l.starts_with(&prefix));
        if absent {
            if let Some(i) = pos {
                ls.remove(i);
            }
        } else {
            let Some(v) = value else {
                return Ok(fail(
                    "You must specify 'value' while working with environment variables (env=yes)",
                ));
            };
            let decl = format!("{n}=\"{v}\"");
            match pos {
                Some(i) => ls[i] = decl,
                None => {
                    let mut at = 0usize;
                    if let Some(af) = st(a, "insertafter") {
                        match ls.iter().position(|l| l.starts_with(&format!("{af}="))) {
                            Some(i) => at = i + 1,
                            None => at = ls.len(),
                        }
                    } else if let Some(bf) = st(a, "insertbefore")
                        && let Some(i) = ls.iter().position(|l| l.starts_with(&format!("{bf}=")))
                    {
                        at = i;
                    }
                    ls.insert(at, decl);
                }
            }
        }
    } else if let Some(n) = &name {
        let marker = format!("#Ansible: {n}");
        let idx = ls.iter().position(|l| *l == marker);
        let line = {
            let sched = match &special {
                Some(sp) => format!("@{sp}"),
                None => format!(
                    "{} {} {} {} {}",
                    g("minute"),
                    g("hour"),
                    g("day"),
                    g("month"),
                    g("weekday")
                ),
            };
            let tail = if target.is_some() {
                format!("{sched} {owner}")
            } else {
                sched
            };
            let jb = job.clone();
            (tail, jb)
        };
        match (idx, absent) {
            (Some(i), true) => {
                ls.drain(i..(i + 2).min(ls.len()));
            }
            (Some(i), false) => {
                // keep the existing command when only the schedule is changed
                let existing_job = ls.get(i + 1).map(|l| {
                    let t = l.trim_start_matches('#').trim_start();
                    let skip =
                        if t.starts_with('@') { 1 } else { 5 } + usize::from(target.is_some());
                    t.split_whitespace()
                        .skip(skip)
                        .collect::<Vec<_>>()
                        .join(" ")
                });
                let Some(cmd) = line.1.clone().or(existing_job) else {
                    return Ok(fail(
                        "You must specify 'job' to install a new cron job or variable",
                    ));
                };
                let full = format!("{}{} {}", if disabled { "#" } else { "" }, line.0, cmd);
                if i + 1 < ls.len() {
                    ls[i + 1] = full;
                } else {
                    ls.push(full);
                }
            }
            (None, true) => {}
            (None, false) => {
                let Some(cmd) = line.1.clone() else {
                    return Ok(fail(
                        "You must specify 'job' to install a new cron job or variable",
                    ));
                };
                ls.push(marker);
                ls.push(format!(
                    "{}{} {}",
                    if disabled { "#" } else { "" },
                    line.0,
                    cmd
                ));
            }
        }
    }
    let changed = ls != orig;
    if changed && !ctx.check {
        if let Some(t) = &target {
            if ls.iter().all(|l| l.trim().is_empty()) {
                ctx.conn.exec(&format!("rm -f {}", q(t)))?;
            } else {
                ctx.conn
                    .put(t, (ls.join("\n") + "\n").as_bytes(), Some("644"))?;
                ctx.conn.exec(&format!("chown root:root {}", q(t)))?;
            }
        } else {
            let o = ctx.conn.exec_stdin(
                &format!("crontab {uflag} -"),
                (ls.join("\n") + "\n").as_bytes(),
            )?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
        }
    }
    let jobs: Vec<Value> = ls
        .iter()
        .filter_map(|l| l.strip_prefix("#Ansible: ").map(Value::from))
        .collect();
    let envs: Vec<Value> = ls
        .iter()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .filter_map(|l| l.split_once('=').map(|(k, _)| k.trim()))
        .filter(|k| !k.contains(' ') && !k.is_empty())
        .map(Value::from)
        .collect();
    let mut r = res(changed);
    r.insert("jobs".into(), Value::Array(jobs));
    r.insert("envs".into(), Value::Array(envs));
    Ok(r)
}

pub(super) fn service_facts(ctx: &Ctx) -> Result<Res> {
    let mut svcs = Map::new();
    let systemd = ctx
        .conn
        .exec("command -v systemctl >/dev/null && test -d /run/systemd/system")?
        .rc
        == 0;
    let freebsd = !systemd
        && ctx
            .conn
            .exec("test \"$(uname -s)\" = FreeBSD")
            .map(|o| o.rc == 0)
            .unwrap_or(false);
    if freebsd {
        let o = ctx.conn.exec("service -e")?;
        for l in o.stdout.lines() {
            let p = l.trim();
            if !p.starts_with('/') {
                continue;
            }
            let name = p.rsplit('/').next().unwrap_or(p);
            let d = ctx.conn.exec(&format!("service {} describe", q(name)))?;
            if d.rc != 0 {
                svcs.insert(name.to_string(), json!({"status": "unknown"}));
                continue;
            }
            let mut m = Map::new();
            m.insert("description".into(), d.stdout.into());
            let st = ctx.conn.exec(&format!("service {} status", q(name)))?;
            if st.rc == 0 {
                m.insert("status".into(), "running".into());
                // ansible-core 2.22's FreeBSDScanService checks stdout[0] (a
                // single char) against the pid regex, so the match never
                // succeeds and pid is always 'N/A' when running.
                m.insert("pid".into(), "N/A".into());
            } else if st.rc == 1
                && st
                    .stdout
                    .lines()
                    .next()
                    .is_some_and(|l| l.contains("is not running"))
            {
                m.insert("status".into(), "stopped".into());
            } else {
                m.insert("status".into(), "unknown".into());
            }
            svcs.insert(name.to_string(), Value::Object(m));
        }
    } else if systemd {
        let o = ctx
            .conn
            .exec("systemctl list-units --no-pager --no-legend --all --type=service")?;
        for l in o.stdout.lines() {
            let l = l.trim_start_matches(|c: char| !c.is_alphanumeric());
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 4 {
                continue;
            }
            let state = match f[3] {
                "running" => "running",
                "exited" | "dead" => "stopped",
                s => s,
            };
            let name = f[0].to_string();
            let en = ctx
                .conn
                .exec(&format!("systemctl is-enabled {} 2>/dev/null", q(&name)))?
                .stdout
                .trim()
                .to_string();
            svcs.insert(name.clone(), json!({"name": name, "state": state, "status": if en.is_empty() { "unknown".into() } else { en }, "source": "systemd"}));
        }
    } else {
        let o = ctx.conn.exec("for s in /etc/init.d/*; do [ -x \"$s\" ] && n=$(basename $s) && { service $n status >/dev/null 2>&1 && echo \"$n running\" || echo \"$n stopped\"; }; done")?;
        for l in o.stdout.lines() {
            let mut it = l.split_whitespace();
            if let (Some(n), Some(s)) = (it.next(), it.next()) {
                svcs.insert(
                    n.to_string(),
                    json!({"name": n, "state": s, "source": "sysv"}),
                );
            }
        }
    }
    let mut f = Map::new();
    f.insert("services".into(), Value::Object(svcs));
    let mut r = res(false);
    r.insert("ansible_facts".into(), Value::Object(f));
    Ok(r)
}

pub(super) fn sysrc(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || name.is_empty() {
        return Ok(fail(
            "Name may only contain alpha-numeric and underscore characters".to_string(),
        ));
    }
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let path = st(a, "path").unwrap_or_else(|| "/etc/rc.conf".into());
    let delim = st(a, "delim").unwrap_or_else(|| " ".into());
    let jail = st(a, "jail");
    let base = {
        let mut c = format!("sysrc -f {}", q(&path));
        if let Some(j) = &jail {
            c.push_str(&format!(" -j {}", q(j)));
        }
        c
    };
    let get = |ctx: &Ctx| -> Result<Option<String>> {
        if ctx.conn.exec(&format!("test -f {}", q(&path)))?.rc != 0 {
            return Ok(None);
        }
        let o = ctx.conn.exec(&format!("{base} -v -n {}", q(&name)))?;
        if o.stderr.contains("unknown variable") {
            return Ok(None);
        }
        let prefix = format!("{path}: ");
        if let Some(rest) = o.stdout.strip_prefix(&prefix) {
            return Ok(Some(rest.trim_end_matches('\n').to_string()));
        }
        Ok(None)
    };
    let mut changed = false;
    let cur = get(ctx)?;
    let mut value = cur.clone();
    match state.as_str() {
        "absent" => {
            if cur.is_some() {
                changed = true;
                if !ctx.check {
                    let o = ctx.conn.exec(&format!("{base} -x {}", q(&name)))?;
                    if o.stderr.contains("Permission denied") {
                        return Ok(fail(format!("Permission denied for {path}")));
                    }
                }
                value = None;
            }
        }
        "present" => {
            if let Some(want) = st(a, "value")
                && cur.as_deref() != Some(want.as_str())
            {
                changed = true;
                if !ctx.check {
                    let o = ctx
                        .conn
                        .exec(&format!("{base} {}", q(&format!("{name}={want}"))))?;
                    if o.stderr.contains("Permission denied") {
                        return Ok(fail(format!("Permission denied for {path}")));
                    }
                }
                value = Some(want);
            }
        }
        "value_present" | "value_absent" => {
            if let Some(want) = st(a, "value") {
                let parts: Vec<&str> = cur
                    .as_deref()
                    .map(|v| v.split(delim.as_str()).collect())
                    .unwrap_or_default();
                let has = parts.contains(&want.as_str());
                if state == "value_present" && !has {
                    changed = true;
                    if !ctx.check {
                        let o = ctx
                            .conn
                            .exec(&format!("{base} {}", q(&format!("{name}+={delim}{want}"))))?;
                        if o.stderr.contains("Permission denied") {
                            return Ok(fail(format!("Permission denied for {path}")));
                        }
                    }
                } else if state == "value_absent" && has {
                    changed = true;
                    if !ctx.check {
                        let o = ctx
                            .conn
                            .exec(&format!("{base} {}", q(&format!("{name}-={delim}{want}"))))?;
                        if o.stderr.contains("Permission denied") {
                            return Ok(fail(format!("Permission denied for {path}")));
                        }
                    }
                }
                value = Some(want);
            } else {
                value = cur.clone();
            }
        }
        other => {
            return Ok(fail(format!(
                "value of state must be one of: absent, present, value_present, value_absent, got: {other}"
            )));
        }
    }
    let mut r = res(changed);
    r.insert(
        "value".into(),
        value.map(Value::from).unwrap_or(Value::Null),
    );
    Ok(r)
}

pub(super) fn getent(a: &Args, ctx: &Ctx) -> Result<Res> {
    let db = st(a, "database").ok_or_else(|| anyhow!("missing database"))?;
    let key = st(a, "key").unwrap_or_default();
    let split = st(a, "split").unwrap_or_else(|| ":".into());
    let o = ctx.conn.exec(&format!("getent {} {}", q(&db), q(&key)))?;
    if o.rc != 0 {
        return Ok(if bo(a, "fail_key", true) {
            fail("One or more supplied key could not be found in the database.".to_string())
        } else {
            res(false)
        });
    }
    let mut m = Map::new();
    for l in o.stdout.lines() {
        let f: Vec<Value> = l
            .split(split.as_str())
            .map(|x| Value::String(x.to_string()))
            .collect();
        if let Some(k) = f.first().and_then(|k| k.as_str()) {
            m.insert(k.to_string(), Value::Array(f[1..].to_vec()));
        }
    }
    let mut facts = Map::new();
    facts.insert(format!("getent_{db}"), Value::Object(m));
    let mut r = res(false);
    r.insert("ansible_facts".into(), Value::Object(facts));
    Ok(r)
}

pub(super) fn locale_gen(a: &Args, ctx: &Ctx) -> Result<Res> {
    let names = list(a, "name");
    if names.is_empty() {
        return Ok(fail("missing required arguments: name"));
    }
    let absent = st(a, "state").as_deref() == Some("absent");
    // ansible community.general.locale_gen: glibc mechanism with /etc/locale.gen
    if ctx.conn.exec("test -f /etc/locale.gen")?.rc != 0 {
        return Ok(fail(
            "/etc/locale.gen is missing. Is the package \"locales\" installed?",
        ));
    }
    let normalize = |x: &str| -> String {
        let mut s = x.trim().to_lowercase();
        for (from, to) in [
            (".utf8", ".utf-8"),
            (".eucjp", ".euc-jp"),
            (".iso885915", ".iso-8859-15"),
            (".cp1251", ".cp1251"),
            (".koi8r", ".koi8-r"),
            (".armscii8", ".armscii-8"),
            (".euckr", ".euc-kr"),
            (".gbk", ".gbk"),
            (".gb18030", ".gb18030"),
            (".euctw", ".euc-tw"),
        ] {
            s = s.replace(from, to);
        }
        s
    };
    let locale_out = ctx.conn.exec("locale -a")?.stdout;
    let installed: Vec<String> = locale_out.lines().map(normalize).collect();
    let supported = ctx
        .conn
        .exec("cat /usr/share/i18n/SUPPORTED 2>/dev/null || cat /usr/local/share/i18n/SUPPORTED 2>/dev/null")?
        .stdout;
    let supp_locales: Vec<String> = supported
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(String::from))
        .collect();
    let mut not_found = vec![];
    for n in &names {
        let nn = normalize(n);
        if !installed.contains(&nn) && !supp_locales.iter().any(|x| normalize(x) == nn) {
            not_found.push(n.clone());
        }
    }
    if !not_found.is_empty() {
        let mut r = fail(format!(
            "The following locales you have entered are not available on your system: {}",
            not_found.join(", ")
        ));
        let inner = json!({
            "mechanism": "glibc",
            "name": names,
            "ubuntu_mode": false,
        });
        r.insert("mechanism".into(), "glibc".into());
        r.insert("name".into(), json!(names));
        r.insert("ubuntu_mode".into(), false.into());
        r.insert("output".into(), inner.clone());
        r.insert("vars".into(), inner);
        return Ok(r);
    }
    let all_present = names.iter().all(|n| {
        let nn = normalize(n);
        installed.contains(&nn)
    });
    // Community.general's StateModuleHelper skips apply_change in check mode,
    // leaving changed=false (observed on Debian/Ubuntu).
    if ctx.check {
        let mut r = res(false);
        r.insert("mechanism".into(), "glibc".into());
        r.insert("name".into(), json!(names));
        r.insert("ubuntu_mode".into(), false.into());
        return Ok(r);
    }
    let have = if absent { !all_present } else { all_present };
    let mut changed = false;
    if !have {
        changed = true;
        for name in &names {
            let escaped = name.replace('.', "\\.");
            let cmd = if absent {
                format!(
                    "sed -i 's/^{n}/# {n}/' /etc/locale.gen && locale-gen",
                    n = escaped
                )
            } else {
                format!(
                    "(grep -qE '^# *{n}' /etc/locale.gen && sed -i -E 's/^# *({n})/\\1/' /etc/locale.gen || grep -qE '^{n}' /etc/locale.gen || echo '{full} UTF-8' >> /etc/locale.gen) && locale-gen",
                    n = escaped,
                    full = name.trim_end_matches(" UTF-8")
                )
            };
            let o = ctx.conn.exec(&cmd)?;
            if o.rc != 0 {
                return Ok(fail(format!("locale-gen failed: {}", o.stderr.trim())));
            }
        }
    }
    let mut r = res(changed);
    r.insert("mechanism".into(), "glibc".into());
    r.insert("name".into(), json!(names));
    r.insert("ubuntu_mode".into(), false.into());
    Ok(r)
}

/// `systemctl show <unit>` as a dict of strings (the `status` result of the systemd module).
fn systemd_status(ctx: &Ctx, scope: &str, unit: &str) -> Value {
    let o = ctx
        .conn
        .exec(&format!("systemctl{scope} show {}", q(unit)))
        .ok();
    let mut m = Map::new();
    if let Some(o) = o {
        let mut last: Option<String> = None;
        for l in o.stdout.lines() {
            if let Some((k, v)) = l.split_once('=')
                && !k.is_empty()
                && k.chars().all(|c| c.is_ascii_alphanumeric())
            {
                m.insert(k.to_string(), Value::String(v.to_string()));
                last = Some(k.to_string());
            } else if let Some(k) = &last
                && let Some(Value::String(s)) = m.get_mut(k)
            {
                s.push('\n');
                s.push_str(l);
            }
        }
    }
    Value::Object(m)
}

pub(super) fn systemd(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st_any(a, &["name", "service", "unit"]);
    let scope = match st(a, "scope").as_deref() {
        Some("user") => " --user",
        Some("global") => " --global",
        _ => "",
    };
    let sc = if scope == " --global" { "" } else { scope };
    let mut changed = false;
    let mut r = res(false);
    // daemon-reload/reexec first (never reports a change by itself)
    for (key, cmd) in [
        ("daemon_reexec", "daemon-reexec"),
        ("daemon_reload", "daemon-reload"),
    ] {
        if bo(a, key, false) && !ctx.check {
            let o = ctx.conn.exec(&format!("systemctl{sc} {cmd}"))?;
            if o.rc != 0 {
                return Ok(fail(format!(
                    "failure {} during {}: {}",
                    o.rc,
                    cmd.replace('-', "_"),
                    o.stderr.trim()
                )));
            }
        }
    }
    let Some(unit) = name else {
        if !(bo(a, "daemon_reload", false) || bo(a, "daemon_reexec", false)) {
            return Ok(fail("missing required arguments: name"));
        }
        r.insert("name".into(), Value::Null);
        r.insert("status".into(), Value::Object(Map::new()));
        return Ok(r);
    };
    let u = q(&unit);
    let show = |key: &str| -> String {
        ctx.conn
            .exec(&format!("systemctl{sc} show -p {key} --value {u}"))
            .map(|o| o.stdout.trim().to_string())
            .unwrap_or_default()
    };
    let loaded = show("LoadState");
    if loaded == "not-found"
        && (a.contains_key("state") || a.contains_key("enabled") || a.contains_key("masked"))
    {
        // masking an unknown unit is allowed to fail the same way; otherwise Ansible reports this
        if !(bo(a, "masked", false)) {
            return Ok(fail(format!(
                "Could not find the requested service {unit}: host"
            )));
        }
    }
    let nb = if bo(a, "no_block", false) {
        " --no-block"
    } else {
        ""
    };
    let force = if bo(a, "force", false) {
        " --force"
    } else {
        ""
    };
    if let Some(m) = a.get("masked").and_then(loose_bool) {
        let is_masked = show("UnitFileState") == "masked" || show("LoadState") == "masked";
        if m != is_masked {
            changed = true;
            if !ctx.check {
                let o = ctx.conn.exec(&format!(
                    "systemctl{scope} {} {u}",
                    if m { "mask" } else { "unmask" }
                ))?;
                if o.rc != 0 {
                    return Ok(fail(format!(
                        "Failed to {} the service ({unit}): {}",
                        if m { "mask" } else { "unmask" },
                        o.stderr.trim()
                    )));
                }
            }
        }
    }
    if let Some(en) = a.get("enabled").and_then(loose_bool) {
        let ufs = show("UnitFileState");
        let cur = matches!(
            ufs.as_str(),
            "enabled" | "enabled-runtime" | "static" | "alias" | "indirect" | "generated"
        );
        // static/indirect units cannot be toggled; Ansible treats them as already enabled
        if en != cur && !(ufs == "masked") {
            changed = true;
            if !ctx.check {
                let o = ctx.conn.exec(&format!(
                    "systemctl{scope} {}{force} {u}",
                    if en { "enable" } else { "disable" }
                ))?;
                if o.rc != 0 {
                    return Ok(fail(format!(
                        "Unable to {} service {unit}: {}{}",
                        if en { "enable" } else { "disable" },
                        o.stdout.trim(),
                        o.stderr.trim()
                    )));
                }
            }
        }
    }
    if let Some(state) = st(a, "state") {
        let astate = show("ActiveState");
        let active = astate == "active" || astate == "activating";
        let act = match state.as_str() {
            "started" if !active => Some(("start", "start")),
            "stopped" if active || astate == "deactivating" => Some(("stop", "stop")),
            // restarted/reloaded on a stopped unit just start it (and report `started`)
            "restarted" | "reloaded" if !active => Some(("start", "start")),
            "restarted" => Some(("restart", "restart")),
            "reloaded" => Some(("reload", "reload")),
            "started" | "stopped" => None,
            other => {
                return Ok(fail(format!(
                    "value of state must be one of: reloaded, restarted, started, stopped, got: {other}"
                )));
            }
        };
        if let Some((cmd, word)) = act {
            changed = true;
            if !ctx.check {
                let o = ctx.conn.exec(&format!("systemctl{scope} {cmd}{nb} {u}"))?;
                if o.rc != 0 {
                    return Ok(fail(format!(
                        "Unable to {word} service {unit}: {}{}",
                        o.stdout.trim(),
                        o.stderr.trim()
                    )));
                }
            }
        }
        let shown = if matches!(state.as_str(), "restarted" | "reloaded") {
            "started".to_string()
        } else {
            state
        };
        r.insert("state".into(), shown.into());
    }
    if let Some(en) = a.get("enabled").and_then(loose_bool) {
        r.insert("enabled".into(), en.into());
    }
    r.insert("name".into(), unit.clone().into());
    r.insert("status".into(), systemd_status(ctx, sc, &unit));
    r.insert("changed".into(), changed.into());
    Ok(r)
}
