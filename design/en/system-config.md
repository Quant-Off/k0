# Static configuration of the services

<div align="center">

English | [한국어](../kr/system-config_KR.md)

</div>

This note describes how the wiring of the services comes from a configuration file. The services are the terminal and the vault, which the root task starts after its self-tests (see [terminal.md](terminal.md)). An integrator describes the wiring in `userspace/root-task/src/system.toml`. At build time a generator checks the file and turns it into a table of data. At boot a fixed interpreter in the root task turns the table into system calls. The code is in `userspace/k0-plan-gen` (the parser, the checker and the generator), `userspace/k0-plan` (the table types and the interpreter), `userspace/root-task/build.rs` (the build step) and `userspace/root-task/src/service.rs` (where the root task uses the table).

> [!NOTE]
> Every build of the root task checks the syntax, the keys and the rules of the file, and refuses a file that gives a service more than the wiring of schema 1. The table is used only in images built with `terminal`, and only those builds check that nothing is missing. This is schema 1: it describes the two services that exist, and most of its values are fixed by the task code. [The values the task code fixes](#the-values-the-task-code-fixes) lists what a file can change today.

## Purpose and scope

The root task receives every untyped capability at boot and has to make every object and hand out every capability itself. This wiring is the policy of the system: a task can do exactly what its capabilities allow. Wiring written by hand is easy to get wrong, and a mistake shows up only at boot, or not at all.

The configuration moves the wiring of the services out of the code and into one file that a tool can check. A mistake in the file stops the build, and the message names the line of the file.

Scope: how capabilities are handed to the two services. The file says the following:

- how much memory each service gets (its slab) and where its stack is
- which capabilities go into the CNode of each service, in which slot, with which rights and which badge
- which objects exist outside the slabs (endpoints and frames that the services share), and where each frame is mapped and whether it can be written there
- the limits of the supervisor: how often a service is started again and how long the root task waits

<p align="center">
  <img src="../../assets/system-config.svg" alt="At build time the generator k0-plan-gen reads system.toml in four steps: it parses a strict subset of TOML, checks the keys of schema 1, checks the isolation rules in 9 feature combinations and for both granules, and compares the wiring with what the root task code relies on, so that nothing is missing and nothing is extra. A file that fails stops the build with the line of the file. A file that passes becomes a table of data and named constants. At boot the root task holds the table in its writable data, checks it again with the real granule size, and a fixed interpreter turns it into system calls that build the terminal and the vault.">
</p>

The following is outside the scope of the file:

- **Task code**: all code is in the one root task image. The file does not choose what a service runs.
- **The self-tests**: the root task still wires its self-tests and the self-test of the signing oracle by hand (`main.rs`, `oracle.rs`).
- **Time partition domains**: the file does not put a service into a domain.
- **Kernel configuration**: the Cargo features of the kernel crate stay as they are (see [USAGE.md](../../USAGE.md)).

## Why a table and an interpreter

The generator writes data, not code. The reasons are as follows:

- **No generated code in the trusted root task**: generated code would be code that nobody reads, running with every capability. The table has no control flow. The code that acts on it is written by hand, is fixed, and is the same for every file.
- **Tests on the host**: the interpreter reaches the kernel only through a trait. The host tests run it on a mock that records every call, so they check the exact order of the system calls. The supervisor's policy in `userspace/k0-sup` is built the same way.
- **The table can be checked again at boot**: the root task does not trust the product of its own build. It checks the table again before it uses it (see [At boot](#at-boot)).

The file uses the syntax of TOML, and the parser is part of the repository. It has no dependencies and takes only a strict subset of TOML. The reasons are as follows:

- **Offline builds and a small trust base**: K0 builds without network access, and every third-party crate is kept in `vendor/`. A full TOML parser would add crates to that set only to read one file.
- **Nothing is ignored**: an unknown key, an unknown feature name and syntax outside the subset are all errors. A typing mistake cannot silently become a default.
- **Room to grow**: the first key of the file is `version`. Every key records the schema version that introduced it, so a later schema can add keys without changing how an old file is read.

## The file

The file is `userspace/root-task/src/system.toml`. The following is the file of the repository, with shorter comments:

```toml
version = 1

# supervision: 3 restarts per boot, after 1, 4 and 16 polls
[supervise]
backoff_polls = [1, 4, 16]
period_ticks = 2
poll_wait_ticks = 1
vault_follows_terminal = true

# the vault endpoint
[[shared]]
name = "vault-ep"
kind = "endpoint"
when = "vault"
root_badges = [0xAD_0000_0000_0000]

# the operator response frame: the vault writes it, the terminal reads it
[[shared]]
name = "op-resp"
kind = "frame"
when = "vault"
wipe_after = "vault"
wipe_va = 0x201E_4000

# the admin request frame: the root task writes it, the vault reads it
[[shared]]
name = "admin-req"
kind = "frame"
when = "vault"
root_va = 0x201E_0000

[[service]]
name = "terminal"
role = "terminal"
slab_granules = 16
stack_va = 0x52_0000
stack_size = 0x8000
erase_on_retire = false

[[service.grant]]
slot = 1
from = "console"
rights = "RW"

[[service.grant]]
slot = 2
from = "vault-ep"
rights = "W"
badge = 0x0E_0000_0000_0000
when = "vault"

[[service.map]]
frame = "op-resp"
va = 0x5C_0000
access = "ro"
when = "vault"

[[service]]
name = "vault"
role = "vault"
when = "vault"
slab_granules = 16
stack_va = 0x52_0000
stack_size = 0x8000
erase_on_retire = true
reseed_on_restart = false

[[service.grant]]
slot = 1
from = "vault-ep"
rights = "R"

[[service.map]]
frame = "admin-req"
va = 0x54_0000
access = "ro"

[[service.map]]
frame = "op-resp"
va = 0x59_0000
access = "rw"
```

### Syntax

The parser takes the following and nothing else:

- **Comments**: from `#` to the end of the line.
- **Keys**: letters, digits, `_` and `-`, followed by `=` and a value.
- **Integers**: decimal or hexadecimal with the prefix `0x`, from 0 to 2^64 - 1. `_` may stand between two digits. A decimal number has no leading zero.
- **Strings**: in double quotes, on one line, with printable ASCII characters only. The only escapes are `\"` and `\\`.
- **Booleans**: `true` and `false`.
- **Arrays**: of integers only or of strings only. An array may span lines and may end with a comma.
- **Tables**: `[name]` and `[[name]]`, with at most two parts in the name. `[[service.grant]]` and `[[service.map]]` belong to the `[[service]]` above them.

Everything else is an error, for example a number with a sign or a fraction, a string in single quotes, a multi-line string, a dotted key, an inline table, a nested array, a key that is set twice and a table that is opened twice. The file can be at most 65536 bytes long. The parser stops at the first error.

### Keys of schema 1

`version` must be the first key of the file and must be 1. The top level has no other plain key.

The following table lists the keys of `[supervise]`. The table must exist, and all four keys are required.

| Key | Value | Meaning |
| --- | --- | --- |
| `backoff_polls` | array of 0 to 8 integers, each from 0 to 1000000 | The number of entries is the number of restarts per service per boot. Entry k is the number of polls the root task waits before restart k. 0 means the service is built again in the same poll |
| `period_ticks` | integer from 1 to 1000 | The length of one poll period in ticks, as the supervisor's lines report it. The `<n>` of `after at least <n> ticks` is the entry of `backoff_polls` times this value |
| `poll_wait_ticks` | integer from 1 to 1000 | The timeout in ticks that the root task asks for between two polls |
| `vault_follows_terminal` | `true` | When the terminal is down for good, a vault that is still up is stopped and erased. Schema 1 takes only `true` |

> [!WARNING]
> The checker does not tie `period_ticks` to `poll_wait_ticks`. A timeout of n ticks ends at tick n + 1 after the call, so the supervisor's lines report the real wait only when `period_ticks` is `poll_wait_ticks` + 1.

The following table lists the keys of `[[shared]]`. A shared object is made once per boot, outside the slabs, so it stays when a service is built again.

| Key | Value | Meaning |
| --- | --- | --- |
| `name` | string, required | The name that grants and maps refer to |
| `kind` | `"endpoint"` or `"frame"`, required | The kind of object |
| `when` | feature name or array of feature names | The object exists only in images with all of these features |
| `root_badges` | array of integers, endpoints only | Badges that the root task uses for its own send copies of the endpoint. The root task makes these copies by hand. The file reserves the badges, so no grant can use them |
| `root_va` | integer, frames only | The root task maps the frame writable at this address for the whole boot. The root task then counts as the writer of the frame |
| `wipe_after` | service name, frames only | The root task zeroes the frame after it has retired this service. The service must be the writer of the frame |
| `wipe_va` | integer, with `wipe_after` | The address in the root task's address space where the frame is mapped for a moment to zero it |

The following table lists the keys of `[[service]]`.

| Key | Value | Meaning |
| --- | --- | --- |
| `name` | string, required | The name of the service. The names of the generated constants come from it (`TERMINAL_STACK_VA`, `VAULT_STACK_VA`), and `service.rs` reads these constants, so the two services must be named `terminal` and `vault`. The table holds no names. At boot the root task finds a service by its role |
| `role` | `"terminal"` or `"vault"`, required | The role selects the entry point and the seat of the supervisor. The services must be one terminal, or one terminal followed by one vault |
| `when` | feature name or array of feature names | Not allowed on the terminal. The vault needs exactly `when = "vault"` |
| `slab_granules` | integer from 1 to 64, required | The size of the child untyped that the service is built from (see [terminal.md](terminal.md#seats)). It must hold the address space, three page tables, the CNode, the TCB and the stack, with the 4 KiB granule and with the 16 KiB granule |
| `stack_va`, `stack_size` | integers, required | Where the stack is in the address space of the service. The size is a multiple of 16 KiB |
| `erase_on_retire` | boolean, required | The root task erases the whole slab after it has retired the service. Schema 1 takes only `false` for the terminal and `true` for the vault |
| `reseed_on_restart` | boolean, vault only | A vault that is started again gets a seed. Schema 1 takes only `false` (see [vault.md](vault.md#when-the-vault-ends)) |

Names are made of lower-case letters, digits and `-`. A name starts with a letter, does not end with `-`, has no two `-` in a row, has at most 31 characters and is used only once in the file. The names `console`, `root`, `untyped`, `cnode`, `tcb`, `addr-space`, `page-table` and `part-ctl` are reserved.

The following table lists the keys of `[[service.grant]]`. A grant puts one capability into the CNode of the service.

| Key | Value | Meaning |
| --- | --- | --- |
| `slot` | integer from 1 to 63, required | The slot in the CNode of the service |
| `from` | `"console"` or the name of a shared endpoint, required | What is copied. Nothing else can be granted |
| `rights` | string, required | For the console `"R"`, `"W"` or `"RW"`. For an endpoint `"R"` (receive) or `"W"` (send) |
| `badge` | integer | A send capability to an endpoint needs a badge that is not 0 and that no other sender of that endpoint has. A receive capability and the console have none |
| `when` | feature name or array of feature names | The grant exists only in images with all of these features |

The following table lists the keys of `[[service.map]]`. A map puts one shared frame into the address space of the service.

| Key | Value | Meaning |
| --- | --- | --- |
| `frame` | the name of a shared frame, required | The frame to map |
| `va` | integer, required | The address in the address space of the service |
| `access` | `"ro"` or `"rw"`, required | Read-only or writable. A read-only map uses a copy of the frame capability that has only the read right |
| `when` | feature name or array of feature names | The map exists only in images with all of these features |

The table has room for at most 8 shared objects, 8 grants per service and 4 maps per service. Schema 1 takes fewer: only the items listed under [The values the task code fixes](#the-values-the-task-code-fixes).

### Feature conditions

A `when` names Cargo features of the root task: `vault`, `vault-ed25519`, `console-input` and `terminal`. An item with a `when` is part of the table only in an image that has all the named features. A grant or a map also needs the features of its service.

Features imply each other as in Cargo: `vault-ed25519` turns `vault` on, and `terminal` turns `console-input` on. That leaves 9 combinations. The checker runs the rules that connect several items in each of the 9 combinations, with the items that exist there. So a file that the checker takes for one image has no rule violation in any other image either. A message that holds only in some combinations ends with the first of them, for example `(features: vault)`.

## What the generator checks

The generator works in four steps, and a file must pass all of them:

1. **Parse**: the syntax above. The first error ends the run (rules `P-*`).
2. **Schema**: the version, then every key: unknown keys, missing keys and values of the wrong type (`V-VERSION`, `V-KEY`). An error here ends the run before the next step.
3. **Rules**: the rules of the following table, in all 9 feature combinations and for both granule sizes. All violations are collected and reported in the order of their lines.
4. **Wiring**: the comparison with the list of what the root task code relies on (see the next section). Something that is missing or different is refused for the features of this build only (`V-NEED`), and a build without `terminal` does not check this. Something that goes beyond the list is refused in every build (`V-EXTRA`).

Every message has the form `<file>:<line>: <rule>: <text>`. The following table lists the rules.

| Rule | What it refuses |
| --- | --- |
| `P-SIZE` | A file of more than 65536 bytes |
| `P-SYNTAX` | Syntax outside the subset |
| `P-INT` | An integer that is not in an accepted form |
| `P-STRING` | A string that is not in an accepted form |
| `P-DUP` | A key that is set twice |
| `P-TABLE` | A table name with more than two parts or without its parent, and a table that is opened twice |
| `V-VERSION` | A `version` that is not the first key or not a known schema |
| `V-KEY` | An unknown key, a missing key, a value of the wrong type, and a key that does not belong to this kind of shared object |
| `V-NAME` | A name that is malformed, reserved or used twice |
| `V-CONST` | Two items whose names would give the same generated constant |
| `V-WHEN` | An unknown feature, a feature that is named twice, a `when` on the terminal, a vault without exactly `when = "vault"`, and an item that refers to an item that exists in fewer images than it does |
| `V-REF` | A name that does not refer to an item of the right kind |
| `V-KIND` | A grant of anything other than the console or a shared endpoint: a frame, or a kernel object such as `untyped`, `cnode`, `tcb`, `addr-space`, `page-table` and `part-ctl` |
| `V-ROLE` | Services that are not one terminal, or one terminal followed by one vault, and `reseed_on_restart` on the terminal |
| `V-PIN` | A value that schema 1 fixes: `vault_follows_terminal`, `erase_on_retire` and `reseed_on_restart` |
| `V-RIGHTS` | Rights that are not letters of `RWX` in that order, console rights beyond `RW`, endpoint rights other than `R` or `W`, and an `access` other than `ro` or `rw` |
| `V-WRITER` | A frame with more than one writer, a `wipe_after` that does not name the writer of the frame, and a frame that no service maps |
| `V-BADGE` | A sender without a badge, a receiver or a console grant with a badge, a badge that two senders of one endpoint share, and an endpoint with more than one receiver |
| `V-SLOT` | A slot outside 1 to 63, a slot that is used twice in one service, and one source that is granted twice to one service |
| `V-SLAB` | A slab outside 1 to 64 granules, or one that is too small for the service with one of the two granule sizes |
| `V-STACK` | A stack size that is 0 or not a multiple of 16 KiB |
| `V-VA` | An address in a service that is not aligned to 16 KiB, that is outside `0x50_0000` to `0x60_0000`, or that overlaps the stack or another map, and a frame that is mapped twice in one service |
| `V-ROOTVA` | An address in the root task that is not aligned to 16 KiB, that is outside `0x201E_0000` to `0x2020_0000`, or that is used twice |
| `V-SUP` | A supervision value outside its range |
| `V-CAP` | More items than the table can hold |
| `V-NEED` | Something the root task code relies on that is missing or different |
| `V-EXTRA` | A grant, a map or a shared object that is not in the wiring of schema 1, a stronger right than the one listed there, more `root_badges` than listed, a `root_va` on a frame that the root task does not map, and an item of the vault that would also exist in an image without `vault` |

Together these rules mean the following for every file that the generator takes:

- **No authority over objects**: a service gets no `Untyped`, `CNode`, `Tcb`, `AddrSpace`, page table or `PartCtl` capability. It gets the console and endpoints only.
- **Rights only shrink**: a console copy has at most R and W, and an endpoint copy has either receive or send.
- **No executable memory**: a frame reaches a service only as a mapping, read-only or writable. No grant and no map carries the execute right.
- **One writer per frame**: at most one party can write a shared frame, and the root task counts as one.
- **Badges tell senders apart**: every sender of an endpoint has its own badge that is not 0, and an endpoint has at most one receiver.
- **Bounds**: every slot, address and slab is inside its limit, for both granule sizes.
- **Nothing beyond the wiring**: a service holds no grant and no map outside the list of the next section, and no right beyond the one listed there. There is no other shared object.

## The values the task code fixes

The code of the two services is compiled into the root task image and uses fixed slots and addresses. The terminal, for example, reads the console from slot 1 of its CNode. A file that puts the console into slot 3 would describe a terminal that cannot read. The last step of the generator therefore compares the file with a list of what the task code relies on (`userspace/k0-plan-gen/src/needs.rs`). It compares in two directions:

- **Nothing missing** (`V-NEED`): every item of the list is in the file, with the listed values. Only builds with `terminal` check this, because `service.rs` is compiled only there, and they check it for their own features.
- **Nothing extra** (`V-EXTRA`): every grant, every map and every shared object of the file is in the list, and has no more rights than the list gives it. Every build checks this, for every item of the file, whatever its `when` says. The check finds a service by its role, not by its name. It compares the items, their number and their rights. Only `V-NEED` compares slots, badges and addresses.

The following table shows the list. The rows of the vault and every row that names `vault-ep`, `op-resp` or `admin-req` belong only to images that have `vault` too.

| Item | Fixed values |
| --- | --- |
| Service `terminal` | Role `terminal`, `stack_va = 0x52_0000`, `stack_size = 0x8000` |
| Its grant from `console` | `slot = 1`, `rights = "RW"` |
| Its grant from `vault-ep` | `slot = 2`, `rights = "W"`, `badge = 0x0E_0000_0000_0000` |
| Its map of `op-resp` | `va = 0x5C_0000`, `access = "ro"` |
| Service `vault` | Role `vault`, `stack_va = 0x52_0000`, `stack_size = 0x8000` |
| Its grant from `vault-ep` | `slot = 1`, `rights = "R"` |
| Its map of `admin-req` | `va = 0x54_0000`, `access = "ro"` |
| Its map of `op-resp` | `va = 0x59_0000`, `access = "rw"` |
| Shared endpoint `vault-ep` | `root_badges` has one entry, `0xAD_0000_0000_0000` |
| Shared frame `admin-req` | `root_va = 0x201E_0000` |
| Shared frame `op-resp` | `wipe_va = 0x201E_4000`, no `root_va` |

In an image with `terminal`, a file can therefore change only the following:

- the three numbers of `[supervise]`: `backoff_polls`, `period_ticks` and `poll_wait_ticks`
- `slab_granules` of each service
- the order of the shared objects, and of the grants and the maps of a service. The interpreter works in the order of the file

In a build without `terminal`, a file can also leave items out, give weaker rights, or use other numbers and service names, as far as the rules of step 3 allow. No service is built there, so nothing uses them.

> [!IMPORTANT]
> The list decides what a service may hold, and it is written by hand. A host test checks that the list is exactly the wiring of the file of the repository. No test checks that the code of the two services needs every right of the list. So a change of the list has to be reviewed as policy.

A change to a value of the table above needs a change of the task code, and of the list in `needs.rs` with it.

The check for something missing looks only at the features of the build that is running. A file with a terminal and no vault is complete for an image without `vault` and is refused for an image with `terminal` and `vault`. The message names the line of the key that differs, or the line of the item that should hold a missing value. The following is the message for a file that puts the console into slot 3 (the build prints the full path of the file):

```text
userspace/root-task/src/system.toml:41: V-NEED: the root task needs TERMINAL_GRANT_CONSOLE_SLOT = 1, found 3 (features: vault vault-ed25519 console-input terminal)
```

The message for something extra names the line of the key: `from` for a grant, `frame` for a map, `name` for a shared object, and the key itself for `rights`, `access`, `root_badges` and `root_va`. The following is the message for a file that also grants the console to the vault:

```text
userspace/root-task/src/system.toml:85: V-EXTRA: service "vault": grant from "console" is not in the wiring of schema 1 for role vault
```

If both checks refuse the same `rights` or `access`, only the `V-NEED` message appears.

The 14 named constants of the list (slots, badges, addresses and stacks) are tied to the task code in two ways. `service.rs` compares the generated constants with the constants of the task code in constant assertions, so a value of the list that no longer matches the code stops the build of the repository's own file. One assertion, the receive slot of the vault, compares with the number 1, because `oracle.rs` writes that slot as a number too. A host test reads the sources of the root task and fails when the names of the constants that `service.rs` reads, or whether they are read under `vault`, differ from the list.

The entries of the list for rights, access and roles have no such tie to the task code. They are kept in step with it by hand. The boot tests of the terminal images can show a right that is missing. No test shows a right that the code does not need.

## The table

The build script of the root task (`userspace/root-task/build.rs`) reads the file and the four features and calls the generator. The result is `$OUT_DIR/k0_plan.rs`, which holds two things:

- **The table**: one constant `PLAN` of the type `k0_plan::Plan`. It holds the supervision limits, the shared objects and the services with their grants and maps. Only the items of the features of this build are in it, in the order of the file.
- **Named constants**: one constant per slab size, stack address, stack size, slot, badge and address, for example `TERMINAL_GRANT_CONSOLE_SLOT`. `service.rs` uses them in its constant assertions, and it uses `VAULT_GRANT_VAULT_EP_SLOT` at boot to find the vault endpoint for its own admin copy.

The generator reads one file and four features, and it uses no clock and no hash map. The same input gives the same bytes.

The table holds only data: numbers, booleans and arrays of a fixed capacity, with no pointer. A host test checks that it is not larger than 1536 bytes. In the root task it is a static in the section `.data.k0_plan`, which the linker script puts into the writable data of the image. The address space of a confined task maps only the text and the read-only data of the image (see [capabilities.md](capabilities.md)), so no service can read the table.

## At boot

`service::start` runs after the self-tests in an image built with `terminal`. Before it builds anything, it checks the table:

1. **Content**: the root task checks the table again with `Plan::check`, using the granule size of this boot. The check covers the version, the lengths of the lists, the roles and the fixed values, the stack, the size of each slab, every grant (the kind of its source, the rights, the badge and the slot, which must fit the CNode of this granule size) and every map and shared object. The generator made these checks at build time. The root task repeats what the interpreter relies on, because it does not trust the product of the build. It does not repeat the comparison with the list.
2. **Placement**: the table must lie in frames of the image that are writable and not executable. These are the frames that a confined task does not map.
3. **Features**: the table must hold a vault exactly when the image is built with `vault`.

If a check fails, the root task prints `root: FAIL <step>` and exits, as in the self-tests. The steps of `Plan::check` are `plan version`, `plan supervise`, `plan services`, `plan pins`, `plan stack`, `plan slab`, `plan grant`, `plan map` and `plan shared`.

The interpreter then has three functions:

- **Shared objects**: `shared` runs once per boot. It makes the shared objects in the order of the table. For every read-only map it makes a copy of the frame capability with only the read right. It maps the frames that the root task writes into the root task's address space. If a service is erased when it is retired, it reserves the slots that the erase needs.
- **One service**: `build` builds one service in its slab: the address space with the stack, the maps of the shared frames, the CNode with the granted capabilities, and the TCB, in this order. For a read-only map it first tries to map the read-only copy writable and requires `NO_RIGHTS`, and only then maps it read-only. The same table always uses the same number of slots in the same order, so a rebuild can run in the same range of slots.
- **After a retire**: `release` runs after the root task has revoked the slab of a service. It removes the mapping records of that service's views and zeroes the frames whose `wipe_after` names the service.

The interpreter reaches the kernel through the trait `Host` of `k0-plan`, which has ten functions. The root task implements it with system calls, and the host tests implement it with a mock. A call that fails ends the function with the name of the step, and the interpreter makes no further call.

The following stays hand-written: the entry points of the two services (`term_entry` in `service.rs` and `vault_entry` in `oracle.rs`), and in `service.rs` the cut of each slab, the start of a built task, the hand-over of the boot seed, the root task's own admin copy of the vault endpoint, the erase of a slab, the hostile-task check and the restart tests (see [terminal.md](terminal.md#the-terminals-wiring-and-the-hostile-task-check)). The supervisor's policy stays in `userspace/k0-sup`. It takes its limits from the table.

## How it is tested

**Host tests** (`tools/host-test.sh`): `k0-plan-gen` has 159 tests and `k0-plan` has 12.

The tests of `k0-plan-gen` check the following:

- **The parser**: the accepted forms, and 47 forms outside the subset, each of which must be refused with the right rule at the right line.
- **The rules**: for each of the 27 rules there is at least one file that must be refused with that rule among its messages, and a test fails when a rule has no such file. The file of the repository must pass in all 9 feature combinations.
- **The messages**: all violations of one file are reported, in the order of their lines, and a message that holds only in some combinations names the first of them.
- **The output**: the generated text for the image with the vault and for the image without it equals two recorded files, in every combination the same input gives the same bytes, and the implied features are applied.
- **Hostile input**: 20000 mutations of the file with a fixed seed (flipped bits, removed bytes, removed and doubled lines, inserted characters) and every prefix of the file. The generator must not panic, must give the same result twice, and must never give a table with a vault for a build without `vault`. A table that it gives for a build with `terminal` must equal the table of the file of the repository in everything but the four values that a file can change and the order of the items.
- **The needs**: the list equals what `service.rs` reads, with the same feature conditions. The file of the repository equals the recorded file. A file with only a terminal is refused for an image with `terminal` and `vault` and taken for an image without `vault`. A changed value is reported at the line of its key.
- **Nothing extra**: the list equals the wiring of the file of the repository, item by item. Files with a further grant, map, shared object or root badge, with a stronger right, or with an item of the vault left in images without `vault` are refused. Among them are two files that were accepted before this rule: one also grants the console to the vault, and one also maps `admin-req` read-only into the terminal. A further item is refused in all 9 feature combinations, also when its `when` names a feature that the build does not have. Every message must name the right line. A file with the same items in another order is accepted.

The tests of `k0-plan` check the following:

- **The table**: copies of the two recorded tables, kept by hand in `userspace/k0-plan/src/tests.rs`, compile and equal tables that the test builds by hand. No test compares the copies with the recorded files of `k0-plan-gen`.
- **The check at boot**: `Plan::check` takes the recorded tables with both granule sizes, refuses each of a series of corrupted tables, and follows the granule size (a slab that is large enough with 16 KiB can be too small with 4 KiB).
- **The interpreter**: on a mock host the system calls come in exactly the expected order, with and without the vault. A rebuild makes the same calls in the same order and takes the same number of slots. Every call that fails ends the function with its step and without a further call. Without `Plan::check` the interpreter still does not grant a frame, and it makes no call for a service number that is not in the table. It does not repeat the other checks.

**Boot**: every image built with `terminal` builds its services through the table. The rows `term`, `term-max`, `term-el2`, `term-gicv2`, `term-16k`, `term-no-vault`, `term-no-alg`, `term-uefi`, `term-uefi-acpi` and `hvf-term` of the boot matrix and the scripted session `tools/term-test.py` passed without a change to their expected lines when the wiring moved into the file. The checks of the table at boot print no line of their own when they pass.

## Known gaps

> [!NOTE]
> Schema 1 makes one promise. A file that the generator takes keeps the isolation rules above in all 9 feature combinations and for both granule sizes, and it gives no service more than the list of schema 1. If the build has `terminal`, the table also holds everything that the task code relies on, with the values the code expects, and the root task compiles. Everything in the following list is outside that promise.

- **The list is written by hand**: the generator holds the file to the list, but nothing checks that the task code needs every right of the list (see [The values the task code fixes](#the-values-the-task-code-fixes)).
- **The check at boot does not know the list**: `Plan::check` checks the structure of the table. A table with a further grant that the isolation rules allow would pass it. Only the generator refuses such a file.
- **Two roles, and wiring fixed by the task code**: the file cannot add a service of a new kind, it cannot add a grant, a map or a shared object, and it cannot change the slots, badges, addresses and rights that the task code uses. Each of these needs a change of the task code and of the list.
- **The generator is trusted**: it runs on the build machine, like the build scripts, and the root task is trusted as before. The checks at boot repeat only what the interpreter relies on.
- **Not what a task does**: the file says what a service holds. It says nothing about what the code of the service does with it.
- **Not availability or timing**: the file does not bound how long a service runs or waits, and it does not put a service into a time partition domain. All services still run in the root domain.
- **No image per task**: all code is in the one root task image, and nothing is loaded after boot.
- **The self-tests are wired by hand**: the wiring of the self-tests and of the oracle self-test is not in the file.
- **Two supervision values are not tied**: `period_ticks` is not checked against `poll_wait_ticks` (see the warning above).
- **The boot checks have no failing run on a machine**: a corrupted table is tested only on the host, against `Plan::check`. The placement check and the feature check are in `service.rs` and have no test that makes them fail. No boot test starts an image with a wrong table.
- **No coverage-guided fuzzing**: the hostile input of the generator is the mutation test with a fixed seed. The generator reads a file of the repository, not input from outside the build.
