//! Moving, copying, removing, splitting and scaling bodies, and deleting one.

use std::collections::BTreeSet;

use mahito_kernel::{EdgeCurve, Frame, Surface, V3};
use mahito_model::doc::{AxisRef, Cutter, Feature, Moving, Operation, Quantity, ROOT, What, Whole};
use mahito_model::units::{Kind, names};
use mahito_script::{Failure, Value};

use crate::brep::no_path;
use crate::features::{Input, plain};
use crate::{Args, Got, Obj, State, ValueIn, failure, needs_fusion};

const TOOL: &str = "a construction plane, a flat face, a line or a circle of a sketch, or the outside of a cylinder";

impl State {
    /// The bodies in an argument, and the component that all of them are in. The feature is in that one in Fusion,
    /// whichever it is added to.
    fn bodies_to(&mut self, args: &Args, i: usize) -> Got<(String, Vec<String>)> {
        let wanted = "a BRepBody, or an ObjectCollection of them";
        let mut out: Vec<String> = Vec::new();
        for obj in self.objs(args, i, wanted)? {
            match obj {
                Obj::Body(_, id) if out.iter().any(|known| **known == *id) => {}
                Obj::Body(_, id) => out.push(id.to_string()),
                Obj::Face(..) => return Err(needs_fusion("Moving or scaling the faces of a body")),
                _ => return Err(args.wrong(i, wanted)),
            }
        }
        let component = self.home(out.first().ok_or_else(|| args.wrong(i, wanted))?);
        if out.iter().any(|id| self.home(id) != component) {
            return Err(needs_fusion("One feature on bodies of several components"));
        }
        Ok((component, out))
    }

    fn cutter(&mut self, args: &Args, i: usize, c: &str) -> Got<Cutter> {
        let obj = self.obj(args, i, TOOL)?;
        match &obj {
            Obj::SketchCurve(s, id) if self.component_of(s) == c => {
                return Ok(Cutter::Curve([s.clone(), id.clone()]));
            }
            Obj::SketchCurve(..) => {
                return Err(needs_fusion("Building on something that belongs to another component"));
            }
            Obj::Face(site, f) if self.home(&site.body) == c && !site.brep.surface(*f).is_plane() => {
                if !matches!(site.brep.surface(*f), Surface::Cylinder { .. }) {
                    return Err(needs_fusion("Splitting by a face other than a flat one or the outside of a cylinder"));
                }
                let (site, f) = self.current_face(site, *f)?;
                return Ok(Cutter::Round(self.face_of(&site, f)));
            }
            Obj::Body(..) => return Err(needs_fusion("Splitting by a body")),
            _ => {}
        }
        self.plane_ref(&obj, c).unwrap_or_else(|| Err(args.wrong(i, TOOL))).map(Cutter::Plane)
    }

    /// The one way all occurrences of a component stand, seen from the root.
    fn stance(&self, component: &str) -> Got<Frame> {
        if component == ROOT {
            return Ok(Frame::WORLD);
        }
        match &self.stances(component)[..] {
            [one] => Ok(*one),
            [] => Err(Failure::new("MODEL_ERROR", "The component of that body is placed nowhere, so it has no place.")),
            _ => Err(needs_fusion("A move as the root sees it, in a component that is placed more than once,")),
        }
    }

