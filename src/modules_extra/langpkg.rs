//! Built-in modules: langpkg.
#![allow(unused_imports)]
use super::*;

// ---------- language package managers ----------

pub(super) fn npm(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name");
    let exe = st(a, "executable").unwrap_or_else(|| "npm".into());
    let global = if bo(a, "global", false) { " -g" } else { "" };
    let pre = st(a, "path")
        .map(|p| format!("cd {} && ", q(&p)))
        .unwrap_or_default();
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let Some(name) = name else {
        if ctx.check {
            return Ok(res(true));
        }
        let o = run_sh(ctx, &format!("{pre}{} install", q(&exe)))?;
        return Ok(ok_or_fail(o.clone(), "npm install")
            .unwrap_or_else(|| res(!o.stdout.contains("up to date"))));
    };
    let spec = match st(a, "version") {
        Some(v) => format!("{name}@{v}"),
        None => name.clone(),
    };
    let have = run_sh(
        ctx,
        &format!(
            "{pre}{} ls{global} --depth=0 {} 2>/dev/null",
            q(&exe),
            q(&name)
        ),
    )?;
    let installed = have.rc == 0 && have.stdout.contains(&name);
    let version_ok = st(a, "version")
        .map(|v| have.stdout.contains(&format!("{name}@{v}")))
        .unwrap_or(true);
    let cmd = match state.as_str() {
        "absent" if installed => Some(format!("{pre}{} uninstall{global} {}", q(&exe), q(&name))),
        "latest" => Some(format!(
            "{pre}{} install{global} {}@latest",
            q(&exe),
            q(&name)
        )),
        "present" if !installed || !version_ok => {
            Some(format!("{pre}{} install{global} {}", q(&exe), q(&spec)))
        }
        _ => None,
    };
    match cmd {
        Some(c) => {
            if !ctx.check
                && let Some(f) = ok_or_fail(run_sh(ctx, &c)?, "npm")
            {
                return Ok(f);
            }
            Ok(res(state != "latest" || !ctx.check))
        }
        None => Ok(res(false)),
    }
}

pub(super) fn gem(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    let exe = st(a, "executable").unwrap_or_else(|| "gem".into());
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let ver = st(a, "version");
    let vflag = ver
        .as_ref()
        .map(|v| format!(" -v {}", q(v)))
        .unwrap_or_default();
    let installed = run_sh(ctx, &format!("{} list -i{vflag} {}", q(&exe), q(&name)))?
        .stdout
        .trim()
        == "true";
    let user = if bo(a, "user_install", true) && !ctx.conn.become_user.is_some() {
        " --user-install"
    } else {
        ""
    };
    let cmd = match state.as_str() {
        "absent" if installed => Some(format!("{} uninstall -x -a {}{vflag}", q(&exe), q(&name))),
        "present" | "latest" if !installed || state == "latest" => Some(format!(
            "{} install --no-document{user}{vflag} {}",
            q(&exe),
            q(&name)
        )),
        _ => None,
    };
    match cmd {
        Some(c) => {
            if !ctx.check
                && let Some(f) = ok_or_fail(run_sh(ctx, &c)?, "gem")
            {
                return Ok(f);
            }
            Ok(res(true))
        }
        None => Ok(res(false)),
    }
}

pub(super) fn debconf(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    let (Some(question), Some(vtype)) = (st(a, "question"), st(a, "vtype")) else {
        return Ok(res(false));
    };
    let value = st(a, "value").unwrap_or_default();
    let cur = run_sh(
        ctx,
        &format!(
            "debconf-show {} 2>/dev/null | grep -F ' {question}:' | sed 's/^[* ]*[^:]*: *//'",
            q(&name)
        ),
    )?
    .stdout
    .trim()
    .to_string();
    if cur == value {
        return Ok(res(false));
    }
    if !ctx.check {
        let o = ctx.conn.exec_stdin(
            "debconf-set-selections",
            format!("{name} {question} {vtype} {value}\n").as_bytes(),
        )?;
        if let Some(f) = ok_or_fail(o, "debconf-set-selections") {
            return Ok(f);
        }
        if bo(a, "unseen", false) {
            let _ = ctx.conn.exec_stdin(
                "debconf-communicate",
                format!("FSET {question} seen false\n").as_bytes(),
            );
        }
    }
    Ok(res(true))
}

