//! Built-in modules: pkg.
#![allow(unused_imports)]
use super::*;

pub(super) fn detect_pkg(ctx: &Ctx) -> Result<String> {
    for m in ["apt-get", "dnf", "yum", "zypper", "pacman", "apk", "brew"] {
        if ctx.conn.exec(&format!("command -v {m}"))?.rc == 0 {
            return Ok(if m == "apt-get" {
                "apt".into()
            } else {
                m.into()
            });
        }
    }
    if ctx.conn.exec("uname -s")?.stdout.trim() == "FreeBSD"
        && ctx.conn.exec("command -v pkg")?.rc == 0
    {
        return Ok("pkg".into());
    }
    bail!("no supported package manager found")
}

pub(super) fn package(module: &str, a: &Args, ctx: &Ctx) -> Result<Res> {
    if module == "apt" || (module == "package" && detect_pkg(ctx).is_ok_and(|m| m == "apt")) {
        return apt(a, ctx);
    }
    if module == "package" && detect_pkg(ctx).is_ok_and(|m| m == "dnf" || m == "yum") {
        return super::dnf::dnf(a, ctx);
    }
    if module == "apk" || (module == "package" && detect_pkg(ctx).is_ok_and(|m| m == "apk")) {
        return apk_module(a, ctx);
    }
    if module == "pacman" || (module == "package" && detect_pkg(ctx).is_ok_and(|m| m == "pacman")) {
        return pacman_module(a, ctx);
    }
    if module == "zypper" || (module == "package" && detect_pkg(ctx).is_ok_and(|m| m == "zypper")) {
        return zypper_module(a, ctx);
    }
    let mgr = match module {
        "apt" => "apt".to_string(),
        "yum" | "dnf" | "apk" | "pacman" | "zypper" | "pkg" => module.to_string(),
        "dnf5" => "dnf".to_string(),
        "homebrew" | "brew" => "brew".into(),
        "pkgng" => "pkg".into(),
        _ => detect_pkg(ctx)?,
    };
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let names = if a.contains_key("name") {
        list(a, "name")
    } else {
        list(a, "pkg")
    };
    let mut changed = false;
    let mut msgs = vec![];
    if bo(a, "update_cache", false) && !ctx.check {
        let cmd = match mgr.as_str() {
            "apt" => "apt-get update",
            "apk" => "apk update",
            "pacman" => "pacman -Sy",
            "zypper" => "zypper --non-interactive refresh",
            "brew" => "brew update",
            "pkg" => "pkg update",
            "dnf" | "yum" => "true",
            _ => "true",
        };
        let o = ctx.conn.exec(cmd)?;
        if o.rc != 0 {
            return Ok(fail(format!("update_cache failed: {}", o.stderr.trim())));
        }
        if mgr == "apt" && o.stdout.lines().any(|l| l.starts_with("Get:")) {
            changed = true;
        }
    }
    let installed = |p: &str| -> Result<bool> {
        let cmd = match mgr.as_str() {
            "apt" => match p.split_once('=') {
                Some((n, v)) => format!(
                    "dpkg-query -W -f='${{Status}} ${{Version}}' {} 2>/dev/null | grep -q 'install ok installed' && case \"$(dpkg-query -W -f='${{Version}}' {} 2>/dev/null)\" in {}) true;; *) false;; esac",
                    q(n),
                    q(n),
                    v
                ),
                None if p.contains('*') => format!(
                    "dpkg-query -W -f='${{Status}}\\n' {} 2>/dev/null | grep -q 'install ok installed'",
                    q(p)
                ),
                None => format!(
                    "dpkg-query -W -f='${{Status}}' {} 2>/dev/null | grep -q 'install ok installed'",
                    q(p)
                ),
            },
            "apk" => format!("apk info -e {}", q(p)),
            "pacman" => format!("pacman -Q {} >/dev/null 2>&1", q(p)),
            "brew" => format!(
                "brew list --formula {p} >/dev/null 2>&1 || brew list --cask {p} >/dev/null 2>&1",
                p = q(p)
            ),
            "pkg" => format!("BATCH=yes pkg info -e {}", q(p)),
            _ => format!("rpm -q {} >/dev/null 2>&1", q(p)),
        };
        Ok(ctx.conn.exec(&cmd)?.rc == 0)
    };
    let (mut to_install, mut to_remove) = (vec![], vec![]);
    for n in &names {
        let inst = installed(n)?;
        match state.as_str() {
            "absent" | "removed" => {
                if inst {
                    to_remove.push(n.clone())
                }
            }
            "latest" => to_install.push(n.clone()),
            _ => {
                if !inst {
                    to_install.push(n.clone())
                }
            }
        }
    }
    let joined = |v: &[String]| v.iter().map(|x| q(x)).collect::<Vec<_>>().join(" ");
    if !to_install.is_empty() {
        let cmd = match mgr.as_str() {
            "apt" => format!(
                "DEBIAN_FRONTEND=noninteractive apt-get install -y -qq -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold {}",
                joined(&to_install)
            ),
            "apk" => format!("apk add {}", joined(&to_install)),
            "pacman" => format!("pacman -S --noconfirm --needed {}", joined(&to_install)),
            "zypper" => format!("zypper --non-interactive install {}", joined(&to_install)),
            "brew" => format!("brew install {}", joined(&to_install)),
            "pkg" => format!("BATCH=yes pkg install -y {}", joined(&to_install)),
            m => format!("{m} install -y {}", joined(&to_install)),
        };
        if state == "latest" {
            // detect no-op via simulation
            let sim = match mgr.as_str() {
                "apt" => Some(format!(
                    "apt-get -s install {} | grep -E '^Inst ' | wc -l",
                    joined(&to_install)
                )),
                "pkg" => Some(format!(
                    "BATCH=yes pkg upgrade -n {} 2>&1 | grep -c 'will be affected' || true",
                    joined(&to_install)
                )),
                _ => None,
            };
            let pending = match sim {
                Some(s) => ctx.conn.exec(&s)?.stdout.trim().parse::<i64>().unwrap_or(1) > 0,
                None => true,
            };
            if pending {
                changed = true;
                if !ctx.check {
                    let o = ctx.conn.exec(&cmd)?;
                    if o.rc != 0 {
                        return Ok(fail(format!(
                            "{} failed: {}{}",
                            mgr,
                            o.stdout.trim(),
                            o.stderr.trim()
                        )));
                    }
                }
            }
        } else {
            changed = true;
            if !ctx.check {
                let o = ctx.conn.exec(&cmd)?;
                if o.rc != 0 {
                    return Ok(fail(format!(
                        "{} install failed: {}{}",
                        mgr,
                        o.stdout.trim(),
                        o.stderr.trim()
                    )));
                }
            }
        }
        msgs.push(format!("installed: {}", to_install.join(", ")));
    }
    if !to_remove.is_empty() {
        changed = true;
        if !ctx.check {
            let cmd = match mgr.as_str() {
                "apt" => format!(
                    "DEBIAN_FRONTEND=noninteractive apt-get remove -y -qq -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold {}",
                    joined(&to_remove)
                ),
                "apk" => format!("apk del {}", joined(&to_remove)),
                "pacman" => format!("pacman -R --noconfirm {}", joined(&to_remove)),
                "zypper" => format!("zypper --non-interactive remove {}", joined(&to_remove)),
                "brew" => format!("brew uninstall {}", joined(&to_remove)),
                "pkg" => format!("BATCH=yes pkg delete -y {}", joined(&to_remove)),
                m => format!("{m} remove -y {}", joined(&to_remove)),
            };
            let o = ctx.conn.exec(&cmd)?;
            if o.rc != 0 {
                return Ok(fail(format!("{} remove failed: {}", mgr, o.stderr.trim())));
            }
        }
        msgs.push(format!("removed: {}", to_remove.join(", ")));
    }
    let mut r = res(changed);
    r.insert("msg".into(), msgs.join("; ").into());
    Ok(r)
}

fn pacman_fail(
    msg: &str,
    cmd: &[String],
    rc: i32,
    out: &str,
    err: &str,
    extra: Map<String, Value>,
) -> Res {
    let mut r = fail(msg.to_string());
    r.insert("cmd".into(), json!(cmd));
    r.insert("rc".into(), rc.into());
    for (k, v) in extra {
        r.insert(k, v);
    }
    if !out.is_empty() {
        r.insert("stdout".into(), out.into());
        r.insert(
            "stdout_lines".into(),
            Value::Array(out.lines().map(Value::from).collect()),
        );
    }
    if !err.is_empty() {
        r.insert("stderr".into(), err.into());
        r.insert(
            "stderr_lines".into(),
            Value::Array(err.lines().map(Value::from).collect()),
        );
    }
    r
}

fn pacman_add_lines(mut r: Res, out: &str, err: &str) -> Res {
    if !out.is_empty() {
        r.insert("stdout".into(), out.into());
        r.insert(
            "stdout_lines".into(),
            Value::Array(out.lines().map(Value::from).collect()),
        );
    }
    if !err.is_empty() {
        r.insert("stderr".into(), err.into());
        r.insert(
            "stderr_lines".into(),
            Value::Array(err.lines().map(Value::from).collect()),
        );
    }
    r
}

