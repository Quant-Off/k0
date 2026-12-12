use super::*;

use k0_abi::bootinfo::slot;
use k0_abi::{err, obj, perm, rights};

// 설계 문서 3.5절의 골든 두 개를 들여쓰기만 더해 옮긴 것(k0-plan-gen의 시험 고정 파일과 같은 내용)
#[allow(dead_code)]
mod golden_vault {
    // k0-plan-gen이 system.toml에서 만든 파일이며 손으로 고치지 않음
    // schema 1, features: vault vault-ed25519 console-input terminal
    pub const PLAN: k0_plan::Plan = k0_plan::Plan {
        version: 1,
        supervise: k0_plan::Supervise {
            backoff: k0_plan::List::new([1, 4, 16], 0),
            period_ticks: 2,
            poll_wait_ticks: 1,
            vault_follows_terminal: true,
        },
        shared: k0_plan::List::new([
            k0_plan::Shared { kind: k0_plan::Kind::Endpoint, root_va: 0x0, wipe_after: None, wipe_va: 0x0 },
            k0_plan::Shared { kind: k0_plan::Kind::Frame, root_va: 0x0, wipe_after: Some(1), wipe_va: 0x201e4000 },
            k0_plan::Shared { kind: k0_plan::Kind::Frame, root_va: 0x201e0000, wipe_after: None, wipe_va: 0x0 },
        ], k0_plan::Shared::NONE),
        services: k0_plan::List::new([
            k0_plan::Service {
                role: k0_plan::Role::Terminal,
                slab_granules: 16,
                stack_va: 0x520000,
                stack_size: 0x8000,
                erase_on_retire: false,
                reseed_on_restart: false,
                grants: k0_plan::List::new([
                    k0_plan::Grant { slot: 1, from: k0_plan::Source::Console, rights: 0x3, badge: 0x0 },
                    k0_plan::Grant { slot: 2, from: k0_plan::Source::Shared(0), rights: 0x2, badge: 0xe000000000000 },
                ], k0_plan::Grant::NONE),
                maps: k0_plan::List::new([
                    k0_plan::Map { frame: 1, va: 0x5c0000, write: false },
                ], k0_plan::Map::NONE),
            },
            k0_plan::Service {
                role: k0_plan::Role::Vault,
                slab_granules: 16,
                stack_va: 0x520000,
                stack_size: 0x8000,
                erase_on_retire: true,
                reseed_on_restart: false,
                grants: k0_plan::List::new([
                    k0_plan::Grant { slot: 1, from: k0_plan::Source::Shared(0), rights: 0x1, badge: 0x0 },
                ], k0_plan::Grant::NONE),
                maps: k0_plan::List::new([
                    k0_plan::Map { frame: 2, va: 0x540000, write: false },
                    k0_plan::Map { frame: 1, va: 0x590000, write: true },
                ], k0_plan::Map::NONE),
            },
        ], k0_plan::Service::NONE),
    };
    pub const TERMINAL_SLAB_GRANULES: u64 = 16;
    pub const TERMINAL_STACK_VA: u64 = 0x520000;
    pub const TERMINAL_STACK_SIZE: u64 = 0x8000;
    pub const TERMINAL_GRANT_CONSOLE_SLOT: u64 = 1;
    pub const TERMINAL_GRANT_CONSOLE_BADGE: u64 = 0x0;
    pub const TERMINAL_GRANT_VAULT_EP_SLOT: u64 = 2;
    pub const TERMINAL_GRANT_VAULT_EP_BADGE: u64 = 0xe000000000000;
    pub const TERMINAL_MAP_OP_RESP_VA: u64 = 0x5c0000;
    pub const VAULT_SLAB_GRANULES: u64 = 16;
    pub const VAULT_STACK_VA: u64 = 0x520000;
    pub const VAULT_STACK_SIZE: u64 = 0x8000;
    pub const VAULT_GRANT_VAULT_EP_SLOT: u64 = 1;
    pub const VAULT_GRANT_VAULT_EP_BADGE: u64 = 0x0;
    pub const VAULT_MAP_ADMIN_REQ_VA: u64 = 0x540000;
    pub const VAULT_MAP_OP_RESP_VA: u64 = 0x590000;
    pub const VAULT_EP_ROOT_BADGE_0: u64 = 0xad000000000000;
    pub const OP_RESP_WIPE_VA: u64 = 0x201e4000;
    pub const ADMIN_REQ_ROOT_VA: u64 = 0x201e0000;
}

