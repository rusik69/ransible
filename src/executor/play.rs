//! Runner: play.
#![allow(unused_imports)]
use super::*;
use std::io::IsTerminal as _;

impl Runner {
    /// The `groups` magic variable from the current inventory.
    pub(super) fn groups_json(&self) -> Value {
        let inv = self.inv.read().unwrap();
        let mut groups = Map::new();
        for g in inv.groups.keys() {
            groups.insert(
                g.clone(),
                Value::Array(
                    inv.group_hosts_ordered(g)
                        .into_iter()
                        .map(Value::from)
                        .collect(),
                ),
            );
        }
        Value::Object(groups)
    }

    // ---------- plays ----------

    /// `--list-tasks`: tasks with their explicit tags; static imports are expanded, dynamic includes are not.
    pub(super) fn list_tasks(&self, tasks: &[Task], play: &Play, out: &mut Vec<String>, all: bool) {
        for t in tasks {
            if t.is_block {
                self.list_tasks(&t.block, play, out, all);
                self.list_tasks(&t.rescue, play, out, all);
                self.list_tasks(&t.always, play, out, all);
                continue;
            }
            match t.module.as_str() {
                "import_tasks" => {
                    let file = t
                        .args
                        .get("file")
                        .or(t.args.get("_raw_params"))
                        .map(vstr)
                        .unwrap_or_default();
                    let cands = [
                        t.dir.join("tasks").join(&file),
                        t.dir.join(&file),
                        play.dir.join(&file),
                    ];
                    if let Some(p) = cands.iter().find(|c| c.is_file())
                        && let Ok(v) = crate::playbook::read_yaml(p)
                        && let Ok(mut ts) = crate::playbook::parse_tasks(&v, &t.dir)
                    {
                        if let Some(r) = &t.role {
                            crate::playbook::tag_role(&mut ts, r);
                        }
                        apply_inherit(&t.kw, &mut ts);
                        self.list_tasks(&ts, play, out, all);
                        continue;
                    }
                }
                "import_role" => {
                    let name = t.args.get("name").map(vstr).unwrap_or_default();
                    let tf = t.args.get("tasks_from").map(vstr);
                    let mut roles = vec![];
                    let mut seen = HashSet::new();
                    if self
                        .load_role_tree(
                            &name,
                            &play.dir,
                            tf.as_deref(),
                            &Map::new(),
                            &mut seen,
                            &mut roles,
                            true,
                        )
                        .is_ok()
                    {
                        for (r, _) in roles {
                            let mut ts = r.tasks.clone();
                            apply_inherit(&t.kw, &mut ts);
                            self.list_tasks(&ts, play, out, all);
                        }
                        continue;
                    }
                }
                _ => {}
            }
            if !all && !self.selected(t) {
                continue;
            }
            let mut tags: Vec<String> = to_list(t.kw.get("tags"))
                .into_iter()
                .filter(|x| t.role.as_deref() != Some(x.as_str()))
                .collect();
            tags.sort();
            tags.dedup();
            let name = match (&t.name, &t.role) {
                (Some(n), Some(r)) => format!("{r} : {n}"),
                (Some(n), None) => n.clone(),
                (None, _) => t.module.clone(),
            };
            out.push(format!("      {name}\tTAGS: [{}]", tags.join(", ")));
        }
    }

