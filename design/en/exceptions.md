# Exceptions, system calls and fault isolation

<div align="center">

English | [한국어](../kr/exceptions_KR.md)

</div>

After the handoff, **kernel code runs only in response to an exception**. This note describes the vector table, how user state is saved and restored, how system calls are dispatched, and how a faulting task is contained. The code is in `crates/k0-arch/src/vectors.S`, `vectors.rs`, `usermode.rs` and `irq.rs`, and in `k0_syscall`, `k0_fault`, `k0_preempt`, `k0_leave`, `finish` and `wait_for_work` in `kernel/src/syscall.rs`. The note describes the current `main` branch (unreleased).

The following figure shows the path that the kernel follows for each kind of exception.

<p align="center">
  <img src="../../assets/exception-paths.svg" alt="The handling paths of a system call from EL0, a fault at EL0, an interrupt and an exception in the kernel">
</p>

## Mechanism and policy

`k0-arch` contains the **mechanism**: saving registers, decoding the exception, acknowledging interrupts. The decisions live in the **kernel binary**. `k0-arch` declares three external functions, `k0_syscall`, `k0_fault` and `k0_preempt`, and the kernel binary defines them. Every policy that affects a task is therefore in one file, `kernel/src/syscall.rs`. Object finalization after a capability is removed (the `Reaper` callback) is in `kernel/src/object.rs`.

## The vector table

AArch64 has 16 vector entries: four kinds of exception (synchronous, IRQ, FIQ, SError) for each of four origins. K0 gives each entry one of four behaviors. The kernel takes only IRQs (never FIQs), so a FIQ is a state that should not happen. The FIQ entries call a dispatcher that prints `k0: UNEXPECTED fiq intid=0` and parks. The following table lists the behavior of each entry.

| Origin | Sync | IRQ | FIQ | SError |
| --- | --- | --- | --- | --- |
| EL1 using `SP_EL0` | fatal | fatal | fatal | fatal |
| EL1 using `SP_EL1` | fatal | handled, returns | unexpected, parks | fatal |
| EL0, AArch64 | saved, handled, returns | saved, handled, returns | saved, unexpected, parks | fatal |
| EL0, AArch32 | fatal | fatal | fatal | fatal |

The kernel only ever runs on `SP_EL1`, so the `SP_EL0` row should never fire. K0 runs no 32-bit code. An SError means the hardware reported an asynchronous error. The kernel does not try to recover from one.

### The fatal path

A fatal entry **does not trust the stack pointer**, because the fault may have been a stack overflow. It switches to a dedicated 8 KiB exception stack and calls `exception_fatal`, which prints the vector kind, `ESR_EL1` with a decoded exception class, `ELR_EL1`, `FAR_EL1` and `SPSR_EL1`, then parks the core. The output uses only raw string and hexadecimal printing, so it also works for a fault before the jump to the higher half.

### Invariant violations: `k0_arch::fatal`

The fatal vector path above is for exceptions the CPU raises. `k0_arch::fatal` is for the kernel's own checks. When kernel-only data cannot be in the state it is in (a capability slot that does not decode, a broken derivation list link, a corrupt user page table, a corrupt ready, endpoint or reply link), continuing would mean making access decisions from damaged state.

`fatal` masks all exceptions, prints `k0: FATAL <what>` and parks the core with a `wfe` loop. It does not switch stacks and prints no registers, because it is called from ordinary kernel code on a valid stack. The boot test fails if `k0: FATAL` appears.

### Interrupts while in the kernel

