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

pub(super) fn apt_repository(a: &Args, ctx: &Ctx) -> Result<Res> {
    let repo = st(a, "repo").ok_or_else(|| anyhow!("missing repo"))?;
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
            if !ctx.check {
                let args = format!(
                    "{}install {}",
                    if bo(a, "only_upgrade", false) {
                        "--only-upgrade "
                    } else {
                        ""
                    },
                    to_install
                        .iter()
                        .map(|n| q(n))
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                let o = apt_get(ctx, &args)?;
                if o.rc != 0 {
                    return Ok(apt_failed(&format!("apt-get {args}"), &o, &stdout, &stderr));
                }
                stdout += &o.stdout;
                stderr += &o.stderr;
                ran = true;
            }
        }
        if !to_remove.is_empty() {
            changed = true;
            if !ctx.check {
                let args = format!(
                    "{}{} {}",
                    if purge { "purge" } else { "remove" },
                    if bo(a, "autoremove", false) {
                        " --auto-remove"
                    } else {
                        ""
                    },
                    to_remove.iter().map(|n| q(n)).collect::<Vec<_>>().join(" ")
                );
                let o = apt_get(ctx, &args)?;
                if o.rc != 0 {
                    return Ok(apt_failed(&format!("apt-get {args}"), &o, &stdout, &stderr));
                }
                stdout += &o.stdout;
                stderr += &o.stderr;
                ran = true;
            }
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
