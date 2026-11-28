//! 시스템 콜과 EL0 폴트의 커널 정책 모듈입니다.
//!
//! # Features
//! k0-arch의 EL0 벡터가 링크 계약으로 부르는 `k0_syscall` / `k0_fault` /
//! `k0_preempt` / `k0_leave`를 정의합니다. 격리의 핵심 규칙은 두 가지입니다.
//!
//! - 모든 슬롯 번호는 호출한 태스크 자신의 CNode(현재 TCB의 내장 슬롯이
//!   가리키는 것)에서만 해석합니다. 전역 CNode는 없으므로 다른 태스크의
//!   케이퍼빌리티를 번호로 가리킬 방법이 없습니다.
//! - 메모리나 다른 태스크를 바꾸는 시스템 콜은 반드시 그 대상의
//!   케이퍼빌리티를 받습니다. "현재 주소 공간" 같은 암묵 권한은 없습니다.
//!
//! 핸들러가 현재 태스크 자신을 종료시킬 수 있습니다(EXIT, 자기 CNode나
//! 주소 공간의 삭제, 자기가 든 untyped의 회수). 그래서 반환값 기록과 다음
//! 태스크 선택은 핸들러가 끝난 뒤(케이퍼빌리티 정리가 전부 끝난 뒤)
//! [finish]가 한곳에서 합니다. 종료된 태스크의 컨텍스트에는 반환값을 쓰지
//! 않고 소거만 합니다.
//!
//! 실행할 태스크가 없어도 커널은 정지하지 않습니다. 현재 태스크가 블록되거나
//! 종료됐는데 그 도메인에 준비된 태스크가 없으면 [wait_for_work]가 인터럽트를
//! 받으며 기다리고, 틱마다 기한이 지난 IPC 대기자를 깨웁니다. 그래서 한
//! 태스크가 마지막으로 블록되는 것만으로는 나머지 태스크의 타임아웃이 멈추지
//! 않습니다.
//!
//! 태스크는 시간 분할 도메인에 속하고, 분할 표가 정한 틱 동안에는 그 도메인의
//! 태스크만 실행됩니다(판정은 k0-part, 큐는 k0-sched). 도는 도메인에 준비된
//! 태스크가 없으면 다른 도메인에 준비된 태스크가 있어도 커널은 기다립니다.
//! 틱이 실행 중인 태스크를 끊었는데 들어온 도메인이 비어 있는 경우도 같은
//! 길로 기다립니다. EL0로 돌아가는 모든 길은 마지막에 [k0_leave]를 거칩니다.
//! 거기서 돌아갈 태스크가 지금 도는 도메인의 실행 중 태스크인지 확인하고, 틱을
//! 보호 구간만큼 일찍 받았으면 틱의 예정 시각까지 기다립니다.
//!
//! 커널을 `console-input`으로 빌드하면 콘솔 입력을 읽는 시스템 콜이 하나
//! 더 있습니다(CONSOLE_READ). 입력을 기다리며 잠든 태스크는 바이트가 도착했을
//! 때 깨어나고, 그 태스크만 남아 있는 동안 커널은 조용히 기다립니다(운영자의
//! 입력을 기다리는 것은 정상 상태라서 줄을 찍지 않음).
//!
//! # Errors
//! 미지의 시스템 콜 번호와 EL0 폴트는 호출한 태스크만 종료시킵니다.
//! 케이퍼빌리티 슬롯이나 사용자 페이지 테이블의 손상은 `k0_arch::fatal`로
//! 정지합니다.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, Ordering};

use k0_abi::err;
use k0_arch::earlycon::{EarlyCon, TaskLine};
use k0_arch::usermode::Context;
use k0_cap::{Cap, CapError, CNodeRef, Entry, Mapping, Slot};
use k0_task::{TaskState, Tcb};

use crate::object::{self, Reaper};

// ABI의 권한 비트와 k0-cap의 권한 비트는 같은 값이어야 함
const _: () = {
    assert!(k0_abi::rights::R == k0_cap::rights::R as u64);
    assert!(k0_abi::rights::W == k0_cap::rights::W as u64);
    assert!(k0_abi::rights::X == k0_cap::rights::X as u64);
    assert!(k0_abi::rights::ALL == k0_cap::rights::ALL as u64);
    assert!(k0_abi::bootinfo::slot::TCB == k0_cap::boot_slot::TCB);
    assert!(k0_abi::bootinfo::slot::ADDR_SPACE == k0_cap::boot_slot::ADDR_SPACE);
    assert!(k0_abi::bootinfo::slot::CONSOLE == k0_cap::boot_slot::CONSOLE);
    assert!(k0_abi::bootinfo::slot::CNODE == k0_cap::boot_slot::CNODE);
    assert!(k0_abi::bootinfo::slot::PART_CTL == k0_cap::boot_slot::PART_CTL);
};

/// EL0 svc 트랩의 시스템 콜 정책 함수입니다. (k0-arch가 링크 계약으로 호출)
///
/// 미지의 번호는 제로 트러스트 원칙대로 호출한 태스크를 종료시킵니다.
///
/// # Arguments
/// `ctx` - 사용자 컨텍스트, x8 = 번호, x0-x5 = 인자, x0(수신 계열은 x1-x5도) = 반환값
#[unsafe(no_mangle)]
extern "C" fn k0_syscall(ctx: &mut Context) {
    use k0_abi::syscall as nr;

    let a = [ctx.x[0], ctx.x[1], ctx.x[2], ctx.x[3], ctx.x[4], ctx.x[5]];
    // Some(v)는 x0에 쓸 반환값, None은 핸들러가 컨텍스트 기록을 이미 끝낸 경우
    let ret: Option<i64> = match ctx.x[8] {
        nr::DEBUG_PUTC => Some(sys_putc(a[0], a[1])),
        nr::YIELD => {
            ctx.x[0] = 0;
            // SAFETY: 벡터가 컨텍스트 저장을 마친 시스템 콜 컨텍스트임
            unsafe { k0_sched::rotate() };
            None
        }
        nr::EXIT => {
            // 태스크가 끝날 때마다 나오는 줄은 로그의 정해진 몫까지만 남김
            let _ = writeln!(TaskLine::begin(), "k0: task exited (code {})", a[0]);
            kill_current();
            None
        }
        nr::RETYPE => Some(sys_retype(a[0], a[1], a[2])),
        nr::MAP => Some(sys_map(a[0], a[1], a[2], a[3])),
        nr::UNMAP => Some(sys_unmap(a[0])),
        nr::TCB_CONFIGURE => Some(sys_tcb_configure(a[0], a[1], a[2], a[3], a[4], a[5])),
        nr::TCB_RESUME => Some(sys_tcb_resume(a[0])),
        nr::CAP_COPY => Some(sys_cap_copy(a[0], a[1], a[2], a[3], a[4])),
        nr::CAP_MOVE => Some(sys_cap_move(a[0], a[1], a[2])),
        nr::CAP_DELETE => Some(sys_cap_delete(a[0])),
        nr::CAP_REVOKE => Some(sys_cap_revoke(a[0])),
        nr::PART_SET_TABLE => Some(sys_part_set_table(a[0], a[1], [a[2], a[3], a[4], a[5]])),
        nr::PART_SET_DOMAIN => Some(sys_part_set_domain(a[0], a[1], a[2])),
        nr::UNTYPED_SPLIT => Some(sys_untyped_split(a[0], a[1], a[2])),
        nr::TCB_STATUS => Some(sys_tcb_status(a[0])),
        // IPC는 블록 경로에서 반환 레지스터를 미래의 상대가 기록하므로
        // 핸들러가 ctx 기록까지 직접 책임짐. false는 호출한 태스크가
        // 블록됐는데 준비된 태스크가 없다는 뜻이고, 그때는 커널이 기다림
        nr::SEND => {
            let switched = k0_ipc::sys_send(ctx);
            ipc_or_idle(ctx, switched)
        }
        nr::RECV => {
            let switched = k0_ipc::sys_recv(ctx);
            ipc_or_idle(ctx, switched)
        }
        nr::CALL => {
            let switched = k0_ipc::sys_call(ctx);
            ipc_or_idle(ctx, switched)
        }
        nr::REPLY_RECV => {
            let switched = k0_ipc::sys_reply_recv(ctx);
            ipc_or_idle(ctx, switched)
        }
        // 블록되면 반환 레지스터는 깨우는 쪽이 쓰므로 IPC와 같은 길을 탐
        #[cfg(feature = "console-input")]
        nr::CONSOLE_READ => {
            let switched = k0_ipc::console::sys_console_read(ctx);
            ipc_or_idle(ctx, switched)
        }
        other => {
            let _ = writeln!(TaskLine::begin(), "k0: unknown syscall {other}, killing task");
            kill_current();
            None
        }
    };
    finish(ctx, ret);
    k0_leave();
}

