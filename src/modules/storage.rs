//! Built-in modules: LVM, filesystems and partitions.
#![allow(unused_imports)]
use super::extra2::{apply, ok_msg, present, sh};
use super::*;

// ---------------------------------------------------------------- storage

pub(super) fn lvg(a: &Args, ctx: &Ctx) -> Result<Res> {
    let vg = st(a, "vg").ok_or_else(|| anyhow!("missing required arguments: vg"))?;
    let exists = sh(ctx, &format!("vgs {} >/dev/null 2>&1", q(&vg)))?.rc == 0;
    if !present(a) {
        if !exists {
            return Ok(res(false));
        }
        let force = if bo(a, "force", false) { "-f " } else { "" };
        if let Some(r) = apply(ctx, &format!("vgremove {force}-y {}", q(&vg)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    let pvs = list(a, "pvs");
    if !exists {
        if pvs.is_empty() {
            return Ok(fail("No physical volumes given."));
        }
        let pv = pvs.iter().map(|p| q(p)).collect::<Vec<_>>().join(" ");
        let opts = st(a, "pesize")
            .map(|p| format!("-s {}m ", p.trim_end_matches(['m', 'M'])))
            .unwrap_or_default();
        if let Some(r) = apply(
            ctx,
            &format!("pvcreate -y {pv} && vgcreate {opts}{} {pv}", q(&vg)),
        )? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    let have = sh(ctx, &format!("vgs --noheadings -o pv_name {}", q(&vg)))?.stdout;
    let missing: Vec<&String> = pvs.iter().filter(|p| !have.contains(p.as_str())).collect();
    if missing.is_empty() {
        return Ok(res(false));
    }
    let pv = missing.iter().map(|p| q(p)).collect::<Vec<_>>().join(" ");
    if let Some(r) = apply(
        ctx,
        &format!("pvcreate -y {pv} && vgextend {} {pv}", q(&vg)),
    )? {
        return Ok(r);
    }
    Ok(res(true))
}

fn size_mb(s: &str) -> Option<String> {
    let s = s.trim();
    if s.ends_with('%') || s.contains("%") {
        return None;
    }
    let (n, u) = s.split_at(
        s.find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(s.len()),
    );
    let n: f64 = n.parse().ok()?;
    let mb = match u.to_lowercase().as_str() {
        "" | "m" => n,
        "g" => n * 1024.0,
        "t" => n * 1024.0 * 1024.0,
        "k" => n / 1024.0,
        "b" => n / 1048576.0,
        _ => return None,
    };
    Some(format!("{}", mb.round() as i64))
}

pub(super) fn lvol(a: &Args, ctx: &Ctx) -> Result<Res> {
    let vg = st(a, "vg").ok_or_else(|| anyhow!("missing required arguments: vg"))?;
    let lv = st(a, "lv").ok_or_else(|| anyhow!("missing required arguments: lv"))?;
    let path = format!("{vg}/{lv}");
    if present(a) {
        let vg_o = sh(ctx, &format!("vgs {} --noheadings >/dev/null 2>&1", q(&vg)))?;
        // real lvol queries vgs before deciding create/resize and fails on a
        // missing VG (including in check mode after a checked lvg).
        let probe = sh(
            ctx,
            &format!(
                "vgs --noheadings --nosuffix --units m --separator ';' --options vg_name,size,free,vg_extent_size {} 2>&1",
                q(&vg)
            ),
        )?;
        if probe.rc != 0 {
            let mut r = fail(format!("Volume group {vg} does not exist."));
            r.insert("rc".into(), probe.rc.into());
            r.insert("err".into(), probe.stderr.clone().into());
            if r.get("err").and_then(|v| v.as_str()) == Some("") {
                r.insert("err".into(), probe.stdout.clone().into());
            }
            return Ok(r);
        }
        let _ = vg_o;
    }
    let exists = sh(ctx, &format!("lvs {} >/dev/null 2>&1", q(&path)))?.rc == 0;
    if !present(a) {
        if !exists {
            return Ok(res(false));
        }
        let force = if bo(a, "force", false) { "-f " } else { "" };
        if let Some(r) = apply(ctx, &format!("lvremove {force}-y {}", q(&path)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    let size = st(a, "size");
    if !exists {
        let sz = size.ok_or_else(|| anyhow!("size required to create a logical volume"))?;
        let arg = match size_mb(&sz) {
            Some(mb) => format!("-L {mb}m"),
            None => format!("-l {}", q(&sz)),
        };
        let extra = st(a, "opts").unwrap_or_default();
        if let Some(mut r) = apply(
            ctx,
            &format!("lvcreate -y {arg} {extra} -n {} {}", q(&lv), q(&vg)),
        )? {
            if r.get("changed") != Some(&Value::Bool(true))
                || r.get("failed") == Some(&Value::Bool(true))
            {
                return Ok(r);
            }
            r.insert("msg".into(), "".into());
            return Ok(r);
        }
        let mut r = res(true);
        r.insert("msg".into(), "".into());
        return Ok(r);
    }
    let cur: f64 = sh(
        ctx,
        &format!(
            "lvs --noheadings --units m --nosuffix -o lv_size {}",
            q(&path)
        ),
    )?
    .stdout
    .trim()
    .parse()
    .unwrap_or(0.0);
    let with_info = |mut r: Res, changed: bool| -> Res {
        r.insert("changed".into(), changed.into());
        r.insert("vg".into(), vg.clone().into());
        r.insert("lv".into(), lv.clone().into());
        r.insert("size".into(), cur.into());
        r
    };
    if let Some(sz) = size.and_then(|s| size_mb(&s)) {
        let want: f64 = sz.parse().unwrap_or(0.0);
        if (cur - want).abs() < 1.0 {
            return Ok(with_info(res(false), false));
        }
        if want > cur {
            let fs = if bo(a, "resizefs", false) { "-r " } else { "" };
            if let Some(mut r) = apply(ctx, &format!("lvextend -y {fs}-L {sz}m {}", q(&path)))? {
                if r.get("failed") == Some(&Value::Bool(true)) {
                    return Ok(r);
                }
                r.insert("vg".into(), vg.clone().into());
                r.insert("lv".into(), lv.clone().into());
                r.insert("size".into(), want.into());
                return Ok(r);
            }
            return Ok(with_info(res(true), true));
        }
        if !bo(a, "force", false) {
            return Ok(fail(format!(
                "Sorry, no shrinking of {lv} without force=true."
            )));
        }
        if let Some(mut r) = apply(ctx, &format!("lvreduce -y -f -L {sz}m {}", q(&path)))? {
            if r.get("failed") == Some(&Value::Bool(true)) {
                return Ok(r);
            }
            r.insert("vg".into(), vg.clone().into());
            r.insert("lv".into(), lv.clone().into());
            r.insert("size".into(), want.into());
            return Ok(r);
        }
        return Ok(with_info(res(true), true));
    }
    Ok(with_info(res(false), false))
}

pub(super) fn filesystem(a: &Args, ctx: &Ctx) -> Result<Res> {
    let dev = st(a, "dev").ok_or_else(|| anyhow!("missing required arguments: dev"))?;
    let fstype = st(a, "fstype").unwrap_or_default();
    let force = bo(a, "force", false);
    let cur = sh(
        ctx,
        &format!("blkid -o value -s TYPE {} 2>/dev/null", q(&dev)),
    )?
    .stdout
    .trim()
    .to_string();
    if st(a, "state").as_deref() == Some("absent") {
        if cur.is_empty() {
            return Ok(res(false));
        }
        if let Some(r) = apply(ctx, &format!("wipefs -a {}", q(&dev)))? {
            return Ok(r);
        }
        return Ok(res(true));
    }
    if cur == fstype {
        if bo(a, "resizefs", false) && !ctx.check {
            let _ = sh(ctx, &format!("resize2fs {} 2>/dev/null", q(&dev)));
        }
        return Ok(res(false));
    }
    if !cur.is_empty() && !force {
        return Ok(fail(format!(
            "{dev} is already formatted as {cur} (use force=yes)"
        )));
    }
    let opts = st(a, "opts").unwrap_or_default();
    let mk = match fstype.as_str() {
        "xfs" => format!(
            "mkfs.xfs {} {opts} {}",
            if force { "-f" } else { "" },
            q(&dev)
        ),
        "vfat" => format!("mkfs.vfat {opts} {}", q(&dev)),
        "swap" => format!("mkswap {opts} {}", q(&dev)),
        t => format!(
            "mkfs.{t} {} {opts} {}",
            if force { "-F" } else { "" },
            q(&dev)
        ),
    };
    if let Some(r) = apply(ctx, &mk)? {
        return Ok(r);
    }
    Ok(res(true))
}

pub(super) fn parted(a: &Args, ctx: &Ctx) -> Result<Res> {
    let dev = st(a, "device").ok_or_else(|| anyhow!("missing required arguments: device"))?;
    let label = st(a, "label");
    let info = sh(
        ctx,
        &format!("parted -s -m {} unit MiB print 2>&1", q(&dev)),
    )?;
    let has_label = info.rc == 0 && !info.stdout.contains("unrecognised disk label");
    let mut changed = false;
    if let Some(l) = &label
        && (!has_label
            || !info
                .stdout
                .lines()
                .nth(1)
                .unwrap_or("")
                .contains(&format!(":{l}:")))
    {
        changed = true;
        if let Some(r) = apply(ctx, &format!("parted -s {} mklabel {}", q(&dev), q(l)))? {
            return Ok(r);
        }
    }
    if let Some(n) = st(a, "number") {
        let exists = info.stdout.lines().any(|l| l.starts_with(&format!("{n}:")));
        if present(a) {
            if !exists {
                let (s, e) = (
                    st(a, "part_start").unwrap_or_else(|| "0%".into()),
                    st(a, "part_end").unwrap_or_else(|| "100%".into()),
                );
                let t = st(a, "part_type").unwrap_or_else(|| "primary".into());
                if let Some(r) = apply(
                    ctx,
                    &format!("parted -s -a optimal {} mkpart {t} {s} {e}", q(&dev)),
                )? {
                    return Ok(r);
                }
                changed = true;
            }
            for f in list(a, "flags") {
                if !info.stdout.contains(&f) || !exists {
                    if let Some(r) =
                        apply(ctx, &format!("parted -s {} set {n} {} on", q(&dev), q(&f)))?
                    {
                        return Ok(r);
                    }
                    changed = true;
                }
            }
        } else if exists {
            if let Some(r) = apply(ctx, &format!("parted -s {} rm {n}", q(&dev)))? {
                return Ok(r);
            }
            changed = true;
        }
    }
    Ok(res(changed))
}
