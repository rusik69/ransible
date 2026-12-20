//! Extra Jinja filters: IP address helpers (`ansible.utils.*`), password hashing, seeded random,
//! combinatorics, community.general collection filters.
use minijinja::value::{Kwargs, Value as MValue};
use minijinja::{Environment, Error, ErrorKind};
use serde_json::Value;
use sha2::Digest;

fn err(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidOperation, msg.into())
}
fn tj(v: &MValue) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}
fn fj(v: &Value) -> MValue {
    MValue::from(minijinja::value::Serde(v))
}

// ---------------------------------------------------------------- IP addresses

/// An address with optional prefix; v4 stored in the low 32 bits of `ip`.
#[derive(Clone, Copy, Debug)]
struct Net {
    ip: u128,
    prefix: u8,
    v6: bool,
    has_prefix: bool,
}

fn parse_v4(s: &str) -> Option<u32> {
    let p: Vec<&str> = s.split('.').collect();
    if p.len() != 4 {
        return None;
    }
    let mut v = 0u32;
    for x in p {
        if x.is_empty() || x.len() > 3 || !x.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        v = v << 8 | x.parse::<u8>().ok()? as u32;
    }
    Some(v)
}

fn parse_net(s: &str) -> Option<Net> {
    let s = s.trim();
    let (addr, pfx) = match s.split_once('/') {
        Some((a, p)) => (a, Some(p)),
        None => (s, None),
    };
    if let Some(v) = parse_v4(addr) {
        let prefix = match pfx {
            Some(p) => {
                if p.contains('.') {
                    // netmask form
                    let m = parse_v4(p)?;
                    if m.count_ones() != m.leading_ones() {
                        return None;
                    }
                    m.leading_ones() as u8
                } else {
                    let n: u8 = p.parse().ok()?;
                    if n > 32 {
                        return None;
                    }
                    n
                }
            }
            None => 32,
        };
        return Some(Net {
            ip: v as u128,
            prefix,
            v6: false,
            has_prefix: pfx.is_some(),
        });
    }
    let a: std::net::Ipv6Addr = addr.parse().ok()?;
    let prefix = match pfx {
        Some(p) => {
            let n: u8 = p.parse().ok()?;
            if n > 128 {
                return None;
            }
            n
        }
        None => 128,
    };
    Some(Net {
        ip: u128::from(a),
        prefix,
        v6: true,
        has_prefix: pfx.is_some(),
    })
}

impl Net {
    fn bits(&self) -> u32 {
        if self.v6 { 128 } else { 32 }
    }
    fn mask(&self) -> u128 {
        let b = self.bits();
        let full: u128 = if self.v6 { u128::MAX } else { u32::MAX as u128 };
        if self.prefix == 0 {
            0
        } else {
            (full << (b - self.prefix as u32)) & full
        }
    }
    fn network(&self) -> u128 {
        self.ip & self.mask()
    }
    fn broadcast(&self) -> u128 {
        let full: u128 = if self.v6 { u128::MAX } else { u32::MAX as u128 };
        self.network() | (!self.mask() & full)
    }
    fn size(&self) -> u128 {
        if self.prefix == 0 && self.v6 {
            u128::MAX
        } else {
            1u128 << (self.bits() - self.prefix as u32)
        }
    }
    fn fmt_ip(&self, ip: u128) -> String {
        if self.v6 {
            std::net::Ipv6Addr::from(ip).to_string()
        } else {
            std::net::Ipv4Addr::from(ip as u32).to_string()
        }
    }
    fn is_private(&self) -> bool {
        if self.v6 {
            let a = std::net::Ipv6Addr::from(self.ip);
            (a.segments()[0] & 0xfe00) == 0xfc00
                || a.is_loopback()
                || (a.segments()[0] & 0xffc0) == 0xfe80
        } else {
            let a = std::net::Ipv4Addr::from(self.ip as u32);
            a.is_private() || a.is_loopback() || a.is_link_local()
        }
    }
}

fn ipaddr_one(n: Net, raw: &str, q: &str) -> Value {
    let addr = n.fmt_ip(n.ip);
    let with = |ip: u128, p: u8| format!("{}/{}", n.fmt_ip(ip), p);
    match q {
        "" => Value::String(if n.has_prefix || raw.contains('/') {
            with(n.ip, n.prefix)
        } else {
            addr
        }),
        "address" | "ip" => Value::String(addr),
        "host" | "host/prefix" => Value::String(with(n.ip, n.prefix)),
        "net" | "network/prefix" | "cidr" | "subnet" => Value::String(with(n.network(), n.prefix)),
        "network" => Value::String(n.fmt_ip(n.network())),
        "netmask" if !n.v6 => Value::String(n.fmt_ip(n.mask())),
        "hostmask" if !n.v6 => Value::String(n.fmt_ip(!n.mask() & u32::MAX as u128)),
        "prefix" => Value::from(n.prefix as i64),
        "broadcast" if !n.v6 => Value::String(n.fmt_ip(n.broadcast())),
        "size" => Value::from(n.size() as u64),
        "int" => Value::from(n.ip as u64),
        "1st_usable" => Value::String(n.fmt_ip(n.network() + if n.prefix < 31 { 1 } else { 0 })),
        "last_usable" => {
            Value::String(n.fmt_ip(n.broadcast() - if n.prefix < 31 && !n.v6 { 1 } else { 0 }))
        }
        "private" => {
            if n.is_private() {
                Value::String(if n.has_prefix {
                    with(n.ip, n.prefix)
                } else {
                    addr
                })
            } else {
                Value::Bool(false)
            }
        }
        "public" => {
            if !n.is_private() {
                Value::String(if n.has_prefix {
                    with(n.ip, n.prefix)
                } else {
                    addr
                })
            } else {
                Value::Bool(false)
            }
        }
        "ipv4" if !n.v6 => Value::String(if n.has_prefix {
            with(n.ip, n.prefix)
        } else {
            addr
        }),
        "ipv6" if n.v6 => Value::String(if n.has_prefix {
            with(n.ip, n.prefix)
        } else {
            addr
        }),
        "ipv4" | "ipv6" => Value::Bool(false),
        "revdns" if !n.v6 => {
            let o = (n.ip as u32).to_be_bytes();
            Value::String(format!("{}.{}.{}.{}.in-addr.arpa.", o[3], o[2], o[1], o[0]))
        }
        "wrap" => Value::String(if n.v6 { format!("[{addr}]") } else { addr }),
        _ => Value::Bool(false),
    }
}

fn ip_map(v: &Value, q: &str) -> Value {
    match v {
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|x| ip_map(x, q))
                .filter(|x| *x != Value::Bool(false))
                .collect(),
        ),
        Value::String(s) => match parse_net(s) {
            Some(n) => ipaddr_one(n, s, q),
            None => Value::Bool(false),
        },
        Value::Number(n) => {
            let s = n.to_string();
            match parse_net(&s) {
                Some(n) => ipaddr_one(n, &s, q),
                None => Value::Bool(false),
            }
        }
        _ => Value::Bool(false),
    }
}

fn merge_cidrs(mut nets: Vec<(u128, u8, bool)>) -> Vec<(u128, u8, bool)> {
    nets.sort();
    nets.dedup();
    loop {
        let mut changed = false;
        let mut out: Vec<(u128, u8, bool)> = vec![];
        for n in nets.iter().copied() {
            if let Some(last) = out.last().copied() {
                let (lip, lp, lv6) = last;
                let bits = if lv6 { 128u32 } else { 32 };
                let lsize = 1u128 << (bits - lp as u32);
                // contained
                if lv6 == n.2 && n.0 >= lip && n.0 < lip + lsize && n.1 >= lp {
                    changed = true;
                    continue;
                }
                // siblings -> parent
                if lv6 == n.2
                    && lp == n.1
                    && lp > 0
                    && n.0 == lip + lsize
                    && (lip >> (bits - lp as u32)).is_multiple_of(2)
                {
                    out.pop();
                    out.push((lip, lp - 1, lv6));
                    changed = true;
                    continue;
                }
            }
            out.push(n);
        }
        nets = out;
        if !changed {
            break;
        }
    }
    nets
}

