//! Runner: vars.
#![allow(unused_imports)]
use super::*;

impl Runner {
    // ---------- variable assembly ----------

    /// Resolve templated variable values, dependencies first (approximates Ansible's lazy evaluation).
    pub(super) fn resolve_vars(&self, v: &mut Vars, unsafe_keys: &BTreeSet<String>) {
        const SKIP: &[&str] = &["hostvars", "groups", "ansible_facts", "vars"];
        let mut pending: Vec<String> = v
            .iter()
            .filter(|(k, val)| {
                !SKIP.contains(&k.as_str()) && !unsafe_keys.contains(k.as_str()) && tpl(val)
            })
            .map(|(k, _)| k.clone())
            .collect();
        if pending.is_empty() {
            return;
        }
        let ident = |text: &str, name: &str| -> bool {
            let b = text.as_bytes();
            let mut from = 0;
            while let Some(i) = text[from..].find(name) {
                let s = from + i;
                let e = s + name.len();
                let before_ok = s == 0
                    || !(b[s - 1].is_ascii_alphanumeric() || b[s - 1] == b'_' || b[s - 1] == b'.');
                let after_ok = e >= b.len() || !(b[e].is_ascii_alphanumeric() || b[e] == b'_');
                if before_ok && after_ok {
                    return true;
                }
                from = e;
            }
            false
        };
        let mut guard = 0;
        while !pending.is_empty() && guard < 64 {
            guard += 1;
            let texts: Vec<(String, String)> = pending
                .iter()
                .map(|k| (k.clone(), serde_json::to_string(&v[k]).unwrap_or_default()))
                .collect();
            let ready: Vec<String> = texts
                .iter()
                .filter(|(k, t)| !texts.iter().any(|(o, _)| o != k && ident(t, o)))
                .map(|(k, _)| k.clone())
                .collect();
            // cycle: render everything that is left once
            let batch = if ready.is_empty() {
                pending.clone()
            } else {
                ready
            };
            let snap = v.clone();
            for k in &batch {
                if let Ok(n) = self.templar.render_value(&snap[k], &snap) {
                    v.insert(k.clone(), n);
                }
            }
            pending.retain(|k| !batch.contains(k));
        }
    }

    pub(super) fn host_ctx(&self, h: &Host, env: &TaskEnv) -> Vars {
        self.host_ctx_t(h, env, None, None)
    }

