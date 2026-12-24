use super::{ALL, EXAMPLE, RULES, TERMINAL_ONLY, feats};
use crate::{COMBOS, Diag, Features, MAX_INPUT, generate};

fn ex(from: &str, to: &str) -> String {
    assert_eq!(EXAMPLE.matches(from).count(), 1, "not unique: {from}");
    EXAMPLE.replacen(from, to, 1)
}

fn add(tail: &str) -> String {
    format!("{EXAMPLE}{tail}")
}

fn diags(src: &str) -> Vec<Diag> {
    generate(src, ALL).expect_err("must be rejected")
}

fn expect(src: &str, rule: &str) {
    let d = diags(src);
    assert!(d.iter().any(|x| x.rule == rule), "{rule} missing in {d:#?}");
}

fn extra_endpoints(n: usize) -> String {
    let more: String =
        (0..n).map(|i| format!("[[shared]]\nname = \"extra{i}\"\nkind = \"endpoint\"\n\n")).collect();
    ex("[[service]]\nname = \"terminal\"", &format!("{more}[[service]]\nname = \"terminal\""))
}

const COLLIDE: &str = "
[[service.map]]
frame = \"op-root\"
va = 0x5A_0000
access = \"ro\"

[[shared]]
name = \"op-root\"
kind = \"frame\"
when = \"vault\"

[[shared]]
name = \"vault-map-op\"
kind = \"frame\"
when = \"vault\"
root_va = 0x201E_8000
";

macro_rules! neg {
    ($($name:ident: $src:expr => $rule:literal;)*) => {
        $(
            #[test]
            fn $name() {
                expect(&$src, $rule);
            }
        )*
        fn cases() -> Vec<(String, &'static str)> {
            vec![$(($src, $rule)),*]
        }
    };
}