    /// One play pass over `batch` (gather facts, pre_tasks, roles, tasks, post_tasks, handlers).
    pub(super) fn run_batch(
        &self,
        ps: &mut PlayState,
        batch: &[usize],
        role_tasks: &[Task],
        ov: &Map<String, Value>,
    ) -> Result<()> {
        let play = ps.play;
        // DEFAULT_GATHERING (ANSIBLE_GATHERING / [defaults] gathering):
        // implicit gathers per play (ignoring the cache); explicit gathers only
        // when the play sets gather_facts explicitly; smart gathers cache misses.
        let gathering = crate::config::get()
            .gathering
            .as_deref()
            .unwrap_or("implicit")
            .trim()
            .to_lowercase();
        let want_gather = play.gather_facts
            && match gathering.as_str() {
                "explicit" => play.gather_facts_explicit,
                "smart" | "implicit" => true,
                _ => anyhow::bail!(
                    "invalid gathering value '{gathering}': choose implicit, explicit or smart"
                ),
            };
        if want_gather {
            let mut gather_hosts: Option<Vec<usize>> = None;
            if gathering == "smart"
                && let Some(cache) = &self.fact_cache
            {
                // pass 1: decide which active hosts hit the cache (immutable borrow)
                let active: Vec<usize> = ps
                    .hosts
                    .iter()
                    .enumerate()
                    .filter(|(_, h)| !h.failed && !h.ended)
                    .map(|(i, _)| i)
                    .collect();
                let mut hits: Vec<(usize, Map<String, Value>)> = vec![];
                let mut misses: Vec<usize> = vec![];
                for i in active {
                    match cache.load(&ps.hosts[i].name) {
                        Some(f) => hits.push((i, f)),
                        None => misses.push(i),
                    }
                }
                // pass 2: apply the hits (mutable borrow)
                for (i, facts) in hits {
                    ps.hosts[i]
                        .facts
                        .insert("ansible_facts".into(), Value::Object(facts));
                }
                if misses.is_empty() {
                    // every active host hit the cache — skip gathering entirely
                    self.run_tasks(ps, batch, &play.pre_tasks, ov)?;
                    let act = self.active(ps, batch);
                    self.flush_handlers(ps, &act, ov)?;
                    self.run_tasks(ps, batch, role_tasks, ov)?;
                    self.run_tasks(ps, batch, &play.tasks, ov)?;
                    let act = self.active(ps, batch);
                    self.flush_handlers(ps, &act, ov)?;
                    self.run_tasks(ps, batch, &play.post_tasks, ov)?;
                    let act = self.active(ps, batch);
                    self.flush_handlers(ps, &act, ov)?;
                    return Ok(());
                }
                gather_hosts = Some(misses);
            }
            // fact gathering runs with the play's privilege escalation and environment
            let mut kw = Map::new();
            for k in [
                "become",
                "become_user",
                "become_method",
                "become_flags",
                "environment",
                "remote_user",
                "connection",
                "timeout",
                "module_defaults",
            ] {
                if let Some(v) = play.kw.get(k) {
                    kw.insert(k.to_string(), v.clone());
                }
            }
            let mut args = Map::new();
            args.insert("_ansible_gathering".into(), true.into());
            for k in ["gather_subset", "gather_timeout", "fact_path"] {
                if let Some(v) = play.kw.get(k) {
                    args.insert(k.to_string(), v.clone());
                }
            }
            let t = Task {
                name: Some("Gathering Facts".into()),
                module: "setup".into(),
                args: Value::Object(args),
                dir: play.dir.clone(),
                kw,
                ..Default::default()
            };
            let act = match gather_hosts {
                Some(hs) => hs
                    .into_iter()
                    .filter(|i| !ps.hosts[*i].failed && !ps.hosts[*i].ended)
                    .collect::<Vec<_>>(),
                None => self.active(ps, batch),
            };
            if !act.is_empty() {
                self.run_leaf(ps, &act, &t, ov, Some("Gathering Facts"))?;
            }
            // smart and explicit both use the cache plugin; implicit ignores it
            if gathering != "implicit"
                && let Some(cache) = &self.fact_cache
            {
                for i in &act {
                    if let Some(Value::Object(f)) = ps.hosts[*i].facts.get("ansible_facts") {
                        cache.store(&ps.hosts[*i].name, f);
                    }
                }
            }
        }
        self.run_tasks(ps, batch, &play.pre_tasks, ov)?;
        let act = self.active(ps, batch);
        self.flush_handlers(ps, &act, ov)?;
        self.run_tasks(ps, batch, role_tasks, ov)?;
        self.run_tasks(ps, batch, &play.tasks, ov)?;
        let act = self.active(ps, batch);
        self.flush_handlers(ps, &act, ov)?;
        self.run_tasks(ps, batch, &play.post_tasks, ov)?;
        let act = self.active(ps, batch);
        self.flush_handlers(ps, &act, ov)?;
        Ok(())
    }

