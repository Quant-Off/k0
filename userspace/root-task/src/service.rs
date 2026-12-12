//! 자가 검증 뒤에 시작하는 서비스(키 볼트와 운영자 터미널) 모듈입니다.
//!
//! # Features
//! 자가 검증을 모두 통과한 루트 태스크가 서비스를 새로 띄웁니다. 볼트가 든
//! 이미지에서는 볼트 태스크를 자기 주소 공간에 만들어 커널이 준 부트 시드를
//! 넘기고, 터미널 태스크를 또 다른 주소 공간에 만듭니다. 줄 편집과 명령
//! 해석은 `k0-term` 크레이트가 하고 이 모듈은 그것을 시스템 콜에 잇습니다.
//!
//! 배선이 곧 정책입니다. 터미널의 CNode에는 케이퍼빌리티가 둘뿐입니다. 입력과
//! 출력 권한이 있는 Console 복사본, 그리고 볼트 엔드포인트의 송신 전용
//! 복사본(운영자 배지)입니다. 운영자 배지로 볼트가 해 주는 일은 상태 조회,
//! 공개키, 키 생성, 소거뿐이고 서명은 없습니다. 볼트가 공개키를 쓰는 응답
//! 프레임은 터미널에 읽기 전용으로 매핑됩니다. 직렬 선에는 인증이 없으므로,
//! 선에 닿는 사람은 누구나 이 운영자 권한을 갖습니다(그 이상은 갖지 못함).
//!
//! 서비스마다 자리가 하나씩 있습니다. 자리는 untyped에서 잘라낸 슬랩 하나와
//! 루트 CNode의 슬롯 구간 하나이고, 서비스의 주소 공간과 스택, CNode, TCB는
//! 전부 그 슬랩에서 나옵니다. 슬랩을 회수하면 서비스가 통째로 사라지고 같은
//! 자리에 다시 만들 수 있습니다. 서비스에는 untyped를 주지 않습니다. 볼트의
//! 엔드포인트와 두 서비스가 함께 보는 프레임은 슬랩 밖에 두어, 한 서비스를
//! 다시 만들어도 다른 서비스의 주소 공간이 바뀌지 않게 합니다.
//!
//! 진짜 터미널을 띄우기 전에, 터미널과 똑같이 배선한 적대적 태스크 둘을
//! 터미널의 자리에서 먼저 돌립니다. 그 태스크는 볼트에 온갖 요청을 보내고,
//! 출력 필터를 두드리고, 읽기 전용 프레임에 쓰고, 루트의 데이터를 읽으려
//! 합니다. 터미널이 장악돼도 운영자 권한 밖으로 나가지 못한다는 것을 같은
//! 빌더와 같은 케이퍼빌리티 목록으로 확인하는 검증입니다. 두 태스크는 폴트로
//! 끝나고, 그때마다 감독자가 자리를 회수하고 다음 것을 만듭니다. 그래서 다시
//! 띄우는 경로가 부팅할 때마다 실제 배선으로 돕니다. 세 번째로 시작하는 것이
//! 진짜 터미널입니다.
//!
//! 서비스가 시작되면 루트 태스크는 자기만 쥔 엔드포인트에서 기한을 걸고
//! 기다리다가, 기한이 될 때마다 두 서비스의 태스크가 끝났는지 커널에 묻습니다
//! (`k0-sup`의 정책). 끝난 서비스는 회수하고 한도 안에서 다시 띄웁니다. 끝난
//! 볼트의 슬랩은 다른 것을 만들기 전에 전부 지우고, 다시 띄운 볼트는 시드도
//! 키도 받지 않습니다. 부트 시드는 첫 볼트에게 한 번 넘긴 뒤로 루트에 남아
//! 있지 않습니다. 루트 태스크는 서비스가 쥔 것에서는 기다리지 않습니다. 루트
//! 태스크 자신을 지켜보는 것은 없습니다.
//!
//! 서비스를 시작한 뒤에 감독의 한 단계가 실패하면 루트 태스크는 볼트의 슬랩을
//! 지우기를 시도한 뒤 끝납니다. 감독자 없이 키가 메모리에 남지 않게 하려는
//! 것입니다.
//!
//! 배선(어느 서비스에 무엇을 어느 슬롯과 VA에 주는지, 슬랩 크기, 감독 한도)은
//! `system.toml`에 적고 빌드 때 데이터뿐인 계획 표로 만듭니다. 표는 격리된
//! 태스크의 주소 공간에 매핑되지 않는 루트의 `.data`에 두고, 부팅 때 실제
//! 그래뉼로 다시 확인한 뒤 손으로 쓴 해석기(`k0-plan`)가 표대로 오브젝트를
//! 만들고 케이퍼빌리티를 나눠 줍니다. 진입점, 감독, 소거, 자가 시험은 이
//! 모듈에 손으로 씁니다. 태스크 코드가 컴파일 때 쓰는 슬롯과 VA는 표의 이름
//! 붙은 상수와 같아야 하고, 어긋나면 빌드가 실패합니다.

use core::sync::atomic::Ordering;

use k0_abi::console::{FLUSH, NONBLOCK};
use k0_plan::{Host as PlanHost, Objects, Role};
use k0_sup::{Host, Id, Limits, Line, State, Supervisor, Why};
use k0_term::Term;

use super::{
    alloc_slot, cap_copy, cap_delete, cap_revoke, check, console_read, err, ipc, make_aspace, map_into, obj,
    perm, put_str, putc, recv, retype, retype_at, rights, slot, sys1, syscall, tcb_configure, tcb_resume,
    tcb_state, tcb_status, untyped_split, yield_now, Boot, NEXT_SLOT,
};

/// 터미널 태스크의 스택(계획 표의 값과 같아야 함)
const STACK_BASE: u64 = 0x52_0000;
const STACK_SIZE: u64 = 0x8000;
/// 터미널 CNode에서 Console이 드는 슬롯
const CON: u64 = 1;
/// 태스크가 끝나기를 기다리며 양보하는 횟수의 상한
const END_YIELDS: u64 = 200_000;

