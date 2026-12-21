//! Structured run events and output sinks.
//!
//! The executor emits [`Event`]s; sinks render them. `ConsoleSink` reproduces Ansible's default
//! callback output, `JsonSink` writes one JSON object per line (for the web UI / API / `-o json`).
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::io::Write;
use std::sync::{Arc, Mutex};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HostStat {
    pub host: String,
    pub ok: u32,
    pub changed: u32,
    pub unreachable: u32,
    pub failed: u32,
    pub skipped: u32,
    pub rescued: u32,
    pub ignored: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    PlaybookStart {
        playbook: String,
    },
    /// `kind` is PLAY | TASK | RUNNING HANDLER
    Banner {
        kind: String,
        name: String,
        role: Option<String>,
        /// Task tags (used by the selective callback)
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tags: Vec<String>,
        /// Play host patterns (used by the unixy/default-style play banner).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        hosts: Vec<String>,
    },
    HostResult {
        host: String,
        /// ok | changed | failed | skipped | unreachable
        status: String,
        module: String,
        item: Option<String>,
        ignored: bool,
        result: Value,
    },
    /// Free-form line (list modes, notices)
    Message {
        text: String,
    },
    Recap {
        stats: Vec<HostStat>,
        /// custom stats from `set_stats` (host name or `_run` -> stat map); omitted when empty.
        #[serde(default, skip_serializing_if = "Map::is_empty")]
        custom: Map<String, Value>,
    },
    PlaybookEnd {
        rc: i32,
    },
}

impl Event {
    /// Mask registered secrets in every string field. Display-level parity with
    /// ansible-core 2.22: real ansible masks at the Display layer, so every rendered
    /// string (task banners, result bodies, free-form lines) is masked, while the
    /// variable store keeps real values.
    pub fn masked(&self) -> Event {
        if !crate::secrets::has_secrets() {
            return self.clone();
        }
        let m = |s: &str| crate::secrets::mask_secrets(s, "$REDACTED$");
        match self {
            Event::PlaybookStart { playbook } => Event::PlaybookStart {
                playbook: m(playbook),
            },
            Event::Banner {
                kind,
                name,
                role,
                tags,
                hosts,
            } => Event::Banner {
                kind: m(kind),
                name: m(name),
                role: role.as_deref().map(m),
                tags: tags.clone(),
                hosts: hosts.iter().map(|h| m(h)).collect(),
            },
            Event::HostResult {
                host,
                status,
                module,
                item,
                ignored,
                result,
            } => Event::HostResult {
                host: m(host),
                status: m(status),
                module: m(module),
                item: item.as_deref().map(m),
                ignored: *ignored,
                result: crate::secrets::mask_value(result),
            },
            Event::Message { text } => Event::Message { text: m(text) },
            Event::Recap { stats, custom } => Event::Recap {
                stats: stats
                    .iter()
                    .map(|s| HostStat {
                        host: m(&s.host),
                        ..s.clone()
                    })
                    .collect(),
                custom: custom
                    .iter()
                    .map(|(k, v)| (m(k), crate::secrets::mask_value(v)))
                    .collect(),
            },
            Event::PlaybookEnd { rc } => Event::PlaybookEnd { rc: *rc },
        }
    }
}

pub trait Sink: Send + Sync {
    fn emit(&self, e: &Event);
}

/// Fan out to several sinks (used by the server: DB + websocket + console).
#[allow(dead_code)]
pub struct MultiSink(pub Vec<Arc<dyn Sink>>);

impl Sink for MultiSink {
    fn emit(&self, e: &Event) {
        for s in &self.0 {
            s.emit(e);
        }
    }
}

/// Collects events in memory (tests, API).
#[derive(Default)]
#[allow(dead_code)]
pub struct MemorySink(pub Mutex<Vec<Event>>);

impl Sink for MemorySink {
    fn emit(&self, e: &Event) {
        self.0.lock().unwrap().push(e.masked());
    }
}

/// `tree` callback (ansible adhoc `-t DIR`): writes one JSON file per host for
/// ok/changed/failed/unreachable results, using `_dump_results` semantics
/// (strip `_ansible_*`/internal keys, pretty when `_ansible_verbose_always`).
pub struct TreeSink {
    pub dir: std::path::PathBuf,
    pub verbose: u8,
}

impl Sink for TreeSink {
    fn emit(&self, e: &Event) {
        let masked = e.masked();
        let Event::HostResult {
            host,
            status,
            module,
            result,
            ..
        } = &masked
        else {
            return;
        };
        if !matches!(status.as_str(), "ok" | "changed" | "failed" | "unreachable") {
            return;
        }
        if std::fs::create_dir_all(&self.dir).is_err() {
            return;
        }
        let obj = match result {
            Value::Object(m) => m.clone(),
            _ => Map::new(),
        };
        let indent = if module == "debug"
            || obj
                .get("_ansible_verbose_always")
                .map(|v| match v {
                    Value::Bool(b) => *b,
                    Value::Null => false,
                    _ => true,
                })
                .unwrap_or(false)
        {
            Some(4)
        } else {
            None
        };
        let mut cleaned = Map::new();
        for (k, v) in &obj {
            if k.starts_with("_ansible_")
                || k == "ansible_parsed"
                || matches!(k.as_str(), "exception" | "warnings" | "deprecations")
                || (k == "failed" && *v == Value::Bool(false))
                || (self.verbose < 3 && matches!(k.as_str(), "invocation" | "diff"))
            {
                continue;
            }
            cleaned.insert(k.clone(), v.clone());
        }
        // real tree writes json.dumps(result, ensure_ascii=False, sort_keys=True),
        // without a trailing newline (indent=None is the compact one-line form)
        let body = crate::pyfmt::json_dumps(&Value::Object(cleaned), indent, true, false);
        let _ = std::fs::write(self.dir.join(host), body);
    }
}

/// JSON lines.
pub struct JsonSink<W: Write + Send>(pub Mutex<W>);

