//! Built-in modules: control.
#![allow(unused_imports)]
use super::*;

pub(super) fn debug(a: &Args, ctx: &Ctx) -> Result<Res> {
    let mut r = res(false);
    let need = a
        .get("verbosity")
        .and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        })
        .unwrap_or(0);
    let have = ctx
        .vars
        .get("ansible_verbosity")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    if need > have {
        r.insert("skipped".into(), true.into());
        r.insert(
            "skipped_reason".into(),
            "Verbosity threshold not met.".into(),
        );
        // ansible-core 2.22 also reports the reason through `msg`
        r.insert("msg".into(), "Verbosity threshold not met.".into());
        r.insert("failed".into(), false.into());
        return Ok(r);
    }
    if let Some(v) = st(a, "var") {
        let expr = format!("{{{{ {v} }}}}");
        let val = ctx.templar.render_str(&expr, ctx.vars).unwrap_or_else(|_| {
            Value::String(format!(
                "<< error 1 - '{}' is undefined >>",
                v.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .next()
                    .unwrap_or(&v)
            ))
        });
        r.insert(v, val);
    } else {
        r.insert(
            "msg".into(),
            a.get("msg")
                .cloned()
                .unwrap_or_else(|| "Hello world!".into()),
        );
    }
    // real debug results carry `_ansible_verbose_always` (displayed expanded); stripped
    // from registered results / callback output where real strips it
    r.insert("_ansible_verbose_always".into(), true.into());
    Ok(r)
}