    pub fn run_play(&self, play: &mut Play) -> Result<bool> {
        let mut names = self.inv.read().unwrap().select(&play.hosts);
        if let Some(l) = &self.opts.limit {
            let lim = self.inv.read().unwrap().select(l);
            names.retain(|h| lim.contains(h));
        }
        match play.kw.get("order").and_then(|o| o.as_str()) {
            Some("sorted") => names.sort(),
            Some("reverse_sorted") => {
                names.sort();
                names.reverse();
            }
            Some("reverse_inventory") => names.reverse(),
            Some("shuffle") => {
                // deterministic-enough shuffle without an RNG dependency
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.subsec_nanos() as usize)
                    .unwrap_or(0);
                let n = names.len();
                for i in (1..n).rev() {
                    names.swap(
                        i,
                        (seed.wrapping_mul(2654435761).wrapping_add(i * 40503)) % (i + 1),
                    );
                }
            }
            _ => {}
        }
        if names.is_empty() && play.hosts == "localhost" {
            // implicit localhost
            names.push("localhost".into());
        }
        // roles (tree, deps first)
        let mut seen = HashSet::new();
        type RoleEntry = (Role, Map<String, Value>, Map<String, Value>);
        let mut roles: Vec<RoleEntry> = vec![];
        for rr in &play.roles {
            let mut tmp = vec![];
            self.load_role_tree(
                &rr.name, &play.dir, None, &rr.vars, &mut seen, &mut tmp, false,
            )?;
            for (r, p) in tmp {
                let mut kw = rr.kw.clone();
                let mut tags = to_list(kw.get("tags"));
                tags.push(r.name.clone());
                kw.insert(
                    "tags".into(),
                    Value::Array(tags.into_iter().map(Value::from).collect()),
                );
                roles.push((r, p, kw));
            }
        }
        let mut role_tasks: Vec<Task> = vec![];
        let mut handlers: Vec<Task> = play.handlers.clone();
        let mut defaults = Map::new();
        let mut rvars = Map::new();
        for (r, params, kw) in &roles {
            defaults.extend(r.defaults.clone());
            rvars.extend(r.vars.clone());
            let params_arc = std::sync::Arc::new(params.clone());
            let mut ts = r.tasks.clone();
            crate::playbook::set_role_params(&mut ts, &params_arc);
            let mut pk = play.kw.clone();
            pk.extend(kw.clone());
            apply_inherit(&pk, &mut ts);
            role_tasks.extend(ts);
            let mut hs = r.handlers.clone();
            crate::playbook::set_role_params(&mut hs, &params_arc);
            apply_inherit(&play.kw, &mut hs);
            for h in hs {
                if !handlers
                    .iter()
                    .any(|x| x.role == h.role && x.name == h.name && x.module == h.module)
                {
                    handlers.push(h);
                }
            }
        }
        if self.opts.list_hosts || self.opts.list_tags || self.opts.list_tasks {
            let no = self
                .play_no
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                + 1;
            let mut ptags = to_list(play.kw.get("tags"));
            ptags.sort();
            self.msg(format!(
                "\n  play #{no} ({}): {}\tTAGS: [{}]",
                play.hosts,
                play.name,
                ptags.join(", ")
            ));
            if self.opts.list_hosts {
                self.msg(format!(
                    "    pattern: ['{}']\n    hosts ({}):",
                    play.hosts,
                    names.len()
                ));
                for n in &names {
                    self.msg(format!("      {n}"));
                }
                return Ok(true);
            }
            let mut lines = vec![];
            for l in [&play.pre_tasks, &role_tasks, &play.tasks, &play.post_tasks] {
                self.list_tasks(l, play, &mut lines, self.opts.list_tags);
            }
            if self.opts.list_tags {
                let mut tags = std::collections::BTreeSet::new();
                for l in &lines {
                    if let Some(t) = l.split("TAGS: [").nth(1) {
                        tags.extend(
                            t.trim_end_matches(']')
                                .split(", ")
                                .filter(|x| !x.is_empty())
                                .map(String::from),
                        );
                    }
                }
                self.msg(format!(
                    "      TASK TAGS: [{}]",
                    tags.into_iter().collect::<Vec<_>>().join(", ")
                ));
            } else {
                self.msg("    tasks:".to_string());
                for l in lines {
                    self.msg(l);
                }
            }
            return Ok(true);
        }
        // vars_prompt: real (executor/playbook_executor.py) templates the entries
        // with play-scope vars, prompts once per play for every name not provided
        // via -e (extra vars), and stores the results in play.vars — before the
        // PLAY banner, even when no hosts matched.
        let mut prompted_unsafe: BTreeSet<String> = Default::default();
        if !play.vars_prompt.is_empty() {
            self.prompt_vars(play, &mut prompted_unsafe)?;
        }
        *self.free_banner.lock().unwrap() = None;
        self.banner(
            "PLAY",
            &play.name,
            Vec::new(),
            play.hosts
                .split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect(),
        );
        if let Some(strategy) = &play.strategy_raw {
            let short = strategy.rsplit('.').next().unwrap_or(strategy);
            if !matches!(short, "linear" | "free" | "host_pinned" | "debug") {
                anyhow::bail!("Invalid play strategy specified: {strategy}");
            }
        }
        if names.is_empty() {
            self.msg("skipping: no hosts matched");
            return Ok(true);
        }
        let groups = self.groups_json();
        let inv = self.inv.read().unwrap();
        let names_json: Value = Value::Array(names.iter().cloned().map(Value::from).collect());
        // {"all": every host of the play, "active": hosts still running (not failed/ended)}
        let play_hosts =
            json!({"all": names_json.clone(), "active": names_json.clone(), "batch": names_json});
        let mut hosts = vec![];
        let overlay0 = Map::new();
        for n in &names {
            let mut base = defaults.clone();
            base.extend(inv.vars_for(n));
            let mut h = Host {
                name: n.clone(),
                base,
                facts: Map::new(),
                layer: Map::new(),
                params: Map::new(),
                dynv: Map::new(),
                unsafe_keys: prompted_unsafe.clone(),
                failed: false,
                ended: false,
                notified: BTreeSet::new(),
                last_fail: None,
                stats: Stats::default(),
                python_interp: None,
                discovered_interp: None,
                python_probed: false,
            };
            if n == "localhost" && !inv.hosts.contains(n) {
                h.base.insert("ansible_connection".into(), "local".into());
            }
            // vars_files
            let env = TaskEnv {
                play: &*play,
                hostvars: None,
                groups: &groups,
                play_hosts: &play_hosts,
                overlay: &overlay0,
            };
            let mut ctx = self.host_ctx(&h, &env);
            ctx.extend(play.vars.clone());
            for vf in &play.vars_files {
                let cands: Vec<String> = match vf {
                    Value::Array(a) => a.iter().map(vstr).collect(),
                    o => vec![vstr(o)],
                };
                for c in cands {
                    let c = self.templar.render_string(&c, &ctx).unwrap_or(c);
                    let p = play.dir.join(&c);
                    if p.is_file() {
                        let mut m = Map::new();
                        crate::inventory::try_load_vars_file(&p, &mut m)?;
                        h.layer.extend(m);
                        break;
                    }
                }
            }
            // play vars sit below vars_files; re-apply order: play vars < vars_files < role vars
            let vf = std::mem::take(&mut h.layer);
            h.layer.extend(play.vars.clone());
            h.layer.extend(vf);
            h.layer.extend(rvars.clone());
            hosts.push(h);
        }
        drop(inv);
        let mut ps = PlayState {
            play: &*play,
            hosts,
            handlers,
            groups,
            play_hosts,
            role_seen: seen,
            no_hosts_shown: false,
            silent_abort: false,
        };
        // serial batches
        let total = ps.hosts.len();
        let mut batches: Vec<Vec<usize>> = vec![];
        let mut start = 0;
        let mut si = 0;
        while start < total {
            // serial values may be templated (`serial: "{{ batch }}"`): extra vars, then play vars
            let raw = play
                .serial
                .get(si.min(play.serial.len().saturating_sub(1)))
                .map(|v| match v {
                    Value::String(s) if s.contains("{{") => {
                        let mut vars = play.vars.clone();
                        vars.extend(self.opts.extra_vars.clone());
                        self.templar
                            .render_string(s, &vars)
                            .map(Value::String)
                            .unwrap_or_else(|_| v.clone())
                    }
                    o => o.clone(),
                });
            let sz = match raw.as_ref() {
                None => total,
                Some(Value::String(s)) if s.ends_with('%') => {
                    ((total as f64) * s.trim_end_matches('%').parse::<f64>().unwrap_or(100.0)
                        / 100.0)
                        .floor()
                        .max(1.0) as usize
                }
                Some(v) => v
                    .as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                    .unwrap_or(total as u64)
                    .max(1) as usize,
            };
            let end = (start + sz).min(total);
            batches.push((start..end).collect());
            start = end;
            si += 1;
        }
        let ov = Map::new();
        for (bi, batch) in batches.iter().enumerate() {
            // an aborted play (max_fail_percentage / any_errors_fatal) runs no further batches
            if bi > 0 && batch.iter().all(|&i| ps.hosts[i].failed) {
                break;
            }
            if bi > 0 {
                // each serial batch gets its own PLAY banner
                self.banner(
                    "PLAY",
                    &play.name,
                    Vec::new(),
                    play.hosts
                        .split(',')
                        .map(|x| x.trim().to_string())
                        .filter(|x| !x.is_empty())
                        .collect(),
                );
            }
            ps.play_hosts["batch"] = Value::Array(
                batch
                    .iter()
                    .map(|&i| Value::from(ps.hosts[i].name.clone()))
                    .collect(),
            );
            if (play.strategy_free || play.strategy_pinned) && batch.len() > 1 {
                // free / host_pinned: every host runs the whole play independently, at its
                // own pace. host_pinned caps the number of concurrent hosts at `forks`.
                let play_ref: &Play = play;
                let chunk: usize = if play.strategy_pinned {
                    self.opts.forks.max(1)
                } else {
                    batch.len()
                };
                for group in batch.chunks(chunk) {
                    let results: Vec<(usize, Host, Result<()>)> = std::thread::scope(|s| {
                        let handles: Vec<_> = group
                            .iter()
                            .map(|&i| {
                                let host = ps.hosts[i].clone();
                                let (handlers, groups, play_hosts) = (
                                    ps.handlers.clone(),
                                    ps.groups.clone(),
                                    ps.play_hosts.clone(),
                                );
                                let (role_tasks, ov) = (&role_tasks, &ov);
                                s.spawn(move || {
                                    let mut mini = PlayState {
                                        play: play_ref,
                                        hosts: vec![host],
                                        handlers,
                                        groups,
                                        play_hosts,
                                        role_seen: HashSet::new(),
                                        no_hosts_shown: false,
                                        silent_abort: false,
                                    };
                                    let r = self.run_batch(&mut mini, &[0], role_tasks, ov);
                                    (i, mini.hosts.pop().unwrap(), r)
                                })
                            })
                            .collect();
                        handles
                            .into_iter()
                            .map(|h| h.join().expect("host thread panicked"))
                            .collect()
                    });
                    for (i, host, r) in results {
                        ps.hosts[i] = host;
                        r?;
                    }
                }
            } else {
                self.run_batch(&mut ps, batch, &role_tasks, &ov)?;
            }
        }
        let mut ok = true;
        if !ps.hosts.is_empty() && ps.hosts.iter().all(|h| h.failed) {
            // every host failed: the rest of the playbook is not run
            self.abort.store(true, std::sync::atomic::Ordering::Relaxed);
            if ps.no_hosts_shown && !ps.silent_abort {
                self.emit(Event::Banner {
                    kind: "NO MORE HOSTS LEFT".into(),
                    name: String::new(),
                    role: None,
                    tags: Vec::new(),
                    hosts: Vec::new(),
                });
            }
        }
        let mut st = self.all_stats.lock().unwrap();
        for h in &ps.hosts {
            if h.failed || h.stats.failed > 0 || h.stats.unreachable > 0 {
                ok = ok && h.stats.failed == 0 && h.stats.unreachable == 0 && !h.failed;
            }
            if let Some(e) = st.iter_mut().find(|(n, _)| *n == h.name) {
                let s = &mut e.1;
                s.ok += h.stats.ok;
                s.changed += h.stats.changed;
                s.unreachable += h.stats.unreachable;
                s.failed += h.stats.failed;
                s.skipped += h.stats.skipped;
                s.rescued += h.stats.rescued;
                s.ignored += h.stats.ignored;
            } else {
                st.push((h.name.clone(), h.stats.clone()));
            }
        }
        Ok(ok)
    }

    pub fn recap(&self) -> i32 {
        let st = self.all_stats.lock().unwrap();
        let mut code = 0;
        let mut stats = vec![];
        // Ansible lists hosts alphabetically
        let mut sorted: Vec<&(String, Stats)> = st.iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        for (n, s) in sorted {
            // Ansible only recaps hosts that produced at least one result
            if s.ok + s.changed + s.unreachable + s.failed + s.skipped + s.rescued + s.ignored == 0
            {
                continue;
            }
            stats.push(HostStat {
                host: n.clone(),
                ok: s.ok,
                changed: s.changed,
                unreachable: s.unreachable,
                failed: s.failed,
                skipped: s.skipped,
                rescued: s.rescued,
                ignored: s.ignored,
            });
            if s.unreachable > 0 {
                code = code.max(4);
            }
            if s.failed > 0 {
                code = 2;
            }
        }
        let custom = self.custom_stats.lock().unwrap().clone();
        self.emit(Event::Recap { stats, custom });
        self.time_task(None);
        let has = |c: &str| self.callbacks.iter().any(|x| x == c);
        if has("profile_tasks") {
            let mut times = self.task_times.lock().unwrap().clone();
            times.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            let total: f64 = times.iter().map(|t| t.1).sum();
            let mut out = String::from("\n");
            out += &format!("TASKS RECAP {}\n", "*".repeat(80 - "TASKS RECAP ".len()));
            let hms = |secs: f64| {
                let ms = (secs * 1000.0).round() as u64;
                format!(
                    "{}:{:02}:{:02}.{:03}",
                    ms / 3_600_000,
                    ms % 3_600_000 / 60_000,
                    ms % 60_000 / 1000,
                    ms % 1000
                )
            };
            let now = std::process::Command::new("date")
                .arg("+%A %d %B %Y  %H:%M:%S %z")
                .env("LC_ALL", "C")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            let last = self
                .task_times
                .lock()
                .unwrap()
                .last()
                .map(|t| t.1)
                .unwrap_or(0.0);
            let _ = total;
            out += &format!(
                "{now} ({}) {:>15} ****** \n{} \n",
                hms(last),
                hms(self.t0.elapsed().as_secs_f64()),
                "=".repeat(79)
            );
            for (n, t) in times.iter().take(20) {
                let ts = format!("{t:.2}s");
                let dashes = 80usize
                    .saturating_sub(n.chars().count() + ts.len() + 2)
                    .max(3);
                out += &format!("{n} {} {ts}\n", "-".repeat(dashes));
            }
            self.msg(out);
        }
        if has("timer") {
            let secs = self.t0.elapsed().as_secs();
            self.msg(format!(
                "\nPLAYBOOK RECAP {}\nPlaybook run took {} days, {} hours, {} minutes, {} seconds\n",
                "*".repeat(80 - "PLAYBOOK RECAP ".len()),
                secs / 86400,
                secs % 86400 / 3600,
                secs % 3600 / 60,
                secs % 60
            ));
        }
        code
    }

    // ---------- vars_prompt ----------

    /// Play-level `vars_prompt` parity. Real (executor/playbook_executor.py)
    /// templates the entry structure with play-scope vars, then prompts once per
    /// play for every name not provided via -e (extra vars only — play/inventory
    /// vars do NOT suppress the prompt), storing results in play.vars.
    fn prompt_vars(&self, play: &mut Play, unsafe_names: &mut BTreeSet<String>) -> Result<()> {
        // real templates the entries with variable_manager.get_vars(play=play);
        // ransible approximates the inventory part with the first matched host's
        // effective vars (play vars < extra vars < inventory vars).
        let mut scope: Vars = Map::new();
        scope.extend(play.vars.clone());
        scope.extend(self.opts.extra_vars.clone());
        if let Some(first) = self
            .inv
            .read()
            .unwrap()
            .select(&play.hosts)
            .first()
            .cloned()
        {
            scope.extend(self.inv.read().unwrap().vars_for(&first));
        }
        let entries: Vec<Value> = play
            .vars_prompt
            .iter()
            .map(|e| template_prompt_value(&self.templar, e, &scope))
            .collect::<Result<_>>()?;
        for entry in &entries {
            let obj = match entry {
                Value::Object(o) => o,
                _ => return Err(anyhow!("vars_prompt entry must be a mapping")),
            };
            let vname = obj
                .get("name")
                .and_then(|v| v.as_str())
                .ok_or_else(|| anyhow!("vars_prompt entry without 'name'"))?;
            // real only skips the prompt when the name is in extra_vars (-e)
            if self.opts.extra_vars.contains_key(vname) {
                continue;
            }
            // real: prompt = var.get("prompt", vname) — an explicit null yields None
            let prompt = if obj.contains_key("prompt") {
                obj.get("prompt").and_then(|v| v.as_str()).map(String::from)
            } else {
                Some(vname.to_string())
            };
            let default = obj.get("default").filter(|v| !v.is_null()).map(py_str);
            let private = bool_field(obj, "private", true)?;
            let confirm = bool_field(obj, "confirm", false)?;
            let encrypt = obj.get("encrypt").and_then(|v| v.as_str());
            let salt = obj.get("salt").and_then(|v| v.as_str());
            let unsafe_ = bool_field(obj, "unsafe", false)?;
            let value = self.do_var_prompt(
                vname,
                prompt.as_deref(),
                default,
                private,
                confirm,
                encrypt,
                salt,
            )?;
            if unsafe_ {
                // real tags the value TrustedAsTemplate when unsafe is false; the
                // ransible analogue of an untrusted value is "never re-templated"
                unsafe_names.insert(vname.to_string());
            }
            play.vars.insert(vname.to_string(), Value::from(value));
        }
        Ok(())
    }

    /// Parity with `Display.do_var_prompt` (utils/display.py): tty detection,
    /// prompt-message formats, confirm loop, default fallback, the to_text(None)
    /// -> 'None' quirk, private-value secret registration and encrypt hashing.
    #[allow(clippy::too_many_arguments)]
    fn do_var_prompt(
        &self,
        vname: &str,
        prompt: Option<&str>,
        default: Option<String>,
        private: bool,
        confirm: bool,
        encrypt: Option<&str>,
        salt: Option<&str>,
    ) -> Result<String> {
        let mut result: Option<String> = None;
        if std::io::stdin().is_terminal() {
            let msg = match (prompt.filter(|p| !p.is_empty()), &default) {
                (Some(p), Some(d)) => format!("{p} [{d}]: "),
                (Some(p), None) => format!("{p}: "),
                _ => format!("input for {vname}: "),
            };
            if confirm {
                loop {
                    let first = read_prompt(&msg, private)?;
                    let second = read_prompt(&format!("confirm {msg}"), private)?;
                    if first == second {
                        result = Some(first);
                        break;
                    }
                    println!("***** VALUES ENTERED DO NOT MATCH ****");
                }
            } else {
                result = Some(read_prompt(&msg, private)?);
            }
        } else {
            // real: self.warning(...) — Display.warning dedupes identical
            // warnings process-wide
            static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
            if ONCE.set(()).is_ok() {
                eprintln!("[WARNING]: Not prompting as we are not in interactive mode");
            }
        }
        // real: if not result and default is not None: result = default
        let result = if result.as_deref().unwrap_or("").is_empty() && default.is_some() {
            default
        } else {
            result
        };
        // to_text(result): None -> the string 'None' (ansible quirk), str -> itself
        let result_str = result.clone().unwrap_or_else(|| "None".to_string());
        // real: if private and result: register_secret(result_str)
        if private && result.as_deref().is_some_and(|r| !r.is_empty()) {
            crate::secrets::register_secret(&result_str);
        }
        let mut final_str = result_str;
        if let Some(enc) = encrypt {
            // real: do_encrypt(result_str, encrypt, salt_size=..., salt=...);
            // salt_size only affects random-salt generation (unobservable)
            final_str = crate::filters2::password_hash(&final_str, enc, salt, None)
                .map_err(|e| anyhow!("{e}"))?;
        }
        Ok(final_str)
    }
}

