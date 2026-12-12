use super::EXAMPLE;
use crate::MAX_INPUT;
use crate::parse::{Item, Table, parse};

fn get<'a>(t: &'a Table, k: &str) -> &'a Item {
    &t.get(k).unwrap_or_else(|| panic!("no key {k}")).0
}

fn tables<'a>(t: &'a Table, k: &str) -> &'a [Table] {
    match get(t, k) {
        Item::Tables(v) => v,
        other => panic!("{k} is {other:?}"),
    }
}

#[test]
fn accepts_example() {
    let t = parse(EXAMPLE).unwrap();
    let names: Vec<&Item> = tables(&t, "shared").iter().map(|s| get(s, "name")).collect();
    let want = ["vault-ep", "op-resp", "admin-req"].map(|n| Item::Str(n.into()));
    assert_eq!(names, want.iter().collect::<Vec<_>>());
    assert_eq!(get(&t, "version"), &Item::Int(1));
}

#[test]
fn integers() {
    let t = parse("a = 0xAD_00ff\nb = 1_000\nc = 0\nd = 0x0\ne = 18446744073709551615\n").unwrap();
    assert_eq!(get(&t, "a"), &Item::Int(0xad00ff));
    assert_eq!(get(&t, "b"), &Item::Int(1000));
    assert_eq!(get(&t, "c"), &Item::Int(0));
    assert_eq!(get(&t, "d"), &Item::Int(0));
    assert_eq!(get(&t, "e"), &Item::Int(u64::MAX));
}

#[test]
fn crlf_lines() {
    let t = parse("a = 1\r\n# c\r\n[t]\r\nb = \"x\"\r\n").unwrap();
    match get(&t, "t") {
        Item::Table(x) => assert_eq!(x.get("b"), Some((&Item::Str("x".into()), 4))),
        other => panic!("{other:?}"),
    }
}

#[test]
fn comments_after_values() {
    let t = parse("a = 1 # c\nb = \"#x\"\t#d\n[t] # h\n[[u]]   # k\n").unwrap();
    assert_eq!(get(&t, "b"), &Item::Str("#x".into()));
    assert!(matches!(get(&t, "u"), Item::Tables(v) if v.len() == 1));
}

#[test]
fn multiline_arrays() {
    let t = parse("a = [\n  1, # one\n  0x2,\n]\nb = []\nc = [\"x\", \"y\",]\nd = 7\n").unwrap();
    assert_eq!(get(&t, "a"), &Item::IntArray(vec![1, 2]));
    assert_eq!(get(&t, "b"), &Item::IntArray(vec![]));
    assert_eq!(get(&t, "c"), &Item::StrArray(vec!["x".into(), "y".into()]));
    assert_eq!(t.get("d").map(|x| x.1), Some(7));
}

#[test]
fn sub_tables_attach_to_last_element() {
    let src = "[[s]]\nn = 1\n[[s.g]]\nk = 1\n[[s]]\nn = 2\n[[s.g]]\nk = 2\n[[s.g]]\nk = 3\n[s.m]\nz = 1\n";
    let t = parse(src).unwrap();
    let s = tables(&t, "s");
    assert_eq!(s.len(), 2);
    assert_eq!(tables(&s[0], "g").len(), 1);
    let g: Vec<&Item> = tables(&s[1], "g").iter().map(|x| get(x, "k")).collect();
    assert_eq!(g, vec![&Item::Int(2), &Item::Int(3)]);
    assert!(matches!(get(&s[1], "m"), Item::Table(_)));
    assert_eq!(s[1].line, 5);
}

#[test]
fn document_order_kept() {
    let t = parse("z = 1\na = 2\nm = 3\n").unwrap();
    let keys: Vec<&str> = t.entries.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(keys, ["z", "a", "m"]);
}

#[test]
fn escapes_and_comments() {
    let t = parse("# 한국어 주석\na = \"q\\\"b\\\\\" # 끝\n").unwrap();
    assert_eq!(get(&t, "a"), &Item::Str("q\"b\\".into()));
}

#[test]
fn no_trailing_newline_and_spacing() {
    let t = parse("\t a\t=\t\"x\"\t").unwrap();
    assert_eq!(get(&t, "a"), &Item::Str("x".into()));
    assert!(parse("").unwrap().entries.is_empty());
}

#[test]
fn size_limit() {
    let big = "#".repeat(MAX_INPUT + 1);
    assert_eq!(parse(&big).unwrap_err().rule, "P-SIZE");
    assert!(parse(&big[..MAX_INPUT]).is_ok());
}

macro_rules! reject {
    ($($name:ident: $src:expr => $rule:literal @ $line:literal;)*) => {
        $(
            #[test]
            fn $name() {
                let d = parse($src).unwrap_err();
                assert_eq!((d.rule, d.line), ($rule, $line), "{d}");
            }
        )*
    };
}

