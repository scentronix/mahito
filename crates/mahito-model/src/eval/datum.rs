//! Works out construction planes, axes and points. What each comes to was measured in Fusion, down to the
//! way it looks: angles are taken from that, and a sketch gets its axes by it. A plane has the direction
//! Fusion gives it as x, an axis runs along z, and a point only has a place.

use std::f64::consts::TAU;

use super::*;
use crate::datum::{By, Datum, PointRef, VertexRef};
use crate::place::plane_of;

/// Directions that differ by less than this are the same, and lines meet that are this near.
const NEAR: f64 = 1e-6;

/// A cylinder or cone, with the axis pointing the way it does in Fusion.
struct Round {
    o: V3,
    axis: V3,
    surface: Surface,
    /// From the axis to where Fusion begins to count angles. Zero if nobody has looked where that is.
    zero: V3,
    /// Whether it looks inwards.
    bore: bool,
}

fn plane(o: V3, n: V3, x: V3) -> Frame {
    Frame { o, x, y: n.cross(x), z: n }
}

/// For planes that nothing gives an x axis: level.
fn level(o: V3, n: V3) -> Frame {
    let x = V3::Z.cross(n);
    plane(o, n, if x.len() < NEAR { V3::Y.cross(n) } else { x }.unit())
}

fn parallel(a: V3, b: V3) -> bool {
    a.cross(b).len() < NEAR
}

/// The way a plane about a round face looks at no angle: as X, Y or Z, whichever the axis goes along least. If
/// two are as good and the axis is square to both, it is the last of them. If it is not, the last bit decides.
fn beside(axis: V3) -> Option<V3> {
    let ways = [V3::Z, V3::Y, V3::X].map(|way| (way.dot(axis).abs(), way));
    let least = ways.iter().fold(1.0, |least: f64, (along, _)| least.min(*along));
    let mut best = ways.into_iter().filter(|(along, _)| along - least < NEAR).map(|(_, way)| way);
    let way = best.next()?;
    let sure = least < NEAR || best.next().is_none();
    sure.then(|| (way - axis * axis.dot(way)).unit())
}

/// An origin plane as Fusion has it: its x is the axis that comes after the one it looks along.
pub fn origin_seat(name: &str) -> Option<Frame> {
    let n = origin_plane(name)?.z;
    Some(plane(V3::ZERO, n, v3(n.z, n.x, n.y)))
}

/// Where a line goes through a plane.
fn through((o, d): (V3, V3), plane: &Frame) -> Result<V3> {
    let slant = d.dot(plane.z);
    if slant.abs() < NEAR {
        return Err(ModelError::model("The line is parallel to the plane, so it does not go through it."));
    }
    Ok(o + d * ((plane.o - o).dot(plane.z) / slant))
}

/// The line two planes cross in, along the one's normal across the other's.
fn crossing(one: &Frame, two: &Frame) -> Result<(V3, V3)> {
    let d = one.z.cross(two.z);
    if d.len() < NEAR {
        return Err(ModelError::model("The two planes are parallel, so they do not cross."));
    }
    let (a, b) = (one.z.dot(one.o), two.z.dot(two.o));
    Ok(((two.z.cross(d) * a + d.cross(one.z) * b) * (1.0 / d.dot(d)), d.unit()))
}

/// Which way the axis of a cylinder or a cone points in Fusion, if that is known.
pub fn axis_way(model: &Model, brep: &Brep, f: usize) -> Option<V3> {
    let doc = &model.doc;
    let chamfer = || chamfer_way(model, brep, f).filter(|_| !model.was_unfolded(&brep.solid));
    swept_way(model, brep, f).or_else(chamfer).or_else(|| {
        let label = &brep.solid.faces[brep.faces[f].source as usize].label;
        let What::Loft(loft) = &doc.feature(label.split(':').next()?)?.what else { return None };
        // Not of a copy.
        let known = is_plain(loft) && label.contains(":side:") && !label.contains('#');
        match *brep.surface(f) {
            Surface::Cylinder { axis, .. } if known => Some(axis),
            Surface::Cone { axis, .. } if known => Some(-axis), // To its narrower end.
            _ => None,
        }
    })
}

