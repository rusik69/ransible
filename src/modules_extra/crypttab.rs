//! community.general.crypttab: manage encrypted block devices in /etc/crypttab.
//!
//! Mirrors the module's `Line`/`Options`/`Crypttab` model: entries are
//! `name backing_device [password|-|none] [opts]`, comments and malformed lines
//! are preserved verbatim, and the file (and its parent directories) is created
//! even in check mode before the state transition runs.
use super::*;
use crate::modules::add_file_facts;

#[derive(Clone)]
struct Opts(Vec<(String, Option<String>)>);

impl Opts {
    fn parse(s: Option<&str>) -> Opts {
        let mut v: Vec<(String, Option<String>)> = Vec::new();
        if let Some(s) = s {
            for part in s.split(',') {
                let (k, val) = match part.split_once('=') {
                    Some((k, val)) => (k.to_string(), Some(val.to_string())),
                    None => (part.to_string(), None),
                };
                if let Some(e) = v.iter_mut().find(|(ek, _)| *ek == k) {
                    e.1 = val;
                } else {
                    v.push((k, val));
                }
            }
        }
        Opts(v)
    }
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    fn set(&mut self, k: String, v: Option<String>) {
        if let Some(e) = self.0.iter_mut().find(|(ek, _)| *ek == k) {
            e.1 = v;
        } else {
            self.0.push((k, v));
        }
    }
    fn add(&mut self, other: &Opts) -> bool {
        let mut changed = false;
        for (k, v) in &other.0 {
            match self.0.iter().find(|(ek, _)| ek == k) {
                Some((_, cur)) => {
                    if cur != v {
                        changed = true;
                    }
                }
                None => changed = true,
            }
            self.set(k.clone(), v.clone());
        }
        changed
    }
    fn remove(&mut self, other: &Opts) -> bool {
        let mut changed = false;
        for (k, _) in &other.0 {
            if let Some(pos) = self.0.iter().position(|(ek, _)| ek == k) {
                self.0.remove(pos);
                changed = true;
            }
        }
        changed
    }
    fn same(&self, other: &Opts) -> bool {
        let mut a = self.0.clone();
        let mut b = other.0.clone();
        a.sort();
        b.sort();
        a == b
    }
    fn render(&self) -> String {
        self.0
            .iter()
            .map(|(k, v)| match v {
                None => k.clone(),
                Some(v) => format!("{k}={v}"),
            })
            .collect::<Vec<_>>()
            .join(",")
    }
}

struct CtLine {
    /// raw text of a non-entry line (comment, blank, or not 2-4 fields)
    raw: String,
    name: Option<String>,
    backing_device: Option<String>,
    password: Option<String>,
    opts: Opts,
}

