//! Documents on disk, with the steps that led to them.
//!
//! A document is one file of JSON. Beside it, in `.mahito/history/<name>`, is a copy of it after
//! each step, which is what undo and redo move between. Nothing is lost by editing the file by
//! hand: that is noticed and counts as a step of its own.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mahito_model::Document;
use mahito_script::policy;
use serde_json::{Value as Json, json};

use crate::Failure;

pub const ENDING: &str = "mahito";
/// The most steps kept.
const STEPS: usize = 200;
/// How long to wait for another `ma` that is changing the same document.
const PATIENCE: Duration = Duration::from_secs(30);

pub fn cannot(what: &str, path: &Path) -> impl Fn(std::io::Error) -> Failure {
    let message = format!("{} cannot be {what}", path.display());
    move |e| Failure::new("FILE_ERROR", format!("{message}: {e}."))
}

/// Writes a file whole: whoever reads it finds the old text or the new one, never a part. Where
/// the path is a link to a file, that file is written.
pub fn write(path: &Path, text: &[u8]) -> Result<(), Failure> {
    let path = &path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let scratch = path.with_extension(format!("{}.new", std::process::id()));
    std::fs::write(&scratch, text).and_then(|()| std::fs::rename(&scratch, path)).map_err(cannot("written", path))
}

/// Makes a folder under `.mahito`, which keeps itself out of version control.
pub fn workspace(folder: &Path, inside: &str) -> Result<PathBuf, Failure> {
    let own = folder.join(".mahito");
    let path = own.join(inside);
    std::fs::create_dir_all(&path).map_err(cannot("made", &path))?;
    let ignore = own.join(".gitignore");
    if !ignore.exists() {
        write(&ignore, b"*\n")?;
    }
    Ok(path)
}

/// Has version control leave a file out, by the `.gitignore` beside it. Tells whether it did not before. A
/// design or a link may name a place that is in none of `folders`: nothing is written there.
pub fn ignore(file: &Path, folders: &[&Path]) -> Result<bool, Failure> {
    // Where it really is, as `..` behind a link is not where the link is. A new one is not there yet.
    let beside = |file: &Path| Some(file.parent()?.canonicalize().ok()?.join(file.file_name()?));
    let file = &file.canonicalize().ok().or_else(|| beside(file)).unwrap_or_else(|| file.to_owned());
    let name = file.file_name().and_then(|name| name.to_str()).filter(|name| !name.contains(['\n', '\r']));
    let name = name.ok_or_else(|| {
        Failure::new("FILE_ERROR", format!("{} has a name that no .gitignore can have.", file.display()))
            .hint("It may not be passed on, so version control has to leave it out. Give it another name.")
    })?;
    // What means something in a pattern is meant as it is.
    let escape = |c: char| if "\\*?[ ".contains(c) { format!("\\{c}") } else { c.to_string() };
    let line = format!("/{}", name.chars().map(escape).collect::<String>());
    let path = file.with_file_name(".gitignore");
    let path = folders.iter().find_map(|folder| policy::inside(&path, folder).ok()).ok_or_else(|| {
        Failure::new("OUTSIDE_PROJECT", format!("{} leads out of the project folder.", path.display()))
            .hint("A part that may not be passed on is named in it, so it has to be a file of the project.")
    })?;
    let own = file.with_file_name(".gitignore");
    if own.is_symlink() {
        return Err(Failure::new("FILE_ERROR", format!("{} is a link, and git follows none there.", own.display()))
            .hint("A part that may not be passed on is named in it. Put a file in its place."));
    }
    let mut text = match std::fs::read_to_string(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        text => text.map_err(cannot("read", &path))?,
    };
    if text.lines().any(|known| known == line) {
        return Ok(false);
    }
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    write(&path, format!("{text}{line}\n").as_bytes())?;
    Ok(true)
}

/// The documents in a folder, by name.
pub fn documents(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().filter_map(|e| Some(e.ok()?.path()));
    let mut found: Vec<PathBuf> =
        entries.filter(|p| p.is_file() && p.extension().is_some_and(|e| e == ENDING)).collect();
    found.sort();
    found
}

