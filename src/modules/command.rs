//! Built-in modules: command.
#![allow(unused_imports)]
use super::*;

/// `strip`: drop trailing CR/LF from stdout/stderr (command's `strip_empty_ends`);
/// `empty_msg`: command/shell report `msg: ""` on success.
pub(super) fn out_to_res_ex(
    o: crate::conn::Output,
    cmd: &str,
    started: std::time::SystemTime,
    as_list: bool,
    strip: bool,
    empty_msg: bool,
) -> Res {
    let mut r = res(true);
    let fmt = |t: std::time::SystemTime| {
        let secs = t
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0) as i64;
        let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
        // civil-from-days (Howard Hinnant)
        let z = days + 719468;
        let era = z.div_euclid(146097);
        let doe = z.rem_euclid(146097);
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        format!(
            "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}.{:06}",
            rem / 3600,
            rem % 3600 / 60,
            rem % 60,
            t.duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_micros())
                .unwrap_or(0)
        )
    };
    let end = std::time::SystemTime::now();
    let dur = end.duration_since(started).unwrap_or_default();
    r.insert("start".into(), fmt(started).into());
    r.insert("end".into(), fmt(end).into());
    r.insert(
        "delta".into(),
        format!("0:00:{:02}.{:06}", dur.as_secs() % 60, dur.subsec_micros()).into(),
    );
    if as_list {
        r.insert(
            "cmd".into(),
            Value::Array(split_args(cmd).into_iter().map(Value::from).collect()),
        );
    } else {
        r.insert("cmd".into(), cmd.into());
    }
    r.insert("rc".into(), o.rc.into());
    let cut = |t: &str| -> String {
        if strip {
            t.trim_end_matches(['\r', '\n']).to_string()
        } else {
            t.to_string()
        }
    };
    let (so, se) = (cut(&o.stdout), cut(&o.stderr));
    r.insert("stdout".into(), so.clone().into());
    r.insert("stderr".into(), se.clone().into());
    r.insert("stdout_lines".into(), lines(&so));
    r.insert("stderr_lines".into(), lines(&se));
    if empty_msg && o.rc == 0 {
        r.insert("msg".into(), "".into());
    }
    if o.rc != 0 {
        r.insert("failed".into(), true.into());
        r.insert(
            "msg".into(),
            "The command exited with a non-zero return code.".into(),
        );
        let _ = as_list;
    }
    r
}

/// The command text as the user wrote it (`_raw_params`/`cmd`).
fn cmdline_raw(a: &Args) -> String {
    st_any(a, &["_raw_params", "cmd"]).unwrap_or_default()
}

