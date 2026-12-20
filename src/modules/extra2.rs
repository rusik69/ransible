//! Built-in modules: cron vars, at, ACLs, SELinux, iptables, packages and assorted community modules.
#![allow(unused_imports)]
use super::*;

pub(super) fn sh(ctx: &Ctx, cmd: &str) -> Result<crate::conn::Output> {
    ctx.conn.exec(cmd)
}

pub(super) fn ok_msg(changed: bool, msg: impl Into<String>) -> Res {
    let mut r = res(changed);
    r.insert("msg".into(), Value::String(msg.into()));
    r
}

pub(super) fn present(a: &Args) -> bool {
    !matches!(st(a, "state").as_deref(), Some("absent"))
}

/// Run `cmd` unless in check mode; map a failure to a failed result.
pub(super) fn apply(ctx: &Ctx, cmd: &str) -> Result<Option<Res>> {
    if ctx.check {
        return Ok(None);
    }
    let o = sh(ctx, cmd)?;
    if o.rc != 0 {
        let mut r = fail(format!("{}{}", o.stdout.trim(), o.stderr.trim()));
        r.insert("rc".into(), o.rc.into());
        return Ok(Some(r));
    }
    Ok(None)
}

// ---------------------------------------------------------------- cron variables / at

pub(super) fn cronvar(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let user = st(a, "user");
    let file = st(a, "cron_file");
    let read = |ctx: &Ctx| -> Result<String> {
        let o = match (&file, &user) {
            (Some(f), _) => sh(ctx, &format!("cat {} 2>/dev/null", q(&crontab_path(f))))?,
            (None, Some(u)) => sh(ctx, &format!("crontab -u {} -l 2>/dev/null", q(u)))?,
            (None, None) => sh(ctx, "crontab -l 2>/dev/null")?,
        };
        Ok(o.stdout)
    };
    let text = read(ctx)?;
    let prefix = format!("{name}=");
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let idx = lines.iter().position(|l| l.starts_with(&prefix));
    let mut changed = false;
    if present(a) {
        let value = st(a, "value").ok_or_else(|| anyhow!("missing required arguments: value"))?;
        let line = format!("{name}={value}");
        match idx {
            Some(i) if lines[i] == line => {}
            Some(i) => {
                lines[i] = line;
                changed = true;
            }
            None => {
                let pos = st(a, "insertbefore")
                    .and_then(|b| lines.iter().position(|l| l.starts_with(&format!("{b}="))))
                    .or_else(|| {
                        st(a, "insertafter")
                            .and_then(|b| {
                                lines.iter().position(|l| l.starts_with(&format!("{b}=")))
                            })
                            .map(|p| p + 1)
                    })
                    .unwrap_or(0);
                lines.insert(pos, line);
                changed = true;
            }
        }
    } else if let Some(i) = idx {
        lines.remove(i);
        changed = true;
    }
    if changed && !ctx.check {
        let data = format!("{}\n", lines.join("\n"));
        match (&file, &user) {
            (Some(f), _) => {
                ctx.conn
                    .put(&crontab_path(f), data.as_bytes(), Some("0644"))?;
            }
            (None, u) => {
                let cmd = match u {
                    Some(u) => format!("crontab -u {} -", q(u)),
                    None => "crontab -".to_string(),
                };
                let o = ctx.conn.exec_stdin(&cmd, data.as_bytes())?;
                if o.rc != 0 {
                    return Ok(fail(o.stderr.trim().to_string()));
                }
            }
        }
    }
    let mut r = res(changed);
    if let Some(f) = &file {
        r.insert("cron_file".into(), f.clone().into());
    }
    let mut vars: Vec<Value> = vec![];
    for l in &lines {
        if let Some((k, _v)) = l.split_once('=')
            && !k.is_empty()
            && !k.contains(' ')
            && !l.starts_with('#')
        {
            vars.push(k.to_string().into());
        }
    }
    r.insert("vars".into(), Value::Array(vars));
    Ok(r)
}

fn crontab_path(f: &str) -> String {
    if f.starts_with('/') {
        f.to_string()
    } else {
        format!("/etc/cron.d/{f}")
    }
}

pub(super) fn at(a: &Args, ctx: &Ctx) -> Result<Res> {
    let command = st(a, "command").or_else(|| st(a, "script_file"));
    let unique = bo(a, "unique", false);
    let count = st(a, "count");
    let units = st(a, "units");
    if present(a) {
        let cmd = command.ok_or_else(|| anyhow!("command or script_file required"))?;
        let script = match st(a, "script_file") {
            Some(f) if st(a, "command").is_none() => sh(ctx, &format!("cat {}", q(&f)))?.stdout,
            _ => cmd.clone(),
        };
        if unique {
            let o = sh(
                ctx,
                "for j in $(atq | awk '{print $1}'); do at -c $j; done 2>/dev/null",
            )?;
            if o.stdout.contains(script.trim()) {
                return Ok(res(false));
            }
        }
        let (n, u) = (
            count.ok_or_else(|| anyhow!("count and units must both be given"))?,
            units.ok_or_else(|| anyhow!("count and units must both be given"))?,
        );
        if !ctx.check {
            let o = ctx
                .conn
                .exec_stdin(&format!("at now + {n} {u}"), script.as_bytes())?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
        }
        Ok(res(true))
    } else {
        let cmd = command.unwrap_or_default();
        let o = sh(
            ctx,
            "for j in $(atq | awk '{print $1}'); do echo \"JOB $j\"; at -c $j; done 2>/dev/null",
        )?;
        let mut kill = vec![];
        let mut cur: Option<String> = None;
        let mut body = String::new();
        for l in o.stdout.lines() {
            if let Some(j) = l.strip_prefix("JOB ") {
                if let Some(c) = cur.take()
                    && body.contains(cmd.trim())
                {
                    kill.push(c);
                }
                cur = Some(j.to_string());
                body.clear();
            } else {
                body.push_str(l);
                body.push('\n');
            }
        }
        if let Some(c) = cur
            && body.contains(cmd.trim())
        {
            kill.push(c);
        }
        if !kill.is_empty() && !ctx.check {
            sh(ctx, &format!("atrm {}", kill.join(" ")))?;
        }
        Ok(res(!kill.is_empty()))
    }
}

// ---------------------------------------------------------------- capabilities / acl / SELinux