/// EL0 동기 폴트의 격리 정책 함수입니다. (k0-arch가 링크 계약으로 호출)
///
/// 폴트는 그 태스크의 결함이므로 시스템을 세우지 않고 해당 태스크만
/// 종료합니다(격리). 폴트를 핸들러 태스크에 IPC로 전달하는 구조는 설계된
/// 확장 지점입니다.
///
/// # Arguments
/// `ctx` - 폴트 시점의 사용자 컨텍스트(ELR = 폴트 명령)
/// `esr` - ESR_EL1 신드롬
/// `far` - FAR_EL1(어보트 계열에서만 의미 있음)
#[unsafe(no_mangle)]
extern "C" fn k0_fault(ctx: &mut Context, esr: u64, far: u64) {
    let ec = k0_arch::vectors::ec_name((esr >> 26) & 0x3F);
    let _ = writeln!(
        TaskLine::begin(),
        "k0: task fault {ec} (esr {esr:#x} elr {:#x} far {far:#x}), killing task",
        ctx.elr
    );
    kill_current();
    finish(ctx, None);
    k0_leave();
}

/// 타이머 틱의 선점 정책 함수입니다. (k0-arch가 EL0 IRQ 경로에서 링크
/// 계약으로 호출)
///
/// 판정은 스케줄러가 합니다(`k0_sched::on_tick`). 도는 도메인이 그대로면 그
/// 도메인의 기한이 지난 IPC 대기자를 먼저 깨운 뒤 현재 태스크를 끊을지 정하고,
/// 창의 경계면 현재 태스크를 자기 도메인의 큐에 세워 두고 들어오는 도메인의
/// 태스크를 실행합니다. 틱은 실행 중인 태스크를 끊고 들어왔으므로 현재 태스크는
/// 기한 목록에 없습니다.
///
/// 틱이 언제나 다음 태스크로 돌리는 것은 아닙니다. 틱과 틱 사이에 CPU를 받은
/// 태스크는 처음 맞는 틱 하나를 넘깁니다. 그래서 틱 직전에 양보하거나 블록하는
/// 태스크가 뒤에 선 태스크에게 주기의 끝자락만 주는 일이 없고, CPU를 받은
/// 태스크는 온전한 한 주기 전에는 끊기지 않습니다.
///
/// 들어온 도메인에 준비된 태스크가 없으면 EL0로 돌아가지 않고 기다립니다.
/// 끊긴 태스크는 자기 도메인의 큐에 서 있고, 그 도메인의 다음 창에서
/// 이어집니다.
#[unsafe(no_mangle)]
extern "C" fn k0_preempt() {
    // SAFETY: 벡터가 사용자 컨텍스트 저장을 마친 EL0 IRQ/FIQ 컨텍스트이고,
    //         실행 중이던 태스크는 블록돼 있지 않아 깨울 대상이 아님
    let running = unsafe { k0_sched::on_tick(&mut |d, now| serve(d, now, None)) };
    if !running {
        wait_for_work(None);
    }
}

/// 도메인 하나의 밀린 일을 하는 함수입니다. 스케줄러가 그 도메인이 도는 틱과
/// 대기 루프에서 부릅니다.
///
/// 틱이 장치를 들여다보다 가져온 입력이 있으면 기다리는 태스크를 깨우고, 그다음
/// 기한이 지난 IPC 대기자를 깨웁니다. 둘 다 `d`의 태스크만 깨웁니다.
///
/// # Arguments
/// `d` - 지금 도는 도메인
/// `now` - 지금의 틱 수
/// `ctx` - 블록된 채 기다리는 현재 태스크의 컨텍스트를 호출자가 쥐고 있으면
/// 그 참조
fn serve(d: k0_sched::Domain, now: u64, mut ctx: Option<&mut Context>) {
    // SAFETY: 스케줄러의 사건 처리 중(EL0에서 들어온 예외의 핸들러)에만
    //         불리고, ctx가 Some이면 현재 태스크의 컨텍스트임
    unsafe {
        #[cfg(feature = "console-input")]
        k0_ipc::console::wake(d, ctx.as_deref_mut());
        k0_ipc::expire_timeouts(d, now, ctx.as_deref_mut());
    }
}

/// EL0로 돌아가기 직전의 마지막 확인 함수입니다. (시스템 콜과 폴트의 끝에서,
/// 그리고 k0-arch가 EL0 IRQ 경로의 끝에서 링크 계약으로 호출)
///
/// 돌아갈 태스크가 실행 중 상태이고 지금 도는 도메인의 태스크인지 확인합니다.
/// 아니면 커널의 상태가 어긋난 것이므로 정지합니다(창 밖의 태스크를 조용히
/// 실행하지 않음). 그다음 마지막으로 처리한 틱의 예정 시각까지 기다립니다.
/// 도메인이 바뀌는 틱은 보호 구간만큼 일찍 받으므로, 전환 작업이 그 안에
/// 끝났다면 다음 도메인은 언제나 틱의 예정 시각에 시작합니다. 그 밖의 경우에는
/// 이미 지난 시각이라 기다리지 않습니다.
#[unsafe(no_mangle)]
extern "C" fn k0_leave() {
    // SAFETY: 핸들러의 일이 끝난 예외 컨텍스트라 스케줄러 접근이 배타적이고
    //         current는 유효한 TCB임
    unsafe {
        let cur = k0_sched::current();
        if (*cur).state != TaskState::Running || k0_sched::domain_of(cur) != k0_sched::running_domain() {
            k0_arch::fatal("returning to a task outside its window");
        }
    }
    k0_arch::irq::hold_until_due();
}