/// 빌드 스크립트가 system.toml에서 만든 계획 표와 이름 붙은 상수입니다.
// 생성된 상수 가운데 아래 단언에 쓰지 않는 것도 있음
#[allow(dead_code)]
mod plan {
    include!(concat!(env!("OUT_DIR"), "/k0_plan.rs"));
}

/// 루트가 읽는 계획 표입니다. 격리된 태스크의 주소 공간에는 이미지의 텍스트와
/// 읽기 전용 데이터만 매핑되므로 그 태스크들은 이 표를 읽지 못합니다.
// SAFETY: 섹션 이름만 정하며 static은 포인터가 없는 데이터뿐임. user.ld가
//         .data.*를 쓰기 가능한 세그먼트에 넣고, start가 부팅 때마다 그 자리를 확인함
#[unsafe(link_section = ".data.k0_plan")]
static PLAN: k0_plan::Plan = plan::PLAN;

/// 계획 표를 읽는 함수입니다.
///
/// 참조를 불투명하게 넘겨, 최적화가 표의 값을 텍스트에 상수로 접어 넣지 않고
/// 언제나 `.data`의 표에서 읽게 합니다.
fn plan() -> &'static k0_plan::Plan {
    core::hint::black_box(&PLAN)
}

/// 계획 표의 서비스 하나를 주는 함수입니다.
fn service(svc: usize) -> &'static k0_plan::Service {
    plan().services.as_slice().get(svc).unwrap_or_else(|| super::fail("plan service"))
}

// 표의 값과 태스크 코드가 컴파일 때 쓰는 상수가 어긋나면 빌드가 실패함
const _: () = assert!(plan::TERMINAL_GRANT_CONSOLE_SLOT == CON);
const _: () = assert!(plan::TERMINAL_STACK_VA == STACK_BASE);
const _: () = assert!(plan::TERMINAL_STACK_SIZE == STACK_SIZE);
#[cfg(feature = "vault")]
const _: () = {
    use super::oracle;
    use k0_vault::proto;

    assert!(plan::TERMINAL_GRANT_VAULT_EP_SLOT == port::VAULT as u64);
    assert!(plan::TERMINAL_GRANT_VAULT_EP_BADGE == proto::OPERATOR_BADGE);
    assert!(plan::TERMINAL_MAP_OP_RESP_VA == port::RESP);
    // 볼트는 자기 CNode의 1번 슬롯에서 받음(oracle::vault_entry의 recv)
    assert!(plan::VAULT_GRANT_VAULT_EP_SLOT == 1);
    assert!(plan::VAULT_MAP_ADMIN_REQ_VA == oracle::VAULT_REQ);
    assert!(plan::VAULT_MAP_OP_RESP_VA == oracle::VAULT_RESP + proto::OPERATOR_FRAME * oracle::FRAME_STEP);
    assert!(plan::VAULT_STACK_VA == oracle::STACK_BASE);
    assert!(plan::VAULT_STACK_SIZE == oracle::STACK_SIZE);
    assert!(plan::VAULT_EP_ROOT_BADGE_0 == proto::ADMIN_BADGE);
    assert!(plan::ADMIN_REQ_ROOT_VA == place::ROOT_REQ);
    assert!(plan::OP_RESP_WIPE_VA == place::ROOT_RESP);
};

/// 부팅 자가 시험이 쓰는 한도를 주는 함수입니다. 기다림 없이 한 번만 다시 띄웁니다.
fn test_limits() -> Limits {
    Limits {
        backoff: &[0],
        period: plan().supervise.period_ticks,
    }
}

fn say(text: &str) {
    for b in text.bytes() {
        putc(CON, b);
    }
}

fn exit(code: u64) -> ! {
    sys1(syscall::EXIT, code);
    loop {
        core::hint::spin_loop();
    }
}

use k0_term::Out;

/// 터미널이 글자를 내보내는 통로입니다. 자기 CNode의 Console로 한 바이트씩
/// 냅니다. 이 케이퍼빌리티에는 입력 권한이 있어 백스페이스가 그대로 나갑니다.
struct Con;

impl Out for Con {
    fn put(&mut self, b: u8) {
        putc(CON, b);
    }
}

/// 볼트로 가는 터미널 쪽 통로입니다(볼트가 든 이미지에서만).
#[cfg(feature = "vault")]
mod port {
    use k0_term::{wire, Alg, Fail, Status, Vault, KEY_MAX};
    use k0_vault::proto::{alg, request, RESPONSE_HEADER};

    use super::super::{call, err, ipc};

    /// 터미널 CNode에서 볼트 엔드포인트가 드는 슬롯
    pub const VAULT: i64 = 2;
    /// 터미널이 운영자 응답 프레임을 보는 VA
    pub const RESP: u64 = 0x5C_0000;
    /// 볼트의 답을 기다리는 한도(틱)
    const WAIT: u64 = ipc::timeout(5);

    /// 볼트를 부르는 상태입니다. 요청마다 새 번호를 써서, 기한이 지나 버린
    /// 예전 요청의 답을 지금 요청의 답으로 읽지 않게 합니다.
    pub struct Port {
        pub nonce: u64,
    }

    impl Port {
        fn ask(&mut self, op: u64, algo: u64) -> Result<[u64; 4], Fail> {
            self.nonce += 1;
            let r = call(VAULT, WAIT, [request::word(op, algo), 0, self.nonce, 0]);
            match r.status {
                0 => {}
                e if e == err::TIMEOUT => return Err(Fail::VaultTimeout),
                e if e == err::REPLY_TIMEOUT => return Err(Fail::VaultUnanswered),
                _ => return Err(Fail::NoVault),
            }
            // 자기 번호를 돌려주지 않는 답은 믿지 않음
            if r.mr[3] != self.nonce {
                return Err(Fail::NoVault);
            }
            match wire::fail_of(r.mr[0]) {
                Some(f) => Err(f),
                None => Ok(r.mr),
            }
        }
    }

    impl Vault for Port {
        fn status(&mut self) -> Result<Status, Fail> {
            let mr = self.ask(request::STATUS, alg::NONE)?;
            wire::status_of(mr[1], mr[2]).ok_or(Fail::VaultFailed)
        }

