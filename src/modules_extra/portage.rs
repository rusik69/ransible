//! community.general.portage (Gentoo emerge) module backed by portageq/emerge.
#![allow(unused_imports)]
use super::*;
use crate::modules::{Args, Ctx, Res, bo, fail, lines, res, st};
use crate::playbook::loose_bool;
use crate::template::shell_quote as q;
use serde_json::{Map, Value, json};

enum PE {
    Mod(Res),
    Io(anyhow::Error),
}
impl From<anyhow::Error> for PE {
    fn from(e: anyhow::Error) -> Self {
        PE::Io(e)
    }
}
type PR<T> = std::result::Result<T, PE>;

fn fail_emerge(msg: &str, cmd: &[String], o: &crate::conn::Output) -> Res {
    let mut r = fail(msg);
    r.insert("cmd".into(), json!(cmd));
    r.insert("rc".into(), o.rc.into());
    r.insert("stdout".into(), o.stdout.clone().into());
    r.insert("stderr".into(), o.stderr.clone().into());
    r.insert("stdout_lines".into(), lines(&o.stdout));
    r.insert("stderr_lines".into(), lines(&o.stderr));
    r
}

fn add_emerge_out(mut r: Res, cmd: &[String], o: &crate::conn::Output) -> Res {
    r.insert("cmd".into(), json!(cmd));
    r.insert("rc".into(), o.rc.into());
    r.insert("stdout".into(), o.stdout.clone().into());
    r.insert("stderr".into(), o.stderr.clone().into());
    r.insert("stdout_lines".into(), lines(&o.stdout));
    r.insert("stderr_lines".into(), lines(&o.stderr));
    r
}

struct CtxP<'a> {
    ctx: &'a Ctx<'a>,
    emerge: String,
    portageq: Option<String>,
    packages: Vec<String>,
    state: String,
    update: bool,
    backtrack: Option<i64>,
    deep: bool,
    newuse: bool,
    changed_deps: bool,
    changed_use: bool,
    oneshot: bool,
    noreplace: bool,
    nodeps: bool,
    onlydeps: bool,
    quiet: bool,
    verbose: bool,
    getbinpkgonly: bool,
    getbinpkg: bool,
    usepkgonly: bool,
    usepkg: bool,
    keepgoing: bool,
    jobs: Option<i64>,
    loadavg: Option<f64>,
    withbdeps: Option<bool>,
    quietbuild: bool,
    quietfail: bool,
    select: Option<bool>,
}

impl<'a> CtxP<'a> {
    fn exec(&self, args: &[String]) -> Result<crate::conn::Output> {
        let cmd = args.iter().map(|s| q(s)).collect::<Vec<_>>().join(" ");
        self.ctx.conn.exec(&format!("LANGUAGE=C LC_ALL=C {cmd}"))
    }
    fn query_set(&self, set_: &str, action: &str) -> PR<bool> {
        let system_sets = [
            "@live-rebuild",
            "@module-rebuild",
            "@preserved-rebuild",
            "@security",
            "@selected",
            "@system",
            "@world",
            "@x11-module-rebuild",
        ];
        if system_sets.contains(&set_) {
            if action == "unmerge" {
                return Err(PE::Mod(fail(format!("set {set_} cannot be removed"))));
            }
            return Ok(false);
        }
        let p = "/var/lib/portage/world_sets";
        if self.ctx.conn.exec(&format!("test -e {}", q(p)))?.rc != 0 {
            return Ok(false);
        }
        if self.portageq.is_none() {
            // fall back to grep
        }
        let o = self
            .ctx
            .conn
            .exec(&format!("grep -F {} {} >/dev/null 2>&1", q(set_), q(p)))?;
        Ok(o.rc == 0)
    }
    fn query_package(&self, package: &str, action: &str) -> PR<bool> {
        if package.starts_with('@') {
            return self.query_set(package, action);
        }
        let Some(pq) = &self.portageq else {
            return Err(PE::Mod(fail(
                "Failed to import the required Python library (portage)",
            )));
        };
        let o = self.exec(&[
            pq.clone(),
            "has_version".into(),
            "/".into(),
            package.to_string(),
        ])?;
        Ok(o.rc == 0)
    }
    fn run_emerge(&self, extra: &[String]) -> Result<(Vec<String>, crate::conn::Output)> {
        let mut args = extra.to_vec();
        args.push("--ask=n".into());
        if self.ctx.check {
            args.push("--pretend".into());
        }
        let mut cmd = vec![self.emerge.clone()];
        cmd.extend(args);
        cmd.extend(self.packages.iter().cloned());
        let o = self.exec(&cmd)?;
        Ok((cmd, o))
    }
}