/// 콘솔 입력이 도착했을 때의 정책 함수입니다. (k0-arch가 EL0 IRQ 경로에서
/// 링크 계약으로 호출)
///
/// 입력을 기다리는 태스크가 있으면 바이트를 전달하고 준비 큐의 끝에 넣습니다.
/// 실행 중이던 태스크는 그대로 이어서 실행됩니다(입력이 선점을 일으키지 않음).
/// 기다리는 태스크가 지금 도는 도메인의 태스크가 아니면 바이트는 버퍼에 남고,
/// 그 태스크의 도메인이 도는 틱에서 전달됩니다.
#[cfg(feature = "console-input")]
#[unsafe(no_mangle)]
extern "C" fn k0_console_event() {
    // SAFETY: 벡터가 사용자 컨텍스트 저장을 마친 EL0 IRQ 컨텍스트라 스케줄러
    //         접근이 배타적이고, 실행 중이던 태스크는 대기자가 아님
    unsafe { k0_ipc::console::wake(k0_sched::running_domain(), None) };
}

/// 핸들러가 끝난 뒤의 공통 종료 경로 함수입니다.
///
/// 이 시점에는 케이퍼빌리티 삭제에 따른 정리가 전부 끝나 있습니다(k0-cap이
/// 보류 목록을 비운 뒤에 반환함). 현재 태스크가 이번 진입 중에 종료됐으면
/// 그 컨텍스트를 소거하고 다음 태스크로 넘어갑니다. 준비된 태스크가 없으면
/// 생길 때까지 기다립니다. 준비 큐에는 살아 있는 태스크만 있으므로(종료
/// 처리가 큐에서 빼냄) 넘어간 태스크가 다시 종료 상태일 수는 없습니다.
///
/// # Arguments
/// `ctx` - 이번 진입을 일으킨 태스크의 컨텍스트
/// `ret` - 그 태스크의 x0에 쓸 반환값(살아 있을 때만 기록)
fn finish(ctx: &mut Context, ret: Option<i64>) {
    // SAFETY: 벡터가 컨텍스트 저장을 마친 시스템 콜/폴트 컨텍스트임
    unsafe {
        if k0_sched::current_is_dead() {
            // 종료된 태스크의 레지스터를 남기지 않음. ctx는 현재(종료된)
            // 태스크의 컨텍스트이고 그 TCB 프레임은 아직 재사용 전임
            *ctx = Context::zeroed();
            if !k0_sched::block_and_switch() {
                wait_for_work(Some(ctx));
            }
            return;
        }
    }
    if let Some(v) = ret {
        ctx.x[0] = v as u64;
    }
}

/// 현재 태스크를 종료 상태로 만드는 함수입니다.
///
/// 죽는 태스크가 보류한 응답 자격을 정리해 호출자가 NO_REPLY로 깨어나게
/// 합니다(영구 블록 방지). 다음 태스크로의 전환은 [finish]가 합니다.
/// 태스크에 묶인 케이퍼빌리티(CNode, 주소 공간)는 TCB 오브젝트가 삭제될
/// 때까지 남습니다.
fn kill_current() {
    // SAFETY: 벡터가 컨텍스트 저장을 마친 시스템 콜 컨텍스트이고 current는
    //         유효한 TCB임
    unsafe { k0_ipc::teardown(k0_sched::current()) };
}

/// IPC 처리 뒤에, 호출한 태스크가 블록됐는데 준비된 태스크가 없으면 생길
/// 때까지 기다리는 함수입니다.
///
/// # Arguments
/// `ctx` - 이번 진입을 일으킨 태스크의 컨텍스트
/// `switched` - IPC 처리 함수의 반환값(false = 블록됐고 전환할 태스크가 없음)
fn ipc_or_idle(ctx: &mut Context, switched: bool) -> Option<i64> {
    if !switched {
        wait_for_work(Some(ctx));
    }
    None
}

/// 실행할 태스크가 생길 때까지 인터럽트를 받으며 기다리는 함수입니다.
///
/// 세 경우에 부릅니다. 현재 태스크가 블록됐는데, 또는 종료됐는데 그 도메인에
/// 준비된 태스크가 없을 때, 그리고 틱이 실행 중이던 태스크를 끊었는데 들어온
/// 도메인에 준비된 태스크가 없을 때입니다. 코어를 세우지 않고 다음
/// 인터럽트까지 재웠다가 스케줄러에 묻습니다(`k0_sched::poll`). 틱이 지났으면
/// 스케줄러가 분할 표를 따라 도메인을 옮기고, 도는 도메인의 기한이 지난 IPC
/// 대기자를 깨우고, 준비된 태스크로 전환합니다. 깨어나는 태스크는 블록된 채
/// 기다리던 현재 태스크 자신일 수도 있습니다. 다른 도메인에 준비된 태스크가
/// 있어도 그 도메인의 창이 올 때까지는 실행하지 않습니다.
///
/// 지금 태스크를 깨울 수 있는 것은 타임아웃과 (입력 경로가 있는 이미지에서는)
/// 콘솔 입력, 그리고 분할 표가 여는 다른 도메인의 창뿐입니다. 셋 다 없으면 이
/// 함수는 돌아오지 않습니다(틱은 계속 처리함).
///
/// 깨어난 태스크가 틱에서 들어오는지 틱 사이에 들어오는지는 스케줄러가 틱
/// 번호를 보고 판단합니다.
///
/// # Arguments
/// `ctx` - 블록됐거나 종료된 현재 태스크의 컨텍스트. 틱이 끊은 태스크를 두고
/// 기다리는 경우에는 `None`(그 태스크는 블록돼 있지 않아 깨울 대상이 아님)
fn wait_for_work(mut ctx: Option<&mut Context>) {
    static WAITING: AtomicBool = AtomicBool::new(false);
    static STOPPED: AtomicBool = AtomicBool::new(false);
    let mut con = EarlyCon;
    // SAFETY: 예외 컨텍스트라 스케줄러 접근이 배타적이고 current는 유효한
    //         TCB임
    if ctx.is_none() && unsafe { (*k0_sched::current()).state } != TaskState::Ready {
        // 컨텍스트 없이 기다리는 것은 틱이 끊은 태스크가 큐에 서 있을 때뿐임
        k0_arch::fatal("waiting without a context while a task is not parked");
    }
    loop {
        // 대기에 들어갈 때마다 찍으면 로그를 채우므로 종류마다 처음 한 번만
        // 알림. 기한을 건 대기자가 없는 쪽은 회복할 길이 없는 상태이므로
        // 예전의 정지 메시지와 같은 머리말을 써서 눈에 띄게 함. 분할 중에는
        // 빈 창에서 기다리는 것이 정상이므로 기다린다는 줄은 찍지 않음. 다만
        // 어느 도메인에도 준비된 태스크와 기한을 건 대기자가 없고 입력을
        // 기다리는 태스크도 없으면 다른 창이 와도 실행할 것이 없으므로, 그
        // 정지만은 분할 중에도 알림
        // SAFETY: 시스템 콜/폴트/IRQ 컨텍스트라 스케줄러 접근이 배타적임
        if unsafe { k0_sched::partitioned() } {
            // SAFETY: 위와 같음
            let alive = unsafe { k0_sched::has_ready() || k0_sched::has_timed() } || console_waiting();
            if !alive && !STOPPED.swap(true, Ordering::Relaxed) {
                let _ = writeln!(con, "k0: all tasks stopped (none ready, no timeout pending)");
            }
        } else if unsafe { k0_sched::has_timed() } {
            if !WAITING.swap(true, Ordering::Relaxed) {
                let _ = writeln!(con, "k0: idle (waiting for a timeout)");
            }
        } else if console_waiting() {
            // 운영자의 입력을 기다리는 것은 정상 상태임. 줄을 찍으면 프롬프트
            // 뒤에 끼어들므로 아무것도 찍지 않음
        } else if !STOPPED.swap(true, Ordering::Relaxed) {
            let _ = writeln!(con, "k0: all tasks stopped (none ready, no timeout pending)");
        }
        // SAFETY: EL0에서 진입한 예외의 핸들러 안이라 사용자 컨텍스트가 TCB에
        //         저장돼 있고, 커널 스택은 최상단에서 시작해 여유가 있음.
        //         ctx가 Some이면 현재 태스크의 컨텍스트이며, 기한이 지났거나
        //         입력을 받은 현재 태스크의 반환값은 이 참조로만 기록됨
        unsafe {
            k0_arch::irq::wait_for_interrupt();
            if k0_sched::poll(&mut |d, now| serve(d, now, ctx.as_deref_mut())) {
                return;
            }
        }
    }
}

