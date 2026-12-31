//! The files a script imports: which ones it may, and how their text becomes something to run.
//!
//! Psychoscript asks its host for every import and runs a file as a named module of the same run,
//! so what is imported has the script's own globals, rules and limits. Two things it leaves to the
//! host, and they are here: finding the file, and `export`, which a module of its does not have.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use psychoscript::{CompiledModule, Diagnostic, Limits, Runtime};

use crate::host::Failure;
use crate::policy::{self, PathError};

/// The most text all files of a run may have together: what the script itself may have.
pub const MAX_BYTES: usize = psychoscript::DEFAULT_MAX_SOURCE_BYTES;

const ENDINGS: [&str; 3] = ["js", "mjs", "json"];

/// A line of an imported file.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub file: String,
    /// Line and column, where they are known.
    pub at: Option<(u32, u32)>,
}

/// A file that may be imported.
#[derive(Debug, PartialEq)]
pub struct Found {
    /// Where it is from the project folder, with `/` between the parts. This is what it is called.
    pub name: String,
    /// The project folder and the way from there, both without links.
    project: PathBuf,
    path: PathBuf,
}

/// Whether an import is of a file. What is not is left to Psychoscript, which knows its own modules.
pub fn is_file(specifier: &str) -> bool {
    specifier.starts_with(['.', '/', '\\', '~'])
        || specifier.contains('\\')
        || specifier.get(..5).is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
        || has_ending(specifier)
}

fn has_ending(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ending)| ENDINGS.iter().any(|known| ending.eq_ignore_ascii_case(known)))
}

/// Finds the file an import means. `importer` is the name of the file it is in, or nothing for the
/// script, whose imports are taken from the project folder.
///
/// Files outside that folder stay closed with `fs`, too: that is for what Fusion's API reads and
/// writes, and no reason to run code from anywhere.
pub fn find(specifier: &str, importer: Option<&str>, project: Option<&Path>) -> Result<Found, Failure> {
    let refuse = |code, why: &str| Failure::new(code, format!("Cannot import {specifier:?}: {why}"));
    if !specifier.starts_with("./") && !specifier.starts_with("../") {
        return Err(refuse("OUTSIDE_PROJECT", "a file is imported by a path that starts with ./ or ../.")
            .hint("Only files in the project folder can be imported."));
    }
    if specifier.contains(|c: char| c == '\\' || c.is_control()) {
        return Err(refuse("BAD_PARAMS", "the path has a character in it that does not belong there.")
            .hint("Write / between folders."));
    }
    let wrong_ending = || refuse("BAD_PARAMS", "only .js, .mjs and .json files can be imported.");
    if !has_ending(specifier) {
        return Err(wrong_ending());
    }
    let Some(project) = project else {
        return Err(refuse("OUTSIDE_PROJECT", "this run has no project folder to take files from.")
            .hint("Run with a project folder (--project DIR)."));
    };
    let real = policy::canonical(project).unwrap_or_else(|_| project.to_owned());
    let folder = importer.and_then(|name| Path::new(name).parent()).unwrap_or(Path::new(""));
    let path = policy::inside(&real.join(folder).join(specifier), project).map_err(|e| match e {
        PathError::Outside { project, .. } => {
            refuse("OUTSIDE_PROJECT", &format!("that is outside the project folder {}.", project.display()))
        }
        PathError::NoProject => refuse("OUTSIDE_PROJECT", "there is no project folder."),
    })?;
    // A link may be called something else than the file it leads to.
    if !has_ending(&path.to_string_lossy()) {
        return Err(wrong_ending());
    }
    let path = path.strip_prefix(&real).unwrap_or(&path).to_owned();
    // Two files never have one name, so it is the path as it is.
    let Some(name) = path.to_str() else {
        return Err(refuse("BAD_PARAMS", "the name of the file or of its folder is not text in UTF-8."));
    };
    let name = if cfg!(windows) { name.replace('\\', "/") } else { name.to_owned() };
    Ok(Found { name, project: real, path })
}

impl Found {
    pub fn is_json(&self) -> bool {
        self.name.to_ascii_lowercase().ends_with(".json")
    }

    /// Reads the file, if it has no more than `most` bytes.
    pub fn read(&self, most: usize) -> Result<String, Failure> {
        let name = &self.name;
        let folder = self.project.display();
        let broken = |e: io::Error| match e.kind() {
            io::ErrorKind::NotFound => {
                Failure::new("FILE_ERROR", format!("Cannot import {name}: it is not in the project folder {folder}."))
                    .hint("In a script the path is taken from the project folder, in an imported file from its own.")
            }
            _ => Failure::new("FILE_ERROR", format!("Cannot import {name}: {e}.")),
        };
        let changed = || Failure::new("FILE_ERROR", format!("Cannot import {name}: it changed while it was read."));
        let file = self.open().map_err(|e| if is_link(&e) { changed() } else { broken(e) })?;
        // From here on it is the open file that is asked, because the path may lead elsewhere by now.
        if !file.metadata().map_err(broken)?.is_file() {
            return Err(Failure::new("FILE_ERROR", format!("Cannot import {name}: it is not a file.")));
        }
        #[cfg(not(unix))]
        if !self.is_still(&file) {
            return Err(changed());
        }
        let mut bytes = Vec::new();
        file.take(most as u64 + 1).read_to_end(&mut bytes).map_err(broken)?;
        if bytes.len() > most {
            let message = format!("Cannot import {name}: it is too large.");
            return Err(Failure::new("LIMIT", message)
                .hint(format!("All files a script imports may have {} KiB together.", MAX_BYTES >> 10)));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| Failure::new("FILE_ERROR", format!("Cannot import {name}: it is not text in UTF-8.")))?;
        Ok(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text))
    }
}

/// Opens a file by a path that `policy::inside` gave, in the way a script's imports are opened.
pub fn open(path: &Path, project: &Path) -> io::Result<File> {
    let project = policy::canonical(project)?;
    let path = path.strip_prefix(&project).map_err(io::Error::other)?.to_owned();
    let found = Found { name: String::new(), project, path };
    let file = found.open()?;
    #[cfg(not(unix))]
    if !found.is_still(&file) {
        return Err(io::Error::other("it changed while it was read"));
    }
    Ok(file)
}

/// Opening the way `find` found, on which there was no link: one that is there now is refused.
#[cfg(unix)]
impl Found {
    /// Opens each folder from the one before and then the file, so that whatever another program
    /// changes in the meantime, this does not leave the project folder.
    fn open(&self) -> io::Result<File> {
        use std::os::fd::{AsRawFd, FromRawFd};
        use std::os::unix::{ffi::OsStrExt, fs::OpenOptionsExt};
        unsafe extern "C" {
            fn openat(folder: i32, name: *const std::ffi::c_char, flags: i32, ...) -> i32;
        }
        let mut file = File::options().read(true).custom_flags(FLAGS).open(&self.project)?;
        for part in self.path.components() {
            let std::path::Component::Normal(part) = part else {
                return Err(io::ErrorKind::InvalidInput.into());
            };
            let part = std::ffi::CString::new(part.as_bytes())?;
            // SAFETY: the folder is open, and the name ends with a zero. Without O_CREAT there is no
            // fourth argument.
            let next = unsafe { openat(file.as_raw_fd(), part.as_ptr(), FLAGS) };
            if next == -1 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: it was opened just now, and nothing else has it.
            file = unsafe { File::from_raw_fd(next) };
        }
        Ok(file)
    }
}

