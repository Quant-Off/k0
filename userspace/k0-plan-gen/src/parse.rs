//! system.toml을 읽는 엄격한 TOML 부분 집합 파서입니다.
//!
//! # Features
//! 정수, 문자열, 불, 한 종류 값만 담는 배열, 표와 표 배열만 받습니다. 모르는
//! 문법은 모두 줄 번호가 붙은 오류이고 첫 오류에서 멈춥니다. 해시 맵 없이 문서
//! 순서를 그대로 지키고 재귀는 배열 한 단계뿐입니다.

use crate::{Diag, MAX_INPUT};

/// 파싱한 값 하나입니다. 빈 배열은 `IntArray`로 나옵니다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Int(u64),
    Str(String),
    Bool(bool),
    IntArray(Vec<u64>),
    StrArray(Vec<String>),
    Table(Table),
    Tables(Vec<Table>),
}

/// 표 하나입니다.
///
/// `line`은 표 머리의 줄이고, 항목은 문서 순서로 (키, 값, 키의 줄)을 담습니다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub line: u32,
    pub entries: Vec<(String, Item, u32)>,
}

impl Table {
    /// 키로 값과 그 줄 번호를 찾습니다.
    ///
    /// # Arguments
    /// `key` - 찾을 키
    pub fn get(&self, key: &str) -> Option<(&Item, u32)> {
        self.entries.iter().find(|e| e.0 == key).map(|e| (&e.1, e.2))
    }
}

/// 텍스트 전체를 파싱합니다.
///
/// # Arguments
/// `src` - 입력 텍스트
///
/// # Errors
/// 받지 않는 문법을 만나면 그 줄의 `P-*` 진단 하나를 돌려줍니다.
pub fn parse(src: &str) -> Result<Table, Diag> {
    if src.len() > MAX_INPUT {
        return Err(diag(1, "P-SIZE", format!("file larger than {MAX_INPUT} bytes")));
    }
    let mut c = Cur { b: src.as_bytes(), i: 0, line: 1 };
    let mut root = Table { line: 1, entries: Vec::new() };
    let mut cur: Vec<usize> = Vec::new();
    loop {
        c.ws();
        match c.peek() {
            None => return Ok(root),
            Some(b'\n' | b'\r') => {
                c.newline()?;
                continue;
            }
            Some(b'#') => {}
            Some(b'[') => cur = header(&mut c, &mut root)?,
            Some(ch) if is_key(ch) => keyval(&mut c, &mut root, &cur)?,
            Some(_) => return Err(c.unexpected("a key or a table header")),
        }
        c.end_line()?;
    }
}

fn diag(line: u32, rule: &'static str, message: String) -> Diag {
    Diag { line, rule, message }
}

fn show(b: Option<u8>) -> String {
    match b {
        None => "end of input".into(),
        Some(b'\n' | b'\r') => "end of line".into(),
        Some(b' ' | b'\t') => "whitespace".into(),
        Some(c @ 0x21..=0x7e) => format!("\"{}\"", c as char),
        Some(c) => format!("byte {c:#04x}"),
    }
}

fn is_key(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-'
}

fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'+' | b'.' | b':')
}

fn parse_int(w: &str) -> Option<u64> {
    let (digits, radix) = match w.strip_prefix("0x") {
        Some(h) => (h, 16),
        None if w == "0" => return Some(0),
        None if w.as_bytes().first().is_some_and(|c| (b'1'..=b'9').contains(c)) => (w, 10),
        None => return None,
    };
    if digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') || digits.contains("__")
    {
        return None;
    }
    digits.chars().filter(|&c| c != '_').try_fold(0u64, |v, c| {
        v.checked_mul(u64::from(radix))?.checked_add(u64::from(c.to_digit(radix)?))
    })
}

fn table_at<'t>(mut t: &'t mut Table, path: &[usize]) -> Option<&'t mut Table> {
    for &ix in path {
        t = match &mut t.entries.get_mut(ix)?.1 {
            Item::Table(x) => x,
            Item::Tables(v) => v.last_mut()?,
            _ => return None,
        };
    }
    Some(t)
}

fn keyval(c: &mut Cur, root: &mut Table, cur: &[usize]) -> Result<(), Diag> {
    let line = c.line;
    let key = c.key()?;
    c.ws();
    match c.peek() {
        Some(b'.') => return Err(c.err("P-SYNTAX", "dotted keys are not accepted".into())),
        Some(b'=') => c.i += 1,
        _ => return Err(c.unexpected("\"=\"")),
    }
    c.ws();
    let item = c.value()?;
    let t = table_at(root, cur)
        .ok_or_else(|| diag(line, "P-TABLE", "internal: current table lost".into()))?;
    if let Some((_, first)) = t.get(&key) {
        return Err(diag(line, "P-DUP", format!("key \"{key}\" defined twice (first at line {first})")));
    }
    t.entries.push((key, item, line));
    Ok(())
}