/// 콘솔 입력을 기다리는 태스크가 있는지 알려 주는 함수입니다. 입력 경로가 없는
/// 이미지에서는 언제나 false입니다.
fn console_waiting() -> bool {
    #[cfg(feature = "console-input")]
    return k0_ipc::console::waiting();
    #[cfg(not(feature = "console-input"))]
    false
}

/// 오브젝트의 PA를 커널 별칭 주소로 바꾸는 함수입니다.
fn kva(pa: u64) -> u64 {
    pa + k0_mm::KERNEL_VA_OFFSET
}

/// 호출한 태스크의 CNode를 주는 함수입니다.
///
/// # Errors
/// 태스크에 CNode가 묶여 있지 않으면 BAD_SLOT(어떤 슬롯도 가리킬 수 없음)
fn cspace() -> Result<CNodeRef, i64> {
    // SAFETY: 단일 코어의 시스템 콜 컨텍스트(DAIF 마스크)라 접근이 배타적이고
    //         current는 유효한 TCB임
    match unsafe { Tcb::cspace(k0_sched::current()) } {
        Ok(Some(c)) => Ok(c),
        Ok(None) => Err(err::BAD_SLOT),
        Err(_) => k0_arch::fatal("cap slot corrupt (cspace)"),
    }
}

/// 슬롯 내용을 읽는 함수입니다. 손상은 정지로 이어집니다.
fn read(slot: *mut Slot) -> Option<Entry> {
    // SAFETY: slot은 살아 있는 CNode나 TCB의 범위 안 슬롯이고 접근이 배타적임
    match unsafe { k0_cap::read(slot) } {
        Ok(e) => e,
        Err(_) => k0_arch::fatal("cap slot corrupt"),
    }
}

/// CNode에서 채워진 슬롯을 찾는 함수입니다.
///
/// # Errors
/// 0번, 범위 밖, 빈 슬롯은 전부 BAD_SLOT
fn lookup(cnode: &CNodeRef, index: u64) -> Result<(*mut Slot, Entry), i64> {
    let slot = cnode.slot(index).ok_or(err::BAD_SLOT)?;
    let entry = read(slot).ok_or(err::BAD_SLOT)?;
    Ok((slot, entry))
}

/// k0-cap의 에러를 ABI 에러 코드로 바꾸는 함수입니다.
///
/// # Errors
/// `Corrupt`는 커널 불변식 위반이므로 정지합니다
fn cap_err(e: CapError) -> i64 {
    match e {
        CapError::Empty => err::BAD_SLOT,
        CapError::Occupied => err::OCCUPIED,
        CapError::NotUntyped => err::NOT_UNTYPED,
        CapError::Exhausted => err::EXHAUSTED,
        CapError::NotCopyable => err::BAD_CAP,
        CapError::NoRights => err::NO_RIGHTS,
        CapError::BadBadge => err::BAD_BADGE,
        CapError::TooDeep => err::TOO_DEEP,
        CapError::BadSize => err::BAD_SIZE,
        CapError::PrepFailed | CapError::OutOfSlots | CapError::BadRegion => err::KERNEL_RESOURCE,
        CapError::Corrupt => k0_arch::fatal("cap derivation list corrupt"),
    }
}

/// Result를 시스템 콜 반환값으로 접는 함수입니다.
fn done(r: Result<(), i64>) -> i64 {
    match r {
        Ok(()) => 0,
        Err(e) => e,
    }
}

/// DEBUG_PUTC 시스템 콜 처리 함수입니다.
///
/// 쓰기 권한(W)이 있는 Console 케이퍼빌리티 제시가 필요합니다(암묵 권한
/// 없음). 출력 가능한 ASCII와 개행만 그대로 내보내고 나머지 바이트는 `?`로
/// 바꿔 터미널 제어 문자 주입을 막습니다.
///
/// 입력 경로가 있는 이미지에서, 읽기 권한(R)도 있는 케이퍼빌리티로 부르면
/// 백스페이스(0x08) 하나만 더 통과시킵니다. 운영자가 입력한 글자를 화면에서
/// 지우는 데 필요하고, 그 권한은 터미널 태스크만 받습니다. 백스페이스는 같은
/// 줄 안에서만 커서를 되돌리므로 이미 끝난 줄(커널의 줄 포함)은 건드리지
/// 못합니다.
///
/// # Arguments
/// `slot` - Console 슬롯(x0)
/// `byte` - 출력할 바이트(x1, 하위 8비트)
fn sys_putc(slot: u64, byte: u64) -> i64 {
    done((|| {
        let cn = cspace()?;
        let (_, e) = lookup(&cn, slot)?;
        let Cap::Console { rights } = e.cap else {
            return Err(err::BAD_CAP);
        };
        if rights & k0_cap::rights::W == 0 {
            return Err(err::NO_RIGHTS);
        }
        let b = byte as u8;
        let erase = cfg!(feature = "console-input") && b == 0x08 && rights & k0_cap::rights::R != 0;
        let safe = if b == b'\n' || (0x20..=0x7E).contains(&b) || erase { b } else { b'?' };
        EarlyCon.put_user_byte(safe);
        Ok(())
    })())
}

