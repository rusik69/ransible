//! Further collection filters: `ansible.utils` key/path/ip/consolidate helpers and
//! `community.general` ini/time/counter/random_mac/unicode helpers.
use minijinja::value::{Kwargs, Rest, Value as MValue};
use minijinja::{Environment, Error, ErrorKind};
use serde_json::{Map, Value};

fn err(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidOperation, msg.into())
}
fn tj(v: &MValue) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}
fn fj(v: &Value) -> MValue {
    MValue::from(minijinja::value::Serde(v))
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|x| x != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

fn py_type_name(v: &Value) -> String {
    match v {
        Value::Null => "NoneType".into(),
        Value::Bool(_) => "bool".into(),
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "int".into()
            } else {
                "float".into()
            }
        }
        Value::String(_) => "str".into(),
        Value::Array(_) => "list".into(),
        Value::Object(_) => "dict".into(),
    }
}

/// python `repr()` of a string: single quotes unless that would need escaping.
fn py_str_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// python `repr` of a json-ish value (used in index_of / consolidate error text).
fn py_repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => {
            if *b {
                "True".into()
            } else {
                "False".into()
            }
        }
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => format!("{:?}", n.as_f64()),
        },
        Value::String(s) => py_str_repr(s),
        Value::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Value::Object(m) => format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{}: {}", py_str_repr(k), py_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// python `==` for json values (numeric/bool cross-type equality).
fn py_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Bool(x), Value::Number(n)) | (Value::Number(n), Value::Bool(x)) => {
            n.as_f64().map(|v| v == (*x as i64 as f64)).unwrap_or(false)
        }
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| py_eq(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).map(|w| py_eq(v, w)).unwrap_or(false))
        }
        _ => false,
    }
}

fn key_strings(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a
            .iter()
            .map(|x| match x {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .collect(),
        _ => vec![],
    }
}

fn match_key(target: &str, k: &str, mode: &str) -> bool {
    match mode {
        "regex" => regex::Regex::new(target)
            .map(|re| re.find(k).map(|m| m.start() == 0).unwrap_or(false))
            .unwrap_or(false),
        "starts_with" => k.starts_with(target),
        "ends_with" => k.ends_with(target),
        _ => k == target,
    }
}

// ------------------------------------------------------------ keep/remove/replace keys

fn is_empty_result(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.is_empty(),
        Value::Object(m) => m.is_empty(),
        Value::Null => true,
        _ => false,
    }
}

fn keep_keys_rec(data: &Value, target: &[String], mode: &str) -> Value {
    match data {
        Value::Array(arr) => Value::Array(
            arr.iter()
                .map(|e| keep_keys_rec(e, target, mode))
                .filter(|r| !is_empty_result(r))
                .collect(),
        ),
        Value::Object(map) => {
            let mut keep = Map::new();
            for (k, val) in map {
                let matches = target.iter().any(|t| match_key(t, k, mode));
                if matches {
                    keep.insert(k.clone(), val.clone());
                } else if val.is_array() || val.is_object() {
                    let nested = keep_keys_rec(val, target, mode);
                    if !is_empty_result(&nested) {
                        keep.insert(k.clone(), nested);
                    }
                }
            }
            Value::Object(keep)
        }
        _ => Value::Null,
    }
}

fn remove_keys_rec(mut data: Value, target: &[String], mode: &str) -> Value {
    match &mut data {
        Value::Object(map) => {
            for t in target {
                let keys: Vec<String> = map.keys().cloned().collect();
                for k in keys {
                    if match_key(t, &k, mode) {
                        map.remove(&k);
                    }
                }
            }
            let keys: Vec<String> = map.keys().cloned().collect();
            for k in keys {
                if let Some(v) = map.remove(&k) {
                    let nv = remove_keys_rec(v, target, mode);
                    map.insert(k, nv);
                }
            }
            data
        }
        Value::Array(arr) => {
            for slot in arr.iter_mut() {
                let v = std::mem::replace(slot, Value::Null);
                *slot = remove_keys_rec(v, target, mode);
            }
            data
        }
        _ => data,
    }
}

fn clear_empty_data(v: &Value) -> Value {
    match v {
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, val) in map {
                out.insert(k.clone(), clear_empty_data(val));
            }
            Value::Object(out)
        }
        Value::Array(arr) => {
            let mut temp = vec![];
            for i in arr {
                if truthy(i) {
                    temp.push(clear_empty_data(i));
                }
            }
            Value::Array(temp)
        }
        _ => v.clone(),
    }
}

fn replace_keys_rec(mut data: Value, target: &[Value], mode: &str) -> Value {
    match &mut data {
        Value::Object(map) => {
            for t in target {
                let before = t.get("before").map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                });
                let after = t.get("after").map(|v| match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                });
                let (Some(before), Some(after)) = (before, after) else {
                    continue;
                };
                let snapshot: Vec<String> = map.keys().cloned().collect();
                for k in snapshot {
                    if match_key(&before, &k, mode)
                        && let Some(val) = map.remove(&k)
                    {
                        map.insert(after.clone(), val);
                    }
                }
            }
            let keys: Vec<String> = map.keys().cloned().collect();
            for k in keys {
                if let Some(v) = map.remove(&k) {
                    let nv = replace_keys_rec(v, target, mode);
                    map.insert(k, nv);
                }
            }
            data
        }
        Value::Array(arr) => {
            for slot in arr.iter_mut() {
                let v = std::mem::replace(slot, Value::Null);
                *slot = replace_keys_rec(v, target, mode);
            }
            data
        }
        _ => data,
    }
}

// ------------------------------------------------------------ get_path

#[derive(Debug, Clone)]
enum PTok {
    Key(String),
    Idx(i64),
}

fn parse_path(path: &str) -> Option<Vec<PTok>> {
    let chars: Vec<char> = path.trim().chars().collect();
    let mut i = 0;
    let mut out = vec![];
    let ident = |chars: &[char], i: &mut usize| -> Option<String> {
        let start = *i;
        while *i < chars.len() && (chars[*i].is_alphanumeric() || chars[*i] == '_') {
            *i += 1;
        }
        if *i == start {
            None
        } else {
            Some(chars[start..*i].iter().collect())
        }
    };
    let first = ident(&chars, &mut i)?;
    out.push(PTok::Key(first));
    while i < chars.len() {
        match chars[i] {
            '.' => {
                i += 1;
                let k = ident(&chars, &mut i)?;
                out.push(PTok::Key(k));
            }
            '[' => {
                i += 1;
                while i < chars.len() && chars[i].is_whitespace() {
                    i += 1;
                }
                if i < chars.len() && (chars[i] == '\'' || chars[i] == '"') {
                    let q = chars[i];
                    i += 1;
                    let mut s = String::new();
                    while i < chars.len() && chars[i] != q {
                        if chars[i] == '\\' && i + 1 < chars.len() {
                            i += 1;
                        }
                        s.push(chars[i]);
                        i += 1;
                    }
                    if i >= chars.len() {
                        return None;
                    }
                    i += 1; // closing quote
                    while i < chars.len() && chars[i].is_whitespace() {
                        i += 1;
                    }
                    if i >= chars.len() || chars[i] != ']' {
                        return None;
                    }
                    i += 1;
                    out.push(PTok::Key(s));
                } else {
                    let start = i;
                    if i < chars.len() && chars[i] == '-' {
                        i += 1;
                    }
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                    let num: String = chars[start..i].iter().collect();
                    let n: i64 = num.parse().ok()?;
                    while i < chars.len() && chars[i].is_whitespace() {
                        i += 1;
                    }
                    if i >= chars.len() || chars[i] != ']' {
                        return None;
                    }
                    i += 1;
                    out.push(PTok::Idx(n));
                }
            }
            c if c.is_whitespace() => i += 1,
            _ => return None,
        }
    }
    Some(out)
}

