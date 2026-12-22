//! community.general.zpool pool/vdev/property management.
#![allow(unused_imports)]
use super::*;
use crate::modules::{Args, Ctx, Res, bo, fail, lines, res, st};
use crate::template::shell_quote as q;
use serde_json::{Map, Value, json};

const DEVICE_SEARCH_PATHS: &[&str] = &[
    "/dev/disk/by-vdev",
    "/dev/mapper",
    "/dev/disk/by-partlabel",
    "/dev/disk/by-partuuid",
    "/dev/disk/by-label",
    "/dev/disk/by-uuid",
    "/dev/disk/by-id",
    "/dev/disk/by-path",
    "/dev",
];

enum ZErr {
    Mod(Res),
    Io(anyhow::Error),
}
impl From<anyhow::Error> for ZErr {
    fn from(e: anyhow::Error) -> Self {
        ZErr::Io(e)
    }
}
type ZR<T> = std::result::Result<T, ZErr>;

fn cmdfail(args: &[String], o: &crate::conn::Output) -> ZErr {
    let mut r = fail(o.stderr.trim_end().to_string());
    r.insert("cmd".into(), json!(args));
    r.insert("rc".into(), o.rc.into());
    r.insert("stdout".into(), o.stdout.clone().into());
    r.insert("stderr".into(), o.stderr.clone().into());
    r.insert("stdout_lines".into(), lines(&o.stdout));
    r.insert("stderr_lines".into(), lines(&o.stderr));
    ZErr::Mod(r)
}

fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        Value::Null => "None".into(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => format!(
            "[{}]",
            a.iter()
                .map(|x| match x {
                    Value::String(s) => format!("'{s}'"),
                    o => py_str(o),
                })
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Object(_) => "{}".into(),
    }
}

#[derive(Clone, Debug)]
struct Vdev {
    role: Option<String>,
    vtype: String,
    disks: Vec<String>,
}

struct Zpool<'a> {
    ctx: &'a Ctx<'a>,
    name: String,
    disable_new_features: bool,
    force: bool,
    pool_properties: Map<String, Value>,
    filesystem_properties: Map<String, Value>,
    mountpoint: Option<String>,
    altroot: Option<String>,
    temp_name: Option<String>,
    vdevs: Option<Vec<Vdev>>,
    desired_devices: std::collections::BTreeSet<String>,
    zpool_cmd: String,
    zfs_cmd: String,
    changed: bool,
}