/// O_NOFOLLOW, O_CLOEXEC, and O_NONBLOCK, because opening a pipe would wait until somebody writes to it.
#[cfg(unix)]
const FLAGS: i32 = if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    0o100_000 | 0o2_000_000 | 0o4_000
} else if cfg!(target_os = "linux") {
    0o400_000 | 0o2_000_000 | 0o4_000
} else {
    0x100 | 0x100_0000 | 0x4
};

/// Whether a file did not open because it is a link: ELOOP.
fn is_link(e: &io::Error) -> bool {
    cfg!(unix) && e.raw_os_error() == Some(if cfg!(target_os = "linux") { 40 } else { 62 })
}

#[cfg(not(unix))]
impl Found {
    fn open(&self) -> io::Result<File> {
        File::open(self.project.join(&self.path))
    }

    /// Whether the path still leads to the open file, as far as that can be seen here.
    fn is_still(&self, file: &File) -> bool {
        let path = self.project.join(&self.path);
        let (Ok(now), Ok(open)) = (path.symlink_metadata(), file.metadata()) else { return false };
        policy::inside(&path, &self.project).is_ok_and(|now| now == path)
            && now.is_file()
            && now.len() == open.len()
            && now.modified().ok() == open.modified().ok()
    }
}

/// The lines of what runs, to tell the place of an error.
#[derive(Debug)]
pub struct Source {
    pub name: String,
    lines: u32,
    /// After the file's own lines there is one for each export, which stands for its statement.
    exports: Vec<(u32, u32)>,
}

impl Source {
    /// The program with the script in it.
    pub fn program() -> Source {
        Source { name: "<program>".into(), lines: u32::MAX, exports: Vec::new() }
    }

    fn at(&self, (row, column): (u32, u32)) -> Option<(u32, u32)> {
        if row <= self.lines {
            return Some((row, column));
        }
        self.exports.get((row - self.lines).checked_sub(2)? as usize).copied()
    }
}

/// The place an error's text names first, if that is in one of `files` and not in the script.
pub fn place_in(text: &str, files: &[Source]) -> Option<Place> {
    // `at pitch (parts/holes.js:3:9)`, `at parts/holes.js:3:9`.
    let (rest, at) = text.lines().find_map(|line| {
        let line = line.trim_start().strip_prefix("at ")?;
        let mut parts = line.strip_suffix(')').unwrap_or(line).rsplitn(3, ':');
        let (column, row) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
        Some((parts.next()?, (row, column)))
    })?;
    // One name can be the end of another.
    let named = |file: &&Source| {
        let before = rest.strip_suffix(file.name.as_str());
        before.is_some_and(|before| ["", "async "].contains(&before) || before.ends_with(" ("))
    };
    let file = files.iter().filter(named).max_by_key(|file| file.name.len())?;
    Some(Place { file: file.name.clone(), at: file.at(at) })
}

// --- syntax --------------------------------------------------------------------------------------

/// Why a file cannot be run, and where in it.
type Wrong = (Failure, Option<(u32, u32)>);

/// Makes a module of a file's text. `late` says when to give up.
pub fn compile(code: &str, name: &str, late: impl Fn() -> bool) -> Result<(CompiledModule, Source), Wrong> {
    let limits = Limits { max_source_bytes: Some(4 * MAX_BYTES), ..Limits::default() };
    // A file may be imported from deep inside a run. What is nested deeper gets a stack of its own.
    let runtime = Runtime::make().limits(limits).compile_stack_bytes(128 << 10);
    let parse = |code: &str| runtime.compile_module(code, name);
    let lines = code.matches('\n').count() as u32 + 1;
    let end = (code.lines().count().max(1) as u32, code.lines().last().unwrap_or("").encode_utf16().count() as u32 + 1);
    let wrong = |d: Diagnostic| {
        if d.location.is_some_and(|(row, _)| row > lines) {
            let message = "The file ends before a bracket, string or statement is closed.";
            return (Failure::new("SYNTAX_ERROR", message), Some(end));
        }
        let text = d.message_lossy();
        // The lines after the first quote the file.
        let message = text.lines().next().unwrap_or_default().trim_start_matches("SyntaxError: ");
        let message = message.trim_end_matches(" Code must be plain JavaScript written as a program body.");
        let mut failure = Failure::new("SYNTAX_ERROR", message);
        if text.contains("Top-level `await`") {
            failure = failure.hint("Import with `import ... from`, and wait for anything else in an async function.");
        }
        (failure, d.location)
    };

    let mut code = format!("{code}\n;"); // which is never empty, and nothing that follows belongs to its end
    let mut exports: Vec<(String, String, _)> = Vec::new();
    // Psychoscript refuses an `export` and says where it is, which finds them without reading
    // JavaScript here: each is written another way, as long as it was, until none is left.
    loop {
        let (d, at) = match parse(&code) {
            Err(d) => match d.location.filter(|_| is_export(&d) || is_twice(&d)) {
                Some(at) => (d, at),
                None => return Err(wrong(d)),
            },
            Ok(_) => break,
        };
        if late() {
            return Err((Failure::new("LIMIT", "The time was up before the file was read."), None));
        }
        let mut start = offset(&code, at);
        if is_twice(&d) && !code[start..].starts_with("export ") {
            // This is the first of the two, in its statement. The second one is refused in its turn.
            start = code[..start].rfind("export").ok_or_else(|| wrong(d.clone()))?;
        }
        let Some(export) = Export::read(&code[start..]) else {
            if is_twice(&d) {
                return Err(wrong(d));
            }
            let failure = Failure::new("SYNTAX_ERROR", "This form of `export` is not known here.");
            return Err((failure.hint("Use `export { a, b }`."), d.location));
        };
        // With `export default` in its place the statement is whole only if one name is all it has.
        if let Some(length) = export.initial {
            let one = format!("{}export default _{}", &code[..start], &code[start + length..]);
            if parse(&one).is_err_and(|d| !is_export(&d) && !is_twice(&d)) {
                return Err((several(), d.location));
            }
        }
        if export.names.iter().any(|(name, _)| name == "__proto__") {
            let message = "`__proto__` cannot be exported, because it has a meaning of its own in every object.";
            return Err((Failure::new("SYNTAX_ERROR", message), d.location));
        }
        for (name, value) in export.names {
            if name != "*" && exports.iter().any(|(known, ..)| *known == name) {
                return Err((Failure::new("SYNTAX_ERROR", format!("Duplicated export '{name}'.")), d.location));
            }
            exports.push((name, value, at));
        }
        code.replace_range(start..start + export.instead.len(), &export.instead);
    }

    // Getters, because an export is the variable and not the value it had at the end of the file.
    let field = |(name, value, _): &(String, String, _)| match name.as_str() {
        "*" => format!("\n...(({{ default: _, ...rest }}) => rest)({value}),"),
        _ => format!("\nget {}() {{ return {value}; }},", serde_json::Value::from(name.as_str())),
    };
    // A name of the file's own goes before one from an `export *`.
    exports.sort_by_key(|(name, ..)| name != "*");
    let fields: String = exports.iter().map(field).collect();
    let module = parse(&format!("{code}return __mh.exports({{{fields}}});")).map_err(wrong)?;
    let exports = exports.into_iter().map(|(.., at)| at).collect();
    Ok((module, Source { name: name.to_owned(), lines, exports }))
}

/// Whether the parser stopped only because of an `export`.
fn is_export(d: &Diagnostic) -> bool {
    d.message_lossy().starts_with("SyntaxError: Exports aren't available")
}

