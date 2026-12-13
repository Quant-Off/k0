# K0 design notes

<div align="center">

English | [한국어](../kr/README.md)

</div>

These notes explain how each part of K0 works, why it is built that way, how it is tested, and what is still missing. They describe the code of the current `main` branch (unreleased, crate version 0.1.0), which includes task isolation. If a note and the code disagree, the code is what runs. Please open an issue so the note can be fixed.

> [!NOTE]
> The released `v0.1.0` tag does not include task isolation.

Read them in the order of the following table the first time. This order follows the order in which the kernel does things at boot.

| Note | Subject |
| --- | --- |
| [boot.md](boot.md) | From the first instruction to the root task: core selection, the drop to EL1, the jump to the higher half, and the fixed initialization order |
| [memory.md](memory.md) | Kernel page tables, the boot-time table pool, the table reserve and rollback, W^X, guard pages, and the boot-time translation checks |
| [user-address-space.md](user-address-space.md) | `AddrSpace` objects and their registry, user permissions, `MAP` and `UNMAP` without the kernel allocating tables, and how mappings are cleaned up when capabilities are removed |
| [capabilities.md](capabilities.md) | Per-task CNodes, rights and badges, the derivation list, untyped memory, retype and its failure guarantees, splitting an untyped into a memory budget for a task, revoke and delete, and what task isolation does and does not cover |
| [dtb.md](dtb.md) | The device tree as hostile input: what the parser reads, its limits, and how it is fuzzed |
| [uefi.md](uefi.md) | The UEFI loader: why it sits outside the kernel, its flow, which memory it refuses to call RAM, the device tree rewrite, the self-check before the jump, what QEMU cannot test, and what has been booted |
| [hardening.md](hardening.md) | PAC key derivation, PAN, closing EL0 access to counters, debug and PMU, and the root task integrity check, including what each does not protect yet |
| [exceptions.md](exceptions.md) | The vector table, saving user state, system call dispatch, and fault isolation |
| [scheduling.md](scheduling.md) | TCBs and their bound CNode and address space, task creation and teardown, the call that tells whether a task ended, the round-robin scheduler, and timer preemption, including the rule that a task switched in between two ticks is not cut by the first tick it meets. Fixed time partitions: domains and the table, windows, the tick clock, the guard and the hold, the control capability and its two system calls, what is tested and what is proved about a model, and the limits of the claim |
| [ipc.md](ipc.md) | Endpoints and badges, `SEND`, `RECV`, `CALL` and `REPLY_RECV`, the single-use reply right, and what happens to waiting tasks when an endpoint is deleted |
| [vault.md](vault.md) | The signing oracle: the vault task and its frames, the `CALL` protocol and nonce, the fixed badge policy, the provider boundary, the boot seed and its wipe, what happens to the key when the vault ends, features, tests, and known gaps |
| [terminal.md](terminal.md) | Serial input and the operator terminal: why the kernel receives, the receive ring and its bounds, `CONSOLE_READ` and the Console rights, waiting and waking, the terminal's wiring and the hostile-task check, how the root task supervises the terminal and the vault and starts them again, the screen and command rules, tests, and known gaps |
| [system-config.md](system-config.md) | The static configuration of the services: the file that describes the wiring of the terminal and the vault, the strict TOML subset and the keys of schema 1, what the generator checks at build time, the values the task code fixes, the table of data and the fixed interpreter that the root task runs at boot, tests, and known gaps |

Every note ends with a "**Known gaps**" section. The open security advisories are listed in [SECURITY.md](../../SECURITY.md).

The Lean 4 proofs about a model of the partition scheduler are outside these notes, in [proofs/lean/README.md](../../proofs/lean/README.md). They are proofs about a model, not about the Rust code.