        fn pubkey(&mut self, key: &mut [u8; KEY_MAX]) -> Result<usize, Fail> {
            // 공개키 요청은 알고리즘을 대야 하므로 지금 있는 키의 것을 먼저 물음
            let st = self.status()?;
            let Some(a) = st.alg else {
                return Err(wire::no_key(st.state));
            };
            let mr = self.ask(request::PUBLIC_KEY, wire::alg_number(a))?;
            let len = usize::try_from(mr[1]).unwrap_or(usize::MAX);
            if len > KEY_MAX {
                return Err(Fail::Denied);
            }
            let frame = RESP as *const u8;
            // SAFETY: 루트가 이 VA에 운영자 응답 프레임을 읽기 전용으로 매핑해
            //         두었고, 앞머리와 본문은 프레임 하나보다 작음
            unsafe {
                // 프레임의 번호와 길이가 이 요청의 것일 때만 본문을 믿음
                if frame.cast::<u64>().read_volatile() != self.nonce
                    || frame.add(8).cast::<u64>().read_volatile() != len as u64
                {
                    return Err(Fail::NoVault);
                }
                for (i, b) in key[..len].iter_mut().enumerate() {
                    *b = frame.add(RESPONSE_HEADER + i).read_volatile();
                }
            }
            Ok(len)
        }

        fn keygen(&mut self, a: Alg) -> Result<(), Fail> {
            self.ask(request::KEYGEN, wire::alg_number(a)).map(|_| ())
        }

        fn zeroize(&mut self) -> Result<(), Fail> {
            self.ask(request::ZEROIZE, alg::NONE).map(|_| ())
        }
    }
}

/// 터미널 태스크의 진입점입니다.
///
/// 입력 경로를 열고 그동안 들어온 것을 버린 뒤 시작 줄을 내고, 한 번 더 버린
/// 다음 프롬프트를 내고 바이트를 하나씩 읽어 터미널에 넘깁니다. 그래서
/// 프롬프트가 뜨기 전에 UART에 도착한 것은 명령으로 읽히지 않습니다(장치
/// 밖에서 붙들려 있다가 나중에 도착하는 바이트는 커널이 구별할 수 없음). 입력
/// 경로가 꺼지면 한 줄을 남기고 끝납니다.
extern "C" fn term_entry(_arg: u64) -> ! {
    let mut out = Con;
    let mut term = Term::new();
    let _ = console_read(CON, NONBLOCK | FLUSH);
    for b in k0_term::BANNER.bytes() {
        putc(CON, b);
    }
    // 시작 줄을 내는 동안 들어온 것까지 버린 다음에 프롬프트를 냄
    let _ = console_read(CON, NONBLOCK | FLUSH);
    for b in k0_term::PROMPT.bytes() {
        putc(CON, b);
    }
    #[cfg(feature = "vault")]
    let mut vault = port::Port { nonce: 0 };
    loop {
        let (status, byte, lost) = console_read(CON, 0);
        if status != 0 {
            break;
        }
        #[cfg(feature = "vault")]
        term.feed(byte, lost, &mut out, Some(&mut vault));
        #[cfg(not(feature = "vault"))]
        term.feed(byte, lost, &mut out, None::<&mut k0_term::NoVault>);
    }
    say("\nK0 operator console closed (no console input)\n");
    exit(0)
}

/// 터미널과 똑같이 배선한 적대적 태스크의 진입점입니다.
///
/// 기대대로면 두 방식 모두 폴트로 끝납니다. 폴트가 나지 않거나 볼트가 허용
/// 밖의 요청에 답하면 `root: FAIL` 줄을 남깁니다.
///
/// # Arguments
/// `mode` - 0이면 볼트와 출력 필터를 두드린 뒤 읽기 전용 페이지에 쓰고,
///          1이면 루트의 데이터를 읽음
extern "C" fn hostile_entry(mode: u64) -> ! {
    if mode != 0 {
        // 루트의 .data는 이 주소 공간에 매핑돼 있지 않음
        // SAFETY: 의도된 위반
        let leaked = unsafe { (&raw const super::ROOT_SECRET).cast::<u64>().read_volatile() };
        say(if leaked == 0 { "root: FAIL terminal wiring (read)\n" } else { "root: FAIL terminal wiring (leak)\n" });
        exit(1)
    }
    #[cfg(feature = "vault")]
    {
        use k0_vault::proto::{alg, request, status};
        let mut wrong = 0u64;
        for op in 0..=8u64 {
            for algo in [alg::NONE, alg::ED25519, 2] {
                for len in [0, 1, 40, u64::MAX] {
                    // 운영자에게 허용된, 상태를 바꾸는 두 요청만 빼고 전부 보냄
                    // (이 볼트는 곧 서비스가 쓸 것이므로 상태를 건드리지 않음)
                    let changes = len == 0
                        && (op == request::ZEROIZE || (op == request::KEYGEN && algo == alg::ED25519));
                    if changes {
                        continue;
                    }
                    let r = super::call(port::VAULT, super::ipc::timeout(5), [request::word(op, algo), len, 7, 0]);
                    // 운영자의 연산이 아닌 것은 거절이나 잘못된 요청으로만 끝나야 함.
                    // 키가 없는 볼트가 "아직 없음"으로 답하는 것은 운영자에게
                    // 허용된 연산(공개키, 키 생성)에서만 받아들임
                    let own = matches!(op, request::PUBLIC_KEY | request::KEYGEN);
                    let fine = r.status == 0
                        && r.mr[3] == 7
                        && match r.mr[0] {
                            status::OK => op == request::STATUS && len == 0,
                            status::DENIED | status::BAD_REQUEST => true,
                            status::UNSUPPORTED | status::NOT_READY | status::NO_ENTROPY => own,
                            _ => false,
                        };
                    wrong += u64::from(!fine);
                }
            }
        }
        // 예약 비트와 쓰지 않는 레지스터를 채운 요청
        let r = super::call(port::VAULT, super::ipc::timeout(5), [request::word(request::STATUS, 0) | 1 << 16, 0, 7, 0]);
        wrong += u64::from(r.status != 0 || r.mr[0] != status::BAD_REQUEST);
        let r = super::call(port::VAULT, super::ipc::timeout(5), [request::word(request::STATUS, 0), 0, 7, 9]);
        wrong += u64::from(r.status != 0 || r.mr[0] != status::BAD_REQUEST);
        if wrong != 0 {
            say("root: FAIL terminal wiring (vault)\n");
            exit(1)
        }
    }
    // 출력 필터: 입력 권한이 있는 Console이라 백스페이스 하나만 더 통과하고
    // 나머지 제어 바이트는 `?`가 됨
    say("root: terminal console filter [");
    for b in [0x1Bu8, 0x08, 0x0D, 0x00, 0x7F, 0x9B] {
        putc(CON, b);
    }
    say("]\n");
    say("root: terminal wiring holds\n");
    // 응답 프레임은 터미널에 읽기 전용이고, 볼트가 없는 이미지에서는 자기
    // 코드에 씀(실행 전용 페이지). 어느 쪽이든 쓰면 이 태스크가 종료됨
    #[cfg(feature = "vault")]
    let target = port::RESP;
    #[cfg(not(feature = "vault"))]
    let target = hostile_entry as usize as u64;
    // SAFETY: 의도된 위반
    unsafe { (target as *mut u64).write_volatile(0xBAD) };
    say("root: FAIL terminal wiring (write)\n");
    exit(1)
}