pub(super) fn snap(a: &Args, ctx: &Ctx) -> Result<Res> {
    let names = list(a, "name");
    if names.is_empty() {
        return Ok(fail("missing required arguments: name"));
    }
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    if !matches!(
        state.as_str(),
        "absent" | "present" | "enabled" | "disabled"
    ) {
        return Ok(fail(format!(
            "value of state must be one of: absent, enabled, disabled, present, got: {state}"
        )));
    }
    if a.get("channel").is_some() && a.get("revision").is_some() {
        return Ok(fail("parameters are mutually exclusive: channel|revision"));
    }
    let version = run_sh(ctx, "snap version")?;
    if version.rc != 0 {
        let mut f = fail(format!(
            "Failed to find required executable \"snap\" in paths: {}{}",
            version.stdout.trim(),
            version.stderr.trim()
        ));
        f.insert("changed".into(), false.into());
        return Ok(f);
    }
    let mut ver: serde_json::Map<String, Value> = serde_json::Map::new();
    for l in version.stdout.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() == 2 {
            ver.insert(f[0].to_string(), f[1].to_string().into());
        }
    }
    let list_out = run_sh(ctx, "snap list 2>/dev/null")?.stdout;
    let mut installed: std::collections::HashMap<String, (String, String, String)> =
        Default::default();
    for l in list_out.lines().skip(1) {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() >= 6 {
            installed.insert(
                f[0].to_string(),
                (f[2].to_string(), f[3].to_string(), f[5..].join(" ")),
            );
        }
    }
    let channel_arg = st(a, "channel");
    let revision_arg = a.get("revision").and_then(|v| v.as_i64());
    let classic = bo(a, "classic", false);
    let dangerous = bo(a, "dangerous", false);
    let devmode = bo(a, "devmode", false);
    let mut changed = false;
    let mut actionable: Vec<String> = vec![];
    let mut msg = String::new();
    let mut cmd_repr: Option<String> = None;
    match state.as_str() {
        "present" => {
            for n in &names {
                let cur = installed.get(n);
                let need_install = cur.is_none();
                let mismatch = cur.is_some_and(|(rev, ch, _)| {
                    revision_arg.is_some_and(|r| rev != &r.to_string())
                        || channel_arg.as_ref().is_some_and(|c| {
                            let c = c.as_str();
                            ch != c && ch != &format!("latest/{c}")
                        })
                });
                if need_install || mismatch {
                    changed = true;
                    actionable.push(n.clone());
                    if !ctx.check {
                        let mut flags = String::new();
                        if classic {
                            flags += " --classic";
                        }
                        if let Some(c) = &channel_arg
                            && c != "stable"
                        {
                            flags += &format!(" --channel {}", q(c));
                        }
                        if let Some(r) = revision_arg {
                            flags += &format!(" --revision {r}");
                        }
                        if dangerous {
                            flags += " --dangerous";
                        }
                        if devmode {
                            flags += " --devmode";
                        }
                        let verb = if need_install { "install" } else { "refresh" };
                        let cmd = format!("snap {verb}{flags} {}", q(n));
                        let o = run_sh(ctx, &cmd)?;
                        if o.rc != 0 {
                            let err = o.stderr.trim();
                            if err.contains("published using classic confinement") {
                                msg = format!(
                                    "Couldn't install {} because it requires classic confinement",
                                    n
                                );
                            } else {
                                msg = format!(
                                    "Ooops! Snap installation failed while executing 'snap {verb}{flags} {}', please examine logs and error output for more details.",
                                    n
                                );
                            }
                            break;
                        }
                    }
                }
            }
        }
        "absent" => {
            for n in &names {
                if installed.contains_key(n) {
                    changed = true;
                    actionable.push(n.clone());
                    if !ctx.check {
                        let o = run_sh(ctx, &format!("snap remove {}", q(n)))?;
                        if o.rc != 0 {
                            msg = format!(
                                "Ooops! Snap operation failed while executing 'snap remove {}', please examine logs and error output for more details.",
                                n
                            );
                            break;
                        }
                    }
                }
            }
        }
        "enabled" => {
            for n in &names {
                let en = run_sh(ctx, &format!("snap list {} 2>/dev/null", q(n)))?;
                let enabled = if en.rc != 0 {
                    None
                } else {
                    en.stdout.lines().nth(1).map(|l| {
                        let f: Vec<&str> = l.split_whitespace().collect();
                        let notes = f.get(5).copied().unwrap_or("");
                        !notes.split(',').any(|x| x.trim() == "disabled")
                    })
                };
                // real `not is_snap_enabled(s)` treats missing snap (None) as actionable
                if !enabled.unwrap_or(false) {
                    changed = true;
                    actionable.push(n.clone());
                    if !ctx.check {
                        let o = run_sh(ctx, &format!("snap enable {}", q(n)))?;
                        if o.rc != 0 {
                            msg = format!(
                                "Ooops! Snap operation failed while executing 'snap enable {}', please examine logs and error output for more details.",
                                n
                            );
                            break;
                        }
                    }
                }
            }
        }
        _ => {
            for n in &names {
                let en = run_sh(ctx, &format!("snap list {} 2>/dev/null", q(n)))?;
                let enabled_now = if en.rc != 0 {
                    false
                } else {
                    en.stdout.lines().nth(1).is_some_and(|l| {
                        let f: Vec<&str> = l.split_whitespace().collect();
                        let notes = f.get(5).copied().unwrap_or("");
                        !notes.split(',').any(|x| x.trim() == "disabled")
                    })
                };
                if enabled_now {
                    changed = true;
                    actionable.push(n.clone());
                    if !ctx.check {
                        let o = run_sh(ctx, &format!("snap disable {}", q(n)))?;
                        if o.rc != 0 {
                            msg = format!(
                                "Ooops! Snap operation failed while executing 'snap disable {}', please examine logs and error output for more details.",
                                n
                            );
                            break;
                        }
                    }
                }
            }
        }
    }
    if !ctx.check && !actionable.is_empty() {
        let base: Vec<&str> = match state.as_str() {
            "present" => vec![
                "state",
                "classic",
                "channel",
                "revision",
                "dangerous",
                "devmode",
            ],
            _ => vec!["classic", "channel", "state"],
        };
        let mut all: Vec<String> = base.iter().map(|x| format!("'{x}'")).collect();
        all.extend(actionable.iter().map(|n| format!("'{n}'")));
        cmd_repr = Some(format!("[{}]", all.join(", ")));
    }
    if !msg.is_empty() {
        let mut f = fail(msg);
        f.insert("changed".into(), false.into());
        return Ok(f);
    }
    let mut r = res(changed);
    r.insert("version".into(), Value::Object(ver));
    if let Some(c) = cmd_repr {
        r.insert("cmd".into(), c.into());
    }
    match state.as_str() {
        "present" => {
            r.insert("classic".into(), classic.into());
            r.insert(
                "channel".into(),
                channel_arg.unwrap_or_else(|| "stable".into()).into(),
            );
            r.insert(
                "revision".into(),
                revision_arg.map(Value::from).unwrap_or(Value::Null),
            );
            r.insert(
                "snap_names".into(),
                Value::Array(names.iter().cloned().map(Value::from).collect()),
            );
            if !actionable.is_empty() {
                r.insert(
                    "snaps_installed".into(),
                    Value::Array(actionable.into_iter().map(Value::from).collect()),
                );
            }
        }
        "absent" if !actionable.is_empty() => {
            r.insert(
                "snaps_removed".into(),
                Value::Array(actionable.into_iter().map(Value::from).collect()),
            );
        }
        "enabled" if !actionable.is_empty() => {
            r.insert(
                "snaps_enabled".into(),
                Value::Array(actionable.into_iter().map(Value::from).collect()),
            );
        }
        "disabled" if !actionable.is_empty() => {
            r.insert(
                "snaps_disabled".into(),
                Value::Array(actionable.into_iter().map(Value::from).collect()),
            );
        }
        _ => {}
    }
    Ok(r)
}
