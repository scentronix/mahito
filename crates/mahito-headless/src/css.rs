//! What the styles of an SVG file say of its elements. Fusion reads none of it, so this is only for telling
//! where the file shows something else than Fusion draws.

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use crate::xml::Element;

/// What moves, shapes or hides an element. A style of these is never passed over in silence.
const SHOWS: [&str; 18] = [
    "transform",
    "transform-origin",
    "transform-box",
    "translate",
    "rotate",
    "scale",
    "display",
    "visibility",
    "x",
    "y",
    "width",
    "height",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "d",
];

/// By what a rule wins, the first that differs.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
struct Weight {
    important: bool,
    /// On the element itself.
    inline: bool,
    /// How closely its selector tells what it is for: the ids, the classes and the names in it.
    specific: [usize; 3],
    /// In the file.
    place: usize,
}

/// The properties of one element that a style has, with what they are.
#[derive(Default)]
pub struct Style<'a>(HashMap<String, (Weight, &'a str)>);

impl<'a> Style<'a> {
    pub fn get(&self, name: &str) -> Option<&'a str> {
        self.0.get(name).map(|(_, value)| *value)
    }

    /// Whether it has something that counts but is not read: by a name of one browser, or by a variable.
    pub fn is_unread(&self) -> bool {
        self.0.iter().any(|(name, (_, value))| {
            shows(name) && (!SHOWS.contains(&name.as_str()) || value.to_ascii_lowercase().contains("var("))
        })
    }

    fn add(&mut self, text: &'a str, inline: bool, specific: [usize; 3], place: usize) {
        for (name, value) in text.split(';').filter_map(|one| one.split_once(':')) {
            let (value, important) = match value.rsplit_once('!') {
                Some((value, word)) if word.trim().eq_ignore_ascii_case("important") => (value.trim(), true),
                _ => (value.trim(), false),
            };
            if value.is_empty() {
                continue;
            }
            let name = name.trim().to_ascii_lowercase();
            let name = name.strip_prefix("-webkit-").map(str::to_owned).unwrap_or(name);
            let weight = Weight { important, inline, specific, place };
            let is = self.0.entry(name).or_insert((weight, value));
            if is.0 <= weight {
                *is = (weight, value);
            }
        }
    }
}

struct Rule {
    /// The element it is for last, and before that those that this one is in. `a>b` is one of them.
    selector: Vec<String>,
    specific: [usize; 3],
    /// Of all rules of one list.
    text: Rc<str>,
}

/// The rules of the file by the id, class or name of what they are for.
#[derive(Default)]
pub struct Sheet {
    rules: Vec<Rule>,
    by: HashMap<String, Vec<usize>>,
    /// What each element is in.
    parents: Vec<usize>,
    /// What is written on the elements themselves.
    inline: HashMap<usize, String>,
    /// The elements with rules that count but are not read, as those with conditions.
    pub unread: BTreeSet<usize>,
}

impl Sheet {
    /// None if there are more than `most` rules.
    pub fn read(file: &[Element], most: usize) -> Option<Sheet> {
        let mut sheet = Sheet { parents: vec![0; file.len()], ..Sheet::default() };
        for (i, element) in file.iter().enumerate() {
            element.children.iter().for_each(|child| sheet.parents[*child] = i);
            if let Some(style) = element.get("style") {
                sheet.inline.insert(i, plain(style));
            }
            if element.bare() == "style" {
                let text = plain(&element.text);
                match element.get("media").unwrap_or_default().trim().to_ascii_lowercase().as_str() {
                    "" | "all" | "screen" => sheet.add(&text, i, most)?,
                    "print" => {}
                    _ => sheet.skip(&text, i),
                }
            }
        }
        Some(sheet)
    }

    fn skip(&mut self, text: &str, i: usize) {
        if text.split(['{', '}', ';']).filter_map(|one| one.split_once(':')).any(|(name, _)| shows(name)) {
            self.unread.insert(i);
        }
    }

