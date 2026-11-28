//! Built-in modules: sysmisc.
#![allow(unused_imports)]
use super::*;

// ---------- repos / firewall / system ----------

pub(super) fn yum_repository(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    let file = st(a, "file").unwrap_or_else(|| name.clone());
    let path = format!("/etc/yum.repos.d/{file}.repo");
    if st(a, "state").as_deref() == Some("absent") {
        let ex = run_sh(ctx, &format!("test -e {}", q(&path)))?.rc == 0;
        if ex && !ctx.check {
            run_sh(ctx, &format!("rm -f {}", q(&path)))?;
        }
        return Ok(res(ex));
    }
    let mut t = format!(
        "[{name}]\nname={}\n",
        st(a, "description").unwrap_or_else(|| name.clone())
    );
    for k in [
        "baseurl",
        "mirrorlist",
        "metalink",
        "gpgkey",
        "exclude",
        "includepkgs",
        "proxy",
        "sslverify",
        "priority",
        "module_hotfixes",
    ] {
        if let Some(v) = a.get(k).filter(|v| !v.is_null()) {
            let s = match v {
                Value::Array(arr) => arr
                    .iter()
                    .map(|x| x.as_str().unwrap_or("").to_string())
                    .collect::<Vec<_>>()
                    .join(" "),
                Value::Bool(b) => (if *b { "1" } else { "0" }).into(),
                Value::String(s) => s.clone(),
                o => o.to_string(),
            };
            t += &format!("{k}={s}\n");
        }
    }
    for (k, d) in [("enabled", true), ("gpgcheck", true)] {
        let v = a.get(k).and_then(crate::playbook::loose_bool).unwrap_or(d);
        t += &format!("{k}={}\n", if v { 1 } else { 0 });
    }
    put_content(a, ctx, &path, t.as_bytes())
}

pub(super) fn alternatives(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    let path = st(a, "path").ok_or_else(|| anyhow!("missing path"))?;
    let cur = run_sh(
        ctx,
        &format!(
            "update-alternatives --query {} 2>/dev/null | sed -n 's/^Value: //p'",
            q(&name)
        ),
    )?
    .stdout
    .trim()
    .to_string();
    if cur == path {
        return Ok(res(false));
    }
    if !ctx.check {
        let cmd = match (st(a, "link"), st(a, "priority")) {
            (Some(l), p) => format!(
                "update-alternatives --install {} {} {} {} && update-alternatives --set {} {}",
                q(&l),
                q(&name),
                q(&path),
                p.unwrap_or_else(|| "50".into()),
                q(&name),
                q(&path)
            ),
            _ => format!("update-alternatives --set {} {}", q(&name), q(&path)),
        };
        if let Some(f) = ok_or_fail(run_sh(ctx, &cmd)?, "update-alternatives") {
            return Ok(f);
        }
    }
    Ok(res(true))
}

pub(super) fn mount(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st(a, "path").ok_or_else(|| anyhow!("missing path"))?;
    let state = st(a, "state").ok_or_else(|| anyhow!("missing state"))?;
    let fstab = st(a, "fstab").unwrap_or_else(|| "/etc/fstab".into());
    let mut changed = false;
    let mounted = run_sh(ctx, &format!("findmnt -n {} >/dev/null 2>&1", q(&path)))?.rc == 0;
    if matches!(
        state.as_str(),
        "present" | "mounted" | "absent" | "unmounted"
    ) && state != "unmounted"
    {
        let old = read_text(ctx, &fstab, true)?;
        let mut ls: Vec<String> = old
            .clone()
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect();
        let idx = ls.iter().position(|l| {
            !l.trim_start().starts_with('#') && l.split_whitespace().nth(1) == Some(path.as_str())
        });
        if state == "absent" {
            if let Some(i) = idx {
                ls.remove(i);
            }
        } else {
            let line = format!(
                "{} {} {} {} {} {}",
                st(a, "src").ok_or_else(|| anyhow!("missing src"))?,
                path,
                st(a, "fstype").ok_or_else(|| anyhow!("missing fstype"))?,
                st(a, "opts").unwrap_or_else(|| "defaults".into()),
                st(a, "dump").unwrap_or_else(|| "0".into()),
                st(a, "passno").unwrap_or_else(|| "0".into())
            );
            match idx {
                Some(i) => ls[i] = line,
                None => ls.push(line),
            }
        }
        let new = ls.join("\n") + "\n";
        if old.as_deref() != Some(new.as_str()) {
            changed = true;
            if !ctx.check {
                ctx.conn.put(&fstab, new.as_bytes(), None)?;
            }
        }
    }
    let act = match (state.as_str(), mounted) {
        ("mounted", false) => Some(format!("mkdir -p {p} && mount {p}", p = q(&path))),
        ("unmounted" | "absent", true) => Some(format!("umount {}", q(&path))),
        ("remounted", _) => Some(format!("mount -o remount {}", q(&path))),
        _ => None,
    };
    if let Some(c) = act {
        changed = true;
        if !ctx.check
            && let Some(f) = ok_or_fail(run_sh(ctx, &c)?, "mount")
        {
            return Ok(f);
        }
    }
    Ok(res(changed))
}

