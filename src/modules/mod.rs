//! Built-in modules.
mod command;
mod containers;
mod control;
mod dnf;
mod extra2;
mod facts;
mod files;
mod legacy;
mod net;
mod pkg;
mod postgres;
mod specs;
mod storage;
pub mod supported;
mod system;
#[allow(unused_imports)]
pub(crate) use command::*;
#[allow(unused_imports)]
pub(crate) use containers::*;
#[allow(unused_imports)]
pub(crate) use control::*;
#[allow(unused_imports)]
pub(crate) use dnf::*;
#[allow(unused_imports)]
pub(crate) use extra2::*;
#[allow(unused_imports)]
pub(crate) use facts::*;
#[allow(unused_imports)]
pub(crate) use files::*;
#[allow(unused_imports)]
pub(crate) use legacy::*;
#[allow(unused_imports)]
pub(crate) use net::*;
#[allow(unused_imports)]
pub(crate) use pkg::*;
#[allow(unused_imports)]
pub(crate) use postgres::*;
#[allow(unused_imports)]
pub(crate) use storage::*;
#[allow(unused_imports)]
pub(crate) use system::*;

use crate::conn::Conn;
use crate::playbook::loose_bool;
use crate::template::{Templar, Vars, shell_quote as q};
use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub const OMIT: &str = "__omit_place_holder__";

pub fn strip_omit(v: Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(
            o.into_iter()
                .filter(|(_, x)| x.as_str() != Some(OMIT))
                .map(|(k, x)| (k, strip_omit(x)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(
            a.into_iter()
                .filter(|x| x.as_str() != Some(OMIT))
                .map(strip_omit)
                .collect(),
        ),
        o => o,
    }
}

pub type Res = Map<String, Value>;
pub type Args = Map<String, Value>;

pub struct Ctx<'a> {
    pub host: &'a str,
    pub conn: &'a Conn,
    pub vars: &'a Vars,
    pub templar: &'a Templar,
    pub check: bool,
    pub diff: bool,
    pub dir: &'a Path,
    pub play_dir: &'a Path,
    /// interpreter path chosen by interpreter discovery (None = platform default)
    pub python: Option<&'a str>,
}

pub(crate) fn st(a: &Args, k: &str) -> Option<String> {
    a.get(k).and_then(|v| match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    })
}
pub(crate) fn st_any(a: &Args, ks: &[&str]) -> Option<String> {
    ks.iter().find_map(|k| st(a, k))
}
pub(crate) fn bo(a: &Args, k: &str, d: bool) -> bool {
    a.get(k).and_then(loose_bool).unwrap_or(d)
}
pub(crate) fn list(a: &Args, k: &str) -> Vec<String> {
    match a.get(k) {
        Some(Value::Array(v)) => v
            .iter()
            .map(|x| {
                x.as_str()
                    .map(String::from)
                    .unwrap_or_else(|| x.to_string())
            })
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .map(|x| x.trim().to_string())
            .filter(|x| !x.is_empty())
            .collect(),
        _ => vec![],
    }
}
pub(crate) fn res(changed: bool) -> Res {
    let mut r = Map::new();
    r.insert("changed".into(), changed.into());
    r
}
pub(crate) fn fail(msg: impl Into<String>) -> Res {
    let mut r = res(false);
    r.insert("failed".into(), true.into());
    r.insert("msg".into(), Value::String(msg.into()));
    r
}
pub(crate) fn lines(s: &str) -> Value {
    Value::Array(s.lines().map(|l| Value::String(l.to_string())).collect())
}

pub fn find_src(ctx: &Ctx, kind: &str, name: &str) -> Result<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() {
        return Ok(p.to_path_buf());
    }
    let cands = [
        ctx.dir.join(kind).join(name),
        ctx.dir.join(name),
        ctx.play_dir.join(kind).join(name),
        ctx.play_dir.join(name),
        PathBuf::from(name),
    ];
    cands.iter().find(|c| c.exists()).cloned().ok_or_else(|| {
        // absolute form: canonicalise the deepest existing ancestor, keep the rest as written
        let canon = |p: &PathBuf| {
            let abs = std::path::absolute(p).unwrap_or_else(|_| p.clone());
            let mut tail = PathBuf::new();
            let mut cur = abs.clone();
            loop {
                if let Ok(c) = std::fs::canonicalize(&cur) {
                    return if tail.as_os_str().is_empty() {
                        c
                    } else {
                        c.join(tail)
                    };
                }
                match (cur.file_name().map(|n| n.to_os_string()), cur.parent()) {
                    (Some(n), Some(par)) => {
                        tail = if tail.as_os_str().is_empty() {
                            PathBuf::from(&n)
                        } else {
                            Path::new(&n).join(&tail)
                        };
                        cur = par.to_path_buf();
                    }
                    _ => return abs,
                }
            }
        };
        // variable files are looked up as written (no `vars/` sub-directory in the message)
        let shown: Vec<&PathBuf> = if kind == "vars" {
            vec![&cands[1], &cands[3]]
        } else {
            cands[..4].iter().collect()
        };
        let searched: Vec<String> = shown
            .iter()
            .map(|p| format!("\n\t{}", canon(p).display()))
            .collect();
        // copy-like actions wrap the error, template reports it as is
        let prefix = if kind == "files" {
            "Unexpected AnsibleActionFail error: "
        } else {
            ""
        };
        anyhow!(
            "{prefix}Could not find or access '{name}'\nSearched in:{} on the Ansible Controller.",
            searched.concat()
        )
    })
}