pub(super) fn portage(a: &Args, ctx: &Ctx) -> Result<Res> {
    match portage_inner(a, ctx) {
        Ok(r) => Ok(r),
        Err(PE::Mod(r)) => Ok(r),
        Err(PE::Io(e)) => Err(e),
    }
}

fn opt_bool(a: &Args, k: &str, default: bool) -> Option<bool> {
    match a.get(k) {
        None | Some(Value::Null) => Some(default),
        Some(v) => loose_bool(v),
    }
}

fn opt_bool_opt(a: &Args, k: &str) -> Option<bool> {
    a.get(k).and_then(loose_bool)
}

fn opt_i64(a: &Args, k: &str) -> Option<i64> {
    match a.get(k) {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }
}

fn opt_f64(a: &Args, k: &str) -> Option<f64> {
    match a.get(k) {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }
}

fn py_float(v: f64) -> String {
    let s = v.to_string();
    if !s.contains('.') && !s.contains('e') && !s.contains('E') {
        format!("{s}.0")
    } else {
        s
    }
}

fn portage_inner(a: &Args, ctx: &Ctx) -> PR<Res> {
    let packages = {
        let p = list(a, "package");
        if p.is_empty() { list(a, "name") } else { p }
    };
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let sync = st(a, "sync");
    let depclean = bo(a, "depclean", false);
    if packages.is_empty() && sync.is_none() && !depclean {
        return Err(PE::Mod(fail(
            "one of the following is required: package, sync, depclean",
        )));
    }
    let present_states = ["present", "emerged", "installed", "latest"];
    let absent_states = ["absent", "unmerged", "removed"];
    if !present_states.contains(&state.as_str()) && !absent_states.contains(&state.as_str()) {
        return Err(PE::Mod(fail(format!(
            "value of state must be one of: absent, emerged, installed, latest, present, removed, unmerged, got: {state}"
        ))));
    }
    if let Some(s) = &sync
        && !matches!(s.as_str(), "yes" | "web" | "no")
    {
        return Err(PE::Mod(fail(format!(
            "value of sync must be one of: web, yes, no, got: {s}"
        ))));
    }
    let q_bool = opt_bool(a, "quiet", false).unwrap_or(false);
    let v_bool = opt_bool(a, "verbose", false).unwrap_or(false);
    let qb = opt_bool(a, "quietbuild", false).unwrap_or(false);
    let qf = opt_bool(a, "quietfail", false).unwrap_or(false);
    let nodeps = bo(a, "nodeps", false);
    let onlydeps = bo(a, "onlydeps", false);
    let oneshot = bo(a, "oneshot", false);
    let select = opt_bool_opt(a, "select");
    for (x, y, xs, ys) in [
        (nodeps, onlydeps, "nodeps", "onlydeps"),
        (q_bool, v_bool, "quiet", "verbose"),
        (qb, v_bool, "quietbuild", "verbose"),
        (qf, v_bool, "quietfail", "verbose"),
        (oneshot, select.unwrap_or(false), "oneshot", "select"),
    ] {
        if x && y {
            return Err(PE::Mod(fail(format!(
                "parameters are mutually exclusive: {xs}|{ys}"
            ))));
        }
    }
    let portageq = super::pkgmgr::find_bin_fail(ctx, "portageq")?;
    let portageq = portageq.ok();
    let emerge = match super::pkgmgr::find_bin_fail(ctx, "emerge")? {
        Ok(p) => p,
        Err(r) => return Err(PE::Mod(r)),
    };
    let c = CtxP {
        ctx,
        emerge,
        portageq,
        packages: packages.clone(),
        state: state.clone(),
        update: bo(a, "update", false),
        backtrack: opt_i64(a, "backtrack"),
        deep: bo(a, "deep", false),
        newuse: bo(a, "newuse", false),
        changed_deps: bo(a, "changed_deps", false),
        changed_use: bo(a, "changed_use", false),
        oneshot,
        noreplace: opt_bool(a, "noreplace", true).unwrap_or(true),
        nodeps,
        onlydeps,
        quiet: q_bool,
        verbose: v_bool,
        getbinpkgonly: bo(a, "getbinpkgonly", false),
        getbinpkg: bo(a, "getbinpkg", false),
        usepkgonly: bo(a, "usepkgonly", false),
        usepkg: bo(a, "usepkg", false),
        keepgoing: bo(a, "keepgoing", false),
        jobs: opt_i64(a, "jobs"),
        loadavg: opt_f64(a, "loadavg"),
        withbdeps: opt_bool_opt(a, "withbdeps"),
        quietbuild: qb,
        quietfail: qf,
        select,
    };
    if let Some(s) = &sync
        && s.trim() != "no"
    {
        let webrsync = s == "web";
        if ctx.check {
            return Ok(res(false).tap_msg("check mode not supported by sync"));
        }
        let (cmd, o) = if webrsync {
            let wr = match super::pkgmgr::find_bin_fail(ctx, "emerge-webrsync")? {
                Ok(p) => p,
                Err(r) => return Err(PE::Mod(r)),
            };
            let cmd = vec![wr, "--quiet".into()];
            let o = c.exec(&cmd)?;
            (cmd, o)
        } else {
            let cmd = vec![
                c.emerge.clone(),
                "--sync".into(),
                "--quiet".into(),
                "--ask=n".into(),
            ];
            let o = c.exec(&cmd)?;
            (cmd, o)
        };
        let _ = cmd;
        if o.rc != 0 {
            return Err(PE::Mod(fail("could not sync package repositories")));
        }
        if packages.is_empty() {
            let mut r = Map::new();
            r.insert("msg".into(), "Sync successfully finished.".into());
            return Ok(r);
        }
    }
    if depclean {
        if !packages.is_empty() && !absent_states.contains(&state.as_str()) {
            return Err(PE::Mod(fail(
                "Depclean can only be used with package when the state is one of: ['absent', 'unmerged', 'removed']".to_string(),
            )));
        }
        return cleanup_packages(&c);
    }
    if present_states.contains(&state.as_str()) {
        return emerge_packages(&c);
    }
    if absent_states.contains(&state.as_str()) {
        return unmerge_packages(&c);
    }
    Ok(res(false))
}

