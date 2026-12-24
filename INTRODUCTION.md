# Introduction to K0

<div align="center">

English | [한국어](INTRODUCTION_KR.md)

</div>

This document explains in plain words what K0 is, what it can do today and what it cannot do yet. Each technical term appears once in parentheses, so that you can look it up in [SECURITY.md](SECURITY.md) and the [design notes](design/en/README.md).

## What K0 is

An operating system kernel is the program that controls the hardware and decides what every other program may do. Most kernels are large and do many jobs themselves. K0 is a **microkernel**: it does only the few jobs that must be done inside the kernel and leaves everything else to ordinary programs. The kernel and the crates it links are about 15,400 lines of Rust and assembly (comments included, tests and build scripts excluded). It is small enough to read from start to end.

The most important of those jobs is keeping programs apart. Think of a dormitory. Each room is a block of memory, each key opens one thing, and the kernel is the caretaker. A resident can open only the doors they hold a key for. A copy cannot be turned into a stronger key, and when a key is taken back, every copy made from it stops working too. In K0 these keys are called **capabilities**. The idea comes from the seL4 kernel.

The following picture shows how K0 is started and which parts it consists of.

<p align="center">
  <img src="assets/architecture.svg" alt="How K0 fits together. A boot loader or the UEFI loader starts the kernel at EL1. Above it at EL0, the root task and other tasks make requests to the kernel through system calls.">
</p>

## Words used here

In the following table, you can find the words used in this document.

| Word | Meaning |
| --- | --- |
| **Task** | One running program |
| **Root task** | The first program. It starts with every key the kernel hands out at boot |
| **Capability** | A key to one resource. A program names a key only by its slot number. The key itself stays in memory that only the kernel can touch, so it cannot be forged |
| **CNode** | A key ring: a table of slots that holds capabilities |
| **Address space** | The memory map of one program. Memory that is not on the map does not exist for that program |
| **Untyped memory** | Free memory with no purpose yet. A program turns it into kernel objects (retype) |
| **Endpoint** | A mailbox through which tasks exchange messages (IPC) |
| **System call** | A request that a program makes to the kernel |
| **Interrupt** | A signal from the hardware, such as a timer, that makes the processor stop and run the kernel |
| **Domain** | A group of tasks that gets its own fixed windows of processor time when a time partition table is set |
| **Terminal** | A screen on the serial line where a person types commands and reads the answers. In K0 one ordinary task provides it |

## Goals

K0 is meant to become the isolation core of high-security systems. The targets are the following:

- **Separation kernel**: cross-domain guards and data diodes
- **Something like a software HSM**: key vaults and signing oracles
- **Measured boot**: measured-boot components on top of a hardware root of trust
- **Research base**: formal verification and certification research

> [!NOTE]
> Only first small steps exist: the optional signing oracle, the operator terminal that drives it over the serial line, and fixed time partitions that no image uses yet. They are described under "What works today". The rest does not work yet. Today K0 is a research platform: it boots and checks its own security properties, but by default it does no useful work of its own yet.

## What works today

- **Starting up**: one generic image boots wherever the following holds.

  - The processor is ARMv8-A or ARMv9-A and little-endian.
  - The boot loader enters the kernel following the Linux arm64 Image protocol. The memory map is switched off (MMU off), the level is EL1 or the hypervisor level (EL2), and the address of the device tree is in register x0.
  - The interrupt controller is a GICv2 or GICv3, and the processor has the ARM generic timer.
  - RAM lies below 2^47 bytes (128 TiB) and inside the physical address width of the CPU.
  - The boot loader starts exactly one processor core. K0 uses that one core.

  The image can be loaded at any physical address that fits the page grid, and it always runs at the virtual address `0xFFFF_8000_0000_0000`. If it is started at EL2, the kernel sets up the EL2 state itself, steps down to EL1 once and never goes back. If it is started in any state it does not support, it stops instead of guessing.

- **Starting from UEFI firmware**: firmware that hands over a device tree, or that describes the machine with the ACPI static tables (RSDP, XSDT, MADT, GTDT and SPCR, never AML), can start K0 through the loader in `loader/` (see [design/en/uefi.md](design/en/uefi.md)). The loader is a UEFI application with the kernel image embedded in it, and it works in the following order:

  1. It plans which memory is RAM from the UEFI memory map.
  2. It rewrites the firmware's device tree to say so.
  3. It checks the result with the kernel's own device tree code.
  4. It exits the firmware services, turns the MMU off and enters the kernel with the same contract as above.

  Only free memory and the loader's own memory count as RAM. Memory that firmware still uses never does, so about 23 to 32 MiB of boot services memory stays unused on EDK2. The kernel does not change, and it also does not know it was started this way.

  - **Only this loader may start the kernel**: a generic UEFI boot loader that passes the firmware device tree through would hand firmware memory to user space. Under UEFI, only this loader may start the kernel.
  - **Refused firmware**: firmware that provides neither a device tree nor ACPI static tables is refused.
  - **Check of the embedded kernel**: the loader checks the embedded kernel with a SHA-256 hash. This catches corruption but is not a signature.
  - **Secure Boot**: the firmware verifies the whole loader file, kernel included.

