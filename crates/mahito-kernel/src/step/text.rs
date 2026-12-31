//! The text of a STEP file (ISO 10303-21): numbered records of nested values.
//!
//! A file comes from anywhere, so nothing in it is believed. Records are found in one pass and read
//! when they are asked for, and all that reading together is limited: a small file whose records name
//! each other over and over ends in an error too.

use std::cell::Cell;
use std::collections::HashMap;

use crate::solid::{KernelError, Result};

/// How deep values may lie in one another. Real files stay under ten.
const DEEP: usize = 40;
/// The longest file, in bytes.
const LONGEST: usize = 256 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    Text(String),
    /// `.T.` and the like, without the points.
    Word(String),
    Ref(u64),
    List(Vec<Value>),
    /// A value with its type: `LENGTH_MEASURE(25.4)`.
    Typed(String, Vec<Value>),
    /// `$`, `*`, and what no part of a shape is told by.
    Nothing,
}

/// A record: usually one entity, or the parts of one that is of several types at once.
#[derive(Clone, Debug)]
pub struct Record {
    pub id: u64,
    pub parts: Vec<(String, Vec<Value>)>,
}

pub(super) fn broken<T>(what: impl Into<String>) -> Result<T> {
    Err(KernelError::Impossible(what.into()))
}

impl Record {
    /// The type of a simple record. One of several types at once has the first of them.
    pub fn kind(&self) -> &str {
        self.parts.first().map_or("", |(name, _)| name)
    }

    pub fn part(&self, name: &str) -> Option<&[Value]> {
        self.parts.iter().find(|(n, _)| n == name).map(|(_, values)| values.as_slice())
    }

    pub fn is(&self, name: &str) -> bool {
        self.part(name).is_some()
    }

    pub fn wrong<T>(&self) -> Result<T> {
        broken(format!("#{} ({}) is not as it should be.", self.id, self.kind()))
    }

    fn value(&self, i: usize) -> Result<&Value> {
        self.parts.first().and_then(|(_, values)| values.get(i)).map_or_else(|| self.wrong(), Ok)
    }

    pub fn id(&self, i: usize) -> Result<u64> {
        if let Value::Ref(id) = self.value(i)? { Ok(*id) } else { self.wrong() }
    }

    pub fn number(&self, i: usize) -> Result<f64> {
        self.value(i)?.number().map_or_else(|| self.wrong(), Ok)
    }

    pub fn yes(&self, i: usize) -> Result<bool> {
        match self.value(i)? {
            Value::Word(word) if word == "T" => Ok(true),
            Value::Word(word) if word == "F" => Ok(false),
            _ => self.wrong(),
        }
    }

    pub fn text(&self, i: usize) -> &str {
        if let Ok(Value::Text(text)) = self.value(i) { text } else { "" }
    }

    pub fn list(&self, i: usize) -> Result<&[Value]> {
        if let Value::List(list) = self.value(i)? { Ok(list) } else { self.wrong() }
    }

    pub fn ids(&self, i: usize) -> Result<Vec<u64>> {
        self.list(i)?.iter().map(|v| if let Value::Ref(id) = v { Ok(*id) } else { self.wrong() }).collect()
    }

    pub fn numbers(&self, i: usize) -> Result<Vec<f64>> {
        self.list(i)?.iter().map(|v| v.number().map_or_else(|| self.wrong(), Ok)).collect()
    }
}

impl Value {
    pub fn number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            Value::Typed(_, values) if values.len() == 1 => values[0].number(),
            _ => None,
        }
    }

    /// All the text in it.
    fn texts(&self, out: &mut Vec<String>) {
        match self {
            Value::Text(text) => out.push(text.clone()),
            Value::List(list) | Value::Typed(_, list) => list.iter().for_each(|v| v.texts(out)),
            _ => {}
        }
    }
}

pub struct Text<'a> {
    bytes: &'a [u8],
    places: HashMap<u64, (usize, usize)>,
    /// The records of each type, in the order of the file. One of several types is under each.
    kinds: HashMap<&'a [u8], Vec<u64>>,
    header: Vec<Record>,
    /// How many bytes may still be read.
    left: Cell<usize>,
}