fn path_lookup(var: &Value, path: &str) -> Result<Value, String> {
    let toks = parse_path(path).ok_or_else(|| format!("invalid path '{path}'"))?;
    let mut cur = match var {
        Value::Object(_) => var.clone(),
        _ => {
            return Err(format!(
                "argument of type '{}' is not a mapping",
                py_type_name(var)
            ));
        }
    };
    // first token is the name bound by `**var`; look it up in var itself
    for tok in toks {
        match tok {
            PTok::Key(k) => match &cur {
                Value::Object(m) => match m.get(&k) {
                    Some(v) => cur = v.clone(),
                    None => return Err(format!("'{k}' is undefined")),
                },
                Value::Array(a) => match k.parse::<usize>().ok().and_then(|i| a.get(i)) {
                    Some(v) => cur = v.clone(),
                    None => return Err(format!("'{k}' is undefined")),
                },
                _ => return Err(format!("'{k}' is undefined")),
            },
            PTok::Idx(i) => match &cur {
                Value::Array(a) => {
                    if i < 0 {
                        let idx = a.len() as i64 + i;
                        if idx < 0 {
                            return Err("list index out of range".into());
                        }
                        cur = a[idx as usize].clone();
                    } else {
                        cur = a
                            .get(i as usize)
                            .cloned()
                            .ok_or_else(|| "list index out of range".to_string())?;
                    }
                }
                Value::Object(m) => {
                    cur = m
                        .get(&i.to_string())
                        .cloned()
                        .ok_or_else(|| format!("'{i}' is undefined"))?;
                }
                _ => {
                    return Err(format!(
                        "'{}' object is not subscriptable",
                        py_type_name(&cur)
                    ));
                }
            },
        }
    }
    Ok(cur)
}

// ------------------------------------------------------------ index_of

fn contains(seq: &Value, item: &Value) -> Result<bool, String> {
    match seq {
        Value::Array(a) => Ok(a.iter().any(|x| py_eq(x, item))),
        Value::String(s) => match item {
            Value::String(sub) => Ok(s.contains(sub.as_str())),
            _ => Err(format!(
                "'in <string>' requires string as left operand, not {}",
                py_type_name(item)
            )),
        },
        Value::Object(m) => match item {
            Value::String(k) => Ok(m.contains_key(k)),
            _ => Ok(false),
        },
        _ => Err(format!(
            "argument of type '{}' is not iterable",
            py_type_name(seq)
        )),
    }
}

fn compare(a: &Value, b: &Value, op: &str) -> Result<bool, String> {
    let num = |v: &Value| -> Option<f64> {
        match v {
            Value::Number(n) => n.as_f64(),
            Value::Bool(x) => Some(*x as i64 as f64),
            _ => None,
        }
    };
    let ord = if let (Some(x), Some(y)) = (num(a), num(b)) {
        x.partial_cmp(&y)
    } else if let (Value::String(x), Value::String(y)) = (a, b) {
        Some(x.cmp(y))
    } else {
        return Err(format!(
            "'{op}' not supported between instances of '{}' and '{}'",
            py_type_name(a),
            py_type_name(b)
        ));
    };
    Ok(match ord {
        Some(std::cmp::Ordering::Less) => matches!(op, "<" | "<="),
        Some(std::cmp::Ordering::Equal) => matches!(op, "<=" | ">="),
        Some(std::cmp::Ordering::Greater) => matches!(op, ">" | ">="),
        None => false,
    })
}

fn run_test(entry: &Value, test: &str, value: Option<&Value>) -> Result<bool, String> {
    let mut invert = false;
    let mut t = test.trim().to_string();
    if let Some(rest) = t.strip_prefix('!') {
        invert = true;
        t = rest.trim_start_matches('!').to_string();
        if t == "=" {
            t = "==".into();
        }
    } else if let Some(rest) = t.strip_prefix("not ") {
        invert = true;
        t = rest.trim().to_string();
    }
    let r = match t.as_str() {
        "==" | "=" | "eq" | "equalto" => match value {
            Some(v) => {
                if let Value::Array(a) = v {
                    a.iter().any(|x| py_eq(entry, x))
                } else {
                    py_eq(entry, v)
                }
            }
            None => return Err("test '==' requires a value".into()),
        },
        "!=" | "ne" => match value {
            Some(v) => !py_eq(entry, v),
            None => return Err("test '!=' requires a value".into()),
        },
        "<" | "<=" | ">" | ">=" => match value {
            Some(v) => compare(entry, v, &t)?,
            None => return Err(format!("test '{t}' requires a value")),
        },
        "in" => match value {
            Some(v) => contains(v, entry)?,
            None => py_eq(entry, &Value::Null),
        },
        "true" => matches!(entry, Value::Bool(true)),
        "false" => matches!(entry, Value::Bool(false)),
        "none" => matches!(entry, Value::Null),
        "defined" => true,
        "undefined" => false,
        "even" => {
            matches!(entry, Value::Number(n) if n.as_i64().map(|i| i % 2 == 0).unwrap_or_else(|| n.as_f64().map(|f| f.fract() == 0.0 && (f as i64) % 2 == 0).unwrap_or(false)))
        }
        "odd" => {
            matches!(entry, Value::Number(n) if n.as_i64().map(|i| i % 2 != 0).unwrap_or_else(|| n.as_f64().map(|f| f.fract() == 0.0 && (f as i64) % 2 != 0).unwrap_or(false)))
        }
        "string" => matches!(entry, Value::String(_)),
        "number" => matches!(entry, Value::Number(_)),
        "integer" => matches!(entry, Value::Number(n) if n.is_i64() || n.is_u64()),
        "float" => matches!(entry, Value::Number(n) if !(n.is_i64() || n.is_u64())),
        "boolean" => matches!(entry, Value::Bool(_)),
        "mapping" => matches!(entry, Value::Object(_)),
        "sequence" => matches!(entry, Value::Array(_) | Value::String(_)),
        "iterable" => matches!(entry, Value::Array(_) | Value::String(_) | Value::Object(_)),
        "lower" => matches!(entry, Value::String(s) if *s == s.to_lowercase()),
        "upper" => matches!(entry, Value::String(s) if *s == s.to_uppercase()),
        "match" | "search" | "regex" => match (entry, value) {
            (Value::String(s), Some(Value::String(pat))) => {
                let re = regex::Regex::new(pat).map_err(|e| e.to_string())?;
                if t == "match" {
                    re.find(s).map(|m| m.start() == 0).unwrap_or(false)
                } else {
                    re.is_match(s)
                }
            }
            _ => false,
        },
        other => return Err(format!("the test '{other}' was not found.")),
    };
    Ok(if invert { !r } else { r })
}

fn list_to_and_str(lyst: &[String]) -> String {
    match lyst.len() {
        0 => String::new(),
        1 => lyst[0].clone(),
        _ => format!(
            "{} and {}",
            lyst[..lyst.len() - 1].join(", "),
            lyst[lyst.len() - 1]
        ),
    }
}

// ------------------------------------------------------------ ip helpers

fn parse_ip_net(s: &str, strict: bool) -> Option<(std::net::IpAddr, u8)> {
    let s = s.trim();
    let (addr_s, pfx_s) = match s.split_once('/') {
        Some((a, p)) => (a, Some(p)),
        None => (s, None),
    };
    let addr: std::net::IpAddr = addr_s.parse().ok()?;
    let bits = if addr.is_ipv4() { 32u8 } else { 128u8 };
    let prefix = match pfx_s {
        Some(p) => p.parse::<u8>().ok()?,
        None => bits,
    };
    if prefix > bits {
        return None;
    }
    if strict {
        let ip = match addr {
            std::net::IpAddr::V4(v) => v.to_bits() as u128,
            std::net::IpAddr::V6(v) => v.to_bits(),
        };
        let mask = if prefix == 0 {
            0
        } else {
            (!0u128).checked_shl((bits - prefix) as u32).unwrap_or(0)
                & if bits == 32 {
                    u32::MAX as u128
                } else {
                    u128::MAX
                }
        };
        if ip & !mask != 0 {
            return None;
        }
    }
    Some((addr, prefix))
}

fn net_bounds(addr: std::net::IpAddr, prefix: u8) -> (u128, u128) {
    let bits = if addr.is_ipv4() { 32u32 } else { 128u32 };
    let ip = match addr {
        std::net::IpAddr::V4(v) => v.to_bits() as u128,
        std::net::IpAddr::V6(v) => v.to_bits(),
    };
    let full: u128 = if bits == 32 {
        u32::MAX as u128
    } else {
        u128::MAX
    };
    let mask = if prefix == 0 {
        0
    } else {
        (full << (bits - prefix as u32)) & full
    };
    (ip & mask, (ip & mask) | (!mask & full))
}

fn fmt_ip_addr(ip: std::net::IpAddr) -> String {
    ip.to_string()
}

