//! Runner helpers: `with_*` loop constructs.
#![allow(unused_imports)]
use super::*;

pub(super) fn with_transform(kind: &str, v: Value, t: &Task, play: &Play) -> Result<Vec<Value>> {
    let list = |v: &Value| -> Vec<Value> {
        match v {
            Value::Array(a) => a.clone(),
            Value::Null => vec![],
            o => vec![o.clone()],
        }
    };
    Ok(match kind {
        "first_found" => {
            let (files, paths, skip) = match &v {
                Value::Object(o) => (
                    list(o.get("files").unwrap_or(&Value::Null)),
                    list(o.get("paths").unwrap_or(&Value::Null)),
                    o.get("skip").and_then(loose_bool).unwrap_or(false),
                ),
                Value::Array(a) if a.iter().any(|x| x.is_object()) => {
                    let (mut f, mut p, mut sk) = (vec![], vec![], false);
                    for x in a {
                        match x {
                            Value::Object(o) => {
                                f.extend(list(o.get("files").unwrap_or(&Value::Null)));
                                p.extend(list(o.get("paths").unwrap_or(&Value::Null)));
                                sk |= o.get("skip").and_then(loose_bool).unwrap_or(false);
                            }
                            other => f.push(other.clone()),
                        }
                    }
                    (f, p, sk)
                }
                other => (list(other), vec![], false),
            };
            let mut dirs: Vec<PathBuf> = vec![];
            for p in &paths {
                let p = PathBuf::from(vstr(p));
                dirs.push(if p.is_absolute() { p } else { t.dir.join(p) });
            }
            for sub in ["", "vars", "tasks", "files", "templates", "defaults"] {
                dirs.push(t.dir.join(sub));
                dirs.push(play.dir.join(sub));
            }
            for f in &files {
                let f = vstr(f);
                if Path::new(&f).is_absolute() && Path::new(&f).exists() {
                    return Ok(vec![Value::String(f)]);
                }
                for d in &dirs {
                    let c = d.join(&f);
                    if c.is_file() {
                        return Ok(vec![Value::String(c.display().to_string())]);
                    }
                }
            }
            if skip {
                vec![]
            } else {
                return Err(anyhow!("No file was found when using first_found"));
            }
        }
        "fileglob" => {
            let mut out = vec![];
            for pat in list(&v) {
                let pat = vstr(&pat);
                let full = if Path::new(&pat).is_absolute() {
                    PathBuf::from(&pat)
                } else {
                    // `files/` next to the playbook first, then the playbook directory itself
                    let in_files = t.dir.join("files").join(&pat);
                    if in_files.parent().is_some_and(|p| p.is_dir()) {
                        in_files
                    } else {
                        t.dir.join(&pat)
                    }
                };
                let (dir, fp) = (
                    full.parent().unwrap_or(Path::new(".")).to_path_buf(),
                    full.file_name()
                        .map(|f| f.to_string_lossy().to_string())
                        .unwrap_or_default(),
                );
                let re = regex::Regex::new(&format!(
                    "^{}$",
                    regex::escape(&fp).replace("\\*", ".*").replace("\\?", ".")
                ))?;
                let mut hits: Vec<String> = std::fs::read_dir(&dir)
                    .map(|rd| {
                        rd.flatten()
                            .filter(|e| {
                                e.path().is_file() && re.is_match(&e.file_name().to_string_lossy())
                            })
                            .map(|e| e.path().display().to_string())
                            .collect()
                    })
                    .unwrap_or_default();
                hits.sort();
                out.extend(hits.into_iter().map(Value::from));
            }
            out
        }
        "nested" | "product" | "cartesian" => {
            let mut acc: Vec<Vec<Value>> = vec![vec![]];
            for l in list(&v) {
                let items = list(&l);
                acc = acc
                    .into_iter()
                    .flat_map(|p| {
                        items.iter().map(move |i| {
                            let mut q = p.clone();
                            q.push(i.clone());
                            q
                        })
                    })
                    .collect();
            }
            acc.into_iter().map(Value::Array).collect()
        }
        "together" | "zip" => {
            // real Ansible pads shorter lists with null (itertools.zip_longest)
            let ls: Vec<Vec<Value>> = list(&v).iter().map(list).collect();
            let n = ls.iter().map(|l| l.len()).max().unwrap_or(0);
            (0..n)
                .map(|i| {
                    Value::Array(
                        ls.iter()
                            .map(|l| l.get(i).cloned().unwrap_or(Value::Null))
                            .collect(),
                    )
                })
                .collect()
        }
        "indexed_items" => list(&v)
            .into_iter()
            .enumerate()
            .map(|(i, x)| json!([i, x]))
            .collect(),
        "flattened" => {
            fn fl(v: &Value, out: &mut Vec<Value>) {
                match v {
                    Value::Array(a) => a.iter().for_each(|x| fl(x, out)),
                    o => out.push(o.clone()),
                }
            }
            let mut out = vec![];
            fl(&v, &mut out);
            out
        }
        "random_choice" => list(&v).into_iter().take(1).collect(),
        "subelements" => {
            let l = list(&v);
            let (items, key) = (
                l.first().cloned().unwrap_or(Value::Null),
                l.get(1).map(vstr).unwrap_or_default(),
            );
            let mut out = vec![];
            for it in list(&items) {
                for sub in list(it.get(&key).unwrap_or(&Value::Null)) {
                    out.push(json!([it, sub]));
                }
            }
            out
        }
        "sequence" => {
            // `with_sequence: start=1 end=3 stride=2` (k=v string) or a mapping
            let o = match v {
                Value::String(s) => s
                    .split_whitespace()
                    .filter_map(|kv| kv.split_once('='))
                    .map(|(k, v)| (k.to_string(), Value::String(v.to_string())))
                    .collect(),
                other => other.as_object().cloned().unwrap_or_default(),
            };
            let g = |k: &str| {
                o.get(k).and_then(|x| {
                    x.as_i64()
                        .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
                })
            };
            let (start, step) = (g("start").unwrap_or(1), g("stride").unwrap_or(1).max(1));
            let end = g("end")
                .or_else(|| g("count").map(|c| start + (c - 1) * step))
                .unwrap_or(start);
            let fmt = o.get("format").and_then(|f| f.as_str());
            let mut out = vec![];
            let mut i = start;
            while i <= end {
                out.push(Value::String(match fmt {
                    Some(f) => f
                        .replace("%02d", &format!("{i:02}"))
                        .replace("%d", &i.to_string()),
                    None => i.to_string(),
                }));
                i += step;
            }
            out
        }
        other => return Err(anyhow!("unsupported loop construct with_{other}")),
    })
}