impl CtLine {
    fn parse(line: &str) -> CtLine {
        let raw = line.trim_end_matches('\n').to_string();
        let fields: Vec<&str> = line.split_whitespace().collect();
        let valid =
            !line.trim().is_empty() && !line.starts_with('#') && (2..=4).contains(&fields.len());
        if valid {
            CtLine {
                raw,
                name: Some(fields[0].to_string()),
                backing_device: Some(fields[1].to_string()),
                password: fields.get(2).map(|s| s.to_string()),
                opts: Opts::parse(fields.get(3).copied()),
            }
        } else {
            CtLine {
                raw,
                name: None,
                backing_device: None,
                password: None,
                opts: Opts::parse(None),
            }
        }
    }
    fn new_entry(
        name: &str,
        backing_device: Option<&str>,
        password: Option<&str>,
        opts: Option<&str>,
    ) -> CtLine {
        CtLine {
            raw: String::new(),
            name: Some(name.to_string()),
            backing_device: backing_device.map(|s| s.to_string()),
            password: password.map(|s| s.to_string()),
            opts: Opts::parse(opts),
        }
    }
    fn valid(&self) -> bool {
        self.name.is_some() && self.backing_device.is_some()
    }
    fn render(&self) -> String {
        if !self.valid() {
            return self.raw.clone();
        }
        let mut fields = vec![
            self.name.clone().unwrap(),
            self.backing_device.clone().unwrap(),
        ];
        if self.password.is_some() || !self.opts.is_empty() {
            match &self.password {
                Some(p) => fields.push(p.clone()),
                None => fields.push("none".to_string()),
            }
        }
        if !self.opts.is_empty() {
            fields.push(self.opts.render());
        }
        fields.join(" ")
    }
    /// `Line.set(backing_device, password, opts)` — None leaves a field unchanged.
    fn set(
        &mut self,
        backing_device: Option<&str>,
        password: Option<&str>,
        opts: Option<&str>,
    ) -> bool {
        let mut changed = false;
        if let Some(b) = backing_device
            && self.backing_device.as_deref() != Some(b)
        {
            self.backing_device = Some(b.to_string());
            changed = true;
        }
        if let Some(p) = password
            && self.password.as_deref() != Some(p)
        {
            self.password = Some(p.to_string());
            changed = true;
        }
        if let Some(o) = opts {
            let new = Opts::parse(Some(o));
            if !self.opts.same(&new) {
                self.opts = new;
                changed = true;
            }
        }
        changed
    }
    fn remove(&mut self) {
        self.raw = String::new();
        self.name = None;
        self.backing_device = None;
    }
}

fn render_file(lines: &[CtLine]) -> String {
    let mut s = lines
        .iter()
        .map(|l| l.render())
        .collect::<Vec<_>>()
        .join("\n");
    if s.is_empty() {
        s.push('\n');
    }
    if !s.ends_with('\n') {
        s.push('\n');
    }
    s
}

fn opt_val(v: &Option<String>) -> Value {
    match v {
        Some(s) => Value::String(s.clone()),
        None => Value::Null,
    }
}

