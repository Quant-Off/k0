use super::sweep::wiring;
use super::{EXAMPLE, TERMINAL_ONLY, feats};
use crate::needs::{MODES, NEEDS, OBJECTS, VAULT};
use crate::schema::{Kind, Role};
use crate::{COMBOS, Diag, generate, parse, schema};

/// 볼트와 터미널이 켜진 기능 비트
const VAULT_TERMINAL: u8 = 1 | 4 | 8;
/// 터미널만 켜진 기능 비트
const TERMINAL: u8 = 4 | 8;

/// 저장소의 루트 태스크가 실제로 쓰는 구성 파일
const SHIPPED: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../root-task/src/system.toml"));
/// 루트 태스크에서 계획 표를 읽는 유일한 파일
const SERVICE_RS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../root-task/src/service.rs"));

fn rejected(src: &str, bits: u8) -> Vec<Diag> {
    let d = generate(src, feats(bits)).expect_err("must be rejected");
    for x in &d {
        assert_eq!(x.rule, "V-NEED", "{x}");
    }
    d
}

/// 켜진 기능과 무관하게 `V-EXTRA`로 막혀야 하고, 다른 규칙은 걸리지 않아야 함
///
/// `want`는 진단마다 가리켜야 할 줄의 내용, 그 내용이 몇 번째로 나온 것인지, 메시지의 일부
fn extra(src: &str, want: &[(&str, usize, &str)]) {
    for bits in COMBOS {
        extra_in(src, bits, want);
    }
}

fn extra_in(src: &str, bits: u8, want: &[(&str, usize, &str)]) {
    let d = generate(src, feats(bits)).expect_err("must be rejected");
    assert_eq!(d.len(), want.len(), "features {bits:#x}: {d:#?}");
    for (x, (text, nth, part)) in d.iter().zip(want) {
        assert_eq!(x.rule, "V-EXTRA", "features {bits:#x}: {x}");
        assert_eq!(x.line, line_of(src, text, *nth), "features {bits:#x}: {x}");
        assert!(x.message.contains(part), "{part:?} not in {x}");
    }
}

fn once(from: &str, to: &str) -> String {
    assert_eq!(EXAMPLE.matches(from).count(), 1, "not unique: {from}");
    EXAMPLE.replacen(from, to, 1)
}

fn missing(d: &[Diag]) -> Vec<String> {
    let mut v: Vec<String> = d
        .iter()
        .filter_map(|x| {
            let start = x.message.find("(constant ")? + "(constant ".len();
            let end = x.message[start..].find(')')? + start;
            Some(x.message[start..end].to_string())
        })
        .collect();
    v.sort();
    v
}

fn line_of(src: &str, text: &str, nth: usize) -> u32 {
    let i = src.lines().enumerate().filter(|(_, l)| *l == text).nth(nth).expect("line present").0;
    u32::try_from(i + 1).expect("small")
}

/// 주석과 문자열 리터럴의 내용을 공백으로 바꿉니다. 위치와 줄바꿈은 그대로 둡니다.
fn blank(src: &str, keep_strings: bool) -> Vec<u8> {
    let mut b = src.as_bytes().to_vec();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                b[i] = b' ';
                i += 1;
            }
        } else if b[i] == b'\'' && b.get(i + 1) == Some(&b'"') && b.get(i + 2) == Some(&b'\'') {
            i += 3;
        } else if b[i] == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                let skip = if b[i] == b'\\' { 2 } else { 1 };
                for _ in 0..skip {
                    if i < b.len() && !keep_strings && b[i] != b'\n' {
                        b[i] = b' ';
                    }
                    i += 1;
                }
            }
            i += 1;
        } else {
            i += 1;
        }
    }
    b
}

