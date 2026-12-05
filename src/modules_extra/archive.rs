//! Built-in modules: archive.
#![allow(unused_imports)]
use super::*;
use crate::modules::find_src;

// ---------- assemble / archive ----------

pub(super) fn assemble(a: &Args, ctx: &Ctx) -> Result<Res> {
    let src = st(a, "src").ok_or_else(|| anyhow!("missing required arguments: src"))?;
    let dest = st(a, "dest").ok_or_else(|| anyhow!("missing required arguments: dest"))?;
    let re = match st(a, "regexp") {
        Some(r) => match regex::Regex::new(&r) {
            Ok(r) => Some(r),
            Err(e) => {
                return Ok(fail(format!(
                    "Invalid Regexp ({e}) in \"{}\"",
                    st(a, "regexp").unwrap_or_default()
                )));
            }
        },
        None => None,
    };
    if let Some(v) = st(a, "validate")
        && !v.contains("%s")
    {
        return Ok(fail(format!("validate must contain %s: {v}")));
    }
    let remote = bo(a, "remote_src", true);
    let delim = st(a, "delimiter")
        // escape sequences such as \n are interpreted (codecs.escape_decode)
        .map(|d| d.replace("\\n", "\n").replace("\\t", "\t"));
    let ignore_hidden = bo(a, "ignore_hidden", false);
    // list the fragment directory
    let mut frags: Vec<(String, Vec<u8>)> = vec![];
    if remote {
        if run_sh(ctx, &format!("test -e {}", q(&src)))?.rc != 0 {
            return Ok(fail(format!("Source ({src}) does not exist")));
        }
        if run_sh(ctx, &format!("test -d {}", q(&src)))?.rc != 0 {
            return Ok(fail(format!("Source ({src}) is not a directory")));
        }
        let names = run_sh(ctx, &format!("ls -A1 {} | LC_ALL=C sort", q(&src)))?;
        for f in names.stdout.lines() {
            let path = format!("{}/{f}", src.trim_end_matches('/'));
            if run_sh(ctx, &format!("test -f {}", q(&path)))?.rc != 0 {
                continue;
            }
            if let Some(b) = ctx.conn.get_bytes(&path)? {
                frags.push((f.to_string(), b));
            }
        }
    } else {
        let dir = find_src(ctx, "files", &src)?;
        if !dir.exists() {
            return Ok(fail(format!("Source ({src}) does not exist")));
        }
        if !dir.is_dir() {
            return Ok(fail(format!("Source ({src}) is not a directory")));
        }
        let mut names: Vec<_> = std::fs::read_dir(&dir)?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for f in names {
            let p = dir.join(&f);
            if p.is_file() {
                frags.push((f, crate::vault::read_file(&p)?));
            }
        }
    }
    let mut out: Vec<u8> = vec![];
    let (mut delimit_me, mut add_newline) = (false, false);
    for (name, content) in &frags {
        if re.as_ref().is_some_and(|r| !r.is_match(name)) {
            continue;
        }
        if ignore_hidden && name.starts_with('.') {
            continue;
        }
        if add_newline {
            out.push(b'\n');
        }
        if delimit_me && let Some(d) = delim.as_deref().filter(|d| !d.is_empty()) {
            out.extend(d.as_bytes());
            if !d.ends_with('\n') {
                out.push(b'\n');
            }
        }
        out.extend(content);
        delimit_me = true;
        add_newline = !content.ends_with(b"\n");
    }
    // validate before installing
    if let Some(v) = st(a, "validate") {
        let tmp = format!("/tmp/ransible-assemble.{}", std::process::id());
        ctx.conn.put(&tmp, &out, None)?;
        let o = run_sh(ctx, &v.replace("%s", &q(&tmp)))?;
        let _ = run_sh(ctx, &format!("rm -f {}", q(&tmp)));
        if o.rc != 0 {
            return Ok(fail(format!(
                "failed to validate: rc:{} error:{}",
                o.rc,
                o.stderr.trim()
            )));
        }
    }
    let mut r = put_content(a, ctx, &dest, &out)?;
    r.shift_remove("diff");
    r.shift_remove("path");
    if r.get("failed").and_then(|v| v.as_bool()) != Some(true) {
        r.insert("msg".into(), "OK".into());
        r.insert("src".into(), src.into());
    }
    Ok(r)
}

/// community.general.archive `is_archive()`: extension check on the basename.
fn archive_name(p: &str) -> bool {
    let base = p.rsplit('/').next().unwrap_or(p).to_ascii_lowercase();
    [
        ".tar", ".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tgz", ".tbz2", ".tzst", ".zip",
    ]
    .iter()
    .any(|e| base.ends_with(e))
}