impl<'a> Zpool<'a> {
    fn run(&self, args: &[String]) -> Result<crate::conn::Output> {
        let cmd = args.iter().map(|s| q(s)).collect::<Vec<_>>().join(" ");
        self.ctx.conn.exec(&format!("LANGUAGE=C LC_ALL=C {cmd}"))
    }
    fn run_check(&self, args: &[String]) -> ZR<crate::conn::Output> {
        let o = self.run(args)?;
        if o.rc != 0 {
            return Err(cmdfail(args, &o));
        }
        Ok(o)
    }
    fn resolve_device(&self, device: &str) -> Result<String> {
        let mut path = device.to_string();
        if !device.starts_with('/') {
            let mut found = None;
            for sp in DEVICE_SEARCH_PATHS {
                let cand = format!("{sp}/{device}");
                let o = self.ctx.conn.exec(&format!("test -e {}", q(&cand)))?;
                if o.rc == 0 {
                    found = Some(cand);
                    break;
                }
            }
            let Some(p) = found else {
                return Ok(device.to_string());
            };
            path = p;
        }
        let o = self
            .ctx
            .conn
            .exec(&format!("realpath {} 2>/dev/null", q(&path)))?;
        if o.rc == 0 && !o.stdout.trim().is_empty() {
            Ok(o.stdout.trim().to_string())
        } else {
            Ok(path)
        }
    }
    fn strip_partition(&self, device: &str) -> String {
        let path = std::path::Path::new(device);
        let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or(device);
        let pats = [
            r"^(.+?)-part\d+$",
            r"^(.+\d)p\d+$",
            r"^([hsv]d[a-zA-Z]+)\d+$",
            r"^(xvd[a-zA-Z]+)\d+$",
        ];
        for p in pats {
            if let Ok(re) = regex::Regex::new(p)
                && let Some(c) = re.captures(fname)
            {
                let base = c.get(1).map(|m| m.as_str()).unwrap_or("");
                let parent = path.parent().and_then(|p| p.to_str()).unwrap_or("");
                if parent.is_empty() {
                    return base.to_string();
                }
                return format!("{}/{}", parent.trim_end_matches('/'), base);
            }
        }
        device.to_string()
    }
    fn base_device(&self, device: &str) -> String {
        if !device.starts_with("/dev/") || self.desired_devices.contains(device) {
            return device.to_string();
        }
        self.strip_partition(device)
    }
    fn exists(&self) -> Result<bool> {
        let o = self.run(&[self.zpool_cmd.clone(), "list".into(), self.name.clone()])?;
        Ok(o.rc == 0)
    }
    fn create(&mut self) -> ZR<Map<String, Value>> {
        let mut args = vec![self.zpool_cmd.clone(), "create".into()];
        if self.disable_new_features {
            args.push("-d".into());
        }
        if self.force {
            args.push("-f".into());
        }
        if self.ctx.check {
            args.push("-n".into());
        }
        for (k, v) in &self.pool_properties {
            args.push("-o".into());
            args.push(format!("{k}={}", py_str(v)));
        }
        for (k, v) in &self.filesystem_properties {
            args.push("-O".into());
            args.push(format!("{k}={}", py_str(v)));
        }
        if let Some(m) = &self.mountpoint {
            args.push("-m".into());
            args.push(m.clone());
        }
        if let Some(r) = &self.altroot {
            args.push("-R".into());
            args.push(r.clone());
        }
        if let Some(t) = &self.temp_name {
            args.push("-t".into());
            args.push(t.clone());
        }
        args.push(self.name.clone());
        if let Some(vs) = &self.vdevs {
            for v in vs {
                if let Some(role) = &v.role {
                    args.push(role.clone());
                }
                let vt = if v.vtype.is_empty() {
                    "stripe"
                } else {
                    &v.vtype
                };
                if vt != "stripe" {
                    args.push(vt.to_string());
                }
                args.extend(v.disks.iter().cloned());
            }
        }
        let o = self.run_check(&args)?;
        self.changed = true;
        let mut d = Map::new();
        if self.ctx.check {
            d.insert("prepared".into(), o.stdout.into());
        }
        Ok(d)
    }
    fn destroy(&mut self) -> ZR<()> {
        if self.ctx.check {
            self.changed = true;
            return Ok(());
        }
        self.run_check(&[self.zpool_cmd.clone(), "destroy".into(), self.name.clone()])?;
        self.changed = true;
        Ok(())
    }
    fn list_pool_properties(&self) -> ZR<Map<String, Value>> {
        let o = self.run_check(&[
            self.zpool_cmd.clone(),
            "get".into(),
            "-H".into(),
            "-o".into(),
            "property,value".into(),
            "all".into(),
            self.name.clone(),
        ])?;
        let mut m = Map::new();
        for line in o.stdout.lines() {
            if let Some((p, v)) = line.split_once('\t') {
                m.insert(p.to_string(), Value::String(v.to_string()));
            }
        }
        Ok(m)
    }
    fn set_pool_properties_if_changed(&mut self) -> ZR<Map<String, Value>> {
        let current = self.list_pool_properties()?;
        let mut before = Map::new();
        let mut after = Map::new();
        let mut changes: Vec<(String, String, Option<String>)> = vec![];
        for (prop, value) in &self.pool_properties {
            let sv = py_str(value);
            let cur = current.get(prop).and_then(|v| v.as_str()).map(String::from);
            if cur.as_deref() != Some(sv.as_str()) {
                before.insert(
                    prop.clone(),
                    match &cur {
                        Some(s) => Value::String(s.clone()),
                        None => Value::Null,
                    },
                );
                after.insert(prop.clone(), Value::String(sv.clone()));
                changes.push((prop.clone(), sv, cur));
                self.changed = true;
            }
        }
        for (prop, sv, _) in &changes {
            if !self.ctx.check {
                self.run_check(&[
                    self.zpool_cmd.clone(),
                    "set".into(),
                    format!("{prop}={sv}"),
                    self.name.clone(),
                ])?;
            }
        }
        let mut diff = Map::new();
        let mut b = Map::new();
        b.insert("pool_properties".into(), Value::Object(before));
        let mut a = Map::new();
        a.insert("pool_properties".into(), Value::Object(after));
        diff.insert("before".into(), Value::Object(b));
        diff.insert("after".into(), Value::Object(a));
        Ok(diff)
    }
    fn list_filesystem_properties(&self) -> ZR<Map<String, Value>> {
        let o = self.run_check(&[
            self.zfs_cmd.clone(),
            "get".into(),
            "-H".into(),
            "-o".into(),
            "property,value".into(),
            "all".into(),
            self.name.clone(),
        ])?;
        let mut m = Map::new();
        for line in o.stdout.lines() {
            if let Some((p, v)) = line.split_once('\t') {
                m.insert(p.to_string(), Value::String(v.to_string()));
            }
        }
        Ok(m)
    }
    fn set_filesystem_properties_if_changed(&mut self) -> ZR<Map<String, Value>> {
        let current = self.list_filesystem_properties()?;
        let mut before = Map::new();
        let mut after = Map::new();
        let mut changes = vec![];
        for (prop, value) in &self.filesystem_properties {
            let sv = py_str(value);
            let cur = current.get(prop).and_then(|v| v.as_str()).map(String::from);
            if cur.as_deref() != Some(sv.as_str()) {
                before.insert(
                    prop.clone(),
                    match &cur {
                        Some(s) => Value::String(s.clone()),
                        None => Value::Null,
                    },
                );
                after.insert(prop.clone(), Value::String(sv.clone()));
                changes.push((prop.clone(), sv));
                self.changed = true;
            }
        }
        for (prop, sv) in &changes {
            if !self.ctx.check {
                self.run_check(&[
                    self.zfs_cmd.clone(),
                    "set".into(),
                    format!("{prop}={sv}"),
                    self.name.clone(),
                ])?;
            }
        }
        let mut diff = Map::new();
        let mut b = Map::new();
        b.insert("filesystem_properties".into(), Value::Object(before));
        let mut a = Map::new();
        a.insert("filesystem_properties".into(), Value::Object(after));
        diff.insert("before".into(), Value::Object(b));
        diff.insert("after".into(), Value::Object(a));
        Ok(diff)
    }
    fn get_current_layout(&self) -> ZR<Vec<Value>> {
        let o = self.run_check(&[
            self.zpool_cmd.clone(),
            "status".into(),
            "-P".into(),
            "-L".into(),
            self.name.clone(),
        ])?;
        let mut vdevs: Vec<Value> = vec![];
        let mut current: Option<Map<String, Value>> = None;
        let mut role: Option<String> = None;
        let mut in_config = false;
        let group_re = regex::Regex::new(r"^(mirror|raidz\d?)-\d+$").unwrap();
        let flush = |vdevs: &mut Vec<Value>, current: &mut Option<Map<String, Value>>| {
            if let Some(c) = current.take() {
                vdevs.push(Value::Object(c));
            }
        };
        for line in o.stdout.lines() {
            if !in_config {
                if line.trim_start().starts_with("config:") {
                    in_config = true;
                }
                continue;
            }
            if line.trim().is_empty() || line.trim_start().starts_with("NAME") {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.is_empty() {
                continue;
            }
            let device = parts[0];
            if device == self.name {
                continue;
            }
            if matches!(device, "logs" | "cache" | "spares" | "special" | "dedup") {
                flush(&mut vdevs, &mut current);
                role = Some(if device == "spares" {
                    "spare".into()
                } else {
                    device.trim_end_matches('s').to_string()
                });
                continue;
            }
            if let Some(c) = group_re.captures(device) {
                flush(&mut vdevs, &mut current);
                let mut m = Map::new();
                m.insert("type".into(), c[1].to_string().into());
                m.insert("disks".into(), Value::Array(vec![]));
                if let Some(r) = &role {
                    m.insert("role".into(), r.clone().into());
                }
                current = Some(m);
                continue;
            }
            if device.starts_with('/') {
                let base = self.base_device(device);
                if let Some(c) = &mut current {
                    if let Some(Value::Array(a)) = c.get_mut("disks") {
                        a.push(Value::String(base));
                    }
                } else {
                    let mut entry = Map::new();
                    entry.insert("type".into(), "stripe".into());
                    entry.insert("disks".into(), Value::Array(vec![base.into()]));
                    if let Some(r) = &role {
                        entry.insert("role".into(), r.clone().into());
                    }
                    vdevs.push(Value::Object(entry));
                }
            }
        }
        flush(&mut vdevs, &mut current);
        Ok(vdevs)
    }
    fn split_stripes(&self, vdevs: &[Vdev]) -> Vec<Vdev> {
        let mut out = vec![];
        for v in vdevs {
            if v.vtype.is_empty() || v.vtype == "stripe" {
                for d in &v.disks {
                    out.push(Vdev {
                        role: v.role.clone(),
                        vtype: "stripe".into(),
                        disks: vec![d.clone()],
                    });
                }
            } else {
                out.push(v.clone());
            }
        }
        out
    }
    fn normalize_vdev(&self, vdev: &Vdev, resolve: bool) -> Value {
        let vtype = match vdev.vtype.as_str() {
            "" => "stripe",
            "raidz" => "raidz1",
            other => other,
        };
        let mut disks: Vec<String> = if resolve {
            vdev.disks
                .iter()
                .map(|d| self.resolve_device(d).unwrap_or_else(|_| d.clone()))
                .collect()
        } else {
            vdev.disks.clone()
        };
        disks.sort();
        let mut m = Map::new();
        m.insert("type".into(), vtype.to_string().into());
        m.insert(
            "disks".into(),
            Value::Array(disks.into_iter().map(Value::from).collect()),
        );
        if let Some(r) = &vdev.role {
            m.insert("role".into(), r.clone().into());
        }
        Value::Object(m)
    }
    fn normalize_vdevs(&self, vdevs: &[Vdev], resolve: bool) -> Vec<Value> {
        let mut split = self.split_stripes(vdevs);
        split.sort_by(|a, b| {
            let ar = a.role.clone().unwrap_or_default();
            let br = b.role.clone().unwrap_or_default();
            ar.cmp(&br).then_with(|| {
                let at = if a.vtype.is_empty() {
                    "stripe"
                } else {
                    &a.vtype
                };
                let bt = if b.vtype.is_empty() {
                    "stripe"
                } else {
                    &b.vtype
                };
                at.cmp(bt)
            })
        });
        let mut out: Vec<Value> = split
            .iter()
            .map(|v| self.normalize_vdev(v, resolve))
            .collect();
        // Normalize ordering by role, type, disks exactly as Python sorted(key=...)
        out.sort_by_key(|v| {
            let o = v.as_object().unwrap();
            let role = o
                .get("role")
                .and_then(|r| r.as_str())
                .unwrap_or("")
                .to_string();
            let tp = o
                .get("type")
                .and_then(|r| r.as_str())
                .unwrap_or("")
                .to_string();
            let disks: Vec<String> = o
                .get("disks")
                .and_then(|d| d.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            (role, tp, disks)
        });
        out
    }
    fn diff_layout(&mut self) -> ZR<Map<String, Value>> {
        let current_v = self.get_current_layout()?;
        let current_parsed = self.values_to_vdevs(&current_v);
        let current = self.normalize_vdevs(&current_parsed, false);
        let desired = self.normalize_vdevs(self.vdevs.as_deref().unwrap_or(&[]), true);
        if current != desired {
            self.changed = true;
        }
        let mut before = Map::new();
        before.insert("vdevs".into(), Value::Array(current));
        let mut after = Map::new();
        after.insert("vdevs".into(), Value::Array(desired));
        let mut d = Map::new();
        d.insert("before".into(), Value::Object(before));
        d.insert("after".into(), Value::Object(after));
        Ok(d)
    }
    fn values_to_vdevs(&self, vals: &[Value]) -> Vec<Vdev> {
        vals.iter()
            .filter_map(|v| {
                let o = v.as_object()?;
                Some(Vdev {
                    role: o.get("role").and_then(|r| r.as_str()).map(String::from),
                    vtype: o
                        .get("type")
                        .and_then(|r| r.as_str())
                        .unwrap_or("stripe")
                        .to_string(),
                    disks: o
                        .get("disks")
                        .and_then(|d| d.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(String::from))
                                .collect()
                        })
                        .unwrap_or_default(),
                })
            })
            .collect()
    }
    fn add_vdevs(&mut self) -> ZR<Map<String, Value>> {
        let invalid: Vec<&String> = self
            .pool_properties
            .keys()
            .filter(|k| k.as_str() != "ashift")
            .collect();
        if !invalid.is_empty() {
            let items = invalid
                .iter()
                .map(|k| format!("'{k}'"))
                .collect::<Vec<_>>()
                .join(", ");
            eprintln!("[WARNING]: zpool add only supports 'ashift', ignoring: [{items}]");
        }
        let diff = self.diff_layout()?;
        let before_vdevs = diff
            .get("before")
            .and_then(|b| b.get("vdevs"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let desired = self.vdevs.clone().unwrap_or_default();
        let mut to_add: Vec<Vdev> = vec![];
        for v in self.split_stripes(&desired) {
            let n = self.normalize_vdev(&v, true);
            if !before_vdevs.contains(&n) {
                to_add.push(v);
            }
        }
        if to_add.is_empty() {
            return Ok(Map::new());
        }
        let mut args = vec![self.zpool_cmd.clone(), "add".into()];
        if self.force {
            args.push("-f".into());
        }
        if self.ctx.check {
            args.push("-n".into());
        }
        if let Some(ashift) = self.pool_properties.get("ashift") {
            args.push("-o".into());
            args.push(format!("ashift={}", py_str(ashift)));
        }
        args.push(self.name.clone());
        for v in &to_add {
            if let Some(role) = &v.role {
                args.push(role.clone());
            }
            let vt = if v.vtype.is_empty() {
                "stripe"
            } else {
                &v.vtype
            };
            if vt != "stripe" {
                args.push(vt.to_string());
            }
            args.extend(v.disks.iter().cloned());
        }
        let o = self.run_check(&args)?;
        self.changed = true;
        let mut d = Map::new();
        if self.ctx.check {
            d.insert("prepared".into(), o.stdout.into());
        }
        Ok(d)
    }
    fn list_vdevs_with_names(&self) -> ZR<Vec<Value>> {
        let o = self.run_check(&[
            self.zpool_cmd.clone(),
            "status".into(),
            "-P".into(),
            "-L".into(),
            self.name.clone(),
        ])?;
        let mut in_cfg = false;
        let mut saw_pool = false;
        let mut vdevs: Vec<Value> = vec![];
        let mut current: Option<Map<String, Value>> = None;
        let group_re = regex::Regex::new(r"^(mirror|raidz\d?)\-\d+$").unwrap();
        let flush = |vdevs: &mut Vec<Value>, current: &mut Option<Map<String, Value>>| {
            if let Some(c) = current.take() {
                vdevs.push(Value::Object(c));
            }
        };
        for line in o.stdout.lines() {
            if !in_cfg {
                if line.trim_start().starts_with("config:") {
                    in_cfg = true;
                }
                continue;
            }
            if line.trim().is_empty() || line.trim_start().starts_with("NAME") {
                continue;
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.is_empty() {
                continue;
            }
            let device = parts[0];
            if !saw_pool {
                if device == self.name {
                    saw_pool = true;
                }
                continue;
            }
            if group_re.is_match(device) || matches!(device, "cache" | "logs" | "spares") {
                flush(&mut vdevs, &mut current);
                let vt = if matches!(device, "cache" | "logs" | "spares") {
                    "stripe"
                } else if device.starts_with("mirror") {
                    "mirror"
                } else {
                    "raidz"
                };
                let mut m = Map::new();
                m.insert("name".into(), device.into());
                m.insert("type".into(), vt.into());
                m.insert("disks".into(), Value::Array(vec![]));
                current = Some(m);
                continue;
            }
            if device.starts_with('/') {
                let base = self.base_device(device);
                if let Some(c) = &mut current {
                    if let Some(Value::Array(a)) = c.get_mut("disks") {
                        a.push(Value::String(base));
                    }
                    continue;
                }
                let mut m = Map::new();
                m.insert("name".into(), base.clone().into());
                m.insert("type".into(), "stripe".into());
                m.insert("disks".into(), Value::Array(vec![base.into()]));
                vdevs.push(Value::Object(m));
            }
        }
        flush(&mut vdevs, &mut current);
        Ok(vdevs)
    }
    fn remove_vdevs(&mut self) -> ZR<Map<String, Value>> {
        let current = self.list_vdevs_with_names()?;
        let mut current_disks = std::collections::BTreeSet::new();
        for v in &current {
            if let Some(a) = v.get("disks").and_then(|d| d.as_array()) {
                for d in a {
                    if let Some(s) = d.as_str() {
                        current_disks.insert(s.to_string());
                    }
                }
            }
        }
        let mut gone: Vec<String> = current_disks
            .iter()
            .filter(|d| !self.desired_devices.contains(*d))
            .cloned()
            .collect();
        let mut to_remove: Vec<String> = vec![];
        for v in &current {
            let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let has_gone = v
                .get("disks")
                .and_then(|d| d.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str())
                        .any(|s| gone.iter().any(|g| g == s))
                })
                .unwrap_or(false);
            if has_gone {
                to_remove.push(name.to_string());
            }
        }
        let _ = &mut gone;
        if to_remove.is_empty() {
            return Ok(Map::new());
        }
        let mut args = vec![self.zpool_cmd.clone(), "remove".into()];
        if self.ctx.check {
            args.push("-n".into());
        }
        args.push(self.name.clone());
        args.extend(to_remove.iter().cloned());
        let o = self.run_check(&args)?;
        self.changed = true;
        let mut d = Map::new();
        if self.ctx.check {
            d.insert("prepared".into(), o.stdout.into());
            return Ok(d);
        }
        let before: Vec<Value> = current
            .iter()
            .filter_map(|v| v.get("name").and_then(|n| n.as_str()).map(Value::from))
            .collect();
        let after: Vec<Value> = before
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|n| !to_remove.iter().any(|r| r == n))
            .map(Value::from)
            .collect();
        let mut b = Map::new();
        b.insert("vdevs".into(), Value::Array(before));
        let mut a = Map::new();
        a.insert("vdevs".into(), Value::Array(after));
        d.insert("before".into(), Value::Object(b));
        d.insert("after".into(), Value::Object(a));
        Ok(d)
    }
}