neg! {
    p_syntax: add("a.b = 1\n") => "P-SYNTAX";
    p_int: ex("period_ticks = 2", "period_ticks = 02") => "P-INT";
    p_string: ex("from = \"console\"", "from = 'console'") => "P-STRING";
    p_dup: ex("period_ticks = 2", "period_ticks = 2\nperiod_ticks = 3") => "P-DUP";
    p_table: add("[supervise]\n") => "P-TABLE";
    p_size: add(&"#".repeat(MAX_INPUT)) => "P-SIZE";
    version_2: ex("version = 1", "version = 2") => "V-VERSION";
    version_missing: ex("version = 1\n", "") => "V-VERSION";
    unknown_key: ex("period_ticks = 2", "period_ticks = 2\ncolour = 1") => "V-KEY";
    missing_key: ex("period_ticks = 2\n", "") => "V-KEY";
    wrong_type: ex("period_ticks = 2", "period_ticks = \"2\"") => "V-KEY";
    unknown_table: add("[partition]\n") => "V-KEY";
    reserved_domain_key: ex("role = \"vault\"", "role = \"vault\"\ndomain = 1") => "V-KEY";
    bad_kind: ex("kind = \"endpoint\"", "kind = \"notification\"") => "V-KEY";
    root_va_on_endpoint: ex("root_badges = [0xAD_0000_0000_0000]", "root_va = 0x201E_8000") => "V-KEY";
    reserved_name: ex("name = \"terminal\"", "name = \"root\"") => "V-NAME";
    bad_name: ex("name = \"admin-req\"", "name = \"Admin_Req\"") => "V-NAME";
    duplicate_name: ex("name = \"admin-req\"", "name = \"op-resp\"") => "V-NAME";
    const_collision: add(COLLIDE) => "V-CONST";
    unknown_feature: ex("kind = \"endpoint\"\nwhen = \"vault\"", "kind = \"endpoint\"\nwhen = \"granule-16k\"") => "V-WHEN";
    grant_without_vault_when: ex("badge = 0x0E_0000_0000_0000\nwhen = \"vault\"\n", "badge = 0x0E_0000_0000_0000\n") => "V-WHEN";
    terminal_when: ex("role = \"terminal\"", "role = \"terminal\"\nwhen = \"vault\"") => "V-WHEN";
    duplicate_feature: ex("kind = \"endpoint\"\nwhen = \"vault\"", "kind = \"endpoint\"\nwhen = [\"vault\", \"vault\"]") => "V-WHEN";
    frame_names_endpoint: ex("frame = \"admin-req\"", "frame = \"vault-ep\"") => "V-REF";
    from_unknown: ex("from = \"console\"", "from = \"nothing\"") => "V-REF";
    from_untyped: ex("from = \"console\"", "from = \"untyped\"") => "V-KIND";
    from_frame: ex("from = \"console\"", "from = \"op-resp\"") => "V-KIND";
    roles_swapped: ex("role = \"vault\"", "role = \"terminal\"") => "V-ROLE";
    reseed_on_terminal: ex("erase_on_retire = false", "erase_on_retire = false\nreseed_on_restart = false") => "V-ROLE";
    reseed_true: ex("reseed_on_restart = false", "reseed_on_restart = true") => "V-PIN";
    follows_false: ex("vault_follows_terminal = true", "vault_follows_terminal = false") => "V-PIN";
    terminal_erases: ex("erase_on_retire = false", "erase_on_retire = true") => "V-PIN";
    console_rwx: ex("rights = \"RW\"", "rights = \"RWX\"") => "V-RIGHTS";
    rights_order: ex("rights = \"RW\"", "rights = \"WR\"") => "V-RIGHTS";
    endpoint_rw: ex("rights = \"R\"", "rights = \"RW\"") => "V-RIGHTS";
    exec_access: ex("access = \"rw\"", "access = \"rx\"") => "V-RIGHTS";
    second_writer_admin_req: ex("va = 0x54_0000\naccess = \"ro\"", "va = 0x54_0000\naccess = \"rw\"") => "V-WRITER";
    wipe_not_writer: ex("wipe_after = \"vault\"", "wipe_after = \"terminal\"") => "V-WRITER";
    unused_frame: ex("[[service.map]]\nframe = \"admin-req\"\nva = 0x54_0000\naccess = \"ro\"\n", "") => "V-WRITER";
    sender_badge_zero: ex("badge = 0x0E_0000_0000_0000", "badge = 0") => "V-BADGE";
    badge_equals_root: ex("badge = 0x0E_0000_0000_0000", "badge = 0xAD_0000_0000_0000") => "V-BADGE";
    receiver_badge: ex("rights = \"R\"", "rights = \"R\"\nbadge = 5") => "V-BADGE";
    console_badge: ex("rights = \"RW\"", "rights = \"RW\"\nbadge = 1") => "V-BADGE";
    two_receivers: ex("rights = \"W\"\nbadge = 0x0E_0000_0000_0000", "rights = \"R\"") => "V-BADGE";
    slot_64: ex("slot = 2", "slot = 64") => "V-SLOT";
    slot_twice: ex("slot = 2", "slot = 1") => "V-SLOT";
    slab_13: ex("role = \"terminal\"\nslab_granules = 16", "role = \"terminal\"\nslab_granules = 13") => "V-SLAB";
    slab_65: ex("role = \"terminal\"\nslab_granules = 16", "role = \"terminal\"\nslab_granules = 65") => "V-SLAB";
    stack_odd: EXAMPLE.replacen("stack_size = 0x8000", "stack_size = 0x6000", 1) => "V-STACK";
    va_unaligned: ex("va = 0x5C_0000", "va = 0x52_2000") => "V-VA";
    va_below: ex("va = 0x5C_0000", "va = 0x4F_C000") => "V-VA";
    va_above: ex("va = 0x5C_0000", "va = 0x60_0000") => "V-VA";
    map_over_stack: ex("va = 0x5C_0000", "va = 0x52_4000") => "V-VA";
    root_va_outside: ex("root_va = 0x201E_0000", "root_va = 0x2000_0000") => "V-ROOTVA";
    root_va_unaligned: ex("root_va = 0x201E_0000", "root_va = 0x201E_1000") => "V-ROOTVA";
    root_va_twice: ex("wipe_va = 0x201E_4000", "wipe_va = 0x201E_0000") => "V-ROOTVA";
    period_zero: ex("period_ticks = 2", "period_ticks = 0") => "V-SUP";
    backoff_big: ex("backoff_polls = [1, 4, 16]", "backoff_polls = [1, 4, 1_000_001]") => "V-SUP";
    backoff_long: ex("backoff_polls = [1, 4, 16]", "backoff_polls = [1, 1, 1, 1, 1, 1, 1, 1, 1]") => "V-CAP";
    too_many_shared: extra_endpoints(6) => "V-CAP";
    terminal_only_in_vault_image: TERMINAL_ONLY.to_string() => "V-NEED";
    unused_endpoint: extra_endpoints(1) => "V-EXTRA";
}