    pub(super) fn host_ctx_t(
        &self,
        h: &Host,
        env: &TaskEnv,
        tvars: Option<&Vars>,
        role_params: Option<&Vars>,
    ) -> Vars {
        let mut v = h.base.clone();
        v.extend(h.facts.clone());
        v.extend(h.layer.clone());
        if let Some(tv) = tvars {
            v.extend(tv.clone());
        }
        v.extend(h.dynv.clone());
        v.extend(h.params.clone());
        if let Some(rp) = role_params {
            v.extend(rp.clone());
        }
        v.insert("inventory_hostname".into(), h.name.clone().into());
        v.entry("ansible_host")
            .or_insert_with(|| h.name.clone().into());
        v.entry("ansible_facts").or_insert_with(|| json!({}));
        v.insert(
            "inventory_hostname_short".into(),
            h.name.split('.').next().unwrap_or("").into(),
        );
        let invr = self.inv.read().unwrap();
        let gn: Vec<Value> = invr
            .groups_of(&h.name)
            .into_iter()
            .filter(|g| {
                g != "ungrouped"
                    || self.inv.read().unwrap().groups["ungrouped"]
                        .hosts
                        .contains(&h.name)
            })
            .map(Value::from)
            .collect();
        v.insert("group_names".into(), Value::Array(gn));
        v.insert("groups".into(), env.groups.clone());
        let (all, active) = (
            env.play_hosts["all"].clone(),
            env.play_hosts["active"].clone(),
        );
        v.insert("ansible_play_hosts".into(), active.clone());
        v.insert("ansible_play_hosts_all".into(), all);
        v.insert("ansible_play_batch".into(), env.play_hosts["batch"].clone());
        v.insert("play_hosts".into(), active);
        v.insert("omit".into(), crate::modules::OMIT.into());
        v.insert(
            "playbook_dir".into(),
            self.playbook_dir.display().to_string().into(),
        );
        v.insert(
            "inventory_dir".into(),
            {
                let b = self.inv.read().unwrap().base_dir.clone();
                std::fs::canonicalize(if b.as_os_str().is_empty() {
                    std::path::Path::new(".")
                } else {
                    &b
                })
                .unwrap_or(b)
                .display()
                .to_string()
            }
            .into(),
        );
        v.insert("ansible_check_mode".into(), self.opts.check.into());
        v.insert("ansible_diff_mode".into(), self.opts.diff.into());
        v.insert(
            "ansible_play_name".into(),
            if env.play.name.is_empty() {
                env.play.hosts.clone()
            } else {
                env.play.name.clone()
            }
            .into(),
        );
        v.insert(
            "ansible_run_tags".into(),
            if self.opts.tags.is_empty() {
                vec!["all".to_string()]
            } else {
                self.opts.tags.clone()
            }
            .into(),
        );
        v.insert(
            "ansible_skip_tags".into(),
            self.opts.skip_tags.clone().into(),
        );
        v.insert(
            "ansible_version".into(),
            json!({"full": "2.22.1", "major": 2, "minor": 22, "revision": 1, "string": "2.22.1"}),
        );
        v.insert(
            "role_names".into(),
            Value::Array(
                env.play
                    .roles
                    .iter()
                    .map(|r| Value::from(r.name.clone()))
                    .collect(),
            ),
        );
        let role_list = |_: ()| {
            Value::Array(
                env.play
                    .roles
                    .iter()
                    .map(|r| Value::from(r.name.clone()))
                    .collect(),
            )
        };
        v.insert("ansible_play_role_names".into(), role_list(()));
        v.entry("ansible_role_names")
            .or_insert_with(|| role_list(()));
        v.entry("ansible_dependent_role_names")
            .or_insert_with(|| Value::Array(vec![]));
        v.insert(
            "ansible_verbosity".into(),
            (self.opts.verbose as u64).into(),
        );
        v.insert(
            "ansible_forks".into(),
            (self.opts.forks.max(1) as u64).into(),
        );
        v.insert(
            "ansible_config_file".into(),
            crate::config::get()
                .path
                .as_ref()
                .map(|p| {
                    Value::from(
                        std::fs::canonicalize(p)
                            .unwrap_or(p.clone())
                            .display()
                            .to_string(),
                    )
                })
                .unwrap_or(Value::Null),
        );
        v.insert("ansible_playbook_python".into(), "/usr/bin/python3".into());
        if let Some(l) = &self.opts.limit {
            v.insert("ansible_limit".into(), l.clone().into());
        }
        if let Some(src) = self.inv.read().unwrap().source.clone() {
            v.insert(
                "ansible_inventory_sources".into(),
                Value::Array(vec![src.display().to_string().into()]),
            );
            if src.is_file() {
                v.insert("inventory_file".into(), src.display().to_string().into());
            }
        }
        if let Some(hv) = env.hostvars {
            v.insert("hostvars".into(), hv.clone());
        }
        v
    }

    pub(super) fn task_vars(
        &self,
        h: &Host,
        t: &Task,
        env: &TaskEnv,
        item: Option<(&str, &Value)>,
    ) -> Vars {
        let tv = match t.kw.get("vars") {
            Some(Value::Object(tv)) => Some(tv),
            _ => None,
        };
        let mut v = self.host_ctx_t(h, env, tv, t.role_params.as_deref());
        v.extend(env.overlay.clone());
        if let Some((k, val)) = item {
            v.insert(k.into(), val.clone());
        }
        // task/play keywords map to connection vars (real: connection keyword
        // overrides inventory `ansible_connection`, remote_user -> ansible_user,
        // port -> ansible_port).
        if let Some(c) = t.kw.get("connection") {
            v.insert("ansible_connection".into(), c.clone());
        }
        if let Some(r) = t.kw.get("remote_user") {
            v.insert("ansible_user".into(), r.clone());
        }
        if let Some(p) = t.kw.get("port") {
            v.insert("ansible_port".into(), p.clone());
        }
        v.extend(self.opts.extra_vars.clone());
        v.insert("role_path".into(), t.dir.display().to_string().into());
        if let Some(Value::Array(chain)) = t.kw.get("_parent_roles") {
            let names: Vec<Value> = chain
                .iter()
                .filter_map(|c| c.get("name").cloned())
                .collect();
            let paths: Vec<Value> = chain
                .iter()
                .filter_map(|c| c.get("path").cloned())
                .collect();
            v.insert("ansible_parent_role_names".into(), Value::Array(names));
            v.insert("ansible_parent_role_paths".into(), Value::Array(paths));
        }
        if let Some(r) = &t.role {
            v.insert("role_name".into(), r.clone().into());
            v.insert("ansible_role_name".into(), r.clone().into());
            v.insert(
                "ansible_role_names".into(),
                Value::Array(vec![r.clone().into()]),
            );
        }
        self.resolve_vars(&mut v, &h.unsafe_keys);
        v
    }

