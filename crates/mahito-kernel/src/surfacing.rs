//! What is made of surface bodies, and for them: flat ones, larger ones, and what cuts them.

use std::f64::consts::TAU;

use crate::boolean::{Brink, ended};
use crate::brep::{Brep, EdgeCurve};
use crate::build::{Curve, Ends, Loop, Profile, Registry, Ways, outline, prism, push_facet, side, tangents};
use crate::math::{Frame, V2, V3, WELD, v2, v3};
use crate::open::Chain;
use crate::solid::{Bounds, Face, Facet, KernelError, Label, Pool, Result, Solid, edges_of};
use crate::surface::{Flat, Surface, flatten};

fn unsupported(what: &str) -> KernelError {
    KernelError::Unsupported(what.to_owned())
}

/// The flat face inside a profile, looking along the normal of its plane. Each edge ends at what its curve would sweep,
/// and runs counter-clockwise round the face if `ways` does not say otherwise.
pub fn flat(
    registry: &mut Registry,
    plane: &Frame,
    profile: &Profile,
    ways: &[(Label, bool)],
    label: Label,
) -> Result<Solid> {
    crate::build::check_profile(profile)?;
    let face = Surface::Plane { o: plane.o, n: plane.z };
    let face = Face { rank: 1, up: plane.y, ..Face::new(face, false, label) };
    let ahead = |label: &Label| ways.iter().any(|(of, left)| of == label && !left);
    let end =
        |(curve, label): &(Curve, Label)| Face { rank: if ahead(label) { 2 } else { 0 }, ..side(plane, curve, label) };
    let beyond = profile.curves().map(end).collect();
    let mut pool = Pool::default();
    let (mut loops, mut brinks) = (Vec::new(), Vec::new());
    for points in outline(&profile.loops, |c| registry.stops(plane, c)) {
        let at = |i: usize| plane.at(points[i % points.len()].0);
        brinks.extend((0..points.len()).map(|i| Brink { from: at(i), to: at(i + 1), beyond: points[i].1 as u32 }));
        loops.push((0..points.len()).map(|i| pool.add(at(i))).collect());
    }
    let facets = vec![Facet::new(Flat::through(plane.o, plane.z), loops, 0)];
    let solid = Solid { points: pool.points, facets, faces: vec![face], open: None };
    ended(solid, beyond, |p, q, _| brinks.iter().find(|b| b.has(p) && b.has(q)).map(|b| b.beyond))
}

/// What a surface body is cut along: all that is on the left of some curves in a plane, far beyond `around`. Curves
/// that do not close go on along themselves. Where an arc ends it is not known how: what would be cut there is called
/// [`UNSURE`].
pub fn left_of(registry: &mut Registry, plane: &Frame, chain: &Chain, around: &Bounds) -> Result<Solid> {
    let middle = plane.flat(around.centre());
    let (low, high) = (around.min, around.max);
    let corner = |k: usize| v3([low.x, high.x][k & 1], [low.y, high.y][k >> 1 & 1], [low.z, high.z][k >> 2]);
    let corners: Vec<V3> = (0..8).map(|k| plane.local(corner(k))).collect();
    let far = |of: &dyn Fn(&V3) -> f64| corners.iter().map(of).fold(0.0, f64::max);
    let high = 2.0 * far(&|p| p.z.abs()) + 1.0;
    let reach = chain.curves.iter().flat_map(|(c, _)| [0.0, 0.25, 0.5, 0.75, 1.0].map(|t| c.at(t).dist(middle)));
    let reach = 4.0 * reach.fold(far(&|p| v2(p.x, p.y).dist(middle)), f64::max) + 1.0;
    let mut curves = chain.curves.clone();
    if chain.ends.is_some() {
        // Out to a circle round everything.
        let out = |p: V2, d: V2| {
            let (off, along) = (p - middle, (p - middle).dot(d));
            p + d * (((along * along - off.dot(off)) + reach * reach).sqrt() - along)
        };
        let n = curves.len();
        let (start, end) = (tangents(&curves[0].0).0 * -1.0, tangents(&curves[n - 1].0).1);
        let [first, last] = chain.tips();
        let (from, to) = (out(first, start), out(last, end));
        match &mut curves[n - 1].0 {
            Curve::Line { b, .. } => *b = to,
            Curve::Arc { .. } => curves.push((Curve::Line { a: last, b: to }, UNSURE.into())),
        }
        match &mut curves[0].0 {
            Curve::Line { a, .. } => *a = from,
            Curve::Arc { .. } => curves.insert(0, (Curve::Line { a: from, b: first }, UNSURE.into())),
        }
        // And round on the left, from the end to the start.
        let angle = (to - middle).angle();
        let turn = ((from - middle).angle() - angle).rem_euclid(TAU);
        let steps = (turn / (TAU / 8.0)).ceil().max(1.0) as usize;
        let on = |k: usize| match k {
            0 => to,
            k if k == steps => from,
            k => {
                let (sin, cos) = (angle + turn * k as f64 / steps as f64).sin_cos();
                middle + v2(cos, sin) * reach
            }
        };
        curves.extend((0..steps).map(|k| (Curve::Line { a: on(k), b: on(k + 1) }, UNSURE.into())));
        if crosses_itself(&curves) {
            return Err(unsupported("Cutting along curves whose ends would cross them"));
        }
    }
    let ends = Ends { start: UNSURE.into(), end: UNSURE.into(), ranks: [-1, -1], ways: Ways::RANKS, up: V3::ZERO };
    prism(registry, plane, &Profile::new(vec![curves]), -high, high, 0.0, &ends)
}

