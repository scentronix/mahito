//! DXF files of flat shapes, for programs that cut: 1:1 in millimetres, and every curve as what it is.

use std::f64::consts::{PI, TAU};
use std::fmt::{Display, Write};

use mahito_kernel::curves::{ALIKE, Drawn, JOIN, Oval, alike, meets, shared};
use mahito_kernel::{Brep, Curve, Edge, EdgeCurve, Frame, NurbsCurve, V2, V3, v2, v3};
use mahito_script::Failure;
use serde_json::{Value as Json, json};

use crate::design::orientation;
use crate::export::MM;
use crate::{Got, Obj, State};

/// Curves that follow one another, each from where the one before it ends.
pub(crate) type Path = Vec<Drawn>;

/// The sides a face can look to, by their numbers in `ViewOrientations`.
pub(crate) const SIDES: [(&str, usize); 6] =
    [("top", 10), ("front", 3), ("right", 9), ("left", 8), ("back", 1), ("bottom", 2)];

/// Faces are as large as each other up to this part of their area.
pub(crate) const SAME: f64 = 1e-6;

impl State {
    /// Writes a sketch, or a flat face of a body, and says what it was.
    pub(crate) fn dxf(&mut self, what: &Obj, view: Option<&str>) -> Got<(Vec<u8>, Json)> {
        let (paths, mut about) = match what {
            Obj::Sketch(id) => {
                self.frame_of(id)?;
                let sketch = self.sketch(id)?;
                if !sketch.lacks.is_empty() {
                    let near = |p: &[f64; 3]| p.map(|x| format!("{:.3}", x * MM + 0.0)).join(", ");
                    let near: Vec<String> = sketch.lacks.iter().map(|p| format!("({})", near(p))).collect();
                    let why = "The sketch has no curve that is right for some of its edges, which came later or are no lines, circles, ellipses or splines in its plane. They are at";
                    let hint = "A new sketch on the face has those that came later. For the others, draw the outline in one from sketches.addWithoutEdges(face).";
                    return Err(Failure::new("NEEDS_FUSION", format!("{why} {} mm.", near.join(", "))).hint(hint));
                }
                let drawn = sketch.curves.iter().filter(|c| !c.construction).map(|c| sketch.geometry(c));
                let paths = strung(once(drawn.filter(|c| !c.is_empty()).collect())?);
                if paths.is_empty() {
                    let why = "The sketch has no curves but construction ones.";
                    return Err(Failure::new("MODEL_ERROR", why));
                }
                (paths, json!({}))
            }
            Obj::Body(path, id) => {
                let brep = self.site(path, id)?.brep;
                let (f, about) = pick(&brep, view)?;
                (outline(&brep, f, &seen(outward(&brep, f)))?, about)
            }
            _ => return Err(Failure::new("TYPE_ERROR", "Only a sketch or a body can be written as DXF.")),
        };
        Ok((file(&[("0", "7", paths)], &mut about), about))
    }
}

/// What is drawn on a layer, after its name and its colour.
pub(crate) type Layer = (&'static str, &'static str, Vec<Path>);

/// The file of a drawing. How large that is, by its first layer, goes into `about`.
pub(crate) fn file(layers: &[Layer], about: &mut Json) -> Vec<u8> {
    let ends: Vec<V2> = layers[0].2.iter().flatten().flat_map(Drawn::spread).collect();
    let far = |pick: fn(f64, f64) -> f64, from: f64| {
        ends.iter().fold(v2(from, from), |m, p| v2(pick(m.x, p.x), pick(m.y, p.y))) * MM
    };
    let (low, high) = (far(f64::min, f64::INFINITY), far(f64::max, f64::NEG_INFINITY));
    let rounded = |x: f64| (x * 1e6).round() / 1e6;
    about["size_mm"] = json!([rounded(high.x - low.x), rounded(high.y - low.y)]);
    write(layers, low, high).into_bytes()
}

// --- what is drawn -----------------------------------------------------------------------------

/// The way out of the body on a flat face.
pub(crate) fn outward(brep: &Brep, f: usize) -> V3 {
    brep.normal(f, brep.faces[f].inside)
}

pub(crate) fn side(out: V3) -> Option<(&'static str, V3)> {
    let sides = SIDES.iter().filter_map(|(name, i)| Some((*name, orientation(*i)?)));
    sides
        .into_iter()
        .find(|(_, (way, _))| way.cross(out).len() < 1e-9 && way.dot(out) < 0.0)
        .map(|(name, (_, up))| (name, up))
}

/// The plane of a face as a picture from outside shows it: x to the right, and z towards the eye. The
/// model's origin is at 0, 0, so a face seen from the top has the model's own x and y.
pub(crate) fn seen(out: V3) -> Frame {
    let up = side(out).map_or(V3::Z, |(_, up)| up);
    Frame::new(V3::ZERO, out, up.cross(out))
}

/// The face that is meant: the largest flat one, or the largest that looks to a side.
fn pick(brep: &Brep, view: Option<&str>) -> Got<(usize, Json)> {
    let wrong = |message: String, hint: &str| Err(Failure::new("BAD_PARAMS", message).hint(hint));
    let looks = |f: usize| side(outward(brep, f)).map(|(name, _)| name);
    let flat = (0..brep.faces.len()).filter(|&f| brep.surface(f).is_plane());
    let flat: Vec<usize> = flat.filter(|&f| view.is_none() || looks(f) == view).collect();
    let most = flat.iter().map(|&f| brep.faces[f].area).fold(0.0, f64::max);
    let mut largest: Vec<usize> = flat.into_iter().filter(|&f| brep.faces[f].area >= most * (1.0 - SAME)).collect();
    if let [a, b] = largest[..]
        && twins(brep, a, b)
    {
        // Either makes the same part, turned over. It is the one that a person would look at.
        let order = |f: usize| looks(f).and_then(|name| SIDES.iter().position(|(side, _)| *side == name));
        let up = |f: usize| outward(brep, f).array().into_iter().rev().find(|x| x.abs() > 1e-9) > Some(0.0);
        let second = match (order(a), order(b)) {
            (Some(i), Some(j)) => j < i,
            _ => !up(a) && up(b),
        };
        largest = vec![if second { b } else { a }];
    }
    // None of these can be drawn, and `outline` says why.
    let free = |f: &usize| {
        brep.faces[*f].loops.iter().flatten().any(|(e, _)| matches!(brep.edges[*e as usize].curve, EdgeCurve::Free))
    };
    if largest.iter().all(free) {
        largest.truncate(1);
    }
    const SKETCH: &str =
        "Start a sketch on the one that is meant, which draws its edges there, and name that `sketch`.";
    match (largest[..].first(), view) {
        (Some(&f), _) if largest.len() == 1 => {
            let (way, rounded) = (outward(brep, f), |x: f64| (x * 1e6).round() / 1e6 + 0.0);
            let mut about = match looks(f) {
                Some(name) => json!({ "view": name }),
                None => json!({ "normal": way.array().map(rounded) }),
            };
            about["area_cm2"] = json!(rounded(brep.faces[f].area));
            // At another height, or beside it.
            let along = |o: usize| brep.surface(o).is_plane() && outward(brep, o).dist(way) < 1e-9;
            let others = (0..brep.faces.len()).filter(|&o| o != f && along(o)).count();
            if others > 0 {
                about["other_faces_that_way"] = json!(others);
            }
            Ok((f, about))
        }
        (None, None) => {
            wrong("The body has no flat face.".into(), "Only a flat face or a sketch can be written as DXF.")
        }
        (None, Some(view)) => wrong(
            format!("The body has no flat face that looks to the {view}."),
            "Leave the view out for the largest one.",
        ),
        (Some(_), None) => {
            let has = |name: &str| largest.iter().any(|&f| looks(f) == Some(name));
            let named: Vec<&str> = SIDES.iter().map(|(name, _)| *name).filter(|name| has(name)).collect();
            let slanted = largest.iter().filter(|&&f| looks(f).is_none()).count();
            let many = largest.len();
            if named.is_empty() {
                return wrong(format!("{many} flat faces are the largest, all of them slanted."), SKETCH);
            }
            if let ([name], 0) = (&named[..], slanted) {
                return wrong(format!("{many} flat faces are the largest, all of them to the {name}."), SKETCH);
            }
            let rest = if slanted > 0 { format!(", and {slanted} slanted") } else { String::new() };
            let message = format!("{many} flat faces are the largest: {}{rest}.", named.join(", "));
            wrong(message, "Say with `view` which side is meant, or name a `sketch`.")
        }
        (Some(_), Some(view)) => {
            wrong(format!("{} flat faces that look to the {view} are the largest.", largest.len()), SKETCH)
        }
    }
}

