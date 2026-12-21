//! Built-in modules: dnf / yum with Ansible's options, results and idempotence.
#![allow(unused_imports)]
use super::*;

fn rpm_bin(ctx: &Ctx) -> String {
    for b in ["dnf", "yum"] {
        if ctx
            .conn
            .exec(&format!("command -v {b} >/dev/null"))
            .map(|o| o.rc == 0)
            .unwrap_or(false)
        {
            return b.to_string();
        }
    }
    "dnf".into()
}

/// dnf's error text the way Ansible's dnf module reports a depsolve problem.
fn depsolve_msg(text: &str) -> String {
    let body: Vec<&str> = text
        .lines()
        .filter(|l| {
            !l.starts_with("Last metadata expiration check") && !l.starts_with("(try to add ")
        })
        .collect();
    let joined = body.join("\n");
    match joined.trim().strip_prefix("Error:") {
        Some(rest) => {
            // dnf's libdnf exception string starts at the newline after the CLI's
            // "Error: " prefix; strip only the separating space so the message
            // keeps real's "Depsolve Error occurred: \n Problem: ..." layout.
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            format!("Depsolve Error occurred: {rest}")
        }
        None => joined.trim().to_string(),
    }
}

/// `Installed:` / `Removed:` / `Upgraded:` ... sections of a dnf transaction as Ansible's `results`.
fn parse_results(out: &str) -> Vec<Value> {
    let mut res = vec![];
    let mut section: Option<&str> = None;
    for line in out.lines() {
        let t = line.trim_end();
        if t.ends_with(':') && !t.starts_with(' ') {
            section = match t {
                "Installed:"
                | "Installing:"
                | "Installing dependencies:"
                | "Installing weak dependencies:" => Some("Installed"),
                "Removed:" | "Removing:" | "Removing dependent packages:" => Some("Removed"),
                "Upgraded:" | "Upgrading:" | "Upgrading packages:" => Some("Upgraded"),
                "Downgraded:" | "Downgrading:" => Some("Downgraded"),
                "Reinstalled:" | "Reinstalling:" => Some("Reinstalled"),
                _ => None,
            };
            continue;
        }
        let t = t.trim();
        if t.is_empty() {
            continue;
        }
        if let Some(s) = section {
            let f: Vec<&str> = t.split_whitespace().collect();
            if f.len() >= 3 && f.len() <= 6 && f[1].contains('_')
                || (f.len() >= 4 && f[3].contains('@'))
            {
                // transaction table rows: name arch version repo size [unit]
                if f.len() >= 4 {
                    res.push(Value::String(format!("{s}: {}-{}.{}", f[0], f[2], f[1])));
                }
            } else if f.len() == 1 {
                res.push(Value::String(format!("{s}: {}", f[0])));
            } else if f.len() >= 3 && !f[0].contains(':') && f[0] != "Package" {
                // dnf4 table row may not include @repo column marker
                res.push(Value::String(format!("{s}: {}-{}.{}", f[0], f[2], f[1])));
            }
        }
    }
    res
}

