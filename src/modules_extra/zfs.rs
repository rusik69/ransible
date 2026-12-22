//! community.general.zfs dataset/snapshot/volume management.
#![allow(unused_imports)]
use super::*;
use crate::modules::{Args, Ctx, Res, bo, fail, lines, res, st};
use crate::template::shell_quote as q;
use serde_json::{Map, Value, json};

const CREATE_ONLY: &[&str] = &[
    "casesensitivity",
    "encryption",
    "keyformat",
    "normalization",
    "pbkdf2iters",
    "utf8only",
    "volblocksize",
];
const SIZE_PROPS: &[&str] = &[
    "quota",
    "recordsize",
    "refquota",
    "refreservation",
    "reservation",
    "special_small_blocks",
    "volblocksize",
    "volsize",
];

fn cmdfail(args: &[String], o: &crate::conn::Output) -> Res {
    let mut r = fail(o.stderr.trim_end().to_string());
    r.insert("cmd".into(), json!(args));
    r.insert("rc".into(), o.rc.into());
    r.insert("stdout".into(), o.stdout.clone().into());
    r.insert("stderr".into(), o.stderr.clone().into());
    r.insert("stdout_lines".into(), lines(&o.stdout));
    r.insert("stderr_lines".into(), lines(&o.stderr));
    r
}

fn run(ctx: &Ctx, args: &[String]) -> Result<crate::conn::Output> {
    let cmd = args.iter().map(|s| q(s)).collect::<Vec<_>>().join(" ");
    ctx.conn.exec(&format!("LANGUAGE=C LC_ALL=C {cmd}"))
}

fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        Value::Null => "None".into(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Value::Object(_) => "{}".into(),
    }
}

fn py_repr(v: &Value) -> String {
    match v {
        Value::String(s) => format!("'{s}'"),
        other => py_str(other),
    }
}

fn normalize_value(prop: &str, value: Option<&str>) -> Option<String> {
    let value = value?;
    if !SIZE_PROPS.contains(&prop) {
        return Some(value.to_string());
    }
    let re = regex::Regex::new(r"(?i)^(\d+(?:\.\d+)?)(?:([KMGTPEZ])(?:i?B)?|B)?$").unwrap();
    let Some(c) = re.captures(value) else {
        return Some(value.to_string());
    };
    let num = c.get(1).unwrap().as_str();
    let suffix = c
        .get(2)
        .map(|m| m.as_str().to_uppercase())
        .unwrap_or_else(|| "B".into());
    let idx = "BKMGTPEZ".find(&suffix).unwrap_or(0) as u32;
    let mut mult: u128 = 1;
    for _ in 0..idx {
        mult *= 1024;
    }
    let (intpart, frac) = num.split_once('.').unwrap_or((num, ""));
    let intv: u128 = intpart.parse().unwrap_or(0);
    let mut total = intv * mult;
    if !frac.is_empty() {
        let fracv: u128 = frac.parse().unwrap_or(0);
        let denom = 10u128.pow(frac.len() as u32);
        total += fracv * mult / denom;
    }
    Some(total.to_string())
}