/// community.general.pacman (Arch): mirrors the collection's inventory,
/// `--print-format` dry-run/check mode, diff and result keys.
fn pacman_module(a: &Args, ctx: &Ctx) -> Result<Res> {
    let raw_names = if a.contains_key("name") {
        list(a, "name")
    } else {
        list(a, "pkg")
    };
    let names: Vec<String> = raw_names.into_iter().filter(|n| !n.is_empty()).collect();
    let state_raw = st(a, "state").unwrap_or_else(|| "present".into());
    let state = match state_raw.as_str() {
        "installed" => "present",
        "removed" => "absent",
        _ => state_raw.as_str(),
    };
    let exe = st(a, "executable").unwrap_or_else(|| "pacman".into());
    let resolved = ctx.conn.exec(&format!("command -v {}", q(&exe)))?.stdout;
    let resolved = resolved.trim();
    let pacman_path = if resolved.is_empty() {
        exe.clone()
    } else {
        resolved.to_string()
    };
    let mut base: Vec<String> = vec![pacman_path];
    if let Some(cfg) = st(a, "config") {
        base.extend(["--config".into(), cfg]);
    }
    if let Some(root) = st(a, "root") {
        base.extend(["--root".into(), root]);
        if let Some(cache) = st(a, "cachedir") {
            base.extend(["--cachedir".into(), cache]);
        }
    }
    let extra_args: Vec<String> = st(a, "extra_args")
        .map(|s| s.split_whitespace().map(String::from).collect())
        .unwrap_or_default();
    let upgrade_extra: Vec<String> = st(a, "upgrade_extra_args")
        .map(|s| s.split_whitespace().map(String::from).collect())
        .unwrap_or_default();
    let update_extra: Vec<String> = st(a, "update_cache_extra_args")
        .map(|s| s.split_whitespace().map(String::from).collect())
        .unwrap_or_default();
    let exec_cmd = |cmd: &[String]| -> Result<crate::conn::Output> {
        let s = cmd.iter().map(|x| q(x)).collect::<Vec<_>>().join(" ");
        ctx.conn.exec(&format!("LANGUAGE=C LC_ALL=C {s}"))
    };
    let cmd_with = |args: &[&str]| -> Vec<String> {
        let mut c = base.clone();
        c.extend(args.iter().map(|s| s.to_string()));
        c
    };
    let update_db = || -> Result<Option<(bool, Option<Res>)>> {
        if !bo(a, "update_cache", false) {
            return Ok(None);
        }
        if ctx.check {
            return Ok(Some((true, None)));
        }
        let force = bo(a, "force", false);
        let pre_state = if force {
            vec![]
        } else {
            let mut c = base.clone();
            c.extend(["--sync".into(), "--list".into()]);
            let o = exec_cmd(&c)?;
            let mut ls: Vec<String> = o.stdout.lines().map(String::from).collect();
            ls.sort();
            ls
        };
        let mut cmd = base.clone();
        cmd.extend(["--sync".into(), "--refresh".into()]);
        cmd.extend(update_extra.clone());
        if force {
            cmd.push("--refresh".into());
        }
        let o = exec_cmd(&cmd)?;
        let cache_updated = if force {
            true
        } else {
            let mut c = base.clone();
            c.extend(["--sync".into(), "--list".into()]);
            let o2 = exec_cmd(&c)?;
            let mut ls: Vec<String> = o2.stdout.lines().map(String::from).collect();
            ls.sort();
            ls != pre_state
        };
        if o.rc != 0 {
            let mut extra = Map::new();
            extra.insert("cache_updated".into(), cache_updated.into());
            return Ok(Some((
                cache_updated,
                Some(pacman_fail(
                    "could not update package db",
                    &cmd,
                    o.rc,
                    &o.stdout,
                    &o.stderr,
                    extra,
                )),
            )));
        }
        Ok(Some((cache_updated, None)))
    };
    // installed / available inventory
    let query_installed = || -> Result<std::collections::BTreeMap<String, String>> {
        let o = exec_cmd(&cmd_with(&["--query"]))?;
        let mut map = std::collections::BTreeMap::new();
        for l in o.stdout.lines() {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() >= 2 {
                map.insert(f[0].to_string(), f[1].to_string());
            }
        }
        Ok(map)
    };
    let installed = query_installed()?;
    let mut changed = false;
    let mut messages: Vec<String> = vec![];
    let mut stdouts: Vec<String> = vec![];
    let mut stderrs: Vec<String> = vec![];
    let mut exit_params = Map::new();
    // final result builder
    fn pacman_result(
        changed: bool,
        messages: &[String],
        stdouts: &[String],
        stderrs: &[String],
        exit_params: &Map<String, Value>,
    ) -> Res {
        let mut r = res(changed);
        r.insert("msg".into(), messages.join("\n").into());
        if !stdouts.is_empty() {
            r.insert("stdout".into(), stdouts.join("\n").into());
            r.insert(
                "stdout_lines".into(),
                Value::Array(stdouts.join("\n").lines().map(Value::from).collect()),
            );
        }
        if !stderrs.is_empty() {
            r.insert("stderr".into(), stderrs.join("\n").into());
            r.insert(
                "stderr_lines".into(),
                Value::Array(stderrs.join("\n").lines().map(Value::from).collect()),
            );
        }
        for (k, v) in exit_params {
            r.insert(k.clone(), v.clone());
        }
        r
    }
    if let Some((cache_updated, failr)) = update_db()? {
        if let Some(r) = failr {
            return Ok(r);
        }
        if cache_updated {
            changed = true;
        }
        if ctx.check {
            messages.push("Would have updated the package db".into());
            exit_params.insert("cache_updated".into(), true.into());
        } else {
            messages.push("Updated package db".into());
            exit_params.insert("cache_updated".into(), cache_updated.into());
        }
        if names.is_empty() && !bo(a, "upgrade", false) {
            return Ok(pacman_result(
                changed,
                &messages,
                &stdouts,
                &stderrs,
                &exit_params,
            ));
        }
    }
    // query available packages database (used to validate names)
    let sync_list = || -> Result<Vec<String>> {
        let o = exec_cmd(&cmd_with(&["--sync", "--list"]))?;
        Ok(o.stdout.lines().map(String::from).collect())
    };
    let db = sync_list()?;
    let available: std::collections::BTreeMap<String, String> = db
        .iter()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() >= 3 {
                Some((f[1].to_string(), f[2].to_string()))
            } else {
                None
            }
        })
        .collect();
    // expand groups (sync --groups --groups) if needed
    let mut expanded: Vec<String> = vec![];
    if names.is_empty() && bo(a, "upgrade", false) {
        // upgrade flow below
    } else {
        for pkg in &names {
            if available.contains_key(pkg) || installed.contains_key(pkg) {
                expanded.push(pkg.clone());
            } else {
                // maybe a group: fetch available groups if not yet
                let c = cmd_with(&["--sync", "--groups", "--groups"]);
                let og = exec_cmd(&c)?;
                let mut members: Vec<String> = vec![];
                for l in og.stdout.lines() {
                    let f: Vec<&str> = l.split_whitespace().collect();
                    if f.len() >= 2 && f[0] == pkg {
                        members.push(f[1].to_string());
                    }
                }
                if !members.is_empty() {
                    members.sort();
                    expanded.extend(members);
                    continue;
                }
                let mut c = cmd_with(&["--sync", "--print-format", "%n", pkg]);
                let o = exec_cmd(&c)?;
                if o.rc == 0 {
                    expanded.extend(
                        o.stdout
                            .lines()
                            .map(|l| l.trim().to_string())
                            .filter(|s| !s.is_empty()),
                    );
                    continue;
                }
                c = cmd_with(&["--upgrade", "--print-format", "%n", pkg]);
                let o2 = exec_cmd(&c)?;
                if o2.rc == 0 {
                    expanded.extend(
                        o2.stdout
                            .lines()
                            .map(|l| l.trim().to_string())
                            .filter(|s| !s.is_empty()),
                    );
                    continue;
                }
                if state == "absent" {
                    continue;
                }
                let mut extra = Map::new();
                extra.insert("changed".into(), false.into());
                return Ok(pacman_fail(
                    &format!("Failed to list package {pkg}"),
                    &c,
                    o2.rc,
                    &o2.stdout,
                    &o2.stderr,
                    extra,
                ));
            }
        }
    }
    type PacmanUpgrades = std::collections::BTreeMap<String, (String, String)>;
    let upgradable = || -> Result<Result<PacmanUpgrades, Res>> {
        let o = exec_cmd(&cmd_with(&["--query", "--upgrades"]))?;
        let mut map = std::collections::BTreeMap::new();
        if o.rc == 1 && o.stdout.trim().is_empty() {
            return Ok(Ok(map));
        }
        if o.rc == 0 {
            let mut lines: Vec<&str> = o.stdout.lines().collect();
            if lines.first().is_some_and(|l| l.contains("Avoid running")) {
                lines.remove(0);
            }
            for l in lines {
                let l = l.trim();
                if l.is_empty() || l.contains("[ignored]") || l.contains("Avoid running") {
                    continue;
                }
                let s: Vec<&str> = l.split_whitespace().collect();
                let s = if s.len() == 5 && s[4].starts_with('[') && s[4].ends_with(']') {
                    &s[..4]
                } else {
                    &s[..]
                };
                if s.len() != 4 {
                    return Ok(Err(pacman_fail(
                        &format!("Invalid line: {l}"),
                        &[],
                        0,
                        "",
                        "",
                        Map::new(),
                    )));
                }
                map.insert(s[0].to_string(), (s[1].to_string(), s[3].to_string()));
            }
            return Ok(Ok(map));
        }
        Ok(Err(pacman_fail(
            "Couldn't get list of packages available for upgrade",
            &cmd_with(&["--query", "--upgrades"]),
            o.rc,
            &o.stdout,
            &o.stderr,
            Map::new(),
        )))
    };
    if bo(a, "upgrade", false) {
        let up = match upgradable()? {
            Ok(m) => m,
            Err(r) => return Ok(r),
        };
        if up.is_empty() {
            messages.push("Nothing to upgrade".into());
        } else {
            changed = true;
            let mut before = String::new();
            let mut after = String::new();
            let mut pkgs: Vec<String> = vec![];
            for (k, (cur, latest)) in &up {
                pkgs.push(k.clone());
                before.push_str(&format!("{k}-{cur}\n"));
                after.push_str(&format!("{k}-{latest}\n"));
            }
            pkgs.sort();
            exit_params.insert("packages".into(), json!(pkgs));
            exit_params.insert("diff".into(), json!({"before": before, "after": after}));
            if ctx.check {
                messages.push(format!("{} packages would have been upgraded", up.len()));
            } else {
                let mut cmd = base.clone();
                cmd.extend([
                    "--sync".into(),
                    "--sysupgrade".into(),
                    "--quiet".into(),
                    "--noconfirm".into(),
                ]);
                cmd.extend(upgrade_extra.clone());
                let o = exec_cmd(&cmd)?;
                if o.rc == 0 {
                    messages.push("System upgraded".into());
                    if !o.stdout.is_empty() {
                        stdouts.push(o.stdout);
                    }
                    if !o.stderr.is_empty() {
                        stderrs.push(o.stderr);
                    }
                } else {
                    let mut extra = Map::new();
                    extra.insert("changed".into(), true.into());
                    return Ok(pacman_fail(
                        "Could not upgrade",
                        &cmd,
                        o.rc,
                        &o.stdout,
                        &o.stderr,
                        extra,
                    ));
                }
            }
        }
        return Ok(pacman_result(
            changed,
            &messages,
            &stdouts,
            &stderrs,
            &exit_params,
        ));
    }
    if !names.is_empty() {
        let up = if state == "latest" {
            match upgradable()? {
                Ok(m) => m,
                Err(r) => return Ok(r),
            }
        } else {
            std::collections::BTreeMap::new()
        };
        if state == "absent" {
            let to_remove: Vec<String> = expanded
                .iter()
                .filter(|p| installed.contains_key(*p))
                .cloned()
                .collect();
            if to_remove.is_empty() {
                exit_params.insert("packages".into(), json!(Vec::<String>::new()));
                messages.push("package(s) already absent".into());
            } else {
                changed = true;
                let mut cmd = base.clone();
                cmd.extend([
                    "--remove".into(),
                    "--noconfirm".into(),
                    "--noprogressbar".into(),
                ]);
                cmd.extend(extra_args.clone());
                if bo(a, "force", false) {
                    cmd.extend(["--nodeps".into(), "--nodeps".into()]);
                }
                cmd.extend(["--print-format".into(), "%n-%v".into()]);
                cmd.extend(to_remove.iter().cloned());
                let o = exec_cmd(&cmd)?;
                if o.rc != 0 {
                    let mut extra = Map::new();
                    extra.insert("changed".into(), false.into());
                    return Ok(pacman_fail(
                        "failed to list package(s) to remove",
                        &cmd,
                        o.rc,
                        &o.stdout,
                        &o.stderr,
                        extra,
                    ));
                }
                let removed: Vec<String> = o.stdout.split_whitespace().map(String::from).collect();
                exit_params.insert("packages".into(), json!(removed));
                exit_params.insert(
                    "diff".into(),
                    json!({"before": format!("{}\n", removed.join("\n")), "after": ""}),
                );
                if ctx.check {
                    messages.push(format!("Would have removed {} packages", removed.len()));
                } else {
                    let mut rcmd = base.clone();
                    rcmd.extend([
                        "--remove".into(),
                        "--noconfirm".into(),
                        "--noprogressbar".into(),
                    ]);
                    rcmd.extend(extra_args.clone());
                    if bo(a, "force", false) {
                        rcmd.extend(["--nodeps".into(), "--nodeps".into()]);
                    }
                    if bo(a, "remove_nosave", false) {
                        rcmd.push("--nosave".into());
                    }
                    rcmd.extend(to_remove.iter().cloned());
                    let ro = exec_cmd(&rcmd)?;
                    if ro.rc != 0 {
                        let mut extra = Map::new();
                        extra.insert("changed".into(), true.into());
                        return Ok(pacman_fail(
                            "failed to remove package(s)",
                            &rcmd,
                            ro.rc,
                            &ro.stdout,
                            &ro.stderr,
                            extra,
                        ));
                    }
                    if !ro.stdout.is_empty() {
                        stdouts.push(ro.stdout);
                    }
                    if !ro.stderr.is_empty() {
                        stderrs.push(ro.stderr);
                    }
                    messages.push(format!("Removed {} package(s)", removed.len()));
                }
            }
        } else {
            let to_install: Vec<String> = expanded
                .iter()
                .filter(|p| {
                    !installed.contains_key(*p) || (state == "latest" && up.contains_key(*p))
                })
                .cloned()
                .collect();
            if to_install.is_empty() {
                exit_params.insert("packages".into(), json!(Vec::<String>::new()));
                messages.push("package(s) already installed".into());
            } else {
                let mut dry_base = base.clone();
                dry_base.extend([
                    "--noconfirm".into(),
                    "--noprogressbar".into(),
                    "--needed".into(),
                ]);
                dry_base.extend(extra_args.clone());
                let mut cmd = dry_base.clone();
                cmd.extend(["--sync".into(), "--print-format".into(), "%n %v".into()]);
                cmd.extend(to_install.iter().cloned());
                let o = exec_cmd(&cmd)?;
                if o.rc != 0 {
                    let mut extra = Map::new();
                    extra.insert("changed".into(), false.into());
                    return Ok(pacman_fail(
                        "Failed to list package(s) to install",
                        &cmd,
                        o.rc,
                        &o.stdout,
                        &o.stderr,
                        extra,
                    ));
                }
                let mut installed_pkgs: Vec<String> = vec![];
                let mut before: Vec<String> = vec![];
                let mut after: Vec<String> = vec![];
                for l in o.stdout.lines() {
                    let l = l.trim();
                    if l.is_empty()
                        || l.contains("loading packages")
                        || l.contains("there is nothing to do")
                        || l.contains("Avoid running")
                    {
                        continue;
                    }
                    let f: Vec<&str> = l.split_whitespace().collect();
                    if f.len() < 2 {
                        continue;
                    }
                    let (name, ver) = (f[0], f[1]);
                    if let Some(oldv) = installed.get(name) {
                        before.push(format!("{name}-{oldv}"));
                    }
                    after.push(format!("{name}-{ver}"));
                    installed_pkgs.push(name.to_string());
                }
                if installed_pkgs.is_empty() {
                    exit_params.insert("packages".into(), json!(Vec::<String>::new()));
                    messages.push("package(s) already installed".into());
                } else {
                    changed = true;
                    before.sort();
                    after.sort();
                    exit_params.insert("diff".into(), json!({
                        "before": if before.is_empty() { String::new() } else { format!("{}\n", before.join("\n")) },
                        "after": if after.is_empty() { String::new() } else { format!("{}\n", after.join("\n")) },
                    }));
                    if ctx.check {
                        messages.push(format!(
                            "Would have installed {} packages",
                            installed_pkgs.len()
                        ));
                        exit_params.insert("packages".into(), json!(installed_pkgs));
                    } else {
                        let mut icmd = dry_base;
                        icmd.push("--sync".into());
                        icmd.extend(to_install.iter().cloned());
                        let io = exec_cmd(&icmd)?;
                        if io.rc != 0 {
                            let mut extra = Map::new();
                            extra.insert("changed".into(), true.into());
                            return Ok(pacman_fail(
                                "Failed to install package(s)",
                                &icmd,
                                io.rc,
                                &io.stdout,
                                &io.stderr,
                                extra,
                            ));
                        }
                        if !io.stdout.is_empty() {
                            stdouts.push(io.stdout);
                        }
                        if !io.stderr.is_empty() {
                            stderrs.push(io.stderr);
                        }
                        installed_pkgs.sort();
                        exit_params.insert("packages".into(), json!(installed_pkgs));
                        messages.push(format!("Installed {} package(s)", installed_pkgs.len()));
                    }
                }
            }
        }
    } else {
        messages.push("Nothing to do".into());
    }
    let _ = pacman_add_lines;
    Ok(pacman_result(
        changed,
        &messages,
        &stdouts,
        &stderrs,
        &exit_params,
    ))
}

