//! 루트 태스크가 서비스를 배선하는 계획 표와 그 표를 시스템 콜로 옮기는 해석기 크레이트입니다.
//!
//! # Features
//! 통합하는 사람이 `system.toml`에 적은 배선을 빌드 때 `k0-plan-gen`이 검사해
//! 이 크레이트의 타입으로 된 리터럴([Plan])로 만듭니다. 표에는 데이터만 있고
//! 제어 흐름은 없습니다. 표를 읽어 오브젝트를 만들고 케이퍼빌리티를 나눠 주는
//! 것은 손으로 쓴 고정 해석기([shared], [build], [release])입니다. 해석기는
//! 바깥과 [Host] 트레이트로만 이어지므로, 루트 태스크는 진짜 시스템 콜로 같은
//! 함수를 돌리고 호스트에서는 모형으로 시스템 콜의 순서를 그대로 시험합니다.
//! 할당도 포인터도 `unsafe`도 없고, 표는 고정 용량의 배열만 담습니다.
//!
//! 표는 빌드의 산출물이지만 믿지 않습니다. 루트 태스크는 부팅 때
//! [Plan::check]로 버전, 목록 길이, 역할과 고정 값, 슬롯, 권한, 참조, VA 구간,
//! 슬랩 예산을 실제 그래뉼로 다시 확인한 뒤에만 표를 씁니다. 해석기도 부여하는
//! 원본이 엔드포인트인지 한 번 더 봅니다.
//!
//! # Examples
//! ```rust,ignore
//! PLAN.check(frame_size)?;
//! let objs = k0_plan::shared(&PLAN, ut, &mut host)?;
//! let (tcb, cnode) = k0_plan::build(&PLAN, 0, slab, &objs, &mut host)?;
//! k0_plan::release(&PLAN, 0, &objs, &mut host)?;
//! ```
//!
//! # Errors
//! 실패는 단계 이름([Step])으로 돌려줍니다. 호출 하나가 실패하면 그 뒤로는
//! 어떤 호출도 하지 않고 곧바로 돌아옵니다.

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

// 생성된 표의 `k0_plan::` 경로가 이 크레이트 안의 시험에서도 풀리게 함
extern crate self as k0_plan;

use k0_abi::bootinfo::slot;
use k0_abi::{err, obj, perm, rights};

#[cfg(test)]
mod tests;

/// 이 크레이트가 읽는 표의 스키마 버전
pub const VERSION: u32 = 1;
/// 목록마다의 용량(k0-plan-gen의 V-CAP 상한과 같음)
pub const MAX_SERVICES: usize = 4;
pub const MAX_SHARED: usize = 8;
pub const MAX_GRANTS: usize = 8;
pub const MAX_MAPS: usize = 4;
pub const MAX_BACKOFF: usize = 8;

/// 표의 VA가 맞춰야 하는 정렬과, 매핑 하나가 차지한다고 보는 크기
const PAGE: u64 = 0x4000;
/// 서비스 주소 공간에서 표가 쓰는 구간. 이미지 창(0x40_0000부터 1 MiB) 위이고,
/// make_aspace의 테이블 셋이 덮는 블록 안(4 KiB 그래뉼의 최하위 테이블이 덮는
/// 2 MiB가 좁은 쪽)
const SERVICE_VA: (u64, u64) = (0x50_0000, 0x60_0000);
/// 루트 주소 공간에서 표가 쓰는 구간. 시험 VA 구역(테이블이 깔린 2 MiB)의
/// 끝부분이고 다른 자가 검증은 이 아래만 씀
const ROOT_VA: (u64, u64) = (0x201E_0000, 0x2020_0000);
/// 감독 값의 범위
const BACKOFF_MAX: u32 = 1_000_000;
const TICKS_MAX: u32 = 1000;
/// 슬랩 하나의 상한(그래뉼 수)
const SLAB_MAX: u8 = 64;

/// 실패한 단계의 이름입니다. 루트 태스크는 이것을 실패 줄에 그대로 씁니다.
pub type Step = &'static str;