/// One documented module option (generated from ansible-doc, see `specs.rs`).
pub struct SpecOpt {
    pub n: &'static str,
    pub aliases: &'static [&'static str],
    pub required: bool,
    pub choices: &'static [&'static str],
    /// Ansible argument type (`str`/`bool`/`int`/`float`/`list`/`dict`/`path`), used
    /// by the type-validation pass in `validate_args`. Captured from `ansible-doc`.
    pub t: &'static str,
}

/// Documented option set of an `ansible.builtin` module.
pub struct Spec {
    pub module: &'static str,
    pub free_form: bool,
    /// Internal (underscore-prefixed) arguments the module's runtime `argument_spec`
    /// actually contains (`_diff_peek`, `_original_basename`). Ansible lists these in
    /// the "Supported parameters" message only for modules whose spec has them; the
    /// docs never mention them, so this is captured from the module source at gen time.
    pub internal: &'static [&'static str],
    pub opts: &'static [SpecOpt],
}

/// Modules that take arbitrary keyword arguments.
const OPEN_ARGS: &[&str] = &["set_fact", "add_host", "include_vars", "set_stats", "meta"];

/// Private marker set by module functions that short-circuit without executing
/// the underlying module (e.g. copy/template with `force: false` over an
/// existing destination, which the real action plugin answers on the
/// controller). The runner consumes it: such results carry no
/// `ansible_parsed`, matching ansible-core 2.22.
pub(crate) const NO_PARSED_MARKER: &str = "_ansible_no_parsed";

/// Documented options that are accepted but intentionally have no effect here.
/// Every entry is a measured no-op on Linux/macOS (see COMPATIBILITY.md, workstream C);
/// options with observable behaviour (armor, read_whole_file, local_follow,
/// hash_behaviour, ignore_unknown_extensions, get_selinux_context,
/// expand_argument_vars, quiet, key_value) are implemented in their modules.
#[allow(dead_code)]
pub const NOOP_OPTS: &[&str] = &[
    // apt.auto_install_module_deps, dnf5.auto_install_module_deps,
    // apt_repository.install_python_apt, deb822_repository.install_python_debian:
    // bootstrap ansible's own python dependencies on the managed host; ransible
    // modules are native, so there is nothing to bootstrap (playbook results identical).
    "auto_install_module_deps",
    "install_python_apt",
    "install_python_debian",
    // user.authorization (Illumos/Solaris only) and user.login_class (BSD only):
    // documented as "does nothing" on other platforms; no-op on Linux/macOS = parity.
    "authorization",
    "login_class",
    // set_fact.key_value: the `key=value' notation is parsed by the playbook
    // parser (stats_groupby probe), not by the module.
    "key_value",
    // gather_facts.parallel and unarchive.io_buffer_size: performance knobs,
    // results are identical either way.
    "parallel",
    "io_buffer_size",
    // pause.echo / expect.echo: control interactive keyboard/response echoing,
    // never affect the result payload.
    "echo",
];

/// Internal keys Ansible always allows.
const INTERNAL_ARGS: &[&str] = &[
    "_raw_params",
    "_uses_shell",
    "_diff_peek",
    "_original_basename",
    "cacheable",
];

/// Python's `boolean()` truthy/falsey sets (ansible `module_utils/parsing/convert_bool.py`).
/// Real ansible renders the "Valid booleans include" list in set-iteration order, which is
/// not deterministic across runs; ransible emits this fixed order (documented divergence).
const BOOLEANS_TRUE: &[&str] = &["y", "yes", "on", "1", "true", "t"];
const BOOLEANS_FALSE: &[&str] = &["n", "no", "off", "0", "false", "f"];

/// Python type name of a JSON value, for the "is of type X" part of the message.
fn native_type_name(v: &Value) -> &'static str {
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

/// Render Ansible's argument-type conversion failure for one option, or None when the
/// value coerces cleanly. Mirrors `_validate_argument_types` + `boolean()`/int/float.
fn type_error(name: &str, want: &str, v: &Value) -> Option<String> {
    let native = native_type_name(v);
    let prefix =
        format!("argument '{name}' is of type {native} and we were unable to convert to {want}");
    match want {
        "bool" => {
            // bools coerce from bool/int/float and the boolean strings; anything else fails
            match v {
                Value::Bool(_) => None,
                Value::Number(n) => {
                    if n.as_f64() == Some(0.0) || n.as_f64() == Some(1.0) {
                        None
                    } else {
                        Some(format!(
                            "{prefix}: The value '{}' is not a valid boolean. Valid booleans include: {}",
                            py_num(n),
                            bool_list()
                        ))
                    }
                }
                Value::String(s) => {
                    let l = s.to_lowercase();
                    if BOOLEANS_TRUE.contains(&l.as_str()) || BOOLEANS_FALSE.contains(&l.as_str()) {
                        None
                    } else {
                        Some(format!(
                            "{prefix}: The value '{s}' is not a valid boolean. Valid booleans include: {}",
                            bool_list()
                        ))
                    }
                }
                // list/dict/null cannot be converted to bool
                other => Some(format!(
                    "{prefix}: <class '{}'> cannot be converted to a bool",
                    py_class(other)
                )),
            }
        }
        "int" | "float" => {
            // numbers coerce; numeric strings coerce; everything else fails
            match v {
                Value::Number(_) => None,
                Value::Bool(_) => None,
                Value::String(s) => {
                    let ok = if want == "int" {
                        s.trim().parse::<i64>().is_ok()
                    } else {
                        s.trim().parse::<f64>().is_ok()
                    };
                    if ok {
                        None
                    } else {
                        Some(format!(
                            "{prefix}: \"'{s}'\" cannot be converted to an {want}"
                        ))
                    }
                }
                other => Some(format!(
                    "{prefix}: \"{}\" cannot be converted to an {want}",
                    py_repr(other)
                )),
            }
        }
        _ => None,
    }
}

