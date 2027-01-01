//! Points, vectors, matrices, curves, surfaces and collections: the values the API trades in.

use std::sync::Arc;

use mahito_kernel::curves::Drawn;
use mahito_kernel::{Bounds, Curve, Frame, Nurbs, NurbsCurve, Surface, V2, V3, v2, v3};
use mahito_script::{Class, Failure, Value};

use crate::{Args, Got, List, Obj, State, ValueIn};

/// A curve in space.
#[derive(Clone, Debug)]
pub(crate) enum Curve3 {
    Line {
        a: V3,
        b: V3,
    },
    Infinite {
        o: V3,
        d: V3,
    },
    Circle {
        frame: Frame,
        r: f64,
    },
    Arc {
        frame: Frame,
        r: f64,
        start: f64,
        sweep: f64,
    },
    Ellipse {
        frame: Frame,
        major: f64,
        minor: f64,
    },
    EllipseArc {
        frame: Frame,
        major: f64,
        minor: f64,
        start: f64,
        sweep: f64,
    },
    /// A closed one ends where it begins, and a periodic one runs on there.
    Spline {
        curve: Arc<NurbsCurve>,
        closed: bool,
        periodic: bool,
    },
}

impl Curve3 {
    pub fn class(&self) -> &'static str {
        match self {
            Curve3::Line { .. } => "core.Line3D",
            Curve3::Infinite { .. } => "core.InfiniteLine3D",
            Curve3::Circle { .. } => "core.Circle3D",
            Curve3::Arc { .. } => "core.Arc3D",
            Curve3::Ellipse { .. } => "core.Ellipse3D",
            Curve3::EllipseArc { .. } => "core.EllipticalArc3D",
            Curve3::Spline { .. } => "core.NurbsCurve3D",
        }
    }

    fn kind(&self) -> f64 {
        match self {
            Curve3::Line { .. } => 0.0,
            Curve3::Arc { .. } => 1.0,
            Curve3::Circle { .. } => 2.0,
            Curve3::Ellipse { .. } => 3.0,
            Curve3::EllipseArc { .. } => 4.0,
            Curve3::Infinite { .. } => 5.0,
            Curve3::Spline { .. } => 6.0,
        }
    }

    /// A sketch's curve, in the plane given.
    pub fn drawn(plane: &Frame, curve: &Drawn) -> Curve3 {
        let curve = match curve {
            Drawn::Plain(curve) => curve,
            Drawn::Oval(o) => {
                let whole = o.sweep > std::f64::consts::TAU - 1e-12;
                // Fusion has an ellipse go round the other way than an arc of one.
                let left = (o.minor > 0.0) != whole;
                let z = if left { plane.z } else { -plane.z };
                let frame = Frame::new(plane.at(o.c), z, plane.at(o.c + o.major) - plane.at(o.c));
                let (major, minor) = (o.major.len(), o.minor.abs());
                return if whole {
                    Curve3::Ellipse { frame, major, minor }
                } else {
                    Curve3::EllipseArc { frame, major, minor, start: o.start, sweep: o.sweep }
                };
            }
            Drawn::Spline(s) => {
                let points: Vec<V3> = s.points.iter().map(|p| plane.point(*p)).collect();
                let closed = points[0].dist(points[points.len() - 1]) < 1e-9;
                let curve = NurbsCurve { points, ..s.clone() };
                return Curve3::Spline { curve: Arc::new(curve), closed, periodic: false };
            }
        };
        match *curve {
            Curve::Line { a, b } => Curve3::Line { a: plane.at(a), b: plane.at(b) },
            Curve::Arc { c, r, start, sweep } => {
                let frame = Frame { o: plane.at(c), ..*plane };
                if curve.is_circle() { Curve3::Circle { frame, r } } else { Curve3::Arc { frame, r, start, sweep } }
            }
        }
    }
}

/// The knots of a B-spline as Fusion tells them: of a periodic one without those that only repeat.
fn knots(curve: &NurbsCurve, periodic: bool) -> &[f64] {
    let all = &curve.knots;
    if periodic { &all[1..all.len() - curve.degree] } else { all }
}

fn list(values: &[f64]) -> Value {
    Value::List(values.iter().map(|v| Value::Num(*v)).collect())
}

