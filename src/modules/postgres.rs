//! Built-in modules: PostgreSQL via psql.
#![allow(unused_imports)]
use super::extra2::{apply, ok_msg, present, sh};
use super::*;

// ---------------------------------------------------------------- PostgreSQL via psql

fn psql_cmd(a: &Args, db: &str, sql: &str) -> String {
    let user = st(a, "login_user").unwrap_or_else(|| "postgres".into());
    let host = st(a, "login_host");
    let mut c = String::new();
    if let Some(pw) = st(a, "login_password") {
        c += &format!("PGPASSWORD={} ", q(&pw));
    }
    let local = host.is_none() && st(a, "login_password").is_none();
    let pre = if local && user == "postgres" {
        "sudo -u postgres "
    } else {
        ""
    };
    c += pre;
    c += "psql -X -A -t -v ON_ERROR_STOP=1";
    if let Some(h) = host {
        c += &format!(" -h {}", q(&h));
    }
    if let Some(p) = st(a, "login_port") {
        c += &format!(" -p {}", q(&p));
    }
    if !local || user != "postgres" {
        c += &format!(" -U {}", q(&user));
    }
    c += &format!(" -d {} -c {}", q(db), q(sql));
    c
}

fn pg_lit(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
fn pg_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

pub(super) fn postgresql_query(a: &Args, ctx: &Ctx) -> Result<Res> {
    let db = st(a, "db")
        .or_else(|| st(a, "login_db"))
        .unwrap_or_else(|| "postgres".into());
    let sql = st(a, "query").ok_or_else(|| anyhow!("missing required arguments: query"))?;
    if ctx.check {
        return Ok(res(false));
    }
    let o = sh(ctx, &psql_cmd(a, &db, &sql))?;
    if o.rc != 0 {
        return Ok(fail(o.stderr.trim().to_string()));
    }
    let rows: Vec<Value> = o
        .stdout
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| json!({"row": l}))
        .collect();
    let mut r = res(!sql.trim_start().to_lowercase().starts_with("select"));
    r.insert("query".into(), sql.into());
    r.insert("rowcount".into(), (rows.len() as i64).into());
    r.insert("query_result".into(), Value::Array(rows));
    r.insert(
        "statusmessage".into(),
        o.stdout.lines().last().unwrap_or("").to_string().into(),
    );
    Ok(r)
}

pub(super) fn postgresql_db(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name")
        .or_else(|| st(a, "db"))
        .ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let q1 = |sql: &str| -> Result<crate::conn::Output> { sh(ctx, &psql_cmd(a, "postgres", sql)) };
    let exists = q1(&format!(
        "SELECT 1 FROM pg_database WHERE datname={}",
        pg_lit(&name)
    ))?
    .stdout
    .trim()
        == "1";
    if st(a, "state").as_deref() == Some("absent") {
        if !exists {
            return Ok(res(false));
        }
        if !ctx.check {
            let o = q1(&format!("DROP DATABASE {}", pg_ident(&name)))?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
        }
        return Ok(res(true));
    }
    if exists {
        return Ok(res(false));
    }
    if !ctx.check {
        let mut sql = format!("CREATE DATABASE {}", pg_ident(&name));
        if let Some(o) = st(a, "owner") {
            sql += &format!(" OWNER {}", pg_ident(&o));
        }
        if let Some(e) = st(a, "encoding") {
            sql += &format!(" ENCODING {}", pg_lit(&e));
        }
        if let Some(t) = st(a, "template") {
            sql += &format!(" TEMPLATE {}", pg_ident(&t));
        }
        if let Some(l) = st(a, "lc_collate") {
            sql += &format!(" LC_COLLATE {}", pg_lit(&l));
        }
        if let Some(l) = st(a, "lc_ctype") {
            sql += &format!(" LC_CTYPE {}", pg_lit(&l));
        }
        let o = q1(&sql)?;
        if o.rc != 0 {
            return Ok(fail(o.stderr.trim().to_string()));
        }
    }
    let mut r = res(true);
    r.insert("db".into(), name.into());
    Ok(r)
}