/// The fixed-order "Valid booleans include" list (real ansible's order is a Python set
/// iteration and varies per run; see the note on BOOLEANS_TRUE).
fn bool_list() -> String {
    let mut items: Vec<String> = Vec::new();
    for b in ["0", "1"] {
        items.push(b.to_string());
    }
    for b in BOOLEANS_TRUE.iter().chain(BOOLEANS_FALSE.iter()) {
        items.push(format!("'{b}'"));
    }
    items.join(", ")
}

/// Python `repr` of a JSON number as it appears in error messages (ints without `.0`).
fn py_num(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        i.to_string()
    } else if let Some(u) = n.as_u64() {
        u.to_string()
    } else {
        n.as_f64().map(|f| f.to_string()).unwrap_or_default()
    }
}

/// Python class name for the "<class 'x'> cannot be converted" message.
fn py_class(v: &Value) -> &'static str {
    match v {
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
        Value::Null => "NoneType",
        _ => "object",
    }
}

/// Python repr of a non-string value for the int/float conversion message.
fn py_repr(v: &Value) -> String {
    match v {
        Value::Array(_) => "[]".into(),
        Value::Object(_) => "{}".into(),
        Value::Null => "None".into(),
        other => other.to_string(),
    }
}

/// Register module `no_log` option values as display secrets (ansible-core
/// 2.22 raises them as secrets via `_ansible_new_secrets`; the result keeps the
/// real values while callbacks display `$REDACTED$`).
fn register_no_log_secrets(module: &str, a: &Args) {
    let short = module.rsplit('.').next().unwrap_or(module);
    // The copy action plugin strips `content` before invoking the module, so
    // real Ansible never registers it as a module no_log value.
    if short == "copy" {
        return;
    }
    let Some(spec) = specs::SPECS.iter().find(|s| s.module == short) else {
        return;
    };
    for &(m, opt_name) in specs::NO_LOG_OPTS {
        if m != short {
            continue;
        }
        let Some(opt) = spec.opts.iter().find(|o| o.n == opt_name) else {
            continue;
        };
        for key in std::iter::once(opt.n).chain(opt.aliases.iter().copied()) {
            let key = key.replace('-', "_");
            if let Some(v) = a.get(&key) {
                let mut values = Vec::new();
                collect_secret_values(v, &mut values);
                for s in values {
                    crate::secrets::register_secret(&s);
                }
            }
        }
    }
}

fn collect_secret_values(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) if !s.is_empty() => out.push(s.clone()),
        Value::Array(items) => {
            for item in items {
                collect_secret_values(item, out);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_secret_values(item, out);
            }
        }
        Value::Number(n) => out.push(n.to_string()),
        _ => {}
    }
}