pub(super) fn crypttab(a: &Args, ctx: &Ctx) -> Result<Res> {
    let raw_name = st(a, "name");
    let state = st(a, "state");
    let mut missing = Vec::new();
    if raw_name.is_none() {
        missing.push("name");
    }
    if state.is_none() {
        missing.push("state");
    }
    if !missing.is_empty() {
        return Ok(fail(format!(
            "missing required arguments: {}",
            missing.join(", ")
        )));
    }
    let state = state.unwrap();
    if !["absent", "opts_absent", "opts_present", "present"].contains(&state.as_str()) {
        return Ok(fail(format!(
            "value of state must be one of: absent, opts_absent, opts_present, present, got: {state}"
        )));
    }
    let raw_name = raw_name.unwrap();
    let name = raw_name
        .strip_prefix("/dev/mapper/")
        .unwrap_or(&raw_name)
        .to_string();
    let backing_device = st(a, "backing_device");
    let password = st(a, "password");
    let opts = st(a, "opts");
    let path = st(a, "path").unwrap_or_else(|| "/etc/crypttab".into());

    // `fail_json(..., **module.params)` echoes the original params, and the result
    // gains file facts whenever `path` exists on disk (created below before the
    // entry checks run).
    let fail_params = |msg: String| -> Res {
        let mut r = fail(msg);
        r.insert("name".into(), raw_name.clone().into());
        r.insert("state".into(), state.clone().into());
        r.insert("backing_device".into(), opt_val(&backing_device));
        r.insert("password".into(), opt_val(&password));
        r.insert("opts".into(), opt_val(&opts));
        r.insert("path".into(), path.clone().into());
        add_file_facts(ctx, &mut r, &path);
        r
    };

    if state != "absent" && backing_device.is_none() && password.is_none() && opts.is_none() {
        return Ok(fail_params(
            "expected one or more of 'backing_device', 'password' or 'opts'".into(),
        ));
    }
    if state.contains("opts") && (backing_device.is_some() || password.is_some()) {
        return Ok(fail_params(format!(
            "cannot update 'backing_device' or 'password' when state={state}"
        )));
    }
    for (arg_name, arg) in [
        ("name", Some(&name)),
        ("backing_device", backing_device.as_ref()),
        ("password", password.as_ref()),
        ("opts", opts.as_ref()),
    ] {
        if let Some(v) = arg
            && (v.is_empty() || v.contains(' ') || v.contains('\t'))
        {
            return Ok(fail_params(format!(
                "invalid '{arg_name}': contains white space or is empty"
            )));
        }
    }

    // Crypttab(path) creates the file (and missing parent directories) before the
    // state checks — even in check mode.
    let dir = dir_of(&path);
    if let Err(e) = ctx.conn.exec(&format!(
        "mkdir -p {} && ( [ -e {p} ] || : > {p} )",
        q(&dir),
        p = q(&path)
    )) {
        return Ok(fail_params(format!(
            "failed to open and parse crypttab file: {e}"
        )));
    }
    let content = match ctx.conn.get_bytes(&path) {
        Ok(Some(b)) => String::from_utf8_lossy(&b).into_owned(),
        Ok(None) => String::new(),
        Err(e) => {
            return Ok(fail_params(format!(
                "failed to open and parse crypttab file: {e}"
            )));
        }
    };
    let mut lines: Vec<CtLine> = if content.is_empty() {
        Vec::new()
    } else {
        let mut parts: Vec<&str> = content.split('\n').collect();
        if parts.last() == Some(&"") {
            parts.pop();
        }
        parts.into_iter().map(CtLine::parse).collect()
    };
    let existing = lines
        .iter()
        .position(|l| l.valid() && l.name.as_deref() == Some(name.as_str()));
    if state.contains("present") && existing.is_none() && backing_device.is_none() {
        return Ok(fail_params(
            "'backing_device' required to add a new entry".into(),
        ));
    }

    let mut changed = false;
    let mut msg = "?".to_string();
    match state.as_str() {
        "absent" => {
            if let Some(i) = existing {
                lines[i].remove();
                changed = true;
                msg = "removed line".into();
            }
        }
        "present" => {
            if let Some(i) = existing {
                changed = lines[i].set(
                    backing_device.as_deref(),
                    password.as_deref(),
                    opts.as_deref(),
                );
                msg = "updated line".into();
            } else {
                lines.push(CtLine::new_entry(
                    &name,
                    backing_device.as_deref(),
                    password.as_deref(),
                    opts.as_deref(),
                ));
                changed = true;
                msg = "added line".into();
            }
        }
        "opts_present" => {
            if let Some(i) = existing {
                let newopts = Opts::parse(opts.as_deref());
                changed = lines[i].opts.add(&newopts);
                msg = "updated options".into();
            } else {
                lines.push(CtLine::new_entry(
                    &name,
                    backing_device.as_deref(),
                    password.as_deref(),
                    opts.as_deref(),
                ));
                changed = true;
                msg = "added line".into();
            }
        }
        "opts_absent" => {
            if let Some(i) = existing {
                let newopts = Opts::parse(opts.as_deref());
                changed = lines[i].opts.remove(&newopts);
                msg = "removed options".into();
            }
        }
        _ => {}
    }

    if changed && !ctx.check {
        let body = render_file(&lines);
        ctx.conn.put(&path, body.as_bytes(), None)?;
    }

    let mut r = res(changed);
    r.insert("msg".into(), msg.into());
    r.insert("name".into(), raw_name.into());
    r.insert("state".into(), state.into());
    r.insert("backing_device".into(), opt_val(&backing_device));
    r.insert("password".into(), opt_val(&password));
    r.insert("opts".into(), opt_val(&opts));
    r.insert("path".into(), path.clone().into());
    add_file_facts(ctx, &mut r, &path);
    Ok(r)
}