/// 해석기가 시키는 일을 루트의 시스템 콜로 하는 구조체입니다.
///
/// 태스크의 진입점과 인자는 표가 아니라 여기서 정합니다. 표는 손으로 쓴
/// 진입점 가운데 하나를 고를 뿐 코드를 가리키지 못합니다.
struct Calls<'a> {
    b: &'a Boot,
    entry: u64,
    arg: u64,
}

impl<'a> Calls<'a> {
    /// 태스크를 구성하지 않는 일(공유 오브젝트, 회수)에 쓰는 것을 만드는 함수입니다.
    fn new(b: &'a Boot) -> Self {
        Calls { b, entry: 0, arg: 0 }
    }
}

impl PlanHost for Calls<'_> {
    fn retype(&mut self, ut: u64, kind: u64) -> i64 {
        retype(ut, kind)
    }

    fn copy_here(&mut self, src: i64, mask: u64, badge: u64) -> i64 {
        super::copy_here(src, mask, badge)
    }

    fn alloc_slot(&mut self) -> u64 {
        alloc_slot()
    }

    fn map_root(&mut self, cap: i64, va: u64) -> i64 {
        super::map(cap, va, perm::RW)
    }

    /// 주소 공간 하나와 그 안의 스택을 슬랩에서 만드는 함수입니다.
    fn space(&mut self, slab: u64, stack_va: u64, stack_size: u64) -> i64 {
        let (aspace, _) = make_aspace(slab, self.b);
        let mut va = stack_va;
        while va < stack_va + stack_size {
            let f = retype(slab, obj::FRAME);
            check("service stack", f > 0 && map_into(f, va, perm::RW, aspace) == 0);
            va += self.b.frame_size;
        }
        aspace
    }

    fn map_into(&mut self, cap: i64, va: u64, p: u64, aspace: i64) -> i64 {
        map_into(cap, va, p, aspace)
    }

    fn cap_copy(&mut self, src: i64, cnode: i64, index: u64, mask: u64, badge: u64) -> i64 {
        cap_copy(src, cnode, index, mask, badge)
    }

    fn configure(&mut self, tcb: i64, stack_top: u64, aspace: i64, cnode: i64) -> i64 {
        tcb_configure(tcb, self.entry, stack_top, aspace, cnode, self.arg)
    }

    fn unmap(&mut self, cap: i64) -> i64 {
        super::unmap(cap)
    }

    /// 프레임 하나를 루트에 잠깐 매핑해 지우는 함수입니다. 운영자 응답 프레임처럼
    /// 슬랩 밖에 있어 소거가 닿지 않는 것에 씁니다.
    fn wipe(&mut self, cap: i64, va: u64) -> bool {
        if super::map(cap, va, perm::RW) != 0 {
            return false;
        }
        for i in 0..(self.b.frame_size / 8) as usize {
            // SAFETY: 방금 이 VA에 프레임 하나를 쓰기 가능으로 매핑했고(커널이
            //         그래뉼 정렬을 확인함) 쓰는 자리는 그 프레임 안임
            unsafe { (va as *mut u64).add(i).write_volatile(0) };
        }
        super::unmap(cap) == 0
    }
}

/// 서비스 하나의 자리를 담는 구조체입니다.
///
/// 슬랩은 루트의 CNode에 남아 있고 옮기지 않습니다. 슬롯 구간은 첫 빌드가
/// 정하고, 그 뒤의 빌드는 같은 슬롯을 다시 씁니다. 그래서 몇 번을 다시 만들어도
/// 슬롯도 메모리도 더 들지 않습니다.
#[derive(Clone, Copy)]
struct Seat {
    /// 계획 표의 서비스 번호
    svc: usize,
    /// 이 서비스의 것이 전부 나오는 untyped
    slab: u64,
    /// 빌드가 쓰는 루트 CNode 슬롯 구간(길이가 0이면 아직 만든 적 없음)
    first: u64,
    len: u64,
    /// 지금 있는 태스크의 TCB와 CNode(없으면 0)
    tcb: i64,
    cnode: i64,
}

impl Seat {
    /// untyped에서 계획 표가 정한 크기의 슬랩을 잘라 빈 자리를 만드는 함수입니다.
    fn new(ut: u64, svc: usize) -> Self {
        let slab = alloc_slot();
        check(
            "service slab",
            untyped_split(ut, slab, u64::from(service(svc).slab_granules)) == 0,
        );
        Seat {
            svc,
            slab,
            first: 0,
            len: 0,
            tcb: 0,
            cnode: 0,
        }
    }