fn addr_from_bits(bits: u128, v6: bool) -> std::net::IpAddr {
    if v6 {
        std::net::IpAddr::V6(std::net::Ipv6Addr::from(bits))
    } else {
        std::net::IpAddr::V4(std::net::Ipv4Addr::from(bits as u32))
    }
}

/// network_in_usable(value, test): is `test` (address or network) inside the usable range
/// of `value`'s network (first_usable..last_usable).
fn network_in_usable(value: &Value, test: &Value) -> bool {
    let norm = |v: &Value| -> Option<(std::net::IpAddr, u8)> {
        let s = match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        // _address_normalizer: must parse as address or network (no prefix => /32 | /128)
        parse_ip_net(&s, false)
    };
    let (v_addr, v_pfx) = match norm(value) {
        Some(x) => x,
        None => return false,
    };
    let (w_addr, w_pfx) = match norm(test) {
        Some(x) => x,
        None => return false,
    };
    let v6 = v_addr.is_ipv6();
    let (v_net, v_bcast) = net_bounds(v_addr, v_pfx);
    // mirror ansible.utils ipaddr 'first_usable'/'last_usable' semantics
    let v_first = v_net + if v_pfx < 31 { 1 } else { 0 };
    let v_last = v_bcast - if v_pfx < 31 && !v6 { 1 } else { 0 };
    let (w_net, w_bcast) = net_bounds(w_addr, w_pfx);
    let w_first = w_net;
    let w_last = w_bcast;
    w_first >= v_first && w_last <= v_last
}

// ------------------------------------------------------------ ini

struct IniSection {
    name: String,
    keys: Vec<(String, String)>,
}

fn parse_ini(s: &str, delims: &[char]) -> Result<Map<String, Value>, String> {
    let mut sections: Vec<IniSection> = vec![];
    let mut defaults: Vec<(String, String)> = vec![];
    let mut cur: Option<usize> = None; // index into sections; None => before first section (allow DEFAULT?)
    let mut last_key: Option<String> = None;
    for (lineno, raw) in s.lines().enumerate() {
        let line = raw.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        let is_continuation = line.starts_with([' ', '\t']);
        if let Some(rest) = trimmed.strip_prefix('[')
            && let Some(name) = rest.strip_suffix(']')
        {
            let name = name.trim().to_string();
            if name.to_uppercase() == "DEFAULT" {
                // default section: write into defaults
                sections.push(IniSection {
                    name: "DEFAULT".into(),
                    keys: vec![],
                });
                cur = Some(sections.len() - 1);
            } else {
                if sections.iter().any(|x| x.name == name) {
                    return Err(format!("Duplicate section {name}"));
                }
                sections.push(IniSection { name, keys: vec![] });
                cur = Some(sections.len() - 1);
            }
            last_key = None;
            continue;
        }
        if is_continuation {
            // continuation of previous option value
            let target: &mut Vec<(String, String)> = match cur {
                Some(idx) if sections[idx].name == "DEFAULT" => {
                    if let Some(lk) = last_key.clone()
                        && let Some(v) = defaults.iter_mut().find(|(k, _)| *k == lk)
                    {
                        v.1.push('\n');
                        v.1.push_str(trimmed);
                    }
                    continue;
                }
                Some(idx) => &mut sections[idx].keys,
                None => &mut defaults,
            };
            if let Some(lk) = last_key.clone()
                && let Some(v) = target.iter_mut().find(|(k, _)| *k == lk)
            {
                v.1.push('\n');
                v.1.push_str(trimmed);
            }
            continue;
        }
        // new option line
        let mut split_at: Option<(usize, char)> = None;
        for (ci, c) in line.char_indices() {
            if delims.contains(&c) {
                split_at = Some((ci, c));
                break;
            }
        }
        let Some((idx_ch, _)) = split_at else {
            if cur.is_none() {
                return Err(format!(
                    "File contains no section headers.\nfile: '<???>', line: {}\n{}",
                    lineno + 1,
                    py_str_repr(line)
                ));
            }
            return Err(format!("Source contains parsing errors: line {lineno}"));
        };
        if cur.is_none() {
            return Err(format!(
                "File contains no section headers.\nfile: '<???>', line: {}\n{}",
                lineno + 1,
                py_str_repr(line)
            ));
        }
        let key = line[..idx_ch].trim().to_string();
        let val = line[idx_ch..].trim_start();
        let val = &val[val.chars().next().map(|c| c.len_utf8()).unwrap_or(0)..];
        let val = val.trim().to_string();
        let is_default = sections[cur.unwrap()].name == "DEFAULT";
        let target: &mut Vec<(String, String)> = if is_default {
            &mut defaults
        } else {
            &mut sections[cur.unwrap()].keys
        };
        if target.iter().any(|(k, _)| *k == key) {
            let sec = sections[cur.unwrap()].name.clone();
            return Err(format!(
                "While reading from '<???>' [line {:2}]: option '{}' in section '{}' already exists",
                lineno + 1,
                key,
                sec
            ));
        }
        target.push((key.clone(), val));
        last_key = Some(key);
    }
    let mut out = Map::new();
    for sec in sections.iter().filter(|s| s.name != "DEFAULT") {
        let mut m = Map::new();
        for (k, v) in &defaults {
            m.insert(k.clone(), Value::String(v.clone()));
        }
        for (k, v) in &sec.keys {
            m.insert(k.clone(), Value::String(v.clone()));
        }
        out.insert(sec.name.clone(), Value::Object(m));
    }
    if !defaults.is_empty() {
        if out.is_empty() && sections.is_empty() {
            // no sections at all but defaults? configparser requires a section header first
        }
        let mut m = Map::new();
        for (k, v) in &defaults {
            m.insert(k.clone(), Value::String(v.clone()));
        }
        out.insert("DEFAULT".into(), Value::Object(m));
    }
    Ok(out)
}

fn to_ini_string(obj: &Value, no_extra_spaces: bool) -> Result<String, String> {
    let map = match obj {
        Value::Object(m) => m,
        other => {
            return Err(format!(
                "to_ini requires a dict, got {}",
                py_type_name(other)
            ));
        }
    };
    if map.is_empty() {
        return Err("to_ini received an empty dict. An empty dict cannot be converted.".into());
    }
    let dlm = if no_extra_spaces { "=" } else { " = " };
    let mut blocks: Vec<String> = vec![];
    // DEFAULT first (configparser writes defaults before sections)
    if let Some(def) = map.get("DEFAULT").and_then(|v| v.as_object()) {
        blocks.push(section_block("DEFAULT", def, dlm)?);
    }
    for (name, sec) in map {
        if name == "DEFAULT" {
            continue;
        }
        let sec = match sec {
            Value::Object(m) => m,
            other => {
                return Err(format!(
                    "to_ini failed to parse given dict:{}",
                    py_type_name(other)
                ));
            }
        };
        blocks.push(section_block(name, sec, dlm)?);
    }
    if blocks.is_empty() {
        return Ok(String::new());
    }
    let mut out = blocks.join("\n\n");
    out.push('\n');
    Ok(out)
}

fn section_block(name: &str, sec: &Map<String, Value>, dlm: &str) -> Result<String, String> {
    let mut lines = vec![format!("[{name}]")];
    for (k, v) in sec {
        let val = match v {
            Value::String(s) => s.clone(),
            Value::Null => return Err("to_ini failed to parse given dict:None".into()),
            other => other.to_string(),
        };
        lines.push(format!("{k}{dlm}{val}"));
    }
    Ok(lines.join("\n"))
}

// ------------------------------------------------------------ time

const TIME_UNIT_TO_SHORT: [(&str, &str); 12] = [
    ("millisecond", "ms"),
    ("msec", "ms"),
    ("msecond", "ms"),
    ("sec", "s"),
    ("second", "s"),
    ("hour", "h"),
    ("min", "m"),
    ("minute", "m"),
    ("day", "d"),
    ("week", "w"),
    ("month", "mo"),
    ("year", "y"),
];

fn unit_factor_ms(unit: &str, year_days: f64, month_days: f64) -> Option<f64> {
    // ms is the base of the Python unit table (all values are factors from ms)
    Some(match unit {
        "ms" => 1.0,
        "s" => 1000.0,
        "m" => 1000.0 * 60.0,
        "h" => 1000.0 * 60.0 * 60.0,
        "d" => 1000.0 * 60.0 * 60.0 * 24.0,
        "w" => 1000.0 * 60.0 * 60.0 * 24.0 * 7.0,
        "mo" => 1000.0 * 60.0 * 60.0 * 24.0 * month_days,
        "y" => 1000.0 * 60.0 * 60.0 * 24.0 * year_days,
        _ => return None,
    })
}

