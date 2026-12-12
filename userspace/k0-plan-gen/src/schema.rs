//! 스키마 버전별 키 표와, 파싱한 트리를 그 표로 검사해 형식 있는 모형으로 옮기는 단계입니다.
//!
//! # Features
//! 키마다 처음 들어온 스키마 버전을 적어 두므로, 나중 버전에서 키를 더해도 옛
//! 파일은 옛 규칙 그대로 읽힙니다. 모르는 키, 빠진 필수 키, 틀린 형식은 모두
//! `V-KEY`이고, 이 단계에서 오류가 하나라도 나오면 의미 검사로 넘어가지 않습니다.

use crate::parse::{Item, Table};
use crate::{Diag, SCHEMAS, UNKNOWN, feature_bit};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ty {
    Int,
    Str,
    Bool,
    Ints,
    When,
    Table,
    Tables,
}

impl Ty {
    fn name(self) -> &'static str {
        match self {
            Ty::Int => "an integer",
            Ty::Str => "a string",
            Ty::Bool => "true or false",
            Ty::Ints => "an integer array",
            Ty::When => "a string or a string array",
            Ty::Table => "a table",
            Ty::Tables => "an array of tables",
        }
    }

    fn fits(self, item: &Item) -> bool {
        match (self, item) {
            (Ty::Int, Item::Int(_))
            | (Ty::Str, Item::Str(_))
            | (Ty::Bool, Item::Bool(_))
            | (Ty::Ints, Item::IntArray(_))
            | (Ty::When, Item::Str(_) | Item::StrArray(_))
            | (Ty::Table, Item::Table(_))
            | (Ty::Tables, Item::Tables(_)) => true,
            (Ty::When, Item::IntArray(v)) => v.is_empty(),
            _ => false,
        }
    }
}

pub(crate) struct Key {
    pub name: &'static str,
    pub ty: Ty,
    pub required: bool,
    pub since: u64,
}

const fn k(name: &'static str, ty: Ty, required: bool) -> Key {
    Key { name, ty, required, since: 1 }
}

pub(crate) const ROOT: &[Key] = &[
    k("version", Ty::Int, true),
    k("supervise", Ty::Table, true),
    k("shared", Ty::Tables, false),
    k("service", Ty::Tables, true),
];

pub(crate) const SUPERVISE: &[Key] = &[
    k("backoff_polls", Ty::Ints, true),
    k("period_ticks", Ty::Int, true),
    k("poll_wait_ticks", Ty::Int, true),
    k("vault_follows_terminal", Ty::Bool, true),
];

pub(crate) const SHARED: &[Key] = &[
    k("name", Ty::Str, true),
    k("kind", Ty::Str, true),
    k("when", Ty::When, false),
    k("root_badges", Ty::Ints, false),
    k("root_va", Ty::Int, false),
    k("wipe_after", Ty::Str, false),
    k("wipe_va", Ty::Int, false),
];

pub(crate) const SERVICE: &[Key] = &[
    k("name", Ty::Str, true),
    k("role", Ty::Str, true),
    k("when", Ty::When, false),
    k("slab_granules", Ty::Int, true),
    k("stack_va", Ty::Int, true),
    k("stack_size", Ty::Int, true),
    k("erase_on_retire", Ty::Bool, true),
    k("reseed_on_restart", Ty::Bool, false),
    k("grant", Ty::Tables, false),
    k("map", Ty::Tables, false),
];

pub(crate) const GRANT: &[Key] = &[
    k("slot", Ty::Int, true),
    k("from", Ty::Str, true),
    k("rights", Ty::Str, true),
    k("badge", Ty::Int, false),
    k("when", Ty::When, false),
];

pub(crate) const MAP: &[Key] = &[
    k("frame", Ty::Str, true),
    k("va", Ty::Int, true),
    k("access", Ty::Str, true),
    k("when", Ty::When, false),
];

#[derive(Clone, Debug)]
pub(crate) struct V<T> {
    pub v: T,
    pub line: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Endpoint,
    Frame,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Terminal,
    Vault,
}

pub(crate) struct Sup {
    pub backoff: V<Vec<u64>>,
    pub period: V<u64>,
    pub poll: V<u64>,
    pub follows: V<bool>,
}

pub(crate) struct Shared {
    pub line: u32,
    pub req: u8,
    pub name: V<String>,
    pub kind: V<Kind>,
    pub when: Option<V<Vec<String>>>,
    pub root_badges: Option<V<Vec<u64>>>,
    pub root_va: Option<V<u64>>,
    pub wipe_after: Option<V<String>>,
    pub wipe_va: Option<V<u64>>,
}