    pub(super) fn hostvars_snapshot(
        &self,
        hosts: &[Host],
        env_groups: &Value,
        play_hosts: &Value,
    ) -> Value {
        let mut out = Map::new();
        let overlay = Map::new();
        let dummy_play = Play::default();
        for h in hosts {
            let env = TaskEnv {
                play: &dummy_play,
                hostvars: None,
                groups: env_groups,
                play_hosts,
                overlay: &overlay,
            };
            let mut v = self.host_ctx(h, &env);
            v.remove("groups");
            self.resolve_vars(&mut v, &h.unsafe_keys);
            out.insert(h.name.clone(), Value::Object(v));
        }
        Value::Object(out)
    }

    pub(super) fn make_conn(&self, vars: &Vars, host: &str) -> Conn {
        let s = |ks: &[&str]| {
            ks.iter()
                .find_map(|k| vars.get(*k).filter(|v| !v.is_null()).map(vstr))
        };
        let connection = s(&["ansible_connection"]).unwrap_or_default();
        let short_conn = connection.rsplit('.').next().unwrap_or("");
        let ah = s(&["ansible_host", "ansible_ssh_host"]);
        let local = short_conn == "local"
            || ((connection.is_empty() || short_conn == "smart")
                && ah.is_none()
                && (host == "localhost" || host == "127.0.0.1"));
        let unsupported = if matches!(
            short_conn,
            "" | "local"
                | "smart"
                | "ssh"
                | "docker"
                | "podman"
                | "nerdctl"
                | "kubectl"
                | "lxc"
                | "lxd"
                | "chroot"
                | "buildah"
        ) {
            None
        } else {
            Some(format!("unsupported connection plugin '{connection}'"))
        };
        let kind = if local {
            crate::conn::Kind::Local
        } else if matches!(
            connection.as_str(),
            "docker"
                | "podman"
                | "nerdctl"
                | "community.docker.docker"
                | "containers.podman.podman"
        ) {
            crate::conn::Kind::Container(
                connection
                    .rsplit('.')
                    .next()
                    .unwrap_or("docker")
                    .to_string(),
            )
        } else if matches!(
            connection.rsplit('.').next().unwrap_or(""),
            "kubectl" | "lxc" | "lxd" | "chroot" | "buildah"
        ) {
            crate::conn::Kind::Exec(connection.rsplit('.').next().unwrap_or("").to_string())
        } else {
            crate::conn::Kind::Ssh
        };
        let mut args = vec![];
        for k in ["ansible_ssh_common_args", "ansible_ssh_extra_args"] {
            if let Some(a) = s(&[k]) {
                args.push(a);
            }
        }
        // per-host connect timeout (`ansible_ssh_timeout` / `ansible_timeout`)
        if let Some(t) =
            s(&["ansible_ssh_timeout", "ansible_timeout"]).filter(|t| t.parse::<u32>().is_ok())
        {
            args.push(format!("-o ConnectTimeout={t}"));
        }
        Conn {
            kind,
            local,
            password: s(&[
                "ansible_password",
                "ansible_ssh_pass",
                "ansible_ssh_password",
            ]),
            become_password: s(&[
                "ansible_become_password",
                "ansible_become_pass",
                "ansible_sudo_pass",
            ]),
            mock: None,
            unsupported,
            host: ah.unwrap_or_else(|| host.to_string()),
            port: s(&["ansible_port", "ansible_ssh_port"]).and_then(|p| p.parse().ok()),
            user: s(&["ansible_user", "ansible_ssh_user", "ansible_remote_user"]),
            key: s(&["ansible_ssh_private_key_file", "ansible_private_key_file"]),
            ssh_args: if args.is_empty() {
                None
            } else {
                Some(args.join(" "))
            },
            become_user: None,
            become_method: "sudo".into(),
            become_flags: None,
            become_exe: None,
            retries: s(&["ansible_ssh_retries"])
                .and_then(|r| r.parse().ok())
                .unwrap_or(0),
            opts: [
                ("kubectl_namespace", "ansible_kubectl_namespace"),
                ("kubectl_container", "ansible_kubectl_container"),
                ("kubectl_context", "ansible_kubectl_context"),
                ("lxc_remote", "ansible_lxd_remote"),
            ]
            .iter()
            .filter_map(|(k, v)| s(&[v]).map(|x| (k.to_string(), x)))
            .collect(),
            env: vec![],
        }
    }
}