fn short_unit(u: &str) -> String {
    let trimmed = u.trim_end_matches('s');
    for (long, short) in TIME_UNIT_TO_SHORT {
        if long == trimmed {
            return short.to_string();
        }
    }
    u.to_string()
}

fn to_time_unit(
    human: &str,
    target: &str,
    year: Option<f64>,
    month: Option<f64>,
) -> Result<f64, String> {
    let year = year.unwrap_or(365.0);
    let month = month.unwrap_or(30.0);
    if human == "0" {
        return Ok(0.0);
    }
    let unit = short_unit(target);
    let target_factor = unit_factor_ms(&unit, year, month).ok_or_else(|| {
        format!(
            "to_time_unit() can not convert to the following unit: {}. Available units (singular or plural):millisecond,msec,msecond,sec,second,hour,min,minute,day,week,month,year. Available short units: ms,s,m,h,d,w,mo,y",
            unit
        )
    })?;
    let mut result = 0.0f64;
    let re = regex::Regex::new(r"^(-?\d+)(\w+)").unwrap();
    for tok in human.split_whitespace() {
        let caps = re
            .captures(tok)
            .ok_or_else(|| format!("to_time_unit() can not interpret following string: {human}"))?;
        let n: i64 = caps[1]
            .parse()
            .map_err(|_| format!("to_time_unit() can not interpret following string: {human}"))?;
        let u = short_unit(&caps[2]).to_string();
        // unit table: unit->short uses rstrip('s') mapping on captured unit
        let u_short = {
            let t = caps[2].trim_end_matches('s');
            let mut mapped = caps[2].to_string();
            for (long, short) in TIME_UNIT_TO_SHORT {
                if long == t {
                    mapped = short.to_string();
                    break;
                }
            }
            if mapped.is_empty() { u } else { mapped }
        };
        let factor = unit_factor_ms(&u_short, year, month)
            .ok_or_else(|| format!("to_time_unit() can not interpret following string: {human}"))?;
        result += n as f64 * factor;
    }
    let res = result / target_factor;
    // python round(x, 12)
    let res = (res * 1e12).round() / 1e12;
    Ok(res)
}

// ------------------------------------------------------------ unicode normalize

fn unicode_normalize_str(data: &str, form: &str) -> Result<String, String> {
    use unicode_normalization::UnicodeNormalization;
    match form {
        "NFC" => Ok(data.nfc().collect()),
        "NFD" => Ok(data.nfd().collect()),
        "NFKC" => Ok(data.nfkc().collect()),
        "NFKD" => Ok(data.nfkd().collect()),
        other => Err(format!("{other:?} is not a valid form")),
    }
}

// ------------------------------------------------------------ hashids

const HASHIDS_ALPHABET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890";
const HASHIDS_SEPARATORS: &str = "cfhistuCFHISTU";

struct Hashids {
    salt: Vec<char>,
    min_length: usize,
    alphabet: Vec<char>,
    separators: Vec<char>,
    guards: Vec<char>,
}

fn hashids_reorder(s: &[char], salt: &[char]) -> Vec<char> {
    let mut out = s.to_vec();
    if salt.is_empty() {
        return out;
    }
    let mut index = 0usize;
    let mut integer_sum = 0u32;
    for i in (1..out.len()).rev() {
        let integer = salt[index] as u32;
        integer_sum += integer;
        let j = ((integer + index as u32 + integer_sum) as usize) % i;
        out.swap(i, j);
        index = (index + 1) % salt.len();
    }
    out
}

impl Hashids {
    fn new(salt: &str, min_length: usize, alphabet: &str) -> Result<Self, String> {
        let salt: Vec<char> = salt.chars().collect();
        let seps: Vec<char> = HASHIDS_SEPARATORS
            .chars()
            .filter(|c| alphabet.contains(*c))
            .collect();
        let mut seen = std::collections::HashSet::new();
        let mut alpha: Vec<char> = Vec::new();
        for c in alphabet.chars() {
            if !seps.contains(&c) && seen.insert(c) {
                alpha.push(c);
            }
        }
        if alpha.len() + seps.len() < 16 {
            return Err("Alphabet must contain at least 16 unique characters.".into());
        }
        let mut separators = hashids_reorder(&seps, &salt);
        let min_separators = (alpha.len() as f64 / 3.5).ceil() as usize;
        if min_separators > separators.len() {
            let missing = min_separators - separators.len();
            for c in alpha.iter().take(missing) {
                separators.push(*c);
            }
            alpha.drain(..missing.min(alpha.len()));
        }
        let mut alphabet = hashids_reorder(&alpha, &salt);
        let num_guards = (alphabet.len() as f64 / 12.0).ceil() as usize;
        let guards: Vec<char>;
        if alphabet.len() < 3 {
            guards = separators.iter().take(num_guards).copied().collect();
            separators.drain(..num_guards.min(separators.len()));
        } else {
            guards = alphabet.iter().take(num_guards).copied().collect();
            alphabet.drain(..num_guards.min(alphabet.len()));
        }
        Ok(Hashids {
            salt,
            min_length,
            alphabet,
            separators,
            guards,
        })
    }

    fn hash_number(mut number: u64, alphabet: &[char]) -> String {
        if alphabet.is_empty() {
            return String::new();
        }
        let mut out: Vec<char> = vec![];
        loop {
            out.push(alphabet[(number % alphabet.len() as u64) as usize]);
            number /= alphabet.len() as u64;
            if number == 0 {
                break;
            }
        }
        out.reverse();
        out.into_iter().collect()
    }

    fn unhash(hashed: &[char], alphabet: &[char]) -> Option<u64> {
        let mut number: u128 = 0;
        for c in hashed {
            let pos = alphabet.iter().position(|x| x == c)? as u128;
            number = number * alphabet.len() as u128 + pos;
            if number > u64::MAX as u128 {
                return None;
            }
        }
        Some(number as u64)
    }

    fn ensure_length(
        &self,
        mut encoded: Vec<char>,
        mut alphabet: Vec<char>,
        values_hash: u64,
    ) -> Vec<char> {
        if self.guards.is_empty() {
            return encoded;
        }
        let values_hash = values_hash as usize;
        let guard_index = (values_hash + encoded[0] as usize) % self.guards.len();
        encoded.insert(0, self.guards[guard_index]);
        if encoded.len() < self.min_length {
            let guard_index = (values_hash + encoded[2] as usize) % self.guards.len();
            encoded.push(self.guards[guard_index]);
        }
        let split_at = alphabet.len() / 2;
        while encoded.len() < self.min_length {
            alphabet = hashids_reorder(&alphabet, &alphabet);
            let mut next: Vec<char> = Vec::new();
            next.extend_from_slice(&alphabet[split_at..]);
            next.extend_from_slice(&encoded);
            next.extend_from_slice(&alphabet[..split_at]);
            encoded = next;
            let excess = encoded.len().saturating_sub(self.min_length);
            if excess > 0 {
                let from = excess / 2;
                encoded = encoded[from..from + self.min_length].to_vec();
            }
        }
        encoded
    }

    fn encode(&self, values: &[u64]) -> String {
        if values.is_empty() {
            return String::new();
        }
        let mut alphabet = self.alphabet.clone();
        if alphabet.is_empty() || self.separators.is_empty() {
            return String::new();
        }
        let len_alphabet = alphabet.len();
        let values_hash: u64 = values
            .iter()
            .enumerate()
            .map(|(i, v)| v % (i as u64 + 100))
            .sum();
        let lottery = alphabet[(values_hash as usize) % alphabet.len()];
        let mut encoded: Vec<char> = vec![lottery];
        for (i, original) in values.iter().enumerate() {
            let mut salt_part: Vec<char> = vec![lottery];
            salt_part.extend(&self.salt);
            salt_part.extend(&alphabet);
            salt_part.truncate(len_alphabet);
            alphabet = hashids_reorder(&alphabet, &salt_part);
            let last = Self::hash_number(*original, &alphabet);
            let last_chars: Vec<char> = last.chars().collect();
            encoded.extend(&last_chars);
            let mut v = *original;
            v %= (last_chars[0] as u64) + i as u64;
            encoded.push(self.separators[(v as usize) % self.separators.len()]);
        }
        encoded.pop();
        if encoded.len() < self.min_length {
            encoded = self.ensure_length(encoded, alphabet, values_hash);
        }
        encoded.into_iter().collect()
    }

