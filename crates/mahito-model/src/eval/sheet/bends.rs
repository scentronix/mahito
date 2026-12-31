//! What sheet metal features share: the side of a sheet that more sheet goes on from, bends and walls,
//! and putting them on.

use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::sync::Arc;

use mahito_kernel::{Brep, Curve, Ends, Face, Frame, Label, Op, Profile, Solid, V2, Ways, prism, v2, v3};

use super::{Body, EdgeCurve, Job, ModelError, Result, Surface, V3, Work};

/// Two places or lengths closer than this are the same.
pub(super) const NEAR: f64 = 1e-6;

/// The edge of a sheet, as somebody looks at it who puts more sheet on there.
///
/// `frame` has x out of the sheet, y to the side the new sheet bends to, and z along the edge. Its origin is
/// at an end of the edge, on the face that the bend turns away from. So the sheet is at x < 0, 0 < y < T.
#[derive(Clone, Debug)]
pub(super) struct Side {
    pub body: Arc<Body>,
    pub frame: Frame,
    /// How long the edge is.
    pub width: f64,
    /// Whether the edge starts at the origin's end, and not at the other.
    pub starts_low: bool,
    /// The face of the sheet, and the one across its thickness.
    pub face: usize,
    pub side: usize,
    /// The other side of the sheet.
    pub opposite: usize,
    /// How the outline of the sheet goes on at each end: the low one, then the high one.
    pub corners: [Corner; 2],
}

/// What is next to the edge of a sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Corner {
    pub face: usize,
    /// Where it is, on the picked face.
    pub at: V3,
    pub kind: Beside,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Beside {
    /// A flat side at this angle, seen from inside the sheet.
    Flat(f64),
    /// A bend that the sheet goes on with there: its middle, the radii of its two faces and how far it turns.
    Bend {
        centre: V3,
        radii: [f64; 2],
        to: V3,
        turn: f64,
    },
    Other,
}

impl Corner {
    pub fn is_square(&self) -> bool {
        matches!(self.kind, Beside::Flat(angle) if (angle - PI * 0.5).abs() < 1e-7)
    }
}

/// The normal of a flat face, out of the solid.
fn flat(brep: &Brep, face: usize) -> Option<V3> {
    matches!(brep.surface(face), Surface::Plane { .. }).then(|| brep.normal(face, brep.faces[face].centroid))
}

/// The face on the other side of an edge.
fn across(brep: &Brep, edge: u32, face: usize) -> usize {
    let [a, b] = brep.edges[edge as usize].faces;
    if a as usize == face { b as usize } else { a as usize }
}

impl Side {
    /// Reads the side of a sheet this thick off one of its edges. `turned` bends to the other side.
    pub fn of(body: &Arc<Body>, e: usize, thickness: f64, turned: bool) -> Result<Side> {
        let brep = body.brep();
        let edge = &brep.edges[e];
        let odd = |why: &str| Err(ModelError::model(why));
        if edge.curve != EdgeCurve::Line {
            return odd("Sheet metal goes on from straight edges only.");
        }
        let [a, b] = edge.faces.map(|f| f as usize);
        let mut found = Vec::new();
        for (face, side) in [(a, b), (b, a)] {
            let (Some(up), Some(out)) = (flat(brep, face), flat(brep, side)) else { continue };
            let border = &brep.faces[side].loops;
            if up.dot(out).abs() > 1e-9 || border.len() != 1 || border[0].len() != 4 {
                continue;
            }
            let middle = edge.middle() - up * thickness;
            let opposite = border[0].iter().find(|&&(o, _)| {
                let other = &brep.edges[o as usize];
                other.curve == EdgeCurve::Line
                    && other.middle().dist(middle) < NEAR
                    && (other.length - edge.length).abs() < NEAR
                    && flat(brep, across(brep, o, side)).is_some_and(|n| n.dot(up) < -1.0 + 1e-9)
            });
            if let Some(&(opposite, _)) = opposite
                && (brep.faces[side].area - edge.length * thickness).abs() < NEAR
            {
                found.push((face, side, up, out, across(brep, opposite, side)));
            }
        }
        let (face, side, up, out, opposite) = match found[..] {
            [one] => one,
            [] => {
                return odd("That edge is not one of a sheet as thick as its rule says, with a flat side that goes \
                            straight across.");
            }
            _ => return Err(ModelError::needs_fusion("A flange on a sheet that is as wide as it is thick")),
        };
        let y = if turned { -up } else { up };
        let z = out.cross(y);
        let ends = edge.vertices.map(|v| brep.vertices[v as usize]);
        let starts_low = (ends[1] - ends[0]).dot(z) > 0.0;
        let (low, high) = if starts_low { (0, 1) } else { (1, 0) };
        let o = if turned { ends[low] } else { ends[low] - up * thickness };
        let corner = |end: usize, along: V3| corner(brep, e as u32, end, [face, side], along, thickness);
        let corners = [corner(low, -z), corner(high, z)];
        let bent = |c: &Corner| brep.surface(c.face).is_free_or_oval();
        if corners.iter().any(bent) {
            return Err(ModelError::needs_fusion("Sheet metal that goes on beside an elliptical or a free-form side"));
        }
        Ok(Side {
            body: body.clone(),
            frame: Frame { o, x: out, y, z },
            width: edge.length,
            starts_low,
            face,
            side,
            opposite,
            corners,
        })
    }