/// The path of a document someone named, who may have left the ending out.
pub fn with_ending(path: &Path) -> PathBuf {
    if path.extension().is_some_and(|e| e == ENDING) {
        return path.to_owned();
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(ENDING);
    path.with_file_name(name)
}

/// The document's name: its file's, without the ending.
pub fn stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn parse(path: &Path, text: &str) -> Result<Document, Failure> {
    Document::from_json(text).map_err(|e| {
        Failure::new("BAD_DOCUMENT", format!("{} is not a document Mahito can read: {e}", path.display()))
            .hint("If it was edited by hand, `ma undo` goes back to what it was before.")
    })
}

/// Tells one text of a document from another.
pub fn digest(text: &str) -> String {
    mahito_model::files::digest(text.as_bytes())
}

/// Whether a step is a pull. Before `diff`, `ma` did not note that, and only what it called the step
/// tells: a script could be labelled the same, but hardly by accident.
fn is_pull(step: &Json) -> bool {
    let what = step["what"].as_str().unwrap_or_default();
    step["pulled"].as_bool().unwrap_or_else(|| what.starts_with("pulled from ") && what.ends_with(" in Fusion"))
}

/// The document as it was after a step, or as it is now.
pub struct Moment {
    /// None for an edit made by hand that is no step yet.
    pub step: Option<u64>,
    pub what: String,
    pub text: String,
}

pub enum Since {
    Steps(Vec<Json>),
    /// So many steps were undone.
    TakenBack(usize),
    /// None of the contents is in the history any more.
    Unknown,
}

/// The steps of one document, held for as long as this exists.
pub struct Store {
    path: PathBuf,
    folder: PathBuf,
    index: Json,
    _lock: File,
}

impl Store {
    /// Takes hold of a document to change it, which may not be there yet.
    pub fn open(path: &Path) -> Result<Store, Failure> {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let folder = workspace(parent, &format!("history/{}", stem(path)))?;
        let lock = folder.join("lock");
        // Windows locks no file that is open only to be added to.
        let file =
            OpenOptions::new().create(true).read(true).append(true).open(&lock).map_err(cannot("opened", &lock))?;
        let started = Instant::now();
        while let Err(e) = file.try_lock() {
            match e {
                TryLockError::WouldBlock if started.elapsed() < PATIENCE => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                TryLockError::WouldBlock => {
                    let message = format!("Another ma is changing {}.", path.display());
                    return Err(Failure::new("BUSY", message).hint("Try again when it is done."));
                }
                TryLockError::Error(e) => return Err(cannot("locked", &lock)(e)),
            }
        }
        let index = std::fs::read(folder.join("index.json")).ok().and_then(|text| serde_json::from_slice(&text).ok());
        let index = index.filter(|i: &Json| i["steps"].is_array()).unwrap_or(json!({ "at": 0, "steps": [] }));
        Ok(Store { path: path.to_owned(), folder, index, _lock: file })
    }

    pub fn text(&self) -> Result<String, Failure> {
        std::fs::read_to_string(&self.path).map_err(cannot("read", &self.path))
    }

    fn steps(&mut self) -> &mut Vec<Json> {
        self.index["steps"].as_array_mut().expect("open made sure of the list")
    }

    fn at(&self) -> usize {
        let count = self.index["steps"].as_array().map_or(0, Vec::len);
        (self.index["at"].as_u64().unwrap_or(0) as usize).min(count.saturating_sub(1))
    }

    fn file(&self, step: usize) -> PathBuf {
        self.folder.join(self.index["steps"][step]["file"].as_str().unwrap_or("none"))
    }

    /// Adds a step after the current one. Those that were taken back are gone then.
    fn record(&mut self, text: &str, what: &str, pulled: bool) -> Result<(), Failure> {
        let keep = if self.steps().is_empty() { 0 } else { self.at() + 1 };
        let next = self.steps().iter().filter_map(|s| s["number"].as_u64()).max().unwrap_or(0) + 1;
        let mut gone: Vec<PathBuf> = (keep..self.steps().len()).map(|i| self.file(i)).collect();
        self.steps().truncate(keep);
        while self.steps().len() >= STEPS {
            gone.push(self.file(0));
            self.steps().remove(0);
        }
        let file = format!("{next:04}.json");
        write(&self.folder.join(&file), text.as_bytes())?;
        let time = mahito_script::now();
        self.steps().push(json!({ "number": next, "time": time, "what": what, "pulled": pulled, "file": file }));
        self.index["at"] = json!(self.steps().len() - 1);
        for file in gone {
            let _ = std::fs::remove_file(file);
        }
        Ok(())
    }

    /// Makes sure the document as it is now is one of the steps.
    fn notice(&mut self) -> Result<(), Failure> {
        let Ok(now) = self.text() else { return Ok(()) };
        if self.steps().is_empty() {
            return self.record(&now, "as it was found", false);
        }
        let known = std::fs::read_to_string(self.file(self.at())).unwrap_or_default();
        if known == now { Ok(()) } else { self.record(&now, "edited outside Mahito", false) }
    }

    fn write_index(&self) -> Result<(), Failure> {
        write(&self.folder.join("index.json"), format!("{:#}\n", self.index).as_bytes())
    }

    /// Writes the document as its next step, and tells that step's number. No change, no step.
    pub fn save(&mut self, document: &Document, what: &str) -> Result<u64, Failure> {
        self.keep(document, what, false)
    }

    /// The same for one that was read from a design in Fusion.
    pub fn save_pulled(&mut self, document: &Document, from: &str) -> Result<u64, Failure> {
        self.keep(document, &format!("pulled from {from} in Fusion"), true)
    }

    fn keep(&mut self, document: &Document, what: &str, pulled: bool) -> Result<u64, Failure> {
        self.notice()?;
        let text = document.to_json();
        if self.text().ok().as_ref() != Some(&text) {
            self.record(&text, what, pulled)?;
            write(&self.path, text.as_bytes())?;
        }
        self.write_index()?;
        let at = self.at();
        Ok(self.steps()[at]["number"].as_u64().unwrap_or(0))
    }

    /// Goes some steps back, or on if `steps` is positive, and tells how many there were to go.
    pub fn travel(&mut self, steps: i64) -> Result<u64, Failure> {
        self.notice()?;
        let (from, last) = (self.at() as i64, self.steps().len() as i64 - 1);
        let to = (from + steps).clamp(0, last.max(0));
        if to != from {
            let file = self.file(to as usize);
            let text = std::fs::read(&file).map_err(cannot("read", &file))?;
            write(&self.path, &text)?;
            self.index["at"] = json!(to);
        }
        self.write_index()?;
        Ok((to - from).unsigned_abs())
    }

    /// The digest of the document as it was last pushed or pulled.
    pub fn synced(&self) -> Option<&str> {
        self.index["synced"].as_str()
    }

    /// The design the document was last pulled from, by its id in Fusion.
    pub fn design(&self) -> Option<&str> {
        self.index["design"].as_str()
    }

    /// Notes what was pushed or pulled, and the design if it was pulled from one.
    pub fn sync(&mut self, content: &str, design: Option<&str>) -> Result<(), Failure> {
        self.notice()?;
        self.index["synced"] = json!(content);
        if let Some(design) = design {
            self.index["design"] = json!(design);
        }
        self.write_index()
    }

    /// How the document came from one of these contents to the present one.
    pub fn since(&mut self, contents: &[&str]) -> Result<Since, Failure> {
        self.notice()?;
        self.write_index()?;
        let at = self.at();
        let is = |step: &usize| {
            std::fs::read_to_string(self.file(*step)).is_ok_and(|text| contents.contains(&&*digest(&text)))
        };
        let steps = self.index["steps"].as_array().map_or(&[][..], Vec::as_slice);
        if let Some(from) = (0..=at).rev().find(is) {
            let told = |step: &Json| json!({ "step": step["number"], "what": step["what"] });
            return Ok(Since::Steps(steps[from + 1..=at].iter().map(told).collect()));
        }
        Ok((at + 1..steps.len()).find(is).map_or(Since::Unknown, |from| Since::TakenBack(from - at)))
    }

    /// Two states of the document, by the numbers of their steps: without `to` as it is now, and without
    /// `from` one step before that. Also whether it was read from Fusion in between.
    ///
    /// An edit made by hand is not made a step here, which would drop the steps that were undone.
    pub fn moments(&self, from: Option<u64>, to: Option<u64>) -> Result<([Moment; 2], bool), Failure> {
        let steps = self.index["steps"].as_array().map_or(&[][..], Vec::as_slice);
        let read = |i: usize| {
            let (file, what) = (self.file(i), steps[i]["what"].as_str().unwrap_or_default().to_owned());
            let text = std::fs::read_to_string(&file).map_err(cannot("read", &file))?;
            Ok::<_, Failure>(Moment { step: steps[i]["number"].as_u64(), what, text })
        };
        let find = |number: u64| {
            steps.iter().position(|step| step["number"] == number).ok_or_else(|| {
                Failure::new("BAD_PARAMS", format!("There is no step {number}."))
                    .hint("`ma history` lists the steps there are.")
            })
        };
        let now = self.text()?;
        let edited = steps.is_empty() || std::fs::read_to_string(self.file(self.at())).ok().as_ref() != Some(&now);
        // Behind the current step, as if the edit were one.
        let present = if edited && !steps.is_empty() { self.at() + 1 } else { self.at() };
        let last = to.map_or(Ok(present), find)?;
        let first = match (from, last.checked_sub(1)) {
            (Some(number), _) => find(number)?,
            (None, Some(before)) => before,
            (None, None) => {
                return Err(Failure::new("BAD_PARAMS", "There is no earlier step to compare with.")
                    .hint("Every `ma run` that changes something is one. `ma history` lists them."));
            }
        };
        let after = match to {
            None if edited => Moment { step: None, what: "edited outside Mahito".into(), text: now },
            _ => read(last)?,
        };
        // An edit by hand was made to the current step, whichever step it is compared with.
        let made_from = if after.step.is_some() { last } else { self.at() };
        let pulled = steps[first.min(made_from)..=first.max(made_from)].iter().skip(1).any(is_pull);
        Ok(([read(first)?, after], pulled))
    }

    pub fn history(&mut self) -> Result<Json, Failure> {
        self.notice()?;
        self.write_index()?;
        let at = self.at();
        let steps = self.steps().iter().enumerate().map(|(i, step)| {
            let mut out = json!({ "step": step["number"], "time": step["time"], "what": step["what"] });
            if i == at {
                out["current"] = json!(true);
            }
            out
        });
        Ok(steps.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mahito_model::units::Units;

    #[test]
    fn steps_go_back_and_forth() {
        let folder = std::env::temp_dir().join(format!("mahito-store-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("part.mahito");
        let named = |name: &str| Document::new(name, Units::Millimetres);
        let is = |path: &Path| parse(path, &std::fs::read_to_string(path).unwrap()).unwrap().name;

        let mut store = Store::open(&path).unwrap();
        for name in ["one", "two", "three"] {
            store.save(&named(name), name).unwrap();
        }
        assert_eq!(store.save(&named("three"), "nothing new").unwrap(), 3);
        assert_eq!((store.travel(-2).unwrap(), is(&path)), (2, "one".into()));
        assert_eq!((store.travel(-1).unwrap(), is(&path)), (0, "one".into()));
        assert_eq!((store.travel(1).unwrap(), is(&path)), (1, "two".into()));
        // A new step drops what was taken back.
        store.save(&named("four"), "four").unwrap();
        assert_eq!((store.travel(5).unwrap(), is(&path)), (0, "four".into()));
        drop(store);

        // What happened to the file in the meantime can be undone too, even if it broke it.
        std::fs::write(&path, "{").unwrap();
        let mut store = Store::open(&path).unwrap();
        assert_eq!((store.travel(-1).unwrap(), is(&path)), (1, "four".into()));
        let history = store.history().unwrap();
        let what: Vec<&str> = history.as_array().unwrap().iter().filter_map(|s| s["what"].as_str()).collect();
        assert_eq!(what, ["one", "two", "four", "edited outside Mahito"]);
        assert_eq!(history[2]["current"], true);

        for i in 0..STEPS + 5 {
            store.save(&named(&format!("n{i}")), "more").unwrap();
        }
        assert_eq!(store.history().unwrap().as_array().unwrap().len(), STEPS);
        let kept = std::fs::read_dir(&store.folder).unwrap().count();
        assert_eq!(kept, STEPS + 2, "one file for each step, the index and the lock");
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Comparing steps must not drop the ones that can be done again, as making a step would.
    #[test]
    fn two_moments_are_read_and_nothing_is_written() {
        let folder = std::env::temp_dir().join(format!("mahito-moments-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("part.mahito");
        let named = |name: &str| Document::new(name, Units::Millimetres);
        let mut store = Store::open(&path).unwrap();
        store.save(&named("one"), "one").unwrap();
        assert_eq!(store.moments(None, None).err().unwrap().code, "BAD_PARAMS", "nothing came before");
        for name in ["two", "three"] {
            store.save(&named(name), name).unwrap();
        }
        store.save_pulled(&named("four"), "four").unwrap();
        store.travel(-1).unwrap();
        let index = std::fs::read_to_string(store.folder.join("index.json")).unwrap();
        let steps = |from, to| {
            let ([before, after], pulled) = store.moments(from, to).unwrap();
            for moment in [&before, &after] {
                let own = parse(&path, &moment.text).unwrap().name;
                assert!(moment.what.contains(&own) || moment.step.is_none(), "{own} is not {}", moment.what);
            }
            (before.step, after.step, pulled)
        };
        assert_eq!(steps(None, None), (Some(2), Some(3), false), "the step it is at, not the one taken back");
        assert_eq!(steps(Some(1), None), (Some(1), Some(3), false));
        assert_eq!(steps(None, Some(2)), (Some(1), Some(2), false));
        assert_eq!(steps(Some(4), Some(2)), (Some(4), Some(2), true));
        assert_eq!(store.moments(Some(9), None).err().unwrap().code, "BAD_PARAMS");
        // An edit by hand counts as if it were a step, and is not made one.
        std::fs::write(&path, named("hand").to_json()).unwrap();
        assert_eq!(steps(None, None), (Some(3), None, false));
        assert_eq!(steps(Some(3), Some(3)), (Some(3), Some(3), false));
        // It was made to step 3, so the pull that was taken back lies between.
        assert_eq!(steps(Some(4), None), (Some(4), None, true));
        assert_eq!(std::fs::read_to_string(store.folder.join("index.json")).unwrap(), index);
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Whatever a script is called, it is no pull. Steps from before that was noted go by their names.
    #[test]
    fn only_a_pull_counts_as_one() {
        let step = |what: &str| json!({ "number": 2, "what": what });
        assert!(is_pull(&step("pulled from plate in Fusion")));
        assert!(!is_pull(&step("pulled from shelf.js")) && !is_pull(&step("plate.js")));
        let folder = std::env::temp_dir().join(format!("mahito-pulls-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut store = Store::open(&folder.join("part.mahito")).unwrap();
        for name in ["one", "two"] {
            store.save(&Document::new(name, Units::Millimetres), "pulled from shelf in Fusion").unwrap();
        }
        assert!(!store.moments(None, None).unwrap().1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_digest_is_the_same_everywhere() {
        assert_eq!(digest("a"), "af63dc4c8601ec8c"); // as FNV-1a is published
        assert_eq!(digest("{\r\n}\r\n"), digest("{\n}\n"));
        assert_ne!(digest("{\n}\n"), digest("{\n }\n"));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_one() {
        let folder = std::env::temp_dir().join(format!("mahito-link-to-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("shared")).unwrap();
        let (link, real) = (folder.join("part.mahito"), folder.join("shared/part.mahito"));
        std::fs::write(&real, Document::new("was", Units::Millimetres).to_json()).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        Store::open(&link).unwrap().save(&Document::new("is", Units::Millimetres), "more").unwrap();
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert!(std::fs::read_to_string(real).unwrap().contains("\"is\""));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_ending_is_added_once() {
        assert_eq!(with_ending(Path::new("a/plate")), Path::new("a/plate.mahito"));
        assert_eq!(with_ending(Path::new("plate.v2")), Path::new("plate.v2.mahito"));
        assert_eq!(with_ending(Path::new("plate.mahito")), Path::new("plate.mahito"));
    }
}