/// 고정 용량 목록을 담는 구조체입니다.
///
/// 필드는 감춰 두고 [List::new]로만 만듭니다. 용량을 넘는 목록은 상수 문맥에서
/// 컴파일 오류가 됩니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct List<T: Copy, const CAP: usize> {
    items: [T; CAP],
    len: u8,
}

impl<T: Copy, const CAP: usize> List<T, CAP> {
    /// `items`를 옮기고 남은 자리를 `fill`로 채우는 함수입니다.
    ///
    /// # Arguments
    /// `items` - 목록의 원소, 용량 이하
    /// `fill` - 빈 자리에 둘 값
    pub const fn new<const N: usize>(items: [T; N], fill: T) -> Self {
        assert!(N <= CAP && CAP <= 255);
        let mut out = [fill; CAP];
        let mut i = 0;
        while i < N {
            out[i] = items[i];
            i += 1;
        }
        List { items: out, len: N as u8 }
    }

    /// 들어 있는 원소들을 주는 함수입니다.
    pub fn as_slice(&self) -> &[T] {
        &self.items[..(self.len as usize).min(CAP)]
    }

    /// 원소 수를 주는 함수입니다.
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// 원소 수가 용량 안인지 보는 함수입니다.
    const fn fits(&self) -> bool {
        self.len as usize <= CAP
    }
}

/// 슬랩 밖에 만드는 오브젝트의 종류를 나타내는 열거형입니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Endpoint,
    Frame,
}

/// 서비스의 역할을 나타내는 열거형입니다. 진입점과 감독자의 `Id`를 정합니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Terminal,
    Vault,
}

/// 부여하는 케이퍼빌리티의 원본을 나타내는 열거형입니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// 루트의 Console 케이퍼빌리티(bootinfo의 콘솔 슬롯)
    Console,
    /// `Plan::shared`의 번호(엔드포인트)
    Shared(u8),
}

/// 슬랩 밖에 부팅당 한 번 만드는 오브젝트 하나를 담는 구조체입니다.
///
/// 서비스를 다시 만들어도 남으므로 다른 서비스의 배선이 바뀌지 않습니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shared {
    pub kind: Kind,
    /// 루트가 부팅 내내 이 프레임을 쓰기 가능으로 매핑하는 VA, 0이면 없음
    pub root_va: u64,
    /// `Plan::services`의 번호. 그 서비스를 회수한 뒤 프레임을 지움
    pub wipe_after: Option<u8>,
    /// 지울 때 루트가 잠깐 매핑하는 VA, `wipe_after`가 없으면 0
    pub wipe_va: u64,
}

impl Shared {
    pub const NONE: Self = Shared { kind: Kind::Endpoint, root_va: 0, wipe_after: None, wipe_va: 0 };
}

/// 서비스 CNode에 넣는 케이퍼빌리티 하나를 담는 구조체입니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub slot: u8,
    pub from: Source,
    /// 남길 권한(`k0_abi::rights`의 비트)
    pub rights: u8,
    pub badge: u64,
}

impl Grant {
    pub const NONE: Self = Grant { slot: 0, from: Source::Console, rights: 0, badge: 0 };
}

/// 서비스 주소 공간에 매핑하는 공유 프레임 하나를 담는 구조체입니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Map {
    /// `Plan::shared`의 번호(프레임)
    pub frame: u8,
    pub va: u64,
    /// 쓰기 가능이면 원본으로, 아니면 읽기 전용 사본으로 매핑함
    pub write: bool,
}

impl Map {
    pub const NONE: Self = Map { frame: 0, va: 0, write: false };
}

/// 서비스 하나를 담는 구조체입니다.
///
/// 주소 공간, 테이블, 스택, CNode, TCB는 전부 그 서비스의 슬랩에서 나옵니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Service {
    pub role: Role,
    /// untyped에서 잘라 낼 슬랩의 그래뉼 수
    pub slab_granules: u8,
    pub stack_va: u64,
    pub stack_size: u64,
    /// 회수할 때 슬랩 전체를 프레임으로 다시 만들어 지움
    pub erase_on_retire: bool,
    /// 다시 만든 서비스가 부트 시드를 받음(스키마 1에서는 언제나 거짓)
    pub reseed_on_restart: bool,
    pub grants: List<Grant, MAX_GRANTS>,
    pub maps: List<Map, MAX_MAPS>,
}