pub(super) fn command(module: &str, a: &Args, ctx: &Ctx) -> Result<Res> {
    let raw = st_any(a, &["_raw_params", "cmd"]);
    let cmdline = if let Some(Value::Array(argv)) = a.get("argv") {
        argv.iter()
            .map(|x| q(x.as_str().unwrap_or("")))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        let Some(raw) = raw else {
            let mut f = fail("one of the following is required: _raw_params, cmd, argv");
            f.insert("changed".into(), false.into());
            return Ok(f);
        };
        match module {
            "command" => {
                let mut parts = split_args(&raw);
                if bo(a, "expand_argument_vars", true) && parts.iter().any(|p| p.contains('$')) {
                    expand_vars(ctx, &mut parts)?;
                }
                parts.iter().map(|x| q(x)).collect::<Vec<_>>().join(" ")
            }
            _ => raw,
        }
    };
    if module != "raw" {
        let skip = |c: &str, exists: bool| -> Res {
            let mut r = res(false);
            let note = if exists {
                format!("skipped, since {c} exists")
            } else {
                format!("skipped, since {c} does not exist")
            };
            let msg = if exists {
                format!("Did not run command since '{c}' exists")
            } else {
                format!("Did not run command since '{c}' does not exist")
            };
            r.insert(
                "cmd".into(),
                if module == "command" {
                    Value::Array(
                        split_args(&cmdline_raw(a))
                            .into_iter()
                            .map(Value::String)
                            .collect(),
                    )
                } else {
                    Value::String(cmdline_raw(a))
                },
            );
            r.insert("delta".into(), Value::Null);
            r.insert("end".into(), Value::Null);
            r.insert("msg".into(), msg.into());
            r.insert("rc".into(), 0.into());
            r.insert("start".into(), Value::Null);
            r.insert("stderr".into(), "".into());
            r.insert("stderr_lines".into(), Value::Array(vec![]));
            r.insert("stdout".into(), note.clone().into());
            r.insert("stdout_lines".into(), Value::Array(vec![note.into()]));
            r
        };
        if let Some(c) = st(a, "creates")
            && ctx.conn.exec(&format!("test -e {}", q(&c)))?.rc == 0
        {
            return Ok(skip(&c, true));
        }
        if let Some(c) = st(a, "removes")
            && ctx.conn.exec(&format!("test -e {}", q(&c)))?.rc != 0
        {
            return Ok(skip(&c, false));
        }
    }
    if ctx.check {
        let mut r = res(false);
        r.insert("skipped".into(), true.into());
        r.insert(
            "msg".into(),
            "Command would have run if not in check mode".into(),
        );
        r.insert("rc".into(), 0.into());
        r.insert("stdout".into(), "".into());
        r.insert("stderr".into(), "".into());
        r.insert(
            "cmd".into(),
            if module == "command" {
                Value::Array(
                    split_args(&cmdline_raw(a))
                        .into_iter()
                        .map(Value::String)
                        .collect(),
                )
            } else {
                Value::String(cmdline_raw(a))
            },
        );
        for k in ["start", "end", "delta"] {
            r.insert(k.into(), Value::Null);
        }
        r.insert("stdout_lines".into(), Value::Array(vec![]));
        r.insert("stderr_lines".into(), Value::Array(vec![]));
        return Ok(r);
    }
    if let Some(d) = st(a, "chdir")
        && module != "raw"
        && ctx.conn.exec(&format!("test -d {}", q(&d)))?.rc != 0
    {
        let started = std::time::SystemTime::now();
        let mut r = out_to_res_ex(
            Default::default(),
            &cmdline,
            started,
            module == "command",
            true,
            false,
        );
        r.remove("rc");
        r.insert("changed".into(), false.into());
        r.insert("failed".into(), true.into());
        r.insert(
            "msg".into(),
            "Unable to change directory before execution.".into(),
        );
        return Ok(r);
    }
    // `command` runs argv directly (no shell): a shell builtin name such as `exit`
    // is not an executable in real ansible (execvp fails -> rc 2 "Error executing
    // command"). Since ransible always goes through `sh -c`, route builtin-named
    // programs through `env`, which performs a PATH lookup and fails 127 when no
    // external binary exists (and still finds external echo/true/test/...).
    let first_word: String = if let Some(Value::Array(argv)) = a.get("argv") {
        argv.first()
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    } else {
        split_args(&cmdline_raw(a))
            .first()
            .cloned()
            .unwrap_or_default()
    };
    let use_env = module == "command" && is_shell_builtin(&first_word);
    let cmd_for_shell = if use_env {
        format!("env {cmdline}")
    } else {
        cmdline.clone()
    };
    let mut full = match st(a, "chdir") {
        Some(d) => format!("cd {} && {cmd_for_shell}", q(&d)),
        None => cmd_for_shell,
    };
    if module == "shell"
        && let Some(e) = st(a, "executable")
    {
        full = format!("{} -c {}", q(&e), q(&full));
    }
    let started = std::time::SystemTime::now();
    let o = match st(a, "stdin") {
        Some(s) => ctx.conn.exec_stdin(&full, s.as_bytes())?,
        None => ctx.conn.exec(&full)?,
    };
    if module == "raw" {
        // raw: only the exit code and the untouched streams
        let mut r = res(true);
        r.insert("rc".into(), o.rc.into());
        r.insert("stdout".into(), o.stdout.clone().into());
        r.insert("stderr".into(), o.stderr.clone().into());
        r.insert("stdout_lines".into(), lines(&o.stdout));
        r.insert("stderr_lines".into(), lines(&o.stderr));
        return Ok(r);
    }
    let strip = bo(a, "strip_empty_ends", true);
    let mut r = out_to_res_ex(o, &cmdline, started, module == "command", strip, true);
    if module == "command" && r.get("rc").and_then(|v| v.as_i64()) == Some(127) {
        // the program could not be executed at all
        for k in ["start", "end", "delta"] {
            r.remove(k);
        }
        r.insert("changed".into(), false.into());
        r.insert("rc".into(), 2.into());
        r.insert("msg".into(), "Error executing command.".into());
        r.insert("stderr".into(), "".into());
        r.insert("stderr_lines".into(), Value::Array(vec![]));
    }
    Ok(r)
}