const IDENTITY: [f64; 16] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// `a` after `b`.
fn product(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    std::array::from_fn(|i| (0..4).map(|k| a[i / 4 * 4 + k] * b[k * 4 + i % 4]).sum())
}

fn moved(m: &[f64; 16], p: V3, w: f64) -> V3 {
    let row = |i: usize| m[i] * p.x + m[i + 1] * p.y + m[i + 2] * p.z + m[i + 3] * w;
    v3(row(0), row(4), row(8))
}

fn determinant(m: &[f64; 16]) -> f64 {
    let f = Frame::from_matrix(m);
    f.x.cross(f.y).dot(f.z)
}

fn inverse(m: &[f64; 16]) -> Option<[f64; 16]> {
    let (f, d) = (Frame::from_matrix(m), determinant(m));
    if d.abs() < 1e-15 {
        return None;
    }
    let rows = [f.y.cross(f.z) * (1.0 / d), f.z.cross(f.x) * (1.0 / d), f.x.cross(f.y) * (1.0 / d)];
    let mut out = IDENTITY;
    for (i, r) in rows.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&[r.x, r.y, r.z, -r.dot(f.o)]);
    }
    Some(out)
}

impl State {
    /// The point in an argument: a `Point3D`, or anything that stands for one.
    pub fn point(&self, args: &Args, i: usize) -> Got<V3> {
        match self.obj(args, i, "a Point3D")? {
            Obj::Point(p) | Obj::Vector(p) => Ok(p),
            Obj::Vertex(site, v) => self.current_vertex(&site, v).map(|(site, v)| site.brep.vertices[v]),
            _ => Err(args.wrong(i, "a Point3D")),
        }
    }

    pub fn point2(&self, args: &Args, i: usize) -> Got<V2> {
        match self.obj(args, i, "a Point2D")? {
            Obj::Point2(p) => Ok(p),
            _ => Err(args.wrong(i, "a Point2D")),
        }
    }

    pub fn vector(&self, args: &Args, i: usize) -> Got<V3> {
        match self.obj(args, i, "a Vector3D")? {
            Obj::Vector(p) | Obj::Point(p) => Ok(p),
            _ => Err(args.wrong(i, "a Vector3D")),
        }
    }

    pub fn matrix(&self, args: &Args, i: usize) -> Got<[f64; 16]> {
        match self.obj(args, i, "a Matrix3D")? {
            Obj::Matrix(m) => Ok(m),
            _ => Err(args.wrong(i, "a Matrix3D")),
        }
    }

    pub(crate) fn new_geometry(&mut self, class: &Class, name: &str, args: &Args) -> Got<Option<Value>> {
        let num = |i| if args.get(i).is_none() { Ok(0.0) } else { args.num(i) };
        let obj = match (class.name.as_str(), name) {
            ("Point3D", "create") => Obj::Point(v3(num(0)?, num(1)?, num(2)?)),
            ("Vector3D", "create") => Obj::Vector(v3(num(0)?, num(1)?, num(2)?)),
            ("Point2D", "create") => Obj::Point2(v2(num(0)?, num(1)?)),
            ("Matrix3D", "create") => Obj::Matrix(IDENTITY),
            ("BoundingBox3D", "create") => Obj::Bounds(Bounds { min: self.point(args, 0)?, max: self.point(args, 1)? }),
            ("ValueInput", "createByReal") => Obj::Value(ValueIn::Real(args.num(0)?)),
            ("ValueInput", "createByString") => Obj::Value(ValueIn::Text(args.text(0)?.to_owned())),
            ("ObjectCollection", "create") => Obj::Group(Vec::new()),
            ("ObjectCollection", "createWithArray") => {
                let Some(Value::List(items)) = args.get(0) else { return Err(args.wrong(0, "an array of objects")) };
                let objects = items.iter().map(|v| match v {
                    Value::Object(o) => Ok(*o),
                    _ => Err(args.wrong(0, "an array of objects")),
                });
                Obj::Group(objects.collect::<Got<_>>()?)
            }
            ("Plane", "create") => {
                let (o, n) = (self.point(args, 0)?, self.vector(args, 1)?.unit());
                Obj::Surface { surface: Surface::Plane { o, n }, frame: Frame::from_normal(o, n), radius: 0.0 }
            }
            _ => return Ok(None),
        };
        Ok(Some(self.put(obj)))
    }

