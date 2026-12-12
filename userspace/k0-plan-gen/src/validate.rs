//! 스키마 1의 의미 규칙(`V-*`)을 검사합니다.
//!
//! # Features
//! 항목 하나만 보면 되는 규칙은 한 번 돌고, 다른 항목과 엮이는 규칙은 일관된 기능
//! 조합 9가지마다 그 조합에서 살아 있는 항목만으로 돕니다. 일부 조합에서만 나온
//! 진단에는 처음 나온 조합을 ` (features: ..)`로 붙이고, 같은 진단은 한 번만
//! 남깁니다. 진단은 모두 모아 줄 순서로 돌려줍니다.

use crate::emit::{consts, rights};
use crate::schema::{Doc, Grant, Kind, Map, Role, Service, Shared, V};
use crate::{
    BACKOFF_MAX, COMBOS, Diag, FEATURE_NAMES, GRANULES, MAX_BACKOFF, MAX_GRANTS, MAX_MAPS,
    MAX_SERVICES, MAX_SHARED, NAME_MAX, PAGE, ROOT_WINDOW, SERVICE_WINDOW, SLAB_MAX, SLOT_MAX,
    TICKS_MAX, UNKNOWN, feature_bit, feature_list, on,
};

const RESERVED: [&str; 8] =
    ["console", "root", "untyped", "cnode", "tcb", "addr-space", "page-table", "part-ctl"];

fn push(out: &mut Vec<Diag>, line: u32, rule: &'static str, message: String) {
    out.push(Diag { line, rule, message });
}

/// 모든 규칙을 검사합니다.
///
/// # Arguments
/// `doc` - 스키마 검사를 통과한 모형
///
/// # Errors
/// 하나라도 어긋나면 모은 진단 전부를 줄 순서로 돌려줍니다.
pub(crate) fn validate(doc: &Doc) -> Result<(), Vec<Diag>> {
    let mut out = Vec::new();
    fixed(doc, &mut out);
    let mut seen: Vec<(Diag, u16)> = Vec::new();
    for (ci, &bits) in COMBOS.iter().enumerate() {
        let mut found = Vec::new();
        combo(doc, bits, &mut found);
        for d in found {
            match seen.iter_mut().find(|(x, _)| *x == d) {
                Some((_, mask)) => *mask |= 1 << ci,
                None => seen.push((d, 1 << ci)),
            }
        }
    }
    let all: u16 = (1 << COMBOS.len()) - 1;
    for (mut d, mask) in seen {
        if mask != all {
            let first = COMBOS.get(mask.trailing_zeros() as usize).copied().unwrap_or(0);
            d.message.push_str(&format!(" (features: {})", feature_list(first)));
        }
        out.push(d);
    }
    out.sort_by(|a, b| (a.line, a.rule, &a.message).cmp(&(b.line, b.rule, &b.message)));
    out.dedup();
    if out.is_empty() { Ok(()) } else { Err(out) }
}

fn well_formed(n: &str) -> bool {
    let b = n.as_bytes();
    b.len() <= NAME_MAX
        && b.first().is_some_and(u8::is_ascii_lowercase)
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
        && !n.ends_with('-')
        && !n.contains("--")
}

fn ordered_rights(r: &str) -> bool {
    let mut rest = "RWX";
    for c in r.chars() {
        match rest.find(c) {
            Some(i) => rest = &rest[i + 1..],
            None => return false,
        }
    }
    true
}

fn find_shared<'a>(doc: &'a Doc, name: &str) -> Option<&'a Shared> {
    doc.shared.iter().find(|s| s.name.v == name)
}

