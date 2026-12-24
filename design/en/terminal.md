# Serial input and the operator terminal

<div align="center">

English | [한국어](../kr/terminal_KR.md)

</div>

This note describes how a person can talk to K0 over the serial line. The kernel receives bytes from the console UART and hands them to one task, the **terminal**, with the system call `CONSOLE_READ`. The terminal is the operator of the vault (see [vault.md](vault.md)): it shows the vault's state, makes the key and erases it. The code is in `crates/k0-conin` (the receive logic), `kernel/src/syscall.rs` (`CONSOLE_READ`), `userspace/k0-term` (the terminal), `userspace/k0-sup` (the policy that supervises the terminal and the vault) and `userspace/root-task/src/service.rs` (wiring, the check and the supervisor's loop).

> [!NOTE]
> Input and the terminal are optional and off by default. An image built without `console-input` has no receive code, no `CONSOLE_READ` and none of the log lines in this note. An image built without `terminal` has no terminal code.

## Purpose and scope

The vault of the previous note makes its key once from the boot seed and then only answers calls. Without an operator nobody can look at its state, and nobody can erase the key on purpose. The terminal closes this gap with a small, fixed text interface on the serial line.

Scope: one console UART, one reader at a time, one byte per call, and four vault operations for the operator (`STATUS`, `PUBLIC_KEY`, `KEYGEN`, `ZEROIZE`). The terminal cannot sign and cannot deliver a seed.

<p align="center">
  <img src="../../assets/terminal-flow.svg" alt="Bytes from the serial line go into a 256-byte receive ring in the kernel. The terminal task reads one byte per CONSOLE_READ call. The terminal holds two capabilities: a Console copy with read and write rights, and the vault endpoint with the send right and the operator badge.">
</p>

## Why the kernel receives

A user-space driver would need the UART's registers and its interrupt. K0 cannot delegate a device or an interrupt to a task yet. So the receive code runs in the kernel, at EL1, and the kernel gives the bytes to user space.

The kernel code is kept small and never interprets a byte. It does not know what a line, a command or a control key is. All of that is the terminal's job, in user space.

> [!NOTE]
> The receive code is still kernel code that an outside party drives. A user-space driver does not exist yet, because device and interrupt delegation does not exist yet.

The features are the following, and features only add:

| Feature of `k0-kernel` | Adds |
| --- | --- |
| `console-input` | The kernel's receive path for the console UART and `CONSOLE_READ`. It needs a console driver feature to do anything. Receive exists for PL011 and SBSA UART only. |
| `terminal` | The terminal task in the root task image, started as a service after the self-tests. It turns `console-input` on. With `vault` it is the vault's operator, and with `vault-ed25519` it can make an Ed25519 key. |

You can build and run it as follows:

```sh
$ cargo build -p k0-kernel --features console,terminal,vault-ed25519
$ cargo run -p k0-kernel --features console,terminal,vault-ed25519
```

QEMU shows the serial port on your terminal. Under `cargo run`, QEMU's own escape key is Ctrl-A (Ctrl-A x quits QEMU), so Ctrl-A never reaches K0 there.

## The receive path and its bounds

The kernel's UART driver puts every received byte into a ring of 256 bytes. The receive logic is a separate crate, `crates/k0-conin`, written against a small register trait, so that the host tests can drive it with a fake UART.

