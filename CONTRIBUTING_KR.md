# K0 기여 안내

<div align="center">

[English](CONTRIBUTING.md) | 한국어

</div>

K0에 관심을 가져 주셔서 감사합니다. K0는 정식 릴리즈 전 단계의 연구용 마이크로커널입니다. 무엇이든 수정하기 전에 [SECURITY_KR.md](SECURITY_KR.md)의 격리 모델을 먼저 읽어 주세요. 커널이 지금 무엇을 보장하고 무엇을 보장하지 않는지가 정리되어 있습니다.

이 문서는 영문판 [CONTRIBUTING.md](CONTRIBUTING.md)의 번역입니다. 두 문서가 다르면 영문판이 우선합니다.

## 시작하기 전에

- **보안 문제**는 공개 이슈나 풀 리퀘스트로 올리지 마세요. [SECURITY_KR.md](SECURITY_KR.md)의 절차를 따라 주세요.
- **작은 수정**(오타, 테스트 누락, 명백한 버그)은 바로 풀 리퀘스트를 열어도 됩니다. 문서나 코드 주석의 오타 수정은 다음 절에서 설명하듯이 CLA 서명이 필요 없습니다.
- **그보다 큰 변경**은 이슈로 먼저 설계를 합의한 뒤에 코드를 작성해 주세요. 새 시스템 콜, 새 커널 오브젝트, 케이퍼빌리티 모델 변경, `unsafe` 코드나 어셈블리를 건드리는 모든 변경이 여기에 해당합니다.
- 바꾸려는 서브시스템의 **설계 문서**를 [design/](design/kr/README.md)에서 먼저 읽어 주세요. 각 문서 끝의 알려진 공백 절이 시작하기 좋은 지점입니다.

## 라이선스와 기여자 계약

K0는 [PolyForm Noncommercial License 1.0.0](LICENSE)을 따릅니다. 퀀트스페이스는 K0를 별도의 상업 라이선스로 제공할 수도 있습니다.

다음에서 설명하는 사소한 변경이 아니라면, 첫 풀 리퀘스트가 병합되기 전에 [기여자 라이선스 계약(CLA)](CLA.md)에 서명해야 합니다.

> [!IMPORTANT]
> 서명이 필요한 첫 풀 리퀘스트에 다음 문장을 그대로 댓글로 달면 서명이 됩니다.

```
I have read the K0 CLA version 1.0 (CLA.md) and I agree to its terms for this and all my future contributions to K0.
```

