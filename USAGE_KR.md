# K0 사용법

<div align="center">

[English](USAGE.md) | 한국어

</div>

이 문서는 K0를 빌드하고 실행해서 제대로 동작하는지 확인하는 방법을 설명합니다. ARM 하드웨어는 필요 없습니다. 모든 것을 ARM 컴퓨터처럼 동작하는 프로그램인 QEMU에서 실행합니다.

## 준비물

- **rustup**: Rust 설치 도구입니다. 첫 빌드 때 K0가 사용하는 컴파일러와 도구 묶음(툴체인: Rust 1.89.0과 `rust-toolchain.toml`에 적힌 구성 요소)을 알아서 내려받습니다.
- **QEMU**: 펌웨어 파일을 포함한 `qemu-system-aarch64`가 필요합니다. macOS에서는 `brew install qemu`, Debian이나 Ubuntu에서는 `qemu-system-arm`과 `ipxe-qemu` 패키지를 설치합니다.
- **C 컴파일러**: 빌드 스크립트에 필요합니다. macOS에서는 Xcode 명령줄 도구, 그 밖의 환경에서는 `gcc`를 사용합니다.
- **UEFI 펌웨어**: QEMU용이며, UEFI로 부팅할 때만(뒤의 "UEFI로 부팅" 참고) 필요합니다. Homebrew의 `qemu`에는 이미 들어 있습니다. Debian이나 Ubuntu에서는 `qemu-efi-aarch64` 패키지를 설치합니다.

외부 라이브러리는 전부 `vendor/` 폴더에 들어 있습니다. 따라서 툴체인을 한 번 설치한 뒤에는 빌드에 인터넷 연결이 필요 없습니다.

## K0 실행

```sh
$ cargo virt
```

커널을 콘솔 드라이버와 함께 빌드하고 QEMU에서 시작합니다. 부팅 메시지는 터미널에 나타납니다. 자가 테스트가 끝나도 커널은 계속 돌면서 1초마다 `k0: tick N`을 출력합니다.

> [!TIP]
> 커널이 스스로 끝나지 않으므로 QEMU를 끄려면 `Ctrl-A`를 누른 다음 `X`를 누르세요.

### 콘솔 feature

K0에서 입력 및 출력은 선택 사항입니다. 커널 크레이트의 Cargo features로 선택할 수 있습니다.

> [!NOTE]
> 콘솔 입력과 운영자 터미널도 feature이지만 기본으로는 꺼져 있습니다. 뒤의 "운영자 터미널"에서 설명합니다.

콘솔 출력은 콘솔 feature를 포함해 빌드한 이미지에만 있습니다. 입력은 `console-input` 또는 `terminal`을 포함해 빌드한 이미지에만 있습니다. `cargo virt`는 `cargo run -p k0-kernel --features console`의 별칭이므로 항상 콘솔을 포함합니다. 다음 그림은 빌드에 포함한 feature에 따라 출력이 어디에 닿는지 보여 줍니다.

<p align="center">
  <img src="assets/console-features_KR.svg" alt="빌드에 포함한 feature에 따른 출력 경로. feature 없이 빌드한 이미지는 메모리의 부트 로그에만 출력하고, 콘솔 feature로 빌드한 이미지는 해당 UART에도 출력합니다.">
</p>

다음 표는 feature와 각 feature가 더하는 것입니다.

| feature | 더하는 것 |
| --- | --- |
| `console-pl011` | PL011 UART와, 같은 레지스터를 사용하는 SBSA UART용 송신 드라이버 |
| `console-16550` | 16550 계열 UART용 송신 드라이버 |
| `console` | 두 드라이버 모두 |

셋 다 `default`에 들어 있지 않습니다. `default`에는 `granule-4k`만 있습니다. feature는 콘솔 출력을 더하기만 하고 기본으로 켜지지 않으며, 16 KiB 이미지는 `--no-default-features`로 빌드합니다. 따라서 **모든 명령에 원하는 feature를 직접 적어야 합니다**. 다음과 같이 입력할 수 있습니다.

```sh
$ cargo build -p k0-kernel --features console --offline                                                             # 콘솔이 있는 4 KiB 이미지
$ cargo build -p k0-kernel --offline --no-default-features --features granule-16k,console --target-dir target/g16   # 콘솔이 있는 16 KiB 이미지
$ cargo build -p k0-kernel --offline                                                                                # 콘솔이 없는 이미지
```

콘솔 feature 없이 빌드한 이미지에는 UART 드라이버 코드가 없습니다. 이 이미지는 콘솔 장치 페이지를 매핑하지 않으며 UART에 아무것도 쓰지 않습니다. 커널의 모든 줄과 첫 프로그램의 모든 줄은 커널 메모리의 부트 로그에만 남습니다(뒤의 "메모리에서 부트 로그 읽기" 참고). 이때 커널은 `k0: no console (driver not built in)` 줄을 출력합니다. 드라이버가 하나뿐인 이미지는 다른 종류의 콘솔도 같은 방식으로 다룹니다. 예를 들어 QEMU virt에는 PL011이 있으므로 `console-16550`만 포함한 이미지는 거기서 조용합니다.

feature와 상관없이 바뀌지 않는 것도 있습니다.

- 커널은 여전히 디바이스 트리의 콘솔 노드를 찾아 검증합니다. 따라서 콘솔을 사용하지 않을 이미지라도 콘솔 검증에 실패하는 디바이스 트리는 거부합니다.
- `DEBUG_PUTC` 시스템 콜과 Console 케이퍼빌리티도 그대로 있습니다. 첫 프로그램의 출력은 여전히 부트 로그에 닿습니다.
- UEFI 로더는 여전히 펌웨어 콘솔로 자기 줄을 출력합니다.

feature 조합마다 **같은 ELF 경로**에 결과가 기록됩니다. 콘솔 이미지를 남겨 두려면 다른 이미지는 별도 폴더에 빌드하세요. 예를 들어 `--target-dir target/quiet`를 사용합니다.

부팅하지 않고 이미지가 어떤 콘솔 드라이버로 빌드됐는지 확인하려면 다음과 같이 입력할 수 있습니다.

```sh
$ grep -a 'k0: console drivers' <이미지 파일>
```

이 줄은 `k0: console drivers [pl011 16550]`이거나 `[pl011]`, `[16550]`, `[none]`입니다. 커널도 플랫폼을 올릴 때 같은 줄을 맨 먼저 출력합니다. 이것은 표지일 뿐 증명이 아닙니다. `cargo run -p k0-kernel`만 사용하면 콘솔 없는 이미지가 부팅되고, `tools/qemu-virt-runner.sh`가 그 사실을 알려 줍니다.

### 출력 읽는 법

다음 표는 콘솔 드라이버가 있는 이미지가 출력하는 줄과 그 뜻입니다. `k0:`로 시작하는 줄은 커널이, `root:`로 시작하는 줄은 첫 프로그램인 루트 태스크가 출력한 것입니다.

| 줄 | 뜻 |
| --- | --- |
| `root: hello from EL0` | 첫 프로그램이 사용자 모드에서 돌기 시작함 |
| `k0: dtb seeds wiped <n>B` | 루트 태스크를 시작하기 직전에, 커널이 디바이스 트리 사본 안의 난수 시드 바이트(`rng-seed`, `kaslr-seed`)를 0으로 지우고 다시 읽어 확인함. QEMU virt에서는 `40B`로 나옴. 모든 이미지가 출력함 |
| `root: boot seed from rng-seed bytes 0x... and rndr` 또는 `... without rndr` | 커널이 루트 태스크에 넘긴 부트 시드에 난수 재료를 얼마나 넣었는지 알려 줌. `rng-seed` 바이트 수와, CPU의 난수 명령 RNDR이 보탰는지 여부임. 시드 자체는 출력하지 않음. 모든 이미지가 출력함 |
| `root: ... pass` | 자가 테스트 한 묶음이 통과함 |
| `root: secret at 0x...` 다음에 같은 주소의 `k0: task fault ... far 0x...` | 격리된 태스크가 루트 태스크만 볼 수 있는 메모리를 읽으려다 정확히 그 주소에서 멈춤 |
| `k0: task fault ...`와 `k0: unknown syscall 65535, killing task` | 테스트가 일부러 일으킨 규칙 위반. 매번 규칙을 어긴 태스크만 멈춤. 정상 실행에서는 `k0: task fault` 줄이 정확히 6개, `k0: unknown syscall` 줄이 1개 나옴. `vault` feature를 포함해 빌드한 이미지에서는 `k0: task fault` 줄이 8개 나옴 |
| `k0: kernel reserve <T> tables + <E> address space entries = <B> bytes in <N> ranges` | 커널이 넘겨 주는 메모리 범위마다 맨 위에 자기 페이지 테이블과 주소 공간 목록용 메모리를 따로 떼어 둠. `k0: untyped` 줄보다 먼저 출력됨. QEMU virt 512 MiB에서는 `262 tables + 130124 address space entries = 0x206000 bytes in 3 ranges`로 나오며, 항목 수는 이미지 크기에 따라 달라짐 |
| `k0: memory <base> + <size> not handed out (<reason>)` | 메모리 범위가 너무 작아 그 예비 몫을 담지 못하거나, 몫을 매핑하지 못하거나, 온전한 페이지가 하나도 없어서 커널이 그 범위를 넘겨 주지 않음. 부팅은 계속됨. QEMU virt의 정상 실행에서는 나오지 않음 |
| `root: tcb status tests pass` | 태스크가 시작 전인지, 살아 있는지, 끝났는지 알려 주는 호출(`TCB_STATUS`)이 각 상태의 태스크에 대해 올바른 답을 줌. `root: fault isolation tests pass` 뒤에 나옴 |
| `root: timeout tests pass` | IPC 타임아웃 자가 테스트가 통과함 |
| `root: untyped split tests pass` | 큰 블록에서 `UNTYPED_SPLIT`으로 잘라낸 8 그래뉼짜리 메모리 예산을 받은 태스크가 거기서 오브젝트를 정확히 8개 얻음. 그 뒤 블록을 회수해 처음부터 다시 사용했고, 거기서 읽은 프레임은 0이었음. `root: timeout tests pass` 뒤에 나옴 |
| `root: slice test yield pass`, `root: slice test block pass` | 두 틱 사이에 CPU를 받은 태스크(`YIELD` 또는 앞선 태스크가 기다림)가 처음 만난 틱에 끊기지 않았음. `root: preempt test pass`보다 앞에 나옴 |
| `root: preempt test pass` | 양보하지 않는 태스크는 여전히 타이머가 끊음 |
| `root: partition refusal pass` | 시간 분할의 두 시스템 콜이 잘못된 요청을 모두 거부함(틀린 케이퍼빌리티, 형식이 틀린 표, 호출자의 도메인이 없는 표, 범위 밖의 도메인, 이미 실행된 태스크, 제어 케이퍼빌리티의 복사) |
| `root: partition window pass` | 루트 태스크가 9틱짜리 시간 분할 표를 정해 한 바퀴 돌렸고, 각 도메인의 태스크가 기대한 순서로 실행됨. 약 13초가 걸림. 이 줄 앞에 `root: partition window retry`가 나오면 호스트가 QEMU를 1초 넘게 멈춰 세워서 테스트가 한 번 더 실행된 것임 |
| `root: partition sealed` | 루트 태스크가 시간 분할의 제어 케이퍼빌리티를 삭제함. 여기부터 이미지는 도메인 하나로 실행되고, 다음 부팅까지 어떤 것도 표를 정할 수 없음 |
| `root: kernel reserve tests pass` | 커널 예비 공간 자가 테스트가 통과함(주소 공간 300개를 동시에 유지, 여러 페이지 테이블 블록에 걸친 untyped 메모리에서 프레임 생성) |
| `root: oracle tests pass` | 서명 오라클 자가 테스트가 통과함. `vault` feature를 포함해 빌드한 이미지만 출력함(뒤의 "서명 오라클" 참고) |
| `root: oracle made no key (boot seed has no entropy)` | 부트 시드가 약해서 볼트가 키 생성을 거부함. `vault` feature를 포함해 빌드한 이미지만 출력할 수 있으며, 이때 `root: oracle tests pass`는 뒤따르지 않음 |
| `root: sched tests pass` | 마지막 자가 테스트 묶음이 통과함 |
| `k0: idle (waiting for a timeout)` | 모든 태스크가 기다리는 중이고 시간 제한이 있는 대기가 하나 이상이어서, 커널이 멈추지 않고 다음 인터럽트를 기다림. 부팅당 최대 한 번 출력됨 |
| `k0: all tasks stopped (none ready, no timeout pending)` | 모든 태스크가 기다리는 중이고 시간 제한이 있는 대기가 없음. 지금은 태스크를 깨울 수 있는 것이 없어서 머신은 유휴 상태로 남음. 정상 실행에서는 나오지 않고, 부팅 테스트는 이 줄을 실패로 처리함. 부팅당 최대 한 번 출력됨 |
| `k0: tick N` | 커널이 아직 돌고 있음. 시간 분할 창 테스트가 실행되는 동안에는 이 줄이 잠시 멈춤(QEMU virt에서는 로그가 `k0: tick 6`에서 `k0: tick 19`로 넘어감). 루트 도메인이 아닌 도메인이 적힌 시간 분할 표가 정해져 있는 동안에는 커널이 주기적인 틱 줄을 출력하지 않기 때문임 |