/// `#[cfg(feature = "vault")]`가 붙은 항목, 문장, 필드가 차지하는 구간들입니다.
fn vault_regions(code: &[u8], with_strings: &[u8]) -> Vec<(usize, usize)> {
    let attr = b"#[cfg(feature = \"vault\")]";
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = with_strings[from..].windows(attr.len()).position(|w| w == attr) {
        let start = from + at;
        let mut i = start + attr.len();
        let mut depth = 0usize;
        while i < code.len() {
            match code[i] {
                b'{' => depth += 1,
                b'}' => {
                    if depth <= 1 {
                        break;
                    }
                    depth -= 1;
                }
                b';' | b',' if depth == 0 => break,
                _ => {}
            }
            i += 1;
        }
        out.push((start, i));
        from = start + attr.len();
    }
    out
}

/// 루트 태스크가 `plan::` 아래에서 읽는 이름과, 각 자리가 볼트 기능 아래인지를 모읍니다.
///
/// `plan` 모듈은 `plan::이름` 꼴로만 읽어야 합니다. 그 밖의 꼴(`use plan::{..}`,
/// 별칭, `plan::*`, 매크로로 만든 이름, `plan :: 이름`)은 이 시험이 볼 수 없으므로
/// 실패로 다룹니다.
fn reads(src: &str) -> (Vec<(String, bool)>, usize) {
    let code = blank(src, false);
    let with_strings = blank(src, true);
    let regions = vault_regions(&code, &with_strings);
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out = Vec::new();
    let mut mods = 0;
    let mut i = 0;
    while let Some(at) = code[i..].windows(4).position(|w| w == b"plan") {
        let start = i + at;
        let end = start + 4;
        i = end;
        if (start > 0 && ident(code[start - 1])) || code.get(end).copied().is_some_and(ident) {
            continue;
        }
        let before = String::from_utf8_lossy(&code[start.saturating_sub(4)..start]).to_string();
        if before.ends_with("mod ") {
            mods += 1;
            continue;
        }
        if before.ends_with("fn ") || code.get(end) == Some(&b'(') {
            continue;
        }
        let after = &code[end..];
        assert!(after.starts_with(b"::"), "plan read in an unsupported form near byte {start}");
        let rest = &after[2..];
        let len = rest.iter().take_while(|c| ident(**c)).count();
        assert!(len > 0, "plan:: followed by something other than a name near byte {start}");
        let name = String::from_utf8_lossy(&rest[..len]).to_string();
        let gated = regions.iter().any(|(a, b)| *a < start && start < *b);
        out.push((name, gated));
    }
    (out, mods)
}

#[test]
fn list_matches_what_the_root_task_reads() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../root-task/src");
    // 다른 파일은 계획 표를 읽지 않아야 함(service.rs만 터미널 기능 아래에서 컴파일됨)
    let mut stack = vec![std::path::PathBuf::from(dir)];
    while let Some(p) = stack.pop() {
        for e in std::fs::read_dir(&p).expect("read dir") {
            let path = e.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|x| x == "rs") && !path.ends_with("service.rs") {
                let text = std::fs::read_to_string(&path).expect("read");
                assert_eq!(reads(&text), (Vec::new(), 0), "{} uses the plan", path.display());
            }
        }
    }
    let (found, mods) = reads(SERVICE_RS);
    assert_eq!(mods, 1, "the plan module must be declared exactly once");
    let mut names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).filter(|n| *n != "PLAN").collect();
    names.sort_unstable();
    names.dedup();
    let mut listed: Vec<&str> = NEEDS.iter().map(|n| n.name).collect();
    listed.sort_unstable();
    assert_eq!(names, listed);
    // 이름마다 붙은 기능 조건이 그 이름을 읽는 자리의 cfg와 같아야 함
    for n in &NEEDS {
        for (name, gated) in found.iter().filter(|(x, _)| x == n.name) {
            assert_eq!(*gated, n.req & VAULT != 0, "{name}: cfg and the list disagree");
        }
    }
}

