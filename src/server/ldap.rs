//! LDAP login: a simple bind as the user (through the OpenLDAP client tools), optional group
//! lookup for role mapping. The password is passed on stdin, never on the command line.
use super::*;
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Clone, Debug)]
pub struct LdapCfg {
    pub url: String,
    /// bind DN template; `{user}` is replaced by the escaped login name
    pub bind_dn: String,
    pub start_tls: bool,
    pub group_base: Option<String>,
    /// search filter for the user's groups; `{dn}` and `{user}` are replaced (escaped)
    pub group_filter: String,
    pub admin_group: Option<String>,
    pub operator_group: Option<String>,
}

/// RFC 4514 escaping of a value placed into a DN.
pub fn escape_dn(v: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = v.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        let special = matches!(c, ',' | '+' | '"' | '\\' | '<' | '>' | ';' | '=')
            || (i == 0 && (*c == ' ' || *c == '#'))
            || (i == chars.len() - 1 && *c == ' ');
        if special {
            out.push('\\');
        }
        out.push(*c);
    }
    out
}

/// RFC 4515 escaping of a value placed into a search filter.
pub fn escape_filter(v: &str) -> String {
    v.chars()
        .map(|c| match c {
            '*' => "\\2a".to_string(),
            '(' => "\\28".to_string(),
            ')' => "\\29".to_string(),
            '\\' => "\\5c".to_string(),
            '\0' => "\\00".to_string(),
            c => c.to_string(),
        })
        .collect()
}

pub fn user_dn(cfg: &LdapCfg, user: &str) -> String {
    cfg.bind_dn.replace("{user}", &escape_dn(user))
}

fn run_tool(tool: &str, args: &[String], password: &str) -> Result<(bool, String)> {
    let mut c = Command::new(tool)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("running {tool} (is the OpenLDAP client installed?)"))?;
    if let Some(mut si) = c.stdin.take() {
        let _ = si.write_all(password.as_bytes());
    }
    let o = c.wait_with_output()?;
    Ok((
        o.status.success(),
        String::from_utf8_lossy(&o.stdout).into_owned(),
    ))
}

fn base_args(cfg: &LdapCfg, dn: &str) -> Vec<String> {
    let mut a = vec!["-x".to_string(), "-H".into(), cfg.url.clone()];
    if cfg.start_tls {
        a.push("-ZZ".into());
    }
    a.extend([
        "-D".to_string(),
        dn.to_string(),
        "-y".into(),
        "/dev/stdin".into(),
    ]);
    a
}

/// Try the bind; on success return the groups (cn values) the user belongs to.
pub fn authenticate(cfg: &LdapCfg, user: &str, password: &str) -> Result<Option<Vec<String>>> {
    if password.is_empty() || user.is_empty() || user.len() > 128 {
        return Ok(None); // an empty password would be an anonymous bind
    }
    let dn = user_dn(cfg, user);
    let (ok, _) = run_tool("ldapwhoami", &base_args(cfg, &dn), password)?;
    if !ok {
        return Ok(None);
    }
    let mut groups = vec![];
    if let Some(base) = &cfg.group_base {
        let filter = cfg
            .group_filter
            .replace("{dn}", &escape_filter(&dn))
            .replace("{user}", &escape_filter(user));
        let mut args = base_args(cfg, &dn);
        args.extend([
            "-LLL".into(),
            "-b".into(),
            base.clone(),
            filter,
            "cn".into(),
        ]);
        let (_, out) = run_tool("ldapsearch", &args, password)?;
        groups = out
            .lines()
            .filter_map(|l| l.strip_prefix("cn: ").map(|c| c.trim().to_string()))
            .collect();
    }
    Ok(Some(groups))
}

pub fn role_for(cfg: &LdapCfg, groups: &[String]) -> Option<&'static str> {
    if cfg.admin_group.is_none() && cfg.operator_group.is_none() {
        return None;
    }
    let has = |g: &Option<String>| g.as_ref().is_some_and(|g| groups.contains(g));
    Some(if has(&cfg.admin_group) {
        "admin"
    } else if has(&cfg.operator_group) {
        "operator"
    } else {
        "viewer"
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> LdapCfg {
        LdapCfg {
            url: "ldap://x".into(),
            bind_dn: "uid={user},ou=people,dc=example,dc=com".into(),
            start_tls: false,
            group_base: Some("ou=groups,dc=example,dc=com".into()),
            group_filter: "(member={dn})".into(),
            admin_group: Some("admins".into()),
            operator_group: None,
        }
    }

    #[test]
    fn dn_and_filter_values_are_escaped() {
        assert_eq!(escape_dn("a,b+c"), "a\\,b\\+c");
        assert_eq!(escape_dn(" lead"), "\\ lead");
        assert_eq!(escape_dn("#x"), "\\#x");
        assert_eq!(escape_filter("a*(b)\\"), "a\\2a\\28b\\29\\5c");
        assert_eq!(
            user_dn(&cfg(), "bob,ou=evil"),
            "uid=bob\\,ou\\=evil,ou=people,dc=example,dc=com"
        );
    }

    #[test]
    fn empty_password_never_binds() {
        assert!(authenticate(&cfg(), "bob", "").unwrap().is_none());
    }

    #[test]
    fn groups_map_to_roles() {
        assert_eq!(role_for(&cfg(), &["admins".into()]), Some("admin"));
        assert_eq!(role_for(&cfg(), &["other".into()]), Some("viewer"));
    }
}
