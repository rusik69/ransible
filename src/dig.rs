//! `community.general.dig` lookup: DNS queries with a small native stub resolver.
//!
//! Mirrors dnspython's common record types and the plugin's flat/dict result
//! shape without requiring Python or `dig` on the controller.
use serde_json::{Map, Value};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::Duration;

static NEXT_ID: AtomicU16 = AtomicU16::new(0x51f0);

#[derive(Clone, Debug)]
enum RData {
    A(String),
    Aaaa(String),
    Name(String),
    Mx(u16, String),
    Soa {
        mname: String,
        rname: String,
        serial: u32,
        refresh: u32,
        retry: u32,
        expire: u32,
        minimum: u32,
    },
    Txt(Vec<Vec<u8>>),
    Srv {
        priority: u16,
        weight: u16,
        port: u16,
        target: String,
    },
    Caa {
        flags: u8,
        tag: String,
        value: String,
    },
    Hinfo {
        cpu: String,
        os: String,
    },
    Rp {
        mbox: String,
        txt: String,
    },
    Naptr {
        order: u16,
        preference: u16,
        flags: String,
        service: String,
        regexp: String,
        replacement: String,
    },
    Ds {
        key_tag: u16,
        algorithm: u8,
        digest_type: u8,
        digest: String,
    },
    Dnskey {
        flags: u16,
        protocol: u8,
        algorithm: u8,
        key: String,
    },
    Sshfp {
        algorithm: u8,
        fp_type: u8,
        fingerprint: String,
    },
    Tlsa {
        usage: u8,
        selector: u8,
        mtype: u8,
        cert: String,
    },
    Nsec3param {
        algorithm: u8,
        flags: u8,
        iterations: u16,
        salt: String,
    },
    Svcb {
        priority: u16,
        target: String,
        params: Vec<(u16, Vec<u8>)>,
    },
    Uri {
        priority: u16,
        weight: u16,
        target: Vec<u8>,
    },
    Cert {
        cert_type: u16,
        key_tag: u16,
        algorithm: u8,
        cert: String,
    },
    Eui(String),
    Other(Vec<u8>),
}

#[derive(Clone, Debug)]
struct Record {
    owner: String,
    rtype: u16,
    class: u16,
    ttl: u32,
    rdata: RData,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DnsError {
    Nxdomain(Vec<String>),
    NoAnswer(String),
    Timeout,
    NoNameservers(String),
}

impl DnsError {
    fn message(&self) -> String {
        match self {
            DnsError::Nxdomain(names) if names.len() > 1 => {
                format!("None of DNS query names exist: {}", names.join(", "))
            }
            DnsError::Nxdomain(names) => format!(
                "The DNS query name does not exist: {}",
                names.first().cloned().unwrap_or_default()
            ),
            DnsError::NoAnswer(q) => {
                format!("The DNS response does not contain an answer to the question: {q}")
            }
            DnsError::Timeout => {
                "The resolution lifetime expired after 5.0 seconds: DNS operation timed out.".into()
            }
            DnsError::NoNameservers(m) => m.clone(),
        }
    }
}

#[derive(Default)]
struct Options {
    qtype: String,
    flat: bool,
    fail_on_error: bool,
    real_empty: bool,
    class: String,
    tcp: bool,
    port: u16,
    nameservers: Vec<IpAddr>,
}

fn qtype_num(s: &str) -> Option<u16> {
    Some(match s.to_ascii_uppercase().as_str() {
        "A" => 1,
        "NS" => 2,
        "CNAME" => 5,
        "SOA" => 6,
        "PTR" => 12,
        "HINFO" => 13,
        "MX" => 15,
        "TXT" => 16,
        "RP" => 17,
        "AAAA" => 28,
        "LOC" => 29,
        "CERT" => 37,
        "SRV" => 33,
        "NAPTR" => 35,
        "DNAME" => 39,
        "DS" => 43,
        "SSHFP" => 44,
        "RRSIG" => 46,
        "NSEC" => 47,
        "DNSKEY" => 48,
        "NSEC3PARAM" => 51,
        "TLSA" => 52,
        "SPF" => 99,
        "SVCB" => 64,
        "HTTPS" => 65,
        "EUI48" => 108,
        "EUI64" => 109,
        "URI" => 256,
        "CAA" => 257,
        "ALL" | "ANY" => 255,
        _ => return None,
    })
}

fn qtype_name(n: u16) -> String {
    match n {
        1 => "A".into(),
        2 => "NS".into(),
        5 => "CNAME".into(),
        6 => "SOA".into(),
        12 => "PTR".into(),
        13 => "HINFO".into(),
        15 => "MX".into(),
        16 => "TXT".into(),
        17 => "RP".into(),
        28 => "AAAA".into(),
        29 => "LOC".into(),
        37 => "CERT".into(),
        33 => "SRV".into(),
        35 => "NAPTR".into(),
        39 => "DNAME".into(),
        43 => "DS".into(),
        44 => "SSHFP".into(),
        46 => "RRSIG".into(),
        47 => "NSEC".into(),
        48 => "DNSKEY".into(),
        51 => "NSEC3PARAM".into(),
        52 => "TLSA".into(),
        64 => "SVCB".into(),
        65 => "HTTPS".into(),
        99 => "SPF".into(),
        108 => "EUI48".into(),
        109 => "EUI64".into(),
        256 => "URI".into(),
        257 => "CAA".into(),
        255 => "ANY".into(),
        other => format!("TYPE{other}"),
    }
}

fn class_num(s: &str) -> Option<u16> {
    Some(match s.to_ascii_uppercase().as_str() {
        "IN" => 1,
        "CH" | "CHAOS" => 3,
        "HS" | "HESIOD" => 4,
        "NONE" => 254,
        "ANY" => 255,
        _ => return None,
    })
}

fn class_name(n: u16) -> String {
    match n {
        1 => "IN".into(),
        3 => "CH".into(),
        4 => "HS".into(),
        254 => "NONE".into(),
        255 => "ANY".into(),
        other => format!("CLASS{other}"),
    }
}

fn loose_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_i64().unwrap_or(0) != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" | "y" | "t" => Some(true),
            "0" | "false" | "no" | "off" | "n" | "f" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn fqdn(name: &str) -> String {
    if name.ends_with('.') {
        name.to_string()
    } else {
        format!("{name}.")
    }
}

fn encode_name(out: &mut Vec<u8>, name: &str) -> Result<(), String> {
    let trimmed = name.trim_end_matches('.');
    if trimmed.is_empty() {
        out.push(0);
        return Ok(());
    }
    let mut total = 0usize;
    for label in trimmed.split('.') {
        let b = label.as_bytes();
        if b.is_empty() || b.len() > 63 {
            return Err(format!("invalid DNS name '{name}'"));
        }
        total += b.len() + 1;
        if total > 254 {
            return Err(format!("invalid DNS name '{name}'"));
        }
        out.push(b.len() as u8);
        out.extend_from_slice(b);
    }
    out.push(0);
    Ok(())
}

fn read_name(pkt: &[u8], pos: &mut usize) -> Result<String, String> {
    let mut labels: Vec<String> = vec![];
    let mut p = *pos;
    let mut jumped = false;
    let mut hops = 0;
    loop {
        if p >= pkt.len() {
            return Err("malformed DNS name".into());
        }
        let b = pkt[p];
        if b & 0xC0 == 0xC0 {
            if p + 1 >= pkt.len() {
                return Err("malformed DNS compression pointer".into());
            }
            let off = ((b as usize & 0x3f) << 8) | pkt[p + 1] as usize;
            if off >= pkt.len() {
                return Err("malformed DNS compression pointer".into());
            }
            if !jumped {
                *pos = p + 2;
                jumped = true;
            }
            p = off;
            hops += 1;
            if hops > 64 {
                return Err("DNS name compression loop".into());
            }
            continue;
        }
        if b & 0xC0 != 0 {
            return Err("invalid DNS label".into());
        }
        if b == 0 {
            if !jumped {
                *pos = p + 1;
            }
            break;
        }
        let len = b as usize;
        if p + 1 + len > pkt.len() {
            return Err("truncated DNS label".into());
        }
        labels.push(String::from_utf8_lossy(&pkt[p + 1..p + 1 + len]).into_owned());
        p += 1 + len;
        if labels.len() > 128 {
            return Err("DNS name too long".into());
        }
    }
    if labels.is_empty() {
        Ok(".".into())
    } else {
        Ok(format!("{}.", labels.join(".")))
    }
}

fn read_charstr(pkt: &[u8], p: &mut usize, end: usize) -> Result<String, String> {
    if *p >= end || *p >= pkt.len() {
        return Err("truncated DNS character-string".into());
    }
    let l = pkt[*p] as usize;
    *p += 1;
    if *p + l > end || *p + l > pkt.len() {
        return Err("truncated DNS character-string".into());
    }
    let s = String::from_utf8_lossy(&pkt[*p..*p + l]).into_owned();
    *p += l;
    Ok(s)
}

fn hex(bytes: &[u8]) -> String {
    const H: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(H[(b >> 4) as usize] as char);
        out.push(H[(b & 0x0f) as usize] as char);
    }
    out
}

