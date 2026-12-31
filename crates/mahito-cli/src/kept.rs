//! Designs that are worked out, kept in `~/.mahito/worked-out`, so that the next command does not have to
//! do it again.
//!
//! They are not beside the documents, because a project can come from somebody else: what is read here
//! goes for the design, so only `ma` itself may have written it. Nothing depends on these files. One is
//! used only for the same text of a document with the same in the files it names and the same build of
//! `ma`, and any that does not read, for whatever reason, is as good as none.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use mahito_kernel::Keep;
use mahito_model::Model;

use crate::store;

/// What a file begins with: whose it is, and which build wrote it.
const HEAD: &str = concat!("mahito worked-out ", env!("CARGO_PKG_VERSION"), " ", env!("MAHITO_BUILD"), "\n");
/// The most bytes in one file.
const FILE: u64 = 64 << 20;
/// The most files kept, of all projects together, and the most bytes in them. Those not used the
/// longest go first.
const FILES: usize = 256;
const BYTES: u64 = 256 << 20;

/// Where they are kept. Nowhere if Mahito's own folder is not known from the root on: from the current
/// folder on, it would be in the project.
pub fn folder() -> Option<PathBuf> {
    Some(mahito_link::home()).filter(|home| home.is_absolute()).map(|home| home.join("worked-out"))
}

/// The name goes by the text alone, so a document that was copied or moved finds it too.
fn name(text: &str) -> String {
    store::digest(&format!("{HEAD}{text}"))
}

/// Whether [`write`] gives out this name, to a file that is done or to one that is not.
fn is_own(name: &str) -> bool {
    let (sum, rest) = name.split_at_checked(16).unwrap_or_default();
    let digits = |text: &str, radix| !text.is_empty() && text.chars().all(|c| c.is_digit(radix));
    let unfinished = || rest.strip_prefix('.')?.strip_suffix(".new");
    digits(sum, 16) && (rest.is_empty() || unfinished().is_some_and(|process| digits(process, 10)))
}

/// Tells of damage. Whatever is changed in one place always gives another sum.
fn sum(bytes: &[u8]) -> u64 {
    let word = |chunk: &[u8]| {
        let mut word = [0; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        u64::from_le_bytes(word)
    };
    let start = bytes.len() as u64;
    bytes.chunks(8).fold(start, |sum, chunk| (sum ^ word(chunk)).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29))
}

