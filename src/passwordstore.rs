//! Native `community.general.passwordstore` lookup (pass / gopass backends).
use rand::RngExt;
use serde_json::{Map, Value};
use std::io::Write;
use std::process::{Command, Stdio};

type Terms = Vec<Value>;

fn py_cmd(args: &[String]) -> String {
    format!(
        "[{}]",
        args.iter()
            .map(|a| format!("'{a}'"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

struct Out {
    rc: i32,
    stdout: String,
    stderr: String,
}

fn run(
    cmd: &str,
    args: &[String],
    input: Option<&str>,
    envs: &[(String, String)],
) -> Result<Out, String> {
    let mut c = Command::new(cmd);
    c.args(args)
        .env("LANGUAGE", "C")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (k, v) in envs {
        c.env(k, v);
    }
    let mut child = c.spawn().map_err(|e| format!("executing {cmd}: {e}"))?;
    if let Some(text) = input
        && let Some(mut stdin) = child.stdin.take()
    {
        let _ = stdin.write_all(text.as_bytes());
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    Ok(Out {
        rc: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    })
}

fn called_error(rc: i32, args: &[String], output: &str) -> String {
    format!(
        "exit code {rc} while running {}. Error output: {output}",
        py_cmd(args)
    )
}

fn run_error(o: &Out, args: &[String]) -> String {
    called_error(o.rc, args, &format!("{}{}", o.stdout, o.stderr))
}

fn opt_bool(v: Option<&Value>, default: bool) -> Result<bool, String> {
    match v {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(Value::String(s)) => match s.trim().to_lowercase().as_str() {
            "true" | "yes" | "on" | "1" => Ok(true),
            "false" | "no" | "off" | "0" => Ok(false),
            _ => Err(format!("{s} is not a valid boolean")),
        },
        Some(Value::Number(n)) => Ok(n.as_f64().unwrap_or(0.0) != 0.0),
        _ => Err("not a valid boolean".into()),
    }
}

fn opt_str(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(other) => Some(other.to_string()),
    }
}

fn random_password(len: usize, nosymbols: bool) -> String {
    const SYMS: &str = ".,:-_";
    let chars: Vec<char> = if nosymbols {
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789"
            .chars()
            .collect()
    } else {
        format!("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789{SYMS}")
            .chars()
            .collect()
    };
    let mut r = rand::rng();
    (0..len)
        .map(|_| chars[r.random_range(0..chars.len())])
        .collect()
}

fn date_now() -> String {
    let o = Command::new("date").arg("+%d/%m/%Y %H:%M:%S").output();
    o.map(|x| String::from_utf8_lossy(&x.stdout).trim().to_string())
        .unwrap_or_default()
}

pub fn lookup(args: &[Value], kw: &Map<String, Value>) -> Result<Terms, String> {
    if kw.contains_key("_terms") {
        return Err("The '_terms' keyword argument is not supported, you must provide terms as positional arguments: use lookup('community.general.passwordstore', arg1, arg2) instead of lookup('community.general.passwordstore', _terms=[arg1, arg2])".into());
    }
    let backend = opt_str(kw.get("backend"))
        .or_else(|| std::env::var("PASSWORDSTORE_BACKEND").ok())
        .unwrap_or_else(|| "pass".into());
    if !matches!(backend.as_str(), "pass" | "gopass") {
        return Err(format!("{backend} is not a valid backend"));
    }
    let lock = opt_str(kw.get("lock")).unwrap_or_else(|| "write".into());
    if !matches!(lock.as_str(), "none" | "write" | "readwrite") {
        return Err(format!("{lock} is not a valid lock"));
    }
    let locktimeout = opt_str(kw.get("locktimeout")).unwrap_or_else(|| "15m".into());
    let re = regex::Regex::new(r"^[0-9]+[smh]$").unwrap();
    if !re.is_match(&locktimeout) {
        return Err(format!(
            "{locktimeout} is not a correct value for locktimeout"
        ));
    }
    let _ = locktimeout;
    let mut home = std::env::var("HOME").unwrap_or_default();
    if home.is_empty() {
        home = ".".into();
    }
    let mut directory = opt_str(kw.get("directory"))
        .or_else(|| std::env::var("PASSWORD_STORE_DIR").ok())
        .unwrap_or_else(|| {
            if backend == "gopass" {
                format!("{home}/.local/share/gopass/stores/root")
            } else {
                format!("{home}/.password-store")
            }
        });
    if backend == "gopass"
        && opt_str(kw.get("directory")).is_none()
        && std::env::var("PASSWORD_STORE_DIR").is_err()
    {
        // gopass config.yml path (simple scalar parser)
        let cfg = format!("{home}/.config/gopass/config.yml");
        if let Ok(text) = std::fs::read_to_string(cfg)
            && let Ok(serde_yaml::Value::Mapping(m)) =
                serde_yaml::from_str::<serde_yaml::Value>(&text)
            && let Some(serde_yaml::Value::String(p)) =
                m.get(serde_yaml::Value::String("path".into()))
        {
            directory = p.clone();
        }
    }

    let is_real_pass = || -> Result<bool, String> {
        let a = vec!["--version".to_string()];
        let o = run(&backend, &a, None, &[])?;
        if o.rc != 0 {
            return Err(called_error(o.rc, &a, &format!("{}{}", o.stdout, o.stderr)));
        }
        Ok(o.stdout
            .contains("pass: the standard unix password manager"))
    };

    // Environment handed to the backend, mirroring the plugin's setup().
    let mut env: Vec<(String, String)> = vec![];
    if backend == "gopass" {
        env.push(("GOPASS_NO_REMINDER".into(), "YES".into()));
    } else if std::path::Path::new(&directory).is_dir() {
        env.push(("PASSWORD_STORE_DIR".into(), directory.clone()));
    } else if is_real_pass()? {
        return Err(format!(
            "Passwordstore directory '{directory}' does not exist"
        ));
    }
    if let Some(u) = opt_str(kw.get("umask")) {
        if u.chars().count() != 3 {
            return Err("Passwordstore umask must have a length of 3.".into());
        }
        let first = u.chars().next().unwrap_or('0');
        if !first.is_ascii_digit() || first > '3' {
            return Err("Passwordstore umask not allowed (password not user readable).".into());
        }
        env.push(("PASSWORD_STORE_UMASK".into(), u));
    }

    let mut out = vec![];
    for term in args {
        let mut parts = term_to_string(term)
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        if parts.is_empty() {
            continue;
        }
        let passname = parts.remove(0);
        let mut inline: Map<String, Value> = Map::new();
        for p in parts {
            let Some((k, v)) = p.split_once('=') else {
                return Err(format!("need an '=' separated key=value, got: {p}"));
            };
            if !matches!(
                k,
                "subkey"
                    | "directory"
                    | "create"
                    | "returnall"
                    | "keep_trailing_newline"
                    | "overwrite"
                    | "nosymbols"
                    | "userpass"
                    | "length"
                    | "backup"
                    | "missing"
                    | "umask"
                    | "timestamp"
                    | "preserve"
                    | "missing_subkey"
            ) {
                return Err(format!("{k} not in paramvals"));
            }
            inline.insert(k.to_string(), Value::String(v.to_string()));
        }
        let g = |k: &str| inline.get(k).or_else(|| kw.get(k));
        let create = opt_bool(g("create"), false)?;
        let overwrite = opt_bool(g("overwrite"), false)?;
        let returnall = opt_bool(g("returnall"), false)?;
        let keep_nl = opt_bool(g("keep_trailing_newline"), false)?;
        let backup = opt_bool(g("backup"), false)?;
        let nosymbols = opt_bool(g("nosymbols"), false)?;
        let timestamp = opt_bool(g("timestamp"), true)?;
        let preserve = opt_bool(g("preserve"), true)?;
        let subkey = opt_str(g("subkey")).unwrap_or_else(|| "password".into());
        let userpass = opt_str(g("userpass")).unwrap_or_default();
        let missing = opt_str(g("missing")).unwrap_or_else(|| "error".into());
        let missing_subkey = opt_str(g("missing_subkey")).unwrap_or_else(|| "empty".into());
        if !userpass.is_empty() {
            crate::secrets::register_secret(&userpass);
        }
        let mut missing = missing;
        if create {
            missing = "create".into();
        }
        if !matches!(missing.as_str(), "error" | "warn" | "create" | "empty") {
            return Err(format!("{missing} is not a valid option for missing"));
        }
        if !matches!(missing_subkey.as_str(), "error" | "warn" | "empty") {
            return Err(format!(
                "{missing_subkey} is not a valid option for missing_subkey"
            ));
        }
        let length = match g("length") {
            None | Some(Value::Null) => 16usize,
            Some(Value::Number(n)) => n.as_u64().unwrap_or(16) as usize,
            Some(Value::String(s)) => s
                .parse::<usize>()
                .map_err(|_| format!("{s} is not a correct value for length"))?,
            _ => 16,
        };
        let mut dir = directory.clone();
        if let Some(d) = opt_str(g("directory")) {
            dir = d;
            if !std::path::Path::new(&dir).is_dir() {
                if is_real_pass()? {
                    return Err(format!("Passwordstore directory '{dir}' does not exist"));
                }
            } else {
                env.retain(|(k, _)| k != "PASSWORD_STORE_DIR");
                env.push(("PASSWORD_STORE_DIR".into(), dir.clone()));
            }
        }
        let be = backend.clone();

        // check_pass
        let show_args = vec!["show".to_string(), passname.clone()];
        let show = run(&be, &show_args, None, &env)?;
        let mut passoutput: Vec<String> = vec![];
        let mut had_nl = false;
        let mut pass_found = false;
        if show.rc == 0 {
            let raw = show.stdout.clone();
            had_nl = raw.ends_with('\n');
            passoutput = raw.lines().map(String::from).collect();
            let has_gpg = std::path::Path::new(&dir)
                .join(format!("{passname}.gpg"))
                .is_file();
            if has_gpg || be != "pass" || !is_real_pass()? {
                pass_found = true;
            }
        } else {
            let output = format!("{}{}", show.stdout, show.stderr);
            let has_missing = output.contains("not in the password store");
            if !has_missing {
                return Err(called_error(show.rc, &show_args, &output));
            }
            if missing == "error" {
                return Err(format!(
                    "passwordstore: passname {passname} not found and missing=error is set"
                ));
            }
            if missing == "warn" {
                eprintln!("[WARNING]: passwordstore: passname {passname} not found");
            }
        }
        let password = passoutput.first().cloned().unwrap_or_default();
        let mut passdict: Map<String, Value> = Map::new();
        if passoutput.len() > 1 {
            let rest = passoutput[1..].join("\n");
            if let Ok(parsed) = serde_yaml::from_str::<serde_yaml::Value>(&rest)
                && let Ok(Value::Object(m)) = serde_json::to_value(parsed)
            {
                passdict = m;
            } else {
                for line in &passoutput[1..] {
                    if let Some((n, v)) = line.split_once(':') {
                        passdict.insert(n.trim().to_string(), Value::String(v.trim().to_string()));
                    }
                }
            }
        }
        if pass_found {
            // subkey+missing=create on an existing pass with missing subkey triggers update
            let need_subkey_create = subkey != "password"
                && !passdict
                    .get(&subkey)
                    .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
                && missing == "create";
            if overwrite || need_subkey_create {
                let newpass = if userpass.is_empty() {
                    random_password(length, nosymbols)
                } else {
                    userpass.clone()
                };
                let dt = date_now();
                let msg = if subkey != "password" {
                    let mut lines = passoutput.clone();
                    let keyline = format!("{subkey}: {newpass}");
                    let mut found = false;
                    for l in &mut lines {
                        if l.starts_with(&format!("{subkey}: ")) {
                            *l = keyline.clone();
                            found = true;
                        }
                    }
                    if !found {
                        if lines.len() >= 2 {
                            lines.insert(2, keyline);
                        } else {
                            lines.push(keyline);
                        }
                    }
                    if timestamp && backup {
                        let old = passdict.get(&subkey).map(py_str).unwrap_or_default();
                        if !old.is_empty() && old != newpass {
                            lines.push(format!(
                                "lookup_pass: old subkey '{subkey}' password was {old} (Updated on {dt})\n"
                            ));
                        }
                    }
                    lines.join("\n")
                } else {
                    let mut m = newpass.clone();
                    if preserve || timestamp {
                        m.push('\n');
                        if preserve && passoutput.len() > 1 {
                            m.push_str(&passoutput[1..].join("\n"));
                            m.push('\n');
                        }
                        if timestamp && backup {
                            m.push_str(&format!(
                                "lookup_pass: old password was {password} (Updated on {dt})\n"
                            ));
                        }
                    }
                    m
                };
                let ins = vec![
                    "insert".to_string(),
                    "-f".to_string(),
                    "-m".to_string(),
                    passname.clone(),
                ];
                let o = run(&be, &ins, Some(&msg), &env)?;
                if o.rc != 0 {
                    return Err(run_error(&o, &ins));
                }
                out.push(Value::String(newpass));
            } else if returnall {
                let mut s = passoutput.join("\n");
                if keep_nl && had_nl {
                    s.push('\n');
                }
                out.push(Value::String(s));
            } else if subkey == "password" {
                out.push(Value::String(password));
            } else if let Some(v) = passdict.get(&subkey) {
                out.push(v.clone());
            } else {
                if missing_subkey == "error" {
                    return Err(format!(
                        "passwordstore: subkey {subkey} for passname {passname} not found and missing_subkey=error is set"
                    ));
                }
                if missing_subkey == "warn" {
                    eprintln!(
                        "[WARNING]: passwordstore: subkey {subkey} for passname {passname} not found"
                    );
                }
                out.push(Value::Null);
            }
        } else if missing == "create" {
            let newpass = if userpass.is_empty() {
                random_password(length, nosymbols)
            } else {
                userpass.clone()
            };
            let dt = date_now();
            let mut msg = if subkey != "password" {
                format!("\n\n{subkey}: {newpass}")
            } else {
                newpass.clone()
            };
            if timestamp {
                msg.push_str(&format!(
                    "\nlookup_pass: First generated by ansible on {dt}\n"
                ));
            }
            let ins = vec![
                "insert".to_string(),
                "-f".to_string(),
                "-m".to_string(),
                passname.clone(),
            ];
            let o = run(&be, &ins, Some(&msg), &env)?;
            if o.rc != 0 {
                return Err(run_error(&o, &ins));
            }
            out.push(Value::String(newpass));
        } else {
            out.push(Value::Null);
        }
    }
    Ok(out)
}

fn term_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        o => o.to_string(),
    }
}

fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
        Value::Number(n) => n.to_string(),
        o => o.to_string(),
    }
}
