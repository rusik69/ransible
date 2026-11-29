//! Built-in modules: net.
#![allow(unused_imports)]
use super::*;

pub(super) fn git(a: &Args, ctx: &Ctx) -> Result<Res> {
    let repo = st(a, "repo").ok_or_else(|| anyhow!("missing repo"))?;
    let dest = st(a, "dest").ok_or_else(|| anyhow!("missing dest"))?;
    let version = st(a, "version");
    let d = q(&dest);
    let sh = |cmd: &str| -> Result<crate::conn::Output> { ctx.conn.exec(cmd) };
    if sh(&format!("test -d {d}/.git"))?.rc != 0 {
        if !bo(a, "clone", true) {
            return Ok(fail("repository does not exist and clone=no"));
        }
        if !ctx.check {
            let mut cmd = String::from("git clone");
            if let Some(depth) = st(a, "depth") {
                cmd += &format!(" --depth {depth}");
            }
            if let Some(v) = &version {
                cmd += &format!(" -b {}", q(v));
            }
            let o = sh(&format!("{cmd} {} {d}", q(&repo)))?;
            if o.rc != 0 {
                return Ok(fail(format!("git clone failed: {}", o.stderr.trim())));
            }
        }
        return Ok(res(true));
    }
    if !bo(a, "update", true) {
        return Ok(res(false));
    }
    let before = sh(&format!("git -C {d} rev-parse HEAD"))?
        .stdout
        .trim()
        .to_string();
    if ctx.check {
        return Ok(res(false));
    }
    let o = sh(&format!("git -C {d} fetch --tags -q origin"))?;
    if o.rc != 0 {
        return Ok(fail(format!("git fetch failed: {}", o.stderr.trim())));
    }
    if let Some(v) = &version {
        let force = if bo(a, "force", false) { "-f " } else { "" };
        let o = sh(&format!("git -C {d} checkout -q {force}{}", q(v)))?;
        if o.rc != 0 {
            return Ok(fail(format!("git checkout failed: {}", o.stderr.trim())));
        }
    }
    let _ = sh(&format!(
        "git -C {d} merge --ff-only -q '@{{u}}' 2>/dev/null"
    ));
    let after = sh(&format!("git -C {d} rev-parse HEAD"))?
        .stdout
        .trim()
        .to_string();
    let mut r = res(before != after);
    r.insert("before".into(), before.into());
    r.insert("after".into(), after.into());
    Ok(r)
}

/// Result of one HTTP exchange performed with curl on the target.
struct Http {
    status: i64,
    reason: String,
    headers: Vec<(String, String)>,
    body: String,
    final_url: String,
    elapsed: i64,
    err: Option<String>,
}

/// Build the curl flags shared by `uri` and `get_url`.
fn curl_base(a: &Args, method: &str, default_timeout: &str) -> String {
    let mut cmd = format!(
        "curl -sS -X {} --max-time {}",
        q(method),
        st(a, "timeout").unwrap_or_else(|| default_timeout.into())
    );
    if !bo(a, "validate_certs", true) {
        cmd += " -k";
    }
    if !bo(a, "use_proxy", true) {
        cmd += " --noproxy '*'";
    }
    match st(a, "follow_redirects").as_deref() {
        Some("none") | Some("no") | Some("false") | Some("n") => {}
        _ => cmd += " -L",
    }
    let agent = st(a, "http_agent").unwrap_or_else(|| "ansible-httpget".into());
    cmd += &format!(" -A {}", q(&agent));
    if let Some(Value::Object(h)) = a.get("headers") {
        for (k, v) in h {
            cmd += &format!(
                " -H {}",
                q(&format!(
                    "{k}: {}",
                    v.as_str()
                        .map(String::from)
                        .unwrap_or_else(|| v.to_string())
                ))
            );
        }
    }
    if let (Some(u), Some(p)) = (
        st(a, "url_username").or(st(a, "user")),
        st(a, "url_password").or(st(a, "password")),
    ) {
        cmd += &format!(" -u {}", q(&format!("{u}:{p}")));
    }
    if let Some(c) = st(a, "client_cert") {
        cmd += &format!(" --cert {}", q(&c));
    }
    if let Some(k) = st(a, "client_key") {
        cmd += &format!(" --key {}", q(&k));
    }
    if let Some(c) = st(a, "ca_path") {
        cmd += &format!(" --cacert {}", q(&c));
    }
    if let Some(u) = st(a, "unix_socket") {
        cmd += &format!(" --unix-socket {}", q(&u));
    }
    cmd
}