pub(super) fn firewalld(a: &Args, ctx: &Ctx) -> Result<Res> {
    let state = st(a, "state").unwrap_or_else(|| "enabled".into());
    let zone = st(a, "zone")
        .map(|z| format!(" --zone={z}"))
        .unwrap_or_default();
    let (kind, item) = if let Some(s) = st(a, "service") {
        ("service", s)
    } else if let Some(p) = st(a, "port") {
        ("port", p)
    } else if let Some(r) = st(a, "rich_rule") {
        ("rich-rule", r)
    } else {
        return Ok(fail("one of service, port or rich_rule is required"));
    };
    let query = run_sh(
        ctx,
        &format!("firewall-cmd{zone} --query-{kind}={}", q(&item)),
    )?;
    let on = query.rc == 0;
    if on == (state == "enabled") {
        return Ok(res(false));
    }
    if !ctx.check {
        let verb = if state == "enabled" { "add" } else { "remove" };
        if bo(a, "permanent", false)
            && let Some(f) = ok_or_fail(
                run_sh(
                    ctx,
                    &format!(
                        "firewall-cmd --permanent{zone} --{verb}-{kind}={}",
                        q(&item)
                    ),
                )?,
                "firewall-cmd",
            )
        {
            return Ok(f);
        }
        if (bo(a, "immediate", false) || !bo(a, "permanent", false))
            && let Some(f) = ok_or_fail(
                run_sh(
                    ctx,
                    &format!("firewall-cmd{zone} --{verb}-{kind}={}", q(&item)),
                )?,
                "firewall-cmd",
            )
        {
            return Ok(f);
        }
    }
    Ok(res(true))
}

pub(super) fn ufw(a: &Args, ctx: &Ctx) -> Result<Res> {
    let mut changed = false;
    let status = run_sh(ctx, "ufw status verbose")?.stdout;
    if let Some(st_) = st(a, "state") {
        let active = status.contains("Status: active");
        let (want_active, cmd) = match st_.as_str() {
            "enabled" => (true, "ufw --force enable"),
            "disabled" => (false, "ufw disable"),
            "reset" => (false, "ufw --force reset"),
            _ => (active, "ufw reload"),
        };
        if st_ == "reset" || st_ == "reloaded" || want_active != active {
            changed = true;
            if !ctx.check
                && let Some(f) = ok_or_fail(run_sh(ctx, cmd)?, "ufw")
            {
                return Ok(f);
            }
        }
    }
    if let Some(p) = st(a, "policy") {
        let dir = st(a, "direction").unwrap_or_else(|| "incoming".into());
        let have = status
            .lines()
            .find(|l| l.starts_with("Default:"))
            .unwrap_or("")
            .to_lowercase();
        if !have.contains(&format!("{} ({dir})", p.to_lowercase())) {
            changed = true;
            if !ctx.check {
                run_sh(ctx, &format!("ufw default {} {}", q(&p), q(&dir)))?;
            }
        }
    }
    if let Some(rule) = st(a, "rule") {
        let mut cmd = String::from("ufw");
        if bo(a, "delete", false) {
            cmd += " delete";
        }
        cmd += &format!(" {rule}");
        if let Some(d) = st(a, "direction") {
            cmd += &format!(" {d}");
        }
        if let Some(i) = st(a, "interface") {
            cmd += &format!(" on {i}");
        }
        cmd += &format!(" from {}", st(a, "from_ip").unwrap_or_else(|| "any".into()));
        if let Some(fp) = st(a, "from_port") {
            cmd += &format!(" port {fp}");
        }
        cmd += &format!(" to {}", st(a, "to_ip").unwrap_or_else(|| "any".into()));
        if let Some(port) = st(a, "port").or_else(|| st(a, "to_port")) {
            cmd += &format!(" port {port}");
        }
        if let Some(pr) = st(a, "proto") {
            cmd += &format!(" proto {pr}");
        }
        if ctx.check {
            return Ok(res(true));
        }
        let o = run_sh(ctx, &format!("{cmd} 2>&1"))?;
        if let Some(f) = ok_or_fail(o.clone(), "ufw") {
            return Ok(f);
        }
        if !o.stdout.contains("existing")
            && !o.stdout.contains("Could not delete non-existent")
            && !o.stdout.contains("Skipping")
        {
            changed = true;
        }
    }
    Ok(res(changed))
}