    /// Sets how a move goes.
    fn moving(&mut self, name: &str, args: &Args, c: &str) -> Got<Option<Moving>> {
        let length = |state: &State, i: usize| state.quantity(args, i, Kind::Length);
        Ok(Some(match name {
            "defineAsFreeMove" => {
                let by = self.rigid(args, 0)?;
                if by.near(&Frame::WORLD, 1e-12) {
                    return Err(Failure::new("MODEL_ERROR", "That matrix moves nothing."));
                }
                let stance = self.stance(c)?;
                let by = if stance == Frame::WORLD { by } else { stance.inverse().then(&by.then(&stance)) };
                Moving::Free(by.matrix())
            }
            "defineAsTranslateXYZ" => {
                let (x, y, z) = (length(self, 0)?, length(self, 1)?, length(self, 2)?);
                if args.flag(3, false) {
                    let stance = self.stance(c)?;
                    self.is_level(Frame { o: V3::ZERO, ..stance })?;
                }
                Moving::Steps { x, y, z }
            }
            "defineAsTranslateAlongEntity" => {
                Moving::Along { line: self.straight_ref(args, c)?, distance: length(self, 1)? }
            }
            "defineAsRotate" => Moving::Turn { axis: self.straight_ref(args, c)?, angle: self.turn(args, 1)? },
            "defineAsPointToPoint" => {
                Moving::Onto { from: self.point_arg(args, 0, c)?, to: self.point_arg(args, 1, c)? }
            }
            "defineAsPointToPosition" => {
                let point = self.point_arg(args, 0, c)?;
                let (x, y, z) = (length(self, 1)?, length(self, 2)?, length(self, 3)?);
                if args.flag(4, false) {
                    let stance = self.stance(c)?;
                    self.is_level(stance)?;
                }
                Moving::Place { point, x, y, z }
            }
            _ => return Ok(None),
        }))
    }

    fn straight_ref(&mut self, args: &Args, c: &str) -> Got<AxisRef> {
        let round = match self.obj(args, 0, "a line")? {
            Obj::Edge(site, e) => !matches!(site.brep.edges[e].curve, EdgeCurve::Line),
            Obj::Face(..) => true,
            _ => false,
        };
        if round { Err(needs_fusion("A move along or about something round")) } else { self.axis_ref(args, 0, c) }
    }

    /// Whether the axes of the root are those of a component.
    fn is_level(&self, stance: Frame) -> Got<()> {
        if stance.near(&Frame::WORLD, 1e-9) {
            return Ok(());
        }
        Err(needs_fusion("A move along the axes of the root in a component that stands elsewhere")
            .hint("With `isDesignSpace` false it goes along those of the component."))
    }

    /// A factor as Fusion takes it when a scale is made: a number, rounded to five places.
    fn factor(&self, args: &Args, i: usize) -> Got<Quantity> {
        let given = self.quantity(args, i, Kind::Scalar)?;
        if let Obj::Value(ValueIn::Text(text)) = self.obj(args, i, "a ValueInput")?
            && !names(&text).is_empty()
        {
            return Err(args
                .wrong(i, "a number")
                .hint("A scale only takes a parameter afterwards: `scale.scaleFactor.expression = \"name\"`."));
        }
        let factor = self.model.evaluate(&given.expression, Kind::Scalar).map_err(failure)?;
        let factor = (factor * 1e5).round() / 1e5;
        if factor <= 0.0 {
            return Err(args.wrong(i, "a factor above zero"));
        }
        Ok(plain(&factor.to_string()))
    }

    /// Makes the input of a feature, or the feature itself where that takes no input.
    pub(crate) fn call_whole(&mut self, class: &'static str, name: &str, args: &Args) -> Got<Option<Value>> {
        let made = match (class, name) {
            ("fusion.CopyPasteBodies", "add") => {
                let (component, bodies) = self.bodies_to(args, 0)?;
                (component, Whole::Copy { bodies })
            }
            ("fusion.RemoveFeatures", "add") => {
                let wanted = "one BRepBody";
                match self.obj(args, 0, wanted)? {
                    Obj::Body(_, id) => (self.home(&id), Whole::Remove { body: id.to_string() }),
                    Obj::Occurrence(_) => return Err(needs_fusion("Removing an occurrence")),
                    _ => return Err(args.wrong(0, wanted)),
                }
            }
            (_, "createInput" | "createInput2") => {
                let (class, given): (_, &[&str]) = match class {
                    "fusion.MoveFeatures" => ("fusion.MoveFeatureInput", &["inputEntities"]),
                    "fusion.ScaleFeatures" => ("fusion.ScaleFeatureInput", &["inputEntities", "point", "scaleFactor"]),
                    "fusion.SplitBodyFeatures" => {
                        ("fusion.SplitBodyFeatureInput", &["splitBodies", "splittingTool", "isSplittingToolExtended"])
                    }
                    "fusion.SplitFaceFeatures" => {
                        ("fusion.SplitFaceFeatureInput", &["facesToSplit", "splittingTool", "isSplittingToolExtended"])
                    }
                    _ => return Ok(None),
                };
                let mut input = Input::new(class, ROOT);
                for (i, prop) in given.iter().enumerate() {
                    input.given.insert((*prop).to_owned(), args.get(i).cloned().unwrap_or(Value::Null));
                }
                input.component = self.whole_home(&input)?;
                // What is wrong with them is said now. Only how to move is still to come.
                if class != "fusion.MoveFeatureInput" {
                    self.whole_of(&input)?;
                }
                return Ok(Some(self.put(Obj::Input(Box::new(input)))));
            }
            (_, "add") => {
                let class = match class {
                    "fusion.MoveFeatures" => "fusion.MoveFeatureInput",
                    "fusion.ScaleFeatures" => "fusion.ScaleFeatureInput",
                    "fusion.SplitBodyFeatures" => "fusion.SplitBodyFeatureInput",
                    "fusion.SplitFaceFeatures" => "fusion.SplitFaceFeatureInput",
                    _ => return Ok(None),
                };
                let input = self.input(args, class)?;
                (self.whole_home(&input)?, self.whole_of(&input)?)
            }
            _ => return Ok(None),
        };
        let id = self.add_feature(&made.0, What::Whole(made.1))?;
        Ok(Some(self.put(Obj::Feature(id))))
    }

