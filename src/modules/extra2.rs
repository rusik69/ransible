//! Built-in modules: more system/network/container/database modules implemented over CLIs.
#![allow(unused_imports)]
use super::*;

fn sh(ctx: &Ctx, cmd: &str) -> Result<crate::conn::Output> {
    ctx.conn.exec(cmd)
}

fn ok_msg(changed: bool, msg: impl Into<String>) -> Res {
    let mut r = res(changed);
    r.insert("msg".into(), Value::String(msg.into()));
    r
}

fn present(a: &Args) -> bool {
    !matches!(st(a, "state").as_deref(), Some("absent"))
}

/// Run `cmd` unless in check mode; map a failure to a failed result.
fn apply(ctx: &Ctx, cmd: &str) -> Result<Option<Res>> {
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
    let mut vars = Map::new();
    for l in &lines {
        if let Some((k, v)) = l.split_once('=')
            && !k.is_empty()
            && !k.contains(' ')
            && !l.starts_with('#')
        {
            vars.insert(k.to_string(), v.to_string().into());
        }
    }
    r.insert("vars".into(), Value::Object(vars));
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
    let base = format!("{bin} -t {}", q(&table));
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
    if let Some(j) = st(a, "jump") {
        spec_s += &format!(" -j {}", q(&j));
        if let Some(r) = st(a, "reject_with") {
            spec_s += &format!(" --reject-with {}", q(&r));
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

// ---------------------------------------------------------------- storage

pub(super) fn lvg(a: &Args, ctx: &Ctx) -> Result<Res> {
    let vg = st(a, "vg").ok_or_else(|| anyhow!("missing required arguments: vg"))?;
    let exists = sh(ctx, &format!("vgs {} >/dev/null 2>&1", q(&vg)))?.rc == 0;
    if !present(a) {
        if !exists {
            return Ok(res(false));
        }
        let force = if bo(a, "force", false) { "-f " } else { "" };
        if let Some(r) = apply(ctx, &format!("vgremove {force}-y {}", q(&vg)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    let pvs = list(a, "pvs");
    if !exists {
        if pvs.is_empty() {
            return Ok(fail("No physical volumes given."));
        }
        let pv = pvs.iter().map(|p| q(p)).collect::<Vec<_>>().join(" ");
        let opts = st(a, "pesize")
            .map(|p| format!("-s {}m ", p.trim_end_matches(['m', 'M'])))
            .unwrap_or_default();
        if let Some(r) = apply(
            ctx,
            &format!("pvcreate -y {pv} && vgcreate {opts}{} {pv}", q(&vg)),
        )? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    let have = sh(ctx, &format!("vgs --noheadings -o pv_name {}", q(&vg)))?.stdout;
    let missing: Vec<&String> = pvs.iter().filter(|p| !have.contains(p.as_str())).collect();
    if missing.is_empty() {
        return Ok(res(false));
    }
    let pv = missing.iter().map(|p| q(p)).collect::<Vec<_>>().join(" ");
    if let Some(r) = apply(
        ctx,
        &format!("pvcreate -y {pv} && vgextend {} {pv}", q(&vg)),
    )? {
        return Ok(r);
    }
    Ok(res(true))
}

fn size_mb(s: &str) -> Option<String> {
    let s = s.trim();
    if s.ends_with('%') || s.contains("%") {
        return None;
    }
    let (n, u) = s.split_at(
        s.find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(s.len()),
    );
    let n: f64 = n.parse().ok()?;
    let mb = match u.to_lowercase().as_str() {
        "" | "m" => n,
        "g" => n * 1024.0,
        "t" => n * 1024.0 * 1024.0,
        "k" => n / 1024.0,
        "b" => n / 1048576.0,
        _ => return None,
    };
    Some(format!("{}", mb.round() as i64))
}

pub(super) fn lvol(a: &Args, ctx: &Ctx) -> Result<Res> {
    let vg = st(a, "vg").ok_or_else(|| anyhow!("missing required arguments: vg"))?;
    let lv = st(a, "lv").ok_or_else(|| anyhow!("missing required arguments: lv"))?;
    let path = format!("{vg}/{lv}");
    let exists = sh(ctx, &format!("lvs {} >/dev/null 2>&1", q(&path)))?.rc == 0;
    if !present(a) {
        if !exists {
            return Ok(res(false));
        }
        let force = if bo(a, "force", false) { "-f " } else { "" };
        if let Some(r) = apply(ctx, &format!("lvremove {force}-y {}", q(&path)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    let size = st(a, "size");
    if !exists {
        let sz = size.ok_or_else(|| anyhow!("size required to create a logical volume"))?;
        let arg = match size_mb(&sz) {
            Some(mb) => format!("-L {mb}m"),
            None => format!("-l {}", q(&sz)),
        };
        let extra = st(a, "opts").unwrap_or_default();
        if let Some(r) = apply(
            ctx,
            &format!("lvcreate -y {arg} {extra} -n {} {}", q(&lv), q(&vg)),
        )? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    if let Some(sz) = size.and_then(|s| size_mb(&s)) {
        let cur: f64 = sh(
            ctx,
            &format!(
                "lvs --noheadings --units m --nosuffix -o lv_size {}",
                q(&path)
            ),
        )?
        .stdout
        .trim()
        .parse()
        .unwrap_or(0.0);
        let want: f64 = sz.parse().unwrap_or(0.0);
        if (cur - want).abs() < 1.0 {
            return Ok(res(false));
        }
        if want > cur {
            let fs = if bo(a, "resizefs", false) { "-r " } else { "" };
            if let Some(r) = apply(ctx, &format!("lvextend -y {fs}-L {sz}m {}", q(&path)))? {
                return Ok(r);
            }
            return Ok(res(true));
        }
        if !bo(a, "force", false) {
            return Ok(fail(
                "Sorry, no shrinking of logical volume without force=yes",
            ));
        }
        if let Some(r) = apply(ctx, &format!("lvreduce -y -f -L {sz}m {}", q(&path)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    Ok(res(false))
}

pub(super) fn filesystem(a: &Args, ctx: &Ctx) -> Result<Res> {
    let dev = st(a, "dev").ok_or_else(|| anyhow!("missing required arguments: dev"))?;
    let fstype = st(a, "fstype").unwrap_or_default();
    let force = bo(a, "force", false);
    let cur = sh(
        ctx,
        &format!("blkid -o value -s TYPE {} 2>/dev/null", q(&dev)),
    )?
    .stdout
    .trim()
    .to_string();
    if st(a, "state").as_deref() == Some("absent") {
        if cur.is_empty() {
            return Ok(res(false));
        }
        if let Some(r) = apply(ctx, &format!("wipefs -a {}", q(&dev)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    if cur == fstype {
        if bo(a, "resizefs", false) && !ctx.check {
            let _ = sh(ctx, &format!("resize2fs {} 2>/dev/null", q(&dev)));
        }
        return Ok(res(false));
    }
    if !cur.is_empty() && !force {
        return Ok(fail(format!(
            "{dev} is already formatted as {cur} (use force=yes)"
        )));
    }
    let opts = st(a, "opts").unwrap_or_default();
    let mk = match fstype.as_str() {
        "xfs" => format!(
            "mkfs.xfs {} {opts} {}",
            if force { "-f" } else { "" },
            q(&dev)
        ),
        "vfat" => format!("mkfs.vfat {opts} {}", q(&dev)),
        "swap" => format!("mkswap {opts} {}", q(&dev)),
        t => format!(
            "mkfs.{t} {} {opts} {}",
            if force { "-F" } else { "" },
            q(&dev)
        ),
    };
    if let Some(r) = apply(ctx, &mk)? {
        return Ok(r);
    }
    Ok(res(true))
}

pub(super) fn parted(a: &Args, ctx: &Ctx) -> Result<Res> {
    let dev = st(a, "device").ok_or_else(|| anyhow!("missing required arguments: device"))?;
    let label = st(a, "label");
    let info = sh(
        ctx,
        &format!("parted -s -m {} unit MiB print 2>&1", q(&dev)),
    )?;
    let has_label = info.rc == 0 && !info.stdout.contains("unrecognised disk label");
    let mut changed = false;
    if let Some(l) = &label
        && (!has_label
            || !info
                .stdout
                .lines()
                .nth(1)
                .unwrap_or("")
                .contains(&format!(":{l}:")))
    {
        changed = true;
        if let Some(r) = apply(ctx, &format!("parted -s {} mklabel {}", q(&dev), q(l)))? {
            return Ok(r);
        }
    }
    if let Some(n) = st(a, "number") {
        let exists = info.stdout.lines().any(|l| l.starts_with(&format!("{n}:")));
        if present(a) {
            if !exists {
                let (s, e) = (
                    st(a, "part_start").unwrap_or_else(|| "0%".into()),
                    st(a, "part_end").unwrap_or_else(|| "100%".into()),
                );
                let t = st(a, "part_type").unwrap_or_else(|| "primary".into());
                if let Some(r) = apply(
                    ctx,
                    &format!("parted -s -a optimal {} mkpart {t} {s} {e}", q(&dev)),
                )? {
                    return Ok(r);
                }
                changed = true;
            }
            for f in list(a, "flags") {
                if !info.stdout.contains(&f) || !exists {
                    if let Some(r) =
                        apply(ctx, &format!("parted -s {} set {n} {} on", q(&dev), q(&f)))?
                    {
                        return Ok(r);
                    }
                    changed = true;
                }
            }
        } else if exists {
            if let Some(r) = apply(ctx, &format!("parted -s {} rm {n}", q(&dev)))? {
                return Ok(r);
            }
            changed = true;
        }
    }
    Ok(res(changed))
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

// ---------------------------------------------------------------- containers (docker / podman CLI)

fn ctr_bin(ctx: &Ctx, a: &Args) -> Result<String> {
    if let Some(b) = st(a, "container_engine") {
        return Ok(b);
    }
    for b in ["docker", "podman"] {
        if sh(ctx, &format!("command -v {b} >/dev/null"))?.rc == 0 {
            return Ok(b.to_string());
        }
    }
    bail!("neither docker nor podman found")
}

pub(super) fn docker_image(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = ctr_bin(ctx, a)?;
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let tag = st(a, "tag");
    let full = match &tag {
        Some(t) if !name.contains(':') => format!("{name}:{t}"),
        _ => name.clone(),
    };
    let exists = sh(
        ctx,
        &format!("{bin} image inspect {} >/dev/null 2>&1", q(&full)),
    )?
    .rc == 0;
    match st(a, "state").as_deref().unwrap_or("present") {
        "absent" => {
            if !exists {
                return Ok(res(false));
            }
            if let Some(r) = apply(
                ctx,
                &format!(
                    "{bin} rmi {}{}",
                    if bo(a, "force_absent", false) {
                        "-f "
                    } else {
                        ""
                    },
                    q(&full)
                ),
            )? {
                return Ok(r);
            }
            Ok(res(true))
        }
        _ => {
            let source = st(a, "source").unwrap_or_else(|| {
                if a.contains_key("build") {
                    "build".into()
                } else {
                    "pull".into()
                }
            });
            let force = bo(a, "force_source", false);
            if exists && !force && source != "build" {
                return Ok(res(false));
            }
            if source == "build" {
                let path = a
                    .get("build")
                    .and_then(|b| b.get("path"))
                    .and_then(|p| p.as_str())
                    .unwrap_or(".")
                    .to_string();
                if exists && !force && !bo(a, "force_build", false) {
                    return Ok(res(false));
                }
                if let Some(r) = apply(ctx, &format!("{bin} build -t {} {}", q(&full), q(&path)))? {
                    return Ok(r);
                }
            } else if let Some(r) = apply(ctx, &format!("{bin} pull {}", q(&full)))? {
                return Ok(r);
            }
            let mut r = res(true);
            r.insert("image".into(), json!({"Name": full}));
            Ok(r)
        }
    }
}

pub(super) fn docker_network(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = ctr_bin(ctx, a)?;
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let exists = sh(
        ctx,
        &format!("{bin} network inspect {} >/dev/null 2>&1", q(&name)),
    )?
    .rc == 0;
    if st(a, "state").as_deref() == Some("absent") {
        if !exists {
            return Ok(res(false));
        }
        if let Some(r) = apply(ctx, &format!("{bin} network rm {}", q(&name)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    if exists {
        return Ok(res(false));
    }
    let mut cmd = format!("{bin} network create");
    if let Some(d) = st(a, "driver") {
        cmd += &format!(" --driver {}", q(&d));
    }
    if let Some(Value::Array(cfgs)) = a.get("ipam_config") {
        for c in cfgs {
            if let Some(s) = c.get("subnet").and_then(|s| s.as_str()) {
                cmd += &format!(" --subnet {}", q(s));
            }
            if let Some(g) = c.get("gateway").and_then(|s| s.as_str()) {
                cmd += &format!(" --gateway {}", q(g));
            }
        }
    }
    if bo(a, "internal", false) {
        cmd += " --internal";
    }
    if let Some(Value::Object(l)) = a.get("labels") {
        for (k, v) in l {
            cmd += &format!(
                " --label {}",
                q(&format!("{k}={}", v.as_str().unwrap_or("")))
            );
        }
    }
    if let Some(r) = apply(ctx, &format!("{cmd} {}", q(&name)))? {
        return Ok(r);
    }
    Ok(res(true))
}

pub(super) fn docker_volume(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = ctr_bin(ctx, a)?;
    let name = st(a, "name")
        .or_else(|| st(a, "volume_name"))
        .ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let exists = sh(
        ctx,
        &format!("{bin} volume inspect {} >/dev/null 2>&1", q(&name)),
    )?
    .rc == 0;
    if st(a, "state").as_deref() == Some("absent") {
        if !exists {
            return Ok(res(false));
        }
        if let Some(r) = apply(ctx, &format!("{bin} volume rm {}", q(&name)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    if exists {
        return Ok(res(false));
    }
    let mut cmd = format!("{bin} volume create");
    if let Some(d) = st(a, "driver") {
        cmd += &format!(" --driver {}", q(&d));
    }
    if let Some(Value::Object(o)) = a.get("driver_options") {
        for (k, v) in o {
            cmd += &format!(" --opt {}", q(&format!("{k}={}", v.as_str().unwrap_or(""))));
        }
    }
    if let Some(r) = apply(ctx, &format!("{cmd} {}", q(&name)))? {
        return Ok(r);
    }
    Ok(res(true))
}

pub(super) fn docker_container(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = ctr_bin(ctx, a)?;
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let state = st(a, "state").unwrap_or_else(|| "started".into());
    let insp = sh(
        ctx,
        &format!(
            "{bin} inspect --format '{{{{.State.Running}}}}|{{{{.Config.Image}}}}' {} 2>/dev/null",
            q(&name)
        ),
    )?;
    let exists = insp.rc == 0;
    let (running, cur_image) = insp
        .stdout
        .trim()
        .split_once('|')
        .map(|(r, i)| (r == "true", i.to_string()))
        .unwrap_or((false, String::new()));
    let image = st(a, "image");
    let mut changed = false;
    let recreate = bo(a, "recreate", false)
        || (exists
            && image
                .as_ref()
                .is_some_and(|i| *i != cur_image && !cur_image.is_empty())
            && state != "absent");
    if state == "absent" {
        if exists {
            if let Some(r) = apply(ctx, &format!("{bin} rm -f {}", q(&name)))? {
                return Ok(r);
            }
            changed = true;
        }
        return Ok(res(changed));
    }
    if exists && recreate {
        if let Some(r) = apply(ctx, &format!("{bin} rm -f {}", q(&name)))? {
            return Ok(r);
        }
        changed = true;
    }
    let exists_now = exists && !recreate;
    if !exists_now {
        let img = image.ok_or_else(|| anyhow!("image is required to create a container"))?;
        if bo(a, "pull", false) || st(a, "pull").as_deref() == Some("always") {
            sh(ctx, &format!("{bin} pull {}", q(&img)))?;
        }
        let mut cmd = format!("{bin} create --name {}", q(&name));
        for p in list(a, "published_ports")
            .into_iter()
            .chain(list(a, "ports"))
        {
            cmd += &format!(" -p {}", q(&p));
        }
        match a.get("env") {
            Some(Value::Object(e)) => {
                for (k, v) in e {
                    cmd += &format!(
                        " -e {}",
                        q(&format!(
                            "{k}={}",
                            v.as_str()
                                .map(String::from)
                                .unwrap_or_else(|| v.to_string())
                        ))
                    );
                }
            }
            Some(Value::Array(e)) => {
                for v in e {
                    cmd += &format!(" -e {}", q(v.as_str().unwrap_or("")));
                }
            }
            _ => {}
        }
        for v in list(a, "volumes") {
            cmd += &format!(" -v {}", q(&v));
        }
        if let Some(rp) = st(a, "restart_policy") {
            cmd += &format!(" --restart {}", q(&rp));
        }
        if let Some(n) = st(a, "network_mode") {
            cmd += &format!(" --network {}", q(&n));
        }
        if let Some(h) = st(a, "hostname") {
            cmd += &format!(" --hostname {}", q(&h));
        }
        if let Some(u) = st(a, "user") {
            cmd += &format!(" --user {}", q(&u));
        }
        if bo(a, "privileged", false) {
            cmd += " --privileged";
        }
        if let Some(Value::Object(l)) = a.get("labels") {
            for (k, v) in l {
                cmd += &format!(
                    " --label {}",
                    q(&format!("{k}={}", v.as_str().unwrap_or("")))
                );
            }
        }
        for c in list(a, "capabilities") {
            cmd += &format!(" --cap-add {}", q(&c));
        }
        cmd += &format!(" {}", q(&img));
        match a.get("command") {
            Some(Value::Array(c)) => {
                for x in c {
                    cmd += &format!(" {}", q(x.as_str().unwrap_or("")));
                }
            }
            Some(Value::String(c)) => cmd += &format!(" {c}"),
            _ => {}
        }
        if let Some(r) = apply(ctx, &cmd)? {
            return Ok(r);
        }
        changed = true;
    }
    let running_now = if exists_now { running } else { false };
    match state.as_str() {
        "started" | "present" if state == "started" && !running_now => {
            if let Some(r) = apply(ctx, &format!("{bin} start {}", q(&name)))? {
                return Ok(r);
            }
            changed = true;
        }
        "stopped" if running_now => {
            if let Some(r) = apply(ctx, &format!("{bin} stop {}", q(&name)))? {
                return Ok(r);
            }
            changed = true;
        }
        _ => {}
    }
    if bo(a, "restart", false) && exists_now {
        if let Some(r) = apply(ctx, &format!("{bin} restart {}", q(&name)))? {
            return Ok(r);
        }
        changed = true;
    }
    let mut r = res(changed);
    r.insert("container".into(), json!({"Name": name}));
    Ok(r)
}

pub(super) fn docker_compose_v2(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = ctr_bin(ctx, a)?;
    let project = st(a, "project_src").unwrap_or_else(|| ".".into());
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let compose = if bin == "podman" {
        "podman compose"
    } else {
        "docker compose"
    };
    let files: String = list(a, "files")
        .iter()
        .map(|f| format!(" -f {}", q(f)))
        .collect();
    let pn = st(a, "project_name")
        .map(|p| format!(" -p {}", q(&p)))
        .unwrap_or_default();
    let base = format!("cd {} && {compose}{files}{pn}", q(&project));
    match state.as_str() {
        "absent" => {
            let ps = sh(ctx, &format!("{base} ps -q"))?.stdout;
            if ps.trim().is_empty() {
                return Ok(res(false));
            }
            if let Some(r) = apply(
                ctx,
                &format!(
                    "{base} down{}",
                    if bo(a, "remove_volumes", false) {
                        " -v"
                    } else {
                        ""
                    }
                ),
            )? {
                return Ok(r);
            }
            Ok(res(true))
        }
        "restarted" => {
            if let Some(r) = apply(ctx, &format!("{base} restart"))? {
                return Ok(r);
            }
            Ok(res(true))
        }
        "stopped" => {
            let run = sh(ctx, &format!("{base} ps -q --status running"))?.stdout;
            if run.trim().is_empty() {
                return Ok(res(false));
            }
            if let Some(r) = apply(ctx, &format!("{base} stop"))? {
                return Ok(r);
            }
            Ok(res(true))
        }
        _ => {
            // changed iff `up` would start/recreate something: compare container ids around the call
            let before = sh(ctx, &format!("{base} ps -q"))?.stdout;
            let pull = if st(a, "pull").as_deref() == Some("always") {
                " --pull always"
            } else {
                ""
            };
            if ctx.check {
                return Ok(res(before.trim().is_empty()));
            }
            let o = sh(
                ctx,
                &format!(
                    "{base} up -d{pull}{}",
                    if bo(a, "build", false) {
                        " --build"
                    } else {
                        ""
                    }
                ),
            )?;
            if o.rc != 0 {
                return Ok(fail(format!("{}{}", o.stdout.trim(), o.stderr.trim())));
            }
            let after = sh(ctx, &format!("{base} ps -q"))?.stdout;
            let changed = before != after
                || o.stderr.contains("Started")
                || o.stderr.contains("Created")
                || o.stderr.contains("Recreated");
            Ok(res(changed))
        }
    }
}

// ---------------------------------------------------------------- PostgreSQL via psql

fn psql_cmd(a: &Args, db: &str, sql: &str) -> String {
    let user = st(a, "login_user").unwrap_or_else(|| "postgres".into());
    let host = st(a, "login_host");
    let mut c = String::new();
    if let Some(pw) = st(a, "login_password") {
        c += &format!("PGPASSWORD={} ", q(&pw));
    }
    let local = host.is_none() && st(a, "login_password").is_none();
    let pre = if local && user == "postgres" {
        "sudo -u postgres "
    } else {
        ""
    };
    c += pre;
    c += "psql -X -A -t -v ON_ERROR_STOP=1";
    if let Some(h) = host {
        c += &format!(" -h {}", q(&h));
    }
    if let Some(p) = st(a, "login_port") {
        c += &format!(" -p {}", q(&p));
    }
    if !local || user != "postgres" {
        c += &format!(" -U {}", q(&user));
    }
    c += &format!(" -d {} -c {}", q(db), q(sql));
    c
}

fn pg_lit(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
fn pg_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

pub(super) fn postgresql_query(a: &Args, ctx: &Ctx) -> Result<Res> {
    let db = st(a, "db")
        .or_else(|| st(a, "login_db"))
        .unwrap_or_else(|| "postgres".into());
    let sql = st(a, "query").ok_or_else(|| anyhow!("missing required arguments: query"))?;
    if ctx.check {
        return Ok(res(false));
    }
    let o = sh(ctx, &psql_cmd(a, &db, &sql))?;
    if o.rc != 0 {
        return Ok(fail(o.stderr.trim().to_string()));
    }
    let rows: Vec<Value> = o
        .stdout
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| json!({"row": l}))
        .collect();
    let mut r = res(!sql.trim_start().to_lowercase().starts_with("select"));
    r.insert("query".into(), sql.into());
    r.insert("rowcount".into(), (rows.len() as i64).into());
    r.insert("query_result".into(), Value::Array(rows));
    r.insert(
        "statusmessage".into(),
        o.stdout.lines().last().unwrap_or("").to_string().into(),
    );
    Ok(r)
}

pub(super) fn postgresql_db(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name")
        .or_else(|| st(a, "db"))
        .ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let q1 = |sql: &str| -> Result<crate::conn::Output> { sh(ctx, &psql_cmd(a, "postgres", sql)) };
    let exists = q1(&format!(
        "SELECT 1 FROM pg_database WHERE datname={}",
        pg_lit(&name)
    ))?
    .stdout
    .trim()
        == "1";
    if st(a, "state").as_deref() == Some("absent") {
        if !exists {
            return Ok(res(false));
        }
        if !ctx.check {
            let o = q1(&format!("DROP DATABASE {}", pg_ident(&name)))?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
        }
        return Ok(res(true));
    }
    if exists {
        return Ok(res(false));
    }
    if !ctx.check {
        let mut sql = format!("CREATE DATABASE {}", pg_ident(&name));
        if let Some(o) = st(a, "owner") {
            sql += &format!(" OWNER {}", pg_ident(&o));
        }
        if let Some(e) = st(a, "encoding") {
            sql += &format!(" ENCODING {}", pg_lit(&e));
        }
        if let Some(t) = st(a, "template") {
            sql += &format!(" TEMPLATE {}", pg_ident(&t));
        }
        if let Some(l) = st(a, "lc_collate") {
            sql += &format!(" LC_COLLATE {}", pg_lit(&l));
        }
        if let Some(l) = st(a, "lc_ctype") {
            sql += &format!(" LC_CTYPE {}", pg_lit(&l));
        }
        let o = q1(&sql)?;
        if o.rc != 0 {
            return Ok(fail(o.stderr.trim().to_string()));
        }
    }
    let mut r = res(true);
    r.insert("db".into(), name.into());
    Ok(r)
}

pub(super) fn postgresql_user(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let q1 = |sql: &str| -> Result<crate::conn::Output> { sh(ctx, &psql_cmd(a, "postgres", sql)) };
    let exists = q1(&format!(
        "SELECT 1 FROM pg_roles WHERE rolname={}",
        pg_lit(&name)
    ))?
    .stdout
    .trim()
        == "1";
    if st(a, "state").as_deref() == Some("absent") {
        if !exists {
            return Ok(res(false));
        }
        if !ctx.check {
            let o = q1(&format!("DROP ROLE {}", pg_ident(&name)))?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
        }
        return Ok(res(true));
    }
    let mut opts: Vec<String> = vec![];
    if let Some(p) = st(a, "password") {
        opts.push(format!("PASSWORD {}", pg_lit(&p)));
    }
    for f in list(a, "role_attr_flags") {
        opts.push(f);
    }
    if let Some(e) = st(a, "expires") {
        opts.push(format!("VALID UNTIL {}", pg_lit(&e)));
    }
    let mut changed = false;
    if !exists {
        changed = true;
        if !ctx.check {
            let o = q1(&format!(
                "CREATE ROLE {} WITH LOGIN {}",
                pg_ident(&name),
                opts.join(" ")
            ))?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
        }
    } else if !opts.is_empty() {
        // attribute-only drift check (password hashes are compared with MD5/SCRAM markers, so re-apply only when asked)
        if st(a, "password").is_some() && st(a, "encrypted").is_some()
            || !list(a, "role_attr_flags").is_empty()
        {
            let flags: Vec<String> = list(a, "role_attr_flags")
                .iter()
                .map(|f| f.to_uppercase())
                .collect();
            let cur = q1(&format!(
                "SELECT rolsuper::int||rolcreatedb::int||rolcreaterole::int||rolreplication::int FROM pg_roles WHERE rolname={}",
                pg_lit(&name)
            ))?
            .stdout
            .trim()
            .to_string();
            let want = |k: &str, neg: &str| -> Option<bool> {
                if flags.iter().any(|f| f == k) {
                    Some(true)
                } else if flags.iter().any(|f| f == neg) {
                    Some(false)
                } else {
                    None
                }
            };
            let bits: Vec<char> = cur.chars().collect();
            let drift = [
                ("SUPERUSER", "NOSUPERUSER", 0),
                ("CREATEDB", "NOCREATEDB", 1),
                ("CREATEROLE", "NOCREATEROLE", 2),
                ("REPLICATION", "NOREPLICATION", 3),
            ]
            .iter()
            .any(|(k, n, i)| want(k, n).is_some_and(|w| (bits.get(*i) == Some(&'1')) != w));
            if drift {
                changed = true;
                if !ctx.check {
                    let o = q1(&format!(
                        "ALTER ROLE {} WITH {}",
                        pg_ident(&name),
                        opts.join(" ")
                    ))?;
                    if o.rc != 0 {
                        return Ok(fail(o.stderr.trim().to_string()));
                    }
                }
            }
        }
    }
    Ok(res(changed))
}

pub(super) fn postgresql_ext(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let db = st(a, "db")
        .or_else(|| st(a, "login_db"))
        .unwrap_or_else(|| "postgres".into());
    let exists = sh(
        ctx,
        &psql_cmd(
            a,
            &db,
            &format!("SELECT 1 FROM pg_extension WHERE extname={}", pg_lit(&name)),
        ),
    )?
    .stdout
    .trim()
        == "1";
    let want = present(a);
    if want == exists {
        return Ok(res(false));
    }
    let sql = if want {
        format!("CREATE EXTENSION IF NOT EXISTS {}", pg_ident(&name))
    } else {
        format!("DROP EXTENSION {}", pg_ident(&name))
    };
    if !ctx.check {
        let o = sh(ctx, &psql_cmd(a, &db, &sql))?;
        if o.rc != 0 {
            return Ok(fail(o.stderr.trim().to_string()));
        }
    }
    Ok(res(true))
}

pub(super) fn postgresql_privs(a: &Args, ctx: &Ctx) -> Result<Res> {
    let db = st(a, "database")
        .or_else(|| st(a, "db"))
        .ok_or_else(|| anyhow!("missing required arguments: database"))?;
    let role = st(a, "roles")
        .or_else(|| st(a, "role"))
        .ok_or_else(|| anyhow!("missing required arguments: roles"))?;
    let privs = st(a, "privs").unwrap_or_else(|| "ALL".into());
    let typ = st(a, "type").unwrap_or_else(|| "table".into());
    let objs = st(a, "objs").unwrap_or_default();
    let schema = st(a, "schema").unwrap_or_else(|| "public".into());
    let want = present(a);
    let target = match typ.as_str() {
        "database" => format!("DATABASE {}", pg_ident(&db)),
        "schema" => format!("SCHEMA {}", pg_ident(&objs)),
        "table" if objs == "ALL_IN_SCHEMA" => format!("ALL TABLES IN SCHEMA {}", pg_ident(&schema)),
        "sequence" if objs == "ALL_IN_SCHEMA" => {
            format!("ALL SEQUENCES IN SCHEMA {}", pg_ident(&schema))
        }
        "sequence" => format!("SEQUENCE {}.{}", pg_ident(&schema), pg_ident(&objs)),
        _ => format!("TABLE {}.{}", pg_ident(&schema), pg_ident(&objs)),
    };
    // idempotence: compare ACL text for non-bulk targets
    let acl_sql = match typ.as_str() {
        "database" => Some(format!(
            "SELECT has_database_privilege({}, {}, {})",
            pg_lit(&role),
            pg_lit(&db),
            pg_lit(&privs)
        )),
        "table" if objs != "ALL_IN_SCHEMA" && privs != "ALL" => Some(format!(
            "SELECT has_table_privilege({}, {}, {})",
            pg_lit(&role),
            pg_lit(&format!("{schema}.{objs}")),
            pg_lit(&privs)
        )),
        _ => None,
    };
    if let Some(sql) = acl_sql {
        let has = sh(ctx, &psql_cmd(a, &db, &sql))?.stdout.trim() == "t";
        if has == want {
            return Ok(res(false));
        }
    }
    let sql = if want {
        format!("GRANT {privs} ON {target} TO {}", pg_ident(&role))
    } else {
        format!("REVOKE {privs} ON {target} FROM {}", pg_ident(&role))
    };
    if !ctx.check {
        let o = sh(ctx, &psql_cmd(a, &db, &sql))?;
        if o.rc != 0 {
            return Ok(fail(o.stderr.trim().to_string()));
        }
    }
    Ok(res(true))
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

pub(super) fn mount_facts(_a: &Args, ctx: &Ctx) -> Result<Res> {
    let o = sh(ctx, "cat /proc/mounts")?;
    let mounts: Vec<Value> = o
        .stdout
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.len() >= 4)
                .then(|| json!({"device": f[0], "mount": f[1], "fstype": f[2], "options": f[3]}))
        })
        .collect();
    let mut facts = Map::new();
    facts.insert("mounts".into(), Value::Array(mounts));
    let mut r = res(false);
    r.insert("ansible_facts".into(), Value::Object(facts));
    Ok(r)
}

pub(super) fn patch(a: &Args, ctx: &Ctx) -> Result<Res> {
    let dest = st(a, "basedir")
        .or_else(|| st(a, "dest"))
        .ok_or_else(|| anyhow!("missing required arguments: dest"))?;
    let src = st(a, "src").ok_or_else(|| anyhow!("missing required arguments: src"))?;
    let strip = st(a, "strip").unwrap_or_else(|| "0".into());
    let rev = st(a, "state").as_deref() == Some("absent");
    let r = if rev { "-R " } else { "-N " };
    let base = format!("cd {} && patch -p{strip} {r}", q(&dest));
    let dry = sh(ctx, &format!("{base}--dry-run -i {} 2>&1", q(&src)))?;
    let text = format!("{}{}", dry.stdout, dry.stderr);
    if !rev && text.contains("Reversed (or previously applied) patch detected") {
        return Ok(res(false));
    }
    if rev && (text.contains("Unreversed patch detected") || text.contains("previously applied")) {
        return Ok(res(false));
    }
    if dry.rc != 0 {
        let mut f = fail("Patch does not apply cleanly");
        f.insert("stdout".into(), dry.stdout.into());
        return Ok(f);
    }
    if let Some(f) = apply(ctx, &format!("{base}-i {}", q(&src)))? {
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
