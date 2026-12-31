//! Fillets and chamfers.
//!
//! A blend is a solid of its own: the sliver between the edge and the round (or flat) that
//! replaces it, taken away from an outside edge and added to an inside one. Its cross-section is
//! drawn in the plane across the edge and swept along it, so its walls lie exactly on the faces
//! next to the edge and vanish in the boolean, leaving only the new face.

use crate::boolean::{Op, combine};
use crate::brep::{Brep, Edge, EdgeCurve, edges_at};
use crate::build::{Curve, Ends, Profile, Registry, Ways, arc_points, revolve, sphere_patch, swept};
use crate::math::{Frame, V2, V3, least_step, v2, v3};
use crate::solid::{Face, Facet, KernelError, Label, Pool, Result, Solid};
use crate::surface::{Flat, Surface};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Blend {
    /// A round of this radius.
    Fillet(f64),
    /// A flat this far from the edge on both faces.
    Chamfer(f64),
    /// A flat with its own distance on each of the edge's faces, in the order of `Edge::faces`.
    ChamferTwo(f64, f64),
}

/// The label of what a blend's piece is bounded by besides the new face.
const WALL: &str = "blend:wall";

/// An edge to blend, by its number in the boundary, and the label its new face gets.
pub type Pick = (u32, Blend, Label);

fn unsupported(what: &str) -> KernelError {
    KernelError::Unsupported(what.to_owned())
}

/// A surface cut by the plane across an edge.
#[derive(Clone, Copy, Debug)]
enum Trace {
    Line { o: V2, n: V2 },
    Circle { c: V2, r: f64, out: f64 },
}

impl Trace {
    /// Signed distance and normal, both outward from the material.
    fn dist(&self, p: V2) -> f64 {
        match *self {
            Trace::Line { o, n } => (p - o).dot(n),
            Trace::Circle { c, r, out } => (p.dist(c) - r) * out,
        }
    }

    fn normal(&self, p: V2) -> V2 {
        match *self {
            Trace::Line { n, .. } => n,
            Trace::Circle { c, out, .. } => (p - c).unit() * out,
        }
    }

    fn project(&self, p: V2) -> V2 {
        p - self.normal(p) * self.dist(p)
    }

    /// The part of the trace from `a` to `b`, as a curve.
    fn piece(&self, a: V2, b: V2) -> Curve {
        match *self {
            Trace::Line { .. } => Curve::Line { a, b },
            Trace::Circle { c, r, .. } => arc(c, r, a, b),
        }
    }

    /// `d` further along the trace from `p`, setting off in the direction of `to`.
    fn walk(&self, p: V2, to: V2, d: f64) -> V2 {
        match *self {
            Trace::Line { .. } => p + to.unit() * d,
            // The distance is a chord's: how far the new corner is from the old one.
            Trace::Circle { c, r, .. } => {
                let turn = 2.0 * (d / (2.0 * r)).clamp(-1.0, 1.0).asin();
                let sign = (p - c).cross(to).signum();
                let a = (p - c).angle() + turn * sign;
                c + v2(a.cos(), a.sin()) * r
            }
        }
    }
}

/// The shorter arc from `a` to `b` about `c`.
fn arc(c: V2, r: f64, a: V2, b: V2) -> Curve {
    let start = (a - c).angle();
    let mut sweep = (b - c).angle() - start;
    sweep -= (sweep / std::f64::consts::TAU).round() * std::f64::consts::TAU;
    Curve::Arc { c, r, start, sweep }
}

/// The cross-section of a blend.
struct Section {
    /// Where the edge, and the ends of the new face on each neighbour, cross the section plane.
    corner: V2,
    touch: [V2; 2],
    profile: Profile,
    convex: bool,
}

/// How an edge runs: along a line, or round an axis.
struct Track {
    /// For a line, the origin is the edge's start, `z` its direction. For a circle, `z` is the
    /// axis, `x` points at the edge's start and the section's coordinates are (radius, height).
    frame: Frame,
    round: Option<(f64, f64)>,
    length: f64,
}

