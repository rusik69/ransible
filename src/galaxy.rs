//! `ransible galaxy install`: install roles from requirements.yml (git sources or galaxy.ansible.com).
use crate::playbook::read_yaml;
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, PartialEq)]
pub struct RoleReq {
    pub name: String,
    pub src: String,
    pub version: Option<String>,
}

pub fn default_roles_path() -> PathBuf {
    if let Some(rp) = &crate::config::get().roles_path
        && let Some(first) = rp.split(':').next()
    {
        return PathBuf::from(first);
    }
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".ansible/roles")
}

/// Parse a requirements file (list form, or `{roles: [...], collections: [...]}`).
pub fn parse_requirements(v: &Value) -> (Vec<RoleReq>, Vec<String>) {
    let (roles_v, colls_v) = match v {
        Value::Array(a) => (a.clone(), vec![]),
        Value::Object(o) => (
            o.get("roles")
                .and_then(|r| r.as_array())
                .cloned()
                .unwrap_or_default(),
            o.get("collections")
                .and_then(|r| r.as_array())
                .cloned()
                .unwrap_or_default(),
        ),
        _ => (vec![], vec![]),
    };
    let mut roles = vec![];
    for r in roles_v {
        match r {
            Value::String(s) => roles.push(RoleReq {
                name: derive_name(&s),
                src: s,
                version: None,
            }),
            Value::Object(o) => {
                let src = o
                    .get("src")
                    .or(o.get("name"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
                if src.is_empty() {
                    continue;
                }
                let name = o
                    .get("name")
                    .and_then(|x| x.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| derive_name(&src));
                let version = o.get("version").and_then(|x| x.as_str()).map(String::from);
                roles.push(RoleReq { name, src, version });
            }
            _ => {}
        }
    }
    let colls = colls_v
        .iter()
        .filter_map(|c| match c {
            Value::String(s) => Some(s.clone()),
            Value::Object(o) => o.get("name").and_then(|n| n.as_str()).map(|n| {
                match o.get("version").and_then(|v| v.as_str()) {
                    Some(v) if v != "*" => format!("{n}=={v}"),
                    _ => n.to_string(),
                }
            }),
            _ => None,
        })
        .collect();
    (roles, colls)
}

fn derive_name(src: &str) -> String {
    if is_git_src(src) {
        let s = src.trim_end_matches('/').trim_end_matches(".git");
        let last = s.rsplit(['/', ':']).next().unwrap_or(s);
        return last
            .strip_prefix("ansible-role-")
            .unwrap_or(last)
            .to_string();
    }
    src.to_string() // namespace.name
}

fn is_git_src(src: &str) -> bool {
    src.contains("://") || src.starts_with("git@") || src.starts_with("git+")
}

fn run(cmd: &mut Command) -> Result<String> {
    let o = cmd
        .output()
        .map_err(|e| anyhow!("failed to run {:?}: {e}", cmd.get_program()))?;
    if !o.status.success() {
        bail!(
            "{:?} failed: {}",
            cmd.get_program(),
            String::from_utf8_lossy(&o.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Resolve `namespace.name` to (git url, latest version) through the Galaxy API.
fn galaxy_lookup(name: &str) -> Result<(String, Option<String>)> {
    let (ns, role) = name
        .split_once('.')
        .ok_or_else(|| anyhow!("'{name}' is neither a git URL nor namespace.name"))?;
    let url = format!("https://galaxy.ansible.com/api/v1/roles/?owner__username={ns}&name={role}");
    let body = run(Command::new("curl").args(["-fsSL", "--max-time", "30", &url]))?;
    let v: Value = serde_json::from_str(&body)?;
    let r = v
        .get("results")
        .and_then(|r| r.get(0))
        .ok_or_else(|| anyhow!("role {name} not found on galaxy.ansible.com"))?;
    let (user, repo) = (
        r.get("github_user")
            .and_then(|x| x.as_str())
            .ok_or_else(|| anyhow!("no github_user for {name}"))?,
        r.get("github_repo")
            .and_then(|x| x.as_str())
            .ok_or_else(|| anyhow!("no github_repo for {name}"))?,
    );
    let ver = r
        .get("summary_fields")
        .and_then(|s| s.get("versions"))
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|v| v.get("name"))
        .and_then(|n| n.as_str())
        .map(String::from);
    Ok((format!("https://github.com/{user}/{repo}.git"), ver))
}

pub fn install_role(req: &RoleReq, dest_root: &Path, force: bool) -> Result<PathBuf> {
    let dest = dest_root.join(&req.name);
    if dest.exists() {
        if !force {
            println!(
                "- {} is already installed, skipping (use --force to reinstall).",
                req.name
            );
            return Ok(dest);
        }
        std::fs::remove_dir_all(&dest)?;
    }
    std::fs::create_dir_all(dest_root)?;
    let (url, ver) = if is_git_src(&req.src) {
        (
            req.src.trim_start_matches("git+").to_string(),
            req.version.clone(),
        )
    } else {
        let (u, latest) = galaxy_lookup(&req.src)?;
        (u, req.version.clone().or(latest))
    };
    let mut c = Command::new("git");
    c.args(["clone", "-q", "--depth", "1"]);
    if let Some(v) = &ver {
        c.args(["--branch", v]);
    }
    c.arg(&url).arg(&dest);
    run(&mut c)?;
    let _ = std::fs::remove_dir_all(dest.join(".git"));
    println!(
        "- {} was installed successfully ({}{})",
        req.name,
        url,
        ver.map(|v| format!(" @ {v}")).unwrap_or_default()
    );
    Ok(dest)
}

/// Install a collection (`namespace.name`, optional `==version`) from galaxy.ansible.com into
/// `<dest>/ansible_collections/<namespace>/<name>`.
pub fn install_collection(spec: &str, dest: &Path, force: bool) -> Result<PathBuf> {
    let (name, version) = match spec.split_once("==") {
        Some((n, v)) => (n.trim(), Some(v.trim().to_string())),
        None => (spec.trim(), None),
    };
    let (ns, coll) = name
        .split_once('.')
        .ok_or_else(|| anyhow!("collection '{name}' must be namespace.name"))?;
    let target = dest.join("ansible_collections").join(ns).join(coll);
    if target.exists() {
        if !force {
            println!(
                "- collection {name} is already installed, skipping (use --force to reinstall)."
            );
            return Ok(target);
        }
        std::fs::remove_dir_all(&target)?;
    }
    let base = format!(
        "https://galaxy.ansible.com/api/v3/plugin/ansible/content/published/collections/index/{ns}/{coll}"
    );
    let meta_url = match &version {
        Some(v) => format!("{base}/versions/{v}/"),
        None => format!("{base}/"),
    };
    let meta: Value = serde_json::from_str(&run(Command::new("curl").args([
        "-fsSL",
        "--max-time",
        "30",
        &meta_url,
    ]))?)?;
    let ver = version
        .clone()
        .or_else(|| {
            meta.pointer("/highest_version/version")
                .and_then(|v| v.as_str())
                .map(String::from)
        })
        .or_else(|| {
            meta.get("version")
                .and_then(|v| v.as_str())
                .map(String::from)
        })
        .ok_or_else(|| anyhow!("could not determine version of {name}"))?;
    let ver_meta: Value = if version.is_some() {
        meta
    } else {
        serde_json::from_str(&run(Command::new("curl").args([
            "-fsSL",
            "--max-time",
            "30",
            &format!("{base}/versions/{ver}/"),
        ]))?)?
    };
    let dl = ver_meta
        .get("download_url")
        .and_then(|u| u.as_str())
        .ok_or_else(|| anyhow!("no download_url for {name} {ver}"))?;
    std::fs::create_dir_all(&target)?;
    let tmp = target.with_extension("download.tar.gz");
    run(Command::new("curl")
        .args(["-fsSL", "--max-time", "300", "-o"])
        .arg(&tmp)
        .arg(dl))?;
    let res = run(Command::new("tar")
        .arg("-xzf")
        .arg(&tmp)
        .arg("-C")
        .arg(&target));
    let _ = std::fs::remove_file(&tmp);
    if let Err(e) = res {
        let _ = std::fs::remove_dir_all(&target);
        return Err(e);
    }
    println!(
        "- collection {name} {ver} was installed successfully ({})",
        target.display()
    );
    Ok(target)
}

pub fn default_collections_path() -> PathBuf {
    if let Ok(p) = std::env::var("ANSIBLE_COLLECTIONS_PATH")
        && let Some(first) = p.split(':').next().filter(|f| !f.is_empty())
    {
        return PathBuf::from(first);
    }
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".ansible/collections")
}

pub fn install_file(file: &Path, dest_root: &Path, force: bool) -> Result<()> {
    let (roles, colls) = parse_requirements(&read_yaml(file)?);
    for r in &roles {
        install_role(r, dest_root, force)?;
    }
    let croot = default_collections_path();
    for c in colls {
        install_collection(&c, &croot, force)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- scaffolding / listing / building

fn write(p: &Path, text: &str) -> Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(p, text)?;
    Ok(())
}

/// `ansible-galaxy role init NAME`
pub fn role_init(name: &str, dest: &Path, force: bool) -> Result<PathBuf> {
    let dir = dest.join(name);
    if dir.exists() && !force {
        bail!(
            "- the directory {} already exists; use --force to overwrite",
            dir.display()
        );
    }
    for d in [
        "defaults",
        "files",
        "handlers",
        "meta",
        "tasks",
        "templates",
        "tests",
        "vars",
    ] {
        std::fs::create_dir_all(dir.join(d))?;
    }
    for (d, body) in [
        ("defaults", "---\n# defaults file for {n}\n"),
        ("handlers", "---\n# handlers file for {n}\n"),
        ("tasks", "---\n# tasks file for {n}\n"),
        ("vars", "---\n# vars file for {n}\n"),
    ] {
        write(&dir.join(d).join("main.yml"), &body.replace("{n}", name))?;
    }
    write(
        &dir.join("meta/main.yml"),
        "---\ngalaxy_info:\n  author: your name\n  description: your role description\n  company: your company (optional)\n  license: license (GPL-2.0-or-later, MIT, etc)\n  min_ansible_version: \"2.1\"\n  galaxy_tags: []\ndependencies: []\n",
    )?;
    write(&dir.join("tests/inventory"), "localhost\n")?;
    write(
        &dir.join("tests/test.yml"),
        &format!("---\n- hosts: localhost\n  remote_user: root\n  roles:\n    - {name}\n"),
    )?;
    write(
        &dir.join("README.md"),
        "Role Name\n=========\n\nA brief description of the role goes here.\n",
    )?;
    Ok(dir)
}

/// Installed roles (`name, version`) found in a roles directory.
pub fn role_list(dest: &Path) -> Vec<(String, String)> {
    let mut out = vec![];
    if let Ok(rd) = std::fs::read_dir(dest) {
        for e in rd.flatten() {
            if !e.path().is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let ver = std::fs::read_to_string(e.path().join("meta/.galaxy_install_info"))
                .ok()
                .and_then(|t| {
                    t.lines().find_map(|l| {
                        l.trim()
                            .strip_prefix("version:")
                            .map(|v| v.trim().to_string())
                    })
                })
                .unwrap_or_else(|| "(unknown version)".into());
            out.push((name, ver));
        }
    }
    out.sort();
    out
}

pub fn role_remove(name: &str, dest: &Path) -> Result<bool> {
    let dir = dest.join(name);
    if !dir.is_dir() {
        return Ok(false);
    }
    std::fs::remove_dir_all(&dir)?;
    Ok(true)
}

/// `ansible-galaxy collection init NAMESPACE.NAME`
pub fn collection_init(fqcn: &str, dest: &Path, force: bool) -> Result<PathBuf> {
    let (ns, name) = fqcn.split_once('.').ok_or_else(|| {
        anyhow!(
            "Invalid collection name '{fqcn}', name must be in the format <namespace>.<collection>"
        )
    })?;
    let dir = dest.join(ns).join(name);
    if dir.exists() && !force {
        bail!("The directory '{}' already exists.", dir.display());
    }
    for d in ["plugins", "roles", "docs"] {
        std::fs::create_dir_all(dir.join(d))?;
    }
    write(
        &dir.join("galaxy.yml"),
        &format!(
            "### REQUIRED\nnamespace: {ns}\nname: {name}\nversion: 1.0.0\nreadme: README.md\nauthors:\n  - your name <example@domain.com>\n\n### OPTIONAL\ndescription: your collection description\nlicense:\n  - GPL-2.0-or-later\ntags: []\ndependencies: {{}}\n"
        ),
    )?;
    write(
        &dir.join("README.md"),
        &format!("# Ansible Collection - {ns}.{name}\n\nDocumentation for the collection.\n"),
    )?;
    write(
        &dir.join("plugins/README.md"),
        "# Collections Plugins Directory\n",
    )?;
    Ok(dir)
}

/// Collections installed below `root` (`<root>/ansible_collections/<ns>/<name>`).
pub fn collection_list(root: &Path) -> Vec<(String, String)> {
    let mut out = vec![];
    let base = root.join("ansible_collections");
    if let Ok(nss) = std::fs::read_dir(&base) {
        for ns in nss.flatten() {
            if let Ok(cols) = std::fs::read_dir(ns.path()) {
                for c in cols.flatten() {
                    if !c.path().is_dir() {
                        continue;
                    }
                    let fq = format!(
                        "{}.{}",
                        ns.file_name().to_string_lossy(),
                        c.file_name().to_string_lossy()
                    );
                    let ver = std::fs::read_to_string(c.path().join("MANIFEST.json"))
                        .ok()
                        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                        .and_then(|v| {
                            v.pointer("/collection_info/version")
                                .and_then(|x| x.as_str().map(String::from))
                        })
                        .or_else(|| {
                            std::fs::read_to_string(c.path().join("galaxy.yml"))
                                .ok()
                                .and_then(|t| {
                                    t.lines().find_map(|l| {
                                        l.strip_prefix("version:")
                                            .map(|v| v.trim().trim_matches('"').to_string())
                                    })
                                })
                        })
                        .unwrap_or_else(|| "*".into());
                    out.push((fq, ver));
                }
            }
        }
    }
    out.sort();
    out
}

/// `ansible-galaxy collection build [DIR]`: write `<ns>-<name>-<version>.tar.gz` (needs `tar`).
pub fn collection_build(dir: &Path, out_dir: &Path, force: bool) -> Result<PathBuf> {
    use sha2::{Digest, Sha256};
    let meta: Value = serde_yaml::from_str(
        &std::fs::read_to_string(dir.join("galaxy.yml"))
            .map_err(|e| anyhow!("{}: {e}", dir.join("galaxy.yml").display()))?,
    )?;
    let g = |k: &str| {
        meta.get(k)
            .and_then(|v| v.as_str().map(String::from).or_else(|| Some(v.to_string())))
            .ok_or_else(|| anyhow!("galaxy.yml: missing required key '{k}'"))
    };
    let (ns, name, ver) = (g("namespace")?, g("name")?, g("version")?);
    let archive = out_dir.join(format!("{ns}-{name}-{ver}.tar.gz"));
    if archive.exists() && !force {
        bail!(
            "The output collection artifact '{}' already exists, but --force was not specified",
            archive.display()
        );
    }
    // staging copy with FILES.json + MANIFEST.json
    let stage = std::env::temp_dir().join(format!("ransible-build-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage)?;
    let status = Command::new("cp")
        .arg("-R")
        .arg(format!("{}/.", dir.display()))
        .arg(&stage)
        .status()?;
    if !status.success() {
        bail!("failed to stage {}", dir.display());
    }
    let mut files = vec![
        serde_json::json!({"name": ".", "ftype": "dir", "chksum_type": null, "chksum_sha256": null, "format": 1}),
    ];
    let mut stack = vec![stage.clone()];
    let mut entries: Vec<PathBuf> = vec![];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d)?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p.clone());
            }
            entries.push(p);
        }
    }
    entries.sort();
    for p in entries {
        let rel = p.strip_prefix(&stage)?.display().to_string();
        if p.is_dir() {
            files.push(serde_json::json!({"name": rel, "ftype": "dir", "chksum_type": null, "chksum_sha256": null, "format": 1}));
        } else {
            let sum = hex::encode(Sha256::digest(std::fs::read(&p)?));
            files.push(serde_json::json!({"name": rel, "ftype": "file", "chksum_type": "sha256", "chksum_sha256": sum, "format": 1}));
        }
    }
    let files_json =
        serde_json::to_string_pretty(&serde_json::json!({"files": files, "format": 1}))?;
    write(&stage.join("FILES.json"), &files_json)?;
    let manifest = serde_json::json!({
        "collection_info": {"namespace": ns, "name": name, "version": ver,
            "dependencies": meta.get("dependencies").cloned().unwrap_or(serde_json::json!({})),
            "authors": meta.get("authors").cloned().unwrap_or(serde_json::json!([])),
            "description": meta.get("description").cloned().unwrap_or(Value::Null),
            "license": meta.get("license").cloned().unwrap_or(serde_json::json!([])),
            "tags": meta.get("tags").cloned().unwrap_or(serde_json::json!([]))},
        "file_manifest_file": {"name": "FILES.json", "ftype": "file", "chksum_type": "sha256",
            "chksum_sha256": hex::encode(Sha256::digest(files_json.as_bytes())), "format": 1},
        "format": 1
    });
    write(
        &stage.join("MANIFEST.json"),
        &serde_json::to_string_pretty(&manifest)?,
    )?;
    std::fs::create_dir_all(out_dir)?;
    let status = Command::new("tar")
        .arg("czf")
        .arg(&archive)
        .arg("-C")
        .arg(&stage)
        .arg(".")
        .status()?;
    let _ = std::fs::remove_dir_all(&stage);
    if !status.success() {
        bail!("tar failed while building the collection");
    }
    Ok(archive)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_list_and_dict_forms() {
        let v = json!(["geerlingguy.nginx", {"src": "https://github.com/u/ansible-role-foo.git", "version": "v1"}, {"src": "git+https://h/x/bar.git", "name": "custom"}]);
        let (roles, colls) = parse_requirements(&v);
        assert!(colls.is_empty());
        assert_eq!(
            roles[0],
            RoleReq {
                name: "geerlingguy.nginx".into(),
                src: "geerlingguy.nginx".into(),
                version: None
            }
        );
        assert_eq!(roles[1].name, "foo");
        assert_eq!(roles[1].version.as_deref(), Some("v1"));
        assert_eq!(roles[2].name, "custom");
        assert_eq!(derive_name("geerlingguy.git"), "geerlingguy.git");
        let (r2, c2) = parse_requirements(
            &json!({"roles": ["a.b"], "collections": [{"name": "community.general"}, "ansible.posix"]}),
        );
        assert_eq!(r2.len(), 1);
        assert_eq!(c2, vec!["community.general", "ansible.posix"]);
        let (_, c3) = parse_requirements(
            &json!({"collections": [{"name": "a.b", "version": "1.2.3"}, {"name": "c.d", "version": "*"}]}),
        );
        assert_eq!(c3, vec!["a.b==1.2.3", "c.d"]);
    }
}