pub(super) fn capabilities(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st(a, "path").ok_or_else(|| anyhow!("missing required arguments: path"))?;
    let cap =
        st(a, "capability").ok_or_else(|| anyhow!("missing required arguments: capability"))?;
    let cur = sh(ctx, &format!("getcap {} 2>/dev/null", q(&path)))?.stdout;
    let want = cap
        .replace('+', "=")
        .split('=')
        .next()
        .unwrap_or("")
        .to_string();
    let has = cur.contains(&want);
    let changed = if present(a) {
        if has {
            false
        } else {
            if let Some(r) = apply(ctx, &format!("setcap {} {}", q(&cap), q(&path)))? {
                return Ok(r);
            }
            true
        }
    } else if has {
        if let Some(r) = apply(ctx, &format!("setcap -r {}", q(&path)))? {
            return Ok(r);
        }
        true
    } else {
        false
    };
    Ok(res(changed))
}

pub(super) fn acl(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st(a, "path").ok_or_else(|| anyhow!("missing required arguments: path"))?;
    let state = st(a, "state").unwrap_or_else(|| "query".into());
    let default = bo(a, "default", false);
    let rec = if bo(a, "recursive", false) { "-R " } else { "" };
    let dflag = if default { "-d " } else { "" };
    let spec = |perm: bool| -> Option<String> {
        let etype = st(a, "etype")?;
        let ent = st(a, "entity").unwrap_or_default();
        let tag = match etype.as_str() {
            "user" | "group" | "other" | "mask" => etype.clone(),
            _ => return None,
        };
        let p = if perm {
            format!(":{}", st(a, "permissions").unwrap_or_default())
        } else {
            String::new()
        };
        Some(format!("{tag}:{ent}{p}"))
    };
    let cur = sh(
        ctx,
        &format!(
            "getfacl --absolute-names --omit-header {}{} 2>/dev/null",
            dflag,
            q(&path)
        ),
    )?;
    let entries: Vec<String> = cur
        .stdout
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let l = if default {
                l.trim_start_matches("default:").to_string()
            } else {
                l.to_string()
            };
            l.split('\t').next().unwrap_or("").trim().to_string()
        })
        .collect();
    let mut r = res(false);
    r.insert(
        "acl".into(),
        Value::Array(entries.iter().cloned().map(Value::String).collect()),
    );
    match state.as_str() {
        "query" => return Ok(r),
        "present" => {
            let s = match (spec(true), st(a, "entry")) {
                (_, Some(e)) => e,
                (Some(s), None) => s,
                _ => return Ok(fail("etype, entity and permissions (or entry) required")),
            };
            // permissions are compared in rwx form (`r` == `r--`)
            let norm = |e: &str| -> String {
                let mut parts: Vec<String> = e.split(':').map(String::from).collect();
                if let Some(p) = parts.last_mut() {
                    let t: String = p.clone();
                    if !t.is_empty() && t.chars().all(|c| "rwx-".contains(c)) && t.len() <= 3 {
                        *p = format!(
                            "{}{}{}",
                            if t.contains('r') { 'r' } else { '-' },
                            if t.contains('w') { 'w' } else { '-' },
                            if t.contains('x') { 'x' } else { '-' }
                        );
                    }
                }
                parts.join(":")
            };
            let want = norm(&s);
            if !entries.iter().any(|e| norm(e) == want) {
                if let Some(f) = apply(
                    ctx,
                    &format!("setfacl {rec}{dflag}-m {} {}", q(&s), q(&path)),
                )? {
                    return Ok(f);
                }
                r.insert("changed".into(), true.into());
            }
            r.insert("msg".into(), format!("{s} is present").into());
        }
        "absent" => {
            let s = match (spec(false), st(a, "entry")) {
                (_, Some(e)) => e,
                (Some(s), None) => s,
                _ => return Ok(fail("etype and entity (or entry) required")),
            };
            let prefix = s.trim_end_matches(':').to_string();
            if entries.iter().any(|e| e.starts_with(&prefix)) {
                if let Some(f) = apply(
                    ctx,
                    &format!("setfacl {rec}{dflag}-x {} {}", q(&prefix), q(&path)),
                )? {
                    return Ok(f);
                }
                r.insert("changed".into(), true.into());
            }
            r.insert("msg".into(), format!("{prefix} is absent").into());
        }
        other => {
            return Ok(fail(format!(
                "value of state must be one of: query, present, absent, got: {other}"
            )));
        }
    }
    Ok(r)
}

pub(super) fn seboolean(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let want = bo(a, "state", false);
    let cur = sh(ctx, &format!("getsebool {}", q(&name)))?;
    if cur.rc != 0 {
        return Ok(fail(format!("SELinux boolean {name} does not exist.")));
    }
    let on = cur.stdout.contains("--> on");
    if on == want {
        return Ok(res(false));
    }
    let p = if bo(a, "persistent", false) {
        "-P "
    } else {
        ""
    };
    if let Some(r) = apply(
        ctx,
        &format!(
            "setsebool {p}{} {}",
            q(&name),
            if want { "on" } else { "off" }
        ),
    )? {
        return Ok(r);
    }
    Ok(res(true))
}

pub(super) fn sefcontext(a: &Args, ctx: &Ctx) -> Result<Res> {
    let target = st(a, "target").ok_or_else(|| anyhow!("missing required arguments: target"))?;
    let setype = st(a, "setype").unwrap_or_default();
    let ftype = st(a, "ftype").unwrap_or_else(|| "a".into());
    let cur = sh(ctx, "semanage fcontext -l 2>/dev/null")?.stdout;
    let has = cur.lines().any(|l| {
        l.starts_with(&target) && (setype.is_empty() || l.contains(&format!(":{setype}:")))
    });
    let ft = format!("-f {}", q(&ftype));
    let changed = if present(a) {
        if has {
            false
        } else {
            let verb = if cur.lines().any(|l| l.starts_with(&target)) {
                "-m"
            } else {
                "-a"
            };
            if let Some(r) = apply(
                ctx,
                &format!(
                    "semanage fcontext {verb} -t {} {ft} {}",
                    q(&setype),
                    q(&target)
                ),
            )? {
                return Ok(r);
            }
            true
        }
    } else if cur.lines().any(|l| l.starts_with(&target)) {
        if let Some(r) = apply(ctx, &format!("semanage fcontext -d {ft} {}", q(&target)))? {
            return Ok(r);
        }
        true
    } else {
        false
    };
    Ok(res(changed))
}

