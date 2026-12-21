//! Built-in modules: system.
#![allow(unused_imports)]
use super::*;

// ---------- sysctl ----------

pub(super) fn sysctl(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    let file = st(a, "sysctl_file").unwrap_or_else(|| "/etc/sysctl.conf".into());
    let absent = st(a, "state").as_deref() == Some("absent");
    let value = st(a, "value").unwrap_or_default();
    let old = read_text(ctx, &file, true)?;
    let mut ls: Vec<String> = old
        .clone()
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect();
    let idx = ls.iter().position(|l| {
        let t = l.trim_start();
        !t.starts_with('#')
            && t.split('=')
                .next()
                .map(|k| k.trim() == name)
                .unwrap_or(false)
    });
    match (idx, absent) {
        (Some(i), true) => {
            ls.remove(i);
        }
        (Some(i), false) => ls[i] = format!("{name}={value}"),
        (None, false) => ls.push(format!("{name}={value}")),
        // absent on a key that is not in the file is a no-op: real ansible reports
        // `changed: false` and does not create the file (sysctl.py: the absent-with-
        // no-entry branch sets changed=False and never sets write_file)
        (None, true) => {
            return Ok(res(false));
        }
    }
    let new = if ls.is_empty() {
        String::new()
    } else {
        ls.join("\n") + "\n"
    };
    let mut r = write_text(a, ctx, &file, old.as_deref(), &new, res(false))?;
    if !absent && !ctx.check && bo(a, "sysctl_set", false) {
        let cur = run_sh(ctx, &format!("sysctl -n {}", q(&name)))?
            .stdout
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if cur != value.split_whitespace().collect::<Vec<_>>().join(" ") {
            if let Some(f) = ok_or_fail(
                run_sh(ctx, &format!("sysctl -w {}={}", q(&name), q(&value)))?,
                "sysctl -w",
            ) {
                return Ok(f);
            }
            r.insert("changed".into(), true.into());
        }
    } else if r.get("changed") == Some(&Value::Bool(true)) && bo(a, "reload", true) && !ctx.check {
        let _ = run_sh(ctx, &format!("sysctl -p {}", q(&file)))?;
    }
    Ok(r)
}

// ---------- known_hosts ----------

