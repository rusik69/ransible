//! ansible.cfg + ANSIBLE_* environment configuration.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Default, Debug, Clone)]
pub struct Config {
    pub inventory: Option<String>,
    pub roles_path: Option<String>,
    pub remote_user: Option<String>,
    pub forks: Option<usize>,
    pub host_key_checking: Option<bool>,
    pub private_key_file: Option<String>,
    pub vault_password_file: Option<String>,
    pub become_: Option<bool>,
    pub become_user: Option<String>,
    pub become_method: Option<String>,
    pub become_flags: Option<String>,
    pub ssh_args: Option<String>,
    pub interpreter_python: Option<String>,
    /// DEFAULT_GATHERING: implicit | explicit | smart (ANSIBLE_GATHERING)
    pub gathering: Option<String>,
    pub timeout: Option<u64>,
    pub path: Option<PathBuf>,
    pub stdout_callback: Option<String>,
    pub callbacks_enabled: Option<String>,
    /// callback display options: `[defaults] display_ok_hosts` / `display_skipped_hosts`
    /// / `result_format` / `show_custom_stats` (env ANSIBLE_DISPLAY_* /
    /// ANSIBLE_CALLBACK_RESULT_FORMAT / ANSIBLE_SHOW_CUSTOM_STATS).
    pub display_ok_hosts: Option<bool>,
    pub display_skipped_hosts: Option<bool>,
    pub result_format: Option<String>,
    pub show_custom_stats: Option<bool>,
    /// fact caching (item 58): plugin name (`memory`/`jsonfile`/`yaml` supported;
    /// `pickle`/`redis`/`memcached`/... fail loudly), connection path, prefix,
    /// timeout in seconds. Mirrors ansible's CACHE_PLUGIN_* / FACT_CACHING_* knobs.
    pub fact_caching: Option<String>,
    pub fact_caching_connection: Option<String>,
    pub fact_caching_prefix: Option<String>,
    pub fact_caching_timeout: Option<u64>,
    /// Raw parsed ini of the config file that won, keyed (section, option) — used by
    /// `ansible-config dump` to annotate value sources like real ansible does.
    pub ini: HashMap<(String, String), String>,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

/// Initialise the global config, letting the CLI override file/env values.
pub fn init(f: impl FnOnce(&mut Config)) {
    let mut c = load();
    f(&mut c);
    let _ = CONFIG.set(c);
}

pub fn get() -> &'static Config {
    CONFIG.get_or_init(load)
}

pub(crate) fn truthy(s: &str) -> bool {
    matches!(
        s.trim().to_lowercase().as_str(),
        "1" | "true" | "yes" | "on" | "y" | "t"
    )
}

fn parse_ini(text: &str) -> HashMap<(String, String), String> {
    let mut out = HashMap::new();
    let mut sec = String::new();
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') || l.starts_with(';') {
            continue;
        }
        if l.starts_with('[') && l.ends_with(']') {
            sec = l[1..l.len() - 1].to_string();
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            let v = v
                .split(" #")
                .next()
                .unwrap_or(v)
                .split(" ;")
                .next()
                .unwrap_or(v);
            out.insert((sec.clone(), k.trim().to_string()), v.trim().to_string());
        }
    }
    out
}

pub(crate) fn expand(p: &str) -> String {
    if let Some(rest) = p.strip_prefix("~/")
        && let Ok(h) = std::env::var("HOME")
    {
        return format!("{h}/{rest}");
    }
    p.to_string()
}

