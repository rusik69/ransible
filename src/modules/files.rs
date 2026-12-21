//! Built-in modules: files.
#![allow(unused_imports)]
use super::*;

pub(super) fn mode_s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub(crate) fn attrs(conn: &Conn, path: &str) -> Option<(String, String, String)> {
    attrs_follow(conn, path, true)
}

/// Normalise a stat mode string to the 12-bit permission mask Ansible reports
/// (python `stat.S_IMODE`). BSD `stat -f %Lp` drops setuid/setgid/sticky, so the
/// BSD branches of our stat commands use `%p` (full mode incl. file type bits)
/// and mask here; GNU `%a` already reports the permission bits and is unaffected.
pub(crate) fn norm_mode(s: &str) -> String {
    let v = u32::from_str_radix(s.trim(), 8).unwrap_or(0);
    format!("{:04o}", v & 0o7777)
}

/// `(mode, owner, group)` of a path, of the link itself when `follow` is false.
pub(crate) fn attrs_follow(
    conn: &Conn,
    path: &str,
    follow: bool,
) -> Option<(String, String, String)> {
    let l = if follow { "-L " } else { "" };
    let o = conn
        .exec(&format!(
            "stat {l}-c '%a %U %G' {p} 2>/dev/null || stat {l}-f '%p %Su %Sg' {p}",
            p = q(path)
        ))
        .ok()?;
    if o.rc != 0 {
        return None;
    }
    let mut it = o.stdout.split_whitespace();
    Some((
        norm_mode(it.next()?),
        it.next()?.to_string(),
        it.next()?.to_string(),
    ))
}

/// Apply mode/owner/group; returns whether something changed.
pub(crate) fn apply_attrs(a: &Args, ctx: &Ctx, path: &str) -> Result<bool> {
    let mode = a
        .get("mode")
        .filter(|v| !v.is_null())
        .map(|v| match v {
            // python parity (basic.py set_mode_if_different): an *int* mode is the raw
            // permission mask (mode: 640 decimal == 0o1200 -> --w------T); a *str* mode
            // is parsed as octal/symbolic. Render the int as octal for the chmod command.
            v if v.is_number() && !v.as_f64().is_some_and(|f| f.fract() != 0.0) => {
                match v.as_i64() {
                    Some(i) => format!("{:o}", i),
                    None => mode_s(v),
                }
            }
            other => mode_s(other),
        })
        .filter(|m| m != "preserve");
    // validate like Ansible: octal (also 0o755) or symbolic modes, existing owner/group
    let mode = match mode {
        Some(m) => {
            let m = m.strip_prefix("0o").map(String::from).unwrap_or(m);
            let octal =
                !m.is_empty() && m.len() <= 5 && m.chars().all(|c| ('0'..='7').contains(&c));
            let symbolic = regex::Regex::new(
                r"^([ugoa]*[-+=]([rwxXst]*|[ugo]))+(,([ugoa]*[-+=]([rwxXst]*|[ugo]))+)*$",
            )
            .map(|r| r.is_match(&m))
            .unwrap_or(false);
            if !octal && !symbolic {
                bail!("mode must be in octal or symbolic form");
            }
            Some(m)
        }
        None => None,
    };
    let owner = st(a, "owner");
    let grp = st(a, "group");
    if let Some(o) = &owner
        && !ctx.check
        && ctx
            .conn
            .exec(&format!("id -u {} >/dev/null 2>&1", q(o)))?
            .rc
            != 0
    {
        bail!("chown failed: failed to look up user {o}");
    }
    if let Some(g) = &grp
        && !ctx.check
        && ctx
            .conn
            .exec(&format!(
                "getent group {gq} >/dev/null 2>&1 || id -g {gq} >/dev/null 2>&1",
                gq = q(g)
            ))?
            .rc
            != 0
    {
        bail!("chgrp failed: failed to look up group {g}");
    }
    let selinux_args = ["seuser", "serole", "setype", "selevel"]
        .iter()
        .any(|k| st(a, k).is_some());
    if mode.is_none() && owner.is_none() && grp.is_none() && !selinux_args {
        return Ok(false);
    }
    if mode.is_none() && owner.is_none() && grp.is_none() {
        return apply_selinux(a, ctx, path);
    }
    if bo(a, "recurse", false) {
        // compare a before/after snapshot of the whole tree to report `changed` accurately
        let snap = || -> String {
            let p = q(path);
            ctx.conn
                .exec(&format!(
                    "find {p} -exec stat -c '%n %a %U %G' {{}} + 2>/dev/null || find {p} -exec stat -f '%N %p %Su %Sg' {{}} +"
                ))
                .map(|o| o.stdout)
                .unwrap_or_default()
        };
        let before = snap();
        if ctx.check {
            return Ok(false);
        }
        for (cmd, v) in [
            ("chmod", mode.as_deref()),
            ("chown", owner.as_deref()),
            ("chgrp", grp.as_deref()),
        ] {
            if let Some(v) = v {
                let o = ctx.conn.exec(&format!("{cmd} -R {} {}", q(v), q(path)))?;
                if o.rc != 0 {
                    bail!("{cmd} failed: {}", o.stderr.trim());
                }
            }
        }
        return Ok(snap() != before);
    }
    // `follow: false` on a symlink changes the link itself (owner/group only: Linux cannot chmod a link)
    let is_link = ctx
        .conn
        .exec(&format!("test -L {}", q(path)))
        .map(|o| o.rc == 0)
        .unwrap_or(false);
    let nofollow = is_link && !bo(a, "follow", true);
    let cur = attrs_follow(ctx.conn, path, !nofollow);
    let mut changed = false;
    let rec = if nofollow { "-h " } else { "" };
    let mode = if nofollow { None } else { mode };
    if let Some(m) = mode {
        let numeric = m.chars().all(|c| c.is_ascii_digit());
        let differs = match (&cur, numeric) {
            (Some((cm, _, _)), true) => cm.trim_start_matches('0') != m.trim_start_matches('0'),
            _ => false,
        };
        if differs || (cur.is_none() && !ctx.check) {
            changed = true;
            if !ctx.check {
                let o = ctx
                    .conn
                    .exec(&format!("chmod {rec}{} {}", q(&m), q(path)))?;
                if o.rc != 0 {
                    bail!("chmod failed: {}", o.stderr.trim());
                }
            }
        } else if !numeric && !ctx.check {
            // symbolic modes: changed only if the resulting permissions differ
            let o = ctx
                .conn
                .exec(&format!("chmod {rec}{} {}", q(&m), q(path)))?;
            if o.rc != 0 {
                bail!("chmod failed: {}", o.stderr.trim());
            }
            let now = attrs_follow(ctx.conn, path, !nofollow);
            if now.as_ref().map(|c| c.0.clone()) != cur.as_ref().map(|c| c.0.clone()) {
                changed = true;
            }
        }
    }
    for (kind, want, idx) in [("owner", owner, 1), ("group", grp, 2)] {
        if let Some(w) = want {
            let have = cur
                .as_ref()
                .map(|c| if idx == 1 { c.1.clone() } else { c.2.clone() });
            if have.as_deref() != Some(w.as_str()) {
                changed = true;
                if !ctx.check {
                    let cmd = if kind == "owner" {
                        format!("chown {rec}{} {}", q(&w), q(path))
                    } else {
                        format!("chgrp {rec}{} {}", q(&w), q(path))
                    };
                    let o = ctx.conn.exec(&cmd)?;
                    if o.rc != 0 {
                        bail!("{cmd} failed: {}", o.stderr.trim());
                    }
                }
            }
        }
    }
    if selinux_args {
        changed |= apply_selinux(a, ctx, path)?;
    }
    Ok(changed)
}

/// SELinux labels (`seuser/serole/setype/selevel`) via `chcon`; a no-op on hosts without SELinux.
pub(crate) fn apply_selinux(a: &Args, ctx: &Ctx, path: &str) -> Result<bool> {
    let want = [
        ("-u", st(a, "seuser")),
        ("-r", st(a, "serole")),
        ("-t", st(a, "setype")),
        ("-l", st(a, "selevel")),
    ];
    if want.iter().all(|(_, v)| v.is_none()) {
        return Ok(false);
    }
    if ctx.conn.exec("selinuxenabled")?.rc != 0 {
        return Ok(false);
    }
    let p = q(path);
    let cur = ctx
        .conn
        .exec(&format!("stat -c %C {p}"))?
        .stdout
        .trim()
        .to_string();
    // user:role:type:level (the level itself may contain ':')
    let mut f: Vec<String> = cur.splitn(4, ':').map(String::from).collect();
    f.resize(4, String::new());
    let mut flags = String::new();
    let mut differs = false;
    for (i, (flag, v)) in want.iter().enumerate() {
        if let Some(v) = v
            && f[i] != *v
        {
            differs = true;
            flags += &format!(" {flag} {}", q(v));
        }
    }
    if differs && !ctx.check {
        let o = ctx.conn.exec(&format!("chcon{flags} {p}"))?;
        if o.rc != 0 {
            bail!("chcon failed: {}", o.stderr.trim());
        }
    }
    Ok(differs)
}

pub(crate) fn dir_of(p: &str) -> String {
    match p.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => p[..i].into(),
        None => ".".into(),
    }
}

/// Ansible-style `diff` entry (rendered by the console callback with --diff).
pub(crate) fn diff_entry(old: Option<&str>, new: &str, path: &str, with_label: bool) -> Value {
    if with_label {
        let suffix = " (content)";
        return serde_json::json!({
            "before": old.unwrap_or(""),
            "after": new,
            "before_header": if old.is_some() { format!("before: {path}{suffix}") } else { format!("before{suffix}") },
            "after_header": format!("after: {path}{suffix}"),
        });
    }
    // copy/template style: plain paths; the callback adds the "before: " / "after: " prefix
    let mut m = Map::new();
    if old.is_some() {
        m.insert("before_header".into(), path.into());
    }
    m.insert("before".into(), old.unwrap_or("").into());
    m.insert("after_header".into(), path.into());
    m.insert("after".into(), new.into());
    Value::Object(m)
}

/// Write content to dest if different. Returns result.
/// Run the `validate` command (with %s = temp file) before installing content.
pub(super) fn validate_content(
    a: &Args,
    ctx: &Ctx,
    data: &[u8],
    legacy: bool,
) -> Result<Option<Res>> {
    let Some(v) = st(a, "validate") else {
        return Ok(None);
    };
    if !v.contains("%s") {
        return Ok(Some(fail("validate must contain %s")));
    }
    let tmp = ctx
        .conn
        .exec("mktemp /tmp/ransible-validate.XXXXXX")?
        .stdout
        .trim()
        .to_string();
    ctx.conn.put(&tmp, data, None)?;
    let o = ctx.conn.exec(&v.replace("%s", &q(&tmp)))?;
    let _ = ctx.conn.exec(&format!("rm -f {}", q(&tmp)));
    if o.rc != 0 {
        if legacy {
            // lineinfile/blockinfile/replace: Ansible's `fail_json(msg="failed to validate: rc:%s error:%s")`
            return Ok(Some(fail(format!(
                "failed to validate: rc:{} error:{}",
                o.rc,
                o.stderr.trim()
            ))));
        }
        let mut r = fail("failed to validate");
        r.insert("exit_status".into(), o.rc.into());
        r.insert("stdout".into(), o.stdout.clone().into());
        r.insert("stderr".into(), o.stderr.clone().into());
        for (k, t) in [("stdout_lines", &o.stdout), ("stderr_lines", &o.stderr)] {
            r.insert(
                k.into(),
                t.lines().map(Value::from).collect::<Vec<_>>().into(),
            );
        }
        return Ok(Some(r));
    }
    Ok(None)
}

