//! Smart inventories: a host filter evaluated over every static inventory at launch time.
//!
//! Filter syntax (a subset of AWX's): `field=value` clauses joined by `and` / `or` (`and` binds
//! tighter). Fields: `name`, `name__icontains`, `name__contains`, `name__startswith`,
//! `name__endswith`, `name__iexact`, `name__regex`, `group__name` (same suffixes).
use super::*;

#[derive(Debug, Clone, PartialEq)]
pub struct Clause {
    field: String,
    op: String,
    value: String,
}

/// `a=b and c=d or e=f` -> `[[a=b, c=d], [e=f]]` (OR of ANDs).
pub fn parse_filter(f: &str) -> std::result::Result<Vec<Vec<Clause>>, String> {
    let mut ors: Vec<Vec<Clause>> = vec![];
    for or_part in split_ci(f, " or ") {
        let mut ands = vec![];
        for part in split_ci(&or_part, " and ") {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let (lhs, value) = part
                .split_once('=')
                .ok_or_else(|| format!("bad filter clause '{part}' (expected field=value)"))?;
            let (field, op) = match lhs.trim().split_once("__") {
                Some((f, o)) if o != "name" => (f.to_string(), o.to_string()),
                _ => (lhs.trim().to_string(), "exact".to_string()),
            };
            let (field, op) = if lhs.trim() == "group__name" {
                ("group__name".to_string(), "exact".to_string())
            } else if let Some(o) = lhs.trim().strip_prefix("group__name__") {
                ("group__name".to_string(), o.to_string())
            } else {
                (field, op)
            };
            if !["name", "group__name"].contains(&field.as_str()) {
                return Err(format!("unsupported filter field '{field}'"));
            }
            if ![
                "exact",
                "iexact",
                "contains",
                "icontains",
                "startswith",
                "endswith",
                "regex",
            ]
            .contains(&op.as_str())
            {
                return Err(format!("unsupported filter lookup '{op}'"));
            }
            ands.push(Clause {
                field,
                op,
                value: value
                    .trim()
                    .trim_matches('"')
                    .trim_matches('\'')
                    .to_string(),
            });
        }
        if !ands.is_empty() {
            ors.push(ands);
        }
    }
    if ors.is_empty() {
        return Err("host_filter is empty".into());
    }
    Ok(ors)
}

fn split_ci(s: &str, sep: &str) -> Vec<String> {
    let lower = s.to_lowercase();
    let mut out = vec![];
    let mut last = 0;
    let mut from = 0;
    while let Some(i) = lower[from..].find(sep) {
        out.push(s[last..from + i].to_string());
        last = from + i + sep.len();
        from = last;
    }
    out.push(s[last..].to_string());
    out
}

fn op_matches(op: &str, have: &str, want: &str) -> bool {
    match op {
        "exact" => have == want,
        "iexact" => have.eq_ignore_ascii_case(want),
        "contains" => have.contains(want),
        "icontains" => have.to_lowercase().contains(&want.to_lowercase()),
        "startswith" => have.starts_with(want),
        "endswith" => have.ends_with(want),
        "regex" => regex::Regex::new(want).is_ok_and(|r| r.is_match(have)),
        _ => false,
    }
}

pub fn host_matches(filter: &[Vec<Clause>], name: &str, groups: &[String]) -> bool {
    filter.iter().any(|ands| {
        ands.iter().all(|c| match c.field.as_str() {
            "name" => op_matches(&c.op, name, &c.value),
            _ => groups.iter().any(|g| op_matches(&c.op, g, &c.value)),
        })
    })
}

/// Hosts (with their variables and groups) of every static inventory that match `filter`,
/// rendered as a YAML inventory.
pub fn build(st: &AppState, filter: &str) -> Result<(Vec<String>, String)> {
    let f = parse_filter(filter).map_err(|e| anyhow!(e))?;
    let sources = {
        let c = st.db.lock().unwrap();
        db::query(
            &c,
            "SELECT id, content FROM inventories WHERE kind = 'static' ORDER BY id",
            &[],
        )?
    };
    let mut hosts: indexmap::IndexMap<String, Map<String, Value>> = Default::default();
    let mut groups: indexmap::IndexMap<String, Vec<String>> = Default::default();
    for (n, src) in sources.iter().enumerate() {
        let content = src["content"].as_str().unwrap_or("");
        let ext = if content.trim_start().starts_with("---")
            || content
                .lines()
                .find(|l| !l.trim().is_empty())
                .is_some_and(|l| l.trim_end().ends_with(':') && !l.starts_with('['))
        {
            "yml"
        } else {
            "ini"
        };
        let tmp = st
            .data_dir
            .join(format!("smart-{}-{n}.{ext}", std::process::id()));
        std::fs::write(&tmp, content)?;
        let loaded = crate::inventory::Inventory::load(&tmp.display().to_string());
        let _ = std::fs::remove_file(&tmp);
        let Ok(inv) = loaded else { continue };
        for h in &inv.hosts {
            let gs: Vec<String> = inv
                .groups_of(h)
                .into_iter()
                .filter(|g| g != "ungrouped")
                .collect();
            if host_matches(&f, h, &gs) && !hosts.contains_key(h) {
                hosts.insert(h.clone(), inv.vars_for(h));
                for g in gs {
                    groups.entry(g).or_default().push(h.clone());
                }
            }
        }
    }
    let mut all = Map::new();
    all.insert(
        "hosts".into(),
        Value::Object(
            hosts
                .iter()
                .map(|(h, v)| (h.clone(), Value::Object(v.clone())))
                .collect(),
        ),
    );
    let children: Map<String, Value> = groups
        .iter()
        .map(|(g, hs)| {
            (
                g.clone(),
                json!({"hosts": hs.iter().map(|h| (h.clone(), Value::Null)).collect::<Map<String, Value>>()}),
            )
        })
        .collect();
    if !children.is_empty() {
        all.insert("children".into(), Value::Object(children));
    }
    let yaml = serde_yaml::to_string(&json!({"all": Value::Object(all)}))?;
    Ok((hosts.keys().cloned().collect(), yaml))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_parsing_and_matching() {
        let f = parse_filter("name__icontains=WEB and group__name=prod or name=db1").unwrap();
        assert_eq!(f.len(), 2);
        assert!(host_matches(&f, "web01", &["prod".into()]));
        assert!(!host_matches(&f, "web01", &["dev".into()]));
        assert!(host_matches(&f, "db1", &[]));
        assert!(!host_matches(&f, "db2", &["prod".into()]));
        assert!(parse_filter("nonsense").is_err());
        assert!(parse_filter("color=red").is_err());
        assert!(parse_filter("name__nope=x").is_err());
        let r = parse_filter("name__regex=^web[0-9]+$").unwrap();
        assert!(host_matches(&r, "web7", &[]));
        assert!(!host_matches(&r, "webx", &[]));
    }
}