fn register_ip(env: &mut Environment<'static>) {
    env.add_filter("ipaddr", |v: MValue, q: Option<MValue>| -> MValue {
        let q = q
            .map(|q| {
                q.as_str()
                    .map(String::from)
                    .unwrap_or_else(|| q.to_string())
            })
            .unwrap_or_default();
        fj(&ip_map(&tj(&v), &q))
    });
    env.add_filter("ipv4", |v: MValue, q: Option<String>| -> MValue {
        let q = match q.as_deref() {
            None | Some("") => "ipv4".to_string(),
            Some(x) => x.to_string(),
        };
        let j = tj(&v);
        let r = ip_map(&j, "ipv4");
        if q == "ipv4" {
            fj(&r)
        } else {
            fj(&ip_map(&r, &q))
        }
    });
    env.add_filter("ipv6", |v: MValue, q: Option<String>| -> MValue {
        let q = match q.as_deref() {
            None | Some("") => "ipv6".to_string(),
            Some(x) => x.to_string(),
        };
        let j = tj(&v);
        let r = ip_map(&j, "ipv6");
        if q == "ipv6" {
            fj(&r)
        } else {
            fj(&ip_map(&r, &q))
        }
    });
    env.add_filter("ipwrap", |v: MValue| -> MValue {
        let j = tj(&v);
        match &j {
            Value::Array(a) => fj(&Value::Array(
                a.iter()
                    .map(
                        |x| match x.as_str().and_then(|s| parse_net(s).map(|n| (n, s))) {
                            Some((n, s)) if n.v6 && !s.starts_with('[') => {
                                Value::String(format!("[{s}]"))
                            }
                            _ => x.clone(),
                        },
                    )
                    .collect(),
            )),
            Value::String(s) => match parse_net(s) {
                Some(n) if n.v6 && !s.starts_with('[') => fj(&Value::String(format!("[{s}]"))),
                _ => v,
            },
            _ => v,
        }
    });
    env.add_filter(
        "ipsubnet",
        |v: MValue, a1: Option<MValue>, a2: Option<MValue>| -> MValue {
            let s = v
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| v.to_string());
            let Some(n) = parse_net(&s) else {
                return fj(&Value::Bool(false));
            };
            let cidr = |ip: u128, p: u8| Value::String(format!("{}/{}", n.fmt_ip(ip), p));
            let target = a1.as_ref().and_then(|x| i64::try_from(x.clone()).ok());
            match (
                target,
                a2.as_ref().and_then(|x| i64::try_from(x.clone()).ok()),
            ) {
                (None, _) => fj(&cidr(n.network(), n.prefix)),
                (Some(t), None) => {
                    let t = t as u8;
                    if t >= n.prefix {
                        fj(&Value::from(1u64 << (t - n.prefix).min(63)))
                    } else {
                        let m = Net { prefix: t, ..n };
                        fj(&cidr(m.network(), t))
                    }
                }
                (Some(t), Some(idx)) => {
                    let t = t as u8;
                    if t < n.prefix {
                        return fj(&Value::Bool(false));
                    }
                    let count = 1i64 << (t - n.prefix).min(62);
                    let i = if idx < 0 { count + idx } else { idx };
                    if i < 0 || i >= count {
                        return fj(&Value::Bool(false));
                    }
                    let sub = Net { prefix: t, ..n };
                    let step = sub.size();
                    fj(&cidr(n.network() + step * i as u128, t))
                }
            }
        },
    );
    env.add_filter(
        "cidr_merge",
        |v: MValue, action: Option<String>| -> MValue {
            let j = tj(&v);
            let list: Vec<Net> = j
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().and_then(parse_net))
                        .collect()
                })
                .unwrap_or_default();
            if action.as_deref() == Some("span") {
                if list.is_empty() {
                    return fj(&Value::Null);
                }
                let v6 = list[0].v6;
                let lo = list.iter().map(|n| n.network()).min().unwrap_or(0);
                let hi = list.iter().map(|n| n.broadcast()).max().unwrap_or(0);
                let bits = if v6 { 128u32 } else { 32 };
                let mut p = bits;
                while p > 0 && (lo >> (bits - p)) != (hi >> (bits - p)) {
                    p -= 1;
                }
                let m = Net {
                    ip: lo,
                    prefix: p as u8,
                    v6,
                    has_prefix: true,
                };
                return fj(&Value::String(format!("{}/{}", m.fmt_ip(m.network()), p)));
            }
            let nets = merge_cidrs(list.iter().map(|n| (n.network(), n.prefix, n.v6)).collect());
            let out: Vec<Value> = nets
                .into_iter()
                .map(|(ip, p, v6)| {
                    let n = Net {
                        ip,
                        prefix: p,
                        v6,
                        has_prefix: true,
                    };
                    Value::String(format!("{}/{}", n.fmt_ip(ip), p))
                })
                .collect();
            fj(&Value::Array(out))
        },
    );
    env.add_filter("ipmath", |v: MValue, n: i64| -> Result<MValue, Error> {
        let s = v
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| v.to_string());
        let net = parse_net(&s).ok_or_else(|| err(format!("ipmath: {s} is not an IP address")))?;
        let ip = if n >= 0 {
            net.ip.wrapping_add(n as u128)
        } else {
            net.ip.wrapping_sub((-n) as u128)
        };
        let ip = if net.v6 { ip } else { ip & u32::MAX as u128 };
        Ok(MValue::from(net.fmt_ip(ip)))
    });
    env.add_filter("hwaddr", |v: MValue, q: Option<String>| -> MValue {
        let s = v.as_str().map(String::from).unwrap_or_default();
        let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
        if hex.len() != 12 {
            return fj(&Value::Bool(false));
        }
        let pairs: Vec<&str> = (0..6).map(|i| &hex[i * 2..i * 2 + 2]).collect();
        let out = match q.as_deref() {
            Some("bare") => hex.to_lowercase(),
            Some("linux") | None | Some("") => pairs.join(":").to_lowercase(),
            Some("win") => pairs.join("-").to_uppercase(),
            Some("cisco") => {
                format!("{}.{}.{}", &hex[0..4], &hex[4..8], &hex[8..12]).to_lowercase()
            }
            Some(_) => return fj(&Value::Bool(false)),
        };
        MValue::from(out)
    });
}

// ---------------------------------------------------------------- password_hash

const CRYPT_B64: &[u8] = b"./0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn crypt_b64(mut v: u32, n: usize, out: &mut String) {
    for _ in 0..n {
        out.push(CRYPT_B64[(v & 0x3f) as usize] as char);
        v >>= 6;
    }
}

fn random_salt(n: usize) -> String {
    use rand::RngExt;
    let mut r = rand::rng();
    (0..n)
        .map(|_| CRYPT_B64[r.random_range(0..64)] as char)
        .collect()
}

/// Drepper's SHA-crypt for SHA-256/512.
fn sha_crypt<D: Digest + Clone>(pw: &[u8], salt: &[u8], rounds: u32) -> Vec<u8> {
    let hl = <D as Digest>::output_size();
    let mut b = D::new();
    b.update(pw);
    b.update(salt);
    b.update(pw);
    let bsum = b.finalize();
    let mut a = D::new();
    a.update(pw);
    a.update(salt);
    let mut n = pw.len();
    while n > hl {
        a.update(&bsum);
        n -= hl;
    }
    a.update(&bsum[..n]);
    let mut n = pw.len();
    while n > 0 {
        if n & 1 == 1 {
            a.update(&bsum);
        } else {
            a.update(pw);
        }
        n >>= 1;
    }
    let mut asum = a.finalize();
    let mut dp = D::new();
    for _ in 0..pw.len() {
        dp.update(pw);
    }
    let dpsum = dp.finalize();
    let p: Vec<u8> = (0..pw.len()).map(|i| dpsum[i % hl]).collect();
    let mut ds = D::new();
    for _ in 0..(16 + asum[0] as usize) {
        ds.update(salt);
    }
    let dssum = ds.finalize();
    let s: Vec<u8> = (0..salt.len()).map(|i| dssum[i % hl]).collect();
    for i in 0..rounds {
        let mut c = D::new();
        if i & 1 == 1 {
            c.update(&p);
        } else {
            c.update(&asum);
        }
        if i % 3 != 0 {
            c.update(&s);
        }
        if i % 7 != 0 {
            c.update(&p);
        }
        if i & 1 == 1 {
            c.update(&asum);
        } else {
            c.update(&p);
        }
        asum = c.finalize();
    }
    asum.to_vec()
}