/// That of a chamfer all the way round an end of a hole or of a rod. It looks out of the end of a hole, and has the
/// way of the rod, but where that goes down from its sketch it looks out of the end on the sketch.
fn chamfer_way(model: &Model, brep: &Brep, f: usize) -> Option<V3> {
    let made = |f: usize| {
        let face = &brep.solid.faces[brep.faces[f].source as usize];
        let id = face.label.split(':').next()?;
        Some((face, id, &model.doc.feature(id).filter(|_| !face.label.contains('#'))?.what))
    };
    let (Surface::Cone { .. }, (_, _, What::Chamfer(_))) = (brep.surface(f), made(f)?) else { return None };
    let next: Vec<usize> = brep.faces[f]
        .loops
        .iter()
        .flatten()
        .filter(|(e, _)| brep.edges[*e as usize].closed())
        .flat_map(|(e, _)| brep.edges[*e as usize].faces.map(|n| n as usize))
        .filter(|n| *n != f)
        .collect();
    let [one, two] = next[..] else { return None };
    let (flat, wall) = if brep.surface(one).is_plane() { (one, two) } else { (two, one) };
    let (Surface::Plane { .. }, Surface::Cylinder { .. }) = (brep.surface(flat), brep.surface(wall)) else {
        return None;
    };
    let ((end, ended, _), (wall, id, what)) = (made(flat)?, made(wall)?);
    let out = brep.normal(flat, brep.faces[flat].inside);
    let run = Some(wall.run).filter(|run| *run != V3::ZERO);
    match what {
        What::Extrude(e) if e.is_late() => None,
        What::Revolve(r) if r.is_late() => None,
        What::Hole(_) | What::Extrude(Extrude { operation: Operation::Cut, .. }) if wall.flip && ended != id => {
            Some(out)
        }
        What::Extrude(Extrude { operation: Operation::New, extent: Extent::Distance { distance, .. }, .. })
            if !wall.flip && ended == id =>
        {
            let below = model.quantity_value(distance) < 0.0 && end.label.ends_with(":start");
            if below { Some(out) } else { run }
        }
        What::Revolve(Revolve { operation: Operation::New, .. }) if !wall.flip && ended == id => run,
        _ => None,
    }
}

/// Whether a loft just goes from one section to another, in a body of its own.
pub(super) fn is_plain(loft: &Loft) -> bool {
    let bare = |s: &Section| s.end.is_none() && !matches!(s.through, Through::Point(_));
    loft.operation == Operation::New && loft.sections.len() == 2 && loft.sections.iter().all(bare)
}

/// Whether a side of an extrusion is on the other side of where it starts.
fn is_below(model: &Model, side: &Side) -> bool {
    matches!(&side.end, Far::Distance(distance) if model.quantity_value(distance) < 0.0)
}

/// The same for what is not lofted. It is known of what these make, and of extrusions also when mirrored once.
fn swept_way(model: &Model, brep: &Brep, f: usize) -> Option<V3> {
    let (Surface::Cylinder { axis, .. } | Surface::Cone { axis, .. }) = *brep.surface(f) else { return None };
    let face = &brep.solid.faces[brep.faces[f].source as usize];
    let mut names = face.label.split('#');
    let maker = |name: &str| model.doc.feature(name.split([':', '.']).next()?).map(|f| &f.what);
    let made = names.next().and_then(maker);
    let mirrored = names.filter(|copy| matches!(maker(copy), Some(What::Mirror(_)))).count();
    let known = match made {
        // Nobody has looked at one that starts at a face, or has its first side under its start.
        Some(What::Extrude(e)) => {
            mirrored < 2
                && !matches!(&e.start, Some(Start::On(until)) if matches!(until.what, Target::Face(_)))
                && !matches!(&e.extent, Extent::Sides { one, two }
                    if is_below(model, one) || one.until().or(two.until()).is_some())
        }
        Some(What::Revolve(_) | What::Hole(_)) => mirrored == 0,
        _ => false,
    } && face.run != V3::ZERO
        && !model.was_unfolded(&brep.solid);
    // A mirror turns the axis over as well.
    known.then(|| if (face.run.dot(axis) < 0.0) == (mirrored == 0) { -axis } else { axis })
}