fn b64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            T[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn parse_rdata(pkt: &[u8], start: usize, end: usize, rtype: u16) -> Result<RData, String> {
    let s = pkt
        .get(start..end)
        .ok_or_else(|| "DNS rdata out of bounds".to_string())?;
    let be_u16 = |o: usize| -> Result<u16, String> {
        s.get(o..o + 2)
            .map(|b| u16::from_be_bytes([b[0], b[1]]))
            .ok_or_else(|| "truncated DNS rdata".to_string())
    };
    let be_u32 = |o: usize| -> Result<u32, String> {
        s.get(o..o + 4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| "truncated DNS rdata".to_string())
    };
    let name_at = |rel: usize| -> Result<(String, usize), String> {
        let mut p = start + rel;
        let n = read_name(pkt, &mut p)?;
        Ok((n, p - start))
    };
    Ok(match rtype {
        1 if s.len() == 4 => RData::A(Ipv4Addr::new(s[0], s[1], s[2], s[3]).to_string()),
        28 if s.len() == 16 => {
            let mut a = [0u8; 16];
            a.copy_from_slice(s);
            RData::Aaaa(Ipv6Addr::from(a).to_string())
        }
        2 | 5 | 12 | 39 => RData::Name(name_at(0)?.0),
        15 => {
            let pref = be_u16(0)?;
            RData::Mx(pref, name_at(2)?.0)
        }
        6 => {
            let (mname, n) = name_at(0)?;
            let (rname, n2) = name_at(n)?;
            if s.len() < n2 + 20 {
                return Err("truncated SOA rdata".into());
            }
            RData::Soa {
                mname,
                rname,
                serial: be_u32(n2)?,
                refresh: be_u32(n2 + 4)?,
                retry: be_u32(n2 + 8)?,
                expire: be_u32(n2 + 12)?,
                minimum: be_u32(n2 + 16)?,
            }
        }
        16 | 99 => {
            let mut out = vec![];
            let mut i = 0usize;
            while i < s.len() {
                let l = s[i] as usize;
                i += 1;
                if i + l > s.len() {
                    return Err("truncated TXT rdata".into());
                }
                out.push(s[i..i + l].to_vec());
                i += l;
            }
            RData::Txt(out)
        }
        33 => {
            if s.len() < 7 {
                return Err("truncated SRV rdata".into());
            }
            RData::Srv {
                priority: be_u16(0)?,
                weight: be_u16(2)?,
                port: be_u16(4)?,
                target: name_at(6)?.0,
            }
        }
        257 => {
            if s.len() < 2 {
                return Err("truncated CAA rdata".into());
            }
            let flags = s[0];
            let tl = s[1] as usize;
            if 2 + tl > s.len() {
                return Err("truncated CAA tag".into());
            }
            RData::Caa {
                flags,
                tag: String::from_utf8_lossy(&s[2..2 + tl]).into_owned(),
                value: String::from_utf8_lossy(&s[2 + tl..]).into_owned(),
            }
        }
        13 => {
            let mut p = start;
            let cpu = read_charstr(pkt, &mut p, end)?;
            let os = read_charstr(pkt, &mut p, end)?;
            RData::Hinfo { cpu, os }
        }
        17 => {
            let (mbox, n) = name_at(0)?;
            let (txt, _) = name_at(n)?;
            RData::Rp { mbox, txt }
        }
        35 => {
            if s.len() < 4 {
                return Err("truncated NAPTR rdata".into());
            }
            let order = be_u16(0)?;
            let preference = be_u16(2)?;
            let mut p = start + 4;
            let flags = read_charstr(pkt, &mut p, end)?;
            let service = read_charstr(pkt, &mut p, end)?;
            let regexp = read_charstr(pkt, &mut p, end)?;
            let replacement = read_name(pkt, &mut p)?;
            RData::Naptr {
                order,
                preference,
                flags,
                service,
                regexp,
                replacement,
            }
        }
        43 => {
            if s.len() < 5 {
                return Err("truncated DS rdata".into());
            }
            RData::Ds {
                key_tag: be_u16(0)?,
                algorithm: s[2],
                digest_type: s[3],
                digest: hex(&s[4..]),
            }
        }
        48 => {
            if s.len() < 5 {
                return Err("truncated DNSKEY rdata".into());
            }
            RData::Dnskey {
                flags: be_u16(0)?,
                protocol: s[2],
                algorithm: s[3],
                key: b64(&s[4..]),
            }
        }
        44 => {
            if s.len() < 3 {
                return Err("truncated SSHFP rdata".into());
            }
            RData::Sshfp {
                algorithm: s[0],
                fp_type: s[1],
                fingerprint: hex(&s[2..]),
            }
        }
        52 => {
            if s.len() < 4 {
                return Err("truncated TLSA rdata".into());
            }
            RData::Tlsa {
                usage: s[0],
                selector: s[1],
                mtype: s[2],
                cert: hex(&s[3..]),
            }
        }
        51 => {
            if s.len() < 5 {
                return Err("truncated NSEC3PARAM rdata".into());
            }
            let sl = s[4] as usize;
            if 5 + sl > s.len() {
                return Err("truncated NSEC3PARAM salt".into());
            }
            RData::Nsec3param {
                algorithm: s[0],
                flags: s[1],
                iterations: be_u16(2)?,
                salt: hex(&s[5..5 + sl]),
            }
        }
        64 | 65 => {
            if s.len() < 3 {
                return Err("truncated SVCB rdata".into());
            }
            let priority = be_u16(0)?;
            let (target, mut pos) = name_at(2)?;
            let mut params = Vec::new();
            while pos < s.len() {
                if pos + 4 > s.len() {
                    return Err("truncated SVCB parameter".into());
                }
                let key = u16::from_be_bytes([s[pos], s[pos + 1]]);
                let l = u16::from_be_bytes([s[pos + 2], s[pos + 3]]) as usize;
                pos += 4;
                if pos + l > s.len() {
                    return Err("truncated SVCB parameter value".into());
                }
                params.push((key, s[pos..pos + l].to_vec()));
                pos += l;
            }
            RData::Svcb {
                priority,
                target,
                params,
            }
        }
        256 => {
            if s.len() < 4 {
                return Err("truncated URI rdata".into());
            }
            RData::Uri {
                priority: be_u16(0)?,
                weight: be_u16(2)?,
                target: s[4..].to_vec(),
            }
        }
        37 => {
            if s.len() < 5 {
                return Err("truncated CERT rdata".into());
            }
            RData::Cert {
                cert_type: be_u16(0)?,
                key_tag: be_u16(2)?,
                algorithm: s[4],
                cert: b64(&s[5..]),
            }
        }
        108 if s.len() == 6 => RData::Eui(
            s.iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join("-"),
        ),
        109 if s.len() == 8 => RData::Eui(
            s.iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join("-"),
        ),
        _ => RData::Other(s.to_vec()),
    })
}

fn parse_answers(
    pkt: &[u8],
    ancount: usize,
    qend: usize,
    id: u16,
) -> Result<(Vec<Record>, u16), String> {
    if pkt.len() < 12 {
        return Err("truncated DNS header".into());
    }
    let rid = u16::from_be_bytes([pkt[0], pkt[1]]);
    if rid != id {
        return Err("DNS response id mismatch".into());
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    let rcode = flags & 0x000f;
    let mut off = qend;
    let mut answers = vec![];
    for _ in 0..ancount {
        let owner = read_name(pkt, &mut off)?;
        if off + 10 > pkt.len() {
            return Err("truncated DNS answer".into());
        }
        let rtype = u16::from_be_bytes([pkt[off], pkt[off + 1]]);
        let class = u16::from_be_bytes([pkt[off + 2], pkt[off + 3]]);
        let ttl = u32::from_be_bytes([pkt[off + 4], pkt[off + 5], pkt[off + 6], pkt[off + 7]]);
        let rdlen = u16::from_be_bytes([pkt[off + 8], pkt[off + 9]]) as usize;
        off += 10;
        if off + rdlen > pkt.len() {
            return Err("truncated DNS rdata".into());
        }
        let rdata = parse_rdata(pkt, off, off + rdlen, rtype)?;
        off += rdlen;
        answers.push(Record {
            owner,
            rtype,
            class,
            ttl,
            rdata,
        });
    }
    Ok((answers, rcode))
}

fn build_query(id: u16, name: &str, qtype: u16, qclass: u16) -> Result<Vec<u8>, String> {
    let mut p = Vec::with_capacity(64);
    p.extend_from_slice(&id.to_be_bytes());
    p.extend_from_slice(&0x0100u16.to_be_bytes()); // RD
    p.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    p.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT
    p.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT
    p.extend_from_slice(&1u16.to_be_bytes()); // ARCOUNT (EDNS OPT)
    encode_name(&mut p, name)?;
    p.extend_from_slice(&qtype.to_be_bytes());
    p.extend_from_slice(&qclass.to_be_bytes());
    // EDNS0 OPT: root owner, type 41, UDP payload 4096, DO flag, no data.
    p.push(0);
    p.extend_from_slice(&41u16.to_be_bytes());
    p.extend_from_slice(&4096u16.to_be_bytes());
    p.extend_from_slice(&0x0000_8000u32.to_be_bytes());
    p.extend_from_slice(&0u16.to_be_bytes());
    Ok(p)
}

fn skip_questions(pkt: &[u8], qdcount: usize) -> Result<(usize, u16, u16), String> {
    if pkt.len() < 12 {
        return Err("truncated DNS header".into());
    }
    let mut off = 12usize;
    let mut last = (0u16, 0u16);
    for _ in 0..qdcount {
        let _ = read_name(pkt, &mut off)?;
        if off + 4 > pkt.len() {
            return Err("truncated DNS question".into());
        }
        last = (
            u16::from_be_bytes([pkt[off], pkt[off + 1]]),
            u16::from_be_bytes([pkt[off + 2], pkt[off + 3]]),
        );
        off += 4;
    }
    Ok((off, last.0, last.1))
}

struct RawResponse {
    answers: Vec<Record>,
    rcode: u16,
}

fn query_tcp(server: SocketAddr, req: &[u8], id: u16) -> Result<RawResponse, DnsError> {
    let mut stream = TcpStream::connect_timeout(&server, Duration::from_secs(5))
        .map_err(|e| DnsError::NoNameservers(e.to_string()))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    use std::io::{Read, Write};
    let len =
        u16::try_from(req.len()).map_err(|_| DnsError::NoNameservers("query too long".into()))?;
    stream
        .write_all(&len.to_be_bytes())
        .and_then(|_| stream.write_all(req))
        .map_err(|e| DnsError::NoNameservers(e.to_string()))?;
    let mut hdr = [0u8; 2];
    stream
        .read_exact(&mut hdr)
        .map_err(|e| DnsError::NoNameservers(e.to_string()))?;
    let rlen = u16::from_be_bytes(hdr) as usize;
    let mut pkt = vec![0u8; rlen];
    stream
        .read_exact(&mut pkt)
        .map_err(|e| DnsError::NoNameservers(e.to_string()))?;
    decode_packet(&pkt, id).map_err(DnsError::NoNameservers)
}

fn decode_packet(pkt: &[u8], id: u16) -> Result<RawResponse, String> {
    if pkt.len() < 12 {
        return Err("truncated DNS response".into());
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    if flags & 0x0200 != 0 {
        return Err("truncated DNS response".into());
    }
    let qd = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let an = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    let (qend, _qt, _qc) = skip_questions(pkt, qd)?;
    let (answers, rcode) = parse_answers(pkt, an, qend, id)?;
    Ok(RawResponse { answers, rcode })
}

fn query_server(
    server: SocketAddr,
    name: &str,
    qtype: u16,
    qclass: u16,
    tcp: bool,
) -> Result<RawResponse, DnsError> {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed) ^ (std::process::id() as u16);
    let req = build_query(id, name, qtype, qclass).map_err(DnsError::NoNameservers)?;
    if tcp {
        return query_tcp(server, &req, id);
    }
    let bind: SocketAddr = if server.is_ipv4() {
        "0.0.0.0:0".parse().unwrap()
    } else {
        "[::]:0".parse().unwrap()
    };
    let sock = UdpSocket::bind(bind).map_err(|e| DnsError::NoNameservers(e.to_string()))?;
    let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = sock.set_write_timeout(Some(Duration::from_secs(2)));
    sock.connect(server)
        .map_err(|e| DnsError::NoNameservers(e.to_string()))?;
    let mut buf = vec![0u8; 65535];
    for _ in 0..2 {
        sock.send(&req)
            .map_err(|e| DnsError::NoNameservers(e.to_string()))?;
        match sock.recv(&mut buf) {
            Ok(n) => {
                let pkt = &buf[..n];
                if pkt.len() >= 4 && pkt[0..2] == id.to_be_bytes() {
                    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
                    if flags & 0x0200 != 0 {
                        return query_tcp(server, &req, id);
                    }
                    return decode_packet(pkt, id).map_err(DnsError::NoNameservers);
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(e) => return Err(DnsError::NoNameservers(e.to_string())),
        }
    }
    Err(DnsError::Timeout)
}

#[derive(Default)]
struct ResolverConf {
    nameservers: Vec<IpAddr>,
    search: Vec<String>,
    ndots: usize,
}

fn resolver_conf() -> ResolverConf {
    let mut conf = ResolverConf {
        ndots: 1,
        ..Default::default()
    };
    if let Ok(text) = std::fs::read_to_string("/etc/resolv.conf") {
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let mut it = line.split_whitespace();
            match it.next() {
                Some("nameserver") => {
                    if let Some(ip) = it.next().and_then(|s| s.parse().ok()) {
                        conf.nameservers.push(ip);
                    }
                }
                Some("search") => {
                    conf.search = it
                        .map(|d| d.trim_end_matches('.').to_string())
                        .filter(|d| !d.is_empty())
                        .collect();
                }
                Some("domain") => {
                    if let Some(d) = it.next() {
                        conf.search = vec![d.trim_end_matches('.').to_string()];
                    }
                }
                Some("options") => {
                    for o in it {
                        if let Some(n) = o.strip_prefix("ndots:")
                            && let Ok(v) = n.parse()
                        {
                            conf.ndots = v;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if conf.nameservers.is_empty() {
        conf.nameservers.push(IpAddr::V4(Ipv4Addr::LOCALHOST));
    }
    conf
}

fn query_names(domain: &str, conf: &ResolverConf) -> Vec<String> {
    if domain.ends_with('.') {
        return vec![domain.to_string()];
    }
    let abs = fqdn(domain);
    if conf.search.is_empty() {
        return vec![abs];
    }
    let mut names: Vec<String> = conf
        .search
        .iter()
        .map(|s| format!("{domain}.{s}."))
        .collect();
    if domain.matches('.').count() + 1 > conf.ndots {
        names.insert(0, abs);
    } else {
        names.push(abs);
    }
    names
}

fn reverse_name(ip: &IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            format!("{}.{}.{}.{}.in-addr.arpa.", o[3], o[2], o[1], o[0])
        }
        IpAddr::V6(v6) => {
            let mut nibbles = String::new();
            for b in v6.octets().iter().rev() {
                nibbles.push_str(&format!("{:x}.{:x}.", b & 0x0f, b >> 4));
            }
            format!("{nibbles}ip6.arpa.")
        }
    }
}

fn quote_txt(bytes: &[u8]) -> String {
    let mut out = String::from("\"");
    for &b in bytes {
        match b {
            b'"' | b'\\' => {
                out.push('\\');
                out.push(b as char);
            }
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{b:03}")),
        }
    }
    out.push('"');
    out
}

fn svcb_key_name(k: u16) -> String {
    match k {
        0 => "mandatory".into(),
        1 => "alpn".into(),
        2 => "no-default-alpn".into(),
        3 => "port".into(),
        4 => "ipv4hint".into(),
        5 => "ech".into(),
        6 => "ipv6hint".into(),
        7 => "dohpath".into(),
        8 => "ohttp".into(),
        10 => "docpath".into(),
        other => format!("key{other}"),
    }
}

fn svcb_escape_bytes(bytes: &[u8]) -> String {
    let mut out = String::new();
    for &b in bytes {
        match b {
            b',' | b'\\' | b'"' => {
                out.push('\\');
                out.push(b as char);
            }
            0x20..=0x7e => out.push(b as char),
            _ => out.push_str(&format!("\\{b:03}")),
        }
    }
    out
}

fn svcb_param_text(key: u16, val: &[u8]) -> String {
    let name = svcb_key_name(key);
    match key {
        0 => {
            let keys: Vec<String> = val
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| svcb_key_name(u16::from_be_bytes(*c)))
                .collect();
            format!("{name}=\"{}\"", keys.join(","))
        }
        1 => {
            let mut ids = Vec::new();
            let mut i = 0usize;
            while i < val.len() {
                let l = val[i] as usize;
                i += 1;
                if i + l > val.len() {
                    break;
                }
                ids.push(svcb_escape_bytes(&val[i..i + l]));
                i += l;
            }
            format!("{name}=\"{}\"", ids.join(","))
        }
        2 => name,
        3 => {
            if val.len() >= 2 {
                format!("{name}={}", u16::from_be_bytes([val[0], val[1]]))
            } else {
                name
            }
        }
        4 => {
            let ips: Vec<String> = val
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| Ipv4Addr::from(*c).to_string())
                .collect();
            format!("{name}=\"{}\"", ips.join(","))
        }
        5 => format!("{name}=\"{}\"", svcb_escape_bytes(b64(val).as_bytes())),
        6 => {
            let ips: Vec<String> = val
                .as_chunks::<16>()
                .0
                .iter()
                .map(|c| Ipv6Addr::from(*c).to_string())
                .collect();
            format!("{name}=\"{}\"", ips.join(","))
        }
        7 | 10 => format!("{name}=\"{}\"", svcb_escape_bytes(val)),
        _ => {
            if val.is_empty() {
                name
            } else {
                format!("{name}=\"{}\"", svcb_escape_bytes(val))
            }
        }
    }
}

fn rdata_text(rd: &RData) -> String {
    match rd {
        RData::A(s) | RData::Aaaa(s) | RData::Name(s) => s.clone(),
        RData::Mx(pref, exchange) => format!("{pref} {exchange}"),
        RData::Soa {
            mname,
            rname,
            serial,
            refresh,
            retry,
            expire,
            minimum,
        } => format!("{mname} {rname} {serial} {refresh} {retry} {expire} {minimum}"),
        RData::Txt(parts) => parts
            .iter()
            .map(|p| quote_txt(p))
            .collect::<Vec<_>>()
            .join(" "),
        RData::Srv {
            priority,
            weight,
            port,
            target,
        } => format!("{priority} {weight} {port} {target}"),
        RData::Caa { flags, tag, value } => {
            format!("{flags} {tag} {}", quote_txt(value.as_bytes()))
        }
        RData::Hinfo { cpu, os } => {
            format!("{} {}", quote_txt(cpu.as_bytes()), quote_txt(os.as_bytes()))
        }
        RData::Rp { mbox, txt } => format!("{mbox} {txt}"),
        RData::Naptr {
            order,
            preference,
            flags,
            service,
            regexp,
            replacement,
        } => format!(
            "{order} {preference} {} {} {} {replacement}",
            quote_txt(flags.as_bytes()),
            quote_txt(service.as_bytes()),
            quote_txt(regexp.as_bytes())
        ),
        RData::Ds {
            key_tag,
            algorithm,
            digest_type,
            digest,
        } => format!("{key_tag} {algorithm} {digest_type} {digest}"),
        RData::Dnskey {
            flags,
            protocol,
            algorithm,
            key,
        } => format!("{flags} {protocol} {algorithm} {key}"),
        RData::Sshfp {
            algorithm,
            fp_type,
            fingerprint,
        } => format!("{algorithm} {fp_type} {fingerprint}"),
        RData::Tlsa {
            usage,
            selector,
            mtype,
            cert,
        } => format!("{usage} {selector} {mtype} {cert}"),
        RData::Nsec3param {
            algorithm,
            flags,
            iterations,
            salt,
        } => format!("{algorithm} {flags} {iterations} {salt}"),
        RData::Svcb {
            priority,
            target,
            params,
        } => {
            let mut p = params.clone();
            p.sort_by_key(|(k, _)| *k);
            let ps: Vec<String> = p.iter().map(|(k, v)| svcb_param_text(*k, v)).collect();
            if ps.is_empty() {
                format!("{priority} {target}")
            } else {
                format!("{priority} {target} {}", ps.join(" "))
            }
        }
        RData::Uri {
            priority,
            weight,
            target,
        } => format!(
            "{priority} {weight} \"{}\"",
            String::from_utf8_lossy(target)
                .chars()
                .flat_map(|c| {
                    if c == '\\' || c == '"' {
                        vec!['\\', c]
                    } else {
                        vec![c]
                    }
                })
                .collect::<String>()
        ),
        RData::Cert {
            cert_type,
            key_tag,
            algorithm,
            cert,
        } => {
            let ct = match cert_type {
                1 => "PKIX",
                2 => "SPKI",
                3 => "PGP",
                4 => "IPKIX",
                5 => "ISPKI",
                6 => "IPGP",
                7 => "ACPKIX",
                8 => "IACPKIX",
                253 => "URI",
                254 => "OID",
                _ => return format!("{cert_type} {key_tag} {algorithm} {cert}"),
            };
            let alg = match algorithm {
                1 => "RSAMD5",
                2 => "DH",
                3 => "DSA",
                5 => "RSASHA1",
                7 => "RSASHA1-NSEC3-SHA1",
                8 => "RSASHA256",
                10 => "RSASHA512",
                12 => "ECC-GOST",
                13 => "ECDSAP256SHA256",
                14 => "ECDSAP384SHA384",
                15 => "ED25519",
                16 => "ED448",
                _ => return format!("{ct} {key_tag} {algorithm} {cert}"),
            };
            format!("{ct} {key_tag} {alg} {cert}")
        }
        RData::Eui(s) => s.clone(),
        RData::Other(bytes) => hex(bytes),
    }
}

fn record_dict(rec: &Record, owner: &str, ttl: u32, class: u16) -> Value {
    let mut m = Map::new();
    match &rec.rdata {
        RData::A(s) => {
            m.insert("address".into(), Value::String(s.clone()));
        }
        RData::Aaaa(s) => {
            m.insert("address".into(), Value::String(s.clone()));
        }
        RData::Name(s) => {
            m.insert("target".into(), Value::String(s.clone()));
        }
        RData::Mx(pref, exchange) => {
            m.insert("preference".into(), Value::from(*pref));
            m.insert("exchange".into(), Value::String(exchange.clone()));
        }
        RData::Soa {
            mname,
            rname,
            serial,
            refresh,
            retry,
            expire,
            minimum,
        } => {
            m.insert("mname".into(), Value::String(mname.clone()));
            m.insert("rname".into(), Value::String(rname.clone()));
            m.insert("serial".into(), Value::from(*serial));
            m.insert("refresh".into(), Value::from(*refresh));
            m.insert("retry".into(), Value::from(*retry));
            m.insert("expire".into(), Value::from(*expire));
            m.insert("minimum".into(), Value::from(*minimum));
        }
        RData::Txt(parts) => {
            let arr = parts
                .iter()
                .map(|p| Value::String(String::from_utf8_lossy(p).into_owned()))
                .collect();
            m.insert("strings".into(), Value::Array(arr));
        }
        RData::Srv {
            priority,
            weight,
            port,
            target,
        } => {
            m.insert("priority".into(), Value::from(*priority));
            m.insert("weight".into(), Value::from(*weight));
            m.insert("port".into(), Value::from(*port));
            m.insert("target".into(), Value::String(target.clone()));
        }
        RData::Caa { flags, tag, value } => {
            m.insert("flags".into(), Value::from(*flags));
            m.insert("tag".into(), Value::String(tag.clone()));
            m.insert("value".into(), Value::String(value.clone()));
        }
        RData::Hinfo { cpu, os } => {
            m.insert("cpu".into(), Value::String(cpu.clone()));
            m.insert("os".into(), Value::String(os.clone()));
        }
        RData::Rp { mbox, txt } => {
            m.insert("mbox".into(), Value::String(mbox.clone()));
            m.insert("txt".into(), Value::String(txt.clone()));
        }
        RData::Naptr {
            order,
            preference,
            flags,
            service,
            regexp,
            replacement,
        } => {
            m.insert("order".into(), Value::from(*order));
            m.insert("preference".into(), Value::from(*preference));
            m.insert("flags".into(), Value::String(flags.clone()));
            m.insert("service".into(), Value::String(service.clone()));
            m.insert("regexp".into(), Value::String(regexp.clone()));
            m.insert("replacement".into(), Value::String(replacement.clone()));
        }
        RData::Ds {
            key_tag,
            algorithm,
            digest_type,
            digest,
        } => {
            m.insert("algorithm".into(), Value::from(*algorithm));
            m.insert("digest_type".into(), Value::from(*digest_type));
            m.insert("key_tag".into(), Value::from(*key_tag));
            m.insert("digest".into(), Value::String(digest.clone()));
        }
        RData::Dnskey {
            flags,
            protocol,
            algorithm,
            key,
        } => {
            m.insert("flags".into(), Value::from(*flags));
            m.insert("algorithm".into(), Value::from(*algorithm));
            m.insert("protocol".into(), Value::from(*protocol));
            m.insert("key".into(), Value::String(key.clone()));
        }
        RData::Sshfp {
            algorithm,
            fp_type,
            fingerprint,
        } => {
            m.insert("algorithm".into(), Value::from(*algorithm));
            m.insert("fp_type".into(), Value::from(*fp_type));
            m.insert("fingerprint".into(), Value::String(fingerprint.clone()));
        }
        RData::Tlsa {
            usage,
            selector,
            mtype,
            cert,
        } => {
            m.insert("usage".into(), Value::from(*usage));
            m.insert("selector".into(), Value::from(*selector));
            m.insert("mtype".into(), Value::from(*mtype));
            m.insert("cert".into(), Value::String(cert.clone()));
        }
        RData::Nsec3param {
            algorithm,
            flags,
            iterations,
            salt,
        } => {
            m.insert("algorithm".into(), Value::from(*algorithm));
            m.insert("flags".into(), Value::from(*flags));
            m.insert("iterations".into(), Value::from(*iterations));
            m.insert("salt".into(), Value::String(salt.clone()));
        }
        RData::Svcb { .. }
        | RData::Uri { .. }
        | RData::Cert { .. }
        | RData::Eui(_)
        | RData::Other(_) => {}
    }
    m.insert("owner".into(), Value::String(owner.to_string()));
    m.insert("type".into(), Value::String(qtype_name(rec.rtype)));
    m.insert("ttl".into(), Value::from(ttl));
    m.insert("class".into(), Value::String(class_name(class)));
    Value::Object(m)
}

fn resolve_one(
    servers: &[SocketAddr],
    name: &str,
    qtype: u16,
    qclass: u16,
    opts: &Options,
) -> Result<RawResponse, DnsError> {
    let mut last: Option<DnsError> = None;
    for &server in servers {
        match query_server(server, name, qtype, qclass, opts.tcp) {
            Ok(resp) => {
                if resp.rcode == 2 {
                    last = Some(DnsError::NoNameservers(format!(
                        "Server {server} UDP port {} answered SERVFAIL",
                        opts.port
                    )));
                    continue;
                }
                if resp.rcode == 5 {
                    last = Some(DnsError::NoNameservers(format!(
                        "Server {server} UDP port {} answered REFUSED",
                        opts.port
                    )));
                    continue;
                }
                return Ok(resp);
            }
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or(DnsError::Timeout))
}

fn lookup_opts(args: &[Value], kw: &Map<String, Value>) -> Result<Vec<Value>, String> {
    for k in kw.keys() {
        if !matches!(
            k.as_str(),
            "qtype"
                | "flat"
                | "retry_servfail"
                | "fail_on_error"
                | "real_empty"
                | "class"
                | "tcp"
                | "port"
        ) {
            if k == "_terms" {
                return Err(
                    "The '_terms' keyword argument is not supported, you must provide terms as positional arguments: use lookup('community.general.dig', arg1, arg2) instead of lookup('community.general.dig', _terms=[arg1, arg2])".into()
                );
            }
            return Err(format!(
                "Unsupported parameters for (community.general.dig) module: {k}"
            ));
        }
    }
    let mut opts = Options {
        qtype: "A".into(),
        flat: true,
        class: "IN".into(),
        port: 53,
        ..Default::default()
    };
    if let Some(v) = kw.get("qtype") {
        opts.qtype = vstr(v).to_ascii_uppercase();
    }
    if let Some(v) = kw.get("flat") {
        opts.flat = match v {
            Value::Number(n) => n.as_i64().unwrap_or(1) != 0,
            Value::Bool(b) => *b,
            Value::String(s) => s.parse::<i64>().map(|n| n != 0).unwrap_or(true),
            _ => true,
        };
    }
    let bool_kw = |k: &str, d: bool| -> bool { kw.get(k).and_then(loose_bool).unwrap_or(d) };
    opts.fail_on_error = bool_kw("fail_on_error", false);
    opts.real_empty = bool_kw("real_empty", false);
    opts.tcp = bool_kw("tcp", false);
    if let Some(v) = kw.get("class") {
        opts.class = vstr(v).to_ascii_uppercase();
    }
    if let Some(v) = kw.get("port") {
        opts.port = v
            .as_u64()
            .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            .unwrap_or(53) as u16;
    }
    if class_num(&opts.class).is_none() {
        return Err(format!(
            "dns lookup illegal CLASS: Unknown mnemonic '{}'",
            opts.class
        ));
    }

    let mut domains: Vec<String> = vec![];
    for a in args {
        let t = vstr(a);
        if let Some(rest) = t.strip_prefix('@') {
            for ns in rest.split(',') {
                let ns = ns.trim();
                if ns.is_empty() {
                    continue;
                }
                if let Ok(ip) = ns.parse::<IpAddr>() {
                    opts.nameservers.push(ip);
                } else {
                    match (ns, opts.port).to_socket_addrs() {
                        Ok(mut it) => match it.next() {
                            Some(sa) => opts.nameservers.push(sa.ip()),
                            None => return Err(format!("dns lookup NS: cannot resolve {ns}")),
                        },
                        Err(e) => return Err(format!("dns lookup NS: {e}")),
                    }
                }
            }
            continue;
        }
        if let Some((opt, arg)) = t.split_once('=') {
            match opt {
                "qtype" => opts.qtype = arg.to_ascii_uppercase(),
                "flat" => {
                    opts.flat = arg.parse::<i64>().map(|n| n != 0).unwrap_or(true);
                }
                "class" => {
                    opts.class = arg.to_ascii_uppercase();
                    if class_num(&opts.class).is_none() {
                        return Err(format!(
                            "dns lookup illegal CLASS: Unknown mnemonic '{}'",
                            opts.class
                        ));
                    }
                }
                "retry_servfail" | "fail_on_error" | "real_empty" | "tcp" => {
                    let b = loose_bool(&Value::String(arg.to_string())).unwrap_or(false);
                    match opt {
                        "fail_on_error" => opts.fail_on_error = b,
                        "real_empty" => opts.real_empty = b,
                        "tcp" => opts.tcp = b,
                        _ => {}
                    }
                }
                _ => {}
            }
            continue;
        }
        if let Some((domain, qt)) = t.split_once('/') {
            opts.qtype = qt.to_ascii_uppercase();
            domains.push(domain.to_string());
        } else {
            domains.push(t);
        }
    }

    if opts.qtype.eq_ignore_ascii_case("PTR") {
        let mut rev = vec![];
        for d in domains {
            if let Ok(ip) = d.parse::<IpAddr>() {
                rev.push(reverse_name(&ip));
            }
        }
        domains = rev;
    }
    if domains.len() > 1 {
        opts.real_empty = true;
    }

    let Some(qtype) = qtype_num(&opts.qtype) else {
        return Err(format!(
            "dns.resolver unhandled exception Unknown Rdatatype '{}'",
            opts.qtype
        ));
    };
    let qclass = class_num(&opts.class).unwrap();
    let conf = resolver_conf();
    let ns_ips = if opts.nameservers.is_empty() {
        conf.nameservers.clone()
    } else {
        opts.nameservers.clone()
    };
    let servers: Vec<SocketAddr> = ns_ips
        .iter()
        .map(|ip| SocketAddr::new(*ip, opts.port))
        .collect();

    let mut out: Vec<Value> = vec![];
    for domain in domains {
        let candidates = if opts.qtype.eq_ignore_ascii_case("PTR") {
            vec![domain.clone()]
        } else {
            query_names(&domain, &conf)
        };
        let mut selected = None;
        let mut nx_names: Vec<String> = vec![];
        let mut had_noanswer: Option<String> = None;
        for name in &candidates {
            let question = format!("{name} {} {}", class_name(qclass), qtype_name(qtype));
            match resolve_one(&servers, name, qtype, qclass, &opts) {
                Ok(resp) if resp.rcode == 3 => nx_names.push(name.clone()),
                Ok(resp) => {
                    selected = Some((name.clone(), question, resp));
                    break;
                }
                Err(DnsError::Nxdomain(mut ns)) => nx_names.append(&mut ns),
                Err(DnsError::NoAnswer(_))
                | Err(DnsError::Timeout)
                | Err(DnsError::NoNameservers(_)) => {
                    had_noanswer = Some(question);
                }
            }
        }
        let Some((name, question, resp)) = selected else {
            let e = if !nx_names.is_empty() {
                DnsError::Nxdomain(nx_names)
            } else if let Some(q) = had_noanswer {
                DnsError::NoAnswer(q)
            } else {
                DnsError::Timeout
            };
            if opts.fail_on_error {
                return Err(format!("Lookup failed: {}", e.message()));
            }
            if matches!(e, DnsError::Nxdomain(_)) {
                if !opts.real_empty {
                    out.push(Value::String("NXDOMAIN".into()));
                }
            } else if !opts.real_empty {
                out.push(Value::String(String::new()));
            }
            continue;
        };
        // dnspython's Answer follows a CNAME chain and exposes the final owner.
        let mut canonical = name.clone();
        if qtype != 5 && qtype != 255 {
            for _ in 0..16 {
                let next = resp.answers.iter().find_map(|r| {
                    if r.rtype == 5
                        && r.owner.eq_ignore_ascii_case(&canonical)
                        && let RData::Name(t) = &r.rdata
                    {
                        Some(t.clone())
                    } else {
                        None
                    }
                });
                match next {
                    Some(n) => canonical = n,
                    None => break,
                }
            }
        }
        let matched: Vec<&Record> = resp
            .answers
            .iter()
            .filter(|r| {
                r.owner.eq_ignore_ascii_case(&canonical) && (qtype == 255 || r.rtype == qtype)
            })
            .collect();
        if matched.is_empty() {
            let e = DnsError::NoAnswer(question);
            if opts.fail_on_error {
                return Err(format!("Lookup failed: {}", e.message()));
            }
            if !opts.real_empty {
                out.push(Value::String(String::new()));
            }
            continue;
        }
        let ttl = matched[0].ttl;
        for rec in matched {
            if opts.flat {
                let mut text = rdata_text(&rec.rdata);
                if qtype == 16 && text.starts_with('"') && text.ends_with('"') {
                    text = text[1..text.len() - 1].to_string();
                }
                out.push(Value::String(text));
            } else {
                out.push(record_dict(rec, &canonical, ttl, rec.class));
            }
        }
    }
    Ok(out)
}

pub fn lookup(args: &[Value], kw: &Map<String, Value>) -> Result<Vec<Value>, String> {
    lookup_opts(args, kw)
}

fn vstr(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        o => o.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::net::{TcpListener, UdpSocket};

    fn synthetic_response(req: &[u8], ip: [u8; 4]) -> Vec<u8> {
        let mut p = 12usize;
        let _ = read_name(req, &mut p).unwrap();
        let qend = p + 4;
        let mut resp = vec![req[0], req[1]];
        resp.extend_from_slice(&0x8180u16.to_be_bytes());
        resp.extend_from_slice(&1u16.to_be_bytes());
        resp.extend_from_slice(&1u16.to_be_bytes());
        resp.extend_from_slice(&0u16.to_be_bytes());
        resp.extend_from_slice(&0u16.to_be_bytes());
        resp.extend_from_slice(&req[12..qend]);
        resp.extend_from_slice(&[0xC0, 0x0C]); // owner: pointer to question
        resp.extend_from_slice(&1u16.to_be_bytes());
        resp.extend_from_slice(&1u16.to_be_bytes());
        resp.extend_from_slice(&300u32.to_be_bytes());
        resp.extend_from_slice(&4u16.to_be_bytes());
        resp.extend_from_slice(&ip);
        resp
    }

    #[test]
    fn udp_query_and_dict_shape() {
        let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = sock.local_addr().unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let h = std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            let (n, src) = sock.recv_from(&mut buf).unwrap();
            let resp = synthetic_response(&buf[..n], [93, 184, 216, 34]);
            sock.send_to(&resp, src).unwrap();
        });
        let r = query_server(addr, "example.test.", 1, 1, false).unwrap();
        h.join().unwrap();
        assert_eq!(r.rcode, 0);
        assert_eq!(r.answers.len(), 1);
        assert_eq!(r.answers[0].owner, "example.test.");
        match &r.answers[0].rdata {
            RData::A(a) => assert_eq!(a, "93.184.216.34"),
            other => panic!("unexpected rdata {other:?}"),
        }
    }

    #[test]
    fn tcp_query() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut lb = [0u8; 2];
            s.read_exact(&mut lb).unwrap();
            let mut req = vec![0u8; u16::from_be_bytes(lb) as usize];
            s.read_exact(&mut req).unwrap();
            let resp = synthetic_response(&req, [1, 1, 1, 1]);
            use std::io::Write;
            s.write_all(&(resp.len() as u16).to_be_bytes()).unwrap();
            s.write_all(&resp).unwrap();
        });
        let r = query_server(addr, "example.test.", 1, 1, true).unwrap();
        h.join().unwrap();
        assert_eq!(r.answers.len(), 1);
        assert_eq!(rdata_text(&r.answers[0].rdata), "1.1.1.1");
    }

    #[test]
    fn ptr_names_and_search_candidates() {
        assert_eq!(
            reverse_name(&"192.0.2.5".parse::<IpAddr>().unwrap()),
            "5.2.0.192.in-addr.arpa."
        );
        assert_eq!(
            reverse_name(&"2001:db8::1".parse::<IpAddr>().unwrap()),
            "1.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.0.8.b.d.0.1.0.0.2.ip6.arpa."
        );
        let conf = ResolverConf {
            nameservers: vec!["1.1.1.1".parse().unwrap()],
            search: vec!["local".into()],
            ndots: 1,
        };
        assert_eq!(
            query_names("nonexistent-zz.com", &conf),
            vec!["nonexistent-zz.com.", "nonexistent-zz.com.local."]
        );
        assert_eq!(query_names("example.com.", &conf), vec!["example.com."]);
        let no_search = ResolverConf {
            nameservers: vec![],
            search: vec![],
            ndots: 1,
        };
        assert_eq!(query_names("host", &no_search), vec!["host."]);
    }
}