#[allow(dead_code)]
mod golden_novault {
    // k0-plan-gen이 system.toml에서 만든 파일이며 손으로 고치지 않음
    // schema 1, features: console-input terminal
    pub const PLAN: k0_plan::Plan = k0_plan::Plan {
        version: 1,
        supervise: k0_plan::Supervise {
            backoff: k0_plan::List::new([1, 4, 16], 0),
            period_ticks: 2,
            poll_wait_ticks: 1,
            vault_follows_terminal: true,
        },
        shared: k0_plan::List::new([], k0_plan::Shared::NONE),
        services: k0_plan::List::new([
            k0_plan::Service {
                role: k0_plan::Role::Terminal,
                slab_granules: 16,
                stack_va: 0x520000,
                stack_size: 0x8000,
                erase_on_retire: false,
                reseed_on_restart: false,
                grants: k0_plan::List::new([
                    k0_plan::Grant { slot: 1, from: k0_plan::Source::Console, rights: 0x3, badge: 0x0 },
                ], k0_plan::Grant::NONE),
                maps: k0_plan::List::new([], k0_plan::Map::NONE),
            },
        ], k0_plan::Service::NONE),
    };
    pub const TERMINAL_SLAB_GRANULES: u64 = 16;
    pub const TERMINAL_STACK_VA: u64 = 0x520000;
    pub const TERMINAL_STACK_SIZE: u64 = 0x8000;
    pub const TERMINAL_GRANT_CONSOLE_SLOT: u64 = 1;
    pub const TERMINAL_GRANT_CONSOLE_BADGE: u64 = 0x0;
}

/// 공유 오브젝트를 만드는 untyped와 두 서비스의 슬랩(모형의 슬롯 번호)
const U: u64 = 7;
const T: u64 = 40;
const V: u64 = 41;
const CONSOLE: i64 = slot::CONSOLE as i64;

/// 손으로 만든 터미널 서비스입니다. 볼트가 있으면 볼트 쪽 부여와 매핑이 붙습니다.
fn hand_terminal(vault: bool) -> Service {
    let console = Grant { slot: 1, from: Source::Console, rights: 3, badge: 0 };
    let (grants, maps) = if vault {
        (
            List::new([console, Grant { slot: 2, from: Source::Shared(0), rights: 2, badge: 0x0E_0000_0000_0000 }], Grant::NONE),
            List::new([Map { frame: 1, va: 0x5C_0000, write: false }], Map::NONE),
        )
    } else {
        (List::new([console], Grant::NONE), List::new([], Map::NONE))
    };
    Service {
        role: Role::Terminal,
        slab_granules: 16,
        stack_va: 0x52_0000,
        stack_size: 0x8000,
        erase_on_retire: false,
        reseed_on_restart: false,
        grants,
        maps,
    }
}

fn hand_supervise() -> Supervise {
    Supervise { backoff: List::new([1, 4, 16], 0), period_ticks: 2, poll_wait_ticks: 1, vault_follows_terminal: true }
}

/// 손으로 만든 골든 1의 표
fn hand_vault() -> Plan {
    let vault = Service {
        role: Role::Vault,
        slab_granules: 16,
        stack_va: 0x52_0000,
        stack_size: 0x8000,
        erase_on_retire: true,
        reseed_on_restart: false,
        grants: List::new([Grant { slot: 1, from: Source::Shared(0), rights: 1, badge: 0 }], Grant::NONE),
        maps: List::new(
            [Map { frame: 2, va: 0x54_0000, write: false }, Map { frame: 1, va: 0x59_0000, write: true }],
            Map::NONE,
        ),
    };
    Plan {
        version: 1,
        supervise: hand_supervise(),
        shared: List::new(
            [
                Shared { kind: Kind::Endpoint, root_va: 0, wipe_after: None, wipe_va: 0 },
                Shared { kind: Kind::Frame, root_va: 0, wipe_after: Some(1), wipe_va: 0x201E_4000 },
                Shared { kind: Kind::Frame, root_va: 0x201E_0000, wipe_after: None, wipe_va: 0 },
            ],
            Shared::NONE,
        ),
        services: List::new([hand_terminal(true), vault], Service::NONE),
    }
}

