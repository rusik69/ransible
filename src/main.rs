mod config;
mod config_plugins;
mod conn;
mod dig;
mod events;
mod executor;
mod factcache;
mod filters2;
mod filters3;
mod galaxy;
mod inventory;
mod keyring;
mod lookup;
mod modules;
mod modules_extra;
mod mysql;
mod passwordstore;
mod petname_words;
mod playbook;
mod pyfmt;
mod pyre;
mod secrets;
#[cfg(feature = "server")]
mod server;
mod template;
#[cfg(test)]
mod testutil;
mod validate;
mod vault;
mod worker;

use anyhow::{Result, anyhow};
use clap::{Args, Parser, Subcommand};
use serde_json::{Map, Value};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "ransible",
    version,
    propagate_version = true,
    about = "Ansible-compatible automation runner written in Rust"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Args, Clone)]
struct Common {
    /// Inventory file, directory or comma separated host list
    #[arg(
        short = 'i',
        long = "inventory",
        visible_alias = "inventory-file",
        action = clap::ArgAction::Append
    )]
    inventory: Vec<String>,
    /// Further limit selected hosts to a pattern
    #[arg(short = 'l', long = "limit")]
    limit: Option<String>,
    /// Extra variables: key=value, JSON or @file
    #[arg(short = 'e', long = "extra-vars")]
    extra_vars: Vec<String>,
    #[arg(long = "skip-tags")]
    skip_tags: Vec<String>,
    /// Run without making changes
    #[arg(short = 'C', long = "check")]
    check: bool,
    #[arg(short = 'D', long = "diff")]
    diff: bool,
    #[arg(short = 'v', long = "verbose", action = clap::ArgAction::Count)]
    verbose: u8,
    #[arg(short = 'f', long = "forks")]
    forks: Option<usize>,
    /// Output format: `default` (Ansible-style text) or `json` (one event per line)
    #[arg(long = "output", default_value = "default")]
    output: String,
    /// Prompt for the SSH connection password
    #[arg(
        short = 'k',
        long = "ask-pass",
        conflicts_with = "connection_password_file"
    )]
    ask_pass: bool,
    /// Connection password file
    #[arg(
        long = "connection-password-file",
        visible_alias = "conn-pass-file",
        value_name = "CONNECTION_PASSWORD_FILE"
    )]
    connection_password_file: Option<String>,
    /// Prompt for the privilege escalation password
    #[arg(
        short = 'K',
        long = "ask-become-pass",
        conflicts_with = "become_password_file"
    )]
    ask_become_pass: bool,
    /// Become password file
    #[arg(
        long = "become-password-file",
        visible_alias = "become-pass-file",
        value_name = "BECOME_PASSWORD_FILE"
    )]
    become_password_file: Option<String>,
    #[arg(long = "become-method")]
    become_method: Option<String>,
    /// Privilege escalation command flags (e.g. `-H -S -n`)
    #[arg(long = "become-flags")]
    become_flags: Option<String>,
    /// Connection timeout in seconds
    #[arg(short = 'T', long = "timeout")]
    timeout: Option<u64>,
    #[arg(long = "ssh-common-args")]
    ssh_common_args: Option<String>,
    #[arg(long = "ssh-extra-args")]
    ssh_extra_args: Option<String>,
    /// Extra arguments for sftp only (accepted; transfers use ssh streams)
    #[arg(long = "sftp-extra-args")]
    sftp_extra_args: Option<String>,
    /// Extra arguments for scp only (accepted; transfers use ssh streams)
    #[arg(long = "scp-extra-args")]
    scp_extra_args: Option<String>,
    /// Accepted for compatibility (no effect)
    #[arg(long = "force-handlers")]
    force_handlers: bool,
    /// Accepted for compatibility (no effect)
    #[arg(short = 'M', long = "module-path")]
    module_path: Option<String>,
    /// Accepted for compatibility (no effect)
    #[arg(long = "flush-cache")]
    flush_cache: bool,
    /// Run connections as this user
    #[arg(short = 'u', long = "user")]
    user: Option<String>,
    /// Use this SSH private key
    #[arg(long = "private-key", visible_alias = "key-file")]
    private_key: Option<String>,
    /// Escalate privileges (sudo)
    #[arg(short = 'b', long = "become")]
    become_: bool,
    #[arg(long = "become-user")]
    become_user: Option<String>,
    #[arg(short = 'c', long = "connection")]
    connection: Option<String>,
    /// Vault password file (or executable script printing the password)
    #[arg(long = "vault-password-file", visible_alias = "vault-pass-file")]
    vault_password_file: Option<String>,
    /// Prompt for the vault password
    #[arg(
        short = 'J',
        long = "ask-vault-pass",
        visible_alias = "ask-vault-password"
    )]
    ask_vault_pass: bool,
    /// Vault identity: `label@file`, `label@prompt`, `file` or `prompt` (repeatable)
    #[arg(long = "vault-id")]
    vault_id: Vec<String>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run a playbook
    Playbook {
        playbook: Vec<PathBuf>,
        #[command(flatten)]
        common: Common,
        #[arg(long = "list-tasks")]
        list_tasks: bool,
        #[arg(long = "list-hosts")]
        list_hosts: bool,
        #[arg(long = "syntax-check")]
        syntax_check: bool,
        #[arg(long = "list-tags")]
        list_tags: bool,
        /// Start the playbook at the task matching this name
        #[arg(long = "start-at-task")]
        start_at_task: Option<String>,
        /// Only run plays and tasks tagged with these values
        #[arg(short = 't', long = "tags")]
        tags: Vec<String>,
        /// Prompt before each task (N)o/(y)es/(c)ontinue
        #[arg(long = "step")]
        step: bool,
    },
    /// Run a single module on hosts
    Adhoc {
        pattern: String,
        #[arg(short = 'm', long = "module-name", default_value = "command")]
        module: String,
        #[arg(short = 'a', long = "args", default_value = "")]
        args: String,
        #[command(flatten)]
        common: Common,
        /// Condense output
        #[arg(short = 'o', long = "one-line")]
        one_line: bool,
        /// Run the task in the background, for SECONDS
        #[arg(short = 'B', long = "background")]
        background: Option<u64>,
        /// Poll interval if using -B (default=15)
        #[arg(short = 'P', long = "poll")]
        poll: Option<u64>,
        /// Save host events to files in this directory
        #[arg(short = 't', long = "tree")]
        tree: Option<String>,
        /// Print the matching hosts and exit
        #[arg(long = "list-hosts")]
        list_hosts: bool,
    },
    /// Encrypt/decrypt/view Ansible Vault data
    Vault {
        /// encrypt | decrypt | view | encrypt_string | rekey
        action: String,
        /// Files (or the string for encrypt_string)
        args: Vec<String>,
        #[arg(long = "vault-password-file", visible_alias = "vault-pass-file")]
        vault_password_file: Option<String>,
        #[arg(long = "new-vault-password-file")]
        new_vault_password_file: Option<String>,
        #[arg(long = "ask-vault-pass")]
        ask_vault_pass: bool,
        /// Vault identity: `label@file`, `label@prompt`, `file` or `prompt` (repeatable)
        #[arg(long = "vault-id")]
        vault_id: Vec<String>,
        /// Variable name for encrypt_string
        #[arg(short = 'n', long = "name")]
        name: Option<String>,
        /// Vault id label
        #[arg(long = "encrypt-vault-id")]
        label: Option<String>,
    },
    /// Install roles from a requirements file (`ransible galaxy install -r requirements.yml`)
    Galaxy {
        /// install
        action: String,
        /// Role names / git URLs to install
        names: Vec<String>,
        #[arg(short = 'r', long = "role-file")]
        role_file: Option<PathBuf>,
        /// Directory to install roles into (default: roles_path or ~/.ansible/roles)
        #[arg(short = 'p', long = "roles-path")]
        roles_path: Option<PathBuf>,
        #[arg(short = 'f', long = "force")]
        force: bool,
    },
    /// Print the man page (roff) to stdout
    Man,
    /// Show documentation for native modules (`ansible-doc`)
    Doc {
        /// Module names (short or FQCN)
        names: Vec<String>,
        /// List the native modules
        #[arg(short = 'l', long = "list")]
        list: bool,
    },
    /// Inspect configuration (`ansible-config list|dump|view`)
    Config {
        /// list | dump | view
        #[arg(default_value = "view")]
        action: String,
        /// Filter dump by plugin type (`all`, `base`, `become`, `cache`, ...)
        #[arg(short = 't', long = "type", default_value = "all")]
        ptype: String,
        /// Only show configurations changed from their defaults
        #[arg(long = "only-changed", alias = "changed-only")]
        only_changed: bool,
        /// Optional specific plugin name to filter
        args: Vec<String>,
    },
    /// Fetch a playbook repository with git and run it against localhost (`ansible-pull`)
    Pull {
        /// Repository URL
        #[arg(short = 'U', long = "url")]
        url: String,
        /// Directory to check the repository out into
        #[arg(short = 'd', long = "directory")]
        directory: Option<PathBuf>,
        /// Branch, tag or commit
        #[arg(short = 'C', long = "checkout")]
        checkout: Option<String>,
        /// Playbook(s) inside the repository (default: <hostname>.yml, local.yml)
        playbooks: Vec<String>,
        #[arg(short = 'e', long = "extra-vars")]
        extra_vars: Vec<String>,
        /// Run the playbook even if the repository did not change
        #[arg(short = 'f', long = "force")]
        force: bool,
        /// Only run the playbook when the repository changed
        #[arg(long = "only-if-changed")]
        only_if_changed: bool,
    },
    /// Run the web UI and REST API (AWX-style) in this process
    #[cfg(feature = "server")]
    Serve {
        /// Address to listen on
        #[arg(long, default_value = "127.0.0.1:8080")]
        listen: String,
        /// Directory for the database, projects and the master key (default: ~/.ransible)
        #[arg(long, env = "RANSIBLE_DATA_DIR")]
        data_dir: Option<PathBuf>,
        /// File with the initial admin password (first start only; otherwise one is generated)
        #[arg(long)]
        admin_password_file: Option<PathBuf>,
        /// Maximum number of jobs running at once
        #[arg(long, default_value_t = 4)]
        max_concurrent_jobs: usize,
        /// TLS certificate chain (PEM); enables HTTPS together with --tls-key
        #[arg(long, requires = "tls_key")]
        tls_cert: Option<PathBuf>,
        /// TLS private key (PEM)
        #[arg(long, requires = "tls_cert")]
        tls_key: Option<PathBuf>,
        /// Trust an authenticating reverse proxy: header carrying the user name (e.g. X-Forwarded-User)
        #[arg(long)]
        proxy_auth_header: Option<String>,
        /// Header carrying the user's groups, comma separated (e.g. X-Forwarded-Groups)
        #[arg(long, requires = "proxy_auth_header")]
        proxy_groups_header: Option<String>,
        /// Members of this group become admins
        #[arg(long)]
        proxy_admin_group: Option<String>,
        /// Members of this group become operators (others are viewers)
        #[arg(long)]
        proxy_operator_group: Option<String>,
        /// Peer IP addresses allowed to set the identity header (repeatable; default: loopback)
        #[arg(long = "proxy-trusted-ip")]
        proxy_trusted_ip: Vec<std::net::IpAddr>,
        /// OIDC issuer URL (enables "Sign in with SSO"; authorization-code flow with PKCE)
        #[arg(long)]
        oidc_issuer: Option<String>,
        #[arg(long, requires = "oidc_issuer")]
        oidc_client_id: Option<String>,
        /// File holding the OIDC client secret (omit for public clients)
        #[arg(long, requires = "oidc_issuer")]
        oidc_client_secret_file: Option<PathBuf>,
        /// Redirect URI registered at the IdP, e.g. https://ransible.example.com/api/v2/auth/oidc/callback/
        #[arg(long, requires = "oidc_issuer")]
        oidc_redirect_uri: Option<String>,
        #[arg(long, default_value = "preferred_username")]
        oidc_username_claim: String,
        #[arg(long, default_value = "groups")]
        oidc_groups_claim: String,
        /// Members of this group (groups claim) become admins
        #[arg(long)]
        oidc_admin_group: Option<String>,
        /// Members of this group become operators (others are viewers)
        #[arg(long)]
        oidc_operator_group: Option<String>,
        /// LDAP server URL (enables directory login; needs the OpenLDAP client tools)
        #[arg(long)]
        ldap_url: Option<String>,
        /// Bind DN template, `{user}` is the login name (e.g. uid={user},ou=people,dc=example,dc=com)
        #[arg(long, requires = "ldap_url")]
        ldap_bind_dn: Option<String>,
        #[arg(long, requires = "ldap_url")]
        ldap_start_tls: bool,
        /// Search base for the user's groups
        #[arg(long, requires = "ldap_url")]
        ldap_group_base: Option<String>,
        /// Group filter; `{dn}` and `{user}` are substituted
        #[arg(long, default_value = "(member={dn})")]
        ldap_group_filter: String,
        #[arg(long)]
        ldap_admin_group: Option<String>,
        #[arg(long)]
        ldap_operator_group: Option<String>,
    },
    /// Run jobs for a ransible server (remote execution node)
    Worker {
        /// Server URL, e.g. https://ransible.example.com
        #[arg(long, env = "RANSIBLE_SERVER")]
        server: String,
        /// Worker token (create one under Workers in the UI or POST /api/v2/workers/)
        #[arg(long, env = "RANSIBLE_WORKER_TOKEN", hide_env_values = true)]
        token: String,
        /// CA certificate (PEM) to trust for the server
        #[arg(long)]
        cacert: Option<String>,
        /// Do not verify the server certificate (insecure)
        #[arg(long)]
        insecure_skip_verify: bool,
        /// Allow plain http:// to a non-loopback server (credentials travel unencrypted!)
        #[arg(long)]
        allow_insecure_http: bool,
        /// Exit after running this many jobs
        #[arg(long, hide = true)]
        max_jobs: Option<u32>,
    },
    /// Print shell completions (bash, zsh, fish, elvish, powershell)
    Completions { shell: clap_complete::Shell },
    /// List inventory
    Inventory {
        #[command(flatten)]
        common: Common,
        #[arg(default_value = "all")]
        pattern: String,
        /// Output the whole inventory as JSON (ansible-inventory --list)
        #[arg(long)]
        list: bool,
        /// Output the group/host tree (ansible-inventory --graph)
        #[arg(long)]
        graph: bool,
        /// Output the variables of one host as JSON
        #[arg(long)]
        host: Option<String>,
        /// With --list: YAML output
        #[arg(long)]
        yaml: bool,
        /// With --list: TOML output (needs no extra library here)
        #[arg(long)]
        toml: bool,
        /// With --list: keep group vars on groups instead of flattening into hostvars
        #[arg(long)]
        export: bool,
        /// With --graph: also show variables
        #[arg(long)]
        vars: bool,
    },
}