/// RETYPE 시스템 콜 처리 함수입니다.
///
/// untyped에서 오브젝트를 잘라내기 전에 해당 프레임을 TTBR1 별칭으로
/// 매핑하고 소거합니다(이전 내용 누설 차단, 회수된 메모리의 재사용 때도
/// 같음). 준비가 실패하면 케이퍼빌리티 상태는 변하지 않습니다. 새
/// 케이퍼빌리티는 호출자가 지정한 빈 슬롯에 들어가므로 커널은 빈 자리를
/// 찾지 않습니다.
///
/// # Arguments
/// `ut` - untyped 슬롯(x0)
/// `kind` - 오브젝트 타입(x1)
/// `dest` - 새 케이퍼빌리티를 받을 빈 슬롯(x2)
fn sys_retype(ut: u64, kind: u64, dest: u64) -> i64 {
    let kind = match kind {
        k0_abi::obj::FRAME => k0_cap::ObjKind::Frame,
        k0_abi::obj::PAGE_TABLE => k0_cap::ObjKind::PageTable,
        k0_abi::obj::TCB => k0_cap::ObjKind::Tcb,
        k0_abi::obj::ENDPOINT => k0_cap::ObjKind::Endpoint,
        k0_abi::obj::CNODE => k0_cap::ObjKind::CNode,
        k0_abi::obj::ADDR_SPACE => k0_cap::ObjKind::AddrSpace,
        _ => return err::BAD_TYPE,
    };
    done((|| {
        let cn = cspace()?;
        let ut = cn.slot(ut).ok_or(err::BAD_SLOT)?;
        let dest = cn.slot(dest).ok_or(err::BAD_SLOT)?;
        let prep = |pa: u64| -> Option<u64> {
            k0_mm::alias_object(pa).ok()?;
            // SAFETY: 방금 별칭 매핑을 확인한 커널 전용 구간이며, 자손이 없는
            //         untyped에서만 같은 자리가 다시 나오므로 살아 있는
            //         오브젝트와 겹치지 않음. 소거는 이전 내용의 누설을 차단함
            unsafe {
                core::ptr::write_bytes(kva(pa) as *mut u8, 0, k0_mm::GRANULE);
            }
            if kind == k0_cap::ObjKind::AddrSpace {
                // SAFETY: 시스템 콜 컨텍스트라 등록부 접근이 배타적임
                unsafe { k0_mm::addr_spaces() }.register(pa)
            } else {
                Some(0)
            }
        };
        // SAFETY: 두 슬롯은 살아 있는 CNode의 범위 안 슬롯이고 접근이 배타적임
        unsafe { k0_cap::retype(ut, dest, kind, k0_mm::GRANULE as u64, prep) }.map_err(cap_err)
    })())
}

/// UNTYPED_SPLIT 시스템 콜 처리 함수입니다.
///
/// untyped에서 더 작은 자식 untyped를 잘라냅니다. 장부만 바꾸는 연산이라
/// 별칭 매핑도 소거도 등록부도 건드리지 않고, 커널 자원을 쓰지 않으므로
/// KERNEL_RESOURCE로 실패하지 않습니다. 잘라낸 메모리는 RETYPE가 오브젝트로
/// 만들 때 지워집니다. 그래뉼 수 검사는 RETYPE의 타입 검사처럼 슬롯 조회보다
/// 먼저입니다.
///
/// # Arguments
/// `ut` - untyped 슬롯(x0)
/// `granules` - 자식의 그래뉼 수(x1)
/// `dest` - 자식 untyped를 받을 빈 슬롯(x2)
fn sys_untyped_split(ut: u64, granules: u64, dest: u64) -> i64 {
    if granules == 0 {
        return err::BAD_SIZE;
    }
    done((|| {
        let cn = cspace()?;
        let ut = cn.slot(ut).ok_or(err::BAD_SLOT)?;
        let dest = cn.slot(dest).ok_or(err::BAD_SLOT)?;
        // SAFETY: 두 슬롯은 살아 있는 CNode의 범위 안 슬롯이고 접근이 배타적임
        unsafe { k0_cap::split(ut, dest, granules, k0_mm::GRANULE as u64) }.map_err(cap_err)
    })())
}

/// 슬롯에서 AddrSpace 케이퍼빌리티를 읽고 등록부로 살아 있음을 확인하는
/// 함수입니다. (루트 PA, asid, 세대)를 줍니다.
///
/// # Errors
/// AddrSpace가 아니면 BAD_CAP. 케이퍼빌리티는 있는데 등록부에 없으면 커널
/// 불변식 위반이므로 정지합니다
fn aspace_of(cn: &CNodeRef, index: u64) -> Result<(*mut Slot, u64, u64, u64), i64> {
    let (slot, e) = lookup(cn, index)?;
    let Cap::AddrSpace { root_pa, asid } = e.cap else {
        return Err(err::BAD_CAP);
    };
    // SAFETY: 시스템 콜 컨텍스트라 등록부 접근이 배타적임
    match unsafe { k0_mm::addr_spaces() }.get(asid) {
        Some((root, generation)) if root == root_pa => Ok((slot, root_pa, asid, generation)),
        _ => k0_arch::fatal("address space registry corrupt"),
    }
}

/// MAP 시스템 콜 처리 함수입니다.
///
/// 케이퍼빌리티 종류가 동작을 결정합니다. Frame은 리프 매핑, PageTable은
/// 경로의 첫 빈 레벨에 설치입니다. 대상 주소 공간은 제시한 AddrSpace
/// 케이퍼빌리티로만 정해지며 현재 설치된 TTBR0는 참조하지 않습니다(암묵
/// 권한 배제). Frame의 매핑 권한은 케이퍼빌리티의 권한 비트를 넘을 수
/// 없습니다. 실행 매핑(RX)은 X 권한이 있어야 하는데, X는 부트 시점의
/// 텍스트 프레임에만 있고 그 프레임에는 W가 없습니다. 재분류로 만든
/// 프레임은 W를 갖는 대신 X를 영영 가질 수 없습니다. 그래서 어떤 물리
/// 프레임도 한곳에서 쓰기 가능하면서 다른 곳에서 실행 가능할 수 없습니다.
/// 성공하면 케이퍼빌리티에 매핑 위치를 기록해 두었다가 해제와 삭제 때
/// 씁니다. 무효 항목을 유효하게 만드는 것뿐이라 TLB 무효화는 필요 없습니다.
///
/// # Arguments
/// `slot` - 케이퍼빌리티 슬롯(x0)
/// `va` - 사용자 VA(x1)
/// `perm` - Frame 권한(x2, PageTable은 무시)
/// `aspace` - 대상 AddrSpace 슬롯(x3)
fn sys_map(slot: u64, va: u64, perm: u64, aspace: u64) -> i64 {
    use k0_cap::rights::{R, W, X};

    done((|| {
        let cn = cspace()?;
        let (_, root, asid, generation) = aspace_of(&cn, aspace)?;
        let (s, e) = lookup(&cn, slot)?;
        let g = k0_mm::GRANULE as u64;
        match e.cap {
            Cap::Frame { base, rights, map } => {
                if map.is_some() {
                    return Err(err::ALREADY_MAPPED);
                }
                let (uperm, need) = match perm {
                    k0_abi::perm::RO => (k0_mm::UserPerm::RoUser, R),
                    k0_abi::perm::RW => (k0_mm::UserPerm::RwUser, R | W),
                    k0_abi::perm::RX => (k0_mm::UserPerm::TextUser, R | X),
                    _ => return Err(err::BAD_PERM),
                };
                if rights & need != need {
                    return Err(err::NO_RIGHTS);
                }
                // SAFETY: root는 등록부가 살아 있다고 확인한 주소 공간의 루트고,
                //         걷게 되는 테이블은 전부 부트 윈도우 또는 재분류된
                //         (별칭 매핑된) 프레임임
                unsafe { k0_mm::user_map_frame(root, va, base, uperm) }.map_err(mmu_err)?;
                let map = Some(Mapping {
                    asid,
                    generation,
                    va,
                    level: 3,
                });
                // SAFETY: s는 방금 읽은 살아 있는 슬롯이고 매핑 기록만 바꿈
                unsafe { k0_cap::update(s, Cap::Frame { base, rights, map }) }.map_err(cap_err)
            }
            Cap::PageTable { base, map } => {
                if map.is_some() {
                    return Err(err::ALREADY_MAPPED);
                }
                // SAFETY: 위와 동일하고 base는 기록이 비어 있는(따라서 소거된)
                //         전용 테이블 프레임임
                let level =
                    unsafe { k0_mm::user_install_table(root, va, base) }.map_err(mmu_err)?;
                let map = Some(Mapping {
                    asid,
                    generation,
                    va: va & !(g - 1),
                    level: level as u8,
                });
                // SAFETY: s는 방금 읽은 살아 있는 슬롯이고 매핑 기록만 바꿈
                unsafe { k0_cap::update(s, Cap::PageTable { base, map }) }.map_err(cap_err)
            }
            _ => Err(err::BAD_CAP),
        }
    })())
}