fn track(edge: &Edge) -> Result<Track> {
    match &edge.curve {
        EdgeCurve::Line => {
            let (a, b) = (edge.points[0], edge.points[edge.points.len() - 1]);
            Ok(Track { frame: Frame::from_normal(a, b - a), round: None, length: a.dist(b) })
        }
        EdgeCurve::Circle { frame, r, start, sweep } => {
            let x = frame.dir(v3(start.cos(), start.sin(), 0.0));
            Ok(Track { frame: Frame::new(frame.o, frame.z, x), round: Some((*r, *sweep)), length: r * sweep })
        }
        _ => Err(unsupported("Blending an edge that is neither straight nor round")),
    }
}

fn trace(surface: &Surface, flip: bool, track: &Track, at: V2) -> Result<Trace> {
    let out = if flip { -1.0 } else { 1.0 };
    let f = &track.frame;
    let other = || unsupported("Blending where a face meets the edge at a changing angle");
    if track.round.is_none() {
        return match *surface {
            Surface::Plane { n, .. } => {
                let n = v2(f.x.dot(n), f.y.dot(n)) * out;
                Ok(Trace::Line { o: at, n })
            }
            Surface::Cylinder { o, axis, r } if axis.cross(f.z).len() < 1e-7 => {
                Ok(Trace::Circle { c: f.flat(o), r, out })
            }
            _ => Err(other()),
        };
    }
    let on_axis = |p: V3| {
        let l = f.local(p);
        l.x.hypot(l.y) < 1e-6
    };
    let height = |p: V3| f.local(p).z;
    match *surface {
        Surface::Plane { n, .. } if n.cross(f.z).len() < 1e-7 => {
            Ok(Trace::Line { o: at, n: v2(0.0, n.dot(f.z).signum()) * out })
        }
        Surface::Cylinder { o, axis, .. } if axis.cross(f.z).len() < 1e-7 && on_axis(o) => {
            Ok(Trace::Line { o: at, n: v2(out, 0.0) })
        }
        Surface::Cone { o, axis, half } if axis.cross(f.z).len() < 1e-7 && on_axis(o) => {
            let up = axis.dot(f.z).signum();
            Ok(Trace::Line { o: at, n: v2(half.cos(), -half.sin() * up) * out })
        }
        Surface::Sphere { o, r } if on_axis(o) => Ok(Trace::Circle { c: v2(0.0, height(o)), r, out }),
        Surface::Torus { o, axis, major, minor } if axis.cross(f.z).len() < 1e-7 && on_axis(o) => {
            Ok(Trace::Circle { c: v2(major, height(o)), r: minor, out })
        }
        _ => Err(other()),
    }
}

