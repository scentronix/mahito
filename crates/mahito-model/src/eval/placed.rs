//! Where a hole is that no sketch has a point for, and how deep one goes that stops at something.

use super::*;
use crate::place::{middle, plane_of};
use crate::placed::{Held, Part, Placed, Position};

/// Directions that differ by less than this are the same, and so are points that are this near.
const NEAR: f64 = 1e-9;

/// A plane that a hole goes into, and the face if it is that of one.
struct Seat {
    plane: Frame,
    face: Option<(Arc<Body>, usize)>,
}

impl Seat {
    fn drop(&self, at: V3) -> V3 {
        let Frame { o, z, .. } = self.plane;
        at - z * (at - o).dot(z)
    }

    /// The way from an edge of the face to the inside of it.
    fn inwards(&self, body: &Body, e: usize, along: V3) -> Option<V3> {
        let (own, f) = self.face.as_ref().filter(|(own, _)| own.id == body.id)?;
        let (_, forward) = own.brep().faces[*f].loops.iter().flatten().find(|(edge, _)| *edge as usize == e)?;
        Some(self.plane.z.cross(along) * if *forward { 1.0 } else { -1.0 })
    }
}

fn ends(edge: &mahito_kernel::Edge) -> (V3, V3) {
    (edge.points[0], edge.points[edge.points.len() - 1])
}