    pub(crate) fn get_geometry(&mut self, obj: &Obj, prop: &str) -> Option<Value> {
        let made = match (obj, prop) {
            (Obj::Point(p) | Obj::Vector(p), "x") => return Some(p.x.into()),
            (Obj::Point(p) | Obj::Vector(p), "y") => return Some(p.y.into()),
            (Obj::Point(p) | Obj::Vector(p), "z") => return Some(p.z.into()),
            (Obj::Vector(p), "length") => return Some(p.len().into()),
            (Obj::Point2(p), "x") => return Some(p.x.into()),
            (Obj::Point2(p), "y") => return Some(p.y.into()),
            (Obj::Matrix(m), "translation") => Obj::Vector(v3(m[3], m[7], m[11])),
            (Obj::Matrix(m), "determinant") => return Some(determinant(m).into()),
            (Obj::Bounds(b), "minPoint") => Obj::Point(b.min),
            (Obj::Bounds(b), "maxPoint") => Obj::Point(b.max),
            (Obj::Range(low, _), "minPoint") => Obj::Point2(*low),
            (Obj::Range(_, high), "maxPoint") => Obj::Point2(*high),
            (Obj::Value(v), _) => {
                return Some(match (v, prop) {
                    (ValueIn::Text(_), "valueType") => 0.0.into(),
                    (ValueIn::Real(_), "valueType") => 1.0.into(),
                    (ValueIn::Real(n), "realValue") => (*n).into(),
                    (ValueIn::Text(t), "stringValue") => t.clone().into(),
                    _ => Value::Null,
                });
            }
            (Obj::Group(list), "count") => return Some((list.len() as f64).into()),
            (Obj::Mass { density, volume, .. }, "mass") => return Some((volume * density).into()),
            (Obj::Mass { density, .. }, "density") => return Some((*density).into()),
            (Obj::Mass { volume, .. }, "volume") => return Some((*volume).into()),
            (Obj::Mass { area, .. } | Obj::Region { area, .. }, "area") => return Some((*area).into()),
            (Obj::Mass { centre, .. }, "centerOfMass") | (Obj::Region { centre, .. }, "centroid") => {
                Obj::Point(*centre)
            }
            (Obj::Region { perimeter, .. }, "perimeter") => return perimeter.map(Value::from),
            (Obj::Curve(curve), "curveType") => return Some(curve.kind().into()),
            (Obj::Curve(curve), _) => return self.get_curve(curve, prop),
            (Obj::Surface { surface, frame, radius }, _) => return self.get_surface(surface, frame, *radius, prop),
            _ => return None,
        };
        Some(self.put(made))
    }

    fn get_curve(&mut self, curve: &Curve3, prop: &str) -> Option<Value> {
        let made = match (curve, prop) {
            (Curve3::Spline { curve, closed, periodic }, _) => {
                return Some(match prop {
                    "controlPointCount" => (curve.points.len() as f64).into(),
                    "controlPoints" => self.points(&curve.points),
                    "degree" => (curve.degree as f64).into(),
                    "knotCount" => (knots(curve, *periodic).len() as f64).into(),
                    "knots" => list(knots(curve, *periodic)),
                    "isRational" => curve.is_rational().into(),
                    "isClosed" => (*closed).into(),
                    "isPeriodic" => (*periodic).into(),
                    _ => return None,
                });
            }
            (Curve3::Line { a, .. }, "startPoint") => Obj::Point(*a),
            (Curve3::Line { b, .. }, "endPoint") => Obj::Point(*b),
            (Curve3::Infinite { o, .. }, "origin") => Obj::Point(*o),
            (Curve3::Infinite { d, .. }, "direction") => Obj::Vector(*d),
            (Curve3::Circle { r, .. } | Curve3::Arc { r, .. }, "radius") => return Some((*r).into()),
            (Curve3::Arc { frame, r, start, .. }, "startPoint") => Obj::Point(on(frame, *r, *start)),
            (Curve3::Arc { frame, r, start, sweep }, "endPoint") => Obj::Point(on(frame, *r, start + sweep)),
            (Curve3::Arc { start, .. } | Curve3::EllipseArc { start, .. }, "startAngle") => {
                return Some((*start).into());
            }
            (Curve3::Arc { start, sweep, .. } | Curve3::EllipseArc { start, sweep, .. }, "endAngle") => {
                return Some((start + sweep).into());
            }
            (Curve3::Ellipse { major, .. } | Curve3::EllipseArc { major, .. }, "majorRadius") => {
                return Some((*major).into());
            }
            (Curve3::Ellipse { minor, .. } | Curve3::EllipseArc { minor, .. }, "minorRadius") => {
                return Some((*minor).into());
            }
            (
                Curve3::Circle { frame, .. }
                | Curve3::Arc { frame, .. }
                | Curve3::Ellipse { frame, .. }
                | Curve3::EllipseArc { frame, .. },
                _,
            ) => match prop {
                "center" => Obj::Point(frame.o),
                "normal" => Obj::Vector(frame.z),
                "referenceVector" | "majorAxis" => Obj::Vector(frame.x),
                _ => return None,
            },
            _ => return None,
        };
        Some(self.put(made))
    }