fn section(brep: &Brep, edge: &Edge, track: &Track, blend: Blend, label: &Label) -> Result<Section> {
    let corner = match track.round {
        None => v2(0.0, 0.0),
        Some((r, _)) => v2(r, 0.0),
    };
    let mut traces = Vec::with_capacity(2);
    for f in edge.faces {
        let record = &brep.solid.faces[brep.faces[f as usize].source as usize];
        traces.push(trace(&record.surface, record.flip, track, corner)?);
    }
    let (n0, n1) = (traces[0].normal(corner), traces[1].normal(corner));
    if n0.cross(n1).abs() < 1e-6 {
        return Err(KernelError::Impossible("The faces already meet smoothly along that edge.".into()));
    }
    // The face on the edge's left lies to the left of its direction, seen from outside. In the
    // section, the edge comes towards the viewer (a line) or runs away from them (a circle, whose
    // half plane has its normal against the turn).
    // Left of a heading, with the normal up, is normal × heading: a right turn of the normal when
    // the heading comes out of the section plane.
    let facing = if track.round.is_none() { -1.0 } else { 1.0 };
    let into = |n: V2, left: f64| n.left() * (left * facing);
    let (t0, t1) = (into(n0, 1.0), into(n1, -1.0));
    let convex = t0.dot(n1) < 0.0;
    let side = if convex { -1.0 } else { 1.0 };

    let (touch, centre) = match blend {
        Blend::Fillet(r) => {
            let mut c = corner + (n0 + n1) * (side * r / (1.0 + n0.dot(n1)));
            for _ in 0..40 {
                let miss = [traces[0].dist(c) - side * r, traces[1].dist(c) - side * r];
                if miss[0].abs() + miss[1].abs() < 1e-14 {
                    break;
                }
                let (a, b) = (traces[0].normal(c), traces[1].normal(c));
                let step = least_step(&[v3(a.x, a.y, 0.0), v3(b.x, b.y, 0.0)], &[-miss[0], -miss[1]]);
                c = c + v2(step.x, step.y);
            }
            if (traces[0].dist(c) - side * r).abs() > 1e-9 || (traces[1].dist(c) - side * r).abs() > 1e-9 {
                return Err(KernelError::Impossible(format!(
                    "A radius of {} mm does not fit between the faces of that edge.",
                    r * 10.0
                )));
            }
            ([traces[0].project(c), traces[1].project(c)], Some(c))
        }
        Blend::Chamfer(d) => ([traces[0].walk(corner, t0, d), traces[1].walk(corner, t1, d)], None),
        Blend::ChamferTwo(d0, d1) => ([traces[0].walk(corner, t0, d0), traces[1].walk(corner, t1, d1)], None),
    };
    let new = match (blend, centre) {
        (Blend::Fillet(r), Some(c)) => arc(c, r, touch[0], touch[1]),
        _ => Curve::Line { a: touch[0], b: touch[1] },
    };
    let wall: Label = WALL.into();
    let mut curves = vec![
        (traces[0].piece(corner, touch[0]), wall.clone()),
        (new, label.clone()),
        (traces[1].piece(touch[1], corner), wall),
    ];
    curves.retain(|(c, _)| !c.is_empty());
    if track.round.is_some() && touch.iter().any(|t| t.x < -1e-9) {
        return Err(KernelError::Impossible("The blend is larger than the round it runs along.".into()));
    }
    Ok(Section { corner, touch, profile: Profile::new(vec![curves]), convex })
}

impl Track {
    /// A point of the section plane that is `t` of the way along the edge.
    fn place(&self, p: V2, t: f64) -> V3 {
        match self.round {
            None => self.frame.at(p) + self.frame.z * (self.length * t),
            Some((_, sweep)) => {
                let (s, c) = (sweep * t).sin_cos();
                self.frame.point(v3(p.x * c, p.x * s, p.y))
            }
        }
    }

    /// The section plane a point is in, and where it is there.
    fn locate(&self, p: V3) -> (V2, f64) {
        let at = self.frame.local(p);
        match self.round {
            None => (v2(at.x, at.y), at.z / self.length),
            Some((_, sweep)) => {
                let turn = at.y.atan2(at.x);
                (v2(at.x.hypot(at.y), at.z), if turn < 0.0 { turn + std::f64::consts::TAU } else { turn } / sweep)
            }
        }
    }

    /// Along the edge at its start or its end.
    fn direction(&self, t: f64) -> V3 {
        match self.round {
            None => self.frame.z,
            Some((_, sweep)) => {
                let (s, c) = (sweep * t).sin_cos();
                self.frame.dir(v3(-s, c, 0.0))
            }
        }
    }
}

struct Planned {
    edge: u32,
    blend: Blend,
    label: Label,
    track: Track,
    section: Section,
    /// Where the blend stops at each end: the plane across it there.
    stops: [Option<Flat>; 2],
}

/// Follows smooth joints: every edge that continues one of these without a corner.
pub fn tangent_chain(brep: &Brep, edges: &[u32]) -> Vec<u32> {
    let mut out = edges.to_vec();
    let mut i = 0;
    while i < out.len() {
        let edge = &brep.edges[out[i] as usize];
        for (end, &vertex) in edge.vertices.iter().enumerate() {
            if edge.closed() {
                continue;
            }
            let here = leaving(edge, end);
            for other in edges_at(brep, vertex) {
                if out.contains(&other) {
                    continue;
                }
                let next = &brep.edges[other as usize];
                let there = leaving(next, usize::from(next.vertices[1] == vertex));
                if here.dist(-there) < 1e-4 {
                    out.push(other);
                }
            }
        }
        i += 1;
    }
    out
}

