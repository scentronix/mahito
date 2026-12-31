//! Components, their placements, and the joints between them.

use std::f64::consts::TAU;
use std::sync::Arc;

use mahito_kernel::{Bounds, Brep, EdgeCurve, Frame, V3};
use mahito_model::doc::{Along, Joint, JointEnd, Motion, Occurrence, ROOT, Spot, What};
use mahito_model::eval::{Drive, edge_spot, face_spot, find_edge, find_face, joint_frame};
use mahito_model::units::Kind;
use mahito_script::{Failure, Value};

use crate::brep::no_path;
use crate::features::Input;
use crate::{Args, Got, List, Obj, Path, State, failure, needs_fusion};

/// One side of a joint: a frame on a part.
#[derive(Clone, Debug)]
pub(crate) struct Side {
    end: JointEnd,
    frame: Frame,
    /// The face or edge it was taken from.
    entity: Box<Obj>,
}

/// Whose motion it is.
#[derive(Clone, Debug)]
pub(crate) enum MotionOf {
    Input(u32),
    Joint(String),
}

/// Fusion turns a joint by as many decimals of a degree as it shows, which is one unless somebody set that otherwise.
/// Half of one goes away from zero.
fn driven_to(prop: &str, to: f64) -> f64 {
    if prop != "rotationValue" {
        return to;
    }
    let tenths = to.to_degrees() * 10.0;
    ((tenths + 1e-7_f64.copysign(tenths)).round() / 10.0).to_radians()
}

/// Whether an occurrence is one that a pattern made.
fn is_copy(id: &str) -> bool {
    id.contains(':')
}

/// The feature that an occurrence comes with.
fn first_word(id: &str) -> &str {
    id.split(':').next().unwrap_or_default()
}

fn copied(what: &str) -> Failure {
    needs_fusion(&format!("{what} a part that a pattern made"))
        .hint("Have the pattern make one less, and place that with `occurrences.addExistingComponent`.")
}

impl State {
    fn motion(&self, of: &MotionOf) -> Motion {
        match of {
            MotionOf::Input(handle) => match self.at(*handle) {
                Ok(Obj::Input(input)) => input.motion,
                _ => Motion::Rigid,
            },
            MotionOf::Joint(id) => self.joint(id).map_or(Motion::Rigid, |j| j.motion),
        }
    }

    fn joint(&self, id: &str) -> Option<&Joint> {
        match &self.model.doc.feature(id)?.what {
            What::Joint(j) => Some(j),
            _ => None,
        }
    }

    fn occurrence(&self, id: &str) -> Option<&Occurrence> {
        self.model.doc.occurrence(id)
    }