/// Whether two faces are the two sides of a plate: one is the other seen from behind.
fn twins(brep: &Brep, a: usize, b: usize) -> bool {
    let plane = seen(outward(brep, a));
    let edges = |f: usize| brep.faces[f].loops.iter().flatten().map(|(e, _)| &brep.edges[*e as usize]);
    // What goes round begins anywhere on its way, so that is told by its centre.
    let spot = |e: &Edge| match &e.curve {
        EdgeCurve::Circle { frame, .. } if e.closed() => (plane.flat(frame.o), None),
        EdgeCurve::Ellipse { frame, .. } if e.closed() => (plane.flat(frame.o), Some(frame.x)),
        _ => (plane.flat(e.middle()), None),
    };
    let same = |e: &Edge| {
        let (at, long) = spot(e);
        edges(b).any(|o| {
            let (there, way) = spot(o);
            let turned = long.zip(way).is_some_and(|(p, q)| p.cross(q).len() > 1e-6);
            there.dist(at) < JOIN && (o.length - e.length).abs() < JOIN && !turned
        })
    };
    outward(brep, b).dot(plane.z) < -1.0 + 1e-12 && edges(a).count() == edges(b).count() && edges(a).all(same)
}

/// What bounds a flat face, loop by loop, in a plane that is parallel to it.
pub(crate) fn outline(brep: &Brep, f: usize, plane: &Frame) -> Got<Vec<Path>> {
    let curve = |&(e, forward): &(u32, bool)| {
        let edge = &brep.edges[e as usize];
        let ends = [edge.points[0], edge.points[edge.points.len() - 1]].map(|p| plane.flat(p));
        let turned = |frame: &Frame| frame.z.dot(plane.z).signum();
        let curve: Drawn = match &edge.curve {
            EdgeCurve::Line => Curve::Line { a: ends[0], b: ends[1] }.into(),
            EdgeCurve::Circle { frame, r, .. } if edge.closed() => Curve::circle(plane.flat(frame.o), *r).into(),
            EdgeCurve::Circle { frame, r, start, sweep } => {
                let c = plane.flat(frame.o);
                let from = plane.flat(frame.point(v3(r * start.cos(), r * start.sin(), 0.0)));
                Curve::Arc { c, r: *r, start: (from - c).angle(), sweep: sweep * turned(frame) }.into()
            }
            EdgeCurve::Ellipse { frame, major, minor, start, sweep } => {
                let long = plane.local_dir(frame.x) * *major;
                let minor = minor * turned(frame);
                let oval =
                    Oval { c: plane.flat(frame.o), major: v2(long.x, long.y), minor, start: *start, sweep: *sweep };
                Drawn::Oval(oval)
            }
            EdgeCurve::Free => {
                let why = "The face has an edge that is no line, circle or ellipse, and Mahito's modeller only knows points of it.";
                let hint = "Choose another face with `view`, or draw the outline as a sketch and name that `sketch`.";
                return Err(Failure::new("NEEDS_FUSION", why).hint(hint));
            }
        };
        Ok(if forward { curve } else { backwards(curve) })
    };
    brep.faces[f].loops.iter().map(|ring| ring.iter().map(curve).collect()).collect()
}

fn backwards(curve: Drawn) -> Drawn {
    match curve {
        Drawn::Plain(c) => c.reversed().into(),
        Drawn::Oval(o) => Drawn::Oval(Oval { start: o.start + o.sweep, sweep: -o.sweep, ..o }),
        Drawn::Spline(s) => {
            let (from, to) = s.range();
            Drawn::Spline(NurbsCurve {
                degree: s.degree,
                knots: s.knots.iter().rev().map(|k| from + to - k).collect(),
                points: s.points.into_iter().rev().collect(),
                weights: s.weights.into_iter().rev().collect(),
            })
        }
    }
}

/// The part of a curve between two of its parameters. A spline is only taken whole.
fn part(curve: &Drawn, from: f64, to: f64) -> Option<Drawn> {
    Some(match curve {
        Drawn::Plain(line @ Curve::Line { .. }) => Curve::Line { a: line.at(from), b: line.at(to) }.into(),
        Drawn::Plain(Curve::Arc { c, r, start, sweep }) => {
            Curve::Arc { c: *c, r: *r, start: start + sweep * from, sweep: sweep * (to - from) }.into()
        }
        Drawn::Oval(o) => Drawn::Oval(Oval { start: o.start + o.sweep * from, sweep: o.sweep * (to - from), ..*o }),
        Drawn::Spline(_) => return None,
    })
}

/// The curves without what lies on one before them, which a cutter would follow twice.
fn once(curves: Vec<Drawn>) -> Got<Vec<Drawn>> {
    let around = |c: &Drawn| {
        let ends = c.spread();
        let to = |pick: fn(f64, f64) -> f64| ends.iter().fold(ends[0], |m, p| v2(pick(m.x, p.x), pick(m.y, p.y)));
        [to(f64::min), to(f64::max)]
    };
    let boxes: Vec<[V2; 2]> = curves.iter().map(around).collect();
    let near = |[a, b]: &[V2; 2], [c, d]: &[V2; 2]| {
        a.x < d.x + ALIKE && c.x < b.x + ALIKE && a.y < d.y + ALIKE && c.y < b.y + ALIKE
    };
    let mut out = Vec::new();
    for (i, curve) in curves.iter().enumerate() {
        let mut gone: Vec<(f64, f64)> = Vec::new();
        for (other, _) in curves.iter().zip(&boxes[..i]).filter(|(_, its)| near(its, &boxes[i])) {
            if alike(curve, other) {
                gone.push((0.0, 1.0));
                break;
            }
            // Two lines or arcs that share more than points share it up to an end.
            let both_plain = curve.plain().is_some() && other.plain().is_some();
            let met = if both_plain { Vec::new() } else { meets(curve, other) };
            gone.extend(shared(curve, other, &met).into_iter().map(|[from, to]| (from.0, to.0)));
        }
        gone.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut from, mut left) = (0.0, Vec::new());
        for (a, b) in gone.into_iter().chain([(1.0, 1.0)]) {
            left.push((from, a));
            from = b.max(from);
        }
        let slack = JOIN / curve.len();
        left.retain(|(a, b)| b - a > slack);
        match left[..] {
            [(a, b)] if a < slack && b > 1.0 - slack => out.push(curve.clone()),
            _ => {
                let parts: Option<Vec<Drawn>> = left.iter().map(|(a, b)| part(curve, *a, *b)).collect();
                out.extend(parts.ok_or_else(|| {
                    let at = curve.at(0.0) * MM;
                    let why = format!("The spline from ({:.3}, {:.3}) mm in the sketch lies on another curve for a part, which would be cut twice.", at.x, at.y);
                    Failure::new("NEEDS_FUSION", why).hint("Delete one of the two, or make it a construction curve.")
                })?);
            }
        }
    }
    Ok(out)
}