impl<W: Write + Send> Sink for JsonSink<W> {
    fn emit(&self, e: &Event) {
        if let Ok(mut w) = self.0.lock() {
            let _ = serde_json::to_writer(&mut *w, &e.masked());
            let _ = w.write_all(b"\n");
            let _ = w.flush();
        }
    }
}

/// Console output flavour (`ANSIBLE_STDOUT_CALLBACK`, `ANSIBLE_CALLBACK_RESULT_FORMAT`).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Style {
    #[default]
    Default,
    /// default callback with `result_format=yaml`
    Yaml,
    Minimal,
    Oneline,
    Selective,
    Unixy,
    Dense,
    Null,
    /// `json` callback: one JSON document printed at the end of the run
    Json,
}

impl Style {
    pub fn from_env() -> Style {
        let cb = std::env::var("ANSIBLE_STDOUT_CALLBACK")
            .ok()
            .or_else(|| crate::config::get().stdout_callback.clone())
            .unwrap_or_default();
        match cb.rsplit('.').next().unwrap_or("") {
            "minimal" => Style::Minimal,
            "oneline" => Style::Oneline,
            "selective" => Style::Selective,
            "unixy" => Style::Unixy,
            "dense" => Style::Dense,
            "null" => Style::Null,
            "json" => Style::Json,
            "yaml" => Style::Yaml,
            _ => {
                let fmt = std::env::var("ANSIBLE_CALLBACK_RESULT_FORMAT")
                    .ok()
                    .or_else(|| crate::config::get().result_format.clone())
                    .unwrap_or_default();
                if fmt == "yaml" {
                    Style::Yaml
                } else {
                    Style::Default
                }
            }
        }
    }
}

pub struct ConsoleSink {
    pub color: bool,
    pub verbose: u8,
    pub style: Style,
    /// accumulated plays/tasks for the `json` callback
    pub json: Mutex<JsonAcc>,
    pub selective: Mutex<SelectiveState>,
    pub dense: Mutex<DenseState>,
}

/// State of the `community.general.selective` stdout callback.
#[derive(Default)]
pub struct SelectiveState {
    last_task_name: String,
    printed_last_task: bool,
    last_skipped: bool,
    tags: Vec<String>,
}

/// State of the `community.general.dense` stdout callback.
#[derive(Default)]
pub struct DenseState {
    play_count: usize,
    task_count: usize,
    handler_count: usize,
    kind: String,
    hosts: Vec<(String, String, Option<String>)>, // host, status, delegate
    keep: bool,
}

/// State of the `json` stdout callback.
#[derive(Default)]
pub struct JsonAcc {
    plays: Vec<Value>,
    cur_task: Option<Value>,
    started: Option<std::time::Instant>,
}