/// Ansible-style argument validation (unknown options, required options, choices).
/// Returns the failure message, or None when the arguments are fine.
pub fn validate_args(module: &str, a: &Args) -> Option<String> {
    let short = module.rsplit('.').next().unwrap_or(module);
    if OPEN_ARGS.contains(&short) {
        return None;
    }
    let spec = specs::SPECS.iter().find(|s| s.module == short)?;
    // `shell` runs the command module's argument spec. `template` renders to a temp
    // file and delegates to the copy action plugin, so its argument spec is copy's
    // (the delegated validation reports `(ansible.legacy.copy)`); template's own jinja
    // options are added on top (see TEMPLATE_OWN_OPTS in the type-validation pass).
    let extra = match short {
        "shell" => specs::SPECS.iter().find(|s| s.module == "command"),
        "template" => specs::SPECS.iter().find(|s| s.module == "copy"),
        _ => None,
    };
    let norm = |s: &str| s.replace('-', "_");
    let find = |k: &str| {
        let k = norm(k);
        spec.opts
            .iter()
            .chain(extra.iter().flat_map(|e| e.opts.iter()))
            .find(|o| o.n == k || o.aliases.iter().any(|al| norm(al) == k))
    };
    // Ansible collects every validation error and reports the FIRST one appended
    // (`ValidationResult.msg` = `errors[0]`). The append order in
    // `ArgumentSpecValidator.validate` is: required arguments, then argument values
    // (choices/types), then unsupported parameters. So a task with both a missing
    // required option and an unknown option fails with the missing-required message.
    let present = |o: &SpecOpt| {
        a.contains_key(o.n)
            || o.aliases
                .iter()
                .any(|al| a.contains_key(*al) || a.contains_key(&norm(al)))
    };
    let mut missing: Vec<&str> = spec
        .opts
        .iter()
        .filter(|o| o.required && !present(o))
        .map(|o| o.n)
        .collect();
    if spec.free_form && a.contains_key("_raw_params") {
        missing.clear();
    }
    if !missing.is_empty() {
        missing.sort();
        return Some(format!(
            "missing required arguments: {}",
            missing.join(", ")
        ));
    }
    for o in spec.opts {
        if o.choices.is_empty() {
            continue;
        }
        let v = std::iter::once(o.n)
            .chain(o.aliases.iter().copied())
            .find_map(|k| a.get(k).or_else(|| a.get(&norm(k))));
        if let Some(Value::String(v)) = v
            && !v.contains("{{")
            && !o.choices.contains(&v.as_str())
        {
            let mut c: Vec<&str> = o.choices.to_vec();
            c.sort();
            return Some(format!(
                "value of {} must be one of: {}, got: {}",
                o.n,
                c.join(", "),
                v
            ));
        }
    }
    // Ansible coerces/validates each argument's type (`_validate_argument_types`) and
    // reports the first failure as
    //   argument '<name>' is of type <native> and we were unable to convert to <want>: <why>
    // The bool message's "Valid booleans include: ..." tail is a Python set iteration
    // order and is therefore NOT deterministic in real ansible; ransible emits a fixed
    // order (documented divergence). `str`/`path`/`list`/`dict` accept anything, so only
    // bool/int/float are checked. Templated values ({{ }}) are not validated.
    //
    // template's own jinja options are excluded: its action plugin coerces them with
    // `boolean(strict=False)` / `ensure_type` (non-strict — `maybe` -> False, scalars ->
    // str), so a strict type error would be wrong. They are consumed before the module
    // runs and never reach `_validate_argument_types`.
    const TEMPLATE_OWN_OPTS: &[&str] = &[
        "trim_blocks",
        "lstrip_blocks",
        "follow",
        "newline_sequence",
        "variable_start_string",
        "variable_end_string",
        "block_start_string",
        "block_end_string",
        "comment_start_string",
        "comment_end_string",
        "output_encoding",
    ];
    for o in spec.opts {
        if !matches!(o.t, "bool" | "int" | "float") {
            continue;
        }
        if short == "template" && TEMPLATE_OWN_OPTS.contains(&o.n) {
            continue;
        }
        let v = std::iter::once(o.n)
            .chain(o.aliases.iter().copied())
            .find_map(|k| a.get(k).or_else(|| a.get(&norm(k))));
        let Some(v) = v else { continue };
        if v.is_null() {
            continue;
        }
        if let Some(e) = type_error(o.n, o.t, v) {
            return Some(e);
        }
    }
    let mut unknown: Vec<&str> = a
        .keys()
        .map(|k| k.as_str())
        .filter(|k| !k.starts_with("_ansible_") && !INTERNAL_ARGS.contains(k) && find(k).is_none())
        .collect();
    if !unknown.is_empty() {
        unknown.sort();
        let mut sup: Vec<String> = Vec::new();
        if spec.free_form {
            sup.push("_raw_params".into());
            if matches!(short, "command" | "shell") {
                sup.push("_uses_shell".into());
            }
        }
        // Internal args only appear in the supported list for modules whose runtime
        // argument_spec actually contains them (file: both, copy: _original_basename);
        // the docs never mention them, so this is captured at spec-generation time.
        for ia in spec.internal {
            sup.push((*ia).to_string());
        }
        let mut al: Vec<&str> = Vec::new();
        // template delegates to the copy action plugin: its "Supported parameters"
        // list and label are copy's, not template's (template's own jinja options are
        // consumed by the action plugin and never reach copy's validation, so they are
        // accepted but not listed). For every other module the list is its own spec
        // plus the `extra` spec it borrows (shell -> command).
        let (list_spec, list_label) = match short {
            "template" => (extra.unwrap(), "ansible.legacy.copy"),
            _ => (spec, short),
        };
        let borrowed: Vec<&SpecOpt> = if short == "template" {
            Vec::new()
        } else {
            extra.iter().flat_map(|e| e.opts.iter()).collect()
        };
        for o in list_spec.opts.iter().chain(borrowed.iter().copied()) {
            sup.push(o.n.to_string());
            al.extend(o.aliases.iter().copied());
        }
        // copy's internal args appear in its supported list (_original_basename)
        if short == "template"
            && let Some(cp) = extra
        {
            for ia in cp.internal {
                sup.push((*ia).to_string());
            }
        }
        sup.sort();
        al.sort();
        // Modules whose action plugin executes the module under the `ansible.legacy`
        // namespace (to allow library/ overrides without a collection search) report
        // that namespace in the validation message. Verified against real ansible's
        // `Unsupported parameters for (ansible.legacy.X)` wording.
        let label = if matches!(
            list_label,
            "command" | "shell" | "script" | "raw" | "uri" | "assemble"
        ) {
            format!("ansible.legacy.{list_label}")
        } else {
            list_label.to_string()
        };
        let mut m = format!(
            "Unsupported parameters for ({label}) module: {}. Supported parameters include: {}",
            unknown.join(", "),
            sup.join(", ")
        );
        if !al.is_empty() {
            m += &format!(" ({})", al.join(", "));
        }
        m.push('.');
        return Some(m);
    }
    None
}