    /// 자리의 슬롯 구간 안에서 빌더를 돌리는 함수입니다.
    ///
    /// 첫 빌드는 지금의 할당 위치에서 시작해 쓴 만큼을 구간으로 정합니다. 그
    /// 뒤의 빌드는 할당 위치를 구간의 처음으로 돌려놓고 돌린 뒤, 정확히 구간의
    /// 끝에서 멈췄는지 확인하고 할당 위치를 되돌립니다. 서비스 모드의 루트
    /// 태스크는 한 줄기로만 돌므로 할당 위치를 잠깐 바꿔도 됩니다.
    fn within<R>(&mut self, build: impl FnOnce() -> R) -> R {
        if self.len == 0 {
            self.first = NEXT_SLOT.load(Ordering::Relaxed);
            let r = build();
            self.len = NEXT_SLOT.load(Ordering::Relaxed) - self.first;
            return r;
        }
        let saved = NEXT_SLOT.swap(self.first, Ordering::Relaxed);
        let r = build();
        check(
            "service slot range",
            NEXT_SLOT.swap(saved, Ordering::Relaxed) == self.first + self.len,
        );
        r
    }

    /// 만들어 둔 태스크를 시작하는 함수입니다. 빌드의 마지막 단계입니다.
    fn begin(&mut self, (tcb, cnode): (i64, i64)) {
        check("service not started", tcb_state(tcb) == tcb_status::NOT_STARTED);
        check("service resume", tcb_resume(tcb) == 0);
        check("service alive", tcb_state(tcb) == tcb_status::ALIVE);
        (self.tcb, self.cnode) = (tcb, cnode);
    }
}

#[cfg(feature = "vault")]
mod place {
    use super::super::TEST_VA;

    /// 루트가 서비스 볼트의 관리자 요청 프레임을 보는 VA. 루트의 시험용 VA
    /// 구역(페이지 테이블이 이미 깔린 2MiB) 안에서 다른 검증이 쓰지 않는 자리
    pub const ROOT_REQ: u64 = TEST_VA + 0x78 * 0x4000;
    /// 루트가 운영자 응답 프레임을 지울 때 잠깐 보는 VA
    pub const ROOT_RESP: u64 = TEST_VA + 0x79 * 0x4000;
}

/// 실패로 끝나기 직전에 지울 볼트 슬랩과 소거용 슬롯 구간(0이면 지울 것 없음)
#[cfg(feature = "vault")]
static LAST_SLAB: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "vault")]
static LAST_SCRUB: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// 루트 태스크가 실패로 끝나기 직전에 볼트의 메모리를 지우기를 시도하는
/// 함수입니다.
///
/// 서비스의 볼트가 시드를 받기 직전부터 켜집니다. 볼트 슬랩을 회수해 볼트를
/// 끝내고 슬랩의 그래뉼을 전부 프레임으로 다시 만들어 지웁니다. 실패 경로
/// 안이므로 여기서는 `check`를 쓰지 않고 결과만 한 줄로 남깁니다. 소거용 슬롯에
/// 무엇이 남아 있었더라도 그것은 이 슬랩에서 나온 것이라 첫 회수가 비웁니다.
#[cfg(feature = "vault")]
pub(super) fn scrub_on_failure() {
    let slab = LAST_SLAB.swap(0, Ordering::Relaxed);
    if slab == 0 {
        return;
    }
    let first = LAST_SCRUB.load(Ordering::Relaxed);
    // 실패 경로 안이므로 fail을 부를 수 있는 것은 쓰지 않음
    let p = plan();
    let granules = p.has(Role::Vault).and_then(|i| p.services.as_slice().get(i)).map_or(0, |s| u64::from(s.slab_granules));
    let mut done = cap_revoke(slab as i64) == 0;
    for i in 0..granules {
        done &= retype_at(slab, obj::FRAME, first + i) == 0;
    }
    done &= retype_at(slab, obj::FRAME, first + granules) == err::EXHAUSTED;
    done &= cap_revoke(slab as i64) == 0;
    put_str(if done {
        "root: vault erased before exit\n"
    } else {
        "root: vault not erased\n"
    });
}

/// 서비스의 자리들과, 감독자가 시키는 일을 시스템 콜로 하는 구조체입니다.
struct Sys<'a> {
    b: &'a Boot,
    term: Seat,
    /// 터미널의 자리에서 지금까지 시작한 횟수. 처음 둘은 적대적 태스크
    starts: u64,
    #[cfg(feature = "vault")]
    vault: Seat,
    /// 슬랩 밖의 오브젝트(부팅당 한 번 만듦)
    objs: Objects,
    /// 감독자의 줄을 내지 않음(부팅 자가 시험)
    quiet: bool,
}

impl<'a> Sys<'a> {
    /// 슬랩 밖의 오브젝트와 서비스마다의 슬랩을 계획 표대로 만드는 함수입니다.
    fn new(ut: u64, b: &'a Boot) -> Self {
        let p = plan();
        let objs = k0_plan::shared(p, ut, &mut Calls::new(b)).unwrap_or_else(|s| super::fail(s));
        let term = Seat::new(ut, p.has(Role::Terminal).unwrap_or_else(|| super::fail("plan services")));
        Sys {
            b,
            term,
            starts: 0,
            #[cfg(feature = "vault")]
            vault: Seat::new(ut, p.has(Role::Vault).unwrap_or_else(|| super::fail("plan services"))),
            objs,
            quiet: false,
        }
    }

    fn seat(&mut self, id: Id) -> &mut Seat {
        match id {
            Id::Terminal => &mut self.term,
            #[cfg(feature = "vault")]
            Id::Vault => &mut self.vault,
            #[cfg(not(feature = "vault"))]
            Id::Vault => super::fail("service without a vault"),
        }
    }

