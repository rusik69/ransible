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
    let absent = st(a, "state").as_deref() == Some("absent");
    let mut changed = false;
    for n in names {
        let have = run_sh(ctx, &format!("snap list {} >/dev/null 2>&1", q(&n)))?.rc == 0;
        if have == !absent {
            continue;
        }
        changed = true;
        if !ctx.check {
            let cmd = if absent {
                format!("snap remove {}", q(&n))
            } else {
                format!(
                    "snap install {}{}",
                    if bo(a, "classic", false) {
                        "--classic "
                    } else {
                        ""
                    },
                    q(&n)
                )
            };
            if let Some(f) = ok_or_fail(run_sh(ctx, &cmd)?, "snap") {
                return Ok(f);
            }
        }
    }
    Ok(res(changed))
}