/// Add the file attributes Ansible returns from file-writing modules (mode, owner, group, uid, gid, size, state).
pub(crate) fn add_file_facts(ctx: &Ctx, r: &mut Res, path: &str) {
    let p = q(path);
    let Ok(o) = ctx.conn.exec(&format!(
        "stat -c '%a|%U|%G|%u|%g|%s|%F' {p} 2>/dev/null || stat -f '%p|%Su|%Sg|%u|%g|%z|%HT' {p}"
    )) else {
        return;
    };
    if o.rc != 0 {
        return;
    }
    let f: Vec<&str> = o.stdout.trim().split('|').collect();
    if f.len() < 7 {
        return;
    }
    r.insert("mode".into(), norm_mode(f[0]).into());
    r.insert("owner".into(), f[1].into());
    r.insert("group".into(), f[2].into());
    r.insert(
        "uid".into(),
        f[3].parse::<i64>().map(Value::from).unwrap_or(Value::Null),
    );
    r.insert(
        "gid".into(),
        f[4].parse::<i64>().map(Value::from).unwrap_or(Value::Null),
    );
    r.insert(
        "size".into(),
        f[5].parse::<i64>().map(Value::from).unwrap_or(Value::Null),
    );
    let state = match f[6].to_lowercase().as_str() {
        "directory" => "directory",
        "symbolic link" => "link",
        _ => "file",
    };
    r.insert("state".into(), state.into());
}

/// `backup: yes` — copy `dest` to `dest.<pid>.<date>~` like Ansible; returns the backup path.
pub(crate) fn make_backup(a: &Args, ctx: &Ctx, dest: &str) -> Result<Option<String>> {
    if !bo(a, "backup", false) || ctx.check {
        return Ok(None);
    }
    let p = q(dest);
    let o = ctx.conn.exec(&format!(
        "test -e {p} || exit 0; b={p}.$$.$(date +%Y-%m-%d@%H:%M:%S)~; cp -p {p} \"$b\" && echo \"$b\""
    ))?;
    let b = o.stdout.trim().to_string();
    Ok(if b.is_empty() { None } else { Some(b) })
}

pub(crate) fn put_content(a: &Args, ctx: &Ctx, dest: &str, data: &[u8]) -> Result<Res> {
    put_content_ex(a, ctx, dest, data, false, None)
}

/// `make_dirs`: dest was given with a trailing slash, so the directory is created.
/// `remote_src`: the module-side copy result shape (no diff key, src/md5sum always).
pub(crate) fn put_content_ex(
    a: &Args,
    ctx: &Ctx,
    dest: &str,
    data: &[u8],
    make_dirs: bool,
    remote_src: Option<&str>,
) -> Result<Res> {
    use sha1::Digest;
    let sha = hex::encode(sha1::Sha1::digest(data));
    let diff_list = |entry: Option<Value>| -> Value { Value::Array(entry.into_iter().collect()) };
    // the checksum parameter is validated module-side; in check mode the local
    // path never reaches the module (the action plugin answers on the
    // controller), so real does not validate it there
    if !(ctx.check && remote_src.is_none())
        && let Some(want) = st(a, "checksum")
        && !want.eq_ignore_ascii_case(&sha)
    {
        let mut r = fail("Copied file does not match the expected checksum. Transfer failed.");
        r.insert("checksum".into(), sha.clone().into());
        r.insert("expected_checksum".into(), want.into());
        r.insert("diff".into(), diff_list(None));
        return Ok(r);
    }
    let parent = dir_of(dest);
    if !make_dirs
        && !parent.is_empty()
        && !(ctx.check && remote_src.is_none())
        && ctx.conn.exec(&format!("test -d {}", q(&parent)))?.rc != 0
    {
        let mut r = fail(format!("Destination directory {parent} does not exist"));
        r.insert("checksum".into(), sha.into());
        r.insert("diff".into(), diff_list(None));
        return Ok(r);
    }
    let cur = ctx.conn.get_bytes(dest)?;
    let changed = cur.as_deref() != Some(data);
    if !bo(a, "force", true) && cur.is_some() {
        // force: no and the file exists: nothing is transferred
        let mut r = res(false);
        // the real copy/template action plugin answers this on the controller
        // without executing the module, so the result carries no `ansible_parsed`
        r.insert(NO_PARSED_MARKER.into(), true.into());
        r.insert("dest".into(), dest.into());
        r.insert(
            "src".into(),
            remote_src
                .map(String::from)
                .unwrap_or_else(|| {
                    format!(
                        "/root/.ansible/tmp/ansible-tmp-{}/source",
                        std::process::id()
                    )
                })
                .into(),
        );
        return Ok(r);
    }
    // check mode, local source: the real action plugin answers differing
    // content on the controller without executing the module — `{changed,
    // diff}` only, and no `ansible_parsed`
    if ctx.check && changed && remote_src.is_none() {
        let mut r = res(true);
        if ctx.diff {
            let old = cur
                .as_ref()
                .map(|c| String::from_utf8_lossy(c).into_owned())
                .unwrap_or_default();
            r.insert(
                "diff".into(),
                diff_list(Some(diff_entry(
                    cur.as_ref().map(|_| old.as_str()),
                    &String::from_utf8_lossy(data),
                    dest,
                    false,
                ))),
            );
        } else {
            r.insert("diff".into(), diff_list(None));
        }
        r.insert(NO_PARSED_MARKER.into(), true.into());
        return Ok(r);
    }
    let mut r = res(false);
    let mut backup: Option<String> = None;
    let mut diff_val: Option<Value> = None;
    if changed {
        if ctx.diff {
            let old = cur
                .as_ref()
                .map(|c| String::from_utf8_lossy(c).into_owned())
                .unwrap_or_default();
            diff_val = Some(diff_entry(
                cur.as_ref().map(|_| old.as_str()),
                &String::from_utf8_lossy(data),
                dest,
                false,
            ));
        }
        if !ctx.check {
            backup = make_backup(a, ctx, dest)?;
            let o = ctx.conn.exec(&format!("mkdir -p {}", q(&parent)))?;
            if o.rc != 0 {
                bail!(
                    "could not create destination directory: {}",
                    o.stderr.trim()
                );
            }
            if let Some(mut f) = validate_content(a, ctx, data, false)? {
                f.insert("checksum".into(), sha.into());
                f.insert("diff".into(), diff_list(None));
                return Ok(f);
            }
            ctx.conn
                .put_unsafe_ok(dest, data, None, bo(a, "unsafe_writes", false))?;
        }
    }
    let ac = apply_attrs(a, ctx, dest)?;
    r.insert("changed".into(), (changed || ac).into());
    if let Some(b) = backup {
        r.insert("backup_file".into(), b.into());
    }
    r.insert("dest".into(), dest.into());
    r.insert("checksum".into(), sha.into());
    add_file_facts(ctx, &mut r, dest);
    if remote_src.is_none() {
        r.insert("diff".into(), diff_list(diff_val));
        if !(changed || ac) {
            r.insert("path".into(), dest.into());
        }
    }
    if changed || remote_src.is_some() {
        // Ansible's copy/template also report the md5 and the (temporary) source
        // path; real md5s the SOURCE file (module.md5(src)), which for
        // remote_src also exists in check mode when dest does not
        let md5_of = remote_src.unwrap_or(dest);
        if let Ok(o) = ctx.conn.exec(&format!(
            "md5sum {} 2>/dev/null || md5 -q {}",
            q(md5_of),
            q(md5_of)
        )) && let Some(h) = o.stdout.split_whitespace().next()
        {
            r.insert("md5sum".into(), h.to_string().into());
        }
        let src = match remote_src {
            Some(s) => s.to_string(),
            None => format!(
                "/root/.ansible/tmp/ansible-tmp-{}/source",
                std::process::id()
            ),
        };
        r.insert("src".into(), src.into());
    }
    Ok(r)
}

/// Action-plugin pre-transfer validation for copy/template, run before the module's
/// argument spec is checked (the real action plugins do this in `_run`, and the module
/// never executes on these failures). Returns the failure message, or None when the
/// arguments pass. Mirrors ansible/plugins/action/{copy,template}.py: copy checks
/// src/content first, then dest, then mutual exclusion; template checks src+dest together.
pub(crate) fn action_precheck(module: &str, a: &Args) -> Option<String> {
    let content = a.get("content");
    let src = st(a, "src");
    let dest = st_any(a, &["dest", "path"]);
    if module == "template" {
        if src.is_none() || dest.is_none() {
            return Some("src and dest are required".into());
        }
        return None;
    }
    if module == "unarchive" {
        // the action plugin checks copy/remote_src mutual exclusion, then src/dest
        // presence; the `dest must be an existing dir` check needs the connection and
        // stays in the module body
        if a.get("copy").is_some() && a.get("remote_src").is_some() {
            return Some("parameters are mutually exclusive: ('copy', 'remote_src')".into());
        }
        if src.is_none() || dest.is_none() {
            return Some("src (or content) and dest are required".into());
        }
        return None;
    }
    // copy
    if src.is_none() && content.is_none() {
        return Some("src (or content) is required".into());
    }
    if dest.is_none() {
        return Some("dest is required".into());
    }
    if src.is_some() && content.is_some() {
        return Some("src and content are mutually exclusive".into());
    }
    None
}

pub(super) fn copy(a: &Args, ctx: &Ctx, templ: bool) -> Result<Res> {
    // The action-plugin pre-checks (src/content/dest, mutual exclusion) already ran in
    // `run()` before `validate_args`; here we only handle the dir-as-dest case, which
    // needs the connection (and is the last check in the real `_run`).
    let content = a.get("content");
    let src_arg = st(a, "src");
    let dest = st_any(a, &["dest", "path"]).unwrap();
    let data: Vec<u8>;
    let mut dest = dest;
    let basename: String;
    if let Some(c) = content {
        // real rejects content with a dir as dest: a trailing slash fails at
        // task validation (no diff key), an existing dir in the action plugin
        // (the _copy_file base result carries `diff: []`)
        if dest.ends_with('/') || ctx.conn.exec(&format!("test -d {}", q(&dest)))?.rc == 0 {
            // action-plugin-level failure: no module ran, so no `ansible_parsed`
            let mut r = fail("can not use content with a dir as dest");
            r.insert(NO_PARSED_MARKER.into(), true.into());
            if !dest.ends_with('/') {
                r.insert("diff".into(), Value::Array(vec![]));
            }
            return Ok(r);
        }
        data = match c {
            Value::String(s) => s.clone().into_bytes(),
            other => crate::events::pyjson_unsorted(other).into_bytes(),
        };
        basename = String::new();
    } else {
        let src = src_arg.unwrap();
        if !templ {
            let remote = bo(a, "remote_src", false);
            let is_dir = if remote {
                ctx.conn.exec(&format!("test -d {}", q(&src)))?.rc == 0
            } else {
                find_src(ctx, "files", &src)
                    .map(|p| p.is_dir())
                    .unwrap_or(false)
            };
            if is_dir {
                return copy_dir(a, ctx, &src, &dest, remote);
            }
        }
        basename = src.rsplit('/').next().unwrap_or("").to_string();
        if templ {
            let p = find_src(ctx, "templates", &src)?;
            let text = String::from_utf8(crate::vault::read_file(&p)?)
                .map_err(|e| anyhow!("{}: {e}", p.display()))?;
            let mut vars = ctx.vars.clone();
            vars.entry("ansible_managed")
                .or_insert("Ansible managed".into());
            vars.entry("template_path")
                .or_insert(p.display().to_string().into());
            let rendered = ctx.templar.render_template_file(&text, &vars, a)?;
            data = match st(a, "output_encoding").map(|e| e.to_lowercase().replace('_', "-")) {
                Some(e) if e == "latin-1" || e == "latin1" || e == "iso-8859-1" => {
                    let mut b = Vec::with_capacity(rendered.len());
                    for c in rendered.chars() {
                        if (c as u32) > 255 {
                            bail!(
                                "'latin-1' codec can't encode character '\\u{:04x}' in position {}",
                                c as u32,
                                b.len()
                            );
                        }
                        b.push(c as u32 as u8);
                    }
                    b
                }
                Some(e) if e == "ascii" || e == "us-ascii" => {
                    if let Some((i, c)) = rendered.char_indices().find(|(_, c)| !c.is_ascii()) {
                        bail!(
                            "'ascii' codec can't encode character '\\u{:04x}' in position {i}",
                            c as u32
                        );
                    }
                    rendered.into_bytes()
                }
                Some(e) if e == "utf-16" || e == "utf-16-le" || e == "utf-16le" => {
                    let mut b = if e == "utf-16" {
                        vec![0xff, 0xfe]
                    } else {
                        vec![]
                    };
                    b.extend(rendered.encode_utf16().flat_map(|u| u.to_le_bytes()));
                    b
                }
                Some(e) if e == "utf-16-be" || e == "utf-16be" => rendered
                    .encode_utf16()
                    .flat_map(|u| u.to_be_bytes())
                    .collect(),
                _ => rendered.into_bytes(),
            };
        } else if bo(a, "remote_src", false) {
            data = ctx
                .conn
                .get_bytes(&src)?
                .ok_or_else(|| anyhow!("remote src {src} not found"))?;
        } else {
            let p = find_src(ctx, "files", &src)?;
            if p.is_dir() {
                bail!("copy of directories is not supported yet: {}", p.display());
            }
            data = crate::vault::read_file(&p).map_err(|e| anyhow!("{}: {e}", p.display()))?;
        }
    }
    let make_dirs = dest.ends_with('/');
    let remote_src_path = if bo(a, "remote_src", false) && !templ {
        st(a, "src")
    } else {
        None
    };
    if dest.ends_with('/') || ctx.conn.exec(&format!("test -d {}", q(&dest)))?.rc == 0 {
        let base = if templ {
            basename.trim_end_matches(".j2").to_string()
        } else {
            basename
        };
        dest = format!("{}/{}", dest.trim_end_matches('/'), base);
    }
    put_content_ex(a, ctx, &dest, &data, make_dirs, remote_src_path.as_deref())
}