/// 손으로 만든 골든 2의 표
fn hand_novault() -> Plan {
    Plan {
        version: 1,
        supervise: hand_supervise(),
        shared: List::new([], Shared::NONE),
        services: List::new([hand_terminal(false)], Service::NONE),
    }
}

#[test]
fn goldens_compile_and_equal_hand_built() {
    let (g, h) = (golden_vault::PLAN, hand_vault());
    assert_eq!(g.version, h.version);
    assert_eq!(g.supervise, h.supervise);
    assert_eq!(g.shared, h.shared);
    assert_eq!(g.services.len(), 2);
    for (a, b) in g.services.as_slice().iter().zip(h.services.as_slice()) {
        assert_eq!(a.role, b.role);
        assert_eq!((a.slab_granules, a.stack_va, a.stack_size), (b.slab_granules, b.stack_va, b.stack_size));
        assert_eq!((a.erase_on_retire, a.reseed_on_restart), (b.erase_on_retire, b.reseed_on_restart));
        assert_eq!(a.grants, b.grants);
        assert_eq!(a.maps, b.maps);
    }
    assert_eq!(g, h);
    assert_eq!(golden_novault::PLAN, hand_novault());

    // 볼트가 없는 표는 볼트가 있는 표에서 볼트 쪽만 뺀 것
    let n = golden_novault::PLAN;
    assert_eq!(n.supervise, g.supervise);
    let (nt, gt) = (n.services.as_slice()[0], g.services.as_slice()[0]);
    assert_eq!(nt.grants.as_slice(), &gt.grants.as_slice()[..1]);
    assert_eq!((nt.stack_va, nt.stack_size, nt.slab_granules), (gt.stack_va, gt.stack_size, gt.slab_granules));
    assert!(nt.maps.as_slice().is_empty());

    // 이름 붙은 상수
    assert_eq!(golden_vault::TERMINAL_STACK_VA, 0x52_0000);
    assert_eq!(golden_vault::TERMINAL_GRANT_VAULT_EP_BADGE, 0x0E_0000_0000_0000);
    assert_eq!(golden_vault::VAULT_MAP_OP_RESP_VA, 0x58_0000 + 2 * 0x8000);
    assert_eq!(golden_vault::VAULT_EP_ROOT_BADGE_0, 0xAD_0000_0000_0000);
    assert_eq!(golden_vault::ADMIN_REQ_ROOT_VA, 0x2000_0000 + 0x78 * 0x4000);
    assert_eq!(golden_vault::OP_RESP_WIPE_VA, 0x2000_0000 + 0x79 * 0x4000);
    assert_eq!(golden_novault::TERMINAL_GRANT_CONSOLE_SLOT, 1);
}

#[test]
fn plan_stays_small() {
    // 루트 이미지의 .data에 그대로 들어가므로 크기를 지켜봄
    assert!(core::mem::size_of::<Plan>() <= 1536, "{}", core::mem::size_of::<Plan>());
}

#[test]
fn list_fills_and_slices() {
    let l: List<u32, 4> = List::new([1, 2], 9);
    assert_eq!(l.as_slice(), &[1, 2]);
    assert_eq!(l.len(), 2);
    assert_eq!(l.items, [1, 2, 9, 9]);
    let e: List<u32, 4> = List::new([], 5);
    assert_eq!((e.len(), e.as_slice()), (0, &[][..]));
    assert_eq!(e.items, [5; 4]);
    let f: List<u32, 4> = List::new([1, 2, 3, 4], 0);
    assert_eq!(f.as_slice(), &[1, 2, 3, 4]);
    // 깨진 길이는 잘라서 보이고 확인에서 걸림
    let mut bad = f;
    bad.len = 200;
    assert_eq!(bad.as_slice().len(), 4);
    assert!(!bad.fits());
}