trait TapMsg {
    fn tap_msg(self, msg: &str) -> Self;
}
impl TapMsg for Res {
    fn tap_msg(mut self, msg: &str) -> Self {
        self.insert("msg".into(), msg.into());
        self
    }
}

fn emerge_packages(c: &CtxP) -> PR<Res> {
    let p = c;
    if p.noreplace
        && !p.changed_deps
        && !p.changed_use
        && !p.newuse
        && !(p.update || p.state == "latest")
    {
        let mut all_present = true;
        for package in &p.packages {
            let cond = p.noreplace && !p.changed_deps && !p.changed_use && !p.newuse;
            if cond && !p.query_package(package, "emerge")? {
                all_present = false;
                break;
            }
        }
        if all_present {
            let mut r = res(false);
            r.insert("msg".into(), "Packages already present.".into());
            return Ok(r);
        }
        if p.ctx.check {
            let mut r = res(true);
            r.insert("msg".into(), "Packages would be installed.".into());
            return Ok(r);
        }
    }
    let mut args: Vec<String> = vec![];
    let flags = [
        (p.update, "--update"),
        (p.deep, "--deep"),
        (p.newuse, "--newuse"),
        (p.changed_deps, "--changed-deps"),
        (p.changed_use, "--changed-use"),
        (p.oneshot, "--oneshot"),
        (p.noreplace, "--noreplace"),
        (p.nodeps, "--nodeps"),
        (p.onlydeps, "--onlydeps"),
        (p.quiet, "--quiet"),
        (p.verbose, "--verbose"),
        (p.getbinpkgonly, "--getbinpkgonly"),
        (p.getbinpkg, "--getbinpkg"),
        (p.usepkgonly, "--usepkgonly"),
        (p.usepkg, "--usepkg"),
        (p.keepgoing, "--keep-going"),
        (p.quietbuild, "--quiet-build"),
        (p.quietfail, "--quiet-fail"),
    ];
    for (on, flag) in flags {
        if on {
            args.push(flag.into());
        }
    }
    if p.state == "latest" {
        args.push("--update".into());
    }
    if let Some(v) = p.jobs {
        if v == 0 {
            args.push("--jobs".into());
        } else {
            args.push("--jobs".into());
            args.push(v.to_string());
        }
    }
    if let Some(v) = p.loadavg {
        if v == 0.0 {
            args.push("--load-average".into());
        } else {
            args.push("--load-average".into());
            args.push(py_float(v));
        }
    }
    if let Some(v) = p.backtrack {
        if v == 0 {
            args.push("--backtrack".into());
        } else {
            args.push("--backtrack".into());
            args.push(v.to_string());
        }
    }
    if let Some(v) = p.withbdeps {
        args.push("--with-bdeps".into());
        args.push(if v { "y" } else { "n" }.into());
    }
    if let Some(v) = p.select {
        args.push("--select".into());
        args.push(if v { "y" } else { "n" }.into());
    }
    let (cmd, o) = p.run_emerge(&args)?;
    if o.rc != 0 {
        return Err(PE::Mod(fail_emerge("Packages not installed.", &cmd, &o)));
    }
    if (p.usepkgonly || p.getbinpkg || p.getbinpkgonly)
        && o.stderr.contains("Permission denied (publickey).")
    {
        return Err(PE::Mod(fail_emerge(
            "Please check your PORTAGE_BINHOST configuration in make.conf and your SSH authorized_keys file",
            &cmd,
            &o,
        )));
    }
    let mut changed = true;
    let mut msg = "Packages installed.";
    let emerging_re = regex::Regex::new(r"(?:>+) Emerging (?:binary )?\(1 of").unwrap();
    let would_emerge_re = regex::Regex::new(r"\[(binary|ebuild)").unwrap();
    let mut matched = false;
    for line in o.stdout.lines() {
        if emerging_re.is_match(line) {
            msg = "Packages installed.";
            matched = true;
            break;
        } else if p.ctx.check && would_emerge_re.is_match(line) {
            msg = "Packages would be installed.";
            matched = true;
            break;
        }
    }
    if !matched {
        changed = false;
        msg = "No packages installed.";
    }
    let mut r = res(changed);
    r.insert("msg".into(), msg.into());
    Ok(add_emerge_out(r, &cmd, &o))
}

