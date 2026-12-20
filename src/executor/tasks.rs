//! Runner: tasks.
#![allow(unused_imports)]
use super::loops::with_transform;
use super::*;

impl Runner {
    // ---------- tag selection ----------

    pub(super) fn selected(&self, t: &Task) -> bool {
        let tags = to_list(t.kw.get("tags"));
        if tags.iter().any(|x| self.opts.skip_tags.contains(x)) {
            return false;
        }
        let hit = tags.iter().any(|x| self.opts.tags.contains(x));
        if tags.iter().any(|x| x == "never") && !hit {
            return false;
        }
        if self.opts.tags.is_empty() {
            return true;
        }
        hit || tags.iter().any(|x| x == "always")
    }

    // ---------- single task on a host ----------

    pub(super) fn exec_item(
        &self,
        h: &mut Host,
        t: &Task,
        env: &TaskEnv,
        item: Option<(&str, &Value)>,
    ) -> ItemOut {
        let mut vars = self.task_vars(h, t, env, item);
        let fail = |msg: String| {
            let mut r = Map::new();
            r.insert("failed".into(), true.into());
            r.insert("changed".into(), false.into());
            r.insert("msg".into(), msg.into());
            ItemOut {
                res: r,
                kind: Kind::Failed,
            }
        };
        // when
        if let Some(w) = t.kw.get("when") {
            let conds: Vec<Value> = match w {
                Value::Array(a) => a.clone(),
                o => vec![o.clone()],
            };
            for c in conds {
                let ok = match &c {
                    Value::Bool(b) => Ok(*b),
                    Value::String(s) => self.templar.eval_bool(s, &vars),
                    Value::Null => Ok(true),
                    o => Ok(loose_bool(o).unwrap_or(true)),
                };
                match ok {
                    Ok(true) => {}
                    Ok(false) => {
                        let mut r = Map::new();
                        r.insert("skipped".into(), true.into());
                        r.insert("changed".into(), false.into());
                        r.insert("skip_reason".into(), "Conditional result was False".into());
                        r.insert("false_condition".into(), c);
                        return ItemOut {
                            res: r,
                            kind: Kind::Skipped,
                        };
                    }
                    Err(e) => return fail(format!("{e:#}")),
                }
            }
        }
        // ansible semantics: `retries: N` means N retries AFTER the initial run
        // (total attempts = N + 1); `until` without `retries` defaults to 3 retries
        // (4 attempts). The registered `attempts` on final failure is total-1.
        let retrying = t.kw.contains_key("until") || t.kw.contains_key("retries");
        let retries_cfg = t.kw.get("retries").and_then(|v| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        });
        let total_attempts: u64 = match retries_cfg {
            Some(r) => r.saturating_add(1),
            None if t.kw.contains_key("until") => 4,
            None => 1,
        };
        let delay =
            t.kw.get("delay")
                .and_then(|v| {
                    v.as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .unwrap_or(5);
        let mut tries = 0u64;
        loop {
            tries += 1;
            let mut out = self.run_module_once(h, t, env, &mut vars);
            if retrying {
                let done = match t.kw.get("until") {
                    Some(until) => {
                        let reg = t.kw.get("register").and_then(|r| r.as_str()).unwrap_or("_");
                        let mut v2 = vars.clone();
                        v2.insert(reg.into(), Value::Object(out.res.clone()));
                        match until {
                            Value::String(s) => self.templar.eval_bool(s, &v2).unwrap_or(false),
                            o => loose_bool(o).unwrap_or(true),
                        }
                    }
                    None => out.kind != Kind::Failed && out.kind != Kind::Unreachable,
                };
                if done {
                    out.res.insert("attempts".into(), tries.into());
                    return out;
                }
                if out.kind != Kind::Unreachable && tries < total_attempts {
                    let label = match (&t.role, &t.name) {
                        (Some(r), Some(n)) => format!("{r} : {n}"),
                        (None, Some(n)) => n.clone(),
                        (_, None) => t.module.clone(),
                    };
                    let mut text = format!(
                        "FAILED - RETRYING: [{}]: {label} ({} retries left).",
                        h.name,
                        total_attempts - (tries + 1)
                    );
                    // DefaultCallback.v2_runner_retry appends the result when
                    // `_run_is_verbose(result, verbosity=2)` (verbosity > 2 or
                    // `_ansible_verbose_always`, unless `_ansible_verbose_override`).
                    let verbose_always = t.module == "debug"
                        || out
                            .res
                            .get("_ansible_verbose_always")
                            .map(|v| match v {
                                Value::Bool(b) => *b,
                                Value::Null => false,
                                _ => true,
                            })
                            .unwrap_or(false);
                    let verbose_override = out
                        .res
                        .get("_ansible_verbose_override")
                        .map(|v| match v {
                            Value::Bool(b) => *b,
                            Value::Null => false,
                            _ => true,
                        })
                        .unwrap_or(false);
                    if self.opts.verbose > 2 || (verbose_always && !verbose_override) {
                        let mut cb = out.res.clone();
                        cb.insert("attempts".into(), Value::from(tries + 1));
                        cb.insert("retries".into(), Value::from(total_attempts));
                        for k in cb.keys().cloned().collect::<Vec<_>>() {
                            if k.starts_with("_ansible_")
                                || matches!(
                                    k.as_str(),
                                    "exception" | "warnings" | "deprecations" | "failed"
                                )
                                || (self.opts.verbose < 3
                                    && matches!(k.as_str(), "invocation" | "diff"))
                            {
                                cb.remove(&k);
                            }
                        }
                        text.push_str(&format!(
                            "Result was: {}",
                            crate::pyfmt::json_dumps(&Value::Object(cb), Some(4), true, false)
                        ));
                    }
                    self.sink.emit(&Event::Message { text });
                    std::thread::sleep(std::time::Duration::from_secs(delay));
                    continue;
                }
                if out.kind != Kind::Unreachable {
                    out.kind = Kind::Failed;
                    out.res.insert("failed".into(), true.into());
                    out.res
                        .insert("attempts".into(), Value::from(total_attempts - 1));
                    out.res.entry("msg").or_insert("Retries exhausted".into());
                }
            }
            return out;
        }
    }

    pub(super) fn exec_task(&self, h: &mut Host, t: &Task, env: &TaskEnv) -> TaskRun {
        let mut run = TaskRun::default();
        let base_vars = self.task_vars(h, t, env, None);
        let hn = h.name.clone();
        let no_log = t.kw.get("no_log").and_then(loose_bool).unwrap_or(false);
        let loop_ctl =
            t.kw.get("loop_control")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
        let loop_var = loop_ctl
            .get("loop_var")
            .and_then(|v| v.as_str())
            .unwrap_or("item")
            .to_string();
        let index_var = loop_ctl
            .get("index_var")
            .and_then(|v| v.as_str())
            .map(String::from);
        let items: Option<Vec<Value>> = match t.kw.get("loop") {
            None => None,
            Some(l) => match self.templar.render_value(l, &base_vars).and_then(|v| {
                match t.kw.get("_with").and_then(|w| w.as_str()) {
                    Some(w) => with_transform(w, v, t, env.play).map(Value::Array),
                    None => Ok(v),
                }
            }) {
                Ok(Value::Array(a)) => {
                    if t.kw.contains_key("_flatten_loop") {
                        Some(
                            a.into_iter()
                                .flat_map(|x| match x {
                                    Value::Array(i) => i,
                                    o => vec![o],
                                })
                                .collect(),
                        )
                    } else {
                        Some(a)
                    }
                }
                Ok(other) => {
                    run.events.push(Event::HostResult { host: hn.clone(), status: "failed".into(), module: t.module.clone(), item: None, ignored: false, result: json!({"msg": format!("Invalid data passed to 'loop', it requires a list, got: {}", other)}) });
                    h.failed = true;
                    h.stats.failed += 1;
                    return run;
                }
                Err(e) => {
                    run.events.push(Event::HostResult {
                        host: hn.clone(),
                        status: "failed".into(),
                        module: t.module.clone(),
                        item: None,
                        ignored: false,
                        result: json!({"msg": format!("{e:#}")}),
                    });
                    h.failed = true;
                    h.stats.failed += 1;
                    return run;
                }
            },
        };
        let mut results: Vec<Value> = vec![];
        let (mut any_changed, mut any_failed, mut any_unreach, mut all_skipped) =
            (false, false, false, true);
        let mut any_chg_raw = false;
        let list: Vec<Option<Value>> = match &items {
            Some(v) => v.iter().cloned().map(Some).collect(),
            None => vec![None],
        };
        for (idx, it) in list.iter().enumerate() {
            let mut local_overlay;
            let env2;
            let envr: &TaskEnv = if let Some(item_v) = it {
                local_overlay = env.overlay.clone();
                if let Some(iv) = &index_var {
                    local_overlay.insert(iv.clone(), idx.into());
                }
                let n = list.len();
                let mut al = json!({
                    "index": idx + 1, "index0": idx, "first": idx == 0, "last": idx + 1 == n,
                    "length": n, "revindex": n - idx, "revindex0": n - idx - 1,
                });
                if loop_ctl
                    .get("extended")
                    .and_then(loose_bool)
                    .unwrap_or(false)
                {
                    al["allitems"] = Value::Array(list.iter().flatten().cloned().collect());
                    if idx > 0 {
                        al["previtem"] = list[idx - 1].clone().unwrap_or(Value::Null);
                    }
                    if idx + 1 < n {
                        al["nextitem"] = list[idx + 1].clone().unwrap_or(Value::Null);
                    }
                }
                let _ = item_v;
                local_overlay.insert("ansible_loop".into(), al);
                env2 = TaskEnv {
                    play: env.play,
                    hostvars: env.hostvars,
                    groups: env.groups,
                    play_hosts: env.play_hosts,
                    overlay: &local_overlay,
                };
                &env2
            } else {
                env
            };
            let mut out = self.exec_item(h, t, envr, it.as_ref().map(|v| (loop_var.as_str(), v)));
            if let Some(v) = it {
                out.res.insert(loop_var.clone(), v.clone());
                out.res
                    .insert("ansible_loop_var".into(), loop_var.clone().into());
                if let Some(iv) = &index_var {
                    out.res
                        .insert("ansible_index_var".into(), iv.clone().into());
                }
            }
            let label = it.as_ref().map(|v| {
                let l = loop_ctl
                    .get("label")
                    .and_then(|l| l.as_str())
                    .and_then(|l| {
                        let mut vv = base_vars.clone();
                        vv.insert(loop_var.clone(), v.clone());
                        self.templar.render_string(l, &vv).ok()
                    });
                l.unwrap_or_else(|| match v {
                    Value::Array(_) | Value::Object(_) | Value::Bool(_) => crate::pyfmt::py_repr(v),
                    o => vstr(o),
                })
            });
            let label = if no_log && label.is_some() {
                Some("(censored due to no_log)".to_string())
            } else {
                label
            };
            // the registered result stays complete; only the displayed copy is censored
            let mut ev_res = out.res.clone();
            if no_log {
                let keep = |k: &str| out.res.get(k).cloned();
                ev_res = Map::from_iter([
                    (
                        "censored".to_string(),
                        Value::from(
                            "the output has been hidden due to the fact that 'no_log: true' was specified for this result",
                        ),
                    ),
                    ("changed".into(), keep("changed").unwrap_or(false.into())),
                    ("failed".into(), keep("failed").unwrap_or(false.into())),
                ]);
                ev_res.insert("_ansible_no_log".into(), true.into());
            }
            if let Some(d) =
                t.kw.get("delegate_to")
                    .and_then(|d| self.templar.render_string(&vstr(d), &base_vars).ok())
                && d != hn
            {
                ev_res.insert("_ansible_delegated_to".into(), d.into());
            }
            run.events.push(Event::HostResult {
                host: hn.clone(),
                status: out.kind.as_str().into(),
                module: t.module.clone(),
                item: label,
                ignored: if out.kind == Kind::Unreachable {
                    t.kw.get("ignore_unreachable")
                        .and_then(loose_bool)
                        .unwrap_or(false)
                } else {
                    t.kw.get("ignore_errors")
                        .and_then(loose_bool)
                        .unwrap_or(false)
                },
                result: Value::Object(ev_res),
            });
            any_changed |= out.kind == Kind::Changed;
            any_chg_raw |= out
                .res
                .get("changed")
                .and_then(|c| c.as_bool())
                .unwrap_or(false);
            any_failed |= out.kind == Kind::Failed;
            any_unreach |= out.kind == Kind::Unreachable;
            all_skipped &= out.kind == Kind::Skipped;
            // Ansible keeps going through the remaining items after a failure, except when
            // the host is unreachable
            let stop = out.kind == Kind::Unreachable;
            results.push(Value::Object(out.res));
            if stop {
                break;
            }
        }
        if items.is_some()
            && any_failed
            && t.kw
                .get("ignore_errors")
                .and_then(loose_bool)
                .unwrap_or(false)
        {
            run.events.push(Event::Message {
                text: "...ignoring".into(),
            });
        }
        if items.as_ref().is_some_and(|v| v.is_empty()) {
            run.events.push(Event::HostResult {
                host: hn.clone(),
                status: "skipped".into(),
                module: t.module.clone(),
                item: None,
                ignored: false,
                result: json!({"changed": false, "skipped": true, "skip_reason": "No items in the list"}),
            });
        }
        if items.is_some() && all_skipped && !results.is_empty() {
            run.events.push(Event::HostResult {
                host: hn.clone(),
                status: "skipped".into(),
                module: t.module.clone(),
                item: None,
                ignored: false,
                result: json!({"skipped": true, "skip_reason": "All items skipped"}),
            });
        }
        let agg: Map<String, Value> = if items.is_some() {
            let mut m = Map::new();
            m.insert("changed".into(), any_changed.into());
            m.insert("failed".into(), any_failed.into());
            let msg = if any_failed {
                "One or more items failed"
            } else if all_skipped && !results.is_empty() {
                "All items skipped"
            } else {
                "All items completed"
            };
            if results.is_empty() {
                m.insert("skipped".into(), true.into());
                m.insert("skip_reason".into(), "No items in the list".into());
            } else {
                m.insert("msg".into(), msg.into());
                if all_skipped {
                    m.insert("skipped".into(), true.into());
                }
            }
            m.insert("results".into(), Value::Array(results.clone()));
            m
        } else {
            match results.pop() {
                Some(Value::Object(o)) => o,
                _ => Map::new(),
            }
        };
        self.record_custom_stats(&h.name, &agg);
        if let Some(reg) = t.kw.get("register").and_then(|r| r.as_str()) {
            let mut stored = agg.clone();
            stored.shift_remove("_ansible_verbose_always");
            // ansible strips `_ansible_verbose_always` from loop item results too
            if let Some(Value::Array(rs)) = stored.get_mut("results") {
                for r in rs {
                    if let Some(m) = r.as_object_mut() {
                        m.shift_remove("_ansible_verbose_always");
                    }
                }
            }
            h.dynv.insert(reg.into(), Value::Object(stored));
            h.unsafe_keys.insert(reg.into());
            run.touched.push(reg.into());
        }
        if let Some(Value::Object(f)) = agg.get("ansible_facts") {
            run.touched.extend(f.keys().cloned());
            if t.module == "setup" {
                run.touched.push("ansible_facts".into());
            }
        }
        if let Some(Value::Array(rs)) = agg.get("results") {
            for r in rs {
                if let Some(Value::Object(f)) = r.get("ansible_facts") {
                    run.touched.extend(f.keys().cloned());
                }
            }
        }
        if any_changed {
            for n in to_list(t.kw.get("notify"))
                .into_iter()
                .chain(std::iter::empty())
            {
                let name = self.templar.render_string(&n, &base_vars).unwrap_or(n);
                h.notified.insert(name);
            }
            if let Some(Value::Array(a)) = t.kw.get("notify") {
                for n in a {
                    let s = vstr(n);
                    h.notified
                        .insert(self.templar.render_string(&s, &base_vars).unwrap_or(s));
                }
            }
        }
        let ignore =
            t.kw.get("ignore_errors")
                .and_then(loose_bool)
                .unwrap_or(false);
        let ignore_unreach =
            t.kw.get("ignore_unreachable")
                .and_then(loose_bool)
                .unwrap_or(false);
        if any_unreach {
            if ignore_unreach {
                // ignored unreachable hosts count as ok + ignored, not unreachable
                h.stats.ok += 1;
                h.stats.ignored += 1;
            } else {
                h.stats.unreachable += 1;
            }
            if !ignore_unreach {
                h.failed = true;
                h.last_fail = Some((
                    t.name.clone().unwrap_or_default(),
                    Value::Object(agg.clone()),
                ));
            }
        } else if any_failed {
            if ignore {
                h.stats.ignored += 1;
                h.stats.ok += 1;
                if any_chg_raw {
                    h.stats.changed += 1;
                }
            } else {
                h.failed = true;
                h.stats.failed += 1;
                h.last_fail = Some((
                    t.name.clone().unwrap_or_default(),
                    Value::Object(agg.clone()),
                ));
            }
        } else if all_skipped && !results.is_empty()
            || items.as_ref().is_some_and(|v| v.is_empty())
            || (items.is_none() && agg.get("skipped").and_then(|s| s.as_bool()) == Some(true))
        {
            h.stats.skipped += 1;
        } else {
            h.stats.ok += 1;
            if any_changed {
                h.stats.changed += 1;
            }
        }
        run
    }

    /// Collect `ansible_stats` from a `set_stats` result (single or loop items) into the
    /// per-run / per-host custom stats map, following real AggregateStats semantics:
    /// aggregate=true merges (dict via merge_hash, numbers/strings/lists via `+`),
    /// mismatched types are ignored; aggregate=false overwrites.
    fn record_custom_stats(&self, host: &str, agg: &Map<String, Value>) {
        let mut entries: Vec<&Value> = vec![];
        if let Some(v) = agg.get("ansible_stats") {
            entries.push(v);
        }
        if let Some(Value::Array(rs)) = agg.get("results") {
            for r in rs {
                if let Some(v) = r.get("ansible_stats") {
                    entries.push(v);
                }
            }
        }
        if entries.is_empty() {
            return;
        }
        fn merge_hash(base: &Value, new: &Value) -> Value {
            match (base, new) {
                (Value::Object(a), Value::Object(b)) => {
                    let mut out = a.clone();
                    for (k, v) in b {
                        let merged = match out.get(k) {
                            Some(old) => merge_hash(old, v),
                            None => v.clone(),
                        };
                        out.insert(k.clone(), merged);
                    }
                    Value::Object(out)
                }
                _ => new.clone(),
            }
        }
        fn py_type(v: &Value) -> &'static str {
            match v {
                Value::Null => "none",
                Value::Bool(_) => "bool",
                Value::Number(n) if n.is_f64() => "float",
                Value::Number(_) => "int",
                Value::String(_) => "str",
                Value::Array(_) => "list",
                Value::Object(_) => "dict",
            }
        }
        let mut cs = self.custom_stats.lock().unwrap();
        for st in entries {
            let per_host = st
                .get("per_host")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let aggregate = st
                .get("aggregate")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let Some(data) = st.get("data").and_then(|v| v.as_object()) else {
                continue;
            };
            let target = if per_host { host } else { "_run" };
            if !cs.contains_key(target) {
                cs.insert(target.to_string(), Value::Object(Map::new()));
            }
            let entry = cs.get_mut(target).unwrap().as_object_mut().unwrap();
            for (k, v) in data {
                if !aggregate {
                    entry.insert(k.clone(), v.clone());
                    continue;
                }
                match entry.get(k).cloned() {
                    None => {
                        entry.insert(k.clone(), v.clone());
                    }
                    Some(old) => {
                        if py_type(&old) != py_type(v) {
                            continue;
                        }
                        let merged = match (&old, v) {
                            (Value::Object(_), Value::Object(_)) => merge_hash(&old, v),
                            (Value::Number(a), Value::Number(b)) => {
                                match (a.as_i64(), b.as_i64()) {
                                    (Some(x), Some(y)) => Value::from(x + y),
                                    _ => Value::from(
                                        a.as_f64().unwrap_or(0.0) + b.as_f64().unwrap_or(0.0),
                                    ),
                                }
                            }
                            (Value::String(a), Value::String(b)) => {
                                Value::String(format!("{a}{b}"))
                            }
                            (Value::Array(a), Value::Array(b)) => {
                                Value::Array(a.iter().chain(b.iter()).cloned().collect())
                            }
                            (Value::Bool(a), Value::Bool(b)) => Value::from(*a || *b),
                            _ => old.clone(),
                        };
                        entry.insert(k.clone(), merged);
                    }
                }
            }
        }
    }
}
