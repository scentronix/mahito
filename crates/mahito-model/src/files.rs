//! The files a document names. It keeps where one is and a sum of what was in it, never the shape.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use mahito_kernel::{KernelError, step};

use crate::doc::{Component, Document, Import, What};
use crate::eval::ModelError;

type Result<T> = std::result::Result<T, ModelError>;

/// Why there is nothing to read.
#[derive(Clone, Debug)]
pub enum Closed {
    /// It is not in the project folder.
    Outside,
    Because(String),
}

impl From<&str> for Closed {
    fn from(why: &str) -> Closed {
        Closed::Because(why.to_owned())
    }
}

impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Closed::Outside => f.write_str("it is outside the project folder"),
            Closed::Because(why) => f.write_str(why),
        }
    }
}

/// Where the files of a document are.
pub trait Folder: Send + Sync {
    /// How the document names the file at `path`.
    fn name(&self, path: &str) -> std::result::Result<String, Closed>;
    /// What is in the file it names so.
    fn read(&self, name: &str) -> std::result::Result<Vec<u8>, Closed>;
}

/// What is in the files of a document. Each is read once, so all who ask in one command get the same.
#[derive(Clone, Default)]
pub struct Files(Option<Arc<Inner>>);

struct Inner {
    folder: Box<dyn Folder>,
    seen: Mutex<HashMap<String, Seen>>,
}

/// A file, or why it cannot be read.
type Seen = std::result::Result<Arc<Content>, Closed>;

struct Content {
    sum: String,
    bytes: Vec<u8>,
    /// What it says, once somebody asked.
    import: OnceLock<std::result::Result<Arc<step::Import>, KernelError>>,
}

impl Content {
    fn import(&self) -> Result<Arc<step::Import>> {
        Ok(self.import.get_or_init(|| step::read(&self.bytes).map(Arc::new)).clone()?)
    }
}

impl std::fmt::Debug for Files {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "Files" } else { "no files" })
    }
}

/// Tells one content from another, on any machine and in any version of Mahito (FNV-1a). How its lines
/// end is no part of it: version control may change that.
pub fn digest(bytes: &[u8]) -> String {
    let bytes = bytes.iter().filter(|b| **b != b'\r');
    let hash = bytes.fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

/// Whose files may not be passed on, by the author in them.
const SUPPLIERS: [(&str, &str); 1] = [("mcmaster", "McMaster-Carr")];

/// The supplier whose part it is by the author of the file, if it is one whose files may not be passed on.
pub fn supplier(author: &str) -> Option<String> {
    let author = author.to_ascii_lowercase();
    SUPPLIERS.iter().find(|(is, _)| author.contains(is)).map(|(_, name)| (*name).to_owned())
}

impl Files {
    pub fn new(folder: impl Folder + 'static) -> Files {
        Files(Some(Arc::new(Inner { folder: Box::new(folder), seen: Mutex::default() })))
    }

    fn seen(&self, name: &str, again: bool) -> Seen {
        let Some(inner) = &self.0 else { return Err("this design is in no folder".into()) };
        let mut seen = inner.seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if again {
            seen.remove(name);
        }
        let content = |bytes: Vec<u8>| Content { sum: digest(&bytes), bytes, import: OnceLock::new() };
        let read = || inner.folder.read(name).map(|bytes| Arc::new(content(bytes)));
        seen.entry(name.to_owned()).or_insert_with(read).clone()
    }

    /// What a document works out to depends on besides its text: what is in its files now.
    pub fn state(&self, doc: &Document) -> String {
        let imports = doc.timeline.iter().filter_map(|f| if let What::Import(i) = &f.what { Some(i) } else { None });
        let sum = |i: &Import| self.seen(&i.file, false).map_or("-".into(), |content| content.sum.clone());
        imports.map(|i| format!("{}\n", sum(i))).collect()
    }

    /// Looks at a file that is to be imported.
    pub fn import(&self, path: &str) -> Result<(Import, Arc<step::Import>)> {
        let cannot = |why: Closed| {
            let code = if matches!(why, Closed::Outside) { "OUTSIDE_PROJECT" } else { "FILE_ERROR" };
            ModelError::new(code, format!("{path} cannot be imported: {why}."))
        };
        let inner = self.0.as_ref().ok_or_else(|| cannot("this design is in no folder".into()))?;
        let file = inner.folder.name(path).map_err(cannot)?;
        let content = self.seen(&file, true).map_err(cannot)?;
        let read = content.import()?;
        Ok((Import { file, sum: content.sum.clone(), supplier: supplier(&read.author) }, read))
    }

    /// What an import left out of its file, in words. Nothing is known of one whose file is another now.
    pub fn left_out(&self, import: &Import) -> Vec<String> {
        let content = self.seen(&import.file, false).ok().filter(|content| content.sum == import.sum);
        let read = content.and_then(|content| content.import().ok());
        read.map_or(Vec::new(), |read| read.left_out.clone())
    }

    /// Reads the file of an import again, if it still is what it was.
    pub(crate) fn again(&self, import: &Import, component: &Component) -> Result<Arc<step::Import>> {
        let lost = |what: String| {
            let from = match &import.supplier {
                Some(supplier) if component.part_number.is_empty() => format!(" It is from {supplier}."),
                Some(supplier) => format!(" It is {} from {supplier}: download it there.", component.part_number),
                None => String::new(),
            };
            ModelError::new("MISSING_FILE", format!("{what}{from}"))
        };
        let file = &import.file;
        let content = self.seen(file, false).map_err(|why| lost(format!("{file} cannot be read: {why}.")))?;
        if content.sum != import.sum {
            return Err(lost(format!("{file} is no longer the file that was imported.")));
        }
        content.import()
    }
}