/// Recursive `copy` of a directory, mirroring ansible's copy action plugin:
/// `remote_src` short-circuits to the copy module running on the target, while
/// the local path reproduces `_walk_dirs` + the `_run` tail — where the result
/// shape depends on the number of regular files in the source tree.
fn copy_dir(a: &Args, ctx: &Ctx, src: &str, dest: &str, remote: bool) -> Result<Res> {
    if remote {
        return copy_dir_remote(a, ctx, src, dest);
    }
    copy_dir_local(a, ctx, src, dest)
}

/// Task-arg keys the copy action plugin forwards to its file-module calls
/// (ansible's REAL_FILE_ARGS minus the ones each call overrides itself).
const REAL_FILE_ARG_KEYS: &[&str] = &[
    "mode",
    "owner",
    "group",
    "seuser",
    "serole",
    "selevel",
    "setype",
    "attributes",
    "unsafe_writes",
    "force",
];

/// `remote_src: true` directory copy: the action plugin executes the copy
/// module on the target directly, so the result is the module's own — a
/// uniform `{dest, src, checksum, md5sum, state: directory, ...}` shape
/// (verified against real ansible 2.22.1, PLAN.md workstream L).
fn copy_dir_remote(a: &Args, ctx: &Ctx, src: &str, dest: &str) -> Result<Res> {
    let top = if src.ends_with('/') {
        dest.trim_end_matches('/').to_string()
    } else {
        let base = src.rsplit('/').next().unwrap_or("");
        format!("{}/{}", dest.trim_end_matches('/'), base)
    };
    // (relative path, is_dir)
    let mut entries: Vec<(String, bool)> = vec![];
    {
        let o = ctx.conn.exec(&format!(
            "cd {} && find . -mindepth 1 \\( -type d -o -type f \\) | sort",
            q(src)
        ))?;
        for l in o.stdout.lines() {
            let rel = l.trim_start_matches("./").to_string();
            let d = ctx
                .conn
                .exec(&format!("test -d {}/{}", q(src), q(&rel)))?
                .rc
                == 0;
            entries.push((rel, d));
        }
    }
    let mut changed = false;
    let dmode = st(a, "directory_mode").or_else(|| st(a, "mode"));
    let mk = |d: &str| -> Result<bool> {
        let exists = ctx.conn.exec(&format!("test -d {}", q(d)))?.rc == 0;
        if !exists && !ctx.check {
            let o = ctx.conn.exec(&format!("mkdir -p {}", q(d)))?;
            if o.rc != 0 {
                bail!("{}", o.stderr.trim());
            }
        }
        if let Some(m) = &dmode
            && !ctx.check
            && !exists
        {
            ctx.conn.exec(&format!("chmod {} {}", q(m), q(d)))?;
        }
        Ok(!exists)
    };
    changed |= mk(&top)?;
    for (rel, is_dir) in &entries {
        let target = format!("{top}/{rel}");
        if *is_dir {
            changed |= mk(&target)?;
            continue;
        }
        let data = ctx
            .conn
            .get_bytes(&format!("{}/{}", src.trim_end_matches('/'), rel))?
            .ok_or_else(|| anyhow!("remote src {src}/{rel} not found"))?;
        let r = put_content(a, ctx, &target, &data)?;
        changed |= r.get("changed").and_then(Value::as_bool).unwrap_or(false);
    }
    let mut r = res(changed);
    // Ansible reports the requested dest on the first copy and the landing directory afterwards
    let shown = if changed { dest } else { top.as_str() };
    r.insert("dest".into(), shown.into());
    r.insert("src".into(), src.into());
    r.insert("checksum".into(), Value::Null);
    r.insert("md5sum".into(), Value::Null);
    add_file_facts(ctx, &mut r, shown);
    r.insert("state".into(), "directory".into());
    Ok(r)
}

/// Local recursive copy, mirroring the copy action plugin's `_walk_dirs` +
/// `_run` tail: the source tree is split into files/directories/symlinks with
/// rsync trailing-slash semantics, each file is transferred by the copy module
/// (`put_content_ex`), directories and symlinks by the file module — and the
/// result shape follows the `_run` rule: exactly one regular file in the tree
/// yields that file's module result (the LAST module to run wins, so a
/// directory or symlink entry can mask it, `changed` included); anything else
/// yields the minimal `{dest, src, changed}` shape. Names are sorted per level
/// for determinism (real uses readdir order — unobservable except which of
/// several directory/symlink modules runs last).
fn copy_dir_local(a: &Args, ctx: &Ctx, src: &str, dest: &str) -> Result<Res> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;

    // `_find_needle('files', src)`; the user's trailing slash is preserved on
    // the `src` reported by the minimal shape.
    let src_trailing = src.ends_with('/');
    let root = find_src(ctx, "files", src.trim_end_matches('/'))?;

    let local_follow = bo(a, "local_follow", true);
    let mut files: Vec<(String, String)> = vec![]; // (source path, rel path)
    let mut directories: Vec<(String, String)> = vec![]; // (source path, rel path)
    let mut symlinks: Vec<(String, String)> = vec![]; // (readlink target, rel path)
    let root_md = std::fs::symlink_metadata(&root)?;
    if root_md.file_type().is_symlink() && !local_follow {
        // `_walk_dirs` bails out here with a single symlink entry (upstream
        // stores a bare tuple — an upstream bug; keep the sane single reading)
        symlinks.push((
            std::fs::read_link(&root)?.to_string_lossy().into_owned(),
            root.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ));
    } else {
        // rel paths include the source directory name without a trailing slash
        // on src, and are relative to its contents with one (rsync semantics)
        let prefix = if src_trailing {
            String::new()
        } else {
            match root.file_name() {
                Some(n) => format!("{}/", n.to_string_lossy()),
                None => String::new(),
            }
        };
        // circular-directory-symlink guard, seeded with the top dir itself.
        // The device/inode identity is unix-only; on other platforms the guard
        // compares canonicalised paths (a conservative equivalent for the same
        // cycle detection — Windows builds of ransible never take the local
        // connection, so this path is compile-only there).
        let mut seen: Vec<(u64, u64)> = vec![];
        #[cfg(unix)]
        if let Ok(m) = std::fs::metadata(&root) {
            seen.push((m.dev(), m.ino()));
        }
        walk_local(
            &root,
            &prefix,
            &mut files,
            &mut directories,
            &mut symlinks,
            local_follow,
            &mut seen,
        )?;
    }

    // a recursive copy always treats dest as a directory (`join_path(dest, '')`)
    let dest = if dest.ends_with('/') {
        dest.to_string()
    } else {
        format!("{dest}/")
    };

    let mut accumulated = false;
    let mut module_executed = false;
    let mut last: Option<Res> = None;
    let mut implicit: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();

    // files loop: the copy module transfers each file; like the module's
    // recursive-copy handling, missing parent directories are created
    for (source, source_rel) in &files {
        // `while (source_rel := os.path.dirname(source_rel)) != '': ...`
        let mut d = source_rel.clone();
        while let Some((p, _)) = d.rsplit_once('/') {
            d = p.to_string();
            if d.is_empty() {
                break;
            }
            implicit.insert(d.clone());
        }
        let dest_file = format!("{dest}{source_rel}");
        let data = crate::vault::read_file(std::path::Path::new(source))?;
        let r = put_content_ex(a, ctx, &dest_file, &data, true, None)?;
        if r.get("failed").and_then(Value::as_bool).unwrap_or(false) {
            return Ok(r);
        }
        if r.contains_key(NO_PARSED_MARKER) && r.get("diff").is_none() {
            // force: false over an existing dest — real's _copy_file answers
            // this on the controller without executing the module (it returns
            // None), so the file does not make the shape rule see an executed
            // module. The check-mode early return also carries the marker but
            // always has a `diff` key, so it is not skipped here.
            continue;
        }
        module_executed = true;
        accumulated |= r.get("changed").and_then(Value::as_bool).unwrap_or(false);
        last = Some(r);
    }

    // the action plugin forwards only the file-module-relevant task args
    let filtered = || -> Args {
        REAL_FILE_ARG_KEYS
            .iter()
            .filter_map(|k| a.get_key_value(*k).map(|(kk, v)| (kk.clone(), v.clone())))
            .collect()
    };

    // directories loop: the file module creates the directories that the copied
    // files did not bring in implicitly
    for (_source, source_rel) in &directories {
        if implicit.contains(source_rel) {
            continue;
        }
        let mut fa = filtered();
        fa.insert("path".into(), format!("{dest}{source_rel}").into());
        fa.insert("state".into(), "directory".into());
        fa.insert(
            "mode".into(),
            a.get("directory_mode").cloned().unwrap_or(Value::Null),
        );
        fa.insert("recurse".into(), false.into());
        let r = file(&fa, ctx)?;
        if r.get("failed").and_then(Value::as_bool).unwrap_or(false) {
            return Ok(r);
        }
        module_executed = true;
        accumulated |= r.get("changed").and_then(Value::as_bool).unwrap_or(false);
        last = Some(r);
    }

    // symlinks loop: the file module recreates them; `follow` is only passed
    // when the source tree has directories (real's non-recursive case)
    for (target, source_rel) in &symlinks {
        let mut fa = filtered();
        fa.insert("path".into(), format!("{dest}{source_rel}").into());
        fa.insert("src".into(), target.clone().into());
        fa.insert("state".into(), "link".into());
        fa.insert("force".into(), true.into());
        if !directories.is_empty() {
            fa.insert("follow".into(), false.into());
        }
        // the file module cannot deal with 'preserve' mode
        if fa.get("mode").map(mode_s).as_deref() == Some("preserve") {
            fa.remove("mode");
        }
        let r = file(&fa, ctx)?;
        if r.get("failed").and_then(Value::as_bool).unwrap_or(false) {
            return Ok(r);
        }
        module_executed = true;
        accumulated |= r.get("changed").and_then(Value::as_bool).unwrap_or(false);
        last = Some(r);
    }

    if module_executed && files.len() == 1 {
        // `_run` tail: the last module's result IS the task result; the file
        // module reports `path` where the copy module reports `dest`
        let mut r = last.unwrap_or_else(|| res(false));
        if let Some(p) = r.get("path").cloned() {
            r.entry("dest".to_string()).or_insert(p);
        }
        return Ok(r);
    }
    // minimal shape `{dest, src, changed}` — no `ansible_parsed` (the action
    // plugin builds it without merging a module result)
    let mut shown_src = root.display().to_string();
    if src_trailing && !shown_src.ends_with('/') {
        shown_src.push('/');
    } else if !src_trailing {
        shown_src = shown_src.trim_end_matches('/').to_string();
    }
    let mut r = res(accumulated);
    r.insert("dest".into(), dest.into());
    r.insert("src".into(), shown_src.into());
    r.insert(NO_PARSED_MARKER.into(), true.into());
    Ok(r)
}

