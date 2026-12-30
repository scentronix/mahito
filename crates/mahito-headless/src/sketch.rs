//! Sketches: their curves, points, constraints, dimensions and profiles.

use mahito_kernel::{Bounds, Curve, Frame, V2, v2, v3};
use mahito_model::ModelError;
use mahito_model::doc::{PlaneRef, Quantity, What};
use mahito_model::eval::{draw_face, project};
use mahito_model::sketch::{Constraint, Dimension, Entity, Measure, Rule, Shape, Sketch};
use mahito_script::{Failure, Value};

use crate::geometry::Curve3;
use crate::{Args, Got, List, Obj, State, needs_fusion};

/// The class of what holds a polygon together, which comes with the polygon and is not added.
const POLYGON: &str = "fusion.PolygonConstraint";

const CONSTRAINTS: [(&str, Rule, &str, &[&str]); 13] = [
    ("addCoincident", Rule::Coincident, "fusion.CoincidentConstraint", &["point", "entity"]),
    ("addHorizontal", Rule::Horizontal, "fusion.HorizontalConstraint", &["line"]),
    ("addVertical", Rule::Vertical, "fusion.VerticalConstraint", &["line"]),
    ("addHorizontalPoints", Rule::LevelPoints, "fusion.HorizontalPointsConstraint", &["pointOne", "pointTwo"]),
    ("addVerticalPoints", Rule::PlumbPoints, "fusion.VerticalPointsConstraint", &["pointOne", "pointTwo"]),
    ("addParallel", Rule::Parallel, "fusion.ParallelConstraint", &["lineOne", "lineTwo"]),
    ("addPerpendicular", Rule::Perpendicular, "fusion.PerpendicularConstraint", &["lineOne", "lineTwo"]),
    ("addCollinear", Rule::Collinear, "fusion.CollinearConstraint", &["lineOne", "lineTwo"]),
    ("addTangent", Rule::Tangent, "fusion.TangentConstraint", &["curveOne", "curveTwo"]),
    ("addEqual", Rule::Equal, "fusion.EqualConstraint", &["curveOne", "curveTwo"]),
    ("addConcentric", Rule::Concentric, "fusion.ConcentricConstraint", &["entityOne", "entityTwo"]),
    ("addMidPoint", Rule::Midpoint, "fusion.MidPointConstraint", &["point", "midPointCurve"]),
    ("addSymmetry", Rule::Symmetry, "fusion.SymmetryConstraint", &["entityOne", "entityTwo", "symmetryLine"]),
];

impl State {
    pub fn sketch(&self, id: &str) -> Got<&Sketch> {
        self.model
            .doc
            .sketch(id)
            .ok_or_else(|| Failure::new("LOST_REFERENCE", "The sketch is no longer in the design."))
    }

    pub fn sketch_frame(&self, id: &str) -> Frame {
        self.model.output(id).and_then(|o| o.frame).unwrap_or(Frame::WORLD)
    }