pub(super) fn zfs(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").unwrap_or_default();
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    if name.is_empty() {
        return Ok(fail("missing required arguments: name"));
    }
    if state != "present" && state != "absent" {
        return Ok(fail(format!(
            "value of state must be one of: absent, present, got: {state}"
        )));
    }
    let origin = st(a, "origin");
    if origin.is_some() && name.contains('@') {
        return Ok(fail("cannot specify origin when operating on a snapshot"));
    }
    let mut extra: Vec<(String, Value)> = vec![];
    if let Some(Value::Object(m)) = a.get("extra_zfs_properties") {
        for (k, v) in m {
            let vv = match v {
                Value::Bool(true) => Value::String("on".into()),
                Value::Bool(false) => Value::String("off".into()),
                other => other.clone(),
            };
            extra.push((k.clone(), vv));
        }
    }
    let create_only_mismatch = st(a, "create_only_mismatch").unwrap_or_else(|| "fail".into());
    let zfs_cmd = match super::pkgmgr::find_bin_fail(ctx, "zfs")? {
        Ok(p) => p,
        Err(f) => return Ok(f),
    };
    let zpool_cmd = match super::pkgmgr::find_bin_fail(ctx, "zpool")? {
        Ok(p) => p,
        Err(f) => return Ok(f),
    };
    let pool = name
        .split('/')
        .next()
        .unwrap_or(&name)
        .split('@')
        .next()
        .unwrap_or(&name)
        .to_string();
    let uname = ctx.conn.exec("uname -s")?.stdout.trim().to_string();
    let is_solaris = uname == "SunOS";
    // check_openzfs
    let vargs = vec![
        zpool_cmd.clone(),
        "get".into(),
        "version".into(),
        pool.clone(),
    ];
    let vo = run(ctx, &vargs)?;
    if vo.rc != 0 {
        return Ok(cmdfail(&vargs, &vo));
    }
    let last = vo.stdout.lines().last().unwrap_or("");
    let ver_field = last.split_whitespace().nth(2).unwrap_or("-");
    let openzfs = if ver_field == "-" {
        true
    } else {
        ver_field.parse::<i64>().unwrap_or(0) == 5000
    };
    let enhanced_sharing = if is_solaris && !openzfs {
        vo.stdout
            .lines()
            .last()
            .and_then(|l| l.split_whitespace().nth(2))
            .and_then(|v| v.parse::<i64>().ok())
            .is_some_and(|v| v >= 34)
    } else {
        false
    };
    let mut changed = false;
    let exists = || -> Result<bool> {
        let args = vec![
            zfs_cmd.clone(),
            "list".into(),
            "-t".into(),
            "all".into(),
            name.clone(),
        ];
        Ok(run(ctx, &args)?.rc == 0)
    };
    let list_properties = || -> Result<Vec<String>> {
        let mut args = vec![
            zfs_cmd.clone(),
            "get".into(),
            "-H".into(),
            "-p".into(),
            "-o".into(),
            "property,source".into(),
        ];
        if enhanced_sharing {
            args.push("-e".into());
        }
        args.push("all".into());
        args.push(name.clone());
        let o = run(ctx, &args)?;
        let mut props = vec![];
        for line in o.stdout.lines() {
            let mut it = line.split('\t');
            let prop = it.next().unwrap_or("");
            let source = it.next().unwrap_or("");
            if source == "local" || source == "received" || source == "-" {
                props.push(prop.to_string());
            }
        }
        Ok(props)
    };
    let get_property = |prop: &str, list: &[String]| -> Result<Option<String>> {
        let mut p = prop.to_string();
        if enhanced_sharing {
            if prop == "sharenfs" {
                p = "share.nfs".into();
            } else if prop == "sharesmb" {
                p = "share.smb".into();
            }
        }
        if !list.iter().any(|x| x == &p) {
            return Ok(None);
        }
        let mut args = vec![
            zfs_cmd.clone(),
            "get".into(),
            "-H".into(),
            "-p".into(),
            "-o".into(),
            "value".into(),
        ];
        if enhanced_sharing {
            args.push("-e".into());
        }
        args.push(p);
        args.push(name.clone());
        let o = run(ctx, &args)?;
        if o.rc != 0 {
            return Ok(None);
        }
        let mut out = o.stdout;
        if !out.is_empty() {
            out.pop();
        }
        Ok(Some(out))
    };
    let mut update_props = || -> Result<std::result::Result<Map<String, Value>, Res>> {
        let current = list_properties()?;
        let mut previous: Vec<(String, Option<String>)> = vec![];
        let mut settable: Vec<(String, Value)> = vec![];
        let mut diff_before = Map::new();
        let mut diff_after = Map::new();
        for (prop, value) in &extra {
            if CREATE_ONLY.contains(&prop.as_str()) {
                let cur = get_property(prop, &current)?;
                let cur_n = normalize_value(prop, cur.as_deref());
                let reqs = py_str(value);
                let req_n = normalize_value(prop, Some(&reqs));
                if cur_n != req_n && create_only_mismatch != "ignore" {
                    let msg = format!(
                        "Property {prop} can only be set when the dataset is created, current value {} differs from requested value {}",
                        py_repr(&match &cur {
                            Some(s) => Value::String(s.clone()),
                            None => Value::Null,
                        }),
                        py_repr(value)
                    );
                    if create_only_mismatch == "fail" {
                        return Ok(Err(fail(msg)));
                    }
                    eprintln!("[WARNING]: {msg}");
                }
            } else {
                settable.push((prop.clone(), value.clone()));
            }
        }
        for (prop, value) in &settable {
            let cur = get_property(prop, &current)?;
            let cur_n = normalize_value(prop, cur.as_deref());
            let reqs = py_str(value);
            let req_n = normalize_value(prop, Some(&reqs));
            if cur_n != req_n {
                previous.push((prop.clone(), cur.clone()));
                diff_before.insert(
                    prop.clone(),
                    match cur {
                        Some(s) => Value::String(s),
                        None => Value::Null,
                    },
                );
                diff_after.insert(prop.clone(), value.clone());
                if ctx.check {
                    changed = true;
                } else {
                    let args = vec![
                        zfs_cmd.clone(),
                        "set".into(),
                        format!("{prop}={}", py_str(value)),
                        name.clone(),
                    ];
                    let o = run(ctx, &args)?;
                    if o.rc != 0 {
                        return Ok(Err(cmdfail(&args, &o)));
                    }
                }
            }
        }
        let mut diff = Map::new();
        let mut before = Map::new();
        before.insert("extra_zfs_properties".into(), Value::Object(diff_before));
        let mut after = Map::new();
        after.insert("extra_zfs_properties".into(), Value::Object(diff_after));
        diff.insert("before".into(), Value::Object(before));
        diff.insert("after".into(), Value::Object(after));
        if ctx.check {
            return Ok(Ok(diff));
        }
        let updated = list_properties()?;
        for (prop, _) in &settable {
            let value = get_property(prop, &updated)?;
            let Some(val) = value else {
                return Ok(Err(fail(format!(
                    "zfsprop was not present after being successfully set: {prop}"
                ))));
            };
            if let Some((_, prev)) = previous.iter().find(|(p, _)| p == prop)
                && *prev != Some(val.clone())
            {
                changed = true;
            }
            if let Some(after_obj) = diff
                .get_mut("after")
                .and_then(|v| v.as_object_mut())
                .and_then(|v| v.get_mut("extra_zfs_properties"))
                .and_then(|v| v.as_object_mut())
                && after_obj.contains_key(prop)
            {
                after_obj.insert(prop.clone(), Value::String(val));
            }
        }
        Ok(Ok(diff))
    };

    let mut result = Map::new();
    result.insert("name".into(), name.clone().into());
    result.insert("state".into(), state.clone().into());
    let mut diff = Map::new();
    if state == "present" {
        if exists()? {
            diff = match update_props()? {
                Ok(d) => d,
                Err(f) => return Ok(f),
            };
        } else {
            if ctx.check {
                changed = true;
            } else {
                let origin_s = origin.as_deref().unwrap_or("");
                let action = if name.contains('@') {
                    "snapshot"
                } else if !origin_s.is_empty() {
                    "clone"
                } else {
                    "create"
                };
                let mut args = vec![zfs_cmd.clone(), action.to_string()];
                if action == "create" || action == "clone" {
                    args.push("-p".into());
                }
                for (prop, value) in &extra {
                    if prop == "volsize" {
                        args.push("-V".into());
                        args.push(py_str(value));
                    } else if prop == "volblocksize" {
                        args.push("-b".into());
                        args.push(py_str(value));
                    } else {
                        args.push("-o".into());
                        args.push(format!("{prop}={}", py_str(value)));
                    }
                }
                if !origin_s.is_empty() && action == "clone" {
                    args.push(origin_s.to_string());
                }
                args.push(name.clone());
                let o = run(ctx, &args)?;
                if o.rc != 0 {
                    return Ok(cmdfail(&args, &o));
                }
                changed = true;
            }
            let mut before = Map::new();
            before.insert("state".into(), "absent".into());
            let mut after = Map::new();
            after.insert("state".into(), state.clone().into());
            diff.insert("before".into(), Value::Object(before));
            diff.insert("after".into(), Value::Object(after));
        }
    } else {
        // absent
        if exists()? {
            if ctx.check {
                changed = true;
            } else {
                let args = vec![zfs_cmd.clone(), "destroy".into(), "-R".into(), name.clone()];
                let o = run(ctx, &args)?;
                if o.rc != 0 {
                    return Ok(cmdfail(&args, &o));
                }
                changed = true;
            }
            let mut before = Map::new();
            before.insert("state".into(), "present".into());
            let mut after = Map::new();
            after.insert("state".into(), state.clone().into());
            diff.insert("before".into(), Value::Object(before));
            diff.insert("after".into(), Value::Object(after));
        }
    }
    diff.insert("before_header".into(), name.clone().into());
    diff.insert("after_header".into(), name.clone().into());
    result.insert("diff".into(), Value::Object(diff));
    for (prop, value) in &extra {
        result.insert(prop.clone(), value.clone());
    }
    result.insert("changed".into(), changed.into());
    Ok(result)
}