/// Run a prepared curl command; the body goes to `body_to` (a path) or is returned inline.
fn http_exchange(
    ctx: &Ctx,
    base: &str,
    extra: &str,
    url: &str,
    stdin: Option<&[u8]>,
    body_to: Option<&str>,
) -> Result<Http> {
    let script = format!(
        "H=$(mktemp); B=$(mktemp); {base}{extra} -D \"$H\" -o {} -w '%{{http_code}}|%{{url_effective}}|%{{time_total}}' {} >\"$H.w\" 2>\"$H.e\"; rc=$?; \
         echo \"rc=$rc\"; cat \"$H.w\"; echo; echo ---HEAD---; cat \"$H\"; echo ---ERR---; cat \"$H.e\"; echo ---BODY---; {}; rm -f \"$H\" \"$H.w\" \"$H.e\" \"$B\"",
        body_to.map(q).unwrap_or_else(|| "\"$B\"".into()),
        q(url),
        if body_to.is_some() {
            "true"
        } else {
            "cat \"$B\""
        }
    );
    let o = match stdin {
        Some(d) => ctx.conn.exec_stdin(&script, d)?,
        None => ctx.conn.exec(&script)?,
    };
    let out = o.stdout;
    let (pre, rest) = out.split_once("---HEAD---\n").unwrap_or((&out, ""));
    let (head, rest) = rest.split_once("---ERR---\n").unwrap_or((rest, ""));
    let (err, body) = rest.split_once("---BODY---\n").unwrap_or((rest, ""));
    let mut pl = pre.lines();
    let rc: i64 = pl
        .next()
        .and_then(|l| l.strip_prefix("rc="))
        .and_then(|v| v.parse().ok())
        .unwrap_or(-1);
    let w = pl.next().unwrap_or("");
    let mut wp = w.splitn(3, '|');
    let code: i64 = wp.next().and_then(|c| c.parse().ok()).unwrap_or(0);
    let final_url = wp.next().unwrap_or("").to_string();
    let elapsed = wp
        .next()
        .and_then(|t| t.parse::<f64>().ok())
        .map(|t| t.round() as i64)
        .unwrap_or(0);
    // last header block (curl -L writes one per hop)
    let block = head
        .split("\r\n\r\n")
        .filter(|b| b.starts_with("HTTP/"))
        .last()
        .unwrap_or("");
    let mut bl = block.lines();
    let reason = bl
        .next()
        .map(|l| l.splitn(3, ' ').nth(2).unwrap_or("").trim().to_string())
        .unwrap_or_default();
    let headers: Vec<(String, String)> = bl
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| {
            (
                k.trim().to_lowercase().replace('-', "_"),
                v.trim().to_string(),
            )
        })
        .collect();
    let err = if rc != 0 {
        let e = err.trim();
        // map curl failures onto the urllib wording Ansible reports
        let msg = if rc == 7 || e.contains("Connection refused") {
            "<urlopen error [Errno 111] Connection refused>".to_string()
        } else if rc == 28 {
            "The read operation timed out".to_string()
        } else if rc == 6 {
            "<urlopen error [Errno -2] Name or service not known>".to_string()
        } else {
            e.to_string()
        };
        Some(msg)
    } else {
        None
    };
    Ok(Http {
        status: if rc != 0 && code == 0 { -1 } else { code },
        reason,
        headers,
        body: body.to_string(),
        final_url,
        elapsed,
        err,
    })
}

fn status_list(a: &Args) -> Vec<i64> {
    match a.get("status_code") {
        Some(Value::Array(v)) => v
            .iter()
            .filter_map(|x| {
                x.as_i64()
                    .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
            })
            .collect(),
        Some(v) => vec![
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                .unwrap_or(200),
        ],
        None => vec![200],
    }
}