/// The model that a document with this text works out to, if it is kept. `files` is their state.
pub fn read(folder: &Path, text: &str, files: &str) -> Option<Model> {
    let key = format!("{text}{files}");
    let path = folder.join(name(&key));
    // Asked before it is opened, because a pipe would then wait for somebody to write to it.
    let about = path.symlink_metadata().ok()?;
    if !about.is_file() || about.len() > FILE {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let (told, body) = bytes.strip_prefix(HEAD.as_bytes())?.split_first_chunk()?;
    if u64::from_le_bytes(*told) != sum(body) {
        return None;
    }
    let mut rest = body;
    // Another text can have the same name.
    String::take(&mut rest).filter(|whole| *whole == key)?;
    let model = Model::unpacked(text, rest)?;
    // It was used now.
    let _ = File::options().append(true).open(&path).and_then(|file| file.set_modified(SystemTime::now()));
    Some(model)
}

/// Keeps what the text of a document works out to. Where that cannot be written, it is not kept.
pub fn write(folder: &Path, text: &str, files: &str, model: &Model) {
    let Some(packed) = model.packed() else { return };
    let text = &format!("{text}{files}");
    let mut body = Vec::with_capacity(text.len() + packed.len() + 8);
    text.to_owned().put(&mut body);
    body.extend(packed);
    let bytes = [HEAD.as_bytes(), &sum(&body).to_le_bytes(), &body].concat();
    if bytes.len() as u64 > FILE {
        return;
    }
    let (mut maker, mut options) = (DirBuilder::new(), OpenOptions::new());
    // Not what Mahito's own folder is in: without that, there is nobody to keep it for.
    maker.recursive(false);
    options.write(true).create_new(true);
    // Designs of all projects are together here, so nobody else may look.
    #[cfg(unix)]
    {
        std::os::unix::fs::DirBuilderExt::mode(&mut maker, 0o700);
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    for folder in [folder.parent(), Some(folder)].into_iter().flatten() {
        let _ = maker.create(folder);
    }
    // Not yet under its own name, so whoever reads finds all of it or nothing.
    let name = name(text);
    let scratch = folder.join(format!("{name}.{}.new", std::process::id()));
    let _ = std::fs::remove_file(&scratch);
    let written = options.open(&scratch).and_then(|mut file| file.write_all(&bytes));
    if written.and_then(|()| std::fs::rename(&scratch, folder.join(name))).is_err() {
        let _ = std::fs::remove_file(&scratch);
    }
    tidy(folder);
}

/// Also takes away what a `ma` that was killed left half written, and nothing that is not from `ma`.
fn tidy(folder: &Path) {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter(|entry| entry.file_name().to_str().is_some_and(is_own))
        .filter_map(|entry| {
            let about = entry.metadata().ok().filter(|about| about.is_file())?;
            Some((about.modified().ok()?, about.len(), entry.path()))
        })
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    let mut bytes = 0;
    for (i, (_, size, path)) in files.into_iter().enumerate() {
        bytes += size;
        if i >= FILES || bytes > BYTES {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mahito_model::Document;
    use mahito_model::doc::{Feature, Plane, PlaneRef, Quantity, What};
    use mahito_model::units::Units;
    use std::time::Duration;

    /// A folder for the test that asks, which is not there yet, in one that is.
    fn place(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("mahito-kept-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        home.join("worked-out")
    }

    /// A document with so many planes in it, and what it works out to.
    fn planes(count: usize) -> (String, Model) {
        let mut doc = Document::new("planes", Units::Millimetres);
        doc.timeline.extend((1..=count).map(|i| Feature {
            id: format!("f{i}"),
            name: format!("Plane{i}"),
            component: "root".into(),
            suppressed: false,
            what: What::Plane(Plane {
                from: PlaneRef::Origin("XY".into()),
                offset: Quantity { name: format!("d{i}"), expression: "5 mm".into() },
            }),
        }));
        (doc.to_json(), Model::new(doc).unwrap())
    }

    fn sealed(body: &[u8]) -> Vec<u8> {
        [HEAD.as_bytes(), &sum(body).to_le_bytes(), body].concat()
    }

    #[test]
    fn only_what_is_whole_is_read() {
        let here = place("whole");
        let (nothing, empty) = planes(0);
        write(&here, &nothing, "", &empty);
        assert!(!here.exists(), "a document without features is worked out in no time");
        let (text, model) = planes(1);
        assert!(read(&here, &text, "").is_none());
        write(&here, &text, "", &model);
        assert_eq!(read(&here, &text, "").unwrap().packed(), model.packed());
        assert!(read(&here, &format!("{text} "), "").is_none());
        assert!(read(&here, &text, "-\n").is_none(), "a file it names is gone");

        let path = here.join(name(&text));
        let whole = std::fs::read(&path).unwrap();
        for at in 0..whole.len() {
            std::fs::write(&path, &whole[..at]).unwrap();
            assert!(read(&here, &text, "").is_none(), "cut off at {at}");
            let mut damaged = whole.clone();
            damaged[at] ^= 1;
            std::fs::write(&path, damaged).unwrap();
            assert!(read(&here, &text, "").is_none(), "damaged at {at}");
        }

        // More than is ever written, though what it begins with is right.
        std::fs::write(&path, &whole).unwrap();
        File::options().write(true).open(&path).unwrap().set_len(FILE + 1).unwrap();
        assert!(read(&here, &text, "").is_none(), "too long");
        #[cfg(unix)]
        {
            std::fs::remove_file(&path).unwrap();
            assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
            assert!(read(&here, &text, "").is_none(), "and it does not wait for the pipe");
        }
        std::fs::remove_dir_all(here.parent().unwrap()).unwrap();
    }

    #[test]
    fn what_is_of_another_text_is_not_used() {
        let here = place("other");
        let ((text, model), (other, larger)) = (planes(1), planes(3));
        write(&here, &other, "", &larger);
        std::fs::rename(here.join(name(&other)), here.join(name(&text))).unwrap();
        assert!(read(&here, &text, "").is_none(), "it has the name of another");

        // One that says it is of this text, and has more features.
        let mut body = Vec::new();
        text.put(&mut body);
        std::fs::write(here.join(name(&text)), sealed(&[&body[..], &larger.packed().unwrap()].concat())).unwrap();
        assert!(read(&here, &text, "").is_none(), "its features are not those of the text");
        std::fs::write(here.join(name(&text)), sealed(&[&body[..], &model.packed().unwrap()].concat())).unwrap();
        assert!(read(&here, &text, "").is_some());
        std::fs::remove_dir_all(here.parent().unwrap()).unwrap();
    }

    #[test]
    fn those_not_used_the_longest_go_first() {
        let here = place("many");
        let (text, model) = planes(1);
        write(&here, &text, "", &model);
        let old = |name: &str, bytes: u64, age: u64| {
            let file = File::create(here.join(name)).unwrap();
            file.set_len(bytes).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        };
        // Two were left by one that was killed, and the others are not from `ma`.
        old(&format!("{:016x}.77.new", 1), 1, 5000);
        old(&format!("{:016x}.77.new", 2), 1, 10);
        let others = ["notes.txt", "0000000000000001.txt", "0000000000000001.x.new", "mahito.77.new"];
        others.iter().for_each(|name| old(name, 1, 9000));
        (0..FILES as u64 - 2).for_each(|i| old(&format!("{:016x}", 0xa00 + i), 1, 100 + i));
        write(&here, &text, "", &model);
        let there = |name: &str| here.join(name).exists();
        assert!(!there(&format!("{:016x}.77.new", 1)) && there(&format!("{:016x}.77.new", 2)));
        assert!((0..FILES as u64 - 2).all(|i| there(&format!("{:016x}", 0xa00 + i))));

        // All together they are too large, but for the latest three.
        (0..4).for_each(|i| old(&format!("{:016x}", 0xb00 + i), BYTES / 4, 1 + i));
        write(&here, &text, "", &model);
        assert!((0..3).all(|i| there(&format!("{:016x}", 0xb00 + i))) && !there(&format!("{:016x}", 0xb03)));
        assert!(others.iter().all(|name| there(name)), "what is not from ma stays");
        assert_eq!(std::fs::read_dir(&here).unwrap().count(), others.len() + 4);
        assert!(read(&here, &text, "").is_some(), "the latest stays");
        std::fs::remove_dir_all(here.parent().unwrap()).unwrap();
    }

    #[test]
    fn without_a_home_nothing_is_kept() {
        let here = place("nowhere").join("deeper/worked-out");
        let (text, model) = planes(1);
        write(&here, &text, "", &model);
        assert!(read(&here, &text, "").is_none());
        let home = here.ancestors().nth(3).unwrap();
        assert_eq!(std::fs::read_dir(home).unwrap().count(), 0, "and no folder is made for it");
        std::fs::remove_dir_all(home).unwrap();
    }
}
