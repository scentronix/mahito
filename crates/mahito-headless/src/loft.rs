//! Lofts: their sections, while a loft is being put together and once it is made.

use mahito_model::doc::{EndCondition, Loft, Quantity, Section, Through, What};
use mahito_model::units::Kind;
use mahito_script::{Failure, Value};

use crate::features::{Input, plain};
use crate::{Args, Got, Obj, State, ValueIn, needs_fusion};

/// Whose sections they are.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum LoftOf {
    Input(u32),
    Feature(String),
}

/// A section of a loft that is being put together.
#[derive(Clone, Debug)]
pub(crate) struct Given {
    /// It keeps this when others go or change places.
    key: u32,
    entity: Value,
    through: Through,
    end: Option<GivenEnd>,
}

/// An end condition with the values it was given, which a script can ask for again.
#[derive(Clone, Debug)]
struct GivenEnd {
    condition: EndCondition,
    angle: Option<Value>,
    weight: Value,
}

impl Given {
    pub(crate) fn section(&self) -> Section {
        Section { through: self.through.clone(), end: self.end.as_ref().map(|end| end.condition.clone()) }
    }
}

const SECTION: &str = "a Profile, an ObjectCollection of profiles that touch, a flat BRepFace or a SketchPoint";

impl State {
    fn given(&self, of: &LoftOf) -> &[Given] {
        match of {
            LoftOf::Input(handle) => match self.at(*handle) {
                Ok(Obj::Input(input)) => &input.sections,
                _ => &[],
            },
            LoftOf::Feature(_) => &[],
        }
    }

    /// The sections, each with what it is known by.
    fn sections(&self, of: &LoftOf) -> Vec<(u32, Section)> {
        match of {
            LoftOf::Input(_) => {
                let section = |g: &Given| (g.key, g.section());
                self.given(of).iter().map(section).collect()
            }
            LoftOf::Feature(id) => match self.model.doc.feature(id).map(|f| &f.what) {
                Some(What::Loft(l)) => (0..).zip(l.sections.iter().cloned()).collect(),
                _ => Vec::new(),
            },
        }
    }

    fn section(&self, of: &LoftOf, key: u32) -> Got<(usize, Section)> {
        let lost = || Failure::new("LOST_REFERENCE", "The section is no longer in the loft.");
        let found = self.sections(of).into_iter().enumerate().find(|(_, (k, _))| *k == key);
        found.map(|(i, (_, section))| (i, section)).ok_or_else(lost)
    }

    pub(crate) fn has_section(&self, of: &LoftOf, key: u32) -> bool {
        self.section(of, key).is_ok()
    }