impl Service {
    pub const NONE: Self = Service {
        role: Role::Terminal,
        slab_granules: 0,
        stack_va: 0,
        stack_size: 0,
        erase_on_retire: false,
        reseed_on_restart: false,
        grants: List::new([], Grant::NONE),
        maps: List::new([], Map::NONE),
    };
}

/// 감독의 한도와 폴 주기를 담는 구조체입니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Supervise {
    /// k번째로 다시 띄우기 전에 기다리는 폴 수, 길이가 부팅당 횟수 상한
    pub backoff: List<u32, MAX_BACKOFF>,
    /// 감독자의 줄에 적는 폴 한 주기의 틱 수
    pub period_ticks: u32,
    /// 루트가 폴 사이에 기다리는 틱 수
    pub poll_wait_ticks: u32,
    /// 터미널이 완전히 내려가면 살아 있는 볼트도 내리고 지움(언제나 참)
    pub vault_follows_terminal: bool,
}

/// 계획 표 전체를 담는 구조체입니다. 포인터가 없어 정적 데이터 하나에 다 듭니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub version: u32,
    pub supervise: Supervise,
    pub shared: List<Shared, MAX_SHARED>,
    pub services: List<Service, MAX_SERVICES>,
}

/// 해석기가 부르는 시스템 콜을 나타내는 트레이트입니다.
///
/// 루트 태스크가 진짜 시스템 콜로 구현하고, 시험은 부른 순서를 기록하는
/// 모형으로 구현합니다. 슬롯을 내주는 호출은 실패하면 음수 에러를 줍니다.
pub trait Host {
    /// 새 슬롯에 `kind` 오브젝트를 만들어 그 슬롯을 주는 함수
    fn retype(&mut self, ut: u64, kind: u64) -> i64;
    /// 루트 CNode의 새 슬롯으로 복사해 그 슬롯을 주는 함수
    fn copy_here(&mut self, src: i64, rights: u64, badge: u64) -> i64;
    /// 루트 CNode의 다음 빈 슬롯 번호를 주는 함수
    fn alloc_slot(&mut self) -> u64;
    /// 루트 자신의 주소 공간에 쓰기 가능으로 매핑하는 함수
    fn map_root(&mut self, cap: i64, va: u64) -> i64;
    /// 슬랩에서 주소 공간과 그 안의 스택을 만들어 주소 공간 슬롯을 주는 함수
    fn space(&mut self, slab: u64, stack_va: u64, stack_size: u64) -> i64;
    /// 다른 주소 공간에 매핑하는 함수
    fn map_into(&mut self, cap: i64, va: u64, perm: u64, aspace: i64) -> i64;
    /// 다른 CNode의 정해진 슬롯으로 권한을 줄이고 배지를 붙여 복사하는 함수
    fn cap_copy(&mut self, src: i64, cnode: i64, index: u64, rights: u64, badge: u64) -> i64;
    /// 태스크를 구성하는 함수. 진입점과 인자는 구현하는 쪽이 정함
    fn configure(&mut self, tcb: i64, stack_top: u64, aspace: i64, cnode: i64) -> i64;
    /// 케이퍼빌리티의 매핑을 떼는 함수
    fn unmap(&mut self, cap: i64) -> i64;
    /// 프레임 하나를 루트에 잠깐 매핑해 지우고 떼는 함수
    fn wipe(&mut self, cap: i64, va: u64) -> bool;
}

/// 슬랩 밖에 부팅당 한 번 만든 케이퍼빌리티들을 담는 구조체입니다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Objects {
    /// 공유 오브젝트마다의 원본
    pub cap: [i64; MAX_SHARED],
    /// (서비스, 매핑)마다 그 매핑에 쓰는 케이퍼빌리티. 읽기 전용이면 사본
    pub view: [[i64; MAX_MAPS]; MAX_SERVICES],
    /// 소거용 슬롯 구간의 처음(슬랩의 그래뉼 수 + 1개), 지울 서비스가 없으면 0
    pub scrub: u64,
}