pub(crate) struct Grant {
    pub line: u32,
    pub req: u8,
    pub slot: V<u64>,
    pub from: V<String>,
    pub rights: V<String>,
    pub badge: Option<V<u64>>,
    pub when: Option<V<Vec<String>>>,
}

pub(crate) struct Map {
    pub req: u8,
    pub frame: V<String>,
    pub va: V<u64>,
    pub access: V<String>,
    pub when: Option<V<Vec<String>>>,
}

pub(crate) struct Service {
    pub line: u32,
    pub req: u8,
    pub name: V<String>,
    pub role: V<Role>,
    pub when: Option<V<Vec<String>>>,
    pub slab: V<u64>,
    pub stack_va: V<u64>,
    pub stack_size: V<u64>,
    pub erase: V<bool>,
    pub reseed: Option<V<bool>>,
    pub grants: Vec<Grant>,
    pub maps: Vec<Map>,
}

pub(crate) struct Doc {
    pub version: u64,
    pub sup: Sup,
    pub shared: Vec<Shared>,
    pub services: Vec<Service>,
}

/// 트리를 스키마로 검사하고 모형을 만듭니다.
///
/// # Arguments
/// `root` - 파서가 낸 최상위 표
///
/// # Errors
/// `V-VERSION`이면 그 하나만, 아니면 모은 `V-KEY` 진단 전부를 돌려줍니다.
pub(crate) fn check(root: &Table) -> Result<Doc, Vec<Diag>> {
    let version = match root.entries.first() {
        Some((key, Item::Int(v), _)) if key == "version" && SCHEMAS.contains(v) => *v,
        first => {
            let list: Vec<String> = SCHEMAS.iter().map(u64::to_string).collect();
            return Err(vec![Diag {
                line: first.map_or(1, |e| e.2),
                rule: "V-VERSION",
                message: format!("version must be the first key and one of: {}", list.join(", ")),
            }]);
        }
    };
    let mut out = Vec::new();
    keys(root, ROOT, version, "the top level", &mut out);
    if let Some(t) = table(root, "supervise") {
        keys(t, SUPERVISE, version, "[supervise]", &mut out);
    }
    for t in tables(root, "shared") {
        keys(t, SHARED, version, "[[shared]]", &mut out);
        one_of(t, "kind", &["endpoint", "frame"], &mut out);
    }
    for s in tables(root, "service") {
        keys(s, SERVICE, version, "[[service]]", &mut out);
        one_of(s, "role", &["terminal", "vault"], &mut out);
        for g in tables(s, "grant") {
            keys(g, GRANT, version, "[[service.grant]]", &mut out);
        }
        for m in tables(s, "map") {
            keys(m, MAP, version, "[[service.map]]", &mut out);
        }
    }
    if !out.is_empty() {
        return Err(out);
    }
    let sup = table(root, "supervise").cloned().unwrap_or_default();
    Ok(Doc {
        version,
        sup: Sup {
            backoff: ints(&sup, "backoff_polls").unwrap_or(V { v: Vec::new(), line: sup.line }),
            period: int(&sup, "period_ticks"),
            poll: int(&sup, "poll_wait_ticks"),
            follows: boolean(&sup, "vault_follows_terminal").unwrap_or(V { v: false, line: sup.line }),
        },
        shared: tables(root, "shared").iter().map(shared).collect(),
        services: tables(root, "service").iter().map(service).collect(),
    })
}

fn keys(t: &Table, table_keys: &[Key], version: u64, place: &str, out: &mut Vec<Diag>) {
    let mut push = |line, message| out.push(Diag { line, rule: "V-KEY", message });
    for (name, item, line) in &t.entries {
        match table_keys.iter().find(|k| k.name == name) {
            None => push(*line, format!("unknown key \"{name}\" in {place}")),
            Some(k) if k.since > version => {
                push(*line, format!("key \"{name}\" needs schema version {}", k.since))
            }
            Some(k) if !k.ty.fits(item) => {
                push(*line, format!("key \"{name}\" must be {}", k.ty.name()))
            }
            Some(_) => {}
        }
    }
    for k in table_keys {
        if k.required && k.since <= version && t.get(k.name).is_none() {
            push(t.line, format!("missing key \"{}\" in {place}", k.name));
        }
    }
}