An IRQ taken at EL1 saves the caller-saved registers on the kernel stack, calls the handler and returns. While the kernel handles an exception it keeps interrupts masked, with one exception: the idle wait in `wait_for_work` (see [The finish path](#the-finish-path)). The kernel itself is never preempted.

The idle wait opens only the I bit, for one pending interrupt, by `k0_arch::irq::wait_for_interrupt` (`wfi` with IRQs masked, then a short unmask). This is safe for three reasons. First, the whole EL0 context, including `ELR_EL1` and `SPSR_EL1`, is already saved in the TCB, so the nested EL1 IRQ may overwrite both registers without losing anything. Second, the handler runs on the kernel stack, which has plenty of room because the exception entry starts at the top of it. Third, the mask is set again right after the interrupt, so no other kernel code runs with interrupts open.

### Vectors at EL2

If the kernel is entered at EL2, the boot code sets up the EL2 state itself, drops to EL1 once and never returns to EL2. It installs an EL2 vector table before the drop. An entry into EL2 for any reason records the cause and parks the core. After the drop, a trap to EL2 is not part of the design, so **it parks the whole machine by design**: the kernel does not try to handle or recover from it. When the kernel is entered at EL1 there is no EL2 code.

## Saving and restoring user state

When an exception arrives from EL0, the entry stub saves `x0` and `x1` on the kernel stack and jumps to `__lower_common` with the handler's address. `__lower_common` loads the global pointer `__current_context`, which always points at the current task's saved context inside its TCB, and stores the whole user state there. The layout of the saved context is as follows:

| Offset | Content |
| --- | --- |
| 0 to 240 | `x0` to `x30` |
| 248 | `SP_EL0`, the user stack pointer |
| 256 | `ELR_EL1`, the user program counter |
| 264 | `SPSR_EL1`, the user processor state |
| 272 | `TPIDR_EL0` |
| 280 | `TPIDRRO_EL0` |

The thread pointer registers are saved too, so that one task's thread pointer never shows up in another task. The Rust `Context` struct must match these offsets exactly. Compile-time assertions in `usermode.rs` check every field offset and the total size of 288 bytes, so a mismatch fails the build.

The handler receives a mutable reference to this context and may change it: write return values, advance the program counter, or point `__current_context` at another task. When the handler returns, execution falls through into `__user_restore`. It loads `__current_context` again and restores the user state from whatever context it now names. That is why **a task switch is just a pointer change** (see [scheduling.md](scheduling.md)).

The very first entry to EL0 at handoff uses the same restore path. That entry, `enter_user`, masks all of DAIF before it loads `ELR_EL1` and `SPSR_EL1`. At boot the timer is already running, and an interrupt between those register writes and the `eret` would overwrite both registers with EL1 values. On the normal path through an exception entry the mask is already set. `k0_sched::handoff` masks interrupts even earlier, before the scheduler reads the tick number for the first time. A tick that was counted between that read and the entry to EL0 would leave the scheduler one tick behind the timer. A tick that becomes pending while the mask is set is taken right after the entry to EL0 as an ordinary tick.

FP/SIMD registers are not part of the context. They do not need to be, because every FP/SIMD instruction at EL0 traps (see [hardening.md](hardening.md)).

## Synchronous exceptions from EL0

`el0_sync` reads `ESR_EL1` and decides by exception class as follows:

- **System call**: an `SVC` from AArch64 goes to `k0_syscall`. The CPU has already set the return address to the instruction after `svc`.
- **Skipped instruction**: a trapped `WFI` or `WFE` is skipped. The return address moves past the instruction and the task continues. The scheduler state does not change, but this path passes the exit check like every other (see [The exit check](#the-exit-check)).
- **Fault**: everything else is a fault: aborts, undefined instructions, trapped system register accesses, FP/SIMD use, alignment faults, `brk` and the rest. It goes to `k0_fault` together with `FAR_EL1`.

## System calls

The system call number is in `x8`. Arguments are in `x0` to `x5`, and the result comes back in `x0`. IPC receive calls also return data in `x1` to `x5`. Errors are negative values (see `k0_abi::err`). Every slot argument is a slot number in the calling task's own CNode and means nothing in any other task's CNode (see [capabilities.md](capabilities.md)). The source of truth for numbers and arguments is `crates/k0-abi/src/lib.rs`. The system calls are listed in the following table.

| Number | Call | Description |
| --- | --- | --- |
| 0 | `DEBUG_PUTC` | write one filtered byte to the boot log, and to the console in an image built with a console driver; needs a `Console` capability with the write right |
| 1 | `YIELD` | go to the back of the ready queue |
| 2 | `EXIT` | terminate the calling task |
| 3 | `RETYPE` | create a kernel object from untyped memory, into a destination slot the caller names |
| 4 | `MAP` | map a frame or install a page table in the address space named by an `AddrSpace` capability |
| 5 | `TCB_CONFIGURE` | set a new task's entry point, stack, address space, capability space and `x0` argument |
| 6 | `TCB_RESUME` | start a configured task |
| 7 | `SEND` | send a message |
| 8 | `RECV` | receive a message |
| 9 | `CALL` | send and wait for the reply |
| 10 | `REPLY_RECV` | reply, then receive the next message |
| 11 | `UNMAP` | remove a frame's mapping, or detach and zero a page table |
| 12 | `CAP_COPY` | copy a capability into another slot, optionally with fewer rights and a badge |
| 13 | `CAP_MOVE` | move a capability to another slot |
| 14 | `CAP_DELETE` | delete a capability and everything derived from it |
| 15 | `CAP_REVOKE` | delete everything derived from a capability and keep the capability |
| 16 | `CONSOLE_READ` | read one byte of console input (only in an image built with `console-input`, see below); needs a `Console` capability with the read right |
| 17 | `PART_SET_TABLE` | set the time partition table; needs the `PartCtl` capability (see [scheduling.md](scheduling.md#the-control-capability-and-the-two-system-calls)) |
| 18 | `PART_SET_DOMAIN` | put a task that has not run yet in a time partition domain; needs the `PartCtl` capability |
| 19 | `UNTYPED_SPLIT` | cut a smaller untyped capability of a given number of granules out of an untyped capability, into a destination slot the caller names (see [capabilities.md](capabilities.md#untyped-split)) |
| 20 | `TCB_STATUS` | ask whether a task has not started, is alive or has ended; needs a `Tcb` capability and changes nothing (see [scheduling.md](scheduling.md#asking-whether-a-task-ended)) |

`TCB_STATUS` is the only call whose successful result in `x0` is not always 0: it returns 0, 1 or 2 for the three answers, and a negative value is still an error.

> [!IMPORTANT]
> An unknown number is not just an error code. K0 treats it as a sign that the task is broken or hostile, prints `k0: unknown syscall N, killing task`, and terminates the caller.

The boot test requires exactly one such line.

## Fault isolation

A fault at EL0 is **the faulting task's problem**, not the system's. `k0_fault` prints one diagnostic line as follows:

```
k0: task fault dabort-lower (esr 0x92000046 elr 0x400398 far 0x0), killing task
```

It then calls `kill_current`, which runs the teardown described in [scheduling.md](scheduling.md#teardown). It removes the task from whatever queue it is in, cuts the reply links in both directions and marks the task `Dead`. Because the reply links are cut, the task waiting for this task's reply wakes with `NO_REPLY` (see [ipc.md](ipc.md)). `EXIT` and an unknown system call use the same path.

Nothing is sent to another task when a task ends this way. A task that holds the `Tcb` capability of the dead task can ask with `TCB_STATUS` and gets `ENDED`, without a reason (see [scheduling.md](scheduling.md#asking-whether-a-task-ended)).

### The finish path

Every system call and every fault ends in `finish`, which runs after the handler and after all capability cleanup. A handler can kill the calling task without a fault: `EXIT`, deleting its own CNode, address space or TCB, or revoking the untyped it came from. So `finish` decides what happens to the context only once everything else is done:

1. **The current task is Dead**: no return value is written into its context. The context is zeroed, so no register of a dead task survives, and the kernel switches to the next ready task of the same domain. If none is ready, it calls `wait_for_work` (see below).
2. **Any other case**: the return value is written to `x0`. IPC calls that block write their results later, when the partner acts.

Cleanup comes before the switch because a revoke can destroy the very address space or CNode the task was using. The next task must not run on top of half-finished cleanup.

When the running domain has no ready task (for example its last runnable task died, or every task is blocked), `wait_for_work` **keeps the kernel idle instead of stopping it**. In a loop it waits for the next interrupt with `k0_arch::irq::wait_for_interrupt` and then asks the scheduler (`k0_sched::poll`). The scheduler follows the time partition table if the tick number went up, wakes the waiters of the running domain that are due (console input first, then IPC timeouts through `k0_ipc::expire_timeouts`), and installs a ready task of that domain if there is one. A ready task of another domain is not run in its place (see [scheduling.md](scheduling.md#windows)). The same loop is used when a tick cut the running task at the end of its window and the incoming domain is empty. Timer ticks keep being counted and handled while the kernel idles. The nested EL1 IRQ is explained in [Interrupts while in the kernel](#interrupts-while-in-the-kernel). With no table set, the function prints two lines, each at most once per boot:

| Line | When |
| --- | --- |
| `k0: idle (waiting for a timeout)` | the first time the kernel idles while at least one waiter has a deadline |
| `k0: all tasks stopped (none ready, no timeout pending)` | the first time the kernel idles while no waiter has a deadline |

In the second state nothing can wake a task today, because there are no notification objects and no device interrupts for tasks other than console input. The machine stays idle. In an image with `console-input`, a task that waits for console input counts as a waiter: when that is the only thing left to wait for, the kernel prints nothing. A terminal image in service also has a timed waiter, the root task between two polls of its supervisor, and the first line was already printed once during the self-tests, so it prints nothing either. The second line is printed only when there is neither a timed waiter nor a console waiter. While a table that names a domain other than the root domain is set or pending, the first line is not printed, and the second is printed only when no domain has a ready task or a timed waiter and no task waits for console input. `tools/qemu-boot-test.sh` treats any line that starts with `k0: all tasks` as a failure.

### The exit check

Every return from an exception to EL0 passes one function, `k0_leave`: the end of `k0_syscall`, the end of `k0_fault`, the end of the IRQ path whatever the interrupt was, and the skipped `WFI` or `WFE`. It does two things:

1. It checks that the task about to be resumed is `Running` and belongs to the domain that is running now. If not, the scheduler state is broken, and the kernel halts with `k0: FATAL returning to a task outside its window` and does not run a task outside its window.
2. It spins until the instant of the last processed tick (`k0_arch::irq::hold_until_due`). That instant is in the future only when the tick was taken early, which happens before a change of domain. Otherwise it returns at once.

[scheduling.md](scheduling.md#the-guard-and-the-hold) explains what the early tick and the hold are for. The first entry to EL0 at handoff does not pass this function.

## Timer interrupts from EL0

The interrupt the kernel always enables is **the EL1 virtual timer**. An image built with `console-input` takes a second one, the console UART's receive interrupt (see below). Its interrupt number comes from the DTB, and the kernel uses no physical timer. The interrupt controller is GICv2 or GICv3, whichever the DTB says is the timer's interrupt parent. Before it writes anything, the driver checks the identification registers against that description and refuses to boot if they differ. See [dtb.md](dtb.md).

An IRQ taken from EL0 is saved the same way as a system call. The handler acknowledges the interrupt. If it was the timer, it works out the tick number from the counter, arms the next tick at its fixed instant and prints `k0: tick N`. In an image built with a console driver, the line also goes to the console; only the first 4 tick lines are logged. A timer interrupt that arrives before the instant it was armed for is not a tick: the handler arms the same instant again and nothing else happens. A handler that runs more than a period late skips the tick numbers in between (see [scheduling.md](scheduling.md#the-tick-clock-and-skipped-ticks)).

For a tick the handler then calls `k0_preempt`, which calls `k0_sched::on_tick`. Inside a window of the time partition table, the scheduler first wakes the waiters of the running domain that are due (`k0_ipc::expire_timeouts` for IPC timeouts), so a waiter whose deadline has passed is ready before the round-robin switch. It then moves the current task to the end of its domain's ready queue and runs the next ready task of that domain only if the slice rule says this tick cuts the current task, see [scheduling.md](scheduling.md#the-slice-rule). At the end of a window it parks the current task and enters the next domain. If that domain has no ready task, `k0_preempt` does not return to EL0 and waits in `wait_for_work`. With no table set there is one domain and every tick is a tick inside its window.

Spurious interrupt numbers 1020 to 1023 are ignored. Any other interrupt number, or any FIQ, cannot happen by design, so the kernel prints `k0: UNEXPECTED ...` and parks.

Once a tick has been counted, the handler also drains the console receive ring (an image with `console-input`), and after a task has started reading console input it stops printing the periodic tick lines (see [boot.md](boot.md)). Ticks, preemption and timeouts are unchanged.

## Console interrupt

An image built with `console-input` takes one more interrupt: the console UART's receive interrupt. The dispatcher tells the two apart by interrupt number (the timer's, then the console's), in the same function for IRQs taken at EL0 and at EL1. Anything else is still `k0: UNEXPECTED ...`. The console branch drains the UART into a ring of 256 bytes and never interprets a byte. It reports to the kernel binary through `k0_console_event`, a policy function like `k0_preempt`, which wakes a waiting `CONSOLE_READ` caller. The woken task goes to the end of its domain's ready queue, so input does not preempt a running task. Under a time partition table the byte is handed over only while the reader's domain runs. Otherwise it stays in the ring until the next tick at which that domain runs (see [scheduling.md](scheduling.md#console-input-under-a-table)).

The interrupt is bounded by the reader. When the ring is full the kernel masks the UART's receive interrupt itself and reopens it after the reader has taken half of the ring. A character with a break, framing or parity error uses no place in the ring, so it is counted by itself: after 256 of them in one tick the kernel masks the receive interrupt until the next tick. The same drain also runs once per tick, so input still arrives, up to a tick late, when the interrupt does not. A line that fires without a UART cause is switched off after 8 entries with `k0: console input off (interrupt N fired without a uart cause)`. The cut-off is covered only by host tests. Receive interrupts stay off until a task first reads console input with the read right.

`CONSOLE_READ` takes the `Console` slot in `x0` and flags in `x1` (`NONBLOCK` = 1, `FLUSH` = 2, a timeout in ticks in bits 63..32, other bits refused with `BAD_FLAGS`). It returns the byte in `x1`, and `x2` is 1 if input was lost right before this byte. Only one task can wait at a time, a second reader gets `BUSY`, and `NO_DEVICE` means there is no input path or it was turned off. A waiter whose capability is deleted, revoked or moved wakes at once with `REVOKED`.

## How it is tested

The root task self-tests start tasks that fault in each way that matters. They check that only the faulting task dies, that the code after the faulting instruction never runs, and that the root task and the other tasks continue. The faults are a store through a null pointer, an FP/SIMD instruction, a read of an address that is mapped only in the root task, a write to a read-only page, a branch into a stack page, and a read of a kernel address. The test also kills a task with one unknown system call, and checks that thread pointer registers stay separate per task.

`tools/qemu-boot-test.sh` counts the lines **exactly**. It requires exactly six `k0: task fault ` lines (overridable with `K0_BOOT_FAULTS`; an image with the terminal shows two more than the same image without it, 8 without the vault and 10 with it) and exactly one `k0: unknown syscall ` line, and it requires that the fault line for the root-only address shows that address in `far`. A task that is resumed after it was destroyed, or that dies for a different reason, adds or removes a line and fails the test.

The test also requires the ordered markers, among them `k0: task fault dabort-lower`, `k0: task fault fp-simd`, `k0: task fault iabort-lower`, `k0: unknown syscall 65535, killing task` and `root: fault isolation tests pass`. It fails on `k0: FATAL`, `k0: EXCEPTION`, `k0: PANIC` and `k0: UNEXPECTED`.

## Known gaps

> [!NOTE]
> A faulting task is always killed. Delivering the fault to a handler task over IPC, so that a pager or supervisor can respond, is planned but does not exist yet. What exists is `TCB_STATUS`: a holder of the task's `Tcb` capability can ask whether the task ended, and learns neither when nor why.

- Any exception at EL1 other than an interrupt is **fatal**. The kernel does not recover from its own faults: the fatal vector path prints a diagnosis and halts the whole system. A kernel invariant violation found by the kernel's own checks stops the system the same way through `k0_arch::fatal`.
- A task that faults or makes an unknown system call kills only itself. If no task is ready afterwards, the kernel idles instead of stopping (see [The finish path](#the-finish-path)). A task that waits without a timeout can still wait forever if its partner never acts, and the scheduler has no priority and no CPU budget (GHSA-q99x-2wrv-358p is still listed as affecting 0.1.0 and earlier). Isolation does not cover availability.
- The whole system still stops in these cases: `k0_arch::fatal` and the fatal vector path, a kernel panic, an SError taken from EL0, and a trap to EL2.
- The fault message **includes user addresses**. That is useful for debugging, but it goes to the boot log and, in an image built with a console driver, to the console. Every task holding a `Console` capability can also write to both.