impl<'a> Text<'a> {
    pub fn new(bytes: &'a [u8]) -> Result<Text<'a>> {
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let start = bytes.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(0);
        if !bytes[start..].starts_with(b"ISO-10303-21") {
            return broken("It is not a STEP file: those begin with ISO-10303-21.");
        }
        if bytes.len() > LONGEST {
            return Err(KernelError::Unsupported(format!("A STEP file of more than {} MB", LONGEST >> 20)));
        }
        let mut text = Text {
            bytes,
            places: HashMap::new(),
            kinds: HashMap::new(),
            header: Vec::new(),
            left: Cell::new(bytes.len().saturating_mul(30).saturating_add(1 << 20)),
        };
        text.index(start)?;
        Ok(text)
    }

    /// Finds where every record is.
    fn index(&mut self, start: usize) -> Result<()> {
        let mut at = start;
        let mut data = false;
        loop {
            at = self.gap(at);
            if at >= self.bytes.len() {
                return broken("The file ends too early: a part of it is missing.");
            }
            let end = self.statement_end(at)?;
            let line = &self.bytes[at..end];
            if line.starts_with(b"END-ISO-10303-21") {
                return Ok(());
            }
            if line.starts_with(b"DATA") {
                data = true;
            } else if line.starts_with(b"ENDSEC") {
                data = false;
            } else if data && line.first() == Some(&b'#') {
                let mut reader = Reader { text: self, at: at + 1, end };
                let id = reader.whole()?;
                reader.expect(b'=')?;
                let from = self.gap(reader.at);
                if self.places.insert(id, (from, end)).is_some() {
                    return broken(format!("#{id} is in it twice."));
                }
                for name in self.types(from, end) {
                    self.kinds.entry(name).or_default().push(id);
                }
            } else if !data && line.starts_with(b"FILE_") && self.header.len() < 16 {
                let record = Reader { text: self, at, end }.record(0)?;
                self.header.push(record);
            }
            at = end + 1;
        }
    }

    /// Past white space and comments.
    fn gap(&self, mut at: usize) -> usize {
        while let Some(b) = self.bytes.get(at) {
            if b.is_ascii_whitespace() {
                at += 1;
            } else if self.bytes[at..].starts_with(b"/*") {
                let rest = &self.bytes[at + 2..];
                at = rest.windows(2).position(|w| w == b"*/").map_or(self.bytes.len(), |i| at + i + 4);
            } else {
                break;
            }
        }
        at
    }

    /// Where the `;` is that ends what starts here. One in a text or a comment does not.
    fn statement_end(&self, mut at: usize) -> Result<usize> {
        while let Some(b) = self.bytes.get(at) {
            match b {
                b';' => return Ok(at),
                // A doubled quote ends one text and starts the next, which comes to the same here.
                b'\'' | b'"' => match self.bytes[at + 1..].iter().position(|c| c == b) {
                    Some(i) => at += i + 2,
                    None => break,
                },
                b'/' if self.bytes.get(at + 1) == Some(&b'*') => at = self.gap(at),
                _ => at += 1,
            }
        }
        broken("The file ends too early: a part of it is missing.")
    }

    /// The names of the types of a record, without reading the rest of it.
    fn types(&self, from: usize, end: usize) -> Vec<&'a [u8]> {
        let word = |at: usize| {
            let rest = &self.bytes[at..end];
            &rest[..rest.iter().position(|b| !is_name(*b)).unwrap_or(rest.len())]
        };
        if self.bytes.get(from) != Some(&b'(') {
            return vec![word(from)];
        }
        let (mut out, mut deep, mut at) = (Vec::new(), 0usize, from);
        while at < end {
            match self.bytes[at] {
                b'(' => deep += 1,
                b')' => deep = deep.saturating_sub(1),
                b'\'' => at += self.bytes[at + 1..end].iter().position(|c| *c == b'\'').map_or(0, |i| i + 1),
                b'/' if self.bytes.get(at + 1) == Some(&b'*') => at = self.gap(at) - 1,
                b if deep == 1 && is_name(b) => {
                    let name = word(at);
                    out.push(name);
                    at += name.len() - 1;
                }
                _ => {}
            }
            at += 1;
        }
        out
    }

    /// The records of a type, in the order of the file.
    pub fn all(&self, kind: &str) -> &[u64] {
        self.kinds.get(kind.as_bytes()).map_or(&[], Vec::as_slice)
    }

    pub fn get(&self, id: u64) -> Result<Record> {
        let Some(&(from, end)) = self.places.get(&id) else {
            return broken(format!("#{id} is named in it, but is not there."));
        };
        let Some(left) = self.left.get().checked_sub(end - from + 1) else {
            return broken("Its records name each other too many times to follow.");
        };
        self.left.set(left);
        let mut reader = Reader { text: self, at: from, end };
        let mut record = reader.record(id)?;
        record.id = id;
        Ok(record)
    }

    /// All the text in one record of the header.
    pub fn header(&self, name: &str) -> Vec<String> {
        let mut out = Vec::new();
        for (_, values) in self.header.iter().flat_map(|r| &r.parts).filter(|(n, _)| n == name) {
            values.iter().for_each(|v| v.texts(&mut out));
        }
        out
    }
}