    fn get_surface(&mut self, surface: &Surface, frame: &Frame, radius: f64, prop: &str) -> Option<Value> {
        let made = match (surface, prop) {
            (_, "surfaceType") => {
                let kinds = ["Plane", "Cylinder", "Cone", "Sphere", "Torus", "EllipticalCylinder", "", "NurbsSurface"];
                return kinds.iter().position(|k| *k == surface.kind()).map(|i| (i as f64).into());
            }
            (Surface::Free(s), _) => return self.get_free_form(s.closed(), &*s.nurbs().ok()?, prop),
            (_, "origin") => Obj::Point(frame.o),
            (Surface::Plane { .. }, "normal") | (_, "axis") => Obj::Vector(frame.z),
            (Surface::Plane { .. }, "uDirection") => Obj::Vector(frame.x),
            (Surface::Plane { .. }, "vDirection") => Obj::Vector(frame.y),
            (Surface::Cylinder { r, .. } | Surface::Sphere { r, .. }, "radius") => return Some((*r).into()),
            (Surface::Cone { .. }, "radius") => return Some(radius.into()),
            (Surface::Cone { half, .. }, "halfAngle") => return Some((*half).into()),
            (Surface::EllipticalCylinder { .. }, "majorAxis") => Obj::Vector(frame.x),
            (Surface::EllipticalCylinder { major, .. }, "majorRadius") => return Some(major.len().into()),
            (Surface::EllipticalCylinder { minor, .. }, "minorRadius") => return Some((*minor).into()),
            (Surface::Torus { major, .. }, "majorRadius") => return Some((*major).into()),
            (Surface::Torus { minor, .. }, "minorRadius") => return Some((*minor).into()),
            _ => return None,
        };
        Some(self.put(made))
    }

    fn points(&mut self, points: &[V3]) -> Value {
        self.put_all(points.iter().map(|p| Obj::Point(*p)).collect())
    }

    fn get_free_form(&mut self, closed: [bool; 2], s: &Nurbs, prop: &str) -> Option<Value> {
        // Fusion's `NurbsSurfaceProperties`: open or closed, and rational.
        let about = |dir: usize| (if closed[dir] { 2.0 } else { 1.0 }) + if s.is_rational() { 8.0 } else { 0.0 };
        Some(match prop {
            "degreeU" => (s.degree()[0] as f64).into(),
            "degreeV" => (s.degree()[1] as f64).into(),
            "controlPointCountU" => (s.count()[0] as f64).into(),
            "controlPointCountV" => (s.count()[1] as f64).into(),
            "controlPoints" => self.points(s.points()),
            "knotCountU" => (s.knots()[0].len() as f64).into(),
            "knotCountV" => (s.knots()[1].len() as f64).into(),
            "knotsU" => list(s.knots()[0]),
            "knotsV" => list(s.knots()[1]),
            "propertiesU" => about(0).into(),
            "propertiesV" => about(1).into(),
            _ => return None,
        })
    }

