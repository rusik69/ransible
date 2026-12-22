//! Additional package-manager modules: sysupgrade, opkg, slackpkg, xbps.
#![allow(unused_imports)]
use super::*;
use crate::modules::{Args, Ctx, Res, bo, fail, lines, list, res, st};
use crate::template::shell_quote as q;
use serde_json::{Value, json};

fn skip_unsupported_check(fqcn: &str) -> Res {
    let mut r = res(false);
    r.insert("skipped".into(), true.into());
    r.insert(
        "msg".into(),
        format!("remote module ({fqcn}) does not support check mode").into(),
    );
    r
}

fn find_bin(ctx: &Ctx, name: &str) -> Result<Option<String>> {
    let o = ctx.conn.exec(&format!(
        "p=$(command -v {n} 2>/dev/null); if [ -n \"$p\" ]; then printf %s \"$p\"; exit 0; fi; for d in /sbin /usr/sbin /usr/local/sbin; do f=\"$d\"/{bn}; if [ -x \"$f\" ]; then printf %s \"$f\"; exit 0; fi; done; exit 1",
        n = q(name),
        bn = q(name.rsplit('/').next().unwrap_or(name)),
    ))?;
    if o.rc == 0 && !o.stdout.trim().is_empty() {
        Ok(Some(o.stdout.trim().to_string()))
    } else {
        Ok(None)
    }
}

pub(super) fn find_bin_fail(ctx: &Ctx, name: &str) -> Result<std::result::Result<String, Res>> {
    if let Some(p) = find_bin(ctx, name)? {
        return Ok(Ok(p));
    }
    let paths = ctx
        .conn
        .exec("printf %s \"$PATH\"")
        .map(|o| o.stdout)
        .unwrap_or_default();
    Ok(Err(fail(format!(
        "Failed to find required executable \"{name}\" in paths: {paths}"
    ))))
}

fn include_out(mut r: Res, o: &crate::conn::Output) -> Res {
    r.insert("stdout".into(), o.stdout.clone().into());
    r.insert("stderr".into(), o.stderr.clone().into());
    r.insert("stdout_lines".into(), lines(&o.stdout));
    r.insert("stderr_lines".into(), lines(&o.stderr));
    r
}

fn with_text_output(mut r: Res, stdout: &str, stderr: &str) -> Res {
    r.insert("stdout".into(), stdout.into());
    r.insert("stderr".into(), stderr.into());
    r.insert("stdout_lines".into(), lines(stdout));
    r.insert("stderr_lines".into(), lines(stderr));
    r
}

// ---------- community.general.sysupgrade ----------

pub(super) fn sysupgrade(a: &Args, ctx: &Ctx) -> Result<Res> {
    if ctx.check {
        return Ok(skip_unsupported_check("community.general.sysupgrade"));
    }
    let bin = match find_bin_fail(ctx, "/usr/sbin/sysupgrade")? {
        Ok(p) => p,
        Err(f) => return Ok(f),
    };
    let snapshot = bo(a, "snapshot", false);
    let force = bo(a, "force", false);
    let keep_files = bo(a, "keep_files", false);
    let fetch_only = bo(a, "fetch_only", true);
    let mut args_v: Vec<String> = vec![];
    if snapshot {
        args_v.push("-s".into());
        if force {
            args_v.push("-f".into());
        }
    } else {
        args_v.push("-r".into());
    }
    if keep_files {
        args_v.push("-k".into());
    }
    if fetch_only {
        args_v.push("-n".into());
    }
    if let Some(u) = st(a, "installurl")
        && !u.is_empty()
    {
        args_v.push(u);
    }
    let cmd = if args_v.is_empty() {
        q(&bin)
    } else {
        format!(
            "{} {}",
            q(&bin),
            args_v.iter().map(|x| q(x)).collect::<Vec<_>>().join(" ")
        )
    };
    let o = ctx.conn.exec(&cmd)?;
    if o.rc != 0 {
        return Ok(fail(format!(
            "Command {} failed rc={}, out={}, err={}",
            fmt_py_list(std::slice::from_ref(&bin)),
            o.rc,
            o.stdout,
            o.stderr
        )));
    }
    let out = o.stdout;
    let low = out.to_lowercase();
    let mut changed = false;
    if !low.contains("already on latest snapshot") && low.contains("upgrade on next reboot") {
        changed = true;
    }
    let mut r = res(changed);
    r.insert("rc".into(), o.rc.into());
    r.insert("stderr".into(), o.stderr.clone().into());
    r.insert("stdout".into(), out.clone().into());
    r.insert("stdout_lines".into(), lines(&out));
    r.insert("stderr_lines".into(), lines(&o.stderr));
    Ok(r)
}

