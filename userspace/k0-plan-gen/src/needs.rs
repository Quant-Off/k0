//! 루트 태스크 코드가 계획 표에 기대는 것(`V-NEED`)과, 그보다 더 준 것(`V-EXTRA`)을 검사합니다.
//!
//! # Features
//! `root-task`의 `service.rs`는 생성된 `plan` 모듈의 상수를 이름으로 읽어 태스크
//! 코드가 쓰는 값과 컴파일 때 대조하고, 서비스 `terminal`과 `vault`를 그 이름과
//! 역할로 찾습니다. 태스크 코드는 받은 케이퍼빌리티의 권한과 매핑 방식에도 기댑니다
//! (터미널은 콘솔을 읽고, 볼트는 엔드포인트에서 받고 응답 프레임에 씀). 다른 규칙을
//! 다 통과한 구성이라도 이것이 어긋나면 rustc가 `service.rs`의 줄을 가리키며
//! 멈추거나, 빌드는 되지만 부팅한 뒤에 서비스가 일하지 못합니다. 이 모듈은 같은
//! 목록으로 먼저 확인해 구성 파일의 줄로 알립니다.
//!
//! 스키마 1에서 이 목록의 값은 태스크 코드가 정하므로 구성에서 바꿀 수 없습니다.
//! 목록의 값과 태스크 코드의 상수가 어긋나면 `service.rs`의 const assert가 저장소의
//! 구성 파일로 하는 빌드를 멈추므로, 그 어긋남은 CI가 잡습니다.
//!
//! `V-NEED`는 다른 규칙과 달리 지금 빌드하는 기능 조합 하나만 봅니다. 터미널만 있는
//! 구성은 볼트가 없는 이미지에서는 정상이고, 볼트가 든 이미지에서만 모자라기 때문입니다.
//! 목록과 `service.rs`가 읽는 이름, 그리고 이름마다 붙은 기능 조건이 어긋나면 호스트
//! 시험이 실패합니다.
//!
//! `V-EXTRA`는 켜진 기능과 무관하게 파일에 적힌 항목 전부를 봅니다. 역할마다 정해진
//! grant와 map, 그리고 공유 오브젝트 세 개가 스키마 1의 배선 전부이고, 그 밖의 항목이나
//! 그보다 센 권한은 격리 규칙을 지키더라도 거부합니다. 서비스를 이름이 아니라 역할로
//! 찾으므로 이름을 읽지 않는 빌드에서도 같은 답을 냅니다. 빠진 항목과, 슬롯과 배지와
//! 주소의 값은 여기서 보지 않습니다. 값은 `V-NEED`만 대조합니다.

use crate::emit::{consts, rights};
use crate::schema::{Doc, Kind, Role, Service};
use crate::{COMBOS, Diag, feature_list, on};

/// 터미널 기능 비트. `service.rs`는 이 기능이 켜졌을 때만 컴파일됨
pub(crate) const TERMINAL: u8 = 8;
/// 볼트 기능 비트
pub(crate) const VAULT: u8 = 1;