fn parse_extra(items: &[String]) -> Result<Map<String, Value>> {
    let mut out = Map::new();
    for it in items {
        if let Some(f) = it.strip_prefix('@') {
            let v = playbook::read_yaml(Path::new(f))?;
            if let Value::Object(m) = v {
                out.extend(m);
            }
        } else if it.trim_start().starts_with('{') {
            if let Value::Object(m) = serde_json::from_str::<Value>(it)? {
                out.extend(m);
            }
        } else if let Some(kv) = playbook::parse_kv(it) {
            for (k, v) in kv {
                let v = match v.as_str().map(|s| s.parse::<i64>()) {
                    Some(Ok(i)) => Value::from(i),
                    _ => v,
                };
                out.insert(k, v);
            }
        } else {
            return Err(anyhow!("bad --extra-vars '{it}'"));
        }
    }
    Ok(out)
}

fn contains_hostvars(dir: &Path, depth: usize) -> bool {
    if depth > 4 {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || name == "target" {
            continue;
        }
        // never follow symlinks or open FIFOs/sockets/devices (a blocking open hangs the whole run)
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            if contains_hostvars(&p, depth + 1) {
                return true;
            }
        } else if ft.is_file()
            && matches!(
                p.extension().and_then(|x| x.to_str()),
                Some("yml" | "yaml" | "j2" | "json" | "ini" | "cfg" | "txt" | "conf" | "html")
            )
            && let Ok(md) = p.metadata()
            && md.len() < 1_000_000
            && std::fs::read_to_string(&p)
                .map(|t| t.contains("hostvars"))
                .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

fn read_password_file(path: &str) -> Result<String> {
    std::fs::read_to_string(path)
        .map(|s| s.trim_end_matches(['\r', '\n']).to_string())
        .map_err(|e| anyhow!("unable to read password file '{path}': {e}"))
}

fn build_runner(c: &Common, dir: &Path, style: Option<events::Style>) -> Result<executor::Runner> {
    let cfg = config::get();
    let default = Path::new("/etc/ansible/hosts");
    let mut inv = if !c.inventory.is_empty() {
        inventory::Inventory::load_many(&c.inventory)?
    } else {
        match cfg.inventory.as_ref() {
            Some(i) => inventory::Inventory::load(i)?,
            None if default.exists() => inventory::Inventory::load("/etc/ansible/hosts")?,
            None => {
                eprintln!(
                    "[WARNING]: No inventory was parsed, only implicit localhost is available"
                );
                inventory::Inventory::empty_localhost()
            }
        }
    };
    if inv.hosts.is_empty() {
        eprintln!(
            "[WARNING]: provided hosts list is empty, only localhost is available. Note that the implicit localhost does not match 'all'"
        );
    }
    // CLI connection overrides go into "all" group vars (lowest) -> use extra to keep simple
    let abs = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if abs(dir) != abs(&inv.base_dir) {
        inv.extra_var_dirs.push(dir.to_path_buf());
    }
    let mut extra = parse_extra(&c.extra_vars)?;
    {
        let all = inv.groups.entry("all".into()).or_default();
        if let Some(u) = c.user.as_ref().or(cfg.remote_user.as_ref()) {
            all.vars.insert("ansible_user".into(), u.clone().into());
        }
        if let Some(m) = &cfg.become_method {
            all.vars
                .insert("ansible_become_method".into(), m.clone().into());
        }
        if c.private_key.is_none()
            && let Some(k) = &cfg.private_key_file
        {
            all.vars
                .insert("ansible_ssh_private_key_file".into(), k.clone().into());
        }
        if let Some(m) = &c.become_method {
            all.vars
                .insert("ansible_become_method".into(), m.clone().into());
        }
        if c.ask_pass {
            let pw = rpassword::prompt_password("SSH password: ")?;
            all.vars.insert("ansible_password".into(), pw.into());
        } else if let Some(f) = c.connection_password_file.clone().or_else(|| {
            std::env::var("ANSIBLE_CONNECTION_PASSWORD_FILE")
                .ok()
                .filter(|s| !s.is_empty())
        }) {
            let pw = read_password_file(&f)?;
            all.vars.insert("ansible_password".into(), pw.into());
        }
        if c.ask_become_pass {
            let pw = rpassword::prompt_password("BECOME password: ")?;
            all.vars.insert("ansible_become_password".into(), pw.into());
            all.vars.insert("ansible_become".into(), true.into());
        } else if let Some(f) = c.become_password_file.clone().or_else(|| {
            std::env::var("ANSIBLE_BECOME_PASSWORD_FILE")
                .ok()
                .filter(|s| !s.is_empty())
        }) {
            let pw = read_password_file(&f)?;
            all.vars.insert("ansible_become_password".into(), pw.into());
            all.vars.insert("ansible_become".into(), true.into());
        }
        let _ = (&c.sftp_extra_args, &c.scp_extra_args);
        let mut sargs = vec![];
        for a in [&c.ssh_common_args, &c.ssh_extra_args]
            .into_iter()
            .flatten()
        {
            sargs.push(a.clone());
        }
        if !sargs.is_empty() {
            all.vars
                .insert("ansible_ssh_extra_args".into(), sargs.join(" ").into());
        }
        if !c.become_ && cfg.become_ == Some(true) {
            all.vars.insert("ansible_become".into(), true.into());
        }
        if c.become_user.is_none()
            && let Some(bu) = &cfg.become_user
        {
            all.vars
                .insert("ansible_become_user".into(), bu.clone().into());
        }
        if let Some(bf) = c.become_flags.as_ref().or(cfg.become_flags.as_ref()) {
            all.vars
                .insert("ansible_become_flags".into(), bf.clone().into());
        }
        if let Some(k) = &c.private_key {
            all.vars
                .insert("ansible_ssh_private_key_file".into(), k.clone().into());
        }
        if let Some(cn) = &c.connection {
            all.vars
                .insert("ansible_connection".into(), cn.clone().into());
        }
        if c.become_ {
            all.vars.insert("ansible_become".into(), true.into());
        }
        if let Some(bu) = &c.become_user {
            all.vars
                .insert("ansible_become_user".into(), bu.clone().into());
        }
    }
    extra.retain(|_, _| true);
    let split = |v: &Vec<String>| {
        v.iter()
            .flat_map(|s| s.split(',').map(|x| x.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
    };
    let need_hostvars = contains_hostvars(dir, 0);
    Ok(executor::Runner {
        inv: std::sync::RwLock::new(inv),
        opts: executor::Opts {
            check: c.check,
            diff: c.diff,
            verbose: c.verbose,
            skip_tags: split(&c.skip_tags),
            extra_vars: extra,
            limit: c.limit.as_ref().map(|l| match l.strip_prefix('@') {
                // `--limit @file`: one pattern per line
                Some(f) => std::fs::read_to_string(f)
                    .map(|t| {
                        t.lines()
                            .map(str::trim)
                            .filter(|x| !x.is_empty() && !x.starts_with('#'))
                            .collect::<Vec<_>>()
                            .join(":")
                    })
                    .unwrap_or_else(|_| l.clone()),
                None => l.clone(),
            }),
            forks: c.forks.or(cfg.forks).unwrap_or(5),
            ..Default::default()
        },
        templar: template::Templar::new(),
        sink: if c.output == "json" {
            std::sync::Arc::new(events::JsonSink(std::sync::Mutex::new(std::io::stdout())))
        } else {
            std::sync::Arc::new(events::ConsoleSink {
                selective: Default::default(),
                dense: Default::default(),
                color: {
                    // ANSIBLE_FORCE_COLOR wins over ANSIBLE_NOCOLOR/NO_COLOR (ansible parity)
                    if config::truthy(&std::env::var("ANSIBLE_FORCE_COLOR").unwrap_or_default()) {
                        true
                    } else {
                        std::io::stdout().is_terminal()
                            && std::env::var_os("ANSIBLE_NOCOLOR").is_none()
                            && std::env::var_os("NO_COLOR").is_none()
                    }
                },
                verbose: c.verbose,
                style: style.unwrap_or_else(events::Style::from_env),
                json: Default::default(),
            })
        },
        need_hostvars,
        playbook_dir: std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()),
        all_stats: Default::default(),
        started: std::sync::atomic::AtomicBool::new(false),
        play_no: std::sync::atomic::AtomicUsize::new(0),
        callbacks: std::env::var("ANSIBLE_CALLBACKS_ENABLED")
            .ok()
            .or_else(|| cfg.callbacks_enabled.clone())
            .unwrap_or_default()
            .split(',')
            .map(|c| c.trim().rsplit('.').next().unwrap_or("").to_string())
            .filter(|c| !c.is_empty())
            .collect(),
        task_times: Default::default(),
        cur_task: Default::default(),
        free_banner: Default::default(),
        custom_stats: Default::default(),
        t0: std::time::Instant::now(),
        abort: std::sync::atomic::AtomicBool::new(false),
        fact_cache: match crate::factcache::FactCache::from_config() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("ERROR! {e}");
                std::process::exit(2);
            }
        },
        discovered_interpreters: Default::default(),
        step_continue: std::sync::atomic::AtomicBool::new(false),
        step_lock: Default::default(),
    })
}