/// `_walk_dirs` equivalent for one directory level (names sorted): splits into
/// files, directories and symlinks. Symlinks to files are dereferenced with
/// `local_follow`; symlinks to directories are walked into (circular ones are
/// recorded as symlinks); without `local_follow` every symlink is recorded as
/// one. `rel_prefix` builds the rsync-style rel paths.
fn walk_local(
    dir: &std::path::Path,
    rel_prefix: &str,
    files: &mut Vec<(String, String)>,
    directories: &mut Vec<(String, String)>,
    symlinks: &mut Vec<(String, String)>,
    local_follow: bool,
    seen: &mut Vec<(u64, u64)>,
) -> Result<()> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let mut entries: Vec<_> =
        std::fs::read_dir(dir)?.collect::<std::result::Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let rel = format!("{rel_prefix}{name}");
        let md = std::fs::symlink_metadata(e.path())?;
        if md.file_type().is_symlink() {
            match std::fs::metadata(e.path()) {
                Ok(t) if t.is_dir() => {
                    if local_follow {
                        #[cfg(unix)]
                        let key = (t.dev(), t.ino());
                        // non-unix fallback: a canonicalised path cannot form a
                        // cycle through symlinks, so `seen` never matches and the
                        // guard stays a no-op (compile-only on Windows)
                        #[cfg(not(unix))]
                        let key: (u64, u64) = (0, 0);
                        if seen.contains(&key) {
                            symlinks.push((
                                std::fs::read_link(e.path())?.to_string_lossy().into_owned(),
                                rel,
                            ));
                        } else {
                            seen.push(key);
                            directories.push((e.path().display().to_string(), rel.clone()));
                            walk_local(
                                &e.path(),
                                &format!("{rel}/"),
                                files,
                                directories,
                                symlinks,
                                local_follow,
                                seen,
                            )?;
                        }
                    } else {
                        symlinks.push((
                            std::fs::read_link(e.path())?.to_string_lossy().into_owned(),
                            rel,
                        ));
                    }
                }
                Ok(_) => {
                    if local_follow {
                        let real = std::fs::canonicalize(e.path())?;
                        files.push((real.display().to_string(), rel));
                    } else {
                        symlinks.push((
                            std::fs::read_link(e.path())?.to_string_lossy().into_owned(),
                            rel,
                        ));
                    }
                }
                // broken symlink: recorded as one either way (real's isfile check fails)
                Err(_) => symlinks.push((
                    std::fs::read_link(e.path())?.to_string_lossy().into_owned(),
                    rel,
                )),
            }
        } else if md.is_dir() {
            directories.push((e.path().display().to_string(), rel.clone()));
            walk_local(
                &e.path(),
                &format!("{rel}/"),
                files,
                directories,
                symlinks,
                local_follow,
                seen,
            )?;
        } else {
            files.push((e.path().display().to_string(), rel));
        }
    }
    Ok(())
}

/// `file` module diff: JSON before/after of the path state (what Ansible shows with --diff).
fn state_diff(path: &str, before: &str, after: &str) -> Value {
    let j = |st: &str| {
        crate::pyfmt::json_dumps(
            &serde_json::json!({"path": path, "state": st}),
            Some(4),
            true,
            true,
        ) + "\n"
    };
    serde_json::json!({"before": j(before), "after": j(after), "before_header": "before", "after_header": "after"})
}

pub(super) fn file(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st_any(a, &["path", "dest", "name"])
        .ok_or_else(|| anyhow!("missing required argument: path"))?;
    let state = st(a, "state").unwrap_or_else(|| "file".into());
    let exists = ctx
        .conn
        .exec(&format!("test -e {p} || test -L {p}", p = q(&path)))?
        .rc
        == 0;
    let is_dir = ctx.conn.exec(&format!("test -d {}", q(&path)))?.rc == 0;
    let mut changed = false;
    let sh = |cmd: String| -> Result<()> {
        let o = ctx.conn.exec(&cmd)?;
        if o.rc != 0 {
            bail!("{}", o.stderr.trim());
        }
        Ok(())
    };
    match state.as_str() {
        "absent" => {
            if exists {
                changed = true;
                if !ctx.check {
                    sh(format!("rm -rf {}", q(&path)))?;
                }
            }
            let mut r = res(changed);
            r.insert("path".into(), path.clone().into());
            r.insert("state".into(), "absent".into());
            if changed && ctx.diff {
                r.insert(
                    "diff".into(),
                    state_diff(&path, if is_dir { "directory" } else { "file" }, "absent"),
                );
            }
            return Ok(r);
        }
        "directory" => {
            if !is_dir {
                changed = true;
                if !ctx.check {
                    sh(format!("mkdir -p {}", q(&path)))?;
                }
            }
        }
        "touch" => {
            // times: `preserve` (default for existing files with times given), `now`, or a
            // `YYYYMMDDHHMM[.SS]` / `YYYY-MM-DD HH:MM:SS` stamp
            let stamp = |v: Option<String>, fmt: Option<String>| -> Option<String> {
                let v = v?;
                match v.as_str() {
                    "preserve" => None,
                    "now" => Some(String::new()),
                    t if fmt.is_some() => {
                        // strptime-style format given: let python on the target normalise it
                        let o = ctx
                            .conn
                            .exec(&format!(
                                "python3 -c 'import sys,time;print(time.strftime(\"%Y%m%d%H%M.%S\",time.strptime(sys.argv[1],sys.argv[2])))' {} {}",
                                q(t),
                                q(fmt.as_deref().unwrap_or(""))
                            ))
                            .ok()?;
                        Some(format!("-t {}", q(o.stdout.trim())))
                    }
                    t if t.contains('-') || t.contains(':') => Some(format!("-d {}", q(t))),
                    t => Some(format!("-t {}", q(t))),
                }
            };
            let (mt, at) = (
                stamp(
                    st(a, "modification_time"),
                    st(a, "modification_time_format"),
                ),
                stamp(st(a, "access_time"), st(a, "access_time_format")),
            );
            changed = true;
            if !ctx.check {
                let o = ctx.conn.exec(&format!("touch {}", q(&path)))?;
                if o.rc != 0 {
                    let mut f = fail("Error, could not touch target.");
                    f.insert("path".into(), path.clone().into());
                    return Ok(f);
                }
                if let Some(m) = mt.filter(|m| !m.is_empty()) {
                    sh(format!("touch -m {m} {}", q(&path)))?;
                }
                if let Some(x) = at.filter(|m| !m.is_empty()) {
                    sh(format!("touch -a {x} {}", q(&path)))?;
                }
            }
        }
        "link" | "hard" => {
            let src = st(a, "src").ok_or_else(|| anyhow!("src is required for state=link"))?;
            let abs_src = if src.starts_with('/') {
                src.clone()
            } else {
                format!("{}/{src}", dir_of(&path))
            };
            let src_exists = ctx
                .conn
                .exec(&format!(
                    "test -e {} || test -L {}",
                    q(&abs_src),
                    q(&abs_src)
                ))?
                .rc
                == 0;
            if !src_exists && !bo(a, "force", false) {
                let mut f = fail(format!(
                    "src file does not exist, use 'force=yes' if you really want to create the link: {abs_src}"
                ));
                f.insert("path".into(), path.clone().into());
                f.insert("src".into(), src.into());
                return Ok(f);
            }
            if state == "hard" {
                let same = ctx
                    .conn
                    .exec(&format!("test {a} -ef {b}", a = q(&abs_src), b = q(&path)))?
                    .rc
                    == 0;
                if !same {
                    changed = true;
                    if !ctx.check {
                        sh(format!("ln -f {} {}", q(&abs_src), q(&path)))?;
                    }
                }
            } else {
                let cur = ctx.conn.exec(&format!("readlink {}", q(&path)))?;
                if !(cur.rc == 0 && cur.stdout.trim() == src) {
                    changed = true;
                    if !ctx.check {
                        sh(format!("ln -sfn {} {}", q(&src), q(&path)))?;
                    }
                }
            }
        }
        _ => {
            if !exists {
                let mut f = fail(format!("file ({path}) is absent, cannot continue"));
                f.insert("path".into(), path.clone().into());
                f.insert("state".into(), "absent".into());
                return Ok(f);
            }
        }
    }
    let ac = if exists || changed {
        apply_attrs(a, ctx, &path)?
    } else {
        false
    };
    let mut r = res(changed || ac);
    if changed
        && ctx.diff
        && !exists
        && matches!(state.as_str(), "directory" | "touch" | "link" | "hard")
    {
        r.insert(
            "diff".into(),
            state_diff(
                &path,
                "absent",
                if state == "touch" {
                    "file"
                } else {
                    state.as_str()
                },
            ),
        );
    }
    // touch/link/hard report the target as `dest`; the other states use `path`
    let key = if matches!(state.as_str(), "touch" | "link" | "hard") {
        "dest"
    } else {
        "path"
    };
    r.insert(key.into(), path.clone().into());
    if ctx.check {
        // Check mode can stat an existing path (so real ansible still reports the
        // on-disk facts: gid/group/mode/owner/size/state/uid), but a path check
        // mode would create has no type yet and real ansible reports none — except
        // the `state=absent` no-op on a missing path, which always carries
        // `state: absent`.
        if !exists {
            if state == "absent" {
                r.insert("state".into(), "absent".into());
            }
            return Ok(r);
        }
        add_file_facts(ctx, &mut r, &path);
        // the on-disk type wins over the requested state, like normal mode
        r.insert("state".into(), state.clone().into());
        if state == "touch" {
            r.insert("state".into(), "file".into());
        }
        if key == "dest" {
            r.remove("path");
        }
        return Ok(r);
    }
    add_file_facts(ctx, &mut r, &path);
    // add_file_facts reports the on-disk type; hard links stay `hard`, files stay `file`
    r.insert("state".into(), state.clone().into());
    if state == "touch" {
        r.insert("state".into(), "file".into());
    }
    if key == "dest" {
        r.remove("path");
    }
    if matches!(state.as_str(), "link" | "hard")
        && let Some(src) = st(a, "src")
    {
        r.insert("src".into(), src.into());
    }
    Ok(r)
}

/// Ansible's failure for a missing target of lineinfile/blockinfile/replace.
fn missing_target(ctx: &Ctx, path: &str, word: &str) -> Result<Option<Res>> {
    if ctx.conn.exec(&format!("test -e {}", q(path)))?.rc == 0 {
        return Ok(None);
    }
    let mut f = fail(format!("{word} {path} does not exist !"));
    f.insert("rc".into(), 257.into());
    Ok(Some(f))
}

pub(crate) fn read_text(ctx: &Ctx, path: &str, create: bool) -> Result<Option<String>> {
    match ctx.conn.get_bytes(path)? {
        Some(b) => Ok(Some(String::from_utf8_lossy(&b).into_owned())),
        None if create => Ok(None),
        None => bail!("Destination {path} does not exist !"),
    }
}

/// Marks a result as coming from lineinfile/blockinfile (they report `backup`, not `backup_file`).
fn lb(mut r: Res) -> Res {
    r.insert("__lb".into(), true.into());
    r
}

fn bl(mut r: Res) -> Res {
    r.insert("__bl".into(), true.into());
    r
}

fn rp(mut r: Res) -> Res {
    r.insert("__rp".into(), true.into());
    r
}

/// Marks a result as coming from ini_file.
pub(crate) fn ini_style(mut r: Res) -> Res {
    r.insert("__ini".into(), true.into());
    r
}

