//! Ansible lookup plugins (`lookup()` / `query()`), implemented natively.
use crate::template::Vars;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// Result of a lookup: a list of terms.
pub type Terms = Vec<Value>;

fn vstr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        o => o.to_string(),
    }
}

fn list_of(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.clone(),
        Value::Null => vec![],
        o => vec![o.clone()],
    }
}

fn flatten(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| flatten(x, out)),
        o => out.push(o.clone()),
    }
}

/// Directories a relative file may live in: role/playbook `files`, `templates`, `vars`, the dir itself.
fn search_dirs(vars: &Vars, subs: &[&str]) -> Vec<PathBuf> {
    let mut out = vec![];
    for k in ["role_path", "playbook_dir"] {
        if let Some(Value::String(b)) = vars.get(k) {
            for s in subs {
                out.push(Path::new(b).join(s));
            }
            out.push(PathBuf::from(b));
        }
    }
    out
}

pub fn find_file(vars: &Vars, name: &str, subs: &[&str]) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() || name.starts_with("~/") {
        let p = if let (Some(rest), Ok(h)) = (name.strip_prefix("~/"), std::env::var("HOME")) {
            Path::new(&h).join(rest)
        } else {
            p.to_path_buf()
        };
        return p.exists().then_some(p);
    }
    for d in search_dirs(vars, subs) {
        let c = d.join(name);
        if c.exists() {
            return Some(c);
        }
    }
    p.exists().then(|| p.to_path_buf())
}

pub struct Ctx<'a> {
    pub vars: &'a Vars,
    /// render a template string with the current variables (for the `template` lookup)
    pub render: &'a dyn Fn(&str) -> Result<String, String>,
    /// evaluate a Jinja expression to a native JSON value (for `dependent`/`merge_variables`)
    pub eval: &'a dyn Fn(&str, &Vars) -> Result<Value, String>,
}