pub(super) fn postgresql_user(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let q1 = |sql: &str| -> Result<crate::conn::Output> { sh(ctx, &psql_cmd(a, "postgres", sql)) };
    let exists = q1(&format!(
        "SELECT 1 FROM pg_roles WHERE rolname={}",
        pg_lit(&name)
    ))?
    .stdout
    .trim()
        == "1";
    if st(a, "state").as_deref() == Some("absent") {
        if !exists {
            return Ok(res(false));
        }
        if !ctx.check {
            let o = q1(&format!("DROP ROLE {}", pg_ident(&name)))?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
        }
        return Ok(res(true));
    }
    let mut opts: Vec<String> = vec![];
    if let Some(p) = st(a, "password") {
        opts.push(format!("PASSWORD {}", pg_lit(&p)));
    }
    for f in list(a, "role_attr_flags") {
        opts.push(f);
    }
    if let Some(e) = st(a, "expires") {
        opts.push(format!("VALID UNTIL {}", pg_lit(&e)));
    }
    let mut changed = false;
    if !exists {
        changed = true;
        if !ctx.check {
            let o = q1(&format!(
                "CREATE ROLE {} WITH LOGIN {}",
                pg_ident(&name),
                opts.join(" ")
            ))?;
            if o.rc != 0 {
                return Ok(fail(o.stderr.trim().to_string()));
            }
        }
    } else if !opts.is_empty() {
        // attribute-only drift check (password hashes are compared with MD5/SCRAM markers, so re-apply only when asked)
        if st(a, "password").is_some() && st(a, "encrypted").is_some()
            || !list(a, "role_attr_flags").is_empty()
        {
            let flags: Vec<String> = list(a, "role_attr_flags")
                .iter()
                .map(|f| f.to_uppercase())
                .collect();
            let cur = q1(&format!(
                "SELECT rolsuper::int||rolcreatedb::int||rolcreaterole::int||rolreplication::int FROM pg_roles WHERE rolname={}",
                pg_lit(&name)
            ))?
            .stdout
            .trim()
            .to_string();
            let want = |k: &str, neg: &str| -> Option<bool> {
                if flags.iter().any(|f| f == k) {
                    Some(true)
                } else if flags.iter().any(|f| f == neg) {
                    Some(false)
                } else {
                    None
                }
            };
            let bits: Vec<char> = cur.chars().collect();
            let drift = [
                ("SUPERUSER", "NOSUPERUSER", 0),
                ("CREATEDB", "NOCREATEDB", 1),
                ("CREATEROLE", "NOCREATEROLE", 2),
                ("REPLICATION", "NOREPLICATION", 3),
            ]
            .iter()
            .any(|(k, n, i)| want(k, n).is_some_and(|w| (bits.get(*i) == Some(&'1')) != w));
            if drift {
                changed = true;
                if !ctx.check {
                    let o = q1(&format!(
                        "ALTER ROLE {} WITH {}",
                        pg_ident(&name),
                        opts.join(" ")
                    ))?;
                    if o.rc != 0 {
                        return Ok(fail(o.stderr.trim().to_string()));
                    }
                }
            }
        }
    }
    Ok(res(changed))
}

pub(super) fn postgresql_ext(a: &Args, ctx: &Ctx) -> Result<Res> {
    let name = st(a, "name").ok_or_else(|| anyhow!("missing required arguments: name"))?;
    let db = st(a, "db")
        .or_else(|| st(a, "login_db"))
        .unwrap_or_else(|| "postgres".into());
    let exists = sh(
        ctx,
        &psql_cmd(
            a,
            &db,
            &format!("SELECT 1 FROM pg_extension WHERE extname={}", pg_lit(&name)),
        ),
    )?
    .stdout
    .trim()
        == "1";
    let want = present(a);
    if want == exists {
        return Ok(res(false));
    }
    let sql = if want {
        format!("CREATE EXTENSION IF NOT EXISTS {}", pg_ident(&name))
    } else {
        format!("DROP EXTENSION {}", pg_ident(&name))
    };
    if !ctx.check {
        let o = sh(ctx, &psql_cmd(a, &db, &sql))?;
        if o.rc != 0 {
            return Ok(fail(o.stderr.trim().to_string()));
        }
    }
    Ok(res(true))
}

pub(super) fn postgresql_privs(a: &Args, ctx: &Ctx) -> Result<Res> {
    let db = st(a, "database")
        .or_else(|| st(a, "db"))
        .ok_or_else(|| anyhow!("missing required arguments: database"))?;
    let role = st(a, "roles")
        .or_else(|| st(a, "role"))
        .ok_or_else(|| anyhow!("missing required arguments: roles"))?;
    let privs = st(a, "privs").unwrap_or_else(|| "ALL".into());
    let typ = st(a, "type").unwrap_or_else(|| "table".into());
    let objs = st(a, "objs").unwrap_or_default();
    let schema = st(a, "schema").unwrap_or_else(|| "public".into());
    let want = present(a);
    let target = match typ.as_str() {
        "database" => format!("DATABASE {}", pg_ident(&db)),
        "schema" => format!("SCHEMA {}", pg_ident(&objs)),
        "table" if objs == "ALL_IN_SCHEMA" => format!("ALL TABLES IN SCHEMA {}", pg_ident(&schema)),
        "sequence" if objs == "ALL_IN_SCHEMA" => {
            format!("ALL SEQUENCES IN SCHEMA {}", pg_ident(&schema))
        }
        "sequence" => format!("SEQUENCE {}.{}", pg_ident(&schema), pg_ident(&objs)),
        _ => format!("TABLE {}.{}", pg_ident(&schema), pg_ident(&objs)),
    };
    // idempotence: compare ACL text for non-bulk targets
    let acl_sql = match typ.as_str() {
        "database" => Some(format!(
            "SELECT has_database_privilege({}, {}, {})",
            pg_lit(&role),
            pg_lit(&db),
            pg_lit(&privs)
        )),
        "table" if objs != "ALL_IN_SCHEMA" && privs != "ALL" => Some(format!(
            "SELECT has_table_privilege({}, {}, {})",
            pg_lit(&role),
            pg_lit(&format!("{schema}.{objs}")),
            pg_lit(&privs)
        )),
        _ => None,
    };
    if let Some(sql) = acl_sql {
        let has = sh(ctx, &psql_cmd(a, &db, &sql))?.stdout.trim() == "t";
        if has == want {
            return Ok(res(false));
        }
    }
    let sql = if want {
        format!("GRANT {privs} ON {target} TO {}", pg_ident(&role))
    } else {
        format!("REVOKE {privs} ON {target} FROM {}", pg_ident(&role))
    };
    if !ctx.check {
        let o = sh(ctx, &psql_cmd(a, &db, &sql))?;
        if o.rc != 0 {
            return Ok(fail(o.stderr.trim().to_string()));
        }
    }
    Ok(res(true))
}
