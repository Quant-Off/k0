//! system.toml을 읽어 루트 태스크의 계획 표를 Rust 리터럴 텍스트로 만드는 빌드용 생성기입니다.
//!
//! # Features
//! 엄격한 TOML 부분 집합만 받는 파서([parse]), 스키마 버전별 키 표, 일관된 기능
//! 조합 9가지와 두 그래뉼(4 KiB, 16 KiB)에서 모두 도는 검사기, 켜진 기능에 맞는
//! 표를 내는 출력기로 이루어집니다. 읽는 것은 파일 하나와 기능 네 개뿐이고 해시
//! 맵도 시계도 쓰지 않으므로 같은 입력은 언제나 같은 바이트를 냅니다. 모르는 키와
//! 문법은 모두 오류입니다.
//!
//! # 스키마 1의 보장과 경계
//! 보장: [generate]가 받아들인 구성은 기능 조합 9가지와 두 그래뉼 모두에서 격리
//! 규칙을 지킵니다(서비스에 Untyped, CNode, Tcb, AddrSpace, PartCtl을 주지 않음,
//! 권한은 줄기만 함, 실행 권한 없음, 프레임마다 쓰는 쪽 하나, 배지 규칙, 슬롯과 VA와
//! 슬랩의 한도). 어느 빌드에서든 서비스의 grant와 map과 그 권한, 공유 오브젝트,
//! 루트의 배지 수, 루트가 매핑하는 프레임은 스키마 1의 배선(`needs.rs`의 목록) 안에
//! 있습니다. 그 밖의 항목이나 그보다 센 권한은 `V-EXTRA`로 거부합니다. 슬롯과 배지와
//! 주소의 값은 이 규칙이 보지 않습니다. 터미널 기능이 켜진 빌드에서는 여기에 더해
//! 태스크 코드가 기대는 배선(이름, 역할, 슬롯, 배지, VA, 스택, 권한, 매핑 방식)이
//! 코드가 기대하는 값대로 모두 있어야 합니다. 빠졌거나 값이 다르면 rustc가 아니라 이
//! 생성기가 system.toml의 줄로 거부합니다. 그래서 그 빌드에서 구성이 바꿀 수 있는
//! 것은 재시작 한도, 감독 주기, 응답 대기 틱, 슬랩 크기, 항목의 순서뿐입니다.
//!
//! 경계: 서비스는 이미 있는 두 역할(터미널, 볼트)뿐이고, 배선과 그 값은 태스크 코드가
//! 정합니다. 구성은 그것을 서술할 뿐 바꾸지 못하며, 다른 서비스나 다른 배선은 태스크
//! 코드와 `needs.rs`를 함께 고쳐야 합니다. `needs.rs`의 권한 목록이 태스크 코드가
//! 실제로 쓰는 것과 같은지는 사람이 확인합니다. 시험은 그 목록이 저장소의 구성
//! 파일과 같은지만 봅니다. 터미널 기능이 없는 빌드에서는 `V-NEED`가 아무것도 검사하지
//! 않습니다. 태스크 안의 코드가 하는 일, 실행 중의 가용성과 타이밍, 루트 태스크에
//! 대한 신뢰, 시간 분할 도메인, 태스크별 이미지는 이 생성기가 다루지 않습니다.
//!
//! # Examples
//! ```rust,ignore
//! let on = k0_plan_gen::Features { console_input: true, terminal: true, ..Default::default() };
//! let text = k0_plan_gen::generate(src, on)?;
//! ```
#![forbid(unsafe_code)]

mod emit;
mod needs;
pub mod parse;
mod schema;
mod validate;

pub use parse::{Item, Table, parse};

/// 입력 파일의 최대 크기(바이트)입니다.
pub const MAX_INPUT: usize = 65536;

pub(crate) const SCHEMAS: &[u64] = &[1];

// 아래 상한은 k0-plan의 MAX_* 상수와 같아야 함
pub(crate) const MAX_SERVICES: usize = 4;
pub(crate) const MAX_SHARED: usize = 8;
pub(crate) const MAX_GRANTS: usize = 8;
pub(crate) const MAX_MAPS: usize = 4;
pub(crate) const MAX_BACKOFF: usize = 8;

pub(crate) const BACKOFF_MAX: u64 = 1_000_000;
pub(crate) const TICKS_MAX: u64 = 1000;
pub(crate) const NAME_MAX: usize = 31;
pub(crate) const SLOT_MAX: u64 = 63;
pub(crate) const SLAB_MAX: u64 = 64;
pub(crate) const PAGE: u64 = 0x4000;
pub(crate) const GRANULES: [u64; 2] = [4096, 16384];

// 서비스 공간에서 이미지 창 위, 4K 페이지 표 세 개가 덮는 2 MiB 블록 안
pub(crate) const SERVICE_WINDOW: (u64, u64) = (0x50_0000, 0x60_0000);
// 루트의 시험 영역 중 다른 자가 시험이 쓰지 않는 끝부분
pub(crate) const ROOT_WINDOW: (u64, u64) = (0x201E_0000, 0x2020_0000);

