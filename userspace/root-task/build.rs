//! 루트 태스크 링커 스크립트 주입과 서비스 계획 표 생성 모듈입니다.
//!
//! # Features
//! `user.ld`를 절대 경로로 링커에 전달합니다. 배치(고정 VA, 16K 정렬,
//! W^X 세그먼트 분리)는 k0-boot의 flat 변환이 전제하는 계약입니다.
//!
//! 서비스 배선 파일(`src/system.toml`)을 `k0-plan-gen`으로 검사해, 켜진
//! feature에 맞는 계획 표를 `$OUT_DIR/k0_plan.rs`에 씁니다. 읽는 것은 그 파일
//! 하나와 feature 네 개뿐입니다. 검사에 걸리면 진단을 전부 찍고 빌드를
//! 실패시킵니다. 내용이 같으면 파일을 다시 쓰지 않아 쓸데없이 다시 컴파일하지
//! 않습니다.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let script = manifest.join("user.ld");
    println!("cargo::rustc-link-arg=-T{}", script.display());
    println!("cargo::rerun-if-changed={}", script.display());

    let config = manifest.join("src/system.toml");
    println!("cargo::rerun-if-changed={}", config.display());
    let on = |var: &str| {
        println!("cargo::rerun-if-env-changed={var}");
        env::var_os(var).is_some()
    };
    let features = k0_plan_gen::Features {
        vault: on("CARGO_FEATURE_VAULT"),
        vault_ed25519: on("CARGO_FEATURE_VAULT_ED25519"),
        console_input: on("CARGO_FEATURE_CONSOLE_INPUT"),
        terminal: on("CARGO_FEATURE_TERMINAL"),
    };
    let text = fs::read_to_string(&config).unwrap_or_else(|e| {
        eprintln!("{}: {e}", config.display());
        std::process::exit(1)
    });
    let plan = k0_plan_gen::generate(&text, features).unwrap_or_else(|diags| {
        for d in &diags {
            eprintln!("{}:{d}", config.display());
        }
        std::process::exit(1)
    });
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("k0_plan.rs");
    if fs::read(&out).ok().as_deref() != Some(plan.as_bytes()) {
        fs::write(&out, plan).expect("계획 표 쓰기 실패");
    }
}