pub(super) fn get_url(a: &Args, ctx: &Ctx) -> Result<Res> {
    let url = st(a, "url").ok_or_else(|| anyhow!("missing url"))?;
    let mut dest = st(a, "dest").ok_or_else(|| anyhow!("missing dest"))?;
    if ctx.conn.exec(&format!("test -d {}", q(&dest)))?.rc == 0 || dest.ends_with('/') {
        let name = url
            .split(['?', '#'])
            .next()
            .unwrap_or(&url)
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("download");
        dest = format!("{}/{name}", dest.trim_end_matches('/'));
    }
    let d = q(&dest);
    let exists = ctx.conn.exec(&format!("test -f {d}"))?.rc == 0;
    let force = bo(a, "force", false);
    let sha1_of = |p: &str| -> Option<String> {
        let o = ctx
            .conn
            .exec(&format!(
                "sha1sum {} 2>/dev/null || shasum -a 1 {}",
                q(p),
                q(p)
            ))
            .ok()?;
        o.stdout.split_whitespace().next().map(String::from)
    };
    let sum_dest = if exists { sha1_of(&dest) } else { None };
    let mut base = curl_base(a, "GET", "10");
    if !bo(a, "decompress", true) {
        base += "";
    }
    let tmp = format!("/tmp/ransible_get_url.{}", std::process::id());
    let t0 = std::time::Instant::now();
    let h = http_exchange(ctx, &base, "", &url, None, Some(&tmp))?;
    let _ = t0;
    let mut r = res(false);
    r.insert("url".into(), url.clone().into());
    r.insert("dest".into(), dest.clone().into());
    r.insert("elapsed".into(), h.elapsed.into());
    if h.err.is_some() || h.status >= 400 || h.status < 200 {
        r.insert("failed".into(), true.into());
        r.insert("msg".into(), "Request failed".into());
        r.insert("status_code".into(), h.status.into());
        let resp = match &h.err {
            Some(e) if h.status == -1 => format!("Request failed: {e}"),
            _ => format!("HTTP Error {}: {}", h.status, h.reason),
        };
        r.insert("response".into(), resp.into());
        let _ = ctx.conn.exec(&format!("rm -f {}", q(&tmp)));
        return Ok(r);
    }
    let sum_src = sha1_of(&tmp).unwrap_or_default();
    let len = ctx
        .conn
        .exec(&format!("stat -c %s {} 2>/dev/null", q(&tmp)))?
        .stdout
        .trim()
        .to_string();
    let content_len = h
        .headers
        .iter()
        .find(|(k, _)| k == "content_length")
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| "unknown".into());
    r.insert("src".into(), tmp.clone().into());
    r.insert("status_code".into(), h.status.into());
    r.insert("msg".into(), format!("OK ({content_len} bytes)").into());
    let _ = len;
    r.insert("checksum_src".into(), sum_src.clone().into());
    r.insert(
        "checksum_dest".into(),
        sum_dest.clone().map(Value::from).unwrap_or(Value::Null),
    );
    if let Some(cs) = st(a, "checksum").filter(|c| !c.is_empty()) {
        let (algo, want) = cs.split_once(':').unwrap_or(("sha1", cs.as_str()));
        let tool = match algo {
            "md5" => "md5sum",
            "sha1" => "sha1sum",
            "sha224" => "sha224sum",
            "sha256" => "sha256sum",
            "sha384" => "sha384sum",
            "sha512" => "sha512sum",
            _ => "sha256sum",
        };
        let got = ctx
            .conn
            .exec(&format!("{tool} {}", q(&tmp)))?
            .stdout
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string();
        if !got.eq_ignore_ascii_case(want) {
            r.insert("failed".into(), true.into());
            r.insert(
                "msg".into(),
                format!("The checksum for {tmp} did not match {want}; it was {got}.").into(),
            );
            r.remove("status_code");
            let _ = ctx.conn.exec(&format!("rm -f {}", q(&tmp)));
            return Ok(r);
        }
    }
    let differs = sum_dest.as_deref() != Some(sum_src.as_str());
    let mut changed = false;
    if (differs || (force && !exists)) && !ctx.check {
        let o = ctx.conn.exec(&format!(
            "mkdir -p \"$(dirname {d})\" && cp -f {} {d}",
            q(&tmp)
        ))?;
        if o.rc != 0 {
            let _ = ctx.conn.exec(&format!("rm -f {}", q(&tmp)));
            return Ok(fail(format!(
                "failed to copy {tmp} to {dest}: {}",
                o.stderr.trim()
            )));
        }
        changed = true;
    } else if differs {
        changed = true;
    }
    let _ = ctx.conn.exec(&format!("rm -f {}", q(&tmp)));
    let ac = if !ctx.check || exists {
        apply_attrs(a, ctx, &dest)?
    } else {
        false
    };
    changed |= ac;
    r.insert("changed".into(), changed.into());
    r.insert(
        "checksum_dest".into(),
        sha1_of(&dest).map(Value::from).unwrap_or(Value::Null),
    );
    if let Ok(o) = ctx
        .conn
        .exec(&format!("md5sum {d} 2>/dev/null || md5 -q {d}"))
        && let Some(m) = o.stdout.split_whitespace().next()
    {
        r.insert("md5sum".into(), m.to_string().into());
    }
    add_file_facts(ctx, &mut r, &dest);
    r.remove("path");
    Ok(r)
}