    /// Everything about a B-spline at once, and that this went well: the way Python has it.
    fn data(&mut self, obj: &Obj) -> Option<Value> {
        let (props, weights): (&[&str], Vec<f64>) = match obj {
            Obj::Curve(Curve3::Spline { curve, .. }) => {
                (&["controlPoints", "degree", "knots", "isRational", "weights", "isPeriodic"], curve.weights.clone())
            }
            Obj::Surface { surface: Surface::Free(s), .. } => (
                &[
                    "degreeU",
                    "degreeV",
                    "controlPointCountU",
                    "controlPointCountV",
                    "controlPoints",
                    "knotsU",
                    "knotsV",
                    "weights",
                    "propertiesU",
                    "propertiesV",
                ],
                s.nurbs().ok()?.weights().to_vec(),
            ),
            _ => return None,
        };
        let mut out = vec![true.into()];
        for prop in props {
            out.push(if *prop == "weights" { list(&weights) } else { self.get_geometry(obj, prop)? });
        }
        Some(Value::List(out))
    }

    pub(crate) fn set_geometry(&mut self, handle: u32, obj: Obj, prop: &str, args: &Args) -> Got<bool> {
        let changed = match (obj, prop) {
            (Obj::Point(mut p), "x" | "y" | "z") => {
                *axis(&mut p, prop) = args.num(0)?;
                Obj::Point(p)
            }
            (Obj::Vector(mut p), "x" | "y" | "z") => {
                *axis(&mut p, prop) = args.num(0)?;
                Obj::Vector(p)
            }
            (Obj::Point2(mut p), "x" | "y") => {
                *(if prop == "x" { &mut p.x } else { &mut p.y }) = args.num(0)?;
                Obj::Point2(p)
            }
            (Obj::Matrix(mut m), "translation") => {
                let t = self.vector(args, 0)?;
                (m[3], m[7], m[11]) = (t.x, t.y, t.z);
                Obj::Matrix(m)
            }
            (Obj::Bounds(b), "minPoint") => Obj::Bounds(Bounds { min: self.point(args, 0)?, ..b }),
            (Obj::Bounds(b), "maxPoint") => Obj::Bounds(Bounds { max: self.point(args, 0)?, ..b }),
            _ => return Ok(false),
        };
        self.replace(handle, changed);
        Ok(true)
    }

    pub(crate) fn call_geometry(&mut self, handle: u32, obj: Obj, name: &str, args: &Args) -> Got<Option<Value>> {
        const DONE: Got<Option<Value>> = Ok(Some(Value::Bool(true)));
        let near = |a: V3, b: V3, t: f64| Ok(Some(Value::Bool(a.dist(b) <= t)));
        let made = match (&obj, name) {
            (_, "getData") => return Ok(self.data(&obj)),
            (_, "copy") => obj,
            (Obj::Point(p) | Obj::Vector(p), "asArray") => return Ok(Some(list(&p.array()))),
            (Obj::Point(p), "asVector") => Obj::Vector(*p),
            (Obj::Vector(p), "asPoint") => Obj::Point(*p),
            (Obj::Point(_), "set") => {
                self.replace(handle, Obj::Point(v3(args.num(0)?, args.num(1)?, args.num(2)?)));
                return DONE;
            }
            (Obj::Point(p), "distanceTo") => return Ok(Some(p.dist(self.point(args, 0)?).into())),
            (Obj::Point(p), "vectorTo") => Obj::Vector(self.point(args, 0)? - *p),
            (Obj::Point(p), "isEqualTo") => return near(*p, self.point(args, 0)?, 1e-6),
            (Obj::Point(p), "isEqualToByTolerance") => return near(*p, self.point(args, 0)?, args.num(1)?),
            (Obj::Point(p), "translateBy") => {
                let by = self.vector(args, 0)?;
                self.replace(handle, Obj::Point(*p + by));
                return DONE;
            }
            (Obj::Point(p), "transformBy") => {
                let m = self.matrix(args, 0)?;
                self.replace(handle, Obj::Point(moved(&m, *p, 1.0)));
                return DONE;
            }
            (Obj::Vector(p), _) => return self.call_vector(handle, *p, name, args),
            (Obj::Point2(p), "asArray") => return Ok(Some(list(&[p.x, p.y]))),
            (Obj::Point2(p), "distanceTo" | "isEqualTo") => {
                let Obj::Point2(q) = self.obj(args, 0, "a Point2D")? else { return Err(args.wrong(0, "a Point2D")) };
                let d = p.dist(q);
                return Ok(Some(if name == "distanceTo" { d.into() } else { (d < 1e-6).into() }));
            }
            (Obj::Matrix(m), _) => return self.call_matrix(handle, *m, name, args),
            (Obj::Bounds(b), "contains") => {
                let p = self.point(args, 0)?;
                let within = p.min(b.min).dist(b.min) < 1e-9 && p.max(b.max).dist(b.max) < 1e-9;
                return Ok(Some(within.into()));
            }
            (Obj::Bounds(b), "intersects" | "combine") => {
                let Obj::Bounds(other) = self.obj(args, 0, "a BoundingBox3D")? else {
                    return Err(args.wrong(0, "a BoundingBox3D"));
                };
                if name == "intersects" {
                    return Ok(Some(b.touches(&other, 0.0).into()));
                }
                self.replace(handle, Obj::Bounds(b.join(&other)));
                return DONE;
            }
            (Obj::Bounds(b), "expand") => {
                let p = self.point(args, 0)?;
                self.replace(handle, Obj::Bounds(Bounds { min: b.min.min(p), max: b.max.max(p) }));
                return DONE;
            }
            (Obj::Group(group), _) => return self.call_group(handle, group.clone(), name, args),
            (Obj::Surface { surface: Surface::Plane { o, n }, .. }, _) => {
                let Obj::Surface { surface: Surface::Plane { o: p, n: m }, .. } = self.obj(args, 0, "a Plane")? else {
                    return Err(args.wrong(0, "a Plane"));
                };
                let parallel = n.cross(m).len() < 1e-6;
                return Ok(match name {
                    "isParallelToPlane" => Some(parallel.into()),
                    "isPerpendicularToPlane" => Some((n.dot(m).abs() < 1e-6).into()),
                    "isCoPlanarTo" => Some((parallel && (p - *o).dot(*n).abs() < 1e-6).into()),
                    _ => None,
                });
            }
            _ => return Ok(None),
        };
        Ok(Some(self.put(made)))
    }

