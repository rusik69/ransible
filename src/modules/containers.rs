//! Built-in modules: docker / podman CLI.
#![allow(unused_imports)]
use super::extra2::{apply, ok_msg, present, sh};
use super::*;

// ---------------------------------------------------------------- containers (docker / podman CLI)

fn ctr_bin(ctx: &Ctx, a: &Args) -> Result<String> {
    if let Some(b) = st(a, "container_engine") {
        return Ok(b);
    }
    for b in ["docker", "podman"] {
        if sh(ctx, &format!("command -v {b} >/dev/null"))?.rc == 0 {
            return Ok(b.to_string());
        }
    }
    bail!("neither docker nor podman found")
}

pub(super) fn docker_image(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = ctr_bin(ctx, a)?;
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let tag = st(a, "tag");
    let full = match &tag {
        Some(t) if !name.contains(':') => format!("{name}:{t}"),
        _ => name.clone(),
    };
    let exists = sh(
        ctx,
        &format!("{bin} image inspect {} >/dev/null 2>&1", q(&full)),
    )?
    .rc == 0;
    match st(a, "state").as_deref().unwrap_or("present") {
        "absent" => {
            if !exists {
                return Ok(res(false));
            }
            if let Some(r) = apply(
                ctx,
                &format!(
                    "{bin} rmi {}{}",
                    if bo(a, "force_absent", false) {
                        "-f "
                    } else {
                        ""
                    },
                    q(&full)
                ),
            )? {
                return Ok(r);
            }
            Ok(res(true))
        }
        _ => {
            let source = st(a, "source").unwrap_or_else(|| {
                if a.contains_key("build") {
                    "build".into()
                } else {
                    "pull".into()
                }
            });
            let force = bo(a, "force_source", false);
            if exists && !force && source != "build" {
                return Ok(res(false));
            }
            if source == "build" {
                let path = a
                    .get("build")
                    .and_then(|b| b.get("path"))
                    .and_then(|p| p.as_str())
                    .unwrap_or(".")
                    .to_string();
                if exists && !force && !bo(a, "force_build", false) {
                    return Ok(res(false));
                }
                if let Some(r) = apply(ctx, &format!("{bin} build -t {} {}", q(&full), q(&path)))? {
                    return Ok(r);
                }
            } else if let Some(r) = apply(ctx, &format!("{bin} pull {}", q(&full)))? {
                return Ok(r);
            }
            let mut r = res(true);
            r.insert("image".into(), json!({"Name": full}));
            Ok(r)
        }
    }
}