fn sha512_crypt(pw: &str, salt: &str, rounds: u32, explicit: bool) -> String {
    let salt = &salt[..salt.len().min(16)];
    let h = sha_crypt::<sha2::Sha512>(pw.as_bytes(), salt.as_bytes(), rounds);
    let order: [(usize, usize, usize); 21] = [
        (0, 21, 42),
        (22, 43, 1),
        (44, 2, 23),
        (3, 24, 45),
        (25, 46, 4),
        (47, 5, 26),
        (6, 27, 48),
        (28, 49, 7),
        (50, 8, 29),
        (9, 30, 51),
        (31, 52, 10),
        (53, 11, 32),
        (12, 33, 54),
        (34, 55, 13),
        (56, 14, 35),
        (15, 36, 57),
        (37, 58, 16),
        (59, 17, 38),
        (18, 39, 60),
        (40, 61, 19),
        (62, 20, 41),
    ];
    let mut out = String::new();
    for (a, b, c) in order {
        crypt_b64(
            (h[a] as u32) << 16 | (h[b] as u32) << 8 | h[c] as u32,
            4,
            &mut out,
        );
    }
    crypt_b64(h[63] as u32, 2, &mut out);
    let r = if explicit {
        format!("rounds={rounds}$")
    } else {
        String::new()
    };
    format!("$6${r}{salt}${out}")
}

fn sha256_crypt(pw: &str, salt: &str, rounds: u32, explicit: bool) -> String {
    let salt = &salt[..salt.len().min(16)];
    let h = sha_crypt::<sha2::Sha256>(pw.as_bytes(), salt.as_bytes(), rounds);
    let order: [(usize, usize, usize); 10] = [
        (0, 10, 20),
        (21, 1, 11),
        (12, 22, 2),
        (3, 13, 23),
        (24, 4, 14),
        (15, 25, 5),
        (6, 16, 26),
        (27, 7, 17),
        (18, 28, 8),
        (9, 19, 29),
    ];
    let mut out = String::new();
    for (a, b, c) in order {
        crypt_b64(
            (h[a] as u32) << 16 | (h[b] as u32) << 8 | h[c] as u32,
            4,
            &mut out,
        );
    }
    crypt_b64((h[31] as u32) << 8 | h[30] as u32, 3, &mut out);
    let r = if explicit {
        format!("rounds={rounds}$")
    } else {
        String::new()
    };
    format!("$5${r}{salt}${out}")
}

fn md5_crypt(pw: &str, salt: &str) -> String {
    use md5::{Digest as _, Md5};
    let salt = &salt[..salt.len().min(8)];
    let (pw, sb) = (pw.as_bytes(), salt.as_bytes());
    let mut alt = Md5::new();
    alt.update(pw);
    alt.update(sb);
    alt.update(pw);
    let altsum = alt.finalize();
    let mut ctx = Md5::new();
    ctx.update(pw);
    ctx.update(b"$1$");
    ctx.update(sb);
    let mut n = pw.len();
    while n > 0 {
        ctx.update(&altsum[..n.min(16)]);
        n = n.saturating_sub(16);
    }
    let mut n = pw.len();
    while n > 0 {
        if n & 1 == 1 {
            ctx.update([0u8]);
        } else {
            ctx.update(&pw[..1]);
        }
        n >>= 1;
    }
    let mut fin = ctx.finalize();
    for i in 0..1000 {
        let mut c = Md5::new();
        if i & 1 == 1 {
            c.update(pw);
        } else {
            c.update(fin);
        }
        if i % 3 != 0 {
            c.update(sb);
        }
        if i % 7 != 0 {
            c.update(pw);
        }
        if i & 1 == 1 {
            c.update(fin);
        } else {
            c.update(pw);
        }
        fin = c.finalize();
    }
    let h = fin;
    let mut out = String::new();
    for (a, b, c) in [(0, 6, 12), (1, 7, 13), (2, 8, 14), (3, 9, 15), (4, 10, 5)] {
        crypt_b64(
            (h[a] as u32) << 16 | (h[b] as u32) << 8 | h[c] as u32,
            4,
            &mut out,
        );
    }
    crypt_b64(h[11] as u32, 2, &mut out);
    format!("$1${salt}${out}")
}

pub fn password_hash(
    pw: &str,
    kind: &str,
    salt: Option<&str>,
    rounds: Option<u32>,
) -> Result<String, Error> {
    match kind {
        "sha512" => {
            let salt = salt.map(String::from).unwrap_or_else(|| random_salt(16));
            let r = rounds.unwrap_or(656_000);
            Ok(sha512_crypt(pw, &salt, r, r != 5000))
        }
        "sha256" => {
            let salt = salt.map(String::from).unwrap_or_else(|| random_salt(16));
            let r = rounds.unwrap_or(535_000);
            Ok(sha256_crypt(pw, &salt, r, r != 5000))
        }
        "md5" => Ok(md5_crypt(
            pw,
            &salt.map(String::from).unwrap_or_else(|| random_salt(8)),
        )),
        "bcrypt" | "blowfish" => {
            use rand::Rng;
            let mut s = [0u8; 16];
            match salt {
                Some(sv) => {
                    // 22-char bcrypt-base64 salt
                    let raw = sv.as_bytes();
                    for (i, b) in s.iter_mut().enumerate() {
                        *b = raw.get(i).copied().unwrap_or(0);
                    }
                }
                None => rand::rng().fill_bytes(&mut s),
            }
            let cost = rounds.unwrap_or(12);
            bcrypt::hash_with_salt(pw, cost, s)
                .map(|h| h.format_for_version(bcrypt::Version::TwoB))
                .map_err(|e| err(format!("bcrypt: {e}")))
        }
        other => Err(err(format!("{other} is not a valid/supported hash type"))),
    }
}

// ---------------------------------------------------------------- Python-compatible Mersenne Twister

pub struct PyRandom {
    mt: [u32; 624],
    idx: usize,
}

