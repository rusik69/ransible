//! Secret registry and output masking — ansible-core 2.22 parity.
//!
//! Real ansible 2.22 registers secrets (explicit `register_secret` filter, private
//! `vars_prompt`, vault passwords, `--ask-pass`/`--ask-become-pass`, `no_log` option
//! values, `password` lookup results, `_SECRETS_INPUT_FILES`) and masks every
//! occurrence as `$REDACTED$` in display output. Masking is display-level:
//! registered variables keep their real value in the variable store.
//!
//! Masking semantics mirror `ansible.module_utils._internal._secrets.SecretMasker`:
//! registered values are stripped of `" \t\r\n"` from both ends before registration,
//! values that strip to empty are ignored (an empty needle would match everywhere),
//! matching is exact-substring and case-sensitive, and overlapping/touching spans
//! merge into a single placeholder.

use anyhow::anyhow;
use serde_json::{Map, Value};
use std::sync::{Mutex, OnceLock};

const STRIP: &[char] = &[' ', '\t', '\r', '\n'];
const PLACEHOLDER: &str = "$REDACTED$";

fn registry() -> &'static Mutex<Vec<String>> {
    static REG: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(Vec::new()))
}

/// Register a secret so every occurrence is redacted from display output.
/// Returns nothing; the value itself is kept only for matching.
pub fn register_secret(value: &str) {
    let trimmed = value.trim_matches(STRIP);
    if trimmed.is_empty() {
        return;
    }
    if let Ok(mut reg) = registry().lock()
        && !reg.iter().any(|s| s == trimmed)
    {
        reg.push(trimmed.to_string());
    }
}

/// True when at least one secret is registered (fast path for output masking).
pub fn has_secrets() -> bool {
    registry().lock().map(|r| !r.is_empty()).unwrap_or(false)
}

/// Drop all registered secrets. Real ansible runs each playbook in a fresh process,
/// so its registry does not survive a run; ransible's server/worker modes also spawn
/// a fresh runner process per job, so only the (parallel) unit tests need this.
#[cfg(test)]
pub fn reset() {
    if let Ok(mut reg) = registry().lock() {
        reg.clear();
    }
}