/// The direction an edge leaves its start (0) or its end (1) in, going into the edge.
fn leaving(edge: &Edge, end: usize) -> V3 {
    match &edge.curve {
        EdgeCurve::Circle { frame, start, sweep, .. } => {
            let a = if end == 0 { *start } else { start + sweep };
            let d = frame.dir(v3(-a.sin(), a.cos(), 0.0));
            if end == 0 { d } else { -d }
        }
        _ => {
            let n = edge.points.len();
            if end == 0 {
                (edge.points[1] - edge.points[0]).unit()
            } else {
                (edge.points[n - 2] - edge.points[n - 1]).unit()
            }
        }
    }
}

/// What it takes to blend some edges: the slivers to take away and to add, and how the faces they
/// leave rank.
#[derive(Debug)]
pub struct Blending {
    tools: Vec<(Solid, Op)>,
    ranks: Vec<(Label, i32)>,
}

crate::keep!(struct Blending { tools, ranks });

/// Blends the picked edges of a solid.
pub fn blend(registry: &mut Registry, brep: &Brep, picks: &[Pick]) -> Result<Solid> {
    Blending::plan(registry, brep, picks)?.on(brep)
}

impl Blending {
    /// The quick part, and the only one that goes by the registry.
    pub fn plan(registry: &mut Registry, brep: &Brep, picks: &[Pick]) -> Result<Blending> {
        let mut plans: Vec<Planned> = Vec::with_capacity(picks.len());
        for (e, blend, label) in picks {
            if plans.iter().any(|p| p.edge == *e) {
                continue;
            }
            let edge = &brep.edges[*e as usize];
            if edge.faces.iter().any(|f| brep.surface(*f as usize).free().is_some()) {
                return Err(unsupported("Blending an edge of a free-form face"));
            }
            let track = track(edge)?;
            let section = section(brep, edge, &track, *blend, label)?;
            for (f, touch) in edge.faces.iter().zip(section.touch) {
                let p = track.place(touch, 0.5);
                let near = brep.face_at(p, 1e-6);
                let ok = near == Some(*f as usize)
                    || near.is_some_and(|n| brep.surface(n).same(brep.surface(*f as usize)).is_some());
                if !ok && !on_border(brep, *f, p) {
                    let size = match blend {
                        Blend::Fillet(r) => *r,
                        Blend::Chamfer(d) => *d,
                        Blend::ChamferTwo(a, b) => a.max(*b),
                    };
                    return Err(KernelError::Impossible(format!(
                        "{} mm is more than the faces next to that edge have room for.",
                        (size * 1e4).round() / 1e3
                    )));
                }
            }
            plans.push(Planned { edge: *e, blend: *blend, label: label.clone(), track, section, stops: [None, None] });
        }

        let meet = |a: &Planned, b: &Planned| {
            let ends = brep.edges[b.edge as usize].vertices;
            brep.edges[a.edge as usize].vertices.iter().any(|v| ends.contains(v))
        };
        for (i, a) in plans.iter().enumerate() {
            if plans.iter().enumerate().any(|(k, b)| k != i && !meet(a, b) && overlap(brep, a, b)) {
                return Err(unsupported("Blends that run into each other"));
            }
        }

        let mut tools: Vec<(Solid, bool)> = Vec::new();
        let mut corners_done: Vec<u32> = Vec::new();
        for i in 0..plans.len() {
            let edge = &brep.edges[plans[i].edge as usize];
            if edge.closed() {
                continue;
            }
            for end in 0..2 {
                let vertex = edge.vertices[end];
                plans[i].stops[end] = stop(registry, brep, &plans, i, end, vertex, &mut corners_done, &mut tools)?;
            }
        }
        let how = |convex: bool| if convex { Op::Difference } else { Op::Union };
        let mut parts = Vec::new();
        for plan in &plans {
            parts.push((sweep(registry, plan)?, how(plan.section.convex)));
        }
        parts.extend(tools.into_iter().map(|(tool, convex)| (tool, how(convex))));
        // The edges a blend leaves run round the blend.
        let blends = plans.iter().map(|p| (p.label.clone(), 2));
        let ranks = blends.chain(plans.iter().map(|p| (corner_label(&p.label), 1))).collect();
        Ok(Blending { tools: parts, ranks })
    }