    pub(crate) fn curve_class(&self, sketch: &str, curve: &str) -> &'static str {
        match self.model.doc.sketch(sketch).and_then(|s| s.curve(curve)).map(|c| &c.shape) {
            Some(Shape::Circle { .. }) => "fusion.SketchCircle",
            Some(Shape::Arc { .. }) => "fusion.SketchArc",
            _ => "fusion.SketchLine",
        }
    }

    pub(crate) fn constraint_class(&self, sketch: &str, id: &str) -> &'static str {
        let rule =
            self.model.doc.sketch(sketch).and_then(|s| s.constraints.iter().find(|c| c.id == id)).map(|c| c.rule);
        CONSTRAINTS.iter().find(|(_, r, _, _)| Some(*r) == rule).map_or(POLYGON, |c| c.2)
    }

    fn dimension<'a>(&'a self, sketch: &str, name: &str) -> Option<&'a Dimension> {
        self.model.doc.sketch(sketch)?.dimensions.iter().find(|d| d.value.name == name)
    }

    pub(crate) fn dimension_class(&self, sketch: &str, name: &str) -> &'static str {
        match self.dimension(sketch, name).map(|d| d.measure) {
            Some(Measure::Offset) => "fusion.SketchOffsetDimension",
            Some(Measure::Radius) => "fusion.SketchRadialDimension",
            Some(Measure::Diameter) => "fusion.SketchDiameterDimension",
            Some(Measure::Angle) => "fusion.SketchAngularDimension",
            _ => "fusion.SketchLinearDimension",
        }
    }

    pub(crate) fn sketch_items(&mut self, list: &List) -> Got<Vec<Obj>> {
        Ok(match list {
            List::Curves(id, class) => {
                let s = self.sketch(id)?;
                let fits = |c: &&Entity| {
                    matches!(
                        (*class, &c.shape),
                        ("fusion.SketchCurves", _)
                            | ("fusion.SketchLines", Shape::Line { .. })
                            | ("fusion.SketchCircles", Shape::Circle { .. })
                            | ("fusion.SketchArcs", Shape::Arc { .. })
                    )
                };
                s.curves.iter().filter(fits).map(|c| Obj::SketchCurve(id.clone(), c.id.clone())).collect()
            }
            List::Points(id) => {
                self.sketch(id)?.points.iter().map(|p| Obj::SketchPoint(id.clone(), p.id.clone())).collect()
            }
            List::Constraints(id) => {
                self.sketch(id)?.constraints.iter().map(|c| Obj::Constraint(id.clone(), c.id.clone())).collect()
            }
            List::Dimensions(id) => {
                self.sketch(id)?.dimensions.iter().map(|d| Obj::Dimension(id.clone(), d.value.name.clone())).collect()
            }
            List::Profiles(id) => self.found(id).into_iter().map(|f| Obj::Profile(id.clone(), f)).collect(),
            _ => Vec::new(),
        })
    }

    /// Changes a sketch and works out again what follows from it. Curves added to the sketch being
    /// drawn change nothing yet, so those skip the work.
    fn edit<T>(&mut self, id: &str, free: bool, edit: impl FnOnce(&mut Sketch) -> T) -> Got<T> {
        let gone = || ModelError::new("LOST_REFERENCE", "The sketch is no longer in the design.");
        let at = self.model.doc.position(id).ok_or_else(|| crate::failure(gone()))?;
        if free
            && at + 1 == self.model.doc.timeline.len()
            && let Some(sketch) = self.model.doc.sketch_mut(id)
        {
            let out = edit(sketch);
            self.touched();
            return Ok(out);
        }
        self.change(at, |doc| doc.sketch_mut(id).map(edit).ok_or_else(gone))
    }

    /// The id of an object that is part of this sketch.
    fn part(&self, args: &Args, i: usize, sketch: &str, wanted: &str) -> Got<String> {
        match self.obj(args, i, wanted)? {
            Obj::SketchPoint(s, id) | Obj::SketchCurve(s, id) if s == sketch => Ok(id),
            Obj::SketchPoint(..) | Obj::SketchCurve(..) => Err(args.wrong(i, "in the same sketch")),
            _ => Err(args.wrong(i, wanted)),
        }
    }

    /// Where a curve is to start or end: at a point of the sketch, or at a new one.
    fn spot(&self, args: &Args, i: usize, sketch: &str) -> Got<Spot> {
        match self.obj(args, i, "a Point3D or a SketchPoint")? {
            Obj::SketchPoint(s, id) if s == sketch => Ok(Spot { at: self.sketch(sketch)?.at(&id), id: Some(id) }),
            Obj::Point(p) if p.z.abs() < 1e-6 => Ok(Spot { at: v2(p.x, p.y), id: None }),
            Obj::Point(_) => Err(needs_fusion("A sketch curve that leaves its plane")
                .hint("Points are in the sketch's own space, where z is 0: map model points with sketch.modelToSketchSpace(point).")),
            _ => Err(args.wrong(i, "a Point3D or a SketchPoint")),
        }
    }

    pub fn flat_point(&self, args: &Args, i: usize) -> Got<V2> {
        let p = self.point(args, i)?;
        Ok(v2(p.x, p.y))
    }

    /// The plane a sketch or construction plane is asked for on.
    pub fn plane_ref(&mut self, obj: &Obj, component: &str) -> Option<Got<PlaneRef>> {
        let elsewhere = || Some(Err(needs_fusion("Building on something that belongs to another component")));
        match obj {
            Obj::OriginPlane(c, _) | Obj::Plane(c) if !self.belongs(obj, c, component) => elsewhere(),
            Obj::OriginPlane(_, name) => Some(Ok(PlaneRef::Origin((*name).to_owned()))),
            Obj::Plane(id) => Some(Ok(PlaneRef::Feature(id.clone()))),
            Obj::Face(site, _) if self.home(&site.body) != component => elsewhere(),
            Obj::Face(site, i) => {
                Some(self.current_face(site, *i).map(|(site, i)| PlaneRef::Face(self.face_of(&site, i))))
            }
            _ => None,
        }
    }

    fn belongs(&self, obj: &Obj, id: &str, component: &str) -> bool {
        match obj {
            Obj::Plane(_) => self.model.doc.feature(id).is_some_and(|f| f.component == component),
            _ => id == component,
        }
    }

    /// What a plane reference stands for.
    pub fn plane_obj(&mut self, plane: &PlaneRef, component: &str) -> Option<Obj> {
        match plane {
            PlaneRef::Origin(name) => {
                let name = ["XY", "XZ", "YZ"].into_iter().find(|n| n == name)?;
                Some(Obj::OriginPlane(component.to_owned(), name))
            }
            PlaneRef::Feature(id) => Some(Obj::Plane(id.clone())),
            PlaneRef::Face(r) => self.face_obj(r, component),
        }
    }

    pub(crate) fn get_sketch(&mut self, obj: &Obj, prop: &str) -> Got<Option<Value>> {
        match obj {
            Obj::Sketch(id) => self.get_sketch_itself(id, prop),
            Obj::SketchPoint(s, id) => {
                let sketch = self.sketch(s)?;
                let at = sketch.at(id);
                let fixed = sketch.point(id).is_some_and(|p| p.fixed);
                let made = match prop {
                    "geometry" => Obj::Point(v3(at.x, at.y, 0.0)),
                    "worldGeometry" => Obj::Point(self.sketch_frame(s).at(at)),
                    "isFixed" => return Ok(Some(fixed.into())),
                    "connectedEntities" => {
                        let on = sketch.curves.iter().filter(|c| c.shape.points().contains(&id));
                        let on = on.map(|c| Obj::SketchCurve(s.clone(), c.id.clone())).collect();
                        return Ok(Some(self.fixed("core.ObjectCollection", on)));
                    }
                    _ => return self.get_entity(s, id, prop),
                };
                Ok(Some(self.put(made)))
            }
            Obj::SketchCurve(s, id) => {
                let sketch = self.sketch(s)?;
                let lost = || Failure::new("LOST_REFERENCE", "The curve is no longer in its sketch.");
                let entity = sketch.curve(id).ok_or_else(lost)?;
                let curve = sketch.geometry(entity);
                let point = |id: &String| Obj::SketchPoint(s.clone(), id.clone());
                let made = match (prop, &entity.shape) {
                    ("isConstruction", _) => return Ok(Some(entity.construction.into())),
                    ("length", _) => return Ok(Some(curve.len().into())),
                    ("geometry", _) => Obj::Curve(shown(&Frame::WORLD, &curve)),
                    ("worldGeometry", _) => Obj::Curve(shown(&self.sketch_frame(s), &curve)),
                    ("startSketchPoint", Shape::Line { start, .. } | Shape::Arc { start, .. }) => point(start),
                    ("endSketchPoint", Shape::Line { end, .. } | Shape::Arc { end, .. }) => point(end),
                    ("centerSketchPoint", Shape::Circle { centre, .. } | Shape::Arc { centre, .. }) => point(centre),
                    ("radius" | "area", _) => {
                        let Curve::Arc { r, .. } = curve else { return Ok(None) };
                        return Ok(Some(if prop == "area" { std::f64::consts::PI * r * r } else { r }.into()));
                    }
                    ("referencedEntity", _) => {
                        let Some(edge) = entity.projected.clone() else { return Ok(Some(Value::Null)) };
                        let component = self.component_of(s);
                        return Ok(Some(self.edge_obj(&edge, &component).map_or(Value::Null, |e| self.put(e))));
                    }
                    _ => return self.get_entity(s, id, prop),
                };
                Ok(Some(self.put(made)))
            }
            Obj::Constraint(s, id) => {
                let Some(c) = self.sketch(s)?.constraints.iter().find(|c| c.id == *id).cloned() else {
                    return Ok(None);
                };
                if prop == "parentSketch" {
                    return Ok(Some(self.put(Obj::Sketch(s.clone()))));
                }
                if prop == "points" {
                    let points = c.on.iter().map(|id| Obj::SketchPoint(s.clone(), id.clone())).collect();
                    return Ok(Some(self.put_all(points)));
                }
                let names = CONSTRAINTS.iter().find(|(_, r, _, _)| *r == c.rule).map_or(&[][..], |c| c.3);
                let on = names.iter().position(|n| *n == prop).and_then(|i| c.on.get(i));
                Ok(on.map(|id| self.named(s, id)))
            }
            Obj::Dimension(s, name) => self.get_dimension(s, name, prop),
            Obj::Profile(s, found) => {
                let made = match prop {
                    "parentSketch" => Obj::Sketch(s.clone()),
                    "profileLoops" => {
                        let loops = 0..found.profile.loops.len();
                        let loops = loops.map(|l| Obj::ProfileLoop(s.clone(), found.clone(), l)).collect();
                        return Ok(Some(self.fixed("fusion.ProfileLoops", loops)));
                    }
                    "boundingBox" => {
                        let points = found.profile.curves().flat_map(|(c, _)| spread(c)).map(|p| v3(p.x, p.y, 0.0));
                        Obj::Bounds(Bounds::of(points))
                    }
                    _ => return Ok(None),
                };
                Ok(Some(self.put(made)))
            }
            Obj::ProfileLoop(s, found, l) => Ok(match prop {
                "isOuter" => Some((*l == 0).into()),
                "parentProfile" => Some(self.put(Obj::Profile(s.clone(), found.clone()))),
                "profileCurves" => {
                    let curves = 0..found.profile.loops[*l].len();
                    let curves = curves.map(|c| Obj::ProfileCurve(s.clone(), found.clone(), *l, c)).collect();
                    Some(self.fixed("fusion.ProfileCurves", curves))
                }
                _ => None,
            }),
            Obj::ProfileCurve(s, found, l, c) => {
                let (curve, label) = &found.profile.loops[*l][*c];
                let shape = shown(&Frame::WORLD, curve);
                Ok(match prop {
                    "geometry" => Some(self.put(Obj::Curve(shape))),
                    "geometryType" => {
                        let curve = self.put(Obj::Curve(shape));
                        let Value::Object(o) = curve else { return Ok(None) };
                        self.get(o.handle, "curveType")?
                    }
                    "sketchEntity" => {
                        let id = label.rsplit('.').next().unwrap_or_default();
                        Some(self.put(Obj::SketchCurve(s.clone(), id.to_owned())))
                    }
                    _ => None,
                })
            }
            Obj::List(List::Curves(s, _)) => {
                let class = match prop {
                    "sketchLines" => "fusion.SketchLines",
                    "sketchCircles" => "fusion.SketchCircles",
                    "sketchArcs" => "fusion.SketchArcs",
                    _ => return Ok(None),
                };
                Ok(Some(self.put(Obj::List(List::Curves(s.clone(), class)))))
            }
            _ => Ok(None),
        }
    }

    fn named(&mut self, sketch: &str, id: &str) -> Value {
        let point = self.model.doc.sketch(sketch).is_some_and(|s| s.point(id).is_some());
        let (s, id) = (sketch.to_owned(), id.to_owned());
        self.put(if point { Obj::SketchPoint(s, id) } else { Obj::SketchCurve(s, id) })
    }

    fn get_entity(&mut self, s: &str, id: &str, prop: &str) -> Got<Option<Value>> {
        let sketch = self.sketch(s)?;
        Ok(match prop {
            "parentSketch" => Some(self.put(Obj::Sketch(s.to_owned()))),
            "isReference" => {
                let from_edge =
                    |c: &Entity| c.projected.is_some() && (c.id == id || c.shape.points().iter().any(|p| *p == id));
                Some(sketch.curves.iter().any(from_edge).into())
            }
            "geometricConstraints" => {
                let on = sketch.constraints.iter().filter(|c| c.on.iter().any(|x| x == id));
                let on = on.map(|c| Obj::Constraint(s.to_owned(), c.id.clone())).collect();
                Some(self.fixed("fusion.GeometricConstraints", on))
            }
            "sketchDimensions" => {
                let on = sketch.dimensions.iter().filter(|c| c.on.iter().any(|x| x == id));
                let on = on.map(|d| Obj::Dimension(s.to_owned(), d.value.name.clone())).collect();
                Some(self.fixed("fusion.SketchDimensions", on))
            }
            _ => None,
        })
    }

    fn get_dimension(&mut self, s: &str, name: &str, prop: &str) -> Got<Option<Value>> {
        let lost = || Failure::new("LOST_REFERENCE", "The dimension is no longer in its sketch.");
        let d = self.dimension(s, name).ok_or_else(lost)?.clone();
        Ok(match prop {
            "parameter" => Some(self.put(Obj::ModelParameter(name.to_owned()))),
            "value" => self.model.value(name).map(|(v, _)| v.into()),
            "textPosition" => Some(self.put(Obj::Point(v3(d.text[0], d.text[1], 0.0)))),
            "parentSketch" => Some(self.put(Obj::Sketch(s.to_owned()))),
            "isDriving" => Some(true.into()),
            "orientation" => Some(
                match d.measure {
                    Measure::DistanceX => 1.0,
                    Measure::DistanceY => 2.0,
                    _ => 0.0,
                }
                .into(),
            ),
            "entityOne" | "line" | "lineOne" | "entity" => d.on.first().map(|id| self.named(s, id)),
            "entityTwo" | "lineTwo" => d.on.get(1).map(|id| self.named(s, id)),
            _ => None,
        })
    }

    fn get_sketch_itself(&mut self, id: &str, prop: &str) -> Got<Option<Value>> {
        let frame = self.sketch_frame(id);
        let own = id.to_owned();
        let made = match prop {
            "name" => return Ok(self.name_of(&Obj::Sketch(own)).map(Value::from)),
            "origin" => Obj::Point(frame.o),
            "xDirection" => Obj::Vector(frame.x),
            "yDirection" => Obj::Vector(frame.y),
            "transform" => Obj::Matrix(frame.matrix()),
            "originPoint" => Obj::SketchPoint(own, "p0".into()),
            "parentComponent" => Obj::Component(self.component_of(id)),
            "referencePlane" => {
                let (plane, component) = (self.sketch(id)?.plane.clone(), self.component_of(id));
                return Ok(Some(self.plane_obj(&plane, &component).map_or(Value::Null, |p| self.put(p))));
            }
            "profiles" => Obj::List(List::Profiles(own)),
            "sketchCurves" => Obj::List(List::Curves(own, "fusion.SketchCurves")),
            "sketchPoints" => Obj::List(List::Points(own)),
            "geometricConstraints" => Obj::List(List::Constraints(own)),
            "sketchDimensions" => Obj::List(List::Dimensions(own)),
            "timelineObject" => Obj::TimelineItem(own),
            "isFullyConstrained" => {
                let sketch = self.sketch(id)?;
                return Ok(Some((sketch.freedom(&self.dimension_values(sketch)) == Ok(0)).into()));
            }
            "isLightBulbOn" | "isVisible" => return Ok(Some(true.into())),
            "isComputeDeferred" => return Ok(Some(false.into())),
            "healthState" => return Ok(Some(0.0.into())),
            "errorOrWarningMessage" => return Ok(Some("".into())),
            "boundingBox" => {
                let sketch = self.sketch(id)?;
                let points = sketch.curves.iter().flat_map(|c| spread(&sketch.geometry(c)));
                Obj::Bounds(Bounds::of(points.map(|p| v3(p.x, p.y, 0.0)).collect::<Vec<_>>().into_iter()))
            }
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    fn dimension_values(&self, sketch: &Sketch) -> Vec<f64> {
        sketch.dimensions.iter().map(|d| self.model.value(&d.value.name).map_or(0.0, |(v, _)| v)).collect()
    }

    pub(crate) fn set_sketch(&mut self, obj: &Obj, prop: &str, args: &Args) -> Got<bool> {
        match (obj, prop) {
            (Obj::Sketch(id), "name") => return self.rename_feature(&id.clone(), args),
            // Sketches are only worked out when something needs them, so there is nothing to defer.
            (Obj::Sketch(_), "isComputeDeferred") => {}
            (Obj::SketchCurve(s, id), "isConstruction") => {
                let on = args.flag(0, false);
                self.edit(s, false, |s| {
                    if let Some(c) = s.curves.iter_mut().find(|c| c.id == *id) {
                        c.construction = on;
                    }
                })?;
            }
            (Obj::SketchCurve(s, id), "radius") => {
                let to = args.num(0)?;
                if to <= 0.0 {
                    return Err(args.wrong(0, "above zero"));
                }
                self.edit(s, false, |s| {
                    if let Some(Shape::Circle { radius, .. }) =
                        s.curves.iter_mut().find(|c| c.id == *id).map(|c| &mut c.shape)
                    {
                        *radius = to;
                    }
                })?;
            }
            (Obj::SketchPoint(s, id), "isFixed") => {
                let on = args.flag(0, false);
                self.edit(s, false, |s| {
                    if let Some(p) = s.points.iter_mut().find(|p| p.id == *id) {
                        p.fixed = on;
                    }
                })?;
            }
            (Obj::Dimension(s, name), "textPosition") => {
                let p = self.flat_point(args, 0)?;
                self.edit(s, false, |s| {
                    if let Some(d) = s.dimensions.iter_mut().find(|d| d.value.name == *name) {
                        d.text = [p.x, p.y];
                    }
                })?;
            }
            (Obj::Dimension(_, name), "value") => {
                let (value, kind) = (args.num(0)?, self.model.value(name).map(|(_, k)| k));
                let text = kind.map(|k| self.model.doc.units.show(value, k)).unwrap_or_default();
                self.set_expression(&name.clone(), text)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(crate) fn call_sketch(&mut self, obj: &Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        match (obj, name) {
            (Obj::List(List::Sketches(component)), "add" | "addWithoutEdges") => {
                let on = self.obj(args, 0, "a flat face or a construction plane")?;
                let plane = self
                    .plane_ref(&on, component)
                    .ok_or_else(|| args.wrong(0, "a flat face or a construction plane"))??;
                let mut sketch = Sketch::new(plane.clone());
                if let (PlaneRef::Face(r), "add") = (&plane, name)
                    && let Some(Obj::Face(site, i)) = self.face_obj(r, component)
                {
                    if !site.brep.surface(i).is_plane() {
                        return Err(Failure::new("MODEL_ERROR", "A sketch needs a flat face."));
                    }
                    let at = site.brep.faces[i].inside;
                    let frame = mahito_model::eval::sketch_frame(at, site.brep.normal(i, at));
                    draw_face(&mut sketch, &frame, &site.brep, i);
                }
                let id = self.add_feature(component, What::Sketch(sketch))?;
                Ok(Some(self.put(Obj::Sketch(id))))
            }
            (Obj::Sketch(id), "modelToSketchSpace" | "sketchToModelSpace") => {
                let (frame, p) = (self.sketch_frame(id), self.point(args, 0)?);
                let p = if name == "modelToSketchSpace" { frame.local(p) } else { frame.point(p) };
                Ok(Some(self.put(Obj::Point(p))))
            }
            (Obj::Sketch(id), "deleteMe") => self.delete_feature(id),
            (Obj::Sketch(id), "project") => self.project(id, args).map(Some),
            (Obj::SketchPoint(s, id), "move") => {
                let by = self.vector(args, 0)?;
                self.edit(s, false, |s| {
                    if let Some(p) = s.points.iter_mut().find(|p| p.id == *id && !p.fixed) {
                        p.at = [p.at[0] + by.x, p.at[1] + by.y];
                    }
                })?;
                Ok(Some(true.into()))
            }
            (Obj::SketchPoint(s, id), "merge") => {
                let gone = self.part(args, 0, s, "a SketchPoint of the same sketch")?;
                if self.sketch(s)?.point(&gone).is_none_or(|p| p.id == *id || p.id == "p0") {
                    return Err(args.wrong(0, "another point than this one and the origin"));
                }
                self.edit(s, false, |s| s.merge(id, &gone))?;
                Ok(Some(true.into()))
            }
            (
                Obj::SketchPoint(s, id) | Obj::SketchCurve(s, id) | Obj::Constraint(s, id) | Obj::Dimension(s, id),
                "deleteMe",
            ) => {
                self.edit(s, false, |s| s.remove(id))?;
                Ok(Some(true.into()))
            }
            (Obj::Profile(_, found), "areaProperties") => {
                let perimeter = found.profile.curves().map(|(c, _)| c.len()).sum();
                let (area, c) = (found.profile.area(), found.centroid());
                // In the sketch's own space, as Fusion has it.
                Ok(Some(self.put(Obj::Region { area, perimeter, centre: v3(c.x, c.y, 0.0) })))
            }
            (Obj::List(List::Curves(s, class)), _) => self.draw(s, class, name, args),
            (Obj::List(List::Points(s)), "add") => {
                let at = self.spot(args, 0, s)?.at;
                let id = self.edit(s, true, |s| s.add_point(at))?;
                Ok(Some(self.put(Obj::SketchPoint(s.clone(), id))))
            }
            (Obj::List(List::Constraints(s)), _) => self.constrain(s, name, args),
            (Obj::List(List::Dimensions(s)), _) => self.measure(s, name, args),
            _ => Ok(None),
        }
    }

    fn draw(&mut self, s: &str, class: &str, name: &str, args: &Args) -> Got<Option<Value>> {
        let positive = |r: f64, i: usize| if r > 0.0 { Ok(r) } else { Err(args.wrong(i, "above zero")) };
        let made = match (class, name) {
            ("fusion.SketchLines", "addByTwoPoints") => {
                let (a, b) = (self.spot(args, 0, s)?, self.spot(args, 1, s)?);
                if a.at.dist(b.at) < 1e-6 {
                    return Err(Failure::new("MODEL_ERROR", "The line has no length."));
                }
                self.edit(s, true, |s| {
                    let (start, end) = (a.place(s), b.place(s));
                    s.add_curve(Shape::Line { start, end })
                })?
            }
            ("fusion.SketchLines", "addTwoPointRectangle" | "addCenterPointRectangle") => {
                let (a, b) = (self.spot(args, 0, s)?, self.spot(args, 1, s)?);
                let (p, q) = (a.at, b.at);
                if (p.x - q.x).abs() < 1e-6 || (p.y - q.y).abs() < 1e-6 {
                    return Err(Failure::new("MODEL_ERROR", "The rectangle has no area."));
                }
                let corners = if name == "addTwoPointRectangle" {
                    [a, Spot::new(q.x, p.y), b, Spot::new(p.x, q.y)]
                } else {
                    let far = p * 2.0 - q;
                    [b, Spot::new(far.x, q.y), Spot::new(far.x, far.y), Spot::new(q.x, far.y)]
                };
                let ids = self.edit(s, true, |s| ring(s, corners.into()))?;
                return Ok(Some(self.lines(s, ids)));
            }
            ("fusion.SketchLines", "addScribedPolygon") => {
                let (centre, n, r) = (self.spot(args, 0, s)?, args.index(1)?, positive(args.num(3)?, 3)?);
                if !(3..=1000).contains(&n) {
                    return Err(args.wrong(1, "3 or more"));
                }
                let half = std::f64::consts::PI / n as f64;
                // Inside the circle its corners are on it; round it, the middles of its sides are.
                let (from, reach) =
                    if args.flag(4, true) { (args.num(2)?, r) } else { (args.num(2)? + half, r / half.cos()) };
                let corner = |i: usize| {
                    let a = from + 2.0 * half * i as f64;
                    Spot::new(centre.at.x + reach * a.cos(), centre.at.y + reach * a.sin())
                };
                let ids = self.edit(s, true, |s| ring(s, (0..n).map(corner).collect()))?;
                // Which keeps it regular.
                self.edit(s, false, |s| {
                    let start = |id: &String| s.curve(id).map(|c| c.shape.points()[0].clone());
                    let on = ids.iter().filter_map(start).collect();
                    let id = s.fresh("k");
                    s.constraints.push(Constraint { id, rule: Rule::Polygon, on });
                })?;
                return Ok(Some(self.lines(s, ids)));
            }
            ("fusion.SketchCircles", "addByCenterRadius") => {
                let (c, radius) = (self.spot(args, 0, s)?, positive(args.num(1)?, 1)?);
                self.edit(s, true, |s| {
                    let centre = c.place(s);
                    s.add_curve(Shape::Circle { centre, radius })
                })?
            }
            ("fusion.SketchCircles", "addByTwoPoints" | "addByThreePoints") => {
                let (a, b) = (self.spot(args, 0, s)?.at, self.spot(args, 1, s)?.at);
                let (c, radius) = if name == "addByTwoPoints" {
                    ((a + b) * 0.5, a.dist(b) * 0.5)
                } else {
                    round(a, b, self.spot(args, 2, s)?.at)?
                };
                self.edit(s, true, |s| {
                    let centre = s.add_point(c);
                    s.add_curve(Shape::Circle { centre, radius })
                })?
            }
            ("fusion.SketchArcs", "addByCenterStartSweep") => {
                let (c, a, sweep) = (self.spot(args, 0, s)?, self.spot(args, 1, s)?, args.num(2)?);
                if sweep.abs() < 1e-9 || sweep.abs() >= std::f64::consts::TAU - 1e-9 {
                    return Err(args.wrong(2, "an angle above zero and under a full turn, in radians"));
                }
                let d = a.at - c.at;
                let (sin, cos) = sweep.sin_cos();
                let b = Spot::from(c.at + v2(d.x * cos - d.y * sin, d.x * sin + d.y * cos));
                self.arc(s, c, a, b, sweep > 0.0)?
            }
            ("fusion.SketchArcs", "addByCenterStartEnd") => {
                let (c, a, b) = (self.spot(args, 0, s)?, self.spot(args, 1, s)?, self.spot(args, 2, s)?);
                // The end point gives the direction; the start point the radius.
                let end = if b.id.is_some() { b } else { Spot::from(c.at + (b.at - c.at).unit() * a.at.dist(c.at)) };
                let left = args.get(3).map_or(Ok(true), |_| self.vector(args, 3).map(|n| n.z >= 0.0))?;
                self.arc(s, c, a, end, left)?
            }
            ("fusion.SketchArcs", "addByThreePoints") => {
                let (a, m, b) = (self.spot(args, 0, s)?, self.spot(args, 1, s)?.at, self.spot(args, 2, s)?);
                let (c, _) = round(a.at, m, b.at)?;
                let left = (m - a.at).cross(b.at - m) > 0.0;
                self.arc(s, Spot::from(c), a, b, left)?
            }
            ("fusion.SketchArcs", "addFillet") => {
                let (one, two) = (self.part(args, 0, s, "a SketchLine")?, self.part(args, 2, s, "a SketchLine")?);
                let r = positive(args.num(4)?, 4)?;
                let near = |i: usize, state: &State| match state.obj(args, i, "a Point3D")? {
                    Obj::SketchPoint(s, id) => Ok(state.sketch(&s)?.at(&id)),
                    _ => state.flat_point(args, i),
                };
                let (p, q) = (near(1, self)?, near(3, self)?);
                self.round_corner(s, (one, p), (two, q), r)?
            }
            _ => return Ok(None),
        };
        Ok(Some(self.put(Obj::SketchCurve(s.to_owned(), made))))
    }

    fn arc(&mut self, s: &str, c: Spot, a: Spot, b: Spot, left: bool) -> Got<String> {
        if a.at.dist(b.at) < 1e-6 || a.at.dist(c.at) < 1e-6 {
            return Err(Failure::new("MODEL_ERROR", "The arc has no length."));
        }
        self.edit(s, true, |s| {
            let (centre, mut start, mut end) = (c.place(s), a.place(s), b.place(s));
            // Arcs run counter-clockwise, as Fusion keeps them.
            if !left {
                std::mem::swap(&mut start, &mut end);
            }
            s.add_curve(Shape::Arc { centre, start, end })
        })
    }

    fn lines(&mut self, s: &str, ids: Vec<String>) -> Value {
        let lines = ids.into_iter().map(|id| Obj::SketchCurve(s.to_owned(), id)).collect();
        self.fixed("fusion.SketchLineList", lines)
    }

    /// Rounds the corner of two lines: trims both to an arc that touches them.
    fn round_corner(&mut self, s: &str, one: (String, V2), two: (String, V2), r: f64) -> Got<String> {
        let sketch = self.sketch(s)?.clone();
        let ends = |id: &str| match sketch.curve(id).map(|c| c.shape.clone()) {
            Some(Shape::Line { start, end }) => Ok((start, end)),
            _ => Err(needs_fusion("Rounding a corner that is not between two lines")),
        };
        let ((a0, a1), (b0, b1)) = (ends(&one.0)?, ends(&two.0)?);
        let flat = || Failure::new("MODEL_ERROR", "The lines do not meet in a corner.");
        let (p, d) = (sketch.at(&a0), (sketch.at(&a1) - sketch.at(&a0)).unit());
        let (q, e) = (sketch.at(&b0), (sketch.at(&b1) - sketch.at(&b0)).unit());
        let sine = d.cross(e);
        if sine.abs() < 1e-9 {
            return Err(flat());
        }
        let corner = p + d * ((q - p).cross(e) / sine);
        // Each line keeps its far end; the near one moves to where the arc touches.
        let far = |(m, n): (&String, &String)| {
            if sketch.at(m).dist(corner) > sketch.at(n).dist(corner) {
                (m.clone(), n.clone())
            } else {
                (n.clone(), m.clone())
            }
        };
        let ((keep_a, move_a), (keep_b, move_b)) = (far((&a0, &a1)), far((&b0, &b1)));
        let (u, v) = ((sketch.at(&keep_a) - corner).unit(), (sketch.at(&keep_b) - corner).unit());
        let half = u.cross(v).abs().atan2(u.dot(v)) * 0.5;
        let back = r / half.tan();
        if back >= sketch.at(&keep_a).dist(corner) || back >= sketch.at(&keep_b).dist(corner) {
            return Err(Failure::new("MODEL_ERROR", "The radius is too large for the corner."));
        }
        let (ta, tb) = (corner + u * back, corner + v * back);
        let centre = corner + (u + v).unit() * (r / half.sin());
        let shared = move_a == move_b;
        self.edit(s, false, |s| {
            let put = |s: &mut Sketch, id: &str, at: V2| {
                if let Some(p) = s.points.iter_mut().find(|p| p.id == id) {
                    p.at = [at.x, at.y];
                }
            };
            put(s, &move_a, ta);
            let end = if shared {
                // The corner's point was both lines': the second gets one of its own.
                let own = s.add_point(tb);
                if let Some(Shape::Line { start, end }) =
                    s.curves.iter_mut().find(|c| c.id == two.0).map(|c| &mut c.shape)
                {
                    *(if *start == move_b { start } else { end }) = own.clone();
                }
                own
            } else {
                put(s, &move_b, tb);
                move_b.clone()
            };
            let centre_id = s.add_point(centre);
            let left = (ta - centre).cross(tb - centre) > 0.0;
            let (start, end) = if left { (move_a.clone(), end) } else { (end, move_a.clone()) };
            let arc = s.add_curve(Shape::Arc { centre: centre_id, start, end });
            for line in [&one.0, &two.0] {
                let id = s.fresh("k");
                s.constraints.push(Constraint { id, rule: Rule::Tangent, on: vec![line.clone(), arc.clone()] });
            }
            arc
        })
    }

    /// The corners of the polygon these lines make, in order and counter-clockwise.
    fn corners(&mut self, s: &str, args: &Args) -> Got<Vec<String>> {
        let mut sides = Vec::new();
        for obj in self.objs(args, 0, "the lines of a polygon")? {
            match obj {
                Obj::SketchCurve(own, id) if own == s => match self.sketch(s)?.curve(&id).map(|c| &c.shape) {
                    Some(Shape::Line { start, end }) => sides.push((start.clone(), end.clone())),
                    _ => return Err(args.wrong(0, "the lines of a polygon")),
                },
                _ => return Err(args.wrong(0, "lines of the same sketch")),
            }
        }
        let count = sides.len();
        let mut out: Vec<String> = sides.first().map(|(a, _)| a.clone()).into_iter().collect();
        while let Some(last) = out.last()
            && let Some(i) = sides.iter().position(|(a, b)| a == last || b == last)
        {
            let (a, b) = sides.swap_remove(i);
            out.push(if a == *last { b } else { a });
        }
        if count < 3 || out.len() != count + 1 || out.first() != out.last() {
            return Err(args.wrong(0, "lines that close into a polygon"));
        }
        out.pop();
        let sketch = self.sketch(s)?;
        let at: Vec<V2> = out.iter().map(|id| sketch.at(id)).collect();
        if (0..count).map(|i| at[i].cross(at[(i + 1) % count])).sum::<f64>() < 0.0 {
            out.reverse();
        }
        Ok(out)
    }

    fn constrain(&mut self, s: &str, name: &str, args: &Args) -> Got<Option<Value>> {
        let (rule, on) = if name == "addPolygon" {
            (&Rule::Polygon, self.corners(s, args)?)
        } else {
            let Some((_, rule, _, takes)) = CONSTRAINTS.iter().find(|c| c.0 == name) else { return Ok(None) };
            let on = (0..takes.len()).map(|i| self.part(args, i, s, "a point or curve of the sketch"));
            (rule, on.collect::<Got<Vec<_>>>()?)
        };
        let sketch = self.sketch(s)?;
        let mut with = sketch.clone();
        with.constraints.push(Constraint { id: String::new(), rule: *rule, on: on.clone() });
        with.adds_to(sketch, &self.dimension_values(sketch)).map_err(|e| Failure::new("MODEL_ERROR", e))?;
        let rule = *rule;
        let id = self.edit(s, false, |s| {
            let id = s.fresh("k");
            s.constraints.push(Constraint { id: id.clone(), rule, on });
            id
        })?;
        Ok(Some(self.put(Obj::Constraint(s.to_owned(), id))))
    }

    fn measure(&mut self, s: &str, name: &str, args: &Args) -> Got<Option<Value>> {
        let one = |state: &State, i| state.part(args, i, s, "a point or curve of the sketch");
        let (measure, on, text) = match name {
            "addDistanceDimension" => {
                let measure = match args.index(2)? {
                    1 => Measure::DistanceX,
                    2 => Measure::DistanceY,
                    _ => Measure::Distance,
                };
                (measure, vec![one(self, 0)?, one(self, 1)?], 3)
            }
            "addOffsetDimension" => (Measure::Offset, vec![one(self, 0)?, one(self, 1)?], 2),
            "addRadialDimension" => (Measure::Radius, vec![one(self, 0)?], 1),
            "addDiameterDimension" => (Measure::Diameter, vec![one(self, 0)?], 1),
            "addAngularDimension" => (Measure::Angle, vec![one(self, 0)?, one(self, 1)?], 2),
            _ => return Ok(None),
        };
        if !args.flag(text + 1, true) {
            return Err(needs_fusion("A dimension that only measures"));
        }
        let at = self.flat_point(args, text)?;
        let sketch = self.sketch(s)?;
        let now = match measure {
            Measure::Angle => sketch.angle_at(&on, at),
            _ => sketch.read(measure, &on),
        }
        .map_err(|e| Failure::new("MODEL_ERROR", e))?;
        // It starts out as what it measures.
        let mut with = sketch.clone();
        let expression = self.model.doc.units.show(now, measure.kind());
        let new = Dimension {
            value: Quantity { name: String::new(), expression },
            measure,
            on,
            text: [at.x, at.y],
            way: None,
        };
        with.dimensions.push(new.clone());
        let mut values = self.dimension_values(sketch);
        values.push(now);
        with.adds_to(sketch, &values).map_err(|e| Failure::new("MODEL_ERROR", e))?;
        let position = self.model.doc.position(s).unwrap_or_default();
        let own = s.to_owned();
        let name = self.change(position, |doc| {
            let mut what = What::Sketch(Sketch { dimensions: vec![new], ..Sketch::new(PlaneRef::Origin("XY".into())) });
            doc.name_quantities(&mut what);
            let (Some(sketch), What::Sketch(Sketch { dimensions, .. })) = (doc.sketch_mut(&own), what) else {
                return Err(ModelError::new("INTERNAL", "The dimension was lost."));
            };
            let name = dimensions[0].value.name.clone();
            sketch.dimensions.extend(dimensions);
            Ok(name)
        })?;
        Ok(Some(self.put(Obj::Dimension(s.to_owned(), name))))
    }

    /// Brings edges of the model into the sketch.
    fn project(&mut self, s: &str, args: &Args) -> Got<Value> {
        let component = self.component_of(s);
        let frame = self.sketch_frame(s);
        let mut edges = Vec::new();
        for obj in self.objs(args, 0, "an edge or a face")? {
            match obj {
                Obj::Edge(site, e) => edges.push(self.current_edge(&site, e)?),
                Obj::Face(site, f) => {
                    let (site, f) = self.current_face(&site, f)?;
                    let own = site.brep.faces[f].loops.iter().flatten().map(|(e, _)| (site.clone(), *e as usize));
                    edges.extend(own);
                }
                _ => return Err(needs_fusion("Projecting anything but edges and faces")),
            }
        }
        let mut drawn = Vec::new();
        for (site, e) in edges {
            if self.home(&site.body) != component || !site.path.is_empty() {
                return Err(needs_fusion("Projecting an edge of another component"));
            }
            let curve = project(&frame, &site.brep.edges[e])
                .ok_or_else(|| needs_fusion("Projecting an edge that does not land as a line or a circle"))?;
            drawn.push((curve, self.edge_of(&site, e)));
        }
        let ids = self.edit(s, false, |s| {
            drawn
                .into_iter()
                .map(|(curve, edge)| {
                    let mut at = |p: V2| match s.points.iter().find(|q| s.at(&q.id).dist(p) < 1e-7 && q.id != "p0") {
                        Some(q) => q.id.clone(),
                        None => s.add_point(p),
                    };
                    let shape = match curve {
                        Curve::Line { a, b } => Shape::Line { start: at(a), end: at(b) },
                        Curve::Arc { c, r, .. } if curve.is_circle() => Shape::Circle { centre: at(c), radius: r },
                        Curve::Arc { c, .. } => {
                            Shape::Arc { start: at(curve.at(0.0)), end: at(curve.at(1.0)), centre: at(c) }
                        }
                    };
                    let id = s.add_curve(shape);
                    if let Some(c) = s.curves.last_mut() {
                        c.projected = Some(edge);
                    }
                    id
                })
                .collect::<Vec<_>>()
        })?;
        let made = ids.into_iter().map(|id| Obj::SketchCurve(s.to_owned(), id)).collect();
        Ok(self.fixed("core.ObjectCollection", made))
    }

    pub fn component_of(&self, feature: &str) -> String {
        self.model.doc.feature(feature).map_or_else(|| mahito_model::doc::ROOT.to_owned(), |f| f.component.clone())
    }
}

/// A point given for a curve: one the sketch has, or a new one.
struct Spot {
    at: V2,
    id: Option<String>,
}

impl Spot {
    fn new(x: f64, y: f64) -> Spot {
        Spot { at: v2(x, y), id: None }
    }

    fn place(self, sketch: &mut Sketch) -> String {
        self.id.unwrap_or_else(|| sketch.add_point(self.at))
    }
}

impl From<V2> for Spot {
    fn from(at: V2) -> Spot {
        Spot { at, id: None }
    }
}

/// Lines from corner to corner and back to the first.
fn ring(s: &mut Sketch, corners: Vec<Spot>) -> Vec<String> {
    let points: Vec<String> = corners.into_iter().map(|c| c.place(s)).collect();
    let n = points.len();
    (0..n).map(|i| s.add_curve(Shape::Line { start: points[i].clone(), end: points[(i + 1) % n].clone() })).collect()
}

/// The centre and radius of the circle through three points.
fn round(a: V2, b: V2, c: V2) -> Got<(V2, f64)> {
    let (u, v) = (b - a, c - a);
    let d = 2.0 * u.cross(v);
    if d.abs() < 1e-12 {
        return Err(Failure::new("MODEL_ERROR", "The three points are in line, so no circle goes through them."));
    }
    let o = v2(v.y * u.dot(u) - u.y * v.dot(v), u.x * v.dot(v) - v.x * u.dot(u)) * (1.0 / d);
    Ok((a + o, o.len()))
}

/// A sketch curve as the API shows it: an arc's angles are counted from where it starts.
fn shown(plane: &Frame, curve: &Curve) -> Curve3 {
    match Curve3::drawn(plane, curve) {
        Curve3::Arc { frame, r, start, sweep } => {
            let x = frame.dir(v3(start.cos(), start.sin(), 0.0));
            Curve3::Arc { frame: Frame::new(frame.o, frame.z, x), r, start: 0.0, sweep }
        }
        other => other,
    }
}

/// Points of a curve whose bounds are its bounds, nearly enough for an arc.
fn spread(curve: &Curve) -> Vec<V2> {
    match curve {
        Curve::Line { a, b } => vec![*a, *b],
        Curve::Arc { c, r, start, sweep } => {
            let quarter = std::f64::consts::FRAC_PI_2;
            let first = (start / quarter).ceil() as i64;
            let last = ((start + sweep) / quarter).floor() as i64;
            let ends = [curve.at(0.0), curve.at(1.0)];
            let tops = (first..=last).map(|i| *c + v2((i as f64 * quarter).cos(), (i as f64 * quarter).sin()) * *r);
            ends.into_iter().chain(tops).collect()
        }
    }
}