- **Receive interrupts stay off** until a task first reads console input with the right. That first read discards what the device holds. It also stops the periodic `k0: tick N` lines after one line `k0: tick lines off (console input in use)`. Ticks, preemption and timeouts keep working.
- **Bound on kernel work**: when the ring is full, the kernel masks the UART's receive interrupt itself. It reopens the interrupt after the reader has taken half of the ring. So the interrupt rate under a flood is bounded by the reader, not by the sender. A character with a break, framing or parity error is dropped and uses no place in the ring, so a full ring cannot bound it. The kernel counts these characters, and after 256 in one tick it masks the receive interrupt until the next tick (`DROP_MAX` in `crates/k0-conin`). Only the tick reopens it. Bytes that arrive in between wait in the device FIFO, up to a tick, and are marked as lost if it overruns.
- **A drain on every tick**: the same drain also runs once per tick, so input still arrives (up to a tick late) when the interrupt does not.
- **Loss is marked**: a FIFO overrun, a break, a framing error or a parity error is marked on the byte after the hole. `CONSOLE_READ` returns that mark to the reader.
- **The interrupt number** comes from the device tree (the `interrupts` property of the console node: one SPI, level, active high, of the discovered GIC) or, through the UEFI loader, from the ACPI SPCR table. It is printed in the platform line, for example `k0: platform con=pl011@0x9000000,irq33 ...`, and therefore pinned by `K0_PIN`. Pin strings made before this change no longer match and must be made again. A console node without a usable interrupt is not a boot refusal. Input is just off.
- **A wrong interrupt number costs only input**: an out-of-range or unavailable number gives `k0: console input off (...)` at boot. A line that keeps firing without a UART cause is switched off after 8 entries with `k0: console input off (interrupt N fired without a uart cause)`.

At boot the kernel prints `k0: console input on (pl011 irq 33)` or `k0: console input off (<reason>)`. The reasons are `no console`, `no receive driver for this uart`, `no usable interrupt in the device tree`, `register frame too small`, `console not attached`, `interrupt number out of range` and `interrupt not available`.

## CONSOLE_READ and the Console rights

`CONSOLE_READ` is system call number 16. It returns one byte per call.

| Register | In | Out |
| --- | --- | --- |
| x0 | the `Console` capability slot | 0 on success, or an error |
| x1 | flags | the byte |
| x2 | | 1 if input was lost right before this byte |

The flags are `NONBLOCK` (1) and `FLUSH` (2), and a timeout in ticks in bits 63 to 32. Any other bit is refused with `BAD_FLAGS`. `NO_DEVICE` (-24) means that there is no input path or that it was turned off.

The `Console` capability now has rights: **R** reads input and **W** writes output. `CAP_COPY` can only remove them. The root task's capability has W, and R only in images with `console-input`. `DEBUG_PUTC` needs W. The rights came with `bootinfo::VERSION` 4. The version is 5 now, because of the control capability of the time partitions in slot 5.