`root: FAIL`, `k0: FATAL`, `k0: PANIC`, `k0: EXCEPTION` 같은 줄은 **문제가 생겼다는 뜻**입니다. "자동 테스트"에서 설명하는 부팅 테스트가 전체 목록을 대신 확인해 줍니다.

### 다른 실행 방법

다음과 같이 환경 변수를 지정해 실행 방식을 바꿀 수 있습니다.

```sh
$ cargo virt --release                                              # 최적화 빌드
$ K0_QEMU_CPU=max cargo virt                                        # 보안 기능(PAC, PAN, RNDR)이 더 있는 최신 CPU 모델
$ K0_QEMU_MACHINE=virt,gic-version=3,virtualization=on cargo virt   # QEMU가 커널을 하이퍼바이저 단계(EL2)에서 시작하게 함
$ K0_QEMU_MACHINE=virt,gic-version=2 cargo virt                     # GICv2 인터럽트 컨트롤러
$ K0_QEMU_MEM=4G cargo virt                                         # 메모리 늘리기
```

러너 스크립트 `tools/qemu-virt-runner.sh`가 이 변수들로 QEMU 명령줄을 만듭니다. 변수를 빈 값으로 두면 해당 QEMU 옵션을 제거합니다. 다음 표는 변수와 기본값입니다.

| 변수 | 기본값 |
| --- | --- |
| `K0_QEMU_MACHINE` | `virt,gic-version=3` |
| `K0_QEMU_CPU` | `cortex-a72` |
| `K0_QEMU_SMP` | `1` |
| `K0_QEMU_MEM` | `512M` |
| `K0_QEMU_ACCEL` | 없음(QEMU의 소프트웨어 에뮬레이션, TCG) |
| `K0_IMAGE_TEXT_OFFSET` | 없음. 이미지 헤더의 `text_offset`을 바꾼 사본으로 부팅해서 같은 이미지를 다른 물리 주소에 적재함 |
| `K0_IMAGE_DTB_POINTER` | 없음. 커널이 `x0`으로 받는 디바이스 트리 포인터를 바꾼 사본으로 부팅함. `end`는 정렬된 마지막 주소(0xFFFFFFFFFFFFFFF8)이고, 그 밖에는 16비트 조각 하나만 채워진 주소(예: 0x4a000000)를 줌. 부팅 매트릭스가 잘못된 포인터를 넘길 때와, QEMU가 고치지 않은 디바이스 트리를 `-device loader`로 실어 부팅할 때 씀 |
| `K0_QEMU_MONITOR` | 없음. QEMU 모니터용 유닉스 소켓 경로로, 메모리에서 부트 로그를 읽을 때 사용함 |

`--` 뒤의 인자도 여전히 그대로 QEMU에 전달됩니다.

### 16 KiB 빌드

커널은 기본으로 4 KiB 메모리 페이지를 사용합니다. 16 KiB 버전은 빌드 옵션이며 실행 중에 선택할 수 없습니다. 다음과 같이 빌드하고 시험할 수 있습니다.

```sh
$ cargo build -p k0-kernel --offline --no-default-features --features granule-16k,console --target-dir target/g16
$ K0_QEMU_CPU=max tools/qemu-boot-test.sh target/g16/aarch64-unknown-none-softfloat/debug/k0-kernel
```

4 KiB feature가 기본으로 켜져 있고 둘이 함께 켜지면 빌드가 멈추기 때문에 `--no-default-features`가 필요합니다. `--target-dir`은 16 KiB 이미지를 일반 이미지와 따로 둡니다. 16 KiB 이미지는 16 KiB 페이지를 지원하지 않는 CPU(예: `cortex-a72`)에서는 부팅을 거부합니다.

> [!IMPORTANT]
> `--no-default-features`를 사용하므로 콘솔 feature도 직접 적어야 합니다.

### 고정 빌드

이미지를 한 플랫폼에 묶으려면 먼저 타겟을 한 번 부팅해서 부트 로그의 `k0: platform ` 뒤에 나오는 글자를 복사합니다. 그다음 그 글자를 `K0_PIN`에 설정해 빌드합니다. 다음과 같이 입력할 수 있습니다.

```sh
$ K0_PIN='<"k0: platform " 뒤의 글자>' cargo build -p k0-kernel --features console --offline --target-dir target/pin
```

고정한 이미지는 찾아낸 플랫폼, 진입 단계, RAM 범위가 다르면 부팅을 거부합니다. 고정 빌드도 다른 빌드와 마찬가지로 원하는 feature를 직접 적습니다. 이 기능은 보드를 잘못 선택했거나 디바이스 트리를 바꿔치기한 경우를 잡아냅니다.

> [!NOTE]
> 고정 빌드는 악의적인 부트 체인을 막는 방어가 아닙니다. 비교에 사용하는 값이 디바이스 트리에서 나오기 때문입니다.

### 메모리에서 부트 로그 읽기

커널이 출력하는 모든 줄은 메모리의 16 KiB 버퍼에도 남습니다. 이 중 6 KiB까지를 EL0 출력이 사용할 수 있고, 타이머 틱 줄은 처음 4개만 기록됩니다. 커널이 부팅을 거부했거나, 지원하는 콘솔이 없거나, 콘솔 feature 없이 빌드한 이미지일 때는 **이 버퍼가 유일한 기록**입니다. QEMU를 `K0_QEMU_MONITOR=<소켓 경로>`로 시작했다면 다음과 같이 읽을 수 있습니다.

```sh
$ tools/boot-log.py <커널 ELF> <적재 주소> <QEMU 모니터 소켓>
```

적재 주소는 이미지를 올린 물리 주소입니다. 이미지를 고치지 않은 QEMU `virt`에서는 `0x40080000`입니다.

### 서명 오라클

서명 오라클은 격리 코어 위에서 도는 첫 번째 서비스입니다. 볼트 태스크가 Ed25519 키 하나를 가지고 있고, 클라이언트 태스크는 IPC로 서명과 공개 키를 받을 뿐 키는 보지 못합니다. 오라클은 선택 사항이며 기본으로는 꺼져 있습니다. 커널 크레이트에는 이를 위한 feature가 두 개 있으며, feature는 더하기만 합니다.

| Feature | 추가하는 것 |
| --- | --- |
| `vault` | 볼트 서비스와 그 프로토콜, 고정된 정책, 자가 테스트. 서명 알고리즘은 없으며 모든 서명 요청에 "unsupported"로 답함 |
| `vault-ed25519` | `vault`를 포함하고 Ed25519(FIPS 186-5와 RFC 8032의 SHA-512를 사용하는 PureEdDSA)를 추가함 |

볼트의 코드는 루트 태스크 이미지에 포함되므로 빌드할 때 feature를 직접 적어야 하며, `cargo virt`에는 들어 있지 않습니다. 오라클이 있는 이미지는 다음과 같이 빌드하고 실행할 수 있습니다.

```sh
$ cargo run -p k0-kernel --features console,vault-ed25519
```

부팅 테스트로도 확인할 수 있습니다. 오라클 자가 테스트는 일부러 일으키는 폴트를 두 번 더 추가하므로, 테스트는 `k0: task fault` 줄이 6개가 아니라 8개라고 기대해야 합니다. 다음과 같이 입력할 수 있습니다.

```sh
$ cargo build -p k0-kernel --features console,vault-ed25519 --offline
$ K0_BOOT_FAULTS=8 K0_BOOT_REQUIRE='k0: dtb seeds wiped 40B|root: oracle tests pass' tools/qemu-boot-test.sh
```

부트 로그에는 "출력 읽는 법"의 줄에 더해 다음 줄이 보여야 합니다.