/// UNMAP 시스템 콜 처리 함수입니다.
///
/// Frame은 자기 매핑을 지우고, PageTable은 주소 공간에서 연결을 끊은 뒤
/// 소거합니다. 소거는 기록이 낡았더라도(주소 공간이 먼저 사라졌더라도)
/// 항상 하므로, 매핑 기록이 비어 있는 PageTable은 언제나 전부 0입니다.
/// 그래서 떼어 낸 테이블을 다른 자리에 설치해도 옛 매핑이 따라가지
/// 않습니다.
///
/// # Arguments
/// `slot` - Frame 또는 PageTable 슬롯(x0)
fn sys_unmap(slot: u64) -> i64 {
    done((|| {
        let cn = cspace()?;
        let (s, e) = lookup(&cn, slot)?;
        match e.cap {
            Cap::Frame { base, rights, map } => {
                let m = map.ok_or(err::BAD_STATE)?;
                // SAFETY: 시스템 콜 컨텍스트이고 s는 살아 있는 슬롯임
                unsafe {
                    object::unmap_frame(base, &m);
                    k0_cap::update(
                        s,
                        Cap::Frame {
                            base,
                            rights,
                            map: None,
                        },
                    )
                }
                .map_err(cap_err)
            }
            Cap::PageTable { base, map } => {
                let m = map.ok_or(err::BAD_STATE)?;
                // SAFETY: 시스템 콜 컨텍스트이고, 연결을 끊은 뒤(또는 주소
                //         공간이 사라져 도달 불가능해진 뒤)의 테이블은 이
                //         케이퍼빌리티만이 가리키는 전용 프레임임
                unsafe {
                    object::uninstall_table(base, &m);
                    k0_mm::zero_table(base);
                    k0_mm::flush_user_tlb();
                    k0_cap::update(s, Cap::PageTable { base, map: None })
                }
                .map_err(cap_err)
            }
            _ => Err(err::BAD_CAP),
        }
    })())
}

/// 런타임 매핑 경로의 MmuError를 ABI 에러 코드로 바꾸는 함수입니다.
///
/// # Errors
/// `BadTable`은 페이지 테이블 손상을 의미하므로 fail-secure 정지합니다
fn mmu_err(e: k0_mm::MmuError) -> i64 {
    match e {
        k0_mm::MmuError::Misaligned | k0_mm::MmuError::NullPage => err::BAD_VA,
        k0_mm::MmuError::Overlap => err::OVERLAP,
        k0_mm::MmuError::MissingTable => err::MISSING_TABLE,
        k0_mm::MmuError::BadTable => k0_arch::fatal("user page table corrupt"),
        _ => err::KERNEL_RESOURCE,
    }
}

/// 목적지 CNode를 가리키는 케이퍼빌리티에서 목적지 슬롯을 얻는 함수입니다.
///
/// 목적지는 언제나 CNode 케이퍼빌리티로 지목하고, 그 케이퍼빌리티가 말하는
/// 슬롯 수 안에서만(0번 제외) 고릅니다. 슬롯이 비어 있는지는 k0-cap이
/// 확인합니다.
///
/// # Errors
/// CNode가 아니면 BAD_CAP, 0번이거나 범위 밖이면 BAD_SLOT
fn dest_slot(cn: &CNodeRef, cnode_slot: u64, index: u64) -> Result<*mut Slot, i64> {
    let (_, e) = lookup(cn, cnode_slot)?;
    let Cap::CNode { base, slots } = e.cap else {
        return Err(err::BAD_CAP);
    };
    let n = usize::try_from(slots).map_err(|_| err::BAD_CAP)?;
    // SAFETY: 살아 있는 CNode 케이퍼빌리티는 별칭 매핑된 슬롯 배열을 가리킴
    let target = unsafe { CNodeRef::new(kva(base) as *mut Slot, n) };
    target.slot(index).ok_or(err::BAD_SLOT)
}

/// CAP_COPY 시스템 콜 처리 함수입니다.
///
/// # Arguments
/// `src` - 원본 슬롯(x0)
/// `cnode` - 목적지 CNode를 가리키는 슬롯(x1)
/// `index` - 목적지 CNode 안의 빈 슬롯(x2)
/// `mask` - 남길 권한 비트(x3)
/// `badge` - 붙일 배지(x4, 0 = 없음)
fn sys_cap_copy(src: u64, cnode: u64, index: u64, mask: u64, badge: u64) -> i64 {
    done((|| {
        if mask & !k0_abi::rights::ALL != 0 {
            return Err(err::BAD_PERM);
        }
        let cn = cspace()?;
        let (s, _) = lookup(&cn, src)?;
        let d = dest_slot(&cn, cnode, index)?;
        // SAFETY: 두 슬롯은 살아 있는 CNode의 범위 안 슬롯이고 접근이 배타적임
        unsafe { k0_cap::copy(s, d, mask as u8, badge, false) }.map_err(cap_err)
    })())
}

/// CAP_MOVE 시스템 콜 처리 함수입니다.
///
/// # Arguments
/// `src` - 원본 슬롯(x0)
/// `cnode` - 목적지 CNode를 가리키는 슬롯(x1)
/// `index` - 목적지 CNode 안의 빈 슬롯(x2)
fn sys_cap_move(src: u64, cnode: u64, index: u64) -> i64 {
    done((|| {
        let cn = cspace()?;
        let (s, _) = lookup(&cn, src)?;
        let d = dest_slot(&cn, cnode, index)?;
        // SAFETY: 두 슬롯은 살아 있는 CNode의 범위 안 슬롯이고 접근이 배타적임
        let r = unsafe { k0_cap::move_cap(s, d) }.map_err(cap_err);
        // 대기자가 쥔 Console이 다른 슬롯으로 옮겨졌으면 그 대기자를 바로 깨움
        console_recheck();
        r
    })())
}

