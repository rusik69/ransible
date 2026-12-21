//! Connections: local shell, ssh (system `ssh` with ControlMaster), docker/podman exec,
//! and an injectable mock for unit tests.
use crate::template::shell_quote;
use anyhow::{Result, anyhow};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;

pub type MockFn = dyn Fn(&str, Option<&[u8]>) -> Output + Send + Sync;

#[derive(Clone)]
pub struct Mock(pub Arc<MockFn>);

impl std::fmt::Debug for Mock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Mock")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Local,
    Ssh,
    /// `docker` / `podman` / `nerdctl` exec into a running container (host = container name)
    Container(String),
    /// other "exec into something" transports; `String` is the plugin name
    /// (`kubectl`, `lxc`, `chroot`, `buildah`)
    Exec(String),
}

#[derive(Clone, Debug)]
pub struct Conn {
    pub kind: Kind,
    /// true for the local connection (kept for module code that needs it)
    pub local: bool,
    pub host: String,
    pub port: Option<u16>,
    pub user: Option<String>,
    pub key: Option<String>,
    pub password: Option<String>,
    pub ssh_args: Option<String>,
    pub become_user: Option<String>, // Some(user) when become is active
    pub become_method: String,
    pub become_password: Option<String>,
    pub become_flags: Option<String>,
    pub become_exe: Option<String>,
    /// retries on ssh connection failure (rc 255), `ansible_ssh_retries`
    pub retries: u32,
    /// transport specific settings (`kubectl_namespace`, `kubectl_container`, `kubectl_context`)
    pub opts: Vec<(String, String)>,
    pub env: Vec<(String, String)>,
    /// connection plugin name that ransible does not implement (winrm, psrp,
    /// paramiko_ssh, unknown plugins): exec fails loudly instead of falling back to ssh.
    pub unsupported: Option<String>,
    pub mock: Option<Mock>,
}