문서나 코드 주석의 맞춤법, 문법, 문장 부호, 깨진 링크, 잘못된 경로나 버전 번호만 고치는 풀 리퀘스트는 **서명이 필요 없습니다**. 정확한 범위는 [CLA 12조](CLA.md#12-changes-that-do-not-need-a-signature)에 있습니다. 코드 자체나 로그 메시지를 바꾸는 변경은 아무리 작아도 서명이 필요합니다.

모든 풀 리퀘스트는 봇이 확인하고, 결과를 `CLA signatures` 상태 검사로 보여 줍니다. 봇은 아직 서명해야 하는 사람, 즉 풀 리퀘스트 작성자와 모든 커밋 작성자를 알려 줍니다. 그래서 **모든 커밋은 GitHub 계정에 연결된 이메일 주소로 작성**해야 합니다.

서명 문장을 댓글로 달면 봇이 CLA 11조에 적힌 대로 서명 기록(댓글 링크, 계정, 계약 버전, 날짜)을 `cla-signatures` 브랜치에 남깁니다. 다른 풀 리퀘스트에서 이미 서명했다면 `recheck`라고 댓글을 달아 주세요.

사소한 변경만 담은 풀 리퀘스트는 메인테이너가 서명 대신 `cla: trivial` 라벨을 붙입니다. 새 커밋이 올라오면 라벨은 자동으로 떨어지고 메인테이너가 다시 확인합니다.

계약서는 현재 법률 검토를 기다리는 초안입니다. 내용이 바뀌면 새 버전에 다시 서명해 달라는 요청을 받게 됩니다. 법적 효력은 영문 원문에만 있고, 준거법은 대한민국 법입니다.

## 환경 준비

K0는 **완전히 오프라인으로 빌드**됩니다. 서드파티 크레이트는 전부 `vendor/`에 들어 있고, `.cargo/config.toml`이 그 밖의 다운로드를 막습니다.

필요한 것은 다음과 같습니다.

- **rustup**: Rust 설치 도구입니다. `rust-toolchain.toml`에 고정된 툴체인(Rust 1.89.0, `rust-src`, `llvm-tools`, `aarch64-unknown-none-softfloat`와 `aarch64-unknown-uefi` 타겟)은 처음 실행할 때 자동으로 설치됩니다.
- **QEMU**: 펌웨어 ROM을 포함한 `qemu-system-aarch64`입니다. Debian과 Ubuntu에서는 `qemu-system-arm`과 `ipxe-qemu` 패키지, macOS에서는 `brew install qemu`입니다. UEFI 로더로 부팅하려면 QEMU용 UEFI 펌웨어도 필요합니다. Homebrew의 `qemu`에 들어 있고, Debian과 Ubuntu에서는 `qemu-efi-aarch64` 패키지입니다.
- **호스트 C 컴파일러와 링커**: 빌드 스크립트에 필요합니다. `gcc` 또는 Xcode command line tools를 사용합니다.

[ci/Dockerfile](ci/Dockerfile)이 이 환경 전체를 검증된 형태로 담고 있습니다.

## 빌드

다음과 같이 입력할 수 있습니다.

```sh
$ cargo virt   # 콘솔이 있는 범용 이미지를 빌드해 QEMU virt에서 부팅
$ cargo build -p k0-kernel --features console --offline   # 콘솔이 있는 범용 4 KiB 이미지만 빌드
$ cargo build -p k0-kernel --offline --no-default-features --features granule-16k,console --target-dir target/g16   # 콘솔이 있는 16 KiB 이미지
$ cargo build -p k0-kernel --offline --target-dir target/quiet   # 콘솔 없는 이미지
$ cargo build -p k0-kernel --features console,vault-ed25519 --offline --target-dir target/vault   # 서명 오라클이 있는 이미지
$ tools/build-loader.sh   # 빌드한 커널을 UEFI 로더에 포함하고 .efi 경로를 출력
```

`tools/build-loader.sh`를 실행하기 전에 커널을 먼저 빌드해 두어야 합니다. 실행하는 방법은 [USAGE_KR.md](USAGE_KR.md#uefi로-부팅)의 "UEFI로 부팅"에, 로더의 동작 방식은 [design/kr/uefi_KR.md](design/kr/uefi_KR.md)에 있습니다.

K0에서 입력 및 출력은 선택 사항입니다. 커널 크레이트의 Cargo features로 선택할 수 있습니다.

> [!NOTE]
> 콘솔 입력과 운영자 터미널도 feature(`console-input`, `terminal`)이며 기본으로는 꺼져 있습니다.

콘솔 출력은 콘솔 feature(`console-pl011`, `console-16550`, `console`)를 포함해 빌드한 이미지에만 있습니다. 입력은 `console-input` 또는 `terminal`을 포함해 빌드한 이미지에만 있습니다. `cargo virt`는 `cargo run -p k0-kernel --features console`의 별칭입니다. feature의 설명은 [USAGE_KR.md](USAGE_KR.md#콘솔-feature)에 있습니다.

커널은 종료하지 않습니다. 루트 태스크가 자가 테스트를 마치면 계속 양보하고, 콘솔이 있는 커널은 1초마다 `k0: tick N`을 출력합니다. QEMU는 `Ctrl-A X`로 끕니다.

## 테스트

풀 리퀘스트를 열기 전에 **세 가지를 모두 실행**해 주세요. 부팅 경로, 드라이버, 디바이스 트리 코드, UEFI 로더를 바꿨다면 `tools/boot-matrix.sh`도 실행해 주세요. CI가 이것을 실행하며, 행의 내용은 [USAGE_KR.md](USAGE_KR.md)에 있습니다.

다음 그림은 변경이 풀 리퀘스트를 거쳐 리뷰까지 가는 경로를 보여 줍니다.

<p align="center">
  <img src="assets/contribution-flow_KR.svg" alt="변경의 경로: 빌드, 호스트 테스트, QEMU 부팅 테스트, 부팅 매트릭스를 거쳐 풀 리퀘스트를 열고, CI와 CLA 검사를 통과한 뒤 메인테이너가 리뷰합니다">
</p>

세 가지는 다음과 같이 실행할 수 있습니다.

```sh
$ tools/host-test.sh   # 호스트 단위 테스트와 DTB 퍼징
$ cargo build -p k0-kernel --features console --offline
$ tools/qemu-boot-test.sh   # QEMU 부팅과 자가 테스트 확인
```

`tools/host-test.sh`는 `k0-abi`, `k0-cap`, `k0-boot`, `k0-efi`, `k0-conin`, `k0-slice`, `k0-part`, `k0-sup`, `k0-plan`, `k0-plan-gen`, `k0-vault`, `k0-term`의 테스트를 어느 호스트에서나 실행합니다(AArch64 호스트에서 628개, 그 밖에서 540개). `k0-cap`은 71개이고 그 가운데 17개가 `UNTYPED_SPLIT`에 관한 것입니다. `k0-sup`은 20개이며, 터미널과 볼트를 감독하는 정책을 모형 호스트 위에서 실행합니다. 그 가운데 셋은 로그 줄을 저장소의 나머지와 묶어 둡니다. 하나는 문서가 인용하는 문구를 고정하고, 하나는 어느 줄에도 `tools/qemu-boot-test.sh`가 실패로 읽는 낱말이 없는지 확인하고, 하나는 그 낱말 목록을 스크립트에서 직접 읽습니다. 그러니 스크립트의 `fail_re`나 감독자 줄의 문구를 바꾸면 테스트와 문서도 함께 바꾸세요. `k0-plan-gen`은 159개, `k0-plan`은 12개입니다. 서비스의 구성 파일(`userspace/root-task/src/system.toml`)을 읽는 생성기와, 생성기가 낸 결과를 가지고 루트 태스크가 실행하는 해석기를 검사합니다([design/kr/system-config_KR.md](design/kr/system-config_KR.md) 참고). 이 테스트는 여러 파일을 서로 묶어 둡니다. 구성 파일은 fixture인 `userspace/k0-plan-gen/tests/fixtures/system.toml`과 같아야 하고, fixture 옆에 기록해 둔 두 출력은 생성기가 작성하는 것과 같아야 합니다. 그러니 파일을 바꾸면 fixture와 기록해 둔 출력도 함께 바꾸세요. `userspace/k0-plan/src/tests.rs`에 있는 두 출력의 복사본과 손으로 만든 표도 함께 바꾸세요. 그 복사본을 기록해 둔 출력과 비교하는 테스트가 없어서, 잊으면 `k0-plan`의 테스트는 예전 표로도 통과합니다. 터미널이나 볼트의 코드가 사용하는 슬롯, 배지, 주소, 권한을 바꾸면 `userspace/k0-plan-gen/src/needs.rs`의 목록도 함께 바꾸세요. 생성기는 그 목록에 없는 grant, map, 공유 오브젝트를 거부하므로, 새로 더할 때도 목록에 항목을 더해야 합니다. `k0-slice`는 9개이며, 틱이 실행 중인 태스크를 끊을지 정하는 규칙을 스케줄러 모델로 검사합니다. `k0-part`는 36개입니다. 시간 분할 표가 있을 때의 스케줄러 판정을 커널 모델 위에서 실행하고, 틱 시각의 산술을 검사하고, Rust 코드를 Lean 모델의 기록된 결과와 비교합니다(뒤의 "스케줄러 코어를 바꿀 때" 참고). `k0-vault`는 알고리즘 feature `vault-ed25519`를 포함한 경우와 포함하지 않은 경우로 두 번 실행하며, 각각 22개와 13개입니다. `k0-term`도 `vault` feature를 포함한 경우와 포함하지 않은 경우로 실행하며, 각각 24개와 21개입니다. `k0-mm` 테스트는 AArch64 인라인 어셈블리를 포함하기 때문에 AArch64 호스트(Apple Silicon 또는 Linux arm64)에서만 실행되며, 스크립트가 4 KiB와 16 KiB 그래뉼 두 구성으로 모두 돌립니다.

`tools/qemu-boot-test.sh`는 디버그 커널을 부팅하고 부팅 로그를 정해진 순서대로 한 줄씩 확인합니다. 에러 표식이 하나라도 나오면 실패하고, 루트 태스크가 `root: sched tests pass`를 출력하면 곧바로 QEMU를 종료합니다. 통과 줄 외에도 `k0: untyped ` 줄보다 앞의 `k0: kernel reserve `, `root: teardown tests pass` 뒤의 `k0: idle (waiting for a timeout)`와 `root: timeout tests pass`, `root: revocation tests pass` 뒤의 `root: kernel reserve tests pass`를 기대합니다. `root: tcb status tests pass`는 `root: fault isolation tests pass` 뒤에 나오고, `root: untyped split tests pass`는 `root: timeout tests pass`와 `root: revocation tests pass` 사이에 나옵니다. `k0: all tasks`로 시작하는 줄은 모두 실패입니다. `root: teardown tests pass`와 `root: timeout tests pass` 사이의 타이머 틱 줄도 세어 4개 이상을 요구하는데, EL0에는 시계가 없어서 이것이 타임아웃의 하한을 확인하는 방법이기 때문입니다. 타임아웃 테스트는 실제 틱을 기다리므로 부팅 한 번이 이전보다 약 4초 더 걸립니다. 시간 조각 테스트는 두 번(`YIELD`로 CPU를 받은 태스크, 기다림으로 받은 태스크) 실행해 합계 약 4초가 걸리며, 이를 대신한 이전 선점 테스트는 약 1초가 걸렸습니다. `root: preempt test pass`보다 앞에 `root: slice test yield pass`와 `root: slice test block pass`가 이 순서로 나오는 것도 기대합니다. 그 뒤에 `root: partition refusal pass`와 `root: partition window pass`가 나오고, `root: partition sealed`는 `root: sched tests pass`보다 앞에 나옵니다. 시간 분할 테스트는 9틱짜리 표를 한 바퀴 돌리므로 부팅마다 약 15초를 더합니다. 그 도중에 호스트가 QEMU를 1초 넘게 멈춰 세우면 테스트가 한 번 더 실행되고, 스크립트는 실패로 처리하지 않고 `boot-test: partition window retries: 1`을 보고합니다. `tools/boot-matrix.sh`는 그런 부팅 행을 다시 실행하고, 두 번째 실행에서도 재시도가 필요했으면 그 행을 실패로 처리합니다. 느린 환경에서는 `K0_BOOT_TIMEOUT`(초)을 늘려 주세요. 직렬 포트를 읽기 때문에 콘솔 드라이버가 있는 이미지가 필요합니다. 콘솔 없는 이미지를 시험하려면 [USAGE_KR.md](USAGE_KR.md#콘솔-없는-이미지-시험)의 "콘솔 없는 이미지 시험"에 설명된 `K0_BOOT_MEMLOG`, `K0_BOOT_SERIAL=empty`, `K0_BOOT_CONSOLE_PAGE`를 사용하세요.

서명 오라클이 있는 이미지(`vault` 또는 `vault-ed25519`)는 일부러 일으키는 폴트가 두 번 더 있어 `k0: task fault` 줄이 6개가 아니라 8개이므로 `K0_BOOT_FAULTS=8`이 필요하고, `root: oracle tests pass`를 `K0_BOOT_REQUIRE`로 요구하세요. 부팅 매트릭스에는 이를 위한 행 `vault`, `vault-max`, `vault-el2`, `vault-16k`, `vault-no-alg`, `hvf-vault`와 정적 검사 `vault-symbols`가 있으며, 행렬은 HVF가 있는 Mac에서 82행, CI에서 71행입니다. 행 `input-*`와 `term-*`는 콘솔 입력과 터미널을 다룹니다. 터미널 이미지는 `k0: task fault` 줄이 두 개 더 나오며(볼트 없이 8개, 볼트와 함께 10개), `tools/term-test.py <이미지>`가 정해진 직렬 세션을 실행합니다. 터미널 이미지에서는 부팅 테스트가 `root: service started` 앞에 `root: terminal restart test pass`도 기대하고, 볼트가 빌드에 포함돼 있으면 시드에 관한 줄 앞에 `root: vault restart test pass`도 기대합니다. 세션 스크립트는 프롬프트 뒤의 출력에 `root: `가 나타나면 실패합니다. 루트 태스크는 서비스가 끝났을 때만 거기에 출력하기 때문입니다. 행의 내용은 [USAGE_KR.md](USAGE_KR.md)에 있습니다.

기본 QEMU CPU 모델(`cortex-a72`)에는 PAC, PAN, RNDR이 없습니다. 이 경로까지 검증하려면 QEMU의 `max` 모델로 부팅하고 해당 로그 줄을 필수로 지정하세요. 커널 경로 뒤의 인자는 그대로 QEMU에 전달됩니다. 다음과 같이 입력할 수 있습니다.

```sh
$ K0_BOOT_REQUIRE='rndr=on|k0: pac=on bti=present pan=on' \
    tools/qemu-boot-test.sh target/aarch64-unknown-none-softfloat/debug/k0-kernel -cpu max
```

UEFI 로더를 거쳐 부팅하려면 커널 대신 `tools/build-loader.sh`가 만든 `.efi` 파일을 지정하세요. 이때 테스트는 로더의 첫 줄부터 판정합니다. 그 앞에 펌웨어가 자기 메시지를 출력하기 때문입니다. 다음과 같이 입력할 수 있습니다.

```sh
$ tools/build-loader.sh
$ tools/qemu-boot-test.sh target/aarch64-unknown-none-softfloat/debug/k0-kernel.efi
```

> [!NOTE]
> 로더에는 QEMU로 시험할 수 없는 부분이 둘 있습니다. 점프 전의 캐시 비우기와 MMU 끄기이며, QEMU의 소프트웨어 에뮬레이션에는 캐시가 없기 때문입니다.

`tools/pe-check.py <파일>.efi`는 PE 파일의 형식과, 이 명령들과 두 번의 비우기 호출이 올바른 순서로 있는지 확인합니다. 실제 하드웨어에서 맞다는 증명은 아니므로, `loader/src/handoff.rs`를 바꾸는 변경에는 아키텍처 규칙을 아는 리뷰어가 필요합니다.

### 영역별 테스트 위치

다음 표에서 각 영역을 어디서 시험하는지 확인할 수 있습니다.

| 영역 | 호스트 단위 테스트 | 루트 태스크의 부팅 자가 테스트 |
| --- | --- | --- |
| `k0-abi` 상수와 공유 레이아웃 | 있음 | 간접적으로 |
| `k0-cap` untyped 부트스트랩, retype, 분할 | 있음 | 있음 |
| `k0-boot` DTB 파서, PAC 키 파생, 루트 태스크 이미지 | 있음, 퍼징 포함 | 있음 |
| `k0-vault` 요청 상태 기계, 프로토콜, 정책, 프로바이더 경계 | 있음, `vault-ed25519` 포함과 미포함 | 있음, `vault`를 포함해 빌드한 이미지에서 `test_oracle`과 부팅 매트릭스의 `vault*` 행으로 |
| `k0-sup` 터미널과 볼트를 감독하는 정책 | 있음, 모형 호스트로 | 일부만, `terminal`을 포함해 빌드한 이미지에서. 재시작 경로는 서비스가 시작되기 전에 서비스마다 재시작 한 번으로, 대기 없이 실행됩니다. 서비스 중의 시간이 걸린 루프에는 테스트가 없습니다 |
| `k0-plan-gen` 생성기와 `k0-plan` 해석기(서비스 구성) | 있음, 해석기는 모형 호스트로 | 일부만, `terminal`을 포함해 빌드한 이미지에서. 부팅할 때마다 표를 통해 서비스를 만듭니다. 틀린 표로 이미지를 시작하는 부팅 테스트는 없습니다 |
| `k0-efi` UEFI 메모리 맵에서의 메모리 계획, DTB 재작성, 독립 검증, ACPI 테이블 읽기와 트리 합성 | 있음, 퍼징 포함 | 있음, 부팅 매트릭스의 `uefi-*` 행으로 |
| `loader` (UEFI 애플리케이션: 펌웨어 호출, 캐시 비우기, MMU 끄기, 점프) | 없음 | 있음, `uefi-*` 행과 정적 검사 `tools/pe-check.py`로 |
| `k0-mm` 페이지 테이블과 W^X 속성 | AArch64 호스트에서 있음 | 있음 |
| `k0-slice` 틱 규칙, `k0-part` 스케줄링 판정과 표 디코딩과 틱 산술 | 있음, Lean 모델의 기록된 결과와의 비교 포함 | 있음, 시간 조각 테스트와 시간 분할 테스트로, 사건의 순서만으로 |
| `k0-arch`, `k0-task`, `k0-sched`, `k0-ipc` | 없음 | 있음 |

`k0-arch`는 ELF 전용 어셈블러 지시어를 사용하고 스케줄러와 IPC 경로는 시스템 레지스터를 읽기 때문에 부팅으로만 검증됩니다. 이 부분을 바꿨다면 `userspace/root-task/src/main.rs`의 자가 테스트를 늘리고, 새 통과 줄을 `tools/qemu-boot-test.sh`의 기대 목록에 추가해 주세요.

### DTB 파서와 로더의 계획 퍼징

DTB 파서는 디바이스 트리를 신뢰하지 않는 입력으로 다룹니다. 퍼저는 추가 크레이트가 필요 없는 결정적 변이 퍼저입니다. 무작위 디바이스 트리를 만들어 파서가 생성기가 서술한 값을 정확히 돌려주는지 확인하고, 이어서 blob을 변이시켜 파서가 panic하지 않는지, 받아들인 결과가 상한을 지키는지 확인합니다. 커버리지 피드백은 사용하지 않습니다. 다음과 같이 실행할 수 있습니다.

```sh
$ host="$(rustc -vV | sed -n 's/^host: //p')"
$ K0_FUZZ_ITERS=5000000 cargo test --release --offline --target "$host" -p k0-boot -p k0-efi fuzz -- --nocapture
```

같은 명령이 발견 퍼저도 실행합니다. 보드 모양의 트리 네 개를 변이시켜 `discover`가 panic하지 않는지, 받아들인 플랫폼 기술서가 불변식을 지키는지 확인합니다.

`-p k0-efi`가 있으면 같은 방식으로 도는 퍼저 세 개가 더 실행됩니다. 로더에게는 UEFI 메모리 맵과 펌웨어의 디바이스 트리도 신뢰할 수 없는 입력입니다.

- `fuzz_plan_with_random_maps`는 무작위 UEFI 메모리 맵(겹침, 이상한 타입, 길이 0인 항목)을 만들어, 계획이 독립 검증을 통과하는지, 계획이 남긴 모든 주소가 쓸 수 있는 메모리 안이고 어떤 구멍과도 겹치지 않는지 확인합니다.
- `fuzz_rewrite_with_mutated_trees`는 디바이스 트리를 변이시켜, 재작성이 거부하거나 구조가 온전한 트리를 만드는지, 그 트리를 커널의 파서가 요청한 메모리 그대로 받아들이는지 확인합니다.
- `fuzz_prepare_end_to_end`는 둘을 섞습니다. 디스크립터 몇 개를 바꾼 실측 메모리 맵과 변이시킨 트리가 준비 과정 전체를 지나고, 결과를 커널의 파서가 받아들이며 쓸 수 없는 디스크립터 안에는 메모리가 없어야 합니다.

`K0_FUZZ_ITERS`, `K0_FUZZ_SEED`, `K0_FUZZ_CASE`는 세 퍼저 모두에 똑같이 적용됩니다. `K0_FUZZ_SEED`로 기준 시드를 바꿀 수 있습니다. 기준 시드가 다르면 케이스 열이 서로 무관합니다. 케이스가 실패하면 테스트가 `K0_FUZZ_CASE=0x...` 값을 출력합니다. 같은 명령에 이 변수를 지정하면 그 케이스만 재현하고 입력을 덤프합니다.

### 스케줄러 코어를 바꿀 때

`crates/k0-part`에는 모든 스케줄링 판정(`Core`)과 틱 시각의 산술(`clock`)이 있습니다. `proofs/lean`에는 그 모델에 대한 Lean 4 증명이 있고, `crates/k0-part/src/model_vectors.txt`에는 사건 스크립트 1600개와 각 스크립트에 대해 모델이 낸 결과가 있습니다. 호스트 테스트 `core_gives_the_lines_of_the_lean_model_on_every_recorded_script`는 이 스크립트들을 실제 `Core`에 넣어 실행하고, 둘이 다르면 실패합니다. CI는 이 테스트를 실행합니다. CI는 증명을 실행하지 않습니다.

> [!IMPORTANT]
> `Core`가 하는 일을 바꾼다면 `proofs/lean/K0Part.lean`에도 같은 변경을 하고, `lake build`가 다시 통과하게 한 뒤, 모델에서 해시를 다시 만들어 주세요. 테스트를 통과시키려고 해시를 손으로 고치면 안 됩니다. 절차는 [proofs/lean/README.md](proofs/lean/README.md)(영문)의 "When the Rust code or the model changes on purpose"에 있습니다.

증명은 모델에 대한 것이지 Rust 코드에 대한 것이 아닙니다. Lean 파일이 빌드된다는 이유로 변경이 증명됐다고 설명하지 마세요. `k0-sched`, `k0-ipc`, 커널 바이너리에는 호스트 테스트가 없습니다. 보호 구간, EL0로 돌아가기 전의 대기, 도메인이 바뀔 때의 TLB 비우기는 어떤 테스트도 보지 못합니다. 그래서 이 부분을 바꾸는 변경에는 꼼꼼한 리뷰와, 어떻게 확인했는지에 대한 설명이 필요합니다.

### CI와 같은 방식으로 실행

CI는 `ci/Dockerfile`로 컨테이너 이미지를 빌드한 뒤 네트워크를 끊은 컨테이너 안에서 테스트를 돌립니다. 빌드와 테스트에 저장소 밖의 무엇도 필요하지 않다는 것을 이 방식으로 증명합니다.

다음과 같이 실행할 수 있습니다.

```sh
$ docker build --file ci/Dockerfile --tag k0-ci .
$ docker run --rm --network none k0-ci tools/host-test.sh
$ docker run --rm --network none k0-ci tools/boot-matrix.sh
```

CI 작업의 제한 시간은 45분입니다. 모든 부팅에 시간 분할 테스트가 들어가면서 한 번 실행에 약 30분이 걸릴 것으로 추정합니다. 이는 추정이며 CI에서 측정한 값이 아닙니다.

빌드 컨텍스트는 작업 디렉터리이므로 **깨끗한 체크아웃에서 실행**해 주세요. 이미지는 다음과 같이 만들어집니다.

- **베이스 이미지**: 멀티 아키텍처 인덱스의 다이제스트(`debian:bookworm@sha256:...`)로 고정되어 있습니다.
- **Rust 툴체인**: 이미지에서는 rustup을 사용하지 않습니다. `ci/install-toolchain.py`가 Rust 1.89.0 채널 매니페스트의 SHA-256을 고정해 두고, 설치하는 모든 패키지(rustc, cargo, 호스트용과 `aarch64-unknown-none-softfloat`·`aarch64-unknown-uefi`용 rust-std, rust-src, llvm-tools)를 그 매니페스트의 해시와 대조합니다. 하나라도 다르면 이미지 빌드가 실패합니다.
- **빌드 컨텍스트**: `.dockerignore`는 허용 목록이므로, 목록에 없는 것은 이미지에 들어가지 않습니다. 빌드나 테스트에 필요한 **새 최상위 파일 또는 디렉터리**는 이 목록에 추가해야 합니다. `.git`은 이미지에 포함됩니다. `proofs/`는 목록에 없으므로 Lean 파일은 이미지에 들어가지 않습니다.

> [!NOTE]
> 모든 것이 고정되어 있지는 않습니다. Debian 패키지의 버전은 고정되지 않았고(apt는 고정된 베이스 이미지 안의 아카이브 키로 검증합니다), GitHub 러너 이미지도 마찬가지입니다. 워크플로가 사용하는 GitHub Actions는 커밋 해시로 고정되어 있습니다.

개발자는 여전히 자기 컴퓨터에서 rustup을 사용합니다. 바뀐 것은 CI 이미지뿐입니다.

## 커널 변경 규칙

- **의존성**: 커널과 루트 태스크 크레이트에 새 의존성을 추가하지 않습니다. 정말 피할 수 없다면 이슈에서 먼저 논의하고, 그 뒤 vendor 디렉터리에 추가해 버전을 고정합니다.
- **unsafe 블록**: 모든 `unsafe` 블록에는 그 지점에서 필요한 불변식이 왜 성립하는지 설명하는 `// SAFETY:` 주석이 있어야 합니다. "안전함"은 이유가 아닙니다.
- **Fail-secure**: 부팅 중 실패는 코어를 파킹하고, 실패한 시스템 콜은 에러를 반환하며 중간 상태를 남기지 않습니다.
- **커널 밖에서 온 입력**: 전부 적대적으로 취급합니다. DTB와 모든 시스템 콜 인자가 여기에 해당합니다. 검사 산술을 사용하고, 역참조 전에 검증합니다.
- **W^X**: 어느 예외 레벨에서든 쓰기 가능하면서 실행 가능한 매핑은 없습니다.
- **새 입력 또는 출력 경로**: 처음부터 Cargo feature 뒤에 둡니다. feature는 I/O를 더하기만 하며 `default`에 추가하지 않습니다. 지원하는 조합마다 부팅 매트릭스(`tools/boot-matrix.sh`)에 행을 두고, 스크립트와 `virt` 별칭과 CI는 feature를 직접 적습니다. feature 없이 빌드한 이미지에는 그 코드가 없어야 하며 장치를 매핑하거나 건드려서도 안 됩니다.
- **격리된 태스크의 코드**: 볼트처럼 격리된 태스크에서 도는 코드는 가변 정적 변수와 할당을 사용하지 않습니다. 상태는 자기 스택이나 받은 프레임에 둡니다.
- **새 알고리즘**: 새 알고리즘은 자기만의 Cargo feature 뒤에 두며, 이 feature는 그 알고리즘이 속한 서비스의 feature를 포함합니다. feature 없이 빌드한 이미지에는 그 코드가 없어야 합니다. 부팅 매트릭스에 행을 두고, 볼트 이미지에 코드를 더한다면 정적 검사 `vault-symbols`도 확장합니다.
- **테스트**: 동작을 바꾸면 테스트를 함께 추가합니다. 순수 로직은 호스트 단위 테스트로, 시스템 콜 동작은 루트 태스크 자가 테스트로 검증합니다.
- **코드 주석**: 이 저장소의 코드 주석은 한국어로 작성합니다. 기여자는 영어로 작성해도 되고, 병합할 때 메인테이너가 번역할 수 있습니다.

## 커밋과 풀 리퀘스트

- 커밋 하나에는 논리적 변경 하나만 담습니다. 리뷰어가 커밋을 하나씩 따로 읽을 수 있어야 합니다.
- 제목은 짧고 평이하게 작성합니다. 한국어와 영어 모두 괜찮습니다. `feat:`나 `fix:` 같은 접두어는 사용하지 않습니다.
- 풀 리퀘스트에는 무엇을, 왜 바꿨고, 어떻게 테스트했는지 적고, 관련 이슈가 있으면 연결합니다.
- **CI를 통과해야 합니다**. CI는 4 KiB 이미지, 16 KiB 이미지, UEFI 로더를 빌드하고, x86-64와 AArch64에서 호스트 테스트를 돌리고, QEMU로 부팅 매트릭스(`tools/boot-matrix.sh`)를 UEFI 로더를 거치는 행, 콘솔 없는 이미지의 행, 서명 오라클이 있는 이미지의 행까지 포함해 실행합니다.

## AI 보조 기여

K0의 일부는 AI의 도움을 받아 작성되었고, 히스토리의 일부 커밋에는 AI 모델이 공동 작성자로 표기되어 있습니다. 기여에도 AI 도구를 사용할 수 있습니다. 조건은 다음과 같습니다.

- 제출하는 모든 줄을 이해하고 리뷰에서 설명할 수 있어야 합니다. 특히 `unsafe` 코드, 어셈블리, 신뢰 경계에 걸친 모든 코드가 그렇습니다.
- 풀 리퀘스트 설명에 AI의 도움을 받은 부분을 밝힙니다.
- [CLA](CLA.md)가 요구하는 대로 그 결과물을 제출할 권리가 있어야 합니다.

어떤 방식으로 만들어졌든 모든 변경은 병합 전에 메인테이너가 리뷰합니다.

## 행동 강령

K0에 참여하는 모든 사람은 [행동 강령](CODE_OF_CONDUCT.md)을 따라야 합니다. 공식 한국어 번역은 <https://www.contributor-covenant.org/ko/version/2/1/code_of_conduct/>에서 볼 수 있습니다.