    pub(crate) fn end_class(&self, of: &LoftOf, key: u32) -> &'static str {
        match self.section(of, key) {
            Ok((_, Section { end: Some(EndCondition::Direction { .. }), .. })) => "fusion.LoftDirectionEndCondition",
            Ok((_, Section { end: Some(EndCondition::Tangent { .. }), .. })) => "fusion.LoftPointTangentEndCondition",
            Ok((_, Section { through: Through::Point(_), .. })) => "fusion.LoftPointSharpEndCondition",
            _ => "fusion.LoftFreeEndCondition",
        }
    }

    pub(crate) fn get_loft(&mut self, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        let made = match (obj, prop) {
            (Obj::LoftSections(of), "count") => return Ok(Some((self.sections(of).len() as f64).into())),
            // One that has any is refused.
            (Obj::LoftRails, "count") => return Ok(Some(0.0.into())),
            (Obj::LoftRails, "isCenterLine") => return Ok(Some(false.into())),
            (Obj::LoftSection(of, key), _) => {
                let (i, section) = self.section(of, *key)?;
                match prop {
                    "index" => return Ok(Some((i as f64).into())),
                    "entity" => return self.section_entity(of, *key, &section.through).map(Some),
                    "endCondition" => {
                        if i > 0 && i + 1 < self.sections(of).len() {
                            let says = match of {
                                LoftOf::Input(_) => "Only the first and the last section has EndCondition.",
                                LoftOf::Feature(_) => "Only first/last section has end condition.",
                            };
                            return Err(Failure::new("FUSION_ERROR", says));
                        }
                        Obj::LoftEnd(of.clone(), *key)
                    }
                    _ => return Ok(None),
                }
            }
            (Obj::LoftEnd(of, key), "parentLoftSection") => Obj::LoftSection(of.clone(), *key),
            (Obj::LoftEnd(of, key), "angle" | "weight") => {
                let given = self.given(of).iter().find(|g| g.key == *key).and_then(|g| g.end.clone());
                if let Some(GivenEnd { angle, weight, .. }) = given {
                    return Ok(if prop == "angle" { angle } else { Some(weight) });
                }
                let (_, section) = self.section(of, *key)?;
                let q = match (section.end, prop) {
                    (Some(EndCondition::Direction { angle, .. }), "angle") => angle,
                    (Some(EndCondition::Direction { weight, .. } | EndCondition::Tangent { weight }), "weight") => {
                        weight
                    }
                    _ => return Ok(None),
                };
                Obj::ModelParameter(q.name)
            }
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    /// What a section was made from.
    fn section_entity(&mut self, of: &LoftOf, key: u32, through: &Through) -> Got<Value> {
        if let Some(given) = self.given(of).iter().find(|g| g.key == key) {
            return Ok(given.entity.clone());
        }
        let LoftOf::Feature(id) = of else { return Ok(Value::Null) };
        let component = self.component_of(id);
        let entity = match through {
            Through::Profiles(refs) => return self.profile_obj(refs, &[], ""),
            Through::Face(face) => self.face_obj(face, &component),
            Through::Point([sketch, point]) => Some(Obj::SketchPoint(sketch.clone(), point.clone())),
        };
        Ok(entity.map_or(Value::Null, |e| self.put(e)))
    }

    pub(crate) fn set_loft(&mut self, obj: &Obj, prop: &str, args: &Args) -> Got<bool> {
        let (Obj::LoftSection(of, key), "entity") = (obj, prop) else { return Ok(false) };
        let (handle, mut input) = self.unmade(of)?;
        let through = self.through(args, &input.component)?;
        let entity = args.get(0).cloned().unwrap_or(Value::Null);
        for given in input.sections.iter_mut().filter(|g| g.key == *key) {
            (given.entity, given.through) = (entity.clone(), through.clone());
        }
        self.replace(handle, Obj::Input(Box::new(input)));
        Ok(true)
    }

    /// The input the sections are of. Those of a feature stay as they are.
    fn unmade(&self, of: &LoftOf) -> Got<(u32, Input)> {
        match of {
            LoftOf::Input(handle) => match self.at(*handle)? {
                Obj::Input(input) => Ok((*handle, (**input).clone())),
                _ => Err(Failure::new("LOST_REFERENCE", "The loft is no longer being put together.")),
            },
            LoftOf::Feature(_) => Err(needs_fusion("Changing the sections of a loft that is made")
                .hint("Change its sketches or its parameters, or delete it and make another.")),
        }
    }

    fn through(&mut self, args: &Args, component: &str) -> Got<Through> {
        let elsewhere = || args.wrong(0, "of the component the loft is in");
        let draw = "Draw a sketch point there, and use that.";
        Ok(match <[Obj; 1]>::try_from(self.objs(args, 0, SECTION)?) {
            Ok([Obj::Face(site, f)]) => {
                if self.home(&site.body) != component {
                    return Err(elsewhere());
                }
                let (site, f) = self.current_face(&site, f)?;
                Through::Face(self.face_of(&site, f))
            }
            Ok([Obj::SketchPoint(sketch, point)]) => {
                if self.component_of(&sketch) != component {
                    return Err(elsewhere());
                }
                Through::Point([sketch, point])
            }
            Ok([Obj::OriginPoint(..) | Obj::Place(..)]) => {
                return Err(needs_fusion("A loft to a construction point").hint(draw));
            }
            // Fusion takes none either.
            Ok([Obj::Vertex(..)]) => return Err(args.wrong(0, SECTION).hint(draw)),
            Ok([Obj::SweepPath(..)]) => return Err(needs_fusion("A loft through a path")),
            Ok([Obj::Profile(..)]) | Err(_) => Through::Profiles(self.profile_refs(args, 0, component)?),
            Ok(_) => return Err(args.wrong(0, SECTION)),
        })
    }

    pub(crate) fn call_loft(&mut self, obj: &Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        let done = Ok(Some(Value::Bool(true)));
        match (obj, name) {
            (Obj::LoftSections(of), "item") => {
                let i = args.index(0)?;
                let past = || Failure::new("FUSION_ERROR", format!("{}: there is no item {i}.", args.what));
                let (key, _) = self.sections(of).into_iter().nth(i).ok_or_else(past)?;
                Ok(Some(self.put(Obj::LoftSection(of.clone(), key))))
            }
            (Obj::LoftSections(of), "add") => {
                let (handle, mut input) = self.unmade(of)?;
                let through = self.through(args, &input.component)?;
                let entity = args.get(0).cloned().unwrap_or(Value::Null);
                let section = self.put(Obj::LoftSection(of.clone(), 0));
                if let Value::Object(object) = &section {
                    // No other object has the number of this one.
                    let key = object.handle;
                    self.replace(key, Obj::LoftSection(of.clone(), key));
                    input.sections.push(Given { key, entity, through, end: None });
                }
                self.replace(handle, Obj::Input(Box::new(input)));
                Ok(Some(section))
            }
            (Obj::LoftRails, "addRail") => Err(needs_fusion("A loft along a rail")),
            (Obj::LoftRails, "addCenterLine") => Err(needs_fusion("A loft along a centre line")),
            (Obj::LoftSection(of, key), _) => {
                let (i, section) = self.section(of, *key)?;
                let (handle, mut input) = self.unmade(of)?;
                match name {
                    "deleteMe" => drop(input.sections.remove(i)),
                    "reorder" => {
                        let to = args.index(0)?;
                        if to >= input.sections.len() {
                            return Err(args.wrong(0, "the index of a section"));
                        }
                        let given = input.sections.remove(i);
                        input.sections.insert(to, given);
                    }
                    _ => {
                        let point = matches!(section.through, Through::Point(_));
                        input.sections[i].end = self.end(name, point, args)?;
                    }
                }
                self.replace(handle, Obj::Input(Box::new(input)));
                done
            }
            _ => Ok(None),
        }
    }

    /// The end condition a method sets.
    fn end(&mut self, name: &str, point: bool, args: &Args) -> Got<Option<GivenEnd>> {
        let only = |message: &str, hint: &str| Err(Failure::new("MODEL_ERROR", message).hint(hint));
        match name {
            "setFreeEndCondition" | "setDirectionEndCondition" if point => {
                return only(
                    "The section is a point, which has no such end condition.",
                    "It takes `setPointSharpEndCondition()` and `setPointTangentEndCondition(weight)`.",
                );
            }
            "setPointSharpEndCondition" | "setPointTangentEndCondition" if !point => {
                return only(
                    "Only a section that is a point has this end condition.",
                    "This one takes `setFreeEndCondition()` and `setDirectionEndCondition(angle, weight)`.",
                );
            }
            "setTangentEndCondition" => return Err(needs_fusion("A loft that is tangent to the faces beside it")),
            "setSmoothEndCondition" => return Err(needs_fusion("A loft that is smooth with the faces beside it")),
            _ => {}
        }
        // Only a direction can do without its values.
        let mut read = |i: usize, kind: Kind, default: f64, text: &str| -> Got<(Quantity, Value)> {
            Ok(match args.get(i) {
                None if name == "setDirectionEndCondition" => {
                    (plain(text), self.put(Obj::Value(ValueIn::Real(default))))
                }
                value => (self.quantity(args, i, kind)?, value.cloned().unwrap_or(Value::Null)),
            })
        };
        Ok(match name {
            "setDirectionEndCondition" => {
                let (angle, given) = read(0, Kind::Angle, 0.0, "0 deg")?;
                let (weight, value) = read(1, Kind::Scalar, 1.0, "1")?;
                let condition = EndCondition::Direction { angle, weight };
                Some(GivenEnd { condition, angle: Some(given), weight: value })
            }
            "setPointTangentEndCondition" => {
                let (weight, value) = read(0, Kind::Scalar, 1.0, "1")?;
                Some(GivenEnd { condition: EndCondition::Tangent { weight }, angle: None, weight: value })
            }
            _ => None,
        })
    }

    pub(crate) fn get_lofted(&mut self, id: &str, l: &Loft, prop: &str) -> Got<Option<Value>> {
        Ok(Some(match prop {
            "loftSections" => self.put(Obj::LoftSections(LoftOf::Feature(id.to_owned()))),
            "centerLineOrRails" => self.put(Obj::LoftRails),
            "startFace" | "endFace" => {
                let end = if prop == "startFace" { "start" } else { "end" };
                let face = self.faces_of(id, |label| label == end)?.into_iter().next();
                face.map_or(Value::Null, |face| self.put(face))
            }
            "isClosed" => l.closed.into(),
            "isSolid" => true.into(),
            "participantBodies" => self.bodies_of(&self.model.listed(id)),
            _ => return Ok(None),
        }))
    }
}