#[test]
fn reader_sees_unsupported_forms() {
    for bad in [
        "mod plan {}\nuse plan::{A};",
        "mod plan {}\nuse self::plan as p;",
        "mod plan {}\nuse plan::*;",
        "mod plan {}\nconst X: u64 = plan :: A;",
        "mod plan {}\nmacro_rules! m { ($n:ident) => { plan::$n } }",
    ] {
        assert!(std::panic::catch_unwind(|| reads(bad)).is_err(), "accepted: {bad}");
    }
    let (ok, _) = reads("mod plan {}\n#[cfg(feature = \"vault\")]\nconst _: () = { let _ = plan::A; };\nconst B: u64 = plan::B; // plan::C\nconst S: &str = \"plan::D\";\n");
    assert_eq!(ok, [("A".to_string(), true), ("B".to_string(), false)]);
}

#[test]
fn shipped_config_is_the_fixture_and_passes_every_combination() {
    assert_eq!(SHIPPED, EXAMPLE, "update tests/fixtures/system.toml and the goldens with the shipped file");
    for bits in COMBOS {
        assert!(generate(SHIPPED, feats(bits)).is_ok(), "features {bits:#x}");
    }
}

#[test]
fn terminal_only_stops_a_vault_image_at_the_config() {
    let d = rejected(TERMINAL_ONLY, VAULT_TERMINAL);
    let mut want: Vec<String> = NEEDS.iter().filter(|n| n.req & VAULT != 0).map(|n| n.name.to_string()).collect();
    want.sort();
    assert_eq!(missing(&d), want);
    // 터미널 서비스에 딸린 것은 그 서비스의 표 머리 줄을, 서비스가 없는 것은 1번 줄을 가리킴
    let terminal = line_of(TERMINAL_ONLY, "[[service]]", 0);
    for x in &d {
        let want = if x.message.contains("TERMINAL_") { terminal } else { 1 };
        assert_eq!(x.line, want, "{x}");
        assert!(x.message.ends_with("(features: vault console-input terminal)"), "{x}");
    }
}

#[test]
fn terminal_only_is_accepted_without_the_vault() {
    for bits in COMBOS.iter().copied().filter(|b| b & VAULT == 0) {
        assert!(generate(TERMINAL_ONLY, feats(bits)).is_ok(), "features {bits:#x}");
    }
}

#[test]
fn renamed_terminal_points_at_the_terminal_role() {
    let src = EXAMPLE.replacen("name = \"terminal\"", "name = \"operator\"", 1);
    let d = rejected(&src, TERMINAL);
    assert_eq!(missing(&d), ["TERMINAL_GRANT_CONSOLE_SLOT", "TERMINAL_STACK_SIZE", "TERMINAL_STACK_VA"]);
    let header = line_of(&src, "name = \"operator\"", 0) - 1;
    assert!(d.iter().all(|x| x.line == header), "{d:#?}");
    // 터미널 코드가 컴파일되지 않는 조합에서는 상관없음
    assert!(generate(&src, feats(0)).is_ok());
}

#[test]
fn renamed_endpoint_points_at_the_shared_table() {
    let src = EXAMPLE.replace("\"vault-ep\"", "\"vault-port\"");
    let all = generate(&src, feats(VAULT_TERMINAL)).expect_err("must be rejected");
    let (d, more): (Vec<Diag>, Vec<Diag>) = all.into_iter().partition(|x| x.rule == "V-NEED");
    // 새 이름은 배선에 없으므로 그 이름의 선언과 그것을 쓰는 grant 둘도 알림
    assert_eq!(more.len(), 3, "{more:#?}");
    assert!(more.iter().all(|x| x.rule == "V-EXTRA" && x.message.contains("vault-port")), "{more:#?}");
    let badge = d.iter().find(|x| x.message.contains("VAULT_EP_ROOT_BADGE_0")).expect("badge need");
    assert_eq!(badge.line, line_of(&src, "[[shared]]", 0));
}

