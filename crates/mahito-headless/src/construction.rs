//! Construction planes, axes and points: the inputs they are made from, and what can be read back.

use mahito_kernel::{Brep, Frame, Surface, V3};
use mahito_model::datum::{By, Datum, PointRef};
use mahito_model::doc::{FaceRef, PathRef, Plane, PlaneRef, What};
use mahito_model::eval::{find_vertex, origin_seat, vertex_ref};
use mahito_model::units::Kind;
use mahito_script::{Failure, Value};

use crate::brep::no_path;
use crate::features::{Input, plain};
use crate::geometry::Curve3;
use crate::{Args, Got, List, Obj, State, ValueIn, failure, needs_fusion};

/// The word the document has for what a collection holds, and the class of what those are made from.
fn collected(list: &List) -> Option<(&String, &'static str)> {
    match list {
        List::Planes(c) => Some((c, "fusion.ConstructionPlaneInput")),
        List::Axes(c) => Some((c, "fusion.ConstructionAxisInput")),
        List::Places(c) => Some((c, "fusion.ConstructionPointInput")),
        _ => None,
    }
}

/// Where an axis square to a face meets it.
fn meets(brep: &Brep, f: usize, axis: &Frame) -> V3 {
    let out = |from: V3| axis.o - axis.z * (axis.o - from).dot(axis.z);
    match brep.surface(f) {
        Surface::Cylinder { o, r, .. } => out(*o) + (axis.o - out(*o)).unit() * *r,
        _ => out(brep.faces[f].inside),
    }
}

/// Fusion has a class for each way to make one.
fn definition(what: &What) -> &'static str {
    let What::Datum(d) = what else { return "fusion.ConstructionPlaneOffsetDefinition" };
    match &d.by {
        By::Through { .. } => "fusion.ConstructionPlaneOffsetThroughPointDefinition",
        By::About { .. } => "fusion.ConstructionPlaneAtAngleOnCurvedFaceDefinition",
        By::Angle { .. } => "fusion.ConstructionPlaneAtAngleDefinition",
        By::Middle { .. } => "fusion.ConstructionPlaneMidplaneDefinition",
        By::Tangent { .. } => "fusion.ConstructionPlaneTangentDefinition",
        By::Touching { .. } => "fusion.ConstructionPlaneTangentAtPointDefinition",
        By::Points { .. } => "fusion.ConstructionPlaneThreePointsDefinition",
        By::Lines { .. } => "fusion.ConstructionPlaneTwoEdgesDefinition",
        By::Across { .. } => "fusion.ConstructionPlanePathDefinition",
        By::Round { .. } => "fusion.ConstructionAxisCircularFaceDefinition",
        By::Along { .. } => "fusion.ConstructionAxisEdgeDefinition",
        By::Between { .. } => "fusion.ConstructionAxisTwoPointDefinition",
        By::Crossing { .. } => "fusion.ConstructionAxisTwoPlaneDefinition",
        By::Normal { bare: true, .. } => "fusion.ConstructionAxisPerpendicularAtPointDefinition",
        By::Normal { .. } => "fusion.ConstructionAxisNormalToFaceAtPointDefinition",
        By::At { .. } => "fusion.ConstructionPointPointDefinition",
        By::Centre { .. } => "fusion.ConstructionPointCenterDefinition",
        By::Meeting { .. } => "fusion.ConstructionPointTwoEdgesDefinition",
        By::Piercing { .. } => "fusion.ConstructionPointEdgePlaneDefinition",
        By::Corner { .. } => "fusion.ConstructionPointThreePlanesDefinition",
        By::Part { .. } => "fusion.ConstructionPointPathDefinition",
    }
}