fn header(c: &mut Cur, root: &mut Table) -> Result<Vec<usize>, Diag> {
    let line = c.line;
    let array = c.at(1) == Some(b'[');
    c.i += if array { 2 } else { 1 };
    c.ws();
    let mut parts = vec![c.key()?];
    while c.peek() == Some(b'.') {
        c.i += 1;
        parts.push(c.key()?);
    }
    c.ws();
    let close: &[u8] = if array { b"]]" } else { b"]" };
    if !c.b.get(c.i..).is_some_and(|r| r.starts_with(close)) {
        return Err(c.unexpected(if array { "\"]]\"" } else { "\"]\"" }));
    }
    c.i += close.len();
    let full = parts.join(".");
    if parts.len() > 2 {
        return Err(diag(line, "P-TABLE", format!("table \"{full}\" has more than two parts")));
    }
    let mut path = Vec::new();
    if parts.len() == 2 {
        match root.entries.iter().position(|e| e.0 == parts[0]) {
            Some(ix) if matches!(root.entries[ix].1, Item::Table(_) | Item::Tables(_)) => path.push(ix),
            _ => {
                return Err(diag(
                    line,
                    "P-TABLE",
                    format!("table \"{full}\" has no parent table \"{}\"", parts[0]),
                ));
            }
        }
    }
    let name = parts.pop().unwrap_or_default();
    let parent = table_at(root, &path)
        .ok_or_else(|| diag(line, "P-TABLE", "internal: parent table lost".into()))?;
    let fresh = Table { line, entries: Vec::new() };
    match parent.entries.iter().position(|e| e.0 == name) {
        None => {
            let item = if array { Item::Tables(vec![fresh]) } else { Item::Table(fresh) };
            parent.entries.push((name, item, line));
            path.push(parent.entries.len() - 1);
        }
        Some(ix) => match (&mut parent.entries[ix], array) {
            ((_, Item::Tables(v), _), true) => {
                v.push(fresh);
                path.push(ix);
            }
            ((_, Item::Table(_), _), false) => {
                return Err(diag(line, "P-TABLE", format!("table \"{full}\" reopened")));
            }
            ((_, Item::Table(_), _), true) | ((_, Item::Tables(_), _), false) => {
                return Err(diag(
                    line,
                    "P-TABLE",
                    format!("table \"{full}\" conflicts with array of tables"),
                ));
            }
            ((_, _, first), _) => {
                return Err(diag(
                    line,
                    "P-DUP",
                    format!("key \"{name}\" defined twice (first at line {first})"),
                ));
            }
        },
    }
    Ok(path)
}

enum Elem {
    Int(u64),
    Str(String),
    Bool(bool),
}

struct Cur<'a> {
    b: &'a [u8],
    i: usize,
    line: u32,
}