    /// The component that what an input is given belongs to.
    fn whole_home(&mut self, input: &Input) -> Got<String> {
        if input.class != "fusion.SplitFaceFeatureInput" {
            let prop = if input.class == "fusion.SplitBodyFeatureInput" { "splitBodies" } else { "inputEntities" };
            return Ok(input.read(prop, |a| self.bodies_to(a, 0))?.0);
        }
        input.read("facesToSplit", |a| match self.objs(a, 0, "faces")?.first() {
            Some(Obj::Face(site, _)) => Ok(self.home(&site.body)),
            _ => Err(a.wrong(0, "an ObjectCollection of faces")),
        })
    }

    fn whole_of(&mut self, input: &Input) -> Got<Whole> {
        let c = self.whole_home(input)?;
        let extended = |state: &State| -> Got<()> {
            let plane = input.read("splittingTool", |a| state.obj(a, 0, TOOL))?;
            let on = input.read("isSplittingToolExtended", |a| Ok(a.flag(0, true)))?;
            if on || matches!(plane, Obj::OriginPlane(..) | Obj::Plane(_)) {
                return Ok(());
            }
            Err(needs_fusion("A split by a tool that is not extended"))
        };
        Ok(match input.class {
            "fusion.MoveFeatureInput" => {
                let Some(What::Whole(Whole::Move { by, .. })) = &input.made else {
                    return Err(input
                        .missing("definition")
                        .hint("One of its `defineAs...` methods says how it moves."));
                };
                Whole::Move { bodies: input.read("inputEntities", |a| self.bodies_to(a, 0))?.1, by: by.clone() }
            }
            "fusion.ScaleFeatureInput" => Whole::Scale {
                bodies: input.read("inputEntities", |a| self.bodies_to(a, 0))?.1,
                about: input.read("point", |a| self.point_arg(a, 0, &c))?,
                factor: input.read("scaleFactor", |a| self.factor(a, 0))?,
            },
            "fusion.SplitBodyFeatureInput" => {
                extended(self)?;
                Whole::Split {
                    bodies: input.read("splitBodies", |a| self.bodies_to(a, 0))?.1,
                    by: input.read("splittingTool", |a| self.cutter(a, 0, &c))?,
                }
            }
            _ => {
                extended(self)?;
                let faces = input.read("facesToSplit", |a| {
                    let mut faces = Vec::new();
                    for obj in self.objs(a, 0, "faces")? {
                        let Obj::Face(site, f) = obj else { return Err(a.wrong(0, "an ObjectCollection of faces")) };
                        if self.home(&site.body) != c {
                            return Err(needs_fusion("One feature on faces of several components"));
                        }
                        let (site, f) = self.current_face(&site, f)?;
                        faces.push(self.face_of(&site, f));
                    }
                    Ok(faces)
                })?;
                Whole::Divide { faces, by: input.read("splittingTool", |a| self.cutter(a, 0, &c))? }
            }
        })
    }