    /// The rank that the ends of a bend get on this edge: that of the ends of the sheet. A sheet that is cut `back`
    /// for the bend comes before all of it.
    pub fn rank(&self, back: f64) -> i32 {
        let brep = self.body.brep();
        let end = self.body.solid.faces[brep.faces[self.corners[0].face].source as usize].rank;
        if back > NEAR { end - 4 } else { end }
    }

    /// Whether a bend joins this sheet to another whose edge ends beside the same end of that bend: this one at its
    /// corner `p`, the other at `q`. `reach` is how far a bend on such an edge comes out of it.
    pub fn shares_a_bend_end(&self, p: usize, other: &Side, q: usize, reach: f64) -> bool {
        let brep = self.body.brep();
        let (here, there) = ([self.face, self.opposite], [other.face, other.opposite]);
        let (one, two) = (self.corners[p].at, other.corners[q].at);
        brep.faces.iter().enumerate().any(|(i, face)| {
            let Surface::Cylinder { o, axis, r } = *brep.surface(i) else { return false };
            let beside = || face.loops.iter().flatten().map(|&(e, _)| across(brep, e, i));
            let only = |on: [usize; 2], not: [usize; 2]| beside().any(|f| on.contains(&f) && !not.contains(&f));
            let near = |at: V3| (at - o - axis * (at - o).dot(axis)).len() < r + reach;
            only(here, there) && only(there, here) && near(one) && near(two) && (one - two).dot(axis).abs() < reach
        })
    }

    /// The way y points in a sketch on this sheet if only its normal decides, seen in `frame`. It turns along with
    /// what is bent up here.
    pub fn usual_y(&self) -> V3 {
        let Frame { x, y, z, .. } = self.frame;
        let up = Face::usual_y(y);
        v3(up.dot(x), up.dot(y), up.dot(z))
    }

    /// Two directions as one says "start" and "end" of the edge, the low one first.
    pub fn low_first<T>(&self, [start, end]: [T; 2]) -> [T; 2] {
        if self.starts_low { [start, end] } else { [end, start] }
    }

    /// The plane of the sheet, with the first direction along the edge and the second out of it.
    pub fn plan(&self) -> Frame {
        let Frame { o, x, y, z } = self.frame;
        Frame { o, x: z, y: x, z: y }
    }
}