- **Finding devices**: from the device tree the kernel takes only three things.

  - **Console**: the node named by `stdout-path` in `/chosen` (PL011, SBSA UART or 16550 family). If the node has `interrupts`, its interrupt number is read as well, and it is used for input only. Through the UEFI loader it comes from the ACPI SPCR table.
  - **Interrupt controller**: the interrupt parent of the timer node (GICv2 or GICv3).
  - **Timer interrupt**: the interrupt number of the EL1 virtual timer.

  They go into one platform descriptor that never changes, printed as a `k0: platform ...` line. It is checked against the memory map before any device page is mapped. The hardware must agree with the device tree (the identification registers of the GIC and the PL011), otherwise the kernel refuses to boot. With any other UART, or without `stdout-path`, there is no console. Every image finds and checks the console node this way, even an image that never drives the console (see the next item). A device tree whose console fails the checks is therefore refused by every image. A console node without a usable interrupt is not a reason to refuse: only input is switched off.

- **Console input and output are optional**: input and output are optional in K0. You can select them with Cargo features of the kernel crate. Console output exists only in an image built with a console feature, and console input exists only in an image built with `console-input` or `terminal`. In the following table, you can find the Cargo features.

| Feature | What it adds |
| --- | --- |
| `console-pl011` | The transmit driver for PL011 and SBSA UART |
| `console-16550` | The transmit driver for the 16550 family |
| `console` | Both transmit drivers above |
| `console-input` | The receive path for the console UART and the system call `CONSOLE_READ`. It needs a console driver feature to do anything |
| `terminal` | The operator terminal task in the root task image. It turns `console-input` on |

> [!NOTE]
> Input exists only for the PL011 and the SBSA UART. A 16550 console has output and no input.

These features only add and are not in `default`, so **every build command must name the features**, for example `cargo build -p k0-kernel --features console --offline`. An image built without them has the following properties:

- It contains no UART driver code.
- It never maps the console device page.
- It writes nothing to a UART.
- It has no receive code and no `CONSOLE_READ`.
- It prints `k0: no console (driver not built in)`.
- All its output goes only to the boot log.

`DEBUG_PUTC`, the `Console` capability and the boot log stay in every image, and so does the check of the console node. The `Console` capability carries the rights R (read input) and W (write output). A copy can only lose them, and the root task's capability has W, and R only in images with `console-input`. `grep -a 'k0: console drivers' <image file>` tells which drivers an image has (a label, not proof), and `k0: device pages [...]` lists every device page the kernel keeps mapped. The UEFI loader still prints through the firmware console. See [design/en/boot.md](design/en/boot.md) and the section "Optional console output" in [SECURITY.md](SECURITY.md).

- **Boot log**: every line the kernel prints also goes into a 16 KiB buffer in kernel memory. Lines printed before the console is attached are replayed once it is. With no console, this buffer is the only record. `tools/boot-log.py` reads it from the memory of a QEMU guest. Output of user tasks is recorded only up to a quota (6 KiB of the 16 KiB), and only the first 4 timer tick lines are logged.
- **Timer**: only the EL1 virtual timer is used, so it works inside hypervisor guests. The image never touches the physical timer, and the boot matrix checks that.
- **Granule**: the page size is 4 KiB by default. A 16 KiB build is a build option (see [USAGE.md](USAGE.md)). It is not selected at run time, and on a processor without 16 KiB support the 16 KiB image refuses to boot.
- **Pinned build**: an image built with `K0_PIN` set to the platform line of a boot log refuses to boot when the discovered platform, the entry level or the RAM range differs. The platform line now also carries the console interrupt number (`con=pl011@0x9000000,irq33`), so pin strings made earlier must be made again. This catches a wrong board or a swapped device tree. It is not a defence against a hostile boot chain, because the comparison uses values that come from the device tree.
- **Protecting its own memory**: the kernel keeps the following.
  - No page of kernel memory is both writable and executable (W^X).
  - An empty guard page sits below the kernel's boot stack, so running off the end of the stack stops the kernel instead of damaging other memory.
  - At boot, the kernel asks the processor to look up its own memory map (address translation instructions) to check that these settings really took effect.
- **Distrusting boot input**: the hardware description handed over at boot (the device tree, DTB) is read as if an attacker wrote it. If it claims memory that overlaps hardware registers (MMIO) or lies beyond what the processor can address, the boot stops.
- **Processor security features**: when the processor has them, K0 uses the following.
  - It loads the keys that let the processor detect tampered pointers (pointer authentication, PAC).
  - It turns on the guard that keeps the kernel from accidentally using program memory (PAN).
  - Programs cannot read the hardware counters, debug registers or performance counters.

  The compiler does not produce pointer signing instructions yet, so the places where the kernel's functions return to are not protected yet.
- **Keys**: free memory can be turned into the following objects.
  - Blocks of memory (frames)
  - The tables that make up memory maps (page tables)
  - Tasks (TCB)
  - Mailboxes (Endpoint)
  - Key rings (CNode)
  - Address spaces (AddrSpace)

  Memory is placed on an address space's map only by showing that address space's key (MAP, UNMAP). Keys carry rights (read, write, execute). A mailbox key can carry a tag that tells the receiver who sent a message (badge). Keys can be copied with the same or fewer rights, or moved between slots (CAP_COPY, CAP_MOVE).