fn py_list(items: &[String]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|s| format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn with_lines(mut r: Res, out_all: &str, err_all: &str) -> Res {
    r.insert("stdout".into(), out_all.into());
    r.insert(
        "stdout_lines".into(),
        Value::Array(out_all.lines().map(Value::from).collect()),
    );
    r.insert("stderr".into(), err_all.into());
    r.insert(
        "stderr_lines".into(),
        Value::Array(err_all.lines().map(Value::from).collect()),
    );
    r
}

fn apk_fail(msg: &str, out: &str, err: &str, packages: Option<&[String]>) -> Res {
    let mut r = fail(msg.to_string());
    if let Some(pk) = packages {
        r.insert("packages".into(), json!(pk));
    }
    with_lines(r, out, err)
}

fn apk_packages(stdout: &str) -> Vec<String> {
    let re = regex::Regex::new(r"^\(\s*\d+/\d+\)\s+\S+\s+(\S+)").unwrap();
    stdout
        .lines()
        .filter_map(|l| re.captures(l).map(|c| c[1].to_string()))
        .collect()
}

/// community.general.apk (Alpine): mirrors the collection's exact result keys,
/// messages, check-mode simulation and world-top-level semantics.
fn apk_module(a: &Args, ctx: &Ctx) -> Result<Res> {
    let names = list(a, "name");
    if names.iter().any(|n| n.trim().is_empty()) {
        return Ok(fail("Package name(s) cannot be empty or whitespace-only"));
    }
    let state_raw = st(a, "state").unwrap_or_else(|| "present".into());
    let state = match state_raw.as_str() {
        "installed" => "present",
        "removed" => "absent",
        _ => state_raw.as_str(),
    };
    let mut cmd = String::from("apk");
    if bo(a, "no_cache", false) {
        cmd.push_str(" --no-cache");
    }
    for r in list(a, "repository") {
        cmd.push_str(&format!(
            " --repository {} --repositories-file /dev/null",
            q(&r)
        ));
    }
    let run = |args: &str| -> Result<crate::conn::Output> {
        ctx.conn.exec(&format!("LANGUAGE=C LC_ALL=C {cmd} {args}"))
    };
    let update = |exit: bool| -> Result<Option<Res>> {
        let o = run("update")?;
        if o.rc != 0 {
            return Ok(Some(apk_fail(
                "could not update package db",
                &o.stdout,
                &o.stderr,
                None,
            )));
        }
        if exit {
            let mut r = res(true);
            r.insert("msg".into(), "updated repository indexes".into());
            return Ok(Some(with_lines(r, &o.stdout, &o.stderr)));
        }
        Ok(None)
    };
    let world = st(a, "world").unwrap_or_else(|| "/etc/apk/world".into());
    let query_toplevel = |name: &str| -> Result<Result<bool, Res>> {
        let o = ctx.conn.exec(&format!("cat {}", q(&world)))?;
        if o.rc != 0 {
            let mut r = fail(format!(
                "Cannot read world file {world}: [Errno 2] No such file or directory: '{}'",
                world
            ));
            r.insert("exception".into(), "".into());
            return Ok(Err(r));
        }
        let re = regex::Regex::new(&format!("^{}([@=<>~].+)?$", regex::escape(name))).unwrap();
        Ok(Ok(o.stdout.split_whitespace().any(|p| re.is_match(p))))
    };
    let query_package = |name: &str| -> Result<bool> {
        Ok(run(&format!("-v info --installed {}", q(name)))?.rc == 0)
    };
    let query_latest = |name: &str| -> Result<bool> {
        let o = run(&format!("version {}", q(name)))?;
        let re = regex::Regex::new(&format!(
            "({})-([\\d\\.\\w]+-[\\d\\w]+)\\s+(.)\\s+",
            regex::escape(name)
        ))
        .unwrap();
        Ok(!(o.stdout.lines().any(|l| {
            re.captures(l)
                .map(|c| c.get(3).map(|m| m.as_str() == "<").unwrap_or(false))
                .unwrap_or(false)
        })))
    };
    let query_virtual = |name: &str| -> Result<bool> {
        let o = run(&format!("-v info --description {}", q(name)))?;
        let prefix = format!("{name}: virtual meta package");
        Ok(o.stdout.lines().any(|l| l.starts_with(&prefix)))
    };
    let dependencies = |name: &str| -> Result<Vec<String>> {
        let o = run(&format!("-v info --depends {}", q(name)))?;
        let mut it = o.stdout.split_whitespace();
        it.next();
        Ok(it.map(String::from).collect())
    };
    let update_cache = bo(a, "update_cache", false);
    let upgrade_all = bo(a, "upgrade", false);
    if update_cache && let Some(r) = update(names.is_empty() && !upgrade_all)? {
        return Ok(r);
    }
    if upgrade_all {
        let mut args = String::from("upgrade");
        if ctx.check {
            args.push_str(" --simulate");
        }
        if bo(a, "available", false) {
            args.push_str(" --available");
        }
        let o = run(&args)?;
        let pk = apk_packages(&o.stdout);
        if o.rc != 0 {
            return Ok(apk_fail(
                "failed to upgrade packages",
                &o.stdout,
                &o.stderr,
                Some(&pk),
            ));
        }
        let mut r = res(!pk.is_empty());
        r.insert(
            "msg".into(),
            if pk.is_empty() {
                "packages already upgraded".into()
            } else {
                "upgraded packages".into()
            },
        );
        r.insert("packages".into(), json!(pk));
        return Ok(with_lines(r, &o.stdout, &o.stderr));
    }
    if state == "present" || state == "latest" {
        let mut to_install: Vec<String> = vec![];
        let mut to_upgrade: Vec<String> = vec![];
        for name in &names {
            if query_virtual(name)? {
                for dep in dependencies(name)? {
                    if state == "latest" && !query_latest(&dep)? {
                        to_upgrade.push(dep);
                    }
                }
            } else {
                match query_toplevel(name)? {
                    Err(r) => return Ok(r),
                    Ok(false) => to_install.push(name.clone()),
                    Ok(true) if state == "latest" && !query_latest(name)? => {
                        to_upgrade.push(name.clone())
                    }
                    Ok(true) => {}
                }
            }
        }
        let upgrade = !to_upgrade.is_empty();
        if to_install.is_empty() && !upgrade {
            let mut r = res(false);
            r.insert("msg".into(), "package(s) already installed".into());
            return Ok(r);
        }
        let mut packages = to_install;
        packages.extend(to_upgrade);
        let mut args = String::from("add");
        if upgrade {
            args.push_str(" --upgrade");
        }
        if ctx.check {
            args.push_str(" --simulate");
        }
        args.push(' ');
        args.push_str(&packages.iter().map(|p| q(p)).collect::<Vec<_>>().join(" "));
        let o = run(&args)?;
        let pk = apk_packages(&o.stdout);
        if o.rc != 0 {
            return Ok(apk_fail(
                &format!("failed to install {}", py_list(&packages)),
                &o.stdout,
                &o.stderr,
                Some(&pk),
            ));
        }
        let mut r = res(true);
        r.insert(
            "msg".into(),
            format!("installed {} package(s)", py_list(&packages)).into(),
        );
        r.insert("packages".into(), json!(pk));
        return Ok(with_lines(r, &o.stdout, &o.stderr));
    }
    if state == "absent" {
        let installed: Vec<String> = names
            .iter()
            .filter_map(|n| query_package(n).ok().filter(|b| *b).map(|_| n.clone()))
            .collect();
        if installed.is_empty() {
            let mut r = res(false);
            r.insert("msg".into(), "package(s) already removed".into());
            return Ok(r);
        }
        let mut args = String::from("del --purge");
        if ctx.check {
            args.push_str(" --simulate");
        }
        args.push(' ');
        args.push_str(&installed.iter().map(|p| q(p)).collect::<Vec<_>>().join(" "));
        let o = run(&args)?;
        let pk = apk_packages(&o.stdout);
        let mut rc = o.rc;
        for name in &installed {
            if query_package(name)? {
                rc = 1;
                break;
            }
        }
        if rc != 0 {
            return Ok(apk_fail(
                &format!("failed to remove {} package(s)", py_list(&installed)),
                &o.stdout,
                &o.stderr,
                Some(&pk),
            ));
        }
        let mut r = res(true);
        r.insert(
            "msg".into(),
            format!("removed {} package(s)", py_list(&installed)).into(),
        );
        r.insert("packages".into(), json!(pk));
        return Ok(with_lines(r, &o.stdout, &o.stderr));
    }
    Ok(fail(format!(
        "value of state must be one of: present, installed, absent, removed, latest, got: {state_raw}"
    )))
}

fn glob_match_simple(pat: &str, val: &str) -> bool {
    if !pat.contains('*') && !pat.contains('?') {
        return pat == val;
    }
    let p: Vec<char> = pat.chars().collect();
    let v: Vec<char> = val.chars().collect();
    let (mut pi, mut vi, mut star, mut mark) = (0usize, 0usize, None, 0usize);
    while vi < v.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == v[vi]) {
            pi += 1;
            vi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            mark = vi;
        } else if let Some(sp) = star {
            pi = sp + 1;
            mark += 1;
            vi = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn zypper_last_error(xml: &str) -> Option<String> {
    let re = regex::Regex::new(r"(?s)<message\b[^>]*>(.*?)</message>").ok()?;
    re.captures_iter(xml)
        .last()
        .map(|c| xml_unescape(c[1].trim()))
}

fn zypper_has_solvable(xml: &str) -> bool {
    regex::Regex::new(r"<solvable\b")
        .map(|r| r.is_match(xml))
        .unwrap_or(false)
}

fn zypper_split_spec(name: &str) -> (String, String, String) {
    // prefix, package name, version constraint (including operator)
    let (prefix, rest) = match name.chars().next() {
        Some(c @ ('-' | '~' | '+')) => (
            if c == '~' {
                "-".to_string()
            } else {
                c.to_string()
            },
            &name[1..],
        ),
        _ => (String::new(), name),
    };
    let idx = rest.find(['<', '>', '=']);
    match idx {
        Some(i) => (prefix, rest[..i].to_string(), rest[i..].to_string()),
        None => (prefix, rest.to_string(), String::new()),
    }
}

fn zypper_fail(
    msg: &str,
    cmd: &[String],
    rc: i32,
    out: &str,
    err: &str,
    extra_change: bool,
) -> Res {
    let mut r = fail(msg.to_string());
    r.insert("changed".into(), extra_change.into());
    r.insert("cmd".into(), json!(cmd));
    r.insert("rc".into(), rc.into());
    r.insert("stdout".into(), out.into());
    r.insert(
        "stdout_lines".into(),
        Value::Array(out.lines().map(Value::from).collect()),
    );
    r.insert("stderr".into(), err.into());
    r.insert(
        "stderr_lines".into(),
        Value::Array(err.lines().map(Value::from).collect()),
    );
    r
}

/// community.general.zypper (openSUSE/SLES): mirrors the module's XML command
/// construction, installed-state filter, dry-run check mode and result keys.
fn zypper_module(a: &Args, ctx: &Ctx) -> Result<Res> {
    let raw_names = if a.contains_key("name") {
        list(a, "name")
    } else {
        list(a, "pkg")
    };
    let names: Vec<String> = raw_names
        .into_iter()
        .filter(|n| !n.trim().is_empty())
        .collect();
    let state_raw = st(a, "state").unwrap_or_else(|| "present".into());
    let state = match state_raw.as_str() {
        "installed" => "present",
        "removed" => "absent",
        _ => state_raw.as_str(),
    };
    let ptype = st(a, "type").unwrap_or_else(|| "package".into());
    let update_cache = bo(a, "update_cache", false) || bo(a, "refresh", false);
    let quiet = bo(a, "quiet", true);
    let zbin = ctx
        .conn
        .exec("command -v zypper")?
        .stdout
        .trim()
        .to_string();
    let zbin = if zbin.is_empty() {
        "zypper".to_string()
    } else {
        zbin
    };
    let split_extra = |key: &str| -> Vec<String> {
        st(a, key)
            .map(|s| s.split_whitespace().map(String::from).collect())
            .unwrap_or_default()
    };
    let build_cmd = |sub: &str| -> Vec<String> {
        let is_install = matches!(sub, "install" | "update" | "patch" | "dist-upgrade");
        let is_refresh = sub == "refresh";
        let mut c = vec![zbin.clone(), "--non-interactive".into(), "--xmlout".into()];
        if quiet && !is_refresh {
            c.push("--quiet".into());
        }
        if sub == "search" {
            c.push("--disable-repositories".into());
        }
        c.extend(split_extra("extra_args_precommand"));
        if (is_install || is_refresh) && bo(a, "disable_gpg_check", false) {
            c.push("--no-gpg-checks".into());
        }
        if is_install && bo(a, "auto_import_keys", false) {
            c.push("--gpg-auto-import-keys".into());
        }
        c.push(sub.to_string());
        if sub != "patch" && sub != "dist-upgrade" && !is_refresh {
            c.push("--type".into());
            c.push(ptype.clone());
        }
        if ctx.check && sub != "search" {
            c.push("--dry-run".into());
        }
        if is_install {
            c.push("--auto-agree-with-licenses".into());
            match a.get("install_recommends").and_then(loose_bool) {
                Some(true) => c.push("--recommends".into()),
                Some(false) => c.push("--no-recommends".into()),
                None => {
                    if bo(a, "disable_recommends", true) {
                        c.push("--no-recommends".into())
                    }
                }
            }
            if bo(a, "force", false) {
                c.push("--force".into());
            }
            if bo(a, "force_resolution", false) {
                c.push("--force-resolution".into());
            }
            if bo(a, "oldpackage", false) {
                c.push("--oldpackage".into());
            }
            if bo(a, "replacefiles", false) {
                c.push("--replacefiles".into());
            }
        }
        if sub == "remove" && bo(a, "clean_deps", false) {
            c.push("--clean-deps".into());
        }
        if is_install && bo(a, "allow_vendor_change", false) {
            c.push("--allow-vendor-change".into());
        }
        if sub != "search" {
            c.extend(split_extra("extra_args"));
        }
        c
    };
    let exec_cmd = |cmd: &[String]| -> Result<crate::conn::Output> {
        let s = cmd.iter().map(|x| q(x)).collect::<Vec<_>>().join(" ");
        ctx.conn.exec(&format!("LANGUAGE=C LC_ALL=C {s}"))
    };
    let xml_packages = |xml: &str| -> Vec<String> {
        let re = regex::Regex::new(r#"<solvable\b[^>]*\bname="([^"]+)""#).unwrap();
        re.captures_iter(xml).map(|c| c[1].to_string()).collect()
    };
    let installed_state = |names_in: &[String]| -> Result<Vec<String>> {
        let mut out = vec![];
        for spec in names_in {
            let (_, pname, _) = zypper_split_spec(spec);
            if pname.contains('*') || pname.contains('?') {
                let all = ctx.conn.exec("rpm -qa --qf '%{NAME}\\n'")?.stdout;
                if all.lines().any(|l| glob_match_simple(&pname, l.trim())) {
                    out.push(spec.clone());
                }
            } else if ctx.conn.exec(&format!("rpm -q --quiet {}", q(&pname)))?.rc == 0 {
                out.push(spec.clone());
            }
        }
        Ok(out)
    };
    let mut metadata_downloaded = false;
    if update_cache && !ctx.check {
        let cmd = build_cmd("refresh");
        let o = exec_cmd(&cmd)?;
        if !matches!(o.rc, 0 | 102 | 103 | 106 | 107) {
            let mut r = fail("Zypper refresh run failed.".to_string());
            r.insert("cmd".into(), json!(cmd));
            r.insert("rc".into(), o.rc.into());
            r.insert("stdout".into(), o.stdout.into());
            r.insert("stderr".into(), o.stderr.into());
            return Ok(r);
        }
        metadata_downloaded = o.stdout.contains("id=\"raw-refresh\"");
    }
    if names.is_empty() {
        let mut r = res(metadata_downloaded);
        r.insert("update_cache".into(), update_cache.into());
        r.insert("reboot_required".into(), false.into());
        return Ok(r);
    }
    if names != ["*"] && state == "dist-upgrade" {
        return Ok(fail("Can not dist-upgrade specific packages."));
    }
    let mut retvals: Option<(Vec<String>, crate::conn::Output, Vec<String>)> = None;
    let mut packages_changed = false;
    if names == ["*"] && matches!(state, "latest" | "dist-upgrade") {
        let sub = if ptype == "patch" {
            "patch"
        } else if state == "dist-upgrade" {
            "dist-upgrade"
        } else {
            "update"
        };
        let cmd = build_cmd(sub);
        let o = exec_cmd(&cmd)?;
        packages_changed = zypper_has_solvable(&o.stdout);
        retvals = Some((cmd, o, vec![]));
    } else if state == "absent" {
        for spec in &names {
            let (prefix, _, _) = zypper_split_spec(spec);
            if prefix == "+" {
                return Ok(fail("Can not combine '+' prefix with state=remove/absent."));
            }
            if spec.contains("://") || spec.ends_with(".rpm") {
                return Ok(fail("Can not remove via URL."));
            }
        }
        if ptype == "patch" {
            return Ok(fail("Can not remove patches."));
        }
        let pre: Vec<(String, String)> = names
            .iter()
            .map(|s| {
                let (_, p, v) = zypper_split_spec(s);
                (p, v)
            })
            .collect();
        let nover: Vec<String> = pre
            .iter()
            .filter(|(_, v)| v.is_empty())
            .map(|(p, _)| p.clone())
            .collect();
        let installed = installed_state(&nover)?;
        let mut chosen = vec![];
        for (p, v) in &pre {
            let is_inst = if p.contains('*') || p.contains('?') {
                ctx.conn
                    .exec(&format!("rpm -qa --qf '%{{NAME}}\\n' | grep -qx {}", q(p)))
                    .map(|o| o.rc == 0)
                    .unwrap_or(false)
            } else {
                installed.iter().any(|s| s == p)
                    || ctx
                        .conn
                        .exec(&format!("rpm -q --quiet {}", q(p)))
                        .map(|o| o.rc == 0)
                        .unwrap_or(false)
            };
            if is_inst {
                chosen.push(format!("{p}{v}"));
            }
        }
        if !chosen.is_empty() {
            let mut cmd = build_cmd("remove");
            cmd.extend(chosen);
            let o = exec_cmd(&cmd)?;
            packages_changed = zypper_has_solvable(&o.stdout);
            retvals = Some((cmd, o, vec![]));
        }
    } else {
        // present / latest
        if matches!(state, "present" | "latest") {
            let mut url_specs = vec![];
            let mut pkg_specs: Vec<(String, String, String, Option<String>)> = vec![];
            for spec in &names {
                if spec.contains("://") || spec.ends_with(".rpm") {
                    url_specs.push(spec.clone());
                    continue;
                }
                let (mut prefix, pname, version) = zypper_split_spec(spec);
                if prefix.is_empty() {
                    prefix = "+".to_string();
                }
                pkg_specs.push((prefix, pname, version, None));
            }
            let want_latest = state == "latest";
            if !want_latest {
                let nover: Vec<String> = pkg_specs
                    .iter()
                    .filter(|(_, _, v, _)| v.is_empty())
                    .map(|(_, p, _, _)| p.clone())
                    .collect();
                let installed = installed_state(&nover)?;
                let mut kept = vec![];
                for (prefix, pname, version, _) in pkg_specs {
                    if !version.is_empty() {
                        kept.push((prefix, pname, version, None));
                        continue;
                    }
                    let should_install = prefix == "+";
                    let is_inst = if pname.contains('*') || pname.contains('?') {
                        let all = ctx.conn.exec("rpm -qa --qf '%{NAME}\\n'")?.stdout;
                        all.lines().any(|l| glob_match_simple(&pname, l.trim()))
                    } else {
                        installed.contains(&pname)
                    };
                    if should_install != is_inst {
                        kept.push((prefix, pname, version, None));
                    }
                }
                pkg_specs = kept;
            }
            if !pkg_specs.is_empty() || !url_specs.is_empty() {
                let mut cmd = build_cmd("install");
                if pkg_specs.iter().any(|(_, _, v, _)| !v.is_empty()) || !url_specs.is_empty() {
                    // oldpackage is default false; version handlers need it via options,
                    // leave user options as provided (zypper itself resolves versions too)
                }
                cmd.push("--".into());
                cmd.extend(url_specs);
                for (prefix, pname, version, _) in pkg_specs {
                    cmd.push(format!("{prefix}{pname}{version}"));
                }
                let o = exec_cmd(&cmd)?;
                packages_changed = zypper_has_solvable(&o.stdout);
                retvals = Some((cmd, o, vec![]));
            }
        }
    }
    if let Some((cmd, o, _)) = retvals {
        if o.rc == 104 {
            let msg = zypper_last_error(&o.stdout)
                .unwrap_or_else(|| format!("Zypper run command failed with return code {}.", o.rc));
            return Ok(zypper_fail(&msg, &cmd, o.rc, &o.stdout, &o.stderr, false));
        }
        if !matches!(o.rc, 0 | 102 | 103 | 106 | 107) {
            return Ok(zypper_fail(
                &format!("Zypper run command failed with return code {}.", o.rc),
                &cmd,
                o.rc,
                &o.stdout,
                &o.stderr,
                false,
            ));
        }
        let changed = matches!(o.rc, 0 | 102) && packages_changed;
        let reboot = o.rc == 102;
        let mut r = res(changed);
        r.insert("name".into(), json!(names));
        r.insert("state".into(), state.to_string().into());
        r.insert("update_cache".into(), update_cache.into());
        r.insert("reboot_required".into(), reboot.into());
        r.insert("cmd".into(), json!(cmd));
        r.insert("rc".into(), o.rc.into());
        if changed {
            r.insert("stdout".into(), o.stdout.clone().into());
            r.insert(
                "stdout_lines".into(),
                Value::Array(o.stdout.lines().map(Value::from).collect()),
            );
            r.insert("stderr".into(), o.stderr.clone().into());
            r.insert(
                "stderr_lines".into(),
                Value::Array(o.stderr.lines().map(Value::from).collect()),
            );
            if ctx.diff {
                let pk = xml_packages(&o.stdout);
                r.insert(
                    "diff".into(),
                    json!({"prepared": format!("installed: {}", pk.join(", "))}),
                );
            }
        }
        return Ok(r);
    }
    // nothing to do: no cmd/stdout/stderr keys, rc 0
    let mut r = res(false);
    r.insert("name".into(), json!(names));
    r.insert("state".into(), state.to_string().into());
    r.insert("update_cache".into(), update_cache.into());
    r.insert("reboot_required".into(), false.into());
    r.insert("rc".into(), 0.into());
    Ok(r)
}

/// community.general.pkgng: binary packages on FreeBSD using pkg(8).
pub(super) fn pkgng(a: &Args, ctx: &Ctx) -> Result<Res> {
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let mut names = if a.contains_key("name") {
        list(a, "name")
    } else {
        list(a, "pkg")
    };
    if names.is_empty() {
        return Ok(fail("missing required arguments: name".to_string()));
    }
    if names.len() == 1 && (names[0].contains(',') || names[0].contains(' ')) {
        names = names[0]
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|x| !x.is_empty())
            .map(String::from)
            .collect();
    }
    let cached = bo(a, "cached", false);
    let use_globs = a.get("use_globs").and_then(loose_bool).unwrap_or(true);
    let dir_arg = if let Some(v) = st(a, "rootdir") {
        format!(" --rootdir={}", q(&v))
    } else if let Some(v) = st(a, "chroot") {
        format!(" --chroot={}", q(&v))
    } else if let Some(v) = st(a, "jail") {
        format!(" --jail={}", q(&v))
    } else {
        String::new()
    };
    let env = if bo(a, "ignore_osver", false) {
        "BATCH=yes LANGUAGE=C LC_ALL=C IGNORE_OSVERSION=yes"
    } else {
        "BATCH=yes LANGUAGE=C LC_ALL=C"
    };
    let dir = format!("{env} pkg{dir_arg}");
    let run =
        |args: &str| -> Result<crate::conn::Output> { ctx.conn.exec(&format!("{dir} {args}")) };
    let query = |name: &str| -> Result<bool> {
        let g = if use_globs { "-g " } else { "" };
        Ok(run(&format!("info {g}-e {}", q(name)))?.rc == 0)
    };
    let query_update = |name: &str| -> Result<bool> {
        let o = ctx
            .conn
            .exec(&format!("{dir} upgrade -n {} 2>&1 || true", q(name)))?;
        if o.rc == 1 {
            return Ok(true);
        }
        Ok(o.stdout.lines().any(|l| {
            let l = l.trim();
            l.starts_with("The following ")
                && l.contains("will be affected")
                && l.split_whitespace()
                    .nth(2)
                    .and_then(|n| n.parse::<i64>().ok())
                    .unwrap_or(0)
                    > 0
        }))
    };
    let mut changed = false;
    let mut msgs: Vec<String> = vec![];
    let mut out_all = String::new();
    let mut err_all = String::new();

    if names.iter().any(|n| n == "*") && state == "latest" {
        let o = run(if ctx.check {
            "upgrade -n"
        } else {
            "upgrade -y"
        })?;
        out_all.push_str(&o.stdout);
        err_all.push_str(&o.stderr);
        if o.rc != 0 && !ctx.check {
            return Ok(fail(format!(
                "failed to upgrade all packages: {}",
                o.stderr.trim()
            )));
        }
        let mut n = 0i64;
        for l in o.stdout.lines() {
            let l = l.trim();
            for key in [
                "Number of packages to be upgraded:",
                "Number of packages to be reinstalled:",
            ] {
                if let Some(v) = l.strip_prefix(key) {
                    n += v.trim().parse::<i64>().unwrap_or(0);
                }
            }
        }
        if n > 0 {
            changed = true;
            msgs.push(format!("updated {n} package(s)"));
        } else {
            msgs.push("no packages need upgrades".into());
        }
        names.retain(|n| n != "*");
    }

    let mut installs: Vec<String> = vec![];
    let mut upgrades: Vec<String> = vec![];
    let mut removes: Vec<String> = vec![];
    if state == "present" || state == "latest" {
        if !ctx.check && !cached {
            let o = run("update")?;
            out_all.push_str(&o.stdout);
            err_all.push_str(&o.stderr);
            if o.rc != 0 {
                return Ok(fail(format!(
                    "Could not update catalogue [{}]: {} {}",
                    o.rc,
                    o.stdout.trim(),
                    o.stderr.trim()
                )));
            }
        }
        for name in &names {
            let installed = query(name)?;
            if installed && state == "present" {
                continue;
            }
            if installed {
                if !query_update(name)? {
                    continue;
                }
                upgrades.push(name.clone());
            } else {
                installs.push(name.clone());
            }
        }
        let mut total = 0usize;
        if !installs.is_empty() {
            if ctx.check {
                total += installs.len();
            } else {
                let mut args = String::from("install -g ");
                if cached {
                    args.push_str("-U ");
                }
                args.push_str("-y ");
                args.push_str(&installs.iter().map(|x| q(x)).collect::<Vec<_>>().join(" "));
                let o = run(&args)?;
                out_all.push_str(&o.stdout);
                err_all.push_str(&o.stderr);
                let mut ok = 0usize;
                for name in &installs {
                    if query(name)? {
                        ok += 1;
                    } else {
                        return Ok(fail(format!("failed to install {name}",)));
                    }
                }
                total += ok;
            }
        }
        if !upgrades.is_empty() {
            if ctx.check {
                total += upgrades.len();
            } else {
                let mut args = String::from("upgrade -g ");
                if cached {
                    args.push_str("-U ");
                }
                args.push_str("-y ");
                args.push_str(&upgrades.iter().map(|x| q(x)).collect::<Vec<_>>().join(" "));
                let o = run(&args)?;
                out_all.push_str(&o.stdout);
                err_all.push_str(&o.stderr);
                let mut ok = 0usize;
                for name in &upgrades {
                    if !query_update(name)? {
                        ok += 1;
                    } else {
                        return Ok(fail(format!("failed to upgrade {name}")));
                    }
                }
                total += ok;
            }
        }
        if total > 0 {
            changed = true;
            let mut parts = vec![];
            if !installs.is_empty() {
                parts.push(if installs.len() == 1 {
                    "installed 1 package".to_string()
                } else {
                    format!("installed {} packages", installs.len())
                });
            }
            if !upgrades.is_empty() {
                parts.push(if upgrades.len() == 1 {
                    "upgraded 1 package".to_string()
                } else {
                    format!("upgraded {} packages", upgrades.len())
                });
            }
            msgs.push(parts.join("; "));
        } else {
            msgs.push(format!("package(s) already {state}"));
        }
    } else if state == "absent" {
        for name in &names {
            if query(name)? {
                removes.push(name.clone());
            }
        }
        let mut total = 0usize;
        for name in &removes {
            if !ctx.check {
                let o = run(&format!("delete -y {}", q(name)))?;
                out_all.push_str(&o.stdout);
                err_all.push_str(&o.stderr);
                if query(name)? {
                    return Ok(fail(format!(
                        "failed to remove {name}: {}",
                        o.stdout.trim()
                    )));
                }
            }
            total += 1;
        }
        if total > 0 {
            changed = true;
            msgs.push(format!("removed {total} package(s)"));
        } else {
            msgs.push("package(s) already absent".into());
        }
    } else {
        return Ok(fail(format!(
            "value of state must be one of: absent, latest, present, got: {state}"
        )));
    }

    if bo(a, "autoremove", false) {
        let o = run("autoremove -n")?;
        out_all.push_str(&o.stdout);
        err_all.push_str(&o.stderr);
        let mut n = 0i64;
        for l in o.stdout.lines() {
            let l = l.trim();
            if let Some(rest) =
                l.strip_prefix("Deinstallation has been requested for the following ")
                && let Some(v) = rest.split_whitespace().next()
            {
                n = v.parse::<i64>().unwrap_or(0);
            }
        }
        if n > 0 {
            if !ctx.check {
                let o = run("autoremove -y")?;
                out_all.push_str(&o.stdout);
                err_all.push_str(&o.stderr);
            }
            changed = true;
            msgs.push(format!("autoremoved {n} package(s)"));
        } else {
            msgs.push("no package(s) to autoremove".into());
        }
    }

    let mut r = res(changed);
    r.insert("msg".into(), msgs.join(", ").into());
    r.insert("stdout".into(), out_all.clone().into());
    r.insert(
        "stdout_lines".into(),
        Value::Array(out_all.lines().map(Value::from).collect()),
    );
    r.insert("stderr".into(), err_all.clone().into());
    r.insert(
        "stderr_lines".into(),
        Value::Array(err_all.lines().map(Value::from).collect()),
    );
    Ok(r)
}

pub(super) fn pip(a: &Args, ctx: &Ctx) -> Result<Res> {
    let mut venv_created = false;
    let exe = if let Some(venv) = st(a, "virtualenv") {
        let vc = st(a, "virtualenv_command").unwrap_or_else(|| "python3 -m venv".into());
        if ctx.conn.exec(&format!("test -x {}/bin/pip", q(&venv)))?.rc != 0 {
            if !ctx.check {
                let mut cmd = vc;
                if let Some(py) = st(a, "virtualenv_python") {
                    cmd = format!("{py} -m venv");
                }
                if bo(a, "virtualenv_site_packages", false) {
                    cmd += " --system-site-packages";
                }
                let o = ctx.conn.exec(&format!("{cmd} {}", q(&venv)))?;
                if o.rc != 0 {
                    return Ok(fail(format!("{}{}", o.stdout.trim(), o.stderr.trim())));
                }
            }
            venv_created = true;
        }
        format!("{venv}/bin/pip")
    } else {
        st(a, "executable").unwrap_or_else(|| "pip3".into())
    };
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let mut names = list(a, "name");
    if let Some(r) = st(a, "requirements") {
        let o = ctx
            .conn
            .exec(&format!("{} install -r {}", q(&exe), q(&r)))?;
        if o.rc != 0 {
            return Ok(fail(o.stderr.trim().to_string()));
        }
        return Ok(res(
            venv_created || o.stdout.contains("Successfully installed")
        ));
    }
    let ver = st(a, "version");
    if names.len() == 1
        && let Some(v) = &ver
    {
        names[0] = format!("{}=={}", names[0], v);
    }
    let mut changed = venv_created;
    for n in &names {
        let base = n.split(|c| "=<>!~[ ".contains(c)).next().unwrap_or(n);
        let have = ctx
            .conn
            .exec(&format!("{} show {} 2>/dev/null", q(&exe), q(base)))?;
        let installed = have.rc == 0;
        let pinned_ok = match n.split_once("==") {
            Some((_, v)) => have
                .stdout
                .lines()
                .any(|l| l.trim() == format!("Version: {v}")),
            None => true,
        };
        let cmd = match state.as_str() {
            "absent" if installed => Some(format!("{} uninstall -y {}", q(&exe), q(base))),
            "latest" => Some(format!("{} install -U {}", q(&exe), q(n))),
            "present" | "forcereinstall" if !installed || !pinned_ok => {
                let mut extra = st(a, "extra_args")
                    .map(|e| format!(" {e}"))
                    .unwrap_or_default();
                if bo(a, "break_system_packages", false) {
                    extra += " --break-system-packages";
                }
                if bo(a, "editable", false) {
                    extra += " -e";
                }
                Some(format!("{} install{extra} {}", q(&exe), q(n)))
            }
            _ => None,
        };
        if let Some(c) = cmd {
            if state == "latest" {
                if ctx.check {
                    continue;
                }
                let o = ctx.conn.exec(&c)?;
                if o.rc != 0 {
                    return Ok(fail(o.stderr.trim().to_string()));
                }
                changed |= o.stdout.contains("Successfully installed");
                continue;
            }
            changed = true;
            if !ctx.check {
                let o = ctx.conn.exec(&c)?;
                if o.rc != 0 {
                    return Ok(fail(format!("{}{}", o.stdout.trim(), o.stderr.trim())));
                }
            }
        }
    }
    Ok(res(changed))
}

pub(super) fn package_facts(a: &Args, ctx: &Ctx) -> Result<Res> {
    let want = {
        let l = list(a, "manager");
        if l.is_empty() {
            vec!["auto".to_string()]
        } else {
            l
        }
    };
    let have = |bin: &str| {
        ctx.conn
            .exec(&format!("command -v {bin}"))
            .map(|o| o.rc == 0)
            .unwrap_or(false)
    };
    let mut mgrs: Vec<&str> = vec![];
    for m in ["apt", "rpm", "pacman", "apk", "pkg"] {
        let bin = match m {
            "apt" => "dpkg-query",
            "rpm" => "rpm",
            "pacman" => "pacman",
            "apk" => "apk",
            _ => "pkg",
        };
        let aliases: &[&str] = match m {
            "pkg" => &["pkg", "pkgng", "pkg5"],
            _ => &[m],
        };
        let asked = want.iter().any(|w| aliases.contains(&w.as_str()));
        let auto = want.iter().any(|w| w == "auto")
            && mgrs.is_empty()
            && have(bin)
            && (m != "pkg"
                || ctx
                    .conn
                    .exec("uname -s")
                    .map(|o| o.stdout.trim() == "FreeBSD")
                    .unwrap_or(false));
        if asked || auto {
            if have(bin) {
                mgrs.push(m);
            } else if asked {
                return Ok(fail(format!(
                    "Could not find a package manager for '{m}' on this host"
                )));
            }
        }
    }
    if mgrs.is_empty() {
        return Ok(fail(
            "Could not detect a supported package manager from the following list: ['rpm', 'apk', 'apt', 'pkg_info', 'pacman', 'portage'], or the required Python library is not installed. Check warnings for details.",
        ));
    }
    let mut pk: Map<String, Value> = Map::new();
    let mut push = |name: &str, e: Value| {
        pk.entry(name.to_string())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .unwrap()
            .push(e);
    };
    for mgr in mgrs {
        match mgr {
            "apt" => {
                let o = ctx.conn.exec("dpkg-query -W -f='${Package}\\t${Version}\\t${Architecture}\\t${Section}\\t${Maintainer}\\t${Status}\\n'")?;
                for l in o.stdout.lines() {
                    let f: Vec<&str> = l.split('\t').collect();
                    if f.len() < 6 || !f[5].ends_with("installed") {
                        continue;
                    }
                    push(
                        f[0],
                        json!({"name": f[0], "version": f[1], "arch": f[2], "category": f[3], "origin": f[4], "source": "apt"}),
                    );
                }
            }
            "rpm" => {
                let o = ctx.conn.exec(
                    "rpm -qa --qf '%{NAME}\\t%{VERSION}\\t%{RELEASE}\\t%{EPOCH}\\t%{ARCH}\\n'",
                )?;
                for l in o.stdout.lines() {
                    let f: Vec<&str> = l.split('\t').collect();
                    if f.len() < 5 {
                        continue;
                    }
                    let epoch = if f[3] == "(none)" {
                        Value::Null
                    } else {
                        f[3].parse::<i64>().map(Value::from).unwrap_or(Value::Null)
                    };
                    push(
                        f[0],
                        json!({"name": f[0], "version": f[1], "release": f[2], "epoch": epoch, "arch": f[4], "source": "rpm"}),
                    );
                }
            }
            "pkg" => {
                let o = ctx
                    .conn
                    .exec("LC_ALL=C LANGUAGE=C pkg query '%n\t%v\t%R\t%t\t%a\t%q\t%o\t%p\t%V'")?;
                for l in o.stdout.lines() {
                    let f: Vec<&str> = l.split('\t').collect();
                    if f.len() < 9 {
                        continue;
                    }
                    let (ver_raw, port_epoch): (&str, Value) = match f[1].split_once(',') {
                        Some((v, e)) => (v, Value::from(e)),
                        None => (f[1], Value::from(0)),
                    };
                    let (ver, revision) = match ver_raw.split_once('_') {
                        Some((v, r)) => (v, r),
                        None => (ver_raw, "0"),
                    };
                    let arch = f[5].split(':').nth(2).unwrap_or(f[5]);
                    let category = f[6].split('/').next().unwrap_or(f[6]);
                    push(
                        f[0],
                        json!({
                            "name": f[0],
                            "version": ver,
                            "origin": f[2],
                            "installed": f[3],
                            "automatic": f[4] != "0",
                            "arch": arch,
                            "category": category,
                            "prefix": f[7],
                            "vital": f[8] != "0",
                            "port_epoch": port_epoch,
                            "revision": revision,
                            "source": "pkg",
                        }),
                    );
                }
            }
            "pacman" => {
                let o = ctx.conn.exec("pacman -Q")?;
                for l in o.stdout.lines() {
                    let mut it = l.split_whitespace();
                    if let (Some(n), Some(v)) = (it.next(), it.next()) {
                        push(n, json!({"name": n, "version": v, "source": "pacman"}));
                    }
                }
            }
            _ => {
                let o = ctx.conn.exec("apk info -v")?;
                for l in o.stdout.lines() {
                    if let Some((n, v)) = l.rsplit_once('-').and_then(|(rest, rel)| {
                        rest.rsplit_once('-')
                            .map(|(n, ver)| (n, format!("{ver}-{rel}")))
                    }) {
                        push(n, json!({"name": n, "version": v, "source": "apk"}));
                    }
                }
            }
        }
    }
    let mut f = Map::new();
    f.insert("packages".into(), Value::Object(pk));
    let mut r = res(false);
    r.insert("ansible_facts".into(), Value::Object(f));
    Ok(r)
}

pub(super) fn deb822_repository(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let legacy: String = name
        .to_lowercase()
        .split(|c: char| c == '_' || c.is_whitespace())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
        .collect();
    let dir = "/etc/apt/sources.list.d";
    let slug = if ctx
        .conn
        .exec(&format!("test -e {dir}/{legacy}.sources"))?
        .rc
        == 0
    {
        legacy
    } else {
        name.replace(' ', "-")
    };
    let dest = format!("{dir}/{slug}.sources");
    let key_base = format!("/etc/apt/keyrings/{slug}");
    if st(a, "state").as_deref() == Some("absent") {
        let mut changed = false;
        let mut key_file = format!("{key_base}.gpg");
        for f in [
            dest.clone(),
            format!("{key_base}.asc"),
            format!("{key_base}.gpg"),
        ] {
            if ctx.conn.exec(&format!("test -e {}", q(&f)))?.rc == 0 {
                changed = true;
                if !ctx.check {
                    ctx.conn.exec(&format!("rm -f {}", q(&f)))?;
                }
            }
        }
        if !changed || key_file.is_empty() {
            key_file = format!("{key_base}.gpg");
        }
        let mut r = res(changed);
        r.insert("repo".into(), Value::Null);
        r.insert("dest".into(), dest.into());
        r.insert("key_filename".into(), key_file.into());
        return Ok(r);
    }
    let mut changed = false;
    let mut key_filename: Option<String> = None;
    // field name -> value, sorted by option name like Ansible does
    let mut fields: std::collections::BTreeMap<String, String> = Default::default();
    let title = |k: &str| -> String {
        match k {
            "name" => "X-Repolib-Name".into(),
            "uris" => "URIs".into(),
            _ => k
                .split('_')
                .map(|w| {
                    let mut c = w.chars();
                    c.next()
                        .map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join("-"),
        }
    };
    let mut keys: Vec<&String> = a.keys().collect();
    keys.sort();
    let mut ordered: Vec<(String, String)> = vec![];
    let params: Vec<String> = [
        "allow_downgrade_to_insecure",
        "allow_insecure",
        "allow_weak",
        "architectures",
        "by_hash",
        "check_date",
        "check_valid_until",
        "components",
        "date_max_future",
        "enabled",
        "exclude",
        "include",
        "inrelease_path",
        "languages",
        "name",
        "pdiffs",
        "signed_by",
        "suites",
        "targets",
        "trusted",
        "types",
        "uris",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for k in &params {
        let v = match a.get(k) {
            Some(v) if !v.is_null() => v.clone(),
            None if k == "types" => json!(["deb"]),
            _ => continue,
        };
        let mut text = match &v {
            Value::Bool(b) => (if *b { "yes" } else { "no" }).to_string(),
            Value::Array(l) => l
                .iter()
                .map(|x| {
                    x.as_str()
                        .map(String::from)
                        .unwrap_or_else(|| x.to_string())
                })
                .collect::<Vec<_>>()
                .join(" "),
            Value::String(t) => t.clone(),
            o => o.to_string(),
        };
        if k == "types" && !matches!(&v, Value::Array(_) | Value::String(_)) {
            continue;
        }
        if k == "signed_by" {
            // existing file, URL / inline key, or a plain key id passed through
            if ctx.conn.exec(&format!("test -f {}", q(&text)))?.rc == 0 {
                key_filename = Some(text.clone());
            } else if text.starts_with("http://") || text.starts_with("https://") {
                let o = ctx.conn.exec(&format!("curl -fsSL {}", q(&text)))?;
                if o.rc != 0 {
                    return Ok(fail("Could not fetch signed_by key."));
                }
                let armored = o.stdout.contains("-----BEGIN PGP PUBLIC KEY BLOCK-----");
                let kf = format!("{key_base}.{}", if armored { "asc" } else { "gpg" });
                let have = ctx.conn.get_bytes(&kf)?;
                if have.as_deref() != Some(o.stdout.as_bytes()) {
                    changed = true;
                    if !ctx.check {
                        ctx.conn
                            .exec("mkdir -p /etc/apt/keyrings && chmod 0755 /etc/apt/keyrings")?;
                        ctx.conn.put(&kf, o.stdout.as_bytes(), Some("644"))?;
                    }
                }
                key_filename = Some(kf.clone());
                text = kf;
            } else if text.contains("BEGIN PGP") {
                let kf = format!("{key_base}.asc");
                if ctx.conn.get_bytes(&kf)?.as_deref() != Some(text.as_bytes()) {
                    changed = true;
                    if !ctx.check {
                        ctx.conn
                            .exec("mkdir -p /etc/apt/keyrings && chmod 0755 /etc/apt/keyrings")?;
                        ctx.conn.put(&kf, text.as_bytes(), Some("644"))?;
                    }
                }
                key_filename = Some(kf.clone());
                text = kf;
            }
        }
        if text.contains('\n') {
            text = format!(
                "\n{}",
                text.trim()
                    .lines()
                    .map(|l| {
                        let l = l.trim();
                        format!("    {}", if l.is_empty() { "." } else { l })
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }
        ordered.push((title(k), text));
    }
    let _ = &mut fields;
    let repo: String = ordered.iter().map(|(k, v)| format!("{k}: {v}\n")).collect();
    let mode = st(a, "mode").unwrap_or_else(|| "0644".into());
    let cur = ctx.conn.get_bytes(&dest)?;
    if cur.as_deref() != Some(repo.as_bytes()) {
        changed = true;
        if !ctx.check {
            ctx.conn
                .put(&dest, repo.as_bytes(), Some(mode.trim_start_matches('0')))?;
        }
    }
    let mut r = res(changed);
    r.insert("repo".into(), repo.into());
    r.insert("dest".into(), dest.into());
    r.insert(
        "key_filename".into(),
        key_filename.map(Value::from).unwrap_or(Value::Null),
    );
    Ok(r)
}

fn apt_repo_state(
    repo: &str,
    state: &str,
    changed: bool,
    added: Vec<Value>,
    removed: Vec<Value>,
) -> Res {
    let mut r = res(changed);
    r.insert("repo".into(), repo.into());
    r.insert("state".into(), state.into());
    r.insert("sources_added".into(), Value::Array(added));
    r.insert("sources_removed".into(), Value::Array(removed));
    r
}

fn apt_repository_ppa(a: &Args, ctx: &Ctx, repo: &str) -> Result<Res> {
    // UbuntuSourcesList checks for apt-key or gpg before doing any work.
    let apt_key = ctx
        .conn
        .exec("command -v apt-key 2>/dev/null")
        .map(|o| {
            if o.rc == 0 {
                o.stdout.trim().to_string()
            } else {
                String::new()
            }
        })
        .unwrap_or_default();
    let gpg = ctx
        .conn
        .exec("command -v gpg 2>/dev/null")
        .map(|o| {
            if o.rc == 0 {
                o.stdout.trim().to_string()
            } else {
                String::new()
            }
        })
        .unwrap_or_default();
    if apt_key.is_empty() && gpg.is_empty() {
        return Ok(fail(
            "Either apt-key or gpg binary is required, but neither could be found.The apt-key CLI has been deprecated and removed in modern Debian and derivatives, you might want to use \"deb822_repository\" instead.",
        ));
    }
    let ppa = repo.trim().strip_prefix("ppa:").unwrap_or("");
    let mut it = ppa.splitn(2, '/');
    let owner = it.next().unwrap_or("").trim();
    let name = it.next().unwrap_or("ppa").trim();
    if owner.is_empty() {
        return Ok(fail(format!("Invalid repository string: {repo}")));
    }
    let codename = if let Some(c) = st(a, "codename") {
        c
    } else {
        ctx.conn
            .exec(r#"sh -c '. /etc/os-release 2>/dev/null; printf %s "${VERSION_CODENAME:-$UBUNTU_CODENAME}"'"#)
            .map(|o| o.stdout.trim().to_string())
            .unwrap_or_default()
    };
    let source =
        format!("deb https://ppa.launchpadcontent.net/{owner}/{name}/ubuntu {codename} main");
    let safe = source
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>();
    let fname = st(a, "filename").unwrap_or_else(|| {
        source
            .split_whitespace()
            .filter(|w| !w.starts_with('[') && *w != "deb" && *w != "deb-src")
            .take(1)
            .collect::<Vec<_>>()
            .join("_")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>()
    });
    let path = format!("/etc/apt/sources.list.d/{fname}.list");
    let exists = ctx
        .conn
        .exec(&format!(
            "grep -RqsF -- {} /etc/apt/sources.list /etc/apt/sources.list.d 2>/dev/null",
            q(&source)
        ))?
        .rc
        == 0;
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    if state == "absent" {
        if !exists {
            return Ok(apt_repo_state(repo, "absent", false, vec![], vec![]));
        }
        if !ctx.check {
            let _ = ctx.conn.exec(&format!(
                "for f in /etc/apt/sources.list /etc/apt/sources.list.d/*.list; do [ -f \"$f\" ] && sed -i {} \"$f\"; done",
                q(&format!("/{}/d", source.replace('/', "\\/")))
            ));
        }
        return Ok(apt_repo_state(
            repo,
            "absent",
            true,
            vec![],
            vec![Value::String(path)],
        ));
    }
    if exists {
        return Ok(apt_repo_state(repo, &state, false, vec![], vec![]));
    }
    // Fetch the PPA metadata from Launchpad like UbuntuSourcesList._get_ppa_info.
    let url = format!("https://api.launchpad.net/1.0/~{owner}/+archive/{name}");
    let fetch = ctx.conn.exec(&format!(
        "d=$(mktemp -d); wget -S -O \"$d/b\" {} 2>\"$d/h\"; rc=$?; echo \"@@RC=$rc\"; echo @@H; cat \"$d/h\"; echo @@B; cat \"$d/b\"; rm -rf \"$d\"",
        q(&url)
    ))?;
    let all = format!("{}{}", fetch.stdout, fetch.stderr);
    let (hdr, body) = match all.split_once("@@B") {
        Some((h, b)) => (h.to_string(), b.to_string()),
        None => (String::new(), String::new()),
    };
    let rc: i32 = hdr
        .lines()
        .find_map(|l| l.strip_prefix("@@RC="))
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(fetch.rc);
    if rc != 0 {
        let status = hdr.lines().find_map(|l| {
            let l = l.trim();
            let rest = l
                .strip_prefix("HTTP/")
                .and_then(|r| r.split_once(' '))
                .map(|(_, r)| r)?;
            let mut p = rest.splitn(2, ' ');
            let code = p.next()?.trim();
            let reason = p.next().unwrap_or("").trim();
            code.parse::<u16>().ok().map(|c| (c, reason.to_string()))
        });
        let msg = match status {
            Some((c, reason)) => {
                format!("failed to fetch PPA information, error was: HTTP Error {c}: {reason}")
            }
            None => format!(
                "failed to fetch PPA information, error was: Request failed: wget exited with status {rc}"
            ),
        };
        return Ok(fail(msg));
    }
    let fp = serde_json::from_str::<Value>(body.trim())
        .ok()
        .and_then(|v| {
            v.get("signing_key_fingerprint")
                .and_then(|x| x.as_str())
                .map(String::from)
        })
        .unwrap_or_default();
    let mut key_exists = false;
    if !apt_key.is_empty() && !fp.is_empty() {
        let cmd = format!("LC_ALL=C {} export {}", q(&apt_key), q(&fp));
        let o = ctx.conn.exec(&cmd)?;
        if o.rc != 0 {
            let mut r = fail(o.stderr.trim().to_string());
            r.insert(
                "cmd".into(),
                Value::Array(vec![
                    apt_key.clone().into(),
                    "export".into(),
                    fp.clone().into(),
                ]),
            );
            r.insert("rc".into(), o.rc.into());
            r.insert("stdout".into(), o.stdout.clone().into());
            r.insert("stderr".into(), o.stderr.clone().into());
            let split =
                |s: &str| Value::Array(s.lines().map(|l| Value::String(l.to_string())).collect());
            r.insert("stdout_lines".into(), split(&o.stdout));
            r.insert("stderr_lines".into(), split(&o.stderr));
            return Ok(r);
        }
        key_exists = !o.stderr.contains("nothing exported");
    }
    if !key_exists && !ctx.check && !fp.is_empty() {
        // Add the signing key the way UbuntuSourcesList does.
        if !apt_key.is_empty() {
            let cmd = format!(
                "{} adv --recv-keys --no-tty --keyserver hkp://keyserver.ubuntu.com:80 {}",
                q(&apt_key),
                q(&fp)
            );
            let o = ctx.conn.exec(&cmd)?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
        }
    }
    let content = format!("{source}\n");
    if ctx.check {
        return Ok(apt_repo_state(
            repo,
            &state,
            true,
            vec![Value::String(path)],
            vec![],
        ));
    }
    let _ = safe;
    let r = put_content(&Map::new(), ctx, &path, content.as_bytes())?;
    if r.get("changed").and_then(|c| c.as_bool()) == Some(true) && bo(a, "update_cache", true) {
        ctx.conn.exec("apt-get update -qq")?;
    }
    Ok(apt_repo_state(
        repo,
        &state,
        r.get("changed").and_then(|c| c.as_bool()).unwrap_or(true),
        vec![Value::String(path)],
        vec![],
    ))
}

pub(super) fn apt_repository(a: &Args, ctx: &Ctx) -> Result<Res> {
    let repo = st(a, "repo").ok_or_else(|| anyhow!("missing repo"))?;
    if repo.trim().starts_with("ppa:") {
        return apt_repository_ppa(a, ctx, &repo);
    }
    let fname = st(a, "filename").unwrap_or_else(|| {
        repo.chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect::<String>()
            .trim_matches('_')
            .to_string()
    });
    let path = format!("/etc/apt/sources.list.d/{fname}.list");
    if st(a, "state").as_deref() == Some("absent") {
        let ex = ctx.conn.exec(&format!("test -e {}", q(&path)))?.rc == 0;
        if ex && !ctx.check {
            ctx.conn.exec(&format!("rm -f {}", q(&path)))?;
        }
        return Ok(res(ex));
    }
    let repo = repo.trim().to_string();
    let r = put_content(&Map::new(), ctx, &path, format!("{repo}\n").as_bytes())?;
    if r.get("changed").and_then(|c| c.as_bool()) == Some(true)
        && bo(a, "update_cache", true)
        && !ctx.check
    {
        ctx.conn.exec("apt-get update -qq")?;
    }
    Ok(r)
}

pub(super) fn apt_key(a: &Args, ctx: &Ctx) -> Result<Res> {
    let data = st(a, "data");
    let url = st(a, "url");
    let id = st(a, "id").unwrap_or_default();
    if !id.is_empty() {
        let o = ctx.conn.exec(&format!(
            "apt-key list 2>/dev/null | tr -d ' ' | grep -qi {}",
            q(&id)
        ))?;
        if o.rc == 0 && st(a, "state").as_deref() != Some("absent") {
            return Ok(res(false));
        }
    }
    if ctx.check {
        return Ok(res(true));
    }
    if st(a, "state").as_deref() == Some("absent") {
        if id.is_empty() {
            return Ok(fail("missing required arguments: id"));
        }
        let o = ctx.conn.exec(&format!("apt-key del {}", q(&id)))?;
        return Ok(if o.rc != 0 {
            fail(o.stderr.trim().to_string())
        } else {
            res(true)
        });
    }
    // keyring: import into a dedicated keyring file instead of the global trusted.gpg
    let add = match st(a, "keyring") {
        Some(k) => format!("gpg --no-default-keyring --keyring {} --import", q(&k)),
        None => "apt-key add -".to_string(),
    };
    if let Some(ks) = st(a, "keyserver")
        && !id.is_empty()
    {
        let o = ctx.conn.exec(&format!(
            "apt-key adv --keyserver {} --recv {}",
            q(&ks),
            q(&id)
        ))?;
        return Ok(if o.rc != 0 {
            fail(o.stderr.trim().to_string())
        } else {
            res(true)
        });
    }
    let o = match (data, url, st(a, "file")) {
        (Some(d), _, _) => ctx.conn.exec_stdin(&add, d.as_bytes())?,
        (None, Some(u), _) => ctx.conn.exec(&format!("curl -fsSL {} | {add}", q(&u)))?,
        (None, None, Some(f)) => ctx.conn.exec(&format!("cat {} | {add}", q(&f)))?,
        _ => return Ok(fail("one of data, file, url or keyserver required")),
    };
    if o.rc != 0 {
        return Ok(fail(o.stderr.trim().to_string()));
    }
    Ok(res(true))
}

/// `apt` with Ansible's option set, result keys and idempotence rules.
pub(super) fn apt(a: &Args, ctx: &Ctx) -> Result<Res> {
    // policy_rc_d: temporary /usr/sbin/policy-rc.d so installs do not start services
    let policy = st(a, "policy_rc_d").filter(|_| !ctx.check);
    let had = ctx.conn.exec("test -e /usr/sbin/policy-rc.d")?.rc == 0;
    if let Some(n) = &policy
        && !had
    {
        ctx.conn.exec(&format!(
            "printf '#!/bin/sh\\nexit {}\\n' > /usr/sbin/policy-rc.d && chmod 0755 /usr/sbin/policy-rc.d",
            q(n)
        ))?;
    }
    let r = apt_inner(a, ctx);
    if policy.is_some() && !had {
        let _ = ctx.conn.exec("rm -f /usr/sbin/policy-rc.d");
    }
    if bo(a, "clean", false) && !ctx.check {
        let _ = ctx.conn.exec("apt-get clean");
    }
    r
}

fn apt_inner(a: &Args, ctx: &Ctx) -> Result<Res> {
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let names = if a.contains_key("name") {
        list(a, "name")
    } else {
        list(a, "pkg")
    };
    let purge = bo(a, "purge", false);
    let mut out = res(false);
    let (mut stdout, mut stderr) = (String::new(), String::new());
    let mut changed = false;
    let mut ran = false; // a package-changing command ran
    let apt_get = |ctx: &Ctx, args: &str| -> Result<crate::conn::Output> {
        let mut cmd = String::from(
            "DEBIAN_FRONTEND=noninteractive LC_ALL=C apt-get -y -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold",
        );
        if !list(a, "dpkg_options").is_empty() {
            cmd = format!(
                "DEBIAN_FRONTEND=noninteractive LC_ALL=C apt-get -y {}",
                list(a, "dpkg_options")
                    .iter()
                    .map(|o| format!("-o Dpkg::Options::={}", q(&format!("--{o}"))))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
        if bo(a, "allow_unauthenticated", false) {
            cmd += " --allow-unauthenticated";
        }
        if bo(a, "allow_downgrade", false) {
            cmd += " --allow-downgrades";
        }
        if bo(a, "force", false) {
            cmd += " --force-yes";
        }
        let _ = bo(a, "force_apt_get", false); // apt-get is always the backend
        if bo(a, "allow_change_held_packages", false) {
            cmd += " --allow-change-held-packages";
        }
        if let Some(t) = st(a, "lock_timeout") {
            cmd += &format!(" -o DPkg::Lock::Timeout={}", q(&t));
        }
        if bo(a, "fail_on_autoremove", false) {
            cmd += " --no-remove";
        }
        if let Some(r) = st(a, "default_release") {
            cmd += &format!(" -t {}", q(&r));
        }
        if !bo(a, "install_recommends", true) {
            cmd += " --no-install-recommends";
        }
        ctx.conn.exec(&format!("{cmd} {args}"))
    };
    let apt_failed = |cmd: &str, o: &crate::conn::Output, stdout: &str, stderr: &str| -> Res {
        let mut r = fail(format!("'{cmd}' failed: {}", o.stderr.trim()));
        r.insert("rc".into(), o.rc.into());
        r.insert("stdout".into(), format!("{stdout}{}", o.stdout).into());
        r.insert("stderr".into(), format!("{stderr}{}", o.stderr).into());
        r
    };
    // --- cache
    let want_cache = bo(a, "update_cache", false) || a.contains_key("cache_valid_time");
    let stamp = "/var/lib/apt/periodic/update-success-stamp";
    let mtime = |ctx: &Ctx| -> i64 {
        ctx.conn
            .exec(&format!(
                "stat -c %Y {stamp} 2>/dev/null || stat -c %Y /var/lib/apt/lists 2>/dev/null || echo 0"
            ))
            .ok()
            .and_then(|o| o.stdout.lines().next().and_then(|l| l.trim().parse().ok()))
            .unwrap_or(0)
    };
    let mut cache_updated = false;
    if bo(a, "update_cache", false) || a.contains_key("cache_valid_time") {
        let valid = a
            .get("cache_valid_time")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
            .unwrap_or(0);
        let now: i64 = ctx
            .conn
            .exec("date +%s")?
            .stdout
            .trim()
            .parse()
            .unwrap_or(0);
        let fresh = valid > 0 && now - mtime(ctx) < valid;
        let do_update = bo(a, "update_cache", false) && !fresh;
        // the set of list files (new repositories add entries); apt.py compares cache timestamps,
        // which on stock images only move when the lists change
        let lists_sig = |ctx: &Ctx| -> String {
            ctx.conn
                .exec("ls -1 /var/lib/apt/lists 2>/dev/null | grep -v -E '^(lock|partial|auxfiles)$' | sort | cksum")
                .map(|o| o.stdout.trim().to_string())
                .unwrap_or_default()
        };
        let before_stamp = lists_sig(ctx);
        if do_update && !ctx.check {
            let retries = a
                .get("update_cache_retries")
                .and_then(|v| v.as_i64())
                .unwrap_or(5)
                .max(1);
            let delay = a
                .get("update_cache_retry_max_delay")
                .and_then(|v| v.as_i64())
                .unwrap_or(12);
            let mut last = None;
            for i in 0..retries {
                let o = ctx
                    .conn
                    .exec("DEBIAN_FRONTEND=noninteractive apt-get update")?;
                if o.rc == 0 {
                    last = None;
                    break;
                }
                last = Some(o);
                if i + 1 < retries {
                    ctx.conn
                        .exec(&format!("sleep {}", (1i64 << i).min(delay)))?;
                }
            }
            if let Some(o) = last {
                return Ok(fail(format!(
                    "Failed to update apt cache: {}",
                    o.stderr.trim()
                )));
            }
            // like apt.py: the cache counts as updated only when its timestamp moved
            cache_updated = lists_sig(ctx) != before_stamp;
        } else if do_update {
            cache_updated = true;
        }
    }
    // --- upgrade
    if let Some(up) = st(a, "upgrade").filter(|u| u != "no") {
        let sub = match up.as_str() {
            "full" | "dist" => "dist-upgrade",
            _ => "upgrade",
        };
        let sim = ctx
            .conn
            .exec(&format!("apt-get -s {sub} 2>/dev/null | grep -c '^Inst '"))?;
        if sim.stdout.trim().parse::<i64>().unwrap_or(0) > 0 {
            changed = true;
            if !ctx.check {
                let o = apt_get(ctx, sub)?;
                if o.rc != 0 {
                    return Ok(apt_failed(sub, &o, &stdout, &stderr));
                }
                stdout += &o.stdout;
                stderr += &o.stderr;
                ran = true;
            }
        }
    }
    // --- cleanup-only operations
    for (flag, sim_cmd, run_cmd) in [
        (
            "autoremove",
            "apt-get -s autoremove 2>/dev/null | grep -c '^Remv '",
            "autoremove",
        ),
        (
            "autoclean",
            "apt-get -s autoclean 2>/dev/null | grep -c '^Del '",
            "autoclean",
        ),
    ] {
        if bo(a, flag, false) && !(flag == "autoremove" && state == "absent" && !names.is_empty()) {
            let n = ctx
                .conn
                .exec(sim_cmd)?
                .stdout
                .trim()
                .parse::<i64>()
                .unwrap_or(0);
            if n > 0 {
                changed = true;
            }
            if !ctx.check {
                let o = apt_get(
                    ctx,
                    &format!(
                        "{run_cmd}{}",
                        if purge && flag == "autoremove" {
                            " --purge"
                        } else {
                            ""
                        }
                    ),
                )?;
                if o.rc != 0 {
                    return Ok(apt_failed(run_cmd, &o, &stdout, &stderr));
                }
                stdout += &o.stdout;
                stderr += &o.stderr;
                ran = true;
            }
        }
    }
    // --- .deb files
    if let Some(deb) = st(a, "deb") {
        let local = if deb.starts_with("http://") || deb.starts_with("https://") {
            let tmp = "/tmp/ransible_apt_deb.deb";
            if !ctx.check {
                let o = ctx.conn.exec(&format!("curl -fsSL -o {tmp} {}", q(&deb)))?;
                if o.rc != 0 {
                    return Ok(fail(format!(
                        "failed to download {deb}: {}",
                        o.stderr.trim()
                    )));
                }
            }
            tmp.to_string()
        } else {
            deb.clone()
        };
        if !ctx.check {
            let info = ctx.conn.exec(&format!(
                "dpkg-deb -f {l} Package Version | tr '\\n' ' '",
                l = q(&local)
            ))?;
            let mut it = info.stdout.split_whitespace();
            let (pk, ver) = (it.next().unwrap_or(""), it.next().unwrap_or(""));
            let have = ctx
                .conn
                .exec(&format!(
                    "dpkg-query -W -f='${{Version}}' {} 2>/dev/null",
                    q(pk)
                ))?
                .stdout;
            if have.trim() != ver || ver.is_empty() {
                let o = apt_get(ctx, &format!("install {}", q(&local)))?;
                if o.rc != 0 {
                    return Ok(apt_failed("install", &o, &stdout, &stderr));
                }
                stdout += &o.stdout;
                stderr += &o.stderr;
                changed = true;
                ran = true;
            }
        } else {
            changed = true;
        }
    }
    // --- package lists
    let status_of = |p: &str| -> Result<(bool, bool, String)> {
        // (installed, config-files only, version)
        let o = ctx.conn.exec(&format!(
            "dpkg-query -W -f='${{Status}}|${{Version}}' {} 2>/dev/null",
            q(p)
        ))?;
        let t = o.stdout.trim();
        let (s, v) = t.split_once('|').unwrap_or(("", ""));
        Ok((
            s.ends_with(" installed"),
            s.ends_with(" config-files"),
            v.to_string(),
        ))
    };
    let expand = |p: &str| -> Result<Vec<String>> {
        if p.contains('*') || p.contains('?') {
            let o = ctx.conn.exec(&format!(
                "dpkg-query -W -f='${{Package}}\\n' {} 2>/dev/null",
                q(p)
            ))?;
            let v: Vec<String> = o.stdout.lines().map(|s| s.to_string()).collect();
            if v.is_empty() {
                bail!("No package(s) matching '{p}' available");
            }
            Ok(v)
        } else {
            Ok(vec![p.to_string()])
        }
    };
    let mut to_install: Vec<String> = vec![];
    let mut to_remove: Vec<String> = vec![];
    if state == "build-dep" {
        let o = ctx.conn.exec(&format!(
            "apt-get -s build-dep {} 2>/dev/null | grep -c '^Inst '",
            names.iter().map(|n| q(n)).collect::<Vec<_>>().join(" ")
        ))?;
        if o.stdout.trim().parse::<i64>().unwrap_or(0) > 0 {
            changed = true;
            if !ctx.check {
                let o = apt_get(
                    ctx,
                    &format!(
                        "build-dep {}",
                        names.iter().map(|n| q(n)).collect::<Vec<_>>().join(" ")
                    ),
                )?;
                if o.rc != 0 {
                    return Ok(apt_failed("build-dep", &o, &stdout, &stderr));
                }
                stdout += &o.stdout;
                stderr += &o.stderr;
                ran = true;
            }
        }
    } else if state == "fixed" {
        changed = true;
        if !ctx.check {
            let o = apt_get(ctx, "install -f")?;
            if o.rc != 0 {
                return Ok(apt_failed("install -f", &o, &stdout, &stderr));
            }
            stdout += &o.stdout;
            stderr += &o.stderr;
            ran = true;
        }
    } else {
        for spec in names.iter().filter(|n| n.as_str() != "*") {
            match state.as_str() {
                "absent" | "removed" => {
                    for p in expand(spec)? {
                        let (inst, rc_only, _) = status_of(&p)?;
                        if inst || (purge && rc_only) {
                            to_remove.push(p);
                        }
                    }
                }
                _ => {
                    let (pkg, ver) = match spec.split_once('=') {
                        Some((n, v)) => (n.to_string(), Some(v.to_string())),
                        None => (spec.clone(), None),
                    };
                    for p in expand(&pkg)? {
                        let (inst, _, have) = status_of(&p)?;
                        if st(a, "only_upgrade").is_some() && bo(a, "only_upgrade", false) && !inst
                        {
                            // must still exist in the archive
                            if ctx
                                .conn
                                .exec(&format!("apt-cache show {} >/dev/null 2>&1", q(&p)))?
                                .rc
                                != 0
                            {
                                return Ok(fail(format!("No package matching '{p}' is available")));
                            }
                            continue;
                        }
                        if !inst
                            && ctx
                                .conn
                                .exec(&format!("apt-cache show {} >/dev/null 2>&1", q(&p)))?
                                .rc
                                != 0
                        {
                            return Ok(fail(format!("No package matching '{p}' is available")));
                        }
                        // a virtual package whose provider is installed needs no work
                        // (`apt-get -s install` has nothing to do)
                        let virtual_ok = !inst
                            && ver.is_none()
                            && ctx
                                .conn
                                .exec(&format!(
                                    "apt-cache policy {p} 2>/dev/null | grep -q 'Candidate: (none)' && \
                                     apt-get -s install {p} 2>/dev/null | grep -c '^Inst ' | grep -qx 0",
                                    p = q(&p)
                                ))?
                                .rc
                                == 0;
                        let ok_ver = match &ver {
                            Some(v) => inst && glob_match(v, &have),
                            None => inst || virtual_ok,
                        };
                        if let Some(v) = &ver
                            && !ok_ver
                        {
                            let m = ctx.conn.exec(&format!(
                                "apt-cache madison {} 2>/dev/null | awk '{{print $3}}'",
                                q(&p)
                            ))?;
                            if !m.stdout.lines().any(|c| glob_match(v, c.trim())) {
                                let mut r = fail(format!(
                                    "no available installation candidate for {p}={v}"
                                ));
                                r.insert("cache_updated".into(), cache_updated.into());
                                r.insert("cache_update_time".into(), mtime(ctx).into());
                                return Ok(r);
                            }
                        }
                        let item = match &ver {
                            Some(v) => format!("{p}={v}"),
                            None => p.clone(),
                        };
                        if state == "latest" && inst && ver.is_none() {
                            let sim = ctx.conn.exec(&format!(
                                "apt-get -s install {} 2>/dev/null | grep -c '^Inst '",
                                q(&p)
                            ))?;
                            if sim.stdout.trim().parse::<i64>().unwrap_or(0) > 0 {
                                to_install.push(item);
                            }
                        } else if !ok_ver {
                            to_install.push(item);
                        }
                    }
                }
            }
        }
        if !to_install.is_empty() {
            changed = true;
            let quoted = to_install
                .iter()
                .map(|n| format!("'{}'", n))
                .collect::<Vec<_>>()
                .join(" ");
            let args = format!(
                "{}{}install {}",
                if bo(a, "only_upgrade", false) {
                    "--only-upgrade "
                } else {
                    ""
                },
                if ctx.check { "--simulate " } else { "" },
                quoted
            );
            let o = apt_get(ctx, &args)?;
            if o.rc != 0 {
                return Ok(apt_failed(&format!("apt-get {args}"), &o, &stdout, &stderr));
            }
            stdout += &o.stdout;
            stderr += &o.stderr;
            ran = true;
        }
        if !to_remove.is_empty() {
            changed = true;
            let quoted = to_remove
                .iter()
                .map(|n| format!("'{}'", n))
                .collect::<Vec<_>>()
                .join(" ");
            let args = format!(
                "{}{}{} {}",
                if ctx.check { "--simulate " } else { "" },
                if purge { "purge" } else { "remove" },
                if bo(a, "autoremove", false) {
                    " --auto-remove"
                } else {
                    ""
                },
                quoted
            );
            let o = apt_get(ctx, &args)?;
            if o.rc != 0 {
                let mut r = fail(format!(
                    "'apt-get remove {}' failed: {}",
                    quoted,
                    o.stderr.trim()
                ));
                r.insert("rc".into(), o.rc.into());
                r.insert("stdout".into(), o.stdout.clone().into());
                r.insert("stdout_lines".into(), lines(&o.stdout));
                r.insert("stderr".into(), o.stderr.clone().into());
                r.insert("stderr_lines".into(), lines(&o.stderr));
                return Ok(r);
            }
            stdout += &o.stdout;
            stderr += &o.stderr;
            ran = true;
        } else if bo(a, "autoremove", false) && state == "absent" && !names.is_empty() {
            let n = ctx
                .conn
                .exec("apt-get -s autoremove 2>/dev/null | grep -c '^Remv '")?
                .stdout
                .trim()
                .parse::<i64>()
                .unwrap_or(0);
            if n > 0 {
                changed = true;
                if !ctx.check {
                    let o = apt_get(ctx, "autoremove")?;
                    if o.rc != 0 {
                        return Ok(apt_failed("autoremove", &o, &stdout, &stderr));
                    }
                    stdout += &o.stdout;
                    stderr += &o.stderr;
                    ran = true;
                }
            }
        }
    }
    // with nothing to install/upgrade, a refreshed cache is the change (apt.py: changed=updated_cache)
    if names.is_empty()
        && st(a, "upgrade").is_none_or(|u| u == "no")
        && !a.contains_key("deb")
        && !bo(a, "autoremove", false)
        && !bo(a, "autoclean", false)
    {
        changed = cache_updated;
    }
    out.insert("changed".into(), changed.into());
    // Ansible reports the cache keys on every present/latest/update call, not on plain removals
    let installing = !names.is_empty()
        && !matches!(state.as_str(), "absent" | "removed" | "build-dep" | "fixed");
    if want_cache || installing || st(a, "upgrade").is_some_and(|u| u != "no") {
        out.insert("cache_updated".into(), cache_updated.into());
        out.insert("cache_update_time".into(), mtime(ctx).into());
    }
    if ran {
        out.insert("stdout".into(), stdout.clone().into());
        out.insert("stdout_lines".into(), lines(&stdout));
        out.insert("stderr".into(), stderr.clone().into());
        out.insert("stderr_lines".into(), lines(&stderr));
    }
    Ok(out)
}

/// shell-style `*`/`?` match (apt version globs like `1.2*`).
fn glob_match(pat: &str, s: &str) -> bool {
    fn m(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => m(&p[1..], s) || (!s.is_empty() && m(p, &s[1..])),
            (Some(b'?'), Some(_)) => m(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a == b => m(&p[1..], &s[1..]),
            _ => false,
        }
    }
    m(pat.as_bytes(), s.as_bytes())
}

/// community.general.homebrew_services: manage Homebrew services via
/// `brew services info/start/stop/restart`.
pub(super) fn homebrew_services(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = match st_any(a, &["name", "formula"]) {
        Some(n) => n,
        None => return Ok(fail("missing required arguments: name")),
    };
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    if !matches!(state.as_str(), "present" | "absent" | "restarted") {
        return Ok(fail(format!(
            "value of state must be one of: absent, present, restarted, got: {state}"
        )));
    }
    if !name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '/' | '+' | '-' | ':' | '@'))
    {
        return Ok(fail(format!("Invalid package name: {name}")));
    }
    let path = st(a, "path").unwrap_or_else(|| {
        "/usr/local/bin:/opt/homebrew/bin:/home/linuxbrew/.linuxbrew/bin".into()
    });
    if !path.chars().all(|c| {
        c.is_alphanumeric() || c.is_whitespace() || matches!(c, '_' | ':' | '/' | '.' | '-')
    }) {
        return Ok(fail(format!("Invalid path: {path}")));
    }
    // get_bin_path("brew", required=True, opt_dirs=path.split(":")): PATH plus
    // the configured path directories.
    let find = format!(
        "for d in {} :; do if [ -n \"$d\" ] && [ -x \"$d/brew\" ]; then printf '%s\\n' \"$d/brew\"; exit 0; fi; done; for d in $(printf '%s' \"$PATH\" | tr ':' ' '); do if [ -x \"$d/brew\" ]; then printf '%s\\n' \"$d/brew\"; exit 0; fi; done; printf 'PATH=%s\\n' \"$PATH\"; exit 1",
        path.split(':')
            .map(|p| format!("'{}'", p.replace('\'', "'\\''")))
            .collect::<Vec<_>>()
            .join(" ")
    );
    let fo = ctx.conn.exec(&find)?;
    if fo.rc != 0 {
        let env_path = fo
            .stdout
            .trim()
            .strip_prefix("PATH=")
            .unwrap_or("")
            .to_string();
        return Ok(fail(format!(
            "Failed to find required executable \"brew\" in paths: {env_path}"
        )));
    }
    let brew = fo.stdout.trim().to_string();
    let brew_cmd = |args: &str| format!("{} {}", q(&brew), args);
    let info_cmd = brew_cmd(&format!("services info {} --json", q(&name)));
    let query = || -> Result<std::result::Result<(bool, Value), Res>> {
        let o = ctx.conn.exec(&info_cmd)?;
        if o.rc != 0 {
            let msg = if !o.stderr.trim().is_empty() {
                o.stderr.trim().to_string()
            } else {
                format!("Unknown failure with exit code {}", o.rc)
            };
            return Ok(Err(fail(msg)));
        }
        let data: Value = match serde_json::from_str(&o.stdout) {
            Ok(v) => v,
            Err(_) => {
                return Ok(Err(fail(format!(
                    "Failed to parse JSON output:\n{}",
                    o.stdout
                ))));
            }
        };
        let first = data
            .as_array()
            .and_then(|a| a.first())
            .cloned()
            .unwrap_or(Value::Null);
        let running = first.get("status").and_then(|v| v.as_str()) == Some("started");
        let pid = first.get("pid").cloned().unwrap_or(Value::from(0));
        Ok(Ok((running, pid)))
    };
    let exit_state = |mut r: Res, running: bool, pid: Value, msg: String| {
        r.insert("msg".into(), msg.into());
        r.insert("pid".into(), pid);
        r.insert("running".into(), running.into());
        Ok(r)
    };
    let (running, pid) = match query()? {
        Ok(v) => v,
        Err(r) => return Ok(r),
    };
    match state.as_str() {
        "present" => {
            if running {
                return exit_state(res(false), running, pid, "Service already running".into());
            }
            if ctx.check {
                return exit_state(res(true), running, pid, "Service would be started".into());
            }
            let o = ctx
                .conn
                .exec(&brew_cmd(&format!("services start {}", q(&name))))?;
            if o.rc != 0 {
                let msg = if !o.stderr.trim().is_empty() {
                    o.stderr.trim().to_string()
                } else {
                    format!("Unknown failure with exit code {}", o.rc)
                };
                return Ok(fail(msg));
            }
            let (running, pid) = match query()? {
                Ok(v) => v,
                Err(r) => return Ok(r),
            };
            let msg = format!(
                "Running: {}, Changed: True, PID: {}",
                if running { "True" } else { "False" },
                pid
            );
            exit_state(res(true), running, pid, msg)
        }
        "absent" => {
            if !running {
                return exit_state(res(false), running, pid, "Service already stopped".into());
            }
            if ctx.check {
                return exit_state(res(true), running, pid, "Service would be stopped".into());
            }
            let o = ctx
                .conn
                .exec(&brew_cmd(&format!("services stop {}", q(&name))))?;
            if o.rc != 0 {
                let msg = if !o.stderr.trim().is_empty() {
                    o.stderr.trim().to_string()
                } else {
                    format!("Unknown failure with exit code {}", o.rc)
                };
                return Ok(fail(msg));
            }
            let (running, pid) = match query()? {
                Ok(v) => v,
                Err(r) => return Ok(r),
            };
            let msg = format!(
                "Running: {}, Changed: True, PID: {}",
                if running { "True" } else { "False" },
                pid
            );
            exit_state(res(true), running, pid, msg)
        }
        _ => {
            if ctx.check {
                return exit_state(res(true), running, pid, "Service would be restarted".into());
            }
            let o = ctx
                .conn
                .exec(&brew_cmd(&format!("services restart {}", q(&name))))?;
            if o.rc != 0 {
                let msg = if !o.stderr.trim().is_empty() {
                    o.stderr.trim().to_string()
                } else {
                    format!("Unknown failure with exit code {}", o.rc)
                };
                return Ok(fail(msg));
            }
            let (running, pid) = match query()? {
                Ok(v) => v,
                Err(r) => return Ok(r),
            };
            let msg = format!(
                "Running: {}, Changed: True, PID: {}",
                if running { "True" } else { "False" },
                pid
            );
            exit_state(res(true), running, pid, msg)
        }
    }
}