fn init_vault(file: &Option<String>, ask: bool, ids: &[String]) -> Result<()> {
    let mut pws: Vec<(Option<String>, String)> = vec![];
    for id in ids {
        let (label, src) = match id.split_once('@') {
            Some((l, s)) => (Some(l.to_string()).filter(|l| !l.is_empty()), s),
            None => (None, id.as_str()),
        };
        let pw = if src == "prompt" {
            rpassword::prompt_password(format!(
                "Vault password ({}): ",
                label.as_deref().unwrap_or("default")
            ))?
        } else {
            vault::load_password_file(src)?
        };
        pws.push((label, pw));
    }
    if let Some(f) = file {
        pws.push((None, vault::load_password_file(f)?));
    } else if let Some(f) = &config::get().vault_password_file {
        pws.push((None, vault::load_password_file(f)?));
    }
    if ask {
        pws.push((None, rpassword::prompt_password("Vault password: ")?));
    }
    vault::set_passwords(pws);
    Ok(())
}

fn vault_cmd(
    action: &str,
    args: &[String],
    new_pw_file: &Option<String>,
    name: &Option<String>,
    label: &Option<String>,
) -> Result<i32> {
    let pw = vault::password_for(label.as_deref()).ok_or_else(|| {
        anyhow!(
            "a vault password is required (--vault-password-file, --vault-id or --ask-vault-pass)"
        )
    })?;
    match action {
        "encrypt" => {
            for f in args {
                let data = std::fs::read(f)?;
                if vault::is_vault(&data) {
                    return Err(anyhow!("{f} is already encrypted"));
                }
                std::fs::write(f, vault::encrypt(&data, &pw, label.as_deref())?)?;
                println!("Encryption successful");
            }
        }
        "decrypt" => {
            for f in args {
                let data = std::fs::read_to_string(f)?;
                std::fs::write(f, vault::decrypt(&data, &pw)?)?;
                println!("Decryption successful");
            }
        }
        "view" => {
            for f in args {
                let data = std::fs::read_to_string(f)?;
                print!("{}", String::from_utf8_lossy(&vault::decrypt(&data, &pw)?));
            }
        }
        "rekey" => {
            let npf = new_pw_file
                .as_ref()
                .ok_or_else(|| anyhow!("--new-vault-password-file is required"))?;
            let npw = vault::load_password_file(npf)?;
            for f in args {
                let data = std::fs::read_to_string(f)?;
                let plain = vault::decrypt(&data, &pw)?;
                std::fs::write(f, vault::encrypt(&plain, &npw, label.as_deref())?)?;
                println!("Rekey successful");
            }
        }
        "encrypt_string" | "encrypt-string" => {
            let text = args.join(" ");
            let enc = vault::encrypt(text.as_bytes(), &pw, label.as_deref())?;
            let indented: String = enc.lines().map(|l| format!("    {l}\n")).collect();
            match name {
                Some(n) => print!("{n}: !vault |\n{indented}"),
                None => print!("!vault |\n{indented}"),
            }
        }
        other => return Err(anyhow!("unknown vault action '{other}'")),
    }
    Ok(0)
}