// ---------------------------------------------------------------- iptables

pub(super) fn iptables(a: &Args, ctx: &Ctx) -> Result<Res> {
    let table = st(a, "table").unwrap_or_else(|| "filter".into());
    let chain = st(a, "chain").unwrap_or_else(|| "INPUT".into());
    let bin = if st(a, "ip_version").as_deref() == Some("ipv6") {
        "ip6tables"
    } else {
        "iptables"
    };
    let wait = st(a, "wait")
        .map(|w| format!(" -w {}", q(&w)))
        .unwrap_or_default();
    let base = format!("{bin}{wait} -t {}", q(&table));
    if bo(a, "chain_management", false) && present(a) {
        let exists = sh(ctx, &format!("{base} -S {}", q(&chain)))?.rc == 0;
        if !exists
            && !matches!(
                chain.as_str(),
                "INPUT" | "OUTPUT" | "FORWARD" | "PREROUTING" | "POSTROUTING"
            )
            && let Some(r) = apply(ctx, &format!("{base} -N {}", q(&chain)))?
        {
            return Ok(r);
        }
    }
    if let Some(p) = st(a, "policy") {
        let cur = sh(ctx, &format!("{base} -S {} | head -1", q(&chain)))?.stdout;
        if cur.contains(&format!("-P {chain} {p}")) {
            return Ok(res(false));
        }
        if let Some(r) = apply(ctx, &format!("{base} -P {} {}", q(&chain), q(&p)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    if bo(a, "flush", false) {
        let cur = sh(ctx, &format!("{base} -S {}", q(&chain)))?.stdout;
        if cur.lines().count() <= 1 {
            return Ok(res(false));
        }
        if let Some(r) = apply(ctx, &format!("{base} -F {}", q(&chain)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    let mut spec = String::new();
    let mut flag = |opt: &str, key: &str| {
        if let Some(v) = st(a, key) {
            spec += &format!(" {opt} {}", q(&v));
        }
    };
    flag("-p", "protocol");
    flag("-s", "source");
    flag("-d", "destination");
    flag("-i", "in_interface");
    flag("-o", "out_interface");
    flag("--sport", "source_port");
    flag("--dport", "destination_port");
    flag("--dports", "destination_ports");
    let mut spec_s = spec.clone();
    if st(a, "protocol").is_none()
        && (st(a, "destination_port").is_some() || st(a, "source_port").is_some())
    {
        return Ok(fail("protocol is required with a port"));
    }
    if let Some(m) = list(a, "match")
        .first()
        .cloned()
        .or_else(|| st(a, "ctstate").map(|_| "conntrack".to_string()))
    {
        let _ = m;
    }
    for m in list(a, "match") {
        spec_s += &format!(" -m {}", q(&m));
    }
    if bo(a, "fragment", false) || st(a, "fragment").is_some_and(|f| f != "false" && f != "no") {
        spec_s += " -f";
    }
    if bo(a, "syn", false) || st(a, "syn").as_deref() == Some("match") {
        spec_s += " --syn";
    }
    if let Some(t) = a.get("tcp_flags").and_then(|v| v.as_object()) {
        let join = |k: &str| {
            t.get(k)
                .and_then(|v| v.as_array())
                .map(|l| {
                    l.iter()
                        .filter_map(|x| x.as_str())
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default()
        };
        spec_s += &format!(
            " --tcp-flags {} {}",
            q(&join("flags")),
            q(&join("flags_set"))
        );
    }
    if let Some(v) = st(a, "icmp_type") {
        spec_s += &format!(" --icmp-type {}", q(&v));
    }
    if st(a, "src_range").is_some() || st(a, "dst_range").is_some() {
        spec_s += " -m iprange";
        if let Some(v) = st(a, "src_range") {
            spec_s += &format!(" --src-range {}", q(&v));
        }
        if let Some(v) = st(a, "dst_range") {
            spec_s += &format!(" --dst-range {}", q(&v));
        }
    }
    if let Some(v) = st(a, "limit") {
        spec_s += &format!(" -m limit --limit {}", q(&v));
        if let Some(b) = st(a, "limit_burst") {
            spec_s += &format!(" --limit-burst {}", q(&b));
        }
    }
    if let Some(v) = st(a, "match_set") {
        spec_s += &format!(
            " -m set --match-set {} {}",
            q(&v),
            q(&st(a, "match_set_flags").unwrap_or_else(|| "src".into()))
        );
    }
    if st(a, "uid_owner").is_some() || st(a, "gid_owner").is_some() {
        spec_s += " -m owner";
        if let Some(v) = st(a, "uid_owner") {
            spec_s += &format!(" --uid-owner {}", q(&v));
        }
        if let Some(v) = st(a, "gid_owner") {
            spec_s += &format!(" --gid-owner {}", q(&v));
        }
    }
    if let Some(v) = st(a, "set_counters") {
        spec_s += &format!(" -c {}", v.replace(',', " "));
    }
    let _ = bo(a, "numeric", false);
    if let Some(ct) = st(a, "ctstate").or_else(|| {
        let l = list(a, "ctstate");
        if l.is_empty() {
            None
        } else {
            Some(l.join(","))
        }
    }) {
        spec_s += &format!(" -m conntrack --ctstate {}", q(&ct));
    }
    if let Some(c) = st(a, "comment") {
        spec_s += &format!(" -m comment --comment {}", q(&c));
    }
    if let Some(g) = st(a, "goto") {
        spec_s += &format!(" -g {}", q(&g));
    }
    if let Some(j) = st(a, "jump") {
        spec_s += &format!(" -j {}", q(&j));
        if let Some(r) = st(a, "reject_with") {
            spec_s += &format!(" --reject-with {}", q(&r));
        }
        for (opt, key) in [
            ("--log-level", "log_level"),
            ("--log-prefix", "log_prefix"),
            ("--set-dscp", "set_dscp_mark"),
            ("--set-dscp-class", "set_dscp_mark_class"),
            ("--to-destination", "to_destination"),
            ("--to-ports", "to_ports"),
            ("--to-source", "to_source"),
        ] {
            if let Some(v) = st(a, key) {
                spec_s += &format!(" {opt} {}", q(&v));
            }
        }
    }
    let exists = sh(ctx, &format!("{base} -C {} {spec_s}", q(&chain)))?.rc == 0;
    let want = present(a);
    if want == exists {
        return Ok(res(false));
    }
    let action = if want {
        if st(a, "action").as_deref() == Some("insert") {
            let n = st(a, "rule_num").unwrap_or_else(|| "1".into());
            format!("-I {} {}", q(&chain), n)
        } else {
            format!("-A {}", q(&chain))
        }
    } else {
        format!("-D {}", q(&chain))
    };
    if let Some(r) = apply(ctx, &format!("{base} {action} {spec_s}"))? {
        return Ok(r);
    }
    Ok(res(true))
}

// ---------------------------------------------------------------- packages

pub(super) fn flatpak(a: &Args, ctx: &Ctx) -> Result<Res> {
    let names = list(a, "name");
    let remote = st(a, "remote").unwrap_or_else(|| "flathub".into());
    let mut changed = false;
    for n in names {
        let inst = sh(ctx, &format!("flatpak info {} >/dev/null 2>&1", q(&n)))?.rc == 0;
        if present(a) && !inst {
            if let Some(r) = apply(
                ctx,
                &format!(
                    "flatpak install -y --noninteractive {} {}",
                    q(&remote),
                    q(&n)
                ),
            )? {
                return Ok(r);
            }
            changed = true;
        } else if !present(a) && inst {
            if let Some(r) = apply(
                ctx,
                &format!("flatpak uninstall -y --noninteractive {}", q(&n)),
            )? {
                return Ok(r);
            }
            changed = true;
        }
    }
    Ok(res(changed))
}

pub(super) fn dnf_config_manager(a: &Args, ctx: &Ctx) -> Result<Res> {
    let want_on = st(a, "state").as_deref() != Some("disabled");
    let mut changed = false;
    for n in list(a, "name") {
        let cur = sh(
            ctx,
            &format!(
                "dnf repolist --enabled -q | awk '{{print $1}}' | grep -qx {}",
                q(&n)
            ),
        )?
        .rc == 0;
        if cur != want_on {
            if let Some(r) = apply(
                ctx,
                &format!(
                    "dnf config-manager --set-{} {}",
                    if want_on { "enabled" } else { "disabled" },
                    q(&n)
                ),
            )? {
                return Ok(r);
            }
            changed = true;
        }
    }
    Ok(res(changed))
}

// ---------------------------------------------------------------- misc community.general / ansible.posix

pub(super) fn htpasswd(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st(a, "path").ok_or_else(|| anyhow!("missing required arguments: path"))?;
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let text = ctx
        .conn
        .get_bytes(&path)?
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let line = text.lines().find(|l| l.starts_with(&format!("{name}:")));
    if !present(a) {
        if line.is_none() {
            return Ok(res(false));
        }
        if let Some(r) = apply(ctx, &format!("htpasswd -D {} {}", q(&path), q(&name)))? {
            return Ok(r);
        }
        return Ok(ok_msg(true, format!("Remove {name}")));
    }
    let pw = st(a, "password").ok_or_else(|| anyhow!("missing required arguments: password"))?;
    if let Some(l) = line {
        // verify the existing hash against the password
        let ok = sh(
            ctx,
            &format!(
                "htpasswd -vb {} {} {} >/dev/null 2>&1",
                q(&path),
                q(&name),
                q(&pw)
            ),
        )?
        .rc == 0;
        let _ = l;
        if ok {
            return Ok(res(false));
        }
    }
    let create = if ctx.conn.get_bytes(&path)?.is_none() {
        "-c "
    } else {
        ""
    };
    let scheme = match st(a, "crypt_scheme").as_deref() {
        Some("apr_md5_crypt") | None => "-m",
        Some("bcrypt") => "-B",
        Some("sha") => "-s",
        Some("des_crypt") => "-d",
        Some(_) => "-m",
    };
    if let Some(r) = apply(
        ctx,
        &format!(
            "htpasswd -b {create}{scheme} {} {} {}",
            q(&path),
            q(&name),
            q(&pw)
        ),
    )? {
        return Ok(r);
    }
    let msg = if !create.is_empty() {
        format!("Created {path} and added {name}")
    } else if line.is_some() {
        format!("Modify {name}")
    } else {
        format!("Add {name}")
    };
    Ok(ok_msg(true, msg))
}

pub(super) fn kernel_blacklist(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let file = st(a, "blacklist_file").unwrap_or_else(|| "/etc/modprobe.d/blacklist.conf".into());
    let text = ctx
        .conn
        .get_bytes(&file)?
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let line = format!("blacklist {name}");
    let has = text.lines().any(|l| l.trim() == line);
    let want = present(a);
    let out = if want == has {
        text.clone()
    } else if want {
        format!(
            "{text}{}{line}\n",
            if text.is_empty() || text.ends_with('\n') {
                ""
            } else {
                "\n"
            }
        )
    } else {
        text.lines()
            .filter(|l| l.trim() != line)
            .map(|l| format!("{l}\n"))
            .collect::<String>()
    };
    let changed = out != text;
    if changed && !ctx.check {
        let o = ctx
            .conn
            .exec(&format!("test -d \"$(dirname {})\"", q(&file)))?;
        if o.rc != 0 {
            return Ok(fail(format!(
                "Module failed with exception: [Errno 2] No such file or directory: '{file}'"
            )));
        }
        if out.trim().is_empty() && !want {
            ctx.conn.exec(&format!("rm -f {}", q(&file)))?;
        } else {
            ctx.conn.put(&file, out.as_bytes(), Some("0644"))?;
        }
    }
    let mut r = res(changed);
    r.insert("filename".into(), file.into());
    r.insert("is_blacklisted".into(), want.into());
    r.insert(
        "lines".into(),
        Value::Array(out.lines().map(|l| Value::String(l.into())).collect()),
    );
    r.insert("name".into(), name.into());
    r.insert(
        "state".into(),
        if want { "present" } else { "absent" }.into(),
    );
    Ok(r)
}

pub(super) fn ssh_config(a: &Args, ctx: &Ctx) -> Result<Res> {
    let host = st(a, "host").ok_or_else(|| anyhow!("missing required arguments: host"))?;
    let path = match st(a, "ssh_config_file") {
        Some(p) => p,
        None => {
            let home = match st(a, "user") {
                Some(u) => sh(ctx, &format!("getent passwd {} | cut -d: -f6", q(&u)))?
                    .stdout
                    .trim()
                    .to_string(),
                None => sh(ctx, "echo $HOME")?.stdout.trim().to_string(),
            };
            format!("{home}/.ssh/config")
        }
    };
    let text = ctx
        .conn
        .get_bytes(&path)?
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    // split into Host blocks
    let mut blocks: Vec<(String, Vec<String>)> = vec![("".into(), vec![])];
    for l in text.lines() {
        if let Some(h) = l.trim().strip_prefix("Host ") {
            blocks.push((h.trim().to_string(), vec![]));
        } else {
            blocks.last_mut().unwrap().1.push(l.to_string());
        }
    }
    let idx = blocks.iter().position(|(h, _)| *h == host);
    if !present(a) {
        let Some(i) = idx else { return Ok(res(false)) };
        blocks.remove(i);
    } else {
        let opts: Vec<(&str, Option<String>)> = vec![
            ("HostName", st(a, "hostname")),
            ("User", st(a, "remote_user")),
            ("Port", st(a, "port")),
            ("IdentityFile", st(a, "identity_file")),
            ("ProxyCommand", st(a, "proxycommand")),
            ("ProxyJump", st(a, "proxyjump")),
            ("ForwardAgent", st(a, "forward_agent")),
            ("StrictHostKeyChecking", st(a, "strict_host_key_checking")),
            ("UserKnownHostsFile", st(a, "user_known_hosts_file")),
        ];
        let i = match idx {
            Some(i) => i,
            None => {
                blocks.push((host.clone(), vec![]));
                blocks.len() - 1
            }
        };
        for (k, v) in opts {
            let Some(v) = v else { continue };
            let want = format!("    {k} {v}");
            let pos = blocks[i]
                .1
                .iter()
                .position(|l| l.trim().starts_with(&format!("{k} ")));
            match pos {
                Some(p) => blocks[i].1[p] = want,
                None => blocks[i].1.push(want),
            }
        }
    }
    let mut out = String::new();
    for (h, ls) in &blocks {
        if !h.is_empty() {
            out += &format!("Host {h}\n");
        }
        for l in ls {
            out += l;
            out.push('\n');
        }
    }
    let changed = out != text;
    if changed && !ctx.check {
        ctx.conn
            .exec(&format!("mkdir -p \"$(dirname {})\"", q(&path)))?;
        ctx.conn.put(&path, out.as_bytes(), Some("0600"))?;
    }
    let mut r = res(changed);
    let h = Value::Array(vec![Value::String(host.clone())]);
    let empty = Value::Array(vec![]);
    let existed = idx.is_some();
    let on = |c: bool| if c { h.clone() } else { empty.clone() };
    r.insert("hosts_added".into(), on(changed && present(a) && !existed));
    r.insert("hosts_changed".into(), on(changed && present(a) && existed));
    r.insert("hosts_removed".into(), on(changed && !present(a)));
    r.insert("hosts_change_diff".into(), empty.clone());
    Ok(r)
}

pub(super) fn nmcli(a: &Args, ctx: &Ctx) -> Result<Res> {
    let conn =
        st(a, "conn_name").ok_or_else(|| anyhow!("missing required arguments: conn_name"))?;
    let exists = sh(
        ctx,
        &format!("nmcli -t -f NAME connection show | grep -qx {}", q(&conn)),
    )?
    .rc == 0;
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    match state.as_str() {
        "absent" => {
            if !exists {
                return Ok(res(false));
            }
            if let Some(r) = apply(ctx, &format!("nmcli connection delete {}", q(&conn)))? {
                return Ok(r);
            }
            Ok(res(true))
        }
        "up" | "down" => {
            let active = sh(
                ctx,
                &format!(
                    "nmcli -t -f NAME connection show --active | grep -qx {}",
                    q(&conn)
                ),
            )?
            .rc == 0;
            if (state == "up") == active {
                return Ok(res(false));
            }
            if let Some(r) = apply(ctx, &format!("nmcli connection {state} {}", q(&conn)))? {
                return Ok(r);
            }
            Ok(res(true))
        }
        _ => {
            let map = [
                ("type", "connection.type"),
                ("ifname", "connection.interface-name"),
                ("ip4", "ipv4.addresses"),
                ("gw4", "ipv4.gateway"),
                ("dns4", "ipv4.dns"),
                ("method4", "ipv4.method"),
                ("autoconnect", "connection.autoconnect"),
                ("mtu", "802-3-ethernet.mtu"),
            ];
            let mut props: Vec<(String, String)> = vec![];
            for (k, nm) in map {
                if let Some(v) = st(a, k) {
                    let v = if k == "autoconnect" {
                        if bo(a, k, true) {
                            "yes".into()
                        } else {
                            "no".into()
                        }
                    } else {
                        v
                    };
                    props.push((nm.into(), v));
                }
            }
            if !exists {
                let typ = st(a, "type").unwrap_or_else(|| "ethernet".into());
                let mut cmd = format!(
                    "nmcli connection add type {} con-name {}",
                    q(&typ),
                    q(&conn)
                );
                for (k, v) in props.iter().filter(|(k, _)| k != "connection.type") {
                    cmd += &format!(" {} {}", q(k), q(v));
                }
                if let Some(r) = apply(ctx, &cmd)? {
                    return Ok(r);
                }
                return Ok(res(true));
            }
            let mut changed = false;
            for (k, v) in props.iter().filter(|(k, _)| k != "connection.type") {
                let cur = sh(
                    ctx,
                    &format!("nmcli -g {} connection show {}", q(k), q(&conn)),
                )?
                .stdout
                .trim()
                .to_string();
                if cur.replace(' ', "") != v.replace(' ', "") {
                    changed = true;
                    if let Some(r) = apply(
                        ctx,
                        &format!("nmcli connection modify {} {} {}", q(&conn), q(k), q(v)),
                    )? {
                        return Ok(r);
                    }
                }
            }
            Ok(res(changed))
        }
    }
}

pub(super) fn firewalld_info(_a: &Args, ctx: &Ctx) -> Result<Res> {
    let state = sh(ctx, "firewall-cmd --state 2>&1")?;
    let running = state.stdout.trim() == "running";
    let mut r = res(false);
    r.insert("firewalld_info".into(), json!({"version": sh(ctx, "firewall-cmd --version 2>/dev/null")?.stdout.trim(), "state": if running {"running"} else {"not running"}}));
    if running {
        let zones = sh(ctx, "firewall-cmd --get-zones")?.stdout;
        let mut zs = vec![];
        for z in zones.split_whitespace() {
            let info = sh(ctx, &format!("firewall-cmd --zone={} --list-all", q(z)))?.stdout;
            zs.push(json!({"name": z, "info": info.lines().map(|l| l.trim().to_string()).collect::<Vec<_>>()}));
        }
        r.get_mut("firewalld_info")
            .and_then(|v| v.as_object_mut())
            .map(|o| o.insert("zones".into(), Value::Array(zs)));
    }
    Ok(r)
}

pub(super) fn mount_facts(a: &Args, ctx: &Ctx) -> Result<Res> {
    if ctx
        .conn
        .exec("test \"$(uname -s)\" = FreeBSD")
        .map(|o| o.rc == 0)
        .unwrap_or(false)
    {
        return freebsd_mount_facts(a, ctx);
    }
    let sources = list(a, "sources");
    let src_cmd = if sources.is_empty() {
        "cat /proc/mounts".to_string()
    } else {
        format!(
            "cat {}",
            sources.iter().map(|s| q(s)).collect::<Vec<_>>().join(" ")
        )
    };
    let _ = (
        st(a, "mount_binary"),
        st(a, "on_timeout"),
        bo(a, "include_aggregate_mounts", false),
    );
    let o = sh(ctx, &src_cmd)?;
    let fstypes = list(a, "fstypes");
    let devices = list(a, "devices");
    let mounts: Vec<Value> = o
        .stdout
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() >= 4
                && (fstypes.is_empty() || fstypes.iter().any(|t| t == f[2]))
                && (devices.is_empty() || devices.iter().any(|d| d == f[0])))
            .then(|| json!({"device": f[0], "mount": f[1], "fstype": f[2], "options": f[3]}))
        })
        .collect();
    let mut facts = Map::new();
    facts.insert("mounts".into(), Value::Array(mounts));
    let mut r = res(false);
    r.insert("ansible_facts".into(), Value::Object(facts));
    Ok(r)
}

fn freebsd_mount_facts(a: &Args, ctx: &Ctx) -> Result<Res> {
    use std::collections::HashMap;
    // df -kP: 1024-byte blocks per mountpoint (total_k, avail_k)
    let mut dfk: HashMap<String, (i64, i64)> = HashMap::new();
    if let Ok(o) = sh(ctx, "df -kP") {
        for l in o.stdout.lines().skip(1) {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() >= 6
                && let (Ok(total), Ok(avail)) = (f[1].parse::<i64>(), f[3].parse::<i64>())
            {
                dfk.insert(f[f.len() - 1].to_string(), (total, avail));
            }
        }
    }
    // df -iPk: inode used/free per mountpoint (df -i always reports 512-blocks first)
    let mut dfi: HashMap<String, (i64, i64)> = HashMap::new();
    if let Ok(o) = sh(ctx, "df -iPk") {
        for l in o.stdout.lines().skip(1) {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() >= 9
                && let (Ok(u), Ok(fr)) = (f[5].parse::<i64>(), f[6].parse::<i64>())
            {
                dfi.insert(f[f.len() - 1].to_string(), (u, fr));
            }
        }
    }
    // dumpfs (UFS): fsize (fragment size) and bsize for each fstab device
    let mut dump: HashMap<String, (i64, i64)> = HashMap::new();
    if let Ok(o) = sh(ctx, "cat /etc/fstab") {
        for line in o.stdout.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = t.split_whitespace().collect();
            if f.len() >= 4
                && matches!(f[2], "ufs" | "ffs")
                && let Ok(d) = sh(ctx, &format!("dumpfs {}", q(f[0])))
            {
                let mut fsize = 0i64;
                let mut bsize = 0i64;
                for dl in d.stdout.lines() {
                    let mut it = dl.split_whitespace();
                    match it.next() {
                        Some("fsize") => {
                            fsize = it.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                        }
                        Some("bsize") => {
                            bsize = it.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                        }
                        _ => {}
                    }
                }
                if fsize > 0 && bsize > 0 {
                    dump.insert(f[0].to_string(), (fsize, bsize));
                }
            }
        }
    }
    let fstypes_filter = list(a, "fstypes");
    let devices_filter = list(a, "devices");
    let glob_match = |pat: &str, val: &str| -> bool {
        if pat == "*" {
            return true;
        }
        if let Some((p, s)) = pat.split_once('*') {
            val.starts_with(p) && val.ends_with(s)
        } else {
            pat == val
        }
    };
    let sources = list(a, "sources");
    let want_static = sources.is_empty()
        || sources
            .iter()
            .any(|s| matches!(s.as_str(), "all" | "static"))
        || sources.iter().any(|s| s.starts_with('/'));
    let want_mount = sources.is_empty()
        || sources
            .iter()
            .any(|s| matches!(s.as_str(), "all" | "dynamic" | "mount"));
    let mut mount_points: serde_json::Map<String, Value> = Map::new();
    let mut aggregate: Vec<Value> = vec![];
    let mut add_entry = |mnt: &str,
                         mut fields: Map<String, Value>,
                         src: &str,
                         src_data: &str,
                         aggregate: &mut Vec<Value>| {
        let device = fields.get("device").and_then(|v| v.as_str()).unwrap_or("");
        let fstype = fields.get("fstype").and_then(|v| v.as_str()).unwrap_or("");
        if !devices_filter.is_empty() && !devices_filter.iter().any(|p| glob_match(p, device)) {
            return;
        }
        if !fstypes_filter.is_empty() && !fstypes_filter.iter().any(|p| glob_match(p, fstype)) {
            return;
        }
        if fstype != "swap"
            && let Some(&(total_k, avail_k)) = dfk.get(mnt)
        {
            let frsize = dump.get(device).map(|(f, _)| *f).unwrap_or(512);
            let bsize = dump.get(device).map(|(_, b)| *b).unwrap_or(512);
            let total_b = total_k * 1024;
            let avail_b = avail_k * 1024;
            if frsize > 0 {
                let btotal = total_b / frsize;
                let bavail = avail_b / frsize;
                fields.insert("size_total".into(), total_b.into());
                fields.insert("size_available".into(), avail_b.into());
                fields.insert("block_size".into(), bsize.into());
                fields.insert("block_total".into(), btotal.into());
                fields.insert("block_available".into(), bavail.into());
                fields.insert("block_used".into(), (btotal - bavail).into());
            }
            let (iu, ifree) = dfi.get(mnt).copied().unwrap_or((0, 0));
            fields.insert("inode_total".into(), (iu + ifree).into());
            fields.insert("inode_available".into(), ifree.into());
            fields.insert("inode_used".into(), iu.into());
        }
        fields.insert(
            "ansible_context".into(),
            json!({"source": src, "source_data": src_data}),
        );
        fields.insert("uuid".into(), Value::Null);
        let entry = Value::Object(fields);
        if !mount_points.contains_key(mnt) {
            mount_points.insert(mnt.to_string(), entry.clone());
        }
        aggregate.push(entry);
    };
    if want_static && let Ok(o) = sh(ctx, "cat /etc/fstab") {
        for line in o.stdout.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = t.split_whitespace().collect();
            if f.len() < 4 {
                continue;
            }
            let mut fields = Map::new();
            fields.insert("device".into(), f[0].into());
            fields.insert("mount".into(), f[1].into());
            fields.insert("fstype".into(), f[2].into());
            fields.insert("options".into(), f[3].into());
            if let Some(d) = f.get(4).and_then(|v| v.parse::<i64>().ok()) {
                fields.insert("dump".into(), d.into());
            }
            if let Some(p) = f.get(5).and_then(|v| v.parse::<i64>().ok()) {
                fields.insert("passno".into(), p.into());
            }
            add_entry(f[1], fields, "/etc/fstab", t, &mut aggregate);
        }
    }
    if want_mount && let Ok(o) = sh(ctx, "mount") {
        let freebsd_mount = |l: &str| -> Option<(String, String, String, Option<String>)> {
            let (dev, rest) = l.split_once(" on ")?;
            let (mnt, paren) = rest.rsplit_once(" (")?;
            let paren = paren.strip_suffix(')')?;
            if paren.contains(',') {
                let (ft, opts) = paren.split_once(',').unwrap();
                Some((
                    dev.to_string(),
                    mnt.to_string(),
                    ft.to_string(),
                    Some(opts.trim().to_string()),
                ))
            } else {
                Some((dev.to_string(), mnt.to_string(), paren.to_string(), None))
            }
        };
        let lines: Vec<&str> = o.stdout.lines().collect();
        if lines.iter().all(|l| freebsd_mount(l).is_some()) {
            for l in lines {
                if let Some((dev, mnt, ft, opts)) = freebsd_mount(l) {
                    let mut fields = Map::new();
                    fields.insert("device".into(), dev.into());
                    fields.insert("mount".into(), mnt.clone().into());
                    fields.insert("fstype".into(), ft.into());
                    if let Some(opt) = opts {
                        fields.insert("options".into(), opt.into());
                    }
                    add_entry(&mnt, fields, "mount", l, &mut aggregate);
                }
            }
        }
    }
    let include_agg = bo(a, "include_aggregate_mounts", false);
    let mut facts = Map::new();
    facts.insert("mount_points".into(), Value::Object(mount_points));
    facts.insert(
        "aggregate_mounts".into(),
        if include_agg {
            Value::Array(aggregate)
        } else {
            Value::Array(vec![])
        },
    );
    let mut r = res(false);
    r.insert("ansible_facts".into(), Value::Object(facts));
    Ok(r)
}

pub(super) fn patch(a: &Args, ctx: &Ctx) -> Result<Res> {
    // Mirrors ansible.posix.patch: `src` is required, one of `dest`/`basedir` is required.
    let src_arg = match st_any(a, &["src", "patchfile"]) {
        Some(s) => s,
        None => return Ok(fail("missing required arguments: src")),
    };
    let dest = st_any(a, &["dest", "originalfile"]);
    let basedir_arg = st(a, "basedir");
    if dest.is_none() && basedir_arg.is_none() {
        return Ok(fail("one of the following is required: dest, basedir"));
    }
    // remote_src=false: `src` is looked up on the controller (role files/ needle);
    // remote_src=true: `src` names a path on the target.
    let src = if bo(a, "remote_src", false) {
        src_arg
    } else {
        find_src(ctx, "files", &src_arg)?
            .to_string_lossy()
            .into_owned()
    };
    // The real module checks readability/writability before doing anything else.
    if sh(ctx, &format!("test -r {}", q(&src)))?.rc != 0 {
        return Ok(fail(format!("src {} doesn't exist or not readable", src)));
    }
    if let Some(d) = &dest
        && sh(ctx, &format!("test -w {}", q(d)))?.rc != 0
    {
        return Ok(fail(format!("dest {} doesn't exist or not writable", d)));
    }
    if let Some(b) = &basedir_arg
        && sh(ctx, &format!("test -e {}", q(b)))?.rc != 0
    {
        return Ok(fail(format!("basedir {} doesn't exist", b)));
    }
    // Real semantics: `basedir` defaults to the directory containing `dest` (a file).
    let base = basedir_arg
        .clone()
        .or_else(|| {
            dest.as_deref().map(|d| {
                d.rsplit_once('/')
                    .map_or(String::new(), |(head, _)| head.to_string())
            })
        })
        .unwrap_or_default();
    let strip = st(a, "strip").unwrap_or_else(|| "0".into());
    let rev = st(a, "state").as_deref() == Some("absent");
    let mut flags = format!(
        "--quiet --forward --strip={strip} --directory={} --input={}",
        q(&base),
        q(&src)
    );
    if bo(a, "binary", false) {
        flags += " --binary";
    }
    if bo(a, "ignore_whitespace", false) {
        flags += " --ignore-whitespace";
    }
    let dest_arg = dest
        .as_ref()
        .map(|d| format!(" {}", q(d)))
        .unwrap_or_default();
    // is_already_applied: a successful dry run means the desired end state already holds.
    let mut dry = format!("patch {flags} --dry-run{dest_arg}");
    if !rev {
        dry += " --reverse";
    }
    if sh(ctx, &dry)?.rc == 0 {
        return Ok(res(false));
    }
    // apply_patch
    let mut cmd = format!("patch {flags} --batch --reject-file=-{dest_arg}");
    if bo(a, "backup", false) {
        cmd += " --backup --version-control=numbered";
    }
    if rev {
        cmd += " --reverse";
    }
    let o = if ctx.check {
        sh(ctx, &format!("{cmd} --dry-run"))?
    } else {
        sh(ctx, &cmd)?
    };
    if o.rc != 0 {
        let err = o.stderr.trim();
        let out = o.stdout.trim();
        let msg = if err.is_empty() { out } else { err };
        let mut f = fail(if msg.is_empty() { "patch failed" } else { msg });
        f.insert("stdout".into(), o.stdout.into());
        return Ok(f);
    }
    Ok(res(true))
}

pub(super) fn expect(a: &Args, ctx: &Ctx) -> Result<Res> {
    let command = st(a, "command").ok_or_else(|| anyhow!("missing required arguments: command"))?;
    let timeout = st(a, "timeout").unwrap_or_else(|| "30".into());
    if sh(ctx, "command -v expect >/dev/null")?.rc != 0 {
        return Ok(fail(
            "the 'expect' binary is required on the target for the expect module",
        ));
    }
    if let Some(c) = st(a, "creates")
        && sh(ctx, &format!("test -e {}", q(&c)))?.rc == 0
    {
        return Ok(ok_msg(false, format!("skipped, since {c} exists")));
    }
    if let Some(c) = st(a, "removes")
        && sh(ctx, &format!("test -e {}", q(&c)))?.rc != 0
    {
        return Ok(ok_msg(false, format!("skipped, since {c} does not exist")));
    }
    let mut script =
        format!("set timeout {timeout}\nspawn -noecho sh -c {{{command}}}\nexpect {{\n");
    if let Some(Value::Object(resp)) = a.get("responses") {
        for (pat, ans) in resp {
            let answers = match ans {
                Value::Array(l) => l
                    .iter()
                    .map(|x| x.as_str().unwrap_or("").to_string())
                    .collect::<Vec<_>>(),
                o => vec![
                    o.as_str()
                        .map(String::from)
                        .unwrap_or_else(|| o.to_string()),
                ],
            };
            for an in answers {
                script += &format!("  -re {{{pat}}} {{ send -- {{{an}\n}}; exp_continue }}\n");
            }
        }
    }
    script += "  eof {}\n}\nlassign [wait] pid spawnid os rc\nexit $rc\n";
    if ctx.check {
        return Ok(res(true));
    }
    let start = std::time::Instant::now();
    let o = ctx.conn.exec_stdin("expect -f -", script.as_bytes())?;
    let mut r = res(true);
    r.insert("cmd".into(), command.into());
    r.insert("rc".into(), o.rc.into());
    r.insert("stdout".into(), o.stdout.clone().into());
    r.insert("stdout_lines".into(), lines(&o.stdout));
    r.insert(
        "delta".into(),
        format!("0:00:{:09.6}", start.elapsed().as_secs_f64()).into(),
    );
    if o.rc != 0 {
        r.insert("failed".into(), true.into());
        r.insert("msg".into(), "non-zero return code".into());
    }
    Ok(r)
}

pub(super) fn validate_argument_spec(a: &Args, ctx: &Ctx) -> Result<Res> {
    let spec = a
        .get("argument_spec")
        .and_then(|s| s.as_object())
        .ok_or_else(|| anyhow!("missing required arguments: argument_spec"))?;
    let provided = a
        .get("provided_arguments")
        .and_then(|p| p.as_object())
        .cloned()
        .unwrap_or_default();
    let mut errors = vec![];
    let mut out = Map::new();
    for (k, s) in spec {
        let val = provided
            .get(k)
            .cloned()
            .or_else(|| s.get("default").cloned());
        match val {
            None | Some(Value::Null)
                if s.get("required").and_then(|r| r.as_bool()).unwrap_or(false) =>
            {
                errors.push(format!("missing required arguments: {k}"));
            }
            None | Some(Value::Null) => {}
            Some(v) => {
                let ty = s.get("type").and_then(|t| t.as_str()).unwrap_or("str");
                let ok = match ty {
                    "str" => v.is_string() || v.is_number() || v.is_boolean(),
                    "int" => v.is_i64() || v.as_str().is_some_and(|x| x.parse::<i64>().is_ok()),
                    "bool" => {
                        v.is_boolean()
                            || v.as_str()
                                .and_then(|x| loose_bool(&Value::String(x.into())))
                                .is_some()
                    }
                    "list" => v.is_array() || v.is_string(),
                    "dict" => v.is_object(),
                    _ => true,
                };
                if !ok {
                    errors.push(format!(
                        "argument '{k}' is of type {} and we were unable to convert to {ty}",
                        match &v {
                            Value::Object(_) => "dict",
                            Value::Array(_) => "list",
                            Value::String(_) => "str",
                            Value::Number(_) => "int",
                            Value::Bool(_) => "bool",
                            _ => "NoneType",
                        }
                    ));
                } else if let Some(Value::Array(ch)) = s.get("choices")
                    && !ch.contains(&v)
                {
                    errors.push(format!(
                        "value of {k} must be one of: {}, got: {}",
                        ch.iter()
                            .map(|c| c
                                .as_str()
                                .map(String::from)
                                .unwrap_or_else(|| c.to_string()))
                            .collect::<Vec<_>>()
                            .join(", "),
                        v.as_str()
                            .map(String::from)
                            .unwrap_or_else(|| v.to_string())
                    ));
                }
                out.insert(k.clone(), v);
            }
        }
    }
    let unsupported: Vec<&String> = provided.keys().filter(|k| !spec.contains_key(*k)).collect();
    if !unsupported.is_empty() {
        errors.push(format!(
            "{}. Supported parameters include: {}.",
            unsupported
                .iter()
                .map(|k| k.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            spec.keys().cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    let _ = ctx;
    if errors.is_empty() {
        let mut r = res(false);
        r.insert("msg".into(), "The arg spec validation passed".into());
        r.insert("validate_args_context".into(), json!({}));
        return Ok(r);
    }
    let mut r = fail(format!(
        "Validation of arguments failed:\n{}",
        errors.join("\n")
    ));
    r.insert(
        "argument_errors".into(),
        Value::Array(errors.into_iter().map(Value::String).collect()),
    );
    r.insert("argument_spec_data".into(), Value::Object(spec.clone()));
    r.insert("validate_args_context".into(), json!({}));
    Ok(r)
}

/// `win_*` modules: Windows targets are out of scope; fail loudly instead of "unsupported module".
pub(super) fn windows_unsupported(module: &str) -> Res {
    fail(format!(
        "{module}: Windows targets (winrm/psrp) are not supported by ransible; use ansible-playbook for Windows hosts"
    ))
}
