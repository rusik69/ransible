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
    let boot_cmd = st(a, "boot_time_command").unwrap_or_else(|| {
        "cat /proc/sys/kernel/random/boot_id 2>/dev/null || sysctl -n kern.boottime".into()
    });
    let _ = a.get("connect_timeout");
    let boot = || run_sh(ctx, &boot_cmd).map(|o| o.stdout.trim().to_string());
    let before = boot()?;
    let msg = st(a, "msg").unwrap_or_else(|| "Reboot initiated by ransible".into());
    let paths = {
        let l = list(a, "search_paths");
        if l.is_empty() {
            "/sbin:/bin:/usr/sbin:/usr/bin:/usr/local/sbin".to_string()
        } else {
            l.join(":")
        }
    };
    let cmd = st(a, "reboot_command")
        .unwrap_or_else(|| format!("PATH={paths}:$PATH shutdown -r now {}", q(&msg)));
    let t = a
        .get("pre_reboot_delay")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let _ = run_sh(
        ctx,
        &format!(
            "nohup sh -c 'sleep {} ; {}' >/dev/null 2>&1 &",
            t.max(1),
            cmd.replace('\'', "'\"'\"'")
        ),
    );
    let timeout = a
        .get("reboot_timeout")
        .and_then(|v| v.as_u64())
        .unwrap_or(600);
    let start = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_secs(t.max(1) + 3));
    loop {
        if let Ok(now) = boot()
            && !now.is_empty()
            && now != before
        {
            let delay = a
                .get("post_reboot_delay")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            std::thread::sleep(std::time::Duration::from_secs(delay));
            if let Some(tc) = st(a, "test_command")
                && run_sh(ctx, &tc).map(|o| o.rc != 0).unwrap_or(true)
            {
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
