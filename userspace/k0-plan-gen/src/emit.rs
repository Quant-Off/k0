//! 검사를 통과한 모형을 `k0_plan` 타입의 Rust 리터럴 텍스트로 내는 출력기입니다.
//!
//! # Features
//! 켜진 기능에서 살아 있는 항목만 문서 순서로 내고, 색인은 거른 목록 안의 위치로
//! 다시 매깁니다. 정수 표기와 들여쓰기가 고정되어 있어 같은 모형은 같은 바이트가
//! 됩니다. 참조가 풀리지 않거나 값이 필드 폭을 넘으면 텍스트를 내지 않습니다.

use std::fmt::Write;

use crate::schema::{Doc, Kind, Role, Service, Shared};
use crate::{feature_list, on};

pub(crate) struct Const {
    pub name: String,
    pub value: u64,
    pub hex: bool,
    pub line: u32,
}

pub(crate) fn upper(name: &str) -> String {
    name.to_ascii_uppercase().replace('-', "_")
}

pub(crate) fn rights(r: &str) -> u64 {
    r.bytes().fold(0, |a, c| {
        a | match c {
            b'R' => 1,
            b'W' => 2,
            b'X' => 4,
            _ => 0,
        }
    })
}

/// 켜진 기능에서 만들어질 이름 붙은 상수를 출력 순서대로 돌려줍니다.
///
/// # Arguments
/// `doc` - 모형
/// `bits` - 함의를 적용한 기능 비트
pub(crate) fn consts(doc: &Doc, bits: u8) -> Vec<Const> {
    let mut out = Vec::new();
    let mut add = |name: String, value: u64, hex: bool, line: u32| {
        out.push(Const { name, value, hex, line });
    };
    for s in doc.services.iter().filter(|s| on(s.req, bits)) {
        let n = upper(&s.name.v);
        add(format!("{n}_SLAB_GRANULES"), s.slab.v, false, s.slab.line);
        add(format!("{n}_STACK_VA"), s.stack_va.v, true, s.stack_va.line);
        add(format!("{n}_STACK_SIZE"), s.stack_size.v, true, s.stack_size.line);
        for g in s.grants.iter().filter(|g| on(g.req, bits)) {
            let f = upper(&g.from.v);
            add(format!("{n}_GRANT_{f}_SLOT"), g.slot.v, false, g.slot.line);
            let badge = g.badge.as_ref().map_or(0, |b| b.v);
            let line = g.badge.as_ref().map_or(g.line, |b| b.line);
            add(format!("{n}_GRANT_{f}_BADGE"), badge, true, line);
        }
        for m in s.maps.iter().filter(|m| on(m.req, bits)) {
            add(format!("{n}_MAP_{}_VA", upper(&m.frame.v)), m.va.v, true, m.va.line);
        }
    }
    for sh in doc.shared.iter().filter(|s| on(s.req, bits)) {
        let n = upper(&sh.name.v);
        if let Some(rb) = &sh.root_badges {
            for (i, b) in rb.v.iter().enumerate() {
                add(format!("{n}_ROOT_BADGE_{i}"), *b, true, rb.line);
            }
        }
        if let Some(v) = &sh.root_va {
            add(format!("{n}_ROOT_VA"), v.v, true, v.line);
        }
        if let Some(v) = &sh.wipe_va {
            add(format!("{n}_WIPE_VA"), v.v, true, v.line);
        }
    }
    out
}

fn list(o: &mut String, pad: &str, field: &str, items: &[String], none: &str) {
    if items.is_empty() {
        let _ = writeln!(o, "{pad}{field}: k0_plan::List::new([], {none}),");
        return;
    }
    let _ = writeln!(o, "{pad}{field}: k0_plan::List::new([");
    for it in items {
        o.push_str(it);
    }
    let _ = writeln!(o, "{pad}], {none}),");
}

fn index<T>(items: &[&T], name: impl Fn(&T) -> &str, want: &str) -> Option<u8> {
    items.iter().position(|x| name(x) == want).and_then(|i| u8::try_from(i).ok())
}

