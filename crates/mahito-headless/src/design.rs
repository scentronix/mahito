//! The document itself: the application round it, its parameters, timeline, view and exports.

use mahito_kernel::{Frame, V3};
use mahito_model::doc::{Cutter, Parameter, PathRef, ROOT, Spots, Through, What, Whole};
use mahito_model::units::{self, Kind, Units};
use mahito_model::{Model, ModelError};
use mahito_script::{Failure, Value};

use crate::brep::no_path;
use crate::export::{self, Part, Product};
use crate::render::{self, Scene, View};
use crate::{Args, Got, List, Obj, State, ValueIn, needs_fusion};

/// Fusion's `DistanceUnits`, in its order.
const DISTANCES: [Option<Units>; 6] = [
    Some(Units::Millimetres),
    Some(Units::Centimetres),
    Some(Units::Metres),
    Some(Units::Inches),
    Some(Units::Feet),
    None,
];

/// The way to look, and what is up, for each of `ViewOrientations`, with z up.
pub(crate) fn orientation(i: usize) -> Option<(V3, V3)> {
    let v = mahito_kernel::v3;
    Some(match i {
        1 => (v(0.0, -1.0, 0.0), V3::Z),
        2 => (v(0.0, 0.0, 1.0), V3::Y),
        3 => (v(0.0, 1.0, 0.0), V3::Z),
        4 => (v(1.0, 1.0, 1.0), V3::Z),
        5 => (v(-1.0, 1.0, 1.0), V3::Z),
        6 => (v(1.0, 1.0, -1.0), V3::Z),
        7 => (v(-1.0, 1.0, -1.0), V3::Z),
        8 => (v(1.0, 0.0, 0.0), V3::Z),
        9 => (v(-1.0, 0.0, 0.0), V3::Z),
        10 => (v(0.0, 0.0, -1.0), V3::Y),
        _ => return None,
    })
}

/// A value the way Fusion prints it.
fn printed(value: f64, places: usize, least: usize) -> String {
    let text = format!("{value:.places$}");
    let Some((whole, part)) = text.split_once('.') else { return text };
    let kept = part.trim_end_matches('0').len().max(least);
    if kept == 0 { whole.to_owned() } else { format!("{whole}.{}", &part[..kept]) }
}

impl State {
    fn kind_of(&self, unit: &str) -> Got<Kind> {
        if unit.is_empty() {
            return Ok(Kind::Scalar);
        }
        units::unit(unit).map(|(kind, _)| kind).ok_or_else(|| {
            Failure::new(
                "BAD_EXPRESSION",
                format!("'{unit}' is not a unit Mahito knows: it has um, mm, cm, m, in, ft, deg and rad."),
            )
        })
    }

    /// Works out an expression whose bare numbers are in the unit given.
    fn worked_out(&self, text: &str, unit: &str) -> Got<f64> {
        let kind = self.kind_of(unit)?;
        let units = Units::parse(unit).unwrap_or(self.model.doc.units);
        let found = units::evaluate(text, kind, units, &mut |name| {
            self.model.value(name).ok_or_else(|| format!("There is no parameter '{name}'."))
        });
        found.map_err(|e| Failure::new("BAD_EXPRESSION", e))
    }

    fn expression_of(&self, name: &str) -> Option<String> {
        let doc = &self.model.doc;
        let user = doc.parameters.iter().find(|p| p.name == name).map(|p| p.expression.clone());
        user.or_else(|| {
            doc.quantities().into_iter().find(|(_, _, _, q)| q.name == name).map(|(_, _, _, q)| q.expression.clone())
        })
    }

    pub fn set_expression(&mut self, name: &str, text: String) -> Got<()> {
        let from = self.model.first_use(name);
        self.change(from, |doc| {
            if let Some(p) = doc.parameters.iter_mut().find(|p| p.name == name) {
                p.expression = text;
                return Ok(());
            }
            for f in &mut doc.timeline {
                f.what.visit(&mut |_, _, q| {
                    if q.name == name {
                        q.expression.clone_from(&text);
                    }
                });
            }
            Ok(())
        })
    }