fn fmt_py_list(items: &[String]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

// ---------- community.general.opkg ----------

#[allow(clippy::needless_late_init)]
pub(super) fn opkg(a: &Args, ctx: &Ctx) -> Result<Res> {
    if ctx.check {
        return Ok(skip_unsupported_check("community.general.opkg"));
    }
    let exe = match st(a, "executable") {
        Some(p) => p,
        None => match find_bin_fail(ctx, "opkg")? {
            Ok(p) => p,
            Err(f) => return Ok(f),
        },
    };
    let names = {
        let v = list(a, "name");
        if v.is_empty() { list(a, "pkg") } else { v }
    };
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let force = st(a, "force");
    let update_cache = bo(a, "update_cache", false);
    let ver_o = ctx.conn.exec(&format!("{} --version", q(&exe)))?;
    let version = ver_o.stdout.trim().replace("opkg version ", "");
    if ver_o.rc != 0 {
        return Ok(fail(format!(
            "command {} returned {}: {}",
            fmt_py_list(&[exe.clone(), "--version".into()]),
            ver_o.rc,
            ver_o.stderr.trim()
        )));
    }
    if update_cache {
        let o = ctx.conn.exec(&format!("{} update", q(&exe)))?;
        if o.rc != 0 {
            return Ok(fail("could not update package db"));
        }
    }
    let run = |args_v: &[String], ctx: &Ctx| -> Result<crate::conn::Output> {
        let cmd = std::iter::once(q(&exe))
            .chain(args_v.iter().map(|s| q(s)))
            .collect::<Vec<_>>()
            .join(" ");
        ctx.conn.exec(&cmd)
    };
    let desired = |name: &str, want_installed: bool, version_req: Option<&str>| -> Result<bool> {
        let o = run(&["list-installed".into(), name.to_string()], ctx)?;
        let lines_v: Vec<&str> = o.stdout.lines().collect();
        let fields: Vec<&str> = lines_v
            .first()
            .map(|l| l.split(" - ").collect())
            .unwrap_or_default();
        let has = fields.len() > 1
            && fields[0] == name
            && version_req.is_none_or(|v| fields[1].trim() == v);
        Ok(want_installed == has)
    };
    let changed;
    let msg;
    match state.as_str() {
        "present" | "installed" => {
            let mut install_c = 0;
            for package in &names {
                let (pkg_name, pkg_version) = package
                    .split_once('=')
                    .map(|(n, v)| (n, Some(v)))
                    .unwrap_or((package.as_str(), None));
                let reinstall = force.as_deref() == Some("reinstall");
                if !desired(pkg_name, true, pkg_version)? || reinstall {
                    let mut args_v = vec!["install".to_string()];
                    if let Some(f) = &force {
                        args_v.push(format!("--force-{f}"));
                    }
                    args_v.push(package.clone());
                    let _ = run(&args_v, ctx)?;
                    if !desired(pkg_name, true, pkg_version)? {
                        let mut r = fail(format!("failed to install {package}"));
                        r.insert("output".into(), json!({"version": version}));
                        r.insert("vars".into(), json!({"version": version}));
                        r.insert("version".into(), version.clone().into());
                        return Ok(r);
                    }
                    install_c += 1;
                }
            }
            changed = install_c > 0;
            msg = if install_c > 0 {
                format!("installed {install_c} package(s)")
            } else {
                "package(s) already present".into()
            };
        }
        "absent" | "removed" => {
            let mut remove_c = 0;
            for package in &names {
                let (pkg_name, _) = package.split_once('=').unwrap_or((package.as_str(), ""));
                if !desired(pkg_name, false, None)? {
                    let args_v = vec!["remove".to_string(), package.clone()];
                    let _ = run(&args_v, ctx)?;
                    if !desired(pkg_name, false, None)? {
                        let mut r = fail(format!("failed to remove {package}"));
                        r.insert("output".into(), json!({"version": version}));
                        r.insert("vars".into(), json!({"version": version}));
                        r.insert("version".into(), version.clone().into());
                        return Ok(r);
                    }
                    remove_c += 1;
                }
            }
            changed = remove_c > 0;
            msg = if remove_c > 0 {
                format!("removed {remove_c} package(s)")
            } else {
                "package(s) already absent".into()
            };
        }
        _ => return Ok(fail(format!("Invalid state: {state}"))),
    }
    let mut r = res(changed);
    r.insert("msg".into(), msg.into());
    r.insert("version".into(), version.into());
    Ok(r)
}

// ---------- community.general.slackpkg ----------

fn slack_query(ctx: &Ctx, name: &str) -> Result<bool> {
    let machine_o = ctx.conn.exec("uname -m")?;
    let mut machine = machine_o.stdout.trim().to_string();
    if machine.is_empty() {
        machine = "x86_64".into();
    }
    if name == "kernel-headers" && machine == "x86_64" {
        machine = "x86".into();
    }
    let o = ctx.conn.exec("ls -1 /var/log/packages 2>/dev/null")?;
    let pat = format!(
        "^{}-[^-]+-({}|noarch|fw)-[^-]+$",
        regex::escape(name),
        regex::escape(&machine)
    );
    let re = regex::Regex::new(&pat).map_err(|e| anyhow::anyhow!(e))?;
    Ok(o.stdout.lines().any(|l| re.is_match(l.trim())))
}

pub(super) fn slackpkg(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = match find_bin_fail(ctx, "slackpkg")? {
        Ok(p) => p,
        Err(f) => return Ok(f),
    };
    let names = {
        let v = list(a, "name");
        if v.is_empty() { list(a, "pkg") } else { v }
    };
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let update_cache = bo(a, "update_cache", false);
    let run = |args_v: &[String], ctx: &Ctx| -> Result<crate::conn::Output> {
        let cmd = std::iter::once(q(&bin))
            .chain(args_v.iter().map(|s| q(s)))
            .collect::<Vec<_>>()
            .join(" ");
        ctx.conn.exec(&cmd)
    };
    if update_cache {
        let o = run(&["-batch=on".into(), "update".into()], ctx)?;
        if o.rc != 0 {
            return Ok(fail("Could not update package cache"));
        }
    }
    let install_cmd = |pkg: &str| -> Vec<String> {
        vec![
            "-default_answer=y".into(),
            "-batch=on".into(),
            "install".into(),
            pkg.to_string(),
        ]
    };
    let remove_cmd = |pkg: &str| -> Vec<String> {
        vec![
            "-default_answer=y".into(),
            "-batch=on".into(),
            "remove".into(),
            pkg.to_string(),
        ]
    };
    let upgrade_cmd = |pkg: &str| -> Vec<String> {
        vec![
            "-default_answer=y".into(),
            "-batch=on".into(),
            "upgrade".into(),
            pkg.to_string(),
        ]
    };
    match state.as_str() {
        "latest" => {
            let mut install_c = 0;
            for package in &names {
                if !ctx.check {
                    let o = run(&upgrade_cmd(package), ctx)?;
                    if !slack_query(ctx, package)? {
                        let mut r = fail(format!("failed to install {package}: {}", o.stdout));
                        r.insert("stderr".into(), o.stderr.clone().into());
                        if !o.stderr.is_empty() {
                            r.insert("stderr_lines".into(), lines(&o.stderr));
                        }
                        return Ok(r);
                    }
                }
                install_c += 1;
            }
            if install_c > 0 {
                let mut r = res(true);
                r.insert(
                    "msg".into(),
                    format!("present {install_c} package(s)").into(),
                );
                Ok(r)
            } else {
                let mut r = res(false);
                r.insert("msg".into(), "package(s) already present".into());
                Ok(r)
            }
        }
        "present" | "installed" => {
            let mut install_c = 0;
            for package in &names {
                if slack_query(ctx, package)? {
                    continue;
                }
                if !ctx.check {
                    let o = run(&install_cmd(package), ctx)?;
                    if !slack_query(ctx, package)? {
                        let mut r = fail(format!("failed to install {package}: {}", o.stdout));
                        r.insert("stderr".into(), o.stderr.clone().into());
                        if !o.stderr.is_empty() {
                            r.insert("stderr_lines".into(), lines(&o.stderr));
                        }
                        return Ok(r);
                    }
                }
                install_c += 1;
            }
            if install_c > 0 {
                let mut r = res(true);
                r.insert(
                    "msg".into(),
                    format!("present {install_c} package(s)").into(),
                );
                Ok(r)
            } else {
                let mut r = res(false);
                r.insert("msg".into(), "package(s) already present".into());
                Ok(r)
            }
        }
        "absent" | "removed" => {
            let mut remove_c = 0;
            for package in &names {
                if !slack_query(ctx, package)? {
                    continue;
                }
                let mut o = crate::conn::Output {
                    rc: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                };
                if !ctx.check {
                    // slackpkg remove's module code fails with the command output captured in
                    // the same loop iteration; a subsequent query checks removal.
                    let o2 = run(&remove_cmd(package), ctx)?;
                    o = o2;
                }
                if !ctx.check && slack_query(ctx, package)? {
                    let mut r = fail(format!("failed to remove {package}: {}", o.stdout));
                    // remove's fail_json only passes msg; keep no stderr key
                    r.insert("changed".into(), false.into());
                    return Ok(r);
                }
                remove_c += 1;
            }
            if remove_c > 0 {
                let mut r = res(true);
                r.insert(
                    "msg".into(),
                    format!("removed {remove_c} package(s)").into(),
                );
                Ok(r)
            } else {
                let mut r = res(false);
                r.insert("msg".into(), "package(s) already absent".into());
                Ok(r)
            }
        }
        _ => Ok(fail(format!(
            "value of state must be one of: absent, installed, latest, present, removed, got: {state}"
        ))),
    }
}

// ---------- community.general.xbps ----------

struct XbpsPaths {
    install: String,
    query: String,
    remove: String,
}

struct XbpsOpts {
    root: Option<String>,
    repositories: Vec<String>,
    accept_pubkey: bool,
    upgrade_xbps: bool,
}

fn xbps_flags(
    opts: &XbpsOpts,
    mut cmd: Vec<String>,
    skip_repo: bool,
    paths: &XbpsPaths,
) -> Vec<String> {
    if let Some(root) = &opts.root {
        cmd.push("-r".into());
        cmd.push(root.clone());
    }
    if !opts.repositories.is_empty() && cmd[0] != paths.remove && !skip_repo {
        for repo in &opts.repositories {
            cmd.push(format!("--repository={repo}"));
        }
    }
    cmd
}

fn xbps_run(ctx: &Ctx, args_v: &[String], input: Option<&str>) -> Result<crate::conn::Output> {
    let cmd = args_v.iter().map(|s| q(s)).collect::<Vec<_>>().join(" ");
    let cmd = if let Some(i) = input {
        format!("printf %s {} | LANGUAGE=C LC_ALL=C {cmd}", q(i))
    } else {
        format!("LANGUAGE=C LC_ALL=C {cmd}")
    };
    ctx.conn.exec(&cmd)
}

fn xbps_query_package(
    ctx: &Ctx,
    paths: &XbpsPaths,
    opts: &XbpsOpts,
    name: &str,
) -> Result<(bool, bool)> {
    let lcmd = xbps_flags(
        opts,
        vec![paths.query.clone(), name.to_string()],
        true,
        paths,
    );
    let lout = xbps_run(ctx, &lcmd, None)?;
    if lout.stdout.is_empty() {
        return Ok((false, false));
    }
    let rcmd = xbps_flags(
        opts,
        vec![paths.install.clone(), "-Sun".into()],
        false,
        paths,
    );
    let rout = xbps_run(ctx, &rcmd, None)?;
    if rout.rc == 0 || rout.rc == 17 {
        return Ok((true, !rout.stdout.contains(name)));
    }
    Ok((false, false))
}

fn xbps_fail_out(msg: &str, o: &crate::conn::Output) -> Res {
    with_text_output(fail(msg), &o.stdout, &o.stderr)
}

fn xbps_update_db(
    ctx: &Ctx,
    paths: &XbpsPaths,
    opts: &XbpsOpts,
) -> Result<std::result::Result<(bool, String, String), Res>> {
    let cmd = xbps_flags(opts, vec![paths.install.clone(), "-S".into()], false, paths);
    let input = if opts.accept_pubkey { "y\n" } else { "n\n" };
    let o = xbps_run(ctx, &cmd, Some(input))?;
    if o.stderr.contains("Failed to import pubkey") {
        return Ok(Err(xbps_fail_out(
            "Failed to import pubkey for repository",
            &o,
        )));
    }
    if o.rc != 0 {
        return Ok(Err(xbps_fail_out("Could not update package db", &o)));
    }
    Ok(Ok((o.stdout.contains("avg rate"), o.stdout, o.stderr)))
}

fn xbps_upgrade_xbps(ctx: &Ctx, paths: &XbpsPaths, opts: &XbpsOpts) -> Result<Option<Res>> {
    let cmd = xbps_flags(
        opts,
        vec![paths.install.clone(), "-uy".into(), "xbps".into()],
        false,
        paths,
    );
    let o = xbps_run(ctx, &cmd, None)?;
    if o.rc != 0 {
        return Ok(Some(xbps_fail_out("Could not upgrade xbps itself", &o)));
    }
    Ok(None)
}

fn xbps_upgrade(ctx: &Ctx, paths: &XbpsPaths, opts: &mut XbpsOpts) -> Result<Res> {
    loop {
        let cmdneed = xbps_flags(
            opts,
            vec![paths.install.clone(), "-un".into()],
            false,
            paths,
        );
        let o = xbps_run(ctx, &cmdneed, None)?;
        if o.rc != 0 {
            return Ok(xbps_fail_out("Could not upgrade", &o));
        }
        if o.stdout.lines().count() == 0 {
            let mut r = res(false);
            r.insert("msg".into(), "Nothing to upgrade".into());
            return Ok(with_text_output(r, &o.stdout, &o.stderr));
        }
        if ctx.check {
            let mut r = res(true);
            r.insert("msg".into(), "Would have performed upgrade".into());
            return Ok(with_text_output(r, &o.stdout, &o.stderr));
        }
        let cmdup = xbps_flags(
            opts,
            vec![paths.install.clone(), "-uy".into()],
            false,
            paths,
        );
        let o2 = xbps_run(ctx, &cmdup, None)?;
        if o2.rc == 0 {
            let mut r = res(true);
            r.insert("msg".into(), "System upgraded".into());
            return Ok(with_text_output(r, &o2.stdout, &o2.stderr));
        }
        if o2.rc == 16 && opts.upgrade_xbps {
            if let Some(f) = xbps_upgrade_xbps(ctx, paths, opts)? {
                return Ok(f);
            }
            opts.upgrade_xbps = false;
            continue;
        }
        return Ok(xbps_fail_out("Could not upgrade", &o2));
    }
}

fn xbps_install_packages(
    ctx: &Ctx,
    paths: &XbpsPaths,
    opts: &mut XbpsOpts,
    state: &str,
    packages: &[String],
) -> Result<Res> {
    loop {
        let mut to_install = vec![];
        for package in packages {
            let (installed, updated) = xbps_query_package(ctx, paths, opts, package)?;
            if installed && (state == "present" || (state == "latest" && updated)) {
                continue;
            }
            to_install.push(package.clone());
        }
        if to_install.is_empty() {
            let mut r = res(false);
            r.insert("msg".into(), "Nothing to Install".into());
            return Ok(r);
        }
        let mut base = vec![paths.install.clone(), "-y".into()];
        base.extend(to_install.clone());
        let cmd = xbps_flags(opts, base, false, paths);
        let o = xbps_run(ctx, &cmd, None)?;
        if o.rc == 16 && opts.upgrade_xbps {
            if let Some(f) = xbps_upgrade_xbps(ctx, paths, opts)? {
                return Ok(f);
            }
            opts.upgrade_xbps = false;
            continue;
        }
        if o.rc != 0 && !(state == "latest" && o.rc == 17) {
            let mut r = xbps_fail_out(
                &format!("failed to install {} package(s)", to_install.len()),
                &o,
            );
            r.insert("packages".into(), json!(to_install));
            return Ok(r);
        }
        let mut r = res(true);
        r.insert(
            "msg".into(),
            format!("installed {} package(s)", to_install.len()).into(),
        );
        r.insert("packages".into(), json!(to_install));
        r = include_out(r, &o);
        return Ok(r);
    }
}

fn xbps_remove_packages(
    ctx: &Ctx,
    paths: &XbpsPaths,
    opts: &XbpsOpts,
    packages: &[String],
) -> Result<Res> {
    let mut changed_packages: Vec<String> = vec![];
    let mut last_stdout = String::new();
    let mut last_stderr = String::new();
    for package in packages {
        let (installed, _) = xbps_query_package(ctx, paths, opts, package)?;
        if !installed {
            continue;
        }
        let cmd = xbps_flags(
            opts,
            vec![paths.remove.clone(), "-y".into(), package.clone()],
            true,
            paths,
        );
        let o = xbps_run(ctx, &cmd, None)?;
        if o.rc != 0 {
            return Ok(xbps_fail_out(&format!("failed to remove {package}"), &o));
        }
        last_stdout = o.stdout;
        last_stderr = o.stderr;
        changed_packages.push(package.clone());
    }
    if !changed_packages.is_empty() {
        let mut r = res(true);
        r.insert(
            "msg".into(),
            format!("removed {} package(s)", changed_packages.len()).into(),
        );
        r.insert("packages".into(), json!(changed_packages));
        Ok(with_text_output(r, &last_stdout, &last_stderr))
    } else {
        let mut r = res(false);
        r.insert("msg".into(), "package(s) already absent".into());
        Ok(r)
    }
}

fn xbps_check_packages(
    ctx: &Ctx,
    paths: &XbpsPaths,
    opts: &XbpsOpts,
    packages: &[String],
    state: &str,
) -> Result<Res> {
    let mut would: Vec<String> = vec![];
    for package in packages {
        let (installed, updated) = xbps_query_package(ctx, paths, opts, package)?;
        if ((state == "present" || state == "latest") && !installed)
            || (state == "absent" && installed)
            || (state == "latest" && !updated)
        {
            would.push(package.clone());
        }
    }
    if !would.is_empty() {
        let s = if state == "absent" { "removed" } else { state };
        let mut r = res(true);
        r.insert(
            "msg".into(),
            format!("{} package(s) would be {s}", would.len()).into(),
        );
        r.insert("packages".into(), json!(would));
        Ok(r)
    } else {
        let mut r = res(false);
        r.insert("msg".into(), format!("package(s) already {state}").into());
        r.insert("packages".into(), json!([]));
        Ok(r)
    }
}

pub(super) fn xbps(a: &Args, ctx: &Ctx) -> Result<Res> {
    let install = match find_bin_fail(ctx, "xbps-install")? {
        Ok(p) => p,
        Err(f) => return Ok(f),
    };
    let query = match find_bin_fail(ctx, "xbps-query")? {
        Ok(p) => p,
        Err(f) => return Ok(f),
    };
    let remove = match find_bin_fail(ctx, "xbps-remove")? {
        Ok(p) => p,
        Err(f) => return Ok(f),
    };
    let paths = XbpsPaths {
        install,
        query,
        remove,
    };
    let names = {
        let mut v = list(a, "name");
        if v.is_empty() {
            v = list(a, "pkg");
        }
        if v.is_empty() {
            v = list(a, "package");
        }
        v
    };
    let state_raw = st(a, "state").unwrap_or_else(|| "present".into());
    let state = match state_raw.as_str() {
        "present" | "installed" => "present",
        "absent" | "removed" => "absent",
        "latest" => "latest",
        _ => {
            return Ok(fail(format!(
                "value of state must be one of: absent, installed, latest, present, removed, got: {state_raw}"
            )));
        }
    };
    let upgrade_flag = bo(a, "upgrade", false);
    let update_cache = bo(a, "update_cache", true);
    let mut opts = XbpsOpts {
        root: st(a, "root"),
        repositories: list(a, "repositories"),
        accept_pubkey: bo(a, "accept_pubkey", false),
        upgrade_xbps: bo(a, "upgrade_xbps", true),
    };
    // required_one_of=[name, update_cache, upgrade]
    if names.is_empty()
        && !upgrade_flag
        && !a
            .get("update_cache")
            .map(|v| crate::playbook::loose_bool(v).unwrap_or(true))
            .unwrap_or(true)
    {
        return Ok(fail(format!(
            "one of the following is required: {}",
            ["name", "update_cache", "upgrade"].join(", ")
        )));
    }
    let upgrade_planned = !names.is_empty() || upgrade_flag;
    if update_cache {
        if ctx.check {
            if !upgrade_planned {
                let mut r = res(true);
                r.insert("msg".into(), "Would have updated the package cache".into());
                return Ok(r);
            }
        } else {
            match xbps_update_db(ctx, &paths, &opts)? {
                Err(f) => return Ok(f),
                Ok((changed, stdout, stderr)) => {
                    if !upgrade_planned {
                        let mut r = res(changed);
                        r.insert(
                            "msg".into(),
                            if changed {
                                "Updated the package master lists".into()
                            } else {
                                "Package list already up to date".into()
                            },
                        );
                        r = with_text_output(r, &stdout, &stderr);
                        return Ok(r);
                    }
                }
            }
        }
    }
    if upgrade_flag {
        return xbps_upgrade(ctx, &paths, &mut opts);
    }
    if !names.is_empty() {
        if ctx.check {
            return xbps_check_packages(ctx, &paths, &opts, &names, state);
        }
        if state == "present" || state == "latest" {
            return xbps_install_packages(ctx, &paths, &mut opts, state, &names);
        }
        if state == "absent" {
            return xbps_remove_packages(ctx, &paths, &opts, &names);
        }
    }
    Ok(res(false))
}