/// 켜진 기능에 맞는 계획 표 텍스트를 만듭니다.
///
/// # Arguments
/// `doc` - 검사를 통과한 모형
/// `bits` - 함의를 적용한 기능 비트
pub(crate) fn emit(doc: &Doc, bits: u8) -> Option<String> {
    let shared: Vec<&Shared> = doc.shared.iter().filter(|s| on(s.req, bits)).collect();
    let services: Vec<&Service> = doc.services.iter().filter(|s| on(s.req, bits)).collect();
    let shared_ix = |n: &str| index(&shared, |s: &Shared| s.name.v.as_str(), n);
    let service_ix = |n: &str| index(&services, |s: &Service| s.name.v.as_str(), n);

    let mut o = String::new();
    o.push_str("// k0-plan-gen이 system.toml에서 만든 파일이며 손으로 고치지 않음\n");
    let _ = writeln!(o, "// schema {}, features: {}", doc.version, feature_list(bits));
    o.push_str("pub const PLAN: k0_plan::Plan = k0_plan::Plan {\n");
    let _ = writeln!(o, "    version: {},", doc.version);
    o.push_str("    supervise: k0_plan::Supervise {\n");
    let backoff: Vec<String> = doc.sup.backoff.v.iter().map(u64::to_string).collect();
    let _ = writeln!(o, "        backoff: k0_plan::List::new([{}], 0),", backoff.join(", "));
    let _ = writeln!(o, "        period_ticks: {},", doc.sup.period.v);
    let _ = writeln!(o, "        poll_wait_ticks: {},", doc.sup.poll.v);
    let _ = writeln!(o, "        vault_follows_terminal: {},", doc.sup.follows.v);
    o.push_str("    },\n");

    let mut items = Vec::new();
    for s in &shared {
        let kind = match s.kind.v {
            Kind::Endpoint => "Endpoint",
            Kind::Frame => "Frame",
        };
        let wipe = match &s.wipe_after {
            Some(w) => format!("Some({})", service_ix(&w.v)?),
            None => "None".into(),
        };
        items.push(format!(
            "        k0_plan::Shared {{ kind: k0_plan::Kind::{kind}, root_va: {:#x}, wipe_after: {wipe}, wipe_va: {:#x} }},\n",
            s.root_va.as_ref().map_or(0, |v| v.v),
            s.wipe_va.as_ref().map_or(0, |v| v.v),
        ));
    }
    list(&mut o, "    ", "shared", &items, "k0_plan::Shared::NONE");

    let mut items = Vec::new();
    for s in &services {
        let mut t = String::new();
        let role = match s.role.v {
            Role::Terminal => "Terminal",
            Role::Vault => "Vault",
        };
        t.push_str("        k0_plan::Service {\n");
        let _ = writeln!(t, "            role: k0_plan::Role::{role},");
        let _ = writeln!(t, "            slab_granules: {},", u8::try_from(s.slab.v).ok()?);
        let _ = writeln!(t, "            stack_va: {:#x},", s.stack_va.v);
        let _ = writeln!(t, "            stack_size: {:#x},", s.stack_size.v);
        let _ = writeln!(t, "            erase_on_retire: {},", s.erase.v);
        let reseed = s.reseed.as_ref().is_some_and(|r| r.v);
        let _ = writeln!(t, "            reseed_on_restart: {reseed},");
        let mut grants = Vec::new();
        for g in s.grants.iter().filter(|g| on(g.req, bits)) {
            let from = if g.from.v == "console" {
                "Console".to_string()
            } else {
                format!("Shared({})", shared_ix(&g.from.v)?)
            };
            grants.push(format!(
                "                k0_plan::Grant {{ slot: {}, from: k0_plan::Source::{from}, rights: {:#x}, badge: {:#x} }},\n",
                u8::try_from(g.slot.v).ok()?,
                rights(&g.rights.v),
                g.badge.as_ref().map_or(0, |b| b.v),
            ));
        }
        list(&mut t, "            ", "grants", &grants, "k0_plan::Grant::NONE");
        let mut maps = Vec::new();
        for m in s.maps.iter().filter(|m| on(m.req, bits)) {
            maps.push(format!(
                "                k0_plan::Map {{ frame: {}, va: {:#x}, write: {} }},\n",
                shared_ix(&m.frame.v)?,
                m.va.v,
                m.access.v == "rw",
            ));
        }
        list(&mut t, "            ", "maps", &maps, "k0_plan::Map::NONE");
        t.push_str("        },\n");
        items.push(t);
    }
    list(&mut o, "    ", "services", &items, "k0_plan::Service::NONE");
    o.push_str("};\n");

    for c in consts(doc, bits) {
        if c.hex {
            let _ = writeln!(o, "pub const {}: u64 = {:#x};", c.name, c.value);
        } else {
            let _ = writeln!(o, "pub const {}: u64 = {};", c.name, c.value);
        }
    }
    Some(o)
}
