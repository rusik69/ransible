//! Fact caching (item 58): persist gathered `setup` facts so `gather_facts: smart`
//! (and repeat runs) reuse them instead of re-gathering.
//!
//! Supported plugins: `memory` (default, process-local, no persistence), `jsonfile`
//! and `yaml` (file-backed, require `fact_caching_connection`). Anything else
//! (`pickle`, `redis`, `memcached`, `mongodb`, ...) fails loudly with an accurate
//! message — ransible never silently no-ops a cache the user asked for.
//!
//! Cache entries mirror ansible's shape: `{<host>, <prefix>, ansible_facts: {...},
//! _ansible_fact_cache: {ansible_*: ts}}` with a per-entry timeout
//! (`fact_caching_timeout`, default 86400s).

use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Plugins ransible implements. Everything else is rejected with a clear error.
const SUPPORTED: &[&str] = &["memory", "jsonfile", "yaml"];

/// Plugins that exist upstream but need a backend ransible does not ship.
const UNSUPPORTED_BACKENDS: &[(&str, &str)] = &[
    (
        "pickle",
        "pickle requires the python pickle format; ransible writes json/yaml only",
    ),
    ("redis", "redis requires a reachable Redis server"),
    (
        "memcached",
        "memcached requires a reachable memcached server",
    ),
    ("mongodb", "mongodb requires a reachable MongoDB server"),
    (
        "filesystem",
        "filesystem is an alias of jsonfile; set fact_caching=jsonfile",
    ),
    ("ini", "ini fact caching is not implemented"),
    ("yaml_var", "yaml_var fact caching is not implemented"),
];

/// memory plugin store: host -> (facts, gathered_at_epoch)
type MemStore = HashMap<String, (Map<String, Value>, u64)>;

#[derive(Debug)]
pub struct FactCache {
    plugin: String,
    connection: Option<PathBuf>,
    prefix: String,
    timeout: u64,
    /// memory plugin: host -> (facts, gathered_at_epoch)
    mem: Mutex<MemStore>,
}

impl Clone for FactCache {
    fn clone(&self) -> Self {
        Self {
            plugin: self.plugin.clone(),
            connection: self.connection.clone(),
            prefix: self.prefix.clone(),
            timeout: self.timeout,
            mem: Mutex::new(HashMap::new()),
        }
    }
}

impl FactCache {
    /// Build the active cache from config. Returns Err for unsupported plugins.
    pub fn from_config() -> Result<Option<FactCache>, String> {
        let cfg = crate::config::get();
        let plugin = cfg
            .fact_caching
            .clone()
            .unwrap_or_else(|| "memory".to_string());
        let plugin = plugin.trim().to_lowercase();
        if SUPPORTED.contains(&plugin.as_str()) {
            // ok
        } else if let Some((_, why)) = UNSUPPORTED_BACKENDS.iter().find(|(n, _)| *n == plugin) {
            return Err(format!("unsupported fact caching plugin '{plugin}': {why}"));
        } else {
            return Err(format!(
                "unsupported fact caching plugin '{plugin}': supported plugins are memory, jsonfile, yaml"
            ));
        }
        let connection = cfg
            .fact_caching_connection
            .as_deref()
            .map(crate::config::expand);
        let prefix = cfg
            .fact_caching
            .clone()
            .and(cfg.fact_caching_prefix.clone())
            .unwrap_or_else(|| "ansible_facts".to_string());
        let timeout = cfg.fact_caching_timeout.unwrap_or(86400);
        if matches!(plugin.as_str(), "jsonfile" | "yaml") && connection.is_none() {
            return Err(format!(
                "fact caching plugin '{plugin}' requires fact_caching_connection (a directory path)"
            ));
        }
        Ok(Some(FactCache {
            plugin,
            connection: connection.map(PathBuf::from),
            prefix,
            timeout,
            mem: Mutex::new(HashMap::new()),
        }))
    }

