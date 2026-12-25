//! Native Kubernetes modules backed by the target's `kubectl` CLI.
use super::*;
use crate::modules::{Args, Ctx, Res, bo, res, st, st_any};
use anyhow::{Result, anyhow, bail};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::{Duration, Instant};

struct Auth {
    args: Vec<String>,
    temp: Option<String>,
}

fn raw_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn list_strings(a: &Args, k: &str) -> Vec<String> {
    match a.get(k) {
        Some(Value::Array(v)) => v.iter().map(raw_string).collect(),
        Some(Value::String(s)) if !s.is_empty() => vec![s.clone()],
        _ => vec![],
    }
}

fn build_auth(a: &Args, ctx: &Ctx) -> Result<Auth> {
    let mut args = Vec::new();
    let mut temp = None;
    if let Some(kc) = a.get("kubeconfig").filter(|v| !v.is_null()) {
        match kc {
            Value::String(s) if !s.is_empty() => {
                args.push("--kubeconfig".into());
                args.push(s.clone());
            }
            Value::Object(_) => {
                let yaml = serde_yaml::to_string(kc)?;
                let tmp = format!("/tmp/ransible-kubeconfig-{}.yaml", std::process::id());
                ctx.conn.put(&tmp, yaml.as_bytes(), Some("0600"))?;
                args.push("--kubeconfig".into());
                args.push(tmp.clone());
                temp = Some(tmp);
            }
            _ => {}
        }
    }
    for (key, flag) in [
        ("context", "--context"),
        ("host", "--server"),
        ("api_key", "--token"),
        ("username", "--username"),
        ("password", "--password"),
        ("client_cert", "--client-certificate"),
        ("client_key", "--client-key"),
        ("ca_cert", "--certificate-authority"),
        ("proxy", "--proxy-url"),
        ("impersonate_user", "--as"),
    ] {
        if let Some(v) = st_any(a, &[key])
            && !v.is_empty()
        {
            args.push(flag.into());
            args.push(v);
        }
    }
    for g in list_strings(a, "impersonate_groups") {
        args.push("--as-group".into());
        args.push(g);
    }
    if let Some(v) = a
        .get("validate_certs")
        .and_then(crate::playbook::loose_bool)
        && !v
    {
        args.push("--insecure-skip-tls-verify=true".into());
    }
    Ok(Auth { args, temp })
}

fn auth_cleanup(ctx: &Ctx, auth: &Auth) {
    if let Some(t) = &auth.temp {
        let _ = ctx.conn.exec(&format!("rm -f {}", q(t)));
    }
}

fn kubectl_cmd(auth: &Auth, args: &[String]) -> String {
    let mut parts: Vec<String> = vec!["kubectl".into()];
    parts.extend(auth.args.iter().map(|s| q(s)));
    parts.extend(args.iter().map(|s| q(s)));
    parts.join(" ")
}

fn run_kube(
    ctx: &Ctx,
    auth: &Auth,
    args: &[String],
    stdin: Option<&[u8]>,
) -> Result<crate::conn::Output> {
    let cmd = kubectl_cmd(auth, args);
    match stdin {
        Some(d) => ctx.conn.exec_stdin(&cmd, d),
        None => ctx.conn.exec(&cmd),
    }
}

fn is_api_missing(err: &str) -> bool {
    let e = err.to_lowercase();
    e.contains("the server doesn't have a resource type")
        || e.contains("the server does not have a resource type")
        || e.contains("no matches for kind")
        || e.contains("could not find the resource")
        || e.contains("failed to find api")
}

fn is_not_found(err: &str) -> bool {
    let e = err.to_lowercase();
    e.contains("notfound") || e.contains("not found") || e.contains("not_found")
}

fn kube_get(
    ctx: &Ctx,
    auth: &Auth,
    kind: &str,
    name: &str,
    ns: Option<&str>,
    label: &[String],
    field: &[String],
) -> Result<Option<Value>> {
    let mut args: Vec<String> = vec![
        "get".into(),
        kind.into(),
        name.into(),
        "-o".into(),
        "json".into(),
    ];
    if let Some(n) = ns.filter(|n| !n.is_empty()) {
        args.push("-n".into());
        args.push(n.into());
    }
    if !label.is_empty() {
        args.push("-l".into());
        args.push(label.join(","));
    }
    if !field.is_empty() {
        args.push("--field-selector".into());
        args.push(field.join(","));
    }
    args.push("--ignore-not-found".into());
    let o = run_kube(ctx, auth, &args, None)?;
    if o.rc != 0 {
        let err = format!("{}{}", o.stderr.trim(), o.stdout.trim());
        if is_not_found(&err) || is_api_missing(&err) {
            if is_api_missing(&err) {
                bail!("{}", err.trim());
            }
            return Ok(None);
        }
        bail!("{}", err.trim());
    }
    if o.stdout.trim().is_empty() {
        return Ok(None);
    }
    let v: Value =
        serde_json::from_str(&o.stdout).map_err(|e| anyhow!("invalid kubectl get output: {e}"))?;
    Ok(Some(v))
}

fn kube_list(
    ctx: &Ctx,
    auth: &Auth,
    kind: &str,
    ns: Option<&str>,
    label: &[String],
    field: &[String],
) -> Result<Vec<Value>> {
    let mut args: Vec<String> = vec!["get".into(), kind.into(), "-o".into(), "json".into()];
    if let Some(n) = ns.filter(|n| !n.is_empty()) {
        args.push("-n".into());
        args.push(n.into());
    }
    if !label.is_empty() {
        args.push("-l".into());
        args.push(label.join(","));
    }
    if !field.is_empty() {
        args.push("--field-selector".into());
        args.push(field.join(","));
    }
    let o = run_kube(ctx, auth, &args, None)?;
    if o.rc != 0 {
        let err = format!("{}{}", o.stderr.trim(), o.stdout.trim());
        bail!("{}", err.trim());
    }
    if o.stdout.trim().is_empty() {
        return Ok(vec![]);
    }
    let v: Value =
        serde_json::from_str(&o.stdout).map_err(|e| anyhow!("invalid kubectl get output: {e}"))?;
    if let Some(items) = v.get("items").and_then(Value::as_array) {
        return Ok(items.clone());
    }
    Ok(vec![v])
}

fn parse_docs_str(s: &str) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for de in serde_yaml::Deserializer::from_str(s) {
        let y = serde_yaml::Value::deserialize(de)?;
        if y.is_null() {
            continue;
        }
        out.push(crate::playbook::yaml_to_json(y)?);
    }
    Ok(out)
}