pub(super) fn rpm_key(a: &Args, ctx: &Ctx) -> Result<Res> {
    let key = st(a, "key").ok_or_else(|| anyhow!("missing key"))?;
    if let Some(fp) = st(a, "fingerprint") {
        let fp = fp.replace(' ', "").to_lowercase();
        if run_sh(
            ctx,
            &format!(
                "rpm -q gpg-pubkey --qf '%{{version}}\\n' | grep -qi {}",
                q(&fp[fp.len().saturating_sub(8)..])
            ),
        )?
        .rc == 0
        {
            return Ok(res(false));
        }
    }
    if ctx.check {
        return Ok(res(true));
    }
    if let Some(f) = ok_or_fail(
        run_sh(ctx, &format!("rpm --import {}", q(&key)))?,
        "rpm --import",
    ) {
        return Ok(f);
    }
    Ok(res(true))
}

pub(super) fn modprobe(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    let absent = st(a, "state").as_deref() == Some("absent");
    let loaded = run_sh(
        ctx,
        &format!(
            "lsmod | awk '{{print $1}}' | grep -qx {}",
            q(&name.replace('-', "_"))
        ),
    )?
    .rc == 0;
    if loaded == !absent {
        return Ok(res(false));
    }
    if !ctx.check {
        let cmd = if absent {
            format!("modprobe -r {}", q(&name))
        } else {
            format!(
                "modprobe {} {}",
                q(&name),
                st(a, "params").unwrap_or_default()
            )
        };
        if let Some(f) = ok_or_fail(run_sh(ctx, &cmd)?, "modprobe") {
            return Ok(f);
        }
    }
    Ok(res(true))
}

pub(super) fn selinux(a: &Args, ctx: &Ctx) -> Result<Res> {
    let state = st(a, "state").unwrap_or_default();
    let cfg = "/etc/selinux/config";
    let old = read_text(ctx, cfg, true)?;
    let text = old.clone().unwrap_or_default();
    let mut ls: Vec<String> = text.lines().map(String::from).collect();
    if let Some(i) = ls.iter().position(|l| l.starts_with("SELINUX=")) {
        ls[i] = format!("SELINUX={state}");
    } else {
        ls.push(format!("SELINUX={state}"));
    }
    let new = ls.join("\n") + "\n";
    let mut r = write_text(a, ctx, cfg, old.as_deref(), &new, res(false))?;
    if !ctx.check && state != "disabled" {
        let _ = run_sh(
            ctx,
            &format!("setenforce {}", if state == "enforcing" { 1 } else { 0 }),
        );
    }
    let _ = &mut r;
    Ok(r)
}

pub(super) fn git_config(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    let scope = st(a, "scope").unwrap_or_else(|| "global".into());
    let repo = st(a, "repo")
        .map(|r| format!("-C {} ", q(&r)))
        .unwrap_or_default();
    let flag = if scope == "file" {
        format!("--file {}", q(&st(a, "file").unwrap_or_default()))
    } else {
        format!("--{scope}")
    };
    let cur = run_sh(ctx, &format!("git {repo}config {flag} --get {}", q(&name)))?
        .stdout
        .trim()
        .to_string();
    if st(a, "state").as_deref() == Some("absent") {
        if cur.is_empty() {
            return Ok(res(false));
        }
        if !ctx.check {
            run_sh(
                ctx,
                &format!("git {repo}config {flag} --unset {}", q(&name)),
            )?;
        }
        return Ok(res(true));
    }
    let value = st(a, "value").unwrap_or_default();
    if cur == value {
        return Ok(res(false));
    }
    if !ctx.check
        && let Some(f) = ok_or_fail(
            run_sh(
                ctx,
                &format!("git {repo}config {flag} {} {}", q(&name), q(&value)),
            )?,
            "git config",
        )
    {
        return Ok(f);
    }
    let _ = apply_attrs;
    Ok(res(true))
}