impl Work<'_> {
    pub(super) fn datum(&mut self, d: &mut Datum) -> Result<()> {
        let point = |o: V3| Frame { o, ..Frame::WORLD };
        let axis = |(o, d): (V3, V3)| Frame::from_normal(o, d);
        let made = match &mut d.by {
            By::Through { plane, point } => {
                let (base, p) = (self.seat(plane)?, self.point(point)?);
                Frame { o: base.o + base.z * (p - base.o).dot(base.z), ..base }
            }
            By::Angle { line, angle, plane: from } => {
                let (o, d) = self.heading(line)?;
                let n = self.seat(from)?.z;
                if parallel(d, n) {
                    return Err(ModelError::model(
                        "The line is square to the plane, so there is no angle to turn the plane by.",
                    ));
                }
                // The plane has all of the line, also of one that slants to where it is turned from.
                let start = (n - d * d.dot(n)).unit();
                plane(o, Frame::rotation(V3::ZERO, d, self.value(angle)).dir(start), d)
            }
            By::About { face, angle } => {
                let Round { o, axis, .. } = self.round(face)?;
                let start = beside(axis).ok_or_else(|| {
                    ModelError::needs_fusion("A plane about a round face that slants as much to one axis as to another")
                })?;
                plane(o, Frame::rotation(V3::ZERO, axis, self.value(angle)).dir(start), axis)
            }
            By::Middle { one, two } => {
                let (one, two) = (self.seat(one)?, self.seat(two)?);
                if parallel(one.z, two.z) {
                    Frame { o: one.o + one.z * ((two.o - one.o).dot(one.z) * 0.5), ..one }
                } else {
                    let ((o, _), n) = (crossing(&one, &two)?, (one.z - two.z).unit());
                    let turn = one.z.cross(n);
                    let by = Frame::rotation(V3::ZERO, turn, turn.len().atan2(one.z.dot(n)));
                    plane(o, n, by.dir(one.x))
                }
            }
            By::Tangent { face, angle, plane: from } => {
                let (round, from) = (self.round(face)?, self.seat(from)?);
                let Surface::Cylinder { r, .. } = round.surface else {
                    return Err(ModelError::model("A tangent plane goes on a cylinder, and that face is none."));
                };
                if parallel(round.axis, from.z) {
                    return Err(ModelError::model(
                        "The plane is square to the axis of the cylinder. Take one along it.",
                    ));
                }
                if round.axis.dot(from.z).abs() > NEAR {
                    return Err(ModelError::needs_fusion("A tangent plane from a plane that slants to the cylinder"));
                }
                if round.zero == V3::ZERO {
                    return Err(ModelError::needs_fusion("A tangent plane at an angle to this cylinder"));
                }
                let (way, aside) = (from.z.dot(round.zero), (round.o - from.o).dot(from.z));
                let back = if way.abs() > NEAR { way < 0.0 } else { aside > 1e-9 };
                let start = if back { -from.z } else { from.z };
                let n = Frame::rotation(V3::ZERO, round.axis, self.value(angle)).dir(start);
                plane(round.o + n * r, n, round.axis.cross(n))
            }
            By::Touching { face, point } => {
                let p = self.point(point)?;
                let (body, f) = self.face(face)?;
                let flat = if body.brep().surface(f).is_plane() {
                    plane_of(body.brep(), f)?
                } else {
                    let round = self.round(face)?;
                    let Surface::Cylinder { r, .. } = round.surface else {
                        return Err(ModelError::needs_fusion(
                            "A plane that touches a face other than a flat one or a cylinder",
                        ));
                    };
                    let n = round.towards(p)?;
                    level(round.o + if round.bore { -n } else { n } * r, n)
                };
                level(p - flat.z * (p - flat.o).dot(flat.z), flat.z)
            }
            By::Points { one, two, three } => {
                let [a, b, c] = [self.point(one)?, self.point(two)?, self.point(three)?];
                let n = (b - a).cross(c - a);
                if n.len() < NEAR * (b - a).len().max((c - a).len()) {
                    return Err(ModelError::model("The three points are on one line, so many planes go through them."));
                }
                level(a, n.unit())
            }
            By::Lines { one, two } => {
                let ((p, d), (q, e)) = (self.heading(one)?, self.straight(two)?);
                let n = if parallel(d, e) { (q - p).cross(d) } else { d.cross(self.heading(two)?.1) };
                if n.len() < NEAR {
                    return Err(ModelError::model("The two lines are one and the same, so many planes go through it."));
                }
                if (q - p).dot(n.unit()).abs() > NEAR {
                    return Err(ModelError::model(
                        "The two lines neither cross nor are parallel, so no plane has both.",
                    ));
                }
                level(p, n.unit())
            }
            By::Across { curve, at } => {
                // Its x points out of one of the two faces of an edge, and Fusion does not say of which.
                if let PathRef::Edge(_) = curve {
                    let message =
                        "How a plane across an edge lies is only known in Fusion. A sketch line says it here too.";
                    return Err(ModelError::new("NEEDS_FUSION", message));
                }
                let (p, n, side) = self.along(curve, at)?;
                let up = side.unwrap_or(V3::Z);
                let x = up - n * n.dot(up);
                if x.len() < NEAR { level(p, n) } else { plane(p, n, x.unit()) }
            }

            By::Round { face } => {
                let round = self.round(face)?;
                axis((round.o, round.axis))
            }
            By::Along { line } => axis(self.heading(line)?),
            By::Between { one, two } => {
                let (a, b) = (self.point(one)?, self.point(two)?);
                if a.dist(b) < NEAR {
                    return Err(ModelError::model(
                        "The two points are in the same place, so there is no line between.",
                    ));
                }
                axis((a, (b - a).unit()))
            }
            By::Crossing { one, two } => axis(crossing(&self.seat(one)?, &self.seat(two)?)?),
            By::Normal { face, point, bare: _ } => {
                let p = self.point(point)?;
                let (body, f) = self.face(face)?;
                let n = if body.brep().surface(f).is_plane() {
                    body.brep().normal(f, body.brep().faces[f].inside)
                } else {
                    self.round(face)?.towards(p)?
                };
                axis((p, n))
            }

            By::At { point: at } => point(self.point(at)?),
            By::Centre { curve } => point(self.centre(curve)?),
            By::Meeting { one, two } => {
                let ((p, d), (q, e)) = (self.straight(one)?, self.straight(two)?);
                let n = d.cross(e);
                if n.len() < NEAR || (q - p).dot(n.unit()).abs() > NEAR {
                    return Err(ModelError::model("The two lines do not cross, however far they go on."));
                }
                point(p + d * ((q - p).cross(e).dot(n) / n.dot(n)))
            }
            By::Piercing { line, plane } => point(through(self.straight(line)?, &self.seat(plane)?)?),
            By::Corner { one, two, three } => {
                let line = crossing(&self.seat(one)?, &self.seat(two)?)?;
                point(through(line, &self.seat(three)?)?)
            }
            By::Part { curve, at } => point(self.along(curve, at)?.0),
        };
        self.step.output.frame = Some(made);
        Ok(())
    }

    /// Where a construction plane, axis or point is.
    fn constructed(&self, id: &str, word: &str) -> Result<Frame> {
        match self.model.doc.feature(id) {
            Some(f) if f.what.word() != word => {
                let name = self.model.doc.feature_name(f);
                Err(ModelError::model(format!("'{name}' is no construction {}.", word.to_lowercase())))
            }
            _ => self.feature_frame(id),
        }
    }

    pub(super) fn constructed_axis(&self, id: &str) -> Result<(V3, V3)> {
        self.constructed(id, "Axis").map(|frame| (frame.o, frame.z))
    }

    /// A plane with the direction Fusion gives it as its x axis, and the origin dropped onto it.
    pub(super) fn seat(&self, r: &mut PlaneRef) -> Result<Frame> {
        match r {
            PlaneRef::Origin(name) => origin_seat(name).ok_or_else(|| no_plane(name)),
            PlaneRef::Feature(id) => self.constructed(id, "Plane"),
            PlaneRef::Face(face) => {
                let (body, f) = self.flat_face(face)?;
                if !self.model.doc.knows_sketches_on(body.brep().label(f)) {
                    return Err(ModelError::needs_fusion(
                        "A construction plane on a face that a flange cut into its sheet",
                    ));
                }
                if self.model.was_unfolded(&body.solid) {
                    return Err(ModelError::needs_fusion(
                        "A construction plane on a body with a flange that was unfolded",
                    ));
                }
                plane_of(body.brep(), f)
            }
        }
    }

    /// Where a line begins and the way it goes: a straight edge, a line of a sketch or an axis.
    fn straight(&self, r: &mut AxisRef) -> Result<(V3, V3)> {
        if let AxisRef::Edge(edge) = r {
            let (body, e) = self.edge(edge)?;
            if !matches!(body.brep().edges[e].curve, EdgeCurve::Line) {
                return Err(ModelError::model(
                    "That edge is not straight. The axis of a round one is that of its face.",
                ));
            }
        }
        if let AxisRef::Face(_) = r {
            return Err(ModelError::model("That is a face, and it takes a straight edge, a sketch line or an axis."));
        }
        self.axis(r)
    }

    /// The same where it matters which way the line goes.
    fn heading(&self, r: &mut AxisRef) -> Result<(V3, V3)> {
        let line = self.straight(r)?;
        let AxisRef::Edge(edge) = r else { return Ok(line) };
        let (body, e) = self.edge(edge)?;
        self.edge_way(body.brep(), e, line.1).filter(|_| !self.model.was_unfolded(&body.solid)).ok_or_else(|| {
            let message =
                "Which way that edge goes is only known in Fusion. Two corners or a sketch line say it here too.";
            ModelError::new("NEEDS_FUSION", message)
        })
    }

    /// Where an edge begins in Fusion and the way it goes, if that is known: of the edges of a straight
    /// extrusion, whatever was cut from it or joined to it since. `d` is the way it goes here, and in Fusion. Where
    /// the extrusion begins, an edge has no known way beside lines that were drawn against each other, or beside a
    /// line that is both in the outline and in a hole. In an older document the outline goes there as it was drawn,
    /// and the edges of a hole have no known way.
    pub(super) fn edge_way(&self, brep: &Brep, e: usize, d: V3) -> Option<(V3, V3)> {
        let edge = &brep.edges[e];
        let faces = edge.faces.map(|f| &brep.solid.faces[brep.faces[f as usize].source as usize]);
        let (maker, _) = faces[0].label.split_once(':')?;
        let its_own = |f: &&Face| f.label.split_once(':').is_some_and(|(id, _)| id == maker) && !f.label.contains('#');
        let What::Extrude(extrude) = &self.model.doc.feature(maker)?.what else { return None };
        let tapered = matches!(&extrude.extent, Extent::Distance { taper, .. } if self.value(taper) != 0.0);
        // Where it was taken away from another body its faces look the other way, and edges can too.
        let mut flat = faces.iter().filter(|f| f.surface.is_plane()).peekable();
        let solid = flat.peek().is_some() && flat.all(|f| !f.flip);
        let bent = |f: &&Face| f.surface.is_free_or_oval();
        if tapered
            || extrude.is_late()
            || !solid
            || faces.iter().any(bent)
            || !matches!(extrude.operation, Operation::New | Operation::Join)
            || !faces.iter().all(its_own)
        {
            return None;
        }
        let ends = ["start", "end"].map(|end| format!("{maker}:{end}"));
        let on_end = faces.iter().any(|f| ends.contains(&f.label.to_string()));
        // Of what goes both ways one of the edges along it goes down, and all are others with both ends on one side.
        if match &extrude.extent {
            Extent::Symmetric { .. } | Extent::All { direction: Direction::Both } => !on_end,
            Extent::Sides { one, two } => !on_end || is_below(self.model, one) || is_below(self.model, two),
            _ => false,
        } {
            return None;
        }
        let (one, two) = (edge.points[0], edge.points[edge.points.len() - 1]);
        let from = |d: V3| (if (two - one).dot(d) > 0.0 { one } else { two }, d);
        let on_profile = matches!(
            extrude.extent,
            Extent::Distance { .. } | Extent::All { direction: Direction::Positive | Direction::Negative }
        );
        let Some(at) = faces.iter().position(|f| *f.label == *ends[0]).filter(|_| on_profile) else {
            return Some(from(d));
        };
        let side = faces[1 - at].label.rsplit(':').next()?;
        let mut lines = Vec::new();
        for name in side.split('+') {
            let (sketch, curve) = name.split_once('.')?;
            let drawn = self.leg(&mut PathRef::Curve([sketch.to_owned(), curve.to_owned()])).ok()?;
            let Leg::Line { a, b } = drawn else { return None };
            lines.push([a, b]);
        }
        let way = lines[0][1] - lines[0][0];
        let on_it = |p: V3| lines.iter().any(|[a, b]| (p.dist(*a) + p.dist(*b) - a.dist(*b)).abs() < NEAR);
        if !on_it(one) || !on_it(two) || lines.iter().any(|[a, b]| (*b - *a).dot(way) < 0.0) {
            return None;
        }
        let (_, profiles) = self.profiles(&mut extrude.profiles.clone()).ok()?;
        let drawn = |hole: bool| {
            let mut loops = profiles.iter().flat_map(|p| p.loops.iter().enumerate());
            loops.any(|(i, l)| {
                (i > 0) == hole && l.iter().any(|(_, curve)| side.split('+').any(|name| *name == **curve))
            })
        };
        match (drawn(false), drawn(true)) {
            (true, true) => None,
            _ if extrude.forward => Some(from(d)),
            (true, false) => Some(from(way.unit())),
            _ => None,
        }
    }

    fn round(&self, r: &mut FaceRef) -> Result<Round> {
        let (body, f) = self.face(r)?;
        let brep = body.brep();
        let surface = brep.surface(f).clone();
        if surface.is_free_or_oval() {
            return Err(ModelError::needs_fusion("A construction plane or axis on an elliptical or a free-form face"));
        }
        let (Surface::Cylinder { o, axis, .. } | Surface::Cone { o, axis, .. }) = surface else {
            return Err(ModelError::model("That face is no cylinder, nor a cone."));
        };
        let way = swept_way(self.model, brep, f).ok_or_else(|| {
            ModelError::needs_fusion(
                "Something built on the axis of a round face that is not just extruded, revolved or drilled",
            )
        })?;
        let axis = if way.dot(axis) < 0.0 { -axis } else { axis };
        let face = &brep.solid.faces[brep.faces[f].source as usize];
        // Nor is it known at which end of an arc of a wall angles begin.
        let whole = |curve: &EdgeCurve| match curve {
            EdgeCurve::Circle { sweep, .. } | EdgeCurve::Ellipse { sweep, .. } => *sweep > TAU - 1e-9,
            _ => false,
        };
        let part = !brep.faces[f].loops.iter().flatten().any(|(e, _)| whole(&brep.edges[*e as usize].curve));
        let made = self.model.doc.feature(face.label.split([':', '.', '#']).next().unwrap_or_default());
        let zero = match made.map(|f| &f.what) {
            Some(What::Extrude(e)) if e.thin.is_some() && part => V3::ZERO,
            _ => face.up,
        };
        Ok(Round { o, axis, surface, zero, bore: face.flip })
    }

    /// A point of a curve at a part of its length and the way the curve goes there, and for an arc the
    /// normal of its plane. A circle begins on the x axis of its sketch.
    fn along(&self, curve: &mut PathRef, at: &Quantity) -> Result<(V3, V3, Option<V3>)> {
        let part = self.value(at);
        if !(0.0..=1.0).contains(&part) {
            return Err(ModelError::model("How far along a curve is a part of its length, from 0 to 1."));
        }
        match self.leg(curve)? {
            Leg::Line { a, b } => {
                let (from, d) = match curve {
                    PathRef::Edge(edge) => self.heading(&mut AxisRef::Edge(edge.clone()))?,
                    PathRef::Curve(_) => (a, (b - a).unit()),
                };
                Ok((from + d * (a.dist(b) * part), d, None))
            }
            Leg::Arc { c, z, a, sweep } => {
                // Where a round edge begins, and which way it runs, nobody has looked.
                if let PathRef::Edge(_) = curve {
                    return Err(ModelError::needs_fusion("A construction plane or point along a round edge"));
                }
                let out = Frame::rotation(V3::ZERO, z, sweep * part).dir(a - c);
                Ok((c + out, z.cross(out).unit(), Some(z)))
            }
        }
    }

    fn centre(&self, curve: &mut PathRef) -> Result<V3> {
        match self.leg(curve)? {
            Leg::Arc { c, .. } => Ok(c),
            Leg::Line { .. } => Err(ModelError::model("That curve is not round, so it has no centre.")),
        }
    }

    fn point(&self, r: &mut PointRef) -> Result<V3> {
        match r {
            PointRef::Origin(_) => Ok(V3::ZERO),
            PointRef::Sketch([sketch, point]) => {
                let frame = self.feature_frame(sketch)?;
                let drawn = self.model.doc.sketch(sketch).filter(|s| s.point(point).is_some());
                let lost = || ModelError::new("LOST_REFERENCE", format!("The point '{point}' is not in its sketch."));
                let drawn = drawn.ok_or_else(lost)?;
                sure(drawn, point)?;
                Ok(frame.at(drawn.at(point)))
            }
            PointRef::Vertex(vertex) => corner(self.own(), vertex),
            PointRef::Feature(id) => self.constructed(id, "Point").map(|frame| frame.o),
        }
    }

    /// Where a joint on a point is, in the component the point is in. Its axes are that component's.
    pub(super) fn joint_point(&self, component: &str, r: &mut PointRef) -> Result<V3> {
        match r {
            PointRef::Origin(_) => Ok(V3::ZERO),
            PointRef::Sketch(_) => Err(ModelError::needs_fusion("A joint on a point of a sketch")),
            PointRef::Vertex(vertex) => corner(self.step.bodies.iter().filter(|b| b.component == component), vertex),
            PointRef::Feature(id) => self.constructed(id, "Point").map(|frame| frame.o),
        }
    }
}