    /// The solid with its edges blended.
    pub fn on(&self, brep: &Brep) -> Result<Solid> {
        // Its corners are in their exact places, which is not where its facets were cut.
        let mut out = brep.solid.clone().unbent();
        for (tool, op) in &self.tools {
            out = combine(&out, tool, *op)?;
        }
        // The walls of a blend vanish against the faces they lie on. One that is left borders something
        // that stands on such a face, or a hole in it, which the new face would have to be extended to.
        let left = |facet: &Facet| *out.faces[facet.face as usize].label == *WALL;
        if out.facets.iter().any(left) {
            return Err(unsupported("A blend that runs into something next to its edge"));
        }
        let top = brep.solid.faces.iter().map(|f| f.rank).max().unwrap_or(0);
        for face in &mut out.faces {
            if let Some((_, rank)) = self.ranks.iter().find(|(label, _)| *label == face.label) {
                (face.rank, face.run, face.up) = (top + rank, V3::ZERO, V3::ZERO);
            }
        }
        Ok(out)
    }
}

/// Whether one blend would start where another has already taken the face away.
fn overlap(brep: &Brep, a: &Planned, b: &Planned) -> bool {
    let faces = |p: &Planned| brep.edges[p.edge as usize].faces;
    (0..2).any(|i| {
        let Some(j) = faces(b).iter().position(|f| *f == faces(a)[i]) else { return false };
        let wide = b.section.touch[j] - b.section.corner;
        (1..20).any(|k| {
            let (at, t) = b.track.locate(a.track.place(a.section.touch[i], f64::from(k) / 20.0));
            let from = at - b.section.corner;
            (0.0..=1.0).contains(&t) && from.dot(wide) > 0.0 && from.len() < wide.len() - 1e-6
        })
    })
}

fn on_border(brep: &Brep, face: u32, p: V3) -> bool {
    brep.edges.iter().any(|e| {
        e.faces.contains(&face)
            && e.points.windows(2).any(|w| {
                let d = w[1] - w[0];
                let t = ((p - w[0]).dot(d) / d.dot(d)).clamp(0.0, 1.0);
                p.dist(w[0] + d * t) < 1e-5
            })
    })
}