impl PyRandom {
    fn init_genrand(s: u32) -> [u32; 624] {
        let mut mt = [0u32; 624];
        mt[0] = s;
        for i in 1..624 {
            mt[i] = 1812433253u32
                .wrapping_mul(mt[i - 1] ^ (mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        mt
    }
    fn from_key(key: &[u32]) -> PyRandom {
        let mut mt = Self::init_genrand(19650218);
        let (mut i, mut j) = (1usize, 0usize);
        let n = 624usize;
        for _ in 0..n.max(key.len()) {
            mt[i] = (mt[i] ^ (mt[i - 1] ^ (mt[i - 1] >> 30)).wrapping_mul(1664525))
                .wrapping_add(key[j])
                .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= n {
                mt[0] = mt[n - 1];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
        }
        for _ in 0..n - 1 {
            mt[i] = (mt[i] ^ (mt[i - 1] ^ (mt[i - 1] >> 30)).wrapping_mul(1566083941))
                .wrapping_sub(i as u32);
            i += 1;
            if i >= n {
                mt[0] = mt[n - 1];
                i = 1;
            }
        }
        mt[0] = 0x8000_0000;
        PyRandom { mt, idx: n }
    }
    /// `random.Random(seed)` for a str seed (Python 3 seeding version 2).
    pub fn from_str_seed(seed: &str) -> PyRandom {
        let mut bytes = seed.as_bytes().to_vec();
        let digest = sha2::Sha512::digest(seed.as_bytes());
        bytes.extend_from_slice(&digest);
        // big-endian integer -> little-endian 32-bit words
        let mut words: Vec<u32> = vec![];
        let mut i = bytes.len();
        while i > 0 {
            let lo = i.saturating_sub(4);
            let chunk = &bytes[lo..i];
            let mut w = 0u32;
            for b in chunk {
                w = w << 8 | *b as u32;
            }
            words.push(w);
            i = lo;
        }
        while words.len() > 1 && *words.last().unwrap() == 0 {
            words.pop();
        }
        Self::from_key(&words)
    }
    /// `random.Random(int)` seed.
    pub fn from_int_seed(seed: u64) -> PyRandom {
        let mut key = vec![seed as u32];
        if seed >> 32 != 0 {
            key.push((seed >> 32) as u32);
        }
        Self::from_key(&key)
    }
    fn next_u32(&mut self) -> u32 {
        if self.idx >= 624 {
            for k in 0..624 {
                let y = (self.mt[k] & 0x8000_0000) | (self.mt[(k + 1) % 624] & 0x7fff_ffff);
                let mut v = self.mt[(k + 397) % 624] ^ (y >> 1);
                if y & 1 == 1 {
                    v ^= 0x9908_b0df;
                }
                self.mt[k] = v;
            }
            self.idx = 0;
        }
        let mut y = self.mt[self.idx];
        self.idx += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }
    fn getrandbits(&mut self, k: u32) -> u64 {
        if k <= 32 {
            (self.next_u32() >> (32 - k)) as u64
        } else {
            let lo = self.next_u32() as u64;
            let hi = (self.next_u32() >> (64 - k)) as u64;
            lo | hi << 32
        }
    }
    pub fn randbelow(&mut self, n: u64) -> u64 {
        if n == 0 {
            return 0;
        }
        let k = 64 - n.leading_zeros();
        let mut r = self.getrandbits(k);
        while r >= n {
            r = self.getrandbits(k);
        }
        r
    }
    pub fn shuffle<T>(&mut self, x: &mut [T]) {
        for i in (1..x.len()).rev() {
            let j = self.randbelow(i as u64 + 1) as usize;
            x.swap(i, j);
        }
    }
}

pub(crate) fn seeded(seed: &MValue) -> PyRandom {
    match i64::try_from(seed.clone()) {
        Ok(n) if n >= 0 && seed.as_str().is_none() => PyRandom::from_int_seed(n as u64),
        _ => PyRandom::from_str_seed(
            &seed
                .as_str()
                .map(String::from)
                .unwrap_or_else(|| seed.to_string()),
        ),
    }
}

// ---------------------------------------------------------------- misc filters

fn merge_lists(a: Vec<Value>, b: Vec<Value>, how: &str) -> Vec<Value> {
    match how {
        "keep" => a,
        "append" => a.into_iter().chain(b).collect(),
        "prepend" => b.into_iter().chain(a).collect(),
        "append_rp" => {
            let mut v: Vec<Value> = a.into_iter().filter(|x| !b.contains(x)).collect();
            v.extend(b);
            v
        }
        "prepend_rp" => {
            let mut v = b.clone();
            v.extend(a.into_iter().filter(|x| !b.contains(x)));
            v
        }
        _ => b,
    }
}

fn combine_vals(a: &Value, b: &Value, recursive: bool, lm: &str) -> Value {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut out = x.clone();
            for (k, v) in y {
                let nv = match out.get(k) {
                    Some(old) if recursive => combine_vals(old, v, true, lm),
                    _ => v.clone(),
                };
                out.insert(k.clone(), nv);
            }
            Value::Object(out)
        }
        (Value::Array(x), Value::Array(y)) if recursive => {
            Value::Array(merge_lists(x.clone(), y.clone(), lm))
        }
        _ => b.clone(),
    }
}

fn product_of(lists: &[Vec<Value>]) -> Vec<Vec<Value>> {
    let mut out: Vec<Vec<Value>> = vec![vec![]];
    for l in lists {
        let mut next = vec![];
        for p in &out {
            for x in l {
                let mut q = p.clone();
                q.push(x.clone());
                next.push(q);
            }
        }
        out = next;
    }
    out
}

fn combos(items: &[Value], r: usize, ordered: bool) -> Vec<Value> {
    let mut out = vec![];
    fn rec(
        items: &[Value],
        r: usize,
        ordered: bool,
        start: usize,
        cur: &mut Vec<usize>,
        out: &mut Vec<Value>,
    ) {
        if cur.len() == r {
            out.push(Value::Array(
                cur.iter().map(|&i| items[i].clone()).collect(),
            ));
            return;
        }
        for i in if ordered { 0 } else { start }..items.len() {
            if ordered && cur.contains(&i) {
                continue;
            }
            cur.push(i);
            rec(items, r, ordered, i + 1, cur, out);
            cur.pop();
        }
    }
    rec(items, r, ordered, 0, &mut vec![], &mut out);
    out
}

fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let seg = |s: &str| -> Vec<(bool, String)> {
        let mut v = vec![];
        let mut cur = String::new();
        let mut num = false;
        for c in s.chars() {
            if c.is_ascii_digit() {
                if !num && !cur.is_empty() {
                    v.push((false, std::mem::take(&mut cur)));
                }
                num = true;
                cur.push(c);
            } else if c.is_alphabetic() {
                if num && !cur.is_empty() {
                    v.push((true, std::mem::take(&mut cur)));
                }
                num = false;
                cur.push(c);
            } else {
                if !cur.is_empty() {
                    v.push((num, std::mem::take(&mut cur)));
                }
            }
        }
        if !cur.is_empty() {
            v.push((num, cur));
        }
        v
    };
    let (x, y) = (seg(a), seg(b));
    for (p, q) in x.iter().zip(y.iter()) {
        let o = match (p.0, q.0) {
            (true, true) => {
                p.1.parse::<u64>()
                    .unwrap_or(0)
                    .cmp(&q.1.parse::<u64>().unwrap_or(0))
            }
            (false, false) => p.1.cmp(&q.1),
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
        };
        if o != std::cmp::Ordering::Equal {
            return o;
        }
    }
    x.len().cmp(&y.len())
}

/// Remaining ansible.builtin filters and tests.
fn register_builtin_rest(env: &mut Environment<'static>) {
    #[allow(unused_imports)]
    use std::path::{Path, PathBuf};
    fn norm(p: &str) -> String {
        let abs = p.starts_with('/');
        let mut out: Vec<&str> = vec![];
        for c in p.split('/') {
            match c {
                "" | "." => {}
                ".." => {
                    if out.last().is_some_and(|l| *l != "..") {
                        out.pop();
                    } else if !abs {
                        out.push("..");
                    }
                }
                x => out.push(x),
            }
        }
        let j = out.join("/");
        match (abs, j.is_empty()) {
            (true, _) => format!("/{j}"),
            (false, true) => ".".into(),
            _ => j,
        }
    }
    env.add_filter("normpath", |p: String| norm(&p));
    env.add_filter("relpath", |p: String, start: Option<String>| -> String {
        let start = start.unwrap_or_else(|| {
            std::env::current_dir()
                .map(|d| d.display().to_string())
                .unwrap_or_default()
        });
        let (a, b) = (norm(&p), norm(&start));
        let av: Vec<&str> = a.split('/').filter(|x| !x.is_empty()).collect();
        let bv: Vec<&str> = b.split('/').filter(|x| !x.is_empty()).collect();
        let common = av.iter().zip(bv.iter()).take_while(|(x, y)| x == y).count();
        let mut parts: Vec<String> = vec!["..".into(); bv.len() - common];
        parts.extend(av[common..].iter().map(|s| s.to_string()));
        if parts.is_empty() {
            ".".into()
        } else {
            parts.join("/")
        }
    });
    env.add_filter("commonpath", |v: MValue| -> Result<String, Error> {
        let paths: Vec<String> = tj(&v)
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(norm)).collect())
            .unwrap_or_default();
        let Some(first) = paths.first() else {
            return Err(err("commonpath() arg is an empty sequence"));
        };
        let mut common: Vec<&str> = first.split('/').collect();
        for p in &paths[1..] {
            let pv: Vec<&str> = p.split('/').collect();
            let n = common
                .iter()
                .zip(pv.iter())
                .take_while(|(a, b)| a == b)
                .count();
            common.truncate(n);
        }
        Ok(if common == [""] {
            "/".to_string()
        } else {
            common.join("/")
        })
    });
    env.add_filter("expandvars", |s: String| -> String {
        let re = regex::Regex::new(r"\$(\w+)|\$\{([^}]+)\}").unwrap();
        re.replace_all(&s, |c: &regex::Captures| {
            let n = c.get(1).or_else(|| c.get(2)).map_or("", |m| m.as_str());
            std::env::var(n).unwrap_or_else(|_| c[0].to_string())
        })
        .into_owned()
    });
    env.add_filter("fileglob", |pat: String| -> Vec<String> {
        let p = Path::new(&pat);
        let dir = p
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let name = p
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        let re = regex::Regex::new(&format!(
            "^{}$",
            regex::escape(&name)
                .replace("\\*", ".*")
                .replace("\\?", ".")
        ));
        let mut hits: Vec<String> = vec![];
        if let (Ok(re), Ok(rd)) = (re, std::fs::read_dir(dir)) {
            for e in rd.flatten() {
                if e.path().is_file() && re.is_match(&e.file_name().to_string_lossy()) {
                    hits.push(e.path().display().to_string());
                }
            }
        }
        hits.sort();
        hits
    });
    env.add_filter("forceescape", |s: String| -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&#34;")
            .replace('\'', "&#39;")
    });
    env.add_filter("urldecode", |s: String| -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'%' if i + 2 < b.len() => {
                    if let Ok(h) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                        out.push(h);
                        i += 3;
                        continue;
                    }
                    out.push(b'%');
                    i += 1;
                }
                b'+' => {
                    out.push(b' ');
                    i += 1;
                }
                c => {
                    out.push(c);
                    i += 1;
                }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    });
    env.add_filter("sha1", |s: String| -> String {
        hex::encode(sha1::Sha1::digest(s.as_bytes()))
    });
    env.add_filter("to_uuid", |s: String| -> String {
        // uuid5 in Ansible's namespace
        let ns = hex::decode("361E6D51FAEC444A9079341386DA8E2E").unwrap_or_default();
        let mut h = sha1::Sha1::new();
        h.update(&ns);
        h.update(s.as_bytes());
        let d = h.finalize();
        let mut b = [0u8; 16];
        b.copy_from_slice(&d[..16]);
        b[6] = (b[6] & 0x0f) | 0x50;
        b[8] = (b[8] & 0x3f) | 0x80;
        let x = hex::encode(b);
        format!(
            "{}-{}-{}-{}-{}",
            &x[0..8],
            &x[8..12],
            &x[12..16],
            &x[16..20],
            &x[20..32]
        )
    });
    env.add_filter("from_yaml_all", |s: String| -> Result<MValue, Error> {
        use serde::Deserialize;
        let mut out = vec![];
        for doc in serde_yaml::Deserializer::from_str(&s) {
            let v = Value::deserialize(doc).map_err(|e| err(e.to_string()))?;
            if !v.is_null() {
                out.push(v);
            }
        }
        Ok(fj(&Value::Array(out)))
    });
    env.add_filter(
        "subelements",
        |v: MValue, key: String, skip_missing: Option<bool>| -> Result<MValue, Error> {
            let items = tj(&v);
            let mut out = vec![];
            for it in items.as_array().cloned().unwrap_or_default() {
                let sub = it.get(&key).cloned();
                match sub {
                    None if skip_missing.unwrap_or(false) => continue,
                    None => {
                        return Err(err(format!("could not find '{key}' key in iterated item")));
                    }
                    Some(s) => {
                        // the filter keeps the whole item (unlike the lookup)
                        for e in s.as_array().cloned().unwrap_or_default() {
                            out.push(Value::Array(vec![it.clone(), e]));
                        }
                    }
                }
            }
            Ok(fj(&Value::Array(out)))
        },
    );
    env.add_filter(
        "rekey_on_member",
        |v: MValue, key: String, duplicates: Option<String>| -> Result<MValue, Error> {
            let data = tj(&v);
            let mut out = serde_json::Map::new();
            let items: Vec<Value> = match &data {
                Value::Array(a) => a.clone(),
                Value::Object(o) => o.values().cloned().collect(),
                _ => return Err(err("Type is not a valid list, set, or dict")),
            };
            for it in items {
                let Some(k) = it.get(&key).map(|k| {
                    k.as_str()
                        .map(String::from)
                        .unwrap_or_else(|| k.to_string())
                }) else {
                    return Err(err(format!("Key {key} was not found")));
                };
                if out.contains_key(&k) && duplicates.as_deref().unwrap_or("error") == "error" {
                    return Err(err(format!(
                        "Key {k} is not unique, cannot correctly turn into dict"
                    )));
                }
                if !(out.contains_key(&k) && duplicates.as_deref() == Some("ignore")) {
                    out.insert(k, it);
                }
            }
            Ok(fj(&Value::Object(out)))
        },
    );
    env.add_filter("xmlattr", |v: MValue, autospace: Option<bool>| -> String {
        let mut out = String::new();
        if let Value::Object(o) = tj(&v) {
            for (k, val) in o {
                if val.is_null() {
                    continue;
                }
                let s = val
                    .as_str()
                    .map(String::from)
                    .unwrap_or_else(|| val.to_string());
                out += &format!(
                    " {k}=\"{}\"",
                    s.replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;")
                        .replace('"', "&#34;")
                );
            }
        }
        if autospace.unwrap_or(true) {
            out
        } else {
            out.trim_start().to_string()
        }
    });
    env.add_filter("urlize", |s: String| -> String { py_urlize(&s) });
    // python `pprint.pformat` parity (minijinja's builtin pprint uses a different style:
    // trailing commas, multi-line). Sorted keys, single line, python repr semantics.
    env.add_filter("pprint", |v: MValue| -> String { py_repr(&tj(&v)) });
    env.add_filter("win_basename", |s: String| -> String {
        s.rsplit(['\\', '/']).next().unwrap_or("").to_string()
    });
    env.add_filter("win_dirname", |s: String| -> String {
        match s.rfind(['\\', '/']) {
            Some(i) => s[..i].to_string(),
            None => String::new(),
        }
    });
    env.add_filter("win_splitdrive", |s: String| -> Vec<String> {
        if s.len() >= 2 && s.as_bytes()[1] == b':' {
            vec![s[..2].to_string(), s[2..].to_string()]
        } else {
            vec![String::new(), s]
        }
    });
    env.add_filter(
        "unvault",
        |s: String, secret: String| -> Result<String, Error> {
            let b = crate::vault::decrypt(&s, &secret).map_err(|e| err(e.to_string()))?;
            Ok(String::from_utf8_lossy(&b).into_owned())
        },
    );
    env.add_filter(
        "vault",
        |s: String, secret: String, vaultid: Option<String>| -> Result<String, Error> {
            crate::vault::encrypt(
                s.as_bytes(),
                &secret,
                Some(vaultid.as_deref().unwrap_or("filter_default")),
            )
            .map_err(|e| err(e.to_string()))
        },
    );

    // ---- tests
    let exists = |p: String| Path::new(&p).exists();
    env.add_test("exists", exists);
    env.add_test("exist", exists);
    env.add_test("link_exists", |p: String| {
        std::fs::symlink_metadata(&p).is_ok()
    });
    for n in ["link", "is_link"] {
        env.add_test(n, |p: String| Path::new(&p).is_symlink());
    }
    env.add_test("is_dir", |p: String| Path::new(&p).is_dir());
    env.add_test("is_file", |p: String| Path::new(&p).is_file());
    for n in ["abs", "is_abs"] {
        env.add_test(n, |p: String| p.starts_with('/'));
    }
    #[cfg(unix)]
    {
        for n in ["mount", "is_mount"] {
            env.add_test(n, |p: String| -> bool {
                use std::os::unix::fs::MetadataExt;
                let Ok(m) = std::fs::metadata(&p) else {
                    return false;
                };
                let parent: PathBuf = Path::new(&p)
                    .parent()
                    .map(|x| x.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("/"));
                match std::fs::metadata(&parent) {
                    Ok(pm) => pm.dev() != m.dev() || pm.ino() == m.ino(),
                    Err(_) => false,
                }
            });
        }
        for n in ["same_file", "is_same_file"] {
            env.add_test(n, |a: String, b: String| -> bool {
                use std::os::unix::fs::MetadataExt;
                match (std::fs::metadata(a), std::fs::metadata(b)) {
                    (Ok(x), Ok(y)) => x.dev() == y.dev() && x.ino() == y.ino(),
                    _ => false,
                }
            });
        }
    }
    #[cfg(not(unix))]
    {
        for n in ["mount", "is_mount"] {
            env.add_test(n, |_p: String| false);
        }
        for n in ["same_file", "is_same_file"] {
            env.add_test(n, |a: String, b: String| a == b);
        }
    }
    for n in ["nan", "isnan"] {
        env.add_test(n, |v: f64| v.is_nan());
    }
    env.add_test("all", |v: MValue| {
        tj(&v).as_array().is_some_and(|a| {
            a.iter().all(|x| {
                !matches!(x, Value::Null | Value::Bool(false))
                    && x != &Value::from(0)
                    && x != &Value::from("")
            })
        })
    });
    env.add_test("any", |v: MValue| {
        tj(&v).as_array().is_some_and(|a| {
            a.iter().any(|x| {
                !matches!(x, Value::Null | Value::Bool(false))
                    && x != &Value::from(0)
                    && x != &Value::from("")
            })
        })
    });
    env.add_test("callable", |_v: MValue| false);
    env.add_test("contains", |seq: MValue, item: MValue| -> bool {
        match (tj(&seq), tj(&item)) {
            (Value::Array(a), i) => a.contains(&i),
            (Value::Object(o), Value::String(k)) => o.contains_key(&k),
            (Value::String(s), Value::String(i)) => s.contains(&i),
            _ => false,
        }
    });
    let subset = |a: MValue, b: MValue| -> bool {
        match (tj(&a), tj(&b)) {
            (Value::Array(x), Value::Array(y)) => x.iter().all(|i| y.contains(i)),
            _ => false,
        }
    };
    env.add_test("subset", subset);
    env.add_test("issubset", subset);
    let superset = |a: MValue, b: MValue| -> bool {
        match (tj(&a), tj(&b)) {
            (Value::Array(x), Value::Array(y)) => y.iter().all(|i| x.contains(i)),
            _ => false,
        }
    };
    env.add_test("superset", superset);
    env.add_test("issuperset", superset);
    let flag = |k: &'static str, want: bool| {
        move |v: MValue| -> bool { v.get_attr(k).map(|x| x.is_true()).unwrap_or(false) == want }
    };
    env.add_test("successful", flag("failed", false));
    env.add_test("change", flag("changed", true));
    env.add_test("skip", flag("skipped", true));
    env.add_test("unreachable", flag("unreachable", true));
    env.add_test("reachable", flag("unreachable", false));
    env.add_test("timedout", |v: MValue| {
        v.get_attr("timedout").map(|x| x.is_true()).unwrap_or(false)
    });
    env.add_test("finished", |v: MValue| {
        // real: key absent (non-async result) warns and returns True; get_attr yields
        // Ok(Undefined) for a missing key, so check definedness, not Result-ness
        match v.get_attr("finished") {
            Ok(x) if !x.is_undefined() => x.is_true(),
            _ => true,
        }
    });
    env.add_test("started", |v: MValue| match v.get_attr("started") {
        Ok(x) if !x.is_undefined() => x.is_true(),
        _ => true,
    });
    env.add_test("uri", |s: String, schemes: Option<MValue>| -> bool {
        let Some((scheme, rest)) = s.split_once(':') else {
            return false;
        };
        if scheme.is_empty()
            || !scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
            || rest.is_empty()
        {
            return false;
        }
        match schemes.map(|m| tj(&m)) {
            Some(Value::Array(a)) => a.iter().any(|x| x.as_str() == Some(scheme)),
            _ => true,
        }
    });
    env.add_test("url", |s: String, schemes: Option<MValue>| -> bool {
        let Some((scheme, rest)) = s.split_once("://") else {
            return false;
        };
        if rest.is_empty() {
            return false;
        }
        match schemes.map(|m| tj(&m)) {
            Some(Value::Array(a)) => a.iter().any(|x| x.as_str() == Some(scheme)),
            _ => true,
        }
    });
    env.add_test("urn", |s: String| {
        s.to_lowercase().starts_with("urn:") && s.len() > 4
    });
    env.add_test("vault_encrypted", |s: String| {
        crate::vault::is_vault(s.as_bytes())
    });
    env.add_test("vaulted_file", |p: String| {
        std::fs::read(&p)
            .map(|b| crate::vault::is_vault(&b))
            .unwrap_or(false)
    });
}