pub(crate) fn write_text(
    a: &Args,
    ctx: &Ctx,
    path: &str,
    old: Option<&str>,
    new: &str,
    mut r: Res,
) -> Result<Res> {
    // result style of the calling module (see `lb`, `bl`, `rp`): lineinfile, blockinfile, replace
    let ini = r.shift_remove("__ini").is_some();
    let line = r.remove("__lb").is_some();
    let block = r.remove("__bl").is_some();
    let replace = r.remove("__rp").is_some();
    let styled = line || block || replace;
    let changed = old != Some(new);
    let mut backup_path = String::new();
    if ini {
        // community.general.ini_file: one diff dict, contents only shown in diff mode
        let show = ctx.diff;
        r.insert(
            "diff".into(),
            json!({
                "before": if show { old.unwrap_or("") } else { "" },
                "after": if show { new } else { "" },
                "before_header": format!("{path} (content)"),
                "after_header": format!("{path} (content)"),
            }),
        );
    }
    if changed {
        if ctx.diff && !styled && !ini {
            r.insert("diff".into(), diff_entry(old, new, path, true));
        }
        if !ctx.check {
            ctx.conn.exec(&format!("mkdir -p {}", q(&dir_of(path))))?;
            if let Some(f) = validate_content(a, ctx, new.as_bytes(), true)? {
                return Ok(f);
            }
            if old.is_some()
                && let Some(b) = make_backup(a, ctx, path)?
            {
                backup_path = b.clone();
                if !line {
                    r.insert("backup_file".into(), b.into());
                }
            }
            ctx.conn
                .put_unsafe_ok(path, new.as_bytes(), None, bo(a, "unsafe_writes", false))?;
        }
    }
    let before_attrs = attrs(ctx.conn, path);
    let ac = apply_attrs(a, ctx, path)?;
    r.insert("changed".into(), (changed || ac).into());
    if styled {
        let after_attrs = attrs(ctx.conn, path);
        let mut attr_entry = Map::new();
        if ac && let (Some(b), Some(n)) = (&before_attrs, &after_attrs) {
            let (mut bm, mut am) = (Map::new(), Map::new());
            for (k, bv, nv) in [
                ("mode", &b.0, &n.0),
                ("owner", &b.1, &n.1),
                ("group", &b.2, &n.2),
            ] {
                if bv != nv {
                    let fix = |v: &str| {
                        if k == "mode" {
                            format!("{v:0>4}")
                        } else {
                            v.to_string()
                        }
                    };
                    bm.insert(k.into(), fix(bv).into());
                    am.insert(k.into(), fix(nv).into());
                }
            }
            if !bm.is_empty() {
                attr_entry.insert("before".into(), Value::Object(bm));
                attr_entry.insert("after".into(), Value::Object(am));
            }
        }
        attr_entry.insert(
            "before_header".into(),
            format!("{path} (file attributes)").into(),
        );
        attr_entry.insert(
            "after_header".into(),
            format!("{path} (file attributes)").into(),
        );
        if line || block {
            let show = ctx.diff;
            let mut content = Map::new();
            content.insert(
                "before".into(),
                if show { old.unwrap_or("") } else { "" }.into(),
            );
            content.insert("after".into(), if show { new } else { "" }.into());
            content.insert("before_header".into(), format!("{path} (content)").into());
            content.insert("after_header".into(), format!("{path} (content)").into());
            r.insert(
                "diff".into(),
                Value::Array(vec![Value::Object(content), Value::Object(attr_entry)]),
            );
            if line {
                r.insert("backup".into(), backup_path.into());
            }
            if !changed
                && ac
                && r.get("msg")
                    .and_then(|m| m.as_str())
                    .is_none_or(str::is_empty)
            {
                r.insert(
                    "msg".into(),
                    "ownership, perms or SE linux context changed".into(),
                );
            }
        } else if replace {
            r.insert("rc".into(), 0.into());
            if changed && ctx.diff {
                r.insert("diff".into(), diff_entry(old, new, path, false));
            }
        }
    } else if !ctx.check || old.is_some() {
        if ini {
            r.insert("path".into(), path.into());
        }
        add_file_facts(ctx, &mut r, path);
    }
    Ok(r)
}

pub(super) fn lineinfile(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st_any(a, &["path", "dest", "name"]).ok_or_else(|| anyhow!("missing path"))?;
    let create = bo(a, "create", false);
    if !create && let Some(f) = missing_target(ctx, &path, "Destination")? {
        return Ok(f);
    }
    let old = read_text(ctx, &path, create)?;
    let text = old.clone().unwrap_or_default();
    let mut ls: Vec<String> = text.lines().map(String::from).collect();
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let line = st(a, "line");
    let re = st(a, "regexp")
        .or_else(|| st(a, "search_string").map(|s| regex::escape(&s)))
        .map(|r| crate::pyre::PyRegex::new(&r, false))
        .transpose()?;
    let mut msg = String::new();
    let mut found = 0usize;
    if state == "absent" {
        let before = ls.len();
        ls.retain(|l| match (&re, &line) {
            (Some(r), _) => !r.is_match(l),
            (None, Some(x)) => l != x,
            _ => true,
        });
        found = before - ls.len();
        if ls.len() != before {
            msg = format!("{} line(s) removed", before - ls.len());
        }
    } else {
        let line =
            line.ok_or_else(|| anyhow!("one of line or regexp is required with state=present"))?;
        let backrefs = bo(a, "backrefs", false);
        let found = match &re {
            Some(r) => {
                let idxs: Vec<usize> = ls
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| r.is_match(l))
                    .map(|(i, _)| i)
                    .collect();
                if bo(a, "firstmatch", false) {
                    idxs.first().copied()
                } else {
                    idxs.last().copied()
                }
            }
            None => ls.iter().position(|l| *l == line),
        };
        match found {
            Some(i) => {
                let newl = if backrefs {
                    re.as_ref()
                        .unwrap()
                        .replace_first(&ls[i], crate::template::py_repl(&line).as_str())
                } else {
                    line.clone()
                };
                if ls[i] != newl {
                    ls[i] = newl;
                    msg = "line replaced".into();
                }
            }
            None if backrefs => {}
            None => {
                let mut pos = ls.len();
                if let Some(b) = st(a, "insertbefore") {
                    if b == "BOF" {
                        pos = 0;
                    } else if let Ok(r) = crate::pyre::PyRegex::new(&b, false)
                        && let Some(i) = ls.iter().rposition(|l| r.is_match(l))
                    {
                        pos = i;
                    }
                } else if let Some(af) = st(a, "insertafter")
                    && af != "EOF"
                    && let Ok(r) = crate::pyre::PyRegex::new(&af, false)
                    && let Some(i) = ls.iter().rposition(|l| r.is_match(l))
                {
                    pos = i + 1;
                }
                ls.insert(pos, line);
                msg = "line added".into();
            }
        }
    }
    let mut new = ls.join("\n");
    if !ls.is_empty() {
        new.push('\n');
    }
    let mut r = res(false);
    r.insert("msg".into(), msg.into());
    if state == "absent" {
        r.insert("found".into(), found.into());
    }
    write_text(a, ctx, &path, old.as_deref(), &new, lb(r))
}

pub(super) fn blockinfile(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st_any(a, &["path", "dest", "name"]).ok_or_else(|| anyhow!("missing path"))?;
    if !bo(a, "create", false)
        && let Some(f) = missing_target(ctx, &path, "Path")?
    {
        return Ok(f);
    }
    let old = read_text(ctx, &path, bo(a, "create", false))?;
    let text = old.clone().unwrap_or_default();
    let marker = st(a, "marker").unwrap_or_else(|| "# {mark} ANSIBLE MANAGED BLOCK".into());
    let begin = marker.replace(
        "{mark}",
        &st(a, "marker_begin").unwrap_or_else(|| "BEGIN".into()),
    );
    let end = marker.replace(
        "{mark}",
        &st(a, "marker_end").unwrap_or_else(|| "END".into()),
    );
    let (m0, m1) = (format!("{begin}\n"), format!("{end}\n"));
    let mut lines: Vec<String> = text.split_inclusive('\n').map(String::from).collect();
    let block = st(a, "block").unwrap_or_default();
    let absent = st(a, "state").as_deref() == Some("absent") || block.is_empty();
    // insertion anchor: regex (last match), BOF, or EOF (default)
    let (ib, ia) = (st(a, "insertbefore"), st(a, "insertafter"));
    let anchor = match (&ib, &ia) {
        (Some(b), _) if b != "BOF" => Some((b.clone(), false)),
        (None, Some(x)) if x != "EOF" => Some((x.clone(), true)),
        _ => None,
    };
    let anchor_re = anchor
        .as_ref()
        .map(|(r, _)| crate::pyre::PyRegex::new(r, false))
        .transpose()?;
    let (mut n0, mut n1) = (None, None);
    for (i, l) in lines.iter().enumerate() {
        if *l == m0 {
            n0 = Some(i);
        }
        if *l == m1 {
            n1 = Some(i);
        }
    }
    let existing = n0.is_some() && n1.is_some();
    let mut start = n0.unwrap_or(0);
    let mut stop = n1.map(|e| e + 1).unwrap_or(0);
    if !existing {
        start = match (&anchor_re, &anchor) {
            (Some(re), Some((_, after))) => {
                match lines
                    .iter()
                    .rposition(|l| re.is_match(l.trim_end_matches('\n')))
                {
                    Some(i) => i + usize::from(*after),
                    None => lines.len(),
                }
            }
            _ if ib.as_deref() == Some("BOF") => 0,
            _ => lines.len(),
        };
        stop = start;
    }
    let mut changed_msg = "";
    if absent {
        if existing {
            lines.drain(start..stop);
            changed_msg = "Block removed";
        }
    } else {
        let mut body: Vec<String> = vec![m0.clone()];
        let mut b = block.clone();
        if !b.ends_with('\n') {
            b.push('\n');
        }
        body.extend(b.split_inclusive('\n').map(String::from));
        body.push(m1.clone());
        if start > 0 && !lines[start - 1].ends_with('\n') {
            lines[start - 1].push('\n');
        }
        lines.splice(start..stop, body.clone());
        let mut first = start;
        let mut last = start + body.len();
        if bo(a, "prepend_newline", false) && first > 0 && lines[first - 1] != "\n" {
            lines.insert(first, "\n".into());
            first += 1;
            last += 1;
        }
        let _ = first;
        if bo(a, "append_newline", false) && last < lines.len() && lines[last] != "\n" {
            lines.insert(last, "\n".into());
        }
    }
    let new = lines.concat();
    let mut r0 = res(false);
    let msg = if old.is_none() {
        "File created"
    } else if old.as_deref() == Some(new.as_str()) {
        ""
    } else if absent {
        changed_msg
    } else {
        "Block inserted"
    };
    r0.insert("msg".into(), msg.into());
    write_text(a, ctx, &path, old.as_deref(), &new, bl(r0))
}

pub(super) fn replace(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st_any(a, &["path", "dest", "name"]).ok_or_else(|| anyhow!("missing path"))?;
    if let Some(f) = missing_target(ctx, &path, "Path")? {
        return Ok(f);
    }
    let old = read_text(ctx, &path, false)?.unwrap_or_default();
    let re = crate::pyre::PyRegex::new(
        &st(a, "regexp").ok_or_else(|| anyhow!("missing required arguments: regexp"))?,
        true,
    )?;
    let rep = crate::template::py_repl(&st(a, "replace").unwrap_or_default());
    let (after, before) = (st(a, "after"), st(a, "before"));
    let (count, new) = if after.is_some() || before.is_some() {
        let pat = match (&after, &before) {
            (Some(x), Some(y)) => format!("(?s){x}(?P<sub>.*?){y}"),
            (Some(x), None) => format!("(?s){x}(?P<sub>.*$)"),
            (None, Some(y)) => format!("(?s)^(?P<sub>.*?){y}"),
            _ => unreachable!(),
        };
        let sect = regex::Regex::new(&pat)?;
        match sect.captures(&old).and_then(|c| c.name("sub")) {
            Some(m) => {
                let part = &old[m.start()..m.end()];
                let n = re.count(part);
                let rep_part = re.replace_all(part, rep.as_str());
                (
                    n,
                    format!("{}{}{}", &old[..m.start()], rep_part, &old[m.end()..]),
                )
            }
            None => (0, old.clone()),
        }
    } else {
        (re.count(&old), re.replace_all(&old, rep.as_str()))
    };
    let mut r0 = res(false);
    r0.insert(
        "msg".into(),
        if new != old && count > 0 {
            format!("{count} replacements made")
        } else {
            String::new()
        }
        .into(),
    );
    write_text(a, ctx, &path, Some(&old), &new, rp(r0))
}

