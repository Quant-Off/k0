use super::{ALL, EXAMPLE, GOLDEN_NOVAULT, GOLDEN_VAULT, feats};
use crate::{COMBOS, Features, generate};

const NOVAULT: Features = Features { vault: false, vault_ed25519: false, console_input: true, terminal: true };

#[test]
fn golden_vault() {
    assert_eq!(generate(EXAMPLE, ALL).unwrap(), GOLDEN_VAULT);
}

#[test]
fn golden_novault() {
    assert_eq!(generate(EXAMPLE, NOVAULT).unwrap(), GOLDEN_NOVAULT);
}

#[test]
fn terminal_implies_console_input() {
    let only = Features { terminal: true, ..Default::default() };
    assert_eq!(generate(EXAMPLE, only).unwrap(), GOLDEN_NOVAULT);
}

#[test]
fn ed25519_alone_implies_vault() {
    let only = Features { vault_ed25519: true, ..Default::default() };
    let want = GOLDEN_VAULT.replacen(
        "features: vault vault-ed25519 console-input terminal",
        "features: vault vault-ed25519",
        1,
    );
    assert_ne!(want, GOLDEN_VAULT);
    assert_eq!(generate(EXAMPLE, only).unwrap(), want);
}

#[test]
fn no_features_header() {
    let want = GOLDEN_NOVAULT.replacen("features: console-input terminal", "features: none", 1);
    assert_eq!(generate(EXAMPLE, Features::default()).unwrap(), want);
}

#[test]
fn deterministic_in_every_combination() {
    for bits in COMBOS {
        let a = generate(EXAMPLE, feats(bits)).unwrap();
        let b = generate(EXAMPLE, feats(bits)).unwrap();
        assert_eq!(a, b);
        assert!(a.ends_with('\n') && !a.contains('\r') && !a.contains("\n\n"));
    }
}

#[test]
fn empty_backoff_and_no_shared() {
    let src = EXAMPLE
        .replacen("backoff_polls = [1, 4, 16]", "backoff_polls = []", 1);
    let out = generate(&src, NOVAULT).unwrap();
    assert!(out.contains("        backoff: k0_plan::List::new([], 0),\n"));
    assert!(out.contains("    shared: k0_plan::List::new([], k0_plan::Shared::NONE),\n"));
    assert!(out.contains("            maps: k0_plan::List::new([], k0_plan::Map::NONE),\n"));
}