/// POSIX/sh shell builtin names (quoted words still trigger builtins under `sh -c`,
/// unlike real ansible's direct execvp).
fn is_shell_builtin(w: &str) -> bool {
    matches!(
        w,
        "." | ":"
            | "["
            | "alias"
            | "bg"
            | "bind"
            | "break"
            | "builtin"
            | "caller"
            | "cd"
            | "command"
            | "compgen"
            | "complete"
            | "continue"
            | "declare"
            | "dirs"
            | "disown"
            | "echo"
            | "enable"
            | "eval"
            | "exec"
            | "exit"
            | "export"
            | "false"
            | "fc"
            | "fg"
            | "getopts"
            | "hash"
            | "help"
            | "history"
            | "jobs"
            | "kill"
            | "let"
            | "local"
            | "logout"
            | "mapfile"
            | "popd"
            | "printf"
            | "pushd"
            | "pwd"
            | "read"
            | "readarray"
            | "readonly"
            | "return"
            | "set"
            | "shift"
            | "shopt"
            | "source"
            | "suspend"
            | "test"
            | "times"
            | "trap"
            | "true"
            | "type"
            | "typeset"
            | "ulimit"
            | "umask"
            | "unalias"
            | "unset"
            | "wait"
    )
}

/// `os.path.expandvars` over argv using the target's environment (unknown variables stay literal).
fn expand_vars(ctx: &Ctx, parts: &mut [String]) -> Result<()> {
    let o = ctx.conn.exec("env")?;
    let env: std::collections::HashMap<&str, &str> =
        o.stdout.lines().filter_map(|l| l.split_once('=')).collect();
    let re = regex::Regex::new(r"\$(\w+)|\$\{([^}]+)\}").unwrap();
    for p in parts.iter_mut() {
        *p = re
            .replace_all(p, |c: &regex::Captures| {
                let name = c.get(1).or_else(|| c.get(2)).map_or("", |m| m.as_str());
                env.get(name)
                    .map_or_else(|| c[0].to_string(), |v| v.to_string())
            })
            .into_owned();
    }
    Ok(())
}