fn parse_defs_value(v: &Value) -> Result<Vec<Value>> {
    match v {
        Value::Null => Ok(vec![]),
        Value::String(s) => parse_docs_str(s),
        Value::Array(a) => {
            let mut out = Vec::new();
            for x in a {
                out.extend(parse_defs_value(x)?);
            }
            Ok(out)
        }
        Value::Object(_) => Ok(vec![v.clone()]),
        _ => bail!("resource_definition must be a mapping, list or YAML string"),
    }
}

fn template_paths(v: &Value) -> Result<Vec<String>> {
    match v {
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Object(o) => {
            let p = o
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("Please specify path for template."))?;
            Ok(vec![p.to_string()])
        }
        Value::Array(a) => {
            let mut out = Vec::new();
            for x in a {
                out.extend(template_paths(x)?);
            }
            Ok(out)
        }
        _ => bail!(
            "Error while reading template file - a string or dict for template expected, but got {}",
            match v {
                Value::Null => "NoneType",
                Value::Bool(_) => "bool",
                Value::Number(_) => "number",
                _ => "unknown",
            }
        ),
    }
}

fn definitions_from_args(a: &Args, ctx: &Ctx) -> Result<Vec<Value>> {
    let def = a
        .get("resource_definition")
        .or_else(|| a.get("definition"))
        .or_else(|| a.get("inline"))
        .filter(|v| !v.is_null());
    let src = st(a, "src");
    let tmpl = a.get("template").filter(|v| !v.is_null());
    let given = [def.is_some(), src.is_some(), tmpl.is_some()]
        .into_iter()
        .filter(|x| *x)
        .count();
    if given > 1 {
        bail!("parameters are mutually exclusive: resource_definition|src|template");
    }
    let mut docs = if let Some(v) = def {
        parse_defs_value(v)?
    } else if let Some(p) = src {
        let bytes = ctx
            .conn
            .get_bytes(&p)?
            .ok_or_else(|| anyhow!("Failed to load resource definition: {p} not found"))?;
        let s = String::from_utf8_lossy(&bytes);
        parse_docs_str(&s)?
    } else if let Some(t) = tmpl {
        let mut docs = Vec::new();
        for p in template_paths(t)? {
            let path = crate::modules::find_src(ctx, "templates", &p)?;
            let text = std::fs::read_to_string(&path).or_else(|_| {
                ctx.conn
                    .get_bytes(path.to_string_lossy().as_ref())
                    .map(|b| String::from_utf8_lossy(&b.unwrap_or_default()).into_owned())
            })?;
            let rendered = ctx.templar.render_string(&text, ctx.vars)?;
            docs.extend(parse_docs_str(&rendered)?);
        }
        docs
    } else {
        vec![json!({})]
    };
    let default_api = st_any(a, &["api_version", "api", "version"]).unwrap_or_else(|| "v1".into());
    let default_kind = st(a, "kind");
    let default_name = st(a, "name");
    let default_ns = st(a, "namespace");
    let generate_name = st(a, "generate_name");
    for d in &mut docs {
        let obj = d
            .as_object_mut()
            .ok_or_else(|| anyhow!("resource definition must be a mapping"))?;
        if !obj
            .get("apiVersion")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
        {
            obj.insert("apiVersion".into(), default_api.clone().into());
        }
        if !obj
            .get("kind")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
            && let Some(k) = &default_kind
        {
            obj.insert("kind".into(), k.clone().into());
        }
        if obj
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .is_empty()
        {
            bail!("kind is required");
        }
        let meta = obj
            .entry("metadata")
            .or_insert_with(|| Value::Object(Map::new()));
        if !meta.is_object() {
            bail!("metadata must be a mapping");
        }
        let m = meta.as_object_mut().unwrap();
        if !m
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
        {
            if let Some(n) = &default_name {
                m.insert("name".into(), n.clone().into());
            } else if let Some(g) = &generate_name {
                m.entry("generateName").or_insert_with(|| g.clone().into());
            }
        }
        if !m
            .get("namespace")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
            && let Some(ns) = &default_ns
        {
            m.insert("namespace".into(), ns.clone().into());
        }
    }
    Ok(docs)
}