#[derive(Clone, Debug, Default)]
pub struct Output {
    pub rc: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Conn {
    /// A connection whose commands are answered by `f` (unit tests).
    #[allow(dead_code)]
    pub fn mock(f: impl Fn(&str, Option<&[u8]>) -> Output + Send + Sync + 'static) -> Conn {
        Conn {
            kind: Kind::Local,
            local: true,
            host: "mock".into(),
            port: None,
            user: None,
            key: None,
            password: None,
            ssh_args: None,
            become_user: None,
            become_method: "sudo".into(),
            become_password: None,
            become_flags: None,
            become_exe: None,
            retries: 0,
            opts: vec![],
            env: vec![],
            unsupported: None,
            mock: Some(Mock(Arc::new(f))),
        }
    }

    fn ssh_base(&self) -> Command {
        let cfg = crate::config::get();
        let use_pass = self.password.is_some() && have("sshpass");
        let mut c = if use_pass {
            let mut c = Command::new("sshpass");
            c.arg("-e")
                .env("SSHPASS", self.password.clone().unwrap_or_default())
                .arg("ssh");
            c
        } else {
            Command::new("ssh")
        };
        if !use_pass {
            c.args(["-o", "BatchMode=yes"]);
        }
        c.args([
            "-o",
            if cfg.host_key_checking == Some(false) {
                "StrictHostKeyChecking=no"
            } else {
                "StrictHostKeyChecking=accept-new"
            },
        ]);
        if let Some(t) = cfg.timeout {
            c.args(["-o", &format!("ConnectTimeout={t}")]);
        }
        if let Some(a) = &cfg.ssh_args {
            c.args(a.split_whitespace());
        }
        c.args(["-o", "ControlMaster=auto", "-o", "ControlPersist=60s"]);
        c.args(["-o", "ControlPath=/tmp/ransible-%C"]);
        if let Some(p) = self.port {
            c.args(["-p", &p.to_string()]);
        }
        if let Some(k) = &self.key {
            c.args(["-i", k]);
        }
        if let Some(a) = &self.ssh_args {
            c.args(a.split_whitespace());
        }
        let target = match &self.user {
            Some(u) => format!("{u}@{}", self.host),
            None => self.host.clone(),
        };
        c.arg(target);
        c
    }

    fn wrap(&self, cmd: &str, use_become: bool) -> String {
        let mut full = String::new();
        for (k, v) in &self.env {
            // exported (not a command prefix) so `$VAR` inside the command itself sees it
            full.push_str(&format!("export {k}={}; ", shell_quote(v)));
        }
        full.push_str(cmd);
        match (&self.become_user, use_become) {
            (Some(u), true) => {
                let inner = format!("sh -c {}", shell_quote(&full));
                let flags = self
                    .become_flags
                    .as_deref()
                    .map(|f| format!("{f} "))
                    .unwrap_or_default();
                let exe = |d: &str| self.become_exe.clone().unwrap_or_else(|| d.to_string());
                match self.become_method.as_str() {
                    "su" => format!("{} {flags}- {u} -c {}", exe("su"), shell_quote(&full)),
                    "doas" => format!("{} {flags}-u {u} {inner}", exe("doas")),
                    "pbrun" => format!("{} {flags}-u {u} {inner}", exe("pbrun")),
                    "dzdo" => format!("{} {flags}-u {u} {inner}", exe("dzdo")),
                    "pfexec" => format!("{} {flags}{inner}", exe("pfexec")),
                    "ksu" => format!("{} {u} {flags}-e {inner}", exe("ksu")),
                    "machinectl" => format!(
                        "{} {flags}shell {u}@ /bin/sh -c {}",
                        exe("machinectl"),
                        shell_quote(&full)
                    ),
                    "sudo" if self.become_password.is_some() => {
                        format!("{} -S -p '' -H {flags}-u {u} {inner}", exe("sudo"))
                    }
                    _ => format!("{} -n -H {flags}-u {u} {inner}", exe("sudo")),
                }
            }
            _ => full,
        }
    }

    fn command(&self, wrapped: &str) -> Command {
        let opt = |k: &str| {
            self.opts
                .iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.clone())
        };
        match &self.kind {
            Kind::Local => {
                let mut c = Command::new("/bin/sh");
                c.arg("-c").arg(wrapped);
                c
            }
            Kind::Ssh => {
                let mut c = self.ssh_base();
                c.arg(format!("/bin/sh -c {}", shell_quote(wrapped)));
                c
            }
            Kind::Container(rt) => {
                let mut c = Command::new(rt);
                c.args(["exec", "-i"]);
                if let Some(u) = &self.user {
                    c.args(["-u", u]);
                }
                c.arg(&self.host).args(["sh", "-c", wrapped]);
                c
            }
            Kind::Exec(plugin) => match plugin.as_str() {
                "kubectl" => {
                    let mut c = Command::new("kubectl");
                    if let Some(ctx) = opt("kubectl_context") {
                        c.args(["--context", &ctx]);
                    }
                    if let Some(n) = opt("kubectl_namespace") {
                        c.args(["-n", &n]);
                    }
                    c.args(["exec", "-i"]);
                    if let Some(k) = opt("kubectl_container") {
                        c.args(["-c", &k]);
                    }
                    c.arg(&self.host).args(["--", "sh", "-c", wrapped]);
                    c
                }
                "lxc" | "lxd" => {
                    let mut c = Command::new("lxc");
                    c.arg("exec");
                    if let Some(r) = opt("lxc_remote") {
                        c.arg(format!("{r}:{}", self.host));
                    } else {
                        c.arg(&self.host);
                    }
                    c.args(["--", "sh", "-c", wrapped]);
                    c
                }
                "chroot" => {
                    let mut c = Command::new("chroot");
                    c.arg(&self.host).args(["sh", "-c", wrapped]);
                    c
                }
                _ => {
                    // buildah
                    let mut c = Command::new("buildah");
                    c.args(["run", &self.host, "--", "sh", "-c", wrapped]);
                    c
                }
            },
        }
    }