/// 상수를 만드는 항목입니다. 빠졌을 때 진단이 가리킬 줄을 고르는 데 씁니다.
#[derive(Clone, Copy)]
pub(crate) enum Owner {
    /// 이 이름의 서비스, 없으면 이 역할의 서비스
    Service(&'static str, Role),
    /// 이 이름의 공유 오브젝트, 없으면 목록이 이름을 부르지 않는 같은 종류의 공유 오브젝트
    Shared(&'static str, Kind),
}

/// 루트 태스크가 읽는 상수 하나와, 그것이 필요한 기능과, 태스크 코드가 정한 값입니다.
pub(crate) struct Need {
    pub name: &'static str,
    pub req: u8,
    pub owner: Owner,
    pub what: &'static str,
    pub want: u64,
}

const fn need(name: &'static str, req: u8, owner: Owner, what: &'static str, want: u64) -> Need {
    Need { name, req, owner, what, want }
}

const TERM: Owner = Owner::Service("terminal", Role::Terminal);
const VLT: Owner = Owner::Service("vault", Role::Vault);
const TV: u8 = TERMINAL | VAULT;

/// `service.rs`가 `plan::` 아래에서 읽는 상수 전부입니다(`PLAN` 자신은 언제나 생김).
pub(crate) const NEEDS: [Need; 14] = [
    need("TERMINAL_STACK_VA", TERMINAL, TERM, "service \"terminal\"", 0x52_0000),
    need("TERMINAL_STACK_SIZE", TERMINAL, TERM, "service \"terminal\"", 0x8000),
    need("TERMINAL_GRANT_CONSOLE_SLOT", TERMINAL, TERM, "a grant from \"console\" in service \"terminal\"", 1),
    need("TERMINAL_GRANT_VAULT_EP_SLOT", TV, TERM, "a grant from \"vault-ep\" in service \"terminal\"", 2),
    need(
        "TERMINAL_GRANT_VAULT_EP_BADGE",
        TV,
        TERM,
        "a grant from \"vault-ep\" in service \"terminal\"",
        0x0E_0000_0000_0000,
    ),
    need("TERMINAL_MAP_OP_RESP_VA", TV, TERM, "a map of frame \"op-resp\" in service \"terminal\"", 0x5C_0000),
    need("VAULT_STACK_VA", TV, VLT, "service \"vault\"", 0x52_0000),
    need("VAULT_STACK_SIZE", TV, VLT, "service \"vault\"", 0x8000),
    need("VAULT_GRANT_VAULT_EP_SLOT", TV, VLT, "a grant from \"vault-ep\" in service \"vault\"", 1),
    need("VAULT_MAP_ADMIN_REQ_VA", TV, VLT, "a map of frame \"admin-req\" in service \"vault\"", 0x54_0000),
    need("VAULT_MAP_OP_RESP_VA", TV, VLT, "a map of frame \"op-resp\" in service \"vault\"", 0x59_0000),
    need(
        "VAULT_EP_ROOT_BADGE_0",
        TV,
        Owner::Shared("vault-ep", Kind::Endpoint),
        "shared endpoint \"vault-ep\" with root_badges",
        0xAD_0000_0000_0000,
    ),
    need("ADMIN_REQ_ROOT_VA", TV, Owner::Shared("admin-req", Kind::Frame), "shared frame \"admin-req\" with root_va", 0x201E_0000),
    need("OP_RESP_WIPE_VA", TV, Owner::Shared("op-resp", Kind::Frame), "shared frame \"op-resp\" with wipe_va", 0x201E_4000),
];

/// 태스크 코드가 기대는 권한(grant)이나 매핑 방식(map) 하나입니다.
///
/// 이 목록이 스키마 1에서 서비스가 받을 수 있는 grant와 map 전부이기도 합니다.
pub(crate) struct Mode {
    /// 서비스의 이름이자 역할의 이름
    pub service: &'static str,
    /// true면 grant의 `from`, false면 map의 `frame`
    pub grant: bool,
    pub item: &'static str,
    pub req: u8,
    pub want: &'static str,
    /// 태스크 코드가 그것으로 하는 일
    why: &'static str,
}

pub(crate) const MODES: [Mode; 6] = [
    Mode {
        service: "terminal",
        grant: true,
        item: "console",
        req: TERMINAL,
        want: "RW",
        why: "the terminal reads input and prints",
    },
    Mode {
        service: "terminal",
        grant: true,
        item: "vault-ep",
        req: TV,
        want: "W",
        why: "the terminal only calls the vault",
    },
    Mode {
        service: "vault",
        grant: true,
        item: "vault-ep",
        req: TV,
        want: "R",
        why: "the vault receives on it",
    },
    Mode {
        service: "terminal",
        grant: false,
        item: "op-resp",
        req: TV,
        want: "ro",
        why: "the vault writes it and the terminal only reads it",
    },
    Mode {
        service: "vault",
        grant: false,
        item: "op-resp",
        req: TV,
        want: "rw",
        why: "the vault writes the operator response there",
    },
    Mode {
        service: "vault",
        grant: false,
        item: "admin-req",
        req: TV,
        want: "ro",
        why: "the root writes it and the vault only reads it",
    },
];

/// 스키마 1의 배선에 있는 공유 오브젝트 하나입니다. 셋 모두 볼트가 든 이미지에만 있습니다.
pub(crate) struct Object {
    pub name: &'static str,
    pub kind: Kind,
    /// 루트가 자기 몫으로 만드는 배지 사본의 수
    pub root_badges: usize,
    /// 루트가 이 프레임을 매핑해 쓰는지
    pub root_va: bool,
}

pub(crate) const OBJECTS: [Object; 3] = [
    Object { name: "vault-ep", kind: Kind::Endpoint, root_badges: 1, root_va: false },
    Object { name: "op-resp", kind: Kind::Frame, root_badges: 0, root_va: false },
    Object { name: "admin-req", kind: Kind::Frame, root_badges: 0, root_va: true },
];

/// 루트 태스크가 이름으로 찾는 서비스와 그 서비스가 맡아야 하는 역할입니다.
const NAMED: [(&str, Role, u8); 2] = [("terminal", Role::Terminal, TERMINAL), ("vault", Role::Vault, TV)];

fn role_name(r: Role) -> &'static str {
    match r {
        Role::Terminal => "terminal",
        Role::Vault => "vault",
    }
}

fn active<'a>(doc: &'a Doc, bits: u8) -> impl Iterator<Item = &'a Service> {
    doc.services.iter().filter(move |s| on(s.req, bits))
}