/// The label of what nothing should be cut along.
pub const UNSURE: &str = "?";

fn crosses_itself(curves: &Loop) -> bool {
    use crate::curves::{Drawn, meets};
    let drawn: Vec<Drawn> = curves.iter().map(|(c, _)| Drawn::Plain(*c)).collect();
    let within = |t: f64| t > 1e-7 && t < 1.0 - 1e-7;
    (0..drawn.len()).any(|i| {
        (i + 1..drawn.len()).any(|j| meets(&drawn[i], &drawn[j]).iter().any(|(t, u)| within(*t) || within(*u)))
    })
}

/// How a surface goes on at an edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Going {
    /// As it is, with no edge where it ended.
    On,
    /// In the direction it has there, as a face of its own.
    Straight,
    /// Square to it, as a face of its own.
    Square,
}

/// An edge that a surface goes on at, as it is in the boundary.
struct Strip {
    edge: u32,
    face: usize,
    /// From one end to the other with the face on the left, and where each comes to. Two rows for a flat strip, and
    /// more round an axis.
    rows: Vec<Vec<V3>>,
    /// The way out of the face at the first point and at the last.
    out: [V3; 2],
    surface: Surface,
    /// What it ends at.
    end: Surface,
}

/// A surface body that goes on by `distance` at some of its free edges, each with what the new face there is called.
/// With `align` the edges beside those go on along themselves, and otherwise what is new is square to its edge.
pub fn extended(
    registry: &mut Registry,
    brep: &Brep,
    edges: &[(u32, Label)],
    distance: f64,
    going: Going,
    align: bool,
) -> Result<Solid> {
    let mut strips = Vec::new();
    for (e, _) in edges {
        strips.push(strip(registry, brep, *e, distance, going)?);
    }
    let whole = &brep.solid;
    let rims = whole.open.as_deref().ok_or_else(|| unsupported("Making a solid larger at an edge"))?;
    let mut faces = whole.faces.clone();
    let mut beyond = rims.beyond.clone();
    let mut brinks: Vec<Brink> = Vec::new();
    for (&(a, b), &at) in &rims.sides {
        brinks.push(Brink { from: whole.points[a as usize], to: whole.points[b as usize], beyond: at });
    }
    let mut quads: Vec<(Vec<V3>, u32)> = Vec::new();
    let placed: Vec<[Option<V3>; 2]> = (0..strips.len())
        .map(|i| Ok([place(brep, &strips, i, 0, going, align)?, place(brep, &strips, i, 1, going, align)?]))
        .collect::<Result<_>>()?;
    for (strip, ends) in strips.iter_mut().zip(&placed) {
        let last = strip.rows.len() - 1;
        let row = &mut strip.rows[last];
        let n = row.len() - 1;
        if let [None, None] = ends {
            continue;
        }
        let (from, to) = (ends[0].unwrap_or(row[0]), ends[1].unwrap_or(row[n]));
        if (to - from).dot(row[n] - row[0]) <= WELD * row[n].dist(row[0]) {
            return Err(unsupported("An edge that is gone before its surface has gone on that far"));
        }
        let (a, long) = (row[0], row[n].dist(row[0]));
        row.iter_mut().for_each(|p| *p = from.lerp(to, p.dist(a) / long));
        // Where a sharp corner does not come out as far, the edge is not level with the one it was.
        if [from, to].iter().any(|&p| strip.end.dist(p).abs() > 1e-9) {
            let n = (to - from).cross(brep.normal(strip.face, a)).unit();
            strip.end = Surface::Plane { o: from, n: n * n.dot(strip.out[0]).signum() };
        }
    }
    for (i, strip) in strips.iter().enumerate() {
        let edge = &brep.edges[strip.edge as usize];
        let (own, label) = (brep.faces[strip.face].source, &edges[i].1);
        let old = edge.rim.map_or(0, |rim| rim.beyond);
        let (first, last) = (&strip.rows[0], &strip.rows[strip.rows.len() - 1]);
        let face = if going == Going::On {
            // What was swept from a plane goes on from another one.
            let moved = last[0] - first[0];
            if let Some((flat, _)) = &mut faces[own as usize].settled
                && first.iter().all(|&p| flat.dist(p).abs() < WELD)
            {
                flat.d += flat.n.dot(moved);
            }
            own
        } else {
            let on = brep.normal(strip.face, first[0]);
            let looks = (first[0] - first[1]).cross(last[0] - first[0]);
            let flip = strip.surface.normal(first[0].lerp(last[0], 0.5)).dot(looks) < 0.0;
            let up = if strip.surface.is_plane() { on } else { V3::ZERO };
            // The edge that was free runs as it did. One between two new faces runs the way the surface looks.
            let rank = faces[own as usize].rank + if edge.rim.is_some_and(|rim| rim.left) { 1 } else { -1 };
            let run = (last[0] - first[0]).unit() * distance.signum();
            faces.push(Face { up, rank, run, ..Face::new(strip.surface.clone(), flip, label.clone()) });
            faces.len() as u32 - 1
        };
        for rows in strip.rows.windows(2) {
            for k in 0..first.len() - 1 {
                quads.push((vec![rows[0][k + 1], rows[0][k], rows[1][k], rows[1][k + 1]], face));
            }
        }
        let was = beyond[old as usize].clone();
        let middle = last[last.len() / 2];
        let away = (middle - strip.rows[strip.rows.len() - 2][last.len() / 2]).unit();
        let flip = strip.end.normal(middle).dot(away) < 0.0;
        // The free edges of a new face run clockwise round it, and the other way if it is on the other side.
        let round = faces[face as usize].rank + if distance > 0.0 { 1 } else { -1 };
        let (rank, run) = if going == Going::On { (was.rank, was.run) } else { (round, V3::ZERO) };
        let end = Face { surface: strip.end.clone(), flip, settled: None, back: None, halves: Vec::new(), ..was };
        beyond.push(Face { rank, run, ..end });
        let end = beyond.len() as u32 - 1;
        brinks.extend(last.windows(2).map(|w| Brink { from: w[0], to: w[1], beyond: end }));
        if edge.closed() {
            continue;
        }
        for (k, name) in [(0, "from"), (first.len() - 1, "to")] {
            let line: Vec<V3> = strip.rows.iter().map(|row| row[k]).collect();
            let vertex = if (k == 0) == (edge.rim.is_some_and(|rim| !rim.left)) { 0 } else { 1 };
            let beside = neighbour(brep, strip, edge.vertices[vertex]).and_then(|e| brep.edges[e].rim);
            let goes_on = |rim: &crate::brep::Rim| {
                let on = &rims.beyond[rim.beyond as usize].surface;
                going == Going::On && on.free().is_none() && line.iter().all(|&p| on.dist(p).abs() < 1e-7)
            };
            let at = match beside.filter(goes_on) {
                Some(rim) => rim.beyond,
                None => {
                    let next = if k == 0 { 1 } else { k - 1 };
                    let along = (line[1] - line[0]).cross(brep.normal(strip.face, line[0]));
                    let along = along * along.dot(line[0] - first[next]).signum();
                    let surface = Surface::Plane { o: line[0], n: along.unit() };
                    // Beside a face that only got larger they run in.
                    let (rank, run) = match going {
                        Going::On => (faces[face as usize].rank, (line[0] - line[1]).unit()),
                        _ => (round, V3::ZERO),
                    };
                    let side = Face::new(surface, false, format!("{label}:{name}").into());
                    beyond.push(Face { rank, run, ..side });
                    beyond.len() as u32 - 1
                }
            };
            brinks.extend(line.windows(2).map(|w| Brink { from: w[0], to: w[1], beyond: at }));
        }
    }
    let mut pool = Pool::default();
    let ids: Vec<u32> = whole.points.iter().map(|&p| pool.add(p)).collect();
    let renumbered = |f: &Facet| {
        let loops = f.loops.iter().map(|l| l.iter().map(|&v| ids[v as usize]).collect()).collect();
        Facet { loops, ..f.clone() }
    };
    let mut facets: Vec<Facet> = whole.facets.iter().map(renumbered).collect();
    let old = facets.len();
    for (points, face) in quads {
        let points = points.into_iter().map(|p| pool.add(p)).collect();
        push_facet(&mut facets, &pool, points, face);
    }
    if (old..facets.len()).any(|i| facets[..i].iter().any(|other| overlap(&pool.points, &facets[i], other))) {
        return Err(unsupported("A surface that would come to lie on itself"));
    }
    let solid = Solid { points: pool.points, facets, faces, open: None }.unbent();
    ended(solid, beyond, |p, q, _| brinks.iter().rev().find(|b| b.has(p) && b.has(q)).map(|b| b.beyond))
}