/// What is beside the edge `e` of a face at one of its ends. `along` goes that way.
fn corner(brep: &Brep, e: u32, end: usize, [face, side]: [usize; 2], along: V3, thickness: f64) -> Corner {
    let vertex = brep.edges[e as usize].vertices[end];
    let at = brep.vertices[vertex as usize];
    let mut next = brep.faces[face].loops.iter().flatten().map(|(o, _)| *o);
    let next = next.find(|&o| o != e && brep.edges[o as usize].vertices.contains(&vertex));
    let Some(next) = next else { return Corner { face, at, kind: Beside::Other } };
    let other = across(brep, next, face);
    let up = brep.normal(face, at);
    let (out, border) = (brep.normal(side, at), &brep.edges[next as usize]);
    let kind = match *brep.surface(other) {
        Surface::Plane { .. } if border.curve == EdgeCurve::Line => {
            let n = brep.normal(other, at);
            let ends = border.vertices.map(|v| brep.vertices[v as usize]);
            let away = if ends[0].dist(at) < ends[1].dist(at) { ends[1] - ends[0] } else { ends[0] - ends[1] };
            // Into the sheet along the next side, seen from the way back along this one.
            let (back, inward) = (away.dot(-along), away.dot(-out));
            let angle = inward.atan2(back).rem_euclid(2.0 * PI);
            if n.dot(up).abs() < 1e-9 { Beside::Flat(angle) } else { Beside::Other }
        }
        Surface::Cylinder { r, axis, .. } if axis.dot(along).abs() < 1e-9 => {
            // The arc at the end of the bend, level with this side of the sheet.
            let arc = brep.faces[other].loops.iter().flatten().find_map(|&(o, _)| {
                let arc = &brep.edges[o as usize];
                let EdgeCurve::Circle { frame, sweep, .. } = arc.curve else { return None };
                let to = arc.vertices.iter().find(|&&v| v != vertex)?;
                let level = |v: &u32| (brep.vertices[*v as usize] - at).dot(out).abs() < NEAR;
                (arc.vertices.contains(&vertex) && level(to)).then(|| (frame.o, brep.vertices[*to as usize], sweep))
            });
            match arc {
                Some((centre, to, turn)) if axis.dot(out).abs() > 1.0 - 1e-9 => {
                    let far = (at - up * thickness).dist(centre);
                    Beside::Bend { centre, radii: [r, far], to, turn }
                }
                _ => Beside::Other,
            }
        }
        _ => Beside::Other,
    };
    Corner { face: other, at, kind }
}

/// A line round corners.
pub(super) fn polygon(points: &[V2]) -> Vec<Curve> {
    let next = |i: usize| points[(i + 1) % points.len()];
    points.iter().enumerate().map(|(i, &a)| Curve::Line { a, b: next(i) }).collect()
}

/// A piece of a sheet round a middle: from the angle `start` on by `sweep`, between two radii.
pub(super) fn sector(c: V2, [inner, outer]: [f64; 2], start: f64, sweep: f64) -> Vec<Curve> {
    let at = |r: f64, a: f64| c + v2(a.cos(), a.sin()) * r;
    let end = start + sweep;
    vec![
        Curve::Arc { c, r: outer, start, sweep },
        Curve::Line { a: at(outer, end), b: at(inner, end) },
        Curve::Arc { c, r: inner, start: end, sweep: -sweep },
        Curve::Line { a: at(inner, start), b: at(outer, start) },
    ]
}

/// The rank and the run of a face, and the way y points in a sketch on it.
type Laid = (i32, V3, V3);

/// Which way the edges of bends and walls run in Fusion, and the sketches on them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Runs {
    /// Along the lines of a contour. Along its
    /// bends too, but against them at the far end. Across the sheet away from the lines, which are on its `left`.
    /// What goes `back` runs along its lines at the high end only.
    Along { bend: bool, left: bool, back: bool },
    /// From the tip of a flange to its foot on the side that goes on from the picked face, and round the other
    /// side. `turned` is for a flange that bends away from the picked face: then it is from foot to tip.
    /// `back` says at which ends the arc of the picked side runs back: where the feature has another bend beside
    /// it, or a wall that goes on past it.
    /// `base` is the rank of the ends of the sheet it is on, and `y` is its [`Side::usual_y`].
    Edge { turned: bool, back: [bool; 2], base: i32, y: V3 },
}