/// 빠진 상수의 진단이 가리킬 줄을 줍니다. 그 이름의 항목, 서비스라면 다음으로
/// 그 역할의 서비스의 표 머리 줄이고, 아무것도 없으면 1번 줄입니다.
fn line_of(doc: &Doc, bits: u8, owner: Owner) -> u32 {
    match owner {
        Owner::Service(name, role) => active(doc, bits)
            .find(|s| s.name.v == name)
            .or_else(|| active(doc, bits).find(|s| s.role.v == role))
            .map_or(1, |s| s.line),
        Owner::Shared(name, kind) => {
            let listed = |n: &str| NEEDS.iter().any(|x| matches!(x.owner, Owner::Shared(m, _) if m == n));
            let shared = || doc.shared.iter().filter(|s| on(s.req, bits));
            shared()
                .find(|s| s.name.v == name)
                .or_else(|| shared().find(|s| s.kind.v == kind && !listed(&s.name.v)))
                .map_or(1, |s| s.line)
        }
    }
}

fn show(v: u64, hex: bool) -> String {
    if hex { format!("{v:#x}") } else { v.to_string() }
}

/// 볼트가 든 이미지에만 있어야 하는 항목이 볼트가 없는 기능 조합에서도 살아 있는지 봅니다.
fn outside_vault(req: u8) -> bool {
    COMBOS.iter().any(|&b| on(req, b) && !on(VAULT, b))
}

/// 매핑 방식을 권한 비트로 바꿉니다. 다른 규칙이 `ro`와 `rw`만 남겼습니다.
fn access_bits(a: &str) -> u64 {
    if a == "rw" { 3 } else { 1 }
}

/// 파일에 적힌 grant와 map과 공유 오브젝트 가운데 스키마 1의 배선 밖에 있는 것을 모읍니다.
///
/// `when`은 켜진 기능과 무관하게 전부 봅니다. 터미널 기능이 없는 조합은 서비스를 만들지
/// 않으므로 따지지 않고, 볼트에 딸린 항목이 볼트가 없는 조합에 남는 것만 거부합니다.
/// 항목과 그 수와 권한만 보고, 슬롯과 배지와 주소의 값은 보지 않습니다.
///
/// 진단마다 붙은 값은 `V-NEED`가 같은 줄에서 같은 잘못을 말할 수 있는지입니다. 권한과
/// 매핑 방식만 그렇습니다.
fn extras(doc: &Doc) -> Vec<(Diag, bool)> {
    let mut out = Vec::new();
    let mut push = |line: u32, message: String, shared_with_need: bool| {
        out.push((Diag { line, rule: "V-EXTRA", message }, shared_with_need));
    };
    for s in &doc.services {
        let role = role_name(s.role.v);
        let grants = s.grants.iter().map(|g| (true, &g.from, &g.rights, rights(&g.rights.v), g.req));
        let maps = s.maps.iter().map(|m| (false, &m.frame, &m.access, access_bits(&m.access.v), m.req));
        for (grant, item, mode, have, req) in grants.chain(maps) {
            let what = if grant { "grant from" } else { "map of" };
            let ctx = format!("service \"{}\": {what} \"{}\"", s.name.v, item.v);
            let listed = MODES.iter().find(|m| m.service == role && m.grant == grant && m.item == item.v);
            let Some(m) = listed else {
                push(item.line, format!("{ctx} is not in the wiring of schema 1 for role {role}"), false);
                continue;
            };
            let most = if grant { rights(m.want) } else { access_bits(m.want) };
            if have & !most != 0 {
                let key = if grant { "rights" } else { "access" };
                push(mode.line, format!("{ctx} has {key} \"{}\", schema 1 allows \"{}\"", mode.v, m.want), true);
            }
            if on(VAULT, m.req) && outside_vault(req) {
                let msg = format!("{ctx} belongs only in images with the vault, it needs when = \"vault\"");
                push(item.line, msg, false);
            }
        }
    }
    for sh in &doc.shared {
        let ctx = format!("shared \"{}\"", sh.name.v);
        let Some(o) = OBJECTS.iter().find(|o| o.name == sh.name.v && o.kind == sh.kind.v) else {
            let kind = if sh.kind.v == Kind::Frame { "frame" } else { "endpoint" };
            push(sh.name.line, format!("{ctx} of kind {kind} is not in the wiring of schema 1"), false);
            continue;
        };
        if let Some(rb) = sh.root_badges.as_ref().filter(|rb| rb.v.len() > o.root_badges) {
            let msg = format!("{ctx} has {} root badges, schema 1 allows {}", rb.v.len(), o.root_badges);
            push(rb.line, msg, false);
        }
        if let Some(v) = sh.root_va.as_ref().filter(|_| !o.root_va) {
            push(v.line, format!("{ctx} has root_va, the root does not map it in schema 1"), false);
        }
        if outside_vault(sh.req) {
            let msg = format!("{ctx} belongs only in images with the vault, it needs when = \"vault\"");
            push(sh.name.line, msg, false);
        }
    }
    out
}