pub fn run(kind: &str, args: &[Value], kw: &Map<String, Value>, cx: &Ctx) -> Result<Terms, String> {
    let kind = kind.rsplit('.').next().unwrap_or(kind);
    let first = || args.first().map(vstr).unwrap_or_default();
    let default = kw.get("default").cloned();
    match kind {
        "env" => Ok(args
            .iter()
            .map(|a| {
                Value::String(
                    std::env::var(vstr(a))
                        .unwrap_or_else(|_| default.as_ref().map(vstr).unwrap_or_default()),
                )
            })
            .collect()),
        "file" | "lines" | "template" | "fileglob" | "unvault" => {
            let mut out = vec![];
            for a in args {
                let name = vstr(a);
                if kind == "fileglob" {
                    let full = find_file(
                        cx.vars,
                        Path::new(&name)
                            .parent()
                            .and_then(|p| p.to_str())
                            .unwrap_or("."),
                        &["files"],
                    )
                    .unwrap_or_else(|| PathBuf::from("."));
                    let pat = Path::new(&name)
                        .file_name()
                        .map(|f| f.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let re = regex::Regex::new(&format!(
                        "^{}$",
                        regex::escape(&pat).replace("\\*", ".*").replace("\\?", ".")
                    ))
                    .map_err(|e| e.to_string())?;
                    let mut hits: Vec<String> = std::fs::read_dir(&full)
                        .map(|rd| {
                            rd.flatten()
                                .filter(|e| {
                                    e.path().is_file()
                                        && re.is_match(&e.file_name().to_string_lossy())
                                })
                                .map(|e| e.path().display().to_string())
                                .collect()
                        })
                        .unwrap_or_default();
                    hits.sort();
                    out.extend(hits.into_iter().map(Value::String));
                    continue;
                }
                let subs: &[&str] = if kind == "template" {
                    &["templates", "files"]
                } else {
                    &["files", "templates"]
                };
                let path = find_file(cx.vars, &name, subs)
                    .ok_or_else(|| format!("could not locate file in lookup: {name}"))?;
                let bytes = crate::vault::read_file(&path)
                    .map_err(|e| format!("lookup {kind} {}: {e}", path.display()))?;
                let text = String::from_utf8_lossy(&bytes).into_owned();
                match kind {
                    "lines" => out.extend(text.lines().map(|l| Value::String(l.to_string()))),
                    "template" => out.push(Value::String((cx.render)(&text)?)),
                    // unvault returns the decrypted content untouched
                    "unvault" => out.push(Value::String(text)),
                    _ => out.push(Value::String(
                        if kw.get("rstrip").and_then(|r| r.as_bool()).unwrap_or(true) {
                            text.trim_end_matches('\n').to_string()
                        } else {
                            text
                        },
                    )),
                }
            }
            Ok(out)
        }
        "pipe" => args
            .iter()
            .map(|a| {
                let o = std::process::Command::new("sh")
                    .arg("-c")
                    .arg(vstr(a))
                    .output()
                    .map_err(|e| e.to_string())?;
                Ok(Value::String(
                    String::from_utf8_lossy(&o.stdout).trim_end().to_string(),
                ))
            })
            .collect(),
        "vars" => args
            .iter()
            .map(|a| match cx.vars.get(&vstr(a)) {
                Some(v) => Ok(v.clone()),
                None => default
                    .clone()
                    .ok_or_else(|| format!("No variable found with this name: {}", vstr(a))),
            })
            .collect(),
        "varnames" => {
            let mut out = vec![];
            for a in args {
                let re = regex::Regex::new(&vstr(a)).map_err(|e| e.to_string())?;
                let mut names: Vec<&String> = cx.vars.keys().filter(|k| re.is_match(k)).collect();
                names.sort();
                out.extend(names.into_iter().map(|n| Value::String(n.clone())));
            }
            Ok(out)
        }
        "items" | "list" | "flattened" => {
            let mut out = vec![];
            for a in args {
                if kind == "items" || kind == "flattened" {
                    flatten(a, &mut out);
                } else {
                    out.extend(list_of(a));
                }
            }
            Ok(out)
        }
        "indexed_items" => Ok(args
            .iter()
            .flat_map(list_of)
            .enumerate()
            .map(|(i, x)| Value::Array(vec![Value::from(i), x]))
            .collect()),
        "random_choice" => Ok(args.iter().flat_map(list_of).take(1).collect()),
        "dict" => Ok(args
            .iter()
            .flat_map(|a| {
                a.as_object()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(k, v)| serde_json::json!({"key": k, "value": v}))
                    .collect::<Vec<_>>()
            })
            .collect()),
        "together" | "zip" => {
            let ls: Vec<Vec<Value>> = args.iter().map(list_of).collect();
            let n = ls.iter().map(|l| l.len()).min().unwrap_or(0);
            Ok((0..n)
                .map(|i| Value::Array(ls.iter().map(|l| l[i].clone()).collect()))
                .collect())
        }
        "nested" | "product" | "cartesian" => {
            let mut acc: Vec<Vec<Value>> = vec![vec![]];
            for a in args {
                let items = list_of(a);
                acc = acc
                    .into_iter()
                    .flat_map(|p| {
                        items
                            .iter()
                            .map(move |i| {
                                let mut q = p.clone();
                                q.push(i.clone());
                                q
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect();
            }
            Ok(acc.into_iter().map(Value::Array).collect())
        }
        "subelements" => {
            let items = args.first().map(list_of).unwrap_or_default();
            let key = args.get(1).map(vstr).unwrap_or_default();
            let mut out = vec![];
            for it in items {
                // the first element is the item without the sub-list key
                let mut base = it.clone();
                if let Value::Object(o) = &mut base {
                    o.shift_remove(&key);
                }
                for sub in list_of(it.get(&key).unwrap_or(&Value::Null)) {
                    out.push(Value::Array(vec![base.clone(), sub]));
                }
            }
            Ok(out)
        }
        "sequence" => {
            let mut out = vec![];
            for a in args {
                let mut start = 1i64;
                let mut end: Option<i64> = None;
                let mut count: Option<i64> = None;
                let mut stride = 1i64;
                let mut format = None;
                let spec: Vec<(String, String)> = match a {
                    Value::String(s) => s
                        .split_whitespace()
                        .filter_map(|kv| kv.split_once('='))
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                    Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), vstr(v))).collect(),
                    _ => vec![],
                };
                for (k, v) in spec {
                    match k.as_str() {
                        "start" => start = v.parse().map_err(|_| "bad start")?,
                        "end" => end = Some(v.parse().map_err(|_| "bad end")?),
                        "count" => count = Some(v.parse().map_err(|_| "bad count")?),
                        "stride" => stride = v.parse().map_err(|_| "bad stride")?,
                        "format" => format = Some(v),
                        _ => {}
                    }
                }
                let end = end
                    .or(count.map(|c| start + (c - 1) * stride.max(1)))
                    .ok_or("sequence needs end or count")?;
                let mut i = start;
                while i <= end && stride > 0 {
                    out.push(Value::String(match &format {
                        Some(f) => f
                            .replace("%02d", &format!("{i:02}"))
                            .replace("%03d", &format!("{i:03}"))
                            .replace("%d", &i.to_string()),
                        None => i.to_string(),
                    }));
                    i += stride;
                }
            }
            Ok(out)
        }
        "first_found" => {
            let arg = args.first().cloned().unwrap_or(Value::Null);
            let (files, paths, skip) = match &arg {
                Value::Object(o) => (
                    list_of(o.get("files").unwrap_or(&Value::Null)),
                    list_of(o.get("paths").unwrap_or(&Value::Null)),
                    o.get("skip").and_then(|s| s.as_bool()).unwrap_or(false),
                ),
                other => (
                    list_of(other),
                    vec![],
                    kw.get("skip").and_then(|s| s.as_bool()).unwrap_or(false),
                ),
            };
            let mut dirs: Vec<PathBuf> = vec![];
            for p in &paths {
                let p = vstr(p);
                if p.starts_with('/') {
                    dirs.push(PathBuf::from(p));
                } else {
                    dirs.extend(search_dirs(cx.vars, &[]).into_iter().map(|b| b.join(&p)));
                }
            }
            dirs.extend(search_dirs(
                cx.vars,
                &["vars", "tasks", "files", "templates", "defaults"],
            ));
            for f in &files {
                let f = vstr(f);
                if f.starts_with('/') && Path::new(&f).exists() {
                    return Ok(vec![Value::String(f)]);
                }
                if let Some(c) = dirs.iter().map(|d| d.join(&f)).find(|c| c.is_file()) {
                    return Ok(vec![Value::String(c.display().to_string())]);
                }
            }
            if skip {
                Ok(vec![])
            } else {
                Err("No file was found when using first_found".into())
            }
        }
        "ini" => {
            // lookup('ini', 'key section=sec file=path default=x')
            let spec = first();
            let mut parts = spec.split_whitespace();
            let key = parts.next().unwrap_or("").to_string();
            let (mut section, mut file) = (String::from("global"), String::from("ansible.ini"));
            let mut default = default.clone();
            for p in parts {
                if let Some((k, v)) = p.split_once('=') {
                    match k {
                        "section" => section = v.into(),
                        "file" => file = v.into(),
                        "default" => default = Some(Value::String(v.into())),
                        _ => {}
                    }
                }
            }
            for (k, v) in kw {
                match k.as_str() {
                    "section" => section = vstr(v),
                    "file" => file = vstr(v),
                    _ => {}
                }
            }
            let path = find_file(cx.vars, &file, &["files"])
                .ok_or_else(|| format!("ini file {file} not found"))?;
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            let mut sec = String::new();
            let has_section = text.lines().any(|l| {
                let l = l.trim();
                l.starts_with('[') && l.ends_with(']') && l[1..l.len() - 1] == *section
            });
            if !has_section {
                return Err(format!("No section '{section}' in '{file}'."));
            }
            for l in text.lines() {
                let l = l.trim();
                if l.starts_with('[') && l.ends_with(']') {
                    sec = l[1..l.len() - 1].to_string();
                } else if sec == section
                    && let Some((k, v)) = l.split_once('=')
                    && k.trim() == key
                {
                    return Ok(vec![Value::String(v.trim().to_string())]);
                }
            }
            // a missing key yields the default, or an empty string
            Ok(vec![
                default.unwrap_or_else(|| Value::String(String::new())),
            ])
        }
        "csvfile" | "csv" => {
            // lookup('csvfile', 'key file=x.csv delimiter=, col=1 default=d')
            let spec = first();
            let mut parts = spec.split_whitespace();
            let key = parts.next().unwrap_or("").to_string();
            let (mut file, mut col, mut delim) = (String::from("ansible.csv"), 1usize, '\t');
            let mut dflt = default.clone();
            let mut set = |k: &str, v: &str| match k {
                "file" => file = v.into(),
                "col" => col = v.parse().unwrap_or(1),
                "delimiter" => {
                    delim = if v == "TAB" {
                        '\t'
                    } else {
                        v.chars().next().unwrap_or('\t')
                    }
                }
                "default" => dflt = Some(Value::String(v.into())),
                _ => {}
            };
            for p in parts {
                if let Some((k, v)) = p.split_once('=') {
                    set(k, v);
                }
            }
            for (k, v) in kw {
                set(k, &vstr(v));
            }
            let path = find_file(cx.vars, &file, &["files"])
                .ok_or_else(|| format!("the file {file} was not found"))?;
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            for l in text.lines() {
                let f: Vec<&str> = l.split(delim).collect();
                if f.first() == Some(&key.as_str()) {
                    return Ok(vec![Value::String(f.get(col).unwrap_or(&"").to_string())]);
                }
            }
            Ok(dflt.map(|d| vec![d]).unwrap_or_default())
        }
        "url" => {
            let split = kw
                .get("split_lines")
                .map(|v| v.as_bool().unwrap_or(true))
                .unwrap_or(true);
            let mut out = vec![];
            for u in args.iter().map(vstr) {
                let o = std::process::Command::new("curl")
                    .args(["-sSfL", &u])
                    .output()
                    .map_err(|e| e.to_string())?;
                if !o.status.success() {
                    return Err(format!(
                        "Failed lookup url for {u} : {}",
                        String::from_utf8_lossy(&o.stderr).trim()
                    ));
                }
                let body = String::from_utf8_lossy(&o.stdout).into_owned();
                if split {
                    out.extend(body.lines().map(|l| Value::String(l.to_string())));
                } else {
                    out.push(Value::String(body));
                }
            }
            Ok(out)
        }
        "config" => {
            // a few well-known settings with Ansible's defaults
            let k = first();
            let cfg = crate::config::get();
            let v = match k.as_str() {
                "DEFAULT_FORKS" => Value::from(cfg.forks.unwrap_or(5)),
                "DEFAULT_REMOTE_USER" => cfg
                    .remote_user
                    .clone()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
                "DEFAULT_TIMEOUT" => Value::from(cfg.timeout.unwrap_or(10)),
                "HOST_KEY_CHECKING" => Value::Bool(cfg.host_key_checking.unwrap_or(true)),
                "DEFAULT_BECOME_USER" => {
                    Value::from(cfg.become_user.clone().unwrap_or_else(|| "root".into()))
                }
                "DEFAULT_BECOME_METHOD" => {
                    Value::from(cfg.become_method.clone().unwrap_or_else(|| "sudo".into()))
                }
                "DEFAULT_ROLES_PATH" => cfg
                    .roles_path
                    .clone()
                    .map(Value::from)
                    .unwrap_or(Value::Null),
                "DEFAULT_HOST_LIST" => cfg
                    .inventory
                    .clone()
                    .map(|i| Value::Array(vec![i.into()]))
                    .unwrap_or(Value::Null),
                "DEFAULT_GATHERING" => Value::from("implicit"),
                "DEFAULT_STRATEGY" => Value::from("linear"),
                "DEFAULT_LOAD_CALLBACK_PLUGINS" => Value::Bool(false),
                other => {
                    return default
                        .map(|d| vec![d])
                        .ok_or_else(|| format!("Unable to find setting {other}"));
                }
            };
            Ok(vec![v])
        }
        "inventory_hostnames" => {
            let pat = first();
            let groups = cx.vars.get("groups").and_then(|g| g.as_object());
            let mut out: Vec<String> = vec![];
            for part in pat.split([':', ',']) {
                let part = part.trim();
                if part.is_empty() {
                    continue;
                }
                if let Some(g) = groups.and_then(|g| g.get(part)).and_then(|v| v.as_array()) {
                    out.extend(g.iter().filter_map(|x| x.as_str().map(String::from)));
                } else if part == "all" {
                    if let Some(a) = groups.and_then(|g| g.get("all")).and_then(|v| v.as_array()) {
                        out.extend(a.iter().filter_map(|x| x.as_str().map(String::from)));
                    }
                } else {
                    out.push(part.to_string());
                }
            }
            out.dedup();
            Ok(out.into_iter().map(Value::String).collect())
        }
        "random_pet" => {
            use rand::RngExt;
            if let Some(t) = args.first() {
                let _ = t;
                return Err("The lookup plugin does not accept positional arguments".into());
            }
            for k in kw.keys() {
                if !matches!(k.as_str(), "words" | "length" | "prefix" | "separator") {
                    return Err(format!("Unsupported parameters for random_pet: {k}"));
                }
            }
            let int_opt = |k: &str, d: i64| -> Result<i64, String> {
                match kw.get(k) {
                    None | Some(Value::Null) => Ok(d),
                    Some(v) => v
                        .as_i64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                        .ok_or_else(|| format!("random_pet: {k} must be an integer")),
                }
            };
            let words_n = int_opt("words", 2)?;
            let mut letters = int_opt("length", 6)?;
            if letters < 3 {
                letters = 3;
            }
            let letters = letters.max(0) as usize;
            let separator = kw
                .get("separator")
                .and_then(|v| v.as_str())
                .unwrap_or("-")
                .to_string();
            let prefix = kw
                .get("prefix")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let filter = |list: &[&str]| -> Vec<String> {
                list.iter()
                    .filter(|w| w.chars().count() <= letters)
                    .map(|w| (*w).to_string())
                    .collect()
            };
            let adjs = filter(crate::petname_words::ADJECTIVES);
            let advs = filter(crate::petname_words::ADVERBS);
            let names = filter(crate::petname_words::NAMES);
            let mut r = rand::rng();
            let mut pick = |list: &[String]| -> Result<String, String> {
                if list.is_empty() {
                    return Err("random_pet: no word fits the requested length".into());
                }
                Ok(list[r.random_range(0..list.len())].clone())
            };
            let mut parts: Vec<String> = vec![];
            if words_n == 1 {
                parts.push(pick(&names)?);
            } else if words_n == 2 {
                parts.push(pick(&adjs)?);
                parts.push(pick(&names)?);
            } else {
                if words_n > 2 {
                    for _ in 0..(words_n - 2) {
                        parts.push(pick(&advs)?);
                    }
                }
                parts.push(pick(&adjs)?);
                parts.push(pick(&names)?);
            }
            let mut value = parts.join(&separator);
            if !prefix.is_empty() {
                value = format!("{prefix}{separator}{value}");
            }
            Ok(vec![Value::String(value)])
        }
        "random_string" => {
            use rand::RngExt;
            let n = kw.get("length").and_then(|v| v.as_u64()).unwrap_or(8) as usize;
            let b = |k: &str, d: bool| kw.get(k).and_then(|v| v.as_bool()).unwrap_or(d);
            let mut set = String::new();
            if b("upper", true) {
                set += "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
            }
            if b("lower", true) {
                set += "abcdefghijklmnopqrstuvwxyz";
            }
            if b("numbers", true) {
                set += "0123456789";
            }
            if b("special", true) {
                set += "@#+_-<>!$%&*=?";
            }
            if let Some(Value::String(o)) = kw.get("override_all") {
                set = o.clone();
            }
            if let Some(Value::String(o)) = kw.get("override_special") {
                set = set.replace("@#+_-<>!$%&*=?", "") + o;
            }
            let chars: Vec<char> = set.chars().collect();
            if chars.is_empty() {
                return Err("random_string: empty character set".into());
            }
            let mut r = rand::rng();
            Ok(vec![Value::String(
                (0..n)
                    .map(|_| chars[r.random_range(0..chars.len())])
                    .collect(),
            )])
        }
        "password" => {
            // lookup('password', '/path length=20 chars=ascii_letters,digits'): persisted in the file
            use rand::RngExt;
            let spec = first();
            let mut parts = spec.split_whitespace();
            let path = parts.next().unwrap_or("").to_string();
            let (mut length, mut chars) = (20usize, "ascii_letters,digits,punctuation".to_string());
            let mut seed_chars: Option<String> = None;
            for p in parts {
                if let Some((k, v)) = p.split_once('=') {
                    match k {
                        "length" => length = v.parse().unwrap_or(20),
                        "chars" => chars = v.to_string(),
                        _ => {}
                    }
                }
            }
            for (k, v) in kw {
                match k.as_str() {
                    "length" => length = v.as_u64().unwrap_or(20) as usize,
                    "chars" => {
                        chars = match v {
                            Value::Array(a) => a.iter().map(vstr).collect::<Vec<_>>().join(","),
                            o => vstr(o),
                        }
                    }
                    _ => {}
                }
            }
            let _ = &mut seed_chars;
            let p = Path::new(&path);
            if path != "/dev/null"
                && let Ok(t) = std::fs::read_to_string(p)
            {
                // parity: real ansible registers the loaded password as a secret
                let pw = t
                    .trim_end_matches('\n')
                    .split(" salt=")
                    .next()
                    .unwrap_or("")
                    .to_string();
                crate::secrets::register_secret(&pw);
                return Ok(vec![Value::String(pw)]);
            }
            let mut set = String::new();
            for c in chars.split(',') {
                set += match c {
                    "ascii_letters" => "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ",
                    "ascii_lowercase" => "abcdefghijklmnopqrstuvwxyz",
                    "ascii_uppercase" => "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
                    "digits" => "0123456789",
                    "hexdigits" => "0123456789abcdefABCDEF",
                    "punctuation" => "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~",
                    "letters" => "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ",
                    other => other,
                };
            }
            let cs: Vec<char> = set.chars().collect();
            if cs.is_empty() {
                return Err("password: empty character set".into());
            }
            let mut r = rand::rng();
            let pw: String = (0..length)
                .map(|_| cs[r.random_range(0..cs.len())])
                .collect();
            if path != "/dev/null" {
                if let Some(d) = p.parent() {
                    let _ = std::fs::create_dir_all(d);
                }
                std::fs::write(p, format!("{pw}\n"))
                    .map_err(|e| format!("password: cannot write {path}: {e}"))?;
            }
            // parity: real ansible registers the generated password as a secret
            crate::secrets::register_secret(&pw);
            Ok(vec![Value::String(pw)])
        }
        "filetree" => filetree_lookup(args, kw, cx),
        "dependent" => dependent_lookup(args, cx),
        "merge_variables" => merge_variables_lookup(args, kw, cx),
        "dig" => crate::dig::lookup(args, kw),
        "passwordstore" => crate::passwordstore::lookup(args, kw),
        "keyring" => crate::keyring::lookup(args, kw),
        other => Err(format!("unsupported lookup plugin '{other}'")),
    }
}

/// Recursively template a value with the current variable context.
fn template_value(v: &Value, cx: &Ctx, vars: &Vars) -> Result<Value, String> {
    match v {
        Value::String(s) => {
            if !s.contains("{{") && !s.contains("{%") && !s.contains("{#") {
                return Ok(v.clone());
            }
            let t = s.trim();
            if t.starts_with("{{") && t.ends_with("}}") && t[2..t.len() - 2].find("}}").is_none() {
                let expr = &t[2..t.len() - 2];
                (cx.eval)(expr, vars)
            } else {
                (cx.render)(s).map(Value::String)
            }
        }
        Value::Array(a) => a
            .iter()
            .map(|x| template_value(x, cx, vars))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, val) in m {
                out.insert(k.clone(), template_value(val, cx, vars)?);
            }
            Ok(Value::Object(out))
        }
        o => Ok(o.clone()),
    }
}