pub(super) fn known_hosts(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing name"))?;
    let path = st(a, "path").unwrap_or_else(|| "~/.ssh/known_hosts".into());
    let path = if let Some(rest) = path.strip_prefix("~/") {
        let h = run_sh(ctx, "echo $HOME")?.stdout.trim().to_string();
        format!("{h}/{rest}")
    } else {
        path
    };
    let old = read_text(ctx, &path, true)?;
    let mut ls: Vec<String> = old
        .clone()
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect();
    let present = |l: &String| {
        l.split_whitespace()
            .next()
            .map(|h| h.split(',').any(|x| x == name))
            .unwrap_or(false)
    };
    if st(a, "state").as_deref() == Some("absent") {
        ls.retain(|l| !present(l));
    } else {
        let key = st(a, "key").ok_or_else(|| anyhow!("missing key"))?;
        // Real known_hosts validates the supplied key line against the host via
        // `ssh-keygen -F <name> -f <tempfile>` before editing.
        if name.contains(',') {
            return Ok(fail(
                "Comma separated list of names is not supported. Please pass a single name to lookup in the known_hosts file.",
            ));
        }
        let tmp = format!("/tmp/ransible-kh-check.{}", std::process::id());
        ctx.conn.put(&tmp, format!("{key}\n").as_bytes(), None)?;
        let chk = run_sh(
            ctx,
            &format!("ssh-keygen -F {} -f {} 2>/dev/null", q(&name), q(&tmp)),
        )?;
        let _ = run_sh(ctx, &format!("rm -f {}", q(&tmp)));
        if chk.stdout.trim().is_empty() {
            let mut r = fail("Host parameter does not match hashed host field in supplied key");
            r.insert("rc".into(), chk.rc.into());
            return Ok(r);
        }
        let want = key.trim().to_string();
        let want = if bo(a, "hash_host", false) {
            // hash the host name with ssh-keygen (-H on a scratch file)
            let tmp = format!("/tmp/ransible-kh.{}", std::process::id());
            ctx.conn.put(&tmp, format!("{want}\n").as_bytes(), None)?;
            let _ = run_sh(
                ctx,
                &format!("ssh-keygen -H -f {t} >/dev/null 2>&1", t = q(&tmp)),
            );
            let hashed = run_sh(ctx, &format!("cat {}", q(&tmp)))?
                .stdout
                .trim()
                .to_string();
            let _ = run_sh(ctx, &format!("rm -f {t} {t}.old", t = q(&tmp)));
            if hashed.starts_with('|') {
                hashed
            } else {
                want
            }
        } else {
            want
        };
        // an existing (possibly hashed) entry for the host is replaced
        let existing = if bo(a, "hash_host", false) {
            let r = run_sh(
                ctx,
                &format!(
                    "ssh-keygen -F {} -f {} 2>/dev/null | grep -v '^#' | head -1",
                    q(&name),
                    q(&path)
                ),
            )?;
            let l = r.stdout.trim().to_string();
            ls.iter().position(|x| {
                !l.is_empty()
                    && x.split_whitespace().skip(1).collect::<Vec<_>>()
                        == l.split_whitespace().skip(1).collect::<Vec<_>>()
            })
        } else {
            ls.iter().position(present)
        };
        match existing {
            Some(i) if bo(a, "hash_host", false) => {
                let same_key = ls[i].split_whitespace().skip(1).collect::<Vec<_>>()
                    == want.split_whitespace().skip(1).collect::<Vec<_>>();
                if !same_key {
                    ls[i] = want;
                }
            }
            Some(i) => ls[i] = want,
            None => ls.push(want),
        }
    }
    let new = if ls.is_empty() {
        String::new()
    } else {
        ls.join("\n") + "\n"
    };
    // known_hosts always carries a `diff` dict, check/diff mode or not
    // (known_hosts.py compute_diff): before = current file (or /dev/null header
    // when missing), after = the resulting content.
    let mut r = res(false);
    // real known_hosts returns `copy.copy(module.params)` merged with the module
    // result ("TODO: deprecate returning everything that was passed in"), so the
    // supplied params are echoed back under their option names — with the
    // documented defaults filled in (path=~/.ssh/known_hosts, hash_host=false)
    if let Some(v) = a.get("name") {
        r.insert("name".into(), v.clone());
    }
    if let Some(v) = a.get("key") {
        r.insert("key".into(), v.clone());
    }
    let path_echo = st(a, "path").unwrap_or_else(|| "~/.ssh/known_hosts".into());
    r.insert("path".into(), path_echo.into());
    let hash_echo = a.get("hash_host").cloned().unwrap_or(Value::Bool(false));
    r.insert("hash_host".into(), hash_echo);
    r.insert(
        "diff".into(),
        json!({
            "before_header": if old.is_some() { path.as_str() } else { "/dev/null" },
            "after_header": path,
            "before": old.as_deref().unwrap_or(""),
            "after": new,
        }),
    );
    if !ctx.check {
        let _ = run_sh(ctx, &format!("mkdir -p {}", q(&dir_of(&path))));
    }
    write_text(a, ctx, &path, old.as_deref(), &new, r)
}

// ---------- reboot ----------