pub(super) fn script(a: &Args, ctx: &Ctx) -> Result<Res> {
    let raw = st_any(a, &["_raw_params", "cmd"]).ok_or_else(|| anyhow!("script: no path given"))?;
    let mut parts = split_args(&raw);
    if parts.is_empty() {
        return Ok(fail("script: no path given"));
    }
    let file = parts.remove(0);
    // creates/removes: skipped with Ansible's wording
    if let Some(c) = st(a, "creates")
        && ctx.conn.exec(&format!("test -e {}", q(&c)))?.rc == 0
    {
        let mut r = res(false);
        r.insert(
            "msg".into(),
            format!("{c} exists, matching creates option").into(),
        );
        r.insert("skipped".into(), true.into());
        return Ok(r);
    }
    if let Some(c) = st(a, "removes")
        && ctx.conn.exec(&format!("test -e {}", q(&c)))?.rc != 0
    {
        let mut r = res(false);
        r.insert(
            "msg".into(),
            format!("{c} does not exist, matching removes option").into(),
        );
        r.insert("skipped".into(), true.into());
        return Ok(r);
    }
    let path = match find_src(ctx, "files", &file) {
        Ok(p) => p,
        Err(e) => {
            // the controller-side lookup failure has no "Unexpected AnsibleActionFail" prefix here
            let msg = format!("{e}").replacen("Unexpected AnsibleActionFail error: ", "", 1);
            return Ok(fail(msg));
        }
    };
    let data = crate::vault::read_file(&path)?;
    if ctx.check {
        let mut r = res(false);
        r.insert("skipped".into(), true.into());
        r.insert(
            "msg".into(),
            "Check mode is not supported for this task.".into(),
        );
        return Ok(r);
    }
    let interp = st(a, "executable").unwrap_or_else(|| {
        std::str::from_utf8(&data)
            .ok()
            .and_then(|t| t.lines().next())
            .and_then(|l| l.strip_prefix("#!"))
            .map(|l| l.trim().to_string())
            .unwrap_or_else(|| "/bin/sh".into())
    });
    let args = parts.iter().map(|x| q(x)).collect::<Vec<_>>().join(" ");
    let cd = st(a, "chdir")
        .map(|d| format!("cd {} && ", q(&d)))
        .unwrap_or_default();
    let run = if interp.contains("sh") {
        format!("{cd}{interp} -s -- {args}")
    } else {
        format!("{cd}{interp} - {args}")
    };
    let o = ctx.conn.exec_stdin(&run, &data)?;
    let mut r = res(true);
    r.insert("rc".into(), o.rc.into());
    r.insert("stdout".into(), o.stdout.clone().into());
    r.insert("stderr".into(), o.stderr.clone().into());
    r.insert("stdout_lines".into(), lines(&o.stdout));
    r.insert("stderr_lines".into(), lines(&o.stderr));
    if o.rc != 0 {
        r.insert("failed".into(), true.into());
        r.insert("msg".into(), "non-zero return code".into());
    }
    Ok(r)
}

// ---------- files ----------

/// Fire-and-forget execution of command/shell (`async: N`, `poll: 0`).
pub fn async_start(module: &str, a: &Args, ctx: &Ctx, secs: u64) -> Result<Res> {
    let raw = st_any(a, &["_raw_params", "cmd"]).ok_or_else(|| anyhow!("no command given"))?;
    let cmd = if module == "command" {
        split_args(&raw)
            .iter()
            .map(|x| q(x))
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        raw
    };
    let cmd = match st(a, "chdir") {
        Some(d) => format!("cd {} && {cmd}", q(&d)),
        None => cmd,
    };
    let jid = format!(
        "{}.{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0),
        std::process::id()
    );
    let dir = "$HOME/.ansible_async";
    if ctx.check {
        return Ok(res(false));
    }
    let script = format!(
        "mkdir -p {dir} && F={dir}/{jid} && : >$F.started && (nohup sh -c {inner} >/dev/null 2>&1 &) ; echo started",
        inner = q(&format!(
            // portable timeout (no coreutils `timeout` on macOS/BSD): run, arm a watchdog, wait, record rc
            "O=$HOME/.ansible_async/{jid}; S=$(date +%s); SD=$(date '+%Y-%m-%d %H:%M:%S.000000'); sh -c {c} >$O.out 2>$O.err & p=$!; (sleep {secs}; kill $p 2>/dev/null) & w=$!; wait $p; rc=$?; kill $w 2>/dev/null; E=$(date +%s); ED=$(date '+%Y-%m-%d %H:%M:%S.000000'); printf '%s\\n%s\\n%s\\n%s\\n%s\\n' \"$SD\" \"$ED\" \"$((E-S))\" {module} {c} >$O.meta; echo $rc >$O.rc",
            c = q(&cmd),
            module = q(module)
        ))
    );
    let o = ctx.conn.exec(&script)?;
    if o.rc != 0 {
        return Ok(fail(o.stderr.trim().to_string()));
    }
    let home = ctx.conn.exec("echo $HOME")?.stdout.trim().to_string();
    let mut r = res(false);
    r.insert("ansible_job_id".into(), jid.clone().into());
    r.insert(
        "results_file".into(),
        format!("{home}/.ansible_async/{jid}").into(),
    );
    r.insert("started".into(), true.into());
    r.insert("finished".into(), false.into());
    Ok(r)
}