/// CAP_DELETE 시스템 콜 처리 함수입니다.
///
/// 자손을 전부 지운 뒤 자신을 지웁니다. 원본을 지우면 오브젝트가 종료되고,
/// 그 오브젝트가 슬롯을 담고 있었으면(CNode, TCB) 안의 케이퍼빌리티까지
/// 연쇄적으로 정리됩니다. 호출자 자신이 종료되는 경우도 있으며 그 처리는
/// [finish]가 합니다.
///
/// # Arguments
/// `slot` - 삭제할 슬롯(x0)
fn sys_cap_delete(slot: u64) -> i64 {
    done((|| {
        let cn = cspace()?;
        let (s, _) = lookup(&cn, slot)?;
        // SAFETY: s는 살아 있는 슬롯이고, 파생 리스트로 이어진 슬롯은 전부
        //         살아 있는 CNode / TCB 안에 있으며 접근이 배타적임
        let r = unsafe { k0_cap::delete(s, &mut Reaper) }.map_err(cap_err);
        console_recheck();
        r
    })())
}

/// 케이퍼빌리티가 지워진 뒤, 콘솔 입력을 기다리던 태스크가 그 권한을 잃었으면
/// 바로 깨우는 함수입니다. 입력 경로가 없는 이미지에서는 아무 일도 하지
/// 않습니다.
///
/// 삭제와 회수가 끝난 뒤에 부릅니다(슬롯이 바뀌는 도중의 콜백 안에서는 부르지
/// 않음). 권한이 그대로면 대기자는 계속 기다립니다. 바이트가 이미 와 있었다면
/// 여기서 전달될 수도 있습니다.
fn console_recheck() {
    // SAFETY: 시스템 콜 컨텍스트라 스케줄러 접근이 배타적이고, 시스템 콜을
    //         부른 실행 중인 태스크는 대기자가 아님
    #[cfg(feature = "console-input")]
    unsafe {
        k0_ipc::console::wake(k0_sched::running_domain(), None)
    };
}

/// CAP_REVOKE 시스템 콜 처리 함수입니다.
///
/// 슬롯에서 파생된 케이퍼빌리티를 전부 지우고 슬롯 자신은 남깁니다.
/// untyped를 회수하면 거기서 잘라낸 오브젝트가 전부 종료되어 다음 RETYPE이
/// 그 메모리를 처음부터 다시 씁니다.
///
/// # Arguments
/// `slot` - 회수할 슬롯(x0)
fn sys_cap_revoke(slot: u64) -> i64 {
    done((|| {
        let cn = cspace()?;
        let (s, _) = lookup(&cn, slot)?;
        // SAFETY: sys_cap_delete와 동일
        let r = unsafe { k0_cap::revoke(s, &mut Reaper) }.map_err(cap_err);
        console_recheck();
        r
    })())
}

/// TCB_CONFIGURE 시스템 콜 처리 함수입니다.
///
/// 진입 컨텍스트는 커널이 강제합니다. SPSR은 항상 EL0t + DAIF 언마스크로
/// 기록되어 사용자에게서 PSTATE를 절대 받지 않습니다(권한 상승 차단). 새
/// 태스크의 주소 공간과 케이퍼빌리티 공간은 AddrSpace / CNode 케이퍼빌리티
/// 제시로만 지정할 수 있고, 두 케이퍼빌리티의 복사본이 TCB의 내장 슬롯에
/// 들어갑니다. 모든 검사를 통과한 뒤에 둘을 한꺼번에 기록하므로 한쪽만
/// 묶인 TCB는 생기지 않습니다. 구성은 Inactive 상태에서 한 번만
/// 허용됩니다(실행 중 재구성 금지).
///
/// # Arguments
/// `slot` - 재분류된 TCB의 슬롯(x0)
/// `entry` - 진입점 VA(x1, 4바이트 정렬)
/// `stack` - 스택 최상단 VA(x2, 16바이트 정렬)
/// `aspace` - AddrSpace 슬롯(x3)
/// `cnode` - CNode 슬롯(x4)
/// `arg` - 새 태스크가 x0으로 받을 값(x5)
fn sys_tcb_configure(slot: u64, entry: u64, stack: u64, aspace: u64, cnode: u64, arg: u64) -> i64 {
    let g = k0_mm::GRANULE as u64;
    // 비정렬 진입점은 첫 명령에서 PC 정렬 폴트가 되므로 구성 시점에 거부
    if entry % 4 != 0 || entry < g || entry >= 1u64 << 48 {
        return err::BAD_VA;
    }
    if stack % 16 != 0 || stack < g || stack > 1u64 << 48 {
        return err::BAD_VA;
    }
    done((|| {
        let cn = cspace()?;
        let (as_slot, root_pa, _, _) = aspace_of(&cn, aspace)?;
        let (cn_slot, cn_entry) = lookup(&cn, cnode)?;
        if !matches!(cn_entry.cap, Cap::CNode { .. }) {
            return Err(err::BAD_CAP);
        }
        let (_, t_entry) = lookup(&cn, slot)?;
        let Cap::Tcb { base } = t_entry.cap else {
            return Err(err::BAD_CAP);
        };
        let t = kva(base) as *mut Tcb;
        // SAFETY: base는 TCB 케이퍼빌리티가 가리키는 별칭 매핑된 전용 프레임이고
        //         소거 상태가 곧 유효한 Inactive TCB임. 상태는 raw 포인터로
        //         먼저 확인해, 실행 중인 TCB(그 컨텍스트의 가변 참조가 살아
        //         있음)와 겹치는 가변 참조를 만들지 않음. Inactive TCB는 어느
        //         큐에도 없고 현재 태스크도 아니므로 그 뒤의 가변 참조는
        //         유일함
        unsafe {
            if (*t).state != TaskState::Inactive {
                return Err(err::BAD_STATE);
            }
            // 검증과 기록이 분리돼 있어 실패하면 두 내장 슬롯 모두 빈 채로 남음
            k0_cap::copy_pair_bound(
                cn_slot,
                Tcb::slot(t, k0_task::TCB_SLOT_CSPACE),
                as_slot,
                Tcb::slot(t, k0_task::TCB_SLOT_VSPACE),
            )
            .map_err(cap_err)?;
            let t = &mut *t;
            t.ctx = Context::zeroed();
            t.ctx.elr = entry;
            t.ctx.sp = stack;
            t.ctx.spsr = 0; // EL0t, DAIF 언마스크, 커널이 강제
            t.ctx.x[0] = arg;
            t.ttbr0_pa = root_pa;
            // 새 태스크는 구성한 태스크의 도메인에 속함. 다른 도메인에 두려면
            // 제어 케이퍼빌리티가 필요함(PART_SET_DOMAIN)
            t.domain = k0_sched::domain_of(k0_sched::current()).id();
            t.state = TaskState::Stopped;
        }
        Ok(())
    })())
}