/// python input(msg): prompt on stdout (no newline), read one line; EOF yields ''.
/// private prompts go through rpassword (getpass analogue, same choice as --ask-pass).
fn read_prompt(msg: &str, private: bool) -> Result<String> {
    if private {
        rpassword::prompt_password(msg).map_err(|e| anyhow!("{e}"))
    } else {
        use std::io::{BufRead, Write};
        print!("{msg}");
        std::io::stdout().flush().ok();
        let mut line = String::new();
        let n = std::io::stdin().lock().read_line(&mut line)?;
        if n == 0 {
            Ok(String::new())
        } else {
            Ok(line.strip_suffix('\n').unwrap_or(&line).to_string())
        }
    }
}

/// real's `boolean()` (module_utils/parsing/convert_bool.py): fail loudly on
/// non-boolean values.
fn bool_field(obj: &Map<String, Value>, key: &str, dflt: bool) -> Result<bool> {
    match obj.get(key) {
        None => Ok(dflt),
        Some(v) => loose_bool(v).ok_or_else(|| {
            anyhow!(
                "The value '{}' is not a valid boolean. Valid booleans include: 'true', 'yes', '1', 'false', 'no', '0'",
                py_str(v)
            )
        }),
    }
}

/// to_text() for arbitrary YAML scalars (str as-is, bools True/False, ...
fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => {
            if *b {
                "True".into()
            } else {
                "False".into()
            }
        }
        Value::Number(n) => n.to_string(),
        Value::Null => "None".into(),
        other => other.to_string(),
    }
}

/// recursive template of every string in a vars_prompt entry structure
fn template_prompt_value(t: &Templar, v: &Value, scope: &Vars) -> Result<Value> {
    match v {
        Value::String(s) => Ok(Value::from(t.render_string(s, scope)?)),
        Value::Array(a) => a
            .iter()
            .map(|x| template_prompt_value(t, x, scope))
            .collect::<Result<Vec<_>>>()
            .map(Value::Array),
        Value::Object(o) => {
            let mut out = Map::new();
            for (k, x) in o {
                out.insert(k.clone(), template_prompt_value(t, x, scope)?);
            }
            Ok(Value::Object(out))
        }
        other => Ok(other.clone()),
    }
}