pub(super) fn stat(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st_any(a, &["path", "dest"]).ok_or_else(|| anyhow!("missing path"))?;
    let p = q(&path);
    let follow = bo(a, "follow", false);
    let l = if follow { "-L " } else { "" };
    let algo = st(a, "checksum_algorithm").unwrap_or_else(|| "sha1".into());
    let sum_cmd = match algo.as_str() {
        "md5" => "md5sum \"$p\" 2>/dev/null || md5 -r \"$p\"",
        "sha224" => "sha224sum \"$p\" 2>/dev/null || shasum -a 224 \"$p\"",
        "sha256" => "sha256sum \"$p\" 2>/dev/null || shasum -a 256 \"$p\"",
        "sha384" => "sha384sum \"$p\" 2>/dev/null || shasum -a 384 \"$p\"",
        "sha512" => "sha512sum \"$p\" 2>/dev/null || shasum -a 512 \"$p\"",
        _ => "sha1sum \"$p\" 2>/dev/null || shasum \"$p\"",
    };
    let want_sum = bo(a, "get_checksum", true);
    let script = format!(
        r#"p={p}
if [ -e "$p" ] || [ -L "$p" ]; then
  if [ -L "$p" ] && {{ [ "{follow}" = 0 ] || [ ! -e "$p" ]; }}; then echo islnk=1; echo lnk_source=$(readlink -f "$p" 2>/dev/null || readlink "$p"); echo lnk_target=$(readlink "$p"); else echo islnk=0; fi
  echo exists=1
  echo ftype=$(stat {l}-c %F "$p" 2>/dev/null || stat {l}-f %HT "$p" 2>/dev/null | tr 'A-Z' 'a-z')
  echo size=$(stat {l}-c %s "$p" 2>/dev/null || wc -c < "$p" | tr -d ' ')
  echo mode=$(stat {l}-c %a "$p" 2>/dev/null || stat {l}-f %p "$p")
  echo perms=$(stat {l}-c %A "$p" 2>/dev/null || stat {l}-f %Sp "$p" 2>/dev/null)
  echo pw_name=$(stat {l}-c %U "$p" 2>/dev/null || stat {l}-f %Su "$p")
  echo gr_name=$(stat {l}-c %G "$p" 2>/dev/null || stat {l}-f %Sg "$p")
  echo uid=$(stat {l}-c %u "$p" 2>/dev/null || stat {l}-f %u "$p")
  echo gid=$(stat {l}-c %g "$p" 2>/dev/null || stat {l}-f %g "$p")
  echo mtime=$(stat {l}-c %.9Y "$p" 2>/dev/null || stat {l}-f %m "$p")
  echo atime=$(stat {l}-c %.9X "$p" 2>/dev/null || stat {l}-f %a "$p")
  echo ctime=$(stat {l}-c %.9Z "$p" 2>/dev/null || stat {l}-f %c "$p")
  echo inode=$(stat {l}-c %i "$p" 2>/dev/null || stat {l}-f %i "$p")
  echo nlink=$(stat {l}-c %h "$p" 2>/dev/null || stat {l}-f %l "$p")
  if stat {l}-c %s "$p" >/dev/null 2>&1; then :; else echo birthtime=$(stat {l}-f %B "$p" 2>/dev/null); echo flags=$(stat {l}-f %f "$p" 2>/dev/null); echo generation=$(stat {l}-f %v "$p" 2>/dev/null); fi
  echo dev=$(stat {l}-c %d "$p" 2>/dev/null)
  echo blocks=$(stat {l}-c %b "$p" 2>/dev/null)
  echo block_size=$(stat {l}-c %o "$p" 2>/dev/null)
  echo device_type=$(stat {l}-c %r "$p" 2>/dev/null || echo 0)
  [ -r "$p" ] && echo readable=1 || echo readable=0
  [ -w "$p" ] && echo writeable=1 || echo writeable=0
  [ -x "$p" ] && echo executable=1 || echo executable=0
  {checksum_line}
else echo exists=0; fi"#,
        follow = if follow { 1 } else { 0 },
        checksum_line = if want_sum {
            format!(
                "[ -f \"$p\" ] && {{ [ \"{fl}\" = 1 ] || [ ! -L \"$p\" ]; }} && echo checksum=$( ({sum_cmd}) | cut -d' ' -f1)",
                fl = if follow { 1 } else { 0 }
            )
        } else {
            String::new()
        }
    );
    let o = ctx.conn.exec(&script)?;
    let mut raw = std::collections::HashMap::new();
    for line in o.stdout.lines() {
        if let Some((k, v)) = line.split_once('=') {
            raw.insert(k.to_string(), v.to_string());
        }
    }
    let mut s = Map::new();
    if raw.get("exists").map(String::as_str) != Some("1") {
        s.insert("exists".into(), false.into());
        let mut r = res(false);
        r.insert("stat".into(), Value::Object(s));
        return Ok(r);
    }
    let int = |k: &str| {
        raw.get(k)
            .and_then(|v| v.split('.').next().and_then(|x| x.parse::<i64>().ok()))
            .map(Value::from)
            .unwrap_or(Value::Null)
    };
    let flt = |k: &str| {
        raw.get(k)
            .and_then(|v| v.parse::<f64>().ok())
            .map(Value::from)
            .unwrap_or(Value::Null)
    };
    let text = |k: &str| Value::String(raw.get(k).cloned().unwrap_or_default());
    let boolv = |k: &str| Value::Bool(raw.get(k).map(String::as_str) == Some("1"));
    let ftype = raw.get("ftype").cloned().unwrap_or_default();
    let perms: Vec<char> = raw
        .get("perms")
        .cloned()
        .unwrap_or_default()
        .chars()
        .collect();
    let pbit = |i: usize, set: &[char]| Value::Bool(perms.get(i).is_some_and(|c| set.contains(c)));
    s.insert("exists".into(), true.into());
    s.insert("path".into(), path.clone().into());
    s.insert(
        "mode".into(),
        norm_mode(raw.get("mode").map(String::as_str).unwrap_or("")).into(),
    );
    s.insert("isdir".into(), (ftype == "directory").into());
    s.insert(
        "ischr".into(),
        ftype.starts_with("character special").into(),
    );
    s.insert("isblk".into(), ftype.starts_with("block special").into());
    s.insert("isreg".into(), ftype.contains("regular").into());
    s.insert("isfifo".into(), (ftype == "fifo").into());
    s.insert("islnk".into(), boolv("islnk"));
    s.insert("issock".into(), (ftype == "socket").into());
    s.insert("uid".into(), int("uid"));
    s.insert("gid".into(), int("gid"));
    s.insert("size".into(), int("size"));
    s.insert("inode".into(), int("inode"));
    s.insert("dev".into(), int("dev"));
    s.insert("nlink".into(), int("nlink"));
    s.insert("atime".into(), flt("atime"));
    s.insert("mtime".into(), flt("mtime"));
    s.insert("ctime".into(), flt("ctime"));
    s.insert("wusr".into(), pbit(2, &['w']));
    s.insert("rusr".into(), pbit(1, &['r']));
    s.insert("xusr".into(), pbit(3, &['x', 's']));
    s.insert("wgrp".into(), pbit(5, &['w']));
    s.insert("rgrp".into(), pbit(4, &['r']));
    s.insert("xgrp".into(), pbit(6, &['x', 's']));
    s.insert("woth".into(), pbit(8, &['w']));
    s.insert("roth".into(), pbit(7, &['r']));
    s.insert("xoth".into(), pbit(9, &['x', 't']));
    s.insert("isuid".into(), pbit(3, &['s', 'S']));
    s.insert("isgid".into(), pbit(6, &['s', 'S']));
    s.insert("blocks".into(), int("blocks"));
    s.insert("block_size".into(), int("block_size"));
    s.insert("device_type".into(), int("device_type"));
    // Platform-dependent stat fields (ansible-core 2.22 maps them when the
    // platform provides them: st_birthtime/st_flags/st_gen on BSD & macOS).
    for k in ["birthtime", "flags", "generation"] {
        if raw.contains_key(k) {
            s.insert(k.into(), int(k));
        }
    }
    s.insert(
        "disk_usage_bytes".into(),
        int("blocks")
            .as_i64()
            .map(|b| Value::from(b * 512))
            .unwrap_or(Value::Null),
    );
    s.insert("readable".into(), boolv("readable"));
    s.insert("writeable".into(), boolv("writeable"));
    s.insert("executable".into(), boolv("executable"));
    s.insert("pw_name".into(), text("pw_name"));
    s.insert("gr_name".into(), text("gr_name"));
    if raw.get("islnk").map(String::as_str) == Some("1") {
        s.insert("lnk_source".into(), text("lnk_source"));
        s.insert("lnk_target".into(), text("lnk_target"));
    }
    if let Some(c) = raw.get("checksum") {
        s.insert("checksum".into(), c.clone().into());
    }
    if bo(a, "get_mime", true) {
        let flag = if follow { "-L " } else { "" };
        let m = ctx
            .conn
            .exec(&format!("file {flag}--mime-type -b {p} 2>/dev/null"))?;
        let enc = ctx
            .conn
            .exec(&format!("file {flag}--mime-encoding -b {p} 2>/dev/null"))?;
        if m.rc == 0 && !m.stdout.trim().is_empty() {
            s.insert("mimetype".into(), m.stdout.trim().into());
            s.insert("charset".into(), enc.stdout.trim().into());
        }
    }
    if bo(a, "get_selinux_context", false) {
        // Real stat calls module.selinux_context(): lgetfilecon_raw split on ':'
        // into up to 4 fields (SELinux MLS policies carry a range); on hosts
        // without SELinux it returns selinux_initial_context() ([None;3]).
        let mut vals: Option<Vec<Value>> = None;
        if ctx
            .conn
            .exec("test -r /sys/fs/selinux/enforce")
            .map(|o| o.rc == 0)
            .unwrap_or(false)
        {
            let o = ctx.conn.exec(&format!("stat -c %C {} 2>/dev/null", p))?;
            let c = o.stdout.trim();
            if o.rc == 0 && !c.is_empty() && c != "?" {
                vals = Some(c.splitn(4, ':').map(Value::from).collect());
            }
        }
        let arr = vals.unwrap_or_else(|| vec![Value::Null, Value::Null, Value::Null]);
        s.insert("selinux_context".into(), Value::Array(arr));
    }
    if bo(a, "get_attributes", true) {
        // lsattr-derived flags; `[]`/"" when the filesystem or tool does not provide them
        let la = ctx
            .conn
            .exec(&format!("lsattr -d {p} 2>/dev/null | cut -d' ' -f1"))?;
        let flags = la.stdout.trim().replace('-', "");
        s.insert("attr_flags".into(), flags.clone().into());
        s.insert(
            "attributes".into(),
            Value::Array(
                flags
                    .chars()
                    .map(|c| Value::String(c.to_string()))
                    .collect(),
            ),
        );
        s.insert("version".into(), Value::Null);
    }
    let mut r = res(false);
    r.insert("stat".into(), Value::Object(s));
    Ok(r)
}

pub(super) fn slurp(a: &Args, ctx: &Ctx) -> Result<Res> {
    use base64::Engine;
    let path =
        st_any(a, &["src", "path"]).ok_or_else(|| anyhow!("missing required arguments: src"))?;
    if ctx.conn.exec(&format!("test -d {}", q(&path)))?.rc == 0 {
        return Ok(fail(format!(
            "Source is a directory and must be a file: {path}"
        )));
    }
    match ctx.conn.get_bytes(&path)? {
        Some(b) => {
            let mut r = res(false);
            // `armor` (default true) base64-encodes the content; `armor: false`
            // returns the file as a utf-8 string (ansible-core 2.21+).
            if bo(a, "armor", true) {
                r.insert(
                    "content".into(),
                    base64::engine::general_purpose::STANDARD.encode(b).into(),
                );
                r.insert("encoding".into(), "base64".into());
            } else {
                r.insert("content".into(), String::from_utf8_lossy(&b).into());
                r.insert("encoding".into(), "utf-8".into());
            }
            r.insert("source".into(), path.into());
            Ok(r)
        }
        None => Ok(fail(format!("File not found: {path}"))),
    }
}

/// ansible `combine_vars(..., merge=True)`: dicts merge recursively, anything
/// else is overwritten by the incoming value.
fn deep_merge(base: &Value, over: &Value) -> Value {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            let mut m = b.clone();
            for (k, v) in o {
                let e = m.entry(k.clone()).or_insert(Value::Null);
                *e = deep_merge(e, v);
            }
            Value::Object(m)
        }
        _ => over.clone(),
    }
}