impl Runs {
    /// The rank and the run of a face: the right side of the section, its head, left side, foot and two ends.
    fn of(self, plane: &Frame, section: &[Curve], i: usize) -> (i32, V3) {
        let flat = |v: V2| (plane.x * v.x + plane.y * v.y).unit();
        let ahead = |c: &Curve| flat(c.at(1.0) - c.at(0.0));
        let along = if i == 2 { ahead(&section[2]) * -1.0 } else { ahead(&section[0]) };
        let turn = match section[0] {
            Curve::Arc { sweep, .. } => sweep.signum(),
            Curve::Line { .. } => 0.0,
        };
        // A bend to the right has its outer side, which comes first, on the left.
        let to_left = ahead(&section[1]) * if turn < 0.0 { -1.0 } else { 1.0 };
        match self {
            Runs::Along { bend, left, back } => {
                let (way, away) = (if back { -1.0 } else { 1.0 }, if left { -1.0 } else { 1.0 });
                match i {
                    0 | 2 if bend => ((1 - i as i32) * (turn * -away) as i32, V3::ZERO),
                    0 | 2 => (0, V3::ZERO),
                    1 | 3 => (0, to_left * away + plane.z * way),
                    _ if bend => (0, V3::ZERO),
                    _ => {
                        let way = if i == 4 { way } else { 1.0 };
                        (0, if turn == 0.0 { along * way + to_left * away } else { plane.z * (turn * way) })
                    }
                }
            }
            Runs::Edge { turned, back, base, .. } => {
                let [low, high] = back.map(i32::from);
                let way = if turned { 1.0 } else { -1.0 };
                let picked = if turned == (turn < 0.0) { 2 } else { 0 };
                let (rank, run) = match i {
                    0 | 2 if turn != 0.0 && i == picked => (-low, plane.z * (way * turn)),
                    0 | 2 if turn != 0.0 => (1, plane.z * -way),
                    0 | 2 if i == picked => (1, (along + plane.z) * way),
                    0 | 2 => (2, V3::ZERO),
                    1 | 3 => (i32::from(turn == 0.0), (to_left + plane.z) * way),
                    _ if turn == 0.0 => (1, (along + to_left) * way),
                    4 => (0, V3::ZERO),
                    _ => (-low - high, V3::ZERO),
                };
                (base + rank, run)
            }
        }
    }

    /// The way y points in a sketch on that face if it is flat. Zero where only its normal decides.
    fn y(self, plane: &Frame, section: &[Curve], i: usize) -> V3 {
        let ahead = |c: &Curve| plane.x * (c.at(1.0) - c.at(0.0)).x + plane.y * (c.at(1.0) - c.at(0.0)).y;
        match (self, i) {
            // The way it was swept.
            (Runs::Along { back, .. }, 0 | 2) => plane.z * if back { -1.0 } else { 1.0 },
            (Runs::Along { .. }, _) => V3::ZERO,
            // From the inner side to the outer.
            (Runs::Edge { .. }, 1 | 3) => -ahead(&section[1]),
            _ if matches!(section[0], Curve::Arc { .. }) => V3::ZERO,
            (Runs::Edge { y, .. }, 0 | 2) => {
                let x = ahead(&section[0]).unit();
                x * y.x + plane.z.cross(x) * y.y + plane.z * y.z
            }
            (Runs::Edge { .. }, _) => -ahead(&section[1]),
        }
    }
}

/// How large the faces of a solid are, in facets.
fn areas(solid: &Solid) -> BTreeMap<Label, f64> {
    let mut out = BTreeMap::new();
    for facet in &solid.facets {
        let mut sum = V3::default();
        for points in &facet.loops {
            let at = |v: u32| solid.points[v as usize] - solid.points[points[0] as usize];
            sum = points.windows(2).fold(sum, |sum, w| sum + at(w[0]).cross(at(w[1])));
        }
        *out.entry(solid.faces[facet.face as usize].label.clone()).or_default() += 0.5 * sum.dot(facet.flat.n);
    }
    out
}