- `k0: dtb seeds wiped 40B`와 `root: boot seed from rng-seed bytes 0x0000000000000020 without rndr`입니다(`K0_QEMU_CPU=max`에서는 두 번째 줄이 `and rndr`로 끝납니다). QEMU virt는 32바이트 `rng-seed`를 제공하며, 이것이 `0x20`입니다.
- `k0: task fault` 줄이 두 개 더 나와 모두 8개입니다. 자가 테스트가 일부러 메모리 규칙을 어기게 하는 클라이언트 둘에서 나온 줄입니다.
- `root: sched tests pass` 앞의 `root: oracle tests pass`입니다. 이 줄은 오라클의 검사가 모두 통과했다는 뜻입니다. 볼트가 공개 RFC 8032 테스트 시드로 키를 만들었고, 서명자가 검증되는 서명을 받았으며, 메시지나 서명을 바꾸면 검증되지 않고, 관리자와 읽기 전용 클라이언트는 서명을 요청했을 때 거부되었으며, 키를 지운 뒤에는 서명이 거부되었습니다.

볼트는 부트 시드에 `rng-seed` 바이트가 32개 이상 있거나 RNDR에서 온 256비트가 있을 때만 키를 만듭니다. 그렇지 않으면, 예를 들어 디바이스 트리에 `rng-seed`가 없고 CPU에 RNDR도 없는 머신에서는 볼트가 `NO_ENTROPY`로 답하고 키를 만들지 않습니다. 그러면 루트 태스크가 `root: oracle made no key (boot seed has no entropy)`를 출력하고 오라클 테스트를 거기서 멈춥니다. `root: oracle tests pass`는 나오지 않으므로 이 줄을 요구하는 부팅 테스트는 실패하며, 이것이 의도한 결과입니다.

> [!NOTE]
> Ed25519 구현은 vendor에 넣은 `ed25519-dalek` 2.2.0 크레이트이며 어떤 종류의 검증도 받지 않았고, 키는 승인된 난수 비트 생성기에서 나오지 않습니다. 키는 하나뿐이고, 영속성도 키의 가져오기나 내보내기도 운영자 인증도 아직 없습니다. 클라이언트가 엔드포인트 하나를 함께 사용하므로 볼트의 가용성은 보호되지 않으며 타임아웃을 써야 합니다. 루트 태스크는 신뢰 대상이며 볼트를 읽을 수 있습니다. 오라클은 QEMU(TCG와 HVF)에서만 실행해 보았습니다. 자세한 내용과 한계는 [SECURITY_KR.md](SECURITY_KR.md)에 있습니다.

### 운영자 터미널

운영자 터미널은 직렬 포트에서 명령을 입력해 볼트와 대화하는 작은 태스크입니다. 선택 사항이며 기본으로는 꺼져 있습니다. 커널 크레이트의 feature 두 개로 선택하며, feature는 더하기만 합니다.

| Feature | 추가하는 것 |
| --- | --- |
| `console-input` | 콘솔 UART용 커널 수신 경로와 시스템 콜 `CONSOLE_READ`. 동작하려면 콘솔 드라이버 feature가 필요함. 수신은 PL011과 SBSA UART에만 있으므로 16550 콘솔에는 출력만 있고 입력은 없음 |
| `terminal` | 루트 태스크 이미지 안의 터미널 태스크로, 자가 테스트 뒤에 서비스로 시작함. `console-input`을 켬. `vault`를 포함하면 터미널이 볼트의 운영자가 되고, `vault-ed25519`를 포함하면 Ed25519 키를 만들 수 있음 |

`console-input` 없이 빌드한 이미지에는 수신 코드도 `CONSOLE_READ`도 새 로그 줄도 없습니다. `terminal` 없이 빌드한 이미지에는 터미널 코드가 없습니다. 다음과 같이 빌드하고 실행할 수 있습니다.

```sh
$ cargo build -p k0-kernel --features console,terminal,vault-ed25519
$ cargo run -p k0-kernel --features console,terminal,vault-ed25519
```

`cargo run`은 직렬 포트를 내 터미널에 연결해 QEMU를 시작합니다. 이때 QEMU 자신의 이스케이프 키는 `Ctrl-A`입니다(`Ctrl-A`를 누른 다음 `X`로 QEMU 종료). 따라서 `Ctrl-A`는 K0에 전달되지 않습니다.

자가 테스트가 끝나면 루트 태스크가 볼트를 다시 시작하는 방법을 시험해 보고, 볼트를 시작해 부트 시드를 넘기고, 터미널과 똑같이 연결한 적대적 태스크 둘을 돌리고(둘 다 거부되어 폴트로 끝나야 함), 관리자 케이퍼빌리티를 버린 뒤 터미널을 시작합니다. 부트 로그에는 `root: vault restart test pass`, `root: vault seeded`, `root: terminal console filter [...]`, `root: terminal wiring holds`, `k0: task fault` 두 줄, `root: terminal restart test pass`, `root: service started`, 그다음 배너가 나옵니다. 그 뒤로 터미널과 볼트가 계속 실행되는 동안 루트 태스크는 아무것도 출력하지 않습니다(아래 "터미널이나 볼트가 끝날 때" 참고). 입력 경로가 없는 머신에서는 `root: no console input, terminal not started`가 나옵니다. 처음 읽은 뒤에는 주기적인 `k0: tick N` 줄이 멈추고, `k0: tick lines off (console input in use)` 한 줄이 그 사실을 알립니다. 다음 세션에서 모든 명령은 `ok` 또는 `err <reason>` 중 정확히 한 줄로 끝납니다.

```
K0 operator console, type 'help'
k0> vault status
state=seeded
alg=none
selftest=passed
seed=rng-seed
validated=no
ok
k0> vault keygen ed25519
state=ready
alg=ed25519
ok
k0> vault pubkey
pubkey=<32 hex characters>
       <32 hex characters>
ok
k0> vault zeroize
hint=type 'vault zeroize confirm' to erase the key
err confirm-required
k0>
```

값은 `name=value` 형태로 출력됩니다. 화면 프롬프트는 `k0> `입니다. 다음 표의 첫 열이 입력하는 명령입니다.

| 명령 | 인자 | 하는 일 |
| --- | --- | --- |
| `help` | | 명령 목록을 출력함 |
| `vault status` | | 볼트 상태를 출력함(아래 참고) |
| `vault pubkey` | | 공개 키를 출력함 |
| `vault keygen <alg>` | `ed25519` | 보관 중인 시드로 고른 알고리즘의 키를 만들고 시드를 지움 |
| `vault zeroize confirm` | | 키를 지움. `vault zeroize`만 입력하면 `hint=type 'vault zeroize confirm' to erase the key`와 `err confirm-required`를 출력함 |

`vault status`는 `state=fresh|seeded|ready|zeroized|failed`, `alg=none|ed25519`, `selftest=passed|failed`, `seed=none|rng-seed|rndr|rng-seed+rndr`, `validated=no`를 출력합니다. `seed=rng-seed`는 바이트가 있었다는 뜻이지 예측할 수 없다는 뜻이 아닙니다. 구현이 어떤 종류의 검증도 받지 않았으므로 `validated=no`는 항상 출력됩니다. `vault pubkey`는 `pubkey=`와 16진수 32자를 출력하고, 7칸 들여쓴 둘째 줄에 나머지 32자를 출력합니다. 볼트는 부팅 한 번에 키를 하나만 만듭니다. `vault keygen`을 한 번 더 하면 `err key-exists`가 나오고, `vault zeroize confirm` 뒤에는 재부팅해야 합니다. `vault` feature가 없으면 `help`는 `help`만 나열하고 `vault ...`는 `err no-vault`로 답합니다.

다음 표의 키는 입력 중인 줄에 작용합니다.

| 키 | 효과 |
| --- | --- |
| Enter(CR 또는 LF) | 줄을 실행함. 한 줄은 최대 64자이며 출력 가능한 ASCII만 허용함 |
| Backspace 또는 DEL | 한 글자를 지움 |
| `Ctrl-C` 또는 `Ctrl-U` | 줄을 취소함(`^C` 또는 `^U`로 표시) |
| ESC 시퀀스(방향키) | 무시함 |

프롬프트가 나오기 전에 UART에 도착한 바이트는 버려집니다. 입력이 유실되면(FIFO 오버런, 브레이크, 프레이밍 또는 패리티 오류) 다음 줄 끝까지 모두 버리고 명령은 `err input-lost`로 답합니다. 전달은 됐지만 제때 응답받지 못한 keygen 또는 zeroize는 `hint=run 'vault status' to see whether it took effect`를 덧붙입니다. 다음 표의 오류 이름은 `err ` 뒤에 나오는 것입니다.

| 오류 | 뜻 |
| --- | --- |
| `unknown-command` | 모르는 명령 |
| `bad-argument` | 인자가 틀렸거나 빠짐 |
| `line-too-long` | 한 줄이 64자를 넘음 |
| `input-lost` | 줄이 끝나기 전에 입력이 유실됨 |
| `confirm-required` | `confirm` 없는 `vault zeroize` |
| `denied` | 운영자에게 허용되지 않은 동작 |
| `no-vault` | 이미지에 볼트가 없음 |
| `no-key` | 볼트에 키가 없음 |
| `key-exists` | 볼트가 이번 부팅에서 이미 키를 만듦 |
| `no-entropy` | 부트 시드에 엔트로피가 없음 |
| `unsupported-algorithm` | 이 이미지에 없는 알고리즘 |
| `zeroized` | 키가 지워짐. 재부팅이 필요함 |
| `vault-failed` | 볼트가 실패해 시드와 키를 지움 |
| `vault-timeout` | 볼트가 제때 응답하지 않음 |

> [!WARNING]
> 직렬 포트에는 인증이 없습니다. 포트를 쥔 사람이 곧 운영자이며, 키 삭제를 포함해 운영자의 네 가지 동작(`STATUS`, `PUBLIC_KEY`, `KEYGEN`, `ZEROIZE`)을 그대로 할 수 있습니다. 운영자는 서명을 받을 수 없고, 시드를 넘길 수 없으며, 정책을 바꿀 수 없습니다.

계속 유효한 한계와 다루지 않는 부분은 다음과 같습니다.

