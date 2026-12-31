//! Reads XML into elements. A file that somebody made to break this only gets an error: it has no deep
//! recursion, and bounds on what it unfolds and keeps.

use std::collections::HashMap;

const DEEP: usize = 256;
const MANY: usize = 200_000;
/// How much the file's own entities can add to it, and how deep they can be in one another.
const UNFOLDED: usize = 1 << 20;
const NESTED: usize = 8;

pub struct Element {
    /// With its prefix, as it is written.
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<usize>,
    pub line: usize,
    /// What is written in it, of a style only.
    pub text: String,
}

impl Element {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// Its name without the prefix.
    pub fn bare(&self) -> &str {
        self.name.rsplit_once(':').map_or(&self.name, |(_, bare)| bare)
    }
}

/// The elements of a file in their order, the root first.
pub fn read(bytes: &[u8]) -> Result<Vec<Element>, String> {
    let text = decode(bytes)?;
    let mut reader = Reader { text: &text, at: 0, line: 1, entities: HashMap::new(), left: UNFOLDED, out: Vec::new() };
    reader.document().map_err(|why| format!("Line {}: {why}.", reader.line))?;
    Ok(reader.out)
}

/// The text of a file, by its byte order mark or by what its first line says.
fn decode(bytes: &[u8]) -> Result<String, String> {
    let wide = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units = rest.as_chunks::<2>().0.iter().map(|b| unit(*b));
        let text: Result<String, _> = char::decode_utf16(units).collect();
        text.map_err(|_| "It is not the UTF-16 that it says.".to_owned())
    };
    match bytes {
        [0x1f, 0x8b, ..] => return Err("It is compressed. Unpack it first (gunzip).".into()),
        [0xff, 0xfe, rest @ ..] => return wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => return wide(rest, u16::from_be_bytes),
        _ => {}
    }
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_ascii_lowercase();
    let head = head.split("?>").next().filter(|h| h.starts_with("<?xml")).unwrap_or_default();
    if ["iso-8859-1", "latin1", "us-ascii"].iter().any(|name| head.contains(name)) {
        return Ok(bytes.iter().map(|b| char::from(*b)).collect());
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| "It is not UTF-8. Save it as that.".into())
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    line: usize,
    entities: HashMap<&'a str, String>,
    /// How much more entities can add.
    left: usize,
    out: Vec<Element>,
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | ':' | '-' | '.' | '\u{b7}')
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        &self.text[self.at..]
    }

    fn skip(&mut self, bytes: usize) -> &'a str {
        let taken = &self.rest()[..bytes];
        self.line += taken.bytes().filter(|b| *b == b'\n').count();
        self.at += bytes;
        taken
    }

    fn take(&mut self, start: &str) -> bool {
        let is = self.rest().starts_with(start);
        if is {
            self.skip(start.len());
        }
        is
    }

    /// Whether there was any.
    fn space(&mut self) -> bool {
        let rest = self.rest();
        let n = rest.len() - rest.trim_start_matches(is_space).len();
        self.skip(n);
        n > 0
    }

    fn until(&mut self, end: &str, what: &str) -> Result<&'a str, String> {
        let n = self.rest().find(end).ok_or_else(|| format!("{what} does not end"))?;
        let inside = self.skip(n);
        self.skip(end.len());
        Ok(inside)
    }

    fn name(&mut self) -> Result<&'a str, String> {
        let rest = self.rest();
        let n = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
        if rest.starts_with(|c: char| c.is_numeric() || c == '-' || c == '.') || n == 0 {
            return Err("a name is missing".into());
        }
        Ok(self.skip(n))
    }

    fn quoted(&mut self) -> Result<&'a str, String> {
        let end = if self.take("\"") {
            "\""
        } else if self.take("'") {
            "'"
        } else {
            return Err("a value is not in quotes".into());
        };
        self.until(end, "a value in quotes")
    }

    fn document(&mut self) -> Result<(), String> {
        let mut open: Vec<usize> = Vec::new();
        while self.at < self.text.len() {
            let n = self.rest().find('<').unwrap_or(self.rest().len());
            let line = self.line;
            let text = self.skip(n);
            if open.is_empty() && !text.chars().all(is_space) {
                self.line = line;
                return Err("there is text outside of its elements, so it is no SVG".into());
            }
            let text = self.unfold(text, 0)?;
            self.write(&open, &text);
            if self.rest().is_empty() {
                break;
            }
            if self.take("<!--") {
                self.until("-->", "a comment")?;
            } else if self.take("<![CDATA[") {
                if open.is_empty() {
                    return Err("there is text outside of its elements, so it is no SVG".into());
                }
                let text = self.until("]]>", "a CDATA section")?;
                self.write(&open, text);
            } else if self.take("<!DOCTYPE") {
                if !self.out.is_empty() {
                    return Err("a DOCTYPE comes before the first element".into());
                }
                self.doctype()?;
            } else if self.take("<?") {
                self.until("?>", "a processing instruction")?;
            } else if self.take("</") {
                let name = self.name()?;
                self.space();
                let last = open.pop().map(|i| self.out[i].name.as_str());
                if last != Some(name) || !self.take(">") {
                    return Err("an end tag does not fit the element it is in".into());
                }
            } else {
                self.skip(1);
                self.element(&mut open)?;
            }
        }
        match open.last() {
            Some(_) => Err("the file ends in the middle of an element".into()),
            None if self.out.is_empty() => Err("there is no element in it".into()),
            None => Ok(()),
        }
    }

    fn write(&mut self, open: &[usize], text: &str) {
        if let Some(element) = open.last().map(|i| &mut self.out[*i]).filter(|e| e.bare() == "style") {
            element.text.push_str(text);
        }
    }

    /// The rest of a start tag.
    fn element(&mut self, open: &mut Vec<usize>) -> Result<(), String> {
        let line = self.line;
        let name = self.name()?.to_owned();
        if open.is_empty() && !self.out.is_empty() {
            return Err("there is a second element outside of the first".into());
        }
        if open.len() >= DEEP || self.out.len() >= MANY {
            return Err(format!("it has more than {MANY} elements, or more than {DEEP} in one another"));
        }
        let mut attributes: Vec<(String, String)> = Vec::new();
        let closed = loop {
            let apart = self.space();
            if self.take("/>") {
                break true;
            } else if self.take(">") {
                break false;
            } else if !apart {
                return Err("a start tag is broken".into());
            }
            let key = self.name()?;
            self.space();
            if !self.take("=") {
                return Err("an attribute has no value".into());
            }
            self.space();
            let value = self.quoted()?;
            if value.contains('<') || attributes.iter().any(|(k, _)| k == key) || attributes.len() >= 200 {
                return Err("an attribute is broken, or is there twice".into());
            }
            // A line end or a tab in a value counts as a space.
            let value = self.unfold(&value.replace("\r\n", " ").replace(['\t', '\n', '\r'], " "), 0)?;
            attributes.push((key.to_owned(), value));
        };
        let id = self.out.len();
        if let Some(&parent) = open.last() {
            self.out[parent].children.push(id);
        }
        self.out.push(Element { name, attributes, children: Vec::new(), line, text: String::new() });
        if !closed {
            open.push(id);
        }
        Ok(())
    }

    /// What a file declares before its elements. Only its own entities matter here.
    fn doctype(&mut self) -> Result<(), String> {
        loop {
            self.space();
            if self.take(">") {
                return Ok(());
            } else if self.take("[") {
                break;
            } else if self.rest().starts_with(['"', '\'']) {
                self.quoted()?;
            } else {
                self.name().map_err(|_| "the DOCTYPE is broken")?;
            }
        }
        loop {
            self.space();
            if self.take("]") {
                self.space();
                return if self.take(">") { Ok(()) } else { Err("the DOCTYPE is broken".into()) };
            } else if self.take("<!--") {
                self.until("-->", "a comment")?;
            } else if self.take("<!ENTITY") {
                self.space();
                let of_dtd = self.take("%");
                self.space();
                let name = self.name()?;
                self.space();
                // One that is in another file is not read, and an error where it is used.
                if self.rest().starts_with(['"', '\'']) && !of_dtd {
                    let value = self.quoted()?.to_owned();
                    self.entities.entry(name).or_insert(value);
                }
                while !self.take(">") {
                    self.space();
                    if self.rest().starts_with(['"', '\'']) {
                        self.quoted()?;
                    } else if !self.rest().starts_with('>') {
                        self.name().map_err(|_| "the DOCTYPE is broken")?;
                    }
                }
            } else if self.take("<") || self.take("%") {
                let end = if self.text[..self.at].ends_with('<') { ">" } else { ";" };
                self.until(end, "the DOCTYPE")?;
            } else {
                return Err("the DOCTYPE does not end".into());
            }
        }
    }

    /// Text with what its references stand for.
    fn unfold(&mut self, text: &str, depth: usize) -> Result<String, String> {
        if !text.contains('&') {
            return Ok(text.to_owned());
        }
        let mut out = String::new();
        let mut parts = text.split('&');
        out.push_str(parts.next().unwrap_or_default());
        for part in parts {
            let (name, after) = part.split_once(';').ok_or("an & is not the start of an entity")?;
            let code = |digits: &str, base| u32::from_str_radix(digits, base).ok().and_then(char::from_u32);
            let unfolded = match name {
                "lt" => "<".into(),
                "gt" => ">".into(),
                "amp" => "&".into(),
                "quot" => "\"".into(),
                "apos" => "'".into(),
                _ if let Some(digits) = name.strip_prefix("#x") => {
                    code(digits, 16).ok_or("a character reference is broken")?.into()
                }
                _ if let Some(digits) = name.strip_prefix('#') => {
                    code(digits, 10).ok_or("a character reference is broken")?.into()
                }
                _ => {
                    let own = self.entities.get(name).ok_or("it uses an entity that it does not declare")?.clone();
                    if own.contains('<') {
                        return Err("it uses an entity that stands for elements".into());
                    }
                    self.left = self.left.checked_sub(own.len() + 1).ok_or("its entities unfold without end")?;
                    if depth >= NESTED {
                        return Err("its entities unfold without end".into());
                    }
                    self.unfold(&own, depth + 1)?
                }
            };
            out.push_str(&unfolded);
            out.push_str(after);
        }
        Ok(out)
    }
}