#[test]
fn pinned_value_is_reported_at_its_key() {
    let src = EXAMPLE.replacen("slot = 1\nfrom = \"console\"", "slot = 3\nfrom = \"console\"", 1);
    let d = rejected(&src, TERMINAL);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].line, line_of(&src, "slot = 3", 0));
    assert!(d[0].message.starts_with("the root task needs TERMINAL_GRANT_CONSOLE_SLOT = 1, found 3"), "{}", d[0]);

    let src = EXAMPLE.replacen("va = 0x54_0000", "va = 0x55_0000", 1);
    let d = rejected(&src, VAULT_TERMINAL);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert!(d[0].message.starts_with("the root task needs VAULT_MAP_ADMIN_REQ_VA = 0x540000, found 0x550000"));
    // 볼트가 없는 이미지에서는 그 값을 읽지 않음
    assert!(generate(&src, feats(TERMINAL)).is_ok());
}

#[test]
fn rights_and_access_the_tasks_rely_on() {
    // 콘솔을 쓰기만 하는 터미널은 입력을 읽지 못함
    let src = EXAMPLE.replacen("rights = \"RW\"", "rights = \"W\"", 1);
    let d = rejected(&src, TERMINAL);
    assert!(d[0].message.contains("rights = \"RW\" for the grant from \"console\""), "{}", d[0]);
    assert_eq!(d[0].line, line_of(&src, "rights = \"W\"", 0));

    // 응답 프레임의 쓰는 쪽을 볼트에서 터미널로 바꾼 구성
    let src = EXAMPLE
        .replacen("access = \"ro\"\nwhen = \"vault\"", "access = \"rw\"\nwhen = \"vault\"", 1)
        .replacen("frame = \"op-resp\"\nva = 0x59_0000\naccess = \"rw\"", "frame = \"op-resp\"\nva = 0x59_0000\naccess = \"ro\"", 1)
        .replacen("wipe_after = \"vault\"", "wipe_after = \"terminal\"", 1);
    let d = rejected(&src, VAULT_TERMINAL);
    assert_eq!(d.len(), 2, "{d:#?}");
    assert!(d.iter().all(|x| x.message.contains("access = ")), "{d:#?}");
}

#[test]
fn swapped_names_are_reported_by_role() {
    let src = EXAMPLE
        .replacen("name = \"terminal\"", "name = \"tmp\"", 1)
        .replacen("name = \"vault\"", "name = \"terminal\"", 1)
        .replacen("name = \"tmp\"", "name = \"vault\"", 1)
        .replacen("wipe_after = \"vault\"", "wipe_after = \"terminal\"", 1);
    let d = rejected(&src, VAULT_TERMINAL);
    let roles: Vec<&Diag> = d.iter().filter(|x| x.message.contains("found role")).collect();
    assert_eq!(roles.len(), 2, "{d:#?}");
    // 볼트가 없는 이미지에서는 "vault"라는 이름을 읽지 않으므로 역할 진단이 없음
    let d = rejected(&src, TERMINAL);
    assert!(d.iter().all(|x| !x.message.contains("found role")), "{d:#?}");
}

#[test]
fn lists_are_exactly_the_shipped_wiring() {
    let doc = schema::check(&parse(SHIPPED).expect("parses")).ok().expect("schema");
    let mut found: Vec<(&str, bool, &str, &str, bool)> = Vec::new();
    for s in &doc.services {
        let role = if s.role.v == Role::Vault { "vault" } else { "terminal" };
        found.extend(s.grants.iter().map(|g| (role, true, g.from.v.as_str(), g.rights.v.as_str(), g.req & VAULT != 0)));
        found.extend(s.maps.iter().map(|m| (role, false, m.frame.v.as_str(), m.access.v.as_str(), m.req & VAULT != 0)));
    }
    found.sort_unstable();
    let mut listed: Vec<_> = MODES.iter().map(|m| (m.service, m.grant, m.item, m.want, m.req & VAULT != 0)).collect();
    listed.sort_unstable();
    assert_eq!(found, listed);

    let mut found: Vec<(&str, bool, usize, bool)> = doc
        .shared
        .iter()
        .map(|s| {
            assert_eq!(s.req, VAULT, "{}", s.name.v);
            let badges = s.root_badges.as_ref().map_or(0, |b| b.v.len());
            (s.name.v.as_str(), s.kind.v == Kind::Frame, badges, s.root_va.is_some())
        })
        .collect();
    found.sort_unstable();
    let mut listed: Vec<_> =
        OBJECTS.iter().map(|o| (o.name, o.kind == Kind::Frame, o.root_badges, o.root_va)).collect();
    listed.sort_unstable();
    assert_eq!(found, listed);
}

