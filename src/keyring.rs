//! Native `community.general.keyring` lookup backed by OS credential tools.
use serde_json::{Map, Value};
use std::process::Command;

fn missing_backend() -> String {
    "Can't LOOKUP(keyring): missing required python library 'keyring'".into()
}

fn not_found(service: &str, user: &str) -> String {
    format!("servicename: {service} for user {user} not found")
}

fn linux_lookup(service: &str, user: &str) -> Option<Result<String, String>> {
    let tool = which("secret-tool")?;
    let o = Command::new(tool)
        .args(["lookup", "service", service, "username", user])
        .output()
        .ok()?;
    Some(if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim_end().to_string())
    } else {
        Err(not_found(service, user))
    })
}

fn macos_lookup(service: &str, user: &str) -> Option<Result<String, String>> {
    let tool = which("security")?;
    let o = Command::new(tool)
        .args(["find-generic-password", "-s", service, "-a", user, "-w"])
        .output()
        .ok()?;
    Some(if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).trim_end().to_string())
    } else {
        Err(not_found(service, user))
    })
}

fn windows_lookup(service: &str, user: &str) -> Option<Result<String, String>> {
    let ps = which("powershell").or_else(|| which("pwsh"))?;
    let sq = |s: &str| s.replace('\'', "''");
    let script = format!(
        r#"$src = @'
using System;
using System.Runtime.InteropServices;
public class OmpCred {{
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
  public struct CREDENTIAL {{
    public int Flags; public int Type; public string TargetName; public string Comment;
    public long LastWritten; public int CredentialBlobSize; public IntPtr CredentialBlob;
    public int Persist; public int AttributeCount; public IntPtr Attributes;
    public string TargetAlias; public string UserName;
  }}
  [DllImport("advapi32.dll", SetLastError=true, CharSet=CharSet.Unicode)]
  public static extern bool CredRead(string target, int type, int flags, out IntPtr credential);
  [DllImport("advapi32.dll")]
  public static extern void CredFree(IntPtr buffer);
  public static string Read(string target, string user) {{
    IntPtr p;
    if (!CredRead(target, 1, 0, out p)) return "";
    try {{
      var c = Marshal.PtrToStructure<CREDENTIAL>(p);
      if (c.UserName != user) return "";
      byte[] b = new byte[c.CredentialBlobSize];
      Marshal.Copy(c.CredentialBlob, b, 0, b.Length);
      return System.Text.Encoding.Unicode.GetString(b);
    }} finally {{ CredFree(p); }}
  }}
}}
'@
Add-Type -TypeDefinition $src
[OmpCred]::Read('{}','{}')
"#,
        sq(service),
        sq(user)
    );
    let o = Command::new(ps)
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .ok()?;
    Some(if o.status.success() {
        let s = String::from_utf8_lossy(&o.stdout).trim_end().to_string();
        if s.is_empty() {
            Err(not_found(service, user))
        } else {
            Ok(s)
        }
    } else {
        Err(not_found(service, user))
    })
}

fn which(name: &str) -> Option<std::path::PathBuf> {
    if cfg!(windows) {
        let paths = std::env::var_os("PATH")?;
        for p in std::env::split_paths(&paths) {
            for ext in ["exe", "cmd", "bat"] {
                let c = p.join(format!("{name}.{ext}"));
                if c.is_file() {
                    return Some(c);
                }
            }
            let c = p.join(name);
            if c.is_file() {
                return Some(c);
            }
        }
        return None;
    }
    let paths = std::env::var_os("PATH")?;
    for p in std::env::split_paths(&paths) {
        let c = p.join(name);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if c.is_file()
                && std::fs::metadata(&c)
                    .map(|m| m.permissions().mode() & 0o111 != 0)
                    .unwrap_or(false)
            {
                return Some(c);
            }
        }
        #[cfg(not(unix))]
        {
            if c.is_file() {
                return Some(c);
            }
        }
    }
    None
}

pub fn lookup(args: &[Value], kw: &Map<String, Value>) -> Result<Vec<Value>, String> {
    if kw.contains_key("_terms") {
        return Err("The '_terms' keyword argument is not supported, you must provide terms as positional arguments: use lookup('community.general.keyring', arg1, arg2) instead of lookup('community.general.keyring', _terms=[arg1, arg2])".into());
    }
    let mut out = vec![];
    for term in args {
        let text = match term {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        let parts: Vec<&str> = text.split_whitespace().collect();
        if parts.len() < 2 {
            return Err("list index out of range".into());
        }
        let (service, user) = (parts[0], parts[1]);
        let res = if cfg!(target_os = "macos") {
            macos_lookup(service, user).unwrap_or_else(|| Err(missing_backend()))
        } else if cfg!(target_os = "windows") {
            windows_lookup(service, user).unwrap_or_else(|| Err(missing_backend()))
        } else {
            linux_lookup(service, user).unwrap_or_else(|| Err(missing_backend()))
        };
        out.push(Value::String(res?));
    }
    Ok(out)
}