- **커널 코드**: 수신 코드는 EL1에서 실행됩니다. 작고 바이트를 해석하지 않지만, 외부 당사자가 구동하는 커널 코드입니다. 사용자 공간 드라이버에는 장치 및 인터럽트 위임이 필요한데, K0에는 그것이 없습니다.
- **타이밍**: 외부 당사자가 이제 태스크가 도는 동안 인터럽트를 일으킬 수 있고(바이트는 읽는 쪽이, 선로 오류가 난 문자는 틱당 256개가 상한을 정함), 읽는 쪽은 틱보다 정밀한 도착 시각을 알게 됩니다. 다른 태스크가 빼앗긴 시간을 알아챌 수 있습니다. 이 타이밍 채널은 분석하지 않았습니다.
- **지연**: 입력은 실행 중인 태스크 뒤에서 기다립니다. 우선순위가 없으므로 지연은 준비된 태스크마다 최대 한 틱이며, 실행 중인 태스크가 두 틱 사이에 실행을 넘겨받았다면 한 틱이 더해집니다.
- **하드웨어**: 16550 콘솔에는 입력이 없습니다. SBSA UART 경로, FIFO 오버런, 수신 타임아웃 인터럽트는 QEMU로 실행되지 않고 가짜 UART를 쓰는 호스트 테스트로만 다룹니다. UART 원인 없이 발생하는 인터럽트 선을 끊는 동작도 호스트 테스트로만 다룹니다. 플러드 상황에서 커널이 쓰는 시간을 머신에서 측정하는 테스트는 없습니다. 실제 하드웨어에서는 아무것도 돌려 보지 않았습니다.
- **화면**: 입력 중에 커널 줄이 나타나면 화면의 줄은 갈라지지만 버퍼는 온전하며, Enter는 버퍼 전체를 실행합니다. `Console` 출력이 있는 태스크는 여전히 커널이나 루트 태스크 줄처럼 보이는 줄을 출력할 수 있고, 접두어를 인증하는 것은 없습니다. 터미널은 추가로 자기 현재 줄 안을 지울 수 있습니다.
- **붙잡힌 바이트**: "프롬프트 전에 버림"은 UART에 도착한 바이트를 말합니다. 바이트를 붙잡아 두는 에뮬레이터나 어댑터는 나중에 전달합니다(QEMU가 그렇습니다).
- **서비스**: 서비스 모드에는 서명 클라이언트가 아직 없습니다. 키는 만들어지고 보이지만 다른 태스크가 사용하지 않습니다. 터미널과 볼트가 끝나면 루트 태스크가 부팅당 각각 최대 3번 다시 시작하며, 다시 시작한 볼트에는 키가 없습니다(아래 "터미널이나 볼트가 끝날 때" 참고). 루트 태스크는 신뢰 대상입니다.
- **부트 로그**: 터미널 출력은 메모리 부트 로그의 사용자 몫을 소모합니다. 그 몫이 차면 이후 태스크 출력은 거기에 기록되지 않습니다.
- **볼트**: 이전의 한계는 모두 유지됩니다. 구현은 검증을 받지 않았고, 부채널 분석이 없으며, 키는 승인된 난수 비트 생성기에서 나오지 않고, 영속성도 PQC도 없습니다. 볼트와 터미널의 가용성은 보호되지 않습니다.

콘솔 인터럽트 번호가 틀려도 잃는 것은 입력 경로뿐이며, 부트 로그에 `k0: console input off (...)`가 나옵니다. 이유는 `no console`, `no receive driver for this uart`, `no usable interrupt in the device tree`, `register frame too small`, `console not attached`, `interrupt number out of range`, `interrupt not available`입니다. UART 원인 없이 계속 발생하는 인터럽트 선은 8번 진입한 뒤 `k0: console input off (interrupt N fired without a uart cause)`와 함께 꺼집니다. 입력이 켜지면 부트 로그에 `k0: console input on (pl011 irq 33)`이 나옵니다. 인터럽트 번호는 플랫폼 줄(`k0: platform con=pl011@0x9000000,irq33 ...`)에 들어 있으므로, 이번 변경 이전에 만든 `K0_PIN`은 더 이상 맞지 않아 다시 만들어야 합니다.

### 터미널이나 볼트가 끝날 때

터미널 이미지에서 루트 태스크는 터미널과 볼트를 지켜봅니다. 두 번째 틱마다, 곧 2초마다 두 태스크가 아직 살아 있는지 커널에 묻습니다. 정상 세션에서는 루트 태스크의 줄이 나오지 않습니다. 태스크가 예를 들어 폴트로 끝나면, 루트 태스크는 그 태스크를 만든 메모리를 되찾고 같은 자리에 서비스를 다시 시작합니다. 서비스마다 부팅당 최대 3번 다시 시작하고, 그때마다 먼저 더 오래 기다립니다. 적어도 2틱, 그다음 8틱, 그다음 32틱입니다.

다음 표는 `root: service started` 뒤에 루트 태스크가 출력할 수 있는 줄과 각각의 의미입니다.

| 줄 | 의미 |
| --- | --- |
| `root: terminal ended, restart 1 of 3 after at least 2 ticks` | 터미널 태스크가 끝났음. 대기 뒤에 돌아옴. 숫자는 `restart 3 of 3 after at least 32 ticks`까지 올라감 |
| `root: terminal started again` | 새 터미널 태스크가 실행됨. 배너와 프롬프트가 다시 나오고, 입력하던 것은 사라짐 |
| `root: vault ended and erased, restart 1 of 3 after at least 2 ticks` | 볼트 태스크가 끝났고 그 메모리를 지웠음. 대기 뒤에 키가 없는 볼트가 돌아옴 |
| `root: vault started again without a key` | 새 볼트 태스크가 실행됨. 시드도 키도 없고 받을 수도 없음. `vault status`는 `state=zeroized`를 보여 줌 |
| `root: terminal ended, no console input, not started again` | 터미널이 끝났고 커널에 콘솔 입력 경로가 없어서, 새 터미널이 읽을 것이 없음 |
| `root: terminal ended, restart budget spent, not started again` | 터미널이 세 번째로 다시 시작한 뒤에 끝났음. 재부팅할 때까지 내려가 있음 |
| `root: vault ended and erased, restart budget spent, not started again` | 볼트가 세 번째로 다시 시작한 뒤에 끝났음. 재부팅할 때까지 내려가 있음 |
| `root: vault stopped and erased, no terminal` | 터미널이 완전히 내려가서 루트 태스크가 볼트를 멈추고 그 메모리를 지웠음 |
| `root: vault ended and erased, no terminal, not started again` | 볼트가 다시 시작을 기다리던 중에 터미널이 완전히 내려갔음 |
| `root: supervision over` | 남은 서비스가 없음. 터미널을 다시 쓰려면 재부팅해야 함 |

> [!IMPORTANT]
> 다시 시작한 볼트에는 키가 없고, 머신을 다시 부팅할 때까지 키를 만들 수 없습니다. 부트 시드는 첫 볼트에 한 번 넘겼고, 루트 태스크는 사본을 남기지 않습니다.

`vault-ed25519`에서는 그런 볼트에 `vault keygen ed25519`와 `vault pubkey`가 `err zeroized`로 답합니다. 실행 중인 볼트가 없는 동안에는, 5틱 안에 받는 볼트가 없는 볼트 명령이 `err vault-timeout`으로 답합니다.

여기서 다루지 않는 것은 다음과 같습니다.

- **멈춰 있는 태스크**: 루트 태스크는 끝난 태스크만 알아챕니다. 끝나지 않은 채 멈춰 있는 터미널이나 볼트는 살아 있는 것으로 보입니다.
- **루트 태스크 자신**: 신뢰 대상이며, 루트 태스크를 지켜보는 것은 없습니다. 서비스를 실행하는 동안 자기 점검 하나가 실패하면 `root: FAIL ...`을 출력하고, 볼트의 메모리를 지우기를 시도한 뒤(`root: vault erased before exit` 또는 `root: vault not erased`) 종료합니다.
- **테스트**: 세션 중에 실제 터미널이나 실제 볼트를 끝내는 테스트는 없습니다. 대기와 3번이라는 한도는 호스트에서 커널을 대신하는 모형으로 테스트하고, 터미널 이미지는 부팅할 때마다 서비스별로 재시작 한 번을 대기 없이 시험합니다(`root: vault restart test pass`, `root: terminal restart test pass`).