/// 조건이 거짓이면 그 단계로 실패하는 함수입니다.
fn need(ok: bool, step: Step) -> Result<(), Step> {
    if ok { Ok(()) } else { Err(step) }
}

/// `[va, va + len)`이 정렬돼 있고 구간 안인지 보는 함수입니다.
fn inside(va: u64, len: u64, (lo, hi): (u64, u64)) -> bool {
    va % PAGE == 0 && va >= lo && va.checked_add(len).is_some_and(|end| end <= hi)
}

impl Plan {
    /// 표를 부팅 때 실제 그래뉼로 다시 확인하는 함수입니다.
    ///
    /// 생성기의 검사를 믿지 않고 해석기가 기대는 것을 값싸게 다시 봅니다.
    ///
    /// # Arguments
    /// `frame_size` - 이 부팅의 그래뉼 크기
    ///
    /// # Errors
    /// 처음 어긋난 항목의 단계 이름
    pub fn check(&self, frame_size: u64) -> Result<(), Step> {
        let sup = &self.supervise;
        let shared = self.shared.as_slice();
        let services = self.services.as_slice();
        need(
            self.version == VERSION
                && frame_size.is_power_of_two()
                && frame_size >= 4096
                && self.shared.fits()
                && self.services.fits()
                && sup.backoff.fits(),
            "plan version",
        )?;
        need(
            sup.vault_follows_terminal
                && sup.backoff.as_slice().iter().all(|&b| b <= BACKOFF_MAX)
                && (1..=TICKS_MAX).contains(&sup.period_ticks)
                && (1..=TICKS_MAX).contains(&sup.poll_wait_ticks),
            "plan supervise",
        )?;
        need(
            match services {
                [t] => t.role == Role::Terminal,
                [t, v] => t.role == Role::Terminal && v.role == Role::Vault,
                _ => false,
            },
            "plan services",
        )?;
        let cnode_slots = frame_size / 64;
        for s in services {
            need(s.erase_on_retire == (s.role == Role::Vault) && !s.reseed_on_restart, "plan pins")?;
            need(
                s.stack_size != 0 && s.stack_size % PAGE == 0 && inside(s.stack_va, s.stack_size, SERVICE_VA),
                "plan stack",
            )?;
            // 주소 공간, 테이블 셋, 스택, CNode, TCB
            need(
                s.slab_granules <= SLAB_MAX && 6 + s.stack_size.div_ceil(frame_size) <= u64::from(s.slab_granules),
                "plan slab",
            )?;
            let grants = s.grants.as_slice();
            for (i, g) in grants.iter().enumerate() {
                let fine = match g.from {
                    Source::Console => g.rights != 0 && u64::from(g.rights) & !(rights::R | rights::W) == 0 && g.badge == 0,
                    Source::Shared(e) => {
                        shared.get(usize::from(e)).is_some_and(|o| o.kind == Kind::Endpoint)
                            && match u64::from(g.rights) {
                                rights::R => g.badge == 0,
                                rights::W => g.badge != 0,
                                _ => false,
                            }
                    }
                };
                need(
                    fine && g.slot != 0
                        && u64::from(g.slot) < cnode_slots
                        && grants[..i].iter().all(|h| h.slot != g.slot && h.from != g.from),
                    "plan grant",
                )?;
            }
            let maps = s.maps.as_slice();
            for (i, m) in maps.iter().enumerate() {
                need(
                    shared.get(usize::from(m.frame)).is_some_and(|o| o.kind == Kind::Frame)
                        && inside(m.va, PAGE, SERVICE_VA)
                        && (m.va + PAGE <= s.stack_va || m.va >= s.stack_va + s.stack_size)
                        && maps[..i].iter().all(|h| h.va != m.va && h.frame != m.frame),
                    "plan map",
                )?;
            }
        }
        for (f, o) in shared.iter().enumerate() {
            // 프레임마다 쓰는 쪽은 많아야 하나(쓰기 가능한 매핑, 루트의 매핑)
            let writers = services
                .iter()
                .flat_map(|s| s.maps.as_slice())
                .filter(|m| m.write && usize::from(m.frame) == f)
                .count()
                + usize::from(o.root_va != 0);
            let wiper = o.wipe_after.and_then(|w| services.get(usize::from(w)));
            need(
                match o.kind {
                    Kind::Endpoint => *o == Shared::NONE,
                    Kind::Frame => {
                        writers <= 1
                            && (o.root_va == 0 || inside(o.root_va, PAGE, ROOT_VA))
                            && match (o.wipe_after, wiper) {
                                (None, _) => o.wipe_va == 0,
                                (Some(_), Some(s)) => {
                                    inside(o.wipe_va, PAGE, ROOT_VA)
                                        && s.maps.as_slice().iter().any(|m| m.write && usize::from(m.frame) == f)
                                }
                                (Some(_), None) => false,
                            }
                    }
                },
                "plan shared",
            )?;
        }
        Ok(())
    }