enum Src<'a> {
    Console,
    Endpoint(&'a Shared),
    Forbidden(&'a str),
    Unknown,
}

fn source<'a>(doc: &'a Doc, from: &'a str) -> Src<'a> {
    if from == "console" {
        return Src::Console;
    }
    match find_shared(doc, from) {
        Some(sh) if sh.kind.v == Kind::Endpoint => Src::Endpoint(sh),
        Some(_) => Src::Forbidden("frame"),
        None if RESERVED.contains(&from) => Src::Forbidden(from),
        None => Src::Unknown,
    }
}

fn check_when(w: &Option<V<Vec<String>>>, out: &mut Vec<Diag>) {
    let Some(w) = w else { return };
    for (i, f) in w.v.iter().enumerate() {
        if !FEATURE_NAMES.contains(&f.as_str()) {
            push(out, w.line, "V-WHEN", format!("unknown feature \"{f}\""));
        } else if w.v[..i].contains(f) {
            push(out, w.line, "V-WHEN", format!("feature \"{f}\" listed twice"));
        }
    }
}

fn va_in(out: &mut Vec<Diag>, svc: &str, what: &str, va: u64, size: u64, line: u32) {
    let (lo, hi) = SERVICE_WINDOW;
    let why = if va % PAGE != 0 {
        "is not 16 KiB aligned".to_string()
    } else if va < lo || va.checked_add(size).is_none_or(|end| end > hi) {
        format!("is outside {lo:#x}..{hi:#x}")
    } else {
        return;
    };
    push(out, line, "V-VA", format!("service \"{svc}\": {what} at {va:#x} {why}"));
}

fn root_va_in(out: &mut Vec<Diag>, sh: &str, key: &str, v: &V<u64>) {
    let (lo, hi) = ROOT_WINDOW;
    let why = if v.v % PAGE != 0 {
        "is not 16 KiB aligned".to_string()
    } else if v.v < lo || v.v.checked_add(PAGE).is_none_or(|end| end > hi) {
        format!("is outside {lo:#x}..{hi:#x}")
    } else {
        return;
    };
    push(out, v.line, "V-ROOTVA", format!("shared \"{sh}\": {key} {:#x} {why}", v.v));
}

// 조합과 무관하게 항목 하나만 보면 되는 규칙
fn fixed(doc: &Doc, out: &mut Vec<Diag>) {
    let s = &doc.sup;
    if s.backoff.v.len() > MAX_BACKOFF {
        let n = s.backoff.v.len();
        let msg = format!("backoff_polls length {n} out of range 0..={MAX_BACKOFF}");
        push(out, s.backoff.line, "V-SUP", msg);
        let msg = format!("too many backoff_polls entries: {n}, at most {MAX_BACKOFF}");
        push(out, s.backoff.line, "V-CAP", msg);
    }
    for &b in &s.backoff.v {
        if b > BACKOFF_MAX {
            let msg = format!("backoff_polls {b} out of range 0..={BACKOFF_MAX}");
            push(out, s.backoff.line, "V-SUP", msg);
        }
    }
    for (key, v) in [("period_ticks", &s.period), ("poll_wait_ticks", &s.poll)] {
        if !(1..=TICKS_MAX).contains(&v.v) {
            push(out, v.line, "V-SUP", format!("{key} {} out of range 1..={TICKS_MAX}", v.v));
        }
    }
    if !s.follows.v {
        let msg = "vault_follows_terminal must be true in schema 1".to_string();
        push(out, s.follows.line, "V-PIN", msg);
    }

    let names: Vec<&V<String>> =
        doc.shared.iter().map(|x| &x.name).chain(doc.services.iter().map(|x| &x.name)).collect();
    for n in &names {
        if !well_formed(&n.v) {
            push(out, n.line, "V-NAME", format!("name \"{}\" is not well formed", n.v));
        } else if RESERVED.contains(&n.v.as_str()) {
            push(out, n.line, "V-NAME", format!("name \"{}\" is reserved", n.v));
        }
        let first = names.iter().filter(|m| m.v == n.v && m.line < n.line).map(|m| m.line).min();
        if let Some(first) = first {
            let msg = format!("name \"{}\" is already used at line {first}", n.v);
            push(out, n.line, "V-NAME", msg);
        }
    }

    for sh in &doc.shared {
        let n = &sh.name.v;
        check_when(&sh.when, out);
        let wrong: Vec<(&str, u32)> = match sh.kind.v {
            Kind::Endpoint => [
                ("root_va", sh.root_va.as_ref().map(|v| v.line)),
                ("wipe_after", sh.wipe_after.as_ref().map(|v| v.line)),
                ("wipe_va", sh.wipe_va.as_ref().map(|v| v.line)),
            ]
            .into_iter()
            .filter_map(|(k, l)| l.map(|l| (k, l)))
            .collect(),
            Kind::Frame => sh.root_badges.iter().map(|v| ("root_badges", v.line)).collect(),
        };
        let kind = if sh.kind.v == Kind::Frame { "frame" } else { "endpoint" };
        for (key, line) in wrong {
            let msg = format!("unknown key \"{key}\" in [[shared]] of kind {kind}");
            push(out, line, "V-KEY", msg);
        }
        match (&sh.wipe_after, &sh.wipe_va) {
            (Some(a), None) => {
                push(out, a.line, "V-KEY", "missing key \"wipe_va\" in [[shared]]".into());
            }
            (None, Some(b)) => {
                push(out, b.line, "V-KEY", "missing key \"wipe_after\" in [[shared]]".into());
            }
            _ => {}
        }
        if let Some(rb) = &sh.root_badges {
            for (i, &b) in rb.v.iter().enumerate() {
                if b == 0 {
                    let msg = format!("endpoint \"{n}\": sender badge must be non-zero");
                    push(out, rb.line, "V-BADGE", msg);
                } else if rb.v[..i].contains(&b) {
                    let msg = format!("endpoint \"{n}\": badge {b:#x} used twice");
                    push(out, rb.line, "V-BADGE", msg);
                }
            }
        }
        for (key, v) in [("root_va", &sh.root_va), ("wipe_va", &sh.wipe_va)] {
            if let Some(v) = v {
                root_va_in(out, n, key, v);
            }
        }
        if let Some(w) = &sh.wipe_after {
            if !doc.services.iter().any(|s| s.name.v == w.v) {
                push(out, w.line, "V-REF", format!("\"{}\" is not a service", w.v));
            }
        }
    }

    for svc in &doc.services {
        fixed_service(doc, svc, out);
    }
}

fn fixed_service(doc: &Doc, svc: &Service, out: &mut Vec<Diag>) {
    let sn = &svc.name.v;
    check_when(&svc.when, out);
    match svc.role.v {
        Role::Terminal => {
            if let Some(w) = &svc.when {
                push(out, w.line, "V-WHEN", "terminal service cannot have when".into());
            }
            if svc.erase.v {
                let msg = "erase_on_retire must be false in schema 1".to_string();
                push(out, svc.erase.line, "V-PIN", msg);
            }
            if let Some(r) = &svc.reseed {
                let msg = "reseed_on_restart is allowed only on the vault".to_string();
                push(out, r.line, "V-ROLE", msg);
            }
        }
        Role::Vault => {
            // 루트 태스크는 vault 기능과 볼트 서비스가 함께 있어야 부팅하므로 조건은 정확히 vault
            let vault = feature_bit("vault").unwrap_or(UNKNOWN);
            let same = COMBOS.iter().all(|&b| on(svc.req, b) == on(vault, b));
            if svc.req & UNKNOWN == 0 && !same {
                let line = svc.when.as_ref().map_or(svc.line, |w| w.line);
                let msg = format!(
                    "vault service needs when = \"vault\" exactly, found {}",
                    feature_list(svc.req)
                );
                push(out, line, "V-WHEN", msg);
            }
            if !svc.erase.v {
                let msg = "erase_on_retire must be true in schema 1".to_string();
                push(out, svc.erase.line, "V-PIN", msg);
            }
            if let Some(r) = svc.reseed.as_ref().filter(|r| r.v) {
                let msg = "reseed_on_restart must be false in schema 1".to_string();
                push(out, r.line, "V-PIN", msg);
            }
        }
    }

    let slab = svc.slab.v;
    if !(1..=SLAB_MAX).contains(&slab) {
        let msg = format!("service \"{sn}\": slab_granules {slab} outside 1..={SLAB_MAX}");
        push(out, svc.slab.line, "V-SLAB", msg);
    }
    for g in GRANULES {
        // 주소 공간 1, 페이지 표 3, 스택 프레임, CNode 1, TCB 1
        let need = 6 + svc.stack_size.v.div_ceil(g);
        if need > slab {
            let msg = format!(
                "service \"{sn}\": needs {need} granules at {} KiB, slab has {slab}",
                g / 1024
            );
            push(out, svc.slab.line, "V-SLAB", msg);
        }
    }
    let size = svc.stack_size.v;
    if size == 0 || size % PAGE != 0 {
        let msg = format!("service \"{sn}\": stack_size {size:#x} is not a non-zero multiple of 0x4000");
        push(out, svc.stack_size.line, "V-STACK", msg);
    }
    va_in(out, sn, "stack", svc.stack_va.v, size, svc.stack_va.line);

    for m in &svc.maps {
        check_when(&m.when, out);
        let what = format!("map of \"{}\"", m.frame.v);
        va_in(out, sn, &what, m.va.v, PAGE, m.va.line);
        if !matches!(m.access.v.as_str(), "ro" | "rw") {
            let msg = format!("service \"{sn}\" {what}: access must be ro or rw");
            push(out, m.access.line, "V-RIGHTS", msg);
        }
        if !find_shared(doc, &m.frame.v).is_some_and(|sh| sh.kind.v == Kind::Frame) {
            push(out, m.frame.line, "V-REF", format!("\"{}\" is not a shared frame", m.frame.v));
        }
    }

    for g in &svc.grants {
        check_when(&g.when, out);
        let ctx = format!("service \"{sn}\" grant slot {}", g.slot.v);
        if !(1..=SLOT_MAX).contains(&g.slot.v) {
            let msg = format!("service \"{sn}\": slot {} outside 1..={SLOT_MAX}", g.slot.v);
            push(out, g.slot.line, "V-SLOT", msg);
        }
        let r = g.rights.v.as_str();
        let rl = g.rights.line;
        let ordered = ordered_rights(r);
        if !ordered {
            let msg = format!("{ctx}: rights \"{r}\" must be distinct letters of RWX in that order");
            push(out, rl, "V-RIGHTS", msg);
        }
        let badge = g.badge.as_ref().map_or(0, |b| b.v);
        let bl = g.badge.as_ref().map_or(g.line, |b| b.line);
        match source(doc, &g.from.v) {
            Src::Console => {
                if ordered && r.is_empty() {
                    push(out, rl, "V-RIGHTS", format!("{ctx}: console rights must not be empty"));
                } else if ordered && rights(r) & !3 != 0 {
                    push(out, rl, "V-RIGHTS", format!("{ctx}: console rights \"{r}\" exceed RW"));
                }
                if badge != 0 {
                    push(out, bl, "V-BADGE", format!("{ctx}: console badge must be 0"));
                }
            }
            Src::Endpoint(sh) => {
                let e = &sh.name.v;
                if r != "R" && r != "W" {
                    push(out, rl, "V-RIGHTS", format!("{ctx}: endpoint rights must be R or W"));
                } else if r == "W" && badge == 0 {
                    let msg = format!("endpoint \"{e}\": sender badge must be non-zero");
                    push(out, bl, "V-BADGE", msg);
                } else if r == "R" && badge != 0 {
                    let msg = format!("endpoint \"{e}\": receiver badge must be 0");
                    push(out, bl, "V-BADGE", msg);
                }
            }
            Src::Forbidden(kind) => {
                let msg = format!("{ctx}: grants of {kind} are not allowed");
                push(out, g.from.line, "V-KIND", msg);
            }
            Src::Unknown => {
                let msg = format!("\"{}\" is not a shared endpoint", g.from.v);
                push(out, g.from.line, "V-REF", msg);
            }
        }
    }
}

// 한 기능 조합에서 살아 있는 항목끼리 엮이는 규칙
fn combo(doc: &Doc, bits: u8, out: &mut Vec<Diag>) {
    let shared: Vec<&Shared> = doc.shared.iter().filter(|s| on(s.req, bits)).collect();
    let services: Vec<&Service> = doc.services.iter().filter(|s| on(s.req, bits)).collect();

    if shared.len() > MAX_SHARED {
        let line = shared.get(MAX_SHARED).map_or(1, |s| s.line);
        let msg = format!("too many shared objects: {}, at most {MAX_SHARED}", shared.len());
        push(out, line, "V-CAP", msg);
    }
    if services.len() > MAX_SERVICES {
        let line = services.get(MAX_SERVICES).map_or(1, |s| s.line);
        let msg = format!("too many services: {}, at most {MAX_SERVICES}", services.len());
        push(out, line, "V-CAP", msg);
    }
    let roles: Vec<Role> = services.iter().map(|s| s.role.v).collect();
    if roles != [Role::Terminal] && roles != [Role::Terminal, Role::Vault] {
        let list: Vec<&str> = roles
            .iter()
            .map(|r| if *r == Role::Vault { "vault" } else { "terminal" })
            .collect();
        let list = if list.is_empty() { "none".to_string() } else { list.join(", ") };
        let line = services.first().map_or(1, |s| s.line);
        let msg = format!("services must be terminal then vault, found {list}");
        push(out, line, "V-ROLE", msg);
    }

    for sh in &shared {
        if let Some(w) = &sh.wipe_after {
            if let Some(t) = doc.services.iter().find(|s| s.name.v == w.v) {
                if !on(t.req, bits) {
                    let msg = format!(
                        "shared \"{}\" wipe_after references \"{}\" which needs {}",
                        sh.name.v,
                        w.v,
                        feature_list(t.req)
                    );
                    push(out, w.line, "V-WHEN", msg);
                }
            }
        }
    }

    let mut uses: Vec<(&Service, &Map)> = Vec::new();
    let mut grants_of: Vec<(&Service, &Grant)> = Vec::new();
    for svc in &services {
        let sn = &svc.name.v;
        let grants: Vec<&Grant> = svc.grants.iter().filter(|g| on(g.req, bits)).collect();
        let maps: Vec<&Map> = svc.maps.iter().filter(|m| on(m.req, bits)).collect();
        if grants.len() > MAX_GRANTS {
            let msg = format!("too many grants in service \"{sn}\": {}, at most {MAX_GRANTS}", grants.len());
            push(out, svc.line, "V-CAP", msg);
        }
        if maps.len() > MAX_MAPS {
            let msg = format!("too many maps in service \"{sn}\": {}, at most {MAX_MAPS}", maps.len());
            push(out, svc.line, "V-CAP", msg);
        }
        for (i, g) in grants.iter().enumerate() {
            if let Some(sh) = find_shared(doc, &g.from.v) {
                if !on(sh.req, bits) {
                    let msg = format!(
                        "service \"{sn}\" grant slot {} references \"{}\" which needs {}",
                        g.slot.v,
                        g.from.v,
                        feature_list(sh.req)
                    );
                    push(out, g.from.line, "V-WHEN", msg);
                }
            }
            if grants[..i].iter().any(|h| h.slot.v == g.slot.v) {
                let msg = format!("service \"{sn}\": slot {} used twice", g.slot.v);
                push(out, g.slot.line, "V-SLOT", msg);
            }
            if grants[..i].iter().any(|h| h.from.v == g.from.v) {
                let msg = format!("service \"{sn}\": source \"{}\" granted twice", g.from.v);
                push(out, g.from.line, "V-SLOT", msg);
            }
            grants_of.push((svc, g));
        }
        let end = svc.stack_va.v.saturating_add(svc.stack_size.v);
        let mut ranges = vec![("stack".to_string(), svc.stack_va.v, end, svc.stack_va.line)];
        for (i, m) in maps.iter().enumerate() {
            if let Some(sh) = find_shared(doc, &m.frame.v) {
                if !on(sh.req, bits) {
                    let msg = format!(
                        "service \"{sn}\" map of \"{}\" references \"{}\" which needs {}",
                        m.frame.v,
                        m.frame.v,
                        feature_list(sh.req)
                    );
                    push(out, m.frame.line, "V-WHEN", msg);
                }
            }
            if maps[..i].iter().any(|n| n.frame.v == m.frame.v) {
                let msg = format!("service \"{sn}\": frame \"{}\" mapped twice", m.frame.v);
                push(out, m.frame.line, "V-VA", msg);
            }
            let what = format!("map of \"{}\"", m.frame.v);
            ranges.push((what, m.va.v, m.va.v.saturating_add(PAGE), m.va.line));
            uses.push((svc, m));
        }
        for (j, b) in ranges.iter().enumerate() {
            if let Some(a) = ranges[..j].iter().find(|a| a.1 < b.2 && b.1 < a.2) {
                let msg = format!("service \"{sn}\": {} at {:#x} overlaps {}", b.0, b.1, a.0);
                push(out, b.3, "V-VA", msg);
            }
        }
    }

    let mut vas: Vec<u64> = Vec::new();
    for sh in &shared {
        for (key, v) in [("root_va", &sh.root_va), ("wipe_va", &sh.wipe_va)] {
            if let Some(v) = v {
                if vas.contains(&v.v) {
                    let msg = format!("shared \"{}\": {key} {:#x} is used twice", sh.name.v, v.v);
                    push(out, v.line, "V-ROOTVA", msg);
                }
                vas.push(v.v);
            }
        }
    }

    for sh in &shared {
        let n = &sh.name.v;
        match sh.kind.v {
            Kind::Frame => {
                let mine: Vec<&(&Service, &Map)> = uses.iter().filter(|(_, m)| m.frame.v == *n).collect();
                let mut writers: Vec<(String, u32)> = Vec::new();
                if let Some(r) = &sh.root_va {
                    writers.push(("root".into(), r.line));
                }
                for (s, m) in &mine {
                    if m.access.v == "rw" {
                        writers.push((format!("service \"{}\"", s.name.v), m.access.line));
                    }
                }
                if writers.len() > 1 {
                    let list: Vec<&str> = writers.iter().map(|w| w.0.as_str()).collect();
                    let msg = format!(
                        "frame \"{n}\" has {} writers ({}), at most 1",
                        writers.len(),
                        list.join(", ")
                    );
                    push(out, writers[1].1, "V-WRITER", msg);
                }
                if let Some(w) = &sh.wipe_after {
                    if !mine.iter().any(|(s, m)| s.name.v == w.v && m.access.v == "rw") {
                        let msg = format!("wipe_after \"{}\" is not the writer of frame \"{n}\"", w.v);
                        push(out, w.line, "V-WRITER", msg);
                    }
                }
                if mine.is_empty() {
                    push(out, sh.line, "V-WRITER", format!("unused frame \"{n}\""));
                }
            }
            Kind::Endpoint => {
                let mut badges: Vec<u64> = sh.root_badges.as_ref().map_or(Vec::new(), |r| r.v.clone());
                let mut receivers: Vec<&str> = Vec::new();
                for (s, g) in grants_of.iter().filter(|(_, g)| g.from.v == *n) {
                    let badge = g.badge.as_ref().map_or(0, |b| b.v);
                    let bl = g.badge.as_ref().map_or(g.line, |b| b.line);
                    if g.rights.v == "W" && badge != 0 {
                        if badges.contains(&badge) {
                            let msg = format!("endpoint \"{n}\": badge {badge:#x} used twice");
                            push(out, bl, "V-BADGE", msg);
                        }
                        badges.push(badge);
                    }
                    if g.rights.v == "R" && !receivers.contains(&s.name.v.as_str()) {
                        receivers.push(&s.name.v);
                        if receivers.len() > 1 {
                            let msg = format!("endpoint \"{n}\": more than one receiver");
                            push(out, g.line, "V-BADGE", msg);
                        }
                    }
                }
            }
        }
    }

    let cs = consts(doc, bits);
    for (j, c) in cs.iter().enumerate() {
        if let Some(p) = cs[..j].iter().find(|p| p.name == c.name) {
            let msg = format!("generated constant {} collides (lines {} and {})", c.name, p.line, c.line);
            push(out, c.line, "V-CONST", msg);
        }
    }
}