pub(super) fn include_vars(a: &Args, ctx: &Ctx) -> Result<Res> {
    let f = st_any(a, &["file", "_raw_params"]);
    let mut out = Map::new();
    let mut included: Vec<String> = vec![];
    let abs = |p: &Path| {
        std::fs::canonicalize(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .display()
            .to_string()
    };
    let not_found = |e: anyhow::Error| -> Res {
        let mut r = fail("Task failed: Action failed: Unknown error.");
        r.insert("ansible_facts".into(), json!({}));
        r.insert("ansible_included_var_files".into(), json!([]));
        r.insert("message".into(), format!("{e}").into());
        r
    };
    if let Some(f) = f {
        let p = match find_src(ctx, "vars", &f) {
            Ok(p) => p,
            Err(e) => return Ok(not_found(e)),
        };
        crate::inventory::try_load_vars_file(&p, &mut out)?;
        included.push(abs(&p));
    } else if let Some(d) = st(a, "dir") {
        let p = match find_src(ctx, "vars", &d) {
            Ok(p) => p,
            Err(e) => return Ok(not_found(e)),
        };
        let exts: Vec<String> = {
            let e = list(a, "extensions");
            if e.is_empty() {
                // ansible's VALID_FILE_EXTENSIONS order, used verbatim in the
                // "does not have a valid extension" failure message
                vec!["yaml".into(), "yml".into(), "json".into()]
            } else {
                e.into_iter()
                    .map(|x| x.trim_start_matches('.').to_string())
                    .collect()
            }
        };
        let ignore_unknown = bo(a, "ignore_unknown_extensions", false);
        let matching = st(a, "files_matching")
            .map(|r| regex::Regex::new(&r))
            .transpose()
            .map_err(|e| anyhow!("bad files_matching: {e}"))?;
        let ignore_re: Vec<regex::Regex> = list(a, "ignore_files")
            .iter()
            .filter_map(|r| regex::Regex::new(r).ok())
            .collect();
        let max_depth = st(a, "depth")
            .and_then(|d| d.parse::<usize>().ok())
            .unwrap_or(0);
        fn walk(dir: &Path, depth: usize, max: usize, out: &mut Vec<PathBuf>) {
            if let Ok(rd) = std::fs::read_dir(dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        if max == 0 || depth < max {
                            walk(&p, depth + 1, max, out);
                        }
                    } else {
                        out.push(p);
                    }
                }
            }
        }
        let mut fs = Vec::new();
        if max_depth == 0 {
            if let Ok(rd) = std::fs::read_dir(&p) {
                fs.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_file()));
            }
        } else {
            walk(&p, 1, max_depth, &mut fs);
        }
        let mut fs: Vec<_> = fs
            .into_iter()
            .filter(|f| {
                let n = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
                matching.as_ref().is_none_or(|m| m.is_match(n))
                    && !ignore_re.iter().any(|r| r.is_match(n))
            })
            .collect();
        fs.sort();
        for f in fs {
            // ansible validates extensions in dir mode (validate_extensions=True):
            // a file whose extension is not listed fails the task, unless
            // `ignore_unknown_extensions` skips it.
            let ext = f.extension().and_then(|x| x.to_str()).unwrap_or("");
            if !exts.iter().any(|e| e == ext) {
                if ignore_unknown {
                    continue;
                }
                let mut r = fail("Task failed: Action failed: Unknown error.");
                r.insert("ansible_facts".into(), json!({}));
                r.insert(
                    "ansible_included_var_files".into(),
                    Value::Array(included.iter().cloned().map(Value::from).collect()),
                );
                r.insert(
                    "message".into(),
                    format!(
                        "'{}' does not have a valid extension: {}",
                        f.display(),
                        exts.join(", ")
                    )
                    .into(),
                );
                return Ok(r);
            }
            crate::inventory::try_load_vars_file(&f, &mut out)?;
            included.push(abs(&f));
        }
    }
    // `hash_behaviour: merge` deep-merges the loaded hashes into the existing
    // host variables for keys that already exist (ansible combine_vars).
    let out = if st(a, "hash_behaviour").as_deref() == Some("merge") {
        let mut merged = Map::new();
        for (k, v) in out {
            let v = match (ctx.vars.get(&k), v) {
                (Some(Value::Object(base)), Value::Object(over)) => {
                    deep_merge(&Value::Object(base.clone()), &Value::Object(over))
                }
                (_, v) => v,
            };
            merged.insert(k, v);
        }
        Value::Object(merged)
    } else {
        Value::Object(out)
    };
    let out = match st(a, "name") {
        Some(n) => Value::Object(Map::from_iter([(n, out)])),
        None => out,
    };
    let mut r = res(false);
    r.insert("ansible_facts".into(), out);
    r.insert(
        "ansible_included_var_files".into(),
        Value::Array(included.into_iter().map(Value::from).collect()),
    );
    Ok(r)
}

// ---------- control ----------

pub(super) fn unarchive(a: &Args, ctx: &Ctx) -> Result<Res> {
    // The action plugin validates before the module runs (and the module never executes
    // on these failures): copy/remote_src mutual exclusion, then src/dest presence. See
    // ansible/plugins/action/unarchive.py. The `dest must be an existing dir` check needs
    // the connection and stays in the module body below.
    if a.get("copy").is_some() && a.get("remote_src").is_some() {
        let mut r = fail("parameters are mutually exclusive: ('copy', 'remote_src')");
        r.insert(NO_PARSED_MARKER.into(), true.into());
        return Ok(r);
    }
    if st(a, "src").is_none() || st(a, "dest").is_none() {
        let mut r = fail("src (or content) and dest are required");
        r.insert(NO_PARSED_MARKER.into(), true.into());
        return Ok(r);
    }
    let src = st(a, "src").unwrap();
    let dest = st(a, "dest").unwrap();
    let remote = bo(a, "remote_src", false);
    if let Some(c) = st(a, "creates")
        && ctx.conn.exec(&format!("test -e {}", q(&c)))?.rc == 0
    {
        let mut r = res(false);
        r.insert("skipped".into(), true.into());
        r.insert("msg".into(), format!("skipped, since {c} exists").into());
        return Ok(r);
    }
    let zip = src.ends_with(".zip");
    let handler = if zip {
        "ZipArchive"
    } else if src.ends_with(".tar.gz") || src.ends_with(".tgz") {
        "TgzArchive"
    } else if src.ends_with(".tar.bz2") || src.ends_with(".tbz2") || src.ends_with(".tbz") {
        "TarBzipArchive"
    } else if src.ends_with(".tar.xz") || src.ends_with(".txz") {
        "TarXzArchive"
    } else {
        "TarArchive"
    };
    let flag = match handler {
        "TgzArchive" => "z",
        "TarBzipArchive" => "j",
        "TarXzArchive" => "J",
        _ => "",
    };
    let is_url =
        src.starts_with("http://") || src.starts_with("https://") || src.starts_with("ftp://");
    if remote && !is_url && ctx.conn.exec(&format!("test -e {}", q(&src)))?.rc != 0 {
        return Ok(fail(format!("Source '{src}' does not exist")));
    }
    if ctx.conn.exec(&format!("test -d {}", q(&dest)))?.rc != 0 {
        return Ok(fail(format!("dest '{dest}' must be an existing dir")));
    }
    let mut opts: Vec<String> = list(a, "extra_opts").iter().map(|o| q(o)).collect();
    if !zip {
        opts.extend(
            list(a, "exclude")
                .iter()
                .map(|e| q(&format!("--exclude={e}"))),
        );
        if bo(a, "keep_newer", false) {
            opts.push("--keep-newer-files".into());
        }
    }
    let strip = opts.join(" ");
    let path;
    let mut downloaded: Option<String> = None;
    if is_url {
        let tmp = ctx
            .conn
            .exec("mktemp /tmp/.ransible-unarchive.XXXXXX")?
            .stdout
            .trim()
            .to_string();
        let o = ctx
            .conn
            .exec(&format!("curl -fsSL -o {} {}", q(&tmp), q(&src)))?;
        if o.rc != 0 {
            let _ = ctx.conn.exec(&format!("rm -f {}", q(&tmp)));
            return Ok(fail(format!(
                "Failed to download {src}: {}",
                o.stderr.trim()
            )));
        }
        path = tmp.clone();
        downloaded = Some(tmp);
    } else if remote {
        path = src.clone();
    } else {
        let p = find_src(ctx, "files", &src)?;
        let data = std::fs::read(&p)?;
        // stage the local archive on the target so listing/diffing work the same way
        let tmp = ctx
            .conn
            .exec("mktemp /tmp/.ransible-unarchive.XXXXXX")?
            .stdout
            .trim()
            .to_string();
        ctx.conn.put(&tmp, &data, None)?;
        path = tmp.clone();
        downloaded = Some(tmp);
    }
    let cleanup = |d: &Option<String>| {
        if let Some(t) = d {
            let _ = ctx.conn.exec(&format!("rm -f {}", q(t)));
        }
    };
    // member list (for `list_files`)
    let files: Option<Vec<String>> = if bo(a, "list_files", false) {
        let l = if zip {
            ctx.conn
                .exec(&format!("unzip -Z1 {} 2>/dev/null", q(&path)))?
        } else {
            ctx.conn
                .exec(&format!("tar -t{flag}f {} {strip}", q(&path)))?
        };
        Some(l.stdout.lines().map(String::from).collect())
    } else {
        None
    };
    // would extraction change anything? extract into a scratch dir and compare with dest
    let tmpdir = ctx
        .conn
        .exec("mktemp -d /tmp/.ransible-unarchive.XXXXXX")?
        .stdout
        .trim()
        .to_string();
    let scratch = if zip {
        format!("unzip -o -q {} -d {}", q(&path), q(&tmpdir))
    } else {
        format!("tar -x{flag}f {} -C {} {strip}", q(&path), q(&tmpdir))
    };
    let probe = ctx.conn.exec(&format!(
        "{scratch} 2>/dev/null && cd {t} && ! find . -mindepth 1 | while IFS= read -r f; do \
         if [ -d \"$f\" ]; then [ -d {d}/\"$f\" ] || echo x; \
         else cmp -s \"$f\" {d}/\"$f\" || echo x; fi; done | grep -q x",
        t = q(&tmpdir),
        d = q(&dest)
    ))?;
    let _ = ctx.conn.exec(&format!("rm -rf {}", q(&tmpdir)));
    let unchanged = probe.rc == 0;
    let mut r = res(false);
    r.insert("dest".into(), dest.clone().into());
    r.insert("handler".into(), handler.into());
    r.insert("src".into(), src.clone().into());
    if let Some(f) = &files {
        r.insert("files".into(), f.clone().into());
    }
    if unchanged || ctx.check {
        cleanup(&downloaded);
        if ctx.check && !unchanged {
            r.insert("changed".into(), true.into());
        }
        let ac = apply_attrs(a, ctx, &dest)?;
        if ac {
            r.insert("changed".into(), true.into());
        }
        add_file_facts(ctx, &mut r, &dest);
        r.remove("path");
        return Ok(r);
    }
    let cmd = if zip {
        let ex: String = list(a, "exclude")
            .iter()
            .map(|e| format!(" -x {}", q(e)))
            .collect();
        let inc: String = list(a, "include")
            .iter()
            .map(|e| format!(" {}", q(e)))
            .collect();
        format!("unzip -o -q {} {inc} -d {}{ex}", q(&path), q(&dest))
    } else {
        let inc: String = list(a, "include")
            .iter()
            .map(|e| format!(" {}", q(e)))
            .collect();
        format!("tar -x{flag}f {} -C {} {strip}{inc}", q(&path), q(&dest))
    };
    let o = ctx.conn.exec(&cmd)?;
    cleanup(&downloaded);
    if o.rc != 0 {
        let mut f = fail(o.stderr.trim().to_string());
        f.insert("src".into(), src.into());
        f.insert("dest".into(), dest.into());
        return Ok(f);
    }
    r.insert("changed".into(), true.into());
    r.insert(
        "extract_results".into(),
        json!({"cmd": cmd.split_whitespace().collect::<Vec<_>>(), "err": o.stderr, "out": o.stdout, "rc": o.rc}),
    );
    let _ = apply_attrs(a, ctx, &dest)?;
    add_file_facts(ctx, &mut r, &dest);
    r.remove("path");
    Ok(r)
}