설계는 [design/kr/terminal_KR.md](design/kr/terminal_KR.md#감독)에 있습니다.

### 서비스의 연결 바꾸기

터미널과 볼트의 연결은 파일 하나, `userspace/root-task/src/system.toml`에 서술되어 있습니다. 이 파일은 서비스마다 받는 메모리의 양, 가지는 케이퍼빌리티, 함께 쓰는 프레임, 루트 태스크가 서비스를 다시 시작하는 횟수를 정합니다. 커널을 빌드할 때마다 이 파일을 검사하고, `terminal`로 빌드한 이미지는 이 파일로 서비스를 만듭니다.

값을 바꾸려면 파일을 고치고 다시 빌드합니다. 예를 들어 부팅당 재시작을 3번이 아니라 2번으로 하고 2폴과 6폴을 기다리게 하려면, 다음과 같이 `[supervise]`의 한 줄을 고칠 수 있습니다.

```toml
[supervise]
backoff_polls = [2, 6]
```

```sh
$ cargo build -p k0-kernel --features console,terminal,vault-ed25519
```

다음 표에서 지금 파일이 바꿀 수 있는 값을 확인할 수 있습니다.

| 키 | 바꾸는 것 |
| --- | --- |
| `[supervise]`의 `backoff_polls` | 부팅당 서비스를 다시 시작하는 횟수(항목의 개수, 많아야 8개)와, 재시작마다 그 전에 루트 태스크가 기다리는 폴 수 |
| `[supervise]`의 `period_ticks` | 루트 태스크의 줄이 알리는 폴 한 주기의 길이(틱) |
| `[supervise]`의 `poll_wait_ticks` | 루트 태스크가 두 폴 사이에 기다리는 타임아웃(틱) |
| `[[service]]`의 `slab_granules` | 서비스를 만드는 메모리의 양, 많아야 64 그래뉼 |

위 "터미널이나 볼트가 끝날 때"의 줄은 저장소의 값을 보여 줍니다(`restart 1 of 3`, `after at least 2 ticks`). 값을 바꾸면 그 줄의 숫자도 함께 바뀝니다.

> [!IMPORTANT]
> 파일의 나머지 값, 즉 슬롯, 배지, 주소, 스택, 권한은 터미널과 볼트의 코드가 정합니다. `terminal`이 있는 빌드는 그 가운데 하나를 바꾼 파일을 거부합니다. `terminal`이 없는 빌드는 이 파일로 서비스를 만들지 않고 이 검사도 하지 않습니다. grant, map, 공유 오브젝트를 더하거나 서비스에 더 센 권한을 주는 파일은 모든 빌드가 거부합니다. 새로운 종류의 서비스는 아직 파일로 서술할 수 없습니다.

> [!WARNING]
> `period_ticks`는 `poll_wait_ticks` + 1과 같게 두세요. n틱짜리 타임아웃은 n + 1번째 틱에 끝나고, 빌드는 두 값이 서로 맞는지 검사하지 않습니다. 다른 값으로 두면 루트 태스크의 줄이 실제와 다른 대기 시간을 알립니다.

파일이 틀리면 빌드가 멈추고, 메시지가 파일, 줄, 규칙, 이유를 알려 줍니다. Cargo는 이 메시지를 `root-task` 빌드 스크립트의 오류 출력에 표시합니다. 다음 줄은 네 가지 예입니다(빌드는 파일의 전체 경로를 출력합니다).

```text
userspace/root-task/src/system.toml:41: V-NEED: the root task needs TERMINAL_GRANT_CONSOLE_SLOT = 1, found 3 (features: vault vault-ed25519 console-input terminal)
userspace/root-task/src/system.toml:54: V-KIND: service "terminal" grant slot 3: grants of untyped are not allowed
userspace/root-task/src/system.toml:36: V-KEY: unknown key "priority" in [[service]]
userspace/root-task/src/system.toml:85: V-EXTRA: service "vault": grant from "console" is not in the wiring of schema 1 for role vault
```

첫 번째 파일은 터미널의 콘솔을 3번 슬롯에 넣었는데, 터미널의 코드는 그곳에서 콘솔을 찾지 않습니다. 두 번째 파일은 터미널에 untyped 케이퍼빌리티를 주려고 했습니다. 세 번째 파일은 없는 키를 사용했습니다. 네 번째 파일은 볼트에 콘솔을 더 주었는데, 볼트의 코드는 콘솔을 사용하지 않습니다. 같은 단계의 실수가 여러 개인 파일에는 실수마다 한 줄이 나옵니다. 문법 오류는 혼자 나오고, 틀린 키는 규칙을 검사하기 전에 나옵니다.

여기서 다루지 않는 것은 다음과 같습니다.

- **목록 자체**: 빌드는 두 서비스가 사용하는 것의 목록(`userspace/k0-plan-gen/src/needs.rs`)과 파일을 비교합니다. 목록은 손으로 작성하고, 서비스의 코드에 목록의 권한이 모두 필요한지 확인하는 테스트는 없습니다. 목록을 바꿀 때는 정책으로 검토해 주세요.
- **두 서비스뿐**: 파일은 터미널과 볼트를 서술합니다. 루트 태스크의 자가 테스트는 지금도 손으로 연결합니다.
- **서비스가 하는 일은 다루지 않음**: 파일은 서비스가 무엇을 쥐는지 말합니다. 서비스의 코드를 검사하지 않고, 시간에 한도를 두지도 않습니다.
- **빌드는 신뢰 대상**: 파일을 검사하는 도구는 다른 빌드 스크립트와 같이 빌드하는 컴퓨터에서 실행되고, 루트 태스크는 전과 같이 신뢰 대상입니다.

모든 키와 규칙, 설계는 [design/kr/system-config_KR.md](design/kr/system-config_KR.md)에 설명되어 있습니다.

## UEFI로 부팅

UEFI는 많은 컴퓨터에서 펌웨어가 프로그램을 시작하는 표준 방식입니다. 펌웨어가 디스크에서 확장자가 `.efi`인 프로그램 파일을 읽어 실행하고, 그 프로그램에 기계의 구성을 알려 줍니다. 로더는 기계를 준비한 다음 다른 프로그램을 시작하는 일 하나만 하는 작은 프로그램입니다. K0에는 자체 UEFI 로더(`crates/k0-efi`와 `loader/`)가 있습니다. 로더가 커널을 안에 품고 있으므로, 펌웨어에는 `.efi` 파일 하나만 있으면 됩니다. 커널은 바뀌지 않으며 UEFI 없이 부팅할 때와 똑같이 시작합니다. 다음 그림은 UEFI 부팅의 경로를 보여 줍니다.

<p align="center">
  <img src="assets/usage-uefi-path_KR.svg" alt="UEFI 부팅의 경로. 커널을 빌드하고, tools/build-loader.sh가 커널을 로더 .efi 파일에 포함하고, 펌웨어가 로더를 시작하고, 로더가 커널을 시작합니다.">
</p>

다음과 같이 입력하면 커널과 로더를 빌드하고 QEMU에서 실행할 수 있습니다.

```sh
$ cargo build -p k0-kernel --features console --offline
$ tools/build-loader.sh
$ tools/qemu-virt-runner.sh target/aarch64-unknown-none-softfloat/debug/k0-kernel.efi
```

QEMU의 기본 머신은 ACPI가 켜져 있고 디바이스 트리를 주지 않습니다. 로더는 ACPI 정적 테이블을 읽어 거기서 최소한의 디바이스 트리를 만들기 때문에 이 머신도 부팅합니다. 다음과 같이 입력하면 시험해 볼 수 있습니다.

```sh
$ K0_QEMU_MACHINE=virt,gic-version=3 tools/qemu-boot-test.sh target/aarch64-unknown-none-softfloat/debug/k0-kernel.efi
```

그러면 로더가 `k0-loader: device tree built from ACPI tables (MADT, GTDT and SPCR)`를 출력합니다. `K0_QEMU_MACHINE`을 지정하지 않으면 러너는 `.efi` 파일에 여전히 `acpi=off`를 사용합니다.

`tools/build-loader.sh`는 이미 빌드된 커널을 로더 안에 포함합니다. 인자가 없으면 앞의 디버그 4 KiB 커널을 사용합니다. 결과 파일의 경로를 출력하며, 이 경로는 커널 파일 이름 뒤에 `.efi`가 붙은 것입니다. 그 전에 커널 이미지에서 읽은 `build-loader: embedding a kernel with: k0: console drivers [...]`를 출력해서, 아무도 모르는 채 조용한 커널을 넣는 일이 없게 합니다. 다른 커널을 포함하려면 경로를 인자로 주면 됩니다. 예를 들어 "16 KiB 빌드"의 커널입니다.

로더는 부트 서비스를 끝내기 전까지 안에 든 커널이 어떻게 빌드됐든 자기 줄을 펌웨어 콘솔로 출력합니다. 그 뒤로 콘솔 없는 커널은 화면에 더는 아무것도 출력하지 않습니다.

러너는 EDK2 펌웨어(QEMU가 올릴 수 있는 UEFI 펌웨어)와 머신 `virt,gic-version=3,acpi=off`로 QEMU를 시작합니다. 펌웨어는 Homebrew의 QEMU에서 먼저 찾고, 없으면 `/usr/share/AAVMF/AAVMF_CODE.fd`를 사용합니다. QEMU를 끄려면 `Ctrl-A`를 누른 다음 `X`를 누르세요.

시험하려면 다음과 같이 `.efi` 파일을 부팅 테스트에 주면 됩니다.

```sh
$ tools/qemu-boot-test.sh target/aarch64-unknown-none-softfloat/debug/k0-kernel.efi
```

부팅 테스트의 메모리 판정(`K0_BOOT_MEMLOG`, 뒤의 "콘솔 없는 이미지 시험" 참고)은 적재 주소가 고정이 아니므로 UEFI 로더와 함께 사용할 수 없습니다. 부팅 테스트는 로더의 첫 줄부터 판정합니다. 그 앞에 펌웨어가 자기 메시지를 출력하고, 그 안에 `failed` 같은 낱말이 섞여 있기 때문입니다. 머신을 바꿔서 맞는 크기의 untyped 영역이 없는 메모리 배치가 되면 "자동 테스트"에 적은 대로 `K0_BOOT_REUSE=skip`을 지정하세요.

다음 표의 변수는 UEFI 경로에서만 사용합니다. 나머지 `K0_QEMU_*` 변수는 전과 같이 동작합니다.

| 변수 | 뜻 |
| --- | --- |
| `K0_QEMU_FIRMWARE` | UEFI 펌웨어 이미지 경로. 기본값은 앞에서 설명한 탐색 |
| `K0_QEMU_ESP` | 값이 있으면 로더를 `-kernel`로 넘기지 않고 FAT 드라이브에서 부팅함. 실제 컴퓨터가 이동식 디스크로 부팅하는 방식과 같음. 러너가 `<파일>.efi.esp` 폴더로 드라이브를 만들고 로더를 `EFI/BOOT/BOOTAA64.EFI`에 둠. AArch64에서 부팅 가능한 이동식 드라이브의 표준 경로임 |
| `K0_QEMU_EXTRA` | QEMU에 더 넘길 인자. 공백으로 나눔. 예를 들어 `-device virtio-rng-pci`는 펌웨어에 난수 장치를 줌 |
| `K0_LOADER_FEATURES` | `tools/build-loader.sh`에 넘기는 로더의 cargo feature. 하나뿐이며 `refuse-halt`입니다. "로더가 거부할 때"에서 설명 |

FAT 드라이브 경로는 다음과 같이 입력해 시험할 수 있습니다.

```sh
$ K0_QEMU_ESP=1 tools/qemu-boot-test.sh target/aarch64-unknown-none-softfloat/debug/k0-kernel.efi
```

### 로더가 출력하는 것

먼저 펌웨어 메시지가 나옵니다. 그다음 `k0-loader:`로 시작하는 로더의 줄이 나오고, 이어서 커널 자신의 줄이 나옵니다. 다음 표는 로더의 줄과 그 뜻입니다.

| 줄 | 뜻 |
| --- | --- |
| `k0-loader: start at el1, kernel image 664 KiB with 4K granule, sha-256 b4554f24` | 로더가 이 예외 레벨에서 돌고 있고, 안에 든 커널의 크기, 페이지 크기, SHA-256의 앞부분을 보여 줌 |
| `k0-loader: entropy none from the firmware` | 펌웨어에 난수 장치가 없음(있으면 `entropy from the firmware`가 나오고 로더가 그 난수를 커널에 넘김) |
| `k0-loader: platform con=pl011@0x9000000 gic=v3@0x8000000 ...` | 커널이 디바이스 트리에서 찾은 콘솔, 인터럽트 컨트롤러, 타이머 |
| `k0-loader: memory 8 regions, 478 of 478 MiB usable kept, 0 ranges dropped, 27 MiB of boot services memory left unused` | 커널에 알려 줄 RAM. 부트 서비스 메모리는 일부러 사용하지 않음 |
| `k0-loader: image at 0x5c410000, dtb at 0x5c1fc000` | 로더가 커널과 디바이스 트리를 둔 주소. 메모리에서 부트 로그를 읽어야 할 때 적어 두세요 |
| `k0-loader: exiting boot services` | 커널이 시작되기 전 마지막 줄. 이후 펌웨어는 손을 뗌 |

숫자는 머신과 빌드마다 다릅니다. `k0-loader: the kernel will have no console (...)` 줄은 커널이 지원하는 콘솔을 찾지 못했다는 경고입니다. `k0-loader: panic at <파일>:<줄>`은 로더의 버그입니다.

### 로더가 거부할 때

로더는 펌웨어에서 벗어나기 전에 확인할 수 있는 것을 전부 확인합니다. 하나라도 실패하면 `k0-loader: refused: <사유>`를 출력하고, 가져온 메모리를 지운 뒤 돌려주고, 펌웨어에 오류를 반환합니다. 그러면 펌웨어는 보통 다음 부팅 항목을 시도합니다. K0가 아니면 부팅하지 않아야 하는 기계라면 `K0_LOADER_FEATURES=refuse-halt tools/build-loader.sh`로 빌드하세요. 그러면 로더가 되돌아가지 않고 멈춥니다. 로더가 펌웨어를 떠나기 시작한 뒤에는 어떤 실패든 멈춥니다. 다음 표는 거부 사유와 그 뜻입니다.

| 사유 | 뜻 |
| --- | --- |
| `the firmware provides neither a device tree nor ACPI tables` | 구성 테이블에 디바이스 트리도 ACPI RSDP도 없음. EDK2를 사용하는 QEMU는 항상 둘 중 하나를 줍니다 |
| `ACPI tables: <reason>` | ACPI 테이블이 손상됐거나, 체크섬이나 길이가 틀렸거나, 읽을 수 있는 메모리 밖에 있거나, RAM이나 펌웨어 메모리에 있는 장치를 가리킴(design/kr/uefi_KR.md 참고) |
| `device tree from ACPI tables: <reason>` | ACPI에서 읽은 값이 최소 트리에 맞지 않음 |
| `this cpu has no 16K translation granule` | 16 KiB 페이지를 지원하지 않는 CPU에서 16 KiB 커널을 돌림. `K0_QEMU_CPU=max`를 사용하세요 |
| `embedded kernel image is corrupt (sha-256 mismatch)` | 파일 안의 커널이 빌드 뒤에 바뀜 |
| `the firmware device tree ...` 또는 `device tree for the kernel: ...` | 펌웨어의 디바이스 트리가 깨졌거나 커널이 받지 않는 내용이 있음([design/kr/uefi_KR.md](design/kr/uefi_KR.md) 참고) |

> [!IMPORTANT]
> UEFI에서 K0를 시작해도 되는 것은 이 로더뿐입니다. 커널은 펌웨어의 디바이스 트리도 그대로 받아들이지만, QEMU에서 그 트리에는 펌웨어가 아직 사용하는 메모리가 RAM으로 적혀 있습니다.

로더는 메모리 설명을 UEFI 메모리 맵에서 새로 만든 것으로 교체합니다. 로더의 설계, 한계, 무엇을 막고 무엇을 막지 못하는지는 [design/kr/uefi_KR.md](design/kr/uefi_KR.md)에, 보안 모델에서의 위치는 [SECURITY_KR.md](SECURITY_KR.md)에 있습니다.

로더에는 **자체 서명 검사가 없습니다**. 안에 든 커널의 SHA-256은 파일이 깨졌는지만 잡습니다. 누가 만든 파일인지 확인해야 한다면 펌웨어의 Secure Boot를 사용하세요. 키는 직접 등록해야 하며, 그러면 펌웨어가 커널을 포함한 `.efi` 파일 전체를 검사합니다.

시험한 범위는 다음과 같습니다.

- **CI**: `tools/boot-matrix.sh`의 UEFI 행(뒤의 "자동 테스트" 참고)을 EDK2를 사용하는 QEMU에서 돌립니다.
- **손으로 실행, 2026-11-12**: Apple M5 Pro에서 HVF로 `uefi-hvf-acpi`, `uefi-hvf-el1`, `uefi-hvf-el2`, `uefi-hvf-16k` 행을 돌렸고, 서명한 로더를 펌웨어 하나(QEMU 7.2의 Debian EDK2 2022.11)의 Secure Boot에서 시험했습니다. 서명 없는 로더, 변조한 로더, 다른 키로 서명한 로더는 펌웨어가 거부했습니다.
- **시험하지 못한 것**: 실제 ACPI 머신, 실제 보드, U-Boot 같은 다른 펌웨어, GICv4, CPU 항목으로 기술된 리디스트리뷰터, SBSA UART와 16550 콘솔, KVM, UEFI에서의 고정 빌드, 실제 하드웨어에서의 캐시 비우기입니다.

## 자동 테스트

자동 테스트에는 도구 세 가지가 있습니다. 다음 그림은 도구가 서로 어떻게 이어지는지 보여 줍니다.

<p align="center">
  <img src="assets/usage-test-flow_KR.svg" alt="테스트 도구의 관계. tools/host-test.sh는 내 컴퓨터에서 단위 테스트와 퍼징을 실행합니다. tools/qemu-boot-test.sh는 한 구성을 부팅하고 직렬 포트 또는 게스트 메모리의 부트 로그에서 판정합니다. tools/boot-matrix.sh는 지원하는 구성을 전부 부팅합니다.">
</p>

다음과 같이 차례로 실행할 수 있습니다.

```sh
$ tools/host-test.sh                                      # 내 컴퓨터에서 단위 테스트와 디바이스 트리 퍼징
$ cargo build -p k0-kernel --features console --offline   # 콘솔이 있는 커널 빌드
$ tools/qemu-boot-test.sh                                 # QEMU에서 부팅하고 자가 테스트를 전부 확인
$ tools/boot-matrix.sh                                    # 지원하는 구성을 전부 부팅(16 KiB 이미지, 고정 이미지, UEFI 로더 이미지도 빌드함)
```

- `tools/host-test.sh`는 호스트 테스트 628개를 실행합니다(그 밖의 호스트에서는 540개). 커널의 부분 하나하나를 내 컴퓨터에서 일반 프로그램처럼 돌리는 작은 테스트(단위 테스트)입니다. **퍼징**도 합니다. 디바이스 트리 파서와 UEFI 로더의 계획 코드에 무작위로 망가뜨린 입력을 넣어 충돌을 찾는 방법입니다. 628개는 `k0-abi` 16개, `k0-cap` 71개(그 가운데 17개는 untyped 메모리 분할에 관한 것), `k0-boot` 85개, `k0-efi` 33개, `k0-conin` 19개, `k0-slice` 9개(틱이 실행 중인 태스크를 끊을지 정하는 규칙을 스케줄러 모델로 검사), `k0-part` 36개(시간 분할 표가 있을 때의 스케줄러 판정과 틱 시각의 산술을 검사하고, Lean 모델의 기록된 결과와도 비교), `k0-sup` 20개(루트 태스크가 터미널과 볼트를 다시 시작하는 규칙을 커널을 대신하는 모형으로 검사), `k0-plan` 12개(구성 파일의 표로 터미널과 볼트를 만드는 코드를 역시 커널을 대신하는 모형으로 검사), `k0-plan-gen` 159개(빌드할 때 서비스의 구성 파일을 검사하는 도구), `k0-vault` 35개(Ed25519를 포함하면 22개, 없으면 13개), `k0-term` 45개(`vault` feature를 포함하면 24개, 없으면 21개), `k0-mm` 44개씩 두 페이지 크기분입니다. 메모리 관리 테스트는 ARM 명령을 사용하므로 ARM 컴퓨터(Apple Silicon Mac이나 Linux arm64)에서만 돌고, 그 밖의 호스트의 개수는 그 88개를 뺀 것입니다.
- `tools/qemu-boot-test.sh`는 커널을 부팅하고, 로그를 정해진 순서대로 한 줄씩 확인합니다. 에러 줄이 하나라도 나오면 실패하고, 일부러 일으킨 폴트 줄의 개수를 정확히 맞춘 뒤 QEMU를 끕니다. 루트 태스크의 타임아웃 테스트는 실제 타이머 틱을 기다리므로, 부팅 한 번이 그 테스트가 생기기 전보다 약 4초 더 걸립니다. 시간 조각 테스트는 두 번 실행해 합계 약 4초가 걸리며, 이를 대신한 이전 선점 테스트는 약 1초가 걸렸습니다. 시간 분할 테스트는 9틱짜리 표를 한 바퀴 돌리므로 약 15초를 더하고, 그래서 부팅 테스트 한 번은 이제 약 25초가 걸립니다. 판정 직전에는 `boot-test: partition window retries: N`도 출력합니다. 호스트가 QEMU를 멈춰 세워서 창 테스트를 다시 실행해야 했던 횟수입니다. 스크립트는 이 수로 판정하지 않습니다. `root: teardown tests pass`와 `root: timeout tests pass` 사이의 틱 줄도 세어 4개 이상을 요구하는데, 이것이 타임아웃이 일찍 끝나지 않는지 확인하는 방법입니다. 성공하면 `boot-test: pass`를 출력하고 전체 로그를 `target/qemu-boot-test.log`에 남깁니다. 머신은 앞의 `K0_QEMU_*` 변수에서 가져옵니다. 맞는 크기의 untyped 영역이 없는 메모리 배치에서는 루트 태스크가 재사용 시험을 건너뛰므로, 그때는 `K0_BOOT_REUSE=skip`을 받습니다. 커널 줄을 **직렬 포트**에서 읽으므로 콘솔 드라이버가 있는 이미지가 필요합니다. 콘솔 없는 이미지는 뒤의 "콘솔 없는 이미지 시험"을 보세요. 직렬 로그에 커널 줄이 하나도 없으면 콘솔 feature 없이 빌드한 커널이 아닌지 알려 주는 힌트를 출력합니다.
- `tools/boot-matrix.sh`는 K0가 지원한다고 말하는 **구성마다** 커널을 부팅해서 결과를 확인합니다. GICv3와 GICv2의 QEMU virt를 EL1과 EL2에서 부팅하고, CPU 모델 세 가지, 코어 4개, 16 KiB 이미지, 다른 적재 주소, `xlnx-versal-virt`, 고정 이미지, 서명 오라클이 있는 이미지도 부팅합니다. 이미지가 물리 타이머를 건드리지 않는지는 정적으로 검사합니다. 행렬은 HVF가 있는 Mac에서 82행, CI에서 71행입니다. 행 이름을 인자로 주면 그 행만 돌립니다. CI가 이것을 실행합니다. 부팅 행의 창 테스트가 재시도를 했으면 행렬은 그 행을 한 번 더 돌리고, 두 번째 실행도 재시도를 했으면 그 행을 실패로 처리합니다(`matrix: <row> FAIL (the window test needed its retry in two runs)`).

콘솔 행은 콘솔 feature를 확인합니다. 다음 표는 콘솔 행과 확인하는 내용입니다.

| 행 | 확인하는 것 |
| --- | --- |
| `console-symbols` | 정적 검사. 디버그 이미지에 `llvm-nm`을 돌렸을 때 드라이버 심볼이 feature가 말하는 그대로 나오고, 각 이미지 파일에 자기 `k0: console drivers` 줄이 정확히 하나만 들어 있는지 봄 |
| `quiet`, `quiet-16k` | 콘솔 없는 이미지를 메모리에서 판정하고, 직렬 로그가 비어 있고, 콘솔 페이지가 매핑되지 않았는지 확인 |
| `console-pl011-only`, `console-16550-only` | 드라이버가 하나뿐인 이미지. QEMU virt에는 PL011이 있으므로 `console-16550-only` 이미지에는 그 드라이버가 없어 조용함 |
| `pl011-identity` | 콘솔 노드가 RTC를 가리키도록 디바이스 트리를 고치면, 커널이 `k0: console is not a pl011, ignored`를 출력하고 아무것도 쓰지 않으며 그 페이지를 매핑한 채로 두지 않아야 함 |
| `serial-check` | 판정 자체를 시험. 콘솔 이미지를 조용한 이미지로 판정하면 직렬 출력 때문에 실패해야 함 |

오라클 행은 서명 오라클을 확인합니다. 다음 표에서 부팅 행은 모두 `root: oracle tests pass`를 요구하고, 폴트 줄 8개를 기대합니다.

| 행 | 확인하는 것 |
| --- | --- |
| `vault` | 기본 CPU에서 `vault-ed25519`를 포함한 이미지. `k0: dtb seeds wiped 40B`도 요구함 |
| `vault-max` | 같은 이미지를 `max` CPU에서 부팅해, RNDR이 부트 시드에 들어가는지 확인(`... and rndr`) |
| `vault-el2` | 같은 이미지를 EL2에서 시작 |
| `vault-16k` | `vault-ed25519`를 포함한 16 KiB 이미지 |
| `vault-no-alg` | `vault`만 포함한 이미지. 모든 서명 요청에 "unsupported"로 답함 |
| `vault-symbols` | 정적 검사. 기본 이미지에는 볼트 코드와 암호 코드가 없고, 볼트 이미지에는 그 코드의 쓰기 가능한 정적 변수가 없음 |

`uefi-*` 행은 EDK2 위에서 UEFI 로더를 거쳐 커널을 부팅합니다. GICv3와 GICv2를 EL1과 EL2에서, `max` CPU, 코어 4개, 16 KiB 이미지, 펌웨어의 난수 장치, FAT 드라이브 경로를 부팅합니다. ACPI를 켠 QEMU 기본 머신을 디바이스 트리 없이 부팅하는 `uefi-acpi-*` 행(`uefi-acpi-gic3-el1`, `uefi-acpi-gic3-el2`, `uefi-acpi-gic2-el1`, `uefi-acpi-smp4`, `uefi-acpi-16k`, `uefi-acpi-rng`)도 있습니다. 정적 검사(`tools/pe-check.py`)는 로더 파일의 형식과, QEMU로는 시험할 수 없는 캐시와 MMU 명령의 순서를 확인합니다.

거부해야 하는 구성에서는 커널의 사유를 메모리에 남은 부트 로그에서 읽고, 로더의 사유는 직렬 로그에서 읽습니다. 이런 구성으로 `cortex-a72`에서의 16 KiB 커널과 한 바이트를 바꾼 커널이 있습니다.

Apple Silicon Mac에서는 `K0_MATRIX_HVF=1 tools/boot-matrix.sh`로 QEMU의 HVF 가속기를 통해 실제 CPU 코어에서 커널을 (UEFI 로더를 거치는 경우도 포함해) 돌리는 행을 더할 수 있습니다. 콘솔 없는 이미지용으로는 `hvf-quiet`이, 오라클이 있는 이미지용으로는 `hvf-vault`가, 터미널 이미지용으로는 `hvf-term`이 있습니다.

입력 및 터미널 행은 수신 경로와 터미널을 확인합니다. 다음 표에서 `input-only`, `input-gicv2`, `input-16550`, `input-bad-irq` 행은 `console-input`을 포함하고 터미널은 없는 이미지를 부팅합니다.

| 행 | 확인하는 것 |
| --- | --- |
| `input-only` | `console-input`을 포함하고 터미널이 없는 이미지 |
| `input-gicv2` | GICv2에서 같은 이미지 |
| `input-16550` | 16550 드라이버만 있는 이미지. 입력이 꺼지고(`console not attached`) 로그에 그렇게 남음 |
| `input-bad-irq` | 디바이스 트리의 인터럽트 번호가 범위를 벗어나도 입력 경로만 잃는지(`interrupt number out of range`) |
| `input-symbols` | 정적 검사. `console-input` 없는 이미지에 수신 코드도 `CONSOLE_READ`도 새 로그 줄도 없음 |
| `term`, `term-max`, `term-el2`, `term-gicv2`, `term-16k` | 터미널 이미지를 `tools/term-test.py`로 실행. 기본 CPU, `max` CPU, EL2, GICv2, 16 KiB 이미지 |
| `term-no-vault` | 볼트가 없는 터미널. `help`가 `help`만 나열함 |
| `term-no-alg` | `vault`는 있고 알고리즘은 없는 터미널 |
| `term-uefi`, `term-uefi-acpi` | UEFI 로더를 거치는 터미널 이미지(디바이스 트리 경로와 ACPI 경로) |
| `hvf-term` | HVF에서의 터미널 이미지(Mac 전용) |

`tools/term-test.py <이미지>`는 QEMU의 직렬 포트를 파이프에 연결해 이미지를 부팅하고 정해진 세션을 실행합니다. 모든 명령과 오류, 지우기와 취소, CR LF, ESC 시퀀스, 너무 긴 줄, 키 생성, 공개 키 형식, zeroize, 줄 끝 없는 200 kB, 연속 2000줄, 직렬 브레이크, 그리고 QEMU 8.0 이상에서는 브레이크 2000번의 폭주를 다룹니다. `tools/qemu-boot-test.sh`는 이미지가 보여야 할 것을 알려 주는 `K0_BOOT_INPUT=on|off`와 `K0_BOOT_SERVICE=vault|plain|none`, 그리고 판정만 하는 모드 `K0_BOOT_JUDGE`도 이해합니다. 터미널 이미지는 터미널 없는 같은 이미지보다 `k0: task fault` 줄이 두 개 더 나오므로(볼트 없이 8개, 볼트와 함께 10개) `K0_BOOT_FAULTS`를 사용하세요. `K0_BOOT_SERVICE=vault`나 `plain`이면 부팅 테스트는 `root: service started` 앞에 `root: terminal restart test pass`도 기대하고, `vault`이면 시드에 관한 줄 앞에 `root: vault restart test pass`도 기대합니다. `tools/term-test.py`는 프롬프트 뒤의 출력에 `root: `가 나타나면 세션을 실패로 처리합니다. 루트 태스크는 터미널이나 볼트가 끝났을 때만 거기에 출력하기 때문입니다.

### 콘솔 없는 이미지 시험

콘솔 없는 이미지는 직렬 포트에 아무것도 출력하지 않으므로, 부팅 테스트는 QEMU 모니터를 통해 게스트 메모리의 부트 로그에서 커널 줄을 읽습니다. `tools/qemu-boot-test.sh`의 다음 설정 세 가지가 이 일을 합니다.

| 설정 | 뜻 |
| --- | --- |
| `K0_BOOT_MEMLOG=<주소>` | 이미지를 올린 물리 주소로, QEMU virt에서는 `0x40080000`. 커널 줄을 직렬 포트 대신 게스트 메모리의 부트 로그에서 읽음. UEFI 로더와는 사용할 수 없음 |
| `K0_BOOT_SERIAL=empty` | `K0_BOOT_MEMLOG`가 필요함. 직렬 포트로 한 바이트도 나오지 않았다는 것까지 요구함 |
| `K0_BOOT_CONSOLE_PAGE=mapped` 또는 `unmapped` | `k0: platform` 줄의 콘솔 주소를 `k0: device pages`의 목록과 비교함. 이 줄은 커널이 사용자 공간에 들어가기 직전에 출력되며 커널이 매핑해 둔 장치 페이지를 전부 나열함. 그 뒤로 커널은 장치를 더 매핑하지 않음 |

다음과 같이 입력할 수 있습니다.

```sh
$ cargo build -p k0-kernel --offline --target-dir target/quiet
$ K0_BOOT_MEMLOG=0x40080000 K0_BOOT_SERIAL=empty K0_BOOT_CONSOLE_PAGE=unmapped \
  tools/qemu-boot-test.sh target/quiet/aarch64-unknown-none-softfloat/debug/k0-kernel
```

이 시험이 보여 주는 것과 보여 주지 못하는 것은 다음과 같습니다.

- 빈 직렬 로그는 QEMU virt의 직렬 포트(PL011)로 한 바이트도 나가지 않았다는 것만 보여 줍니다. 레지스터를 읽었는지는 말해 주지 않습니다. 그것은 심볼 검사와, 커널 자신의 보고인 장치 페이지 목록이 다룹니다.
- 심볼 검사는 디버그 이미지에서 돌립니다. 콘솔 없는 feature 조합의 릴리즈(LTO) 이미지는 행렬이 빌드하지도 부팅하지도 않으며, 콘솔 없는 이미지를 UEFI로 부팅한 적도 없습니다.
- 콘솔 없는 이미지는 출력 경로를 줄일 뿐, 커널이 메모리에 가진 것을 줄이지 않습니다. 부트 로그는 평범한 커널 메모리라서, RAM을 읽거나 디버거를 붙일 수 있는 사람에게는 보입니다.
- `k0: console drivers` 줄은 나중에 첫 프로그램의 출력으로 흉내 낼 수 있습니다. Console 케이퍼빌리티를 가진 동안 커널 줄처럼 보이는 줄을 출력할 수 있기 때문입니다. 빌드를 식별하는 것은 이 줄의 첫 등장이나 이미지 파일뿐입니다.

> [!NOTE]
> 16550 드라이버는 어떤 테스트로도 실행된 적이 없습니다. QEMU virt에 그런 UART가 없기 때문이며, 코드는 리뷰로만 확인했습니다. SBSA UART는 신원 확인 없이 PL011 드라이버를 사용합니다. PL011 자체의 신원 확인은 디바이스 트리 노드가 `arm,pl011`이라고 하고 4 KiB 프레임 전체를 선언할 때만 돌아갑니다. 실제 하드웨어에서는 아무것도 돌려 보지 않았습니다.

QEMU의 기본 CPU 모델에는 PAC, PAN, RNDR이 없습니다. 이것까지 시험하려면 `max` 모델로 부팅하고 해당 로그 줄을 요구하세요. 다음과 같이 입력할 수 있습니다.

```sh
$ K0_QEMU_CPU=max K0_BOOT_REQUIRE='rndr=on|k0: pac=on bti=present pan=on' \
  tools/qemu-boot-test.sh target/aarch64-unknown-none-softfloat/debug/k0-kernel
```

GitHub도 풀 리퀘스트와 `main` 푸시가 있을 때마다 이 테스트를 자동으로 돌립니다(CI). x86-64와 ARM64 Linux에서, 네트워크를 끈 밀폐된 빌드 환경(컨테이너) 안에서 돌리고, 매주 더 긴 퍼징도 돌립니다. 디바이스 트리 파서를 직접 퍼징하거나 CI와 똑같이 돌리는 방법은 [CONTRIBUTING_KR.md](CONTRIBUTING_KR.md)에 있습니다.

### Lean 증명 확인

`proofs/lean`에는 시간 분할 스케줄러의 모델에 대한 Lean 4 증명이 들어 있습니다. 앞의 세 도구에 포함되지 않으며 CI도 실행하지 않습니다. CI가 실행하는 것은 Rust 코드를 모델의 기록된 결과와 비교하는 호스트 테스트입니다(`k0-part`에 있으며 `tools/host-test.sh`의 일부).

> [!IMPORTANT]
> 이것은 모델에 대한 증명이지 Rust 코드에 대한 증명이 아닙니다. 각 정리가 무엇을 진술하고 모델이 무엇을 빼놓았는지는 [proofs/lean/README.md](proofs/lean/README.md)(영문)에 있습니다.

확인하려면 Lean 툴체인 관리자 `elan`이 필요합니다. `elan`은 처음 실행할 때 고정된 툴체인(`leanprover/lean4:v4.35.0`)을 내려받으므로 네트워크가 한 번 필요합니다. 다음과 같이 입력할 수 있습니다.

```sh
$ cd proofs/lean
$ lake build
$ lake env leanchecker K0Part K0Share K0ShareWide K0Bridge K0Close
$ lake exe vectors --check ../../crates/k0-part/src/model_vectors.txt
```

`lake build`는 에러, 경고, `sorry` 없이 끝나야 합니다. `leanchecker`는 아무것도 출력하지 않아야 합니다. 마지막 명령은 `scripts: 1600, differing from the model: 0`으로 끝나야 합니다.

## 문제가 생기면

다음 표는 증상별 해결 방법입니다.

| 증상 | 해결 |
| --- | --- |
| `qemu-system-aarch64`를 찾을 수 없음 | "준비물"에 적힌 대로 QEMU를 설치하세요 |
| `boot-test: kernel ELF not found` | 먼저 `cargo build -p k0-kernel --features console --offline`로 빌드하세요 |
| feature 없이 `cargo run -p k0-kernel`을 하면 터미널이 빈 채로 있음 | 이미지에 콘솔 드라이버가 없어서 아무것도 출력하지 않습니다. `--features console`로 빌드하거나 `cargo virt`를 사용하세요 |
| `runner: this kernel has no console driver and prints nothing here (build with --features console to see output)` | 이미지를 콘솔 feature 없이 빌드했거나, 러너가 이미지에서 `k0: console drivers [none]` 줄을 찾았습니다. 출력을 보려면 `--features console`로 빌드하거나 메모리에서 부트 로그를 읽으세요 |
| `boot-test: the serial log has no kernel line` | 같은 원인입니다. 콘솔 feature 없이 빌드한 커널은 직렬 포트에 아무것도 쓰지 않습니다. `--features console`로 빌드하거나 `K0_BOOT_MEMLOG=<적재 주소>`로 게스트 메모리의 로그를 판정하세요 |
| `root: partition window retry`가 나오거나 `matrix: <row> ran the window test twice, running the row again`이 나옴 | 시간 분할 테스트 도중에 호스트가 QEMU를 1초 넘게 멈춰 세워서 틱 하나를 건너뛰었고, 테스트가 한 번 더 실행됐습니다. 재시도 한 번은 실패가 아닙니다. 두 번의 실행에서 연달아 일어나면 결함으로 보세요. 긴 실행 동안에는 컴퓨터가 잠들지 않게 하세요 |
| `root: FAIL partition: window order wrong twice` | 시간 분할 창 테스트가 두 번의 실행 모두에서 사건의 순서가 틀린 것을 봤습니다. 그 앞의 `root: partition window log <letters>` 줄이 테스트가 본 것을 보여 주고, 테스트는 [design/kr/scheduling_KR.md](design/kr/scheduling_KR.md#부팅-때의-시간-분할-테스트)에서 설명합니다 |
| `boot-test`가 `k0: all tasks`로 시작하는 줄에서 실패함 | 모든 태스크가 기다리는 중인데 시간 제한이 있는 대기가 없어서 태스크를 깨울 수 있는 것이 없습니다. 기본 자가 테스트에서는 일어나지 않습니다. 루트 태스크를 바꿨다면 대기마다 타임아웃을 지정하세요 |
| 부트 로그에 `k0: memory <base> + <size> not handed out (<reason>)`가 나옴 | 커널이 자기 예비 공간을 담기에 너무 작거나, 그 몫을 매핑하지 못하거나, 온전한 페이지가 하나도 없는 메모리 범위를 찾았습니다. 그 범위를 제외하고 부팅을 계속했으며, 해당 범위는 untyped 메모리로 쓸 수 없습니다. QEMU에 준 메모리 크기와 적재 주소를 확인하세요 |
| `root: oracle made no key (boot seed has no entropy)`가 나오거나 `root: oracle tests pass`가 없음 | 부트 시드에 `rng-seed` 바이트가 32개보다 적고 RNDR도 없었음. QEMU virt처럼 디바이스 트리에 `rng-seed`가 있는 머신이나 RNDR이 있는 CPU(`K0_QEMU_CPU=max`)를 사용하세요 |
| `vault` feature를 포함한 이미지에서 `boot-test`가 `k0: task fault` 줄 수 때문에 실패 | 그 이미지는 8개를 출력함. `K0_BOOT_FAULTS=8`로 테스트를 실행하세요 |
| 느린 컴퓨터에서 부팅 테스트가 시간 초과 | 시간을 늘리세요. 예: `K0_BOOT_TIMEOUT=300 tools/qemu-boot-test.sh` |
| 16 KiB 이미지가 `cortex-a72`에서 부팅되지 않음 | 정상입니다. 그 CPU는 16 KiB 페이지를 지원하지 않습니다. `K0_QEMU_CPU=max`를 사용하세요 |
| 부팅이 일찍 멈추고 아무것도 출력되지 않음 | 지원하는 콘솔이 없거나, 이미지에 그 콘솔의 드라이버가 없을 수 있습니다(드라이버가 하나뿐인 이미지는 다른 종류의 콘솔에서 조용합니다). `tools/boot-log.py`로 메모리에서 부트 로그를 읽으세요 |
| `runner: no UEFI firmware found, set K0_QEMU_FIRMWARE` | "준비물"에 적힌 대로 펌웨어를 설치하거나, `K0_QEMU_FIRMWARE`에 EDK2 `aarch64` 코드 이미지 경로를 지정하세요 |
| `build-loader: kernel ELF not found` | 먼저 `cargo build -p k0-kernel --features console --offline`로 커널을 빌드하세요 |
| `build-loader: embedding a kernel with: k0: console drivers [none]` | 로더가 콘솔 없는 커널을 품게 됩니다. 로더는 자기 줄을 계속 출력하고, 그 뒤로 커널은 아무것도 출력하지 않습니다. 출력이 필요하면 `--features console`로 커널을 빌드하고 `tools/build-loader.sh`를 다시 실행하세요 |
| 화면에 펌웨어 메시지나 펌웨어 메뉴만 나옴 | 펌웨어가 로더를 시작하지 못했거나, 로더가 거부해서 펌웨어가 다음으로 넘어간 것입니다. `k0-loader:` 줄이 있는지 보세요. 없다면 `.efi` 파일이 있는지, `K0_QEMU_ESP`를 사용했다면 드라이브가 보이는지 확인하세요 |
| 터미널에 `k0> ` 프롬프트가 나오지 않음 | 이미지를 `terminal`(과 `console-input`) 없이 빌드했거나, 로그에 `k0: console input off (...)` 또는 `root: no console input, terminal not started`가 있습니다. `--features console,terminal,vault-ed25519`로 빌드하고 부트 로그에서 이유를 읽으세요 |
| 입력해도 반응이 없거나 `Ctrl-A`가 전달되지 않음 | `cargo run`에서는 QEMU가 `Ctrl-A`를 자기 몫으로 씁니다. 16550 콘솔에는 입력이 전혀 없습니다 |
| `root: terminal ended, restart ...`가 나오고 나중에 배너가 다시 나옴 | 터미널 태스크가 끝나서 루트 태스크가 새 터미널을 시작했습니다. 입력하던 것은 사라졌습니다. 그 앞에 `k0: task fault` 줄이 있는지 보면 터미널이 폴트로 끝났는지 알 수 있습니다. "터미널이나 볼트가 끝날 때"를 참고하세요 |
| `root: vault ended and erased, ...`나 `root: vault started again without a key`가 나오거나, 키를 지운 적이 없는데 `vault status`가 `state=zeroized`를 보여 줌 | 볼트 태스크가 끝났습니다. 그 메모리는 지워졌고, 그 자리에 시작한 볼트에는 키가 없습니다. 키를 다시 얻으려면 재부팅하세요 |
| 줄이 `not started again`으로 끝나거나 `root: supervision over`가 나옴 | 서비스가 재시작 3번을 다 썼거나, 콘솔 입력 경로가 없는 머신에서 터미널이 끝났습니다. 그 서비스는 재부팅할 때까지 내려가 있습니다 |
| `root: vault erased before exit` 또는 `root: vault not erased`가 나옴 | 서비스를 실행하는 동안 루트 태스크의 점검이 실패했습니다. 그 앞의 `root: FAIL ...` 줄에 단계 이름이 있습니다. 루트 태스크는 종료했고 더 이상 서비스를 지켜보지 않습니다 |
| `term-test: FAIL kernel line during the session`에 `root: ` 줄이 보임 | 스크립트 세션 중에 터미널이나 볼트가 끝나서 루트 태스크가 그것을 알렸습니다. 정상 세션에서는 일어나지 않아야 합니다. 스크립트가 알려 주는 로그 파일을 읽으세요 |
| 터미널 이미지에서 `boot-test`가 `k0: task fault` 줄 수 때문에 실패 | 그 이미지는 터미널 없는 이미지보다 2개 더 출력합니다(8개 또는 10개). `K0_BOOT_FAULTS`를 사용하세요 |
| 이전에 만든 `K0_PIN`이 더 이상 맞지 않음 | 플랫폼 줄에 이제 콘솔 인터럽트(`irq33`)가 들어 있습니다. 핀을 다시 만드세요 |