    /// 터미널의 자리에 태스크를 만들어 시작하는 함수입니다.
    ///
    /// 처음 두 번은 적대적 태스크이고 그 뒤로는 터미널입니다. 어느 것이든 계획
    /// 표의 터미널 배선으로 같은 해석기가 만듭니다. 지금의 표로는 Console의
    /// 입출력 복사본과, 볼트가 있으면 그 엔드포인트의 송신 전용 복사본(운영자
    /// 배지)과 응답 프레임의 읽기 전용 매핑입니다.
    fn build_terminal(&mut self) {
        let (entry, arg) = match self.starts {
            0 => (hostile_entry as usize as u64, 0),
            1 => (hostile_entry as usize as u64, 1),
            _ => (term_entry as usize as u64, 0),
        };
        self.starts += 1;
        let mut calls = Calls { b: self.b, entry, arg };
        let (svc, slab, objs) = (self.term.svc, self.term.slab, &self.objs);
        let made = self
            .term
            .within(|| k0_plan::build(plan(), svc, slab, objs, &mut calls).unwrap_or_else(|s| super::fail(s)));
        self.term.begin(made);
    }

    /// 볼트의 자리에 볼트를 만들어 시작하는 함수입니다.
    ///
    /// # Arguments
    /// `again` - 0이면 처음 상태의 볼트, 그 밖의 값이면 다시 시작된 볼트(시드도
    ///           키도 받지 않음)
    #[cfg(feature = "vault")]
    fn build_vault(&mut self, again: u64) {
        let entry = super::oracle::vault_entry as usize as u64;
        let mut calls = Calls { b: self.b, entry, arg: again };
        let (svc, slab, objs) = (self.vault.svc, self.vault.slab, &self.objs);
        let made = self
            .vault
            .within(|| k0_plan::build(plan(), svc, slab, objs, &mut calls).unwrap_or_else(|s| super::fail(s)));
        self.vault.begin(made);
    }

    /// 볼트가 받는 엔드포인트의 원본을 주는 함수입니다(없으면 0). 루트는 관리자
    /// 배지 사본을 여기서 만듭니다.
    #[cfg(feature = "vault")]
    fn vault_ep(&self) -> i64 {
        let grants = service(self.vault.svc).grants.as_slice();
        match grants.iter().find(|g| u64::from(g.slot) == plan::VAULT_GRANT_VAULT_EP_SLOT).map(|g| g.from) {
            Some(k0_plan::Source::Shared(e)) => self.objs.cap.get(usize::from(e)).copied().unwrap_or(0),
            _ => 0,
        }
    }

    /// 서비스 하나의 것을 전부 회수하는 함수입니다.
    ///
    /// 슬랩을 회수하면 태스크, CNode, 주소 공간, 테이블, 스택이 한 번에
    /// 사라집니다. 볼트의 슬랩은 그 자리에서 곧바로 지웁니다. 그다음 구간의
    /// 슬롯을 비우고(이미지 프레임의 사본들이 낡은 매핑 기록을 단 채 남아
    /// 있음), 슬랩 밖의 케이퍼빌리티에 남은 낡은 매핑 기록을 걷어 냅니다.
    fn retire_seat(&mut self, id: Id) {
        let seat = *self.seat(id);
        check("retire a built seat", seat.len != 0 && seat.tcb != 0);
        check("retire revoke", cap_revoke(seat.slab as i64) == 0);
        check("retire took the task", tcb_state(seat.tcb) == err::BAD_SLOT);
        let svc = service(seat.svc);
        if svc.erase_on_retire {
            self.scrub(seat.slab, u64::from(svc.slab_granules));
        }
        for s in seat.first..seat.first + seat.len {
            let r = cap_delete(s as i64);
            check("retire slot", r == 0 || r == err::BAD_SLOT);
        }
        k0_plan::release(plan(), seat.svc, &self.objs, &mut Calls::new(self.b)).unwrap_or_else(|s| super::fail(s));
        let seat = self.seat(id);
        (seat.tcb, seat.cnode) = (0, 0);
    }

    /// 방금 회수한 슬랩을 전부 지우는 함수입니다.
    ///
    /// 회수는 메모리를 지우지 않고, 지우는 것은 재분류입니다. 슬랩의 그래뉼을
    /// 전부 프레임으로 다시 만들어 지우는데, 프레임을 전부 쥔 채로 만들어야
    /// 그래뉼마다 한 번씩 나옵니다(하나씩 만들고 지우면 첫 그래뉼만 거듭
    /// 나옴). 정확히 슬랩의 그래뉼 수만큼 나오고 끝났는지를 확인합니다.
    fn scrub(&self, slab: u64, granules: u64) {
        let first = self.objs.scrub;
        for i in 0..granules {
            check("scrub frame", retype_at(slab, obj::FRAME, first + i) == 0);
        }
        check(
            "scrub covered the slab",
            retype_at(slab, obj::FRAME, first + granules) == err::EXHAUSTED,
        );
        check("scrub release", cap_revoke(slab as i64) == 0);
    }

    /// 자리의 태스크가 끝날 때까지 양보하며 기다리는 함수입니다. 정해진 횟수
    /// 안에 끝나지 않으면 `false`
    fn ends(&mut self, id: Id) -> bool {
        let tcb = self.seat(id).tcb;
        for _ in 0..END_YIELDS {
            match tcb_state(tcb) {
                tcb_status::ENDED => return true,
                tcb_status::ALIVE => yield_now(),
                _ => return false,
            }
        }
        false
    }