fn py_type(v: &Value) -> &'static str {
    match v {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_i64() || n.is_u64() => "int",
        Value::Number(_) => "float",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

/// `community.general.dependent`: compose a list of nested elements where later
/// expressions see `item` containing earlier chosen elements.
fn dependent_lookup(args: &[Value], cx: &Ctx) -> Result<Terms, String> {
    enum Spec {
        Expr(String),
        Raw(Value),
    }
    let mut specs: Vec<(String, Spec)> = vec![];
    let mut seen = std::collections::HashSet::new();
    for (index, term) in args.iter().enumerate() {
        let Some(obj) = term.as_object() else {
            return Err(format!(
                "Parameter {index} must be a dictionary, got {}",
                py_type(term)
            ));
        };
        if obj.len() != 1 {
            return Err(format!(
                "Parameter {index} must be a one-element dictionary, got {} elements",
                obj.len()
            ));
        }
        let (k, v) = obj.iter().next().unwrap();
        if !seen.insert(k.clone()) {
            return Err(format!("The variable {k:?} appears more than once"));
        }
        match v {
            Value::String(s) => specs.push((k.clone(), Spec::Expr(s.clone()))),
            Value::Array(_) | Value::Object(_) => specs.push((k.clone(), Spec::Raw(v.clone()))),
            other => {
                return Err(format!(
                    "Parameter {k:?} (index {index}) must have a value of type string, dictionary or list, got type {}",
                    py_type(other)
                ));
            }
        }
    }
    fn process(
        specs: &[(String, Spec)],
        index: usize,
        current: &mut Map<String, Value>,
        cx: &Ctx,
        out: &mut Vec<Value>,
    ) -> Result<(), String> {
        if index == specs.len() {
            out.push(Value::Object(current.clone()));
            return Ok(());
        }
        let (key, spec) = &specs[index];
        let values = match spec {
            Spec::Expr(expr) => {
                let mut vars = cx.vars.clone();
                vars.insert("item".into(), Value::Object(current.clone()));
                match (cx.eval)(expr, &vars) {
                    Ok(v) => v,
                    Err(e) => {
                        return Err(format!(
                            "Caught \"{e}\" while evaluating {key:?} with item == {}",
                            crate::pyfmt::py_repr(&Value::Object(current.clone()))
                        ));
                    }
                }
            }
            Spec::Raw(v) => v.clone(),
        };
        match values {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                for k in keys {
                    let val = map[k].clone();
                    current.insert(key.clone(), serde_json::json!({"key": k, "value": val}));
                    process(specs, index + 1, current, cx, out)?;
                    current.remove(key);
                }
            }
            Value::Array(list) => {
                for elt in list {
                    current.insert(key.clone(), elt);
                    process(specs, index + 1, current, cx, out)?;
                    current.remove(key);
                }
            }
            other => {
                return Err(format!(
                    "Did not obtain dictionary or list while evaluating {key:?} with item == {}, but {}",
                    crate::pyfmt::py_repr(&Value::Object(current.clone())),
                    py_type(&other)
                ));
            }
        }
        Ok(())
    }
    let mut out = vec![];
    let mut current = Map::new();
    process(&specs, 0, &mut current, cx, &mut out)?;
    Ok(out)
}