#[test]
fn every_rule_has_a_negative_case() {
    let cs = cases();
    for r in RULES {
        assert!(cs.iter().any(|c| c.1 == r), "no case for {r}");
    }
}

#[test]
fn example_passes_every_combination() {
    for bits in COMBOS {
        assert!(generate(EXAMPLE, feats(bits)).is_ok(), "features {bits:#x}");
    }
}

#[test]
fn design_message_form() {
    let d = diags(&ex("rights = \"RW\"", "rights = \"RWX\""));
    let lines: Vec<String> = d.iter().map(ToString::to_string).collect();
    let want = "43: V-RIGHTS: service \"terminal\" grant slot 1: console rights \"RWX\" exceed RW";
    assert_eq!(lines, [want]);
}

#[test]
fn combination_suffix_and_dedup() {
    let d = diags(&ex(
        "badge = 0x0E_0000_0000_0000\nwhen = \"vault\"\n",
        "badge = 0x0E_0000_0000_0000\n",
    ));
    let when: Vec<&Diag> = d.iter().filter(|x| x.rule == "V-WHEN").collect();
    assert_eq!(when.len(), 1, "{d:#?}");
    assert!(when[0].message.ends_with("(features: none)"), "{}", when[0]);
}

#[test]
fn all_diagnostics_collected_in_line_order() {
    let src = ex("period_ticks = 2", "period_ticks = 0").replacen("slot = 2", "slot = 64", 1);
    let d = diags(&src);
    let rules: Vec<&str> = d.iter().map(|x| x.rule).collect();
    assert_eq!(rules, ["V-SUP", "V-SLOT"], "{d:#?}");
    assert!(d.windows(2).all(|w| w[0].line <= w[1].line));
}

#[test]
fn slab_needs_differ_by_granule() {
    let d = diags(&ex("role = \"terminal\"\nslab_granules = 16", "role = \"terminal\"\nslab_granules = 13"));
    let slab: Vec<String> = d.iter().filter(|x| x.rule == "V-SLAB").map(|x| x.message.clone()).collect();
    assert_eq!(slab, ["service \"terminal\": needs 14 granules at 4 KiB, slab has 13"]);
}

const NOVAULT: Features = Features { vault: false, vault_ed25519: false, console_input: true, terminal: true };
const VAULT_ONLY: Features = Features { vault: true, vault_ed25519: false, console_input: true, terminal: true };

// 볼트 서비스의 조건이 vault와 다르면 부팅 전에 빌드가 막혀야 함
fn vault_when_rejected(src: &str, features: &[Features]) {
    for &f in features {
        let d = generate(src, f).expect_err("must be rejected at build time");
        let hit = d.iter().any(|x| {
            x.rule == "V-WHEN" && x.message.starts_with("vault service needs when = \"vault\" exactly")
        });
        assert!(hit, "{f:?}: {d:#?}");
    }
}

#[test]
fn vault_service_and_shared_without_when_rejected() {
    let src = EXAMPLE.replace("when = \"vault\"\n", "");
    assert!(!src.contains("when"));
    vault_when_rejected(&src, &[NOVAULT, Features::default(), ALL]);
}

#[test]
fn vault_service_and_shared_without_when_terminal_keeps_its_own() {
    let src = EXAMPLE
        .replace("kind = \"endpoint\"\nwhen = \"vault\"\n", "kind = \"endpoint\"\n")
        .replace("kind = \"frame\"\nwhen = \"vault\"\n", "kind = \"frame\"\n")
        .replace("role = \"vault\"\nwhen = \"vault\"\n", "role = \"vault\"\n");
    assert_eq!(src.matches("when = \"vault\"").count(), 2);
    vault_when_rejected(&src, &[NOVAULT, ALL]);
}

#[test]
fn vault_service_under_narrower_when_rejected() {
    let src = EXAMPLE.replace("when = \"vault\"", "when = \"vault-ed25519\"");
    vault_when_rejected(&src, &[VAULT_ONLY, ALL]);
    let src = EXAMPLE.replace("role = \"vault\"\nwhen = \"vault\"", "role = \"vault\"\nwhen = [\"vault\", \"terminal\"]");
    vault_when_rejected(&src, &[VAULT_ONLY, ALL]);
}

#[test]
fn example_has_the_vault_exactly_with_the_feature() {
    for bits in COMBOS {
        let out = generate(EXAMPLE, feats(bits)).unwrap();
        assert_eq!(out.contains("k0_plan::Role::Vault"), bits & 1 != 0, "features {bits:#x}");
    }
}