reject! {
    rej_float: "x = 0\na = 1.5" => "P-INT" @ 2;
    rej_exponent: "x = 0\na = 1e3" => "P-INT" @ 2;
    rej_plus: "x = 0\na = +1" => "P-INT" @ 2;
    rej_minus: "x = 0\na = -1" => "P-INT" @ 2;
    rej_leading_zero: "x = 0\na = 01" => "P-INT" @ 2;
    rej_octal: "x = 0\na = 0o7" => "P-INT" @ 2;
    rej_binary: "x = 0\na = 0b1" => "P-INT" @ 2;
    rej_underscore_start: "x = 0\na = 0x_1" => "P-INT" @ 2;
    rej_underscore_end: "x = 0\na = 1_" => "P-INT" @ 2;
    rej_underscore_double: "x = 0\na = 1__0" => "P-INT" @ 2;
    rej_upper_x: "x = 0\na = 0X1" => "P-INT" @ 2;
    rej_overflow_dec: "x = 0\na = 18446744073709551616" => "P-INT" @ 2;
    rej_overflow_hex: "x = 0\na = 0x1_0000_0000_0000_0000" => "P-INT" @ 2;
    rej_date: "x = 0\na = 1979-05-27" => "P-INT" @ 2;
    rej_time: "x = 0\na = 07:32:00" => "P-INT" @ 2;
    rej_inf: "x = 0\na = inf" => "P-SYNTAX" @ 2;
    rej_literal_string: "x = 0\na = 'x'" => "P-STRING" @ 2;
    rej_multiline_string: "x = 0\na = \"\"\"x\"\"\"" => "P-STRING" @ 2;
    rej_escape_n: "x = 0\na = \"\\n\"" => "P-STRING" @ 2;
    rej_escape_u: "x = 0\na = \"\\u0041\"" => "P-STRING" @ 2;
    rej_tab_in_string: "x = 0\na = \"\tx\"" => "P-STRING" @ 2;
    rej_non_ascii_string: "x = 0\na = \"\u{e9}\"" => "P-STRING" @ 2;
    rej_unterminated: "x = 0\na = \"x\nb = 1" => "P-STRING" @ 2;
    rej_inline_table: "x = 0\na = { b = 1 }" => "P-SYNTAX" @ 2;
    rej_dotted_key: "x = 0\na.b = 1" => "P-SYNTAX" @ 2;
    rej_quoted_key: "x = 0\n\"a\" = 1" => "P-SYNTAX" @ 2;
    rej_empty_key: "x = 0\n= 1" => "P-SYNTAX" @ 2;
    rej_missing_value: "x = 0\na =\n" => "P-SYNTAX" @ 2;
    rej_mixed_array: "x = 0\na = [\n1,\n\"x\"]" => "P-SYNTAX" @ 4;
    rej_nested_array: "x = 0\na = [[1]]" => "P-SYNTAX" @ 2;
    rej_bool_array: "x = 0\na = [true]" => "P-SYNTAX" @ 2;
    rej_missing_comma: "x = 0\na = [1 2]" => "P-SYNTAX" @ 2;
    rej_unclosed_array: "x = 0\na = [1,\n" => "P-SYNTAX" @ 3;
    rej_duplicate_key: "x = 0\na = 1\na = 2" => "P-DUP" @ 3;
    rej_key_then_table: "x = 0\na = 1\n[a]" => "P-DUP" @ 3;
    rej_reopen_table: "x = 0\n[t]\n[t]" => "P-TABLE" @ 3;
    rej_table_then_array: "x = 0\n[t]\n[[t]]" => "P-TABLE" @ 3;
    rej_array_then_table: "x = 0\n[[t]]\n[t]" => "P-TABLE" @ 3;
    rej_child_before_parent: "x = 0\n[[a.b]]" => "P-TABLE" @ 2;
    rej_three_parts: "x = 0\n[a]\n[a.b.c]" => "P-TABLE" @ 3;
    rej_space_in_path: "x = 0\n[a . b]" => "P-SYNTAX" @ 2;
    rej_split_brackets: "x = 0\n[[a] ]" => "P-SYNTAX" @ 2;
    rej_trailing_value: "x = 0\na = 1 2" => "P-SYNTAX" @ 2;
    rej_lone_cr: "x = 0\na = 1\rb = 2" => "P-SYNTAX" @ 2;
    rej_non_ascii_key: "x = 0\n\u{e9} = 1" => "P-SYNTAX" @ 2;
    rej_control_in_comment: "x = 0\n# a\u{1}" => "P-SYNTAX" @ 2;
    rej_bom: "\u{feff}x = 0" => "P-SYNTAX" @ 1;
}
