//! community.general.pids: process IDs by name or regex pattern.
//!
//! Mirrors the module's psutil-based logic: `name` matches the process name or
//! the first cmdline argument case-insensitively; `pattern` regex-searches the
//! process name, the basename of its executable, and the space-joined cmdline.
//! Process attributes are read from /proc on Linux (psutil's source of truth)
//! and from `ps` on platforms without /proc.
use super::*;

struct ProcInfo {
    pid: i64,
    name: String,
    exe: String,
    cmdline: Vec<String>,
}

fn b64_decode(s: &str) -> String {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(s.trim())
        .unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// psutil's `Process.cmdline()` parsing of /proc/<pid>/cmdline.
fn split_cmdline(raw: &str) -> Vec<String> {
    if raw.is_empty() {
        return Vec::new();
    }
    // a trailing NUL (or space, for processes that rewrite their cmdline)
    // terminates the list; args are separated by NULs
    let (sep, mut data) = if raw.ends_with('\0') {
        ('\0', raw.to_string())
    } else {
        (' ', raw.to_string())
    };
    if data.ends_with(sep) {
        data.pop();
    }
    let mut parts: Vec<String> = data.split(sep).map(String::from).collect();
    if sep == '\0' && parts.len() == 1 && data.contains(' ') {
        parts = data.split(' ').map(String::from).collect();
    }
    parts
}

/// Enumerate processes on the target. Output is tab-separated:
/// pid, base64(name), base64(exe), base64(cmdline-bytes), source (p=/proc, s=ps).
const LIST_PROCS: &str = r#"
b64() { if base64 -w0 </dev/null >/dev/null 2>&1; then base64 -w0; else base64 | tr -d '\n'; fi; }
if [ -d /proc/self ]; then
  for d in /proc/[0-9]*; do
    pid=${d##*/}
    [ -r "$d/stat" ] || continue
    stat=$(cat "$d/stat" 2>/dev/null) || continue
    rest=${stat#*(}
    nm=${rest%)*}
    exe=$(readlink "$d/exe" 2>/dev/null || true)
    cmd=""
    if [ -r "$d/cmdline" ]; then cmd=$(b64 < "$d/cmdline" 2>/dev/null); fi
    printf '%s\t%s\t%s\t%s\tp\n' "$pid" "$(printf '%s' "$nm" | b64)" "$(printf '%s' "$exe" | b64)" "$cmd"
  done
else
  ps -axo pid=,comm=,args= | while read -r pid comm args; do
    printf '%s\t%s\t%s\t%s\ts\n' "$pid" "$(printf '%s' "$comm" | b64)" "" "$(printf '%s' "$args" | b64)"
  done
fi
"#;

fn list_procs(ctx: &Ctx) -> Result<Vec<ProcInfo>> {
    let out = ctx.conn.exec(&format!("sh -c {}", q(LIST_PROCS)))?;
    if out.rc != 0 {
        return Err(anyhow!(
            "pids: process listing failed: {}",
            out.stderr.trim()
        ));
    }
    let mut v = Vec::new();
    for line in out.stdout.lines() {
        let mut it = line.split('\t');
        let (Some(pid), Some(nm), Some(exe), Some(cmd), Some(kind)) =
            (it.next(), it.next(), it.next(), it.next(), it.next())
        else {
            continue;
        };
        let Ok(pid) = pid.trim().parse::<i64>() else {
            continue;
        };
        let name = b64_decode(nm);
        let mut exe = b64_decode(exe);
        let cmdline = if kind.trim() == "p" {
            split_cmdline(&b64_decode(cmd))
        } else {
            // `ps` fallback: args arrive as a single space-joined string
            let parts: Vec<String> = b64_decode(cmd)
                .split_whitespace()
                .map(String::from)
                .collect();
            if exe.is_empty()
                && let Some(first) = parts.first()
                && first.starts_with('/')
            {
                exe = first.clone();
            }
            parts
        };
        v.push(ProcInfo {
            pid,
            name,
            exe,
            cmdline,
        });
    }
    Ok(v)
}

fn compare_lower(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

pub(super) fn pids(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name");
    let pattern = st(a, "pattern");
    let ignore_case = bo(a, "ignore_case", false);
    if name.is_none() && pattern.is_none() {
        return Ok(fail("one of the following is required: name, pattern"));
    }
    if name.is_some() && pattern.is_some() {
        return Ok(fail("parameters are mutually exclusive: name|pattern"));
    }
    let procs = list_procs(ctx)?;
    let mut out: Vec<i64> = Vec::new();
    if let Some(want) = name {
        for p in &procs {
            let matches = compare_lower(&p.name, &want)
                || p.cmdline
                    .first()
                    .map(|c| compare_lower(c, &want))
                    .unwrap_or(false);
            if matches {
                out.push(p.pid);
            }
        }
    } else {
        let orig = pattern.unwrap_or_default();
        let pat = if ignore_case {
            format!("(?i){orig}")
        } else {
            orig.clone()
        };
        let re = match crate::pyre::PyRegex::new(&pat, false) {
            Ok(r) => r,
            Err(e) => {
                return Ok(fail(format!(
                    "'{orig}' is not a valid regular expression: {e}"
                )));
            }
        };
        for p in &procs {
            let mut m = re.is_match(&p.name);
            if !m && !p.exe.is_empty() {
                let base = p.exe.rsplit('/').next().unwrap_or("");
                if !base.is_empty() {
                    m = re.is_match(base);
                }
            }
            if !m && !p.cmdline.is_empty() {
                m = re.is_match(&p.cmdline.join(" "));
            }
            if m {
                out.push(p.pid);
            }
        }
    }
    let mut r = res(false);
    r.insert(
        "pids".into(),
        Value::Array(out.into_iter().map(Value::from).collect()),
    );
    Ok(r)
}