fn is_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'!'
}

struct Reader<'t, 'a> {
    text: &'t Text<'a>,
    at: usize,
    end: usize,
}

impl Reader<'_, '_> {
    fn peek(&mut self) -> Option<u8> {
        self.at = self.text.gap(self.at).min(self.end);
        (self.at < self.end).then(|| self.text.bytes[self.at])
    }

    fn stray<T>(&self) -> Result<T> {
        let line = 1 + self.text.bytes[..self.at.min(self.text.bytes.len())].iter().filter(|b| **b == b'\n').count();
        broken(format!("Line {line} of it is not STEP."))
    }

    fn expect(&mut self, b: u8) -> Result<()> {
        if self.peek() != Some(b) {
            return self.stray();
        }
        self.at += 1;
        Ok(())
    }

    fn take(&mut self, wanted: impl Fn(u8) -> bool) -> &str {
        let rest = &self.text.bytes[self.at..self.end];
        let taken = &rest[..rest.iter().position(|b| !wanted(*b)).unwrap_or(rest.len())];
        self.at += taken.len();
        // Only ASCII is ever wanted.
        std::str::from_utf8(taken).unwrap_or_default()
    }

    fn whole(&mut self) -> Result<u64> {
        self.peek();
        match self.take(|b| b.is_ascii_digit()).parse() {
            Ok(n) => Ok(n),
            Err(_) => self.stray(),
        }
    }

    fn record(&mut self, id: u64) -> Result<Record> {
        let mut parts = Vec::new();
        if self.peek() == Some(b'(') {
            self.at += 1;
            while self.peek() != Some(b')') {
                parts.push(self.entity(0)?);
            }
            self.at += 1;
        } else {
            parts.push(self.entity(0)?);
        }
        if self.peek().is_some() {
            return self.stray();
        }
        Ok(Record { id, parts })
    }

    fn entity(&mut self, deep: usize) -> Result<(String, Vec<Value>)> {
        self.peek();
        let name = self.take(is_name).to_ascii_uppercase();
        if name.is_empty() {
            return self.stray();
        }
        Ok((name, self.list(deep)?))
    }

    fn list(&mut self, deep: usize) -> Result<Vec<Value>> {
        if deep > DEEP {
            return self.stray();
        }
        self.expect(b'(')?;
        let mut out = Vec::new();
        if self.peek() == Some(b')') {
            self.at += 1;
            return Ok(out);
        }
        loop {
            out.push(self.value(deep + 1)?);
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b')') => {
                    self.at += 1;
                    return Ok(out);
                }
                _ => return self.stray(),
            }
        }
    }

    fn value(&mut self, deep: usize) -> Result<Value> {
        let Some(b) = self.peek() else { return self.stray() };
        match b {
            b'#' => {
                self.at += 1;
                Ok(Value::Ref(self.whole()?))
            }
            b'(' => Ok(Value::List(self.list(deep)?)),
            b'$' | b'*' => {
                self.at += 1;
                Ok(Value::Nothing)
            }
            b'\'' => Ok(Value::Text(self.quoted())),
            b'"' => {
                self.at += 1;
                self.take(|b| b != b'"');
                self.at += 1;
                Ok(Value::Nothing)
            }
            b'.' => {
                self.at += 1;
                let word = self.take(is_name).to_ascii_uppercase();
                self.expect(b'.')?;
                Ok(Value::Word(word))
            }
            b'+' | b'-' | b'0'..=b'9' => {
                let number = self.take(|b| b.is_ascii_digit() || b"+-.eE".contains(&b));
                match number.parse::<f64>() {
                    Ok(n) if n.is_finite() => Ok(Value::Number(n)),
                    _ => self.stray(),
                }
            }
            b if is_name(b) => {
                let (name, values) = self.entity(deep)?;
                Ok(Value::Typed(name, values))
            }
            _ => self.stray(),
        }
    }

    fn quoted(&mut self) -> String {
        let mut raw = Vec::new();
        self.at += 1;
        while self.at < self.end {
            let b = self.text.bytes[self.at];
            self.at += 1;
            if b == b'\'' {
                if self.at < self.end && self.text.bytes[self.at] == b'\'' {
                    self.at += 1;
                } else {
                    break;
                }
            }
            // A long text goes on over the end of the line.
            if b != b'\n' && b != b'\r' {
                raw.push(b);
            }
        }
        unescaped(&raw)
    }
}