pub(crate) const FEATURE_NAMES: [&str; 4] = ["vault", "vault-ed25519", "console-input", "terminal"];
pub(crate) const UNKNOWN: u8 = 0x80;
// 함의를 지키는 조합 9가지, 볼트 단계가 바깥이고 콘솔 단계가 안쪽
pub(crate) const COMBOS: [u8; 9] = [0, 4, 12, 1, 5, 13, 3, 7, 15];

/// 루트 태스크의 Cargo 기능 네 개입니다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Features {
    pub vault: bool,
    pub vault_ed25519: bool,
    pub console_input: bool,
    pub terminal: bool,
}

impl Features {
    /// Cargo와 같은 함의(`vault-ed25519`는 `vault`를, `terminal`은 `console-input`을 켬)를 적용합니다.
    pub fn implied(self) -> Self {
        Features {
            vault: self.vault || self.vault_ed25519,
            console_input: self.console_input || self.terminal,
            ..self
        }
    }

    pub(crate) fn bits(self) -> u8 {
        let f = self.implied();
        u8::from(f.vault)
            | u8::from(f.vault_ed25519) << 1
            | u8::from(f.console_input) << 2
            | u8::from(f.terminal) << 3
    }
}

pub(crate) fn feature_bit(name: &str) -> Option<u8> {
    FEATURE_NAMES.iter().position(|n| *n == name).map(|i| 1 << i)
}

pub(crate) fn feature_list(bits: u8) -> String {
    let names: Vec<&str> = FEATURE_NAMES
        .iter()
        .enumerate()
        .filter(|(i, _)| bits & (1 << i) != 0)
        .map(|(_, n)| *n)
        .collect();
    if names.is_empty() { "none".into() } else { names.join(" ") }
}

pub(crate) fn on(req: u8, bits: u8) -> bool {
    req & !bits == 0
}

/// 진단 하나입니다. 줄 번호는 문제가 된 키나 표 머리가 있는 줄입니다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    pub line: u32,
    pub rule: &'static str,
    pub message: String,
}

impl core::fmt::Display for Diag {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}: {}: {}", self.line, self.rule, self.message)
    }
}

/// 파싱하고, 모든 기능 조합에서 검사한 뒤, 켜진 기능에 맞는 계획 표 텍스트를 냅니다.
///
/// 루트 태스크 코드가 이름으로 읽는 것이 다 생기는지(`V-NEED`)는 켜진 기능 하나에서만
/// 검사합니다. 터미널만 있는 구성은 볼트가 든 이미지에서만 모자라기 때문입니다. 배선
/// 밖의 항목(`V-EXTRA`)은 켜진 기능과 무관하게 거부합니다.
///
/// # Arguments
/// `src` - system.toml의 내용
/// `active` - 켜진 기능, 함의는 이 함수가 적용함
///
/// # Errors
/// 파싱 오류는 첫 오류 하나를, 검사 오류는 모은 진단 전부를 줄 순서로 돌려줍니다.
pub fn generate(src: &str, active: Features) -> Result<String, Vec<Diag>> {
    let tree = parse(src).map_err(|d| vec![d])?;
    let doc = schema::check(&tree)?;
    validate::validate(&doc)?;
    needs::check(&doc, active.bits())?;
    emit::emit(&doc, active.bits()).ok_or_else(|| {
        vec![Diag {
            line: 1,
            rule: "V-REF",
            message: "internal: a reference did not resolve while emitting".into(),
        }]
    })
}

#[cfg(test)]
mod tests {
    mod emit;
    mod needs;
    mod parse;
    mod sweep;
    mod validate;

    use crate::Features;

    pub(crate) const EXAMPLE: &str = include_str!("../tests/fixtures/system.toml");
    pub(crate) const GOLDEN_VAULT: &str = include_str!("../tests/fixtures/golden_vault.rs");
    pub(crate) const GOLDEN_NOVAULT: &str = include_str!("../tests/fixtures/golden_novault.rs");
    pub(crate) const TERMINAL_ONLY: &str = include_str!("../tests/fixtures/terminal_only.toml");

    pub(crate) const ALL: Features =
        Features { vault: true, vault_ed25519: true, console_input: true, terminal: true };

    pub(crate) const RULES: [&str; 27] = [
        "P-SYNTAX", "P-INT", "P-STRING", "P-DUP", "P-TABLE", "P-SIZE", "V-VERSION", "V-KEY",
        "V-NAME", "V-CONST", "V-WHEN", "V-REF", "V-KIND", "V-ROLE", "V-PIN", "V-RIGHTS",
        "V-WRITER", "V-BADGE", "V-SLOT", "V-SLAB", "V-STACK", "V-VA", "V-ROOTVA", "V-SUP", "V-CAP",
        "V-NEED", "V-EXTRA",
    ];

    pub(crate) fn feats(bits: u8) -> Features {
        Features {
            vault: bits & 1 != 0,
            vault_ed25519: bits & 2 != 0,
            console_input: bits & 4 != 0,
            terminal: bits & 8 != 0,
        }
    }
}