    fn get_parameter(&mut self, name: &str, prop: &str) -> Got<Option<Value>> {
        let gone = || Failure::new("LOST_REFERENCE", format!("There is no parameter '{name}' any more."));
        let expression = self.expression_of(name).ok_or_else(gone)?;
        let (value, kind) = self.model.value(name).ok_or_else(gone)?;
        let doc = &self.model.doc;
        let user = doc.parameters.iter().find(|p| p.name == name);
        Ok(Some(match prop {
            "name" => name.into(),
            "expression" => expression.into(),
            "value" => value.into(),
            "unit" => doc.units.of(kind).into(),
            "comment" => user.map_or(String::new(), |p| p.comment.clone()).into(),
            "isDeletable" => (user.is_some() && self.users_of(name).is_empty()).into(),
            "role" | "createdBy" | "component" => {
                let owner = doc.quantities().into_iter().find(|(_, _, _, q)| q.name == name).map(|(f, role, _, _)| {
                    let role = match (&f.what, role) {
                        (What::Sketch(s), _) => {
                            let i = s.dimensions.iter().position(|d| d.value.name == name).unwrap_or(0);
                            let word = match self.dimension_class(&f.id, name) {
                                "fusion.SketchDiameterDimension" => "Diameter",
                                "fusion.SketchRadialDimension" => "Radial",
                                "fusion.SketchAngularDimension" => "Angular",
                                _ => "Linear",
                            };
                            format!("{word} Dimension-{}", i + 2)
                        }
                        (_, role) => role.to_owned(),
                    };
                    (f.id.clone(), f.component.clone(), role)
                });
                let Some((id, component, role)) = owner else { return Ok(None) };
                match prop {
                    "role" => role.into(),
                    "component" => self.put(Obj::Component(component)),
                    _ => {
                        let entity = self.entity(&id);
                        self.put(entity)
                    }
                }
            }
            _ => return Ok(None),
        }))
    }

    /// The parameters whose expressions name this one.
    fn users_of(&self, name: &str) -> Vec<String> {
        let doc = &self.model.doc;
        let user = doc.parameters.iter().map(|p| (p.name.clone(), p.expression.clone()));
        let model = doc.quantities().into_iter().map(|(_, _, _, q)| (q.name.clone(), q.expression.clone()));
        let named = user.chain(model).filter(|(_, e)| units::names(e).iter().any(|n| n == name)).map(|(n, _)| n);
        named.chain(doc.rules_with(name).into_iter().map(|rule| format!("the rule '{}'", rule.name))).collect()
    }

    /// The object a feature of the timeline is in the API.
    fn entity(&self, id: &str) -> Obj {
        match self.model.doc.feature(id).map(|f| &f.what) {
            Some(What::Sketch(_)) => Obj::Sketch(id.to_owned()),
            Some(What::Plane(_) | What::Datum(_)) => self.constructed(id),
            Some(What::Occurrence(_)) => Obj::Occurrence([id.to_owned()].into()),
            _ => Obj::Feature(id.to_owned()),
        }
    }

