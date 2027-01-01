//! What bodies are made of, and what they weigh for it.

use std::sync::Arc;

use mahito_kernel::{Brep, v3};
use mahito_model::ModelError;
use mahito_model::material::{COMMON, STEEL, STEEL_DENSITY, common};
use mahito_script::{Failure, Value};

use crate::brep::no_path;
use crate::{Args, Got, List, Obj, Path, State, needs_fusion};

/// The library of the materials that every document can take one from.
const LIBRARY: &str = "Mahito";
/// What Fusion calls the density among the properties of a material.
pub(crate) const DENSITY: &str = "structural_Density";
/// Fusion's id of the steel in a new design. A copy keeps the id of what it was copied from, and `push`
/// makes every other material by copying.
const ID: &str = "PrismMaterial-018";

/// One of the document's materials, or one of the library.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Material {
    name: String,
    listed: bool,
}

fn wrong(message: String) -> ModelError {
    ModelError::new("MODEL_ERROR", message)
}

/// How a script gets a material of its own.
fn hint(e: Failure) -> Failure {
    e.hint("design.materials.addByCopy(material, name) makes another, whose density can then be set.")
}

impl State {
    fn kg_per_m3(&self, material: &Material) -> Got<f64> {
        let found = if material.listed { common(&material.name) } else { self.model.doc.density(&material.name) };
        let gone = || Failure::new("LOST_REFERENCE", format!("There is no material '{}' any more.", material.name));
        found.ok_or_else(gone)
    }

    pub(crate) fn has_material(&self, material: &Material) -> bool {
        self.kg_per_m3(material).is_ok()
    }

    pub(crate) fn body_material(&self, body: &str) -> Obj {
        Obj::Material(Material { name: self.model.doc.material_of(body).to_owned(), listed: false })
    }

    /// As Fusion has it: that of the component's first body, or of the first part in it that has one.
    pub(crate) fn component_material(&self, component: &str) -> Option<Obj> {
        let first = self.model.bodies().iter().find(|b| b.component == component).map(|b| b.id.clone());
        first.map(|body| self.body_material(&body)).or_else(|| {
            let parts = self.children(component, &no_path());
            parts.iter().find_map(|part| self.component_material(&self.component_at(part)))
        })
    }

    /// The density of a body.
    pub(crate) fn kg_per_cm3(&self, body: &str) -> f64 {
        self.model.doc.density(self.model.doc.material_of(body)).unwrap_or_default() / 1e6
    }

    /// Several bodies as one, with what they weigh. Of surfaces only their area counts.
    pub(crate) fn mass(&self, parts: &[(Path, String, Arc<Brep>)]) -> Obj {
        let volume: f64 = parts.iter().map(|(_, _, b)| b.volume).sum();
        let area = parts.iter().map(|(_, _, b)| b.area).sum();
        let parts: Vec<_> = parts.iter().filter(|(_, _, b)| b.solid.open.is_none()).collect();
        if parts.is_empty() && area > 0.0 {
            return Obj::Mass { density: 0.0, volume, area, centre: v3(0.0, 0.0, 0.0) };
        }
        let first = parts.first().map_or_else(|| STEEL_DENSITY / 1e6, |(_, id, _)| self.kg_per_cm3(id));
        // All of one material, their volumes weigh as much.
        let even = parts.iter().all(|(_, id, _)| self.kg_per_cm3(id) == first);
        let weight = |id: &str, b: &Brep| if even { b.volume } else { b.volume * self.kg_per_cm3(id) };
        let whole: f64 = parts.iter().map(|(_, id, b)| weight(id, b)).sum();
        let centre = parts.iter().fold(v3(0.0, 0.0, 0.0), |c, (_, id, b)| c + b.centre * weight(id, b));
        let density = if even { first } else { whole / volume };
        Obj::Mass { density, volume, area, centre: if whole > 0.0 { centre * (1.0 / whole) } else { centre } }
    }

    pub(crate) fn material_items(&self, list: &List) -> Vec<Obj> {
        let material = |name: String, listed| Obj::Material(Material { name, listed });
        match list {
            List::Materials => self.model.doc.all_materials().into_iter().map(|m| material(m.name, false)).collect(),
            List::Listed => COMMON.iter().map(|(name, _)| material((*name).to_owned(), true)).collect(),
            List::Libraries => vec![Obj::Library],
            List::Properties(of) => vec![Obj::Density(of.clone())],
            _ => Vec::new(),
        }
    }

    pub(crate) fn material_name(&self, obj: &Obj) -> Option<String> {
        match obj {
            Obj::Material(m) => Some(m.name.clone()),
            Obj::Library => Some(LIBRARY.to_owned()),
            Obj::Density(_) => Some("Density".to_owned()),
            _ => None,
        }
    }