    /// Says how an input is to move its bodies. False if the method is none for that.
    pub(crate) fn define_move(&mut self, input: &mut Input, name: &str, args: &Args) -> Got<bool> {
        let c = input.component.clone();
        let Some(by) = self.moving(name, args, &c)? else { return Ok(false) };
        input.made = Some(What::Whole(Whole::Move { bodies: Vec::new(), by }));
        Ok(true)
    }

    // --- reading ---------------------------------------------------------------------------

    fn cutter_obj(&mut self, by: &Cutter, c: &str) -> Option<Obj> {
        match by {
            Cutter::Plane(plane) => self.plane_obj(plane, c),
            Cutter::Curve([s, id]) => Some(Obj::SketchCurve(s.clone(), id.clone())),
            Cutter::Round(face) => self.face_obj(face, c),
        }
    }

    pub(crate) fn get_whole(&mut self, id: &str, whole: &Whole, prop: &str) -> Got<Option<Value>> {
        let c = self.component_of(id);
        let bodies = |state: &State, ids: &[String]| -> Vec<Obj> {
            let there = ids.iter().filter(|id| state.model.body(id).is_some());
            there.map(|id| Obj::Body(no_path(), id.as_str().into())).collect()
        };
        Ok(match (whole, prop) {
            (Whole::Move { bodies: ids, .. } | Whole::Scale { bodies: ids, .. }, "inputEntities") => {
                let list = bodies(self, ids);
                Some(self.fixed("core.ObjectCollection", list))
            }
            (Whole::Move { .. }, "definition") => Some(self.put(Obj::MoveBy(id.to_owned()))),
            (Whole::Copy { bodies: ids }, "sourceBody") | (Whole::Split { bodies: ids, .. }, "splitBodies") => {
                let list = bodies(self, ids);
                Some(self.put_all(list))
            }
            (Whole::Remove { body }, "itemToRemove") => {
                let body = bodies(self, std::slice::from_ref(body)).pop();
                Some(body.map_or(Value::Null, |body| self.put(body)))
            }
            (Whole::Split { by, .. }, "splittingTool") => {
                let tool = self.cutter_obj(by, &c);
                Some(tool.map_or(Value::Null, |tool| self.put(tool)))
            }
            (Whole::Divide { by, .. }, "splittingTool") => {
                let tool = self.cutter_obj(by, &c).into_iter().collect();
                Some(self.put_all(tool))
            }
            (Whole::Split { .. } | Whole::Divide { .. }, "isSplittingToolExtended") => Some(true.into()),
            (Whole::Divide { .. }, "splitType") => Some(0.0.into()),
            (Whole::Divide { faces, .. }, "facesToSplit") => {
                let faces = faces.iter().filter_map(|r| self.face_obj(r, &c)).collect();
                Some(self.put_all(faces))
            }
            (Whole::Scale { about, .. }, "point") => {
                let point = self.point_obj(about, &c);
                Some(point.map_or(Value::Null, |point| self.put(point)))
            }
            (Whole::Scale { .. }, "isUniform") => Some(true.into()),
            (Whole::Scale { factor, .. }, "scaleFactor") => Some(self.parameter(factor)),
            _ => None,
        })
    }

    fn moving_of(&self, id: &str) -> Option<&Moving> {
        match &self.model.doc.feature(id)?.what {
            What::Whole(Whole::Move { by, .. }) => Some(by),
            _ => None,
        }
    }