pub(super) fn uri(a: &Args, ctx: &Ctx) -> Result<Res> {
    let url = st(a, "url").ok_or_else(|| anyhow!("missing url"))?;
    let method = st(a, "method")
        .unwrap_or_else(|| "GET".into())
        .to_uppercase();
    // creates / removes
    if let Some(c) = st(a, "creates")
        && ctx.conn.exec(&format!("test -e {}", q(&c)))?.rc == 0
    {
        let mut r = res(false);
        let msg = format!("skipped, since {c} exists");
        r.insert("stdout".into(), msg.clone().into());
        r.insert("stdout_lines".into(), lines(&msg));
        return Ok(r);
    }
    if let Some(c) = st(a, "removes")
        && ctx.conn.exec(&format!("test -e {}", q(&c)))?.rc != 0
    {
        let mut r = res(false);
        let msg = format!("skipped, since {c} does not exist");
        r.insert("stdout".into(), msg.clone().into());
        r.insert("stdout_lines".into(), lines(&msg));
        return Ok(r);
    }
    let mut base = curl_base(a, &method, "30");
    let fmt = st(a, "body_format").unwrap_or_else(|| "raw".into());
    let enc = |s: &str| -> String {
        let mut o = String::new();
        for b in s.bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                o.push(b as char);
            } else if b == b' ' {
                o.push('+');
            } else {
                o += &format!("%{b:02X}");
            }
        }
        o
    };
    let mut extra = String::new();
    let mut body: Option<Vec<u8>> = None;
    if fmt == "form-multipart" {
        if let Some(Value::Object(m)) = a.get("body") {
            for (k, v) in m {
                match v {
                    Value::Object(o) => {
                        if let Some(f) = o.get("filename").and_then(|f| f.as_str()) {
                            let ct = o
                                .get("mime_type")
                                .and_then(|c| c.as_str())
                                .map(|c| format!(";type={c}"))
                                .unwrap_or_default();
                            extra += &format!(" -F {}", q(&format!("{k}=@{f}{ct}")));
                        } else if let Some(c) = o.get("content").and_then(|c| c.as_str()) {
                            extra += &format!(" -F {}", q(&format!("{k}={c}")));
                        }
                    }
                    other => {
                        let s = other
                            .as_str()
                            .map(String::from)
                            .unwrap_or_else(|| other.to_string());
                        extra += &format!(" -F {}", q(&format!("{k}={s}")));
                    }
                }
            }
        }
    } else {
        body = if let Some(b) = a.get("body") {
            Some(match (fmt.as_str(), b) {
                ("form-urlencoded", Value::Object(m)) => m
                    .iter()
                    .map(|(k, v)| {
                        format!(
                            "{}={}",
                            enc(k),
                            enc(&v
                                .as_str()
                                .map(String::from)
                                .unwrap_or_else(|| v.to_string()))
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("&")
                    .into_bytes(),
                ("form-urlencoded", Value::Array(l)) => l
                    .iter()
                    .filter_map(|p| p.as_array())
                    .filter(|p| p.len() == 2)
                    .map(|p| {
                        format!(
                            "{}={}",
                            enc(p[0].as_str().unwrap_or("")),
                            enc(p[1].as_str().unwrap_or(""))
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("&")
                    .into_bytes(),
                (_, Value::String(s)) => s.clone().into_bytes(),
                (_, other) => serde_json::to_vec(other).unwrap_or_default(),
            })
        } else if let Some(src) = st(a, "src") {
            ctx.conn
                .exec(&format!("cat {}", q(&src)))
                .ok()
                .map(|o| o.stdout.into_bytes())
        } else {
            None
        };
        let have_ct = matches!(a.get("headers"), Some(Value::Object(h)) if h.keys().any(|k| k.eq_ignore_ascii_case("content-type")));
        if !have_ct {
            match fmt.as_str() {
                "json" => base += " -H 'Content-Type: application/json'",
                "form-urlencoded" => {
                    base += " -H 'Content-Type: application/x-www-form-urlencoded'"
                }
                _ => {}
            }
        }
        if body.is_some() {
            extra += " --data-binary @-";
        }
    }
    if method == "HEAD" {
        base += " -I";
    }
    if ctx.check && method != "GET" && method != "HEAD" {
        return Ok(res(false));
    }
    let dest = st(a, "dest");
    let tmpdest = format!("/tmp/ransible_uri.{}", std::process::id());
    let h = http_exchange(
        ctx,
        &base,
        &extra,
        &url,
        body.as_deref(),
        dest.as_ref().map(|_| tmpdest.as_str()),
    )?;
    let ok_codes = status_list(a);
    let mut r = res(false);
    r.insert("url".into(), url.clone().into());
    r.insert("elapsed".into(), h.elapsed.into());
    r.insert("status".into(), h.status.into());
    r.insert(
        "redirected".into(),
        (h.final_url.trim_end_matches('/') != url.trim_end_matches('/')
            && !h.final_url.is_empty()
            && h.err.is_none())
        .into(),
    );
    let success = (200..300).contains(&h.status);
    let msg = match &h.err {
        Some(e) => format!("Request failed: {e}"),
        None if success => {
            let len = h
                .headers
                .iter()
                .find(|(k, _)| k == "content_length")
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| "unknown".into());
            format!("OK ({len} bytes)")
        }
        None => format!("HTTP Error {}: {}", h.status, h.reason),
    };
    if h.err.is_none() {
        for (k, v) in &h.headers {
            if k == "set_cookie" {
                continue;
            }
            r.insert(k.clone(), v.clone().into());
        }
        let ctype = h
            .headers
            .iter()
            .find(|(k, _)| k == "content_type")
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        let is_json = ctype.contains("json");
        let content = &h.body;
        if is_json && let Ok(j) = serde_json::from_str::<Value>(content) {
            r.insert("json".into(), j);
        }
        if success {
            let mut cookies = Map::new();
            for (k, v) in h.headers.iter().filter(|(k, _)| k == "set_cookie") {
                let _ = k;
                if let Some((n, val)) = v.split(';').next().and_then(|c| c.split_once('=')) {
                    cookies.insert(n.trim().into(), val.trim().into());
                }
            }
            let cs = cookies
                .iter()
                .map(|(k, v)| format!("{k}={}", v.as_str().unwrap_or("")))
                .collect::<Vec<_>>()
                .join("; ");
            r.insert("cookies".into(), Value::Object(cookies));
            r.insert("cookies_string".into(), cs.into());
        } else if !is_json {
            r.insert("body".into(), content.clone().into());
        }
        if bo(a, "return_content", false) && dest.is_none() && method != "HEAD" {
            r.insert("content".into(), content.clone().into());
        }
        if !r.contains_key("content_length") && method != "HEAD" {
            // urllib reports it only when sent by the server
        }
    }
    r.insert("msg".into(), msg.clone().into());
    let ok = ok_codes.contains(&h.status);
    if !ok {
        r.insert("failed".into(), true.into());
        r.insert(
            "msg".into(),
            format!("Status code was {} and not {:?}: {msg}", h.status, ok_codes).into(),
        );
        if let Some(Value::String(m)) = r.get("msg").cloned() {
            r.insert("msg".into(), m.into());
        }
        let _ = ctx.conn.exec(&format!("rm -f {}", q(&tmpdest)));
        return Ok(r);
    }
    if let Some(d) = dest
        && !ctx.check
        && success
    {
        let o = ctx.conn.exec(&format!(
            "cp -f {} {} && rm -f {}",
            q(&tmpdest),
            q(&d),
            q(&tmpdest)
        ))?;
        if o.rc != 0 {
            return Ok(fail(format!("could not write {d}: {}", o.stderr.trim())));
        }
        let ac = apply_attrs(a, ctx, &d)?;
        let _ = ac;
        r.insert("changed".into(), true.into());
        add_file_facts(ctx, &mut r, &d);
        r.insert("path".into(), d.into());
        r.remove("dest");
        r.remove("cookies");
        r.remove("cookies_string");
        r.remove("json");
        r.insert("cookies".into(), Value::Object(Map::new()));
        r.insert("cookies_string".into(), "".into());
    }
    Ok(r)
}

pub(super) fn fetch(a: &Args, ctx: &Ctx) -> Result<Res> {
    let src = st(a, "src").ok_or_else(|| anyhow!("missing src"))?;
    let dest = st(a, "dest").ok_or_else(|| anyhow!("missing dest"))?;
    let flat = bo(a, "flat", false);
    let local = if flat {
        dest.clone()
    } else {
        format!(
            "{}/{}/{}",
            dest.trim_end_matches('/'),
            ctx.host,
            src.trim_start_matches('/')
        )
    };
    let local = if flat && dest.ends_with('/') {
        format!("{dest}{}", src.rsplit('/').next().unwrap_or("file"))
    } else {
        local
    };
    if ctx.conn.exec(&format!("test -d {}", q(&src)))?.rc == 0 {
        let mut r = fail("remote file is a directory, fetch cannot work on directories");
        r.insert("changed".into(), false.into());
        return Ok(r);
    }
    let Some(data) = ctx.conn.get_bytes(&src)? else {
        let msg = "the remote file does not exist, not transferring, ignored";
        if bo(a, "fail_on_missing", true) {
            return Ok(fail(msg));
        }
        let mut r = res(false);
        r.insert("file".into(), src.into());
        r.insert("msg".into(), msg.into());
        return Ok(r);
    };
    use md5::{Digest as _, Md5};
    use sha1::Sha1;
    let sum = hex::encode(Sha1::digest(&data));
    let md5 = hex::encode(Md5::digest(&data));
    let changed = std::fs::read(&local).ok().as_deref() != Some(&data[..]);
    if changed && !ctx.check {
        if let Some(p) = Path::new(&local).parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(&local, &data)?;
    }
    let mut r = res(changed);
    r.insert("checksum".into(), sum.clone().into());
    r.insert("dest".into(), local.into());
    r.insert("file".into(), src.into());
    r.insert("md5sum".into(), md5.into());
    if changed {
        if bo(a, "validate_checksum", true) {
            r.insert("remote_checksum".into(), sum.into());
        }
        r.insert("remote_md5sum".into(), Value::Null);
    }
    Ok(r)
}

pub(super) fn synchronize(a: &Args, ctx: &Ctx) -> Result<Res> {
    let src = st(a, "src").ok_or_else(|| anyhow!("missing src"))?;
    let dest = st(a, "dest").ok_or_else(|| anyhow!("missing dest"))?;
    let pull = st(a, "mode").as_deref() == Some("pull");
    let mut cmd = std::process::Command::new("rsync");
    cmd.arg("--itemize-changes");
    cmd.arg(if bo(a, "archive", true) {
        "-a"
    } else if bo(a, "recursive", true) {
        "-r"
    } else {
        "-d"
    });
    if bo(a, "delete", false) {
        cmd.arg("--delete");
    }
    if bo(a, "compress", true) {
        cmd.arg("-z");
    }
    if ctx.check {
        cmd.arg("-n");
    }
    if let Some(Value::Array(ex)) = a.get("rsync_opts") {
        for e in ex {
            if let Some(s) = e.as_str() {
                cmd.arg(s);
            }
        }
    }
    if let Some(Value::Array(ex)) = a.get("exclude").or(a.get("rsync_exclude")) {
        for e in ex {
            if let Some(s) = e.as_str() {
                cmd.arg(format!("--exclude={s}"));
            }
        }
    }
    if !ctx.conn.local {
        let mut e = String::from("ssh -o BatchMode=yes -o StrictHostKeyChecking=accept-new");
        if let Some(p) = ctx.conn.port {
            e += &format!(" -p {p}");
        }
        if let Some(k) = &ctx.conn.key {
            e += &format!(" -i {}", q(k));
        }
        cmd.args(["-e", &e]);
    }
    let remote = |p: &str| {
        if ctx.conn.local {
            p.to_string()
        } else {
            match &ctx.conn.user {
                Some(u) => format!("{u}@{}:{p}", ctx.conn.host),
                None => format!("{}:{p}", ctx.conn.host),
            }
        }
    };
    let (s, d) = if pull {
        (remote(&src), dest)
    } else {
        let p = if Path::new(&src).is_absolute() {
            src.clone()
        } else {
            ctx.play_dir.join(&src).display().to_string()
        };
        let p = if src.ends_with('/') && !p.ends_with('/') {
            format!("{p}/")
        } else {
            p
        };
        (p, remote(&dest))
    };
    cmd.arg(s).arg(d);
    let o = cmd
        .output()
        .map_err(|e| anyhow!("failed to run rsync: {e}"))?;
    if !o.status.success() {
        return Ok(fail(String::from_utf8_lossy(&o.stderr).trim().to_string()));
    }
    let out = String::from_utf8_lossy(&o.stdout);
    let changed = out.lines().any(|l| {
        l.len() > 11
            && !l.starts_with(".d")
            && !l.starts_with("sending")
            && !l.starts_with("total")
            && !l.starts_with("sent")
    });
    let mut r = res(changed);
    r.insert("stdout_lines".into(), lines(&out));
    let _ = json!(null);
    Ok(r)
}