fn ends(curve: &Drawn) -> [V2; 2] {
    [curve.at(0.0), curve.at(1.0)]
}

/// Curves of a sketch in the order they follow one another. Where more than two meet, all of them end.
fn strung(curves: Vec<Drawn>) -> Vec<Path> {
    // Where they meet, and the curves that do, with whether it is their end.
    let mut joints: Vec<(V2, Vec<(usize, usize)>)> = Vec::new();
    let mut at = Vec::new();
    for (i, curve) in curves.iter().enumerate() {
        at.push([0, 1].map(|k| {
            let p = ends(curve)[k];
            let j = joints.iter().position(|(q, _)| q.dist(p) < JOIN).unwrap_or_else(|| {
                joints.push((p, Vec::new()));
                joints.len() - 1
            });
            joints[j].1.push((i, k));
            j
        }));
    }
    let mut left: Vec<Option<Drawn>> = curves.into_iter().map(Some).collect();
    let mut out = Vec::new();
    // First from where something ends, and what is left then goes round.
    let through = |j: usize| joints[j].1.len() == 2;
    let loose = (0..at.len()).flat_map(|i| [(i, 0), (i, 1)]).filter(|(i, k)| !through(at[*i][*k]));
    for (first, k) in loose.chain((0..at.len()).map(|i| (i, 0))) {
        let (mut path, mut next) = (Vec::new(), (first, k));
        while let Some(curve) = left[next.0].take() {
            let (i, k) = next;
            path.push(if k == 0 { curve } else { backwards(curve) });
            let end = &joints[at[i][1 - k]].1;
            match end[..] {
                [a, b] => next = if a == (i, 1 - k) { b } else { a },
                _ => break,
            }
        }
        if !path.is_empty() {
            out.push(path);
        }
    }
    out
}

// --- the file ----------------------------------------------------------------------------------

/// A number as DXF has it, which is never one with an exponent.
fn real(x: f64) -> String {
    let text = format!("{}", if x.abs() < 1e-12 { 0.0 } else { x });
    if text.contains('.') { text } else { text + ".0" }
}

#[derive(Default)]
struct Dxf {
    out: String,
    /// The last number given out: everything in the file has one.
    count: u32,
    layer: &'static str,
}

impl Dxf {
    /// The numbers of what is written last and named before.
    const ROOT: u32 = 1;
    const GROUPS: u32 = 2;
    const STYLES: u32 = 3;
    const NORMAL: u32 = 4;

    fn put(&mut self, code: u32, value: impl Display) {
        let _ = write!(self.out, "{code:>3}\r\n{value}\r\n");
    }

    fn all(&mut self, pairs: &[(u32, &str)]) {
        pairs.iter().for_each(|(code, value)| self.put(*code, value));
    }

    /// A point, whose x, y and z have codes ten apart.
    fn point(&mut self, code: u32, p: V2) {
        self.put(code, real(p.x));
        self.put(code + 10, real(p.y));
        self.put(code + 20, "0.0");
    }

    /// Begins an object that belongs to another, and returns its number.
    fn object(&mut self, kind: &str, owner: u32) -> u32 {
        self.count += 1;
        self.numbered(self.count, kind, owner);
        self.count
    }

    fn numbered(&mut self, number: u32, kind: &str, owner: u32) {
        self.put(0, kind);
        self.put(if kind == "DIMSTYLE" { 105 } else { 5 }, format!("{number:X}"));
        self.put(330, format!("{owner:X}"));
    }

    fn table(&mut self, name: &str, class: &str, records: &[&[(u32, &str)]]) -> Vec<u32> {
        self.all(&[(0, "TABLE"), (2, name)]);
        self.count += 1;
        let table = self.count;
        self.put(5, format!("{table:X}"));
        self.all(&[(330, "0"), (100, "AcDbSymbolTable")]);
        self.put(70, records.len());
        if name == "DIMSTYLE" {
            self.all(&[(100, "AcDbDimStyleTable"), (71, "0")]);
        }
        let numbers = records.iter().map(|record| {
            let number = self.object(name, table);
            self.all(&[(100, "AcDbSymbolTableRecord"), (100, class)]);
            self.all(record);
            number
        });
        let numbers = numbers.collect();
        self.put(0, "ENDTAB");
        numbers
    }

    fn section(&mut self, name: &str, fill: impl FnOnce(&mut Dxf)) {
        self.all(&[(0, "SECTION"), (2, name)]);
        fill(self);
        self.put(0, "ENDSEC");
    }

    fn entity(&mut self, kind: &str, class: &str, space: u32) {
        self.object(kind, space);
        self.all(&[(100, "AcDbEntity"), (8, self.layer), (100, class)]);
    }

    fn path(&mut self, path: &[Drawn], space: u32) {
        let closed = ends(&path[0])[0].dist(ends(&path[path.len() - 1])[1]) < JOIN;
        // A loop with other curves in it begins after one of them, so that none of its pieces is cut in two.
        let first = path.iter().position(|c| c.plain().is_none()).filter(|_| closed).map_or(0, |i| i + 1);
        let path: Vec<&Drawn> = path[first..].iter().chain(&path[..first]).collect();
        let whole = closed && path.iter().all(|c| c.plain().is_some());
        for run in path.chunk_by(|a, b| a.plain().is_some() && b.plain().is_some()) {
            let plain: Vec<Curve> = run.iter().filter_map(|c| c.plain()).collect();
            match (run[0], &plain[..]) {
                (Drawn::Oval(o), _) => self.ellipse(o, space),
                (Drawn::Spline(s), _) => self.spline(s, space),
                (_, [Curve::Line { a, b }]) => {
                    self.entity("LINE", "AcDbLine", space);
                    self.point(10, *a * MM);
                    self.point(11, *b * MM);
                }
                (_, [arc @ Curve::Arc { c, r, start, sweep }]) => {
                    self.entity(if arc.is_circle() { "CIRCLE" } else { "ARC" }, "AcDbCircle", space);
                    self.point(10, *c * MM);
                    self.put(40, real(r * MM));
                    if !arc.is_circle() {
                        // It always turns left.
                        let (from, to) = if *sweep > 0.0 { (*start, start + sweep) } else { (start + sweep, *start) };
                        self.put(100, "AcDbArc");
                        self.put(50, real(from.rem_euclid(TAU).to_degrees()));
                        self.put(51, real(to.rem_euclid(TAU).to_degrees()));
                    }
                }
                _ => self.polyline(&plain, whole, space),
            }
        }
    }

    fn polyline(&mut self, curves: &[Curve], closed: bool, space: u32) {
        self.entity("LWPOLYLINE", "AcDbPolyline", space);
        self.put(90, curves.len() + usize::from(!closed));
        self.put(70, u8::from(closed));
        self.put(43, "0.0");
        let corner = |dxf: &mut Dxf, p: V2| {
            dxf.put(10, real(p.x * MM));
            dxf.put(20, real(p.y * MM));
        };
        for curve in curves {
            corner(self, curve.at(0.0));
            if let Curve::Arc { sweep, .. } = curve {
                self.put(42, real((sweep / 4.0).tan()));
            }
        }
        if !closed {
            corner(self, curves[curves.len() - 1].at(1.0));
        }
    }