/// Whether two facets in one plane have more than a border in common. The first goes round once, without a corner that
/// turns in.
fn overlap(points: &[V3], one: &Facet, other: &Facet) -> bool {
    if !one.flat.is_level(&other.flat) && !one.flat.is_level(&other.flat.flipped()) {
        return false;
    }
    let axes = one.flat.axes();
    let at = |v: &u32| flatten(axes, points[*v as usize]);
    let sides: Vec<(V2, V2)> = edges_of(&one.loops).map(|(a, b)| (at(&a), at(&b))).collect();
    let shared = |l: &Vec<u32>| {
        let mut left: Vec<V2> = l.iter().map(at).collect();
        for (a, b) in &sides {
            let inside = |p: V2| (*b - *a).unit().cross(p - *a);
            let mut next = Vec::new();
            for i in 0..left.len() {
                let (p, q) = (left[i], left[(i + 1) % left.len()]);
                let (high, low) = (inside(p), inside(q));
                if high >= 0.0 {
                    next.push(p);
                }
                if high * low < 0.0 {
                    next.push(p + (q - p) * (high / (high - low)));
                }
            }
            left = next;
        }
        crate::arrange::signed_area(left.into_iter())
    };
    other.loops.iter().map(shared).sum::<f64>().abs() > 1e-7
}

