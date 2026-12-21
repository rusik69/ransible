//! Built-in modules: sysmisc.
#![allow(unused_imports)]
use super::*;
use crate::playbook::loose_bool;
use serde_json::json;

fn mode_s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        o => o.to_string(),
    }
}

// ---------- repos / firewall / system ----------

pub(super) fn yum_repository(a: &Args, ctx: &Ctx) -> Result<Res> {
    const BOOLS: &[&str] = &[
        "async",
        "countme",
        "enabled",
        "enablegroups",
        "gpgcheck",
        "keepalive",
        "module_hotfixes",
        "protect",
        "repo_gpgcheck",
        "s3_enabled",
        "skip_if_unavailable",
        "ssl_check_cert_permissions",
        "sslverify",
    ];
    /// Options written verbatim as `key = value` (documented by Ansible, no special handling).
    const PASSTHROUGH: &[&str] = &[
        "bandwidth",
        "cost",
        "deltarpm_percentage",
        "failovermethod",
        "ip_resolve",
        "metadata_expire",
        "metalink",
        "mirrorlist",
        "proxy",
        "proxy_password",
        "proxy_username",
        "sslcacert",
        "sslclientcert",
        "sslclientkey",
    ];
    let _ = PASSTHROUGH;
    const NEWLINE_LISTS: &[&str] = &["baseurl", "gpgkey"];
    const SPACE_LISTS: &[&str] = &["exclude", "includepkgs"];
    const NOT_OPTIONS: &[&str] = &[
        "name",
        "description",
        "file",
        "reposdir",
        "state",
        "mode",
        "owner",
        "group",
        "seuser",
        "serole",
        "setype",
        "selevel",
        "unsafe_writes",
        "attributes",
        "attr",
    ];
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let reposdir = st(a, "reposdir").unwrap_or_else(|| "/etc/yum.repos.d".into());
    if run_sh(ctx, &format!("test -d {}", q(&reposdir)))?.rc != 0 {
        return Ok(fail(format!("Repo directory '{reposdir}' does not exist.")));
    }
    let file = st(a, "file").unwrap_or_else(|| name.clone());
    let path = format!("{}/{file}.repo", reposdir.trim_end_matches('/'));
    // existing sections of the file: name -> option -> value (RawConfigParser semantics)
    let old_text = ctx
        .conn
        .get_bytes(&path)?
        .map(|b| String::from_utf8_lossy(&b).into_owned());
    let mut sections: std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<String, String>,
    > = Default::default();
    if let Some(t) = &old_text {
        let mut cur: Option<String> = None;
        let mut last_key: Option<String> = None;
        for l in t.lines() {
            let tl = l.trim();
            if tl.starts_with('[') && tl.ends_with(']') {
                let n = tl[1..tl.len() - 1].to_string();
                sections.entry(n.clone()).or_default();
                cur = Some(n);
                last_key = None;
            } else if tl.is_empty() || tl.starts_with('#') || tl.starts_with(';') {
                continue;
            } else if (l.starts_with(' ') || l.starts_with('\t')) && last_key.is_some() {
                if let (Some(c), Some(k)) = (&cur, &last_key)
                    && let Some(v) = sections.get_mut(c).and_then(|s| s.get_mut(k))
                {
                    v.push('\n');
                    v.push_str(tl);
                }
            } else if let (Some(c), Some((k, v))) = (&cur, tl.split_once(['=', ':'])) {
                let k = k.trim().to_lowercase();
                sections
                    .get_mut(c)
                    .unwrap()
                    .insert(k.clone(), v.trim().to_string());
                last_key = Some(k);
            }
        }
    }
    let dump =
        |s: &std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>| {
            let mut out = String::new();
            for (sec, opts) in s {
                out += &format!("[{sec}]\n");
                for (k, v) in opts {
                    out += &format!("{k} = {v}\n");
                }
                out.push('\n');
            }
            out
        };
    let before = dump(&sections);
    let absent = st(a, "state").as_deref() == Some("absent");
    let mut deprecations: Vec<Value> = vec![];
    sections.remove(&name);
    if !absent {
        let mut opts: std::collections::BTreeMap<String, String> = Default::default();
        if let Some(d) = st(a, "description") {
            opts.insert("name".into(), d);
        }
        for (k, v) in a {
            if NOT_OPTIONS.contains(&k.as_str()) || v.is_null() || k.starts_with('_') {
                continue;
            }
            let val = if BOOLS.contains(&k.as_str()) {
                let b = loose_bool(v).unwrap_or(false);
                (if b { "1" } else { "0" }).to_string()
            } else if NEWLINE_LISTS.contains(&k.as_str()) {
                match v {
                    Value::Array(l) => l
                        .iter()
                        .map(|x| x.as_str().unwrap_or("").to_string())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    o => mode_s(o),
                }
            } else if SPACE_LISTS.contains(&k.as_str()) {
                match v {
                    Value::Array(l) => l
                        .iter()
                        .map(|x| x.as_str().unwrap_or("").to_string())
                        .collect::<Vec<_>>()
                        .join(" "),
                    o => mode_s(o),
                }
            } else {
                match v {
                    Value::String(s) => s.clone(),
                    o => o.to_string(),
                }
            };
            if [
                "deltarpm_metadata_percentage",
                "gpgcakey",
                "http_caching",
                "keepalive",
                "metadata_expire_filter",
                "mirrorlist_expire",
                "protect",
                "ssl_check_cert_permissions",
                "ui_repoid_vars",
            ]
            .contains(&k.as_str())
            {
                deprecations.push(json!({
                    "msg": format!("'{k}' parameter is deprecated as it has no effect with dnf as an underlying package manager."),
                    "collection_name": "ansible.builtin",
                    "version": "2.22",
                    "deprecator": {"resolved_name": "ansible.builtin.yum_repository", "type": "module"},
                }));
            }
            opts.insert(k.clone(), val);
        }
        sections.insert(name.clone(), opts);
    }
    let after = dump(&sections);
    let mut changed = before != after;
    if changed && !ctx.check {
        if sections.is_empty() {
            run_sh(ctx, &format!("rm -f {}", q(&path)))?;
        } else {
            ctx.conn.put(&path, after.as_bytes(), None)?;
        }
    }
    if !ctx.check || old_text.is_some() {
        changed |= apply_attrs(a, ctx, &path)?;
    }
    let mut r = res(changed);
    if !deprecations.is_empty() {
        r.insert("deprecations".into(), Value::Array(deprecations));
    }
    r.insert(
        "diff".into(),
        json!({"before_header": path, "before": before, "after_header": path, "after": after}),
    );
    r.insert("repo".into(), name.into());
    r.insert(
        "state".into(),
        if absent { "absent" } else { "present" }.into(),
    );
    Ok(r)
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
    if matches!(state.as_str(), "present" | "mounted" | "remounted") && st(a, "src").is_none() {
        return Ok(fail(format!(
            "state is {state} but all of the following are missing: src"
        )));
    }
    let fstab = st(a, "fstab").unwrap_or_else(|| "/etc/fstab".into());
    let freebsd = run_sh(ctx, "test \"$(uname -s)\" = FreeBSD")?.rc == 0;
    let mut changed = false;
    let mounted = if freebsd {
        run_sh(ctx, "mount")?.stdout.lines().any(|l| {
            l.split_once(" on ")
                .and_then(|(_, r)| r.rsplit_once(" ("))
                .map(|(m, _)| m == path)
                .unwrap_or(false)
        })
    } else {
        run_sh(ctx, &format!("findmnt -n {} >/dev/null 2>&1", q(&path)))?.rc == 0
    };
    let default_opts = if freebsd { "rw" } else { "defaults" };
    let mut fb_src = st(a, "src");
    let mut fb_fstype = st(a, "fstype");
    let mut fb_opts = st(a, "opts");
    let mut fb_dump = st(a, "dump");
    let mut fb_passno = st(a, "passno");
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
        let ex: Vec<String> = idx
            .and_then(|i| ls.get(i))
            .map(|l| l.split_whitespace().map(String::from).collect())
            .unwrap_or_default();
        if fb_opts.is_none() {
            fb_opts = ex
                .get(3)
                .cloned()
                .or_else(|| Some(default_opts.to_string()));
        }
        if fb_dump.is_none() {
            fb_dump = ex.get(4).cloned().or_else(|| Some("0".into()));
        }
        if fb_passno.is_none() {
            fb_passno = ex.get(5).cloned().or_else(|| Some("0".into()));
        }
        if fb_src.is_none() {
            fb_src = ex.first().cloned();
        }
        if fb_fstype.is_none() {
            fb_fstype = ex.get(2).cloned();
        }
        if freebsd {
            if state == "absent" {
                if let Some(i) = idx {
                    ls.remove(i);
                    changed = true;
                }
            } else {
                let want_src = st(a, "src")
                    .or_else(|| ex.first().cloned())
                    .unwrap_or_default();
                let want_fs = st(a, "fstype")
                    .or_else(|| ex.get(2).cloned())
                    .unwrap_or_default();
                if want_src.is_empty() {
                    return Err(anyhow!("missing src"));
                }
                if want_fs.is_empty() {
                    return Err(anyhow!("missing fstype"));
                }
                let want_opts = st(a, "opts")
                    .or_else(|| ex.get(3).cloned())
                    .unwrap_or_else(|| default_opts.into());
                let want_dump = st(a, "dump").unwrap_or_else(|| "0".into());
                let want_pass = st(a, "passno").unwrap_or_else(|| "0".into());
                fb_src = Some(want_src.clone());
                fb_fstype = Some(want_fs.clone());
                fb_opts = Some(want_opts.clone());
                fb_dump = Some(want_dump.clone());
                fb_passno = Some(want_pass.clone());
                let same = ex.len() >= 6
                    && ex[0] == want_src
                    && ex[1] == path
                    && ex[2] == want_fs
                    && ex[3] == want_opts
                    && ex[4] == want_dump
                    && ex[5] == want_pass;
                if !same {
                    let line =
                        format!("{want_src} {path} {want_fs} {want_opts} {want_dump} {want_pass}");
                    match idx {
                        Some(i) => ls[i] = line,
                        None => ls.push(line),
                    }
                    changed = true;
                }
            }
            if changed && !ctx.check {
                let new = ls.join("\n") + "\n";
                ctx.conn.put(&fstab, new.as_bytes(), None)?;
            }
        } else {
            let mut edited = false;
            if state == "absent" {
                if let Some(i) = idx {
                    ls.remove(i);
                    edited = true;
                }
            } else {
                let line = format!(
                    "{} {} {} {} {} {}",
                    st(a, "src").ok_or_else(|| anyhow!("missing src"))?,
                    path,
                    st(a, "fstype").ok_or_else(|| anyhow!("missing fstype"))?,
                    st(a, "opts").unwrap_or_else(|| default_opts.into()),
                    st(a, "dump").unwrap_or_else(|| "0".into()),
                    st(a, "passno").unwrap_or_else(|| "0".into())
                );
                match idx {
                    Some(i) if ls[i] != line => {
                        ls[i] = line;
                        edited = true;
                    }
                    Some(_) => {}
                    None => {
                        ls.push(line);
                        edited = true;
                    }
                }
            }
            if edited {
                let new = ls.join("\n") + "\n";
                changed = true;
                if !ctx.check {
                    ctx.conn.put(&fstab, new.as_bytes(), None)?;
                }
            }
        }
    }
    if fb_opts.is_none() {
        fb_opts = Some(default_opts.to_string());
    }
    if fb_dump.is_none() {
        fb_dump = Some("0".into());
    }
    if fb_passno.is_none() {
        fb_passno = Some("0".into());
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
    let mut r = res(changed);
    r.insert("name".into(), path.clone().into());
    if matches!(state.as_str(), "present" | "mounted" | "remounted") {
        if let Some(s) = fb_src {
            r.insert("src".into(), s.into());
        }
        if let Some(f) = fb_fstype {
            r.insert("fstype".into(), f.into());
        }
    }
    if let Some(o) = fb_opts {
        r.insert("opts".into(), o.into());
    }
    if let Some(d) = fb_dump {
        r.insert("dump".into(), d.into());
    }
    if let Some(p) = fb_passno {
        r.insert("passno".into(), p.into());
    }
    r.insert("boot".into(), "yes".into());
    r.insert("fstab".into(), fstab.into());
    r.insert("backup_file".into(), "".into());
    Ok(r)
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
            // community.general.git_config: unset with nothing to unset is a no-op
            // with `msg: "no setting to unset"`
            let mut r = res(false);
            r.insert("msg".into(), "no setting to unset".into());
            return Ok(r);
        }
        if !ctx.check {
            run_sh(
                ctx,
                &format!("git {repo}config {flag} --unset {}", q(&name)),
            )?;
        }
        let mut r = res(true);
        r.insert("msg".into(), "setting changed".into());
        return Ok(r);
    }
    let value = st(a, "value").unwrap_or_default();
    if cur == value {
        let mut r = res(false);
        r.insert("msg".into(), "".into());
        return Ok(r);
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
    let mut r = res(true);
    r.insert("msg".into(), "setting changed".into());
    Ok(r)
}