#[test]
fn has_finds_roles() {
    assert_eq!(golden_vault::PLAN.has(Role::Terminal), Some(0));
    assert_eq!(golden_vault::PLAN.has(Role::Vault), Some(1));
    assert_eq!(golden_novault::PLAN.has(Role::Vault), None);
}

/// 골든 1을 고친 표를 만드는 함수입니다.
fn corrupt(f: impl FnOnce(&mut Plan)) -> Plan {
    let mut p = golden_vault::PLAN;
    f(&mut p);
    p
}

#[test]
fn check_accepts_goldens_on_both_granules() {
    for fs in [4096, 16384] {
        assert_eq!(golden_vault::PLAN.check(fs), Ok(()));
        assert_eq!(golden_novault::PLAN.check(fs), Ok(()));
    }
}

#[test]
fn check_rejects_corruption() {
    let cases: [(&str, Plan); 24] = [
        ("plan version", corrupt(|p| p.version = 2)),
        ("plan version", corrupt(|p| p.services.len = 9)),
        ("plan supervise", corrupt(|p| p.supervise.vault_follows_terminal = false)),
        ("plan supervise", corrupt(|p| p.supervise.poll_wait_ticks = 0)),
        ("plan supervise", corrupt(|p| p.supervise.period_ticks = 1001)),
        ("plan supervise", corrupt(|p| p.supervise.backoff.items[0] = 1_000_001)),
        ("plan services", corrupt(|p| p.services.items.swap(0, 1))),
        ("plan services", corrupt(|p| p.services.len = 0)),
        ("plan pins", corrupt(|p| p.services.items[1].reseed_on_restart = true)),
        ("plan pins", corrupt(|p| p.services.items[0].erase_on_retire = true)),
        ("plan stack", corrupt(|p| p.services.items[0].stack_size = 0x6000)),
        ("plan grant", corrupt(|p| p.services.items[0].grants.items[0].slot = 0)),
        ("plan grant", corrupt(|p| p.services.items[0].grants.items[0].rights = 7)),
        ("plan grant", corrupt(|p| p.services.items[0].grants.items[0].badge = 1)),
        ("plan grant", corrupt(|p| p.services.items[0].grants.items[1].rights = 3)),
        ("plan grant", corrupt(|p| p.services.items[0].grants.items[1].badge = 0)),
        ("plan grant", corrupt(|p| p.services.items[0].grants.items[1].from = Source::Shared(1))),
        ("plan grant", corrupt(|p| p.services.items[0].grants.items[1].slot = 1)),
        ("plan map", corrupt(|p| p.services.items[0].maps.items[0].frame = 0)),
        ("plan map", corrupt(|p| p.services.items[0].maps.items[0].va = 0x60_0000)),
        ("plan map", corrupt(|p| p.services.items[0].maps.items[0].va = 0x52_4000)),
        ("plan shared", corrupt(|p| p.services.items[0].maps.items[0].write = true)),
        ("plan shared", corrupt(|p| p.shared.items[1].wipe_after = Some(0))),
        ("plan shared", corrupt(|p| p.shared.items[2].root_va = 0x2000_0000)),
    ];
    for (i, (want, p)) in cases.iter().enumerate() {
        assert_eq!(p.check(4096), Err(*want), "case {i}");
        assert_eq!(p.check(16384), Err(*want), "case {i}");
    }
    assert_eq!(golden_vault::PLAN.check(0), Err("plan version"));
    assert_eq!(golden_vault::PLAN.check(12288), Err("plan version"));
}

#[test]
fn check_follows_the_granule() {
    // 4 KiB CNode의 슬롯은 64개, 16 KiB에서는 256개
    let p = corrupt(|p| p.services.items[0].grants.items[1].slot = 64);
    assert_eq!(p.check(4096), Err("plan grant"));
    assert_eq!(p.check(16384), Ok(()));
    // 스택이 4 KiB에서 8그래뉼, 16 KiB에서 2그래뉼이라 14와 8이 필요함
    let p = corrupt(|p| p.services.items[1].slab_granules = 13);
    assert_eq!(p.check(4096), Err("plan slab"));
    assert_eq!(p.check(16384), Ok(()));
    let p = corrupt(|p| p.services.items[1].slab_granules = 7);
    assert_eq!(p.check(16384), Err("plan slab"));
    let p = corrupt(|p| p.services.items[1].slab_granules = 65);
    assert_eq!(p.check(16384), Err("plan slab"));
}