    fn split_including_empty(s: &[char], splitters: &[char]) -> Vec<Vec<char>> {
        let mut parts = vec![vec![]];
        for c in s {
            if splitters.contains(c) {
                parts.push(vec![]);
            } else {
                parts.last_mut().unwrap().push(*c);
            }
        }
        parts
    }

    fn decode(&self, hashid: &str) -> Vec<u64> {
        if hashid.is_empty() {
            return vec![];
        }
        let chars: Vec<char> = hashid.chars().collect();
        let parts = Self::split_including_empty(&chars, &self.guards);
        let core: Vec<char> = if (2..=3).contains(&parts.len()) {
            parts[1].clone()
        } else {
            parts[0].clone()
        };
        if core.is_empty() {
            return vec![];
        }
        let lottery = core[0];
        let rest = &core[1..];
        let alphabet = self.alphabet.clone();
        let len_alphabet = alphabet.len();
        let mut alphabet = alphabet;
        let mut nums = vec![];
        for part in Self::split_including_empty(rest, &self.separators) {
            if part.is_empty() {
                // A trailing/leading separator is not produced by encode(); reject it
                // through the round-trip check.
            }
            let mut salt_part = vec![lottery];
            salt_part.extend(&self.salt);
            salt_part.extend(&alphabet);
            salt_part.truncate(len_alphabet);
            alphabet = hashids_reorder(&alphabet, &salt_part);
            match Self::unhash(&part, &alphabet) {
                Some(n) => nums.push(n),
                None => return vec![],
            }
        }
        if self.encode(&nums) == hashid {
            nums
        } else {
            vec![]
        }
    }
}

fn hashids_from_kw(args: &[MValue], kw: &Kwargs, allow_positional: bool) -> Result<Hashids, Error> {
    let opt_str = |i: usize, name: &str| -> Option<String> {
        kw.get::<MValue>(name)
            .ok()
            .or_else(|| allow_positional.then(|| args.get(i).cloned()).flatten())
            .and_then(|v| {
                let j = tj(&v);
                if j.is_null() {
                    None
                } else {
                    Some(vstr_json(&j))
                }
            })
    };
    let salt = opt_str(0, "salt").unwrap_or_default();
    let alphabet = opt_str(1, "alphabet")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| HASHIDS_ALPHABET.into());
    let min_length = kw
        .get::<MValue>("min_length")
        .ok()
        .or_else(|| args.get(2).cloned())
        .and_then(|v| tj(&v).as_i64())
        .unwrap_or(0)
        .max(0) as usize;
    Hashids::new(&salt, min_length, &alphabet).map_err(err)
}

fn vstr_json(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        o => o.to_string(),
    }
}

// ------------------------------------------------------------ prettytable

fn prettytable_render(
    data: &[Value],
    column_order: Option<&[String]>,
    header_names: Option<&[String]>,
    alignments: &RateAlignments,
) -> Result<String, Error> {
    let sample = data.first().and_then(|v| v.as_object());
    let max_fields = sample.map(|m| m.len()).unwrap_or(0);
    if let Some(order) = column_order
        && data.len() + 1 > 0
        && order.len() > max_fields
        && max_fields > 0
    {
        return Err(err(format!(
            "'column_order' has more elements ({}) than available fields in data ({max_fields})",
            order.len()
        )));
    }
    if let Some(headers) = header_names {
        if data.len() + 1 > 0 && max_fields > 0 && headers.len() > max_fields {
            return Err(err(format!(
                "'header_names' has more elements ({}) than available fields in data ({max_fields})",
                headers.len()
            )));
        }
        if let Some(order) = column_order
            && order.len() != headers.len()
        {
            return Err(err(format!(
                "'column_order' and 'header_names' must have the same number of elements. Got {} columns and {} headers.",
                order.len(),
                headers.len()
            )));
        }
    }
    let field_names: Vec<String> = match column_order {
        Some(o) => o.to_vec(),
        None => sample
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default(),
    };
    if data.is_empty()
        && column_order.is_none()
        && header_names.is_none()
        && alignments.0.is_empty()
    {
        return Ok("++\n++".into());
    }
    let display_names: Vec<String> = header_names
        .map(|h| h.to_vec())
        .unwrap_or_else(|| field_names.clone());
    if data.len() + 1 > 0 && max_fields > 0 && alignments.0.len() > max_fields {
        return Err(err(format!(
            "'column_alignments' has more elements ({}) than available fields in data ({max_fields})",
            alignments.0.len()
        )));
    }
    let mut align: Vec<char> = vec!['c'; display_names.len()];
    for (i, name) in display_names.iter().enumerate() {
        if let Some(a) = alignments.0.get(name) {
            align[i] = *a;
        }
    }
    // key maps from the first dictionary (only when column_order was not used)
    let mut key_map: std::collections::HashMap<String, String> = Default::default();
    let mut reverse_key_map: std::collections::HashMap<String, String> = Default::default();
    if let Some(s) = sample {
        for k in s.keys() {
            key_map.insert(k.clone(), k.clone());
            reverse_key_map.insert(k.to_lowercase(), k.clone());
        }
    }
    let lookup = |item: &Map<String, Value>, col: &str| -> String {
        if let Some(k) = key_map.get(col) {
            return item.get(k).map(pt_cell).unwrap_or_default();
        }
        if let Some(v) = item.get(col) {
            return pt_cell(v);
        }
        if let Some(k) = item.keys().find(|k| k.as_str() == col) {
            return pt_cell(&item[k]);
        }
        let lower = col.to_lowercase();
        if let Some(k) = reverse_key_map.get(&lower) {
            return item.get(k).map(pt_cell).unwrap_or_default();
        }
        // _match_key bool/numeric conversion
        if col.eq_ignore_ascii_case("true")
            && let Some(v) = item.get("true").or_else(|| item.get("True"))
        {
            return pt_cell(v);
        }
        if col.eq_ignore_ascii_case("false")
            && let Some(v) = item.get("false").or_else(|| item.get("False"))
        {
            return pt_cell(v);
        }
        if col.chars().all(|c| c.is_ascii_digit())
            && let Some(v) = item.get(col)
        {
            return pt_cell(v);
        }
        String::new()
    };
    let mut rows: Vec<Vec<String>> = vec![];
    for item in data {
        let obj = item.as_object().ok_or_else(|| {
            err(format!(
                "Expected all items in the list to be dictionaries, got a {}",
                py_type_name(item)
            ))
        })?;
        rows.push(field_names.iter().map(|c| lookup(obj, c)).collect());
    }
    let widths: Vec<usize> = (0..display_names.len())
        .map(|i| {
            let mut w = display_names[i].chars().count();
            for r in &rows {
                w = w.max(r.get(i).map(|s| s.chars().count()).unwrap_or(0));
            }
            w
        })
        .collect();
    let border: String = format!(
        "+{}+",
        widths
            .iter()
            .map(|w| "-".repeat(w + 2))
            .collect::<Vec<_>>()
            .join("+")
    );
    let center = |s: &str, w: usize, a: char| -> String {
        let len = s.chars().count();
        let pad = w.saturating_sub(len);
        match a {
            'l' => format!("{s}{}", " ".repeat(pad)),
            'r' => format!("{}{s}", " ".repeat(pad)),
            _ => {
                let left = pad - pad / 2;
                format!("{}{s}{}", " ".repeat(left), " ".repeat(pad - left))
            }
        }
    };
    let mut out = String::new();
    out.push_str(&border);
    out.push('\n');
    if !display_names.is_empty() {
        out.push('|');
        for (i, name) in display_names.iter().enumerate() {
            out.push(' ');
            out.push_str(&center(name, widths[i], align[i]));
            out.push_str(" |");
        }
        out.push('\n');
        out.push_str(&border);
        out.push('\n');
    }
    for row in &rows {
        out.push('|');
        for (i, cell) in row.iter().enumerate() {
            out.push(' ');
            out.push_str(&center(cell, widths[i], align[i]));
            out.push_str(" |");
        }
        out.push('\n');
    }
    if !display_names.is_empty() {
        out.push_str(&border);
    }
    Ok(out)
}

fn pt_cell(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        Value::Number(n) => n.to_string(),
        o => crate::pyfmt::py_repr(o),
    }
}