#[derive(Clone, Copy, PartialEq)]
enum MergeStrategy {
    Replace,
    Keep,
    Append,
    Prepend,
    MergeIndex,
}

struct MergeVars {
    dict_merge: String,
    list_merge: MergeStrategy,
    type_conflict: MergeStrategy,
    default_merge: MergeStrategy,
    override_behavior: String,
    transformations: Vec<(String, String)>,
}

impl MergeVars {
    fn transform(&self, value: Value) -> Value {
        let mut value = value;
        for (name, keep) in &self.transformations {
            if let Value::Array(list) = value {
                value = match name.as_str() {
                    "flatten" => {
                        fn fl(v: &Value, out: &mut Vec<Value>) {
                            if let Value::Array(a) = v {
                                for x in a {
                                    fl(x, out);
                                }
                            } else {
                                out.push(v.clone());
                            }
                        }
                        let mut out = vec![];
                        fl(&Value::Array(list), &mut out);
                        Value::Array(out)
                    }
                    "dedup" => {
                        let mut out: Vec<Value> = vec![];
                        if keep == "last" {
                            for item in list.into_iter().rev() {
                                if !out.contains(&item) {
                                    out.push(item);
                                }
                            }
                            out.reverse();
                        } else {
                            for item in list {
                                if !out.contains(&item) {
                                    out.push(item);
                                }
                            }
                        }
                        Value::Array(out)
                    }
                    _ => Value::Array(list),
                };
            }
        }
        value
    }