/// 해석기가 부른 호출 하나
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Retype(u64, u64),
    CopyHere(i64, u64, u64),
    AllocSlot,
    MapRoot(i64, u64),
    Space(u64, u64, u64),
    MapInto(i64, u64, u64, i64),
    CapCopy(i64, i64, u64, u64, u64),
    Configure(i64, u64, i64, i64),
    Unmap(i64),
    Wipe(i64, u64),
}

use Call::*;

/// 부른 순서를 기록하고, 정한 차례의 호출 하나를 실패시키는 모형입니다.
///
/// 슬롯은 100부터, 주소 공간은 900부터 내줍니다. 읽기 전용 사본으로 쓰기
/// 가능한 매핑을 청하면 권한 없음으로 답합니다.
#[derive(Clone, Default)]
struct Mock {
    next: i64,
    spaces: i64,
    views: Vec<i64>,
    log: Vec<Call>,
    fail_at: Option<usize>,
}

impl Mock {
    fn new() -> Self {
        Mock { next: 100, ..Default::default() }
    }

    /// 같은 상태에서 기록만 비우고 `k`번째 호출을 실패시키는 사본
    fn failing(&self, k: Option<usize>) -> Self {
        Mock { log: Vec::new(), fail_at: k, ..self.clone() }
    }

    fn slot(&mut self) -> i64 {
        self.next += 1;
        self.next - 1
    }

    /// 호출을 기록하고 이번 호출이 실패할 차례인지 주는 함수
    fn record(&mut self, c: Call) -> bool {
        self.log.push(c);
        self.fail_at == Some(self.log.len() - 1)
    }
}

impl Host for Mock {
    fn retype(&mut self, ut: u64, kind: u64) -> i64 {
        if self.record(Retype(ut, kind)) {
            return err::EXHAUSTED;
        }
        self.slot()
    }

    fn copy_here(&mut self, src: i64, r: u64, badge: u64) -> i64 {
        if self.record(CopyHere(src, r, badge)) {
            return err::BAD_SLOT;
        }
        let s = self.slot();
        if r & rights::W == 0 {
            self.views.push(s);
        }
        s
    }

    fn alloc_slot(&mut self) -> u64 {
        if self.record(AllocSlot) {
            return 0;
        }
        self.slot() as u64
    }

    fn map_root(&mut self, cap: i64, va: u64) -> i64 {
        if self.record(MapRoot(cap, va)) { err::OVERLAP } else { 0 }
    }

    fn space(&mut self, slab: u64, stack_va: u64, stack_size: u64) -> i64 {
        if self.record(Space(slab, stack_va, stack_size)) {
            return err::EXHAUSTED;
        }
        self.spaces += 1;
        900 + self.spaces - 1
    }

    fn map_into(&mut self, cap: i64, va: u64, p: u64, aspace: i64) -> i64 {
        let normal = if p == perm::RW && self.views.contains(&cap) { err::NO_RIGHTS } else { 0 };
        if self.record(MapInto(cap, va, p, aspace)) {
            return if normal == 0 { err::OVERLAP } else { 0 };
        }
        normal
    }

    fn cap_copy(&mut self, src: i64, cnode: i64, index: u64, r: u64, badge: u64) -> i64 {
        if self.record(CapCopy(src, cnode, index, r, badge)) { err::OCCUPIED } else { 0 }
    }

    fn configure(&mut self, tcb: i64, stack_top: u64, aspace: i64, cnode: i64) -> i64 {
        if self.record(Configure(tcb, stack_top, aspace, cnode)) { err::BAD_CAP } else { 0 }
    }

    fn unmap(&mut self, cap: i64) -> i64 {
        if self.record(Unmap(cap)) { err::BAD_CAP } else { 0 }
    }