    fn ellipse(&mut self, oval: &Oval, space: u32) {
        // Here it always turns left, and its first axis is the longer one.
        let way = oval.minor.signum();
        let (mut major, mut minor, mut start, sweep) =
            (oval.major, oval.minor.abs(), way * oval.start, way * oval.sweep);
        if sweep < 0.0 {
            start += sweep;
        }
        if minor > major.len() {
            (major, minor, start) = (major.unit().left() * minor, major.len(), start - PI / 2.0);
        }
        let whole = sweep.abs() > TAU - 1e-9;
        self.entity("ELLIPSE", "AcDbEllipse", space);
        self.point(10, oval.c * MM);
        self.point(11, major * MM);
        self.all(&[(210, "0.0"), (220, "0.0"), (230, "1.0")]);
        self.put(40, real(minor / major.len()));
        self.put(41, real(if whole { 0.0 } else { start.rem_euclid(TAU) }));
        self.put(42, real(if whole { TAU } else { (start + sweep.abs()).rem_euclid(TAU) }));
    }

    fn spline(&mut self, curve: &NurbsCurve, space: u32) {
        let (rational, last) = (curve.is_rational(), curve.points.len() - 1);
        let closed = curve.points[0].dist(curve.points[last]) < JOIN;
        self.entity("SPLINE", "AcDbSpline", space);
        self.all(&[(210, "0.0"), (220, "0.0"), (230, "1.0")]);
        self.put(70, 8 + u8::from(closed) + 4 * u8::from(rational));
        self.put(71, curve.degree);
        self.put(72, curve.knots.len());
        self.put(73, curve.points.len());
        self.put(74, 0);
        curve.knots.iter().for_each(|k| self.put(40, real(*k)));
        if rational {
            curve.weights.iter().for_each(|w| self.put(41, real(*w)));
        }
        curve.points.iter().for_each(|p| self.point(10, v2(p.x, p.y) * MM));
    }
}