pub(super) fn reboot(a: &Args, ctx: &Ctx) -> Result<Res> {
    if ctx.check {
        let mut r = res(true);
        r.insert("elapsed".into(), 0.into());
        r.insert("rebooted".into(), true.into());
        return Ok(r);
    }
    let uname = ctx.conn.exec("uname -s")?.stdout.trim().to_string();
    let alpine = ctx.conn.exec("test -f /etc/alpine-release")?.rc == 0;
    let darwin = uname == "Darwin";
    let freebsd = uname == "FreeBSD";
    let boot_cmd = st(a, "boot_time_command").unwrap_or_else(|| {
        if freebsd || uname == "OpenBSD" || uname == "NetBSD" {
            "/sbin/sysctl kern.boottime".into()
        } else if darwin {
            "who -b".into()
        } else {
            "cat /proc/sys/kernel/random/boot_id".into()
        }
    });
    let _ = a.get("connect_timeout");
    let boot = || run_sh(ctx, &boot_cmd).map(|o| o.stdout.trim().to_string());
    let before = boot()?;
    let msg = st(a, "msg").unwrap_or_else(|| "Reboot initiated by Ansible".into());
    let t = a
        .get("pre_reboot_delay")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0) as u64;
    let paths: Vec<String> = {
        let l = list(a, "search_paths");
        if l.is_empty() {
            ["/sbin", "/bin", "/usr/sbin", "/usr/bin", "/usr/local/sbin"]
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else {
            l
        }
    };
    let cmd = if let Some(rcmd) = st(a, "reboot_command") {
        rcmd
    } else {
        let (bin, template) = if alpine {
            ("reboot", "")
        } else if freebsd {
            ("shutdown", "-r +{delay_sec}s \"{message}\"")
        } else if darwin {
            ("shutdown", "-r +{delay_min} \"{message}\"")
        } else {
            ("shutdown", "-r {delay_min} \"{message}\"")
        };
        let mut found = None;
        for dir in &paths {
            let cand = format!("{}/{}", dir.trim_end_matches('/'), bin);
            if ctx.conn.exec(&format!("test -e {}", q(&cand)))?.rc == 0 {
                found = Some(cand);
                break;
            }
        }
        let p = match found {
            Some(p) => p,
            None => {
                return Ok(fail(format!(
                    "Failed to find required executable \"{bin}\" in paths: {}",
                    paths.join(":")
                )));
            }
        };
        let delay_sec = t;
        let delay_min = delay_sec / 60;
        let args = template
            .replace("{delay_sec}", &delay_sec.to_string())
            .replace("{delay_min}", &delay_min.to_string())
            .replace("{message}", &msg.replace('"', "\\\""));
        format!("{p} {args}").trim_end().to_string()
    };
    let launch = if st(a, "reboot_command").is_some() {
        // real reboot_command supplies its own binary+args; pre/post delays are ignored
        format!("nohup sh -c {} >/dev/null 2>&1 &", q(&cmd))
    } else {
        format!("nohup sh -c {} >/dev/null 2>&1 &", q(&cmd))
    };
    let _ = run_sh(ctx, &launch);
    let timeout = a
        .get("reboot_timeout")
        .and_then(|v| v.as_u64())
        .unwrap_or(600);
    let start = std::time::Instant::now();
    // allow the shutdown command to run and the connection to drop
    std::thread::sleep(std::time::Duration::from_secs(3));
    loop {
        if let Ok(now) = boot()
            && !now.is_empty()
            && now != before
        {
            let delay = a
                .get("post_reboot_delay")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            if delay > 0 {
                std::thread::sleep(std::time::Duration::from_secs(delay));
            }
            let tc = st(a, "test_command").unwrap_or_else(|| "whoami".into());
            if run_sh(ctx, &tc).map(|o| o.rc != 0).unwrap_or(true) {
                std::thread::sleep(std::time::Duration::from_secs(5));
                continue;
            }
            let mut r = res(true);
            r.insert("rebooted".into(), true.into());
            r.insert("elapsed".into(), (start.elapsed().as_secs() as i64).into());
            return Ok(r);
        }
        if start.elapsed().as_secs() > timeout {
            return Ok(fail(format!(
                "Timed out waiting for last boot time check (timeout={timeout})"
            )));
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

// ---------- community.general.shutdown (action plugin semantics) ----------

pub(super) fn shutdown(a: &Args, ctx: &Ctx) -> Result<Res> {
    let raw_delay = a.get("delay").and_then(|v| v.as_i64()).unwrap_or(0);
    let delay_sec = raw_delay.max(0);
    let delay_min = delay_sec / 60;
    let msg = st(a, "msg").unwrap_or_else(|| "Shut down initiated by Ansible".into());
    let paths = {
        let l = list(a, "search_paths");
        if l.is_empty() {
            vec![
                "/sbin".to_string(),
                "/usr/sbin".to_string(),
                "/usr/local/sbin".to_string(),
            ]
        } else {
            l
        }
    };
    let uname = ctx.conn.exec("uname -s")?.stdout.trim().to_string();
    let alpine = ctx.conn.exec("test -f /etc/alpine-release")?.rc == 0;
    let bsd = uname.contains("BSD");
    let (bin, template) = if alpine {
        ("poweroff", "")
    } else if uname == "FreeBSD" {
        ("shutdown", "-p +{delay_sec}s \"{message}\"")
    } else if uname == "OpenBSD" || uname == "NetBSD" {
        ("shutdown", "-h +{delay_min} \"{message}\"")
    } else {
        ("shutdown", "-h {delay_min} \"{message}\"")
    };
    if ctx.conn.local && !ctx.check {
        let mut r = fail(
            "Running community.general.shutdown with local connection would shutdown the control node.",
        );
        r.insert("changed".into(), false.into());
        r.insert("elapsed".into(), 0.into());
        r.insert("shutdown".into(), false.into());
        return Ok(r);
    }
    let mut found = None;
    for dir in &paths {
        let cand = format!("{}/{}", dir.trim_end_matches('/'), bin);
        if ctx.conn.exec(&format!("test -e {}", q(&cand)))?.rc == 0 {
            found = Some(cand);
            break;
        }
    }
    let cmd = match found {
        Some(p) => format!(
            "{p} {}",
            template
                .replace("{delay_sec}", &delay_sec.to_string())
                .replace("{delay_min}", &delay_min.to_string())
                .replace("{message}", &msg.replace('"', "\\\""))
        ),
        None => {
            let mut sysctl = None;
            for dir in ["/bin", "/usr/bin"] {
                let cand = format!("{}/systemctl", dir);
                if ctx.conn.exec(&format!("test -e {}", q(&cand)))?.rc == 0 {
                    sysctl = Some(cand);
                    break;
                }
            }
            match sysctl {
                Some(p) => format!("{p} poweroff"),
                None => {
                    return Ok(fail(format!(
                        "Could not find command \"{bin}\" in search paths: {:?} or systemctl command in search paths: [\"/bin\", \"/usr/bin\"], unable to shutdown.",
                        paths
                    )));
                }
            }
        }
    };
    if ctx.check {
        let mut r = res(true);
        r.insert("shutdown".into(), true.into());
        r.insert("shutdown_command".into(), cmd.into());
        return Ok(r);
    }
    let _ = ctx
        .conn
        .exec(&format!("nohup sh -c {} >/dev/null 2>&1 &", q(&cmd)));
    let _ = bsd;
    let mut r = res(true);
    r.insert("shutdown".into(), true.into());
    r.insert("shutdown_command".into(), cmd.into());
    Ok(r)
}

// ---------- community.general.launchd ----------

fn launchd_fail(msg: impl Into<String>) -> Res {
    let mut f = crate::modules::fail(msg.into());
    f.insert("changed".into(), false.into());
    f
}

fn launchd_state(ctx: &Ctx, lc: &str, service: &str) -> Result<(String, String, Option<String>)> {
    let o = run_sh(ctx, &format!("{} list", q(lc)))?;
    if o.rc != 0 {
        return Ok((
            "__FAIL__".into(),
            format!("Failed to get status of {lc}"),
            None,
        ));
    }
    let mut state = "unloaded".to_string();
    let mut pid = "-".to_string();
    let mut status_code: Option<String> = None;
    for line in o.stdout.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 3 {
            continue;
        }
        let (lp, le, label) = (parts[0], parts[1], parts[2..].join("\t"));
        if label.trim() == service {
            pid = lp.to_string();
            let code = le.trim().to_string();
            status_code = Some(code.clone());
            if !matches!(code.as_str(), "0" | "-2" | "-3" | "-9" | "-15") {
                state = "unknown".into();
            } else if lp != "-" {
                state = "started".into();
            } else {
                state = "stopped".into();
            }
            break;
        }
    }
    Ok((state, pid, status_code))
}

fn launchd_plist_get(ctx: &Ctx, file: &str, key: &str) -> Result<Option<bool>> {
    let o = run_sh(
        ctx,
        &format!(
            "plutil -extract {} raw -o - {} 2>/dev/null",
            q(key),
            q(file)
        ),
    )?;
    if o.rc != 0 {
        return Ok(None);
    }
    let v = o.stdout.trim().to_lowercase();
    Ok(Some(!matches!(v.as_str(), "" | "false" | "0" | "no")))
}

fn launchd_plist_set(ctx: &Ctx, file: &str, key: &str, value: bool, existed: bool) -> Result<bool> {
    let verb = if existed { "-replace" } else { "-insert" };
    let o = run_sh(
        ctx,
        &format!(
            "plutil {verb} {} -bool {} {} 2>&1",
            q(key),
            if value { "YES" } else { "NO" },
            q(file)
        ),
    )?;
    Ok(o.rc == 0)
}

/// community.general.launchd native implementation (macOS launchctl + plutil).
pub(crate) fn launchd(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = match crate::modules::st_any(a, &["name"]) {
        Some(n) => n,
        None => {
            return Ok(launchd_fail(
                "missing required arguments: name; one of the following is required: state, enabled",
            ));
        }
    };
    let state_opt = st(a, "state");
    let enabled = a.get("enabled").and_then(crate::playbook::loose_bool);
    let force_stop = bo(a, "force_stop", false);
    if state_opt.is_none() && enabled.is_none() {
        return Ok(launchd_fail(
            "one of the following is required: state, enabled",
        ));
    }
    if let Some(st) = &state_opt
        && !matches!(
            st.as_str(),
            "reloaded" | "restarted" | "started" | "stopped" | "unloaded"
        )
    {
        return Ok(launchd_fail(format!(
            "value of state must be one of: reloaded, restarted, started, stopped, unloaded, got: {st}"
        )));
    }
    let lc = run_sh(ctx, "command -v launchctl 2>/dev/null")?
        .stdout
        .trim()
        .to_string();
    if lc.is_empty() {
        let path = run_sh(ctx, "printf '%s' \"$PATH\"")?.stdout;
        return Ok(launchd_fail(format!(
            "Failed to find required executable \"launchctl\" in paths: {path}"
        )));
    }
    let filename = st(a, "plist").unwrap_or_else(|| format!("{name}.plist"));
    let home = run_sh(ctx, "printf '%s' \"$HOME\"")?
        .stdout
        .trim()
        .to_string();
    let search = format!(
        "for d in {} /Library/LaunchAgents /Library/LaunchDaemons /System/Library/LaunchAgents /System/Library/LaunchDaemons; do if [ -f \"$d/{f}\" ]; then printf '%s\\n' \"$d/{f}\"; exit 0; fi; done; exit 1",
        q(&format!("{home}/Library/LaunchAgents")),
        f = filename.replace('"', "\\\"")
    );
    let fo = run_sh(ctx, &search)?;
    let plist_file = fo.stdout.trim().to_string();
    let (prev_state, prev_pid, _prev_code) = launchd_state(ctx, &lc, &name)?;
    if prev_state == "__FAIL__" {
        return Ok(launchd_fail(prev_pid));
    }
    if plist_file.is_empty() {
        let suffix = if prev_state == "unloaded" && prev_pid == "-" {
            " and it was not found among active services"
        } else {
            ""
        };
        return Ok(launchd_fail(format!(
            "Unable to find the plist file {filename} for service {name}{suffix}"
        )));
    }
    // Validate/read the plist first (like plistlib.load).
    let check_read = run_sh(
        ctx,
        &format!(
            "plutil -convert json -o - {} >/dev/null 2>&1",
            q(&plist_file)
        ),
    )?;
    if check_read.rc != 0 {
        let err = run_sh(
            ctx,
            &format!("plutil -convert json -o - {} 2>&1", q(&plist_file)),
        )?
        .stderr
        .trim()
        .to_string();
        return Ok(launchd_fail(format!(
            "Failed to read plist file {plist_file} due to {err}"
        )));
    }
    let mut changed = false;
    let mut wrote = false;
    if enabled.is_some() || force_stop {
        let has_runatload = launchd_plist_get(ctx, &plist_file, "RunAtLoad")?.is_some();
        let has_keepalive = launchd_plist_get(ctx, &plist_file, "KeepAlive")?.is_some();
        let mut write_keys: Vec<(&str, bool, bool)> = vec![];
        if let Some(en) = enabled {
            let cur = launchd_plist_get(ctx, &plist_file, "RunAtLoad")?.unwrap_or(false);
            if en != cur {
                if !ctx.check {
                    if !launchd_plist_set(ctx, &plist_file, "RunAtLoad", en, has_runatload)? {
                        return Ok(launchd_fail(format!(
                            "Failed to write to plist file  {plist_file} due to plutil failure"
                        )));
                    }
                    wrote = true;
                    changed = true;
                }
                write_keys.push(("RunAtLoad", en, has_runatload));
            }
        }
        if force_stop {
            let cur = launchd_plist_get(ctx, &plist_file, "KeepAlive")?.unwrap_or(false);
            if cur {
                if !ctx.check {
                    if !launchd_plist_set(ctx, &plist_file, "KeepAlive", false, has_keepalive)? {
                        return Ok(launchd_fail(format!(
                            "Failed to write to plist file  {plist_file} due to plutil failure"
                        )));
                    }
                    wrote = true;
                    changed = true;
                }
                write_keys.push(("KeepAlive", false, has_keepalive));
            }
        }
        let _ = write_keys;
    }
    let _ = wrote;
    let mut cur_state = prev_state.clone();
    let mut cur_pid = prev_pid.clone();
    let mut cur_code: Option<String> = Some("0".into());
    let mut err = String::new();
    let do_lc = |command: &str, arg: &str, err: &mut String| -> Result<bool> {
        let o = run_sh(ctx, &format!("{} {} {}", q(&lc), command, q(arg)))?;
        if o.rc != 0 {
            *err = o.stderr.trim().to_string();
            return Ok(false);
        }
        Ok(true)
    };
    let need_reload = |st: &str| -> bool { matches!(st, "stopped" | "loaded" | "unknown") };
    if let (Some(action), false) = (state_opt.clone(), ctx.check) {
        let mut ok = true;
        let reload = |err: &mut String| -> Result<bool> {
            let mut k = do_lc("unload", &plist_file, err)?;
            if k {
                k = do_lc("load", &plist_file, err)?;
            }
            Ok(k)
        };
        match action.as_str() {
            "started" => {
                if need_reload(&cur_state)
                    || (cur_state == "started" && changed)
                    || cur_state == "unloaded"
                {
                    if cur_state != "unloaded" {
                        ok = reload(&mut err)?;
                    } else {
                        ok = do_lc("load", &plist_file, &mut err)?;
                    }
                } else if cur_state != "started" {
                    ok = reload(&mut err)?;
                }
                if ok {
                    ok = do_lc("start", &name, &mut err)?;
                }
            }
            "stopped" => {
                if cur_state == "stopped" {
                    if changed {
                        ok = reload(&mut err)?;
                        if ok {
                            ok = do_lc("stop", &name, &mut err)?;
                        }
                    }
                } else if matches!(cur_state.as_str(), "started" | "loaded") {
                    if changed {
                        ok = reload(&mut err)?;
                    }
                    if ok {
                        ok = do_lc("stop", &name, &mut err)?;
                    }
                } else if cur_state == "unknown" {
                    ok = reload(&mut err)?;
                    if ok {
                        ok = do_lc("stop", &name, &mut err)?;
                    }
                }
            }
            "reloaded" => {
                if cur_state == "unloaded" {
                    ok = do_lc("load", &plist_file, &mut err)?;
                } else {
                    ok = reload(&mut err)?;
                }
            }
            "restarted" => {
                if cur_state == "unloaded" {
                    ok = do_lc("load", &plist_file, &mut err)?;
                } else {
                    ok = reload(&mut err)?;
                }
                if ok {
                    ok = do_lc("start", &name, &mut err)?;
                }
            }
            "unloaded" => {
                ok = do_lc("unload", &plist_file, &mut err)?;
            }
            _ => {}
        }
        if !ok {
            let cmdword = match action.as_str() {
                "started" => "start",
                "stopped" => "stop",
                _ => "load",
            };
            return Ok(launchd_fail(format!(
                "Unable to {cmdword} '{name}' ({plist_file}): '{err}'"
            )));
        }
        let (s, p, c) = launchd_state(ctx, &lc, &name)?;
        if s == "__FAIL__" {
            return Ok(launchd_fail(p));
        }
        cur_state = s;
        cur_pid = p;
        cur_code = c;
    }
    let action = state_opt.as_deref();
    let cur_for_changed = cur_state.clone();
    let changed_by_action = matches!(action, Some("restarted" | "reloaded"))
        || cur_state != prev_state
        || cur_pid != prev_pid
        || (ctx.check && action.is_some_and(|a| cur_for_changed != a));
    if changed_by_action {
        changed = true;
    }
    let mut r = res(changed);
    r.insert("name".into(), name.into());
    r.insert(
        "status".into(),
        json!({
            "previous_state": prev_state,
            "previous_pid": prev_pid,
            "current_state": cur_state,
            "current_pid": cur_pid,
            "status_code": cur_code,
            "error": err,
        }),
    );
    Ok(r)
}