The output filter is unchanged, except for one thing: a `Console` capability with R (the terminal's) may also emit backspace (0x08). Every other control byte is still printed as `?`.

## Waiting and waking

Only one task can wait for input at a time. A second reader gets `BUSY` (-23). A reader that finds the ring empty and did not ask for `NONBLOCK` goes to sleep, with the timeout from its flags if there is one.

- **Waking on a byte**: a received byte wakes the waiter. It goes to the end of the ready queue of its domain. There is no preemption on input.
- **Only in the reader's window**: under a time partition table the byte is handed over only while the reader's domain runs. Otherwise it waits in the ring until the next tick at which that domain runs (see [scheduling.md](scheduling.md#console-input-under-a-table)). A terminal image runs with one domain, so this does not apply to it today.
- **Waking on a capability change**: a waiter whose capability is deleted, revoked or moved wakes at once with `REVOKED`.
- **Waking on a timeout**: a reader that gave a timeout in its flags is woken when it runs out (see [scheduling.md](scheduling.md) for timeouts).
- **Quiet idle**: when the only thing left to wait for is console input, the kernel prints nothing. `k0: all tasks stopped (none ready, no timeout pending)` is printed only when there is neither a timed waiter nor a console waiter. A terminal image in service has both: the terminal waits for input, and the root task waits with a timeout between two polls of the supervisor (see [Supervision](#supervision)).

## The terminal's wiring and the hostile-task check

A terminal image runs all self-tests first. Then the root task does the following:

1. It cuts one slab of memory for each service out of an untyped capability and, if a vault is built in, makes the objects that both services share (see [Supervision](#supervision)).
2. If a vault is built in, it tries the restart path of the vault on a vault that never gets a seed. The line is `root: vault restart test pass`.
3. It starts a new vault (if one is built in) and hands it the boot seed. The log line is `root: vault seeded`, or `root: vault has no seed (boot seed has no entropy)`, or `root: vault has no seed (no algorithm in this image)`.
4. It runs two hostile tasks wired exactly like the terminal, one after the other, in the place where the terminal will run. They must be refused and must end in a fault, and after each one the supervisor's code takes back everything the task was made of. The lines are `root: terminal console filter [...]`, `root: terminal wiring holds`, two `k0: task fault` lines and `root: terminal restart test pass`.
5. It checks that the vault is alive and in the same state as before the hostile tasks, and drops its own admin capability.
6. It prints `root: service started`, starts the terminal, and the banner follows. From here on it supervises the two services.

On a machine without an input path the root task prints `root: no console input, terminal not started`, starts no service and supervises nothing.

The terminal task has its own address space and two capabilities:

- a `Console` copy with R and W, and
- the vault endpoint with the send right and the operator badge.

The vault's response frame is mapped read-only for it. The vault decides from the badge and the operation alone which frame it reads or writes. The operator has a response frame and no request frame. A request that claims a body it cannot have is refused without touching memory.

This wiring is not written in `service.rs`. Which capability goes into which slot, where the frames are mapped, how large the slabs are and the limits of the supervisor are described in `userspace/root-task/src/system.toml`. A generator checks that file at build time and turns it into a table of data, and a fixed interpreter in the root task builds the services from the table (see [system-config.md](system-config.md)). The root task checks the table again before step 1.

The two hostile tasks are the check that the wiring means what it says. They are wired exactly like the terminal, and the root task expects both to be refused and to end in a fault. If one of them is not refused, the check fails.

> [!WARNING]
> There is no authentication on the serial line. Whoever holds the line is the operator and can do exactly the operator's four operations, including erasing the key. The operator cannot sign, cannot deliver a seed and cannot change the policy.

## Supervision

In a terminal image the root task supervises the terminal and the vault. After `root: service started` it does not block for ever. It asks the kernel at a fixed pace whether the two tasks are still alive, takes back everything an ended service was made of, and starts the service again a limited number of times. Images without `terminal` have none of this.

<p align="center">
  <img src="../../assets/supervision.svg" alt="The root task asks the kernel with TCB_STATUS at every second tick whether the terminal task and the vault task ended. Each service has a seat: a slab of 16 granules and a fixed range of root CNode slots. When a task has ended, the root task revokes the slab, erases the slab if it is the vault, waits, and builds the service again in the same slab and the same slots. After 3 restarts per boot a service stays down.">
</p>

The policy is the crate `userspace/k0-sup`. It is `no_std`, forbids `unsafe` code, has no dependencies and makes no system call. It reaches the outside only through the trait `Host`, which has five functions: ask whether a service ended, ask whether a console input path exists, retire a service, rebuild a service and print a line. The root task implements `Host` with system calls in `userspace/root-task/src/service.rs`, and the host tests implement it with a mock. The loop in service and the self-test at boot call the same function, `Supervisor::poll`.

### Seats

Each service has a **seat**. A seat is two things:

- **A slab**: a child untyped of 16 granules that the root task cuts with `UNTYPED_SPLIT` (see [capabilities.md](capabilities.md#untyped-split)). The address space with its page tables, the stack, the CNode and the TCB of the service all come from the slab. That is 14 granules with the 4 KiB granule and 8 with the 16 KiB granule.
- **A range of root CNode slots**: the first build of a seat fixes the range, and every later build uses the same slots. A build that does not end exactly at the end of the range fails the root task's check.

A rebuild therefore uses the same memory and the same slots, however often it happens. The slabs stay in the root task's CNode. No service gets an untyped capability. The size of a slab is the `slab_granules` of the service in `system.toml`, and the file of the repository gives each service 16 granules.

In an image with a vault, three objects that the services use are outside the slabs: the vault endpoint, the operator response frame and the admin request frame. So a rebuild of one service does not change the address space of the other, and the terminal's send capability to the vault endpoint stays valid when the vault is built again.

### The poll

The root task waits on an endpoint that only it holds. No message ever arrives there, so the wait can only end with `TIMEOUT`. It asks for a timeout of 1 tick, which ends at the second tick after the call, so there is one poll at every second tick. The root task never waits on anything a service holds, so a service cannot hold it up.

At each poll the supervisor asks `TCB_STATUS` for every service that is up (see [scheduling.md](scheduling.md#asking-whether-a-task-ended)). The terminal comes first. A service whose task is `ENDED` is **retired** in the same poll, whether or not it will be started again:

1. The root task revokes the slab. This removes the task, its CNode, its address space, the page tables and the stack in one call, and the `Tcb` slot must be empty afterwards.
2. For the vault, it erases the slab (see [vault.md](vault.md#when-the-vault-ends)).
3. It empties the slots of the seat. What is left there are copies of image frames, which do not come from the slab.
4. In an image with a vault, it unmaps the views of the shared frames. For the terminal that is the read-only view of the operator response frame. For the vault it is the view of the admin request frame and the response frame itself, and the root task then zeroes the response frame, which can still hold the last public key. The response frame is zeroed only when the vault is retired, not when the terminal is.

Then the policy decides what happens to the seat:

- **Restart budget**: each service is started again at most 3 times per boot. The two services have separate budgets, and a budget is never refilled. A restart counts when it is decided, not when it succeeds.
- **Waits**: the service is built again at the first poll after the one that saw the end for restart 1, at the fourth poll after it for restart 2, and at the sixteenth for restart 3. That is at least 2, 8 and 32 ticks, and a tick is one second.
- **No reason**: the policy does not use why a task ended. `TCB_STATUS` gives no reason, and a reason would be chosen by the task that ends.
- **Terminal without input**: the terminal is not started again when the image has no console input path, that is when `CONSOLE_READ` with `NONBLOCK` returns `NO_DEVICE`. This uses no budget. The root task asks only after it has seen the terminal ended and retired it, and once more right before the rebuild. It never asks while the terminal is up, because the question can take a byte from the ring.
- **Vault without terminal**: in service the terminal is the only task that calls the vault. When the terminal is down for good (its budget is spent, or there is no input path), a vault that is still up is stopped and erased in the same poll, and a vault that was waiting for its restart is not built again. The purpose is that a key does not stay in the vault's memory when no task is left to use it.
- **The end**: when nothing is left to supervise, the root task prints `root: supervision over` once and then waits without a timeout.

The numbers in this list (3 restarts, waits of 1, 4 and 16 polls, a poll at every second tick) are the values of `[supervise]` in the `system.toml` of the repository (see [system-config.md](system-config.md#keys-of-schema-1)). This note and the lines it quotes use these values.

A terminal that is started again is a new task: it prints the banner and the prompt again, and the line that was being typed is gone. A vault that is started again has no key (see [vault.md](vault.md#when-the-vault-ends)).

The supervisor prints nothing while both services are up. It prints the lines of the following table, and no other. `<k>` is 1, 2 or 3, and `<n>` is 2, 8 or 32.

| Line | Meaning |
| --- | --- |
| `root: terminal ended, restart <k> of 3 after at least <n> ticks` | The terminal task ended and was retired. It will be built again after the wait |
| `root: vault ended and erased, restart <k> of 3 after at least <n> ticks` | The vault task ended, and its slab was retired and erased. It will be built again after the wait |
| `root: terminal started again` | The terminal was built again in its seat |
| `root: vault started again without a key` | The vault was built again in its seat. It holds no seed and no key |
| `root: terminal ended, no console input, not started again` | The terminal ended and there is no console input path |
| `root: terminal ended, restart budget spent, not started again` | The terminal ended a fourth time |
| `root: vault ended and erased, restart budget spent, not started again` | The vault ended a fourth time |
| `root: vault ended and erased, no terminal, not started again` | The vault was waiting for its restart when the terminal went down for good |
| `root: vault stopped and erased, no terminal` | The vault was still up when the terminal went down for good, so the root task stopped and erased it |
| `root: supervision over` | No service is left to supervise |

A host test of `k0-sup` pins this wording, and another one checks that no line contains a word that `tools/qemu-boot-test.sh` reads as a failure.

### When a step of the root task fails

Every step of a build or a retire is checked. If a check fails, the root task prints `root: FAIL <step>` and exits, as in the self-tests. In an image with a vault it first tries to erase the vault slab: it revokes the slab, retypes all 16 granules as frames, requires that a 17th `RETYPE` returns `EXHAUSTED`, and revokes again. It then prints `root: vault erased before exit` or `root: vault not erased`. This is armed from the moment right before the service vault gets its seed, so it also covers a failed check in the hostile-task run. After the root task has exited nothing supervises the services any more.

### The restart path at boot

The retire and rebuild code runs at every boot of a terminal image, before the service starts. It runs with test limits (no wait, one restart) and with the supervisor's lines switched off.

- **Vault** (images with a vault, `root: vault restart test pass`): the root task builds a vault in the vault seat and checks that it is `fresh`. It ends that vault by revoking its CNode, sees `ENDED` from `TCB_STATUS`, and checks that a call to the endpoint finds no receiver. One call of `Supervisor::poll` then retires the seat, erases the slab and builds a vault again. The root task checks that the same slot holds a living task again, that the new vault reports `zeroized`, and that it refuses `INIT` with a seed whose description claims enough entropy. Then it retires the seat once more, so the service vault is built from nothing in the same seat. The vault of this test never held a secret, and the seed offered to it is a public value.
- **Terminal** (`root: terminal restart test pass`): the two hostile tasks are the first two starts of the terminal seat. The first one ends in a fault, and a poll retires the seat and builds the second one. The second one ends in a fault, and a poll retires the seat and builds nothing, because the test budget of one restart is spent. The seat is empty afterwards. The third start of the seat is the real terminal. The vault is not given to this test supervisor, so the service vault is not erased when the test leaves the terminal seat down.

For an image with the terminal and the vault, `tools/qemu-boot-test.sh` expects these lines in this order: `root: vault restart test pass`, the `root: vault ` line of the seed, `root: terminal console filter [`, `root: terminal wiring holds`, two `k0: task fault dabort-lower`, `root: terminal restart test pass` and `root: service started`. Without a vault the first two are absent. The number of fault lines per image did not change.

> [!NOTE]
> The boot self-test runs retire and rebuild with one restart per service and without waits. No committed test makes the real terminal or the real vault end during service, so the timed loop of a real boot is not exercised on a machine (see "Known gaps").

## The screen and command rules

The screen is plain text. The banner is `K0 operator console, type 'help'`, the prompt is `k0> `, values are printed as `name=value`, and every command ends with exactly one line, `ok` or `err <reason>`.

| Command | What it does |
| --- | --- |
| `help` | Lists the commands. |
| `vault status` | Prints the state of the vault. |
| `vault pubkey` | Prints the public key. |
| `vault keygen <alg>` | Makes the key from the held seed. The only algorithm is `ed25519`. |
| `vault zeroize confirm` | Erases the key. `vault zeroize` alone prints `hint=type 'vault zeroize confirm' to erase the key` and `err confirm-required`. |

`vault status` prints `state=fresh|seeded|ready|zeroized|failed`, `alg=none|ed25519`, `selftest=passed|failed`, `seed=none|rng-seed|rndr|rng-seed+rndr` and `validated=no`. The value `seed=rng-seed` means that the bytes were present, not that they were unpredictable. The line `validated=no` is always printed, because the implementation has no validation of any kind.

`vault pubkey` prints `pubkey=` and 32 hex characters, then a second line indented by 7 spaces with the other 32.

The error names are `unknown-command`, `bad-argument`, `line-too-long`, `input-lost`, `confirm-required`, `denied`, `no-vault`, `no-key`, `key-exists`, `no-entropy`, `unsupported-algorithm`, `zeroized`, `vault-failed` and `vault-timeout`. A keygen or zeroize that was delivered but not answered in time adds `hint=run 'vault status' to see whether it took effect`.

The input rules are the following. The state machine is `feed` in `userspace/k0-term/src/lib.rs`.

- A line ends with CR or LF, has at most 64 characters, and contains printable ASCII only.
- Backspace and DEL erase one character. Ctrl-C and Ctrl-U cancel the line and are shown as `^C` and `^U`.
- ESC sequences (arrow keys) are ignored.
- What reached the UART before the prompt is dropped.
- A reported loss discards everything up to the next line end and prints `err input-lost`.
- Without the vault feature, `help` lists only `help` and `vault ...` answers `err no-vault`.

The vault side changed with this feature. There are four roles by endpoint badge, fixed at build time: admin (the root task), operator (the terminal), signer and reader. `INIT` (admin only, once) now only delivers the seed. The vault checks the entropy rule and holds the seed in the state `seeded`. The new operation `KEYGEN` (admin and operator) makes the key from the held seed and wipes the seed (state `ready`). One key per boot: a second `KEYGEN` is refused with `key-exists`, and after `ZEROIZE` a reboot is needed. Every way into `failed` wipes seed and key.

## How it is tested

**Host tests** (`tools/host-test.sh`): `k0-conin` has 19 tests with a fake UART, `k0-term` has 24 with the vault feature and 21 without, `k0-vault` has 22 with Ed25519 and 13 without, and `k0-sup` has 20. The suite has 628 tests on an ARM host and 540 on other hosts. The tests of the service configuration (`k0-plan-gen` and `k0-plan`) are described in [system-config.md](system-config.md#how-it-is-tested).

The 20 tests of `k0-sup` run the supervisor's policy on a mock host that records every call. They check the following:

- that a service that stays up is left alone, and that the input path is not asked about while the terminal is up
- that an ended service is retired in the same poll and built again only after its wait, and that the wait grows with every restart
- that the budget ends in a final state, that the two services have separate budgets, and that a service that is down ignores everything
- that a terminal without an input path goes down without using budget, and that the input path is asked about again right before a rebuild
- that a vault that ended is always retired, that a vault that is up is stopped when the terminal is down for good, and that a vault that waits is then not built again
- that the line `root: supervision over` comes once, and only when everything is down
- that over 4000 random histories with five different limits no service is built more often than its budget allows, a service that is down stays down, and supervision never comes back after it is over
- that the lines read exactly as this note quotes them, and that no line contains a word that the boot test reads as a failure

**Boot matrix**: the new rows are `input-only`, `input-gicv2`, `input-16550`, `input-bad-irq`, the static row `input-symbols` (an image without `console-input` has no receive code and none of the new log lines), `term`, `term-max`, `term-el2`, `term-gicv2`, `term-16k`, `term-no-vault`, `term-no-alg`, `term-uefi`, `term-uefi-acpi` and `hvf-term`. The matrix has 82 rows on a Mac with HVF and 71 in CI.

**Scripted session**: `tools/term-test.py <image>` boots the image with QEMU's serial port on pipes and runs a session. It covers every command and every error, erase and cancel, CR LF, an ESC sequence, a line that is too long, key generation, the public key format, zeroize, 200 kB without a line end, 2000 lines in a row, a serial break and a flood of 2000 breaks. The flood step checks that the input path is not cut off and that the terminal answers again; the bound itself is shown by the host tests. The step runs on QEMU 8.0 or later, so not in CI: an older QEMU puts a break into its PL011 receive FIFO without checking the depth, and breaks pile up there while the kernel keeps the interrupt masked. The script also fails a session when `root: ` appears in the output after the prompt. The supervisor prints only when a service ended, so in a healthy session such a line means a restart that should not have happened. No step of the session makes a service end. `tools/qemu-boot-test.sh` reads `K0_BOOT_INPUT=on|off`, `K0_BOOT_SERVICE=vault|plain|none` and a judge-only mode `K0_BOOT_JUDGE`.

**Root task self-test** (images with `console-input`): `root: backspace without the input right [?]` and `root: console input tests pass`. The second line may also read `... pass (no input path)` or `... cut short (the line is busy)` when bytes arrive during the test. A terminal image also shows two more `k0: task fault` lines than the same image without the terminal (8 without the vault, 10 with it). It also runs the restart path before the service starts and prints `root: terminal restart test pass`, and `root: vault restart test pass` when a vault is built in (see [The restart path at boot](#the-restart-path-at-boot)).

## Known gaps

> [!NOTE]
> Nothing ran on real hardware. The SBSA UART path, FIFO overruns and the receive timeout interrupt are not exercised by QEMU, and they are covered only by host tests with a fake UART. The cut-off for an interrupt line that fires without a UART cause is covered only by host tests.

- **No authentication**: the serial line is as trusted as whoever can reach it. The operator can erase the key (a denial of service by design) but gets no signature and cannot change policy.
- **Kernel code driven from outside**: the receive code runs at EL1.
- **A timing channel that is not analysed**: an outside party can now cause interrupts while tasks run, bounded by the reader for bytes and by 256 per tick for characters with a line error. The reader learns arrival times finer than the tick, and other tasks can notice the stolen time.
- **Latency**: input waits behind running tasks. There are no priorities, so the latency is up to a tick per ready task, plus one more tick when the running task got the CPU between two ticks (see [scheduling.md](scheduling.md)).
- **One domain**: the root task deletes the control capability of the time partitions at the end of its self-tests, before it starts the services. The terminal, the vault and the root task therefore all run in the root domain, and the time partitions do not separate the vault from the terminal yet. The rule that input is handed over only in the reader's window has no test.
- **No input on a 16550 console**: a 16550 console has output and no input.
- **No measurement under a flood**: no test measures kernel time under a flood on a machine. The bound is argued from the gate and shown in host tests.
- **Dropped before the prompt**: this counts bytes that reached the UART. An emulator or adapter that holds bytes back delivers them later (QEMU does).
- **Split screen line**: if a kernel line appears while the operator is typing, the screen line is split but the buffer is whole. Enter runs the whole buffer.
- **Lines can be imitated**: any task with `Console` output can still print lines that look like kernel or root task lines, because nothing authenticates the prefix. The terminal can additionally erase within its current line.
- **No signing client in service mode**: the key is made and shown, but no other task uses it yet. Client signing is shown by the self-test.
- **Supervision is polling by a trusted task**: the root task is trusted, and nothing supervises the root task. It sees the end of a service at its next poll, so up to two ticks later, and then it still has to get the CPU. A service that hangs without ending looks alive and is not noticed. The kernel still delivers no fault to a handler task.
- **Three restarts per boot**: after the third restart of a service, or when the terminal ends on a machine without an input path, the service stays down until the next boot. When the terminal stays down, the vault is stopped and erased too.
- **No key after a vault restart**: a vault that is started again has no seed and no key, and it takes none (see [vault.md](vault.md#when-the-vault-ends)). The terminal then shows `state=zeroized`, and a new key needs a reboot.
- **The timed loop has no test on a machine**: no committed test makes the real terminal or the real vault end during service. The waits, the budget of three, the stop of the vault when the terminal is down and `root: supervision over` are covered only by the host tests of `k0-sup` with a mock host. The boot self-test covers retire, erase and rebuild on the real kernel, with one restart per service and without waits. `root: vault erased before exit` and `root: vault not erased` have no test either.
- **After the end of supervision**: when the root task waits without a timeout and no task waits for console input, the kernel's idle rule prints `k0: all tasks stopped (none ready, no timeout pending)` once (see [scheduling.md](scheduling.md#when-there-is-nothing-left-to-run)). No committed test runs this.
- **Boot log share**: terminal output counts against the user share of the in-memory boot log. Once that share is full, later task output is not recorded there.
- **All earlier limits of the vault stay**: the implementation is unvalidated, there is no side-channel analysis, the key does not come from an approved random bit generator, there is no persistence and there is no post-quantum algorithm. Availability is not protected (see [ipc.md](ipc.md)).