pub fn register(env: &mut Environment<'static>) {
    register_ip(env);
    register_builtin_rest(env);
    // ansible-core 2.22 secret masking: register_secret stores the value in the
    // process-wide secret registry and returns it unchanged (the display layer then
    // masks every occurrence as $REDACTED$); mask_secrets explicitly masks all
    // registered secrets found in the value.
    env.add_filter(
        "register_secret",
        |v: MValue, _kw: Kwargs| -> Result<MValue, Error> {
            let s = match tj(&v) {
                Value::String(s) => s,
                _ => return Err(err("Secret must be a string")),
            };
            if s.trim_matches([' ', '\t', '\r', '\n']).is_empty() {
                return Err(err("Secret must not be empty after trimming whitespace"));
            }
            crate::secrets::register_secret(&s);
            Ok(v)
        },
    );
    env.add_filter(
        "mask_secrets",
        |v: MValue, placeholder: Option<String>, _kw: Kwargs| -> Result<MValue, Error> {
            let s = match tj(&v) {
                Value::String(s) => s,
                _ => return Err(err("Secret must be a string")),
            };
            let ph = placeholder.unwrap_or_else(|| "$REDACTED$".into());
            Ok(fj(&Value::String(crate::secrets::mask_secrets(&s, &ph))))
        },
    );
    env.add_filter(
        "password_hash",
        |pw: String,
         kind: Option<String>,
         salt_pos: Option<String>,
         kw: Kwargs|
         -> Result<String, Error> {
            let salt: Option<String> = salt_pos.or_else(|| kw.get("salt").ok());
            let rounds: Option<u32> = kw.get("rounds").ok();
            let _ = kw.get::<Option<MValue>>("ident");
            let kind = kind.unwrap_or_else(|| "sha512".into());
            password_hash(&pw, &kind, salt.as_deref(), rounds)
        },
    );
    env.add_filter(
        "random",
        |v: MValue, a: Option<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let seed: Option<MValue> = kw.get("seed").ok();
            let start: Option<i64> = kw.get("start").ok();
            let step: Option<i64> = kw.get("step").ok();
            let mut rng = seed.as_ref().map(seeded);
            let mut next = |n: u64| -> u64 {
                match rng.as_mut() {
                    Some(r) => r.randbelow(n),
                    None => {
                        use rand::RngExt;
                        rand::rng().random_range(0..n.max(1))
                    }
                }
            };
            let j = tj(&v);
            match j {
                Value::Array(a2) if !a2.is_empty() => Ok(fj(&a2[next(a2.len() as u64) as usize])),
                Value::Array(_) => Ok(fj(&Value::Null)),
                Value::Number(n) => {
                    let end = n.as_i64().unwrap_or(0);
                    let start = start
                        .or_else(|| a.as_ref().and_then(|x| i64::try_from(x.clone()).ok()))
                        .unwrap_or(0);
                    let step = step.unwrap_or(1).max(1);
                    let width = ((end - start + step - 1) / step).max(0) as u64;
                    Ok(MValue::from(start + step * next(width) as i64))
                }
                other => Ok(fj(&other)),
            }
        },
    );
    // Jinja2 truncate(s, length=255, killwords=False, end='...', leeway=5), positional or keyword
    env.add_filter(
        "truncate",
        |s: String, rest: minijinja::value::Rest<MValue>, kw: Kwargs| -> Result<String, Error> {
            let pos = |i: usize| rest.get(i).cloned();
            let length = pos(0)
                .and_then(|v| usize::try_from(v).ok())
                .or_else(|| kw.get("length").ok())
                .unwrap_or(255);
            let killwords = pos(1)
                .map(|v| v.is_true())
                .or_else(|| kw.get("killwords").ok())
                .unwrap_or(false);
            let end: String = pos(2)
                .map(|v| v.to_string())
                .or_else(|| kw.get("end").ok())
                .unwrap_or_else(|| "...".into());
            let leeway = pos(3)
                .and_then(|v| usize::try_from(v).ok())
                .or_else(|| kw.get("leeway").ok())
                .unwrap_or(5);
            kw.assert_all_used()?;
            let chars: Vec<char> = s.chars().collect();
            if chars.len() <= length + leeway {
                return Ok(s);
            }
            let cut = length.saturating_sub(end.chars().count());
            let head: String = chars[..cut.min(chars.len())].iter().collect();
            if killwords {
                return Ok(head + &end);
            }
            let head = match head.rsplit_once(' ') {
                Some((h, _)) => h.to_string(),
                None => head,
            };
            Ok(head + &end)
        },
    );
    env.add_filter("shuffle", |v: MValue, kw: Kwargs| -> MValue {
        let seed: Option<MValue> = kw.get("seed").ok();
        let mut a = tj(&v).as_array().cloned().unwrap_or_default();
        match seed {
            Some(s) => seeded(&s).shuffle(&mut a),
            None => {
                use rand::seq::SliceRandom;
                a.shuffle(&mut rand::rng());
            }
        }
        fj(&Value::Array(a))
    });
    env.add_filter(
        "b64encode",
        |s: String, kw: Kwargs| -> Result<String, Error> {
            use base64::Engine;
            let enc: String = kw.get("encoding").unwrap_or_else(|_| "utf-8".into());
            let bytes: Vec<u8> = match enc.to_lowercase().replace('_', "-").as_str() {
                "utf-16-le" | "utf-16le" | "utf16" => {
                    s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
                }
                "utf-16-be" | "utf-16be" => {
                    s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect()
                }
                "latin-1" | "latin1" | "iso-8859-1" => s.chars().map(|c| c as u32 as u8).collect(),
                _ => s.into_bytes(),
            };
            Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
        },
    );
    env.add_filter(
        "to_datetime",
        |s: String, fmt: Option<String>| -> Result<String, Error> {
            let fmt = fmt.unwrap_or_else(|| "%Y-%m-%d %H:%M:%S".into());
            let (mut y, mut mo, mut d, mut h, mut mi, mut se) =
                (1900i64, 1i64, 1i64, 0i64, 0i64, 0i64);
            let mut it = s.chars().peekable();
            let mut f = fmt.chars();
            let num = |it: &mut std::iter::Peekable<std::str::Chars>, w: usize| -> Option<i64> {
                let mut t = String::new();
                while t.len() < w && it.peek().is_some_and(|c| c.is_ascii_digit()) {
                    t.push(it.next()?);
                }
                t.parse().ok()
            };
            while let Some(c) = f.next() {
                if c == '%' {
                    let k = f.next().unwrap_or('%');
                    let ok = match k {
                        'Y' => num(&mut it, 4).map(|v| y = v),
                        'y' => num(&mut it, 2).map(|v| y = 2000 + v),
                        'm' => num(&mut it, 2).map(|v| mo = v),
                        'd' => num(&mut it, 2).map(|v| d = v),
                        'H' => num(&mut it, 2).map(|v| h = v),
                        'M' => num(&mut it, 2).map(|v| mi = v),
                        'S' => num(&mut it, 2).map(|v| se = v),
                        _ => None,
                    };
                    if ok.is_none() {
                        return Err(err(format!(
                            "time data '{s}' does not match format '{fmt}'"
                        )));
                    }
                } else if it.next() != Some(c) {
                    return Err(err(format!(
                        "time data '{s}' does not match format '{fmt}'"
                    )));
                }
            }
            Ok(format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{se:02}"))
        },
    );
    env.add_filter("md5", |s: String| {
        use md5::{Digest as _, Md5};
        hex::encode(Md5::digest(s.as_bytes()))
    });
    env.add_filter("log", |x: f64, base: Option<f64>| -> Result<f64, Error> {
        if x <= 0.0 {
            return Err(err("log() can only take positive numbers"));
        }
        Ok(match base {
            Some(b) => x.ln() / b.ln(),
            None => x.ln(),
        })
    });
    env.add_filter("pow", |x: f64, y: f64| x.powf(y));
    env.add_filter("root", |x: f64, n: Option<f64>| {
        x.powf(1.0 / n.unwrap_or(2.0))
    });
    env.add_filter("flatten", |v: MValue, kw: Kwargs| -> MValue {
        let levels: Option<usize> = kw.get("levels").ok();
        let skip_nulls: bool = kw.get("skip_nulls").unwrap_or(true);
        fn go(a: &[Value], levels: Option<usize>, skip: bool) -> Vec<Value> {
            let mut out = vec![];
            for x in a {
                match x {
                    Value::Array(inner) if levels != Some(0) => {
                        out.extend(go(inner, levels.map(|l| l - 1), skip))
                    }
                    Value::Null if skip => {}
                    o => out.push(o.clone()),
                }
            }
            out
        }
        match tj(&v) {
            Value::Array(a) => fj(&Value::Array(go(&a, levels, skip_nulls))),
            o => fj(&o),
        }
    });
    env.add_filter(
        "ternary",
        |v: MValue, yes: MValue, no: MValue, none: Option<MValue>| -> MValue {
            if (v.is_none() || v.is_undefined())
                && let Some(n) = none
            {
                return n;
            }
            if v.is_true() { yes } else { no }
        },
    );
    env.add_filter("urlsplit", |u: String, part: Option<String>| -> MValue {
        let (rest, fragment) = u
            .split_once('#')
            .map(|(a, b)| (a, b.to_string()))
            .unwrap_or((&u, String::new()));
        let (rest, query) = rest
            .split_once('?')
            .map(|(a, b)| (a, b.to_string()))
            .unwrap_or((rest, String::new()));
        let (scheme, after) = match rest.split_once("://") {
            Some((s, r)) => (s.to_string(), Some(r)),
            None => match rest.split_once(':') {
                Some((s, r))
                    if s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
                        && !s.is_empty() =>
                {
                    (s.to_string(), Some(r))
                }
                _ => (String::new(), None),
            },
        };
        let (netloc, path) = match after {
            Some(r) if rest.contains("://") => match r.find('/') {
                Some(i) => (r[..i].to_string(), r[i..].to_string()),
                None => (r.to_string(), String::new()),
            },
            Some(r) => (String::new(), r.to_string()),
            None => (String::new(), rest.to_string()),
        };
        let (userinfo, hostport) = match netloc.rsplit_once('@') {
            Some((u, h)) => (Some(u.to_string()), h.to_string()),
            None => (None, netloc.clone()),
        };
        let (username, password) = match &userinfo {
            Some(u) => match u.split_once(':') {
                Some((a, b)) => (Value::String(a.into()), Value::String(b.into())),
                None => (Value::String(u.clone()), Value::Null),
            },
            None => (Value::Null, Value::Null),
        };
        let (host, port) = if let Some(h) = hostport.strip_prefix('[') {
            match h.split_once(']') {
                Some((a, r)) => (
                    a.to_string(),
                    r.strip_prefix(':').and_then(|p| p.parse::<i64>().ok()),
                ),
                None => (hostport.clone(), None),
            }
        } else {
            match hostport.rsplit_once(':') {
                Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() => {
                    (h.to_string(), p.parse::<i64>().ok())
                }
                _ => (hostport.clone(), None),
            }
        };
        let host_v = if host.is_empty() {
            Value::Null
        } else {
            Value::String(host.to_lowercase())
        };
        let all = serde_json::json!({
            "scheme": scheme, "netloc": netloc, "hostname": host_v, "port": port,
            "username": username, "password": password, "path": path, "query": query,
            "fragment": fragment
        });
        match part {
            Some(p) => fj(all.get(&p).unwrap_or(&Value::Null)),
            None => fj(&all),
        }
    });
    env.add_filter(
        "combine",
        |base: MValue, rest: minijinja::value::Rest<MValue>, kw: Kwargs| -> Result<MValue, Error> {
            let lm: String = kw.get("list_merge").unwrap_or_else(|_| "replace".into());
            // a non-default list_merge implies the recursive merge (as in Ansible)
            let recursive: bool = kw.get("recursive").unwrap_or(false) || lm != "replace";
            let mut acc = tj(&base);
            for r in rest.iter() {
                let rv = tj(r);
                if let Value::Array(items) = &rv {
                    for it in items {
                        acc = combine_vals(&acc, it, recursive, &lm);
                    }
                } else {
                    acc = combine_vals(&acc, &rv, recursive, &lm);
                }
            }
            Ok(fj(&acc))
        },
    );
    env.add_filter("permutations", |v: MValue, r: Option<usize>| -> MValue {
        let items = tj(&v).as_array().cloned().unwrap_or_default();
        fj(&Value::Array(combos(
            &items,
            r.unwrap_or(items.len()),
            true,
        )))
    });
    env.add_filter("combinations", |v: MValue, r: usize| -> MValue {
        let items = tj(&v).as_array().cloned().unwrap_or_default();
        fj(&Value::Array(combos(&items, r, false)))
    });
    env.add_filter(
        "product",
        |v: MValue, rest: minijinja::value::Rest<MValue>, kw: Kwargs| -> MValue {
            let repeat: usize = kw.get("repeat").unwrap_or(1);
            let mut lists: Vec<Vec<Value>> = vec![tj(&v).as_array().cloned().unwrap_or_default()];
            for r in rest.iter() {
                lists.push(tj(r).as_array().cloned().unwrap_or_default());
            }
            let base = lists.clone();
            for _ in 1..repeat {
                lists.extend(base.clone());
            }
            fj(&Value::Array(
                product_of(&lists).into_iter().map(Value::Array).collect(),
            ))
        },
    );
    env.add_filter(
        "groupby_as_dict",
        |v: MValue, attr: String| -> Result<MValue, Error> {
            let mut out = serde_json::Map::new();
            for it in tj(&v).as_array().cloned().unwrap_or_default() {
                let key = match it.get(&attr) {
                    Some(Value::String(s)) => s.clone(),
                    Some(o) => o.to_string(),
                    None => {
                        return Err(err(format!(
                            "groupby_as_dict: item has no attribute {attr}"
                        )));
                    }
                };
                if out.contains_key(&key) {
                    return Err(err(format!(
                        "Key {key} is not unique, cannot correctly turn into dict"
                    )));
                }
                out.insert(key, it);
            }
            Ok(fj(&Value::Object(out)))
        },
    );
    env.add_filter(
        "lists_mergeby",
        |a: MValue, b: MValue, index: String, kw: Kwargs| -> Result<MValue, Error> {
            let recursive: bool = kw.get("recursive").unwrap_or(false);
            let lm: String = kw.get("list_merge").unwrap_or_else(|_| "replace".into());
            let mut out: Vec<Value> = vec![];
            let mut seen: Vec<String> = vec![];
            for list in [tj(&a), tj(&b)] {
                for it in list.as_array().cloned().unwrap_or_default() {
                    let k = it.get(&index).map(|v| v.to_string()).ok_or_else(|| {
                        err(format!("lists_mergeby: element without index '{index}'"))
                    })?;
                    match seen.iter().position(|s| *s == k) {
                        Some(p) => out[p] = combine_vals(&out[p], &it, recursive, &lm),
                        None => {
                            seen.push(k);
                            out.push(it);
                        }
                    }
                }
            }
            out.sort_by_key(|x| x.get(&index).map(|v| v.to_string()).unwrap_or_default());
            Ok(fj(&Value::Array(out)))
        },
    );
    env.add_filter("version_sort", |v: MValue, kw: Kwargs| -> MValue {
        let rev: bool = kw.get("reverse").unwrap_or(false);
        let mut a: Vec<String> = tj(&v)
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|x| {
                x.as_str()
                    .map(String::from)
                    .unwrap_or_else(|| x.to_string())
            })
            .collect();
        a.sort_by(|x, y| version_cmp(x, y));
        if rev {
            a.reverse();
        }
        fj(&Value::Array(a.into_iter().map(Value::String).collect()))
    });
    env.add_filter(
        "from_csv",
        |s: String, kw: Kwargs| -> Result<MValue, Error> {
            let delim: String = kw.get("delimiter").unwrap_or_else(|_| ",".into());
            let d = delim.chars().next().unwrap_or(',');
            let fieldnames: Option<Vec<String>> = kw.get("fieldnames").ok();
            let mut lines = s.lines().filter(|l| !l.trim().is_empty());
            let split = |l: &str| -> Vec<String> {
                let mut out = vec![];
                let mut cur = String::new();
                let mut q = false;
                let mut chars = l.chars().peekable();
                while let Some(c) = chars.next() {
                    match c {
                        '"' if q && chars.peek() == Some(&'"') => {
                            cur.push('"');
                            chars.next();
                        }
                        '"' => q = !q,
                        c if c == d && !q => out.push(std::mem::take(&mut cur)),
                        c => cur.push(c),
                    }
                }
                out.push(cur);
                out
            };
            let header = match fieldnames {
                Some(f) => f,
                None => match lines.next() {
                    Some(h) => split(h),
                    None => return Ok(fj(&Value::Array(vec![]))),
                },
            };
            let rows: Vec<Value> = lines
                .map(|l| {
                    Value::Object(
                        header
                            .iter()
                            .cloned()
                            .zip(split(l).into_iter().map(Value::String))
                            .collect(),
                    )
                })
                .collect();
            Ok(fj(&Value::Array(rows)))
        },
    );
}