    pub(crate) fn motion_class(&self, of: &MotionOf) -> &'static str {
        match self.motion(of) {
            Motion::Rigid => "fusion.RigidJointMotion",
            Motion::Revolute { .. } => "fusion.RevoluteJointMotion",
            Motion::Slider { .. } => "fusion.SliderJointMotion",
        }
    }

    /// The placements directly in a component, seen through a path that leads to it.
    pub(crate) fn children(&self, component: &str, path: &Path) -> Vec<Path> {
        let timeline = &self.model.doc.timeline[..self.model.marker()];
        let mine = timeline.iter().filter(|f| f.component == component).flat_map(|f| match f.what {
            What::Occurrence(_) => vec![f.id.clone()],
            _ => self.model.copied_parts(f),
        });
        mine.map(|id| path.iter().cloned().chain([id]).collect()).collect()
    }

    pub fn descendants(&self, component: &str, path: &Path, out: &mut Vec<Path>) {
        for child in self.children(component, path) {
            let component = self.component_at(&child);
            out.push(child.clone());
            self.descendants(&component, &child, out);
        }
    }

    pub(crate) fn assembly_items(&mut self, list: &List) -> Vec<Obj> {
        let placed = |paths: Vec<Path>| paths.into_iter().map(Obj::Occurrence).collect();
        match list {
            List::Occurrences(component) => placed(self.children(component, &no_path())),
            List::Children(path) => placed(self.children(&self.component_at(path), path)),
            List::AllOccurrences(component) => {
                let mut out = Vec::new();
                self.descendants(component, &no_path(), &mut out);
                placed(out)
            }
            List::Joints(component) => {
                let timeline = &self.model.doc.timeline[..self.model.marker()];
                let mine = timeline.iter().filter(|f| f.component == *component && matches!(f.what, What::Joint(_)));
                mine.map(|f| Obj::Feature(f.id.clone())).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Every body in a component and in what is placed in it, where the path puts it.
    pub fn solids(&mut self, component: &str, path: &Path) -> Got<Vec<(Path, String, Arc<Brep>)>> {
        let mut spots = vec![(path.clone(), component.to_owned())];
        let mut below = Vec::new();
        self.descendants(component, path, &mut below);
        spots.extend(below.into_iter().map(|p| {
            let component = self.component_at(&p);
            (p, component)
        }));
        let mut out = Vec::new();
        for (path, component) in spots {
            let mine = self.model.bodies().iter().filter(|b| b.component == component);
            for id in mine.map(|b| b.id.clone()).collect::<Vec<_>>() {
                let brep = self.site(&path, &id)?.brep;
                out.push((path.clone(), id, brep));
            }
        }
        Ok(out)
    }

    /// The bounds or the mass of all of those together.
    pub(crate) fn whole(&mut self, component: &str, path: &Path, prop: &str) -> Got<Option<Value>> {
        let parts = self.solids(component, path)?;
        let made = if prop != "physicalProperties" {
            Obj::Bounds(Bounds::of(parts.iter().flat_map(|(_, _, b)| [b.bounds.min, b.bounds.max])))
        } else {
            self.mass(&parts)
        };
        Ok(Some(self.put(made)))
    }

    pub(crate) fn get_assembly(&mut self, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        match obj {
            Obj::Component(id) => self.get_component(id, prop),
            Obj::Occurrence(path) => self.get_occurrence(path, prop),
            Obj::List(List::Occurrences(component)) => Ok((prop == "asList").then(|| {
                let all = self.children(component, &no_path()).into_iter().map(Obj::Occurrence).collect();
                self.fixed("fusion.OccurrenceList", all)
            })),
            Obj::JointSide(side) => {
                let made = match prop {
                    "origin" => Obj::Point(side.frame.o),
                    "primaryAxisVector" => Obj::Vector(side.frame.z),
                    "secondaryAxisVector" => Obj::Vector(side.frame.x),
                    "thirdAxisVector" => Obj::Vector(side.frame.y),
                    "keyPointType" => return Ok(Some(3.0.into())),
                    "entityOne" => (*side.entity).clone(),
                    _ => return Ok(None),
                };
                Ok(Some(self.put(made)))
            }
            Obj::Motion(of) => {
                let motion = self.motion(of);
                Ok(match (motion, prop) {
                    (Motion::Rigid, "jointType") => Some(0.0.into()),
                    (Motion::Revolute { .. }, "jointType") => Some(1.0.into()),
                    (Motion::Slider { .. }, "jointType") => Some(2.0.into()),
                    (Motion::Revolute { value, .. }, "rotationValue")
                    | (Motion::Slider { value, .. }, "slideValue") => Some(value.into()),
                    (Motion::Revolute { axis, .. }, "rotationAxis")
                    | (Motion::Slider { axis, .. }, "slideDirection") => Some((axis as u8 as f64).into()),
                    (Motion::Revolute { axis, .. }, "rotationAxisVector")
                    | (Motion::Slider { axis, .. }, "slideDirectionVector") => {
                        let f = match of {
                            MotionOf::Joint(id) => self.frame_of(id)?,
                            MotionOf::Input(handle) => match self.at(*handle)? {
                                Obj::Input(input) => {
                                    let input = input.clone();
                                    self.side_of(&input, "geometryOrOriginTwo")?.frame
                                }
                                _ => return Ok(None),
                            },
                        };
                        Some(self.put(Obj::Vector(axis.of(&f))))
                    }
                    _ => None,
                })
            }
            Obj::Feature(id) => self.get_joint(id, prop),
            _ => Ok(None),
        }
    }

    fn get_component(&mut self, id: &str, prop: &str) -> Got<Option<Value>> {
        if self.model.doc.component(id).is_none() {
            return Err(Failure::new("LOST_REFERENCE", "The component is no longer in the design."));
        }
        let own = id.to_owned();
        let made = match prop {
            "name" => return Ok(self.name_of(&Obj::Component(own)).map(Value::from)),
            "id" => return Ok(Some(own.into())),
            "parentDesign" => Obj::Design,
            "material" => match self.component_material(id) {
                Some(material) => material,
                None => return Ok(Some(Value::Null)),
            },
            "bRepBodies" => Obj::List(List::Bodies(no_path(), own)),
            "sketches" => Obj::List(List::Sketches(own)),
            "features" => Obj::List(List::Features(own, None)),
            "constructionPlanes" => Obj::List(List::Planes(own)),
            "constructionAxes" => Obj::List(List::Axes(own)),
            "constructionPoints" => Obj::List(List::Places(own)),
            "occurrences" => Obj::List(List::Occurrences(own)),
            "allOccurrences" => Obj::List(List::AllOccurrences(own)),
            "joints" => Obj::List(List::Joints(own)),
            "allJoints" => {
                let all: Vec<Obj> = self
                    .model
                    .doc
                    .components
                    .clone()
                    .into_iter()
                    .flat_map(|c| self.assembly_items(&List::Joints(c.id)))
                    .collect();
                return Ok(Some(self.put_all(all)));
            }
            "modelParameters" => Obj::List(List::ModelParameters(own)),
            "activeSheetMetalRule" => return self.get_rules(Some(id), prop).map(Some),
            "xYConstructionPlane" => Obj::OriginPlane(own, "XY"),
            "xZConstructionPlane" => Obj::OriginPlane(own, "XZ"),
            "yZConstructionPlane" => Obj::OriginPlane(own, "YZ"),
            "xConstructionAxis" => Obj::OriginAxis(own, "X"),
            "yConstructionAxis" => Obj::OriginAxis(own, "Y"),
            "zConstructionAxis" => Obj::OriginAxis(own, "Z"),
            "originConstructionPoint" => Obj::OriginPoint(no_path(), own),
            "boundingBox" | "preciseBoundingBox" | "physicalProperties" => return self.whole(id, &no_path(), prop),
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    fn get_occurrence(&mut self, path: &Path, prop: &str) -> Got<Option<Value>> {
        let gone = || Failure::new("LOST_REFERENCE", "The occurrence is no longer in the design.");
        let Some(id) = path.last().cloned() else { return Err(gone()) };
        let grounded = self.occurrence(&id).map(|o| o.grounded).ok_or_else(gone)?;
        let component = self.component_at(path);
        let made = match prop {
            "name" => return Ok(self.name_of(&Obj::Occurrence(path.clone())).map(Value::from)),
            "fullPathName" => {
                let names = (1..=path.len()).filter_map(|n| self.name_of(&Obj::Occurrence(path[..n].into())));
                return Ok(Some(names.collect::<Vec<_>>().join("+").into()));
            }
            "component" => Obj::Component(component),
            "sourceComponent" => Obj::Component(self.component_of(&id)),
            "assemblyContext" if path.len() < 2 => return Ok(Some(Value::Null)),
            "assemblyContext" => Obj::Occurrence(path[..path.len() - 1].into()),
            "bRepBodies" => return Ok(Some(self.bodies_list(path.clone()))),
            "childOccurrences" => Obj::List(List::Children(path.clone())),
            "boundingBox" | "preciseBoundingBox" | "physicalProperties" => return self.whole(&component, path, prop),
            "transform" | "transform2" => Obj::Matrix(self.frame_at(path).matrix()),
            "initialTransform" => {
                let put = self.occurrence(&id).map(|o| o.placed.unwrap_or(o.transform)).ok_or_else(gone)?;
                // Seen from the root, Fusion has the two the wrong way round.
                Obj::Matrix(Frame::from_matrix(&put).then(&self.frame_at(&path[..path.len() - 1])).matrix())
            }
            // Seen from the root, a part inside another is not pinned. On its own, Fusion does not say.
            "isGrounded" => {
                if path.len() < 2 {
                    self.can_be_pinned(&id)?;
                }
                return Ok(Some(self.model.doc.pinned(&id, self.model.marker()).into()));
            }
            "isGroundToParent" => return Ok(Some(grounded.into())),
            "isLightBulbOn" | "isVisible" => return Ok(Some(true.into())),
            "timelineObject" => Obj::TimelineItem(first_word(&id).to_owned()),
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    fn get_joint(&mut self, id: &str, prop: &str) -> Got<Option<Value>> {
        if let Some(value) = self.get_common(id, prop)? {
            return Ok(Some(value));
        }
        let Some(joint) = self.joint(id).cloned() else { return Ok(None) };
        let made = match prop {
            "angle" => Obj::ModelParameter(joint.angle.name),
            "offset" => Obj::ModelParameter(joint.offset.name),
            "isFlipped" => return Ok(Some(joint.flip.into())),
            "jointMotion" => Obj::Motion(MotionOf::Joint(id.to_owned())),
            "occurrenceOne" | "occurrenceTwo" => {
                let end = if prop == "occurrenceOne" { joint.one } else { joint.two };
                let Some(occurrence) = end.occurrence else { return Ok(Some(Value::Null)) };
                Obj::Occurrence([occurrence].into())
            }
            "geometryOrOriginOne" | "geometryOrOriginTwo" => {
                let end = if prop == "geometryOrOriginOne" { joint.one } else { joint.two };
                match self.side_at(&end)? {
                    Some(side) => Obj::JointSide(side),
                    None => return Ok(Some(Value::Null)),
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    /// The side of a joint as its part stands now.
    fn side_at(&mut self, end: &JointEnd) -> Got<Option<Side>> {
        let path: Path = end.occurrence.iter().cloned().collect();
        let component = self.component_at(&path);
        let bodies = self.model.bodies().iter().filter(|b| b.component == component);
        let entity = match &end.on {
            Spot::Face(r) => match find_face(bodies, r).map(|(b, f)| (b.id.clone(), f)) {
                Some((body, f)) => Obj::Face(self.site(&path, &body)?, f),
                None => return Ok(None),
            },
            Spot::Edge(r) => match find_edge(bodies, r).map(|(b, e)| (b.id.clone(), e)) {
                Some((body, e)) => Obj::Edge(self.site(&path, &body)?, e),
                None => return Ok(None),
            },
            Spot::Point(r) => match self.point_obj(r, &component) {
                Some(Obj::Vertex(site, v)) => Obj::Vertex(self.site(&path, &site.body)?, v),
                Some(Obj::Place(_, id)) => Obj::Place(path, id),
                Some(Obj::OriginPoint(_, component)) => Obj::OriginPoint(path, component),
                _ => return Ok(None),
            },
        };
        Ok(self.joint_side(entity, end.centred).ok())
    }

    /// The joint frame on a face, an edge or a point. On a face in the middle that Fusion gives it if it is `centred`.
    fn joint_side(&mut self, entity: Obj, centred: bool) -> Got<Side> {
        let anything = || needs_fusion("A joint on anything but a flat face, a round edge or a point");
        let (path, home) = match &entity {
            Obj::Face(site, _) | Obj::Edge(site, _) | Obj::Vertex(site, _) => {
                (site.path.clone(), self.home(&site.body))
            }
            Obj::Place(path, id) => (path.clone(), self.component_of(id)),
            Obj::OriginPoint(path, component) => (path.clone(), component.clone()),
            _ => return Err(anything()),
        };
        let occurrence = match &*path {
            [one] if is_copy(one) => return Err(copied("A joint on")),
            [] if home == ROOT => None,
            [one] => Some(one.clone()),
            [] => {
                return Err(Failure::new("TYPE_ERROR", "What a joint is on has to be seen through its occurrence.")
                    .hint("Take it from occurrence.bRepBodies, and not from component.bRepBodies, or use its createForAssemblyContext(occurrence)."));
            }
            _ => return Err(needs_fusion("A joint to a part inside a subassembly")),
        };
        // The point is where it is in the assembly, but the axes are as they are in the part:
        // that is how Fusion tells them, and what it lines up.
        let place = self.frame_at(&path);
        let square = |(o, n): (V3, V3)| joint_frame(o, place.inverse().dir(n));
        let point = |o: V3| Frame { o, ..Frame::WORLD };
        let (on, frame) = match &entity {
            Obj::Face(site, f) => {
                let (site, f) = self.current_face(site, *f)?;
                (Spot::Face(self.face_of(&site, f)), square(face_spot(&site.brep, f, centred).map_err(failure)?))
            }
            Obj::Edge(site, e) => {
                let (site, e) = self.current_edge(site, *e)?;
                if let EdgeCurve::Ellipse { .. } = site.brep.edges[e].curve {
                    return Err(needs_fusion("A joint on an elliptical edge"));
                }
                (Spot::Edge(self.edge_of(&site, e)), square(edge_spot(&site.brep, e).ok_or_else(anything)?))
            }
            Obj::Vertex(site, v) => {
                let (site, v) = self.current_vertex(site, *v)?;
                (Spot::Point(self.point_ref(&entity)?), point(site.brep.vertices[v]))
            }
            Obj::Place(_, id) => (Spot::Point(self.point_ref(&entity)?), point(place.point(self.frame_of(id)?.o))),
            _ => (Spot::Point(self.point_ref(&entity)?), point(place.o)),
        };
        let centred = centred && matches!(on, Spot::Face(_));
        Ok(Side { end: JointEnd { occurrence, on, centred }, frame, entity: Box::new(entity) })
    }

    pub(crate) fn joint_geometry(&mut self, name: &str, args: &Args) -> Got<Option<Value>> {
        if name == "createByPoint" {
            let wanted = "a BRepVertex or a ConstructionPoint";
            let entity = self.obj(args, 0, wanted)?;
            let side = match &entity {
                Obj::Vertex(..) | Obj::Place(..) | Obj::OriginPoint(..) => self.joint_side(entity, true)?,
                Obj::SketchPoint(..) => return Err(needs_fusion("A joint on a sketch point")),
                _ => return Err(args.wrong(0, wanted)),
            };
            return Ok(Some(self.put(Obj::JointSide(side))));
        }
        let (entity, key) = match name {
            "createByPlanarFace" => {
                if args.get(1).is_some() {
                    return Err(needs_fusion("A joint at an edge of a face"));
                }
                (self.obj(args, 0, "a flat BRepFace")?, 2)
            }
            "createByCurve" => (self.obj(args, 0, "a round BRepEdge")?, 1),
            _ => return Ok(None),
        };
        let fits = matches!((&entity, key), (Obj::Face(..), 2) | (Obj::Edge(..), 1));
        if !fits {
            return Err(args.wrong(0, if key == 2 { "a flat BRepFace" } else { "a round BRepEdge" }));
        }
        if args.index(key)? != 3 {
            return Err(needs_fusion("A joint anywhere but at the centre")
                .hint("Use adsk.fusion.JointKeyPointTypes.CenterKeyPoint."));
        }
        let side = self.joint_side(entity, true)?;
        Ok(Some(self.put(Obj::JointSide(side))))
    }

    fn side_of(&self, input: &Input, prop: &str) -> Got<Side> {
        input.read(prop, |a| match self.obj(a, 0, "a JointGeometry")? {
            Obj::JointSide(side) => Ok(side),
            _ => Err(a.wrong(0, "a JointGeometry")),
        })
    }

    pub(crate) fn set_assembly(&mut self, obj: &Obj, prop: &str, args: &Args) -> Got<bool> {
        let end = self.model.doc.timeline.len();
        match (obj, prop) {
            (Obj::Occurrence(path), _) if path.last().is_some_and(|id| is_copy(id)) => {
                return Err(copied("Moving or grounding"));
            }
            (Obj::Component(id), "name") => {
                let name = args.text(0)?;
                if id == ROOT {
                    return Err(Failure::new("MODEL_ERROR", "The root component is called after its document."));
                }
                if name.is_empty() {
                    return Err(args.wrong(0, "a name"));
                }
                self.change(end, |doc| {
                    let free = doc.free_component_name(name, id);
                    if let Some(c) = doc.components.iter_mut().find(|c| c.id == *id && c.name != name) {
                        c.name = free;
                    }
                    Ok(())
                })?;
            }
            (Obj::Component(id), "activeSheetMetalRule") => self.set_rule(id, args)?,
            (Obj::Body(_, id), "name") => {
                let name = args.text(0)?;
                if name.is_empty() {
                    return Err(args.wrong(0, "a name"));
                }
                let home = self.home(id);
                let own = self.model.bodies().iter().filter(|b| b.component == home);
                let own: Vec<String> = own.map(|b| b.id.clone()).collect();
                self.change(end, |doc| {
                    if doc.bodies.get(&**id).is_none_or(|was| was != name) {
                        let free = doc.free_body_name(name, id, own.iter());
                        doc.bodies.insert(id.to_string(), free);
                    }
                    Ok(())
                })?;
            }
            (Obj::Occurrence(path), "initialTransform") => {
                let Some(id) = path.last() else { return Ok(false) };
                let place = self.rigid(args, 0)?;
                let its = self.model.doc.feature(id).map(|f| &f.what);
                let made =
                    |of: &str| self.model.doc.timeline.iter().any(|f| f.what.home().is_some() && f.component == of);
                if matches!(its, Some(What::Occurrence(o)) if made(&o.places)) {
                    return Err(Failure::new(
                        "MODEL_ERROR",
                        "Selected occurrence is not valid for Edit Initial Position.",
                    )
                    .hint("A feature made its component, where its profile is. Set `transform2` instead."));
                }
                let at = self.model.doc.position(id).unwrap_or(end);
                if self.model.marker() != at + 1 {
                    return Err(Failure::new("MODEL_ERROR", "Where a part was put can only be changed from just after it.")
                        .hint("Call `timelineObject.rollTo(false)` on the occurrence first, and `design.timeline.moveToEnd()` afterwards."));
                }
                // It counts from the root, also for one that is not seen from there.
                let mut all = Vec::new();
                self.descendants(ROOT, &no_path(), &mut all);
                all.retain(|seen| seen.ends_with(path));
                let [seen] = &all[..] else {
                    return Err(Failure::new("MODEL_ERROR", "Failed to find the occurrence path to edit.").hint(
                        "Its component is used more than once: `createForAssemblyContext(occurrence)` tells which is meant.",
                    ));
                };
                let place = self.frame_at(&seen[..seen.len() - 1]).inverse().then(&place).matrix();
                self.change(at, |doc| {
                    if let Some(What::Occurrence(o)) = doc.feature_mut(id).map(|f| &mut f.what) {
                        (o.transform, o.placed) = (place, None);
                    }
                    Ok(())
                })?;
            }
            (Obj::Component(_) | Obj::Body(..), "material") => self.make_of(obj, args)?,
            (Obj::Occurrence(path), "transform" | "transform2" | "isGrounded" | "isGroundToParent") => {
                let Some(id) = path.last() else { return Ok(false) };
                if prop == "isGrounded" {
                    self.can_be_pinned(id)?;
                }
                let on = args.flag(0, false);
                let repeated = self.model.doc.timeline.iter().any(|f| f.what.repeated_parts().contains(id));
                // Its copies keep what it was when they were made, which the document does not say.
                if prop == "isGroundToParent" && repeated && self.occurrence(id).is_some_and(|o| o.grounded != on) {
                    return Err(needs_fusion("Changing the `isGroundToParent` of a part that a pattern repeats")
                        .hint("Set it before the pattern is made."));
                }
                let place = if prop.starts_with("transform") {
                    if repeated {
                        return Err(needs_fusion("Moving a part that a pattern repeats").hint(
                            "Set its `initialTransform`, from just after it in the timeline, and its copies go along.",
                        ));
                    }
                    let place = self.rigid(args, 0)?;
                    // Given as seen from the root, kept as seen from its parent.
                    Some(self.frame_at(&path[..path.len() - 1]).inverse().then(&place))
                } else {
                    None
                };
                let at = self.model.doc.position(id).unwrap_or(end);
                let before = self.model.clone();
                let marker = self.model.marker();
                self.change(at, |doc| {
                    if prop == "isGrounded" {
                        doc.pin(id, marker, on);
                        // Pinned with the timeline rolled back, it can be before a joint that has it as its first part.
                        // The rolling undoes what that was driven to.
                        for i in marker..doc.timeline.len() {
                            if doc.first_is_pinned(i)
                                && let What::Joint(j) = &mut doc.timeline[i].what
                                && let Motion::Revolute { value, .. } | Motion::Slider { value, .. } = &mut j.motion
                            {
                                *value = 0.0;
                            }
                        }
                    }
                    if let Some(What::Occurrence(o)) = doc.feature_mut(id).map(|f| &mut f.what) {
                        match (place, prop) {
                            (Some(place), _) => o.move_to(&place),
                            (None, "isGroundToParent") if on != o.grounded => {
                                o.grounded = on;
                                // It lets go of where it was moved to.
                                if let Some(placed) = o.placed.take_if(|_| on) {
                                    o.transform = placed;
                                }
                            }
                            _ => {}
                        }
                    }
                    Ok(())
                })?;
                let there = self.model.doc.feature(id).is_some_and(|f| !f.suppressed);
                // Driving its joints can take the part along that all others hang on. Then it starts elsewhere for that.
                let went = self.model.place(id);
                if prop == "isGrounded" {
                    self.keep_at(id, &before.place(id))?;
                }
                if there && let Some(place) = place.filter(|place| !went.near(place, 1e-6)) {
                    let start = place.then(&went.inverse()).then(&place);
                    self.model = before.clone();
                    self.change(at, |doc| {
                        if let Some(What::Occurrence(o)) = doc.feature_mut(id).map(|f| &mut f.what)
                            && !Frame::from_matrix(&o.transform).near(&start, 1e-9)
                        {
                            o.move_to(&start);
                        }
                        Ok(())
                    })?;
                }
                if there && place.is_some_and(|place| !self.model.place(id).near(&place, 1e-6)) {
                    self.model = before;
                    let name = self.name_of(obj).unwrap_or_default();
                    return Err(Failure::new("MODEL_ERROR", format!("A joint holds {name} where it is."))
                        .hint("Change the joint: its offset, angle or motion. Or suppress it first."));
                }
            }
            (Obj::Feature(id), "name") => return self.rename_feature(id, args),
            (Obj::Feature(id), "isSuppressed") => self.suppress(id, args.flag(0, false))?,
            (Obj::Feature(id), "isFlipped") => {
                let on = args.flag(0, false);
                self.change_joint(id, |j| j.flip = on)?;
            }
            (Obj::Motion(MotionOf::Joint(id)), "rotationValue" | "slideValue") => {
                let to = driven_to(prop, args.num(0)?);
                // Fusion does nothing then, without a word.
                if self.model.issue(id).is_some_and(|issue| issue.warning) {
                    return Ok(true);
                }
                let Some((was, carries)) = self.joint(id).and_then(|j| Some((j.motion.value()?, j.carries))) else {
                    return Ok(true);
                };
                if to == was {
                    return Ok(true);
                }
                let (still, others) = match self.model.drive(id).map_err(failure)? {
                    Drive::Nothing => return Ok(true),
                    Drive::Moves { still, held } => (still.filter(|_| carries || held), Vec::new()),
                    Drive::Gives { still, joints } => (still, joints),
                    Drive::Unknown => (None, Vec::new()),
                };
                let before = self.model.clone();
                let all = || {
                    for (other, by) in others {
                        self.change_joint(&other, |j| {
                            let turns = matches!(j.motion, Motion::Revolute { .. });
                            j.motion.drive(|v| {
                                let v = v + by * (to - was);
                                // Fusion tells how far such a one is turned from 0 to a whole turn.
                                let v = if turns { v.rem_euclid(TAU) } else { v };
                                // One that is back where it was is not driven.
                                if v.abs() < 1e-9 || turns && TAU - v < 1e-9 { 0.0 } else { v }
                            });
                        })?;
                    }
                    self.change_joint(id, |j| j.motion.drive(|_| to))?;
                    still.map_or(Ok(()), |still| self.keep_at(&still, &before.place(&still)))
                };
                if let Err(e) = all() {
                    self.model = before;
                    return Err(e);
                }
            }
            (Obj::Motion(MotionOf::Input(handle)), "rotationValue" | "slideValue") => {
                let to = driven_to(prop, args.num(0)?);
                if let Some(Obj::Input(input)) = self.objects.get_mut(*handle as usize)
                    && let Motion::Revolute { value, .. } | Motion::Slider { value, .. } = &mut input.motion
                {
                    *value = to;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn change_joint(&mut self, id: &str, change: impl FnOnce(&mut Joint)) -> Got<()> {
        self.change_of(id, |doc| {
            if let Some(What::Joint(j)) = doc.feature_mut(id).map(|f| &mut f.what) {
                change(j);
            }
            Ok(())
        })
    }

    fn keep_at(&mut self, occurrence: &str, there: &Frame) -> Got<()> {
        self.model.keep_at(occurrence, there).map_err(failure)?;
        self.touched();
        Ok(())
    }

    /// As Fusion says it.
    fn can_be_pinned(&self, occurrence: &str) -> Got<()> {
        let why = "isGrounded property is not available for the occurence of a sub component.";
        if self.component_of(occurrence) == ROOT { Ok(()) } else { Err(Failure::new("MODEL_ERROR", why)) }
    }

    /// A placement: turned and moved, and nothing else.
    fn rigid(&self, args: &Args, i: usize) -> Got<Frame> {
        let m = self.matrix(args, i)?;
        let frame = Frame::from_matrix(&m);
        let unit = |v: V3| (v.len() - 1.0).abs() < 1e-6;
        let straight = unit(frame.x) && unit(frame.y) && frame.x.cross(frame.y).dist(frame.z) < 1e-6;
        if straight { Ok(frame) } else { Err(args.wrong(i, "a Matrix3D that only turns and moves")) }
    }

    /// Where a component is, seen from the root: the first time that it is met there, from the top down. None if that
    /// is suppressed.
    fn stands(&self, component: &str) -> Option<Frame> {
        let mut all = Vec::new();
        self.descendants(ROOT, &no_path(), &mut all);
        let Some(first) = all.iter().find(|path| self.component_at(path) == component) else {
            return Some(Frame::WORLD);
        };
        let there = first.iter().all(|id| self.model.doc.feature(id).is_none_or(|f| !f.suppressed));
        there.then(|| self.frame_at(first))
    }

    fn motion_named(&self, name: &str, args: &Args) -> Got<Option<Motion>> {
        let axis = |what: &str| match args.index(0)? {
            0 => Ok(Along::X),
            1 => Ok(Along::Y),
            2 => Ok(Along::Z),
            3 => Err(needs_fusion(what)),
            _ => Err(args.wrong(0, "one of adsk.fusion.JointDirections")),
        };
        Ok(Some(match name {
            "setAsRigidJointMotion" => Motion::Rigid,
            "setAsRevoluteJointMotion" => {
                Motion::Revolute { axis: axis("A joint that turns on a custom axis")?, value: 0.0 }
            }
            "setAsSliderJointMotion" => {
                Motion::Slider { axis: axis("A joint that slides in a custom direction")?, value: 0.0 }
            }
            _ => return Ok(None),
        }))
    }

    pub(crate) fn call_joint_input(&mut self, handle: u32, name: &str, args: &Args) -> Got<Option<Value>> {
        let Some(motion) = self.motion_named(name, args)? else { return Ok(None) };
        if let Some(Obj::Input(input)) = self.objects.get_mut(handle as usize) {
            input.motion = motion;
        }
        Ok(Some(true.into()))
    }

    pub(crate) fn call_assembly(&mut self, obj: &Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        match (obj, name) {
            (Obj::Occurrence(path), "deleteMe") => match path.last() {
                // A copy goes with the pattern that made it, and so with all others.
                Some(id) => self.delete_feature(first_word(id)),
                None => Ok(None),
            },
            (Obj::Occurrence(path), "createForAssemblyContext") => {
                let Obj::Occurrence(within) = self.obj(args, 0, "an Occurrence")? else {
                    return Err(args.wrong(0, "an Occurrence"));
                };
                let Some(id) = path.last().filter(|id| self.component_of(id) == self.component_at(&within)) else {
                    return Err(args.wrong(0, "an occurrence of the component it belongs to"));
                };
                let seen = within.iter().chain([id]).cloned().collect();
                Ok(Some(self.put(Obj::Occurrence(seen))))
            }
            (Obj::Occurrence(path), "getPhysicalProperties") => {
                self.whole(&self.component_at(path), path, "physicalProperties")
            }
            (Obj::Occurrence(path), "activate") => {
                self.active = self.component_at(path);
                Ok(Some(true.into()))
            }
            (Obj::Feature(id), "deleteMe") => self.delete_feature(id),
            (Obj::Feature(id), _) => {
                let Some(motion) = self.motion_named(name, args)? else { return Ok(None) };
                self.change_of(id, |doc| {
                    if let Some(f) = doc.feature_mut(id) {
                        f.set_motion(motion);
                    }
                    Ok(())
                })?;
                Ok(Some(true.into()))
            }
            (
                Obj::List(List::Occurrences(parent)),
                "addNewComponent" | "addNewSheetMetalComponent" | "addExistingComponent",
            ) => {
                let new = name != "addExistingComponent";
                let place = self.rigid(args, if new { 0 } else { 1 })?;
                let doc = &self.model.doc;
                let first =
                    !doc.timeline.iter().any(|f| f.component == *parent && matches!(f.what, What::Occurrence(_)));
                let places = if new {
                    self.new_component(parent, name == "addNewSheetMetalComponent")?
                } else {
                    let Obj::Component(id) = self.obj(args, 0, "a Component")? else {
                        return Err(args.wrong(0, "a Component"));
                    };
                    let mut inside = Vec::new();
                    self.descendants(&id, &no_path(), &mut inside);
                    if id == *parent || id == ROOT || inside.iter().any(|p| self.component_at(p) == *parent) {
                        return Err(args.wrong(0, "a component that does not contain the one it is placed in"));
                    }
                    id
                };
                let others = self.model.doc.timeline.iter().filter_map(|f| match &f.what {
                    What::Occurrence(o) if o.places == places => Some((f, o)),
                    _ => None,
                });
                let number = self.model.doc.next_number(&places);
                // As Fusion has it: the first part in a component is grounded, but a copy only if its source is now.
                let source = others.clone().next();
                let grounded = source.map_or(first, |(_, o)| o.grounded);
                // To Fusion an identity matrix says nothing, and the copy goes to where the first one is. Any other
                // it takes as it is in the root only, and turns it in a component.
                let nowhere = place.near(&Frame::WORLD, 1e-12);
                let place = if source.is_some() && (nowhere || *parent != ROOT) {
                    let to = self.stands(parent).ok_or_else(|| {
                        Failure::new("MODEL_ERROR", "Component is not in this design.")
                            .hint("The component that the copy goes into is suppressed.")
                    })?;
                    let first = self.stands(&places).ok_or_else(|| {
                        let why = "Where this copy goes depends on where the first one is, and that is suppressed.";
                        Failure::new("MODEL_ERROR", why).hint("Unsuppress that one first.")
                    })?;
                    let there = to.inverse().then(&first);
                    if nowhere { there } else { there.then(&to).then(&first.inverse()).then(&place) }
                } else {
                    place
                };
                let what = What::Occurrence(Occurrence {
                    places,
                    number,
                    transform: place.matrix(),
                    placed: None,
                    grounded,
                    pins: Vec::new(),
                });
                let id = self.add_feature(parent, what)?;
                Ok(Some(self.put(Obj::Occurrence([id].into()))))
            }
            (Obj::List(List::Joints(component)), "createInput") => {
                if component != ROOT {
                    return Err(needs_fusion("A joint inside a component"));
                }
                let mut input = Input::new("fusion.JointInput", component);
                for (i, prop) in ["geometryOrOriginOne", "geometryOrOriginTwo"].into_iter().enumerate() {
                    if !matches!(self.obj(args, i, "a JointGeometry")?, Obj::JointSide(_)) {
                        return Err(args.wrong(i, "a JointGeometry"));
                    }
                    input.given.insert(prop.into(), args.get(i).cloned().unwrap_or(Value::Null));
                }
                Ok(Some(self.put(Obj::Input(Box::new(input)))))
            }
            (Obj::List(List::Joints(component)), "add") => {
                let input = self.input(args, "fusion.JointInput")?;
                let amount = |prop: &str, kind: Kind| match input.given.get(prop) {
                    Some(v) if *v != Value::Null => input.read(prop, |a| self.quantity(a, 0, kind)),
                    _ => Ok(mahito_model::doc::Quantity {
                        name: String::new(),
                        expression: self.model.doc.units.show(0.0, kind),
                    }),
                };
                let joint = Joint {
                    one: self.side_of(&input, "geometryOrOriginOne")?.end,
                    two: self.side_of(&input, "geometryOrOriginTwo")?.end,
                    motion: input.motion,
                    offset: amount("offset", Kind::Length)?,
                    angle: amount("angle", Kind::Angle)?,
                    flip: input.given.get("isFlipped") == Some(&Value::Bool(true)),
                    carries: true,
                };
                let doc = &self.model.doc;
                if let Some(first) = joint.one.occurrence.as_ref().filter(|id| doc.pinned(id, self.model.marker())) {
                    let name = doc.feature(first).map(|f| doc.feature_name(f)).unwrap_or_default();
                    let why = format!("The first part of a joint is the one that moves, and {name} is pinned.");
                    return Err(Failure::new("MODEL_ERROR", why)
                        .hint("Give the two sides the other way round, or pin it after the joint."));
                }
                let id = self.add_feature(component, What::Joint(joint))?;
                Ok(Some(self.put(Obj::Feature(id))))
            }
            _ => Ok(None),
        }
    }
}