/// Replace every occurrence of every registered secret with `placeholder`.
pub fn mask_secrets(value: &str, placeholder: &str) -> String {
    let reg: Vec<String> = match registry().lock() {
        Ok(r) if !r.is_empty() => r.clone(),
        _ => return value.to_string(),
    };
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for secret in &reg {
        let mut start = 0;
        while let Some(i) = value[start..].find(secret) {
            let s = start + i;
            spans.push((s, s + secret.len()));
            start = s + 1; // overlapping occurrences of the same secret
        }
    }
    if spans.is_empty() {
        return value.to_string();
    }
    spans.sort_unstable();
    // merge overlapping/touching spans (parity: _merge_spans)
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(spans.len());
    for (s, e) in spans {
        match merged.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    let mut out = String::with_capacity(value.len());
    let mut last = 0;
    for (s, e) in merged {
        out.push_str(&value[last..s]);
        out.push_str(placeholder);
        last = e;
    }
    out.push_str(&value[last..]);
    out
}

/// Recursively mask every string (values and object keys) inside a JSON value.
pub fn mask_value(v: &Value) -> Value {
    if !has_secrets() {
        return v.clone();
    }
    match v {
        Value::String(s) => Value::String(mask_secrets(s, PLACEHOLDER)),
        Value::Array(a) => Value::Array(a.iter().map(mask_value).collect()),
        Value::Object(m) => {
            let mut out = Map::with_capacity(m.len());
            for (k, val) in m {
                out.insert(mask_secrets(k, PLACEHOLDER), mask_value(val));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Parity: ansible._internal._secret_input.load_secret_input_files. The real CLI
/// calls this for ansible/ansible-playbook/ansible-console right after argument
/// parsing. `_SECRETS_INPUT_FILES` is a pathlist config sourced from the
/// `_ANSIBLE_SECRETS_INPUT_FILES` env var (comma-separated, whitespace-trimmed).
/// Each path is YAML/JSON: a mapping with `version: 1` and a `secrets` list of
/// strings; every value is registered for output masking. An executable file is
/// run instead of read and its stdout is parsed (stderr passes through).
pub fn load_secret_input_files() -> anyhow::Result<()> {
    let raw = std::env::var("_ANSIBLE_SECRETS_INPUT_FILES").unwrap_or_default();
    for path in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        for secret in read_secret_input_file(&resolve_path(path))? {
            register_secret(&secret);
        }
    }
    Ok(())
}

/// parity: ansible's path resolution for pathlist config values (config.manager
/// resolve_path + unfrackpath): `{{CWD}}`, `~`, `$VAR`/`${VAR}` expansion, and
/// relative paths become absolute (against the physical cwd — os.getcwd() and
/// std::env::current_dir() both return the resolved path, so /tmp stays /tmp
/// only when the shell got there through the symlink… matching real either way).
pub fn resolve_path(p: &str) -> String {
    let mut s = p.replace(
        "{{CWD}}",
        &std::env::current_dir()
            .map(|c| c.display().to_string())
            .unwrap_or_default(),
    );
    if (s == "~" || s.starts_with("~/"))
        && let Ok(h) = std::env::var("HOME")
    {
        s = if s == "~" {
            h
        } else {
            format!("{}{}", h, &s[1..])
        };
    }
    s = expand_vars(&s);
    let path = std::path::Path::new(&s);
    if path.is_relative()
        && let Ok(cwd) = std::env::current_dir()
    {
        s = cwd.join(path).display().to_string();
    }
    s
}

/// os.path.expandvars parity: $NAME / ${NAME}, unknown names left as-is
fn expand_vars(s: &str) -> String {
    if !s.contains('$') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        if let Some(brace) = after.strip_prefix('{')
            && let Some(end) = brace.find('}')
        {
            let name = &brace[..end];
            out.push_str(&std::env::var(name).unwrap_or_else(|_| format!("${{{name}}}")));
            rest = &brace[end + 1..];
            continue;
        }
        let name: String = after
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if name.is_empty() {
            out.push('$');
            rest = after;
        } else {
            out.push_str(&std::env::var(&name).unwrap_or_else(|_| format!("${name}")));
            rest = &after[name.len()..];
        }
    }
    out.push_str(rest);
    out
}

/// python `{...!r}` for the path, as it appears in real's error messages
fn pyrepr(s: &str) -> String {
    format!("'{s}'")
}

/// python `{...!r}` for a YAML scalar (used in the unsupported-version message)
fn pyrepr_yaml(v: &serde_yaml::Value) -> String {
    use serde_yaml::Value as Y;
    match v {
        Y::Null => "None".into(),
        Y::Bool(b) => {
            if *b {
                "True".into()
            } else {
                "False".into()
            }
        }
        Y::Number(n) => n.to_string(),
        Y::String(s) => format!("'{s}'"),
        other => native_type_name(other).to_string(),
    }
}

/// parity: ansible.module_utils.datatag.native_type_name for the types a YAML
/// secret-input document can hold
fn native_type_name(v: &serde_yaml::Value) -> &'static str {
    use serde_yaml::Value as Y;
    match v {
        Y::Null => "NoneType",
        Y::Bool(_) => "bool",
        Y::Number(n) => {
            if n.as_i64().is_some() {
                "int"
            } else {
                "float"
            }
        }
        Y::String(_) => "str",
        Y::Sequence(_) => "list",
        Y::Mapping(_) => "dict",
        Y::Tagged(_) => "object",
    }
}

fn read_secret_input_file(path: &str) -> anyhow::Result<Vec<String>> {
    let p = std::path::Path::new(path);
    // real: is_executable(path) -> run it and capture stdout; otherwise read the
    // file bytes. (is_executable also requires a regular file.)
    let exec = std::fs::metadata(p).map(|m| m.is_file()).unwrap_or(false) && {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(p)
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        }
        #[cfg(not(unix))]
        {
            false
        }
    };
    let raw = if exec {
        // stderr is passed through so the command can prompt or report errors
        let out = std::process::Command::new(path).output().map_err(|e| {
            anyhow!(
                "Could not run secrets input file {}: {e}. If this is not an executable, remove the executable bit from the file.",
                pyrepr(path)
            )
        })?;
        if !out.status.success() {
            anyhow::bail!(
                "Secrets input file {} returned non-zero exit status {}.",
                pyrepr(path),
                out.status.code().unwrap_or(-1)
            );
        }
        out.stdout
    } else {
        std::fs::read(p)
            .map_err(|e| anyhow!("Could not read secrets input file {}: {e}", pyrepr(path)))?
    };
    let text = String::from_utf8_lossy(&raw).into_owned();
    let data: serde_yaml::Value = serde_yaml::from_str(&text)
        .map_err(|e| anyhow!("Secrets input file {}: {e}", pyrepr(path)))?;
    let map = match &data {
        serde_yaml::Value::Mapping(m) => m,
        other => {
            anyhow::bail!(
                "Secrets input file {} must contain a mapping, not a {}.",
                pyrepr(path),
                native_type_name(other)
            );
        }
    };
    let get = |k: &str| map.get(serde_yaml::Value::String(k.into()));
    // bool is a subclass of int, but `version: true` is not a valid version
    let version_ok = matches!(get("version"), Some(v) if !v.is_bool() && v.as_i64() == Some(1));
    if !version_ok {
        anyhow::bail!(
            "Secrets input file {} has an unsupported version {}; supported versions are: 1.",
            pyrepr(path),
            get("version")
                .map(pyrepr_yaml)
                .unwrap_or_else(|| "None".into())
        );
    }
    // a str is a Sequence, guard against a bare string being treated as a list
    let secrets = match get("secrets") {
        Some(serde_yaml::Value::Sequence(a)) => a,
        _ => {
            anyhow::bail!(
                "Secrets input file {} must contain a 'secrets' list.",
                pyrepr(path)
            );
        }
    };
    let mut out = Vec::with_capacity(secrets.len());
    for (idx, item) in secrets.iter().enumerate() {
        match item {
            serde_yaml::Value::String(s) => out.push(s.clone()),
            other => {
                anyhow::bail!(
                    "Secrets input file {} entry secrets[{idx}] must be a string, not a {}.",
                    pyrepr(path),
                    native_type_name(other)
                );
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // The registry is process-global; serialise the tests that mutate it.
    // Poison-tolerant so one failing test does not cascade into the others.
    static LOCK: Mutex<()> = Mutex::new(());
    fn lock() -> std::sync::MutexGuard<'static, ()> {
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn register_mask_reset_roundtrip() {
        let _g = lock();
        reset();
        assert!(!has_secrets());
        assert_eq!(
            mask_secrets("nothing to mask", PLACEHOLDER),
            "nothing to mask"
        );

        register_secret("  s3cr3t  "); // stripped to "s3cr3t"
        assert!(has_secrets());
        assert_eq!(
            mask_secrets("pw is s3cr3t here", PLACEHOLDER),
            "pw is $REDACTED$ here"
        );
        // case-sensitive, exact substring
        assert_eq!(mask_secrets("S3CR3T", PLACEHOLDER), "S3CR3T");
        // whitespace-stripped registration: the raw value with spaces is not registered
        register_secret(""); // ignored
        register_secret("   "); // ignored
        reset();
        assert!(!has_secrets());
        assert_eq!(mask_secrets("s3cr3t", PLACEHOLDER), "s3cr3t");
    }

    #[test]
    fn overlapping_secrets_merge() {
        let _g = lock();
        reset();
        register_secret("abc");
        register_secret("abcdef");
        // both match at 0; touching/overlapping spans merge into one placeholder
        assert_eq!(mask_secrets("abcdef", PLACEHOLDER), "$REDACTED$");
        reset();
    }

    #[test]
    fn mask_value_recurses() {
        let _g = lock();
        reset();
        register_secret("tok");
        let v = serde_json::json!({"a": ["tok", {"b": "x-tok-x"}], "tok": 1});
        let m = mask_value(&v);
        assert_eq!(
            m,
            serde_json::json!({"a": ["$REDACTED$", {"b": "x-$REDACTED$-x"}], "$REDACTED$": 1})
        );
        reset();
    }

    #[test]
    fn resolve_path_parity() {
        // ~ expansion, $VAR/${VAR} expansion (unknown left as-is), relative ->
        // absolute against the physical cwd, {{CWD}} replacement. Uses HOME (always
        // set) rather than mutating the process env (unsafe in edition 2024).
        let home = std::env::var("HOME").unwrap();
        assert_eq!(resolve_path("~/x"), format!("{home}/x"));
        assert_eq!(resolve_path("~"), home);
        let cwd = std::env::current_dir().unwrap();
        // expanded values are then resolved like any other path (relative -> abs)
        assert_eq!(
            resolve_path("$HOME/y"),
            cwd.join(format!("{home}/y")).display().to_string()
        );
        assert_eq!(
            resolve_path("${HOME}/y"),
            cwd.join(format!("{home}/y")).display().to_string()
        );
        // unknown vars are left as-is by expandvars, then made absolute
        assert_eq!(
            resolve_path("$RB_NO_SUCH_VAR_XYZ/y"),
            cwd.join("$RB_NO_SUCH_VAR_XYZ/y").display().to_string()
        );
        assert_eq!(
            resolve_path("rel/y"),
            cwd.join("rel/y").display().to_string()
        );
        assert_eq!(resolve_path("{{CWD}}/z"), format!("{}/z", cwd.display()));
    }

    #[test]
    fn secret_input_file_parsing() {
        let dir = std::env::temp_dir().join(format!("rb-secrets-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.yml");
        std::fs::write(&good, "version: 1\nsecrets:\n  - alpha\n  - beta\n").unwrap();
        assert_eq!(
            read_secret_input_file(good.to_str().unwrap()).unwrap(),
            vec!["alpha", "beta"]
        );
        // JSON is valid YAML too
        let json = dir.join("good.json");
        std::fs::write(&json, r#"{"version": 1, "secrets": ["j1"]}"#).unwrap();
        assert_eq!(
            read_secret_input_file(json.to_str().unwrap()).unwrap(),
            vec!["j1"]
        );
        // error cases carry real's message bodies
        let bad = dir.join("bad.yml");
        std::fs::write(&bad, "version: 2\nsecrets: [x]\n").unwrap();
        let e = read_secret_input_file(bad.to_str().unwrap())
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("has an unsupported version 2; supported versions are: 1."),
            "{e}"
        );
        let notmap = dir.join("notmap.yml");
        std::fs::write(&notmap, "- a\n- b\n").unwrap();
        let e = read_secret_input_file(notmap.to_str().unwrap())
            .unwrap_err()
            .to_string();
        assert!(e.contains("must contain a mapping, not a list."), "{e}");
        let nolist = dir.join("nolist.yml");
        std::fs::write(&nolist, "version: 1\nsecrets: bare\n").unwrap();
        let e = read_secret_input_file(nolist.to_str().unwrap())
            .unwrap_err()
            .to_string();
        assert!(e.contains("must contain a 'secrets' list."), "{e}");
        let nonstr = dir.join("nonstr.yml");
        std::fs::write(&nonstr, "version: 1\nsecrets:\n  - ok\n  - 42\n").unwrap();
        let e = read_secret_input_file(nonstr.to_str().unwrap())
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("entry secrets[1] must be a string, not a int."),
            "{e}"
        );
        // bool version is not a valid version (bool is an int subclass in python)
        let boolver = dir.join("boolver.yml");
        std::fs::write(&boolver, "version: true\nsecrets: [x]\n").unwrap();
        let e = read_secret_input_file(boolver.to_str().unwrap())
            .unwrap_err()
            .to_string();
        assert!(e.contains("has an unsupported version True;"), "{e}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