    fn before_override(&self, path: &[String], old: &Value, new: &Value) -> Result<(), String> {
        let py_same_type = |a: &Value, b: &Value| -> bool {
            matches!(
                (a, b),
                (Value::Array(_), Value::Array(_))
                    | (Value::Object(_), Value::Object(_))
                    | (Value::String(_), Value::String(_))
                    | (Value::Bool(_), Value::Bool(_))
                    | (Value::Null, Value::Null)
            ) || (a.is_number() && b.is_number())
        };
        let trigger =
            !py_same_type(old, new) || (!new.is_object() && !new.is_array() && old != new);
        if trigger {
            let py_str = |v: &Value| -> String {
                match v {
                    Value::String(s) => s.clone(),
                    Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
                    Value::Null => "None".into(),
                    Value::Number(n) => n.to_string(),
                    o => crate::pyfmt::py_repr(o),
                }
            };
            let msg = format!(
                "The key '{}' with value '{}' will be overwritten with value '{}' from '{}'",
                path.last().cloned().unwrap_or_default(),
                py_str(old),
                py_str(new),
                path.join(".")
            );
            match self.override_behavior.as_str() {
                "error" => return Err(msg),
                "warn" => eprintln!("[WARNING]: {msg}"),
                _ => {}
            }
        }
        Ok(())
    }