/// Whether the parser found two exports of one name. It says where the first is.
fn is_twice(d: &Diagnostic) -> bool {
    let text = d.message_lossy();
    text.contains("multiple default exports") || text.starts_with("SyntaxError: Duplicated export")
}

/// What an anonymous default export is called in its file.
const DEFAULT: &str = "__mh_d";

fn several() -> Failure {
    Failure::new("SYNTAX_ERROR", "An `export` in front of a declaration can export one name here.")
        .hint("Leave it out there, and write `export { a, b }` at the end of the file.")
}

/// An `export` statement.
struct Export {
    /// What it exports, by the name it has outside, and the expression that is its value.
    names: Vec<(String, String)>,
    /// What to write over its start.
    instead: String,
    /// For a declaration with a value, the length up to its `=`.
    initial: Option<usize>,
}

impl Export {
    /// Reads the statement that `code` starts with.
    fn read(code: &str) -> Option<Export> {
        let mut at = Reader { code, at: 0 };
        if at.word()? != "export" {
            return None;
        }
        let blank = |to: usize| spaces(&code[..to]);
        let own = |name: &str, at: usize| {
            Some(Export { names: vec![(name.to_owned(), name.to_owned())], instead: blank(at), initial: None })
        };
        let body = at.next();
        if at.take("{") {
            let mut names = Vec::new();
            while !at.take("}") {
                let there = at.name()?;
                let name = if at.keyword("as") { at.name()? } else { there.clone() };
                names.push((name, there));
                if !at.take(",") && !at.sees("}") {
                    return None;
                }
            }
            return Some(match at.from()? {
                // The statement goes, and still keeps those around it apart.
                None => Export { names, instead: format!(";{}", &blank(at.at)[1..]), initial: None },
                Some((start, specifier)) => {
                    let value = |there| format!("__mh_import({specifier}, 2, {})", serde_json::Value::from(there));
                    let names = names.into_iter().map(|(name, there)| (name, value(there))).collect();
                    Export { names, instead: bare_import(&code[..start]), initial: None }
                }
            });
        }
        if at.take("*") {
            let name = if at.keyword("as") { at.name()? } else { "*".to_owned() };
            let (start, specifier) = at.from()??;
            let names = vec![(name, format!("__mh_import({specifier}, 1)"))];
            return Some(Export { names, instead: bare_import(&code[..start]), initial: None });
        }
        match at.word()? {
            word @ ("function" | "class" | "async") => {
                let name = at.declared(word)??;
                own(name, body)
            }
            "const" | "let" | "var" => {
                let Some(name) = at.word() else {
                    // A pattern: `export const { a, b } = ...`.
                    return Some(Export { names: Vec::new(), instead: String::new(), initial: Some(0) });
                };
                let mut export = own(name, body)?;
                let end = at.next();
                export.initial = if at.sees("=") { Some(end) } else { at.sees(",").then_some(0) };
                Some(export)
            }
            "default" => {
                let word_end = at.at;
                let value = at.next();
                let word = at.word().unwrap_or_default();
                let default = |value: &str, instead| {
                    Some(Export { names: vec![("default".into(), value.into())], instead, initial: None })
                };
                match at.declared(word) {
                    Some(Some(name)) => default(name, blank(value)),
                    // `export default function (` becomes `function __mh_d (`, which is no longer.
                    Some(None) => {
                        let word = if word == "async" && at.keyword("function") { "async function" } else { word };
                        let star = if word != "class" && at.take("*") { "*" } else { "" };
                        default(DEFAULT, fill(&code[..at.at], &format!("{word}{star} {DEFAULT}")))
                    }
                    // `const` and the name are as long as `export` and `default`.
                    None => {
                        let gap = &code["export".len()..word_end - "default".len()];
                        let instead = format!(" const{}{DEFAULT}={}", spaces(gap), spaces(&code[word_end..value]));
                        default(DEFAULT, instead)
                    }
                }
            }
            _ => None,
        }
    }
}

/// `import` in the place of an `export` from another file, so that the file is asked for there.
fn bare_import(code: &str) -> String {
    format!("import{}", spaces(&code["import".len()..]))
}

/// As many bytes of nothing, on as many lines.
fn spaces(code: &str) -> String {
    code.bytes().map(|b| if b == b'\n' { '\n' } else { ' ' }).collect()
}

/// `words` at the end of as many bytes and lines as `code` has.
fn fill(code: &str, words: &str) -> String {
    let lines = code.matches('\n').count();
    format!("{}{}{words}", "\n".repeat(lines), " ".repeat(code.len().saturating_sub(words.len() + lines)))
}

/// The place in the text of a line and a column, which counts as JavaScript does.
fn offset(code: &str, (line, column): (u32, u32)) -> usize {
    let start = code.split_inclusive('\n').take(line as usize - 1).map(str::len).sum::<usize>();
    let mut left = column as usize - 1;
    let before = code[start..].chars().take_while(|c| {
        let more = left > 0;
        left = left.saturating_sub(c.len_utf16());
        more
    });
    start + before.map(char::len_utf8).sum::<usize>()
}

/// Reads the words of an import or export statement.
#[derive(Clone, Copy)]
struct Reader<'a> {
    code: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    /// Goes to what comes next after spaces and comments, and says where that is.
    fn next(&mut self) -> usize {
        loop {
            let rest = &self.code[self.at..];
            let space = rest.len() - rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}').len();
            let comment = if rest.starts_with("//") {
                rest.find('\n').unwrap_or(rest.len())
            } else if rest.starts_with("/*") {
                rest.find("*/").map_or(rest.len(), |end| end + 2)
            } else {
                0
            };
            if space + comment == 0 {
                return self.at;
            }
            self.at += space.max(comment);
        }
    }

    fn sees(&mut self, mark: &str) -> bool {
        self.next();
        self.code[self.at..].starts_with(mark)
    }

    fn take(&mut self, mark: &str) -> bool {
        let found = self.sees(mark);
        if found {
            self.at += mark.len();
        }
        found
    }

    fn word(&mut self) -> Option<&'a str> {
        self.next();
        let rest = &self.code[self.at..];
        let is_part = |c: char| c.is_alphanumeric() || "_$".contains(c) || !c.is_ascii() && !c.is_whitespace();
        let end = rest.find(|c| !is_part(c)).unwrap_or(rest.len());
        self.at += end;
        (end > 0).then_some(&rest[..end])
    }

    fn keyword(&mut self, word: &str) -> bool {
        let mut ahead = *self;
        let found = ahead.word() == Some(word);
        if found {
            *self = ahead;
        }
        found
    }

    /// A string as it is written, with its quotes.
    fn quoted(&mut self) -> Option<&'a str> {
        self.next();
        let rest = &self.code[self.at..];
        let quote = rest.chars().next().filter(|c| ['"', '\''].contains(c))?;
        let mut escaped = false;
        let (end, _) = rest.char_indices().skip(1).find(|(_, c)| {
            let ends = !escaped && *c == quote || *c == '\n';
            escaped = !escaped && *c == '\\';
            ends
        })?;
        rest[end..].starts_with(quote).then_some(())?;
        self.at += end + 1;
        Some(&rest[..end + 1])
    }

    /// The name of something exported, which can be a string, but here not one with escapes.
    fn name(&mut self) -> Option<String> {
        match self.quoted() {
            Some(quoted) => Some(quoted[1..quoted.len() - 1].to_owned()).filter(|name| !name.contains('\\')),
            None => self.word().map(str::to_owned),
        }
    }

    /// `from "./file.js"`: where the string starts, and the string. `Some(None)` without `from`.
    fn from(&mut self) -> Option<Option<(usize, &'a str)>> {
        if !self.keyword("from") {
            return Some(None);
        }
        let start = self.next();
        self.quoted().map(|specifier| Some((start, specifier)))
    }

    /// The name in a declaration that starts with `word`, which was read: `Some(None)` if it has
    /// none, and nothing if this is an expression.
    fn declared(mut self, word: &str) -> Option<Option<&'a str>> {
        match word {
            "async" if !self.keyword("function") => return None,
            "async" | "function" => _ = self.take("*"),
            "class" => {}
            _ => return None,
        }
        Some(self.word().filter(|name| *name != "extends"))
    }
}