    fn call_vector(&mut self, handle: u32, v: V3, name: &str, args: &Args) -> Got<Option<Value>> {
        let changed = match name {
            "asArray" => return Ok(Some(list(&v.array()))),
            "add" => v + self.vector(args, 0)?,
            "subtract" => v - self.vector(args, 0)?,
            "scaleBy" => v * args.num(0)?,
            "normalize" if v.len() > 0.0 => v.unit(),
            "normalize" => return Ok(Some(false.into())),
            "transformBy" => moved(&self.matrix(args, 0)?, v, 0.0),
            "crossProduct" => {
                let made = v.cross(self.vector(args, 0)?);
                return Ok(Some(self.put(Obj::Vector(made))));
            }
            _ => {
                let w = self.vector(args, 0)?;
                let sine = v.unit().cross(w.unit()).len();
                return Ok(match name {
                    "dotProduct" => Some(v.dot(w).into()),
                    "angleTo" => Some(v.cross(w).len().atan2(v.dot(w)).into()),
                    "isEqualTo" => Some((v.dist(w) < 1e-6).into()),
                    "isParallelTo" => Some((sine < 1e-6).into()),
                    "isPerpendicularTo" => Some((v.unit().dot(w.unit()).abs() < 1e-6).into()),
                    _ => None,
                });
            }
        };
        self.replace(handle, Obj::Vector(changed));
        Ok(Some(true.into()))
    }