pub fn run(module: &str, a: &Args, ctx: &Ctx) -> Result<Res> {
    // module arguments use underscores; hyphenated spellings (e.g. `daemon-reload`) are aliases
    let normalized;
    let a = if a.keys().any(|k| k.contains('-')) {
        normalized = a
            .iter()
            .map(|(k, v)| (k.replace('-', "_"), v.clone()))
            .collect::<Args>();
        &normalized
    } else {
        a
    };
    // copy/template/unarchive are action plugins: their pre-transfer validation (src/
    // content/dest presence, mutual exclusion) runs BEFORE the module's argument spec is
    // checked, and the module never executes on those failures. Mirror that order here so
    // a task with both a missing src and an unknown option fails the way the real action
    // plugin does, not with the module's unsupported-parameters message.
    let short0 = module.rsplit('.').next().unwrap_or(module);
    if matches!(short0, "copy" | "template" | "unarchive")
        && let Some(m) = crate::modules::files::action_precheck(short0, a)
    {
        let mut r = fail(m);
        r.insert(NO_PARSED_MARKER.into(), true.into());
        return Ok(r);
    }
    // unarchive's action plugin also stats dest before the module runs: a missing or
    // non-directory dest fails with "dest '<x>' must be an existing dir" regardless of
    // any other argument problem. This needs the connection, so it lives here rather
    // than in the connection-less action_precheck.
    if short0 == "unarchive"
        && let Some(dest) = a.get("dest").and_then(|v| v.as_str())
        && ctx
            .conn
            .exec(&format!("test -d {}", crate::template::shell_quote(dest)))?
            .rc
            != 0
    {
        let mut r = fail(format!("dest '{dest}' must be an existing dir"));
        r.insert(NO_PARSED_MARKER.into(), true.into());
        return Ok(r);
    }
    // Real modules validate their args inside the module process, registering
    // no_log option values as secrets before returning (even on validation
    // errors). Check-mode-skipped action plugins never run the module at all,
    // so their secrets are not registered.
    let check_skips_module = ctx.check
        && (matches!(
            short0,
            "uri" | "wait_for" | "tempfile" | "expect" | "wait_for_connection" | "raw"
        ) || (short0 == "script" && a.get("creates").is_none() && a.get("removes").is_none()));
    if !check_skips_module {
        register_no_log_secrets(short0, a);
    }
    if let Some(m) = validate_args(module, a) {
        return Ok(fail(m));
    }
    if ctx.check {
        // modules without check-mode support are skipped (ansible-doc `attributes.check_mode: none`)
        let skip = |msg: Option<String>| {
            let mut r = res(false);
            r.insert("skipped".into(), true.into());
            if let Some(m) = msg {
                r.insert("msg".into(), m.into());
            }
            Ok(r)
        };
        match module.rsplit('.').next().unwrap_or(module) {
            "uri" => {
                return skip(Some(
                    "This action (uri) does not support check mode.".into(),
                ));
            }
            m @ ("wait_for" | "tempfile" | "expect" | "wait_for_connection") => {
                return skip(Some(format!(
                    "remote module ({m}) does not support check mode"
                )));
            }
            "raw" => return skip(Some("Task `raw` did not execute due to check_mode".into())),
            "script" if a.get("creates").is_none() && a.get("removes").is_none() => {
                return skip(Some("Check mode is not supported for this task.".into()));
            }
            _ => {}
        }
    }
    match module {
        "command" | "shell" | "raw" => command(module, a, ctx),
        "script" => script(a, ctx),
        "copy" => copy(a, ctx, false),
        "template" => copy(a, ctx, true),
        "file" => file(a, ctx),
        "lineinfile" => lineinfile(a, ctx),
        "blockinfile" => blockinfile(a, ctx),
        "replace" => replace(a, ctx),
        "stat" => stat(a, ctx),
        "slurp" => slurp(a, ctx),
        "debug" => debug(a, ctx),
        "set_fact" => {
            let mut facts = Map::new();
            let mut keys: Vec<&String> = a.keys().filter(|k| *k != "cacheable").collect();
            keys.sort();
            for k in keys {
                facts.insert(k.clone(), a[k].clone());
            }
            let mut r = res(false);
            r.insert("ansible_facts".into(), Value::Object(facts));
            Ok(r)
        }
        "include_vars" => include_vars(a, ctx),
        "fail" => {
            // msg keeps its type (a list stays a list)
            let mut r = fail("");
            r.insert(
                "msg".into(),
                a.get("msg")
                    .cloned()
                    .unwrap_or_else(|| "Failed as requested from task".into()),
            );
            Ok(r)
        }
        "assert" => assert_mod(a, ctx),
        "ping" => {
            if st(a, "data").as_deref() == Some("crash") {
                return Ok(fail("Task failed: Module failed: boom"));
            }
            // ping really runs on the target: an unreachable host is reported as such
            let probe = ctx.conn.exec("true")?;
            if probe.rc == 255 {
                let mut r = fail("");
                r.insert("rc".into(), 255.into());
                r.insert("stderr".into(), probe.stderr.into());
                return Ok(r);
            }
            let mut r = res(false);
            r.insert(
                "ping".into(),
                st(a, "data").unwrap_or_else(|| "pong".into()).into(),
            );
            Ok(r)
        }
        "pause" => {
            let secs = a.get("seconds").and_then(|v| v.as_f64()).unwrap_or(0.0)
                + a.get("minutes").and_then(|v| v.as_f64()).unwrap_or(0.0) * 60.0;
            if !ctx.check {
                std::thread::sleep(std::time::Duration::from_secs_f64(secs));
            }
            Ok(res(false))
        }
        "wait_for" => wait_for(a, ctx),
        "wait_for_connection" => {
            let timeout = a
                .get("timeout")
                .and_then(|v| {
                    v.as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .unwrap_or(600.0);
            let delay = a
                .get("delay")
                .and_then(|v| {
                    v.as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .unwrap_or(0.0);
            let sleep = a
                .get("sleep")
                .and_then(|v| {
                    v.as_f64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .unwrap_or(1.0);
            let start = std::time::Instant::now();
            if delay > 0.0 {
                std::thread::sleep(std::time::Duration::from_secs_f64(delay));
            }
            loop {
                if ctx.conn.exec("true").map(|o| o.rc == 0).unwrap_or(false) {
                    let mut r = res(false);
                    r.insert("elapsed".into(), (start.elapsed().as_secs() as i64).into());
                    return Ok(r);
                }
                if start.elapsed().as_secs_f64() >= timeout {
                    let mut f = fail("timed out waiting for ping module test: ");
                    f.insert("elapsed".into(), (start.elapsed().as_secs() as i64).into());
                    return Ok(f);
                }
                std::thread::sleep(std::time::Duration::from_secs_f64(sleep));
            }
        }
        "meta" | "gather_facts" | "noop" => Ok(res(false)),
        "setup" => setup(a, ctx),
        "yum" | "dnf" | "dnf5" => dnf(a, ctx),
        "pkgng" => pkgng(a, ctx),
        "apt" | "package" | "apk" | "pacman" | "zypper" | "homebrew" | "brew" => {
            package(module, a, ctx)
        }
        "homebrew_services" => homebrew_services(a, ctx),
        "service" => service(a, ctx),
        "systemd" | "systemd_service" => systemd(a, ctx),
        "user" => user(a, ctx),
        "group" => group(a, ctx),
        "git" => git(a, ctx),
        "pip" => pip(a, ctx),
        "add_host" => {
            let name = st_any(a, &["name", "hostname"])
                .ok_or_else(|| anyhow!("add_host requires name"))?;
            let groups = if a.contains_key("groups") {
                list(a, "groups")
            } else {
                list(a, "group")
            };
            let vars: Map<String, Value> = a
                .iter()
                .filter(|(k, _)| !["name", "hostname", "groups", "group"].contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let mut r = res(true);
            r.insert(
                "add_host".into(),
                json!({"host_name": name, "groups": groups, "host_vars": vars}),
            );
            Ok(r)
        }
        "group_by" => {
            let key = st(a, "key").ok_or_else(|| anyhow!("group_by requires key"))?;
            let mut r = res(true);
            r.insert("add_group".into(), key.replace(' ', "_").into());
            r.insert(
                "parent_groups".into(),
                Value::Array(list(a, "parents").into_iter().map(Value::from).collect()),
            );
            Ok(r)
        }
        "ini_file" | "sysctl" | "known_hosts" | "reboot" | "shutdown" | "set_stats"
        | "assemble" | "archive" | "npm" | "gem" | "debconf" | "ufw" | "yum_repository"
        | "alternatives" | "mount" | "snap" | "firewalld" | "rpm_key" | "modprobe" | "selinux"
        | "git_config" | "lineinfile_multi" | "crypttab" | "pids" | "usb_facts" | "rhel_facts"
        | "launchd" | "sysupgrade" | "opkg" | "slackpkg" | "xbps" | "zfs" | "zpool" | "portage"
        | "xml" | "k8s" | "k8s_info" | "k8s_scale" => crate::modules_extra::run(module, a, ctx),
        "async_status" => async_status(a, ctx),
        "mysql_db" => crate::mysql::mysql_db(a, ctx),
        "mysql_user" => crate::mysql::mysql_user(a, ctx),
        "mysql_query" => crate::mysql::mysql_query(a, ctx),
        "mysql_variables" => crate::mysql::mysql_variables(a, ctx),
        "find" => find(a, ctx),
        "locale_gen" => locale_gen(a, ctx),
        "deb822_repository" => deb822_repository(a, ctx),
        "apt_repository" => apt_repository(a, ctx),
        "apt_key" => apt_key(a, ctx),
        "service_facts" => service_facts(ctx),
        "package_facts" => package_facts(a, ctx),
        "getent" => getent(a, ctx),
        "timezone" => timezone(a, ctx),
        "authorized_key" => authorized_key(a, ctx),
        "cron" => cron(a, ctx),
        "unarchive" => unarchive(a, ctx),
        "hostname" => hostname(a, ctx),
        "tempfile" => tempfile(a, ctx),
        "get_url" => get_url(a, ctx),
        "uri" => uri(a, ctx),
        "fetch" => fetch(a, ctx),
        "synchronize" => synchronize(a, ctx),
        "cronvar" => cronvar(a, ctx),
        "at" => at(a, ctx),
        "capabilities" => capabilities(a, ctx),
        "acl" => acl(a, ctx),
        "seboolean" => seboolean(a, ctx),
        "sefcontext" => sefcontext(a, ctx),
        "iptables" | "ip6tables" => iptables(a, ctx),
        "lvg" => lvg(a, ctx),
        "lvol" => lvol(a, ctx),
        "filesystem" => filesystem(a, ctx),
        "parted" => parted(a, ctx),
        "flatpak" => flatpak(a, ctx),
        "dnf_config_manager" => dnf_config_manager(a, ctx),
        "docker_image" => docker_image(a, ctx),
        "docker_network" => docker_network(a, ctx),
        "docker_volume" => docker_volume(a, ctx),
        "docker_container" => docker_container(a, ctx),
        "docker_compose_v2" | "docker_compose" => docker_compose_v2(a, ctx),
        "podman_image" => podman_image(a, ctx),
        "podman_network" => podman_network(a, ctx),
        "podman_volume" => podman_volume(a, ctx),
        "podman_container" => podman_container(a, ctx),
        "podman_pod" => podman_pod(a, ctx),
        "podman_play" => podman_play(a, ctx),
        "postgresql_query" => postgresql_query(a, ctx),
        "postgresql_db" => postgresql_db(a, ctx),
        "postgresql_user" => postgresql_user(a, ctx),
        "postgresql_ext" => postgresql_ext(a, ctx),
        "postgresql_privs" => postgresql_privs(a, ctx),
        "htpasswd" => htpasswd(a, ctx),
        "kernel_blacklist" => kernel_blacklist(a, ctx),
        "ssh_config" => ssh_config(a, ctx),
        "nmcli" => nmcli(a, ctx),
        "firewalld_info" => firewalld_info(a, ctx),
        "mount_facts" => mount_facts(a, ctx),
        "patch" => patch(a, ctx),
        "dpkg_selections" => dpkg_selections(a, ctx),
        "subversion" => subversion(a, ctx),
        "sysvinit" => sysvinit(a, ctx),
        "sysrc" => sysrc(a, ctx),
        "expect" => expect(a, ctx),
        "validate_argument_spec" => validate_argument_spec(a, ctx),
        m if m.starts_with("win_") => Ok(windows_unsupported(m)),
        other => bail!("unsupported module '{other}'"),
    }
}

// ---------- command family ----------

pub(crate) fn split_args(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut q: Option<char> = None;
    let mut has = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match (q, c) {
            (Some(qc), c) if c == qc => q = None,
            (Some('"'), '\\') if matches!(chars.peek(), Some('"') | Some('\\')) => {
                cur.push(chars.next().unwrap())
            }
            (Some(_), c) => cur.push(c),
            (None, '"') | (None, '\'') => {
                q = Some(c);
                has = true
            }
            (None, '\\') if chars.peek().is_some() => {
                cur.push(chars.next().unwrap());
                has = true
            }
            (None, c) if c.is_whitespace() => {
                if has || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if has || !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conn::{Conn, Output};

    fn all_sources(dir: &Path, out: &mut String) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "server") {
                    all_sources(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "rs")
                && p.file_name().is_some_and(|n| n != "specs.rs")
            {
                out.push_str(&std::fs::read_to_string(&p).unwrap());
            }
        }
    }

    /// Every documented option must be handled in code, or be listed in the audit baseline
    /// (`tests/tools/optaudit.baseline`, the backlog of options still ignored).
    #[test]
    fn documented_options_are_implemented_or_baselined() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut src = String::new();
        all_sources(&root.join("src"), &mut src);
        let base = std::fs::read_to_string(root.join("tests/tools/optaudit.baseline")).unwrap();
        let base: std::collections::BTreeSet<&str> =
            base.lines().filter(|l| !l.is_empty()).collect();
        let mut missing = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for sp in specs::SPECS {
            for o in sp.opts {
                let key = format!("{} {}", sp.module, o.n);
                if src.contains(&format!("\"{}\"", o.n)) {
                    continue;
                }
                seen.insert(key.clone());
                if !base.contains(key.as_str()) {
                    missing.push(key);
                }
            }
        }
        assert!(
            missing.is_empty(),
            "unimplemented documented options: {missing:?}"
        );
        let stale: Vec<_> = base.iter().filter(|k| !seen.contains(**k)).collect();
        assert!(
            stale.is_empty(),
            "implemented; remove from baseline: {stale:?}"
        );
    }

    #[test]
    fn argument_validation_matches_ansible_wording() {
        let mk = |v: Value| v.as_object().unwrap().clone();
        let m = validate_args("file", &mk(json!({"path": "/x", "bogus": 1}))).unwrap();
        assert!(m.starts_with(
            "Unsupported parameters for (file) module: bogus. Supported parameters include: "
        ));
        assert!(m.ends_with("(attr, dest, name)."));
        assert_eq!(
            validate_args("file", &mk(json!({"state": "touch"}))).unwrap(),
            "missing required arguments: path"
        );
        assert_eq!(
            validate_args("file", &mk(json!({"path": "/x", "state": "weird"}))).unwrap(),
            "value of state must be one of: absent, directory, file, hard, link, touch, got: weird"
        );
        assert!(validate_args("file", &mk(json!({"dest": "/x", "state": "touch"}))).is_none());
        assert!(validate_args("set_fact", &mk(json!({"anything": 1}))).is_none());
    }

    use std::sync::{Arc, Mutex};

    fn out(rc: i32, so: &str) -> Output {
        Output {
            rc,
            stdout: so.into(),
            stderr: String::new(),
        }
    }

    type Seen = Vec<(String, Option<Vec<u8>>)>;

    /// Run a module against a mock connection; returns the result and every (command, stdin) seen.
    fn run_mock(module: &str, args: Value, files: &[(&str, &str)], check: bool) -> (Res, Seen) {
        let log: Arc<Mutex<Seen>> = Default::default();
        let l2 = log.clone();
        let files: Vec<(String, String)> = files
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        let conn = Conn::mock(move |cmd, stdin| {
            l2.lock()
                .unwrap()
                .push((cmd.to_string(), stdin.map(|s| s.to_vec())));
            for (p, c) in &files {
                if cmd.contains(&format!("test -e '{p}'")) || cmd.contains(&format!("test -e {p}"))
                {
                    return out(0, c);
                }
            }
            if cmd.starts_with("test -d") {
                // seeded paths are files; the directories containing them (and
                // every ancestor) exist; anything else does not
                let p = cmd.trim_start_matches("test -d ").trim().trim_matches('\'');
                if files.iter().any(|(fp, _)| fp == p) {
                    return out(1, "");
                }
                let is_dir = files.iter().any(|(fp, _)| {
                    std::path::Path::new(fp)
                        .ancestors()
                        .skip(1)
                        .any(|a| a.to_string_lossy() == p)
                });
                // `test -d` exits 0 when the path is a directory, non-zero otherwise
                return out(i32::from(!is_dir), "");
            }
            if cmd.starts_with("test -e") || cmd.contains("test -e") {
                return out(1, "");
            }
            out(0, "")
        });
        let templar = Templar::new();
        let vars = Vars::new();
        let dir = std::path::Path::new(".");
        let ctx = Ctx {
            host: "h",
            conn: &conn,
            vars: &vars,
            templar: &templar,
            check,
            diff: false,
            dir,
            play_dir: dir,
            python: None,
        };
        let a = args.as_object().unwrap().clone();
        let r = run(module, &a, &ctx).unwrap();
        let seen = log.lock().unwrap().clone();
        (r, seen)
    }

    fn wrote(seen: &[(String, Option<Vec<u8>>)]) -> Option<String> {
        seen.iter()
            .find(|(c, s)| c.starts_with("cat >") && s.is_some())
            .map(|(_, s)| String::from_utf8_lossy(s.as_ref().unwrap()).into_owned())
    }

    #[test]
    fn copy_content_creates_file_and_reports_changed() {
        // seed a sibling so /tmp counts as an existing parent directory
        let (r, seen) = run_mock(
            "copy",
            json!({"content": "hello\n", "dest": "/tmp/x"}),
            &[("/tmp/keep", "")],
            false,
        );
        assert_eq!(r["changed"], true);
        assert_eq!(wrote(&seen).as_deref(), Some("hello\n"));
    }

    #[test]
    fn copy_is_idempotent_when_content_matches() {
        let (r, seen) = run_mock(
            "copy",
            json!({"content": "same\n", "dest": "/tmp/x"}),
            &[("/tmp/x", "same\n")],
            false,
        );
        assert_eq!(r["changed"], false);
        assert!(wrote(&seen).is_none());
    }

    #[test]
    fn check_mode_never_writes() {
        let (r, seen) = run_mock(
            "copy",
            json!({"content": "new\n", "dest": "/tmp/x"}),
            &[("/tmp/x", "old\n")],
            true,
        );
        assert_eq!(r["changed"], true);
        assert!(wrote(&seen).is_none());
    }

    #[test]
    fn lineinfile_replaces_matching_line() {
        let (r, seen) = run_mock(
            "lineinfile",
            json!({"path": "/etc/conf", "regexp": "^port=", "line": "port=81"}),
            &[("/etc/conf", "a=1\nport=80\nb=2\n")],
            false,
        );
        assert_eq!(r["changed"], true);
        assert_eq!(wrote(&seen).as_deref(), Some("a=1\nport=81\nb=2\n"));
    }

    #[test]
    fn lineinfile_noop_when_line_present() {
        let (r, _) = run_mock(
            "lineinfile",
            json!({"path": "/etc/conf", "line": "a=1"}),
            &[("/etc/conf", "a=1\n")],
            false,
        );
        assert_eq!(r["changed"], false);
    }

    #[test]
    fn unsupported_module_errors() {
        let conn = Conn::mock(|_, _| out(0, ""));
        let templar = Templar::new();
        let vars = Vars::new();
        let dir = std::path::Path::new(".");
        let ctx = Ctx {
            host: "h",
            conn: &conn,
            vars: &vars,
            templar: &templar,
            check: false,
            diff: false,
            dir,
            play_dir: dir,
            python: None,
        };
        assert!(run("definitely_not_a_module", &Map::new(), &ctx).is_err());
    }

    #[test]
    fn command_creates_skips_when_path_exists() {
        let (r, seen) = run_mock(
            "command",
            json!({"_raw_params": "echo hi", "creates": "/tmp/marker"}),
            &[("/tmp/marker", "")],
            false,
        );
        // Ansible reports an ok (unchanged) result, not a skip
        assert_eq!(r["changed"], false);
        assert_eq!(r["rc"], 0);
        assert_eq!(r["msg"], "Did not run command since '/tmp/marker' exists");
        assert!(!seen.iter().any(|(c, _)| c.contains("echo hi")));
    }

    #[test]
    fn cronvar_adds_variable_through_crontab() {
        let (r, seen) = run_mock(
            "cronvar",
            json!({"name": "FOO", "value": "bar"}),
            &[],
            false,
        );
        assert_eq!(r["changed"], true);
        let wrote = seen.iter().any(|(c, i)| {
            c.starts_with("crontab -") && i.as_deref() == Some(b"FOO=bar\n".as_slice())
        });
        assert!(wrote, "{seen:?}");
    }

    #[test]
    fn cronvar_check_mode_does_not_write() {
        let (r, seen) = run_mock("cronvar", json!({"name": "FOO", "value": "bar"}), &[], true);
        assert_eq!(r["changed"], true);
        assert!(!seen.iter().any(|(c, _)| c == "crontab -"), "{seen:?}");
    }

    #[test]
    fn validate_argument_spec_reports_like_ansible() {
        let (ok, _) = run_mock(
            "validate_argument_spec",
            json!({"argument_spec": {"name": {"type": "str", "required": true}}, "provided_arguments": {"name": "x"}}),
            &[],
            false,
        );
        assert_eq!(ok["msg"], "The arg spec validation passed");
        let (bad, _) = run_mock(
            "validate_argument_spec",
            json!({"argument_spec": {"name": {"type": "str", "required": true}}, "provided_arguments": {"other": 1}}),
            &[],
            false,
        );
        assert_eq!(bad["failed"], true);
        assert_eq!(
            bad["msg"],
            "Validation of arguments failed:\nmissing required arguments: name\nother. Supported parameters include: name."
        );
    }

    #[test]
    fn windows_modules_fail_with_an_explicit_message() {
        let (r, _) = run_mock("win_ping", json!({}), &[], false);
        assert_eq!(r["failed"], true);
        assert!(
            r["msg"]
                .as_str()
                .unwrap()
                .contains("not supported by ransible")
        );
    }

    #[test]
    fn docker_network_creates_only_when_missing() {
        // the mock answers every probe with rc 0 => network exists => unchanged
        let (r, seen) = run_mock(
            "docker_network",
            json!({"name": "n1", "container_engine": "docker"}),
            &[],
            false,
        );
        assert_eq!(r["changed"], false);
        assert!(
            !seen.iter().any(|(c, _)| c.contains("network create")),
            "{seen:?}"
        );
    }
}