    pub(crate) fn get_material(&mut self, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        Ok(Some(match (obj, prop) {
            (Obj::Library, "materials") => self.put(Obj::List(List::Listed)),
            (Obj::Library | Obj::Material(_) | Obj::Density(_), "name") => {
                self.material_name(obj).unwrap_or_default().into()
            }
            (Obj::Material(m), "materialProperties") => self.put(Obj::List(List::Properties(m.clone()))),
            (Obj::Material(_), "id") => ID.into(),
            (Obj::Material(m), "isUsed") => (!m.listed && self.model.doc.is_used(&m.name)).into(),
            (Obj::Density(_), "id") => DENSITY.into(),
            (Obj::Density(m), "value") => self.kg_per_m3(m)?.into(),
            (Obj::Density(_), "units") => "KilogramPerCubicMeter".into(),
            (Obj::Density(m), "isReadOnly") => m.listed.into(),
            _ => return Ok(None),
        }))
    }

    pub(crate) fn set_material(&mut self, obj: &Obj, prop: &str, args: &Args) -> Got<bool> {
        let (Obj::Material(m) | Obj::Density(m)) = obj else { return Ok(false) };
        if m.listed {
            let message = format!("'{}' of Mahito's library cannot be changed.", m.name);
            return Err(hint(Failure::new("MODEL_ERROR", message)));
        }
        self.kg_per_m3(m)?;
        let (was, end) = (m.name.clone(), self.model.doc.timeline.len());
        match (obj, prop) {
            (Obj::Material(_), "name") => {
                let to = args.text(0)?.to_owned();
                if was == STEEL && to != STEEL {
                    return Err(hint(needs_fusion("Another name for the steel that everything is made of at first")));
                }
                self.change(end, |doc| doc.rename_material(&was, &to).map_err(wrong))?;
                // Those a script holds follow to the new name.
                for obj in &mut self.objects {
                    if let Obj::Material(m) | Obj::Density(m) | Obj::List(List::Properties(m)) = obj
                        && *m == (Material { name: was.clone(), listed: false })
                    {
                        m.name.clone_from(&to);
                    }
                }
            }
            (Obj::Density(_), "value") => {
                let to = args.num(0)?;
                self.change(end, |doc| doc.set_density(&was, to).map_err(wrong))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(crate) fn call_material(&mut self, obj: &Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        let end = self.model.doc.timeline.len();
        match (obj, name) {
            (Obj::List(List::Materials), "addByCopy") => {
                let from = self.material_in(args)?;
                let (density, name) = (self.kg_per_m3(&from)?, args.text(1)?.to_owned());
                self.change(end, |doc| doc.add_material(&name, density).map_err(wrong))?;
                Ok(Some(self.put(Obj::Material(Material { name, listed: false }))))
            }
            (Obj::List(List::Listed), "addByCopy") => {
                Err(hint(Failure::new("MODEL_ERROR", "Nothing can be added to Mahito's library.")))
            }
            (Obj::Material(m), "deleteMe") => {
                let used = self.model.doc.is_used(&m.name);
                if m.listed || used || m.name == STEEL {
                    let why = if used { "is in use" } else { "is always there" };
                    return Err(Failure::new("MODEL_ERROR", format!("'{}' cannot be deleted: it {why}.", m.name)));
                }
                let name = m.name.clone();
                self.change(end, |doc| {
                    doc.materials.retain(|m| m.name != name);
                    Ok(())
                })?;
                Ok(Some(true.into()))
            }
            _ => Ok(None),
        }
    }

    fn material_in(&self, args: &Args) -> Got<Material> {
        match self.obj(args, 0, "a Material")? {
            Obj::Material(m) => Ok(m),
            _ => Err(args.wrong(0, "a Material")),
        }
    }

    /// Makes a body, or all there is and will be in a component, of a material.
    pub(crate) fn make_of(&mut self, obj: &Obj, args: &Args) -> Got<()> {
        let material = self.material_in(args)?;
        let density = self.kg_per_m3(&material)?;
        let (mut bodies, mut inside) = (Vec::new(), Vec::new());
        match obj {
            Obj::Body(_, id) => bodies.push(id.to_string()),
            Obj::Component(id) => {
                let mut below = Vec::new();
                self.descendants(id, &no_path(), &mut below);
                inside = below.iter().map(|path| self.component_at(path)).chain([id.clone()]).collect();
                let all = self.model.bodies().iter().filter(|b| inside.contains(&b.component));
                bodies.extend(all.map(|b| b.id.clone()));
            }
            _ => {}
        }
        let name = material.name;
        self.change(self.model.doc.timeline.len(), |doc| {
            match doc.density(&name) {
                None => doc.add_material(&name, density).map_err(wrong)?,
                Some(own) if own != density => {
                    return Err(wrong(format!("The design has another '{name}', of {own} kg/m³.")));
                }
                Some(_) => {}
            }
            bodies.iter().for_each(|body| doc.make_of(body, &name));
            inside.iter().for_each(|component| doc.make_in(component, &name));
            Ok(())
        })
    }
}