    fn call_matrix(&mut self, handle: u32, m: [f64; 16], name: &str, args: &Args) -> Got<Option<Value>> {
        let cell = || -> Got<usize> {
            let (row, column) = (args.index(0)?, args.index(1)?);
            if row < 4 && column < 4 { Ok(row * 4 + column) } else { Err(args.wrong(0, "between 0 and 3")) }
        };
        let changed = match name {
            "asArray" => return Ok(Some(list(&m))),
            "getCell" => return Ok(Some(m[cell()?].into())),
            "isEqualTo" => {
                let other = self.matrix(args, 0)?;
                return Ok(Some(m.iter().zip(other).all(|(a, b)| (a - b).abs() < 1e-6).into()));
            }
            "getAsCoordinateSystem" => {
                let f = Frame::from_matrix(&m);
                let parts = vec![Obj::Point(f.o), Obj::Vector(f.x), Obj::Vector(f.y), Obj::Vector(f.z)];
                return Ok(Some(self.put_all(parts)));
            }
            "setToIdentity" => IDENTITY,
            "setCell" => {
                let mut m = m;
                m[cell()?] = args.num(2)?;
                m
            }
            "setWithArray" => match args.get(0) {
                Some(Value::List(cells)) if cells.len() == 16 => {
                    let mut m = IDENTITY;
                    for (to, from) in m.iter_mut().zip(cells) {
                        let Value::Num(n) = from else { return Err(args.wrong(0, "16 numbers")) };
                        *to = *n;
                    }
                    m
                }
                _ => return Err(args.wrong(0, "16 numbers")),
            },
            "setToRotation" => {
                let (axis, origin) = (self.vector(args, 1)?, self.point(args, 2)?);
                Frame::rotation(origin, axis, args.num(0)?).matrix()
            }
            "transformBy" => product(&self.matrix(args, 0)?, &m),
            "invert" => match inverse(&m) {
                Some(m) => m,
                None => return Ok(Some(false.into())),
            },
            "setWithCoordinateSystem" => self.axes(args, 0)?.matrix(),
            "setToAlignCoordinateSystems" => {
                let (from, to) = (self.axes(args, 0)?.matrix(), self.axes(args, 4)?.matrix());
                let back = inverse(&from).ok_or_else(|| args.wrong(1, "axes that span space"))?;
                product(&to, &back)
            }
            _ => return Ok(None),
        };
        self.replace(handle, Obj::Matrix(changed));
        Ok(Some(true.into()))
    }

    fn axes(&self, args: &Args, i: usize) -> Got<Frame> {
        Ok(Frame {
            o: self.point(args, i)?,
            x: self.vector(args, i + 1)?,
            y: self.vector(args, i + 2)?,
            z: self.vector(args, i + 3)?,
        })
    }

    fn call_group(
        &mut self,
        handle: u32,
        mut group: Vec<mahito_script::Object>,
        name: &str,
        args: &Args,
    ) -> Got<Option<Value>> {
        let given = |i| match args.get(i) {
            Some(Value::Object(o)) => Ok(*o),
            _ => Err(args.wrong(i, "an object")),
        };
        let find = |s: &State, o: mahito_script::Object| {
            group.iter().position(|g| {
                g.handle == o.handle || matches!((s.at(g.handle), s.at(o.handle)), (Ok(a), Ok(b)) if s.is_same(a, b))
            })
        };
        let out = match name {
            "item" => {
                let i = args.index(0)?;
                let past = || Failure::new("FUSION_ERROR", format!("{}: there is no item {i}.", args.what));
                return Ok(Some(Value::Object(*group.get(i).ok_or_else(past)?)));
            }
            "asArray" => return Ok(Some(Value::List(group.into_iter().map(Value::Object).collect()))),
            "contains" => return Ok(Some(find(self, given(0)?).is_some().into())),
            "find" => return Ok(Some(find(self, given(0)?).map_or(-1.0, |i| i as f64).into())),
            "add" => {
                let object = given(0)?;
                if matches!(self.at(object.handle)?, Obj::List(List::Fixed(..)) | Obj::Group(_)) {
                    return Err(args.wrong(0, "one object, not a collection of them"));
                }
                group.push(object);
                true
            }
            "clear" => {
                group.clear();
                true
            }
            "removeByIndex" | "removeByItem" => {
                let i = if name == "removeByIndex" { Some(args.index(0)?) } else { find(self, given(0)?) };
                match i.filter(|i| *i < group.len()) {
                    Some(i) => {
                        group.remove(i);
                        true
                    }
                    None => false,
                }
            }
            _ => return Ok(None),
        };
        self.replace(handle, Obj::Group(group));
        Ok(Some(out.into()))
    }
}

fn axis<'a>(p: &'a mut V3, name: &str) -> &'a mut f64 {
    match name {
        "x" => &mut p.x,
        "y" => &mut p.y,
        _ => &mut p.z,
    }
}

fn on(frame: &Frame, r: f64, angle: f64) -> V3 {
    frame.point(v3(r * angle.cos(), r * angle.sin(), 0.0))
}