impl Work<'_> {
    /// A closed outline swept along the normal of its plane. `names` are for its curves, then its two ends.
    pub(super) fn slab(
        &mut self,
        plane: &Frame,
        outline: Vec<Curve>,
        [from, to]: [f64; 2],
        names: &dyn Fn(usize) -> String,
    ) -> Result<Arc<Solid>> {
        let n = outline.len();
        let curves = outline.into_iter().enumerate().map(|(i, curve)| (curve, self.label(&names(i))));
        let profile = Profile::new(vec![curves.collect()]);
        let ends = Ends {
            start: self.label(&names(n)),
            end: self.label(&names(n + 1)),
            ranks: [-1, 1],
            ways: Ways::RANKS,
            up: V3::ZERO,
            unknown: [false; 3],
        };
        Ok(Arc::new(prism(&mut self.model.registry, plane, &profile, from, to, 0.0, &ends)?))
    }

    /// A bend or a wall by its section, which goes along the sheet on its right side first and back on its left.
    pub(super) fn strip(
        &mut self,
        plane: &Frame,
        section: Vec<Curve>,
        reach: [f64; 2],
        names: &dyn Fn(usize) -> String,
        runs: Runs,
    ) -> Result<Arc<Solid>> {
        let laid = |i| {
            let (rank, run) = runs.of(plane, &section, i);
            (rank, run, runs.y(plane, &section, i))
        };
        let faces = (0..6).map(|i| (names(i), laid(i))).collect();
        let solid = self.slab(plane, section, reach, names)?;
        Ok(self.lay(solid, faces))
    }

    /// A solid whose faces lie as this says.
    pub(super) fn lay(&self, solid: Arc<Solid>, faces: Vec<(String, Laid)>) -> Arc<Solid> {
        let faces: BTreeMap<Label, Laid> = faces.into_iter().map(|(name, laid)| (self.label(&name), laid)).collect();
        let mut solid = Arc::unwrap_or_clone(solid);
        for face in &mut solid.faces {
            if let Some(&(rank, run, up)) = faces.get(&face.label) {
                (face.rank, face.run) = (rank, run);
                face.up = if face.surface.is_plane() { up } else { V3::ZERO };
            }
        }
        Arc::new(solid)
    }

    /// Takes pieces out of a sheet that have to lie wholly in it.
    pub(super) fn trim(&mut self, mut sheet: Arc<Solid>, pieces: &[Arc<Solid>], what: &str) -> Result<Arc<Solid>> {
        let want = sheet.facet_volume() - pieces.iter().map(|p| p.facet_volume()).sum::<f64>();
        for piece in pieces {
            sheet = self.made(Job::Combined(sheet, piece.clone(), Op::Difference))?.solid.clone();
        }
        if (sheet.facet_volume() - want).abs() > NEAR * (1.0 + want) {
            return Err(ModelError::needs_fusion(&format!("{what}, where something else is cut out as well,")));
        }
        Ok(sheet)
    }

    /// Puts pieces on a sheet, whose faces stay their own. `may_cross` says whether they may run into each other.
    pub(super) fn put_on(&mut self, sheet: Arc<Solid>, pieces: &[Arc<Solid>], may_cross: bool) -> Result<Arc<Solid>> {
        let mut all = sheet.clone();
        let (mut sum, mut against) = (sheet.facet_volume(), false);
        for piece in pieces {
            all = self.made(Job::Combined(all, piece.clone(), Op::Attach))?.solid.clone();
            sum += piece.facet_volume();
            // It stands on the sheet with one face. With another it would only lie against it.
            let left = areas(&all);
            let on = areas(piece).iter().filter(|(l, a)| **a - left.get(*l).unwrap_or(&0.0) > NEAR).count();
            against |= on > 1;
        }
        if !may_cross && (all.facet_volume() - sum).abs() > NEAR * (1.0 + sum) {
            return Err(ModelError::needs_fusion("Sheet metal that runs into other parts of itself"));
        }
        if !may_cross && against {
            return Err(ModelError::needs_fusion("Sheet metal that lies against other parts of itself"));
        }
        if all.lumps().len() != 1 {
            return Err(ModelError::needs_fusion("Sheet metal that comes apart"));
        }
        Ok(all)
    }
}