pub(super) fn async_status(a: &Args, ctx: &Ctx) -> Result<Res> {
    let jid = st(a, "jid").ok_or_else(|| anyhow!("missing required arguments: jid"))?;
    let home = ctx.conn.exec("echo $HOME")?.stdout.trim().to_string();
    let base = format!("{home}/.ansible_async/{jid}");
    // the .started marker is written synchronously when the job is launched
    let known = ctx
        .conn
        .exec(&format!(
            "test -e {b}.started || test -e {b}.out || test -e {b}.rc",
            b = q(&base)
        ))?
        .rc
        == 0;
    let mut r = res(false);
    r.insert("ansible_job_id".into(), jid.clone().into());
    if st(a, "mode").as_deref() == Some("cleanup") {
        if ctx
            .conn
            .exec(&format!(
                "rm -f {b}.out {b}.err {b}.rc {b}.meta {b}.started",
                b = q(&base)
            ))?
            .rc
            != 0
        {
            return Ok(fail("failed to clean up job"));
        }
        r.insert("erased".into(), base.into());
        r.insert("finished".into(), 1.into());
        r.insert("started".into(), 1.into());
        r.insert("stdout".into(), "".into());
        r.insert("stderr".into(), "".into());
        r.insert("stdout_lines".into(), Value::Array(vec![]));
        r.insert("stderr_lines".into(), Value::Array(vec![]));
        return Ok(r);
    }
    let running = known;
    r.insert("results_file".into(), base.clone().into());
    r.insert("started".into(), true.into());
    for k in ["stdout", "stderr"] {
        r.insert(k.into(), "".into());
        r.insert(format!("{k}_lines"), Value::Array(vec![]));
    }
    if !known && !running {
        let mut f = fail("could not find job");
        f.insert("ansible_job_id".into(), jid.into());
        f.insert("results_file".into(), base.into());
        f.insert("started".into(), true.into());
        f.insert("finished".into(), true.into());
        for k in ["stdout", "stderr"] {
            f.insert(k.into(), "".into());
            f.insert(format!("{k}_lines"), Value::Array(vec![]));
        }
        return Ok(f);
    }
    let rc = ctx
        .conn
        .exec(&format!("cat {b}.rc 2>/dev/null", b = q(&base)))?;
    if rc.rc != 0 || rc.stdout.trim().is_empty() {
        r.insert("finished".into(), false.into());
        return Ok(r);
    }
    let out = ctx.conn.exec(&format!("cat {b}.out", b = q(&base)))?.stdout;
    let err = ctx.conn.exec(&format!("cat {b}.err", b = q(&base)))?.stdout;
    let meta = ctx
        .conn
        .exec(&format!("cat {b}.meta 2>/dev/null", b = q(&base)))?
        .stdout;
    let m: Vec<&str> = meta.lines().collect();
    let code: i64 = rc.stdout.trim().parse().unwrap_or(-1);
    r.insert("finished".into(), 1.into());
    r.insert("rc".into(), code.into());
    let (so, se) = (
        out.trim_end_matches(['\r', '\n']).to_string(),
        err.trim_end_matches(['\r', '\n']).to_string(),
    );
    r.insert("stdout".into(), so.clone().into());
    r.insert("stderr".into(), se.clone().into());
    r.insert("stdout_lines".into(), lines(&so));
    r.insert("stderr_lines".into(), lines(&se));
    if m.len() >= 5 {
        let secs: i64 = m[2].parse().unwrap_or(0);
        r.insert("start".into(), m[0].into());
        r.insert("end".into(), m[1].into());
        r.insert(
            "delta".into(),
            format!("0:{:02}:{:02}.000000", secs / 60 % 60, secs % 60).into(),
        );
        let cmd = m[4..].join("\n");
        r.insert(
            "cmd".into(),
            if m[3] == "command" {
                Value::Array(split_args(&cmd).into_iter().map(Value::String).collect())
            } else {
                Value::String(cmd)
            },
        );
    }
    r.insert("changed".into(), true.into());
    r.insert("msg".into(), "".into());
    if code != 0 {
        r.insert("failed".into(), true.into());
        r.insert(
            "msg".into(),
            "The command exited with a non-zero return code.".into(),
        );
    }
    Ok(r)
}