struct RateAlignments(std::collections::HashMap<String, char>);

fn parse_kw_string_list(kw: &Kwargs, name: &str) -> Result<Option<Vec<String>>, Error> {
    let Ok(v) = kw.get::<MValue>(name) else {
        return Ok(None);
    };
    let j = tj(&v);
    let Value::Array(a) = j else {
        let desc = if name == "column_order" {
            "a list of column names"
        } else {
            "a list of header names"
        };
        return Err(err(format!("Expected {desc}, got a {}", py_type_name(&j))));
    };
    let mut out = Vec::with_capacity(a.len());
    for item in a {
        if !item.is_string() {
            let elem = if name == "column_order" {
                "a string for column name"
            } else {
                "a string for header name"
            };
            return Err(err(format!(
                "Expected {elem}, got a {}",
                py_type_name(&item)
            )));
        }
        out.push(item.as_str().unwrap().to_string());
    }
    Ok(Some(out))
}

fn parse_alignments(kw: &Kwargs) -> Result<RateAlignments, Error> {
    let mut map = std::collections::HashMap::new();
    let Ok(v) = kw.get::<MValue>("column_alignments") else {
        return Ok(RateAlignments(map));
    };
    let j = tj(&v);
    let Value::Object(obj) = j else {
        return Err(err(format!(
            "Expected a dictionary for column_alignments, got a {}",
            py_type_name(&j)
        )));
    };
    for (k, v) in obj {
        let Value::String(a) = v else {
            return Err(err(format!(
                "Expected a string for column_alignments value, got a {}",
                py_type_name(&v)
            )));
        };
        let low = a.to_lowercase();
        let ch = match low.as_str() {
            "left" | "l" => 'l',
            "center" | "c" => 'c',
            "right" | "r" => 'r',
            _ => {
                return Err(err(format!(
                    "Invalid alignment '{a}' in 'column_alignments'. Valid alignments are: c, center, l, left, r, right"
                )));
            }
        };
        map.insert(k, ch);
    }
    Ok(RateAlignments(map))
}

// ------------------------------------------------------------ register