/// Decides where a blend ends at a vertex, and makes the corner piece where three meet.
#[allow(clippy::too_many_arguments)]
fn stop(
    registry: &mut Registry,
    brep: &Brep,
    plans: &[Planned],
    i: usize,
    end: usize,
    vertex: u32,
    corners_done: &mut Vec<u32>,
    tools: &mut Vec<(Solid, bool)>,
) -> Result<Option<Flat>> {
    let plan = &plans[i];
    let at = brep.vertices[vertex as usize];
    let out = plan.track.direction(end as f64) * if end == 0 { -1.0 } else { 1.0 };
    let across = Flat::through(at, out);
    let edges = edges_at(brep, vertex);
    let blended: Vec<usize> = (0..plans.len()).filter(|&k| edges.contains(&plans[k].edge)).collect();
    let mine = &brep.edges[plan.edge as usize];

    // Another blend carries on smoothly: they share the plane across the joint.
    let smooth = blended.iter().any(|&k| {
        let other = &brep.edges[plans[k].edge as usize];
        k != i && leaving(other, usize::from(other.vertices[1] == vertex)).dist(out) < 1e-4
    });
    if smooth {
        return Ok(Some(across));
    }
    let mut others: Vec<u32> =
        edges.iter().flat_map(|&e| brep.edges[e as usize].faces).filter(|f| !mine.faces.contains(f)).collect();
    others.sort_unstable();
    others.dedup();
    let [third] = others[..] else {
        return Err(unsupported("Blending an edge that ends where more than three faces meet"));
    };
    if blended.len() == 3 {
        let same =
            blended.iter().all(|&k| plans[k].section.convex == plan.section.convex && plans[k].blend == plan.blend);
        if !same {
            return Err(unsupported("Blends of different sizes, or inside and outside ones, meeting at a corner"));
        }
        return corner(registry, brep, plans, &blended, i, vertex, corners_done, tools).map(Some);
    }
    if blended.len() == 2 && blended.iter().any(|&k| plans[k].section.convex != plan.section.convex) {
        return Err(unsupported("An inside and an outside blend meeting at a corner"));
    }
    match brep.surface(third as usize) {
        Surface::Plane { o, n } => {
            if n.dot(plan.track.direction(end as f64)).abs() < 1e-6 {
                return Err(unsupported("A blend that runs out along a face"));
            }
            if plan.track.round.is_some() && n.cross(out).len() > 1e-7 {
                return Err(unsupported("A round blend that ends on a slanted face"));
            }
            Ok(Some(Flat::through(*o, *n)))
        }
        // Past a rounded end there is only empty space, so an outside blend can run on.
        _ if plan.section.convex && plan.track.round.is_none() && empties(brep, mine, vertex, out) => {
            let reach = plan.section.touch.iter().map(|t| t.len()).fold(0.0, f64::max) * 4.0;
            Ok(Some(Flat::through(at + out * reach, out)))
        }
        _ => Err(unsupported("A blend that ends on a curved face")),
    }
}

/// Whether the solid ends at the vertex, going out along the edge.
fn empties(brep: &Brep, edge: &Edge, vertex: u32, out: V3) -> bool {
    let at = brep.vertices[vertex as usize];
    let inward = edge.faces.iter().fold(V3::ZERO, |s, &f| s - brep.normal(f as usize, at)).unit();
    let step = 1e-3;
    !brep.solid.contains(at + out * step + inward * step * 0.2)
}

/// Where three equal blends meet at a corner of flat faces: a ball's worth for fillets, a flat
/// triangle for chamfers. Returns the plane the blend being asked about stops at.
#[allow(clippy::too_many_arguments)]
fn corner(
    registry: &mut Registry,
    brep: &Brep,
    plans: &[Planned],
    blended: &[usize],
    i: usize,
    vertex: u32,
    corners_done: &mut Vec<u32>,
    tools: &mut Vec<(Solid, bool)>,
) -> Result<Flat> {
    let at = brep.vertices[vertex as usize];
    let mut faces: Vec<u32> = blended.iter().flat_map(|&k| brep.edges[plans[k].edge as usize].faces).collect();
    faces.sort_unstable();
    faces.dedup();
    let planes: Vec<V3> =
        faces.iter().filter(|&&f| brep.surface(f as usize).is_plane()).map(|&f| brep.normal(f as usize, at)).collect();
    if planes.len() != 3 || blended.iter().any(|&k| plans[k].track.round.is_some()) {
        return Err(unsupported("Blends meeting at a corner of curved faces"));
    }
    let convex = plans[i].section.convex;
    let side = if convex { -1.0 } else { 1.0 };
    // Where each blend's section plane has to be for the three to share their end points.
    let (centre, touch): (Option<V3>, Vec<V3>) = match plans[i].blend {
        Blend::Fillet(r) => {
            let c = at + least_step(&planes, &[side * r; 3]);
            (Some(c), planes.iter().map(|&n| c - n * (side * r)).collect())
        }
        Blend::Chamfer(d) => {
            // On each face, the point that far from both of its edges.
            let points = faces
                .iter()
                .zip(&planes)
                .map(|(&f, &n)| {
                    let mut rows = vec![n];
                    let mut rhs = vec![0.0];
                    for &k in blended {
                        let edge = &brep.edges[plans[k].edge as usize];
                        if edge.faces.contains(&f) {
                            let along = plans[k].track.frame.z;
                            let mut across = n.cross(along).unit();
                            let other = edge.faces.iter().copied().find(|g| *g != f).unwrap_or(f);
                            if across.dot(brep.normal(other as usize, at)) * side < 0.0 {
                                across = -across;
                            }
                            rows.push(across);
                            rhs.push(d);
                        }
                    }
                    at + least_step(&rows, &rhs)
                })
                .collect();
            (None, points)
        }
        Blend::ChamferTwo(..) => {
            return Err(unsupported("Two-distance chamfers meeting at a corner"));
        }
    };
    let foot = |k: usize| {
        let z = plans[k].track.frame.z;
        let edge = &brep.edges[plans[k].edge as usize];
        let on = faces.iter().position(|f| edge.faces.contains(f)).unwrap_or(0);
        at + z * z.dot(touch[on] - at)
    };
    // The two faces of an edge must agree on where its section is.
    for &k in blended {
        let z = plans[k].track.frame.z;
        let edge = &brep.edges[plans[k].edge as usize];
        let spots: Vec<f64> =
            faces.iter().zip(&touch).filter(|(f, _)| edge.faces.contains(f)).map(|(_, t)| z.dot(*t - at)).collect();
        if (spots[0] - spots[1]).abs() > 1e-6 {
            return Err(unsupported("Chamfers meeting at a corner that is not square"));
        }
        if z.dot(foot(k) - at).abs() > plans[k].track.length {
            return Err(KernelError::Impossible("The blend is longer than the edge it runs along.".into()));
        }
    }
    if !corners_done.contains(&vertex) {
        corners_done.push(vertex);
        tools.push((corner_piece(registry, brep, plans, blended, &faces, &planes, at, centre, &touch, foot)?, convex));
    }
    let k = i;
    let z = plans[k].track.frame.z;
    Ok(Flat::through(foot(k), z))
}