impl JsonAcc {
    fn ts() -> String {
        std::process::Command::new("date")
            .args(["-u", "+%Y-%m-%dT%H:%M:%S.000000Z"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    }
    fn id(&self, n: usize) -> String {
        format!("00000000-0000-0000-0000-{n:012}")
    }
    fn flush_task(&mut self) {
        if let Some(mut t) = self.cur_task.take() {
            t["task"]["duration"]["end"] = Value::String(Self::ts());
            if let Some(p) = self
                .plays
                .last_mut()
                .and_then(|p| p["tasks"].as_array_mut())
            {
                p.push(t);
            }
        }
    }
    fn feed(&mut self, e: &Event) -> Option<String> {
        match e {
            Event::Banner { kind, name, .. } if kind == "PLAY" => {
                self.flush_task();
                let n = self.plays.len() + 1;
                self.plays.push(serde_json::json!({
                    "play": {"duration": {"start": Self::ts()}, "id": self.id(n), "name": name},
                    "tasks": []
                }));
                self.started.get_or_insert_with(std::time::Instant::now);
            }
            Event::Banner { kind, name, .. } => {
                self.flush_task();
                let n = self
                    .plays
                    .iter()
                    .map(|p| p["tasks"].as_array().map(|a| a.len()).unwrap_or(0))
                    .sum::<usize>()
                    + 1;
                self.cur_task = Some(serde_json::json!({
                    "hosts": {},
                    "task": {"duration": {"start": Self::ts()}, "id": self.id(1000 + n),
                             "name": if kind == "TASK" { name.clone() } else { format!("{kind} {name}") }}
                }));
            }
            Event::HostResult {
                host,
                module,
                result,
                ..
            } => {
                if let Some(t) = &mut self.cur_task {
                    let mut r = result.as_object().cloned().unwrap_or_default();
                    for k in [
                        "_ansible_delegated_to",
                        "_ansible_no_log",
                        "failed",
                        "ansible_loop_var",
                        "exception",
                    ] {
                        r.remove(k);
                    }
                    r.insert("action".into(), module.clone().into());
                    if module == "debug" {
                        r.insert("_ansible_verbose_always".into(), true.into());
                    }
                    t["hosts"][host.as_str()] = Value::Object(r);
                }
            }
            Event::Recap { stats, .. } => {
                self.flush_task();
                if let Some(p) = self.plays.last_mut() {
                    p["play"]["duration"]["end"] = Value::String(Self::ts());
                }
                let mut st = Map::new();
                for s in stats {
                    st.insert(
                        s.host.clone(),
                        serde_json::json!({"changed": s.changed, "failures": s.failed, "ignored": s.ignored,
                            "ok": s.ok, "rescued": s.rescued, "skipped": s.skipped, "unreachable": s.unreachable}),
                    );
                }
                let doc = serde_json::json!({
                    "custom_stats": {}, "global_custom_stats": {},
                    "plays": self.plays, "stats": st
                });
                return Some(format!(
                    "{}\n",
                    crate::pyfmt::json_dumps(&doc, Some(4), true, true)
                ));
            }
            _ => {}
        }
        None
    }
}

impl ConsoleSink {
    fn paint(&self, code: &str, s: &str) -> String {
        if self.color {
            format!("\x1b[{code}m{s}\x1b[0m")
        } else {
            s.to_string()
        }
    }

    fn banner(&self, kind: &str, name: &str, role: Option<&str>) -> String {
        let name = match role {
            Some(r) if kind == "TASK" || kind == "RUNNING HANDLER" => format!("{r} : {name}"),
            _ => name.to_string(),
        };
        let head = if name.is_empty() {
            format!("{kind} ")
        } else {
            format!("{kind} [{name}] ")
        };
        let pad = 80usize.saturating_sub(head.chars().count());
        format!("\n{}{}\n", head, "*".repeat(pad.max(3)))
    }

    fn fmt_result(
        &self,
        host: &str,
        status: &str,
        res: &Value,
        module: &str,
        item: Option<&str>,
        ignore: bool,
    ) -> String {
        let mut obj = res.as_object().cloned().unwrap_or_default();
        let host = &match obj.remove("_ansible_delegated_to") {
            Some(Value::String(d)) => format!("{host} -> {d}"),
            _ => host.to_string(),
        };
        let no_log = obj.remove("_ansible_no_log").is_some();
        obj.remove("ansible_index_var");
        // ansible-core 2.22: `ansible_parsed` is Destination.NOT_CALLBACK — the
        // callback never prints it (the registered variable still carries it);
        // warnings are printed separately by the callback, never in the dump.
        obj.remove("ansible_parsed");
        obj.remove("warnings");
        // the callback prints diffs and tracebacks separately, never inside the result
        obj.remove("diff");
        obj.remove("exception");
        let item_lbl = item.map(|i| format!("(item={i})"));
        let yaml = self.style == Style::Yaml;
        // compact JSON, or (result_format=yaml) a 4-space indented YAML block after "=> "
        let compact = |r: &Map<String, Value>| {
            if yaml {
                let mut r = r.clone();
                let keys: Vec<String> = r.keys().cloned().collect();
                for k in keys {
                    if let Some(base) = k.strip_suffix("_lines")
                        && r.get(base).is_some_and(|v| v.is_string())
                    {
                        r.insert(k, Value::String("<omitted>".into()));
                    }
                }
                let y = crate::pyfmt::yaml_dump(&Value::Object(r), 2, true);
                let body: Vec<String> = y.lines().map(|l| format!("    {l}")).collect();
                format!("\n{}", body.join("\n"))
            } else {
                pyjson(&Value::Object(r.clone()))
            }
        };
        match status {
            "ok" | "changed" => {
                let (code, word) = if status == "ok" {
                    ("32", "ok")
                } else {
                    ("33", "changed")
                };
                let head = self.paint(
                    code,
                    &match &item_lbl {
                        Some(l) => format!("{word}: [{host}] => {l}"),
                        None => format!("{word}: [{host}]"),
                    },
                );
                if module == "debug" && !no_log {
                    let mut r = obj.clone();
                    if let Some(Value::String(lv)) = obj.get("ansible_loop_var") {
                        r.remove(lv.as_str());
                    }
                    for k in [
                        "changed",
                        "failed",
                        "item",
                        "ansible_loop_var",
                        "changed_when_result",
                        "_ansible_verbose_always",
                    ] {
                        r.remove(k);
                    }
                    if yaml {
                        format!("{head} => {}", compact(&r))
                    } else {
                        format!("{head} => {}", pretty4(&Value::Object(r)))
                    }
                } else if module == "assert"
                    && !no_log
                    && obj.contains_key("_ansible_verbose_always")
                {
                    // assert prints its whole result (changed, msg, loop item) unless quiet
                    let mut r = obj.clone();
                    for k in ["failed", "changed_when_result", "_ansible_verbose_always"] {
                        r.remove(k);
                    }
                    if yaml {
                        format!("{head} => {}", compact(&r))
                    } else {
                        format!("{head} => {}", pretty4(&Value::Object(r)))
                    }
                } else if self.verbose > 0 && !no_log {
                    // `failed: false` is internal bookkeeping; Ansible's callback does not print it
                    let mut shown = obj.clone();
                    shown.remove("failed");
                    format!("{head} => {}", compact(&shown))
                } else {
                    head
                }
            }
            "skipped" => {
                let head = match &item_lbl {
                    Some(l) => format!("skipping: [{host}] => {l} "),
                    None => format!("skipping: [{host}]"),
                };
                let body = if self.verbose > 0 {
                    // Ansible shows only the condition (and the loop item), not the bookkeeping keys
                    let mut shown = obj.clone();
                    match shown.get("skip_reason").and_then(|v| v.as_str()) {
                        Some("All items skipped") => {
                            shown.insert("msg".into(), "All items skipped".into());
                        }
                        Some("No items in the list") => {
                            shown.insert("skipped_reason".into(), "No items in the list".into());
                        }
                        _ => {}
                    }
                    // conditional skips show only the condition; module-reported skips keep `changed`
                    let conditional = shown.contains_key("skip_reason");
                    for k in ["skipped", "skip_reason", "failed", "ansible_loop_var"] {
                        shown.remove(k);
                    }
                    if conditional {
                        shown.remove("changed");
                    }
                    if shown.is_empty() {
                        String::new()
                    } else {
                        format!(" => {}", compact(&shown))
                    }
                } else {
                    String::new()
                };
                self.paint("36", &format!("{head}{body}"))
            }
            "unreachable" => {
                let s = self.paint(
                    "31",
                    &format!("fatal: [{host}]: UNREACHABLE! => {}", compact(&obj)),
                );
                if ignore {
                    format!("{s}\n{}", self.paint("36", "...ignoring"))
                } else {
                    s
                }
            }
            _ => {
                let mut r = obj;
                r.remove("failed");
                // modules that always show their result (assert without `quiet`) print it expanded
                let mut verbose = r.remove("_ansible_verbose_always").is_some();
                // executed debug results carry `_ansible_verbose_always`; task-arg
                // template/lookup failures happen before the action runs and stay compact
                if module == "debug" && !no_log && verbose {
                    verbose = true;
                    if r.contains_key("msg") {
                        r.retain(|k, _| {
                            matches!(
                                k.as_str(),
                                "msg" | "exception" | "warnings" | "deprecations"
                            ) || k.starts_with("_ansible_")
                        });
                    } else {
                        for k in [
                            "changed",
                            "failed",
                            "skipped",
                            "invocation",
                            "skip_reason",
                            "ansible_loop_var",
                            "ansible_index_var",
                            "ansible_loop",
                        ] {
                            r.remove(k);
                        }
                    }
                }
                if let Some(l) = &item_lbl {
                    // loop item failure: `failed: [h] (item=x) => {...}`; "...ignoring" follows the last item
                    return self.paint("31", &format!("failed: [{host}] {l} => {}", compact(&r)));
                }
                r.remove("ansible_loop_var");
                let shown = if verbose && !yaml {
                    pretty4(&Value::Object(r.clone()))
                } else {
                    compact(&r)
                };
                let s = self.paint("31", &format!("fatal: [{host}]: FAILED! => {shown}"));
                if ignore {
                    format!("{s}\n{}", self.paint("36", "...ignoring"))
                } else {
                    s
                }
            }
        }
    }
}

impl ConsoleSink {
    /// Render an event to text (what the console prints; also used by the server for job output).
    pub fn render(&self, e: &Event) -> String {
        if self.style == Style::Dense && self.verbose < 2 {
            return self.render_dense(e);
        }
        match self.style {
            Style::Null => return String::new(),
            Style::Json => return self.json.lock().unwrap().feed(e).unwrap_or_default(),
            Style::Minimal | Style::Oneline => return self.render_terse(e),
            Style::Selective => return self.render_selective(e),
            Style::Unixy => return self.render_unixy(e),
            _ => {}
        }
        match e {
            Event::PlaybookStart { .. } | Event::PlaybookEnd { .. } => String::new(),
            Event::Banner {
                kind, name, role, ..
            } => self.banner(kind, name, role.as_deref()),
            Event::HostResult {
                host,
                status,
                module,
                item,
                ignored,
                result,
            } => {
                // callback display options: suppress ok / skipped result lines
                let cfg = crate::config::get();
                if status == "skipped" && !cfg.display_skipped_hosts.unwrap_or(true) {
                    return String::new();
                }
                if status == "ok" && !cfg.display_ok_hosts.unwrap_or(true) {
                    return String::new();
                }
                format!(
                    "{}{}\n",
                    render_diff(result),
                    self.fmt_result(host, status, result, module, item.as_deref(), *ignored)
                )
            }
            Event::Message { text } => format!("{text}\n"),
            Event::Recap { stats, custom } => {
                let mut out = self.banner("PLAY RECAP", "", None);
                // Ansible pads host names to 26 columns (longer names are not truncated)
                let w = stats
                    .iter()
                    .map(|s| s.host.len())
                    .max()
                    .unwrap_or(0)
                    .max(26);
                for s in stats {
                    let c = |code: &str, k: &str, v: u32| {
                        if v > 0 {
                            self.paint(code, &format!("{k}={v:<4}"))
                        } else {
                            format!("{k}={v:<4}")
                        }
                    };
                    out += &format!(
                        "{:<w$} : {} {} {} {} {} {} {}\n",
                        s.host,
                        self.paint("32", &format!("ok={:<4}", s.ok)),
                        c("33", "changed", s.changed),
                        c("31", "unreachable", s.unreachable),
                        c("31", "failed", s.failed),
                        c("36", "skipped", s.skipped),
                        format_args!("rescued={:<4}", s.rescued),
                        format_args!("ignored={:<4}", s.ignored),
                    );
                }
                out.push('\n');
                if !custom.is_empty() && crate::config::get().show_custom_stats.unwrap_or(false) {
                    // real DefaultCallback: CUSTOM STATS banner, host entries sorted, then RUN
                    out += &self.banner("CUSTOM STATS:", "", None);
                    let dump = |v: &Value| {
                        crate::pyfmt::json_dumps(v, Some(1), true, true).replace('\n', "")
                    };
                    let mut keys: Vec<&String> =
                        custom.keys().filter(|k| k.as_str() != "_run").collect();
                    keys.sort();
                    for k in keys {
                        out += &format!("\t{k}: {}\n", dump(&custom[k]));
                    }
                    if let Some(run) = custom.get("_run") {
                        out += "\n";
                        out += &format!("\tRUN: {}\n", dump(run));
                    }
                    out.push('\n');
                }
                out
            }
        }
    }
}

impl Sink for ConsoleSink {
    fn emit(&self, e: &Event) {
        print!("{}", self.render(&e.masked()));
    }
}

impl ConsoleSink {
    /// `community.general.dense`: cursor-rewriting condensed output (verbosity < 2).
    fn render_dense(&self, e: &Event) -> String {
        const RESET: &str = "\x1b[0;0m";
        const SAVE: &str = "\x1b[s";
        const RESTORE: &str = "\x1b[u";
        const CLEARLINE: &str = "\x1b[2K";
        const BOLD: &str = "\x1b[1m";
        const UNDERLINE: &str = "\x1b[4m";
        const LINEWRAP: &str = "\x1b[7h";
        const NOLINEWRAP: &str = "\x1b[7l";
        let color = |st: &str| -> &'static str {
            match st {
                "ok" => "\x1b[0;32m",
                "changed" => "\x1b[0;33m",
                "skipped" => "\x1b[0;36m",
                "ignored" => "\x1b[46m\x1b[1;31m",
                "failed" => "\x1b[0;31m",
                "unreachable" => "\x1b[1;31m",
                _ => "",
            }
        };
        let rank = |s: &str| -> usize {
            match s {
                "skipped" => 0,
                "ok" => 1,
                "changed" => 2,
                "failed" => 3,
                "ignored" => 3,
                "unreachable" => 4,
                _ => 0,
            }
        };
        let mut st = self.dense.lock().unwrap();
        match e {
            Event::PlaybookStart { .. } => format!("{RESET}{SAVE}{CLEARLINE}"),
            Event::PlaybookEnd { .. } => String::new(),
            Event::Message { text } => format!("{text}\n"),
            Event::Banner { kind, name, .. } => {
                if kind == "PLAY" {
                    let mut out = String::new();
                    if self.verbose == 0 && st.keep {
                        out += &format!("{RESTORE}{RESET}\n{SAVE}{CLEARLINE}{BOLD}");
                    } else {
                        out += &format!("{RESTORE}{RESET}{CLEARLINE}{BOLD}");
                    }
                    st.keep = false;
                    st.handler_count = 0;
                    st.task_count = 0;
                    st.play_count += 1;
                    let n = name.trim();
                    let n = if n.is_empty() { "unnamed" } else { n };
                    out += &format!("PLAY {}: {}", st.play_count, n.to_uppercase());
                    out += &format!("{RESTORE}{RESET}\n{SAVE}{CLEARLINE}");
                    out
                } else if kind == "TASK" || kind == "RUNNING HANDLER" {
                    let mut out = String::new();
                    if kind == "TASK" {
                        if self.verbose == 0 && st.keep {
                            out += &format!("{RESTORE}{RESET}\n{SAVE}{CLEARLINE}{UNDERLINE}");
                        } else {
                            out += &format!("{RESTORE}{RESET}{UNDERLINE}");
                        }
                        st.kind = "task".into();
                        st.task_count += 1;
                    } else {
                        if self.verbose == 0 && st.keep {
                            out += &format!("{RESTORE}{RESET}\n{SAVE}{CLEARLINE}{UNDERLINE}");
                        } else {
                            out += &format!("{RESTORE}{RESET}{CLEARLINE}{UNDERLINE}");
                        }
                        st.kind = "handler".into();
                        if name != "setup" {
                            st.handler_count += 1;
                        }
                    }
                    st.keep = false;
                    st.hosts.clear();
                    let n = if st.kind == "task" {
                        st.task_count
                    } else {
                        st.handler_count
                    };
                    out += &format!("{} {}.{RESET}", st.kind, n);
                    out
                } else {
                    String::new()
                }
            }
            Event::HostResult {
                host,
                status,
                result,
                ignored,
                ..
            } => {
                let mut st_name = status.clone();
                let obj_changed = result
                    .get("changed")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if st_name == "ok" && obj_changed {
                    st_name = "changed".into();
                }
                if st_name == "failed" && *ignored {
                    st_name = "ignored".into();
                }
                let delegate = result
                    .get("_ansible_delegated_vars")
                    .and_then(|v| v.get("ansible_host"))
                    .and_then(|v| v.as_str())
                    .map(String::from);
                if let Some(entry) = st.hosts.iter_mut().find(|(h, _, _)| h == host) {
                    if rank(&st_name) > rank(&entry.1) {
                        entry.1 = st_name.clone();
                    }
                    if delegate.is_some() {
                        entry.2 = delegate;
                    }
                } else {
                    st.hosts.push((host.clone(), st_name.clone(), delegate));
                }
                // progress line
                let mut out = format!("{RESTORE}{RESET}{CLEARLINE}{NOLINEWRAP}{UNDERLINE}");
                let n = if st.kind == "task" {
                    st.task_count
                } else {
                    st.handler_count
                };
                out += &format!("{} {}:{RESET}", st.kind, n);
                for (name, s, del) in &st.hosts {
                    out.push(' ');
                    if let Some(d) = del {
                        out += &format!("{d}>");
                    }
                    out += color(s);
                    out += name;
                    out += RESET;
                }
                out += LINEWRAP;
                if matches!(st_name.as_str(), "changed" | "failed" | "unreachable") {
                    st.keep = true;
                }
                out
            }
            Event::Recap { .. } => {
                let mut out = if self.verbose == 0 && st.keep {
                    format!("{RESTORE}{RESET}\n{SAVE}{CLEARLINE}")
                } else {
                    format!("{RESTORE}{RESET}{CLEARLINE}")
                };
                if self.verbose == 0 {
                    return out;
                }
                out += &format!("{BOLD}{UNDERLINE}SUMMARY");
                out += &format!("{RESTORE}{RESET}\n{SAVE}{CLEARLINE}");
                out
            }
        }
    }

    /// `community.general.unixy`: condensed *nix boot-log style output.
    fn render_unixy(&self, e: &Event) -> String {
        let py_text = |v: &Value| -> String {
            match v {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
                Value::Number(n) => n.to_string(),
                other => crate::pyfmt::py_repr(other),
            }
        };
        let strip = |v: &mut Value| {
            fn rec(v: &mut Value) {
                match v {
                    Value::Object(o) => {
                        o.retain(|k, _| !k.starts_with("_ansible_"));
                        for x in o.values_mut() {
                            rec(x);
                        }
                    }
                    Value::Array(a) => {
                        for x in a {
                            rec(x);
                        }
                    }
                    _ => {}
                }
            }
            rec(v);
        };
        let clean = |res: &Value| -> Value {
            let mut v = res.clone();
            strip(&mut v);
            if let Value::Object(o) = &mut v {
                for k in [
                    "ansible_parsed",
                    "warnings",
                    "deprecations",
                    "exception",
                    "skipped",
                    "failed",
                ] {
                    o.remove(k);
                }
                if self.verbose < 3 {
                    o.remove("invocation");
                    o.remove("diff");
                }
            }
            v
        };
        let dump = |res: &Value| -> String {
            let v = clean(res);
            pretty4(&v)
        };
        let is_verbose = |res: &Value| -> bool {
            (self.verbose > 0
                || res
                    .get("_ansible_verbose_always")
                    .is_some_and(|v| v == &Value::Bool(true)))
                && res.get("_ansible_verbose_override").is_none()
        };
        match e {
            Event::PlaybookStart { playbook } => {
                let name = std::path::Path::new(playbook)
                    .file_name()
                    .and_then(|x| x.to_str())
                    .unwrap_or(playbook);
                format!("Executing playbook {name}\n")
            }
            Event::PlaybookEnd { .. } => String::new(),
            Event::Message { text } => format!("{text}\n"),
            Event::Banner {
                kind, name, hosts, ..
            } => {
                if kind == "PLAY" {
                    let h = hosts.join(",");
                    if !name.trim().is_empty() && !h.is_empty() {
                        format!("\n- {} on hosts: {h} -\n", name.trim())
                    } else {
                        "---\n".to_string()
                    }
                } else if kind == "TASK" || kind == "RUNNING HANDLER" {
                    let disp = name.trim().rsplit(" : ").next().unwrap_or("").to_string();
                    if disp.starts_with("include") {
                        return String::new();
                    }
                    if kind == "RUNNING HANDLER" {
                        format!("{disp} (via handler)... \n")
                    } else {
                        format!("{disp}...\n")
                    }
                } else {
                    String::new()
                }
            }
            Event::HostResult {
                host,
                status,
                item,
                result,
                ..
            } => {
                let obj = result.as_object();
                let word = match status.as_str() {
                    "changed" => "done",
                    "ok" => "ok",
                    "skipped" => "skipped",
                    "unreachable" => "unreachable",
                    _ => "failed",
                };
                let mut msg = word.to_string();
                if (status == "changed" || status == "failed")
                    && let Some(it) = item
                {
                    msg += &format!(" | item: {it}");
                }
                let task_host = if let Some(dv) = obj
                    .and_then(|o| o.get("_ansible_delegated_vars"))
                    .and_then(|v| v.get("ansible_host"))
                    .and_then(|v| v.as_str())
                {
                    format!("{host} -> {dv}")
                } else {
                    host.clone()
                };
                let body = if is_verbose(result) {
                    format!("  {task_host} {msg}: {}\n", dump(result))
                } else {
                    let mut tr = format!("{task_host} {msg}");
                    if let Some(m) = obj
                        .and_then(|o| o.get("msg"))
                        .filter(|v| !v.is_null())
                        .filter(|v| v.as_str() != Some("All items completed"))
                    {
                        let mt = py_text(m);
                        if !mt.is_empty() {
                            tr += &format!(" | msg: {mt}");
                        }
                    }
                    if let Some(v) = obj
                        .and_then(|o| o.get("stdout"))
                        .filter(|v| !v.is_null() && v.as_str() != Some(""))
                    {
                        tr += &format!(" | stdout: {}", py_text(v));
                    }
                    if let Some(v) = obj
                        .and_then(|o| o.get("stderr"))
                        .filter(|v| !v.is_null() && v.as_str() != Some(""))
                    {
                        tr += &format!(" | stderr: {}", py_text(v));
                    }
                    format!("  {tr}\n")
                };
                if status == "skipped"
                    && !crate::config::get().display_skipped_hosts.unwrap_or(true)
                {
                    return String::new();
                }
                if status == "ok" && !crate::config::get().display_ok_hosts.unwrap_or(true) {
                    return String::new();
                }
                body
            }
            Event::Recap { stats, .. } => {
                let mut out = String::from("\n- Play recap -\n");
                let mut hosts: Vec<&HostStat> = stats.iter().collect();
                hosts.sort_by(|a, b| a.host.cmp(&b.host));
                let c = |name: &str, n: u32, code: &str| -> String {
                    let s = format!("{name}={n:<4}");
                    if self.color && n != 0 {
                        format!("\x1b[{code}m{s}\x1b[0m")
                    } else {
                        s
                    }
                };
                for s in hosts {
                    out += &format!(
                        "  {:<26} : {} {} {} {} {} {}\n",
                        s.host,
                        c("ok", s.ok, "32"),
                        c("changed", s.changed, "33"),
                        c("unreachable", s.unreachable, "31"),
                        c("failed", s.failed, "31"),
                        c("rescued", s.rescued, "32"),
                        c("ignored", s.ignored, "35"),
                    );
                }
                out
            }
        }
    }

    /// `community.general.selective`: only print tasks tagged `print_action` and
    /// failures; other finished tasks are represented by a single `.`.
    fn render_selective(&self, e: &Event) -> String {
        let plen = |s: &str| s.chars().count();
        let header = |name: &str| {
            let line = format!("# {name} ");
            let stars = "*".repeat(120usize.saturating_sub(plen(&line)));
            format!("{line}{stars}\n")
        };
        let indent = |text: &str, n: usize| {
            text.lines()
                .map(|l| format!("{}{l}", " ".repeat(n)))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let val_to_text = |v: &Value| -> String {
            match v {
                Value::String(s) => s.clone(),
                Value::Null => "None".into(),
                Value::Bool(b) => (if *b { "True" } else { "False" }).into(),
                Value::Number(n) => n.to_string(),
                Value::Array(_) | Value::Object(_) => crate::pyfmt::py_repr(v),
            }
        };
        let mut st = self.selective.lock().unwrap();
        match e {
            Event::Banner {
                kind, name, tags, ..
            } => {
                if kind == "TASK" || kind == "RUNNING HANDLER" {
                    st.last_task_name = name.clone();
                    st.tags = tags.clone();
                    st.printed_last_task = false;
                }
                String::new()
            }
            Event::PlaybookStart { .. } | Event::PlaybookEnd { .. } => String::new(),
            Event::Message { text } => format!("{text}\n"),
            Event::HostResult {
                host,
                status,
                result,
                ..
            } => {
                let error = matches!(status.as_str(), "failed" | "unreachable");
                let should_print = error || st.tags.iter().any(|t| t == "print_action");
                if !should_print {
                    if status == "skipped" {
                        return String::new();
                    }
                    st.last_skipped = true;
                    return ".".to_string();
                }
                let mut out = String::new();
                if !st.printed_last_task {
                    if st.last_skipped {
                        out.push('\n');
                    }
                    st.printed_last_task = true;
                    out += &header(&st.last_task_name);
                }
                st.last_skipped = false;
                let obj = result.as_object();
                let get = |k: &str| obj.and_then(|o| o.get(k));
                let msg = get("msg")
                    .or_else(|| get("reason"))
                    .map(val_to_text)
                    .unwrap_or_default();
                let changed = get("changed").and_then(Value::as_bool).unwrap_or(false);
                let change = if error {
                    "FAILED!!!".to_string()
                } else {
                    format!("changed={}", if changed { "True" } else { "False" })
                };
                let spaces = " ".repeat(40usize.saturating_sub(plen(host)));
                let mut line = format!("  * {host}{spaces}- {change}");
                if plen(&msg) < 50 {
                    line.push_str(" -- ");
                    line.push_str(&msg);
                    out += &format!(
                        "{line} {}---------\n",
                        "-".repeat(120usize.saturating_sub(plen(&line)))
                    );
                } else {
                    out += &format!(
                        "{line} {}\n",
                        "-".repeat(120usize.saturating_sub(plen(&line)))
                    );
                    out += &indent(&msg, 4);
                    out.push('\n');
                }
                if let Some(d) = get("diff") {
                    let diff_text = crate::events::render_diff(&Value::Object({
                        let mut m = Map::new();
                        m.insert("diff".into(), d.clone());
                        m
                    }))
                    .trim_end()
                    .to_string();
                    if !diff_text.is_empty() {
                        out += &indent(&diff_text, 4);
                        out.push('\n');
                    }
                }
                let stdout = get("module_stdout").map(val_to_text).unwrap_or_default();
                if !stdout.is_empty() {
                    out += &indent(&stdout, 4);
                    out.push('\n');
                }
                let mut stderr_parts: Vec<String> = vec![];
                for k in ["exception", "module_stderr"] {
                    if let Some(v) = get(k) {
                        let s = val_to_text(v);
                        if !s.is_empty() {
                            stderr_parts.push(s);
                        }
                    }
                }
                let stderr = stderr_parts.join("\n");
                if !stderr.is_empty() {
                    out += &indent(&stderr, 4);
                    out.push('\n');
                }
                out
            }
            Event::Recap { stats, .. } => {
                let mut out = "\n".to_string();
                st.printed_last_task = false;
                if st.last_skipped {
                    out.push('\n');
                }
                st.last_skipped = false;
                out += &header("STATS");
                let mut rows: Vec<&HostStat> = stats.iter().collect();
                rows.sort_by(|a, b| a.host.cmp(&b.host));
                let max_len = rows.iter().map(|s| plen(&s.host)).max().unwrap_or(0);
                for s in rows {
                    let pad = max_len.saturating_sub(plen(&s.host));
                    out += &format!(
                        "{}{} : ok={}\tchanged={}\tfailed={}\tunreachable={}\trescued={}\tignored={}\n",
                        s.host,
                        " ".repeat(pad),
                        s.ok,
                        s.changed,
                        s.failed,
                        s.unreachable,
                        s.rescued,
                        s.ignored
                    );
                }
                out
            }
        }
    }

    /// `minimal` / `oneline` callbacks: one record per host result, no banners or recap.
    fn render_terse(&self, e: &Event) -> String {
        let Event::HostResult {
            host,
            status,
            module,
            result,
            ..
        } = e
        else {
            return String::new();
        };
        let mut obj = result.as_object().cloned().unwrap_or_default();
        for k in [
            "_ansible_delegated_to",
            "_ansible_no_log",
            "_ansible_verbose_always",
            "ansible_loop_var",
            "ansible_parsed",
            "warnings",
            "failed",
            "invocation",
            "exception",
            "diff",
        ] {
            obj.remove(k);
        }
        let oneline = self.style == Style::Oneline;
        let no_json = ["command", "shell", "script", "raw"].contains(&module.as_str());
        let g = |k: &str| {
            obj.get(k)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let dump = |o: &Map<String, Value>, pretty: bool| -> String {
            let v = Value::Object(o.clone());
            if oneline {
                // oneline keeps the 4-space indent only for results Ansible always prints verbosely
                let t = if pretty {
                    pretty4(&v)
                } else {
                    pyjson(&v).replace(", ", ",")
                };
                t.replace('\n', "")
            } else {
                pretty4(&v)
            }
        };
        if status == "skipped" {
            return format!("{host} | SKIPPED\n");
        }
        let caption = match status.as_str() {
            "changed" => "CHANGED",
            "ok" => "SUCCESS",
            "unreachable" => "UNREACHABLE!",
            _ => "FAILED",
        };
        if no_json
            && status != "unreachable"
            && obj.contains_key("rc")
            && !obj.contains_key("ansible_job_id")
        {
            let rc = obj.get("rc").map(|v| v.to_string()).unwrap_or("-1".into());
            return if oneline {
                let mut line = format!("{host} | {caption} | rc={rc} |");
                if !g("stdout").is_empty() {
                    line += &format!(" (stdout) {}", g("stdout").replace('\n', "\\n"));
                }
                if !g("stderr").is_empty() {
                    line += &format!(" (stderr) {}", g("stderr").replace('\n', "\\n"));
                }
                line + "\n"
            } else {
                format!(
                    "{host} | {caption} | rc={rc} >>\n{}{}{}\n",
                    g("stdout"),
                    g("stderr"),
                    g("msg")
                )
            };
        }
        let mut shown = obj.clone();
        if !oneline && module == "debug" {
            shown.remove("changed");
        }
        let cap = if matches!(status.as_str(), "failed" | "unreachable") && !caption.ends_with('!')
        {
            format!("{caption}!")
        } else {
            caption.to_string()
        };
        let verbose_always = module == "debug";
        format!("{host} | {cap} => {}\n", dump(&shown, verbose_always))
    }
}

/// Text of the `diff` entries of a module result (printed before the result line, like Ansible).
fn render_diff(result: &Value) -> String {
    let entries: Vec<&Value> = match result.get("diff") {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(o @ Value::Object(_)) => vec![o],
        _ => vec![],
    };
    let mut out = String::new();
    for e in entries {
        let g = |k: &str| e.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let hdr = |k: &str, word: &str| -> String {
            match e.get(k).and_then(|v| v.as_str()) {
                None => word.to_string(),
                Some(h) if h.starts_with(word) => h.to_string(),
                Some(h) => format!("{word}: {h}"),
            }
        };
        out.push_str(&crate::pyfmt::unified_diff(
            g("before"),
            g("after"),
            &hdr("before_header", "before"),
            &hdr("after_header", "after"),
        ));
    }
    out
}

/// JSON with 4-space indentation (like Ansible's debug output).
/// Recursively sort object keys (Ansible's callbacks print results with sorted keys).
pub fn sorted(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            Value::Object(
                keys.into_iter()
                    .map(|k| (k.clone(), sorted(&o[k])))
                    .collect(),
            )
        }
        Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
        other => other.clone(),
    }
}

pub fn pretty4(v: &Value) -> String {
    let v = &sorted(v);
    let mut buf = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, fmt);
    let _ = serde::Serialize::serialize(v, &mut ser);
    String::from_utf8(buf).unwrap_or_default()
}