/// 슬롯에 시간 분할 제어 케이퍼빌리티가 있는지 확인하는 함수입니다.
///
/// # Errors
/// 슬롯이 비었거나 범위 밖이면 BAD_SLOT, 다른 종류면 BAD_CAP
fn part_ctl(cn: &CNodeRef, slot: u64) -> Result<(), i64> {
    let (_, e) = lookup(cn, slot)?;
    match e.cap {
        Cap::PartCtl => Ok(()),
        _ => Err(err::BAD_CAP),
    }
}

/// PART_SET_TABLE 시스템 콜 처리 함수입니다.
///
/// 표의 형식 검사는 k0-part가 합니다. 호출한 태스크 자신의 도메인이 표에
/// 없으면 거부합니다(실수로 자기 자신을 영영 멈추는 표를 막음). 표는 지금 틱의
/// 두 틱 뒤에 0번 항목부터 효력이 생깁니다.
///
/// # Arguments
/// `ctl` - PartCtl 슬롯(x0)
/// `count` - 항목 수(x1)
/// `regs` - 항목을 담은 레지스터 넷(x2-x5)
fn sys_part_set_table(ctl: u64, count: u64, regs: [u64; 4]) -> i64 {
    done((|| {
        let cn = cspace()?;
        part_ctl(&cn, ctl)?;
        let table = k0_sched::Table::decode(count, regs).map_err(|_| err::BAD_TABLE)?;
        // SAFETY: 시스템 콜 컨텍스트라 접근이 배타적이고 current는 유효한 TCB임
        unsafe {
            if !table.contains(k0_sched::domain_of(k0_sched::current())) {
                return Err(err::BAD_TABLE);
            }
            k0_sched::set_table(table);
        }
        Ok(())
    })())
}

/// PART_SET_DOMAIN 시스템 콜 처리 함수입니다.
///
/// 구성을 마치고 아직 시작하지 않은(Stopped) TCB의 도메인만 바꿉니다. 그
/// 상태의 TCB는 준비 큐에도 대기 큐에도 기한 목록에도 없으므로, 도메인마다
/// 따로 있는 목록과 어긋날 일이 없습니다. 도메인이 표에 있는지는 보지
/// 않습니다(표에 없는 도메인의 태스크는 실행되지 않을 뿐임).
///
/// # Arguments
/// `ctl` - PartCtl 슬롯(x0)
/// `slot` - TCB 슬롯(x1)
/// `domain` - 새 도메인(x2)
fn sys_part_set_domain(ctl: u64, slot: u64, domain: u64) -> i64 {
    done((|| {
        let cn = cspace()?;
        part_ctl(&cn, ctl)?;
        let d = u8::try_from(domain).ok().and_then(k0_sched::Domain::new).ok_or(err::BAD_DOMAIN)?;
        let (_, e) = lookup(&cn, slot)?;
        let Cap::Tcb { base } = e.cap else {
            return Err(err::BAD_CAP);
        };
        let t = kva(base) as *mut Tcb;
        // SAFETY: t는 TCB 케이퍼빌리티가 가리키는 전용 프레임의 별칭이고,
        //         Stopped인 TCB는 어느 목록에도 없음
        unsafe {
            if (*t).state != TaskState::Stopped {
                return Err(err::BAD_STATE);
            }
            k0_sched::assign(t, d);
        }
        Ok(())
    })())
}

/// TCB_RESUME 시스템 콜 처리 함수입니다.
///
/// 구성(Stopped)을 마친 TCB만 준비 큐에 넣습니다. 이미 큐에 있거나 실행
/// 중이거나 종료된 TCB는 거부되므로 같은 TCB가 큐에 두 번 들어갈 수
/// 없습니다.
///
/// # Arguments
/// `slot` - 재분류된 TCB의 슬롯(x0)
fn sys_tcb_resume(slot: u64) -> i64 {
    done((|| {
        let cn = cspace()?;
        let (_, e) = lookup(&cn, slot)?;
        let Cap::Tcb { base } = e.cap else {
            return Err(err::BAD_CAP);
        };
        let t = kva(base) as *mut Tcb;
        // SAFETY: t는 TCB 케이퍼빌리티가 가리키는 전용 프레임의 별칭이고,
        //         Stopped 검사로 큐 중복 진입이 차단됨. Stopped는 구성이 끝나
        //         두 내장 슬롯이 묶인 상태에서만 나옴
        unsafe {
            if (*t).state != TaskState::Stopped {
                return Err(err::BAD_STATE);
            }
            k0_sched::enqueue(t);
        }
        Ok(())
    })())
}

/// TCB_STATUS 시스템 콜 처리 함수입니다.
///
/// TCB 케이퍼빌리티가 가리키는 태스크가 시작 전인지, 살아 있는지, 끝났는지를
/// 돌려줍니다. 아무것도 쓰지 않으므로 실패한 호출도 성공한 호출도 슬롯, TCB,
/// 큐, 스케줄러를 그대로 둡니다. 끝난 까닭은 돌려주지 않습니다. 종료 코드와
/// 끝나는 방식은 끝나는 태스크가 고르는 값이라 그것으로 판단하게 두지
/// 않습니다. 대기 상태들도 구별해 주지 않습니다.
///
/// Dead는 최종 상태입니다(teardown은 Dead에서 바로 돌아오고, 구성은
/// Inactive, 재개는 Stopped만 받음). 그래서 주기적으로 묻는 쪽이 끝난 것을
/// 놓치는 일이 없습니다.
///
/// # Arguments
/// `slot` - TCB 슬롯(x0)
fn sys_tcb_status(slot: u64) -> i64 {
    use k0_abi::tcb_status as st;

    let state = (|| {
        let cn = cspace()?;
        let (_, e) = lookup(&cn, slot)?;
        let Cap::Tcb { base } = e.cap else {
            return Err(err::BAD_CAP);
        };
        let t = kva(base) as *const Tcb;
        // SAFETY: t는 살아 있는 TCB 케이퍼빌리티가 가리키는 전용 프레임의
        //         별칭이고 그 프레임은 케이퍼빌리티가 있는 동안 다른 것으로
        //         쓰이지 않음. 상태 필드 하나만 읽고 참조를 만들지 않으므로,
        //         호출한 태스크가 자기 자신을 물어도 저장된 컨텍스트와 겹치는
        //         참조가 생기지 않음
        Ok(unsafe { (*t).state })
    })();
    // 상태를 하나씩 적음. 상태가 늘면 여기서 컴파일이 멈추므로 어느 값으로
    // 보일지 정하지 않은 채 넘어가는 일이 없음
    match state {
        Err(e) => e,
        Ok(TaskState::Inactive | TaskState::Stopped) => st::NOT_STARTED,
        Ok(TaskState::Ready
        | TaskState::Running
        | TaskState::BlockedSend
        | TaskState::BlockedRecv
        | TaskState::BlockedReply
        | TaskState::BlockedCall) => st::ALIVE,
        #[cfg(feature = "console-input")]
        Ok(TaskState::BlockedConsole) => st::ALIVE,
        Ok(TaskState::Dead) => st::ENDED,
    }
}