    fn run(&self, cmd: &str, stdin: Option<&[u8]>, use_become: bool) -> Result<Output> {
        if let Some(u) = &self.unsupported {
            anyhow::bail!("{u}");
        }
        if let Some(m) = &self.mock {
            return Ok((m.0)(cmd, stdin));
        }
        let wrapped = self.wrap(cmd, use_become);
        // sudo -S reads the password from the first stdin line
        let mut input: Option<Vec<u8>> = stdin.map(|s| s.to_vec());
        if use_become
            && self.become_user.is_some()
            && self.become_method == "sudo"
            && let Some(pw) = &self.become_password
        {
            let mut v = format!("{pw}\n").into_bytes();
            v.extend(input.unwrap_or_default());
            input = Some(v);
        }
        let mut attempt = 0;
        loop {
            let mut c = self.command(&wrapped);
            c.stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
            let mut child = c.spawn().map_err(|e| anyhow!("failed to spawn: {e}"))?;
            let data = input.clone();
            let writer = data.map(|data| {
                let mut si = child.stdin.take().unwrap();
                std::thread::spawn(move || {
                    let _ = si.write_all(&data);
                })
            });
            let o = child.wait_with_output()?;
            if let Some(h) = writer {
                let _ = h.join();
            }
            let rc = o.status.code().unwrap_or(-1);
            // ssh exits 255 when the connection itself failed: retry like `ansible_ssh_retries`
            if rc == 255 && self.kind == Kind::Ssh && attempt < self.retries {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_secs(1));
                continue;
            }
            return Ok(Output {
                rc,
                stdout: String::from_utf8_lossy(&o.stdout).into(),
                stderr: String::from_utf8_lossy(&o.stderr).into(),
            });
        }
    }

    /// Run a shell command (honours become).
    pub fn exec(&self, cmd: &str) -> Result<Output> {
        self.run(cmd, None, true)
    }

    pub fn exec_stdin(&self, cmd: &str, stdin: &[u8]) -> Result<Output> {
        self.run(cmd, Some(stdin), true)
    }

    /// Read raw bytes (binary-safe) of a remote file.
    pub fn get_bytes(&self, path: &str) -> Result<Option<Vec<u8>>> {
        let cmd = format!("test -e {p} && cat {p}", p = shell_quote(path));
        if let Some(m) = &self.mock {
            let o = (m.0)(&cmd, None);
            return Ok(if o.rc == 0 {
                Some(o.stdout.into_bytes())
            } else {
                None
            });
        }
        let wrapped = self.wrap(&cmd, true);
        let mut input = None;
        if self.become_user.is_some() && self.become_method == "sudo" {
            input = self
                .become_password
                .as_ref()
                .map(|p| format!("{p}\n").into_bytes());
        }
        let mut c = self.command(&wrapped);
        c.stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        let mut child = c.spawn()?;
        if let Some(d) = input {
            let mut si = child.stdin.take().unwrap();
            std::thread::spawn(move || {
                let _ = si.write_all(&d);
            });
        }
        let o = child.wait_with_output()?;
        if !o.status.success() {
            return Ok(None);
        }
        Ok(Some(o.stdout))
    }

    /// Write a remote file atomically-ish.
    /// Like [`put`], but with `unsafe_writes` an in-place write is the fallback when the atomic
    /// rename fails (bind-mounted single files, immutable directories).
    pub fn put_unsafe_ok(
        &self,
        path: &str,
        data: &[u8],
        mode: Option<&str>,
        unsafe_writes: bool,
    ) -> Result<()> {
        match self.put(path, data, mode) {
            Ok(()) => Ok(()),
            Err(_) if unsafe_writes => {
                let o = self.run(&format!("cat > {}", shell_quote(path)), Some(data), true)?;
                if o.rc != 0 {
                    return Err(anyhow!("failed to write {path}: {}", o.stderr.trim()));
                }
                if let Some(m) = mode {
                    let _ = self.run(&format!("chmod {m} {}", shell_quote(path)), None, true);
                }
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    pub fn put(&self, path: &str, data: &[u8], mode: Option<&str>) -> Result<()> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp = format!(
            "{path}.ransible.{}.{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let mut cmd = format!(
            "cat > {t} && mv -f {t} {p}",
            t = shell_quote(&tmp),
            p = shell_quote(path)
        );
        if let Some(m) = mode {
            cmd = format!(
                "cat > {t} && chmod {m} {t} && mv -f {t} {p}",
                t = shell_quote(&tmp),
                p = shell_quote(path)
            );
        }
        let o = self.run(&cmd, Some(data), true)?;
        if o.rc != 0 {
            return Err(anyhow!("failed to write {path}: {}", o.stderr.trim()));
        }
        Ok(())
    }
}

fn have(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(method: &str) -> Conn {
        let mut c = Conn::mock(|_, _| Output::default());
        c.mock = None;
        c.become_user = Some("app".into());
        c.become_method = method.into();
        c
    }

    #[test]
    fn become_methods_wrap_the_command() {
        let c = conn("sudo");
        assert_eq!(c.wrap("id", true), "sudo -n -H -u app sh -c id");
        assert_eq!(c.wrap("id", false), "id");
        assert_eq!(conn("doas").wrap("id", true), "doas -u app sh -c id");
        assert_eq!(conn("pbrun").wrap("id", true), "pbrun -u app sh -c id");
        assert_eq!(conn("su").wrap("id", true), "su - app -c id");
        let mut c = conn("sudo");
        c.become_flags = Some("-E".into());
        c.become_exe = Some("/opt/sudo".into());
        assert_eq!(c.wrap("id", true), "/opt/sudo -n -H -E -u app sh -c id");
    }

    #[test]
    fn exec_transports_build_their_argv() {
        let argv = |c: &Conn| -> Vec<String> {
            let cmd = c.command("true");
            std::iter::once(cmd.get_program().to_string_lossy().into_owned())
                .chain(cmd.get_args().map(|a| a.to_string_lossy().into_owned()))
                .collect()
        };
        let mut c = conn("sudo");
        c.host = "pod-1".into();
        c.kind = Kind::Exec("kubectl".into());
        c.opts = vec![
            ("kubectl_namespace".into(), "prod".into()),
            ("kubectl_container".into(), "app".into()),
        ];
        assert_eq!(
            argv(&c),
            [
                "kubectl", "-n", "prod", "exec", "-i", "-c", "app", "pod-1", "--", "sh", "-c",
                "true"
            ]
        );
        c.kind = Kind::Exec("lxc".into());
        assert_eq!(argv(&c), ["lxc", "exec", "pod-1", "--", "sh", "-c", "true"]);
        c.kind = Kind::Exec("chroot".into());
        assert_eq!(argv(&c), ["chroot", "pod-1", "sh", "-c", "true"]);
        c.kind = Kind::Exec("buildah".into());
        assert_eq!(
            argv(&c),
            ["buildah", "run", "pod-1", "--", "sh", "-c", "true"]
        );
    }

    #[test]
    fn container_plugins_and_kubectl_context_build_argv() {
        let argv = |c: &Conn| -> Vec<String> {
            let cmd = c.command("true");
            std::iter::once(cmd.get_program().to_string_lossy().into_owned())
                .chain(cmd.get_args().map(|a| a.to_string_lossy().into_owned()))
                .collect()
        };
        let mut c = Conn::mock(|_, _| Output::default());
        c.mock = None;
        c.host = "web".into();
        c.kind = Kind::Container("podman".into());
        assert_eq!(
            argv(&c),
            ["podman", "exec", "-i", "web", "sh", "-c", "true"]
        );
        c.kind = Kind::Container("docker".into());
        c.user = Some("app".into());
        assert_eq!(
            argv(&c),
            [
                "docker", "exec", "-i", "-u", "app", "web", "sh", "-c", "true"
            ]
        );
        c.kind = Kind::Exec("kubectl".into());
        c.opts = vec![
            ("kubectl_namespace".into(), "prod".into()),
            ("kubectl_context".into(), "ctx1".into()),
            ("kubectl_container".into(), "sidecar".into()),
        ];
        assert_eq!(
            argv(&c),
            [
                "kubectl",
                "--context",
                "ctx1",
                "-n",
                "prod",
                "exec",
                "-i",
                "-c",
                "sidecar",
                "web",
                "--",
                "sh",
                "-c",
                "true"
            ]
        );
    }
}