#[cfg(unix)]
extern "C" fn handle_sigint(_: libc::c_int) {
    // Match ansible-playbook's KeyboardInterrupt path: print the error line and
    // exit 99 immediately (notified handlers are NOT flushed on Ctrl-C).
    const MSG: &[u8] = b"[ERROR]: User interrupted execution\n";
    unsafe {
        libc::write(2, MSG.as_ptr() as *const libc::c_void, MSG.len());
        libc::_exit(99);
    }
}

#[cfg(unix)]
fn install_sigint_handler() {
    unsafe {
        libc::signal(
            libc::SIGINT,
            handle_sigint as *const () as libc::sighandler_t,
        );
    }
}

#[cfg(not(unix))]
fn install_sigint_handler() {}

fn run() -> Result<i32> {
    let cli = Cli::parse_from(dispatch_args());
    if let Cmd::Playbook { common, .. }
    | Cmd::Adhoc { common, .. }
    | Cmd::Inventory { common, .. } = &cli.cmd
    {
        config::init(|c| {
            if let Some(t) = common.timeout {
                c.timeout = Some(t);
            }
        });
    }
    // real registers pre-seeded secrets right after argument parsing for the
    // ansible/ansible-playbook/ansible-console commands (cli/__init__.py)
    if matches!(cli.cmd, Cmd::Playbook { .. } | Cmd::Adhoc { .. }) {
        secrets::load_secret_input_files()?;
    }
    match &cli.cmd {
        Cmd::Playbook { common, .. }
        | Cmd::Adhoc { common, .. }
        | Cmd::Inventory { common, .. } => init_vault(
            &common.vault_password_file,
            common.ask_vault_pass,
            &common.vault_id,
        )?,
        Cmd::Vault {
            vault_password_file,
            ask_vault_pass,
            vault_id,
            ..
        } => init_vault(vault_password_file, *ask_vault_pass, vault_id)?,
        _ => {}
    }
    match cli.cmd {
        Cmd::Man => {
            let cmd = <Cli as clap::CommandFactory>::command();
            clap_mangen::Man::new(cmd).render(&mut std::io::stdout())?;
            Ok(0)
        }
        Cmd::Doc { names, list } => {
            use modules::supported::DOCS;
            if list || names.is_empty() {
                for (n, d) in DOCS {
                    println!("{n:<28} {d}");
                }
                return Ok(0);
            }
            let mut rc = 0;
            for n in names {
                let short = n.rsplit('.').next().unwrap_or(&n).to_string();
                match DOCS.iter().find(|(m, _)| *m == short) {
                    Some((m, d)) => {
                        println!("> ANSIBLE.BUILTIN.{} (ransible native)\n", m.to_uppercase());
                        println!("  {d}.\n");
                        println!(
                            "  Implemented natively; see COMPATIBILITY.md for the supported options and the ansible-core documentation for their meaning."
                        );
                    }
                    None if modules::supported::is_supported(&short) => {
                        println!(
                            "> {} (ransible native)\n  No description available.",
                            short.to_uppercase()
                        );
                    }
                    None => {
                        eprintln!("[WARNING]: module {n} not found in the native module list");
                        rc = 1;
                    }
                }
            }
            Ok(rc)
        }
        Cmd::Config {
            action,
            ptype,
            only_changed,
            args,
        } => {
            let cfg = config::get();
            // Value-source annotation parity with `ansible-config dump`: `(default)`,
            // `(env: ANSIBLE_X)` or the config file path when set via ansible.cfg.
            let src = |ini_keys: &[(&str, &str)], env_name: &str| -> String {
                if std::env::var(env_name)
                    .ok()
                    .filter(|v| !v.is_empty())
                    .is_some()
                {
                    format!("env: {env_name}")
                } else if ini_keys
                    .iter()
                    .any(|(s, k)| cfg.ini.contains_key(&(s.to_string(), k.to_string())))
                {
                    cfg.path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "default".into())
                } else {
                    "default".into()
                }
            };
            // python repr parity: bools print True/False, unset strings print None,
            // list options print ['a', 'b']
            let pybool = |b: bool| String::from(if b { "True" } else { "False" });
            let pylist = |parts: &[String]| {
                format!(
                    "[{}]",
                    parts
                        .iter()
                        .map(|p| format!("'{p}'"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let cb: Vec<String> = cfg
                .callbacks_enabled
                .as_ref()
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let rp: Vec<String> = cfg
                .roles_path
                .as_ref()
                .map(|v| v.split(':').map(String::from).collect())
                .unwrap_or_else(|| {
                    // real ansible expands ~ in config values, including defaults
                    [
                        "~/.ansible/roles",
                        "/usr/share/ansible/roles",
                        "/etc/ansible/roles",
                    ]
                    .iter()
                    .map(|s| config::expand(s))
                    .collect()
                });
            // alphabetical, like the real dump; empty source = no annotation (CONFIG_FILE)
            let entries: Vec<(String, String, String)> = vec![
                (
                    "CALLBACKS_ENABLED".into(),
                    src(
                        &[
                            ("defaults", "callbacks_enabled"),
                            ("defaults", "callback_whitelist"),
                        ],
                        "ANSIBLE_CALLBACKS_ENABLED",
                    ),
                    pylist(&cb),
                ),
                (
                    "CONFIG_FILE()".into(),
                    String::new(),
                    cfg.path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "None".into()),
                ),
                (
                    "DEFAULT_BECOME".into(),
                    src(&[("privilege_escalation", "become")], "ANSIBLE_BECOME"),
                    pybool(cfg.become_.unwrap_or(false)),
                ),
                (
                    "DEFAULT_BECOME_FLAGS".into(),
                    src(
                        &[("privilege_escalation", "become_flags")],
                        "ANSIBLE_BECOME_FLAGS",
                    ),
                    cfg.become_flags.clone().unwrap_or_default(),
                ),
                (
                    "DEFAULT_BECOME_METHOD".into(),
                    src(
                        &[("privilege_escalation", "become_method")],
                        "ANSIBLE_BECOME_METHOD",
                    ),
                    cfg.become_method.clone().unwrap_or_else(|| "sudo".into()),
                ),
                (
                    "DEFAULT_BECOME_USER".into(),
                    src(
                        &[("privilege_escalation", "become_user")],
                        "ANSIBLE_BECOME_USER",
                    ),
                    cfg.become_user.clone().unwrap_or_else(|| "root".into()),
                ),
                (
                    "DEFAULT_FORKS".into(),
                    src(&[("defaults", "forks")], "ANSIBLE_FORKS"),
                    cfg.forks.unwrap_or(5).to_string(),
                ),
                (
                    "DEFAULT_HOST_LIST".into(),
                    src(&[("defaults", "inventory")], "ANSIBLE_INVENTORY"),
                    pylist(&[cfg
                        .inventory
                        .clone()
                        .unwrap_or_else(|| "/etc/ansible/hosts".into())]),
                ),
                (
                    "DEFAULT_PRIVATE_KEY_FILE".into(),
                    src(
                        &[("defaults", "private_key_file")],
                        "ANSIBLE_PRIVATE_KEY_FILE",
                    ),
                    cfg.private_key_file
                        .clone()
                        .unwrap_or_else(|| "None".into()),
                ),
                (
                    "DEFAULT_REMOTE_USER".into(),
                    src(&[("defaults", "remote_user")], "ANSIBLE_REMOTE_USER"),
                    cfg.remote_user.clone().unwrap_or_else(|| "None".into()),
                ),
                (
                    "DEFAULT_ROLES_PATH".into(),
                    src(&[("defaults", "roles_path")], "ANSIBLE_ROLES_PATH"),
                    pylist(&rp),
                ),
                (
                    "DEFAULT_STDOUT_CALLBACK".into(),
                    src(
                        &[("defaults", "stdout_callback")],
                        "ANSIBLE_STDOUT_CALLBACK",
                    ),
                    cfg.stdout_callback
                        .clone()
                        .unwrap_or_else(|| "default".into()),
                ),
                (
                    "DEFAULT_TIMEOUT".into(),
                    src(&[("defaults", "timeout")], "ANSIBLE_TIMEOUT"),
                    cfg.timeout.unwrap_or(10).to_string(),
                ),
                (
                    "DEFAULT_VAULT_PASSWORD_FILE".into(),
                    src(
                        &[("defaults", "vault_password_file")],
                        "ANSIBLE_VAULT_PASSWORD_FILE",
                    ),
                    cfg.vault_password_file
                        .clone()
                        .unwrap_or_else(|| "None".into()),
                ),
                (
                    "HOST_KEY_CHECKING".into(),
                    src(
                        &[("defaults", "host_key_checking")],
                        "ANSIBLE_HOST_KEY_CHECKING",
                    ),
                    pybool(cfg.host_key_checking.unwrap_or(true)),
                ),
                // '_' sorts after the uppercase names, like the real dump; the
                // pathlist value is shown resolved, like the real dump
                (
                    "_SECRETS_INPUT_FILES".into(),
                    src(&[], "_ANSIBLE_SECRETS_INPUT_FILES"),
                    pylist(
                        &std::env::var("_ANSIBLE_SECRETS_INPUT_FILES")
                            .unwrap_or_default()
                            .split(',')
                            .map(|s| s.trim())
                            .filter(|s| !s.is_empty())
                            .map(secrets::resolve_path)
                            .collect::<Vec<String>>(),
                    ),
                ),
            ];
            match action.as_str() {
                "view" => match &cfg.path {
                    Some(p) => print!("{}", std::fs::read_to_string(p)?),
                    None => println!("# no ansible.cfg found"),
                },
                "list" => {
                    for (n, s, v) in &entries {
                        let name = n.split('(').next().unwrap_or(n);
                        println!("{name}:\n  description: current value '{v}' (source: {s})");
                    }
                }
                "dump" => {
                    let want_plugin_type = !matches!(ptype.as_str(), "all" | "base");
                    if !want_plugin_type {
                        for (n, s, v) in &entries {
                            if only_changed && s == "default" {
                                continue;
                            }
                            if s.is_empty() {
                                println!("{n} = {v}");
                            } else {
                                println!("{n}({s}) = {v}");
                            }
                        }
                    }
                    let section_types: Vec<&str> = if ptype == "all" {
                        vec![]
                    } else {
                        vec![ptype.as_str()]
                    };
                    let mut any_plugin = false;
                    for sec in config_plugins::SECTIONS {
                        if !section_types.is_empty() && !section_types.contains(&sec.cli) {
                            continue;
                        }
                        // GALAXY_SERVERS and empty plugin types print a bare blank section
                        if sec.plugins.is_empty() {
                            if ptype == "all" && args.is_empty() {
                                println!("\n{}:", sec.title);
                            }
                            continue;
                        }
                        let mut printed_heading = false;
                        for p in sec.plugins {
                            if !args.is_empty() && !args.iter().any(|a| a == p.name) {
                                continue;
                            }
                            let opts: Vec<_> = p
                                .options
                                .iter()
                                .filter(|o| !only_changed || o.origin != "default")
                                .collect();
                            if only_changed && opts.is_empty() {
                                continue;
                            }
                            if !printed_heading {
                                if ptype == "all" {
                                    println!("\n{}:\n{}", sec.title, "=".repeat(sec.title.len()));
                                }
                                printed_heading = true;
                            }
                            any_plugin = true;
                            println!("{}:\n{}", p.name, "_".repeat(p.name.len()));
                            for o in opts {
                                println!("{}({}) = {}", o.name, o.origin, o.display);
                            }
                            println!();
                        }
                    }
                    let _ = any_plugin;
                }
                other => {
                    return Err(anyhow!(
                        "unsupported config action '{other}' (list, dump, view)"
                    ));
                }
            }
            Ok(0)
        }
        Cmd::Pull {
            url,
            directory,
            checkout,
            playbooks,
            extra_vars,
            force,
            only_if_changed,
        } => {
            let host = std::env::var("HOSTNAME").unwrap_or_else(|_| {
                std::process::Command::new("hostname")
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .unwrap_or_else(|_| "localhost".into())
            });
            let dir = directory.unwrap_or_else(|| {
                PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
                    .join(".ansible/pull")
                    .join(&host)
            });
            let git = |args: &[&str], cwd: Option<&Path>| -> Result<String> {
                let mut c = std::process::Command::new("git");
                c.args(args);
                if let Some(d) = cwd {
                    c.current_dir(d);
                }
                let o = c.output()?;
                if !o.status.success() {
                    return Err(anyhow!(
                        "git {}: {}",
                        args.join(" "),
                        String::from_utf8_lossy(&o.stderr).trim()
                    ));
                }
                Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
            };
            let before = if dir.join(".git").is_dir() {
                git(&["rev-parse", "HEAD"], Some(&dir)).ok()
            } else {
                None
            };
            if before.is_none() {
                if let Some(parent) = dir.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut a = vec!["clone"];
                if let Some(c) = checkout.as_deref() {
                    a.extend(["-b", c]);
                }
                let d = dir.display().to_string();
                a.extend([url.as_str(), d.as_str()]);
                git(&a, None)?;
            } else {
                git(&["fetch", "--tags", "origin"], Some(&dir))?;
                let target = checkout.clone().unwrap_or_else(|| "FETCH_HEAD".into());
                if checkout.is_some() {
                    git(&["checkout", "-f", &target], Some(&dir))?;
                    let _ = git(&["pull", "--ff-only"], Some(&dir));
                } else {
                    git(&["merge", "--ff-only", "FETCH_HEAD"], Some(&dir))
                        .or_else(|_| git(&["reset", "--hard", "FETCH_HEAD"], Some(&dir)))?;
                }
            }
            let after = git(&["rev-parse", "HEAD"], Some(&dir))?;
            if only_if_changed && !force && before.as_deref() == Some(after.as_str()) {
                println!("Repository has not changed, quitting.");
                return Ok(0);
            }
            let pbs: Vec<String> = if playbooks.is_empty() {
                [
                    format!("{host}.yml"),
                    format!("{}.yml", host.split('.').next().unwrap_or("")),
                    "local.yml".to_string(),
                ]
                .into_iter()
                .filter(|p| dir.join(p).is_file())
                .take(1)
                .collect()
            } else {
                playbooks
            };
            if pbs.is_empty() {
                return Err(anyhow!(
                    "no playbook found in {} (tried <hostname>.yml, local.yml)",
                    dir.display()
                ));
            }
            let exe = std::env::current_exe()?;
            let mut rc = 0;
            for pb in pbs {
                let mut c = std::process::Command::new(&exe);
                c.arg("playbook")
                    .arg(dir.join(&pb))
                    .args(["-i", "localhost,", "-c", "local"]);
                for e in &extra_vars {
                    c.args(["-e", e]);
                }
                c.current_dir(&dir);
                let st = c.status()?;
                rc = rc.max(st.code().unwrap_or(1));
            }
            Ok(rc)
        }
        Cmd::Galaxy {
            action,
            names,
            role_file,
            roles_path,
            force,
        } => {
            // `galaxy role|collection init|list|remove|build ...`
            if matches!(action.as_str(), "role" | "collection")
                && matches!(
                    names.first().map(|s| s.as_str()),
                    Some("init" | "list" | "remove" | "build")
                )
            {
                let sub = names[0].clone();
                let rest = &names[1..];
                let roles_dir = roles_path
                    .clone()
                    .unwrap_or_else(galaxy::default_roles_path);
                let colls_dir = roles_path
                    .clone()
                    .unwrap_or_else(galaxy::default_collections_path);
                match (action.as_str(), sub.as_str()) {
                    ("role", "init") => {
                        let n = rest
                            .first()
                            .ok_or_else(|| anyhow!("usage: galaxy role init <name>"))?;
                        let d = galaxy::role_init(n, Path::new("."), force)?;
                        println!("- Role {n} was created successfully ({})", d.display());
                    }
                    ("role", "list") => {
                        println!("# {}", roles_dir.display());
                        for (n, v) in galaxy::role_list(&roles_dir) {
                            println!("- {n}, {v}");
                        }
                    }
                    ("role", "remove") => {
                        for n in rest {
                            if galaxy::role_remove(n, &roles_dir)? {
                                println!("- successfully removed {n}");
                            } else {
                                println!("- the role {n} was not found");
                            }
                        }
                    }
                    ("collection", "init") => {
                        let n = rest
                            .first()
                            .ok_or_else(|| anyhow!("usage: galaxy collection init <ns.name>"))?;
                        let d = galaxy::collection_init(n, Path::new("."), force)?;
                        println!(
                            "- Collection {n} was created successfully ({})",
                            d.display()
                        );
                    }
                    ("collection", "list") => {
                        println!("# {}", colls_dir.join("ansible_collections").display());
                        println!("Collection        Version");
                        println!("----------------- -------");
                        for (n, v) in galaxy::collection_list(&colls_dir) {
                            println!("{n:<17} {v}");
                        }
                    }
                    ("collection", "build") => {
                        let dir = rest
                            .first()
                            .map(PathBuf::from)
                            .unwrap_or_else(|| PathBuf::from("."));
                        let a = galaxy::collection_build(&dir, Path::new("."), force)?;
                        println!(
                            "Created collection for {} at {}",
                            dir.display(),
                            a.display()
                        );
                    }
                    (a, s) => return Err(anyhow!("unsupported galaxy command '{a} {s}'")),
                }
                return Ok(0);
            }
            // `galaxy install ...` | `galaxy role install ...` | `galaxy collection install ...`
            let (kind, mut names) = match action.as_str() {
                "install" => ("both", names),
                "role" | "collection" => {
                    if names.first().map(|s| s.as_str()) != Some("install") {
                        return Err(anyhow!("usage: galaxy {action} install <names...>"));
                    }
                    (action.as_str(), names[1..].to_vec())
                }
                other => {
                    return Err(anyhow!(
                        "unsupported galaxy action '{other}' (install, role install, collection install)"
                    ));
                }
            };
            let dest = roles_path
                .clone()
                .unwrap_or_else(galaxy::default_roles_path);
            if let Some(f) = role_file {
                galaxy::install_file(&f, &dest, force)?;
            }
            if kind == "collection" {
                let croot = roles_path.unwrap_or_else(galaxy::default_collections_path);
                for n in names.drain(..) {
                    galaxy::install_collection(&n, &croot, force)?;
                }
            }
            for n in names {
                let req = galaxy::parse_requirements(&serde_json::json!([n]))
                    .0
                    .remove(0);
                galaxy::install_role(&req, &dest, force)?;
            }
            Ok(0)
        }
        #[cfg(feature = "server")]
        Cmd::Serve {
            listen,
            data_dir,
            admin_password_file,
            max_concurrent_jobs,
            tls_cert,
            tls_key,
            proxy_auth_header,
            proxy_groups_header,
            proxy_admin_group,
            proxy_operator_group,
            proxy_trusted_ip,
            oidc_issuer,
            oidc_client_id,
            oidc_client_secret_file,
            oidc_redirect_uri,
            oidc_username_claim,
            oidc_groups_claim,
            oidc_admin_group,
            oidc_operator_group,
            ldap_url,
            ldap_bind_dn,
            ldap_start_tls,
            ldap_group_base,
            ldap_group_filter,
            ldap_admin_group,
            ldap_operator_group,
        } => {
            let data_dir = data_dir.unwrap_or_else(|| {
                PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
                    .join(".ransible")
            });
            let admin_password = match admin_password_file {
                Some(f) => Some(std::fs::read_to_string(f)?.trim().to_string()),
                None => std::env::var("RANSIBLE_ADMIN_PASSWORD")
                    .ok()
                    .filter(|p| !p.is_empty()),
            };
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            rt.block_on(server::serve(server::Options {
                listen,
                data_dir,
                admin_password,
                max_jobs: max_concurrent_jobs,
                tls: tls_cert.zip(tls_key),
                ldap: match ldap_url {
                    Some(url) => Some(server::LdapCfg {
                        url,
                        bind_dn: ldap_bind_dn
                            .ok_or_else(|| anyhow!("--ldap-bind-dn is required with --ldap-url"))?,
                        start_tls: ldap_start_tls,
                        group_base: ldap_group_base,
                        group_filter: ldap_group_filter,
                        admin_group: ldap_admin_group,
                        operator_group: ldap_operator_group,
                    }),
                    None => None,
                },
                oidc: match oidc_issuer {
                    Some(issuer) => Some(server::OidcCfg {
                        issuer,
                        client_id: oidc_client_id.ok_or_else(|| {
                            anyhow!("--oidc-client-id is required with --oidc-issuer")
                        })?,
                        client_secret: match oidc_client_secret_file {
                            Some(f) => Some(std::fs::read_to_string(&f)?.trim().to_string()),
                            None => None,
                        },
                        redirect_uri: oidc_redirect_uri.ok_or_else(|| {
                            anyhow!("--oidc-redirect-uri is required with --oidc-issuer")
                        })?,
                        username_claim: oidc_username_claim,
                        groups_claim: oidc_groups_claim,
                        admin_group: oidc_admin_group,
                        operator_group: oidc_operator_group,
                    }),
                    None => None,
                },
                proxy_auth: proxy_auth_header.map(|header| server::ProxyAuth {
                    header,
                    groups_header: proxy_groups_header,
                    admin_group: proxy_admin_group,
                    operator_group: proxy_operator_group,
                    trusted: if proxy_trusted_ip.is_empty() {
                        vec!["127.0.0.1".parse().unwrap(), "::1".parse().unwrap()]
                    } else {
                        proxy_trusted_ip
                    },
                }),
            }))?;
            Ok(0)
        }
        Cmd::Worker {
            server,
            token,
            cacert,
            insecure_skip_verify,
            allow_insecure_http,
            max_jobs,
        } => {
            worker::run(worker::Options {
                server,
                token,
                cacert,
                insecure_skip_verify,
                allow_insecure_http,
                max_jobs,
            })?;
            Ok(0)
        }
        Cmd::Completions { shell } => {
            use clap::CommandFactory;
            clap_complete::generate(
                shell,
                &mut Cli::command(),
                "ransible",
                &mut std::io::stdout(),
            );
            Ok(0)
        }
        Cmd::Vault {
            action,
            args,
            new_vault_password_file,
            name,
            label,
            ..
        } => vault_cmd(&action, &args, &new_vault_password_file, &name, &label),
        Cmd::Playbook {
            playbook: pbs,
            common,
            list_tasks,
            list_hosts,
            syntax_check,
            list_tags,
            start_at_task,
            tags,
            step,
            ..
        } => {
            install_sigint_handler();
            if pbs.is_empty() {
                return Err(anyhow!("no playbook given"));
            }
            // real ansible checks that every playbook exists/is a file before
            // building the inventory or loading it
            for pb in &pbs {
                if !pb.exists() {
                    return Err(anyhow!("the playbook: {} could not be found", pb.display()));
                }
                if !pb.is_file() && !is_fifo(pb) {
                    return Err(anyhow!(
                        "the playbook: {} does not appear to be a file",
                        pb.display()
                    ));
                }
            }
            let dir = pbs[0]
                .parent()
                .map(|p| {
                    if p.as_os_str().is_empty() {
                        PathBuf::from(".")
                    } else {
                        p.to_path_buf()
                    }
                })
                .unwrap_or_else(|| PathBuf::from("."));
            // unknown ANSIBLE_STDOUT_CALLBACK / stdout_callback: real errors
            // `Could not load 'x' callback plugin.` (exit 1) instead of falling back
            let cb = std::env::var("ANSIBLE_STDOUT_CALLBACK")
                .ok()
                .filter(|v| !v.is_empty())
                .or_else(|| config::get().stdout_callback.clone())
                .unwrap_or_default();
            if !cb.is_empty() {
                let short = cb.rsplit('.').next().unwrap_or("");
                if short == "actionable" {
                    return Err(anyhow!(
                        "The 'community.general.actionable' callback plugin has been removed. Use the 'default' callback plugin with 'display_skipped_hosts = no' and 'display_ok_hosts = no' options. This feature was removed from collection 'community.general' version 2.0.0."
                    ));
                }
                if !matches!(
                    short,
                    "default"
                        | "minimal"
                        | "oneline"
                        | "selective"
                        | "unixy"
                        | "dense"
                        | "null"
                        | "json"
                        | "yaml"
                ) {
                    return Err(anyhow!("Could not load '{cb}' callback plugin."));
                }
            }
            let mut runner = build_runner(&common, &dir, None)?;
            runner.opts.tags = tags
                .iter()
                .flat_map(|s| s.split(','))
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            runner.opts.list_tasks = list_tasks;
            runner.opts.step = step;
            runner.opts.list_hosts = list_hosts;
            runner.opts.list_tags = list_tags;
            runner.opts.start_at_task = start_at_task;
            let mut plays = vec![];
            for pb in &pbs {
                match playbook::load_playbook(pb) {
                    Ok(p) => plays.extend(p),
                    Err(e) => {
                        // parser errors exit 4, like ansible (AnsibleParserError)
                        eprintln!("[ERROR]: {e:#}");
                        return Ok(4);
                    }
                }
            }
            if syntax_check {
                let errs = playbook::syntax_errors(&plays);
                if let Some(e) = errs.first() {
                    eprintln!("[ERROR]: {e}");
                    return Ok(4);
                }
                println!("\nplaybook: {}", pbs[0].display());
                return Ok(0);
            }
            // like Ansible, a task naming a module that cannot exist in ansible.builtin aborts
            // before anything runs (other collections may be provided by the user's environment)
            if let Some(e) = playbook::syntax_errors(&plays).into_iter().find(|e| {
                e.contains("'ansible.")
                    || e.split('\'')
                        .nth(1)
                        .map(|n| !n.contains('.'))
                        .unwrap_or(false)
            }) {
                eprintln!("[ERROR]: {e}");
                return Ok(4);
            }
            if list_tasks || list_hosts || list_tags {
                println!("\nplaybook: {}", pbs[0].display());
            }
            if common.verbose > 0 {
                match &config::get().path {
                    Some(p) => println!("Using {} as config file", p.display()),
                    None => println!("No config file found; using defaults"),
                }
            }
            runner.sink.emit(&events::Event::PlaybookStart {
                playbook: pbs[0].display().to_string(),
            });
            let mut ok = true;
            for play in plays.iter_mut() {
                if runner.abort.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                if !runner.run_play(play)? {
                    ok = false;
                    // Ansible stops once all hosts in a play failed; continue for remaining hosts
                }
            }
            if list_tasks || list_hosts || list_tags {
                return Ok(0);
            }
            let code = runner.recap();
            let rc = if code != 0 {
                code
            } else if ok {
                0
            } else {
                2
            };
            runner.sink.emit(&events::Event::PlaybookEnd { rc });
            Ok(rc)
        }
        Cmd::Adhoc {
            pattern,
            module,
            args,
            common,
            one_line,
            background,
            poll,
            tree,
            list_hosts,
        } => {
            install_sigint_handler();
            // ansible adhoc: default stdout callback is `minimal`, `-o` switches to
            // `oneline` (both already implemented as playbook styles); no PLAY/TASK
            // banners or recap.
            let style = if one_line {
                events::Style::Oneline
            } else {
                events::Style::Minimal
            };
            let mut runner = build_runner(&common, Path::new("."), Some(style))?;
            runner.need_hostvars = false;
            if list_hosts {
                let inv = runner.inv.read().unwrap();
                let hosts = inv.select(&pattern);
                println!("  hosts ({}):", hosts.len());
                for h in hosts {
                    println!("    {h}");
                }
                return Ok(0);
            }
            if let Some(tdir) = &tree {
                runner.sink = std::sync::Arc::new(events::MultiSink(vec![
                    runner.sink.clone(),
                    std::sync::Arc::new(events::TreeSink {
                        dir: PathBuf::from(tdir),
                        verbose: common.verbose,
                    }),
                ]));
            }
            let m = playbook::norm_module(&module);
            let freeform = ["command", "shell", "raw", "script"].contains(&m.as_str());
            let margs = if args.is_empty() {
                Value::Object(Map::new())
            } else if freeform {
                serde_json::json!({ "_raw_params": args })
            } else if let Some(kv) = playbook::parse_kv(&args) {
                Value::Object(kv)
            } else {
                serde_json::json!({ "_raw_params": args })
            };
            let mut task = playbook::Task {
                name: Some(m.to_string()),
                module: m,
                args: margs,
                dir: PathBuf::from("."),
                ..Default::default()
            };
            if let Some(b) = background {
                task.kw.insert("async".into(), Value::from(b));
                task.kw
                    .insert("poll".into(), Value::from(poll.unwrap_or(15)));
            }
            let mut play = playbook::Play {
                name: pattern.clone(),
                hosts: pattern,
                tasks: vec![task],
                dir: PathBuf::from("."),
                gather_facts: false,
                ..Default::default()
            };
            runner.run_play(&mut play)?;
            Ok(runner.recap())
        }
        Cmd::Inventory {
            common,
            pattern,
            list,
            graph,
            host,
            yaml,
            toml,
            export,
            vars,
        } => {
            let _ = vars;
            let runner = build_runner(&common, Path::new("."), None)?;
            let inv = runner.inv.read().unwrap();
            if list && yaml {
                print!("{}", pyfmt::yaml_dump(&inv.to_yaml_tree(), 2, true));
            } else if list && toml {
                print!("{}", toml_dump(&inv.to_export_json()));
            } else if list {
                let v = if export {
                    inv.to_export_json()
                } else {
                    inv.to_list_json()
                };
                println!("{}", pyfmt::json_dumps(&v, Some(4), true, true));
            } else if graph {
                print!("{}", inv.to_graph());
            } else if let Some(h) = host {
                if !inv.hosts.contains(&h) {
                    return Err(anyhow!("host '{h}' not found in the inventory"));
                }
                println!(
                    "{}",
                    pyfmt::json_dumps(
                        &serde_json::Value::Object(inv.vars_for(&h)),
                        Some(4),
                        true,
                        true
                    )
                );
            } else {
                for h in inv.select(&pattern) {
                    println!("{h}");
                }
            }
            Ok(0)
        }
    }
}

/// Minimal TOML rendering of the inventory (`[group]` tables, `[group.hosts.<h>]`/vars).
fn toml_dump(v: &serde_json::Value) -> String {
    fn scalar(v: &serde_json::Value) -> String {
        match v {
            serde_json::Value::String(s) => format!("{s:?}"),
            serde_json::Value::Array(a) => {
                format!("[{}]", a.iter().map(scalar).collect::<Vec<_>>().join(", "))
            }
            serde_json::Value::Null => "\"\"".into(),
            o => o.to_string(),
        }
    }
    let mut out = String::new();
    if let Some(o) = v.as_object() {
        for (k, g) in o {
            if k == "_meta" {
                continue;
            }
            if let Some(m) = g.as_object() {
                out += &format!("[{k}]\n");
                for (gk, gv) in m {
                    if gk != "vars" {
                        out += &format!("{gk} = {}\n", scalar(gv));
                    }
                }
                out.push('\n');
                if let Some(vars) = m.get("vars").and_then(|v| v.as_object()) {
                    out += &format!("[{k}.vars]\n");
                    for (vk, vv) in vars {
                        out += &format!("{vk} = {}\n", scalar(vv));
                    }
                    out.push('\n');
                }
            }
        }
    }
    out
}

/// Drop-in names: `ansible-playbook`, `ansible`, `ansible-vault`, `ansible-inventory`.
fn dispatch_args() -> Vec<String> {
    let mut args: Vec<String> = std::env::args().collect();
    let exe = args
        .first()
        .and_then(|a| {
            Path::new(a)
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
        })
        .unwrap_or_default();
    let sub = match exe.as_str() {
        "ansible-playbook" => Some("playbook"),
        "ansible" => Some("adhoc"),
        "ansible-vault" => Some("vault"),
        "ansible-inventory" => Some("inventory"),
        "ansible-doc" => Some("doc"),
        "ansible-config" => Some("config"),
        "ansible-pull" => Some("pull"),
        "ansible-galaxy" => Some("galaxy"),
        _ => None,
    };
    if let Some(s) = sub {
        args.insert(1, s.to_string());
    }
    args
}

/// playbook may be a FIFO (ansible-playbook accepts named pipes)
fn is_fifo(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        std::fs::metadata(p)
            .map(|m| m.file_type().is_fifo())
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = p;
        false
    }
}

fn main() {
    match run() {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("[ERROR]: {e:#}");
            std::process::exit(1);
        }
    }
}