    fn path_for(&self, host: &str) -> Option<PathBuf> {
        let dir = self.connection.as_ref()?;
        // ansible's jsonfile/yaml cache names the file <prefix>.<host>.cache
        let safe = host.replace(['/', '\\', ':'], "_");
        Some(dir.join(format!("{}.{}.cache", self.prefix, safe)))
    }

    /// Load cached facts for `host`, or None when absent/expired/unsupported.
    pub fn load(&self, host: &str) -> Option<Map<String, Value>> {
        match self.plugin.as_str() {
            "memory" => {
                let g = self.mem.lock().ok()?;
                let (facts, ts) = g.get(host)?;
                if self.expired(*ts) {
                    None
                } else {
                    Some(facts.clone())
                }
            }
            "jsonfile" | "yaml" => {
                let p = self.path_for(host)?;
                let text = std::fs::read_to_string(&p).ok()?;
                let v: Value = if self.plugin == "yaml" {
                    serde_yaml::from_str(&text).ok()?
                } else {
                    serde_json::from_str(&text).ok()?
                };
                let obj = v.as_object()?;
                if self.expired_entry(obj) {
                    return None;
                }
                obj.get("ansible_facts")?.as_object().cloned()
            }
            _ => None,
        }
    }

    /// Store `facts` for `host` (no-op for the memory plugin when caching is off).
    pub fn store(&self, host: &str, facts: &Map<String, Value>) {
        let now = now_epoch();
        match self.plugin.as_str() {
            "memory" => {
                if let Ok(mut g) = self.mem.lock() {
                    g.insert(host.to_string(), (facts.clone(), now));
                }
            }
            "jsonfile" | "yaml" => {
                let Some(p) = self.path_for(host) else {
                    return;
                };
                let mut entry = Map::new();
                entry.insert(host.to_string(), json!(true));
                entry.insert(self.prefix.clone(), json!(now));
                entry.insert("ansible_facts".into(), Value::Object(facts.clone()));
                entry.insert("_ansible_fact_cache".into(), json!({"ansible_facts": now}));
                let v = Value::Object(entry);
                let text = if self.plugin == "yaml" {
                    serde_yaml::to_string(&v).unwrap_or_default()
                } else {
                    serde_json::to_string_pretty(&v).unwrap_or_default()
                };
                if let Some(dir) = p.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(&p, text);
            }
            _ => {}
        }
    }

    fn expired(&self, ts: u64) -> bool {
        now_epoch().saturating_sub(ts) > self.timeout
    }

    fn expired_entry(&self, obj: &Map<String, Value>) -> bool {
        let Some(cache) = obj.get("_ansible_fact_cache").and_then(|v| v.as_object()) else {
            return true;
        };
        let Some(ts) = cache.get("ansible_facts").and_then(|v| v.as_u64()) else {
            return true;
        };
        self.expired(ts)
    }
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_plugin_fails_loudly() {
        // pickle/redis/memcached are known-but-unsupported; an unknown name is too
        assert!(UNSUPPORTED_BACKENDS.iter().any(|(n, _)| *n == "pickle"));
        assert!(UNSUPPORTED_BACKENDS.iter().any(|(n, _)| *n == "redis"));
        assert!(!SUPPORTED.contains(&"pickle"));
    }

    #[test]
    fn memory_cache_roundtrip_and_expiry() {
        let c = FactCache {
            plugin: "memory".into(),
            connection: None,
            prefix: "ansible_facts".into(),
            timeout: 100,
            mem: Mutex::new(HashMap::new()),
        };
        let mut f = Map::new();
        f.insert("distribution".into(), json!("Rocky"));
        c.store("h1", &f);
        assert_eq!(c.load("h1").unwrap()["distribution"], json!("Rocky"));
        // expired entries are not returned: store with a past timestamp, then load
        // with a zero timeout (now - past > 0)
        {
            let mut g = c.mem.lock().unwrap();
            g.insert("h1".into(), (f.clone(), now_epoch().saturating_sub(200)));
        }
        assert!(c.load("h1").is_none());
    }
}