    fn merge(
        &mut self,
        left: Value,
        right: Value,
        path: &mut Vec<String>,
        root: bool,
    ) -> Result<Value, String> {
        let mut merged = match (&left, &right) {
            (Value::Object(l), Value::Object(r)) => {
                let deep = self.dict_merge == "deep" || (self.dict_merge == "shallow" && root);
                if self.dict_merge == "shallow" && root || deep {
                    let mut out = l.clone();
                    for (k, rv) in r {
                        if let Some(old) = out.get(k).cloned() {
                            path.push(k.clone());
                            let nm = self.merge(old.clone(), rv.clone(), path, false)?;
                            self.before_override(path, &old, &nm)?;
                            path.pop();
                            out.insert(k.clone(), nm);
                        } else {
                            out.insert(k.clone(), rv.clone());
                        }
                    }
                    Value::Object(out)
                } else if self.dict_merge == "keep" {
                    left.clone()
                } else {
                    right.clone()
                }
            }
            (Value::Array(l), Value::Array(r)) => match self.list_merge {
                MergeStrategy::Replace => right.clone(),
                MergeStrategy::Keep => left.clone(),
                MergeStrategy::Append => {
                    let mut out = l.clone();
                    out.extend(r.iter().cloned());
                    Value::Array(out)
                }
                MergeStrategy::Prepend => {
                    let mut out = r.clone();
                    out.extend(l.iter().cloned());
                    Value::Array(out)
                }
                MergeStrategy::MergeIndex => {
                    let mut out = l.clone();
                    for (i, rv) in r.iter().enumerate() {
                        if i >= out.len() {
                            out.extend(r[i..].iter().cloned());
                            break;
                        }
                        path.push(i.to_string());
                        let old = out[i].clone();
                        let nm = self.merge(old.clone(), rv.clone(), path, false)?;
                        self.before_override(path, &old, &nm)?;
                        path.pop();
                        out[i] = nm;
                    }
                    Value::Array(out)
                }
            },
            (l, r) if (l.is_object() && r.is_object()) || (l.is_array() && r.is_array()) => {
                right.clone()
            }
            (l, r) => {
                let same_type = match (l, r) {
                    (Value::String(_), Value::String(_))
                    | (Value::Bool(_), Value::Bool(_))
                    | (Value::Null, Value::Null) => true,
                    (a, b) => a.is_number() && b.is_number(),
                };
                if same_type {
                    match self.default_merge {
                        MergeStrategy::Keep => left.clone(),
                        _ => right.clone(),
                    }
                } else {
                    match self.type_conflict {
                        MergeStrategy::Keep => left.clone(),
                        _ => right.clone(),
                    }
                }
            }
        };
        merged = self.transform(merged);
        Ok(merged)
    }
}

