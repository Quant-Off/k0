//! 루트 태스크 코드가 계획 표에 기대는 것(`V-NEED`)을 검사합니다.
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
//! 다른 규칙과 달리 지금 빌드하는 기능 조합 하나만 봅니다. 터미널만 있는 구성은
//! 볼트가 없는 이미지에서는 정상이고, 볼트가 든 이미지에서만 모자라기 때문입니다.
//! 목록과 `service.rs`가 읽는 이름, 그리고 이름마다 붙은 기능 조건이 어긋나면 호스트
//! 시험이 실패합니다.

use crate::emit::consts;
use crate::schema::{Doc, Kind, Role, Service};
use crate::{Diag, feature_list, on};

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
struct Mode {
    service: &'static str,
    /// true면 grant의 `from`, false면 map의 `frame`
    grant: bool,
    item: &'static str,
    req: u8,
    want: &'static str,
    /// 태스크 코드가 그것으로 하는 일
    why: &'static str,
}

const MODES: [Mode; 6] = [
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

/// 지금 빌드하는 기능 조합에서 루트 태스크가 기대는 것이 전부 맞는지 검사합니다.
///
/// # Arguments
/// `doc` - 다른 규칙을 모두 통과한 모형
/// `bits` - 함의를 적용한 지금의 기능 비트
///
/// # Errors
/// 빠지거나 값이 다른 상수, 권한이나 매핑 방식이 다른 항목, 역할이 어긋난
/// 서비스마다 `V-NEED` 진단 하나를 줄 순서로 돌려줍니다.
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
    out.sort_by(|a, b| (a.line, &a.message).cmp(&(b.line, &b.message)));
    out.dedup();
    if out.is_empty() { Ok(()) } else { Err(out) }
}