/// markupsafe `escape`: the escaping jinja2 applies to filter output strings.
fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&#39;")
        .replace('"', "&#34;")
}

/// markupsafe/jinja2 `urlize` parity: html-escape the text, wrap URL-ish tokens in anchors.
/// - `http(s)://...` and `www....` tokens get `rel="noopener"`; `www.` gains an `https://` href
/// - bare `user@domain` tokens become `mailto:` anchors (no rel)
/// - trailing punctuation (`. , ; : ! ?`) stays outside the link
fn py_urlize(s: &str) -> String {
    let re =
        regex::Regex::new(r#"(?:https?://|www\.)[^\s<>"']+|[^\s<>@"']+@[^\s<>@"']+\.[^\s<>@"']+"#)
            .unwrap();
    let mut out = String::new();
    for (i, part) in s.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        if part.is_empty() {
            continue;
        }
        let mut last = 0usize;
        for m in re.find_iter(part) {
            out.push_str(&html_escape(&part[last..m.start()]));
            let (url, trail) = split_url_trailing(m.as_str());
            let (href, text, rel): (String, String, &str) = if url.contains('@') {
                (format!("mailto:{}", url), url.to_string(), "")
            } else if let Some(rest) = url.strip_prefix("www.") {
                (
                    format!("https://www.{}", rest),
                    url.to_string(),
                    " rel=\"noopener\"",
                )
            } else {
                (url.to_string(), url.to_string(), " rel=\"noopener\"")
            };
            out.push_str(&format!(
                "<a href=\"{}\"{}>{}</a>",
                html_escape(&href),
                rel,
                html_escape(&text)
            ));
            out.push_str(&html_escape(trail));
            last = m.end();
        }
        out.push_str(&html_escape(&part[last..]));
    }
    out
}

/// split trailing `. , ; : ! ?` punctuation off a matched URL (markupsafe keeps it as text)
fn split_url_trailing(m: &str) -> (&str, &str) {
    let mut end = m.len();
    let b = m.as_bytes();
    while end > 0 && matches!(b[end - 1], b'.' | b',' | b';' | b':' | b'!' | b'?') {
        end -= 1;
    }
    (&m[..end], &m[end..])
}

/// python `repr()` of a string: single quotes unless that would need escaping.
fn py_str_repr(s: &str) -> String {
    let quote = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// python `pprint.pformat` for json-ish values: `[a, b]` / `{'k': v}` reprs, dict keys in
/// insertion order (python pprint does not sort). Single line; python's width-80 wrapping
/// of long containers is not replicated.
fn py_repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => {
            if *b {
                "True".into()
            } else {
                "False".into()
            }
        }
        Value::Number(n) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => format!("{:?}", n.as_f64()),
        },
        Value::String(s) => py_str_repr(s),
        Value::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Value::Object(m) => {
            format!(
                "{{{}}}",
                m.iter()
                    .map(|(k, v)| format!("{}: {}", py_str_repr(k), py_repr(v)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    }
}
