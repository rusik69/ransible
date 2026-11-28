//! OpenID Connect login (authorization-code flow with PKCE).
//!
//! The IdP is reached with `curl` (so the system trust store and proxy settings apply). The ID
//! token comes straight from the token endpoint over TLS, so — as OIDC Core §3.1.3.7 allows —
//! its signature is not re-verified; issuer, audience, expiry and nonce are checked.
use super::*;
use anyhow::bail;
use base64::Engine;
use sha2::Digest;

#[derive(Clone, Debug)]
pub struct OidcCfg {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub redirect_uri: String,
    pub username_claim: String,
    pub groups_claim: String,
    pub admin_group: Option<String>,
    pub operator_group: Option<String>,
}

#[derive(Clone)]
pub struct Pending {
    verifier: String,
    nonce: String,
    at: std::time::Instant,
}

pub type PendingMap = Arc<Mutex<HashMap<String, Pending>>>;

fn b64url(b: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

fn rand_token(n: usize) -> String {
    use rand::RngCore;
    let mut b = vec![0u8; n];
    rand::thread_rng().fill_bytes(&mut b);
    b64url(&b)
}

fn pct(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

fn curl(args: &[&str]) -> Result<String> {
    let o = std::process::Command::new("curl")
        .args(["-sS", "-m", "20"])
        .args(args)
        .output()
        .context("running curl")?;
    if !o.status.success() {
        return Err(anyhow!(
            "curl failed: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

fn discover(cfg: &OidcCfg) -> Result<Value> {
    let url = format!(
        "{}/.well-known/openid-configuration",
        cfg.issuer.trim_end_matches('/')
    );
    Ok(serde_json::from_str(&curl(&[&url])?)?)
}

/// `GET /api/v2/auth/oidc/` — lets the UI decide whether to show the SSO button.
pub async fn info(State(st): State<AppState>) -> Json<Value> {
    Json(match st.oidc.as_ref() {
        Some(_) => json!({"enabled": true, "login_url": "/api/v2/auth/oidc/login/"}),
        None => json!({"enabled": false}),
    })
}

/// `GET /api/v2/auth/oidc/login/` — redirect to the IdP.
pub async fn login(State(st): State<AppState>) -> R<Response> {
    let cfg = st.oidc.as_ref().clone().ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            "OIDC login is not configured.".into(),
        )
    })?;
    let c2 = cfg.clone();
    let meta = tokio::task::spawn_blocking(move || discover(&c2))
        .await
        .map_err(|e| anyhow!("{e}"))??;
    let auth = meta["authorization_endpoint"]
        .as_str()
        .ok_or_else(|| bad("IdP discovery has no authorization_endpoint"))?
        .to_string();
    let (state, verifier, nonce) = (rand_token(18), rand_token(48), rand_token(18));
    let challenge = b64url(&sha2::Sha256::digest(verifier.as_bytes()));
    {
        let mut p = st.oidc_pending.lock().unwrap();
        p.retain(|_, v| v.at.elapsed().as_secs() < 600);
        p.insert(
            state.clone(),
            Pending {
                verifier,
                nonce: nonce.clone(),
                at: std::time::Instant::now(),
            },
        );
    }
    let sep = if auth.contains('?') { '&' } else { '?' };
    let url = format!(
        "{auth}{sep}response_type=code&client_id={}&redirect_uri={}&scope={}&state={state}&nonce={nonce}&code_challenge={challenge}&code_challenge_method=S256",
        pct(&cfg.client_id),
        pct(&cfg.redirect_uri),
        pct("openid profile email groups"),
    );
    Ok((StatusCode::FOUND, [(header::LOCATION, url)]).into_response())
}

fn jwt_claims(jwt: &str) -> Result<Value> {
    let payload = jwt
        .split('.')
        .nth(1)
        .ok_or_else(|| anyhow!("malformed id_token"))?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .context("id_token payload is not base64url")?;
    Ok(serde_json::from_slice(&raw)?)
}

/// Validate the claims of an ID token (everything except the signature).
pub fn check_claims(cfg: &OidcCfg, claims: &Value, nonce: &str) -> Result<()> {
    if claims["iss"].as_str().map(|i| i.trim_end_matches('/'))
        != Some(cfg.issuer.trim_end_matches('/'))
    {
        bail!("id_token issuer mismatch");
    }
    let aud_ok = match &claims["aud"] {
        Value::String(a) => *a == cfg.client_id,
        Value::Array(a) => a.iter().any(|x| x.as_str() == Some(cfg.client_id.as_str())),
        _ => false,
    };
    if !aud_ok {
        bail!("id_token audience mismatch");
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if claims["exp"].as_i64().unwrap_or(0) < now {
        bail!("id_token expired");
    }
    if claims["nonce"].as_str() != Some(nonce) {
        bail!("id_token nonce mismatch");
    }
    Ok(())
}

/// Role implied by the groups claim (None: no mapping configured).
pub fn role_for(cfg: &OidcCfg, groups: &[String]) -> Option<&'static str> {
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

/// `GET /api/v2/auth/oidc/callback/?code=..&state=..`
pub async fn callback(
    State(st): State<AppState>,
    Query(q): Query<HashMap<String, String>>,
) -> R<Response> {
    let cfg = st.oidc.as_ref().clone().ok_or_else(|| {
        ApiError(
            StatusCode::NOT_FOUND,
            "OIDC login is not configured.".into(),
        )
    })?;
    if let Some(e) = q.get("error") {
        return Err(bad(format!("IdP returned an error: {e}")));
    }
    let code = q.get("code").cloned().ok_or_else(|| bad("missing code"))?;
    let state = q
        .get("state")
        .cloned()
        .ok_or_else(|| bad("missing state"))?;
    let pending = st
        .oidc_pending
        .lock()
        .unwrap()
        .remove(&state)
        .filter(|p| p.at.elapsed().as_secs() < 600)
        .ok_or_else(|| bad("unknown or expired login state"))?;
    let c2 = cfg.clone();
    let verifier = pending.verifier.clone();
    let claims = tokio::task::spawn_blocking(move || -> Result<Value> {
        let meta = discover(&c2)?;
        let token_ep = meta["token_endpoint"]
            .as_str()
            .ok_or_else(|| anyhow!("IdP discovery has no token_endpoint"))?
            .to_string();
        let mut form = vec![
            "-d".to_string(),
            "grant_type=authorization_code".to_string(),
            "-d".to_string(),
            format!("code={}", pct(&code)),
            "-d".to_string(),
            format!("redirect_uri={}", pct(&c2.redirect_uri)),
            "-d".to_string(),
            format!("client_id={}", pct(&c2.client_id)),
            "-d".to_string(),
            format!("code_verifier={verifier}"),
        ];
        if let Some(s) = &c2.client_secret {
            form.push("-d".into());
            form.push(format!("client_secret={}", pct(s)));
        }
        let mut args: Vec<&str> = form.iter().map(String::as_str).collect();
        args.push(&token_ep);
        let resp: Value = serde_json::from_str(&curl(&args)?)?;
        let idt = resp["id_token"]
            .as_str()
            .ok_or_else(|| anyhow!("token response has no id_token: {}", resp["error"]))?;
        jwt_claims(idt)
    })
    .await
    .map_err(|e| anyhow!("{e}"))?
    .map_err(|e| {
        ApiError(
            StatusCode::UNAUTHORIZED,
            format!("OIDC login failed: {e:#}"),
        )
    })?;
    check_claims(&cfg, &claims, &pending.nonce).map_err(|e| {
        ApiError(
            StatusCode::UNAUTHORIZED,
            format!("OIDC login failed: {e:#}"),
        )
    })?;
    let name = claims[cfg.username_claim.as_str()]
        .as_str()
        .or(claims["email"].as_str())
        .or(claims["sub"].as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() || name.len() > 128 || name.chars().any(|c| c.is_control()) {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "OIDC login failed: no usable username claim.".into(),
        ));
    }
    let groups: Vec<String> = match &claims[cfg.groups_claim.as_str()] {
        Value::Array(a) => a
            .iter()
            .filter_map(|g| g.as_str().map(String::from))
            .collect(),
        Value::String(s) => s
            .split([',', ' '])
            .filter(|g| !g.is_empty())
            .map(String::from)
            .collect(),
        _ => vec![],
    };
    let role = role_for(&cfg, &groups);
    let token = db::new_token();
    {
        let c = st.db.lock().unwrap();
        c.execute(
            "INSERT OR IGNORE INTO users (username, pw_hash, role) VALUES (?1, 'sso-managed', ?2)",
            rusqlite::params![name, role.unwrap_or("viewer")],
        )?;
        if let Some(r) = role {
            c.execute(
                "UPDATE users SET role = ?1 WHERE username = ?2",
                rusqlite::params![r, name],
            )?;
        }
        let uid: i64 = c.query_row("SELECT id FROM users WHERE username = ?1", [&name], |r| {
            r.get(0)
        })?;
        c.execute(
            "INSERT INTO tokens (user_id, token_hash, description) VALUES (?1, ?2, 'oidc')",
            rusqlite::params![uid, db::token_hash(&token)],
        )?;
    }
    st.activity(&name, "login", "user", 0, "signed in with OIDC");
    // hand the session token to the SPA (it keeps it in localStorage) and go to the app
    let html = format!(
        "<!doctype html><meta charset=utf-8><title>Signing in…</title><script>try{{localStorage.setItem('rs_token',{});}}catch(e){{}}location.replace('/');</script>",
        serde_json::to_string(&token).map_err(|e| anyhow!("{e}"))?
    );
    Ok((
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        html,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> OidcCfg {
        OidcCfg {
            issuer: "https://idp.example".into(),
            client_id: "ransible".into(),
            client_secret: None,
            redirect_uri: "https://r/cb".into(),
            username_claim: "preferred_username".into(),
            groups_claim: "groups".into(),
            admin_group: Some("admins".into()),
            operator_group: Some("ops".into()),
        }
    }

    #[test]
    fn claims_are_validated() {
        let ok = json!({"iss": "https://idp.example/", "aud": ["x", "ransible"], "exp": 4102444800i64, "nonce": "n"});
        assert!(check_claims(&cfg(), &ok, "n").is_ok());
        assert!(check_claims(&cfg(), &ok, "other").is_err());
        let mut bad = ok.clone();
        bad["iss"] = "https://evil".into();
        assert!(check_claims(&cfg(), &bad, "n").is_err());
        let mut bad = ok.clone();
        bad["aud"] = "someone-else".into();
        assert!(check_claims(&cfg(), &bad, "n").is_err());
        let mut bad = ok;
        bad["exp"] = 1.into();
        assert!(check_claims(&cfg(), &bad, "n").is_err());
    }

    #[test]
    fn groups_map_to_roles() {
        let c = cfg();
        assert_eq!(role_for(&c, &["admins".into()]), Some("admin"));
        assert_eq!(role_for(&c, &["ops".into(), "x".into()]), Some("operator"));
        assert_eq!(role_for(&c, &["x".into()]), Some("viewer"));
        let mut none = c;
        none.admin_group = None;
        none.operator_group = None;
        assert_eq!(role_for(&none, &["admins".into()]), None);
    }

    #[test]
    fn pkce_challenge_matches_rfc7636_example() {
        // RFC 7636 appendix B
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            b64url(&sha2::Sha256::digest(v.as_bytes())),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