/// The other free edge that the face of a strip has at one of its ends.
fn neighbour(brep: &Brep, strip: &Strip, vertex: u32) -> Option<usize> {
    let other = |(e, edge): &(usize, &crate::brep::Edge)| {
        *e != strip.edge as usize
            && edge.rim.is_some()
            && edge.faces[0] as usize == strip.face
            && edge.vertices.contains(&vertex)
    };
    brep.edges.iter().enumerate().find(other).map(|(e, _)| e)
}

/// Where an end of a strip comes to, if that is not straight out.
fn place(brep: &Brep, strips: &[Strip], i: usize, end: usize, going: Going, align: bool) -> Result<Option<V3>> {
    let strip = &strips[i];
    let edge = &brep.edges[strip.edge as usize];
    if edge.closed() {
        return Ok(None);
    }
    let [first, last] = [&strip.rows[0], &strip.rows[strip.rows.len() - 1]];
    let k = if end == 0 { 0 } else { first.len() - 1 };
    let (p, q) = (first[k], last[k]);
    let other = strips.iter().enumerate().find_map(|(j, other)| {
        let n = other.rows[0].len() - 1;
        let at = [0, n].into_iter().find(|&at| other.rows[0][at].dist(p) < WELD)?;
        (j != i && !brep.edges[other.edge as usize].closed()).then_some((other, at))
    });
    let plane = strip.surface.is_plane() && going == Going::On;
    if let Some((other, at)) = other {
        if going == Going::Straight {
            return Err(unsupported("Edges that meet at a corner and go straight on"));
        }
        if other.rows[other.rows.len() - 1][at].dist(q) < 1e-7 {
            return Ok(None);
        }
        if !plane || other.face != strip.face {
            return Err(unsupported(
                "Edges that meet where two faces do, or at the end of a round one, and go on apart",
            ));
        }
        let (o, along) = (strip.out[end], other.out[usize::from(at > 0)]);
        let lean = 1.0 + o.dot(along);
        if lean < 1e-6 {
            return Err(unsupported("Edges that meet in a tip and both go on"));
        }
        let d = q.dist(p);
        let out = (o + along) * (d / lean);
        let next = first[if end == 0 { 1 } else { k - 1 }];
        if out.dot(next - p) > 0.0 {
            return Ok(Some(p + out)); // In a notch, where the edges get shorter.
        }
        // No edge gets longer by more than twice the distance.
        let far = (out.dot(out) - d * d).max(0.0).sqrt();
        return Ok(Some(p + out * (2.0 * d / far.max(2.0 * d))));
    }
    let vertex = edge.vertices[if (end == 0) == edge.rim.is_some_and(|rim| !rim.left) { 0 } else { 1 }];
    let Some(beside) = neighbour(brep, strip, vertex).filter(|_| align) else { return Ok(None) };
    let beside = &brep.edges[beside];
    let way = strip.out[end];
    // The direction in which it comes to the end of this one.
    let n = beside.points.len();
    let mut along = if beside.vertices[0] == vertex {
        beside.points[0] - beside.points[1]
    } else {
        beside.points[n - 1] - beside.points[n - 2]
    }
    .unit();
    if along.cross(way).len() < 1e-9 {
        return Ok(None);
    }
    if !plane || beside.curve != EdgeCurve::Line || going == Going::Square {
        return Err(unsupported("Going on in line with an edge that is not straight, or on a round face"));
    }
    if along.dot(way) < 0.0 {
        along = -along;
    }
    Ok(Some(p + along * (q.dist(p) / along.dot(way))))
}