/// Python `json.dumps` text (", " / ": " separators) keeping key order.
pub fn pyjson_unsorted(v: &Value) -> String {
    pyjson_inner(v)
}

/// JSON with Python-style separators (", " and ": "), like Ansible's default callback.
pub fn pyjson(v: &Value) -> String {
    pyjson_inner(&sorted(v))
}

fn pyjson_inner(v: &Value) -> String {
    struct Py;
    impl serde_json::ser::Formatter for Py {
        fn begin_array_value<W: ?Sized + std::io::Write>(
            &mut self,
            w: &mut W,
            first: bool,
        ) -> std::io::Result<()> {
            if first { Ok(()) } else { w.write_all(b", ") }
        }
        fn begin_object_key<W: ?Sized + std::io::Write>(
            &mut self,
            w: &mut W,
            first: bool,
        ) -> std::io::Result<()> {
            if first { Ok(()) } else { w.write_all(b", ") }
        }
        fn begin_object_value<W: ?Sized + std::io::Write>(
            &mut self,
            w: &mut W,
        ) -> std::io::Result<()> {
            w.write_all(b": ")
        }
    }
    let mut buf = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, Py);
    let _ = serde::Serialize::serialize(v, &mut ser);
    String::from_utf8(buf).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pyjson_uses_python_separators() {
        assert_eq!(
            pyjson(&serde_json::json!({"a": [1, 2], "b": "x"})),
            r#"{"a": [1, 2], "b": "x"}"#
        );
    }

    #[test]
    fn events_serialize_with_tag() {
        let e = Event::Banner {
            kind: "TASK".into(),
            name: "x".into(),
            role: None,
            tags: Vec::new(),
            hosts: Vec::new(),
        };
        let j = serde_json::to_value(&e).unwrap();
        assert_eq!(j["event"], "banner");
        assert_eq!(j["kind"], "TASK");
    }

    fn host_result(module: &str, status: &str, result: Value) -> Event {
        Event::HostResult {
            host: "w1".into(),
            status: status.into(),
            module: module.into(),
            item: None,
            ignored: false,
            result,
        }
    }

    #[test]
    fn minimal_and_oneline_styles_match_ansible() {
        let sink = |style| ConsoleSink {
            color: false,
            verbose: 0,
            style,
            json: Default::default(),
            selective: Default::default(),
            dense: Default::default(),
        };
        let dbg = host_result(
            "debug",
            "ok",
            serde_json::json!({"changed": false, "msg": "hi"}),
        );
        assert_eq!(
            sink(Style::Minimal).render(&dbg),
            "w1 | SUCCESS => {\n    \"msg\": \"hi\"\n}\n"
        );
        assert_eq!(
            sink(Style::Oneline).render(&dbg),
            "w1 | SUCCESS => {    \"changed\": false,    \"msg\": \"hi\"}\n"
        );
        let cmd = host_result(
            "command",
            "changed",
            serde_json::json!({"changed": true, "rc": 0, "stdout": "out", "stderr": ""}),
        );
        assert_eq!(
            sink(Style::Minimal).render(&cmd),
            "w1 | CHANGED | rc=0 >>\nout\n"
        );
        let skip = host_result("debug", "skipped", serde_json::json!({"skipped": true}));
        assert_eq!(sink(Style::Minimal).render(&skip), "w1 | SKIPPED\n");
        assert_eq!(sink(Style::Null).render(&skip), "");
    }

    #[test]
    fn json_style_prints_one_document_on_recap() {
        let sink = ConsoleSink {
            color: false,
            verbose: 0,
            style: Style::Json,
            json: Default::default(),
            selective: Default::default(),
            dense: Default::default(),
        };
        let ev = |e: Event| sink.render(&e);
        assert_eq!(
            ev(Event::Banner {
                kind: "PLAY".into(),
                name: "p".into(),
                role: None,
                tags: Vec::new(),
                hosts: Vec::new(),
            }),
            ""
        );
        ev(Event::Banner {
            kind: "TASK".into(),
            name: "t".into(),
            role: None,
            tags: Vec::new(),
            hosts: Vec::new(),
        });
        ev(host_result(
            "debug",
            "ok",
            serde_json::json!({"changed": false, "msg": "hi"}),
        ));
        let out = ev(Event::Recap {
            stats: vec![HostStat {
                host: "w1".into(),
                ok: 1,
                changed: 0,
                unreachable: 0,
                failed: 0,
                skipped: 0,
                rescued: 0,
                ignored: 0,
            }],
            custom: Default::default(),
        });
        let doc: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(doc["plays"][0]["tasks"][0]["task"]["name"], "t");
        assert_eq!(doc["plays"][0]["tasks"][0]["hosts"]["w1"]["msg"], "hi");
        assert_eq!(
            doc["plays"][0]["tasks"][0]["hosts"]["w1"]["action"],
            "debug"
        );
        assert_eq!(doc["stats"]["w1"]["ok"], 1);
    }

    #[test]
    fn yaml_result_format_indents_failed_body() {
        let sink = ConsoleSink {
            color: false,
            verbose: 0,
            style: Style::Yaml,
            json: Default::default(),
            selective: Default::default(),
            dense: Default::default(),
        };
        let e = host_result(
            "fail",
            "failed",
            serde_json::json!({"changed": false, "failed": true, "msg": "boom"}),
        );
        assert_eq!(
            sink.render(&e),
            "fatal: [w1]: FAILED! => \n    changed: false\n    msg: boom\n"
        );
    }

    #[test]
    fn memory_sink_collects() {
        let m = MemorySink::default();
        m.emit(&Event::Message { text: "hi".into() });
        assert_eq!(m.0.lock().unwrap().len(), 1);
    }
}