impl Work<'_> {
    /// Where it is, with z out of what it goes into.
    pub(super) fn placed(&self, p: &mut Placed) -> Result<Frame> {
        let seat = match &mut p.on {
            PlaneRef::Face(face) => {
                let (body, f) = self.flat_face(face)?;
                Seat { plane: plane_of(body.brep(), f), face: Some((body, f)) }
            }
            plane => Seat { plane: self.seat(plane)?, face: None },
        };
        let o = match &mut p.by {
            Position::Point(held) => self.stays(held, &seat)?,
            Position::Edges { hint, one, two } => {
                let hint = self.stays(hint, &seat)?;
                // How far it still is from being that far away, and the way there.
                let off = |away: &mut crate::placed::Away| -> Result<(f64, V3)> {
                    let (from, side) = self.side(&mut away.edge, &seat, hint)?;
                    Ok((self.value(&away.distance) - (hint - from).dot(side), side))
                };
                let (a, m) = off(one)?;
                match two {
                    None => hint + m * a,
                    Some(two) => {
                        let (b, n) = off(two)?;
                        let c = m.dot(n);
                        if m.cross(n).len() < 1e-6 {
                            return Err(ModelError::model(
                                "The two edges are parallel, so one of them says it all: leave the other out.",
                            ));
                        }
                        let all = 1.0 - c * c;
                        hint + m * ((a - b * c) / all) + n * ((b - a * c) / all)
                    }
                }
            }
            Position::Centre(edge) => {
                let (body, e) = self.edge(edge)?;
                let edge = &body.brep().edges[e];
                match &edge.curve {
                    EdgeCurve::Circle { frame, .. } if !edge.inside => {
                        if frame.z.cross(seat.plane.z).len() > NEAR {
                            return Err(ModelError::needs_fusion("A hole in the centre of an edge that slants to it"));
                        }
                        seat.drop(frame.o)
                    }
                    EdgeCurve::Line => return Err(ModelError::model("That edge is straight, so it has no centre.")),
                    _ => return Err(ModelError::model("That edge is no circle or arc, so it has no centre.")),
                }
            }
            Position::Edge { edge, part } => {
                let (body, e) = self.edge(edge)?;
                let (a, b) = ends(&body.brep().edges[e]);
                self.level(&body, e, &seat)?;
                seat.drop(match part {
                    Part::Start => a,
                    Part::Middle => a.lerp(b, 0.5),
                    Part::End => b,
                })
            }
        };
        Ok(Frame { o, ..seat.plane })
    }

    /// The way a straight edge runs that is parallel to what the hole goes into.
    fn level(&self, body: &Body, e: usize, seat: &Seat) -> Result<V3> {
        let edge = &body.brep().edges[e];
        if !matches!(edge.curve, EdgeCurve::Line) {
            return Err(ModelError::model("That edge is not straight, and the place of a hole goes by one that is."));
        }
        let (a, b) = ends(edge);
        let d = (b - a).unit();
        if d.dot(seat.plane.z).abs() > 1e-6 {
            return Err(ModelError::model("That edge is not parallel to what the hole goes into."));
        }
        Ok(d)
    }

    /// A point on an edge, as it lies under or over the plane of the hole, and the way from there to where the hint is.
    fn side(&self, r: &mut EdgeRef, seat: &Seat, hint: V3) -> Result<(V3, V3)> {
        let (body, e) = self.edge(r)?;
        let d = self.level(&body, e, seat)?;
        let (from, side) = (seat.drop(ends(&body.brep().edges[e]).0), seat.plane.z.cross(d).unit());
        let off = (hint - from).dot(side);
        if off.abs() > 1e-7 {
            return Ok((from, side * off.signum()));
        }
        // On the edge itself the face says which side.
        let inwards = seat.inwards(&body, e, d).ok_or_else(|| {
            ModelError::needs_fusion(
                "A hole beside an edge that is not of its face, with the point for the side on it,",
            )
        })?;
        Ok((from, inwards.unit()))
    }

    /// Where a point on a face is by now.
    fn stays(&self, held: &mut Held, seat: &Seat) -> Result<V3> {
        let at = V3::from(held.at);
        let was = held.from.map(|axes| axes.frame());
        let now = match &seat.face {
            None => seat.plane,
            Some((body, f)) => {
                let brep = body.brep();
                if !self.model.doc.knows_sketches_on(brep.label(*f)) || self.model.was_unfolded(&body.solid) {
                    return Err(ModelError::needs_fusion("A hole at a point on this face of sheet metal"));
                }
                let axes = held.from.map(|axes| axes.followed(brep, *f)).transpose()?;
                Frame { o: middle(brep, *f)?, ..axes.map_or(seat.plane, |axes| axes.frame()) }
            }
        };
        let Some(was) = was else {
            let at = seat.drop(at);
            *held = Held { at: at.array(), from: Some(Axes::of(&now)) };
            return Ok(at);
        };
        let turned = was.z.dist(now.z) > NEAR;
        if turned && (seat.face.is_none() || was.z.dot(now.z) < NEAR) {
            return Err(ModelError::needs_fusion("A hole at a point on a plane that has turned"));
        }
        if !turned && was.o.dist(now.o) < NEAR {
            return Ok(at);
        }
        // Over a construction plane it stays where it was, and only goes up and down with it.
        let at = if seat.face.is_some() { now.point(was.local(at)) } else { seat.drop(at) };
        *held = Held { at: at.array(), from: Some(Axes::of(&now)) };
        Ok(at)
    }

    /// Whether copies of a hole that stops at something stop at it as the hole does. In Fusion each finds its own depth.
    pub(super) fn stops_alike(&self, to: &PlaneRef, tools: &[Tool], moves: &[Frame]) -> Result<()> {
        let level = |by: &Frame| {
            tools.iter().all(|tool| match &tool.shape {
                Recipe::Turned { axis, .. } => {
                    by.dir(axis.z).dist(axis.z) < NEAR && (by.point(axis.o) - axis.o).dot(axis.z).abs() < NEAR
                }
                _ => false,
            })
        };
        if matches!(to, PlaneRef::Face(_)) || !moves.iter().all(level) {
            return Err(ModelError::needs_fusion("Repeating a hole that stops at something else there"));
        }
        Ok(())
    }

    /// How deep holes of this size go that stop at something. Their tips go on behind it.
    pub(super) fn deep(&self, to: &mut PlaneRef, top: &Frame, at: &[(String, V3)], radius: f64) -> Result<f64> {
        let plane = match to {
            PlaneRef::Face(face) => {
                let (body, f) = self.face(face)?;
                let brep = body.brep();
                if !brep.surface(f).is_plane() {
                    return Err(ModelError::needs_fusion("A hole that stops at a round face"));
                }
                let plane = plane_of(brep, f);
                let within = |p: V3| {
                    let p = p - plane.z * (p - plane.o).dot(plane.z);
                    let mut edges = brep.faces[f].loops.iter().flatten();
                    brep.off_face(f, p).is_some_and(|off| off < 1e-7)
                        && edges.all(|(e, _)| brep.edges[*e as usize].distance(p) > radius - 1e-7)
                };
                if !at.iter().all(|(_, p)| within(*p)) {
                    return Err(ModelError::needs_fusion(
                        "A hole that stops at a face which is not under all of it, unlike one that stops at a \
                         construction plane,",
                    ));
                }
                plane
            }
            plane => self.seat(plane)?,
        };
        if plane.z.cross(top.z).len() > NEAR {
            return Err(ModelError::needs_fusion("A hole that stops at a plane or a face that slants to it"));
        }
        let depth = (top.o - plane.o).dot(top.z);
        if depth < 1e-7 {
            return Err(ModelError::model("What the hole is to stop at is not in front of it."));
        }
        Ok(depth)
    }
}