/// What is added at one edge.
fn strip(registry: &mut Registry, brep: &Brep, e: u32, distance: f64, going: Going) -> Result<Strip> {
    let edge = &brep.edges[e as usize];
    let Some(rim) = edge.rim else {
        return Err(KernelError::Impossible("A surface can only go on at an edge that has no other face.".into()));
    };
    let mut points = edge.points.clone();
    if rim.left {
        points.reverse();
    }
    let face = edge.faces[0] as usize;
    let on = brep.surface(face).clone();
    let n = points.len() - 1;
    // Which way it runs at a point, with the face on the left.
    let along = |p: V3| match &edge.curve {
        EdgeCurve::Circle { frame, .. } => frame.z.cross(p - frame.o).unit() * if rim.left { -1.0 } else { 1.0 },
        _ => (points[n] - points[0]).unit(),
    };
    let out = |p: V3| along(p).cross(brep.normal(face, p)).unit();
    let to = |p: V3| if going == Going::Square { brep.normal(face, p) } else { out(p) };
    let straight = |surface: Surface, end: Surface| Strip {
        edge: e,
        face,
        rows: vec![points.clone(), points.iter().map(|&p| p + to(p) * distance).collect()],
        out: [out(points[0]), out(points[n])],
        surface,
        end,
    };
    let way = to(points[0]);
    let level = |o: V3, n: V3| Surface::Plane { o: o + n * distance, n };
    let gone = || KernelError::Impossible("A round edge that is gone before its surface has gone on that far.".into());
    match (&on, &edge.curve, going) {
        (Surface::Plane { .. }, EdgeCurve::Line, Going::On | Going::Straight) => {
            Ok(straight(on.clone(), level(points[0], way)))
        }
        (Surface::Cylinder { .. }, EdgeCurve::Line, Going::Straight) => {
            Ok(straight(Surface::Plane { o: points[0], n: brep.normal(face, points[0]) }, level(points[0], way)))
        }
        (Surface::Plane { .. } | Surface::Cylinder { .. }, EdgeCurve::Line, Going::Square) => {
            Ok(straight(Surface::Plane { o: points[0], n: out(points[0]) }, level(points[0], way)))
        }
        (&Surface::Cylinder { o, axis, r }, EdgeCurve::Line, Going::On) => {
            // By an angle that Fusion makes of it, not by the length of the arc.
            let turn = (distance / r).atan();
            let from = points[0] - o;
            let zero = (from - axis * from.dot(axis)).unit();
            let sign = axis.cross(zero).dot(way).signum();
            let plane = Frame { o, x: zero, y: axis.cross(zero), z: axis };
            let arc = Curve::Arc { c: V2::default(), r, start: 0.0, sweep: sign * turn };
            let turned = |t: f64| {
                let (sin, cos) = (sign * turn * t).sin_cos();
                let (x, y) = (plane.x * cos + plane.y * sin, plane.y * cos - plane.x * sin);
                let at = |p: V3| {
                    let q = plane.local(p);
                    o + x * q.x + y * q.y + axis * q.z
                };
                points.iter().map(|&p| at(p)).collect::<Vec<V3>>()
            };
            let rows: Vec<Vec<V3>> = registry.stops(&plane, &arc).into_iter().map(turned).collect();
            let (sin, cos) = (sign * turn).sin_cos();
            let end = Surface::Plane { o: rows[rows.len() - 1][0], n: (plane.y * cos - plane.x * sin) * sign };
            Ok(Strip { edge: e, face, rows, out: [way; 2], surface: on.clone(), end })
        }
        (Surface::Plane { .. }, EdgeCurve::Circle { frame, r, .. }, _) => {
            if going == Going::Square {
                let wall = Surface::Cylinder { o: frame.o, axis: frame.z, r: *r };
                return Ok(straight(wall, level(frame.o, way)));
            }
            if !edge.closed() {
                return Err(unsupported("An arc of a flat face that goes on"));
            }
            let wide = r + distance * way.dot(points[0] - frame.o).signum();
            if wide < WELD {
                return Err(gone());
            }
            Ok(straight(on.clone(), Surface::Cylinder { o: frame.o, axis: frame.z, r: wide }))
        }
        (Surface::Cylinder { axis, .. } | Surface::Cone { axis, .. }, EdgeCurve::Circle { frame, r, .. }, _)
            if axis.cross(frame.z).len() < 1e-9 =>
        {
            let off = (points[0] - frame.o).unit();
            let (wide, high) = (r + distance * way.dot(off), distance * way.dot(frame.z));
            if wide < WELD {
                return Err(gone());
            }
            let level = Surface::Plane { o: frame.o + frame.z * high, n: frame.z };
            match (&on, going) {
                (_, Going::On | Going::Straight) => Ok(straight(on.clone(), level)),
                (Surface::Cylinder { .. }, Going::Square) => {
                    let ring = Surface::Plane { o: frame.o, n: frame.z };
                    Ok(straight(ring, Surface::Cylinder { o: frame.o, axis: frame.z, r: wide }))
                }
                _ => {
                    // Its tip is on the axis, where the slope comes to it.
                    let (d, h) = (way.dot(off), way.dot(frame.z));
                    let opens = if d * h > 0.0 { frame.z } else { -frame.z };
                    let cone =
                        Surface::Cone { o: frame.o - frame.z * (r * h / d), axis: opens, half: (d / h).abs().atan() };
                    Ok(straight(cone, level))
                }
            }
        }
        _ => Err(unsupported("Going on from this edge, as it is not straight or square to the axis of a round face,")),
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::boolean::Parted;
    use crate::open;

    #[track_caller]
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-6, "{a} is not {b}");
    }

    fn lines(at: &[(f64, f64)], closed: bool) -> Loop {
        let p: Vec<V2> = at.iter().map(|(x, y)| v2(*x, *y)).collect();
        let count = if closed { p.len() } else { p.len() - 1 };
        (0..count).map(|i| (Curve::Line { a: p[i], b: p[(i + 1) % p.len()] }, format!("l{i}").into())).collect()
    }

    fn sheet(at: &[(f64, f64)]) -> Solid {
        let profile = Profile::new(vec![lines(at, true)]);
        flat(&mut Registry::default(), &Frame::WORLD, &profile, &[], "sheet".into()).unwrap()
    }

    fn chain(curves: Loop, closed: bool) -> Chain {
        Chain { curves, ends: (!closed).then(|| ["first".into(), "last".into()]), turned: [false; 2] }
    }

    fn swept(curves: Loop, closed: bool, height: f64) -> Solid {
        let ends = Ends { start: "start".into(), end: "end".into(), ranks: [-1, 1], ways: Ways::RANKS, up: V3::ZERO };
        let chains = [chain(curves, closed)];
        open::strip(&mut Registry::default(), &Frame::WORLD, &chains, [0.0, height], 0.0, &ends).unwrap()
    }

    fn near(brep: &Brep, p: V3) -> (u32, Label) {
        let far = |e: &usize| brep.edges[*e].middle().dist(p);
        let e = (0..brep.edges.len()).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap();
        (e as u32, format!("e{e}").into())
    }

    fn longer(solid: &Solid, at: &[V3], d: f64, going: Going, align: bool) -> Result<Brep> {
        let brep = Brep::of(solid);
        let edges: Vec<_> = at.iter().map(|&p| near(&brep, p)).collect();
        extended(&mut Registry::default(), &brep, &edges, d, going, align).map(|s| Brep::of(&s))
    }

    const SLANT: [(f64, f64); 4] = [(0.0, 0.0), (4.0, 0.0), (5.0, 3.0), (0.0, 3.0)];
    const PLATE: [(f64, f64); 4] = [(0.0, 0.0), (4.0, 0.0), (4.0, 3.0), (0.0, 3.0)];

    #[test]
    fn a_flat_patch_has_its_holes() {
        let circle = vec![(Curve::circle(v2(2.0, 2.0), 1.0), "hole".into())];
        let profile = Profile::new(vec![lines(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)], true), circle]);
        let b = Brep::of(&flat(&mut Registry::default(), &Frame::WORLD, &profile, &[], "sheet".into()).unwrap());
        close(b.area, 12.858_407);
        assert_eq!((b.faces.len(), b.edges.len(), b.faces[0].loops.len()), (1, 5, 2));
        assert!(b.edges.iter().all(|e| e.rim.is_some()));
    }

    #[test]
    fn a_surface_is_parted_by_what_goes_through_it() {
        let mut registry = Registry::default();
        let plate = sheet(&PLATE);
        let line = chain(lines(&[(1.0, 1.0), (1.0, 2.0)], false), false);
        let tool = left_of(&mut registry, &Frame::WORLD, &line, &plate.bounds()).unwrap();
        let parted = Parted::new(&plate, &tool).unwrap();
        assert_eq!(parted.count(), 2);
        for part in 0..2 {
            let b = Brep::of(&parted.only(|p| p == part).unwrap());
            close(b.area, if parted.inside(part) { 3.0 } else { 9.0 });
            assert_eq!(b.edges.len(), 4);
            assert!((0..4).any(|e| b.sides(e).iter().any(|f| &*f.label == "l0" && f.surface.is_plane())));
        }
        let whole = Brep::of(&parted.only(|_| true).unwrap());
        assert_eq!((whole.faces.len(), whole.edges.len(), whole.vertices.len()), (1, 4, 4));
        // A tube by a slanted plane: the edge is a whole ellipse.
        let tube = swept(vec![(Curve::circle(V2::default(), 2.0), "c".into())], true, 3.0);
        let slant = Frame { o: v3(0.0, 0.0, 1.5), ..Frame::rotation(V3::ZERO, V3::X, 20f64.to_radians()) };
        let across = Frame { o: slant.o, x: V3::X, y: slant.y.cross(V3::X) * 1.0, z: slant.y };
        let line = chain(lines(&[(-1.0, 0.0), (1.0, 0.0)], false), false);
        let tool = left_of(&mut registry, &across, &line, &tube.bounds()).unwrap();
        let parted = Parted::new(&tube, &tool).unwrap();
        assert_eq!(parted.count(), 2);
        let b = Brep::of(&parted.only(|p| p == 0).unwrap());
        close(b.area, 6.0 * PI);
        assert!(b.edges.iter().any(|e| e.kind() == "Ellipse3D"));
    }

    #[test]
    fn a_flat_surface_goes_on_as_in_fusion() {
        let plate = sheet(&PLATE);
        let (right, top) = (v3(4.0, 1.5, 0.0), v3(2.0, 3.0, 0.0));
        let all = [right, top, v3(0.0, 1.5, 0.0), v3(2.0, 0.0, 0.0)];
        for (at, area) in [(&all[..1], 15.0), (&all[..2], 20.0), (&all[..], 30.0)] {
            let b = longer(&plate, at, 1.0, Going::On, false).unwrap();
            close(b.area, area);
            assert_eq!((b.faces.len(), b.edges.len()), (1, 4));
        }
        let side = [v3(4.5, 1.5, 0.0)];
        let free = longer(&sheet(&SLANT), &side, 1.0, Going::On, false).unwrap();
        close(free.area, 16.662_278);
        assert_eq!(free.edges.len(), 6);
        let level = longer(&sheet(&SLANT), &side, 1.0, Going::On, true).unwrap();
        close(level.area, 16.662_278);
        assert_eq!(level.edges.len(), 4);
        close(level.bounds.max.x, 6.054_093);
        let triangle = [v3(2.0, 0.0, 0.0), v3(2.0, 1.5, 0.0), v3(0.0, 1.5, 0.0)];
        close(
            longer(&sheet(&[(0.0, 0.0), (4.0, 0.0), (0.0, 3.0)]), &triangle, 0.5, Going::On, false).unwrap().area,
            12.375,
        );
        let inner = sheet(&[(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (1.0, 1.0), (1.0, 3.0), (0.0, 3.0)]);
        close(longer(&inner, &[v3(2.5, 1.0, 0.0), v3(1.0, 2.0, 0.0)], 0.5, Going::On, false).unwrap().area, 8.25);
        // Beside it, and square to it: a wall to the side it looks to.
        let b = longer(&plate, &[right], 1.0, Going::Straight, false).unwrap();
        assert_eq!((b.faces.len(), b.edges.len()), (2, 7));
        let b = longer(&plate, &[right, top], 1.0, Going::Square, false).unwrap();
        close(b.area, 19.0);
        assert_eq!((b.faces.len(), b.edges.len(), b.bounds.max.z), (3, 9, 1.0));
        assert!(longer(&plate, &[right, top], 1.0, Going::Straight, false).is_err());
    }

    #[test]
    fn a_round_surface_goes_on_as_in_fusion() {
        let tube = swept(vec![(Curve::circle(V2::default(), 2.0), "c".into())], true, 3.0);
        let rim = v3(-2.0, 0.0, 3.0);
        let b = longer(&tube, &[rim], 1.0, Going::On, false).unwrap();
        close(b.area, 16.0 * PI);
        assert_eq!((b.faces.len(), b.edges.len()), (1, 2));
        let b = longer(&tube, &[rim], 1.0, Going::Square, false).unwrap();
        close(b.area - 12.0 * PI, 15.707_963);
        for (r, d, more) in
            [(2.0, 1.0, 7.210_481 - 2.0 * PI), (3.0, 0.7, 5.400_085 - 1.5 * PI), (3.0, 2.5, 6.796_604 - 1.5 * PI)]
        {
            let arc = Curve::Arc { c: V2::default(), r, start: 0.0, sweep: PI };
            let half = swept(vec![(arc, "a".into())], false, 1.0);
            let b = longer(&half, &[v3(r, 0.0, 0.5)], d, Going::On, false).unwrap();
            close(b.area, r * PI + more);
            assert_eq!((b.faces.len(), b.edges.len()), (1, 4));
            let b = longer(&half, &[v3(r, 0.0, 0.5)], d, Going::Straight, false).unwrap();
            close(b.area, r * PI + d);
            assert!(longer(&half, &[v3(r, 0.0, 0.5), v3(0.0, r, 1.0)], d, Going::On, false).is_err());
        }
    }
}