    /// 볼트를 다시 띄우는 경로를 검증하는 함수입니다.
    ///
    /// 시드를 받지 않은 볼트를 볼트의 자리에 만들고, 그 CNode를 회수해 볼트를
    /// 끝낸 뒤, 서비스의 폴 루프가 쓰는 바로 그 함수로 회수와 소거와 다시
    /// 만들기를 돌립니다. 다시 뜬 볼트는 지워진 상태여야 하고 시드를 받지
    /// 않아야 합니다. 끝나면 자리를 비워, 서비스의 볼트가 같은 자리에서
    /// 처음부터 만들어지게 합니다. 이 검증의 볼트는 비밀을 쥔 적이 없습니다.
    #[cfg(feature = "vault")]
    fn test_vault_restart(&mut self) {
        use k0_vault::proto::{self, alg, request, state, status, status_word};

        use super::{call, copy_here};

        self.quiet = true;
        self.build_vault(0);
        let admin = copy_here(self.vault_ep(), rights::W, proto::ADMIN_BADGE);
        check("restart test admin cap", admin > 0);
        let ask = |op: u64, len: u64, nonce: u64| {
            let r = call(admin, ipc::timeout(5), [request::word(op, alg::NONE), len, nonce, 0]);
            check("restart test answer", r.status == 0 && r.mr[3] == nonce);
            r.mr
        };
        let mr = ask(request::STATUS, 0, 1);
        check(
            "restart test fresh vault",
            mr[0] == status::OK && status_word::state(mr[1]) == state::FRESH,
        );

        // 볼트의 CNode에서 나온 것을 회수하면 볼트에 묶인 복사본이 사라져
        // 볼트가 종료됨. 수신을 기다리던 태스크라 커널 줄은 나오지 않음
        let old = self.vault.tcb;
        check("restart test end the vault", cap_revoke(self.vault.cnode) == 0);
        check("restart test vault ended", tcb_state(old) == tcb_status::ENDED);
        let nobody = call(admin, ipc::NONBLOCK, [request::word(request::STATUS, alg::NONE), 0, 9, 0]);
        check("restart test no receiver", nobody.status == err::WOULD_BLOCK);

        let mut sup = Supervisor::new(test_limits(), true);
        check("restart test poll", sup.poll(self));
        check(
            "restart test vault is back",
            sup.state(Id::Vault) == State::Up && sup.restarts(Id::Vault) == 1 && sup.state(Id::Terminal) == State::Up,
        );
        // 다시 만든 볼트는 같은 슬롯에 놓인 새 태스크임(자리를 다시 씀)
        check(
            "restart test seat reused",
            self.vault.tcb == old && tcb_state(old) == tcb_status::ALIVE,
        );

        // 다시 뜬 볼트는 지워진 상태로 시작하고, 재료가 충분하다고 적힌 시드를
        // 넘겨도 받지 않음. 넘기는 값은 누구나 아는 값임
        let mr = ask(request::STATUS, 0, 2);
        check(
            "restart test vault is zeroized",
            mr[0] == status::OK && status_word::state(mr[1]) == state::ZEROIZED,
        );
        for i in 0..proto::INIT_LEN {
            let byte = if i < 32 { 0x5A } else { [32u8, 0, 0, 0, 0, 0, 0, 0][i - 32] };
            // SAFETY: 관리자 요청 프레임은 루트에 쓰기 가능으로 매핑돼 있음
            unsafe { (place::ROOT_REQ as *mut u8).add(i).write_volatile(byte) };
        }
        let mr = ask(request::INIT, proto::INIT_LEN as u64, 3);
        for i in 0..proto::INIT_LEN {
            // SAFETY: 위와 같음
            unsafe { (place::ROOT_REQ as *mut u8).add(i).write_volatile(0) };
        }
        check("restart test seed refused", mr[0] == status::DENIED);
        let mr = ask(request::STATUS, 0, 4);
        check("restart test still zeroized", status_word::state(mr[1]) == state::ZEROIZED);

        self.retire_seat(Id::Vault);
        check("restart test drop admin", cap_delete(admin) == 0);
        self.quiet = false;
        put_str("root: vault restart test pass\n");
    }

    /// 서비스의 볼트를 만들고 부트 시드를 넘기는 함수입니다. (관리자
    /// 케이퍼빌리티, 시드를 넘긴 뒤의 볼트 상태 워드)를 줍니다.
    ///
    /// 진짜 부트 시드가 쓰이는 곳은 여기 한 번뿐입니다. 넘긴 뒤에는 루트 쪽의
    /// 사본과 관리자 요청 프레임을 지웁니다. 나중에 다시 띄우는 볼트는 이
    /// 함수를 거치지 않습니다.
    #[cfg(feature = "vault")]
    fn seed_vault(&mut self) -> (i64, u64) {
        use k0_vault::proto::{self, alg, request, status};
        use k0_vault::server::wipe;

        use super::{call, copy_here, take_boot_seed};

        self.build_vault(0);
        let admin = copy_here(self.vault_ep(), rights::W, proto::ADMIN_BADGE);
        check("service admin cap", admin > 0);
        // 여기서부터 이 볼트는 비밀을 쥠. 루트가 실패로 끝나면 지우게 해 둠
        LAST_SCRUB.store(self.objs.scrub, Ordering::Relaxed);
        LAST_SLAB.store(self.vault.slab, Ordering::Relaxed);

        let (mut seed, info) = take_boot_seed();
        for (i, byte) in seed.iter().chain(&info.to_le_bytes()).enumerate() {
            // SAFETY: 관리자 요청 프레임은 루트에 쓰기 가능으로 매핑돼 있음
            unsafe { (place::ROOT_REQ as *mut u8).add(i).write_volatile(*byte) };
        }
        wipe(&mut seed);
        let r = call(admin, ipc::timeout(5), [request::word(request::INIT, alg::NONE), proto::INIT_LEN as u64, 1, 0]);
        for i in 0..proto::INIT_LEN {
            // SAFETY: 위와 같음
            unsafe { (place::ROOT_REQ as *mut u8).add(i).write_volatile(0) };
        }
        check("service seed delivered", r.status == 0 && r.mr[3] == 1);
        put_str(match r.mr[0] {
            status::OK => "root: vault seeded\n",
            status::NO_ENTROPY => "root: vault has no seed (boot seed has no entropy)\n",
            status::UNSUPPORTED => "root: vault has no seed (no algorithm in this image)\n",
            _ => super::fail("service seed"),
        });
        let r = call(admin, ipc::timeout(5), [request::word(request::STATUS, alg::NONE), 0, 2, 0]);
        check("service vault status", r.status == 0 && r.mr[0] == status::OK && r.mr[3] == 2);
        (admin, r.mr[1])
    }