    /// 역할이 `role`인 서비스의 번호를 주는 함수입니다.
    pub fn has(&self, role: Role) -> Option<usize> {
        self.services.as_slice().iter().position(|s| s.role == role)
    }
}

/// 슬랩 밖의 오브젝트를 만들고 소거용 슬롯을 잡는 함수입니다. 부팅당 한 번 부릅니다.
///
/// 공유 오브젝트를 차례로 만들고, 프레임마다 읽기 전용으로 보는 매핑의 사본을
/// 만들고(쓰기 가능한 매핑은 원본을 씀), 루트가 쓰는 프레임을 루트에 매핑한
/// 뒤, 지우는 서비스가 있으면 그 슬랩의 그래뉼 수 + 1개의 이어진 슬롯을 잡습니다.
///
/// # Arguments
/// `plan` - 확인을 마친 표
/// `ut` - 오브젝트를 만들 untyped
/// `host` - 시스템 콜
///
/// # Errors
/// 처음 실패한 호출의 단계 이름
pub fn shared(plan: &Plan, ut: u64, host: &mut impl Host) -> Result<Objects, Step> {
    let mut o = Objects { cap: [0; MAX_SHARED], view: [[0; MAX_MAPS]; MAX_SERVICES], scrub: 0 };
    let shared = plan.shared.as_slice();
    let services = plan.services.as_slice();
    for (cap, s) in o.cap.iter_mut().zip(shared) {
        let kind = match s.kind {
            Kind::Endpoint => obj::ENDPOINT,
            Kind::Frame => obj::FRAME,
        };
        *cap = host.retype(ut, kind);
        need(*cap > 0, "service shared objects")?;
    }
    for (f, s) in shared.iter().enumerate() {
        if s.kind != Kind::Frame {
            continue;
        }
        let cap = o.cap[f];
        for (views, svc) in o.view.iter_mut().zip(services) {
            for (view, m) in views.iter_mut().zip(svc.maps.as_slice()) {
                if usize::from(m.frame) != f {
                    continue;
                }
                *view = if m.write { cap } else { host.copy_here(cap, rights::R, 0) };
                need(*view > 0, "service read only copies")?;
            }
        }
    }
    for (&cap, s) in o.cap.iter().zip(shared) {
        if s.kind == Kind::Frame && s.root_va != 0 {
            need(host.map_root(cap, s.root_va) == 0, "service admin frame")?;
        }
    }
    if let Some(s) = services.iter().find(|s| s.erase_on_retire) {
        o.scrub = host.alloc_slot();
        need(o.scrub != 0, "service scrub slots")?;
        for i in 1..=u64::from(s.slab_granules) {
            need(host.alloc_slot() == o.scrub.wrapping_add(i), "service scrub slots")?;
        }
    }
    Ok(o)
}