pub(super) fn zpool(a: &Args, ctx: &Ctx) -> Result<Res> {
    match zpool_inner(a, ctx) {
        Ok(r) => Ok(r),
        Err(ZErr::Mod(r)) => Ok(r),
        Err(ZErr::Io(e)) => Err(e),
    }
}

fn zpool_inner(a: &Args, ctx: &Ctx) -> ZR<Res> {
    let name = st(a, "name").unwrap_or_default();
    if name.is_empty() {
        return Err(ZErr::Mod(fail("missing required arguments: name")));
    }
    let state = st(a, "state").unwrap_or_else(|| "present".into());
    if state != "present" && state != "absent" {
        return Err(ZErr::Mod(fail(format!(
            "value of state must be one of: absent, present, got: {state}"
        ))));
    }
    let disable_new_features = bo(a, "disable_new_features", false);
    let force = bo(a, "force", false);
    let mut pool_properties = Map::new();
    if let Some(Value::Object(m)) = a.get("pool_properties") {
        for (k, v) in m {
            pool_properties.insert(
                k.clone(),
                match v {
                    Value::Bool(true) => Value::String("on".into()),
                    Value::Bool(false) => Value::String("off".into()),
                    other => other.clone(),
                },
            );
        }
    }
    let mut filesystem_properties = Map::new();
    if let Some(Value::Object(m)) = a.get("filesystem_properties") {
        for (k, v) in m {
            filesystem_properties.insert(
                k.clone(),
                match v {
                    Value::Bool(true) => Value::String("on".into()),
                    Value::Bool(false) => Value::String("off".into()),
                    other => other.clone(),
                },
            );
        }
    }
    let mountpoint = st(a, "mountpoint");
    let altroot = st(a, "altroot");
    let temp_name = st(a, "temp_name");
    let mut vdevs: Option<Vec<Vdev>> = None;
    if let Some(Value::Array(arr)) = a.get("vdevs") {
        let mut vs = vec![];
        for (idx, item) in arr.iter().enumerate() {
            let o = item.as_object().cloned().unwrap_or_default();
            let disks_val = o.get("disks").cloned().unwrap_or(Value::Null);
            if state != "absent" {
                let disks = disks_val.as_array();
                if disks.is_none() || disks.map(|d| d.is_empty()).unwrap_or(true) {
                    return Err(ZErr::Mod(fail(format!(
                        "vdev #{}: at least one disk is required (got: {})",
                        idx + 1,
                        py_str(&disks_val)
                    ))));
                }
            }
            let role = o.get("role").and_then(|r| r.as_str()).map(String::from);
            let vtype = o
                .get("type")
                .and_then(|t| t.as_str())
                .unwrap_or("stripe")
                .to_string();
            let disks: Vec<String> = disks_val
                .as_array()
                .map(|d| {
                    d.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            vs.push(Vdev { role, vtype, disks });
        }
        vdevs = Some(vs);
    }
    let zpool_cmd = match super::pkgmgr::find_bin_fail(ctx, "zpool")? {
        Ok(p) => p,
        Err(r) => return Err(ZErr::Mod(r)),
    };
    let zfs_cmd = match super::pkgmgr::find_bin_fail(ctx, "zfs")? {
        Ok(p) => p,
        Err(r) => return Err(ZErr::Mod(r)),
    };
    let mut z = Zpool {
        ctx,
        name: name.clone(),
        disable_new_features,
        force,
        pool_properties,
        filesystem_properties,
        mountpoint,
        altroot,
        temp_name,
        vdevs: vdevs.clone(),
        desired_devices: Default::default(),
        zpool_cmd,
        zfs_cmd,
        changed: false,
    };
    if let Some(vs) = &vdevs {
        let mut set = std::collections::BTreeSet::new();
        for v in vs {
            for d in &v.disks {
                if let Ok(p) = z.resolve_device(d) {
                    set.insert(p);
                }
            }
        }
        z.desired_devices = set;
    }
    let mut result = Map::new();
    result.insert("name".into(), name.clone().into());
    result.insert("state".into(), state.clone().into());
    let mut diff = Map::new();
    if state == "present" {
        if z.exists()? {
            let vdev_layout_diff;
            let mut add_diff = Map::new();
            let mut remove_diff = Map::new();
            if z.vdevs.is_none() {
                vdev_layout_diff = Map::new();
            } else {
                vdev_layout_diff = z.diff_layout()?;
                add_diff = z.add_vdevs()?;
                remove_diff = z.remove_vdevs()?;
            }
            let pool_diff = z.set_pool_properties_if_changed()?;
            let fs_diff = z.set_filesystem_properties_if_changed()?;
            let mut before = Map::new();
            let mut after = Map::new();
            for d in [&vdev_layout_diff, &pool_diff, &fs_diff] {
                if let Some(Value::Object(o)) = d.get("before") {
                    before.extend(o.clone());
                }
                if let Some(Value::Object(o)) = d.get("after") {
                    after.extend(o.clone());
                }
            }
            diff.insert("before".into(), Value::Object(before));
            diff.insert("after".into(), Value::Object(after));
            if ctx.check {
                let mut prepared = String::new();
                for d in [&add_diff, &remove_diff] {
                    if let Some(p) = d.get("prepared").and_then(|v| v.as_str()) {
                        if !prepared.is_empty() {
                            prepared.push('\n');
                        }
                        prepared.push_str(p);
                    }
                }
                diff.insert("prepared".into(), prepared.into());
            }
        } else if z.vdevs.is_none() {
            return Err(ZErr::Mod(fail(format!(
                "vdevs is required to create the pool {name}"
            ))));
        } else if ctx.check {
            let d = z.create()?;
            diff = d;
        } else {
            let before_vdevs: Vec<Value> = vec![];
            let desired_vdevs = z.normalize_vdevs(z.vdevs.as_deref().unwrap_or(&[]), false);
            z.create()?;
            let mut before = Map::new();
            before.insert("state".into(), "absent".into());
            before.insert("vdevs".into(), Value::Array(before_vdevs));
            let mut after = Map::new();
            after.insert("state".into(), state.clone().into());
            after.insert("vdevs".into(), Value::Array(desired_vdevs));
            diff.insert("before".into(), Value::Object(before));
            diff.insert("after".into(), Value::Object(after));
        }
    } else {
        // absent
        if z.exists()? {
            let before_vdevs = z.get_current_layout()?;
            z.destroy()?;
            let mut before = Map::new();
            before.insert("state".into(), "present".into());
            before.insert("vdevs".into(), Value::Array(before_vdevs));
            let mut after = Map::new();
            after.insert("state".into(), state.clone().into());
            after.insert("vdevs".into(), Value::Array(vec![]));
            diff.insert("before".into(), Value::Object(before));
            diff.insert("after".into(), Value::Object(after));
        }
    }
    diff.insert("before_header".into(), name.clone().into());
    diff.insert("after_header".into(), name.clone().into());
    result.insert("diff".into(), Value::Object(diff));
    result.insert("changed".into(), z.changed.into());
    Ok(result)
}