/// `community.general.merge_variables`: merge variables whose names match a pattern.
fn merge_variables_lookup(
    args: &[Value],
    kw: &Map<String, Value>,
    cx: &Ctx,
) -> Result<Terms, String> {
    let opt_str = |name: &str, env: &str, default: &str| -> String {
        kw.get(name)
            .filter(|v| !v.is_null())
            .map(vstr)
            .or_else(|| std::env::var(env).ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| default.into())
    };
    let pattern_type = opt_str(
        "pattern_type",
        "ANSIBLE_MERGE_VARIABLES_PATTERN_TYPE",
        "regex",
    );
    let override_behavior = opt_str("override", "ANSIBLE_MERGE_VARIABLES_OVERRIDE", "error");
    if !matches!(pattern_type.as_str(), "prefix" | "suffix" | "regex") {
        return Err(format!(
            "value of pattern_type must be one of: prefix, suffix, regex, got: {pattern_type}"
        ));
    }
    if !matches!(override_behavior.as_str(), "error" | "warn" | "ignore") {
        return Err(format!(
            "value of override must be one of: error, warn, ignore, got: {override_behavior}"
        ));
    }
    let dict_merge = opt_str("dict_merge", "", "deep");
    let list_merge_name = opt_str("list_merge", "", "append");
    let list_merge = match list_merge_name.as_str() {
        "append" => MergeStrategy::Append,
        "prepend" => MergeStrategy::Prepend,
        "merge" => MergeStrategy::MergeIndex,
        "replace" => MergeStrategy::Replace,
        "keep" => MergeStrategy::Keep,
        _ => return Err(format!("Unknown merge strategy '{list_merge_name}'")),
    };
    let parse_keep_replace = |name: &str, v: &str| -> Result<MergeStrategy, String> {
        match v {
            "replace" => Ok(MergeStrategy::Replace),
            "keep" => Ok(MergeStrategy::Keep),
            _ => Err(format!(
                "value of {name} must be one of: keep, replace, got: {v}"
            )),
        }
    };
    let type_conflict = parse_keep_replace(
        "type_conflict_merge",
        &opt_str("type_conflict_merge", "", "replace"),
    )?;
    let default_merge =
        parse_keep_replace("default_merge", &opt_str("default_merge", "", "replace"))?;
    let mut transformations: Vec<(String, String)> = vec![];
    if let Some(Value::Array(items)) = kw.get("list_transformations") {
        for item in items {
            match item {
                Value::String(s) => {
                    if !matches!(s.as_str(), "dedup" | "flatten") {
                        return Err(format!("Unknown transformation '{s}'"));
                    }
                    transformations.push((s.clone(), "first".into()));
                }
                Value::Object(o) => {
                    let name = o.get("name").map(vstr).unwrap_or_default();
                    if !matches!(name.as_str(), "dedup" | "flatten") {
                        return Err(format!("Unknown transformation '{name}'"));
                    }
                    let keep = o
                        .get("options")
                        .and_then(|v| v.get("keep"))
                        .map(vstr)
                        .unwrap_or_else(|| "first".into());
                    if !matches!(keep.as_str(), "first" | "last") {
                        return Err(format!(
                            "Unsupported 'keep' value for deduplication transformation. Given was '{keep}', but must be either 'first' or 'last'"
                        ));
                    }
                    transformations.push((name, keep));
                }
                other => {
                    return Err(format!(
                        "Transformations must be specified through values of type 'str' or 'dict', but a value of type '{}' was given",
                        py_type(other)
                    ));
                }
            }
        }
    }
    let initial_value = kw.get("initial_value").cloned();
    let groups = kw.get("groups").and_then(|v| match v {
        Value::Array(a) => Some(a.iter().map(vstr).collect::<Vec<_>>()),
        Value::String(s) => Some(s.split(',').map(|x| x.trim().to_string()).collect()),
        Value::Null => None,
        o => Some(vec![vstr(o)]),
    });
    let mut merger = MergeVars {
        dict_merge: dict_merge.clone(),
        list_merge,
        type_conflict,
        default_merge,
        override_behavior: override_behavior.clone(),
        transformations,
    };
    let merge_one = |pattern: &str,
                     initial: Option<Value>,
                     vars: &Vars,
                     merger: &mut MergeVars|
     -> Result<Value, String> {
        let re = if pattern_type == "regex" {
            Some(regex::Regex::new(pattern).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let matches = |key: &str| match pattern_type.as_str() {
            "prefix" => key.starts_with(pattern),
            "suffix" => key.ends_with(pattern),
            _ => re.as_ref().is_some_and(|r| r.is_match(key)),
        };
        let mut names: Vec<&String> = vars.keys().filter(|k| matches(k)).collect();
        names.sort();
        let mut result = initial;
        let mut prev_type: Option<&'static str> = result.as_ref().map(|v| py_type(v));
        for name in names {
            let val = template_value(&vars[name], cx, vars)?;
            let vt = py_type(&val);
            if !matches!(val, Value::Array(_) | Value::Object(_)) {
                return Err(format!(
                    "Not supported type detected, variable must be a list or a dict: '{}'",
                    vstr(&val)
                ));
            }
            if let Some(pt) = prev_type {
                if pt != vt {
                    return Err("Unable to merge, not all variables are of the same type".into());
                }
            } else {
                prev_type = Some(vt);
            }
            if result.is_none() {
                result = Some(val);
                continue;
            }
            let mut path = vec![name.clone()];
            result = Some(merger.merge(result.unwrap(), val, &mut path, true)?);
        }
        Ok(result.unwrap_or(Value::Null))
    };
    let mut ret = vec![];
    for term in args {
        if !term.is_string() {
            return Err(format!(
                "Non-string type '<class '{}'>' passed, only 'str' types are allowed!",
                py_type(term)
            ));
        }
        let pattern = vstr(term);
        if let Some(gs) = &groups {
            let hostvars = cx
                .vars
                .get("hostvars")
                .and_then(|v| v.as_object())
                .ok_or_else(|| {
                    "merge_variables: hostvars not available for groups merge".to_string()
                })?;
            let mut result = initial_value.clone();
            for (host, hv) in hostvars {
                let in_group = gs.iter().any(|g| g == "all")
                    || hv
                        .get("group_names")
                        .and_then(|v| v.as_array())
                        .is_some_and(|a| {
                            gs.iter()
                                .any(|g| a.iter().any(|x| x.as_str() == Some(g.as_str())))
                        });
                if !in_group {
                    continue;
                }
                let mut hmap = hv.as_object().cloned().unwrap_or_default();
                hmap.insert("hostvars".into(), Value::Object(hostvars.clone()));
                let _ = host;
                result = Some(merge_one(
                    &pattern,
                    result,
                    &hmap.into_iter().collect(),
                    &mut merger,
                )?);
            }
            ret.push(result.unwrap_or(Value::Null));
        } else {
            ret.push(merge_one(
                &pattern,
                initial_value.clone(),
                cx.vars,
                &mut merger,
            )?);
        }
    }
    Ok(ret)
}

/// `community.general.filetree`: recursively list files/directories under each term path,
/// with an item dict per entry (root, path, state, src for files/links, mode, owner, ...).
fn filetree_lookup(args: &[Value], kw: &Map<String, Value>, cx: &Ctx) -> Result<Terms, String> {
    let exclude = match kw.get("exclude").map(vstr) {
        Some(pat) if !pat.is_empty() => Some(
            regex::Regex::new(&pat)
                .map_err(|e| format!("Invalid exclude regular expression {pat:?}: {e}"))?,
        ),
        _ => None,
    };
    struct Ctx2 {
        exclude: Option<regex::Regex>,
        owner_cache: std::collections::HashMap<u32, Value>,
        group_cache: std::collections::HashMap<u32, Value>,
        ret: Vec<Value>,
    }
    fn id_name(cmd: &str, id: u32) -> Option<String> {
        let out = std::process::Command::new("id")
            .arg(cmd)
            .arg(id.to_string())
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
    fn owner_of(st: &mut Ctx2, id: u32) -> Value {
        if let Some(v) = st.owner_cache.get(&id) {
            return v.clone();
        }
        let v = id_name("-nu", id)
            .map(Value::String)
            .unwrap_or_else(|| Value::from(id));
        st.owner_cache.insert(id, v.clone());
        v
    }
    fn group_of(st: &mut Ctx2, id: u32) -> Value {
        if let Some(v) = st.group_cache.get(&id) {
            return v.clone();
        }
        let v = id_name("-ng", id)
            .map(Value::String)
            .unwrap_or_else(|| Value::from(id));
        st.group_cache.insert(id, v.clone());
        v
    }
    fn props(st: &mut Ctx2, root: &Path, relpath: &str) -> Option<Value> {
        let abspath = root.join(relpath);
        let meta = std::fs::symlink_metadata(&abspath).ok()?;
        let ft = meta.file_type();
        let mut m = Map::new();
        m.insert(
            "root".into(),
            Value::String(root.to_string_lossy().into_owned()),
        );
        m.insert("path".into(), Value::String(relpath.to_string()));
        if ft.is_symlink() {
            m.insert("state".into(), Value::String("link".into()));
            let target = std::fs::read_link(&abspath).ok()?;
            m.insert(
                "src".into(),
                Value::String(target.to_string_lossy().into_owned()),
            );
        } else if ft.is_dir() {
            m.insert("state".into(), Value::String("directory".into()));
        } else if ft.is_file() {
            m.insert("state".into(), Value::String("file".into()));
            m.insert(
                "src".into(),
                Value::String(abspath.to_string_lossy().into_owned()),
            );
        } else {
            return None;
        }
        #[cfg(unix)]
        let (uid, gid, mode, size, mtime, ctime) = {
            use std::os::unix::fs::MetadataExt;
            (
                meta.uid(),
                meta.gid(),
                meta.mode() & 0o7777,
                meta.size(),
                meta.mtime() as f64 + meta.mtime_nsec() as f64 / 1e9,
                meta.ctime() as f64 + meta.ctime_nsec() as f64 / 1e9,
            )
        };
        #[cfg(not(unix))]
        let (uid, gid, mode, size, mtime, ctime) = (0u32, 0u32, 0o644u32, meta.len(), 0f64, 0f64);
        m.insert("uid".into(), Value::from(uid));
        m.insert("gid".into(), Value::from(gid));
        m.insert("owner".into(), owner_of(st, uid));
        m.insert("group".into(), group_of(st, gid));
        m.insert("mode".into(), Value::String(format!("0{mode:03o}")));
        m.insert("size".into(), Value::from(size));
        m.insert("mtime".into(), Value::from(mtime));
        m.insert("ctime".into(), Value::from(ctime));
        Some(Value::Object(m))
    }
    fn walk(st: &mut Ctx2, base: &Path, cur: &Path) {
        let Ok(rd) = std::fs::read_dir(cur) else {
            return;
        };
        let mut dirs: Vec<(String, bool)> = vec![];
        let mut files: Vec<String> = vec![];
        // readdir order (matching Python's os.walk / os.scandir)
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().into_owned();
            if let Some(re) = &st.exclude
                && re.find(&name).map(|m| m.start() == 0).unwrap_or(false)
            {
                continue;
            }
            let Ok(ft) = ent.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                // follow to classify (os.walk lists symlinked dirs in dirs but does not descend)
                if ent.metadata().map(|m| m.is_dir()).unwrap_or(false) {
                    dirs.push((name, true));
                } else {
                    files.push(name);
                }
            } else if ft.is_dir() {
                dirs.push((name, false));
            } else {
                files.push(name);
            }
        }
        for (name, _) in &dirs {
            let rel = cur.join(name);
            let relpath = rel
                .strip_prefix(base)
                .map(|p| p.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"))
                .unwrap_or_else(|_| name.clone());
            if !st
                .ret
                .iter()
                .any(|e| e.get("path") == Some(&Value::String(relpath.clone())))
                && let Some(p) = props(st, base, &relpath)
            {
                st.ret.push(p);
            }
        }
        for name in &files {
            let rel = cur.join(name);
            let relpath = rel
                .strip_prefix(base)
                .map(|p| p.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"))
                .unwrap_or_else(|_| name.clone());
            if !st
                .ret
                .iter()
                .any(|e| e.get("path") == Some(&Value::String(relpath.clone())))
                && let Some(p) = props(st, base, &relpath)
            {
                st.ret.push(p);
            }
        }
        for (name, is_link) in &dirs {
            if *is_link {
                continue;
            }
            walk(st, base, &cur.join(name));
        }
    }
    let mut st = Ctx2 {
        exclude,
        owner_cache: Default::default(),
        group_cache: Default::default(),
        ret: vec![],
    };
    for term in args {
        if matches!(term, Value::Array(_) | Value::Object(_) | Value::Null) {
            return Err(format!(
                "Lookup plugin filetree expects string terms, got {}",
                term
            ));
        }
        let raw = vstr(term);
        let trimmed = raw.trim_end_matches('/');
        let root: PathBuf = if Path::new(trimmed).is_absolute() || trimmed.starts_with("~/") {
            match (trimmed.strip_prefix("~/"), std::env::var("HOME")) {
                (Some(rest), Ok(h)) => Path::new(&h).join(rest),
                _ => PathBuf::from(trimmed),
            }
        } else {
            let mut found = None;
            for base in search_dirs(cx.vars, &["files"]) {
                let c = base.join(trimmed);
                if c.exists() {
                    found = Some(c);
                    break;
                }
            }
            found.unwrap_or_else(|| PathBuf::from(trimmed))
        };
        walk(&mut st, &root, &root);
    }
    Ok(st.ret)
}

/// `lookup()` semantics: list of terms; strings are comma-joined unless `wantlist`, otherwise a list.
pub fn lookup_value(terms: Terms, wantlist: bool) -> Value {
    if wantlist || terms.is_empty() {
        return Value::Array(terms);
    }
    if terms.len() == 1 {
        return terms.into_iter().next().unwrap();
    }
    if terms.iter().all(|t| t.is_string()) {
        return Value::String(terms.iter().map(vstr).collect::<Vec<_>>().join(","));
    }
    Value::Array(terms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn eval_null(_: &str, _: &Vars) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn cx<'a>(vars: &'a Vars, r: &'a dyn Fn(&str) -> Result<String, String>) -> Ctx<'a> {
        Ctx {
            vars,
            render: r,
            eval: &eval_null,
        }
    }

    #[test]
    fn list_lookups() {
        let vars = Vars::new();
        let r = |s: &str| Ok(s.to_string());
        let c = cx(&vars, &r);
        let none = Map::new();
        assert_eq!(
            run("items", &[json!([1, [2, 3]]), json!(4)], &none, &c).unwrap(),
            vec![json!(1), json!(2), json!(3), json!(4)]
        );
        assert_eq!(
            run("sequence", &[json!("start=2 end=8 stride=3")], &none, &c).unwrap(),
            vec![json!("2"), json!("5"), json!("8")]
        );
        assert_eq!(
            run(
                "sequence",
                &[json!({"count": 2, "format": "n%02d"})],
                &none,
                &c
            )
            .unwrap(),
            vec![json!("n01"), json!("n02")]
        );
        assert_eq!(
            run("nested", &[json!([1, 2]), json!(["a"])], &none, &c).unwrap(),
            vec![json!([1, "a"]), json!([2, "a"])]
        );
        assert!(run("nope", &[], &none, &c).is_err());
    }

    #[test]
    fn vars_and_result_shape() {
        let mut vars = Vars::new();
        vars.insert("x".into(), json!(7));
        let r = |s: &str| Ok(s.to_string());
        let c = cx(&vars, &r);
        assert_eq!(
            run("vars", &[json!("x")], &Map::new(), &c).unwrap(),
            vec![json!(7)]
        );
        assert!(run("vars", &[json!("missing")], &Map::new(), &c).is_err());
        let mut kw = Map::new();
        kw.insert("default".into(), json!("d"));
        assert_eq!(
            run("vars", &[json!("missing")], &kw, &c).unwrap(),
            vec![json!("d")]
        );
        assert_eq!(
            lookup_value(vec![json!("a"), json!("b")], false),
            json!("a,b")
        );
        assert_eq!(lookup_value(vec![json!(1), json!(2)], false), json!([1, 2]));
        assert_eq!(
            lookup_value(vec![json!("a"), json!("b")], true),
            json!(["a", "b"])
        );
    }
}