impl Round {
    /// The way the face looks on the side where a point is: into a bore, and away from a pin.
    fn towards(&self, p: V3) -> Result<V3> {
        let out = p - self.o;
        let out = out - self.axis * out.dot(self.axis);
        if out.len() < NEAR {
            return Err(ModelError::model("The point is on the axis of the face, so it is on no side of it."));
        }
        if !matches!(self.surface, Surface::Cylinder { .. }) {
            return Err(ModelError::needs_fusion("A plane or an axis at a point of a cone"));
        }
        Ok(if self.bore { -out } else { out }.unit())
    }
}

// --- corners -----------------------------------------------------------------------------------

/// The faces that meet in a corner. None if it only is where a round edge closes, which is somewhere else
/// in Fusion.
fn meeting(brep: &Brep, v: usize) -> Option<Vec<String>> {
    let edges = || brep.edges.iter().filter(|e| e.vertices.contains(&(v as u32)));
    edges().any(|e| !e.closed()).then(|| names_of(brep, edges().flat_map(|e| e.faces), &[]))
}

type Corner<'a> = (&'a Arc<Body>, usize);

/// The corners that the same faces meet in.
fn corners<'a>(names: &[String], bodies: impl Iterator<Item = &'a Arc<Body>>) -> Vec<Corner<'a>> {
    let all = bodies.flat_map(|b| (0..b.brep().vertices.len()).map(move |v| (b, v)));
    all.filter(|(b, v)| meeting(b.brep(), *v).is_some_and(|met| met == names)).collect()
}

