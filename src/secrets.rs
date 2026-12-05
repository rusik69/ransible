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
}