/// Writes the imports a script starts with as calls, because the script is the body of a function,
/// where JavaScript has no `import ... from`. Gives what to write where.
pub fn leading_imports(script: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut at = Reader { code: script, at: 0 };
    let mut edits = Vec::new();
    loop {
        // Before them there can be a directive, such as 'use strict'.
        while at.take(";") || edits.is_empty() && at.quoted().is_some() {}
        let start = at.next();
        let Some(calls) = import_statement(&mut at) else { return edits };
        let lines = script[start..at.at].matches('\n').count();
        edits.push((start..at.at, format!("{calls};{}", "\n".repeat(lines))));
    }
}

fn import_statement(at: &mut Reader<'_>) -> Option<String> {
    if !at.keyword("import") {
        return None;
    }
    let mut names = Vec::new(); // what each is called here, the kind of import, and the name there
    let specifier = match at.quoted() {
        Some(specifier) => specifier,
        None => {
            let mut more = true;
            if !at.sees("{") && !at.sees("*") {
                names.push((at.word()?.to_owned(), "0".to_owned()));
                more = at.take(",");
            }
            if more && at.take("*") {
                at.keyword("as").then_some(())?;
                names.push((at.word()?.to_owned(), "1".to_owned()));
            } else if more {
                at.take("{").then_some(())?;
                while !at.take("}") {
                    let there = at.name()?;
                    let here = if at.keyword("as") { at.word()?.to_owned() } else { there.clone() };
                    names.push((here, format!("2, {}", serde_json::Value::from(there))));
                    if !at.take(",") && !at.sees("}") {
                        return None;
                    }
                }
            }
            at.keyword("from").then_some(())?;
            at.quoted()?
        }
    };
    // `with { type: "json" }` says what the ending says.
    let mut with = *at;
    if with.keyword("with") && with.take("{") {
        while !with.take("}") {
            if !with.take(":") && !with.take(",") {
                with.name()?;
            }
        }
        *at = with;
    }
    at.take(";");
    if names.is_empty() {
        return Some(format!("__mh_import({specifier}, 3)"));
    }
    let calls: Vec<_> = names.iter().map(|(here, how)| format!("{here} = __mh_import({specifier}, {how})")).collect();
    Some(format!("const {}", calls.join(", ")))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use serde_json::{Value as Json, json};

    use super::*;
    use crate::host::{Class, Host, Method, Object, Prop, Value};
    use crate::policy::{Cap, Caps};
    use crate::{Job, Options, execute};

    /// A program with nothing in it, called as it is told.
    struct Nothing(&'static str);

    type Got = Result<Value, Failure>;

    impl Host for Nothing {
        fn name(&self) -> &'static str {
            self.0
        }
        fn namespaces(&self) -> Vec<(String, Object)> {
            Vec::new()
        }
        fn roots(&self) -> Result<Vec<(String, Value)>, Failure> {
            Ok(vec![("root".into(), Value::Str("the root".into()))])
        }
        fn class(&self, _: u32) -> Option<Arc<Class>> {
            None
        }
        fn class_of(&self, _: u32) -> Option<u32> {
            None
        }
        fn objects(&self) -> usize {
            0
        }
        fn get(&self, _: u32, _: &Class, _: &Prop) -> Got {
            Ok(Value::Null)
        }
        fn set(&self, _: u32, _: &Class, _: &Prop, _: Value) -> Result<(), Failure> {
            Ok(())
        }
        fn call(&self, _: u32, _: &Class, _: &Method, _: Vec<Value>, _: Vec<(String, Value)>) -> Got {
            Ok(Value::Null)
        }
        fn member(&self, _: u32, _: &str) -> Result<Option<Object>, Failure> {
            Ok(None)
        }
        fn same(&self, _: u32, _: u32) -> bool {
            false
        }
        fn describe(&self, _: &str, _: usize) -> Got {
            Ok(Value::Null)
        }
        fn missing(&self, _: &Class) -> String {
            String::new()
        }
    }

    /// A folder with a project in it, and a place beside that.
    struct Place(PathBuf);

    impl Place {
        fn new(files: &[(&str, &str)]) -> Place {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let name = format!("mahito-modules-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
            let place = Place(std::env::temp_dir().join(name));
            std::fs::create_dir_all(place.project()).unwrap();
            for (name, text) in files {
                let path = place.project().join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, text).unwrap();
            }
            place
        }

        fn project(&self) -> PathBuf {
            self.0.join("project")
        }

        fn run_with(&self, script: &str, change: impl Fn(&mut Options), program: &'static str) -> Json {
            let host: Arc<dyn Host> = Arc::new(Nothing(program));
            let mut options = Options { project: Some(self.project()), params: json!({}), ..Options::default() };
            change(&mut options);
            execute(&host, Job::Script(script), &options)
        }

        fn run(&self, script: &str) -> Json {
            let mut out = self.run_with(script, |_| (), "Mahito");
            assert_eq!(out["ok"], true, "{script}: {:#}", out["error"]);
            out["result"].take()
        }

        fn fails(&self, script: &str) -> Json {
            let mut out = self.run_with(script, |_| (), "Mahito");
            assert_eq!(out["ok"], false, "{script} should fail: {out:#}");
            out["error"].take()
        }

        /// The code of the error that importing a file ends with.
        fn refuses(&self, specifier: &str) -> String {
            let error = self.fails(&format!("await import({})", json!(specifier)));
            let message = error["message"].as_str().unwrap();
            assert!(!message.contains("SECRET"), "{message}");
            error["code"].as_str().unwrap().to_owned()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_script_imports_a_file() {
        let here = Place::new(&[
            ("holes.js", "export const M3 = 0.32\nexport function hole(d) { return d + M3 }\nexport default 'holes'\n"),
            ("sizes.json", r#"{ "M3": { "head": 5.5 }, "list": [1, 2] }"#),
            ("list.json", "[1, 2, 3]"),
            (
                "parts/lid.js",
                "import { M3 } from './screws/m3.mjs'\nimport { hole } from '../holes.js'\nexport const lid = () => hole(M3)",
            ),
            ("parts/screws/m3.mjs", "export { M3 } from '../../holes.js'"),
            ("parts/later.js", "export const later = async () => (await import('./screws/m3.mjs')).M3"),
            ("globals.js", "export const seen = [root, mm(10), ma.params.a, typeof ma.inspect]"),
        ]);
        assert_eq!(
            here.run("const m = await import('./holes.js')\nreturn [m.M3, m.hole(1), m.default]"),
            json!([0.32, 1.32, "holes"])
        );
        let whole = "// Some sizes\nimport name, { M3, hole as pitch } from './holes.js'; import * as all from \"./holes.js\"\n\
                     import sizes, { list } from './sizes.json' with { type: 'json' }\nimport './globals.js'\n\
                     return [name, M3, pitch(1), all.M3, sizes.M3.head, list]";
        assert_eq!(here.run(whole), json!(["holes", 0.32, 1.32, 0.32, 5.5, [1, 2]]));
        assert_eq!(here.run("return (await import('./list.json')).default"), json!([1, 2, 3]));
        // Of a file, from the folder that file is in, whenever it asks.
        assert_eq!(here.run("import { lid } from './parts/lid.js'\nreturn lid()"), json!(0.64));
        assert_eq!(
            here.run("const { later } = await import('./parts/later.js')\nawait null\nreturn await later()"),
            json!(0.32)
        );
        let out = here.run_with(
            "return (await import('./globals.js')).seen",
            |options| options.params = json!({ "a": 7 }),
            "Mahito",
        );
        assert_eq!(out["result"], json!(["the root", 1, 7, "function"]));
        // What is not a file is Psychoscript's to answer.
        let error = here.fails("await import('lodash')");
        assert!(error["message"].as_str().unwrap().contains("packages can't be installed"), "{error}");
    }

    #[test]
    fn exports_are_written_in_every_way() {
        let here = Place::new(&[
            (
                "all.js",
                "const s = `export const no = ${1}` // export const no = 1\n/* é */ export /* a */ let count = 1, _x\n",
            ),
            (
                "ways.js",
                "const s = `export const no = 1` // export const no = 2\n\
                 /* \u{e9}\u{1f600} */ export let count = 1; export const add = () => { count += 1 }\n\
                 export const re = /[,'\"]}/, late = 2\n",
            ),
            (
                "more.js",
                "const s = `export const no = 1` // export const no = 2\n\
                 /* \u{e9}\u{1f600} */ export let count = 1; export const add = () => { count += 1 }\n\
                 export const re = /[,'\"]}/.source\nexport var empty\nexport async function wait() { return 3 }\n\
                 export function* each() { yield 4 }\nexport class Part { size = 5 }\n\
                 const a = 6, b = 7; export { a, b as c, b as 'd e' }\nexport default class extends Part {}\n",
            ),
            ("star.js", "export * from './more.js'; export * as more from './more.js'\nexport const a = 'own'"),
            ("function.js", "export default\nfunction () { return new Error().stack }"),
            ("named.js", "export default async function name() { return name.name }"),
            ("arrow.js", "export default async () => 8"),
            ("object.js", "export  default { a: 1 }"),
            ("apart.js", "const a = () => 1\nlet b = a\nexport { b }\n(() => { b = 2 })()"),
            ("late.js", "const { a } = { a: 1 }; export const { b } = { b: 1 }"),
            ("both.js", "export default 1\nexport const a = 1, b = 2"),
        ]);
        let script = "const m = await import('./more.js')\nm.add()\nconst { value } = m.each().next()\n\
                      return [m.count, m.re, 'empty' in m, await m.wait(), value, new m.default().size, m.a, m.c, m['d e'], 'no' in m]";
        assert_eq!(here.run(script), json!([2, "[,'\"]}", true, 3, 4, 5, 6, 7, 7, false]));
        let star = "import * as m from './star.js'\nreturn [m.a, m.c, m.more.a, 'default' in m]";
        assert_eq!(here.run(star), json!(["own", 7, 6, false]));
        assert_eq!(here.run("return (await (await import('./named.js')).default())"), "name");
        assert_eq!(here.run("return (await (await import('./arrow.js')).default())"), 8);
        assert_eq!(here.run("return (await import('./object.js')).default.a"), 1);
        assert!(
            here.run("return (await import('./function.js')).default()").as_str().unwrap().contains("function.js:2:")
        );
        assert_eq!(here.run("return (await import('./apart.js')).b"), 2);
        // Two names in one go are not found out, and that is said instead of leaving one away.
        for (file, line, column) in [("ways.js", 3, 1), ("all.js", 2, 9), ("late.js", 1, 25), ("both.js", 2, 1)] {
            let error = here.fails(&format!("await import('./{file}')"));
            assert_eq!((&error["code"], &error["file"]), (&json!("SYNTAX_ERROR"), &json!(file)), "{error}");
            assert_eq!((&error["line"], &error["column"]), (&json!(line), &json!(column)), "{error}");
            assert!(error["hint"].as_str().unwrap().contains("export { a, b }"), "{error}");
        }
    }

    #[test]
    fn an_error_names_the_file_and_its_line() {
        let here = Place::new(&[
            ("lib/throws.js", "\n\nthrow new Error('no such size')"),
            ("lib/number.js", "throw 5"),
            ("lib/chain.js", "\nimport './throws.js'"),
            ("lib/syntax.js", "const key = 'SECRET'\nexport const b = a +* 2"),
            (
                "lib/calls.js",
                "export function f() {\n  return nope.x\n}\nexport const g = async () => {\n  await null\n  return nope.y\n}",
            ),
            ("lib/deny.js", "\n  __mh.fail('READ_ONLY', 'ours');\n  throw __mh.fail('READ_ONLY', 'ours')"),
            ("lib/missing.js", "export const here = 1\nexport { gone }\n"),
            ("lib/again.js", "export * from './missing2.js'\n\nexport { here, nope } from './missing2.js'"),
            ("lib/package.js", "\n\nimport x from 'lodash'"),
            ("lib/package2.js", "\n\nexport { x } from 'lodash'"),
            ("lib/package3.js", "export const f = () => {\n  return import('lodash')\n}"),
            ("lib/open.js", "export function f() {\n  return 1\n"),
            ("lib/proto.js", "\nexport const __proto__ = 1"),
            ("lib/waits.js", "export const a = await 1"),
            ("lib/returns.js", "return { a: 1 }"),
            ("lib/twice.js", "export const a = 1\nconst b = 2\nexport { b as a }"),
            ("lib/twice2.js", "export const c = 1, d = 2\nexport { d }\nexport { c }"),
            ("lib/twice3.js", "export default 1\nconst b = 2\nexport { b as default }"),
            (
                "lib/twice4.js",
                "const exports = 1\nexport {\n  exports }\n// export\nexport { exports }; export { exports }",
            ),
            ("lib/broken.json", "{\n  \"SECRET\": oops }"),
            ("lib/wants.js", "\nimport { hero } from './missing2.js'"),
            ("lib/missing2.js", "export const here = 1"),
            ("lib/empty.js", ""),
            ("lib/host.js", "const f = () => {\n  __mh_import('./empty.js', 2, 'x')\n}\nf()"),
        ]);
        for (script, file, line, message) in [
            ("\nawait import('./lib/throws.js')", "lib/throws.js", json!(3), "no such size"),
            ("import './lib/chain.js'", "lib/throws.js", json!(3), "no such size"),
            ("await import('./lib/number.js')", "lib/number.js", Json::Null, "Uncaught 5"),
            ("await import('./lib/syntax.js')", "lib/syntax.js", json!(2), "Unexpected token '*'"),
            ("const m = await import('./lib/calls.js')\n\n\nm.f()", "lib/calls.js", json!(2), "nope"),
            ("const m = await import('./lib/calls.js')\nawait m.g()", "lib/calls.js", json!(6), "nope"),
            ("await import('./lib/deny.js')", "lib/deny.js", json!(3), "ours"),
            ("await import('./lib/missing.js')", "lib/missing.js", json!(2), "gone"),
            ("await import('./lib/again.js')", "lib/again.js", json!(3), "no export 'nope'"),
            ("await import('./lib/package.js')", "lib/package.js", json!(3), "lodash"),
            ("await import('./lib/package2.js')", "lib/package2.js", json!(3), "lodash"),
            ("import { f } from './lib/package3.js'\n\n\nawait f()", "lib/package3.js", json!(2), "lodash"),
            ("await import('./lib/open.js')", "lib/open.js", json!(2), "ends before"),
            ("await import('./lib/proto.js')", "lib/proto.js", json!(2), "__proto__"),
            ("await import('./lib/waits.js')", "lib/waits.js", json!(1), "await"),
            ("await import('./lib/returns.js')", "lib/returns.js", Json::Null, "does not return"),
            ("await import('./lib/twice.js')", "lib/twice.js", json!(3), "Duplicated export 'a'"),
            ("await import('./lib/twice2.js')", "lib/twice2.js", json!(1), "can export one name"),
            ("await import('./lib/twice3.js')", "lib/twice3.js", json!(3), "Duplicated export 'default'"),
            ("await import('./lib/twice4.js')", "lib/twice4.js", json!(5), "Duplicated export 'exports'"),
            ("await import('./lib/broken.json')", "lib/broken.json", json!(2), "not JSON"),
            ("import './lib/host.js'", "lib/host.js", json!(2), "no export 'x'"),
            ("await import('./lib/wants.js')", "lib/wants.js", json!(2), "Did you mean 'here'"),
        ] {
            let error = here.fails(script);
            assert_eq!((&error["file"], &error["line"]), (&json!(file), &line), "{script}: {error}");
            let said = error["message"].as_str().unwrap();
            assert!(said.contains(message) && !said.contains("SECRET"), "{script}: {error}");
        }
        assert_eq!(here.run("return Object.keys(await import('./lib/empty.js'))"), json!([]));
        // An error of the script's own is still the script's.
        for script in [
            "import './lib/empty.js'\nnope",
            "try { await import('./lib/throws.js') } catch {}\nnope",
            "import './lib/empty.js'\nawait import('lodash')",
            "import './lib/empty.js'\nimport 'lodash'",
            "// one\nimport { nope } from './lib/empty.js'",
            "await import('./lib/empty.js')\nawait import('./lib/none.js')",
        ] {
            let error = here.fails(script);
            assert_eq!((&error["file"], &error["line"]), (&Json::Null, &json!(2)), "{script}: {error}");
        }
        let error = here.fails("import { a } from './lib/empty.js'\nconst b = a +* 2");
        assert!(error["message"].as_str().unwrap().contains("1 | import { a } from"), "{error}");
        let error = here.fails("const a = 1\nimport './lib/empty.js'");
        assert!(error["message"].as_str().unwrap().contains("before everything else"), "{error}");
    }

    #[test]
    fn a_file_runs_once_and_never_in_a_circle() {
        let here = Place::new(&[
            ("Count.js", "console.log('once'); export const list = []"),
            ("user.js", "import { list } from './Count.js'; list.push(1)"),
            ("throws.js", "console.log('threw'); throw new Error('no')"),
            ("a.js", "import './b.js'"),
            ("b.js", "import './c/c.js'"),
            ("c/c.js", "import '../b.js'"),
            ("self.js", "import './self.js'"),
            ("late/a.js", "import { b } from './b.js'\nexport const a = () => b()"),
            ("late/b.js", "export const b = async () => typeof (await import('./a.js')).a"),
        ]);
        let script = "import './user.js'\nconst m = await import('./c/../Count.js')\nm.list.push(2)\nreturn m.list";
        let out = here.run_with(script, |_| (), "Mahito");
        assert_eq!((&out["result"], &out["logs"]), (&json!([1, 2]), &json!(["once"])), "{out}");
        let twice =
            "for (let i = 0; i < 2; i++) try { await import('./throws.js') } catch (e) { console.log(e.message) }";
        assert_eq!(here.run_with(twice, |_| (), "Mahito")["logs"], json!(["threw", "no", "no"]));
        // Where the disk does not tell cases apart it is one file, and has one name.
        if here.project().join("count.js").exists() {
            let out = here.run_with("import './count.js'; import './Count.js'", |_| (), "Mahito");
            assert_eq!(out["logs"], json!(["once"]), "{out}");
        }
        let error = here.fails("import './a.js'");
        assert!(error["message"].as_str().unwrap().contains("b.js -> c/c.js -> b.js"), "{error}");
        assert_eq!((&error["file"], &error["line"]), (&json!("c/c.js"), &json!(1)), "{error}");
        assert!(here.fails("import './self.js'")["message"].as_str().unwrap().contains("self.js -> self.js"));
        // Asked for when both are there, it is no circle.
        assert_eq!(here.run("import { a } from './late/a.js'\nreturn await a()"), "function");
    }

    #[test]
    fn what_is_imported_has_the_limits_of_the_script() {
        let here = Place::new(&[
            ("loop.js", "while (true) {}"),
            ("heap.js", "const all = []; while (true) all.push(new Array(1000).fill(1))"),
            ("text.js", "__mh.service('stat', 'x')"),
            ("half.json", &format!("\"{}\"", "x".repeat(MAX_BYTES / 2))),
            ("other.json", &format!("\"{}\"", "x".repeat(MAX_BYTES / 2))),
            ("huge.js", &" ".repeat(MAX_BYTES + 1)),
        ]);
        let limited = |file: &str, limits: Json| {
            let script = format!("try {{ await import('./{file}') }} catch {{}}");
            here.run_with(&script, |options| options.limits = limits.clone(), "Mahito")["error"]["code"].clone()
        };
        assert_eq!(limited("loop.js", json!({ "timeout_ms": 200 })), "LIMIT");
        assert_eq!(limited("loop.js", json!({ "max_steps": 10_000 })), "LIMIT");
        assert_eq!(limited("heap.js", json!({ "max_heap_mb": 8 })), "LIMIT");
        assert_eq!(here.refuses("./text.js"), "DENIED");
        assert_eq!(here.refuses("./huge.js"), "LIMIT");
        assert_eq!(here.run("return (await import('./half.json')).default.length"), MAX_BYTES / 2);
        assert_eq!(here.fails("import './half.json'; import './other.json'")["code"], "LIMIT");
        // The time also holds for reading a file, which is outside of the script's.
        let many: String = (0..3000).map(|i| format!("export const a{i} = {i}\n")).collect();
        std::fs::write(here.project().join("many.js"), many).unwrap();
        let started = std::time::Instant::now();
        let out = here.run_with("await import('./many.js')", |o| o.limits = json!({ "timeout_ms": 100 }), "Mahito");
        assert_eq!(out["error"]["code"], "LIMIT", "{out}");
        assert!(started.elapsed().as_secs() < 5);
        // A long row of files ends before the stack does.
        for i in 0..100 {
            std::fs::write(here.project().join(format!("n{i}.js")), format!("import './n{}.js'", i + 1)).unwrap();
        }
        std::fs::write(here.project().join("n100.js"), "").unwrap();
        let error = here.fails("import './n0.js'");
        assert!(error["message"].as_str().unwrap().contains("call stack"), "{error}");
        assert_eq!(here.run("import './n97.js'\nreturn 1"), 1);
    }

    #[test]
    fn nothing_outside_the_project_is_imported() {
        let here = Place::new(&[
            ("m.js", "export const a = 1"),
            ("sub/n.js", "export { a } from '../m.js'"),
            ("sub/out.js", "import '../../other/m.js'"),
            ("notes.txt", "SECRET"),
            (".env", "SECRET"),
            ("binary.js", "\0SECRET"),
            ("folder.js/x.js", ""),
        ]);
        let other = here.0.join("other");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("m.js"), "SECRET").unwrap();
        std::fs::write(here.project().join("latin.js"), b"// \xe9 SECRET").unwrap();
        let absolute = other.join("m.js").to_string_lossy().into_owned();
        let own = here.project().join("m.js").to_string_lossy().into_owned();
        for outside in [
            "../other/m.js",
            "./sub/../../other/m.js",
            "./sub/out.js",
            "../m.js",
            "./../../../../../../../../../../etc/x.json",
            &absolute,
            &own,
            &format!("file://{absolute}"),
            &format!("FILE:{absolute}"),
            "~/m.js",
            "m.js",
            "sub/n.js",
            "https://example.com/m.js",
        ] {
            assert_eq!(here.refuses(outside), "OUTSIDE_PROJECT", "{outside}");
            // Being allowed other paths does not open them to an import.
            let script = format!("await import({})", json!(outside));
            let out = here.run_with(&script, |options| options.caps = Caps::none().with(Cap::Fs), "Mahito");
            assert_eq!(out["error"]["code"], "OUTSIDE_PROJECT", "{outside}");
        }
        for (odd, code) in [
            ("./notes.txt", "BAD_PARAMS"),
            ("./.env", "BAD_PARAMS"),
            ("./m", "BAD_PARAMS"),
            ("./", "BAD_PARAMS"),
            ("..", "OUTSIDE_PROJECT"),
            ("./m.js/", "BAD_PARAMS"),
            ("./m.js/../notes.txt", "BAD_PARAMS"),
            ("./m.js?x", "BAD_PARAMS"),
            ("./notes.txt?.js", "FILE_ERROR"),
            ("./notes.txt\0.js", "BAD_PARAMS"),
            ("./m.js\0", "BAD_PARAMS"),
            ("./sub\\n.js", "BAD_PARAMS"),
            ("..\\other\\m.js", "OUTSIDE_PROJECT"),
            ("./..\\..\\other\\m.js", "BAD_PARAMS"),
            ("./%2e%2e/other/m.js", "FILE_ERROR"),
            ("./%6d.js", "FILE_ERROR"),
            ("./folder.js", "FILE_ERROR"),
            ("./none.js", "FILE_ERROR"),
            ("./latin.js", "FILE_ERROR"),
            ("./binary.js", "SYNTAX_ERROR"),
        ] {
            assert_eq!(here.refuses(odd), code, "{odd:?}");
        }
        // Out and back in is in, as for every other path.
        assert_eq!(here.run("return (await import('../project/sub/../m.js')).a"), 1);
        assert_eq!(here.run("return (await import('./sub/n.js')).a"), 1);
        let none = here.run_with("await import('./m.js')", |options| options.project = None, "Mahito");
        assert_eq!(none["error"]["code"], "OUTSIDE_PROJECT");
        // Fusion may be on another machine, where these files are not.
        let there = here.run_with("await import('./none.js')", |_| (), "Fusion");
        assert!(there["error"]["hint"].as_str().unwrap().contains("machine Fusion runs on"), "{there}");
    }

    #[test]
    fn a_failed_import_is_remembered() {
        let quoted = "x".repeat(MAX_BYTES / 3);
        let here = Place::new(&[
            ("returns.js", "console.log('ran'); return 1"),
            ("once.js", "console.log('once')"),
            ("large.js", &format!("const a = +* 1 // {quoted}")),
            ("throws.js", "\nthrow new Error('no such size')"),
            ("number.js", "throw 5"),
            ("deep.json", &format!("{}{}", "[".repeat(80), "]".repeat(80))),
            ("deeper.json", &format!("{}{}", "[".repeat(60_000), "]".repeat(60_000))),
        ]);
        let four = |file: &str| format!("for (let i = 0; i < 4; i++) try {{ await import('./{file}') }} catch {{}}\n");
        assert_eq!(here.run_with(&four("returns.js"), |_| (), "Mahito")["logs"], json!(["ran"]));
        let error = here.fails(&format!("{}await import('./large.js')", four("large.js")));
        assert_eq!((&error["code"], &error["file"]), (&json!("SYNTAX_ERROR"), &json!("large.js")), "{error}");
        // Nor does a script get around it.
        let around = "import './once.js'\n__mh.import('./once.js', {})\nArray.prototype[0] = Object.prototype['once.js'] = 1\n\
                      try { __mh.global('%files', []) } catch (e) { console.log(e.code) }\nawait import('./once.js')";
        assert_eq!(here.run_with(around, |_| (), "Mahito")["logs"], json!(["once", "DENIED"]));

        // As deep as `JSON.parse` goes, and past that an error in that file.
        assert_eq!(here.run("return (await import('./deep.json')).default[0].length"), 1);
        let error = here.fails("await import('./deeper.json')");
        assert_eq!(error["file"], "deeper.json", "{error}");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("this JSON cannot be read here") && !message.contains("not JSON"), "{error}");

        // An error is known by itself and not by its words.
        for (file, own) in
            [("throws.js", "new Error('no such size')"), ("number.js", "5"), ("none.js", "new Error('x')")]
        {
            let error = here.fails(&format!("try {{ await import('./{file}') }} catch {{}}\nthrow {own}"));
            assert_eq!((&error["file"], &error["line"]), (&Json::Null, &json!(2)), "{error}");
        }
        let kept = "let e\ntry { await import('./throws.js') } catch (error) { e = error }\nawait null\nthrow e";
        let error = here.fails(kept);
        assert_eq!((&error["file"], &error["line"]), (&json!("throws.js"), &json!(2)), "{error}");
        let error = here.fails(&format!("{}import('./throws.js')\nawait import('./throws.js')", four("throws.js")));
        assert_eq!(error["file"], "throws.js", "{error}");
    }

    #[test]
    fn an_error_says_what_is_wrong_and_quotes_no_lines() {
        let here = Place::new(&[
            ("lib/holes.js", "// SECRET\n\nexport const a = plat // SECRET"),
            ("lib/pattern.js", "// SECRET\nconst a = /(/ // SECRET"),
            ("a.js", "export let a = 0; export const add = () => { a += 1 }"),
            (".json", "{ \"a\": 1 }"),
            ("accent.js", "export const cafe\u{301} = 1"),
        ]);
        let error = here.fails("import './lib/holes.js'");
        assert_eq!(error["message"], "ReferenceError: Unknown identifier 'plat'.");
        assert_eq!((&error["file"], &error["line"]), (&json!("lib/holes.js"), &json!(3)), "{error}");
        assert_eq!(here.refuses("./lib/pattern.js"), "SYNTAX_ERROR");
        // The second declaration is what is wrong, and the script is quoted as it was written.
        for own in ["const a = 2", "let a = 2", "var a", "const { a, b } = root"] {
            let error = here.fails(&format!("import {{ a }} from './a.js'\n{own}"));
            let message = error["message"].as_str().unwrap();
            assert!(
                message.contains("already been declared") && message.contains("import { a } from './a.js'"),
                "{error}"
            );
            assert_eq!((&error["code"], &error["line"]), (&json!("SYNTAX_ERROR"), &json!(2)), "{own}: {error}");
        }
        // As the guide says: a name is a copy, all of a file is not.
        let live = "import * as all from './a.js'; import { a, add } from './a.js'\nadd()\nreturn [a, all.a]";
        assert_eq!(here.run(live), json!([0, 1]));
        assert_eq!(here.run("return (await import('./.json')).a"), 1);
        assert_eq!(here.run("return Object.keys(await import('./accent.js'))"), json!(["cafe\u{301}"]));
        // A directive before an import, an escape in its path, and a bracket in what comes after it.
        let first = "'use strict'\nimport { a } from './\\u0061.js' with { type: '}' }; import b from './.json'\nreturn [a, b.a]";
        assert_eq!(here.run(first), json!([0, 1]));
        assert_eq!(here.run("'use strict'\nreturn (await import('./a.js')).a"), 0);
        // JSON is what `JSON.parse` makes of it.
        let same = "const all = JSON.parse(ma.params.text), { default: file } = await import('./proto.json')\n\
                    return [Object.keys(file), Object.getPrototypeOf(file) === Object.prototype, file.default, 1 / file.zero,\n\
                    JSON.stringify(file) === JSON.stringify(all), Object.keys(await import('./proto.json')).includes('__proto__')]";
        let text = r#"{ "__proto__": { "a": 1 }, "default": 2, "zero": -0, "big": 12345678901234567890, "zero2": 1e400, "a": 1, "a": 2 }"#;
        std::fs::write(here.project().join("proto.json"), text).unwrap();
        let out = here.run_with(same, |options| options.params = json!({ "text": text }), "Mahito");
        let keys = json!(["__proto__", "default", "zero", "big", "zero2", "a"]);
        assert_eq!(out["result"], json!([keys, true, 2, null, true, true]), "{out}");
    }

    #[test]
    fn a_script_cannot_change_how_it_ends() {
        let here = Place::new(&[("throws.js", "\nthrow new Error('no such size')")]);
        for change in ["catch = null", "then = null", "constructor = null"] {
            assert_eq!(here.run(&format!("Promise.prototype.{change}\nreturn 5")), 5, "{change}");
        }
        let error = here.fails("Promise.prototype.catch = null\nimport('./throws.js')\nawait import('./throws.js')");
        assert_eq!((&error["file"], &error["line"]), (&json!("throws.js"), &json!(2)), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_is_known_by_its_path() {
        // On Unix a backslash is a character like any other.
        let here = Place::new(&[
            ("x\\y/m.js", "export const a = 1\nexport const f = () => nope"),
            ("x/y/m.js", "export const a = 2"),
            ("one/m.js", "export const a = 3"),
        ]);
        let project = here.project();
        std::os::unix::fs::symlink("x\\y", project.join("s")).unwrap();
        let both = "const [a, b] = [await import('./s/m.js'), await import('./x/y/m.js')]\nreturn [a.a, b.a]";
        assert_eq!(here.run(both), json!([1, 2]));
        let error = here.fails("import { f } from './s/m.js'\nf()");
        assert_eq!((&error["file"], &error["line"]), (&json!("x\\y/m.js"), &json!(2)), "{error}");

        // A file with two names, which something else opens by the other one.
        std::fs::create_dir(project.join("two")).unwrap();
        std::fs::hard_link(project.join("one/m.js"), project.join("two/m.js")).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let refused = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    File::open(project.join("two/m.js")).unwrap();
                }
            });
            let started = std::time::Instant::now();
            let mut refused = 0;
            while started.elapsed() < std::time::Duration::from_millis(200) {
                let found = find("./one/m.js", None, Some(&project)).unwrap();
                refused += u32::from(found.read(MAX_BYTES).ok().as_deref() != Some("export const a = 3"));
            }
            stop.store(true, Ordering::Relaxed);
            refused
        });
        assert_eq!(refused, 0);

        // The other way macOS writes the path of most files, which `realpath` leaves as it is.
        #[cfg(target_os = "macos")]
        {
            let data =
                Path::new("/System/Volumes/Data").join(project.canonicalize().unwrap().strip_prefix("/").unwrap());
            assert!(data.is_dir());
            let there = |options: &mut Options| options.project = Some(data.clone());
            let out = here.run_with("return (await import('./s/m.js')).a", there, "Mahito");
            assert_eq!(out["result"], 1, "{out}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_followed_before_they_are_trusted() {
        use std::os::unix::fs::symlink;
        let here = Place::new(&[
            ("lib/m.js", "import { b } from './b.js'\nexport const a = b"),
            ("lib/b.js", "export const b = 1"),
            ("notes.txt", "SECRET"),
        ]);
        let (project, other) = (here.project(), here.0.join("other"));
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("m.js"), "SECRET").unwrap();
        for (to, link) in [
            (other.join("m.js"), "out.js"),
            (other.clone(), "out"),
            (other.join("none.js"), "dead.js"),
            (project.join("notes.txt"), "text.js"),
            (project.join("lib/m.js"), "in.js"),
            (project.join("loop.js"), "loop.js"),
        ] {
            symlink(to, project.join(link)).unwrap();
        }
        for outside in ["./out.js", "./out/m.js", "./out/none.js", "./dead.js", "./lib/../out/m.js", "./loop.js"] {
            assert_eq!(here.refuses(outside), "OUTSIDE_PROJECT", "{outside}");
        }
        assert_eq!(here.refuses("./text.js"), "BAD_PARAMS");
        // A link that is there by the time it is opened is not followed.
        let real = project.canonicalize().unwrap();
        assert!(open(&real.join("lib/m.js"), &project).is_ok());
        for link in ["in.js", "out.js", "out/m.js"] {
            assert!(open(&real.join(link), &project).is_err(), "{link}");
        }
        // A link inside is the file it leads to: loaded once, with its neighbours beside it.
        let same = "const [a, b] = [await import('./in.js'), await import('./lib/m.js')]\nreturn [a.a, a === b]";
        assert_eq!(here.run(same), json!([1, true]));
        // A pipe would be waited for.
        let pipe = std::process::Command::new("mkfifo").arg(project.join("pipe.js")).status().unwrap();
        assert!(pipe.success());
        assert_eq!(here.refuses("./pipe.js"), "FILE_ERROR");

        // Between the check and the reading, the file or its folder becomes a link that leads outside,
        // or the file a pipe.
        let read = |found: &Found| found.read(MAX_BYTES);
        let changed = |found: &Found| assert!(read(found).unwrap_err().message.contains("changed while"));
        let found = find("./lib/b.js", None, Some(&project)).unwrap();
        assert_eq!(read(&found).unwrap(), "export const b = 1");
        std::fs::remove_file(project.join("lib/b.js")).unwrap();
        symlink(other.join("m.js"), project.join("lib/b.js")).unwrap();
        changed(&found);
        std::fs::rename(project.join("pipe.js"), project.join("lib/b.js")).unwrap();
        assert!(read(&found).unwrap_err().message.contains("not a file"));
        let found = find("./lib/m.js", None, Some(&project)).unwrap();
        std::fs::rename(project.join("lib"), project.join("real")).unwrap();
        symlink(&other, project.join("lib")).unwrap();
        changed(&found);

        // And however fast another program changes it.
        std::fs::remove_file(project.join("lib")).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    std::fs::rename(project.join("real"), project.join("lib")).unwrap();
                    std::fs::rename(project.join("lib"), project.join("real")).unwrap();
                    symlink(&other, project.join("lib")).unwrap();
                    std::fs::remove_file(project.join("lib")).unwrap();
                }
            });
            let started = std::time::Instant::now();
            let (mut good, mut bad) = (0, 0);
            while started.elapsed() < std::time::Duration::from_millis(300) {
                match find("./lib/m.js", None, Some(&project)).and_then(|found| read(&found)) {
                    Ok(text) if text.contains("SECRET") => bad += 1,
                    Ok(_) => good += 1,
                    Err(_) => {}
                }
            }
            stop.store(true, Ordering::Relaxed);
            assert_eq!(bad, 0, "of {good}");
        });
    }
}