pub(super) fn docker_network(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = ctr_bin(ctx, a)?;
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let exists = sh(
        ctx,
        &format!("{bin} network inspect {} >/dev/null 2>&1", q(&name)),
    )?
    .rc == 0;
    if st(a, "state").as_deref() == Some("absent") {
        if !exists {
            return Ok(res(false));
        }
        if let Some(r) = apply(ctx, &format!("{bin} network rm {}", q(&name)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    if exists {
        return Ok(res(false));
    }
    let mut cmd = format!("{bin} network create");
    if let Some(d) = st(a, "driver") {
        cmd += &format!(" --driver {}", q(&d));
    }
    if let Some(Value::Array(cfgs)) = a.get("ipam_config") {
        for c in cfgs {
            if let Some(s) = c.get("subnet").and_then(|s| s.as_str()) {
                cmd += &format!(" --subnet {}", q(s));
            }
            if let Some(g) = c.get("gateway").and_then(|s| s.as_str()) {
                cmd += &format!(" --gateway {}", q(g));
            }
        }
    }
    if bo(a, "internal", false) {
        cmd += " --internal";
    }
    if let Some(Value::Object(l)) = a.get("labels") {
        for (k, v) in l {
            cmd += &format!(
                " --label {}",
                q(&format!("{k}={}", v.as_str().unwrap_or("")))
            );
        }
    }
    if let Some(r) = apply(ctx, &format!("{cmd} {}", q(&name)))? {
        return Ok(r);
    }
    Ok(res(true))
}

pub(super) fn docker_volume(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = ctr_bin(ctx, a)?;
    let name = st(a, "name")
        .or_else(|| st(a, "volume_name"))
        .ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let exists = sh(
        ctx,
        &format!("{bin} volume inspect {} >/dev/null 2>&1", q(&name)),
    )?
    .rc == 0;
    if st(a, "state").as_deref() == Some("absent") {
        if !exists {
            return Ok(res(false));
        }
        if let Some(r) = apply(ctx, &format!("{bin} volume rm {}", q(&name)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    if exists {
        return Ok(res(false));
    }
    let mut cmd = format!("{bin} volume create");
    if let Some(d) = st(a, "driver") {
        cmd += &format!(" --driver {}", q(&d));
    }
    if let Some(Value::Object(o)) = a.get("driver_options") {
        for (k, v) in o {
            cmd += &format!(" --opt {}", q(&format!("{k}={}", v.as_str().unwrap_or(""))));
        }
    }
    if let Some(r) = apply(ctx, &format!("{cmd} {}", q(&name)))? {
        return Ok(r);
    }
    Ok(res(true))
}

pub(super) fn docker_container(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = ctr_bin(ctx, a)?;
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let state = st(a, "state").unwrap_or_else(|| "started".into());
    let insp = sh(
        ctx,
        &format!(
            "{bin} inspect --format '{{{{.State.Running}}}}|{{{{.Config.Image}}}}' {} 2>/dev/null",
            q(&name)
        ),
    )?;
    let exists = insp.rc == 0;
    let (running, cur_image) = insp
        .stdout
        .trim()
        .split_once('|')
        .map(|(r, i)| (r == "true", i.to_string()))
        .unwrap_or((false, String::new()));
    let image = st(a, "image");
    let mut changed = false;
    let recreate = bo(a, "recreate", false)
        || (exists
            && image
                .as_ref()
                .is_some_and(|i| *i != cur_image && !cur_image.is_empty())
            && state != "absent");
    if state == "absent" {
        if exists {
            if let Some(r) = apply(ctx, &format!("{bin} rm -f {}", q(&name)))? {
                return Ok(r);
            }
            changed = true;
        }
        return Ok(res(changed));
    }
    if exists && recreate {
        if let Some(r) = apply(ctx, &format!("{bin} rm -f {}", q(&name)))? {
            return Ok(r);
        }
        changed = true;
    }
    let exists_now = exists && !recreate;
    if !exists_now {
        let img = image.ok_or_else(|| anyhow!("image is required to create a container"))?;
        if bo(a, "pull", false) || st(a, "pull").as_deref() == Some("always") {
            sh(ctx, &format!("{bin} pull {}", q(&img)))?;
        }
        let mut cmd = format!("{bin} create --name {}", q(&name));
        for p in list(a, "published_ports")
            .into_iter()
            .chain(list(a, "ports"))
        {
            cmd += &format!(" -p {}", q(&p));
        }
        match a.get("env") {
            Some(Value::Object(e)) => {
                for (k, v) in e {
                    cmd += &format!(
                        " -e {}",
                        q(&format!(
                            "{k}={}",
                            v.as_str()
                                .map(String::from)
                                .unwrap_or_else(|| v.to_string())
                        ))
                    );
                }
            }
            Some(Value::Array(e)) => {
                for v in e {
                    cmd += &format!(" -e {}", q(v.as_str().unwrap_or("")));
                }
            }
            _ => {}
        }
        for v in list(a, "volumes") {
            cmd += &format!(" -v {}", q(&v));
        }
        if let Some(rp) = st(a, "restart_policy") {
            cmd += &format!(" --restart {}", q(&rp));
        }
        if let Some(n) = st(a, "network_mode") {
            cmd += &format!(" --network {}", q(&n));
        }
        if let Some(h) = st(a, "hostname") {
            cmd += &format!(" --hostname {}", q(&h));
        }
        if let Some(u) = st(a, "user") {
            cmd += &format!(" --user {}", q(&u));
        }
        if bo(a, "privileged", false) {
            cmd += " --privileged";
        }
        if let Some(Value::Object(l)) = a.get("labels") {
            for (k, v) in l {
                cmd += &format!(
                    " --label {}",
                    q(&format!("{k}={}", v.as_str().unwrap_or("")))
                );
            }
        }
        for c in list(a, "capabilities") {
            cmd += &format!(" --cap-add {}", q(&c));
        }
        cmd += &format!(" {}", q(&img));
        match a.get("command") {
            Some(Value::Array(c)) => {
                for x in c {
                    cmd += &format!(" {}", q(x.as_str().unwrap_or("")));
                }
            }
            Some(Value::String(c)) => cmd += &format!(" {c}"),
            _ => {}
        }
        if let Some(r) = apply(ctx, &cmd)? {
            return Ok(r);
        }
        changed = true;
    }
    let running_now = if exists_now { running } else { false };
    match state.as_str() {
        "started" | "present" if state == "started" && !running_now => {
            if let Some(r) = apply(ctx, &format!("{bin} start {}", q(&name)))? {
                return Ok(r);
            }
            changed = true;
        }
        "stopped" if running_now => {
            if let Some(r) = apply(ctx, &format!("{bin} stop {}", q(&name)))? {
                return Ok(r);
            }
            changed = true;
        }
        _ => {}
    }
    if bo(a, "restart", false) && exists_now {
        if let Some(r) = apply(ctx, &format!("{bin} restart {}", q(&name)))? {
            return Ok(r);
        }
        changed = true;
    }
    let mut r = res(changed);
    r.insert("container".into(), json!({"Name": name}));
    Ok(r)
}

pub(super) fn docker_compose_v2(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = ctr_bin(ctx, a)?;
    let project = st(a, "project_src").unwrap_or_else(|| ".".into());
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let compose = if bin == "podman" {
        "podman compose"
    } else {
        "docker compose"
    };
    let files: String = list(a, "files")
        .iter()
        .map(|f| format!(" -f {}", q(f)))
        .collect();
    let pn = st(a, "project_name")
        .map(|p| format!(" -p {}", q(&p)))
        .unwrap_or_default();
    let base = format!("cd {} && {compose}{files}{pn}", q(&project));
    match state.as_str() {
        "absent" => {
            let ps = sh(ctx, &format!("{base} ps -q"))?.stdout;
            if ps.trim().is_empty() {
                return Ok(res(false));
            }
            if let Some(r) = apply(
                ctx,
                &format!(
                    "{base} down{}",
                    if bo(a, "remove_volumes", false) {
                        " -v"
                    } else {
                        ""
                    }
                ),
            )? {
                return Ok(r);
            }
            Ok(res(true))
        }
        "restarted" => {
            if let Some(r) = apply(ctx, &format!("{base} restart"))? {
                return Ok(r);
            }
            Ok(res(true))
        }
        "stopped" => {
            let run = sh(ctx, &format!("{base} ps -q --status running"))?.stdout;
            if run.trim().is_empty() {
                return Ok(res(false));
            }
            if let Some(r) = apply(ctx, &format!("{base} stop"))? {
                return Ok(r);
            }
            Ok(res(true))
        }
        _ => {
            // changed iff `up` would start/recreate something: compare container ids around the call
            let before = sh(ctx, &format!("{base} ps -q"))?.stdout;
            let pull = if st(a, "pull").as_deref() == Some("always") {
                " --pull always"
            } else {
                ""
            };
            if ctx.check {
                return Ok(res(before.trim().is_empty()));
            }
            let o = sh(
                ctx,
                &format!(
                    "{base} up -d{pull}{}",
                    if bo(a, "build", false) {
                        " --build"
                    } else {
                        ""
                    }
                ),
            )?;
            if o.rc != 0 {
                return Ok(fail(format!("{}{}", o.stdout.trim(), o.stderr.trim())));
            }
            let after = sh(ctx, &format!("{base} ps -q"))?.stdout;
            let changed = before != after
                || o.stderr.contains("Started")
                || o.stderr.contains("Created")
                || o.stderr.contains("Recreated");
            Ok(res(changed))
        }
    }
}

// ---------- containers.podman aliases / pod modules ----------

fn force_podman(a: &Args) -> Args {
    let mut m = a.clone();
    m.entry("container_engine".to_string())
        .or_insert_with(|| Value::from("podman"));
    m
}

pub(super) fn podman_image(a: &Args, ctx: &Ctx) -> Result<Res> {
    docker_image(&force_podman(a), ctx)
}

pub(super) fn podman_network(a: &Args, ctx: &Ctx) -> Result<Res> {
    docker_network(&force_podman(a), ctx)
}

pub(super) fn podman_volume(a: &Args, ctx: &Ctx) -> Result<Res> {
    docker_volume(&force_podman(a), ctx)
}

pub(super) fn podman_container(a: &Args, ctx: &Ctx) -> Result<Res> {
    docker_container(&force_podman(a), ctx)
}

fn podman_pod_bin(ctx: &Ctx) -> Result<String> {
    if ctx.conn.exec("command -v podman >/dev/null 2>&1")?.rc != 0 {
        bail!("neither docker nor podman found");
    }
    Ok("podman".into())
}

/// containers.podman.podman_pod: manage a podman pod lifecycle.
/// Supported states: present (create/keep), absent, started, stopped, restarted.
pub(super) fn podman_pod(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = podman_pod_bin(ctx)?;
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let exists = sh(ctx, &format!("{bin} pod exists {}", q(&name)))?.rc == 0;
    let running = || -> Result<bool> {
        if !exists {
            return Ok(false);
        }
        let o = sh(
            ctx,
            &format!(
                "{bin} pod inspect {} --format '{{{{.State}}}}' 2>/dev/null",
                q(&name)
            ),
        )?;
        Ok(o.rc == 0 && o.stdout.trim() == "Running")
    };
    let mut changed = false;
    match state.as_str() {
        "absent" => {
            if exists {
                if let Some(r) = apply(ctx, &format!("{bin} pod rm -f {}", q(&name)))? {
                    return Ok(r);
                }
                changed = true;
            }
        }
        "present" | "started" | "stopped" | "restarted" => {
            if !exists {
                let mut cmd = format!("{bin} pod create --name {}", q(&name));
                for p in list(a, "publish").into_iter().chain(list(a, "ports")) {
                    cmd += &format!(" -p {}", q(&p));
                }
                if let Some(Value::Object(l)) = a.get("label") {
                    for (k, v) in l {
                        cmd += &format!(
                            " --label {}",
                            q(&format!("{k}={}", v.as_str().unwrap_or("")))
                        );
                    }
                }
                if let Some(r) = apply(ctx, &cmd)? {
                    return Ok(r);
                }
                changed = true;
            }
            match state.as_str() {
                "started" => {
                    if !exists || !running()? {
                        if let Some(r) = apply(ctx, &format!("{bin} pod start {}", q(&name)))? {
                            return Ok(r);
                        }
                        changed = true;
                    }
                }
                "stopped" => {
                    if exists && running()? {
                        if let Some(r) = apply(ctx, &format!("{bin} pod stop {}", q(&name)))? {
                            return Ok(r);
                        }
                        changed = true;
                    }
                }
                "restarted" => {
                    if let Some(r) = apply(ctx, &format!("{bin} pod restart {}", q(&name)))? {
                        return Ok(r);
                    }
                    changed = true;
                }
                _ => {}
            }
        }
        other => {
            return Ok(fail(format!(
                "value of state must be one of: absent, present, restarted, started, stopped, got: {other}"
            )));
        }
    }
    let mut r = res(changed);
    r.insert("pod".into(), json!({"Name": name}));
    Ok(r)
}

/// containers.podman.podman_play: play/tear down a Kubernetes YAML with podman.
pub(super) fn podman_play(a: &Args, ctx: &Ctx) -> Result<Res> {
    let bin = podman_pod_bin(ctx)?;
    let file = st_any(a, &["file", "pod_file", "src"])
        .ok_or_else(|| anyhow!("missing required arguments: file"))?;
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    let down = state == "absent";
    let cmd = if down {
        format!("{bin} play kube --down {}", q(&file))
    } else {
        format!("{bin} play kube {}", q(&file))
    };
    if let Some(r) = apply(ctx, &cmd)? {
        return Ok(r);
    }
    Ok(res(true))
}