fn unmerge_packages(c: &CtxP) -> PR<Res> {
    let mut any = false;
    for package in &c.packages {
        if c.query_package(package, "unmerge")? {
            any = true;
            break;
        }
    }
    if !any {
        let mut r = res(false);
        r.insert("msg".into(), "Packages already absent.".into());
        return Ok(r);
    }
    let mut args = vec!["--unmerge".to_string()];
    for (on, flag) in [(c.quiet, "--quiet"), (c.verbose, "--verbose")] {
        if on {
            args.push(flag.into());
        }
    }
    let (cmd, o) = c.run_emerge(&args)?;
    if o.rc != 0 {
        return Err(PE::Mod(fail_emerge("Packages not removed.", &cmd, &o)));
    }
    let mut r = res(true);
    r.insert("msg".into(), "Packages removed.".into());
    Ok(add_emerge_out(r, &cmd, &o))
}

fn cleanup_packages(c: &CtxP) -> PR<Res> {
    if !c.packages.is_empty() {
        let mut any = false;
        for package in &c.packages {
            if c.query_package(package, "unmerge")? {
                any = true;
                break;
            }
        }
        if !any {
            let mut r = res(false);
            r.insert("msg".into(), "Packages already absent.".into());
            return Ok(r);
        }
    }
    let mut args = vec!["--depclean".to_string()];
    for (on, flag) in [(c.quiet, "--quiet"), (c.verbose, "--verbose")] {
        if on {
            args.push(flag.into());
        }
    }
    let (cmd, o) = c.run_emerge(&args)?;
    if o.rc != 0 {
        return Err(PE::Mod(fail_emerge("Packages not cleaned up.", &cmd, &o)));
    }
    let mut removed = 0i64;
    for line in o.stdout.lines() {
        if !line.starts_with("Number removed:") {
            continue;
        }
        if let Some(rest) = line.split(':').nth(1) {
            removed = rest.trim().parse().unwrap_or(0);
        }
    }
    let changed = removed > 0;
    let mut r = res(changed);
    r.insert("msg".into(), "Depclean completed.".into());
    Ok(add_emerge_out(r, &cmd, &o))
}