    fn add(&mut self, text: &str, i: usize, most: usize) -> Option<()> {
        let mut rest = text.trim_start();
        while !rest.is_empty() {
            let Some(start) = rest.find(['{', ';']) else { break };
            let (before, inside) = (&rest[..start], &rest[start + 1..]);
            if rest[start..].starts_with(';') {
                rest = inside.trim_start();
                continue;
            }
            let mut deep = 1;
            let end = inside.find(|c| {
                deep = if c == '{' { deep + 1 } else { deep - usize::from(c == '}') };
                deep == 0
            });
            let (text, after) = end.map_or((inside, ""), |end| (&inside[..end], &inside[end + 1..]));
            rest = after.trim_start();
            if before.starts_with('@') || text.contains('{') {
                if !before.trim().eq_ignore_ascii_case("@media print") {
                    self.skip(text, i);
                }
                continue;
            }
            let shared: Rc<str> = text.into();
            let known = |c: char| c.is_alphanumeric() || c.is_whitespace() || "_-.#*>".contains(c) || !c.is_ascii();
            // None that is meant for something is as long.
            let (read, unread): (Vec<_>, Vec<_>) =
                before.split(',').partition(|one| one.len() < 200 && one.chars().all(known));
            if !unread.is_empty() {
                self.skip(text, i);
            }
            for selector in read {
                let selector: Vec<_> = selector.split('>').map(str::trim).collect();
                let selector: Vec<_> = selector.join(">").split_whitespace().map(str::to_owned).collect();
                let Some(last) = selector.last().and_then(|one| one.rsplit('>').next()) else { continue };
                let key = parts(last).max_by_key(|part| (part.starts_with('#'), part.starts_with('.')));
                let count = |sign: char| selector.iter().map(|one| one.matches(sign).count()).sum();
                let every = selector.iter().flat_map(|one| one.split('>'));
                let names = every.filter(|one| !one.starts_with(['#', '.', '*'])).count();
                self.by.entry(key.unwrap_or_default().to_owned()).or_default().push(self.rules.len());
                self.rules.push(Rule { specific: [count('#'), count('.'), names], selector, text: shared.clone() });
                if self.rules.len() > most {
                    return None;
                }
            }
        }
        Some(())
    }

    /// What is said of an element, and how much was read for it. Past `most` it stops.
    pub fn of<'a>(&'a self, file: &[Element], i: usize, most: usize) -> (Style<'a>, usize) {
        let (mut style, mut read) = (Style::default(), 0);
        let e = &file[i];
        let id = e.get("id").map(|id| format!("#{id}"));
        let classes = e.get("class").unwrap_or_default().split_whitespace().map(|class| format!(".{class}"));
        for key in classes.chain(id).chain([e.name.clone(), "*".to_owned()]) {
            for place in self.by.get(&key).into_iter().flatten() {
                let rule = &self.rules[*place];
                read += rule.text.len();
                let (last, within) = rule.selector.split_last().expect("a rule is for something");
                let mut up = self.fits(file, i, last, &mut read);
                for one in within.iter().rev() {
                    let mut above = up;
                    up = None;
                    while let Some(at) = above.filter(|at| *at > 0 && up.is_none() && read <= most) {
                        above = Some(self.parents[at]);
                        up = self.fits(file, self.parents[at], one, &mut read);
                    }
                }
                if read > most {
                    return (style, read);
                }
                if up.is_some() {
                    style.add(&rule.text, false, rule.specific, *place);
                }
            }
        }
        style.add(self.inline.get(&i).map_or("", String::as_str), true, [0; 3], 0);
        (style, read)
    }

    /// The first of the elements that are `a>b`, if `i` is that `b`. Adds what it reads for that to `read`.
    fn fits(&self, file: &[Element], mut i: usize, one: &str, read: &mut usize) -> Option<usize> {
        for (n, one) in one.rsplit('>').enumerate() {
            if n > 0 {
                i = (i > 0).then(|| self.parents[i])?;
            }
            let e = &file[i];
            let is = parts(one).all(|part| {
                *read += 16;
                match (part.strip_prefix('.'), part.strip_prefix('#')) {
                    (Some(class), _) => {
                        let classes = e.get("class").unwrap_or_default();
                        *read += classes.len();
                        classes.split_whitespace().any(|c| c == class)
                    }
                    (_, Some(id)) => e.get("id") == Some(id),
                    _ => part == "*" || part == e.name,
                }
            });
            if !is {
                return None;
            }
        }
        Some(i)
    }
}

/// `a.b#c` in its three parts.
fn parts(one: &str) -> impl Iterator<Item = &str> {
    let starts = one.char_indices().filter(|(i, c)| *i == 0 || matches!(c, '.' | '#')).map(|(i, _)| i);
    let ends = starts.clone().skip(1).chain([one.len()]);
    starts.zip(ends).map(|(start, end)| &one[start..end])
}

/// Whether a property is one of those, also by its name in one browser.
fn shows(name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    let own = name.strip_prefix('-').filter(|own| !own.starts_with('-')).and_then(|own| own.split_once('-'));
    let name = own.map_or(name.as_str(), |(_, name)| name);
    SHOWS.contains(&name) || name.starts_with("offset") || name.contains('\\')
}

/// A style without its comments, and without what is in quotes.
fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut quote = None;
    while let Some(c) = chars.next() {
        let next = if c == '\\' { chars.next() } else { None };
        if let Some(open) = quote {
            if c == open || c == '\n' {
                quote = None;
                out.push(c);
            }
        } else if c == '/' && chars.next_if_eq(&'*').is_some() {
            let mut last = ' ';
            for c in chars.by_ref() {
                if last == '*' && c == '/' {
                    break;
                }
                last = c;
            }
            out.push(' ');
        } else {
            quote = Some(c).filter(|c| matches!(c, '"' | '\''));
            out.push(c);
            out.extend(next);
        }
    }
    out
}