    pub(crate) fn get_design(&mut self, _: u32, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        let made = match (obj, prop) {
            (Obj::App, _) => match prop {
                "activeDocument" => Obj::Document,
                "activeProduct" => Obj::Design,
                "activeViewport" => Obj::Viewport,
                "measureManager" => Obj::Measurer,
                "materialLibraries" => Obj::List(List::Libraries),
                "documents" => Obj::List(List::Documents),
                "version" => return Ok(Some(concat!("Mahito ", env!("CARGO_PKG_VERSION")).into())),
                "pointTolerance" => return Ok(Some(1e-6.into())),
                "vectorAngleTolerance" => return Ok(Some(1e-10.into())),
                _ => return Ok(None),
            },
            (Obj::Document, _) => match prop {
                "name" => return Ok(Some(self.model.doc.name.clone().into())),
                "isSaved" => return Ok(Some(self.saved.into())),
                "isModified" => return Ok(Some(self.modified.into())),
                "products" => Obj::List(List::Products),
                "design" => Obj::Design,
                _ => return Ok(None),
            },
            (Obj::Design, _) => match prop {
                "rootComponent" => Obj::Component(ROOT.into()),
                "activeComponent" => Obj::Component(self.active()),
                "designSheetMetalRules" | "librarySheetMetalRules" => return self.get_rules(None, prop).map(Some),
                "allComponents" => Obj::List(List::Components),
                "userParameters" => Obj::List(List::UserParameters),
                "allParameters" => Obj::List(List::AllParameters),
                "timeline" => Obj::Timeline,
                "exportManager" => Obj::Exporter,
                "materials" => Obj::List(List::Materials),
                "designType" => return Ok(Some(1.0.into())),
                "fusionUnitsManager" | "unitsManager" => Obj::Units,
                "productType" => return Ok(Some("DesignProductType".into())),
                "parentDocument" => Obj::Document,
                _ => return Ok(None),
            },
            (Obj::Units, _) => match prop {
                "defaultLengthUnits" => return Ok(Some(self.model.doc.units.symbol().into())),
                "internalUnits" => return Ok(Some("cm".into())),
                "distanceDisplayUnits" => {
                    let at = DISTANCES.iter().position(|u| *u == Some(self.model.doc.units)).unwrap_or(0);
                    return Ok(Some((at as f64).into()));
                }
                "design" => Obj::Design,
                _ => return Ok(None),
            },
            (Obj::Viewport, _) => match prop {
                "camera" => Obj::Camera(self.camera),
                "width" => return Ok(Some(1600.0.into())),
                "height" => return Ok(Some(1000.0.into())),
                _ => return Ok(None),
            },
            (Obj::Camera(c), _) => match prop {
                "eye" => Obj::Point(c.eye),
                "target" => Obj::Point(c.target),
                "upVector" => Obj::Vector(c.up),
                "viewExtents" => return Ok(Some(c.extents.into())),
                "viewOrientation" => return Ok(Some((c.orientation as f64).into())),
                "isFitView" => return Ok(Some(c.fit.into())),
                "isSmoothTransition" => return Ok(Some(false.into())),
                "cameraType" => return Ok(Some(if c.perspective { 1.0 } else { 0.0 }.into())),
                _ => return Ok(None),
            },
            (Obj::Timeline, _) => match prop {
                "count" => return Ok(Some((self.model.doc.timeline.len() as f64).into())),
                "markerPosition" => return Ok(Some((self.model.marker() as f64).into())),
                _ => return Ok(None),
            },
            (Obj::TimelineItem(id), _) => match prop {
                "index" | "isRolledBack" => {
                    let at = self.model.doc.position(id).unwrap_or(0);
                    let value = if prop == "index" { (at as f64).into() } else { (at >= self.model.marker()).into() };
                    return Ok(Some(value));
                }
                "isGroup" => return Ok(Some(false.into())),
                "entity" => self.entity(id),
                _ => return self.get_common(id, prop),
            },
            (Obj::UserParameter(name) | Obj::ModelParameter(name), _) => {
                return self.get_parameter(&name.clone(), prop);
            }
            (Obj::Export { filename, geometry, refinement, binary, .. }, _) => {
                return Ok(match prop {
                    "filename" => Some(filename.clone().into()),
                    "geometry" => Some(geometry.clone()),
                    "meshRefinement" => Some((*refinement as f64).into()),
                    "isBinaryFormat" => Some((*binary).into()),
                    "sendToPrintUtility" => Some(false.into()),
                    _ => None,
                });
            }
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    pub(crate) fn set_design(&mut self, handle: u32, obj: &Obj, prop: &str, args: &Args) -> Got<bool> {
        match obj {
            Obj::Camera(camera) => {
                let mut c = *camera;
                match prop {
                    "eye" => (c.eye, c.orientation) = (self.point(args, 0)?, 0),
                    "target" => c.target = self.point(args, 0)?,
                    "upVector" => c.up = self.vector(args, 0)?,
                    "viewExtents" => (c.extents, c.fit) = (args.num(0)?, false),
                    "viewOrientation" => {
                        c.orientation = args.index(0)?;
                        if let Some((d, up)) = orientation(c.orientation) {
                            (c.eye, c.up) = (c.target - d.unit() * c.eye.dist(c.target).max(1.0), up);
                        }
                    }
                    "isFitView" => c.fit = args.flag(0, false),
                    "isSmoothTransition" => {}
                    "cameraType" => c.perspective = args.index(0)? != 0,
                    _ => return Ok(false),
                }
                self.replace(handle, Obj::Camera(c));
            }
            Obj::Viewport if prop == "camera" => match self.obj(args, 0, "a Camera")? {
                Obj::Camera(c) => self.camera = c,
                _ => return Err(args.wrong(0, "a Camera")),
            },
            Obj::Units if prop == "distanceDisplayUnits" => {
                let units =
                    DISTANCES.get(args.index(0)?).ok_or_else(|| args.wrong(0, "one of adsk.fusion.DistanceUnits"))?;
                self.set_units(units.ok_or_else(|| needs_fusion("A document in yards"))?)?;
            }
            Obj::Timeline if prop == "markerPosition" => {
                self.model.roll_to(args.index(0)?);
                self.rolled();
            }
            Obj::TimelineItem(id) => match prop {
                "name" => return self.rename_feature(id, args),
                "isSuppressed" => self.suppress(id, args.flag(0, false))?,
                _ => return Ok(false),
            },
            Obj::UserParameter(name) | Obj::ModelParameter(name) => {
                let name = name.clone();
                match prop {
                    "expression" => self.set_expression(&name, args.text(0)?.to_owned())?,
                    "value" => {
                        let kind = self.model.value(&name).map_or(Kind::Scalar, |(_, k)| k);
                        self.set_expression(&name, self.model.doc.units.show(args.num(0)?, kind))?;
                    }
                    "name" => {
                        let to = args.text(0)?.to_owned();
                        if to != name {
                            let end = self.model.doc.timeline.len();
                            self.change(end, |doc| {
                                doc.rename_parameter(&name, &to).map_err(|e| ModelError::new("MODEL_ERROR", e))
                            })?;
                            self.renamed(&name, &to);
                        }
                    }
                    "comment" => {
                        let text = args.text(0)?.to_owned();
                        let end = self.model.doc.timeline.len();
                        self.change(end, |doc| match doc.parameters.iter_mut().find(|p| p.name == name) {
                            Some(p) => {
                                p.comment = text;
                                Ok(())
                            }
                            None => Err(ModelError::needs_fusion("A comment on a dimension")),
                        })?;
                    }
                    _ => return Ok(false),
                }
            }
            Obj::Export { kind, filename, geometry, refinement, binary } => {
                let (mut filename, mut geometry, mut refinement, mut binary) =
                    (filename.clone(), geometry.clone(), *refinement, *binary);
                match prop {
                    "filename" => filename = args.text(0)?.to_owned(),
                    "geometry" => geometry = args.get(0).cloned().unwrap_or(Value::Null),
                    "meshRefinement" => refinement = args.index(0)?,
                    "isBinaryFormat" => binary = args.flag(0, true),
                    "sendToPrintUtility" if !args.flag(0, false) => {}
                    "sendToPrintUtility" => return Err(needs_fusion("Sending a mesh to a print program")),
                    _ => return Ok(false),
                }
                self.replace(handle, Obj::Export { kind, filename, geometry, refinement, binary });
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The timeline's marker moved: the same document, seen at another moment.
    fn rolled(&mut self) {
        let modified = self.modified;
        self.touched();
        self.modified = modified;
    }

    /// Objects a script holds follow a parameter to its new name.
    fn renamed(&mut self, from: &str, to: &str) {
        for obj in &mut self.objects {
            if let Obj::UserParameter(name) | Obj::ModelParameter(name) | Obj::Dimension(_, name) = obj
                && name == from
            {
                to.clone_into(name);
            }
        }
    }

    /// Changes the document's units without changing its shape.
    fn set_units(&mut self, to: Units) -> Got<()> {
        let from = self.model.doc.units;
        let end = self.model.doc.timeline.len();
        let values = self.model.clone();
        self.change(end, |doc| {
            doc.units = to;
            let fix = |name: &str, text: &mut String, kind: Kind| {
                let Some((was, _)) = values.value(name) else { return Ok(()) };
                let now = units::evaluate(text, kind, to, &mut |n| values.value(n).ok_or_else(String::new));
                if now.is_ok_and(|now| (now - was).abs() <= 1e-12 * was.abs().max(1.0)) {
                    return Ok(());
                }
                // Its bare numbers meant the old unit: written out, unless other names are in it.
                if !units::names(text).is_empty() {
                    let message = format!("'{name}' is '{text}', whose numbers have no unit. Write the unit in, then change the document's.");
                    return Err(ModelError::new("MODEL_ERROR", message));
                }
                *text = from.show(was, kind);
                Ok(())
            };
            for p in &mut doc.parameters {
                fix(&p.name, &mut p.expression, p.kind.into())?;
            }
            let mut result = Ok(());
            for f in &mut doc.timeline {
                f.what.visit(&mut |_, kind, q| {
                    if result.is_ok() {
                        result = fix(&q.name, &mut q.expression, kind);
                    }
                });
            }
            result
        })
    }

    pub(crate) fn call_design(&mut self, obj: &Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        Ok(Some(match (obj, name) {
            (Obj::Design, "computeAll") => true.into(),
            (Obj::Design, "activateRootComponent") => {
                ROOT.clone_into(&mut self.active);
                true.into()
            }
            (Obj::List(List::Products), "itemByProductType") => {
                if args.text(0)? == "DesignProductType" {
                    self.put(Obj::Design)
                } else {
                    Value::Null
                }
            }
            (Obj::Units, "evaluateExpression") => {
                let unit =
                    if args.get(1).is_some() { args.text(1)?.to_owned() } else { self.model.doc.units.symbol().into() };
                self.worked_out(args.text(0)?, &unit)?.into()
            }
            (Obj::Units, "isValidExpression") => {
                let unit = args.text(1)?;
                self.kind_of(unit)?;
                self.worked_out(args.text(0)?, unit).is_ok().into()
            }
            (Obj::Units, "convert") => {
                let (value, from, to) = (args.num(0)?, args.text(1)?, args.text(2)?);
                let get = |u: &str| units::unit(u).ok_or_else(|| self.kind_of(u).err());
                match (get(from), get(to)) {
                    (Ok((a, x)), Ok((b, y))) if a == b => (value * x / y).into(),
                    (Err(Some(e)), _) | (_, Err(Some(e))) => return Err(e),
                    _ => {
                        return Err(Failure::new(
                            "BAD_EXPRESSION",
                            format!("'{from}' and '{to}' measure different things."),
                        ));
                    }
                }
            }
            (Obj::Units, "formatInternalValue") => {
                let value = args.num(0)?;
                let unit =
                    if args.get(1).is_some() { args.text(1)?.to_owned() } else { self.model.doc.units.symbol().into() };
                let (kind, scale) = (self.kind_of(&unit)?, units::unit(&unit).map_or(1.0, |(_, scale)| scale));
                let text = match kind {
                    Kind::Length => printed(value / scale, 7, 2),
                    Kind::Angle => printed(value / scale, 1, 1),
                    Kind::Scalar => printed(value, 7, 0),
                };
                if args.flag(2, true) { format!("{text} {unit}").trim_end().to_owned() } else { text }.into()
            }
            (Obj::Viewport, "fit") => {
                self.camera.fit = true;
                true.into()
            }
            (Obj::Viewport, "refresh") => true.into(),
            (Obj::Viewport, "saveAsImageFile") => {
                let size = |i: usize, or: usize| match args.index(i) {
                    Ok(0) | Err(_) if args.get(i).is_none_or(|v| *v == Value::Num(0.0)) => Ok(or),
                    other => other,
                };
                let (width, height) = (size(1, 1600)?, size(2, 1000)?);
                let view =
                    View { camera: self.camera, all: self.every_side, width, height, units: self.model.doc.units };
                if view.width.max(view.height) > 8192 {
                    return Err(args.wrong(1, "at most 8192 pixels"));
                }
                let mut scene = Scene { parts: Vec::new(), sketches: Vec::new(), change: self.change.clone() };
                for what in self.alone.clone().unwrap_or_else(|| vec![Obj::Component(ROOT.into())]) {
                    scene.parts.extend(self.parts(&what)?);
                    scene.sketches.extend(self.loose_sketches(&what));
                }
                write(args.text(0)?, &render::png(&scene, &view, render::STRIP))?;
                true.into()
            }
            (Obj::Timeline, "item") => {
                let i = args.index(0)?;
                let id = self.model.doc.timeline.get(i).map(|f| f.id.clone());
                let past = || Failure::new("FUSION_ERROR", format!("{}: there is no item {i}.", args.what));
                self.put(Obj::TimelineItem(id.ok_or_else(past)?))
            }
            (Obj::Timeline, "moveToEnd" | "moveToBeginning") => {
                self.model.roll_to(if name == "moveToEnd" { usize::MAX } else { 0 });
                self.rolled();
                true.into()
            }
            (Obj::TimelineItem(id), "rollTo") => {
                let at = self.model.doc.position(id).unwrap_or(0);
                self.model.roll_to(if args.flag(0, false) { at } else { at + 1 });
                self.rolled();
                true.into()
            }
            (Obj::List(List::UserParameters), "add") => {
                let (name, unit) = (args.text(0)?.to_owned(), if args.get(2).is_some() { args.text(2)? } else { "" });
                let kind = self.kind_of(unit)?;
                if let Some(problem) = units::name_problem(&name) {
                    return Err(Failure::new("MODEL_ERROR", problem));
                }
                if self.model.doc.names_in_use().contains(&name) {
                    return Err(Failure::new("MODEL_ERROR", format!("There already is a parameter '{name}'.")));
                }
                let own = Units::parse(unit).unwrap_or(self.model.doc.units);
                let expression = match self.obj(args, 1, "a ValueInput")? {
                    Obj::Value(ValueIn::Real(v)) => own.show(v, kind),
                    Obj::Value(ValueIn::Text(text)) => {
                        let value = self.worked_out(&text, unit)?;
                        // A bare number in another unit than the document's needs it written out.
                        let plain =
                            self.model.evaluate(&text, kind).is_ok_and(|v| (v - value).abs() <= 1e-12 * value.abs());
                        if plain { text } else { own.show(value, kind) }
                    }
                    _ => return Err(args.wrong(1, "a ValueInput")),
                };
                let comment = if args.get(3).is_some() { args.text(3)?.to_owned() } else { String::new() };
                let end = self.model.doc.timeline.len();
                self.change(end, |doc| {
                    // Fusion gives it a number (`d1`, `d2`, ...) as well, and then its name.
                    doc.count("d");
                    doc.parameters.push(Parameter { name: name.clone(), expression, kind: kind.into(), comment });
                    Ok(())
                })?;
                self.put(Obj::UserParameter(name))
            }
            (Obj::UserParameter(name), "deleteMe") => {
                let users = self.users_of(name);
                if !users.is_empty() {
                    let message = format!("The parameter '{name}' is used by {}.", users.join(", "));
                    return Err(Failure::new("MODEL_ERROR", message));
                }
                let end = self.model.doc.timeline.len();
                self.change(end, |doc| {
                    doc.parameters.retain(|p| p.name != *name);
                    Ok(())
                })?;
                true.into()
            }
            (Obj::Exporter, "createSTEPExportOptions" | "createSTLExportOptions" | "createC3MFExportOptions") => {
                let (kind, file, geometry) = match name {
                    "createSTEPExportOptions" => ("step", 0, 1),
                    "createSTLExportOptions" => ("stl", 1, 0),
                    _ => ("3mf", 1, 0),
                };
                let filename = if args.get(file).is_some() { args.text(file)?.to_owned() } else { String::new() };
                let geometry = match args.get(geometry) {
                    Some(given) => given.clone(),
                    None => self.put(Obj::Component(ROOT.into())),
                };
                self.put(Obj::Export { kind, filename, geometry, refinement: 1, binary: true })
            }
            (Obj::Exporter, "execute") => {
                let Obj::Export { kind, filename, geometry, refinement, binary } =
                    self.obj(args, 0, "ExportOptions")?
                else {
                    return Err(args.wrong(0, "ExportOptions"));
                };
                if filename.is_empty() {
                    return Err(args.wrong(0, "options with a filename"));
                }
                let what = match geometry {
                    Value::Object(o) => self.at(o.handle)?.clone(),
                    _ => Obj::Component(ROOT.into()),
                };
                let whole = self.parts(&what)?;
                if whole.is_empty() {
                    return Err(Failure::new("MODEL_ERROR", "There is no body to export."));
                }
                let bytes = if kind == "step" {
                    export::step(&self.products(&what)?).map_err(|e| crate::failure(e.into()))?.into_bytes()
                } else {
                    let parts = if refinement == 1 { whole } else { self.refined(refinement, &what)? };
                    if kind == "stl" {
                        export::stl(&parts, binary)
                    } else {
                        export::three_mf(&self.model.doc.name, &parts)
                    }
                };
                write(&with_ending(&filename, kind), &bytes)?;
                true.into()
            }
            _ => return Ok(None),
        }))
    }

    /// The bodies of what is to be exported or drawn, each where it stands.
    pub fn parts(&mut self, what: &Obj) -> Got<Vec<Part>> {
        let list = match what {
            Obj::Component(id) => self.solids(id, &no_path())?,
            Obj::Occurrence(path) => self.solids(&self.component_at(path), path)?,
            Obj::Body(path, id) => vec![(path.clone(), id.to_string(), self.site(path, id)?.brep)],
            _ => return Err(Failure::new("TYPE_ERROR", "Only a component, an occurrence or a body can be exported.")),
        };
        let name = |state: &State, path: &crate::Path, id: &str| {
            let body = state.model.doc.bodies.get(id).cloned().unwrap_or_default();
            let place = state.name_of(&Obj::Occurrence(path.clone()));
            place.map_or(body.clone(), |place| format!("{place} {body}"))
        };
        Ok(list.into_iter().map(|(path, id, brep)| Part { name: name(self, &path, &id), brep }).collect())
    }

    /// Where something that is to be exported and everything in it stand, each with its component.
    fn spots(&self, what: &Obj) -> Vec<(crate::Path, String, Frame)> {
        let (path, component) = match what {
            Obj::Component(id) => (no_path(), id.clone()),
            Obj::Occurrence(path) => (path.clone(), self.component_at(path)),
            Obj::Body(path, id) => (path.clone(), self.home(id)),
            _ => return Vec::new(),
        };
        let mut out = vec![(path.clone(), component.clone())];
        if !matches!(what, Obj::Body(..)) {
            let mut below = Vec::new();
            self.descendants(&component, &path, &mut below);
            out.extend(below.into_iter().map(|path| (path.clone(), self.component_at(&path))));
        }
        out.into_iter().map(|(path, component)| (path.clone(), component, self.frame_at(&path))).collect()
    }

    /// The bodies of what is to be exported with their round faces cut finer or coarser. An error if one of
    /// them is without a feature then, or stands elsewhere.
    fn refined(&mut self, refinement: usize, what: &Obj) -> Got<Vec<Part>> {
        let name = if refinement == 0 { "MeshRefinementHigh" } else { "MeshRefinementLow" };
        let fails = |usual: Failure| {
            let mut hint = "Nothing was written. Change that feature, or export with `MeshRefinementMedium`, \
                            which has the facets that the design was made with."
                .to_owned();
            if let Some(more) = usual.hint {
                hint = format!("{hint} {more}");
            }
            Failure::new(usual.code, format!("With {name}, {}", usual.message)).hint(hint)
        };
        let marker = self.model.marker();
        let (mut model, lost) =
            self.model.dividing(export::fineness(refinement)).map_err(|e| fails(crate::failure(e)))?;
        model.roll_to(marker);
        let spots = self.spots(what);
        let usual = std::mem::replace(&mut self.model, model);
        let has_bodies = |model: &Model, id: &str| model.bodies().iter().any(|b| b.component == id);
        let made = |id: &str| has_bodies(&usual, id) || has_bodies(&self.model, id);
        let counts = |id: &str| spots.iter().any(|(_, component, _)| component == id) && made(id);
        // A joint can have lost what it was on, so that a part is left where it was, or goes elsewhere.
        let moved = |(path, component, frame): &(crate::Path, String, Frame)| {
            made(component) && !self.frame_at(path).near(frame, 1e-6)
        };
        let out = if let Some((_, why)) = lost.iter().find(|(id, _)| counts(id)) {
            Err(fails(crate::failure(why.clone())))
        } else if spots.iter().any(moved) {
            let why = lost.first().map(|(_, why)| crate::failure(why.clone()));
            Err(fails(why.unwrap_or_else(|| Failure::new("MODEL_ERROR", "a joint puts a part elsewhere."))))
        } else {
            self.parts(what)
        };
        self.model = usual;
        out
    }

    /// What is to be exported, as components placed in one another.
    fn products(&mut self, what: &Obj) -> Got<Vec<Product>> {
        let top = match what {
            Obj::Component(id) => id.clone(),
            Obj::Occurrence(path) => self.component_at(path),
            _ => {
                let bodies = self.parts(what)?;
                let name = bodies.first().map_or_else(String::new, |b| b.name.clone());
                return Ok(vec![Product { name, bodies, children: Vec::new() }]);
            }
        };
        let mut order = vec![top];
        let mut out = Vec::new();
        let mut i = 0;
        while let Some(component) = order.get(i).cloned() {
            let ids = self.model.bodies().iter().filter(|b| b.component == component).map(|b| b.id.clone());
            let mut bodies = Vec::new();
            for id in ids.collect::<Vec<_>>() {
                bodies.extend(self.parts(&Obj::Body(no_path(), id.as_str().into()))?);
            }
            let mut children = Vec::new();
            for child in self.items(&List::Occurrences(component.clone()))? {
                let Obj::Occurrence(path) = &child else { continue };
                let places = self.component_at(path);
                let at = order.iter().position(|c| *c == places).unwrap_or_else(|| {
                    order.push(places);
                    order.len() - 1
                });
                children.push((self.name_of(&child).unwrap_or_default(), self.frame_at(path), at));
            }
            let name = self.name_of(&Obj::Component(component)).unwrap_or_default();
            out.push(Product { name, bodies, children });
            i += 1;
        }
        Ok(out)
    }

    /// The curves of sketches nothing has been made of yet, for a picture to show.
    fn loose_sketches(&mut self, what: &Obj) -> Vec<Vec<V3>> {
        let (component, path) = match what {
            Obj::Component(id) => (id.clone(), no_path()),
            Obj::Occurrence(path) => (self.component_at(path), path.clone()),
            _ => return Vec::new(),
        };
        let doc = &self.model.doc;
        let used = |id: &str| {
            doc.timeline.iter().any(|f| match &f.what {
                What::Extrude(e) => e.profiles.iter().any(|p| p.sketch == id),
                What::Revolve(r) => r.profiles.iter().any(|p| p.sketch == id),
                What::Sweep(s) => {
                    s.profiles.iter().any(|p| p.sketch == id)
                        || s.path.iter().any(|r| matches!(r, PathRef::Curve([sketch, _]) if sketch == id))
                }
                What::Loft(l) => l.sections.iter().any(|s| match &s.through {
                    Through::Profiles(refs) => refs.iter().any(|p| p.sketch == id),
                    Through::Point([sketch, _]) => sketch == id,
                    Through::Face(_) => false,
                }),
                What::Hole(h) => matches!(&h.spots, Spots::Sketch { sketch, .. } if sketch == id),
                What::Sheet(s) => s.is_from(id),
                What::Whole(Whole::Split { by, .. } | Whole::Divide { by, .. }) => {
                    matches!(by, Cutter::Curve([sketch, _]) if sketch == id)
                }
                _ => false,
            })
        };
        let mut below = Vec::new();
        self.descendants(&component, &path, &mut below);
        let mut places = vec![(component, path)];
        places.extend(below.into_iter().map(|p| (self.component_at(&p), p)));
        let mut out = Vec::new();
        for f in doc.timeline.iter().take(self.model.marker()) {
            let What::Sketch(sketch) = &f.what else { continue };
            let Ok(frame) = self.frame_of(&f.id) else { continue };
            if used(&f.id) {
                continue;
            }
            for (_, path) in places.iter().filter(|(c, _)| *c == f.component) {
                let plane = self.frame_at(path).then(&frame);
                for c in sketch.curves.iter().filter(|c| c.projected.is_none()) {
                    let curve = sketch.geometry(c);
                    let n = match curve.plain() {
                        None => {
                            out.push(curve.stops().into_iter().map(|t| plane.at(curve.at(t))).collect());
                            continue;
                        }
                        Some(mahito_kernel::Curve::Line { .. }) => 1,
                        Some(_) => 90,
                    };
                    out.push((0..=n).map(|i| plane.at(curve.at(f64::from(i) / f64::from(n)))).collect());
                }
            }
        }
        out
    }

    /// What built-in scripts can ask for besides the API.
    pub(crate) fn service(&mut self, name: &str, args: &[Value]) -> Got {
        match name {
            // What the next picture is of. The answer is whether the host sees to that.
            "show" => {
                self.every_side = args.first() == Some(&Value::Bool(true));
                self.alone = match args.get(1) {
                    Some(Value::List(list)) => {
                        let objects = list.iter().filter_map(|v| if let Value::Object(o) = v { Some(o) } else { None });
                        Some(objects.map(|o| self.at(o.handle).cloned()).collect::<Got<_>>()?)
                    }
                    _ => None,
                };
                Ok(true.into())
            }
            // Without a path, whether that can be done here.
            "dxf" if args.first() == Some(&Value::Null) => Ok(true.into()),
            "dxf" => {
                let [Value::Str(path), Value::Object(what), view] = args else {
                    return Err(Failure::new("INTERNAL", "A DXF is of one thing."));
                };
                let view = if let Value::Str(view) = view { Some(view.as_str()) } else { None };
                let (file, about) = self.dxf(&self.at(what.handle)?.clone(), view)?;
                write(path, &file)?;
                Ok((&about).into())
            }
            "flat_dxf" | "flat_step" => {
                let [Value::Str(path), Value::Object(what), view] = args else {
                    return Err(Failure::new("INTERNAL", "A flat pattern is of one body."));
                };
                let view = if let Value::Str(view) = view { Some(view.as_str()) } else { None };
                let (file, about) = self.flat_pattern(&self.at(what.handle)?.clone(), view, name == "flat_step")?;
                write(path, &file)?;
                Ok((&about).into())
            }
            "document" => Ok(self.model.doc.to_json().into()),
            // Where the threads of a component are, each with its place among its `threadFeatures`.
            #[cfg(test)]
            "threads" if crate::tests::AS_IN_FUSION.get() => Ok(Value::Null),
            "threads" => {
                let of =
                    if let Some(Value::Object(of)) = args.first() { Some(self.at(of.handle)?.clone()) } else { None };
                let Some(Obj::Component(id)) = of else {
                    return Err(Failure::new("TYPE_ERROR", "Threads are of a Component."));
                };
                let own = self.threads(&id);
                let nth = |thread: &str| {
                    own.iter().position(|o| matches!(o, Obj::Feature(id) | Obj::HoleThread(id) if **id == *thread))
                };
                let list = |v: [f64; 3]| Value::List(v.map(Value::Num).to_vec());
                let told = self.model.thread_places(&id).into_iter().filter_map(|w| {
                    let nth = nth(&w.thread)? as f64;
                    let of = [("nth", nth.into()), ("at", list(w.at.array())), ("along", list(w.way.array()))];
                    let reach = [("from", w.from.into()), ("to", w.to.into())];
                    Some(Value::Map(of.into_iter().chain(reach).map(|(k, v)| (k.to_owned(), v)).collect()))
                });
                Ok(Value::List(told.collect()))
            }
            // Nothing here happens in the background, so there is nothing to wait for.
            "pump" => Ok(Value::Null),
            _ => Err(Failure::new("INTERNAL", format!("Mahito's own modeller has no service '{name}'."))),
        }
    }
}

fn with_ending(filename: &str, kind: &str) -> String {
    let known: &[&str] = match kind {
        "step" => &[".step", ".stp"],
        "stl" => &[".stl"],
        _ => &[".3mf"],
    };
    let lower = filename.to_ascii_lowercase();
    if known.iter().any(|e| lower.ends_with(e)) { filename.to_owned() } else { format!("{filename}{}", known[0]) }
}

fn write(path: &str, bytes: &[u8]) -> Got<()> {
    std::fs::write(path, bytes).map_err(|e| Failure::new("FILE_ERROR", format!("{path} could not be written: {e}.")))
}
