use super::{EXAMPLE, TERMINAL_ONLY, feats};
use crate::needs::{NEEDS, VAULT};
use crate::{COMBOS, Diag, generate};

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
    let d = rejected(&src, VAULT_TERMINAL);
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