    pub(crate) fn move_class(&self, id: &str) -> &'static str {
        match self.moving_of(id) {
            Some(Moving::Steps { .. }) => "fusion.MoveFeatureTranslateXYZDefinition",
            Some(Moving::Along { .. }) => "fusion.MoveFeatureTranslateAlongEntityDefinition",
            Some(Moving::Turn { .. }) => "fusion.MoveFeatureRotateDefinition",
            Some(Moving::Onto { .. }) => "fusion.MoveFeaturePointToPointDefinition",
            Some(Moving::Place { .. }) => "fusion.MoveFeaturePointToPositionDefinition",
            _ => "fusion.MoveFeatureFreeMoveDefinition",
        }
    }

    pub(crate) fn get_move(&mut self, id: &str, prop: &str) -> Got<Option<Value>> {
        let c = self.component_of(id);
        let Some(by) = self.moving_of(id).cloned() else { return Ok(None) };
        let found = match (&by, prop) {
            (Moving::Free(matrix), "transform") => Some(Obj::Matrix(*matrix)),
            (Moving::Steps { x: q, .. } | Moving::Place { x: q, .. }, "xDistance")
            | (Moving::Steps { y: q, .. } | Moving::Place { y: q, .. }, "yDistance")
            | (Moving::Steps { z: q, .. } | Moving::Place { z: q, .. }, "zDistance")
            | (Moving::Along { distance: q, .. }, "distance")
            | (Moving::Turn { angle: q, .. }, "angle") => return Ok(Some(self.parameter(q))),
            (Moving::Steps { .. } | Moving::Place { .. }, "isDesignSpace") => return Ok(Some((c == ROOT).into())),
            (Moving::Along { line: axis, .. }, "linearEntity") | (Moving::Turn { axis, .. }, "axisEntity") => {
                self.axis_obj(axis, &c)
            }
            (Moving::Onto { from: point, .. }, "originPoint")
            | (Moving::Onto { to: point, .. }, "targetPoint")
            | (Moving::Place { point, .. }, "point") => self.point_obj(point, &c),
            _ => return Ok(None),
        };
        Ok(Some(found.map_or(Value::Null, |obj| self.put(obj))))
    }

    // --- deleting a body ---------------------------------------------------------------------

    /// Deletes the feature that made a body, with those that only changed what goes with it, as Fusion does.
    pub(crate) fn delete_body(&mut self, id: &str) -> Got<Option<Value>> {
        let doc = &self.model.doc;
        let mixed = || {
            needs_fusion("Deleting a body that other features are built on as well").hint(
                "`deleteMe()` of a feature deletes that one. `features.removeFeatures.add(body)` keeps them all, and \
                 takes the body away from there on.",
            )
        };
        let maker = id.split(':').next().unwrap_or_default();
        let at = doc.position(maker).ok_or_else(mixed)?;
        let known = match &doc.timeline[at].what {
            What::Whole(Whole::Copy { .. } | Whole::Split { .. }) => true,
            What::Extrude(mahito_model::doc::Extrude { operation, .. })
            | What::Revolve(mahito_model::doc::Revolve { operation, .. })
            | What::Sweep(mahito_model::doc::Sweep { operation, .. })
            | What::Loft(mahito_model::doc::Loft { operation, .. }) => *operation == Operation::New,
            _ => false,
        };
        if !known {
            return Err(needs_fusion("Deleting a body that was not made by extruding, copying or the like"));
        }
        let made = |feature: &Feature, body: &str| body.split(':').next() == Some(&feature.id);
        let mut gone: BTreeSet<&String> = BTreeSet::new();
        let mut features: Vec<&Feature> = Vec::new();
        for feature in &doc.timeline[at..] {
            let output = self.model.output(&feature.id).map_or(&[][..], |output| &output.bodies);
            let changed: Vec<&String> = match &feature.what {
                What::Whole(Whole::Remove { body }) => vec![body],
                _ => output.iter().filter(|body| !made(feature, body)).collect(),
            };
            // Fusion deletes a cut through others as well too. Of anything else nobody asked it.
            let cuts = matches!(&feature.what, What::Extrude(e) if e.operation == Operation::Cut);
            let meets = changed.iter().filter(|body| gone.contains(*body)).count();
            let stands = meets > 0 && (cuts || meets == changed.len());
            if feature.id == maker || stands {
                gone.extend(output.iter().filter(|body| made(feature, body)));
                features.push(feature);
            } else if meets > 0 {
                return Err(mixed());
            }
        }
        let features: Vec<String> = features.into_iter().rev().map(|f| f.id.clone()).collect();
        let before = self.model.clone();
        let removed = features.iter().try_for_each(|id| self.model.remove(id));
        let fails = |f: &&Feature| self.model.issue(&f.id).is_some() && before.issue(&f.id).is_none();
        let broken = self.model.doc.timeline.iter().any(|f| fails(&f));
        if removed.is_err() || broken {
            self.model = before;
            removed.map_err(failure)?;
            return Err(mixed());
        }
        self.touched();
        Ok(Some(true.into()))
    }
}