    fn wipe(&mut self, cap: i64, va: u64) -> bool {
        !self.record(Wipe(cap, va))
    }
}

/// 호출 하나가 실패했을 때 해석기가 내야 하는 단계 이름
fn step_of(c: Call, views: &[i64]) -> Step {
    match c {
        Retype(_, k) if k == obj::CNODE => "service cnode",
        Retype(_, k) if k == obj::TCB => "service task",
        Retype(..) => "service shared objects",
        CopyHere(..) => "service read only copies",
        AllocSlot => "service scrub slots",
        MapRoot(..) => "service admin frame",
        Space(..) => "service stack",
        MapInto(_, _, p, _) if p == perm::RO => "service view",
        MapInto(cap, ..) if views.contains(&cap) => "service view is read only",
        MapInto(..) => "service frame",
        CapCopy(..) => "service grant",
        Configure(..) => "service task",
        Unmap(..) => "retire view",
        Wipe(..) => "clear response",
    }
}

#[test]
fn trace_with_vault() {
    let p = golden_vault::PLAN;
    let (r, w, rw, ro) = (rights::R, rights::W, perm::RW, perm::RO);
    let mut m = Mock::new();
    let o = shared(&p, U, &mut m).unwrap();
    let (ep, resp, req, resp_view, req_view) = (100, 101, 102, 103, 104);
    let mut want = vec![
        Retype(U, obj::ENDPOINT),
        Retype(U, obj::FRAME),
        Retype(U, obj::FRAME),
        CopyHere(resp, r, 0),
        CopyHere(req, r, 0),
        MapRoot(req, 0x201e_0000),
    ];
    // 소거용 슬롯: 처음 하나와 그래뉼마다 하나
    want.extend([AllocSlot; 17]);
    assert_eq!(m.log, want);
    assert_eq!(o.scrub, 105);
    assert_eq!(o.cap[..3], [ep, resp, req]);
    assert_eq!(o.view[0][0], resp_view);
    assert_eq!(o.view[1][..2], [req_view, resp]);
    assert_eq!(m.next, 122);

    m.log.clear();
    let (a, c, t) = (900, 122, 123);
    assert_eq!(build(&p, 0, T, &o, &mut m), Ok((t, c)));
    assert_eq!(
        m.log,
        [
            Space(T, 0x52_0000, 0x8000),
            MapInto(resp_view, 0x5c_0000, rw, a),
            MapInto(resp_view, 0x5c_0000, ro, a),
            Retype(T, obj::CNODE),
            CapCopy(CONSOLE, c, 1, r | w, 0),
            CapCopy(ep, c, 2, w, 0xe_0000_0000_0000),
            Retype(T, obj::TCB),
            Configure(t, 0x52_8000, a, c),
        ]
    );

    m.log.clear();
    let (a, c, t) = (901, 124, 125);
    assert_eq!(build(&p, 1, V, &o, &mut m), Ok((t, c)));
    assert_eq!(
        m.log,
        [
            Space(V, 0x52_0000, 0x8000),
            MapInto(req_view, 0x54_0000, rw, a),
            MapInto(req_view, 0x54_0000, ro, a),
            MapInto(resp, 0x59_0000, rw, a),
            Retype(V, obj::CNODE),
            CapCopy(ep, c, 1, r, 0),
            Retype(V, obj::TCB),
            Configure(t, 0x52_8000, a, c),
        ]
    );

    m.log.clear();
    assert_eq!(release(&p, 0, &o, &mut m), Ok(()));
    assert_eq!(m.log, [Unmap(resp_view)]);
    m.log.clear();
    assert_eq!(release(&p, 1, &o, &mut m), Ok(()));
    assert_eq!(m.log, [Unmap(req_view), Unmap(resp), Wipe(resp, 0x201e_4000)]);
}