pub(super) fn archive(a: &Args, ctx: &Ctx) -> Result<Res> {
    let paths = list(a, "path");
    let dest = st(a, "dest").ok_or_else(|| anyhow!("missing required arguments: dest"))?;
    let fmt = st(a, "format").unwrap_or_else(|| "gz".into());
    let force = bo(a, "force", true);
    let expand = |p: &str| -> Result<Vec<String>> {
        if p.contains(['*', '?', '[']) {
            let o = run_sh(ctx, &format!("ls -d {p} 2>/dev/null"))?;
            Ok(o.stdout.lines().map(String::from).collect())
        } else {
            Ok(vec![p.to_string()])
        }
    };
    let mut expanded: Vec<String> = vec![];
    for p in &paths {
        for e in expand(p)? {
            if !expanded.contains(&e) {
                expanded.push(e);
            }
        }
    }
    let mut excluded: Vec<String> = vec![];
    for p in list(a, "exclude_path") {
        for e in expand(&p)? {
            excluded.push(e);
        }
    }
    let exists =
        |p: &str| -> Result<bool> { Ok(run_sh(ctx, &format!("test -e {}", q(p)))?.rc == 0) };
    let mut missing = vec![];
    let mut present: Vec<String> = vec![];
    for e in expanded.iter().filter(|e| !excluded.contains(e)) {
        if exists(e)? {
            present.push(e.clone());
        } else {
            missing.push(e.clone());
        }
    }
    let mut r = res(false);
    let json_list = |v: &[String]| Value::Array(v.iter().cloned().map(Value::String).collect());
    // archive root: parent of a single path, otherwise the common directory
    let parent = |p: &str| -> String {
        match p.trim_end_matches('/').rsplit_once('/') {
            Some(("", _)) => "/".to_string(),
            Some((d, _)) => d.to_string(),
            None => ".".to_string(),
        }
    };
    let root = match present.as_slice() {
        [] => "/".to_string(),
        [one] => parent(one),
        many => {
            let mut common: Vec<&str> = many[0].split('/').collect();
            for p in &many[1..] {
                let parts: Vec<&str> = p.split('/').collect();
                let n = common
                    .iter()
                    .zip(parts.iter())
                    .take_while(|(x, y)| x == y)
                    .count();
                common.truncate(n);
            }
            let c = common.join("/");
            if c.is_empty() { "/".to_string() } else { c }
        }
    };
    let arcroot = if root.ends_with('/') {
        root.clone()
    } else {
        format!("{root}/")
    };
    let single_file =
        present.len() == 1 && run_sh(ctx, &format!("test -f {}", q(&present[0])))?.rc == 0;
    let compress_only = single_file && matches!(fmt.as_str(), "gz" | "bz2" | "xz");
    // `archived`: directories first, then files, then recursion (os.walk order)
    let mut archived: Vec<String> = vec![];
    fn walk(ctx: &Ctx, dir: &str, dirs_too: bool, out: &mut Vec<String>) {
        let ls = |flag: &str| -> Vec<String> {
            run_sh(
                ctx,
                &format!("cd {} && find . -maxdepth 1 -mindepth 1 {flag} 2>/dev/null | sed 's|^\\./||' | sort", q(dir)),
            )
            .map(|o| o.stdout.lines().map(String::from).collect())
            .unwrap_or_default()
        };
        let (dirs, files) = (ls("-type d"), ls("! -type d"));
        for d in &dirs {
            if dirs_too {
                out.push(format!("{}/{d}", dir.trim_end_matches('/')));
            }
        }
        for f in &files {
            out.push(format!("{}/{f}", dir.trim_end_matches('/')));
        }
        for d in &dirs {
            walk(
                ctx,
                &format!("{}/{d}", dir.trim_end_matches('/')),
                dirs_too,
                out,
            );
        }
    }
    for p in &present {
        if run_sh(ctx, &format!("test -d {}", q(p)))?.rc == 0 {
            walk(ctx, p, fmt != "zip", &mut archived);
        } else {
            archived.push(p.clone());
        }
    }
    r.insert("archived".into(), json_list(&archived));
    r.insert("arcroot".into(), arcroot.clone().into());
    r.insert("dest".into(), dest.clone().into());
    r.insert(
        "dest_state".into(),
        if compress_only { "compress" } else { "archive" }.into(),
    );
    r.insert("expanded_exclude_paths".into(), json_list(&excluded));
    r.insert("expanded_paths".into(), json_list(&expanded));
    r.insert("missing".into(), json_list(&missing));
    let dest_exists = exists(&dest)?;
    // an existing archive is up to date when its content equals the sources' content
    let stale = if dest_exists {
        let same = if compress_only {
            let tool = match fmt.as_str() {
                "bz2" => "bzip2",
                "xz" => "xz",
                _ => "gzip",
            };
            run_sh(
                ctx,
                &format!(
                    "{tool} -dc {} 2>/dev/null | cmp -s - {}",
                    q(&dest),
                    q(&present[0])
                ),
            )
            .map(|o| o.rc == 0)
            .unwrap_or(false)
        } else {
            let tmp = run_sh(ctx, "mktemp -d /tmp/.ransible-archive.XXXXXX")?
                .stdout
                .trim()
                .to_string();
            let extract = match fmt.as_str() {
                "zip" => format!("unzip -o -q {} -d {}", q(&dest), q(&tmp)),
                "tar" => format!("tar -xf {} -C {}", q(&dest), q(&tmp)),
                "bz2" => format!("tar -xjf {} -C {}", q(&dest), q(&tmp)),
                "xz" => format!("tar -xJf {} -C {}", q(&dest), q(&tmp)),
                _ => format!("tar -xzf {} -C {}", q(&dest), q(&tmp)),
            };
            let ok = run_sh(
                ctx,
                &format!(
                    "{extract} 2>/dev/null && {files}",
                    files = archived
                        .iter()
                        .map(|f| {
                            let rel = f
                                .strip_prefix(&arcroot)
                                .unwrap_or(f.trim_start_matches('/'));
                            format!(
                                "{{ [ -d {src} ] || cmp -s {src} {tmp}/{rel}; }}",
                                src = q(f),
                                tmp = q(&tmp),
                                rel = q(rel).trim_matches('\'')
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" && ")
                        .replace("&& &&", "&&"),
                ),
            )
            .map(|o| o.rc == 0)
            .unwrap_or(false);
            let _ = run_sh(ctx, &format!("rm -rf {}", q(&tmp)));
            ok
        };
        !same
    } else {
        true
    };
    let removing = bo(a, "remove", false);
    if present.is_empty() {
        // community.general.archive fails only when the expanded path list itself
        // is empty (no input paths, everything excluded, or no glob matches);
        // literal paths that do not exist merely land in `missing` and the module
        // exits changed=false.
        if expanded.is_empty() || expanded.iter().all(|p| excluded.contains(p)) {
            return Ok(fail("Error, no source paths were found"));
        }
        // dest_state describes the untouched destination: "absent" when it does
        // not exist, else "archive"/"compress" by extension (is_archive).
        let ds = if dest_exists {
            if archive_name(&dest) {
                "archive"
            } else {
                "compress"
            }
        } else {
            "absent"
        };
        r.insert("dest_state".into(), ds.into());
        if dest_exists {
            // ansible-core 2.22 add_path_info supplements results carrying a
            // path/dest key with file facts when the file exists.
            crate::modules::add_file_facts(ctx, &mut r, &dest);
            r.remove("path");
        }
        return Ok(r);
    }
    let changed = !dest_exists || (stale && force);
    if changed && !ctx.check {
        let rels: Vec<String> = present
            .iter()
            .map(|p| {
                p.strip_prefix(&arcroot)
                    .or_else(|| {
                        p.strip_prefix(root.as_str())
                            .map(|x| x.trim_start_matches('/'))
                    })
                    .unwrap_or(p)
                    .to_string()
            })
            .map(|x| if x.is_empty() { ".".to_string() } else { x })
            .collect();
        let srcs = rels.iter().map(|p| q(p)).collect::<Vec<_>>().join(" ");
        let cd = format!("cd {} &&", q(&root));
        // tar members: every archived entry (dirs and files) but not the top directory itself
        let members: Vec<String> = archived
            .iter()
            .map(|p| {
                p.strip_prefix(&arcroot)
                    .unwrap_or(p.trim_start_matches('/'))
                    .to_string()
            })
            .collect();
        let tmem = members.iter().map(|p| q(p)).collect::<Vec<_>>().join(" ");
        let cmd = if compress_only {
            let tool = match fmt.as_str() {
                "bz2" => "bzip2",
                "xz" => "xz",
                _ => "gzip",
            };
            format!("{tool} -c {} > {}", q(&present[0]), q(&dest))
        } else {
            match fmt.as_str() {
                "zip" => format!("{cd} rm -f {d} && zip -qr {d} {srcs}", d = q(&dest)),
                "tar" => format!("{cd} tar --no-recursion -cf {} {tmem}", q(&dest)),
                "bz2" => format!("{cd} tar --no-recursion -cjf {} {tmem}", q(&dest)),
                "xz" => format!("{cd} tar --no-recursion -cJf {} {tmem}", q(&dest)),
                _ => format!("{cd} tar --no-recursion -czf {} {tmem}", q(&dest)),
            }
        };
        if let Some(f) = ok_or_fail(run_sh(ctx, &cmd)?, "archive") {
            return Ok(f);
        }
    }
    if removing && !ctx.check && changed {
        for p in &present {
            let _ = run_sh(ctx, &format!("rm -rf {}", q(p)));
        }
    }
    let attrs_changed = apply_attrs(a, ctx, &dest)?;
    r.insert("changed".into(), (changed || attrs_changed).into());
    if !ctx.check || dest_exists {
        crate::modules::add_file_facts(ctx, &mut r, &dest);
        r.remove("path");
        r.insert("state".into(), "file".into());
    }
    Ok(r)
}
