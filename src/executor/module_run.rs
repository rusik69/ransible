//! Runner: execute one module call on one host (connection, become, async, retries).
#![allow(unused_imports)]
use super::*;

/// Modules whose results never carry `ansible_parsed` (ansible-core 2.22):
/// these are implemented as action plugins only (no module JSON is parsed),
/// plus the command family members that bypass module execution (raw, script).
const UNPARSED_MODULES: &[&str] = &[
    "debug",
    "set_fact",
    "add_host",
    "meta",
    "gather_facts",
    "noop",
    "group_by",
    "include_vars",
    "assert",
    "fail",
    "pause",
    "set_stats",
    "validate_argument_spec",
    "wait_for_connection",
    "fetch",
    "script",
    "raw",
];

impl Runner {
    pub(super) fn run_module_once(
        &self,
        h: &mut Host,
        t: &Task,
        env: &TaskEnv,
        vars: &mut Vars,
    ) -> ItemOut {
        let fail = |msg: String, unreachable: bool| {
            let mut r = Map::new();
            if !unreachable {
                r.insert("failed".into(), true.into());
            }
            r.insert("changed".into(), false.into());
            if unreachable {
                r.insert("unreachable".into(), true.into());
            }
            r.insert("msg".into(), msg.into());
            if !unreachable {
                r.insert("exception".into(), "(traceback unavailable)".into());
            }
            ItemOut {
                res: r,
                kind: if unreachable {
                    Kind::Unreachable
                } else {
                    Kind::Failed
                },
            }
        };
        let mut args = match self.templar.render_value(&t.args, vars) {
            Ok(v) if v.is_object() => match crate::modules::strip_omit(v) {
                Value::Object(m) => m,
                _ => unreachable!(),
            },
            Ok(_) => return fail("module arguments must be a mapping".into(), false),
            Err(e) => {
                let text = format!("{e:#}");
                // lookup failures read like Ansible's "Finalization of task args" error
                if let Some(msg) = lookup_error_message(&text)
                    && let Value::Object(argmap) = &t.args
                {
                    let arg = argmap
                        .iter()
                        .find(|(_, v)| self.templar.render_value(v, vars).is_err())
                        .map(|(k, _)| k.clone())
                        .unwrap_or_default();
                    let mut msg = msg;
                    if let Some(raw) = argmap.get(&arg).and_then(|v| v.as_str()) {
                        let short = msg
                            .strip_prefix("The lookup plugin '")
                            .and_then(|s| s.split('\'').next())
                            .unwrap_or("");
                        if let Ok(re) =
                            regex::Regex::new(r#"(?:lookup|query)\(\s*['"]([\w.]+)['"]"#)
                        {
                            for c in re.captures_iter(raw) {
                                let full = &c[1];
                                if full.rsplit('.').next() == Some(short) {
                                    msg = msg.replacen(
                                        &format!("'{short}'"),
                                        &format!("'{full}'"),
                                        1,
                                    );
                                    break;
                                }
                            }
                        }
                    }
                    let fq =
                        t.kw.get("_fqcn")
                            .and_then(|v| v.as_str())
                            .map(String::from)
                            .unwrap_or_else(|| format!("ansible.builtin.{}", t.module));
                    // a task-level failure (not a module result): no `changed`/`exception` keys
                    let mut out = fail(
                        format!(
                            "Task failed: Finalization of task args for '{fq}' failed: Error while resolving value for '{arg}': {msg}"
                        ),
                        false,
                    );
                    out.res.shift_remove("changed");
                    out.res.shift_remove("exception");
                    return out;
                }
                return fail(text, false);
            }
        };
        // module_defaults: entries keyed by module name (short or FQCN); task args win
        if let Some(Value::Object(md)) = t.kw.get("module_defaults") {
            let short = t.module.rsplit('.').next().unwrap_or(&t.module).to_string();
            for (k, dv) in md {
                let kshort = k.rsplit('.').next().unwrap_or(k);
                if (k == &t.module || kshort == short)
                    && let Ok(Value::Object(d)) = self.templar.render_value(dv, vars)
                {
                    for (dk, dval) in d {
                        args.entry(dk).or_insert(dval);
                    }
                }
            }
        }
        // connection
        let delegate =
            t.kw.get("delegate_to")
                .and_then(|d| self.templar.render_string(&vstr(d), vars).ok());
        let (mut conn, cvars) = match &delegate {
            Some(d) if *d != h.name => {
                let dv = self.inv.read().unwrap().vars_for(d);
                (self.make_conn(&dv, d), dv)
            }
            _ => (self.make_conn(vars, &h.name), vars.clone()),
        };
        // Interpreter discovery (ansible.executor.interpreter_discovery): real
        // ansible probes a fallback list of Python interpreters on the target
        // and records `discovered_interpreter_python` in ansible_facts (with a
        // warning) unless `ansible_python_interpreter` is set explicitly.
        let short_mod = t.module.rsplit('.').next().unwrap_or(&t.module);
        let module_uses_python = !matches!(
            short_mod,
            "debug"
                | "set_fact"
                | "add_host"
                | "meta"
                | "noop"
                | "group_by"
                | "include_vars"
                | "assert"
                | "fail"
                | "pause"
                | "set_stats"
                | "validate_argument_spec"
                | "wait_for_connection"
                | "raw"
                | "script"
        );
        let mut python_path: Option<String> = h.python_interp.clone();
        let mut discovered_now: Option<String> = None;
        let mut discovery_warning: Option<String> = None;
        let check_early = match t.kw.get("check_mode").and_then(loose_bool) {
            Some(b) => b,
            None => self.opts.check,
        };
        // tasks skipped by the check-mode guard never execute a module, so real
        // ansible never triggers interpreter discovery for them
        let check_skipped = check_early
            && matches!(
                short_mod,
                "uri"
                    | "wait_for"
                    | "tempfile"
                    | "expect"
                    | "wait_for_connection"
                    | "raw"
                    | "script"
            );
        if module_uses_python && !check_skipped {
            let implicit_local = matches!(h.name.as_str(), "localhost" | "127.0.0.1")
                && !self.inv.read().unwrap().hosts.contains(&h.name);
            let explicit = vars
                .get("ansible_python_interpreter")
                .filter(|v| !v.is_null())
                .map(vstr)
                .or_else(|| crate::config::get().interpreter_python.clone())
                .or_else(|| std::env::var("ANSIBLE_PYTHON_INTERPRETER").ok())
                .unwrap_or_default()
                .trim()
                .to_string();
            if !explicit.is_empty() && explicit != "auto" && explicit != "auto_silent" {
                python_path = Some(explicit);
                h.python_interp = python_path.clone();
            } else if implicit_local {
                // implicit localhost runs with the controller interpreter; no discovery
                python_path = Some("/usr/bin/python3".to_string());
                h.python_interp = python_path.clone();
            } else if let Some(cached) = self
                .discovered_interpreters
                .lock()
                .unwrap()
                .get(&h.name)
                .cloned()
            {
                h.python_probed = true;
                h.python_interp = cached.clone();
                h.discovered_interp = cached.clone();
                python_path = cached;
            } else if let Some(p) = h
                .facts
                .get("ansible_facts")
                .and_then(|v| v.get("discovered_interpreter_python"))
                .and_then(|v| v.as_str())
                .map(String::from)
                .or_else(|| {
                    h.facts
                        .get("discovered_interpreter_python")
                        .and_then(|v| v.as_str())
                        .map(String::from)
                })
            {
                // reuse a discovered fact (from cache or an earlier gather) like real
                h.python_probed = true;
                h.python_interp = Some(p.clone());
                h.discovered_interp = Some(p.clone());
                python_path = Some(p);
            } else if h.python_probed {
                python_path = h.discovered_interp.clone();
            } else {
                h.python_probed = true;
                let silent = explicit == "auto_silent";
                let fallback: Vec<String> = vars
                    .get("ansible_interpreter_python_fallback")
                    .and_then(|v| match v {
                        Value::Array(a) => Some(a.iter().map(vstr).collect::<Vec<_>>()),
                        Value::String(s) => Some(
                            s.split(',')
                                .map(|x| x.trim().to_string())
                                .filter(|x| !x.is_empty())
                                .collect(),
                        ),
                        _ => None,
                    })
                    .filter(|v: &Vec<String>| !v.is_empty())
                    .unwrap_or_else(|| {
                        [
                            "python3.15",
                            "python3.14",
                            "python3.13",
                            "python3.12",
                            "python3.11",
                            "python3.10",
                            "python3.9",
                            "/usr/bin/python3",
                            "python3",
                        ]
                        .iter()
                        .map(|s| s.to_string())
                        .collect()
                    });
                let cmd = format!(
                    "echo FOUND; {}; echo ENDFOUND",
                    fallback
                        .iter()
                        .map(|p| format!("command -v '{}'", p.replace('\'', "'\\''")))
                        .collect::<Vec<_>>()
                        .join("; ")
                );
                let found = conn.exec(&cmd).ok().and_then(|o| {
                    let mut between = false;
                    let mut found = None;
                    for l in o.stdout.lines() {
                        let t = l.trim();
                        if t == "FOUND" {
                            between = true;
                            continue;
                        }
                        if t == "ENDFOUND" {
                            break;
                        }
                        if between && t.starts_with('/') {
                            found = Some(t.to_string());
                            break;
                        }
                    }
                    found
                });
                // No Python on the target is fine: ransible's modules and fact
                // probes are native/shell.  Only record discovery metadata and
                // warn when an interpreter actually exists (or like real, warn
                // when no candidate exists at all).
                self.discovered_interpreters
                    .lock()
                    .unwrap()
                    .insert(h.name.clone(), found.clone());
                if let Some(path) = found {
                    h.python_interp = Some(path.clone());
                    h.discovered_interp = Some(path.clone());
                    python_path = Some(path.clone());
                    discovered_now = Some(path.clone());
                    if !silent {
                        let msg = format!(
                            "Host '{}' is using the discovered Python interpreter at '{}', but future installation of another Python interpreter could cause a different interpreter to be discovered.",
                            h.name, path
                        );
                        eprintln!(
                            "[WARNING]: {} See https://docs.ansible.com/ansible-core/2.22/reference_appendices/interpreter_discovery.html for more information.",
                            msg
                        );
                        discovery_warning = Some(msg);
                    }
                } else if !silent {
                    let tried: Vec<String> = fallback.iter().map(|p| format!("'{p}'")).collect();
                    eprintln!(
                        "[WARNING]: No python interpreters found for host '{}' (tried [{}]).",
                        h.name,
                        tried.join(", ")
                    );
                }
            }
        }
        let truthy = |k: &str, vs: &Vars| -> Option<bool> {
            t.kw.get(k).map(|v| match v {
                Value::String(s) if s.contains("{{") => self
                    .templar
                    .render_str(s, vs)
                    .ok()
                    .and_then(|x| loose_bool(&x))
                    .unwrap_or(false),
                o => loose_bool(o).unwrap_or(false),
            })
        };
        let want_become = truthy("become", vars)
            .or_else(|| cvars.get("ansible_become").and_then(loose_bool))
            .unwrap_or(false);
        if want_become {
            let bu =
                t.kw.get("become_user")
                    .map(vstr)
                    .or_else(|| cvars.get("ansible_become_user").map(vstr))
                    .unwrap_or_else(|| "root".into());
            conn.become_user = Some(self.templar.render_string(&bu, vars).unwrap_or(bu));
            if let Some(m) =
                t.kw.get("become_method")
                    .map(vstr)
                    .or_else(|| cvars.get("ansible_become_method").map(vstr))
            {
                conn.become_method = m.rsplit('.').next().unwrap_or("sudo").to_string();
            }
            if conn.become_method == "runas" {
                return fail(
                    "become method 'runas' is for Windows targets, which ransible does not support"
                        .into(),
                    false,
                );
            }
            conn.become_flags =
                t.kw.get("become_flags")
                    .map(vstr)
                    .or_else(|| cvars.get("ansible_become_flags").map(vstr))
                    .filter(|f| !f.is_empty());
            conn.become_exe = cvars.get("ansible_become_exe").map(vstr);
        }
        if let Some(Value::Object(e)) = t.kw.get("environment") {
            for (k, v) in e {
                if let Ok(r) = self.templar.render_string(&vstr(v), vars) {
                    conn.env.push((k.clone(), r));
                }
            }
        }
        let async_secs = t.kw.get("async").and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        });
        let poll =
            t.kw.get("poll")
                .and_then(|v| {
                    v.as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .unwrap_or(15);
        let check = match t.kw.get("check_mode").and_then(loose_bool) {
            Some(b) => b,
            None => self.opts.check,
        };
        let diff =
            t.kw.get("diff")
                .and_then(loose_bool)
                .unwrap_or(self.opts.diff);
        let hn = h.name.clone();
        let play_dir: PathBuf = env.play.dir.clone();
        let mctx = Ctx {
            host: &hn,
            conn: &conn,
            vars,
            templar: &self.templar,
            check,
            diff,
            dir: &t.dir,
            play_dir: &play_dir,
            python: python_path.as_deref(),
        };
        let result = match (async_secs, poll, t.module.as_str()) {
            (Some(secs), 0, "command" | "shell") => {
                modules::async_start(&t.module, &args, &mctx, secs)
            }
            _ => modules::run(&t.module, &args, &mctx),
        };
        let mut res = match result {
            Ok(r) => r,
            Err(e) => return fail(format!("{e:#}"), false),
        };
        // async with polling runs to completion here; Ansible still reports the job bookkeeping keys
        if async_secs.is_some() && poll > 0 && matches!(t.module.as_str(), "command" | "shell") {
            let jid = format!(
                "j{}.{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() % 1_000_000_000_000)
                    .unwrap_or(0),
                std::process::id()
            );
            let home = conn
                .exec("echo $HOME")
                .map(|o| o.stdout.trim().to_string())
                .unwrap_or_default();
            res.insert("ansible_job_id".into(), jid.clone().into());
            res.insert("started".into(), true.into());
            res.insert("finished".into(), true.into());
            res.insert(
                "results_file".into(),
                format!("{home}/.ansible_async/{jid}").into(),
            );
        }
        // propagate interpreter discovery like ActionBase._execute_module
        if matches!(short_mod, "setup" | "gather_facts")
            && let Some(p) = h.discovered_interp.clone()
            && let Value::Object(m) = res
                .entry("ansible_facts")
                .or_insert_with(|| Value::Object(Map::new()))
        {
            m.entry("discovered_interpreter_python")
                .or_insert_with(|| Value::from(p));
        }
        if let Some(path) = &discovered_now {
            if let Value::Object(m) = res
                .entry("ansible_facts")
                .or_insert_with(|| Value::Object(Map::new()))
            {
                m.insert(
                    "discovered_interpreter_python".into(),
                    Value::from(path.clone()),
                );
            }
            if let Some(msg) = &discovery_warning
                && let Value::Array(a) = res
                    .entry("warnings")
                    .or_insert_with(|| Value::Array(vec![]))
            {
                a.push(Value::from(msg.clone()));
            }
        }
        // unreachable detection
        if res.get("rc").and_then(|r| r.as_i64()) == Some(255) && !conn.local {
            let se = res.get("stderr").and_then(|s| s.as_str()).unwrap_or("");
            if [
                "Could not resolve",
                "Connection refused",
                "Permission denied",
                "timed out",
                "No route to host",
                "Host key verification",
                "Connection closed",
            ]
            .iter()
            .any(|m| se.contains(m))
            {
                return fail(
                    format!(
                        "Task failed: Failed to connect to the host via ssh: {}",
                        se.trim()
                    ),
                    true,
                );
            }
        }
        if t.module == "add_host"
            && let Some(Value::Object(ah)) = res.get("add_host")
        {
            let name = ah
                .get("host_name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            let groups: Vec<String> = ah
                .get("groups")
                .and_then(|g| g.as_array())
                .map(|g| {
                    g.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let vars = ah
                .get("host_vars")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            self.inv.write().unwrap().add_dynamic(&name, &groups, vars);
        }
        if t.module == "group_by"
            && let Some(g) = res.get("add_group").and_then(|g| g.as_str())
        {
            let parents: Vec<String> = res
                .get("parent_groups")
                .and_then(|p| p.as_array())
                .map(|p| {
                    p.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let mut inv = self.inv.write().unwrap();
            inv.add_to_group(&h.name, g);
            for p in parents {
                inv.add_child_group(&p, g);
            }
        }
        res.entry("changed").or_insert(false.into());
        let skipped = res
            .get("skipped")
            .and_then(|f| f.as_bool())
            .unwrap_or(false);
        // ansible-core 2.22 marks results of executed modules with `ansible_parsed: true`;
        // action-plugin-only tasks never get the key, and skipped tasks don't either
        // (the module was not executed, so there was no JSON to parse).
        let short = t.module.rsplit('.').next().unwrap_or(&t.module);
        let no_parsed = res.remove(crate::modules::NO_PARSED_MARKER).is_some();
        if !UNPARSED_MODULES.contains(&short) && !skipped && !no_parsed {
            res.insert("ansible_parsed".into(), true.into());
        }
        let mut failed = res.get("failed").and_then(|f| f.as_bool()).unwrap_or(false);
        if failed && !res.contains_key("exception") {
            // Ansible adds this placeholder to every module failure
            res.insert("exception".into(), "(traceback unavailable)".into());
        }
        let mut changed = res
            .get("changed")
            .and_then(|f| f.as_bool())
            .unwrap_or(false);
        // changed_when / failed_when
        if t.kw.contains_key("changed_when") || t.kw.contains_key("failed_when") {
            let reg =
                t.kw.get("register")
                    .and_then(|r| r.as_str())
                    .unwrap_or("result")
                    .to_string();
            let mut v2 = vars.clone();
            v2.insert(reg, Value::Object(res.clone()));
            let ev = |k: &str, v2: &Vars| -> Option<Result<bool>> {
                t.kw.get(k).map(|c| {
                    let conds = match c {
                        Value::Array(a) => a.clone(),
                        o => vec![o.clone()],
                    };
                    let mut all = true;
                    for c in conds {
                        let b = match &c {
                            Value::String(s) => self.templar.eval_bool(s, v2)?,
                            o => loose_bool(o).unwrap_or(false),
                        };
                        all &= b;
                    }
                    Ok(all)
                })
            };
            match ev("changed_when", &v2) {
                Some(Ok(b)) => {
                    changed = b;
                    res.insert("changed_when_result".into(), b.into());
                }
                Some(Err(e)) => return fail(format!("{e:#}"), false),
                None => {}
            }
            match ev("failed_when", &v2) {
                Some(Ok(b)) => {
                    failed = b;
                    if b && !res.contains_key("msg") {
                        res.insert(
                            "msg".into(),
                            "Task failed: Action failed: A 'failed_when' expression evaluated to 'True'."
                                .into(),
                        );
                        res.insert("failed_when_result".into(), true.into());
                    }
                }
                Some(Err(e)) => return fail(format!("{e:#}"), false),
                None => {}
            }
        }
        res.insert("changed".into(), changed.into());
        if failed {
            res.insert("failed".into(), true.into());
        } else {
            // Ansible always reports `failed: false` on success
            res.insert("failed".into(), false.into());
        }
        // Ansible's result dict starts with changed/failed (visible through `to_json` of a register)
        {
            let mut ordered = Map::new();
            for k in ["changed", "failed"] {
                if let Some(v) = res.shift_remove(k) {
                    ordered.insert(k.to_string(), v);
                }
            }
            for (k, v) in std::mem::take(&mut res) {
                ordered.insert(k, v);
            }
            res = ordered;
        }
        // facts
        if let Some(Value::Object(f)) = res.get("ansible_facts").cloned() {
            // ansible's namespace_facts strips the `ansible_` prefix from facts for
            // templating EXCEPT `ansible_local`, which keeps its prefix (and is also
            // promoted to a top-level var). Mirror that here.
            let deprefix = |k: &str| -> String {
                if k == "ansible_local" {
                    k.to_string()
                } else {
                    k.strip_prefix("ansible_").unwrap_or(k).to_string()
                }
            };
            if t.module == "setup" {
                let stripped: Map<String, Value> =
                    f.iter().map(|(k, v)| (deprefix(k), v.clone())).collect();
                h.facts
                    .insert("ansible_facts".into(), Value::Object(stripped));
            } else if !matches!(t.module.as_str(), "set_fact" | "include_vars") {
                let mut cur = match h.facts.get("ansible_facts") {
                    Some(Value::Object(o)) => o.clone(),
                    _ => Map::new(),
                };
                for (k, v) in &f {
                    cur.insert(deprefix(k), v.clone());
                }
                h.facts.insert("ansible_facts".into(), Value::Object(cur));
            }
            let is_fact_mod = !matches!(t.module.as_str(), "set_fact" | "include_vars");
            for (k, v) in f {
                if is_fact_mod {
                    h.facts.insert(k, v);
                } else {
                    h.unsafe_keys.remove(&k);
                    h.dynv.insert(k, v);
                }
            }
        }
        let kind = if failed {
            Kind::Failed
        } else if skipped {
            Kind::Skipped
        } else if changed {
            Kind::Changed
        } else {
            Kind::Ok
        };
        ItemOut { res, kind }
    }
}

/// "The lookup plugin 'x' failed: ..." / "... was not found." extracted from a template error.
fn lookup_error_message(text: &str) -> Option<String> {
    let inner = text.split("invalid operation: ").nth(1)?;
    let inner = inner.split(" (in ").next().unwrap_or(inner).trim();
    let plugin = |t: &str| -> Option<String> {
        let re = regex::Regex::new(r#"(?:lookup|query)\(\s*['"]([\w.]+)['"]"#).ok()?;
        re.captures(t).map(|c| c[1].to_string())
    };
    if let Some(p) = inner.strip_prefix("unsupported lookup plugin '") {
        let name = p.trim_end_matches('\'');
        return Some(format!("The lookup plugin '{name}' was not found."));
    }
    // only errors raised by lookups: the expression mentions lookup()/query()
    let name = plugin(text)?;
    Some(format!("The lookup plugin '{name}' failed: {inner}"))
}
