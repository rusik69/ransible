//! Built-in modules: ini.
#![allow(unused_imports)]
use super::*;

// ---------- ini_file ----------

/// Edit INI text like Ansible's `ini_file`; returns the new text and Ansible's `msg`.
/// `values`: the option's value lines (empty = no value). `new_file`: the file did not exist.
pub fn ini_edit(
    text: &str,
    section: &str,
    option: Option<&str>,
    values: &[String],
    absent: bool,
    no_extra_spaces: bool,
    new_file: bool,
) -> (String, &'static str) {
    let mut ls: Vec<String> = text.lines().map(String::from).collect();
    if new_file || (ls.is_empty() && !section.is_empty()) {
        // Ansible starts a fresh file with a blank line before the first section
        ls.push(String::new());
    }
    let is_header = |l: &str| l.trim().starts_with('[') && l.trim().ends_with(']');
    let header_of = |l: &str| l.trim()[1..l.trim().len() - 1].to_string();
    let mut start: Option<usize> = if section.is_empty() { Some(0) } else { None };
    if !section.is_empty() {
        for (i, l) in ls.iter().enumerate() {
            if is_header(l) && header_of(l) == section {
                start = Some(i + 1);
                break;
            }
        }
    }
    let end = start
        .map(|s| {
            ls.iter()
                .enumerate()
                .skip(s)
                .find(|(_, l)| is_header(l))
                .map(|(i, _)| i)
                .unwrap_or(ls.len())
        })
        .unwrap_or(ls.len());
    let line_for = |opt: &str, v: Option<&String>| match v {
        Some(v) if no_extra_spaces => format!("{opt}={v}"),
        Some(v) => format!("{opt} = {v}"),
        None => opt.to_string(),
    };
    let msg: &'static str;
    match (option, absent) {
        (None, true) => match start {
            Some(s) if !section.is_empty() => {
                ls.drain(s - 1..end);
                msg = "section removed";
            }
            _ => msg = "OK",
        },
        (Some(opt), true) => {
            let mut removed = false;
            if let Some(s) = start {
                let mut i = s;
                let mut e = end;
                while i < e.min(ls.len()) {
                    if line_has_option(&ls[i], opt) {
                        ls.remove(i);
                        e -= 1;
                        removed = true;
                    } else {
                        i += 1;
                    }
                }
            }
            msg = if removed { "option changed" } else { "OK" };
        }
        (Some(opt), false) => {
            let wanted: Vec<String> = if values.is_empty() {
                vec![line_for(opt, None)]
            } else {
                values.iter().map(|v| line_for(opt, Some(v))).collect()
            };
            match start {
                Some(s) => {
                    let existing: Vec<usize> = (s..end.min(ls.len()))
                        .filter(|&i| line_has_option(&ls[i], opt))
                        .collect();
                    if existing.is_empty() {
                        let mut at = end.min(ls.len());
                        while at > s && ls[at - 1].trim().is_empty() {
                            at -= 1;
                        }
                        for (k, w) in wanted.into_iter().enumerate() {
                            ls.insert(at + k, w);
                        }
                        msg = "option added";
                    } else {
                        let cur: Vec<&String> = existing.iter().map(|&i| &ls[i]).collect();
                        if cur.len() == wanted.len()
                            && cur.iter().zip(&wanted).all(|(a, b)| a.trim() == b.trim())
                        {
                            msg = "OK";
                        } else {
                            let at = existing[0];
                            for &i in existing.iter().rev() {
                                ls.remove(i);
                            }
                            for (k, w) in wanted.into_iter().enumerate() {
                                ls.insert(at + k, w);
                            }
                            msg = "option changed";
                        }
                    }
                }
                None => {
                    ls.push(format!("[{section}]"));
                    ls.extend(wanted);
                    msg = "section and option added";
                }
            }
        }
        (None, false) => {
            if start.is_none() {
                ls.push(format!("[{section}]"));
                msg = "section added";
            } else {
                msg = "OK";
            }
        }
    }
    let mut out = ls.join("\n");
    if !ls.is_empty() {
        out.push('\n');
    }
    (out, msg)
}

#[cfg(test)]
pub fn ini_set(
    text: &str,
    section: &str,
    option: Option<&str>,
    value: Option<&str>,
    absent: bool,
    no_extra_spaces: bool,
) -> String {
    let vals: Vec<String> = value.map(|v| vec![v.to_string()]).unwrap_or_default();
    ini_edit(text, section, option, &vals, absent, no_extra_spaces, false).0
}

pub(super) fn line_has_option(l: &str, opt: &str) -> bool {
    let t = l.trim_start();
    if t.starts_with('#') || t.starts_with(';') {
        return false;
    }
    let key = t.split(['=', ':']).next().unwrap_or("").trim();
    key == opt
}

pub(super) fn ini_file(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st(a, "path")
        .or_else(|| st(a, "dest"))
        .ok_or_else(|| anyhow!("missing path"))?;
    let create = bo(a, "create", true);
    let old = read_text(ctx, &path, true)?;
    if old.is_none() && !create {
        return Ok(fail(format!("Destination {path} does not exist!")));
    }
    let text = old.clone().unwrap_or_default();
    let absent = st(a, "state").as_deref() == Some("absent");
    let as_s = |v: &Value| match v {
        Value::String(s) => s.clone(),
        o => o.to_string(),
    };
    let mut values: Vec<String> = match a.get("values") {
        Some(Value::Array(v)) => v.iter().map(as_s).collect(),
        _ => vec![],
    };
    if values.is_empty()
        && let Some(v) = a.get("value").filter(|v| !v.is_null())
    {
        values.push(as_s(v));
    }
    let option = st(a, "option");
    if !absent && option.is_some() && values.is_empty() && !bo(a, "allow_no_value", false) {
        return Ok(fail(
            "Parameter 'value(s)' must be defined if state=present and allow_no_value=False.",
        ));
    }
    let (new, msg) = ini_edit(
        &text,
        &st(a, "section").unwrap_or_default(),
        option.as_deref(),
        &values,
        absent,
        bo(a, "no_extra_spaces", false),
        old.is_none(),
    );
    let mut r0 = res(false);
    r0.insert("msg".into(), msg.into());
    write_text(
        a,
        ctx,
        &path,
        old.as_deref(),
        &new,
        crate::modules::ini_style(r0),
    )
}