#[test]
fn a_grant_or_map_beyond_the_role_is_rejected_in_every_build() {
    // 격리 규칙은 모두 지키는 구성으로, 전에는 빌드되고 부팅까지 되던 것들임
    let console = format!("{EXAMPLE}\n[[service.grant]]\nslot = 2\nfrom = \"console\"\nrights = \"W\"\n");
    extra(&console, &[("from = \"console\"", 1, "service \"vault\": grant from \"console\" is not in the wiring of schema 1 for role vault")]);

    let own = "[[service.map]]\nframe = \"op-resp\"\nva = 0x5C_0000\naccess = \"ro\"\nwhen = \"vault\"\n";
    let more = "\n[[service.map]]\nframe = \"admin-req\"\nva = 0x58_0000\naccess = \"ro\"\nwhen = \"vault\"\n";
    let peek = once(own, &format!("{own}{more}"));
    extra(&peek, &[("frame = \"admin-req\"", 0, "service \"terminal\": map of \"admin-req\" is not in the wiring of schema 1 for role terminal")]);
}

#[test]
fn a_condition_does_not_hide_an_extra_item() {
    let src = format!(
        "{EXAMPLE}\n[[service.grant]]\nslot = 2\nfrom = \"console\"\nrights = \"W\"\nwhen = \"vault-ed25519\"\n"
    );
    extra(&src, &[("from = \"console\"", 1, "grant from \"console\"")]);
}

#[test]
fn shared_objects_beyond_the_wiring_are_rejected() {
    let at = "[[service]]\nname = \"terminal\"";
    // 아무도 쓰지 않는 엔드포인트와, 루트만 배지를 가진 엔드포인트
    let idle = once(at, &format!("[[shared]]\nname = \"idle\"\nkind = \"endpoint\"\n\n{at}"));
    extra(&idle, &[("name = \"idle\"", 0, "shared \"idle\" of kind endpoint is not in the wiring of schema 1")]);
    let rooted = once(at, &format!("[[shared]]\nname = \"idle\"\nkind = \"endpoint\"\nroot_badges = [7]\n\n{at}"));
    extra(&rooted, &[("name = \"idle\"", 0, "shared \"idle\" of kind endpoint")]);

    // 두 서비스 사이에 통로를 하나 더 만드는 구성
    let side = once(at, &format!("[[shared]]\nname = \"side\"\nkind = \"frame\"\nwhen = \"vault\"\n\n{at}"));
    let side = side.replacen(
        "[[service]]\nname = \"vault\"",
        "[[service.map]]\nframe = \"side\"\nva = 0x58_0000\naccess = \"rw\"\nwhen = \"vault\"\n\n[[service]]\nname = \"vault\"",
        1,
    );
    let side = format!("{side}\n[[service.map]]\nframe = \"side\"\nva = 0x58_0000\naccess = \"ro\"\n");
    extra(
        &side,
        &[
            ("name = \"side\"", 0, "shared \"side\" of kind frame"),
            ("frame = \"side\"", 0, "\"terminal\": map of \"side\""),
            ("frame = \"side\"", 1, "\"vault\": map of \"side\""),
        ],
    );

    let badge = once("root_badges = [0xAD_0000_0000_0000]", "root_badges = [0xAD_0000_0000_0000, 7]");
    let line = "root_badges = [0xAD_0000_0000_0000, 7]";
    extra(&badge, &[(line, 0, "shared \"vault-ep\" has 2 root badges, schema 1 allows 1")]);

    // 값도 틀리고 수도 많으면 같은 줄에 둘 다 알림
    let both = once("root_badges = [0xAD_0000_0000_0000]", "root_badges = [7, 0xAD_0000_0000_0000]");
    let d = generate(&both, feats(VAULT_TERMINAL)).expect_err("must be rejected");
    let rules: Vec<(u32, &str)> = d.iter().map(|x| (x.line, x.rule)).collect();
    let at = line_of(&both, "root_badges = [7, 0xAD_0000_0000_0000]", 0);
    assert_eq!(rules, [(at, "V-EXTRA"), (at, "V-NEED")], "{d:#?}");
}