impl State {
    pub(crate) fn definition_class(&self, id: &str) -> &'static str {
        self.model.doc.feature(id).map_or("core.Base", |f| definition(&f.what))
    }

    /// The object of a construction feature.
    pub(crate) fn constructed(&self, id: &str) -> Obj {
        match self.model.doc.feature(id).map(|f| f.what.word()) {
            Some("Axis") => Obj::Axis(id.to_owned()),
            Some("Point") => Obj::Place(no_path(), id.to_owned()),
            _ => Obj::Plane(id.to_owned()),
        }
    }

    // --- reading arguments -----------------------------------------------------------------

    /// An angle of a plane, a taper or a revolution. Fusion rounds one that is given as a number to a tenth of
    /// a degree, and a text not.
    pub(crate) fn turn(&self, args: &Args, i: usize) -> Got<mahito_model::doc::Quantity> {
        let exact = self.quantity(args, i, Kind::Angle)?;
        Ok(match self.obj(args, i, "a ValueInput")? {
            Obj::Value(ValueIn::Real(v)) => plain(&format!("{} deg", (v.to_degrees() * 10.0).round() / 10.0 + 0.0)),
            _ => exact,
        })
    }

    /// The way a plane looks.
    fn normal_of(&mut self, plane: &PlaneRef, component: &str) -> Got<Option<V3>> {
        Ok(match plane {
            PlaneRef::Origin(name) => origin_seat(name).map(|frame| frame.z),
            PlaneRef::Feature(id) => Some(self.frame_of(id)?.z),
            PlaneRef::Face(face) => match self.face_obj(face, component) {
                Some(Obj::Face(site, f)) => Some(site.brep.normal(f, site.brep.faces[f].inside)),
                _ => None,
            },
        })
    }

    fn face_arg(&mut self, args: &Args, i: usize, component: &str, wanted: &str) -> Got<FaceRef> {
        match self.obj(args, i, wanted)? {
            Obj::Face(site, f) if self.home(&site.body) == component => {
                let (site, f) = self.current_face(&site, f)?;
                Ok(self.face_of(&site, f))
            }
            Obj::Face(..) => Err(needs_fusion("Building on something that belongs to another component")),
            _ => Err(args.wrong(i, wanted)),
        }
    }

    fn point_arg(&mut self, args: &Args, i: usize, component: &str) -> Got<PointRef> {
        let wanted = "a vertex, a sketch point or a construction point";
        let obj = self.obj(args, i, wanted)?;
        let home = match &obj {
            Obj::Vertex(site, _) => self.home(&site.body),
            Obj::SketchPoint(id, _) | Obj::Place(_, id) => self.component_of(id),
            Obj::OriginPoint(_, c) => c.clone(),
            Obj::Point(_) => {
                return Err(args.wrong(i, wanted).hint(
                    "A design with a history takes no loose point here, in Fusion neither: draw it as a sketch point.",
                ));
            }
            _ => return Err(args.wrong(i, wanted)),
        };
        if home != component {
            return Err(needs_fusion("Building on something that belongs to another component"));
        }
        self.point_ref(&obj)
    }

    /// How a feature refers to a point, in the component it is in.
    pub(crate) fn point_ref(&mut self, obj: &Obj) -> Got<PointRef> {
        Ok(match obj {
            Obj::Vertex(site, v) => {
                let (site, v) = self.current_vertex(site, *v)?;
                let home = self.frame_at(&site.path).inverse();
                let corner = vertex_ref(site.own.iter(), &site.brep, v, &home);
                PointRef::Vertex(corner.ok_or_else(|| needs_fusion("Building on the place where a round edge closes"))?)
            }
            Obj::SketchPoint(s, id) => PointRef::Sketch([s.clone(), id.clone()]),
            Obj::Place(_, id) => PointRef::Feature(id.clone()),
            _ => PointRef::Origin("O".into()),
        })
    }

    fn curve_arg(&mut self, args: &Args, i: usize, component: &str, wanted: &str) -> Got<PathRef> {
        match self.obj(args, i, wanted)? {
            Obj::SketchCurve(s, id) if self.component_of(&s) == component => Ok(PathRef::Curve([s, id])),
            Obj::Edge(site, e) if self.home(&site.body) == component => {
                let (site, e) = self.current_edge(&site, e)?;
                Ok(PathRef::Edge(self.edge_of(&site, e)))
            }
            Obj::SketchCurve(..) | Obj::Edge(..) => {
                Err(needs_fusion("Building on something that belongs to another component"))
            }
            _ => Err(args.wrong(i, wanted)),
        }
    }

    // --- making them -----------------------------------------------------------------------

    pub(crate) fn call_construction(&mut self, list: &List, name: &str, args: &Args) -> Got<Option<Value>> {
        let Some((component, class)) = collected(list) else { return Ok(None) };
        match name {
            "createInput" => Ok(Some(self.put(Obj::Input(Box::new(Input::new(class, component)))))),
            "add" => {
                let input = self.input(args, class)?;
                let what = input.made.clone().ok_or_else(|| {
                    input.missing("definition").hint("One of its `setBy...` methods says how it is made.")
                })?;
                let id = self.add_feature(component, what)?;
                let made = self.constructed(&id);
                Ok(Some(self.put(made)))
            }
            _ => Ok(None),
        }
    }

    /// What one of the `setBy...` methods of an input asks for.
    pub(crate) fn construction(&mut self, input: &Input, name: &str, args: &Args) -> Got<Option<What>> {
        let c = &input.component;
        let round = "a cylindrical face";
        let curve = "a sketch curve or an edge";
        let by = match (input.class.trim_start_matches("fusion.Construction"), name) {
            ("PlaneInput", "setByOffset") => {
                let (from, offset) = (self.plane_arg(args, 0, c)?, self.quantity(args, 1, Kind::Length)?);
                return Ok(Some(What::Plane(Plane { from, offset })));
            }
            ("PlaneInput", "setByOffsetThroughPoint") => {
                By::Through { plane: self.plane_arg(args, 0, c)?, point: self.point_arg(args, 1, c)? }
            }
            ("PlaneInput", "setByAngle") => By::Angle {
                line: self.axis_ref(args, 0, c)?,
                angle: self.turn(args, 1)?,
                plane: self.plane_arg(args, 2, c)?,
            },
            ("PlaneInput", "setByAngleOnCurvedFace") => {
                let (face, angle) = (self.face_arg(args, 0, c, round)?, self.turn(args, 1)?);
                let plane = self.plane_arg(args, 2, c)?;
                let axis = match self.face_obj(&face, c) {
                    Some(Obj::Face(site, f)) => site.brep.surface(f).axis().map(|(_, d)| d),
                    _ => None,
                };
                // All that Fusion looks at in the plane.
                let normal = self.normal_of(&plane, c)?;
                if axis.zip(normal).is_some_and(|(d, n)| d.cross(n).len() < 1e-6) {
                    return Err(Failure::new("MODEL_ERROR", "The plane is square to the axis of the face.")
                        .hint("Take one that is not. The angle does not count from it."));
                }
                By::About { face, angle }
            }
            ("PlaneInput", "setByTwoPlanes") => {
                By::Middle { one: self.plane_arg(args, 0, c)?, two: self.plane_arg(args, 1, c)? }
            }
            ("PlaneInput", "setByTangent") => By::Tangent {
                face: self.face_arg(args, 0, c, round)?,
                angle: self.turn(args, 1)?,
                plane: self.plane_arg(args, 2, c)?,
            },
            ("PlaneInput", "setByTangentAtPoint") => {
                By::Touching { face: self.face_arg(args, 0, c, "a face")?, point: self.point_arg(args, 1, c)? }
            }
            ("PlaneInput", "setByThreePoints") => By::Points {
                one: self.point_arg(args, 0, c)?,
                two: self.point_arg(args, 1, c)?,
                three: self.point_arg(args, 2, c)?,
            },
            ("PlaneInput", "setByTwoEdges") => {
                By::Lines { one: self.axis_ref(args, 0, c)?, two: self.axis_ref(args, 1, c)? }
            }
            ("PlaneInput", "setByDistanceOnPath") => {
                By::Across { curve: self.curve_arg(args, 0, c, curve)?, at: self.quantity(args, 1, Kind::Scalar)? }
            }
            ("PlaneInput", "setByPath") => {
                return Err(needs_fusion("A plane by a path").hint("`setByDistanceOnPath` takes the curve itself."));
            }
            ("PlaneInput", "setByPerpendicularToPlane") => {
                return Err(needs_fusion("A plane square to a plane")
                    .hint("`setByAngle(line, value(\"90 deg\"), plane)` makes one through a line."));
            }

            ("AxisInput", "setByCircularFace") => {
                By::Round { face: self.face_arg(args, 0, c, "a cylinder or a cone")? }
            }
            ("AxisInput", "setByEdge") => By::Along { line: self.axis_ref(args, 0, c)? },
            ("AxisInput", "setByTwoPoints") => {
                By::Between { one: self.point_arg(args, 0, c)?, two: self.point_arg(args, 1, c)? }
            }
            ("AxisInput", "setByTwoPlanes") => {
                By::Crossing { one: self.plane_arg(args, 0, c)?, two: self.plane_arg(args, 1, c)? }
            }
            ("AxisInput", "setByPerpendicularAtPoint" | "setByNormalToFaceAtPoint") => By::Normal {
                face: self.face_arg(args, 0, c, "a face")?,
                point: self.point_arg(args, 1, c)?,
                bare: name == "setByPerpendicularAtPoint",
            },

            ("PointInput", "setByPoint") => By::At { point: self.point_arg(args, 0, c)? },
            ("PointInput", "setByCenter") => {
                By::Centre { curve: self.curve_arg(args, 0, c, "a round edge or a sketch circle or arc")? }
            }
            ("PointInput", "setByTwoEdges") => {
                By::Meeting { one: self.axis_ref(args, 0, c)?, two: self.axis_ref(args, 1, c)? }
            }
            ("PointInput", "setByEdgePlane") => {
                By::Piercing { line: self.axis_ref(args, 0, c)?, plane: self.plane_arg(args, 1, c)? }
            }
            ("PointInput", "setByThreePlanes") => By::Corner {
                one: self.plane_arg(args, 0, c)?,
                two: self.plane_arg(args, 1, c)?,
                three: self.plane_arg(args, 2, c)?,
            },
            ("PointInput", "setByDistanceOnPath") => {
                By::Part { curve: self.curve_arg(args, 0, c, curve)?, at: self.quantity(args, 1, Kind::Scalar)? }
            }

            ("PlaneInput", "setByPlane") | ("AxisInput", "setByLine") => {
                let message =
                    format!("{}: a design with a history takes no loose geometry here, in Fusion neither.", args.what);
                return Err(Failure::new("MODEL_ERROR", message)
                    .hint("Make it from planes, edges and points that are in the design."));
            }
            _ => return Ok(None),
        };
        Ok(Some(What::Datum(Datum { by })))
    }

    // --- reading ---------------------------------------------------------------------------

    pub(crate) fn get_construction(&mut self, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        if let (Obj::Place(path, _) | Obj::OriginPoint(path, _), "assemblyContext" | "nativeObject") = (obj, prop) {
            let made = match (obj, prop) {
                _ if path.is_empty() => return Ok(Some(Value::Null)),
                (_, "assemblyContext") => Obj::Occurrence(path.clone()),
                (Obj::Place(_, id), _) => Obj::Place(no_path(), id.clone()),
                (_, _) => Obj::OriginPoint(no_path(), self.component_at(path)),
            };
            return Ok(Some(self.put(made)));
        }
        let made = match obj {
            Obj::OriginPlane(c, _) | Obj::OriginAxis(c, _) | Obj::OriginPoint(_, c) => match prop {
                "name" => return Ok(Some(self.name_of(obj).unwrap_or_else(|| "O".into()).into())),
                "component" => Obj::Component(c.clone()),
                "geometry" => match obj {
                    Obj::OriginPoint(path, _) => Obj::Point(self.frame_at(path).o),
                    _ => origin_geometry(obj),
                },
                "isLightBulbOn" => return Ok(Some(true.into())),
                "healthState" => return Ok(Some(0.0.into())),
                "errorOrWarningMessage" => return Ok(Some("".into())),
                "definition" | "timelineObject" => return Ok(Some(Value::Null)),
                _ => return Ok(None),
            },
            Obj::Plane(id) | Obj::Axis(id) | Obj::Place(_, id) => match prop {
                "name" => return Ok(self.name_of(obj).map(Value::from)),
                "component" => Obj::Component(self.component_of(id)),
                "geometry" => {
                    let frame = self.frame_of(id)?;
                    match obj {
                        Obj::Plane(_) => shown(frame),
                        Obj::Place(path, _) => Obj::Point(self.frame_at(path).point(frame.o)),
                        _ => Obj::Curve(Curve3::Infinite { o: frame.o, d: frame.z }),
                    }
                }
                "isLightBulbOn" => return Ok(Some(true.into())),
                "healthState" => return Ok(Some(self.health(id).0.into())),
                "errorOrWarningMessage" => return Ok(Some(self.health(id).1.into())),
                "definition" => Obj::Definition(id.clone()),
                "timelineObject" => Obj::TimelineItem(id.clone()),
                _ => return Ok(None),
            },
            Obj::Definition(id) => return self.get_definition(id, prop),
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    /// What it was made from, by the names Fusion has for that.
    fn get_definition(&mut self, id: &str, prop: &str) -> Got<Option<Value>> {
        let Some(what) = self.model.doc.feature(id).map(|f| f.what.clone()) else { return Ok(None) };
        let c = self.component_of(id);
        let mut quantity = None;
        what.each(&mut |_, _, q| quantity = Some(q.name.clone()));
        if let ("offset" | "angle" | "distance", Some(name)) = (prop, quantity) {
            return Ok(Some(self.put(Obj::ModelParameter(name))));
        }
        let which = |all: &[&'static str]| all.iter().position(|end| prop.ends_with(end)).unwrap_or(0);
        const ORDER: [&str; 3] = ["One", "Two", "Three"];
        let by = match &what {
            What::Datum(d) => &d.by,
            What::Plane(p) => return Ok(Some(self.shown_as(|s| s.plane_obj(&p.from, &c)))),
            _ => return Ok(None),
        };
        Ok(Some(match by {
            By::Through { point, .. } if prop == "point" => self.shown_as(|s| s.point_obj(point, &c)),
            By::Through { plane, .. } => self.shown_as(|s| s.plane_obj(plane, &c)),
            By::About { face, .. } if prop == "curvedFace" => self.shown_as(|s| s.face_obj(face, &c)),
            By::About { .. } => Value::Null,
            By::Angle { line, .. } if prop == "linearEntity" => self.shown_as(|s| s.axis_obj(line, &c)),
            By::Tangent { face, .. } if prop == "tangentFace" => self.shown_as(|s| s.face_obj(face, &c)),
            By::Angle { plane, .. } | By::Tangent { plane, .. } => self.shown_as(|s| s.plane_obj(plane, &c)),
            By::Middle { one, two } | By::Crossing { one, two } => {
                let plane = [one, two][which(&ORDER)];
                self.shown_as(|s| s.plane_obj(plane, &c))
            }
            By::Normal { bare: true, face, .. } if prop == "point" => {
                let (axis, face) = (self.frame_of(id)?, self.face_obj(face, &c));
                let Some(Obj::Face(site, f)) = face else { return Ok(Some(Value::Null)) };
                self.put(Obj::Point(meets(&site.brep, f, &axis)))
            }
            By::Touching { point, .. } | By::Normal { point, .. } if prop == "pointEntity" => {
                self.shown_as(|s| s.point_obj(point, &c))
            }
            By::Touching { face, .. } | By::Normal { face, .. } | By::Round { face } => {
                self.shown_as(|s| s.face_obj(face, &c))
            }
            By::Points { one, two, three } => {
                let point = [one, two, three][which(&ORDER)];
                self.shown_as(|s| s.point_obj(point, &c))
            }
            By::Between { one, two } => {
                let point = [one, two][which(&ORDER)];
                self.shown_as(|s| s.point_obj(point, &c))
            }
            By::Lines { one, two } | By::Meeting { one, two } => {
                let line = [one, two][which(&ORDER)];
                self.shown_as(|s| s.axis_obj(line, &c))
            }
            By::Along { line } => self.shown_as(|s| s.axis_obj(line, &c)),
            By::At { point } => self.shown_as(|s| s.point_obj(point, &c)),
            By::Centre { curve: PathRef::Curve([sketch, curve]) } => {
                self.put(Obj::SketchCurve(sketch.clone(), curve.clone()))
            }
            By::Centre { curve: PathRef::Edge(edge) } => self.shown_as(|s| s.edge_obj(edge, &c)),
            By::Piercing { line, .. } if prop == "edge" => self.shown_as(|s| s.axis_obj(line, &c)),
            By::Piercing { plane, .. } => self.shown_as(|s| s.plane_obj(plane, &c)),
            By::Corner { one, two, three } => {
                let plane = [one, two, three][which(&ORDER)];
                self.shown_as(|s| s.plane_obj(plane, &c))
            }
            By::Across { curve, .. } | By::Part { curve, .. } if prop == "path" => {
                let closed = self.model.path_closes(id, std::slice::from_ref(curve)).map_err(failure)?;
                self.put(Obj::SweepPath(c, [curve.clone()].into(), closed))
            }
            By::Across { .. } | By::Part { .. } => return Ok(None),
        }))
    }

    /// Hands out what a reference is found to mean, or nothing if it is gone.
    fn shown_as(&mut self, find: impl FnOnce(&mut State) -> Option<Obj>) -> Value {
        find(self).map_or(Value::Null, |obj| self.put(obj))
    }

    pub(crate) fn point_obj(&mut self, r: &PointRef, component: &str) -> Option<Obj> {
        match r {
            PointRef::Origin(_) => Some(Obj::OriginPoint(no_path(), component.to_owned())),
            PointRef::Sketch([s, id]) => Some(Obj::SketchPoint(s.clone(), id.clone())),
            PointRef::Feature(id) => Some(Obj::Place(no_path(), id.clone())),
            PointRef::Vertex(vertex) => {
                let bodies = self.model.bodies().iter().filter(|b| b.component == component);
                let (body, v, _) = find_vertex(bodies, vertex)?;
                let id = body.id.clone();
                self.site(&no_path(), &id).ok().map(|site| Obj::Vertex(site, v))
            }
        }
    }

    /// A construction point as an occurrence of its component has it.
    pub(crate) fn placed_point(&mut self, point: &Obj, args: &Args) -> Got<Value> {
        let wanted = "an occurrence of the component it belongs to";
        let Obj::Occurrence(path) = self.obj(args, 0, wanted)? else { return Err(args.wrong(0, wanted)) };
        let there = self.component_at(&path);
        Ok(match point {
            Obj::Place(_, id) if self.component_of(id) == there => self.put(Obj::Place(path, id.clone())),
            Obj::OriginPoint(_, component) if *component == there => self.put(Obj::OriginPoint(path, there)),
            _ => return Err(args.wrong(0, wanted)),
        })
    }
}

fn shown(frame: Frame) -> Obj {
    Obj::Surface { surface: Surface::Plane { o: frame.o, n: frame.z }, frame, radius: 0.0 }
}

fn origin_geometry(obj: &Obj) -> Obj {
    match obj {
        Obj::OriginPlane(_, name) => shown(origin_seat(name).unwrap_or(Frame::WORLD)),
        Obj::OriginAxis(_, name) => {
            let d = match *name {
                "X" => V3::X,
                "Y" => V3::Y,
                _ => V3::Z,
            };
            Obj::Curve(Curve3::Infinite { o: V3::ZERO, d })
        }
        _ => Obj::Point(V3::ZERO),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mahito_model::Model;
    use serde_json::{Value as Json, json};

    use crate::Headless;
    use crate::tests::{as_in_0_1_4, built, open};

    /// Short ways to make them, and to say where they and a sketch on them lie.
    const MAKE: &str = r#"
        const by = (kind) => (way, ...from) => { const input = root[kind].createInput(); input[`setBy${way}`](...from); return root[kind].add(input) }
        const plane = by("constructionPlanes"), axis = by("constructionAxes"), dot = by("constructionPoints")
        const X = root.xConstructionAxis, Y = root.yConstructionAxis, Z = root.zConstructionAxis, on = sketch()
        const seg = (x0, y0, x1, y1) => line(on, point(x0, y0, 0), point(x1, y1, 0)), xyz = (p) => [p.x, p.y, p.z]
        const spot = (x, y, z = 0) => { const s = z ? sketch(plane("Offset", XY, value(z))) : on; return s.sketchPoints.add(point(x, y, 0)) }
        const lies = (p) => { const s = sketch(p); return [p.geometry.normal, s.xDirection, s.origin].map(xyz) }
        const tube = (x, y, h = "20 mm") => barrel(rod(x, y, 0.5, h).bodies.item(0), 0.5)
        const edge = (b, ...at) => b.edges.toArray().find((e) => e.pointOnEdge && Math.hypot(...xyz(e.pointOnEdge).map((v, i) => v - at[i])) < 1e-6)
        const vertex = (b, ...at) => b.vertices.toArray().find((v) => Math.hypot(...xyz(v.geometry).map((c, i) => c - at[i])) < 1e-6)
        const refused = (make) => { try { make(); return "nothing" } catch (e) { return `${e.code}: ${e.message}` } }
    "#;

    fn made(script: &str) -> Json {
        built(&open(), &format!("{MAKE}\n{script}"))
    }

    fn near(name: &str, is: &Json, wanted: &Json) {
        match (is, wanted) {
            (Json::Array(a), Json::Array(b)) if a.len() == b.len() => {
                a.iter().zip(b).enumerate().for_each(|(i, (a, b))| near(&format!("{name}/{i}"), a, b));
            }
            _ => match (is.as_f64(), wanted.as_f64()) {
                (Some(a), Some(b)) => assert!((a - b).abs() < 2e-6, "{name}: {a} is not {b}"),
                _ => assert_eq!(is, wanted, "{name}"),
            },
        }
    }

    /// Measured in Fusion 2707.1.38: the normal of each plane, and the x axis and the origin of a sketch on it.
    #[test]
    fn planes_look_the_way_they_do_in_fusion() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let cases = [
            (
                "line",
                "plane('Angle', seg(1, 2, 3, 3), value('30 deg'), XY)",
                json!([[0.2236068, -0.4472136, 0.8660254], [0.89442719, 0.4472136, 0], [-0.15, 0.3, -0.5809475]]),
            ),
            (
                "line drawn back",
                "plane('Angle', seg(3, 3, 1, 2), value('30 deg'), XY)",
                json!([[-0.2236068, 0.4472136, 0.8660254], [-0.89442719, -0.4472136, 0], [-0.15, 0.3, 0.5809475]]),
            ),
            (
                "no angle",
                "plane('Angle', seg(1, 2, 3, 3), value('0 deg'), XY)",
                json!([[0, 0, 1], [1, 0, 0], [0, 0, 0]]),
            ),
            (
                "a number is rounded",
                "plane('Angle', X, value(0.5), XY)",
                json!([[0, -0.47869186, 0.87798298], [1, 0, 0], [0, 0, 0]]),
            ),
            (
                "a text is not",
                "plane('Angle', X, value('12.34 deg'), XY)",
                json!([[0, -0.21371244, 0.97689661], [1, 0, 0], [0, 0, 0]]),
            ),
            (
                "edge",
                "plane('Angle', edge(box(1, 1, 3, 2, '10 mm').bodies.item(0), 2, 2, 1), value('30 deg'), flat(body(), 'z', true))",
                json!([[0, 0.5, 0.8660254], [-1, 0, 0], [0, 0.9330127, 1.6160254]]),
            ),
            (
                "round face",
                "plane('AngleOnCurvedFace', tube(2, 1), value('30 deg'), XZ)",
                json!([[-0.5, 0.8660254, 0], [0, 0, 1], [0.0669873, -0.1160254, 0]]),
            ),
            (
                "halfway",
                "plane('TwoPlanes', plane('Offset', XY, value(4)), plane('Offset', XY, value(1)))",
                json!([[0, 0, 1], [1, 0, 0], [0, 0, 2.5]]),
            ),
            ("between two that cross", "plane('TwoPlanes', XY, XZ)", json!([[0, -half, half], [1, 0, 0], [0, 0, 0]])),
            (
                "the other way round",
                "plane('TwoPlanes', XZ, XY)",
                json!([[0, half, -half], [0, half, half], [0, 0, 0]]),
            ),
            (
                "tilted",
                "plane('TwoPlanes', XY, plane('Angle', seg(1, 2, 3, 3), value('25 deg'), XY))",
                json!([
                    [-0.43661285, 0.8732257, 0.21643961],
                    [0.84328792, 0.31342415, 0.43661285],
                    [-0.57189234, 1.14378467, 0.28350095]
                ]),
            ),
            (
                "tangent",
                "plane('Tangent', tube(2, 1), value('0 deg'), XZ)",
                json!([[0, -1, 0], [-1, 0, 0], [0, 0.5, 0]]),
            ),
            (
                "tangent, turned",
                "plane('Tangent', tube(2, 1), value('30 deg'), XZ)",
                json!([[0.5, -0.8660254, 0], [0.8660254, 0.5, 0], [0.3169873, -0.54903811, 0]]),
            ),
            (
                "tangent, extruded down",
                "plane('Tangent', tube(2, 1, '-20 mm'), value('30 deg'), XZ)",
                json!([[-0.5, -0.8660254, 0], [-0.8660254, 0.5, 0], [0.6830127, 1.1830127, 0]]),
            ),
            (
                "tangent at a point",
                "plane('TangentAtPoint', tube(2, 1), spot(3, 3, 1))",
                json!([[0.4472136, 0.89442719, 0], [-0.89442719, 0.4472136, 0], [1.0236068, 2.0472136, 0]]),
            ),
            (
                "three points",
                "plane('ThreePoints', spot(1, 0), spot(4, 1), spot(2, 3, 1))",
                json!([
                    [0.11624764, -0.34874292, 0.92998111],
                    [0.9486833, 0.31622777, 0],
                    [0.01351351, -0.04054054, 0.10810811]
                ]),
            ),
            (
                "three corners",
                "(() => { const b = box(1, 1, 3, 2, '10 mm').bodies.item(0); return plane('ThreePoints', vertex(b, 1, 1, 0), vertex(b, 3, 1, 1), vertex(b, 1, 2, 1)) })()",
                json!([
                    [-0.33333333, -0.66666667, 0.66666667],
                    [0.89442719, -0.4472136, 0],
                    [0.33333333, 0.66666667, -0.66666667]
                ]),
            ),
            (
                "through a point",
                "plane('OffsetThroughPoint', XY, spot(1, 2, 3))",
                json!([[0, 0, 1], [1, 0, 0], [0, 0, 3]]),
            ),
            (
                "across a line",
                "plane('DistanceOnPath', seg(1, 2, 3, 3), value(0.25))",
                json!([[0.89442719, 0.4472136, 0], [0, 0, 1], [1.5, 2.25, 0]]),
            ),
            (
                "across an arc",
                "plane('DistanceOnPath', turning(on, point(0, 0, 0), point(2, 0, 0), Math.PI / 2), value(0.25))",
                json!([[-0.38268343, 0.92387953, 0], [0, 0, 1], [1.84775907, 0.76536686, 0]]),
            ),
        ];
        for (name, script, wanted) in cases {
            near(name, &made(&format!("return lies({script})")), &wanted);
        }
    }

    #[test]
    fn axes_and_points_lie_where_they_do_in_fusion() {
        let said = made(
            r#"
            const way = (a) => xyz(a.geometry.direction), at = (p) => xyz(p.geometry), a = seg(0, 0, 1, 1), b = seg(5, 0, 5, 1), top = tube(20, 0), low = tube(30, 0, "-20 mm")
            return [
              way(axis("CircularFace", top)), way(axis("CircularFace", low)), way(axis("Edge", seg(3, 3, 1, 2))), way(axis("TwoPoints", spot(0, 0), spot(3, 4))),
              way(axis("TwoPlanes", XY, XZ)), way(axis("TwoPlanes", XY, YZ)), way(axis("NormalToFaceAtPoint", top, spot(23, 4))),
              at(dot("TwoEdges", a, b)), at(dot("EdgePlane", a, plane("Offset", YZ, value(7)))), at(dot("ThreePlanes", plane("Offset", XY, value(1)), XZ, plane("Offset", YZ, value(7)))),
              at(dot("Center", circle(on, 8, 9, 1))), at(dot("DistanceOnPath", seg(1, 2, 3, 3), value(0.25))), at(dot("Point", spot(1, 2, 3))),
            ]"#,
        );
        let wanted = json!([
            [0, 0, 1],
            [0, 0, -1],
            [-0.89442719, -0.4472136, 0],
            [0.6, 0.8, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0.6, 0.8, 0],
            [5, 5, 0],
            [7, 7, 0],
            [7, 0, 1],
            [8, 9, 0],
            [1.5, 2.25, 0],
            [1, 2, 3],
        ]);
        near("axes and points", &said, &wanted);
    }

    /// By the way the axis goes, and neither by the plane nor by a turn of the body.
    #[test]
    fn a_plane_about_a_round_face_starts_where_it_does_in_fusion() {
        let said = made(
            r#"
            const wall = (b) => b.faces.toArray().find((f) => !isPlane(f)), pin = (on) => { const s = sketch(on); circle(s, 11, 2, 0.2); return extrude(prof(s), "10 mm").bodies.item(0) }
            const ways = (b) => [XY, XZ, YZ].map((from) => { try { return xyz(plane("AngleOnCurvedFace", wall(b), value("0 deg"), from).geometry.normal) } catch (e) { return e.message.replace(/^Plane\d+: /, "") } }).filter((way) => way !== "The plane is square to the axis of the face.")
            const list = root.features.circularPatternFeatures, input = list.createInput(collection([pin(XY)]), Z); input.quantity = value("4"); list.add(input)
            const slants = [[1, 2, 3], [3, -2, 1], [3, 1, 2], [2, 1, 1]].map(([x, y, z]) => { const h = Math.hypot(x, y), hinge = line(sketch(), point(0, 0, 0), point(-y / h, x / h, 0)); return plane("Angle", hinge, value(`${Math.atan2(h, z) * 180 / Math.PI} deg`), XY) })
            return [...root.bRepBodies.toArray(), ...[XZ, YZ, plane("Angle", Z, value("25 deg"), XZ), plane("Angle", X, value("40 deg"), XY), ...slants].map(pin)].map(ways)"#,
        );
        let (x, y, z) = (json!([1, 0, 0]), json!([0, 1, 0]), json!([0, 0, 1]));
        let turned = json!([y, y]);
        let both = [&turned, &turned, &turned, &turned].map(Json::clone);
        let slanting = [
            json!([0.96362411, -0.14824986, -0.22237479]),
            json!([-0.22237479, 0.14824986, 0.96362411]),
            json!([-0.22237479, 0.96362411, -0.14824986]),
            json!(
                "A plane about a round face that slants as much to one axis as to another is not something Mahito's own kernel can do."
            ),
        ];
        let others = [json!([z, z]), json!([z, z]), json!([z, z, z]), json!([x, x, x])];
        let wanted = both.into_iter().chain(others).chain(slanting.map(|way| json!([way, way, way])));
        near("ways", &said, &Json::Array(wanted.collect()));
    }

    /// Fusion's numbers: x of a sketch across a curve is the `uDirection` of its plane whichever way that goes.
    #[test]
    fn a_sketch_across_a_curve_turns_with_it() {
        let said = made(
            r#"
            const path = seg(0, 0, 2, 0), across = plane("DistanceOnPath", path, value(0.5)), all = [across, plane("Offset", across, value(0.5))].map((p) => sketch(p))
            const at = () => all.map((s) => [xyz(s.origin), xyz(s.xDirection), xyz(s.yDirection)]), out = [at()[1]]; all.pop()
            for (const [x, y] of [[0, 1], [-1, 0], [1, -1]]) { path.endSketchPoint.move(C.Vector3D.create(x, y, 0)); out.push(at()[0]) }
            return out"#,
        );
        let half = std::f64::consts::FRAC_1_SQRT_2;
        // The first is on a plane parallel to it, where that does not count.
        let wanted = json!([
            [[1.5, 0, 0], [0, 0, -1], [0, 1, 0]],
            [[1, 0.5, 0], [0, 0, 1], [0.4472136, -0.89442719, 0]],
            [[0.5, 0.5, 0], [0, 0, 1], [half, -half, 0]],
            [[1, 0, 0], [0, 0, 1], [0, -1, 0]],
        ]);
        near("sketches", &said, &wanted);
    }

    /// Measured in Fusion as well: a body is made higher under what is built on it.
    #[test]
    fn they_go_along_with_what_they_are_made_from() {
        let said = made(
            r#"
            const low = box(1, 1, 3, 2, "10 mm"), b = low.bodies.item(0), rim = edge(b, 2, 1, 1)
            const p = plane("Angle", rim, value("30 deg"), flat(b, "z", true)), a = axis("Edge", rim), q = dot("Point", vertex(b, 3, 1, 1))
            const s = sketch(p); circle(s, 0, 0, 0.3); const pin = extrude(prof(s), "10 mm").bodies.item(0)
            const now = () => [xyz(p.geometry.normal), xyz(a.geometry.direction), xyz(q.geometry), xyz(pin.physicalProperties.centerOfMass)], out = [now()]
            low.extentOne.distance.expression = "25 mm"; out.push(now()); return out"#,
        );
        let normal = json!([0, -0.5, 0.8660254]);
        near("before", &said[0], &json!([normal, [1, 0, 0], [3, 1, 1], [0, -0.4330127, 0.75]]));
        near("after", &said[1], &json!([normal, [1, 0, 0], [3, 1, 2.5], [0, -1.08253175, 1.875]]));
    }

    /// Also as in Fusion: when a hole takes a corner away, its point goes to the nearest of those that the same
    /// faces meet in, also where another point is, and each returns to its own.
    #[test]
    fn a_point_on_a_corner_that_went_is_on_the_nearest_like_it() {
        let said = made(
            r#"
            const P = design.userParameters.add("x", value("30 mm"), "mm", ""); box(0, 0, 6, 4, "10 mm")
            const s = sketch(); circle(s, 3, 0, 1); s.sketchDimensions.addDistanceDimension(s.originPoint, s.sketchCurves.sketchCircles.item(0).centerSketchPoint, F.DimensionOrientations.HorizontalDimensionOrientation, point(1, -2, 0)).parameter.expression = "x"
            extrude(prof(s), "10 mm", CUT); const both = [2, 4].map((x) => dot("Point", vertex(body(), x, 0, 1)))
            return ["5 mm", "55 mm", "30 mm"].map((x) => { P.expression = x; return both.map((p) => xyz(p.geometry)) })"#,
        );
        let wanted = json!([[[1.5, 0, 1], [1.5, 0, 1]], [[4.5, 0, 1], [4.5, 0, 1]], [[2, 0, 1], [4, 0, 1]]]);
        near("points", &said, &wanted);
    }

    /// The axes of a sketch on a plane that tilts stay as near as they can, and do not come back with it.
    #[test]
    fn a_sketch_keeps_its_y_when_its_plane_tilts() {
        let said = made(
            r#"
            const p = plane("Angle", seg(0, 0, 2, 1), value("0 deg"), XY), s = sketch(p), angle = p.definition.angle, out = [xyz(s.xDirection)]
            for (const text of ["30 deg", "0 deg"]) { angle.expression = text; out.push(xyz(s.xDirection)) }
            return out"#,
        );
        near("x", &said, &json!([[1, 0, 0], [0.96824584, 0, -0.25], [0.99227788, -0.12403473, 0]]));
    }

    /// Fusion's bodies: a pattern about a construction axis, and a mirror in a plane at an angle.
    #[test]
    fn features_take_them() {
        let said = made(
            r#"
            const a = axis("TwoPoints", spot(0, 0), (() => { const s = sketch(YZ), q = s.modelToSketchSpace(point(0, 1, 0.5)); return s.sketchPoints.add(q) })())
            const p = plane("Angle", Z, value("20 deg"), XZ), b = box(1, 1, 2, 2, "10 mm").bodies.item(0), F_ = root.features
            const i = F_.circularPatternFeatures.createInput(collection([b]), a); i.quantity = value("3"); F_.circularPatternFeatures.add(i)
            F_.mirrorFeatures.add(F_.mirrorFeatures.createInput(collection([b]), p))
            const centres = root.bRepBodies.toArray().map((x) => xyz(x.physicalProperties.centerOfMass))
            // A ring about an axis beside it, a row along another, a hole drilled and a sweep begun on a plane across a line.
            const s = sketch(); circle(s, 20, 0, 0.5); const up = axis("Edge", line(s, point(22, 0, 0), point(22, 1, 0)))
            const turn = F_.revolveFeatures.createInput(prof(s), up, NEW); turn.setAngleExtent(false, value("360 deg")); const ring = F_.revolveFeatures.add(turn).bodies.item(0)
            F_.rectangularPatternFeatures.add(F_.rectangularPatternFeatures.createInput(collection([ring]), up, value("2"), value("20 mm"), F.PatternDistanceType.SpacingPatternDistanceType))
            const path = line(sketch(), point(40, 0, 0), point(43, 4, 0)), start = sketch(plane("DistanceOnPath", path, value(0))); circle(start, 0, 0, 0.5)
            const pipe = sweep(prof(start), path).bodies.item(0)
            return [centres, ring.volume, root.bRepBodies.count, pipe.volume]"#,
        );
        let pi = std::f64::consts::PI;
        let centres = json!([
            [1.5, 1.5, 0.5],
            [-0.94364917, 1.9309475, -0.361895],
            [-0.55635083, 0.7690525, 1.961895],
            [2.11324808, -0.18488525, 0.5],
        ]);
        near("bodies", &said, &json!([centres, pi * pi, 7, 1.25 * pi]));
    }

    /// Some by Fusion too, and the others because nobody has looked what it does.
    #[test]
    fn what_has_no_answer_is_refused() {
        let said = made(
            r#"
            const cone = (() => { const s = sketch(); circle(s, 50, 0, 1); const input = root.features.extrudeFeatures.createInput(prof(s), NEW); input.setDistanceExtent(false, value("10 mm")); input.taperAngle = value("10 deg")
              return root.features.extrudeFeatures.add(input).sideFaces.item(0) })()
            const wall = tube(20, 0), b = box(30, 0, 34, 4, "10 mm").bodies.item(0); fillet([edge(b, 30, 0, 0.5)], "5 mm")
            const out = [
              () => plane("Angle", X, value("30 deg"), YZ), () => plane("Tangent", wall, value("0 deg"), XY), () => plane("Tangent", cone, value("0 deg"), XZ),
              () => plane("TwoEdges", X, plane("Offset", XY, value(1)) && line(sketch(root.constructionPlanes.item(0)), point(0, 0, 0), point(0, 1, 0))), () => axis("TwoPlanes", XY, XY), () => dot("TwoEdges", seg(0, 0, 1, 0), seg(0, 1, 1, 1)),
              () => plane("Angle", edge(b, 30.5, 0, 0.5), value("30 deg"), XY),
              () => dot("Point", point(1, 2, 3)), () => plane("PerpendicularToPlane", XY, value(1), null, true), () => root.constructionPlanes.add(root.constructionPlanes.createInput()),
            ].map(refused)
            return out"#,
        );
        let wanted = [
            "MODEL_ERROR: Plane1: The line is square to the plane",
            "MODEL_ERROR: Plane1: The plane is square to the axis",
            "MODEL_ERROR: Plane1: A tangent plane goes on a cylinder",
            "MODEL_ERROR: Plane2: The two lines neither cross",
            "MODEL_ERROR: Axis1: The two planes are parallel",
            "MODEL_ERROR: Point1: The two lines do not cross",
            "NEEDS_FUSION: Plane2: Which way that edge goes",
            "TYPE_ERROR: adsk.fusion.ConstructionPointInput.setByPoint: point must be a vertex",
            "NEEDS_FUSION: A plane square to a plane",
            "MODEL_ERROR: The ConstructionPlaneInput has no definition yet.",
        ];
        for (is, wanted) in said.as_array().unwrap().iter().zip(wanted) {
            assert!(is.as_str().unwrap().starts_with(wanted), "{is} is not {wanted}");
        }
    }

    /// The middle of each edge of three bodies and the way an axis along it goes in Fusion 2707.1.38: of one
    /// drawn clockwise, of one drawn every which way, and of one with a slot. What is not known is refused.
    #[test]
    fn edges_go_the_way_they_do_in_fusion() {
        let said = made(
            r#"
            const outline = (...p) => { const s = sketch(); for (const [a, b] of p) line(s, point(...a, 0), point(...b, 0)); return extrude(prof(s), "10 mm").bodies.item(0) }
            const [a, b, c, d] = [[0, 0], [0, 2], [3, 2], [3, 0]], slotted = () => { const made = box(0, 0, 3, 2, "10 mm").bodies.item(0); box(1, 0, 2, 1, "10 mm", CUT); return made }
            const ways = (b) => Object.fromEntries(b.edges.toArray().map((e) => { const i = root.constructionAxes.createInput(); i.setByEdge(e)
              try { const d = root.constructionAxes.add(i).geometry.direction; return [xyz(e.pointOnEdge).join(), Math.abs(d.x * d.y) > 1e-6 ? "slant" : ["x", "y", "z"].filter((k) => Math.abs(d[k]) > 0.5).map((k) => (d[k] > 0 ? "+" : "-") + k)[0]] } catch (e_) { return [xyz(e.pointOnEdge).join(), e_.code] } }))
            const all = [slotted, () => outline([a, b], [b, c], [c, d], [d, a]), () => outline([a, d], [a, b], [d, b])].map((make) => ways(make()))
            return [all[1], all[2], all[0]]"#,
        );
        let clockwise = "1.5,0,0 -x|3,0,0.5 +z|1.5,0,1 +x|0,0,0.5 +z|0,1,0 +y|0,1,1 -y|0,2,0.5 +z|1.5,2,0 +x|1.5,2,1 -x|3,2,0.5 +z|3,1,0 -y|3,1,1 +y";
        let mixed =
            "0,1,0 +y|0,0,0.5 +z|0,1,1 -y|0,2,0.5 +z|1.5,1,0 slant|1.5,1,1 slant|3,0,0.5 +z|1.5,0,0 +x|1.5,0,1 +x";
        let slot = "1.5,1,0 -x|2,1,0.5 +z|1.5,1,1 +x|1,1,0.5 +z|2,0.5,0 +y|2,0,0.5 -z|2,0.5,1 -y|1,0.5,0 -y|1,0.5,1 +y|1,0,0.5 +z|2.5,0,1 +x|3,1,1 +y|1.5,2,1 -x|0,1,1 -y|0.5,0,1 +x|2.5,0,0 +x|3,0,0.5 +z|1.5,2,0 -x|0,2,0.5 +z|3,2,0.5 +z|3,1,0 +y|0,0,0.5 +z|0.5,0,0 +x|0,1,0 -y";
        for ((said, fusion), known) in said.as_array().unwrap().iter().zip([clockwise, mixed, slot]).zip([12, 9, 14]) {
            let mut told = 0;
            for (at, way) in fusion.split('|').map(|edge| edge.split_once(' ').unwrap()) {
                let ours = said[at].as_str().unwrap_or_else(|| panic!("no edge at {at}: {said}"));
                assert!(ours == way || ours == "NEEDS_FUSION", "{at}: {ours} is not {way}");
                told += usize::from(ours == way);
            }
            assert_eq!(told, known, "{said}");
        }
    }

    /// The edges of a hole run round it there, however it was drawn. Those in an older document were made as they were
    /// drawn, and do not say that they are another way in Fusion.
    #[test]
    fn edges_of_a_hole_in_an_older_document_are_refused() {
        let new = open();
        let plate = "const s = sketch(); rect(s, 0, 0, 6, 4); rect(s, 2, 1, 4, 3); extrude(s.profiles.toArray().find((p) => area(p) > 10), '10 mm')";
        built(&new, plate);
        let old = Model::new(as_in_0_1_4(&new.model().doc.to_json())).unwrap();
        let ways = r#"const at = (...p) => { const i = root.constructionAxes.createInput(); i.setByEdge(edge(body(), ...p))
              try { return xyz(root.constructionAxes.add(i).geometry.direction) } catch (e) { return e.code } }
            return [at(3, 0, 0), at(3, 1, 0), at(3, 1, 1), at(2, 2, 0), at(2, 1, 0.5)]"#;
        let old = Arc::new(Headless::new(old, false));
        let asked = |host, first: &str| built(host, &format!("{MAKE}\n{first}\n{ways}"));
        let known = json!([[1, 0, 0], [-1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, 0, 1]]);
        let refused = json!([[1, 0, 0], "NEEDS_FUSION", [-1, 0, 0], "NEEDS_FUSION", [0, 0, 1]]);
        assert_eq!([asked(&new, ""), asked(&old, "")], [known.clone(), refused.clone()]);
        // They stay those of a hole when a cut opens it to the outside.
        let cut = "const c = sketch(); rect(c, 3.5, 1.5, 7, 2.5); extrude(prof(c), '10 mm', CUT)";
        assert_eq!([asked(&new, cut), asked(&old, cut)], [known, refused]);
    }

    /// One line can be in the outline and in a hole. Which way its edges go then has not been measured. Two profiles can
    /// have a hole between them that neither has by itself.
    #[test]
    fn edges_of_a_line_in_the_outline_and_in_a_hole_are_refused() {
        let way = |long: &str, ring: &str| {
            let host = open();
            let plate = format!(
                r#"const s = sketch(); for (const p of [[0, 0, 10, 0], [10, 0, 10, 3], {long}, [8, 3, 8, 6], [8, 6, 0, 6], [0, 6, 0, 0], [5, 3, 5, 5], [5, 5, 3, 5], [3, 5, 3, 3]]) line(s, point(p[0], p[1], 0), point(p[2], p[3], 0))
                extrude({ring}, "10 mm")"#
            );
            built(&host, &plate);
            let old = Model::new(as_in_0_1_4(&host.model().doc.to_json())).unwrap();
            let ask = r#"return [[4, 3], [9, 3], [4, 5], [5, 0]].map(([x, y]) => { const i = root.constructionAxes.createInput(); i.setByEdge(edge(body(), x, y, 0))
                try { return xyz(root.constructionAxes.add(i).geometry.direction) } catch (e) { return e.code } })"#;
            [host, Arc::new(Headless::new(old, false))].map(|host| built(&host, &format!("{MAKE}\n{ask}")))
        };
        let no = "NEEDS_FUSION";
        let wanted = [json!([no, no, [1, 0, 0], [1, 0, 0]]), json!([no, no, no, [1, 0, 0]])];
        let two = "collection(s.profiles.toArray().filter((p) => area(p) > 5))";
        assert_eq!(way("[0, 3, 10, 3]", two), wanted);
        assert_eq!(way("[3, 3, 10, 3]", "s.profiles.toArray().sort((a, b) => area(b) - area(a))[0]"), wanted);
    }

    /// Lines in a row make one side. Where they were drawn against each other, its edge goes either way in Fusion, and
    /// how one goes that runs on along a second body joined beside the first has not been measured.
    #[test]
    fn an_edge_that_goes_no_known_way_is_refused() {
        let along = |first: &str, second: &str| {
            let script = format!(
                r#"const s = sketch(); for (const p of [{first}, {second}, [6, 0, 6, 4], [6, 4, 0, 4], [0, 4, 0, 0]]) line(s, point(p[0], p[1], 0), point(p[2], p[3], 0))
                extrude(prof(s), "10 mm")
                return [0, 1].map((z) => {{ const i = root.constructionAxes.createInput(); i.setByEdge(edge(body(), 3, 0, z))
                  try {{ return xyz(root.constructionAxes.add(i).geometry.direction) }} catch (e) {{ return e.code }} }})"#
            );
            made(&script)
        };
        assert_eq!(along("[0, 0, 2, 0]", "[2, 0, 6, 0]"), json!([[1, 0, 0], [1, 0, 0]]));
        assert_eq!(along("[0, 0, 2, 0]", "[6, 0, 2, 0]"), json!(["NEEDS_FUSION", [1, 0, 0]]));
        let joined =
            "box(0, 0, 6, 4, '10 mm'); const s = sketch(); rect(s, 6, 0, 8, 4); extrude(prof(s), '10 mm', JOIN)
            return refused(() => axis('Edge', edge(body(), 4, 0, 0)))";
        assert!(made(joined).as_str().unwrap().starts_with("NEEDS_FUSION"));
    }

    /// Fusion's words for what each is made from, and the parameters it gives them: the names it uses up count.
    #[test]
    fn definitions_read_as_they_do_in_fusion() {
        let said = made(
            r#"
            const wall = tube(20, 0), path = seg(1, 2, 3, 3), kind = (o) => o.objectType.split("::").pop()
            const square = axis("PerpendicularAtPoint", wall, spot(25, 0)).definition, across = plane("DistanceOnPath", path, value(0.25)).definition
            const about = plane("AngleOnCurvedFace", wall, value("30 deg"), XZ).definition, part = dot("DistanceOnPath", path, value(0.75)).definition
            const last = () => Math.max(0, ...root.modelParameters.toArray().map((p) => Number(p.name.slice(1))))
            const uses = (make) => { const before = last(), made = make(), own = root.modelParameters.toArray().filter((p) => p.createdBy.equals(made)).map((p) => p.role)
              const s = sketch(), l = line(s, point(0, 0, 0), point(1, 0, 0)); s.sketchDimensions.addDistanceDimension(l.startSketchPoint, l.endSketchPoint, F.DimensionOrientations.AlignedDimensionOrientation, point(0, 1, 0))
              return [last() - before - 1, ...own] }
            return [
              [kind(square), kind(square.face), xyz(square.point), xyz(root.constructionAxes.item(0).geometry.origin)], [kind(across), across.path.count, across.path.item(0).entity.equals(path), across.distance.value],
              [kind(about), kind(about.curvedFace), about.planarEntity, about.angle.expression], [kind(part), part.path.item(0).entity.equals(path), part.distance.value],
              uses(() => plane("Offset", XY, value(1))), uses(() => plane("Angle", path, value("10 deg"), XY)), uses(() => plane("DistanceOnPath", path, value(0.5))),
              uses(() => plane("TwoPlanes", XY, XZ)), uses(() => dot("DistanceOnPath", path, value(0.5))),
            ]"#,
        );
        let wanted = json!([
            ["ConstructionAxisPerpendicularAtPointDefinition", "BRepFace", [20.5, 0, 0], [25, 0, 0]],
            ["ConstructionPlanePathDefinition", 1, true, 0.25],
            ["ConstructionPlaneAtAngleOnCurvedFaceDefinition", "BRepFace", null, "30 deg"],
            ["ConstructionPointPathDefinition", true, 0.75],
            [2, "AlongDistance"],
            [2, "RotateAngle"],
            [2, "PathDistance"],
            [0],
            [1, "PathDistance"],
        ]);
        assert_eq!(said, wanted);
    }

    /// Fusion's numbers: at a point of a pin what is square to it looks out, and in a bore in, wherever the point.
    #[test]
    fn square_to_a_round_face_is_the_way_it_looks() {
        let said = made(
            r#"
            const round = () => barrel(body(), 0.5), pin = () => { const s = sketch(); circle(s, 2, 2, 0.5); return extrude(prof(s), "20 mm") }
            const bore = (cut) => () => { box(0, 0, 4, 4, "20 mm"); cut() }, up = () => { const s = sketch(); circle(s, 2, 2, 0.5); extrude(prof(s), "20 mm", CUT) }
            const down = () => { const s = sketch(plane("Offset", XY, value(2))); circle(s, 2, 2, 0.5); extrude(prof(s), "-20 mm", CUT) }
            return [pin, bore(up), bore(down)].map((make) => { make(); const wall = round(), out = [[1.5, 2], [2.2, 2.1], [2.6, 2.3]].map(([x, y]) => {
                const at = sketch().sketchPoints.add(point(x, y, 0)), p = plane("TangentAtPoint", wall, at).geometry, a = axis("PerpendicularAtPoint", wall, at)
                return [axis("NormalToFaceAtPoint", wall, at).geometry.direction, a.geometry.direction, p.normal, p.uDirection, a.geometry.origin, a.definition.point].map(xyz) })
              for (const f of root.features.extrudeFeatures.toArray().reverse()) f.isSuppressed = true; return out })"#,
        );
        let (x, y) = (0.89442719, 0.4472136);
        for (i, is) in said.as_array().unwrap().iter().enumerate() {
            let way = if i == 0 { 1.0 } else { -1.0 };
            let of = |n: [f64; 2], p: [f64; 2], foot: [f64; 2]| {
                let n = n.map(|v| v * way);
                json!([
                    [n[0], n[1], 0],
                    [n[0], n[1], 0],
                    [n[0], n[1], 0],
                    [-n[1], n[0], 0],
                    [p[0], p[1], 0],
                    [foot[0], foot[1], 0]
                ])
            };
            let foot = [2.4472136, 2.2236068];
            let wanted =
                [of([-1.0, 0.0], [1.5, 2.0], [1.5, 2.0]), of([x, y], [2.2, 2.1], foot), of([x, y], [2.6, 2.3], foot)];
            near(&format!("{i}"), is, &json!(wanted));
        }
    }

    /// Fusion's numbers: at a mirror the axis of an extruded wall turns over, and all that lies on it is mirrored.
    #[test]
    fn a_mirrored_wall_has_its_axis_the_other_way() {
        let said = made(
            r#"
            box(-5, 0, 5, 4, "10 mm"); const s = sketch(); circle(s, 3, 2, 0.5); const cut = extrude(prof(s), "10 mm", CUT), mirrors = root.features.mirrorFeatures
            mirrors.add(mirrors.createInput(collection([cut]), YZ))
            const wall = body().faces.toArray().find((f) => !isPlane(f) && f.centroid.x < 0)
            return [axis("CircularFace", wall).geometry.direction, ...[["Tangent", XZ], ["Tangent", YZ], ["AngleOnCurvedFace", XZ]].map(([kind, from]) => plane(kind, wall, value("30 deg"), from).geometry.normal)].map(xyz)"#,
        );
        let half = 0.75f64.sqrt();
        near("ways", &said, &json!([[0, 0, -1], [-0.5, -half, 0], [-half, 0.5, 0], [0.5, half, 0]]));
    }

    /// Fusion's numbers: along a circle, and a sketch that goes along with its place.
    #[test]
    fn circles_and_places_that_move() {
        let said = made(
            r#"
            const hoop = circle(on, 1, 1, 2), begins = [0, 0.25].map((t) => lies(plane("DistanceOnPath", hoop, value(t))))
            const place = plane("DistanceOnPath", seg(1, 2, 3, 3), value(0.25)), one = sketch(place), two = sketch(plane("Offset", place, value(0.5)))
            place.definition.distance.expression = "0.75"
            return [begins, [one, two].map((s) => [s.origin, s.xDirection, s.yDirection].map(xyz))]"#,
        );
        let x = [0.4472136, -0.89442719, 0.0];
        let wanted = json!([
            [[[0, 1, 0], [0, 0, 1], [3, 1, 0]], [[-1, 0, 0], [0, 0, 1], [1, 3, 0]]],
            [[[2.5, 2.75, 0], [0, 0, 1], x], [[3.5472136, 1.7736068, 0], [0, 0, 1], x]],
        ]);
        near("said", &said, &wanted);
    }

    /// A joint puts the points together, with the axes of each part along those of the other.
    #[test]
    fn a_joint_goes_on_points() {
        let said = made(
            r#"
            const place = (x) => { const m = C.Matrix3D.create(); m.translation = C.Vector3D.create(x, 0, 0); return m }
            const part = (x) => { const o = root.occurrences.addNewComponent(place(x)), own = o.component, s = own.sketches.add(own.xYConstructionPlane)
              rect(s, 0, 0, 2, 1); own.features.extrudeFeatures.addSimple(prof(s), value("10 mm"), NEW); return o }
            const [one, two] = [part(5), part(9)], own = two.component, middle = own.constructionPoints.createInput()
            middle.setByThreePlanes(own.xYConstructionPlane, own.xZConstructionPlane, own.yZConstructionPlane); const q = own.constructionPoints.add(middle)
            const corner = vertex(one.component.bRepBodies.item(0), 2, 1, 1).createForAssemblyContext(one)
            const input = root.joints.createInput(F.JointGeometry.createByPoint(q.createForAssemblyContext(two)), F.JointGeometry.createByPoint(corner)); input.setAsRigidJointMotion()
            const j = root.joints.add(input), at = () => xyz(two.transform2.translation), out = [at(), j.geometryOrOriginTwo.entityOne.objectType]
            one.component.features.extrudeFeatures.item(0).extentOne.distance.expression = "30 mm"; out.push(at())
            const three = part(20), origin = three.component.originConstructionPoint.createForAssemblyContext(three), before = xyz(origin.geometry)
            const onto = root.joints.createInput(F.JointGeometry.createByPoint(origin), F.JointGeometry.createByPoint(corner)); onto.setAsRigidJointMotion(); root.joints.add(onto)
            return [...out, before, xyz(origin.geometry), origin.nativeObject.equals(three.component.originConstructionPoint)]"#,
        );
        near("joint", &said, &json!([[7, 1, 1], "adsk::fusion::BRepVertex", [7, 1, 3], [20, 0, 0], [7, 1, 3], true]));
    }
}