pub fn load() -> Config {
    let mut cands: Vec<PathBuf> = vec![];
    if let Ok(p) = std::env::var("ANSIBLE_CONFIG") {
        cands.push(PathBuf::from(p));
    }
    cands.push(PathBuf::from("ansible.cfg"));
    if let Ok(h) = std::env::var("HOME") {
        cands.push(PathBuf::from(h).join(".ansible.cfg"));
    }
    cands.push(PathBuf::from("/etc/ansible/ansible.cfg"));
    let mut c = Config::default();
    let mut ini = HashMap::new();
    for p in cands {
        if p.is_file()
            && let Ok(t) = std::fs::read_to_string(&p)
        {
            ini = parse_ini(&t);
            let p = if p.is_absolute() {
                p
            } else {
                std::env::current_dir().map(|cwd| cwd.join(&p)).unwrap_or(p)
            };
            c.path = Some(p);
            break;
        }
    }
    let get = |sec: &str, k: &str| ini.get(&(sec.to_string(), k.to_string())).cloned();
    c.ini = ini.clone();
    c.inventory = get("defaults", "inventory").map(|s| expand(&s));
    c.roles_path = get("defaults", "roles_path")
        .map(|s| s.split(':').map(expand).collect::<Vec<_>>().join(":"));
    c.remote_user = get("defaults", "remote_user");
    c.forks = get("defaults", "forks").and_then(|s| s.parse().ok());
    c.host_key_checking = get("defaults", "host_key_checking").map(|s| truthy(&s));
    c.private_key_file = get("defaults", "private_key_file").map(|s| expand(&s));
    c.vault_password_file = get("defaults", "vault_password_file").map(|s| expand(&s));
    c.timeout = get("defaults", "timeout").and_then(|s| s.parse().ok());
    c.become_ = get("privilege_escalation", "become").map(|s| truthy(&s));
    c.become_user = get("privilege_escalation", "become_user");
    c.become_method = get("privilege_escalation", "become_method");
    c.become_flags = get("privilege_escalation", "become_flags");
    c.ssh_args = get("ssh_connection", "ssh_args");
    c.interpreter_python = get("defaults", "interpreter_python");
    c.gathering = get("defaults", "gathering");
    c.stdout_callback = get("defaults", "stdout_callback");
    c.callbacks_enabled =
        get("defaults", "callbacks_enabled").or_else(|| get("defaults", "callback_whitelist"));
    c.display_ok_hosts = get("defaults", "display_ok_hosts").map(|s| truthy(&s));
    c.display_skipped_hosts = get("defaults", "display_skipped_hosts").map(|s| truthy(&s));
    c.result_format =
        get("defaults", "callback_result_format").or_else(|| get("defaults", "result_format"));
    c.show_custom_stats = get("defaults", "show_custom_stats").map(|s| truthy(&s));
    // environment overrides
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    if let Some(v) = env("ANSIBLE_INVENTORY") {
        c.inventory = Some(v);
    }
    if let Some(v) = env("ANSIBLE_ROLES_PATH") {
        c.roles_path = Some(expand(&v));
    }
    if let Some(v) = env("ANSIBLE_REMOTE_USER") {
        c.remote_user = Some(v);
    }
    if let Some(v) = env("ANSIBLE_FORKS").and_then(|v| v.parse().ok()) {
        c.forks = Some(v);
    }
    if let Some(v) = env("ANSIBLE_HOST_KEY_CHECKING") {
        c.host_key_checking = Some(truthy(&v));
    }
    if let Some(v) = env("ANSIBLE_PRIVATE_KEY_FILE") {
        c.private_key_file = Some(v);
    }
    if let Some(v) = env("ANSIBLE_VAULT_PASSWORD_FILE") {
        c.vault_password_file = Some(v);
    }
    if let Some(v) = env("ANSIBLE_BECOME") {
        c.become_ = Some(truthy(&v));
    }
    if let Some(v) = env("ANSIBLE_BECOME_USER") {
        c.become_user = Some(v);
    }
    if let Some(v) = env("ANSIBLE_BECOME_METHOD") {
        c.become_method = Some(v);
    }
    if let Some(v) = env("ANSIBLE_BECOME_FLAGS") {
        c.become_flags = Some(v);
    }
    if let Some(v) = env("ANSIBLE_STDOUT_CALLBACK") {
        c.stdout_callback = Some(v);
    }
    if let Some(v) = env("ANSIBLE_CALLBACKS_ENABLED") {
        c.callbacks_enabled = Some(v);
    }
    if let Some(v) = env("ANSIBLE_DISPLAY_OK_HOSTS") {
        c.display_ok_hosts = Some(truthy(&v));
    }
    if let Some(v) = env("ANSIBLE_DISPLAY_SKIPPED_HOSTS") {
        c.display_skipped_hosts = Some(truthy(&v));
    }
    if let Some(v) = env("ANSIBLE_CALLBACK_RESULT_FORMAT") {
        c.result_format = Some(v);
    }
    if let Some(v) = env("ANSIBLE_SHOW_CUSTOM_STATS") {
        c.show_custom_stats = Some(truthy(&v));
    }
    if let Some(v) = env("ANSIBLE_SSH_ARGS") {
        c.ssh_args = Some(v);
    }
    if let Some(v) = env("ANSIBLE_TIMEOUT").and_then(|v| v.parse().ok()) {
        c.timeout = Some(v);
    }
    if let Some(v) = env("ANSIBLE_PYTHON_INTERPRETER") {
        c.interpreter_python = Some(v);
    }
    if let Some(v) = env("ANSIBLE_GATHERING") {
        c.gathering = Some(v);
    }
    // fact caching (item 58): ansible.cfg [defaults] fact_caching_* and the
    // ANSIBLE_FACT_CACHING_* / CACHE_PLUGIN_* environment overrides
    c.fact_caching = get("defaults", "fact_caching");
    c.fact_caching_connection = get("defaults", "fact_caching_connection");
    c.fact_caching_prefix = get("defaults", "fact_caching_prefix");
    c.fact_caching_timeout = get("defaults", "fact_caching_timeout").and_then(|v| v.parse().ok());
    if let Some(v) = env("ANSIBLE_CACHE_PLUGIN").or_else(|| env("ANSIBLE_FACT_CACHING")) {
        c.fact_caching = Some(v);
    }
    if let Some(v) =
        env("ANSIBLE_CACHE_PLUGIN_CONNECTION").or_else(|| env("ANSIBLE_FACT_CACHING_CONNECTION"))
    {
        c.fact_caching_connection = Some(v);
    }
    if let Some(v) =
        env("ANSIBLE_CACHE_PLUGIN_PREFIX").or_else(|| env("ANSIBLE_FACT_CACHING_PREFIX"))
    {
        c.fact_caching_prefix = Some(v);
    }
    if let Some(v) = env("ANSIBLE_CACHE_PLUGIN_TIMEOUT")
        .or_else(|| env("ANSIBLE_FACT_CACHING_TIMEOUT"))
        .and_then(|v| v.parse().ok())
    {
        c.fact_caching_timeout = Some(v);
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ini_parsing() {
        let m = parse_ini(
            "[defaults]\nforks = 20 # fast\ninventory=~/inv\n[ssh_connection]\nssh_args = -o A=b\n",
        );
        assert_eq!(m[&("defaults".into(), "forks".into())], "20");
        assert_eq!(m[&("ssh_connection".into(), "ssh_args".into())], "-o A=b");
    }
}