pub(super) fn tempfile(a: &Args, ctx: &Ctx) -> Result<Res> {
    let state = st(a, "state").unwrap_or_else(|| "file".into());
    let suffix = st(a, "suffix").unwrap_or_default();
    let prefix = st(a, "prefix").unwrap_or_else(|| "ansible.".into());
    let base = st(a, "path").unwrap_or_else(|| "/tmp".into());
    // python tempfile parity: prefix/suffix must be file name components (no path separators).
    // Real module: `if prefix and prefix != os.path.basename(prefix): fail("prefix must be a valid file name component, got {prefix!r}")`
    for (what, val) in [("prefix", &prefix), ("suffix", &suffix)] {
        if !val.is_empty() && val.contains('/') {
            return Ok(fail(format!(
                "{what} must be a valid file name component, got '{val}'"
            )));
        }
    }
    // python mkstemp/mkdtemp parity: name = prefix + 8 random chars (a-z0-9_) + suffix;
    // mkstemp -> 0600 file, mkdtemp -> 0700 dir. Generate the name here (portable,
    // unlike mktemp templates which differ between BSD and GNU) and create it
    // exclusively so collisions retry instead of clobbering.
    use rand::RngExt;
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789_";
    let mut rng = rand::rng();
    let mut last_err = String::from("tempfile: no attempt made");
    for _ in 0..8 {
        let name: String = (0..8)
            .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
            .collect();
        let full = format!(
            "{}/{}{}{}",
            base.trim_end_matches('/'),
            prefix,
            name,
            suffix
        );
        let cmd = if state == "directory" {
            format!("mkdir -m 0700 {}", q(&full))
        } else {
            format!("(umask 077; set -o noclobber; : > {})", q(&full))
        };
        let o = ctx.conn.exec(&cmd)?;
        if o.rc == 0 {
            let mut r = res(true);
            r.insert("path".into(), full.into());
            return Ok(r);
        }
        last_err = o.stderr.trim().to_string();
    }
    Ok(fail(last_err))
}

pub(super) fn find(a: &Args, ctx: &Ctx) -> Result<Res> {
    let paths = list(a, "paths");
    let patterns = list(a, "patterns");
    let ftype = st(a, "file_type").unwrap_or_else(|| "file".into());
    let use_regex = bo(a, "use_regex", false);
    let depth = a.get("depth").and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    });
    let mut skipped = Map::new();
    let mut cmd = String::new();
    let mut all_cmd = String::new();
    for p in &paths {
        if ctx.conn.exec(&format!("test -d {}", q(p)))?.rc != 0 {
            skipped.insert(
                p.clone(),
                format!("Skipped '{p}' path due to this access issue: '{p}' is not a directory")
                    .into(),
            );
            continue;
        }
        let follow = if bo(a, "follow", false) { "-L " } else { "" };
        let mut base = format!("find {follow}{} -mindepth 1", q(p));
        match (depth, bo(a, "recurse", false)) {
            (Some(d), _) => base += &format!(" -maxdepth {d}"),
            (None, false) => base += " -maxdepth 1",
            _ => {}
        }
        all_cmd += &format!("{base} -print0 2>/dev/null; ");
        let mut c = base;
        match ftype.as_str() {
            "file" => c += " -type f",
            "directory" => c += " -type d",
            "link" => c += " -type l",
            _ => {}
        }
        if let Some(sz) = st(a, "size") {
            let sz = sz.trim().to_lowercase();
            let (sign, rest) = match sz.strip_prefix('-') {
                Some(r) => ('-', r.to_string()),
                None => ('+', sz.trim_start_matches('+').to_string()),
            };
            let (num, unit) = rest.split_at(
                rest.find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(rest.len()),
            );
            let mult: i64 = match unit {
                "k" | "kb" => 1024,
                "m" | "mb" => 1024 * 1024,
                "g" | "gb" => 1024 * 1024 * 1024,
                "t" | "tb" => 1024_i64.pow(4),
                _ => 1,
            };
            let n = num.parse::<i64>().unwrap_or(0) * mult;
            c += " -type f";
            c += &if sign == '+' {
                format!(" -size +{}c", (n - 1).max(0))
            } else {
                format!(" -size -{}c", n + 1)
            };
        }
        if let Some(age) = st(a, "age") {
            let (neg, rest) = if let Some(r) = age.strip_prefix('-') {
                (true, r.to_string())
            } else {
                (false, age.clone())
            };
            let (n, unit) = rest.split_at(rest.len().saturating_sub(1));
            let secs: i64 = n.parse::<i64>().unwrap_or(0)
                * match unit {
                    "m" => 60,
                    "h" => 3600,
                    "d" => 86400,
                    "w" => 604800,
                    _ => 1,
                };
            let stamp = match st(a, "age_stamp").as_deref() {
                Some("atime") => "a",
                Some("ctime") => "c",
                _ => "m",
            };
            c += &format!(" -newer{stamp}t '-{secs} seconds'").replace(
                &format!(" -newer{stamp}t '-"),
                &if neg {
                    format!(" -newer{stamp}t '-")
                } else {
                    format!(" ! -newer{stamp}t '-")
                },
            );
        }
        c += " -print0";
        cmd += &format!("{c} 2>/dev/null; ");
    }
    let o = if cmd.is_empty() {
        Default::default()
    } else {
        ctx.conn.exec(&cmd)?
    };
    let mut examined = if all_cmd.is_empty() {
        0
    } else {
        ctx.conn
            .exec(&all_cmd)?
            .stdout
            .split('\0')
            .filter(|x| !x.is_empty())
            .count()
    };
    let re_list: Vec<regex::Regex> = patterns
        .iter()
        .filter_map(|p| {
            let pat = if use_regex {
                p.clone()
            } else {
                format!(
                    "^{}$",
                    regex::escape(p).replace("\\*", ".*").replace("\\?", ".")
                )
            };
            regex::Regex::new(&pat).ok()
        })
        .collect();
    let excl: Vec<regex::Regex> = list(a, "excludes")
        .iter()
        .filter_map(|p| {
            let pat = if use_regex {
                p.clone()
            } else {
                format!(
                    "^{}$",
                    regex::escape(p).replace("\\*", ".*").replace("\\?", ".")
                )
            };
            regex::Regex::new(&pat).ok()
        })
        .collect();
    let hidden = bo(a, "hidden", false);
    let mut cands: Vec<&str> = Vec::new();
    for p in o.stdout.split('\0').filter(|x| !x.is_empty()) {
        let base = p.rsplit('/').next().unwrap_or(p);
        if !hidden && base.starts_with('.') {
            continue;
        }
        if !re_list.is_empty() && !re_list.iter().any(|r| r.is_match(base)) {
            continue;
        }
        if excl.iter().any(|r| r.is_match(base)) {
            continue;
        }
        if let Some(c) = st(a, "contains")
            && (ftype != "file" || {
                // `read_whole_file: false` (default) uses re.match per line:
                // the pattern must match at the beginning of a line. With
                // `read_whole_file: true` re.search matches anywhere.
                let whole = bo(a, "read_whole_file", false);
                let pat = c.replace("\\s", "[[:space:]]");
                let pat = if whole { pat } else { format!("^({pat})") };
                ctx.conn
                    .exec(&format!("grep -qE {} {}", q(&pat), q(p)))
                    .map(|o| o.rc != 0)
            }?)
        {
            continue;
        }
        cands.push(p);
    }
    cands.sort();
    // one batched stat for every candidate
    let mut entries: Vec<Map<String, Value>> = Vec::new();
    if !cands.is_empty() {
        let l = if bo(a, "follow", false) { "-L " } else { "" };
        let list_arg = cands.iter().map(|p| q(p)).collect::<Vec<_>>().join(" ");
        let o = ctx.conn.exec(&format!(
            "stat {l}-c '%n\t%a\t%u\t%g\t%U\t%G\t%s\t%.9X\t%.9Y\t%.9Z\t%i\t%d\t%h\t%b\t%F\t%A' {list_arg} 2>/dev/null || stat {l}-f '%N\t%p\t%u\t%g\t%Su\t%Sg\t%z\t%a\t%m\t%c\t%i\t%d\t%l\t%b\t%HT\t%Sp' {list_arg}"
        ))?;
        for line in o.stdout.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 16 {
                continue;
            }
            let int = |i: usize| Value::from(f[i].parse::<i64>().unwrap_or(0));
            let flt = |i: usize| Value::from(f[i].parse::<f64>().unwrap_or(0.0));
            let perms: Vec<char> = f[15].chars().collect();
            let pb =
                |i: usize, set: &[char]| Value::Bool(perms.get(i).is_some_and(|c| set.contains(c)));
            let ft = f[14].to_lowercase();
            let ft = ft.as_str();
            let mut m = Map::new();
            m.insert("path".into(), f[0].into());
            m.insert("mode".into(), norm_mode(f[1]).into());
            m.insert("isdir".into(), (ft == "directory").into());
            m.insert("ischr".into(), ft.starts_with("character special").into());
            m.insert("isblk".into(), ft.starts_with("block special").into());
            m.insert("isreg".into(), ft.contains("regular").into());
            m.insert("isfifo".into(), (ft == "fifo").into());
            m.insert("islnk".into(), ft.contains("symbolic").into());
            m.insert("issock".into(), (ft == "socket").into());
            m.insert("uid".into(), int(2));
            m.insert("gid".into(), int(3));
            m.insert("size".into(), int(6));
            m.insert("inode".into(), int(10));
            m.insert("dev".into(), int(11));
            m.insert("nlink".into(), int(12));
            m.insert("atime".into(), flt(7));
            m.insert("mtime".into(), flt(8));
            m.insert("ctime".into(), flt(9));
            m.insert("gr_name".into(), f[5].into());
            m.insert("pw_name".into(), f[4].into());
            m.insert("wusr".into(), pb(2, &['w']));
            m.insert("rusr".into(), pb(1, &['r']));
            m.insert("xusr".into(), pb(3, &['x', 's']));
            m.insert("wgrp".into(), pb(5, &['w']));
            m.insert("rgrp".into(), pb(4, &['r']));
            m.insert("xgrp".into(), pb(6, &['x', 's']));
            m.insert("woth".into(), pb(8, &['w']));
            m.insert("roth".into(), pb(7, &['r']));
            m.insert("xoth".into(), pb(9, &['x', 't']));
            m.insert("isuid".into(), pb(3, &['s', 'S']));
            m.insert("isgid".into(), pb(6, &['s', 'S']));
            m.insert("blocks".into(), int(13));
            m.insert(
                "disk_usage_bytes".into(),
                (f[13].parse::<i64>().unwrap_or(0) * 512).into(),
            );
            entries.push(m);
        }
    }
    // permission filter: exact by default, otherwise any shared bit
    if let Some(mv) = a.get("mode").filter(|v| !v.is_null()) {
        let want = match mv {
            Value::String(s) => i64::from_str_radix(s.trim_start_matches("0o"), 8).ok(),
            Value::Number(n) => n
                .as_i64()
                .map(|d| i64::from_str_radix(&d.to_string(), 8).unwrap_or(d)),
            _ => None,
        };
        if let Some(want) = want {
            let exact = bo(a, "exact_mode", true);
            entries.retain(|e| {
                let have = e["mode"]
                    .as_str()
                    .and_then(|m| i64::from_str_radix(m, 8).ok())
                    .unwrap_or(0);
                if exact {
                    have == want
                } else {
                    have & want != 0
                }
            });
        }
    }
    let mut limited = false;
    if let Some(lim) = a.get("limit").and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
    }) && entries.len() as u64 > lim
    {
        entries.truncate(lim as usize);
        limited = true;
        examined = examined.min(lim as usize + 1);
    }
    if bo(a, "get_checksum", false) && !entries.is_empty() {
        let regs: Vec<String> = entries
            .iter()
            .filter(|e| e["isreg"] == Value::Bool(true))
            .filter_map(|e| e["path"].as_str().map(q))
            .collect();
        if !regs.is_empty() {
            let o = ctx.conn.exec(&format!(
                "sha1sum {l} 2>/dev/null || shasum {l}",
                l = regs.join(" ")
            ))?;
            let sums: std::collections::HashMap<String, String> = o
                .stdout
                .lines()
                .filter_map(|l| {
                    l.split_once(char::is_whitespace)
                        .map(|(h, p)| (p.trim_start_matches([' ', '*']).to_string(), h.to_string()))
                })
                .collect();
            for e in entries.iter_mut() {
                if let Some(h) = e["path"].as_str().and_then(|p| sums.get(p)) {
                    e.insert("checksum".into(), h.clone().into());
                }
            }
        }
    }
    let mut r = res(false);
    r.insert("matched".into(), entries.len().into());
    r.insert("examined".into(), examined.into());
    r.insert(
        "files".into(),
        Value::Array(entries.into_iter().map(Value::Object).collect()),
    );
    r.insert(
        "msg".into(),
        (if limited {
            "Limit of matches reached"
        } else if skipped.is_empty() {
            "All paths examined"
        } else {
            "Not all paths examined, check warnings for details"
        })
        .into(),
    );
    r.insert("skipped_paths".into(), Value::Object(skipped));
    Ok(r)
}