impl Cur<'_> {
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn at(&self, k: usize) -> Option<u8> {
        self.b.get(self.i.saturating_add(k)).copied()
    }

    fn err(&self, rule: &'static str, message: String) -> Diag {
        diag(self.line, rule, message)
    }

    fn unexpected(&self, what: &str) -> Diag {
        self.err("P-SYNTAX", format!("unexpected {}, expected {what}", show(self.peek())))
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.i += 1;
        }
    }

    fn newline(&mut self) -> Result<bool, Diag> {
        match self.peek() {
            Some(b'\n') => self.i += 1,
            Some(b'\r') if self.at(1) == Some(b'\n') => self.i += 2,
            Some(b'\r') => {
                return Err(self.err("P-SYNTAX", "carriage return without line feed".into()));
            }
            _ => return Ok(false),
        }
        self.line = self.line.saturating_add(1);
        Ok(true)
    }

    fn comment(&mut self) -> Result<(), Diag> {
        self.i += 1;
        while let Some(ch) = self.peek() {
            match ch {
                b'\n' | b'\r' => break,
                b'\t' => {}
                0..=0x1f | 0x7f => {
                    return Err(self.err(
                        "P-SYNTAX",
                        format!("control character {} in comment", show(Some(ch))),
                    ));
                }
                _ => {}
            }
            self.i += 1;
        }
        Ok(())
    }

    fn end_line(&mut self) -> Result<(), Diag> {
        self.ws();
        if self.peek() == Some(b'#') {
            self.comment()?;
        }
        if self.peek().is_none() || self.newline()? {
            Ok(())
        } else {
            Err(self.unexpected("end of line"))
        }
    }

    fn ws_nl(&mut self) -> Result<(), Diag> {
        loop {
            self.ws();
            if self.peek() == Some(b'#') {
                self.comment()?;
            }
            if !self.newline()? {
                return Ok(());
            }
        }
    }

    fn take(&mut self, f: fn(u8) -> bool) -> String {
        let s = self.i;
        while self.peek().is_some_and(f) {
            self.i += 1;
        }
        self.b.get(s..self.i).map(|r| String::from_utf8_lossy(r).into_owned()).unwrap_or_default()
    }

    fn key(&mut self) -> Result<String, Diag> {
        let k = self.take(is_key);
        if k.is_empty() { Err(self.unexpected("a key")) } else { Ok(k) }
    }

    fn string(&mut self) -> Result<String, Diag> {
        if self.at(1) == Some(b'"') && self.at(2) == Some(b'"') {
            return Err(self.err("P-STRING", "string: multi-line strings are not accepted".into()));
        }
        self.i += 1;
        let mut out = String::new();
        loop {
            let why = match self.peek() {
                None | Some(b'\n' | b'\r') => "is not terminated",
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => match self.at(1) {
                    Some(e @ (b'"' | b'\\')) => {
                        out.push(e as char);
                        self.i += 2;
                        continue;
                    }
                    _ => "has an escape other than \\\" and \\\\",
                },
                Some(ch @ 0x20..=0x7e) => {
                    out.push(ch as char);
                    self.i += 1;
                    continue;
                }
                Some(0x80..=0xff) => "has a non-ASCII character",
                Some(_) => "has a control character",
            };
            return Err(self.err("P-STRING", format!("string {why}")));
        }
    }

    fn scalar(&mut self) -> Result<Elem, Diag> {
        match self.peek() {
            Some(b'"') => Ok(Elem::Str(self.string()?)),
            Some(b'\'') => {
                Err(self.err("P-STRING", "string: literal strings are not accepted".into()))
            }
            Some(b'{') => Err(self.err("P-SYNTAX", "inline tables are not accepted".into())),
            Some(ch) if ch.is_ascii_digit() || matches!(ch, b'+' | b'-' | b'.') => {
                let w = self.take(is_word);
                parse_int(&w).map(Elem::Int).ok_or_else(|| {
                    self.err(
                        "P-INT",
                        format!("integer {w} is not a non-negative u64 in the accepted forms"),
                    )
                })
            }
            Some(ch) if ch.is_ascii_alphabetic() => {
                let w = self.take(is_word);
                match w.as_str() {
                    "true" => Ok(Elem::Bool(true)),
                    "false" => Ok(Elem::Bool(false)),
                    _ => Err(self.err(
                        "P-SYNTAX",
                        format!("unexpected word \"{w}\", expected a value"),
                    )),
                }
            }
            _ => Err(self.unexpected("a value")),
        }
    }

    fn value(&mut self) -> Result<Item, Diag> {
        if self.peek() != Some(b'[') {
            return Ok(match self.scalar()? {
                Elem::Int(v) => Item::Int(v),
                Elem::Str(s) => Item::Str(s),
                Elem::Bool(b) => Item::Bool(b),
            });
        }
        self.i += 1;
        let mut ints = Vec::new();
        let mut strs = Vec::new();
        self.ws_nl()?;
        while self.peek() != Some(b']') {
            if self.peek() == Some(b'[') {
                return Err(self.err("P-SYNTAX", "nested arrays are not accepted".into()));
            }
            match self.scalar()? {
                Elem::Int(v) if strs.is_empty() => ints.push(v),
                Elem::Str(s) if ints.is_empty() => strs.push(s),
                Elem::Bool(_) => {
                    return Err(self.err(
                        "P-SYNTAX",
                        "arrays hold only integers or only strings".into(),
                    ));
                }
                _ => return Err(self.err("P-SYNTAX", "array mixes integers and strings".into())),
            }
            self.ws_nl()?;
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                    self.ws_nl()?;
                }
                Some(b']') => {}
                _ => return Err(self.unexpected("\",\" or \"]\"")),
            }
        }
        self.i += 1;
        Ok(if strs.is_empty() { Item::IntArray(ints) } else { Item::StrArray(strs) })
    }
}