/// 서비스 하나를 그 슬랩에 만들어 구성까지 하는 함수입니다. (TCB, CNode)를 줍니다.
///
/// 주소 공간과 스택, 공유 프레임의 매핑(읽기 전용 사본으로는 쓰기 가능한
/// 매핑이 거부되는지 먼저 확인), CNode와 그 안의 케이퍼빌리티, TCB의 순서로
/// 만듭니다. 재개는 부른 쪽이 마지막 단계로 합니다. 같은 표로는 언제나 같은
/// 수의 슬롯을 같은 순서로 쓰므로 같은 슬롯 구간에서 다시 돌릴 수 있습니다.
///
/// # Arguments
/// `plan` - 확인을 마친 표
/// `svc` - 서비스 번호
/// `slab` - 그 서비스의 슬랩
/// `o` - [shared]가 만든 것
/// `host` - 시스템 콜
///
/// # Errors
/// 처음 실패한 호출의 단계 이름
pub fn build(plan: &Plan, svc: usize, slab: u64, o: &Objects, host: &mut impl Host) -> Result<(i64, i64), Step> {
    let (Some(s), Some(views)) = (plan.services.as_slice().get(svc), o.view.get(svc)) else {
        return Err("service plan");
    };
    let top = s.stack_va.checked_add(s.stack_size).ok_or("service stack")?;
    let aspace = host.space(slab, s.stack_va, s.stack_size);
    need(aspace > 0, "service stack")?;
    for (m, &view) in s.maps.as_slice().iter().zip(views) {
        if m.write {
            need(host.map_into(view, m.va, perm::RW, aspace) == 0, "service frame")?;
        } else {
            need(host.map_into(view, m.va, perm::RW, aspace) == err::NO_RIGHTS, "service view is read only")?;
            need(host.map_into(view, m.va, perm::RO, aspace) == 0, "service view")?;
        }
    }
    let cnode = host.retype(slab, obj::CNODE);
    need(cnode > 0, "service cnode")?;
    for g in s.grants.as_slice() {
        let src = match g.from {
            Source::Console => slot::CONSOLE as i64,
            // 부여해도 되는 공유 오브젝트는 엔드포인트뿐임
            Source::Shared(e) => match (plan.shared.as_slice().get(usize::from(e)), o.cap.get(usize::from(e))) {
                (Some(sh), Some(&cap)) if sh.kind == Kind::Endpoint => cap,
                _ => return Err("service grant"),
            },
        };
        need(
            host.cap_copy(src, cnode, u64::from(g.slot), u64::from(g.rights), g.badge) == 0,
            "service grant",
        )?;
    }
    let tcb = host.retype(slab, obj::TCB);
    need(tcb > 0 && host.configure(tcb, top, aspace, cnode) == 0, "service task")?;
    Ok((tcb, cnode))
}

/// 회수한 서비스의 슬랩 밖 흔적을 걷는 함수입니다.
///
/// 슬랩 회수, 소거, 슬롯 비우기는 부른 쪽이 먼저 합니다. 여기서는 그 서비스의
/// 매핑에 쓴 케이퍼빌리티에 남은 낡은 매핑 기록을 떼고, 그 서비스가 쓰던
/// 프레임 가운데 회수 뒤에 지우라고 적힌 것을 지웁니다.
///
/// # Arguments
/// `plan` - 확인을 마친 표
/// `svc` - 서비스 번호
/// `o` - [shared]가 만든 것
/// `host` - 시스템 콜
///
/// # Errors
/// 처음 실패한 호출의 단계 이름
pub fn release(plan: &Plan, svc: usize, o: &Objects, host: &mut impl Host) -> Result<(), Step> {
    let (Some(s), Some(views)) = (plan.services.as_slice().get(svc), o.view.get(svc)) else {
        return Err("retire view");
    };
    for &view in views.iter().take(s.maps.as_slice().len()) {
        need(host.unmap(view) == 0, "retire view")?;
    }
    for (&cap, sh) in o.cap.iter().zip(plan.shared.as_slice()) {
        if sh.kind == Kind::Frame && sh.wipe_after.map(usize::from) == Some(svc) {
            need(host.wipe(cap, sh.wipe_va), "clear response")?;
        }
    }
    Ok(())
}
