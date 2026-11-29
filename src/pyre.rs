//! Python-flavoured regular expressions: the fast `regex` engine first, `fancy-regex`
//! (look-around, back-references) when the pattern needs it. Used by lineinfile/replace/blockinfile.
use anyhow::{Result, anyhow};

pub enum PyRegex {
    Std(regex::Regex),
    Fancy(fancy_regex::Regex),
}

/// Python spellings that differ from Rust's syntax.
fn translate(p: &str) -> String {
    p.replace("\\Z", "\\z")
}

impl PyRegex {
    pub fn new(pat: &str, multiline: bool) -> Result<Self> {
        let p = translate(pat);
        let std = regex::RegexBuilder::new(&p).multi_line(multiline).build();
        match std {
            Ok(r) => Ok(PyRegex::Std(r)),
            Err(std_err) => {
                let prefixed = if multiline { format!("(?m){p}") } else { p };
                fancy_regex::Regex::new(&prefixed)
                    .map(PyRegex::Fancy)
                    .map_err(|_| anyhow!("bad regexp: {std_err}"))
            }
        }
    }

    pub fn is_match(&self, t: &str) -> bool {
        match self {
            PyRegex::Std(r) => r.is_match(t),
            PyRegex::Fancy(r) => r.is_match(t).unwrap_or(false),
        }
    }

    /// Number of non-overlapping matches.
    pub fn count(&self, t: &str) -> usize {
        match self {
            PyRegex::Std(r) => r.find_iter(t).count(),
            PyRegex::Fancy(r) => r.find_iter(t).filter_map(|m| m.ok()).count(),
        }
    }

    /// Replace all matches; `rep` uses `${1}` / `${name}` references (see `template::py_repl`).
    pub fn replace_all(&self, t: &str, rep: &str) -> String {
        match self {
            PyRegex::Std(r) => r.replace_all(t, rep).into_owned(),
            PyRegex::Fancy(r) => {
                let mut out = String::new();
                let mut last = 0;
                for c in r.captures_iter(t).flatten() {
                    let m = c.get(0).unwrap();
                    out.push_str(&t[last..m.start()]);
                    c.expand(rep, &mut out);
                    last = m.end();
                }
                out.push_str(&t[last..]);
                out
            }
        }
    }

    /// Replace the first match only.
    pub fn replace_first(&self, t: &str, rep: &str) -> String {
        match self {
            PyRegex::Std(r) => r.replace(t, rep).into_owned(),
            PyRegex::Fancy(r) => match r.captures(t) {
                Ok(Some(c)) => {
                    let m = c.get(0).unwrap();
                    let mut out = t[..m.start()].to_string();
                    c.expand(rep, &mut out);
                    out.push_str(&t[m.end()..]);
                    out
                }
                _ => t.to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookahead_and_backrefs_use_fancy() {
        let r = PyRegex::new(r"foo(?=bar)", false).unwrap();
        assert!(r.is_match("foobar") && !r.is_match("foobaz"));
        let r = PyRegex::new(r"(\w)\1", false).unwrap();
        assert_eq!(r.replace_all("aabcc", "<${1}>"), "<a>b<c>");
        assert!(matches!(
            PyRegex::new("a+", false).unwrap(),
            PyRegex::Std(_)
        ));
        assert!(PyRegex::new("[unclosed", false).is_err());
    }
}