/// 지금 빌드하는 기능 조합에서 루트 태스크가 기대는 것이 전부 맞는지, 그리고 파일에
/// 스키마 1의 배선 밖의 것이 없는지 검사합니다.
///
/// # Arguments
/// `doc` - 다른 규칙을 모두 통과한 모형
/// `bits` - 함의를 적용한 지금의 기능 비트, `V-NEED`에만 쓰임
///
/// # Errors
/// 빠지거나 값이 다른 상수, 권한이나 매핑 방식이 다른 항목, 역할이 어긋난
/// 서비스마다 `V-NEED` 진단 하나를, 배선 밖의 항목마다 `V-EXTRA` 진단 하나를 줄
/// 순서로 돌려줍니다. 권한이나 매핑 방식 하나를 둘 다 거부하면 `V-NEED`만 남깁니다.
pub(crate) fn check(doc: &Doc, bits: u8) -> Result<(), Vec<Diag>> {
    let made = consts(doc, bits);
    let features = feature_list(bits);
    let mut out = Vec::new();
    let mut push = |line: u32, message: String| {
        out.push(Diag { line, rule: "V-NEED", message: format!("{message} (features: {features})") });
    };
    for need in NEEDS.iter().filter(|n| on(n.req, bits)) {
        match made.iter().find(|c| c.name == need.name) {
            None => push(
                line_of(doc, bits, need.owner),
                format!("the root task needs {} (constant {})", need.what, need.name),
            ),
            Some(c) if c.value != need.want => push(
                c.line,
                format!(
                    "the root task needs {} = {}, found {}",
                    need.name,
                    show(need.want, c.hex),
                    show(c.value, c.hex)
                ),
            ),
            Some(_) => {}
        }
    }
    for m in MODES.iter().filter(|m| on(m.req, bits)) {
        let Some(s) = active(doc, bits).find(|s| s.name.v == m.service) else {
            continue;
        };
        let found = if m.grant {
            s.grants.iter().filter(|g| on(g.req, bits)).find(|g| g.from.v == m.item).map(|g| &g.rights)
        } else {
            s.maps.iter().filter(|x| on(x.req, bits)).find(|x| x.frame.v == m.item).map(|x| &x.access)
        };
        if let Some(v) = found.filter(|v| v.v != m.want) {
            let (key, kind) = if m.grant { ("rights", "grant from") } else { ("access", "map of") };
            push(
                v.line,
                format!(
                    "the root task needs {key} = \"{}\" for the {kind} \"{}\" in service \"{}\" ({}), found \"{}\"",
                    m.want, m.item, m.service, m.why, v.v
                ),
            );
        }
    }
    for (name, role, req) in NAMED {
        if !on(req, bits) {
            continue;
        }
        if let Some(s) = active(doc, bits).find(|s| s.name.v == name && s.role.v != role) {
            push(
                s.name.line,
                format!(
                    "the root task reads service \"{name}\" as role {}, found role {}",
                    role_name(role),
                    role_name(s.role.v)
                ),
            );
        }
    }
    let more: Vec<Diag> = extras(doc)
        .into_iter()
        .filter(|(e, shared_with_need)| !shared_with_need || !out.iter().any(|d| d.line == e.line))
        .map(|(e, _)| e)
        .collect();
    out.extend(more);
    out.sort_by(|a, b| (a.line, &a.message).cmp(&(b.line, &b.message)));
    out.dedup();
    if out.is_empty() { Ok(()) } else { Err(out) }
}