// ---------- usb_facts (community.general) ----------

pub(super) fn usb_facts(_a: &Args, ctx: &Ctx) -> Result<Res> {
    // community.general.usb_facts: parse `lsusb` output into ansible_facts.usb_devices.
    let has = run_sh(ctx, "command -v lsusb")?;
    if has.rc != 0 {
        let path = run_sh(ctx, "printf %s \"$PATH\"")?.stdout;
        return Ok(fail(format!(
            "Failed to find required executable \"lsusb\" in paths: {path}"
        )));
    }
    let o = run_sh(ctx, "LANG=C LC_ALL=C lsusb")?;
    if o.rc != 0 {
        let mut r = fail("non-zero return code");
        r.insert("rc".into(), o.rc.into());
        r.insert("stdout_lines".into(), crate::modules::lines(&o.stdout));
        r.insert("stderr_lines".into(), crate::modules::lines(&o.stderr));
        r.insert("stdout".into(), o.stdout.into());
        r.insert("stderr".into(), o.stderr.into());
        return Ok(r);
    }
    let re =
        regex::Regex::new(r"^Bus ([0-9]{3}) Device ([0-9]{3}): ID ([0-9a-f]{4}:[0-9a-f]{4}) (.*)$")
            .unwrap();
    let mut devs = Vec::new();
    for line in o.stdout.lines() {
        let Some(c) = re.captures(line) else {
            let mut r = fail(format!("failed to parse unknown lsusb output {line}"));
            r.insert("stdout_lines".into(), crate::modules::lines(&o.stdout));
            r.insert("stderr_lines".into(), crate::modules::lines(&o.stderr));
            r.insert("stdout".into(), o.stdout.into());
            r.insert("stderr".into(), o.stderr.into());
            return Ok(r);
        };
        devs.push(json!({
            "bus": &c[1],
            "device": &c[2],
            "id": &c[3],
            "name": &c[4],
        }));
    }
    let n = devs.len();
    let mut r = res(false);
    r.insert("msg".into(), format!("parsed {n} USB devices").into());
    r.insert("stdout_lines".into(), crate::modules::lines(&o.stdout));
    r.insert("stderr_lines".into(), crate::modules::lines(&o.stderr));
    r.insert("stdout".into(), o.stdout.into());
    r.insert("stderr".into(), o.stderr.into());
    r.insert("ansible_facts".into(), json!({"usb_devices": devs}));
    Ok(r)
}

// ---------- rhel_facts (ansible.posix) ----------

pub(super) fn rhel_facts(_a: &Args, ctx: &Ctx) -> Result<Res> {
    // ansible.posix.rhel_facts: on rpm-ostree based systems, point the package
    // module at ansible.posix.rhel_rpm_ostree; otherwise report no facts.
    let mut f = serde_json::Map::new();
    if ctx.conn.exec("test -e /run/ostree-booted")?.rc == 0 {
        f.insert("pkg_mgr".into(), "ansible.posix.rhel_rpm_ostree".into());
    }
    let mut r = res(false);
    r.insert("ansible_facts".into(), Value::Object(f));
    Ok(r)
}