/// The file, in the format of AutoCAD 2000. Fusion reads it, also with splines and ellipses in it.
fn write(layers: &[Layer], low: V2, high: V2) -> String {
    let mut dxf = Dxf { count: Dxf::NORMAL, ..Dxf::default() };
    let (middle, size) = ((low + high) * 0.5, high - low);
    let (x, y) = (real(middle.x), real(middle.y));
    // A window that is twice as wide as it is high, with all of it in view.
    let height = real(1.1 * size.y.max(size.x / 2.0));
    let mut spaces = Vec::new();
    dxf.section("CLASSES", |dxf| {
        for (name, class) in
            [("ACDBDICTIONARYWDFLT", "AcDbDictionaryWithDefault"), ("ACDBPLACEHOLDER", "AcDbPlaceHolder")]
        {
            dxf.all(&[
                (0, "CLASS"),
                (1, name),
                (2, class),
                (3, "ObjectDBX Classes"),
                (90, "0"),
                (280, "0"),
                (281, "0"),
            ]);
        }
    });
    dxf.section("TABLES", |dxf| {
        #[rustfmt::skip]
        dxf.table("VPORT", "AcDbViewportTableRecord", &[&[
            (2, "*Active"), (70, "0"), (10, "0.0"), (20, "0.0"), (11, "1.0"), (21, "1.0"), (12, &x), (22, &y),
            (13, "0.0"), (23, "0.0"), (14, "10.0"), (24, "10.0"), (15, "10.0"), (25, "10.0"),
            (16, "0.0"), (26, "0.0"), (36, "1.0"), (17, "0.0"), (27, "0.0"), (37, "0.0"), (40, &height), (41, "2.0"),
            (42, "50.0"), (43, "0.0"), (44, "0.0"), (50, "0.0"), (51, "0.0"), (71, "0"), (72, "1000"), (73, "1"),
            (74, "3"), (75, "0"), (76, "0"), (77, "0"), (78, "0"),
        ]]);
        // Fusion takes no file with a layer that names no plot style.
        let normal = format!("{:X}", Dxf::NORMAL);
        let line = |name| [(2, name), (70, "0"), (3, ""), (72, "65"), (73, "0"), (40, "0.0")];
        dxf.table(
            "LTYPE",
            "AcDbLinetypeTableRecord",
            &[&line("ByBlock"), &line("ByLayer"), &line("Continuous")],
        );
        let layer = |(name, colour, _): &Layer| [(2, *name), (70, "0"), (62, *colour), (6, "Continuous"), (390, &normal)];
        let records: Vec<[(u32, &str); 5]> = layers.iter().map(layer).collect();
        let records: Vec<&[(u32, &str)]> = records.iter().map(|record| &record[..]).collect();
        dxf.table("LAYER", "AcDbLayerTableRecord", &records);
        #[rustfmt::skip]
        dxf.table("STYLE", "AcDbTextStyleTableRecord", &[&[
            (2, "Standard"), (70, "0"), (40, "0.0"), (41, "1.0"), (50, "0.0"), (71, "0"), (42, "2.5"), (3, "txt"), (4, ""),
        ]]);
        dxf.table("VIEW", "", &[]);
        dxf.table("UCS", "", &[]);
        dxf.table("APPID", "AcDbRegAppTableRecord", &[&[(2, "ACAD"), (70, "0")]]);
        dxf.table("DIMSTYLE", "AcDbDimStyleTableRecord", &[&[(2, "Standard"), (70, "0")]]);
        let space = |name| [(2, name), (340, "0")];
        let both: [&[(u32, &str)]; 2] = [&space("*Model_Space"), &space("*Paper_Space")];
        spaces = dxf.table("BLOCK_RECORD", "AcDbBlockTableRecord", &both);
    });
    dxf.section("BLOCKS", |dxf| {
        for (name, space) in ["*Model_Space", "*Paper_Space"].iter().zip(&spaces) {
            for (kind, class) in [("BLOCK", "AcDbBlockBegin"), ("ENDBLK", "AcDbBlockEnd")] {
                dxf.object(kind, *space);
                dxf.put(100, "AcDbEntity");
                if *name == "*Paper_Space" {
                    dxf.put(67, 1);
                }
                dxf.all(&[(8, "0"), (100, class)]);
                if kind == "BLOCK" {
                    dxf.all(&[(2, name), (70, "0"), (10, "0.0"), (20, "0.0"), (30, "0.0"), (3, name), (1, "")]);
                }
            }
        }
    });
    dxf.section("ENTITIES", |dxf| {
        for (name, _, paths) in layers {
            dxf.layer = name;
            paths.iter().for_each(|path| dxf.path(path, spaces[0]));
        }
    });
    dxf.section("OBJECTS", |dxf| {
        let [groups, styles, normal] = [Dxf::GROUPS, Dxf::STYLES, Dxf::NORMAL].map(|n| format!("{n:X}"));
        dxf.numbered(Dxf::ROOT, "DICTIONARY", 0);
        dxf.all(&[(100, "AcDbDictionary"), (281, "1")]);
        dxf.all(&[(3, "ACAD_GROUP"), (350, &groups), (3, "ACAD_PLOTSTYLENAME"), (350, &styles)]);
        dxf.numbered(Dxf::GROUPS, "DICTIONARY", Dxf::ROOT);
        dxf.all(&[(100, "AcDbDictionary"), (281, "1")]);
        dxf.numbered(Dxf::STYLES, "ACDBDICTIONARYWDFLT", Dxf::ROOT);
        dxf.all(&[(100, "AcDbDictionary"), (281, "1"), (3, "Normal"), (350, &normal)]);
        dxf.all(&[(100, "AcDbDictionaryWithDefault"), (340, &normal)]);
        dxf.numbered(Dxf::NORMAL, "ACDBPLACEHOLDER", Dxf::STYLES);
    });
    dxf.put(0, "EOF");
    // It says at the top which number is free, and that is known now.
    let mut head = Dxf::default();
    head.section("HEADER", |head| {
        head.all(&[(9, "$ACADVER"), (1, "AC1015"), (9, "$HANDSEED")]);
        head.put(5, format!("{:X}", dxf.count + 1));
        // Millimetres, and metric patterns.
        head.all(&[(9, "$INSUNITS"), (70, "4"), (9, "$MEASUREMENT"), (70, "1"), (9, "$EXTMIN")]);
        head.point(10, low);
        head.put(9, "$EXTMAX");
        head.point(10, high);
    });
    head.out + &dxf.out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::Headless;
    use crate::tests::{built, open};

    use super::*;

    /// An entity: what it is, and its codes with their values.
    struct Part(String, Vec<(u32, String)>);

    impl Part {
        fn all(&self, code: u32) -> Vec<f64> {
            self.1.iter().filter(|(c, _)| *c == code).map(|(_, v)| v.parse().unwrap()).collect()
        }

        fn points(&self, code: u32) -> Vec<V2> {
            self.all(code).into_iter().zip(self.all(code + 10)).map(|(x, y)| v2(x, y)).collect()
        }

        fn is(&self, code: u32, want: &[f64]) {
            let got = self.all(code);
            let near = got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9);
            assert!(near, "{} {code}: {got:?} is not {want:?}", self.0);
        }
    }

    /// The parts of a file that begin with a 0, and which of them are drawn.
    fn read(file: &[u8]) -> (Vec<Part>, Vec<Part>) {
        let text = std::str::from_utf8(file).unwrap();
        let lines: Vec<&str> = text.strip_suffix("\r\n").unwrap().split("\r\n").collect();
        let (mut rest, mut drawn, mut inside) = (Vec::<Part>::new(), Vec::<Part>::new(), false);
        for pair in lines.chunks(2) {
            let (code, value) = (pair[0].trim().parse().unwrap(), pair[1].to_owned());
            if code == 0 {
                inside &= value != "ENDSEC";
                (if inside { &mut drawn } else { &mut rest }).push(Part(value, Vec::new()));
            } else {
                inside |= (code, value.as_str()) == (2, "ENTITIES");
                if inside && drawn.is_empty() {
                    continue;
                }
                (if inside { &mut drawn } else { &mut rest }).last_mut().unwrap().1.push((code, value));
            }
        }
        (rest, drawn)
    }

    fn of(host: &Arc<Headless>, what: &str, view: Option<&str>) -> Got<(Vec<Part>, Json)> {
        let mut state = host.state().clone();
        let doc = &state.model.doc;
        let sketch = doc.timeline.iter().find(|f| f.name == what).map(|f| Obj::Sketch(f.id.clone()));
        let body = doc.bodies.iter().find(|(_, name)| *name == what);
        let body = body.map(|(id, _)| Obj::Body(crate::brep::no_path(), id.as_str().into()));
        let (file, about) = state.dxf(&sketch.or(body).expect("it is there"), view)?;
        Ok((read(&file).1, about))
    }

    /// The area within a closed polyline, from its corners and bulges alone. Below zero if it turns right.
    fn area(line: &Part) -> f64 {
        assert_eq!(line.all(70), [1.0], "closed");
        let corners = corners(line);
        let next = corners.iter().cycle().skip(1);
        let part = |((p, bulge), (q, _)): (&(V2, f64), &(V2, f64))| {
            let turn = 4.0 * bulge.atan();
            let r = p.dist(*q) / 2.0 / (turn / 2.0).sin().abs().max(f64::MIN_POSITIVE);
            p.cross(*q) / 2.0 + if turn == 0.0 { 0.0 } else { r * r * (turn - turn.sin()) / 2.0 }
        };
        corners.iter().zip(next).map(part).sum()
    }

    /// Where the pieces of an entity begin, are halfway and end, from its codes alone.
    fn traced(part: &Part) -> Vec<[V2; 3]> {
        let one = |code| part.all(code)[0];
        let round = |major: V2, ratio: f64, from: f64, to: f64| {
            let sweep = if to > from { to - from } else { to - from + TAU };
            let c = part.points(10)[0];
            vec![[0.0, 0.5, 1.0].map(|t| {
                let (sin, cos) = (from + sweep * t).sin_cos();
                c + major * cos + major.left() * (ratio * sin)
            })]
        };
        match part.0.as_str() {
            "LINE" => {
                let (a, b) = (part.points(10)[0], part.points(11)[0]);
                vec![[a, (a + b) * 0.5, b]]
            }
            "CIRCLE" => round(v2(one(40), 0.0), 1.0, 0.0, TAU),
            "ARC" => round(v2(one(40), 0.0), 1.0, one(50).to_radians(), one(51).to_radians()),
            "ELLIPSE" => {
                part.is(230, &[1.0]);
                assert!(one(40) <= 1.0, "its first axis is the longer one");
                round(part.points(11)[0], one(40), one(41), one(42))
            }
            "SPLINE" => {
                let points: Vec<V3> = part.points(10).iter().map(|p| v3(p.x, p.y, 0.0)).collect();
                let weights = if one(70) as u32 & 4 == 0 { vec![1.0; points.len()] } else { part.all(41) };
                let counts = [part.all(40).len(), points.len(), weights.len()].map(|n| n as f64);
                assert_eq!(counts, [one(72), one(73), one(73)]);
                let curve = NurbsCurve::new(one(71) as usize, part.all(40), points, weights).unwrap();
                vec![[0.0, 0.5, 1.0].map(|t| v2(curve.at(t).x, curve.at(t).y))]
            }
            "LWPOLYLINE" => {
                let (corners, mut bulges) = (corners(part), Vec::new());
                let next = corners.iter().cycle().skip(1);
                for ((p, bulge), (q, _)) in corners.iter().zip(next) {
                    bulges.push([*p, (*p + *q) * 0.5 - (*q - *p).left() * (bulge / 2.0), *q]);
                }
                bulges.truncate(corners.len() - usize::from(one(70) == 0.0));
                bulges
            }
            other => panic!("{other} is not drawn"),
        }
    }

    fn corners(line: &Part) -> Vec<(V2, f64)> {
        let mut corners: Vec<(V2, f64)> = Vec::new();
        for (code, value) in &line.1 {
            let value = value.parse().unwrap_or(0.0);
            match code {
                10 => corners.push((v2(value, 0.0), 0.0)),
                20 => corners.last_mut().unwrap().0.y = value,
                42 => corners.last_mut().unwrap().1 = value,
                _ => {}
            }
        }
        assert_eq!(line.all(90), [corners.len() as f64]);
        corners
    }

    /// A plate that is not the same from behind: an L with a round corner, a slot and a hole.
    const PLATE: &str = "const s = sketch(); s.name = 'outline'
        const run = (...list) => { let last; for (const [x, y] of list) last = last === undefined ? point(x, y, 0) : line(s, last, point(x, y, 0)).endSketchPoint; return last }
        const from = line(s, point(0, 0, 0), point(6, 0, 0)), a = line(s, from.endSketchPoint, point(6, 2, 0)), b = line(s, a.endSketchPoint, point(3, 2, 0)), c = line(s, b.endSketchPoint, point(3, 3, 0))
        const corner = turning(s, point(2, 3, 0), c.endSketchPoint, Math.PI / 2), d = line(s, corner.endSketchPoint, point(0, 4, 0)); line(s, d.endSketchPoint, from.startSketchPoint)
        const e = line(s, point(1, 1, 0), point(2, 1, 0)), f = line(s, point(2, 1.6, 0), point(1, 1.6, 0))
        turning(s, point(2, 1.3, 0), e.endSketchPoint, Math.PI); turning(s, point(1, 1.3, 0), f.endSketchPoint, Math.PI)
        circle(s, 5, 1, 0.4); line(s, point(0, 0, 0), point(6, 4, 0)).isConstruction = true
        extrude(s.profiles.toArray().sort((a, b) => area(b) - area(a))[0], 0.8).bodies.item(0).name = 'plate'";

    #[test]
    fn a_plate_is_drawn_as_it_is_seen_from_outside() {
        let host = open();
        built(&host, PLATE);
        for (view, way) in [(None, 1.0), (Some("top"), 1.0), (Some("bottom"), -1.0)] {
            let (drawn, about) = of(&host, "plate", view).unwrap();
            let kinds: Vec<&str> = drawn.iter().map(|e| e.0.as_str()).collect();
            assert_eq!(kinds, ["LWPOLYLINE", "LWPOLYLINE", "CIRCLE"]);
            // From below, left and right change places.
            drawn[2].is(10, &[way * 50.0]);
            drawn[2].is(20, &[10.0]);
            drawn[2].is(40, &[4.0]);
            let (outer, slot) = (area(&drawn[0]), area(&drawn[1]));
            assert!(
                (outer - (1700.0 + 25.0 * PI)).abs() < 1e-9 && (slot + 60.0 + 9.0 * PI).abs() < 1e-9,
                "{outer} {slot}"
            );
            assert_eq!(about["size_mm"], json!([60.0, 40.0]));
            assert_eq!(about["view"], view.unwrap_or("top"));
            let whole = (outer + slot - 16.0 * PI) / 100.0;
            assert!((about["area_cm2"].as_f64().unwrap() - whole).abs() < 1e-6);
        }
        let (drawn, _) = of(&host, "plate", Some("right")).unwrap();
        assert_eq!(drawn.len(), 1);
        assert!((area(&drawn[0]) - 160.0).abs() < 1e-9);
        // The sketch has the same, without its construction line.
        let (drawn, about) = of(&host, "outline", None).unwrap();
        assert_eq!((drawn.len(), &about["size_mm"]), (3, &json!([60.0, 40.0])));
        assert!((area(&drawn[0]).abs() - 1700.0 - 25.0 * PI).abs() < 1e-9);
    }

    #[test]
    fn a_face_is_only_chosen_when_it_is_clear() {
        let host = open();
        built(
            &host,
            "box(0, 0, 2, 2, 2).bodies.item(0).name = 'cube'
            const step = box(5, 0, 9, 4, 1).bodies.item(0); step.name = 'step'
            const s = root.sketches.add(flat(step, 'z', true)); circle(s, 6, 1, 0.5); extrude(smallest(s), -0.5, CUT)
            const t = root.sketches.add(flat(step, 'z', false)); circle(t, t.modelToSketchSpace(point(8, 3, 0)).x, t.modelToSketchSpace(point(8, 3, 0)).y, 0.5)
            extrude(smallest(t), -0.5, CUT)
            const b = sketch(); circle(b, 20, 0, 1); line(b, point(20, -1, 0), point(20, 1, 0))
            root.features.revolveFeatures.add((() => { const i = root.features.revolveFeatures.createInput(prof(b), b.sketchCurves.sketchLines.item(0), NEW); i.setAngleExtent(false, value('360 deg')); return i })()).bodies.item(0).name = 'ball'",
        );
        let fails = |what, view| of(&host, what, view).map(|_| ()).unwrap_err().message;
        let cube = fails("cube", None);
        assert!(cube.starts_with("6 flat faces are the largest: ") && cube.contains("top"), "{cube}");
        assert_eq!(of(&host, "cube", Some("left")).unwrap().1["size_mm"], json!([20.0, 20.0]));
        // Both sides of this one are as large, but not the same.
        assert!(fails("step", None).starts_with("2 flat faces are the largest: "));
        assert_eq!(fails("ball", None), "The body has no flat face.");
        assert_eq!(fails("ball", Some("top")), "The body has no flat face that looks to the top.");
        built(
            &host,
            "const pads = box(30, 0, 39, 3, 1).bodies.item(0); pads.name = 'pads'; box(31, 1, 33, 2, 2, JOIN); box(35, 1, 37, 2, 2, JOIN); box(34, 0, 34.5, 3, 3, JOIN); box(30, 0, 30.1, 3, 1, CUT)
            const s = sketch(XZ), at = (x, z) => { const p = s.modelToSketchSpace(point(x, 0, z)); return point(p.x, p.y, 0) }
            const a = line(s, at(50, 0), at(52, 9)), b = line(s, a.endSketchPoint, at(54, 0)); line(s, b.endSketchPoint, a.startSketchPoint); extrude(prof(s), 9).bodies.item(0).name = 'roof'
            const e = sketch(); e.name = 'empty'; line(e, point(0, 0, 0), point(1, 1, 0)).isConstruction = true",
        );
        // The floor on one side of the wall is the largest. That on the other side, the wall and two pads look up too.
        let floor = of(&host, "pads", Some("top")).unwrap().1;
        assert_eq!((&floor["size_mm"], &floor["other_faces_that_way"]), (&json!([45.0, 30.0]), &json!(4)));
        let error = of(&host, "roof", None).map(|_| ()).unwrap_err();
        assert_eq!(error.message, "2 flat faces are the largest, all of them slanted.");
        assert!(error.hint.unwrap().starts_with("Start a sketch on"));
        assert_eq!(fails("empty", None), "The sketch has no curves but construction ones.");
    }

    #[test]
    fn a_slanted_cut_has_a_real_ellipse() {
        let host = open();
        built(
            &host,
            "rod(1, 2, 1, 5).bodies.item(0).name = 'rod'
            const s = sketch(XZ), at = (x, z) => { const p = s.modelToSketchSpace(point(x, 0, z)); return point(p.x, p.y, 0) }
            const a = line(s, at(-1, 3), at(4, 5)), b = line(s, a.endSketchPoint, at(4, 9)), c = line(s, b.endSketchPoint, at(-1, 9)); line(s, c.endSketchPoint, a.startSketchPoint)
            const i = root.features.extrudeFeatures.createInput(prof(s), CUT); i.setSymmetricExtent(value(20), true); root.features.extrudeFeatures.add(i)",
        );
        let (drawn, about) = of(&host, "rod", None).unwrap();
        assert_eq!((drawn.len(), drawn[0].0.as_str(), about.get("view")), (1, "ELLIPSE", None));
        let long = 10.0 * f64::hypot(5.0, 2.0) / 5.0;
        assert!((drawn[0].points(11)[0].len() - long).abs() < 1e-9);
        drawn[0].is(40, &[10.0 / long]);
        drawn[0].is(41, &[0.0]);
        drawn[0].is(42, &[TAU]);
        assert_eq!(about["size_mm"], json!([20.0, (2e6 * long).round() / 1e6]));
        assert_eq!(about["normal"], json!([-0.371391, 0.0, 0.928477]));
    }

    #[test]
    fn half_an_ellipse_is_the_half_that_is_there() {
        // What is left of a rod below a slanted cut or above it, and on either side of its middle.
        for (keep, side) in [(9, 3), (9, 1), (-9, 3), (-9, 1)] {
            let host = open();
            built(
                &host,
                &format!(
                    "rod(1, 2, 1, 10).bodies.item(0).name = 'rod'
                    const s = sketch(XZ), at = (x, z) => {{ const p = s.modelToSketchSpace(point(x, 0, z)); return point(p.x, p.y, 0) }}
                    const a = line(s, at(-1, 3), at(4, 5)), b = line(s, a.endSketchPoint, at(4, 5 + 2 * {keep})), c = line(s, b.endSketchPoint, at(-1, 3 + 2 * {keep})); line(s, c.endSketchPoint, a.startSketchPoint)
                    const i = root.features.extrudeFeatures.createInput(prof(s), CUT); i.setSymmetricExtent(value(20), true); root.features.extrudeFeatures.add(i)
                    box(-1, {side} - 1.2, 3, {side} + 1.2, 10, CUT)"
                ),
            );
            let mut state = host.state().clone();
            let id = state.model.doc.bodies.keys().next().unwrap().clone();
            let brep = state.site(&crate::brep::no_path(), &id).unwrap().brep;
            let f = (0..brep.faces.len()).find(|&f| brep.surface(f).is_plane() && side_of(&brep, f).is_none()).unwrap();
            let plane = seen(outward(&brep, f));
            let paths = outline(&brep, f, &plane).unwrap();
            let there: Vec<[V2; 3]> = drawn(&paths).iter().flat_map(traced).collect();
            assert_eq!(there.len(), 2);
            for (e, _) in brep.faces[f].loops.iter().flatten() {
                let edge = &brep.edges[*e as usize];
                let at = plane.flat(edge.middle()) * MM;
                // The middle of an edge that no formula tells is only near.
                assert!(there.iter().any(|t| t[1].dist(at) < 0.2), "{at:?} is not in {there:?}");
            }
        }
    }

    fn side_of(brep: &Brep, f: usize) -> Option<&'static str> {
        side(outward(brep, f)).map(|(name, _)| name)
    }

    /// What a file with these in it draws.
    fn drawn(paths: &[Path]) -> Vec<Part> {
        read(write(&[("0", "7", paths.to_vec())], v2(0.0, 0.0), v2(1.0, 1.0)).as_bytes()).1
    }

    #[test]
    fn every_curve_runs_where_it_did() {
        let oval = |major, minor, start, sweep| Drawn::Oval(Oval { c: v2(1.0, 2.0), major, minor, start, sweep });
        let arc = |sweep| Drawn::from(Curve::Arc { c: v2(3.0, -1.0), r: 2.0, start: 5.5, sweep });
        let points = |list: &[(f64, f64)]| -> Vec<V3> { list.iter().map(|(x, y)| v3(*x, *y, 0.0)).collect() };
        let spline = |degree, knots: &[f64], list: &[(f64, f64)], weights: &[f64]| {
            Drawn::Spline(NurbsCurve::new(degree, knots.to_vec(), points(list), weights.to_vec()).unwrap())
        };
        let bend = [0.0, 0.0, 0.0, 0.3, 1.0, 1.0, 1.0];
        let half = std::f64::consts::FRAC_1_SQRT_2;
        for (name, curve, kind) in [
            ("a line", Curve::Line { a: v2(1.0, 2.0), b: v2(-3.0, 0.5) }.into(), "LINE"),
            ("an arc", arc(2.0), "ARC"),
            ("an arc to the right", arc(-2.0), "ARC"),
            ("more than half", arc(-4.0), "ARC"),
            ("an ellipse", oval(v2(2.0, 1.0), 1.5, 0.4, 2.0), "ELLIPSE"),
            ("to the right", oval(v2(2.0, 1.0), -1.5, 0.4, 2.0), "ELLIPSE"),
            ("its first axis the shorter one", oval(v2(0.5, 1.0), 3.0, 6.0, 1.0), "ELLIPSE"),
            ("both, and backwards", oval(v2(0.5, 1.0), -3.0, 1.0, -4.0), "ELLIPSE"),
            ("a spline", spline(2, &bend, &[(0.0, 0.0), (1.0, 2.0), (3.0, 1.0), (4.0, 4.0)], &[1.0; 4]), "SPLINE"),
            (
                "a rational one",
                spline(2, &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0], &[(1.0, 0.0), (1.0, 1.0), (0.0, 1.0)], &[1.0, half, 1.0]),
                "SPLINE",
            ),
        ] {
            let there = [0.0, 0.5, 1.0].map(|t| curve.at(t) * MM);
            let behind = backwards(curve.clone());
            assert!([0.0, 0.3, 1.0].iter().all(|t| behind.at(*t).dist(curve.at(1.0 - t)) < 1e-12), "{name}");
            for one in [curve, behind] {
                let file = drawn(&[vec![one]]);
                assert_eq!((file.len(), file[0].0.as_str()), (1, kind), "{name}");
                let mut got = traced(&file[0])[0];
                if got[0].dist(there[0]) > 1e-9 {
                    got.reverse();
                }
                assert!(got.iter().zip(&there).all(|(p, q)| p.dist(*q) < 1e-9), "{name}: {got:?} is not {there:?}");
            }
        }
        for (last, flag) in [((0.0, 0.0), 9.0), ((4.0, 4.0), 8.0)] {
            let one = spline(2, &bend, &[(0.0, 0.0), (1.0, 2.0), (3.0, 1.0), last], &[1.0; 4]);
            drawn(&[vec![one]])[0].is(70, &[flag]);
        }
    }

    #[test]
    fn a_sketch_is_cut_once_and_in_one_go() {
        let host = open();
        built(
            &host,
            // A plate with a cut corner. One line and the arc were drawn against the way of the others.
            "const s = sketch(); s.name = 'loop'
            const a = line(s, point(0, 0, 0), point(6, 0, 0)), b = line(s, point(6, 3, 0), a.endSketchPoint), arc = turning(s, point(6, 4, 0), point(5, 4, 0), Math.PI / 2)
            const c = line(s, arc.startSketchPoint, point(0, 4, 0)); line(s, a.startSketchPoint, c.endSketchPoint); b.startSketchPoint.merge(arc.endSketchPoint)
            const t = sketch(); t.name = 'twice'; rect(t, 0, 0, 6, 4); rect(t, 6, 0, 0, 4)
            line(t, point(1, 0, 0), point(9, 0, 0)); circle(t, 3, 2, 1); turning(t, point(3, 2, 0), point(4, 2, 0), 1)
            const u = sketch(); u.name = 'arcs'; turning(u, point(0, 0, 0), point(1, 0, 0), 2); turning(u, point(0, 0, 0), point(0, 1, 0), 2)
            const K = u.sketchCurves.sketchControlPointSplines, w = [[5, 0], [6, 2], [8, 0]].map(([x, y]) => point(x, y, 0)); for (const l of [...K.add(w, 3).controlFrameLines, ...K.add(w, 3).controlFrameLines]) l.isConstruction = true",
        );
        let (one, _) = of(&host, "loop", None).unwrap();
        assert_eq!((one.len(), one[0].all(90)), (1, vec![5.0]));
        assert!((area(&one[0]).abs() - 2400.0 + 25.0 * PI).abs() < 1e-9, "{}", area(&one[0]));
        let (twice, _) = of(&host, "twice", None).unwrap();
        let length = |parts: &[Part]| -> f64 {
            let turn = |[p, m, q]: [V2; 3]| if p.dist(q) < 1e-9 { TAU * p.dist(m) / 2.0 } else { p.dist(q) };
            parts.iter().flat_map(traced).map(turn).sum()
        };
        assert!((length(&twice) - 200.0 - 30.0 - 20.0 * PI).abs() < 1e-9, "{}", length(&twice));
        let (arcs, _) = of(&host, "arcs", None).unwrap();
        let kinds: Vec<&str> = arcs.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(kinds, ["LWPOLYLINE", "SPLINE"]);
        let turned: f64 = arcs[0].all(42).iter().map(|b| 4.0 * b.atan()).sum();
        assert!((turned.abs() - 2.0 - PI / 2.0).abs() < 1e-9, "{turned}");
    }

    #[test]
    fn a_spline_that_lies_on_something_for_a_part_is_refused() {
        let host = open();
        built(
            &host,
            "const over = (name, draw) => { const s = sketch(); s.name = name; draw(s, (...x) => s.sketchCurves.sketchFittedSplines.add(collection(x.map((x) => point(x, 0, 0))))) }
            over('longer', (s, spline) => { line(s, point(0, 0, 0), point(3, 0, 0)); spline(0, 2, 5) })
            over('shorter', (s, spline) => { spline(0, 2, 5); line(s, point(0, 0, 0), point(3, 0, 0)) })
            over('beside', (s, spline) => { line(s, point(0, 0, 0), point(3, 0, 0)); spline(3, 4, 5) })",
        );
        assert_eq!(of(&host, "longer", None).err().map(|e| e.code), Some("NEEDS_FUSION"));
        assert_eq!(["shorter", "beside"].map(|name| of(&host, name, None).unwrap().0.len()), [1, 2]);
    }

    #[test]
    fn either_side_of_a_plate_is_the_same_however_it_was_cut() {
        let through = "const h = root.features.holeFeatures, i = h.createSimpleInput(value('10 mm')), s = root.sketches.add(flat(body(), 'z', true))
            const at = s.modelToSketchSpace(point(2, 2, 0.5)); i.setPositionBySketchPoint(s.sketchPoints.add(point(at.x, at.y, 0))); i.setAllExtent(F.ExtentDirections.PositiveExtentDirection); h.add(i)";
        for (name, plate) in [
            ("a cut", "box(0, 0, 6, 4, 0.5); rod(2, 2, 0.5, 1, CUT)"),
            (
                "a cut from above",
                "box(0, 0, 6, 4, 0.5); const s = root.sketches.add(flat(body(), 'z', true)); circle(s, 2, 2, 0.5); extrude(smallest(s), -0.5, CUT)",
            ),
            ("a hole", &format!("box(0, 0, 6, 4, 0.5); {through}")),
            ("a disc with a bore", "rod(2, 2, 3, 0.5); rod(2, 2, 0.5, 9, CUT)"),
        ] {
            let host = open();
            built(&host, &format!("{plate}; body().name = 'plate'"));
            let (parts, about) = of(&host, "plate", None).unwrap_or_else(|e| panic!("{name}: {}", e.message));
            assert_eq!((about["view"].as_str(), parts.len()), (Some("top"), 2), "{name}");
            assert_eq!(parts[1].points(10), [v2(20.0, 20.0)], "{name}");
        }
    }

    #[test]
    fn a_curve_that_is_not_known_exactly_is_refused() {
        let host = open();
        built(
            &host,
            "const s = sketch(XZ); circle(s, 3, 0, 1)
            const i = root.features.revolveFeatures.createInput(prof(s), root.zConstructionAxis, NEW); i.setAngleExtent(false, value('360 deg'))
            root.features.revolveFeatures.add(i).bodies.item(0).name = 'ring'; box(2.5, -9, 9, 9, 9, CUT); box(2.5, -9, 9, 9, -9, CUT)",
        );
        let error = of(&host, "ring", None).map(|_| ()).unwrap_err();
        assert_eq!(error.code, "NEEDS_FUSION", "{}", error.message);
        // A sketch there has not got that edge either, and says so.
        built(
            &host,
            "const t = root.sketches.add(body().faces.toArray().find(isPlane)); t.name = 'on'; circle(t, 2.5, 0, 0.1)",
        );
        let error = of(&host, "on", None).map(|_| ()).unwrap_err();
        assert_eq!(error.code, "NEEDS_FUSION");
        assert!(error.message.ends_with("They are at (25.000, 0.000, -8.660) mm."), "{}", error.message);
    }

    #[test]
    fn curves_stay_what_they_are() {
        let host = open();
        // A loop of two lines, an arc, half an ellipse and a spline, and a second way across it.
        built(
            &host,
            "const s = sketch(), K = s.sketchCurves; s.name = 'mixed'
            const a = line(s, point(0, 0, 0), point(4, 0, 0)), b = line(s, a.endSketchPoint, point(4, 2, 0)), arc = turning(s, point(3, 2, 0), b.endSketchPoint, Math.PI / 2)
            const free = K.sketchControlPointSplines.add([arc.endSketchPoint, point(2, 5, 0), point(1, 1, 0), point(0, 3, 0)], 3)
            line(s, free.endSketchPoint, a.startSketchPoint)
            const t = sketch(); t.name = 'oval'
            t.sketchCurves.sketchEllipticalArcs.addByAngle(point(1, 2, 0), vector(1, 0, 0), vector(0, 3, 0), 0, Math.PI / 2)
            const u = sketch(); u.name = 'three'; const m = line(u, point(0, 0, 0), point(1, 0, 0)); line(u, m.endSketchPoint, point(2, 1, 0)); line(u, m.endSketchPoint, point(2, -1, 0))",
        );
        let (drawn, _) = of(&host, "mixed", None).unwrap();
        let kinds: Vec<&str> = drawn.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(kinds, ["LWPOLYLINE", "SPLINE"]);
        // The line after the spline and the three before it are one, that is not closed.
        drawn[0].is(70, &[0.0]);
        drawn[0].is(90, &[5.0]);
        drawn[0].is(42, &[(PI / 8.0).tan()]);
        assert_eq!(drawn[1].points(10), [v2(30.0, 30.0), v2(20.0, 50.0), v2(10.0, 10.0), v2(0.0, 30.0)]);
        drawn[1].is(40, &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]);
        drawn[1].is(71, &[3.0]);

        // The longer axis comes first, so its angles are a quarter turn less.
        let (drawn, _) = of(&host, "oval", None).unwrap();
        let (oval, major) = (&drawn[0], drawn[0].points(11)[0]);
        oval.is(40, &[1.0 / 3.0]);
        let at = |angle: f64| oval.points(10)[0] + major * angle.cos() + major.left() * (angle.sin() / 3.0);
        assert!(at(oval.all(41)[0]).dist(v2(20.0, 20.0)) < 1e-9, "it begins where the short axis ends");
        assert!(at(oval.all(42)[0]).dist(v2(10.0, 50.0)) < 1e-9);

        // Three lines from one point are none of them the next of another.
        let (drawn, _) = of(&host, "three", None).unwrap();
        assert!(drawn.len() == 3 && drawn.iter().all(|e| e.0 == "LINE"));
    }

    #[test]
    fn everything_in_the_file_has_a_number_of_its_own() {
        let host = open();
        built(&host, PLATE);
        let mut state = host.state().clone();
        let id = state.model.doc.bodies.keys().next().unwrap().as_str().into();
        let (file, _) = state.dxf(&Obj::Body(crate::brep::no_path(), id), None).unwrap();
        let (rest, drawn) = read(&file);
        // Fusion takes no file without the first of these. The others say what is in it, and how large.
        let layer = rest.iter().find(|e| e.0 == "LAYER").unwrap();
        let style = layer.1.iter().find(|(code, _)| *code == 390).map(|(_, v)| v.clone()).unwrap();
        assert!(rest.iter().any(|e| e.0 == "ACDBPLACEHOLDER" && e.1.contains(&(5, style.clone()))));
        let numbers = |name: &str| -> Vec<f64> {
            let at = rest[0].1.iter().position(|(_, v)| v == name).unwrap();
            rest[0].1[at + 1..at + 3].iter().map(|(_, v)| v.parse().unwrap_or(0.0)).collect()
        };
        assert_eq!(numbers("$INSUNITS")[0], 4.0);
        assert_eq!((numbers("$EXTMIN"), numbers("$EXTMAX")), (vec![0.0, 0.0], vec![60.0, 40.0]));
        let named = |e: &Part, codes: [u32; 2]| e.1.iter().find(|(c, _)| codes.contains(c)).map(|(_, v)| v.clone());
        let parts = || rest.iter().chain(&drawn).filter(|e| e.0 != "SECTION");
        let mut numbers: Vec<String> = parts().filter_map(|e| named(e, [5, 105])).collect();
        assert!(parts().filter_map(|e| named(e, [330, 330])).all(|owner| owner == "0" || numbers.contains(&owner)));
        let free = u32::from_str_radix(&rest[0].1.iter().find(|(c, _)| *c == 5).unwrap().1, 16).unwrap();
        assert!(numbers.iter().all(|n| u32::from_str_radix(n, 16).unwrap() < free));
        let count = numbers.len();
        numbers.sort();
        numbers.dedup();
        assert_eq!(numbers.len(), count);
    }
}