/// Text as people read it. What is past ASCII is written as its code, but many programs just write it.
fn unescaped(raw: &[u8]) -> String {
    let plain = |bytes: &[u8]| match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    };
    let hex = |bytes: &[u8]| std::str::from_utf8(bytes).ok().and_then(|t| u32::from_str_radix(t, 16).ok());
    let mut out = String::new();
    let mut at = 0;
    while at < raw.len() {
        let rest = &raw[at..];
        if rest[0] != b'\\' {
            let end = rest.iter().position(|b| *b == b'\\').unwrap_or(rest.len());
            out.push_str(&plain(&rest[..end]));
            at += end;
        } else if rest.starts_with(b"\\\\") {
            out.push('\\');
            at += 2;
        } else if rest.starts_with(b"\\S\\") && rest.len() > 3 {
            out.push(char::from(rest[3] | 0x80));
            at += 4;
        } else if rest.starts_with(b"\\X\\") && rest.len() > 4 {
            out.extend(hex(&rest[3..5]).and_then(char::from_u32));
            at += 5;
        } else if rest.starts_with(b"\\X2\\") || rest.starts_with(b"\\X4\\") {
            let long = if rest[2] == b'4' { 8 } else { 4 };
            let end = rest.windows(4).position(|w| w == b"\\X0\\").unwrap_or(rest.len());
            let codes = rest[4.min(end)..end].chunks(long).filter_map(hex);
            if long == 8 {
                out.extend(codes.filter_map(char::from_u32));
            } else {
                let units = codes.map(|c| c as u16);
                out.extend(char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
            }
            at += end + 4;
        } else if rest.starts_with(b"\\P") && rest.get(3) == Some(&b'\\') {
            at += 4; // which alphabet \S\ takes its letters from
        } else {
            out.push('\\');
            at += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(lines: &str) -> String {
        format!(
            "ISO-10303-21;\nHEADER;\nFILE_NAME('a','',('M'),('N'),'','','');\nENDSEC;\nDATA;\n{lines}\nENDSEC;\nEND-ISO-10303-21;\n"
        )
    }

    #[test]
    fn records_are_read_however_they_are_written() {
        let file = data(
            "#20 = CARTESIAN_POINT ( 'it''s; /* no */', ( 1., -2.5E-01,\n  +3 ) ) ; /* a comment; with #1=X(); */\n\
             #3=(NAMED_UNIT(*)SI_UNIT($,.METRE.)/*;*/LENGTH_UNIT());#4=A(LENGTH_MEASURE(25.4),#20,\"0F\",());",
        );
        let text = Text::new(file.as_bytes()).unwrap();
        let point = text.get(20).unwrap();
        assert_eq!((point.kind(), point.text(0)), ("CARTESIAN_POINT", "it's; /* no */"));
        assert_eq!(point.numbers(1).unwrap(), [1.0, -0.25, 3.0]);
        assert_eq!(text.all("LENGTH_UNIT"), [3]);
        assert_eq!(text.get(3).unwrap().part("SI_UNIT").unwrap()[1], Value::Word("METRE".into()));
        assert_eq!(text.get(4).unwrap().number(0).unwrap(), 25.4);
        assert_eq!(text.header("FILE_NAME"), ["a", "", "M", "N", "", "", ""]);
    }

    #[test]
    fn text_past_ascii_is_read_in_every_way_it_is_written() {
        for (raw, text) in [
            (&b"\\X2\\00E9D83DDE00\\X0\\!"[..], "é😀!"),
            (b"\\X4\\0001F600\\X0\\", "😀"),
            (b"\\X\\E9\\S\\i", "éé"),
            (b"C:\\\\a\\b", "C:\\a\\b"),
            ("é".as_bytes(), "é"),
            (b"\xE9", "é"),
            (b"\\X2\\00", "\0"),
        ] {
            assert_eq!(unescaped(raw), text);
        }
    }

    #[test]
    fn broken_files_end_in_an_error() {
        let whole = data("#1=A('b',(1.,#2));\n#2=(B(.T.)C($));");
        for end in 0..whole.len() - 2 {
            assert!(Text::new(&whole.as_bytes()[..end]).is_err(), "{end}");
        }
        for line in ["#1=A(1.,);", "#1=A((1.)", "#1=A(1e999);", "#1=A(-);", "#1=;", "#1=A(1.) B;", "#1=A(.T);"] {
            let file = data(&format!("{line}\n#2=B();"));
            assert!(Text::new(file.as_bytes()).and_then(|text| text.get(1)).is_err(), "{line}");
        }
        assert!(Text::new(data("#1=A();#1=A();").as_bytes()).is_err());
        let deep = data(&format!("#1=A({}{});", "(".repeat(100_000), ")".repeat(100_000)));
        assert!(Text::new(deep.as_bytes()).unwrap().get(1).is_err());
        let text = data("#1=A(#1);");
        let text = Text::new(text.as_bytes()).unwrap();
        assert!((0..1_000_000).any(|_| text.get(1).is_err()));
    }
}