fn one_of(t: &Table, key: &str, allowed: &[&str], out: &mut Vec<Diag>) {
    if let Some((Item::Str(s), line)) = t.get(key) {
        if !allowed.contains(&s.as_str()) {
            let list: Vec<String> = allowed.iter().map(|a| format!("\"{a}\"")).collect();
            out.push(Diag {
                line,
                rule: "V-KEY",
                message: format!("key \"{key}\" must be {}", list.join(" or ")),
            });
        }
    }
}

fn table<'a>(t: &'a Table, key: &str) -> Option<&'a Table> {
    match t.get(key) {
        Some((Item::Table(x), _)) => Some(x),
        _ => None,
    }
}

fn tables<'a>(t: &'a Table, key: &str) -> &'a [Table] {
    match t.get(key) {
        Some((Item::Tables(v), _)) => v,
        _ => &[],
    }
}

fn opt_int(t: &Table, key: &str) -> Option<V<u64>> {
    match t.get(key) {
        Some((Item::Int(v), line)) => Some(V { v: *v, line }),
        _ => None,
    }
}

fn int(t: &Table, key: &str) -> V<u64> {
    opt_int(t, key).unwrap_or(V { v: 0, line: t.line })
}

fn opt_str(t: &Table, key: &str) -> Option<V<String>> {
    match t.get(key) {
        Some((Item::Str(s), line)) => Some(V { v: s.clone(), line }),
        _ => None,
    }
}

fn string(t: &Table, key: &str) -> V<String> {
    opt_str(t, key).unwrap_or(V { v: String::new(), line: t.line })
}

fn boolean(t: &Table, key: &str) -> Option<V<bool>> {
    match t.get(key) {
        Some((Item::Bool(b), line)) => Some(V { v: *b, line }),
        _ => None,
    }
}

fn ints(t: &Table, key: &str) -> Option<V<Vec<u64>>> {
    match t.get(key) {
        Some((Item::IntArray(v), line)) => Some(V { v: v.clone(), line }),
        _ => None,
    }
}

fn when(t: &Table) -> Option<V<Vec<String>>> {
    match t.get("when") {
        Some((Item::Str(s), line)) => Some(V { v: vec![s.clone()], line }),
        Some((Item::StrArray(v), line)) => Some(V { v: v.clone(), line }),
        Some((_, line)) => Some(V { v: Vec::new(), line }),
        None => None,
    }
}

fn req(w: &Option<V<Vec<String>>>) -> u8 {
    w.as_ref().map_or(0, |w| w.v.iter().fold(0, |a, f| a | feature_bit(f).unwrap_or(UNKNOWN)))
}

fn shared(t: &Table) -> Shared {
    let w = when(t);
    let kind = string(t, "kind");
    Shared {
        line: t.line,
        req: req(&w),
        name: string(t, "name"),
        kind: V { v: if kind.v == "frame" { Kind::Frame } else { Kind::Endpoint }, line: kind.line },
        when: w,
        root_badges: ints(t, "root_badges"),
        root_va: opt_int(t, "root_va"),
        wipe_after: opt_str(t, "wipe_after"),
        wipe_va: opt_int(t, "wipe_va"),
    }
}

fn service(t: &Table) -> Service {
    let w = when(t);
    let sreq = req(&w);
    let role = string(t, "role");
    Service {
        line: t.line,
        req: sreq,
        name: string(t, "name"),
        role: V { v: if role.v == "vault" { Role::Vault } else { Role::Terminal }, line: role.line },
        when: w,
        slab: int(t, "slab_granules"),
        stack_va: int(t, "stack_va"),
        stack_size: int(t, "stack_size"),
        erase: boolean(t, "erase_on_retire").unwrap_or(V { v: false, line: t.line }),
        reseed: boolean(t, "reseed_on_restart"),
        grants: tables(t, "grant")
            .iter()
            .map(|g| {
                let gw = when(g);
                Grant {
                    line: g.line,
                    req: sreq | req(&gw),
                    slot: int(g, "slot"),
                    from: string(g, "from"),
                    rights: string(g, "rights"),
                    badge: opt_int(g, "badge"),
                    when: gw,
                }
            })
            .collect(),
        maps: tables(t, "map")
            .iter()
            .map(|m| {
                let mw = when(m);
                Map {
                    req: sreq | req(&mw),
                    frame: string(m, "frame"),
                    va: int(m, "va"),
                    access: string(m, "access"),
                    when: mw,
                }
            })
            .collect(),
    }
}