#[test]
fn trace_without_vault() {
    let p = golden_novault::PLAN;
    let mut m = Mock::new();
    let o = shared(&p, U, &mut m).unwrap();
    assert!(m.log.is_empty());
    assert_eq!(o.scrub, 0);
    let (a, c, t) = (900, 100, 101);
    assert_eq!(build(&p, 0, T, &o, &mut m), Ok((t, c)));
    assert_eq!(
        m.log,
        [
            Space(T, 0x52_0000, 0x8000),
            Retype(T, obj::CNODE),
            CapCopy(CONSOLE, c, 1, rights::R | rights::W, 0),
            Retype(T, obj::TCB),
            Configure(t, 0x52_8000, a, c),
        ]
    );
    m.log.clear();
    assert_eq!(release(&p, 0, &o, &mut m), Ok(()));
    assert!(m.log.is_empty());
}

/// 슬롯을 쓰는 호출(주소 공간은 루트 쪽에서 슬롯을 씀)
fn takes_slots(c: &Call) -> bool {
    matches!(c, Retype(..) | CopyHere(..) | AllocSlot | Space(..))
}

#[test]
fn rebuild_replays_the_same_slots() {
    for p in [golden_vault::PLAN, golden_novault::PLAN] {
        let mut m = Mock::new();
        let o = shared(&p, U, &mut m).unwrap();
        for svc in 0..p.services.len() {
            let mut first = m.failing(None);
            build(&p, svc, T, &o, &mut first).unwrap();
            let mut again = first.failing(None);
            build(&p, svc, T, &o, &mut again).unwrap();
            let kinds = |l: &[Call]| l.iter().map(core::mem::discriminant).collect::<Vec<_>>();
            assert_eq!(kinds(&first.log), kinds(&again.log));
            assert_eq!(
                first.log.iter().filter(|c| takes_slots(c)).count(),
                again.log.iter().filter(|c| takes_slots(c)).count()
            );
        }
    }
}

#[test]
fn each_failure_stops_with_its_step() {
    for p in [golden_vault::PLAN, golden_novault::PLAN] {
        let mut base = Mock::new();
        let o = shared(&p, U, &mut base).unwrap();
        let normal = base.log.clone();
        for (k, &c) in normal.iter().enumerate() {
            let mut f = Mock::new();
            f.fail_at = Some(k);
            assert_eq!(shared(&p, U, &mut f).err(), Some(step_of(c, &base.views)), "shared call {k}");
            assert_eq!(f.log, normal[..=k]);
        }
        for (svc, slab) in [T, V].into_iter().enumerate().take(p.services.len()) {
            let mut n = base.failing(None);
            build(&p, svc, slab, &o, &mut n).unwrap();
            for (k, &c) in n.log.iter().enumerate() {
                let mut f = base.failing(Some(k));
                assert_eq!(build(&p, svc, slab, &o, &mut f).err(), Some(step_of(c, &base.views)), "build {svc} call {k}");
                assert_eq!(f.log, n.log[..=k]);
            }
            let mut n = base.failing(None);
            release(&p, svc, &o, &mut n).unwrap();
            for (k, &c) in n.log.iter().enumerate() {
                let mut f = base.failing(Some(k));
                assert_eq!(release(&p, svc, &o, &mut f).err(), Some(step_of(c, &base.views)), "release {svc} call {k}");
                assert_eq!(f.log, n.log[..=k]);
            }
        }
    }
}

#[test]
fn interpreter_refuses_what_check_refuses() {
    // 확인을 거치지 않은 표라도 프레임을 부여하지 않음
    let p = corrupt(|p| p.services.items[0].grants.items[1].from = Source::Shared(1));
    let mut m = Mock::new();
    let o = shared(&p, U, &mut m).unwrap();
    let mut b = m.failing(None);
    assert_eq!(build(&p, 0, T, &o, &mut b), Err("service grant"));
    assert!(!b.log.iter().any(|c| matches!(c, CapCopy(src, ..) if *src != CONSOLE)));
    assert!(!b.log.iter().any(|c| matches!(c, Retype(_, k) if *k == obj::TCB)));
    // 없는 서비스 번호는 아무것도 부르지 않음
    let mut b = m.failing(None);
    assert_eq!(build(&golden_vault::PLAN, 2, T, &o, &mut b), Err("service plan"));
    assert_eq!(release(&golden_vault::PLAN, 4, &o, &mut b), Err("retire view"));
    assert!(b.log.is_empty());
}