pub(super) fn dnf(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = rpm_bin(ctx);
    // Ansible's dnf action plugin dispatches to ansible.builtin.dnf5 when the
    // host's pkg_mgr fact is dnf5 (Fedora's /usr/bin/dnf -> dnf5). dnf5's
    // failure results omit the `results` key and report depsolve problems as
    // `msg: Depsolve Error occurred` plus `failures`.
    let dnf5 = match st(a, "use_backend").as_deref() {
        Some("dnf5") => true,
        Some("dnf" | "dnf4" | "yum" | "yum4") => false,
        _ => ctx
            .conn
            .exec("readlink -f /usr/bin/dnf 2>/dev/null")
            .map(|o| o.stdout.trim() == "/usr/bin/dnf5")
            .unwrap_or(false),
    };
    let fail_shape = |mut f: Res, failures: Vec<Value>| -> Res {
        if dnf5 {
            if !failures.is_empty() {
                f.insert("failures".into(), Value::Array(failures));
            }
            f
        } else {
            if !failures.is_empty() {
                f.insert("failures".into(), Value::Array(failures));
            }
            f.insert("results".into(), Value::Array(vec![]));
            f
        }
    };
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let names = if a.contains_key("name") {
        list(a, "name")
    } else {
        list(a, "pkg")
    };
    let mut out = res(false);
    let mut base = format!("{bin} -y");
    if bo(a, "disable_gpg_check", false) {
        base += " --nogpgcheck";
    }
    for r in list(a, "disablerepo") {
        base += &format!(" --disablerepo={}", q(&r));
    }
    for r in list(a, "enablerepo") {
        base += &format!(" --enablerepo={}", q(&r));
    }
    for e in list(a, "exclude") {
        base += &format!(" --exclude={}", q(&e));
    }
    if !bo(a, "install_weak_deps", true) {
        base += " --setopt=install_weak_deps=False";
    }
    if let Some(r) = st(a, "releasever") {
        base += &format!(" --releasever={}", q(&r));
    }
    if bo(a, "nobest", false) || a.get("best").and_then(loose_bool) == Some(false) {
        base += " --nobest";
    } else if a.get("best").and_then(loose_bool) == Some(true) {
        base += " --best";
    }
    if bo(a, "allowerasing", false) {
        base += " --allowerasing";
    }
    if bo(a, "cacheonly", false) {
        base += " -C";
    }
    if let Some(c) = st(a, "conf_file") {
        base += &format!(" -c {}", q(&c));
    }
    for e in list(a, "disable_excludes") {
        base += &format!(" --disableexcludes={}", q(&e));
    }
    for e in list(a, "disable_plugin") {
        base += &format!(" --disableplugin={}", q(&e));
    }
    for e in list(a, "enable_plugin") {
        base += &format!(" --enableplugin={}", q(&e));
    }
    if let Some(d) = st(a, "download_dir") {
        base += &format!(" --downloaddir={}", q(&d));
    }
    if let Some(t) = st(a, "lock_timeout") {
        base += &format!(" --setopt=lock_timeout={}", q(&t));
    }
    let _ = st(a, "use_backend");
    if bo(a, "skip_broken", false) {
        base += " --skip-broken";
    }
    if bo(a, "allow_downgrade", false) {
        base += " --allowerasing";
    }
    if let Some(root) = st(a, "installroot") {
        base += &format!(" --installroot={}", q(&root));
    }
    if bo(a, "security", false) {
        base += " --security";
    }
    if bo(a, "bugfix", false) {
        base += " --bugfix";
    }
    // cache refresh
    if bo(a, "update_cache", false) {
        if !ctx.check {
            let o = ctx.conn.exec(&format!("{base} makecache"))?;
            if o.rc != 0 {
                return Ok(fail(format!("Failed to update cache: {}", o.stderr.trim())));
            }
        }
        if names.is_empty() {
            out.insert("ansible_facts".into(), json!({"pkg_mgr": "dnf"}));
            out.insert("msg".into(), "Cache updated".into());
            out.insert("rc".into(), 0.into());
            out.insert("results".into(), Value::Array(vec![]));
            return Ok(out);
        }
    }
    if names.is_empty() && !bo(a, "autoremove", false) {
        return Ok(fail("Unknown Error occurred: no package names given"));
    }
    let specs: String = names.iter().map(|n| q(n)).collect::<Vec<_>>().join(" ");
    let (verb, extra) = match state.as_str() {
        "absent" | "removed" => ("remove", String::new()),
        "latest" => ("upgrade", String::new()),
        _ => ("install", String::new()),
    };
    let verb_cmd = if names.is_empty() {
        "autoremove".to_string()
    } else if bo(a, "update_only", false) && verb == "install" {
        "upgrade".to_string()
    } else {
        verb.to_string()
    };
    let dl = if bo(a, "download_only", false) {
        " --downloadonly"
    } else {
        ""
    };
    let _ = extra;
    // dry run: nothing to do?
    let dry = ctx
        .conn
        .exec(&format!("{base} --assumeno {verb_cmd} {specs} 2>&1"))?;
    let dry_text = format!("{}{}", dry.stdout, dry.stderr);
    let failures: Vec<Value> = dry_text
        .lines()
        .filter_map(|l| {
            l.strip_prefix("No match for argument: ")
                .map(|p| Value::String(format!("No package {p} available.")))
        })
        .collect();
    if !failures.is_empty() && (verb == "install" || verb == "upgrade") && state != "absent" {
        let mut f = fail("Failed to install some of the specified packages");
        f.insert("rc".into(), 1.into());
        let f = fail_shape(f, failures);
        return Ok(f);
    }
    let nothing = dry_text.contains("Nothing to do")
        || dry_text.contains("No match for argument")
        || (dry.rc == 0 && !dry_text.contains("Transaction Summary"))
        || (verb == "upgrade" && dry_text.contains("Nothing to do"));
    let broken = dry.rc != 0 && !dry_text.contains("Operation aborted") && !nothing;
    if broken {
        let mut f = if dnf5 {
            let fails: Vec<Value> = dry_text
                .lines()
                .skip_while(|l| !l.contains("Problem:"))
                .map(|l| Value::String(l.trim_start().to_string()))
                .collect();
            let mut f = fail("Depsolve Error occurred");
            if !fails.is_empty() {
                f.insert("failures".into(), Value::Array(fails));
            }
            f
        } else {
            fail(depsolve_msg(&dry_text))
        };
        f.insert("rc".into(), dry.rc.into());
        if !dnf5 {
            f.insert("results".into(), Value::Array(vec![]));
        }
        return Ok(f);
    }
    if nothing {
        // No-op transactions still surface dnf's "No match for argument"
        // diagnostic lines in the result (observed on EL9 dnf 4.14 and EL10 4.20).
        let no_op_results: Vec<Value> = dry_text
            .lines()
            .filter(|l| l.trim().starts_with("No match for argument:"))
            .map(|l| Value::String(l.trim().to_string()))
            .collect();
        out.insert("msg".into(), "Nothing to do".into());
        out.insert("rc".into(), 0.into());
        out.insert("results".into(), Value::Array(no_op_results));
        return Ok(out);
    }
    if ctx.check {
        let mut dry_results = parse_results(&dry_text);
        if verb == "remove" {
            // dnf 4.14/EL9 returns dependent packages before the named package;
            // dnf 4.20/EL10 returns them in dry-run table order.
            let vtext = ctx
                .conn
                .exec(&format!("{bin} --version 2>/dev/null | head -1"))?
                .stdout;
            let nums: Vec<u32> = vtext
                .trim()
                .split('.')
                .take(2)
                .filter_map(|x| x.parse().ok())
                .collect();
            if nums.len() == 2 && (nums[0] < 4 || (nums[0] == 4 && nums[1] < 20)) {
                dry_results.reverse();
            }
        }
        out.insert("changed".into(), true.into());
        out.insert(
            "msg".into(),
            "Check mode: No changes made, but would have if not in check mode".into(),
        );
        out.insert("rc".into(), 0.into());
        out.insert("results".into(), Value::Array(dry_results));
        return Ok(out);
    }
    let o = ctx
        .conn
        .exec(&format!("{base}{dl} {verb_cmd} {specs} 2>&1"))?;
    let text = format!("{}{}", o.stdout, o.stderr);
    if o.rc != 0 {
        let mut f = if dnf5 {
            fail("Depsolve Error occurred")
        } else {
            fail(depsolve_msg(&text))
        };
        f.insert("rc".into(), o.rc.into());
        if !dnf5 {
            f.insert("results".into(), Value::Array(vec![]));
        }
        return Ok(f);
    }
    let mut results = parse_results(&text);
    if bo(a, "autoremove", false) && verb == "remove" && !names.is_empty() {
        let ar = ctx.conn.exec(&format!("{base} autoremove 2>&1"))?;
        results.extend(parse_results(&format!("{}{}", ar.stdout, ar.stderr)));
    }
    out.insert("changed".into(), true.into());
    out.insert("msg".into(), "".into());
    out.insert("rc".into(), 0.into());
    out.insert("results".into(), Value::Array(results));
    Ok(out)
}