#[test]
fn a_listed_name_of_another_kind_is_not_the_listed_object() {
    let src = format!("{TERMINAL_ONLY}\n[[shared]]\nname = \"op-resp\"\nkind = \"endpoint\"\n");
    let d = generate(&src, feats(TERMINAL)).expect_err("must be rejected");
    assert_eq!(d.len(), 1, "{d:#?}");
    assert!(d[0].message.starts_with("shared \"op-resp\" of kind endpoint is not in the wiring"), "{}", d[0]);
}

#[test]
fn stronger_access_is_rejected_without_the_terminal_too() {
    // 응답 프레임의 쓰는 쪽을 터미널로 바꾼 구성, 터미널이 없는 빌드에서는 V-NEED가 보지 않음
    let src = once("access = \"ro\"\nwhen = \"vault\"", "access = \"rw\"\nwhen = \"vault\"")
        .replacen("frame = \"op-resp\"\nva = 0x59_0000\naccess = \"rw\"", "frame = \"op-resp\"\nva = 0x59_0000\naccess = \"ro\"", 1)
        .replacen("wipe_after = \"vault\"", "wipe_after = \"terminal\"", 1);
    for bits in [0, 1] {
        extra_in(&src, bits, &[("access = \"rw\"", 0, "has access \"rw\", schema 1 allows \"ro\"")]);
    }

    // 루트가 응답 프레임에 쓰는 구성
    let src = once("wipe_after = \"vault\"\nwipe_va = 0x201E_4000", "root_va = 0x201E_4000")
        .replacen("frame = \"op-resp\"\nva = 0x59_0000\naccess = \"rw\"", "frame = \"op-resp\"\nva = 0x59_0000\naccess = \"ro\"", 1);
    extra_in(&src, 0, &[("root_va = 0x201E_4000", 0, "shared \"op-resp\" has root_va")]);

    // 터미널이 볼트의 엔드포인트에서 받는 구성
    let src = once("rights = \"W\"\nbadge = 0x0E_0000_0000_0000", "rights = \"R\"")
        .replacen("slot = 1\nfrom = \"vault-ep\"\nrights = \"R\"", "slot = 1\nfrom = \"vault-ep\"\nrights = \"W\"\nbadge = 5", 1);
    extra_in(
        &src,
        0,
        &[
            ("rights = \"R\"", 0, "has rights \"R\", schema 1 allows \"W\""),
            ("rights = \"W\"", 0, "has rights \"W\", schema 1 allows \"R\""),
        ],
    );
}