    /// 적대적 태스크 둘을 터미널의 자리에서 돌리며 터미널을 다시 띄우는 경로를
    /// 검증하는 함수입니다.
    ///
    /// 둘 다 폴트로 끝나야 하고(그동안 낸 줄과 폴트 수는 시험 하니스가 확인함),
    /// 끝날 때마다 폴 루프가 쓰는 바로 그 함수가 자리를 회수합니다. 첫 번째
    /// 뒤에는 한도 안이라 다음 것을 만들고, 두 번째 뒤에는 한도를 다 써서
    /// 만들지 않습니다. 볼트는 이 감독자에게 맡기지 않습니다(터미널이
    /// 내려갔다고 서비스의 볼트를 지우면 안 됨). 끝나면 자리가 비어 있습니다.
    fn test_terminal_restart(&mut self) {
        self.quiet = true;
        let mut sup = Supervisor::new(test_limits(), false);
        self.build_terminal();
        check("first hostile task ended", self.ends(Id::Terminal));
        check("terminal restart poll", sup.poll(self));
        check(
            "second hostile task started",
            sup.state(Id::Terminal) == State::Up && sup.restarts(Id::Terminal) == 1 && self.starts == 2,
        );
        check("second hostile task ended", self.ends(Id::Terminal));
        check("terminal restart last poll", !sup.poll(self));
        check(
            "terminal seat is empty",
            sup.state(Id::Terminal) == State::Down(Why::Spent) && self.term.tcb == 0 && self.starts == 2,
        );
        self.quiet = false;
        put_str("root: terminal restart test pass\n");
    }
}

impl Host for Sys<'_> {
    fn ended(&mut self, id: Id) -> bool {
        let tcb = self.seat(id).tcb;
        // 아직 한 번도 만들지 않은 자리(부팅 자가 시험에서만 있음)
        if tcb == 0 {
            return false;
        }
        match tcb_state(tcb) {
            tcb_status::ALIVE => false,
            tcb_status::ENDED => true,
            _ => super::fail("service task state"),
        }
    }

    fn input_present(&mut self) -> bool {
        // 버리는 플래그 없이 물음. 받아 둔 바이트가 있으면 하나를 가져가지만,
        // 새 터미널은 시작하면서 그때까지의 입력을 어차피 버림
        console_read(slot::CONSOLE, NONBLOCK).0 != err::NO_DEVICE
    }

    fn retire(&mut self, id: Id) {
        self.retire_seat(id);
    }

    fn rebuild(&mut self, id: Id) {
        match id {
            Id::Terminal => self.build_terminal(),
            #[cfg(feature = "vault")]
            Id::Vault => self.build_vault(1),
            #[cfg(not(feature = "vault"))]
            Id::Vault => super::fail("service without a vault"),
        }
    }

    fn line(&mut self, line: Line) {
        if !self.quiet {
            line.write(put_str);
        }
    }
}

/// 서비스를 시작하는 함수입니다. 시작했으면 돌아오지 않습니다.
///
/// 콘솔 입력 경로가 없는 기계에서는 터미널을 띄울 까닭이 없으므로 한 줄을
/// 남기고 돌아갑니다(쓰지 않게 된 부트 시드는 지움).
pub fn start(b: &Boot) {
    // 빌드의 산출물이라도 믿지 않고 실제 그래뉼로 다시 확인함
    let p = plan();
    if let Err(step) = p.check(b.frame_size) {
        super::fail(step)
    }
    let at = (&raw const PLAN) as u64;
    check("plan in data", in_data(b, at) && in_data(b, at + size_of::<k0_plan::Plan>() as u64 - 1));
    check("plan matches features", p.has(Role::Vault).is_some() == cfg!(feature = "vault"));
    if console_read(slot::CONSOLE, NONBLOCK).0 == err::NO_DEVICE {
        #[cfg(feature = "vault")]
        {
            let (mut seed, _) = super::take_boot_seed();
            k0_vault::server::wipe(&mut seed);
        }
        put_str("root: no console input, terminal not started\n");
        return;
    }
    let ut = super::late_untyped(b);
    let mut sys = Sys::new(ut, b);
    // 루트만 쥐는 엔드포인트. 메시지는 오지 않으므로 수신은 기한으로만 끝남
    let wait = retype(ut, obj::ENDPOINT);
    check("service wait endpoint", wait > 0);

    #[cfg(feature = "vault")]
    let (admin, before) = {
        sys.test_vault_restart();
        sys.seed_vault()
    };
    sys.test_terminal_restart();
    #[cfg(feature = "vault")]
    {
        use k0_vault::proto::{alg, request, status};
        // 볼트는 살아 있고 상태가 그대로임. 관리자 권한은 여기서 내려놓음
        let r = super::call(admin, ipc::timeout(5), [request::word(request::STATUS, alg::NONE), 0, 3, 0]);
        check("vault survived the hostile task", r.status == 0 && r.mr[0] == status::OK && r.mr[1] == before);
        check("drop admin cap", cap_delete(admin) == 0);
    }

    // 터미널의 시작 줄이 이 줄의 한가운데에 끼어들지 않게 먼저 찍음. 터미널을
    // 재개하는 것은 그 뒤의 마지막 단계임
    put_str("root: service started\n");
    sys.build_terminal();

    // 감독: 기한이 될 때마다 두 서비스가 끝났는지 묻고 정책대로 함. 루트는
    // 서비스가 쥔 것에서는 기다리지 않으므로 서비스가 루트를 붙잡아 둘 수 없음
    let limits = Limits {
        backoff: p.supervise.backoff.as_slice(),
        period: p.supervise.period_ticks,
    };
    let mut sup = Supervisor::new(limits, p.has(Role::Vault).is_some());
    loop {
        check(
            "supervisor wait",
            recv(wait, ipc::timeout(p.supervise.poll_wait_ticks)).status == err::TIMEOUT,
        );
        if !sup.poll(&mut sys) {
            break;
        }
    }
    // 감독할 것이 남지 않았음. 기한 없이 기다려 커널이 쉬게 함
    loop {
        let _ = recv(wait, 0);
    }
}

/// `va`가 이미지의 쓰기 가능한 프레임 안인지 보는 함수입니다. 그런 프레임은
/// 격리된 태스크의 주소 공간에 매핑되지 않습니다(make_aspace가 건너뜀).
fn in_data(b: &Boot, va: u64) -> bool {
    (b.image_first..b.image_end).map(super::desc).any(|d| {
        va >= d.base && va - d.base < b.frame_size && d.rights & rights::W != 0 && d.rights & rights::X == 0
    })
}