- **Memory budgets**: a smaller block can be cut out of a block of free memory (UNTYPED_SPLIT). The size is given in granules, and every object takes one granule. A task that is given only the smaller block can therefore make exactly that many objects and no more. Taking back the larger block removes the smaller one and everything made from it. This bounds how much memory a task has. It does not bound how long the kernel works for that task (see "How far the isolation goes").
- **Running tasks**: a task is tied to one key ring and one address space when it is set up (TCB_CONFIGURE) and then started (TCB_RESUME). Tasks take turns, and a timer interrupts a task that runs too long (round-robin scheduling with timer preemption). A task that was switched in between two timer ticks gets a full period: the first tick it meets does not cut it, so it runs at least one period and at most two before the timer takes the CPU away. This stops a task from using `YIELD` shortly before a tick to shorten the turn of the next task. A task can give up its turn (YIELD) or finish (EXIT). A program that holds the key to a task can ask the kernel whether that task has not started, is alive or has ended (TCB_STATUS). The kernel gives no reason for the end and tells nobody by itself.
- **Time partitions**: every task belongs to one of 8 groups called domains. A timetable of up to 16 entries (the time partition table) says which domain may use the processor in which seconds, and it repeats. A domain runs only in its own windows of that table. When a domain has nothing to run in its window, the processor waits, and the time is not given to another domain. Before a tick at which the domain changes, the kernel takes the timer interrupt 25 ms early, does the switch and then waits for the instant of the tick. The next domain starts at that instant, to within the wait loop and the way out of the kernel, as long as the kernel work that was under way and the switch fit in the 25 ms.
  - **Who sets it**: one key that the root task gets at boot (the control capability `PartCtl`) allows setting the table (PART_SET_TABLE) and putting a task that has not run yet into a domain (PART_SET_DOMAIN). The key cannot be copied, and deleting it fixes the table and the domains until the next boot.
  - **Without a table**: there is one domain, and tasks take turns as described above.
  - **Not used by any image yet**: the root task tries the mechanism in a self-test at every boot and then deletes the key. Every image built today therefore runs with one domain. What the partitions do and do not protect against is in [SECURITY.md](SECURITY.md) and [design/en/scheduling.md](design/en/scheduling.md#time-partitions).
- **Messages**: tasks exchange short messages that travel in processor registers. The sender waits until the receiver takes the message (synchronous IPC: SEND, RECV, CALL, REPLY_RECV). Sending needs the write right on the mailbox key and receiving needs the read right. The receiver learns the tag of the sender's key, and the right to reply can be used only once.
- **Timeouts**: every one of these calls can carry a time limit, counted in timer ticks (one tick is one second). If no partner arrives in time, the call returns an error (`TIMEOUT`, or `REPLY_TIMEOUT` when a `CALL` was delivered but no reply came). Without a limit a task waits as long as it takes. The wait lasts at least the given number of ticks and may be a little longer. The limit says when the task becomes ready again, not when it runs.
- **Idle**: when no task can run, the kernel no longer stops. It waits for the next interrupt, wakes tasks whose time limit has passed and carries on. If nothing can ever wake a task, the machine stays idle and the boot log says `k0: all tasks stopped (none ready, no timeout pending)`. That line appears only when there is neither a timed waiter nor a task waiting for console input. A terminal image in service prints nothing there: its terminal waits for input, and its root task waits with a time limit between two looks at the services.
- **Kernel tables sized at boot**: the kernel sets aside the memory for its own page tables and address space entries at boot, in proportion to the memory it hands out (about 0.4 % of RAM). So a task cannot use these tables up, and the number of address spaces is limited only by memory.
- **Crash containment**: when a task crashes, makes a system call the kernel does not know, or exits, only that task is stopped (fault isolation).
- **Task isolation and taking keys back**: tasks tied to different key rings and address spaces cannot reach each other's memory or keys. Every key remembers which key it was copied from (derivation list). Taking a key back (CAP_REVOKE) or deleting it (CAP_DELETE) has the following effects.
  - Every key copied from it is removed as well.
  - Memory is taken off the maps.
  - Objects whose original key is gone are shut down.
  - Tasks that lose their key ring or address space are stopped.
  - Freed memory is filled with zeros before it can be used again.

  No memory is ever writable in one place and executable in another.
- **Checking the first program**: the root task is built into the kernel image, and at every boot its fingerprint (a SHA-256 hash) is checked again. This catches corruption, but it does not prove who made the image the way a signature would. [SECURITY.md](SECURITY.md) explains why under "Scope".
- **Signing oracle (optional)**: this is the first service that does a job for other programs. A digital signature is a short value that proves a message was approved by whoever holds a secret key, and anyone with the matching public key can check it. A signing oracle is a program that signs messages for others and never shows its secret key. In K0 a vault task holds one key. Client tasks send it messages through a mailbox (IPC) and get back a signature or the public key, but never the key. The vault runs in its own address space, so no task other than the root task can map its memory.
  - **Off by default**: two Cargo features of the kernel crate add it. `vault` adds the service, with no signing algorithm: every signing request answers "unsupported". `vault-ed25519` adds the algorithm. For example: `cargo build -p k0-kernel --features console,vault-ed25519`. The vault's code is part of the root task image, which is checked at boot like before, and nothing is loaded after boot. The default image has no vault code and no crypto code.
  - **Algorithm**: Ed25519 (PureEdDSA with SHA-512, as in FIPS 186-5 and RFC 8032). The implementation is the vendored crate `ed25519-dalek` 2.2.0 and has no validation of any kind. The key does not come from an approved random bit generator.
  - **Who may do what**: the rules are fixed at build time and depend on the tag (badge) that the kernel puts on each message, so a client cannot forge it. There are four roles. The root task is the admin: it can ask for the status, deliver the seed once (INIT), create the key (KEYGEN) and wipe it (ZEROIZE), but it cannot sign. The operator (the terminal) can ask for the status and the public key, create the key and wipe it, but it can neither sign nor deliver a seed. A signer can ask for the status and the public key and can sign. A reader can ask for the status and the public key only. A call without a known tag is refused. All signers share the one key, so a signature does not tell which client asked.
  - **The key**: INIT only delivers the boot seed. The vault takes and holds the seed (`seeded`) only if it has enough randomness (at least 32 bytes from the device tree `rng-seed` or 256 bits from the processor's random number instruction RNDR), and otherwise refuses. KEYGEN then makes the key of the chosen algorithm from the held seed and wipes the seed (`ready`). There is one key per boot: a second KEYGEN is refused, and after ZEROIZE a reboot is needed. Before the kernel starts the root task, it zeroes the seed bytes in the device tree it received, and the boot log says `k0: dtb seeds wiped <n>B`. The seed is as good as its inputs and no better. Copies that the firmware or the UEFI loader keep are not wiped.
  - **Self-test**: every image built with `vault` runs a test in the root task, which plays the admin and several clients. Its vault makes its key from the public RFC 8032 test seed, and the entropy rule still runs. The test shows that an unbadged call is refused, that the key is made once, that the admin cannot sign, that a signer gets a signature that checks and fails for a changed message, that a reader cannot sign, that a client that writes its read-only reply memory or reads another client's request is stopped by a fault, and that signing is refused after ZEROIZE. It ends with `root: oracle tests pass`. The test clients run one after another in one address space, so it shows the isolation between the vault and a client, not between clients.

- **Operator terminal (optional)**: a task that lets a person type commands on the serial line to work with the signing oracle's vault. It can make the key, read the public key and erase the key, but it cannot sign.
  - **How to turn it on**: it is off by default and is added by the Cargo feature `terminal` of the kernel crate. The vault also needs `vault-ed25519` to make a key. You can build it and run it in QEMU as follows:

    ```sh
    $ cargo build -p k0-kernel --features console,terminal,vault-ed25519
    $ cargo run -p k0-kernel --features console,terminal,vault-ed25519
    ```

    Under `cargo run`, QEMU's own escape key is Ctrl-A (Ctrl-A, then X quits QEMU), so Ctrl-A never reaches K0.
  - **Start-up order**: a terminal image runs all self-tests first. Then the root task tries out how it would start the vault again (`root: vault restart test pass`), starts a new vault and hands it the boot seed (`root: vault seeded`), checks that two hostile tasks wired exactly like the terminal are refused and end in a fault (`root: terminal wiring holds`, `root: terminal restart test pass`), drops its own admin capability and starts the terminal (`root: service started`). After that the banner `K0 operator console, type 'help'` and the prompt `k0> ` appear. On a machine without an input path, `root: no console input, terminal not started` appears and the terminal does not start.
  - **Supervision**: after the start the root task keeps watching the terminal and the vault. Every second tick it asks the kernel whether the two tasks are still alive. When one has ended, the root task takes back the block of memory the task was built from and builds the task again in the same place, at most 3 times per service per boot and after waits of at least 2, 8 and 32 ticks. The memory of a vault that ended is erased first, and the vault that is started in its place has no key, because the boot seed was used once. So after a vault restart there is no key until the next boot. The lines the root task prints then, such as `root: vault started again without a key`, are listed in [USAGE.md](USAGE.md).
  - **Wiring from a file**: which keys, how much memory and which restart limits the terminal and the vault get is described in one file, `userspace/root-task/src/system.toml`. A tool checks the file at every build. It refuses a file that would break the isolation rules, and a file that gives a service a key or a shared page beyond a fixed list. In an image with the terminal it also refuses a file that lacks or changes what the code of the two services expects. The root task then builds the two services from a table of data made from that file. Today the file covers only these two services, and their code fixes most of its values. [USAGE.md](USAGE.md) shows how to change a value, and [design/en/system-config.md](design/en/system-config.md) has the details.
  - **Commands**: they are `help`, `vault status` (the vault's state), `vault pubkey` (the public key), `vault keygen ed25519` (make the key) and `vault zeroize confirm` (erase the key). `vault zeroize` alone erases nothing and answers `err confirm-required`. Every command ends with one line, `ok` or `err <reason>`. `vault status` always prints `validated=no`, because the implementation has no validation of any kind. [USAGE.md](USAGE.md) has the details and an example screen.
  - **Input rules**: a line ends with Enter (CR or LF), has at most 64 characters and takes printable ASCII only. Backspace and DEL erase one character, Ctrl-C and Ctrl-U cancel the line, and escape sequences such as the arrow keys are ignored. Bytes that reached the UART before the prompt are dropped. If input was lost, everything up to the next line end is dropped and `err input-lost` is printed.
  - **What the kernel does**: the kernel only collects the bytes received by the UART in a ring of 256 bytes and never interprets them. A task takes them one byte at a time with the system call `CONSOLE_READ`, and only one task can wait at a time. The receive interrupt stays off until a task first reads console input. At that moment one line `k0: tick lines off (console input in use)` is printed and the periodic `k0: tick N` lines stop, while the timer, preemption and timeouts keep working. When the ring is full, the kernel masks the receive interrupt itself and reopens it after the task has taken half of the ring, so a flood of input costs the kernel no more work than the reader allows. At boot the log says `k0: console input on (pl011 irq 33)` or `k0: console input off (<reason>)`. A wrong interrupt number switches off input only and does not stop the boot.
  - **There is no authentication**: whoever holds the serial line is the operator and can do all four of the operator's jobs (status, public key, make the key, erase the key). That includes erasing the key and so stopping the service, which is by design. The operator cannot get a signature and cannot change policy.
  - **Do not trust the screen**: if a kernel line appears while someone is typing, the line on the screen is split but the input buffer is whole, and Enter runs the whole buffer. Any task with console output can print lines that look like kernel or root task lines, so a line prefix proves nothing. The terminal can also erase within its own line (it prints backspace).
  - **Known limits**: the root task that watches the terminal and the vault is trusted, and nothing watches the root task. It notices only a task that ended, up to two ticks late, and not a task that hangs. No test makes the real terminal or the real vault end while they are in service: the waits and the limit of 3 are tested on the build machine only, and each boot tries one restart per service, without waits. In service mode no client asks for signatures yet, so the key is made and shown but not used by another task (the self-test shows client signing). Terminal output counts against the user share of the boot log, and once that share is full, later task output is not recorded there.

The root task tests every item above with self-tests on every boot. The signing oracle and the terminal are tested in the images built with them.

## Where it has run

The following picture summarizes what each evidence tier means.

<p align="center">
  <img src="assets/evidence-tiers.svg" alt="Evidence tiers. Tier 1 is checked automatically by CI and tier 2 was run by hand, and only these two may be called supported. Tier 3 is expected by the contract but has never been booted.">
</p>

> [!NOTE]
> Only the first two tiers may be called supported.

- **Tier 1**: checked by `tools/boot-matrix.sh` (CI runs it on QEMU 7.2). It has 82 rows locally with HVF and 71 in CI.
  - **Direct boot rows**
    - QEMU virt with GICv3 and with GICv2, each entered at EL1 and at EL2
    - The CPU models cortex-a72, cortex-a53 and max
    - The security extensions switched on (`secure=on`) for both GIC versions
    - 4 processor cores started by the machine (K0 still uses one)
    - The 16 KiB image on max and its refusal on cortex-a72
    - The same image loaded at three other physical addresses (the header `text_offset` patched) and a refusal for an address off the 16 KiB grid
    - Hostile boot input (the rows `dtb-pointer-end`, `dtb-pointer-above-pa`, `redist-stride`, `redist-stride-wide`, `ram-above-pa` and `sub-page-memory`): a device tree pointer at the end of the address range or beyond the physical address width of the CPU, a redistributor stride that would overflow the walk, RAM declared beyond that address width, and a memory range without one whole page. The kernel refuses the first four with a reason in the boot log and boots without handing the last range out. `redist-stride-wide` is the control: the largest stride that is accepted still boots
    - `xlnx-versal-virt` (RAM at address 0, GICv3 and PL011 elsewhere, entered at EL2)
    - A pinned image that boots on its own platform and refuses on another
    - A static check that the image does not touch the physical timer
  - **Console rows**: the rows in the following table cover the choice of console output.
  - **UEFI rows**: they boot the same kernel images through the loader on EDK2 firmware. CI uses Debian `qemu-efi-aarch64` 2022.11 and QEMU `virt` with `acpi=off`, and the `uefi-acpi-*` rows run with ACPI on.
    - GICv3 and GICv2, each at EL1 and at EL2
    - The max CPU (pointer authentication, BTI, PAN)
    - 4 cores
    - The 16 KiB image
    - A firmware random number generator (the entropy reaches the kernel)
    - Starting from a FAT drive instead of `-kernel`
    - A static check of the loader's PE file form and of the order of its cache and MMU instructions (`tools/pe-check.py`)
  - **ACPI rows**: the rows `uefi-acpi-gic3-el1`, `uefi-acpi-gic3-el2`, `uefi-acpi-gic2-el1`, `uefi-acpi-smp4`, `uefi-acpi-16k` and `uefi-acpi-rng` boot the default QEMU machine with ACPI on, without a device tree, through the tables.
  - **Signing oracle rows**: `vault`, `vault-max` (with RNDR), `vault-el2`, `vault-16k`, `vault-no-alg` (no signing algorithm) and `hvf-vault` (only on a Mac with HVF) boot images with the oracle and judge its self-test. The static row `vault-symbols` checks that the default image has no vault or crypto code.
  - **Input rows**: `input-only`, `input-gicv2`, `input-16550` and `input-bad-irq` boot images with the input path on and judge whether input came on (or went off where it must) and the self-test. The static row `input-symbols` checks that an image built without an input feature has no receive code, no `CONSOLE_READ` and none of the new log lines.
  - **Terminal rows**: `term`, `term-max`, `term-el2`, `term-gicv2`, `term-16k`, `term-no-vault`, `term-no-alg`, `term-uefi`, `term-uefi-acpi` and `hvf-term` (only on a Mac with HVF) boot terminal images. `tools/term-test.py <image>` connects QEMU's serial port to pipes and runs a scripted session: every command and error, erase and cancel, a line that is too long, key generation and the public key format, zeroize, 200 kB without a line end, 2000 lines in a row, a serial break and, on QEMU 8.0 or later, a flood of 2000 breaks.
  - **Refusal checks**: two refusals are read from the serial log.
    - The 16 KiB image on a CPU without 16 KiB pages
    - A loader whose embedded kernel has one flipped byte

In the following table, you can find what each console row checks.

| Row | What it checks |
| --- | --- |
| `console-symbols` | A static check. On the debug images, `llvm-nm` shows the driver symbols exactly as the features say, and each image file carries exactly its own `k0: console drivers` line |
| `quiet`, `quiet-16k` | They boot an image without console and judge the whole self-test from the boot log in guest memory. They require that not one byte came out of the serial port, and that the console page is not among the device pages |
| `console-pl011-only` | A row that covers the choice of console output |
| `console-16550-only` | It does the same as `quiet` for an image whose only driver does not fit QEMU virt, which has a PL011 |
| `pl011-identity` | It points the console node at the RTC and requires `k0: console is not a pl011, ignored`, no write and no page left mapped |
| `serial-check` | It judges a console image as if it were quiet and must fail |

The rows also ran locally on QEMU 11.1.3.

- **Tier 2**: run by hand.
  - **2026-11-11**: Apple M5 Pro, QEMU 11.1.3 with HVF, which runs real Apple cores as a hypervisor guest. The runs were the 4 KiB image at EL1, entry at guest EL2, the 16 KiB image and 4 cores (`K0_MATRIX_HVF=1 tools/boot-matrix.sh`).
  - **2026-11-12, UEFI loader**: on the same host and QEMU, the UEFI loader through HVF at EL1, at EL2 and with the 16 KiB image.
  - **2026-11-12, UEFI Secure Boot**: also on that day, the real loader under UEFI Secure Boot: Debian EDK2 2022.11 in QEMU 7.2 (TCG), with test keys enrolled in a throwaway container. A signed loader booted, both from the FAT drive and with `-kernel` (the firmware checks that path too). The firmware refused the following three cases before any loader code ran.
    - An unsigned loader
    - A signed loader with one byte of the embedded kernel flipped
    - A loader signed with a key that was not enrolled

    This used one firmware, and each boot was stopped after about 60 seconds.
- **Tier 3**: expected by the contract but never booted.
  - Any real board, KVM, Firecracker, Cloud Hypervisor, crosvm
  - The 16550 console driver: no machine in the matrix has one, so no test has ever executed it. It was checked by review only.
  - The SBSA UART: it uses the PL011 driver without an identity check.
  - Parts of input: a 16550 console has no input. The receive path of the SBSA UART, FIFO overruns and the receive timeout interrupt are not exercised by QEMU and are covered only by host tests with a fake UART. So is the cut-off of an interrupt line that fires without a UART cause. No test has measured kernel time under a flood of input on a machine. The bound is argued from the design and shown in host tests.
  - Release (LTO) images of the feature sets without console: the matrix builds and boots only debug images, and the symbol check runs on them.
  - Any image without console booted through UEFI
  - GICs with real security extensions on hardware
  - Processors whose `HCR_EL2.E2H` is fixed to 1: the EL2 path for such processors follows Linux but has not been run anywhere. As with Linux, an EL3 firmware must enable the fine-grained-trap and HCRX controls when those features exist.
  - Under UEFI the following also apply.
    - Any real board
    - U-Boot's EFI implementation
    - Raspberry Pi UEFI
    - Any firmware other than EDK2 on QEMU `virt`
    - KVM
    - A pinned build (`K0_PIN`)
    - The cache flush before the MMU is turned off on real hardware

## How far the isolation goes

What it stops:

- **Access to resources and memory**: a task cannot use a resource it holds no key for, and it cannot see memory that is not on its own map.

> [!WARNING]
> Availability is not protected in general. A task can still slow down or block the other tasks, as the list below shows.

What it does not stop:

- **Availability**: three things improved, but a lot is still open.
  - The kernel no longer stops when every task is waiting. It idles and keeps handling timer ticks.
  - A task can limit its own waits with a timeout.
  - The kernel's two tables for page tables and address spaces can no longer be used up by a task.

  Still open:

  - A task that waits without a timeout can wait forever if its partner never acts. Timeouts are used per call, so a server that must stay responsive has to give one on every wait.
  - There is no priority and no CPU budget. Tasks take turns, and a task that holds a lot of free memory can create many tasks and shrink everyone else's share. A task that never yields or blocks keeps at least 1/N of the CPU among N ready tasks in the long run. This was checked in a model by search with up to 6 tasks and by tests on the host. A machine-checked proof exists for a model of one domain, not for the code and not for several domains. N grows with every task that is created.
  - The scheduler leaks timing between tasks of one domain. A task still changes when, and for how long, another task of its domain runs by choosing when to yield or block. This has not been analysed. Time partitions are the mechanism against this between domains, but no image puts tasks into more than one domain yet, and the mechanism has limits of its own (see [SECURITY.md](SECURITY.md)). K0 gives no real-time or latency promise: the tick is one second and the kernel cannot be interrupted. The one-to-two periods per turn describe this version, not an interface.
  - The kernel cannot be interrupted while it handles a system call. A long call, such as taking back a key to a large block of memory, delays every other task and every timeout. Giving a task only a smaller block (UNTYPED_SPLIT) limits how much memory and how many objects it has. It does not limit how long such a call takes, because the time follows the number of keys that are removed, copies included.
  - A fatal error inside the kernel, or an error from the hardware that the kernel cannot attribute to one task, still stops the whole machine.
  - The lines the kernel prints when a task ends (a crash, an exit, an unknown system call) share 4 KiB of the boot log and can no longer fill the kernel part. A task that can create tasks can still push such lines of other tasks out of the log.
  - The signing oracle is no exception: clients share one mailbox to the vault and must give a timeout on every call, or a stuck vault holds them up.
  - In an image with input, an outside party can cause interrupts while tasks run. Their number is bounded by the reader for bytes and by 256 per tick for characters with a line error, but the reader learns arrival times finer than a timer tick, and other tasks can notice the stolen time. This timing channel has not been analysed.
  - Input waits behind the running tasks. There are no priorities, so the delay is up to one tick for each ready task, plus one more tick when the running task was switched in between two ticks.
  - The receive code runs in the kernel (EL1). It is small and never interprets a byte, but it is kernel code driven by an outside party. Moving it to a user-space driver needs delegation of devices and interrupts, which K0 does not have yet.
- **Tasks that share a key ring and an address space**: such tasks are not isolated from each other. They behave like threads, parts of one program that share everything.
- **Control of a task**: whoever holds the key to a task, to its key ring or to its address space controls that task.
- **The root task**: it builds every task, key ring and address space, so it is trusted and is outside the isolation. It could read the memory of the signing oracle and with it the key. "No task other than the root task can map the vault's memory" is all that holds.

## Not there yet

> [!NOTE]
> Giving programs access to hardware devices does not exist yet. Until it does, K0 cannot exchange data with the outside world except through the text console that prints these messages, which exists only in images built with a console driver.

Missing features:

- **The rest of input**: only input from the console UART exists (PL011 and SBSA UART, optional). Input from a 16550 console or from any other device does not exist yet, and neither does handling input in a user-space driver.
- **Capability transfer**: a key cannot be handed to another task inside a message (capability transfer over IPC).
- **Hardware interrupt notification**: a program cannot be told about hardware interrupts (Notification objects).
- **Crash reports**: a crashed task is only stopped. It is not reported to a handler task. A program that holds the key to the task can ask whether it has ended (TCB_STATUS), and it learns neither when nor why.
- **Multicore**: only one processor core is used.
- **Device access**: programs cannot access hardware devices (device memory and interrupts).
- **Loading new executable code after boot**: this is the flip side of the write-or-run rule. Executable memory exists only for the root task image, so a confined task runs code from that image.
- **A use for the time partitions**: the mechanism exists and is tested at every boot, but no image puts its tasks into more than one domain yet. Putting the signing oracle's vault into a domain of its own is future work.
- **Configuration beyond the two services**: the configuration file describes only the terminal and the vault, and their code fixes most of its values. It cannot describe a new kind of service, give a task an image of its own or put a service into a time partition domain yet.
- **Multi-level key lookup and ASIDs**: multi-level key lookup and hardware address space tags (ASIDs) do not exist. Today every switch to another address space empties the processor's cache of memory map lookups (the TLB).
- **More for the signing oracle**: the oracle has the following limits today.
  - No persistence: the key lives only in memory and is gone after a reboot, after ZEROIZE or when the vault task ends.
  - One key only, and no way to import or export a key.
  - No post-quantum (PQC) algorithm yet.
  - No authentication of the operator: the terminal reads the serial line, and whoever holds the line is the operator. In service mode no signing client uses the key yet.
  - No validation of the implementation, no analysis of timing or cache side channels of the crypto crate on this kernel, and no random bit generator beyond the boot seed.
  - It has been run only in QEMU (TCG and HVF), never on real hardware.
- **Signature checking**: checking a digital signature (Ed25519) once the root task ships separately from the kernel. The signing oracle makes signatures but does not use them to check the root task.
- **Real boards and other virtualization**: K0 has not been booted on real boards, or on KVM, Firecracker, Cloud Hypervisor or crosvm (tier 3 above).
- **Entry from EL3 and ACPI beyond the static tables**: these two are missing.
  - UEFI with a firmware device tree, and UEFI with ACPI static tables only (the loader builds a minimal device tree), exist (see above).
  - Machines whose static tables give the console, GIC and timer are in by contract, AML never, and only QEMU virt has been booted.
  - Firmware other than EDK2 and real boards with UEFI are untested.
- **Excluded by decision**: the following are excluded by decision.
  - Interrupt controllers other than GICv2 and GICv3
  - Confidential VMs
  - A 64 KiB granule
  - Big-endian
  - Boards whose device tree declares a timer erratum
  - RAM above 2^47 bytes
- **Apple Silicon bare metal**: there is no plan for it.
- **Other architectures**: AMD64, the processors in most PCs, and other architectures.

Missing protection and assurance:

- **Availability guarantees**: see the previous section. Several ways to block other tasks remain.
- **DMA isolation**: some devices read and write memory directly, without the processor (DMA). Once devices are handed to programs, a memory map for devices (an IOMMU, such as the SMMU on ARM) has to stop such a device from reading all memory. Nothing for this exists yet.
- **Side channels**: secrets can leak through timing or through caches the processor shares, rather than by direct access. A few such leaks are closed (programs cannot read the hardware counters, and the TLB is emptied whenever the address space or the domain changes). Timeouts give programs a clock, but it is as coarse as one timer tick. Whether that can help an attack has not been analysed. Time partitions deal with one channel only, the one between domains that goes through the scheduler, and caches and branch predictors are not emptied when the domain changes. There is no general defence against cache or timing side channels, and they have not been analysed.
- **Waiting senders**: taking a key back does not cancel a sender already waiting at the mailbox. Its message is still delivered once.
- **Basis of assurance**: assurance comes from testing only.
  - Unit tests and fuzzing (feeding random, broken input to find crashes) on the build machine
  - Self-tests at boot in QEMU and in a hypervisor guest on real Apple cores

  There is no formal proof of the code (a mathematical proof that the code does what it should), and nothing has run on a real board. The repository does hold machine-checked proofs (Lean 4, in `proofs/lean`) about a **model** of the time partition scheduler. They are proofs about that model, not about the Rust code, and they are not run in CI. What ties the code to the model is a test: 1600 recorded event scripts are run through the Rust code on the build machine, and the result is compared with what the model gave.

## Where the code lives

In the following table, you can find the contents of each path in the repository.

| Path | Contents |
| --- | --- |
| `kernel/` | The kernel program: startup assembly, the order of initialization, system call handling (`syscall.rs`), cleanup when a key is removed (`object.rs`), files that describe the memory layout of the kernel image (linker scripts) |
| `crates/k0-abi` | System call numbers, error codes and the boot information layout that programs share with the kernel |
| `crates/k0-arch` | Handling of errors, system calls and interrupts (exceptions), entering and leaving user mode, interrupt controller and timer, PAC and PAN, the boot log and the optional console drivers |
| `crates/k0-conin` | The receive logic of console input (the ring and the loss mark), tested on the host with a fake UART |
| `crates/k0-slice` | The rule that decides whether a timer tick cuts the running task, tested on the host with a model of the scheduler |
| `crates/k0-part` | Every scheduling decision: which domain runs at which tick under the time partition table, and which task of it runs. Also the arithmetic of tick instants. It touches no hardware and is tested on the host |
| `crates/k0-boot` | Device tree parser, the built-in root task image and its integrity check, PAC key derivation, the search for the boot memory window (shared with the loader) |
| `crates/k0-efi` | The loader's logic without `unsafe` code: planning RAM from the UEFI memory map, rewriting the firmware device tree, an independent re-check of the result, and the check of the kernel image header. It runs the kernel's own device tree code on the result before the jump |
| `crates/k0-cap` | Keys and their rights, key rings, the derivation list, untyped memory, retype, split, revoke and delete |
| `crates/k0-mm` | Kernel page tables, turning memory maps on (MMU), program address spaces and their registry |
| `crates/k0-task` | Tasks with their key ring and address space, mailboxes, loading the root task |
| `crates/k0-sched` | The kernel side of the scheduler: one ready queue and one list of timed waiters per domain, and the installed task. The decisions are made by `k0-part` |
| `crates/k0-ipc` | Synchronous messages |
| `loader/` | The UEFI application (`k0-loader`, target `aarch64-unknown-uefi`) that embeds a built kernel image and starts it: UEFI calls, the flow, and the final cache flush, MMU off and jump |
| `userspace/root-task` | The first program and its self-tests, and the wiring and self-test of the signing oracle (`oracle.rs`), and the start and the supervision of the terminal and the vault (`service.rs`) |
| `userspace/k0-sup` | The rules by which the root task supervises the terminal and the vault: when a service that ended is taken back, when it is started again and how often. It makes no system call, has no `unsafe` code and is tested on the host |
| `userspace/k0-plan` | The table that describes the wiring of the terminal and the vault, and the fixed code that turns the table into system calls in the root task. It has no `unsafe` code and is tested on the host |
| `userspace/k0-plan-gen` | The build-time tool that reads `userspace/root-task/src/system.toml`, checks it and writes the table. It runs only on the build machine, has no dependencies and no `unsafe` code |
| `userspace/k0-term` | The operator terminal: line editing, command parsing and the requests to the vault |
| `userspace/k0-vault` | The signing oracle service: protocol and fixed policy, the request handling, and the boundary around the crypto crate |
| `tools/` | QEMU runner (also for `.efi` files), boot test, boot matrix, terminal session test (`term-test.py`), boot log reader, host test, loader build (`build-loader.sh`), PE and instruction order check (`pe-check.py`), device tree editor for hostile boot input (`fdt-patch.py`) |
| `proofs/lean` | Lean 4 proofs about a model of the time partition scheduler, and the program that computes the model's results for the recorded event scripts. Not run in CI |
| `ci/` | The CI build and test image (`Dockerfile`) and the threat model (`threat_model.md`) |
| `vendor/` | Third-party crates kept in the repository (`sha2`, `ed25519-dalek` and their dependencies) |
