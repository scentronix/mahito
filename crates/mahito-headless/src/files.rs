//! Files of the project folder that a document is made from.

use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use mahito_kernel::step::Product;
use mahito_kernel::{Frame, Registry};
use mahito_model::doc::{self, What};
use mahito_model::files::{Closed, Folder};
use mahito_model::{ModelError, faces};
use mahito_script::{open, policy};
use serde_json::Value as Json;

use crate::export::{self, Part};
use crate::{Got, Obj, State, failure};

/// The most bytes that are read of one file.
const MOST: u64 = 256 << 20;

/// The folder a document is in, and the one its files have to stay in.
#[derive(Debug)]
pub struct Project {
    home: PathBuf,
    project: PathBuf,
}

impl Project {
    pub fn new(project: &Path, document: &Path) -> Project {
        let home = document.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
        Project { home: real(home), project: real(project) }
    }

    fn inside(&self, path: &Path) -> Result<PathBuf, Closed> {
        policy::inside(path, &self.project).map_err(|_| Closed::Outside)
    }
}

impl Folder for Project {
    fn name(&self, path: &str) -> Result<String, Closed> {
        let there = self.inside(&self.project.join(path))?;
        let there = there.canonicalize().map_err(|_| "there is no such file")?;
        let mut home = self.home.components().peekable();
        let mut rest = there.components().peekable();
        while home.peek().is_some() && home.peek() == rest.peek() {
            home.next();
            rest.next();
        }
        let up = home.map(|_| "..");
        let down = rest.map(|part| match part {
            Component::Normal(name) => name.to_str().ok_or("its name cannot be written down".into()),
            _ => Err(Closed::Outside),
        });
        Ok(up.map(Ok).chain(down).collect::<Result<Vec<_>, _>>()?.join("/"))
    }

    fn read(&self, name: &str) -> Result<Vec<u8>, Closed> {
        let path = self.inside(&self.home.join(name))?;
        let because = |e: std::io::Error| match e.kind() {
            std::io::ErrorKind::NotFound => "there is no such file".into(),
            _ => Closed::Because(e.to_string()),
        };
        // From here on it is the open file that is asked, because the path may lead elsewhere by now.
        let file = open(&path, &self.project).map_err(because)?;
        if !file.metadata().map_err(because)?.is_file() {
            return Err("it is not a file".into());
        }
        let mut bytes = Vec::new();
        file.take(MOST + 1).read_to_end(&mut bytes).map_err(because)?;
        if bytes.len() as u64 > MOST {
            return Err(Closed::Because(format!("it has more than {} MB", MOST >> 20)));
        }
        Ok(bytes)
    }
}

/// The number and the description of a part: from the name of its file, `6661K82_Ball Bearing.STEP`,
/// and otherwise from what is in it.
fn told(file: &str, product: &Product) -> (String, String) {
    let stem = stem(file);
    if let Some((number, description)) = stem.split_once('_') {
        let is_number = number.chars().any(|c| c.is_ascii_digit())
            && number.chars().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase() || "-.".contains(c));
        let description = description.replace('_', " ").trim().to_owned();
        if is_number && !description.is_empty() {
            return (number.to_owned(), description);
        }
    }
    // Without a number of their own, programs write the name twice.
    let number = if product.number == product.name { String::new() } else { product.number.clone() };
    (number, product.description.clone())
}

fn stem(file: &str) -> &str {
    let name = file.rsplit('/').next().unwrap_or(file);
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// The STEP file for bodies that `ma pull` told by their faces, as the part they are in. The same bodies make
/// the same file, whenever they are pulled.
pub fn written(bodies: &Json, part: &mahito_model::doc::Component) -> Result<String, ModelError> {
    let mut parts = Vec::new();
    for body in bodies.as_array().into_iter().flatten() {
        let (_, brep) = faces::read(body)?.plan(&mut Registry::default())?.solid(|f| f.to_string().into())?;
        parts.push(Part { name: body["name"].as_str().unwrap_or_default().to_owned(), brep: Arc::new(brep) });
    }
    let whole = export::Product {
        name: part.name.clone(),
        number: part.part_number.clone(),
        description: part.description.clone(),
        bodies: parts,
        children: Vec::new(),
    };
    Ok(export::step(&[whole], "1970-01-01T00:00:00")?)
}

impl State {
    /// Places what is in a STEP file in a component, as one new component with all its bodies.
    pub(crate) fn import(&mut self, path: &str, parent: &str) -> Got<Obj> {
        // The document does not get it, so a push would not bring it to Fusion.
        const REFUSED: &str =
            "Another export of the part may do. Or import it in Fusion, by a script for `ma fusion run`.";
        self.imported(path, parent).map_err(|e| match e.code {
            "NEEDS_FUSION" | "MODEL_ERROR" => e.hint(REFUSED),
            _ => e,
        })
    }

    fn imported(&mut self, path: &str, parent: &str) -> Got<Obj> {
        let (import, read) = self.model.files().import(path).map_err(failure)?;
        let (part_number, description) = told(&import.file, &read.product);
        let name = if read.product.name.is_empty() { stem(&import.file) } else { &read.product.name };
        let before = self.model.clone();
        let end = before.doc.timeline.len();
        let made = self.new_component(name, parent).and_then(|places| {
            self.change(end, |doc| {
                if let Some(c) = doc.components.iter_mut().find(|c| c.id == places) {
                    (c.part_number, c.description) = (part_number, description);
                }
                Ok(())
            })?;
            let placed = self.place(parent, places.clone(), Frame::WORLD)?;
            self.add_feature(&places, What::Import(import))?;
            Ok(placed)
        });
        if made.is_err() {
            self.model = before;
        }
        made
    }

    /// Makes a component, which is nowhere yet. Fusion calls it Component1 if nobody says how.
    pub(crate) fn new_component(&mut self, name: &str, parent: &str) -> Got<String> {
        let end = self.model.doc.timeline.len();
        self.change(end, |document| {
            // In a document from `ma pull` the ids can be ahead of the numbers in the names.
            let (n, id) = loop {
                let n = document.count("Component");
                let id = format!("c{n}");
                if document.component(&id).is_none() {
                    break (n, id);
                }
            };
            let name = if name.is_empty() { format!("Component{n}") } else { name.to_owned() };
            let name = document.free_component_name(&name, &id);
            // What comes in it will be of the same as in the component it is made in.
            let material = document.component(parent).and_then(|c| c.material.clone());
            document.components.push(doc::Component { material, ..doc::Component::new(&id, &name) });
            Ok(id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_called_after_its_file() {
        let of = |file: &str| told(file, &Product::default());
        let is = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(of("parts/6661K82_Ball Bearing.STEP"), is("6661K82", "Ball Bearing"));
        assert_eq!(of("91290A115_Black-Oxide_Screw.step"), is("91290A115", "Black-Oxide Screw"));
        for name in ["motor_mount.step", "v2_final.step", "Motor.step", "6661K82_.step", "a_b/plate.step"] {
            assert_eq!(of(name), is("", ""), "{name}");
        }
        let product = |number: &str| Product { number: number.into(), name: "Pin".into(), description: "steel".into() };
        assert_eq!(told("pin.step", &product("P-7")), is("P-7", "steel"));
        assert_eq!(told("pin.step", &product("Pin")), is("", "steel"));
    }
}