#[test]
fn vault_items_stay_out_of_images_without_the_vault() {
    // 받는 쪽이 없는 엔드포인트의 송신 권한을 볼트 없는 이미지의 터미널에 남기는 구성
    // 조건을 지운 것과 볼트가 아닌 다른 기능을 적은 것을 모두 봄
    let shared = "kind = \"endpoint\"\nwhen = \"vault\"\n";
    let grant = "badge = 0x0E_0000_0000_0000\nwhen = \"vault\"\n";
    for when in ["", "when = \"terminal\"\n", "when = \"console-input\"\n"] {
        let src = once(shared, &format!("kind = \"endpoint\"\n{when}"))
            .replacen(grant, &format!("badge = 0x0E_0000_0000_0000\n{when}"), 1)
            .replacen("from = \"vault-ep\"\nrights = \"R\"\n", &format!("from = \"vault-ep\"\nrights = \"R\"\n{when}"), 1);
        extra(
            &src,
            &[
                ("name = \"vault-ep\"", 0, "shared \"vault-ep\" belongs only in images with the vault"),
                ("from = \"vault-ep\"", 0, "grant from \"vault-ep\" belongs only in images with the vault"),
            ],
        );
    }
}

#[test]
fn a_right_with_a_need_is_not_reported_twice() {
    let src = once("access = \"ro\"\nwhen = \"vault\"", "access = \"rw\"\nwhen = \"vault\"")
        .replacen("frame = \"op-resp\"\nva = 0x59_0000\naccess = \"rw\"", "frame = \"op-resp\"\nva = 0x59_0000\naccess = \"ro\"", 1)
        .replacen("wipe_after = \"vault\"", "wipe_after = \"terminal\"", 1);
    assert_eq!(rejected(&src, VAULT_TERMINAL).len(), 2);
}

#[test]
fn the_four_free_values_can_still_change() {
    let src = once("backoff_polls = [1, 4, 16]", "backoff_polls = [2, 8]")
        .replacen("period_ticks = 2", "period_ticks = 5", 1)
        .replacen("poll_wait_ticks = 1", "poll_wait_ticks = 3", 1)
        .replace("slab_granules = 16", "slab_granules = 20");
    for bits in COMBOS {
        let out = generate(&src, feats(bits)).expect("accepted");
        assert!(out.contains("period_ticks: 5,") && out.contains("poll_wait_ticks: 3,") && out.contains("slab_granules: 20,"));
        assert!(out.contains("backoff: k0_plan::List::new([2, 8], 0),"));
    }
}

#[test]
fn a_wrong_badge_is_reported_at_its_key() {
    let src = once("badge = 0x0E_0000_0000_0000", "badge = 5");
    let d = rejected(&src, VAULT_TERMINAL);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].line, line_of(&src, "badge = 5", 0));
}

#[test]
fn the_order_of_items_can_change() {
    // 공유 오브젝트, 터미널의 grant, 볼트의 map 순서를 뒤집은 구성
    let split = |s: &str, at: &str| -> Vec<String> { s.split(at).skip(1).map(|x| format!("{at}{x}")).collect() };
    let turned = |s: &str, at: &str| {
        let mut parts = split(s, at);
        let head = s[..s.len() - parts.iter().map(String::len).sum::<usize>()].to_string();
        parts.reverse();
        head + &parts.concat()
    };
    let services = split(EXAMPLE, "[[service]]");
    let top = &EXAMPLE[..EXAMPLE.len() - services.iter().map(String::len).sum::<usize>()];
    let (own, map) = services[0].split_at(services[0].find("[[service.map]]").expect("map"));
    let src = format!(
        "{}\n{}\n{map}\n{}\n",
        turned(top, "[[shared]]"),
        turned(own, "[[service.grant]]"),
        turned(&services[1], "[[service.map]]"),
    );
    assert!(src.find("\"admin-req\"") < src.find("\"vault-ep\""), "{src}");
    for bits in COMBOS {
        let out = generate(&src, feats(bits)).expect("accepted");
        let shipped = generate(EXAMPLE, feats(bits)).expect("accepted");
        assert_eq!(wiring(&out), wiring(&shipped), "features {bits:#x}");
        assert_eq!(out == shipped, bits & VAULT == 0, "features {bits:#x}");
    }
}