pub fn register(env: &mut Environment<'static>) {
    env.add_filter(
        "validate",
        |data: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            crate::validate::validate_from_filter(&data, &rest, &kw)
        },
    );
    env.add_filter(
        "keep_keys",
        |data: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let ktarget: Option<MValue> = kw.get("target").ok();
            let target_v = ktarget.or_else(|| rest.first().cloned());
            let Some(target_v) = target_v else {
                return Err(err(
                    "Error when using plugin 'keep_keys': missing required arguments: target",
                ));
            };
            let target = key_strings(&tj(&target_v));
            let kmode: Option<String> = kw.get("matching_parameter").ok();
            let mode = kmode
                .or_else(|| rest.get(1).map(|v| v.to_string()))
                .unwrap_or_else(|| "equality".into());
            let j = tj(&data);
            if !j.is_array() && !j.is_object() {
                return Err(err(
                    "Error when using plugin 'keep_keys': Input is not valid for keep operation",
                ));
            }
            Ok(fj(&keep_keys_rec(&j, &target, &mode)))
        },
    );

    env.add_filter(
        "remove_keys",
        |data: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let ktarget: Option<MValue> = kw.get("target").ok();
            let target_v = ktarget.or_else(|| rest.first().cloned());
            let Some(target_v) = target_v else {
                return Err(err("Error when using plugin 'remove_keys': missing required arguments: target"));
            };
            let target = key_strings(&tj(&target_v));
            let kmode: Option<String> = kw.get("matching_parameter").ok();
            let mode = kmode
                .or_else(|| rest.get(1).map(|v| v.to_string()))
                .unwrap_or_else(|| "equality".into());
            let j = tj(&data);
            if !j.is_array() && !j.is_object() {
                return Err(err(
                    "Error when using plugin 'remove_keys': Input is not valid for attribute removal",
                ));
            }
            let out = clear_empty_data(&remove_keys_rec(j, &target, &mode));
            Ok(fj(&out))
        },
    );

    env.add_filter(
        "replace_keys",
        |data: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let ktarget: Option<MValue> = kw.get("target").ok();
            let target_v = ktarget.or_else(|| rest.first().cloned());
            let Some(target_v) = target_v else {
                return Err(err("Error when using plugin 'replace_keys': missing required arguments: target"));
            };
            let target = match tj(&target_v) {
                Value::Array(a) => a,
                _ => return Err(err("Error when using plugin 'replace_keys': target must be a list of dictionaries")),
            };
            let kmode: Option<String> = kw.get("matching_parameter").ok();
            let mode = kmode
                .or_else(|| rest.get(1).map(|v| v.to_string()))
                .unwrap_or_else(|| "equality".into());
            let j = tj(&data);
            if !j.is_array() && !j.is_object() {
                return Err(err(
                    "Error when using plugin 'replace_keys': Input is not valid for replace operation",
                ));
            }
            Ok(fj(&replace_keys_rec(j, &target, &mode)))
        },
    );

    env.add_filter(
        "get_path",
        |var: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let kpath: Option<String> = kw.get("path").ok();
            let path = kpath
                .or_else(|| rest.first().map(|v| v.to_string()))
                .ok_or_else(|| err("get_path: missing required argument: path"))?;
            let wantlist: bool = kw.get("wantlist").unwrap_or(false);
            let v = tj(&var);
            let res = path_lookup(&v, &path).map_err(err)?;
            if wantlist {
                Ok(fj(&Value::Array(vec![res])))
            } else {
                Ok(fj(&res))
            }
        },
    );

    env.add_filter(
        "index_of",
        |data: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let ktest: Option<String> = kw.get("test").ok();
            let test = ktest
                .or_else(|| rest.first().map(|v| v.to_string()))
                .ok_or_else(|| err("Error when using plugin 'index_of': missing required arguments: test"))?;
            let kvalue: Option<MValue> = kw.get("value").ok();
            let value_m = kvalue.or_else(|| rest.get(1).cloned());
            let kkey: Option<MValue> = kw.get("key").ok();
            let key_m = kkey.or_else(|| rest.get(2).cloned());
            let kfail: Option<bool> = kw.get("fail_on_missing").ok();
            let fail_on_missing = kfail.unwrap_or(false);
            let kwant: Option<bool> = kw.get("wantlist").ok();
            let wantlist = kwant.unwrap_or(false);

            let j = tj(&data);
            let arr = match &j {
                Value::Array(a) => a,
                other => {
                    return Err(err(format!(
                        "Error when using plugin 'index_of': data must be a list, got {}",
                        py_type_name(other)
                    )))
                }
            };
            let value = value_m.as_ref().map(tj);
            let mut res: Vec<i64> = vec![];
            match key_m {
                None => {
                    for (idx, entry) in arr.iter().enumerate() {
                        let r = run_test(entry, &test, value.as_ref())
                            .map_err(|m| err(format!("Error when using plugin 'index_of': {m}")))?;
                        if r {
                            res.push(idx as i64);
                        }
                    }
                }
                Some(km) => {
                    let kj = tj(&km);
                    if !matches!(kj, Value::String(_) | Value::Number(_) | Value::Bool(_)) {
                        return Err(err(format!(
                            "Error when using plugin 'index_of': Unknown key type, key ({}) was a {}. ",
                            km,
                            py_type_name(&kj)
                        )));
                    }
                    let key_s = match &kj {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    if !arr.iter().all(|e| e.is_object()) {
                        let types: Vec<String> = arr.iter().map(py_type_name).collect();
                        return Err(err(format!(
                            "Error when using plugin 'index_of': When a key name is provided, all list entries are required to be dictionaries, got {}",
                            list_to_and_str(&types)
                        )));
                    }
                    let mut errors: Vec<String> = vec![];
                    for (idx, entry) in arr.iter().enumerate() {
                        let map = entry.as_object().unwrap();
                        if let Some(ev) = map.get(&key_s) {
                            let r = run_test(ev, &test, value.as_ref())
                                .map_err(|m| err(format!("Error when using plugin 'index_of': {m}")))?;
                            if r {
                                res.push(idx as i64);
                            }
                        } else if fail_on_missing {
                            errors.push(format!(
                                "'{key_s}' was not found in '{}' at [{idx}]",
                                py_repr(entry)
                            ));
                        }
                    }
                    if !errors.is_empty() {
                        return Err(err(format!(
                            "Error when using plugin 'index_of': {}. fail_on_missing={fail_on_missing}",
                            list_to_and_str(&errors)
                        )));
                    }
                }
            }
            if res.len() == 1 && !wantlist {
                Ok(fj(&Value::from(res[0])))
            } else {
                Ok(fj(&Value::Array(
                    res.into_iter().map(Value::from).collect(),
                )))
            }
        },
    );

    env.add_filter("usable_range", |ip: MValue| -> Result<MValue, Error> {
        let s = match tj(&ip) {
            Value::String(s) => s,
            other => {
                return Err(err(format!(
                    "Error while using plugin 'usable_range': {}",
                    py_type_name(&other)
                )));
            }
        };
        let (addr, prefix) = parse_ip_net(&s, true).ok_or_else(|| {
            err(format!(
                "Error while using plugin 'usable_range': {s} has host bits set"
            ))
        })?;
        let (net, bcast) = net_bounds(addr, prefix);
        let v6 = addr.is_ipv6();
        let count = if v6 {
            bcast.checked_sub(net).and_then(|d| d.checked_add(1))
        } else {
            bcast.checked_sub(net).and_then(|d| d.checked_add(1))
        }
        .ok_or_else(|| err("Error while using plugin 'usable_range': network too large"))?;
        // guard against absurd allocations (real would also try to build the list)
        if count > 65536 {
            return Err(err(
                "Error while using plugin 'usable_range': network too large to expand",
            ));
        }
        let mut usable = Vec::with_capacity(count as usize);
        for i in 0..count {
            usable.push(Value::String(fmt_ip_addr(addr_from_bits(net + i, v6))));
        }
        let mut out = Map::new();
        out.insert("usable_ips".into(), Value::Array(usable));
        out.insert("number_of_ips".into(), Value::from(count as u64));
        Ok(fj(&Value::Object(out)))
    });

    env.add_filter(
        "network_in_usable",
        |value: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let ktest: Option<MValue> = kw.get("test").ok();
            let test_m = ktest.or_else(|| rest.first().cloned());
            let Some(test_m) = test_m else {
                return Err(err("network_in_usable: missing required argument: test"));
            };
            Ok(fj(&Value::Bool(network_in_usable(
                &tj(&value),
                &tj(&test_m),
            ))))
        },
    );

    env.add_filter(
        "consolidate",
        |data: MValue, kw: Kwargs| -> Result<MValue, Error> {
            let fail_missing_match_key: bool = kw.get("fail_missing_match_key").unwrap_or(true);
            let fail_missing_match_value: bool = kw.get("fail_missing_match_value").unwrap_or(true);
            let fail_duplicate: bool = kw.get("fail_duplicate").unwrap_or(true);
            let j = tj(&data);
            let sources = match &j {
                Value::Array(a) => a,
                _ => return Err(err("Error when using plugin 'consolidate': data_sources must be a list")),
            };
            type SourceRows = (String, String, Map<String, Value>, Vec<String>);
            let mut per_source: Vec<SourceRows> = vec![];
            // (source_name, match_key, data dict keyed by match value, ordered values)
            for (ds_idx, src) in sources.iter().enumerate() {
                let map = src.as_object().ok_or_else(|| {
                    err(format!(
                        "Error when using plugin 'consolidate': data source {} must be a dict",
                        ds_idx + 1
                    ))
                })?;
                let name = map
                    .get("name")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| err("Error when using plugin 'consolidate': missing 'name'"))?
                    .to_string();
                let match_key = map
                    .get("match_key")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| err("Error when using plugin 'consolidate': missing 'match_key'"))?
                    .to_string();
                let data = map
                    .get("data")
                    .and_then(|v| v.as_array())
                    .ok_or_else(|| err("Error when using plugin 'consolidate': missing 'data'"))?;
                let mut values: Vec<String> = vec![];
                let mut lookup: Map<String, Value> = Map::new();
                for (dd_idx, d) in data.iter().enumerate() {
                    let dm = d.as_object().ok_or_else(|| {
                        err(format!(
                            "Error when using plugin 'consolidate': data source {} list entry {} must be a dict",
                            ds_idx + 1,
                            dd_idx + 1
                        ))
                    })?;
                    let Some(mv) = dm.get(&match_key) else {
                        if fail_missing_match_key {
                            return Err(err(format!(
                                "Error when using plugin 'consolidate': 'fail_missing_match_key' reported missing match key '{match_key}' in data source {} in list entry {}",
                                ds_idx + 1,
                                dd_idx + 1
                            )));
                        }
                        continue;
                    };
                    let vk = match mv {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    values.push(vk.clone());
                    lookup.insert(vk, d.clone());
                }
                let mut sorted_dedup = values.clone();
                sorted_dedup.sort();
                let mut dedup = sorted_dedup.clone();
                dedup.dedup();
                if sorted_dedup != dedup && fail_duplicate {
                    return Err(err(format!(
                        "Error when using plugin 'consolidate': 'fail_duplicate' reported duplicate values in data source {}",
                        ds_idx + 1
                    )));
                }
                per_source.push((name, match_key, lookup, values));
            }
            let mut all_values: Vec<String> = vec![];
            for (_, _, _, vals) in &per_source {
                for v in vals {
                    if !all_values.contains(v) {
                        all_values.push(v.clone());
                    }
                }
            }
            if fail_missing_match_value {
                for (i, (_, _, _, vals)) in per_source.iter().enumerate() {
                    let missing: Vec<String> = all_values
                        .iter()
                        .filter(|v| !vals.contains(v))
                        .cloned()
                        .collect();
                    if !missing.is_empty() {
                        return Err(err(format!(
                            "Error when using plugin 'consolidate': 'fail_missing_match_value' reported missing match value {} in data source {}",
                            missing.join(", "),
                            i + 1
                        )));
                    }
                }
            }
            all_values.sort();
            let mut out = Map::new();
            for v in all_values {
                let mut by_source = Map::new();
                for (name, _, lookup, _) in &per_source {
                    by_source.insert(
                        name.clone(),
                        lookup.get(&v).cloned().unwrap_or_else(|| Value::Object(Map::new())),
                    );
                }
                out.insert(v, Value::Object(by_source));
            }
            Ok(fj(&Value::Object(out)))
        },
    );

    env.add_filter(
        "dict_kv",
        |value: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let kkey: Option<MValue> = kw.get("key").ok();
            let key = kkey
                .or_else(|| rest.first().cloned())
                .ok_or_else(|| err("dict_kv: missing required argument: key"))?;
            let ks = match tj(&key) {
                Value::String(s) => s,
                other => other.to_string(),
            };
            let mut m = Map::new();
            m.insert(ks, tj(&value));
            Ok(fj(&Value::Object(m)))
        },
    );

    env.add_filter(
        "from_ini",
        |obj: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let j = tj(&obj);
            let s = match j {
                Value::String(s) => s,
                other => {
                    return Err(err(format!(
                        "from_ini requires a str, got <class '{}'>",
                        py_type_name(&other)
                    )))
                }
            };
            let kdelims: Option<MValue> = kw.get("delimiters").ok();
            let delims_v = kdelims.or_else(|| rest.first().cloned());
            let delims: Vec<char> = match delims_v {
                None => vec!['=', ':'],
                Some(dv) => {
                    let dj = tj(&dv);
                    match dj {
                        Value::Array(a) => {
                            let mut cs = vec![];
                            for x in a {
                                match x {
                                    Value::String(s) => {
                                        if let Some(c) = s.chars().next() {
                                            cs.push(c);
                                        }
                                    }
                                    other => {
                                        return Err(err(format!(
                                            "from_ini's delimiters parameter must be a sequence of strings, got {}",
                                            py_repr(&Value::Array(vec![other]))
                                        )))
                                    }
                                }
                            }
                            cs
                        }
                        other => {
                            return Err(err(format!(
                                "from_ini's delimiters parameter must be a sequence, got <class '{}'>",
                                py_type_name(&other)
                            )))
                        }
                    }
                }
            };
            let parsed = parse_ini(&s, &delims).map_err(|e| {
                err(format!("from_ini failed to parse given string: {e}"))
            })?;
            Ok(fj(&Value::Object(parsed)))
        },
    );

    env.add_filter(
        "to_ini",
        |obj: MValue, kw: Kwargs| -> Result<String, Error> {
            let nes: Option<MValue> = kw.get("no_extra_spaces").ok();
            let no_extra_spaces = match nes {
                Some(v) => match tj(&v) {
                    Value::Bool(b) => b,
                    other => {
                        return Err(err(format!(
                            "no_extra_spaces must be a boolean, got <class '{}'>",
                            py_type_name(&other)
                        )));
                    }
                },
                None => false,
            };
            to_ini_string(&tj(&obj), no_extra_spaces).map_err(err)
        },
    );

    let time_filter = |unit: &'static str| {
        move |human: MValue, kw: Kwargs| -> Result<MValue, Error> {
            let s = match tj(&human) {
                Value::String(s) => s,
                other => {
                    return Err(err(format!(
                        "to_time_unit() can not interpret following string: {}",
                        other
                    )));
                }
            };
            let year: Option<f64> = kw.get("year").ok();
            let month: Option<f64> = kw.get("month").ok();
            kw.assert_all_used()?;
            let v = to_time_unit(&s, unit, year, month).map_err(err)?;
            if s == "0" {
                Ok(fj(&Value::from(0)))
            } else {
                Ok(fj(&Value::from(v)))
            }
        }
    };
    env.add_filter("to_time_unit", time_filter("ms"));
    env.add_filter("to_seconds", time_filter("s"));
    env.add_filter("to_milliseconds", time_filter("ms"));
    env.add_filter("to_minutes", time_filter("m"));
    env.add_filter("to_hours", time_filter("h"));
    env.add_filter("to_days", time_filter("d"));
    env.add_filter("to_weeks", time_filter("w"));
    env.add_filter("to_months", time_filter("mo"));
    env.add_filter("to_years", time_filter("y"));

    env.add_filter("counter", |seq: MValue| -> Result<MValue, Error> {
        let j = tj(&seq);
        let mut counts: Vec<(String, i64)> = vec![];
        let items: Vec<Value> = match j {
            Value::Array(a) => a,
            Value::String(s) => s.chars().map(|c| Value::String(c.to_string())).collect(),
            other => {
                return Err(err(format!(
                    "Argument for community.general.counter must be a sequence (string or list). {} is <class '{}'>",
                    py_repr(&other),
                    py_type_name(&other)
                )))
            }
        };
        for it in &items {
            if it.is_array() || it.is_object() {
                return Err(err(format!(
                    "community.general.counter needs a sequence with hashable elements (int, float or str) - unhashable type: '{}'",
                    py_type_name(it)
                )));
            }
            let ks = match it {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            if let Some(e) = counts.iter_mut().find(|(k, _)| *k == ks) {
                e.1 += 1;
            } else {
                counts.push((ks, 1));
            }
        }
        let mut m = Map::new();
        for (k, c) in counts {
            m.insert(k, Value::from(c));
        }
        Ok(fj(&Value::Object(m)))
    });

    env.add_filter(
        "random_mac",
        |value: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<String, Error> {
            let j = tj(&value);
            let s = match &j {
                Value::String(s) => s.clone(),
                other => {
                    return Err(err(format!(
                        "Invalid value type (<class '{}'>) for random_mac ({})",
                        py_type_name(other),
                        py_repr(other)
                    )));
                }
            };
            let value_l = s.to_lowercase();
            let items: Vec<&str> = value_l.split(':').collect();
            if items.len() > 5 {
                return Err(err(format!(
                    "Invalid value ({value_l}) for random_mac: 5 colon(:) separated items max"
                )));
            }
            let mut errs: Vec<String> = vec![];
            let hexa = regex::Regex::new("[a-f0-9]{2}").unwrap();
            for mac in &items {
                if mac.is_empty() {
                    errs.push("empty item".into());
                    continue;
                }
                if !hexa.is_match(mac) {
                    errs.push(format!("{mac} not hexa byte"));
                }
            }
            if !errs.is_empty() {
                return Err(err(format!(
                    "Invalid value ({value_l}) for random_mac: {}",
                    errs.join(",")
                )));
            }
            let kseed: Option<MValue> = kw.get("seed").ok();
            let seed_m = kseed.or_else(|| rest.first().cloned());
            let v: u64 = match seed_m {
                Some(seed) => {
                    let mut r = crate::filters2::seeded(&seed);
                    let lo: u64 = 68_719_476_736;
                    let hi: u64 = 1_099_511_627_775;
                    lo + r.randbelow(hi - lo + 1)
                }
                None => {
                    use rand::RngExt;
                    rand::rng().random_range(68_719_476_736u64..=1_099_511_627_775u64)
                }
            };
            let remain = 2 * (6 - items.len());
            let hexs = format!("{v:x}");
            let rnd: String = hexs.chars().take(remain).collect();
            let mut tail = String::new();
            let mut i = 0;
            while i < rnd.len() {
                tail.push(':');
                tail.push(rnd.as_bytes()[i] as char);
                if i + 1 < rnd.len() {
                    tail.push(rnd.as_bytes()[i + 1] as char);
                }
                i += 2;
            }
            Ok(format!("{value_l}{tail}"))
        },
    );

    env.add_filter(
        "hashids_encode",
        |nums: MValue, args: Rest<MValue>, kw: Kwargs| -> Result<String, Error> {
            let h = hashids_from_kw(&args, &kw, true)?;
            let j = tj(&nums);
            let vals: Vec<Value> = match j {
                Value::Array(a) => a,
                Value::Null => vec![],
                o => vec![o],
            };
            let mut nums_u: Vec<u64> = vec![];
            for v in vals {
                match v.as_i64() {
                    Some(n) if n >= 0 => nums_u.push(n as u64),
                    Some(_) => return Ok(String::new()),
                    None => return Ok(String::new()),
                }
            }
            Ok(h.encode(&nums_u))
        },
    );
    env.add_filter(
        "hashids_decode",
        |hashid: MValue, args: Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let h = hashids_from_kw(&args, &kw, true)?;
            let j = tj(&hashid);
            let Value::String(s) = j else {
                return Ok(MValue::from(Vec::<u64>::new()));
            };
            let nums = h.decode(&s);
            Ok(fj(&Value::Array(
                nums.into_iter().map(Value::from).collect(),
            )))
        },
    );
    env.add_filter(
        "to_prettytable",
        |data: MValue, args: Rest<MValue>, kw: Kwargs| -> Result<String, Error> {
            let j = tj(&data);
            let items = match &j {
                Value::Array(a) => a.clone(),
                _ => {
                    return Err(err(format!(
                        "Expected a list of dictionaries, got a {}",
                        py_type_name(&j)
                    )));
                }
            };
            for item in &items {
                if !item.is_object() {
                    return Err(err(format!(
                        "Expected all items in the list to be dictionaries, got a {}",
                        py_type_name(item)
                    )));
                }
            }
            let kw_order = parse_kw_string_list(&kw, "column_order")?;
            if !args.is_empty() && kw_order.is_some() {
                return Err(err(
                    "Cannot use both positional arguments and the 'column_order' keyword argument",
                ));
            }
            let order = if !args.is_empty() {
                let mut v = Vec::with_capacity(args.len());
                for a in args.iter() {
                    let j = tj(a);
                    if let Value::String(s) = j {
                        v.push(s);
                    } else {
                        return Err(err(format!(
                            "Expected a string for column name, got a {}",
                            py_type_name(&j)
                        )));
                    }
                }
                Some(v)
            } else {
                kw_order
            };
            let headers = parse_kw_string_list(&kw, "header_names")?;
            let aligns = parse_alignments(&kw)?;
            for k in kw.args() {
                if !matches!(k, "column_order" | "header_names" | "column_alignments") {
                    return Err(err(format!(
                        "Unknown parameter(s) for to_prettytable filter: {k}"
                    )));
                }
            }
            prettytable_render(&items, order.as_deref(), headers.as_deref(), &aligns)
        },
    );
    env.add_filter(
        "unicode_normalize",
        |data: MValue, rest: Rest<MValue>, kw: Kwargs| -> Result<String, Error> {
            let j = tj(&data);
            let s = match j {
                Value::String(s) => s,
                other => {
                    return Err(err(format!(
                        "{} is not a valid input type",
                        py_type_name(&other)
                    )));
                }
            };
            let kform: Option<String> = kw.get("form").ok();
            let form = kform
                .or_else(|| rest.first().map(|v| v.to_string()))
                .unwrap_or_else(|| "NFC".into());
            unicode_normalize_str(&s, &form).map_err(err)
        },
    );
}