fn places(corners: &[Corner]) -> Vec<V3> {
    corners.iter().map(|(b, v)| b.brep().vertices[*v]).collect()
}

/// Finds the corner a reference means among bodies, and how many the same faces meet in.
pub fn find_vertex<'a>(
    bodies: impl Iterator<Item = &'a Arc<Body>> + Clone,
    r: &VertexRef,
) -> Option<(&'a Arc<Body>, usize, usize)> {
    let (all, at) = (corners(&r.corner, bodies.clone()), V3::from(r.at));
    let spots = places(&all);
    let far = |p: V3| astray(&spots, p, r.among).unwrap_or_else(|| p.dist(at));
    let best = all.iter().zip(&spots).min_by(|(_, p), (_, q)| far(**p).total_cmp(&far(**q)));
    if let Some(((body, v), _)) = best {
        return Some((body, *v, all.len()));
    }
    let near = |b: &'a Arc<Body>| b.brep().vertices.iter().position(|p| p.dist(at) < 1e-5).map(|v| (b, v, 0));
    bodies.into_iter().find_map(near)
}

/// How to refer to a corner, among the bodies it has to be told apart in. `home` leads from where the
/// corner is seen to where those are. None if it is none that Fusion has.
pub fn vertex_ref<'a>(
    bodies: impl Iterator<Item = &'a Arc<Body>>,
    brep: &Brep,
    v: usize,
    home: &Frame,
) -> Option<VertexRef> {
    let corner = meeting(brep, v)?;
    let (all, at) = (places(&corners(&corner, bodies)), home.point(brep.vertices[v]));
    Some(VertexRef { corner, at: at.array(), among: (all.len() > 1).then(|| among(&all, at)) })
}

/// Where a corner is now, with the reference to it brought up to date. If the one that was meant is gone, but
/// others where the same faces meet are not, it is the nearest of those, as in Fusion.
pub(super) fn corner<'a>(bodies: impl Iterator<Item = &'a Arc<Body>> + Clone, r: &mut VertexRef) -> Result<V3> {
    let lost =
        || ModelError::new("LOST_REFERENCE", format!("The corner of '{}' is no longer there.", r.corner.join("', '")));
    let (body, v, _) = find_vertex(bodies.clone(), r).ok_or_else(lost)?;
    let place = body.brep().vertices[v];
    // While there are fewer of them than there were, it may be another than the one meant.
    if let Some(now) = vertex_ref(bodies, body.brep(), v, &Frame::WORLD)
        && (r.among.is_none() || now.corner != r.corner || now.among.is_some())
    {
        *r = now;
    }
    Ok(place)
}