/// The piece itself: the corner block less the ball, or the corner cut off flat.
#[allow(clippy::too_many_arguments)]
fn corner_piece(
    registry: &mut Registry,
    brep: &Brep,
    plans: &[Planned],
    blended: &[usize],
    faces: &[u32],
    planes: &[V3],
    at: V3,
    centre: Option<V3>,
    touch: &[V3],
    foot: impl Fn(usize) -> V3,
) -> Result<Solid> {
    let inside = (touch[0] + touch[1] + touch[2] + at) * 0.25;
    let mut pool = Pool::default();
    let mut solid = Solid::default();
    let p = pool.add(at);
    let t: Vec<u32> = touch.iter().map(|&q| pool.add(q)).collect();
    // A flat facet of the piece, turned so that its normal points away from the middle.
    let wall = |solid: &mut Solid, pool: &Pool, mut points: Vec<u32>, n: V3, label: Label| {
        let on = pool.points[points[0] as usize];
        let n = if n.dot(on - inside) < 0.0 { -n } else { n };
        let turn: V3 = (1..points.len() - 1).fold(V3::ZERO, |s, i| {
            let q = |k: usize| pool.points[points[k] as usize] - on;
            s + q(i).cross(q(i + 1))
        });
        if turn.dot(n) < 0.0 {
            points.reverse();
        }
        solid.faces.push(Face::new(Surface::Plane { o: on, n }, false, label));
        let face = solid.faces.len() as u32 - 1;
        solid.facets.push(Facet::new(Flat::through(on, n), vec![points], face));
    };
    // Between each pair of touching points, along the blend that joins them.
    let mut arcs: Vec<(usize, usize, Vec<u32>)> = Vec::new();
    let mut feet: Vec<(usize, u32)> = Vec::new();
    for &k in blended {
        let edge = &brep.edges[plans[k].edge as usize];
        let on: Vec<usize> = (0..3).filter(|&f| edge.faces.contains(&faces[f])).collect();
        let e = pool.add(foot(k));
        feet.push((k, e));
        let ids = match (plans[k].blend, centre) {
            (Blend::Fillet(r), Some(c)) => {
                let plane = Frame { o: foot(k), ..plans[k].track.frame };
                let (a, b) = (plane.flat(touch[on[0]]), plane.flat(touch[on[1]]));
                arc_points(registry, &plane, &arc(plane.flat(c), r, a, b)).into_iter().map(|q| pool.add(q)).collect()
            }
            _ => vec![t[on[0]], t[on[1]]],
        };
        let mut outline = vec![e];
        outline.extend(&ids);
        wall(&mut solid, &pool, outline, plans[k].track.frame.z, WALL.into());
        arcs.push((on[0], on[1], ids));
    }
    for (f, &n) in faces.iter().zip(planes) {
        let i = faces.iter().position(|g| g == f).unwrap_or(0);
        let sides: Vec<u32> = feet
            .iter()
            .filter(|(k, _)| brep.edges[plans[*k].edge as usize].faces.contains(f))
            .map(|(_, e)| *e)
            .collect();
        wall(&mut solid, &pool, vec![p, sides[0], t[i], sides[1]], n, WALL.into());
    }
    // The border of the new face: the three arcs, end to end.
    let mut border: Vec<u32> = arcs[0].2.clone();
    let mut at_touch = arcs[0].1;
    let mut left: Vec<usize> = vec![1, 2];
    while let Some(i) = left.iter().position(|&i| arcs[i].0 == at_touch || arcs[i].1 == at_touch) {
        let (a, b, ids) = &arcs[left.remove(i)];
        let mut ids = ids.clone();
        if *a != at_touch {
            ids.reverse();
            at_touch = *a;
        } else {
            at_touch = *b;
        }
        border.pop();
        border.extend(ids);
    }
    border.pop();
    let label = corner_label(&plans[blended[0]].label);
    match (plans[blended[0]].blend, centre) {
        (Blend::Fillet(r), Some(c)) => {
            let turn: V3 = (0..border.len()).fold(V3::ZERO, |s, i| {
                let q = |k: usize| pool.points[border[k % border.len()] as usize] - c;
                s + q(i).cross(q(i + 1))
            });
            let outward = touch.iter().fold(V3::ZERO, |s, q| s + (*q - c));
            if turn.dot(outward) < 0.0 {
                border.reverse();
            }
            // The piece lies outside the ball, so its wall there faces the ball's centre.
            solid.faces.push(Face::new(Surface::Sphere { o: c, r }, true, label));
            let face = solid.faces.len() as u32 - 1;
            sphere_patch(&mut solid.facets, &mut pool, c, r, &border, face, true);
        }
        _ => {
            let n = (touch[1] - touch[0]).cross(touch[2] - touch[0]).unit();
            wall(&mut solid, &pool, border, n, label);
        }
    }
    solid.points = pool.points;
    solid.check()?;
    Ok(solid)
}