fn def_meta(def: &Value) -> (String, String, Option<String>, String) {
    let kind = def
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let api = def
        .get("apiVersion")
        .and_then(Value::as_str)
        .unwrap_or("v1")
        .to_string();
    let meta = def.get("metadata");
    let name = meta
        .and_then(|m| m.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let ns = meta
        .and_then(|m| m.get("namespace"))
        .and_then(Value::as_str)
        .map(String::from);
    (kind, api, ns, name)
}

fn hide_path_segments(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '.' => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            '[' => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                let mut inside = String::new();
                for x in chars.by_ref() {
                    if x == ']' {
                        break;
                    }
                    inside.push(x);
                }
                out.push(format!("[{inside}]"));
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn hide_field_in(v: &mut Value, segs: &[String]) {
    if segs.is_empty() {
        return;
    }
    let seg = &segs[0];
    if let Some(rest) = seg.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        if let Some(arr) = v.as_array_mut() {
            if let Ok(i) = rest.parse::<usize>() {
                if segs.len() == 1 {
                    if i < arr.len() {
                        arr[i] = Value::Null;
                    }
                } else if let Some(x) = arr.get_mut(i) {
                    hide_field_in(x, &segs[1..]);
                }
            } else if let Some(obj) = v.as_object_mut() {
                // not an array index; ignore
                let _ = obj;
            }
        }
        return;
    }
    if let Some(obj) = v.as_object_mut() {
        if segs.len() == 1 {
            obj.remove(seg);
        } else if let Some(x) = obj.get_mut(seg) {
            hide_field_in(x, &segs[1..]);
        }
    }
}

fn hide_fields(mut v: Value, hidden: &[String]) -> Value {
    for h in hidden {
        let segs = hide_path_segments(h);
        hide_field_in(&mut v, &segs);
    }
    v
}

fn recursive_diff(a: &Value, b: &Value) -> Option<(Value, Value)> {
    if a == b {
        return None;
    }
    match (a, b) {
        (Value::Object(oa), Value::Object(ob)) => {
            let mut left = Map::new();
            let mut right = Map::new();
            for (k, va) in oa {
                match ob.get(k) {
                    None => {
                        left.insert(k.clone(), va.clone());
                    }
                    Some(vb) => {
                        if let Some((l, r)) = recursive_diff(va, vb) {
                            left.insert(k.clone(), l);
                            right.insert(k.clone(), r);
                        }
                    }
                }
            }
            for (k, vb) in ob {
                if !oa.contains_key(k) {
                    right.insert(k.clone(), vb.clone());
                }
            }
            if left.is_empty() && right.is_empty() {
                None
            } else {
                Some((Value::Object(left), Value::Object(right)))
            }
        }
        (Value::Array(aa), Value::Array(bb)) => {
            let mut left = Vec::new();
            let mut right = Vec::new();
            let n = aa.len().max(bb.len());
            let mut any = false;
            for i in 0..n {
                match (aa.get(i), bb.get(i)) {
                    (Some(x), Some(y)) => match recursive_diff(x, y) {
                        Some((l, r)) => {
                            any = true;
                            left.push(l);
                            right.push(r);
                        }
                        None => {
                            left.push(x.clone());
                            right.push(y.clone());
                        }
                    },
                    (Some(x), None) => {
                        any = true;
                        left.push(x.clone());
                    }
                    (None, Some(y)) => {
                        any = true;
                        right.push(y.clone());
                    }
                    _ => {}
                }
            }
            if any {
                Some((Value::Array(left), Value::Array(right)))
            } else {
                None
            }
        }
        _ => Some((a.clone(), b.clone())),
    }
}

fn diff_objects(
    existing: &Value,
    instance: &Value,
    hidden: &[String],
) -> (bool, Map<String, Value>) {
    let mut result = Map::new();
    let Some((before, after)) = recursive_diff(existing, instance) else {
        return (true, result);
    };
    let before = hide_fields(before, hidden);
    let after = hide_fields(after, hidden);
    result.insert("before".into(), before);
    result.insert("after".into(), after);
    if let (Some(bo), Some(ao)) = (result["before"].as_object(), result["after"].as_object())
        && bo.len() == 1
        && ao.len() == 1
        && bo.contains_key("metadata")
        && ao.contains_key("metadata")
    {
        let ignored: std::collections::HashSet<&str> =
            ["generation", "resourceVersion"].into_iter().collect();
        let ok = |m: &Value| {
            m.as_object()
                .is_some_and(|o| o.keys().all(|k| ignored.contains(k.as_str())))
        };
        if ok(&bo["metadata"]) && ok(&ao["metadata"]) {
            return (true, result);
        }
    }
    (false, result)
}

fn deep_merge(base: &Value, patch: &Value) -> Value {
    match (base, patch) {
        (Value::Object(b), Value::Object(p)) => {
            let mut out = b.clone();
            for (k, v) in p {
                match out.get(k) {
                    Some(old) if old.is_object() && v.is_object() => {
                        let m = deep_merge(old, v);
                        out.insert(k.clone(), m);
                    }
                    _ => {
                        out.insert(k.clone(), v.clone());
                    }
                }
            }
            Value::Object(out)
        }
        _ => patch.clone(),
    }
}

fn cond_status_matches(actual: &Value, wanted: &Value) -> bool {
    let want_str = match wanted {
        Value::Bool(b) => {
            if *b {
                "True"
            } else {
                "False"
            }
        }
        Value::String(s) => s.as_str(),
        _ => return false,
    };
    let actual_str = match actual {
        Value::String(s) => s.as_str(),
        Value::Bool(b) => {
            if *b {
                "True"
            } else {
                "False"
            }
        }
        _ => return false,
    };
    actual_str == want_str
}

fn custom_condition(resource: &Value, condition: &Value) -> bool {
    let ctype = condition.get("type").and_then(Value::as_str).unwrap_or("");
    if ctype.is_empty() {
        return true;
    }
    let Some(conds) = resource
        .get("status")
        .and_then(|s| s.get("conditions"))
        .and_then(Value::as_array)
    else {
        return false;
    };
    let Some(m) = conds
        .iter()
        .find(|c| c.get("type").and_then(Value::as_str) == Some(ctype))
    else {
        return false;
    };
    let wanted = condition.get("status").unwrap_or(&Value::Bool(true));
    if !cond_status_matches(m.get("status").unwrap_or(&Value::Null), wanted) {
        return false;
    }
    if let Some(reason) = condition.get("reason").and_then(Value::as_str)
        && !reason.is_empty()
    {
        return m.get("reason").and_then(Value::as_str) == Some(reason);
    }
    true
}

fn kind_ready(kind: &str, resource: &Value) -> bool {
    let k = kind.to_ascii_lowercase();
    let status = resource.get("status");
    match k.as_str() {
        "deployment" => {
            let Some(st) = status else { return false };
            let spec_rep = resource
                .get("spec")
                .and_then(|s| s.get("replicas"))
                .and_then(Value::as_i64)
                .unwrap_or(1);
            let reps = st.get("replicas").and_then(Value::as_i64).unwrap_or(0);
            let avail = st
                .get("availableReplicas")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let obs = st
                .get("observedGeneration")
                .and_then(Value::as_i64)
                .unwrap_or(-1);
            let generation = resource
                .get("metadata")
                .and_then(|m| m.get("generation"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let unavailable = st
                .get("unavailableReplicas")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            spec_rep == reps && avail == reps && obs == generation && unavailable == 0
        }
        "pod" => {
            let Some(cs) = status
                .and_then(|s| s.get("containerStatuses"))
                .and_then(Value::as_array)
            else {
                return false;
            };
            !cs.is_empty()
                && cs
                    .iter()
                    .all(|c| c.get("ready").and_then(Value::as_bool).unwrap_or(false))
        }
        "job" => status
            .and_then(|s| s.get("conditions"))
            .and_then(Value::as_array)
            .is_some_and(|cs| {
                cs.iter().any(|c| {
                    matches!(
                        c.get("type").and_then(Value::as_str),
                        Some("Complete") | Some("Failed")
                    ) && crate::playbook::loose_bool(c.get("status").unwrap_or(&Value::Null))
                        .unwrap_or(false)
                })
            }),
        "daemonset" => {
            let Some(st) = status else { return false };
            let desired = st.get("desiredNumberScheduled").and_then(Value::as_i64);
            let updated = st
                .get("updatedNumberScheduled")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let ready = st.get("numberReady").and_then(Value::as_i64).unwrap_or(-1);
            let obs = st
                .get("observedGeneration")
                .and_then(Value::as_i64)
                .unwrap_or(-1);
            let generation = resource
                .get("metadata")
                .and_then(|m| m.get("generation"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let unavailable = st
                .get("unavailableReplicas")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            matches!(desired, Some(d) if updated == d && ready == d)
                && obs == generation
                && unavailable == 0
        }
        "statefulset" => {
            let Some(st) = status else { return false };
            let spec_rep = resource
                .get("spec")
                .and_then(|s| s.get("replicas"))
                .and_then(Value::as_i64)
                .unwrap_or(1);
            let strategy = resource
                .get("spec")
                .and_then(|s| s.get("updateStrategy"))
                .and_then(|s| s.get("type"))
                .and_then(Value::as_str)
                .unwrap_or("RollingUpdate");
            let obs = st
                .get("observedGeneration")
                .and_then(Value::as_i64)
                .unwrap_or(-1);
            let generation = resource
                .get("metadata")
                .and_then(|m| m.get("generation"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if strategy == "OnDelete" {
                return obs == generation
                    && st.get("replicas").and_then(Value::as_i64).unwrap_or(0) == spec_rep;
            }
            st.get("updatedReplicas")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                == spec_rep
                && st.get("readyReplicas").and_then(Value::as_i64).unwrap_or(0) == spec_rep
                && st.get("replicas").and_then(Value::as_i64).unwrap_or(0) == spec_rep
                && st.get("updateRevision") == st.get("currentRevision")
                && obs == generation
        }
        "clusteroperator" => {
            let Some(cs) = status
                .and_then(|s| s.get("conditions"))
                .and_then(Value::as_array)
            else {
                return false;
            };
            let get = |t: &str| {
                cs.iter()
                    .find(|c| c.get("type").and_then(Value::as_str) == Some(t))
                    .and_then(|c| c.get("status"))
                    .and_then(Value::as_str)
            };
            get("Degraded") == Some("False")
                && get("Progressing") == Some("False")
                && get("Available") == Some("True")
        }
        _ => true,
    }
}

#[allow(clippy::too_many_arguments)]
fn wait_condition_present(
    ctx: &Ctx,
    auth: &Auth,
    kind: &str,
    name: &str,
    ns: Option<&str>,
    condition: Option<&Value>,
    sleep: u64,
    timeout: u64,
    label: &[String],
) -> Result<(bool, Option<Value>, u64)> {
    let start = Instant::now();
    loop {
        let cur = if name.is_empty() {
            let list = kube_list(ctx, auth, kind, ns, label, &[])?;
            list.into_iter().next()
        } else {
            kube_get(ctx, auth, kind, name, ns, &[], &[])?
        };
        let elapsed = start.elapsed().as_secs();
        if let Some(v) = &cur {
            let ok = match condition {
                Some(c)
                    if c.get("type")
                        .and_then(Value::as_str)
                        .is_some_and(|s| !s.is_empty()) =>
                {
                    custom_condition(v, c)
                }
                _ => kind_ready(kind, v),
            };
            if ok {
                return Ok((true, Some(v.clone()), elapsed));
            }
        }
        if elapsed >= timeout {
            return Ok((false, cur, elapsed));
        }
        let remaining = timeout.saturating_sub(elapsed);
        std::thread::sleep(Duration::from_secs(sleep.min(remaining.max(1))));
    }
}

fn wait_absent(
    ctx: &Ctx,
    auth: &Auth,
    kind: &str,
    name: &str,
    ns: Option<&str>,
    sleep: u64,
    timeout: u64,
) -> Result<(bool, u64)> {
    let start = Instant::now();
    loop {
        let cur = if name.is_empty() {
            Ok(None)
        } else {
            kube_get(ctx, auth, kind, name, ns, &[], &[])
        };
        match cur {
            Ok(None) => return Ok((true, start.elapsed().as_secs())),
            Ok(Some(_)) => {}
            Err(e) if is_not_found(&e.to_string()) => return Ok((true, start.elapsed().as_secs())),
            Err(e) => return Err(e),
        }
        let elapsed = start.elapsed().as_secs();
        if elapsed >= timeout {
            return Ok((false, elapsed));
        }
        let remaining = timeout.saturating_sub(elapsed);
        std::thread::sleep(Duration::from_secs(sleep.min(remaining.max(1))));
    }
}

fn label_selector_matches(selectors: &[String], labels: Option<&Value>) -> bool {
    if selectors.is_empty() {
        return true;
    }
    let empty = Map::new();
    let labels = labels.and_then(Value::as_object).unwrap_or(&empty);
    for sel in selectors {
        let s = sel.trim();
        if let Some((k, vals)) = s.split_once(" in ") {
            let list = vals.trim().trim_start_matches('(').trim_end_matches(')');
            let ok = labels
                .get(k.trim())
                .and_then(Value::as_str)
                .is_some_and(|v| list.split(',').map(str::trim).any(|x| x == v));
            if !ok {
                return false;
            }
        } else if let Some((k, vals)) = s.split_once(" notin ") {
            let list = vals.trim().trim_start_matches('(').trim_end_matches(')');
            let ok = labels
                .get(k.trim())
                .and_then(Value::as_str)
                .is_none_or(|v| !list.split(',').map(str::trim).any(|x| x == v));
            if !ok {
                return false;
            }
        } else if let Some((k, v)) = s.split_once("!=") {
            if labels.get(k.trim()).and_then(Value::as_str) == Some(v.trim()) {
                return false;
            }
        } else if let Some((k, v)) = s.split_once("==") {
            if labels.get(k.trim()).and_then(Value::as_str) != Some(v.trim()) {
                return false;
            }
        } else if let Some((k, v)) = s.split_once('=') {
            if labels.get(k.trim()).and_then(Value::as_str) != Some(v.trim()) {
                return false;
            }
        } else if !labels.contains_key(s) {
            return false;
        }
    }
    true
}

fn wait_args(a: &Args, default_timeout: u64) -> (bool, u64, u64, Option<Value>) {
    let wait = bo(a, "wait", false);
    let sleep = a
        .get("wait_sleep")
        .and_then(Value::as_i64)
        .map(|v| v.max(0) as u64)
        .unwrap_or(5);
    let timeout = a
        .get("wait_timeout")
        .and_then(Value::as_i64)
        .map(|v| v.max(0) as u64)
        .unwrap_or(default_timeout);
    let cond = a.get("wait_condition").filter(|v| v.is_object()).cloned();
    (wait, sleep, timeout, cond)
}

fn perform_action(a: &Args, ctx: &Ctx, auth: &Auth, def: &Value) -> Result<Res> {
    let (kind, _api, ns, name) = def_meta(def);
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let wait = bo(a, "wait", false);
    let wait_sleep = a
        .get("wait_sleep")
        .and_then(Value::as_i64)
        .unwrap_or(5)
        .max(0) as u64;
    let wait_timeout = a
        .get("wait_timeout")
        .and_then(Value::as_i64)
        .unwrap_or(120)
        .max(0) as u64;
    let wait_condition = a.get("wait_condition").filter(|v| v.is_object()).cloned();
    let hidden = list_strings(a, "hidden_fields");
    let labels = list_strings(a, "label_selectors");
    let ns_ref = ns.as_deref();

    let mut result = res(false);
    result.insert("result".into(), Value::Object(Map::new()));

    let existing = if name.is_empty() {
        None
    } else {
        kube_get(ctx, auth, &kind, &name, ns_ref, &[], &[])?
    };

    if state == "absent" {
        result.insert("method".into(), "delete".into());
        if existing.is_none() {
            if wait && !ctx.check {
                let (ok, dur) =
                    wait_absent(ctx, auth, &kind, &name, ns_ref, wait_sleep, wait_timeout)?;
                result.insert("duration".into(), dur.into());
                if !ok {
                    bail!("\"{kind}\" \"{name}\": Timed out waiting on resource");
                }
            }
            return Ok(result);
        }
        result.insert("changed".into(), true.into());
        let mut instance = Value::Object(Map::new());
        if !ctx.check {
            let mut args: Vec<String> = vec![
                "delete".into(),
                kind.clone(),
                name.clone(),
                "-o".into(),
                "json".into(),
            ];
            if let Some(n) = ns_ref.filter(|n| !n.is_empty()) {
                args.push("-n".into());
                args.push(n.into());
            }
            args.push("--ignore-not-found".into());
            if let Some(del) = a.get("delete_options").and_then(Value::as_object) {
                if let Some(p) = del.get("propagationPolicy").and_then(Value::as_str) {
                    let c = match p {
                        "Foreground" => "foreground",
                        "Background" => "background",
                        "Orphan" => "orphan",
                        _ => p,
                    };
                    args.push("--cascade".into());
                    args.push(c.into());
                }
                if let Some(g) = del.get("gracePeriodSeconds").and_then(Value::as_i64) {
                    args.push("--grace-period".into());
                    args.push(g.to_string());
                }
            }
            let o = run_kube(ctx, auth, &args, None)?;
            if o.rc != 0 {
                bail!("Failed to delete object: {}", o.stderr.trim());
            }
            if !o.stdout.trim().is_empty() {
                instance = serde_json::from_str(&o.stdout).unwrap_or(Value::Object(Map::new()));
            }
            if wait {
                let (ok, dur) =
                    wait_absent(ctx, auth, &kind, &name, ns_ref, wait_sleep, wait_timeout)?;
                result.insert("duration".into(), dur.into());
                if !ok {
                    bail!("\"{kind}\" \"{name}\": Timed out waiting on resource");
                }
            }
        }
        result.insert("result".into(), hide_fields(instance, &hidden));
        return Ok(result);
    }

    if state == "patched" && existing.is_none() {
        return Ok(result);
    }

    if !labels.is_empty() {
        let def_labels = def.get("metadata").and_then(|m| m.get("labels"));
        if !label_selector_matches(&labels, def_labels) {
            result.insert(
                "msg".into(),
                format!(
                    "resource 'kind={kind},name={},namespace={}' filtered by label_selectors.",
                    if name.is_empty() {
                        "None".into()
                    } else {
                        name.clone()
                    },
                    ns.clone().unwrap_or_else(|| "None".into())
                )
                .into(),
            );
            return Ok(result);
        }
    }

    let apply = bo(a, "apply", false);
    let force = bo(a, "force", false);
    let merge_types: Vec<String> = match a.get("merge_type") {
        Some(Value::Array(v)) => v.iter().map(raw_string).collect(),
        Some(Value::String(s)) if !s.is_empty() => {
            s.split(',').map(|x| x.trim().to_string()).collect()
        }
        _ => vec!["strategic-merge".into(), "merge".into()],
    };
    let def_bytes = serde_json::to_vec(def)?;
    let check = ctx.check;
    let mut instance;
    let method;

    if apply {
        method = "apply";
        if check {
            instance = match &existing {
                Some(e) => deep_merge(e, def),
                None => def.clone(),
            };
        } else {
            let mut args: Vec<String> = vec![
                "apply".into(),
                "-f".into(),
                "-".into(),
                "-o".into(),
                "json".into(),
            ];
            if let Some(n) = ns_ref.filter(|n| !n.is_empty()) {
                args.push("-n".into());
                args.push(n.into());
            }
            if let Some(ssa) = a.get("server_side_apply").and_then(Value::as_object) {
                args.push("--server-side".into());
                if let Some(fm) = ssa.get("field_manager").and_then(Value::as_str) {
                    args.push("--field-manager".into());
                    args.push(fm.into());
                }
                if ssa
                    .get("force_conflicts")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    args.push("--force-conflicts".into());
                }
            }
            let o = run_kube(ctx, auth, &args, Some(&def_bytes))?;
            if o.rc != 0 {
                bail!("Failed to apply object: {}", o.stderr.trim());
            }
            instance = serde_json::from_str(&o.stdout)
                .map_err(|e| anyhow!("invalid kubectl apply output: {e}"))?;
        }
    } else if existing.is_none() {
        method = "create";
        if check {
            instance = def.clone();
        } else {
            let mut args: Vec<String> = vec![
                "create".into(),
                "-f".into(),
                "-".into(),
                "-o".into(),
                "json".into(),
            ];
            if let Some(n) = ns_ref.filter(|n| !n.is_empty()) {
                args.push("-n".into());
                args.push(n.into());
            }
            let o = run_kube(ctx, auth, &args, Some(&def_bytes))?;
            if o.rc != 0 {
                bail!("Failed to create object: {}", o.stderr.trim());
            }
            instance = serde_json::from_str(&o.stdout)
                .map_err(|e| anyhow!("invalid kubectl create output: {e}"))?;
        }
        result.insert("method".into(), method.into());
        result.insert("changed".into(), true.into());
        if wait && !check {
            let (ok, inst, dur) = wait_condition_present(
                ctx,
                auth,
                &kind,
                &name,
                ns_ref,
                wait_condition.as_ref(),
                wait_sleep,
                wait_timeout,
                &labels,
            )?;
            result.insert("duration".into(), dur.into());
            if !ok {
                bail!("\"{kind}\" \"{name}\": Timed out waiting on resource");
            }
            if let Some(i) = inst {
                instance = i;
            }
        }
        result.insert("result".into(), hide_fields(instance, &hidden));
        return Ok(result);
    } else if force {
        method = "replace";
        if check {
            instance = def.clone();
        } else {
            let mut args: Vec<String> = vec![
                "replace".into(),
                "-f".into(),
                "-".into(),
                "-o".into(),
                "json".into(),
            ];
            if let Some(n) = ns_ref.filter(|n| !n.is_empty()) {
                args.push("-n".into());
                args.push(n.into());
            }
            let o = run_kube(ctx, auth, &args, Some(&def_bytes))?;
            if o.rc != 0 {
                bail!("Failed to replace object: {}", o.stderr.trim());
            }
            instance = serde_json::from_str(&o.stdout)
                .map_err(|e| anyhow!("invalid kubectl replace output: {e}"))?;
        }
    } else {
        method = "update";
        if check {
            instance = deep_merge(existing.as_ref().unwrap(), def);
        } else {
            let mut ok = None;
            let mut last_err = String::new();
            for mt in &merge_types {
                let mut args: Vec<String> = vec![
                    "patch".into(),
                    kind.clone(),
                    name.clone(),
                    "-n".into(),
                    ns.clone().unwrap_or_else(|| "default".into()),
                    "--type".into(),
                    mt.clone(),
                    "--patch".into(),
                    String::from_utf8_lossy(&def_bytes).into_owned(),
                    "-o".into(),
                    "json".into(),
                ];
                if ns.is_none() {
                    // keep explicit default namespace flag only if provided? kubectl
                    // accepts -n default for namespaced kinds; cluster-scoped kinds
                    // ignore it.
                    args.drain(3..5);
                }
                let o = run_kube(ctx, auth, &args, None)?;
                if o.rc == 0 {
                    ok = Some(o.stdout);
                    break;
                }
                last_err = o.stderr.trim().to_string();
            }
            let Some(out) = ok else {
                bail!("Failed to patch object: {last_err}");
            };
            instance = serde_json::from_str(&out)
                .map_err(|e| anyhow!("invalid kubectl patch output: {e}"))?;
        }
    }
    result.insert("method".into(), method.into());
    if wait && !check {
        let (ok, inst, dur) = wait_condition_present(
            ctx,
            auth,
            &kind,
            &name,
            ns_ref,
            wait_condition.as_ref(),
            wait_sleep,
            wait_timeout,
            &labels,
        )?;
        result.insert("duration".into(), dur.into());
        if !ok {
            bail!("\"{kind}\" \"{name}\": Timed out waiting on resource");
        }
        if let Some(i) = inst {
            instance = i;
        }
    }
    let existing_val = existing
        .clone()
        .unwrap_or_else(|| Value::Object(Map::new()));
    let (match_ok, diffs) = diff_objects(&existing_val, &instance, &hidden);
    result.insert("changed".into(), (!match_ok).into());
    if ctx.diff {
        result.insert("diff".into(), Value::Object(diffs));
    }
    result.insert("result".into(), hide_fields(instance, &hidden));
    Ok(result)
}

pub(super) fn k8s(a: &Args, ctx: &Ctx) -> Result<Res> {
    let auth = build_auth(a, ctx)?;
    let out = k8s_inner(a, ctx, &auth);
    auth_cleanup(ctx, &auth);
    out
}

fn k8s_inner(a: &Args, ctx: &Ctx, auth: &Auth) -> Result<Res> {
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    if !["absent", "present", "patched"].contains(&state.as_str()) {
        bail!("value of state must be one of: absent, present, patched, got: {state}");
    }
    if bo(a, "apply", false) && a.get("merge_type").is_some_and(|v| !v.is_null()) {
        bail!("parameters are mutually exclusive: apply|merge_type");
    }
    let delete_all = bo(a, "delete_all", false);
    let kind_arg = st(a, "kind");
    let name_arg = st(a, "name");
    let has_def = a
        .get("resource_definition")
        .or_else(|| a.get("definition"))
        .or_else(|| a.get("inline"))
        .is_some_and(|v| !v.is_null());
    let has_src = st(a, "src").is_some();
    let has_tmpl = a.get("template").is_some_and(|v| !v.is_null());
    let defs = if delete_all
        && state == "absent"
        && name_arg.is_none()
        && !has_def
        && !has_src
        && !has_tmpl
    {
        let Some(kind) = &kind_arg else {
            bail!("'kind' option is required to specify the resource type.");
        };
        let ns = st(a, "namespace");
        let labels = list_strings(a, "label_selectors");
        let field = list_strings(a, "field_selectors");
        kube_list(ctx, auth, kind, ns.as_deref(), &labels, &field)?
    } else {
        definitions_from_args(a, ctx)?
    };
    let continue_on_error = bo(a, "continue_on_error", false);
    let mut results: Vec<Res> = Vec::new();
    let mut changed = false;
    for def in defs {
        let r = match perform_action(a, ctx, auth, &def) {
            Ok(r) => r,
            Err(e) => {
                if continue_on_error {
                    let mut rr = res(false);
                    rr.insert("result".into(), Value::Object(Map::new()));
                    rr.insert("error".into(), json!({"msg": format!("{e:#}")}));
                    rr
                } else {
                    return Err(e);
                }
            }
        };
        if r.get("changed").and_then(Value::as_bool).unwrap_or(false) {
            changed = true;
        }
        results.push(r);
    }
    if results.len() == 1 {
        return Ok(results.remove(0));
    }
    let mut out = res(changed);
    out.insert(
        "result".into(),
        json!({"results": results.into_iter().map(Value::Object).collect::<Vec<_>>()}),
    );
    Ok(out)
}

pub(super) fn k8s_info(a: &Args, ctx: &Ctx) -> Result<Res> {
    let auth = build_auth(a, ctx)?;
    let out = k8s_info_inner(a, ctx, &auth);
    auth_cleanup(ctx, &auth);
    out
}

fn k8s_info_inner(a: &Args, ctx: &Ctx, auth: &Auth) -> Result<Res> {
    let kind = st(a, "kind").ok_or_else(|| anyhow!("missing required arguments: kind"))?;
    let api_version = st_any(a, &["api_version", "api", "version"]).unwrap_or_else(|| "v1".into());
    let name = st(a, "name");
    let ns = st(a, "namespace");
    let labels = list_strings(a, "label_selectors");
    let field = list_strings(a, "field_selectors");
    let hidden = list_strings(a, "hidden_fields");
    let metadata_only = bo(a, "metadata_only", false);
    let (wait, wait_sleep, wait_timeout, cond) = wait_args(a, 120);

    let mut resources: Vec<Value> = Vec::new();
    let mut api_found = true;
    if let Some(n) = name.as_deref().filter(|s| !s.is_empty()) {
        match kube_get(ctx, auth, &kind, n, ns.as_deref(), &labels, &field) {
            Ok(Some(v)) => resources.push(v),
            Ok(None) => {}
            Err(e) if is_api_missing(&e.to_string()) => {
                api_found = false;
            }
            Err(e) => return Err(e),
        }
    } else {
        match kube_list(ctx, auth, &kind, ns.as_deref(), &labels, &field) {
            Ok(v) => resources = v,
            Err(e) if is_api_missing(&e.to_string()) => {
                api_found = false;
            }
            Err(e) => return Err(e),
        }
    }
    if !api_found {
        let mut r = res(false);
        r.insert("api_found".into(), false.into());
        r.insert("resources".into(), Value::Array(vec![]));
        r.insert(
            "msg".into(),
            format!(
                "Failed to find API for resource with apiVersion \"{api_version}\" and kind \"{kind}\""
            )
            .into(),
        );
        return Ok(r);
    }
    if wait {
        // Wait for at least one resource to exist (timeout 0 = single check).
        let start = Instant::now();
        loop {
            if !resources.is_empty() {
                break;
            }
            let elapsed = start.elapsed().as_secs();
            if elapsed >= wait_timeout {
                break;
            }
            let remaining = wait_timeout.saturating_sub(elapsed);
            std::thread::sleep(Duration::from_secs(wait_sleep.min(remaining.max(1))));
            if let Some(n) = name.as_deref().filter(|s| !s.is_empty()) {
                if let Ok(Some(v)) = kube_get(ctx, auth, &kind, n, ns.as_deref(), &labels, &field) {
                    resources.push(v);
                }
            } else if let Ok(v) = kube_list(ctx, auth, &kind, ns.as_deref(), &labels, &field) {
                resources = v;
            }
        }
        if !resources.is_empty() {
            let mut waited = Vec::new();
            for res_obj in resources {
                let (_, _, ns2, n2) = def_meta(&res_obj);
                let (ok, inst, _) = wait_condition_present(
                    ctx,
                    auth,
                    &kind,
                    &n2,
                    ns2.as_deref(),
                    cond.as_ref(),
                    wait_sleep,
                    wait_timeout,
                    &[],
                )?;
                if !ok {
                    bail!(
                        "Failed to gather information about {kind}(s) even after waiting for {wait_timeout} seconds"
                    );
                }
                waited.push(inst.unwrap_or(res_obj));
            }
            resources = waited;
        }
    }
    let resources: Vec<Value> = resources
        .into_iter()
        .map(|v| {
            let v = if metadata_only {
                let mut m = Map::new();
                for k in ["apiVersion", "kind", "metadata"] {
                    if let Some(x) = v.get(k) {
                        m.insert(k.into(), x.clone());
                    }
                }
                Value::Object(m)
            } else {
                v
            };
            hide_fields(v, &hidden)
        })
        .collect();
    let mut r = res(false);
    r.insert("api_found".into(), true.into());
    r.insert("resources".into(), Value::Array(resources));
    Ok(r)
}

pub(super) fn k8s_scale(a: &Args, ctx: &Ctx) -> Result<Res> {
    let auth = build_auth(a, ctx)?;
    let out = k8s_scale_inner(a, ctx, &auth);
    auth_cleanup(ctx, &auth);
    out
}

fn k8s_scale_inner(a: &Args, ctx: &Ctx, auth: &Auth) -> Result<Res> {
    let replicas = a
        .get("replicas")
        .and_then(Value::as_i64)
        .ok_or_else(|| anyhow!("missing required arguments: replicas"))?;
    let current_replicas = a.get("current_replicas").and_then(Value::as_i64);
    let resource_version = st(a, "resource_version");
    let wait = bo(a, "wait", true);
    let wait_sleep = a
        .get("wait_sleep")
        .and_then(Value::as_i64)
        .unwrap_or(5)
        .max(0) as u64;
    let wait_timeout = a
        .get("wait_timeout")
        .and_then(Value::as_i64)
        .unwrap_or(20)
        .max(0) as u64;
    let defs = definitions_from_args(a, ctx)?;
    let def = defs
        .first()
        .ok_or_else(|| anyhow!("no resource definition provided"))?;
    let (kind, _, ns, name) = def_meta(def);
    let labels = list_strings(a, "label_selectors");
    let existing = if name.is_empty() {
        kube_list(ctx, auth, &kind, ns.as_deref(), &labels, &[])?
    } else {
        match kube_get(ctx, auth, &kind, &name, ns.as_deref(), &labels, &[])? {
            Some(v) => vec![v],
            None => bail!("Failed to retrieve requested object: not found"),
        }
    };
    let multiple = existing.len() > 1;
    let mut results = Vec::new();
    let mut changed = false;
    for obj in existing {
        let (_, _, obj_ns, obj_name) = def_meta(&obj);
        let cur = if kind.eq_ignore_ascii_case("job") {
            obj.get("spec")
                .and_then(|s| s.get("parallelism"))
                .and_then(Value::as_i64)
        } else {
            obj.get("spec")
                .and_then(|s| s.get("replicas"))
                .and_then(Value::as_i64)
        };
        let Some(cur) = cur else {
            let msg = format!(
                "Failed to retrieve the available count for object kind={kind} name={obj_name} namespace={}.",
                obj_ns.clone().unwrap_or_default()
            );
            if multiple && bo(a, "continue_on_error", false) {
                results.push(json!({"changed": false, "error": {"msg": msg}}));
                continue;
            }
            bail!("{msg}");
        };
        if let Some(rv) = &resource_version {
            let actual = obj
                .get("metadata")
                .and_then(|m| m.get("resourceVersion"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if rv != actual {
                let warn = format!(
                    "expected resource version {rv} does not match with actual {actual} for object kind={kind} name={obj_name} namespace={}.",
                    obj_ns.clone().unwrap_or_default()
                );
                let mut r = json!({"changed": false});
                if wait {
                    r["duration"] = 0.into();
                }
                if multiple {
                    r["warning"] = warn.into();
                    results.push(r);
                    continue;
                }
                let mut out = Res::new();
                out.insert("changed".into(), false.into());
                out.insert("result".into(), Value::Object(Map::new()));
                out.insert("msg".into(), warn.into());
                if wait {
                    out.insert("duration".into(), 0.into());
                }
                return Ok(out);
            }
        }
        if let Some(want) = current_replicas
            && cur != want
        {
            let warn = format!(
                "current replicas {want} does not match with actual {cur} for object kind={kind} name={obj_name} namespace={}.",
                obj_ns.clone().unwrap_or_default()
            );
            let mut r = json!({"changed": false});
            if wait {
                r["duration"] = 0.into();
            }
            if multiple {
                r["warning"] = warn.into();
                results.push(r);
                continue;
            }
            let mut out = Res::new();
            out.insert("changed".into(), false.into());
            out.insert("result".into(), Value::Object(Map::new()));
            out.insert("msg".into(), warn.into());
            if wait {
                out.insert("duration".into(), 0.into());
            }
            return Ok(out);
        }
        if cur == replicas {
            let mut r = json!({"changed": false, "result": obj});
            if ctx.diff {
                r["diff"] = json!({});
            }
            if wait {
                r["duration"] = 0.into();
            }
            if multiple {
                results.push(r);
            } else {
                return Ok(r.as_object().cloned().unwrap_or_default());
            }
            continue;
        }
        let updated = if ctx.check {
            let mut u = obj.clone();
            if let Some(o) = u.as_object_mut() {
                if !o.contains_key("spec") {
                    o.insert("spec".into(), json!({}));
                }
                if let Some(s) = o.get_mut("spec").and_then(Value::as_object_mut) {
                    if kind.eq_ignore_ascii_case("job") {
                        s.insert("parallelism".into(), replicas.into());
                    } else {
                        s.insert("replicas".into(), replicas.into());
                    }
                }
            }
            u
        } else if kind.eq_ignore_ascii_case("job") {
            let patch = serde_json::to_vec(&json!({"spec": {"parallelism": replicas}}))?;
            let args: Vec<String> = vec![
                "patch".into(),
                kind.clone(),
                obj_name.clone(),
                "-n".into(),
                obj_ns.clone().unwrap_or_else(|| "default".into()),
                "--type".into(),
                "merge".into(),
                "--patch".into(),
                String::from_utf8_lossy(&patch).into_owned(),
                "-o".into(),
                "json".into(),
            ];
            let o = run_kube(ctx, auth, &args, None)?;
            if o.rc != 0 {
                bail!("Failed to patch object: {}", o.stderr.trim());
            }
            serde_json::from_str(&o.stdout)?
        } else {
            let mut args: Vec<String> = vec![
                "scale".into(),
                kind.clone(),
                obj_name.clone(),
                "--replicas".into(),
                replicas.to_string(),
                "-o".into(),
                "json".into(),
            ];
            if let Some(n) = obj_ns.as_deref().filter(|n| !n.is_empty()) {
                args.push("-n".into());
                args.push(n.into());
            }
            let o = run_kube(ctx, auth, &args, None)?;
            if o.rc != 0 {
                bail!("Scale request failed: {}", o.stderr.trim());
            }
            serde_json::from_str(&o.stdout)?
        };
        let mut r = Map::new();
        r.insert("changed".into(), true.into());
        r.insert("result".into(), updated.clone());
        if wait && !ctx.check {
            let start = Instant::now();
            loop {
                let cur = kube_get(ctx, auth, &kind, &obj_name, obj_ns.as_deref(), &[], &[])?;
                let ready = cur.as_ref().is_some_and(|v| {
                    v.get("status")
                        .and_then(|s| s.get("readyReplicas"))
                        .and_then(Value::as_i64)
                        == Some(replicas)
                        || v.get("status")
                            .and_then(|s| s.get("replicas"))
                            .and_then(Value::as_i64)
                            == Some(replicas)
                            && v.get("status")
                                .and_then(|s| s.get("readyReplicas"))
                                .is_none()
                });
                if ready {
                    if let Some(v) = cur {
                        r.insert("result".into(), v);
                    }
                    break;
                }
                let elapsed = start.elapsed().as_secs();
                if elapsed >= wait_timeout {
                    bail!("Timed out waiting for replicas to be ready");
                }
                let remaining = wait_timeout.saturating_sub(elapsed);
                std::thread::sleep(Duration::from_secs(wait_sleep.min(remaining.max(1))));
            }
        }
        if ctx.diff {
            let (_, diffs) = diff_objects(&obj, r.get("result").unwrap_or(&Value::Null), &[]);
            r.insert("diff".into(), Value::Object(diffs));
        }
        if wait {
            r.insert("duration".into(), 0.into());
        }
        changed = true;
        if multiple {
            results.push(Value::Object(r));
        } else {
            return Ok(r);
        }
    }
    if multiple {
        let mut out = Res::new();
        out.insert("changed".into(), changed.into());
        out.insert("results".into(), Value::Array(results));
        return Ok(out);
    }
    let mut out = res(changed);
    out.insert("result".into(), Value::Object(Map::new()));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_multi_document_definitions() {
        let docs = parse_docs_str(
            "apiVersion: v1\nkind: ConfigMap\nmetadata: {name: a}\n---\napiVersion: v1\nkind: Secret\nmetadata: {name: b}\n",
        )
        .unwrap();
        assert_eq!(docs.len(), 2);
        assert_eq!(docs[0]["kind"], "ConfigMap");
        assert_eq!(docs[1]["metadata"]["name"], "b");
    }

    #[test]
    fn diff_ignores_only_volatile_metadata() {
        let old = json!({"apiVersion":"v1","kind":"ConfigMap","metadata":{"name":"a","resourceVersion":"1","generation":1},"data":{"x":"1"}});
        let new = json!({"apiVersion":"v1","kind":"ConfigMap","metadata":{"name":"a","resourceVersion":"2","generation":2},"data":{"x":"1"}});
        let (same, diffs) = diff_objects(&old, &new, &[]);
        assert!(same);
        assert!(diffs.contains_key("before") && diffs.contains_key("after"));
        let changed = json!({"apiVersion":"v1","kind":"ConfigMap","metadata":{"name":"a","resourceVersion":"2"},"data":{"x":"2"}});
        let (same2, diffs2) = diff_objects(&old, &changed, &[]);
        assert!(!same2);
        assert_eq!(diffs2["before"]["data"]["x"], "1");
        assert_eq!(diffs2["after"]["data"]["x"], "2");
    }

    #[test]
    fn readiness_predicates_match_kubernetes_core() {
        let deploy = json!({"metadata":{"generation":3},"spec":{"replicas":2},"status":{"replicas":2,"availableReplicas":2,"observedGeneration":3}});
        assert!(kind_ready("Deployment", &deploy));
        let mut not_ready = deploy.clone();
        not_ready["status"]["availableReplicas"] = 1.into();
        assert!(!kind_ready("Deployment", &not_ready));
        let pod = json!({"status":{"containerStatuses":[{"ready":true},{"ready":true}]}});
        assert!(kind_ready("Pod", &pod));
        let job = json!({"status":{"conditions":[{"type":"Complete","status":"True"}]}});
        assert!(kind_ready("Job", &job));
        let cond = json!({"type":"Progressing","status":"False","reason":"Paused"});
        let res = json!({"status":{"conditions":[{"type":"Progressing","status":"False","reason":"Paused"}]}});
        assert!(custom_condition(&res, &cond));
        assert!(!custom_condition(
            &res,
            &json!({"type":"Available","status":"True"})
        ));
    }

    #[test]
    fn hide_fields_and_label_selectors() {
        let v = json!({"metadata":{"managedFields":[1],"name":"x"},"spec":{"containers":[{"env":[{"value":"secret"}]}]}});
        let out = hide_fields(
            v,
            &[
                "metadata.managedFields".into(),
                "spec.containers[0].env[0].value".into(),
            ],
        );
        assert!(out["metadata"].get("managedFields").is_none());
        assert!(
            out["spec"]["containers"][0]["env"][0]
                .get("value")
                .is_none()
        );
        assert_eq!(out["metadata"]["name"], "x");
        let labels = json!({"app":"web","tier":"front"});
        assert!(label_selector_matches(
            &["app=web".into(), "tier in (front, back)".into()],
            Some(&labels)
        ));
        assert!(!label_selector_matches(&["app=api".into()], Some(&labels)));
    }

    #[test]
    fn deep_merge_keeps_existing_keys() {
        let a = json!({"metadata":{"name":"x"},"data":{"a":"1"}});
        let b = json!({"data":{"b":"2"}});
        let m = deep_merge(&a, &b);
        assert_eq!(m["metadata"]["name"], "x");
        assert_eq!(m["data"]["a"], "1");
        assert_eq!(m["data"]["b"], "2");
    }
}