pub(super) fn assert_mod(a: &Args, ctx: &Ctx) -> Result<Res> {
    let conds: Vec<String> = match a.get("that") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Bool(b)) => vec![b.to_string()],
        Some(Value::Array(v)) => v
            .iter()
            .filter_map(|x| match x {
                Value::String(s) => Some(s.clone()),
                Value::Bool(b) => Some(b.to_string()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .collect(),
        _ => bail!("assert requires 'that'"),
    };
    for c in &conds {
        let ok = match ctx.templar.eval_bool(c, ctx.vars) {
            Ok(b) => b,
            Err(e) if format!("{e}").contains("undefined variable") => {
                return Ok(fail(format!(
                    "Task failed: Error while evaluating conditional: '{c}' is undefined"
                )));
            }
            Err(e) => return Err(e),
        };
        if !ok {
            let mut r = fail("");
            r.insert(
                "msg".into(),
                a.get("fail_msg")
                    .or_else(|| a.get("msg"))
                    .cloned()
                    .unwrap_or_else(|| "Assertion failed".into()),
            );
            // Ansible reports the failing condition as written (a bare `false` stays a boolean)
            let orig = match c.as_str() {
                "true" if matches!(a.get("that"), Some(Value::Bool(_)) | Some(Value::Array(_))) => {
                    Value::Bool(true)
                }
                "false"
                    if matches!(a.get("that"), Some(Value::Bool(_)) | Some(Value::Array(_))) =>
                {
                    Value::Bool(false)
                }
                _ => Value::String(c.clone()),
            };
            r.insert("assertion".into(), orig);
            r.insert("evaluated_to".into(), false.into());
            if !bo(a, "quiet", false) {
                r.insert("_ansible_verbose_always".into(), true.into());
            }
            return Ok(r);
        }
    }
    let mut r = res(false);
    // `quiet: true` leaves the result without a message (and the callback silent)
    if !bo(a, "quiet", false) {
        r.insert("_ansible_verbose_always".into(), true.into());
        r.insert(
            "msg".into(),
            st_any(a, &["success_msg", "msg"])
                .unwrap_or_else(|| "All assertions passed".into())
                .into(),
        );
    }
    Ok(r)
}

pub(super) fn wait_for(a: &Args, ctx: &Ctx) -> Result<Res> {
    use std::time::{Duration, Instant};
    let num = |k: &str, d: f64| {
        a.get(k)
            .and_then(|v| {
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
            .unwrap_or(d)
    };
    let timeout = num("timeout", 300.0);
    let start = Instant::now();
    let delay = num("delay", 0.0);
    if delay > 0.0 {
        std::thread::sleep(Duration::from_secs_f64(delay));
    }
    let state = st(a, "state").unwrap_or_else(|| "started".into());
    let sleep = Duration::from_secs_f64(num("sleep", 1.0));
    let connect_timeout = num("connect_timeout", 5.0).max(1.0) as u64;
    let host = st(a, "host").unwrap_or_else(|| "127.0.0.1".into());
    let port = a.get("port").and_then(|p| {
        p.as_u64()
            .or_else(|| p.as_str().and_then(|s| s.parse().ok()))
    });
    let path = st(a, "path");
    let search = st(a, "search_regex");
    let re = search
        .as_deref()
        .map(|r| {
            regex::RegexBuilder::new(r)
                .multi_line(true)
                .dot_matches_new_line(true)
                .build()
        })
        .transpose()
        .map_err(|e| anyhow!("bad search_regex: {e}"))?;
    let mut groups: Vec<Value> = vec![];
    let mut groupdict = Map::new();
    let mut found_mode = false;
    // one probe; returns whether the awaited condition holds
    let probe = |groups: &mut Vec<Value>, groupdict: &mut Map<String, Value>| -> Result<bool> {
        if let Some(port) = port {
            let (connected, banner) = if ctx.conn.local {
                use std::io::Read;
                use std::net::{TcpStream, ToSocketAddrs};
                match format!("{host}:{port}")
                    .to_socket_addrs()
                    .ok()
                    .and_then(|mut it| it.next())
                    .and_then(|ad| {
                        TcpStream::connect_timeout(&ad, Duration::from_secs(connect_timeout)).ok()
                    }) {
                    Some(mut sock) => {
                        let mut buf = String::new();
                        if re.is_some() {
                            let _ = sock.set_read_timeout(Some(Duration::from_secs(1)));
                            let mut b = [0u8; 4096];
                            if let Ok(n) = sock.read(&mut b) {
                                buf = String::from_utf8_lossy(&b[..n]).into_owned();
                            }
                        }
                        (true, buf)
                    }
                    None => (false, String::new()),
                }
            } else {
                let o = ctx.conn.exec(&format!(
                    "timeout {connect_timeout} bash -c 'exec 3<>/dev/tcp/{host}/{port} && timeout 1 cat <&3' 2>/dev/null; echo \"__rc=$?\""
                ))?;
                // rc 124: connected, banner read timed out
                let ok = o.stdout.contains("__rc=0") || o.stdout.contains("__rc=124");
                (ok, o.stdout.split("__rc=").next().unwrap_or("").to_string())
            };
            if state == "stopped" || state == "absent" {
                return Ok(!connected);
            }
            if state == "drained" {
                if !connected {
                    return Ok(true);
                }
                // no remaining connections in the active states (minus excluded peers)
                let states = {
                    let l = list(a, "active_connection_states");
                    if l.is_empty() {
                        "ESTABLISHED FIN_WAIT1 FIN_WAIT2 SYN_RECV SYN_SENT TIME_WAIT".to_string()
                    } else {
                        l.join(" ")
                    }
                };
                let excl = list(a, "exclude_hosts").join("|");
                let o = ctx.conn.exec(&format!(
                    "ss -tan 2>/dev/null | awk -v p=':{port}$' -v s=' {states} ' -v x={x} 'NR>1 && $4 ~ p && index(s, \" \" $1 \" \") && !(x != \"\" && $5 ~ (\"^(\" x \"):\")) {{c++}} END{{print c+0}}'",
                    x = q(&excl)
                ))?;
                return Ok(o.stdout.trim() == "0");
            }
            if !connected {
                return Ok(false);
            }
            if let Some(re) = &re {
                return Ok(match_into(re, &banner, groups, groupdict));
            }
            return Ok(true);
        }
        if let Some(p) = &path {
            let ex = ctx.conn.exec(&format!("test -e {}", q(p)))?.rc == 0;
            if state == "absent" {
                return Ok(!ex);
            }
            if !ex {
                return Ok(false);
            }
            if let Some(re) = &re {
                let data = ctx.conn.exec(&format!("cat {}", q(p)))?.stdout;
                return Ok(match_into(re, &data, groups, groupdict));
            }
            return Ok(true);
        }
        Ok(true)
    };
    fn match_into(
        re: &regex::Regex,
        data: &str,
        groups: &mut Vec<Value>,
        groupdict: &mut Map<String, Value>,
    ) -> bool {
        let Some(c) = re.captures(data) else {
            return false;
        };
        *groups = c
            .iter()
            .skip(1)
            .map(|m| m.map_or(Value::Null, |m| m.as_str().into()))
            .collect();
        for n in re.capture_names().flatten() {
            groupdict.insert(
                n.to_string(),
                c.name(n).map_or(Value::Null, |m| m.as_str().into()),
            );
        }
        true
    }
    if port.is_none() && path.is_none() {
        // plain pause
        std::thread::sleep(Duration::from_secs_f64(timeout.max(0.0)));
        found_mode = true;
    }
    loop {
        if found_mode || probe(&mut groups, &mut groupdict)? {
            let mut r = res(false);
            r.insert(
                "state".into(),
                match (&path, state.as_str()) {
                    (Some(_), "started" | "present") => "file".into(),
                    _ => state.clone().into(),
                },
            );
            r.insert("port".into(), port.map_or(Value::Null, |p| p.into()));
            r.insert(
                "search_regex".into(),
                search.clone().map_or(Value::Null, Into::into),
            );
            r.insert("match_groups".into(), Value::Array(groups));
            r.insert("match_groupdict".into(), Value::Object(groupdict));
            r.insert("path".into(), path.clone().map_or(Value::Null, Into::into));
            r.insert("elapsed".into(), (start.elapsed().as_secs() as i64).into());
            if let Some(p) = &path
                && state != "absent"
                && let Ok(o) = ctx.conn.exec(&format!(
                    "stat -c '%u %g %U %G %a %s' {} 2>/dev/null || stat -f '%u %g %Su %Sg %p %z' {}",
                    q(p),
                    q(p)
                ))
            {
                let f: Vec<&str> = o.stdout.split_whitespace().collect();
                if f.len() == 6 {
                    r.insert("uid".into(), f[0].parse::<i64>().unwrap_or(0).into());
                    r.insert("gid".into(), f[1].parse::<i64>().unwrap_or(0).into());
                    r.insert("owner".into(), f[2].into());
                    r.insert("group".into(), f[3].into());
                    r.insert("mode".into(), norm_mode(f[4]).into());
                    r.insert("size".into(), f[5].parse::<i64>().unwrap_or(0).into());
                }
            }
            return Ok(r);
        }
        if start.elapsed().as_secs_f64() >= timeout {
            let msg = match (&path, port) {
                (Some(p), _) if state == "absent" => {
                    format!("Timeout when waiting for {p} to be absent.")
                }
                (Some(p), _) if search.is_some() => format!(
                    "Timeout when waiting for search string {} in {p}",
                    search.as_deref().unwrap_or("")
                ),
                (Some(p), _) => format!("Timeout when waiting for file {p}"),
                (None, Some(port)) if state == "stopped" || state == "absent" => {
                    format!("Timeout when waiting for {host}:{port} to stop.")
                }
                (None, Some(port)) if state == "drained" => {
                    format!("Timeout when waiting for {host}:{port} to drain")
                }
                (None, Some(port)) if search.is_some() => format!(
                    "Timeout when waiting for search string {} in {host}:{port}",
                    search.as_deref().unwrap_or("")
                ),
                (None, Some(port)) => format!("Timeout when waiting for {host}:{port}"),
                _ => "Timeout".into(),
            };
            let mut r = fail(msg);
            r.insert("elapsed".into(), (start.elapsed().as_secs() as i64).into());
            return Ok(r);
        }
        std::thread::sleep(sleep);
    }
}

// ---------- facts ----------