fn corner_label(label: &Label) -> Label {
    format!("{label}:corner").into()
}

/// The blend of one edge, between its two stops.
fn sweep(registry: &mut Registry, plan: &Planned) -> Result<Solid> {
    let ends = Ends {
        start: WALL.into(),
        end: WALL.into(),
        ranks: [0; 2],
        ways: Ways::RANKS,
        up: V3::ZERO,
        unknown: [false; 3],
    };
    let track = &plan.track;
    let Some((_, turn)) = track.round else {
        let at = |i: usize| {
            plan.stops[i].unwrap_or_else(|| Flat::through(track.place(plan.section.corner, i as f64), track.frame.z))
        };
        let (base, top) = (at(0), at(1));
        // Oblique ends can meet inside the blend when the edge is short.
        for p in [plan.section.corner, plan.section.touch[0], plan.section.touch[1]] {
            let q = track.frame.at(p);
            let reach = |f: &Flat| -f.dist(q) / f.n.dot(track.frame.z);
            if reach(&base) >= reach(&top) {
                return Err(KernelError::Impossible("The blend is longer than the edge it runs along.".into()));
            }
        }
        return swept(registry, &track.frame, &plan.section.profile, &base, &top, &ends);
    };
    revolve(registry, &track.frame, &plan.section.profile, 0.0, turn, &ends)
}
